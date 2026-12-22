//! A framed wall's members changed by hand: one given another section or number of plies, or left out (Revit's framing
//! elements edited one by one). Each is a [`MemberEdit`] in the wall's `framing_edits`, keyed by the member's `key`, with an id
//! and a GUID of its own ([`crate::library::HasPart`]). The members are still worked out from the wall ([`super::wall`]); the
//! edits are laid over them after, so the 3D view, plans, sections, the schedule, the cut list and IFC all take them. An edit
//! whose member is no longer there (a window moved away, the studs laid out again) sleeps, and wakes when it comes back.
//!
//! A member given another size keeps its place: an upright one stays centred where it stood, along the wall and across it; a
//! lying one stays centred across the wall, on what it lay on (a top plate and a sill under what they lay under). Nothing
//! round it moves; one that comes out wider than the structure layer or runs into another member is warned of.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::{EPS, Framing, Grain, Member, Role};
use crate::commands::bad;
use crate::engine::Session;
use crate::model::Model;

#[cfg(model_provider)]
include!(concat!(env!("BIMCRAFT_PROVIDER_ROOT"), "/editing.rs"));

/// The most edits a wall holds.
pub const MAX_EDITS: usize = 4096;
/// The longest a member's key is, in characters.
pub const MAX_KEY: usize = 200;
/// The most plies a member edited is of.
pub const MAX_PLIES: u32 = 8;
/// The deepest or thickest a section edited is, mm.
pub const MAX_SECTION: f64 = 1000.0;

/// One member of a framed wall, by its key, given another section or number of plies, or left out.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MemberEdit {
    #[serde(default, skip_serializing_if = "crate::ids::unset")]
    pub id: crate::ids::Id,
    #[serde(default, skip_serializing_if = "crate::ids::Guid::is_nil")]
    pub guid: crate::ids::Guid,
    /// The member's key, as `framing` lists it.
    pub key: String,
    #[cfg(model_provider)]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub station: Option<f64>,
    #[cfg(model_provider)]
    #[serde(default, skip_serializing_if = "MemberData::empty")]
    pub work: MemberData,
    /// One ply's section as sawn, mm, in place of the type's: [thickness, depth] as `framing` gives it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub section: Option<[f64; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plies: Option<u32>,
    /// Left out: the wall is framed without it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub excluded: bool,
    /// What it is called on a framing plan, as a Revit beam's Mark (`G1`, `H3`): what a framing tag with `label: Mark` reads.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mark: Option<String>,
}

impl MemberEdit {
    /// Whether it changes nothing, so it goes.
    fn is_empty(&self) -> bool {
        #[cfg(model_provider)]
        if self.station.is_some() || !self.work.empty() {
            return false;
        }
        self.section.is_none() && self.plies.is_none() && !self.excluded && self.mark.is_none()
    }
}

impl crate::library::HasPart for MemberEdit {
    fn ident(&mut self) -> (&mut crate::ids::Id, &mut crate::ids::Guid) {
        (&mut self.id, &mut self.guid)
    }
}

/// What a wall's edits must be, which `Model::check` asks: not too many, each of a key, one to a key, a section and plies in
/// range.
pub(crate) fn check(edits: &[MemberEdit]) -> Result<(), String> {
    if edits.len() > MAX_EDITS {
        return Err(format!("{} framing members edited; a wall holds {MAX_EDITS} at most", edits.len()));
    }
    let mut keys = std::collections::BTreeSet::new();
    for e in edits {
        if e.key.is_empty() || e.key.chars().count() > MAX_KEY {
            return Err(format!("a framing member's key is 1 to {MAX_KEY} characters: `{}`", e.key));
        }
        if !keys.insert(e.key.as_str()) {
            return Err(format!("framing member `{}` is edited twice; one edit a member", e.key));
        }
        #[cfg(model_provider)]
        validate_member(e)?;
        if let Some(s) = e.section
            && !s.iter().all(|x| x.is_finite() && *x >= 1.0 && *x <= MAX_SECTION)
        {
            return Err(format!("framing member `{}`: its section {s:?} is two sizes from 1 to {MAX_SECTION} mm", e.key));
        }
        if let Some(p) = e.plies
            && !(1..=MAX_PLIES).contains(&p)
        {
            return Err(format!("framing member `{}`: {p} plies; a member is of 1 to {MAX_PLIES}", e.key));
        }
        if let Some(mark) = &e.mark
            && (mark.trim().is_empty() || mark.chars().count() > crate::model::MAX_TEXT)
        {
            return Err(format!("framing member `{}`: its mark is 1 to {} characters", e.key, crate::model::MAX_TEXT));
        }
    }
    Ok(())
}

