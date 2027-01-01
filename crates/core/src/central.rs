//! Central: one authority over a model that several agents edit at once, optimistically and in memory
//! (`docs/worksharing-agents.md`). An agent sends a [`Batch`] of commands with the version it last saw. The authority replays it
//! on a scratch copy of its head, works out the elements the replay changed (by GUID) and whether anything else changed, and
//! takes it only when none of that was changed by a batch it took after the agent's version, and the result passes
//! [`Model::check`]. Then the scratch copy is the new head, one version on. Anything else leaves the head as it was.
//!
//! Ownership is Co-Work's: what someone borrowed is held in the same map a Co-Work lease fills ([`Session::held`]), checked by
//! the same rule ([`crate::cowork::leased`]). Each version is logged with its result, as a Co-Work [`Delta`], beside the
//! commands that made it: a copy catches up by applying the deltas, never by replaying the commands, so a later version that
//! would run an old command differently can't make two copies differ. The commands stay for history.
//!
//! Every change still runs through [`Session::execute`], and the rules stay in [`Model::check`]. [`folder`] publishes
//! prepared changesets to a shared directory. [`BorrowingReplica`] checks ownership as a person edits a local
//! copy. The in-memory authority can still be used alone.

mod borrowing;
pub use borrowing::{BorrowingReplica, Synced};
pub mod folder;
mod replica;
mod revision;
use folder::{Kind, Ownership};

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::cowork::{Delta, ON_HOST};
use crate::engine::{Files, MadeIn, Session, dry_run_refuses, find, script_line};
use crate::ids::Guid;
use crate::model::{Element, Id, Model};

/// How many versions' models are kept for [`Central::model_at`] and [`Central::diff`], by default.
pub const RETAIN: usize = 256;
/// How many of the latest log entries keep their batch and results, by default; older ones keep what conflicts need.
pub const FULL: usize = 1024;
/// How many log entries are kept at most, by default. A batch based on a version older than the log reaches is [`Rejected::Stale`].
pub const LOG_LIMIT: usize = 65_536;

/// What [`Central`] keeps, in entries and models.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    /// Models kept, the head's among them (at least one).
    pub retain: usize,
    /// Log entries that keep their batch and results.
    pub full: usize,
    /// Log entries kept at all (at least one).
    pub log: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Limits { retain: RETAIN, full: FULL, log: LOG_LIMIT }
    }
}

/// What an agent submits: commands with their JSON params, or a script, whose lines may refer to earlier ones' replies
/// (`@name`, `$last`, `$-n`), which is how a batch names what it makes itself.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Batch {
    Commands(Vec<(String, Value)>),
    Script(String),
}

/// A batch the authority took, as its log holds it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Changeset {
    /// A model edit or an ownership change. Both advance the same version counter.
    pub kind: Kind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ownership: Option<Ownership>,
    /// The version it made.
    pub version: u64,
    /// The version its author submitted it against.
    pub base: u64,
    pub author: String,
    /// The phase and option it made things in.
    pub made_in: MadeIn,
    /// The batch as submitted; none once the entry is older than the log's full entries ([`Limits::full`]).
    pub batch: Option<Batch>,
    /// Each command's reply on the authority, with the ids it really gave; empty once the entry is compacted.
    pub results: Vec<Value>,
    /// The elements it made, changed or took away, by GUID; an element given another GUID is in by both.
    pub touched: BTreeSet<Guid>,
    /// What it changed besides the elements, each setting by entry ([`settings_touched`]): `types/wall/Generic 200`,
    /// `materials/Concrete`, `library/-7`, `units`.
    pub settings: BTreeSet<String>,
    /// What it changed, as a copy at the previous version takes it in ([`crate::cowork::apply`]).
    /// The delta is absent when the entry is compacted or when [`folder::Folder::catch_up`] resolves it from shared files.
    pub delta: Option<Arc<Delta>>,
}

impl Changeset {
    fn compact(&mut self) {
        self.batch = None;
        self.results = Vec::new();
        self.delta = None;
    }
}

/// A log entry's metadata for listing changes and ownership updates.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ChangeSummary {
    pub kind: Kind,
    pub ownership: Option<Ownership>,
    pub version: u64,
    pub base: u64,
    pub author: String,
    pub made_in: MadeIn,
    pub touched: BTreeSet<Guid>,
    pub settings: BTreeSet<String>,
}

impl From<&Changeset> for ChangeSummary {
    fn from(change: &Changeset) -> Self {
        Self {
            kind: change.kind,
            ownership: change.ownership.clone(),
            version: change.version,
            base: change.base,
            author: change.author.clone(),
            made_in: change.made_in.clone(),
            touched: change.touched.clone(),
            settings: change.settings.clone(),
        }
    }
}

/// What [`Central::submit`] says of a batch it took.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Accepted {
    /// The version it made; the head's version when it changed nothing (no version is made for that).
    pub version: u64,
    pub touched: BTreeSet<Guid>,
    pub settings: BTreeSet<String>,
    pub results: Vec<Value>,
    /// The batches taken after its base that it was replayed over, by version and author: what its author did not see.
    pub rebased_over: Vec<(u64, String)>,
}

