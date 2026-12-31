//! Creepers in the window ([planting](../../../../docs/areas/planting.md#creepers)): Site > Landscape's Creeper, an outline
//! sketched on the level of a plan or on the 3D view's work plane at any angle, covered with the leaves of a climbing plant
//! as the Options Bar says. Placing a plant that climbs, one of the Plant Database's too, begins the same sketch.

use bimcraft_core::geom::P2;
use bimcraft_core::model::{Element, Id};
use bimcraft_core::site::creeper::{DENSITY, LEAF, climbs};
use bimcraft_core::walls;
use bimcraft_core::workplane::{self, Frame};
use bimcraft_i18n::msg;
use egui::{TextEdit, Ui};
use serde_json::{Value, json};

use crate::lang::{t, tf};
use crate::sketch::Of;
use crate::sketch3d::Surface;
use crate::{BimApp, Icon, Sheet, Status};

/// What a new creeper takes from the Options Bar, as typed.
#[derive(Default)]
pub(crate) struct CreeperOptions {
    /// Its plant, (family, type); none, the project's first climber or common ivy.
    pub(crate) plant: Option<(String, String)>,
    /// Leaves a square metre.
    pub(crate) density: String,
    pub(crate) leaf: String,
}

/// The face a sketch on `frame` lies on: a level plane as any level's sketch, in plan coordinates; another in its own.
fn face(frame: Frame) -> Surface {
    match in_plan(&frame) {
        true => Surface::Plan(walls::Plane::flat(frame.origin[2])),
        false => Surface::Profile(frame),
    }
}

/// Whether `frame`'s coordinates are the plan's own.
fn in_plan(frame: &Frame) -> bool {
    workplane::is_level(frame) && frame.normal[2] > 0.0 && frame.origin[0].abs() < 1e-9 && frame.origin[1].abs() < 1e-9
}

impl BimApp {
    /// Whether what is sketched is a new creeper.
    pub(crate) fn sketching_creeper(&self) -> bool {
        matches!(self.sketch.as_ref().map(|s| s.of), Some(Of::Creeper(_)))
    }

    /// Site > Landscape > Creeper.
    pub(crate) fn creeper_button(&mut self, ui: &mut Ui) {
        let tip = msg!(
            "Creeper: draw an area and it is covered with the leaves of a climbing plant, as many a square metre as the Options Bar says. In the 3D view it is drawn on the work plane at any angle: a wall's face, a roof, a reference plane. It is one element, changed in Properties and by Edit Boundary"
        );
        let on = self.sketching_creeper();
        if crate::stacked_button(ui, Icon::Creeper, "Creeper", on, tip).clicked() {
            self.start_creeper(None);
        }
    }

    /// A new creeper of `plant` begun: on the level of the plan on screen, else on the 3D view's work plane.
    pub(crate) fn start_creeper(&mut self, plant: Option<(String, String)>) {
        if plant.is_some() {
            self.site.creeper.plant = plant;
        }
        if self.sketching_creeper() {
            return;
        }
        if let Some(level) = self.plan_level() {
            self.start_sketch(Of::Creeper(level), Vec::new());
            return;
        }
        if self.sheet != Sheet::View3D {
            self.open_sheet(Sheet::View3D);
        }
        match self.creeper_plane() {
            Ok((level, frame)) => {
                self.start_sketch(Of::Creeper(level), Vec::new());
                if let Some(sk) = &mut self.sketch {
                    sk.frame = Some(frame);
                }
            }
            Err(text) => self.status = Status { text, error: true, folders: Vec::new() },
        }
    }

    /// The 3D view's work plane, and the level a sketch on it snaps to what is on.
    fn creeper_plane(&self) -> Result<(Id, Frame), String> {
        let m = &self.session.model;
        let frame = m.work_plane(m.default_3d()).resolve(m)?;
        // One facing up as the level's plan has it, so its lines snap to what the plan shows.
        let frame = if workplane::is_level(&frame) && frame.normal[2] > 0.0 { Frame::flat(frame.origin[2]) } else { frame };
        let levels = m.levels();
        let under = levels.iter().rev().find(|(_, l)| l.elevation <= frame.origin[2] + 1.0).or(levels.first());
        under.map(|(id, _)| (*id, frame)).ok_or_else(|| t("the model has no levels").to_string())
    }