/// Framing `f` (a wall's, its structure layer `[interior side, exterior side]` across it) with `edits` laid over it: the
/// members left out gone, those resized in their place, and a warning for each that no longer fits.
pub(crate) fn apply(f: &mut Framing, edits: &[MemberEdit], layer: [f64; 2]) {
    if edits.is_empty() {
        return;
    }
    let by_key: std::collections::HashMap<&str, &MemberEdit> = edits.iter().map(|e| (e.key.as_str(), e)).collect();
    f.members.retain(|m| !by_key.get(m.key.as_str()).is_some_and(|e| e.excluded));
    let mut resized = Vec::new();
    for (i, member) in f.members.iter_mut().enumerate() {
        let Some(e) = by_key.get(member.key.as_str()) else { continue };
        if e.section.is_none() && e.plies.is_none() {
            continue;
        }
        resize(member, e.section.unwrap_or(member.section), e.plies.unwrap_or(member.plies));
        resized.push(i);
    }
    for i in resized {
        let Some(member) = f.members.get(i) else { continue };
        if member.across[0] < layer[0] - EPS || member.across[1] > layer[1] + EPS {
            f.warnings.push(format!(
                "{} `{}` is {:.0} mm deep across the wall, deeper than its {:.0} mm structure layer",
                member.role.name(),
                member.key,
                member.across[1] - member.across[0],
                layer[1] - layer[0]
            ));
        }
        if let Some(other) = f.members.iter().enumerate().find(|(j, o)| *j != i && overlap(member, o)).map(|(_, o)| o) {
            f.warnings.push(format!("{} `{}` runs into {} `{}`", member.role.name(), member.key, other.role.name(), other.key));
        }
    }
}

/// How wide `m` is along its run, across the wall and up, as its section and plies make it, for its role: an upright one's plies
/// side by side along the wall; a header's on edge side by side across it, or flat stacked; a plate's, a sill's or blocking's
/// stacked.
fn extents(m: &Member, section: [f64; 2], plies: u32) -> (Option<f64>, f64, Option<f64>) {
    let p = f64::from(plies.max(1));
    match (m.grain, m.role) {
        (Grain::Up, _) => (Some(p * section[0]), section[1], None),
        (_, Role::Header) if flat_header(m) => (None, section[1], Some(p * section[0])),
        (_, Role::Header) => (None, p * section[0], Some(section[1])),
        _ => (None, section[1], Some(p * section[0])),
    }
}

/// `m`'s plies, each a member of one ply where it lies in `m`: side by side along the wall for an upright one, across it for a
/// header on edge, stacked for the rest ([`extents`]). Drawn one by one, a doubled stud shows the joint between its two.
pub fn plies(m: &Member) -> Vec<Member> {
    let n = m.plies.max(1);
    if n == 1 {
        return vec![m.clone()];
    }
    let part = |r: [f64; 2], i: u32| {
        let k = (r[1] - r[0]) / f64::from(n);
        [r[0] + k * f64::from(i), r[0] + k * f64::from(i + 1)]
    };
    (0..n)
        .map(|i| {
            let mut ply = Member { plies: 1, ..m.clone() };
            match (m.grain, m.role) {
                (Grain::Up, _) => ply.s = part(m.s, i),
                (_, Role::Header) if !flat_header(m) => ply.across = part(m.across, i),
                // Stacked, each end's height shared out alike, a sloped top's too.
                _ => {
                    let at = |end: usize, j: u32| m.bottom[end] + (m.top[end] - m.bottom[end]) * f64::from(j) / f64::from(n);
                    ply.bottom = [at(0, i), at(1, i)];
                    ply.top = [at(0, i + 1), at(1, i + 1)];
                }
            }
            ply
        })
        .collect()
}

