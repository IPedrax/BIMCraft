//! A truss family in the Family Editor: its webs drawn as lines between the chords of a sample truss, whose size is the family's
//! own Span, Peak, Height and Panel. What a drawn line means as a web is the core's (`family/truss/sketch.rs`): here is the sample
//! under the lines, the Web tool, a web's Properties, and the lines held to the chords once a drag or a tool lets them go.

use super::select_box::{How, Picked};
use super::*;
use crate::icons::Icon;
use bimcraft_core::family::truss::sketch::{self, REPEATS, Sample};
use bimcraft_core::geom::P2;
use egui::{Color32, Painter, Pos2};

/// How near one of the chord's halves, thirds and quarters, or another web's end, a web's end is held to it, pixels.
const REACH: f64 = 8.0;

/// What the lines drawn once are called, beside [`REPEATS`].
const ONCE: &str = msg!("Webs");

/// What In Every Panel does.
const EVERY_PANEL: &str = msg!("On: laid in each panel of the truss, however many it has. Off: drawn once, where it is.");

impl FamilyEditor {
    /// Whether it is a truss family's.
    pub(crate) fn is_truss(&self) -> bool {
        self.category == Category::Truss
    }

    /// Whether the family is flat, drawn in its plan alone and never placed: a profile or a truss family.
    pub(crate) fn is_flat(&self) -> bool {
        matches!(self.category, Category::Profile | Category::Truss)
    }

    /// Whether symbol `i` is a truss family's web.
    pub(crate) fn is_web(&self, i: usize) -> bool {
        self.is_truss() && self.symbols.get(i).is_some_and(|y| y.part == Part::Line)
    }

    /// Its lines held to the chords, where one was drawn, moved or typed since; not while one is being dragged. `scale`: the
    /// plan's pixels to a millimetre.
    pub(super) fn settle_webs(&mut self, scale: f64) {
        if !self.is_truss() || self.views.moving.is_some() || self.views.symbol_drag.is_some() || self.group_edit.is_some() {
            return;
        }
        let Ok(symbols) = self.symbols.iter().map(SymbolText::symbol).collect::<Result<Vec<_>, _>>() else { return };
        let Some(settled) = sketch::settle(&symbols, &self.values(), REACH / scale.max(1e-6)) else { return };
        // A line of several stretches is a web for each: what is selected after it moves along.
        let picked: Vec<_> = self
            .selection
            .items()
            .iter()
            .filter_map(|p| if let Picked::Symbol(i) = p { Some(self.symbols.get(*i)?.ident.1) } else { None })
            .collect();
        self.symbols = settled
            .iter()
            .map(|y| {
                let mut y = SymbolText::of(y);
                if y.ident.1.is_nil() {
                    y.ident.1 = bimcraft_core::ids::Guid::new();
                }
                y
            })
            .collect();
        if !picked.is_empty() && symbols.len() != settled.len() {
            let at: Vec<_> = (0..self.symbols.len()).filter(|i| picked.contains(&self.symbols[*i].ident.1)).map(Picked::Symbol).collect();
            self.selection.apply(&at, How::Replace);
        }
    }

    /// Web `i` with its points as numbers, for a drag to move.
    pub(super) fn loosen_web(&mut self, i: usize) {
        if !self.is_web(i) {
            return;
        }
        if let Some(y) = self.symbols[i].symbol().ok().and_then(|y| sketch::loosened(&y, &self.values())) {
            self.symbols[i] = SymbolText::of(&y);
        }
    }

    /// The sample truss under the webs: its chords; where a repeated web is drawn, that panel; and the panels it is repeated in, pale.
    pub(super) fn paint_sample(&self, painter: &Painter, screen: impl Fn(P2) -> Pos2) {
        if !self.is_truss() {
            return;
        }
        let values = self.values();
        let Some(s) = Sample::of(&values) else { return };
        let pal = crate::style::canvas_pal();
        let webs = self.stored().map(|f| f.webs_for(&values, true).0).unwrap_or_default();
        let repeating = !webs.is_empty()
            || self.views.lines.repeats && self.drawing_lines()
            || self.selected_symbol().and_then(|i| self.symbols.get(i)).is_some_and(|y| y.subcategory == REPEATS);
        if repeating && s.peak + 1.0 >= s.panel {
            let (a, b) = (s.peak - s.panel, s.peak);
            let ring = [P2(a, 0.0), P2(b, 0.0), P2(b, s.top(b)), P2(a, s.top(a))].map(&screen);
            let shade = if crate::style::dark() { 0.18 } else { 0.10 };
            painter.add(egui::Shape::convex_polygon(ring.to_vec(), pal.accent.gamma_multiply(shade), Stroke::NONE));
        }
        // Theirs to see, not to edit: thin, dashed and grey, where a web that can be edited is in the drawing's ink.
        for [a, b] in s.repeats(&webs) {
            painter.extend(egui::Shape::dashed_line(&[screen(a), screen(b)], Stroke::new(1.0, pal.muted), 6.0, 4.0));
        }
        let chord: Color32 = pal.muted;
        for c in s.outline() {
            painter.add(egui::Shape::line(c.into_iter().map(&screen).collect(), Stroke::new(3.0, chord)));
        }
    }

