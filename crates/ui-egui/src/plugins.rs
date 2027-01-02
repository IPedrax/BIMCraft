//! The Plugins window (Manage > Plugins) and the tabs the plugins put on the ribbon.
//!
//! The folder is read on a thread of its own when the app starts, so the first frame isn't kept waiting for it
//! ([`BimApp::load_plugins_soon`]); the result is put into the session's command registry on the next frame. The window
//! lists what was loaded, what was switched off and what failed and why, the plugin log, and a Refresh that reads the
//! folder again without a restart. Plugin labels, tab names and log lines are the plugins' own data and are not translated;
//! everything the window says around them is. A function that answers with a `report` has its text shown in a dialog of
//! its own ([`BimApp::plugin_report_window`]).

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::TryRecvError;

use bimcraft_i18n::msg;
use bimcraft_plugin::{
    Broken, DialogAnswer, DialogLink, DialogTone, Entry, Level, ListAction, ListRow, Plugin, Plugins, RibbonTab, Settings, Status,
    UpdateRecord, UpdateSettings, update,
};
use egui::{Align, Context, Id as UiId, Label, Layout, OpenUrl, RichText, ScrollArea, Ui};
use serde_json::{Map, Value};

use crate::markdown::{self, Document};
use crate::plugin_form::PluginForm;
use crate::popup::Modal;
use crate::{
    BimApp, Tab,
    lang::{t, tf},
    style::pal,
};

/// What a click on a plugin's function says when it needs files and the user hasn't allowed them: the plugin's name
/// fills both `{}`.
const FILE_ACCESS_ASK: &str =
    "{} isn't allowed to open files. Allow it in Manage > Plugins: the \"Allow file access\" button in the {} row.";

/// The icon of a plugin's ribbon command or list row: the manifest's name in the host's set, `Code` when it named none.
/// A name this build doesn't know is `Code`: a row of an answer is data, and never breaks the panel.
pub(crate) fn icon_of_named(name: Option<&str>) -> crate::icons::Icon {
    name.and_then(crate::icons::Icon::from_plugin_name).unwrap_or(crate::icons::Icon::Code)
}

/// The icon of a ribbon command.
fn icon_of(command: &bimcraft_plugin::RibbonCommand) -> crate::icons::Icon {
    icon_of_named(command.icon.as_deref())
}

/// A dialog tone's accent colour, host-written label and ASCII symbol: the label and symbol carry the meaning along
/// with the colour, so the tone is readable and accessible without it.
fn tone_style(tone: DialogTone) -> (egui::Color32, &'static str, &'static str) {
    match tone {
        DialogTone::Info => (pal().accent_ink, t("Info"), "i"),
        DialogTone::Warning => (pal().warning, t("Warning"), "!"),
        DialogTone::Error => (pal().error, t("Error"), "x"),
        DialogTone::Success => (pal().success, t("Success"), "+"),
    }
}

/// What the window asks for when a row or the footer is clicked; done after it has drawn, when it no longer borrows the app.
enum Asked {
    Refresh,
    Set(String, bool),
    /// Grant or take back a permission of a plugin, by its id and the permission's name.
    Permit(String, &'static str, bool),
    /// Open a plugin's Settings window.
    Settings(String),
    /// Read a plugin's channel now.
    Check(String),
    /// Show the confirmation before installing the version the check found.
    AskInstall(String),
    /// Swap the plugin's folder with its newest backup.
    Rollback(String),
    /// Ask before clearing a plugin's own data: its storage and its installation's id.
    ClearData(String),
    AskBeforeEvery(bool),
    AllowUnsigned(bool),
    AllowPrivate(bool),
    Backups(usize),
}

/// How a plugin wrote its report: plain text, as every plugin did before Markdown, or Markdown for the window to lay out.
pub(crate) use bimcraft_plugin::scripts::{ReportFormat, report_parts};

/// The user's Documents folder on Windows, macOS and Linux, where saved script reports are kept so they
/// are visible and writable without elevated permissions.
fn documents_dir() -> Option<std::path::PathBuf> {
    if cfg!(windows) {
        let home = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME"))?;
        return Some(std::path::PathBuf::from(home).join("Documents"));
    }
    if cfg!(target_os = "macos") {
        let home = std::env::var_os("HOME")?;
        return Some(std::path::PathBuf::from(home).join("Documents"));
    }
    if let Some(dir) = std::env::var_os("XDG_DOCUMENTS_DIR").filter(|v| !v.is_empty()) {
        let path = std::path::PathBuf::from(dir);
        if path.is_absolute() {
            return Some(path);
        }
    }
    let home = std::env::var_os("HOME")?;
    Some(std::path::PathBuf::from(home).join("Documents"))
}

/// The Markdown file of one script row's last report under `dir`. Only plain ASCII names are ever made into paths.
pub(crate) fn report_path(dir: &std::path::Path, plugin: &str, row: &str) -> Option<std::path::PathBuf> {
    let safe = |text: &str| {
        !text.is_empty()
            && text.len() <= 64
            && text.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-' || b == b'.')
            && !text.contains("..")
    };
    if !safe(plugin) || !safe(row) {
        return None;
    }
    Some(dir.join(plugin).join(format!("{row}.md")))
}

/// The most recently written Markdown file of one script row among the candidate folders.
pub(crate) fn saved_report_path(dirs: &[std::path::PathBuf], plugin: &str, row: &str) -> Option<std::path::PathBuf> {
    dirs.iter()
        .filter_map(|dir| report_path(dir, plugin, row))
        .filter(|path| path.is_file())
        .max_by_key(|path| std::fs::metadata(path).and_then(|meta| meta.modified()).ok())
}

/// What a plugin's function asked the window to show: the text it wrote, under the label of the button that ran it, kept
/// until it is closed. The title and the text are the plugin's own data, so they are not translated.
pub(crate) struct PluginReport {
    title: String,
    text: String,
    format: ReportFormat,
    /// Which report this is: its scroll position is its own, so a new one opens at the top.
    serial: u64,
    /// The blocks of a Markdown report, parsed once when the report opens. `None` for a text report, and for a
    /// Markdown one whose parse failed: the window then shows the source as text.
    parsed: Option<Document>,
    /// What the window says above the report: that it was cut, or why its Markdown couldn't be read.
    warnings: Vec<String>,
    /// Copy was pressed: its button says so.
    copied: bool,
    /// Why the last Save of this report failed, shown inside the dialog and cleared by the next try or a successful save.
    save_error: Option<String>,
}

impl PluginReport {
    /// Holds a report's source, cut to the limit, and parses it when the plugin said it is Markdown.
    fn new(title: String, text: &str, format: ReportFormat) -> PluginReport {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let serial = NEXT.fetch_add(1, Ordering::Relaxed);
        let (text, cut) = cut_report(text);
        let mut warnings = Vec::new();
        if cut {
            warnings.push(t("The report was cut: it is over the 256 KiB limit.").to_string());
        }
        let parsed = match format {
            ReportFormat::Text => None,
            ReportFormat::Markdown => match markdown::parse(text) {
                Ok(document) => Some(document),
                Err(why) => {
                    warnings.push(tf("The report's Markdown couldn't be read: {}", &[why.as_str()]));
                    None
                }
            },
        };
        PluginReport { title, text: text.to_string(), format, serial, parsed, warnings, copied: false, save_error: None }
    }

    /// The report's source, as the plugin wrote it (cut to the limit): what Copy puts on the clipboard.
    pub(crate) fn source(&self) -> &str {
        &self.text
    }
}

/// A plugin's modal list while it is open: its title and message, the local search, the rows and each row's form, and
/// the panel the call that opened it came from, so an action runs through the panel path and its progress/Cancel/refresh.
pub(crate) struct PluginDialog {
    pub(crate) plugin: String,
    pub(crate) origin_panel: Option<String>,
    pub(crate) title: String,
    pub(crate) message: String,
    pub(crate) tone: DialogTone,
    pub(crate) link: Option<DialogLink>,
    pub(crate) empty: String,
    pub(crate) search: bool,
    pub(crate) search_text: String,
    /// When `Some`, the header shows a local "Used only" checkbox; toggling it filters rows in this same dialog.
    pub(crate) used_only_filter: Option<bool>,
    pub(crate) used_only: bool,
    pub(crate) keep_open_actions: std::collections::BTreeSet<String>,
    pub(crate) rows: Vec<ListRow>,
    pub(crate) forms: BTreeMap<String, PluginForm>,
    pub(crate) open_rows: BTreeSet<String>,
    /// Which dialog this is: its scroll position is its own, so a new one opens at the top.
    serial: u64,
}

/// The action a dialog row's button asked for, when the row's fields resolved: its row id, function, button label and
/// the form's values.
struct DialogChoice {
    row: String,
    function: String,
    label: String,
    params: serde_json::Map<String, serde_json::Value>,
}

/// Cuts a report to [`markdown::MAX_REPORT_TEXT`] at a character boundary. It answers the text and whether it was cut.
fn cut_report(text: &str) -> (&str, bool) {
    if text.len() <= markdown::MAX_REPORT_TEXT {
        return (text, false);
    }
    let mut end = markdown::MAX_REPORT_TEXT;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    (&text[..end], true)
}

/// A Settings button: it runs a function of the plugin and keeps no value, so it is the window's and never the form's.
#[derive(Clone, Debug)]
struct SettingsButton {
    label: String,
    function: String,
    icon: Option<String>,
}

/// A plugin's Settings window, while it is open: the fields its manifest declares, the values `state.json` keeps, and
/// the folder the system's dialog chose. Nothing here goes into the project.
#[derive(Clone)]
pub(crate) struct PluginSettingsDialog {
    plugin: String,
    title: String,
    description: String,
    /// The plugin's site, from `describe`'s `link`: drawn in the header above the buttons, https or http only.
    link: Option<String>,
    form: PluginForm,
    /// The `type: button` fields: drawn above the form, run after the form's values are saved.
    buttons: Vec<SettingsButton>,
    /// What `state.json` held when the window opened: a field hidden by `visible_when` keeps its value through a Save.
    saved: BTreeMap<String, serde_json::Value>,
    /// The fields a folder dialog fills: a `path` with `folder: true`.
    folders: Vec<String>,
    /// Whether the manifest declares a script folder: the warning says what running its scripts means.
    scripts: bool,
    error: Option<String>,
}

impl PluginSettingsDialog {
    /// The window of a loaded plugin's settings, its fields at the saved values: none when it declares no settings.
    pub(crate) fn open(plugins: &Plugins, id: &str, model: &bimcraft_core::model::Model) -> Option<PluginSettingsDialog> {
        let settings: Settings = plugins.settings_of(id)?;
        // A `type: button` field runs a function and holds no value: it goes to the window, not to the form, which would
        // draw it as an unsupported one.
        let ordinary: Vec<serde_json::Value> = settings
            .fields
            .iter()
            .filter(|field| field.get("type").and_then(serde_json::Value::as_str) != Some("button"))
            .cloned()
            .collect();
        let buttons: Vec<SettingsButton> = settings.fields.iter().filter_map(settings_button).collect();
        let mut form = PluginForm::from_settings(&ordinary, model);
        let saved_value = plugins.plugin_settings(id);
        if let Some(values) = saved_value.as_object() {
            form.apply_values(values, model);
        }
        let saved: BTreeMap<String, serde_json::Value> = saved_value
            .as_object()
            .map(|values| values.iter().map(|(name, value)| (name.clone(), value.clone())).collect())
            .unwrap_or_default();
        let folders = settings
            .fields
            .iter()
            .filter_map(|field| {
                let field = field.as_object()?;
                let kind = field.get("x-bimcraft")?.get("kind")?.as_str()?;
                let folder = field.get("x-bimcraft")?.get("folder").and_then(serde_json::Value::as_bool).unwrap_or(false);
                (kind == "path" && folder).then(|| field.get("id")?.as_str().map(str::to_string)).flatten()
            })
            .collect();
        let scripts = settings.scripts.is_some();
        // The plugin's site from `describe`: the header shows it as a link above the buttons, so the licence
        // button's page is one click away.
        let link = plugins
            .plugins
            .iter()
            .find(|p| p.manifest.id == id)
            .and_then(|p| p.manifest.link.as_deref())
            .map(str::trim)
            .filter(|link| !link.is_empty())
            .map(str::to_string);
        // A `visible_when` that names a field the window doesn't have leaves that field visible, the safe choice; say so
        // in the plugin's log, so a manifest's typo can be found.
        let ids: Vec<&str> = settings.fields.iter().filter_map(|field| field.get("id").and_then(serde_json::Value::as_str)).collect();
        for field in &settings.fields {
            let Some(when) = field.get("visible_when").and_then(serde_json::Value::as_object) else { continue };
            let Some(name) = when.get("field").and_then(serde_json::Value::as_str) else { continue };
            if ids.contains(&name) {
                continue;
            }
            let field_id = field.get("id").and_then(serde_json::Value::as_str).unwrap_or("?");
            plugins.note(
                id,
                Level::Info,
                format!("the settings field `{field_id}` is always shown: `visible_when` names unknown field `{name}`"),
            );
        }
        Some(PluginSettingsDialog {
            plugin: id.to_string(),
            title: settings.title,
            description: settings.description,
            link,
            form,
            buttons,
            saved,
            folders,
            scripts,
            error: None,
        })
    }