/// Whether header `m` lies flat: as wide across the wall as its section is deep, not its plies side by side.
fn flat_header(m: &Member) -> bool {
    let wide = m.across[1] - m.across[0];
    (wide - m.section[1]).abs() < (wide - f64::from(m.plies) * m.section[0]).abs()
}

/// `m` given `section` and `plies` in its place: see the module's notes.
fn resize(m: &mut Member, section: [f64; 2], plies: u32) {
    let (s_old, across_old, up_old) = extents(m, m.section, m.plies);
    let (s_new, across_new, up_new) = extents(m, section, plies);
    let centred = |r: [f64; 2], old: f64, new: f64| {
        let c = (r[0] + r[1]) / 2.0;
        if old > EPS { [c - new / 2.0, c + new / 2.0] } else { r }
    };
    m.across = centred(m.across, across_old, across_new);
    if let (Some(old), Some(new)) = (s_old, s_new) {
        m.s = centred(m.s, old, new);
    }
    if let (Some(old), Some(new)) = (up_old, up_new)
        && old > EPS
    {
        let k = new / old;
        // A top plate and a sill keep their tops, under what they lie under; the rest their bottoms.
        if matches!(m.role, Role::TopPlate | Role::Sill) {
            m.bottom = [0, 1].map(|i| m.top[i] - (m.top[i] - m.bottom[i]) * k);
        } else {
            m.top = [0, 1].map(|i| m.bottom[i] + (m.top[i] - m.bottom[i]) * k);
        }
    }
    m.section = section;
    m.plies = plies;
}

/// Whether two members of one wall share more than a touch: their boxes along it, across it and up overlap.
pub(super) fn overlap(a: &Member, b: &Member) -> bool {
    let up = |m: &Member| (m.bottom[0].min(m.bottom[1]), m.top[0].max(m.top[1]));
    let ((a0, a1), (b0, b1)) = (up(a), up(b));
    let apart = |x: [f64; 2], y: [f64; 2]| x[1] <= y[0] + EPS || y[1] <= x[0] + EPS;
    !(apart(a.s, b.s) || apart(a.across, b.across) || a1 <= b0 + EPS || b1 <= a0 + EPS)
}

