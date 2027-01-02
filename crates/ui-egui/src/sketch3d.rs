//! Sketch mode in the 3D view, as Revit's Edit Boundary there: a floor, ceiling, roof or shaft selected in 3D is sketched
//! where it is, its lines drawn over the picture on the element's own plane (`Model::sketch_plane`); a new one is sketched on the
//! view's work plane (`workplane.rs`). Modify picks a line
//! where it shows and drags a picked line's end over the plane; the Draw panel's shapes, Pick Walls and the sketch's Modify
//! tools click points on it, snapped as in its level's plan. Any other drag still turns the view. The sketch belongs to the
//! 3D view as one begun in a plan belongs to the plan (`BimApp::sketch_plan`).

use bimcraft_i18n::msg;

use bimcraft_core::geom::P2;
use bimcraft_core::model::{Element, Id, Model};
use bimcraft_core::snap::{self, Reach};
use bimcraft_core::view3d::Camera;
use bimcraft_core::walls;
use bimcraft_core::workplane::{self, Frame};
use egui::{PointerButton, Pos2, Rect, Response, Shape, Stroke, Ui, vec2};

use crate::canvas::{PICK, SNAP, click_modifiers};
use crate::sketch::{Drag, Of, Sketch, picked_face};
use crate::style::pal;
use crate::{BimApp, Sheet, Status, Tool, draw};

/// How near a grip, in points, a press takes it.
const GRIP: f32 = 8.0;

impl Surface {
    /// Wall `id`'s face for Edit Profile: along it from its start, up from its base, as a roof's profile is drawn on its line.
    pub(crate) fn of_wall(m: &Model, id: Id) -> Option<Surface> {
        let w = m.wall(id)?;
        let u = (w.end - w.start).unit();
        (u.length() > 0.5).then(|| Surface::Profile(Frame { origin: [w.start.0, w.start.1, m.own_base(w)], normal: [u.1, -u.0, 0.0] }))
    }

    /// Section or elevation `view`'s drawing plane, for a filled region sketched in it: along its line from its start (a
    /// detail's, its parent's), and up from zero, the terms the view's annotation is in.
    pub(crate) fn of_view(m: &Model, view: Id) -> Option<Surface> {
        if m.plan_level(view).is_some() {
            return None;
        }
        let plane = bimcraft_core::drawing_plane::DrawingPlane::of(m, view)?;
        let u = plane.right;
        Some(Surface::Profile(Frame { origin: [plane.origin[0], plane.origin[1], 0.0], normal: [u[1], -u[0], 0.0] }))
    }

    /// The sketch's point `q` in the model.
    pub(crate) fn world(&self, q: P2) -> [f64; 3] {
        match self {
            Surface::Plan(p) => [q.0, q.1, p.at(q)],
            Surface::Profile(frame) => frame.point(q),
        }
    }
}

/// The sketch's plane as a view shows it (the 3D view, or a section or an elevation looking at a wall): the camera, where the
/// view is on screen and the pixels a point holds, and the face the lines lie on.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Plane {
    pub cam: Camera,
    pub rect: Rect,
    pub ppp: f32,
    pub surface: Surface,
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum Surface {
    Plan(walls::Plane),
    Profile(Frame),
}

impl Plane {
    /// Where point `q` of the plane shows on screen.
    pub fn screen(&self, q: P2) -> Pos2 {
        let (x, y, _) = self.cam.project(self.surface.world(q));
        self.rect.min + vec2(x as f32 / self.ppp, y as f32 / self.ppp)
    }

    /// The plane's point under `at` on screen; none where the view is edge-on to it.
    pub fn at(&self, at: Pos2) -> Option<P2> {
        let px = (f64::from((at.x - self.rect.min.x) * self.ppp), f64::from((at.y - self.rect.min.y) * self.ppp));
        match self.surface {
            Surface::Plan(p) => self.cam.on_slope(px, p).map(|p| P2(p[0], p[1])),
            Surface::Profile(frame) => self.cam.on(px, frame.origin, frame.normal).map(|p| frame.coordinates(p)),
        }
        .filter(|p| p.0.is_finite() && p.1.is_finite())
    }

