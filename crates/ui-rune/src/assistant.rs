//! The Assistant's state, with no window: the provider, the model and the key the user chose, the agreement to send the project's contents
//! to the provider, the tokens counted by project and the chat once the desktop has given it a network (`bimcraft-assistant`'s `Chat`,
//! which owns the conversation, its tools and its files). `app/assistant.rs` is its slice of `App` and `ui/assistant/` draws it.
//!
//! A window starts with no network (`attach` is the desktop's, as the updater's is), so a test never reaches a provider. The key is read
//! from the environment first (the provider's own variable), else typed in the panel, and is kept for the session or, when the user
//! ticks Remember, in `settings.json` as `bimcraft_assistant::seal` seals it (scrambled under a secret built in, or encrypted under a
//! passphrase): never as typed, never in a project, a log or the chat. `Secret` prints as nothing, and so does nothing here that holds one.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::sync::Arc;

use bimcraft_assistant::net::Net;
use bimcraft_assistant::{Chat, Line, Provider, Usage, key_ok, model_ok, seal};
use rune::TextEdit;

use crate::lang::t;

pub mod persist;
#[cfg(test)]
mod tests;

pub use persist::Stored;

/// What the panel and a refused send say of a key that is saved under a passphrase and not yet opened.
pub const LOCKED: &str = "The saved API key is locked: unlock it in the Assistant settings.";
/// What `agreed` holds once the user has read where a Co-Work session's messages go.
pub const SESSION: &str = "cowork";
/// How many projects' token counts are kept apart.
pub const MAX_PROJECTS: usize = 100;

/// A key: `Debug` shows nothing of it, so it cannot reach a log or a failed assertion by accident.
#[derive(Clone, Default, PartialEq)]
pub struct Secret(pub String);

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(if self.0.is_empty() { "Secret(none)" } else { "Secret(..)" })
    }
}

/// Which list of the panel is open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Open {
    Provider,
    Models,
    Projects,
}

/// What the panel keeps. It has no `Debug`: the boxes hold the key and a passphrase.
pub struct State {
    pub(crate) chat: Option<Chat>,
    pub provider: Provider,
    /// The model's id as typed.
    pub model: TextEdit,
    /// The key typed in the panel; the environment's comes before it.
    pub key: TextEdit,
    /// Keep the key between sessions: in `settings.json`, scrambled under the secret built into BIMCraft, or, with `protect`, encrypted
    /// under a passphrase.
    pub remember: bool,
    /// Also protect the saved key with a passphrase the user types once a session, and not only with the built-in secret.
    pub protect: bool,
    /// The key as `settings.json` keeps it; none when the user does not ask for it to be kept.
    pub sealed: Option<String>,
    /// The passphrase being typed, to seal the key or to open it: cleared as soon as it is used, and never kept.
    pub passphrase: TextEdit,
    /// Whether `sealed` is the key now in the box, at the level asked for.
    pub key_saved: bool,
    /// What the last Save or Unlock said when it failed.
    pub problem: Option<String>,
    /// The message being written.
    pub input: TextEdit,
    /// The providers the user has agreed to send the project's contents to, this session.
    pub(crate) agreed: BTreeSet<&'static str>,
    /// The environment variable `name` holds, if any: a test gives its own, so the machine's keys are never used.
    pub env: fn(&str) -> Option<String>,
    /// Tokens the providers have counted for this installation, by the project they were spent on (its file's path, none for a project
    /// not yet saved). `settings.json` keeps them.
    pub usage: BTreeMap<String, Usage>,
    /// The project the settings page counts for, or all of them.
    pub usage_filter: Option<String>,
    /// The panel is shown, and shows its settings and not the conversation.
    pub shown: bool,
    pub settings: bool,
    /// Files are being dragged over the panel: it says it takes them.
    pub dropping: bool,
    /// The list that is open, and the lines of thinking unfolded.
    pub open: Option<Open>,
    pub folds: BTreeSet<usize>,
    /// The project the chat on screen belongs to (none until the first look, and again when a project was replaced, so the next frame
    /// reads that project's saved chat), and the revision of the chat that file holds.
    pub(crate) chat_for: Option<Option<std::path::PathBuf>>,
    pub(crate) saved_rev: usize,
}