    /// The sample truss with its webs, from its side, as large as `rect` holds it: Family Types' picture of the type picked.
    pub(super) fn picture(&self, painter: &Painter, rect: Rect) {
        let values = self.values();
        let Some(s) = Sample::of(&values) else { return };
        let room = rect.shrink(16.0);
        let k = (f64::from(room.width()) / s.span).min(f64::from(room.height()) / s.height);
        let from = P2(s.span / 2.0, s.height / 2.0);
        let screen = |p: P2| rect.center() + egui::vec2(((p.0 - from.0) * k) as f32, ((from.1 - p.1) * k) as f32);
        let pal = crate::style::pal();
        if let Ok(f) = self.stored() {
            let (once, repeated) = (f.webs_for(&values, false).0, f.webs_for(&values, true).0);
            let line =
                |from: f64, w: &bimcraft_core::family::truss::Drawn| [P2(from + w.bottom, 0.0), P2(from + w.top, s.top(from + w.top))];
            let drawn = once.iter().map(|w| line(0.0, w)).chain(repeated.iter().map(|w| line(s.peak - s.panel, w)));
            for [a, b] in drawn.chain(s.repeats(&repeated)) {
                painter.line_segment([screen(a), screen(b)], Stroke::new(1.0, pal.text));
            }
        }
        for c in s.outline() {
            painter.add(egui::Shape::line(c.into_iter().map(&screen).collect(), Stroke::new(2.0, pal.muted)));
        }
    }

    /// Webs `on` drawn in every panel, or once.
    pub(super) fn repeat_webs(&mut self, on: &[usize], repeats: bool) {
        for &i in on {
            if self.is_web(i) {
                self.symbols[i].subcategory = if repeats { REPEATS.into() } else { String::new() };
            }
        }
    }

    /// The webs selected.
    pub(super) fn picked_webs(&self) -> Vec<usize> {
        self.selection
            .items()
            .iter()
            .filter_map(|p| if let Picked::Symbol(i) = p { Some(*i) } else { None })
            .filter(|i| self.is_web(*i))
            .collect()
    }

    /// Web `i`'s rows in Properties: where its two ends are along the truss, and whether every panel has it.
    pub(super) fn web_properties(&mut self, ui: &mut Ui, i: usize) {
        let Some(y) = self.symbols.get(i).and_then(|y| y.symbol().ok()) else { return };
        let Some(mut w) = sketch::web(&y) else { return };
        let mut changed = false;
        document::group(ui, msg!("Along the Chords"), |ui| {
            let tip = if w.repeat {
                msg!("How far along its chord this end is, from the panel's lower end: a number in mm, or a formula, such as Panel / 2")
            } else {
                msg!("How far along its chord this end is, from the truss's start: a number in mm, or a formula, such as Peak / 2")
            };
            for (label, end) in [(msg!("Foot"), &mut w.bottom), (msg!("Head"), &mut w.top)] {
                let l = ui.label(t(label));
                let id = UiId::unique(("fe-web-end", y.guid, label));
                let mut text = ui.data(|d| d.get_temp::<String>(id)).unwrap_or_else(|| expr_text(end));
                let r = ui.add(TextEdit::singleline(&mut text).id(id).desired_width(f32::INFINITY)).labelled_by(l.id);
                // What its box cuts short says itself whole when pointed at.
                let font = egui::TextStyle::Body.resolve(ui.style());
                let wide = ui.painter().layout_no_wrap(text.clone(), font, Color32::PLACEHOLDER).size().x;
                let short = wide > r.rect.width() - 2.0 * ui.spacing().button_padding.x;
                let r = r.on_hover_text(if short { format!("{text}\n{}", t(tip)) } else { t(tip).to_string() });
                if r.has_focus() {
                    ui.data_mut(|d| d.insert_temp(id, text));
                } else {
                    if r.lost_focus() && text.trim() != expr_text(end) && !text.trim().is_empty() {
                        *end = text_expr(&text);
                        changed = true;
                    }
                    ui.data_mut(|d| d.remove::<String>(id));
                }
                ui.end_row();
            }
        });
        document::group(ui, msg!("Identity Data"), |ui| {
            let l = ui.label(t("In Every Panel"));
            let mut on = w.repeat;
            let r = ui.checkbox(&mut on, "").labelled_by(l.id);
            let r = r.on_hover_text(t(EVERY_PANEL));
            r.widget_info(|| WidgetInfo::selected(Role::CheckBox, true, on, t("In Every Panel")));
            if r.changed() {
                self.repeat_webs(&[i], on);
            }
            ui.end_row();
        });
        if changed {
            let was = std::mem::replace(&mut self.symbols[i], SymbolText::of(&sketch::drawn(y, &w)));
            // A formula that can't be read, or that runs off the truss, is said and not kept.
            if let Err(e) = self.stored().and_then(|f| {
                let values = self.values();
                match [false, true].into_iter().find_map(|r| f.webs_for(&values, r).1.into_iter().next()) {
                    Some(e) => Err(e),
                    None => Ok(()),
                }
            }) {
                self.symbols[i] = was;
                self.views.status = Some(e);
            }
        }
    }
}

