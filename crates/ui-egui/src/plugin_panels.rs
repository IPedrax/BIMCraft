//! A plugin's palette: the widgets its manifest declares, drawn by the window, and the calls its buttons make. The
//! values are the call's `params`; the answer's `panel` fills the widgets, the table and the text. Nothing here is the
//! plugin's code: it declares, the window draws, and a call still goes through the session's transaction.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

use base64::Engine as _;
use bimcraft_core::engine::{LuxCoreHandle, Session};
use bimcraft_core::model::Model;
use bimcraft_core::progress::Progress;
use bimcraft_core::units::Units;
use bimcraft_plugin::scripts::{Reports, ScriptCatalog, ScriptRunPlan, all_batches_label, collect_report, run_cancelled, run_failure};
use bimcraft_plugin::{Align, Column, ListAction, ListRow, PanelAnswer, PanelList, PanelTable, Plugins, Unit, Widget};
use egui::{ComboBox, Grid, Label, Layout, RichText, ScrollArea, TextEdit, Ui};
use serde_json::{Map, Value, json};

use crate::BimApp;
use crate::dock;
use crate::lang::{t, tf};
use crate::plugin_form::PluginForm;
use crate::style::pal;

/// A widget's value while the panel is open: what the user typed, or what the answer gave.
#[derive(Clone, Debug, PartialEq)]
enum PanelValue {
    Text(String),
    Number(String),
    Bool(bool),
    Select(Value),
}

impl PanelValue {
    /// Its JSON, as a call's parameter or a button's condition reads it.
    fn json(&self) -> Value {
        match self {
            PanelValue::Text(s) => Value::String(s.clone()),
            PanelValue::Number(s) => match s.trim() {
                "" => Value::Null,
                // The window shows numbers as text; the call gets the number typed, in the project's units.
                text => text.parse::<f64>().map_or_else(|_| Value::String(text.to_string()), |n| json!(n)),
            },
            PanelValue::Bool(b) => Value::Bool(*b),
            PanelValue::Select(v) => v.clone(),
        }
    }

    fn text(&self) -> String {
        match self {
            PanelValue::Text(s) | PanelValue::Number(s) => s.clone(),
            PanelValue::Bool(b) => b.to_string(),
            PanelValue::Select(v) => v.as_str().map_or_else(|| v.to_string(), str::to_string),
        }
    }
}

/// What a plugin's panel holds while it is open: its fields' values, the text of its `text_panel`s and read-only
/// `text` widgets, its table and its error line. Kept in the window, never in the project or the settings file.
#[derive(Clone, Debug, Default)]
pub struct PluginPanelState {
    values: BTreeMap<String, PanelValue>,
    texts: BTreeMap<String, String>,
    table: Option<PanelTable>,
    /// The rows the answer filled, and the form of each open row, by the row's id.
    list: Option<PanelList>,
    rows: BTreeMap<String, PluginForm>,
    open_rows: BTreeSet<String>,
    /// What the search field holds: the host filters the list and the groups with it, never calling the plugin.
    search: String,
    error: Option<String>,
    /// Its `on_open` has been called.
    opened: bool,
    /// A call is running: its panel's buttons wait. A worker call stays set across its batches; a synchronous call sets
    /// and clears it within one frame.
    running: bool,
    /// Whether the panel's own Refresh button is shown: the plugin's `panel_catalog` answer says so with `refresh`,
    /// and none means yes, as every plugin before that field.
    refresh: Option<bool>,
    /// The last progress the run showed: the last counts with a total, and the fraction, which never goes back within a
    /// run. Reset when a new run starts.
    progress_done: u64,
    progress_total: u64,
    progress_shown: f32,
    /// Changes with every run, so a new bar starts at 0 instead of animating back from the last run's end.
    progress_run: u64,
}

#[cfg(test)]
impl PluginPanelState {
    /// Whether a call is running, for a test that follows a run across its batches.
    pub(crate) fn running(&self) -> bool {
        self.running
    }

    /// The form the window keeps for the row `id`: the test of a row whose `fields` changed.
    pub(crate) fn row_form(&self, id: &str) -> Option<&PluginForm> {
        self.rows.get(id)
    }

    /// The row's form, to type into it as a user does.
    pub(crate) fn row_form_mut(&mut self, id: &str) -> Option<&mut PluginForm> {
        self.rows.get_mut(id)
    }

    /// Opens the row `id`, as a click does, and answers whether it is open: the test of a form that stays open while
    /// its `fields` change.
    pub(crate) fn open_row(&mut self, id: &str) -> bool {
        self.open_rows.insert(id.to_string())
    }

    /// Whether the row `id` is open.
    pub(crate) fn row_open(&self, id: &str) -> bool {
        self.open_rows.contains(id)
    }
}

/// A button pressed: the function it calls, whether the panel's refresh runs after it, and, for a row of a list, its id
/// and the values its form holds.
struct Action {
    function: String,
    refresh: bool,
    row: Option<String>,
    params: Option<Map<String, Value>>,
    /// A host-side "Last report" button: `(plugin, row)` of the Markdown file to open, with no plugin call.
    open_report: Option<(String, String)>,
}

/// One plugin call running on a worker thread: its panel, the progress the script reports, and the channel its answer
/// comes back on. The window reads it every frame; the model in it is never shared while the call runs.
pub(crate) struct PanelJob {
    pub(crate) name: String,
    plugin: String,
    /// The command id (`plugin:<id>:<function>`).
    id: String,
    function: String,
    /// The step the registered command makes, the same for every batch, so `merge_steps` can make one entry of a run.
    step: String,
    row: Option<String>,
    params: Map<String, Value>,
    refresh: Option<String>,
    batch: usize,
    /// What the worker starts from, kept to start the next batch.
    model: Arc<Model>,
    path: Option<std::path::PathBuf>,
    phase: Option<String>,
    option: Option<String>,
    demolish: Option<String>,
    /// The window's selection when this run started: the same snapshot for every batch of the run.
    selection: Vec<bimcraft_core::model::Id>,
    plugins: Plugins,
    /// The window's LuxCore settings and shared job registry, so plugin calls see the configured console and their
    /// render jobs stay alive across batches and visible to the window.
    luxcore: LuxCoreHandle,
    /// The read-only reason a worker's session carries: a window that lets agents only read, or an agent that asked
    /// to only read (`plugin_script_run` through `mcp --connect`). None for a panel's own call.
    read_only: Option<&'static str>,
    /// A `plugin_script_run` an MCP agent is waiting on: its bridge reply, its abandoned flag, the checked plan and
    /// the reports joined across its batches. None for a panel's own call.
    mcp: Option<McpJob>,
    /// The reports of the batches so far, opened once when the run ends; `@progress` never gets here.
    report: String,
    report_markdown: bool,
    pub(crate) progress: Arc<Progress>,
    pub(crate) started: Instant,
    rx: mpsc::Receiver<JobReply>,
    /// A test drives the batches: `next` keeps its sender instead of starting a thread.
    #[cfg(test)]
    no_spawn: bool,
    /// The sender a test uses for the next batch, when `no_spawn`.
    #[cfg(test)]
    test_sender: Option<mpsc::Sender<JobReply>>,
}

/// The MCP `plugin_script_run` a worker job is answering: where its one reply goes, whether the agent's connection
/// went away, the checked row/action and the reports its batches wrote so far.
pub(crate) struct McpJob {
    reply: mpsc::Sender<String>,
    abandoned: Arc<AtomicBool>,
    plan: ScriptRunPlan,
    reports: Reports,
}

impl PanelJob {
    /// Starts a job on a thread of its own: a session of its own whose model is shared until a command changes it, the
    /// plugin's commands registered in it, and the progress the panel reads.
    #[allow(clippy::too_many_arguments)]
    fn start(
        name: &str,
        plugin: &str,
        id: &str,
        function: &str,
        step: &str,
        model: Arc<Model>,
        path: Option<std::path::PathBuf>,
        phase: Option<String>,
        option: Option<String>,
        demolish: Option<String>,
        selection: Vec<bimcraft_core::model::Id>,
        plugins: Plugins,
        params: Map<String, Value>,
        row: Option<String>,
        refresh: Option<String>,
        batch: usize,
        progress: Arc<Progress>,
        read_only: Option<&'static str>,
        luxcore: LuxCoreHandle,
    ) -> PanelJob {
        let (tx, rx) = mpsc::channel();
        spawn_job(
            id.to_string(),
            Arc::clone(&model),
            path.clone(),
            phase.clone(),
            option.clone(),
            demolish.clone(),
            selection.clone(),
            plugins.clone(),
            params.clone(),
            Arc::clone(&progress),
            read_only,
            luxcore.clone(),
            tx,
        );
        PanelJob {
            name: name.to_string(),
            plugin: plugin.to_string(),
            id: id.to_string(),
            function: function.to_string(),
            step: step.to_string(),
            row,
            params,
            refresh,
            batch,
            model,
            path,
            phase,
            option,
            demolish,
            selection,
            plugins,
            luxcore,
            read_only,
            mcp: None,
            report: String::new(),
            report_markdown: false,
            progress,
            started: Instant::now(),
            rx,
            #[cfg(test)]
            no_spawn: false,
            #[cfg(test)]
            test_sender: None,
        }
    }

