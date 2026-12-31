//! Site > Flat Contours: ground from a drawing whose contours are all flat
//! ([the site](../../../../docs/areas/site.md#ground-from-flat-contours)). One box: which layers hold the main contours and
//! which those between, the height between one and the next, and the drawing itself, each contour in the colour of the height
//! `flat_contours` works out for it. Where the drawing says no heights, the lowest is typed, or a contour is clicked and its
//! own is. It makes ground with `toposolid_import`.

use bimcraft_core::geom::P2;
use bimcraft_core::model::{Element, Id, Model};
use bimcraft_core::site::flat::{self, By, Heights, MAJOR_EVERY, Query, Traced};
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
/// How near a contour a click picks it, points.
const PICK: f32 = 8.0;

/// The field that says how often a main contour comes.
const EVERY: &str = msg!("A main one every");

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

/// The height of the contour at a place, as typed.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Given {
    pub(crate) at: P2,
    pub(crate) z: String,
}

/// What is asked of the drawing: what a change of works the heights out again.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Asked {
    pub(crate) cad: Id,
    pub(crate) layers: Vec<(String, Holds)>,
    /// The height between a contour and the next; empty, as the heights written in the drawing have it.
    pub(crate) interval: String,
    pub(crate) every: String,
    pub(crate) zero: String,
    /// The lowest contour's height, where nothing else says one.
    pub(crate) lowest: String,
    pub(crate) flip: bool,
    pub(crate) known: Vec<Given>,
}

