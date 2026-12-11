//! Co-Work in `App`, after egui's `cowork.rs`: the dialog's handlers (host this project, join another, leave, kick), the session pumped once
//! a frame from `ui::poll`, a guest's commands sent to the host through `exec`, where this window is told to the others (`cowork_presence`)
//! and followed, and the session as it goes on when the project in the window is replaced. The session itself is `bimcraft_cowork::live`;
//! a window that is in none costs nothing here. A child of `app` so it reaches the private handlers. Asking to join and handing the session
//! over are `cowork/door.rs`.

use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::Arc;
use std::sync::mpsc::channel;

use bimcraft_core::cowork::{Look, MAX_SELECTION, Presence};
use bimcraft_core::engine;
use bimcraft_core::ids::Id;
use bimcraft_core::render::Rgb;
use bimcraft_core::view3d::Camera;
use bimcraft_cowork::live::{Happened, Hosting, Joined, VERSION};
use bimcraft_cowork::{Code, DISCOVERY_PORT, HostConfig, Timing, discover};
use serde_json::Value;

use super::App;
use crate::cowork::{
    FLASH, GUEST, LISTEN_MS, LOOK_EVERY, Live, PRESENT_EVERY, Shown, address, colour, look_up, on_screen, others_of, view_of,
};
use crate::lang::{t, tf};
use crate::views::ViewKind;

mod ai;
mod door;

impl App {
    /// The one way a command reaches the project: a guest's go to the host, which runs them as the guest's and sends back what they changed;
    /// everyone else's run here. (`cowork/tests.rs` reads this window's sources and fails on any other `session.execute`.)
    pub(super) fn exec(&mut self, name: &str, params: &Value) -> Result<Value, String> {
        // What replaces the project is the window's own, whoever it is: a guest who opens a file leaves the session and the file is theirs.
        if engine::REPLACES.contains(&name) && self.cowork_guest() {
            self.session.read_only = None;
            let replaced = self.session.execute(name, params);
            if replaced.is_err() {
                self.session.read_only = Some(GUEST);
            }
            return replaced;
        }
        match &mut self.cowork.live {
            Some(Live::Guest(j)) => j.exec(&mut self.session, name, params),
            _ => self.session.execute(name, params),
        }
    }

    /// Several commands as one undo step, which a guest asks of the host in one message.
    pub(super) fn exec_batch(&mut self, label: &str, commands: &[(&str, Value)]) -> Result<Vec<Value>, String> {
        match &mut self.cowork.live {
            Some(Live::Guest(j)) => j.batch(&mut self.session, label, commands),
            _ => self.session.transaction(label, |s| commands.iter().map(|(name, params)| s.execute(name, params)).collect()),
        }
    }

    /// A script run as one undo step: a guest's goes to the host (its dry run there first), as the window's own does.
    pub(super) fn exec_script(&mut self, text: &str) -> Result<Vec<Value>, String> {
        match &mut self.cowork.live {
            Some(Live::Guest(j)) => j.script(&mut self.session, text),
            _ => self.session.script_atomic(text),
        }
    }

    /// Whether this window is a guest in a session: its project is the host's, read-only here.
    pub fn cowork_guest(&self) -> bool {
        matches!(self.cowork.live, Some(Live::Guest(_)))
    }

    /// Whether the project has had edits since it came into the window (this window has no flag for what is saved).
    pub(super) fn cowork_changed(&self) -> bool {
        self.cowork_steps() > self.cowork.baseline
    }

    /// The project as it is now is the one that came in: what Join compares the history with.
    pub(super) fn cowork_unchanged(&mut self) {
        self.cowork.baseline = self.cowork_steps();
    }

    /// The steps of the history that are edits the user would lose: a camera view's camera written back as it was navigated
    /// (`orbit_camera_settle`, the `camera` command, whose step is named Camera) is the view's own and not one of them.
    fn cowork_steps(&self) -> usize {
        self.session.history().iter().filter(|label| **label != "Camera").count()
    }

    /// Collaborate > Co-Work (CW and Find): opens the dialog.
    pub fn cowork_open(&mut self) {
        self.close_menu();
        self.dialogs.clear();
        self.dialogs.cowork = true;
    }

    /// The window gave the threads a way to wake it: what they call when something has come in.
    pub fn cowork_wake_with(&mut self, wake: bimcraft_cowork::Wake) {
        self.cowork.waker = wake;
    }