    /// What the fields resolve to, with every chosen folder checked: it exists, it is a folder, and it can be read. An
    /// empty folder is allowed: the plugin then reads nothing. A field hidden by `visible_when` is neither sent by the
    /// form nor checked, but its saved value is kept, so switching back to it restores what the user had.
    fn resolve(&self, model: &bimcraft_core::model::Model) -> Result<BTreeMap<String, serde_json::Value>, String> {
        let mut values = self.saved.clone();
        for (name, value) in self.form.resolve_values(model)? {
            values.insert(name, value);
        }
        values.retain(|name, _| self.form.has_field(name));
        for id in &self.folders {
            // A hidden folder is not checked: an unavailable path must not block saving the mode that hides it.
            if !self.form.visible(id) {
                continue;
            }
            let Some(serde_json::Value::String(path)) = values.get(id) else { continue };
            let path = path.trim();
            if path.is_empty() {
                continue;
            }
            let folder = std::path::Path::new(path);
            let meta = std::fs::metadata(folder).map_err(|e| tf("{}: The folder can't be read: {}", &[id, &e.to_string()]))?;
            if !meta.is_dir() {
                return Err(tf("{}: It isn't a folder", &[id]));
            }
            std::fs::read_dir(folder).map_err(|e| tf("{}: The folder can't be read: {}", &[id, &e.to_string()]))?;
        }
        Ok(values)
    }

    /// Takes a choice by its label, as the window's list does: a test of a hidden field that keeps its value.
    #[cfg(test)]
    pub(crate) fn select_for_test(&mut self, name: &str, label: &str) {
        self.form.select(name, label);
    }

    /// What the fields resolve to, as Save sends them: a test of the hidden field's kept value.
    #[cfg(test)]
    pub(crate) fn resolve_for_test(&self, model: &bimcraft_core::model::Model) -> Result<BTreeMap<String, serde_json::Value>, String> {
        self.resolve(model)
    }
}

/// A `type: button` settings field, when `field` is one: the label the window draws and the function it runs.
fn settings_button(field: &serde_json::Value) -> Option<SettingsButton> {
    let object = field.as_object()?;
    if object.get("type").and_then(serde_json::Value::as_str) != Some("button") {
        return None;
    }
    Some(SettingsButton {
        label: object.get("label")?.as_str()?.to_string(),
        function: object.get("function")?.as_str()?.to_string(),
        icon: object.get("icon").and_then(serde_json::Value::as_str).map(str::to_string),
    })
}

impl BimApp {
    /// Reads the plugin folder at `folder` on a thread of its own. The window comes up at once; the plugins are put in the
    /// session's registry in a frame or two. None: no folder, no plugins.
    pub fn load_plugins_soon(&mut self, folder: Option<PathBuf>) {
        if folder.is_none() {
            return;
        }
        let (tx, rx) = std::sync::mpsc::channel();
        let spawned = std::thread::Builder::new().name("plugins".into()).spawn(move || {
            // The window is up before this thread ends; the once-a-start channel check runs here, in the same
            // instance the window will get, so a grant the user makes can't race a second copy of the state.
            let mut plugins = Plugins::load_online(folder.as_deref());
            if plugins.has_update_grants() {
                let installed = plugins.updates_on_start();
                if !installed.is_empty() {
                    // The old commands were never registered: this is still the start, so the folder is read once
                    // more and the new version runs in this launch, not after a restart the user didn't ask for.
                    plugins = Plugins::load_online(folder.as_deref());
                }
            }
            let _ = tx.send(plugins);
        });
        if spawned.is_ok() {
            self.plugins_job = Some(rx);
        }
    }

    /// Puts plugins in place at once, without a thread: what a test or an embedder hands the window.
    pub fn use_plugins(&mut self, plugins: Plugins) {
        self.plugins_job = None;
        self.install_plugins(plugins);
    }

    /// Takes the folder's read when the thread is done, keeping frames coming while it runs.
    pub(crate) fn poll_plugins(&mut self, ctx: &Context) {
        // A plugin that installed a new version (from this window or its own update call) is read again here, so the new
        // module runs now instead of at the next start. A running call keeps its own runtime; the folder is read once it
        // has finished.
        let pending = self.plugins.restarts();
        if self.plugin_job.is_none() && !pending.is_empty() {
            self.plugins.refresh();
            self.place_plugins();
            self.status = crate::Status {
                text: tf("{} plugin update(s) installed.", &[&pending.len().to_string()]),
                error: false,
                folders: Vec::new(),
            };
        }
        if self.plugins_job.is_some() {
            ctx.request_repaint();
        }
        let mut disconnected = false;
        let received = match &self.plugins_job {
            Some(rx) => match rx.try_recv() {
                Ok(plugins) => Some(plugins),
                Err(TryRecvError::Disconnected) => {
                    disconnected = true;
                    None
                }
                Err(TryRecvError::Empty) => None,
            },
            None => None,
        };
        if let Some(plugins) = received {
            self.install_plugins(plugins);
        }
        if disconnected {
            self.plugins_job = None;
        }
    }

    fn install_plugins(&mut self, mut plugins: Plugins) {
        // A version installed before the window took the folder is loaded now, so this launch runs it.
        if !plugins.restarts().is_empty() {
            plugins.refresh();
        }
        self.plugins = plugins;
        self.place_plugins();
    }

    /// Puts the plugins' commands, ribbon tabs and palettes in place after the folder was read or a plugin was switched.
    /// A palette keeps its place by its name, though the registry's indices move; one whose plugin left is kept in the
    /// layout as a name, so switching the plugin on again finds it where it was.
    fn place_plugins(&mut self) {
        self.plugins.register(&mut self.session);
        self.plugin_tabs = self.plugins.tabs();
        let unloaded = self.plugin_dialog.as_ref().map(|dialog| dialog.plugin.clone()).filter(|id| !self.plugin_loaded(id));
        if let Some(id) = unloaded {
            self.plugins.note(&id, Level::Warning, format!("the plugin `{id}` was unloaded while its dialog was open"));
            self.plugin_dialog = None;
        }
        let before: Vec<(String, bool)> = crate::dock::plugin_palettes()
            .iter()
            .enumerate()
            .map(|(i, panel)| (panel.name.to_string(), self.docking.shown(crate::dock::Palette::Plugin(i))))
            .collect();
        for i in 0..crate::dock::plugin_palettes().len() {
            self.docking.take(crate::dock::Palette::Plugin(i));
        }
        self.docking.forget_plugin_palettes();
        let panels = self.plugins.panels();
        let names: Vec<String> = panels.iter().map(|panel| panel.name()).collect();
        crate::dock::set_plugin_palettes(&panels);
        // A form of a function that the folder no longer has is no use: its command would fail.
        let commands: Vec<String> =
            self.plugins.plugins.iter().filter(|plugin| plugin.status.is_loaded()).flat_map(|plugin| plugin.command_ids()).collect();
        self.plugin_forms.retain(|id, _| commands.contains(id));
        if self.plugin_form_open.as_ref().is_some_and(|id| !commands.contains(id)) {
            self.plugin_form_open = None;
        }
        let known = crate::dock::Palette::known();
        self.plugin_panel_states.retain(|name, _| names.contains(name));
        for (name, was_shown) in before {
            match crate::dock::Palette::named(&name, &known) {
                Some(p) => {
                    if was_shown {
                        self.docking.show(p, true);
                    }
                }
                None => {
                    if !self.docking.unknown.iter().any(|q| q == &name) {
                        self.docking.unknown.push(name.clone());
                    }
                    // It was open when the plugin left: when the plugin comes back, `adopt` shows it again.
                    if was_shown && !self.docking.unknown_open.iter().any(|q| q == &name) {
                        self.docking.unknown_open.push(name);
                    }
                }
            }
        }
        self.docking.adopt(&known);
        self.leave_a_gone_plugin_tab();
    }

    /// Reads the folder again, keeps the plugins' state and the log, and puts their commands and tabs in place.
    fn refresh_plugins(&mut self) {
        self.plugins.refresh();
        self.place_plugins();
        self.status = crate::Status { text: t("The plugin folder was read again.").to_string(), error: false, folders: Vec::new() };
    }

