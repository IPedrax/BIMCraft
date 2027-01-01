//! Edit Slopes: how a selected ceiling's edges slope, in its reflected ceiling plan. Every edge that slopes shows which way
//! it rises and how steeply; a click on an edge slopes it as the Options Bar says, or picks it when it slopes already, to
//! change its slope there or, clicked again, to take it off. Each change is one `modify`.

use bimcraft_core::geom::{self, P2};
use bimcraft_core::model::{Ceiling, Element, Id, Model};
use bimcraft_core::render::View;
use bimcraft_core::units::Units;
use bimcraft_i18n::msg;
use egui::{Align2, FontId, Key, Pos2, Rect, Stroke, TextEdit, Ui, Vec2, vec2};
use serde_json::{Value, json};

use crate::canvas::{PICK, tag};
use crate::lang::{t, tf};
use crate::style::{canvas_pal, pal};
use crate::{BimApp, Sheet, Status, Tool};

/// What Edit Slopes' Options Bar holds.
#[derive(Clone, Debug)]
pub(crate) struct Fields {
    /// The slope a click gives an edge, or the picked edge's, as typed: degrees, a pitch (6/12) or a percent.
    pub slope: String,
    /// The height over the level where the slopes stop, as typed; empty, nowhere.
    pub flat: String,
}

impl Fields {
    pub(crate) fn of(units: Units) -> Fields {
        Fields { slope: if units.imperial() { "6/12".into() } else { "30°".into() }, flat: String::new() }
    }
}

/// A slope of `degrees` as people of `m`'s units say it: a percentage where the project's slopes are, else a pitch over 12
/// where it is one to the quarter inch in feet and inches, else degrees.
pub(crate) fn said(degrees: f64, m: &Model) -> String {
    let (value, sign) = m.display.slope(degrees);
    let quarters = degrees.to_radians().tan() * 48.0;
    if sign == "°" && m.units.imperial() && quarters.round() >= 1.0 && (quarters - quarters.round()).abs() < 1e-3 {
        return format!("{}/12", quarters.round() / 4.0);
    }
    format!("{}{sign}", (value * 100.0).round() / 100.0)
}

/// How each edge of `c`'s boundary slopes, 0 for one that doesn't.
fn slopes(c: &Ceiling) -> Vec<f64> {
    (0..c.boundary.len()).map(|i| c.slopes.get(i).copied().unwrap_or(0.0)).collect()
}

/// The edge of `c`'s boundary nearest `q`, within `within` mm.
pub(crate) fn edge_at(c: &Ceiling, q: P2, within: f64) -> Option<usize> {
    geom::ring_edges(&c.boundary)
        .enumerate()
        .map(|(i, (a, b))| (geom::dist_to_segment(q, a, b), i))
        .filter(|(d, _)| *d <= within)
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, i)| i)
}

impl BimApp {
    /// The one ceiling selected.
    pub(crate) fn selected_ceiling(&self) -> Option<(Id, Ceiling)> {
        match self.selection.as_slice() {
            &[id] => match self.session.model.elements.get(id) {
                Some(Element::Ceiling(c)) => Some((id, c.clone())),
                _ => None,
            },
            _ => None,
        }
    }

    /// Edit Slopes on the selected ceiling, in a reflected ceiling plan that shows it: the one open, else its level's.
    pub(crate) fn edit_ceiling_slopes(&mut self) {
        let Some((id, c)) = self.selected_ceiling() else {
            self.status = Status { text: t("select the ceiling to slope first").into(), error: true, folders: Vec::new() };
            return;
        };
        let m = &self.session.model;
        if m.finish_of(id).is_some() {
            let text = t("this ceiling follows its room and stays level: disconnect it from the room in Properties first");
            self.status = Status { text: text.into(), error: true, folders: Vec::new() };
            return;
        }
        let Some(level) = m.elements.id(c.level) else { return };
        let here = matches!(self.sheet, Sheet::Ceiling(view) if m.plan_level(view) == Some(level));
        if !here {
            self.open_sheet(Sheet::Ceiling(level));
            self.selection = vec![id];
        }
        // The slope to begin with, as the project's units say one, until another is typed.
        if [Units::default(), Units::FeetInches].map(|u| Fields::of(u).slope).contains(&self.ceiling_slopes.slope) {
            self.ceiling_slopes.slope = Fields::of(self.session.model.units).slope;
        }
        self.set_tool(Tool::CeilingSlopes(None));
        self.fill_ceiling_flat();
    }

    /// The Options Bar's Flat Top At as the selected ceiling has it.
    fn fill_ceiling_flat(&mut self) {
        let flat = self.selected_ceiling().and_then(|(_, c)| c.flat_at);
        self.ceiling_slopes.flat = flat.map(|f| self.length_said(f)).unwrap_or_default();
    }

    /// `mm` with its unit, to be typed over; as a field says it where the project rounds it to another length.
    fn length_said(&self, mm: f64) -> String {
        let m = &self.session.model;
        let said = m.with_unit(mm);
        if m.units.parse(&said).is_some_and(|back| (back - mm).abs() < 0.01) { said } else { m.field(mm) }
    }

