//! Ownership is ordered by the same no-replace publications as model edits.
//! A writer name identifies a process. The author is only the name displayed to people.

use super::*;
use crate::central::ChangeSummary;
use std::time::Instant;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Lease {
    pub writer: String,
    pub author: String,
    pub version: u64,
}

/// Versions identify the precise grants that a release or a break gives up.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Ownership {
    pub writer: String,
    pub grants: BTreeMap<Guid, u64>,
}

pub(super) struct PendingRelease {
    author: String,
    requested: BTreeSet<Guid>,
    grants: BTreeMap<Guid, u64>,
    version: u64,
    nonce: String,
    bytes: Vec<u8>,
    won: Option<bool>,
}

impl Entry {
    pub(super) fn check_shape(&self) -> Result<(), String> {
        let c = &self.change;
        if c.kind == Kind::Commit {
            if c.ownership.is_some() || c.batch.is_none() || c.delta.is_none() {
                return Err(format!("invalid model commit at central version {}", c.version));
            }
            return Ok(());
        }
        let change = c.ownership.as_ref().ok_or("missing central ownership change")?;
        local::validate_writer(&change.writer)?;
        if c.base.checked_add(1) != Some(c.version)
            || c.batch.is_some()
            || c.delta.is_some()
            || !c.results.is_empty()
            || !c.touched.is_empty()
            || !c.settings.is_empty()
            || change.grants.is_empty()
            || (change.writer == self.writer) == (c.kind == Kind::Break)
            || change.grants.values().any(|&v| if c.kind == Kind::Lease { v != c.version } else { v == 0 || v >= c.version })
        {
            return Err(format!("invalid ownership entry at central version {}", c.version));
        }
        Ok(())
    }
}

impl<S: Share> Folder<S> {
    /// Report a failure while this writer still has grants, including a worker that stopped entirely.
    pub fn heartbeat_health(&self) -> Result<(), String> {
        if self.leases.values().any(|lease| lease.writer == self.writer) {
            self.heartbeat.as_ref().ok_or("the lease heartbeat is missing. Request the lease again")?.health()?;
        }
        Ok(())
    }

    pub fn leases(&self) -> &BTreeMap<Guid, Lease> {
        &self.leases
    }

    /// The caller can report loss of ownership even if a later commit deleted the element.
    pub fn take_breaks(&mut self) -> Vec<Guid> {
        std::mem::take(&mut self.lost)
    }

    pub fn changes(&mut self, since: u64, filter: Option<Kind>) -> Result<Vec<ChangeSummary>, String> {
        self.refresh()?;
        self.include_base(since)?;
        let changes = self.central.changes_since(since).ok_or("central version is outside the retained history")?;
        Ok(changes.iter().filter(|c| filter.is_none_or(|k| k == c.kind)).map(ChangeSummary::from).collect())
    }

    pub(super) fn foreign_holds(&self) -> BTreeMap<Guid, String> {
        self.leases.iter().filter(|(_, l)| l.writer != self.writer).map(|(&g, l)| (g, l.author.clone())).collect()
    }

    /// Validate the entry against the grants at the preceding version before touching the map.
    pub(super) fn validate_grants(&self, entry: &Entry, model: &Model) -> Result<(), String> {
        let change = &entry.change;
        let Some(action) = &change.ownership else {
            let before = &self.central.head.elements;
            let after = &model.elements;
            for (&guid, lease) in &self.leases {
                // Check the applied delta as well as the declared touches. An omitted
                // touch cannot hide a change, removal or reassignment of a leased GUID.
                if lease.writer != entry.writer
                    && (change.touched.contains(&guid) || before.id(guid) != after.id(guid) || before.get(guid) != after.get(guid))
                {
                    return Err(format!(
                        "central version {} changes {guid}, which {} holds in another session",
                        change.version, lease.author
                    ));
                }
            }
            return Ok(());
        };
        for (&guid, &version) in &action.grants {
            let current = self.leases.get(&guid);
            let valid = if change.kind == Kind::Lease {
                current.is_none() && self.central.head.elements.id(guid).is_some()
            } else {
                current.is_some_and(|l| l.writer == action.writer && l.version == version)
            };
            if !valid {
                return Err(format!("ownership of {guid} disagrees with central version {}", change.version));
            }
        }
        Ok(())
    }