/// The Flat Contours box.
pub(crate) struct FlatBox {
    pub(crate) asked: Asked,
    /// What was worked out, and what it was worked out from.
    pub(crate) found: Heights,
    done: Option<Asked>,
    /// The drawing's contours joined, and what of the question that hangs on.
    traced: Option<(Id, Query, Traced)>,
    pub(crate) error: Option<String>,
    /// The picture: the place at its middle, points a millimetre, and where it was drawn last.
    pub(crate) middle: P2,
    pub(crate) scale: f64,
    pub(crate) rect: Rect,
    /// Whether the height given last is to be typed over.
    typing: bool,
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
        let all = self.found.contours.iter().flat_map(|c| &c.points);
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
        let known = self
            .known
            .iter()
            .filter(|k| !k.z.trim().is_empty())
            .map(|k| Ok(json!({"at": k.at, "z": length(msg!("Height"), &k.z)?})))
            .collect::<Result<Vec<_>, String>>()?;
        let every = self.every.trim();
        let every: u32 = every.parse().map_err(|_| tf("{}: `{}` is not a whole number", &[t(EVERY), every]))?;
        // Left empty, the drawing's own written heights say it, and the lowest is worked out.
        let or_none = |what: &str, v: &str| if v.trim().is_empty() { Ok(None) } else { length(what, v).map(Some) };
        let flat = json!({
            "interval": or_none(msg!("Contour Interval"), &self.interval)?,
            "major_layers": main,
            "major_every": every,
            "zero": length(msg!("Height at Project Zero"), &self.zero)?,
            "lowest": or_none(msg!("Lowest contour at"), &self.lowest)?,
            "flip": self.flip,
            "known": known,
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
        let tip =
            msg!("Flat Contours: ground from a drawing whose contours are all drawn flat; their heights are worked out from how they lie");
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
                interval: String::new(),
                every: MAJOR_EVERY.to_string(),
                // How high the site says the project's zero stands is what a survey's heights count from.
                zero: units.length(m.site().height),
                lowest: String::new(),
                flip: false,
                known: Vec::new(),
            },
            found: Heights::default(),
            done: None,
            traced: None,
            error: None,
            middle: P2(0.0, 0.0),
            scale: 1.0,
            rect: Rect::ZERO,
            typing: false,
        });
        self.fresh_flat();
    }

    /// A drawing just picked: its heights worked out, the whole of it in the picture. Where no written height says how far
    /// apart its contours are, a metre until it is typed.
    fn fresh_flat(&mut self) {
        self.work_out_flat();
        let units = self.session.model.units;
        let Some(b) = self.site.flat.as_mut() else { return };
        b.asked.interval = units.length(b.found.written_interval.unwrap_or(1000.0));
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
        let traced = &mut b.traced;
        let cad = b.asked.cad;
        let found = b.asked.fields(model.units).and_then(|(layers, mut p)| {
            p["layers"] = layers;
            let q = flat::query("flat_contours", &p)?;
            // Joining the drawing's lines takes the longest: only where they or their layers changed.
            if !traced.as_ref().is_some_and(|(id, was, _)| *id == cad && was.traces_as(&q)) {
                *traced = Some((cad, q.clone(), flat::trace(&model, cad, &q)?));
            }
            traced.as_ref().map_or_else(|| Ok(Heights::default()), |(_, _, t)| t.heights(&q))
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
                                RichText::new(t("Click a contour to type its height. The wheel zooms, dragging pans.")).color(pal().muted),
                            );
                        });
                        ui.add_space(8.0);
                        ui.vertical(|ui| asked(ui, b, &all, units));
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
                            .on_disabled_hover_text(t("No contour has a height yet"))
                            .clicked();
                    });
                });
            });
        if b.asked.cad != was {
            // Another drawing: its own layers, and nothing said of it yet.
            (b.asked.layers, b.asked.known) = (layers(&model, b.asked.cad), Vec::new());
            (b.asked.interval, b.asked.lowest, b.asked.flip) = (String::new(), String::new(), false);
            self.fresh_flat();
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

/// The drawing's contours, in the colour of their heights and grey without one, the gaps joined dotted, with the heights given;
/// where a contour is clicked to give it one.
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
    if r.dragged_by(PointerButton::Middle) || r.dragged_by(PointerButton::Primary) {
        let d = r.drag_delta();
        b.middle = b.middle - P2(f64::from(d.x), -f64::from(d.y)) * (1.0 / b.scale);
    }
    let (lo, hi) = b.found.range().unwrap_or_default();
    let font = FontId::proportional(10.5);
    let mut heights: Vec<(Pos2, String, Color32)> = Vec::new();
    let mut nearest: Option<(f32, P2)> = None;
    let cursor = r.hover_pos().filter(|_| !r.dragged());
    for c in &b.found.contours {
        let color = c.z.map_or(pal().muted.gamma_multiply(0.7), |z| tint(z, lo, hi));
        let stroke = Stroke::new(if c.major { 2.2 } else { 1.1 }, color);
        // Points that fall within a point of the one before draw nothing more.
        let mut line: Vec<Pos2> = Vec::with_capacity(c.points.len().min(4096));
        for q in c.points.iter().map(|q| b.screen(*q)) {
            if line.last().is_none_or(|l: &Pos2| l.distance(q) >= 1.0) {
                line.push(q);
            }
        }
        if c.closed {
            line.extend(line.first().copied());
        }
        if let Some(at) = cursor {
            for w in line.windows(2) {
                let (u, v) = (w[1] - w[0], at - w[0]);
                let q = w[0] + u * (v.dot(u) / u.length_sq().max(1e-6)).clamp(0.0, 1.0);
                if q.distance(at) <= nearest.map_or(PICK, |(d, _)| d) {
                    nearest = Some((q.distance(at), b.place(q)));
                }
            }
        }
        // A height where none stands near yet: along the longer ones, over the picture.
        if let (Some(z), Some(at)) = (c.z, line.get(line.len() / 3)) {
            let long: f32 = line.windows(2).map(|w| w[0].distance(w[1])).sum();
            let clear = |h: &(Pos2, String, Color32)| (h.0.x - at.x).abs() > 44.0 || (h.0.y - at.y).abs() > 16.0;
            if long > 60.0 && r.rect.shrink2(Vec2::new(30.0, 10.0)).contains(*at) && heights.iter().all(clear) {
                heights.push((*at, units.length(z), color));
            }
        }
        p.add(Shape::line(line, stroke));
        for [from, to] in &c.bridges {
            let (from, to) = (b.screen(*from), b.screen(*to));
            if from.distance(to) >= 5.0 {
                // The straight segment that joins a gap, told from the drawing's own line.
                p.line_segment([from, to], Stroke::new(stroke.width + 1.0, pal().surface));
                p.extend(Shape::dashed_line(&[from, to], stroke, 2.5, 2.5));
            }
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
    for (n, k) in b.asked.known.iter().enumerate() {
        let at = b.screen(k.at);
        p.circle_filled(at, 8.0, pal().primary_fill);
        p.text(at, Align2::CENTER_CENTER, n + 1, FontId::proportional(11.0), crate::style::on_primary());
    }
    for (at, _) in &b.found.issues {
        p.circle_stroke(b.screen(*at), 6.0, Stroke::new(1.8, pal().error));
    }
    let Some((_, at)) = nearest else { return };
    p.circle_stroke(b.screen(at), 5.0, Stroke::new(1.8, pal().accent));
    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    if r.clicked() && b.asked.known.len() < flat::MAX_KNOWN {
        b.asked.known.push(Given { at, z: String::new() });
        b.typing = true;
    }
}

/// The drawing, its layers, the interval and the heights given, to change.
fn asked(ui: &mut Ui, b: &mut FlatBox, all: &[(Id, String)], units: Units) {
    let a = &mut b.asked;
    let between = a.layers.iter().any(|(_, h)| *h == Holds::Between);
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
            (EVERY, &mut a.every, t(msg!("contours")), msg!("The main contours are checked to stand at whole multiples")),
            (
                msg!("Height at Project Zero"),
                &mut a.zero,
                units.name(),
                msg!("The survey's height that the project's zero stands at: the ground is made that much lower"),
            ),
        ] {
            // How often a main one comes says nothing where there are no others between them.
            if label == EVERY && !between {
                continue;
            }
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
    ui.label(RichText::new(t("Known heights")).strong());
    if a.known.is_empty() {
        let text = match b.found.by {
            By::Written => tf("Read from the drawing at {} contours.", &[&b.found.read.to_string()]),
            _ => t("None in the drawing. Type the lowest contour's, or click a contour and type its own.").to_string(),
        };
        ui.add(egui::Label::new(RichText::new(text).color(pal().muted)).wrap());
    }
    if a.known.is_empty() && b.found.by == By::Lowest {
        ui.horizontal(|ui| {
            let l = ui.label(t("Lowest contour at"));
            let hint = b.found.range().map(|(lo, _)| units.length(lo)).unwrap_or_default();
            ui.add_sized([90.0, 20.0], TextEdit::singleline(&mut a.lowest).hint_text(hint)).labelled_by(l.id);
            ui.label(RichText::new(units.name()).color(pal().muted));
        });
    }
    let mut gone = None;
    let last = a.known.len().saturating_sub(1);
    ScrollArea::vertical().id_salt("site-flat-known").max_height(110.0).show(ui, |ui| {
        Grid::new("site-flat-known").num_columns(4).spacing([8.0, 4.0]).show(ui, |ui| {
            for (n, k) in a.known.iter_mut().enumerate() {
                ui.label(RichText::new((n + 1).to_string()).strong());
                let l = ui.label(t("Height"));
                let field = ui.add_sized([90.0, 20.0], TextEdit::singleline(&mut k.z)).labelled_by(l.id);
                if b.typing && n == last {
                    field.request_focus();
                    b.typing = false;
                }
                if ui.small_button("×").on_hover_text(t("Delete")).clicked() {
                    gone = Some(n);
                }
                ui.end_row();
            }
        });
    });
    if let Some(n) = gone {
        a.known.remove(n);
    }
    if b.found.guessed {
        ui.add_space(4.0);
        if ui
            .button(t("Turn Upside Down"))
            .on_hover_text(t(
                "Which way is up is a guess by the contours' shape: turn it, or give the highest and the lowest contour their heights",
            ))
            .clicked()
        {
            a.flip = !a.flip;
        }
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
    if let Some((lo, hi)) = b.found.range() {
        said = tf("{}, from {} to {}", &[&said, &units.length_with_unit(lo), &units.length_with_unit(hi)]);
    }
    if set < all && set > 0 {
        said = tf("{}. The grey ones will be left out", &[&said]);
    }
    ui.label(said);
    if b.found.elevated {
        let text = t("These lines have heights of their own in the drawing: Create from Import makes ground of them as they are.");
        ui.add(egui::Label::new(RichText::new(text).color(pal().muted)).wrap());
    }
    if let Some(by) = b.found.shift {
        let text = tf("Move Every Height by {}", &[&units.length_with_unit(by)]);
        if ui.button(text).on_hover_text(t("So the main contours stand at whole multiples of their interval")).clicked() {
            let moved = |z: &mut String| {
                if let Some(old) = units.parse(z.trim()) {
                    *z = units.length(old + by);
                }
            };
            b.asked.known.iter_mut().for_each(|k| moved(&mut k.z));
            moved(&mut b.asked.lowest);
        }
    }
    ScrollArea::vertical().id_salt("site-flat-issues").max_height(64.0).auto_shrink([false, true]).show(ui, |ui| {
        for (_, message) in b.found.issues.iter().take(100) {
            ui.label(RichText::new(message).color(pal().error));
        }
    });
}