/// `framing_member`: members of a framed wall given another section or plies, left out, taken back in, or reset.
pub(crate) fn command(s: &mut Session, p: &Value) -> Result<Value, String> {
    #[cfg(model_provider)]
    if let Some(result) = provider_edit(s, p) {
        return result;
    }
    let c = "framing_member";
    crate::commands::only(c, p, &["id", "key", "keys", "section", "plies", "exclude", "reset", "mark"])?;
    let m = &s.model;
    let ids = crate::commands::ids_param(c, m, p)?;
    let [id] = ids[..] else { return Err(bad(c, "`id`, one framed wall, floor or roof, is required")) };
    let wall = match m.elements.get(id) {
        Some(crate::model::Element::Wall(w)) => {
            if m.wall_framing(w).is_none() {
                return Err(bad(c, format!("wall {id} isn't framed: `frame` it first")));
            }
            true
        }
        Some(crate::model::Element::Floor(_) | crate::model::Element::Roof(_)) => {
            if super::of(m, id).ok().flatten().is_none() {
                return Err(bad(c, format!("{} {id} isn't framed: `frame` it first", m.elements.get(id).map_or("", |e| e.category()))));
            }
            false
        }
        _ => return Err(bad(c, format!("{id} isn't a wall, a floor or a roof: only their framing members are edited one by one"))),
    };
    let mut keys: Vec<String> = match (p.get("key"), p.get("keys")) {
        (Some(k), None) => vec![k.as_str().ok_or_else(|| bad(c, "`key` is a member's key, as `framing` lists it"))?.to_string()],
        (None, Some(Value::Array(ks))) => ks
            .iter()
            .map(|k| k.as_str().map(String::from).ok_or_else(|| bad(c, "`keys` are members' keys, as `framing` lists them")))
            .collect::<Result<_, _>>()?,
        _ => return Err(bad(c, "give `key`, one member's key, or `keys`, a list of them, as `framing` lists them")),
    };
    keys.dedup();
    if keys.is_empty() || keys.len() > MAX_EDITS {
        return Err(bad(c, format!("1 to {MAX_EDITS} keys")));
    }
    let section = match p.get("section") {
        None | Some(Value::Null) => None,
        Some(v) => {
            let a: Vec<f64> = v.as_array().map(|a| a.iter().filter_map(Value::as_f64).collect()).unwrap_or_default();
            match a[..] {
                [t, d] if [t, d].iter().all(|x| x.is_finite() && *x >= 1.0 && *x <= MAX_SECTION) => Some([t, d]),
                _ => return Err(bad(c, format!("`section` is [thickness, depth], each 1 to {MAX_SECTION} mm"))),
            }
        }
    };
    let plies = match p.get("plies") {
        None | Some(Value::Null) => None,
        Some(v) => Some(
            v.as_u64()
                .and_then(|n| u32::try_from(n).ok())
                .filter(|n| (1..=MAX_PLIES).contains(n))
                .ok_or_else(|| bad(c, format!("`plies` is a whole number from 1 to {MAX_PLIES}")))?,
        ),
    };
    let flag = |k: &str| match p.get(k) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Bool(b)) => Ok(Some(*b)),
        Some(_) => Err(bad(c, format!("`{k}` is true or false"))),
    };
    let (exclude, reset) = (flag("exclude")?, flag("reset")?.unwrap_or(false));
    // A mark: text sets it, null or "" takes it away; absent, it stays.
    let mark: Option<Option<String>> = match p.get("mark") {
        None => None,
        Some(Value::Null) => Some(None),
        Some(Value::String(t)) if t.trim().is_empty() => Some(None),
        Some(Value::String(t)) if t.trim().chars().count() <= crate::model::MAX_TEXT => Some(Some(t.trim().to_string())),
        Some(_) => return Err(bad(c, format!("`mark` is text of 1 to {} characters, or null to take it away", crate::model::MAX_TEXT))),
    };
    if !reset && section.is_none() && plies.is_none() && exclude.is_none() && mark.is_none() {
        return Err(bad(c, "give `section`, `plies`, `exclude`, `mark` or `reset`"));
    }
    if !wall && (section.is_some() || plies.is_some() || exclude.is_some()) {
        return Err(bad(
            c,
            "a floor's or a roof's framing members take a `mark` (or `reset`) only, not yet another size or being left out",
        ));
    }
    // Every key must name a member the host has, as it is framed without its edits; a reset may name an edit that sleeps.
    let all = if wall { super::unedited(m, id) } else { super::of(m, id) };
    let all = all.map_err(|e| bad(c, format!("{id}: {e}")))?.map(|f| f.members).unwrap_or_default();
    let had = edits_of(m, id).cloned().unwrap_or_default();
    let edited = |k: &String| reset && had.iter().any(|e| &e.key == k);
    if let Some(k) = keys.iter().find(|k| !all.iter().any(|x| &x.key == *k) && !edited(k)) {
        return Err(bad(c, format!("{id} has no framing member `{k}`; `framing {{id: {id}}}` lists its members' keys")));
    }
    let Some(edits) = s.model_mut().elements.get_mut(id).and_then(edits_mut) else { return Err(bad(c, "no such host")) };
    for k in &keys {
        let at = edits.iter().position(|e| &e.key == k);
        let mut e = at.map(|i| edits[i].clone()).unwrap_or_else(|| MemberEdit { key: k.clone(), ..MemberEdit::default() });
        if reset {
            e = MemberEdit { id: e.id, guid: e.guid, key: k.clone(), ..MemberEdit::default() };
        }
        if section.is_some() {
            e.section = section;
        }
        if plies.is_some() {
            e.plies = plies;
        }
        if let Some(x) = exclude {
            e.excluded = x;
        }
        if let Some(x) = &mark {
            e.mark = x.clone();
        }
        match (at, e.is_empty()) {
            (Some(i), true) => {
                edits.remove(i);
            }
            (Some(i), false) => edits[i] = e,
            (None, false) => edits.push(e),
            (None, true) => {}
        }
    }
    let m = &s.model;
    let f = super::of(m, id).map_err(|e| bad(c, format!("{id}: {e}")))?;
    let members: Vec<Value> = f
        .as_ref()
        .map(|f| f.members.iter().filter(|x| keys.contains(&x.key)).map(|x| super::member_json(f, x)).collect())
        .unwrap_or_default();
    let edits = edits_of(m, id).map(|e| serde_json::to_value(e).unwrap_or(Value::Null)).unwrap_or(Value::Null);
    let mut warnings = f.as_ref().map(|f| f.warnings.clone()).unwrap_or_default();
    if let (Some(Some(mark)), Some(f)) = (&mark, &f) {
        warnings.extend(duplicate_marks(m, id, f, &keys, mark));
    }
    Ok(json!({"id": id, "members": members, "edits": edits, "warnings": warnings}))
}

