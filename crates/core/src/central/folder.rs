//! A central authority backed by immutable, numbered files. Any writer can prepare the
//! next version. Only publication of the complete entry commits it.

use crate::ids::Guid;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::Arc;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use super::{Accepted, Batch, Central, Changeset, Limits, MadeIn, Rejected};
use crate::cowork::Delta;
use crate::model::{FORMAT, Model};

mod claim;
pub use claim::Claim;
mod content;
#[cfg(test)]
mod fake;
pub(crate) mod files;
mod heartbeat;
mod local;
pub use content::content_name;
#[cfg(test)]
mod lease_tests;
mod leases;
pub use leases::{Lease, Ownership};
mod publication;
pub use publication::{PublishError, SubmitError};
mod snapshot;
#[cfg(test)]
mod tests;

pub use local::{LocalShare, probe};

/// The newest layout. [`Claim`] lists them all.
const FOLDER_FORMAT: u32 = 2;
const APP: &str = env!("CARGO_PKG_VERSION");
/// Until FORMAT 21 ships, the package version alone cannot distinguish incompatible builds.
pub const BUILD: &str = env!("BIMCRAFT_BUILD_ID");
const EVERY: u64 = 100;
const SMALL: u64 = 16 * 1024;
const ENTRY_LIMIT: u64 = 16 * 1024 * 1024;
const RACES: usize = 64;
const RECOVERY_ENTRIES: u64 = 1024;
const RECOVERY_BYTES: u64 = 64 << 20;

/// All paths are relative to one folder. A share may delay visibility or lose the reply
/// to a successful operation. Exclusive publication of a complete file must be reliable.
pub trait Share: Clone + Send + Sync {
    fn project_root(&self) -> Result<Option<std::path::PathBuf>, String> {
        Ok(None)
    }
    /// Claim names the way this folder records from now on.
    fn adopt(&mut self, _claim: Claim) {}
    fn prepare(&self, _writer: &str) -> Result<(), String> {
        Ok(())
    }
    fn read(&self, name: &str, limit: u64) -> Result<Option<Vec<u8>>, String>;
    /// An oversized heartbeat counts as a malformed sample. A read failure carries no evidence of inactivity.
    fn read_heartbeat(&self, name: &str) -> Result<Option<Vec<u8>>, String> {
        self.read(name, SMALL)
    }
    /// True if this writer claimed the name. Never replace an existing file. False means that a complete file which
    /// survives a power cut already has the name, so whatever is published next can rely on it.
    fn publish(&self, writer: &str, name: &str, bytes: &[u8]) -> Result<bool, String>;
    /// Implementations that stage locally can identify errors before the first publication attempt.
    fn publish_entry(&self, writer: &str, name: &str, bytes: &[u8]) -> Result<bool, PublishError> {
        self.publish(writer, name, bytes).map_err(PublishError::Uncertain)
    }
    /// Stop relying on a cached answer that this name is missing.
    fn look_again(&self, _name: &str) {}
    /// Make sure that an entry survives a power cut. Fails if it is gone, as after a power cut that came too soon.
    fn make_durable(&self, _name: &str) -> Result<(), String> {
        Ok(())
    }
    fn pause(&self, delay: std::time::Duration) {
        std::thread::sleep(delay);
    }
    /// Only for hints that may safely be lost.
    fn replace(&self, writer: &str, name: &str, bytes: &[u8]) -> Result<(), String>;
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Head {
    folder_format: u32,
    format: u32,
    app: String,
    min_app: String,
    version: u64,
    snapshot: u64,
}

impl Head {
    fn new(claim: Claim, version: u64, snapshot: u64) -> Self {
        Self { folder_format: claim.layout(), format: FORMAT, app: APP.into(), min_app: BUILD.into(), version, snapshot }
    }

