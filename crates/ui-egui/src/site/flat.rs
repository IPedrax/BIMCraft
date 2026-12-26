//! Site > Flat Contours: ground from a drawing whose contours are all flat
//! ([the site](../../../../docs/areas/site.md#ground-from-flat-contours)). One box: which layers hold the main contours and
//! which those between, the height between one and the next, and the drawing itself, where a line dragged across its contours
//! gives each a height. It draws what `flat_contours` works out and makes ground with `toposolid_import`.

use bimcraft_core::geom::P2;
use bimcraft_core::model::{Element, Id, Model};
use bimcraft_core::site::flat::{self, Heights, MAJOR_EVERY};
use bimcraft_core::units::Units;
use bimcraft_i18n::msg;
use egui::{
    Align, Align2, Button, Color32, ComboBox, Context, FontId, Grid, Id as UiId, Layout, PointerButton, Pos2, Rect, RichText, ScrollArea,
    Sense, Shape, Stroke, TextEdit, Ui, Vec2,
};
use serde_json::{Value, json};

use crate::lang::{t, tf};
use crate::popup::Modal;
use crate::style::pal;
use crate::{BimApp, Icon, Status};

/// The colours of the lowest contour and of the highest.
const LOW: Color32 = Color32::from_rgb(52, 140, 120);
const HIGH: Color32 = Color32::from_rgb(196, 104, 40);
/// The picture's size.
const PICTURE: Vec2 = Vec2::new(470.0, 400.0);
/// The shortest drag that is a line, points.
const DRAG: f32 = 8.0;

/// What a layer of the drawing holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Holds {
    Main,
    Between,
    Other,
}

impl Holds {
    const ALL: [Holds; 3] = [Holds::Main, Holds::Between, Holds::Other];

    fn label(self) -> &'static str {
        match self {
            Holds::Main => msg!("Main contours"),
            Holds::Between => msg!("Sub contours"),
            Holds::Other => msg!("No contours"),
        }
    }
}

/// A line dragged across the contours: the height of the first it crosses, as typed, and whether the ground falls along it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Across {
    pub(crate) ends: [P2; 2],
    pub(crate) start: String,
    pub(crate) falls: bool,
}

/// What is asked of the drawing: what a change of works the heights out again.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Asked {
    pub(crate) cad: Id,
    pub(crate) layers: Vec<(String, Holds)>,
    pub(crate) interval: String,
    pub(crate) every: String,
    pub(crate) zero: String,
    pub(crate) lines: Vec<Across>,
}

/// The Flat Contours box.
pub(crate) struct FlatBox {
    pub(crate) asked: Asked,
    /// What was worked out, and what it was worked out from.
    pub(crate) found: Heights,
    done: Option<Asked>,
    pub(crate) error: Option<String>,
    /// The picture: the place at its middle, points a millimetre, and where it was drawn last.
    pub(crate) middle: P2,
    pub(crate) scale: f64,
    pub(crate) rect: Rect,
    /// Where the line being dragged began.
    from: Option<P2>,
}

impl FlatBox {
    fn screen(&self, q: P2) -> Pos2 {
        let d = (q - self.middle) * self.scale;
        self.rect.center() + Vec2::new(d.0 as f32, -d.1 as f32)
    }

    fn place(&self, p: Pos2) -> P2 {
        let d = p - self.rect.center();
        self.middle + P2(f64::from(d.x), -f64::from(d.y)) * (1.0 / self.scale)
    }

    /// The whole drawing in the picture.
    fn fit(&mut self) {
        let all = self.found.contours.iter().flat_map(|c| &c.pieces).flat_map(|p| &p.0);
        let (lo, hi) = all.fold((P2(f64::MAX, f64::MAX), P2(f64::MIN, f64::MIN)), |(lo, hi), q| {
            (P2(lo.0.min(q.0), lo.1.min(q.1)), P2(hi.0.max(q.0), hi.1.max(q.1)))
        });
        if lo.0 <= hi.0 {
            self.middle = (lo + hi) * 0.5;
            let room = PICTURE - Vec2::splat(28.0);
            self.scale = (f64::from(room.x) / (hi.0 - lo.0).max(1.0)).min(f64::from(room.y) / (hi.1 - lo.1).max(1.0));
        }
    }
}