    fn switch_plugin(&mut self, id: &str, enabled: bool) {
        match self.plugins.set_enabled(id, enabled) {
            Ok(()) => self.place_plugins(),
            Err(e) => self.status = crate::Status { text: e, error: true, folders: Vec::new() },
        }
    }

    /// Grants or takes back a permission the user chose in the window, and puts the plugins' commands in place again:
    /// the grant is what lets a call reach the disk.
    fn permit_plugin(&mut self, id: &str, permission: &'static str, granted: bool) {
        match self.plugins.set_permission(id, permission, granted) {
            Ok(()) => {
                self.place_plugins();
                self.status = crate::Status {
                    text: match (permission, granted) {
                        ("update", true) => t("The plugin may now update itself.").to_string(),
                        ("update", false) => t("The plugin may no longer update itself.").to_string(),
                        ("net", true) => t("The plugin may now reach its hosts.").to_string(),
                        ("net", false) => t("The plugin may no longer reach its hosts.").to_string(),
                        (_, true) => t("The plugin may now use files.").to_string(),
                        (_, false) => t("The plugin may no longer use files.").to_string(),
                    },
                    error: false,
                    folders: Vec::new(),
                };
            }
            Err(e) => self.status = crate::Status { text: e, error: true, folders: Vec::new() },
        }
    }

    /// Reads a plugin's channel now. The check runs on this frame, as the window's other buttons do; its answer is a
    /// line in the status bar and the log, and the row offers Install when there is something newer.
    fn check_plugin_update(&mut self, id: &str) {
        match self.plugins.check_update(id, true) {
            Ok(check) if check.available == check.current => {
                self.status = crate::Status { text: format!("{} is current ({}).", check.current, id), error: false, folders: Vec::new() };
            }
            Ok(check) => {
                self.status = crate::Status {
                    text: format!("{} {} is available for {}.", id, check.available, check.host),
                    error: false,
                    folders: Vec::new(),
                };
            }
            Err(e) => self.status = crate::Status { text: e, error: true, folders: Vec::new() },
        }
    }

    /// The confirmation the row opens before installing: what the archive is and every reason it needs a yes. It needs the
    /// user's own check first; the startup check alone doesn't offer the install.
    fn ask_install(&mut self, id: &str) {
        if !self.plugins.manual_check_ready(id) {
            self.status = crate::Status { text: t("Check for an update first.").to_string(), error: true, folders: Vec::new() };
            return;
        }
        match self.plugins.review_update(id) {
            Ok(shown) => self.plugin_update_prompt = Some(shown),
            Err(e) => self.status = crate::Status { text: e, error: true, folders: Vec::new() },
        }
    }

    fn install_plugin_update(&mut self, shown: &update::ConsentPrompt) {
        match self.plugins.apply_reviewed(shown) {
            Ok(installed) => {
                self.plugins.refresh();
                self.place_plugins();
                self.status = crate::Status { text: format!("{} installed.", installed.installed), error: false, folders: Vec::new() };
            }
            Err(e) => self.status = crate::Status { text: e, error: true, folders: Vec::new() },
        }
    }

    fn rollback_plugin(&mut self, id: &str) {
        match self.plugins.rollback_update(id, None) {
            Ok(installed) => {
                self.plugins.refresh();
                self.place_plugins();
                self.status = crate::Status { text: format!("{} restored.", installed.installed), error: false, folders: Vec::new() };
            }
            Err(e) => self.status = crate::Status { text: e, error: true, folders: Vec::new() },
        }
    }

    fn set_update_settings(&mut self, change: impl FnOnce(&mut UpdateSettings)) {
        let mut settings = self.plugins.update_settings();
        change(&mut settings);
        if let Err(e) = self.plugins.set_update_settings(settings) {
            self.status = crate::Status { text: e, error: true, folders: Vec::new() };
        }
    }

