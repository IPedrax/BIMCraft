//! Graded Region: the ground as it stands kept, demolished in a phase, and a copy of it made in that phase to be the
//! proposed ground ([the site](../../../../docs/areas/site.md#graded-region)). The copy remembers what it was graded from
//! (`Toposolid::graded_from`), and Cut and Fill are worked out between the two ([`crate::site::cutfill`]).

use std::collections::BTreeSet;

use serde_json::{Value, json};

use crate::commands::{bad, element_id, only, string};
use crate::engine::Session;
use crate::ids::Guid;
use crate::model::{Element, Id, Model, Toposolid};
use crate::phasing::{self, CREATED, DEMOLISHED};
use crate::site::topo;

/// The place in the project's order of the phase toposolid `t` is made in: its first, unless it says.
fn made_in(m: &Model, t: &Toposolid) -> usize {
    t.params.get(CREATED).and_then(Value::as_str).and_then(|n| phasing::index(m, n)).unwrap_or(0)
}

/// What [`Model::check`] holds a graded toposolid `t` to: `from` an existing toposolid of its own, not graded itself,
/// made in an earlier phase.
pub fn check(m: &Model, who: &str, t: &Toposolid, from: Guid) -> Result<(), String> {
    let Some(Element::Toposolid(existing)) = m.elements.get(from) else {
        return Err(format!("{who}: it is graded from {}, which is not a toposolid", m.shown(from)));
    };
    if t.host.is_some() || existing.host.is_some() {
        return Err(format!("{who}: a graded region is a toposolid of its own graded from one of its own, not a sub-division"));
    }
    if existing.graded_from.is_some() {
        return Err(format!("{who}: it is graded from {}, which is itself a graded region; grade from the existing ground", m.shown(from)));
    }
    if made_in(m, t) <= made_in(m, existing) {
        return Err(format!(
            "{who}: the proposed ground's phase must come after the existing one's; set its Phase Created to a later phase"
        ));
    }
    Ok(())
}

/// The toposolid graded from the one whose GUID is `existing`, if one is.
pub fn graded_by(m: &Model, existing: Guid) -> Option<Id> {
    m.lookup().rare("toposolid").find(|id| matches!(m.elements.get(*id), Some(Element::Toposolid(t)) if t.graded_from == Some(existing)))
}

/// A copy of `t` to be an element of its own: its parts given no ids, so they get new ones.
fn copied(t: &Toposolid) -> Toposolid {
    let mut new = t.clone();
    new.shape.points.iter_mut().for_each(|x| (x.id, x.guid) = (0, Guid::default()));
    new.shape.lines.iter_mut().for_each(|x| (x.id, x.guid) = (0, Guid::default()));
    new.labels.iter_mut().for_each(|x| (x.id, x.guid) = (0, Guid::default()));
    new
}

/// The `graded_region` command.
pub fn graded_region(s: &mut Session, p: &Value) -> Result<Value, String> {
    let c = "graded_region";
    only(c, p, &["id", "phase"])?;
    let m = &s.model;
    let id = element_id(c, m, p.get("id").ok_or_else(|| bad(c, "`id`, the toposolid to grade, is required"))?)?;
    let Some(Element::Toposolid(t)) = m.elements.get(id).cloned() else {
        return Err(bad(c, format!("{id} is not a toposolid")));
    };
    if t.host.is_some() {
        return Err(bad(c, format!("{id} is a sub-division: grade the toposolid it divides, and it is copied with it")));
    }
    let existing = m.guid(id);
    if let Some(from) = t.graded_from.and_then(|g| m.elements.id(g)) {
        return Err(bad(
            c,
            format!("Toposolid {id} is itself the graded region of {from}: edit it, or grade {from} anew after deleting it"),
        ));
    }
    if let Some(by) = graded_by(m, existing) {
        return Err(bad(c, format!("Toposolid {id} is already graded by {by}: edit {by}")));
    }
    // The phase the grading is done in: the one named, the session's, or with neither the
    // one after the ground's, past a Demolition phase: the proposed ground is new work,
    // not demolition, so it is never made in that phase unless it is named.
    let made = made_in(m, &t);
    let at = match string(c, p, "phase")?.or_else(|| s.phase.clone()) {
        Some(name) => phasing::index(m, &name).ok_or_else(|| bad(c, format!("no phase `{name}` (there are: {})", m.phases.join(", "))))?,
        None if m.phases.get(made + 1).is_some_and(|p| p == m.language.word(bimcraft_i18n::msg!("Demolition"))) => made + 2,
        None => made + 1,
    };
    let Some(phase) = m.phases.get(at).cloned().filter(|_| at > made) else {
        return Err(bad(c, "Graded Region needs a phase after the ground's: add one with `phase`, or name a later one"));
    };
    if t.params.contains_key(DEMOLISHED) {
        return Err(bad(c, format!("Toposolid {id} is demolished already: grade the ground that stands")));
    }
    let mut taken: BTreeSet<String> = m
        .elements
        .values()
        .filter_map(|e| match e {
            Element::Toposolid(x) => Some(x.name.clone()),
            _ => None,
        })
        .collect();
    let word = m.language.word(bimcraft_i18n::msg!("Toposolid"));
    let mut name = || {
        let free = (1..).map(|k| format!("{word} {k}")).find(|n| !taken.contains(n)).unwrap_or_default();
        taken.insert(free.clone());
        free
    };
    // The proposed ground, and its sub-divisions with it, made in the phase; the existing ones come down in it.
    let mut proposed = copied(&t);
    proposed.graded_from = Some(existing);
    proposed.params.insert(CREATED.into(), json!(phase));
    proposed.name = name();
    let subs: Vec<(Id, Toposolid)> = topo::subdivisions(m, existing).into_iter().map(|(i, x)| (i, x.clone())).collect();
    let copies: Vec<Toposolid> = subs
        .iter()
        .map(|(_, sub)| {
            let mut new = copied(sub);
            new.params.insert(CREATED.into(), json!(phase));
            new.name = name();
            new
        })
        .collect();
    let m = s.model_mut();
    for old in std::iter::once(id).chain(subs.iter().map(|(i, _)| *i)) {
        if let Some(Element::Toposolid(x)) = m.elements.get_mut(old) {
            x.params.insert(DEMOLISHED.into(), json!(phase));
        }
    }
    let new_id = m.insert(Element::Toposolid(proposed));
    let host = m.guid(new_id);
    let mut subdivisions = Vec::new();
    for mut sub in copies {
        sub.host = Some(host);
        subdivisions.push(m.insert(Element::Toposolid(sub)));
    }
    // What stands on the existing ground stands on the proposed one from now on: it is the ground of the phases to come.
    let standing: Vec<Id> = m.lookup().referrers(&existing).collect();
    let mut moved: Vec<Id> = Vec::new();
    for other in standing {
        let took = match m.elements.get_mut(other) {
            Some(Element::Component(c)) => match c.host.as_mut() {
                Some(crate::hosting::Hosted { host: crate::hosting::HostRef::Face { element, .. }, .. }) if *element == existing => {
                    *element = host;
                    true
                }
                _ => false,
            },
            Some(Element::Wall(w)) if w.attach_base == Some(existing) => {
                w.attach_base = Some(host);
                true
            }
            Some(Element::Railing(r)) if r.hosts.contains(&existing) => {
                r.hosts.iter_mut().filter(|g| **g == existing).for_each(|g| *g = host);
                true
            }
            _ => false,
        };
        if took {
            moved.push(other);
        }
    }
    Ok(json!({"id": new_id, "existing": id, "phase": phase, "subdivisions": subdivisions, "moved": moved}))
}