    /// The next batch of the same run, with `next`'s keys added to the call's parameters and the same progress (the bar
    /// does not reset at a batch boundary).
    fn next(&self, mut params: Map<String, Value>, batch: usize) -> PanelJob {
        let (tx, rx) = mpsc::channel();
        #[cfg(test)]
        let test_sender = if self.no_spawn {
            Some(tx.clone())
        } else {
            spawn_job(
                self.id.clone(),
                Arc::clone(&self.model),
                self.path.clone(),
                self.phase.clone(),
                self.option.clone(),
                self.demolish.clone(),
                self.selection.clone(),
                self.plugins.clone(),
                params.clone(),
                Arc::clone(&self.progress),
                self.read_only,
                self.luxcore.clone(),
                tx,
            );
            None
        };
        #[cfg(not(test))]
        spawn_job(
            self.id.clone(),
            Arc::clone(&self.model),
            self.path.clone(),
            self.phase.clone(),
            self.option.clone(),
            self.demolish.clone(),
            self.selection.clone(),
            self.plugins.clone(),
            params.clone(),
            Arc::clone(&self.progress),
            self.read_only,
            self.luxcore.clone(),
            tx,
        );
        PanelJob {
            name: self.name.clone(),
            plugin: self.plugin.clone(),
            id: self.id.clone(),
            function: self.function.clone(),
            step: self.step.clone(),
            row: self.row.clone(),
            params: std::mem::take(&mut params),
            refresh: self.refresh.clone(),
            batch,
            model: Arc::clone(&self.model),
            path: self.path.clone(),
            phase: self.phase.clone(),
            option: self.option.clone(),
            demolish: self.demolish.clone(),
            selection: self.selection.clone(),
            plugins: self.plugins.clone(),
            luxcore: self.luxcore.clone(),
            read_only: self.read_only,
            mcp: None,
            report: self.report.clone(),
            report_markdown: self.report_markdown,
            progress: Arc::clone(&self.progress),
            started: Instant::now(),
            rx,
            #[cfg(test)]
            no_spawn: self.no_spawn,
            #[cfg(test)]
            test_sender,
        }
    }
}

/// Runs one call in a session of its own, on this thread: the model is shared until a command changes it; the plugin's
/// commands are registered here; the call commits one step of its own in the worker's history, which the window takes
/// as one step of its own ([`bimcraft_core::engine::Session::accept_background`]).
#[allow(clippy::too_many_arguments)]
fn spawn_job(
    id: String,
    model: Arc<Model>,
    path: Option<std::path::PathBuf>,
    phase: Option<String>,
    option: Option<String>,
    demolish: Option<String>,
    selection: Vec<bimcraft_core::model::Id>,
    plugins: Plugins,
    params: Map<String, Value>,
    progress: Arc<Progress>,
    read_only: Option<&'static str>,
    luxcore: LuxCoreHandle,
    tx: mpsc::Sender<JobReply>,
) {
    let fail = tx.clone();
    let spawned = std::thread::Builder::new().name("plugin-call".into()).spawn(move || {
        let mut session = Session::new();
        session.reset_shared(model, path);
        session.use_luxcore_handle(&luxcore);
        session.read_only = read_only;
        (session.phase, session.option, session.demolish) = (phase, option, demolish);
        session.selection = selection;
        session.progress = Some(Arc::clone(&progress));
        plugins.register(&mut session);
        let answer = session.execute(&id, &Value::Object(params));
        let _ = tx.send(JobReply { answer, session: Some(session) });
    });
    if let Err(why) = spawned {
        let _ = fail.send(JobReply { answer: Err(format!("the plugin call couldn't start a thread: {why}")), session: None });
    }
}

/// What a worker sends back: its answer and the session it ran in, which the window accepts as one step.
struct JobReply {
    answer: Result<Value, String>,
    session: Option<Session>,
}

/// A panel job a test drives: it sends each batch's answer itself, and `next` keeps the channel of the batch it starts.
#[cfg(test)]
pub(crate) struct TestJob {
    tx: mpsc::Sender<JobReply>,
    pub(crate) progress: Arc<Progress>,
}

#[cfg(test)]
impl TestJob {
    pub(crate) fn send(&self, answer: Value) {
        let _ = self.tx.send(JobReply { answer: Ok(answer), session: None });
    }
}

#[cfg(test)]
impl BimApp {
    /// Starts a panel job whose batches the test drives: no worker thread answers for it.
    pub(crate) fn start_job_for_test(&mut self, name: &str, progress: Arc<Progress>) -> TestJob {
        let Some(panel) = dock::plugin_palettes().into_iter().find(|panel| panel.name == name) else {
            panic!("no plugin panel is called {name}");
        };
        let (tx, rx) = mpsc::channel();
        let job = PanelJob {
            name: name.to_string(),
            plugin: panel.plugin.to_string(),
            id: String::new(),
            function: String::new(),
            step: "test".to_string(),
            row: None,
            params: Map::new(),
            refresh: None,
            batch: 1,
            model: Arc::clone(&self.session.model),
            path: self.session.path.clone(),
            phase: self.session.phase.clone(),
            option: self.session.option.clone(),
            demolish: self.session.demolish.clone(),
            selection: self.selection.clone(),
            plugins: self.plugins.clone(),
            luxcore: self.session.luxcore_handle(),
            read_only: None,
            mcp: None,
            report: String::new(),
            report_markdown: false,
            progress: Arc::clone(&progress),
            started: Instant::now(),
            rx,
            no_spawn: true,
            test_sender: None,
        };
        let state = self.plugin_panel_states.entry(name.to_string()).or_default();
        state.running = true;
        state.error = None;
        state.progress_done = 0;
        state.progress_total = 0;
        state.progress_shown = 0.0;
        state.progress_run = state.progress_run.wrapping_add(1);
        self.plugin_job = Some(job);
        TestJob { tx, progress }
    }

    /// The channel of the batch a test job started after its last answer, when it has one.
    pub(crate) fn take_next_job_for_test(&mut self) -> Option<TestJob> {
        let job = self.plugin_job.as_mut()?;
        let tx = job.test_sender.take()?;
        Some(TestJob { tx, progress: Arc::clone(&job.progress) })
    }

    /// Puts the `rows` of a `panel_catalog` answer into the panel, as a call's answer does: the test of a row's form
    /// being rebuilt when its `fields` change.
    pub(crate) fn apply_panel_list_for_test(&mut self, name: &str, rows: Value) -> Result<(), String> {
        let Some(panel) = dock::plugin_palettes().into_iter().find(|panel| panel.name == name) else {
            return Err(format!("no plugin panel is called {name}"));
        };
        let answer = PanelAnswer::from_json(&json!({ "list": { "rows": rows } }))?;
        self.apply_panel_answer(name, &panel.widgets, answer);
        Ok(())
    }
}

