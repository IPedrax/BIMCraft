//! PyAddins' Player: the user's Python scripts (`bimcraft_pyaddins`), each with a form of what its `main` asks for, run in the user's own Python in
//! a process of its own, which changes the model only through commands (checked, one undo step for the whole run). Pick a script, fill its form,
//! Run; what it prints and how it ended are shown under it, and Stop ends it. Closing the dialog stops a run (the process is killed when it is
//! dropped). egui's `pyaddins.rs` is the model. The dialog has three pages: the player, New Script (a name, and a script to start from) and the Python and editor
//! settings (with the agent skill's install). The ribbon's buttons made of scripts run a script from the window's own state (`App::run_pyaddin_button`, `app/pyaddins.rs`).

use bimcraft_core::engine::Mark;
use bimcraft_core::ids::Id;
use bimcraft_core::model::Model;
use bimcraft_core::units::Units;
use bimcraft_pyaddins::inputs::{self, Description, Input, Kind};
use bimcraft_pyaddins::run::MAX_LOG;
use bimcraft_pyaddins::{Event, Run, Store};
use rune::TextEdit;
use serde_json::{Map, Value, json};

use super::{Cell, Choice, Discipline, Foot, Host, Outcome, Section, typed};
use crate::lang::{t, tf};

/// The place of the list of scripts; the list of input `i` is `INPUT + i`.
const SCRIPTS: usize = 0;
const INPUT: usize = 1;
/// The boxes that are not a script's inputs: the new script's name, the path to Python and the editor.
const NAME: usize = 10_000;
const PYTHON: usize = 10_001;
const EDITOR: usize = 10_002;
/// The most lines of a run's log the dialog shows.
const SHOWN: usize = 200;

/// What a new script starts as (egui's, which reads every kind of field the Player makes).
const TEMPLATE: &str = r#""""Dummy script: every kind of field the Player makes, to copy from. It changes nothing."""
__title__ = "Dummy Script"
from typing import Annotated, Literal

import bimcraft as bc


def main(dummy_level: bc.Level,
         dummy_wall_type: Annotated[str, bc.Library("type:wall")],
         dummy_dropdown: Literal["Dummy A", "Dummy B", "Dummy C"] = "Dummy A",
         dummy_text_field: str = "Dummy text",
         dummy_number: Annotated[int, bc.Range(1, 10)] = 3,
         dummy_length: bc.Length = 1000,
         dummy_checkbox: bool = True,
         dummy_selection: bc.Selection = bc.SELECTION):
    """Dummy script: prints what each dummy field was given, and changes nothing.

    dummy_level: a dummy list of the project's levels
    dummy_wall_type: a dummy list of the project's wall types
    dummy_dropdown: a dummy list of choices written in the script
    dummy_text_field: dummy text
    dummy_number: a dummy whole number, from 1 to 10
    dummy_length: a dummy length, typed in the project's units, given in millimetres
    dummy_checkbox: a dummy yes or no
    dummy_selection: the dummy elements: what is selected
    """
    print("Dummy level:", dummy_level)
    print("Dummy wall type:", dummy_wall_type)
    print("Dummy dropdown:", dummy_dropdown)
    print("Dummy text field:", dummy_text_field)
    print("Dummy number:", dummy_number)
    print("Dummy length:", dummy_length, "mm")
    print("Dummy checkbox:", dummy_checkbox)
    print("Dummy selection:", len(dummy_selection), "elements")
    walls = bc.query(category="wall", level=dummy_level)
    return "Dummy script ran: %d walls on %s, nothing changed" % (len(walls), dummy_level)
"#;

