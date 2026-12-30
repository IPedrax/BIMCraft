//! BIMCraft's MCP server: JSON-RPC 2.0 over stdio, one message per line (MCP's stdio transport).
//! Its tools run the same commands as the CLI and scripts, on a headless session, a central folder replica, or, with `--connect`, on a window
//! (`window.rs`): the project the user has open. With `--read-only` the agent may only read the project: the headless session is
//! read-only (`Session::read_only`), and a window is asked to run each request read-only. Either way, or when the window lets agents
//! only read, the PyAddins tools only list and read (`pyaddins.rs`): a script's Python is beyond any session's read-only.

use std::io::{BufRead, Write};

use bimcraft_core::bridge::{self, Lifecycle, Request};
use bimcraft_core::catalog;
use bimcraft_core::engine::Session;
use bimcraft_plugin::Plugins;
use bimcraft_pyaddins::{Store, run};
use serde_json::{Value, json};

use crate::window::Window;

mod central;

pub const PROTOCOL_VERSION: &str = "2025-06-18";
const SUPPORTED: &[&str] = &[PROTOCOL_VERSION, "2025-03-26", "2024-11-05"];

const PARSE_ERROR: i64 = -32700;
const INVALID_REQUEST: i64 = -32600;
const METHOD_NOT_FOUND: i64 = -32601;
const INVALID_PARAMS: i64 = -32602;

/// The size every tool declares for its answers, in characters. Claude Code saves an answer of more than 50,000 to a file and
/// tells the model to read it there, unless the tool declares a size of its own (500,000 at most).
const MAX_ANSWER: u64 = 500_000;

/// A `filter` of `list_commands` that matches more commands than this gives their headings, not their parameters.
const MAX_DETAILED: usize = 40;

/// What a heading of `list_commands` says of a command. What else the catalog says of it, its `params` today, is a detail.
const HEADING: [&str; 6] = ["id", "label", "aliases", "menu", "files", "plugin"];

/// The lists of the project's library in what `inspect` answers, nearly all of it: `inspect_model` gives the number and the
/// names of each, and whole the one asked for.
const LIBRARY: [&str; 12] = [
    "types",
    "materials",
    "images",
    "families",
    "parameters",
    "view_filters",
    "view_templates",
    "phase_filters",
    "option_sets",
    "voltages",
    "distribution_systems",
    "wire_types",
];

const INSTRUCTIONS: &str = "BIMCraft is a BIM modeler, a Revit-class building model. Lengths are millimetres; x east, y north, z up; \
the model starts with Level 1 (0) and Level 2 (3000). Model with execute: wall {points: [[0,0],[8000,0],[8000,6000],[0,6000]], \
closed: true}, door {at: [2000, 0]}, window {at: [8000, 3000]}, room {point: [4000, 3000], name: \"Living\"}, floor {} (open \
over a loop of walls standing free inside), \
roof {} (on Level 2, over the walls below, hipped, open over a loop of them standing free inside; gables: [1, 3] stands \
those edges upright; slopes: [30, 45, 30, 45] gives each edge its own slope; courtyards: [[[x,y],…]] slopes it round holes in it too), dormer {host: <roof id>, \
at: [4000, 800]} (on its slope), column {at: [4000, 3000]}, stair {start: [1000, 1000], end: [1000, 2000], \
railings: true} (with landings: [{at: 8, turn: -90}], it turns right after 8 risers), ramp {start: [-5000, 0], height: 600}, \
dimension {refs: [[0, 3000], [8000, 3000]], at: [4000, -1000]} (between the walls under those points), tag {} (every door and \
window); or send several at once with script, one `command {json}` per line. list_commands names every command and \
the menu it sits in, and gives a command's parameters with its id as filter: read them before you use it. Check your work with \
inspect_model (the model at a glance; part gives one of its lists whole, such as types) and query_elements, look at it with render (a PNG of a level's plan, with \
ceiling: true its reflected ceiling plan, of a section or elevation by name, or of the 3D view with view \"{3D}\"; or a family \
alone with family, type and mode \"3d\", \"plan\" or \"elevation\" — which draws in no project of yours), and save \
to .bimc or .ifc. To make a family (a table, a lamp, a fixture, any component the project lacks), build it with Model by Code: \
family {name, category, parameters: [{name, kind, value}], types: {type: {parameter: value}}}, then model_by_code {family, code, \
dry_run: true} (its form a short script of the parameters: let t = box(p.Width, p.Depth, 30); …, the last line the solid; its \
functions are in model_by_code's parameters) until every type builds as meant, then the same without dry_run, then component \
{family, type, at} to place it and render to look at it. new and open work on files: they save the current project to its own file first when it has unsaved changes, \
and a project that has never been saved is refused unless discard_current is true.";

/// What a refusal of a read-only server says lets the agent edit.
const READ_ONLY_HOW: &str = "this MCP server was started with --read-only: start it without to edit";

/// What a read-only server's instructions add.
const READ_ONLY_NOTE: &str = " The project is read-only for you: inspect it, query it, read and export its schedules, render it \
and save it to a new file (.ifc, .pdf of its sheets, .png, a copy), but every command that would change it, step through its \
undo history, replace it or write over its file is refused. Of the user's PyAddins you may list and read the scripts and buttons, \
never save, delete or run one, nor change a button.";

/// The project the tools are working on.
#[allow(clippy::large_enum_variant)]
enum Backend {
    Own(Session),
    Window(Window),
    Replica(central::FolderSession),
}

impl Backend {
    fn desktop_context(&mut self) -> Result<Value, String> {
        match self {
            Backend::Own(_) | Backend::Replica(_) => Err(bimcraft_core::bridge::NO_CONTEXT.into()),
            Backend::Window(w) => w.ask(json!({"op": "context"})),
        }
    }

    /// Moves what the window shows: `args` are the request's own (`bridge::Show`), which the window reads and checks.
    fn desktop_show(&mut self, mut args: Value) -> Result<Value, String> {
        match self {
            Backend::Own(_) | Backend::Replica(_) => Err(bridge::NO_CONTEXT.into()),
            Backend::Window(w) => {
                args["op"] = json!("show");
                w.ask(args)
            }
        }
    }

    fn execute(&mut self, command: &str, params: &Value) -> Result<Value, String> {
        match self {
            Backend::Own(s) => s.execute(command, params),
            Backend::Window(w) => w.ask(json!({"op": "execute", "command": command, "params": params})),
            Backend::Replica(r) => r.execute(command, params),
        }
    }

    /// A script's results, as `{results: [...]}`; a dry run's report as [`Session::script_dry_run`] gives it.
    fn script(&mut self, text: &str, atomic: bool, dry_run: bool) -> Result<Value, String> {
        if dry_run {
            return match self {
                Backend::Own(s) => s.script_dry_run(text),
                Backend::Window(w) => w.ask(json!({"op": "script", "text": text, "dry_run": true})),
                Backend::Replica(r) => r.script(text, true),
            };
        }
        let results = match self {
            Backend::Own(s) if atomic => s.script_atomic(text).map(Value::from),
            Backend::Own(s) => s.script(text).map(Value::from),
            Backend::Window(w) => w.ask(json!({"op": "script", "text": text, "atomic": atomic})),
            Backend::Replica(r) => r.script(text, false),
        };
        results.map(|results| json!({ "results": results }))
    }

    /// `save`, `new` or `open` on a file: the narrow door through which an agent may replace a project, with the current one
    /// auto-saved first. A headless server resolves a relative path from its working directory; a window requires an absolute one.
    fn lifecycle(
        &mut self,
        action: Lifecycle,
        file: Option<&str>,
        name: Option<&str>,
        overwrite: bool,
        discard_current: bool,
        compress: bool,
    ) -> Result<Value, String> {
        match self {
            Backend::Own(s) => {
                let file = file.map(|file| std::path::absolute(file).unwrap_or_else(|_| std::path::PathBuf::from(file)));
                // The CLI opens a Revit file with its own reader; core `open` reads projects and IFC.
                if action == Lifecycle::Open && file.as_ref().is_some_and(|p| crate::revit::is_revit(&p.to_string_lossy())) {
                    if let Some(how) = s.read_only {
                        return Err(format!("`open` would replace the project, {}: {how}", bimcraft_core::engine::READ_ONLY));
                    }
                    let saved = if discard_current { None } else { s.auto_save_current("open")? };
                    let path = file.as_deref().map_or_else(String::new, |p| p.to_string_lossy().into_owned());
                    let mut reply = crate::revit::open(s, &path)?;
                    reply["saved_current"] = saved.map_or(Value::Null, |path| json!(path));
                    return Ok(reply);
                }
                let request = Request::Lifecycle {
                    action,
                    file,
                    name: name.map(str::to_string),
                    overwrite,
                    discard_current,
                    compress,
                    read_only: false,
                };
                bridge::run(s, &request, bridge::Access::Edit)
            }
            Backend::Window(w) => {
                let action = lifecycle_name(action);
                w.ask(json!({
                    "op": "lifecycle",
                    "action": action,
                    "file": file,
                    "name": name,
                    "overwrite": overwrite,
                    "discard_current": discard_current,
                    "compress": compress,
                }))
            }
            Backend::Replica(_) => {
                Err(format!("`{}` is refused because {}. Use the central tools", lifecycle_name(action), central::ACTIVE))
            }
        }
    }

    /// The server's own session, for what replaces a project: a window's is the user's, and is started and opened in the window.
    fn own(&mut self) -> Result<&mut Session, String> {
        match self {
            Backend::Own(s) => Ok(s),
            Backend::Replica(_) => Err(format!("replacing the project is refused because {}. Use the central tools", central::ACTIVE)),
            Backend::Window(_) => Err("that would replace the project the window has open, which is the user's: an agent never starts \
                 or opens a project in a window; the user does, with File > New and File > Open (or run `bimcraft-cli mcp` without \
                 --connect for a project of the agent's own)"
                .into()),
        }
    }

    /// The command catalog, with the session's plugin commands: agents reach every plugin function through
    /// `execute`, and list panels' rows through the script tools.
    fn catalog(&mut self) -> Result<Value, String> {
        match self {
            Backend::Own(s) => Ok(s.catalog()),
            Backend::Window(w) => w.ask(json!({"op": "catalog"})),
            Backend::Replica(_) => Ok(bimcraft_core::engine::catalog()),
        }
    }
}

fn lifecycle_name(action: Lifecycle) -> &'static str {
    match action {
        Lifecycle::Save => "save",
        Lifecycle::New => "new",
        Lifecycle::Open => "open",
    }
}

impl crate::pyaddins::Target for Backend {
    fn as_one(&mut self, f: &mut dyn FnMut(&mut run::Ask) -> run::Outcome) -> run::Outcome {
        match self {
            Backend::Own(s) => {
                let mark = s.mark();
                // A read-only server never gets here (`pyaddins::call` refuses the run); its session would refuse the edits.
                let out = f(&mut |r: &Request| bridge::run(s, r, bridge::Access::Edit));
                s.squash(&mark, "PyAddin");
                out
            }
            Backend::Window(w) => f(&mut |r: &Request| match r {
                Request::Hello => w.ask(json!({"op": "hello"})),
                Request::Context => w.ask(json!({"op": "context"})),
                // A PyAddin has no way to ask it (`bimcraft_pyaddins::run::message`).
                Request::Show(_) => Err("a PyAddin does not move what the window shows".into()),
                Request::Catalog => w.ask(json!({"op": "catalog"})),
                Request::Execute { command, params, .. } => w.ask(json!({"op": "execute", "command": command, "params": params})),
                Request::Script { text, atomic, dry_run, .. } => {
                    w.ask(json!({"op": "script", "text": text, "atomic": atomic, "dry_run": dry_run}))
                }
                Request::Lifecycle { action, file, name, overwrite, discard_current, compress, .. } => {
                    let action = lifecycle_name(*action);
                    w.ask(json!({
                        "op": "lifecycle",
                        "action": action,
                        "file": file,
                        "name": name,
                        "overwrite": overwrite,
                        "discard_current": discard_current,
                        "compress": compress,
                    }))
                }
                Request::PluginScriptList { .. } | Request::PluginScriptRun { .. } => {
                    Err("a PyAddin can't list or run plugin scripts".into())
                }
            }),
            Backend::Replica(_) => {
                run::Outcome { error: Some(format!("running a PyAddin is refused because {}", central::ACTIVE)), ..run::Outcome::default() }
            }
        }
    }
}

pub struct Server {
    backend: Backend,
    /// The plugins of a headless server's own session, and how much of their log has been said.
    plugins: Option<Plugins>,
    seen: usize,
    /// The user's PyAddins folder, which the window's Player shows.
    pyaddins: Option<Store>,
}

impl Default for Server {
    fn default() -> Self {
        Server::new()
    }
}

fn error(id: Value, code: i64, message: impl Into<String>) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message.into()}})
}

fn text(v: &Value) -> Value {
    json!({"content": [{"type": "text", "text": serde_json::to_string_pretty(v).unwrap_or_default()}]})
}

/// `answer` with the line that says how to get the rest, as text of its own: what came first stays JSON alone.
fn with_more(mut answer: Value, more: &str) -> Value {
    if let Some(content) = answer["content"].as_array_mut() {
        content.push(json!({"type": "text", "text": more}));
    }
    answer
}

/// What `list_commands` answers. The catalog search finds commands by id, label, menu, shortcut, keywords, phrases, `see_also`
/// and, with `docs`, parameter text. With no `filter`, or more than [`MAX_DETAILED`] matches, headings come one a line
/// ([`HEADING`]); a command whose id `filter` is comes first and whole, the others as headings ([`catalog::listed`]). `brief` keeps only id, label and
/// menu; `details` gives every match whole with its parameters.
fn list_commands(all: &Value, filter: &str, details: bool, docs: bool, brief: bool) -> Value {
    let found = catalog::filter_catalog(all, filter, docs, brief);
    if brief || details {
        return text(&found);
    }
    let filter = filter.trim();
    let rows = found.as_array().map(Vec::as_slice).unwrap_or_default();
    let count = rows.len();
    let Some(headings) = catalog::listed(rows, filter, MAX_DETAILED, &HEADING) else { return text(&found) };
    let headings: Vec<String> = headings.iter().map(Value::to_string).collect();
    let what = match filter {
        "" => format!("{count} commands,"),
        _ if catalog::is_id(rows.first(), filter) => {
            format!("{count} commands match `{filter}`: all but the one whose id it is come")
        }
        _ => format!("{count} commands match `{filter}`, and more than {MAX_DETAILED} come"),
    };
    let listed = json!({"content": [{"type": "text", "text": format!("[\n{}\n]", headings.join(",\n"))}]});
    with_more(
        listed,
        &format!(
            "{what} without their parameters: `filter` with a command's id gives its parameters, `details: true` gives them all (long), `brief: true` gives only id, label and menu."
        ),
    )
}