    /// Start Co-Work: hosts this project; the dialog says why it could not.
    pub fn cowork_start(&mut self) {
        self.cowork.error = self.cowork_start_hosting().err();
    }

    /// A session of the list is picked: its address goes in the box (and the code, to be typed, is the host's to give).
    pub fn cowork_pick(&mut self, i: usize) {
        if let Some(f) = self.cowork.found.get(i) {
            self.cowork.address = rune::TextEdit::new(f.addr.to_string());
        }
    }

    /// The window turns discovery on (it is off in a test, which never touches the network).
    pub fn cowork_discover(&mut self, on: bool) {
        self.cowork.discover = on;
    }

    /// The names the dialog's boxes hold, kept for the next host or join.
    fn cowork_name(&mut self) -> String {
        let typed: String = self.cowork.name.text.trim().chars().take(bimcraft_cowork::MAX_NAME).collect();
        self.cowork.prefs.name = typed.clone();
        typed
    }

    /// Hosts the window's project, as the dialog's settings say.
    pub fn cowork_start_hosting(&mut self) -> Result<(), String> {
        if self.cowork.joining.is_some() {
            return Err(t("A join is under way: wait for it").to_string());
        }
        let name = self.cowork_name();
        let p = self.cowork.prefs.clone();
        let ip: IpAddr = p.addr.parse().map_err(|_| tf("{} is no address to listen on", &[&p.addr]))?;
        let name = if name.is_empty() { t("Host").to_string() } else { name };
        let config = HostConfig {
            addr: SocketAddr::new(ip, p.port),
            version: VERSION.into(),
            name,
            project: self.session.model.name.clone(),
            discovery: p.visible.then_some(DISCOVERY_PORT).filter(|_| self.cowork.discover),
            timing: Timing::default(),
            wake: Arc::clone(&self.cowork.waker),
        };
        let mut hosting = Hosting::start(config, &mut self.session)
            .map_err(|e| tf("Couldn't listen on port {}: {}", &[&p.port.to_string(), &e.to_string()]))?;
        hosting.edit = p.edit;
        hosting.host().set_knocks(p.knocks);
        self.cowork.live = Some(Live::Host(hosting));
        Ok(())
    }

    /// Joins as the dialog says, on a thread: the handshake and the project take a moment. A project with edits in it is not put aside by it
    /// (this window has no flag for what is saved, so a step made since the project came in is taken for a change).
    pub fn cowork_join(&mut self) {
        if self.cowork_changed() {
            self.cowork.error = Some(
                t("This project has changes: save it and open the file again before joining, as joining puts the host's project in this window")
                    .to_string(),
            );
            return;
        }
        self.cowork_join_now();
    }

    /// Joins as the dialog says, whatever is in the window: a session that moved replaces its copy with the new host's.
    pub(super) fn cowork_join_now(&mut self) {
        if self.cowork.joining.is_some() || self.cowork.live.is_some() {
            return;
        }
        let code = match Code::parse(&self.cowork.code.text) {
            Ok(c) => c,
            Err(e) => return self.cowork.error = Some(e),
        };
        let at = match address(&self.cowork.address.text, &code, &self.cowork.found) {
            Ok(a) => a,
            Err(e) => return self.cowork.error = Some(e),
        };
        let typed = self.cowork.address.text.trim().to_string();
        // Made here: the interface's language is this thread's.
        let unknown = tf(
            "Couldn't find {}: type an IP address or a name, with a port after a colon if it isn't {}",
            &[&typed, &bimcraft_cowork::PORT.to_string()],
        );
        let name = self.cowork_name();
        let wake = Arc::clone(&self.cowork.waker);
        let (tx, rx) = channel();
        let started = std::thread::Builder::new().name("cowork-join".into()).spawn(move || {
            let woken = Arc::clone(&wake);
            let joined = at.or_else(|| look_up(&typed)).ok_or(unknown).and_then(|addr| Joined::join(addr, &code, &name, woken));
            let _ = tx.send(joined);
            wake();
        });
        match started {
            Ok(_) => (self.cowork.joining, self.cowork.error) = (Some(rx), None),
            Err(e) => self.cowork.error = Some(e.to_string()),
        }
    }

    /// The host asks a guest to go.
    pub fn cowork_kick(&mut self, peer: u32) {
        if let Some(Live::Host(h)) = &self.cowork.live {
            h.kick(peer, &tf("{} asked you to leave", &[h.name()]));
        }
    }

