//! A selected form's shape handles in {3D} (egui's `editor/handles3d.rs`), as in a plan or an elevation. With one extrusion selected, an arrow
//! at the middle of each edge of its profile at mid-depth, pointing out of the solid, and one on its End and its Start at the profile's
//! middle, pointing out along the plane's normal; with a Blend, its base's edges at its base and its First and Second End. A drag moves that
//! side or end along the arrow, the pointer read along the arrow as the view was when the button went down; nothing is written until the
//! button is up. A greyed handle refuses the drag saying why, and the view does not turn.
//!
//! An arrow the view sees end-on (its way within about 75 degrees of the way the view looks) can't be dragged along: it is not drawn, as a
//! plan draws no handle on a side it sees flat. Revolves, sweeps and swept blends have no handles in any view.

use std::collections::BTreeMap;

use bimcraft_core::family::forms::FormKind;
use bimcraft_core::family::handles as hs;
use bimcraft_core::family::sketch::{FormCurve, FormLine};
use bimcraft_core::family::{Expr, Family, Val};
use bimcraft_core::geom::P2;
use bimcraft_core::view3d::Camera;

use super::params::{Drive, Target, drive};
use super::reader;
use super::shape::ShapeHandle;
use crate::family::dims::geom::{V, v};

/// How near a handle, in points, a press takes it.
pub const REACH: f32 = 10.0;
/// How long an arrow is on screen, in points.
pub const ARROW: f32 = 11.0;
/// The least an arrow's way may show on screen, against a way across the view: less, and the view sees it end-on.
const SEEN: f32 = 0.25;

/// What a handle in {3D} drags: a side of the profile, or the End (true) or the Start.
#[derive(Clone, Debug, PartialEq)]
pub enum Grab {
    Edge(ShapeHandle),
    End(bool),
}

/// A handle in {3D}: where it is in the family's axes, the way it points (and drags) there, what it drags, and why it can't be dragged, if
/// it can't (it is drawn greyed).
#[derive(Clone, Debug, PartialEq)]
pub struct Handle3d {
    pub at: [f64; 3],
    pub way: [f64; 3],
    pub grab: Grab,
    pub blocked: Option<String>,
    /// The parameters its drag goes through, where its place is theirs.
    pub param: Option<Vec<String>>,
}

fn add(a: [f64; 3], b: [f64; 3], k: f64) -> [f64; 3] {
    [a[0] + b[0] * k, a[1] + b[1] * k, a[2] + b[2] * k]
}

/// The middle of `lines`' points (their starts, a circle's centre), read by `num`.
fn middle(lines: &[FormLine], num: &mut dyn FnMut(&Expr) -> Result<f64, String>) -> Option<P2> {
    let pts: Vec<P2> = lines
        .iter()
        .filter(|l| !l.axis)
        .map(|l| match &l.curve {
            FormCurve::Line { start, .. } => Some(P2(num(&start[0]).ok()?, num(&start[1]).ok()?)),
            FormCurve::Circle { centre, .. } => Some(P2(num(&centre[0]).ok()?, num(&centre[1]).ok()?)),
            _ => l.curve(&mut |e| num(e)).ok().map(|c| c.start()),
        })
        .collect::<Option<_>>()?;
    (!pts.is_empty()).then(|| bimcraft_core::geom::centroid(&pts))
}