    /// The mm `points` on screen span, as the view is scaled: a reach on the plane, foreshortening aside.
    pub fn mm(&self, points: f64) -> f64 {
        points * f64::from(self.ppp) / self.cam.scale.max(1e-12)
    }

    /// The lines of `sk` a selection box from `a` to `b` on screen takes: from the left those wholly inside it, from the right
    /// those it touches too.
    fn lines_in_box(&self, sk: &Sketch, a: Pos2, b: Pos2) -> Vec<usize> {
        let r = Rect::from_two_pos(a, b);
        let inside = |l: &bimcraft_core::sketch::SketchLine| {
            let shown: Vec<Pos2> = l.points().into_iter().map(|q| self.screen(q)).collect();
            match b.x < a.x {
                false => shown.iter().all(|q| r.contains(*q)),
                true => shown.iter().any(|q| r.contains(*q)) || shown.windows(2).any(|w| crosses(r, w[0], w[1])),
            }
        };
        sk.lines.iter().enumerate().filter(|(_, l)| inside(l)).map(|(i, _)| i).collect()
    }

    /// The line of `sk` that shows nearest `at`, within `PICK` points of it.
    fn line_at(&self, sk: &Sketch, at: Pos2) -> Option<usize> {
        sk.lines
            .iter()
            .enumerate()
            .map(|(i, l)| {
                let shown: Vec<Pos2> = l.points().into_iter().map(|q| self.screen(q)).collect();
                (i, shown.windows(2).map(|w| to_segment(at, w[0], w[1])).fold(f32::INFINITY, f32::min))
            })
            .filter(|(_, d)| *d <= PICK)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(i, _)| i)
    }

    /// The end of a picked line of `sk` that shows within `GRIP` points of `at`: a grip.
    fn grip_at(&self, sk: &Sketch, at: Pos2) -> Option<P2> {
        sk.picked
            .iter()
            .filter_map(|&i| sk.lines.get(i))
            .flat_map(|l| l.curve.handles())
            .map(|q| (q, self.screen(q).distance(at)))
            .filter(|(_, d)| *d <= GRIP)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(q, _)| q)
    }
}

/// Whether the segment from `a` to `b` crosses an edge of `r`.
fn crosses(r: Rect, a: Pos2, b: Pos2) -> bool {
    let p2 = |q: Pos2| P2(f64::from(q.x), f64::from(q.y));
    let corners = [r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom()].map(p2);
    let (a, b) = (p2(a), p2(b));
    bimcraft_core::geom::ring_edges(&corners).any(|(c, d)| {
        bimcraft_core::geom::line_intersection(a, b, c, d).is_some_and(|x| {
            let on = |p: P2, q: P2| bimcraft_core::geom::dist_to_segment(x, p, q) <= 1e-6 * p.dist(q).max(1.0);
            on(a, b) && on(c, d)
        })
    })
}

/// How far `p` is from the segment from `a` to `b`, on screen.
pub(crate) fn to_segment(p: Pos2, a: Pos2, b: Pos2) -> f32 {
    let ab = b - a;
    let t = if ab.length_sq() > 0.0 { ((p - a).dot(ab) / ab.length_sq()).clamp(0.0, 1.0) } else { 0.0 };
    p.distance(a + ab * t)
}

impl BimApp {
    /// The plane the sketch lies on while it is sketched in the 3D view: an Edit Boundary begun there, of what still has a
    /// plane, or a new one on the work plane it began on.
    pub(crate) fn sketch_surface(&self) -> Option<Surface> {
        self.sketch_face_in(Sheet::View3D)
    }