impl Asked {
    /// `toposolid_import`'s `layers` and `flat`; an error says what is typed that is no height.
    fn fields(&self, units: Units) -> Result<(Value, Value), String> {
        let length = |what: &str, v: &str| units.parse(v.trim()).ok_or_else(|| tf("{}: `{}` is not a length", &[t(what), v.trim()]));
        let of = |h: Holds| self.layers.iter().filter(|(_, x)| *x == h).map(|(n, _)| n.as_str()).collect::<Vec<_>>();
        let (main, between) = (of(Holds::Main), of(Holds::Between));
        if main.is_empty() && between.is_empty() {
            return Err(t("Say which layers hold the contours.").to_string());
        }
        let lines = self
            .lines
            .iter()
            .map(|l| Ok(json!({"line": l.ends, "start": length(msg!("Starts at"), &l.start)?, "falls": l.falls})))
            .collect::<Result<Vec<_>, String>>()?;
        let every = self.every.trim();
        let every: u32 = every.parse().map_err(|_| tf("{}: `{}` is not a whole number", &[t(msg!("A main one every")), every]))?;
        let flat = json!({
            "interval": length(msg!("Contour Interval"), &self.interval)?,
            "major_layers": main,
            "major_every": every,
            "zero": length(msg!("Height at Project Zero"), &self.zero)?,
            "lines": lines,
        });
        Ok((json!(between), flat))
    }
}

/// The placed drawings of the project, by name.
fn drawings(m: &Model) -> Vec<(Id, String)> {
    let of = |(id, e): (&Id, &Element)| match e {
        Element::CadImport(c) => Some((*id, format!("{} ({id})", c.cad))),
        _ => None,
    };
    m.elements.iter().filter_map(of).collect()
}

/// The layers of placed drawing `id` that have lines, each with what its name says it holds; where no name says, all contours.
fn layers(m: &Model, id: Id) -> Vec<(String, Holds)> {
    let Some(Element::CadImport(ci)) = m.elements.get(id) else { return Vec::new() };
    let Some(cad) = m.cads.get(&ci.cad) else { return Vec::new() };
    let mut names: Vec<&str> = (cad.dxf().entities.iter())
        .filter(|e| cad.shows(e, &ci.hidden) && !bimcraft_core::cad::paths(&e.shape).is_empty())
        .map(|e| e.layer.as_str())
        .collect();
    names.sort_unstable();
    names.dedup();
    let (main, between) = flat::guess(names.iter().copied());
    let none = main.is_empty() && between.is_empty();
    let holds = |n: &str| match () {
        () if main.iter().any(|x| x == n) => Holds::Main,
        () if none || between.iter().any(|x| x == n) => Holds::Between,
        () => Holds::Other,
    };
    names.into_iter().map(|n| (n.to_string(), holds(n))).collect()
}

impl BimApp {
    /// Site > Model Site > Flat Contours.
    pub(crate) fn flat_contours_button(&mut self, ui: &mut Ui) {
        let tip = msg!("Flat Contours: ground from a drawing whose contours have no heights; a line across them gives each its own");
        if crate::stacked_button(ui, Icon::FlatContours, "Flat Contours", self.site.flat.is_some(), tip).clicked() {
            self.open_flat_contours(None);
        }
    }

