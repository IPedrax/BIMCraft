//! What each edit of the modelling view does to a `Definition` (egui's `adaptive_view.rs` helpers), pure: whether a point can be dragged,
//! the points and the lines a selection holds, Make Adaptive's toggle, the centre Rotate turns about, and the list of work planes
//! Placement Plane offers. The edits themselves are the core's (`adaptive/edit.rs`); these only choose which one a button runs.

use bimcraft_core::adaptive::{Definition, Evaluated, Evaluation, Host, Operation, Plane, PointType, WorkPlane};
use bimcraft_core::family::Planes;
use bimcraft_core::view3d::P3;

use crate::lang::tf;

/// Whether node `id` is a point a drag can move: not one that rides on a face, an edge or a vertex of a form.
pub fn movable(d: &Definition, id: &str) -> bool {
    d.nodes.iter().any(|n| {
        n.id == id && matches!(&n.operation, Operation::Point { host, .. } if !matches!(host, Host::Face { .. } | Host::Edge { .. } | Host::Vertex { .. }))
    })
}

/// The points and the lines `selection` holds, as `r` evaluates them, each in the order selected.
pub fn selected(r: &Evaluation, selection: &[String]) -> (Vec<String>, Vec<String>) {
    let points = selection.iter().filter(|id| r.origin(id).is_some()).cloned().collect();
    let lines = selection.iter().filter(|id| matches!(r.values.get(id.as_str()), Some(Evaluated::Curve { .. }))).cloned().collect();
    (points, lines)
}

/// Make Adaptive, a toggle as Revit's: points all adaptive already go back to reference points; otherwise the others are made adaptive,
/// numbered in the order they were selected. The points the core takes are changed; when it takes none (a hosted point can't be adaptive)
/// the edit is refused in its words.
pub fn make_adaptive(d: &mut Definition, points: &[String]) -> Result<(), String> {
    let all = points.iter().all(|id| matches!(d.point_type(id), Some(PointType::Placement | PointType::ShapeHandle)));
    let mut refused = Vec::new();
    for id in points {
        let done = if all { d.make_reference(id) } else { d.make_adaptive(id).map(|_| ()) };
        if let Err(why) = done {
            refused.push(why);
        }
    }
    match refused.first() {
        Some(why) if refused.len() == points.len() => Err(why.clone()),
        _ => Ok(()),
    }
}

/// Where the points of what is selected are, on average: the centre Rotate turns about. None with nothing that has a place.
pub fn selection_centre(r: &Evaluation, selection: &[String]) -> Option<P3> {
    let mut points: Vec<P3> = Vec::new();
    for id in selection {
        match r.values.get(id.as_str()) {
            Some(Evaluated::Point { frame }) => points.push(frame.origin),
            Some(Evaluated::Curve { curve }) => points.extend(curve.samples()),
            Some(Evaluated::Form { mesh, .. }) => points.extend(mesh.vertices.iter().copied()),
            None => {}
        }
    }
    (!points.is_empty()).then(|| {
        let n = points.len() as f64;
        std::array::from_fn(|i| points.iter().map(|p| p[i]).sum::<f64>() / n)
    })
}

/// The work planes a family offers, as Placement Plane lists them (English, which the window translates): the family's planes (its datums,
/// its named planes, its reference lines' faces: `Planes::listed`), then each point's three planes.
pub fn work_planes(d: &Definition, planes: Planes) -> Vec<(WorkPlane, String)> {
    let mut out: Vec<(WorkPlane, String)> = planes.listed().into_iter().map(|(r, label)| (WorkPlane::Plane(r), label)).collect();
    for n in d.nodes.iter().filter(|n| matches!(n.operation, Operation::Point { .. })) {
        for (plane, name) in [(Plane::Xy, "XY"), (Plane::Xz, "XZ"), (Plane::Yz, "YZ")] {
            let label = tf("{} : {} plane", &[if n.name.is_empty() { &n.id } else { &n.name }, name]);
            out.push((WorkPlane::Point { point: n.id.clone(), plane }, label));
        }
    }
    out
}
