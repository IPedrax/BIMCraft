//! Creepers in the window ([planting](../../../../docs/areas/planting.md#creepers)): Site > Landscape's Creeper, an outline
//! sketched on the level of a plan or on the 3D view's work plane at any angle, covered with the leaves of a climbing plant
//! as its type says ([`CreeperRows`], its Type Properties). Placing a plant that climbs, one of the Plant Database's too, begins the same sketch.

use bimcraft_core::geom::P2;
use bimcraft_core::model::{Element, Id, Model};
use bimcraft_core::plants::database::{Query, search as search_plants};
use bimcraft_core::site::creeper::{self, LeafStyle, climbs};
use bimcraft_core::units::Units;
use bimcraft_core::walls;
use bimcraft_core::workplane::{self, Frame};
use bimcraft_i18n::msg;
use egui::{TextEdit, Ui};
use serde_json::{Value, json};

use crate::lang::{t, tf};
use crate::sketch::Of;
use crate::sketch3d::Surface;
use crate::typeprops::Table;
use crate::{BimApp, Icon, Sheet, Status};

/// A creeper type's own in Type Properties: its plant, its leaves, how they are drawn and what they are made of.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct CreeperRows {
    /// Its plant as `type` takes it, a planting family's type or a plant of the library by name, and as it is shown.
    plant: (Value, String),
    density: String,
    leaf_size: String,
    /// The leaf size's text as it opened, and the length it was.
    size_was: (String, f64),
    seed: String,
    leaves: LeafStyle,
    /// "" for its plant's own foliage.
    material: String,
    /// What is typed to find a plant by.
    search: String,
}

const STYLES: [(LeafStyle, &str); 2] = [(LeafStyle::Simple, msg!("Simple")), (LeafStyle::LowPoly, msg!("Low Poly"))];

impl CreeperRows {
    pub(crate) fn new(m: &Model, name: &str) -> Option<CreeperRows> {
        let t = m.types.creeper.get(name).or_else(|| m.types.creeper.values().next())?;
        let shown = crate::site::planting::plant_types(m)
            .into_iter()
            .find(|(f, ty, _)| (f, ty) == (&t.family, &t.type_name))
            .map_or_else(|| format!("{}: {}", t.family, t.type_name), |(_, _, shown)| shown);
        let size = m.field(t.leaf_size);
        Some(CreeperRows {
            plant: (json!({"family": t.family, "type": t.type_name}), shown),
            density: format!("{}", t.density),
            leaf_size: size.clone(),
            size_was: (size, t.leaf_size),
            seed: t.seed.to_string(),
            leaves: t.leaves,
            material: t.material.clone(),
            search: String::new(),
        })
    }

    /// Its rows in the table.
    pub(crate) fn show(&mut self, tb: &mut Table, m: &Model, materials: &[String]) {
        tb.group("Graphics");
        let options: Vec<String> = STYLES.iter().map(|(_, n)| t(n).to_string()).collect();
        let mut shown = STYLES.iter().find(|(s, _)| *s == self.leaves).map(|(_, n)| t(n).to_string()).unwrap_or_default();
        tb.pick(t("Leaves"), &mut shown, &options);
        self.leaves = STYLES.iter().find(|(_, n)| t(n) == shown).map_or(self.leaves, |(s, _)| *s);
        tb.group("Materials and Finishes");
        let plants = t(msg!("As its plant")).to_string();
        let options: Vec<String> = std::iter::once(plants.clone()).chain(materials.iter().cloned()).collect();
        let mut shown = if self.material.is_empty() { plants.clone() } else { self.material.clone() };
        tb.pick(t(msg!("Leaf Material")), &mut shown, &options);
        self.material = if shown == plants { String::new() } else { shown };
        tb.group("Planting");
        tb.row(t("Plant"), |ui, l| self.plant_picker(ui, l, m));
        tb.text_changed(t("Leaves per m²"), &mut self.density, "", "");
        tb.text_changed(t("Leaf Size"), &mut self.leaf_size, m.units.name(), "");
        tb.text_changed(t("Seed"), &mut self.seed, "", "");
    }

    /// The climbers of the project, then those of the plant databases and the library, found by a word of their names.
    fn plant_picker(&mut self, ui: &mut Ui, label: egui::Id, m: &Model) {
        let (mut picked, now) = (None, self.plant.1.clone());
        let search = &mut self.search;
        let r = egui::ComboBox::from_id_salt("creeper-type-plant")
            .selected_text(now.as_str())
            .width(ui.available_width())
            .height(320.0)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .show_ui(ui, |ui| {
                ui.add(TextEdit::singleline(search).hint_text(t("Search")).desired_width(f32::INFINITY));
                let word = search.trim().to_lowercase();
                let mut linked = std::collections::BTreeSet::new();
                for (f, ty, shown) in crate::site::planting::plant_types(m) {
                    let Some(family) = m.families.get(&f).filter(|x| climbs(x, &ty)) else { continue };
                    linked.extend(family.plants.get(&ty).and_then(|p| p.plant));
                    if shown.to_lowercase().contains(&word) && ui.selectable_label(shown == now, &shown).clicked() {
                        picked = Some((json!({"family": f, "type": ty}), shown));
                    }
                }
                let q = Query { text: search.clone(), habit: Some("climber".into()), ..Query::default() };
                for (e, _) in search_plants(m, &q).into_iter().filter(|(e, _)| !linked.contains(&e.guid)) {
                    if ui.selectable_label(e.botanical == now, &e.botanical).clicked() {
                        picked = Some((json!(e.guid), e.botanical.clone()));
                    }
                }
                if picked.is_some() {
                    ui.close();
                }
            });
        r.response.labelled_by(label);
        if let Some(plant) = picked {
            self.plant = plant;
        }
    }