impl BimApp {
    /// The body of the palette [`crate::dock::Palette::Plugin`] `index`: its label, its fields, its buttons, its table
    /// and its text, as its manifest declares them, and the answer's error line at the foot. The first frame it is open
    /// calls the panel's `on_open`.
    pub(crate) fn plugin_panel_body(&mut self, ui: &mut Ui, index: usize) {
        let Some(panel) = dock::plugin_palette(index) else {
            ui.label(RichText::new(t("The plugin's panel couldn't be shown")).color(pal().error));
            return;
        };
        let name = panel.name;
        let plugin = panel.plugin;
        let widgets = panel.widgets.clone();
        let (on_open, refresh) = (panel.on_open.map(str::to_string), panel.refresh.map(str::to_string));
        let mut state = self.plugin_panel_states.get(name).cloned().unwrap_or_default();
        if !state.opened {
            state.opened = true;
            self.plugin_panel_states.insert(name.to_string(), state.clone());
            if let Some(function) = &on_open {
                self.run_panel_function(name, function, false);
                state = self.plugin_panel_states.get(name).cloned().unwrap_or_default();
            }
        }
        // Escape clears the search, as the cross at its right does: one key, no call to the plugin.
        if !state.search.is_empty() && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            state.search.clear();
            state.open_rows.clear();
        }
        let info = PanelInfo::of(self);
        let mut actions = Vec::new();
        let mut refresh_now = None;
        egui::Frame::new().inner_margin(8.0).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            if let Some(function) = &refresh
                && state.refresh != Some(false)
                && !state.running
                && ui.button(t("Refresh")).clicked()
            {
                refresh_now = Some(function.clone());
            }
            draw_widgets(ui, &widgets, &mut state, &info, &self.session.model, plugin, true, &mut actions);
            if let Some(error) = &state.error {
                ui.add_space(4.0);
                ui.add(Label::new(RichText::new(error).color(pal().error)).selectable(true));
            }
        });
        self.plugin_panel_states.insert(name.to_string(), state);
        if let Some(function) = refresh_now {
            self.run_panel_function(name, &function, false);
        }
        for action in actions {
            if let Some((plugin, row)) = action.open_report {
                self.open_saved_plugin_report(&plugin, &row);
                continue;
            }
            match action.row {
                Some(row) => self.run_panel_row(name, &action.function, &row, action.params.unwrap_or_default()),
                None => self.run_panel_action(name, &action.function, action.refresh),
            }
        }
    }

    /// Whether the palette `index` belongs to a call that is running: its progress row is then shown under its content.
    pub(crate) fn plugin_panel_has_progress(&self, index: usize) -> bool {
        let Some(panel) = dock::plugin_palette(index) else { return false };
        self.plugin_job.as_ref().is_some_and(|job| job.name == panel.name)
    }

    /// The progress row of the palette `index`, pinned under its scrolling content: one bar from the first frame of a run
    /// (the counts, or `Running…`, in it), the stage, the batch and Cancel. The value never goes back and survives a batch
    /// boundary; every line is present from the start, so the list above does not move when progress arrives.
    pub(crate) fn plugin_panel_progress(&mut self, ui: &mut Ui, index: usize) {
        let Some(panel) = dock::plugin_palette(index) else { return };
        let Some((progress, batch, started)) =
            self.plugin_job.as_ref().filter(|job| job.name == panel.name).map(|job| (Arc::clone(&job.progress), job.batch, job.started))
        else {
            return;
        };
        let mut state = self.plugin_panel_states.get(panel.name).cloned().unwrap_or_default();
        let (done, total) = progress.counts();
        let reported_batch = progress.batch();
        let shown_batch = if reported_batch > 0 { reported_batch } else { batch as u64 };
        if total > 0 {
            let fraction = done.min(total) as f32 / total as f32;
            if state.progress_total == 0 || fraction > state.progress_shown {
                state.progress_done = done;
                state.progress_total = total;
                state.progress_shown = fraction;
            }
        }
        let text = if state.progress_total > 0 {
            format!("{} / {}", state.progress_done, state.progress_total)
        } else {
            format!("{} {:.1}s", t("Running…"), started.elapsed().as_secs_f32())
        };
        let animation = ui.scope_id().with(("plugin-progress", index, state.progress_run));
        let shown = ui.ctx().animate_value_with_time(animation, state.progress_shown, 0.25);
        ui.add(egui::ProgressBar::new(shown).text(text));
        let stage = progress.label();
        ui.add_sized([ui.available_width(), 14.0], egui::Label::new(RichText::new(stage).color(pal().muted).size(12.0)).truncate());
        ui.horizontal(|ui| {
            ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button(t("Cancel")).clicked() {
                    progress.cancel();
                }
                ui.with_layout(Layout::left_to_right(egui::Align::Center), |ui| {
                    let height = ui.spacing().interact_size.y;
                    ui.add_sized(
                        [ui.available_width(), height],
                        egui::Label::new(
                            RichText::new(format!("{} {} · {}", t("batch"), shown_batch, t("30 min hang guard")))
                                .color(pal().muted)
                                .size(11.0),
                        )
                        .truncate(),
                    );
                });
            });
        });
        self.plugin_panel_states.insert(panel.name.to_string(), state);
    }

    /// Runs a panel's button as its own batch on a worker thread: the window keeps drawing, the progress bar follows
    /// `@progress`, and Cancel asks the call to stop. `refresh` runs the panel's refresh when the run ends.
    pub(crate) fn run_panel_action(&mut self, name: &str, function: &str, refresh: bool) {
        let Some(panel) = dock::plugin_palettes().into_iter().find(|panel| panel.name == name) else { return };
        let info = PanelInfo::of(self);
        let mut state = self.plugin_panel_states.get(name).cloned().unwrap_or_default();
        let params = match resolve_params(&panel.widgets, &mut state, &info) {
            Ok(params) => params,
            Err(why) => {
                state.error = Some(why);
                self.plugin_panel_states.insert(name.to_string(), state);
                return;
            }
        };
        let refresh = refresh.then(|| panel.refresh.map(str::to_string)).flatten();
        self.start_panel_call(name, function, params, None, refresh);
    }

    /// Yesterday's synchronous entry, kept for the panel's own `on_open` and Refresh: updating the catalog must be
    /// done before the next frame shows it, and it is a read. A button's function goes through
    /// [`BimApp::run_panel_action`] instead, so the window keeps drawing while a script works.
    pub(crate) fn run_panel_function(&mut self, name: &str, function: &str, refresh: bool) {
        let Some(panel) = dock::plugin_palettes().into_iter().find(|panel| panel.name == name) else { return };
        let info = PanelInfo::of(self);
        let mut state = self.plugin_panel_states.get(name).cloned().unwrap_or_default();
        let params = match resolve_params(&panel.widgets, &mut state, &info) {
            Ok(params) => params,
            Err(why) => {
                state.error = Some(why);
                self.plugin_panel_states.insert(name.to_string(), state);
                return;
            }
        };
        let id = format!("plugin:{}:{function}", panel.plugin);
        state.running = true;
        state.error = None;
        self.plugin_panel_states.insert(name.to_string(), state);
        let answer = self.run(&id, Value::Object(params));
        self.show_panel_call(name, answer, true);
        if refresh && let Some(function) = panel.refresh {
            self.run_panel_function(name, function, false);
        }
    }

    /// Starts a batch: the panel's function with `params` on a worker thread, one call per batch. The previous job
    /// must have finished: one call runs at a time.
    fn start_panel_call(&mut self, name: &str, function: &str, params: Map<String, Value>, row: Option<String>, refresh: Option<String>) {
        if self.plugin_job.is_some() {
            self.status = crate::Status { text: t("A plugin call is already running.").to_string(), error: true, folders: Vec::new() };
            return;
        }
        let Some(panel) = dock::plugin_palettes().into_iter().find(|panel| panel.name == name) else { return };
        let id = format!("plugin:{}:{function}", panel.plugin);
        let Some(f) = self.plugin_function(&id) else {
            self.plugins.note(
                panel.plugin,
                bimcraft_plugin::Level::Warning,
                format!("the panel calls `{function}`, which this plugin hasn't"),
            );
            return;
        };
        let plugin_name = self
            .plugins
            .plugins
            .iter()
            .find(|p| p.manifest.id == panel.plugin)
            .map_or_else(|| panel.plugin.to_string(), |p| p.manifest.name.clone());
        // The same name as the step the registered command makes: `merge_steps` turns a run into one entry.
        let step = format!("{plugin_name}: {}", f.label);
        let progress = Arc::new(Progress::new());
        let job = PanelJob::start(
            name,
            panel.plugin,
            &id,
            function,
            &step,
            Arc::clone(&self.session.model),
            self.session.path.clone(),
            self.session.phase.clone(),
            self.session.option.clone(),
            self.session.demolish.clone(),
            self.selection.clone(),
            self.plugins.clone(),
            params,
            row,
            refresh,
            1,
            progress.clone(),
            None,
            self.session.luxcore_handle(),
        );
        if let Some(state) = self.plugin_panel_states.get_mut(name) {
            state.running = true;
            state.error = None;
            state.progress_done = 0;
            state.progress_total = 0;
            state.progress_shown = 0.0;
            state.progress_run = state.progress_run.wrapping_add(1);
        }
        self.plugin_job = Some(job);
    }

    /// The loaded plugins' list-panel rows for `plugin_script_list`, called on this session in a read-only
    /// transaction so the catalog never changes the project, its undo history or the open panels. `read_only` is an
    /// agent's own ask (`mcp --connect --read-only`), which says so in a refusal; a window that lets agents only read
    /// says that instead.
    pub(crate) fn plugin_script_catalog(
        &mut self,
        plugin: Option<&str>,
        panel: Option<&str>,
        read_only: bool,
    ) -> Result<ScriptCatalog, String> {
        let how = if !self.agents.edit {
            bimcraft_core::bridge::LET_EDIT
        } else if read_only {
            bimcraft_core::bridge::ASKED
        } else {
            bimcraft_plugin::scripts::CATALOG_READ_ONLY
        };
        self.session.selection = self.selection.clone();
        let plugins = &self.plugins;
        let session = &mut self.session;
        session.reading(how, |s| {
            bimcraft_plugin::scripts::list_scripts_with(plugins, plugin, panel, &mut |command, params| s.execute(command, params))
        })
    }

    /// Starts an MCP `plugin_script_run`: the checked plan's first batch on a worker thread, its one reply sent when
    /// the last (or failing) batch ends. A second run while one is going is refused.
    pub(crate) fn start_mcp_script_job(
        &mut self,
        plan: ScriptRunPlan,
        reply: mpsc::Sender<String>,
        abandoned: Arc<AtomicBool>,
        read_only: bool,
    ) -> Result<(), String> {
        if self.plugin_job.is_some() {
            return Err("a plugin script is already running; wait for it to finish".into());
        }
        let how = if !self.agents.edit {
            Some(bimcraft_core::bridge::LET_EDIT)
        } else if read_only {
            Some(bimcraft_core::bridge::ASKED)
        } else {
            None
        };
        let progress = Arc::new(Progress::new());
        let mut job = PanelJob::start(
            "mcp",
            &plan.plugin,
            &plan.command,
            &plan.action.function,
            &plan.step,
            Arc::clone(&self.session.model),
            self.session.path.clone(),
            self.session.phase.clone(),
            self.session.option.clone(),
            self.session.demolish.clone(),
            self.selection.clone(),
            self.plugins.clone(),
            plan.initial_params(),
            Some(plan.row.id.clone()),
            None,
            1,
            progress,
            how,
            self.session.luxcore_handle(),
        );
        job.mcp = Some(McpJob { reply, abandoned, plan, reports: Reports::default() });
        self.plugin_job = Some(job);
        Ok(())
    }

    /// The progress row of an MCP `plugin_script_run` in the status bar: the stage and counts of the batch running,
    /// its batch number, and Cancel, which stops the batches after the one running. Nothing for a panel's call.
    pub(crate) fn plugin_script_progress(&mut self, ui: &mut Ui) {
        let Some(job) = self.plugin_job.as_ref().filter(|job| job.mcp.is_some()) else { return };
        let (progress, batch, started) = (Arc::clone(&job.progress), job.batch, job.started);
        let (done, total) = progress.counts();
        let reported_batch = progress.batch();
        let shown_batch = if reported_batch > 0 { reported_batch } else { batch as u64 };
        let text = if total > 0 {
            format!("{} / {total}", done.min(total))
        } else {
            format!("{} {:.1}s", t("Running…"), started.elapsed().as_secs_f32())
        };
        let fraction = if total > 0 { (done.min(total) as f32 / total as f32).clamp(0.0, 1.0) } else { 0.0 };
        ui.add(egui::ProgressBar::new(fraction).desired_width(120.0).fill(pal().accent).text(text));
        let stage = progress.label();
        if !stage.is_empty() {
            ui.label(RichText::new(stage).color(pal().muted).size(12.0));
        }
        ui.label(RichText::new(format!("{} {}", t("batch"), shown_batch)).color(pal().muted).size(11.0));
        if ui.button(t("Cancel")).clicked() {
            progress.cancel();
        }
    }

    /// Takes a worker's answer when it has one, every frame while it runs: the batch is accepted as one step, the panel
    /// shows its answer, and a `next` starts the next batch by itself. The bar is the script's `@progress`
    /// and survives batch boundaries; Cancel and the 30-minute hang guard stop the run.
    pub(crate) fn poll_plugin_job(&mut self, ctx: &egui::Context) {
        let Some(mut job) = self.plugin_job.take() else { return };
        if job.mcp.as_ref().is_some_and(|mcp| mcp.abandoned.load(Ordering::SeqCst)) {
            job.progress.cancel();
        }
        match job.rx.try_recv() {
            Ok(reply) => {
                if job.mcp.is_some() {
                    self.poll_mcp_job(job, reply, ctx);
                    return;
                }
                let name = job.name.clone();
                match reply.answer {
                    Ok(mut value) => {
                        if let Some(report) = value.get("report") {
                            match crate::plugins::report_parts(report) {
                                Ok((text, format)) => {
                                    if !job.report.is_empty() {
                                        job.report.push_str("\n\n");
                                    }
                                    job.report.push_str(&text);
                                    job.report_markdown |= matches!(format, crate::plugins::ReportFormat::Markdown);
                                }
                                Err(why) => {
                                    let plugin = dock::plugin_palettes()
                                        .into_iter()
                                        .find(|panel| panel.name == name)
                                        .map_or("plugins", |panel| panel.plugin);
                                    self.plugins.note(plugin, bimcraft_plugin::Level::Warning, why);
                                }
                            }
                        }
                        if let Some(object) = value.as_object_mut() {
                            object.remove("report");
                        }
                        if let Some(session) = reply.session {
                            self.session.accept_background(session, &job.step);
                            // Every batch is one step of its own in the worker; the window shows one per run.
                            self.session.merge_steps(&job.step, &job.step);
                        }
                        let next = value.get("next").and_then(Value::as_object).cloned();
                        let continues = next.is_some() && !job.progress.cancelled();
                        if !continues {
                            // The one visible entry of a run says it is the whole run.
                            let label = format!("{} (all batches)", job.step);
                            self.session.merge_steps(&job.step, &label);
                        }
                        self.show_panel_call(&name, Some(value), false);
                        if continues && let Some(state) = self.plugin_panel_states.get_mut(&name) {
                            // The next batch is the same run: its panel stays busy and its bar stays up.
                            state.running = true;
                        }
                        if !continues && !job.report.is_empty() {
                            if let Some(row) = job.row.as_deref().or_else(|| job.params.get("row").and_then(Value::as_str)) {
                                self.save_last_plugin_report(&job.plugin, row, &job.report);
                            }
                            let title = dock::plugin_palettes()
                                .into_iter()
                                .find(|panel| panel.name == name)
                                .map_or_else(|| name.clone(), |panel| panel.title.to_string());
                            let format = if job.report_markdown {
                                crate::plugins::ReportFormat::Markdown
                            } else {
                                crate::plugins::ReportFormat::Text
                            };
                            self.open_plugin_report(title, &job.report, format);
                        }
                        if continues {
                            let mut params = job.params.clone();
                            if let Some(next) = next {
                                params.extend(next);
                            }
                            let batch = job.batch + 1;
                            // The next host batch starts without the previous batch's `@batch` label: a script
                            // numbers it again if it wants to.
                            job.progress.clear_reported_batch();
                            // The next batch starts from the project the last one was accepted into, not from the
                            // model the run began with: a batch that only read the old model would overwrite what the
                            // batches before it made (every elevation but the last).
                            job.model = Arc::clone(&self.session.model);
                            self.plugin_job = Some(job.next(params, batch));
                            ctx.request_repaint_after(Duration::from_millis(100));
                            return;
                        }
                        if let Some(refresh) = job.refresh.clone() {
                            self.run_panel_function(&name, &refresh, false);
                        }
                    }
                    Err(why) => {
                        if let Some(state) = self.plugin_panel_states.get_mut(&name) {
                            state.running = false;
                            state.error = Some(why.clone());
                        }
                        self.status = crate::Status { text: why, error: true, folders: Vec::new() };
                    }
                }
            }
            Err(mpsc::TryRecvError::Empty) => {
                // The hang guard counts in the host too; asking here stops a call at the next host function even if
                // the panel is the one that noticed the time first. A host command that never looks still returns
                // to the host's own check and fails the batch there.
                if job.started.elapsed() > bimcraft_plugin::runtime::MAX_BATCH {
                    job.progress.cancel_with(&format!(
                        "the batch took more than {} min and was stopped",
                        bimcraft_plugin::runtime::MAX_BATCH.as_secs() / 60
                    ));
                }
                self.plugin_job = Some(job);
                ctx.request_repaint_after(Duration::from_millis(100));
            }
            Err(mpsc::TryRecvError::Disconnected) => {
                let why = "the plugin call's thread ended without an answer".to_string();
                if let Some(mcp) = job.mcp.take() {
                    let abandoned = mcp.abandoned.load(Ordering::SeqCst);
                    let error = run_failure(mcp.plan.context(), job.batch, job.batch - 1, &why);
                    let _ = mcp.reply.send(bimcraft_core::bridge::reply(Err(error.clone())));
                    if !abandoned {
                        self.status = crate::Status { text: error, error: true, folders: Vec::new() };
                    }
                } else {
                    if let Some(state) = self.plugin_panel_states.get_mut(&job.name) {
                        state.running = false;
                        state.error = Some(why.clone());
                    }
                    self.status = crate::Status { text: why, error: true, folders: Vec::new() };
                }
            }
        }
    }

    /// One finished batch of an MCP `plugin_script_run`: its report joins the run's, the batch is accepted into the
    /// project, a `next` starts the following batch on a worker thread, and the last (or a failure, or Cancel between
    /// batches) sends the single bridge reply. Already accepted batches stay either way.
    fn poll_mcp_job(&mut self, mut job: PanelJob, reply: JobReply, ctx: &egui::Context) {
        let Some(mut mcp) = job.mcp.take() else { return };
        let context = mcp.plan.context();
        let abandoned = mcp.abandoned.load(Ordering::SeqCst);
        match reply.answer {
            Ok(value) => {
                collect_report(&mut mcp.reports, &value, &job.plugin, &self.plugins);
                if let Some(session) = reply.session {
                    self.session.accept_background(session, &job.step);
                    // Every batch is one step of its own in the worker; the window shows one per run.
                    self.session.merge_steps(&job.step, &job.step);
                }
                let next = value.get("next").and_then(Value::as_object).cloned();
                let cancelled = job.progress.cancelled();
                if next.is_some() && !cancelled {
                    let mut params = job.params.clone();
                    if let Some(next) = next {
                        params.extend(next);
                    }
                    let batch = job.batch + 1;
                    // The next host batch starts without the previous batch's `@batch` label: a script numbers it
                    // again if it wants to.
                    job.progress.clear_reported_batch();
                    // The next batch starts from the project the last one was accepted into.
                    job.model = Arc::clone(&self.session.model);
                    let mut next_job = job.next(params, batch);
                    next_job.mcp = Some(mcp);
                    self.plugin_job = Some(next_job);
                    ctx.request_repaint_after(Duration::from_millis(100));
                    return;
                }
                self.session.merge_steps(&job.step, &all_batches_label(&job.step));
                if next.is_some() {
                    // Cancelled (or the hang guard stopped it) with batches left: the accepted ones stay.
                    let why = job.progress.why();
                    let error = run_cancelled(context, job.batch, job.batch, &why);
                    let _ = mcp.reply.send(bimcraft_core::bridge::reply(Err(error.clone())));
                    if !abandoned {
                        self.status = crate::Status { text: error, error: true, folders: Vec::new() };
                    }
                    return;
                }
                let result = json!({
                    "plugin": job.plugin,
                    "panel": mcp.plan.panel,
                    "row": job.row.clone().unwrap_or_default(),
                    "action": job.function,
                    "batches": job.batch,
                    "report": mcp.reports.json(),
                });
                let _ = mcp.reply.send(bimcraft_core::bridge::reply(Ok(result)));
            }
            Err(why) => {
                let error = run_failure(context, job.batch, job.batch - 1, &why);
                let _ = mcp.reply.send(bimcraft_core::bridge::reply(Err(error.clone())));
                if !abandoned {
                    self.status = crate::Status { text: error, error: true, folders: Vec::new() };
                }
            }
        }
    }

    /// Runs a row's action: the function of the panel's plugin with `{"row": "<id>"}` and the values of the row's form.
    /// One call, one step of undo; the answer fills the panel as a button's does, and the panel refreshes after it.
    pub(crate) fn run_panel_row(&mut self, name: &str, function: &str, row: &str, mut params: Map<String, Value>) {
        let Some(panel) = dock::plugin_palettes().into_iter().find(|panel| panel.name == name) else { return };
        let id = format!("plugin:{}:{function}", panel.plugin);
        if self.plugin_function(&id).is_none() {
            self.plugins.note(
                panel.plugin,
                bimcraft_plugin::Level::Warning,
                format!("the row calls `{function}`, which this plugin hasn't"),
            );
            return;
        }
        params.insert("row".to_string(), Value::String(row.to_string()));
        let refresh = panel.refresh.map(str::to_string);
        self.start_panel_call(name, function, params, Some(row.to_string()), refresh);
    }

    /// Shows what a panel's call answered: the values, text, table, list and error line, or the reason the window says
    /// the answer is broken. A report opens in its own window, as any function's does.
    fn show_panel_call(&mut self, name: &str, answer: Option<Value>, open_report: bool) {
        let Some(panel) = dock::plugin_palettes().into_iter().find(|panel| panel.name == name) else { return };
        let (plugin, title) = (panel.plugin, panel.title);
        if let Some(state) = self.plugin_panel_states.get_mut(name) {
            state.running = false;
            // A call that failed — a trap, a limit, a refused change — says so in the panel too, and leaves what it showed.
            if answer.is_none() && self.status.error {
                state.error = Some(self.status.text.clone());
            }
        }
        let Some(value) = answer else { return };
        if let Some(show) = value.get("refresh").and_then(Value::as_bool)
            && let Some(state) = self.plugin_panel_states.get_mut(name)
        {
            state.refresh = Some(show);
        }
        if let Some(panel_answer) = value.get("panel") {
            match PanelAnswer::from_json(panel_answer) {
                Ok(answer) => self.apply_panel_answer(name, &panel.widgets, answer),
                Err(why) => {
                    self.plugins.note(plugin, bimcraft_plugin::Level::Warning, why.clone());
                    self.status =
                        crate::Status { text: tf("The plugin's panel couldn't be shown: {}", &[&why]), error: true, folders: Vec::new() };
                }
            }
        }
        if let Some(dialog) = value.get("dialog").filter(|dialog| !dialog.is_null()) {
            self.apply_plugin_dialog(plugin, dialog, Some(name));
        }
        if open_report && let Some(report) = value.get("report") {
            match crate::plugins::report_parts(report) {
                Ok((text, format)) => self.open_plugin_report(title.to_string(), &text, format),
                Err(why) => self.plugins.note(plugin, bimcraft_plugin::Level::Warning, why),
            }
        }
    }

    /// Puts an answer's values into the panel's widgets, its table, text and error line. A value for a widget the
    /// panel hasn't is one line in the plugin log. The answer's `badge` is taken and never shown: the panel's name is
    /// the plugin's and the panel's own, with no state the plugin can put in it.
    fn apply_panel_answer(&mut self, name: &str, widgets: &[Widget], answer: PanelAnswer) {
        let units = self.session.model.units;
        let mut state = self.plugin_panel_states.get(name).cloned().unwrap_or_default();
        let mut known = Vec::new();
        collect_ids(widgets, &mut known);
        let plugin = dock::plugin_palettes().into_iter().find(|panel| panel.name == name).map_or("plugins", |panel| panel.plugin);
        for (id, value) in answer.values {
            if !known.iter().any(|k| k == &id) {
                self.plugins.note(plugin, bimcraft_plugin::Level::Info, format!("the panel's answer names `{id}`, which the panel hasn't"));
                continue;
            }
            let Some(widget) = find_widget(widgets, &id) else { continue };
            if let Some(value) = value_of(widget, &value, units) {
                state.values.insert(id, value);
            }
        }
        if let Some(text) = answer.text {
            for widget in text_widgets(widgets) {
                if let Widget::TextPanel { id, .. } | Widget::Text { id, readonly: true, .. } = widget {
                    state.texts.insert(id.clone(), text.clone());
                }
            }
        }
        if let Some(table) = answer.table {
            state.table = Some(table);
        }
        if let Some(mut list) = answer.list {
            // A row's data is the plugin's: an icon outside the host's set leaves the row without one, and an action that
            // names no function of this plugin is dropped, each with one line in the log; neither breaks the panel.
            let functions: Vec<String> = self
                .plugins
                .plugins
                .iter()
                .find(|p| p.manifest.id == plugin && p.status.is_loaded())
                .map(|p| p.manifest.functions.iter().map(|f| f.id.clone()).collect())
                .unwrap_or_default();
            for row in &mut list.rows {
                if let Some(icon) = &row.icon
                    && !bimcraft_plugin::ICONS.contains(&icon.as_str())
                {
                    self.plugins.note(
                        plugin,
                        bimcraft_plugin::Level::Warning,
                        format!("the row `{}` names the icon `{icon}`, which the host hasn't", row.id),
                    );
                    row.icon = None;
                }
                for action in &mut row.actions {
                    if !functions.contains(&action.function) {
                        self.plugins.note(
                            plugin,
                            bimcraft_plugin::Level::Warning,
                            format!("the row `{}` calls `{}`, which this plugin hasn't", row.id, action.function),
                        );
                    }
                    if let Some(icon) = &action.icon
                        && !bimcraft_plugin::ICONS.contains(&icon.as_str())
                    {
                        action.icon = None;
                    }
                }
                row.actions.retain(|action| functions.contains(&action.function));
            }
            // A row that hid keeps its form until it is back; a row that is gone loses it, and a new one starts at defaults.
            // A row keeps its form while its `fields` are the same; when they change the form is rebuilt, and the values of
            // the fields that remain are carried over by their `id` (a value the new schema can't read is left at default).
            let ids: Vec<String> = list.rows.iter().map(|row| row.id.clone()).collect();
            state.open_rows.retain(|id| ids.contains(id));
            let mut rows = BTreeMap::new();
            for row in &list.rows {
                let form = match state.rows.remove(&row.id) {
                    Some(form) if form.schema() == row.fields.as_slice() => form,
                    Some(old) => {
                        let mut rebuilt = PluginForm::from_field_list(&row.fields, &self.session.model);
                        if let Ok(values) = old.resolve_values(&self.session.model) {
                            rebuilt.apply_values(&values, &self.session.model);
                        }
                        rebuilt
                    }
                    None => PluginForm::from_field_list(&row.fields, &self.session.model),
                };
                rows.insert(row.id.clone(), form);
            }
            state.rows = rows;
            state.list = Some(list);
        }
        state.error = answer.error;
        self.plugin_panel_states.insert(name.to_string(), state);
    }
}