/// A warning for each other member, of any framed host, marked `mark` but of another section than host `id`'s members
/// `keys` are, as Revit warns that elements share a Mark: kept, not refused.
fn duplicate_marks(m: &Model, id: crate::model::Id, f: &Framing, keys: &[String], mark: &str) -> Vec<String> {
    let size = |x: &Member| [x.section[0].round() as i64, x.section[1].round() as i64, i64::from(x.plies)];
    let ours: Vec<[i64; 3]> = f.members.iter().filter(|x| keys.contains(&x.key)).map(size).collect();
    let mut out = Vec::new();
    for (host, e) in m.elements.iter() {
        let edits = match e {
            crate::model::Element::Wall(w) => &w.framing_edits,
            crate::model::Element::Floor(x) => &x.framing_edits,
            crate::model::Element::Roof(x) => &x.framing_edits,
            _ => continue,
        };
        let marked: Vec<&str> = edits.iter().filter(|e| e.mark.as_deref() == Some(mark)).map(|e| e.key.as_str()).collect();
        if marked.is_empty() {
            continue;
        }
        let Some(theirs) = super::tags::framing(m, *host) else { continue };
        for key in marked {
            if *host == id && keys.iter().any(|k| k == key) {
                continue;
            }
            if let Some(x) = theirs.members.iter().find(|x| x.key == key)
                && !ours.contains(&size(x))
                && out.len() < 16
            {
                out.push(format!("mark `{mark}` is also on {}'s member `{key}`, of another size", m.shown(*host)));
            }
        }
    }
    out
}

/// Host `id`'s framing edits: a wall's, a floor's or a roof's.
pub fn edits_of(m: &Model, id: crate::model::Id) -> Option<&Vec<MemberEdit>> {
    match m.elements.get(id)? {
        crate::model::Element::Wall(w) => Some(&w.framing_edits),
        crate::model::Element::Floor(f) => Some(&f.framing_edits),
        crate::model::Element::Roof(r) => Some(&r.framing_edits),
        _ => None,
    }
}

fn edits_mut(e: &mut crate::model::Element) -> Option<&mut Vec<MemberEdit>> {
    match e {
        crate::model::Element::Wall(w) => Some(&mut w.framing_edits),
        crate::model::Element::Floor(f) => Some(&mut f.framing_edits),
        crate::model::Element::Roof(r) => Some(&mut r.framing_edits),
        _ => None,
    }
}

