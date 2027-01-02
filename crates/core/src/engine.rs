//! The session every front end drives: one model, its undo history and the command registry.
//! Every user-visible action is a [`Command`]; the CLI, scripts and MCP all reach the same ones.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde_json::{Value, json};

use crate::model::{Element, Id, Model};

pub use crate::commands::read_project;

pub type Run = fn(&mut Session, &Value) -> Result<Value, String>;

/// How a command from outside the binary runs: a plugin's function, which needs the instance it lives in.
/// The core knows nothing of WASM; it only keeps the closure a plugin crate hands it.
pub type ExternalRun = Arc<dyn Fn(&mut Session, &Value) -> Result<Value, String> + Send + Sync>;

/// A command registered at run time, by a plugin: the same shape as [`Command`], with the texts owned,
/// and a closure in place of the static function.
#[derive(Clone)]
pub struct ExternalCommand {
    pub id: String,
    pub label: String,
    pub aliases: Vec<String>,
    pub params: String,
    pub menu: Option<String>,
    /// The plugin it belongs to, as the catalog marks it.
    pub plugin: String,
    pub run: ExternalRun,
}

impl ExternalCommand {
    /// Whether `name` is this command's id or one of its aliases, in any case.
    pub fn matches(&self, name: &str) -> bool {
        self.id.eq_ignore_ascii_case(name) || self.aliases.iter().any(|a| a.eq_ignore_ascii_case(name))
    }
}

pub struct Command {
    /// Lower-case id, after Revit's tool name.
    pub id: &'static str,
    pub label: &'static str,
    /// Typed shortcuts, Revit style (WA, DR, WN…).
    pub aliases: &'static [&'static str],
    /// The JSON parameters, documented for agents.
    pub params: &'static str,
    pub run: Run,
    /// Whether a change it makes is an undo step.
    pub undoable: bool,
    /// Where the command sits in the ribbon: `"Manage > Family Editor"`. `None` for what has no
    /// place in the interface (a shortcut, or a command no menu reaches) — the field is always
    /// read, filled in as the catalog learns the interface.
    pub menu: Option<&'static str>,
    /// Whether it reads or writes files, and so needs a plugin's `files` permission. A command that only
    /// touches the disk with some parameters says [`Files::Conditional`] here and decides in
    /// [`touches_files`].
    pub files: Files,
    /// Words the command is searched by; English here, other languages in `translations/<lang>.json`.
    pub keywords: &'static [&'static str],
    /// Task phrases, with spaces, that users and agents write when they look for the command.
    pub phrases: &'static [&'static str],
    /// Commands that do the same thing or are needed together with this one.
    pub see_also: &'static [&'static str],
    /// The version the command first appeared in.
    pub since: &'static str,
}

/// What a command does with the disk. A plugin call may only reach the disk when its plugin is given the
/// `files` permission, so every command that does is marked here, next to its parameters, rather than in a
/// list somewhere else that a new command would forget.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Files {
    /// It never touches the disk.
    None,
    /// It reads files.
    Read,
    /// It writes, moves or replaces files.
    Write,
    /// It may: [`touches_files`] reads the parameters to say which.
    Conditional,
}

impl Files {
    /// The catalog's word for it, or `None` for a command that never touches the disk.
    pub fn as_str(self) -> Option<&'static str> {
        match self {
            Files::None => None,
            Files::Read => Some("read"),
            Files::Write => Some("write"),
            Files::Conditional => Some("conditional"),
        }
    }
}

impl Command {
    /// The same command, reached from a menu: `edit("family", …).menu("Manage > Family Editor")`.
    pub const fn menu(self, menu: &'static str) -> Command {
        Command { menu: Some(menu), ..self }
    }

    pub const fn keywords(self, keywords: &'static [&'static str]) -> Command {
        Command { keywords, ..self }
    }

    pub const fn phrases(self, phrases: &'static [&'static str]) -> Command {
        Command { phrases, ..self }
    }

    pub const fn see_also(self, see_also: &'static [&'static str]) -> Command {
        Command { see_also, ..self }
    }

    pub const fn since(self, since: &'static str) -> Command {
        Command { since, ..self }
    }

    /// Its Revit-style shortcut, if it has one.
    pub fn shortcut(&self) -> Option<&'static str> {
        self.aliases.first().copied()
    }
}

pub const UNDO_LIMIT: usize = 200;

/// An undo (or redo) step: the command it was, and the elements it made and took away, by category, each category
/// counted in the order of its first element's id, so a list can name it: Create Walls, Delete Door.
#[derive(Clone, Debug, PartialEq)]
pub struct Step {
    pub label: String,
    pub made: Vec<(&'static str, usize)>,
    pub removed: Vec<(&'static str, usize)>,
    /// Who made it, in a Co-Work session ([`Session::author`]); none outside one.
    pub by: Option<String>,
    /// Whether the model the step goes back to passed [`Model::check`]: going back to it needs no check.
    checked: bool,
    /// Its number in the session, which stays its own as the history moves.
    n: u64,
    /// The step this one took back, when it is a person's own undo or redo ([`Session::undo_own`]).
    undoes: Option<u64>,
    /// Whether it is an undo (and so what a redo takes back), rather than an edit or a redo.
    inverse: bool,
    /// Whether a later step of its author's took it back.
    undone: bool,
    /// The tags it took away, which another element made at their place takes back while the step stands
    /// ([`crate::tag_hosts`]).
    tags: Vec<crate::tag_hosts::Gone>,
    /// The viewports it moved only for their drawings to stay still.
    along: crate::sheet::Along,
}

/// The tags `steps` took away, in order, for the one step made of them.
fn tags_of(steps: impl Iterator<Item = (Step, Arc<Model>)>) -> Vec<crate::tag_hosts::Gone> {
    steps.flat_map(|(st, _)| st.tags).collect()
}

/// The viewports `steps` moved along, for the one step made of them.
fn along_of(steps: &[(Step, Arc<Model>)]) -> crate::sheet::Along {
    let mut along = crate::sheet::Along::default();
    steps.iter().for_each(|(st, _)| along.then(&st.along));
    along
}

impl Step {
    /// Without a look at every element: what's new has an id past every one `before` had (ids only go up), and only when
    /// the counts say something went is `before` searched for what.
    fn new(label: &str, before: &Model, after: &Model) -> Step {
        let tally = |elements: &mut dyn Iterator<Item = &Element>| {
            let mut counts: Vec<(&'static str, usize)> = Vec::new();
            for e in elements {
                match counts.iter_mut().find(|(c, _)| *c == e.category()) {
                    Some((_, n)) => *n += 1,
                    None => counts.push((e.category(), 1)),
                }
            }
            counts
        };
        let first_new = before.elements.keys().next_back().map_or(0, |id| id + 1).max(before.next_id);
        let made = tally(&mut after.elements.range(first_new..).map(|(_, e)| e));
        let kept = after.elements.len() - made.iter().map(|(_, n)| n).sum::<usize>();
        let removed = if before.elements.len() > kept {
            tally(&mut before.elements.iter().filter(|(id, _)| !after.elements.contains_key(**id)).map(|(_, e)| e))
        } else {
            Vec::new()
        };
        Step {
            label: label.to_string(),
            made,
            removed,
            by: None,
            checked: false,
            n: 0,
            undoes: None,
            inverse: false,
            undone: false,
            tags: Vec::new(),
            along: Default::default(),
        }
    }
}

/// The commands that put another project in the session's place: a session that may only read, and a window's agent, never runs them.
pub const REPLACES: &[&str] = &["new", "open", "recover", "highrise", "tower"];

/// What a refusal of a session that may only read says, after what the command would do and before what would let it edit.
pub const READ_ONLY: &str = "which is read-only for agents";
/// A place in the undo history, which [`Session::squash`] joins the steps after.
#[derive(Clone, Debug)]
pub struct Mark {
    steps: usize,
    dropped: usize,
    resets: usize,
}

/// What a session makes things in ([`Session::made_in`]): its phase and design option, and the phase they come down in.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MadeIn {
    pub phase: Option<String>,
    pub option: Option<String>,
    pub demolish: Option<String>,
}

/// The commands that copy what stands: a copy is made in the session's phase and isn't taken down with its original.
const COPIES: [&str; 3] = ["copy", "mirror", "rotate"];
/// The commands that take apart what stands: the pieces are of the phase and the option it was.
const SPLITS: [&str; 2] = ["split", "split_segments"];

#[cfg_attr(test, derive(Clone))]
pub struct Session {
    pub model: Arc<Model>,
    /// Where the model was opened from or last saved to.
    pub path: Option<PathBuf>,
    /// The model as it was last opened, created or saved to a project file; a new project starts with its empty model here.
    /// `None` when the model is not what any file holds (a recovered snapshot, [`Session::mark_unsaved`]), so [`Session::dirty`]
    /// stays true.
    pub(crate) saved: Option<Arc<Model>>,
    /// The project's file as it was when it was opened or last saved: another since, and someone wrote to it. None where that
    /// isn't known.
    pub(crate) disk: Option<crate::classification::keynote_links::Stamp>,
    /// The phase, and the design option (`set: option`), what a command makes is made in; none: the
    /// project's first phase, and no option. Not the model's: set with `phase` and `option`.
    pub phase: Option<String>,
    pub option: Option<String>,
    /// The phase what a command makes is taken down in (its `Phase Demolished`), a renovation palette's "to be demolished";
    /// none: it stands on. Set with `renovation`; `phase {now}` clears it.
    pub demolish: Option<String>,
    /// The front end's current selection, a snapshot the plugin calls read through `host_info`: element ids, empty
    /// without a front end selection. Not saved, not undoable and unused by commands.
    pub selection: Vec<crate::ids::Id>,
    /// The tags the command running took away, for its undo step.
    tags_gone: Vec<crate::tag_hosts::Gone>,
    /// Those the steps before a transaction remember, the latest first, while it runs.
    tags_before: Vec<crate::tag_hosts::Gone>,
    /// The viewports moved along ([`Session::along`]) by work the model holds and the history doesn't.
    pub(crate) along_before: crate::sheet::Along,
    /// The elements no viewport among which is moved along: others hold them, as a central model tells its batches.
    pub(crate) not_along: std::collections::BTreeSet<crate::ids::Guid>,
    undo: Vec<(Step, Arc<Model>)>,
    redo: Vec<(Step, Arc<Model>)>,
    /// How many times a command's model was checked, for tests that it was or wasn't.
    #[cfg(test)]
    pub(crate) checks: usize,
    /// How many times the project was replaced, so a transaction knows its history went with it.
    resets: usize,
    /// Whether a replacing command (`new`, `open`) put another project in since the model was taken. A worker started with
    /// [`Session::reset_shared`] has this false: it shares the model, it did not replace the project.
    replaced: bool,
    /// How many of the oldest undo steps were dropped past [`UNDO_LIMIT`], so a [`Mark`] still finds its place.
    dropped: usize,
    /// What reads a DWG drawing, when the app has one (`cad::DwgReader`); none says to save it as DXF.
    pub dwg: Option<crate::cad::DwgReader>,
    /// The formats it exports to (`export`): the core's, and any the app registers (the DWG writer, from the DWG bridge).
    pub exports: crate::export::Registry,
    /// What fetches OpenStreetMap and elevation data, when the app has one (`geo::GeoSource`); none says to fetch it elsewhere and
    /// bring it in as a file.
    pub geo: Option<crate::geo::Fetcher>,
    /// The commands plugins registered, beside the static [`commands`]. They belong to this session, not the
    /// process, so two sessions and the tests never share them.
    external: Vec<ExternalCommand>,
    /// Whether the session may only read its project, and if so what would let it edit, which each refusal ends with: an agent's,
    /// when the user lets agents only read (the window's File > Settings > Agents, `bimcraft-cli mcp --read-only`). Then a command
    /// that would replace the project, undo or redo, or write over its own file is refused before it runs, and one that changed the
    /// project, its history or the phase and option the session makes things in is taken back and refused ([`Session::execute`]).
    /// What reads it (inspect, schedules, render, exports to new files, the sheets to PDF) answers; a copy saved as another file
    /// leaves the session with its own.
    pub read_only: Option<&'static str>,
    /// Who the commands run now are for, in a Co-Work session: the host's name, or a guest's while their command runs. Each step
    /// says who made it ([`Step::by`]), and `undo` and `redo` take back only the author's own ([`Session::undo_own`]). None outside a
    /// session.
    pub author: Option<String>,
    /// What others are editing in a Co-Work session, by GUID, and who has each for the moment (a lease, `cowork::Leases`): a command
    /// of anyone else's that would change one is refused, naming who has it. Empty outside a session.
    pub held: std::collections::BTreeMap<crate::ids::Guid, String>,
    /// Who has the whole project for a moment in a Co-Work session, and what they are changing (`cowork::take_project`): an edit of
    /// anyone else's is refused meanwhile. None outside one.
    pub project_held: Option<(String, String)>,
    /// How far a long command (`open`) has got, and its Cancel: a front end that runs it on a thread of its own reads it.
    pub progress: Option<Arc<crate::progress::Progress>>,
    /// A project already read on another thread, by the path it was read from: the next `link`, `reload`, `reload_from` or
    /// `insert` that reads that file takes it rather than reading it again. The window reads a big file so, with its box and
    /// Cancel ([`read_project`]), then runs the command; it clears what no command took.
    pub ready: Option<(PathBuf, Arc<Model>)>,
    /// A scan read ahead, for the next `point_cloud` to take when it's for the same files and options ([`Session::give_scan`]).
    pub(crate) scan_read: Option<crate::cloud::ScanRead>,
    /// Whether `point_cloud` keeps the scan it read in `scan_read`: a session reading one ahead ([`Session::read_scan_ahead`]).
    pub(crate) keep_scan: bool,
    /// A scan's index built again ahead, for the next `point_cloud_index` rebuilding it to take ([`Session::give_index`]).
    pub(crate) index_built: Option<IndexBuilt>,
    /// The user's folder of scans' indexes (Settings > Graphics): where `point_cloud` builds a new one, and where `open` looks for
    /// one the project's paths don't find. None: beside the project.
    pub index_dir: Option<PathBuf>,
    /// Whether a Co-Work guest's command is running ([`crate::cowork::run_for_guest`]): then no command may read or write a file, so a
    /// guest never reaches the host's disk.
    pub(crate) no_files: bool,
    /// Folder sessions permit only validated, portable reads within this root.
    pub(crate) central_root: Option<PathBuf>,
    /// Private, content-addressed imports of this replica, never another writer's staging area.
    pub(crate) central_staging: Option<PathBuf>,
    /// What Copy to Clipboard or Cut last kept (`clipboard.rs`'s text), which `paste` takes when it isn't given one.
    pub clipboard: Option<Arc<str>>,
    /// How many steps were made, which numbers them.
    steps_made: u64,
    /// Whether a dry run is under way ([`Session::script_dry_run`]): then each command is looked at as it is about to run, with
    /// the params it is given, and one that would touch a file or the history is refused ([`dry_run_refuses`]).
    dry_run: bool,
    /// The last model a command left that passed [`Model::check`]. Held here, it is never changed in place: a change
    /// outside a command copies it first, so a model still this one is one that passed, and the next command need only
    /// check what it changes ([`Model::check_changed`]).
    verified: Option<Arc<Model>>,
    /// What a command does to a group it would change from inside, while `resolve_group` runs it: ungroup it, or make it a type
    /// of its own. None: the command is refused ([`crate::groups::CONFLICT`]).
    pub(crate) group_fix: Option<crate::groups::commands::Fix>,
    /// The group in Edit Group, if one is: its members change freely until Finish or Cancel.
    pub(crate) group_edit: Option<Box<crate::groups::commands::GroupEdit>>,
    /// LuxCore's console executable when set in Settings (none: host search, then `BIMCRAFT_LUXCORE_CONSOLE`).
    pub luxcore_console: Option<PathBuf>,
    /// Keep a LuxCore job's temporary scene and log after it ends, instead of removing them.
    pub luxcore_keep_temp: bool,
    /// CPU render threads a LuxCore job asks for; 0 lets LuxCore choose.
    pub luxcore_threads: u32,
    /// The most triangles a LuxCore scene may hold.
    pub luxcore_max_triangles: u64,
    /// Latitude and longitude, degrees, for `sun_sky` when the project has no WGS84 position.
    pub luxcore_sun_latitude: f64,
    pub luxcore_sun_longitude: f64,
    /// LuxCore jobs and the cached probe of the console binary.
    pub(crate) luxcore: crate::luxcore::Jobs,
    /// What the views draw of the model, with what its links build ([`Session::seen`]), kept from one model to the next.
    pub views: crate::link::Views,
}

impl Default for Session {
    fn default() -> Self {
        Session::new()
    }
}

pub fn commands() -> &'static [Command] {
    crate::commands::ALL
}

/// A command by id or alias, in any case.
pub fn find(name: &str) -> Option<&'static Command> {
    commands().iter().find(|c| c.id.eq_ignore_ascii_case(name) || c.aliases.iter().any(|a| a.eq_ignore_ascii_case(name)))
}

