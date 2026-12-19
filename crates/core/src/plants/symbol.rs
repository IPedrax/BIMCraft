//! A generic plant's plan symbol, drawn in code ([planting](../../../../docs/areas/planting.md#plan-symbols)): simple
//! (a circle and a centre cross), outline (an uneven canopy, each plant's own) or detailed (branches, a conifer's star,
//! a palm's fronds, a tuft's blades), in the family's own axes with the plant at their origin.
//!
//! An outline is made from a seed, the plant's GUID: the same plant always has the same outline, and two plants never
//! quite the same. Nothing here is kept: the marks are worked out when a plan is drawn. Its canopy is of the planting
//! category's Canopy subcategory and its trunk of Trunk, so a view hides or restyles each.

use std::f64::consts::TAU;

use crate::family::{Mark, Tagged};
use crate::geom::P2;
use crate::graphics::Detail;

pub const CANOPY: &str = "plantingcanopy";
pub const TRUNK: &str = "plantingtrunk";

/// How a plan symbol is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Style {
    Simple,
    Outline,
    Detailed,
}

/// The style a type's `Plan Symbol` (`said`; none, by the detail level) and a view's detail level give: coarse simple,
/// medium outline, fine detailed.
pub fn style(said: Option<&str>, detail: Detail) -> Style {
    match said.map(str::to_ascii_lowercase).as_deref() {
        Some("simple") => Style::Simple,
        Some("outline") => Style::Outline,
        Some("detailed") => Style::Detailed,
        _ => match detail {
            Detail::Coarse => Style::Simple,
            Detail::Medium => Style::Outline,
            Detail::Fine => Style::Detailed,
        },
    }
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

fn circle(r: f64) -> Vec<P2> {
    const SIDES: usize = 48;
    (0..=SIDES).map(|k| polar(r, TAU * (k % SIDES) as f64 / SIDES as f64)).collect()
}

/// A canopy's uneven edge: `lobes` bulges round the plant, each its own width and reach, none past `r`, the dips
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
            out.push(polar(reach * (1.0 - dip + dip * (std::f64::consts::PI * t).sin()), a + span * t));
        }
        a += span;
    }
    if let Some(first) = out.first().copied() {
        out.push(first);
    }
    out
}

/// A star of `points` points: out to `r`, in to `inner` of it, each a little off.
fn star(r: f64, points: usize, inner: f64, rng: &mut Rng) -> Vec<P2> {
    let points = points.max(4);
    let turn = rng.between(0.0, TAU);
    let mut out: Vec<P2> = (0..points * 2)
        .map(|k| {
            let reach = if k % 2 == 0 { r * rng.between(0.92, 1.0) } else { r * inner * rng.between(0.9, 1.1) };
            polar(reach, turn + TAU * k as f64 / (points * 2) as f64)
        })
        .collect();
    if let Some(first) = out.first().copied() {
        out.push(first);
    }
    out
}