impl Default for State {
    fn default() -> State {
        State {
            chat: None,
            provider: Provider::Anthropic,
            model: TextEdit::new(Provider::Anthropic.default_model()),
            key: TextEdit::new(""),
            remember: false,
            protect: false,
            sealed: None,
            passphrase: TextEdit::new(""),
            key_saved: false,
            problem: None,
            input: TextEdit::new(""),
            agreed: BTreeSet::new(),
            env: |name| std::env::var(name).ok(),
            usage: BTreeMap::new(),
            usage_filter: None,
            shown: false,
            settings: false,
            dropping: false,
            open: None,
            folds: BTreeSet::new(),
            chat_for: None,
            saved_rev: 0,
        }
    }
}

impl State {
    /// Gives the assistant its network: the desktop's `start` does, so a window made without one never phones home.
    pub fn attach(&mut self, net: Arc<dyn Net>) {
        self.chat = Some(Chat::new(net));
    }

    /// The model id as typed, without its spaces.
    pub fn model_id(&self) -> &str {
        self.model.text.trim()
    }

    /// The key from the provider's environment variable, when it is one.
    pub fn env_key(&self) -> Option<String> {
        (self.env)(self.provider.env()).map(|k| k.trim().to_string()).filter(|k| key_ok(k))
    }

    /// The key a send uses: the environment's, else the typed one.
    pub fn key(&self) -> String {
        self.env_key().unwrap_or_else(|| self.key.text.trim().to_string())
    }

    /// A key saved under a passphrase and not yet opened: nothing to send with, but one the passphrase opens.
    pub fn locked(&self) -> bool {
        self.key.text.is_empty() && self.sealed.as_deref().is_some_and(seal::needs_passphrase)
    }

    /// Why a send cannot go out now, in the panel's words: no network, no usable model id, a locked key or none.
    pub fn unready(&self) -> Option<String> {
        if self.chat.is_none() {
            Some(t("The assistant needs the network, which this window was started without.").to_string())
        } else if !model_ok(self.model_id()) {
            Some(t("Give a model id: letters, digits, dots and dashes only.").to_string())
        } else if key_ok(&self.key()) {
            None
        } else if self.locked() {
            Some(t(LOCKED).to_string())
        } else {
            Some(t("No API key yet. Add one in the Assistant settings.").to_string())
        }
    }

    /// The window's project was replaced (File > New, Open): the conversation was about the old one, and a reply on its way must not act
    /// on the new one. What the user chose (the provider, the model, the key, the agreement) and the network stay.
    pub fn project_replaced(&mut self) {
        if let Some(chat) = self.chat.as_mut() {
            chat.reset();
        }
        self.chat_for = None;
        self.input = TextEdit::new("");
    }

    /// The provider chosen: its default model comes with it.
    pub fn choose_provider(&mut self, provider: Provider) {
        if provider != self.provider {
            self.provider = provider;
            self.model = TextEdit::new(provider.default_model());
        }
    }

    /// A model from the list of the ones worth suggesting.
    pub fn choose_model(&mut self, model: &str) {
        self.model = TextEdit::new(model);
    }

    /// The key box was edited: what `settings.json` keeps follows it (see [`State::resave`]).
    pub fn key_edited(&mut self) {
        self.key_saved = false;
        self.resave();
    }

    /// Remember ticked or not: nothing is kept without it, and a passphrase goes with it.
    pub fn set_remember(&mut self, on: bool) {
        self.remember = on;
        self.protect &= on;
        self.resave();
    }

    /// Also protect the saved key with a passphrase, or not.
    pub fn set_protect(&mut self, on: bool) {
        self.protect = on;
        (self.passphrase, self.problem, self.key_saved) = (TextEdit::new(""), None, false);
        self.resave();
    }

    /// What `settings.json` keeps of the key follows the box: nothing unless Remember is ticked; with it, the key scrambled under the
    /// built-in secret, as it is edited. With a passphrase it is sealed only when the user presses Save (stretching it takes time).
    fn resave(&mut self) {
        if !self.remember {
            (self.sealed, self.protect, self.key_saved, self.passphrase, self.problem) = (None, false, false, TextEdit::new(""), None);
        } else if !self.protect {
            self.sealed = seal::seal(&self.key.text).ok();
            self.key_saved = self.sealed.is_some();
        }
    }

    /// Whether Save the key can be pressed: a usable key and a passphrase long enough.
    pub fn can_seal(&self) -> bool {
        key_ok(self.key.text.trim()) && self.passphrase.text.chars().count() >= seal::PASSPHRASE_MIN
    }