/// The command catalog as agents read it.
pub fn catalog() -> Value {
    commands()
        .iter()
        .map(|c| {
            let keywords = crate::catalog::keywords_of(c);
            let mut entry = json!({
                "id": c.id,
                "label": c.label,
                "aliases": c.aliases,
                "params": c.params,
                "menu": c.menu,
                "keywords": keywords,
                "phrases": c.phrases,
                "see_also": c.see_also,
                "since": c.since,
            });
            if let Some(files) = c.files.as_str() {
                entry["files"] = json!(files);
            }
            entry
        })
        .collect()
}

/// Whether a call of `cmd` with `params` reads or writes a file, which a plugin may only do with the `files`
/// permission. A command marked at the [`Command`] is the answer, unless [`Files::Conditional`] says the
/// parameters decide: a command that only sometimes takes a path. The plugin does not keep a list of its own.
pub fn touches_files(cmd: &Command, params: &Value) -> Option<Files> {
    let given = |key: &str| params.get(key).is_some_and(|v| !v.is_null());
    match cmd.files {
        Files::None => None,
        // An image of a picture's bytes, or of one the project holds, reads none.
        Files::Read if cmd.id == "image" && !given("path") => None,
        Files::Read => Some(Files::Read),
        Files::Write => Some(Files::Write),
        Files::Conditional => {
            // A texture's picture is a file of its own, nested in the material's parameters.
            let texture = params.get("texture").is_some_and(|t| t.get("path").is_some_and(|p| !p.is_null()));
            // The favorites are a file of their own: saving, loading or deleting one writes it, listing only reads it.
            let favorites = params.get("action").and_then(Value::as_str).is_some_and(|a| a != "list");
            // Placing components reads a family file only when `family` names one; a loaded family's name touches nothing.
            let family_file = cmd.id == "component_place"
                && params
                    .get("family")
                    .and_then(Value::as_str)
                    .is_some_and(|name| name.to_ascii_lowercase().ends_with(".bimf") || name.contains('/') || name.contains('\\'));
            if family_file {
                Some(Files::Read)
            } else if given("path") || given("save") || given("file") || texture || favorites {
                Some(Files::Write)
            } else {
                None
            }
        }
    }
}

/// A scan's index built again on a session of its own ([`Session::rebuild_index_ahead`]): the scan, its index open, and what the
/// command said.
#[derive(Clone)]
pub struct IndexBuilt {
    pub(crate) name: String,
    pub(crate) cloud: crate::cloud::Cloud,
    pub(crate) reply: Value,
}

/// What a file command in a script does, and a barrier: a part is fixed before it and another begins after it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FileStep {
    /// `save {"path": …}`: the project or an export, written.
    Save { path: PathBuf },
    /// `open {"path": …}`: another project in this one's place, after the current one is saved when it changed.
    Open { path: PathBuf, discard_current: bool },
    /// `new {…}`: an empty project, written to `path` when there is one.
    New { path: Option<PathBuf>, name: Option<String>, overwrite: bool, discard_current: bool, language: Option<crate::language::Language> },
}

impl FileStep {
    /// The command's id.
    pub fn command(&self) -> &'static str {
        match self {
            FileStep::Save { .. } => "save",
            FileStep::Open { .. } => "open",
            FileStep::New { .. } => "new",
        }
    }

    /// The file it names, if it names one.
    pub fn path(&self) -> Option<&Path> {
        match self {
            FileStep::Save { path } | FileStep::Open { path, .. } => Some(path),
            FileStep::New { path, .. } => path.as_deref(),
        }
    }

    /// Whether it replaces the project, and so clears the history.
    pub fn replaces_project(&self) -> bool {
        matches!(self, FileStep::Open { .. } | FileStep::New { .. })
    }
}

/// One part of a script: the lines between two file commands.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ScriptPart {
    /// The part as text, earlier lines left blank so a line's number is the script's.
    pub text: String,
    /// How many commands it runs.
    pub lines: usize,
    /// Whether it can change the project, so `open`/`new` after it know the project is dirty.
    pub changes: bool,
}

/// What Try checked of a file command without doing it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileCheck {
    /// The line of the script it is on.
    pub line: usize,
    pub step: FileStep,
    /// For `open`/`new`: where the changed current project would be saved first.
    pub saved_current: Option<PathBuf>,
}

/// A step of a script's plan, in the order it runs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PlanStep {
    Part(ScriptPart),
    File(FileCheck),
}

/// A script cut at its file commands ([`Session::script_plan`]).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ScriptPlan {
    pub steps: Vec<PlanStep>,
    /// The commands after the first `open`/`new`, which Try does not try.
    pub untried: usize,
}

/// Whether a plan is tried (nothing done) or run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScriptMode {
    Try,
    Run,
}

/// What a plan did or would do: the status's counts and files, and what the parts would make, change and remove.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ScriptReport {
    pub lines: usize,
    pub parts: usize,
    /// Files written, in order: a project, a template or an export.
    pub saved: Vec<PathBuf>,
    /// Files opened, in order.
    pub opened: Vec<PathBuf>,
    /// Project files a `new` made.
    pub made: Vec<PathBuf>,
    /// Projects to list among the window's recent files.
    pub recent: Vec<PathBuf>,
    /// Whether an `open` or `new` replaced the project.
    pub replaced: bool,
    /// What the parts would make, change and remove (Try's, and what a Run checked).
    pub dry: Value,
}

/// A scan whose index is another project's ([`Session::indexes_elsewhere`]): its name, where the index is, its bytes, and
/// where `move` or `copy` would put it for this project.
#[derive(Clone, Debug, PartialEq)]
pub struct IndexElsewhere {
    pub cloud: String,
    pub path: PathBuf,
    pub bytes: u64,
    pub to: PathBuf,
}

/// Whether command `id` gives an element's outline again, its edges numbered anew.
fn redraws(id: &str, params: &Value) -> bool {
    id == "edit_boundary" || (id == "modify" && params.get("boundary").is_some())
}

impl Session {
    pub fn new() -> Session {
        Self::from_model(Arc::new(Model::new("Project")))
    }

    /// Start a fresh session on an existing snapshot without constructing a blank project.
    /// No history or verification state is inherited from the source.
    pub fn from_model(model: Arc<Model>) -> Session {
        Session {
            saved: Some(Arc::clone(&model)),
            model,
            path: None,
            phase: None,
            option: None,
            demolish: None,
            selection: Vec::new(),
            undo: Vec::new(),
            redo: Vec::new(),
            tags_gone: Vec::new(),
            tags_before: Vec::new(),
            along_before: Default::default(),
            not_along: Default::default(),
            #[cfg(test)]
            checks: 0,
            resets: 0,
            replaced: false,
            dropped: 0,
            dwg: None,
            exports: crate::export::Registry::default(),
            geo: None,
            external: Vec::new(),
            read_only: None,
            disk: None,
            author: None,
            held: Default::default(),
            project_held: None,
            progress: None,
            ready: None,
            scan_read: None,
            keep_scan: false,
            index_dir: None,
            index_built: None,
            no_files: false,
            central_root: None,
            central_staging: None,
            clipboard: None,
            steps_made: 0,
            dry_run: false,
            verified: None,
            group_fix: None,
            group_edit: None,
            luxcore_console: None,
            luxcore_keep_temp: false,
            luxcore_threads: 0,
            luxcore_max_triangles: crate::luxcore::DEFAULT_MAX_TRIANGLES,
            luxcore_sun_latitude: crate::luxcore::DEFAULT_SUN_LATITUDE,
            luxcore_sun_longitude: crate::luxcore::DEFAULT_SUN_LONGITUDE,
            luxcore: crate::luxcore::Jobs::default(),
            views: crate::link::Views::default(),
        }
    }
}

/// A window's LuxCore configuration and shared job registry, handed to a worker session that runs plugin commands:
/// the worker finds the configured console and starts/polls jobs in the same registry as the window, so a render
/// survives across plugin batches and its progress/result windows work.
#[derive(Clone)]
pub struct LuxCoreHandle {
    console: Option<PathBuf>,
    keep_temp: bool,
    threads: u32,
    max_triangles: u64,
    sun_latitude: f64,
    sun_longitude: f64,
    jobs: crate::luxcore::Jobs,
}

impl Session {
    /// A snapshot of this session's LuxCore configuration and a shared handle to its jobs, for a worker session.
    pub fn luxcore_handle(&self) -> LuxCoreHandle {
        LuxCoreHandle {
            console: self.luxcore_console.clone(),
            keep_temp: self.luxcore_keep_temp,
            threads: self.luxcore_threads,
            max_triangles: self.luxcore_max_triangles,
            sun_latitude: self.luxcore_sun_latitude,
            sun_longitude: self.luxcore_sun_longitude,
            jobs: self.luxcore.clone(),
        }
    }

    /// Gives this session the LuxCore configuration and shared job registry from a handle.
    pub fn use_luxcore_handle(&mut self, handle: &LuxCoreHandle) {
        self.luxcore_console = handle.console.clone();
        self.luxcore_keep_temp = handle.keep_temp;
        self.luxcore_threads = handle.threads;
        self.luxcore_max_triangles = handle.max_triangles;
        self.luxcore_sun_latitude = handle.sun_latitude;
        self.luxcore_sun_longitude = handle.sun_longitude;
        self.luxcore = handle.jobs.clone();
    }
}

impl Session {
    /// The model the views draw: this one with what its links build ([`crate::link::seen`]), brought up to date from the one
    /// before by what changed since, where it can be.
    pub fn seen(&self) -> Arc<Model> {
        self.views.of(&self.model)
    }

    /// The model to change, copied first when an undo step still shares it.
    pub fn model_mut(&mut self) -> &mut Model {
        Arc::make_mut(&mut self.model)
    }

    /// Whether the model changed since it was last opened, created or saved to a project file. A new project is clean until it
    /// is changed, though it has no file yet: replacing it then has nowhere to auto-save it, which a caller refuses.
    pub fn dirty(&self) -> bool {
        self.saved.as_ref().is_none_or(|saved| !Arc::ptr_eq(saved, &self.model))
    }

    /// Takes the model as it stands as what a project file holds: after opening, creating or saving one. Exporting to another
    /// format does not do this, nor does saving a template.
    pub fn mark_saved(&mut self) {
        self.saved = Some(Arc::clone(&self.model));
    }

    /// Takes the saved baseline away: the model is not what any project file holds. A recovered snapshot is one, so a save that
    /// follows still asks where it goes.
    pub fn mark_unsaved(&mut self) {
        self.saved = None;
    }

    /// Replace the model (new, open), forgetting the history.
    pub fn reset(&mut self, model: Model, path: Option<PathBuf>) {
        let model = Arc::new(model);
        self.saved = Some(Arc::clone(&model));
        self.model = model;
        self.path = path;
        self.disk = None;
        (self.phase, self.option, self.demolish) = (None, None, None);
        self.resets += 1;
        self.replaced = true;
        self.undo.clear();
        self.redo.clear();
        self.group_edit = None;
    }

    /// The group instance in Edit Group, by GUID, if one is: front ends pick its members as themselves and show its panel.
    pub fn editing_group(&self) -> Option<crate::ids::Guid> {
        self.group_edit.as_ref().map(|e| e.group)
    }

    /// Leaves Edit Group with the project as it is: a Co-Work guest's copy, once the edit it follows has ended on the host.
    pub fn end_group_edit(&mut self) {
        self.group_edit = None;
    }

    /// What Edit Group lets a front end pick and change, if a group is in it ([`crate::groups::Scope`]).
    pub fn group_scope(&self) -> Option<crate::groups::Scope> {
        self.group_edit.as_ref().and_then(|ed| crate::groups::Scope::of(&self.model, ed))
    }

    /// Back to `model`, a model a command left that passed, with the undo steps after the first `undo_len` forgotten: Cancel
    /// of Edit Group.
    pub(crate) fn rewind(&mut self, model: Arc<Model>, undo_len: usize) {
        self.undo.truncate(undo_len);
        self.redo.clear();
        self.verified = Some(Arc::clone(&model));
        self.model = model;
    }

    /// Whether the model is one a check passed, so a command checks only what it changes.
    pub fn checked(&self) -> bool {
        self.verified.as_ref().is_some_and(|v| Arc::ptr_eq(v, &self.model))
    }

    /// How many undo steps there are.
    pub(crate) fn undo_len(&self) -> usize {
        self.undo.len()
    }

    /// Forgets the history: the model as the session's commands left it is where the user starts, with nothing to undo and
    /// nothing unsaved (the desktop's arguments, `--tower` or a file). Checked if those commands checked it, so the first edit
    /// checks only what it changes.
    pub fn start_here(&mut self) {
        let (model, path) = (Arc::clone(&self.model), self.path.clone());
        let checked = self.verified.as_ref().is_some_and(|v| Arc::ptr_eq(v, &model));
        self.reset_shared(model, path);
        if !checked {
            self.verified = None;
        }
    }

    /// [`Session::reset`] to a model already shared: one read on another session (a window's open on a thread of its own).
    /// That session's `open` checked it, so it is taken as checked: the first edit after it checks what it changes, where it
    /// checked every element of a tower again (1.2 s).
    pub fn reset_shared(&mut self, model: Arc<Model>, path: Option<PathBuf>) {
        self.saved = Some(Arc::clone(&model));
        self.verified = Some(Arc::clone(&model));
        self.model = model;
        self.path = path;
        self.disk = None;
        (self.phase, self.option, self.demolish) = (None, None, None);
        self.resets += 1;
        self.replaced = false;
        self.undo.clear();
        self.redo.clear();
        self.group_edit = None;
    }

    /// Takes `model` as the project, with no history of its own: a Co-Work guest's copy taking in the host's
    /// (`cowork::apply`, which checked it). What the session may do (`read_only`) and its file stay.
    pub fn adopt(&mut self, model: Model) {
        self.model = Arc::new(model);
        self.verified = Some(Arc::clone(&self.model));
        self.replaced = false;
        self.undo.clear();
        self.redo.clear();
        self.along_before = Default::default();
    }

    /// [`Session::adopt`] of a model already shared: a Co-Work guest's copy showing the host's model as it last had it.
    pub fn adopt_shared(&mut self, model: Arc<Model>) {
        self.model = model;
        self.verified = Some(Arc::clone(&self.model));
        self.replaced = false;
        self.undo.clear();
        self.redo.clear();
        self.along_before = Default::default();
    }

    /// Takes a worker session's finished call as the receiver's: the work a plugin did on a session of its own, in one
    /// transaction, becomes one undo step here. A project the worker replaced (`new`/`open`) takes its place with the
    /// history the worker began, and adds no step. A model the worker didn't change leaves the history alone. `saved`,
    /// `verified`, the path and the phase/option follow the worker, so a file it saved is not dirty here.
    pub fn accept_background(&mut self, mut worker: Session, label: &str) {
        self.replaced = false;
        if worker.replaced {
            self.model = worker.model;
            self.path = worker.path;
            self.saved = worker.saved;
            self.verified = worker.verified;
            (self.phase, self.option, self.demolish) = (worker.phase, worker.option, worker.demolish);
            self.undo = std::mem::take(&mut worker.undo);
            self.redo = std::mem::take(&mut worker.redo);
            self.resets = self.resets.saturating_add(worker.resets);
            self.dropped = worker.dropped;
            self.steps_made = self.steps_made.saturating_add(worker.steps_made);
            return;
        }
        // A worker that changed nothing still may have saved the project, or changed the phase a command makes things in.
        let checked = self.verified.as_ref().is_some_and(|v| Arc::ptr_eq(v, &self.model));
        self.path = worker.path;
        self.saved = worker.saved;
        self.verified = worker.verified;
        (self.phase, self.option, self.demolish) = (worker.phase, worker.option, worker.demolish);
        if Arc::ptr_eq(&self.model, &worker.model) {
            return;
        }
        let before = Arc::clone(&self.model);
        let step = self.stamped(Step { checked, ..Step::new(label, &before, &worker.model) });
        before.derived.forget();
        self.model = worker.model;
        self.redo.clear();
        self.undo.push((step, before));
        if self.undo.len() > UNDO_LIMIT {
            self.undo.remove(0);
            self.dropped += 1;
        }
    }

    /// Reads the scan `point_cloud` with `params` would bring into `model` (opened from `path`), without changing anything:
    /// on a session of its own, so a front end can do it on a thread of its own, `progress` saying how far it has got and its
    /// Cancel stopping it. What it read goes to the session that places it with [`Session::give_scan`]; a refusal is the
    /// command's.
    pub fn read_scan_ahead(
        model: Arc<Model>,
        path: Option<PathBuf>,
        params: &Value,
        progress: Option<Arc<crate::progress::Progress>>,
    ) -> Result<crate::cloud::ScanRead, String> {
        let mut s = Session::new();
        s.reset_shared(model, path);
        s.progress = progress;
        s.keep_scan = true;
        s.execute("point_cloud", params)?;
        s.scan_read.take().ok_or_else(|| "point_cloud: it placed a scan the project held, so there was nothing to read".to_string())
    }

