//! Align Material, from the right click menu of what is selected, in plans, ceiling plans, sections, elevations and the 3D view:
//! the selection's face under the cursor lights and a click takes it; then a point where its material's picture and surface
//! pattern start and a line from it stand on the face. The point is dragged anywhere on it (a corner of the face draws it in), the
//! line's end turns them and, dragged longer or shorter, makes them bigger or smaller. Finish keeps it as one undo step, Cancel
//! puts the face back.
//!
//! What a face is and how its material lies on it is the core's (`view3d::face_align`); this holds which one is edited, paints it
//! and runs `align_material` when a drag ends. A view tells it only how it looks ([`Eyes`]), so it is the same tool in all of them.

use std::sync::Arc;

use bimcraft_core::engine::Mark;
use bimcraft_core::geom::P2;
use bimcraft_core::ids::Id;
use bimcraft_core::model::Model;
use bimcraft_core::view3d::face_align::{Face, Faces};
use egui::{self, Painter, PointerButton, Pos2, Response, Stroke, TextEdit, Ui};
use serde_json::json;

use crate::lang::t;
use crate::style::canvas_pal;
use crate::{BimApp, Sheet, Status, Tool};
use bimcraft_i18n::msg;

pub(crate) const TOOL: &str = msg!("Align Material");
pub(crate) const FINISH: &str = msg!("Finish Edit Mode: keep the material as it lies on the face now. Enter does the same");
pub(crate) const CANCEL: &str = msg!("Cancel Edit Mode: put the face's material back as it was");

type P3 = [f64; 3];

/// How near the point or the line's end a press takes hold of it, and a corner draws the point in, in points.
const REACH: f32 = 10.0;
/// How long the line is when a face is picked, in points, and the shortest it is let get before it is drawn as long as that again.
const LINE: f64 = 90.0;
const SHORTEST: f64 = 24.0;
/// The most elements of a selection whose faces are looked for, triangles a lit face is painted with, and lines of its tiles.
const MOST: usize = 32;
const MOST_TRIANGLES: usize = 40_000;
const MOST_TILES: usize = 600;
/// How near a quarter turn the line keeps to it, degrees; and Shift's steps.
const NEAR_SQUARE: f64 = 2.0;
const SHIFT_STEP: f64 = 15.0;
/// How near its own size the picture keeps to it, as a share of it.
const NEAR_SIZE: f64 = 0.03;

/// What a view shows at a point of the window, of the elements the tool asks after.
pub(crate) enum Seen {
    /// A plan's: whichever of them is there.
    Any,
    /// Only this one.
    Only(Option<Id>),
    /// This one, there, facing so.
    At(Id, P3, P3),
}

/// How a view looks at the model.
pub(crate) struct Eyes<'a> {
    /// The lines of sight through a point of the window, each a point and a way: the first that meets a face counts.
    pub(crate) rays: &'a dyn Fn(Pos2) -> Vec<(P3, P3)>,
    pub(crate) screen: &'a dyn Fn(P3) -> Pos2,
    pub(crate) seen: &'a dyn Fn(Pos2) -> Seen,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Grip {
    Origin,
    /// The line's end, held when it was so long and its picture so big.
    End {
        long: f64,
        scale: f64,
    },
}

/// A face being edited.
struct Editing {
    face: Face,
    /// The line's length on the face, mm; 0 until a view has said how long it is to look.
    long: f64,
    held: Option<Grip>,
    /// The model the face is of, none where it is to be read again; and where its history stood when it was picked.
    seen: Option<Arc<Model>>,
    mark: Mark,
    /// The Options Bar's fields while they are typed in.
    angle: Option<String>,
    scale: Option<String>,
}

/// The faces of the elements asked after in a model; none of one that has none.
type Known = (Arc<Model>, Vec<(Id, Option<Faces>)>);

/// The Align Material tool.
#[derive(Default)]
pub(crate) struct AligningMaterial {
    /// The elements whose faces are picked.
    ids: Vec<Id>,
    /// Their faces, worked out once for a model.
    known: Option<Known>,
    hover: Option<Face>,
    edit: Option<Editing>,
}

