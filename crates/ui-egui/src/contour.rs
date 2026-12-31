//! The one contour a new floor, roof or Framing System is drawn with: the same lines, the same closing check and the same
//! Finish and Cancel for all three. The component keeps only what is its own: a roof's slope, overhang and gable, and a
//! Framing System's outline or the element it redraws.

use std::sync::Arc;

use bimcraft_i18n::msg;

use bimcraft_core::curves::{Curve, Fields};
use bimcraft_core::geom::{P2, Region};
use bimcraft_core::model::{Element, Id, Model, TOL};
use bimcraft_core::sketch::{self as solver, Problem, SketchLine};
use bimcraft_core::units::Units;
use bimcraft_core::walls::Plane;
use serde_json::{Value, json};
use std::collections::BTreeSet;

use crate::lang::{t, tf};
use crate::sketch::{Of, friendly, sent};
use crate::{BimApp, Status, Tool};

/// What Finish makes of a contour drawn from nothing, or of a Framing System's contour redrawn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ContourTarget {
    /// A floor on the level, made structural or not as the Structure tab last asked.
    Floor { level: Id },
    /// A ceiling on the level, its underside at the Options Bar's Height Offset.
    Ceiling { level: Id },
    /// A shaft opening from the level, up to the Options Bar's top or height.
    Shaft { level: Id },
    /// A revision cloud in the view, its scallops and revision from the Options Bar.
    RevisionCloud { view: Id },
    /// A roof soffit on the level, its underside at the Options Bar's Height Offset; Pick Roof Edges' and Pick Walls' lines lock.
    Soffit { level: Id },
    /// A roof on the level above the plan it is drawn in (the plan's own level on a work plane in 3D).
    Roof { level: Id },
    /// A Framing System: one made from this contour (`None`), or an existing one redrawn (`Some(id)`).
    FramingSystem { id: Option<Id> },
}

impl ContourTarget {
    /// What the contextual tab calls the contour being drawn.
    pub fn title(self) -> &'static str {
        match self {
            ContourTarget::Floor { .. } => msg!("Create Floor Boundary"),
            ContourTarget::Ceiling { .. } => msg!("Create Ceiling Boundary"),
            ContourTarget::Soffit { .. } => msg!("Create Soffit Boundary"),
            ContourTarget::Shaft { .. } => msg!("Create Shaft Opening Sketch"),
            ContourTarget::RevisionCloud { .. } => msg!("Place Revision Cloud"),
            ContourTarget::Roof { .. } => "Create Roof Footprint",
            ContourTarget::FramingSystem { .. } => "Create Framing System Contour",
        }
    }

    /// Whether Pick Walls starts on the core face, as it does for a floor.
    pub fn pick_core(self) -> bool {
        matches!(self, ContourTarget::Floor { .. })
    }

    /// The level the contour belongs to, when it has one: a Framing System's contour may be anywhere.
    pub fn level(self) -> Option<Id> {
        match self {
            ContourTarget::Floor { level, .. }
            | ContourTarget::Ceiling { level }
            | ContourTarget::Soffit { level }
            | ContourTarget::Shaft { level }
            | ContourTarget::Roof { level } => Some(level),
            ContourTarget::FramingSystem { .. } | ContourTarget::RevisionCloud { .. } => None,
        }
    }
}

/// The target a contour sketch is for. The lines themselves live in [`Sketch`](crate::sketch::Sketch), as every sketch's do.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ContourDraft {
    pub target: ContourTarget,
}

impl ContourDraft {
    pub fn new(target: ContourTarget) -> ContourDraft {
        ContourDraft { target }
    }
}

/// What the lines solve to: one outline with its holes, or the several nested regions a floor's islands make.
enum Contour {
    One(Region),
    Many(Vec<(Vec<P2>, Vec<Vec<P2>>)>),
}

impl BimApp {
    /// Begin a contour from nothing (or, for a Framing System, on the one it redraws): Boundary Line at once.
    pub(crate) fn begin_contour(&mut self, target: ContourTarget) {
        // A height an eave gave was that soffit's own; one typed is kept for the next.
        self.soffit_typed = false;
        if self.soffit_eave.take().is_some() {
            self.soffit_offset = self.session.model.units.length(0.0);
        }
        self.start_sketch(Of::Contour(ContourDraft::new(target)), Vec::new());
        // A soffit goes round a roof's edges first: with a roof there, picking them is what it starts with.
        let m = &self.session.model;
        let roof = |id| matches!(m.elements.get(id), Some(Element::Roof(r)) if r.edges().next().is_some());
        if matches!(target, ContourTarget::Soffit { .. }) && self.sketch.is_some() && m.rare("roof").into_iter().any(roof) {
            self.tool = Tool::SketchPickRoof;
        }
    }

