//! The assistant's chat in a Co-Work session, in `App`, after egui's `cowork/chat.rs`: the host's chat is everyone's. A guest's message
//! runs in the host's window as the guest's (`Chat::send_shared`: its edits are the guest's, its undo step is `Assistant (Bo): ...`), the
//! chat goes out to the guests after each change, and a guest's panel shows it (`ui/assistant.rs`). Whoever has a key pays with it; one who
//! has none is lent one (`payer`), and a key never leaves its machine: a turn on a guest's key asks that guest's window, which makes the
//! request itself, at most `MAX_LENT` a minute, and asks its owner once before it pays for someone else's message. A child of `app::cowork`.

use std::sync::Arc;
use std::sync::mpsc::{TryRecvError, channel};
use std::time::{Duration, Instant};

use bimcraft_assistant::chat::{Pays, Remote};
use bimcraft_assistant::{Attached, Line, Msg, Provider, Usage, complete, key_ok, model_ok, wire};
use bimcraft_cowork::live::{AiKey, payer};
use rune::TextEdit;
use serde_json::Value;

use super::{App, Live};
use crate::cowork::ai::{Asked, Lending, MAX_LENT, shown, state};
use crate::lang::{t, tf};

impl App {
    /// Once a pass, in a session: the host sends its chat when it changed; a guest tells the host its key and answers the requests on it that
    /// are done. When it must come again, in seconds: while a request on a key is on its way.
    pub(super) fn cowork_chat_pump(&mut self) -> Option<f64> {
        let a = &self.assistant;
        match &mut self.cowork.live {
            Some(Live::Host(h)) => {
                let chat = a.chat.as_ref()?;
                let now = (chat.revision(), chat.busy());
                if self.cowork.ai.sent != Some(now) {
                    h.chat(state(&chat.log, &chat.todos, chat.busy(), &self.cowork.ai.on));
                    self.cowork.ai.sent = Some(now);
                }
                None
            }
            Some(Live::Guest(j)) => {
                let lends = self.cowork.prefs.lending != Lending::Never && self.cowork.ai.lent != Some(false);
                let has = a.chat.is_some() && key_ok(&a.key()) && model_ok(a.model_id());
                j.ai_key(has.then(|| AiKey { provider: a.provider.key().into(), model: a.model_id().into(), lends }));
                let mut used = Usage::default();
                self.cowork.ai.flights.retain(|(reference, rx)| match rx.try_recv() {
                    Ok(got) => {
                        if let Ok(r) = &got {
                            used.add(r.usage);
                        }
                        j.ai_reply(*reference, got.map(|r| wire::reply(&r)));
                        false
                    }
                    Err(TryRecvError::Empty) => true,
                    Err(_) => {
                        j.ai_reply(*reference, Err("the request stopped without an answer".into()));
                        false
                    }
                });
                if used != Usage::default() {
                    let project = self.session.path.as_ref().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
                    self.assistant.add_usage(project, used);
                }
                (!self.cowork.ai.flights.is_empty()).then_some(0.2)
            }
            None => None,
        }
    }