    /// The work plane set while a new creeper has no line yet: it is drawn there.
    pub(crate) fn creeper_follows_plane(&mut self) {
        let empty = self.sketch.as_ref().is_some_and(|sk| matches!(sk.of, Of::Creeper(_)) && sk.frame.is_some() && sk.lines.is_empty());
        if !empty {
            return;
        }
        if let Ok((level, frame)) = self.creeper_plane()
            && let Some(sk) = &mut self.sketch
        {
            (sk.of, sk.frame) = (Of::Creeper(level), Some(frame));
        }
    }

    /// The face the sketch of a creeper lies on in the 3D view: a new one's, or of the one whose outline is edited.
    pub(crate) fn creeper_face(&self) -> Option<Surface> {
        let sk = self.sketch.as_ref()?;
        match sk.of {
            Of::Creeper(_) => sk.frame.map(face),
            Of::Edit(id) => self.creeper_frame(id).map(face),
            _ => None,
        }
    }

    /// The plane creeper `id` is on.
    fn creeper_frame(&self, id: Id) -> Option<Frame> {
        let m = &self.session.model;
        match m.elements.get(id)? {
            Element::Creeper(x) => Some(x.frame(m)),
            _ => None,
        }
    }

    /// Edit Boundary on creeper `id`: a plan shows the lines of one lying level; any other is edited in the 3D view, faced.
    pub(crate) fn face_creeper(&mut self, id: Id) {
        let Some(frame) = self.creeper_frame(id) else { return };
        if self.sheet == Sheet::View3D || (self.plan_level().is_some() && in_plan(&frame)) {
            return;
        }
        let m = &self.session.model;
        let Some(Element::Creeper(x)) = m.elements.get(id) else { return };
        let far = f64::INFINITY;
        let (lo, hi) = x
            .boundary
            .iter()
            .fold((P2(far, far), P2(-far, -far)), |(a, b), q| (P2(a.0.min(q.0), a.1.min(q.1)), P2(b.0.max(q.0), b.1.max(q.1))));
        self.open_sheet(Sheet::View3D);
        let (width, height) = match self.view_rect.is_positive() {
            true => ((self.view_rect.width() * self.orbit.ppp).max(1.0) as u32, (self.view_rect.height() * self.orbit.ppp).max(1.0) as u32),
            false => self.orbit.camera.map_or((800, 500), |c| (c.width, c.height)),
        };
        let n = frame.normal;
        self.orbit.camera = Some(bimcraft_core::view3d::Camera {
            oblique: None,
            azimuth: if workplane::is_level(&frame) { -90.0 } else { n[1].atan2(n[0]).to_degrees() },
            elevation: n[2].clamp(-1.0, 1.0).asin().to_degrees(),
            scale: (f64::from(width) / (hi.0 - lo.0).max(1000.0)).min(f64::from(height) / (hi.1 - lo.1).max(1000.0)) * 0.7,
            target: frame.point((lo + hi) * 0.5),
            width,
            height,
            lens: None,
        });
    }

