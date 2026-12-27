//! A routed connector's section where it stands: the outline of what joins it (a pipe's or a round duct's circle, a duct's or
//! a tray's rectangle, a flat oval), in the plane square to the way it faces, sized by its values. The family editor draws
//! it about the connector's symbol, so its size and its heading show in every view; the fitting solver lines a run's section
//! up with it the same way.
//!
//! A section has no turn of its own: its width lies level, across the way it faces, and its depth square to both (up, for a
//! connector facing level). A connector facing straight up or down has its width along the family's x and its depth along y.

use super::{ConnectorShape, ConnectorValues};

/// How many chords a round section's circle, or each of an oval's two ends, is drawn with.
const CHORDS: usize = 32;

/// The two ways a section spreads for a connector facing `direction`: its width's and its depth's, unit vectors square to it
/// and to each other; none for a direction of no length or not finite.
pub fn section_axes(direction: [f64; 3]) -> Option<([f64; 3], [f64; 3])> {
    let n = unit(direction)?;
    // Level across it: z × n, unless it faces (nearly) straight up or down.
    let w = if n[0].hypot(n[1]) > 1e-6 { unit([-n[1], n[0], 0.0])? } else { [1.0, 0.0, 0.0] };
    // Width × depth = n, so the depth is n × w: up, for a level connector.
    let d = unit(cross(n, w))?;
    let w = cross(d, n);
    Some((w, d))
}

/// The outline of a section of `shape` facing `direction`, about the origin: a closed loop (the last point is not the
/// first again). Round takes `size`, its diameter; rectangular and oval take `width` and `depth`. None where what it needs
/// isn't there, isn't finite or isn't more than nothing.
pub fn section_outline(
    direction: [f64; 3],
    shape: ConnectorShape,
    size: Option<f64>,
    width: Option<f64>,
    depth: Option<f64>,
) -> Option<Vec<[f64; 3]>> {
    let (u, v) = section_axes(direction)?;
    let ok = |x: Option<f64>| x.filter(|x| x.is_finite() && *x > 0.0);
    let at = |a: f64, b: f64| [u[0] * a + v[0] * b, u[1] * a + v[1] * b, u[2] * a + v[2] * b];
    let turn = |k: usize, of: usize, from: f64| from + std::f64::consts::TAU * k as f64 / of as f64;
    match shape {
        ConnectorShape::Round => {
            let r = ok(size)? / 2.0;
            Some((0..CHORDS).map(|k| turn(k, CHORDS, 0.0)).map(|t| at(r * t.cos(), r * t.sin())).collect())
        }
        ConnectorShape::Rect => {
            let (a, b) = (ok(width)? / 2.0, ok(depth)? / 2.0);
            Some(vec![at(-a, -b), at(a, -b), at(a, b), at(-a, b)])
        }
        // A flat oval: two half circles of the smaller side, joined by straights along the longer.
        ConnectorShape::Oval => {
            let (a, b) = (ok(width)? / 2.0, ok(depth)? / 2.0);
            let r = a.min(b);
            let half = CHORDS / 2;
            let arc = |cu: f64, cv: f64, from: f64| {
                (0..=half).map(move |k| turn(k, CHORDS, from)).map(move |t| (cu + r * t.cos(), cv + r * t.sin()))
            };
            let points: Vec<(f64, f64)> = if a >= b {
                // Ends at ±(a − r) along the width, each turning half round: the right from below to above, the left back.
                arc(a - r, 0.0, -std::f64::consts::FRAC_PI_2).chain(arc(r - a, 0.0, std::f64::consts::FRAC_PI_2)).collect()
            } else {
                arc(0.0, b - r, 0.0).chain(arc(0.0, r - b, std::f64::consts::PI)).collect()
            };
            Some(points.into_iter().map(|(p, q)| at(p, q)).collect())
        }
    }
}

impl ConnectorValues {
    /// Its section's outline where it stands, in the family's axes ([`section_outline`] moved to `at`); none for a connector
    /// with no place, no direction or no section (a power, switch, data or earthing one).
    pub fn section(&self) -> Option<Vec<[f64; 3]>> {
        self.kind.carrier()?;
        let at = self.at?;
        let outline = section_outline(self.direction?, self.shape, self.size, self.width, self.depth)?;
        Some(outline.into_iter().map(|p| [p[0] + at[0], p[1] + at[1], p[2] + at[2]]).collect())
    }
}

