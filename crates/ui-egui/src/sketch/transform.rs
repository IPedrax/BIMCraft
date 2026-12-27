//! Move, Copy, Rotate and Mirror on the lines picked in a sketch, in a plan and in the 3D view, as Revit's sketch mode has
//! them: the element tools (`Tool::Move`, `Tool::Copy`, `Tool::Rotate`, `Tool::Mirror`) take the sketch's picked lines
//! while one is sketched, by the same clicks, previews, Options Bar and shortcuts. Each finished operation is one step of
//! the sketch's own undo (`Sketch::track` sees one change in the frame); the model is untouched until Finish Edit Mode. A
//! line Pick Walls placed and moved off its wall's face is an ordinary line after (`Sketch::forget_moved_picks`).

use std::collections::BTreeSet;

use bimcraft_core::geom::P2;
use bimcraft_core::model::{Id, Model, TOL};
use bimcraft_core::sketch::SketchLine;
use egui::{Painter, Pos2, Shape, Stroke};

use super::Sketch;
use crate::lang::t;
use crate::style::canvas_pal;
use crate::{BimApp, Status, Tool};

/// Whether `tool` is one that takes the lines picked in a sketch.
pub(crate) fn transforms(tool: &Tool) -> bool {
    matches!(tool, Tool::Move(_) | Tool::Copy(_) | Tool::Rotate { .. } | Tool::Mirror { .. })
}

/// A point turned `degrees` counter-clockwise about `centre`.
fn turned(centre: P2, degrees: f64) -> impl Fn(P2) -> P2 {
    let (s, c) = degrees.to_radians().sin_cos();
    move |q: P2| {
        let v = q - centre;
        P2(centre.0 + v.0 * c - v.1 * s, centre.1 + v.0 * s + v.1 * c)
    }
}

/// A point mirrored across the line through `a` and `b`; none for an axis of no length.
fn mirrored(a: P2, b: P2) -> Option<impl Fn(P2) -> P2> {
    let d = b - a;
    let len = d.length();
    if len <= TOL || !len.is_finite() {
        return None;
    }
    let u = d * (1.0 / len);
    Some(move |q: P2| {
        let v = q - a;
        a + u * (2.0 * v.dot(u)) - v
    })
}

impl Sketch {
    /// The middle of the box round the lines picked: where Rotate turns them about until told otherwise.
    pub(crate) fn picked_middle(&self) -> Option<P2> {
        let pts: Vec<P2> = self.picked.iter().filter_map(|i| self.lines.get(*i)).flat_map(|l| l.points()).collect();
        let first = *pts.first()?;
        let (lo, hi) = pts.iter().fold((first, first), |(lo, hi), p| (P2(lo.0.min(p.0), lo.1.min(p.1)), P2(hi.0.max(p.0), hi.1.max(p.1))));
        Some(P2((lo.0 + hi.0) / 2.0, (lo.1 + hi.1) / 2.0))
    }

    /// The lines picked taken by `f` (an arc, a circle, an ellipse or a spline as a curve: `Curve::map` turns an arc's
    /// bulge round where `f` mirrors); with `copy`, copies of them taken there instead, new lines picked in their place. True
    /// when there was something picked to take.
    pub(crate) fn transform_picked(&mut self, f: &dyn Fn(P2) -> P2, copy: bool) -> bool {
        let picked: Vec<usize> = self.picked.iter().copied().collect();
        if picked.is_empty() {
            return false;
        }
        if copy {
            let mut made = BTreeSet::new();
            for i in picked {
                let Some(l) = self.lines.get(i).cloned() else { continue };
                let curve = l.curve.map(f);
                if curve.check("").is_err() {
                    continue;
                }
                // A new line: its id and GUID come at Finish, as a line drawn does.
                self.lines.push(SketchLine { id: 0, guid: Default::default(), curve, ..l });
                made.insert(self.lines.len() - 1);
            }
            self.picked = made;
        } else {
            for i in picked {
                if let Some(l) = self.lines.get_mut(i) {
                    let curve = l.curve.map(f);
                    if curve.check("").is_ok() {
                        l.curve = curve;
                    }
                }
            }
        }
        self.wrong.clear();
        true
    }

    /// The lines picked, drawn thin where `at` puts their points: where a tool would take them.
    pub(crate) fn paint_ghost(&self, p: &Painter, at: impl Fn(P2) -> Pos2) {
        let stroke = Stroke::new(1.0, canvas_pal().accent);
        for l in self.picked.iter().filter_map(|i| self.lines.get(*i)) {
            let pts: Vec<Pos2> = l.points().into_iter().map(&at).collect();
            if pts.iter().all(|q| q.is_finite()) {
                p.add(Shape::line(pts, stroke));
            }
        }
    }
}