    /// The box, on drawing `on`, else the one selected or the first the project has.
    pub(crate) fn open_flat_contours(&mut self, on: Option<Id>) {
        let m = &self.session.model;
        let is = |id: &Id| matches!(m.elements.get(*id), Some(Element::CadImport(_)));
        let Some(cad) = on.or_else(|| self.selection.iter().copied().find(is)).or_else(|| m.elements.keys().copied().find(is)) else {
            let text = t("Bring the contour drawing in first: Insert > Import CAD.").into();
            self.status = Status { text, error: true, folders: Vec::new() };
            return;
        };
        let units = m.units;
        self.site.flat = Some(FlatBox {
            asked: Asked {
                cad,
                layers: layers(m, cad),
                interval: units.length(1000.0),
                every: MAJOR_EVERY.to_string(),
                // How high the site says the project's zero stands is what a survey's heights count from.
                zero: units.length(m.site().height),
                lines: Vec::new(),
            },
            found: Heights::default(),
            done: None,
            error: None,
            middle: P2(0.0, 0.0),
            scale: 1.0,
            rect: Rect::ZERO,
            from: None,
        });
        self.work_out_flat();
        if let Some(b) = self.site.flat.as_mut() {
            b.fit();
        }
    }

    /// The heights worked out again where what is asked has changed.
    fn work_out_flat(&mut self) {
        let model = self.session.model.clone();
        let Some(b) = self.site.flat.as_mut() else { return };
        if b.done.as_ref() == Some(&b.asked) {
            return;
        }
        b.done = Some(b.asked.clone());
        let found = b.asked.fields(model.units).and_then(|(layers, mut p)| {
            p["layers"] = layers;
            flat::query("flat_contours", &p, true).and_then(|q| flat::heights(&model, b.asked.cad, &q))
        });
        match found {
            Ok(h) => (b.found, b.error) = (h, None),
            Err(e) => b.error = Some(e),
        }
    }

    /// The ground made of the contours that have a height, selected. A refusal stays in the box.
    pub(crate) fn make_flat_ground(&mut self) {
        let level = self.plan_level().or_else(|| self.session.model.levels().first().map(|(id, _)| *id));
        let units = self.session.model.units;
        let Some(b) = self.site.flat.as_ref() else { return };
        let (cad, fields) = (b.asked.cad, b.asked.fields(units));
        let done = fields.and_then(|(layers, flat)| {
            let mut p = json!({"import": cad, "layers": layers, "flat": flat, "level": level});
            if let Some(ty) = self.types.get("toposolid") {
                p["type"] = json!(ty);
            }
            self.exec("toposolid_import", &p)
        });
        match done {
            Ok(v) => {
                self.site.flat = None;
                self.selection = v["id"].as_u64().into_iter().collect();
                let of = |k: &str| v["flat"][k].as_u64().unwrap_or(0);
                let text = match of("unset") {
                    0 => tf("Ground made of {} contours", &[&of("set").to_string()]),
                    n => tf("Ground made of {} contours; {} with no height left out", &[&of("set").to_string(), &n.to_string()]),
                };
                self.status = Status { text, error: false, folders: Vec::new() };
            }
            Err(e) => {
                if let Some(b) = self.site.flat.as_mut() {
                    b.error = Some(e);
                }
            }
        }
    }

