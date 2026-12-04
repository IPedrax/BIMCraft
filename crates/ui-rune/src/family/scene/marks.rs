//! What {3D} lays over its picture, pure (egui's `lit3d.rs` `datum_mark` and `origin_mark.rs`): the reference plane or line selected, as a
//! patch or a strip in the family's axes, and the family's insertion point. The window projects them through the camera the picture was
//! taken with (`Camera::project`) and draws them as shapes, so they are not depth tested as the card's marks are.

use bimcraft_core::family::select::Picked;
use bimcraft_core::family::{Family, PlaneRef};
use bimcraft_core::ids::Guid;
use bimcraft_core::view3d::P3;
use bimcraft_core::workplane::Frame;

use super::Staged3;
use crate::family::select::Selection;

/// How much room a plane's patch leaves round what the family takes up, mm: as Work Plane > Show lays one.
pub const MARGIN: f64 = 300.0;

/// A datum selected, in the family's axes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Mark {
    /// A reference plane: the corners of the patch of it that the family takes up, and a margin round.
    Patch([P3; 4]),
    /// A reference line, end to end.
    Strip(P3, P3),
}

/// The reference planes and lines in `selection`, as `s` stands (the family as the type flexes it).
pub fn datums(s: &Staged3, selection: &Selection) -> Vec<Mark> {
    selection
        .items()
        .iter()
        .filter_map(|p| match *p {
            Picked::Plane(g) => patch(&s.family, g, s.extents),
            Picked::Line(g) => s.family.lines.iter().find(|l| l.guid == g).map(|l| Mark::Strip(l.start, l.end)).filter(finite),
            _ => None,
        })
        .collect()
}

fn finite(m: &Mark) -> bool {
    match m {
        Mark::Patch(c) => c.iter().flatten().all(|v| v.is_finite()),
        Mark::Strip(a, b) => a.iter().chain(b).all(|v| v.is_finite()),
    }
}

fn dot(a: P3, b: P3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// The patch of plane `g` as much of it as box `(lo, hi)` spans laid on it and [`MARGIN`] round, measured from the point of it nearest the
/// family's origin; none for a plane the family does not have, or a box with no size.
fn patch(f: &Family, g: Guid, (lo, hi): (P3, P3)) -> Option<Mark> {
    let frame = f.frame(&PlaneRef::Plane(g)).ok()?;
    let plane = Frame { origin: frame.origin, normal: frame.z };
    let (across, up) = plane.axes();
    let o = plane.nearest([0.0; 3]);
    let (mut a, mut b) = ((f64::MAX, f64::MAX), (f64::MIN, f64::MIN));
    for k in 0..8 {
        let c: P3 = std::array::from_fn(|i| if k >> i & 1 == 0 { lo[i] } else { hi[i] });
        let d: P3 = std::array::from_fn(|i| c[i] - o[i]);
        let (u, v) = (dot(d, across), dot(d, up));
        (a, b) = ((a.0.min(u), a.1.min(v)), (b.0.max(u), b.1.max(v)));
    }
    let (a, b) = ((a.0 - MARGIN, a.1 - MARGIN), (b.0 + MARGIN, b.1 + MARGIN));
    let at = |u: f64, v: f64| -> P3 { std::array::from_fn(|i| o[i] + across[i] * u + up[i] * v) };
    let mark = Mark::Patch([at(a.0, a.1), at(b.0, a.1), at(b.0, b.1), at(a.0, b.1)]);
    (finite(&mark) && (b.0 - a.0).max(b.1 - a.1) > 0.0).then_some(mark)
}

/// The insertion point (O1): where the planes that define the family's origin cross; none while that is no number.
pub fn origin(f: &Family) -> Option<P3> {
    Some(f.origin()).filter(|o| o.iter().all(|v| v.is_finite()))
}