    /// Save the key under the typed passphrase. The passphrase is gone once it was used.
    pub fn seal_with_passphrase(&mut self) {
        match seal::seal_passphrase(&self.passphrase.text, &self.key.text) {
            Ok(sealed) => (self.sealed, self.key_saved, self.problem) = (Some(sealed), true, None),
            Err(e) => self.problem = Some(e),
        }
        self.passphrase = TextEdit::new("");
    }

    /// Open the saved key with the typed passphrase, for this session. The passphrase is gone once it was used.
    pub fn unlock(&mut self) {
        if let Some(sealed) = self.sealed.clone() {
            match seal::open_passphrase(&self.passphrase.text, &sealed) {
                Ok(key) => {
                    self.key = TextEdit::new(key);
                    (self.key_saved, self.remember, self.protect, self.problem) = (true, true, true, None);
                }
                Err(e) => self.problem = Some(e),
            }
        }
        self.passphrase = TextEdit::new("");
    }

    /// Forget the saved key.
    pub fn forget(&mut self) {
        (self.sealed, self.remember, self.protect, self.problem, self.passphrase) = (None, false, false, None, TextEdit::new(""));
    }

    /// Adds tokens the provider counted to the project's. A hundred projects are told apart; the rest count together as one not yet saved.
    pub fn add_usage(&mut self, project: String, used: Usage) {
        let key = if self.usage.len() >= MAX_PROJECTS && !self.usage.contains_key(&project) { String::new() } else { project };
        self.usage.entry(key).or_default().add(used);
    }

    /// The tokens counted for the filter's project, or for all.
    pub fn usage_of(&self) -> Usage {
        let mut sum = Usage::default();
        for (_, u) in self.usage.iter().filter(|(k, _)| self.usage_filter.as_ref().is_none_or(|f| f == *k)) {
            sum.add(*u);
        }
        sum
    }

    /// Reset the counts of the filter's project, or of all.
    pub fn reset_usage(&mut self) {
        match self.usage_filter.take() {
            Some(key) => drop(self.usage.remove(&key)),
            None => self.usage.clear(),
        }
    }

    /// The user has read, once, where a Co-Work session's messages go.
    pub fn agree_session(&mut self) {
        self.agreed.insert(SESSION);
    }

    /// Whether the user has read where messages go: to the provider now chosen, or in a Co-Work session, to the provider of the key each turn
    /// runs on.
    pub fn agreed_in(&self, session: bool) -> bool {
        self.agreed.contains(if session { SESSION } else { self.provider.key() })
    }

    /// Whether the user has agreed to send the project's contents to the provider now chosen.
    pub fn agreed(&self) -> bool {
        self.agreed.contains(self.provider.key())
    }

    /// Whether the chat is working on a message.
    pub fn busy(&self) -> bool {
        self.chat.as_ref().is_some_and(Chat::busy)
    }

    /// What the chat has said so far.
    pub fn log(&self) -> &[Line] {
        self.chat.as_ref().map_or(&[], |c| c.log.as_slice())
    }

    /// What `settings.json` keeps: the provider, the model, the sealed key and the counts.
    pub fn stored(&self) -> Stored {
        let model = if model_ok(self.model_id()) { self.model_id().to_string() } else { self.provider.default_model().to_string() };
        Stored { provider: self.provider, model, sealed: self.sealed.clone(), usage: self.usage.clone() }
    }

    /// Puts what the file kept in use: a key under the built-in secret is opened now; one under a passphrase stays locked until it is
    /// unlocked; one that cannot be opened is forgotten.
    pub fn restore(&mut self, kept: Stored) {
        (self.provider, self.model, self.sealed, self.usage) = (kept.provider, TextEdit::new(kept.model), kept.sealed, kept.usage);
        match self.sealed.as_deref() {
            Some(sealed) if seal::needs_passphrase(sealed) => (self.remember, self.protect) = (true, true),
            Some(sealed) => match seal::open(sealed) {
                Ok(key) => (self.key, self.key_saved, self.remember) = (TextEdit::new(key), true, true),
                Err(_) => (self.sealed, self.remember) = (None, false),
            },
            None => {}
        }
    }
}

/// A count with its thousands told apart: 1,234,567.
pub fn grouped(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}
