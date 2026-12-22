//! Valve boxes and the zone valves standing in them. A box's valves are components of their own, so each is a zone, a row of a
//! schedule and a pick; what makes them the box's is where they stand. A box has as many slots as its type's `Valves`, evenly
//! along its length from its inlet's end, numbered from 1; a valve in a slot is turned across the box, so every outlet comes out
//! of the one long side, and its inlet meets the manifold down the box's middle. The box takes its valves along when it is moved,
//! turned, mirrored or copied, and with it when it is deleted.

use std::collections::BTreeSet;

use super::zones::{self, ZONE};
use crate::derived::Group;
use crate::family::Category;
use crate::geom::P2;
use crate::model::{Component, Element, Id, Model};

/// How far off square to its box, as the sine of the angle, a valve may stand and still be in a slot.
const ASKEW: f64 = 0.2;

/// A valve box in plan: where it stands, the way its length and its outlets' side run, half its length and width, mm, and its
/// slots.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    pub at: P2,
    pub along: P2,
    pub across: P2,
    pub half: P2,
    pub slots: usize,
}

/// A valve's place in a box: the box and the slot's number, from 1 at its inlet's end.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Seat {
    pub id: Id,
    pub number: usize,
}

impl Frame {
    /// Box `c`'s; none for any other component, and for a box whose family gives no `Length` and `Width`.
    pub fn of(m: &Model, c: &Component) -> Option<Frame> {
        let f = m.families.get(&c.family)?;
        if f.category != Category::IrrigationValve || f.kind.as_deref() != Some("valve_box") {
            return None;
        }
        let x = |name: &str| crate::plants::generic::number(f, c, name).filter(|x| x.is_finite() && *x > 0.0);
        let half = P2(x("Length")? / 2.0, x("Width")? / 2.0);
        let slots = x(zones::CAPACITY).map_or(0, |n| n.min(1000.0) as usize);
        let placed = m.component_placement(c);
        let (sin, cos) = c.angle.to_radians().sin_cos();
        let flip = if c.mirrored { -1.0 } else { 1.0 };
        let at = P2(placed.insertion[0], placed.insertion[1]);
        Some(Frame { at, along: P2(cos, sin), across: P2(-sin * flip, cos * flip), half, slots })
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

    /// How far apart its slots are.
    pub fn pitch(&self) -> f64 {
        2.0 * self.half.0 / self.slots.max(1) as f64
    }

    /// The middle of slot `number` along the box, from its middle.
    pub fn slot(&self, number: usize) -> f64 {
        (number as f64 - 0.5) * self.pitch() - self.half.0
    }

    /// The number of the slot at `x` along the box.
    pub fn number(&self, x: f64) -> usize {
        ((((x + self.half.0) / self.pitch()).floor().max(0.0) as usize) + 1).min(self.slots.max(1))
    }

    /// Where a valve `hub` from its middle to each end stands in slot `number`: its inlet on the manifold down the middle, or as
    /// near it as keeps its outlet in the box.
    pub fn stand(&self, number: usize, hub: f64) -> P2 {
        self.model(P2(self.slot(number), hub.min((self.half.1 - hub).max(0.0))))
    }

    /// The heading of the valves in it, degrees: across, out of its outlets' side.
    pub fn heading(&self) -> f64 {
        self.across.1.atan2(self.across.0).to_degrees().rem_euclid(360.0)
    }
}

/// The irrigation valves of `m` whose kind is `kind`, by id.
fn of_kind(m: &Model, kind: &str) -> BTreeSet<Id> {
    let lookup = m.lookup();
    let is =
        |family: &str| m.families.get(family).is_some_and(|f| f.category == Category::IrrigationValve && f.kind.as_deref() == Some(kind));
    let mine = lookup.groups().filter(|(g, _)| matches!(g, Group::Component { family, .. } if is(family)));
    mine.flat_map(|(g, _)| lookup.group_between(g, f64::NAN, f64::NAN)).collect()
}

fn component(m: &Model, id: Id) -> Option<&Component> {
    match m.elements.get(id) {
        Some(Element::Component(c)) => Some(c),
        _ => None,
    }
}

/// Every valve box and its frame, by id.
pub fn boxes(m: &Model) -> Vec<(Id, Frame)> {
    of_kind(m, "valve_box").into_iter().filter_map(|id| Some((id, Frame::of(m, component(m, id)?)?))).collect()
}

/// The valve box over `q`, the first by id.
pub fn over(m: &Model, q: P2) -> Option<(Id, Frame)> {
    boxes(m).into_iter().find(|(_, f)| f.holds(q))
}

/// The zone valves standing in box `id`, by id: each in the first box over it.
pub fn valves_in(m: &Model, id: Id) -> Vec<Id> {
    if component(m, id).and_then(|c| Frame::of(m, c)).is_none() {
        return Vec::new();
    }
    let all = boxes(m);
    let within = |v: &Id| component(m, *v).and_then(|c| all.iter().find(|(_, f)| f.holds(c.at))).is_some_and(|(b, _)| *b == id);
    of_kind(m, "zone_valve").into_iter().filter(within).collect()
}

/// The box and the slot component `c` is in, with the box's frame: none for one that isn't a zone valve in a box, turned across
/// it with its outlet to the outlets' side.
pub fn seated(m: &Model, c: &Component) -> Option<(Seat, Frame)> {
    let f = m.families.get(&c.family)?;
    if f.category != Category::IrrigationValve || f.kind.as_deref() != Some("zone_valve") {
        return None;
    }
    let (id, frame) = over(m, c.at)?;
    let (sin, cos) = c.angle.to_radians().sin_cos();
    let square = P2(cos, sin).dot(frame.along).abs() <= ASKEW && P2(cos, sin).dot(frame.across) > 0.0;
    (square && frame.slots > 0).then(|| (Seat { id, number: frame.number(frame.local(c.at).0) }, frame))
}

/// The slot valve `id` is in.
pub fn seat(m: &Model, id: Id) -> Option<Seat> {
    seated(m, component(m, id)?).map(|(s, _)| s)
}

/// The free slot of box `id` nearest to `q`; none where it is full.
pub fn free(m: &Model, id: Id, frame: &Frame, q: P2) -> Option<usize> {
    let inside = valves_in(m, id);
    if inside.len() >= frame.slots {
        return None;
    }
    let taken: BTreeSet<usize> = inside.iter().filter_map(|v| Some(frame.number(frame.local(component(m, *v)?.at).0))).collect();
    let x = frame.local(q).0;
    (1..=frame.slots).filter(|n| !taken.contains(n)).min_by(|a, b| (frame.slot(*a) - x).abs().total_cmp(&(frame.slot(*b) - x).abs()))
}

/// `ids` and the valves of the boxes among them, each once.
pub fn with_valves(m: &Model, ids: &[Id]) -> Vec<Id> {
    let mut out = ids.to_vec();
    let boxed: Vec<Id> = ids.iter().copied().filter(|id| component(m, *id).is_some_and(|c| Frame::of(m, c).is_some())).collect();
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

/// A box before a change of its own, and the valves in its slots: what [`reseat`] puts right after it.
pub struct Before {
    id: Id,
    offset: f64,
    depth: Option<f64>,
    seats: Vec<(Id, usize)>,
}

fn depth(m: &Model, c: &Component) -> Option<f64> {
    crate::plants::generic::number(m.families.get(&c.family)?, c, super::starters::PIPE_DEPTH)
}

/// The boxes among `ids` with valves in their slots, as they are.
pub fn before(m: &Model, ids: &[Id]) -> Vec<Before> {
    let of = |id: &Id| {
        let c = component(m, *id)?;
        Frame::of(m, c)?;
        let seats: Vec<(Id, usize)> =
            valves_in(m, *id).into_iter().filter_map(|v| seat(m, v).filter(|s| s.id == *id).map(|s| (v, s.number))).collect();
        (!seats.is_empty()).then(|| Before { id: *id, offset: c.offset, depth: depth(m, c), seats })
    };
    ids.iter().filter_map(of).collect()
}

/// The changes, each `modify`'s params, that put the valves of box `was` back in their slots as the box now stands, as far up
/// or down as it went and at its connector's depth; one whose slot is gone stays where it is.
pub fn reseat(m: &Model, was: &Before) -> Vec<serde_json::Value> {
    let Some((c, frame)) = component(m, was.id).and_then(|c| Some((c, Frame::of(m, c)?))) else { return Vec::new() };
    let (up, deep) = (c.offset - was.offset, depth(m, c).filter(|d| Some(*d) != was.depth));
    let mut out = Vec::new();
    for (v, number) in was.seats.iter().filter(|(_, n)| *n <= frame.slots) {
        let Some(c) = component(m, *v) else { continue };
        let (at, angle) = (frame.stand(*number, hub(m, c)), frame.heading());
        let mut p = serde_json::Map::new();
        if c.at.dist(at) > 1e-3 {
            p.insert("at".into(), serde_json::json!([at.0, at.1]));
        }
        if (c.angle - angle).abs() > 1e-6 {
            p.insert("angle".into(), serde_json::json!(angle));
        }
        // On a host its height is the host's; only one standing on its level is raised.
        if up.abs() > 1e-6 && c.host.is_none() {
            p.insert("offset".into(), serde_json::json!(c.offset + up));
        }
        if let Some(d) = deep {
            p.insert("params".into(), serde_json::json!({super::starters::PIPE_DEPTH: d}));
        }
        if !p.is_empty() {
            p.insert("id".into(), serde_json::json!(v));
            out.push(serde_json::Value::Object(p));
        }
    }
    out
}

/// How far valve `c`'s inlet and outlet are from its middle, mm.
pub fn hub(m: &Model, c: &Component) -> f64 {
    let made = m.families.get(&c.family).and_then(|f| f.connector_values(&c.type_name, &c.params).ok()).unwrap_or_default();
    made.iter().filter_map(|k| k.at).map(|a| a[0].abs()).fold(0.0, f64::max)
}

/// The zone valves among `ids`, just copied, that stand in a box and have a name another zone has, each named the next: a copy
/// of a box waters zones of its own.
pub fn renamed(m: &mut Model, ids: &[Id]) {
    for &id in ids {
        if seat(m, id).is_none() {
            continue;
        }
        let name = zones::zone_name(m, id);
        if !of_kind(m, "zone_valve").into_iter().any(|v| v != id && zones::zone_name(m, v) == name) {
            continue;
        }
        let next = names(m, 1).pop();
        if let (Some(Element::Component(c)), Some(next)) = (m.elements.get_mut(id), next) {
            c.params.insert(ZONE.into(), serde_json::Value::String(next));
        }
    }
}