/// Why [`Central::submit`] did not take a batch. The head is unchanged in each case.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub enum Rejected {
    /// The base is later than the head: no such version was given.
    Base { base: u64, head: u64 },
    /// The base is older than the log reaches, so what came after it can't be told: pull and submit again.
    Stale { base: u64, floor: u64 },
    /// A command a shared batch may not hold: unknown (or a plugin's), one that replaces the project, saves, undoes or redoes,
    /// works on Edit Group's state, touches a file, or has params that are not a JSON object.
    Refused { command: String, why: String },
    /// Another writer holds an affected element, or a borrowing copy lacks a required grant.
    Held { error: String },
    /// What the batch changed was changed by batches taken after its base: those (version and author), the GUIDs both
    /// changed, and the settings' entries both changed.
    Conflict { with: Vec<(u64, String)>, guids: BTreeSet<Guid>, settings: BTreeSet<String> },
    /// A command failed, or the result failed [`Model::check`]. `since` lists the batches taken after the base, by version and
    /// author: when it isn't empty, the failure may come from them, and pulling tells.
    Invalid { error: String, since: Vec<(u64, String)> },
}

/// What changed between two versions, by GUID ([`Central::diff`]).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct VersionDiff {
    pub made: Vec<Guid>,
    pub changed: Vec<Guid>,
    pub removed: Vec<Guid>,
    pub settings: BTreeSet<String>,
}

/// Preparation leaves the authority unchanged until the durable log slot is won.
struct Prepared {
    reply: Accepted,
    change: Option<(Changeset, Arc<Model>)>,
}

/// The authority: the head model, its version, the log of batches it took, and the models of the latest versions.
pub struct Central {
    head: Arc<Model>,
    version: u64,
    /// The version before the log's first entry: `log[i].version == floor + i + 1`.
    floor: u64,
    log: Vec<Changeset>,
    models: BTreeMap<u64, Arc<Model>>,
    limits: Limits,
    /// What is borrowed, by GUID, and by whom: the map a Co-Work lease fills ([`Session::held`]), here held until released.
    held: BTreeMap<Guid, String>,
    /// The full check a batch's result must pass: [`Model::check`], which a test may make stricter.
    #[cfg(test)]
    pub(crate) check: fn(&Model) -> Result<(), String>,
}

impl Central {
    /// The authority over `model`, at version 0, with the default [`Limits`]. The model must pass [`Model::check`].
    pub fn new(model: Model) -> Result<Central, String> {
        Central::with_limits(model, Limits::default())
    }

    /// [`Central::new`] keeping what `limits` says.
    pub fn with_limits(model: Model, limits: Limits) -> Result<Central, String> {
        model.check()?;
        Ok(Self::resume(model, 0, limits))
    }

    /// The caller has already checked the model when loading the snapshot.
    fn resume(model: Model, version: u64, limits: Limits) -> Self {
        let head = Arc::new(model);
        let limits = Limits { retain: limits.retain.max(1), full: limits.full, log: limits.log.max(1) };
        Central {
            models: BTreeMap::from([(version, Arc::clone(&head))]),
            head,
            version,
            floor: version,
            log: Vec::new(),
            limits,
            held: BTreeMap::new(),
            #[cfg(test)]
            check: Model::check,
        }
    }

    pub fn version(&self) -> u64 {
        self.version
    }

    /// The head model; cloning it is cheap.
    pub fn head(&self) -> Arc<Model> {
        Arc::clone(&self.head)
    }

    /// The version before the log's oldest entry: a base older than this is [`Rejected::Stale`].
    pub fn floor(&self) -> u64 {
        self.floor
    }

    /// Lends `author` the elements `guids` name, until [`Central::release`]: a batch of anyone else's that would change one is
    /// [`Rejected::Held`]. All or none: none is lent when one is someone else's already.
    pub fn borrow(&mut self, author: &str, guids: impl IntoIterator<Item = Guid>) -> Result<(), String> {
        let guids: Vec<Guid> = guids.into_iter().collect();
        if let Some((g, who)) = guids.iter().find_map(|g| self.held.get(g).filter(|w| *w != author).map(|w| (g, w))) {
            return Err(format!("{who} has {g} borrowed"));
        }
        for g in guids {
            self.held.insert(g, author.to_string());
        }
        Ok(())
    }

    /// Gives back what `author` borrowed.
    pub fn release(&mut self, author: &str) {
        self.held.retain(|_, who| who != author);
    }

    /// What is borrowed, by GUID, and by whom.
    pub fn held(&self) -> &BTreeMap<Guid, String> {
        &self.held
    }

    #[cfg(test)]
    fn full_check(&self, m: &Model) -> Result<(), String> {
        (self.check)(m)
    }

    #[cfg(not(test))]
    fn full_check(&self, m: &Model) -> Result<(), String> {
        m.check()
    }

    /// [`Central::submit_in`], making things in the project's first phase and no option.
    pub fn submit(&mut self, author: &str, base: u64, batch: Batch) -> Result<Accepted, Rejected> {
        self.submit_in(author, base, MadeIn::default(), batch)
    }

