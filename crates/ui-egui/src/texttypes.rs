//! Manage > Annotation Settings > Text Types: the project's text types in one dialog, with their font, size, weight,
//! underline, width factor, colour and border edited in a draft (OK and Apply as one `text_type` command), a sample preview,
//! and New, Duplicate, Rename and Delete through commands. A built-in standard's types are read-only until
//! `Duplicate Standard…` makes the project's own copy of the standard.

use std::collections::BTreeSet;
use std::sync::Arc;

use bimcraft_core::model::{MAX_TEXT, Model};
use bimcraft_core::render::NoteFrame;
use bimcraft_core::text::{self, TextType};
use bimcraft_i18n::msg;
use egui::text::{CCursor, CCursorRange};
use egui::{
    Align, Button, Color32, Context, Frame, Id as UiId, Key, Layout, RichText, Role, ScrollArea, Sense, Shape, Stroke, TextEdit, Ui,
    WidgetInfo, pos2, vec2,
};
use serde_json::{Value, json};

use crate::popup::Modal;
use crate::style::{ERROR_HEIGHT, boxed_text, pal};
use crate::typeprops;
use crate::{BimApp, lang::t, lang::tf};

/// The sample every type is previewed with: Latin and Cyrillic in both cases, digits and units.
const SAMPLE: &str = "Aa Bb 2.5 mm — Living\nКухня 48.0 m²";
/// The built-in types pinned to the top of the list in this order; the rest follow by name.
const PINNED: [&str; 3] = ["2.5mm", "3.5mm", "5mm"];
/// The dialog's fixed width, within the least window (`window::MIN_SIZE` is 900 wide).
const WIDTH: f32 = 760.0;
/// The list column's width; the fields and sample take the rest.
const LIST_WIDTH: f32 = 340.0;
/// The height of the list's scrolling body.
const LIST_HEIGHT: f32 = 300.0;

