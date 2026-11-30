//! The plugins in the window: the folder read on a thread of its own when the window starts (so the first frame is not kept waiting for it), the
//! result put into the session's command registry on the next frame, and what the Plugins dialog asks of them (`discipline/plugins.rs`). A plugin's
//! function is a command of the session (`plugin:<plugin>:<function>`): Find lists it and runs it, and a reply with a `report` opens the report.
//! After egui's `plugins.rs`; its ribbon tabs and palettes are not here. A child of `app` so it reaches the private fields.

use std::path::PathBuf;
use std::sync::mpsc::{self, TryRecvError};

use bimcraft_plugin::Plugins;

use super::App;
use crate::discipline::report;
use crate::lang::tf;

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
        self.plugin_host.register(&mut self.session);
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

    /// The functions of the plugins that are loaded, as Find lists them.
    pub fn plugin_functions(&self) -> Vec<crate::finder::PluginFn> {
        let loaded = self.plugin_host.plugins.iter().filter(|p| p.status.is_loaded());
        loaded
            .flat_map(|p| {
                p.manifest.functions.iter().map(|f| crate::finder::PluginFn {
                    id: bimcraft_plugin::command_id(&p.manifest.id, &f.id),
                    label: f.label.clone(),
                    plugin: p.manifest.name.clone(),
                })
            })
            .collect()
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

#[cfg(test)]
#[path = "plugins_tests.rs"]
mod tests;
