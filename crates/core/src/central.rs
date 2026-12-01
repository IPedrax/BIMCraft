//! Central: one authority over a model that several agents edit at once, optimistically and in memory
//! (`docs/worksharing-agents.md`). An agent sends a [`Batch`] of commands with the version it last saw. The authority replays it
//! on a scratch copy of its head, works out the elements the replay changed (by GUID) and whether anything else changed, and
//! takes it only when none of that was changed by a batch it took after the agent's version, and the result passes
//! [`Model::check`]. Then the scratch copy is the new head, one version on. Anything else leaves the head as it was.
//!
//! Every change still runs through [`Session::execute`], and the rules stay in [`Model::check`]. Nothing here is saved: the
//! versions, the log and the models kept live only in memory, and no file holds them.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::cowork::ON_HOST;
use crate::engine::{Files, MadeIn, Session, dry_run_refuses, find, script_line};
use crate::ids::Guid;
use crate::model::{Id, Model};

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
#[derive(Clone, Debug, PartialEq)]
pub struct Changeset {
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
    /// Whether it changed anything but the elements: types, materials, the library, phases, pins, groups, settings.
    pub settings: bool,
}

/// What [`Central::submit`] says of a batch it took.
#[derive(Clone, Debug, PartialEq)]
pub struct Accepted {
    /// The version it made; the head's version when it changed nothing (no version is made for that).
    pub version: u64,
    pub touched: BTreeSet<Guid>,
    pub settings: bool,
    pub results: Vec<Value>,
    /// The batches taken after its base that it was replayed over, by version and author: what its author did not see.
    pub rebased_over: Vec<(u64, String)>,
}

/// Why [`Central::submit`] did not take a batch. The head is unchanged in each case.
#[derive(Clone, Debug, PartialEq)]
pub enum Rejected {
    /// The base is later than the head: no such version was given.
    Base { base: u64, head: u64 },
    /// The base is older than the log reaches, so what came after it can't be told: pull and submit again.
    Stale { base: u64, floor: u64 },
    /// A command a shared batch may not hold: unknown (or a plugin's), one that replaces the project, saves, undoes or redoes,
    /// works on Edit Group's state, touches a file, or has params that are not a JSON object.
    Refused { command: String, why: String },
    /// What the batch changed was changed by batches taken after its base: those (version and author), the GUIDs both
    /// changed, and whether both changed something besides the elements.
    Conflict { with: Vec<(u64, String)>, guids: BTreeSet<Guid>, settings: bool },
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
    pub settings: bool,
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
        let head = Arc::new(model);
        let limits = Limits { retain: limits.retain.max(1), full: limits.full, log: limits.log.max(1) };
        Ok(Central {
            models: BTreeMap::from([(0, Arc::clone(&head))]),
            head,
            version: 0,
            floor: 0,
            log: Vec::new(),
            limits,
            #[cfg(test)]
            check: Model::check,
        })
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
        if base > self.version {
            return Err(Rejected::Base { base, head: self.version });
        }
        if base < self.floor {
            return Err(Rejected::Stale { base, floor: self.floor });
        }
        admit(&batch)?;
        let later = &self.log[(base - self.floor) as usize..];
        let since = || later.iter().map(|c| (c.version, c.author.clone())).collect::<Vec<_>>();
        let mut scratch = Session::new();
        scratch.adopt((*self.head).clone());
        scratch.author = Some(author.to_string());
        scratch.no_files = true;
        scratch.make_in(made_in.clone());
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
        let after = scratch.model;
        let (ids, settings) = after.diff(&self.head);
        if ids.is_empty() && !settings {
            return Ok(Accepted { version: self.version, touched: BTreeSet::new(), settings: false, results, rebased_over: since() });
        }
        let mut touched = BTreeSet::new();
        for id in ids {
            touched.extend(self.head.elements.guid(id));
            touched.extend(after.elements.guid(id));
        }
        let with: Vec<&Changeset> = later.iter().filter(|c| (settings && c.settings) || !c.touched.is_disjoint(&touched)).collect();
        if !with.is_empty() {
            let guids = with.iter().flat_map(|c| c.touched.intersection(&touched).copied()).collect();
            let both = settings && with.iter().any(|c| c.settings);
            return Err(Rejected::Conflict { with: with.iter().map(|c| (c.version, c.author.clone())).collect(), guids, settings: both });
        }
        self.full_check(&after).map_err(|error| Rejected::Invalid { error, since: since() })?;
        let rebased_over = since();
        self.commit(
            Changeset {
                version: self.version + 1,
                base,
                author: author.to_string(),
                made_in,
                batch: Some(batch),
                results: results.clone(),
                touched: touched.clone(),
                settings,
            },
            after,
        );
        Ok(Accepted { version: self.version, touched, settings, results, rebased_over })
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
            old.batch = None;
            old.results = Vec::new();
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
        let mut out = VersionDiff { settings: entries.iter().any(|c| c.settings), ..VersionDiff::default() };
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

/// Whether a shared batch may hold each of its commands ([`Rejected::Refused`] when not). A script's line that doesn't read is
/// left for the run to report. The session's own fence ([`Session::no_files`]) stays on as the backstop.
pub(crate) fn admit(batch: &Batch) -> Result<(), Rejected> {
    match batch {
        Batch::Commands(list) => list.iter().try_for_each(|(id, p)| admit_one(id, p, false)),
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
                admit_one(l.command, &params, true)?;
            }
            Ok(())
        }
    }
}