    /// Says where to look for the soffits just made, when the plan they were sketched in shows none of them.
    fn say_soffit_unseen(&mut self) {
        let m = &self.session.model;
        let (Some(key), up) = (self.plan_key(), matches!(self.sheet, crate::Sheet::Ceiling(_))) else { return };
        let mut made = self
            .selection
            .iter()
            .filter_map(|id| match m.elements.get(*id) {
                Some(Element::Soffit(so)) => Some(bimcraft_core::render::soffit_in_range(m, m.guid(key), so, up)),
                _ => None,
            })
            .peekable();
        if made.peek().is_some() && made.all(|seen| !seen) {
            let text = t("The soffit is made, but outside this plan's view range: look at it in the 3D view.").into();
            self.status = Status { text, error: false, folders: Vec::new() };
        }
    }

    /// Finish Edit Mode on a contour: one common check of the lines, then only the command and parameters its target keeps.
    pub(crate) fn finish_contour(&mut self) {
        let picked = self.sketch.as_ref().map(|sk| crate::sketch::soffit_picked(sk, &self.session.model)).unwrap_or_default();
        let Some((target, lines, surface)) = self.sketch.as_ref().and_then(|sk| match sk.of {
            Of::Contour(draft) => Some((draft.target, sk.lines.clone(), sk.surface)),
            _ => None,
        }) else {
            return;
        };
        let units = self.session.model.units;
        if let ContourTarget::RevisionCloud { view } = target {
            self.finish_revision_clouds(view, &lines);
            return;
        }
        let checked = match contour_check(target, &lines, units) {
            Ok(checked) => checked,
            Err((text, wrong)) => {
                if let Some(sk) = &mut self.sketch {
                    sk.wrong = wrong;
                }
                self.status = Status { text, error: true, folders: Vec::new() };
                return;
            }
        };
        let lines_json =
            self.sketch.as_ref().map_or_else(|| json!(lines.iter().map(sent).collect::<Vec<_>>()), |sk| sk.sent_lines(&self.session.model));
        match (target, checked) {
            (ContourTarget::Floor { level }, Contour::Many(regions)) => {
                self.finish_nested_floor(level, surface, regions);
            }
            (ContourTarget::Floor { level }, Contour::One(_)) => {
                let given = surface.is_some();
                let Some((level, offset)) = self.host_of(level, surface) else { return };
                let mut p = self.typed("floor", json!({"level": level, "structural": self.floor_structural, "sketch": lines_json}));
                if given {
                    p["offset"] = json!(offset);
                }
                if let Some(made) = self.run("floor", p) {
                    self.contour_made(made["id"].as_u64(), None);
                }
            }
            (ContourTarget::Ceiling { level }, Contour::Many(regions)) => {
                self.finish_nested_ceiling(level, surface, regions);
            }
            (ContourTarget::Ceiling { level }, Contour::One(_)) => {
                let Some((level, offset)) = self.ceiling_plan(level, surface) else { return };
                let p = self.typed("ceiling", json!({"level": level, "offset": offset, "sketch": lines_json}));
                if let Some(made) = self.run("ceiling", p) {
                    self.contour_made(made["id"].as_u64(), None);
                }
            }
            (ContourTarget::Soffit { level }, Contour::Many(regions)) => {
                self.finish_nested_soffit(level, regions);
            }
            (ContourTarget::Soffit { level }, Contour::One(_)) => {
                let slope = self.soffit_arrow().map_or(0.0, |(_, s)| s);
                let Some(offset) = self.soffit_height(slope) else { return };
                let mut p = self.typed("soffit", json!({"level": level, "offset": offset, "sketch": lines_json, "picked": picked}));
                if let Some((arrow, slope)) = self.soffit_arrow() {
                    p["arrow"] = json!(arrow);
                    p["slope"] = json!(slope);
                }
                if let Some(made) = self.run("soffit", p) {
                    self.contour_made(made["id"].as_u64(), None);
                    self.say_soffit_unseen();
                }
            }
            (ContourTarget::Shaft { level }, Contour::Many(regions)) => {
                self.finish_nested_shaft(level, surface, regions);
            }
            (ContourTarget::Shaft { level }, Contour::One(_)) => {
                self.finish_shaft(level, surface, lines_json);
            }
            // Finished from its separate components above, not as one solved region.
            (ContourTarget::RevisionCloud { .. }, _) => {}
            (ContourTarget::Roof { level }, Contour::Many(regions)) => {
                self.finish_roof_regions(level, surface, regions, &lines);
            }
            (ContourTarget::Roof { level }, Contour::One(_)) => {
                let Some((on, offset, slope, _, gable, given)) = self.roof_plan(level, surface) else { return };
                // Picked on walls with one Overhang, the roof meets those walls at its base height and its eaves, where the
                // sketch's lines are, hang lower, as Revit's do. The lines hold their walls and the overhang, so it follows them.
                let picked = self.picked_overhang();
                let mut p = self.typed("roof", json!({"level": on, "slope": slope, "overhang": 0.0, "gable": gable, "sketch": lines_json}));
                if given {
                    p["offset"] = json!(offset);
                }
                match picked {
                    // It bears on the walls' outer faces, which its lines were picked on.
                    Picked::Straight => p["rafter_or_truss"] = json!("truss"),
                    // No edge bears on a round wall's face: the eaves are all set down to where they would hang.
                    Picked::Round(overhang) => p["offset"] = json!(offset - overhang * slope.to_radians().tan()),
                    Picked::Differ | Picked::None => {}
                }
                let differ = matches!(picked, Picked::Differ);
                if let Some(made) = self.run("roof", p) {
                    self.contour_made(made["id"].as_u64(), None);
                    if differ {
                        let text = msg!("Roof: its lines have different overhangs, so its base height is at its edges, not at the walls.");
                        self.status = Status { text: text.into(), error: false, folders: Vec::new() };
                    }
                }
            }
            (ContourTarget::FramingSystem { id: Some(id) }, Contour::One(_)) => {
                if self.run("edit_boundary", json!({"id": id, "sketch": lines_json})).is_some() {
                    self.contour_made(Some(id), None);
                }
            }
            (ContourTarget::FramingSystem { id: None }, Contour::Many(regions)) => {
                self.finish_framing_regions(regions);
            }
            (ContourTarget::FramingSystem { id: None }, Contour::One(region)) => {
                let Some(sys_type) = self.ensure_system_type() else { return };
                let name = crate::framing_ui::free_system_name(&self.session.model);
                // It lies at the level of the plan it is drawn in.
                let p = json!({
                    "kind": "manual", "name": name, "type": sys_type, "outline": region.outer, "holes": region.holes, "level": self.plan_level(),
                });
                if let Some(made) = self.run("framing_system", p) {
                    let said = crate::framing_ui::generated_status(&made);
                    self.contour_made(made["id"].as_u64(), Some(said));
                }
            }
            // An edited Framing System with islands is split by `finish_edit_regions` before it reaches here.
            (ContourTarget::FramingSystem { id: Some(_) }, Contour::Many(_)) => {}
        }
    }