    /// Edit Slopes left, the ceiling still selected.
    pub(crate) fn finish_ceiling_slopes(&mut self) {
        self.set_tool(Tool::Modify);
    }

    /// Whether Edit Slopes can start on what is selected: one ceiling that no room keeps level.
    pub(crate) fn can_edit_slopes(&self) -> bool {
        self.selected_ceiling().is_some_and(|(id, _)| self.session.model.finish_of(id).is_none())
    }

    /// The slope typed on the Options Bar, or none and why.
    fn typed_ceiling_slope(&mut self) -> Option<f64> {
        let slope = self.typed_pitch(&self.ceiling_slopes.slope);
        if slope.is_none() {
            let text = tf("`{}` is not a slope: type degrees (30°), a pitch (6/12) or a percent (50%)", &[&self.ceiling_slopes.slope]);
            self.status = Status { text, error: true, folders: Vec::new() };
        }
        slope
    }

    fn set_ceiling_slopes(&mut self, id: Id, slopes: &[f64]) -> bool {
        let done = self.run("modify", json!({"id": id, "slopes": slopes})).is_some();
        self.fill_ceiling_flat();
        done
    }

    /// A click at `q` with Edit Slopes, `picked` the edge in hand.
    pub(crate) fn ceiling_slope_click(&mut self, picked: Option<usize>, q: P2, within: f64) {
        let Some((id, c)) = self.selected_ceiling() else { return };
        let Some(edge) = edge_at(&c, q, within) else {
            self.tool = Tool::CeilingSlopes(None);
            return;
        };
        let mut all = slopes(&c);
        let now = all.get(edge).copied().unwrap_or(0.0);
        let next = if now > 0.0 && picked == Some(edge) {
            0.0
        } else if now > 0.0 {
            self.ceiling_slopes.slope = said(now, &self.session.model);
            self.tool = Tool::CeilingSlopes(Some(edge));
            return;
        } else {
            match self.typed_ceiling_slope() {
                Some(slope) if slope > 0.0 => slope,
                _ => return,
            }
        };
        if let Some(s) = all.get_mut(edge) {
            *s = next;
        }
        if self.set_ceiling_slopes(id, &all) {
            self.tool = Tool::CeilingSlopes((next > 0.0).then_some(edge));
        }
    }

    /// Edit Slopes' Options Bar: the picked edge's slope (or the next one's), every edge or none at once, where the slopes
    /// stop, and how high the ceiling gets.
    pub(crate) fn ceiling_slope_options(&mut self, ui: &mut Ui, picked: Option<usize>) {
        let Some((id, c)) = self.selected_ceiling() else { return };
        let enter = |ui: &Ui, r: &egui::Response| r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        let l = ui.label(t("Slope:"));
        let hint = if self.session.model.units.imperial() { "6/12" } else { "30°" };
        let r = ui
            .add(TextEdit::singleline(&mut self.ceiling_slopes.slope).desired_width(56.0).hint_text(hint))
            .labelled_by(l.id)
            .on_hover_text(t("Degrees (30°), a pitch (6/12) or a percent (50%): the picked edge's, or what the next edge clicked gets"));
        if enter(ui, &r)
            && let Some(edge) = picked
            && let Some(slope) = self.typed_ceiling_slope()
        {
            let mut all = slopes(&c);
            if let Some(s) = all.get_mut(edge) {
                *s = slope;
            }
            self.set_ceiling_slopes(id, &all);
        }
        if ui.button(t("Slope All Edges")).on_hover_text(t("Every edge rises at this slope, as under a hip roof")).clicked()
            && let Some(slope) = self.typed_ceiling_slope()
        {
            self.set_ceiling_slopes(id, &vec![slope; c.boundary.len()]);
        }
        if ui.add_enabled(c.sloped(), egui::Button::new(t("Make Level"))).on_hover_text(t("No edge slopes")).clicked() {
            self.set_ceiling_slopes(id, &[]);
            self.tool = Tool::CeilingSlopes(None);
        }
        ui.separator();
        let l = ui.label(t("Flat Top At:"));
        let hint = t("None");
        let r = ui
            .add_enabled(c.sloped(), TextEdit::singleline(&mut self.ceiling_slopes.flat).desired_width(88.0).hint_text(hint))
            .labelled_by(l.id)
            .on_hover_text(t("How high over the level the slopes stop and the ceiling goes flat; empty, they rise until they meet"));
        if enter(ui, &r) {
            let typed = self.ceiling_slopes.flat.trim().to_string();
            match (typed.is_empty(), self.session.model.units.parse(&typed)) {
                (true, _) => {
                    self.run("modify", json!({"id": id, "flat_at": Value::Null}));
                }
                (false, Some(mm)) => {
                    if self.run("modify", json!({"id": id, "flat_at": mm})).is_some() {
                        self.fill_ceiling_flat();
                    }
                }
                (false, None) => {
                    self.status = Status { text: tf("`{}` is not a length", &[&typed]), error: true, folders: Vec::new() };
                }
            }
        }
        if let Some((_, c)) = self.selected_ceiling().filter(|(_, c)| c.sloped()) {
            let m = &self.session.model;
            let peak = m.ceiling_heights(&c).1 - m.elevation(c.level);
            ui.separator();
            ui.label(tf("Peak Height: {}", &[&m.with_unit(peak)]));
        }
    }

