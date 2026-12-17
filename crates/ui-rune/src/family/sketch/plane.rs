//! Where a sketch's plane is on screen (egui's `on_plane`, `in_view`, `flat`, `edge_on` and `part_frame`, `editor/sketch.rs`): the plane a
//! part of the form is drawn on, the point of it a pixel of a plan, an elevation or {3D} shows, and where a point of it is drawn. All of it
//! is arithmetic on the core's `Frame` and `Staged`, so the clicks are tested without a window.

use std::collections::BTreeMap;

use bimcraft_core::family::forms::{self, FormKind};
use bimcraft_core::family::sketch as fs;
use bimcraft_core::family::views::{Side, Staged, Which};
use bimcraft_core::family::{CENTER_FRONT_BACK, CENTER_LEFT_RIGHT, Expr, Family, Frame, PlaneRef, REF_LEVEL, Val};
use bimcraft_core::geom::P2;
use bimcraft_core::view3d::Camera;

use super::form::{FormSketch, Part, REACH, text_expr};
use crate::family::scene::worth;
use crate::family::views::Made;

fn dot3(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// The plane a view draws on until another is Set, as Revit's: Ref. Level in plan and in {3D} (none), the Center plane an elevation
/// faces.
pub fn default_plane(which: Option<Which>) -> PlaneRef {
    match which {
        None | Some(Which::Plan | Which::Ceiling) => PlaneRef::Plane(REF_LEVEL),
        Some(Which::Elevation(Side::Front | Side::Back)) => PlaneRef::Plane(CENTER_FRONT_BACK),
        Some(Which::Elevation(Side::Left | Side::Right)) => PlaneRef::Plane(CENTER_LEFT_RIGHT),
    }
}

/// The way view `which` looks.
pub fn looking(which: Which) -> [f64; 3] {
    match which {
        Which::Plan => [0.0, 0.0, -1.0],
        Which::Ceiling => [0.0, 0.0, 1.0],
        Which::Elevation(side) => {
            let l = side.looking();
            [l.0, l.1, 0.0]
        }
    }
}

/// Whether view `which` sees plane `f` flat: its normal along the way the view looks (`Which::faces`).
pub fn flat(which: Which, f: &Frame) -> bool {
    which.faces(f.z)
}

/// Whether view `which` sees plane `f` edge-on: its normal square to the way the view looks.
pub fn edge_on(which: Which, f: &Frame) -> bool {
    dot3(looking(which), f.z).abs() < 1e-6
}

/// The point of plane `f`, in its own axes, that point `q` of view `which` shows: the view's point taken along the way it looks onto
/// the plane. None where the view sees the plane edge-on.
pub fn on_plane(st: &Staged, which: Which, f: &Frame, q: P2) -> Option<P2> {
    let p = st.from_view(which, q);
    let d = looking(which);
    let facing = dot3(d, f.z);
    if facing.abs() < 1e-9 {
        return None;
    }
    let t = dot3(std::array::from_fn(|i| f.origin[i] - p[i]), f.z) / facing;
    let p: [f64; 3] = std::array::from_fn(|i| p[i] + d[i] * t - f.origin[i]);
    let q = P2(dot3(p, f.x), dot3(p, f.y));
    q.is_finite().then_some(q)
}

/// Where point `h` of plane `f` (its own axes) shows in view `which`, in the view's millimetres.
pub fn in_view(st: &Staged, which: Which, f: &Frame, h: P2) -> P2 {
    st.to_view(which, f.point(h, 0.0))
}

/// The point of plane `f` that canvas point `px` of the view made shows: none where the view does not see the plane flat.
pub fn on_made(made: &Made, f: &Frame, px: (f32, f32)) -> Option<P2> {
    if !flat(made.which, f) || !px.0.is_finite() || !px.1.is_finite() {
        return None;
    }
    on_plane(&made.staged, made.which, f, made.lines.view.mm(px))
}

/// Where point `h` of plane `f` is on the canvas of the view made.
pub fn in_made(made: &Made, f: &Frame, h: P2) -> (f32, f32) {
    made.lines.view.px(in_view(&made.staged, made.which, f, h))
}

/// How far a click reaches in the view made, in the plane's millimetres.
pub fn reach_made(made: &Made) -> f64 {
    f64::from(REACH) / made.lines.view.scale.max(1e-9)
}

/// The point of plane `f` that canvas point `px` of {3D} shows, taken through the camera the picture was made with.
pub fn on_3d(cam: &Camera, f: &Frame, px: (f32, f32)) -> Option<P2> {
    let q = cam.on((f64::from(px.0), f64::from(px.1)), f.origin, f.z)?;
    let p = f.local(q).0;
    p.is_finite().then_some(p)
}

/// Where point `h` of plane `f` is on the canvas of {3D}.
pub fn in_3d(cam: &Camera, f: &Frame, h: P2) -> Option<(f32, f32)> {
    let (x, y, _) = cam.project(f.point(h, 0.0));
    (x.is_finite() && y.is_finite()).then_some((x as f32, y as f32))
}

/// How far a few points reach on the plane in {3D}, about canvas point `px`.
pub fn reach_3d(cam: &Camera, f: &Frame, px: (f32, f32)) -> f64 {
    let here = on_3d(cam, f, px);
    let there = on_3d(cam, f, (px.0 + REACH, px.1));
    match (here, there) {
        (Some(a), Some(b)) if a.dist(b).is_finite() && a.dist(b) > 0.0 => a.dist(b),
        _ => 10.0,
    }
}

impl FormSketch {
    /// The path (a sweep's sketch) as drawn, chained, its numbers as they are.
    pub fn path(&self) -> Result<forms::Path, String> {
        let lines = fs::lines_of(self.part_lines(Part::Main));
        forms::path(&lines, &mut |e| match e {
            Expr::Number(x) => Ok(*x),
            Expr::Formula(f) => Err(f.clone()),
        })
    }

    /// The frame part `p` is drawn on: the host's; a Blend's top's, at its Second End; a sweep's profile plane, square to its path where
    /// it is shown. None where it has no plane yet (a profile of a path that does not chain).
    pub fn part_frame(&self, family: &Family, values: &BTreeMap<String, Val>, p: Part) -> Option<Frame> {
        let host = family.frame(&self.host).ok()?;
        match p {
            Part::Main => Some(host),
            Part::Top => {
                let to = worth(&text_expr(&self.to), values)?;
                Some(Frame { origin: std::array::from_fn(|k| host.origin[k] + host.z[k] * to), ..host })
            }
            Part::Profile | Part::End => {
                let path = self.path().ok()?;
                let (at, way) = match (self.kind, p) {
                    (FormKind::SweptBlend, Part::End) => (*path.points.last()?, path.end_way),
                    (FormKind::SweptBlend, _) => {
                        let (a, b) = (*path.points.first()?, *path.points.get(1)?);
                        (a, (b - a).unit())
                    }
                    _ => (path.at, path.way),
                };
                Some(forms::profile_frame(&host, at, way))
            }
        }
    }

    /// The frame of the plane being sketched on.
    pub fn frame(&self, family: &Family, values: &BTreeMap<String, Val>) -> Option<Frame> {
        self.part_frame(family, values, self.part)
    }

    /// The lines of the parts not on screen, each as polylines on its own plane: drawn grey under the one being sketched.
    pub fn other_parts(&self, family: &Family, values: &BTreeMap<String, Val>) -> Vec<(Frame, Vec<Vec<P2>>)> {
        let mut out = Vec::new();
        for p in Part::ALL {
            if p == self.part || self.parts[p as usize].is_empty() {
                continue;
            }
            if let Some(f) = self.part_frame(family, values, p) {
                out.push((f, self.parts[p as usize].iter().map(|l| l.curve.points()).collect()));
            }
        }
        out
    }
}