    /// Builds again, moves or copies the index `point_cloud_index` with `params` (`action: rebuild`, `move` or `copy`) would for
    /// `model` (opened from `path`, its user's folder of indexes `index_dir`), without changing the project: on a session of its
    /// own, so a front end can do it on a thread of its own, `progress` saying how far it has got and its Cancel stopping it. What
    /// it made goes to the session that takes it with [`Session::give_index`]; a refusal is the command's.
    pub fn rebuild_index_ahead(
        model: Arc<Model>,
        path: Option<PathBuf>,
        index_dir: Option<PathBuf>,
        params: &Value,
        progress: Option<Arc<crate::progress::Progress>>,
    ) -> Result<IndexBuilt, String> {
        let mut s = Session::new();
        s.reset_shared(model, path);
        s.index_dir = index_dir;
        s.progress = progress;
        let r = s.execute("point_cloud_index", params)?;
        let name = r["cloud"].as_str().unwrap_or_default().to_string();
        let cloud = s.model.clouds.get(&name).cloned().ok_or_else(|| format!("point_cloud_index: no scan named `{name}` was built"))?;
        Ok(IndexBuilt { name, cloud, reply: r })
    }

    /// Hands this session a scan's index built again, moved or copied ahead ([`Session::rebuild_index_ahead`]): the next
    /// `point_cloud_index` rebuilding, moving or copying that scan's index takes it, and drops it whichever it is.
    pub fn give_index(&mut self, built: IndexBuilt) {
        self.index_built = Some(built);
    }

    /// The scans whose index is another project's, as after Save As saved the one that built it under another name: both use
    /// it, and `point_cloud_index`'s `move` or `copy` gives this project its own. Each with where the index is, its bytes and where
    /// it would go.
    pub fn indexes_elsewhere(&self) -> Vec<IndexElsewhere> {
        self.model
            .clouds
            .iter()
            .filter_map(|(name, scan)| {
                let r = scan.index().filter(|r| crate::cloud::lod::Indexed::is_ours(r))?;
                let path = scan.indexed().map(|i| i.path().to_path_buf()).or_else(|| {
                    crate::cloud::lod::places(r, self.path.as_deref(), self.index_dir.as_deref()).into_iter().find(|at| at.is_file())
                })?;
                let bytes = std::fs::metadata(&path).map_or(0, |m| m.len());
                let to = crate::commands::index_home(self, name, self.index_dir.as_deref(), None);
                crate::commands::in_another_project(self, &path).then(|| IndexElsewhere { cloud: name.clone(), path, bytes, to })
            })
            .collect()
    }

    /// Hands this session a scan read ahead ([`Session::read_scan_ahead`]): the next `point_cloud` takes it when it's for the
    /// same files and options, and drops it whichever it is.
    pub fn give_scan(&mut self, read: crate::cloud::ScanRead) {
        self.scan_read = Some(read);
    }

    /// Labels of the undo steps, oldest first.
    pub fn history(&self) -> Vec<&str> {
        self.undo.iter().map(|(st, _)| st.label.as_str()).collect()
    }

    /// The undo steps, or with `redo` the redo steps, the next to go first.
    pub fn steps(&self, redo: bool) -> Vec<&Step> {
        let from = if redo { &self.redo } else { &self.undo };
        from.iter().rev().map(|(st, _)| st).collect()
    }

    /// Registers a plugin's command. A command may not take the id or an alias of one there already, static
    /// or of another plugin: a plugin is refused, not allowed to shadow BIMCraft.
    pub fn register(&mut self, command: ExternalCommand) -> Result<(), String> {
        let taken = |s: &str| {
            find(s).is_some()
                || self.external.iter().any(|c| c.id.eq_ignore_ascii_case(s) || c.aliases.iter().any(|a| a.eq_ignore_ascii_case(s)))
        };
        if taken(&command.id) {
            return Err(format!("the command `{}` is already taken", command.id));
        }
        if let Some(alias) = command.aliases.iter().find(|a| taken(a)) {
            return Err(format!("the command `{}` would take the alias `{alias}`, already taken", command.id));
        }
        self.external.push(command);
        Ok(())
    }

    /// Takes out every command a plugin registered.
    pub fn unregister_plugin(&mut self, plugin: &str) {
        self.external.retain(|c| c.plugin != plugin);
    }

    /// Takes out every command from outside, as a plugin folder is read again.
    pub fn clear_external(&mut self) {
        self.external.clear();
    }

    /// The commands from outside, as a front end lists them.
    pub fn external(&self) -> &[ExternalCommand] {
        &self.external
    }

    /// The command catalog as agents read it: [`catalog`] with this session's plugin commands, each marked
    /// with the plugin it belongs to. Without plugins it is exactly [`catalog`].
    pub fn catalog(&self) -> Value {
        let mut all = catalog();
        if let (Some(list), false) = (all.as_array_mut(), self.external.is_empty()) {
            list.extend(self.external.iter().map(|c| {
                let keywords: Vec<&str> = c.id.split('_').filter(|w| !w.is_empty()).collect();
                json!({
                    "id": c.id,
                    "label": c.label,
                    "aliases": c.aliases,
                    "params": c.params,
                    "menu": c.menu,
                    "plugin": c.plugin,
                    "keywords": keywords,
                    "phrases": [],
                    "see_also": [],
                    "since": "1.0",
                })
            }));
        }
        all
    }

    /// A command from outside by id or alias, in any case.
    pub fn external_command(&self, name: &str) -> Option<&ExternalCommand> {
        self.external.iter().find(|c| c.matches(name))
    }

    /// Run a command by id or alias with JSON parameters. A command that fails, panics, or leaves
    /// the model failing [`Model::check`] changes nothing. In a session that may only read ([`Session::read_only`]), one that would
    /// change the project is refused, and changes nothing either.
    pub fn execute(&mut self, name: &str, params: &Value) -> Result<Value, String> {
        if let Some(cmd) = find(name) {
            return self.execute_found(cmd, params);
        }
        let Some(cmd) = self.external.iter().find(|c| c.matches(name)).cloned() else {
            return Err(format!("unknown command `{name}`; list_commands shows them"));
        };
        self.execute_external_checked(cmd, name, params)
    }

    /// [`Session::execute`] of a command in the static list, refused or taken back when the session may only read.
    fn execute_found(&mut self, cmd: &'static Command, params: &Value) -> Result<Value, String> {
        // A central dry run can read exactly the same fenced inputs as the real script.
        // Commands touching the project or history stay forbidden.
        if self.dry_run
            && let Some(what) = dry_run_refuses(cmd, params)
            && !(self.no_files && self.central_root.is_some() && crate::central::folder::files::check(cmd.id, params).is_ok())
        {
            return Err(format!(
                "`{}` would {what}, and a dry run touches no file and keeps the history: run the script without `dry_run`",
                cmd.id
            ));
        }
        if self.no_files && (touches_files(cmd, params).is_some() || file_key(params).is_some()) {
            if self.central_root.is_some() {
                crate::central::folder::files::check(cmd.id, params)?;
            } else {
                return Err(format!(
                    "`{}` would read or write a file on the host's machine, which a Co-Work guest never does: the host opens, imports \
                 and saves",
                    cmd.id
                ));
            }
        }
        let Some(how) = self.read_only else { return self.perform(cmd, params) };
        self.may_read(cmd, params).map_err(|what| format!("`{}` would {what}, {READ_ONLY}: {how}", cmd.id))?;
        let kept = Kept::of(self);
        let result = self.perform(cmd, params);
        kept.keep(self).map_err(|()| format!("`{}` would change the project, {READ_ONLY}: {how}", cmd.id)).and(result)
    }

    /// What a session that may only read refuses `cmd` before it runs, by what it would do: replace the project, step through its
    /// history, or write over its own file (`save` with no path saves there, and no command is given it as its `path` or `save`).
    fn may_read(&self, cmd: &Command, params: &Value) -> Result<(), String> {
        if REPLACES.contains(&cmd.id) {
            return Err("replace the project".into());
        }
        if matches!(cmd.id, "undo" | "redo") {
            return Err("change the project".into());
        }
        let Some(own) = self.path.as_deref() else { return Ok(()) };
        if cmd.id == "save" && params.get("path").is_none_or(Value::is_null) {
            return Err("write over the project's own file".into());
        }
        let given =
            ["path", "save"].into_iter().find(|key| params.get(key).and_then(Value::as_str).is_some_and(|p| same_file(own, Path::new(p))));
        match given {
            Some(_) if cmd.id == "save" => Err("write over the project's own file".into()),
            Some(key) => Err(format!("use the project's own file (`{key}`)")),
            None => Ok(()),
        }
    }

    /// Each component's face paint that names a face its family no longer has, or a material the library hasn't, taken off
    ///: of the components the command changed, or of all that have some where it changed a family. What went.
    fn drop_dead_face_paint(&mut self, before: &Model) -> Vec<Value> {
        let painted = |e: &Element| matches!(e, Element::Component(c) if !c.face_paint.is_empty());
        let ids: Vec<Id> = match (self.model.families.same_allocation(&before.families), self.model.changed_since(before)) {
            (true, crate::ids::Changed::Ids(ids)) => {
                ids.into_iter().filter(|id| self.model.elements.get(*id).is_some_and(painted)).collect()
            }
            _ => self.model.elements.iter().filter(|(_, e)| painted(e)).map(|(id, _)| *id).collect(),
        };
        let dead: Vec<(Id, Vec<usize>)> = ids
            .into_iter()
            .filter_map(|id| match self.model.elements.get(id) {
                Some(Element::Component(c)) => Some((id, self.model.dead_face_paint_since(c, before))).filter(|(_, d)| !d.is_empty()),
                _ => None,
            })
            .collect();
        let mut out = Vec::new();
        // A model group type's components too, where a family changed, so its groups stay as their type has them.
        let typed: Vec<(String, usize, Vec<usize>)> = if self.model.families.same_allocation(&before.families) {
            Vec::new()
        } else {
            self.model
                .model_groups
                .iter()
                .flat_map(|(name, t)| {
                    t.members.iter().enumerate().filter_map(move |(i, x)| match &x.element {
                        Element::Component(c) if !c.face_paint.is_empty() => Some((name.clone(), i, c)),
                        _ => None,
                    })
                })
                .map(|(name, i, c)| (name, i, self.model.dead_face_paint_since(c, before)))
                .filter(|(_, _, d)| !d.is_empty())
                .collect()
        };
        if dead.is_empty() && typed.is_empty() {
            return out;
        }
        let m = self.model_mut();
        for (id, gone) in dead {
            let Some(Element::Component(c)) = m.elements.get_mut(id) else { continue };
            let mut said = Vec::new();
            for i in gone.into_iter().rev() {
                if i < c.face_paint.len() {
                    said.push(crate::paint::dropped_entry(json!({"id": id}), &c.face_paint.remove(i)));
                }
            }
            out.extend(said.into_iter().rev());
        }
        // A type's member, which may stand in no group placed, by its type and the id it has there.
        for (name, i, gone) in typed {
            let Some(member) = m.model_groups.get_mut(&name).and_then(|t| t.members.get_mut(i)) else { continue };
            let whose = json!({"model_group": name, "member": member.id});
            let Element::Component(c) = &mut member.element else { continue };
            let mut said = Vec::new();
            for k in gone.into_iter().rev() {
                if k < c.face_paint.len() {
                    said.push(crate::paint::dropped_entry(whose.clone(), &c.face_paint.remove(k)));
                }
            }
            out.extend(said.into_iter().rev());
        }
        out
    }

