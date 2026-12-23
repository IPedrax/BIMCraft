//! Valve boxes and the zone valves in them. A box's valves are components of their own, so each is a zone, a row of a schedule
//! and a pick; each holds its box's GUID and its number there ([`InBox`]). They stand along the manifold down the box's middle,
//! evenly, numbered from the inlet's end: in a row, every outlet out of the one long side, or, in a box that is `Branching`, in
//! pairs back to back, the odd ones out of that side and the even out of the other.
//!
//! **[`keep`]** runs after every command and holds a box and its valves together, whatever changed: the box's `Valves` changed
//! makes that many, a valve placed in it or taken out changes `Valves`, and each stands in its place. A box too small for its
//! valves is no error: they stand closer, and [`tight`] says so.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::starters::{BOX_DEPTH, BRANCHING, PIPE_DEPTH, WALL};
use super::zones::{self, ZONE};
use crate::derived::Group;
use crate::engine::Session;
use crate::family::{Category, Family};
use crate::geom::P2;
use crate::ids::Guid;
use crate::model::{Component, Element, Id, Model};

/// The most valves one box has.
pub const MOST: usize = 100;

/// A zone valve's place in a valve box: the box, and its number there, from 1 at the inlet's end.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InBox {
    #[serde(rename = "box")]
    pub of: Guid,
    pub number: usize,
}

/// A valve box in plan: where it stands, the way its length and its first outlets' side run, half its length and width, mm, how
/// many valves it has and whether they branch off both sides of its manifold.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    pub at: P2,
    pub along: P2,
    pub across: P2,
    pub half: P2,
    pub count: usize,
    pub branching: bool,
}

/// A valve's place in a box: the box and the valve's number.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Seat {
    pub id: Id,
    pub number: usize,
}

fn number(f: &Family, c: &Component, name: &str) -> Option<f64> {
    crate::plants::generic::number(f, c, name).filter(|x| x.is_finite())
}

/// Whether family `f` is a valve box's that says its size.
fn is_box(f: &Family) -> bool {
    f.category == Category::IrrigationValve && f.kind.as_deref() == Some("valve_box")
}

/// Yes or no parameter `name` of `c`.
fn yes(f: &Family, c: &Component, name: &str) -> bool {
    let own = c.params.get(name).or_else(|| f.types.get(&c.type_name).and_then(|t| t.get(name)));
    own.or_else(|| f.parameters.iter().find(|p| p.name == name).map(|p| &p.value)).is_some_and(|v| v.as_bool() == Some(true))
}

/// How many valves box `c` asks for: its `Valves`, its own or, in a project of before they were, its type's.
fn asked(m: &Model, c: &Component) -> Option<usize> {
    let f = m.families.get(&c.family).filter(|f| is_box(f))?;
    number(f, c, zones::CAPACITY).map(|n| n.clamp(0.0, MOST as f64) as usize)
}

/// Whether each box of family `f` has a `Valves` of its own.
pub fn counts(f: &Family) -> bool {
    f.parameters.iter().any(|p| p.name == zones::CAPACITY && p.instance)
}

impl Frame {
    /// Box `c`'s, with the valves in it, or for one that has none yet (a preview) those it asks for; none for any other
    /// component, and for a box whose family gives no `Length` and `Width`.
    pub fn of(m: &Model, c: &Component) -> Option<Frame> {
        let f = m.families.get(&c.family).filter(|f| is_box(f))?;
        let near = m.lookup().components_near(c.level, c.at, 1.0);
        let mine = near.into_iter().find(|id| component(m, *id).is_some_and(|x| x == c));
        let has = mine.map_or(0, |id| valves_in(m, id).len());
        // With none yet, those it will have.
        let count = if has == 0 && counts(f) { asked(m, c).unwrap_or(0) } else { has };
        Frame::with(m, f, c, count)
    }

