//! The hole a wall's triangles leave inside a box.

use crate::holes::{Hole, MOST_WORK};
use bimcraft_core::geom::P2;

type Triangle = [[f64; 3]; 3];

/// [`crate::holes::hole`] with a whole import's work to spend.
fn hole(drawn: &[Triangle], start: P2, end: P2, most: Hole) -> Option<Hole> {
    crate::holes::hole(drawn, start, end, most, &mut { MOST_WORK })
}

/// The faces of a wall 6 m long, 3 m tall and 200 mm thick, standing from (1000, 500) toward (`dir`, unit), that line a hole of
/// outline `ring` (along, up): the lining alone, which is all a line from the middle of the hole meets first, and the wall's ends,
/// top and bottom, which it meets next.
fn lined(ring: &[(f64, f64)], dir: (f64, f64)) -> Vec<Triangle> {
    let at = |s: f64, t: f64, z: f64| [1000.0 + s * dir.0 - t * dir.1, 500.0 + s * dir.1 + t * dir.0, z];
    let mut out = Vec::new();
    for r in [ring, &[(0.0, 0.0), (6000.0, 0.0), (6000.0, 3000.0), (0.0, 3000.0)]] {
        for (k, a) in r.iter().enumerate() {
            let b = r[(k + 1) % r.len()];
            let (p, q) = (at(a.0, -100.0, a.1), at(b.0, -100.0, b.1));
            let (u, v) = (at(a.0, 100.0, a.1), at(b.0, 100.0, b.1));
            out.extend([[p, q, v], [p, v, u]]);
        }
    }
    out
}

fn near(a: Hole, b: Hole) -> bool {
    [(a.span.0, b.span.0), (a.span.1, b.span.1), (a.rise.0, b.rise.0), (a.rise.1, b.rise.1)].iter().all(|(a, b)| (a - b).abs() < 0.5)
}

#[test]
fn a_round_hole_low_in_its_box_is_measured_across_its_middle_in_a_wall_that_runs_any_way() {
    // 900 mm across round (3000, 1600); the box is 1060 wide and runs up to 2900, so its middle is over the hole's.
    let ring: Vec<(f64, f64)> = (0..64)
        .map(|k| f64::from(k) * std::f64::consts::TAU / 64.0)
        .map(|a| (3000.0 + 450.0 * a.cos(), 1600.0 + 450.0 * a.sin()))
        .collect();
    let most = Hole { span: (2470.0, 3530.0), rise: (1100.0, 2900.0) };
    for dir in [(1.0, 0.0), (0.0, -1.0), (0.6, 0.8)] {
        let end = P2(1000.0 + 6000.0 * dir.0, 500.0 + 6000.0 * dir.1);
        let got = hole(&lined(&ring, dir), P2(1000.0, 500.0), end, most).unwrap();
        assert!(near(got, Hole { span: (2550.0, 3450.0), rise: (1150.0, 2050.0) }), "{dir:?}: {got:?}");
    }
}

#[test]
fn a_hole_is_never_larger_than_the_box_and_a_solid_wall_has_none() {
    let ring = [(1000.0, 0.0), (5000.0, 0.0), (5000.0, 2500.0), (1000.0, 2500.0)];
    let (start, end) = (P2(1000.0, 500.0), P2(7000.0, 500.0));
    let most = Hole { span: (500.0, 3000.0), rise: (500.0, 1500.0) };
    let want = Hole { span: (1000.0, 3000.0), rise: (500.0, 1500.0) };
    assert_eq!(hole(&lined(&ring, (1.0, 0.0)), start, end, most), Some(want));
    // The box stands beside the hole.
    let beside = Hole { span: (5200.0, 5800.0), rise: (500.0, 1500.0) };
    assert_eq!(hole(&lined(&ring, (1.0, 0.0)), start, end, beside), None);
    assert_eq!(hole(&[], start, end, most), None);
    assert_eq!(hole(&[[[f64::NAN; 3]; 3]; 4], start, end, most), None);
}

#[test]
fn a_hole_low_in_a_box_that_runs_far_over_it_is_found_and_a_neighbours_past_the_side_of_the_box_is_not() {
    let ring = [(2000.0, 600.0), (2600.0, 600.0), (2600.0, 1200.0), (2000.0, 1200.0)];
    let wall = lined(&ring, (1.0, 0.0));
    let (start, end) = (P2(1000.0, 500.0), P2(7000.0, 500.0));
    let want = Hole { span: (2000.0, 2600.0), rise: (600.0, 1200.0) };
    assert_eq!(hole(&wall, start, end, Hole { span: (1960.0, 2640.0), rise: (200.0, 2950.0) }), Some(want));
    assert_eq!(hole(&wall, start, end, Hole { span: (2100.0, 2400.0), rise: (200.0, 2950.0) }), None);
}

#[test]
fn a_hole_is_read_through_the_block_a_wall_was_before_it_was_cut() {
    // What is left of the wall, in the parts round its door, and the ends, top and bottom of the longer block it was.
    let part = |(a, b): (f64, f64), (lo, hi): (f64, f64)| {
        lined(&[(a, lo), (b, lo), (b, hi), (a, hi)], (1.0, 0.0)).into_iter().take(8).collect::<Vec<_>>()
    };
    let block = part((-40.0, 6040.0), (0.0, 2900.0));
    let mut wall = block.clone();
    wall.extend(
        [part((0.0, 2000.0), (0.0, 3000.0)), part((2800.0, 6000.0), (0.0, 3000.0)), part((2000.0, 2800.0), (2100.0, 3000.0))].concat(),
    );
    let (start, end) = (P2(1000.0, 500.0), P2(7000.0, 500.0));
    let most = Hole { span: (1924.0, 2876.0), rise: (0.0, 2176.0) };
    let want = Hole { span: (2000.0, 2800.0), rise: (0.0, 2100.0) };
    assert_eq!(hole(&wall, start, end, most), Some(want));
    // The block alone is a wall with no hole.
    assert_eq!(hole(&block, start, end, most), None);
}

#[test]
fn holes_are_measured_until_an_imports_work_is_spent() {
    let wall = lined(&[(2000.0, 0.0), (2800.0, 0.0), (2800.0, 2100.0), (2000.0, 2100.0)], (1.0, 0.0));
    let most = Hole { span: (1924.0, 2876.0), rise: (0.0, 2176.0) };
    let mut work = wall.len() * 2 + 1;
    let found: Vec<bool> =
        (0..4).map(|_| crate::holes::hole(&wall, P2(1000.0, 500.0), P2(7000.0, 500.0), most, &mut work).is_some()).collect();
    assert_eq!(found, [true, true, false, false]);
}
