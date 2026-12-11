//! The assistant's chat in a Co-Work session, the parts that need no window, after egui's `cowork/chat.rs`: the host's chat is everyone's
//! (a guest's message runs in the host's window as the guest's, the chat goes out after each change, and a guest's panel shows it); whoever
//! has an AI key pays with it, and one who has none is lent one (`bimcraft_cowork::live::payer`: the host's while the host lends it, else
//! the first guest in join order who lends). A key never leaves its machine: a turn on a guest's key asks that guest's window, which makes the
//! request itself. What the window does with these is `app/cowork/ai.rs`.

use std::collections::VecDeque;
use std::sync::mpsc::Receiver;
use std::time::Instant;

use bimcraft_assistant::{Line, Provider, Reply, Todo, wire};
use serde_json::{Value, json};

/// The most requests a guest's key makes for a session in a minute: a host could otherwise run up its owner's bill.
pub const MAX_LENT: usize = 30;

/// Whether a guest's key pays for the messages of others in the session who have none.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Lending {
    /// The first time it would, this session.
    #[default]
    Ask,
    Always,
    Never,
}

impl Lending {
    pub const ALL: [Lending; 3] = [Lending::Ask, Lending::Always, Lending::Never];

    pub fn key(self) -> &'static str {
        match self {
            Lending::Ask => "ask",
            Lending::Always => "always",
            Lending::Never => "never",
        }
    }

    pub fn from_key(k: &str) -> Option<Lending> {
        Lending::ALL.into_iter().find(|l| l.key() == k)
    }

    /// The English word the dialog shows (egui's).
    pub fn label(self) -> &'static str {
        match self {
            Lending::Ask => "Ask me first",
            Lending::Always => "Always",
            Lending::Never => "Never",
        }
    }
}

/// The chat as a guest's panel shows it: the host's.
#[derive(Default)]
pub struct Shown {
    pub log: Vec<Line>,
    pub todos: Vec<Todo>,
    pub busy: bool,
    /// Whose key and which model the turn runs on.
    pub on: String,
}

/// A request the host asked of this window's key, waiting for its owner's answer.
pub struct Asked {
    pub reference: u64,
    pub provider: Provider,
    pub model: String,
    pub history: Value,
}

/// What the window keeps of the shared chat while it is in a session.
#[derive(Default)]
pub struct Ai {
    /// The host's: the chat's revision and whether it was busy when it last went out.
    pub sent: Option<(usize, bool)>,
    /// Whose key the host's turn is on, and whether it is the turn of a guest who may only look (it then only reads).
    pub on: String,
    pub reads_only: bool,
    /// A guest's: the host's chat, this session's answer to lending, a request waiting for it, the requests made in the last minute, and
    /// those on their way.
    pub shown: Option<Shown>,
    pub lent: Option<bool>,
    pub waiting: Option<Asked>,
    pub made: VecDeque<Instant>,
    pub flights: Vec<(u64, Receiver<Result<Reply, String>>)>,
}

/// The chat as the host sends it.
pub fn state(log: &[Line], todos: &[Todo], busy: bool, on: &str) -> Value {
    json!({"log": wire::log(log), "todos": wire::todos(todos), "busy": busy, "on": on})
}

/// The host's chat read strictly: none when it isn't one.
pub fn shown(v: &Value) -> Option<Shown> {
    Some(Shown {
        log: wire::log_from(&v["log"])?,
        todos: wire::todos_from(&v["todos"])?,
        busy: v["busy"].as_bool()?,
        on: v["on"].as_str()?.chars().take(200).collect(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_standing_answers_have_keys_that_come_back_and_nothing_else_does() {
        for l in Lending::ALL {
            assert_eq!(Lending::from_key(l.key()), Some(l));
        }
        assert_eq!(Lending::from_key("sometimes"), None);
        assert_eq!(Lending::default(), Lending::Ask);
    }

    #[test]
    fn the_chat_goes_out_as_the_host_has_it_and_is_read_back_strictly() {
        let log = vec![Line::Note("a note".into()), Line::You("hello".into())];
        let sent = state(&log, &[], true, "Anthropic on Ana's key");
        let got = shown(&sent).expect("what the host sent");
        assert_eq!((got.log.len(), got.busy, got.on.as_str()), (2, true, "Anthropic on Ana's key"));
        assert!(shown(&json!({"log": 3, "todos": [], "busy": true, "on": ""})).is_none(), "a log that is no log");
        assert!(shown(&json!({"log": [], "todos": [], "busy": "yes", "on": ""})).is_none(), "busy is a yes or no");
        assert!(shown(&json!({"log": [], "todos": [], "busy": false})).is_none(), "whose key it runs on is told");
        let long = state(&[], &[], false, &"k".repeat(10_000));
        assert_eq!(shown(&long).map(|s| s.on.chars().count()), Some(200), "held to what a line can show");
    }
}