    fn with(m: &Model, f: &Family, c: &Component, count: usize) -> Option<Frame> {
        let half = |name: &str| number(f, c, name).filter(|x| *x > 0.0).map(|x| x / 2.0);
        let half = P2(half("Length")?, half("Width")?);
        let placed = m.component_placement(c);
        let (sin, cos) = c.angle.to_radians().sin_cos();
        let flip = if c.mirrored { -1.0 } else { 1.0 };
        let at = P2(placed.insertion[0], placed.insertion[1]);
        let (along, across) = (P2(cos, sin), P2(-sin * flip, cos * flip));
        Some(Frame { at, along, across, half, count, branching: yes(f, c, BRANCHING) })
    }

    /// Box `id`'s, as it would be with `count` valves.
    pub fn at(m: &Model, id: Id, count: usize) -> Option<Frame> {
        let c = component(m, id)?;
        Frame::with(m, m.families.get(&c.family).filter(|f| is_box(f))?, c, count)
    }

    /// Model point `q` in the box's axes, from its middle.
    pub fn local(&self, q: P2) -> P2 {
        let d = q - self.at;
        P2(d.dot(self.along), d.dot(self.across))
    }

    pub fn model(&self, p: P2) -> P2 {
        self.at + self.along * p.0 + self.across * p.1
    }

    pub fn holds(&self, q: P2) -> bool {
        let p = self.local(q);
        p.0.abs() <= self.half.0 && p.1.abs() <= self.half.1
    }

    /// How many valves stand along it: a pair back to back counts once.
    pub fn columns(&self) -> usize {
        if self.branching { self.count.div_ceil(2) } else { self.count }.max(1)
    }

    /// Valve `number`'s column, from 0 at the inlet's end, and whether its outlet is on the first side.
    pub fn place(&self, number: usize) -> (usize, bool) {
        let k = number.saturating_sub(1);
        if self.branching { (k / 2, k.is_multiple_of(2)) } else { (k, true) }
    }

    /// How far apart its columns are.
    pub fn pitch(&self) -> f64 {
        2.0 * self.half.0 / self.columns() as f64
    }

    /// Where valve `number` is along the box, from its middle.
    pub fn along_at(&self, number: usize) -> f64 {
        (self.place(number).0 as f64 + 0.5) * self.pitch() - self.half.0
    }

    /// Where a valve `hub` from its middle to each end stands as `number`: its inlet on the manifold down the middle, or as near
    /// it as keeps its outlet in the box.
    pub fn stand(&self, number: usize, hub: f64) -> P2 {
        let off = hub.min((self.half.1 - hub).max(0.0));
        self.model(P2(self.along_at(number), if self.place(number).1 { off } else { -off }))
    }

    /// The heading of valve `number`, degrees: across the box, out of its outlet's side.
    pub fn heading(&self, number: usize) -> f64 {
        let w = if self.place(number).1 { self.across } else { self.across * -1.0 };
        w.1.atan2(w.0).to_degrees().rem_euclid(360.0)
    }
}

/// The irrigation valves of `m` whose kind is `kind`, by id.
fn of_kind(m: &Model, kind: &str) -> BTreeSet<Id> {
    components(m, |f| f.category == Category::IrrigationValve && f.kind.as_deref() == Some(kind))
}

/// The components of `m` whose family `is` one looked for, by id: those on a level, and those on a host, as on a toposolid.
pub(super) fn components(m: &Model, is: impl Fn(&Family) -> bool) -> BTreeSet<Id> {
    let lookup = m.lookup();
    let is = |family: &str| m.families.get(family).is_some_and(&is);
    let on_levels = lookup.groups().filter(|(g, _)| matches!(g, Group::Component { family, .. } if is(family)));
    let mut out: BTreeSet<Id> = on_levels.flat_map(|(g, _)| lookup.group_between(g, f64::NAN, f64::NAN)).collect();
    out.extend(lookup.other().filter(|id| component(m, *id).is_some_and(|c| c.host.is_some() && is(&c.family))));
    out
}

fn component(m: &Model, id: Id) -> Option<&Component> {
    match m.elements.get(id) {
        Some(Element::Component(c)) => Some(c),
        _ => None,
    }
}