impl BimApp {
    /// Move or Copy's second point while sketching: the lines picked taken by `to - from`, or copied there (with Multiple,
    /// the tool goes on copying from the same base point).
    pub(crate) fn sketch_shift(&mut self, from: P2, to: P2) {
        let copy = matches!(self.tool, Tool::Copy(_));
        let again = if copy { Tool::Copy(Some(from)) } else { Tool::Move(Some(from)) };
        if from.dist(to) <= TOL {
            self.tool = again;
            return;
        }
        let by = to - from;
        if self.with_picked(&|q| q + by, copy) {
            self.tool = if copy && self.multiple { again } else { Tool::Modify };
        }
    }

    /// Rotate while sketching: the lines picked turned `angle` degrees counter-clockwise about `centre` (copies, with Copy).
    pub(crate) fn sketch_turn(&mut self, centre: P2, angle: f64) {
        if !angle.is_finite() {
            return;
        }
        let copy = self.rotate_copy;
        if self.with_picked(&turned(centre, angle), copy) {
            self.tool = Tool::Modify;
        }
    }

    /// Mirror while sketching: the lines picked mirrored across the line through `a` and `b` (copies, with Copy).
    pub(crate) fn sketch_reflect(&mut self, (a, b): (P2, P2)) {
        let Some(f) = mirrored(a, b) else {
            self.status = Status { text: t("Click the axis' second point away from its first.").into(), error: true, folders: Vec::new() };
            return;
        };
        let copy = self.mirror_copy;
        if self.with_picked(&f, copy) {
            self.tool = Tool::Modify;
        }
    }

    /// The lines picked taken by `f` (or copied, with `copy`); false, and said, when none are picked.
    fn with_picked(&mut self, f: &dyn Fn(P2) -> P2, copy: bool) -> bool {
        let Some(sk) = &mut self.sketch else { return false };
        if !sk.transform_picked(f, copy) {
            self.status = Status { text: t("Pick lines of the sketch first.").into(), error: true, folders: Vec::new() };
            self.tool = Tool::Modify;
            return false;
        }
        self.status = Status::default();
        true
    }

    /// A point `p` (snapped) for the tool in hand while sketching, wherever it was taken (a plan, or the sketch's plane in the
    /// 3D view): Move's and Copy's base then where it goes, Rotate's centre (after Space or Place Centre), the start of its
    /// angle then its end, a drawn mirror axis's ends.
    pub(crate) fn sketch_tool_point(&mut self, p: P2) {
        match self.tool.clone() {
            Tool::Move(None) => self.tool = Tool::Move(Some(p)),
            Tool::Copy(None) => self.tool = Tool::Copy(Some(p)),
            Tool::Move(Some(from)) | Tool::Copy(Some(from)) => self.sketch_shift(from, p),
            Tool::Rotate { place: true, .. } => self.tool = Tool::Rotate { centre: p, start: None, place: false },
            Tool::Rotate { centre, start: None, .. } => {
                if centre.dist(p) <= TOL {
                    self.status = Status { text: t("Click away from the centre of rotation.").into(), error: true, folders: Vec::new() };
                    return;
                }
                self.tool = Tool::Rotate { centre, start: Some(p), place: false };
            }
            Tool::Rotate { centre, start: Some(from), .. } => {
                if centre.dist(p) <= TOL {
                    self.status = Status { text: t("Click away from the centre of rotation.").into(), error: true, folders: Vec::new() };
                    return;
                }
                self.sketch_turn(centre, crate::canvas::angle_between(centre, from, p, 0.0));
            }
            Tool::Mirror { draw: true, start: None } => self.tool = Tool::Mirror { draw: true, start: Some(p) },
            Tool::Mirror { draw: true, start: Some(a) } => self.sketch_reflect((a, p)),
            _ => {}
        }
    }

    /// The points the tool's next one is measured from while sketching (its guides and Shift's square step): Move's base,
    /// Rotate's centre, a drawn axis's start.
    pub(crate) fn sketch_tool_from(&self) -> Vec<P2> {
        match self.tool {
            Tool::Move(Some(a)) | Tool::Copy(Some(a)) | Tool::Mirror { draw: true, start: Some(a) } => vec![a],
            Tool::Rotate { centre, place: false, .. } => vec![centre],
            _ => Vec::new(),
        }
    }