/// The symbol of a generic plant of kind `kind` (a family's `kind`), its canopy `spread` mm across and its trunk
/// `trunk` mm thick (0, none), in `style`, from `seed`.
pub fn marks(kind: &str, spread: f64, trunk: f64, style: Style, seed: u64) -> Vec<Tagged> {
    let r = (spread / 2.0).max(1.0);
    let mut rng = Rng(seed ^ 0xA5A5_5A5A_C3C3_3C3C);
    let canopy = |pts: Vec<P2>| -> Tagged { (Mark::Line(pts), Some(CANOPY), None) };
    let stem = |pts: Vec<P2>| -> Tagged { (Mark::Line(pts), Some(TRUNK), None) };
    let mut out: Vec<Tagged> = Vec::new();
    // The centre: a cross for a simple symbol or a plant with no trunk, the trunk's own round for the others.
    let cross = (r * 0.15).clamp(20.0_f64.min(r), 250.0);
    let centre = |out: &mut Vec<Tagged>, round: bool| {
        if round && trunk > 0.0 {
            out.push((Mark::Dot { centre: P2(0.0, 0.0), radius: (trunk / 2.0).max(r * 0.02) }, Some(TRUNK), None));
        } else {
            out.push(stem(vec![P2(-cross, 0.0), P2(cross, 0.0)]));
            out.push(stem(vec![P2(0.0, -cross), P2(0.0, cross)]));
        }
    };
    // How many bulges its edge has: more the wider it is, between a small plant's five and a great tree's fourteen.
    let lobes = ((r / 450.0).sqrt() * 5.0).round().clamp(5.0, 14.0) as usize;
    match style {
        Style::Simple => {
            out.push(canopy(circle(r)));
            centre(&mut out, false);
        }
        Style::Outline => {
            match kind {
                "tree_conical" | "tree_columnar" => out.push(canopy(star(r, lobes + 2, 0.78, &mut rng))),
                "palm" => out.push(canopy(star(r, 9, 0.45, &mut rng))),
                _ => out.push(canopy(lobed(r, lobes, 0.16, &mut rng))),
            }
            centre(&mut out, true);
        }
        Style::Detailed => {
            match kind {
                // A conifer: a star, and a rib to each point.
                "tree_conical" | "tree_columnar" => {
                    let edge = star(r, lobes + 2, 0.7, &mut rng);
                    for tip in edge.iter().step_by(2).take(lobes + 2) {
                        out.push(canopy(vec![P2(tip.0 * 0.12, tip.1 * 0.12), *tip]));
                    }
                    out.push(canopy(edge));
                }
                // A palm: fronds, each a leaf on its rib.
                "palm" => {
                    let fronds = 9;
                    let turn = rng.between(0.0, TAU);
                    for k in 0..fronds {
                        let a = turn + TAU * k as f64 / fronds as f64 + rng.between(-0.08, 0.08);
                        let reach = r * rng.between(0.88, 1.0);
                        let (tip, mid) = (polar(reach, a), polar(reach * 0.55, a));
                        let side = polar(reach * 0.11, a + TAU / 4.0);
                        out.push(canopy(vec![P2(0.0, 0.0), tip]));
                        out.push(canopy(vec![polar(reach * 0.12, a), mid + side, tip, mid - side, polar(reach * 0.12, a)]));
                    }
                }
                // What grows in a tuft or a rosette: its blades, out from the middle.
                "grass" | "perennial" | "succulent" | "vegetable" => {
                    let blades = lobes * 2;
                    let turn = rng.between(0.0, TAU);
                    for k in 0..blades {
                        let a = turn + TAU * k as f64 / blades as f64 + rng.between(-0.1, 0.1);
                        out.push(canopy(vec![polar(r * 0.12, a), polar(r * rng.between(0.6, 1.0), a)]));
                    }
                    if kind != "grass" {
                        out.push(canopy(lobed(r, lobes, 0.2, &mut rng)));
                    }
                }
                // A shrub, a climber, a groundcover: a mass, its edge in small bulges and a second edge within.
                "shrub" | "climber" | "groundcover" => {
                    out.push(canopy(lobed(r, lobes + 3, 0.2, &mut rng)));
                    out.push(canopy(lobed(r * 0.55, lobes, 0.24, &mut rng)));
                }
                // A broadleaved tree: its edge, and its branches forking toward it.
                _ => {
                    out.push(canopy(lobed(r, lobes, 0.16, &mut rng)));
                    let branches = 5 + (rng.next() * 3.0) as usize;
                    let turn = rng.between(0.0, TAU);
                    for k in 0..branches {
                        let a = turn + TAU * k as f64 / branches as f64 + rng.between(-0.2, 0.2);
                        let fork = polar(r * rng.between(0.4, 0.55), a);
                        out.push(stem(vec![P2(0.0, 0.0), fork]));
                        for bend in [-0.45, 0.4] {
                            out.push(stem(vec![fork, fork + polar(r * rng.between(0.2, 0.3), a + bend + rng.between(-0.1, 0.1))]));
                        }
                    }
                }
            }
            centre(&mut out, true);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plants::generic::GENERIC;

    fn reach(marks: &[Tagged]) -> f64 {
        marks.iter().flat_map(|(m, _, _)| m.points()).map(|p| p.0.hypot(p.1)).fold(0.0, f64::max)
    }

    #[test]
    fn every_kinds_symbol_stays_inside_its_spread_in_every_style() {
        for g in &GENERIC {
            for style in [Style::Simple, Style::Outline, Style::Detailed] {
                for seed in [0, 1, 7, u64::MAX] {
                    for spread in [80.0, 900.0, 6_000.0, 30_000.0] {
                        let marks = marks(g.kind, spread, 120.0, style, seed);
                        assert!(!marks.is_empty(), "{} {style:?}", g.kind);
                        let far = reach(&marks);
                        assert!(far <= spread / 2.0 + 1e-6 && far >= spread / 2.0 * 0.6, "{} {style:?} {spread}: reaches {far}", g.kind);
                        assert!(marks.iter().all(|(_, sub, _)| matches!(sub, Some(CANOPY) | Some(TRUNK))));
                        assert!(marks.iter().flat_map(|(m, _, _)| m.points()).all(|p| p.0.is_finite() && p.1.is_finite()));
                    }
                }
            }
        }
    }

    #[test]
    fn the_same_seed_draws_the_same_outline_and_another_seed_another() {
        for g in &GENERIC {
            for style in [Style::Outline, Style::Detailed] {
                let (a, b, c) = (
                    marks(g.kind, 5_000.0, 200.0, style, 42),
                    marks(g.kind, 5_000.0, 200.0, style, 42),
                    marks(g.kind, 5_000.0, 200.0, style, 43),
                );
                assert_eq!(a, b, "{} {style:?}", g.kind);
                assert_ne!(a, c, "{} {style:?}", g.kind);
            }
            // A simple symbol is the same for every plant.
            assert_eq!(marks(g.kind, 5_000.0, 200.0, Style::Simple, 1), marks(g.kind, 5_000.0, 200.0, Style::Simple, 2));
        }
    }

    #[test]
    fn a_types_plan_symbol_wins_over_the_detail_level() {
        assert_eq!(style(None, Detail::Coarse), Style::Simple);
        assert_eq!(style(None, Detail::Medium), Style::Outline);
        assert_eq!(style(None, Detail::Fine), Style::Detailed);
        assert_eq!(style(Some("Detailed"), Detail::Coarse), Style::Detailed);
        assert_eq!(style(Some("simple"), Detail::Fine), Style::Simple);
        assert_eq!(style(Some("By Detail Level"), Detail::Fine), Style::Detailed);
    }
}
