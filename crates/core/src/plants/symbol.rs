//! A plant's plan symbol, drawn in code ([planting](../../../../docs/areas/planting.md#plan-symbols)): one of
//! [`SYMBOLS`], each the plan a landscape drawing's plant blocks show (a circle, a scalloped canopy, branches, a conifer's
//! star, a palm's fronds, a shrub mass, a grass tuft…), drawn here from nothing and sized to the plant's spread, in the
//! family's own axes with the plant at their origin.
//!
//! What varies from plant to plant (a canopy's bulges, a branch's turn) is made from a seed, the plant's GUID: the same
//! plant always has the same symbol, and two plants never quite the same. Nothing here is kept: the marks are worked out
//! when a plan is drawn. The canopy is the planting category's Canopy subcategory and the trunk and branches Trunk, so
//! a view hides or restyles each.

use std::f64::consts::{PI, TAU};

use crate::family::{Mark, Tagged};
use crate::geom::P2;

pub const CANOPY: &str = "plantingcanopy";
pub const TRUNK: &str = "plantingtrunk";

/// The plan symbols a type may be drawn with, by the names a type's `Plan Symbol` gives.
pub const SYMBOLS: [&str; 15] = [
    "Circle",
    "Cloud",
    "Branches",
    "Conifer",
    "Palm",
    "Jagged",
    "Rings",
    "Spokes",
    "Stipple",
    "Leaves",
    "Shrub Mass",
    "Tuft",
    "Rosette",
    "Hatched",
    "Starburst",
];

/// The symbol `name` names, whatever its case; none for a name that is no symbol's.
pub fn named(name: &str) -> Option<&'static str> {
    SYMBOLS.iter().find(|s| s.eq_ignore_ascii_case(name.trim())).copied()
}

/// Numbers from a seed, the same each time (SplitMix64): each from 0 up to 1.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        ((z ^ (z >> 31)) >> 11) as f64 / (1u64 << 53) as f64
    }
    fn between(&mut self, a: f64, b: f64) -> f64 {
        a + (b - a) * self.next()
    }
}

fn polar(r: f64, a: f64) -> P2 {
    let (s, c) = a.sin_cos();
    P2(r * c, r * s)
}

fn closed(mut pts: Vec<P2>) -> Vec<P2> {
    if let Some(first) = pts.first().copied() {
        pts.push(first);
    }
    pts
}

fn circle_at(c: P2, r: f64, sides: usize) -> Vec<P2> {
    closed((0..sides).map(|k| c + polar(r, TAU * k as f64 / sides as f64)).collect())
}

fn circle(r: f64) -> Vec<P2> {
    circle_at(P2(0.0, 0.0), r, 48)
}

/// A canopy's scalloped edge: `lobes` bulges round the plant, each its own width and reach, none past `r`, the dips
/// between them `dip` of the way in.
fn lobed(r: f64, lobes: usize, dip: f64, rng: &mut Rng) -> Vec<P2> {
    const STEPS: usize = 6;
    let lobes = lobes.max(3);
    let widths: Vec<f64> = (0..lobes).map(|_| rng.between(0.7, 1.3)).collect();
    let total: f64 = widths.iter().sum();
    let mut a = rng.between(0.0, TAU);
    let mut out = Vec::with_capacity(lobes * STEPS + 1);
    for w in widths {
        let span = TAU * w / total;
        let reach = r * rng.between(0.88, 1.0);
        for k in 0..STEPS {
            let t = k as f64 / STEPS as f64;
            out.push(polar(reach * (1.0 - dip + dip * (PI * t).sin()), a + span * t));
        }
        a += span;
    }
    closed(out)
}