    /// The install confirmation, while it is open: both versions, the channel, its key, why it asks and the publisher's
    /// note. Install is the yes to all of it; Cancel and Escape close it with nothing changed.
    pub(crate) fn plugin_update_window(&mut self, ctx: &Context) {
        let Some(prompt) = self.plugin_update_prompt.clone() else { return };
        let (mut install, mut close) = (false, false);
        let r = Modal::new(UiId::unique("plugin-update"), t("Install the update?")).width(640.0).show(ctx, |ui| {
            crate::popup::body(ui, |ui| {
                ui.add_space(6.0);
                ui.label(RichText::new(format!("{} · {}", prompt.name, prompt.plugin)).strong());
                ui.label(tf("Version {} → {}", &[prompt.current.as_str(), prompt.next.as_str()]));
                ui.label(tf("Channel: {} · key {}", &[prompt.host.as_str(), prompt.key.as_str()])).on_hover_text(&prompt.key);
                ui.label(tf("Size: {} KB · released {}", &[&(prompt.size / 1024).to_string(), prompt.released.as_str()]));
                if !prompt.reasons.is_empty() {
                    ui.add_space(6.0);
                    ui.label(RichText::new(t("Installing agrees to this:")).strong());
                    for reason in &prompt.reasons {
                        ui.label(format!("• {reason}"));
                    }
                }
                if !prompt.notes.is_empty() {
                    ui.add_space(6.0);
                    ui.label(RichText::new(t("What's new")).strong());
                    ui.label(&prompt.notes);
                }
                ui.add_space(6.0);
                ui.label(RichText::new(t("The new version starts at once. The old folder is kept as a backup.")).color(pal().muted));
            });
            crate::popup::footer(ui, |ui| {
                ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                    install = ui.button(t("Install")).clicked();
                    close = ui.button(t("Cancel")).clicked();
                });
            });
        });
        if install {
            self.plugin_update_prompt = None;
            self.install_plugin_update(&prompt);
            return;
        }
        if close || r.should_close() {
            self.plugin_update_prompt = None;
        }
    }

    /// The confirmation before a plugin's own data is cleared: its storage and its installation's id, never the plugin.
    pub(crate) fn plugin_data_window(&mut self, ctx: &Context) {
        let Some(id) = self.plugin_data_prompt.clone() else { return };
        let (mut clear, mut close) = (false, false);
        let r = Modal::new(UiId::unique("plugin-data"), t("Clear the plugin's data?")).width(540.0).show(ctx, |ui| {
            crate::popup::body(ui, |ui| {
                ui.add_space(6.0);
                ui.label(RichText::new(&id).strong());
                ui.label(t("The plugin's own data is deleted: its storage and this installation's id. The plugin stays installed; \
                     its next run starts with empty data and a new id."));
            });
            crate::popup::footer(ui, |ui| {
                ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                    clear = ui.button(t("Clear")).clicked();
                    close = ui.button(t("Cancel")).clicked();
                });
            });
        });
        if clear {
            self.plugin_data_prompt = None;
            self.status = match self.plugins.clear_plugin_data(&id) {
                Ok(()) => crate::Status { text: t("The plugin's data was cleared.").to_string(), error: false, folders: Vec::new() },
                Err(e) => crate::Status { text: e, error: true, folders: Vec::new() },
            };
            return;
        }
        if close || r.should_close() {
            self.plugin_data_prompt = None;
        }
    }

    /// A plugin tab that is open while the folder is read again gives way to BIMCraft's own: its index may name another tab
    /// now, or none.
    fn leave_a_gone_plugin_tab(&mut self) {
        if matches!(self.tab, Tab::Plugin(_)) {
            self.tab = Tab::Architecture;
        }
    }

    /// What a plugin tab is called: its manifest's name, or the common Plugins section for one that declared none.
    pub(crate) fn plugin_tab_name(&self, tab: &RibbonTab) -> String {
        tab.name.clone().unwrap_or_else(|| t("Plugins").to_string())
    }

    /// A plugin tab's panels: each of its functions a button, which runs it with no parameters. A function that answers
    /// with a `report` has that text opened on screen under the button's label. The labels are the plugin's data, so
    /// they aren't translated.
    pub(crate) fn plugin_tab(&mut self, ui: &mut Ui, index: usize) {
        let Some(tab) = self.plugin_tabs.get(index).cloned() else { return };
        for panel in &tab.panels {
            let commands = panel.commands.clone();
            crate::ribbon::panel(ui, &panel.name, |ui| {
                for command in &commands {
                    let tip = msg!("Runs the plugin's command");
                    if crate::plugin_button(ui, icon_of(command), &command.label, tip).clicked() {
                        self.run_plugin_function(&command.id, command.label.clone(), ui.ctx());
                    }
                }
            });
        }
        // A plugin that declares a Settings window gets one button for it, with the gear: the manifest adds none.
        let settings: Vec<String> = tab.plugins.iter().filter(|id| self.plugins.has_settings(id)).cloned().collect();
        if !settings.is_empty() {
            crate::ribbon::panel(ui, "Settings", |ui| {
                for id in &settings {
                    let tip = msg!("The plugin's settings: the scripts folder, its mode and the rest of its fields");
                    if crate::big_button(ui, crate::icons::Icon::Settings, "Settings", false, tip).clicked() {
                        self.plugin_settings_open = PluginSettingsDialog::open(&self.plugins, id, &self.session.model);
                    }
                }
            });
        }
    }

    /// Keeps what a plugin's function asked the window to show, for
    /// [`plugin_report_window`](Self::plugin_report_window) to draw on the next frame. A Markdown report is parsed here,
    /// once, and not on every frame.
    pub(crate) fn open_plugin_report(&mut self, title: String, text: &str, format: ReportFormat) {
        self.plugin_report = Some(PluginReport::new(title, text, format));
    }

    /// Candidate folders for saved script reports, in order: `BIMCRAFT_REPORTS_DIR` when set, the user's Documents
    /// folder on every OS, and the settings folder as a writable fallback. Reports are the user's own Markdown files,
    /// so they belong in Documents rather than a hidden config folder.
    pub(crate) fn report_dirs(&self) -> Vec<std::path::PathBuf> {
        let mut dirs = Vec::new();
        if let Some(dir) = std::env::var_os("BIMCRAFT_REPORTS_DIR").filter(|v| !v.is_empty()) {
            dirs.push(std::path::PathBuf::from(dir));
        }
        if let Some(documents) = documents_dir() {
            dirs.push(documents.join("BIMCraft").join("Reports"));
        }
        if let Some(config) = self
            .settings_path
            .as_deref()
            .and_then(|path| path.parent())
            .map(std::path::Path::to_path_buf)
            .or_else(|| bimcraft_core::favorites::default_path().and_then(|path| path.parent().map(std::path::Path::to_path_buf)))
        {
            dirs.push(config.join("reports"));
        }
        dirs
    }

    /// Keeps a script's last report on disk as Markdown so the panel's Last report button can reopen it later.
    /// Tries each candidate folder until one is writable; a failure here never fails the script that produced the report.
    pub(crate) fn save_last_plugin_report(&self, plugin: &str, row: &str, text: &str) {
        const MAX_REPORT: usize = 2 << 20;
        if text.len() > MAX_REPORT {
            return;
        }
        let mut last_error = None;
        for dir in self.report_dirs() {
            let Some(path) = report_path(&dir, plugin, row) else { continue };
            match (|| -> std::io::Result<()> {
                if let Some(parent) = path.parent() {
                    std::fs::create_dir_all(parent)?;
                }
                let staged = path.with_extension("md.new");
                std::fs::write(&staged, text.as_bytes())?;
                std::fs::rename(&staged, &path)
            })() {
                Ok(()) => return,
                Err(why) => last_error = Some(why),
            }
        }
        if let Some(why) = last_error {
            self.plugins.note(plugin, Level::Warning, format!("couldn't save the last report: {why}"));
        }
    }

    /// Opens the saved Markdown report of one script row in the ordinary report window.
    pub(crate) fn open_saved_plugin_report(&mut self, plugin: &str, row: &str) {
        let Some(path) = saved_report_path(&self.report_dirs(), plugin, row) else {
            return;
        };
        match std::fs::read_to_string(&path) {
            Ok(text) => self.open_plugin_report(format!("{row} — Last report"), &text, ReportFormat::Markdown),
            Err(why) => {
                self.status =
                    crate::Status { text: tf("Couldn't read the last report: {}", &[&why.to_string()]), error: true, folders: Vec::new() }
            }
        }
    }

    /// Reads a function's `dialog` answer: checked by [`DialogAnswer::from_json`], icons and actions of this plugin
    /// checked as a panel's list is, each row's form built, and the modal window opened in place of any previous one.
    /// A broken answer is one line in the plugin log and opens nothing; the rest of the answer is unaffected.
    pub(crate) fn apply_plugin_dialog(&mut self, plugin: &str, value: &serde_json::Value, origin_panel: Option<&str>) {
        let Some(loaded) = self.plugins.plugins.iter().find(|p| p.manifest.id == plugin && p.status.is_loaded()) else {
            self.plugins.note(plugin, Level::Warning, format!("the dialog couldn't be shown: plugin `{plugin}` isn't loaded"));
            return;
        };
        let functions: Vec<String> = loaded.manifest.functions.iter().map(|f| f.id.clone()).collect();
        let mut answer = match DialogAnswer::from_json(value) {
            Ok(answer) => answer,
            Err(why) => {
                self.plugins.note(plugin, Level::Warning, format!("the plugin's dialog couldn't be shown: {why}"));
                return;
            }
        };
        // The answer checked the URL already; the window checks it again before drawing or following it.
        if let Some(link) = answer.link.take() {
            if markdown::active_link(&link.url) {
                answer.link = Some(link);
            } else {
                self.plugins.note(plugin, Level::Warning, "the dialog's link wasn't shown: its URL isn't an http(s) address");
            }
        }
        for row in &mut answer.rows {
            if let Some(icon) = &row.icon
                && !bimcraft_plugin::ICONS.contains(&icon.as_str())
            {
                self.plugins.note(plugin, Level::Warning, format!("the row `{}` names the icon `{icon}`, which the host hasn't", row.id));
                row.icon = None;
            }
            for action in &mut row.actions {
                if !functions.contains(&action.function) {
                    self.plugins.note(
                        plugin,
                        Level::Warning,
                        format!("the row `{}` calls `{}`, which this plugin hasn't", row.id, action.function),
                    );
                }
                if let Some(icon) = &action.icon
                    && !bimcraft_plugin::ICONS.contains(&icon.as_str())
                {
                    self.plugins.note(
                        plugin,
                        Level::Warning,
                        format!("the row `{}` names the icon `{icon}` on an action, which the host hasn't", row.id),
                    );
                    action.icon = None;
                }
            }
            row.actions.retain(|action| functions.contains(&action.function));
            if let Some(source) = &row.preview_large
                && !crate::plugin_panels::valid_large_preview(source)
            {
                self.plugins.note(
                    plugin,
                    Level::Warning,
                    format!("the row `{}` names a `preview_large` the host can't draw; the row stays without it", row.id),
                );
                row.preview_large = None;
            }
        }
        let mut forms: BTreeMap<String, PluginForm> =
            answer.rows.iter().map(|row| (row.id.clone(), PluginForm::from_field_list(&row.fields, &self.session.model))).collect();
        let mut open_rows = BTreeSet::new();
        let mut search_text = String::new();
        let mut used_only = answer.used_only_filter.unwrap_or(false);
        let previous = self.plugin_dialog.take();
        if let Some(prev) = previous
            && prev.plugin == plugin
        {
            if answer.search {
                search_text = prev.search_text;
            }
            if prev.used_only_filter.is_some() && answer.used_only_filter.is_some() {
                used_only = prev.used_only;
            }
            if let Some(focus) = answer.focus_row.as_deref()
                && let Some(prev_form) = prev.forms.get(focus)
                && let Some(form) = forms.get_mut(focus)
            {
                // Carry unsaved edits only for fields whose new schema didn't set a different default explicitly.
                let prev_row = prev.rows.iter().find(|row| row.id == focus);
                let new_row = answer.rows.iter().find(|row| row.id == focus);
                let default_of = |row: Option<&ListRow>, id: &str| {
                    row.and_then(|row| row.fields.iter().find(|field| field.get("id").and_then(Value::as_str) == Some(id)))
                        .and_then(|field| field.get("default"))
                        .cloned()
                };
                let carried: Map<String, Value> =
                    prev_form.carried_values().into_iter().filter(|(id, _)| default_of(prev_row, id) == default_of(new_row, id)).collect();
                form.apply_values(&carried, &self.session.model);
            }
        }
        if let Some(focus) = answer.focus_row.as_deref() {
            open_rows.insert(focus.to_string());
        }
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let serial = NEXT.fetch_add(1, Ordering::Relaxed);
        self.plugin_dialog = Some(PluginDialog {
            plugin: plugin.to_string(),
            origin_panel: origin_panel.map(str::to_string),
            title: answer.title,
            message: answer.message,
            tone: answer.tone,
            link: answer.link,
            empty: answer.empty,
            search: answer.search,
            search_text,
            used_only_filter: answer.used_only_filter,
            used_only,
            keep_open_actions: answer.keep_open_actions,
            rows: answer.rows,
            forms,
            open_rows,
            serial,
        });
    }

    /// Runs a plugin's function as its ribbon button and Find do: one click, no parameters typed. A function whose
    /// manifest makes `path` required asks the user for the file in the system's dialog first — that is what the plugin
    /// gets the `files` permission for — and runs with the chosen path; with nothing chosen, nothing runs.
    ///
    /// A function that needs a file needs the permission too, so the check comes before the dialog: a plugin without it
    /// says what to do in the status bar and the system's dialog never opens.
    pub(crate) fn run_plugin_function(&mut self, id: &str, label: String, ctx: &Context) {
        if let Some(field) = self.missing_path(id) {
            if let Some(name) = self.plugin_without_files(id) {
                let text = self.file_access_ask(&name);
                self.status = crate::Status { text, error: true, folders: Vec::new() };
                return;
            }
            let dialog = rfd::AsyncFileDialog::new().set_title(label.clone());
            self.plugin_pick = Some((id.to_string(), serde_json::Map::new()));
            self.ask_file(ctx, dialog, false, move |app, path| {
                let Some((command, mut params)) = app.plugin_pick.take() else { return };
                params.insert(field, serde_json::Value::String(path.to_string_lossy().into_owned()));
                app.finish_plugin_function(&command, label, params);
            });
            return;
        }
        // A function whose parameters the host can draw a form from opens it: the click runs it with the values in the
        // form. A function whose parameters are empty runs in one click, as every function did before the form existed.
        if let Some(function) = self.plugin_function(id)
            && crate::plugin_form::PluginForm::has_fields(&function)
        {
            if !self.plugin_forms.contains_key(id) {
                let form = crate::plugin_form::PluginForm::from_schema(&function, &self.session.model);
                self.plugin_forms.insert(id.to_string(), form);
            }
            if let Some(form) = self.plugin_forms.get_mut(id) {
                form.prefill(&function, &self.selection, self.framing_member.as_ref());
            }
            self.plugin_form_open = Some(id.to_string());
            return;
        }
        self.finish_plugin_function(id, label, serde_json::Map::new());
    }

    /// A loaded plugin's function, by its command id.
    pub(crate) fn plugin_function(&self, id: &str) -> Option<bimcraft_plugin::Function> {
        let (plugin, function) = id.strip_prefix("plugin:")?.split_once(':')?;
        let p = self.plugins.plugins.iter().find(|p| p.manifest.id == plugin && p.status.is_loaded())?;
        p.manifest.functions.iter().find(|f| f.id == function).cloned()
    }

    /// Whether plugin `plugin` is in the folder and loaded now: a dialog of a plugin that left or was switched off closes.
    fn plugin_loaded(&self, plugin: &str) -> bool {
        self.plugins.plugins.iter().any(|p| p.manifest.id == plugin && p.status.is_loaded())
    }

    /// The plugin's name, when its function needs a file and the manifest asks for the `files` permission but the user
    /// hasn't allowed it: the call would be refused, and the file dialog must not open first.
    fn plugin_without_files(&self, id: &str) -> Option<String> {
        let (plugin, _) = id.strip_prefix("plugin:")?.split_once(':')?;
        let p = self.plugins.plugins.iter().find(|p| p.manifest.id == plugin)?;
        let asks = p.manifest.asks_for_files();
        let granted = self.plugins.permission_granted(plugin, "files");
        (asks && !granted).then(|| p.manifest.name.clone())
    }

    /// What a click on a function that needs files says when the manifest asks for the permission and the user hasn't
    /// allowed it: the file dialog opens only after the permission is given.
    fn file_access_ask(&self, plugin: &str) -> String {
        tf(FILE_ACCESS_ASK, &[plugin, plugin])
    }

    /// Whether the function's manifest needs a file it wasn't given: a required `path` (or `file`) that a click on its
    /// button has no way to fill. It answers with that parameter's name.
    fn missing_path(&self, id: &str) -> Option<String> {
        let (plugin, function) = id.strip_prefix("plugin:")?.split_once(':')?;
        let p = self.plugins.plugins.iter().find(|p| p.manifest.id == plugin && p.status.is_loaded())?;
        let f = p.manifest.functions.iter().find(|f| f.id == function)?;
        let required = f.params.get("required")?.as_array()?;
        ["path", "file"].into_iter().find(|key| required.iter().any(|r| r.as_str() == Some(key))).map(str::to_string)
    }

    /// Runs the function with `params` and opens its `report`, as the button says what it found. A report the window
    /// can't read — an unknown format, no text, a number — is refused with one line in the plugin log and opens nothing:
    /// the function's call itself still succeeded.
    pub(crate) fn finish_plugin_function(&mut self, id: &str, label: String, params: serde_json::Map<String, serde_json::Value>) {
        let plugin = id.strip_prefix("plugin:").and_then(|rest| rest.split_once(':')).map_or("plugins", |(plugin, _)| plugin);
        let row = params.get("row").and_then(|row| row.as_str()).map(str::to_string);
        if let Some(value) = self.run(id, serde_json::Value::Object(params)) {
            if let Some(dialog) = value.get("dialog").filter(|dialog| !dialog.is_null()) {
                self.apply_plugin_dialog(plugin, dialog, None);
            }
            if let Some(report) = value.get("report") {
                match report_parts(report) {
                    Ok((text, format)) => {
                        if let Some(row) = &row {
                            self.save_last_plugin_report(plugin, row, &text);
                        }
                        self.open_plugin_report(label, &text, format);
                    }
                    Err(why) => self.plugins.note(plugin, Level::Warning, why),
                }
            }
        }
    }

    /// A plugin function's report, while it is open: the text it wrote, a line a row in the font a report is read in,
    /// with Copy to take all of it to the clipboard. The corner's × and Escape close it, as any dialog does. A new or
    /// opened project drops it with the model it was about.
    pub(crate) fn plugin_report_window(&mut self, ctx: &Context) {
        let Some(report) = self.plugin_report.as_ref() else { return };
        let source = report.source().to_string();
        let (mut close, mut copy, mut save) = (false, false, false);
        let r =
            Modal::new(UiId::unique("plugin-report"), report.title.clone()).icon(crate::icons::Icon::Code).width(680.0).show(ctx, |ui| {
                crate::popup::body_salted_xy(ui, ("plugin-report-body", report.serial), |ui| {
                    ui.add_space(6.0);
                    if let Some(why) = &report.save_error {
                        ui.add(Label::new(RichText::new(why).color(pal().error)).selectable(true));
                        ui.add_space(4.0);
                    }
                    for warning in &report.warnings {
                        ui.add(Label::new(RichText::new(warning).color(pal().error)).selectable(true));
                        ui.add_space(4.0);
                    }
                    match (report.format, report.parsed.as_ref()) {
                        (ReportFormat::Markdown, Some(document)) => markdown::show(ui, document),
                        _ => {
                            for line in report.text.lines() {
                                if line.is_empty() {
                                    ui.add_space(6.0);
                                } else {
                                    ui.add(
                                        Label::new(RichText::new(line).monospace()).selectable(true).wrap_mode(egui::TextWrapMode::Extend),
                                    );
                                }
                            }
                        }
                    }
                });
                crate::popup::footer(ui, |ui| {
                    ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                        close = ui.button(t("Close")).clicked();
                        copy = ui.button(t(if report.copied { msg!("Copied") } else { msg!("Copy") })).clicked();
                        save = ui.button(t("Save")).clicked();
                    });
                });
            });
        let file_dialog_open = self.dialog.is_some();
        if save {
            self.save_plugin_report(ctx);
        }
        if copy {
            ctx.copy_text(source);
            // The button says it was pressed in the next frame, which nothing else asks for.
            ctx.request_repaint();
        }
        if let Some(report) = self.plugin_report.as_mut() {
            report.copied |= copy;
        }
        if close || (!file_dialog_open && r.should_close()) {
            self.plugin_report = None;
        }
    }

    /// The report dialog's Save: asks the system where to write, then writes the source as it is (UTF-8, no BOM, no
    /// closing newline added), with the extension its format gives. Nothing changes in the project.
    pub(crate) fn save_plugin_report(&mut self, ctx: &Context) {
        let Some(report) = self.plugin_report.as_ref() else { return };
        let (source, format, serial, title) = (report.source().to_string(), report.format, report.serial, report.title.clone());
        if let Some(report) = self.plugin_report.as_mut() {
            report.save_error = None;
        }
        let (ext, filter) = match format {
            ReportFormat::Markdown => ("md", t("Markdown (*.md)")),
            ReportFormat::Text => ("txt", t("Text (*.txt)")),
        };
        let dialog = rfd::AsyncFileDialog::new()
            .set_title(t("Save Report"))
            .set_file_name(bimcraft_core::files::report_name(&title, ext))
            .add_filter(filter, &[ext]);
        ctx.request_repaint();
        self.ask_file(ctx, dialog, true, move |app, path| {
            let path = bimcraft_core::files::named(path, &[ext]);
            match std::fs::write(&path, source.as_bytes()) {
                Ok(()) => {
                    app.status =
                        crate::Status { text: tf("Written to {}", &[&path.display().to_string()]), error: false, folders: Vec::new() };
                    if let Some(report) = app.plugin_report.as_mut()
                        && report.serial == serial
                    {
                        report.save_error = None;
                    }
                }
                Err(e) => {
                    let why = tf("Couldn't save the report: {}", &[&e.to_string()]);
                    let mut shown = false;
                    if let Some(report) = app.plugin_report.as_mut()
                        && report.serial == serial
                    {
                        report.save_error = Some(why.clone());
                        shown = true;
                    }
                    if !shown {
                        app.status = crate::Status { text: why, error: true, folders: Vec::new() };
                    }
                }
            }
        });
    }

    /// A plugin's modal list of rows: title, message, local search, rows with previews, badges, optional forms and
    /// actions. An action closes the dialog and calls its function with `row` and the form's values, through the panel
    /// it came from or as an ordinary function; Close, Escape and the corner's × close it without calling the plugin.
    pub(crate) fn plugin_dialog_window(&mut self, ctx: &Context) {
        let Some(mut dialog) = self.plugin_dialog.take() else { return };
        if !self.plugin_loaded(&dialog.plugin) {
            self.plugins.note(
                &dialog.plugin,
                Level::Warning,
                format!("the plugin `{}` was unloaded while its dialog was open", dialog.plugin),
            );
            return;
        }
        let model = self.session.model.clone();
        let busy = self.plugin_job.is_some();
        // Escape clears a non-empty search first; only an empty search lets the modal close on Escape.
        if dialog.search
            && !dialog.search_text.is_empty()
            && !egui::Popup::is_any_open(ctx)
            && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
        {
            dialog.search_text.clear();
            dialog.open_rows.clear();
        }
        let (mut close, mut chosen, mut open_link): (bool, Option<DialogChoice>, Option<String>) = (false, None, None);
        let r = Modal::new(UiId::unique("plugin-dialog"), dialog.title.clone()).width(680.0).show(ctx, |ui| {
            crate::popup::body_salted(ui, ("plugin-dialog-body", dialog.serial), |ui| {
                ui.add_space(4.0);
                if dialog.tone != DialogTone::Info {
                    let (color, label, symbol) = tone_style(dialog.tone);
                    ui.horizontal(|ui| {
                        let (rect, _) = ui.allocate_exact_size(egui::vec2(18.0, 18.0), egui::Sense::hover());
                        {
                            let painter = ui.painter();
                            painter.circle_filled(rect.center(), 9.0, color);
                            painter.text(
                                rect.center(),
                                egui::Align2::CENTER_CENTER,
                                symbol,
                                egui::FontId::proportional(12.0),
                                pal().surface,
                            );
                        }
                        ui.label(RichText::new(label).strong().color(color));
                    });
                    ui.add_space(4.0);
                }
                if !dialog.message.is_empty() {
                    ui.add(Label::new(RichText::new(&dialog.message).color(pal().muted)).selectable(true));
                    ui.add_space(6.0);
                }
                if dialog.used_only_filter.is_some() || (dialog.search && dialog.rows.len() > 1) {
                    ui.horizontal(|ui| {
                        if dialog.used_only_filter.is_some() {
                            ui.checkbox(&mut dialog.used_only, t("Used only"))
                                .on_hover_text(t("Show only rows marked as used in the project"));
                        }
                        if dialog.search && dialog.rows.len() > 1 {
                            let width = ui.available_width();
                            let edit = egui::TextEdit::singleline(&mut dialog.search_text)
                                .margin(egui::Margin { left: 6, right: 26, top: 2, bottom: 2 })
                                .hint_text(t("Search"));
                            let response = ui.add_sized([width, 22.0], edit);
                            if !dialog.search_text.is_empty() {
                                let rect = egui::Rect::from_center_size(
                                    response.rect.right_center() - egui::vec2(13.0, 0.0),
                                    egui::vec2(18.0, 18.0),
                                );
                                let hit =
                                    ui.interact(rect, ui.scope_id().with(("plugin-dialog-clear", dialog.serial)), egui::Sense::click());
                                let ink = if hit.hovered() { pal().text } else { pal().muted };
                                let cross = rect.shrink(5.0);
                                let painter = ui.painter();
                                painter.line_segment([cross.left_top(), cross.right_bottom()], egui::Stroke::new(1.5, ink));
                                painter.line_segment([cross.right_top(), cross.left_bottom()], egui::Stroke::new(1.5, ink));
                                if hit.on_hover_text(t("Clear search")).clicked() {
                                    dialog.search_text.clear();
                                    dialog.open_rows.clear();
                                }
                            }
                        }
                    });
                    ui.add_space(4.0);
                }
                let query = if dialog.search { dialog.search_text.trim().to_lowercase() } else { String::new() };
                let used_only = dialog.used_only;
                let visible: Vec<usize> = dialog
                    .rows
                    .iter()
                    .enumerate()
                    .filter(|(_, row)| {
                        (!used_only || row.used != Some(false))
                            && (query.is_empty()
                                || row.title.to_lowercase().contains(&query)
                                || row.subtitle.to_lowercase().contains(&query))
                    })
                    .map(|(i, _)| i)
                    .collect();
                let shown: BTreeSet<&str> = visible.iter().map(|&i| dialog.rows[i].id.as_str()).collect();
                dialog.open_rows.retain(|id| shown.contains(id.as_str()));
                if visible.is_empty() && !dialog.rows.is_empty() {
                    let empty = if dialog.empty.is_empty() { t("No items").to_string() } else { dialog.empty.clone() };
                    ui.label(RichText::new(empty).color(pal().muted));
                }
                let scope = format!("plugin-dialog:{}:{}", dialog.plugin, dialog.serial);
                let PluginDialog { rows, forms, open_rows, .. } = &mut dialog;
                for idx in visible {
                    let row = &rows[idx];
                    let open = open_rows.contains(&row.id);
                    let (primary, more): (Option<&ListAction>, &[ListAction]) = match row.actions.split_first() {
                        Some((first, rest)) => (Some(first), rest),
                        None => (None, &[]),
                    };
                    let mut pressed: Option<(String, String)> = None;
                    let header = ui
                        .horizontal(|ui| {
                            crate::plugin_panels::list_row_leading(ui, row);
                            // ASCII arrows: the font atlas has no ▸; see the panel list.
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
                                                let icon = icon_of_named(action.icon.as_deref());
                                                let (rect, _) = ui.allocate_exact_size(egui::vec2(14.0, 14.0), egui::Sense::hover());
                                                crate::icons::paint(ui.painter(), icon, rect, pal().muted);
                                            }
                                            ui.add_enabled(!busy, egui::Button::new(&action.label)).clicked()
                                        })
                                        .inner;
                                    if clicked {
                                        pressed = Some((action.function.clone(), action.label.clone()));
                                    }
                                });
                            }
                            title
                        })
                        .inner;
                    if header.clicked() {
                        if open {
                            open_rows.remove(&row.id);
                        } else {
                            open_rows.insert(row.id.clone());
                        }
                    }
                    if let Some((function, label)) = pressed {
                        if let Some(form) = forms.get_mut(&row.id) {
                            match form.resolve_values(&model) {
                                Ok(params) => chosen = Some(DialogChoice { row: row.id.clone(), function, label, params }),
                                Err(why) => {
                                    form.error = Some(why);
                                    open_rows.insert(row.id.clone());
                                }
                            }
                        }
                        if chosen.is_some() {
                            break;
                        }
                    }
                    if open_rows.contains(&row.id)
                        && let Some(form) = forms.get_mut(&row.id)
                    {
                        let mut more_pressed: Option<(String, String)> = None;
                        egui::Frame::new().inner_margin(egui::Margin { left: 24, right: 8, top: 4, bottom: 6 }).show(ui, |ui| {
                            form.draw(ui, &model, &format!("{scope}:{}", row.id));
                            if let Some(source) = &row.preview_large
                                && let Some(texture) = crate::plugin_panels::large_preview_texture(ui.ctx(), source)
                            {
                                ui.add_space(4.0);
                                ui.label(RichText::new(t("Preview")).small().color(pal().muted));
                                ui.add(egui::Image::new((texture.id(), crate::plugin_panels::LARGE_PREVIEW_BOX)).corner_radius(3.0));
                            }
                            if let Some(error) = &form.error {
                                ui.add(Label::new(RichText::new(error).color(pal().error)).selectable(true));
                            }
                            if !more.is_empty() {
                                ui.horizontal(|ui| {
                                    for action in more {
                                        let clicked = ui
                                            .horizontal(|ui| {
                                                if action.icon.is_some() {
                                                    let icon = icon_of_named(action.icon.as_deref());
                                                    let (rect, _) = ui.allocate_exact_size(egui::vec2(14.0, 14.0), egui::Sense::hover());
                                                    crate::icons::paint(ui.painter(), icon, rect, pal().muted);
                                                }
                                                ui.add_enabled(!busy, egui::Button::new(&action.label)).clicked()
                                            })
                                            .inner;
                                        if clicked {
                                            more_pressed = Some((action.function.clone(), action.label.clone()));
                                        }
                                    }
                                });
                            }
                        });
                        if let Some((function, label)) = more_pressed {
                            match form.resolve_values(&model) {
                                Ok(params) => chosen = Some(DialogChoice { row: row.id.clone(), function, label, params }),
                                Err(why) => {
                                    form.error = Some(why);
                                    open_rows.insert(row.id.clone());
                                }
                            }
                            if chosen.is_some() {
                                break;
                            }
                        }
                    }
                    ui.separator();
                }
            });
            crate::popup::footer(ui, |ui| {
                ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                    close = ui.button(t("Close")).clicked();
                    if let Some(link) = &dialog.link {
                        let url = link.url.as_str();
                        // The answer and apply checked it; the click checks again before any URL reaches open_url.
                        if markdown::active_link(url) {
                            let label = link.label.as_deref().filter(|label| !label.trim().is_empty()).unwrap_or(url);
                            let button = egui::Button::new(RichText::new(label).strong().color(pal().accent_ink)).fill(pal().select_fill);
                            if ui.add(button).on_hover_text(url).clicked() {
                                open_link = Some(url.to_string());
                            }
                        }
                    }
                });
            });
        });
        // Following the link is the user's click alone and never calls the plugin; the window closes as on Close.
        if let Some(url) = open_link {
            if markdown::active_link(&url) {
                ctx.open_url(OpenUrl::new_tab(url));
            } else {
                self.plugins.note(&dialog.plugin, Level::Warning, "the dialog's link wasn't opened: its URL isn't an http(s) address");
            }
            return;
        }
        let Some(choice) = chosen else {
            if close || r.should_close() {
                return;
            }
            self.plugin_dialog = Some(dialog);
            return;
        };
        // A keep-open action (e.g. Preview) leaves this window in place while it runs, so the redraw with its
        // preview picture replaces the open dialog instead of making the window vanish and reappear.
        let keep_open = dialog.keep_open_actions.contains(&choice.function);
        let plugin = dialog.plugin.clone();
        let origin = dialog
            .origin_panel
            .clone()
            .filter(|name| crate::dock::plugin_palettes().into_iter().any(|panel| panel.name == *name && panel.plugin == plugin));
        if let Some(name) = origin {
            if self.plugin_job.is_some() {
                self.plugin_dialog = Some(dialog);
                self.status = crate::Status { text: t("A plugin call is already running.").to_string(), error: true, folders: Vec::new() };
                return;
            }
            if keep_open {
                self.plugin_dialog = Some(dialog);
            }
            self.run_panel_row(&name, &choice.function, &choice.row, choice.params);
            return;
        }
        let id = format!("plugin:{}:{}", dialog.plugin, choice.function);
        if self.plugin_function(&id).is_none() {
            self.plugins.note(&dialog.plugin, Level::Warning, format!("the dialog calls `{}`, which this plugin hasn't", choice.function));
            if keep_open {
                self.plugin_dialog = Some(dialog);
            }
            return;
        }
        if keep_open {
            self.plugin_dialog = Some(dialog);
        }
        let mut params = choice.params;
        params.insert("row".to_string(), serde_json::Value::String(choice.row));
        self.finish_plugin_function(&id, choice.label, params);
    }

    /// A plugin's Settings window: the fields its manifest declared, a folder chosen in the system's dialog, Save and
    /// Cancel. The values are the user's and go to `state.json`; the project and `settings.json` are untouched.
    pub(crate) fn plugin_settings_window(&mut self, ctx: &Context) {
        let Some(mut dialog) = self.plugin_settings_open.clone() else { return };
        let model = self.session.model.clone();
        let (mut save, mut close, mut choose, mut run) = (false, false, None, None);
        let r = Modal::new(UiId::unique("plugin-settings"), dialog.title.clone()).width(460.0).popup_room(220.0).show(ctx, |ui| {
            crate::popup::body(ui, |ui| {
                if !dialog.description.is_empty() {
                    ui.label(RichText::new(&dialog.description).color(pal().muted));
                    ui.add_space(4.0);
                }
                // The plugin's site, from its `describe` answer: a link in the header above the buttons. Only an
                // http(s) address is clickable; anything else stays plain text the user can read.
                if let Some(link) = dialog.link.as_deref() {
                    if crate::markdown::active_link(link) {
                        ui.hyperlink_to(link, link);
                    } else {
                        ui.label(RichText::new(link).color(pal().muted));
                    }
                    ui.add_space(6.0);
                }
                // The settings' buttons, above the fields: each runs a function of the plugin, so it is not part of the form.
                for button in &dialog.buttons {
                    let icon = icon_of_named(button.icon.as_deref());
                    let clicked = ui
                        .horizontal(|ui| {
                            let (rect, _) = ui.allocate_exact_size(egui::vec2(16.0, 16.0), egui::Sense::hover());
                            crate::icons::paint(ui.painter(), icon, rect, pal().muted);
                            ui.button(button.label.clone()).clicked()
                        })
                        .inner;
                    if clicked {
                        run = Some(button.clone());
                    }
                }
                if !dialog.buttons.is_empty() {
                    ui.add_space(6.0);
                }
                dialog.form.draw(ui, &model, &format!("plugin-settings:{}", dialog.plugin));
                for id in &dialog.folders {
                    if ui.button(t("Choose folder…")).clicked() {
                        choose = Some(id.clone());
                    }
                }
                if dialog.scripts {
                    ui.add_space(6.0);
                    ui.label(RichText::new(t("Debug scripts run as code; the folder is read-only.")).color(pal().muted).size(12.0));
                }
                if let Some(error) = &dialog.error {
                    ui.add_space(4.0);
                    ui.add(Label::new(RichText::new(error).color(pal().error)).selectable(true));
                }
            });
            crate::popup::footer(ui, |ui| {
                ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                    close = ui.button(t("Cancel")).clicked();
                    save = ui.button(t("Save")).clicked();
                });
            });
        });
        if let Some(id) = choose
            && let Some(folder) = rfd::FileDialog::new().set_title(t("Scripts folder")).pick_folder()
        {
            dialog.form.set_text(&id, &folder.to_string_lossy());
        }
        if let Some(button) = run {
            // What the user typed goes to the settings first, by the same path as Save, so the function the button runs
            // sees it. A value the window refuses keeps the dialog open with the reason, and nothing runs.
            match dialog.resolve(&model) {
                Ok(values) => match self.plugins.set_plugin_settings(&dialog.plugin, values) {
                    Ok(()) => {
                        let id = format!("plugin:{}:{}", dialog.plugin, button.function);
                        self.plugin_settings_open = None;
                        self.run_plugin_function(&id, button.label, ctx);
                    }
                    Err(e) => {
                        dialog.error = Some(e);
                        self.plugin_settings_open = Some(dialog);
                    }
                },
                Err(why) => {
                    dialog.error = Some(why);
                    self.plugin_settings_open = Some(dialog);
                }
            }
            return;
        }
        if close || r.should_close() {
            self.plugin_settings_open = None;
            return;
        }
        if !save {
            self.plugin_settings_open = Some(dialog);
            return;
        }
        match dialog.resolve(&model) {
            Ok(values) => match self.plugins.set_plugin_settings(&dialog.plugin, values) {
                Ok(()) => {
                    self.plugin_settings_open = None;
                    // The panel's Refresh is the plugin's to show: ask its catalog again now that the mode changed,
                    // so the button appears or goes without closing and reopening the panel.
                    let panels: Vec<_> = crate::dock::plugin_palettes().into_iter().filter(|panel| panel.plugin == dialog.plugin).collect();
                    for panel in panels {
                        if let Some(function) = panel.on_open.or(panel.refresh) {
                            self.run_panel_function(panel.name, function, false);
                        }
                    }
                    // The commands read the saved settings when they run: no re-registration, no palettes rebuilt.
                    self.status =
                        crate::Status { text: t("The plugin's settings were saved.").to_string(), error: false, folders: Vec::new() };
                }
                Err(e) => {
                    dialog.error = Some(e);
                    self.plugin_settings_open = Some(dialog);
                }
            },
            Err(why) => {
                dialog.error = Some(why);
                self.plugin_settings_open = Some(dialog);
            }
        }
    }

    /// The Plugins window: what was loaded, what wasn't and why, the log, and a Refresh.
    pub(crate) fn plugins_window(&mut self, ctx: &Context) {
        if !self.plugins_dialog {
            return;
        }
        let mut asked = None;
        let mut close = false;
        let folder = self.plugins.folder.as_ref().map(|f| f.display().to_string()).unwrap_or_else(|| t("None").to_string());
        let mut plugins: Vec<PluginView> = self
            .plugins
            .plugins
            .iter()
            .map(|p| {
                PluginView::of(
                    p,
                    ViewFacts {
                        files_granted: self.plugins.permission_granted(&p.manifest.id, "files"),
                        update_granted: self.plugins.permission_granted(&p.manifest.id, "update"),
                        net_granted: self.plugins.permission_granted(&p.manifest.id, "net"),
                        data_bytes: self.plugins.plugin_data_size(&p.manifest.id),
                        check: self.plugins.updater().cached(&p.manifest.id),
                        manual_ready: self.plugins.manual_check_ready(&p.manifest.id),
                        backup: !self.plugins.backups(&p.manifest.id).is_empty(),
                        last_update: self.plugins.update_history(&p.manifest.id).last().cloned(),
                        saved_folder: self.plugins.plugin_settings(&p.manifest.id)["folder"].as_str().map(str::to_string),
                        saved_mode: self.plugins.plugin_settings(&p.manifest.id)["mode"].as_str().map(str::to_string),
                    },
                )
            })
            .collect();
        let settings = self.plugins.update_settings();
        let _ = ctx;
        for view in &mut plugins {
            view.shown = ctx.data(|d| d.get_temp::<bool>(UiId::unique(("permission", view.id.clone(), "files"))));
            view.shown_update = ctx.data(|d| d.get_temp::<bool>(UiId::unique(("permission", view.id.clone(), "update"))));
            view.shown_net = ctx.data(|d| d.get_temp::<bool>(UiId::unique(("permission", view.id.clone(), "net"))));
        }
        let broken: Vec<Broken> = self.plugins.broken.clone();
        let log = self.plugins.log();
        let r = Modal::new(UiId::unique("plugins"), t("Plugins")).icon(crate::icons::Icon::Plugins).width(720.0).show(ctx, |ui| {
            crate::popup::body(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(t("Folder")).strong());
                    ui.label(folder.clone());
                });
                ui.label(
                    RichText::new(t(
                        "A plugin is a folder with plugin.json and its module; BIMCraft runs its functions in a sandbox, through commands.",
                    ))
                    .color(pal().muted),
                );
                ui.add_space(6.0);
                ui.collapsing(t("Update settings"), |ui| {
                    let (mut ask, mut unsigned, mut private) = (settings.ask_before_every, settings.allow_unsigned, settings.allow_private);
                    if ui.checkbox(&mut ask, t("Ask before every plugin update")).changed() {
                        asked = Some(Asked::AskBeforeEvery(ask));
                    }
                    if ui.checkbox(&mut unsigned, t("Allow unsigned plugin updates")).changed() {
                        asked = Some(Asked::AllowUnsigned(unsigned));
                    }
                    if ui.checkbox(&mut private, t("Allow local update channels (development only; after restart)")).changed() {
                        asked = Some(Asked::AllowPrivate(private));
                    }
                    let mut backups = settings.backups;
                    ui.horizontal(|ui| {
                        ui.label(t("Backups kept for a plugin"));
                        if ui.add(egui::DragValue::new(&mut backups).range(1..=10)).changed() {
                            asked = Some(Asked::Backups(backups));
                        }
                    });
                    ui.label(
                        RichText::new(t("A signed feed and the archive's SHA-256 are checked even when these are on."))
                            .color(pal().muted)
                            .size(12.0),
                    );
                });
                ui.add_space(6.0);
                ScrollArea::vertical().id_salt("plugins-list").max_height(240.0).auto_shrink([false, true]).show(ui, |ui| {
                    if plugins.is_empty() && broken.is_empty() {
                        ui.label(t("No plugins in the folder."));
                    }
                    for p in &plugins {
                        plugin_row(ui, p, &mut asked);
                    }
                    for b in &broken {
                        ui.add_space(4.0);
                        ui.label(RichText::new(&b.name).strong());
                        ui.label(RichText::new(tf("Couldn't be read: {}", &[b.reason.as_str()])).color(pal().error));
                    }
                });
                ui.add_space(6.0);
                ui.separator();
                ui.label(RichText::new(t("Log")).strong());
                ScrollArea::vertical().id_salt("plugins-log").max_height(180.0).auto_shrink([false, true]).stick_to_bottom(true).show(
                    ui,
                    |ui| {
                        if log.is_empty() {
                            ui.label(RichText::new(t("Nothing yet.")).color(pal().muted));
                        }
                        for e in log.iter().rev().take(200).rev() {
                            log_line(ui, e);
                        }
                    },
                );
            });
            crate::popup::footer(ui, |ui| {
                ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                    close = ui.button(t("Close")).clicked();
                    if ui.button(t("Refresh")).clicked() {
                        asked = Some(Asked::Refresh);
                    }
                });
            });
        });
        if close || r.should_close() {
            self.plugins_dialog = false;
        }
        match asked {
            Some(Asked::Refresh) => self.refresh_plugins(),
            Some(Asked::Set(id, on)) => self.switch_plugin(&id, on),
            Some(Asked::Permit(id, permission, on)) => self.permit_plugin(&id, permission, on),
            Some(Asked::Settings(id)) => {
                self.plugin_settings_open = PluginSettingsDialog::open(&self.plugins, &id, &self.session.model);
            }
            Some(Asked::Check(id)) => self.check_plugin_update(&id),
            Some(Asked::AskInstall(id)) => self.ask_install(&id),
            Some(Asked::Rollback(id)) => self.rollback_plugin(&id),
            Some(Asked::ClearData(id)) => self.plugin_data_prompt = Some(id),
            Some(Asked::AskBeforeEvery(on)) => self.set_update_settings(|s| s.ask_before_every = on),
            Some(Asked::AllowUnsigned(on)) => self.set_update_settings(|s| s.allow_unsigned = on),
            Some(Asked::AllowPrivate(on)) => self.set_update_settings(|s| s.allow_private = on),
            Some(Asked::Backups(count)) => self.set_update_settings(|s| s.backups = count),
            None => {}
        }
    }
}