    /// End Session (a host's) and Leave (a guest's): the project stays, read-only for a guest, to save as a file of its own.
    pub fn cowork_end(&mut self) {
        match self.cowork.live.take() {
            Some(Live::Host(h)) => {
                let why = tf("{} ended the session", &[h.name()]);
                h.end(&mut self.session, &why);
                self.message = Some(t("The Co-Work session is over").to_string());
            }
            Some(Live::Guest(_)) => {
                self.message =
                    Some(t("You left the session. The project stays read-only here: save it as a file of your own to go on").to_string());
            }
            None => {}
        }
        self.cowork_forget();
    }

    /// What belongs to a session that is over.
    fn cowork_forget(&mut self) {
        (self.cowork.following, self.cowork.followed, self.cowork.said, self.cowork.sent) = (None, None, None, None);
        self.cowork.knocks.clear();
        self.cowork.flashes.clear();
        self.cowork.moving = None;
        // The chat of a session over is gone with it: the host's own stays in its panel.
        self.cowork.ai = Default::default();
    }

    /// The Guests may edit box of a host: the session and what the dialog keeps for the next one.
    pub fn cowork_set_edit(&mut self, on: bool) {
        self.cowork.prefs.edit = on;
        if let Some(Live::Host(h)) = &mut self.cowork.live {
            h.edit = on;
        }
    }

    /// The Others may ask to join box of a host.
    pub fn cowork_set_knocks(&mut self, on: bool) {
        self.cowork.prefs.knocks = on;
        if let Some(Live::Host(h)) = &self.cowork.live {
            h.host().set_knocks(on);
        }
    }

    /// Whose view this window follows, or none: a second press on the same badge stops it.
    pub fn cowork_toggle_follow(&mut self, id: u32) {
        self.cowork.following = if self.cowork.following == Some(id) { None } else { Some(id) };
        self.cowork.followed = None;
    }

    /// Once a frame, from `ui::poll`: what the dialog's threads answered, the session's news, where this window is, who is followed. True
    /// when something on screen changed; the second answer is when the window must come back at the latest (none: nothing is waiting).
    pub fn cowork_pump(&mut self) -> (bool, Option<f64>) {
        let (mut changed, mut due) = self.cowork_threads();
        if self.cowork.live.is_none() {
            changed |= self.cowork_tint();
            return (changed, due);
        }
        let before = Arc::clone(&self.session.model);
        let said = match &mut self.cowork.live {
            Some(Live::Host(h)) => h.pump(&mut self.session),
            Some(Live::Guest(j)) => j.pump(&mut self.session),
            None => Vec::new(),
        };
        // What came in may have changed the project: the views and panels are made again.
        if !Arc::ptr_eq(&before, &self.session.model) {
            self.settle();
            changed = true;
        }
        changed |= !said.is_empty();
        for happened in said {
            if self.cowork_happened(happened) {
                break;
            }
        }
        let now = self.now;
        self.cowork.flashes.retain(|(at, ..)| now - at < FLASH);
        if !self.cowork.flashes.is_empty() {
            due = soonest(due, 0.1);
        }
        if self.cowork.live.is_none() {
            self.cowork_forget();
            changed |= self.cowork_tint();
            return (changed, due);
        }
        changed |= self.cowork_tint();
        due = soonest(due, self.cowork_present());
        changed |= self.cowork_follow();
        due = soonest(due, self.cowork_chat_pump());
        (changed, due)
    }

