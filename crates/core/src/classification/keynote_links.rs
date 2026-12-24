//! Keynotes shared through a linked project: a copy of the link's keynote table used in this project, edited here, and
//! written back to the link's own file one keynote at a time.
//!
//! Each keynote has a GUID, the same in the file it is from and in every project that links it, so a key can be given again
//! and still be the same keynote. A copy ([`Linked`]) marks each keynote changed here with how it stood before
//! ([`Change`]), and `keynote_sync` reads the file as it is now and compares the three: a keynote changed only here is
//! written, one changed only there is taken in, and one changed in both to different things is left as it is on both sides
//! and answered as a conflict, until `take` says whose stands. So several people edit one file's keynotes and each writes
//! only their own.
//!
//! The file is written whole and at once, under a lock beside it ([`Lock`]) and only if it is still as it was read. Who has
//! that file open meanwhile takes in what was synced when they save it ([`take_in`]).

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::keynotes::{KEYNOTE, reword};
use super::{Form, Item, MAX_CODE, MAX_ITEMS, MAX_TABLES, Table, fnv, make_parameters, parameter_guid};
use crate::commands::{absent, bad, beside, flag, name_param, only, read_source, string, write_model};
use crate::engine::{READ_ONLY, Session, same_file};
use crate::ids::{Guid, Id};
use crate::library::Kind;
use crate::model::{Element, MAX_TEXT, Model, Scope};

type R = Result<Value, String>;

/// The most keynotes one `keynote_edit` writes or takes out.
pub const MAX_EDIT: usize = 5_000;
/// How long a sync waits for another's to finish, and how old a lock is taken for one left by a sync that died.
const WAIT: Duration = Duration::from_secs(8);
const STALE: Duration = Duration::from_secs(120);

/// A keynote as it stands: what is compared between a file and its copies.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct State {
    pub key: String,
    pub text: String,
    /// The keynote above it: its GUID, so that it holds where that one is given another key, or, where the table has none
    /// of that key, the key as written.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub under: Option<String>,
}

/// What was done here to a keynote of a link and isn't in its file yet.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Change {
    /// It was written here.
    Added,
    /// It was changed here, from this.
    Edited(State),
}

/// A keynote of a link taken out here, and how it stood.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Removed {
    pub guid: Guid,
    pub was: State,
}

/// Where a table that is a link's comes from.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Linked {
    /// The link's file, as the link has it.
    pub path: String,
    /// The table's GUID in that file.
    pub table: Guid,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub removed: Vec<Removed>,
}

/// Whose stands of a keynote changed in both.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Take {
    Mine,
    Theirs,
}

/// A GUID written in a [`State`]'s `under`; a key of digits alone is a key, not an id.
fn guid_in(text: &str) -> Option<Guid> {
    Guid::parse(text).filter(|g| g.pending().is_none() && !g.is_nil())
}

/// Each keynote of `items`, by its GUID.
fn states(items: &[Item]) -> HashMap<Guid, State> {
    let by: HashMap<&str, Guid> = items.iter().map(|i| (i.code.as_str(), i.guid)).collect();
    let under = |p: &String| by.get(p.as_str()).map_or_else(|| p.clone(), Guid::to_string);
    items.iter().map(|i| (i.guid, State { key: i.code.clone(), text: i.title.clone(), under: i.parent.as_ref().map(under) })).collect()
}

/// A table's rows from its keynotes: those of `order`, then each of `extra` before the first of a later key.
fn assemble(order: &[Guid], extra: &[Guid], states: &HashMap<Guid, State>, changes: &HashMap<Guid, Change>) -> Vec<Item> {
    let item = |g: &Guid| {
        let s = states.get(g)?;
        // One whose group is gone stands on its own.
        let parent = s.under.as_ref().and_then(|u| match guid_in(u) {
            Some(g) => states.get(&g).map(|p| p.key.clone()),
            None => Some(u.clone()),
        });
        Some(Item { code: s.key.clone(), title: s.text.clone(), parent, guid: *g, change: changes.get(g).cloned() })
    };
    let mut out: Vec<Item> = order.iter().filter_map(item).collect();
    for i in extra.iter().filter_map(item) {
        let at = out.iter().position(|x| x.code > i.code).unwrap_or(out.len());
        out.insert(at, i);
    }
    out
}

fn changes(t: &Table) -> HashMap<Guid, Change> {
    t.items.iter().filter_map(|i| Some((i.guid, i.change.clone()?))).collect()
}

/// How many of a link's keynotes were changed here and aren't in its file.
pub fn pending(t: &Table) -> usize {
    t.items.iter().filter(|i| i.change.is_some()).count() + t.link.as_ref().map_or(0, |l| l.removed.len())
}

/// How the file of `t`'s link last had each keynote: what an edit here is measured from, and goes back to.
fn base(t: &Table) -> HashMap<Guid, State> {
    let mut out = states(&t.items);
    for (g, c) in changes(t) {
        match c {
            Change::Added => drop(out.remove(&g)),
            Change::Edited(s) => drop(out.insert(g, s)),
        }
    }
    out.extend(t.link.iter().flat_map(|l| &l.removed).map(|r| (r.guid, r.was.clone())));
    out
}

/// Marks in `now` what an edit made of `was`, for the next sync: whatever changes a keynote table's rows ends with this.
/// A row is the keynote whose GUID it holds. One with none is the one of its key that was taken out, or a new one.
// `Guid::default()` is no GUID at all, not a new one.
#[allow(clippy::unwrap_or_default)]
pub(crate) fn track(was: &Table, now: &mut Table) {
    let base = base(was);
    let held: HashSet<Guid> = now.items.iter().map(|i| i.guid).collect();
    let mut gone: HashMap<&str, Guid> = base.iter().filter(|(g, _)| !held.contains(g)).map(|(g, s)| (s.key.as_str(), *g)).collect();
    for i in now.items.iter_mut().filter(|i| i.guid.is_nil() || i.guid.pending().is_some()) {
        i.guid = gone.remove(i.code.as_str()).unwrap_or_else(Guid::new);
    }
    let Some(link) = &mut now.link else {
        now.items.iter_mut().for_each(|i| i.change = None);
        return;
    };
    let states = states(&now.items);
    // A group the file only names by a key is the same group once a keynote has that key.
    let by_key: HashMap<&str, Guid> = states.iter().map(|(g, s)| (s.key.as_str(), *g)).collect();
    let above = |s: &State| s.under.as_deref().and_then(|u| guid_in(u).or_else(|| by_key.get(u).copied()));
    let same = |a: &State, b: &State| a == b || (a.key == b.key && a.text == b.text && above(a).is_some() && above(a) == above(b));
    for i in &mut now.items {
        i.change = match (base.get(&i.guid), states.get(&i.guid)) {
            (None, _) => Some(Change::Added),
            (Some(first), Some(s)) if !same(first, s) => Some(Change::Edited(first.clone())),
            _ => None,
        };
    }
    let mut removed: Vec<Removed> =
        base.into_iter().filter(|(g, _)| !states.contains_key(g)).map(|(guid, was)| Removed { guid, was }).collect();
    removed.sort_by_key(|r| r.guid);
    link.removed = removed;
}