/// What the panel's widgets are drawn against: the project's levels and library, and the selection's size.
struct PanelInfo {
    levels: Vec<String>,
    library: Vec<(String, String)>,
    selected: usize,
    units: Units,
    report_dirs: Vec<std::path::PathBuf>,
}

impl PanelInfo {
    fn of(app: &BimApp) -> PanelInfo {
        let model = &app.session.model;
        PanelInfo {
            levels: model.levels().iter().map(|(_, level)| level.name.clone()).collect(),
            library: model.library.entries().map(|(_, e)| (e.kind.to_string(), e.name.clone())).collect(),
            selected: app.selection.len(),
            units: model.units,
            report_dirs: app.report_dirs(),
        }
    }

    fn of_kind(&self, kind: &str) -> Vec<&str> {
        self.library.iter().filter(|(k, _)| k == kind).map(|(_, name)| name.as_str()).collect()
    }
}

fn collect_ids(widgets: &[Widget], ids: &mut Vec<String>) {
    for widget in widgets {
        if let Some(id) = widget.id() {
            ids.push(id.to_string());
        }
        collect_ids(widget.children(), ids);
    }
}

fn find_widget<'a>(widgets: &'a [Widget], id: &str) -> Option<&'a Widget> {
    for widget in widgets {
        if widget.id() == Some(id) {
            return Some(widget);
        }
        if let Some(found) = find_widget(widget.children(), id) {
            return Some(found);
        }
    }
    None
}

