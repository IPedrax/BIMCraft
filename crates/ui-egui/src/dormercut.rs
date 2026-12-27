//! Architecture > Dormer Cut (under Dormer on the ribbon), in a plan and in the 3D view: click the main roof, then the dormer's, then each side of the hole: a
//! wall on the side the main roof stops at, the sloped lines where the two roofs meet, and the main roof's edge where the dormer
//! breaks through it. A strip lights what a click would take and stays on what is picked; the hole's outline shows as soon as the
//! picks close it, and Enter, Finish or a click on empty space cuts it. What is under the cursor, and what the picks make, is the
//! core's (`dormer_cut/pick.rs`); this holds the picks, paints them and runs the one `dormer_cut` command.
//!
//! A cut is picked in the 3D view by its outline, and from its roofs and walls with Edit Dormer Cut; its Properties list its
//! roofs and each wall with its face and offset, and Edit Dormer Cut goes back to the picking.

use std::sync::Arc;

use bimcraft_core::dormer_cut::pick::{self, Aim, How, Picking};
use bimcraft_core::dormer_cut::{Along, CATEGORY, DormerCut};
use bimcraft_core::geom::P2;
use bimcraft_core::ids::Id;
use bimcraft_core::model::{Element, Model};
use bimcraft_core::walls::Face;
use egui::{self, Pos2, Response, Stroke, TextEdit, Ui, vec2};
use serde_json::{Value, json};

use crate::icons::Icon;
use crate::lang::{t, tf};
use crate::properties::{grid, group_header, link};
use crate::style::{canvas_pal, pal};
use crate::{BimApp, Sheet, Status, Tool, big_button, menu_row};
use bimcraft_i18n::msg;

/// Dormer Cut's name: on the ribbon a row of Dormer's drop-down, a button of its own in the panel's list and the palette.
pub(crate) const CUT_TOOL: &str = msg!("Dormer Cut");
pub(crate) const CUT_TIP: &str = msg!(
    "Dormer Cut: open a main roof under a dormer of your own walls and roof; click the main roof, the dormer's roof, then each side of the hole"
);
pub(crate) const DORMER_TIP: &str = msg!("Dormer: click a roof's slope where its front wall goes; the roof opens under it");

type P3 = [f64; 3];

/// How near a line the cursor takes it, in points.
const REACH: f64 = 10.0;
/// How near its outline a click picks a cut, in points.
const ON_OUTLINE: f64 = 5.0;

/// The Dormer Cut tool: its picks, what the cursor is on, and its Options Bar.
#[derive(Default)]
pub(crate) struct DormerCutting {
    pub(crate) picks: Picking,
    pub(crate) aim: Option<Aim>,
    pub(crate) core: bool,
    pub(crate) offset: String,
    /// Space: the next wall alone taken on its other side, for a face the view can't be clicked on.
    pub(crate) flip: bool,
    /// Finish was asked with a side open: the open sides light until the next pick.
    asked: bool,
    /// The pick just taken, while the cursor is still on it: it isn't shown as one a click would take out.
    just: Option<Aim>,
    /// The model the picks were worked out on.
    seen: Option<Arc<Model>>,
    /// The selected cut as it shows, kept until the model or the selection changes.
    shown: Option<(Arc<Model>, Id, Shown)>,
}

/// A cut's outline, and each wall's face toward the dormer.
type Shown = Arc<(Vec<Vec<P3>>, Vec<Face>)>;

impl BimApp {
    /// What to click next, said where a click took nothing.
    fn dormer_say_next(&mut self) {
        self.status = Status { text: t(self.dormer_cut_prompt()).to_string(), error: false, folders: Vec::new() };
    }

    fn error(&mut self, text: String) {
        self.status = Status { text, error: true, folders: Vec::new() };
    }

    /// The Options Bar's Finish or Core, Offset and the side Space turned; none while the Offset isn't a length.
    fn dormer_how(&self) -> Option<How> {
        let offset = match self.dormer_cut.offset.trim() {
            "" => Some(0.0),
            text => self.session.model.units.parse(text),
        };
        Some(How { core: self.dormer_cut.core, offset: offset?, flip: self.dormer_cut.flip })
    }

