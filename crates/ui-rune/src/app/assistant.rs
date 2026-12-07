//! The Assistant's slice of `App`: the panel shown or hidden, a message sent with the provider, the model and the key the panel holds, the
//! chat's turns taken in the frame (what the model asks for runs on the window's session through `bimcraft_core::bridge`, as a connected
//! agent's calls do: nothing changes the project but `Session::execute`, and the user undoes the turn as one step), the files picked for
//! a message, the tokens counted by project and the chat kept for each saved project. The chat, the provider clients and the tools are
//! `bimcraft-assistant`'s. A window starts with no network, so a test never reaches a provider.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use bimcraft_assistant::net::Net;
use bimcraft_assistant::{Chat, Line, Provider, Usage, key_ok, model_ok};
use bimcraft_core::bridge::Access;
use rune::TextEdit;

use super::App;
use crate::assistant::{LOCKED, Open, persist};
use crate::lang::{t, tf};

impl App {
    /// Gives the window its network for the Assistant: the desktop's `start` does, so a window made without one never phones home.
    pub fn attach_assistant(&mut self, net: Arc<dyn Net>) {
        self.assistant.attach(net);
    }

    /// Reads what `settings.json` kept of the Assistant (the provider, the model, the sealed key, the counts) and puts it to use.
    pub fn use_assistant_settings(&mut self) {
        if let Some(path) = self.prefs.path.as_deref() {
            self.assistant.restore(persist::load(path));
        }
    }

    /// Writes the Assistant's part of `settings.json`, when there is one. A refusal is said in the status bar.
    fn save_assistant(&mut self) {
        let Some(path) = self.prefs.path.clone() else { return };
        if let Err(why) = persist::save(&path, &self.assistant.stored()) {
            self.message = Some(tf("Couldn't save the setting: {}", &[&why]));
        }
    }

    /// AI: shows the panel or hides it.
    pub fn toggle_assistant(&mut self) {
        self.assistant.shown = !self.assistant.shown;
        self.assistant.open = None;
    }

    /// Assistant settings, or back to the chat.
    pub fn toggle_assistant_settings(&mut self) {
        self.assistant.settings = !self.assistant.settings;
        self.assistant.open = None;
    }

    /// Whether the chat is working on a message, so frames keep coming to hear its reply.
    pub fn assistant_busy(&self) -> bool {
        self.assistant.busy()
    }

    /// A line of thinking folded or unfolded.
    pub fn assistant_fold(&mut self, i: usize) {
        if !self.assistant.folds.remove(&i) {
            self.assistant.folds.insert(i);
        }
    }

    pub fn assistant_toggle_list(&mut self, which: Open) {
        self.assistant.open = if self.assistant.open == Some(which) { None } else { Some(which) };
    }

    pub fn assistant_close_list(&mut self) {
        self.assistant.open = None;
    }

    pub fn assistant_choose_provider(&mut self, provider: Provider) {
        self.assistant.choose_provider(provider);
        self.assistant.open = None;
        self.save_assistant();
    }

    pub fn assistant_choose_model(&mut self, model: &str) {
        self.assistant.choose_model(model);
        self.assistant.open = None;
        self.save_assistant();
    }

    /// The model's box was edited: kept once it is an id the providers take.
    pub fn assistant_model_edited(&mut self) {
        if model_ok(self.assistant.model_id()) {
            self.save_assistant();
        }
    }

    /// The key's box was edited.
    pub fn assistant_key_edited(&mut self) {
        self.assistant.key_edited();
        self.save_assistant();
    }

    pub fn assistant_remember(&mut self, on: bool) {
        self.assistant.set_remember(on);
        self.save_assistant();
    }

    pub fn assistant_protect(&mut self, on: bool) {
        self.assistant.set_protect(on);
        self.save_assistant();
    }

    pub fn assistant_seal(&mut self) {
        self.assistant.seal_with_passphrase();
        self.save_assistant();
    }

    pub fn assistant_unlock(&mut self) {
        self.assistant.unlock();
    }

    pub fn assistant_forget(&mut self) {
        self.assistant.forget();
        self.save_assistant();
    }

    /// The project the token counts show: `""` is all of them.
    pub fn assistant_usage_filter(&mut self, project: &str) {
        self.assistant.usage_filter = (!project.is_empty()).then(|| project.to_string());
        self.assistant.open = None;
    }

    pub fn assistant_reset_usage(&mut self) {
        self.assistant.reset_usage();
        self.save_assistant();
    }

    /// A new conversation: what the model was told is forgotten, the project is as it is.
    pub fn new_assistant_chat(&mut self) {
        // In a session the chat is the host's: only the host starts a new one.
        if self.cowork_guest() {
            return;
        }
        if let Some(chat) = self.assistant.chat.as_mut() {
            chat.clear();
        }
        self.assistant.folds.clear();
    }

    /// Stops the message being worked on: what the turn made so far is kept as one undo step.
    pub fn stop_assistant(&mut self) {
        // A guest's Stop is the host's to carry out.
        if self.cowork_chat_stop() {
            return;
        }
        if let Some(chat) = self.assistant.chat.as_mut() {
            chat.stop(&mut self.session);
        }
        self.settle();
    }

    /// Copies a file the user picked into the chat's temporary folder, to go with the next message.
    pub fn attach_assistant_file(&mut self, path: &Path) {
        if let Some(chat) = self.assistant.chat.as_mut() {
            chat.attach(path);
        }
    }