/// A star of `points` points: out to `r`, in to `inner` of it, each a little off.
fn star(r: f64, points: usize, inner: f64, rng: &mut Rng) -> Vec<P2> {
    let points = points.max(4);
    let turn = rng.between(0.0, TAU);
    closed(
        (0..points * 2)
            .map(|k| {
                let reach = if k % 2 == 0 { r * rng.between(0.92, 1.0) } else { r * inner * rng.between(0.9, 1.1) };
                polar(reach, turn + TAU * k as f64 / (points * 2) as f64)
            })
            .collect(),
    )
}

/// The marks of plan symbol `name` (one of [`SYMBOLS`]; any other, a circle) for a plant `spread` mm across with a trunk
/// `trunk` mm thick (0, none), its variations from `seed`.
pub fn marks(name: &str, spread: f64, trunk: f64, seed: u64) -> Vec<Tagged> {
    let r = (spread / 2.0).max(1.0);
    let mut rng = Rng(seed ^ 0xA5A5_5A5A_C3C3_3C3C);
    let canopy = |pts: Vec<P2>| -> Tagged { (Mark::Line { pts, style: None }, Some(CANOPY), None) };
    let stem = |pts: Vec<P2>| -> Tagged { (Mark::Line { pts, style: None }, Some(TRUNK), None) };
    let mut out: Vec<Tagged> = Vec::new();
    // The middle: a cross, or the trunk's round where it has one.
    let cross = (r * 0.15).clamp(20.0_f64.min(r), 250.0);
    let middle = |out: &mut Vec<Tagged>, round: bool| {
        if round && trunk > 0.0 {
            out.push((Mark::Dot { centre: P2(0.0, 0.0), radius: (trunk / 2.0).max(r * 0.02).min(r * 0.2) }, Some(TRUNK), None));
        } else {
            out.push(stem(vec![P2(-cross, 0.0), P2(cross, 0.0)]));
            out.push(stem(vec![P2(0.0, -cross), P2(0.0, cross)]));
        }
    };
    // More bulges the wider it is, between a small plant's five and a great tree's fourteen.
    let lobes = ((r / 450.0).sqrt() * 5.0).round().clamp(5.0, 14.0) as usize;
    let turn = rng.between(0.0, TAU);
    match named(name).unwrap_or("Circle") {
        // A circle and a cross: the plant's place and spread, nothing more.
        "Circle" => {
            out.push(canopy(circle(r)));
            middle(&mut out, false);
        }
        // A scalloped canopy, its trunk in the middle.
        "Cloud" => {
            out.push(canopy(lobed(r, lobes, 0.16, &mut rng)));
            middle(&mut out, true);
        }
        // A broadleaved tree: its scalloped edge and its branches forking toward it.
        "Branches" => {
            out.push(canopy(lobed(r, lobes, 0.16, &mut rng)));
            let branches = 5 + (rng.next() * 3.0) as usize;
            for k in 0..branches {
                let a = turn + TAU * k as f64 / branches as f64 + rng.between(-0.2, 0.2);
                let fork = polar(r * rng.between(0.4, 0.55), a);
                out.push(stem(vec![P2(0.0, 0.0), fork]));
                for bend in [-0.45, 0.4] {
                    out.push(stem(vec![fork, fork + polar(r * rng.between(0.2, 0.3), a + bend + rng.between(-0.1, 0.1))]));
                }
            }
            middle(&mut out, true);
        }
        // A conifer: a many-pointed star and a rib to each point.
        "Conifer" => {
            let edge = star(r, lobes + 2, 0.7, &mut rng);
            for tip in edge.iter().step_by(2).take(lobes + 2) {
                out.push(canopy(vec![P2(tip.0 * 0.12, tip.1 * 0.12), *tip]));
            }
            out.push(canopy(edge));
            middle(&mut out, true);
        }
        // A palm: its fronds, each a leaf on its rib.
        "Palm" => {
            let fronds = 9;
            for k in 0..fronds {
                let a = turn + TAU * k as f64 / fronds as f64 + rng.between(-0.08, 0.08);
                let reach = r * rng.between(0.88, 1.0);
                let (tip, mid) = (polar(reach, a), polar(reach * 0.55, a));
                let side = polar(reach * 0.11, a + TAU / 4.0);
                out.push(canopy(vec![P2(0.0, 0.0), tip]));
                out.push(canopy(vec![polar(reach * 0.12, a), mid + side, tip, mid - side, polar(reach * 0.12, a)]));
            }
            middle(&mut out, true);
        }
        // A leafy edge of short teeth, as a broadleaved evergreen is drawn.
        "Jagged" => {
            let teeth = lobes * 4;
            out.push(canopy(closed(
                (0..teeth * 2)
                    .map(|k| {
                        polar(
                            if k % 2 == 0 { r * rng.between(0.93, 1.0) } else { r * rng.between(0.8, 0.86) },
                            turn + PI * k as f64 / teeth as f64,
                        )
                    })
                    .collect(),
            )));
            middle(&mut out, true);
        }
        // Rounds within rounds: the canopy, its inner crown and the trunk.
        "Rings" => {
            out.push(canopy(circle(r)));
            out.push(canopy(circle(r * 0.66)));
            out.push(canopy(circle(r * 0.33)));
            middle(&mut out, true);
        }
        // A wheel: the canopy's edge as a polygon, a spoke to each corner.
        "Spokes" => {
            let n = lobes.max(8);
            let edge: Vec<P2> = (0..n).map(|k| polar(r, turn + TAU * k as f64 / n as f64)).collect();
            for p in &edge {
                out.push(stem(vec![P2(p.0 * 0.1, p.1 * 0.1), *p]));
            }
            out.push(canopy(closed(edge)));
            middle(&mut out, true);
        }
        // A canopy's round filled with stippling.
        "Stipple" => {
            out.push(canopy(circle(r)));
            let dots = (lobes * 3).min(40);
            for _ in 0..dots {
                let (a, d) = (rng.between(0.0, TAU), r * rng.next().sqrt() * 0.85);
                out.push((Mark::Dot { centre: polar(d, a), radius: (r * 0.025).max(5.0) }, Some(CANOPY), None));
            }
        }
        // A ring of leaves round the middle, each a pointed oval.
        "Leaves" => {
            let leaves = lobes + 2;
            for k in 0..leaves {
                let a = turn + TAU * k as f64 / leaves as f64;
                let (base, tip) = (polar(r * 0.2, a), polar(r * rng.between(0.92, 1.0), a));
                let mid = (base + tip) * 0.5;
                let side = polar(r * 0.16, a + TAU / 4.0);
                out.push(canopy(vec![base, mid + side, tip, mid - side, base]));
            }
            middle(&mut out, false);
        }
        // A shrub: a mass of small bulges, a second edge within it.
        "Shrub Mass" => {
            out.push(canopy(lobed(r, lobes + 3, 0.2, &mut rng)));
            out.push(canopy(lobed(r * 0.55, lobes, 0.24, &mut rng)));
        }
        // A grass: blades out from its middle.
        "Tuft" => {
            let blades = lobes * 2;
            for k in 0..blades {
                let a = turn + TAU * k as f64 / blades as f64 + rng.between(-0.1, 0.1);
                let tip = polar(r * rng.between(0.6, 1.0), a);
                let bend = polar(r * 0.5, a + rng.between(-0.15, 0.15));
                out.push(canopy(vec![polar(r * 0.08, a), bend, tip]));
            }
        }
        // A rosette: petals round the middle, as a perennial or a succulent.
        "Rosette" => {
            let petals = 8;
            for ring in [1.0, 0.6] {
                for k in 0..petals {
                    let a = turn + TAU * (k as f64 + ring) / petals as f64;
                    let c = polar(r * ring * 0.55, a);
                    out.push(canopy(circle_at(c, r * ring * 0.42, 16)));
                }
            }
        }
        // A canopy's round hatched across.
        "Hatched" => {
            out.push(canopy(circle(r)));
            let (dir, across) = (polar(1.0, PI / 4.0), polar(1.0, 3.0 * PI / 4.0));
            let lines = 7;
            for k in 1..lines {
                let off = r * (2.0 * k as f64 / lines as f64 - 1.0);
                let half = (r * r - off * off).max(0.0).sqrt() * 0.98;
                let c = across * off;
                out.push(canopy(vec![c - dir * half, c + dir * half]));
            }
            middle(&mut out, true);
        }
        // Leaf strokes round the canopy's edge, its round left open.
        _ => {
            let strokes = lobes * 5;
            for k in 0..strokes {
                let a = turn + TAU * k as f64 / strokes as f64 + rng.between(-0.05, 0.05);
                out.push(canopy(vec![polar(r * rng.between(0.62, 0.75), a), polar(r * rng.between(0.9, 1.0), a)]));
            }
            middle(&mut out, true);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reach(marks: &[Tagged]) -> f64 {
        marks.iter().flat_map(|(m, _, _)| m.points()).map(|p| p.0.hypot(p.1)).fold(0.0, f64::max)
    }

    #[test]
    fn every_symbol_sizes_with_the_plant_and_stays_inside_its_spread() {
        for name in SYMBOLS {
            for seed in [0, 1, 7, u64::MAX] {
                for spread in [80.0, 900.0, 6_000.0, 30_000.0] {
                    let marks = marks(name, spread, 120.0, seed);
                    assert!(!marks.is_empty(), "{name}");
                    let far = reach(&marks);
                    assert!(far <= spread / 2.0 + 1e-6 && far >= spread / 2.0 * 0.6, "{name} {spread}: reaches {far}");
                    assert!(marks.iter().all(|(_, sub, _)| matches!(sub, Some(CANOPY) | Some(TRUNK))));
                    assert!(marks.iter().flat_map(|(m, _, _)| m.points()).all(|p| p.0.is_finite() && p.1.is_finite()));
                }
                // Twice as wide, every mark twice as far out: the symbol is the plant's size, not a block's.
                let (small, big) = (reach(&marks(name, 2_000.0, 0.0, seed)), reach(&marks(name, 4_000.0, 0.0, seed)));
                assert!((big / small - 2.0).abs() < 0.2, "{name}: {small} then {big}");
            }
        }
    }

    #[test]
    fn the_symbols_are_each_their_own_drawing() {
        let drawn: Vec<Vec<Tagged>> = SYMBOLS.iter().map(|n| marks(n, 5_000.0, 200.0, 42)).collect();
        for (i, a) in drawn.iter().enumerate() {
            for (j, b) in drawn.iter().enumerate().skip(i + 1) {
                assert_ne!(a, b, "{} and {} draw alike", SYMBOLS[i], SYMBOLS[j]);
            }
        }
        assert_eq!(named("shrub mass"), Some("Shrub Mass"));
        assert_eq!(named("Fancy"), None);
        // A name that is no symbol's draws a circle.
        assert_eq!(marks("Fancy", 5_000.0, 0.0, 1), marks("Circle", 5_000.0, 0.0, 1));
    }

    #[test]
    fn the_same_seed_draws_the_same_symbol_and_another_seed_another() {
        for name in ["Cloud", "Branches", "Conifer", "Palm", "Jagged", "Stipple", "Shrub Mass", "Tuft", "Starburst"] {
            let (a, b, c) = (marks(name, 5_000.0, 200.0, 42), marks(name, 5_000.0, 200.0, 42), marks(name, 5_000.0, 200.0, 43));
            assert_eq!(a, b, "{name}");
            assert_ne!(a, c, "{name}");
        }
        // A circle is every plant's.
        assert_eq!(marks("Circle", 5_000.0, 200.0, 1), marks("Circle", 5_000.0, 200.0, 2));
    }
}