    /// Takes `batch` from `author`, who saw version `base`, making things in `made_in`'s phase and option; all of it or none.
    /// It runs on the head (never on the base), so a batch from an older version is rebased by running it again; what it
    /// changed is read off the result, the cascade's changes with it.
    pub fn submit_in(&mut self, author: &str, base: u64, made_in: MadeIn, batch: Batch) -> Result<Accepted, Rejected> {
        let prepared = self.prepare(author, base, made_in, batch, None, None)?;
        if let Some((entry, after)) = prepared.change {
            self.commit(entry, after);
        }
        Ok(prepared.reply)
    }

    fn prepare(
        &self,
        author: &str,
        base: u64,
        made_in: MadeIn,
        batch: Batch,
        foreign: Option<BTreeMap<Guid, String>>,
        root: Option<&std::path::Path>,
    ) -> Result<Prepared, Rejected> {
        if base > self.version {
            return Err(Rejected::Base { base, head: self.version });
        }
        if base < self.floor {
            return Err(Rejected::Stale { base, floor: self.floor });
        }
        let review = admit(&batch, root)?;
        let later = &self.log[(base - self.floor) as usize..];
        let since = || later.iter().filter(|c| c.kind == Kind::Commit).map(|c| (c.version, c.author.clone())).collect::<Vec<_>>();
        review.check(later).map_err(|error| Rejected::Invalid { error, since: since() })?;
        let mut scratch = Session::new();
        scratch.adopt((*self.head).clone());
        scratch.author = Some(author.to_string());
        scratch.no_files = true;
        if let Some(root) = root {
            folder::files::configure(&mut scratch, root);
        }
        scratch.make_in(made_in.clone());
        // A view on a sheet that someone else holds is left where it stands, rather than the batch refused.
        scratch.not_along = match &foreign {
            Some(held) => held.keys().copied().collect(),
            None => self.held.iter().filter(|(_, who)| *who != author).map(|(g, _)| *g).collect(),
        };
        let results = scratch
            .transaction("Script", |s| match &batch {
                Batch::Commands(list) => list
                    .iter()
                    .enumerate()
                    .map(|(i, (id, p))| s.execute(id, p).map_err(|e| format!("command {} ({id}): {e}", i + 1)))
                    .collect(),
                Batch::Script(text) => s.script(text),
            })
            .map_err(|error| Rejected::Invalid { error, since: since() })?;
        let (ids, changed_settings) = scratch.model.diff(&self.head);
        if ids.is_empty() && !changed_settings {
            return Ok(Prepared {
                change: None,
                reply: Accepted {
                    version: self.version,
                    touched: BTreeSet::new(),
                    settings: BTreeSet::new(),
                    results,
                    rebased_over: since(),
                },
            });
        }
        // The views on sheets the batch moved only for their drawings to stay still, as they stand on whichever head takes it.
        let along = scratch.along();
        // Ownership: Co-Work's own rule, over what the whole batch changed, the cascade's changes with it.
        if let Some(held) = foreign {
            // The folder has already excluded this writer. An equal display name
            // on a second machine must not grant ownership to the first machine.
            scratch.author = None;
            scratch.held = held;
        } else {
            scratch.held = self.held.clone();
        }
        if !scratch.held.is_empty() {
            crate::cowork::leased(&scratch, &self.head).map_err(|error| Rejected::Held { error })?;
        }
        let after = scratch.model;
        let mut touched = BTreeSet::new();
        // A shared nested instance's element is worked out from its host and its family on whichever head takes the batch: it
        // conflicts through them, never on its own. So does a viewport only moved along, through what its view shows.
        let derived = |m: &Model, id: Id| matches!(m.elements.get(id), Some(Element::Nested(_)));
        for id in ids.into_iter().filter(|id| !derived(&self.head, *id) && !derived(&after, *id) && !along.only(&self.head, &after, *id)) {
            touched.extend(self.head.elements.guid(id));
            touched.extend(after.elements.guid(id));
        }
        let delta = crate::cowork::delta(&self.head, &after).map_err(|error| Rejected::Invalid { error, since: since() })?;
        let settings = settings_touched(&self.head, &delta).map_err(|error| Rejected::Invalid { error, since: since() })?;
        let with: Vec<&Changeset> =
            later.iter().filter(|c| !overlap(&c.settings, &settings).is_empty() || !c.touched.is_disjoint(&touched)).collect();
        if !with.is_empty() {
            let guids = with.iter().flat_map(|c| c.touched.intersection(&touched).copied()).collect();
            let both = with.iter().flat_map(|c| overlap(&c.settings, &settings)).collect();
            return Err(Rejected::Conflict { with: with.iter().map(|c| (c.version, c.author.clone())).collect(), guids, settings: both });
        }
        if let Err(mut error) = self.full_check(&after) {
            if let Err(why) = self.full_check(&self.head) {
                error = match self.log.iter().rev().find(|entry| entry.kind == Kind::Commit) {
                    Some(entry) => format!("version {} by {} left the head invalid: {why}", entry.version, entry.author),
                    None => format!("the head is invalid, with no model commit in retained history: {why}"),
                };
            }
            return Err(Rejected::Invalid { error, since: since() });
        }
        let version = self
            .version
            .checked_add(1)
            .ok_or_else(|| Rejected::Invalid { error: "the central version number is exhausted".into(), since: since() })?;
        let entry = Changeset {
            kind: Kind::Commit,
            ownership: None,
            version,
            base,
            author: author.to_string(),
            made_in,
            batch: Some(batch),
            results: results.clone(),
            touched: touched.clone(),
            settings: settings.clone(),
            delta: Some(Arc::new(delta)),
        };
        Ok(Prepared { reply: Accepted { version, touched, settings, results, rebased_over: since() }, change: Some((entry, after)) })
    }