    fn check(&self) -> Result<Claim, String> {
        let claim = compatible(self.folder_format, self.format, &self.app, &self.min_app)?;
        if self.snapshot > self.version || !self.snapshot.is_multiple_of(EVERY) {
            return Err("invalid snapshot version in central folder".into());
        }
        Ok(claim)
    }
}

fn compatible(layout: u32, format: u32, app: &str, build: &str) -> Result<Claim, String> {
    match Claim::of(layout) {
        Some(claim) if format == FORMAT && app == APP && build == BUILD => Ok(claim),
        _ => Err(format!(
            "incompatible central folder (layout {layout}, format {format}, app {app}, build {build}). This build requires layout 1 to {FOLDER_FORMAT}, format {FORMAT}, app {APP}, build {BUILD}"
        )),
    }
}

/// The way a project's first record says its folder claims names, before any check of the build.
fn recorded_claim(share: &impl Share) -> Result<Option<Claim>, String> {
    let Some(bytes) = share.read(&record(0), ENTRY_LIMIT)? else { return Ok(None) };
    let meta: serde_json::Value = parse(&bytes, "central snapshot record")?;
    let layout = meta["head"]["folder_format"].as_u64().and_then(|layout| u32::try_from(layout).ok());
    layout.and_then(Claim::of).map(Some).ok_or_else(|| format!("this central folder is not in layout 1 to {FOLDER_FORMAT}"))
}

/// The immutable companion to an ordinary project snapshot. Even at version zero
/// a reader can check compatibility when HEAD is absent or only partly visible.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Checkpoint {
    head: Head,
    sha256: String,
    anchor: String,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    leases: BTreeMap<Guid, Lease>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    links: BTreeMap<String, String>,
}

struct Restored {
    claim: Claim,
    central: Central,
    previous: String,
    leases: BTreeMap<Guid, Lease>,
}

#[derive(Serialize, Deserialize, PartialEq, Eq, Clone, Copy, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Commit,
    Lease,
    Release,
    Break,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    folder_format: u32,
    format: u32,
    app: String,
    build: String,
    writer: String,
    nonce: String,
    prev: String,
    // A separate object lets serde reject unknown fields without buffering an entire flattened delta.
    change: Changeset,
}

impl Entry {
    fn parse(bytes: &[u8], version: u64, previous: Option<&str>) -> Result<Self, String> {
        let entry: Self = parse(bytes, &format!("central version {version}"))?;
        compatible(entry.folder_format, entry.format, &entry.app, &entry.build)?;
        local::validate_writer(&entry.writer)?;
        entry.check_shape()?;
        if entry.change.version != version
            || entry.change.base >= version
            || entry.nonce.len() != 32
            || !entry.nonce.bytes().all(|c| c.is_ascii_hexdigit())
            || previous.is_some_and(|p| p != entry.prev)
        {
            return Err(format!("invalid central log entry or broken hash chain at version {version}"));
        }
        Ok(entry)
    }
}

fn parse<T: DeserializeOwned>(bytes: &[u8], what: &str) -> Result<T, String> {
    serde_json::from_slice(bytes).map_err(|why| format!("{what}: {why}"))
}

fn json(value: &impl Serialize, limit: u64) -> Result<Vec<u8>, String> {
    let bytes = serde_json::to_vec(value).map_err(|e| e.to_string())?;
    if bytes.len() as u64 > limit {
        return Err(format!("central record exceeds the {limit} byte limit"));
    }
    Ok(bytes)
}

fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write;
    let mut result = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        let _ = write!(result, "{b:02x}");
    }
    result
}

fn hash(bytes: &[u8]) -> String {
    hex(ring::digest::digest(&ring::digest::SHA256, bytes).as_ref())
}

fn random_id() -> Result<String, String> {
    let mut id = [0; 16];
    getrandom::fill(&mut id).map_err(|e| format!("cannot identify this central writer: {e}"))?;
    Ok(hex(&id))
}