/// Every valve box and its frame, by id.
pub fn boxes(m: &Model) -> Vec<(Id, Frame)> {
    of_kind(m, "valve_box").into_iter().filter_map(|id| Some((id, Frame::at(m, id, valves_in(m, id).len())?))).collect()
}

/// The valve box over `q`, the first by id.
pub fn over(m: &Model, q: P2) -> Option<(Id, Frame)> {
    boxes(m).into_iter().find(|(_, f)| f.holds(q))
}

/// The zone valves of box `id`, in their order there.
pub fn valves_in(m: &Model, id: Id) -> Vec<Id> {
    let Some(g) = m.elements.guid(id) else { return Vec::new() };
    let of = |v: Id| component(m, v)?.in_box.filter(|b| b.of == g).map(|b| (b.number, v));
    let mut mine: Vec<(usize, Id)> = m.lookup().referrers(&g).filter_map(of).collect();
    mine.sort_unstable();
    mine.into_iter().map(|(_, v)| v).collect()
}

/// Whether no valve is in box `c`, one of the model's or being placed.
pub fn empty(m: &Model, c: &Component) -> bool {
    let near = m.lookup().components_near(c.level, c.at, 1.0);
    near.into_iter().find(|id| component(m, *id).is_some_and(|x| x == c)).is_none_or(|id| valves_in(m, id).is_empty())
}

/// The box valve `id` is in and its number there.
pub fn seat(m: &Model, id: Id) -> Option<Seat> {
    let b = component(m, id)?.in_box?;
    Some(Seat { id: m.elements.id(b.of)?, number: b.number })
}

/// Valve `c`'s place in its box, with the box's frame.
pub fn seated(m: &Model, c: &Component) -> Option<(Seat, Frame)> {
    let b = c.in_box?;
    let id = m.elements.id(b.of)?;
    Some((Seat { id, number: b.number }, Frame::at(m, id, valves_in(m, id).len())?))
}

/// `ids` and the valves of the boxes among them, each once.
pub fn with_valves(m: &Model, ids: &[Id]) -> Vec<Id> {
    let mut out = ids.to_vec();
    let is = |id: &Id| component(m, *id).and_then(|c| m.families.get(&c.family)).is_some_and(is_box);
    let boxed: Vec<Id> = ids.iter().copied().filter(is).collect();
    if boxed.is_empty() {
        return out;
    }
    let mut seen: BTreeSet<Id> = ids.iter().copied().collect();
    out.extend(boxed.into_iter().flat_map(|id| valves_in(m, id)).filter(|v| seen.insert(*v)));
    out
}

/// The next zone names nobody has, `Zone 1` on in the project's language, `n` of them.
pub fn names(m: &Model, n: usize) -> Vec<String> {
    let taken: BTreeSet<String> = of_kind(m, "zone_valve").into_iter().map(|v| zones::zone_name(m, v)).collect();
    let word = m.language.word("Zone");
    (1usize..).map(|k| format!("{word} {k}")).filter(|name| !taken.contains(name)).take(n).collect()
}

/// How far a valve of `family` and `ty` reaches from its middle to its inlet and its outlet, mm.
pub fn reach(f: &Family, ty: &str, params: &std::collections::BTreeMap<String, Value>) -> f64 {
    let made = f.connector_values(ty, params).unwrap_or_default();
    made.iter().filter_map(|k| k.at).map(|a| a[0].abs()).fold(0.0, f64::max)
}

/// How far valve `c`'s inlet and outlet are from its middle, mm.
pub fn hub(m: &Model, c: &Component) -> f64 {
    m.families.get(&c.family).map_or(0.0, |f| reach(f, &c.type_name, &c.params))
}

/// The room `count` valves of DN `dn`, `hub` from the middle to each end, need in a box, mm: its length and its width, walls and
/// all. The code's space is a DN 25 valve's; a larger one takes as much more as it is larger.
pub fn needs(space: f64, count: usize, branching: bool, dn: f64, hub: f64) -> P2 {
    let columns = if branching { count.div_ceil(2) } else { count };
    let wall = 2.0 * f64::from(WALL);
    P2(columns as f64 * space * (dn / 25.0).max(1.0) + wall, 4.0 * hub + wall)
}