/// The name being typed for a new, duplicated or renamed type.
#[derive(Clone, Debug, Default, PartialEq)]
enum NamingText {
    #[default]
    None,
    New(String),
    Duplicate(String),
    Rename(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum NameKind {
    New,
    Duplicate,
    Rename,
}

/// The Text Types dialog: the selected type's name, its committed state (`base`) and edited draft (`draft`), the font
/// search, the name being typed and what stopped the last action.
pub(crate) struct TextTypesDialog {
    selected: Option<String>,
    draft: TextType,
    base: TextType,
    find: String,
    naming: NamingText,
    focus_naming: bool,
    error: Option<String>,
}

impl TextTypesDialog {
    /// Open on the project's text types, choosing `focus` when the project has it, else the first in the list.
    pub(crate) fn new(m: &Model, focus: Option<&str>) -> TextTypesDialog {
        let names = sorted_names(m);
        let selected = focus.filter(|name| m.text_types.contains_key(*name)).map(str::to_string).or_else(|| names.first().cloned());
        let t = selected.as_ref().and_then(|name| m.text_types.get(name)).cloned().unwrap_or_default();
        TextTypesDialog {
            selected,
            draft: t.clone(),
            base: t,
            find: String::new(),
            naming: NamingText::None,
            focus_naming: false,
            error: None,
        }
    }

    #[cfg(test)]
    pub(crate) fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    #[cfg(test)]
    pub(crate) fn selected(&self) -> Option<&str> {
        self.selected.as_deref()
    }

    /// Select `name` (none to clear) and load its committed type as the draft.
    fn load(&mut self, m: &Model, name: Option<String>) {
        self.selected = name.filter(|n| m.text_types.contains_key(n));
        let t = self.selected.as_ref().and_then(|n| m.text_types.get(n)).cloned().unwrap_or_default();
        self.base = t.clone();
        self.draft = t;
        self.find.clear();
        self.naming = NamingText::None;
        self.focus_naming = false;
        self.error = None;
    }

    /// The `text_type` command for the draft, under `name`.
    fn params(&self, name: &str) -> Value {
        crate::textformat::type_params(name, None, &self.draft)
    }
}

fn sorted_names(m: &Model) -> Vec<String> {
    let mut names: Vec<String> = m.text_types.keys().cloned().collect();
    names.sort_by(|a, b| {
        let rank = |name: &str| PINNED.iter().position(|p| *p == name).unwrap_or(PINNED.len());
        rank(a).cmp(&rank(b)).then_with(|| crate::lang::sort_key(a).cmp(&crate::lang::sort_key(b))).then_with(|| a.cmp(b))
    });
    names
}

/// A short name for a fixed-width cell: long names are cut at `max` characters and keep their full text as a tooltip.
fn short(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    let cut: String = text.chars().take(max.saturating_sub(1)).collect();
    format!("{cut}…")
}

/// A free name based on `base`: `base 2`, `base 3`… the first not taken, within `MAX_TEXT`.
fn fresh_name(m: &Model, base: &str) -> String {
    let base = base.trim();
    let stem: String = base.chars().take(MAX_TEXT.saturating_sub(4)).collect();
    let stem = if stem.is_empty() { "New Text Type".to_string() } else { stem };
    for i in 2.. {
        let name = format!("{stem} {i}");
        if !m.text_types.contains_key(&name) {
            return name;
        }
    }
    stem
}

/// The name New… opens with: the selected type's copy or `New Text Type`.
fn new_name(m: &Model, selected: Option<&str>) -> String {
    match selected.filter(|name| !name.trim().is_empty()) {
        Some(name) => fresh_name(m, name),
        None if !m.text_types.contains_key("New Text Type") => "New Text Type".to_string(),
        None => fresh_name(m, "New Text Type"),
    }
}

/// A name typed for a new, copied or renamed type: not empty, at most `MAX_TEXT` characters on one line, and not another
/// type's name (a rename onto its own name is allowed and does nothing).
fn validate_name(m: &Model, raw: &str, renaming_from: Option<&str>) -> Result<String, String> {
    let name = raw.trim();
    if name.is_empty() {
        return Err(t("A text type needs a name").to_string());
    }
    if name.chars().count() > MAX_TEXT {
        return Err(tf("A text type's name is at most {} characters", &[&MAX_TEXT.to_string()]));
    }
    if name.chars().any(char::is_control) {
        return Err(t("A text type's name is on one line, with no control characters").to_string());
    }
    if renaming_from != Some(name) && m.text_types.contains_key(name) {
        return Err(tf("There is a text type `{}` already", &[name]));
    }
    Ok(name.to_string())
}

/// Draw the sample text in `t`: its font, size, bold/italic/underline, width factor, colour and border (`border_pen`,
/// `border_offset`), laid out by the core on a paper surface.
fn paint_sample(ui: &Ui, rect: egui::Rect, t: &TextType) {
    let painter = ui.painter().with_clip_rect(rect);
    let layout = text::layout(t, SAMPLE, &text::styles(t, SAMPLE, false, &[]));
    let [l, top, r, b] = layout.frame(if t.border { t.border_offset } else { 0.0 });
    let w = (r - l).max(1.0);
    let h = (b - top).max(1.0);
    let pad = 6.0;
    let k = ((f64::from(rect.width()) - 2.0 * pad) / w).min((f64::from(rect.height()) - 2.0 * pad) / h).max(0.1) as f32;
    let cx = ((l + r) * 0.5) as f32;
    let cy = ((top + b) * 0.5) as f32;
    let frame = NoteFrame { at: (rect.center().x - cx * k, rect.center().y - cy * k), k, angle: 0.0 };
    let color = Color32::from_rgb(t.color[0], t.color[1], t.color[2]);
    let drawn = layout.drawn();
    let mut mesh = egui::Mesh::default();
    for rings in &drawn.fill {
        for triangle in text::triangles(rings) {
            let start = mesh.vertices.len() as u32;
            for p in triangle {
                let (x, y) = frame.px((f64::from(p.0), f64::from(p.1)));
                mesh.colored_vertex(pos2(x, y), color);
            }
            mesh.add_triangle(start, start + 1, start + 2);
        }
    }
    if !mesh.is_empty() {
        painter.add(Shape::mesh(mesh));
    }
    for (pts, width) in &drawn.strokes {
        if pts.len() < 2 {
            continue;
        }
        let line: Vec<egui::Pos2> = pts
            .iter()
            .map(|p| {
                let (x, y) = frame.px((f64::from(p.0), f64::from(p.1)));
                pos2(x, y)
            })
            .collect();
        painter.add(Shape::line(line, Stroke::new((width * k).max(1.0), color)));
    }
    for (a, b) in &drawn.underlines {
        let (ax, ay) = frame.px(*a);
        let (bx, by) = frame.px(*b);
        painter.line_segment([pos2(ax, ay), pos2(bx, by)], Stroke::new((drawn.underline_width * k).max(1.0), color));
    }
    if t.border {
        let [l, top, r, b] = layout.frame(t.border_offset);
        let corners: Vec<egui::Pos2> = [(l, top), (r, top), (r, b), (l, b), (l, top)]
            .iter()
            .map(|&(x, y)| {
                let (px, py) = frame.px((x, y));
                pos2(px, py)
            })
            .collect();
        painter.add(Shape::line(corners, Stroke::new((t.border_pen.mm() as f32 * k).max(1.0), color)));
    }
}

/// The Sample block: its label and a paper-coloured box with the type drawn in it.
fn sample_preview(ui: &mut Ui, tt: &TextType) {
    ui.add_space(6.0);
    ui.label(RichText::new(t("Sample")).strong());
    Frame::new()
        .fill(Color32::from_rgb(250, 250, 248))
        .stroke(Stroke::new(1.0, pal().border))
        .corner_radius(2.0)
        .inner_margin(egui::Margin::same(4))
        .show(ui, |ui| {
            let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width().max(120.0), 88.0), Sense::hover());
            paint_sample(ui, rect, tt);
        });
}