fn text_widgets(widgets: &[Widget]) -> Vec<&Widget> {
    let mut out = Vec::new();
    for widget in widgets {
        match widget {
            Widget::TextPanel { .. } | Widget::Text { .. } => out.push(widget),
            _ => out.extend(text_widgets(widget.children())),
        }
    }
    out
}

/// A value of an answer as the widget that takes it reads it: a number in the project's units, a text, a box's state
/// or a choice of its list. None: the widget doesn't take one.
fn value_of(widget: &Widget, value: &Value, units: Units) -> Option<PanelValue> {
    match widget {
        Widget::Text { .. } | Widget::Level { .. } | Widget::Library { .. } => value.as_str().map(|s| PanelValue::Text(s.to_string())),
        Widget::Number { unit, .. } => value.as_f64().map(|mm| PanelValue::Number(show_number(units, *unit, mm))),
        Widget::Checkbox { .. } => value.as_bool().map(PanelValue::Bool),
        Widget::Select { options, .. } => {
            options.iter().find(|c| values_equal(&c.value, value)).map(|c| PanelValue::Select(c.value.clone()))
        }
        _ => None,
    }
}

/// A number as a field shows it: a length in the project's units, an area or a volume likewise, an angle in degrees.
fn show_number(units: Units, unit: Unit, mm: f64) -> String {
    match unit {
        Unit::Length => units.field(mm),
        Unit::Area => format!("{:.2}", mm * units.area(1.0).0),
        Unit::Volume => format!("{:.3}", mm * units.area(1.0).0 / if units.imperial() { 304.8 } else { 1000.0 }),
        Unit::Angle | Unit::None => format!("{mm}"),
    }
}