    /// What the `type` command is given for them, or why what is typed is no number.
    pub(crate) fn params(&self, p: &mut Value, units: Units) -> Result<(), String> {
        let typed = self.density.trim().replace(',', ".");
        let density = typed.parse::<f64>().ok().filter(|d| d.is_finite());
        p["density"] = json!(density.ok_or_else(|| tf("{}: `{}` is not a number", &[t("Leaves per m²"), &typed]))?);
        let (text, was) = &self.size_was;
        let size = if *text == self.leaf_size { Some(*was) } else { units.parse(&self.leaf_size) };
        p["leaf_size"] = json!(size.ok_or_else(|| tf("{}: `{}` is not a length", &[t("Leaf Size"), &self.leaf_size]))?);
        let seed = self.seed.trim().parse::<u64>().ok();
        p["seed"] = json!(seed.ok_or_else(|| tf("{}: `{}` is not a number", &[t("Seed"), &self.seed]))?);
        p["plant"] = self.plant.0.clone();
        p["leaves"] = json!(self.leaves);
        p["material"] = if self.material.is_empty() { Value::Null } else { json!(self.material) };
        Ok(())
    }

    /// Its plant and its leaves, as its rows would set them.
    #[cfg(test)]
    pub(crate) fn set(&mut self, leaves: LeafStyle, material: &str) {
        (self.leaves, self.material) = (leaves, material.into());
    }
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
            "Creeper: draw an area and it is covered with the leaves of a climbing plant, as its type says: its plant, how many, how large and what of. In the 3D view it is drawn on the work plane at any angle: a wall's face, a roof, a reference plane. It is one element, changed in Properties and by Edit Boundary"
        );
        let on = self.sketching_creeper();
        if crate::stacked_button(ui, Icon::Creeper, "Creeper", on, tip).clicked() {
            self.start_creeper(None);
        }
    }

    /// A new creeper of `plant`'s type begun, or of the type in hand: on the level of the plan on screen, else on the 3D view's work plane.
    pub(crate) fn start_creeper(&mut self, plant: Option<(String, String)>) {
        self.pick_creeper_type(plant);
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

    /// The Options Bar while a new creeper is sketched: another climbing plant, and in the 3D view the surface it is on. Its
    /// type is the Type Selector's.
    pub(crate) fn creeper_options(&mut self, ui: &mut Ui) {
        if !self.sketching_creeper() {
            return;
        }
        let tip =
            t("Pick a climbing plant in the Plant Database, then Place This Plant: the creeper is of its type, made if there is none");
        if ui.button(t("From Database…")).on_hover_text(tip).clicked() {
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

    /// The creeper type a new creeper is of picked: `plant`'s, made if there is none; none said, the one in hand, or the
    /// starter one in a project with no creeper type yet.
    fn pick_creeper_type(&mut self, plant: Option<(String, String)>) {
        let m = &self.session.model;
        let (name, there, plant) = match plant {
            Some(plant) => {
                let (name, there) = creeper::name_for(m, &plant);
                (name, there, json!({"family": plant.0, "type": plant.1}))
            }
            None if m.types.creeper.is_empty() => (creeper::DEFAULT_TYPE.to_string(), false, json!(creeper::DEFAULT_TYPE)),
            None => return,
        };
        if there || self.run("type", json!({"category": "creeper", "name": name, "plant": plant})).is_some() {
            self.types.insert("creeper", name);
        }
    }

    /// What Finish gives `creeper` for an outline sketched on `level`, or on the plane it was begun on.
    pub(crate) fn creeper_params(&self, level: Id, lines: Value) -> Value {
        let mut p = json!({"sketch": lines});
        match self.sketch.as_ref().and_then(|sk| sk.frame) {
            Some(f) => p["plane"] = json!({"surface": {"point": f.origin, "normal": f.normal}}),
            None => p["level"] = json!(level),
        }
        let m = &self.session.model;
        let picked = self.types.get("creeper").filter(|n| m.types.creeper.contains_key(*n));
        if let Some(name) = picked.map(String::as_str).or_else(|| m.default_type("creeper")) {
            p["type"] = json!(name);
        }
        p
    }

    /// Whether type `ty` of family `family` is a plant that climbs, which is drawn as a creeper and not placed at a point.
    pub(crate) fn climber(&self, family: &str, ty: &str) -> bool {
        self.session.model.families.get(family).is_some_and(|f| climbs(f, ty))
    }
}