    /// The host's window: a message of `by`'s (`sender`, 0 for the host) for the session's chat, on the key [`payer`] picks. `Err` says why it
    /// was not taken.
    pub(super) fn cowork_chat_on_host(&mut self, sender: u32, by: &str, text: &str, files: Vec<Attached>) -> Result<(), String> {
        let Some(Live::Host(h)) = &self.cowork.live else { return Err(t("This window hosts no session").into()) };
        let a = &self.assistant;
        let Some(chat) = &a.chat else {
            return Err(t("The assistant needs the network, which the host's window was started without.").into());
        };
        if chat.busy() {
            return Err(t("The assistant is still answering: ask again when it is done").into());
        }
        let host_key = key_ok(&a.key()) && model_ok(a.model_id());
        let nobody = || t("Nobody in the session has an AI key to answer with: set one in the Assistant settings").to_string();
        let paying = payer(sender, host_key, !self.cowork.prefs.lend_key, h.keys()).ok_or_else(nobody)?;
        let (name, provider, model, pays) = if paying == 0 {
            (h.name().to_string(), a.provider, a.model_id().to_string(), Pays::Key(a.key()))
        } else {
            let k = h.keys().get(&paying).ok_or_else(nobody)?;
            let provider = Provider::from_key(&k.provider).ok_or_else(nobody)?;
            let name = h.others().get(&paying).map_or_else(String::new, |o| o.name.clone());
            let lend = h.lend(paying, paying == sender);
            let remote: Remote = Arc::new(move |p: Provider, m: &str, history: &[Msg]| {
                let v = lend.ask(p.key(), m, wire::history(history))?;
                wire::reply_from(&v).ok_or_else(|| "what came back was no reply".to_string())
            });
            (name, provider, k.model.clone(), Pays::Remote(remote))
        };
        let reads_only = sender != 0 && !h.edit;
        let on = tf("{} on {}'s key", &[&format!("{} {model}", provider.name()), &name]);
        let wake = Arc::clone(&self.cowork.waker);
        let Some(chat) = self.assistant.chat.as_mut() else { return Err(nobody()) };
        chat.wake = wake;
        chat.send_shared(text, files, by, &name, provider, &model, pays);
        if !chat.busy() {
            // Refused: the chat's note says why.
            return Err(match chat.log.last() {
                Some(Line::Note(n)) => n.clone(),
                _ => t("The assistant didn't take the message").into(),
            });
        }
        (self.cowork.ai.on, self.cowork.ai.reads_only) = (on, reads_only);
        Ok(())
    }

    /// Sends what is in the panel's box to the session's chat: on the host's window as the host's, on a guest's to the host. True when it
    /// went; when it did not, the message is still in the box and the status bar says why.
    pub fn cowork_chat_send(&mut self) -> bool {
        let text = std::mem::replace(&mut self.assistant.input, TextEdit::new(""));
        let Some(files) = self.assistant.chat.as_mut().and_then(|c| c.load_attached()) else {
            self.assistant.input = text;
            return false;
        };
        let said = text.text.clone();
        let sent = match &self.cowork.live {
            Some(Live::Guest(j)) => {
                let busy = self.cowork.ai.shown.as_ref().is_some_and(|s| s.busy);
                if busy {
                    Err(t("The assistant is still answering: ask again when it is done").to_string())
                } else if j.say(&said, wire::files(&files)) {
                    Ok(())
                } else {
                    Err(t("the connection to the host is gone").to_string())
                }
            }
            Some(Live::Host(h)) => {
                let name = h.name().to_string();
                self.cowork_chat_on_host(0, &name, &said, files)
            }
            None => {
                self.assistant.input = text;
                return false;
            }
        };
        match sent {
            Ok(()) => {
                if let Some(chat) = self.assistant.chat.as_mut() {
                    chat.attached.clear();
                }
                self.assistant.agree_session();
                true
            }
            Err(why) => {
                self.assistant.input = text;
                self.message = Some(why);
                false
            }
        }
    }

    /// Stop in a guest's panel: the host stops the turn. False in any other window, whose chat is its own to stop.
    pub fn cowork_chat_stop(&mut self) -> bool {
        match &self.cowork.live {
            Some(Live::Guest(j)) => {
                j.stop_chat();
                true
            }
            _ => false,
        }
    }

    /// The host's window: a guest stopped the assistant's turn.
    pub(super) fn cowork_chat_stopped(&mut self, name: &str) {
        if let Some(chat) = self.assistant.chat.as_mut().filter(|c| c.busy()) {
            chat.stop(&mut self.session);
            self.message = Some(tf("{} stopped the assistant", &[name]));
            self.settle();
        }
    }

    /// A guest's window: what the host sent of the chat.
    pub(super) fn cowork_chat_happened(&mut self, state: &Value) {
        // A window that hosts now (the session was handed to it) shows its own chat, whatever the old host said last.
        if !matches!(self.cowork.live, Some(Live::Guest(_))) {
            return;
        }
        if let Some(s) = shown(state) {
            self.cowork.ai.shown = Some(s);
        }
    }

