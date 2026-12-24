//! The plan symbols of irrigation heads and valves, drawn in code at a size on paper, so they read at any scale. A family of the
//! two categories with symbols of its own draws those instead. The shapes are BIMCraft's own drawings; what each means and
//! where the conventions come from is in [the area's notes](../../../../docs/areas/irrigation.md#symbols).

use std::f64::consts::TAU;

use serde::{Deserialize, Serialize};

use super::boxes::{self, Frame};
use super::head::Sector;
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
/// What a plan letters by a valve box's symbol that is larger than the box.
pub const NOT_TO_SCALE: &str = bimcraft_i18n::msg!("Not to scale");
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
    // Solid, with no outline of its own, as a family's fill with no type, pattern or line style is.
    let shape = crate::family::FillShape { lines: Vec::new(), regions: vec![crate::geom::Region { outer: pts, holes: Vec::new() }] };
    Mark::Fill { shape, type_name: None, pattern: None, style: None, origin: P2(0.0, 0.0), x: P2(1.0, 0.0) }
}

/// Two triangles point to point along x, `r` from the middle to each end: a valve.
fn bow_tie(r: f64) -> Vec<P2> {
    let h = r * 0.6;
    closed(vec![P2(-r, -h), P2(r, h), P2(r, -h), P2(-r, h)])
}

/// An arrowhead `long` long and `wide` each side of its middle, its tip at `tip`, pointing `way` (a unit).
fn arrow(tip: P2, way: P2, long: f64, wide: f64) -> Mark {
    let (back, side) = (tip - way * long, P2(-way.1, way.0) * wide);
    Mark::Line { pts: closed(vec![tip, back + side, back - side]), style: None }
}