    /// The level and offset a ceiling is made at: the Options Bar's Height Offset in a plan, or the work plane's own offset in 3D.
    fn ceiling_plan(&mut self, level: Id, surface: Option<Plane>) -> Option<(Id, f64)> {
        match surface {
            Some(surface) => self.host_of(level, Some(surface)),
            None => match self.session.model.units.parse(&self.ceiling_height) {
                Some(offset) => Some((level, offset)),
                None => {
                    self.status =
                        Status { text: tf("ceiling: `{}` is not a height", &[&self.ceiling_height]), error: true, folders: Vec::new() };
                    None
                }
            },
        }
    }

    /// The slope arrow a soffit's sketch has, as `[[x,y],[x,y]]`, and the Options Bar's slope for it.
    pub(crate) fn soffit_arrow(&self) -> Option<([[f64; 2]; 2], f64)> {
        let [a, b] = self.sketch.as_ref()?.arrow?;
        let slope = crate::properties::number(&self.floor_slope).filter(|s| s.is_finite())?;
        Some(([[a.0, a.1], [b.0, b.1]], slope))
    }

    /// A roof's edge picked for a new soffit: its board starts under the first eave picked ([`BimApp::soffit_under_eave`]),
    /// unless a height was typed in this sketch.
    pub(crate) fn soffit_to_eave(&mut self) {
        let Some(sk) = self.sketch.as_ref().filter(|_| !self.soffit_typed) else { return };
        let Of::Contour(ContourDraft { target: ContourTarget::Soffit { level }, .. }) = sk.of else { return };
        let hosts: Vec<_> = sk.lines.iter().filter_map(|l| sk.hosts.get(&l.guid).cloned()).collect();
        let m = &self.session.model;
        if let Some(z) = bimcraft_core::soffit::eave_offset(m, m.guid(level), &hosts) {
            // Eaves at two heights: the first has it, and the one just picked says so.
            if let Some(other) = hosts.last().and_then(|k| bimcraft_core::soffit::eave_offset(m, m.guid(level), std::slice::from_ref(k)))
                && (other - z).abs() > 1.0
            {
                let text =
                    tf("This eave is at {}; the soffit stays at the first eave picked, {}.", &[&m.units.length(other), &m.units.length(z)]);
                self.status = Status { text, error: false, folders: Vec::new() };
            }
            self.soffit_eave = Some(z);
            self.show_soffit_height();
        }
    }