/// How deep box `id` is, mm; none for one whose family doesn't say.
pub fn depth(m: &Model, id: Id) -> Option<f64> {
    let c = component(m, id)?;
    number(m.families.get(&c.family)?, c, BOX_DEPTH)
}

/// What does not fit in box `id`, each said; none where all does.
pub fn tight(m: &Model, id: Id) -> Vec<String> {
    let mine = valves_in(m, id);
    let Some((c, frame)) = component(m, id).zip(Frame::at(m, id, mine.len())) else { return Vec::new() };
    let Some(f) = m.families.get(&c.family) else { return Vec::new() };
    let valves: Vec<(&Component, &Family)> =
        mine.iter().filter_map(|v| component(m, *v)).filter_map(|v| Some((v, m.families.get(&v.family)?))).collect();
    let dn = valves.iter().filter_map(|(v, f)| number(f, v, super::starters::CONNECTION)).fold(0.0, f64::max);
    let hub = valves.iter().map(|(v, _)| hub(m, v)).fold(0.0, f64::max);
    let space = m.rules::<super::check::Limits>().valve_space_mm;
    let (need, has) = (needs(space, mine.len(), frame.branching, dn, hub), frame.half * 2.0);
    let len = |x: f64| m.length(x);
    let mut out = Vec::new();
    if !mine.is_empty() && space > 0.0 && need.0 > has.0 + 0.5 {
        let how = if frame.branching { "" } else { ", or `Branching`, valves on both sides" };
        out.push(format!("its {} valves need a box {} long, and it is {}: take a longer type{how}", mine.len(), len(need.0), len(has.0)));
    }
    if !mine.is_empty() && need.1 > has.1 + 0.5 {
        out.push(format!("its valves, {} from end to end, need a box {} wide, and it is {}", len(2.0 * hub), len(need.1), len(has.1)));
    }
    if let Some((deep, pipe)) = number(f, c, BOX_DEPTH).zip(number(f, c, PIPE_DEPTH))
        && pipe + 0.7 * dn > deep
    {
        out.push(format!("its pipes lie {} deep, and the box is {}: give it a greater `{BOX_DEPTH}`", len(pipe), len(deep)));
    }
    out
}

/// Every box something doesn't fit in, said of each.
pub fn warnings(m: &Model) -> Vec<String> {
    of_kind(m, "valve_box").into_iter().flat_map(|id| tight(m, id).into_iter().map(move |w| format!("valve box {id}: {w}"))).collect()
}

/// Box `c`'s own numbers within their limits.
pub fn check_component(who: &str, f: &Family, c: &Component) -> Result<(), String> {
    if !is_box(f) {
        return Ok(());
    }
    if let Some(n) = number(f, c, zones::CAPACITY).filter(|n| !(0.0..=MOST as f64).contains(n) || n.fract() != 0.0) {
        return Err(format!("{who}: `{}` is how many valves the box has, 0 to {MOST}, not {n}", zones::CAPACITY));
    }
    if let Some(d) = number(f, c, BOX_DEPTH).filter(|d| !(50.0..=5000.0).contains(d)) {
        return Err(format!("{who}: `{BOX_DEPTH}` is 50 to 5000 mm, not {d}"));
    }
    Ok(())
}

/// Whether something is joined to valve `id`'s inlet: a pipe of its own feeds it, not a box.
fn fed(m: &Model, id: Id) -> bool {
    let Some(c) = component(m, id) else { return false };
    let ports = m.ports();
    let near =
        |p: crate::view3d::P3| ports.near(p).iter().any(|x| x.id != id && (0..3).all(|i| (x.at[i] - p[i]).abs() <= crate::model::TOL));
    m.component_connectors(c).into_iter().any(|(k, at, _)| k.flow == crate::family::Flow::In && at.is_some_and(near))
}

fn set(s: &mut Session, id: Id, f: impl FnOnce(&mut Component)) {
    if let Some(Element::Component(c)) = s.model_mut().elements.get_mut(id) {
        f(c);
    }
}