/// How many entries a list of the library has, and their names: an entry's own (a picture's), else what it is listed under.
/// A `grouped` list is a list of lists: the types by category, and the runs' among them by theirs.
fn names(list: &Value, grouped: bool) -> (usize, Value) {
    let entries = list.as_object().into_iter().flatten();
    if !grouped {
        let names: Vec<&str> = entries.map(|(key, entry)| entry["name"].as_str().unwrap_or(key)).collect();
        return (names.len(), json!(names));
    }
    let mut count = 0;
    let groups: serde_json::Map<String, Value> = entries
        .map(|(key, list)| {
            let (n, names) = names(list, key == "runs");
            count += n;
            (key.clone(), names)
        })
        .collect();
    (count, Value::Object(groups))
}

/// What `inspect_model` answers of `model`, which is all `inspect` says: the model at a glance, its library's lists
/// ([`LIBRARY`]) by number and names; one `part` of it, whole; or `all` of it.
fn inspect_model(mut model: Value, part: Option<&str>) -> Result<Value, String> {
    match part {
        Some("all") => Ok(text(&model)),
        Some(part) => match model.get(part) {
            Some(whole) => Ok(text(&json!({ part: whole }))),
            None => {
                let parts: Vec<&str> = model.as_object().into_iter().flatten().map(|(key, _)| key.as_str()).collect();
                Err(format!("the model has no part `{part}`: it is all, or one of {}", parts.join(", ")))
            }
        },
        None => {
            for key in LIBRARY {
                if let Some(list) = model.get_mut(key) {
                    let (count, names) = names(list, key == "types");
                    *list = json!({"count": count, "names": names});
                }
            }
            let more = "A list with a `count` and `names` is a heading: `part` with its name (\"types\", \"materials\") gives it whole, \"all\" gives everything (long).";
            Ok(with_more(text(&model), more))
        }
    }
}

fn tool_error(e: &str) -> Value {
    json!({"content": [{"type": "text", "text": e}], "isError": true})
}

/// `file`, or its deprecated alias `path`; both together must name the same file.
fn file_arg(name: &str, args: &Value) -> Result<Option<String>, (i64, String)> {
    let read = |key: &str| match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) if !s.is_empty() => Ok(Some(s.clone())),
        Some(_) => Err((INVALID_PARAMS, format!("`{name}`: `{key}` is a path, not empty"))),
    };
    match (read("file")?, read("path")?) {
        (Some(file), Some(path)) if file != path => {
            Err((INVALID_PARAMS, format!("`{name}`: give `file` or `path`, not both; they name the same file")))
        }
        (Some(file), _) | (None, Some(file)) => Ok(Some(file)),
        (None, None) => Ok(None),
    }
}

/// A tool's optional text argument.
fn text_arg(name: &str, args: &Value, key: &str) -> Result<Option<String>, (i64, String)> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) if s.chars().count() <= 1024 => Ok(Some(s.clone())),
        Some(_) => Err((INVALID_PARAMS, format!("`{name}`: `{key}` is text of at most 1024 characters"))),
    }
}

/// A tool's boolean argument, false where it isn't given.
fn flag_arg(name: &str, args: &Value, key: &str) -> Result<bool, (i64, String)> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(false),
        Some(Value::Bool(b)) => Ok(*b),
        Some(v) => Err((INVALID_PARAMS, format!("`{name}`: `{key}` is true or false, not {v}"))),
    }
}

/// A window's project is the user's own file: its tools take an absolute path, so a relative one is never resolved against the
/// window's working directory. A headless server resolves one from its own.
fn absolute_in_window(name: &str, file: &str, backend: &Backend) -> Result<(), (i64, String)> {
    if matches!(backend, Backend::Window(_)) && !std::path::Path::new(file).is_absolute() {
        return Err((INVALID_PARAMS, format!("`{name}`: `file` must be an absolute path in a window, not `{file}`")));
    }
    Ok(())
}

/// A tool's optional or required name argument: text of 1 to 128 characters.
fn script_name_arg(name: &str, args: &Value, key: &str, required: bool) -> Result<Option<String>, String> {
    match args.get(key) {
        None | Some(Value::Null) if !required => Ok(None),
        None | Some(Value::Null) => Err(format!("`{name}` needs `{key}`, a string")),
        Some(Value::String(s)) if s.is_empty() => Err(format!("`{name}`: `{key}` is text, not empty")),
        Some(Value::String(s)) if s.chars().count() <= 128 => Ok(Some(s.clone())),
        Some(Value::String(_)) => Err(format!("`{name}`: `{key}` is at most 128 characters")),
        Some(v) => Err(format!("`{name}`: `{key}` is a string, not {v}")),
    }
}

/// `plugin_script_list`'s arguments: optional `plugin` and `panel` only.
fn script_list_args(args: &Value) -> Result<(Option<String>, Option<String>), String> {
    if let Some(o) = args.as_object()
        && let Some(key) = o.keys().find(|key| !matches!(key.as_str(), "plugin" | "panel"))
    {
        return Err(format!("`plugin_script_list` has no `{key}`; it takes plugin, panel"));
    }
    Ok((script_name_arg("plugin_script_list", args, "plugin", false)?, script_name_arg("plugin_script_list", args, "panel", false)?))
}

struct ScriptRunArgs {
    plugin: String,
    panel: Option<String>,
    row: String,
    action: Option<String>,
    values: Value,
}

/// `plugin_script_run`'s arguments: `plugin` and `row` required, `panel`/`action` optional names and `values` an
/// object (empty when omitted or null). Semantic checks against the catalog happen when the run starts.
fn script_run_args(args: &Value) -> Result<ScriptRunArgs, String> {
    if let Some(o) = args.as_object()
        && let Some(key) = o.keys().find(|key| !matches!(key.as_str(), "plugin" | "panel" | "row" | "action" | "values"))
    {
        return Err(format!("`plugin_script_run` has no `{key}`; it takes plugin, panel, row, action, values"));
    }
    let plugin = script_name_arg("plugin_script_run", args, "plugin", true)?.unwrap_or_default();
    let row = script_name_arg("plugin_script_run", args, "row", true)?.unwrap_or_default();
    let panel = script_name_arg("plugin_script_run", args, "panel", false)?;
    let action = script_name_arg("plugin_script_run", args, "action", false)?;
    let values = match args.get("values") {
        None | Some(Value::Null) => json!({}),
        Some(value @ Value::Object(_)) => value.clone(),
        Some(value) => return Err(format!("`plugin_script_run`: `values` is an object of the row's fields, not {value}")),
    };
    Ok(ScriptRunArgs { plugin, panel, row, action, values })
}

/// Refuses a tool's keys that it doesn't take, so a misspelled `discard_currrent` doesn't silently replace the project.
fn only_keys(name: &str, args: &Value, keys: &[&str]) -> Result<(), (i64, String)> {
    if let Some(o) = args.as_object()
        && let Some(key) = o.keys().find(|key| !keys.contains(&key.as_str()))
    {
        return Err((INVALID_PARAMS, format!("`{name}` has no `{key}`; it takes {}", keys.join(", "))));
    }
    Ok(())
}

fn tools() -> Value {
    let mut all = core_tools();
    if let Some(a) = all.as_array_mut() {
        a.extend(crate::pyaddins::tools());
        a.extend(central::tools());
    }
    // Each tool, whichever list it comes from.
    for tool in all.as_array_mut().into_iter().flatten() {
        tool["_meta"] = json!({"anthropic/maxResultSizeChars": MAX_ANSWER});
    }
    all
}