/// What the window needs of a plugin, copied out of it so the list draws while the window is borrowed.
struct PluginView {
    id: String,
    name: String,
    version: String,
    author: String,
    /// The plugin's own description: what it says it is for, which is what the window says when it asks for a permission.
    description: String,
    status: Status,
    functions: usize,
    /// The titles of the palettes the plugin declares, in registry order: what Manage > Plugins lists.
    panels: Vec<String>,
    /// Whether the manifest asks to reach files, and whether the user granted it.
    asks_files: bool,
    files_granted: bool,
    /// Whether the manifest asks to reach its hosts, whether the user granted it, and what the manifest declares.
    asks_net: bool,
    net_granted: bool,
    net_hosts: Vec<String>,
    net_methods: Vec<String>,
    /// Whether the plugin keeps data of its own (ABI 5), and how much.
    stores_data: bool,
    data_bytes: u64,
    /// Whether the manifest asks to update itself, whether it may, and what the last check found.
    asks_update: bool,
    update_granted: bool,
    /// The user pressed Check for update: only then may Update now install what it found.
    manual_ready: bool,
    check: Option<update::Check>,
    /// The channel's host and the key of the first install: what the row says before any check.
    host: String,
    key: String,
    /// There is a backup to go back to; the last event.
    backup: bool,
    last_update: Option<UpdateRecord>,
    /// What the user just answered, before the folder's state has been written: the row says it at once.
    shown: Option<bool>,
    shown_update: Option<bool>,
    shown_net: Option<bool>,
    /// Whether the plugin declares a Settings window.
    has_settings: bool,
    /// The folder and mode the user saved in Settings, for the row.
    saved_folder: Option<String>,
    saved_mode: Option<String>,
}