fn unit(v: [f64; 3]) -> Option<[f64; 3]> {
    let len = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    (len.is_finite() && len > 1e-9).then(|| [v[0] / len, v[1] / len, v[2] / len])
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
        a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
    }

    /// The outline's reach along `axis`: its largest less its smallest.
    fn span(points: &[[f64; 3]], axis: [f64; 3]) -> f64 {
        let along: Vec<f64> = points.iter().map(|p| dot(*p, axis)).collect();
        along.iter().cloned().fold(f64::MIN, f64::max) - along.iter().cloned().fold(f64::MAX, f64::min)
    }

    #[test]
    fn a_round_section_is_a_circle_of_its_size_square_to_the_way_it_faces() {
        let c = section_outline([1.0, 0.0, 0.0], ConnectorShape::Round, Some(200.0), None, None).unwrap();
        assert!(c.len() >= 16);
        for p in &c {
            assert!(p[0].abs() < 1e-9, "in the plane square to +x: {p:?}");
            assert!(((p[1] * p[1] + p[2] * p[2]).sqrt() - 100.0).abs() < 1e-9, "its radius, half the size: {p:?}");
        }
    }

    #[test]
    fn a_rectangular_section_lies_with_its_width_level_and_its_depth_up() {
        let r = section_outline([0.0, 1.0, 0.0], ConnectorShape::Rect, None, Some(300.0), Some(100.0)).unwrap();
        assert_eq!(r.len(), 4);
        assert!((span(&r, [1.0, 0.0, 0.0]) - 300.0).abs() < 1e-9, "the width across a connector facing north: along x");
        assert!((span(&r, [0.0, 0.0, 1.0]) - 100.0).abs() < 1e-9, "the depth: up");
        assert!(span(&r, [0.0, 1.0, 0.0]).abs() < 1e-9, "flat, square to the way it faces");
    }

    #[test]
    fn a_section_facing_straight_up_has_its_width_along_x() {
        let r = section_outline([0.0, 0.0, -2.0], ConnectorShape::Rect, None, Some(400.0), Some(250.0)).unwrap();
        assert!((span(&r, [1.0, 0.0, 0.0]) - 400.0).abs() < 1e-9);
        assert!((span(&r, [0.0, 1.0, 0.0]) - 250.0).abs() < 1e-9);
        assert!(span(&r, [0.0, 0.0, 1.0]).abs() < 1e-9);
    }

    #[test]
    fn an_oval_section_reaches_its_width_and_depth_with_round_ends() {
        let o = section_outline([1.0, 0.0, 0.0], ConnectorShape::Oval, None, Some(500.0), Some(200.0)).unwrap();
        assert!((span(&o, [0.0, 1.0, 0.0]) - 500.0).abs() < 1e-6, "the width, level across");
        assert!((span(&o, [0.0, 0.0, 1.0]) - 200.0).abs() < 1e-6, "the depth, up");
        let tall = section_outline([1.0, 0.0, 0.0], ConnectorShape::Oval, None, Some(150.0), Some(400.0)).unwrap();
        assert!((span(&tall, [0.0, 1.0, 0.0]) - 150.0).abs() < 1e-6);
        assert!((span(&tall, [0.0, 0.0, 1.0]) - 400.0).abs() < 1e-6);
    }

    #[test]
    fn a_section_short_of_what_it_needs_has_no_outline() {
        assert_eq!(section_outline([1.0, 0.0, 0.0], ConnectorShape::Round, None, Some(1.0), Some(1.0)), None);
        assert_eq!(section_outline([1.0, 0.0, 0.0], ConnectorShape::Rect, Some(100.0), None, Some(1.0)), None);
        assert_eq!(section_outline([0.0, 0.0, 0.0], ConnectorShape::Round, Some(100.0), None, None), None);
        assert_eq!(section_outline([1.0, 0.0, 0.0], ConnectorShape::Round, Some(f64::NAN), None, None), None);
        assert_eq!(section_outline([f64::INFINITY, 0.0, 0.0], ConnectorShape::Round, Some(100.0), None, None), None);
    }

    #[test]
    fn the_axes_are_square_to_the_direction_and_each_other() {
        for d in [[1.0, 0.0, 0.0], [0.3, -0.7, 0.2], [0.0, 0.0, 1.0], [0.0, 1e-9, -1.0]] {
            let (w, dp) = section_axes(d).unwrap();
            let n = unit(d).unwrap();
            assert!(dot(w, n).abs() < 1e-9 && dot(dp, n).abs() < 1e-9 && dot(w, dp).abs() < 1e-9, "{d:?}");
            assert!((dot(w, w) - 1.0).abs() < 1e-9 && (dot(dp, dp) - 1.0).abs() < 1e-9);
        }
    }
}