impl AligningMaterial {
    fn faces(&mut self, m: &Arc<Model>, id: Id) -> Option<&Faces> {
        if self.known.as_ref().is_none_or(|(of, _)| !Arc::ptr_eq(of, m)) {
            self.known = Some((Arc::clone(m), Vec::new()));
        }
        let (_, known) = self.known.as_mut()?;
        let k = known.iter().position(|(i, _)| *i == id).unwrap_or_else(|| {
            known.push((id, Faces::of(m, id)));
            known.len() - 1
        });
        known.get(k)?.1.as_ref()
    }

    /// The face a click at `at` would take.
    fn under(&mut self, m: &Arc<Model>, eyes: &Eyes, at: Pos2) -> Option<Face> {
        let rays = (eyes.rays)(at);
        let ids = match (eyes.seen)(at) {
            Seen::At(id, p, way) => return if self.ids.contains(&id) { self.faces(m, id)?.at(m, p, Some(way)) } else { None },
            Seen::Only(id) => id.into_iter().filter(|id| self.ids.contains(id)).collect(),
            Seen::Any => self.ids.clone(),
        };
        rays.iter().find_map(|&(from, along)| {
            let far = |f: &Face| (0..3).map(|k| (f.at[k] - from[k]) * along[k]).sum::<f64>();
            let met: Vec<Face> = ids.iter().filter_map(|id| self.faces(m, *id)?.under(m, from, along)).collect();
            met.into_iter().min_by(|a, b| far(a).total_cmp(&far(b)))
        })
    }

    /// Whether a face is being edited, not picked.
    pub(crate) fn editing(&self) -> bool {
        self.edit.is_some()
    }

    /// The face edited: its name, where its material starts and how it is turned and scaled.
    #[cfg(test)]
    pub(crate) fn edited(&self) -> Option<&Face> {
        self.edit.as_ref().map(|e| &e.face)
    }

    /// The face under the cursor.
    #[cfg(test)]
    pub(crate) fn lit(&self) -> Option<&Face> {
        self.hover.as_ref()
    }

    /// Where the gizmo's point and its line's end are in the model.
    pub(crate) fn gizmo(&self) -> Option<[P3; 2]> {
        let e = self.edit.as_ref()?;
        Some([e.face.point(e.face.start), e.face.point(e.end())])
    }
}

impl Editing {
    fn way(&self) -> P2 {
        let (sin, cos) = self.face.angle.to_radians().sin_cos();
        P2(cos, sin)
    }

    fn end(&self) -> P2 {
        self.face.start + self.way() * self.long
    }

    /// How many points a mm of the face at its point is across the window, along the line.
    fn points(&self, screen: &dyn Fn(P3) -> Pos2) -> f64 {
        const STEP: f64 = 10.0;
        let (a, b) = (screen(self.face.point(self.face.start)), screen(self.face.point(self.face.start + self.way() * STEP)));
        let long = f64::from(a.distance(b)) / STEP;
        if long.is_finite() { long } else { 0.0 }
    }

    /// The line as long as it is to look at first, where it has no length or has all but gone.
    fn lengthen(&mut self, screen: &dyn Fn(P3) -> Pos2) {
        let points = self.points(screen);
        if self.held.is_none() && points > 1e-6 && self.long * points < SHORTEST {
            self.long = LINE / points;
        }
    }

    /// The hand is at `q` of the face with the point or the line's end held.
    fn drag(&mut self, q: P2, corner: Option<P2>, stepped: bool) {
        let start = self.face.start;
        match self.held {
            Some(Grip::Origin) => {
                let q = corner.unwrap_or(q);
                self.face = self.face.aligned(q, self.face.angle, self.face.scale);
            }
            Some(Grip::End { long, scale }) => {
                let d = self.face.nearest_to(q, self.end()) - start;
                let far = d.0.hypot(d.1);
                if far < 1e-6 || long < 1e-6 {
                    return;
                }
                let turned = d.1.atan2(d.0).to_degrees();
                let step = if stepped { SHIFT_STEP } else { 90.0 };
                let square = (turned / step).round() * step;
                let angle = if stepped || (turned - square).abs() <= NEAR_SQUARE { square } else { turned };
                let big = scale * far / long;
                let big = if (big - 1.0).abs() <= NEAR_SIZE { 1.0 } else { big };
                self.face = self.face.aligned(start, angle, big);
                self.long = long * self.face.scale / scale;
            }
            None => {}
        }
    }
}