    pub(crate) fn flat_contours_window(&mut self, ctx: &Context) {
        if self.site.flat.is_none() {
            return;
        }
        self.work_out_flat();
        let model = self.session.model.clone();
        let units = model.units;
        let all = drawings(&model);
        let Some(b) = self.site.flat.as_mut() else { return };
        if !all.iter().any(|(id, _)| *id == b.asked.cad) {
            self.site.flat = None;
            return;
        }
        let was = b.asked.cad;
        let (mut make, mut close) = (false, false);
        let r = Modal::new(UiId::unique("site-flat-contours"), t("Flat Contours"))
            .icon(crate::icons::Icon::FlatContours)
            .width(860.0)
            .show(ctx, |ui| {
                crate::popup::body(ui, |ui| {
                    ui.add_space(4.0);
                    ui.horizontal_top(|ui| {
                        ui.vertical(|ui| {
                            picture(ui, b, units);
                            ui.label(
                                RichText::new(t("Drag a line across the contours. The wheel zooms, the middle button pans."))
                                    .color(pal().muted),
                            );
                        });
                        ui.add_space(8.0);
                        ui.vertical(|ui| asked(ui, &mut b.asked, &all, units));
                    });
                    ui.add_space(4.0);
                    ui.separator();
                    found(ui, b, units);
                });
                crate::popup::footer(ui, |ui| {
                    ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                        close = ui.button(t("Cancel")).clicked();
                        let any = b.error.is_none() && b.found.contours.iter().any(|c| c.z.is_some());
                        make = ui
                            .add_enabled(any, Button::new(t("Make Toposolid")))
                            .on_disabled_hover_text(t("Drag a line across the contours first"))
                            .clicked();
                    });
                });
            });
        if b.asked.cad != was {
            // Another drawing: its own layers, and no line across it yet.
            (b.asked.layers, b.asked.lines) = (layers(&model, b.asked.cad), Vec::new());
            self.work_out_flat();
            if let Some(b) = self.site.flat.as_mut() {
                b.fit();
            }
        } else if make {
            self.make_flat_ground();
        } else if close || r.should_close() {
            self.site.flat = None;
        }
    }
}

/// The colour of height `z` between `lo` and `hi`.
fn tint(z: f64, lo: f64, hi: f64) -> Color32 {
    LOW.lerp_to_gamma(HIGH, if hi > lo { ((z - lo) / (hi - lo)) as f32 } else { 0.0 })
}

/// The lowest and the highest height given.
fn range(h: &Heights) -> Option<(f64, f64)> {
    let zs = h.contours.iter().filter_map(|c| c.z);
    zs.fold(None, |r, z| Some(r.map_or((z, z), |(lo, hi): (f64, f64)| (lo.min(z), hi.max(z)))))
}

/// A line from `a` to `b` with a small head, whatever its length.
fn arrow(p: &egui::Painter, a: Pos2, b: Pos2, stroke: Stroke) {
    p.line_segment([a, b], stroke);
    let way = (b - a).normalized() * 9.0;
    for turn in [0.45_f32, -0.45] {
        p.line_segment([b, b - egui::emath::Rot2::from_angle(turn) * way], stroke);
    }
}