/// Gives each keynote of a file from before they had GUIDs one, made of its table's and its key: the same in every read of
/// the file, so that all who link it mean the same keynote by it. One that holds another's gets its own.
pub(crate) fn identify(m: &mut Model) {
    let of: HashMap<String, Guid> =
        m.classification.tables.keys().filter_map(|n| Some((n.clone(), m.library.guid(&Kind::Classification, n)?))).collect();
    for (name, t) in m.classification.tables.iter_mut().filter(|(_, t)| t.system == KEYNOTE) {
        let table = t.link.as_ref().map(|l| l.table).or_else(|| of.get(name).copied()).unwrap_or_default();
        let mut seen = HashSet::new();
        for i in &mut t.items {
            if i.guid.pending().is_some() || !seen.insert(i.guid) {
                i.guid = Guid::seeded(fnv(&table.to_string()), fnv(&i.code));
                seen.insert(i.guid);
            }
        }
    }
}

/// What [`super::Classification::check`] asks of a keynote table.
pub(super) fn check(who: &str, t: &Table) -> Result<(), String> {
    let mut seen = HashSet::new();
    for i in &t.items {
        if i.guid.pending().is_some() {
            return Err(format!("{who}: keynote `{}` has no GUID", i.code));
        }
        if !seen.insert(i.guid) {
            return Err(format!("{who}: keynote `{}` has the GUID of another", i.code));
        }
        if i.change.is_some() && t.link.is_none() {
            return Err(format!("{who}: keynote `{}` waits for a sync, and the table is no link's", i.code));
        }
    }
    let Some(l) = &t.link else { return Ok(()) };
    if l.path.trim().is_empty() || l.path.chars().count() > MAX_TEXT {
        return Err(format!("{who}: its link's path is 1 to {MAX_TEXT} characters"));
    }
    if l.removed.len() > MAX_ITEMS || l.removed.iter().any(|r| !seen.insert(r.guid)) {
        return Err(format!("{who}: a keynote taken out is still in it, or is twice"));
    }
    Ok(())
}

/// Puts `items` in table `name`; what holds a key follows its keynote to the key and the text it has now.
fn replace(m: &mut Model, name: &str, items: Vec<Item>) {
    let Some(t) = m.classification.tables.get_mut(name) else { return };
    let was: HashMap<Guid, &str> = t.items.iter().map(|i| (i.guid, i.code.as_str())).collect();
    let keys: HashMap<String, String> =
        items.iter().filter_map(|i| was.get(&i.guid).filter(|k| **k != i.code).map(|k| ((*k).to_string(), i.code.clone()))).collect();
    t.items = items;
    if !keys.is_empty() {
        rekey(m, name, &keys);
    }
    reword(m, name);
}

/// The keys of table `name` held by types and elements, given again as `keys` says.
fn rekey(m: &mut Model, name: &str, keys: &HashMap<String, String>) {
    let held: Vec<String> =
        m.classification.bindings.iter().filter(|b| b.table == name && b.form == Form::Code).map(|b| b.parameter.clone()).collect();
    for p in held {
        let new = |v: &Value| keys.get(v.as_str()?).map(|k| json!(k));
        if let Some(q) = m.parameters.get(&p)
            && q.type_values.values().any(|v| new(v).is_some())
            && let Some(q) = m.parameters.get_mut(&p)
        {
            q.type_values.values_mut().for_each(|v| {
                if let Some(k) = new(v) {
                    *v = k;
                }
            });
        }
        let own: Vec<(Id, Value)> = m.elements.iter().filter_map(|(id, e)| Some((*id, new(e.params()?.get(&p)?)?))).collect();
        for (id, v) in own {
            if let Some(params) = m.elements.get_mut(id).and_then(Element::params_mut) {
                params.insert(p.clone(), v);
            }
        }
    }
}

/// The table of GUID `g` in `m`, with its name.
fn table_of(m: &Model, g: Guid) -> Option<(&String, &Table)> {
    let (_, e) = m.library.by_guid(g).filter(|(_, e)| e.kind == Kind::Classification)?;
    m.classification.tables.get_key_value(&e.name).filter(|(_, t)| t.system == KEYNOTE)
}

/// A project's own keynote tables, by name: what a link offers. One it has from a link of its own is offered by that link.
pub fn own_tables(m: &Model) -> impl Iterator<Item = (&String, &Table)> {
    m.classification.tables.iter().filter(|(_, t)| t.system == KEYNOTE && t.link.is_none())
}

// ---------- the three compared ----------

/// Keynotes of `mine` that the file has under another GUID, by their keys, as one written again by an older version or added
/// there meanwhile has: taken for the same, and what each was.
fn adopt(mine: &mut Table, theirs: &Table) -> HashMap<Guid, Guid> {
    let there: HashSet<Guid> = theirs.items.iter().map(|i| i.guid).collect();
    let by: HashMap<&str, Guid> = theirs.items.iter().map(|i| (i.code.as_str(), i.guid)).collect();
    let removed = mine.link.as_ref().map(|l| l.removed.clone()).unwrap_or_default();
    let mut here: HashSet<Guid> = mine.items.iter().map(|i| i.guid).chain(removed.iter().map(|r| r.guid)).collect();
    let mut now = HashMap::new();
    let keys = mine.items.iter().map(|i| match &i.change {
        Some(Change::Edited(was)) => (i.guid, was.key.as_str()),
        _ => (i.guid, i.code.as_str()),
    });
    for (g, key) in keys.chain(removed.iter().map(|r| (r.guid, r.was.key.as_str()))) {
        if !there.contains(&g)
            && let Some(other) = by.get(key)
            && here.insert(*other)
        {
            now.insert(g, *other);
        }
    }
    if now.is_empty() {
        return now;
    }
    let again = |s: &mut State| {
        if let Some(g) = s.under.as_deref().and_then(guid_in).and_then(|g| now.get(&g)) {
            s.under = Some(g.to_string());
        }
    };
    for i in &mut mine.items {
        i.guid = now.get(&i.guid).copied().unwrap_or(i.guid);
        if let Some(Change::Edited(was)) = &mut i.change {
            again(was);
        }
    }
    for r in mine.link.iter_mut().flat_map(|l| &mut l.removed) {
        r.guid = now.get(&r.guid).copied().unwrap_or(r.guid);
        again(&mut r.was);
    }
    now
}