    /// The picks worked out again where the model changed under them.
    fn dormer_refresh(&mut self) {
        let m = Arc::clone(&self.session.model);
        let cut = &mut self.dormer_cut;
        if cut.seen.as_ref().is_none_or(|s| !Arc::ptr_eq(s, &m)) {
            if cut.seen.is_some() {
                cut.picks.refresh(&m);
            }
            cut.seen = Some(m);
        }
    }

    /// What a click at `at` in a plan of `level` would take: `wall` the wall under the cursor, `mm` how many a point is.
    pub(crate) fn dormer_hover_plan(&mut self, level: Id, at: Option<P2>, wall: Option<Id>, mm: f64) {
        if self.tool != Tool::DormerCut {
            return;
        }
        self.dormer_refresh();
        let how = self.dormer_how().unwrap_or_default();
        self.dormer_cut.aim = at.and_then(|q| self.dormer_cut.picks.aim_plan(&self.session.model, level, q, wall, REACH * mm, how));
    }

    /// What a click at pixel `at` of the 3D view would take.
    pub(crate) fn dormer_hover_3d(&mut self, at: Option<(f64, f64)>) {
        if self.tool != Tool::DormerCut {
            return;
        }
        self.dormer_refresh();
        let how = self.dormer_how().unwrap_or_default();
        self.dormer_cut.aim = at.zip(self.orbit.camera()).and_then(|(at, cam)| {
            let hit = self.orbit.under(at);
            self.dormer_cut.picks.aim_3d(&self.session.model, &cam, at, hit, REACH * self.orbit.pixels(), how)
        });
    }

    /// A click of the tool, `on` whatever is under it: the pick lit taken; on empty space, the cut finished.
    pub(crate) fn dormer_cut_click(&mut self, on_something: bool) {
        if self.dormer_how().is_none() {
            self.error(tf("Offset: a number in {}", &[self.session.model.units.name()]));
            return;
        }
        let Some(aim) = self.dormer_cut.aim.clone() else {
            if !on_something && self.dormer_cut.picks.has_roofs() {
                self.dormer_cut_finish();
            } else {
                self.dormer_say_next();
            }
            return;
        };
        self.dormer_cut.asked = false;
        let m = Arc::clone(&self.session.model);
        match self.dormer_cut.picks.click(&m, &aim) {
            Ok(()) => self.status = Status::default(),
            Err(why) => self.error(why),
        }
        // Space is for one wall: left on, it would turn the next ones unseen.
        if matches!(aim, Aim::Wall(_)) {
            self.dormer_cut.flip = false;
        }
        self.dormer_cut.just = Some(aim);
    }

