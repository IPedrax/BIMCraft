//! The Plugins dialog (egui's Manage > Plugins): what the plugin folder holds, what was loaded, switched off or failed and why, the file access
//! each plugin asks for and the user allows or takes back, the plugin log, and a Refresh that reads the folder again without a restart. A plugin
//! is a folder with `plugin.json` and its WASM module; BIMCraft runs its functions in a sandbox, through commands (`bimcraft_plugin`), which Find lists
//! and runs. Plugin names, labels and log lines are the plugins' own data and are not translated; the words around them are.

use bimcraft_plugin::{Broken, Entry, Level, Plugin, Plugins, Status};
use rune::TextEdit;

use super::{Cell, Discipline, Foot, Host, Outcome, Section};
use crate::lang::{t, tf};

/// The most lines of the log the dialog shows.
const SHOWN: usize = 200;

/// What the dialog needs of a plugin, copied out of it so the list draws without the host.
struct Row {
    id: String,
    name: String,
    version: String,
    author: String,
    description: String,
    status: Status,
    functions: usize,
    /// The titles of the palettes the plugin declares.
    panels: Vec<String>,
    /// Whether the manifest asks to reach files, and whether the user allowed it.
    asks_files: bool,
    files_granted: bool,
}

impl Row {
    fn of(p: &Plugin, granted: bool) -> Row {
        Row {
            id: p.manifest.id.clone(),
            name: p.manifest.name.clone(),
            version: p.manifest.version.clone(),
            author: p.manifest.author.clone(),
            description: p.manifest.description.clone(),
            status: p.status.clone(),
            functions: p.manifest.functions.len(),
            panels: p.manifest.panels.iter().map(|panel| format!("{} ({})", panel.title, panel.id)).collect(),
            asks_files: p.manifest.asks_for_files(),
            files_granted: granted,
        }
    }
}

/// The dialog: the folder as it was when it was last read, and the log.
#[derive(Default)]
pub struct PluginsDialog {
    folder: String,
    rows: Vec<Row>,
    broken: Vec<Broken>,
    log: Vec<Entry>,
    error: Option<String>,
}

impl PluginsDialog {
    pub fn new() -> PluginsDialog {
        PluginsDialog::default()
    }

    /// What the host's plugins are now.
    fn look(&mut self, plugins: &Plugins) {
        self.folder = plugins.folder.as_ref().map_or_else(|| t("None").to_string(), |f| f.display().to_string());
        self.rows = plugins.plugins.iter().map(|p| Row::of(p, plugins.permission_granted(&p.manifest.id, "files"))).collect();
        self.broken = plugins.broken.clone();
        self.log = plugins.log();
    }
}

impl Discipline for PluginsDialog {
    fn title(&self) -> String {
        t("Plugins").to_string()
    }

    fn width(&self) -> f32 {
        760.0
    }

    fn opened(&mut self, host: &mut dyn Host) {
        self.look(host.plugins());
    }

    fn sections(&self) -> Vec<Section> {
        let mut out = vec![Section::new(
            t("A plugin is a folder with plugin.json and its module; BIMCraft runs its functions in a sandbox, through commands."),
            vec![vec![Cell::head(t("Folder"), 80.0), Cell::text(self.folder.clone(), 620.0)]],
        )];
        if self.rows.is_empty() && self.broken.is_empty() {
            out.push(Section::new(t("No plugins in the folder."), Vec::new()));
        }
        for (i, r) in self.rows.iter().enumerate() {
            let author = if r.author.is_empty() { String::new() } else { format!(" \u{b7} {}", r.author) };
            let count = if r.functions == 1 { t("1 function").to_string() } else { tf("{} functions", &[&r.functions.to_string()]) };
            let state = match &r.status {
                Status::Loaded => t("Loaded"),
                Status::Disabled => t("Disabled"),
                Status::Failed(_) => t("Error"),
            };
            let (action, label) = if r.status.is_loaded() { ("disable", t("Disable")) } else { ("enable", t("Enable")) };
            let mut rows = vec![vec![
                Cell::text(format!("{}{author} \u{b7} {count} \u{b7} {state}", r.id), 560.0),
                Cell::button(action, i, label, true),
            ]];
            if !r.panels.is_empty() {
                rows.push(vec![Cell::text(tf("Panels: {}", &[&r.panels.join(", ")]), 700.0)]);
            }
            if r.asks_files {
                // The manifest's request, which only the user can answer: the plugin's own description says why it wants it.
                let label = if r.files_granted { t("Revoke file access") } else { t("Allow file access") };
                let said = if r.files_granted { t("Allowed") } else { t("Not allowed") };
                rows.push(vec![
                    Cell::head(t("File access"), 100.0),
                    Cell::button("permit", i, label, r.status.is_loaded()),
                    Cell::text(said, 120.0),
                ]);
                rows.push(vec![Cell::text(
                    t("This plugin asks to read and write files on your computer. Its commands reach the disk only while you allow it."),
                    700.0,
                )]);
                if !r.description.is_empty() {
                    rows.push(vec![Cell::text(r.description.clone(), 700.0)]);
                }
            }
            if let Status::Failed(why) = &r.status {
                rows.push(vec![Cell::text(why.clone(), 700.0)]);
            }
            out.push(Section::new(format!("{} {}", r.name, r.version), rows));
        }
        for b in &self.broken {
            out.push(Section::new(b.name.clone(), vec![vec![Cell::text(tf("Couldn't be read: {}", &[b.reason.as_str()]), 700.0)]]));
        }
        let skip = self.log.len().saturating_sub(SHOWN);
        let lines: Vec<Vec<Cell>> = self
            .log
            .iter()
            .skip(skip)
            .map(|e| {
                let mark = if e.level == Level::Info { "" } else { "! " };
                vec![Cell::text(format!("{mark}{}: {}", e.plugin, e.text), 700.0)]
            })
            .collect();
        out.push(Section::new(t("Log"), if lines.is_empty() { vec![vec![Cell::text(t("Nothing yet."), 700.0)]] } else { lines }));
        out
    }

    fn edit(&self, _i: usize) -> Option<&TextEdit> {
        None
    }

    fn edit_mut(&mut self, _i: usize) -> Option<&mut TextEdit> {
        None
    }

    fn press(&mut self, action: &str, arg: usize, host: &mut dyn Host) -> Outcome {
        self.error = None;
        let id = self.rows.get(arg).map(|r| r.id.clone());
        match (action, id) {
            ("enable", Some(id)) => self.error = host.plugins_set_enabled(&id, true).err(),
            ("disable", Some(id)) => self.error = host.plugins_set_enabled(&id, false).err(),
            ("permit", Some(id)) => {
                let granted = self.rows.get(arg).is_some_and(|r| r.files_granted);
                match host.plugins_permit(&id, "files", !granted) {
                    Ok(()) => host
                        .say(t(if granted { "The plugin may no longer use files." } else { "The plugin may now use files." }).to_string()),
                    Err(why) => self.error = Some(why),
                }
            }
            ("refresh", _) => {
                host.plugins_refresh();
                host.say(t("The plugin folder was read again.").to_string());
            }
            ("close", _) => return Outcome::Close,
            _ => {}
        }
        self.look(host.plugins());
        Outcome::Keep
    }

    fn foot(&self) -> Vec<Foot> {
        vec![Foot::new("refresh", t("Refresh"), false), Foot::new("close", t("Close"), true)]
    }

    fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }
}

#[cfg(test)]
mod tests;
