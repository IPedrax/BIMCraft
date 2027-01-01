//! Explicit roof pitch selection. Numbered eaves identify their sloping planes; draft pitches
//! reach the shared `modify` command together, without changing the roof's default/eave datum.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use bimcraft_core::geom::{self, P2};
use bimcraft_core::model::{Element, Id, Model};
use bimcraft_core::units::SlopeUnit;
use egui::{Align2, FontId, Modifiers, Painter, Pos2, Shape, Stroke, Ui, vec2};
use serde_json::json;

use bimcraft_i18n::msg;

use crate::lang::{t, tf};
use crate::style::canvas_pal;
use crate::{BimApp, Sheet, Status, Tool};

/// What a roof tool's Slope box asks for in a project of `units`.
pub(crate) fn pitch_hint(m: &bimcraft_core::model::Model) -> &'static str {
    match m.display.slope.unwrap_or_default() {
        SlopeUnit::Percent => "%",
        SlopeUnit::Degrees if m.units.imperial() => "8:12",
        SlopeUnit::Degrees => "°",
    }
}

impl BimApp {
    /// A roof's or a ceiling's slope typed, in degrees: a plain number is in the project's slope unit.
    pub(crate) fn typed_pitch(&self, typed: &str) -> Option<f64> {
        crate::properties::roof_pitch(typed, self.session.model.display.slope.unwrap_or_default())
    }
}

/// Where an edge's name stands on the canvas, over its eave's middle.
fn name_at(line: &[Pos2; 2]) -> Pos2 {
    line[0].lerp(line[1], 0.5) + vec2(0.0, -12.0)
}

/// An edge of the footprint: the outlines of the planes that rise from it (none for an edge without a slope), and where the
/// roof's surface ends along it.
struct Edge {
    rings: Vec<Vec<[f64; 3]>>,
    eaves: Vec<[[f64; 3]; 2]>,
}

pub(crate) struct RoofEdgeEdit {
    before: Arc<Model>,
    id: Id,
    edges: BTreeMap<usize, Edge>,
    picked: BTreeSet<usize>,
    slopes: Vec<f64>,
    default: f64,
    original: Vec<f64>,
    /// Each edge's plate offset, mm, and as it was.
    plates: Vec<f64>,
    plates_before: Vec<f64>,
    /// Which edges raise no slope (the roof's `gables`), and which didn't.
    flat: Vec<bool>,
    flat_before: Vec<bool>,
    error: Option<String>,
}

impl RoofEdgeEdit {
    fn new(before: Arc<Model>, id: Id) -> Result<Self, String> {
        let Some(Element::Roof(r)) = before.elements.get(id) else { return Err(t("Select a footprint roof.").into()) };
        let mut edges = BTreeMap::<usize, Edge>::new();
        let flat = before.roof_uprights(r)?;
        for (index, (loops, plane)) in before.roof_faces_by_edge(r)? {
            let Some((a, b)) = r.edges().nth(index) else { continue };
            let rise = before.roof_rise(r, &plane);
            let lift = |q: P2| [q.0, q.1, plane.at(q) + rise];
            // Where this plane ends at an edge without a slope: a gable's rake, a shed's high edge.
            for (i, (a, b)) in r.edges().enumerate().filter(|(i, _)| flat.get(*i) == Some(&true)) {
                let along = loops
                    .iter()
                    .flat_map(|ring| geom::ring_edges(ring))
                    .filter(|(c, d)| geom::dist_to_segment(*c, a, b) < 1e-5 && geom::dist_to_segment(*d, a, b) < 1e-5);
                for (c, d) in along {
                    edges.entry(i).or_insert_with(|| Edge { rings: Vec::new(), eaves: Vec::new() }).eaves.push([lift(c), lift(d)]);
                }
            }
            let edge = edges.entry(index).or_insert_with(|| Edge { rings: Vec::new(), eaves: Vec::new() });
            for ring in loops {
                edge.eaves.extend(
                    geom::ring_edges(&ring)
                        .filter(|(c, d)| geom::dist_to_segment(*c, a, b) < 1e-5 && geom::dist_to_segment(*d, a, b) < 1e-5)
                        .map(|(c, d)| [lift(c), lift(d)]),
                );
                edge.rings.push(ring.into_iter().map(lift).collect());
            }
        }
        if edges.is_empty() {
            return Err(t("This roof has no slope-defining footprint edges.").into());
        }
        let mut slopes = r.slopes.clone();
        slopes.resize(r.edges().count(), 0.0);
        let mut plates = r.plate_offsets.clone();
        plates.resize(r.edges().count(), 0.0);
        let default = r.slope;
        Ok(Self {
            before,
            id,
            edges,
            picked: BTreeSet::new(),
            original: slopes.clone(),
            slopes,
            plates_before: plates.clone(),
            plates,
            flat_before: flat.clone(),
            flat,
            default,
            error: None,
        })
    }