    /// The surface a sketch begun in `sheet` lies on: Edit Profile's, a wall's face, in a section or an elevation too.
    pub(crate) fn sketch_face_in(&self, sheet: Sheet) -> Option<Surface> {
        let sk = self.sketch.as_ref().filter(|sk| sk.plan == sheet)?;
        match sk.of {
            Of::Profile(id) => Surface::of_wall(&self.session.model, id),
            Of::Region { view, .. } if sheet == Sheet::Section(view) => Surface::of_view(&self.session.model, view),
            _ if sheet != Sheet::View3D => None,
            Of::Edit(id) => self.session.model.sketch_plane(id).map(Surface::Plan).or_else(|| self.creeper_face()),
            Of::RailingPath(id) => crate::railingtype::path_plane(&self.session.model, id).map(Surface::Plan),
            Of::HedgeLine(id) => self.hedge_plane(id).map(Surface::Plan),
            Of::RoofProfile(id) => workplane::roof_profile(&self.session.model, id).map(Surface::Profile),
            Of::Creeper(_) => self.creeper_face(),
            _ => sk.surface.map(Surface::Plan),
        }
    }

    /// Where a point picked at `raw` on the plane lands, with the points `from` already picked: on what the sketch's level's
    /// plan has there or the sketch's own lines, as Manage > Snaps says. `square` keeps the step from the last horizontal or
    /// vertical.
    fn snap3(&self, m: &Model, plane: &Plane, raw: P2, from: &[P2], square: bool) -> P2 {
        let Some(sk) = &self.sketch else { return raw };
        let reach = Reach { point: plane.mm(SNAP), line: plane.mm(f64::from(PICK)) };
        // A wall's profile, in its face's own axes: onto the sketch's lines (their ends, middles, crossings, the nearest point
        // of one), the wall's base and ends and the levels across it, with the plan's switches and Shift's square step.
        let on_lines = |traces: &[(P2, P2)]| {
            let curves: Vec<bimcraft_core::curves::Curve> = sk.lines.iter().map(|l| l.curve.clone()).collect();
            snap::among(traces, &[], &curves, raw, reach, from, square, &self.snaps_now()).at
        };
        if let Of::Profile(id) = sk.of {
            return on_lines(&crate::profile::traces(m, id));
        }
        // A creeper on a surface that isn't level is in the plane's own axes too.
        if matches!(sk.of, Of::RoofProfile(_) | Of::Creeper(_) | Of::Edit(_)) && matches!(plane.surface, Surface::Profile(_)) {
            return on_lines(&[]);
        }
        // A region in a section or an elevation: on what the view draws of its own, its levels and grids, and the sketch's
        // own lines, in the view's terms.
        if let Of::Region { view, .. } = sk.of
            && m.plan_level(view).is_none()
        {
            let mut under = bimcraft_core::drawing_plane::snap_lines(m, view, None);
            under.extend(sk.lines.iter().flat_map(|l| l.curve.points().windows(2).map(|w| (w[0], w[1])).collect::<Vec<_>>()));
            return snap::snap_with(m, view, raw, reach, from, square, &self.snaps_now(), &under).at;
        }
        let (level, editing) = match sk.of {
            Of::Edit(id) | Of::RailingPath(id) | Of::HedgeLine(id) => {
                (m.elements.get(id).and_then(|e| m.level_of(e)).and_then(|g| m.elements.id(g)), Some(id))
            }
            Of::Contour(draft) => (draft.target.level(), None),
            Of::Ramp(level)
            | Of::PropertyLine(level)
            | Of::Toposolid(level)
            | Of::Hardscape(level)
            | Of::PlantingArea(level)
            | Of::Hedge(level)
            | Of::Creeper(level) => (Some(level), None),
            Of::Subdivide(id) | Of::SplitToposolid(id) | Of::FloorOnGround(id) | Of::HardscapeCentreline(id) | Of::HardscapeArea(id) => {
                (m.elements.get(id).and_then(|e| m.level_of(e)).and_then(|g| m.elements.id(g)), None)
            }
            Of::RampEdit(id) => (m.elements.get(id).and_then(|e| m.level_of(e)).and_then(|g| m.elements.id(g)), Some(id)),
            Of::Region { .. } | Of::Form { .. } | Of::Profile(_) | Of::RoofProfile(_) => (None, None),
        };
        let Some(level) = level else { return on_lines(&[]) };
        let sketch = snap::Sketch { view: level, lines: &sk.lines, editing };
        snap::in_sketch(m, sketch, raw, reach, from, square, &self.snaps_now()).at
    }