    /// `after` the head, one version on, logged as `entry`; then what the limits keep.
    fn commit(&mut self, entry: Changeset, after: Arc<Model>) {
        self.head = after;
        self.version += 1;
        self.log.push(entry);
        self.models.insert(self.version, Arc::clone(&self.head));
        while self.models.len() > self.limits.retain {
            self.models.pop_first();
        }
        if let Some(old) = self.log.len().checked_sub(self.limits.full.saturating_add(1)).and_then(|i| self.log.get_mut(i)) {
            old.compact();
        }
        if self.log.len() > self.limits.log {
            // A quarter at a time, so the log isn't shifted on every batch.
            let cut = (self.limits.log / 4).max(1).min(self.log.len());
            self.log.drain(..cut);
            self.floor += cut as u64;
        }
    }

    /// The batches taken after `version`, oldest first; none when `version` is later than the head or older than the log reaches.
    pub fn changes_since(&self, version: u64) -> Option<&[Changeset]> {
        if version > self.version || version < self.floor {
            return None;
        }
        self.log.get((version - self.floor) as usize..)
    }

    /// `model`, a copy at the version before `came`'s first, with each of `came`'s deltas applied in turn
    /// ([`crate::cowork::apply`]): what a copy does to catch up, the commands never run again. An error when an entry no
    /// longer keeps its delta, or one doesn't fit the copy.
    pub fn catch_up(model: &Model, came: &[Changeset]) -> Result<Model, String> {
        let mut m = model.clone();
        for c in came {
            if c.kind != Kind::Commit {
                continue;
            }
            let delta = c.delta.as_ref().ok_or_else(|| format!("version {} no longer keeps what it changed: read the head", c.version))?;
            m = crate::cowork::apply(&m, delta).map_err(|e| format!("version {}: {e}", c.version))?;
        }
        Ok(m)
    }

    /// The log, oldest first: who made each version, from what, and what it changed.
    pub fn history(&self) -> &[Changeset] {
        &self.log
    }

    /// The model of `version`, while it is kept ([`Limits::retain`]).
    pub fn model_at(&self, version: u64) -> Option<Arc<Model>> {
        self.models.get(&version).cloned()
    }

    /// What changed from version `from` to `to`, by GUID: none unless `from <= to` and both models are kept. Something made
    /// and taken away in between is neither.
    pub fn diff(&self, from: u64, to: u64) -> Option<VersionDiff> {
        if from > to || from < self.floor {
            return None;
        }
        let (a, b) = (self.model_at(from)?, self.model_at(to)?);
        let entries = self.log.get((from - self.floor) as usize..(to - self.floor) as usize)?;
        let candidates: BTreeSet<Guid> = entries.iter().flat_map(|c| c.touched.iter().copied()).collect();
        let mut out = VersionDiff { settings: entries.iter().flat_map(|c| c.settings.iter().cloned()).collect(), ..VersionDiff::default() };
        for g in candidates {
            match (a.elements.get(g), b.elements.get(g)) {
                (None, Some(_)) => out.made.push(g),
                (Some(_), None) => out.removed.push(g),
                (Some(x), Some(y)) if x != y => out.changed.push(g),
                _ => {}
            }
        }
        Some(out)
    }
}

/// The settings' key for a change that isn't by setting: another project, or another format of one. It meets every other.
pub const WHOLE: &str = "*";

/// The settings that hold entries by name (or id, or GUID), so a change to one entry meets only a change to the same one.
/// `types` holds them a level down, by category and name. Every other setting is one item.
const BY_ENTRY: &[&str] = &[
    "materials",
    "library",
    "pinned",
    "parameters",
    "dictionaries",
    "parameter_map",
    "view_filters",
    "view_templates",
    "phase_filters",
    "phase_overrides",
    "option_sets",
    "object_styles",
    "line_patterns",
    "line_styles",
    "fill_patterns",
    "region_types",
    "area_sets",
    "area_types",
    "text_types",
    "viewport_types",
    "dimension_types",
    "tag_types",
    "tag_defaults",
    "spot_coordinate_types",
    "grid_types",
    "detail_groups",
    "model_groups",
    "title_blocks",
    "title_values",
    "reinforcement",
    "print_sets",
    "publish_sets",
    "voltages",
    "distribution_systems",
    "wire_types",
    "demand_factors",
    "revision_numberings",
    "revision_systems",
];

