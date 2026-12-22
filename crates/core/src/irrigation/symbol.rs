//! The plan symbols of irrigation heads and valves, drawn in code at a size on paper, so they read at any scale. A family of the
//! two categories with symbols of its own draws those instead. The shapes are BIMCraft's own drawings; what each means and
//! where the conventions come from is in [the area's notes](../../../../docs/areas/irrigation.md#symbols).

use std::f64::consts::TAU;

use serde::{Deserialize, Serialize};

use super::boxes::{self, Frame};
use super::head::Sector;
use crate::derived::Group;
use crate::family::{Align, Category, Family, Mark, Tagged};
use crate::geom::P2;
use crate::ids::Key;
use crate::model::{Component, Element, Id, Model};
use crate::view3d::P3;

/// The subcategories of Irrigation Sprinklers: the edge of what a head wets, and the hatch over it.
pub const THROW: &str = "irrigationthrow";
pub const COVERAGE: &str = "irrigationcoverage";
/// How far from its middle the stub on each side of a valve's symbol ends, in halves of its size: where its pipes join.
const STUB: f64 = 1.6;
/// How far past a valve box's side the stubs of its inlet and its outlets end, in halves of its width.
const BOX_STUB: f64 = 0.35;
/// The narrowest slot of a valve box a plan draws, in sizes of a valve's symbol: under it the box is one symbol.
const SLOT: f64 = 0.25;
/// The most lines one head's hatch has.
const MAX_HATCH: usize = 200;

/// How large the symbols are on paper, mm, and how far apart the coverage's hatch lines: the irrigation code's
/// (`plumbing.irrigation_symbols`).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SymbolSizes {
    pub head_mm: f64,
    pub valve_mm: f64,
    pub hatch_mm: f64,
}

impl Default for SymbolSizes {
    fn default() -> Self {
        SymbolSizes { head_mm: 2.5, valve_mm: 4.0, hatch_mm: 2.0 }
    }
}

impl crate::codes::Section for SymbolSizes {
    const DISCIPLINE: crate::codes::Discipline = crate::codes::Discipline::Plumbing;
    const KEY: &'static str = "irrigation_symbols";
    fn check(&self) -> Result<(), String> {
        for (what, x) in [("head_mm", self.head_mm), ("valve_mm", self.valve_mm), ("hatch_mm", self.hatch_mm)] {
            if !x.is_finite() || !(0.2..=50.0).contains(&x) {
                return Err(format!("irrigation symbols: `{what}` is 0.2 to 50 mm on paper"));
            }
        }
        Ok(())
    }
}

/// The kinds with a symbol: a head's, then a valve's.
pub const HEADS: [&str; 5] = ["spray", "rotor", "impact", "bubbler", "drip_emitter"];
pub const VALVES: [&str; 5] = ["zone_valve", "master_valve", "valve_box", "quick_coupler", "backflow"];

/// Those water goes through, in on one side and out on the other.
const THROUGH: [&str; 3] = ["zone_valve", "master_valve", "backflow"];

/// Whether family `f`'s components are drawn by these symbols: a head or a valve of a kind above, no symbols of its own.
pub fn draws(f: &Family) -> bool {
    let known = |kinds: &[&str]| f.kind.as_deref().is_some_and(|k| kinds.contains(&k));
    f.symbols.is_empty()
        && match f.category {
            Category::IrrigationSprinkler => known(&HEADS),
            Category::IrrigationValve => known(&VALVES),
            _ => false,
        }
}

fn ring(r: f64) -> Vec<P2> {
    (0..=32).map(|k| polar(r, TAU * f64::from(k) / 32.0)).collect()
}

fn polar(r: f64, a: f64) -> P2 {
    P2(r * a.cos(), r * a.sin())
}

fn closed(mut pts: Vec<P2>) -> Vec<P2> {
    pts.extend(pts.first().copied());
    pts
}

fn filled(pts: Vec<P2>) -> Mark {
    Mark::Fill { rings: vec![pts], pattern: None, origin: P2(0.0, 0.0), x: P2(1.0, 0.0) }
}

/// Two triangles point to point along x, `r` from the middle to each end: a valve.
fn bow_tie(r: f64) -> Vec<P2> {
    let h = r * 0.6;
    closed(vec![P2(-r, -h), P2(r, h), P2(r, -h), P2(-r, h)])
}