/// A string a script reads as a reference to an earlier line's reply.
fn is_reference(v: &Value) -> bool {
    v.as_str().is_some_and(|s| (s.starts_with('@') && !s.starts_with("@@")) || (s.starts_with('$') && !s.starts_with("$$")))
}

fn admit_one(id: &str, params: &Value, script: bool) -> Result<(), Rejected> {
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
        return refused(format!("it would {what}, which a shared batch never does"));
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
        admit(&Batch::Commands(vec![(id.to_string(), params.clone())])).map_err(refusal)?;
        let sent = self.rewrite(params, &|s: &str| {
            if s.starts_with('@') || s.starts_with('$') { Some(format!("{}{s}", &s[..1])) } else { None }
        })?;
        let (before, made_in) = (Arc::clone(&self.session.model), self.session.made_in());
        let reply = self.session.execute(id, params)?;
        if self.changed(&before, &made_in) {
            self.pending_in.get_or_insert(made_in);
            let name = format!("r{}", self.lines.len());
            self.lines.push(Line { name, command: id.to_string(), params: sent });
            self.replies.push(reply.clone());
            self.remap();
        }
        Ok(reply)
    }

    /// Runs a script on the copy, all or nothing, and keeps its lines as pending work when it changed anything. Its names are
    /// kept apart from other scripts' (`@a` becomes `@s0_a`), so two scripts may use the same ones.
    pub fn script(&mut self, text: &str) -> Result<Vec<Value>, String> {
        admit(&Batch::Script(text.to_string())).map_err(refusal)?;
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
            lines.push(Line { name, command, params: self.rewrite(&params, &rename)? });
        }
        let (before, made_in) = (Arc::clone(&self.session.model), self.session.made_in());
        let replies = self.session.script_atomic(text)?;
        if self.changed(&before, &made_in) {
            self.pending_in.get_or_insert(made_in);
            self.scripts += 1;
            self.lines.extend(lines);
            self.replies.extend(replies.iter().cloned());
            self.remap();
        }
        Ok(replies)
    }

    /// The batches taken since this copy's version; then the copy is the head with the pending work run again on it. When the
    /// pending work no longer runs there, the copy stays as it was, and the error says why.
    pub fn pull(&mut self, central: &Central) -> Result<Vec<Changeset>, String> {
        if self.version > central.version() {
            return Err(format!("this copy is at version {}, later than the authority's {}", self.version, central.version()));
        }
        let Some(came) = central.changes_since(self.version).map(<[Changeset]>::to_vec) else {
            if !self.lines.is_empty() {
                return Err(format!(
                    "the authority no longer keeps the batches between version {} and {}, so the pending work cannot be checked \
                     against them; drop it, or read the head and redo it",
                    self.version,
                    central.floor()
                ));
            }
            self.refresh(central);
            return Ok(central.history().to_vec());
        };
        if self.lines.is_empty() {
            self.refresh(central);
            return Ok(came);
        }
        let (model, base, version, made_in) =
            (Arc::clone(&self.session.model), Arc::clone(&self.base), self.version, self.session.made_in());
        self.refresh(central);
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
    }

    fn refresh(&mut self, central: &Central) {
        self.session.adopt((*central.head()).clone());
        self.base = central.head();
        self.version = central.version();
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
    fn rewrite(&self, params: &Value, string: &dyn Fn(&str) -> Option<String>) -> Result<Value, String> {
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
            Value::Array(a) => Value::Array(a.iter().map(|x| self.rewrite(x, string)).collect::<Result<_, _>>()?),
            Value::Object(o) => {
                Value::Object(o.iter().map(|(k, x)| Ok((k.clone(), self.rewrite(x, string)?))).collect::<Result<_, String>>()?)
            }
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