    /// The points the shape in hand has picked, that the next one snaps from.
    fn sketch_from(&self) -> Vec<P2> {
        match &self.tool {
            Tool::SketchLine(chain) if self.shape() == draw::Shape::Line || chain.len() < 2 => chain.clone(),
            _ => Vec::new(),
        }
    }

    /// Before the view turns: a primary drag in Modify from a picked line's end holds that grip, not the camera. True while
    /// one is held.
    pub(crate) fn sketch3d_grab(&mut self, ui: &Ui, response: &Response, plane: Option<Plane>) -> bool {
        let Some(plane) = plane else { return false };
        if self.tool != Tool::Modify {
            return false;
        }
        let Some(sk) = &mut self.sketch else { return false };
        if response.drag_started_by(PointerButton::Primary)
            && let Some(origin) = ui.input(|i| i.pointer.press_origin())
        {
            sk.drag = plane.grip_at(sk, origin).map(Drag::Grip);
        }
        sk.drag.is_some()
    }

    /// The sketch over the 3D view's picture, and what the hand does to it: a held grip let go moves the ends there; a click
    /// (`click`, with the element `under` it, for Pick Walls and Pick Lines) picks a line in Modify, or is the next point of
    /// the tool in hand.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn sketch3d(
        &mut self,
        ui: &Ui,
        response: &Response,
        p: &egui::Painter,
        plane: Plane,
        click: Option<Pos2>,
        under: Option<Id>,
        tab: bool,
    ) {
        let m = std::sync::Arc::clone(&self.session.model);
        // What Pick Walls and Pick Lines take is a plan's: nothing of it lies on a creeper's own plane.
        let leaning = matches!(plane.surface, Surface::Profile(_)) && self.creeper_face().is_some();
        let under = under.filter(|_| !leaning);
        let (hover, latest, shift) =
            ui.input(|i| (i.pointer.hover_pos().filter(|_| response.hovered()), i.pointer.latest_pos(), i.modifiers.shift));
        // A held grip let go: every end there moves to where it went, snapped; a quick one was a click, and moves nothing.
        if response.drag_stopped()
            && let Some(Drag::Grip(from)) = self.sketch.as_mut().and_then(|sk| sk.drag.take())
            && !self.canvas.quick()
            && let Some(raw) = latest.and_then(|at| plane.at(at))
        {
            let to = self.snap3(&m, &plane, raw, &[], false);
            if let Some(sk) = &mut self.sketch {
                sk.move_end(from, to);
            }
        }
        if let Some(at) = click {
            self.sketch3d_click(&m, &plane, at, under, click_modifiers(ui));
        }
        // Tab's chain of sketch lines in {3D}, as in a plan; the view says whether Tab was pressed, the input hook having it.
        if let Some(sk) = self.sketch.as_mut() {
            let reach = plane.mm(f64::from(PICK));
            if matches!(self.tool, Tool::Modify) {
                if tab {
                    sk.chain_tab(hover.and_then(|at| plane.at(at)), reach, shift);
                } else {
                    sk.chain_track(hover.and_then(|at| plane.at(at)), reach);
                }
            } else {
                sk.chain_clear();
            }
        }
        let Some(sk) = &self.sketch else { return };
        let picking = matches!(
            self.tool,
            Tool::Modify | Tool::Trim(_) | Tool::TrimTo { .. } | Tool::Mirror { draw: false, .. } | Tool::RoofEdge { .. }
        ) && sk.drag.is_none();
        let over = hover.filter(|_| picking).and_then(|at| plane.line_at(sk, at));
        // The snapped cursor is for a grip being dragged and for what a sketch tool shows; Move, Copy, Rotate and a drawn
        // mirror axis take theirs from their first point.
        let transforming = crate::sketch::transform::transforms(&self.tool) && !matches!(self.tool, Tool::Mirror { draw: false, .. });
        let wanted = sk.drag.is_some() || transforming || matches!(self.tool, Tool::SketchLine(_) | Tool::SketchPick);
        let (from, square) = match transforming {
            true => (self.sketch_tool_from(), shift || (self.constrain && matches!(self.tool, Tool::Move(_) | Tool::Copy(_)))),
            false => (self.sketch_from(), shift),
        };
        let cursor = hover.filter(|_| wanted).and_then(|at| plane.at(at)).map(|raw| self.snap3(&m, &plane, raw, &from, square));
        // The walls picked for Walls' Outline, under the sketch's lines: the contour must stay over a wall's face.
        if self.outline_pending {
            for id in &self.outline_walls {
                let ring: Vec<Pos2> = walls::outline(&m, *id).into_iter().map(|q| plane.screen(q)).collect();
                if ring.len() >= 2 {
                    p.add(Shape::closed_line(ring, Stroke::new(2.5, pal().accent)));
                }
            }
        }
        // The lines the selection box being dragged would change, were it let go here, are lit as Tab's chain is.
        let boxed: Vec<usize> = match (self.orbit.select, ui.input(|i| i.pointer.latest_pos())) {
            (Some(from), Some(to)) if from != to && self.canvas.holds(ui) => {
                let mods = click_modifiers(ui);
                let walls = self.outline_pending && (mods.ctrl || mods.command);
                let found = if walls { Vec::new() } else { plane.lines_in_box(sk, from, to) };
                found.into_iter().filter(|i| sk.picked.contains(i) == mods.shift).collect()
            }
            _ => Vec::new(),
        };
        let chain: Vec<usize> = sk.chain_members().into_iter().chain(boxed.iter().copied()).collect();
        #[cfg(test)]
        self.canvas.boxed_lines.replace(boxed);
        sk.paint(p, |q| plane.screen(q), over, cursor, &self.sketch_lit(), &chain);
        if self.sketch_slopes() {
            sk.paint_slopes(p, |q| plane.screen(q));
        }
        // Move, Copy, Rotate and Mirror: their marks, and the lines picked where a click would take them.
        if crate::sketch::transform::transforms(&self.tool) {
            let axis = match self.tool {
                Tool::Mirror { draw: false, .. } => {
                    hover.and_then(|at| Some((at, plane.at(at)?))).and_then(|(at, raw)| self.axis_3d(&m, &plane, at, raw, under))
                }
                _ => None,
            };
            self.paint_sketch_tool(p, &|q| plane.screen(q), cursor, axis);
        }
        // Pick Lines: the picked line beside the one under the pointer, by the Options Bar's Offset.
        if matches!(self.tool, Tool::SketchLine(_))
            && self.shape() == draw::Shape::PickLines
            && let (Some(id), Some(at)) = (under, hover)
            && let Some(raw) = plane.at(at)
            && let Some(c) = self.picked_curve_at(id, raw)
        {
            p.add(Shape::line(c.points().into_iter().map(|q| plane.screen(q)).collect(), Stroke::new(2.0, pal().accent)));
        }
        // Pick Walls' line on the face of the wall under the pointer, its offset and side as the Options Bar has them.
        if matches!(self.tool, Tool::SketchPick)
            && let (Some(id), Some(at)) = (under, hover)
            && let Some(w) = m.wall(id)
            && let Some(raw) = plane.at(at)
            && let Some(offset) = (match self.pick_offset.trim() {
                "" => Some(0.0),
                text => m.units.parse(text),
            })
        {
            let mut face = picked_face(&m, id, w, raw, &sk.picks, self.pick_core, self.pick_flip);
            if face.is_core() && walls::core_faces(&m, w).is_none() {
                face = face.with_core(false);
            }
            if let Some(line) = walls::face_line(&m, id, face, offset) {
                p.add(Shape::line(line.points().into_iter().map(|q| plane.screen(q)).collect(), Stroke::new(2.0, pal().accent)));
            }
        }
        // The walls picked for Walls' Outline are lit under the sketch's lines above.
        if let (Tool::SketchLine(chain), Some(c)) = (&self.tool, cursor) {
            let stroke = Stroke::new(2.0, pal().accent);
            for line in self.sketch3d_preview(c) {
                p.add(Shape::line(line.into_iter().map(|q| plane.screen(q)).collect(), stroke));
            }
            p.circle_stroke(plane.screen(c), 4.0, Stroke::new(1.5, pal().accent));
            // How long the line to come is, as the plan says it.
            if let (Some(last), draw::Shape::Line | draw::Shape::Polyline) = (chain.last(), self.shape()) {
                let text = m.with_unit(last.dist(c));
                crate::canvas::tag(p, plane.screen(c) + vec2(12.0, -12.0), egui::Align2::LEFT_BOTTOM, text);
            }
        }
    }

    /// A selection box from `a` to `b` on screen while sketching: the lines it picks, wholly inside it from the left, touching
    /// it too from the right. Ctrl adds them, Shift takes them away.
    pub(crate) fn sketch3d_box(&mut self, plane: &Plane, a: Pos2, b: Pos2, mods: egui::Modifiers) {
        let r = Rect::from_two_pos(a, b);
        let crossing = b.x < a.x;
        if self.outline_pending && (mods.ctrl || mods.command) {
            let model = &self.session.model;
            let found: Vec<Id> = model
                .elements
                .iter()
                .filter(|(_, e)| matches!(e, Element::Wall(_)))
                .filter(|(id, _)| {
                    let shown: Vec<Pos2> = walls::outline(model, **id).into_iter().map(|q| plane.screen(q)).collect();
                    match crossing {
                        false => !shown.is_empty() && shown.iter().all(|q| r.contains(*q)),
                        true => shown.iter().any(|q| r.contains(*q)) || shown.windows(2).any(|w| crosses(r, w[0], w[1])),
                    }
                })
                .map(|(&id, _)| id)
                .collect();
            if mods.shift {
                for id in found {
                    self.outline_walls.remove(&id);
                }
            } else if mods.command {
                self.outline_walls.extend(found);
            } else {
                self.outline_walls = found.into_iter().collect();
            }
            self.sync_outline_selection();
            return;
        }
        if self.outline_pending {
            self.outline_walls.clear();
            self.selection.clear();
        }
        let Some(sk) = &mut self.sketch else { return };
        let found = plane.lines_in_box(sk, a, b);
        if mods.shift {
            sk.picked.retain(|i| !found.contains(i));
        } else {
            if !(mods.command || mods.ctrl) {
                sk.picked.clear();
            }
            sk.picked.extend(found);
        }
    }

    /// What the shape in hand would draw with its next point at `cursor`, as lines over the plan: Line's and Polyline's from
    /// the points clicked so far (the plan draws those itself), the other shapes' as `shape_preview` has them.
    pub(crate) fn sketch3d_preview(&self, cursor: P2) -> Vec<Vec<P2>> {
        let Tool::SketchLine(chain) = &self.tool else { return Vec::new() };
        match self.shape() {
            draw::Shape::Line => chain
                .last()
                .map(|last| {
                    let [a, b] = draw::offset_line(*last, cursor, self.draw_options().offset);
                    vec![vec![a, b]]
                })
                .unwrap_or_default(),
            draw::Shape::Polyline if !chain.is_empty() => vec![chain.iter().copied().chain([cursor]).collect()],
            _ => self.shape_preview(cursor).iter().map(|c| c.points()).collect(),
        }
    }

    /// A click at `at` on screen while sketching in the 3D view, as the plan takes one at the point of the plane under it.
    fn sketch3d_click(&mut self, m: &Model, plane: &Plane, at: Pos2, under: Option<Id>, mods: egui::Modifiers) {
        let Some(raw) = plane.at(at) else {
            self.status = Status {
                text: crate::lang::t("The view is edge-on to the sketch's plane: turn it to pick on it.").into(),
                error: true,
                folders: Vec::new(),
            };
            return;
        };
        if self.outline_pending && (mods.ctrl || mods.command) {
            match under {
                Some(id) if m.wall(id).is_some() => {
                    if !self.outline_walls.remove(&id) {
                        self.outline_walls.insert(id);
                    }
                }
                Some(_) => {}
                None => self.outline_walls.clear(),
            }
            self.sync_outline_selection();
            return;
        }
        if self.outline_pending {
            self.outline_walls.clear();
            self.selection.clear();
        }
        let reach = plane.mm(f64::from(PICK));
        match &self.tool {
            // Picked where it shows, as foreshortened as the view draws it.
            Tool::Modify => {
                let Some(sk) = &mut self.sketch else { return };
                let hit = plane.line_at(sk, at);
                if sk.chain_click(hit, mods) {
                    return;
                }
                sk.chain_clear();
                if !(mods.shift || mods.command || mods.ctrl) {
                    sk.picked.clear();
                }
                if let Some(i) = hit
                    && !sk.picked.remove(&i)
                {
                    sk.picked.insert(i);
                }
            }
            Tool::SketchLine(_) | Tool::SketchPick => {
                let p = self.snap3(m, plane, raw, &self.sketch_from(), mods.shift);
                self.sketch_click(m, p, raw, reach, under, mods);
            }
            &Tool::RoofEdge { slopes } => {
                let hit = self.sketch.as_ref().and_then(|sk| plane.line_at(sk, at));
                self.slope_sketch_line(hit, slopes);
            }
            &Tool::Vertex { delete } => self.vertex_click(None, raw, reach, delete),
            Tool::Split | Tool::Trim(_) | Tool::TrimTo { .. } | Tool::Offset => {
                let p = self.snap3(m, plane, raw, &[], false);
                self.sketch_modify(p, raw, reach);
            }
            Tool::Align(_) => {
                self.status = Status { text: crate::lang::t(ALIGN).into(), error: true, folders: Vec::new() };
            }
            // Move, Copy, Rotate and Mirror on the lines picked, their points on the plane (`sketch/transform.rs`).
            Tool::Mirror { draw: false, .. } => {
                let axis = self.axis_3d(m, plane, at, raw, under);
                self.sketch_mirror_pick(axis);
            }
            Tool::Move(_) | Tool::Copy(_) | Tool::Rotate { .. } | Tool::Mirror { .. } => {
                let square = mods.shift || (self.constrain && matches!(self.tool, Tool::Move(_) | Tool::Copy(_)));
                let p = self.snap3(m, plane, raw, &self.sketch_tool_from(), square);
                self.sketch_tool_point(p);
            }
            _ => {}
        }
    }

    /// Mirror - Pick Axis's axis at `at` on screen (`raw` on the plane): a straight line of the sketch that shows there, else,
    /// on a level plane, the line of the element `under` the pointer.
    fn axis_3d(&self, m: &Model, plane: &Plane, at: Pos2, raw: P2, under: Option<Id>) -> Option<(P2, P2)> {
        let hit = self.sketch.as_ref().and_then(|sk| plane.line_at(sk, at));
        let under = under.filter(|_| matches!(plane.surface, Surface::Plan(_)));
        self.sketch_axis(m, hit, under, raw)
    }
}

const ALIGN: &str = msg!("Align lines up with what a plan shows: in the 3D view, drag a line's end or draw it again.");