/// An arrowhead `long` long and `wide` each side of its middle, its tip at `tip`, pointing `way` (a unit).
fn arrow(tip: P2, way: P2, long: f64, wide: f64) -> Mark {
    let (back, side) = (tip - way * long, P2(-way.1, way.0) * wide);
    Mark::Line(closed(vec![tip, back + side, back - side]))
}

/// The stub each side of a valve `r` from its middle to its edge, an arrowhead on its outlet's.
fn stubs(r: f64) -> [Mark; 3] {
    [
        Mark::Line(vec![P2(-r * STUB, 0.0), P2(-r, 0.0)]),
        Mark::Line(vec![P2(r, 0.0), P2(r * (STUB - 0.4), 0.0)]),
        arrow(P2(r * STUB, 0.0), P2(1.0, 0.0), r * 0.4, r * 0.22),
    ]
}

/// The symbol of `kind`, `size` across but for a valve's stubs, about the origin, facing heading `way` (the middle of a head's arc; a valve's x), a
/// head's of `arc` radians.
pub fn marks(kind: &str, size: f64, way: f64, arc: f64) -> Vec<Mark> {
    let r = size / 2.0;
    let turn = |p: P2| P2(p.0 * way.cos() - p.1 * way.sin(), p.0 * way.sin() + p.1 * way.cos());
    let full = arc >= TAU - 1e-9;
    let mut shapes: Vec<Mark> = match kind {
        // The quarter, the half or the whole circle it waters, and the way it faces.
        "spray" if full => vec![Mark::Line(ring(r)), Mark::Dot { centre: P2(0.0, 0.0), radius: r * 0.2 }],
        "spray" => {
            let mut pie = vec![P2(0.0, 0.0)];
            pie.extend((0..=16).map(|k| polar(r, arc * (f64::from(k) / 16.0 - 0.5))));
            vec![Mark::Line(closed(pie)), Mark::Dot { centre: P2(0.0, 0.0), radius: r * 0.2 }]
        }
        // A circle with a solid arrowhead turning in it.
        "rotor" => {
            let tip = [0.0, 2.4, -2.4].map(|a: f64| polar(r * 0.95, a)).to_vec();
            vec![Mark::Line(ring(r)), filled(tip)]
        }
        // A circle crossed.
        "impact" => {
            let q = [TAU / 8.0, TAU * 3.0 / 8.0];
            let mut out = vec![Mark::Line(ring(r))];
            out.extend(q.map(|a| Mark::Line(vec![polar(r, a), polar(-r, a)])));
            out
        }
        // A small square with a dot.
        "bubbler" => {
            let h = r * 0.7;
            vec![Mark::Line(closed(vec![P2(-h, -h), P2(h, -h), P2(h, h), P2(-h, h)])), Mark::Dot { centre: P2(0.0, 0.0), radius: h * 0.35 }]
        }
        "drip_emitter" => vec![Mark::Dot { centre: P2(0.0, 0.0), radius: r * 0.4 }],
        // A valve's bow tie in a circle; a master's in a square, one half of it solid.
        "zone_valve" => vec![Mark::Line(ring(r)), Mark::Line(bow_tie(r * 0.75))],
        "master_valve" => vec![
            Mark::Line(closed(vec![P2(-r, -r), P2(r, -r), P2(r, r), P2(-r, r)])),
            Mark::Line(bow_tie(r * 0.8)),
            filled(vec![P2(0.0, 0.0), P2(r * 0.8, -r * 0.48), P2(r * 0.8, r * 0.48)]),
        ],
        // A box with its lid's two diagonals.
        "valve_box" => {
            let h = r * 0.7;
            vec![
                Mark::Line(closed(vec![P2(-r, -h), P2(r, -h), P2(r, h), P2(-r, h)])),
                Mark::Line(vec![P2(-r, -h), P2(r, h)]),
                Mark::Line(vec![P2(-r, h), P2(r, -h)]),
            ]
        }
        // A triangle standing on its pipe.
        "quick_coupler" => vec![Mark::Line(closed([TAU / 4.0, TAU * 7.0 / 12.0, TAU * 11.0 / 12.0].map(|a| polar(r, a)).to_vec()))],
        // A long box with an arrow the way the water goes.
        "backflow" => {
            let h = r * 0.5;
            vec![
                Mark::Line(closed(vec![P2(-r, -h), P2(r, -h), P2(r, h), P2(-r, h)])),
                Mark::Line(vec![P2(-r * 0.6, 0.0), P2(r * 0.6, 0.0)]),
                filled(vec![P2(r * 0.6, 0.0), P2(r * 0.1, h * 0.6), P2(r * 0.1, -h * 0.6)]),
            ]
        }
        _ => Vec::new(),
    };
    if THROUGH.contains(&kind) {
        shapes.extend(stubs(r));
    }
    shapes.iter().map(|m| m.map(turn)).collect()
}