/// What `delta`, from `before`, changed besides the elements: each setting by name, or for one that holds entries
/// ([`BY_ENTRY`], `types`, and Co-Work's heavy ones), each entry as `setting/entry` (`types/wall/Generic 200`); a linked model
/// as `links/path`. A delta of another project or format is [`WHOLE`].
pub fn settings_touched(before: &Model, delta: &Delta) -> Result<BTreeSet<String>, String> {
    let mut out = BTreeSet::new();
    let (settings, links, entries, dropped) = match delta {
        Delta::Elements { .. } => return Ok(out),
        Delta::Whole { .. } => return Ok(BTreeSet::from([WHOLE.to_string()])),
        Delta::Settings { settings, links, entries, dropped, .. } => (settings, links, entries, dropped),
    };
    // The settings as `before` has them, read once: a copy without its elements and heavy settings, which a key never needs.
    let was = if settings.is_empty() {
        serde_json::Map::new()
    } else {
        let mut m = before.clone();
        m.elements = Default::default();
        (m.images, m.pdfs, m.clouds, m.cads) = Default::default();
        m.families = Default::default();
        m.loaded = Default::default();
        match serde_json::to_value(&m).map_err(|e| e.to_string())? {
            Value::Object(o) => o,
            _ => serde_json::Map::new(),
        }
    };
    for (name, now) in settings {
        let depth = if name == "types" { 2 } else { usize::from(BY_ENTRY.contains(&name.as_str())) };
        split(name.clone(), was.get(name).unwrap_or(&Value::Null), now, depth, &mut out);
    }
    for (name, list) in entries {
        for entry in list.as_object().into_iter().flat_map(|o| o.keys()) {
            out.insert(format!("{name}/{entry}"));
        }
    }
    for (name, gone) in dropped {
        out.extend(gone.iter().map(|entry| format!("{name}/{entry}")));
    }
    out.extend(links.keys().map(|path| format!("links/{path}")));
    Ok(out)
}

/// The keys under `at` where `was` and `now` differ, `depth` levels into objects (and into a list of names, item by item);
/// one a file leaves out when empty reads as null, and counts as empty.
fn split(at: String, was: &Value, now: &Value, depth: usize, out: &mut BTreeSet<String>) {
    if was == now {
        return;
    }
    let empty = serde_json::Map::new();
    match (was, now) {
        _ if depth == 0 => {}
        (Value::Object(_) | Value::Null, Value::Object(_)) | (Value::Object(_), Value::Null) => {
            let (a, b) = (was.as_object().unwrap_or(&empty), now.as_object().unwrap_or(&empty));
            for k in a.keys().chain(b.keys()).collect::<BTreeSet<_>>() {
                split(format!("{at}/{k}"), a.get(k).unwrap_or(&Value::Null), b.get(k).unwrap_or(&Value::Null), depth - 1, out);
            }
            return;
        }
        (Value::Array(_) | Value::Null, Value::Array(_)) | (Value::Array(_), Value::Null)
            if was.as_array().into_iter().chain(now.as_array()).flatten().all(Value::is_string) =>
        {
            let none = Vec::new();
            let (a, b) = (was.as_array().unwrap_or(&none), now.as_array().unwrap_or(&none));
            for v in a.iter().filter(|v| !b.contains(v)).chain(b.iter().filter(|v| !a.contains(v))) {
                out.insert(format!("{at}/{}", v.as_str().unwrap_or_default()));
            }
            return;
        }
        _ => {}
    }
    out.insert(at);
}

/// The keys of `a` and `b` that meet: the same key, or one an entry of the other (`types/wall` and `types/wall/X`); and
/// [`WHOLE`] meets any.
fn overlap(a: &BTreeSet<String>, b: &BTreeSet<String>) -> BTreeSet<String> {
    if a.is_empty() || b.is_empty() {
        return BTreeSet::new();
    }
    if a.contains(WHOLE) || b.contains(WHOLE) {
        return BTreeSet::from([WHOLE.to_string()]);
    }
    let under = |x: &str, y: &str| x == y || x.strip_prefix(y).is_some_and(|rest| rest.starts_with('/'));
    a.iter().filter(|x| b.iter().any(|y| under(x, y) || under(y, x))).cloned().collect()
}

/// Whether a shared batch may hold each of its commands ([`Rejected::Refused`] when not). A script's line that doesn't read is
/// left for the run to report. The session's own fence ([`Session::no_files`]) stays on as the backstop.
fn admit(batch: &Batch, root: Option<&std::path::Path>) -> Result<revision::ReviewGuard, Rejected> {
    let mut review = revision::ReviewGuard::default();
    let folder = root.is_some();
    match batch {
        Batch::Commands(list) => {
            for (id, p) in list {
                admit_one(id, p, false, folder)?;
                review.observe(id, p);
            }
        }
        Batch::Script(text) => {
            for line in text.lines() {
                let Ok(Some(l)) = script_line(line) else { continue };
                let params = if l.params.trim().is_empty() {
                    json!({})
                } else {
                    match serde_json::from_str::<Value>(l.params) {
                        Ok(p) => p,
                        Err(_) => continue,
                    }
                };
                admit_one(l.command, &params, true, folder)?;
                review.observe(l.command, &params);
            }
        }
    }
    Ok(review)
}

/// A string a script reads as a reference to an earlier line's reply.
fn is_reference(v: &Value) -> bool {
    v.as_str().is_some_and(|s| (s.starts_with('@') && !s.starts_with("@@")) || (s.starts_with('$') && !s.starts_with("$$")))
}