    /// The Height Offset From Level an eave picked gives a soffit sloped at `slope`: its type's thickness under the eave.
    fn soffit_under_eave(&self, slope: f64) -> Option<f64> {
        let m = &self.session.model;
        let name = self.types.get("soffit").map(String::as_str).or_else(|| m.default_type("soffit")).unwrap_or_default();
        self.soffit_eave.map(|z| bimcraft_core::soffit::under_eave(m, z, name, slope))
    }

    /// The Options Bar's height while an eave gives it: it follows the type picked and the slope arrow's slope.
    pub(crate) fn show_soffit_height(&mut self) {
        let slope = self.soffit_arrow().map_or(0.0, |(_, s)| s);
        if let Some(z) = self.soffit_under_eave(slope) {
            self.soffit_offset = self.session.model.units.length(z);
        }
    }

    /// A soffit's Height Offset From Level, as its Options Bar has it; none, and the status says why, when it isn't a length.
    fn soffit_height(&mut self, slope: f64) -> Option<f64> {
        if let Some(z) = self.soffit_under_eave(slope) {
            return Some(z);
        }
        let text = self.soffit_offset.trim();
        let parsed = if text.is_empty() { Some(0.0) } else { self.session.model.units.parse(text) };
        if parsed.is_none() {
            self.status = Status { text: tf("soffit: `{}` is not a height", &[&self.soffit_offset]), error: true, folders: Vec::new() };
        }
        parsed
    }

    /// Finish a soffit contour of nested loops: each region its own soffit, in one undo step.
    fn finish_nested_soffit(&mut self, level: Id, regions: Vec<(Vec<P2>, Vec<Vec<P2>>)>) {
        // Its regions are level: the slope arrow is one outline's.
        let Some(offset) = self.soffit_height(0.0) else { return };
        let params: Vec<Value> = regions
            .into_iter()
            .map(|(outer, holes)| self.typed("soffit", json!({"level": level, "offset": offset, "boundary": outer, "openings": holes})))
            .collect();
        let made = self.run_all("soffit", "soffit", params);
        if !made.is_empty() {
            self.sketch = None;
            self.tool = Tool::Modify;
            self.forget_picks();
            self.selection = made.iter().filter_map(|made| made["id"].as_u64()).collect();
            self.say_soffit_unseen();
        }
    }

    /// Finish a ceiling contour of nested loops: each region becomes its own ceiling, the outer one with its openings and an
    /// island inside one as another ceiling, in one undo step.
    fn finish_nested_ceiling(&mut self, level: Id, surface: Option<Plane>, regions: Vec<(Vec<P2>, Vec<Vec<P2>>)>) {
        let Some((level, offset)) = self.ceiling_plan(level, surface) else { return };
        let params: Vec<Value> = regions
            .into_iter()
            .map(|(outer, holes)| self.typed("ceiling", json!({"level": level, "offset": offset, "boundary": outer, "openings": holes})))
            .collect();
        let made = self.run_all("ceiling", "ceiling", params);
        if !made.is_empty() {
            self.sketch = None;
            self.tool = Tool::Modify;
            self.forget_picks();
            self.selection = made.iter().filter_map(|made| made["id"].as_u64()).collect();
        }
    }

    /// Finish a shaft contour of nested loops: each region becomes its own shaft, the outer one with its holes and an island
    /// inside a hole as another shaft, in one undo step.
    fn finish_nested_shaft(&mut self, level: Id, surface: Option<Plane>, regions: Vec<(Vec<P2>, Vec<Vec<P2>>)>) {
        let base = if let Some(surface) = surface {
            let Some((level, offset)) = self.host_of(level, Some(surface)) else { return };
            json!({"level": level, "base_offset": offset})
        } else {
            match crate::top_params(&self.session.model, level, self.shaft_top, &self.shaft_height) {
                Ok(mut q) => {
                    q["level"] = json!(level);
                    q
                }
                Err(e) => {
                    self.status = Status { text: tf("shaft: {}", &[&e]), error: true, folders: Vec::new() };
                    return;
                }
            }
        };
        let params: Vec<Value> = regions
            .into_iter()
            .map(|(outer, holes)| {
                let mut p = base.clone();
                p["boundary"] = json!(outer);
                p["openings"] = json!(holes);
                p
            })
            .collect();
        let made = self.run_all("shaft", "shaft", params);
        if !made.is_empty() {
            self.sketch = None;
            self.tool = Tool::Modify;
            self.forget_picks();
            self.selection = made.iter().filter_map(|made| made["id"].as_u64()).collect();
        }
    }

