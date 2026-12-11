//! The modelling view's state and what a press, a drag and a click do in it (egui's `adaptive_view.rs`, `show`), with no window: the tool
//! in hand, what is selected (the ids of the definition's nodes), where the work plane is, the camera, and the press now held. Every
//! method takes the definition and its evaluation it works on, and changes the definition it is given: the app commits that as one
//! `family {adaptive}` command (`app/family/adaptive.rs`), so a drag can move a working copy and commit on release.

use bimcraft_core::adaptive::{Definition, Evaluation, Frame, Picked, WorkPlane, gizmo_end};
use bimcraft_core::family::Planes;
use bimcraft_core::geom::P2;
use bimcraft_core::view3d::{Camera, P3};

use super::edits::{movable, selection_centre};
use super::geometry::{ARROW, PLANE_REACH, fit, room};
use crate::app::CLICK;
use crate::family::select::Pt;
use crate::select::Rubber;

/// Degrees the view turns for a point of the pointer's travel, as the 3D view's.
const TURN: f64 = 0.4;
/// How near, points, a press must be to an arrow of the gizmo to take it, and the part of an arrow from its base that is the point's own.
const GRAB: f32 = 6.0;
const BASE: f32 = 0.25;

/// The tool the view's clicks are for.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Draw {
    #[default]
    Modify,
    Point,
    /// Line, and the points of the chain drawn so far.
    Line(Vec<String>),
    /// Move, or with `copy` Copy, of the selection: where it moves from, once clicked.
    Move {
        from: Option<P3>,
        copy: bool,
    },
    /// Rotate of the selection about `centre`, square to the work plane: where the angle starts, once clicked.
    Rotate {
        centre: P3,
        start: Option<P3>,
    },
}

/// What the press now held would do, once it has travelled past a click.
#[derive(Clone, Debug, PartialEq)]
pub enum Drag {
    /// A point dragged parallel to the work plane, through its original position, in the plane's axes: which, where it began.
    Plane(String, P3, Frame),
    /// A point dragged along a gizmo arrow: which point, which arrow (0 x, 1 y, 2 z), where the press began and where the point was then.
    Axis(String, usize, Pt, P3),
    /// A selection box, left to right a window and right to left a crossing.
    Box,
}

/// What the press that ended was.
#[derive(Clone, Debug, PartialEq)]
pub enum Ended {
    /// It hardly moved: a click.
    Click,
    /// A box was dragged out (none when the pointer never gave its far corner).
    Box(Option<Rubber>),
    /// A point was dragged: its working copy is what to commit.
    Point,
    /// The camera was turned or panned.
    Camera,
}

/// A press that moves the camera: the camera as it was, where the pointer was, and whether it turns the view (else it pans).
#[derive(Clone, Copy, Debug)]
struct Grab {
    camera: Camera,
    at: Pt,
    orbit: bool,
}

/// The modelling view between events.
pub struct Modeller {
    /// Where the view looks from; none until the first evaluation frames the family.
    pub camera: Option<Camera>,
    /// The camera is still the one that framed the family: a canvas that changes size frames it again, a zoom or a turn keeps what it did.
    pub fitted: bool,
    /// The canvas's size, points.
    pub size: Pt,
    pub tool: Draw,
    /// The ids of the nodes selected, in the order they were selected (Make Adaptive numbers by it).
    pub selection: Vec<String>,
    /// The solid or void Create Form makes: its depth, mm.
    pub depth: f64,
    /// Where Point Element and Line draw: Revit's Placement Plane, Ref. Level to begin with.
    pub work_plane: WorkPlane,
    /// Work Plane > Set: the next click picks the plane under it.
    pub picking_plane: bool,
    /// Work Plane > Show: the work plane drawn, tinted, with a grid on it.
    pub show_work_plane: bool,
    /// The pointer over the canvas, and whether Shift is held.
    pub cursor: Option<Pt>,
    pub shift: bool,
    /// What a click at the pointer would take, and the plane it would pick.
    pub hovered: Option<Picked>,
    pub lit: Option<WorkPlane>,
    /// What the press held would do, the box it is sizing, and whether it has travelled past a click.
    pub drag: Option<Drag>,
    pub rubber: Option<Rubber>,
    pub moved: bool,
    grab: Option<Grab>,
}