    /// [`Session::execute`] of a command found, as any session runs it.
    fn perform(&mut self, cmd: &'static Command, params: &Value) -> Result<Value, String> {
        // A library entry's GUID, wherever a command takes a name, is that name.
        let named = named(&self.model, cmd.id, params);
        let params = named.as_ref().unwrap_or(params);
        let before = Arc::clone(&self.model);
        let verified = self.verified.as_ref().is_some_and(|v| Arc::ptr_eq(v, &before));
        let (run, first_new, session, editing) = (cmd.run, self.model.next_id, self.made_in(), self.group_edit.clone());
        let mut along = crate::sheet::Along::default();
        let result = catch_unwind(AssertUnwindSafe(|| run(self, params)))
            .unwrap_or_else(|p| Err(format!("internal error in `{}`: {}", cmd.id, panic_text(p.as_ref()))))
            .and_then(|mut v| {
                if Arc::ptr_eq(&before, &self.model) {
                    return Ok(v);
                }
                // Back to a model that passed (undo, redo): it is as it was then.
                if self.verified.as_ref().is_some_and(|v| Arc::ptr_eq(v, &self.model)) {
                    #[cfg(test)]
                    assert_eq!(self.model.check(), Ok(()), "`{}` went back to a model that doesn't pass", cmd.id);
                    return Ok(v);
                }
                // A command that splits what stands keeps its phase; one that makes something makes it in the session's;
                // undo, redo and the commands that replace the project make nothing.
                if cmd.undoable && !SPLITS.contains(&cmd.id) {
                    self.stamp(first_new, COPIES.contains(&cmd.id));
                }
                // A scan goes with the last point cloud that placed it.
                let unplaced = self.model.unplaced_clouds();
                if !unplaced.is_empty() {
                    let m = self.model_mut();
                    for name in unplaced {
                        m.clouds.remove(&name);
                    }
                }
                // A CAD drawing, with the last import.
                let unplaced = self.model.unplaced_cads();
                if !unplaced.is_empty() {
                    let m = self.model_mut();
                    for name in &unplaced {
                        m.cads.remove(name);
                    }
                    m.forget_cad_layers(&unplaced);
                }
                // Each loaded link placed by base points or shared coordinates remembers where it stands, as Revit's file does,
                // so Reset Coordinates can pin it there when its file is gone.
                let moved = self.model.links_moved();
                if !moved.is_empty() {
                    let m = self.model_mut();
                    for (id, placed) in moved {
                        if let Some(Element::Link(l)) = m.elements.get_mut(id) {
                            l.placed = Some(placed);
                        }
                    }
                }
                // What a command was given by id points at the element's GUID; what it put in the library has an id and a GUID.
                if verified {
                    self.model_mut().resolve_changed(&before);
                } else {
                    self.model_mut().resolve();
                }
                // A family loaded or reloaded brings its subcategories: one the project hasn't got is added with the family's
                // style, one it has keeps the project's.
                if self.model.subcategories_unmerged() {
                    self.model_mut().merge_subcategories();
                }
                // A view deleted leaves the print sets it was in.
                if self.model.print_sets_dangle() {
                    self.model_mut().prune_print_sets();
                }
                // A view deleted leaves the browser's folders.
                if self.model.browser_dangles() {
                    self.model_mut().prune_browser();
                }
                // A print set deleted leaves the publishing sets it was in.
                if self.model.publish_sets_dangle() {
                    self.model_mut().prune_publish_sets();
                }
                // A photo a value let go of, or an image taken out of its views, leaves the project where nothing else uses it.
                if crate::photos::WRITES.contains(&cmd.id) {
                    crate::photos::tidy(self.model_mut(), &before);
                }
                // A cloud's revision, given as text, is one of the project's list.
                if cmd.undoable && !REPLACES.contains(&cmd.id) {
                    crate::revisions::settle(self, &before);
                    // Notes that carry on in others, whatever was done to one of them.
                    crate::text::flow::settle(self, &before);
                }
                // A symbol-set device's circuit label follows its circuits, whatever changed them (`circuit`, `modify`, `delete`
                // of a circuit or of the board that takes them): here, after `resolve` gives the circuits' devices as GUIDs, once
                // for every command, and part of its undo step. Only the circuits the command changed are looked at.
                if cmd.undoable && !REPLACES.contains(&cmd.id) {
                    let labels = crate::symbol_set::circuit_labels(&self.model, &before);
                    if !labels.is_empty() {
                        crate::symbol_set::write_labels(self.model_mut(), labels);
                    }
                    // What a hand changed of a railing stays where it stood when the railing's path is redrawn.
                    if let crate::ids::Changed::Ids(changed) = self.model.changed_since(&before) {
                        let changed: Vec<Id> = changed.into_iter().collect();
                        let kept = crate::railings::redrawn(&self.model, &before, &changed);
                        if !kept.is_empty() {
                            let m = self.model_mut();
                            for (id, rl) in kept {
                                m.elements.insert(id, Element::Railing(rl));
                            }
                        }
                        // A stair of one storey made a core: its railings are parted by storey as a core's are.
                        for (id, rl) in crate::railings::sides::parted(&self.model, &before, &changed) {
                            self.model_mut().elements.insert(id, Element::Railing(rl));
                        }
                        // A stair core grown by a storey has its railings there too, and one a storey shorter none there.
                        for rl in crate::railings::sides::risen(&self.model, &before, &changed) {
                            self.model_mut().insert(Element::Railing(rl));
                        }
                        let sunk = crate::railings::sides::sunk(&self.model, &before, &changed);
                        if !sunk.is_empty() {
                            // One that can't go (pinned) stays, and draws nothing.
                            let _ = crate::commands::delete_ids(self, &sunk);
                        }
                    }
                }
                // A library in step needs nothing; after a verified model, what the command changed says whether it is.
                let in_step = if verified { self.model.library_in_step_since(&before) } else { self.model.library_in_step() };
                #[cfg(test)]
                if verified {
                    assert_eq!(in_step, self.model.library_in_step(), "library_in_step_since differs after `{}` {params}", cmd.id);
                }
                if !in_step {
                    // After a verified model, what the command changed is synced; else (or when more than elements
                    // changed) the whole library.
                    #[cfg(test)]
                    let oracle = verified.then(|| sync_oracle(&self.model, &before));
                    if !(verified && self.model_mut().sync_since(&before)) {
                        self.model_mut().sync_library();
                    }
                    #[cfg(test)]
                    if let Some(Some((incremental, whole))) = oracle {
                        assert!(
                            incremental.elements.iter().eq(whole.elements.iter()) && incremental.library.parts().eq(whole.library.parts()),
                            "the library synced by what `{}` changed isn't as the whole sync makes it",
                            cmd.id
                        );
                        assert!(self.model.library_in_step(), "the library isn't in step after `{}`", cmd.id);
                    }
                }
                // A curtain wall's thickness and the walls in its cells follow what this changed.
                let lost = if verified && !crate::curtain::may_be_out_of_date(&self.model, &before) {
                    Vec::new()
                } else if crate::curtain::out_of_date(&self.model) {
                    crate::curtain::sync(self.model_mut())
                } else {
                    Vec::new()
                };
                // A room frozen keeps the boundary it has now; one thawed lets it go. After a verified model, only a room the
                // command changed can be either.
                let unsettled = |e: &Element| matches!(e, Element::Room(r) if r.frozen != r.kept.is_some());
                let unsettled = match (verified, self.model.changed_since(&before)) {
                    (true, crate::ids::Changed::Ids(ids)) => ids.iter().any(|id| self.model.elements.get(*id).is_some_and(unsettled)),
                    _ => self.model.elements.values().any(unsettled),
                };
                if unsettled {
                    self.model_mut().keep_rooms();
                }
                // A family whose origin the command moved (a reload, an edit of its planes) moves its instances by as much, so
                // they stay where they stand (O1); a project the command replaced was settled as it was read.
                if !REPLACES.contains(&cmd.id) {
                    let settled = !self.model.origins_unsettled(&before);
                    if !settled {
                        self.model_mut().settle_origins(Some(&before));
                    }
                }
                // A hosted component goes where its plane is, or onto its plane where the command moved it.
                let unsettled = self.model.unsettled(Some(&before));
                if !unsettled.is_empty() {
                    self.model_mut().settle(unsettled);
                }
                // A 3D view's work plane on a reference plane goes where the plane is; the plane gone, it stays, dissociated.
                if !self.model.unsettled_work_planes().is_empty() {
                    self.model_mut().settle_work_planes();
                }
                // Grids, levels and views on a scope box follow it, and what the command put on one or changed meets it.
                if cmd.undoable {
                    crate::scope_box::keep(self, &before, verified);
                }
                // An elevation that looks at a reference looks at it from wherever the command left its mark.
                if cmd.undoable {
                    crate::elevation::keep(self, &before, verified);
                }
                // A dimension to a wall layer or a family's part the command took away loses it, and the reply warns.
                let (mut layer_notes, dimensions_lost) =
                    if cmd.undoable { crate::dims::drop_lost_lines(self, &before) } else { Default::default() };
                if !dimensions_lost.is_empty() && v.is_object() {
                    v["dimensions_lost"] = json!(dimensions_lost);
                }
                // The roofs that follow their walls in this command, whose edges are numbered again.
                let mut followed_roofs = crate::pick_walls::Roofs::new();
                // Locked and equal dimensions moved what they measure to as the command moved it.
                if cmd.undoable {
                    let redrawn = redraws(cmd.id, params);
                    // A pattern's lock ends where the command itself laid the pattern elsewhere, seen before anything follows it.
                    crate::fills::lock::by_hand(self, &before);
                    crate::constraints::keep(self, &before)?;
                    // One that was locked to what the command deleted is no longer, and the reply says so.
                    let (said, unlocked) = crate::dims::unlocked(&self.model, &before);
                    if !unlocked.is_empty()
                        && let Some(list) = v.as_object_mut().map(|o| o.entry("dimensions_lost").or_insert_with(|| json!([])))
                        && let Some(list) = list.as_array_mut()
                    {
                        list.extend(unlocked);
                    }
                    layer_notes.extend(said);
                    // Once the locks have moved what they hold, a roof's fascias and gutters keep to its eaves where the command
                    // changed its footprint: by where they lie where it gave the outline again, else travelling with their edges.
                    crate::fascia::keep(self, &before, redrawn);
                    crate::gutter::keep(self, &before, redrawn);
                    // A floor's Pick Walls lines follow the walls the command changed, the locks' moves too, in its step (#680),
                    // and a roof's, with what it holds by its edges' numbers: its fascias and gutters too, so this comes after `keep`.
                    let followed = crate::pick_walls::follow(self, &before)?;
                    layer_notes.extend(followed.said);
                    followed_roofs = followed.roofs;
                    // An eave made a gable under its fascia: the board runs up it now, and the reply says so.
                    let turned = crate::fascia::rake::turned(&self.model, &before);
                    if !turned.is_empty() && v.is_object() {
                        v["fascias_on_rakes"] = json!(turned);
                    }
                    // A soffit's locked lines follow the roof edges and wall faces they are locked to, as the roofs stand now.
                    crate::soffit::keep(self, &before, redrawn, &followed_roofs);
                    // A downspout keeps to its gutter and its wall; the reply says what became of one that couldn't.
                    let drained = crate::downspout::keep(self, &before, redrawn, &followed_roofs);
                    if !drained.is_empty()
                        && let Some(o) = v.as_object_mut()
                    {
                        o.insert("downspouts".into(), Value::Array(drained));
                    }
                    // A truss follows its roof; the reply names the ones left with something to say, as with no room under it.
                    let trusses = crate::truss::said(&self.model, &before);
                    if !trusses.is_empty()
                        && let Some(o) = v.as_object_mut()
                        && !o.contains_key("trusses")
                    {
                        o.insert("trusses".into(), Value::Array(trusses));
                    }
                    // A room's own floor and ceiling follow its boundary, on the levels the command changed.
                    crate::rooms::follow(self, &before)?;
                    // A hardscape on a toposolid lies on it again where the command reshaped the ground.
                    crate::site::hardscape::follow(self, &before)?;
                    // The curbs along a host's edges go with them.
                    let change = match cmd.id {
                        _ if redrawn => crate::site::curb::Change::Redrawn,
                        "mirror" => crate::site::curb::Change::Mirrored,
                        _ => crate::site::curb::Change::Other,
                    };
                    crate::site::curb::follow(self, &before, change)?;
                    // A framing system of beams lays them again where what it lays changed: its settings, its type, its contour,
                    // the floor it is on or its level. What it laid is made in the session's phase and option, as the command's.
                    if !REPLACES.contains(&cmd.id) && crate::framing::beams::keep(self, &before)? && !SPLITS.contains(&cmd.id) {
                        self.stamp(first_new, COPIES.contains(&cmd.id));
                    }
                    // Tests hold that to what following every level makes.
                    #[cfg(test)]
                    {
                        let mut whole = self.clone();
                        crate::rooms::follow_all(&mut whole)?;
                        assert!(
                            whole.model.elements.iter().eq(self.model.elements.iter()),
                            "the floors and ceilings of rooms followed by what `{}` changed aren't as following every level makes them",
                            cmd.id
                        );
                    }
                    // An array's items held to it: gone ones leave places, moved ones move or respace it.
                    crate::array::keep(self, &before)?;
                    // A valve box has the valves it asks for, each in its place, whatever moved, resized or recounted it.
                    if !REPLACES.contains(&cmd.id) {
                        crate::irrigation::boxes::keep(self, &before)?;
                    }
                    // A pattern locked to a line goes where that is now, after all that may move it.
                    crate::fills::side::keep(self, &before);
                    crate::fills::slope::keep(self, &before, redrawn, &followed_roofs)?;
                    crate::fills::lock::keep(self, &before, redrawn, &followed_roofs);
                    // A group moved is placed again from its type; one changed from inside is a conflict.
                    // What it placed has parts and members of types to give ids.
                    if crate::groups::keep(self, &before, first_new)? && !self.model.library_in_step() {
                        self.model_mut().sync_library();
                    }
                    // The holes of the dormer cuts whose roofs or walls ended up changed, worked out last, from where they stand.
                    let left_out = crate::dormer_cut::keep(self, &before, redrawn)?;
                    // A copy whose cut couldn't come with it doesn't say it did.
                    if !left_out.is_empty()
                        && let Some(ids) = v.get_mut("ids").and_then(Value::as_array_mut)
                    {
                        ids.retain(|x| !x.as_u64().is_some_and(|x| left_out.contains(&x)));
                    }
                    // Automatic door-position dimensions follow the door, its host wall or a wall on its level.
                    if !REPLACES.contains(&cmd.id) && !matches!(cmd.id, "undo" | "redo") {
                        crate::door_dims::keep(self, &before, verified);
                        crate::building_dims::keep(self, &before, verified);
                    }
                    // Area lines go where the walls they were taken from went.
                    v = crate::commands::follow_area_lines(self, &before, v);
                    // Fittings at the joints the command touched (`routing::solve`): placed, changed or taken away, and the
                    // runs a branch ends on split at its tee.
                    let fitted = crate::routing::solve::keep(self, &before)?;
                    if (!fitted.is_empty() || !fitted.warnings.is_empty())
                        && let Some(o) = v.as_object_mut()
                        && !o.contains_key("fittings")
                    {
                        o.insert("fittings".into(), fitted.json());
                    }
                    // Tests hold that to what solving every joint makes: nothing more to do.
                    #[cfg(test)]
                    if crate::routing::solve::active(&self.model) && crate::routing::solve::any_routed(&self.model) {
                        let mut whole = (*self.model).clone();
                        let more = crate::routing::solve::solve_all(&mut whole);
                        assert!(
                            more.is_empty(),
                            "the fittings solved where `{}` reached aren't as solving every joint makes them: {more:?}",
                            cmd.id
                        );
                    }
                    // A sheet's title block is its sheet type's: placed, changed or taken off as the command changed either.
                    let unkept = crate::sheet::title_blocks_unkept(&self.model, &before);
                    if !unkept.is_empty() {
                        crate::sheet::keep_title_blocks(self.model_mut(), &unkept);
                        if !self.model.library_in_step() {
                            self.model_mut().sync_library();
                        }
                    }
                }
                // What was issued stays as it was issued.
                if cmd.undoable && !REPLACES.contains(&cmd.id) {
                    crate::revisions::guard(&before, &self.model)?;
                }
                // A stair type's nosing and cove drawn by profiles stand out as far as those do now.
                if cmd.undoable
                    && !(self.model.families.same_allocation(&before.families) && self.model.types.same_allocation(&before.types))
                {
                    let changed: Vec<_> = self
                        .model
                        .types
                        .stair
                        .iter()
                        .filter(|(_, t)| t.nosing_profile.is_some() || t.cove_profile.is_some())
                        .filter_map(|(n, t)| {
                            let mut t = t.clone();
                            crate::stairs::trim::sized(&self.model, &mut t).then(|| (n.clone(), t))
                        })
                        .collect();
                    if !changed.is_empty() {
                        self.model_mut().types.stair.extend(changed);
                    }
                }
                // A stair copied with its number gets the next, as a copied door does.
                if cmd.undoable && !REPLACES.contains(&cmd.id) {
                    let copied = crate::stairs::numbers::copied(&self.model, &before);
                    if !copied.is_empty() {
                        crate::stairs::numbers::give(self.model_mut(), &copied)?;
                    }
                }
                // A hanger goes with what it holds, and its rod reaches what is over it now.
                if cmd.undoable {
                    let hung = self.model.unsettled_hangers(Some(&before));
                    if !hung.is_empty() {
                        self.model_mut().settle(hung);
                    }
                    // Tests hold what the command reached to what working out every hanger makes.
                    #[cfg(test)]
                    assert!(
                        self.model.unsettled_hangers(None).is_empty(),
                        "the hangers worked out where `{}` reached aren't as working out every hanger makes them",
                        cmd.id
                    );
                }
                // Paint on a face a family's form no longer has (its line or cutter gone) goes with the edit that took the face
                // away, in its step: a file never holds a key that names nothing. The reply says what went, as it does a
                // component's (`paint_dropped`: `{family, at}`, `at` the paint's place in the family, as a file names it).
                let mut family_dropped: Vec<Value> = Vec::new();
                if cmd.undoable && !self.model.families.same_allocation(&before.families) {
                    let painted: Vec<String> = self
                        .model
                        .families
                        .iter()
                        .filter(|(n, f)| f.painted() && before.families.get(*n) != Some(*f))
                        .map(|(n, _)| n.clone())
                        .collect();
                    for name in painted {
                        let mut f = self.model.families.get(&name).cloned().unwrap_or_default();
                        let gone = f.drop_paint_since(before.families.get(&name), &|_| true);
                        if !gone.is_empty() {
                            if cmd.id == "family"
                                && v.get("name").and_then(Value::as_str) == Some(name.as_str())
                                && v.get("family").is_some()
                            {
                                v["family"] = json!(f);
                            }
                            family_dropped.extend(gone.iter().map(|at| json!({"family": name, "at": at})));
                            self.model_mut().families.insert(name, f);
                        }
                    }
                }
                // A component's paint of a face its family no longer has (the form, its line or its cutter gone, or the
                // component now of another family) goes in the same step, and the reply says so.
                let mut dropped = family_dropped;
                if cmd.undoable {
                    dropped.extend(self.drop_dead_face_paint(&before));
                }
                // A tag whose host is of another kind now takes that kind's type.
                if cmd.undoable && !REPLACES.contains(&cmd.id) {
                    crate::tag_drawn::touched(self, &before, cmd.id);
                }
                let retyped = if cmd.undoable { crate::tag_types::keep(self, &before) } else { None };
                // A material's names the layer that is the same in its host's type now.
                let layered = if cmd.undoable { crate::tag_parts::keep(self, &before) } else { Vec::new() };
                // A tag whose host went names another of its kind there, as does one a delete took that can still be undone.
                let mut retagged = Vec::new();
                let mut drawn = crate::tag_drawn::Did::default();
                if cmd.undoable && !REPLACES.contains(&cmd.id) {
                    let named = if cmd.id == "delete" {
                        crate::commands::ids_param("delete", &before, params).unwrap_or_default().into_iter().collect()
                    } else {
                        std::collections::BTreeSet::new()
                    };
                    crate::tag_hosts::turn(self, &before);
                    (retagged, self.tags_gone) = crate::tag_hosts::keep(self, &before, &named);
                    // What was drawn in a plan that tags its kind has a tag there, unless it has one by now.
                    drawn = crate::tag_drawn::keep(self, &before, cmd.id);
                }
                // Each component's shared nested instances as the elements they are now (T6b).
                if let Some(c) = self.model.nested_changes_since(Some(&*before)) {
                    self.model_mut().apply_nested(c);
                }
                // Tests hold what was worked out again where the command reached to what working out every component makes.
                #[cfg(test)]
                assert!(
                    self.model.nested_changes().is_none(),
                    "the shared nested elements worked out where `{}` reached aren't as working out every component makes them",
                    cmd.id
                );
                // What was made or changed must be as a sketch of it solves too (an outline that is simple), which a file
                // from before may break; Insert from File and a library of the user's bring in what they find.
                // (Before the check, which would name a bow tie of no area by that, not by what to redraw.)
                // A family made or changed says only names it has in its formulas, which a file from before may break.
                let edited = if cmd.undoable && !matches!(cmd.id, "insert" | "starters") {
                    self.model.check_edits(&before, cmd.id, params).and_then(|()| crate::family::check_family_edits(&self.model, &before))
                } else {
                    Ok(())
                };
                edited
                    .and_then(|()| {
                        #[cfg(test)]
                        {
                            self.checks += 1;
                        }
                        let checked = if verified { self.model.check_changed(&before) } else { self.model.check() };
                        // Tests hold the two to the same answer after every command they run.
                        #[cfg(test)]
                        if verified {
                            let full = self.model.check();
                            assert_eq!(checked, full, "check_changed differs from check after `{}` {params}", cmd.id);
                        }
                        checked
                    })
                    .and_then(|()| {
                        // What is drawn of a view on a sheet stays put when its frame grows or shrinks, whatever changed it. Only
                        // now, of a model that passes: a view is measured by what it draws, and what is refused may not draw.
                        if !cmd.undoable || REPLACES.contains(&cmd.id) {
                            return Ok(());
                        }
                        let still = self.kept_still(&before, &self.model);
                        if still.is_empty() {
                            return Ok(());
                        }
                        let checked = Arc::clone(&self.model);
                        along = crate::sheet::stand(self.model_mut(), still);
                        self.model.check_changed(&checked)
                    })
                    .and_then(|()| crate::cowork::leased(self, &before))
                    .map(|()| {
                        crate::paint::say_dropped(
                            crate::curtain::warned(warn(crate::curtain::warn_of_lost(v, &lost), &layer_notes), retyped),
                            dropped,
                        )
                    })
                    .map(|v| crate::tag_parts::say(v, &layered))
                    .map(|v| crate::tag_drawn::say(crate::tag_hosts::say(v, &retagged), &self.model, &drawn))
                    // An area whose wall this moved keeps the number it had: said, never left to be found.
                    .map(|v| if cmd.undoable { crate::areas::warn_of_left(v, &self.model, &before) } else { v })
                    .map(|v| if cmd.undoable { crate::fills::lock::say_unlocked(v, &self.model, &before) } else { v })
                    .map(|v| {
                        let redrawn = redraws(cmd.id, params);
                        if cmd.undoable { crate::fills::slope::say_dropped(v, &self.model, &before, redrawn, &followed_roofs) } else { v }
                    })
            });
        let tags = std::mem::take(&mut self.tags_gone);
        match result {
            Err(e) => {
                // A refused command changes nothing: not the model, nor the phase and the option it asked the session for, nor the
                // group in Edit Group (a `finish_group` whose group can't be is finished once it is put right).
                self.model = before;
                self.make_in(session);
                self.group_edit = editing;
                Err(e)
            }
            Ok(v) => {
                // A project opened or created is saved as the session leaves it: the post-processing above may have called
                // `model_mut` (a `resolve`, a sync), which copies the model away from the baseline `open_at`/`new_at` marked.
                // So is one whose save took in the keynotes others synced into its file.
                if matches!(cmd.id, "open" | "new") || (cmd.id == "save" && !v["keynotes_taken_in"].is_null()) {
                    self.mark_saved();
                }
                self.verified = Some(Arc::clone(&self.model));
                // A command that replaces the project leaves a fresh baseline: the engine's own tidying after it
                // (resolve, sync_library, room floors) may have copied the model since the command marked it saved.
                if REPLACES.contains(&cmd.id) {
                    self.mark_saved();
                }
                if cmd.undoable && !Arc::ptr_eq(&before, &self.model) {
                    let step = self.stamped(Step { checked: verified, tags, along, ..Step::new(cmd.label, &before, &self.model) });
                    before.derived.forget();
                    self.undo.push((step, before));
                    if self.undo.len() > UNDO_LIMIT {
                        self.undo.remove(0);
                        self.dropped += 1;
                    }
                    self.redo.clear();
                }
                Ok(v)
            }
        }
    }