/// Whether a plan at 1 : `n` draws box `frame`'s slots, each large enough to read.
fn slots_show(frame: &Frame, sizes: &SymbolSizes, n: f64) -> bool {
    frame.slots > 0 && frame.pitch() >= sizes.valve_mm * n * SLOT - 1e-6
}

/// A valve box with valves in its slots, at its own size where it stands: its sides, the stub of its inlet and the manifold down
/// its middle.
fn box_marks(b: &Frame) -> Vec<Mark> {
    let P2(l, w) = b.half;
    let end = b.slot(b.slots);
    vec![Mark::Line(closed(vec![P2(-l, -w), P2(l, -w), P2(l, w), P2(-l, w)])), Mark::Line(vec![P2(-l - w * BOX_STUB, 0.0), P2(end, 0.0)])]
}

/// The valve in slot `number` of box `b`: its number, its bow tie up from the manifold, and its outlet's stub out of the box.
fn slot_marks(b: &Frame, number: usize, at: P2) -> Vec<Mark> {
    let (x, w, pitch) = (b.slot(number), b.half.1, b.pitch());
    let r = (pitch * 0.38).min(w * 0.3);
    let y = b.local(at).1.clamp(r, (w - r).max(r));
    let wide = r * 0.6;
    let tie = closed(vec![P2(x - wide, y - r), P2(x + wide, y + r), P2(x - wide, y + r), P2(x + wide, y - r)]);
    let tip = P2(x, w * (1.0 + BOX_STUB));
    let long = w * BOX_STUB * 0.6;
    vec![
        Mark::Line(vec![P2(x, 0.0), P2(x, y - r)]),
        Mark::Line(tie),
        Mark::Line(vec![P2(x, y + r), P2(x, tip.1 - long)]),
        arrow(tip, P2(0.0, 1.0), long, (pitch * 0.2).min(long * 0.6)),
        Mark::Label { at: P2(x, -w * 0.5), height: (pitch * 0.55).min(w * 0.6), text: number.to_string(), align: Align::Center },
    ]
}

/// What a plan at 1 : `n` draws of component `c` (its symbol, and a head's throw and coverage, each in its subcategory); none
/// where these symbols don't draw it, nothing for one lying on its side.
pub fn of_component(m: &Model, c: &Component, n: f64) -> Option<Vec<Tagged>> {
    let f = m.families.get(&c.family).filter(|f| draws(f))?;
    let placed = m.component_placement(c);
    if !placed.upright {
        return Some(Vec::new());
    }
    let sizes = m.rules::<SymbolSizes>();
    let kind = f.kind.as_deref().unwrap_or_default();
    let mut out: Vec<Tagged> = Vec::new();
    let of = |b: &Frame, marks: Vec<Mark>| Some(marks.into_iter().map(|k| (k.map(|p| b.model(p)), None, None)).collect());
    // In its slot of a box; where a slot is too small to read, the box alone is drawn, for all of them.
    if let Some((seat, b)) = boxes::seated(m, c) {
        return if slots_show(&b, &sizes, n) { of(&b, slot_marks(&b, seat.number, c.at)) } else { Some(Vec::new()) };
    }
    if let Some(b) = Frame::of(m, c).filter(|b| slots_show(b, &sizes, n) && occupied(m, b)) {
        return of(&b, box_marks(&b));
    }
    let sector = Sector::of(m, c);
    let at = P2(placed.insertion[0], placed.insertion[1]);
    let (size, way, arc) = match (&sector, f.category) {
        (Some(s), _) => (sizes.head_mm * n, s.middle(), s.arc),
        (None, Category::IrrigationSprinkler) => (sizes.head_mm * n, c.angle.to_radians(), TAU),
        _ => (sizes.valve_mm * n, c.angle.to_radians(), TAU),
    };
    if let Some(s) = sector.map(|s| Sector { at, ..s }) {
        out.extend(s.hatch(sizes.hatch_mm * n, MAX_HATCH).into_iter().map(|l| (Mark::Line(l.to_vec()), Some(COVERAGE), None)));
        out.push((Mark::Line(s.outline()), Some(THROW), None));
    }
    out.extend(marks(kind, size, way, arc).into_iter().map(|k| (k.map(|p| p + at), None, None)));
    Some(out)
}