impl BimApp {
    /// Whether what is selected may have a face to align its material on, in a view that shows the model.
    pub(crate) fn can_align_material(&self) -> bool {
        let m = &self.session.model;
        matches!(self.sheet, Sheet::Plan(_) | Sheet::Ceiling(_) | Sheet::Section(_) | Sheet::View3D)
            && self.selection.iter().filter_map(|id| m.elements.get(id)).any(|e| {
                e.params().is_some()
                    && bimcraft_core::graphics::is_model(e.category())
                    && !matches!(e.category(), "room" | "space" | "area")
            })
    }

    /// Align Material on what is selected.
    pub(crate) fn align_material(&mut self) {
        let ids: Vec<Id> = self.selection.iter().copied().take(MOST).collect();
        self.set_tool(Tool::AlignMaterial);
        self.aligning = AligningMaterial { ids, ..Default::default() };
    }

    /// What to do next.
    pub(crate) fn align_material_prompt(&self) -> &'static str {
        if self.aligning.editing() {
            msg!(
                "Drag the point to where the material starts, and the line's end to turn it or, longer or shorter, to scale it. Shift turns it 15° at a time. Enter finishes, Esc cancels."
            )
        } else {
            msg!("Click the face to align the material on: it lights under the cursor. Esc cancels.")
        }
    }

    /// The tool in the view `eyes` looks through: what is under the hand, the click or the drag, and the paint.
    pub(crate) fn align_material_in(&mut self, ui: &Ui, response: &Response, p: &Painter, eyes: &Eyes) {
        if self.tool != Tool::AlignMaterial {
            return;
        }
        self.align_material_refresh();
        if !self.passive {
            let at = ui.input(|i| i.pointer.latest_pos()).filter(|q| response.rect.contains(*q));
            if self.aligning.editing() {
                self.align_material_drag(ui, response, at, eyes);
            } else {
                let m = Arc::clone(&self.session.model);
                self.aligning.hover = at.filter(|_| response.hovered()).and_then(|at| self.aligning.under(&m, eyes, at));
                if response.clicked() {
                    self.align_material_pick(eyes);
                }
            }
        }
        self.paint_align_material(p, eyes.screen);
    }

    /// The face lit, taken.
    fn align_material_pick(&mut self, eyes: &Eyes) {
        let Some(mut face) = self.aligning.hover.take() else {
            let text = t("Nothing of the selection has a face there: click one that lights.").to_string();
            self.status = Status { text, error: true, folders: Vec::new() };
            return;
        };
        if !face.shows {
            let text = t("That face shows no picture and no pattern: give its material a texture or a surface pattern first.").to_string();
            self.status = Status { text, error: true, folders: Vec::new() };
            return;
        }
        self.status = Status::default();
        face.start = face.handle();
        let mut edit = Editing {
            face,
            long: 0.0,
            held: None,
            seen: Some(Arc::clone(&self.session.model)),
            mark: self.session.mark(),
            angle: None,
            scale: None,
        };
        edit.lengthen(eyes.screen);
        self.aligning.edit = Some(edit);
    }

    /// The model changed under the face (a drag's own command, Undo, a guest's edit): the face as it is now; gone, the tool ends.
    fn align_material_refresh(&mut self) {
        let m = Arc::clone(&self.session.model);
        let Some(edit) = self.aligning.edit.as_ref().filter(|e| e.seen.as_ref().is_none_or(|of| !Arc::ptr_eq(of, &m))) else { return };
        let (id, at, normal, start, held) = (edit.face.id, edit.face.at, edit.face.normal, edit.face.start, edit.held);
        let now = self.aligning.faces(&m, id).and_then(|f| f.at(&m, at, Some(normal)));
        let (Some(mut face), Some(edit)) = (now, self.aligning.edit.as_mut()) else {
            self.aligning = AligningMaterial::default();
            self.set_tool(Tool::Modify);
            return;
        };
        edit.seen = Some(m);
        if held.is_none() {
            // Left as made, its point stays by the hand's last place, on a repeat of the start.
            face.start = if face.told { face.nearest_to(face.start, start) } else { face.handle() };
            edit.face = face;
        }
    }

    fn align_material_drag(&mut self, ui: &Ui, response: &Response, at: Option<Pos2>, eyes: &Eyes) {
        let Some(edit) = self.aligning.edit.as_mut() else { return };
        edit.lengthen(eyes.screen);
        let on = |at: Pos2, face: &Face| (eyes.rays)(at).iter().find_map(|&(from, along)| face.hit(from, along));
        // Held, it isn't asked again: in a second pass of the same frame the point would have left the press.
        if edit.held.is_none()
            && response.drag_started_by(PointerButton::Primary)
            && let Some(press) = ui.input(|i| i.pointer.press_origin())
        {
            let near = |q: P2| (eyes.screen)(edit.face.point(q)).distance(press) <= REACH;
            // The end first: a line all but end on has both under the hand, and the point can be had from its other side.
            edit.held = if near(edit.end()) {
                Some(Grip::End { long: edit.long, scale: edit.face.scale })
            } else if near(edit.face.start) {
                Some(Grip::Origin)
            } else {
                None
            };
        }
        if edit.held.is_none() {
            return;
        }
        if let Some(q) = at.and_then(|at| on(at, &edit.face)) {
            let q = edit.face.nearest_to(edit.face.flat(q), edit.face.start);
            let (free, stepped) = ui.input(|i| (i.modifiers.alt, i.modifiers.shift));
            // The corner of the face by the hand, where the bricks of the next face are met.
            let corner = at.filter(|_| !free).and_then(|at| {
                let near = |c: &P3| (eyes.screen)(*c).distance(at);
                let c = edit.face.tris.iter().take(MOST_TRIANGLES).flatten().min_by(|a, b| near(a).total_cmp(&near(b)))?;
                (near(c) <= REACH).then(|| edit.face.nearest_to(edit.face.flat(*c), q))
            });
            edit.drag(q, corner, stepped);
        }
        if ui.input(|i| !i.pointer.primary_down()) {
            edit.held = None;
            self.align_material_apply();
        }
    }

    /// The face as it is edited, put in the model.
    fn align_material_apply(&mut self) {
        let Some(edit) = self.aligning.edit.as_ref() else { return };
        let params = edit.face.params();
        self.run("align_material", params);
        // Refused, the face is what the model has.
        if let Some(edit) = self.aligning.edit.as_mut() {
            edit.seen = None;
        }
        self.align_material_refresh();
    }

    /// Finish: what was done to the face is one undo step.
    pub(crate) fn finish_align_material(&mut self) {
        self.align_material_done();
        self.set_tool(Tool::Modify);
    }

    /// The edit let go of as it stands: Finish, or another tool taken.
    pub(crate) fn align_material_done(&mut self) {
        if let Some(edit) = self.aligning.edit.take() {
            self.session.squash(&edit.mark, "Align Material");
        }
        let ids = std::mem::take(&mut self.aligning).ids;
        if self.selection.is_empty() {
            self.selection = ids.into_iter().filter(|id| self.session.model.elements.contains_key(id)).collect();
        }
    }

    /// Cancel: the face as it was when it was picked.
    pub(crate) fn cancel_align_material(&mut self) {
        if let Some(edit) = self.aligning.edit.take() {
            let steps = self.session.steps_since(&edit.mark);
            if (0..steps).any(|_| self.run("undo", json!({})).is_none()) {
                return;
            }
        }
        self.finish_align_material();
    }

    /// Esc: a drag let go of, else the edit cancelled. Whether the tool took it.
    pub(crate) fn align_material_escape(&mut self) -> bool {
        if self.tool != Tool::AlignMaterial {
            return false;
        }
        if let Some(edit) = self.aligning.edit.as_mut()
            && edit.held.take().is_some()
        {
            edit.seen = None;
            self.align_material_refresh();
        } else {
            self.cancel_align_material();
        }
        true
    }

    /// The Options Bar: the angle and the scale typed, and the face put back as it was made.
    pub(crate) fn align_material_options(&mut self, ui: &mut Ui) {
        let Some(edit) = self.aligning.edit.as_mut() else {
            ui.label(t("Click a face of the selection"));
            return;
        };
        let mut typed = false;
        for (label, field, now) in [(t("Angle:"), &mut edit.angle, edit.face.angle), (t("Scale:"), &mut edit.scale, edit.face.scale)] {
            let l = ui.label(label);
            let mut text = field.clone().unwrap_or_else(|| plain(now));
            let r = ui.add(TextEdit::singleline(&mut text).desired_width(56.0)).labelled_by(l.id);
            if r.changed() {
                *field = Some(text);
            }
            typed |= r.lost_focus() && field.is_some();
        }
        ui.separator();
        let tip = t("The face's material as it was before it was aligned: from where the material itself puts it, at its own size");
        let reset = ui.add_enabled(edit.face.told, egui::Button::new(t("Reset"))).on_hover_text(tip).clicked();
        if typed {
            let read = |field: &mut Option<String>, now: f64| match field.take() {
                Some(text) => text.trim().trim_end_matches('°').replace(',', ".").parse::<f64>().ok().filter(|v| v.is_finite()),
                None => Some(now),
            };
            let (angle, scale) = (read(&mut edit.angle, edit.face.angle), read(&mut edit.scale, edit.face.scale));
            match (angle, scale.filter(|k| (0.01..=100.0).contains(k))) {
                (Some(angle), Some(scale)) => {
                    edit.face = edit.face.aligned(edit.face.start, angle, scale);
                    self.align_material_apply();
                }
                (None, _) => self.align_material_error(t("Angle: a number of degrees").to_string()),
                (_, None) => self.align_material_error(t("Scale: a number from 0.01 to 100").to_string()),
            }
        } else if reset {
            let params = json!({"id": edit.face.id, "at": edit.face.at, "normal": edit.face.normal, "reset": true});
            self.run("align_material", params);
            self.align_material_refresh();
        }
    }

    fn align_material_error(&mut self, text: String) {
        self.status = Status { text, error: true, folders: Vec::new() };
    }

    fn paint_align_material(&self, p: &Painter, screen: &dyn Fn(P3) -> Pos2) {
        let ink = canvas_pal();
        if let Some(face) = &self.aligning.hover {
            light(p, face, screen, ink.hover.gamma_multiply(0.35));
        }
        let (Some(edit), Some([start, end])) = (&self.aligning.edit, self.aligning.gizmo()) else { return };
        light(p, &edit.face, screen, ink.accent.gamma_multiply(if edit.held.is_some() { 0.18 } else { 0.08 }));
        // While it is dragged, where the tiles of the picture would fall; let go, the model shows them.
        if edit.held.is_some() {
            for s in edit.face.tiles(MOST_TILES) {
                let [a, b] = s.map(screen);
                if a.is_finite() && b.is_finite() {
                    p.line_segment([a, b], Stroke::new(1.0, ink.accent.gamma_multiply(0.7)));
                }
            }
        }
        let (a, b) = (screen(start), screen(end));
        if !a.is_finite() || !b.is_finite() {
            return;
        }
        // On a round face the line runs round it.
        const PARTS: usize = 16;
        let line: Vec<Pos2> = (0..=PARTS)
            .map(|k| screen(edit.face.point(edit.face.start + edit.way() * (edit.long * k as f64 / PARTS as f64))))
            .filter(|q| q.is_finite())
            .collect();
        p.line(line.clone(), Stroke::new(5.0, ink.surface));
        p.line(line, Stroke::new(2.0, ink.accent));
        p.circle(a, 6.0, ink.surface, Stroke::new(2.0, ink.accent));
        p.circle_filled(a, 2.0, ink.accent);
        p.circle(b, 5.0, ink.accent, Stroke::new(1.5, ink.surface));
        let words = format!("{}°  × {}", plain(edit.face.angle), plain(edit.face.scale));
        crate::canvas::tag(p, b + egui::vec2(10.0, -10.0), egui::Align2::LEFT_BOTTOM, words);
    }
}

/// `v` with two decimals at most.
fn plain(v: f64) -> String {
    let v = (v * 100.0).round() / 100.0;
    format!("{}", if v == 0.0 { 0.0 } else { v })
}

/// The face's own surface tinted.
fn light(p: &Painter, face: &Face, screen: &dyn Fn(P3) -> Pos2, fill: egui::Color32) {
    let mut mesh = egui::Mesh::default();
    for t in face.tris.iter().take(MOST_TRIANGLES) {
        let at = t.map(screen);
        if at.iter().all(|q| q.is_finite()) {
            let k = mesh.vertices.len() as u32;
            at.iter().for_each(|q| mesh.colored_vertex(*q, fill));
            mesh.add_triangle(k, k + 1, k + 2);
        }
    }
    p.add(mesh);
}