/// After a command, `before` it the model as it was: every box and its valves put right ([the module's notes](self)).
pub(crate) fn keep(s: &mut Session, before: &Model) -> Result<(), String> {
    if matches!(s.model.changed_since(before), crate::ids::Changed::Ids(ids) if ids.is_empty())
        && s.model.families.same_allocation(&before.families)
    {
        return Ok(());
    }
    let (all, valves) = (of_kind(&s.model, "valve_box"), of_kind(&s.model, "zone_valve"));
    // Out of its box: moved out of it by itself, or its box is gone. In one: standing there with no pipe of its own at its inlet.
    let mut coming: Vec<(Id, f64, Id)> = Vec::new();
    let mut leaving = Vec::new();
    let frames = if all.is_empty() { Vec::new() } else { boxes(&s.model) };
    for v in valves {
        let m = &s.model;
        let Some(c) = component(m, v) else { continue };
        match c.in_box {
            Some(b) => {
                let own = m.elements.id(b.of).filter(|id| all.contains(id));
                let was = before.elements.id(m.guid(v)).and_then(|id| component(before, id));
                let moved = was.is_some_and(|w| w.in_box.map(|x| x.of) == Some(b.of) && w.at.dist(c.at) > 1e-3);
                let still = own.is_some_and(|id| before.elements.get(id) == m.elements.get(id));
                let out = moved && still && frames.iter().any(|(id, f)| Some(*id) == own && !f.holds(c.at));
                if own.is_none() || out {
                    leaving.push(v);
                }
            }
            None => {
                if let Some((id, f)) = frames.iter().find(|(_, f)| f.holds(c.at)).filter(|_| !fed(m, v)) {
                    coming.push((*id, f.local(c.at).0, v));
                }
            }
        }
    }
    for v in leaving {
        set(s, v, |c| c.in_box = None);
    }
    coming.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)).then(a.2.cmp(&b.2)));
    for (id, _, v) in coming {
        let (of, number) = (s.model.guid(id), valves_in(&s.model, id).len() + 1);
        set(s, v, |c| c.in_box = Some(InBox { of, number }));
    }
    for id in all {
        count(s, before, id)?;
        line_up(s, id)?;
        pipes_along(s, before, id);
    }
    Ok(())
}

/// The pipes that were joined to box `id` and its valves, and that the command left where they were, taken along to where the
/// connectors are now: a box moved, resized or given more valves keeps what was piped to it.
fn pipes_along(s: &mut Session, before: &Model, id: Id) {
    let m = &s.model;
    let places = |m: &Model, id: Id| -> Vec<Option<crate::view3d::P3>> {
        component(m, id).map(|c| m.component_connectors(c).into_iter().map(|(_, at, _)| at).collect()).unwrap_or_default()
    };
    // All found before any moves: a valve's new place may be where another's was.
    let mut moves = Vec::new();
    for part in std::iter::once(id).chain(valves_in(m, id)) {
        let Some(was) = before.elements.id(m.guid(part)) else { continue };
        for (old, new) in places(before, was).into_iter().zip(places(m, part)) {
            let Some((old, new)) = old.zip(new) else { continue };
            if (0..3).all(|i| (old[i] - new[i]).abs() <= 1e-3) {
                continue;
            }
            let still =
                |run: &Id| *run != part && m.elements.get(*run).is_some_and(|e| e.run().is_some() && before.elements.get(*run) == Some(e));
            let runs: BTreeSet<Id> = m.ports().near(old).iter().map(|x| x.id).filter(still).collect();
            moves.extend(runs.into_iter().map(|run| (run, old, new)));
        }
    }
    if !moves.is_empty() {
        let m = s.model_mut();
        for (run, old, new) in moves {
            crate::routing::solve::move_end(m, run, old, new);
        }
    }
}