/// The drawing's contours, in the colour of their heights and grey without one, with the lines across them; where a new one
/// is dragged.
fn picture(ui: &mut Ui, b: &mut FlatBox, units: Units) {
    let (r, p) = ui.allocate_painter(PICTURE, Sense::click_and_drag());
    b.rect = r.rect;
    p.rect(r.rect, 4.0, pal().surface, Stroke::new(1.0, pal().border), egui::StrokeKind::Inside);
    let p = p.with_clip_rect(r.rect.shrink(1.0));
    if let Some(at) = r.hover_pos() {
        let turned = ui.input(|i| i.smooth_scroll_delta.y);
        if turned != 0.0 {
            let under = b.place(at);
            b.scale = (b.scale * f64::from(turned / 200.0).exp()).clamp(1e-7, 10.0);
            b.middle = b.middle + (under - b.place(at));
        }
    }
    if r.dragged_by(PointerButton::Middle) {
        let d = r.drag_delta();
        b.middle = b.middle - P2(f64::from(d.x), -f64::from(d.y)) * (1.0 / b.scale);
    }
    let (lo, hi) = range(&b.found).unwrap_or_default();
    let font = FontId::proportional(10.5);
    let mut heights = Vec::new();
    for c in &b.found.contours {
        let color = c.z.map_or(pal().muted.gamma_multiply(0.7), |z| tint(z, lo, hi));
        let stroke = Stroke::new(if c.major { 2.2 } else { 1.1 }, color);
        for (pts, closed) in &c.pieces {
            // Points that fall within a point of the one before draw nothing more.
            let mut line: Vec<Pos2> = Vec::with_capacity(pts.len().min(4096));
            for q in pts.iter().map(|q| b.screen(*q)) {
                if line.last().is_none_or(|l: &Pos2| l.distance(q) >= 1.0) {
                    line.push(q);
                }
            }
            if *closed {
                line.extend(line.first().copied());
            }
            p.add(Shape::line(line, stroke));
        }
        let longest = c.pieces.iter().max_by_key(|(pts, _)| pts.len());
        if let (true, Some(z), Some((pts, _))) = (c.major, c.z, longest) {
            heights.extend(pts.get(pts.len() / 3).map(|q| (b.screen(*q), units.length(z), color)));
        }
    }
    let tag = |at: Pos2, text: String, color: Color32| {
        let g = p.layout_no_wrap(text, font.clone(), color);
        let room = Align2::CENTER_CENTER.anchor_size(at, g.size()).expand(1.5);
        p.rect_filled(room, 2.0, pal().surface);
        p.galley(room.min + Vec2::splat(1.5), g, color);
    };
    for (at, text, color) in heights {
        tag(at, text, color);
    }
    let accent = Stroke::new(1.8, pal().accent);
    for (n, l) in b.asked.lines.iter().enumerate() {
        let [a, c] = l.ends.map(|q| b.screen(q));
        arrow(&p, a, c, accent);
        p.circle_filled(a, 8.0, pal().primary_fill);
        p.text(a, Align2::CENTER_CENTER, n + 1, FontId::proportional(11.0), crate::style::on_primary());
    }
    for (at, _) in &b.found.issues {
        p.circle_stroke(b.screen(*at), 6.0, Stroke::new(1.8, pal().error));
    }
    // A line dragged: made when the button is let go.
    if r.drag_started_by(PointerButton::Primary) {
        b.from = ui.input(|i| i.pointer.press_origin()).map(|q| b.place(q));
    }
    let Some(from) = b.from else { return };
    let Some(at) = r.interact_pointer_pos().or(r.hover_pos()) else { return };
    arrow(&p, b.screen(from), at, accent);
    if r.drag_stopped() {
        b.from = None;
        if b.screen(from).distance(at) >= DRAG && b.asked.lines.len() < flat::MAX_LINES {
            let ends = [from, b.place(at)];
            // Where it starts on a contour that has a height, it starts at that.
            let known = b.found.first_height(&ends).map(|z| units.length(z));
            let start = known.or_else(|| b.asked.lines.last().map(|l| l.start.clone())).unwrap_or_else(|| units.length(0.0));
            b.asked.lines.push(Across { ends, start, falls: false });
        }
    }
}