    /// [`Session::execute`] of a command a plugin registered. The plugin's closure runs the function in its
    /// sandbox and wraps it in its own transaction; here the model is only guarded, as for any command.
    fn execute_external(&mut self, cmd: ExternalCommand, name: &str, params: &Value) -> Result<Value, String> {
        let named = named(&self.model, name, params);
        let params = named.as_ref().unwrap_or(params);
        let before = Arc::clone(&self.model);
        let verified = self.verified.clone();
        let (undo, redo, session) = (self.undo.clone(), self.redo.clone(), self.made_in());
        let result = catch_unwind(AssertUnwindSafe(|| (cmd.run)(self, params)))
            .unwrap_or_else(|p| Err(format!("internal error in `{name}`: {}", panic_text(p.as_ref()))))
            .and_then(|v| {
                if Arc::ptr_eq(&before, &self.model) {
                    return Ok(v);
                }
                self.model_mut().resolve();
                if self.model.print_sets_dangle() {
                    self.model_mut().prune_print_sets();
                }
                // A view deleted leaves the browser's folders.
                if self.model.browser_dangles() {
                    self.model_mut().prune_browser();
                }
                // A print set deleted leaves the publishing sets it was in.
                if self.model.publish_sets_dangle() {
                    self.model_mut().prune_publish_sets();
                }
                crate::revisions::settle(self, &before);
                crate::text::flow::settle(self, &before);
                crate::revisions::guard(&before, &self.model)?;
                self.model_mut().sync_library();
                if let Some(c) = self.model.nested_changes_since(Some(&*before)) {
                    self.model_mut().apply_nested(c);
                }
                // Tests hold what was worked out again where the command reached to what working out every component makes.
                #[cfg(test)]
                assert!(
                    self.model.nested_changes().is_none(),
                    "the shared nested elements worked out where `{}` reached aren't as working out every component makes them",
                    name
                );
                self.model.check().and_then(|()| crate::cowork::leased(self, &before)).map(|()| v)
            });
        match result {
            Err(e) => {
                self.model = before;
                self.make_in(session);
                (self.undo, self.redo) = (undo, redo);
                self.verified = verified;
                Err(e)
            }
            Ok(v) => {
                self.verified = Some(Arc::clone(&self.model));
                Ok(v)
            }
        }
    }

    /// [`Session::execute_external`] of a session that may only read: what the plugin changed is taken back and refused.
    fn execute_external_checked(&mut self, cmd: ExternalCommand, name: &str, params: &Value) -> Result<Value, String> {
        let Some(how) = self.read_only else { return self.execute_external(cmd, name, params) };
        let kept = Kept::of(self);
        let result = self.execute_external(cmd, name, params);
        kept.keep(self).map_err(|()| format!("`{name}` would change the project, {READ_ONLY}: {how}")).and(result)
    }

    /// Whether the model now is the one the last command left that passed the check, so the next checks only what it changes.
    #[cfg(test)]
    pub(crate) fn verified_now(&self) -> bool {
        self.verified.as_ref().is_some_and(|v| Arc::ptr_eq(v, &self.model))
    }

    /// Runs `f` as a session that may only read ([`Session::read_only`]), `how` saying what would let it edit, unless the
    /// session already says; then gives the session back as it was. What `f` changed of the project, however it got at it, is
    /// taken back and refused too.
    pub fn reading<T>(&mut self, how: &'static str, f: impl FnOnce(&mut Session) -> Result<T, String>) -> Result<T, String> {
        let was = self.read_only;
        let how = *self.read_only.get_or_insert(how);
        let kept = Kept::of(self);
        let result = catch_unwind(AssertUnwindSafe(|| f(self)))
            .unwrap_or_else(|p| Err(format!("internal error while reading: {}", panic_text(p.as_ref()))));
        self.read_only = was;
        kept.keep(self).map_err(|()| format!("that would change the project, {READ_ONLY}: {how}")).and(result)
    }

    /// Run a script: one command per line, `id` or `id {json params}`; `#` starts a comment. A line may be named,
    /// `@name = id {json params}`, and a later line's params point at what an earlier one returned ([`refer`]): `@name`,
    /// `$last` (the line before), `$-2` (the one before that), each its reply's `id`, or a field of it, `@name.ids.0`.
    /// Stops at the first failing line, naming it; the lines before it stay done.
    pub fn script(&mut self, text: &str) -> Result<Vec<Value>, String> {
        let mut out = Vec::new();
        // Each name, the line it names: its place in `out` and its line number.
        let mut names: Vec<(&str, usize, usize)> = Vec::new();
        for (n, line) in text.lines().enumerate() {
            let at = |e: String| format!("line {}: {e}", n + 1);
            let Some(ScriptLine { name, command: id, params: rest }) = script_line(line).map_err(at)? else { continue };
            if let Some(&(_, _, first)) = names.iter().find(|(m, _, _)| Some(*m) == name) {
                return Err(at(format!("`@{}` already names line {first}", reference_text(name.unwrap_or_default()))));
            }
            let params = if rest.trim().is_empty() {
                json!({})
            } else {
                serde_json::from_str(rest).map_err(|e| at(format!("bad JSON after `{id}`: {e}")))?
            };
            let params = refer(&params, &out, &names).map_err(|e| format!("line {} ({id}): {e}", n + 1))?;
            out.push(self.execute(id, &params).map_err(|e| format!("line {} ({id}): {e}", n + 1))?);
            if let Some(name) = name {
                names.push((name, out.len() - 1, n + 1));
            }
        }
        Ok(out)
    }

    /// [`Session::script`] all or nothing: a line that fails takes back the lines before it, and one that goes through is
    /// one undo step, `Script`.
    pub fn script_atomic(&mut self, text: &str) -> Result<Vec<Value>, String> {
        self.transaction("Script", |s| s.script(text))
    }

    /// [`Session::script_atomic`] tried and taken back: what the script would make, change and take away, element by element,
    /// whether it would change anything else (the library, the phases, the settings), and the warnings the model would then
    /// have, with each line's result. The project, its history, the phase and option things are made in and its file are left
    /// as they were, and the next id with them. Except for validated central-folder inputs, a dry run touches no file and keeps the history: a line that would open, write
    /// or name a file (a `path` or `save`), start or replace the project, save, undo or redo is refused as it comes, with the params
    /// it is given (a named line's and a reference's too), before it runs; the lines before it are taken back with the rest.
    /// It only reads the project, so a session that may only read ([`Session::read_only`]) may try a script too.
    /// Whether a dry run is under way: no command may touch a file or the history.
    pub fn in_dry_run(&self) -> bool {
        self.dry_run
    }

    pub fn script_dry_run(&mut self, text: &str) -> Result<Value, String> {
        let kept = Kept::of(self);
        let read_only = self.read_only.take();
        let dry_run = std::mem::replace(&mut self.dry_run, true);
        let result = self.script_atomic(text);
        let after = Arc::clone(&self.model);
        (self.read_only, self.dry_run) = (read_only, dry_run);
        // The project as it was, whatever the script did to it; what a dry run says is only what it would do.
        let _ = kept.keep(self);
        let results = result?;
        Ok(dry_diff(&self.model, &after, results))
    }

    /// Cuts `text` at its file commands: each run between them is a part (one undo step), and every `save`, `open` or `new`
    /// is a barrier the plan runs in order. With `allow_files` false (a script from outside a window) a file command is
    /// refused; with it (Manage > Run Script) the paths are checked and the steps built, and nothing runs. A relative path
    /// is from the project's folder, or from the process's when the session has no file.
    pub fn script_plan(&self, text: &str, allow_files: bool) -> Result<ScriptPlan, String> {
        let mut plan = ScriptPlan::default();
        let mut part = ScriptPart::default();
        // Lines in `part.text` so far, so a line's number stays the script's.
        let mut have = 0usize;
        // The names earlier parts gave, which no reference may cross a barrier to.
        let mut earlier: Vec<String> = Vec::new();
        let mut named: Vec<String> = Vec::new();
        let mut commands = 0usize;
        let mut after_barrier = false;
        let mut replacing_line: Option<usize> = None;
        // What the session's file and dirtiness will be once the steps before this one have run.
        let mut planned_path = self.path.clone();
        let mut planned_dirty = self.dirty();
        for (n, line) in text.lines().enumerate() {
            let number = n + 1;
            let at = |e: String| format!("line {number}: {e}");
            let Some(ScriptLine { name, command, params: rest }) = script_line(line).map_err(at)? else {
                while have < number - 1 {
                    part.text.push('\n');
                    have += 1;
                }
                part.text.push_str(line);
                part.text.push('\n');
                have = number;
                continue;
            };
            let id = find(command).map_or(command, |c| c.id);
            // A file command's params must be read here to know its path; other lines are read when they run, so a bad one
            // does not stop the parts before it, and the plan only reads them to see what they refer to.
            let params = if rest.trim().is_empty() { Some(json!({})) } else { serde_json::from_str(rest).ok() };
            if matches!(id, "save" | "open" | "new") {
                let params = params.ok_or_else(|| {
                    let e = serde_json::from_str::<Value>(rest).err().map_or_else(String::new, |e| e.to_string());
                    at(format!("bad JSON after `{command}`: {e}"))
                })?;
                if !allow_files {
                    let what = if id == "save" { "write a file" } else { "replace the project" };
                    return Err(at(format!(
                        "`{id}` would {what}, and a script from outside the window touches no file and keeps the history: run it \
                         with Manage > Run Script"
                    )));
                }
                let step = self.file_step(id, &params, &planned_path).map_err(at)?;
                // What the part before it would leave, which the file command's auto-save depends on.
                if part.changes {
                    planned_dirty = true;
                }
                // Only the steps up to the first `open`/`new` are checked here: Try stops there, and a path after it is the
                // new project's business, so an error there cannot stop the open before it.
                let saved_current =
                    if replacing_line.is_none() { self.check_file_step(&step, &planned_path, planned_dirty).map_err(at)? } else { None };
                match &step {
                    FileStep::Save { path } if save_is_clean(path) => {
                        planned_path = Some(path.clone());
                        planned_dirty = false;
                    }
                    FileStep::Open { path, .. } => {
                        planned_path = opened_path(path);
                        planned_dirty = false;
                    }
                    FileStep::New { path, .. } => {
                        planned_path = path.clone();
                        planned_dirty = false;
                    }
                    _ => {}
                }
                plan.steps.push(PlanStep::Part(std::mem::take(&mut part)));
                let replaces = step.replaces_project();
                plan.steps.push(PlanStep::File(FileCheck { line: number, step, saved_current }));
                earlier.append(&mut named);
                commands = 0;
                after_barrier = true;
                if replaces {
                    replacing_line.get_or_insert(number);
                }
                // The new part starts after this line, which itself stays blank.
                for _ in 0..number {
                    part.text.push('\n');
                }
                have = number;
                continue;
            }
            if after_barrier && let Some(params) = &params {
                references_cross(params, &earlier, commands).map_err(at)?;
            }
            while have < number - 1 {
                part.text.push('\n');
                have += 1;
            }
            part.text.push_str(line);
            part.text.push('\n');
            have = number;
            commands += 1;
            part.lines += 1;
            // A command that can change the model (undo and redo included) makes the project dirty for the checks after it.
            if matches!(id, "undo" | "redo") || find(id).is_some_and(|c| c.undoable) {
                part.changes = true;
            }
            if let Some(name) = name {
                named.push(name.to_string());
            }
        }
        plan.steps.push(PlanStep::Part(part));
        plan.untried = match replacing_line {
            Some(line) => count_after(&plan, line),
            None => 0,
        };
        Ok(plan)
    }

    /// Runs a plan as [`Session::script_run_plan`] does: [`ScriptMode::Try`] checks it and changes nothing,
    /// [`ScriptMode::Run`] does it in parts.
    pub fn script_run_plan(&mut self, plan: &ScriptPlan, mode: ScriptMode) -> Result<ScriptReport, String> {
        match mode {
            ScriptMode::Try => self.try_script_plan(plan),
            ScriptMode::Run => self.run_script_plan(plan),
        }
    }

    /// `plan` tried: every part before the first `open`/`new` runs as a dry run, cumulatively, so a later part sees what the
    /// earlier ones would do; the `save` steps are checked but not written, and the first `open`/`new` is checked and then the
    /// rest is left untried. The project, its history and its file are as they were.
    fn try_script_plan(&mut self, plan: &ScriptPlan) -> Result<ScriptReport, String> {
        let kept = Kept::of(self);
        let read_only = self.read_only.take();
        let dry_run = std::mem::replace(&mut self.dry_run, true);
        let mut results = Vec::new();
        let mut report = ScriptReport::default();
        let result: Result<(), String> = (|| {
            for step in &plan.steps {
                match step {
                    PlanStep::Part(part) if part.lines > 0 => {
                        results.extend(self.script(&part.text)?);
                        report.lines += part.lines;
                        report.parts += 1;
                    }
                    PlanStep::Part(_) => {}
                    PlanStep::File(check) => {
                        report.lines += 1;
                        if check.step.replaces_project() {
                            break;
                        }
                    }
                }
            }
            Ok(())
        })();
        let after = Arc::clone(&self.model);
        (self.read_only, self.dry_run) = (read_only, dry_run);
        let _ = kept.keep(self);
        result?;
        report.dry = dry_diff(&self.model, &after, results);
        Ok(report)
    }

    /// `plan` run: each part is dry-run on the project as it stands and then run as one undo step, `Script`, and each file
    /// command is done between parts. A file command is never taken back; an error before it leaves it undone, and an error
    /// after `open`/`new` leaves the project they opened.
    fn run_script_plan(&mut self, plan: &ScriptPlan) -> Result<ScriptReport, String> {
        let mut report = ScriptReport::default();
        let mut dry = Vec::new();
        for step in &plan.steps {
            let result = (|| -> Result<(), String> {
                match step {
                    PlanStep::Part(part) if part.lines > 0 => {
                        dry.push(self.script_dry_run(&part.text)?);
                        self.script_atomic(&part.text)?;
                        report.lines += part.lines;
                        report.parts += 1;
                    }
                    PlanStep::Part(_) => {}
                    PlanStep::File(check) => {
                        self.refuse_file_step(check)?;
                        self.run_file_step(check, &mut report)?;
                        report.lines += 1;
                    }
                }
                Ok(())
            })();
            if let Err(e) = result {
                return Err(match done_before(&report) {
                    Some(done) => format!("{e}\n{done}"),
                    None => e,
                });
            }
        }
        report.dry = merge_dry(dry);
        Ok(report)
    }

    /// The file command a line names, read into a [`FileStep`]; its path is absolute, and a `save` with no path uses the one
    /// the steps before it would leave (`planned_path`).
    fn file_step(&self, id: &str, params: &Value, planned_path: &Option<PathBuf>) -> Result<FileStep, String> {
        let text = |key: &str| match params.get(key) {
            None | Some(Value::Null) => Ok(None),
            Some(Value::String(s)) if !s.is_empty() => Ok(Some(s.clone())),
            Some(_) => Err(format!("`{key}` must be a non-empty string")),
        };
        let flag = |key: &str| match params.get(key) {
            None | Some(Value::Null) => Ok(false),
            Some(Value::Bool(b)) => Ok(*b),
            Some(_) => Err(format!("`{key}` must be true or false")),
        };
        match id {
            "save" => {
                let path = match text("path")? {
                    Some(path) => self.absolute(&path),
                    None => {
                        planned_path.as_ref().map(|path| cwd_path(path)).ok_or("`path` is required: this project hasn't been saved yet")?
                    }
                };
                Ok(FileStep::Save { path })
            }
            "open" => {
                let path = text("path")?.ok_or("`path` is required")?;
                Ok(FileStep::Open { path: self.absolute(&path), discard_current: flag("discard_current")? })
            }
            "new" => {
                let path = match (text("file")?, text("path")?) {
                    (Some(file), Some(path)) if file != path => {
                        return Err("give `file` or `path`, not both; they name the same file".into());
                    }
                    (Some(file), _) => Some(self.absolute(&file)),
                    (None, Some(path)) => Some(self.absolute(&path)),
                    (None, None) => None,
                };
                let language = match text("language")? {
                    Some(code) => Some(crate::language::Language::from_code(&code).ok_or_else(|| {
                        let codes = crate::language::Language::ALL.map(crate::language::Language::code).join(", ");
                        format!("`{code}` is no language here; use one of {codes}")
                    })?),
                    None => None,
                };
                Ok(FileStep::New {
                    path,
                    name: text("name")?,
                    overwrite: flag("overwrite")?,
                    discard_current: flag("discard_current")?,
                    language,
                })
            }
            _ => Err(format!("`{id}` is no file command")),
        }
    }