    /// The Options Bar while a new creeper is sketched: its plant, its leaves, and in the 3D view the surface it is on.
    pub(crate) fn creeper_options(&mut self, ui: &mut Ui) {
        if !self.sketching_creeper() {
            return;
        }
        let m = &self.session.model;
        let units = m.units;
        let climber = |(f, ty): &(String, String)| m.families.get(f).is_some_and(|f| climbs(f, ty));
        let types: Vec<(String, String, String)> =
            self.plant_types().into_iter().filter(|(f, ty, _)| climber(&(f.clone(), ty.clone()))).collect();
        let now = self.creeper_plant();
        let shown = now.as_ref().map_or_else(
            || t("Common ivy (Hedera helix)").to_string(),
            |(f, ty)| types.iter().find(|(a, b, _)| (a, b) == (f, ty)).map_or_else(|| format!("{f}: {ty}"), |(_, _, s)| s.clone()),
        );
        let l = ui.label(t("Plant:"));
        let (mut picked, mut database) = (None, false);
        let r = egui::ComboBox::from_id_salt("creeper-plant").selected_text(shown).width(220.0).show_ui(ui, |ui| {
            for (f, ty, s) in &types {
                let on = now.as_ref().is_some_and(|(a, b)| (a, b) == (f, ty));
                if ui.selectable_label(on, s).clicked() {
                    picked = Some((f.clone(), ty.clone()));
                }
            }
            database = ui.selectable_label(false, t("From Database…")).clicked();
        });
        r.response.labelled_by(l.id);
        let o = &mut self.site.creeper;
        if picked.is_some() {
            o.plant = picked;
        }
        let l = ui.label(t("Density (leaves/m²):"));
        ui.add(TextEdit::singleline(&mut o.density).desired_width(48.0).hint_text(format!("{DENSITY}")))
            .labelled_by(l.id)
            .on_hover_text(t("How many leaves cover a square metre"));
        let l = ui.label(t("Leaf Size:"));
        ui.add(TextEdit::singleline(&mut o.leaf).desired_width(56.0).hint_text(units.length(LEAF)))
            .labelled_by(l.id)
            .on_hover_text(t("How long a leaf is; each one is a little larger or smaller"));
        if database {
            self.open_plant_database();
        }
        let Some((spatial, empty)) = self.sketch.as_ref().map(|sk| (sk.frame.is_some(), sk.lines.is_empty())) else { return };
        if spatial {
            let r = ui.add_enabled(empty, egui::Button::new(t("Pick Surface")));
            let r = r.on_hover_text(t("Click the face the creeper is drawn on: a wall's, a roof's, a column's. It becomes the work plane"));
            if r.on_disabled_hover_text(t("The lines drawn lie on the surface already picked: delete them to pick another")).clicked() {
                self.pick_work_surface();
            }
        }
    }

    /// The plant a new creeper is of: the one picked, else the project's first climber; none, common ivy.
    fn creeper_plant(&self) -> Option<(String, String)> {
        let m = &self.session.model;
        let there = |(f, ty): &(String, String)| m.families.get(f).is_some_and(|f| f.types.contains_key(ty));
        self.site.creeper.plant.clone().filter(there).or_else(|| bimcraft_core::site::creeper::first(m))
    }

    /// What Finish gives `creeper` for an outline sketched on `level`, or on the plane it was begun on. None, with the
    /// status saying why.
    pub(crate) fn creeper_params(&mut self, level: Id, lines: Value) -> Option<Value> {
        let refuse = |s: &mut Self, text: String| {
            s.status = Status { text, error: true, folders: Vec::new() };
            None
        };
        let mut p = json!({"sketch": lines});
        match self.sketch.as_ref().and_then(|sk| sk.frame) {
            Some(f) => p["plane"] = json!({"surface": {"point": f.origin, "normal": f.normal}}),
            None => p["level"] = json!(level),
        }
        if let Some((family, ty)) = self.creeper_plant() {
            p["plant"] = json!({"family": family, "type": ty});
        }
        let typed = self.site.creeper.density.trim().replace(',', ".");
        if !typed.is_empty() {
            match typed.parse::<f64>().ok().filter(|d| d.is_finite() && *d > 0.0) {
                Some(d) => p["density"] = json!(d),
                None => return refuse(self, tf("Density: `{}` is not a number of leaves a m²", &[&typed])),
            }
        }
        let typed = self.site.creeper.leaf.trim().to_string();
        if !typed.is_empty() {
            match self.session.model.units.parse(&typed).filter(|x| x.is_finite() && *x > 0.0) {
                Some(x) => p["leaf_size"] = json!(x),
                None => return refuse(self, tf("{}: `{}` is not a length", &[t("Leaf Size"), &typed])),
            }
        }
        Some(p)
    }

    /// Whether type `ty` of family `family` is a plant that climbs, which is drawn as a creeper and not placed at a point.
    pub(crate) fn climber(&self, family: &str, ty: &str) -> bool {
        self.session.model.families.get(family).is_some_and(|f| climbs(f, ty))
    }
}