/// Form `i`'s (an extrusion's or a Blend's) handles in {3D}, as the type `ty` flexes it (`values` its values): none for another kind.
pub fn handles_3d(drawn: &Family, ty: &str, values: &BTreeMap<String, Val>, i: usize) -> Vec<Handle3d> {
    let Some(form) = drawn.forms.get(i) else { return Vec::new() };
    let kind = form.kind();
    if !matches!(kind, FormKind::Extrusion | FormKind::Blend) || !form.mesh.is_empty() {
        return Vec::new();
    }
    let shown = drawn.flexed(values).map(std::borrow::Cow::into_owned).unwrap_or_else(|_| drawn.clone());
    let flexed = if form.guid.is_nil() { shown.forms.get(i) } else { shown.forms.iter().find(|f| f.guid == form.guid) };
    let Some(flexed) = flexed else { return Vec::new() };
    let Ok(frame) = shown.frame(&flexed.host) else { return Vec::new() };
    let mut num = reader(values);
    let (Ok(from), Ok(to)) = (num(&flexed.from), num(&flexed.to)) else { return Vec::new() };
    let mut out = Vec::new();
    // Tied to a parameter, a drag goes through it; a lock or EQ holding it, no handle.
    let drive_of = |target| match drive(drawn, ty, i, target) {
        Drive::Free => Some((None, None)),
        Drive::Param(names) => Some((None, Some(names))),
        Drive::Refused(why) => Some((Some(why), None)),
        Drive::Hidden => None,
    };
    // The sides: an extrusion's at mid-depth, a Blend's base's at its base.
    let depth = if kind == FormKind::Extrusion { (from + to) / 2.0 } else { from };
    for h in hs::edge_handles(&flexed.sketch, &mut num) {
        let way: [f64; 3] = std::array::from_fn(|k| frame.x[k] * h.out.0 + frame.y[k] * h.out.1);
        let Some((blocked, param)) = drive_of(Target::Edge(h.side(), h.out)) else { continue };
        let at = frame.point(h.at, depth);
        let edge = ShapeHandle { at: h.at, way, side: h.side(), out: h.out, blocked: blocked.clone(), param: param.clone() };
        out.push(Handle3d { at, way, grab: Grab::Edge(edge), blocked, param });
    }
    // The End and the Start, at the middle of the profile there (a Blend's top at its End).
    let base = middle(&flexed.sketch, &mut num);
    let top = if flexed.top.is_empty() { base } else { middle(&flexed.top, &mut num) };
    for (end, at, mid) in [(false, from, base), (true, to, top)] {
        let Some(mid) = mid else { continue };
        let Some((blocked, param)) = drive_of(Target::End(end)) else { continue };
        let k = if end { 1.0 } else { -1.0 };
        out.push(Handle3d { at: frame.point(mid, at), way: frame.z.map(|z| z * k), grab: Grab::End(end), blocked, param });
    }
    out
}

/// The handles in {3D} where `project` shows them (through `cam`), with the way each points on screen for a millimetre along it; those
/// the view sees end-on, or on a face turned away from it, left out.
pub fn on_screen(handles: Vec<Handle3d>, project: &dyn Fn([f64; 3]) -> Option<V>, cam: &Camera) -> Vec<(V, V, Handle3d)> {
    // A millimetre, as the view is scaled: what a way across the view shows as.
    let k = 40.0 / cam.scale.max(1e-9);
    handles
        .into_iter()
        .filter_map(|h| {
            // Its face turned away: the way out goes further from the eye (the projection's depth grows toward it).
            let depth = |q: [f64; 3]| cam.project(q).2;
            if depth(add(h.at, h.way, k)) < depth(h.at) {
                return None;
            }
            let at = project(h.at)?;
            let along = project(add(h.at, h.way, k))? - at;
            // Across: the longer of two ways square to the arrow, as the view shows them.
            let across = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]
                .into_iter()
                .map(|a: [f64; 3]| {
                    let d = a[0] * h.way[0] + a[1] * h.way[1] + a[2] * h.way[2];
                    add(a, h.way, -d)
                })
                .filter_map(|a| {
                    let n = (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt();
                    (n > 1e-6).then(|| project(add(h.at, a, k / n)).map(|p| (p - at).length()))?
                })
                .fold(0.0_f32, f32::max);
            let per_mm = v(along.x / k as f32, along.y / k as f32);
            (along.length() > SEEN * across && along.length() > 1e-3).then_some((at, per_mm, h))
        })
        .collect()
}