impl Default for Modeller {
    fn default() -> Modeller {
        Modeller {
            camera: None,
            fitted: false,
            size: (900.0, 640.0),
            tool: Draw::Modify,
            selection: Vec::new(),
            depth: 300.0,
            work_plane: WorkPlane::default(),
            picking_plane: false,
            show_work_plane: false,
            cursor: None,
            shift: false,
            hovered: None,
            lit: None,
            drag: None,
            rubber: None,
            moved: false,
            grab: None,
        }
    }
}

fn px(p: Pt) -> (f64, f64) {
    (f64::from(p.0), f64::from(p.1))
}

fn finite(p: Pt) -> bool {
    p.0.is_finite() && p.1.is_finite()
}

/// Where model point `p` shows through `cam`, and how near it is (larger is nearer); none for a point that is no number.
pub fn screen_of(cam: &Camera, p: P3) -> Option<(f64, f64, f64)> {
    let (x, y, z) = cam.project(p);
    (x.is_finite() && y.is_finite()).then_some((x, y, z))
}

/// Where model point `p` shows through `cam`, in points of the canvas.
pub fn shown_at(cam: &Camera, p: P3) -> Option<Pt> {
    screen_of(cam, p).map(|(x, y, _)| (x as f32, y as f32))
}

/// Whether a camera can be kept: every number finite, a scale above nothing.
fn sound(c: &Camera) -> bool {
    c.azimuth.is_finite() && c.elevation.is_finite() && c.scale.is_finite() && c.scale > 0.0 && c.target.iter().all(|v| v.is_finite())
}

/// Which arrow of the gizmo at `o` a press at `press` takes, if any: within [`GRAB`] of an arrow, past its base.
pub fn arrow_at(cam: &Camera, o: P3, press: Pt) -> Option<usize> {
    let base = shown_at(cam, o)?;
    (0..3).find(|k| {
        let Some(end) = shown_at(cam, gizmo_end(o, *k, ARROW / cam.scale.max(1e-9))) else { return false };
        let (abx, aby) = (end.0 - base.0, end.1 - base.1);
        let len2 = (abx * abx + aby * aby).max(1e-6);
        let f = (((press.0 - base.0) * abx + (press.1 - base.1) * aby) / len2).clamp(0.0, 1.0);
        let (cx, cy) = (base.0 + abx * f, base.1 + aby * f);
        f > BASE && (cx - press.0).hypot(cy - press.1) <= GRAB
    })
}

/// The work plane under the pointer at `at`, as Placement Plane's Pick takes it: a point's plane first, else one of the family's.
fn plane_at(cam: &Camera, r: &Evaluation, planes: Planes, at: Pt) -> Option<WorkPlane> {
    let half = PLANE_REACH / cam.scale.max(1e-9);
    r.pick_plane(planes, &|o, n| cam.on(px(at), o, n), &|p| cam.project(p).2, half, room(r))
}

/// A constrained drawing or move point in the active work plane's own axes: with Shift, the step from the last point (a line's, Move's
/// first click) kept along the work plane's x or y. Move keeps the first pick's height; new line points lie on the work plane, as
/// `add_point_on` places them.
pub fn orthogonal_cursor(p: P3, m: &Modeller, r: &Evaluation, planes: Planes, shift: bool) -> Option<P3> {
    if !shift {
        return None;
    }
    let from = match &m.tool {
        Draw::Move { from: Some(from), .. } => *from,
        Draw::Line(chain) => r.origin(chain.last()?)?,
        _ => return None,
    };
    let frame = m.work_plane.frame(r, planes)?;
    let (from, to) = (frame.inverse_point(from), frame.inverse_point(p));
    let (to, _) = bimcraft_core::snap::orthogonal_step(P2(from[0], from[1]), P2(to[0], to[1]));
    let height = if matches!(m.tool, Draw::Line(_)) { 0.0 } else { from[2] };
    Some(frame.point([to.0, to.1, height]))
}

fn point_on_constraint(p: P3, constrained: P3) -> bool {
    (0..3).all(|i| (p[i] - constrained[i]).abs() < 1e-6)
}

/// Point `id` of `d` moved to `to` as `r` has it; false, and `d` as it was, when the core refuses or nothing moved.
fn move_point(d: &mut Definition, r: &Evaluation, id: &str, to: P3) -> bool {
    let before = d.clone();
    if d.move_point(id, r, to).is_err() {
        *d = before;
        return false;
    }
    *d != before
}