    /// What a file command's path and the project as the steps before it would leave it allow, without doing anything: the
    /// paths it would use, and for `open`/`new` where the changed project would be saved first.
    fn check_file_step(&self, step: &FileStep, planned_path: &Option<PathBuf>, dirty: bool) -> Result<Option<PathBuf>, String> {
        let action = step.command();
        match step {
            FileStep::Save { path } => {
                check_save_path(path)?;
                Ok(None)
            }
            FileStep::Open { path, discard_current } => {
                let saved = if *discard_current { None } else { would_auto_save(action, planned_path, dirty)? };
                check_open_path(path)?;
                Ok(saved)
            }
            FileStep::New { path: Some(path), overwrite, discard_current, .. } => {
                check_new_path(path, *overwrite)?;
                let saved = if *discard_current { None } else { would_auto_save(action, planned_path, dirty)? };
                Ok(saved)
            }
            FileStep::New { path: None, discard_current, .. } => {
                if *discard_current {
                    Ok(None)
                } else {
                    would_auto_save(action, planned_path, dirty)
                }
            }
        }
    }

    /// `path` as an absolute path: from the project's folder when it has a file, else from the process's directory.
    fn absolute(&self, path: &str) -> PathBuf {
        let at = PathBuf::from(path);
        if at.is_absolute() {
            return at;
        }
        if let Some(dir) = self.path.as_deref().and_then(Path::parent).filter(|dir| !dir.as_os_str().is_empty()) {
            return cwd_path(&dir.join(&at));
        }
        std::env::current_dir().map_or(at.clone(), |cwd| cwd.join(&at))
    }

    /// A file command in a run: a read-only session and a Co-Work guest's never do one.
    fn refuse_file_step(&self, check: &FileCheck) -> Result<(), String> {
        let (line, command) = (check.line, check.step.command());
        if let Some(how) = self.read_only {
            return Err(format!("line {line} (`{command}`): `{command}` would use a file, {READ_ONLY}: {how}"));
        }
        if self.no_files {
            return Err(format!(
                "line {line} (`{command}`): `{command}` would read or write a file on the host's machine, which a Co-Work guest \
                 never does: the host opens, imports and saves"
            ));
        }
        Ok(())
    }

    /// Does a file command, and says it in `report`.
    fn run_file_step(&mut self, check: &FileCheck, report: &mut ScriptReport) -> Result<(), String> {
        let at = |e: String| format!("line {} (`{}`): {e}", check.line, check.step.command());
        match &check.step {
            FileStep::Save { path } => {
                crate::commands::save_at(self, Some(path), &json!({})).map_err(at)?;
                report.saved.push(path.clone());
            }
            FileStep::Open { path, discard_current } => {
                let reply = crate::commands::open_at(self, path, *discard_current, &json!({})).map_err(at)?;
                if let Some(saved) = reply["saved_current"].as_str() {
                    report.saved.push(cwd_path(Path::new(saved)));
                }
                report.opened.push(path.clone());
                if reply["template"] != json!(true) {
                    report.recent.push(path.clone());
                }
                report.replaced = true;
            }
            FileStep::New { path: Some(path), name, overwrite, discard_current, language } => {
                let reply = crate::commands::new_at(self, path, name.as_deref(), *overwrite, *discard_current, *language).map_err(at)?;
                if let Some(saved) = reply["saved_current"].as_str() {
                    report.saved.push(cwd_path(Path::new(saved)));
                }
                report.made.push(path.clone());
                report.recent.push(path.clone());
                report.replaced = true;
            }
            FileStep::New { path: None, name, discard_current, language, .. } => {
                if !*discard_current && let Some(saved) = self.auto_save_current("new").map_err(at)? {
                    report.saved.push(saved);
                }
                let language = language.unwrap_or(self.model.language);
                let name = name.clone().filter(|name| !name.is_empty()).unwrap_or_else(|| language.word("Project").into());
                self.reset(Model::new_in(&name, language), None);
                self.mark_saved();
                report.replaced = true;
            }
        }
        Ok(())
    }
}

/// What a dry run would make, change and take away, element by element, whether it would change anything else and the
/// warnings the model would then have.
fn dry_diff(before: &Model, after: &Arc<Model>, results: Vec<Value>) -> Value {
    let (mut made, mut changed, mut removed) = (Vec::new(), Vec::new(), Vec::new());
    let ids: Vec<Id> = match after.elements.changed_since(&before.elements) {
        crate::ids::Changed::Ids(ids) => ids.into_iter().collect(),
        crate::ids::Changed::All => {
            let mut all: Vec<Id> = before.elements.iter().map(|(id, _)| *id).chain(after.elements.iter().map(|(id, _)| *id)).collect();
            all.sort_unstable();
            all.dedup();
            all
        }
    };
    for id in ids {
        match (before.elements.get(id), after.elements.get(id)) {
            (None, Some(e)) => made.push(json!({"id": id, "category": e.category()})),
            (Some(a), Some(b)) if a != b || before.elements.guid(id) != after.elements.guid(id) => {
                changed.push(json!({"id": id, "guid": before.elements.guid(id), "category": b.category()}))
            }
            (Some(a), None) => removed.push(json!({"id": id, "guid": before.elements.guid(id), "category": a.category()})),
            _ => {}
        }
    }
    let other = {
        let mut rest = (**after).clone();
        (rest.elements, rest.next_id) = (before.elements.clone(), before.next_id);
        rest != *before
    };
    json!({
        "dry_run": true, "results": results, "made": made, "changed": changed, "removed": removed, "other_changes": other,
        "warnings": after.warnings(),
    })
}

/// What a run had done when it failed: the parts it fixed and the files it wrote, opened and created.
fn done_before(report: &ScriptReport) -> Option<String> {
    let list = |paths: &[PathBuf]| paths.iter().map(|path| path.display().to_string()).collect::<Vec<_>>().join(", ");
    let mut done = Vec::new();
    if report.parts > 0 {
        done.push(format!("{} parts ran", report.parts));
    }
    if !report.saved.is_empty() {
        done.push(format!("saved {}", list(&report.saved)));
    }
    if !report.opened.is_empty() {
        done.push(format!("opened {}", list(&report.opened)));
    }
    if !report.made.is_empty() {
        done.push(format!("created {}", list(&report.made)));
    }
    (!done.is_empty()).then(|| format!("before the error: {}.", done.join("; ")))
}

/// The parts' dry runs as one, for a status: every part's changes, and the warnings the last would leave.
fn merge_dry(parts: Vec<Value>) -> Value {
    let mut out = json!({
        "dry_run": true, "results": [], "made": [], "changed": [], "removed": [], "other_changes": false, "warnings": []
    });
    for dry in parts {
        for key in ["results", "made", "changed", "removed"] {
            if let (Some(list), Some(more)) = (out.get_mut(key).and_then(Value::as_array_mut), dry.get(key).and_then(Value::as_array)) {
                list.extend(more.iter().cloned());
            }
        }
        if dry["other_changes"] == json!(true)
            && let Some(other) = out.get_mut("other_changes")
        {
            *other = json!(true);
        }
        if let Some(warnings) = dry.get("warnings").and_then(Value::as_array)
            && let Some(out_warnings) = out.get_mut("warnings")
        {
            *out_warnings = Value::Array(warnings.clone());
        }
    }
    out
}

/// Refuses a reference in a part after a file barrier to a name or a result from before it.
fn references_cross(params: &Value, earlier: &[String], commands: usize) -> Result<(), String> {
    fn walk(params: &Value, earlier: &[String], commands: usize) -> Result<(), String> {
        match params {
            Value::String(s) if !s.starts_with("@@") && !s.starts_with("$$") => {
                let (head, _) = s.split_once('.').map_or((s.as_str(), None), |(head, path)| (head, Some(path)));
                if let Some(name) = head.strip_prefix('@').filter(|name| earlier.iter().any(|earlier| earlier == name)) {
                    let name = reference_text(name);
                    return Err(format!("`@{name}` references a line before a file command: references don't cross a file barrier"));
                }
                let back = match head {
                    "$last" => Some(1),
                    _ => head.strip_prefix("$-").and_then(|n| n.parse::<usize>().ok()),
                };
                if back.is_some_and(|back| back > commands) {
                    let reference = reference_text(s);
                    return Err(format!("`{reference}` references a line before a file command: references don't cross a file barrier"));
                }
                Ok(())
            }
            Value::Array(a) => a.iter().try_for_each(|v| walk(v, earlier, commands)),
            Value::Object(o) => o.values().try_for_each(|v| walk(v, earlier, commands)),
            _ => Ok(()),
        }
    }
    walk(params, earlier, commands)
}

/// How many commands a plan still has after `line`.
fn count_after(plan: &ScriptPlan, line: usize) -> usize {
    let mut after = false;
    let mut count = 0;
    for step in &plan.steps {
        match step {
            PlanStep::Part(part) => {
                if after {
                    count += part.lines;
                }
            }
            PlanStep::File(check) => {
                if after {
                    count += 1;
                }
                if check.line == line {
                    after = true;
                }
            }
        }
    }
    count
}

/// Where a project-replacing step would save the project as the steps before it would leave it, or why it could not.
fn would_auto_save(action: &str, path: &Option<PathBuf>, dirty: bool) -> Result<Option<PathBuf>, String> {
    if !dirty {
        return Ok(None);
    }
    match path {
        Some(path) => Ok(Some(cwd_path(path))),
        None => Err(format!("{action}: the current project has never been saved; save it first or pass discard_current: true")),
    }
}

/// `path` made absolute from the process's directory; as it is when already absolute.
fn cwd_path(path: &Path) -> PathBuf {
    if path.is_absolute() { path.to_path_buf() } else { std::env::current_dir().map_or_else(|_| path.to_path_buf(), |cwd| cwd.join(path)) }
}

/// Whether a `save` to `path` writes the project itself, making it clean and its own; a template, a backup and an export are copies.
fn save_is_clean(path: &Path) -> bool {
    let extension = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    !matches!(extension.as_str(), "bimt" | "ifc" | "glb" | "pdf" | "svg" | "png")
}

/// The file a project has after opening `path`: a template and an IFC come in as a new project without one.
fn opened_path(path: &Path) -> Option<PathBuf> {
    let extension = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    (!matches!(extension.as_str(), "bimt" | "ifc")).then(|| path.to_path_buf())
}

/// Whether a `save` path is one this version writes.
fn check_save_path(path: &Path) -> Result<(), String> {
    let extension = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    if !matches!(extension.as_str(), "bimc" | "bimcraft" | "json" | "bimt" | "bimb" | "ifc" | "glb" | "pdf" | "svg" | "png") {
        return Err(format!(
            "save: {}: save writes a project (.bimc, .bimcraft, .json), a template (.bimt), a backup (.bimb) or an export (.ifc, \
             .glb, .pdf, .svg, .png)",
            path.display()
        ));
    }
    check_parent("save", path)
}

/// Whether `path`'s folder is there and it is not a folder itself.
fn check_parent(command: &str, path: &Path) -> Result<(), String> {
    if path.is_dir() {
        return Err(format!("{command}: {} is a folder", path.display()));
    }
    if let Some(parent) = path.parent().filter(|parent| !parent.as_os_str().is_empty())
        && !parent.is_dir()
    {
        return Err(format!("{command}: {}: No such file or directory", path.display()));
    }
    Ok(())
}

/// Whether `path` is a file this version can read.
fn check_open_path(path: &Path) -> Result<(), String> {
    let meta = std::fs::metadata(path).map_err(|e| format!("open: {}: {e}", path.display()))?;
    if !meta.is_file() {
        return Err(format!("open: {}: not a file", path.display()));
    }
    std::fs::File::open(path).map_err(|e| format!("open: {}: {e}", path.display()))?;
    Ok(())
}

/// Whether a `new` may write `path`, before anything is auto-saved.
fn check_new_path(path: &Path, overwrite: bool) -> Result<(), String> {
    let extension = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    if !matches!(extension.as_str(), "bimc" | "bimcraft" | "json") {
        return Err(format!("new: {}: a project is .bimc, .bimcraft or .json; a template is made with `save`", path.display()));
    }
    check_parent("new", path)?;
    if path.exists() && !overwrite {
        return Err(format!("new: {} exists; pass overwrite: true", path.display()));
    }
    Ok(())
}

impl Session {
    /// Run `f` as one undo step named `label`, all or nothing: when it fails, the model, the path, the session's phase
    /// and option and the undo and redo history are as they were before it. Inside, undo reaches back no further than
    /// its start. Files a command wrote meanwhile (`save`, `export`) stay written, and one that replaced the project (`new`,
    /// `open`) left the history it began, so what came after it stays the steps it was.
    pub fn transaction<T>(&mut self, label: &str, f: impl FnOnce(&mut Session) -> Result<T, String>) -> Result<T, String> {
        let before = Arc::clone(&self.model);
        let checked = self.verified.as_ref().is_some_and(|v| Arc::ptr_eq(v, &before));
        let (path, saved, made_in) = (self.path.clone(), self.saved.clone(), self.made_in());
        let remembered = self.tags_gone().cloned().collect();
        let tags_before = std::mem::replace(&mut self.tags_before, remembered);
        let along_before = std::mem::take(&mut self.along_before);
        let (mut undo, redo, resets) = (std::mem::take(&mut self.undo), std::mem::take(&mut self.redo), self.resets);
        let result = catch_unwind(AssertUnwindSafe(|| f(self)))
            .unwrap_or_else(|p| Err(format!("internal error in `{label}`: {}", panic_text(p.as_ref()))));
        self.tags_before = tags_before;
        let along = self.along();
        self.along_before = along_before;
        match result {
            Err(e) => {
                (self.model, self.path, self.saved) = (before, path, saved);
                self.make_in(made_in);
                (self.undo, self.redo) = (undo, redo);
                Err(e)
            }
            Ok(v) if self.resets != resets => Ok(v),
            Ok(v) => {
                // Only an undoable command made a step; one that changed nothing, or only the view of it, makes none here either.
                if self.undo.is_empty() {
                    self.redo = redo;
                } else {
                    let tags = tags_of(self.undo.drain(..));
                    let step = self.stamped(Step { checked, tags, along, ..Step::new(label, &before, &self.model) });
                    before.derived.forget();
                    undo.push((step, before));
                    if undo.len() > UNDO_LIMIT {
                        undo.remove(0);
                        self.dropped += 1;
                    }
                    self.redo.clear();
                }
                self.undo = undo;
                Ok(v)
            }
        }
    }

    /// The undo steps on top of the stack that are named exactly `from`, merged into one named `to`, which goes back to the
    /// model the first of them did. A front end that works in several transactions and wants one step for the whole (an
    /// assistant's turn) names each `from`, then renames at the end; a run of none or of one is only renamed.
    pub fn merge_steps(&mut self, from: &str, to: &str) {
        let run = self.undo.iter().rev().take_while(|(step, _)| step.label == from).count();
        let at = self.undo.len() - run;
        let along = along_of(&self.undo[at..]);
        let mut steps = self.undo.drain(at..);
        let Some((mut first, before)) = steps.next() else { return };
        let mut tags = std::mem::take(&mut first.tags);
        tags.extend(tags_of(steps));
        let step = Step { checked: first.checked, by: first.by, tags, along, ..self.stamped(Step::new(to, &before, &self.model)) };
        before.derived.forget();
        self.undo.push((step, before));
    }

    /// The tags the author's steps took away, the latest first. A step taken back has given its own back; in a Co-Work session,
    /// another person's are theirs.
    pub(crate) fn tags_gone(&self) -> impl Iterator<Item = &crate::tag_hosts::Gone> {
        let steps = self.undo.iter().rev().filter(|(st, _)| !st.undone && st.by == self.author);
        steps.flat_map(|(st, _)| st.tags.iter().rev()).chain(&self.tags_before)
    }

    /// The viewports the history's steps moved only for what they show to stay still ([`crate::sheet::keep_still`]); within a
    /// [`Session::transaction`], its own steps.
    pub(crate) fn along(&self) -> crate::sheet::Along {
        let mut along = self.along_before.clone();
        along.then(&along_of(&self.undo));
        along
    }

    /// `step` numbered, and by the session's author.
    fn stamped(&mut self, step: Step) -> Step {
        self.steps_made += 1;
        Step { by: self.author.clone(), n: self.steps_made, ..step }
    }

    /// Where the history stands, for [`Session::squash`].
    pub fn mark(&self) -> Mark {
        Mark { steps: self.undo.len(), dropped: self.dropped, resets: self.resets }
    }