/// Box `id` given as many valves as its `Valves` was changed to, the last ones taken away; else its `Valves` set to what it has.
fn count(s: &mut Session, before: &Model, id: Id) -> Result<(), String> {
    let m = &s.model;
    let Some(c) = component(m, id) else { return Ok(()) };
    let Some((f, want)) = m.families.get(&c.family).zip(asked(m, c)) else { return Ok(()) };
    if Frame::at(m, id, 0).is_none() {
        return Ok(());
    }
    let own = counts(f);
    let was = before.elements.id(m.guid(id)).and_then(|b| component(before, b)).map(|b| asked(before, b));
    let mine = valves_in(m, id);
    let changed = match was {
        Some(was) => was != Some(want),
        None => own,
    };
    if changed && mine.len() < want {
        let names = names(m, want - mine.len());
        super::commands::fill("valve", s, id, names, &json!({}))?;
    } else if changed && mine.len() > want {
        crate::commands::delete_elements(s, &mine[want..])?;
    }
    let has = valves_in(&s.model, id).len();
    if own && has != want {
        set(s, id, |c| {
            c.params.insert(zones::CAPACITY.into(), json!(has as f64));
        });
    }
    Ok(())
}

/// The valves of box `id` numbered from 1 and each put in its place: across the box, as far up as it stands, its pipe level with
/// the manifold.
fn line_up(s: &mut Session, id: Id) -> Result<(), String> {
    let mine = valves_in(&s.model, id);
    let Some(frame) = Frame::at(&s.model, id, mine.len()) else { return Ok(()) };
    for (k, v) in mine.into_iter().enumerate() {
        let place = k + 1;
        if component(&s.model, v).and_then(|c| c.in_box).is_some_and(|x| x.number != place) {
            set(s, v, |c| c.in_box = c.in_box.map(|x| InBox { number: place, ..x }));
        }
        let m = &s.model;
        let Some((c, b)) = component(m, v).zip(component(m, id)) else { continue };
        let (at, angle) = (frame.stand(place, hub(m, c)), frame.heading(place));
        let mut p = serde_json::Map::new();
        if c.at.dist(at) > 1e-3 {
            p.insert("at".into(), json!([at.0, at.1]));
        }
        let turn = (c.angle - angle).rem_euclid(360.0);
        if turn.min(360.0 - turn) > 1e-6 {
            p.insert("angle".into(), json!(angle));
        }
        // On a host its height is the host's; only one standing on its level is raised.
        if c.host.is_none() && b.host.is_none() && c.level == b.level && (c.offset - b.offset).abs() > 1e-6 {
            p.insert("offset".into(), json!(b.offset));
        }
        if !p.is_empty() {
            p.insert("id".into(), json!(v));
            crate::commands::run_modify(s, &Value::Object(p))?;
        }
        // Its pipe at the manifold's height, whatever the ground does between them.
        let m = &s.model;
        let Some((c, b)) = component(m, v).zip(component(m, id)) else { continue };
        let deep = |c: &Component| m.families.get(&c.family).and_then(|f| number(f, c, PIPE_DEPTH));
        let Some((has, manifold)) = deep(c).zip(deep(b)) else { continue };
        let up = m.component_placement(c).insertion[2] - m.component_placement(b).insertion[2];
        let want = (manifold + up).max(0.0);
        if (want - has).abs() > 1e-6 {
            set(s, v, |c| {
                c.params.insert(PIPE_DEPTH.into(), json!(want));
            });
        }
    }
    Ok(())
}

/// The zone valves among `ids`, just copied, that stand in a box and have a name another zone has, each named the next: a copy
/// of a box waters zones of its own.
pub fn renamed(m: &mut Model, ids: &[Id]) {
    for &id in ids {
        if component(m, id).is_none_or(|c| c.in_box.is_none()) {
            continue;
        }
        let name = zones::zone_name(m, id);
        if !of_kind(m, "zone_valve").into_iter().any(|v| v != id && zones::zone_name(m, v) == name) {
            continue;
        }
        let next = names(m, 1).pop();
        if let (Some(Element::Component(c)), Some(next)) = (m.elements.get_mut(id), next) {
            c.params.insert(ZONE.into(), Value::String(next));
        }
    }
}