/// The sample truss's chords, their middles and the peak's foot among their ends, for the plan's points to snap to; none for a
/// family that isn't a truss's.
pub(super) fn sample_segments(f: &Family, values: &BTreeMap<String, bimcraft_core::family::Val>) -> Vec<(P2, P2)> {
    if !f.is_truss() {
        return Vec::new();
    }
    let Some(s) = Sample::of(values) else { return Vec::new() };
    let [bottom, top] = s.outline();
    let mut bottom = vec![bottom[0], P2(s.peak, 0.0), bottom[1]];
    bottom.dedup_by(|a, b| a.dist(*b) < 1.0);
    let mut out = Vec::new();
    for w in [&bottom, &top].iter().flat_map(|c| c.windows(2)) {
        let middle = w[0] + (w[1] - w[0]) * 0.5;
        out.extend([(w[0], middle), (middle, w[1])]);
    }
    out
}

/// Which kind of web `y` is: drawn once, or in every panel.
pub(super) fn kind(y: &SymbolText) -> &'static str {
    if y.subcategory == REPEATS { REPEATS } else { ONCE }
}

/// The Create tab's Webs panel: Web, which draws lines from chord to chord, and which kind they are.
pub(super) fn webs_panel(ui: &mut Ui, ed: &mut FamilyEditor) {
    crate::ribbon::panel(ui, ONCE, |ui| {
        let tip =
            msg!("Web: draw a line from chord to chord of the sample truss; its ends go to the chords and keep their share of the truss");
        if crate::big_button(ui, Icon::Line, msg!("Web"), ed.drawing_lines(), tip).clicked() {
            ed.start_line_tool();
        }
        crate::stacked(ui, |ui| in_every_panel(ui, Some(ed.views.lines.repeats), &mut |on| ed.views.lines.repeats = on));
    });
}

/// Modify | Webs: the webs selected drawn once or in every panel.
pub(super) fn webs_kind_panel(ui: &mut Ui, ed: &mut FamilyEditor) {
    let webs = ed.picked_webs();
    // While one is drawn, the panel of the Web tool is there, under the same name.
    if webs.is_empty() || ed.drawing_lines() {
        return;
    }
    let all = |on: bool| webs.iter().all(|i| (ed.symbols[*i].subcategory == REPEATS) == on);
    let kind = if all(true) { Some(true) } else { all(false).then_some(false) };
    let mut to = None;
    crate::ribbon::kept(ui, ONCE, |ui| {
        crate::ribbon::full_height(ui);
        crate::stacked(ui, |ui| in_every_panel(ui, kind, &mut |on| to = Some(on)));
    });
    if let Some(on) = to {
        ed.repeat_webs(&webs, on);
    }
}

/// In Every Panel, ticked or not; `now` none where webs of both kinds are selected, which a click makes all repeat.
fn in_every_panel(ui: &mut Ui, now: Option<bool>, to: &mut dyn FnMut(bool)) {
    let mut on = now.unwrap_or(false);
    let r = ui.add(egui::Checkbox::new(&mut on, t("In Every Panel")).indeterminate(now.is_none()));
    if r.on_hover_text(t(EVERY_PANEL)).changed() {
        to(on);
    }
}

/// What the status bar says in a truss family's plan while nothing is drawn.
pub(super) fn prompt() -> &'static str {
    msg!("Web draws a web from chord to chord. Click a web to select it, and drag an end along its chord to move it.")
}