    /// Mirror - Pick Axis's axis while sketching: the straight line of the sketch `hit`, else the line of the element `under`
    /// the pointer nearest `raw` (a wall, a grid, a model or reference line), in plan.
    pub(crate) fn sketch_axis(&self, m: &Model, hit: Option<usize>, under: Option<Id>, raw: P2) -> Option<(P2, P2)> {
        let sk = self.sketch.as_ref()?;
        if let Some(l) = hit.and_then(|i| sk.lines.get(i)).filter(|l| l.curve.kind() == "line") {
            return Some((l.start(), l.end()));
        }
        under.and_then(|id| crate::canvas::nearest_line(m, id, raw))
    }

    /// Mirror - Pick Axis's click while sketching: across `axis`, or what it takes said.
    pub(crate) fn sketch_mirror_pick(&mut self, axis: Option<(P2, P2)>) {
        match axis {
            Some(axis) => self.sketch_reflect(axis),
            None => {
                self.status = Status {
                    text: t("Pick a straight line of the sketch, a wall or a grid as the axis.").into(),
                    error: true,
                    folders: Vec::new(),
                }
            }
        }
    }

    /// Where the tool would take a point of the picked lines with its next point at `to`: none while it has no first point.
    fn sketch_tool_map(&self, to: P2, axis: Option<(P2, P2)>) -> Option<Box<dyn Fn(P2) -> P2>> {
        match self.tool {
            Tool::Move(Some(a)) | Tool::Copy(Some(a)) => {
                let by = to - a;
                Some(Box::new(move |q| q + by))
            }
            Tool::Rotate { centre, place: false, start } => {
                let angle = match (self.typed_angle(), start) {
                    (Some(angle), _) => angle,
                    (None, Some(from)) if centre.dist(to) > TOL => crate::canvas::angle_between(centre, from, to, 0.0),
                    _ => return None,
                };
                Some(Box::new(turned(centre, angle)))
            }
            Tool::Mirror { draw: true, start: Some(a) } => mirrored(a, to).map(|f| Box::new(f) as Box<dyn Fn(P2) -> P2>),
            Tool::Mirror { draw: false, .. } => axis.and_then(|(a, b)| mirrored(a, b)).map(|f| Box::new(f) as Box<dyn Fn(P2) -> P2>),
            _ => None,
        }
    }

    /// The tool's marks while sketching in the 3D view, on the sketch's plane (`at` puts its points on screen): Move's base
    /// and the line to `cursor`, Rotate's centre and its rays, the mirror axis; and the lines picked where a click would
    /// take them.
    pub(crate) fn paint_sketch_tool(&self, p: &Painter, at: &dyn Fn(P2) -> Pos2, cursor: Option<P2>, axis: Option<(P2, P2)>) {
        let Some(sk) = &self.sketch else { return };
        let accent = canvas_pal().accent;
        let (thin, stroke) = (Stroke::new(1.0, accent), Stroke::new(2.0, accent));
        let dashed = |a: Pos2, b: Pos2| p.extend(Shape::dashed_line(&[a, b], stroke, 10.0, 5.0));
        match self.tool {
            Tool::Move(Some(a)) | Tool::Copy(Some(a)) => {
                p.circle_stroke(at(a), 5.0, stroke);
                if let Some(c) = cursor {
                    p.line_segment([at(a), at(c)], thin);
                }
            }
            Tool::Rotate { centre, start, place } => {
                let c = at(cursor.filter(|_| place).unwrap_or(centre));
                p.circle_stroke(c, 5.0, stroke);
                p.line_segment([c - egui::vec2(8.0, 0.0), c + egui::vec2(8.0, 0.0)], thin);
                p.line_segment([c - egui::vec2(0.0, 8.0), c + egui::vec2(0.0, 8.0)], thin);
                if let (Some(s), false) = (start, place) {
                    p.line_segment([c, at(s)], thin);
                }
                if let (Some(q), false) = (cursor, place) {
                    p.line_segment([c, at(q)], stroke);
                }
            }
            Tool::Mirror { draw: true, start: Some(a) } => {
                if let Some(c) = cursor {
                    dashed(at(a), at(c));
                }
            }
            Tool::Mirror { draw: false, .. } => {
                if let Some((a, b)) = axis {
                    dashed(at(a), at(b));
                }
            }
            _ => {}
        }
        let to = cursor.unwrap_or(P2(0.0, 0.0));
        if let Some(f) = (cursor.is_some() || axis.is_some()).then(|| self.sketch_tool_map(to, axis)).flatten() {
            sk.paint_ghost(p, |q| at(f(q)));
        }
    }
}