/// How many millimetres, square millimetres, cubic millimetres or degrees one of the project's units is.
fn model_unit(units: Units, unit: Unit) -> f64 {
    let area = units.area(1.0).0;
    match unit {
        Unit::Length => 1.0,
        Unit::Area => 1.0 / area,
        Unit::Volume => {
            let linear = if units.imperial() { 304.8 } else { 1000.0 };
            linear / area
        }
        Unit::Angle | Unit::None => 1.0,
    }
}

/// The parameters a call of the panel gets: each writable widget's id and its value. A number the user couldn't type is
/// an error that names the field; a read-only widget is not sent.
fn resolve_params(widgets: &[Widget], state: &mut PluginPanelState, info: &PanelInfo) -> Result<Map<String, Value>, String> {
    let units = info.units;
    let mut params = Map::new();
    for widget in widgets {
        match widget {
            Widget::Text { id, readonly: false, .. } => {
                let text = state.values.get(id).map(PanelValue::text).unwrap_or_default();
                params.insert(id.clone(), Value::String(text));
            }
            Widget::Level { id, .. } => {
                let first = info.levels.first().cloned().unwrap_or_default();
                let value = state.values.entry(id.clone()).or_insert_with(|| PanelValue::Text(first));
                params.insert(id.clone(), Value::String(value.text()));
            }
            Widget::Library { id, kind, .. } => {
                let first = info.of_kind(kind).first().map_or_else(String::new, |n| (*n).to_string());
                let value = state.values.entry(id.clone()).or_insert_with(|| PanelValue::Text(first));
                params.insert(id.clone(), Value::String(value.text()));
            }
            Widget::Number { id, label, unit, min, max, .. } => {
                let text = state.values.get(id).map(PanelValue::text).unwrap_or_default();
                let text = text.trim();
                if text.is_empty() {
                    continue;
                }
                let n = read_number(units, *unit, text).ok_or_else(|| tf("{}: A number is expected", &[label]))?;
                if min.is_some_and(|min| n < min) || max.is_some_and(|max| n > max) {
                    return Err(tf("{}: Out of range", &[label]));
                }
                params.insert(id.clone(), json!(n));
            }
            Widget::Checkbox { id, .. } => {
                let on = matches!(state.values.get(id), Some(PanelValue::Bool(true)));
                params.insert(id.clone(), json!(on));
            }
            Widget::Select { id, .. } => {
                let value = state.values.get(id).map(PanelValue::json).unwrap_or(Value::Null);
                params.insert(id.clone(), value);
            }
            Widget::Row { widgets } | Widget::Group { widgets, .. } => {
                params.extend(resolve_params(widgets, state, info)?);
            }
            _ => {}
        }
    }
    Ok(params)
}

/// A number typed, in the widget's unit: a length with its unit (as any length field reads), an area, a volume or an
/// angle as a number of the project's.
fn read_number(units: Units, unit: Unit, text: &str) -> Option<f64> {
    match unit {
        Unit::Length => units.parse(text),
        Unit::Area | Unit::Volume => {
            let n = plain_number(text)?;
            let value = n * model_unit(units, unit);
            value.is_finite().then_some(value)
        }
        Unit::Angle | Unit::None => plain_number(text),
    }
}

/// A number with a unit's sign after it (`42.5 m²`, `3 m³`, `90°`): read as the number.
fn plain_number(text: &str) -> Option<f64> {
    let text = text.trim();
    for suffix in ["m²", "m2", "m³", "m3", "ft²", "ft2", "ft³", "ft3", "°", "deg", "mm"] {
        if let Some(rest) = text.strip_suffix(suffix) {
            return rest.trim().parse().ok();
        }
    }
    text.parse().ok()
}

#[allow(clippy::too_many_arguments)]
fn draw_widgets(
    ui: &mut Ui,
    widgets: &[Widget],
    state: &mut PluginPanelState,
    info: &PanelInfo,
    model: &bimcraft_core::model::Model,
    plugin: &str,
    filter_groups: bool,
    actions: &mut Vec<Action>,
) {
    let query = state.search.trim().to_lowercase();
    for widget in widgets {
        // The host filters a top-level group's title as it filters a list's rows; a group that hides takes its widgets
        // with it. A group inside a row or another group is a form, not a heading: it is never filtered.
        if filter_groups
            && !query.is_empty()
            && let Widget::Group { title, .. } = widget
            && !title.to_lowercase().contains(&query)
        {
            continue;
        }
        draw_widget(ui, widget, state, info, model, plugin, actions);
    }
}

fn draw_widget(
    ui: &mut Ui,
    widget: &Widget,
    state: &mut PluginPanelState,
    info: &PanelInfo,
    model: &bimcraft_core::model::Model,
    plugin: &str,
    actions: &mut Vec<Action>,
) {
    let enabled = !state.running;
    match widget {
        Widget::Label { text } => {
            ui.add(Label::new(RichText::new(text)).wrap());
        }
        Widget::Row { widgets } => {
            // Equal columns: a field that takes `ui.available_width()` inside a plain horizontal row would take the
            // whole width and push its neighbours out of the palette.
            ui.columns(widgets.len().max(1), |cols| {
                for (col, widget) in cols.iter_mut().zip(widgets) {
                    draw_widget(col, widget, state, info, model, plugin, actions);
                }
            });
        }
        Widget::Group { title, widgets, collapsed } => {
            egui::CollapsingHeader::new(RichText::new(title).strong())
                .id_salt(("plugin-group", title))
                .default_open(!collapsed)
                .show(ui, |ui| draw_widgets(ui, widgets, state, info, model, plugin, false, actions));
        }
        Widget::Text { id, label, readonly, multiline, unit } => {
            let value = state.values.entry(id.clone()).or_insert_with(|| PanelValue::Text(String::new()));
            if *readonly {
                let text = state.texts.get(id).cloned().unwrap_or_default();
                caption(ui, label, *unit, info);
                ui.add(Label::new(RichText::new(text).monospace()).selectable(true));
            } else {
                let PanelValue::Text(text) = value else { return };
                let named = caption(ui, label, *unit, info);
                let edit = if *multiline { TextEdit::multiline(text).desired_rows(3) } else { TextEdit::singleline(text) };
                ui.add(edit.desired_width(ui.available_width())).labelled_by(named);
            }
        }
        Widget::Number { id, label, unit, .. } => {
            let value = state.values.entry(id.clone()).or_insert_with(|| PanelValue::Number(String::new()));
            let PanelValue::Number(text) = value else { return };
            let named = caption(ui, label, *unit, info);
            let hint = match unit {
                Unit::Length => info.units.length(0.0),
                _ => String::new(),
            };
            let edit = TextEdit::singleline(text).hint_text(hint).desired_width(ui.available_width());
            ui.add_enabled(enabled, edit).labelled_by(named);
        }
        Widget::Checkbox { id, label } => {
            let value = state.values.entry(id.clone()).or_insert(PanelValue::Bool(false));
            let PanelValue::Bool(on) = value else { return };
            ui.add_enabled(enabled, egui::Checkbox::new(on, label));
        }
        Widget::Select { id, label, options } => {
            let value = state.values.entry(id.clone()).or_insert_with(|| PanelValue::Select(options[0].value.clone()));
            let PanelValue::Select(now) = value else { return };
            let shown = options.iter().find(|c| &c.value == now).map_or_else(|| now.to_string(), |c| c.label.clone());
            let named = caption(ui, label, Unit::None, info);
            egui::ComboBox::from_id_salt(("plugin-select", id))
                .selected_text(shown)
                .width(ui.available_width())
                .show_ui(ui, |ui| {
                    for choice in options {
                        let text = choice.label.clone();
                        ui.selectable_value(now, choice.value.clone(), text).labelled_by(named);
                    }
                })
                .response
                .labelled_by(named);
        }
        Widget::Level { id, label } => {
            let first = info.levels.first().cloned().unwrap_or_default();
            let value = state.values.entry(id.clone()).or_insert_with(|| PanelValue::Text(first));
            let PanelValue::Text(now) = value else { return };
            let named = caption(ui, label, Unit::None, info);
            ComboBox::from_id_salt(("plugin-level", id))
                .selected_text(now.clone())
                .width(ui.available_width())
                .show_ui(ui, |ui| {
                    for level in &info.levels {
                        ui.selectable_value(now, level.clone(), level).labelled_by(named);
                    }
                })
                .response
                .labelled_by(named);
        }
        Widget::Library { id, label, kind } => {
            let names = info.of_kind(kind);
            let first = names.first().map_or_else(String::new, |n| (*n).to_string());
            let value = state.values.entry(id.clone()).or_insert_with(|| PanelValue::Text(first));
            let PanelValue::Text(now) = value else { return };
            let named = caption(ui, label, Unit::None, info);
            ComboBox::from_id_salt(("plugin-library", id))
                .selected_text(now.clone())
                .width(ui.available_width())
                .show_ui(ui, |ui| {
                    for name in names {
                        ui.selectable_value(now, name.to_string(), name).labelled_by(named);
                    }
                })
                .response
                .labelled_by(named);
        }
        Widget::Selection { label, .. } => {
            let text =
                if info.selected == 0 { t("Nothing selected").to_string() } else { tf("{} selected", &[&info.selected.to_string()]) };
            caption(ui, label, Unit::None, info);
            ui.label(RichText::new(text).color(pal().muted));
        }
        Widget::Button { label, function, icon, enabled_when, .. } => {
            let ready = enabled_when
                .as_ref()
                .is_none_or(|when| state.values.get(&when.widget).is_some_and(|value| values_equal(&value.json(), &when.equals)));
            let icon = crate::plugins::icon_of_named(icon.as_deref());
            let clicked = ui
                .horizontal(|ui| {
                    let (rect, _) = ui.allocate_exact_size(egui::vec2(16.0, 16.0), egui::Sense::hover());
                    crate::icons::paint(ui.painter(), icon, rect, pal().muted);
                    ui.add_enabled(enabled && ready, egui::Button::new(label)).on_hover_text(t("Runs the plugin's command")).clicked()
                })
                .inner;
            if clicked {
                actions.push(Action { function: function.clone(), refresh: true, row: None, params: None, open_report: None });
            }
        }
        Widget::Search { id, placeholder } => {
            // The host's own filter: no call to the plugin, no value in the settings file. The cross clears it, as Escape does.
            // The field keeps the whole width; the cross floats over its right edge and is painted, not a glyph: the
            // interface's font has no ✕, and one more widget in the row would change the docked palette's width.
            let width = ui.available_width();
            let edit = TextEdit::singleline(&mut state.search)
                .margin(egui::Margin { left: 6, right: 26, top: 2, bottom: 2 })
                .hint_text(if placeholder.is_empty() { t("Search") } else { placeholder.as_str() });
            let response = ui.add_sized([width, 22.0], edit);
            if !state.search.is_empty() {
                let rect = egui::Rect::from_center_size(response.rect.right_center() - egui::vec2(13.0, 0.0), egui::vec2(18.0, 18.0));
                let hit = ui.interact(rect, ui.scope_id().with(("plugin-search-clear", id)), egui::Sense::click());
                let ink = if hit.hovered() { pal().text } else { pal().muted };
                let cross = rect.shrink(5.0);
                let painter = ui.painter();
                painter.line_segment([cross.left_top(), cross.right_bottom()], egui::Stroke::new(1.5, ink));
                painter.line_segment([cross.right_top(), cross.left_bottom()], egui::Stroke::new(1.5, ink));
                if hit.on_hover_text(t("Clear search")).clicked() {
                    state.search.clear();
                    state.open_rows.clear();
                }
            }
        }
        Widget::List { id, height, empty } => {
            list_ui(ui, id, *height, empty, state, model, plugin, &info.report_dirs, actions);
        }
        Widget::Table { id, columns } => {
            caption(ui, id, Unit::None, info);
            table_ui(ui, id, columns, state.table.as_ref());
        }
        Widget::TextPanel { id, height } => {
            let text = state.texts.get(id).cloned().unwrap_or_default();
            ScrollArea::vertical().id_salt(("plugin-text", id)).max_height(height.unwrap_or(160.0)).auto_shrink([false, true]).show(
                ui,
                |ui| {
                    ui.add(Label::new(RichText::new(text).monospace()).selectable(true));
                },
            );
        }
        Widget::Separator => {
            ui.separator();
        }
    }
}