fn admit_one(id: &str, params: &Value, script: bool, folder: bool) -> Result<(), Rejected> {
    let refused = |why: String| Err(Rejected::Refused { command: id.to_string(), why });
    let Some(c) = find(id) else {
        return refused("not one of BIMCraft's own commands: a shared batch holds no plugin's or unknown command".into());
    };
    let Some(map) = params.as_object() else {
        return refused("its params must be a JSON object".into());
    };
    if ON_HOST.contains(&c.id) {
        return refused("it works on a session's own state (undo, Edit Group), which no batch carries".into());
    }
    if let Some(what) = dry_run_refuses(c, params) {
        if folder {
            if let Err(why) = folder::files::check(c.id, params) {
                return refused(why);
            }
        } else {
            return refused(format!("it would {what}, which a shared batch never does"));
        }
    }
    if script && c.files == Files::Conditional && map.values().any(is_reference) {
        return refused("a reference in the params of a command that may touch a file".into());
    }
    Ok(())
}

/// A line of a replica's pending work, as it is sent: always named, so later lines can point at what it made.
#[derive(Clone, Debug)]
struct Line {
    name: String,
    command: String,
    params: Value,
}

/// An agent's own copy of the head, where it works ahead of the authority. What changed the copy is kept as pending lines,
/// rewritten so they replay on another head: strings that would read as references are escaped, names are kept apart, and an
/// element the pending work made is named through the reply that gave it, never by the id it got here.
pub struct Replica {
    pub author: String,
    staging: Option<folder::files::Staging>,
    version: u64,
    session: Session,
    /// The head this copy was taken from.
    base: Arc<Model>,
    lines: Vec<Line>,
    /// Each line's reply on this copy.
    replies: Vec<Value>,
    /// What the session made things in when the pending work began.
    pending_in: Option<MadeIn>,
    /// How many scripts the pending work holds, which keeps their names apart.
    scripts: usize,
    /// The elements the pending work made, by id and by GUID text: the reference that names each, or none when no reply holds it.
    made: BTreeMap<Id, Option<String>>,
    made_guids: BTreeMap<String, Option<String>>,
}

impl Replica {
    /// A copy of the authority's head, at its version.
    pub fn join(central: &Central, author: &str) -> Replica {
        let mut session = Session::new();
        session.adopt((*central.head()).clone());
        session.author = Some(author.to_string());
        session.no_files = true;
        Replica {
            author: author.to_string(),
            staging: None,
            version: central.version(),
            session,
            base: central.head(),
            lines: Vec::new(),
            replies: Vec::new(),
            pending_in: None,
            scripts: 0,
            made: BTreeMap::new(),
            made_guids: BTreeMap::new(),
        }
    }

    /// The version this copy was taken at.
    pub fn version(&self) -> u64 {
        self.version
    }

    /// The copy, with the pending work on it.
    pub fn model(&self) -> &Model {
        &self.session.model
    }

    /// What this copy makes things in now.
    pub fn made_in(&self) -> MadeIn {
        self.session.made_in()
    }

    /// The pending work, as the script a push sends.
    pub fn pending(&self) -> String {
        self.lines.iter().map(|l| format!("@{} = {} {}\n", l.name, l.command, l.params)).collect()
    }

    /// Each pending line's reply on this copy (after a pull, the replies of the replay).
    pub fn replies(&self) -> &[Value] {
        &self.replies
    }

    /// Runs a command on the copy, refused at once when a shared batch may not hold it, and keeps it as pending work when it
    /// changed the copy or what the session makes things in. A number or GUID naming an element the pending work made is sent
    /// as a reference to the reply that gave it; one no reply holds is refused, since the authority will give it anew.
    pub fn run(&mut self, id: &str, params: &Value) -> Result<Value, String> {
        self.run_with(id, params, None)
    }

    fn run_with(&mut self, id: &str, params: &Value, borrow: Option<&mut folder::Folder>) -> Result<Value, String> {
        let result = (|| {
            let mut params = params.clone();
            self.stage_params(id, &mut params, false)?;
            self.run_staged(id, &params, borrow)
        })();
        self.prune_staging();
        result
    }

    fn run_staged(&mut self, id: &str, params: &Value, borrow: Option<&mut folder::Folder>) -> Result<Value, String> {
        admit_one(id, params, false, self.session.central_root.is_some()).map_err(refusal)?;
        let sent = self.rewrite(params, folder::files::names_by_stem(id), &|s: &str| {
            if s.starts_with('@') || s.starts_with('$') { Some(format!("{}{s}", &s[..1])) } else { None }
        })?;
        let (before, made_in) = (Arc::clone(&self.session.model), self.session.made_in());
        let reply = match borrow {
            Some(folder) => self.borrow_edit(folder, &before, id, |s| s.execute(id, params))?,
            None => self.session.execute(id, params)?,
        };
        if self.changed(&before, &made_in) {
            self.pending_in.get_or_insert(made_in);
            let name = format!("r{}", self.lines.len());
            let mut line = Line { name, command: id.to_string(), params: sent };
            self.bind_clouds(std::slice::from_mut(&mut line), std::slice::from_ref(&reply));
            self.lines.push(line);
            self.replies.push(reply.clone());
            self.remap();
        }
        Ok(reply)
    }

    /// Runs a script on the copy, all or nothing, and keeps its lines as pending work when it changed anything. Its names are
    /// kept apart from other scripts' (`@a` becomes `@s0_a`), so two scripts may use the same ones.
    pub fn script(&mut self, text: &str) -> Result<Vec<Value>, String> {
        self.script_with(text, None)
    }