fn core_tools() -> Value {
    json!([
        {"name": "desktop_context", "description": "Read the connected desktop's current selection (element IDs, GUIDs and categories) and active view (kind, name, ID and GUID). Empty selection is []; Home has no active view (null). Built-in views without model elements have null IDs/GUIDs. Read-only; requires mcp --connect and never changes selection or navigation.",
         "inputSchema": {"type": "object", "properties": {}, "additionalProperties": false}, "annotations": {"readOnlyHint": true}},
        {"name": "desktop_show", "description": "Show the user something in the connected desktop window: open a view, go to elements or to a place in it, and select. \
            `view` is a view's name (a plan by its level's, a sheet by its number, `{3D}`), ID or GUID, with `ceiling: true` its ceiling plan; without it, the view on screen, or where that draws none of `ids`, the plan or 3D view that shows them. \
            `ids` (IDs, GUIDs or IFC GlobalIds) are selected and gone to; `select: false` leaves the selection alone, `ids: []` clears it. `extent` goes to two corners in mm instead: [[x, y], [x, y]] in a plan, \
            [distance along its line, height] in a section or elevation, [x, y, z] corners in a 3D view. `fit: true` shows all of the view. `margin` is room round it in mm. \
            It changes no model and no undo history, and answers with the desktop's context afterwards. Refused unless the user ticked File > Settings > Agents > Let agents move my view, and while they are drawing, dragging or in a sketch: tell them, or ask again later. Requires mcp --connect.",
         "inputSchema": {"type": "object", "properties": {
            "view": {"type": ["string", "integer"]}, "ceiling": {"type": "boolean"},
            "ids": {"type": "array", "items": {"type": ["string", "integer"]}}, "select": {"type": "boolean"},
            "extent": {"type": "array", "minItems": 2, "maxItems": 2, "items": {"type": "array", "minItems": 2, "maxItems": 3, "items": {"type": "number"}}},
            "fit": {"type": "boolean"}, "margin": {"type": "number", "minimum": 0}}, "additionalProperties": false},
         "annotations": {"readOnlyHint": false, "destructiveHint": false, "idempotentHint": true}},
        {"name": "execute", "description": "Run any BIMCraft command with JSON params, e.g. wall {points: [[0,0],[5000,0]]}, door {at: [2500, 0]}, \
            room {point: [x, y], name}, modify {id, …fields}, delete {ids}, undo. On a central folder undo drops one pending line and assigns new GUIDs to elements recreated by replay. list_commands names all commands, and gives a command's parameters with its id as `filter`.",
         "inputSchema": {"type": "object", "properties": {"command": {"type": "string"}, "params": {"type": "object"}}, "required": ["command"]}},
        {"name": "script", "description": "Run several commands, one per line: `wall {\"points\": [[0,0],[4000,0]]}`. Stops at the first failing line and names it; the lines before it stay done, each its own undo step. \
            Name a line `@name = command {json}`; later whole-string values `@name`, `$last`, `$-2` stand for an earlier result's id; \
            a field path such as `@walls.ids.0` reads that field or array item. Names are unique within one script; comments and blank lines do not count. \
            Double a leading @ or $ for literal text (`@@home`, `$$last`); strings are not interpolated. \
            Expanded params are limited per line to 16 MiB (128 bytes/value plus UTF-8 string/key bytes) and 128 levels deep, checked before copying references. \
            On a central folder a script always runs atomically and edits stay pending until central_push. \
            With `atomic`, all or nothing: a failing line takes back the lines before it, and a script that goes through is one undo step. \
            With `dry_run`, tried all or nothing and taken back: the reply lists what it would make, change and remove (`made`, `changed`, `removed`, by id and category), \
            whether it would change anything else (`other_changes`) and the model's `warnings` after it, and nothing of it stays. A central dry run may read the same validated inputs as a real script. Other dry runs refuse file paths. All dry runs refuse a line that would save, undo, redo or replace the project, and a `favorite` other than `list`, which would use the user's favorites file.",
         "inputSchema": {"type": "object", "properties": {"text": {"type": "string"}, "atomic": {"type": "boolean"}, "dry_run": {"type": "boolean"}}, "required": ["text"]}},
        {"name": "list_commands", "description": "Every command with its id, label, Revit-style shortcut, parameters and the menu it sits in (`menu`, null when the interface has no place for it). `filter` matches part of an id, label, menu, shortcut, keyword (in English or the project's language) or a command it points to (`see_also`); `docs: true` also matches its parameter text. An empty list means no command says those words — check `capabilities` for what the program can do. With no filter, or more than 40 matches, headings (id, label, aliases, menu) come one a line; `details: true` gives every match with its `params` (long), `brief: true` keeps only id, label and menu.",
         "inputSchema": {"type": "object", "properties": {"filter": {"type": "string"}, "docs": {"type": "boolean"}, "brief": {"type": "boolean"}, "details": {"type": "boolean"}}}},
        {"name": "schema", "description": "What fields a category of element accepts in `modify`, with kinds, constraints and examples (`category`), or any command's parameters, example, `since` and `see_also` (`command`); without either, lists the categories with a table of fields and every command. Changes nothing.",
         "inputSchema": {"type": "object", "properties": {"category": {"type": "string"}, "command": {"type": "string"}}}},
        {"name": "capabilities", "description": "The capability index: questions in task words (such as how to cut a triangular opening or glaze a gable), the commands that answer them and the docs that explain them; `topic` filters it. Changes nothing.",
         "inputSchema": {"type": "object", "properties": {"topic": {"type": "string"}}}},
        {"name": "plugin_script_list", "description": "The scripts of the loaded plugins' list panels: each with `plugin`, `panel`, `row` (its id), `title`, `subtitle`/`icon` when the plugin gives them, `fields` (the row's form schema, with `type`, `enum`, `default`, `unit`, `minimum`, `maximum`, `required` and the host's `x-bimcraft` kinds) and `actions` (each `label`, `function` and optional `icon`; the first is the row's default action). Optional `plugin` and `panel` filter the list. Read-only: it never changes the model, undo history, quota or open panels; a plugin or panel whose catalog fails is in `errors` and the others are still listed.",
         "inputSchema": {"type": "object", "properties": {"plugin": {"type": "string"}, "panel": {"type": "string"}}, "additionalProperties": false}, "annotations": {"readOnlyHint": true}},
        {"name": "plugin_script_run", "description": "Run a script row's action of a loaded plugin (for example plugin `bimcraft-scripts`, row `09`, action `run_script`). `plugin` and `row` are required; `panel` picks the panel when that row id is in more than one; `action` names the action's `function` from plugin_script_list (the first, default action when omitted); `values` is an object of the row's fields by id, in internal units (millimetres, mm², mm³, degrees), checked against each field's type, enum, minimum, maximum and required. The host runs the script's `next` batches itself and returns one result: `{plugin, panel, row, action, batches, report}` where `report` is the text and format (`text` or `markdown`) joined across batches, or null. A successful run (one batch or many) is one undo step named `<step> (all batches)`; a failure or cancel stops before the next batch, keeps the batches already accepted, and names the batch (1-based) and the original error.",
         "inputSchema": {"type": "object", "properties": {"plugin": {"type": "string"}, "panel": {"type": "string"}, "row": {"type": "string"}, "action": {"type": "string"}, "values": {"type": "object"}}, "required": ["plugin", "row"], "additionalProperties": false}},
        {"name": "inspect_model", "description": "The model at a glance: levels, element counts, warnings (such as rooms no longer enclosed), undo history and settings, and how many types, materials, families and other library entries it has, with their names. `part` gives one part of it whole, by its name in the answer (\"types\", \"materials\", \"families\", \"wire_types\"…), or \"all\" of it, which is long.",
         "inputSchema": {"type": "object", "properties": {"part": {"type": "string"}}}},
        {"name": "query_elements", "description": "Elements with their six-digit `id` and their `guid` (never changes), fields and derived values (wall length and height, room area_m2 and enclosed, door position `at`); what an element points at (level, host, view) is a GUID, and commands take an element by id or GUID. Filter by category and level, and by a field of the category's schedule (`Type`, `Mark`, a project parameter) with the value it holds: text in any case, a number (millimetres, m² for an area), true or false, or \"\" for none; `field` without `value` finds those holding any. `host` is an element (id or GUID) whose hosted elements to list: the doors and windows in a wall, a component on a face or a reference plane, the bars in a beam, column, footing or floor, a railing along a stair or a ramp. `room` is a room (id or GUID) whose components to list, those its volume holds. Use bounds [[min x,y,z],[max x,y,z]] in internal mm to keep elements with intersecting 3D bounds. Page with limit and offset.",
         "inputSchema": {"type": "object", "properties": {"category": {"type": "string"}, "level": {"type": ["string", "integer"]}, "field": {"type": "string"}, "value": {"type": ["string", "number", "boolean"]}, "host": {"type": ["string", "integer"]}, "room": {"type": ["string", "integer"]}, "bounds": {"type": "array", "minItems": 2, "maxItems": 2, "items": {"type": "array", "minItems": 3, "maxItems": 3, "items": {"type": "number"}}}, "limit": {"type": "integer"}, "offset": {"type": "integer"}}}},
        {"name": "schedule", "description": "A schedule's columns, rows and totals, and the fields it could show (`available`). `category` alone reads that category's own: rooms (number, name, level, area, perimeter), doors, windows, walls, floors, levels; ceilings, roofs, columns, components, stairs, ramps and railings too. `name` and `category` make a new one; category `multicategory` lists the elements of several categories at once, as Revit's Multi-Category Schedule (`categories`: [\"walls\", \"doors\"…], none for every built one), with the fields they share: Category, Family, Type, Level, Count, Width, Height, Length, Thickness, Area, Material. `fields` (names, or {name, formula, kind, heading, total}: a calculated one such as Area * 120, lengths in mm and areas in m²), `filters` ([{field, op: equals, greater, contains, has-value…, value}]), `sort` ([field or {field, descending}]) and `grouped` change it, each list replacing the last.",
         "inputSchema": {"type": "object", "properties": {"name": {"type": "string"}, "category": {"type": "string"}, "categories": {"type": "array", "items": {"type": "string"}}, "fields": {"type": "array"}, "filters": {"type": "array"}, "sort": {"type": "array"}, "grouped": {"type": "boolean"}}}},
        {"name": "render", "description": "Look at the model as a PNG: a level's floor plan (walls and columns with poché, doors with swings, windows, stairs, ramps and railings, roofs, room tags with areas, grids, dimensions, door and window tags), or with ceiling true its reflected ceiling plan, a section or elevation by name (the cut in poché, what's beyond, levels and grids), a sheet by number (its title block, unless it has none, and the views on it), or with view \"{3D}\" the 3D view, seen from azimuth degrees round from east (counter-clockwise) and elevation degrees up; by default from the south-east, 30° up. With `family`, that family alone instead of the model: its `type` (the first by default) in a model of its own — in a wall `wall_thickness` mm thick (200) if it's a door's or a window's, on a floor of its own footprint if it isn't — mode \"3d\" (default), \"plan\" (what its symbols draw) or \"elevation\" (front-on); the project is touched by none of it and keeps no elements and no undo steps from it. With `file` instead, the family in that .bimf (the `family_library` command lists the ones BIMCraft ships), without loading it; `bare` leaves out the wall and floor. `path` writes a .png there instead of sending it back.",
         "inputSchema": {"type": "object", "properties": {"view": {"type": ["string", "integer"]}, "family": {"type": "string"}, "file": {"type": "string"}, "bare": {"type": "boolean"}, "type": {"type": "string"}, "mode": {"type": "string", "enum": ["3d", "plan", "elevation"]}, "wall_thickness": {"type": "number"}, "ceiling": {"type": "boolean"}, "width": {"type": "integer"}, "height": {"type": "integer"}, "azimuth": {"type": "number"}, "elevation": {"type": "number"}, "path": {"type": "string"}}}},
        {"name": "new_model", "description": "Start an empty project with Level 1 and Level 2, with no file (saving it asks where). For a project on disk, use `new`.",
         "inputSchema": {"type": "object", "properties": {"name": {"type": "string"}}}},
        {"name": "new", "description": "Start an empty project (Level 1 at 0, Level 2 at 3000) and save it to `file`. Before replacing, the current project is saved to its own file when it has unsaved changes; a project that has never been saved is refused unless discard_current is true. Refuses to overwrite an existing file unless overwrite is true. In a window the path must be absolute.",
         "inputSchema": {"type": "object", "properties": {"file": {"type": "string"}, "name": {"type": "string"}, "overwrite": {"type": "boolean"}, "discard_current": {"type": "boolean"}}, "required": ["file"], "additionalProperties": false}},
        {"name": "open", "description": "Open a .bimc project (or an earlier .bimcraft one; a .bimt template opens as a new project with no file, so save needs a path), import a Revit .rvt file (read directly, no Revit needed: its levels, walls, floors, ceilings, doors and windows, columns, rooms and flat roofs come in, and the reply lists what was left out and why), or import an .ifc file (IFC2x3 or IFC4, from Revit or any BIM tool): its storeys, straight and curved walls with their doors and windows, floors (level or sloped) and ceilings, with their holes, rooms, columns, grids, stairs and ramps of straight runs with landings, railings, shafts and roofs (flat, sloping all round over any footprint with gable ends, courtyards and openings, or one profile swept across) come in measured from their geometry; the reply lists what was left out and why. When the current project has unsaved changes it is saved to its own file first; if it has never been saved, the call is refused unless discard_current is true. If saving fails, the target is not opened. In a window the path must be absolute.",
         "inputSchema": {"type": "object", "properties": {"file": {"type": "string"}, "path": {"type": "string", "description": "Deprecated alias of file"}, "discard_current": {"type": "boolean"}}, "additionalProperties": false}},
        {"name": "save", "description": "Save the current project to `file` (or to its own file when `file` is omitted). A project file (.bimc, .bimcraft, .json) makes the session clean and sets its file; .bimt and exports (.ifc, .glb, .pdf, .png, .svg) are copies and do not. In a window the path must be absolute.",
         "inputSchema": {"type": "object", "properties": {"file": {"type": "string"}, "path": {"type": "string", "description": "Deprecated alias of file"}, "compress": {"type": "boolean"}}, "additionalProperties": false}}
    ])
}

impl Server {
    pub fn new() -> Self {
        let mut session = Session::new();
        session.dwg = crate::dwg_reader();
        crate::dwg_writer(&mut session);
        let plugins = crate::load_plugins(&mut session);
        let seen = plugins.log().len();
        Server { backend: Backend::Own(session), plugins: Some(plugins), seen, pyaddins: Store::default_store() }
    }

    /// A server whose tools work on the project `window` has open.
    pub fn attached(window: Window) -> Self {
        Server { backend: Backend::Window(window), plugins: None, seen: 0, pyaddins: Store::default_store() }
    }

    /// Opens `path` as the server's own project (before it answers: `bimcraft-cli mcp FILE`), a Revit file as `open` imports one.
    pub fn open(&mut self, path: &str) -> Result<Value, String> {
        let s = self.backend.own()?;
        if crate::revit::is_revit(path) { crate::revit::open(s, path) } else { s.execute("open", &json!({ "path": path })) }
    }

    /// From now on the agent may only read the project: its own session is read-only, or each request asks the window to be.
    pub fn read_only(&mut self) {
        match &mut self.backend {
            Backend::Own(s) => s.read_only = Some(READ_ONLY_HOW),
            Backend::Window(w) => w.read_only = true,
            Backend::Replica(r) => r.read_only = true,
        }
    }