    /// The Join list's asking of the network and a join under way, which run on threads and answer to the channels `State` holds.
    fn cowork_threads(&mut self) -> (bool, Option<f64>) {
        let mut changed = false;
        if let Some(found) = self.cowork.looking.as_ref().and_then(|r| r.try_recv().ok()) {
            (self.cowork.found, self.cowork.looking) = (found, None);
            changed = true;
        }
        if let Some(digits) = self.cowork.digits.as_ref().and_then(|r| r.try_recv().ok()) {
            self.cowork.shown = Some(digits);
            changed = true;
        }
        if let Some(joined) = self.cowork.joining.as_ref().and_then(|r| r.try_recv().ok()) {
            self.cowork.joining = None;
            self.cowork.digits = None;
            self.cowork.shown = None;
            changed = true;
            match joined {
                // A session begun meanwhile is not replaced by the answer of one that was asked for before it.
                Ok(_) if self.cowork.live.is_some() => {}
                Ok((joined, model)) => {
                    let host = joined.host().to_string();
                    self.session.reset(model, None);
                    self.session.read_only = Some(GUEST);
                    self.cowork.live = Some(Live::Guest(joined));
                    // The host's project is what the window has: framed afresh, nothing of the last one's picked, selected, hidden for now or
                    // asked of the Assistant. The guest's session is kept: its project is the model's uid, which `cowork_replaced` compares.
                    self.forget_old_project();
                    self.settle();
                    self.message = Some(tf("You joined {}'s session", &[&host]));
                    self.dialogs.cowork = false;
                }
                Err(e) => self.cowork.error = Some(e),
            }
        }
        // The list asks again every few seconds while the dialog is open and the window is in no session.
        let mut due = None;
        if self.dialogs.cowork && self.cowork.live.is_none() && self.cowork.discover {
            let wait = self.cowork.looked.map_or(0.0, |at| (at + LOOK_EVERY - self.now).max(0.0));
            if self.cowork.looking.is_none() && wait <= 0.0 && self.cowork_look() {
                self.cowork.looked = Some(self.now);
            }
            due = Some(if self.cowork.looking.is_some() { 0.2 } else { wait.max(0.05) });
        }
        if self.cowork.joining.is_some() {
            due = soonest(due, 0.2);
        }
        (changed, due)
    }

    /// Asks the LAN who hosts, on a thread: the answers come back through `looking`.
    fn cowork_look(&mut self) -> bool {
        let (tx, rx) = channel();
        let wake = Arc::clone(&self.cowork.waker);
        let targets = [SocketAddr::from((Ipv4Addr::BROADCAST, DISCOVERY_PORT)), SocketAddr::from((Ipv4Addr::LOCALHOST, DISCOVERY_PORT))];
        let asked = std::thread::Builder::new().name("cowork-look".into()).spawn(move || {
            let _ = tx.send(discover(&targets, std::time::Duration::from_millis(LISTEN_MS)));
            wake();
        });
        let started = asked.is_ok();
        if started {
            self.cowork.looking = Some(rx);
        }
        started
    }

    /// One thing the session says. True when the session is over for this window and what else it said is no news.
    fn cowork_happened(&mut self, happened: Happened) -> bool {
        let now = self.now;
        let text = match happened {
            Happened::Joined(name) => tf("{} joined the session", &[&name]),
            Happened::Left(name, why) => tf("{} left the session: {}", &[&name, &why]),
            Happened::Failed(why) => why,
            Happened::Rejoined(name) if matches!(self.cowork.live, Some(Live::Host(_))) => tf("{} came back to the session", &[&name]),
            Happened::Rejoined(host) => tf("Back in {}'s session", &[&host]),
            Happened::Rejoining(why) => tf("The line to the host broke ({}): coming back…", &[&why]),
            Happened::Receiving { done, total } => {
                let mb = |b: u64| format!("{:.1}", b as f64 / 1_048_576.0);
                tf("Receiving from the host: {} of {} MB", &[&mb(done), &mb(total)])
            }
            Happened::Edited(by, ids) => {
                let colour = others_of(&self.cowork.live).and_then(|o| o.get(&by)).map_or(0, |o| o.colour);
                self.cowork.flashes.push((now, colour, ids));
                return false;
            }
            Happened::ChatSay { peer, name, text, files } => {
                let taken = match bimcraft_assistant::wire::files_from(&files) {
                    Some(files) => self.cowork_chat_on_host(peer, &name, &text, files),
                    None => Err(t("The files with that message weren't ones the assistant takes").to_string()),
                };
                if let (Err(why), Some(Live::Host(h))) = (taken, &self.cowork.live) {
                    h.refuse(peer, &why);
                }
                return false;
            }
            Happened::ChatStop(name) => {
                self.cowork_chat_stopped(&name);
                return false;
            }
            Happened::Chat(state) => {
                self.cowork_chat_happened(&state);
                return false;
            }
            Happened::AiRequest { reference, own, provider, model, history } => {
                self.cowork_lend_for(reference, own, &provider, model, history);
                return false;
            }
            Happened::Knock { knock, name, digits } => {
                self.cowork.knocks.push((knock, name, digits));
                return false;
            }
            Happened::KnockGone(knock) => {
                self.cowork.knocks.retain(|(k, ..)| *k != knock);
                return false;
            }
            Happened::HandOver(chat) => {
                self.cowork_take_over(&chat);
                return false;
            }
            Happened::HandedOver(name) => {
                self.cowork_handed_over(&name);
                return true;
            }
            Happened::Moved { host, addr, code } => {
                self.cowork.moving = Some((host, addr, code));
                return false;
            }
            Happened::Over(_) if self.cowork.moving.is_some() => {
                self.cowork.live = None;
                self.cowork_move_to_new_host();
                return false;
            }
            Happened::Over(why) => {
                self.cowork.live = None;
                tf("The Co-Work session is over: {}. The project stays read-only here: save it as a file of your own to go on", &[&why])
            }
        };
        self.message = Some(text);
        false
    }