    /// Finish a shaft opening's contour: up to the Options Bar's top or height, or from the work plane in 3D.
    fn finish_shaft(&mut self, level: Id, surface: Option<Plane>, lines: Value) {
        if let Some(surface) = surface {
            let Some((level, offset)) = self.host_of(level, Some(surface)) else { return };
            if let Some(made) = self.run("shaft", json!({"level": level, "base_offset": offset, "sketch": lines})) {
                self.contour_made(made["id"].as_u64(), None);
            }
            return;
        }
        match crate::top_params(&self.session.model, level, self.shaft_top, &self.shaft_height) {
            Ok(mut q) => {
                q["level"] = json!(level);
                q["sketch"] = lines;
                if let Some(made) = self.run("shaft", q) {
                    self.contour_made(made["id"].as_u64(), None);
                }
            }
            Err(e) => self.status = Status { text: tf("shaft: {}", &[&e]), error: true, folders: Vec::new() },
        }
    }

    /// Finish a revision cloud contour: one cloud for every separate component of the sketch — each closed loop, and each
    /// line that joins no other — of the Arc Length and Revision on the Options Bar, in the view it was drawn in.
    fn finish_revision_clouds(&mut self, view: Id, lines: &[SketchLine]) {
        if self.drawing.cloud.is_none() {
            self.drawing.cloud = Some(Default::default());
        }
        if self.options_refused() {
            return;
        }
        let curves = cloud_components(lines);
        if curves.is_empty() {
            return;
        }
        let params: Vec<Value> = curves
            .iter()
            .map(|curve| {
                let mut p = serde_json::to_value(Fields::of(curve)).unwrap_or_default();
                p["view"] = json!(view);
                self.line_extras(&mut p);
                p
            })
            .collect();
        let made = self.run_all("Revision Cloud", "detail_line", params);
        if !made.is_empty() {
            self.sketch = None;
            self.tool = Tool::Modify;
            self.forget_picks();
            self.selection = made.iter().filter_map(|made| made["id"].as_u64()).collect();
            self.drawing.cloud = None;
            self.drawing.insulation = None;
        }
    }

    /// The level, offset and Options Bar values a sketched roof is made with, or None and the status says which number is wrong.
    fn roof_plan(&mut self, level: Id, surface: Option<Plane>) -> Option<(Id, f64, f64, f64, bool, bool)> {
        let Some(slope) = crate::properties::roof_pitch(&self.roof_slope) else {
            self.bad_roof_options();
            return None;
        };
        // A sketched line is the roof's edge, as Revit's footprint is: Pick Walls' Overhang has already put the line
        // where the eave ends, so nothing is added to it again.
        let overhang = 0.0;
        let given = surface.is_some();
        let on = if given {
            level
        } else {
            let g = self.session.model.level_above(level).unwrap_or(self.session.model.guid(level));
            self.session.model.elements.id(g)?
        };
        let (on, offset) = self.host_of(on, surface)?;
        Some((on, offset, slope, overhang, self.roof_gable, given))
    }

    /// What Pick Walls' overhangs make of a roof's sketch at Finish: every line picked on a wall the same distance out, on
    /// straight walls alone or a round one among them (and that overhang); lines picked out from their walls that are not all
    /// so (some drawn, or the distances differ), whose roof has its base height at its edges; or nothing picked out.
    fn picked_overhang(&self) -> Picked {
        let Some(sk) = &self.sketch else { return Picked::None };
        let out: Vec<f64> = sk.picks.values().map(|p| p.offset).collect();
        if !out.iter().any(|o| o.abs() > 1e-6) {
            return Picked::None;
        }
        let Some(&first) = out.first() else { return Picked::None };
        if first <= 0.0 || sk.picks.len() != sk.lines.len() || out.iter().any(|o| (o - first).abs() > 1e-6) {
            return Picked::Differ;
        }
        if sk.lines.iter().all(|l| l.curve.kind() == "line") { Picked::Straight } else { Picked::Round(first) }
    }