    fn script_with(&mut self, text: &str, borrow: Option<&mut folder::Folder>) -> Result<Vec<Value>, String> {
        if self.session.central_root.is_none() {
            return self.script_staged(text, borrow);
        }
        let result = self.stage_script(text).and_then(|staged| self.script_staged(&staged, borrow));
        self.prune_staging();
        result
    }

    fn script_staged(&mut self, text: &str, borrow: Option<&mut folder::Folder>) -> Result<Vec<Value>, String> {
        admit(&Batch::Script(text.to_string()), self.session.central_root.as_deref()).map_err(refusal)?;
        let k = self.scripts;
        let mut parsed = Vec::new();
        for (n, line) in text.lines().enumerate() {
            let at = |e: String| format!("line {}: {e}", n + 1);
            let Some(l) = script_line(line).map_err(at)? else { continue };
            let params = if l.params.trim().is_empty() {
                json!({})
            } else {
                serde_json::from_str::<Value>(l.params).map_err(|e| at(format!("bad JSON after `{}`: {e}", l.command)))?
            };
            parsed.push((l.name.map(str::to_string), l.command.to_string(), params));
        }
        let names: BTreeSet<String> = parsed.iter().filter_map(|(name, _, _)| name.clone()).collect();
        let rename = |s: &str| {
            let rest = s.strip_prefix('@').filter(|_| !s.starts_with("@@"))?;
            let head = rest.split('.').next().unwrap_or_default();
            names.contains(head).then(|| format!("@s{k}_{rest}"))
        };
        let mut lines = Vec::new();
        for (i, (name, command, params)) in parsed.into_iter().enumerate() {
            let name = name.map_or_else(|| format!("r{}", self.lines.len() + i), |n| format!("s{k}_{n}"));
            let params = self.rewrite(&params, folder::files::names_by_stem(&command), &rename)?;
            lines.push(Line { name, command, params });
        }
        let (before, made_in) = (Arc::clone(&self.session.model), self.session.made_in());
        let replies = match borrow {
            Some(folder) => self.borrow_edit(folder, &before, "Script", |s| s.script(text))?,
            None => self.session.script_atomic(text)?,
        };
        if self.changed(&before, &made_in) {
            self.pending_in.get_or_insert(made_in);
            self.scripts += 1;
            self.bind_clouds(&mut lines, &replies);
            self.lines.extend(lines);
            self.replies.extend(replies.iter().cloned());
            self.remap();
        }
        Ok(replies)
    }

    /// The batches taken since this copy's version; then the copy is the head with the pending work run again on it. When the
    /// pending work no longer runs there, the copy stays as it was, and the error says why.
    pub fn pull(&mut self, central: &Central) -> Result<Vec<Changeset>, String> {
        self.pull_with(central, |replica| {
            replica.refresh(central);
            Ok(())
        })
        .map(<[Changeset]>::to_vec)
    }