    /// After the assistant's turn was taken in this frame: a host sends the chat as it is now, and does not wait for the next pump.
    pub fn cowork_chat_flush(&mut self) {
        if matches!(self.cowork.live, Some(Live::Host(_))) {
            self.cowork_chat_pump();
        }
    }

    /// Whether Co-Work asks something of the user in a window of its own over whatever is open: someone asks to join, or a guest's key is
    /// asked for.
    pub fn cowork_asking(&self) -> bool {
        self.cowork_knocking() || self.cowork_lending()
    }

    /// Whether someone asks to join: a window of its own over whatever is open.
    pub fn cowork_knocking(&self) -> bool {
        !self.cowork.knocks.is_empty() && matches!(self.cowork.live, Some(Live::Host(_)))
    }

    /// The pointer over the plan or the section shown, as a model point or a point of the drawing, for the others to see; none when it leaves.
    pub(super) fn cowork_pointer(&mut self, at: Option<(f32, f32)>) {
        if self.cowork.live.is_none() {
            self.cowork.pointer = None;
            return;
        }
        self.cowork.pointer = at.and_then(|p| match self.view {
            ViewKind::Plan(k) | ViewKind::Ceiling(k) => Some((k, self.camera.view(self.size.0, self.size.1).mm(p))),
            ViewKind::Section(k) => Some((k, self.cut.camera.view(self.cut.size.0, self.cut.size.1).mm(p))),
            _ => None,
        });
    }

    /// What the others have selected or just changed, in each one's colour: tinted in the pictures made on threads, which are asked for
    /// again when it changed. True when it did.
    fn cowork_tint(&mut self) -> bool {
        let mut tints: Vec<(Id, Rgb)> = Vec::new();
        if let Some(others) = others_of(&self.cowork.live) {
            let m = &self.session.model;
            let here = on_screen(m, self.view);
            let marks = here.map(|h| crate::cowork::marks(others, m, &h, &self.cowork.flashes));
            tints = marks.into_iter().flat_map(|m| m.lit).map(|(id, c)| (id, colour(c))).collect();
            tints.sort_by_key(|(id, _)| *id);
        }
        if tints == self.cowork.tinted {
            return false;
        }
        self.cowork.tinted = tints;
        self.ask_orbit();
        self.ask_section();
        true
    }

    /// The view on screen, where the pointer is on its drawing, the plan's zoom, the 3D camera and the selection: what the others see of this
    /// window.
    pub fn cowork_presence(&self) -> Presence {
        let m = &self.session.model;
        let plan = matches!(self.view, ViewKind::Plan(_) | ViewKind::Ceiling(_));
        // The pointer is in the drawing of the view it is over: a plan's model point, a section's or a sheet's own.
        let drawn = match self.view {
            ViewKind::Plan(k) | ViewKind::Ceiling(k) | ViewKind::Section(k) | ViewKind::Sheet(k) => Some(k),
            _ => None,
        };
        Presence {
            view: on_screen(m, self.view),
            cursor: self.cowork.pointer.filter(|(k, _)| Some(*k) == drawn).map(|(_, p)| p),
            zoom: plan.then_some((self.camera.cx, self.camera.cy, self.camera.scale)),
            camera: self.orbit.camera.filter(|_| matches!(self.view, ViewKind::View3D(_))).map(|c| Look::of(&c)),
            selection: self.selection.iter().take(MAX_SELECTION).filter_map(|id| m.elements.guid(*id)).collect(),
        }
    }

