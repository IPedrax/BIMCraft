//! How runs and fittings read in plan (WP12): single or double line by detail level, the rise and drop symbols of a run
//! that leaves the plan up or down, and where a lower run breaks under one that crosses over it. What the plan draws with
//! it is `render.rs`'s; what is decided here is what any front end, a sheet or an export would decide the same way.
//!
//! The area: `docs/areas/routing.md` ("In plan").

use serde::{Deserialize, Serialize};

use super::Carrier;
use crate::geom::P2;
use crate::graphics::Detail;

/// Whether a plan at `detail` draws a run of `carrier` with both its sides (its outline), or as one line along its centre:
/// single line at Coarse; at Medium single for pipes and conduits, double for ducts and cable trays; double at Fine. A
/// fitting of the carrier draws its single-line symbol where its runs are single, its body where they are double.
pub fn double(carrier: Carrier, detail: Detail) -> bool {
    match detail {
        Detail::Coarse => false,
        Detail::Medium => matches!(carrier, Carrier::Duct | Carrier::CableTray),
        Detail::Fine => true,
    }
}

/// How a run standing up or down through a plan is marked where it leaves it: the project's Rise/Drop setting.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RiseDrop {
    /// A round run's circle with a dot where it rises and a cross where it drops; a rectangular one's box with one diagonal
    /// where it rises and both where it drops.
    #[default]
    Standard,
    /// The circle or the box alone, rising or dropping.
    Outline,
    /// No mark: a single-line plan draws nothing where the run stands.
    None,
}

/// How a view draws a run that passes under another in plan (`graphics {view, mep_hidden}`): broken either side of the
/// upper one, dashed there, or drawn through.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Hidden {
    #[default]
    Gap,
    Dashed,
    None,
}

/// The least and the most a paper measure of the settings may be, mm.
pub const PAPER_RANGE: (f64, f64) = (0.1, 20.0);

/// The project's routing display settings (`routing_settings`): its rise and drop marks, and the gaps a lower run
/// breaks with, as Revit's MEP Settings hold them. The sizes are on paper, so they read the same at any scale; they are
/// method settings (how a plan is drawn), not code values.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct RoutingSettings {
    pub rise_drop: RiseDrop,
    /// How far a lower run stops short of an upper one's side where they cross, mm on paper.
    pub gap: f64,
    /// The least size a rise or drop mark is drawn at, mm on paper: a small pipe's is no dot.
    pub symbol: f64,
}

impl Default for RoutingSettings {
    fn default() -> Self {
        RoutingSettings { rise_drop: RiseDrop::Standard, gap: 1.5, symbol: 2.5 }
    }
}

impl RoutingSettings {
    pub fn is_default(&self) -> bool {
        *self == RoutingSettings::default()
    }

    /// Why it can't be: a paper measure not finite or out of [`PAPER_RANGE`].
    pub fn check(&self) -> Result<(), String> {
        for (what, v) in [("gap", self.gap), ("symbol", self.symbol)] {
            if !v.is_finite() || !(PAPER_RANGE.0..=PAPER_RANGE.1).contains(&v) {
                return Err(format!("routing settings: `{what}` is {v}; it is mm on paper, {} to {}", PAPER_RANGE.0, PAPER_RANGE.1));
            }
        }
        Ok(())
    }
}

/// What a standing run's mark in a plan says: that it rises from the plan or drops from it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Leaves {
    Rise,
    Drop,
}

/// Whether a standing run whose heights are `lo` to `hi` leaves a plan cutting at `cut` and seeing down to `depth`, up or
/// down: it rises where its foot is in the plan (from the depth to the cut) and it goes up through the cut; it drops where
/// its top is in the plan and it goes down past the depth. One passing through both, or standing wholly in the plan, does
/// neither: it is drawn as it is.
pub fn leaves(lo: f64, hi: f64, cut: f64, depth: f64) -> Option<Leaves> {
    let within = |z: f64| depth - crate::model::TOL <= z && z <= cut + crate::model::TOL;
    if within(lo) && hi > cut + crate::model::TOL {
        Some(Leaves::Rise)
    } else if within(hi) && lo < depth - crate::model::TOL {
        Some(Leaves::Drop)
    } else {
        None
    }
}

/// The stretches of polyline `line` inside any of the convex rings `covers` and outside them all, in order along it, each
/// with whether it is inside: what a lower run draws broken (outside) and dashed or left out (inside) where it passes under
/// others. A ring of fewer than three points covers nothing.
pub fn split(line: &[P2], covers: &[Vec<P2>]) -> Vec<(Vec<P2>, bool)> {
    let mut out: Vec<(Vec<P2>, bool)> = Vec::new();
    let push = |a: P2, b: P2, inside: bool, out: &mut Vec<(Vec<P2>, bool)>| {
        if a.dist(b) <= 1e-9 {
            return;
        }
        match out.last_mut() {
            Some((pts, was)) if *was == inside && pts.last().is_some_and(|l| l.dist(a) <= 1e-9) => pts.push(b),
            _ => out.push((vec![a, b], inside)),
        }
    };
    for w in line.windows(2) {
        let (a, b) = (w[0], w[1]);
        // The fractions of a→b inside each ring, merged.
        let mut spans: Vec<(f64, f64)> = covers.iter().filter_map(|r| clip(a, b, r)).collect();
        spans.sort_by(|x, y| x.0.total_cmp(&y.0));
        let mut merged: Vec<(f64, f64)> = Vec::new();
        for s in spans {
            match merged.last_mut() {
                Some(m) if s.0 <= m.1 => m.1 = m.1.max(s.1),
                _ => merged.push(s),
            }
        }
        let at = |t: f64| a + (b - a) * t;
        let mut t = 0.0;
        for (t0, t1) in merged {
            push(at(t), at(t0), false, &mut out);
            push(at(t0), at(t1), true, &mut out);
            t = t1;
        }
        push(at(t), b, false, &mut out);
    }
    out
}

