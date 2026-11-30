//! The plugins in the window: the folder read on a thread of its own when the window starts (so the first frame is not kept waiting for it), the
//! result put into the session's command registry on the next frame, and what the Plugins dialog asks of them (`discipline/plugins.rs`). A plugin's
//! function is a command of the session (`plugin:<plugin>:<function>`): Find lists it and runs it, and a reply with a `report` opens the report.
//! After egui's `plugins.rs`: the ribbon shows the tabs plugins declare (`plugin_tabs`, with a button for each panel), and a panel is a dialog (`discipline/pluginpanel.rs`),
//! not a docked palette. A child of `app` so it reaches the private fields.

use std::path::PathBuf;
use std::sync::mpsc::{self, TryRecvError};

use bimcraft_plugin::Plugins;

use super::App;
use crate::discipline::pluginpanel::PanelDialog;
use crate::discipline::{Discipline, report};
use crate::lang::{t, tf};

impl App {
    /// Reads the plugin folder at `folder` on a thread of its own. The window comes up at once; the plugins are put in the session's registry in
    /// a frame or two. None: no folder, no plugins.
    pub fn load_plugins_soon(&mut self, folder: Option<PathBuf>) {
        if folder.is_none() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        let spawned = std::thread::Builder::new().name("plugins".into()).spawn(move || {
            let _ = tx.send(Plugins::load_from(folder.as_deref()));
        });
        if spawned.is_ok() {
            self.plugin_job = Some(rx);
        }
    }

    /// Puts plugins in place at once, without a thread: what a test or an embedder hands the window.
    pub fn use_plugins(&mut self, plugins: Plugins) {
        self.plugin_job = None;
        self.plugin_host = plugins;
        self.plugins_changed();
    }

    /// The plugins changed (read, switched on or off, read again): their commands are put in the registry again and the ribbon's tabs are made again.
    pub(super) fn plugins_changed(&mut self) {
        self.plugin_host.register(&mut self.session);
        self.make_tabs();
    }

    /// The ribbon's tabs after the built-in ones: PyAddins', then each plugin's. A tab that went leaves the ribbon on the last one there is.
    pub(super) fn make_tabs(&mut self) {
        self.plugin_tabs = tabs_of(&self.plugin_host, &self.pyaddin_buttons);
        self.plugin_rev += 1;
        self.tab = self.tab.min((crate::tools::TOOLS.len() + self.plugin_tabs.len()).saturating_sub(1));
    }

    /// Whether the folder is still being read, so frames keep coming.
    pub fn plugins_loading(&self) -> bool {
        self.plugin_job.is_some()
    }

    /// Takes the folder's read when the thread is done. True when it was taken.
    pub fn poll_plugins(&mut self) -> bool {
        let received = match &self.plugin_job {
            Some(rx) => match rx.try_recv() {
                Ok(plugins) => Some(plugins),
                Err(TryRecvError::Disconnected) => {
                    self.plugin_job = None;
                    None
                }
                Err(TryRecvError::Empty) => None,
            },
            None => None,
        };
        match received {
            Some(plugins) => {
                self.use_plugins(plugins);
                true
            }
            None => false,
        }
    }

    /// The functions and the panels of the plugins that are loaded, as Find lists them (a panel's id is `panel:<plugin>:<panel>`).
    pub fn plugin_functions(&self) -> Vec<crate::finder::PluginFn> {
        let loaded = self.plugin_host.plugins.iter().filter(|p| p.status.is_loaded());
        let functions = loaded.flat_map(|p| {
            p.manifest.functions.iter().map(|f| crate::finder::PluginFn {
                id: bimcraft_plugin::command_id(&p.manifest.id, &f.id),
                label: f.label.clone(),
                plugin: p.manifest.name.clone(),
            })
        });
        let panels = self.plugin_host.panels().into_iter().map(|p| crate::finder::PluginFn {
            id: format!("panel:{}:{}", p.plugin, p.id),
            label: p.title,
            plugin: p.plugin_name,
        });
        functions.chain(panels).collect()
    }