    pub(super) fn apply_grants(&mut self, change: &Changeset, model: &Model) {
        let Some(action) = &change.ownership else {
            self.leases.retain(|guid, _| model.elements.id(*guid).is_some());
            return;
        };
        for (&guid, &version) in &action.grants {
            if change.kind == Kind::Lease {
                self.leases.insert(guid, Lease { writer: action.writer.clone(), author: change.author.clone(), version });
            } else {
                if change.kind == Kind::Break && action.writer == self.writer {
                    self.lost.push(guid);
                }
                self.leases.remove(&guid);
            }
        }
    }

    pub(super) fn remember_release(&mut self, requested: BTreeSet<Guid>, entry: Entry, bytes: Vec<u8>) {
        // The entry's shape has already been checked before publication.
        let Some(ownership) = entry.change.ownership else { return };
        self.pending_release = Some(PendingRelease {
            author: entry.change.author,
            requested,
            grants: ownership.grants,
            version: entry.change.version,
            nonce: entry.nonce,
            bytes,
            won: None,
        });
    }

    pub(super) fn observe_release(&mut self, version: u64, bytes: &[u8]) {
        if let Some(pending) = &mut self.pending_release
            && pending.version == version
        {
            // The complete entry includes the writer and nonce as well as the exact grants.
            pending.won = Some(pending.bytes == bytes);
        }
    }

    fn resume_release(&mut self, author: &str, requested: &BTreeSet<Guid>) -> Result<Option<PendingRelease>, String> {
        let Some(pending) = &self.pending_release else { return Ok(None) };
        let version = pending.version;
        if pending.author != author || &pending.requested != requested {
            return Err(format!("retry the original release for central version {version} before releasing different grants"));
        }
        if pending.won.is_none() {
            self.retry_ownership(version, pending.nonce.clone(), pending.bytes.clone())?;
        }
        Ok(self.pending_release.take())
    }

    fn retry_ownership(&mut self, version: u64, nonce: String, bytes: Vec<u8>) -> Result<(), String> {
        let winner = self.try_entry(version, &nonce, &bytes).map_err(|_| SubmitError::Unknown { version, nonce }.to_string())?;
        let won = winner.is_none();
        let bytes = winner.unwrap_or(bytes);
        self.take(Entry::parse(&bytes, version, Some(&self.previous))?, &bytes)?;
        if won {
            self.after_publication();
        }
        Ok(())
    }

    fn publish_grants(
        &mut self,
        author: &str,
        kind: Kind,
        writer: String,
        grants: BTreeMap<Guid, u64>,
        receipt: PublicationReceipt<'_>,
    ) -> Result<bool, String> {
        let base = self.version();
        let change = Changeset {
            version: base.checked_add(1).ok_or("central version number exhausted")?,
            base,
            kind,
            ownership: Some(Ownership { writer, grants }),
            author: author.into(),
            made_in: MadeIn::default(),
            touched: BTreeSet::new(),
            settings: BTreeSet::new(),
            batch: None,
            results: Vec::new(),
            delta: None,
        };
        self.publish(change, self.central.head(), &random_id()?, receipt).map_err(String::from)
    }

    /// Empty selects all grants belonging to this writer.
    pub fn release(&mut self, author: &str, guids: &[Guid]) -> Result<u64, String> {
        let requested: BTreeSet<_> = guids.iter().copied().collect();
        let mut original_grants = None;
        for _ in 0..RACES {
            // Allow a holder to give back leases even when its heartbeat cannot be written.
            self.refresh_log()?;
            // The edit rolled back locally, but its lease may still be hidden on the share.
            // Settle that exact slot before concluding there is nothing to release.
            if let Some((version, nonce, bytes)) = self.pending_borrow.clone() {
                self.retry_ownership(version, nonce, bytes)?;
                continue;
            }
            if let Some(previous) = self.resume_release(author, &requested)? {
                if previous.won == Some(true) {
                    return Ok(previous.version);
                }
                original_grants = Some(previous.grants);
            }
            let grants = if let Some(original) = &original_grants {
                // A competing entry can change a grant before the retry catches up.
                for (&guid, &version) in original {
                    if self.leases.get(&guid).is_none_or(|held| held.writer != self.writer || held.version != version) {
                        return Err(format!("the original lease for {guid} changed before the release could be retried"));
                    }
                }
                original.clone()
            } else if requested.is_empty() {
                self.leases.iter().filter(|(_, held)| held.writer == self.writer).map(|(&guid, held)| (guid, held.version)).collect()
            } else {
                let mut grants = BTreeMap::new();
                for guid in &requested {
                    let held = self.leases.get(guid).ok_or_else(|| format!("no current lease for {guid}"))?;
                    if held.writer != self.writer {
                        return Err(format!("{} holds {guid} in another session", held.author));
                    }
                    grants.insert(*guid, held.version);
                }
                grants
            };
            if grants.is_empty() {
                // They may be gone because of another writer's entry, which has to survive a power cut too.
                self.settle(self.version())?;
                return Ok(self.version());
            }
            if self.publish_grants(author, Kind::Release, self.writer.clone(), grants, PublicationReceipt::Release(&requested))? {
                return Ok(self.version());
            }
        }
        Err("central folder is busy. Pull and retry release".into())
    }
}