/// What the window already knows of a plugin: its grants, its last check and its backup.
struct ViewFacts {
    files_granted: bool,
    update_granted: bool,
    net_granted: bool,
    data_bytes: u64,
    check: Option<update::Check>,
    manual_ready: bool,
    backup: bool,
    last_update: Option<UpdateRecord>,
    saved_folder: Option<String>,
    saved_mode: Option<String>,
}

impl PluginView {
    fn of(p: &Plugin, facts: ViewFacts) -> PluginView {
        let host = p.manifest.update_feed().map(|u| bimcraft_update::net::host_of(&u.feed)).unwrap_or_default();
        let key = p.manifest.update.as_ref().map(|u| short_key(u.key())).unwrap_or_default();
        PluginView {
            id: p.manifest.id.clone(),
            name: p.manifest.name.clone(),
            version: p.manifest.version.clone(),
            author: p.manifest.author.clone(),
            description: p.manifest.description.clone(),
            status: p.status.clone(),
            functions: p.manifest.functions.len(),
            panels: p.manifest.panels.iter().map(|panel| format!("{} ({})", panel.title, panel.id)).collect(),
            asks_files: p.manifest.asks_for_files(),
            files_granted: facts.files_granted,
            asks_net: p.manifest.asks_net(),
            net_granted: facts.net_granted,
            net_hosts: p.manifest.net.as_ref().map(|net| net.hosts.clone()).unwrap_or_default(),
            net_methods: p.manifest.net.as_ref().map(|net| net.method_names()).unwrap_or_default(),
            stores_data: p.manifest.abi >= 5,
            data_bytes: facts.data_bytes,
            asks_update: p.manifest.asks_for_update(),
            update_granted: facts.update_granted,
            manual_ready: facts.manual_ready,
            check: facts.check,
            host,
            key,
            backup: facts.backup,
            last_update: facts.last_update,
            shown: None,
            shown_update: None,
            shown_net: None,
            has_settings: p.manifest.settings.is_some(),
            saved_folder: facts.saved_folder,
            saved_mode: facts.saved_mode,
        }
    }
}

