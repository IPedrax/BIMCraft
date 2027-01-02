//! A lost publication reply must never turn a retry into a second edit.
use super::*;
use std::fmt;
use std::time::Duration;

/// A storage error before publication is safe to retry. Once a share has attempted
/// to publish a name, a lost response may mean the entry already exists.
#[derive(Debug)]
pub enum PublishError {
    Before(String),
    Uncertain(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SubmitError {
    Failed(String),
    Unknown { version: u64, nonce: String },
}

impl From<String> for SubmitError {
    fn from(why: String) -> Self {
        Self::Failed(why)
    }
}

impl fmt::Display for SubmitError {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Failed(why) => out.write_str(why),
            Self::Unknown { version, nonce } => write!(
                out,
                "outcome of central version {version} is unknown (nonce {nonce}). Retry the same batch on this writer or check the log"
            ),
        }
    }
}

impl std::error::Error for SubmitError {}

impl From<SubmitError> for String {
    fn from(error: SubmitError) -> Self {
        error.to_string()
    }
}

/// Retain at most one serialized attempt, including the generated IDs and original replies.
pub(super) struct Pending {
    pub(super) bytes: Vec<u8>,
    pub(super) reply: Accepted,
}

impl<S: Share> Folder<S> {
    /// A client with an outstanding push must resolve this version before changing its pending batch.
    pub fn pending_submission(&self) -> Option<u64> {
        self.pending.as_ref().map(|pending| pending.reply.version)
    }

    /// After refresh, acknowledge a recovered submission without sending its batch again.
    /// Retrying the identical request instead returns the original reply and consumes it.
    pub fn take_recovered(&mut self) -> Option<Accepted> {
        if self.pending.as_ref()?.reply.version > self.version() {
            return None;
        }
        self.pending.take().map(|pending| pending.reply)
    }

    pub(super) fn observe_publication(&mut self, version: u64, bytes: &[u8]) {
        if self.pending.as_ref().is_some_and(|p| p.reply.version == version && p.bytes != bytes) {
            self.pending = None;
        }
    }

    pub(super) fn resume_submission(
        &mut self,
        author: &str,
        base: u64,
        made_in: &MadeIn,
        batch: &Batch,
    ) -> Result<Option<Accepted>, SubmitError> {
        let Some(pending) = &self.pending else { return Ok(None) };
        let version = pending.reply.version;
        let entry = Entry::parse(&pending.bytes, version, None)?;
        let change = &entry.change;
        if change.author != author || change.base != base || &change.made_in != made_in || change.batch.as_ref() != Some(batch) {
            if self.version() >= version {
                return Err(SubmitError::Failed(format!(
                    "your earlier batch landed at version {version}. Acknowledge it before submitting different work"
                )));
            }
            return Err(SubmitError::Unknown { version, nonce: entry.nonce });
        }
        if self.version() < version {
            // Retry the identical bytes at the identical name. Another writer can win
            // this slot, in which case prepare again against the new head.
            let bytes = pending.bytes.clone();
            let winner =
                self.try_entry(version, &entry.nonce, &bytes).map_err(|_| SubmitError::Unknown { version, nonce: entry.nonce.clone() })?;
            if let Some(bytes) = winner {
                self.take(Entry::parse(&bytes, version, Some(&self.previous))?, &bytes)?;
                return Ok(None);
            }
            self.take(entry, &bytes)?;
            self.after_publication();
        }
        Ok(self.take_recovered())
    }

    /// None means these exact bytes won. Some is the competing writer's visible entry.
    pub(super) fn try_entry(&mut self, version: u64, nonce: &str, bytes: &[u8]) -> Result<Option<Vec<u8>>, SubmitError> {
        let name = log(version);
        let published = self.share.publish_entry(&self.writer, &name, bytes);
        if published.is_ok() {
            self.durable = Some(version);
        }
        let occupied = match published {
            Ok(true) => return Ok(None),
            Ok(false) => true,
            Err(PublishError::Before(why)) => return Err(SubmitError::Failed(why)),
            Err(PublishError::Uncertain(_)) => false,
        };
        let unknown = |_| SubmitError::Unknown { version, nonce: nonce.to_owned() };
        let visible = self.wait_visible(&name, occupied).map_err(unknown)?;
        // The entry may have got its name from an attempt that failed right after, or whose reply was lost.
        let durable = self.settle(version);
        if visible == bytes {
            return durable.map(|()| None).map_err(unknown);
        }
        let winner = Entry::parse(&visible, version, Some(&self.previous))?;
        if winner.nonce == nonce && winner.writer == self.writer {
            return Err(SubmitError::Failed(format!("different central entry with the same nonce at version {version}")));
        }
        durable?;
        Ok(Some(visible))
    }

    pub(super) fn after_publication(&mut self) {
        if self.version().is_multiple_of(EVERY) {
            let _ = self.save_checkpoint();
        }
        self.hint();
    }

    pub(super) fn winner(&self, name: &str) -> Result<Vec<u8>, String> {
        self.wait_visible(name, true)
    }

    fn wait_visible(&self, name: &str, occupied: bool) -> Result<Vec<u8>, String> {
        // Wait at least as long as the publication probe. A known winner may remain hidden
        // through a second cache interval, even though no other file can claim this name.
        let ms = std::env::var("BIMCRAFT_CENTRAL_WAIT_MS").ok().and_then(|v| v.parse::<u64>().ok()).unwrap_or(10_000);
        let mut left = Duration::from_millis(ms.clamp(2_000, 60_000)) * if occupied { 2 } else { 1 };
        let mut delay = Duration::from_millis(10);
        loop {
            match self.share.read(name, ENTRY_LIMIT) {
                Ok(Some(bytes)) => return Ok(bytes),
                Ok(None) if left.is_zero() => return Err(format!("the winning file {name} is not visible")),
                Err(why) if left.is_zero() => return Err(why),
                _ => {}
            }
            self.share.look_again(name);
            let pause = delay.min(left);
            self.share.pause(pause);
            left -= pause;
            delay = (delay * 2).min(Duration::from_millis(250));
        }
    }
}