    /// How many undo steps were made since `mark` and are still there: none in a project opened since.
    pub fn steps_since(&self, mark: &Mark) -> usize {
        if self.resets != mark.resets {
            return 0;
        }
        self.undo.len().saturating_sub(mark.steps.saturating_sub(self.dropped - mark.dropped))
    }

    /// The undo steps made since `mark`, as one named `label`: a run of commands that came one at a time (a PyAddin's,
    /// a frame at a time in the window) and is taken back as one. Fewer than two, or a project replaced since, is left.
    pub fn squash(&mut self, mark: &Mark, label: &'static str) {
        if self.resets != mark.resets {
            return;
        }
        let at = mark.steps.saturating_sub(self.dropped - mark.dropped);
        if self.undo.len() < at + 2 {
            return;
        }
        let mut squashed = self.undo.split_off(at);
        let along = along_of(&squashed);
        let tags = squashed.iter_mut().flat_map(|(st, _)| std::mem::take(&mut st.tags)).collect();
        let (first, before) = squashed.swap_remove(0);
        let step = Step { checked: first.checked, by: first.by, tags, along, ..self.stamped(Step::new(label, &before, &self.model)) };
        self.undo.push((step, before));
    }

    /// What elements from id `first` on, which a command just made, are made in: the session's phase
    /// (the first phase is no value at all, but for a door or window, which would follow its wall) and design
    /// option, and the phase they are taken down in (`demolish`, never one before the phase they were made in).
    /// A name the project no longer has is left out. A copy is made in them whatever it was copied from,
    /// and isn't taken down with its original; anything else holds the phase or the option it was given.
    fn stamp(&mut self, first: Id, copies: bool) {
        use crate::phasing::{CREATED, DEMOLISHED, OPTION};

        if self.phase.is_none() && self.option.is_none() && self.demolish.is_none() || self.model.next_id <= first {
            return;
        }
        let phases = &self.model.phases;
        let phase = self.phase.as_ref().filter(|p| phases.contains(p));
        let is_first = phase == phases.first();
        let phase = phase.cloned().map(Value::String);
        let option = self.option.as_ref().filter(|o| crate::phasing::option_exists(&self.model, o)).cloned().map(Value::String);
        // Taken down in the session's phase, unless that comes before the phase it was made in.
        let demolish = self.demolish.as_ref().and_then(|d| phases.iter().position(|x| x == d).map(|at| (Value::String(d.clone()), at)));
        if phase.is_none() && option.is_none() && demolish.is_none() {
            return;
        }

        // Granting mutable access advances an element's revision. Record actual field changes first.
        let mut updates = Vec::new();
        for (&id, e) in self.model.elements.range(first..) {
            let Some(params) = e.params() else { continue };
            // A part is in the phase and the option of what it is a part of, which is stamped: a copy loses its own.
            if matches!(e, Element::Part(_)) {
                let own = [(CREATED, phase.is_some()), (DEMOLISHED, phase.is_some() || demolish.is_some()), (OPTION, option.is_some())];
                let changes = own.map(|(key, applies)| (copies && applies && params.contains_key(key)).then_some((key, None)));
                if changes.iter().any(Option::is_some) {
                    updates.push((id, changes));
                }
                continue;
            }
            let follows = matches!(e, Element::Door(_) | Element::Window(_));
            let stamp_phase = phase.is_some() && (copies || !params.contains_key(CREATED));
            let stamp_option = option.is_some() && (copies || !params.contains_key(OPTION));
            let created = if is_first && !follows { None } else { phase.as_ref() };
            // The phase it was made in, as stamped: what a demolition in the session's phase is checked against.
            let made = if stamp_phase { created } else { params.get(CREATED) };
            let made = made.and_then(Value::as_str).and_then(|n| phases.iter().position(|x| x == n));
            let (stamp_demolish, demolished) = match &demolish {
                Some((d, at)) if (copies || !params.contains_key(DEMOLISHED)) && made.unwrap_or(0) <= *at => (true, Some(d)),
                _ => (stamp_phase && copies, None),
            };
            let fields =
                [(CREATED, stamp_phase, created), (DEMOLISHED, stamp_demolish, demolished), (OPTION, stamp_option, option.as_ref())];
            let changes = fields.map(|(key, applies, value)| (applies && params.get(key) != value).then_some((key, value)));
            if changes.iter().any(Option::is_some) {
                updates.push((id, changes));
            }
        }
        for (id, changes) in updates {
            let Some(params) = self.model_mut().elements.get_mut(id).and_then(Element::params_mut) else { continue };
            for (key, value) in changes.into_iter().flatten() {
                if let Some(value) = value {
                    params.insert(key.into(), value.clone());
                } else {
                    params.remove(key);
                }
            }
        }
    }

    /// The phase and the design option what a command makes is made in, and the phase it is taken down in.
    pub fn made_in(&self) -> MadeIn {
        MadeIn { phase: self.phase.clone(), option: self.option.clone(), demolish: self.demolish.clone() }
    }

    /// Makes what commands make in `m`'s phase and option, taken down in its phase.
    pub fn make_in(&mut self, m: MadeIn) {
        (self.phase, self.option, self.demolish) = (m.phase, m.option, m.demolish);
    }

    /// Undo (or with `redo`, redo) `count` steps; the reply names the last of them.
    pub(crate) fn step_back(&mut self, redo: bool, count: usize) -> Result<Value, String> {
        let (from, to) = if redo { (&mut self.redo, &mut self.undo) } else { (&mut self.undo, &mut self.redo) };
        let (key, what) = if redo { ("redone", "redo") } else { ("undone", "undo") };
        if from.is_empty() {
            return Err(format!("nothing to {what}"));
        }
        if count == 0 || count > from.len() {
            return Err(format!("`count` must be from 1 to {}, the steps there are to {what}", from.len()));
        }
        let mut label = String::new();
        // Whether the model now passed: the step that comes back to it says so.
        let mut checked = self.verified.as_ref().is_some_and(|v| Arc::ptr_eq(v, &self.model));
        for _ in 0..count {
            let Some((mut step, model)) = from.pop() else { break };
            label = step.label.clone();
            std::mem::swap(&mut step.checked, &mut checked);
            let replaced = std::mem::replace(&mut self.model, model);
            replaced.derived.forget();
            to.push((step, replaced));
        }
        if checked {
            self.verified = Some(Arc::clone(&self.model));
        }
        Ok(json!({ key: label, "count": count }))
    }

    /// Undo (or with `redo`, redo) `count` of `by`'s own steps, all or nothing: what `undo` and `redo` do in a Co-Work session, where
    /// each person takes back their own edits wherever they are in the history. A step is taken back by a new step on top, which
    /// puts what it changed (its elements, and the project's settings if it changed them) as they were before it. That is refused,
    /// and nothing changes, when any of it is no longer as the step left it, since someone else changed it after; the error says
    /// who and what. It is refused too when the model it leaves fails [`Model::check`] (Bo's door in Ana's wall, which her undo
    /// would take away), and then names whose steps came after.
    pub(crate) fn undo_own(&mut self, by: &str, redo: bool, count: usize) -> Result<Value, String> {
        if count == 0 {
            return Err("`count` must be 1 or more".into());
        }
        let kept = (Arc::clone(&self.model), self.verified.clone(), self.undo.clone(), self.steps_made);
        let mut label = String::new();
        for _ in 0..count {
            match self.own_step(by, redo) {
                Ok(l) => label = l,
                Err(e) => {
                    (self.model, self.verified, self.undo, self.steps_made) = kept;
                    return Err(e);
                }
            }
        }
        self.redo.clear();
        Ok(json!({ if redo { "redone" } else { "undone" }: label, "count": count }))
    }

    /// What `by`'s undo (or with `redo`, redo) would take back in a Co-Work session, the next first, as [`Session::undo_own`] takes
    /// them: their edits still standing, or the edits their undos took back, named by those edits. A list's place is the `count`.
    pub fn own_steps(&self, by: &str, redo: bool) -> Vec<&Step> {
        let standing = |st: &Step| st.by.as_deref() == Some(by) && !st.undone;
        let mut list = Vec::new();
        for (st, _) in self.undo.iter().rev() {
            if redo && st.by.as_deref() == Some(by) && st.undoes.is_none() {
                break;
            }
            if standing(st) && st.inverse == redo {
                list.push(self.origin(st));
            }
        }
        list
    }

    /// The edit an undo or a redo goes back to, through the steps it undid, as far as the history still has them.
    fn origin<'a>(&'a self, mut st: &'a Step) -> &'a Step {
        for _ in 0..self.undo.len() {
            match st.undoes.and_then(|n| self.undo.iter().find(|(o, _)| o.n == n)) {
                Some((o, _)) => st = o,
                None => break,
            }
        }
        st
    }

    /// One of [`Session::undo_own`]'s steps; the new step's label.
    fn own_step(&mut self, by: &str, redo: bool) -> Result<String, String> {
        let what = if redo { "redo" } else { "undo" };
        let standing = |st: &Step| st.by.as_deref() == Some(by) && !st.undone;
        // Undo takes their last edit still standing (an edit or a redo); redo their last undo still standing, unless an edit of
        // theirs came after it.
        let at = if redo {
            let edited = self.undo.iter().rposition(|(st, _)| st.by.as_deref() == Some(by) && st.undoes.is_none());
            self.undo.iter().rposition(|(st, _)| standing(st) && st.inverse).filter(|at| edited.is_none_or(|e| e < *at))
        } else {
            self.undo.iter().rposition(|(st, _)| standing(st) && !st.inverse)
        };
        let at = at.ok_or_else(|| format!("nothing of yours to {what}"))?;
        let now = Arc::clone(&self.model);
        let before = Arc::clone(&self.undo[at].1);
        let after = self.undo.get(at + 1).map_or_else(|| Arc::clone(&now), |(_, m)| Arc::clone(m));
        let step = &self.undo[at].0;
        let base = step.label.strip_prefix("Undo ").or_else(|| step.label.strip_prefix("Redo ")).unwrap_or(&step.label).to_string();
        let (mut ids, settings) = after.diff(&before);
        // The viewports it only moved along, for what they show to stay still, may have been moved again so by someone's edit since:
        // they are no part of it then, and stand as what they show asks once it is taken back.
        let along: Vec<Id> = ids.iter().copied().filter(|id| step.along.only(&before, &after, *id)).collect();
        if !Arc::ptr_eq(&now, &after) {
            ids.retain(|id| !along.contains(id));
        }
        // What it changed, as it left it.
        let moved: Vec<Id> = ids
            .iter()
            .copied()
            .filter(|id| now.elements.get(*id) != after.elements.get(*id) || now.elements.guid(*id) != after.elements.guid(*id))
            .collect();
        let resettled = settings && !now.same_settings(&after);
        if !moved.is_empty() || resettled {
            return Err(self.whose(at, &format!("can't {what} your {base}"), &moved, resettled, &now, &after));
        }
        let mut m = (*now).clone();
        if settings {
            let mut back = (*before).clone();
            (back.elements, back.next_id) = (m.elements.clone(), m.next_id);
            // What is worked out from the elements is worked out again.
            back.derived = Default::default();
            m = back;
        }
        for &id in &ids {
            match (before.elements.get(id), before.elements.guid(id)) {
                (Some(e), Some(g)) => m.elements.insert_as(id, g, e.clone())?,
                _ => {
                    m.elements.remove(id);
                }
            }
        }
        // A hanger someone else made since goes with what this puts back, as after a command.
        let hung = m.unsettled_hangers(Some(&now));
        if !hung.is_empty() {
            m.settle(hung);
        }
        let mut still_along = crate::sheet::Along::default();
        let checked = m.check_changed(&now).and_then(|()| {
            let still = self.kept_still(&now, &m);
            if still.is_empty() {
                return Ok(());
            }
            let checked = m.clone();
            still_along = crate::sheet::stand(&mut m, still);
            m.check_changed(&checked)
        });
        if let Err(e) = checked {
            let after_it: Vec<String> = self.undo[at + 1..]
                .iter()
                .filter(|(st, _)| st.by.as_deref() != Some(by))
                .map(|(st, _)| format!("{}'s {}", st.by.as_deref().unwrap_or("someone"), st.label))
                .take(3)
                .collect();
            let after_it = if after_it.is_empty() { String::new() } else { format!(" (after it: {})", after_it.join(", ")) };
            return Err(format!("can't {what} your {base}: {e}{after_it}"));
        }
        let label = format!("{} {base}", if redo { "Redo" } else { "Undo" });
        let (n, inverse) = (step.n, !step.inverse);
        self.undo[at].0.undone = true;
        let checked = self.verified.as_ref().is_some_and(|v| Arc::ptr_eq(v, &now));
        let along = crate::sheet::Along::between(&now, &m, along.into_iter().chain(still_along.ids()));
        let step = Step { by: Some(by.into()), undoes: Some(n), inverse, checked, along, ..self.stamped(Step::new(&label, &now, &m)) };
        now.derived.forget();
        self.undo.push((step, now));
        if self.undo.len() > UNDO_LIMIT {
            self.undo.remove(0);
        }
        // Checked: the command that called this goes straight on, as after a step back.
        self.model = Arc::new(m);
        self.verified = Some(Arc::clone(&self.model));
        Ok(label)
    }

    /// The viewports to move for what is drawn on sheets to stay where it was in `before` ([`crate::sheet::keep_still`]), but those
    /// another person is editing, which are left alone.
    fn kept_still(&self, before: &Model, m: &Model) -> Vec<(Id, crate::geom::P2, crate::geom::P2)> {
        let mut still = crate::sheet::keep_still(before, m);
        let theirs = |g| self.not_along.contains(&g) || self.held.get(&g).is_some_and(|who| self.author.as_ref() != Some(who));
        still.retain(|(id, ..)| !m.elements.guid(*id).is_some_and(theirs));
        still
    }

    /// Why a person's undo of step `at` is refused, `head` first: who last changed what it changed (`moved`, or the settings
    /// when `settings`), by the steps after it.
    fn whose(&self, at: usize, head: &str, moved: &[Id], settings: bool, now: &Model, after: &Model) -> String {
        let things = |ids: &[Id]| {
            let named: Vec<String> = ids
                .iter()
                .take(5)
                .map(|id| format!("{} {id}", now.elements.get(*id).or_else(|| after.elements.get(*id)).map_or("element", |e| e.category())))
                .collect();
            named.join(", ")
        };
        for j in (at + 1..self.undo.len()).rev() {
            let (st, before_j) = &self.undo[j];
            let after_j = self.undo.get(j + 1).map_or(now, |(_, m)| &**m);
            let (ids_j, settings_j) = after_j.diff(before_j);
            let hit: Vec<Id> = moved.iter().copied().filter(|id| ids_j.contains(id)).collect();
            let who = st.by.as_deref().unwrap_or("someone");
            if !hit.is_empty() {
                return format!("{head}: {who} changed {} after it ({who}'s {})", things(&hit), st.label);
            }
            if settings && settings_j {
                return format!("{head}: {who} changed the project's settings after it ({who}'s {})", st.label);
            }
        }
        let what = if moved.is_empty() { "the project's settings".to_string() } else { things(moved) };
        format!("{head}: {what} changed after it")
    }
}

/// A script's line, read.
pub struct ScriptLine<'a> {
    /// The name it is given, `@name = `.
    pub name: Option<&'a str>,
    pub command: &'a str,
    /// The text of its params, JSON, or nothing.
    pub params: &'a str,
}

/// A script's line read; none for a blank line or a comment.
pub fn script_line(line: &str) -> Result<Option<ScriptLine<'_>>, String> {
    let line = line.trim();
    if line.is_empty() || line.starts_with('#') {
        return Ok(None);
    }
    let (name, command) = match line.strip_prefix('@') {
        Some(named) => {
            let (name, command) = named.split_once('=').ok_or("a named line is `@name = command {params}`: the `=` is missing")?;
            let name = name.trim();
            if !is_name(name) {
                return Err(format!("`@{}` isn't a line's name: one is letters, digits, `_` and `-`", reference_text(name)));
            }
            (Some(name), command.trim())
        }
        None => (None, line),
    };
    if command.is_empty() {
        return Err("no command after the line's name".into());
    }
    let (command, params) = command.split_once(char::is_whitespace).unwrap_or((command, ""));
    Ok(Some(ScriptLine { name, command, params }))
}