/// `mine` with what the file has now, but for the keynotes changed here, which stay as they are.
fn pulled(mine: &Table, theirs: &Table) -> Vec<Item> {
    let changes = changes(mine);
    let removed: HashSet<Guid> = mine.link.iter().flat_map(|l| &l.removed).map(|r| r.guid).collect();
    let here = states(&mine.items);
    let mut all = states(&theirs.items);
    // Of a key given here to one keynote and there to another, the one here stays until its sync says so.
    let taken: HashMap<&str, Guid> = changes.keys().filter_map(|g| Some((here.get(g)?.key.as_str(), *g))).collect();
    all.retain(|g, s| !removed.contains(g) && taken.get(s.key.as_str()).is_none_or(|t| t == g));
    let there: HashSet<Guid> = theirs.items.iter().map(|i| i.guid).collect();
    let order: Vec<Guid> = theirs.items.iter().map(|i| i.guid).collect();
    let extra: Vec<Guid> = mine.items.iter().map(|i| i.guid).filter(|g| changes.contains_key(g) && !there.contains(g)).collect();
    for g in changes.keys() {
        if let Some(s) = here.get(g) {
            all.insert(*g, s.clone());
        }
    }
    assemble(&order, &extra, &all, &changes)
}

/// Brings the copies of the keynotes of the link at `path` to what its project `other` holds: how many changed.
fn pull_from(m: &mut Model, path: &str, other: &Model) -> usize {
    let mut changed = 0;
    let names: Vec<String> =
        m.classification.tables.iter().filter(|(_, t)| t.link.as_ref().is_some_and(|l| l.path == path)).map(|(n, _)| n.clone()).collect();
    for name in names {
        let Some(mine) = m.classification.tables.get(&name) else { continue };
        let Some((_, theirs)) = mine.link.as_ref().and_then(|l| table_of(other, l.table)) else { continue };
        let mut next = mine.clone();
        adopt(&mut next, theirs);
        let items = pulled(&next, theirs);
        if items == mine.items && next.link == mine.link {
            continue;
        }
        let was: HashMap<Guid, &Item> = mine.items.iter().map(|i| (i.guid, i)).collect();
        let kept = items.iter().filter(|i| was.get(&i.guid) == Some(i)).count();
        changed += (items.len() - kept).max(mine.items.len() - kept);
        // The GUIDs adopted first, so that a key given again is followed from the keynote it was.
        if let Some(t) = m.classification.tables.get_mut(&name) {
            *t = next;
        }
        replace(m, &name, items);
    }
    changed
}

/// The copies of every loaded link's keynotes brought to what the links hold, after links are read: how many changed. The
/// keynotes changed here wait for their sync.
pub(crate) fn pull(s: &mut Session) -> usize {
    let linked = s.model.classification.tables.values().any(|t| t.link.as_ref().is_some_and(|l| s.model.loaded.contains_key(&l.path)));
    // A session that may only read takes no change in.
    if !linked || s.read_only.is_some() {
        return 0;
    }
    let mut next = (*s.model).clone();
    let changed: usize = next.loaded.clone().iter().map(|(path, other)| pull_from(&mut next, path, other)).sum();
    if next.classification != s.model.classification {
        s.model = Arc::new(next);
    }
    changed
}

/// The links of the file `old` now read `new`: their keynotes come from there.
pub(crate) fn moved(m: &mut Model, old: &str, new: &str) {
    for l in m.classification.tables.values_mut().filter_map(|t| t.link.as_mut()).filter(|l| l.path == old) {
        l.path = new.to_string();
    }
}

/// A keynote `sync` couldn't settle.
struct Conflict {
    guid: Guid,
    why: String,
    /// Whether taking the one here settles it; where the file couldn't hold it, only changing it does.
    decide: bool,
}

