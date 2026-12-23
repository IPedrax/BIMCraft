//! The plan symbols of irrigation heads and valves, drawn in code at a size on paper, so they read at any scale. A family of the
//! two categories with symbols of its own draws those instead. The shapes are BIMCraft's own drawings; what each means and
//! where the conventions come from is in [the area's notes](../../../../docs/areas/irrigation.md#symbols).

use std::f64::consts::TAU;

use serde::{Deserialize, Serialize};

use super::head::Sector;
use crate::family::{Category, Family, Mark, Tagged};
use crate::geom::P2;
use crate::model::{Component, Model};

/// The subcategories of Irrigation Sprinklers: the edge of what a head wets, and the hatch over it.
pub const THROW: &str = "irrigationthrow";
pub const COVERAGE: &str = "irrigationcoverage";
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

/// The symbol of `kind`, `size` across, about the origin, facing heading `way` (the middle of a head's arc; a valve's x), a
/// head's of `arc` radians.
pub fn marks(kind: &str, size: f64, way: f64, arc: f64) -> Vec<Mark> {
    let r = size / 2.0;
    let turn = |p: P2| P2(p.0 * way.cos() - p.1 * way.sin(), p.0 * way.sin() + p.1 * way.cos());
    let full = arc >= TAU - 1e-9;
    let shapes: Vec<Mark> = match kind {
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
    shapes.iter().map(|m| m.map(turn)).collect()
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