fn is_name(s: &str) -> bool {
    !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

/// `params` with each string that is a reference put as what it points at, in what the script's lines before returned
/// (`done`, `names` their names: place in `done`, line number). A reference is a whole string: `@name`, `$last` or `$-n`,
/// standing for that reply's `id`, or followed by a path into the reply, `.key` or `.index` (`@walls.ids.0`). A string that
/// begins `@@` or `$$` is itself without the first character; any other string is itself.
fn refer(params: &Value, done: &[Value], names: &[(&str, usize, usize)]) -> Result<Value, String> {
    expand(params, done, names, &mut ScriptBudget { remaining: SCRIPT_EXPANSION_LIMIT }, 1)
}

// A conservative accounting limit for each expanded line: 128 bytes per JSON value plus string/key
// bytes. Charge a whole selected subtree before cloning it, so repeated small references cannot
// amplify an earlier reply without bound. The depth limit also applies to replies from external
// commands, which need not have passed serde_json's input depth limit.
const SCRIPT_EXPANSION_LIMIT: usize = 16 << 20;
const SCRIPT_DEPTH_LIMIT: usize = 128;

struct ScriptBudget {
    remaining: usize,
}

impl ScriptBudget {
    fn take(&mut self, bytes: usize) -> Result<(), String> {
        self.remaining = self
            .remaining
            .checked_sub(bytes)
            .ok_or_else(|| format!("expanded parameters exceed the {SCRIPT_EXPANSION_LIMIT} byte script expansion budget"))?;
        Ok(())
    }

    fn enter(&mut self, depth: usize) -> Result<(), String> {
        if depth > SCRIPT_DEPTH_LIMIT {
            return Err(format!("expanded parameters exceed the script depth limit of {SCRIPT_DEPTH_LIMIT}"));
        }
        self.take(128)
    }

    fn value(&mut self, value: &Value, depth: usize) -> Result<(), String> {
        self.enter(depth)?;
        match value {
            Value::String(s) => self.take(s.len())?,
            Value::Array(a) => {
                for value in a {
                    self.value(value, depth + 1)?;
                }
            }
            Value::Object(o) => {
                for (key, value) in o {
                    self.take(key.len())?;
                    self.value(value, depth + 1)?;
                }
            }
            _ => {}
        }
        Ok(())
    }
}

/// Keep reference diagnostics independent of the size of an earlier reply or a hostile field name.
fn reference_text(text: &str) -> String {
    let mut chars = text.chars();
    let mut out: String = chars.by_ref().take(80).collect();
    if chars.next().is_some() {
        out.push_str("...");
    }
    out
}

fn expand(
    params: &Value,
    done: &[Value],
    names: &[(&str, usize, usize)],
    budget: &mut ScriptBudget,
    depth: usize,
) -> Result<Value, String> {
    Ok(match params {
        Value::String(s) if s.starts_with("@@") || s.starts_with("$$") => {
            budget.enter(depth)?;
            budget.take(s.len() - 1)?;
            Value::String(s[1..].to_string())
        }
        Value::String(s) => {
            let reference = reference_text(s);
            let (head, path) = s.split_once('.').map_or((s.as_str(), None), |(head, path)| (head, Some(path)));
            let target = if let Some(name) = head.strip_prefix('@').filter(|n| is_name(n)) {
                let (_, i, line) = names
                    .iter()
                    .rev()
                    .find(|(m, _, _)| *m == name)
                    .ok_or_else(|| format!("`{reference}`: no line before it is named @{}", reference_text(name)))?;
                Some((*i, format!("line {line}")))
            } else {
                let back = match head {
                    "$last" => Some(1),
                    _ => match head.strip_prefix("$-") {
                        Some(n) => Some(
                            n.parse::<usize>()
                                .ok()
                                .filter(|n| *n > 0)
                                .ok_or_else(|| format!("`{reference}`: a relative reference needs a positive command count, as `$-2`"))?,
                        ),
                        None => None,
                    },
                };
                match back {
                    Some(b) => {
                        let i = done.len().checked_sub(b).ok_or_else(|| format!("`{reference}`: lines run before it: {}", done.len()))?;
                        Some((i, format!("the line {b} back")))
                    }
                    None => None,
                }
            };
            match target {
                None => {
                    budget.value(params, depth)?;
                    params.clone()
                }
                Some((i, which)) => {
                    let mut v = done.get(i).ok_or_else(|| format!("`{reference}`: {which} returned nothing"))?;
                    if path.is_none() {
                        let id = v.get("id").ok_or_else(|| {
                            format!("`{reference}`: {which} returned no `id`; name a field of its reply, as `@name.ids.0`")
                        })?;
                        budget.value(id, depth)?;
                        id.clone()
                    } else {
                        for key in path.unwrap_or_default().split('.') {
                            if key.is_empty() {
                                return Err(format!("`{reference}`: a reference path has an empty field"));
                            }
                            v = match v {
                                Value::Array(a) => key.parse::<usize>().ok().and_then(|k| a.get(k)),
                                _ => v.get(key),
                            }
                            .ok_or_else(|| format!("`{reference}`: what {which} returned has no `{}`", reference_text(key)))?;
                        }
                        budget.value(v, depth)?;
                        v.clone()
                    }
                }
            }
        }
        Value::Array(a) => {
            budget.enter(depth)?;
            Value::Array(a.iter().map(|x| expand(x, done, names, budget, depth + 1)).collect::<Result<_, _>>()?)
        }
        Value::Object(o) => {
            budget.enter(depth)?;
            Value::Object(
                o.iter()
                    .map(|(k, x)| {
                        budget.take(k.len())?;
                        let value = expand(x, done, names, budget, depth + 1)?;
                        Ok((k.clone(), value))
                    })
                    .collect::<Result<_, String>>()?,
            )
        }
        _ => {
            budget.value(params, depth)?;
            params.clone()
        }
    })
}

/// What a session that may only read keeps through a command: its project, its history, its file, the phase and option it makes
/// things in, and how many times it was replaced.
/// What a dry run refuses `cmd` with `params` for, before it runs: replacing the project, saving it, stepping through its history,
/// or any file read or written ([`touches_files`], and a `path` or `save` any command is given).
pub(crate) fn dry_run_refuses(cmd: &Command, params: &Value) -> Option<String> {
    if REPLACES.contains(&cmd.id) {
        return Some("replace the project".into());
    }
    if matches!(cmd.id, "save" | "autosave" | "undo" | "redo") {
        return Some(format!("{} the project", if cmd.id == "autosave" { "save" } else { cmd.id }));
    }
    if let Some(key) = file_key(params) {
        return Some(format!("name a file (`{key}`)"));
    }
    touches_files(cmd, params).map(|files| match files {
        Files::Read => "read a file".to_string(),
        _ => "write a file".to_string(),
    })
}

/// The key of `params` that names a file, whatever the command: `path`, `save` or `file`.
fn file_key(params: &Value) -> Option<&'static str> {
    ["path", "save", "file"].into_iter().find(|key| params.get(key).is_some_and(|v| !v.is_null()))
}

struct Kept {
    model: Arc<Model>,
    /// The model as last saved, so saving a copy in a read-only session leaves the project as dirty as it was.
    saved: Option<Arc<Model>>,
    /// The model the last command left that passed the check, as it was: put back with the model, the next command checks
    /// only what it changes.
    verified: Option<Arc<Model>>,
    path: Option<PathBuf>,
    made_in: MadeIn,
    undo: Vec<(Step, Arc<Model>)>,
    redo: Vec<(Step, Arc<Model>)>,
    resets: usize,
}

impl Kept {
    fn of(s: &Session) -> Kept {
        Kept {
            model: Arc::clone(&s.model),
            saved: s.saved.clone(),
            verified: s.verified.clone(),
            path: s.path.clone(),
            made_in: s.made_in(),
            undo: s.undo.clone(),
            redo: s.redo.clone(),
            resets: s.resets,
        }
    }

    /// Puts the session back as it was kept, and says whether anything had changed but its file: a copy saved as another file
    /// leaves the session with its own, and is no change.
    fn keep(self, s: &mut Session) -> Result<(), ()> {
        let same = (Arc::ptr_eq(&self.model, &s.model) || *self.model == *s.model)
            && (s.made_in() == self.made_in && s.resets == self.resets)
            && (s.undo.len() == self.undo.len() && s.redo.len() == self.redo.len());
        (s.model, s.saved, s.verified, s.path) = (self.model, self.saved, self.verified, self.path);
        s.make_in(self.made_in);
        (s.undo, s.redo, s.resets) = (self.undo, self.redo, self.resets);
        if same { Ok(()) } else { Err(()) }
    }
}

/// Whether two paths name the same file: as the system resolves them where both are there, else as they are written.
pub(crate) fn same_file(a: &Path, b: &Path) -> bool {
    match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        (Ok(a), Ok(b)) => a == b,
        _ => a == b,
    }
}

/// `params` of command `id` with every string that is a library entry's GUID put as the entry's name; none when there's no such
/// string.
fn named(m: &Model, id: &str, params: &Value) -> Option<Value> {
    fn walk(m: &Model, v: &mut Value, kept: &[&str], changed: &mut bool) {
        match v {
            Value::String(s) => {
                if let Some((_, e)) = crate::ids::Guid::parse(s).filter(|g| g.pending().is_none()).and_then(|g| m.library.by_guid(g)) {
                    // A design option's name is `set: option` already.
                    *s = e.name.clone();
                    *changed = true;
                }
            }
            Value::Array(a) => a.iter_mut().for_each(|x| walk(m, x, kept, changed)),
            Value::Object(o) => o.iter_mut().filter(|(k, _)| !kept.contains(&k.as_str())).for_each(|(_, x)| walk(m, x, kept, changed)),
            _ => {}
        }
    }
    // A `guid` field says which thing it is, as a definition for a dictionary does, and `definition` which one a family's parameter is tied to: they stay GUIDs.
    // So do `classify`'s `target` and an answer's `key`, which may be a type's; other commands' fields of those names are named as before.
    let kept: &[&str] = match id {
        "classify" | "classification_answer" => &["guid", "definition", "target", "key"],
        _ => &["guid", "definition"],
    };
    let mut v = params.clone();
    let mut changed = false;
    walk(m, &mut v, kept, &mut changed);
    changed.then_some(v)
}

fn panic_text(p: &(dyn std::any::Any + Send)) -> String {
    p.downcast_ref::<&str>().map(|s| s.to_string()).or_else(|| p.downcast_ref::<String>().cloned()).unwrap_or_else(|| "panic".into())
}

/// The library synced both ways, by what changed since `before` and whole, each new GUID made the same way in order:
/// what the engine holds the incremental sync to in tests. None where the incremental one can't say.
#[cfg(test)]
fn sync_oracle(m: &Model, before: &Model) -> Option<(Model, Model)> {
    let counter = || {
        let mut n = 0u64;
        move |_: &Model, _: Option<&crate::library::Kind>, _: &str| {
            n += 1;
            crate::ids::Guid::seeded(0x5eed, n)
        }
    };
    let mut incremental = m.clone();
    if !incremental.sync_since_with(before, &mut counter()) {
        return None;
    }
    let mut whole = m.clone();
    whole.sync_library_with(&mut counter());
    Some((incremental, whole))
}

#[cfg(test)]
mod stamp_tests {
    use super::Session;
    use crate::{derived::Lookup, graphics::testing::run, phasing};
    use serde_json::json;
    use std::collections::BTreeSet;

    #[test]
    fn a_preview_starts_without_history_and_does_not_assume_its_snapshot_was_checked() {
        let mut s = Session::new();
        let id = s.execute("wall", &json!({"points":[[0,0],[4000,0]]})).unwrap()["ids"][0].clone();
        let mut trial = Session::from_model(s.model.clone());
        assert!(std::sync::Arc::ptr_eq(&trial.model, &s.model));
        assert!(trial.history().is_empty() && !trial.checked());
        trial.execute("move", &json!({"ids":[id],"by":[0,500]})).unwrap();
        assert!(trial.checked());
        assert!(!std::sync::Arc::ptr_eq(&trial.model, &s.model));
        trial.execute("undo", &json!({})).unwrap();
        assert_eq!(trial.model.to_json().unwrap(), s.model.to_json().unwrap());
        assert_eq!(s.history().len(), 1);
    }

    #[test]
    fn phased_walls_keep_the_inserted_ids_and_serialized_undo_history() {
        let mut s = Session::new();
        run(&mut s, "phase", json!({"now": "New Construction"}));
        run(&mut s, "option", json!({"set": "Facade", "options": ["Brick", "Glass"]}));
        run(&mut s, "option", json!({"now": "Facade: Glass"}));
        let before = s.model.to_json().unwrap();
        let _ = s.model.lookup();
        let reply = run(&mut s, "wall", json!({"points": [[0, 0], [4000, 0], [4000, 3000]]}));
        let ids: BTreeSet<_> = reply["ids"].as_array().unwrap().iter().map(|id| id.as_u64().unwrap()).collect();
        assert_eq!(ids.len(), 2);
        for id in &ids {
            let params = s.model.elements.get(*id).unwrap().params().unwrap();
            assert_eq!(params[phasing::CREATED], "New Construction");
            assert_eq!(params[phasing::OPTION], "Facade: Glass");
        }
        let journal = s.model.elements.touched();
        assert_eq!(*s.model.lookup(), Lookup::of(&s.model.elements));
        let after = s.model.to_json().unwrap();
        run(&mut s, "undo", json!({}));
        assert_eq!(s.model.to_json().unwrap(), before);
        run(&mut s, "redo", json!({}));
        assert_eq!(s.model.to_json().unwrap(), after);
        assert_eq!(journal, Some(ids), "the next lookup needs the two new wall ids");
    }

    #[test]
    fn a_stamped_opening_keeps_its_host_reference_in_the_incremental_lookup() {
        let mut s = Session::new();
        let wall = run(&mut s, "wall", json!({"points": [[0, 0], [6000, 0]]}))["ids"][0].as_u64().unwrap();
        run(&mut s, "phase", json!({"now": "Existing"}));
        let guid = s.model.guid(wall);
        assert_eq!(s.model.lookup().referrers(&guid).count(), 0);
        let door = run(&mut s, "door", json!({"wall": wall, "offset": 2000}))["id"].as_u64().unwrap();
        let params = s.model.elements.get(door).unwrap().params().unwrap();
        assert_eq!(params[phasing::CREATED], "Existing");
        let lookup = s.model.lookup();
        assert!(lookup.referrers(&guid).any(|id| id == door));
        assert_eq!(*lookup, Lookup::of(&s.model.elements));
        assert!(s.model.elements.touched().is_some_and(|ids| ids.contains(&door)), "the journal must name the opening");
    }

    #[test]
    fn stamping_an_already_matching_wall_keeps_its_revision() {
        let mut s = Session::new();
        run(&mut s, "phase", json!({"now": "New Construction"}));
        let wall = run(&mut s, "wall", json!({"points": [[0, 0], [4000, 0]]}))["ids"][0].as_u64().unwrap();
        let revision = s.model.elements.revision(wall).unwrap();
        for copies in [false, true] {
            s.stamp(wall, copies);
            assert_eq!(s.model.elements.revision(wall), Some(revision), "unchanged stamp, copies={copies}");
        }
    }
}

#[cfg(test)]
mod named_tests {
    use super::*;

    #[test]
    fn a_background_batch_is_one_undo_step_and_a_redo_brings_it_back() {
        let mut host = Session::new();
        let before = host.model.levels().len();
        let mut worker = Session::new();
        worker.reset_shared(Arc::clone(&host.model), None);
        worker.execute("level", &json!({"elevation": 1200, "name": "From a batch"})).unwrap();
        host.accept_background(worker, "BIMCraft Scripts: Run Script");
        assert_eq!(host.model.levels().len(), before + 1);
        assert_eq!(host.undo_len(), 1, "one batch, one step");
        host.execute("undo", &json!({})).unwrap();
        assert_eq!(host.model.levels().len(), before);
        host.execute("redo", &json!({})).unwrap();
        assert_eq!(host.model.levels().len(), before + 1);

        // A batch that changed nothing adds no step.
        let mut worker = Session::new();
        worker.reset_shared(Arc::clone(&host.model), None);
        host.accept_background(worker, "BIMCraft Scripts: Run Script");
        assert_eq!(host.undo_len(), 1, "a batch that changed nothing is no step");

        // A later batch adds its step on top: the run keeps the earlier one, and an undo takes back only this batch.
        let mut worker = Session::new();
        worker.reset_shared(Arc::clone(&host.model), None);
        worker.execute("level", &json!({"elevation": 2400, "name": "From another batch"})).unwrap();
        host.accept_background(worker, "BIMCraft Scripts: Run Script");
        assert_eq!(host.model.levels().len(), before + 2);
        assert_eq!(host.undo_len(), 2, "a changed batch adds one step on top");
        host.execute("undo", &json!({})).unwrap();
        assert_eq!(host.model.levels().len(), before + 1, "and an undo takes back only that batch");
    }

    #[test]
    fn a_target_or_key_stays_a_guid_for_classifications_commands_alone() {
        let s = Session::new();
        let name = "Exterior - 300mm";
        let g = s.model.library.guid(&crate::library::Kind::Type("wall".into()), name).unwrap().to_string();
        let p = json!({"assign": [{"target": g}], "key": g, "type": g});
        assert_eq!(named(&s.model, "classify", &p), Some(json!({"assign": [{"target": g}], "key": g, "type": name})));
        assert_eq!(named(&s.model, "classification_answer", &p), Some(json!({"assign": [{"target": g}], "key": g, "type": name})));
        // Any other command's fields of those names take a GUID as the entry's name, as they did before classification.
        assert_eq!(named(&s.model, "title_block", &p), Some(json!({"assign": [{"target": name}], "key": name, "type": name})));
    }
}

/// Reply `v` with `notes` added to its `warning`, after any it has.
fn warn(mut v: Value, notes: &[String]) -> Value {
    if let (false, Some(o)) = (notes.is_empty(), v.as_object_mut()) {
        let says = notes.join("; ");
        let warning = match o.get("warning").and_then(Value::as_str) {
            Some(was) => format!("{was}; {says}"),
            None => says,
        };
        o.insert("warning".into(), warning.into());
    }
    v
}