    fn pending(&self) -> Vec<usize> {
        self.slopes.iter().zip(&self.original).enumerate().filter_map(|(i, (a, b))| (a != b).then_some(i)).collect()
    }

    fn pending_plates(&self) -> Vec<usize> {
        self.plates.iter().zip(&self.plates_before).enumerate().filter_map(|(i, (a, b))| (a != b).then_some(i)).collect()
    }

    /// The edges now sloping that weren't, or no longer.
    fn pending_flats(&self) -> Vec<usize> {
        self.flat.iter().zip(&self.flat_before).enumerate().filter_map(|(i, (a, b))| (a != b).then_some(i)).collect()
    }

    fn slopes_from(&self, i: usize) -> bool {
        self.flat.get(i) != Some(&true)
    }

    pub(crate) fn hit(&self, at: Pos2, project: impl Fn([f64; 3]) -> Pos2) -> Option<usize> {
        // Its name is the edge's too: "Edge 3" is what a person aims at.
        let named = self.edges.iter().find(|(_, edge)| {
            let name = edge.eaves.first().map(|line| name_at(&line.map(&project)));
            name.is_some_and(|c| egui::Rect::from_center_size(c, vec2(52.0, 20.0)).contains(at))
        });
        if let Some((i, _)) = named {
            return Some(*i);
        }
        self.edges
            .iter()
            .flat_map(|(i, edge)| edge.eaves.iter().map(|line| (*i, crate::sketch3d::to_segment(at, project(line[0]), project(line[1])))))
            .filter(|(_, distance)| *distance <= crate::canvas::PICK)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(i, _)| i)
    }

    pub(crate) fn paint(&self, p: &Painter, project: impl Fn([f64; 3]) -> Pos2, hover: Option<Pos2>) {
        let aimed = hover.and_then(|at| self.hit(at, &project));
        let ink = canvas_pal();
        for (i, edge) in &self.edges {
            let selected = self.picked.contains(i);
            let lit = selected || aimed == Some(*i);
            let color = if selected {
                ink.accent
            } else if lit {
                ink.hover
            } else {
                ink.text
            };
            if lit {
                for ring in &edge.rings {
                    p.add(Shape::closed_line(ring.iter().map(|q| project(*q)).collect(), Stroke::new(3.0, color)));
                }
            }
            for line in &edge.eaves {
                let ends = line.map(&project);
                p.line_segment(ends, Stroke::new(if lit { 7.0 } else { 4.0 }, ink.surface));
                p.line_segment(ends, Stroke::new(if lit { 4.0 } else { 2.0 }, color));
            }
            if let Some(line) = edge.eaves.first() {
                let at = name_at(&line.map(&project));
                let label = tf("Edge {}", &[&(i + 1).to_string()]);
                let font = FontId::proportional(13.0);
                let galley = p.layout_no_wrap(label.clone(), font.clone(), color);
                let rect = egui::Rect::from_center_size(at, galley.size() + vec2(10.0, 6.0));
                p.rect_filled(rect, 3.0, ink.surface);
                p.text(at, Align2::CENTER_CENTER, label, font, color);
            }
        }
    }
}

impl BimApp {
    pub(crate) fn roof_edge_launcher(&mut self, ui: &mut Ui) -> bool {
        let [id] = self.selection.as_slice() else { return false };
        let id = *id;
        let Some(Element::Roof(r)) = self.session.model.elements.get(id) else { return false };
        if r.extrusion.is_some() || r.slope == 0.0 || self.sketch.is_some() {
            return false;
        }
        ui.label(t("Whole roof selected"));
        if !ui.button(t("Edit roof pitches")).clicked() {
            return false;
        }
        match RoofEdgeEdit::new(Arc::clone(&self.session.model), id) {
            Ok(edit) => {
                let level = self.session.model.elements.id(r.level);
                self.set_tool(Tool::Modify);
                if !matches!(self.sheet, Sheet::Plan(_) | Sheet::View3D)
                    && let Some(level) = level
                {
                    self.open_sheet(Sheet::Plan(level));
                }
                self.selection.clear();
                self.roof_edge_edit = Some(edit);
                self.status = Status::default();
            }
            Err(text) => self.status = Status { text, error: true, folders: Vec::new() },
        }
        true
    }