    /// Finish a roof contour of nested loops: each region becomes its own roof, the outer one with its courtyards and an
    /// island inside a courtyard as another roof, all in one undo step.
    fn finish_roof_regions(&mut self, level: Id, surface: Option<Plane>, regions: Vec<(Vec<P2>, Vec<Vec<P2>>)>, original: &[SketchLine]) {
        let Some((on, offset, slope, overhang, gable, given)) = self.roof_plan(level, surface) else { return };
        let mut params = Vec::with_capacity(regions.len());
        for (outer, holes) in regions {
            let sketch = sketch_json(&region_lines(&Region { outer, holes }, original));
            let mut p = self.typed("roof", json!({"level": on, "slope": slope, "overhang": overhang, "gable": gable, "sketch": sketch}));
            if given {
                p["offset"] = json!(offset);
            }
            params.push(p);
        }
        let made = self.run_all("roof", "roof", params);
        if !made.is_empty() {
            self.sketch = None;
            self.tool = Tool::Modify;
            self.forget_picks();
            self.selection = made.iter().filter_map(|made| made["id"].as_u64()).collect();
        }
    }

    /// Finish a Framing System contour of nested loops: a system for each region's outer ring. A system's contour is one
    /// simple polygon with holes, so an island is another system and no member is laid in a hole.
    fn finish_framing_regions(&mut self, regions: Vec<(Vec<P2>, Vec<Vec<P2>>)>) {
        let Some(sys_type) = self.ensure_system_type() else { return };
        let names = free_system_names(&self.session.model, regions.len());
        let level = self.plan_level();
        let params: Vec<Value> = regions
            .into_iter()
            .zip(names)
            .map(|((outer, holes), name)| {
                json!({"kind": "manual", "name": name, "type": sys_type, "outline": outer, "holes": holes, "level": level})
            })
            .collect();
        let made = self.run_all("framing_system", "framing_system", params);
        if !made.is_empty() {
            self.sketch = None;
            self.tool = Tool::Modify;
            self.forget_picks();
            self.selection = made.iter().filter_map(|made| made["id"].as_u64()).collect();
        }
    }

    /// Edit Boundary on a floor, roof or Framing System whose contours now make several regions: the largest region is the
    /// element being edited, and each island becomes another element of the same kind, in the same undo step. False when the
    /// sketch is not such an edit, or solves to one region (the ordinary path finishes it).
    pub(crate) fn finish_edit_regions(&mut self) -> bool {
        let Some((id, lines)) = self.sketch.as_ref().and_then(|sk| match sk.of {
            Of::Edit(id) => Some((id, sk.lines.clone())),
            _ => None,
        }) else {
            return false;
        };
        let m = &self.session.model;
        let Some(element) = m.elements.get(id).cloned() else { return false };
        let Ok(mut profile) = solver::solve(&lines) else { return false };
        if profile.regions.len() < 2 {
            return false;
        }
        // The element being edited is the largest region; an island inside a courtyard is smaller.
        profile.regions.sort_by(|a, b| b.area().total_cmp(&a.area()));
        let regions = profile.regions;
        let mut commands: Vec<(&str, Value)> = Vec::new();
        match &element {
            Element::Floor(f) => {
                commands.push(("edit_boundary", json!({"id": id, "sketch": sketch_json(&region_lines(&regions[0], &lines))})));
                let Some(level) = m.elements.id(f.level) else { return false };
                for region in &regions[1..] {
                    let mut p = json!({
                        "level": level,
                        "boundary": &region.outer,
                        "openings": &region.holes,
                        "structural": f.structural,
                    });
                    if !f.type_name.is_empty() {
                        p["type"] = json!(f.type_name);
                    }
                    if f.offset != 0.0 {
                        p["offset"] = json!(f.offset);
                    }
                    if f.slope != 0.0 {
                        p["slope"] = json!(f.slope);
                    }
                    if let Some(arrow) = f.arrow {
                        p["arrow"] = json!(arrow);
                    }
                    commands.push(("floor", p));
                }
            }
            Element::Roof(r) if r.extrusion.is_none() => {
                commands.push(("edit_boundary", json!({"id": id, "sketch": sketch_json(&region_lines(&regions[0], &lines))})));
                let Some(level) = m.elements.id(r.level) else { return false };
                for region in &regions[1..] {
                    let mut p = json!({
                        "level": level,
                        "slope": r.slope,
                        "overhang": r.overhang,
                        "gable": r.gable,
                        "offset": r.offset,
                        "sketch": sketch_json(&region_lines(region, &lines)),
                    });
                    if !r.type_name.is_empty() {
                        p["type"] = json!(r.type_name);
                    }
                    if let Some(join) = r.join {
                        p["join"] = json!(join);
                    }
                    commands.push(("roof", p));
                }
            }
            Element::FramingSystem(sys) => {
                // Its contour can have holes now: the edited system keeps its outline and holes, and each island is another.
                commands.push(("edit_boundary", json!({"id": id, "sketch": sketch_json(&region_lines(&regions[0], &lines))})));
                let names = free_system_names(m, regions.len() - 1);
                for (region, name) in regions[1..].iter().zip(names) {
                    let mut p = json!({
                        "kind": sys.kind.name(), "name": name, "outline": &region.outer, "holes": &region.holes, "rule": sys.rule,
                        "level": sys.level.and_then(|g| m.elements.id(g)), "offset": sys.offset,
                    });
                    if !sys.type_name.is_empty() {
                        p["type"] = json!(sys.type_name);
                    }
                    if let Some(host) = sys.host {
                        p["host"] = json!(host);
                    }
                    commands.push(("framing_system", p));
                }
            }
            _ => return false,
        }
        match self.exec_batch("Edit Boundary", &commands) {
            Ok(made) => {
                let mut ids = vec![id];
                ids.extend(made.iter().skip(1).filter_map(|made| made["id"].as_u64()));
                self.sketch = None;
                self.tool = Tool::Modify;
                self.forget_picks();
                self.selection = ids;
                true
            }
            Err(e) => {
                self.status = Status { text: e, error: true, folders: Vec::new() };
                true
            }
        }
    }