impl<S: Share + 'static> Folder<S> {
    /// A working copy must not claim an element another writer has changed since its base.
    pub(in crate::central) fn lease_for_edit(&mut self, author: &str, base: u64, guids: &BTreeSet<Guid>) -> Result<u64, String> {
        self.acquire(author, guids, Some(base), Instant::now)
    }

    /// Try to borrow all selected elements. Repeated attempts observe unchanged heartbeat
    /// counters on this reader's clock. A break is published separately from the new grant.
    pub fn lease(&mut self, author: &str, guids: &[Guid]) -> Result<u64, String> {
        self.acquire(author, &guids.iter().copied().collect(), None, Instant::now)
    }

    #[cfg(test)]
    pub(super) fn lease_at(&mut self, author: &str, guids: &[Guid], now: Instant) -> Result<u64, String> {
        self.lease_with_clock(author, guids, || now)
    }

    #[cfg(test)]
    pub(super) fn lease_with_clock(&mut self, author: &str, guids: &[Guid], now: impl Fn() -> Instant) -> Result<u64, String> {
        self.acquire(author, &guids.iter().copied().collect(), None, now)
    }

    fn acquire(&mut self, author: &str, requested: &BTreeSet<Guid>, base: Option<u64>, now: impl Fn() -> Instant) -> Result<u64, String> {
        if requested.is_empty() {
            return Err("select at least one element to lease".into());
        }
        for _ in 0..RACES {
            self.refresh_log()?;
            if let Some(base) = base {
                self.include_base(base)?;
                let changes = self.central.changes_since(base).ok_or("the working copy is out of date. Reload before editing")?;
                for change in changes {
                    if let Some(guid) = change.touched.intersection(requested).next() {
                        return Err(format!(
                            "{} changed {guid} in central version {}. Reload before editing",
                            change.author, change.version
                        ));
                    }
                }
            }
            let version = self.version().checked_add(1).ok_or("central version number exhausted")?;
            let mut grants = BTreeMap::new();
            let mut expired = BTreeMap::<String, BTreeMap<Guid, u64>>::new();
            let mut blocked = None;
            for &guid in requested {
                if self.central.head.elements.id(guid).is_none() {
                    return Err(format!("no element with GUID {guid} at the central head"));
                }
                match self.leases.get(&guid) {
                    None => {
                        grants.insert(guid, version);
                    }
                    Some(lease) if lease.writer == self.writer => {}
                    Some(lease) => {
                        // Observe all requested grants even if another writer's share read fails.
                        match self.observations.expired(&self.share, &lease.writer, lease.version, &now) {
                            Ok(true) => {
                                expired.entry(lease.writer.clone()).or_default().insert(guid, lease.version);
                            }
                            Ok(false) => {
                                blocked.get_or_insert_with(|| format!("{} holds {guid} in another session", lease.author));
                            }
                            Err(why) => {
                                blocked = Some(format!("cannot verify the heartbeat for {} on {guid}: {why}", lease.author));
                            }
                        }
                    }
                }
            }
            if let Some(reason) = blocked {
                return Err(reason);
            }
            if let Some((writer, stale)) = expired.pop_first() {
                // Both a lost race and a successful break require checking the new log head.
                self.publish_grants(author, Kind::Break, writer, stale, PublicationReceipt::None)?;
                continue;
            }
            if let Some(beat) = &self.heartbeat
                && beat.is_running()
            {
                beat.update_author(author)?;
                beat.health()?;
            } else {
                self.heartbeat = Some(heartbeat::Heartbeat::start(self.share.clone(), &self.writer, author)?);
            }
            if grants.is_empty() {
                return Ok(self.version());
            }
            let receipt = if base.is_some() { PublicationReceipt::Borrow } else { PublicationReceipt::None };
            if self.publish_grants(author, Kind::Lease, self.writer.clone(), grants, receipt)? {
                return Ok(self.version());
            }
        }
        Err("central folder is busy. Pull and retry the lease".into())
    }
}