    fn pull_with<'a>(
        &mut self,
        central: &'a Central,
        refresh: impl FnOnce(&mut Self) -> Result<(), String>,
    ) -> Result<&'a [Changeset], String> {
        if self.version > central.version() {
            return Err(format!("this copy is at version {}, later than the authority's {}", self.version, central.version()));
        }
        let Some(came) = central.changes_since(self.version) else {
            if !self.lines.is_empty() {
                return Err(format!(
                    "the authority no longer keeps the batches between version {} and {}, so the pending work cannot be checked \
                     against them; drop it, or read the head and redo it",
                    self.version,
                    central.floor()
                ));
            }
            refresh(self)?;
            return Ok(central.history());
        };
        if self.lines.is_empty() {
            refresh(self)?;
            return Ok(came);
        }
        let mut review = revision::ReviewGuard::default();
        for line in &self.lines {
            review.observe(&line.command, &line.params);
        }
        review.check(came)?;
        let (model, base, version, made_in) =
            (Arc::clone(&self.session.model), Arc::clone(&self.base), self.version, self.session.made_in());
        refresh(self)?;
        self.session.make_in(self.pending_in.clone().unwrap_or_default());
        match self.session.script_atomic(&self.pending()) {
            Ok(replies) => {
                self.replies = replies;
                self.remap();
                Ok(came)
            }
            Err(e) => {
                self.session.adopt((*model).clone());
                self.session.make_in(made_in);
                (self.base, self.version) = (base, version);
                Err(format!("the pending work no longer runs on version {}: {e}", central.version()))
            }
        }
    }

    /// Sends the pending work as one script, against this copy's version. Taken: the copy is the head, and nothing is pending.
    /// Refused: nothing changes here, and nothing is sent again; the caller reads what came in (`Central::changes_since`),
    /// decides, and pulls before pushing again, or drops the work.
    pub fn push(&mut self, central: &mut Central) -> Result<Accepted, Rejected> {
        let made_in = self.pending_in.clone().unwrap_or_else(|| self.session.made_in());
        let accepted = central.submit_in(&self.author, self.version, made_in, Batch::Script(self.pending()))?;
        self.refresh(central);
        self.lines.clear();
        self.replies.clear();
        self.pending_in = None;
        self.scripts = 0;
        self.remap();
        self.prune_staging();
        Ok(accepted)
    }

    /// Drops the pending work and takes the head as it is.
    pub fn discard(&mut self, central: &Central) {
        if let Some(m) = self.pending_in.take() {
            self.session.make_in(m);
        }
        self.lines.clear();
        self.replies.clear();
        self.scripts = 0;
        self.refresh(central);
        self.remap();
        self.prune_staging();
    }

    /// The copy caught up with the head: the deltas since its version applied to the head it was taken from
    /// ([`Central::catch_up`]), as a copy elsewhere would; the head as it is when they can't be (an entry compacted).
    fn refresh(&mut self, central: &Central) {
        let caught = central
            .changes_since(self.version)
            .filter(|came| !came.is_empty())
            .and_then(|came| Central::catch_up(&self.base, came).ok())
            .map(Arc::new);
        let head = caught.unwrap_or_else(|| central.head());
        self.adopt_head(head, central.version());
    }

    fn adopt_head(&mut self, head: Arc<Model>, version: u64) {
        self.session.adopt((*head).clone());
        self.base = head;
        self.version = version;
    }

    /// Whether the copy or what it makes things in changed since `before` and `made_in`.
    fn changed(&self, before: &Model, made_in: &MadeIn) -> bool {
        let (ids, settings) = self.session.model.diff(before);
        !ids.is_empty() || settings || self.session.made_in() != *made_in
    }

    /// The elements the pending work made, each named by the first reply that holds its id (or its GUID).
    fn remap(&mut self) {
        self.made.clear();
        self.made_guids.clear();
        self.map_revision_guids();
        let m = &self.session.model;
        let (ids, _) = m.diff(&self.base);
        for id in ids.into_iter().filter(|id| !self.base.elements.contains_key(*id)) {
            let by_id = self.find(&json!(id));
            let guid = m.elements.guid(id).map(|g| g.to_string());
            let by_guid = guid.as_ref().and_then(|g| self.find(&json!(g)));
            self.made.insert(id, by_id.clone().or_else(|| by_guid.clone()));
            if let Some(g) = guid {
                self.made_guids.insert(g, by_guid.or(by_id));
            }
        }
    }

    /// The reference to the first place `target` is in a pending line's reply.
    fn find(&self, target: &Value) -> Option<String> {
        fn path(v: &Value, target: &Value, at: &mut Vec<String>, depth: usize) -> bool {
            if v == target {
                return true;
            }
            if depth > 16 {
                return false;
            }
            let children: Vec<(String, &Value)> = match v {
                Value::Array(a) => a.iter().enumerate().map(|(i, x)| (i.to_string(), x)).collect(),
                Value::Object(o) => o.iter().filter(|(k, _)| !k.is_empty() && !k.contains('.')).map(|(k, x)| (k.clone(), x)).collect(),
                _ => return false,
            };
            for (key, child) in children {
                at.push(key);
                if path(child, target, at, depth + 1) {
                    return true;
                }
                at.pop();
            }
            false
        }
        self.lines.iter().zip(&self.replies).find_map(|(line, reply)| {
            let mut at = Vec::new();
            (reply != target && path(reply, target, &mut at, 0)).then(|| match at.as_slice() {
                [only] if only == "id" => format!("@{}", line.name),
                _ => format!("@{}.{}", line.name, at.join(".")),
            })
        })
    }

    /// `params` as a pending line holds them: an element the pending work made named by its reference, and every other string
    /// as `string` says (escaped for a command, renamed for a script), or itself.
    fn rewrite(&self, params: &Value, literal_name: bool, string: &dyn Fn(&str) -> Option<String>) -> Result<Value, String> {
        let unnamed = |what: String| {
            Err(format!(
                "{what} was made by this copy's pending work and no reply names it, so the authority would give it anew: push first, \
                 or name it with a script's reference"
            ))
        };
        Ok(match params {
            Value::Number(n) => match n.as_u64().and_then(|id| self.made.get(&id).map(|r| (id, r))) {
                Some((_, Some(r))) => Value::String(r.clone()),
                Some((id, None)) => return unnamed(format!("element {id}")),
                None => params.clone(),
            },
            Value::String(s) => {
                let made = self.made_guids.get(s).or_else(|| s.parse::<u64>().ok().and_then(|id| self.made.get(&id)));
                match made {
                    Some(Some(r)) => Value::String(r.clone()),
                    Some(None) => return unnamed(format!("element {s}")),
                    None => string(s).map_or_else(|| params.clone(), Value::String),
                }
            }
            Value::Array(a) => Value::Array(a.iter().map(|x| self.rewrite(x, false, string)).collect::<Result<_, _>>()?),
            Value::Object(o) => Value::Object(
                o.iter()
                    .map(|(k, x)| {
                        let value = if literal_name
                            && k == "name"
                            && let Some(name) = x.as_str()
                        {
                            // A file stem can match a pending element's number or GUID.
                            string(name).map_or_else(|| x.clone(), Value::String)
                        } else {
                            self.rewrite(x, false, string)?
                        };
                        Ok((k.clone(), value))
                    })
                    .collect::<Result<_, String>>()?,
            ),
            _ => params.clone(),
        })
    }
}

/// A refusal as a replica's error.
fn refusal(r: Rejected) -> String {
    match r {
        Rejected::Refused { command, why } => format!("`{command}` can't go in a shared batch: {why}"),
        other => format!("{other:?}"),
    }
}