/// The drawing, its layers, the interval and the lines, to change.
fn asked(ui: &mut Ui, a: &mut Asked, all: &[(Id, String)], units: Units) {
    Grid::new("site-flat-fields").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
        let l = ui.label(t("Drawing"));
        let shown = all.iter().find(|(id, _)| *id == a.cad).map_or("", |(_, n)| n.as_str());
        let c = ComboBox::from_id_salt("site-flat-drawing").selected_text(shown).width(190.0).show_ui(ui, |ui| {
            for (id, n) in all {
                ui.selectable_value(&mut a.cad, *id, n);
            }
        });
        c.response.labelled_by(l.id);
        ui.end_row();
        for (label, value, unit, tip) in [
            (msg!("Contour Interval"), &mut a.interval, units.name(), msg!("The height between a contour and the next")),
            (
                msg!("A main one every"),
                &mut a.every,
                t(msg!("contours")),
                msg!("The main contours are checked to stand at whole multiples"),
            ),
            (
                msg!("Height at Project Zero"),
                &mut a.zero,
                units.name(),
                msg!("The survey's height that the project's zero stands at: the ground is made that much lower"),
            ),
        ] {
            let l = ui.label(t(label));
            ui.horizontal(|ui| {
                ui.add_sized([90.0, 20.0], TextEdit::singleline(value)).labelled_by(l.id).on_hover_text(t(tip));
                ui.label(RichText::new(unit).color(pal().muted));
            });
            ui.end_row();
        }
    });
    ui.add_space(6.0);
    ui.label(RichText::new(t("Layers")).strong());
    ScrollArea::vertical().id_salt("site-flat-layers").max_height(108.0).show(ui, |ui| {
        Grid::new("site-flat-layers").num_columns(2).spacing([10.0, 4.0]).show(ui, |ui| {
            for (n, holds) in &mut a.layers {
                let c = ComboBox::from_id_salt(("site-flat-layer", n.as_str())).selected_text(t(holds.label())).width(125.0).show_ui(
                    ui,
                    |ui| {
                        for h in Holds::ALL {
                            ui.selectable_value(holds, h, t(h.label()));
                        }
                    },
                );
                let l = ui.add(egui::Label::new(n.as_str()).truncate());
                c.response.labelled_by(l.id);
                ui.end_row();
            }
        });
    });
    ui.add_space(6.0);
    ui.label(RichText::new(t("Lines across")).strong());
    if a.lines.is_empty() {
        ui.add(
            egui::Label::new(
                RichText::new(t("None yet: drag one in the picture, from a contour whose height you know.")).color(pal().muted),
            )
            .wrap(),
        );
    }
    let mut gone = None;
    ScrollArea::vertical().id_salt("site-flat-lines").max_height(110.0).show(ui, |ui| {
        Grid::new("site-flat-lines").num_columns(5).spacing([8.0, 4.0]).show(ui, |ui| {
            for (n, line) in a.lines.iter_mut().enumerate() {
                ui.label(RichText::new((n + 1).to_string()).strong());
                let l = ui.label(t("Starts at"));
                ui.add_sized([80.0, 20.0], TextEdit::singleline(&mut line.start))
                    .labelled_by(l.id)
                    .on_hover_text(t("The height of the first contour it crosses"));
                let way = |falls: bool| t(if falls { msg!("falls") } else { msg!("rises") });
                ComboBox::from_id_salt(("site-flat-way", n)).selected_text(way(line.falls)).width(70.0).show_ui(ui, |ui| {
                    for falls in [false, true] {
                        ui.selectable_value(&mut line.falls, falls, way(falls));
                    }
                });
                if ui.small_button("×").on_hover_text(t("Delete")).clicked() {
                    gone = Some(n);
                }
                ui.end_row();
            }
        });
    });
    if let Some(n) = gone {
        a.lines.remove(n);
    }
}

/// What came of it: how many contours have a height, what is wrong, and every start moved at once where the main contours
/// say all are off by as much.
fn found(ui: &mut Ui, b: &mut FlatBox, units: Units) {
    if let Some(e) = &b.error {
        ui.add(egui::Label::new(RichText::new(e).color(pal().error)).wrap());
        return;
    }
    let (all, set) = (b.found.contours.len(), b.found.contours.iter().filter(|c| c.z.is_some()).count());
    let mut said = tf("{} of {} contours have a height", &[&set.to_string(), &all.to_string()]);
    if let Some((lo, hi)) = range(&b.found) {
        said = tf("{}, from {} to {}", &[&said, &units.length_with_unit(lo), &units.length_with_unit(hi)]);
    }
    if set < all && set > 0 {
        said = tf("{}. The grey ones will be left out", &[&said]);
    }
    ui.label(said);
    if let Some(by) = b.found.shift {
        let text = tf("Move Every Start by {}", &[&units.length_with_unit(by)]);
        if ui.button(text).on_hover_text(t("So the main contours stand at whole multiples of their interval")).clicked() {
            for l in &mut b.asked.lines {
                if let Some(z) = units.parse(l.start.trim()) {
                    l.start = units.length(z + by);
                }
            }
        }
    }
    ScrollArea::vertical().id_salt("site-flat-issues").max_height(64.0).auto_shrink([false, true]).show(ui, |ui| {
        for (_, message) in b.found.issues.iter().take(100) {
            ui.label(RichText::new(message).color(pal().error));
        }
    });
}