/// `wall_type` as a person reads it: Wall Type.
fn spoken(name: &str) -> String {
    name.split('_')
        .filter(|w| !w.is_empty())
        .map(|w| {
            let mut c = w.chars();
            c.next().map(|f| f.to_uppercase().chain(c).collect::<String>()).unwrap_or_default()
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// A run going on: the process, which script, and where the history stood when it began (its commands are squashed into one step at its end).
struct Running {
    run: Run,
    script: String,
    mark: Mark,
}

/// How a run ended: what `main` returned, or why it failed.
type Ended = Result<Option<String>, String>;

/// What the dialog shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Page {
    Player,
    /// New Script: the name of the script to make.
    Naming,
    /// The Python and editor settings, and the agent skill.
    Settings,
}

/// What a script's form holds: the text typed for each input, which checks are on, and the choice of each list.
struct Form {
    edits: Vec<TextEdit>,
    checks: Vec<bool>,
    /// The words each list offers and the one taken, by input; empty for an input that is typed.
    options: Vec<Vec<String>>,
    taken: Vec<usize>,
}

/// The Player.
pub struct PyAddins {
    store: Option<Store>,
    names: Vec<String>,
    current: Option<usize>,
    units: Units,
    /// What the script chosen asks for, and the form of it.
    described: Option<Result<Description, String>>,
    form: Option<Form>,
    running: Option<Running>,
    log: Vec<(String, bool)>,
    result: Option<(String, Ended)>,
    error: Option<String>,
    page: Page,
    name_edit: TextEdit,
    python_edit: TextEdit,
    editor_edit: TextEdit,
    /// The Python the settings find: what it is, or why there is none.
    found: Option<Result<String, String>>,
    /// What installing the skill said.
    skill: Option<Result<String, String>>,
}

impl PyAddins {
    /// Opens on the folder `store` (none: no folder), with the first script chosen. The project is read for what a list offers.
    pub fn open(store: Option<Store>, m: &Model) -> PyAddins {
        let mut d = PyAddins {
            store,
            names: Vec::new(),
            current: None,
            units: m.units,
            described: None,
            form: None,
            running: None,
            log: Vec::new(),
            result: None,
            error: None,
            page: Page::Player,
            name_edit: TextEdit::new(""),
            python_edit: TextEdit::new(""),
            editor_edit: TextEdit::new(""),
            found: None,
            skill: None,
        };
        d.reload(m);
        d
    }

    /// The folder read again; the first script is the one chosen when none is.
    fn reload(&mut self, m: &Model) {
        let Some(store) = &self.store else {
            self.error = Some(t("There is no PyAddins folder.").to_string());
            return;
        };
        self.names = store.scripts().into_iter().map(|s| s.name).collect();
        let name = self.current.and_then(|i| self.names.get(i)).cloned();
        self.current = name.and_then(|n| self.names.iter().position(|x| *x == n)).or(if self.names.is_empty() { None } else { Some(0) });
        self.describe(m);
    }

    /// What the script chosen asks for, read by Python, and the form made of it.
    fn describe(&mut self, m: &Model) {
        self.form = None;
        self.described = None;
        let (Some(store), Some(name)) = (&self.store, self.current.and_then(|i| self.names.get(i))) else { return };
        let read = store
            .python()
            .and_then(|py| Ok((py, store.path(name)?, store.client()?)))
            .and_then(|(py, path, client)| inputs::describe(&py, &client, &path));
        if let Ok(d) = &read {
            self.form = Some(self.form_of(m, &d.inputs));
        }
        self.described = Some(read);
    }

    /// The list of values input `i` chooses from, when it chooses: a script's own choices, the project's levels, or its library's names.
    fn offers(&self, m: &Model, i: &Input) -> Vec<(String, Value)> {
        match &i.kind {
            Kind::Choice(values) => values.iter().map(|v| (v.as_str().map_or_else(|| v.to_string(), String::from), v.clone())).collect(),
            Kind::Level => m.levels().into_iter().map(|(_, l)| (l.name.clone(), json!(l.name))).collect(),
            Kind::Library(what) => {
                let names: Vec<String> = match what.strip_prefix("type:") {
                    Some(category) => m.type_names(category).into_iter().map(String::from).collect(),
                    None if what == "material" => m.materials.keys().cloned().collect(),
                    None => Vec::new(),
                };
                names.into_iter().map(|n| (n.clone(), json!(n))).collect()
            }
            _ => Vec::new(),
        }
    }

    fn form_of(&self, m: &Model, inputs: &[Input]) -> Form {
        let mut form = Form { edits: Vec::new(), checks: Vec::new(), options: Vec::new(), taken: Vec::new() };
        for i in inputs {
            let offers = self.offers(m, i);
            let default = i.default.as_ref();
            let text = match (&i.kind, default) {
                (Kind::Length, Some(v)) => v.as_f64().map_or_else(String::new, |x| m.field(x)),
                (Kind::Text | Kind::Int | Kind::Float, Some(v)) => v.as_str().map_or_else(|| v.to_string(), String::from),
                _ => String::new(),
            };
            form.edits.push(TextEdit::new(text));
            form.checks.push(default.and_then(Value::as_bool).unwrap_or(false));
            form.taken.push(offers.iter().position(|(_, v)| Some(v) == default).unwrap_or(0));
            form.options.push(offers.into_iter().map(|(label, _)| label).collect());
        }
        form
    }

    /// The values the form gives `main`, by name: what is typed read as what the input is, a blank one left to its default.
    fn given(&self, m: &Model, d: &Description, form: &Form) -> Result<Map<String, Value>, String> {
        let mut out = Map::new();
        for (n, i) in d.inputs.iter().enumerate() {
            let text = form.edits.get(n).map(typed).unwrap_or_default();
            let text = text.trim();
            let bad = |what: &str| tf("{}: `{}` is not {}", &[&spoken(&i.name), text, what]);
            let value = match &i.kind {
                Kind::Selection => continue,
                Kind::Bool => json!(form.checks.get(n).copied().unwrap_or(false)),
                Kind::Choice(_) | Kind::Level | Kind::Library(_) => {
                    let offers = self.offers(m, i);
                    let Some((_, v)) = form.taken.get(n).and_then(|k| offers.get(*k)) else { continue };
                    v.clone()
                }
                _ if text.is_empty() && i.default.is_some() => continue,
                Kind::Text => json!(text),
                Kind::Int => json!(text.parse::<i64>().map_err(|_| bad(t("a whole number")))?),
                Kind::Float => {
                    json!(text.replace(',', ".").parse::<f64>().ok().filter(|x| x.is_finite()).ok_or_else(|| bad(t("a number")))?)
                }
                Kind::Length => json!(m.units.parse(text).filter(|x| x.is_finite()).ok_or_else(|| bad(t("a length")))?),
            };
            out.insert(i.name.clone(), value);
        }
        Ok(out)
    }

    /// Run: the form's values checked against what `main` asks for, and the script started in Python.
    /// Runs the script chosen with the values of its form, or with `given` (a button's inputs, by name) in place of the form.
    fn start_with(&mut self, host: &mut dyn Host, given: Option<Map<String, Value>>) {
        self.error = None;
        if self.running.is_some() {
            self.error = Some(t("A script is running: stop it first.").to_string());
            return;
        }
        let (Some(store), Some(name)) = (self.store.clone(), self.current.and_then(|i| self.names.get(i)).cloned()) else { return };
        let started = (|| {
            let Some(Ok(d)) = &self.described else { return Err(t("The script cannot be run until it is read.").to_string()) };
            let given = match given {
                Some(given) => given,
                None => {
                    let Some(form) = &self.form else { return Err(t("The script cannot be run until it is read.").to_string()) };
                    self.given(host.model(), d, form)?
                }
            };
            let selection: Vec<Id> = host.selection().to_vec();
            let values = inputs::resolve(&d.inputs, &given, &selection)?;
            let run = Run::start(&store.python()?, &store.client()?, &store.path(&name)?, &values, &selection, None)?;
            Ok::<_, String>(run)
        })();
        match started {
            Ok(run) => {
                self.log.clear();
                self.result = None;
                host.say(tf("Running {}…", &[&name]));
                self.running = Some(Running { run, script: name, mark: host.undo_mark() });
            }
            Err(why) => self.error = Some(why),
        }
    }

    /// A ribbon button pressed: the script it names is chosen and run with the inputs the button keeps. Why not, in the dialog's error line.
    pub fn run_button(&mut self, script: &str, inputs: &Map<String, Value>, host: &mut dyn Host) {
        match self.names.iter().position(|n| n == script) {
            Some(at) => {
                self.current = Some(at);
                self.describe(host.model());
                self.start_with(host, Some(inputs.clone()));
            }
            None => self.error = Some(tf("There is no script `{}`.", &[script])),
        }
    }

    /// What New Script suggests: Dummy Script, or the first Dummy Script 2, 3… not taken.
    fn free_name(&self) -> String {
        let base = t("Dummy Script").to_string();
        let taken = |n: &str| self.names.iter().any(|s| s.eq_ignore_ascii_case(n));
        (1..1000).map(|i| if i == 1 { base.clone() } else { format!("{base} {i}") }).find(|n| !taken(n)).unwrap_or(base)
    }

    /// Makes the script named in the box from the template, and chooses it. A name that is taken, or cannot name a script, is the error line.
    fn create(&mut self, m: &Model) {
        let name = typed(&self.name_edit).trim().to_string();
        let made = self.store.clone().ok_or_else(|| t("There is no PyAddins folder.").to_string()).and_then(|store| {
            if store.path(&name)?.exists() {
                return Err(tf("There is a script named {} already.", &[&name]));
            }
            store.save(&name, TEMPLATE)
        });
        match made {
            Ok(_) => {
                self.page = Page::Player;
                self.reload(m);
                self.current = self.names.iter().position(|n| *n == name);
                self.describe(m);
            }
            Err(why) => self.error = Some(why),
        }
    }

    /// The Python and editor settings page, opened on what the folder keeps.
    fn open_settings(&mut self) {
        let setting = |key: &str| self.store.as_ref().and_then(|s| s.setting(key)).unwrap_or_default();
        let (python, editor) = (setting("python"), setting("editor"));
        self.python_edit = TextEdit::new(python);
        self.editor_edit = TextEdit::new(editor);
        self.skill = None;
        self.look_for_python();
        self.page = Page::Settings;
    }

    /// Which Python the settings find now.
    fn look_for_python(&mut self) {
        self.found = Some(match &self.store {
            Some(store) => store.python().map(|p| p.label()),
            None => Err(t("There is no PyAddins folder.").to_string()),
        });
    }

    /// The settings typed, kept in the folder. False, with the error line, when they cannot be written.
    fn save_settings(&mut self) -> bool {
        let Some(store) = &self.store else { return false };
        let kept =
            store.set_python(Some(&typed(&self.python_edit))).and_then(|()| store.set_setting("editor", Some(&typed(&self.editor_edit))));
        match kept {
            Ok(()) => true,
            Err(why) => {
                self.error = Some(why);
                false
            }
        }
    }

    fn player_sections(&self) -> Vec<Section> {
        let mut out = vec![Section::new("", vec![vec![Cell::text(t("Script:"), 80.0), Cell::Pick { pick: SCRIPTS, width: 320.0 }]])];
        if self.names.is_empty() {
            out.push(Section::new(t("No scripts in the folder."), Vec::new()));
        }
        match (&self.described, &self.form) {
            (Some(Ok(d)), Some(form)) => {
                let shown = d.title.clone().filter(|s| !s.is_empty()).unwrap_or_default();
                let mut head = Vec::new();
                if !shown.is_empty() {
                    head.push(vec![Cell::head(shown, 700.0)]);
                }
                if !d.doc.is_empty() {
                    head.push(vec![Cell::text(d.doc.clone(), 700.0)]);
                }
                if !head.is_empty() {
                    out.push(Section::new("", head));
                }
                let mut rows = Vec::new();
                for (n, i) in d.inputs.iter().enumerate() {
                    let label = Cell::text(spoken(&i.name), 180.0);
                    let hint = i.hint.clone();
                    let control = match &i.kind {
                        Kind::Bool => Cell::Check {
                            action: "bool",
                            arg: n,
                            label: String::new(),
                            on: form.checks.get(n).copied().unwrap_or(false),
                            enabled: true,
                        },
                        Kind::Selection => Cell::text(t("What is selected."), 300.0),
                        Kind::Choice(_) | Kind::Level | Kind::Library(_) => Cell::Pick { pick: INPUT + n, width: 300.0 },
                        Kind::Length => Cell::field(n, spoken(&i.name), self.units.name(), 160.0),
                        Kind::Int | Kind::Float | Kind::Text => Cell::field(n, spoken(&i.name), hint.as_str(), 300.0),
                    };
                    rows.push(vec![label, control]);
                }
                if !rows.is_empty() {
                    out.push(Section::new(t("Values"), rows));
                }
            }
            (Some(Err(why)), _) => out.push(Section::new(tf("The script could not be read: {}", &[why]), Vec::new())),
            _ => {}
        }
        out
    }

    /// The Python and editor settings, and the agent skill.
    fn settings_sections(&self) -> Vec<Section> {
        let found = match &self.found {
            Some(Ok(label)) => label.clone(),
            Some(Err(why)) => why.clone(),
            None => String::new(),
        };
        let mut python = vec![
            vec![Cell::text(
                t("Scripts run in your own Python, 3.9 or newer: BIMCraft has none of its own. Leave the path empty to use the one found."),
                700.0,
            )],
            vec![Cell::text(found, 700.0)],
            vec![Cell::text(t("Path to Python"), 140.0), Cell::field(PYTHON, t("Path to Python"), "python3", 460.0)],
            vec![
                Cell::text(t("Editor"), 140.0),
                Cell::field(EDITOR, t("Editor"), t("the system's editor for Python, else for text"), 460.0),
            ],
        ];
        if let Some(store) = &self.store {
            python.push(vec![Cell::text(tf("Scripts are kept in {}", &[&store.dir.display().to_string()]), 700.0)]);
        }
        let home = bimcraft_pyaddins::skill::home();
        let installed = home.as_deref().is_some_and(bimcraft_pyaddins::skill::installed);
        let mut agents = vec![vec![Cell::text(
            t("Claude Code and Codex write PyAddins for you with BIMCraft's skill: install it, then give the agent BIMCraft's tools."),
            700.0,
        )]];
        match &self.skill {
            Some(Ok(text)) => agents.extend(text.lines().map(|l| vec![Cell::text(l, 700.0)])),
            Some(Err(why)) => agents.push(vec![Cell::text(why.clone(), 700.0)]),
            None if installed => agents.push(vec![Cell::text(t("The skill is installed."), 700.0)]),
            None => {}
        }
        agents.push(vec![Cell::text(t("Then, in a terminal, with the window started as bimcraft --control 0:"), 700.0)]);
        for c in bimcraft_pyaddins::skill::mcp_commands(&bimcraft_pyaddins::skill::cli_beside()) {
            agents.push(vec![Cell::text(c, 700.0)]);
        }
        vec![Section::new(t("Python"), python), Section::new(t("AI agents"), agents)]
    }
}

impl Discipline for PyAddins {
    fn title(&self) -> String {
        t("PyAddins").to_string()
    }

    fn about(&self) -> String {
        t("Your Python scripts, each with a form of what it asks for, run on the model in your own Python. A script changes the model only through commands, as one undo step.")
            .to_string()
    }

    fn width(&self) -> f32 {
        760.0
    }

    fn sections(&self) -> Vec<Section> {
        match self.page {
            Page::Player => self.player_sections(),
            Page::Naming => vec![Section::new(
                t("New Script"),
                vec![
                    vec![Cell::text(t("A new script starts as a copy of the template, to change in your editor."), 640.0)],
                    vec![Cell::text(t("Name:"), 80.0), Cell::field(NAME, t("Name"), "", 320.0)],
                ],
            )],
            Page::Settings => self.settings_sections(),
        }
    }

    fn edit(&self, i: usize) -> Option<&TextEdit> {
        match i {
            NAME => Some(&self.name_edit),
            PYTHON => Some(&self.python_edit),
            EDITOR => Some(&self.editor_edit),
            _ => self.form.as_ref()?.edits.get(i),
        }
    }

    fn edit_mut(&mut self, i: usize) -> Option<&mut TextEdit> {
        match i {
            NAME => Some(&mut self.name_edit),
            PYTHON => Some(&mut self.python_edit),
            EDITOR => Some(&mut self.editor_edit),
            _ => self.form.as_mut()?.edits.get_mut(i),
        }
    }

    fn choice(&self, pick: usize) -> Option<Choice> {
        if pick == SCRIPTS {
            return Some(Choice { name: t("Script:").to_string(), options: self.names.clone(), current: self.current });
        }
        let n = pick - INPUT;
        let form = self.form.as_ref()?;
        let options = form.options.get(n).filter(|o| !o.is_empty())?.clone();
        let name = self.described.as_ref()?.as_ref().ok()?.inputs.get(n).map(|i| spoken(&i.name))?;
        Some(Choice { name, options, current: form.taken.get(n).copied() })
    }

    fn choose(&mut self, pick: usize, option: usize, host: &mut dyn Host) {
        if pick == SCRIPTS {
            if self.running.is_none() && option < self.names.len() {
                self.current = Some(option);
                self.error = None;
                self.describe(host.model());
            }
        } else if let Some(slot) = self.form.as_mut().and_then(|f| f.taken.get_mut(pick - INPUT)) {
            *slot = option;
        }
    }

    fn press(&mut self, action: &str, arg: usize, host: &mut dyn Host) -> Outcome {
        match action {
            "bool" => {
                if let Some(c) = self.form.as_mut().and_then(|f| f.checks.get_mut(arg)) {
                    *c = !*c;
                }
            }
            "run" => self.start_with(host, None),
            "new" => {
                if self.running.is_none() {
                    self.error = None;
                    self.name_edit = TextEdit::new(self.free_name());
                    self.page = Page::Naming;
                }
            }
            "create" => self.create(host.model()),
            "python" => {
                if self.running.is_none() {
                    self.error = None;
                    self.open_settings();
                }
            }
            // Saved, and the script chosen read again by the Python now set.
            "save" => {
                if self.save_settings() {
                    self.page = Page::Player;
                    self.describe(host.model());
                }
            }
            "find" => {
                if self.save_settings() {
                    self.look_for_python();
                }
            }
            "skill" => {
                if let Some(home) = bimcraft_pyaddins::skill::home() {
                    self.skill = Some(bimcraft_pyaddins::skill::install(&home).map(|written| {
                        written.iter().map(|(agent, file)| format!("{agent}: {}", file.display())).collect::<Vec<_>>().join("\n")
                    }));
                }
            }
            "back" => {
                self.error = None;
                self.page = Page::Player;
            }
            "stop" => {
                if let Some(r) = &mut self.running {
                    r.run.stop();
                }
            }
            "reload" => {
                if self.running.is_none() {
                    self.error = None;
                    self.reload(host.model());
                    // The ribbon's buttons are read from the same folder.
                    host.pyaddin_buttons_changed();
                }
            }
            "edit" => {
                if let (Some(store), Some(name)) = (&self.store, self.current.and_then(|i| self.names.get(i))) {
                    self.error = store.edit(name).err();
                }
            }
            "close" => return Outcome::Close,
            _ => {}
        }
        Outcome::Keep
    }

    fn tick(&mut self, host: &mut dyn Host) -> bool {
        let Some(mut running) = self.running.take() else { return false };
        let events = host.poll_run(&mut running.run);
        let changed = !events.is_empty();
        for e in events {
            match e {
                Event::Print { text, err } => {
                    if self.log.len() >= MAX_LOG {
                        self.log.remove(0);
                    }
                    self.log.push((text, err));
                }
                Event::Done { message, select } => {
                    // Selected as soon as it says so: Python's pipes may close a frame or more after its last word.
                    if let Some(ids) = select {
                        host.select_ids(ids);
                    }
                    self.result = Some((running.script.clone(), Ok(message)));
                }
                Event::Failed(why) => self.result = Some((running.script.clone(), Err(why))),
            }
        }
        if !running.run.finished() {
            self.running = Some(running);
            return changed;
        }
        host.squash(&running.mark, "PyAddin");
        let words = match &self.result {
            Some((script, Ok(Some(message)))) => format!("{script}: {message}"),
            Some((script, Ok(None))) => tf("{} ran.", &[script]),
            Some((script, Err(why))) => format!("{script}: {}", why.lines().last().unwrap_or_default()),
            None => tf("{} was stopped.", &[&running.script]),
        };
        host.say(words);
        true
    }

    fn busy(&self) -> bool {
        self.running.is_some()
    }

    fn foot(&self) -> Vec<Foot> {
        let running = self.running.is_some();
        match self.page {
            Page::Naming => return vec![Foot::new("create", t("Create"), true), Foot::new("back", t("Cancel"), false)],
            Page::Settings => {
                let home = bimcraft_pyaddins::skill::home();
                let installed = home.as_deref().is_some_and(bimcraft_pyaddins::skill::installed);
                return vec![
                    Foot {
                        on: home.is_some(),
                        ..Foot::new("skill", t(if installed { "Reinstall Skill" } else { "Install Skill" }), false)
                    },
                    Foot::new("find", t("Find Again"), false),
                    Foot::new("back", t("Cancel"), false),
                    Foot::new("save", t("OK"), true),
                ];
            }
            Page::Player => {}
        }
        let ready = !running && matches!((&self.described, &self.form), (Some(Ok(_)), Some(_)));
        vec![
            Foot { on: !running, ..Foot::new("new", t("New Script"), false) },
            Foot { on: !running && self.store.is_some(), ..Foot::new("python", t("Python"), false) },
            Foot { on: !running, ..Foot::new("reload", t("Reload"), false) },
            Foot { on: self.current.is_some(), ..Foot::new("edit", t("Edit Script"), false) },
            Foot { on: running, ..Foot::new("stop", t("Stop"), false) },
            Foot { on: ready, ..Foot::new("run", t("Run"), false) },
            Foot::new("close", t("Close"), true),
        ]
    }

    fn notes(&self) -> Vec<String> {
        if self.page != Page::Player {
            return Vec::new();
        }
        let mut out: Vec<String> = Vec::new();
        if let Some(r) = &self.running {
            out.push(tf("Running {}…", &[&r.script]));
        }
        let skip = self.log.len().saturating_sub(SHOWN);
        out.extend(
            self.log.iter().skip(skip).map(|(line, err)| if *err { format!("! {}", line.trim_end()) } else { line.trim_end().to_string() }),
        );
        match &self.result {
            Some((script, Ok(Some(message)))) => out.push(format!("{script}: {message}")),
            Some((script, Ok(None))) => out.push(tf("{} ran.", &[script])),
            Some((script, Err(why))) => out.push(format!("{script}: {why}")),
            None => {}
        }
        out
    }

    fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }
}

#[cfg(test)]
mod tests;