    /// What a button of the ribbon's extra tabs does: an action (`action:…`), a PyAddins button (`pyaddin:…`), the panel an id of the form `panel:<plugin>:<panel>` names, or the function.
    pub fn press_plugin_button(&mut self, id: &str, label: &str) -> bool {
        if let Some(what) = id.strip_prefix("pyaddin:") {
            return self.press_pyaddin(what);
        }
        if let Some(what) = id.strip_prefix("action:") {
            return self.press_action(what);
        }
        match id.strip_prefix("panel:").and_then(|rest| rest.split_once(':')) {
            Some((plugin, panel)) => self.open_plugin_panel(plugin, panel),
            None => self.run_plugin_function(id, label),
        }
    }

    /// Opens a plugin's panel in a dialog: its `on_open` is called, and what it answers fills the widgets. False, and why in the status bar, when the
    /// plugin has no such panel (it was switched off, or the folder read again).
    pub fn open_plugin_panel(&mut self, plugin: &str, panel: &str) -> bool {
        let Some(found) = self.plugin_host.panels().into_iter().find(|p| p.plugin == plugin && p.id == panel) else {
            self.message = Some(t("The plugin's panel couldn't be shown").to_string());
            return false;
        };
        self.close_menu();
        self.dialogs.clear();
        let mut dialog = Box::new(PanelDialog::new(found));
        dialog.opened(self);
        self.dialogs.discipline = Some(super::discipline::Open { dialog, open: None });
        true
    }

    /// Runs a plugin's function as a click on it does, with no parameters: its reply's `report` is opened under the function's label. A report the
    /// dialog cannot read is refused with one line in the plugin log and opens nothing, though the call itself succeeded.
    pub fn run_plugin_function(&mut self, id: &str, label: &str) -> bool {
        let reply = match self.session.execute(id, &serde_json::json!({})) {
            Ok(reply) => reply,
            Err(why) => {
                self.message = Some(why);
                return false;
            }
        };
        self.message = Some(tf("{} ran.", &[label]));
        self.settle();
        if let Some(r) = reply.get("report") {
            match report::parts(r) {
                Ok((text, format)) => self.open_report(label.to_string(), &text, format),
                Err(why) => {
                    let plugin = id.strip_prefix("plugin:").and_then(|rest| rest.split_once(':')).map_or("plugins", |(plugin, _)| plugin);
                    self.plugin_host.note(plugin, bimcraft_plugin::Level::Warning, why);
                }
            }
        }
        true
    }
}

/// The ribbon's tabs of the loaded plugins, and the common Plugins tab with a button for each panel they declare.
pub(super) fn tabs_of(host: &Plugins, buttons: &[bimcraft_pyaddins::Button]) -> Vec<bimcraft_plugin::RibbonTab> {
    use bimcraft_plugin::{RibbonCommand, RibbonPanel, RibbonTab};
    let mut tabs = host.tabs();
    let commands: Vec<RibbonCommand> = host
        .panels()
        .into_iter()
        .map(|p| RibbonCommand { id: format!("panel:{}:{}", p.plugin, p.id), label: p.title, order: p.order })
        .collect();
    if !commands.is_empty() {
        let panel = RibbonPanel { name: t("Panels").to_string(), commands };
        match tabs.iter_mut().find(|tab| tab.name.is_none()) {
            Some(common) => common.panels.push(panel),
            None => tabs.push(RibbonTab { name: None, panels: vec![panel] }),
        }
    }
    tabs.insert(0, super::pyaddins::tab_of(buttons));
    // The action tabs come first, then PyAddins', then the plugins'.
    let mut all = super::actions::tabs();
    all.append(&mut tabs);
    all
}

#[cfg(test)]
#[path = "plugins_tests.rs"]
mod tests;
