//! The agents' door in `App`, after egui's `BimApp` half of `control.rs`: the control port opened at the start (`--control PORT`, else
//! the port Settings keeps open) or from Settings > Agents, the requests that came in on it answered once a frame, and the `context`
//! answer from this window's own selection and open view. The threads and the file are `control.rs`, the protocol is
//! `bimcraft_core::bridge`. A child of `app` so it reaches the private handlers (`settle`).
//!
//! A request runs on the window's own session through `bridge::run`, as the Assistant's tools do, so what an agent makes is the user's
//! to see, to undo and to save. A Co-Work host's pump sends what it changed to the guests, and a guest's read-only copy refuses it
//! (`cowork/tests.rs` names this way and the other, and fails on any other).

use std::ffi::OsString;
use std::io::Write;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::Ordering;

use bimcraft_core::bridge::{self, Access, Request};
use bimcraft_core::model::Element;
use rune::{TextEdit, Waker};
use serde_json::{Value, json};

use super::App;
use super::updater::Banner;
use crate::control::{self, Asked, Control, PER_FRAME, kept};
use crate::lang::{t, tf};
use crate::views::{self, ViewKind};

/// How long, seconds, before the window looks again at requests it held back.
const HELD: f64 = 0.25;

impl App {
    /// The desktop's start (`AppSpec::setup`, which has the waker): the port as this process's arguments and Settings ask for it, and
    /// the bridge file beside the favorites. The arguments are the ones Rune did not take, as `lib.rs`'s `start` reads them for the
    /// project (and as the entry's parser reads `--control`).
    pub fn control_from_process(&mut self, wake: Waker) {
        // A scripted run (`--snap`, `--script`) is no window an agent could work on, and would write the bridge file of a real one over.
        if rune::is_headless() {
            return;
        }
        let args: Vec<OsString> = rune::extra_args().iter().map(OsString::from).collect();
        self.control_setup(wake, &args, bridge::entry_path());
    }

    /// Gives the window its waker and its bridge `file`, reads what Settings kept, and opens the port `args` name (`--control PORT`), else
    /// the one Settings keeps open. What stopped it is said in the status bar.
    pub fn control_setup(&mut self, wake: Waker, args: &[OsString], file: Option<PathBuf>) {
        self.agents.waker = wake;
        self.agents.file = file;
        if let Some(path) = self.prefs.path.as_deref() {
            self.agents.kept = kept::load(path);
        }
        self.agents.port_edit = TextEdit::new(self.agents.kept.port.to_string());
        match control::port_in(args) {
            Ok(Some(port)) => match self.open_control_on(port) {
                Ok(()) => {
                    let port = self.agents.control.as_ref().map_or(port, |c| c.entry.port).to_string();
                    // For whoever started the window from a terminal, which is where `--control` is typed.
                    let _ = writeln!(std::io::stderr(), "bimcraft: an agent can work on this project: bimcraft-cli mcp --connect {port}");
                    self.message = Some(tf("An agent can work on this project: bimcraft-cli mcp --connect {}", &[&port]));
                }
                Err(why) => self.message = Some(why),
            },
            Ok(None) => {
                if let Err(why) = self.listen_as_kept() {
                    self.message = Some(why);
                }
            }
            Err(why) => self.message = Some(why),
        }
    }

    /// Opens the port Settings keeps, when they keep it open and none is: at the start, after `--control` has had its say. The error says
    /// why it could not.
    pub fn listen_as_kept(&mut self) -> Result<(), String> {
        if !self.agents.kept.listen || self.agents.control.is_some() {
            return Ok(());
        }
        self.open_control();
        self.agents.failed.clone().map_or(Ok(()), Err)
    }

    /// Settings' box: lets agents work on this project, or stops them. Kept in the settings, so the window does it again at its next start.
    pub fn set_agents(&mut self, on: bool) {
        self.agents.kept.listen = on;
        if on {
            self.open_control();
        } else {
            (self.agents.control, self.agents.failed) = (None, None);
        }
        self.save_agents();
    }

    /// Settings' box: agents may edit the project, or only read it. It takes effect for the next request, and is kept.
    pub fn set_agents_edit(&mut self, on: bool) {
        self.agents.kept.edit = on;
        self.save_agents();
    }

    /// The Port box was typed into and left, or Enter was pressed in it: a port is kept (and an open port moves to it), anything else
    /// is put back as it was.
    pub fn agents_port_typed(&mut self) {
        match self.agents.port_edit.text.trim().parse::<u16>() {
            Ok(port) if port != self.agents.kept.port => {
                self.agents.kept.port = port;
                self.save_agents();
                // An open port moves to it, unless it is 0 (any port, which the open one is).
                if self.agents.control.as_ref().is_some_and(|c| port != 0 && c.entry.port != port) {
                    self.open_control();
                }
            }
            Ok(_) => {}
            Err(_) => self.agents.port_edit = TextEdit::new(self.agents.kept.port.to_string()),
        }
    }

    /// The window is going: the port closes, its agents are hung up on and its bridge file goes. Rune ends a process with no destructors,
    /// so the window says so (`ui::control::on_quit`) rather than leaving it to `Drop`.
    pub fn control_close(&mut self) {
        self.agents.control = None;
    }

    /// The status bar's port: shows Settings, where the agents' rows are.
    pub fn open_agents_settings(&mut self) {
        if self.dialogs.settings.is_none() {
            self.toggle_settings();
        }
    }