/// The largest preview string a row may carry, bytes: the plugin's answer is held to this too.
const MAX_LIST_PREVIEW: usize = 128 << 10;
/// The largest side, in pixels, of a preview picture a list row decodes.
const MAX_LIST_PREVIEW_SIDE: u32 = 128;
/// The largest side, in pixels, of a `preview_large` picture in an expanded dialog row.
const MAX_LARGE_PREVIEW_SIDE: u32 = 256;
/// The size, in points, of the large preview box drawn inside an expanded dialog row.
pub(crate) const LARGE_PREVIEW_BOX: egui::Vec2 = egui::vec2(96.0, 64.0);
/// The side, in points, of the thumbnail drawn beside a row's title.
const LIST_PREVIEW_SIZE: f32 = 24.0;

/// Decoded row previews, kept in the egui context's temporary data so a picture is decoded once and its texture stays
/// alive while any row shows it. Not `Debug`: a `TextureHandle` isn't.
#[derive(Clone, Default)]
struct ListPreviewCache {
    textures: std::collections::HashMap<u64, Option<egui::TextureHandle>>,
}

impl ListPreviewCache {
    fn id() -> egui::Id {
        egui::Id::unique("bimcraft-plugin-list-preview-cache")
    }
}

/// The texture of a row's `preview` when it is a small PNG as `data:image/png;base64,…`: decoded once and cached;
/// none for another string, a damaged picture or one over the side limit.
pub(crate) fn list_preview_texture(ctx: &egui::Context, source: &str) -> Option<egui::TextureHandle> {
    preview_texture(ctx, source, MAX_LIST_PREVIEW_SIDE, 0)
}

/// The texture of a dialog row's `preview_large`, up to 256×256 px, with its own cache entry.
pub(crate) fn large_preview_texture(ctx: &egui::Context, source: &str) -> Option<egui::TextureHandle> {
    preview_texture(ctx, source, MAX_LARGE_PREVIEW_SIDE, 1)
}

/// Whether a `preview_large` data URI is a PNG within the byte and side limits, so a damaged picture gets one warning
/// in the plugin log and leaves the row without an image instead of breaking the dialog.
pub(crate) fn valid_large_preview(source: &str) -> bool {
    let Some(encoded) = source.strip_prefix("data:image/png;base64,") else { return false };
    if source.len() > MAX_LIST_PREVIEW {
        return false;
    }
    let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(encoded.as_bytes()) else { return false };
    if bytes.is_empty() || bytes.len() > MAX_LIST_PREVIEW {
        return false;
    }
    let mut decoder = png::Decoder::new(bytes.as_slice());
    decoder.set_limits(png::Limits { bytes: 2 << 20 });
    let Ok(reader) = decoder.read_info() else { return false };
    let info = reader.info();
    info.width > 0 && info.height > 0 && info.width <= MAX_LARGE_PREVIEW_SIDE && info.height <= MAX_LARGE_PREVIEW_SIDE
}

fn preview_texture(ctx: &egui::Context, source: &str, max_side: u32, salt: u64) -> Option<egui::TextureHandle> {
    let encoded = source.strip_prefix("data:image/png;base64,")?;
    if source.len() > MAX_LIST_PREVIEW {
        return None;
    }
    let key = {
        use std::hash::{Hash, Hasher};
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        (source, salt).hash(&mut hasher);
        hasher.finish()
    };
    let cache_id = ListPreviewCache::id().with(salt);
    let cached: Option<Option<egui::TextureHandle>> =
        ctx.data_mut(|data| data.get_temp_mut_or_default::<ListPreviewCache>(cache_id).textures.get(&key).cloned());
    if let Some(hit) = cached {
        return hit;
    }
    let decoded = decode_list_preview(ctx, encoded, max_side);
    ctx.data_mut(|data| {
        let cache = data.get_temp_mut_or_default::<ListPreviewCache>(cache_id);
        if cache.textures.len() >= 512 {
            cache.textures.clear();
        }
        cache.textures.insert(key, decoded.clone());
    });
    decoded
}

fn decode_list_preview(ctx: &egui::Context, encoded: &str, max_side: u32) -> Option<egui::TextureHandle> {
    let bytes = base64::engine::general_purpose::STANDARD.decode(encoded.as_bytes()).ok()?;
    if bytes.is_empty() || bytes.len() > MAX_LIST_PREVIEW {
        return None;
    }
    let mut decoder = png::Decoder::new(bytes.as_slice());
    decoder.set_limits(png::Limits { bytes: 2 << 20 });
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder.read_info().ok()?;
    let (width, height) = {
        let info = reader.info();
        (info.width, info.height)
    };
    if width == 0 || height == 0 || width > max_side || height > max_side {
        return None;
    }
    let mut buf = vec![0u8; reader.output_buffer_size()];
    let frame = reader.next_frame(&mut buf).ok()?;
    let data = &buf[..frame.buffer_size()];
    let pixels = (width as usize) * (height as usize);
    let rgba: Vec<u8> = match (frame.color_type, frame.bit_depth) {
        (png::ColorType::Rgba, png::BitDepth::Eight) if data.len() == pixels * 4 => data.to_vec(),
        (png::ColorType::Rgb, png::BitDepth::Eight) if data.len() == pixels * 3 => {
            data.as_chunks::<3>().0.iter().flat_map(|p| [p[0], p[1], p[2], 255]).collect()
        }
        (png::ColorType::GrayscaleAlpha, png::BitDepth::Eight) if data.len() == pixels * 2 => {
            data.as_chunks::<2>().0.iter().flat_map(|p| [p[0], p[0], p[0], p[1]]).collect()
        }
        (png::ColorType::Grayscale, png::BitDepth::Eight) if data.len() == pixels => data.iter().flat_map(|g| [*g, *g, *g, 255]).collect(),
        _ => return None,
    };
    let image = egui::ColorImage::from_rgba_unmultiplied([width as usize, height as usize], &rgba);
    Some(ctx.load_texture("plugin-list-preview", image, egui::TextureOptions::LINEAR))
}

/// A row's preview or icon before its title: a decoded PNG preview as an image 24 points square (cached by its
/// contents), or the row's icon and, when `preview` is a plain name, that name in small muted text. Shared by a panel's
/// list and a plugin's dialog list.
pub(crate) fn list_row_leading(ui: &mut Ui, row: &ListRow) {
    let preview_source = row.preview.as_deref();
    let preview_texture = preview_source.and_then(|source| list_preview_texture(ui.ctx(), source));
    let preview_name = preview_source.filter(|source| !source.starts_with("data:"));
    if let Some(texture) = preview_texture {
        let size = egui::vec2(LIST_PREVIEW_SIZE, LIST_PREVIEW_SIZE);
        ui.add(egui::Image::new((texture.id(), size)).corner_radius(2.0));
    } else {
        let icon = crate::plugins::icon_of_named(row.icon.as_deref());
        let (rect, _) = ui.allocate_exact_size(egui::vec2(16.0, 16.0), egui::Sense::hover());
        crate::icons::paint(ui.painter(), icon, rect, pal().muted);
        if let Some(name) = preview_name {
            let shown: String = name.chars().take(40).collect();
            ui.label(RichText::new(shown).small().color(pal().muted));
        }
    }
}