/// What a sync does.
struct Merge {
    /// The copy, with what is settled no longer waiting.
    mine: Table,
    /// The file's rows with what is written, where anything is.
    file: Option<Vec<Item>>,
    /// Each written keynote, and whether it is added, edited or removed.
    written: Vec<(Guid, &'static str)>,
    conflicts: Vec<Conflict>,
}

/// The waiting changes of `mine` (of `only`, where given) put into `theirs`, each compared with how it stood before.
fn merge(mine: &Table, theirs: &Table, only: Option<&HashSet<Guid>>, take: &HashMap<Guid, Take>) -> Merge {
    let here = states(&mine.items);
    let there = states(&theirs.items);
    // Each one waiting: how it was, how it is here.
    let mut waiting: Vec<(Guid, Option<State>, Option<State>)> = Vec::new();
    for i in &mine.items {
        match &i.change {
            Some(Change::Added) => waiting.push((i.guid, None, here.get(&i.guid).cloned())),
            Some(Change::Edited(was)) => waiting.push((i.guid, Some(was.clone()), here.get(&i.guid).cloned())),
            None => {}
        }
    }
    waiting.extend(mine.link.iter().flat_map(|l| &l.removed).map(|r| (r.guid, Some(r.was.clone()), None)));
    waiting.retain(|(g, ..)| only.is_none_or(|o| o.contains(g)));

    let (mut settled, mut write, mut conflicts) = (HashSet::new(), Vec::new(), Vec::new());
    for (g, was, now) in waiting {
        let file = there.get(&g).cloned();
        if file == now || take.get(&g) == Some(&Take::Theirs) {
            settled.insert(g);
        } else if file == was || take.get(&g) == Some(&Take::Mine) {
            write.push((g, now));
        } else {
            let why = match (&was, &now, &file) {
                (None, ..) => "someone else added this key with another text",
                (_, _, None) => "someone else took it out of the file",
                (_, None, _) => "someone else changed it in the file",
                _ => "someone else changed it too",
            };
            conflicts.push(Conflict { guid: g, why: why.into(), decide: true });
        }
    }
    // What the file would hold must be a table: a key once, and each group there. What breaks that waits, and may take
    // another with it.
    let after = loop {
        let mut after = there.clone();
        for (g, now) in &write {
            match now {
                Some(s) => after.insert(*g, s.clone()),
                None => after.remove(g),
            };
        }
        let mut keys: HashMap<&str, usize> = HashMap::new();
        let mut groups: HashSet<Guid> = HashSet::new();
        for s in after.values() {
            *keys.entry(s.key.as_str()).or_default() += 1;
            groups.extend(s.under.as_deref().and_then(guid_in));
        }
        let wrong: Vec<Conflict> = write
            .iter()
            .filter_map(|(g, now)| {
                let why = match now {
                    Some(s) if keys.get(s.key.as_str()).is_some_and(|n| *n > 1) => {
                        format!("the file has another keynote with the key `{}`: give this one another key", s.key)
                    }
                    Some(s) => {
                        let group = s.under.as_deref().and_then(guid_in).filter(|u| !after.contains_key(u))?;
                        let key = here.get(&group).map_or("", |s| s.key.as_str());
                        format!("the keynote above it, `{key}`, isn't in the file: sync that one too")
                    }
                    None if groups.contains(g) => "the file has keynotes under it".to_string(),
                    None => return None,
                };
                Some(Conflict { guid: *g, why, decide: false })
            })
            .collect();
        if wrong.is_empty() {
            break after;
        }
        write.retain(|(g, _)| wrong.iter().all(|w| w.guid != *g));
        conflicts.extend(wrong);
    };
    let file = (!write.is_empty()).then(|| {
        let order: Vec<Guid> = theirs.items.iter().map(|i| i.guid).collect();
        let extra: Vec<Guid> = write.iter().filter(|(g, now)| now.is_some() && !there.contains_key(g)).map(|(g, _)| *g).collect();
        // The file's table is its own: nothing in it waits.
        assemble(&order, &extra, &after, &HashMap::new())
    });
    let written = write
        .iter()
        .map(|(g, now)| {
            let what = match (now, there.contains_key(g)) {
                (None, _) => "removed",
                (_, true) => "edited",
                _ => "added",
            };
            (*g, what)
        })
        .collect();
    settled.extend(write.iter().map(|(g, _)| *g));
    let mut mine = mine.clone();
    mine.items.iter_mut().filter(|i| settled.contains(&i.guid)).for_each(|i| i.change = None);
    if let Some(l) = &mut mine.link {
        l.removed.retain(|r| !settled.contains(&r.guid));
    }
    Merge { mine, file, written, conflicts }
}

// ---------- the file ----------

/// When a file was last written, and its size: whether it is still the one read.
pub type Stamp = (SystemTime, u64);

pub(crate) fn stamp(path: &Path) -> Option<Stamp> {
    let meta = std::fs::metadata(path).ok()?;
    Some((meta.modified().ok()?, meta.len()))
}

/// Held while a file's keynotes are read, compared and written: a file beside it that only one can make, gone when let go.
struct Lock(PathBuf);

impl Lock {
    fn take(file: &Path) -> Result<Lock, String> {
        let name = file.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let at = file.with_file_name(format!(".{name}.keynotes-lock"));
        let since = Instant::now();
        loop {
            match std::fs::File::create_new(&at) {
                Ok(_) => return Ok(Lock(at)),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                    let old = std::fs::metadata(&at).and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok());
                    if old.is_some_and(|d| d > STALE) {
                        let _ = std::fs::remove_file(&at);
                    } else if since.elapsed() > WAIT {
                        return Err(format!("{name}'s keynotes are being synced by someone else: try again in a moment"));
                    }
                }
                // Windows says so for a moment of a file being deleted.
                Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied && cfg!(windows) && since.elapsed() < WAIT => {}
                Err(e) => return Err(format!("{}: {e}", file.display())),
            }
            std::thread::sleep(Duration::from_millis(40));
        }
    }
}