/// The fractions of segment a→b inside convex ring `ring` (either way round), if any of it is (Cyrus–Beck).
fn clip(a: P2, b: P2, ring: &[P2]) -> Option<(f64, f64)> {
    if ring.len() < 3 {
        return None;
    }
    let turn = crate::geom::area(ring).signum();
    if turn == 0.0 {
        return None;
    }
    let (mut lo, mut hi) = (0.0f64, 1.0f64);
    let d = b - a;
    for i in 0..ring.len() {
        let (p, q) = (ring[i], ring[(i + 1) % ring.len()]);
        let e = q - p;
        // Inward normal for a ring of `turn`.
        let n = P2(-e.1, e.0) * turn;
        let num = n.0 * (a.0 - p.0) + n.1 * (a.1 - p.1);
        let den = n.0 * d.0 + n.1 * d.1;
        if den.abs() < 1e-12 {
            if num < 0.0 {
                return None;
            }
            continue;
        }
        let t = -num / den;
        if den > 0.0 {
            lo = lo.max(t);
        } else {
            hi = hi.min(t);
        }
        if lo > hi {
            return None;
        }
    }
    (hi - lo > 1e-9).then_some((lo, hi))
}

/// The band either side of segment a→b, `half` wide each way and `long` past each end: what a run crossing over covers of
/// the one under it.
pub fn band(a: P2, b: P2, half: f64, long: f64) -> Vec<P2> {
    let len = a.dist(b);
    if len <= 1e-9 {
        return Vec::new();
    }
    let u = (b - a) * (1.0 / len);
    let n = u.perp();
    let (a, b) = (a - u * long, b + u * long);
    vec![a + n * half, b + n * half, b - n * half, a - n * half]
}

/// Where segments a→b and c→d cross inside both, as fractions along each; none where they don't, or only at an end
/// (where runs join, not cross).
pub fn crossing(a: P2, b: P2, c: P2, d: P2) -> Option<(f64, f64)> {
    let r = b - a;
    let s = d - c;
    let den = r.0 * s.1 - r.1 * s.0;
    if den.abs() < 1e-9 {
        return None;
    }
    let q = c - a;
    let t = (q.0 * s.1 - q.1 * s.0) / den;
    let u = (q.0 * r.1 - q.1 * r.0) / den;
    let inside = |x: f64| x > 1e-6 && x < 1.0 - 1e-6;
    (inside(t) && inside(u)).then_some((t, u))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_detail_level_decides_single_or_double() {
        for c in Carrier::ALL {
            assert!(!double(c, Detail::Coarse));
            assert!(double(c, Detail::Fine));
        }
        assert!(!double(Carrier::Pipe, Detail::Medium) && !double(Carrier::Conduit, Detail::Medium));
        assert!(double(Carrier::Duct, Detail::Medium) && double(Carrier::CableTray, Detail::Medium));
    }

    #[test]
    fn a_line_splits_where_a_band_covers_it() {
        let cover = band(P2(500.0, -100.0), P2(500.0, 100.0), 50.0, 0.0);
        let parts = split(&[P2(0.0, 0.0), P2(1000.0, 0.0)], &[cover]);
        assert_eq!(parts.len(), 3, "{parts:?}");
        assert!(!parts[0].1 && parts[1].1 && !parts[2].1);
        assert!((parts[0].0[1].0 - 450.0).abs() < 1e-9 && (parts[2].0[0].0 - 550.0).abs() < 1e-9);
        // Nothing covering: the whole line, once.
        assert_eq!(split(&[P2(0.0, 0.0), P2(1000.0, 0.0), P2(1000.0, 500.0)], &[]).len(), 1);
    }

    #[test]
    fn a_standing_run_rises_or_drops_from_the_plan() {
        assert_eq!(leaves(500.0, 3000.0, 1200.0, 0.0), Some(Leaves::Rise));
        assert_eq!(leaves(-800.0, 500.0, 1200.0, 0.0), Some(Leaves::Drop));
        assert_eq!(leaves(-800.0, 3000.0, 1200.0, 0.0), None, "through");
        assert_eq!(leaves(300.0, 900.0, 1200.0, 0.0), None, "inside");
    }

    #[test]
    fn crossings_are_inside_both_never_at_ends() {
        assert!(crossing(P2(0.0, 0.0), P2(10.0, 0.0), P2(5.0, -5.0), P2(5.0, 5.0)).is_some());
        assert!(crossing(P2(0.0, 0.0), P2(10.0, 0.0), P2(10.0, 0.0), P2(10.0, 5.0)).is_none());
    }

    #[test]
    fn settings_refuse_paper_sizes_out_of_range() {
        assert!(RoutingSettings::default().check().is_ok());
        assert!(RoutingSettings { gap: f64::NAN, ..Default::default() }.check().is_err());
        assert!(RoutingSettings { symbol: 50.0, ..Default::default() }.check().is_err());
    }
}