/// Whether a valve stands in a slot of box `b`.
fn occupied(m: &Model, b: &Frame) -> bool {
    boxes::boxes(m).iter().filter(|(_, f)| f == b).any(|(id, _)| boxes::valves_in(m, *id).iter().any(|v| boxes::seat(m, *v).is_some()))
}

/// A connector found under a point of a plan by the symbol drawn there.
#[derive(Clone, Debug, PartialEq)]
pub struct Under {
    pub id: Id,
    /// Which of its component's connectors it is.
    pub index: usize,
    pub name: String,
    pub at: P3,
}

/// The connector a point `q` of plan `view`, at 1 : `n`, is on by the symbols of the irrigation heads and valves `shown` there: a
/// valve's on the side of it `q` is on, its stub and all; a slot's outlet and a box's inlet; a head's one, anywhere on it. At a
/// scale a plan is printed at, a valve's symbol is many times the valve, whose own connectors are a point or two apart.
pub fn connector_under(m: &Model, view: impl Key, n: f64, q: P2, shown: &dyn Fn(Id) -> bool) -> Option<Under> {
    let level = m.guid(m.plan_level(view)?);
    let sizes = m.rules::<SymbolSizes>();
    let lookup = m.lookup();
    let is = |name: &str| m.families.get(name).is_some_and(draws);
    let mut best: Option<(bool, f64, Under)> = None;
    for (g, _) in lookup.groups().filter(|(g, _)| matches!(g, Group::Component { family, .. } if is(family))) {
        for id in lookup.group_between(g, f64::NAN, f64::NAN) {
            let Some(Element::Component(c)) = m.elements.get(id) else { continue };
            if c.level != level || !shown(id) || !m.component_placement(c).upright {
                continue;
            }
            let Some((seat, far, way)) = hit(m, c, &sizes, n, q) else { continue };
            // The one on the side `q` is on: whose way out is most `q`'s from the middle.
            let made = m.component_connectors(c).into_iter().enumerate();
            let facing = |dir: Option<P3>| dir.map_or(0.0, |d| P2(d[0], d[1]).dot(way));
            let side = made.filter_map(|(i, (k, at, dir))| Some((facing(dir), i, k.name, at?)));
            let Some((_, index, name, at)) = side.max_by(|a, b| a.0.total_cmp(&b.0).then(b.1.cmp(&a.1))) else { continue };
            // A valve in its slot before the box round it, then the nearest.
            if best.as_ref().is_none_or(|(s, f, _)| (seat, -far) > (*s, -*f)) {
                best = Some((seat, far, Under { id, index, name, at }));
            }
        }
    }
    best.map(|(.., u)| u)
}

/// Whether `q` is on the symbol of component `c` in a plan at 1 : `n`: whether that is a slot of a box, how far `q` is from its
/// middle, and the way from there to `q`.
fn hit(m: &Model, c: &Component, sizes: &SymbolSizes, n: f64, q: P2) -> Option<(bool, f64, P2)> {
    let f = m.families.get(&c.family)?;
    let d = q - c.at;
    if f.category == Category::IrrigationSprinkler {
        return (d.length() <= sizes.head_mm * n / 2.0).then_some((false, d.length(), d));
    }
    if let Some((seat, b)) = boxes::seated(m, c) {
        let p = b.local(q);
        let on = slots_show(&b, sizes, n)
            && (p.0 - b.slot(seat.number)).abs() <= b.pitch() / 2.0
            && (0.0..=b.half.1 * (1.0 + BOX_STUB * 1.2)).contains(&p.1);
        // Its inlet is the manifold's: a pipe goes on its outlet.
        return on.then_some((true, d.length(), b.across));
    }
    let r = sizes.valve_mm * n / 2.0;
    let turned = c.angle.to_radians();
    let u = P2(turned.cos(), turned.sin());
    let p = P2(d.dot(u), d.dot(P2(-u.1, u.0)));
    let (long, wide) = match Frame::of(m, c) {
        Some(b) => (b.half.0.max(r) + b.half.1 * BOX_STUB * 1.2, b.half.1.max(r * 0.7)),
        None if f.kind.as_deref().is_some_and(|k| THROUGH.contains(&k)) => (r * STUB, r),
        None => (r, r),
    };
    (p.0.abs() <= long && p.1.abs() <= wide).then_some((false, d.length(), d))
}
