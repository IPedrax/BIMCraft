//! Closed occupied surfaces used by editable project Boolean relationships.
use std::collections::HashMap;

use crate::{
    csg,
    view3d::{P3, cross, dot, sub},
};

type Point = [i64; 3];

/// Signed volume of an oriented, closed shell. Flat geometry and open skins have no occupied space.
/// Work relative to its first vertex so a project offset does not affect the volume or edge matching.
pub(crate) fn occupied(tris: &[[P3; 3]]) -> Option<f64> {
    if !(4..=csg::MAX_TRIANGLES).contains(&tris.len())
        || tris.iter().flatten().flatten().any(|x| !x.is_finite() || x.abs() > 2.0 * crate::model::MAX_COORD)
    {
        return None;
    }
    let origin = tris[0][0];
    let point = |p: P3| sub(p, origin).map(|x| (x * 100_000.0).round() as i64);
    // At an edge endpoint, the point and its unsigned direction identify the line.
    // A long edge cancels two reversed collinear edges at all three endpoints. A
    // gap leaves two unmatched endpoints even when its edges lie on the same line.
    let mut ends = HashMap::<(Point, Point), i32>::new();
    let mut volume = 0.0;
    for &[p, q, r] in tris {
        volume += dot(sub(p, origin), cross(sub(q, origin), sub(r, origin))) / 6.0;
        for (a, b) in [(p, q), (q, r), (r, p)] {
            let (start, end) = (point(a), point(b));
            if start == end {
                continue;
            }
            let d = sub(b, a);
            let length = dot(d, d).sqrt();
            let mut line = d.map(|x| (x / length * 1_000_000.0).round() as i64);
            if line < [0; 3] {
                line = line.map(|x| -x);
            }
            *ends.entry((start, line)).or_default() += 1;
            *ends.entry((end, line)).or_default() -= 1;
        }
    }
    (volume.abs() > 1e-6 && ends.values().all(|n| *n == 0)).then_some(volume)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn component_join_volume_accepts_an_oriented_t_junction_but_refuses_an_open_shell() {
        let at = |x, y, z| [2e6 + x, -8e6 + y, 300.0 + z];
        let (a, b, c, d) = (at(0., 0., 0.), at(20., 0., 0.), at(0., 20., 0.), at(0., 0., 30.));
        let split = at(8., 0., 0.);
        let tris = vec![[a, c, split], [split, c, b], [a, b, d], [b, c, d], [c, a, d]];
        let v = occupied(&tris).unwrap();
        assert!((v - 2000.).abs() < 1e-8);
        let flipped: Vec<_> = tris.iter().map(|[a, b, c]| [*b, *a, *c]).collect();
        assert_eq!(occupied(&flipped), Some(-v));
        assert_eq!(occupied(&tris[1..]), None);
    }
}