fn log(version: u64) -> String {
    format!("log/{version:020}.json")
}
fn project(version: u64) -> String {
    format!("snapshots/{version:020}.bimc")
}
fn record(version: u64) -> String {
    format!("snapshots/{version:020}.json")
}

/// A client-side authority with a verified prefix of the shared log.
pub struct Folder<S = LocalShare> {
    share: S,
    claim: Claim,
    writer: String,
    central: Central,
    /// Full-history deltas whose content must be read from the share before applying them.
    referenced_deltas: BTreeMap<u64, Arc<Delta>>,
    pending: Option<publication::Pending>,
    pending_release: Option<leases::PendingRelease>,
    pending_borrow: Option<(u64, String, Vec<u8>)>,
    previous: String,
    snapshot: u64,
    /// The newest version this writer knows to survive a power cut.
    durable: Option<u64>,
    leases: BTreeMap<Guid, Lease>,
    heartbeat: Option<heartbeat::Heartbeat>,
    observations: heartbeat::Observations,
    lost: Vec<Guid>,
}

enum PublicationReceipt<'a> {
    None,
    Commit(&'a Accepted),
    Borrow,
    Release(&'a BTreeSet<Guid>),
}

impl Folder<LocalShare> {
    /// Initialize an existing directory on a filesystem that passes the publication probe.
    pub fn create_at(path: &Path, model: Model) -> Result<Self, String> {
        Self::create(LocalShare::new(path), &random_id()?, model)
    }

    /// Check compatibility and catch up before probing the share or staging any files.
    pub fn open_at(path: &Path) -> Result<Self, String> {
        Self::open(LocalShare::new(path), &random_id()?)
    }
}

impl<S: Share> Folder<S> {
    /// Create version zero, with the same exclusivity as a later log entry.
    pub fn create(share: S, writer: &str, model: Model) -> Result<Self, String> {
        Self::create_claiming(share, writer, model, Claim::default())
    }

    fn create_claiming(mut share: S, writer: &str, model: Model, claim: Claim) -> Result<Self, String> {
        local::validate_writer(writer)?;
        share.adopt(claim);
        for name in ["HEAD".to_string(), record(0), log(1)] {
            if share.read(&name, if name == log(1) { ENTRY_LIMIT } else { SMALL })?.is_some() {
                return Err("this central folder already contains a project".into());
            }
        }
        let central = Central::new(model)?;
        let bytes = snapshot::encode(&central.head)?;
        let previous = hash(&bytes);
        let meta = Checkpoint {
            head: Head::new(claim, 0, 0),
            sha256: previous.clone(),
            anchor: previous.clone(),
            leases: BTreeMap::new(),
            links: BTreeMap::new(),
        };
        // An interrupted creator may already have published the project, without its
        // build record. Only the exact same bytes can complete that initialization.
        if share.read(&project(0), snapshot::LIMIT)?.is_some_and(|won| won != bytes) {
            return Err("another project is already staged at version zero".into());
        }
        share.prepare(writer)?;
        if !share.publish(writer, &project(0), &bytes)? && share.read(&project(0), snapshot::LIMIT)?.as_ref() != Some(&bytes) {
            return Err("another writer already initialized the central folder".into());
        }
        if !share.publish(writer, &record(0), &json(&meta, SMALL)?)? {
            return Err("another writer already initialized the central folder".into());
        }
        let folder = Self {
            share,
            claim,
            writer: writer.into(),
            central,
            referenced_deltas: BTreeMap::new(),
            pending: None,
            pending_release: None,
            pending_borrow: None,
            previous,
            snapshot: 0,
            durable: Some(0),
            leases: BTreeMap::new(),
            heartbeat: None,
            observations: Default::default(),
            lost: Vec::new(),
        };
        folder.hint();
        Ok(folder)
    }

    /// The newest complete checkpoint named by HEAD, or the initial one.
    /// Always probe forward, even if HEAD names this exact version.
    pub fn open(mut share: S, writer: &str) -> Result<Self, String> {
        local::validate_writer(writer)?;
        let hint = Self::read_hint(&share)?;
        let requested = hint.as_ref().map_or(0, |h| h.snapshot);
        let known = hint.as_ref().map_or(0, |h| h.version);
        let mut checkpoint = Self::checkpoint(&share, requested)?;
        if requested != 0 && checkpoint.is_none() {
            checkpoint = Self::checkpoint(&share, 0)?;
        }
        let Restored { claim, central, previous, leases } =
            checkpoint.ok_or_else(|| "the central folder has no complete initial snapshot".to_string())?;
        share.adopt(claim);
        let snapshot = central.version();
        let mut folder = Self {
            share,
            claim,
            writer: writer.into(),
            central,
            referenced_deltas: BTreeMap::new(),
            pending: None,
            pending_release: None,
            pending_borrow: None,
            previous,
            snapshot,
            durable: None,
            leases,
            heartbeat: None,
            observations: Default::default(),
            lost: Vec::new(),
        };
        folder.read_through(known)?;
        folder.share.prepare(writer)?;
        Ok(folder)
    }

    fn checkpoint(share: &S, version: u64) -> Result<Option<Restored>, String> {
        let Some(data) = share.read(&record(version), ENTRY_LIMIT)? else { return Ok(None) };
        let meta: Checkpoint = parse(&data, "central snapshot record")?;
        let claim = meta.head.check()?;
        if meta.head.version != version || meta.head.snapshot != version {
            return Err(format!("central snapshot {version} has the wrong version"));
        }
        let Some(bytes) = share.read(&project(version), snapshot::LIMIT)? else { return Ok(None) };
        if hash(&bytes) != meta.sha256 {
            return Err(format!("central snapshot {version} failed its SHA-256 check"));
        }
        let anchor = if version == 0 {
            meta.sha256
        } else {
            let Some(entry) = share.read(&log(version), ENTRY_LIMIT)? else { return Ok(None) };
            Entry::parse(&entry, version, None)?;
            hash(&entry)
        };
        if meta.anchor != anchor {
            return Err(format!("central snapshot {version} does not match the log"));
        }
        let mut model = snapshot::decode(&bytes)?;
        content::load_links(share, meta.links, &mut model)?;
        for (&guid, lease) in &meta.leases {
            local::validate_writer(&lease.writer)?;
            if lease.version == 0 || lease.version > version || model.elements.id(guid).is_none() {
                return Err(format!("invalid lease in snapshot {version} for {guid}"));
            }
        }
        Ok(Some(Restored { claim, central: Central::resume(model, version, Limits::default()), previous: anchor, leases: meta.leases }))
    }

    pub fn central(&self) -> &Central {
        &self.central
    }
    pub fn version(&self) -> u64 {
        self.central.version()
    }
    pub fn writer(&self) -> &str {
        &self.writer
    }

    fn read_hint(share: &S) -> Result<Option<Head>, String> {
        let Some(bytes) = share.read("HEAD", SMALL)? else { return Ok(None) };
        let Ok(value) = serde_json::from_slice::<serde_json::Value>(&bytes) else { return Ok(None) };
        if value["folder_format"].as_u64().is_some_and(|v| v > u64::from(FOLDER_FORMAT))
            || value["format"].as_u64().is_some_and(|v| v > u64::from(FORMAT))
        {
            return Err("this central folder was saved by a newer BIMCraft".into());
        }
        let Ok(head) = serde_json::from_value::<Head>(value) else { return Ok(None) };
        head.check()?;
        Ok(Some(head))
    }

    fn hint(&self) {
        if let Ok(bytes) = json(&Head::new(self.claim, self.version(), self.snapshot), SMALL) {
            let _ = self.share.replace(&self.writer, "HEAD", &bytes);
        }
    }

    /// Checkpoint and hint failures after publication cannot turn a commit into a rejection.
    fn save_checkpoint(&mut self) -> Result<(), String> {
        let v = self.version();
        let links = content::save_links(&self.share, &self.writer, &self.central.head)?;
        let mut project_only = (*self.central.head).clone();
        project_only.loaded.clear();
        let bytes = snapshot::encode(&project_only)?;
        let name = project(v);
        let sha256 = if self.share.publish(&self.writer, &name, &bytes)? {
            hash(&bytes)
        } else {
            // Different writers can use different container timestamps. Bind the bytes that actually won.
            let won = self.share.read(&name, snapshot::LIMIT)?.ok_or("snapshot is not visible yet")?;
            if snapshot::decode(&won)? != project_only {
                return Err(format!("snapshot {v} has different contents"));
            }
            hash(&won)
        };
        let meta =
            Checkpoint { head: Head::new(self.claim, v, v), sha256, anchor: self.previous.clone(), leases: self.leases.clone(), links };
        let record_bytes = json(&meta, ENTRY_LIMIT)?;
        if !self.share.publish(&self.writer, &record(v), &record_bytes)? && self.winner(&record(v))? != record_bytes {
            return Err(format!("snapshot {v} has different ownership or contents"));
        }
        self.snapshot = v;
        Ok(())
    }

    /// Apply the folder's changes after `since` to a model at that version.
    /// Returns `None` when the version or the deltas are outside retained history.
    pub fn catch_up(&self, model: &Model, since: u64) -> Result<Option<Model>, String> {
        let Some(changes) = self.central.changes_since(since) else { return Ok(None) };
        let mut model = model.clone();
        for change in changes.iter().filter(|change| change.kind == Kind::Commit) {
            let Some(delta) = self.referenced_deltas.get(&change.version).or(change.delta.as_ref()) else { return Ok(None) };
            model = self.apply_delta(&model, change.version, delta)?;
        }
        Ok(Some(model))
    }

    fn apply_delta(&self, model: &Model, version: u64, delta: &Delta) -> Result<Model, String> {
        content::apply(&self.share, model, delta).map_err(|why| format!("version {version}: {why}"))
    }

    fn take_referenced_delta(change: &mut Changeset) -> Option<Arc<Delta>> {
        if change.delta.as_deref().is_some_and(content::has_references) { change.delta.take() } else { None }
    }

    fn commit(&mut self, mut change: Changeset, after: Arc<Model>) {
        // Observing the winner of the next slot resolves any uncertain first borrow.
        self.pending_borrow = None;
        self.apply_grants(&change, &after);
        if let Some(delta) = Self::take_referenced_delta(&mut change) {
            self.referenced_deltas.insert(change.version, delta);
        }
        self.central.commit(change, after);
        let cutoff = self.central.floor.max(self.version().saturating_sub(self.central.limits.full as u64));
        while self.referenced_deltas.first_key_value().is_some_and(|(&version, _)| version <= cutoff) {
            self.referenced_deltas.pop_first();
        }
    }

    fn take(&mut self, entry: Entry, bytes: &[u8]) -> Result<(), String> {
        // Writers who claim names in different ways could both win one.
        if entry.folder_format != self.claim.layout() {
            return Err(format!("central version {} was published for another folder layout", entry.change.version));
        }
        let after = if let Some(delta) = &entry.change.delta {
            Arc::new(self.apply_delta(&self.central.head, entry.change.version, delta)?)
        } else {
            self.central.head()
        };
        self.validate_grants(&entry, &after)?;
        self.observe_publication(entry.change.version, bytes);
        self.observe_release(entry.change.version, bytes);
        self.commit(entry.change, after);
        self.previous = hash(bytes);
        Ok(())
    }

    /// Catch up with the visible log. A stale directory listing cannot allow an overwrite.
    pub fn refresh(&mut self) -> Result<(), String> {
        self.refresh_log()?;
        self.heartbeat_health()
    }

    /// Catch up even when this writer cannot renew a lease. Status callers should also report heartbeat_health.
    pub fn refresh_log(&mut self) -> Result<(), String> {
        let known = Self::read_hint(&self.share)?.map_or(0, |h| h.version);
        self.read_through(known)
    }

    fn read_through(&mut self, known: u64) -> Result<(), String> {
        loop {
            let Some(v) = self.version().checked_add(1) else { return Ok(()) };
            let bytes = if v <= known {
                self.winner(&log(v)).map_err(|err| format!("missing central log version {v}: {err}"))?
            } else if let Some(bytes) = self.share.read(&log(v), ENTRY_LIMIT)? {
                bytes
            } else {
                return Ok(());
            };
            let entry = Entry::parse(&bytes, v, Some(&self.previous))?;
            if entry.writer == self.writer {
                // An attempt whose outcome is still open. It counts only once it survives a power cut.
                self.settle(v)?;
            }
            self.take(entry, &bytes)?;
        }
    }

    /// Make a version that is already in the folder survive a power cut.
    fn settle(&mut self, version: u64) -> Result<(), String> {
        if self.durable < Some(version) {
            self.share.make_durable(&if version == 0 { record(0) } else { log(version) })?;
            self.durable = Some(version);
        }
        Ok(())
    }

    /// Recover an older base on demand. A checkpoint saves replay work, but it does
    /// not change the conflict window. Follow the hash chain back from the known tip.
    pub(super) fn include_base(&mut self, base: u64) -> Result<(), String> {
        let c = &self.central;
        if base >= c.floor || c.version - base > (c.limits.log as u64).min(RECOVERY_ENTRIES) {
            return Ok(());
        }
        let mut previous = self.previous.clone();
        let mut missing = Vec::new();
        let mut referenced_deltas = BTreeMap::new();
        let mut budget = RECOVERY_BYTES;
        for v in (base + 1..=c.version).rev() {
            let bytes = self.winner(&log(v))?;
            // No partial history is installed. The authority returns Stale at the original floor.
            let Some(left) = budget.checked_sub(bytes.len() as u64) else { return Ok(()) };
            budget = left;
            if hash(&bytes) != previous {
                return Err(format!("broken central hash chain at version {v}"));
            }
            let entry = Entry::parse(&bytes, v, None)?;
            previous = entry.prev;
            if v <= c.floor {
                let mut change = entry.change;
                if c.version - v >= c.limits.full as u64 {
                    change.compact();
                } else if let Some(delta) = Self::take_referenced_delta(&mut change) {
                    referenced_deltas.insert(v, delta);
                }
                missing.push(change);
            }
        }
        self.central.log.splice(..0, missing.into_iter().rev());
        self.central.floor = base;
        self.referenced_deltas.append(&mut referenced_deltas);
        Ok(())
    }

    /// A borrowing copy cannot silently fall back to optimistic editing after a break.
    pub(super) fn submit_borrowed(
        &mut self,
        author: &str,
        base: u64,
        made_in: MadeIn,
        batch: Batch,
    ) -> Result<Result<Accepted, Rejected>, SubmitError> {
        self.submit_with(author, base, made_in, batch, true)
    }

    pub(super) fn owns(&self, guid: &Guid) -> bool {
        self.leases.get(guid).is_some_and(|lease| lease.writer == self.writer)
    }

    pub(super) fn needs_release(&self) -> bool {
        self.pending_borrow.is_some() || self.release_pending() || self.leases.values().any(|lease| lease.writer == self.writer)
    }

    pub(super) fn release_pending(&self) -> bool {
        self.pending_release.is_some()
    }

    pub fn submit(&mut self, author: &str, base: u64, batch: Batch) -> Result<Result<Accepted, Rejected>, SubmitError> {
        self.submit_in(author, base, MadeIn::default(), batch)
    }

    /// An inner rejection is a decision by the authority. A storage error can leave the
    /// outcome uncertain. Retry the identical batch with this writer or refresh and call take_recovered.
    pub fn submit_in(&mut self, author: &str, base: u64, made_in: MadeIn, batch: Batch) -> Result<Result<Accepted, Rejected>, SubmitError> {
        self.submit_with(author, base, made_in, batch, false)
    }

    fn submit_with(
        &mut self,
        author: &str,
        base: u64,
        made_in: MadeIn,
        batch: Batch,
        borrowing: bool,
    ) -> Result<Result<Accepted, Rejected>, SubmitError> {
        if let Some(accepted) = self.resume_submission(author, base, &made_in, &batch)? {
            return Ok(Ok(accepted));
        }
        let nonce = random_id()?;
        for _ in 0..RACES {
            self.refresh()?;
            self.include_base(base)?;
            let prepared = match self.central.prepare(
                author,
                base,
                made_in.clone(),
                batch.clone(),
                Some(self.foreign_holds()),
                self.share.project_root()?.as_deref(),
            ) {
                Ok(p) => p,
                Err(why) => return Ok(Err(why)),
            };
            let Some((change, after)) = prepared.change else { return Ok(Ok(prepared.reply)) };
            // Replay on a newer head can reach a dependent element that did not exist on the local copy.
            // Check the actual replay on every attempt, including after a lost publication race.
            if borrowing && let Some(guid) = change.touched.iter().find(|&&g| self.central.head.elements.id(g).is_some() && !self.owns(&g))
            {
                return Ok(Err(Rejected::Held {
                    error: format!("this edit needs a current borrow for {guid}. Review the changes before syncing"),
                }));
            }
            if self.publish(change, after, &nonce, PublicationReceipt::Commit(&prepared.reply))? {
                return Ok(Ok(prepared.reply));
            }
        }
        Err(SubmitError::Failed("central folder is busy. Pull and retry the pending work".into()))
    }

    fn publish(&mut self, change: Changeset, after: Arc<Model>, nonce: &str, receipt: PublicationReceipt<'_>) -> Result<bool, SubmitError> {
        if let Some(version) = self.pending_submission() {
            return Err(SubmitError::Failed(format!("resolve the outstanding push for version {version} first")));
        }
        let version = change.version;
        let mut entry = Entry {
            folder_format: self.claim.layout(),
            format: FORMAT,
            app: APP.into(),
            build: BUILD.into(),
            writer: self.writer.clone(),
            nonce: nonce.to_owned(),
            prev: self.previous.clone(),
            change,
        };
        entry.check_shape()?;
        self.validate_grants(&entry, &after)?;
        if let Some(delta) = &mut entry.change.delta {
            content::store(&self.share, &self.writer, Arc::make_mut(delta))?;
        }
        let bytes = json(&entry, ENTRY_LIMIT)?;
        // The writer of the version this one builds on may have stopped before its sync.
        self.settle(self.version())?;
        match self.try_entry(version, nonce, &bytes) {
            Ok(None) => {}
            Ok(Some(visible)) => {
                let winner = Entry::parse(&visible, version, Some(&self.previous))?;
                self.take(winner, &visible)?;
                return Ok(false);
            }
            Err(error @ SubmitError::Unknown { .. }) => {
                match receipt {
                    PublicationReceipt::Commit(reply) => self.pending = Some(publication::Pending { bytes, reply: reply.clone() }),
                    PublicationReceipt::Release(request) => self.remember_release(request.clone(), entry, bytes),
                    PublicationReceipt::Borrow => self.pending_borrow = Some((version, entry.nonce, bytes)),
                    PublicationReceipt::None => {}
                }
                return Err(error);
            }
            Err(error) => return Err(error),
        }
        self.observe_release(version, &bytes);
        self.commit(entry.change, after);
        self.previous = hash(&bytes);
        self.after_publication();
        Ok(true)
    }
}