    pub(crate) fn roof_edge_pick(&mut self, edge: Option<usize>, mods: Modifiers) {
        let Some(edit) = &mut self.roof_edge_edit else { return };
        if !(mods.ctrl || mods.command || mods.shift) {
            edit.picked.clear();
        }
        if let Some(edge) = edge {
            if mods.shift {
                edit.picked.remove(&edge);
            } else if !edit.picked.remove(&edge) {
                edit.picked.insert(edge);
            }
        }
        self.selection.clear();
    }

    pub(crate) fn cancel_roof_edge_edit(&mut self) -> bool {
        let Some(edit) = self.roof_edge_edit.take() else { return false };
        self.selection = self.session.model.elements.get(edit.id).map(|_| edit.id).into_iter().collect();
        true
    }

    pub(crate) fn check_roof_edge_edit(&mut self) {
        if self.roof_edge_edit.is_some() && !self.selection.is_empty() {
            self.roof_edge_edit = None;
            self.status =
                Status { text: t("Pitch edits cancelled because the selection changed.").into(), error: false, folders: Vec::new() };
        }
        if self.roof_edge_edit.is_some() && !matches!(self.sheet, Sheet::Plan(_) | Sheet::View3D) {
            self.cancel_roof_edge_edit();
            self.status = Status {
                text: t("Pitch edits cancelled. Edit roof pitches in a plan or 3D view.").into(),
                error: false,
                folders: Vec::new(),
            };
        }
        if self.roof_edge_edit.as_ref().is_some_and(|edit| !Arc::ptr_eq(&edit.before, &self.session.model)) {
            self.cancel_roof_edge_edit();
            self.status = Status {
                text: t("The project changed; select the roof edges again before editing their pitches.").into(),
                error: true,
                folders: Vec::new(),
            };
        }
    }