    /// The level and offset a contour begun on a work plane stands at: the matrix's host, or `level` itself when it is a plan.
    fn host_of(&self, level: Id, surface: Option<Plane>) -> Option<(Id, f64)> {
        match surface {
            Some(surface) => bimcraft_core::workplane::host(&self.session.model, surface, P2(0.0, 0.0)),
            None => Some((level, 0.0)),
        }
    }

    /// The contour is made: leave the sketch, select what it made (if anything), and say what `said` says.
    fn contour_made(&mut self, id: Option<Id>, said: Option<Status>) {
        self.sketch = None;
        self.tool = Tool::Modify;
        self.forget_picks();
        self.selection = id.into_iter().collect();
        if let Some(said) = said {
            self.status = said;
        }
    }

    fn bad_roof_options(&mut self) {
        self.status = Status {
            text: tf("roof: the slope `{}` and the overhang `{}` must be numbers", &[&self.roof_slope, &self.roof_overhang]),
            error: true,
            folders: Vec::new(),
        };
    }

    /// Finish Edit Mode on a floor contour of nested loops: each region `solve` found becomes its own floor, the outer one
    /// with its holes and an island inside a hole as another floor.
    fn finish_nested_floor(&mut self, level: Id, surface: Option<Plane>, regions: Vec<(Vec<P2>, Vec<Vec<P2>>)>) {
        let m = Arc::clone(&self.session.model);
        let given = surface.is_some();
        let structural = self.floor_structural;
        let (level, offset) = match surface {
            Some(surface) => match bimcraft_core::workplane::host(&m, surface, P2(0.0, 0.0)) {
                Some(host) => host,
                None => return,
            },
            None => (level, 0.0),
        };
        let mut params = Vec::with_capacity(regions.len());
        for (outer, holes) in regions {
            let mut p = json!({"level": level, "boundary": outer, "openings": holes, "structural": structural});
            if given {
                p["offset"] = json!(offset);
            }
            params.push(self.typed("floor", p));
        }
        let made = self.run_all("floor", "floor", params);
        if !made.is_empty() {
            self.sketch = None;
            self.tool = Tool::Modify;
            self.forget_picks();
            self.selection = made.iter().filter_map(|made| made["id"].as_u64()).collect();
        }
    }
}

/// The sketch's separate components, each as one curve: every closed loop, and every line or chain that joins no other.
fn cloud_components(lines: &[SketchLine]) -> Vec<Curve> {
    let mut left: Vec<Curve> = lines.iter().map(|l| l.curve.clone()).collect();
    let mut out = Vec::new();
    while let Some(seed) = left.pop() {
        let closed_seed = seed.is_closed();
        let mut group = vec![seed];
        if !closed_seed {
            loop {
                let head = group.first().map(Curve::start).unwrap_or(P2(0.0, 0.0));
                let tail = group.last().map(Curve::end).unwrap_or(P2(0.0, 0.0));
                let found = left.iter().enumerate().find_map(|(i, c)| {
                    let (s, e) = (c.start(), c.end());
                    match () {
                        () if s.dist(tail) <= TOL => Some((i, false, false)),
                        () if e.dist(tail) <= TOL => Some((i, false, true)),
                        () if e.dist(head) <= TOL => Some((i, true, false)),
                        () if s.dist(head) <= TOL => Some((i, true, true)),
                        () => None,
                    }
                });
                let Some((i, front, flip)) = found else { break };
                let c = left.remove(i);
                let c = if flip { c.reversed() } else { c };
                if front {
                    group.insert(0, c);
                } else {
                    group.push(c);
                }
            }
        }
        out.push(joined_curve(&group));
    }
    out
}