/// The members of framing `f` the line through `far` and `near` passes through, of those `keep` keeps, the one nearest `near`'s
/// side first: each with its key and where the line leaves it on that side, as a share of `far` to `near`. What Tab picks in a
/// 3D view, a section or an elevation: `far` a point on the cursor's ray, `near` one nearer the camera (`Camera::point_at`).
pub fn on_ray(f: &Framing, far: [f64; 3], near: [f64; 3], keep: &dyn Fn(&Member) -> bool) -> Vec<(String, f64)> {
    let local = |p: [f64; 3]| {
        let (u, v) = (f.x_axis, f.depth_axis());
        let d = crate::geom::P2(p[0], p[1]) - f.origin;
        [d.dot(u), d.dot(v), p[2]]
    };
    let (a, b) = (local(far), local(near));
    let mut hits: Vec<(String, f64)> = f
        .members
        .iter()
        .filter(|m| m.frame.is_none() && keep(m))
        .filter_map(|m| {
            let lo = [m.s[0], m.across[0], m.bottom[0].min(m.bottom[1])];
            let hi = [m.s[1], m.across[1], m.top[0].max(m.top[1])];
            let (mut t0, mut t1) = (f64::NEG_INFINITY, f64::INFINITY);
            for k in 0..3 {
                let d = b[k] - a[k];
                if d.abs() < 1e-12 {
                    if a[k] < lo[k] || a[k] > hi[k] {
                        return None;
                    }
                    continue;
                }
                let (u, v) = ((lo[k] - a[k]) / d, (hi[k] - a[k]) / d);
                t0 = t0.max(u.min(v));
                t1 = t1.min(u.max(v));
            }
            (t1 >= t0 && t0.is_finite() && t1.is_finite()).then(|| (m.key.clone(), t1))
        })
        .collect();
    hits.sort_by(|x, y| y.1.total_cmp(&x.1));
    hits
}

/// The members of framing `f` a plan cutting at height `z` shows within `reach` mm of point `q`: their keys, nearest first. What
/// Tab picks in a plan.
pub fn in_plan(f: &Framing, q: crate::geom::P2, z: f64, reach: f64) -> Vec<String> {
    let d = q - f.origin;
    let (s, a) = (d.dot(f.x_axis), d.dot(f.depth_axis()));
    let mut near: Vec<(f64, String)> = f
        .members
        .iter()
        .filter(|m| m.frame.is_none())
        .filter_map(|m| {
            let [s0, s1] = m.cut_at(z)?;
            let gap = |x: f64, r: [f64; 2]| (r[0] - x).max(x - r[1]).max(0.0);
            let off = gap(s, [s0.min(s1), s0.max(s1)]).hypot(gap(a, m.across));
            (off <= reach).then(|| (off + (m.across[1] - m.across[0]).min(m.s[1] - m.s[0]) * 1e-6, m.key.clone()))
        })
        .collect();
    near.sort_by(|x, y| x.0.total_cmp(&y.0));
    near.into_iter().map(|(_, k)| k).collect()
}

/// A member of framing `f` as its eight corners in the model, bottom four then top four: what a view outlines when it is picked.
pub fn corners(f: &Framing, m: &Member) -> [[f64; 3]; 8] {
    let [origin, x] = f.frame_of(m);
    let at = |s: f64, a: f64, z: f64| {
        let p = origin + x * s + x.perp() * a;
        [p.0, p.1, z]
    };
    let [s0, s1] = m.s;
    let [a0, a1] = m.across;
    [
        at(s0, a0, m.bottom[0]),
        at(s1, a0, m.bottom[1]),
        at(s1, a1, m.bottom[1]),
        at(s0, a1, m.bottom[0]),
        at(s0, a0, m.top[0]),
        at(s1, a0, m.top[1]),
        at(s1, a1, m.top[1]),
        at(s0, a1, m.top[0]),
    ]
}

/// The edit of host `id`'s member `key` (a wall's, a floor's or a roof's), if it has one.
pub fn of<'a>(m: &'a Model, id: crate::model::Id, key: &str) -> Option<&'a MemberEdit> {
    edits_of(m, id)?.iter().find(|e| e.key == key)
}