/// The rows of a panel's `list`: each opens into its form and its actions. The search field filters them here, in the
/// host: only the title and the subtitle are read, and the plugin isn't called.
#[allow(clippy::too_many_arguments)]
fn list_ui(
    ui: &mut Ui,
    id: &str,
    height: Option<f32>,
    empty: &str,
    state: &mut PluginPanelState,
    model: &bimcraft_core::model::Model,
    plugin: &str,
    report_dirs: &[std::path::PathBuf],
    actions: &mut Vec<Action>,
) {
    let rows: Vec<ListRow> = state.list.as_ref().map(|list| list.rows.clone()).unwrap_or_default();
    let query = state.search.trim().to_lowercase();
    let visible: Vec<ListRow> = rows
        .into_iter()
        .filter(|row| query.is_empty() || row.title.to_lowercase().contains(&query) || row.subtitle.to_lowercase().contains(&query))
        .collect();
    // A row the filter hides closes: its form is kept, not shown, until the search is cleared.
    let shown: BTreeSet<&str> = visible.iter().map(|row| row.id.as_str()).collect();
    state.open_rows.retain(|id| shown.contains(id.as_str()));
    let empty_text = if !query.is_empty() {
        t("No script matches").to_string()
    } else if empty.is_empty() {
        t("No items").to_string()
    } else {
        empty.to_string()
    };
    // The list keeps its height whether it holds rows, no matches or the plugin's empty text: a box that grew and
    // shrank with the answer would move the rest of the panel under the cursor while the search is typed.
    ScrollArea::vertical().id_salt(("plugin-list", id)).max_height(height.unwrap_or(320.0)).auto_shrink([false, false]).show(ui, |ui| {
        if visible.is_empty() {
            ui.label(RichText::new(empty_text).color(pal().muted));
            return;
        }
        for row in visible {
            let open = state.open_rows.contains(&row.id);
            // The row's own action — the first the plugin names, Run — sits on its line, so it is never hidden under
            // the arrow; the actions after it (Check) open with the row, under the fields they take.
            let (primary, more): (Option<&ListAction>, &[ListAction]) = match row.actions.split_first() {
                Some((first, rest)) => (Some(first), rest),
                None => (None, &[]),
            };
            let mut pressed = None;
            let header = ui
                .horizontal(|ui| {
                    list_row_leading(ui, &row);
                    // ASCII arrows: ▸ would be the only new code point the panel adds to the font atlas, and
                    // growing the atlas for it is what tipped the window's text into a scrambled atlas here.
                    let arrow = if open { "v" } else { ">" };
                    let title = ui.selectable_label(open, RichText::new(format!("{arrow} {}", row.title)).strong());
                    if !row.subtitle.is_empty() {
                        ui.label(RichText::new(&row.subtitle).small().color(pal().muted));
                    }
                    if let Some(badge) = &row.badge {
                        ui.label(RichText::new(badge).small().color(pal().muted));
                    }
                    if let Some(action) = primary {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let clicked = ui
                                .horizontal(|ui| {
                                    if action.icon.is_some() {
                                        let icon = crate::plugins::icon_of_named(action.icon.as_deref());
                                        let (rect, _) = ui.allocate_exact_size(egui::vec2(14.0, 14.0), egui::Sense::hover());
                                        crate::icons::paint(ui.painter(), icon, rect, pal().muted);
                                    }
                                    ui.add_enabled(!state.running, egui::Button::new(&action.label)).clicked()
                                })
                                .inner;
                            if clicked {
                                pressed = Some(action.function.clone());
                            }
                        });
                    }
                    title
                })
                .inner;
            if header.clicked() {
                if open {
                    state.open_rows.remove(&row.id);
                } else {
                    state.open_rows.insert(row.id.clone());
                }
            }
            if let Some(function) = pressed
                && let Some(form) = state.rows.get_mut(&row.id)
            {
                match form.resolve_values(model) {
                    Ok(params) => actions.push(Action {
                        function,
                        refresh: false,
                        row: Some(row.id.clone()),
                        params: Some(params),
                        open_report: None,
                    }),
                    Err(why) => {
                        // A field the action needs is wrong: open the row, so its form and the message are in sight.
                        form.error = Some(why);
                        state.open_rows.insert(row.id.clone());
                    }
                }
            }
            if state.open_rows.contains(&row.id)
                && let Some(form) = state.rows.get_mut(&row.id)
            {
                egui::Frame::new().inner_margin(egui::Margin { left: 24, right: 8, top: 4, bottom: 6 }).show(ui, |ui| {
                    form.draw(ui, model, &format!("plugin-panel:{plugin}:{id}:{}", row.id));
                    if let Some(error) = &form.error {
                        ui.add(Label::new(RichText::new(error).color(pal().error)).selectable(true));
                    }
                    let has_report = crate::plugins::saved_report_path(report_dirs, plugin, &row.id).is_some();
                    if !more.is_empty() || has_report {
                        ui.horizontal(|ui| {
                            for action in more {
                                let pressed = ui
                                    .horizontal(|ui| {
                                        if action.icon.is_some() {
                                            let icon = crate::plugins::icon_of_named(action.icon.as_deref());
                                            let (rect, _) = ui.allocate_exact_size(egui::vec2(14.0, 14.0), egui::Sense::hover());
                                            crate::icons::paint(ui.painter(), icon, rect, pal().muted);
                                        }
                                        ui.add_enabled(!state.running, egui::Button::new(&action.label)).clicked()
                                    })
                                    .inner;
                                if pressed {
                                    match form.resolve_values(model) {
                                        Ok(params) => actions.push(Action {
                                            function: action.function.clone(),
                                            refresh: false,
                                            row: Some(row.id.clone()),
                                            params: Some(params),
                                            open_report: None,
                                        }),
                                        Err(why) => form.error = Some(why),
                                    }
                                }
                            }
                            // The last Markdown report this script wrote, kept in the user's Documents folder.
                            let button = ui.add_enabled(!state.running && has_report, egui::Button::new(t("Last report")));
                            let button = if has_report {
                                button.on_hover_text(t("Open the last saved Markdown report for this script"))
                            } else {
                                button.on_hover_text(t("No report saved for this script yet"))
                            };
                            if button.clicked() {
                                actions.push(Action {
                                    function: String::new(),
                                    refresh: false,
                                    row: Some(row.id.clone()),
                                    params: None,
                                    open_report: Some((plugin.to_string(), row.id.clone())),
                                });
                            }
                        });
                    }
                });
            }
            ui.separator();
        }
    });
    let _ = plugin;
}

fn values_equal(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(a), Value::Number(b)) => a.as_f64() == b.as_f64(),
        _ => a == b,
    }
}

/// A widget's label, above its field and named by it for a screen reader (and a test); it says the unit where there is
/// one. The answer's id names the response's accessibility node.
fn caption(ui: &mut Ui, label: &str, unit: Unit, info: &PanelInfo) -> egui::Id {
    let text = match unit {
        Unit::Length => format!("{} ({})", label, info.units.name()),
        Unit::Area => format!("{} ({})", label, info.units.area(1.0).1),
        Unit::Volume => format!("{} ({})", label, if info.units.imperial() { "ft³" } else { "m³" }),
        Unit::Angle => format!("{} (°)", label),
        Unit::None => label.to_string(),
    };
    ui.label(RichText::new(text).small().color(pal().muted)).id
}

/// A table of an answer: its columns' headings, then its rows, in a horizontal scroll so a long row is never wrapped.
fn table_ui(ui: &mut Ui, id: &str, columns: &[Column], table: Option<&PanelTable>) {
    let empty = PanelTable::default();
    let table = table.unwrap_or(&empty);
    ScrollArea::horizontal().id_salt(("plugin-table", id)).max_width(ui.available_width()).auto_shrink([false, true]).show(ui, |ui| {
        Grid::new(("plugin-grid", id)).striped(true).min_col_width(12.0).show(ui, |ui| {
            for column in columns {
                let heading = RichText::new(&column.label).strong();
                if let Some(width) = column.width {
                    ui.set_min_width(width);
                }
                ui.label(heading);
            }
            ui.end_row();
            for row in &table.rows {
                for (i, column) in columns.iter().enumerate() {
                    let cell = row.get(i).cloned().unwrap_or(Value::Null);
                    let text = match cell {
                        Value::Null => String::new(),
                        Value::String(s) => s,
                        other => other.to_string(),
                    };
                    let width = ui.available_width();
                    let layout = match column.align {
                        Align::Left => Layout::left_to_right(egui::Align::Center),
                        Align::Center => Layout::centered_and_justified(egui::Direction::LeftToRight),
                        Align::Right => Layout::right_to_left(egui::Align::Center),
                    };
                    ui.with_layout(layout, |ui| {
                        if let Some(width) = column.width {
                            ui.set_min_width(width);
                        } else {
                            ui.set_min_width(width.min(160.0));
                        }
                        ui.add(Label::new(RichText::new(text)).wrap_mode(egui::TextWrapMode::Extend));
                    });
                }
                ui.end_row();
            }
        });
    });
}
