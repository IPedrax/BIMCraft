//! What the assistant's tests stand in for the network with, and the desktop's tests too: the crate's `testing` feature turns
//! this on for them.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use crate::net::{Net, Request};

/// A network that answers from a queue, one reply for each request, and remembers what it was sent.
#[derive(Default)]
pub struct Fake {
    replies: Mutex<VecDeque<Result<(u16, String), String>>>,
    seen: Mutex<Vec<Request>>,
}

impl Fake {
    /// The next request is answered with `status` and `body`.
    pub fn reply(self, status: u16, body: impl Into<String>) -> Fake {
        self.replies.lock().unwrap().push_back(Ok((status, body.into())));
        self
    }

    /// The next request fails as a dropped connection does.
    pub fn fail(self, error: &str) -> Fake {
        self.replies.lock().unwrap().push_back(Err(error.to_string()));
        self
    }

    /// The requests so far, in order.
    pub fn seen(&self) -> Vec<Request> {
        self.seen.lock().unwrap().clone()
    }
}

impl Net for Fake {
    fn post(&self, request: &Request) -> Result<(u16, String), String> {
        self.seen.lock().unwrap().push(request.clone());
        self.replies.lock().unwrap().pop_front().unwrap_or_else(|| Err("the fake network has no more replies".into()))
    }

    fn get(&self, request: &Request) -> Result<(u16, String), String> {
        self.post(request)
    }
}

/// An ACP transport that reads from a queue and remembers what was written, so no test starts a real agent. Cloned, it shares the
/// same queue, so a test keeps a handle on what the agent was sent.
#[derive(Clone, Default)]
pub struct Pipe {
    lines: Arc<Mutex<VecDeque<Result<String, String>>>>,
    sent: Arc<Mutex<Vec<String>>>,
}

impl Pipe {
    /// The next read gives `line`.
    pub fn says(self, line: impl Into<String>) -> Pipe {
        self.lines.lock().unwrap().push_back(Ok(line.into()));
        self
    }

    /// The next read fails, as a closed pipe does.
    pub fn fails(self, error: &str) -> Pipe {
        self.lines.lock().unwrap().push_back(Err(error.to_string()));
        self
    }

    /// What the agent was sent, in order.
    pub fn sent(&self) -> Vec<String> {
        self.sent.lock().unwrap().clone()
    }
}

impl crate::acp::Transport for Pipe {
    fn send(&mut self, line: &str) -> Result<(), String> {
        self.sent.lock().unwrap().push(line.to_string());
        Ok(())
    }

    fn recv(&mut self) -> Result<String, String> {
        self.lines.lock().unwrap().pop_front().unwrap_or_else(|| Err("the fake pipe has no more lines".into()))
    }
}