    /// A guest's window: the host asks for a request on this window's key, for a message of this window's own (`own`) or another's. Another's
    /// waits for its owner's yes, once a session, unless they said Always or Never.
    pub(super) fn cowork_lend_for(&mut self, reference: u64, own: bool, provider: &str, model: String, history: Value) {
        let me = self.cowork.prefs.name.clone();
        let refuse = |app: &App, why: String| {
            if let Some(Live::Guest(j)) = &app.cowork.live {
                j.ai_reply(reference, Err(why));
            }
        };
        let a = &self.assistant;
        let Some(provider) = Provider::from_key(provider).filter(|p| *p == a.provider && key_ok(&a.key())) else {
            return refuse(self, tf("{}'s AI key is for another provider now: ask again", &[&me]));
        };
        let asked = Asked { reference, provider, model, history };
        if !own {
            match (self.cowork.prefs.lending, self.cowork.ai.lent) {
                (Lending::Never, _) | (_, Some(false)) => return refuse(self, tf("{} doesn't lend their AI key", &[&me])),
                (Lending::Ask, None) if self.cowork.ai.waiting.is_some() => {
                    return refuse(self, tf("{} is still being asked to lend their key: ask again", &[&me]));
                }
                (Lending::Ask, None) => {
                    self.cowork.ai.waiting = Some(asked);
                    return;
                }
                _ => {}
            }
        }
        self.cowork_run_lent(asked);
    }

    /// Makes a request the host asked on this window's key, on a thread; its answer goes back at a later pass (`cowork_chat_pump`).
    fn cowork_run_lent(&mut self, asked: Asked) {
        let me = self.cowork.prefs.name.clone();
        self.cowork.ai.made.retain(|at| at.elapsed() < Duration::from_secs(60));
        let history = wire::history_from(&asked.history);
        let refused = if self.cowork.ai.made.len() >= MAX_LENT {
            Some(tf("{}'s key has made {} requests this minute: ask again in a moment", &[&me, &MAX_LENT.to_string()]))
        } else if self.assistant.chat.is_none() {
            Some(tf("{}'s window has no network for the assistant", &[&me]))
        } else if history.is_none() {
            Some(t("That conversation is more than a request may carry").to_string())
        } else {
            None
        };
        let (Some(chat), Some(history), None) = (&self.assistant.chat, history, refused.clone()) else {
            let why = refused.unwrap_or_default();
            if let Some(Live::Guest(j)) = &self.cowork.live {
                j.ai_reply(asked.reference, Err(why));
            }
            return;
        };
        let (net, key, provider, model) = (chat.net(), self.assistant.key(), asked.provider, asked.model);
        let (tx, rx) = channel();
        let ran = std::thread::Builder::new().name("assistant-lent".into()).spawn(move || {
            let _ = tx.send(complete(provider, net.as_ref(), &model, &key, &history));
        });
        match ran {
            Ok(_) => {
                self.cowork.ai.made.push_back(Instant::now());
                self.cowork.ai.flights.push((asked.reference, rx));
            }
            Err(e) => {
                if let Some(Live::Guest(j)) = &self.cowork.live {
                    j.ai_reply(asked.reference, Err(format!("could not start the request: {e}")));
                }
            }
        }
    }

    /// The window that asks a guest to lend its key was answered: Lend it, or Don't.
    pub fn cowork_lend_answer(&mut self, yes: bool) {
        let Some(asked) = self.cowork.ai.waiting.take() else { return };
        self.cowork.ai.lent = Some(yes);
        if yes {
            self.cowork_run_lent(asked);
        } else if let Some(Live::Guest(j)) = &self.cowork.live {
            j.ai_reply(asked.reference, Err(tf("{} doesn't lend their AI key", &[&self.cowork.prefs.name])));
        }
    }

    /// Whether a guest is being asked to lend its key: a window of its own over whatever is open.
    pub fn cowork_lending(&self) -> bool {
        self.cowork.ai.waiting.is_some() && matches!(self.cowork.live, Some(Live::Guest(_)))
    }

    /// Guests without an AI key may use the host's.
    pub fn cowork_set_lend_key(&mut self, on: bool) {
        self.cowork.prefs.lend_key = on;
    }

    /// As a guest, whether this window's key answers others who have none.
    pub fn cowork_set_lending(&mut self, l: Lending) {
        self.cowork.prefs.lending = l;
    }
}