    /// Files dropped on the panel go with the next message, as the Attach button's do (a file that is no text or picture, or is too big, is
    /// said in the thread).
    pub fn drop_on_assistant(&mut self, files: &[PathBuf]) {
        self.assistant.dropping = false;
        if let Some(chat) = self.assistant.chat.as_mut() {
            files.iter().for_each(|p| chat.attach(p));
        }
    }

    pub fn detach_assistant_file(&mut self, i: usize) {
        if let Some(chat) = self.assistant.chat.as_mut() {
            chat.detach(i);
        }
    }

    /// The window's project was replaced (New, Open): the conversation was about the old one, and a reply on its way must not act on the
    /// new one.
    pub fn assistant_project_replaced(&mut self) {
        self.assistant.project_replaced();
    }

    /// Sends what is in the box: the agreement is the Send of the first time, and the model and provider are the panel's. True when the
    /// chat took the message; when it did not, the message is still in the box and the thread says why.
    pub fn send_assistant(&mut self) -> bool {
        // In a session the message goes to the session's chat: the host's own turn, or a guest's to the host.
        if self.cowork.live.is_some() {
            return self.cowork_chat_send();
        }
        let a = &mut self.assistant;
        let key = a.key();
        let locked = a.locked() && a.env_key().is_none();
        let (text, model, provider) = (a.input.text.clone(), a.model_id().to_string(), a.provider);
        let Some(chat) = a.chat.as_mut() else { return false };
        if text.trim().is_empty() || chat.busy() {
            return false;
        }
        if !model_ok(&model) {
            chat.log.push(Line::Note(t("Give a model id: letters, digits, dots and dashes only.").to_string()));
            return false;
        }
        if !key_ok(&key) {
            let note = if locked {
                t(LOCKED).to_string()
            } else {
                tf("Give an API key in the Assistant settings, or set {} in the environment.", &[provider.env()])
            };
            chat.log.push(Line::Note(note));
            return false;
        }
        a.agreed.insert(provider.key());
        (chat.provider, chat.model) = (provider, model);
        chat.send(&text, &key);
        // Refused (the conversation is too long, say): the message is still there to send, and the note says why.
        let taken = chat.busy();
        if taken {
            a.input = TextEdit::new("");
        }
        taken
    }

    /// Where the chats of the projects are kept: beside `settings.json`, when there is one.
    pub fn assistant_chats_dir(&self) -> Option<PathBuf> {
        self.prefs.path.as_ref().and_then(|p| p.parent()).map(|d| d.join("chats"))
    }

    /// Delete the saved chats: what is on screen stays, and is not written again until it changes.
    pub fn assistant_delete_chats(&mut self) {
        if let Some(dir) = self.assistant_chats_dir() {
            let _ = std::fs::remove_dir_all(dir);
            self.assistant.saved_rev = self.assistant.chat.as_ref().map_or(0, Chat::revision);
        }
    }

    /// Once a frame: keeps a chat for each saved project (`sync_assistant_chat`), takes what the provider has answered and runs the tools
    /// it asked for on the project, and asks again. True when the thread or the project changed, so the view runs again.
    pub fn poll_assistant(&mut self) -> bool {
        self.sync_assistant_chat();
        if !self.assistant.busy() {
            return false;
        }
        let Some(chat) = self.assistant.chat.as_mut() else { return false };
        // The turn of a guest who may only look only reads.
        let access = if self.cowork.ai.reads_only { Access::Read } else { Access::Edit };
        let changed = chat.poll(&mut self.session, access);
        let used = chat.take_usage();
        if used != Usage::default() {
            let project = self.session.path.as_ref().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
            self.assistant.add_usage(project, used);
            self.save_assistant();
        }
        if changed {
            self.settle();
        }
        changed
    }

    /// Once a frame: the first look at a project (and the first after it was replaced) reads its saved chat; a chat whose project got a file
    /// by Save As goes with it; and once a turn is over, a chat that changed is written, or its file taken away when New chat emptied it.
    /// A project not yet saved has no file to keep a chat in. A file that cannot be written or read is passed over: the chat on screen is
    /// not lost.
    pub fn sync_assistant_chat(&mut self) {
        let Some(dir) = self.assistant_chats_dir() else { return };
        let path = self.session.path.clone();
        let a = &mut self.assistant;
        let provider = a.provider;
        let Some(chat) = a.chat.as_mut().filter(|c| !c.busy()) else { return };
        match &a.chat_for {
            None => {
                if let Some(v) = path.as_deref().and_then(|p| bimcraft_assistant::saved::read(&dir, p)) {
                    chat.restore(&v, provider);
                }
                a.saved_rev = chat.revision();
            }
            Some(was) if *was != path => a.saved_rev = 0,
            Some(_) => {}
        }
        a.chat_for = Some(path.clone());
        let rev = chat.revision();
        if let (Some(project), true) = (path, rev != a.saved_rev) {
            if rev == 0 {
                bimcraft_assistant::saved::remove(&dir, &project);
            } else {
                // shortcut: a failed write is dropped; the next change tries again.
                let _ = bimcraft_assistant::saved::write(&dir, &project, chat);
            }
            a.saved_rev = rev;
        }
    }
}

#[cfg(test)]
mod tests;