    /// The slopes of the selected ceiling over its reflected plan while they are edited: an arrow from each edge that slopes,
    /// the way it rises, with its slope; the picked edge and the one a click would take, lit.
    pub(crate) fn ceiling_slope_overlay(&self, ui: &Ui, m: &Model, v: &View, rect: Rect) {
        let Tool::CeilingSlopes(picked) = self.tool else { return };
        let Some((_, c)) = self.selected_ceiling() else { return };
        let p = ui.painter_at(rect);
        let accent = canvas_pal().accent;
        let at = |q: P2| {
            let (x, y) = v.px(q);
            rect.min + vec2(x, y)
        };
        let hover = ui
            .input(|i| i.pointer.hover_pos())
            .filter(|h| rect.contains(*h))
            .and_then(|h| edge_at(&c, v.mm((h.x - rect.min.x, h.y - rect.min.y)), f64::from(PICK) / v.scale));
        let shape = m.ceiling_shape(&c).ok().flatten();
        let creases: Vec<(Pos2, Pos2)> = shape.iter().flat_map(|s| &s.creases).map(|(a, b)| (at(*a), at(*b))).collect();
        let inward = if geom::area(&c.boundary) < 0.0 { -1.0 } else { 1.0 };
        for (i, ((a, b), slope)) in geom::ring_edges(&c.boundary).zip(slopes(&c)).enumerate() {
            let (from, to) = (at(a), at(b));
            let wide = match (picked == Some(i), hover == Some(i), slope > 0.0) {
                (true, ..) => 5.0,
                (_, true, _) => 4.0,
                (_, _, true) => 2.0,
                _ => continue,
            };
            p.line_segment([from, to], Stroke::new(wide, accent));
            if slope <= 0.0 {
                continue;
            }
            // Too short on screen to hold an arrow and its slope: the edge lit says it slopes.
            if from.distance(to) < 24.0 {
                continue;
            }
            let mid = (a + b) * 0.5;
            let foot = at(mid);
            let way = at(mid + (b - a).unit().perp() * (inward * 1000.0)) - foot;
            let (u, side) = (way.normalized(), way.normalized().rot90());
            let text = said(slope, m);
            // How far the label reaches along the arrow, its soft background with it.
            let size = p.layout_no_wrap(text.clone(), FontId::proportional(12.0), pal().accent).size() + vec2(6.0, 2.0);
            let long = u.x.abs() * size.x + u.y.abs() * size.y;
            let turns = crossed(foot, u, creases.iter().copied());
            let (mut tip, mut label) = (34.0_f32, 38.0 + long / 2.0);
            // Where the slope is too narrow for both, the arrow stays on it and the label goes just inside the flat top, if it
            // fits there: never across the line between them.
            if let Some(&edge) = turns.first()
                && label + long / 2.0 + 4.0 > edge
            {
                let past = edge + 4.0 + long / 2.0;
                let flat = c.flat_at.is_some() && turns.get(1).is_none_or(|next| past + long / 2.0 + 4.0 <= *next);
                if flat {
                    (tip, label) = (tip.min(edge - 4.0).max(12.0), past);
                }
            }
            let head = foot + u * tip;
            p.line_segment([foot, head - u * 6.0], Stroke::new(1.5, accent));
            p.add(egui::Shape::convex_polygon(vec![head, head - u * 9.0 + side * 4.0, head - u * 9.0 - side * 4.0], accent, Stroke::NONE));
            tag(&p, foot + u * label, Align2::CENTER_CENTER, text);
        }
    }
}

/// Where the ray from `foot` along `u` (one long) crosses `lines`, how far along it, nearest first.
fn crossed(foot: Pos2, u: Vec2, lines: impl Iterator<Item = (Pos2, Pos2)>) -> Vec<f32> {
    let cross = |a: Vec2, b: Vec2| a.x * b.y - a.y * b.x;
    let mut at: Vec<f32> = lines
        .filter_map(|(a, b)| {
            let (along, to) = (b - a, a - foot);
            let across = cross(u, along);
            // Side by side with it, or a point.
            if across.abs() < 1e-3 {
                return None;
            }
            let (far, on) = (cross(to, along) / across, cross(to, u) / across);
            (far > 1.0 && (0.0..=1.0).contains(&on)).then_some(far)
        })
        .collect();
    at.sort_by(f32::total_cmp);
    at
}

pub(crate) const EDIT_SLOPES: &str =
    msg!("Edit Slopes: click the edges the ceiling rises from, each at its own slope; two opposite edges make a vault, every edge a hip");

pub(crate) const FINISH: &str = msg!("Finish: leave Edit Slopes; the ceiling keeps its slopes");
