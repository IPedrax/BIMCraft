//! Cut and Fill between a proposed ground and the existing one it was graded from, exactly: surface against surface
//! ([the site](../../../../docs/areas/site.md#cut-and-fill)).
//!
//! Both tops are flat pieces, a convex ring in plan under a plane. Where a piece of the one lies over a piece of the
//! other, the difference of their heights is a plane too; cut along the line where it is nought, each part's volume is
//! its area times the difference at its middle. So the figures are exact for what the two tops are, and move only when a
//! top does: never with a type's thickness, and with a boundary only by what that edit covers or uncovers.

use std::collections::BTreeMap;

use serde_json::{Value, json};

use crate::commands::{bad, element_id, only};
use crate::engine::Session;
use crate::geom::{self, P2};
use crate::model::{Element, Model, Toposolid};
use crate::site::topo::{self, Piece};

/// What grading takes away and brings, mm³, and where: the area in plan both grounds cover, and what of the proposed one
/// lies past the existing, mm².
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CutFill {
    pub cut: f64,
    pub fill: f64,
    pub area: f64,
    pub outside: f64,
}

/// A ground's top as it is built: toposolid `t`'s own pieces and its sub-divisions'.
pub fn ground(m: &Model, t: &Toposolid) -> Vec<Piece> {
    let mut out = topo::top(m, t).to_vec();
    for sub in topo::subdivisions_of(m, t) {
        out.extend(topo::top(m, sub).iter().cloned());
    }
    out
}

/// The box of a ring in plan.
fn extent(ring: &[P2]) -> [f64; 4] {
    ring.iter().fold([f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY], |b, q| {
        [b[0].min(q.0), b[1].min(q.1), b[2].max(q.0), b[3].max(q.1)]
    })
}

/// Cut and fill of `proposed` against `existing`, both tops in pieces.
pub fn between(existing: &[Piece], proposed: &[Piece]) -> CutFill {
    let mut out = CutFill::default();
    if existing.is_empty() || proposed.is_empty() {
        out.outside = proposed.iter().map(|(r, _)| geom::area(r).abs()).sum();
        return out;
    }
    // The existing pieces by the cells of a grid their boxes touch, so each proposed piece meets only those near it.
    let boxes: Vec<[f64; 4]> = existing.iter().map(|(r, _)| extent(r)).collect();
    let all = boxes.iter().fold([f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY], |a, b| {
        [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])]
    });
    let side = (((all[2] - all[0]) * (all[3] - all[1])).max(1.0) / existing.len() as f64).sqrt().max(1.0) * 2.0;
    let cell = |x: f64, y: f64| (((x - all[0]) / side).floor() as i64, ((y - all[1]) / side).floor() as i64);
    let mut grid: BTreeMap<(i64, i64), Vec<usize>> = BTreeMap::new();
    for (i, b) in boxes.iter().enumerate() {
        let ((x0, y0), (x1, y1)) = (cell(b[0], b[1]), cell(b[2], b[3]));
        for x in x0..=x1 {
            for y in y0..=y1 {
                grid.entry((x, y)).or_default().push(i);
            }
        }
    }
    for (ring, plane) in proposed {
        let b = extent(ring);
        let ((x0, y0), (x1, y1)) = (cell(b[0], b[1]), cell(b[2], b[3]));
        let mut near: Vec<usize> =
            (x0..=x1).flat_map(|x| (y0..=y1).map(move |y| (x, y))).filter_map(|k| grid.get(&k)).flatten().copied().collect();
        near.sort_unstable();
        near.dedup();
        let mut covered = 0.0;
        for i in near {
            let (Some((under, was)), Some(e)) = (existing.get(i), boxes.get(i)) else { continue };
            if e[2] < b[0] || e[0] > b[2] || e[3] < b[1] || e[1] > b[3] {
                continue;
            }
            for both in topo::inside(ring, under) {
                let area = geom::area(&both).abs();
                if area <= 0.0 {
                    continue;
                }
                covered += area;
                // The existing over the proposed is cut; under it, fill. Each side of the line where they meet on its own.
                let down = |q: P2| was.at(q) - plane.at(q);
                for (part, cutting) in [(geom::clip(&both, down), true), (geom::clip(&both, |q| -down(q)), false)] {
                    let a = geom::area(&part).abs();
                    if part.len() < 3 || a <= 0.0 {
                        continue;
                    }
                    let depth = down(geom::centroid(&part)).abs() * a;
                    if cutting { out.cut += depth } else { out.fill += depth }
                }
            }
        }
        out.area += covered;
        out.outside += (geom::area(ring).abs() - covered).max(0.0);
    }
    out
}

/// Cut and fill of toposolid `t`, a graded region, against the ground it was graded from. None for one that is not graded.
pub fn of(m: &Model, t: &Toposolid) -> Option<CutFill> {
    let Some(Element::Toposolid(existing)) = m.elements.get(t.graded_from?) else { return None };
    Some(between(&ground(m, existing), &ground(m, t)))
}

/// The `cut_fill` command.
pub fn cut_fill(s: &mut Session, p: &Value) -> Result<Value, String> {
    let c = "cut_fill";
    only(c, p, &["id"])?;
    let m = &s.model;
    let id = element_id(c, m, p.get("id").ok_or_else(|| bad(c, "`id`, the proposed toposolid, is required"))?)?;
    let Some(Element::Toposolid(t)) = m.elements.get(id) else {
        return Err(bad(c, format!("{id} is not a toposolid")));
    };
    let Some(r) = of(m, t) else {
        return Err(bad(c, format!("{id} was graded from nothing: make it a graded region of the existing ground with `graded_region`")));
    };
    let m3 = |mm3: f64| (mm3 / 1e6).round() / 1e3;
    let m2 = |mm2: f64| (mm2 / 1e4).round() / 1e2;
    let existing = t.graded_from.and_then(|g| m.elements.id(g));
    Ok(json!({
        "id": id,
        "existing": existing,
        "cut_m3": m3(r.cut),
        "fill_m3": m3(r.fill),
        "net_m3": m3(r.fill - r.cut),
        "area_m2": m2(r.area),
        "outside_m2": m2(r.outside),
    }))
}