    /// Says where this window is when it changed, at most as often as the others need it. When it must be said again: seconds from now.
    fn cowork_present(&mut self) -> Option<f64> {
        let p = self.cowork_presence();
        if self.cowork.said.as_ref() == Some(&p) {
            return None;
        }
        let wait = self.cowork.sent.map_or(0.0, |at| (at + PRESENT_EVERY - self.now).max(0.0));
        if wait > 0.0 {
            return Some(wait);
        }
        match &mut self.cowork.live {
            Some(Live::Host(h)) => h.present(p.clone()),
            Some(Live::Guest(j)) => j.present(p.clone()),
            None => return None,
        }
        (self.cowork.said, self.cowork.sent) = (Some(p), Some(self.now));
        None
    }

    /// What following shows now: the view and a plan's zoom (each window has its own 3D camera size).
    fn cowork_followed_now(&self) -> Shown {
        let zoom =
            matches!(self.view, ViewKind::Plan(_) | ViewKind::Ceiling(_)).then(|| (self.camera.cx, self.camera.cy, self.camera.scale));
        (self.view, zoom)
    }

    /// Following someone: their view, their plan's zoom, their 3D camera, until the user moves the view themselves. True when the screen
    /// changed.
    fn cowork_follow(&mut self) -> bool {
        let Some(id) = self.cowork.following else { return false };
        let Some(o) = others_of(&self.cowork.live).and_then(|o| o.get(&id)).cloned() else {
            (self.cowork.following, self.cowork.followed) = (None, None);
            return false;
        };
        if self.cowork.followed.is_some_and(|f| f != self.cowork_followed_now()) {
            (self.cowork.following, self.cowork.followed) = (None, None);
            self.message = Some(tf("You stopped following {}", &[&o.name]));
            return true;
        }
        let Some(view) = o.presence.view.as_ref().and_then(|on| view_of(&self.session.model, on)) else { return false };
        if view != self.view {
            self.open_view(view);
        }
        match (view, o.presence.zoom, o.presence.camera) {
            (ViewKind::Plan(_) | ViewKind::Ceiling(_), Some((cx, cy, scale)), _)
                if [cx, cy, scale].iter().all(|v| v.is_finite()) && scale > 0.0 =>
            {
                // Someone else's zoom is held to the range this window's own is.
                let scale = scale.clamp(crate::camera::MIN_SCALE, crate::camera::MAX_SCALE);
                if (self.camera.cx, self.camera.cy, self.camera.scale) != (cx, cy, scale) {
                    (self.camera.cx, self.camera.cy, self.camera.scale) = (cx, cy, scale);
                    self.moved = true;
                    self.redraw();
                }
            }
            (ViewKind::View3D(_), _, Some(look)) => {
                let (width, height) = self.orbit.camera.map_or((look.width, look.height), |c| (c.width, c.height));
                self.orbit.follow_camera(Camera { width, height, ..look.camera() });
                self.ask_orbit();
            }
            _ => {}
        }
        self.cowork.followed = Some(self.cowork_followed_now());
        true
    }

    /// The project in the window was replaced (a file opened, a new one, the sample): a host's session ends, as it no longer has the project
    /// its guests have, and a guest's goes on only when the project is the one it joined (the join put it there).
    pub(super) fn cowork_replaced(&mut self) {
        let uid = self.session.model.uid;
        self.cowork.live = match self.cowork.live.take() {
            Some(Live::Host(h)) if h.project() != uid => {
                h.end(&mut self.session, &tf("{} opened another project", &[&self.cowork.prefs.name]));
                None
            }
            Some(Live::Guest(j)) if j.project() != uid => None,
            kept => kept,
        };
        // A project the user opened is theirs to change; the one a guest joined stays the host's.
        match self.cowork.live {
            Some(Live::Guest(_)) => self.session.read_only = Some(GUEST),
            _ if self.session.read_only == Some(GUEST) => self.session.read_only = None,
            _ => {}
        }
        self.cowork_unchanged();
        if self.cowork.live.is_none() {
            self.cowork_forget();
        }
    }

    /// The title of the window says it: whose session this is.
    pub fn cowork_title(&self) -> Option<String> {
        match &self.cowork.live {
            Some(Live::Host(_)) => Some(t("Co-Work").to_string()),
            Some(Live::Guest(j)) => Some(tf("{}'s Co-Work", &[j.host()])),
            None => None,
        }
    }
}

/// The nearer of two times, in seconds, either of which may be none.
fn soonest(a: Option<f64>, b: impl Into<Option<f64>>) -> Option<f64> {
    match (a, b.into()) {
        (Some(a), Some(b)) => Some(a.min(b)),
        (a, b) => a.or(b),
    }
}

#[cfg(test)]
mod tests;