/// The stub each side of a valve `r` from its middle to its edge, an arrowhead on its outlet's.
fn stubs(r: f64) -> [Mark; 3] {
    [
        Mark::Line { pts: vec![P2(-r * STUB, 0.0), P2(-r, 0.0)], style: None },
        Mark::Line { pts: vec![P2(r, 0.0), P2(r * (STUB - 0.4), 0.0)], style: None },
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
        "spray" if full => vec![Mark::Line { pts: ring(r), style: None }, Mark::Dot { centre: P2(0.0, 0.0), radius: r * 0.2 }],
        "spray" => {
            let mut pie = vec![P2(0.0, 0.0)];
            pie.extend((0..=16).map(|k| polar(r, arc * (f64::from(k) / 16.0 - 0.5))));
            vec![Mark::Line { pts: closed(pie), style: None }, Mark::Dot { centre: P2(0.0, 0.0), radius: r * 0.2 }]
        }
        // A circle with a solid arrowhead turning in it.
        "rotor" => {
            let tip = [0.0, 2.4, -2.4].map(|a: f64| polar(r * 0.95, a)).to_vec();
            vec![Mark::Line { pts: ring(r), style: None }, filled(tip)]
        }
        // A circle crossed.
        "impact" => {
            let q = [TAU / 8.0, TAU * 3.0 / 8.0];
            let mut out = vec![Mark::Line { pts: ring(r), style: None }];
            out.extend(q.map(|a| Mark::Line { pts: vec![polar(r, a), polar(-r, a)], style: None }));
            out
        }
        // A small square with a dot.
        "bubbler" => {
            let h = r * 0.7;
            vec![
                Mark::Line { pts: closed(vec![P2(-h, -h), P2(h, -h), P2(h, h), P2(-h, h)]), style: None },
                Mark::Dot { centre: P2(0.0, 0.0), radius: h * 0.35 },
            ]
        }
        "drip_emitter" => vec![Mark::Dot { centre: P2(0.0, 0.0), radius: r * 0.4 }],
        // A valve's bow tie in a circle; a master's in a square, one half of it solid.
        "zone_valve" => vec![Mark::Line { pts: ring(r), style: None }, Mark::Line { pts: bow_tie(r * 0.75), style: None }],
        "master_valve" => vec![
            Mark::Line { pts: closed(vec![P2(-r, -r), P2(r, -r), P2(r, r), P2(-r, r)]), style: None },
            Mark::Line { pts: bow_tie(r * 0.8), style: None },
            filled(vec![P2(0.0, 0.0), P2(r * 0.8, -r * 0.48), P2(r * 0.8, r * 0.48)]),
        ],
        // A box with its lid's two diagonals.
        "valve_box" => {
            let h = r * 0.7;
            vec![
                Mark::Line { pts: closed(vec![P2(-r, -h), P2(r, -h), P2(r, h), P2(-r, h)]), style: None },
                Mark::Line { pts: vec![P2(-r, -h), P2(r, h)], style: None },
                Mark::Line { pts: vec![P2(-r, h), P2(r, -h)], style: None },
            ]
        }
        // A triangle standing on its pipe.
        "quick_coupler" => {
            vec![Mark::Line { pts: closed([TAU / 4.0, TAU * 7.0 / 12.0, TAU * 11.0 / 12.0].map(|a| polar(r, a)).to_vec()), style: None }]
        }
        // A long box with an arrow the way the water goes.
        "backflow" => {
            let h = r * 0.5;
            vec![
                Mark::Line { pts: closed(vec![P2(-r, -h), P2(r, -h), P2(r, h), P2(-r, h)]), style: None },
                Mark::Line { pts: vec![P2(-r * 0.6, 0.0), P2(r * 0.6, 0.0)], style: None },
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

/// A valve box's symbol in a plan at 1 : `n`: its box `b` with a column for each valve, or pair back to back, no narrower than
/// [`COLUMN`] and no smaller than the box is, so every valve reads whatever the box's own size. In the box's axes, mm of the model.
struct Sign {
    b: Frame,
    /// A valve's symbol, mm.
    v: f64,
    pitch: f64,
    /// Half its length; how far it reaches to the first outlets' side and to the other.
    half: f64,
    up: f64,
    down: f64,
}

impl Sign {
    fn of(b: Frame, sizes: &SymbolSizes, n: f64) -> Sign {
        let v = sizes.valve_mm * n;
        let pitch = b.pitch().max(v * COLUMN);
        let half = b.half.0.max(pitch * b.columns() as f64 / 2.0);
        let up = b.half.1.max(v * DEEP);
        Sign { b, v, pitch, half, up, down: if b.branching { up } else { b.half.1.max(v * BACK) } }
    }

    /// Where valve `number`'s column is along the symbol.
    fn x(&self, number: usize) -> f64 {
        (self.b.place(number).0 as f64 + 0.5 - self.b.columns() as f64 / 2.0) * self.pitch
    }

    /// Whether it is drawn larger than the box is.
    fn larger(&self) -> bool {
        self.half > self.b.half.0 + 1e-6 || self.up > self.b.half.1 + 1e-6 || self.down > self.b.half.1 + 1e-6
    }

    /// Where the pipe of valve `number` leaves it: over the outlet as the box is built.
    fn outlet(&self, number: usize) -> P2 {
        P2(self.b.along_at(number), if self.b.place(number).1 { self.up } else { -self.up })
    }

    /// Where the line of valve `number` is along the symbol, `off` from the manifold, and how far the next one's is from it there:
    /// its column's, then nearer and nearer its outlet's.
    fn line(&self, number: usize, off: f64) -> (f64, f64) {
        let from = self.v * TOP;
        let t = if self.up > from { ((off - from) / (self.up - from)).clamp(0.0, 1.0) } else { 0.0 };
        let (x, out) = (self.x(number), self.outlet(number).0);
        (x + (out - x) * t, self.pitch + (self.b.pitch() - self.pitch) * t)
    }

    /// The box, opaque over the pipes in it: its sides, its inlet's stub and the manifold to its last valve, and, drawn larger than
    /// it is, that it is not to scale.
    fn body(&self, m: &Model) -> Vec<Tagged> {
        let (l, v) = (self.half, self.v);
        let ring = vec![P2(-l, -self.down), P2(l, -self.down), P2(l, self.up), P2(-l, self.up)];
        let crate::render::Rgb(r, g, b) = crate::render::PAPER;
        let mut out = vec![(filled(ring.clone()), None, Some([r, g, b])), (Mark::Line { pts: closed(ring), style: None }, None, None)];
        out.push((Mark::Line { pts: vec![P2(-l - v * 0.35, 0.0), P2(self.x(self.b.count), 0.0)], style: None }, None, None));
        if self.larger() {
            // Past the end across from the inlet, clear of the outlets; the lettering itself stays level.
            let w = self.b.along;
            let (align, off) = match w.0 {
                x if x > 0.5 => (Align::Left, 0.3),
                x if x < -0.5 => (Align::Right, 0.3),
                _ => (Align::Center, 0.5),
            };
            let text = m.language.word(NOT_TO_SCALE).to_string();
            out.push((Mark::Label { at: P2(l + v * off, 0.0), height: v * 0.32, text, align }, None, None));
        }
        out
    }

    /// Valve `number`: up from the manifold, its number, its bow tie and an arrowhead, then to where its pipe leaves the box.
    fn valve(&self, number: usize) -> Vec<Mark> {
        let (x, v) = (self.x(number), self.v);
        let side = if self.b.place(number).1 { 1.0 } else { -1.0 };
        let at = |dx: f64, y: f64| P2(x + dx * v, side * y * v);
        let (low, high, wide) = (0.5, 1.0, 0.15);
        vec![
            Mark::Line { pts: vec![at(0.0, 0.0), at(0.0, low)], style: None },
            Mark::Label { at: at(0.26, 0.26), height: v * 0.3, text: number.to_string(), align: Align::Center },
            Mark::Line { pts: closed(vec![at(-wide, low), at(wide, high), at(-wide, high), at(wide, low)]), style: None },
            arrow(at(0.0, TOP), P2(0.0, side), v * 0.22, v * 0.11),
            Mark::Line { pts: vec![at(0.0, TOP), self.outlet(number)], style: None },
        ]
    }
}

/// The least width of a column of a valve box's symbol, how deep it is from its manifold to its outlets' side, and to a side
/// without any, in sizes of a valve's symbol.
const COLUMN: f64 = 0.95;
const DEEP: f64 = 1.6;
/// How far a valve's arrowhead reaches from the manifold, in sizes of its symbol.
const TOP: f64 = 1.22;
const BACK: f64 = 0.3;

/// Whether component `c` is drawn as part of a valve box's symbol, over the pipes: a box with valves (`Some(false)`), or a valve
/// in one (`Some(true)`).
pub(crate) fn in_a_box(m: &Model, c: &Component) -> Option<bool> {
    if c.in_box.is_some() {
        return Some(true);
    }
    let f = m.families.get(&c.family).filter(|f| draws(f) && f.kind.as_deref() == Some("valve_box"))?;
    (f.symbols.is_empty() && Frame::of(m, c)?.count > 0).then_some(false)
}

/// The valve box whose symbol in plan `view`, at 1 : `n`, is under `q`, the first by id: a symbol may be larger than its box.
pub fn box_under(m: &Model, view: impl Key, n: f64, q: P2) -> Option<Id> {
    let level = m.guid(m.plan_level(view)?);
    let sizes = m.rules::<SymbolSizes>();
    let on = |(id, b): (Id, Frame)| {
        let Some(Element::Component(c)) = m.elements.get(id) else { return None };
        let (p, sign) = (b.local(q), Sign::of(b, &sizes, n));
        let on = p.0.abs() <= sign.half && (-sign.down..=sign.up).contains(&p.1);
        (c.level == level && on).then_some(id)
    };
    boxes::boxes(m).into_iter().find_map(on)
}

/// Where a plan at 1 : `n` shows connector `index` of component `id`, where that isn't where it is: a valve box's inlet and its
/// valves' outlets, at the edge of its symbol.
pub fn shown_at(m: &Model, id: Id, index: usize, n: f64) -> Option<P2> {
    let Some(Element::Component(c)) = m.elements.get(id) else { return None };
    let flow = m.component_connectors(c).get(index).map(|(k, ..)| k.flow)?;
    let sizes = m.rules::<SymbolSizes>();
    if let Some((seat, b)) = boxes::seated(m, c) {
        let sign = Sign::of(b, &sizes, n);
        return (flow == crate::family::Flow::Out).then(|| b.model(sign.outlet(seat.number)));
    }
    let b = Frame::of(m, c).filter(|b| b.count > 0)?;
    Some(b.model(P2(-Sign::of(b, &sizes, n).half, 0.0)))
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
    // In a box, its column of the box's symbol.
    if let Some((seat, b)) = boxes::seated(m, c) {
        let marks = Sign::of(b, &sizes, n).valve(seat.number);
        return Some(marks.into_iter().map(|k| (k.map(|p| b.model(p)), None, None)).collect());
    }
    if let Some(b) = Frame::of(m, c).filter(|b| b.count > 0) {
        let sign = Sign::of(b, &sizes, n);
        let mut marks = sign.body(m);
        // Its valves draw themselves; of a box being placed, which has none yet, it draws those it will have.
        if boxes::empty(m, c) {
            marks.extend((1..=b.count).flat_map(|k| sign.valve(k)).map(|k| (k, None, None)));
        }
        return Some(marks.into_iter().map(|(k, sub, ink)| (k.map(|p| b.model(p)), sub, ink)).collect());
    }
    let sector = Sector::of(m, c);
    let at = P2(placed.insertion[0], placed.insertion[1]);
    let (size, way, arc) = match (&sector, f.category) {
        (Some(s), _) => (sizes.head_mm * n, s.middle(), s.arc),
        (None, Category::IrrigationSprinkler) => (sizes.head_mm * n, c.angle.to_radians(), TAU),
        _ => (sizes.valve_mm * n, c.angle.to_radians(), TAU),
    };
    if let Some(s) = sector.map(|s| Sector { at, ..s }) {
        out.extend(
            s.hatch(sizes.hatch_mm * n, MAX_HATCH).into_iter().map(|l| (Mark::Line { pts: l.to_vec(), style: None }, Some(COVERAGE), None)),
        );
        out.push((Mark::Line { pts: s.outline(), style: None }, Some(THROW), None));
    }
    out.extend(marks(kind, size, way, arc).into_iter().map(|k| (k.map(|p| p + at), None, None)));
    Some(out)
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
    let mut best: Option<(bool, f64, Under)> = None;
    for id in boxes::components(m, draws) {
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
        let (p, sign, (_, first)) = (b.local(q), Sign::of(b, sizes, n), b.place(seat.number));
        let off = if first { p.1 } else { -p.1 };
        let (x, gap) = sign.line(seat.number, off);
        let on = (p.0 - x).abs() <= gap / 2.0 && (0.0..=sign.up * 1.1).contains(&off);
        // Its inlet is the manifold's: a pipe goes on its outlet.
        return on.then_some((true, d.length(), if first { b.across } else { b.across * -1.0 }));
    }
    if let Some(b) = Frame::of(m, c).filter(|b| b.count > 0) {
        let (p, sign) = (b.local(q), Sign::of(b, sizes, n));
        let on = p.0.abs() <= sign.half + sign.v * 0.4 && (-sign.down..=sign.up).contains(&p.1);
        return on.then_some((false, d.length(), d));
    }
    let r = sizes.valve_mm * n / 2.0;
    let turned = c.angle.to_radians();
    let u = P2(turned.cos(), turned.sin());
    let p = P2(d.dot(u), d.dot(P2(-u.1, u.0)));
    let (long, wide) = match Frame::of(m, c) {
        Some(b) => (b.half.0.max(r), b.half.1.max(r * 0.7)),
        None if f.kind.as_deref().is_some_and(|k| THROUGH.contains(&k)) => (r * STUB, r),
        None => (r, r),
    };
    (p.0.abs() <= long && p.1.abs() <= wide).then_some((false, d.length(), d))
}