impl Drop for Lock {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// A project saved over a file that was written since it was opened: the keynotes changed there meanwhile, and not here,
/// are taken into `m`, `saved` being the project as it was opened. How many, and the keynotes changed in both, where the
/// project's own stand.
pub(crate) fn take_in(m: &mut Model, saved: &Model, file: &Model) -> (usize, Vec<Value>) {
    let (mut taken, mut kept) = (0, Vec::new());
    let names: Vec<(String, Guid)> =
        own_tables(m).filter_map(|(n, _)| Some((n.clone(), m.library.guid(&Kind::Classification, n)?))).collect();
    for (name, g) in names {
        let (Some((_, was)), Some((_, there)), Some(mine)) = (table_of(saved, g), table_of(file, g), m.classification.tables.get(&name))
        else {
            continue;
        };
        if there.link.is_some() || was.items == there.items {
            continue;
        }
        let (was, now, here) = (states(&was.items), states(&there.items), states(&mine.items));
        let mut all = here.clone();
        let mut theirs: BTreeSet<Guid> = BTreeSet::new();
        let mut both: BTreeSet<Guid> = BTreeSet::new();
        for g in was.keys().chain(now.keys()) {
            let (w, n, h) = (was.get(g), now.get(g), here.get(g));
            if n == w || n == h {
                continue;
            }
            if h == w {
                theirs.insert(*g);
                match n {
                    Some(s) => all.insert(*g, s.clone()),
                    None => all.remove(g),
                };
            } else {
                both.insert(*g);
            }
        }
        // A key now on two keynotes stays on the one it is on here.
        loop {
            let mut keys: HashMap<&str, usize> = HashMap::new();
            all.values().for_each(|s| *keys.entry(s.key.as_str()).or_default() += 1);
            let twice: Vec<Guid> =
                theirs.iter().filter(|g| all.get(g).is_some_and(|s| keys.get(s.key.as_str()).is_some_and(|n| *n > 1))).copied().collect();
            if twice.is_empty() {
                break;
            }
            for g in twice {
                theirs.remove(&g);
                both.insert(g);
                match here.get(&g) {
                    Some(s) => all.insert(g, s.clone()),
                    None => all.remove(&g),
                };
            }
        }
        for g in both {
            let key = here.get(&g).or_else(|| now.get(&g)).or_else(|| was.get(&g)).map(|s| s.key.clone());
            kept.push(json!({"id": g, "key": key, "theirs": now.get(&g).map(|s| shown(s, &now))}));
        }
        if theirs.is_empty() {
            continue;
        }
        taken += theirs.len();
        let order: Vec<Guid> = mine.items.iter().map(|i| i.guid).collect();
        let extra: Vec<Guid> = there.items.iter().map(|i| i.guid).filter(|g| theirs.contains(g) && !here.contains_key(g)).collect();
        let items = assemble(&order, &extra, &all, &HashMap::new());
        replace(m, &name, items);
    }
    (taken, kept)
}

/// A keynote as a reply tells it: the one above by its key.
fn shown(s: &State, among: &HashMap<Guid, State>) -> Value {
    let under = s.under.as_ref().map(|u| guid_in(u).and_then(|g| among.get(&g)).map_or(u.as_str(), |p| p.key.as_str()));
    json!({"key": s.key, "text": s.text, "under": under})
}

// ---------- the commands ----------

/// The parameters that hold keynotes' keys: bound to a keynote table, or made for one that is gone.
fn holders(m: &Model) -> Vec<usize> {
    let made = parameter_guid("Keynote Number");
    m.classification
        .bindings
        .iter()
        .enumerate()
        .filter(|(_, b)| b.form == Form::Code)
        .filter(|(_, b)| match m.classification.tables.get(&b.table) {
            Some(t) => t.system == KEYNOTE,
            None => m.library.guid(&Kind::Parameter, &b.parameter) == Some(made),
        })
        .map(|(n, _)| n)
        .collect()
}

/// The keynote table the project's keynotes are read from.
pub fn using(m: &Model) -> Option<&str> {
    let n = *holders(m).first()?;
    m.classification.bindings.get(n).map(|b| b.table.as_str()).filter(|t| m.classification.tables.contains_key(*t))
}

/// A place keynotes can be used from: a table of the project (its own, or its copy of a link's), or a link's not yet used.
#[derive(Clone, Debug, PartialEq)]
pub struct Source {
    /// The project's table, where it has one.
    pub table: Option<String>,
    /// The link: its element, its name, its file, and the table's name there.
    pub link: Option<LinkSource>,
    pub keynotes: usize,
    pub pending: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LinkSource {
    /// None where the project no longer links the file: the copy stays, and can't be synced.
    pub id: Option<Id>,
    pub name: String,
    pub path: String,
    pub table: Option<String>,
    pub status: &'static str,
}

/// Every place the project's keynotes can come from: its tables, then what its links hold.
pub fn sources(m: &Model) -> Vec<Source> {
    let mut links: BTreeMap<&str, (Id, &crate::model::Link)> = BTreeMap::new();
    // From the lookup: the window asks each frame.
    for id in m.lookup().rare("link") {
        if let Some(Element::Link(l)) = m.elements.get(id) {
            links.entry(l.path.as_str()).or_insert((id, l));
        }
    }
    let stem = |path: &str| Path::new(path).file_stem().map_or_else(|| path.to_string(), |s| s.to_string_lossy().into_owned());
    let mut out = Vec::new();
    let mut copied: HashSet<(&str, Guid)> = HashSet::new();
    for (name, t) in m.classification.tables.iter().filter(|(_, t)| t.system == KEYNOTE) {
        let link = t.link.as_ref().map(|l| {
            copied.insert((l.path.as_str(), l.table));
            let element = links.get(l.path.as_str());
            let there = m.loaded.get(&l.path).map(|other| table_of(other, l.table).map(|(n, _)| n.clone()));
            let status = match (element, &there) {
                (None, _) => "not linked",
                (_, None) => "not loaded",
                (_, Some(None)) => "gone from its file",
                _ => "loaded",
            };
            LinkSource {
                id: element.map(|(id, _)| *id),
                name: element.map_or_else(|| stem(&l.path), |(_, l)| l.name.clone()),
                path: l.path.clone(),
                table: there.flatten(),
                status,
            }
        });
        out.push(Source { table: Some(name.clone()), link, keynotes: t.items.len(), pending: pending(t) });
    }
    for (path, (id, l)) in links {
        let Some(other) = m.loaded.get(path) else { continue };
        for (name, t) in own_tables(other) {
            if other.library.guid(&Kind::Classification, name).is_none_or(|g| copied.contains(&(path, g))) {
                continue;
            }
            let link =
                LinkSource { id: Some(id), name: l.name.clone(), path: path.to_string(), table: Some(name.clone()), status: "loaded" };
            out.push(Source { table: None, link: Some(link), keynotes: t.items.len(), pending: 0 });
        }
    }
    out
}

/// The keynote table a command is about: `table`, or the one in use.
fn table_param(c: &str, m: &Model, p: &Value) -> Result<Option<String>, String> {
    let Some(name) = name_param(c, p, "table")? else { return Ok(using(m).map(String::from)) };
    match m.classification.tables.get(&name) {
        Some(t) if t.system == KEYNOTE => Ok(Some(name)),
        Some(_) => Err(bad(c, format!("`{name}` isn't a table of keynotes"))),
        None => Err(bad(c, format!("there's no keynote table `{name}`: `keynotes` lists them"))),
    }
}

/// The `keynotes` command: where the project's keynotes can come from, which are in use, and a table's keynotes.
pub(crate) fn list(s: &mut Session, p: &Value) -> R {
    let c = "keynotes";
    only(c, p, &["table"])?;
    let m = &s.model;
    let sources: Vec<Value> = sources(m)
        .into_iter()
        .map(|x| {
            let link = x.link.as_ref().map(|l| json!({"id": l.id, "name": l.name, "path": l.path, "table": l.table}));
            json!({"table": x.table, "link": link, "status": x.link.as_ref().map(|l| l.status), "keynotes": x.keynotes, "pending": x.pending})
        })
        .collect();
    let mut reply = json!({"using": using(m), "sources": sources});
    if let Some(name) = table_param(c, m, p)?
        && let Some(t) = m.classification.tables.get(&name)
    {
        let rows: Vec<Value> = t
            .items
            .iter()
            .map(|i| {
                let (change, was) = match &i.change {
                    None => (None, None),
                    Some(Change::Added) => (Some("added"), None),
                    Some(Change::Edited(was)) => (Some("edited"), Some(json!({"key": was.key, "text": was.text}))),
                };
                let mut row = json!({"id": i.guid, "key": i.code, "text": i.title, "under": i.parent});
                if let Some(change) = change {
                    row["change"] = json!(change);
                    row["was"] = json!(was);
                }
                row
            })
            .collect();
        let removed: Vec<Value> = t
            .link
            .iter()
            .flat_map(|l| &l.removed)
            .map(|r| json!({"id": r.guid, "key": r.was.key, "text": r.was.text, "change": "removed"}))
            .collect();
        (reply["table"], reply["rows"], reply["removed"], reply["pending"]) = (json!(name), json!(rows), json!(removed), json!(pending(t)));
    }
    Ok(reply)
}

/// The link `v` names: an element's id or GUID, or a link's name.
fn link_param(c: &str, m: &Model, v: &Value) -> Result<crate::model::Link, String> {
    let named = v.as_str().map(str::trim);
    let by_id = serde_json::from_value::<Guid>(v.clone()).ok().and_then(|g| m.elements.get(g));
    let link = match by_id {
        Some(Element::Link(l)) => Some(l),
        _ => m.elements.values().find_map(|e| match e {
            Element::Link(l) if Some(l.name.as_str()) == named => Some(l),
            _ => None,
        }),
    };
    link.cloned().ok_or_else(|| bad(c, format!("there's no link {v}: `links` lists them")))
}

/// The `keynote_source` command: the keynotes the project uses, a table's of its own or a link's.
pub(crate) fn source(s: &mut Session, p: &Value) -> R {
    let c = "keynote_source";
    only(c, p, &["table", "link"])?;
    let name = match p.get("link") {
        v if absent(v) => table_param(c, &s.model, p)?.ok_or_else(|| bad(c, "say the `table` or the `link` whose keynotes to use"))?,
        Some(v) => copy_of(s, c, &link_param(c, &s.model, v)?, name_param(c, p, "table")?)?,
        None => return Err(bad(c, "say the `table` or the `link` whose keynotes to use")),
    };
    if holders(&s.model).is_empty() {
        make_parameters(s, &json!({"system": KEYNOTE})).map_err(|e| e.replace("classification_parameters", c))?;
    }
    let m = s.model_mut();
    // The parameters just made have their GUIDs with the library's next sync: those bound to the system's table are they.
    let mut held = holders(m);
    if held.is_empty() {
        let made = |b: &super::Binding| b.form == Form::Code && b.parameter == "Keynote Number";
        held = m.classification.bindings.iter().enumerate().filter(|(_, b)| made(b)).map(|(n, _)| n).collect();
    }
    let mut keys: BTreeSet<String> = BTreeSet::new();
    for n in held {
        let Some(b) = m.classification.bindings.get_mut(n) else { continue };
        b.table.clone_from(&name);
        let parameter = b.parameter.clone();
        if let Some(q) = m.parameters.get(&parameter) {
            keys.extend(q.type_values.values().filter_map(Value::as_str).map(String::from));
            if q.scope == Scope::Instance {
                keys.extend(m.elements.values().filter_map(|e| Some(e.params()?.get(&parameter)?.as_str()?.to_string())));
            }
        }
    }
    reword(m, &name);
    let t = m.classification.tables.get(&name);
    let there: HashSet<&str> = t.iter().flat_map(|t| &t.items).map(|i| i.code.as_str()).collect();
    let lost: Vec<&String> = keys.iter().filter(|k| !there.contains(k.as_str())).collect();
    Ok(
        json!({"table": name, "keynotes": there.len(), "not_in_it": lost.iter().take(200).collect::<Vec<_>>(), "not_in_it_count": lost.len()}),
    )
}

/// The project's copy of a link's keynotes, made where it has none: its name.
fn copy_of(s: &mut Session, c: &str, l: &crate::model::Link, table: Option<String>) -> Result<String, String> {
    let copies: Vec<(String, Guid)> = s
        .model
        .classification
        .tables
        .iter()
        .filter_map(|(n, t)| Some((n.clone(), t.link.as_ref().filter(|k| k.path == l.path)?.table)))
        .collect();
    let Some(other) = s.model.loaded.get(&l.path).cloned() else {
        // Its file isn't read, but what it held is here.
        return match copies.as_slice() {
            [(n, _)] if table.is_none() => Ok(n.clone()),
            _ => Err(bad(c, format!("link `{}` isn't loaded: `reload` it first", l.name))),
        };
    };
    let held: Vec<(&String, &Table)> = own_tables(&other).filter(|(n, _)| table.as_ref().is_none_or(|t| t == *n)).collect();
    let (theirs, t) = match held.as_slice() {
        [one] => *one,
        [] => {
            return Err(bad(c, format!("link `{}` holds no keynotes{}", l.name, table.map_or(String::new(), |t| format!(" named `{t}`")))));
        }
        many => {
            let names: Vec<&str> = many.iter().map(|(n, _)| n.as_str()).collect();
            return Err(bad(c, format!("link `{}` holds several tables of keynotes; say the `table`: {}", l.name, names.join(", "))));
        }
    };
    let g = other.library.guid(&Kind::Classification, theirs).ok_or_else(|| bad(c, format!("`{theirs}` has no GUID in its file")))?;
    if let Some((n, _)) = copies.iter().find(|(_, x)| *x == g) {
        return Ok(n.clone());
    }
    let m = s.model_mut();
    // The same file linked again from elsewhere: its copy, with what waits in it, is this link's.
    let elsewhere = m.classification.tables.iter().find(|(_, t)| t.link.as_ref().is_some_and(|k| k.table == g)).map(|(n, _)| n.clone());
    if let Some(n) = elsewhere {
        let linked = |path: &str| m.elements.values().any(|e| matches!(e, Element::Link(l) if l.path == path));
        if !m.classification.tables.get(&n).and_then(|t| t.link.as_ref()).is_some_and(|k| linked(&k.path)) {
            if let Some(k) = m.classification.tables.get_mut(&n).and_then(|t| t.link.as_mut()) {
                k.path.clone_from(&l.path);
            }
            pull_from(m, &l.path, &other);
            return Ok(n);
        }
    }
    if m.classification.tables.len() >= MAX_TABLES {
        return Err(bad(c, format!("a project holds up to {MAX_TABLES} tables")));
    }
    let from = if held.len() == 1 && own_tables(&other).count() == 1 { l.name.clone() } else { format!("{}: {theirs}", l.name) };
    let from: String = from.chars().take(MAX_TEXT - 20).collect();
    let name = (1..)
        .map(|n| if n == 1 { format!("Keynote ({from})") } else { format!("Keynote ({from}) {n}") })
        .find(|n| !m.classification.tables.contains_key(n))
        .unwrap_or_default();
    let source = Path::new(&l.path).file_name().map(|n| n.to_string_lossy().chars().take(MAX_TEXT).collect()).unwrap_or_default();
    let copy = Table { source, link: Some(Linked { path: l.path.clone(), table: g, removed: Vec::new() }), ..t.clone() };
    m.classification.tables.insert(name.clone(), copy);
    Ok(name)
}

/// A list of keynotes' ids (or keys) under `key`.
fn named(c: &str, p: &Value, key: &str) -> Result<Vec<String>, String> {
    let list: Vec<String> = match p.get(key) {
        v if absent(v) => return Ok(Vec::new()),
        Some(v) => serde_json::from_value(v.clone()).map_err(|_| bad(c, format!("`{key}` is a list of keynotes' ids")))?,
        None => return Ok(Vec::new()),
    };
    if list.len() > MAX_EDIT {
        return Err(bad(c, format!("`{key}` names up to {MAX_EDIT} at once")));
    }
    Ok(list)
}

/// A line of text a keynote can hold.
fn line(c: &str, what: &str, text: &str, most: usize) -> Result<String, String> {
    let text = text.trim();
    if text.chars().any(char::is_control) {
        return Err(bad(c, format!("a keynote's {what} is one line, with no tabs")));
    }
    if text.chars().count() > most {
        return Err(bad(c, format!("a keynote's {what} is up to {most} characters")));
    }
    Ok(text.to_string())
}

/// The `keynote_edit` command: keynotes written, changed, taken out and put back, all or none.
pub(crate) fn edit(s: &mut Session, p: &Value) -> R {
    let c = "keynote_edit";
    only(c, p, &["table", "set", "remove", "revert"])?;
    let set: Vec<Value> = match p.get("set") {
        v if absent(v) => Vec::new(),
        Some(Value::Array(list)) if list.len() <= MAX_EDIT => list.clone(),
        _ => return Err(bad(c, format!("`set` is a list of up to {MAX_EDIT} of {{id?, key, text, under?}}"))),
    };
    let (remove, revert) = (named(c, p, "remove")?, named(c, p, "revert")?);
    if set.is_empty() && remove.is_empty() && revert.is_empty() {
        return Err(bad(c, "say what to `set`, `remove` or `revert`"));
    }
    // With none in use, the project's own: made with its first keynote.
    let own = || super::system(KEYNOTE).and_then(|s| Some(s.table_name(s.tables.first()?))).unwrap_or_else(|| "Keynote".into());
    let name = table_param(c, &s.model, p)?.unwrap_or_else(own);
    let t = match s.model.classification.tables.get(&name) {
        Some(t) if t.system == KEYNOTE => t.clone(),
        Some(_) => return Err(bad(c, format!("`{name}` isn't a table of keynotes"))),
        None => Table { system: KEYNOTE.into(), ..Table::default() },
    };
    let (mut all, mut first) = (states(&t.items), base(&t));
    let by_key: HashMap<&str, Guid> = t.items.iter().map(|i| (i.code.as_str(), i.guid)).collect();
    let find = |x: &str| guid_in(x).or_else(|| by_key.get(x.trim()).copied());
    let none = |x: &str| bad(c, format!("there's no keynote `{x}` in `{name}`"));

    for x in &revert {
        let g = find(x).ok_or_else(|| none(x))?;
        match first.remove(&g) {
            Some(s) => drop(all.insert(g, s)),
            // Written here: the file never had it.
            None => drop(all.remove(&g).ok_or_else(|| none(x))?),
        }
    }
    let mut groups: Vec<(Guid, String)> = Vec::new();
    let (mut added, mut touched) = (Vec::new(), Vec::new());
    for x in &set {
        only(c, x, &["id", "key", "text", "under"])?;
        let id = string(c, x, "id")?;
        let key = string(c, x, "key")?.map(|k| line(c, "key", &k, MAX_CODE)).transpose()?;
        let text = string(c, x, "text")?.map(|k| line(c, "text", &k, MAX_TEXT)).transpose()?;
        if key.as_ref().is_some_and(String::is_empty) {
            return Err(bad(c, "a keynote's key isn't empty"));
        }
        let (g, before) = match &id {
            Some(id) => {
                let g = find(id).filter(|g| all.contains_key(g)).ok_or_else(|| none(id))?;
                (g, all.get(&g).cloned())
            }
            None => (Guid::new(), None),
        };
        let mut now = before.clone().unwrap_or_default();
        match (key, &before) {
            (Some(k), _) => now.key = k,
            (None, None) => return Err(bad(c, "a new keynote needs its `key`")),
            _ => {}
        }
        now.text = text.unwrap_or(now.text);
        match x.get("under") {
            None => {}
            Some(Value::Null) => now.under = None,
            Some(Value::String(u)) if u.trim().is_empty() => now.under = None,
            Some(Value::String(u)) => groups.push((g, u.trim().to_string())),
            Some(v) => return Err(bad(c, format!("`under` is the key or the id of the keynote above, not {v}"))),
        }
        if before.is_none() {
            added.push(g);
        }
        all.insert(g, now);
        touched.push(g);
    }
    for x in &remove {
        let g = find(x).filter(|g| all.contains_key(g)).ok_or_else(|| none(x))?;
        all.remove(&g);
    }
    // By the keys they have now, so that one can go under another written with it.
    let now_by_key: HashMap<String, Guid> = all.iter().map(|(g, s)| (s.key.clone(), *g)).collect();
    for (g, u) in groups {
        let above = guid_in(&u).filter(|x| all.contains_key(x)).or_else(|| now_by_key.get(&u).copied()).ok_or_else(|| none(&u))?;
        if let Some(s) = all.get_mut(&g) {
            s.under = Some(above.to_string());
        }
    }
    if all.len() > MAX_ITEMS {
        return Err(bad(c, format!("a table holds up to {MAX_ITEMS} keynotes")));
    }
    let above = |g: Guid| all.get(&g).and_then(|s| s.under.as_deref()).and_then(guid_in);
    for g in &touched {
        let mut at = above(*g);
        for _ in 0..all.len() {
            match at {
                Some(x) if x == *g => {
                    return Err(bad(c, format!("keynote `{}` can't go under itself", all.get(g).map_or("", |s| s.key.as_str()))));
                }
                Some(x) => at = above(x),
                None => break,
            }
        }
    }
    let mut seen = HashSet::new();
    if let Some(s) = all.values().find(|s| !seen.insert(s.key.as_str())) {
        return Err(bad(c, format!("two keynotes would have the key `{}`", s.key)));
    }
    let orphans = all.values().filter(|s| s.under.as_deref().and_then(guid_in).is_some_and(|g| !all.contains_key(&g))).count();
    if orphans > 0 && !remove.is_empty() {
        return Err(bad(c, format!("{orphans} keynotes stand under it: take them out too, or put them under another")));
    }
    let order: Vec<Guid> = t.items.iter().map(|i| i.guid).collect();
    let there: HashSet<Guid> = order.iter().copied().collect();
    // What is written here in one go keeps the order it was given in where the keys don't say.
    let mut extra: Vec<Guid> = added.iter().copied().filter(|g| all.contains_key(g)).collect();
    extra.extend(t.link.iter().flat_map(|l| &l.removed).map(|r| r.guid).filter(|g| all.contains_key(g) && !there.contains(g)));
    let mut now = Table { items: assemble(&order, &extra, &all, &HashMap::new()), ..t.clone() };
    track(&t, &mut now);
    let told: Vec<Value> = touched
        .iter()
        .filter_map(|g| all.get(g).map(|s| (g, s)))
        .map(|(g, s)| {
            let mut v = shown(s, &all);
            v["id"] = json!(g);
            v
        })
        .collect();
    let m = s.model_mut();
    m.classification.tables.entry(name.clone()).or_insert(t).link = now.link;
    replace(m, &name, now.items);
    let waiting = m.classification.tables.get(&name).map_or(0, pending);
    Ok(json!({"table": name, "set": told, "removed": remove.len(), "reverted": revert.len(), "pending": waiting}))
}

/// The `keynote_sync` command: a link's keynotes changed here written to its file, and what changed there taken in.
pub(crate) fn sync(s: &mut Session, p: &Value) -> R {
    let c = "keynote_sync";
    only(c, p, &["table", "ids", "take", "dry_run"])?;
    let dry_run = flag(c, p, "dry_run")?;
    let take: BTreeMap<String, Take> = match p.get("take") {
        v if absent(v) => BTreeMap::new(),
        Some(v) => serde_json::from_value(v.clone()).map_err(|_| bad(c, "`take` is {keynote's id: `mine` or `theirs`}"))?,
        None => BTreeMap::new(),
    };
    if take.len() > MAX_EDIT {
        return Err(bad(c, format!("`take` decides up to {MAX_EDIT} at once")));
    }
    let own = || bad(c, "the project uses no keynotes of a link: `keynote_source {link}` does, and only those have a file to sync with");
    let name = table_param(c, &s.model, p)?.ok_or_else(own)?;
    let mine = s.model.classification.tables.get(&name).cloned().ok_or_else(own)?;
    let link = mine.link.clone().ok_or_else(own)?;
    if let Some(how) = s.read_only.filter(|_| !dry_run) {
        return Err(format!("`{c}` would write into {}, and this project is one {READ_ONLY}: {how}", link.path));
    }
    if s.central_root.is_some() {
        return Err(bad(c, "a central folder's links are read as they were published: sync from a project of your own"));
    }
    // By id, or by key as it is here; the decided ones are of those synced.
    let by_key: HashMap<&str, Guid> = mine.items.iter().map(|i| (i.code.as_str(), i.guid)).collect();
    let find = |x: &str| {
        let g = guid_in(x).or_else(|| by_key.get(x.trim()).copied());
        g.ok_or_else(|| bad(c, format!("there's no keynote `{x}` in `{name}`")))
    };
    let ids = named(c, p, "ids")?.iter().map(|x| find(x)).collect::<Result<HashSet<Guid>, _>>()?;
    let take = take.iter().map(|(x, t)| Ok((find(x)?, *t))).collect::<Result<HashMap<Guid, Take>, String>>()?;
    let picked = !absent(p.get("ids"));

    let path = beside(s, &link.path);
    if !crate::files::is_project(&path) {
        return Err(bad(c, format!("{} isn't a BIMCraft project", path.display())));
    }
    // The file itself, not a shortcut to it, which writing would replace.
    let path = std::fs::canonicalize(&path).map_err(|e| bad(c, format!("{}: {e}", path.display())))?;
    if s.path.as_deref().is_some_and(|own| same_file(own, &path)) {
        return Err(bad(c, "the link is to this project itself"));
    }
    let _lock = if dry_run { None } else { Some(Lock::take(&path).map_err(|e| bad(c, e))?) };
    for _ in 0..4 {
        let read_at = stamp(&path);
        let from = read_source(&path).map_err(|e| bad(c, e))?;
        let Some((theirs_name, theirs)) = table_of(&from.model, link.table) else {
            return Err(bad(c, format!("{} no longer holds these keynotes", path.display())));
        };
        let theirs_name = theirs_name.clone();
        let mut here = mine.clone();
        let now = adopt(&mut here, theirs);
        let new = |g: &Guid| now.get(g).copied().unwrap_or(*g);
        let only: HashSet<Guid> = ids.iter().map(new).collect();
        let take: HashMap<Guid, Take> = take.iter().map(|(g, t)| (new(g), *t)).collect();
        let merged = merge(&here, theirs, picked.then_some(&only), &take);

        // Told by how it is here, and how it was for one taken out.
        let (at_hand, there) = (states(&here.items), states(&theirs.items));
        let base = |g: Guid| {
            let edited = here.items.iter().find(|i| i.guid == g).and_then(|i| match &i.change {
                Some(Change::Edited(was)) => Some(was.clone()),
                _ => None,
            });
            edited.or_else(|| here.link.iter().flat_map(|l| &l.removed).find(|r| r.guid == g).map(|r| r.was.clone()))
        };
        let key = |g: Guid| at_hand.get(&g).cloned().or_else(|| base(g)).map(|s| s.key);
        let written: Vec<Value> = merged.written.iter().map(|(g, what)| json!({"id": g, "key": key(*g), "change": what})).collect();
        let conflicts: Vec<Value> = merged
            .conflicts
            .iter()
            .map(|x| {
                json!({"id": x.guid, "key": key(x.guid), "why": x.why, "can_keep_mine": x.decide, "mine": at_hand.get(&x.guid).map(|s| shown(s, &at_hand)),
                       "theirs": there.get(&x.guid).map(|s| shown(s, &there)), "was": base(x.guid).map(|s| shown(&s, &at_hand))})
            })
            .collect();
        let mut reply = json!({"table": name, "file": path, "written": written, "conflicts": conflicts});
        if dry_run {
            reply["pending"] = json!(pending(&mine));
            return Ok(reply);
        }
        let mut other = from.model;
        if let Some(items) = merged.file {
            if from.left_out > 0 {
                let why = "holds what this version of BIMCraft doesn't know, and writing it would lose that: sync with the newer one";
                return Err(bad(c, format!("{} {why}", path.display())));
            }
            let meta = std::fs::metadata(&path).map_err(|e| bad(c, format!("{}: {e}", path.display())))?;
            if meta.permissions().readonly() {
                return Err(bad(c, format!("{} is read-only: its keynotes can be used and not changed", path.display())));
            }
            let m = Arc::make_mut(&mut other);
            replace(m, &theirs_name, items);
            m.check().map_err(|e| bad(c, format!("{}: {e}", path.display())))?;
            // Written again since it was read, by someone who saved it: from what it holds now.
            let still = || read_at.is_some() && stamp(&path) == read_at;
            if !write_model(m, &path, from.zipped, still).map_err(|e| bad(c, e))? {
                continue;
            }
            // The new file is as open to the others who share it as the one it replaced.
            #[cfg(unix)]
            let _ = std::fs::set_permissions(&path, meta.permissions());
        }
        let m = s.model_mut();
        m.classification.tables.insert(name.clone(), merged.mine);
        let received = pull_from(m, &link.path, &other);
        // Where the link is drawn, it is as its file is now.
        if m.loaded.contains_key(&link.path) {
            m.loaded.insert(link.path.clone(), other);
        }
        reply["received"] = json!(received);
        reply["pending"] = json!(m.classification.tables.get(&name).map_or(0, pending));
        return Ok(reply);
    }
    Err(bad(c, format!("{} is being saved over and over by someone else: try again in a moment", path.display())))
}