    /// What to click next.
    pub(crate) fn dormer_cut_prompt(&self) -> &'static str {
        let picks = &self.dormer_cut.picks;
        if picks.is_empty() {
            msg!("Click the main roof, the one to cut.")
        } else if !picks.has_roofs() {
            msg!("Click the dormer's roof. Esc twice cancels.")
        } else if picks.closed() {
            msg!("The cut is closed: Enter, Finish or a click on empty space cuts the roof. Click a pick again to take it out.")
        } else if picks.walls.is_empty() {
            msg!(
                "Click each dormer wall on the side the main roof stops at, inside or outside. Space takes the other side. Esc twice cancels."
            )
        } else {
            msg!(
                "Click the other walls, then the sloped lines where the two roofs meet, and the main roof's eave if the dormer breaks through it."
            )
        }
    }

    /// Enter, Finish or a click on empty space: the main roof opened, or which side is still open.
    pub(crate) fn dormer_cut_finish(&mut self) {
        let m = Arc::clone(&self.session.model);
        let picks = &self.dormer_cut.picks;
        if !picks.has_roofs() || picks.walls.is_empty() {
            self.dormer_say_next();
            return;
        }
        if let Some(why) = picks.trouble() {
            let text = why.to_string();
            self.error(text);
            return;
        }
        if !picks.closed() {
            let open = picks.open_sides();
            let has = |f: fn(&Along) -> bool| open.iter().any(|(_, _, a)| f(a));
            let mut wants: Vec<&str> = Vec::new();
            if has(|a| *a == Along::DormerEdge) {
                wants.push(t("a dormer wall"));
            }
            if has(|a| matches!(a, Along::RoofEdge(_))) {
                wants.push(t("the main roof's edge, or a wall short of it"));
            }
            if has(|a| *a == Along::Meeting) {
                wants.push(t("the sloped line where the two roofs meet"));
            }
            let text = tf("The cut is still open on the sides lit in red: click {}.", &[&wants.join("; ")]);
            self.dormer_cut.asked = true;
            self.error(text);
            return;
        }
        let Some(params) = picks.params(&m) else { return };
        if let Some(made) = self.run("dormer_cut", params) {
            let id = made.get("id").and_then(Value::as_u64);
            self.dormer_cut.picks = Picking::default();
            self.set_tool(Tool::Modify);
            self.selection = id.into_iter().collect();
        }
    }

    /// Esc: the picks let go of first, the tool staying on; whether it did.
    pub(crate) fn dormer_cut_escape(&mut self) -> bool {
        if self.tool != Tool::DormerCut || self.dormer_cut.picks.is_empty() {
            return false;
        }
        // An edit goes back to the cut as it was.
        if let Some(id) = self.dormer_cut.picks.editing.and_then(|g| self.session.model.elements.id(g)) {
            self.set_tool(Tool::Modify);
            self.selection = vec![id];
        }
        self.dormer_cut.picks = Picking::default();
        self.dormer_cut.asked = false;
        self.status = Status::default();
        true
    }

    /// Backspace: the last pick taken back.
    pub(crate) fn dormer_cut_back(&mut self) {
        let m = Arc::clone(&self.session.model);
        self.dormer_cut.picks.step_back(&m);
        self.dormer_cut.asked = false;
        self.status = Status::default();
    }

    /// The tool started afresh: nothing picked, the Options Bar as its defaults.
    pub(crate) fn dormer_cut_begin(&mut self) {
        self.dormer_cut = DormerCutting::default();
    }

    /// Edit Dormer Cut: back to picking the sides of cut `id`.
    pub(crate) fn edit_dormer_cut(&mut self, id: Id) {
        let Some(picks) = Picking::of(&self.session.model, id) else { return };
        self.set_tool(Tool::DormerCut);
        self.dormer_cut.picks = picks;
        self.dormer_cut.seen = Some(Arc::clone(&self.session.model));
    }

    /// The cuts what is selected belongs to: a cut itself, or those of a roof or a wall.
    fn dormer_cuts_selected(&self) -> Vec<Id> {
        let m = &self.session.model;
        let &[id] = self.selection.as_slice() else { return Vec::new() };
        if !matches!(m.elements.get(id), Some(Element::DormerCut(_) | Element::Roof(_) | Element::Wall(_))) {
            return Vec::new();
        }
        let g = m.guid(id);
        m.elements
            .iter()
            .filter(|(c, e)| match e {
                Element::DormerCut(d) => **c == id || d.roof == g || d.dormer == g || d.walls.iter().any(|w| w.wall == g),
                _ => false,
            })
            .map(|(c, _)| *c)
            .collect()
    }

    /// The one cut Edit Dormer Cut would edit, if there is just one.
    pub(crate) fn dormer_cut_in_hand(&self) -> Option<Id> {
        match self.dormer_cuts_selected().as_slice() {
            [cut] => Some(*cut),
            _ => None,
        }
    }

    /// Dormer's drop-down on the ribbon, as Wall's and Roof's: a caret by its name, which a click on the name opens. Its rows are
    /// Dormer and Dormer Cut, each the tool. True when the click was the drop-down's, not the tool's.
    pub(crate) fn dormer_drop_down(&mut self, ui: &mut Ui, r: &Response) -> bool {
        let caret = egui::pos2(r.rect.right() - 7.0, r.rect.bottom() - 9.0);
        let ink = if r.hovered() { pal().accent } else { pal().muted };
        ui.painter().add(egui::Shape::convex_polygon(
            vec![caret + vec2(-3.5, -2.0), caret + vec2(3.5, -2.0), caret + vec2(0.0, 2.0)],
            ink,
            Stroke::NONE,
        ));
        let on_name = r.clicked() && r.interact_pointer_pos().is_some_and(|p| p.y > r.rect.center().y + r.rect.height() * 0.1);
        if on_name {
            egui::Popup::open_id(ui.ctx(), egui::Popup::default_response_id(r));
        }
        let mut picked = None;
        egui::Popup::menu(r).open_memory(None).show(|ui| {
            ui.set_min_width(170.0);
            ui.set_max_width(220.0);
            if menu_row(ui, Icon::Dormer, "Dormer", DORMER_TIP).clicked() {
                picked = Some(Tool::Dormer);
            }
            if menu_row(ui, Icon::DormerCut, CUT_TOOL, CUT_TIP).clicked() {
                picked = Some(Tool::DormerCut);
            }
        });
        if let Some(tool) = picked {
            self.set_tool(tool);
        }
        on_name
    }

    /// The contextual tab's Dormer Cut panel, with a cut or what it is made of selected.
    pub(crate) fn dormer_cut_panel(&mut self, ui: &mut Ui) {
        if self.tool != Tool::Modify || self.fascia_in_hand().is_some() {
            return;
        }
        let Some(cut) = self.dormer_cut_in_hand() else { return };
        crate::ribbon::panel(ui, CUT_TOOL, |ui| {
            let tip = msg!("Edit Dormer Cut: pick the sides of the hole again");
            if big_button(ui, Icon::DormerCut, msg!("Edit Dormer Cut"), false, tip).clicked() {
                self.edit_dormer_cut(cut);
            }
        });
    }

    /// The Options Bar while the sides are picked.
    pub(crate) fn dormer_cut_options(&mut self, ui: &mut Ui) {
        let none = self.session.model.units.length(0.0);
        let cut = &mut self.dormer_cut;
        ui.label(t("Cut to:"));
        let tip = t("The main roof stops at the wall's finished face");
        ui.radio_value(&mut cut.core, false, t("Face of Finish")).on_hover_text(tip);
        let tip = t("The main roof stops at the face of the wall's studs");
        ui.radio_value(&mut cut.core, true, t("Face of Core")).on_hover_text(tip);
        ui.separator();
        let l = ui.label(t("Offset:"));
        let edit = TextEdit::singleline(&mut cut.offset).desired_width(70.0).hint_text(none).id(egui::Id::unique("dormer-cut-offset"));
        ui.add(edit).labelled_by(l.id).on_hover_text(t("How far past the face the next wall you click stops the roof"));
    }

    /// Cancel on the ribbon or the Options Bar: the picks and the tool let go, a cut being edited as it was and selected.
    pub(crate) fn dormer_cut_cancel(&mut self) {
        self.dormer_cut_escape();
        self.set_tool(Tool::Modify);
    }

    /// What the tool shows over a view: the roofs picked, the sides picked and the one under the cursor, the hole once closed.
    /// With the tool off, a selected cut's outline.
    pub(crate) fn paint_dormer_cut(&mut self, p: &egui::Painter, screen: &dyn Fn(P3) -> Pos2) {
        let pal = canvas_pal();
        let line = |points: &[P3], closed: bool, width: f32, ink: egui::Color32| {
            let mut at: Vec<Pos2> = points.iter().map(|q| screen(*q)).collect();
            if closed {
                at.extend(at.first().copied());
            }
            for s in at.windows(2).filter(|s| s.iter().all(|q| q.is_finite())) {
                p.line_segment([s[0], s[1]], Stroke::new(width, ink));
            }
        };
        let strip = |points: &[P3], ink: egui::Color32| {
            line(points, false, 12.0, ink.gamma_multiply(0.3));
            line(points, false, 6.0, ink);
        };
        if self.tool != Tool::DormerCut {
            let Some(shown) = self.dormer_cut_shown() else { return };
            shown.0.iter().for_each(|r| line(r, true, 12.0, pal.hover.gamma_multiply(0.3)));
            shown.0.iter().for_each(|r| line(r, true, 3.0, pal.accent));
            return;
        }
        if self.dormer_cut.just != self.dormer_cut.aim {
            self.dormer_cut.just = None;
        }
        let (m, cut) = (&self.session.model, &self.dormer_cut);
        // In 3D the dormer roof's lies inside the main roof: once both are picked, what matters is where they meet.
        if self.sheet != Sheet::View3D || !cut.picks.has_roofs() {
            cut.picks.footprints().iter().for_each(|r| line(r, true, 1.5, pal.accent));
        }
        cut.picks.lit().iter().for_each(|l| strip(l, pal.accent));
        cut.picks.outline().iter().for_each(|r| line(r, true, 3.0, pal.accent));
        if cut.asked {
            for (a, b, _) in cut.picks.open_sides() {
                line(&cut.picks.lift(m, &[a, b]), false, 4.0, pal.error);
            }
        }
        match &cut.aim {
            Some(Aim::Roof(g)) => pick::footprint(m, *g).iter().for_each(|r| line(r, true, 4.0, pal.hover)),
            Some(aim) if cut.just.as_ref() == Some(aim) => {}
            // The pick a click would take out, in the error colour.
            Some(aim) => strip(&cut.picks.strip(m, aim), if cut.picks.picked().contains(aim) { pal.error } else { pal.hover }),
            None => {}
        }
    }

    /// The one cut selected as it shows, worked out once for a model.
    fn dormer_cut_shown(&mut self) -> Option<Shown> {
        let &[id] = self.selection.as_slice() else { return None };
        let m = &self.session.model;
        let Some(Element::DormerCut(c)) = m.elements.get(id) else { return None };
        if let Some((_, _, s)) = self.dormer_cut.shown.as_ref().filter(|(on, of, _)| *of == id && Arc::ptr_eq(on, m)) {
            return Some(Arc::clone(s));
        }
        let s: Shown = Arc::new((pick::shown(m, c), bimcraft_core::dormer_cut::inner_faces(m, c)));
        self.dormer_cut.shown = Some((Arc::clone(m), id, Arc::clone(&s)));
        Some(s)
    }

    /// The cut a Modify click at pixel `at` of the 3D view picks: one whose outline is under it.
    pub(crate) fn dormer_cut_under(&self, at: (f64, f64)) -> Option<Id> {
        let (cam, (_, hit)) = (self.orbit.camera()?, self.orbit.under(at)?);
        pick::cut_at(&self.session.model, &cam, at, hit, ON_OUTLINE * self.orbit.pixels())
    }

    /// A selected cut's Properties: the two roofs, then each wall with the face and the offset the main roof stops at.
    pub(crate) fn dormer_cut_properties(&mut self, ui: &mut Ui) -> bool {
        let m = Arc::clone(&self.session.model);
        let &[id] = self.selection.as_slice() else { return false };
        let Some(Element::DormerCut(c)) = m.elements.get(id) else { return false };
        if self.tool == Tool::DormerCut {
            return false;
        }
        let units = m.units;
        let inner = self.dormer_cut_shown();
        let category = crate::lang::category(CATEGORY, false);
        // A cut has no types to choose from.
        crate::properties::selector_card(ui, Icon::DormerCut, &category, "", &[]);
        ui.label(format!("{} (1)", crate::lang::category(CATEGORY, true)));
        let mut select = None;
        let mut change: Option<DormerCut> = None;
        group_header(ui, t("Roofs"), true);
        grid(ui, ("dormer-cut", id), |ui| {
            for (label, g) in [(t("Main Roof"), c.roof), (t("Dormer Roof"), c.dormer)] {
                ui.label(label);
                if let Some(roof) = m.elements.id(g)
                    && link(ui, &m, roof)
                {
                    select = Some(roof);
                }
                ui.end_row();
            }
        });
        group_header(ui, t("Dimensions"), true);
        grid(ui, ("dormer-cut-size", id), |ui| {
            ui.label(t("Area"));
            let area: f64 = c.outline.iter().map(|r| bimcraft_core::geom::area(r).abs()).sum();
            ui.label(area_said(&m, area));
            ui.end_row();
        });
        let walls = c.walls.len().to_string();
        for (i, w) in c.walls.iter().enumerate() {
            group_header(ui, &tf("Wall {} of {}", &[&(i + 1).to_string(), &walls]), true);
            grid(ui, ("dormer-cut-wall", id, i), |ui| {
                ui.label(crate::lang::category("wall", false));
                if let Some(wall) = m.elements.id(w.wall)
                    && link(ui, &m, wall)
                {
                    select = Some(wall);
                }
                ui.end_row();
                let l = ui.label(t("Face"));
                let mut face = w.face;
                let inside = inner.as_ref().and_then(|s| s.1.get(i).copied()).unwrap_or(Face::InteriorFinish);
                let face_name = |f: Face| face_name(f, inside);
                let cored = m.wall(w.wall).is_some_and(|w| bimcraft_core::walls::core_faces(&m, w).is_some());
                let r = egui::ComboBox::from_id_salt(("dormer-cut-face", id, i)).selected_text(face_name(face)).show_ui(ui, |ui| {
                    for f in [inside, inside.flipped(), inside.with_core(true), inside.flipped().with_core(true)] {
                        if cored || !f.is_core() {
                            ui.selectable_value(&mut face, f, face_name(f));
                        }
                    }
                });
                r.response.labelled_by(l.id);
                if face != w.face {
                    let mut next = c.clone();
                    next.walls[i].face = face;
                    change = Some(next);
                }
                ui.end_row();
                let l = ui.label(t("Offset"));
                if let Some(typed) = self.field(ui, id, &format!("dormer-cut-{i}"), units.length(w.offset), l.id, "") {
                    match units.parse(&typed) {
                        Some(mm) => {
                            let mut next = c.clone();
                            next.walls[i].offset = mm;
                            change = Some(next);
                        }
                        None => self.error(tf("`{}` is not a value here", &[typed.trim()])),
                    }
                }
                ui.end_row();
            });
        }
        if !c.edges.is_empty() {
            group_header(ui, t("Eaves"), true);
        }
        for e in &c.edges {
            ui.label(tf("Out through edge {} of the main roof", &[&(e.edge + 1).to_string()]));
            if e.offset > 0.0 {
                ui.label(tf("Stops {} short of it", &[&units.length(e.offset)]));
            }
        }
        if let Some(next) = change {
            let walls: Vec<Value> =
                next.walls.iter().map(|w| json!({"wall": m.shown(w.wall), "face": w.face, "offset": w.offset})).collect();
            self.run("dormer_cut", json!({"id": id, "walls": walls}));
        }
        if let Some(other) = select {
            self.selection = vec![other];
        }
        true
    }
}

/// A wall's face as Properties names it: inside or outside the dormer, as it was picked, whichever way the wall was drawn.
/// `inside` is its finish face toward the dormer.
fn face_name(face: Face, inside: Face) -> &'static str {
    match (face.with_core(false) == inside, face.is_core()) {
        _ if face == Face::Centre => t("Wall Centre Line"),
        (true, false) => t("Inside, Finish"),
        (false, false) => t("Outside, Finish"),
        (true, true) => t("Inside, Core"),
        (false, true) => t("Outside, Core"),
    }
}

/// A plan area as the project shows it.
fn area_said(m: &Model, mm2: f64) -> String {
    let (area, unit) = m.area(mm2);
    format!("{area:.2} {unit}")
}