/// `ed25519:AB12CD34…`, as the window shows a key without a line too long to read.
pub(crate) fn short_key(key: &str) -> String {
    if key.is_empty() {
        return String::new();
    }
    let body = key.strip_prefix("ed25519:").unwrap_or(key);
    let head: String = body.chars().take(16).collect();
    format!("ed25519:{head}{}", if body.chars().count() > 16 { "…" } else { "" })
}

fn plugin_row(ui: &mut Ui, p: &PluginView, asked: &mut Option<Asked>) {
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            // The new version is loaded by the running app, so the row shows the version now in place.
            let version = p.version.clone();
            ui.label(RichText::new(format!("{} {version}", p.name)).strong().size(14.0));
            let author = if p.author.is_empty() { String::new() } else { format!(" · {}", p.author) };
            let count = if p.functions == 1 { t("1 function").to_string() } else { tf("{} functions", &[&p.functions.to_string()]) };
            ui.label(RichText::new(format!("{}{author} · {count}", p.id)).color(pal().muted));
            if let Some(check) = &p.check
                && check.available != check.current
            {
                ui.label(
                    RichText::new(tf("{} is available from {}", &[check.available.as_str(), check.host.as_str()]))
                        .color(pal().muted)
                        .size(12.0),
                );
            }
            if let Some(record) = &p.last_update {
                ui.label(
                    RichText::new(tf("Last update: {} → {} · {}", &[record.from.as_str(), record.to.as_str(), record.at.as_str()]))
                        .color(pal().muted)
                        .size(12.0),
                );
            }
        });
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| match &p.status {
            Status::Loaded => {
                if ui.button(t("Disable")).clicked() {
                    *asked = Some(Asked::Set(p.id.clone(), false));
                }
                ui.label(RichText::new(t("Loaded")).color(pal().muted));
            }
            Status::Disabled => {
                if ui.button(t("Enable")).clicked() {
                    *asked = Some(Asked::Set(p.id.clone(), true));
                }
                ui.label(RichText::new(t("Disabled")).color(pal().muted));
            }
            Status::Failed(why) => {
                if ui.button(t("Enable")).clicked() {
                    *asked = Some(Asked::Set(p.id.clone(), true));
                }
                ui.label(RichText::new(t("Error")).color(pal().error)).on_hover_text(why);
            }
        });
    });
    if p.has_settings {
        ui.horizontal(|ui| {
            ui.add_space(4.0);
            let (rect, _) = ui.allocate_exact_size(egui::vec2(16.0, 16.0), egui::Sense::hover());
            crate::icons::paint(ui.painter(), crate::icons::Icon::Settings, rect, pal().muted);
            if ui.button(t("Settings")).clicked() {
                *asked = Some(Asked::Settings(p.id.clone()));
            }
            let folder = p.saved_folder.clone().unwrap_or_else(|| t("Scripts folder: not chosen").to_string());
            ui.label(RichText::new(folder).color(pal().muted).size(12.0));
            if let Some(mode) = &p.saved_mode {
                ui.label(RichText::new(mode.clone()).color(pal().muted).size(12.0));
            }
        });
    }
    if !p.panels.is_empty() {
        // The palettes the plugin declares, and what became of each: a panel the manifest got wrong refuses the whole
        // plugin, so its reason is the row's own.
        ui.horizontal(|ui| {
            ui.add_space(4.0);
            ui.label(RichText::new(tf("Panels: {}", &[&p.panels.join(", ")])).color(pal().muted).size(12.0));
        });
    }
    if p.asks_files {
        // The manifest's request, which only the user can answer: the plugin's own description says why it wants it.
        ui.horizontal(|ui| {
            ui.add_space(4.0);
            ui.label(RichText::new(t("File access")).strong().size(12.0)).on_hover_text(t(
                "This plugin asks to read and write files on your computer. Its commands reach the disk only while you allow it.",
            ));
            let granted = p.shown.unwrap_or(p.files_granted);
            if ui
                .add_enabled(
                    p.status.is_loaded(),
                    egui::Button::new(if granted { t("Revoke file access") } else { t("Allow file access") }),
                )
                .clicked()
            {
                // The user's answer, shown at once: the row and its button change on this frame, as they would
                // when the window read the answer; the folder's state is written after the window closes.
                ui.ctx().data_mut(|d| d.insert_temp(UiId::unique(("permission", p.id.clone(), "files")), !granted));

                *asked = Some(Asked::Permit(p.id.clone(), "files", !granted));
            }
            ui.label(RichText::new(if granted { t("Allowed") } else { t("Not allowed") }).color(pal().muted).size(12.0));
        });
        if !p.description.is_empty() {
            ui.horizontal(|ui| {
                ui.add_space(4.0);
                ui.label(RichText::new(&p.description).color(pal().muted).size(12.0));
            });
        }
    }
    if p.asks_net {
        // The hosts the manifest declares, and the user's answer: only they can let a request out, and revoking it stops
        // the next one. The plugin can't reach anything else, which is what the line under the button says.
        ui.horizontal(|ui| {
            ui.add_space(4.0);
            ui.label(RichText::new(t("Network access")).strong().size(12.0));
            let granted = p.shown_net.unwrap_or(p.net_granted);
            if ui
                .add_enabled(
                    p.status.is_loaded(),
                    egui::Button::new(if granted { t("Revoke network access") } else { t("Allow network access") }),
                )
                .clicked()
            {
                ui.ctx().data_mut(|d| d.insert_temp(UiId::unique(("permission", p.id.clone(), "net")), !granted));
                *asked = Some(Asked::Permit(p.id.clone(), "net", !granted));
            }
            ui.label(RichText::new(if granted { t("Allowed") } else { t("Not allowed") }).color(pal().muted).size(12.0));
        });
        ui.horizontal(|ui| {
            ui.add_space(4.0);
            let methods = p.net_methods.join(", ");
            ui.label(RichText::new(tf("Hosts: {}", &[&p.net_hosts.join(", ")])).monospace().color(pal().muted).size(12.0));
            ui.label(RichText::new(format!("· {methods}")).monospace().color(pal().muted).size(12.0));
        });
        ui.horizontal(|ui| {
            ui.add_space(4.0);
            ui.label(
                RichText::new(t("The plugin can send requests to these hosts while you allow it. It cannot reach other addresses."))
                    .color(pal().muted)
                    .size(12.0),
            );
        });
        ui.horizontal(|ui| {
            ui.add_space(4.0);
            ui.label(
                RichText::new(t(
                    "Some plugins need network access to verify their licence at least once a day. Without this permission or without a connection they stop working.",
                ))
                .color(pal().muted)
                .size(12.0),
            );
        });
    }
    if p.stores_data {
        // What the plugin keeps of its own: its storage and its installation's id, never the project or the model.
        ui.horizontal(|ui| {
            ui.add_space(4.0);
            let kib = p.data_bytes as f64 / 1024.0;
            ui.label(RichText::new(tf("Plugin data: {} KiB", &[&format!("{kib:.0}")])).color(pal().muted).size(12.0));
            if ui.add_enabled(p.status.is_loaded() && p.data_bytes > 0, egui::Button::new(t("Clear plugin data"))).clicked() {
                *asked = Some(Asked::ClearData(p.id.clone()));
            }
        });
    }
    if p.asks_update {
        ui.horizontal(|ui| {
            ui.add_space(4.0);
            ui.label(RichText::new(t("Plugin updates")).strong().size(12.0));
            let granted = p.shown_update.unwrap_or(p.update_granted);
            if ui
                .add_enabled(
                    p.status.is_loaded(),
                    egui::Button::new(if granted { t("Disable automatic updates") } else { t("Enable automatic updates") }),
                )
                .clicked()
            {
                ui.ctx().data_mut(|d| d.insert_temp(UiId::unique(("permission", p.id.clone(), "update")), !granted));
                *asked = Some(Asked::Permit(p.id.clone(), "update", !granted));
            }
            ui.label(
                RichText::new(if granted { t("Automatic updates: on") } else { t("Automatic updates: off") }).color(pal().muted).size(12.0),
            );
        });
        ui.horizontal(|ui| {
            ui.add_space(4.0);
            let host = if p.host.is_empty() { t("No channel declared").to_string() } else { p.host.clone() };
            ui.label(RichText::new(tf("Channel: {}", &[&host])).color(pal().muted).size(12.0));
            if !p.key.is_empty() {
                ui.label(RichText::new(tf("Publisher key: {}", &[&p.key])).color(pal().muted).size(12.0));
            }
        });
        if p.update_granted {
            ui.horizontal(|ui| {
                ui.add_space(4.0);
                if ui.button(t("Check for update")).clicked() {
                    *asked = Some(Asked::Check(p.id.clone()));
                }
                let install = p.manual_ready && p.check.as_ref().is_some_and(|c| c.available != c.current);
                if ui.add_enabled(install, egui::Button::new(t("Update now"))).clicked() {
                    *asked = Some(Asked::AskInstall(p.id.clone()));
                }
                if ui.add_enabled(p.backup, egui::Button::new(t("Roll back"))).clicked() {
                    *asked = Some(Asked::Rollback(p.id.clone()));
                }
            });
            if !p.manual_ready && p.check.as_ref().is_some_and(|c| c.available != c.current) {
                ui.horizontal(|ui| {
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(t("A new version is ready: press Check for update to enable Update now."))
                            .color(pal().muted)
                            .size(12.0),
                    );
                });
            }
        }
        if !p.description.is_empty() {
            ui.horizontal(|ui| {
                ui.add_space(4.0);
                ui.label(RichText::new(&p.description).color(pal().muted).size(12.0));
            });
        }
        if !p.update_granted {
            ui.horizontal(|ui| {
                ui.add_space(4.0);
                ui.label(
                    RichText::new(t(
                        "A plugin allowed to update can replace its own code without further questions. Allow it only for a publisher you trust.",
                    ))
                    .color(pal().muted)
                    .size(12.0),
                );
            });
        }
    }
    if let Status::Failed(why) = &p.status {
        ui.label(RichText::new(why).color(pal().error));
    }
}

/// The window's rows ask what to do after it has drawn: switching a plugin changes the session's registry.
fn log_line(ui: &mut Ui, e: &Entry) {
    let colour = match e.level {
        Level::Info => pal().muted,
        Level::Warning | Level::Error => pal().error,
    };
    ui.label(RichText::new(format!("{}: {}", e.plugin, e.text)).color(colour).size(12.0));
}
