//! What the modelling view frames (egui's `adaptive_view.rs`: `room`, `extent`, `fit`), pure: the box everything the family takes up
//! fills, the box the datums are drawn over, and the camera from Revit's default 3D orientation that shows both.

use bimcraft_core::adaptive::{Evaluated, Evaluation};
use bimcraft_core::view3d::{AZIMUTH, Camera, ELEVATION, P3};

/// The gizmo's arrows, points long on screen.
pub const ARROW: f64 = 60.0;
/// How far each of a point's planes reaches from it on screen, points: half the square drawn.
pub const PLANE_REACH: f64 = 14.0;

/// Everything an evaluation shows (and the family's origin), for fitting the view to it: none when a number is not finite.
pub fn extent(r: &Evaluation) -> Option<(P3, P3)> {
    let mut points: Vec<P3> = vec![[0.; 3]];
    for v in r.values.values() {
        match v {
            Evaluated::Point { frame } => points.push(frame.origin),
            Evaluated::Curve { curve } => points.extend(curve.samples()),
            Evaluated::Form { mesh, .. } => points.extend(mesh.vertices.iter().copied()),
        }
    }
    let lo = std::array::from_fn(|i| points.iter().map(|p| p[i]).fold(f64::INFINITY, f64::min));
    let hi = std::array::from_fn(|i| points.iter().map(|p| p[i]).fold(f64::NEG_INFINITY, f64::max));
    Some((lo, hi)).filter(|(lo, hi): &(P3, P3)| lo.iter().chain(hi).all(|v| v.is_finite()))
}

/// How far the datums reach: a box 300 mm beyond what the family takes up, and at least 1.5 m from its origin, each way but down: the
/// reference planes stand on the level, as Revit's do, reaching below it only as far as the family does.
pub fn room(r: &Evaluation) -> (P3, P3) {
    let (lo, hi) = extent(r).unwrap_or(([-1000.; 3], [1000.; 3]));
    (
        std::array::from_fn(|i| if i == 2 { (lo[i] - 300.).min(0.) } else { (lo[i] - 300.).min(-1500.) }),
        std::array::from_fn(|i| (hi[i] + 300.).max(1500.)),
    )
}

/// A camera from Revit's default 3D orientation that shows all of `r` and its datums in `w` by `h` points.
pub fn fit(r: &Evaluation, w: f32, h: f32) -> Camera {
    let (lo, hi) = room(r);
    let least = 1000.;
    let size = (0..3).map(|i| hi[i] - lo[i]).fold(0., f64::max).max(least);
    Camera {
        azimuth: AZIMUTH,
        elevation: ELEVATION,
        lens: None,
        target: std::array::from_fn(|i| (lo[i] + hi[i]) / 2.),
        scale: 0.6 * f64::from(w.min(h)) / size,
        width: w.max(1.) as u32,
        height: h.max(1.) as u32,
        oblique: None,
    }
}