impl BimApp {
    /// Manage > Annotation Settings > Text Types, while it's open.
    pub(crate) fn text_types_window(&mut self, ctx: &Context) {
        let Some(mut d) = self.text_types_dialog.take() else { return };
        let model = Arc::clone(&self.session.model);
        let names = sorted_names(&model);
        // Keep the selection on a type the model still has; with none chosen, choose the first.
        if d.selected.as_ref().is_some_and(|name| !model.text_types.contains_key(name)) {
            d.selected = None;
            d.naming = NamingText::None;
            d.focus_naming = false;
        }
        if d.selected.is_none() {
            if let Some(first) = names.first() {
                d.selected = Some(first.clone());
                if let Some(t) = model.text_types.get(first) {
                    d.base = t.clone();
                    d.draft = t.clone();
                }
            }
        } else if let Some(name) = d.selected.as_deref()
            && let Some(t) = model.text_types.get(name)
            && d.draft == d.base
            && d.base != *t
        {
            // Undo, Redo or another command changed the committed type while the draft had no unapplied edits.
            d.base = t.clone();
            d.draft = t.clone();
        }
        let locked = model.standard_locked();
        let owned: BTreeSet<String> = model.standard_definition().text_types.keys().cloned().collect();
        let usage = text::text_type_usage(&model);
        let dirty = d.selected.as_ref().and_then(|name| model.text_types.get(name)).is_some_and(|t| *t != d.draft);
        let selected = d.selected.clone();
        let can_change = !locked && !dirty;

        let (mut ok, mut apply, mut cancel, mut duplicate_standard) = (false, false, false, false);
        let mut delete_requested = false;
        let mut select_name: Option<String> = None;
        let mut switch_naming: Option<NamingText> = None;
        let mut confirmed: Option<(NameKind, String)> = None;

        let r = Modal::new(UiId::unique("text-types"), t("Text Types")).icon(crate::icons::Icon::Text).width(WIDTH).show(ctx, |ui| {
            crate::popup::body(ui, |ui| {
                ui.add_space(6.0);
                if locked {
                    ui.label(RichText::new(t("Built-in — read-only")).strong());
                    ui.label(t("The project follows a built-in standard: make your own copy to change its text types."));
                    ui.add_space(4.0);
                }
                ui.horizontal(|ui| {
                    if ui.add_enabled(can_change, Button::new(t("New…"))).clicked() {
                        switch_naming = Some(NamingText::New(new_name(&model, selected.as_deref())));
                    }
                    if ui.add_enabled(can_change && selected.is_some(), Button::new(t("Duplicate…"))).clicked()
                        && let Some(name) = selected.as_deref()
                    {
                        switch_naming = Some(NamingText::Duplicate(fresh_name(&model, name)));
                    }
                    if ui.add_enabled(can_change && selected.is_some(), Button::new(t("Rename…"))).clicked()
                        && let Some(name) = selected.as_deref()
                    {
                        switch_naming = Some(NamingText::Rename(name.to_string()));
                    }
                    if ui.add_enabled(can_change && selected.is_some(), Button::new(t("Delete"))).clicked() {
                        delete_requested = true;
                    }
                    if dirty {
                        ui.label(RichText::new(t("Apply or Cancel your changes first.")).color(pal().muted).small());
                    }
                });
                if let Some(naming) = switch_naming.take() {
                    d.naming = naming;
                    d.focus_naming = true;
                    d.error = None;
                }
                if !matches!(d.naming, NamingText::None) {
                    ui.add_space(4.0);
                    let (verb, accessible, kind) = match d.naming {
                        NamingText::New(_) => (t("Create"), msg!("New type"), NameKind::New),
                        NamingText::Duplicate(_) => (t("Create"), msg!("New type"), NameKind::Duplicate),
                        NamingText::Rename(_) => (t("Rename"), msg!("New name"), NameKind::Rename),
                        NamingText::None => (t("Create"), msg!("New type"), NameKind::New),
                    };
                    ui.horizontal(|ui| {
                        ui.label(t("Name:"));
                        if let NamingText::New(typed) | NamingText::Duplicate(typed) | NamingText::Rename(typed) = &mut d.naming {
                            let id = UiId::unique("text-types-naming");
                            let label = t(accessible).to_string();
                            let r = ui.add(TextEdit::singleline(typed).id(id).desired_width(240.0));
                            r.widget_info(|| WidgetInfo::labeled(Role::TextInput, true, label.clone()));
                            if d.focus_naming {
                                d.focus_naming = false;
                                r.request_focus();
                                if let Some(mut state) = TextEdit::load_state(ui.ctx(), id) {
                                    let all = CCursorRange::two(CCursor::new(0), CCursor::new(typed.chars().count()));
                                    state.cursor.set_char_range(Some(all));
                                    state.store(ui.ctx(), id);
                                }
                            }
                            let entered = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                            let clicked = ui.add(Button::new(verb)).clicked();
                            if entered || clicked {
                                confirmed = Some((kind, typed.clone()));
                            }
                        }
                    });
                }
                ui.separator();
                let below = 110.0;
                ui.horizontal_top(|ui| {
                    ui.vertical(|ui| {
                        ui.set_width(LIST_WIDTH);
                        Frame::new().fill(pal().surface).stroke(Stroke::new(1.0, pal().border)).show(ui, |ui| {
                            ui.set_width(LIST_WIDTH - 12.0);
                            ui.horizontal(|ui| {
                                ui.add_sized([130.0, 18.0], egui::Label::new(RichText::new(t("Name")).strong()).truncate());
                                ui.add_sized([90.0, 18.0], egui::Label::new(RichText::new(t("Font")).strong()).truncate());
                                ui.add_sized([46.0, 18.0], egui::Label::new(RichText::new(t("Size (mm)")).strong()).truncate());
                                ui.add_sized([38.0, 18.0], egui::Label::new(RichText::new(t("Used by")).strong()).truncate());
                            });
                            ui.separator();
                            ScrollArea::vertical()
                                .id_salt("text-types-list")
                                .max_height(LIST_HEIGHT)
                                .min_scrolled_height(LIST_HEIGHT)
                                .auto_shrink([false, false])
                                .show(ui, |ui| {
                                    for name in &names {
                                        let Some(ty) = model.text_types.get(name) else { continue };
                                        let is_selected = selected.as_deref() == Some(name.as_str());
                                        let drawn = text::resolve(&ty.font, false, false);
                                        let family = drawn.family().to_string();
                                        let font_text = if family.eq_ignore_ascii_case(ty.font.trim()) {
                                            short(&family, 13)
                                        } else {
                                            short(&tf("Drawn with: {}", &[&family]), 13)
                                        };
                                        let count = usage.get(name).map_or(0, |u| u.notes.len() + u.families.len());
                                        let shown_name =
                                            if owned.contains(name) { format!("{name} {}", t("(standard)")) } else { name.clone() };
                                        ui.horizontal(|ui| {
                                            let resp = ui
                                                .add_sized(
                                                    [130.0, 20.0],
                                                    Button::selectable(is_selected, short(&shown_name, 22)).truncate(),
                                                )
                                                .on_hover_text(&shown_name);
                                            if (resp.clicked() || resp.double_clicked()) && !dirty && !is_selected {
                                                select_name = Some(name.clone());
                                            }
                                            ui.add_sized([90.0, 20.0], egui::Label::new(font_text).truncate())
                                                .on_hover_text(drawn.family());
                                            ui.add_sized([46.0, 20.0], egui::Label::new(model.units.paper(ty.size)).truncate());
                                            ui.add_sized([38.0, 20.0], egui::Label::new(count.to_string()).truncate());
                                        });
                                    }
                                });
                        });
                    });
                    ui.add_space(8.0);
                    ui.vertical(|ui| {
                        ui.set_width((ui.available_width() - 4.0).max(160.0));
                        if let Some(name) = &selected {
                            ui.add(egui::Label::new(RichText::new(tf("Type: {}", &[name])).strong()).truncate()).on_hover_text(name);
                            ui.add_enabled_ui(!locked, |ui| {
                                let fonts = text::families();
                                typeprops::table(ui, "text-types", below, |tb| {
                                    crate::textformat::text_format_controls(tb, &mut d.draft, &fonts, &mut d.find, model.units);
                                });
                            });
                            if owned.contains(name) && !locked {
                                ui.label(RichText::new(t("(standard)")).color(pal().muted).small());
                            }
                            sample_preview(ui, &d.draft);
                        } else {
                            ui.label(t("Select a text type, or make one with New…."));
                        }
                    });
                });
                if let Some(error) = &d.error {
                    ui.add_space(6.0);
                    boxed_text(ui, "text-types-error", pal().error, error, ERROR_HEIGHT);
                }
            });
            crate::popup::footer(ui, |ui| {
                ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                    if locked {
                        cancel = ui.button(t("Cancel")).clicked();
                        ok = ui.button(t("OK")).clicked();
                        duplicate_standard = ui.button(t("Duplicate Standard…")).clicked();
                    } else {
                        apply = ui.button(t("Apply")).clicked();
                        cancel = ui.button(t("Cancel")).clicked();
                        ok = ui.button(t("OK")).clicked();
                    }
                });
            });
        });
        if cancel || r.should_close() {
            return;
        }
        if let Some(name) = select_name {
            d.load(&model, Some(name));
        }
        if delete_requested && can_change {
            if let Some(name) = selected.clone() {
                let old_names = names.clone();
                let idx = old_names.iter().position(|n| *n == name).unwrap_or(0);
                match self.exec("text_type", &json!({"name": name, "delete": true})) {
                    Ok(_) => {
                        let remaining = sorted_names(&self.session.model);
                        let next = if remaining.is_empty() {
                            None
                        } else if idx < remaining.len() {
                            remaining.get(idx).cloned()
                        } else {
                            remaining.last().cloned()
                        };
                        d.load(&self.session.model, next);
                        ctx.request_repaint();
                    }
                    Err(e) => d.error = Some(e),
                }
            }
        } else if duplicate_standard {
            let p = crate::standards::duplicate_params(&self.session.model);
            match self.exec("custom_standard", &p) {
                Ok(_) => {
                    let keep = d.selected.clone();
                    d = TextTypesDialog::new(&self.session.model, keep.as_deref());
                    ctx.request_repaint();
                }
                Err(e) => d.error = Some(e),
            }
        } else if let Some((kind, typed)) = confirmed {
            match kind {
                NameKind::Rename => {
                    if let Some(old) = selected.clone() {
                        match validate_name(&model, &typed, Some(&old)) {
                            Ok(new) if new == old => {
                                d.naming = NamingText::None;
                                d.error = None;
                            }
                            Ok(new) => match self.exec("text_type", &json!({"name": old.clone(), "rename": new.clone()})) {
                                Ok(_) => {
                                    if self.types.get("text") == Some(&old) {
                                        self.types.insert("text", new.clone());
                                    }
                                    d.load(&self.session.model, Some(new));
                                    ctx.request_repaint();
                                }
                                Err(e) => d.error = Some(e),
                            },
                            Err(e) => d.error = Some(e),
                        }
                    }
                }
                NameKind::New | NameKind::Duplicate => match validate_name(&model, &typed, None) {
                    Ok(new) => {
                        let mut p = json!({"name": new.clone()});
                        if let Some(base) = selected.as_deref().filter(|name| model.text_types.contains_key(*name)) {
                            p["like"] = json!(base);
                        }
                        match self.exec("text_type", &p) {
                            Ok(_) => {
                                d.load(&self.session.model, Some(new));
                                ctx.request_repaint();
                            }
                            Err(e) => d.error = Some(e),
                        }
                    }
                    Err(e) => d.error = Some(e),
                },
            }
        } else if (ok || apply) && !locked {
            let mut failed = false;
            if let Some(name) = selected.clone() {
                let changed = model.text_types.get(&name) != Some(&d.draft);
                if changed {
                    match self.exec("text_type", &d.params(&name)) {
                        Ok(_) => {
                            let t = self.session.model.text_types.get(&name).cloned().unwrap_or_default();
                            d.base = t.clone();
                            d.draft = t;
                            d.error = None;
                            ctx.request_repaint();
                        }
                        Err(e) => {
                            d.error = Some(e);
                            failed = true;
                        }
                    }
                } else {
                    d.error = None;
                }
            }
            if ok && !failed {
                return;
            }
        } else if ok && locked {
            return;
        }
        self.text_types_dialog = Some(d);
    }
}