/// The curves of one component as one curve: a single curve as it is, several as the polyline through their points.
fn joined_curve(group: &[Curve]) -> Curve {
    if let [one] = group {
        return one.clone();
    }
    let mut points: Vec<P2> = Vec::new();
    for curve in group {
        for p in curve.points() {
            if points.last().is_none_or(|q| q.dist(p) > TOL) {
                points.push(p);
            }
        }
    }
    let closed = group.first().zip(group.last()).is_some_and(|(a, b)| a.start().dist(b.end()) <= TOL);
    if closed && points.len() > 1 && points.first().zip(points.last()).is_some_and(|(a, b)| a.dist(*b) <= TOL) {
        points.pop();
    }
    Curve::Poly { points, arcs: Vec::new(), closed }
}

/// The lines of one solved region, keeping the slope, style and (for a line that is one edge exactly) the id and GUID of
/// the sketch line drawn along it.
fn region_lines(region: &Region, original: &[SketchLine]) -> Vec<SketchLine> {
    let mut lines = solver::lines_of(&region.outer, &region.holes);
    for line in &mut lines {
        let (a, b) = (line.start(), line.end());
        if let Some(src) = original.iter().find(|o| solver::along(&o.points(), a, b)) {
            line.slope = src.slope;
            line.style = src.style.clone();
            line.invisible = src.invisible;
            let same = (src.start().dist(a) <= TOL && src.end().dist(b) <= TOL) || (src.start().dist(b) <= TOL && src.end().dist(a) <= TOL);
            if same {
                line.id = src.id;
                line.guid = src.guid;
            }
        }
    }
    lines
}

fn sketch_json(lines: &[SketchLine]) -> Value {
    json!(lines.iter().map(sent).collect::<Vec<_>>())
}

/// `count` names no Framing System has yet, in the order they are free.
fn free_system_names(m: &Model, count: usize) -> Vec<String> {
    let mut taken: BTreeSet<String> = m
        .elements
        .iter()
        .filter_map(|(_, e)| match e {
            Element::FramingSystem(sys) => Some(sys.name.clone()),
            _ => None,
        })
        .collect();
    let mut names = Vec::with_capacity(count);
    let mut n = 1;
    while names.len() < count {
        let name = format!("Framing System {n}");
        if taken.insert(name.clone()) {
            names.push(name);
        }
        n += 1;
    }
    names
}

/// The one check every contour gets: a floor and a roof may have holes and islands, and a Framing System one simple polygon
/// with holes (no member is laid in them). The problems come back as the status line and the lines to show in red.
fn contour_check(target: ContourTarget, lines: &[SketchLine], units: Units) -> Result<Contour, (String, Vec<usize>)> {
    let failed = |problems: Vec<Problem>| {
        let wrong = problems.iter().flat_map(Problem::lines).collect();
        (friendly(&problems, lines, units), wrong)
    };
    match target {
        ContourTarget::Floor { .. } | ContourTarget::Ceiling { .. } | ContourTarget::Soffit { .. } | ContourTarget::Shaft { .. } => {
            let mut profile = solver::solve(lines).map_err(failed)?;
            if profile.regions.len() > 1 {
                let regions = profile.regions.into_iter().map(|r| (r.outer, r.holes)).collect();
                return Ok(Contour::Many(regions));
            }
            match profile.regions.pop() {
                Some(region) => Ok(Contour::One(region)),
                None => Err(("The sketch has no outline.".to_string(), (0..lines.len()).collect())),
            }
        }
        // A revision cloud is made from its separate lines and loops before this check; never solved here.
        ContourTarget::RevisionCloud { .. } => Err((String::new(), Vec::new())),
        ContourTarget::Roof { .. } => {
            let mut profile = solver::solve(lines).map_err(failed)?;
            if profile.regions.len() > 1 {
                let regions = profile.regions.into_iter().map(|r| (r.outer, r.holes)).collect();
                return Ok(Contour::Many(regions));
            }
            match profile.regions.pop() {
                Some(region) => Ok(Contour::One(region)),
                None => Err(("The sketch has no outline.".to_string(), (0..lines.len()).collect())),
            }
        }
        ContourTarget::FramingSystem { .. } => {
            let mut profile = solver::solve(lines).map_err(failed)?;
            if profile.regions.len() > 1 {
                let regions = profile.regions.into_iter().map(|r| (r.outer, r.holes)).collect();
                return Ok(Contour::Many(regions));
            }
            let Some(region) = profile.regions.pop() else {
                return Err(("The sketch has no outline.".to_string(), (0..lines.len()).collect()));
            };
            Ok(Contour::One(region))
        }
    }
}

/// [`BimApp::picked_overhang`].
enum Picked {
    None,
    Straight,
    Round(f64),
    Differ,
}
