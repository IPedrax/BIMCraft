//! How well heads water a piece of ground: `coverage`, read on a grid of points over it.

use serde_json::{Value, json};

use super::head::{Head, Sector};
use crate::geom::{self, P2};
use crate::model::Id;

/// The most points a piece of ground is read at, and the finest they are set, mm.
const POINTS: f64 = 40_000.0;
const FINEST: f64 = 50.0;
/// The most dry patches the reply lists.
const LISTED: usize = 50;

/// What `coverage` finds of a piece of ground.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Coverage {
    pub area_m2: f64,
    pub covered_m2: f64,
    /// Whether each head's throw reaches another head (or none is within twice its throw): head to head.
    pub head_to_head: bool,
    /// The heads whose throw reaches no other.
    pub short: Vec<Id>,
    /// The dry patches, the largest first: a point in each and its area, m².
    pub gaps: Vec<(P2, f64)>,
    pub flow_l_min: f64,
    /// All the heads' water over all the ground, mm an hour.
    pub precip_mm_h: f64,
    /// How far apart the points it was read at are, mm.
    pub step: f64,
}

/// The ground inside `ring` (less `holes`) as `heads` water it.
pub fn of(ring: &[P2], holes: &[Vec<P2>], heads: &[(Id, Head, Sector)]) -> Option<Coverage> {
    let area = geom::area(ring).abs() - holes.iter().map(|h| geom::area(h).abs()).sum::<f64>();
    if ring.len() < 3 || !area.is_finite() || area <= 0.0 {
        return None;
    }
    let (lo, hi) = ring.iter().fold((P2(f64::INFINITY, f64::INFINITY), P2(f64::NEG_INFINITY, f64::NEG_INFINITY)), |(a, b), p| {
        (P2(a.0.min(p.0), a.1.min(p.1)), P2(b.0.max(p.0), b.1.max(p.1)))
    });
    let (w, h) = (hi.0 - lo.0, hi.1 - lo.1);
    let step = (w * h / POINTS).sqrt().max(FINEST).max(w.max(h) / POINTS);
    let (nx, ny) = ((w / step).ceil().max(1.0) as usize, (h / step).ceil().max(1.0) as usize);
    // 0 outside, 1 dry, 2 wet; each cell read at its middle.
    let mut cells = vec![0u8; nx.checked_mul(ny)?];
    let at = |i: usize| P2(lo.0 + ((i % nx) as f64 + 0.5) * step, lo.1 + ((i / nx) as f64 + 0.5) * step);
    let (mut inside, mut wet) = (0usize, 0usize);
    for (i, cell) in cells.iter_mut().enumerate() {
        let p = at(i);
        if !geom::contains(ring, p) || holes.iter().any(|h| geom::contains(h, p)) {
            continue;
        }
        inside += 1;
        *cell = if heads.iter().any(|(_, _, s)| s.covers(p)) { 2 } else { 1 };
        wet += usize::from(*cell == 2);
    }
    // The dry cells that touch, as patches; a patch thinner than the grid can tell is left out.
    let share = area / 1e6 / inside.max(1) as f64;
    let mut gaps: Vec<(P2, f64)> = Vec::new();
    for i in 0..cells.len() {
        if cells.get(i) != Some(&1) {
            continue;
        }
        let (mut stack, mut patch) = (vec![i], Vec::new());
        if let Some(c) = cells.get_mut(i) {
            *c = 3;
        }
        while let Some(j) = stack.pop() {
            patch.push(j);
            let (x, y) = (j % nx, j / nx);
            let near = [(x > 0).then(|| j - 1), (x + 1 < nx).then_some(j + 1), (y > 0).then(|| j - nx), (y + 1 < ny).then_some(j + nx)];
            for k in near.into_iter().flatten() {
                if let Some(c) = cells.get_mut(k).filter(|c| **c == 1) {
                    *c = 3;
                    stack.push(k);
                }
            }
        }
        if patch.len() < 4 {
            continue;
        }
        // The cell of the patch nearest its middle: a point that is in it, whatever its shape.
        let n = patch.len() as f64;
        let mid = patch.iter().fold(P2(0.0, 0.0), |s, j| s + at(*j) * (1.0 / n));
        let Some(p) = patch.iter().map(|j| at(*j)).min_by(|a, b| a.dist(mid).total_cmp(&b.dist(mid))) else { continue };
        gaps.push((p, n * share));
    }
    gaps.sort_by(|a, b| b.1.total_cmp(&a.1));
    let short: Vec<Id> = heads
        .iter()
        .filter(|(id, _, s)| {
            let others = || heads.iter().filter(|(o, ..)| o != id);
            others().next().is_some() && !others().any(|(_, _, o)| s.covers(o.at))
        })
        .map(|(id, ..)| *id)
        .collect();
    let flow: f64 = heads.iter().filter_map(|(_, h, _)| h.flow_l_min()).sum();
    Some(Coverage {
        area_m2: area / 1e6,
        covered_m2: wet as f64 * share,
        head_to_head: heads.len() > 1 && short.is_empty(),
        short,
        gaps,
        flow_l_min: flow,
        precip_mm_h: flow * 60.0 / (area / 1e6),
        step,
    })
}

impl Coverage {
    pub fn json(&self) -> Value {
        let r = |x: f64| (x * 100.0).round() / 100.0;
        json!({
            "area_m2": r(self.area_m2), "covered_m2": r(self.covered_m2),
            "covered_percent": r(100.0 * self.covered_m2 / self.area_m2.max(1e-9)),
            "head_to_head": self.head_to_head, "short": self.short,
            "gaps": self.gaps.iter().take(LISTED).map(|(p, a)| json!({"at": [r(p.0), r(p.1)], "area_m2": r(*a)})).collect::<Vec<_>>(),
            "flow_l_min": r(self.flow_l_min), "precip_mm_h": r(self.precip_mm_h), "read_every_mm": r(self.step)
        })
    }
}