/// A click of Move, Copy or Rotate at `p`: the first sets where it moves from (or where the angle starts), the second does it (Rotate about
/// the work plane's normal `normal`, to the whole degree), and the tool goes back to Modify, as Revit's.
fn transform_click(d: &mut Definition, m: &mut Modeller, r: &Evaluation, p: P3, normal: P3) -> Result<(), String> {
    let sub = |a: P3, b: P3| [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    let dot = |a: P3, b: P3| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let cross = |a: P3, b: P3| [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
    let selection = m.selection.clone();
    let before = d.clone();
    let done = match &mut m.tool {
        Draw::Move { from: from @ None, .. } | Draw::Rotate { start: from @ None, .. } => {
            *from = Some(p);
            return Ok(());
        }
        Draw::Move { from: Some(from), copy } => {
            let by = sub(p, *from);
            if *copy { d.copy_elements(&selection, by, r).map(Some) } else { d.move_elements(&selection, by, r).map(|_| None) }
        }
        Draw::Rotate { centre, start: Some(start) } => {
            let flat = |v: P3| sub(v, [normal[0] * dot(v, normal), normal[1] * dot(v, normal), normal[2] * dot(v, normal)]);
            let (u, v) = (flat(sub(*start, *centre)), flat(sub(p, *centre)));
            let degrees = dot(cross(u, v), normal).atan2(dot(u, v)).to_degrees().round();
            d.rotate_elements(&selection, *centre, normal, degrees, r).map(|_| None)
        }
        _ => return Ok(()),
    };
    match done {
        Ok(made) => {
            // The copies of what was selected are selected after.
            if let Some(made) = made {
                m.selection = made.into_iter().filter(|id| d.nodes.iter().any(|n| &n.id == id)).collect();
            }
            m.tool = Draw::Modify;
            Ok(())
        }
        Err(e) => {
            *d = before;
            m.tool = Draw::Modify;
            Err(e)
        }
    }
}

impl Modeller {
    /// The camera the view is looked through for evaluation `r`: its own, at the canvas's size, else the one that frames the family.
    pub fn cam(&self, r: &Evaluation) -> Camera {
        match self.camera {
            Some(c) => Camera { width: self.size.0.max(1.0) as u32, height: self.size.1.max(1.0) as u32, ..c },
            None => fit(r, self.size.0, self.size.1),
        }
    }

    /// The canvas has laid out at `w` x `h` points: true when that changed the size.
    pub fn resize(&mut self, w: f32, h: f32) -> bool {
        if !(w.is_finite() && h.is_finite()) || w < 2.0 || h < 2.0 {
            return false;
        }
        let (w, h) = (w.min(16384.0), h.min(16384.0));
        if (w - self.size.0).abs() < 0.5 && (h - self.size.1).abs() < 0.5 {
            return false;
        }
        self.size = (w, h);
        if self.fitted {
            self.camera = None;
        } else if let Some(c) = &mut self.camera {
            c.width = w as u32;
            c.height = h as u32;
        }
        true
    }

    /// Zoom to Fit: the camera frames the family again, from Revit's default orientation, when the view is next made.
    pub fn reframe(&mut self) {
        self.camera = None;
    }

    /// The tool in hand is `tool`; a plane being picked is given up.
    pub fn set_tool(&mut self, tool: Draw) {
        self.tool = tool;
        self.picking_plane = false;
    }

    /// Rotate in hand, turning about the centre of what is selected; false when nothing selected has a place.
    pub fn start_rotate(&mut self, r: &Evaluation) -> bool {
        match selection_centre(r, &self.selection) {
            Some(centre) => {
                self.set_tool(Draw::Rotate { centre, start: None });
                true
            }
            None => false,
        }
    }

    /// The wheel: closer (`factor` above 1) about the point `at`.
    pub fn zoom(&mut self, r: &Evaluation, at: Pt, factor: f64) {
        if !finite(at) || !factor.is_finite() || factor <= 0.0 {
            return;
        }
        let zoomed = self.cam(r).zoom(factor, px(at));
        if sound(&zoomed) {
            self.camera = Some(zoomed);
            self.fitted = false;
        }
    }

    /// The pointer is at `at` over the canvas (none: it left), Shift held or not: what a click there would take lights, and with Set in
    /// hand so does the plane it would pick.
    pub fn hover(&mut self, r: &Evaluation, planes: Planes, at: Option<Pt>, shift: bool) {
        self.cursor = at.filter(|p| finite(*p));
        self.shift = shift;
        let cam = self.cam(r);
        let busy = self.drag.is_some() || self.grab.is_some();
        self.hovered = self.cursor.filter(|_| !busy).and_then(|a| r.pick(&|p| screen_of(&cam, p), px(a)));
        self.lit = if self.picking_plane { self.cursor.and_then(|a| plane_at(&cam, r, planes, a)) } else { None };
    }

    /// Where the cursor shows: the point Shift constrains it to (a line's next point, Move's second click), else where the pointer is.
    pub fn aim(&self, r: &Evaluation, planes: Planes) -> Option<Pt> {
        let at = self.cursor?;
        let cam = self.cam(r);
        let constrained = self
            .work_plane
            .frame(r, planes)
            .and_then(|plane| cam.on(px(at), plane.origin, plane.z))
            .and_then(|raw| orthogonal_cursor(raw, self, r, planes, self.shift));
        constrained.and_then(|p| shown_at(&cam, p)).or(Some(at))
    }

    /// A press at `at`: what the drag that follows would do. Only Modify has a drag of its own (a gizmo arrow, a point, a box); with another
    /// tool in hand, or Shift away from a point, a drag turns the view.
    pub fn press(&mut self, d: &Definition, r: &Evaluation, planes: Planes, at: Pt, shift: bool) {
        self.cancel_press();
        if !finite(at) {
            return;
        }
        let cam = self.cam(r);
        if self.tool == Draw::Modify && !self.picking_plane {
            // The gizmo of the one point selected, if it can move: its arrows are taken before the point itself.
            let gizmo = match self.selection.as_slice() {
                [id] if movable(d, id) => r.origin(id).map(|o| (id.clone(), o)),
                _ => None,
            };
            if let Some((id, o)) = gizmo
                && let Some(k) = arrow_at(&cam, o, at)
            {
                self.drag = Some(Drag::Axis(id, k, at, o));
                return;
            }
            match r.pick(&|p| screen_of(&cam, p), px(at)) {
                Some(Picked::Point(id)) if movable(d, &id) => {
                    let start = r.origin(&id).unwrap_or_default();
                    let frame = self.work_plane.frame(r, planes).unwrap_or_default();
                    self.drag = Some(Drag::Plane(id, start, frame));
                    return;
                }
                // On empty space, as Revit's: a selection box.
                _ if !shift => {
                    self.drag = Some(Drag::Box);
                    return;
                }
                _ => {}
            }
        }
        self.grab = Some(Grab { camera: cam, at, orbit: true });
    }

    /// The press held at `from` is at `to`, once it has travelled past a click: a point is dragged (`d` is its working copy, which is
    /// changed: true), a box is sized, or the view turns. Shift keeps a point's drag along the work plane's x or y.
    pub fn drag(&mut self, d: &mut Definition, r: &Evaluation, from: Pt, to: Pt, shift: bool) -> bool {
        if !finite(from) || !finite(to) {
            return false;
        }
        let (dx, dy) = (to.0 - from.0, to.1 - from.1);
        if !self.moved && dx.hypot(dy) <= CLICK {
            return false;
        }
        self.moved = true;
        let cam = self.cam(r);
        match self.drag.clone() {
            Some(Drag::Plane(id, start, frame)) => {
                self.selection = vec![id.clone()];
                let Some(mut target) = cam.on(px(to), start, frame.z) else { return false };
                if shift {
                    let (origin, local) = (frame.inverse_point(start), frame.inverse_point(target));
                    let (q, _) = bimcraft_core::snap::orthogonal_step(P2(origin[0], origin[1]), P2(local[0], local[1]));
                    target = frame.point([q.0, q.1, origin[2]]);
                }
                move_point(d, r, &id, target)
            }
            Some(Drag::Axis(id, k, press, start)) => {
                let Some(by) = cam.along(k, start, px(press), px(to)) else { return false };
                move_point(d, r, &id, gizmo_end(start, k, by))
            }
            Some(Drag::Box) => {
                self.rubber = Some(Rubber { from, to });
                false
            }
            None => {
                self.drag_camera(dx, dy);
                false
            }
        }
    }

    /// The press is let go: what it was, with the press forgotten.
    pub fn finish(&mut self) -> Ended {
        let moved = std::mem::take(&mut self.moved);
        let drag = self.drag.take();
        let rubber = self.rubber.take();
        self.grab = None;
        match (moved, drag) {
            (false, _) => Ended::Click,
            (true, Some(Drag::Box)) => Ended::Box(rubber),
            (true, Some(_)) => Ended::Point,
            (true, None) => Ended::Camera,
        }
    }

    /// The press was cancelled: nothing it began is kept.
    pub fn cancel_press(&mut self) {
        self.moved = false;
        self.drag = None;
        self.rubber = None;
        self.grab = None;
    }

    /// A box let go selects what it takes: Ctrl adds it to the selection, Shift takes it away, else it is the selection.
    pub fn take_box(&mut self, r: &Evaluation, band: Rubber, shift: bool, ctrl: bool) {
        let cam = self.cam(r);
        let taken = r.in_box(&|p| screen_of(&cam, p), px(band.from), px(band.to));
        if ctrl {
            for id in taken {
                if !self.selection.contains(&id) {
                    self.selection.push(id);
                }
            }
        } else if shift {
            self.selection.retain(|id| !taken.contains(id));
        } else {
            self.selection = taken;
        }
    }

    /// A click at `at`, with the tool in hand: Set picks a plane; Modify selects (Ctrl or Shift adds or takes away); Point places a
    /// point on the work plane, or on a line, or snapped onto the point under it; Line takes the points of a chain (the first again
    /// closes it); Move, Copy and Rotate take their two clicks. What went wrong, when the core refused (`d` as it was then).
    pub fn click(&mut self, d: &mut Definition, r: &Evaluation, planes: Planes, at: Pt, shift: bool, ctrl: bool) -> Result<(), String> {
        if !finite(at) {
            return Ok(());
        }
        let cam = self.cam(r);
        if self.picking_plane {
            if let Some(plane) = plane_at(&cam, r, planes, at) {
                self.work_plane = plane;
                self.picking_plane = false;
            }
            return Ok(());
        }
        let mut picked = r.pick(&|p| screen_of(&cam, p), px(at));
        // Where the click falls on the work plane (Ref. Level when the one chosen has gone).
        let plane = self.work_plane.frame(r, planes).unwrap_or_default();
        let mut on_plane = cam.on(px(at), plane.origin, plane.z);
        let work_plane = self.work_plane.clone();
        // Move, Copy and Rotate take clicks on points exactly, else on the work plane.
        let raw = match &picked {
            Some(Picked::Point(id)) => r.origin(id),
            _ => on_plane,
        };
        let constrained = raw.and_then(|p| orthogonal_cursor(p, self, r, planes, shift));
        if let Some(to) = constrained {
            // A point off the constrained axis must not replace it with a diagonal snap.
            picked = picked.filter(|hit| matches!(hit, Picked::Point(id) if r.origin(id).is_some_and(|p| point_on_constraint(p, to))));
            on_plane = Some(to);
        }
        let clicked = constrained.or(raw);
        if let Draw::Move { .. } | Draw::Rotate { .. } = self.tool {
            return match clicked {
                Some(p) => transform_click(d, self, r, p, plane.z),
                None => Ok(()),
            };
        }
        let selecting = ctrl || shift;
        match &mut self.tool {
            Draw::Modify => match picked {
                Some(p) if selecting => {
                    let id = p.id().to_string();
                    match self.selection.iter().position(|s| *s == id) {
                        Some(k) => {
                            self.selection.remove(k);
                        }
                        None => self.selection.push(id),
                    }
                }
                Some(p) => self.selection = vec![p.id().to_string()],
                None => self.selection.clear(),
            },
            Draw::Point => {
                let made = match picked {
                    Some(Picked::Curve(curve, t)) => Some(d.add_hosted_point(&curve, t)),
                    // Snapped onto the point under the pointer: exactly where it falls on the work plane (on that point's own plane,
                    // on it, at no offset).
                    Some(Picked::Point(snap)) => r.origin(&snap).map(|o| d.add_point_on(&work_plane, o, r, planes)),
                    _ => on_plane.map(|p| d.add_point_on(&work_plane, p, r, planes)),
                };
                // The core's refusal is the caller's message, not a click that does nothing.
                if let Some(id) = made.transpose()? {
                    self.selection = vec![id];
                }
            }
            Draw::Line(chain) => {
                let point = match picked {
                    Some(Picked::Point(id)) => Some(id),
                    _ => on_plane.map(|p| d.add_point_on(&work_plane, p, r, planes)).transpose()?,
                };
                if let Some(id) = point {
                    let closes = chain.len() >= 3 && chain.first() == Some(&id);
                    if closes {
                        let line = d.add_chain(chain, true);
                        chain.clear();
                        self.selection = vec![line?];
                    } else if chain.last() != Some(&id) {
                        chain.push(id);
                    }
                }
            }
            Draw::Move { .. } | Draw::Rotate { .. } => {}
        }
        Ok(())
    }

    /// A press at `at` begins to move the camera: it turns the view (Shift with the middle button, as Revit's) or pans it.
    pub fn grab_camera(&mut self, r: &Evaluation, at: Pt, orbit: bool) {
        if finite(at) {
            self.grab = Some(Grab { camera: self.cam(r), at, orbit });
        }
    }

    /// The pointer has travelled `dx`, `dy` points since the press: the camera as it was, turned or panned by that.
    pub fn drag_camera(&mut self, dx: f32, dy: f32) {
        let Some(g) = self.grab else { return };
        if !(dx.is_finite() && dy.is_finite()) {
            return;
        }
        let (dx, dy) = (f64::from(dx), f64::from(dy));
        let moved = if g.orbit {
            g.camera.orbit(-dx * TURN, dy * TURN)
        } else {
            let from = px(g.at);
            g.camera.pan(from, (from.0 + dx, from.1 + dy))
        };
        if sound(&moved) {
            self.camera = Some(moved);
            self.fitted = false;
        }
    }

    /// The press that moved the camera is let go.
    pub fn let_go(&mut self) {
        self.grab = None;
    }

    /// Create Form: a solid, or with `void` a void, of the `lines` (closed profiles) selected, `depth` deep; it is selected after. What went
    /// wrong, if it did (`d` as it was).
    pub fn create_form(&mut self, d: &mut Definition, lines: &[String], void: bool) -> Result<(), String> {
        let before = d.clone();
        let id = d.create_form(lines, self.depth, void).inspect_err(|_| *d = before)?;
        self.selection = vec![id];
        Ok(())
    }

    /// Delete: what is selected, with what depends on it. False when nothing was selected.
    pub fn delete(&mut self, d: &mut Definition) -> bool {
        if self.selection.is_empty() {
            return false;
        }
        d.remove(&self.selection);
        self.selection.clear();
        true
    }

    /// Enter: a chain of two or more points ends as an open line. False when there is no such chain.
    pub fn enter(&mut self, d: &mut Definition) -> bool {
        let Draw::Line(chain) = &mut self.tool else { return false };
        if chain.len() < 2 {
            return false;
        }
        let line = d.add_chain(chain, false);
        chain.clear();
        if let Ok(line) = line {
            self.selection = vec![line];
        }
        true
    }

    /// Escape: a plane being picked is given up; a chain of two or more points ends open; any other tool goes back to Modify; and in
    /// Modify the selection goes. False when there was nothing to do.
    pub fn escape(&mut self, d: &mut Definition) -> bool {
        if self.picking_plane {
            self.picking_plane = false;
            return true;
        }
        if self.enter(d) {
            return true;
        }
        if self.tool != Draw::Modify {
            self.tool = Draw::Modify;
            return true;
        }
        let had = !self.selection.is_empty();
        self.selection.clear();
        had
    }

    /// What the tool in hand asks for, in English as the status bar says it (`lang::t` translates it).
    pub fn prompt(&self) -> &'static str {
        if self.picking_plane {
            return "Pick a plane: one of a point's planes, the level or a reference plane; Escape gives up.";
        }
        match &self.tool {
            Draw::Modify => {
                "Click to select, Ctrl adds; drag a box to select (left to right what is inside it, right to left what it touches); drag a point or a gizmo arrow to move it; Shift and the middle button orbit."
            }
            Draw::Point => "Click on the work plane for a reference point, on a line for a point hosted on it.",
            Draw::Line(chain) if chain.is_empty() => "Click points or the work plane; click the first point again to close the profile.",
            Draw::Line(_) => "Click the next point; the first again closes the profile; Enter or Escape finishes it open.",
            Draw::Move { from: None, copy: false } => "Move: click the point to move from.",
            Draw::Move { from: None, copy: true } => "Copy: click the point to copy from.",
            Draw::Move { .. } => "Click where it goes.",
            Draw::Rotate { start: None, .. } => "Rotate: click where the angle starts, about the centre shown.",
            Draw::Rotate { .. } => "Click where the angle ends.",
        }
    }
}