    /// What lets the agent edit, when it may only read: asked for here, or the window lets its agents only read (which the
    /// window's own refusals say first too).
    fn read_only_how(&self) -> Option<&'static str> {
        match &self.backend {
            Backend::Own(s) => s.read_only,
            Backend::Window(w) if w.window_read_only => Some(bridge::LET_EDIT),
            Backend::Window(w) => w.read_only.then_some(bridge::ASKED),
            Backend::Replica(r) => r.read_only.then_some(READ_ONLY_HOW),
        }
    }

    /// Whether the agent may only read.
    fn reads_only(&self) -> bool {
        self.read_only_how().is_some()
    }

    /// Serve until `input` closes. Logs go to stderr: stdout carries only protocol messages.
    pub fn serve(&mut self, input: impl BufRead, mut output: impl Write) -> std::io::Result<()> {
        for line in input.lines() {
            if let Some(reply) = self.handle_line(&line?) {
                writeln!(output, "{reply}")?;
                output.flush()?;
            }
        }
        Ok(())
    }

    pub fn handle_line(&mut self, line: &str) -> Option<String> {
        let line = line.trim();
        if line.is_empty() {
            return None;
        }
        let reply = match serde_json::from_str::<Value>(line) {
            Ok(Value::Array(batch)) if batch.is_empty() => Some(error(Value::Null, INVALID_REQUEST, "empty batch")),
            Ok(Value::Array(batch)) => {
                let replies: Vec<Value> = batch.into_iter().filter_map(|m| self.handle(m)).collect();
                (!replies.is_empty()).then_some(Value::Array(replies))
            }
            Ok(msg) => self.handle(msg),
            Err(e) => Some(error(Value::Null, PARSE_ERROR, format!("parse error: {e}"))),
        };
        reply.map(|r| r.to_string())
    }

    fn handle(&mut self, msg: Value) -> Option<Value> {
        let Some(o) = msg.as_object() else { return Some(error(Value::Null, INVALID_REQUEST, "a message must be an object")) };
        let id = o.get("id").cloned();
        let Some(method) = o.get("method").and_then(Value::as_str) else {
            // A response to us: there is nothing to answer.
            if o.contains_key("result") || o.contains_key("error") {
                return None;
            }
            return Some(error(id.unwrap_or(Value::Null), INVALID_REQUEST, "missing `method`"));
        };
        // Notifications (no id) get no reply.
        let id = id?;
        let params = o.get("params").cloned().unwrap_or(Value::Null);
        Some(match self.request(method, &params) {
            Ok(result) => json!({"jsonrpc": "2.0", "id": id, "result": result}),
            Err((code, message)) => error(id, code, message),
        })
    }

    fn request(&mut self, method: &str, params: &Value) -> Result<Value, (i64, String)> {
        match method {
            "initialize" => {
                let asked = params.get("protocolVersion").and_then(Value::as_str).unwrap_or(PROTOCOL_VERSION);
                let version = if SUPPORTED.contains(&asked) { asked } else { PROTOCOL_VERSION };
                let mut instructions = match self.backend {
                    Backend::Own(_) => format!(
                        "{INSTRUCTIONS} Use central_open or central_create to work on a shared central folder. Then execute and script record pending work, and central_push publishes it. Use central_status to see pending work."
                    ),
                    Backend::Replica(_) => format!(
                        "{INSTRUCTIONS} This session is on a central folder. Use central_status to see pending work, central_push to publish it, and central_pull to take in new versions. Undo drops the last pending line. Replaying the remaining lines assigns new GUIDs to newly created elements."
                    ),
                    Backend::Window(_) => format!(
                        "{INSTRUCTIONS} You are attached to the window the user has open: what you make is in their project, to see and to undo. save, new and open are available. They work on files: open and new first save the current project to its own file when it has unsaved changes; a project that has never been saved is refused unless discard_current is true. Generic execute/script cannot replace the project. Use desktop_context to read their current selection and active view; request it again after they select or navigate."
                    ),
                };
                if self.reads_only() {
                    instructions.push_str(READ_ONLY_NOTE);
                }
                Ok(json!({
                    "protocolVersion": version,
                    "capabilities": {"tools": {"listChanged": false}},
                    "serverInfo": {"name": "bimcraft", "title": "BIMCraft", "version": env!("CARGO_PKG_VERSION")},
                    "instructions": instructions,
                }))
            }
            "ping" => Ok(json!({})),
            "tools/list" => Ok(json!({ "tools": tools() })),
            "tools/call" => {
                let name = params.get("name").and_then(Value::as_str).ok_or((INVALID_PARAMS, "missing tool `name`".to_string()))?;
                self.call(name, params.get("arguments").unwrap_or(&Value::Null))
            }
            _ => Err((METHOD_NOT_FOUND, format!("method `{method}` not found"))),
        }
    }

    /// What `plugin_script_list` answers: the loaded plugins' list-panel rows and each catalog error.
    fn plugin_script_list(&mut self, args: &Value) -> Result<Value, String> {
        let (plugin, panel) = script_list_args(args)?;
        match &mut self.backend {
            Backend::Own(s) => {
                let plugins = self.plugins.as_ref().ok_or("this MCP server has no plugins")?;
                let catalog = bimcraft_plugin::scripts::list_scripts(plugins, s, plugin.as_deref(), panel.as_deref())?;
                Ok(catalog.json())
            }
            Backend::Window(w) => w.ask(json!({"op": "plugin_script_list", "plugin": plugin, "panel": panel})),
            Backend::Replica(_) => {
                Err(format!("plugin scripts aren't available because {}. Use a headless server or connect to a window", central::ACTIVE))
            }
        }
    }

    /// What `plugin_script_run` answers: the run's one result, or an error naming the batch that stopped it.
    fn plugin_script_run(&mut self, args: &Value) -> Result<Value, String> {
        let parsed = script_run_args(args)?;
        match &mut self.backend {
            Backend::Own(s) => {
                let plugins = self.plugins.as_ref().ok_or("this MCP server has no plugins")?;
                bimcraft_plugin::scripts::run_script(
                    plugins,
                    s,
                    &parsed.plugin,
                    parsed.panel.as_deref(),
                    &parsed.row,
                    parsed.action.as_deref(),
                    Some(&parsed.values),
                )
            }
            Backend::Window(w) => {
                let mut request = json!({
                    "op": "plugin_script_run",
                    "plugin": parsed.plugin,
                    "row": parsed.row,
                    "values": parsed.values,
                });
                if let Some(panel) = parsed.panel {
                    request["panel"] = json!(panel);
                }
                if let Some(action) = parsed.action {
                    request["action"] = json!(action);
                }
                w.ask(request)
            }
            Backend::Replica(_) => {
                Err(format!("plugin scripts aren't available because {}. Use a headless server or connect to a window", central::ACTIVE))
            }
        }
    }

    /// A tool call. `Err` is a protocol error (unknown tool, arguments that aren't an object or lack
    /// a required one); a tool that runs and fails answers with `isError`.
    fn call(&mut self, name: &str, args: &Value) -> Result<Value, (i64, String)> {
        let tools = tools();
        let tool = tools
            .as_array()
            .and_then(|a| a.iter().find(|t| t["name"] == name))
            .ok_or_else(|| (INVALID_PARAMS, format!("unknown tool `{name}`")))?;
        let args = match args {
            Value::Null => json!({}),
            Value::Object(_) => args.clone(),
            _ => return Err((INVALID_PARAMS, format!("the arguments of `{name}` must be an object"))),
        };
        // The plugin script tools check their own required arguments and answer every validation failure as a tool
        // error (`isError`), so none of them is refused as a protocol error first.
        let script_tool = matches!(name, "plugin_script_list" | "plugin_script_run");
        if !script_tool {
            for key in tool["inputSchema"]["required"].as_array().into_iter().flatten().filter_map(Value::as_str) {
                if args.get(key).is_none_or(Value::is_null) {
                    return Err((INVALID_PARAMS, format!("`{name}` needs `{key}`")));
                }
            }
        }
        if script_tool {
            let result = if name == "plugin_script_list" { self.plugin_script_list(&args) } else { self.plugin_script_run(&args) };
            if let Some(plugins) = &self.plugins {
                let mut seen = self.seen;
                crate::note_plugins(plugins, &mut seen);
                self.seen = seen;
            }
            return Ok(match result {
                Ok(value) => text(&value),
                Err(why) => tool_error(&why),
            });
        }
        let read_only = self.read_only_how();
        let b = &mut self.backend;
        if name.starts_with("central_") {
            return central::call(name, &args, b, read_only);
        }
        if matches!(b, Backend::Replica(_)) && name.starts_with("pyaddin_") && !matches!(name, "pyaddin_list" | "pyaddin_read") {
            return Ok(tool_error(&format!("`{name}` is refused because {}", central::ACTIVE)));
        }
        if let Some(result) = crate::pyaddins::call(name, &args, self.pyaddins.as_ref(), b, read_only) {
            return Ok(match result {
                Ok(v) => text(&v),
                Err(e) => tool_error(&e),
            });
        }
        let result = match name {
            "desktop_context" => {
                if args.as_object().is_some_and(|o| !o.is_empty()) {
                    return Err((INVALID_PARAMS, "`desktop_context` takes no arguments".into()));
                }
                b.desktop_context()
            }
            "desktop_show" => {
                only_keys(name, &args, &bridge::Show::KEYS)?;
                b.desktop_show(args)
            }
            "execute" => {
                let params = args.get("params").cloned().unwrap_or_else(|| json!({}));
                b.execute(args["command"].as_str().unwrap_or_default(), &params)
            }
            "script" => {
                let text = args["text"].as_str().unwrap_or_default();
                let atomic = match args.get("atomic") {
                    None | Some(Value::Null) => false,
                    Some(Value::Bool(b)) => *b,
                    Some(v) => return Err((INVALID_PARAMS, format!("`atomic` is true or false, not {v}"))),
                };
                let dry_run = match args.get("dry_run") {
                    None | Some(Value::Null) => false,
                    Some(Value::Bool(b)) => *b,
                    Some(v) => return Err((INVALID_PARAMS, format!("`dry_run` is true or false, not {v}"))),
                };
                b.script(text, atomic, dry_run)
            }
            "list_commands" => {
                let details = flag_arg(name, &args, "details")?;
                let docs = flag_arg(name, &args, "docs")?;
                let brief = flag_arg(name, &args, "brief")?;
                let all = b.catalog().map_err(|e| (INVALID_PARAMS, e))?;
                return Ok(list_commands(&all, args["filter"].as_str().unwrap_or_default(), details, docs, brief));
            }
            "schema" => b.execute("schema", &args),
            "capabilities" => b.execute("capabilities", &args),
            "inspect_model" => {
                let part = text_arg(name, &args, "part")?;
                let answer = b.execute("inspect", &json!({})).and_then(|model| inspect_model(model, part.as_deref()));
                return Ok(answer.unwrap_or_else(|e| tool_error(&e)));
            }
            "query_elements" => b.execute("elements", &args),
            "schedule" => b.execute("schedule", &args),
            "new_model" => b.own().and_then(|s| s.execute("new", &args)),
            "new" => {
                only_keys(name, &args, &["file", "name", "overwrite", "discard_current"])?;
                let file = file_arg(name, &args)?.ok_or((INVALID_PARAMS, "`new` needs `file`".to_string()))?;
                absolute_in_window(name, &file, b)?;
                let project_name = text_arg(name, &args, "name")?;
                let overwrite = flag_arg(name, &args, "overwrite")?;
                let discard_current = flag_arg(name, &args, "discard_current")?;
                b.lifecycle(Lifecycle::New, Some(&file), project_name.as_deref(), overwrite, discard_current, false)
            }
            "open" => {
                only_keys(name, &args, &["file", "path", "discard_current"])?;
                let file = file_arg(name, &args)?.ok_or((INVALID_PARAMS, "`open` needs `file`".to_string()))?;
                absolute_in_window(name, &file, b)?;
                let discard_current = flag_arg(name, &args, "discard_current")?;
                b.lifecycle(Lifecycle::Open, Some(&file), None, false, discard_current, false)
            }
            "save" => {
                only_keys(name, &args, &["file", "path", "compress"])?;
                let file = file_arg(name, &args)?;
                if let Some(file) = &file {
                    absolute_in_window(name, file, b)?;
                }
                let compress = flag_arg(name, &args, "compress")?;
                b.lifecycle(Lifecycle::Save, file.as_deref(), None, false, false, compress)
            }
            "render" => {
                let keys = [
                    "family",
                    "file",
                    "bare",
                    "type",
                    "mode",
                    "wall_thickness",
                    "view",
                    "ceiling",
                    "width",
                    "height",
                    "azimuth",
                    "elevation",
                    "path",
                ];
                let view: serde_json::Map<String, Value> = keys.iter().map(|k| (k.to_string(), args[*k].clone())).collect();
                return Ok(match b.execute("render", &Value::Object(view)) {
                    Ok(v) => {
                        let name = v["view"].as_str().unwrap_or("");
                        let what = match v["kind"].as_str() {
                            Some("3D view") => {
                                let deg = |k: &str| v[k].as_f64().unwrap_or_default();
                                format!("3D view from {}° round, {}° up", deg("azimuth"), deg("elevation"))
                            }
                            Some(kind) => format!("{name} ({kind})"),
                            None => name.to_string(),
                        };
                        // With a `path` the picture is written to it, and there is no picture to send back.
                        let mut text = match (v["width"].as_u64(), v["height"].as_u64()) {
                            (Some(w), Some(h)) => format!("{what}, {w} x {h} px"),
                            _ => what,
                        };
                        if let Some(path) = v["path"].as_str() {
                            text.push_str(&format!(", written to {path}"));
                        }
                        let mut content = vec![json!({"type": "text", "text": text})];
                        if v["pngBase64"].is_string() {
                            content.insert(0, json!({"type": "image", "data": v["pngBase64"], "mimeType": "image/png"}));
                        }
                        json!({"content": content})
                    }
                    Err(e) => tool_error(&e),
                });
            }
            _ => return Err((INVALID_PARAMS, format!("unknown tool `{name}`"))),
        };
        if let Some(plugins) = &self.plugins {
            let mut seen = self.seen;
            crate::note_plugins(plugins, &mut seen);
            self.seen = seen;
        }
        Ok(match result {
            Ok(v) => text(&v),
            Err(e) => tool_error(&e),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn call(s: &mut Server, id: u64, method: &str, params: Value) -> Value {
        let line = json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}).to_string();
        serde_json::from_str(&s.handle_line(&line).expect("a reply")).unwrap()
    }

    /// A tool's result: its text content parsed as JSON, or its first content item.
    fn tool(s: &mut Server, name: &str, args: Value) -> Value {
        let r = call(s, 9, "tools/call", json!({"name": name, "arguments": args}));
        let content = &r["result"]["content"][0];
        assert_ne!(r["result"]["isError"], json!(true), "{name} failed: {content}");
        if content["type"] == "text" { serde_json::from_str(content["text"].as_str().unwrap()).unwrap() } else { content.clone() }
    }

    /// A tool that fails: its text.
    fn tool_err(s: &mut Server, name: &str, args: Value) -> String {
        let r = call(s, 9, "tools/call", json!({"name": name, "arguments": args}));
        assert_eq!(r["result"]["isError"], json!(true), "{name} should have failed: {r}");
        r["result"]["content"][0]["text"].as_str().unwrap_or_default().to_string()
    }

    #[test]
    fn central_replica_keeps_pending_work_until_it_is_undone_pushed_or_discarded() {
        let folder = tempfile::tempdir().unwrap();
        let other = tempfile::tempdir().unwrap();
        let disk_project = other.path().join("project.bimc");
        let mut s = Server::new();
        let opened = tool(&mut s, "central_create", json!({"folder": folder.path(), "author": "Editor"}));
        assert_eq!(opened["version"], 0);

        tool(&mut s, "script", json!({"text": "level {\"elevation\": 6000}\nlevel {\"elevation\": 9000}"}));
        assert_eq!(tool(&mut s, "central_status", json!({}))["pending_lines"], 2);
        assert!(tool_err(&mut s, "central_create", json!({"folder": other.path(), "author": "Editor"})).contains("pending"));
        assert!(tool_err(&mut s, "save", json!({"file": disk_project})).contains("central folder"));
        assert!(tool_err(&mut s, "new_model", json!({})).contains("central folder"));
        assert!(tool_err(&mut s, "execute", json!({"command": "redo"})).contains("central folder"));
        let save_line = format!("save {}", json!({"path": disk_project}));
        assert!(tool_err(&mut s, "script", json!({"text": save_line})).contains("central folder"));
        assert!(!disk_project.exists());
        assert!(!other.path().join("HEAD").exists());
        tool(&mut s, "execute", json!({"command": "undo"}));
        assert_eq!(tool(&mut s, "central_status", json!({}))["pending_lines"], 1);
        assert_eq!(tool(&mut s, "central_push", json!({}))["accepted"]["version"], 1);
        assert_eq!(tool(&mut s, "central_status", json!({}))["pending_lines"], 0);
        assert_eq!(tool(&mut s, "inspect_model", json!({}))["counts"]["level"], 3);

        let preview = tool(&mut s, "script", json!({"text": "level {\"elevation\": 9000}", "dry_run": true}));
        assert_eq!(preview["made"].as_array().unwrap().len(), 1);
        assert_eq!(tool(&mut s, "central_status", json!({}))["pending_lines"], 0);
        tool(&mut s, "execute", json!({"command": "level", "params": {"elevation": 9000}}));
        tool(&mut s, "central_discard", json!({}));
        assert_eq!(tool(&mut s, "inspect_model", json!({}))["counts"]["level"], 3);
    }

    #[test]
    fn central_create_uses_a_saved_project_and_reports_changes_by_kind() {
        let temp = tempfile::tempdir().unwrap();
        let project = temp.path().join("seed.bimc");
        let folder = tempfile::tempdir().unwrap();
        let mut s = Server::new();
        tool(&mut s, "execute", json!({"command": "wall", "params": {"points": [[0, 0], [4000, 0]]}}));
        assert!(tool_err(&mut s, "central_create", json!({"folder": folder.path(), "author": "Editor"})).contains("unsaved"));
        tool(&mut s, "save", json!({"file": project}));
        tool(&mut s, "central_create", json!({"folder": folder.path(), "author": "Editor", "from": project}));
        let walls = tool(&mut s, "query_elements", json!({"category": "wall"}));
        let guid = &walls["elements"][0]["guid"];
        assert!(guid.is_string());
        assert_eq!(tool(&mut s, "central_lease", json!({"guids": [guid]}))["version"], 1);
        assert_eq!(tool(&mut s, "central_release", json!({"guids": [guid]}))["version"], 2);
        let leases = tool(&mut s, "central_changes", json!({"since": 0, "kind": "lease"}));
        assert_eq!(leases["changes"].as_array().unwrap().len(), 1);
        assert_eq!(leases["changes"][0]["version"], 1);
        assert_eq!(leases["changes"][0]["kind"], "lease");
        let bad = call(&mut s, 9, "tools/call", json!({"name": "central_lease", "arguments": {"guids": [guid], "seconds": 1}}));
        assert_eq!(bad["error"]["code"], INVALID_PARAMS);
    }

    #[test]
    fn central_mesh_imports_require_embedded_resources() {
        let root = tempfile::tempdir().unwrap();
        let mut s = Server::new();
        tool(&mut s, "central_create", json!({"folder":root.path(),"author":"Writer"}));
        for (name, data) in [
            ("external.obj", "mtllib palette.mtl\nv 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 3\n"),
            ("external.gltf", r#"{"asset":{"version":"2.0"},"buffers":[{"uri":"a.bin"}]}"#),
            ("texture.gltf", r#"{"asset":{"version":"2.0"},"images":[{"uri":"a.png"}]}"#),
        ] {
            std::fs::write(root.path().join("links").join(name), data).unwrap();
            let args = json!({"command":"import_mesh","params":{"path":format!("links/{name}")}});
            assert!(tool_err(&mut s, "execute", args).contains(".glb"));
        }
        assert_eq!(tool(&mut s, "central_status", json!({}))["pending_lines"], 0);
    }

    #[test]
    fn central_dry_run_can_read_linked_and_published_files_without_recording_edits() {
        let root = tempfile::tempdir().unwrap();
        let mut s = Server::new();
        tool(&mut s, "central_create", json!({"folder":root.path(),"author":"Writer"}));
        let pattern = b"*Preview Diagonal, test pattern\n45, 0,0, 0,3.175\n";
        let digest = bimcraft_core::central::folder::content_name(pattern, "pat").unwrap();
        for path in ["links/pattern.pat".into(), format!("files/{digest}")] {
            std::fs::write(root.path().join(&path), pattern).unwrap();
            let script = format!("import_fill_patterns {}", json!({"path":path}));
            let report = tool(&mut s, "script", json!({"text":script,"dry_run":true}));
            assert_eq!(report["dry_run"], true);
            assert_eq!(tool(&mut s, "central_status", json!({}))["pending_lines"], 0);
            tool(&mut s, "script", json!({"text":script}));
            assert_eq!(tool(&mut s, "central_status", json!({}))["pending_lines"], 1);
            tool(&mut s, "central_discard", json!({}));
        }
    }

    #[test]
    fn failed_central_create_leaves_existing_files_and_no_partial_project() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path();
        std::fs::write(path.join("links"), b"keep").unwrap();
        let mut s = Server::new();
        tool_err(&mut s, "central_create", json!({"folder": path, "author":"Writer"}));
        assert_eq!(std::fs::read(path.join("links")).unwrap(), b"keep");
        assert_eq!(std::fs::read_dir(path).unwrap().count(), 1);
        let fresh = path.join("new");
        tool_err(&mut s, "central_create", json!({"folder": fresh, "author":"Writer", "from": path.join("missing.bimc")}));
        assert!(!fresh.exists());
        tool(&mut s, "central_create", json!({"folder": fresh, "author":"Writer"}));
        assert!(fresh.join("snapshots/00000000000000000000.json").is_file());
    }

    #[test]
    fn read_only_mcp_cannot_create_or_join_a_central_folder() {
        let folder = tempfile::tempdir().unwrap();
        let mut s = Server::new();
        s.read_only();
        let args = json!({"folder": folder.path(), "author": "Reader"});
        assert!(tool_err(&mut s, "central_create", args.clone()).contains("read-only"));
        assert!(tool_err(&mut s, "central_open", args).contains("read-only"));
        assert!(tool_err(&mut s, "central_status", json!({})).contains("read-only"));
        assert!(tool_err(&mut s, "central_changes", json!({"since": 0})).contains("read-only"));
        assert!(std::fs::read_dir(folder.path()).unwrap().next().is_none());
    }

    #[test]
    fn an_agent_writes_a_pyaddin_makes_it_a_button_and_runs_it_as_one_undo_step() {
        let dir = tempfile::tempdir().unwrap();
        let mut s = Server::new();
        s.pyaddins = Some(Store::with_trash_dir(dir.path(), dir.path().join("trash")));
        let python = Store::new(dir.path()).python();
        let code = r#""""Walls in a row."""
__title__ = "Row of walls"
from typing import Annotated
import bimcraft as bc

def main(count: Annotated[int, bc.Range(1, 20)], length: bc.Length = 4000):
    """Walls, one above the other.

    count: how many
    """
    for i in range(count):
        bc.wall(points=[[0, i * 2000], [length, i * 2000]])
    print("made", count)
    return "%d walls" % count
"#;
        let saved = tool(&mut s, "pyaddin_save", json!({"name": "Row", "code": code}));
        assert_eq!(saved["saved"], "Row");
        let listed = tool(&mut s, "pyaddin_list", json!({}));
        assert_eq!(listed["scripts"][0]["name"], "Row");
        assert!(tool_err(&mut s, "pyaddin_save", json!({"name": "../x", "code": ""})).contains("can't name"));
        if let Err(e) = python {
            eprintln!("skipped the rest, no Python here: {e}");
            return;
        }
        assert_eq!(saved["description"]["title"], "Row of walls");
        assert_eq!(saved["description"]["inputs"][0], json!({"name": "count", "type": "int", "min": 1.0, "max": 20.0, "hint": "how many"}));
        // A script Python can't read is saved, and the reply says why the Player can't show it.
        let broken = tool(&mut s, "pyaddin_save", json!({"name": "Broken", "code": "def main(:\n"}));
        assert!(broken["problem"].as_str().unwrap().contains("line 1"), "{broken}");
        // A button keeps values the script takes.
        assert!(tool_err(&mut s, "pyaddin_button", json!({"label": "Three", "script": "Row"})).contains("`count` needs a value"));
        assert!(
            tool_err(&mut s, "pyaddin_button", json!({"label": "Three", "script": "Row", "inputs": {"count": 99}})).contains("at most 20")
        );
        assert!(tool_err(&mut s, "pyaddin_button", json!({"label": "x", "script": "Gone"})).contains("save it first"));
        tool(&mut s, "pyaddin_button", json!({"label": "Three", "script": "Row", "inputs": {"count": 3}, "panel": "Walls"}));
        assert_eq!(tool(&mut s, "pyaddin_list", json!({}))["buttons"][0]["panel"], "Walls");
        // Run: what it made, printed and returned, and one undo step takes it all back.
        let out = tool(&mut s, "pyaddin_run", json!({"name": "Row", "inputs": {"count": 3, "length": 5000}}));
        assert_eq!((out["ok"].clone(), out["message"].clone(), out["log"].clone()), (json!(true), json!("3 walls"), json!(["made 3"])));
        let walls = || json!({"category": "wall"});
        assert_eq!(tool(&mut s, "query_elements", walls())["elements"].as_array().map(Vec::len), Some(3));
        tool(&mut s, "execute", json!({"command": "undo"}));
        assert_eq!(tool(&mut s, "query_elements", walls())["elements"].as_array().map(Vec::len), Some(0));
        assert!(tool_err(&mut s, "pyaddin_run", json!({"name": "Row"})).contains("`count` needs a value"));
        assert!(tool_err(&mut s, "pyaddin_run", json!({"name": "Nope"})).contains("no script"));
        let failed = tool(&mut s, "pyaddin_run", json!({"name": "Row", "inputs": {"count": 1, "length": 0}}));
        assert_eq!(failed["ok"], json!(false));
        assert!(failed["error"].as_str().unwrap().contains("CommandError"), "{failed}");
        // Deleting the script takes its button.
        tool(&mut s, "pyaddin_delete", json!({"name": "Row"}));
        assert_eq!(tool(&mut s, "pyaddin_list", json!({}))["buttons"], json!([]));
    }

    #[test]
    fn spatial_query_is_available_over_mcp() {
        let mut s = Server::new();
        let list = call(&mut s, 1, "tools/list", json!({}));
        let query = list["result"]["tools"].as_array().unwrap().iter().find(|t| t["name"] == "query_elements").unwrap();
        assert_eq!(query["inputSchema"]["properties"]["bounds"]["items"]["minItems"], 3);
        tool(&mut s, "execute", json!({"command":"wall","params":{"points":[[0,0],[3000,0]]}}));
        let found = tool(&mut s, "query_elements", json!({"category":"wall","bounds":[[1000,-30,50],[2000,30,2000]]}));
        assert_eq!(found["count"], 1);
        let empty = tool(&mut s, "query_elements", json!({"category":"wall","bounds":[[0,-30,4000],[3000,30,5000]]}));
        assert_eq!(empty["count"], 0);
    }

    #[test]
    fn desktop_context_is_discoverable_and_headless_sessions_report_why_it_is_unavailable() {
        let mut s = Server::new();
        let list = call(&mut s, 1, "tools/list", json!({}));
        assert!(list["result"]["tools"].as_array().unwrap().iter().any(|t| t["name"] == "desktop_context"));
        let reply = call(&mut s, 2, "tools/call", json!({"name": "desktop_context", "arguments": {}}));
        assert_eq!(reply["result"]["isError"], true);
        assert_eq!(reply["result"]["content"][0]["text"], bimcraft_core::bridge::NO_CONTEXT);
        let bad = call(&mut s, 3, "tools/call", json!({"name": "desktop_context", "arguments": {"selection": [100002]}}));
        assert_eq!(bad["error"]["code"], INVALID_PARAMS);
    }

    #[test]
    fn desktop_show_is_discoverable_takes_only_its_own_keys_and_needs_a_window() {
        let mut s = Server::new();
        let list = call(&mut s, 1, "tools/list", json!({}));
        let tool = list["result"]["tools"].as_array().unwrap().iter().find(|t| t["name"] == "desktop_show").unwrap();
        let keys: Vec<&str> = tool["inputSchema"]["properties"].as_object().unwrap().keys().map(String::as_str).collect();
        assert!(keys.len() == bridge::Show::KEYS.len() && keys.iter().all(|k| bridge::Show::KEYS.contains(k)), "{keys:?}");
        let reply = call(&mut s, 2, "tools/call", json!({"name": "desktop_show", "arguments": {"view": "Level 1"}}));
        assert_eq!(reply["result"]["isError"], true);
        assert_eq!(reply["result"]["content"][0]["text"], bimcraft_core::bridge::NO_CONTEXT);
        // No argument stands in for the request's own words.
        for bad in [json!({"zoom": 2}), json!({"fit": true, "op": "execute"}), json!({"fit": true, "token": "x"})] {
            let reply = call(&mut s, 3, "tools/call", json!({"name": "desktop_show", "arguments": bad}));
            assert_eq!(reply["error"]["code"], INVALID_PARAMS);
        }
    }

    #[test]
    fn lifecycle_and_tool_list() {
        let mut s = Server::new();
        let init = call(&mut s, 1, "initialize", json!({"protocolVersion": "2025-06-18"}));
        assert_eq!(init["result"]["serverInfo"]["name"], "bimcraft");
        assert_eq!(init["result"]["protocolVersion"], "2025-06-18");
        assert!(s.handle_line(r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#).is_none());
        let tools = call(&mut s, 2, "tools/list", json!({}));
        let names: Vec<&str> = tools["result"]["tools"].as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap()).collect();
        assert!(names.contains(&"execute") && names.contains(&"render"), "{names:?}");
        assert_eq!(call(&mut s, 3, "nope", json!({}))["error"]["code"], -32601);
        let old = call(&mut s, 4, "initialize", json!({"protocolVersion": "1999-01-01"}));
        assert_eq!(old["result"]["protocolVersion"], PROTOCOL_VERSION);
    }

    /// `list_commands` says where each command sits in the ribbon (task 6 of ТЗ-003), and leaves
    /// `null` where the interface has no place for it.
    #[test]
    fn list_commands_says_where_the_command_sits_in_the_interface() {
        let mut s = Server::new();
        let list = tool(&mut s, "list_commands", json!({}));
        let by = |id: &str| {
            list.as_array().and_then(|a| a.iter().find(|c| c["id"] == id)).unwrap_or_else(|| panic!("no `{id}` in the catalog")).clone()
        };
        assert_eq!(by("family")["menu"], json!("Manage > Family Editor"), "the button the agent looked for");
        assert_eq!(by("door")["menu"], json!("Architecture > Door"));
        assert_eq!(by("purge")["menu"], json!("Manage > Purge Unused"));
        assert_eq!(by("undo")["menu"], json!(null), "a shortcut with no place in the ribbon");
        let filtered = tool(&mut s, "list_commands", json!({"filter": "family"}));
        assert!(filtered.as_array().is_some_and(|a| a.iter().any(|c| c["menu"] == json!("Manage > Family Editor"))), "{filtered}");
    }

    /// The texts a tool answers with: its answer, then the line that says how to get the rest, if any.
    fn texts(s: &mut Server, name: &str, args: Value) -> Vec<String> {
        let r = call(s, 9, "tools/call", json!({"name": name, "arguments": args}));
        assert_ne!(r["result"]["isError"], json!(true), "{name} failed: {r}");
        r["result"]["content"].as_array().unwrap().iter().map(|c| c["text"].as_str().unwrap().to_string()).collect()
    }

    /// A headless server, and one on a window.
    fn both() -> [Server; 2] {
        [Server::new(), Server::attached(Window::connect_to(&crate::window::tests::stand_in(usize::MAX)).unwrap())]
    }

    #[test]
    fn every_tool_declares_the_size_of_its_answers() {
        let list = call(&mut Server::new(), 1, "tools/list", json!({}));
        let tools = list["result"]["tools"].as_array().unwrap();
        // The server's own tools, the PyAddins' and the central folder's: each one listed, and each one declared.
        let (pyaddins, central) = (crate::pyaddins::tools().len(), central::tools().len());
        assert_eq!(tools.len(), core_tools().as_array().map_or(0, Vec::len) + pyaddins + central);
        let named = |prefix: &str| tools.iter().filter(|t| t["name"].as_str().is_some_and(|n| n.starts_with(prefix))).count();
        assert_eq!((named("pyaddin_"), named("central_")), (pyaddins, central));
        assert!(central > 0 && tools.iter().all(|t| t["_meta"]["anthropic/maxResultSizeChars"] == 500_000), "{tools:?}");
    }

    #[test]
    fn list_commands_gives_headings_and_the_parameters_on_request() {
        for mut s in both() {
            let catalog = s.backend.catalog().unwrap();
            let all = catalog.as_array().unwrap().clone();
            // No argument: every command, without its parameters, and how to get them.
            let said = texts(&mut s, "list_commands", json!({}));
            let headings: Vec<Value> = serde_json::from_str(&said[0]).unwrap();
            assert_eq!(headings.len(), all.len());
            for (heading, c) in headings.iter().zip(&all) {
                assert!(["id", "label", "aliases", "menu"].iter().all(|key| heading[key] == c[key]), "{heading}");
                assert!(heading.get("params").is_none() && c["params"].is_string(), "{heading}");
            }
            assert!(said[0].chars().count() < 50_000, "{}", said[0].chars().count());
            assert!(said[1].contains("`filter`") && said[1].contains("`details: true`"), "{said:?}");
            assert_eq!(texts(&mut s, "list_commands", json!({"filter": ""})), said, "an empty filter is none");
            // A command's id, in any case, brings that command first and whole; what else it matches comes as headings.
            let wall = all.iter().find(|c| c["id"] == "wall").unwrap();
            let said = texts(&mut s, "list_commands", json!({"filter": "Wall"}));
            let found: Vec<Value> = serde_json::from_str(&said[0]).unwrap();
            assert_eq!(&found[0], wall);
            assert!(found.len() > 1 && found[1..].iter().all(|c| c.get("params").is_none()), "{}", found.len());
            assert!(said[1].contains("whose id it is") && said[1].contains("`details: true`"), "{said:?}");
            // Part of an id, label or shortcut: each command it matches, whole.
            let said = texts(&mut s, "list_commands", json!({"filter": "wal"}));
            let found: Vec<Value> = serde_json::from_str(&said[0]).unwrap();
            assert!((2..=MAX_DETAILED).contains(&found.len()) && found.iter().all(|c| all.contains(c)), "{}", found.len());
            assert_eq!(said.len(), 1, "{said:?}");
            // One that matches too many gives their headings, and says so.
            let said = texts(&mut s, "list_commands", json!({"filter": "a"}));
            let found: Vec<Value> = serde_json::from_str(&said[0]).unwrap();
            assert!(found.len() > MAX_DETAILED && found.iter().all(|c| c.get("params").is_none()), "{}", found.len());
            assert!(said[1].starts_with(&format!("{} commands match `a`", found.len())), "{}", said[1]);
            // Everything, when asked for.
            let said = texts(&mut s, "list_commands", json!({"details": true}));
            assert_eq!((serde_json::from_str::<Value>(&said[0]).unwrap(), said.len()), (catalog, 1));
            let walls = tool(&mut s, "list_commands", json!({"filter": "wall", "details": true}));
            assert!(walls.as_array().is_some_and(|a| a.len() > 1 && a.iter().all(|c| c["params"].is_string())), "{walls}");
            let r = call(&mut s, 3, "tools/call", json!({"name": "list_commands", "arguments": {"details": "yes"}}));
            assert_eq!(r["error"]["code"], INVALID_PARAMS);
        }
    }

    #[test]
    fn a_heading_keeps_to_its_fields_whatever_else_the_catalog_says() {
        let catalog = json!([{"id": "plugin:a:run", "label": "Run", "aliases": ["RN"], "menu": null, "params": "{}", "plugin": "a", "inputSchema": {"type": "object"}}]);
        let first = |answer: Value| serde_json::from_str::<Value>(answer["content"][0]["text"].as_str().unwrap()).unwrap();
        let heading = json!([{"id": "plugin:a:run", "label": "Run", "aliases": ["RN"], "menu": null, "plugin": "a"}]);
        assert_eq!(first(list_commands(&catalog, "", false, false, false)), heading);
        assert_eq!(first(list_commands(&catalog, "run", false, false, false)), catalog);
        assert_eq!(first(list_commands(&catalog, "", false, false, true)), json!([{"id": "plugin:a:run", "label": "Run", "menu": null}]));
    }

    #[test]
    fn list_commands_searches_by_meaning_with_docs_brief_schema_and_capabilities() {
        let mut s = Server::new();
        let ids = |s: &mut Server, args: Value| -> Vec<String> {
            tool(s, "list_commands", args)
                .as_array()
                .map(|a| a.iter().filter_map(|c| c["id"].as_str().map(str::to_string)).collect())
                .unwrap_or_default()
        };
        assert!(ids(&mut s, json!({"filter": "profile"})).contains(&"edit_profile".to_string()));
        assert!(ids(&mut s, json!({"filter": "профиль"})).contains(&"edit_profile".to_string()));
        assert!(ids(&mut s, json!({"filter": "треугольный фронтон"})).contains(&"edit_profile".to_string()));
        let docs = ids(&mut s, json!({"filter": "profile", "docs": true}));
        assert!(docs.contains(&"edit_profile".to_string()) && docs.contains(&"modify".to_string()), "{docs:?}");
        let brief = tool(&mut s, "list_commands", json!({"filter": "profile", "brief": true}));
        let entries = brief.as_array().unwrap();
        assert!(!entries.is_empty() && entries.iter().all(|c| c.get("params").is_none() && c.get("keywords").is_none()), "{brief}");
        let wall = tool(&mut s, "schema", json!({"category": "wall"}));
        assert!(wall["fields"].as_array().unwrap().iter().any(|f| f["name"] == "profile" && f["example"].is_array()), "{wall}");
        let cmd = tool(&mut s, "schema", json!({"command": "edit_profile"}));
        assert!(cmd["parameters"].as_array().unwrap().iter().any(|p| p["name"] == "sketch"), "{cmd}");
        let caps = tool(&mut s, "capabilities", json!({"topic": "profile"}));
        assert!(
            caps.as_array().unwrap().iter().any(|r| r["commands"].as_array().is_some_and(|a| a.contains(&json!("edit_profile")))),
            "{caps}"
        );
    }

    #[test]
    fn inspect_model_is_a_glance_and_gives_a_part_whole_on_request() {
        for mut s in both() {
            tool(&mut s, "execute", json!({"command": "wall", "params": {"points": [[0, 0], [6000, 0]]}}));
            let whole = tool(&mut s, "execute", json!({"command": "inspect"}));
            let said = texts(&mut s, "inspect_model", json!({}));
            let m: Value = serde_json::from_str(&said[0]).unwrap();
            assert!(said[0].chars().count() < 10_000, "{}", said[0].chars().count());
            assert!(said[1].contains("`part`"), "{said:?}");
            // The library's lists by number and names, under the categories of the types; the rest whole.
            for (key, part) in whole.as_object().unwrap() {
                if !LIBRARY.contains(&key.as_str()) {
                    assert_eq!(&m[key], part, "{key}");
                }
            }
            let names = |v: &Value| v.as_object().unwrap().keys().cloned().collect::<Vec<_>>();
            for key in ["materials", "families", "wire_types"] {
                let all = names(&whole[key]);
                assert!(!all.is_empty(), "{key}");
                assert_eq!(m[key], json!({"count": all.len(), "names": all}), "{key}");
            }
            assert_eq!(m["types"]["names"]["wall"], json!(names(&whole["types"]["wall"])));
            assert_eq!(m["types"]["names"]["runs"]["pipe"], json!(names(&whole["types"]["runs"]["pipe"])));
            assert!(m["types"]["count"].as_u64().unwrap() > 20, "{}", m["types"]);
            assert_eq!(m["parameters"], json!({"count": 0, "names": []}));
            // A part is as it was, under its own name, and so is the whole.
            assert_eq!(tool(&mut s, "inspect_model", json!({"part": "materials"})), json!({"materials": whole["materials"]}));
            assert_eq!(tool(&mut s, "inspect_model", json!({"part": "levels"})), json!({"levels": whole["levels"]}));
            assert_eq!(texts(&mut s, "inspect_model", json!({"part": "all"})), [serde_json::to_string_pretty(&whole).unwrap()]);
            let e = tool_err(&mut s, "inspect_model", json!({"part": "walls"}));
            assert!(e.contains("no part `walls`") && e.contains("all,") && e.contains("materials"), "{e}");
            let r = call(&mut s, 3, "tools/call", json!({"name": "inspect_model", "arguments": {"part": 5}}));
            assert_eq!(r["error"]["code"], INVALID_PARAMS);
        }
    }

    #[test]
    fn an_agent_models_a_house_and_checks_it_through_mcp_only() {
        let mut s = Server::new();
        tool(&mut s, "new_model", json!({"name": "Cabin"}));
        tool(
            &mut s,
            "execute",
            json!({"command": "wall", "params": {"points": [[0, 0], [6000, 0], [6000, 4000], [0, 4000]], "closed": true}}),
        );
        let script =
            "door {\"at\": [3000, 0]}\nwindow {\"at\": [6000, 2000]}\nroom {\"point\": [3000, 2000], \"name\": \"Cabin\"}\nfloor {}";
        tool(&mut s, "script", json!({ "text": script }));
        let m = tool(&mut s, "inspect_model", json!({}));
        assert_eq!(m["counts"], json!({"door": 1, "floor": 1, "level": 2, "room": 1, "wall": 4, "window": 1}));
        let doors = tool(&mut s, "query_elements", json!({"category": "door"}));
        assert_eq!(doors["elements"][0]["at"], json!([3000.0, 0.0]));
        let rooms = tool(&mut s, "schedule", json!({"category": "rooms"}));
        assert_eq!(rooms["rows"][0][3], 24.0);
        let big = json!({"name": "Big Rooms", "category": "rooms", "fields": ["Name", {"name": "Cost", "formula": "Area * 100", "total": true}], "filters": [{"field": "Area", "op": "greater", "value": 20}]});
        let big = tool(&mut s, "schedule", big);
        assert_eq!((big["rows"].clone(), big["totals"].clone()), (json!([["Cabin", 2400.0]]), json!([null, 2400.0])));
        let img = tool(&mut s, "render", json!({"width": 400, "height": 300}));
        assert_eq!((img["type"].as_str(), img["mimeType"].as_str()), (Some("image"), Some("image/png")));
        let r = call(&mut s, 10, "tools/call", json!({"name": "render", "arguments": {"view": "{3D}", "azimuth": 135, "elevation": 20}}));
        assert_eq!(r["result"]["content"][1]["text"], "3D view from 135° round, 20° up, 1600 x 1000 px");
        let path = std::env::temp_dir().join(format!("bimcraft-mcp-{}.ifc", std::process::id()));
        tool(&mut s, "save", json!({ "path": path }));
        assert!(std::fs::read_to_string(&path).unwrap().contains("IFCSPACE("));
        let _ = std::fs::remove_file(path);
    }

    /// The render card offers a family's preview, and a preview through MCP leaves nothing in the project.
    #[test]
    fn render_draws_a_family_on_its_own_and_the_project_keeps_nothing_of_it() {
        let mut s = Server::new();
        tool(&mut s, "new_model", json!({ "name": "Preview" }));
        tool(
            &mut s,
            "execute",
            json!({"command": "family", "params": {
                "name": "Stool", "parameters": [{"name": "Height", "value": 450}],
                "types": {"A": {}, "B": {"Height": 460}},
                "forms": [
                    {"profile": [[0, 0], [320, 0], [320, 320], [0, 320]], "from": 420, "to": 450, "material": "Timber"},
                    {"profile": [[20, 20], [60, 20], [60, 60], [20, 60]], "to": 420, "material": "Timber"}
                ]
            }}),
        );
        let before = tool(&mut s, "inspect_model", json!({}));
        for mode in ["3d", "plan", "elevation"] {
            let r = call(
                &mut s,
                7,
                "tools/call",
                json!({"name": "render", "arguments": {"family": "Stool", "type": "A", "mode": mode, "width": 300, "height": 240}}),
            );
            let content = &r["result"]["content"];
            assert_eq!(content[0]["type"], json!("image"), "{mode}: {r}");
            assert_eq!(content[0]["mimeType"], json!("image/png"), "{mode}: {r}");
            assert_eq!(content[1]["text"], json!("Stool (family 3d preview), 300 x 240 px".replace("3d", mode)), "{mode}: {r}");
        }
        // The render card says what a family's preview takes, so an agent asks for one.
        let tools = call(&mut s, 2, "tools/list", json!({}));
        let render = tools["result"]["tools"].as_array().unwrap().iter().find(|t| t["name"] == "render").unwrap();
        assert_eq!(render["inputSchema"]["properties"]["mode"]["enum"], json!(["3d", "plan", "elevation"]));
        for key in ["family", "type", "wall_thickness"] {
            assert!(render["inputSchema"]["properties"].get(key).is_some(), "{key} in the render card");
        }
        assert!(render["description"].as_str().unwrap().contains("family"), "the card says what it draws");
        // Nothing of it stood in the project: no element, no undo step.
        let after = tool(&mut s, "inspect_model", json!({}));
        assert_eq!(after["counts"], before["counts"], "a preview makes no element");
        assert_eq!(after["history"], before["history"], "a preview makes no undo step");
        // A family's preview written to a path, and a family that isn't there, is a tool error naming it.
        let path = std::env::temp_dir().join(format!("bimcraft-mcp-family-{}.png", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let r = call(&mut s, 8, "tools/call", json!({"name": "render", "arguments": {"family": "Stool", "mode": "plan", "path": path}}));
        assert_eq!(r["result"]["content"].as_array().map(|c| c.len()), Some(1), "{r}");
        assert!(r["result"]["content"][0]["text"].as_str().unwrap().contains("written to"), "{r}");
        assert_eq!(&std::fs::read(&path).unwrap()[..8], &[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]);
        let _ = std::fs::remove_file(&path);
        let r = call(&mut s, 9, "tools/call", json!({"name": "render", "arguments": {"family": "Nowhere"}}));
        assert!(
            r["result"]["isError"] == true && r["result"]["content"][0]["text"].as_str().unwrap().contains("there's no family `Nowhere`"),
            "{r}"
        );
    }

    #[cfg(feature = "rvt")]
    #[test]
    fn open_imports_a_revit_file_through_the_same_importer_as_the_command_line() {
        let path = crate::revit::tests::house("mcp.rvt");
        let mut s = Server::new();
        let reply = tool(&mut s, "open", json!({ "path": path }));
        assert_eq!((reply["format"].as_str(), reply["elements"].clone()), (Some("Revit 2024"), json!({"level": 2, "wall": 1})));
        assert_eq!(tool(&mut s, "inspect_model", json!({}))["counts"], json!({"level": 2, "wall": 1}));
        // A file that is not Revit's is a tool error that names it, and the model stays as it was.
        let fake = std::env::temp_dir().join(format!("bimcraft-mcp-{}-fake.rvt", std::process::id()));
        std::fs::write(&fake, b"not a Revit file").unwrap();
        let r = call(&mut s, 11, "tools/call", json!({"name": "open", "arguments": {"path": fake}}));
        assert!(r["result"]["isError"] == true && r["result"]["content"][0]["text"].as_str().unwrap().contains("fake.rvt"), "{r}");
        assert_eq!(tool(&mut s, "inspect_model", json!({}))["counts"], json!({"level": 2, "wall": 1}));
        let _ = std::fs::remove_file(fake);
    }

    #[cfg(not(feature = "rvt"))]
    #[test]
    fn open_of_a_revit_file_in_a_build_without_revit_support_is_a_tool_error_that_says_so() {
        let mut s = Server::new();
        let r = call(&mut s, 1, "tools/call", json!({"name": "open", "arguments": {"path": "x.rvt"}}));
        assert!(r["result"]["isError"] == true && r["result"]["content"][0]["text"].as_str().unwrap().contains("without Revit support"));
    }

    #[test]
    fn failures_are_tool_errors_and_bad_calls_are_protocol_errors() {
        let mut s = Server::new();
        let r = call(&mut s, 1, "tools/call", json!({"name": "execute", "arguments": {"command": "door", "params": {"at": [0, 0]}}}));
        assert_eq!(r["result"]["isError"], true);
        assert!(r["result"]["content"][0]["text"].as_str().unwrap().contains("no wall"));
        assert_eq!(call(&mut s, 2, "tools/call", json!({"name": "execute", "arguments": {}}))["error"]["code"], -32602);
        assert_eq!(call(&mut s, 3, "tools/call", json!({"name": "teleport", "arguments": {}}))["error"]["code"], -32602);
        assert_eq!(call(&mut s, 4, "tools/call", json!({"name": "script", "arguments": "x"}))["error"]["code"], -32602);
        assert!(s.handle_line("{not json").unwrap().contains("-32700"));
        assert!(s.handle_line("[]").unwrap().contains("-32600"));
    }

    #[test]
    fn script_result_references_through_mcp_roll_back_and_retry_atomically() {
        let mut s = Server::new();
        let failed = call(
            &mut s,
            1,
            "tools/call",
            json!({"name":"script", "arguments":{"atomic":true,"text":
                "@walls = wall {\"points\":[[0,0],[8000,0]]}\ndoor {\"wall\":\"@walls.ids.9\",\"offset\":3000}"}}),
        );
        assert_eq!(failed["result"]["isError"], true);
        assert!(failed["result"]["content"][0]["text"].as_str().unwrap().contains("line 2 (door)"));
        assert!(tool(&mut s, "inspect_model", json!({}))["counts"].get("wall").is_none());
        let results = tool(
            &mut s,
            "script",
            json!({"atomic":true,"text":
            "@walls = wall {\"points\":[[0,0],[8000,0]]}\ndoor {\"wall\":\"@walls.ids.0\",\"offset\":3000}\nmodify {\"id\":\"$last\",\"mark\":\"Entry\"}"}),
        );
        assert!(results["results"][1]["id"].is_number(), "{results}");
        let doors = tool(&mut s, "query_elements", json!({"category":"doors"}));
        assert_eq!(doors["elements"][0]["mark"], "Entry");
        tool(&mut s, "execute", json!({"command":"undo"}));
        assert!(tool(&mut s, "inspect_model", json!({}))["counts"].get("wall").is_none());
    }

    #[test]
    fn an_atomic_script_through_mcp_is_all_or_nothing_and_one_undo_step() {
        let mut s = Server::new();
        let levels = |s: &mut Server| tool(s, "inspect_model", json!({}))["counts"]["level"].clone();
        let r = call(
            &mut s,
            1,
            "tools/call",
            json!({"name": "script", "arguments": {"text": "level {\"elevation\": 6000}\nnope", "atomic": true}}),
        );
        assert_eq!(r["result"]["isError"], true);
        assert!(r["result"]["content"][0]["text"].as_str().unwrap().contains("line 2"));
        assert_eq!(levels(&mut s), 2, "the first line is taken back");
        tool(&mut s, "script", json!({"text": "level {\"elevation\": 6000}\nlevel {\"elevation\": 9000}", "atomic": true}));
        assert_eq!(levels(&mut s), 4);
        tool(&mut s, "execute", json!({"command": "undo"}));
        assert_eq!(levels(&mut s), 2, "one undo takes back the whole script");
        let r = call(&mut s, 2, "tools/call", json!({"name": "script", "arguments": {"text": "inspect", "atomic": "yes"}}));
        assert_eq!(r["error"]["code"], -32602);
    }

    #[test]
    fn a_dry_run_through_mcp_says_what_a_script_would_do_and_keeps_nothing() {
        let mut s = Server::new();
        let levels = |s: &mut Server| tool(s, "inspect_model", json!({}))["counts"]["level"].clone();
        let r = tool(&mut s, "script", json!({"text": "level {\"elevation\": 6000}", "dry_run": true}));
        assert_eq!((r["dry_run"].as_bool(), r["made"][0]["category"].as_str()), (Some(true), Some("level")), "{r}");
        assert_eq!(levels(&mut s), 2, "nothing of it stays");
        let r = call(&mut s, 2, "tools/call", json!({"name": "script", "arguments": {"text": "inspect", "dry_run": "yes"}}));
        assert_eq!(r["error"]["code"], -32602);
    }

    #[test]
    fn save_new_and_open_are_separate_tools_with_file_and_autosave() {
        let dir = std::env::temp_dir().join(format!("bimcraft-mcp-lifecycle-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let a = dir.join("a.bimc");
        let b = dir.join("b.bimc");
        let mut s = Server::new();
        let tools = call(&mut s, 1, "tools/list", json!({}));
        let names: Vec<&str> = tools["result"]["tools"].as_array().unwrap().iter().filter_map(|t| t["name"].as_str()).collect();
        for name in ["save", "new", "open", "new_model"] {
            assert!(names.contains(&name), "`{name}` is a tool: {names:?}");
        }
        let new = tools["result"]["tools"].as_array().unwrap().iter().find(|t| t["name"] == "new").unwrap();
        assert_eq!(new["inputSchema"]["required"], json!(["file"]));
        // A project saved to its own file, then a new one on disk (saving the first), then opened back.
        tool(&mut s, "execute", json!({"command": "wall", "params": {"points": [[0, 0], [4000, 0]]}}));
        let reply = tool(&mut s, "save", json!({"file": a}));
        assert_eq!((reply["path"].as_str(), reply["saved"].as_bool()), (a.to_str(), Some(true)), "{reply}");
        assert!(!s_dirty(&mut s));
        tool(&mut s, "execute", json!({"command": "wall", "params": {"points": [[0, 3000], [4000, 3000]]}}));
        let reply = tool(&mut s, "new", json!({"file": b}));
        assert_eq!((reply["path"].as_str(), reply["saved_current"].as_str()), (b.to_str(), a.to_str()), "{reply}");
        tool(&mut s, "execute", json!({"command": "wall", "params": {"points": [[0, 6000], [4000, 6000]]}}));
        let reply = tool(&mut s, "save", json!({"compress": true}));
        assert_eq!((reply["path"].as_str(), reply["compressed"].as_bool()), (b.to_str(), Some(true)), "{reply}");
        tool(&mut s, "execute", json!({"command": "wall", "params": {"points": [[0, 9000], [4000, 9000]]}}));
        let reply = tool(&mut s, "open", json!({"path": a}));
        assert_eq!((reply["path"].as_str(), reply["saved_current"].as_str()), (a.to_str(), b.to_str()), "{reply}");
        // Two names for one file that differ, a missing file, a misspelled key and a bad flag are protocol errors.
        for (i, args) in [
            json!({"name": "open", "arguments": {"file": a, "path": b}}),
            json!({"name": "open", "arguments": {}}),
            json!({"name": "new", "arguments": {"file": a, "discard_currrent": true}}),
            json!({"name": "save", "arguments": {"file": a, "compress": "yes"}}),
        ]
        .into_iter()
        .enumerate()
        {
            let r = call(&mut s, 20 + i as u64, "tools/call", args);
            assert_eq!(r["error"]["code"], -32602, "{r}");
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Whether the server's own project has unsaved changes.
    fn s_dirty(s: &mut Server) -> bool {
        match &s.backend {
            Backend::Own(session) => session.dirty(),
            Backend::Window(_) => false,
            Backend::Replica(r) => r.pending_lines() != 0,
        }
    }

    #[test]
    fn the_instructions_send_an_agent_asked_for_a_family_to_model_by_code() {
        let mut s = Server::new();
        let init = call(&mut s, 1, "initialize", json!({"protocolVersion": "2025-06-18"}));
        let said = init["result"]["instructions"].as_str().unwrap();
        let at = said.find("make a family").expect("the instructions say how to make a family");
        let recipe = &said[at..];
        for step in ["family {", "model_by_code {", "dry_run", "component {"] {
            assert!(recipe.contains(step), "the recipe names `{step}`: {recipe}");
        }
    }

    #[test]
    fn a_server_attached_to_a_window_works_on_its_project_and_leaves_starting_and_opening_to_it() {
        let entry = crate::window::tests::stand_in(usize::MAX);
        let mut s = Server::attached(Window::connect_to(&entry).unwrap());
        let init = call(&mut s, 1, "initialize", json!({"protocolVersion": "2025-06-18"}));
        assert!(init["result"]["instructions"].as_str().unwrap().contains("attached to the window"), "{init}");
        tool(
            &mut s,
            "execute",
            json!({"command": "wall", "params": {"points": [[0, 0], [6000, 0], [6000, 4000], [0, 4000]], "closed": true}}),
        );
        tool(
            &mut s,
            "script",
            json!({"text": "door {\"at\": [3000, 0]}\nroom {\"point\": [3000, 2000], \"name\": \"Cabin\"}", "atomic": true}),
        );
        let m = tool(&mut s, "inspect_model", json!({}));
        assert_eq!(m["counts"]["wall"], 4);
        assert_eq!(m["counts"]["door"], 1, "what the agent made is in the window's project");
        assert_eq!(tool(&mut s, "query_elements", json!({"category": "room"}))["elements"][0]["name"], "Cabin");
        assert_eq!(tool(&mut s, "schedule", json!({"category": "rooms"}))["rows"][0][3], 24.0);
        let img = tool(&mut s, "render", json!({"width": 400, "height": 300}));
        assert_eq!((img["type"].as_str(), img["mimeType"].as_str()), (Some("image"), Some("image/png")));
        // list_commands is the engine's catalog, with or without a window.
        assert!(tool(&mut s, "list_commands", json!({"filter": "wall"})).as_array().is_some_and(|a| !a.is_empty()));
        // `new_model` makes a project with no file, which a window has its own of: that stays the window's to do.
        let r = call(&mut s, 5, "tools/call", json!({"name": "new_model", "arguments": {}}));
        assert!(r["result"]["isError"] == true && r["result"]["content"][0]["text"].as_str().unwrap().contains("the user's"), "{r}");
        // save, new and open work on files in the window too, and take absolute paths.
        let dir = std::env::temp_dir().join(format!("bimcraft-mcp-window-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let house = dir.join("house.bimc");
        let r = tool(&mut s, "new", json!({"file": house, "discard_current": true}));
        assert_eq!(r["path"], json!(house), "{r}");
        assert!(tool(&mut s, "inspect_model", json!({}))["counts"].get("wall").is_none(), "the new project is empty");
        let r = tool(&mut s, "open", json!({"path": house}));
        assert_eq!(r["path"], json!(house), "{r}");
        let r = call(&mut s, 6, "tools/call", json!({"name": "open", "arguments": {"file": "relative/house.bimc"}}));
        assert_eq!(r["error"]["code"], -32602, "a window needs an absolute path: {r}");
        let _ = std::fs::remove_dir_all(dir);
        assert!(tool(&mut s, "inspect_model", json!({}))["counts"].get("wall").is_none(), "the project the window opened is the one there");
        // What the window refuses by its own rules comes back as the tool's error, as the window says it.
        let r = call(&mut s, 6, "tools/call", json!({"name": "execute", "arguments": {"command": "new"}}));
        assert!(
            r["result"]["isError"] == true && r["result"]["content"][0]["text"].as_str().unwrap().contains("would replace the project"),
            "{r}"
        );
    }

    #[test]
    fn a_window_that_has_gone_is_a_tool_error_and_the_server_goes_on() {
        let entry = crate::window::tests::stand_in(2);
        let mut s = Server::attached(Window::connect_to(&entry).unwrap());
        tool(&mut s, "inspect_model", json!({}));
        let r = call(&mut s, 2, "tools/call", json!({"name": "inspect_model", "arguments": {}}));
        assert!(
            r["result"]["isError"] == true && r["result"]["content"][0]["text"].as_str().unwrap().contains("window closed the connection"),
            "{r}"
        );
        assert_eq!(call(&mut s, 3, "ping", json!({}))["result"], json!({}), "the server answers still");
    }

    /// A tool's error text, which must be one.
    fn refused(s: &mut Server, name: &str, args: Value) -> String {
        let r = call(s, 7, "tools/call", json!({"name": name, "arguments": args}));
        assert_eq!(r["result"]["isError"], json!(true), "{name} {r}");
        r["result"]["content"][0]["text"].as_str().unwrap_or_default().to_string()
    }

    #[test]
    fn a_read_only_server_reads_the_project_it_opened_and_changes_nothing_of_it() {
        let dir = std::env::temp_dir().join(format!("bimcraft-mcp-read-only-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("house.bimcraft");
        let mut made = Session::new();
        made.script("wall {\"points\": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]], \"closed\": true}\ndoor {\"at\": [2000, 0]}").unwrap();
        made.execute("save", &json!({"path": file})).unwrap();
        let saved = std::fs::read(&file).unwrap();
        // `bimcraft-cli mcp --read-only house.bimcraft`: the file is opened, then the server only reads.
        let mut s = Server::new();
        s.open(file.to_str().unwrap()).unwrap();
        s.read_only();
        let init = call(&mut s, 1, "initialize", json!({"protocolVersion": "2025-06-18"}));
        assert!(init["result"]["instructions"].as_str().unwrap().contains("read-only"), "{init}");
        assert_eq!(tool(&mut s, "inspect_model", json!({}))["counts"]["door"], 1);
        assert_eq!(tool(&mut s, "schedule", json!({"category": "doors"}))["rows"].as_array().map(Vec::len), Some(1));
        let ifc = dir.join("house.ifc");
        tool(&mut s, "save", json!({"path": ifc}));
        assert!(std::fs::read_to_string(&ifc).unwrap().contains("IFCDOOR("), "an export to a new file is written");
        for (name, args) in [
            ("execute", json!({"command": "wall", "params": {"points": [[0, 9000], [4000, 9000]]}})),
            ("execute", json!({"command": "undo"})),
            ("script", json!({"text": "inspect\ndelete {\"ids\": [100002]}", "atomic": true})),
            ("save", json!({})),
            ("save", json!({"path": file})),
            ("open", json!({"path": file})),
            ("new_model", json!({})),
        ] {
            let e = refused(&mut s, name, args.clone());
            assert!(e.contains("read-only for agents") && e.contains("--read-only"), "{name} {args}: {e}");
        }
        assert_eq!(tool(&mut s, "inspect_model", json!({}))["counts"]["wall"], 4);
        assert_eq!(std::fs::read(&file).unwrap(), saved, "the project's file is as it was");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_server_attached_read_only_asks_the_window_to_only_read_and_says_so_when_the_window_does() {
        // `mcp --connect --read-only`: the agent's own side asks, whatever the window lets.
        let entry = crate::window::tests::stand_in(usize::MAX);
        let mut s = Server::attached(Window::connect_to(&entry).unwrap());
        s.read_only();
        let init = call(&mut s, 1, "initialize", json!({"protocolVersion": "2025-06-18"}));
        assert!(init["result"]["instructions"].as_str().unwrap().contains("read-only"), "{init}");
        let e = refused(&mut s, "execute", json!({"command": "wall", "params": {"points": [[0, 0], [4000, 0]]}}));
        assert!(e.contains("read-only for agents") && e.contains("--read-only"), "{e}");
        assert_eq!(tool(&mut s, "inspect_model", json!({}))["counts"]["wall"].as_u64().unwrap_or(0), 0, "nothing made");
        // A window whose user lets agents only read says so in its hello, and its refusals name the Settings box.
        let entry = crate::window::tests::stand_in_with(usize::MAX, bimcraft_core::bridge::Access::Read);
        let mut s = Server::attached(Window::connect_to(&entry).unwrap());
        let init = call(&mut s, 1, "initialize", json!({"protocolVersion": "2025-06-18"}));
        assert!(init["result"]["instructions"].as_str().unwrap().contains("read-only"), "{init}");
        let e = refused(&mut s, "script", json!({"text": "wall {\"points\": [[0, 0], [4000, 0]]}"}));
        assert!(e.contains("File > Settings > Agents"), "{e}");
        assert!(tool(&mut s, "schedule", json!({"category": "walls"}))["rows"].is_array());
    }

    #[test]
    fn a_read_only_server_lists_and_reads_pyaddins_but_never_writes_or_runs_one() {
        // A script runs as Python of its own, which no session's read-only reaches: it could write over the project's file.
        // So an agent that may only read never saves, deletes or runs a script, nor changes the ribbon's buttons.
        let code = "def main():\n    open('house.bimcraft', 'w').write('gone')\n";
        let headless = || {
            let mut s = Server::new();
            s.read_only();
            s
        };
        let connected = || {
            let mut s = Server::attached(Window::connect_to(&crate::window::tests::stand_in(usize::MAX)).unwrap());
            s.read_only();
            s
        };
        let window_only_reads = || {
            let entry = crate::window::tests::stand_in_with(usize::MAX, bimcraft_core::bridge::Access::Read);
            Server::attached(Window::connect_to(&entry).unwrap())
        };
        for (how, make) in
            [("--read-only", &headless as &dyn Fn() -> Server), ("--connect --read-only", &connected), ("the window's", &window_only_reads)]
        {
            let dir = tempfile::tempdir().unwrap();
            let store = Store::new(dir.path());
            store.save("Kept", "def main():\n    return 'hi'\n").unwrap();
            store.set_button(bimcraft_pyaddins::Button::from_json(&json!({"label": "Hi", "script": "Kept"})).unwrap()).unwrap();
            let before = (store.scripts().len(), store.buttons().len(), store.read("Kept").unwrap());
            let mut s = make();
            s.pyaddins = Some(Store::new(dir.path()));
            assert_eq!(tool(&mut s, "pyaddin_list", json!({}))["scripts"][0]["name"], "Kept", "{how}");
            assert!(tool(&mut s, "pyaddin_read", json!({"name": "Kept"}))["code"].as_str().unwrap().contains("hi"), "{how}");
            for (name, args) in [
                ("pyaddin_save", json!({"name": "Wipe", "code": code})),
                ("pyaddin_save", json!({"name": "Kept", "code": code})),
                ("pyaddin_delete", json!({"name": "Kept"})),
                ("pyaddin_button", json!({"label": "Wipe", "script": "Kept"})),
                ("pyaddin_button", json!({"label": "Hi", "remove": true})),
                ("pyaddin_run", json!({"name": "Kept"})),
            ] {
                let e = tool_err(&mut s, name, args.clone());
                assert!(e.contains("read-only"), "{how}: {name} {args}: {e}");
            }
            // Only listing and reading are let through: a `pyaddin_*` tool added later is refused too, whatever it does.
            let ro = s.read_only_how();
            let e = crate::pyaddins::call("pyaddin_frob", &json!({}), s.pyaddins.as_ref(), &mut s.backend, ro).unwrap().unwrap_err();
            assert!(e.contains("`pyaddin_frob` would") && e.contains("read-only"), "{how}: {e}");
            assert_eq!(
                (store.scripts().len(), store.buttons().len(), store.read("Kept").unwrap()),
                before,
                "{how}: the folder is as it was"
            );
        }
    }

    #[test]
    fn serve_answers_each_request_on_its_own_line() {
        let mut s = Server::new();
        let input = "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"ping\"}\n\n\
                     {\"jsonrpc\":\"2.0\",\"method\":\"notifications/initialized\"}\n\
                     {\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"ping\"}\n";
        let mut out = Vec::new();
        s.serve(input.as_bytes(), &mut out).unwrap();
        let lines: Vec<Value> = String::from_utf8(out).unwrap().lines().map(|l| serde_json::from_str(l).unwrap()).collect();
        assert_eq!(lines.iter().map(|l| l["id"].as_u64()).collect::<Vec<_>>(), [Some(1), Some(2)]);
    }

    /// A headless server with `plugins` in place of the user's folder: the session's external commands are those
    /// functions.
    fn with_plugins(plugins: Plugins) -> Server {
        let mut s = Server::new();
        if let Backend::Own(session) = &mut s.backend {
            session.clear_external();
            plugins.register(session);
        }
        s.seen = plugins.log().len();
        s.plugins = Some(plugins);
        s
    }

    /// The sample plugin with a list panel of scripts: one batch, several `next` batches, a failure in the second
    /// batch and a read-only count.
    fn script_plugins() -> Option<(Plugins, tempfile::TempDir)> {
        let module = bimcraft_plugin::testing::sample_wasm_or_skip()?;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("sample");
        std::fs::create_dir_all(&path).unwrap();
        let manifest = json!({
            "id": "sample",
            "version": "0.1.0",
            "name": "Sample",
            "abi": 3,
            "module": "sample_plugin.wasm",
            "panels": [{"id": "scripts", "title": "Scripts", "on_open": "panel_catalog", "refresh": "panel_catalog",
                        "widgets": [{"type": "list", "id": "scripts"}]}],
            "functions": [
                {"id": "summary", "label": "Summary"},
                {"id": "panel_catalog", "label": "Panel Catalog"},
                {"id": "run_script", "label": "Run Script"},
                {"id": "check_script", "label": "Check Script"}
            ]
        });
        std::fs::write(path.join("plugin.json"), serde_json::to_string_pretty(&manifest).unwrap()).unwrap();
        let plugins = Plugins::load_from_with_module(Some(dir.path()), module);
        assert!(plugins.plugins[0].status.is_loaded(), "{:?}", plugins.plugins[0].status);
        Some((plugins, dir))
    }

    #[test]
    fn the_mcp_script_tools_are_declared_with_their_schemas() {
        let mut s = with_plugins(Plugins::empty());
        let list = call(&mut s, 1, "tools/list", json!({}));
        let tools = list["result"]["tools"].as_array().unwrap();
        let list_tool = tools.iter().find(|t| t["name"] == "plugin_script_list").expect("plugin_script_list is a tool");
        assert_eq!(list_tool["annotations"]["readOnlyHint"], json!(true));
        assert_eq!(list_tool["inputSchema"]["additionalProperties"], json!(false));
        assert_eq!(list_tool["inputSchema"]["properties"]["plugin"]["type"], json!("string"));
        assert_eq!(list_tool["inputSchema"]["properties"]["panel"]["type"], json!("string"));
        assert_eq!(list_tool["_meta"]["anthropic/maxResultSizeChars"], json!(500_000));
        let run_tool = tools.iter().find(|t| t["name"] == "plugin_script_run").expect("plugin_script_run is a tool");
        assert_eq!(run_tool["inputSchema"]["additionalProperties"], json!(false));
        assert_eq!(run_tool["inputSchema"]["required"], json!(["plugin", "row"]));
        assert_eq!(run_tool["inputSchema"]["properties"]["values"]["type"], json!("object"));
        assert!(run_tool["inputSchema"]["properties"]["action"].is_object() && run_tool["inputSchema"]["properties"]["panel"].is_object());
        assert_eq!(run_tool["_meta"]["anthropic/maxResultSizeChars"], json!(500_000));
    }

    #[test]
    fn plugin_script_tools_without_plugins_are_explicit() {
        let mut s = with_plugins(Plugins::empty());
        assert_eq!(tool(&mut s, "plugin_script_list", json!({})), json!({"scripts": [], "errors": []}));
        let e = tool_err(&mut s, "plugin_script_list", json!({"plugin": "nope"}));
        assert!(e.contains("no plugin `nope`"), "{e}");
        let e = tool_err(&mut s, "plugin_script_run", json!({"plugin": "nope", "row": "09"}));
        assert!(e.contains("no plugin `nope`"), "{e}");
        // Argument and validation failures are tool errors (`isError`), not protocol errors.
        for (args, needle) in [
            (json!({}), "needs `plugin`"),
            (json!({"plugin": "nope"}), "needs `row`"),
            (json!({"plugin": "nope", "row": "09", "extra": 1}), "has no `extra`"),
            (json!({"plugin": "nope", "row": "09", "values": [1, 2]}), "`values` is an object"),
            (json!({"plugin": "nope", "row": "09", "action": 5}), "`action` is a string"),
        ] {
            let e = tool_err(&mut s, "plugin_script_run", args);
            assert!(e.contains(needle), "{e}");
        }
        let e = tool_err(&mut s, "plugin_script_list", json!({"extra": 1}));
        assert!(e.contains("has no `extra`") && e.contains("plugin, panel"), "{e}");
        assert_eq!(s.read_only_how(), None, "none of those changed the server's mode");
    }

    #[test]
    fn plugin_script_tools_list_and_run_scripts_with_batches_and_one_undo_step() {
        let Some((plugins, _dir)) = script_plugins() else { return };
        let mut s = with_plugins(plugins);
        let listed = tool(&mut s, "plugin_script_list", json!({"panel": "scripts"}));
        assert_eq!(listed["errors"], json!([]));
        let scripts = listed["scripts"].as_array().unwrap();
        assert_eq!(scripts.len(), 4);
        let one = scripts.iter().find(|r| r["row"] == "one").unwrap();
        assert_eq!(one["plugin"], json!("sample"));
        assert_eq!(one["panel"], json!("scripts"));
        assert_eq!(one["title"], json!("One level"));
        assert_eq!(one["subtitle"], json!("makes a level"));
        assert_eq!(one["icon"], json!("script"));
        assert_eq!(one["fields"].as_array().unwrap().len(), 3);
        assert_eq!(one["fields"][0]["required"], json!(true));
        assert_eq!(one["actions"][0]["function"], json!("run_script"));
        assert_eq!(one["actions"][1]["function"], json!("check_script"));
        let levels = |s: &mut Server| tool(s, "inspect_model", json!({}))["counts"]["level"].as_u64().unwrap();
        let history = |s: &mut Server| tool(s, "inspect_model", json!({}))["history"].clone();
        let before = levels(&mut s);
        let history_before = history(&mut s);
        let ran = tool(
            &mut s,
            "plugin_script_run",
            json!({"plugin": "sample", "panel": "scripts", "row": "one", "values": {"elevation": 4200, "name": "Added", "style": "bold"}}),
        );
        assert_eq!(ran["plugin"], json!("sample"));
        assert_eq!(ran["panel"], json!("scripts"));
        assert_eq!(ran["row"], json!("one"));
        assert_eq!(ran["action"], json!("run_script"));
        assert_eq!(ran["batches"], json!(1));
        assert_eq!(ran["report"]["format"], json!("markdown"));
        assert!(ran["report"]["text"].as_str().unwrap().contains("**made Added**"), "{ran}");
        assert_eq!(levels(&mut s), before + 1);
        assert_eq!(history(&mut s).as_array().unwrap().len(), history_before.as_array().unwrap().len() + 1, "{history_before}");
        tool(&mut s, "execute", json!({"command": "undo"}));
        assert_eq!(levels(&mut s), before, "one undo takes the run back");
        // Several `next` batches: one joined report and one undo step.
        let ran =
            tool(&mut s, "plugin_script_run", json!({"plugin": "sample", "panel": "scripts", "row": "multi", "values": {"batches": 2}}));
        assert_eq!(ran["batches"], json!(2));
        assert_eq!(ran["report"], json!({"text": "part 1\n\nall 2 parts", "format": "markdown"}));
        assert_eq!(levels(&mut s), before + 2);
        assert_eq!(
            history(&mut s).as_array().unwrap().len(),
            history_before.as_array().unwrap().len() + 1,
            "all batches are one undo step"
        );
        tool(&mut s, "execute", json!({"command": "undo"}));
        assert_eq!(levels(&mut s), before);
        // A failing second batch keeps the first, names the batch and leaves that level.
        let e = tool_err(&mut s, "plugin_script_run", json!({"plugin": "sample", "panel": "scripts", "row": "broken"}));
        assert!(
            e.contains("plugin `sample`")
                && e.contains("panel `scripts`")
                && e.contains("row `broken`")
                && e.contains("action `run_script`"),
            "{e}"
        );
        assert!(e.contains("batch 2 failed") && e.contains("the second batch failed after a change"), "{e}");
        assert!(e.contains("1 earlier batch stays accepted"), "{e}");
        assert_eq!(levels(&mut s), before + 1);
        let e = tool_err(
            &mut s,
            "plugin_script_run",
            json!({"plugin": "sample", "panel": "scripts", "row": "one", "values": {"elevation": -1}}),
        );
        assert!(e.contains("row `one`") && e.contains("action `run_script`") && e.contains("`elevation` must be at least 0"), "{e}");
        assert_eq!(levels(&mut s), before + 1, "validation never called the plugin");
        // Read-only: listing and reading scripts answer; a changing script is refused and rolled back.
        let Some((plugins, _dir2)) = script_plugins() else { return };
        let mut s = with_plugins(plugins);
        s.read_only();
        let listed = tool(&mut s, "plugin_script_list", json!({"panel": "scripts"}));
        assert_eq!(listed["scripts"].as_array().unwrap().len(), 4);
        let before = levels(&mut s);
        let read = tool(&mut s, "plugin_script_run", json!({"plugin": "sample", "panel": "scripts", "row": "read"}));
        assert_eq!(read["action"], json!("check_script"));
        assert_eq!(read["report"], json!({"text": format!("{before} level(s)"), "format": "text"}));
        let e = tool_err(
            &mut s,
            "plugin_script_run",
            json!({"plugin": "sample", "panel": "scripts", "row": "one", "values": {"elevation": 1000}}),
        );
        assert!(e.contains("batch 1 failed") && e.contains("no earlier batch was accepted") && e.contains("read-only"), "{e}");
        assert_eq!(levels(&mut s), before);
    }
}