    pub(crate) fn roof_edge_properties(&mut self, ui: &mut Ui) {
        self.check_roof_edge_edit();
        let Some(mut edit) = self.roof_edge_edit.take() else { return };
        ui.heading(tf("Roof edges: {} selected", &[&edit.picked.len().to_string()]));
        ui.label(t("Click an eave to select its outlined plane. Ctrl/Command-click toggles edges; Shift-click removes."));
        ui.separator();
        let model = Arc::clone(&edit.before);
        let format = crate::properties::Format::of(&model, self.show_units);
        let mut row = None;
        // The fields and the buttons hold their places over the table, whatever is picked and however many edges it lists.
        {
            let none = edit.picked.is_empty();
            let effective = |i: &usize| edit.slopes.get(*i).copied().filter(|s| *s > 0.0).unwrap_or(edit.default);
            let first = edit.picked.first().map(effective).unwrap_or(edit.default);
            let mixed = edit.picked.iter().any(|i| (effective(i) - first).abs() > 1e-9);
            let current = if none {
                String::new()
            } else if mixed {
                t("Varies").to_string()
            } else {
                crate::properties::roof_pitch_text(first, &format)
            };
            let plate = |i: &usize| edit.plates.get(*i).copied().unwrap_or(0.0);
            let raised = edit.picked.first().map(plate).unwrap_or(0.0);
            let raised_text = if none {
                String::new()
            } else if edit.picked.iter().any(|i| (plate(i) - raised).abs() > 1e-9) {
                t("Varies").to_string()
            } else {
                model.with_unit(raised)
            };
            // Whether the edges picked raise a slope at all, as a sketch line's Defines Slope.
            let flats = edit.picked.iter().filter(|i| !edit.slopes_from(**i)).count();
            let mixed_flat = flats > 0 && flats < edit.picked.len();
            let mut defines = !none && flats == 0;
            let sloping = none || flats < edit.picked.len();
            let tick = egui::Checkbox::new(&mut defines, t("Defines Slope")).indeterminate(mixed_flat);
            if ui.add_enabled(!none, tick).changed() {
                for i in &edit.picked {
                    if let Some(flat) = edit.flat.get_mut(*i) {
                        *flat = !defines;
                    }
                }
                edit.error = None;
            }
            let mut typed_plate = None;
            let mut typed = None;
            egui::Grid::new(("roof-edge-pitch", &edit.picked)).num_columns(2).show(ui, |ui| {
                if none || !sloping {
                    ui.disable();
                }
                let label = ui.label(t("Selected pitch"));
                typed = self.field(
                    ui,
                    edit.id,
                    "roof-edge-pitch",
                    current,
                    label.id,
                    crate::properties::roof_pitch_takes(model.display.slope.unwrap_or_default()),
                );
                ui.end_row();
                let label = ui.label(t("Selected plate offset"));
                typed_plate = self.field(ui, edit.id, "roof-edge-plate", raised_text, label.id, model.units.name());
                ui.end_row();
            });
            if let Some(typed) = typed_plate {
                match if typed.trim().is_empty() { Some(0.0) } else { model.units.parse(&typed) } {
                    Some(offset) => {
                        for i in &edit.picked {
                            if let Some(plate) = edit.plates.get_mut(*i) {
                                *plate = offset;
                            }
                        }
                        edit.error = None;
                    }
                    None => edit.error = Some(tf("`{}` is not a length", &[typed.trim()])),
                }
            }
            if let Some(typed) = typed {
                let pitch = if typed.trim().is_empty() { Some(0.0) } else { self.typed_pitch(&typed) };
                match pitch {
                    Some(pitch) => {
                        for i in &edit.picked {
                            if let Some(slope) = edit.slopes.get_mut(*i) {
                                *slope = pitch;
                            }
                        }
                        edit.error = None;
                    }
                    None => edit.error = Some(t("Enter degrees from 0 to 75, or a positive pitch such as 6:12 or 50%.").into()),
                }
            }
        }
        let pending = edit.pending();
        if !pending.is_empty() {
            let edges = pending.iter().map(|i| (i + 1).to_string()).collect::<Vec<_>>().join(", ");
            ui.label(tf("Pending pitch edits: edges {}", &[&edges]));
        }
        let moved = edit.pending_plates();
        if !moved.is_empty() {
            let edges = moved.iter().map(|i| (i + 1).to_string()).collect::<Vec<_>>().join(", ");
            ui.label(tf("Pending plate offsets: edges {}", &[&edges]));
        }
        let turned = edit.pending_flats();
        if !turned.is_empty() {
            let edges = turned.iter().map(|i| (i + 1).to_string()).collect::<Vec<_>>().join(", ");
            ui.label(tf("Pending slopes on or off: edges {}", &[&edges]));
        }

        if let Some(error) = &edit.error {
            ui.colored_label(crate::style::pal().error, error);
        }
        let (apply, cancel) = ui
            .horizontal_wrapped(|ui| {
                let any = !(pending.is_empty() && moved.is_empty() && turned.is_empty());
                let apply = ui.add_enabled(any && edit.error.is_none(), egui::Button::new(t("Apply pitches"))).clicked();
                (apply, ui.button(t("Cancel pitch edit")).clicked())
            })
            .inner;
        ui.separator();
        // Every edge with its pitch, or that it has none, and its plate offset: a row picked is its edge picked, lit in the view.
        egui::Grid::new("roof-edges").num_columns(3).striped(true).show(ui, |ui| {
            for heading in [msg!("Edge"), msg!("Slope"), msg!("Plate Offset")] {
                ui.label(egui::RichText::new(t(heading)).strong());
            }
            ui.end_row();
            for i in edit.edges.keys() {
                if ui.selectable_label(edit.picked.contains(i), tf("Edge {}", &[&(i + 1).to_string()])).clicked() {
                    row = Some((*i, ui.input(|x| x.modifiers)));
                }
                let slope = edit.slopes.get(*i).copied().filter(|s| *s > 0.0).unwrap_or(edit.default);
                if edit.slopes_from(*i) {
                    ui.label(crate::properties::roof_pitch_text(slope, &format));
                    ui.label(model.with_unit(edit.plates.get(*i).copied().unwrap_or(0.0)));
                } else {
                    ui.label(t("No Slope"));
                    ui.label("");
                }
                ui.end_row();
            }
        });
        ui.separator();
        ui.label(t("Degrees, 6:12 or 50%. Press Enter, then Apply. Blank/0 uses the default."));
        ui.label(t("A plate offset raises that edge's eave over the others, or lowers it."));
        ui.label(t("Apply updates all pending edges. Cancel discards them."));
        ui.label(t("The shared eave underside stays at its height; ridges and attached walls follow the edited planes."));
        if apply {
            let mut p = json!({"id": edit.id});
            if !pending.is_empty() {
                p["slopes"] = json!(edit.slopes);
            }
            if !moved.is_empty() {
                p["plate_offsets"] = json!(edit.plates);
            }
            if !turned.is_empty() {
                let flat: Vec<usize> = edit.flat.iter().enumerate().filter_map(|(i, f)| f.then_some(i)).collect();
                p["gables"] = json!(flat);
                p["gable"] = json!(false);
            }
            if self.run("modify", p).is_some() {
                self.selection = vec![edit.id];
            } else {
                self.roof_edge_edit = Some(edit);
            }
        } else if cancel {
            self.selection = vec![edit.id];
        } else {
            self.roof_edge_edit = Some(edit);
            if let Some((i, mods)) = row {
                self.roof_edge_pick(Some(i), mods);
            }
        }
    }
}
