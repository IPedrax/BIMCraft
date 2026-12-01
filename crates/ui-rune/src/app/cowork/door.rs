//! Who comes into a session and who hosts it, after egui's `cowork/door.rs`: someone without the code asks to join (Ask to Join), and the
//! host lets them in once the two have compared the digits both windows show (`bimcraft_cowork::knock`); and a host hands the session to a
//! guest (Make Host), whose window hosts it from its copy while the others move there. Not here: Hand Over and Close, the question a host
//! with guests in is asked when its window closes (this window has no hook for a close yet). A child of `app::cowork`.

use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::sync::mpsc::channel;

use bimcraft_cowork::live::{Joined, VERSION};
use bimcraft_cowork::{PORT, Timing, knock};
use rune::TextEdit;
use serde_json::Value;

use super::App;
use crate::cowork::{GUEST, Live, look_up};
use crate::lang::{t, tf};

impl App {
    /// Ask to Join: knocks at the address typed or picked, without the code. The digits the dialog shows come when both sides have them.
    pub fn cowork_knock(&mut self) {
        if self.cowork.joining.is_some() || self.cowork.live.is_some() {
            return;
        }
        if self.cowork_changed() {
            self.cowork.error = Some(
                t("This project has changes: save it and open the file again before joining, as joining puts the host's project in this window")
                    .to_string(),
            );
            return;
        }
        let typed = self.cowork.address.text.trim().to_string();
        if typed.is_empty() {
            self.cowork.error = Some(t("Pick a session in the list, or type the host's address, to ask to join").to_string());
            return;
        }
        let at = typed.parse::<SocketAddr>().ok().or_else(|| typed.parse::<IpAddr>().ok().map(|ip| SocketAddr::new(ip, PORT)));
        // Made here: the interface's language is this thread's.
        let unknown =
            tf("Couldn't find {}: type an IP address or a name, with a port after a colon if it isn't {}", &[&typed, &PORT.to_string()]);
        let name = self.cowork_name();
        let wake = Arc::clone(&self.cowork.waker);
        let ((tx, rx), (digits_tx, digits_rx)) = (channel(), channel());
        let started = std::thread::Builder::new().name("cowork-knock".into()).spawn(move || {
            let (woken, shown) = (Arc::clone(&wake), Arc::clone(&wake));
            let joined = at.or_else(|| look_up(&typed)).ok_or(unknown).and_then(|addr| {
                let code = knock(addr, &name, VERSION, Timing::default(), move |d| {
                    let _ = digits_tx.send(d.to_string());
                    shown();
                })?;
                Joined::join(addr, &code, &name, woken)
            });
            let _ = tx.send(joined);
            wake();
        });
        match started {
            Ok(_) => {
                (self.cowork.joining, self.cowork.digits, self.cowork.shown, self.cowork.error) = (Some(rx), Some(digits_rx), None, None)
            }
            Err(e) => self.cowork.error = Some(e.to_string()),
        }
    }

    /// The host's answer to the first of those who knock: Let In or Turn Away.
    pub fn cowork_answer_knock(&mut self, let_in: bool) {
        let Some((knock, ..)) = self.cowork.knocks.first().cloned() else { return };
        if let Some(Live::Host(h)) = &self.cowork.live {
            h.answer_knock(knock, let_in);
        }
        self.cowork.knocks.retain(|(k, ..)| *k != knock);
    }

    /// Make Host: the session goes to guest `id`, whose window hosts it from its copy once what changed has gone out; the others move
    /// there. This window's session is over once that window says it hosts (`Happened::HandedOver`).
    pub fn cowork_make_host(&mut self, id: u32) {
        // The chat goes with the session, in the form a saved chat has: the new host's window goes on with it.
        let project = self.session.path.clone().unwrap_or_else(|| self.session.model.name.clone().into());
        let chat = self.assistant.chat.as_ref().map_or(Value::Null, |c| c.to_saved(&project));
        let Some(Live::Host(h)) = &mut self.cowork.live else { return };
        let name = h.others().get(&id).map(|o| o.name.clone()).unwrap_or_default();
        self.message = Some(match h.hand_over(&mut self.session, id, chat) {
            Ok(()) => tf("Handing the session to {}…", &[&name]),
            Err(e) => e,
        });
    }

    /// The guest the session was handed to hosts it now: this window's session is over, and the others are on their way there.
    pub(super) fn cowork_handed_over(&mut self, name: &str) {
        if let Some(Live::Host(h)) = self.cowork.live.take() {
            h.end(&mut self.session, &tf("{} hosts the session now", &[name]));
        }
        self.message = Some(tf("{} hosts the session now: the others have moved there", &[name]));
    }

    /// The host hands the session to this window, a guest's: it hosts the project, which is its copy of the host's, as the dialog's settings
    /// say, and tells the old host where (its port and code). When it cannot, it stays a guest and says why.
    pub(super) fn cowork_take_over(&mut self, chat: &Value) {
        let Some(Live::Guest(old)) = self.cowork.live.take() else { return };
        self.session.read_only = None;
        match self.cowork_start_hosting() {
            Ok(()) => {
                if let Some(Live::Host(h)) = &self.cowork.live {
                    old.hosting(Ok((h.host().port(), h.host().code().clone())));
                }
                // What this window last said was said to the old host: the new session has heard nothing of it.
                (self.cowork.said, self.cowork.sent) = (None, None);
                // The chat it was shown is the one to go on with, whole or not at all (another provider starts the model afresh).
                self.cowork.ai = Default::default();
                let provider = self.assistant.provider;
                if let Some(c) = self.assistant.chat.as_mut().filter(|_| !chat.is_null()) {
                    c.restore(chat, provider);
                }
                self.message =
                    Some(t("You host the Co-Work session now. The project is your copy of it: save it as a file of your own").to_string());
            }
            Err(e) => {
                old.hosting(Err(e.clone()));
                self.session.read_only = Some(GUEST);
                self.cowork.live = Some(Live::Guest(old));
                self.message = Some(tf("Couldn't host the session: {}", &[&e]));
            }
        }
    }

    /// The session moved to a new host (its name, address and code were told): this window joins it there by itself.
    pub(super) fn cowork_move_to_new_host(&mut self) {
        let Some((host, addr, code)) = self.cowork.moving.take() else { return };
        self.cowork.code = TextEdit::new(code.to_string());
        self.cowork.address = TextEdit::new(addr.to_string());
        self.cowork_join_now();
        self.dialogs.cowork = true;
        self.message = Some(tf("The session moved to {}: joining there", &[&host]));
    }
}