    /// What the port is doing, as the status bar and Settings say it: off, listening on its port, or how many agents are connected, and
    /// read-only when agents may not edit.
    pub fn agents_state(&self) -> String {
        let Some(control) = &self.agents.control else { return t("Agents: off").to_string() };
        let (n, port) = (control.agents(), control.entry.port.to_string());
        match (n, self.agents.kept.edit) {
            (0, true) => tf("Agents: port {}", &[&port]),
            (0, false) => tf("Agents: port {}, read-only", &[&port]),
            (n, true) => tf("Agents: {} connected", &[&n.to_string()]),
            (n, false) => tf("Agents: {} connected, read-only", &[&n.to_string()]),
        }
    }

    /// Opens the port on the one Settings keeps, in place of one that is open; what stopped it is kept in `agents.failed`.
    fn open_control(&mut self) {
        let _ = self.open_control_on(self.agents.kept.port);
    }

    /// Opens the port on `port` (0: any that is free). An open one is replaced only once this has bound, and its bridge file with it.
    fn open_control_on(&mut self, port: u16) -> Result<(), String> {
        match Control::start(port, self.agents.file.clone(), Arc::clone(&self.agents.waker)) {
            Ok(control) => {
                (self.agents.control, self.agents.failed) = (Some(control), None);
                Ok(())
            }
            Err(e) => {
                let why = tf("Couldn't listen on port {} for agents: {}", &[&port.to_string(), &e.to_string()]);
                self.agents.failed = Some(why.clone());
                Err(why)
            }
        }
    }

    /// Writes what Settings keeps of the agents, when there is a file; a refusal is said in the Settings dialog, else in the status bar.
    fn save_agents(&mut self) {
        let Some(path) = self.prefs.path.clone() else { return };
        if let Err(why) = kept::save(&path, self.agents.kept) {
            let said = tf("Couldn't save the setting: {}", &[&why]);
            match self.dialogs.settings.as_mut() {
                Some(d) => d.error = Some(said),
                None => self.message = Some(said),
            }
        }
    }

    /// Whether the window answers no request now: an update is being put in place, and the project is about to be replaced by the new
    /// version's start, or a Revit file is being read to replace the project.
    fn control_paused(&self) -> bool {
        matches!(self.updater_banner(), Some(Banner::Installing { .. })) || self.importing()
    }

    /// Once a frame, from `ui::poll`: what agents asked of the project since the last frame is done, as a command from a button is, and
    /// answered, up to [`PER_FRAME`] of them. A request nobody waits for any more is not done. Whether anything changed on screen (a
    /// request answered, an agent come or gone); the second answer is when the window must come back at the latest (none: nothing waits).
    pub fn control_pump(&mut self) -> (bool, Option<f64>) {
        let Some(control) = &self.agents.control else { return (false, None) };
        // How many agents are connected is on screen: it draws again when that changes.
        let count = control.agents();
        let counted = std::mem::replace(&mut self.agents.seen, count) != count;
        if self.control_paused() {
            return (counted, Some(HELD));
        }
        let asked = control.take(PER_FRAME);
        let access = if self.agents.kept.edit { Access::Edit } else { Access::Read };
        let (more, mut answered, mut stale) = (asked.len() == PER_FRAME, false, false);
        for Asked { request, reply, abandoned } in asked {
            if abandoned.load(Ordering::SeqCst) {
                continue;
            }
            let result = if matches!(request, Request::Context) {
                // What the window shows is what the requests before this one left.
                if std::mem::take(&mut stale) {
                    self.settle();
                }
                self.desktop_context()
            } else {
                let before = Arc::clone(&self.session.model);
                let result = bridge::run(&mut self.session, &request, access);
                stale |= !Arc::ptr_eq(&before, &self.session.model);
                result
            };
            answered = true;
            let _ = reply.send(bridge::reply(result));
        }
        // The views and panels are made again once for all that changed the project.
        if stale {
            self.settle();
        }
        (counted || answered, more.then_some(0.0))
    }

    /// What the user has at hand, read now: the project's name, what is selected (an element the model no longer has is left out, even
    /// before the next tidy) and the view on screen. It is no command and no undo step, and the same whatever agents may edit.
    fn desktop_context(&self) -> Result<Value, String> {
        let m = &self.session.model;
        let selection: Vec<Value> = self
            .selection
            .iter()
            .filter_map(|id| m.elements.get(*id).map(|e| json!({"id": id, "guid": m.guid(*id), "category": e.category()})))
            .collect();
        Ok(json!({"project": m.name, "selection": selection, "active_view": self.active_view()}))
    }

    /// The view on screen as an agent is told of it: its kind, name and element (none for a view that is none yet). Null where the model
    /// has not the view, and `family` while a family document has the window.
    fn active_view(&self) -> Value {
        if let Some(doc) = self.families.active_doc() {
            return json!({"kind": "family", "name": doc.name(), "id": null, "guid": null});
        }
        let (m, kind) = (&self.session.model, self.view);
        let name = match kind {
            ViewKind::Nothing => return Value::Null,
            _ if !views::exists(m, kind) => return Value::Null,
            ViewKind::Plan(_) => "plan",
            ViewKind::Ceiling(_) => "ceiling",
            ViewKind::Section(id) if matches!(m.elements.get(id), Some(Element::Elevation(_))) => "elevation",
            ViewKind::Section(_) => "section",
            ViewKind::View3D(_) => "3d",
            ViewKind::Sheet(_) => "sheet",
            ViewKind::Schedule(_) | ViewKind::Table(_) => "schedule",
        };
        // A ceiling plan is no element of its own: it is its level's (or plan view's) id.
        let id = match kind {
            ViewKind::Ceiling(id) => Some(id),
            other => views::element_id(m, other),
        };
        json!({"kind": name, "name": views::name(m, kind), "id": id, "guid": id.map(|id| m.guid(id))})
    }
}

#[cfg(test)]
mod tests;
