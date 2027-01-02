//! Revit's Family Types dialog: the family's types in a drop-down with New Type, Rename Type and Delete Type beside it, a
//! search box, and one table of every parameter (Parameter, Value, Formula, Lock) under its group's heading, in the order the
//! Properties palette lists groups, each heading folding its rows. A type parameter's value is the type's, an instance
//! parameter's (marked "(default)") the value a new instance starts with; a value a formula works out is greyed, showing what
//! it comes to. Under the table New, Edit and Delete Parameter, Move Up and Move Down within a group, and sorting every group.
//! Everything goes to the draft, so the dialog's Apply, OK and Cancel (and the document's history) take it as one.
//! Lock (T21) locks every dimension a parameter labels, so dragging in a view can't change its value; it is greyed for a
//! parameter that labels none or that a formula works out. Lookup tables and type catalogs are not here.
use super::formula_cell::formula_cell;
use super::*;
use crate::icons::Icon;
use bimcraft_core::family::suggest::Known;
use bimcraft_core::family::{Group, Under, Val, WALL};
use bimcraft_core::ids::Guid;
use bimcraft_core::model::Scope;
use bimcraft_core::parameters::{family_kind, table};
use bimcraft_core::shared_parameters::SharedFile;
use std::collections::BTreeSet;

/// The widths of the table's columns: a parameter's name, its value, its formula and its lock.
const NAME_W: f32 = 170.0;
/// The table's cells keep this far from its edges.
const CELL_PAD: f32 = 12.0;
/// How far a parameter's name stands in from its cell's left edge.
const NAME_INDENT: f32 = 18.0;
/// Room for a picture's thumbnail beside its name.
const VALUE_W: f32 = 164.0;
const FORMULA_W: f32 = 227.0;
/// The gap between the table's columns: 11 of padding at each side of a cell, with the divider in the middle.
const COLUMN_GAP: f32 = 22.0;
const LOCK_W: f32 = 40.0;

/// Lock's tooltips: what it does, and why it is greyed.
const LOCK_TIP: &str = msg!("Lock: the dimensions this parameter labels keep its value when planes are dragged");
const LOCK_NONE: &str = msg!("Only a parameter that labels a dimension, and that no formula works out, can be locked.");

/// What Family Types keeps while it is open, none of it the draft's: the search, the groups folded, the row selected, and the
/// Name and Parameter Properties dialogs it opens over itself.
#[derive(Default)]
pub(crate) struct TypesDialog {
    pictures: super::parameter_image::Picker,
    search: String,
    collapsed: BTreeSet<Under>,
    /// The parameter selected, by name: what Edit, Delete, Move Up and Move Down act on.
    selected: Option<String>,
    /// The value or the formula being typed.
    typing: Option<Typing>,
    naming: Option<Naming>,
    editing: Option<Editing>,
    /// Why the last thing asked was refused (the last type deleted, a parameter in use).
    said: Option<String>,
    /// Why Apply or OK was refused (a formula that doesn't read), while the draft is as it was then.
    refused: Option<(super::document::Draft, String)>,
    /// What a formula being typed may go on with, under its cell.
    formula: super::formula_cell::List,
    /// The type's picture on the right, and the scene it was taken of.
    preview: Option<(u64, egui::TextureHandle)>,
}

/// A value or a formula being typed: its parameter's name, its field, and its text as typed. The draft takes what the text reads as at each
/// key, and the field keeps the text: written back as the project writes a length, a `3` on its way to `3 1/2"` would turn
/// into `3'-0"`.
struct Typing {
    name: String,
    id: egui::Id,
    text: String,
}

impl TypesDialog {
    /// The picture Browse… of its table asked for this frame, for the app's file dialog.
    pub(super) fn picture_browse(&mut self) -> Option<std::sync::mpsc::SyncSender<Result<bimcraft_core::texture::Picture, String>>> {
        self.pictures.take_browse()
    }
}

/// The Name dialog, for New Type (a copy of the type shown) or Rename Type.
struct Naming {
    rename: bool,
    name: String,
    error: Option<String>,
}

/// A dictionary's (or a shared parameters file's) parameter: its GUID, name, kind, for a family type its category, and
/// whether the dictionary makes it an instance's (none: it doesn't say).
pub(super) type Listed = (Guid, String, Holds, Option<Category>, Option<bool>);

/// Parameter Properties, for New Parameter (`was` none) or Edit Parameter.
struct Editing {
    was: Option<String>,
    name: String,
    kind: Holds,
    instance: bool,
    group: Under,
    /// A heading of the family's own, as typed: it is the group while it isn't blank.
    own: String,
    reporting: bool,
    of: Option<Category>,
    /// A shared parameter's GUID: one picked from a dictionary, or the one it had.
    shared: Option<Guid>,
    /// Family parameter or shared parameter.
    is_shared: bool,
    /// The dictionary's file (a `.bimparams`, or a table or shared parameters file), and what was read from it: each
    /// parameter's GUID, name and kind, or why not. A dictionary the project has loaded fills it in.
    file: String,
    /// Whether the project's loaded dictionaries have been searched for the shared parameter being edited.
    looked: bool,
    read: Option<(String, Result<Vec<Listed>, String>)>,
    error: Option<String>,
}

/// The heading a parameter as typed is listed under.
fn group_of(p: &ParamText) -> Under {
    Parameter { kind: p.kind, group: p.original.group.clone(), ..Parameter::default() }.group()
}

/// The headings the draft's parameters are listed under, as the palette lists them: Revit's groups, then the family's own.
fn headings(params: &[ParamText]) -> Vec<Under> {
    Under::listed(params.iter().map(group_of))
}

/// The heading a parameter of `kind` is listed under when it says none.
fn kind_group(kind: Holds) -> Under {
    Parameter { kind, ..Parameter::default() }.group()
}

/// Whether `name` is one the search keeps: case aside, it holds what is typed.
fn found(search: &str, name: &str) -> bool {
    let s = search.trim().to_lowercase();
    s.is_empty() || name.to_lowercase().contains(&s)
}

impl FamilyEditor {
    /// The parameter named `name`'s place.
    pub(super) fn param_at(&self, name: &str) -> Option<usize> {
        self.params.iter().position(|p| p.name.trim() == name)
    }

    /// Parameter `old` renamed `new` wherever the draft names it, as `Family::rename_parameter` walks a family: its formulas,
    /// forms, symbols, connectors and types. A draft that doesn't build yet has the parameter and its types' values renamed.
    fn rename_everywhere(&mut self, old: &str, new: &str) {
        match self.family() {
            Ok(mut f) => {
                f.rename_parameter(old, new);
                let e = FamilyEditor::of(&self.name, &f);
                (self.params, self.types, self.forms, self.symbols) = (e.params, e.types, e.forms, e.symbols);
                (self.adaptive, self.connectors, self.planes, self.lines) = (e.adaptive, e.connectors, e.planes, e.lines);
                self.options = e.options;
                self.nested_instances = e.nested_instances;
            }
            Err(_) => {
                for p in self.params.iter_mut().filter(|p| p.name.trim() == old) {
                    p.name = new.to_string();
                }
                for (_, set) in &mut self.types {
                    if let Some(v) = set.remove(old) {
                        set.insert(new.to_string(), v);
                    }
                }
            }
        }
    }

    /// Delete Parameter: the `family` command's `delete_parameter` on a private session holding the draft (as Save Family
    /// prepares one), so it is refused, with the command's reason, while a formula or a form uses it; then taken from the
    /// draft with its types' values, as the command takes it.
    fn delete_parameter(&mut self, base: &Arc<Model>, name: &str) -> Result<(), String> {
        let p = self.command(base)?;
        let mut s = Session::new();
        s.model = Arc::clone(base);
        s.execute("family", &p)?;
        s.execute("family", &json!({"name": self.name.trim(), "delete_parameter": [name]}))?;
        self.params.retain(|p| p.name.trim() != name);
        for (_, set) in &mut self.types {
            set.remove(name);
        }
        Ok(())
    }

    /// Why Apply or OK can't take the draft: what T9 says of a parameter's formula that doesn't read or names what isn't
    /// there, or a title block's paper a sheet can't take, as the `family` command would refuse it.
    pub(super) fn formula_refusal(&self) -> Option<String> {
        let f = self.family().ok()?;
        if let Err(why) = f.check_title_block() {
            return Some(why);
        }
        let named: Vec<String> =
            self.params.iter().filter(|p| !p.formula.trim().is_empty()).map(|p| format!("parameter `{}`", p.name.trim())).collect();
        let (errors, _) = f.problems(&|_| true);
        let bad: Vec<String> = errors.into_iter().filter(|e| named.iter().any(|n| e.starts_with(n.as_str()))).collect();
        (!bad.is_empty()).then(|| bad.join("\n"))
    }

    /// Parameter `name`'s formula set to `formula` in the draft, as a file from before T9 may hold one that Family Types refuses.
    #[cfg(test)]
    pub(crate) fn set_formula(&mut self, name: &str, formula: &str) {
        if let Some(i) = self.param_at(name) {
            self.params[i].formula = formula.to_string();
        }
    }

    /// The dialog refused Apply or OK for `why`: said in it until the draft changes.
    pub(super) fn refuse_types(&mut self, why: String) {
        self.types_dialog.refused = Some((self.draft(), why));
    }

    /// Family Types closed: what it opened over itself goes with it.
    pub(super) fn types_closed(&mut self) {
        let d = &mut self.types_dialog;
        d.pictures = Default::default();
        (d.naming, d.editing, d.said, d.refused) = (None, None, None, None);
    }

    /// Move Up (`by` -1) or Move Down (+1): the parameter selected swaps places with the one before or after it in its group.
    fn move_selected(&mut self, by: isize) {
        let Some(at) = self.types_dialog.selected.as_deref().and_then(|n| self.param_at(n)) else { return };
        let g = group_of(&self.params[at]);
        let same: Vec<usize> = (0..self.params.len()).filter(|i| group_of(&self.params[*i]) == g).collect();
        let Some(k) = same.iter().position(|i| *i == at) else { return };
        if let Some(other) = k.checked_add_signed(by).and_then(|k| same.get(k)) {
            self.params.swap(at, *other);
        }
    }

    /// Sort Ascending or Descending: each group's parameters by name, each group keeping the places it had.
    fn sort_groups(&mut self, ascending: bool) {
        for g in headings(&self.params) {
            let places: Vec<usize> = (0..self.params.len()).filter(|i| group_of(&self.params[*i]) == g).collect();
            let mut rows: Vec<ParamText> = places.iter().map(|i| self.params[*i].clone()).collect();
            rows.sort_by_key(|p| p.name.trim().to_lowercase());
            if !ascending {
                rows.reverse();
            }
            for (i, p) in places.into_iter().zip(rows) {
                self.params[i] = p;
            }
        }
    }
}

/// Family Types' body: the Type name row, then the table's column and, as the Studio dialog sets it, the type's picture in an
/// aside that runs from the row's hairline down to the footer and out to the window's edge, with a hairline at its left.
pub(super) fn body(ed: &mut FamilyEditor, ui: &mut Ui, base: &Arc<Model>, materials: &[String], show_units: bool) {
    ed.types_dialog.pictures.advance(ui.ctx().cumulative_frame_nr());
    ed.picked = ed.picked.min(ed.types.len().saturating_sub(1));
    type_row(ed, ui);
    ui.add_space(12.0);
    let line = ui.available_rect_before_wrap();
    let (edge_left, edge_right) = (line.left() - crate::popup::PAD, line.right() + crate::popup::PAD);
    ui.painter().hline(edge_left..=edge_right, line.top(), Stroke::new(1.0, crate::popup::soft_line()));
    ui.add_space(13.0);
    // The aside's ground, painted under what is drawn on it once its height is known; out of the scroll area's clip, to the
    // window's edge.
    let out = ui.painter().clone().with_clip_rect(ui.ctx().content_rect());
    let ground = out.add(egui::Shape::Noop);
    let aside_x = edge_right - ASIDE_W;
    let main = (aside_x - 20.0 - ui.cursor().left()).max(300.0);
    let left = ui
        .vertical(|ui| {
            ui.set_width(main);
            main_column(ed, ui, base, materials, show_units);
        })
        .response
        .rect;
    let bottom = left.bottom() + 18.0;
    let aside = Rect::from_min_max(pos2(aside_x, line.top() + 1.0), pos2(edge_right, bottom));
    out.set(ground, egui::epaint::RectShape::filled(aside, 0.0, pal().panel));
    out.vline(aside.left(), aside.y_range(), Stroke::new(1.0, crate::popup::soft_line()));
    let inner = Rect::from_min_max(pos2(aside.left() + 1.0 + 18.0, aside.top() + 13.0), pos2(aside.right() - 18.0, aside.bottom() - 13.0));
    let mut a = ui.new_child(egui::UiBuilder::new().max_rect(inner));
    a.set_clip_rect(ui.ctx().content_rect());
    preview(ed, &mut a);
}

/// The aside's width, its hairline included.
const ASIDE_W: f32 = 287.0;

/// The type's picture: its heading, the family in an axonometric view in a box with a hairline, and what the view is.
fn preview(ed: &mut FamilyEditor, ui: &mut Ui) {
    ui.label(RichText::new(t("Type preview")).font(crate::style::semibold(13.0)));
    ui.add_space(12.0);
    let width = ui.available_width();
    let height = (ui.available_height() - 12.0 - 16.0).max(150.0);
    let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    ui.painter().rect(rect, 5.0, pal().surface, Stroke::new(1.0, crate::popup::soft_line()), egui::StrokeKind::Inside);
    if ed.is_truss() {
        ed.picture(ui.painter(), rect);
        return;
    }
    ui.add_space(12.0);
    ui.label(RichText::new(t("Axonometric")).size(12.0).color(pal().muted));
    // A family with a width, a depth or a height is drawn as the Studio dialog draws it: its box on an axonometric grid.
    let values = ed.values();
    let length = |name: &str| match values.get(name) {
        Some(Val::Number(x)) if x.is_finite() && *x > 0.0 => Some(*x as f32),
        _ => None,
    };
    let (w, d, h) = (length("Width"), length("Depth"), length("Height"));
    if w.is_some() || d.is_some() || h.is_some() {
        box_view(ui, rect.shrink(1.0), [w.unwrap_or(1000.0), d.unwrap_or(600.0), h.unwrap_or(500.0)]);
        return;
    }
    let Some((key, model)) = ed.scene3d.as_ref().map(|s| (s.key(), Arc::clone(&s.model))) else {
        ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, t("No preview yet"), egui::FontId::proportional(13.0), pal().muted);
        return;
    };
    if ed.types_dialog.preview.as_ref().map(|p| p.0) != Some(key) {
        // The picture is made once for each scene, at the size of its box on a screen twice as dense.
        let (w, h) = ((rect.width() * 2.0) as u32, (rect.height() * 2.0) as u32);
        let scene = bimcraft_core::view3d::Scene::new(&model);
        // Without the scratch project's levels, which would take most of the picture.
        let look = bimcraft_core::graphics::Look::default().without(&model.levels().into_iter().map(|(id, _)| id).collect());
        let cam = scene.fit_in(315.0, 30.0, w, h, &look);
        let image = scene.render_in(&cam, &[], &look);
        let pixels = egui::ColorImage::from_rgba_unmultiplied([image.width as usize, image.height as usize], &image.rgba);
        let texture = ui.ctx().load_texture("family-types-preview", pixels, egui::TextureOptions::LINEAR);
        ed.types_dialog.preview = Some((key, texture));
    }
    if let Some((_, texture)) = &ed.types_dialog.preview {
        let inner = rect.shrink(1.0);
        egui::Image::new(texture).fit_to_exact_size(inner.size()).corner_radius(4).paint_at(ui, inner);
    }
}

/// A box of `size` (width, depth, height) in axonometric view on a ground grid, in the Studio dialog's own projection (its
/// 280 by 294 drawing, fitted to `rect`): the faces in three greys, the grid under it cut by the box's edges.
fn box_view(ui: &mut Ui, rect: Rect, size: [f32; 3]) {
    let [w, d, h] = size;
    let crate::style::PreviewInk { ground, grid, edge, top, left, right } = crate::style::preview_ink();
    let painter = ui.painter().with_clip_rect(rect);
    painter.rect_filled(rect, 4.0, ground);
    let fit = (196.0 / (w + d)).min(137.0 / ((w + d) * 0.54 + h));
    let origin = (140.0 - (w - d) * fit / 2.0, 148.0 + (w + d) * fit * 0.27 + h * fit / 2.0);
    // The drawing's 280 by 294 box, as large as the rect lets it be, in its middle.
    let k = (rect.width() / 280.0).min(rect.height() / 294.0);
    let at = rect.center() - vec2(140.0, 147.0) * k;
    let project = |[x, y, z]: [f32; 3]| at + vec2(origin.0 + (x - y) * fit, origin.1 - ((x + y) * 0.54 + z) * fit) * k;
    let lines = Stroke::new(0.5 * k.max(1.0), grid.gamma_multiply(0.45));
    for i in -1..=5 {
        let (x, y) = (i as f32 * w / 4.0, i as f32 * d / 4.0);
        painter.line_segment([project([x, -d * 0.35, 0.0]), project([x, d * 1.23, 0.0])], lines);
        painter.line_segment([project([-w * 0.33, y, 0.0]), project([w * 1.22, y, 0.0])], lines);
    }
    let outline = Stroke::new(1.15, edge);
    for (fill, face) in [
        (right, [[0.0, 0.0, 0.0], [w, 0.0, 0.0], [w, 0.0, h], [0.0, 0.0, h]]),
        (left, [[0.0, 0.0, 0.0], [0.0, d, 0.0], [0.0, d, h], [0.0, 0.0, h]]),
        (top, [[0.0, 0.0, h], [w, 0.0, h], [w, d, h], [0.0, d, h]]),
    ] {
        painter.add(egui::Shape::convex_polygon(face.iter().map(|&p| project(p)).collect(), fill, outline));
    }
}

/// The search, the table, the buttons under it and what was refused: the dialog's left column.
fn main_column(ed: &mut FamilyEditor, ui: &mut Ui, base: &Arc<Model>, materials: &[String], show_units: bool) {
    let count = ed.params.iter().filter(|p| !p.derived).count();
    ui.horizontal(|ui| {
        // The field has the magnifier inside it, and the count of parameters is at the row's right end.
        let r = ui.add_sized(
            [256.0, 32.0],
            TextEdit::singleline(&mut ed.types_dialog.search)
                .hint_text(t("Search…"))
                .align(egui::Align2::LEFT_CENTER)
                .margin(egui::Margin { left: 28, right: 8, top: 0, bottom: 0 }),
        );
        r.widget_info(|| WidgetInfo::labeled(Role::TextInput, true, t("Search parameters")));
        let at = Rect::from_center_size(pos2(r.rect.left() + 15.0, r.rect.center().y), vec2(14.0, 14.0));
        crate::icons::paint(ui.painter(), Icon::Search, at, pal().muted);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.label(RichText::new(tf("{} parameters", &[&count.to_string()])).color(pal().muted));
        });
    });
    ui.add_space(4.0);
    if ed.category.hosted() {
        let note = t("A door or a window needs lengths named Width and Height; its formulas can read Wall Thickness, the wall's.");
        ui.label(RichText::new(note).color(pal().muted));
    }
    let f = crate::properties::Format::of(base, show_units);
    ui.add_space(6.0);
    table(ed, ui, materials, &f, base);
    ui.add_space(10.0);
    buttons(ed, ui, base);
    // Said in the dialog: the view's would be under it. One line, the most pressing.
    let refused = ed.types_dialog.refused.as_ref().filter(|(d, _)| *d == ed.draft()).map(|(_, w)| w.clone());
    if refused.is_none() {
        ed.types_dialog.refused = None;
    }
    if let Some(p) = refused.or_else(|| ed.types_dialog.said.clone()).or_else(|| ed.problem().map(str::to_string)) {
        ui.label(RichText::new(p).color(pal().error));
    }
}

/// Type name: the types in a drop-down, the one shown picked, with New Type, Rename Type and Delete Type beside it.
fn type_row(ed: &mut FamilyEditor, ui: &mut Ui) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(t("Type name:")).strong());
        let names: Vec<String> = ed.types.iter().map(|(n, _)| n.clone()).collect();
        let now = names.get(ed.picked).cloned().unwrap_or_default();
        if let Some(n) = pick(ui, t("Type Name").to_string(), &now, &names)
            && let Some(i) = names.iter().position(|x| *x == n)
        {
            ed.picked = i;
        }
        let d = &mut ed.types_dialog;
        if with_icon(ui, Icon::NewFile, t("New Type"), true).on_hover_text(t("A new type, a copy of the type shown")).clicked() {
            let name = (2..).map(|k| format!("{now} {k}")).find(|x| !names.contains(x)).unwrap_or_default();
            (d.naming, d.said) = (Some(Naming { rename: false, name, error: None }), None);
        }
        if with_icon(ui, Icon::Text, t("Rename Type"), !ed.types.is_empty()).clicked() {
            (d.naming, d.said) = (Some(Naming { rename: true, name: now.clone(), error: None }), None);
        }
        if with_icon(ui, Icon::Delete, t("Delete Type"), !ed.types.is_empty()).clicked() {
            if ed.types.len() <= 1 {
                d.said = Some(t("The last type can't be deleted: a family needs a type to place.").to_string());
            } else {
                d.said = None;
                ed.types.remove(ed.picked);
                ed.picked = ed.picked.min(ed.types.len() - 1);
            }
        }
        // The family's name at the row's right end, muted, as the Studio dialogs say whose types these are.
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.label(RichText::new(ed.title().to_string()).color(pal().muted));
            let (r, _) = ui.allocate_exact_size(vec2(16.0, 16.0), Sense::hover());
            crate::icons::paint(ui.painter(), Icon::Component, r, pal().muted);
        });
    });
}

/// The glyphs of the toolbar's square buttons, drawn from the Studio dialogs' own paths (a 24 by 24 box, round caps).
#[derive(Clone, Copy)]
enum Glyph {
    Up,
    Down,
    SortUp,
    SortDown,
}

impl Glyph {
    /// Each stroke's points, in the 24 by 24 box.
    fn strokes(self) -> Vec<Vec<egui::Pos2>> {
        let line = |pts: &[(f32, f32)]| pts.iter().map(|&(x, y)| pos2(x, y)).collect::<Vec<_>>();
        match self {
            Glyph::Up => vec![line(&[(12.0, 19.0), (12.0, 5.0)]), line(&[(7.0, 10.0), (12.0, 5.0), (17.0, 10.0)])],
            Glyph::Down => vec![line(&[(12.0, 5.0), (12.0, 19.0)]), line(&[(7.0, 14.0), (12.0, 19.0), (17.0, 14.0)])],
            Glyph::SortUp | Glyph::SortDown => {
                let up = matches!(self, Glyph::SortUp);
                let mut v = if up {
                    vec![line(&[(7.0, 19.0), (7.0, 5.0)]), line(&[(4.0, 8.0), (7.0, 5.0), (10.0, 8.0)])]
                } else {
                    vec![line(&[(7.0, 5.0), (7.0, 19.0)]), line(&[(4.0, 16.0), (7.0, 19.0), (10.0, 16.0)])]
                };
                v.push(line(&[(13.0, 6.0), (19.0, 6.0)]));
                v.push(line(&[(13.0, 11.0), (17.0, 11.0)]));
                v.push(line(&[(13.0, 16.0), (15.0, 16.0)]));
                v
            }
        }
    }
}

/// A 30 px square button with only an icon, named `label` for screen readers and `tip` on hover, as the Studio dialogs'
/// toolbars have them: no fill, a hairline, a tint under the pointer, the glyph muted.
fn icon_square(ui: &mut Ui, label: &str, tip: &str, enabled: bool, glyph: Glyph) -> egui::Response {
    let (rect, r) = ui.allocate_exact_size(vec2(30.0, 30.0), if enabled { Sense::click() } else { Sense::hover() });
    r.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, label));
    let (fill, ink) = match (enabled, r.hovered()) {
        (false, _) => (egui::Color32::TRANSPARENT, pal().muted.gamma_multiply(0.55)),
        (true, true) => (pal().select_fill, pal().text),
        (true, false) => (egui::Color32::TRANSPARENT, pal().muted),
    };
    let p = ui.painter();
    p.rect(rect, 4.0, fill, Stroke::new(1.0, pal().border), egui::StrokeKind::Inside);
    // The 24 box is drawn 17 px wide, the stroke 1.65 of it.
    let box_ = Rect::from_center_size(rect.center(), vec2(17.0, 17.0));
    let k = box_.width() / 24.0;
    let stroke = Stroke::new(1.65 * k, ink);
    for pts in glyph.strokes() {
        let pts: Vec<egui::Pos2> = pts.iter().map(|q| box_.left_top() + q.to_vec2() * k).collect();
        p.add(egui::Shape::line(pts.clone(), stroke));
        for q in pts {
            p.circle_filled(q, stroke.width / 2.0, ink);
        }
    }
    if enabled { r.on_hover_text(tip) } else { r.on_disabled_hover_text(tip) }
}

/// The thin vertical line between groups of the toolbar: 20 high, 1 wide, 5 either side.
fn divider(ui: &mut Ui) {
    let (r, _) = ui.allocate_exact_size(vec2(11.0, 30.0), Sense::hover());
    ui.painter().vline(
        r.center().x,
        egui::Rangef::new(r.center().y - 10.0, r.center().y + 10.0),
        Stroke::new(1.0, crate::popup::soft_line()),
    );
}

/// A button with its icon before its label, as the Studio dialogs' toolbars have them.
fn with_icon(ui: &mut Ui, icon: Icon, label: &str, enabled: bool) -> egui::Response {
    let font = egui::TextStyle::Button.resolve(ui.style());
    let galley = ui.painter().layout_no_wrap(label.to_string(), font, pal().text);
    let size = vec2(galley.size().x + 15.0 + 7.0 + 2.0 * 11.0, 32.0);
    let (rect, r) = ui.allocate_exact_size(size, if enabled { Sense::click() } else { Sense::hover() });
    r.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, label));
    let (fill, stroke, ink) = match (enabled, r.hovered()) {
        (false, _) => (egui::Color32::TRANSPARENT, Stroke::new(1.0, pal().border.gamma_multiply(0.5)), pal().muted.gamma_multiply(0.6)),
        (true, true) => (pal().hover_fill, Stroke::new(1.0, pal().hover), pal().text),
        (true, false) => (pal().surface, Stroke::new(1.0, pal().border), pal().text),
    };
    let p = ui.painter();
    p.rect(rect, 4.0, fill, stroke, egui::StrokeKind::Inside);
    crate::icons::paint(p, icon, Rect::from_center_size(rect.left_center() + vec2(11.0 + 7.5, 0.0), vec2(15.0, 15.0)), ink);
    p.galley(pos2(rect.left() + 11.0 + 15.0 + 7.0, rect.center().y - galley.size().y / 2.0), galley, ink);
    r
}

/// The table: a heading per group with rows, in the palette's order, each heading folding its rows.
fn table(ed: &mut FamilyEditor, ui: &mut Ui, materials: &[String], f: &crate::properties::Format, base: &Model) {
    // In a box with a hairline round it and rounded corners, as the Studio dialogs hold their table.
    let right = ui.max_rect().right();
    ui.data_mut(|d| d.insert_temp(UiId::unique("family-types-table-right"), right));
    egui::Frame::new().stroke(Stroke::new(1.0, pal().border)).corner_radius(5).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        table_inside(ed, ui, materials, f, base);
    });
}

/// The table's heading, on a band, and what is under it.
fn table_inside(ed: &mut FamilyEditor, ui: &mut Ui, materials: &[String], f: &crate::properties::Format, base: &Model) {
    let values = ed.values();
    let formulas = Formulas::of(ed, f.units);
    let reads = Reads { values: &values, formulas: &formulas, materials, base };
    let band = ui.painter().add(egui::Shape::Noop);
    let top = ui.cursor().top();
    ui.horizontal(|ui| {
        ui.set_height(34.0);
        ui.spacing_mut().item_spacing.x = COLUMN_GAP;
        ui.add_space(CELL_PAD);
        for (head, w) in [(msg!("Parameter"), NAME_W), (msg!("Value"), VALUE_W), (msg!("Formula"), FORMULA_W), (msg!("Lock"), LOCK_W)] {
            cell(ui, w, |ui| ui.label(RichText::new(t(head)).font(crate::style::semibold(13.0))));
        }
    });
    let width = ui.max_rect().width();
    let head = Rect::from_min_size(pos2(ui.max_rect().left(), top), vec2(width, ui.cursor().top() - top));
    let top_round = egui::CornerRadius { nw: 4, ne: 4, sw: 0, se: 0 };
    ui.painter().set(band, egui::epaint::RectShape::filled(head, top_round, pal().control));
    ui.painter().hline(head.x_range(), head.bottom(), Stroke::new(1.0, pal().border));
    // The hairlines between the columns, in the heading and under it, as the Studio dialog sets them.
    let dividers = column_dividers(head.left() + CELL_PAD);
    for x in dividers {
        ui.painter().vline(x, head.y_range(), Stroke::new(1.0, crate::popup::soft_line()));
    }
    let search = ed.types_dialog.search.clone();
    let mut select = None;
    let mut shown = false;
    for g in headings(&ed.params) {
        let rows: Vec<usize> =
            (0..ed.params.len()).filter(|i| group_of(&ed.params[*i]) == g && found(&search, &ed.params[*i].name)).collect();
        if rows.is_empty() {
            continue;
        }
        shown = true;
        let open = !ed.types_dialog.collapsed.contains(&g);
        if group_row(ui, t(g.label()), open) && !ed.types_dialog.collapsed.remove(&g) {
            ed.types_dialog.collapsed.insert(g.clone());
        }
        if !open {
            continue;
        }
        // The rows stand 37 apart with the table's edges 12 away, as the Studio dialog sets them.
        let block = egui::Frame::new()
            .inner_margin(egui::Margin { left: CELL_PAD as i8, right: CELL_PAD as i8, top: 5, bottom: 5 })
            .show(ui, |ui| {
                Grid::new(("family-types-group", g.label())).num_columns(4).striped(false).spacing(vec2(COLUMN_GAP, 11.0)).show(ui, |ui| {
                    let last = rows.len().saturating_sub(1);
                    for (k, i) in rows.into_iter().enumerate() {
                        if row(ed, ui, i, f, &reads, k < last) {
                            select = Some(ed.params[i].name.trim().to_string());
                        }
                        ui.end_row();
                    }
                });
            })
            .response
            .rect;
        for x in column_dividers(block.left() + CELL_PAD) {
            ui.painter().vline(x, block.y_range(), Stroke::new(1.0, crate::popup::soft_line()));
        }
    }
    if !shown {
        ui.label(RichText::new(t("Nothing matches the search.")).color(pal().muted));
    }
    if select.is_some() {
        ed.types_dialog.selected = select;
    }
}

/// Where the hairlines between the table's columns stand, the first column starting at `x0`: in the middle of the gap between
/// two columns.
fn column_dividers(x0: f32) -> [f32; 3] {
    let half = COLUMN_GAP / 2.0;
    [x0 + NAME_W + half, x0 + NAME_W + COLUMN_GAP + VALUE_W + half, x0 + NAME_W + 2.0 * COLUMN_GAP + VALUE_W + FORMULA_W + half]
}

/// What the table's rows read: the values of the type shown, the formulas as typed, and the project's materials and pictures.
struct Reads<'a> {
    values: &'a BTreeMap<String, Val>,
    formulas: &'a Formulas,
    materials: &'a [String],
    base: &'a Model,
}

/// Row `i` of the table: its name (selecting it), its value, its formula and its lock. Whether its name was clicked. `more` when
/// another row follows it in its group, which a hairline across the table then sets apart.
fn row(ed: &mut FamilyEditor, ui: &mut Ui, i: usize, f: &crate::properties::Format, reads: &Reads, more: bool) -> bool {
    let Reads { values, formulas, materials, base } = *reads;
    let (units, show_units, display) = (f.units, f.show_units, &f.display);
    let h = ui.spacing().interact_size.y;
    let owner = egui::IdSalt::new((&ed.name, ed.types.get(ed.picked).map(|(name, _)| name)));
    let hosted = ed.category.hosted();
    let FamilyEditor { params, types, picked, types_dialog, dimensions, images, nested, .. } = ed;
    let p = &mut params[i];
    let name = p.name.trim().to_string();
    if p.derived {
        ui.label(name.clone());
        let mut text = match values.get(&name) {
            Some(Val::Number(mm2)) => crate::properties::family_shown(Holds::Area, &format!("{mm2}"), units, show_units, display),
            _ => String::new(),
        };
        ui.add_enabled_ui(false, |ui| {
            ui.add_sized([VALUE_W, h], TextEdit::singleline(&mut text).id_salt(&name).align(egui::Align2::LEFT_CENTER))
        });
        ui.label("");
        ui.label("");
        return false;
    }
    // Revit marks an instance parameter's: what is typed is the value a new instance starts with.
    let label = if p.instance { format!("{name} {}", t("(default)")) } else { name.clone() };
    let selected = types_dialog.selected.as_deref() == Some(name.as_str());
    // The picked row shares the selection tint and lettering of the other lists, with a bar on the left.
    let ground = ui.painter().add(egui::Shape::Noop);
    let name_cell = cell(ui, NAME_W, |ui| {
        ui.add_space(NAME_INDENT);
        // Its name is lettering on the row, picked by a click: no button's outline round it.
        let text = RichText::new(label);
        let text = if selected { text.color(pal().accent_ink) } else { text };
        ui.add(egui::Label::new(text).selectable(false).sense(Sense::click())).on_hover_cursor(egui::CursorIcon::PointingHand)
    });
    if selected {
        let r = name_cell.rect;
        let left = r.left() - NAME_INDENT - CELL_PAD;
        let right = ui.data(|d| d.get_temp::<f32>(UiId::unique("family-types-table-right"))).unwrap_or(left + 600.0) - 1.0;
        let width = right - left;
        let tall = ui.spacing().interact_size.y + 11.0;
        let band = Rect::from_min_size(pos2(left, r.center().y - tall / 2.0), vec2(width, tall));
        ui.painter().set(ground, egui::epaint::RectShape::filled(band, 0.0, pal().select_fill));
        let bar = Rect::from_min_max(pos2(left, band.top()), pos2(left + 2.0, band.bottom()));
        ui.painter().rect_filled(bar, 0.0, pal().accent);
    }
    let clicked = name_cell.clicked();
    if more {
        let left = name_cell.rect.left() - NAME_INDENT - CELL_PAD;
        let right = ui.data(|d| d.get_temp::<f32>(UiId::unique("family-types-table-right"))).unwrap_or(left + 600.0) - 1.0;
        let y = name_cell.rect.center().y + (ui.spacing().interact_size.y + 11.0) / 2.0;
        ui.painter().hline(left..=right, y, Stroke::new(1.0, crate::popup::soft_line()));
    }
    let value_label = format!("{} {name}", t("Parameter Value"));
    let own = (!p.instance && !p.original.reporting).then(|| types.get_mut(*picked)).flatten();
    match p.kind {
        _ if !p.formula.trim().is_empty() => computed(ui, value_label, p.kind, values.get(&name), VALUE_W, f),
        Holds::FamilyType => {
            let typed = own.as_ref().and_then(|(_, set)| set.get(&name));
            let current = super::text_choice(typed.unwrap_or(&p.value));
            let of = p.original.of;
            let choices: Vec<(String, String)> = nested
                .iter()
                .filter(|n| Some(n.family.category) == of)
                .flat_map(|n| n.family.types.keys().map(|ty| (n.name.clone(), ty.clone())))
                .collect();
            let picked = cell(ui, VALUE_W, |ui| {
                crate::properties::choice_combo(ui, ("family-types-choice", &name), Some(&value_label), &current, &choices).1
            });
            if let Some(v) = picked {
                match own {
                    Some((_, set)) if v.is_null() => {
                        set.remove(&name);
                    }
                    Some((_, set)) => {
                        set.insert(name.clone(), super::choice_text(&v));
                    }
                    None => p.value = super::choice_text(&v),
                }
            }
        }
        kind => {
            // A type parameter's value is the type's own, else the family's; an instance's, a reporting one's (no type sets
            // it) or one of a family with no type is the family's.
            let typed = own.as_ref().and_then(|(_, set)| set.get(&name).cloned());
            let raw = typed.unwrap_or_else(|| p.value.clone());
            // The field reads in the project's units; the family stores mm, mm² or mm³. Multiline text keeps its spaces.
            let stored = |text: &str| match kind {
                Holds::MultilineText => text.to_string(),
                _ => crate::properties::family_typed(kind, text, units).unwrap_or_else(|_| text.to_string()),
            };
            // What is being typed stands while it is still what the draft holds: Undo or another type puts the value's own back.
            let typing =
                types_dialog.typing.as_ref().filter(|y| y.name == name && ui.memory(|m| m.has_focus(y.id)) && stored(&y.text) == raw);
            let mut text =
                typing.map_or_else(|| crate::properties::family_shown(kind, &raw, units, show_units, display), |y| y.text.clone());
            let before = text.clone();
            match kind {
                Holds::YesNo => {
                    let mut on = text == "1";
                    cell(ui, VALUE_W, |ui| {
                        let r = ui.checkbox(&mut on, "");
                        r.widget_info(|| WidgetInfo::selected(Role::CheckBox, true, on, value_label.as_str()));
                    });
                    text = (if on { "1" } else { "0" }).into();
                }
                Holds::Material => {
                    let mut options = vec![String::new()];
                    options.extend(materials.iter().cloned());
                    if let Some(m) = cell(ui, VALUE_W, |ui| pick_in(ui, value_label, &text, &options, VALUE_W)) {
                        text = m;
                    }
                }
                Holds::MultilineText => {
                    let r = ui.add(TextEdit::multiline(&mut text).desired_rows(2).desired_width(VALUE_W));
                    r.widget_info(|| WidgetInfo::labeled(Role::MultilineTextInput, true, value_label.as_str()));
                    if text != before {
                        types_dialog.typing = Some(Typing { name: name.clone(), id: r.id, text: text.clone() });
                    }
                }
                Holds::Image => {
                    if let Some(result) = cell(ui, VALUE_W, |ui| {
                        super::parameter_image::pick(ui, &mut types_dialog.pictures, owner, &value_label, &text, &base.images, images)
                    }) {
                        match result {
                            Ok(selection) => {
                                text = selection.key;
                                if let Some(picture) = selection.picture {
                                    images.insert(text.clone(), picture);
                                }
                            }
                            Err(e) => types_dialog.said = Some(e),
                        }
                    }
                }
                _ => {
                    let r = field(ui, value_label, &mut text, VALUE_W);
                    if text != before {
                        types_dialog.typing = Some(Typing { name: name.clone(), id: r.id, text: text.clone() });
                    }
                }
            }
            if text != before {
                let raw = stored(&text);
                match own {
                    Some((_, set)) => {
                        set.insert(name.clone(), raw);
                    }
                    None => p.value = raw,
                }
            }
        }
    }
    // Words take no formula, nor does a reporting parameter: its dimension says what it is. A family type's picks another of
    // its category (T24).
    let formula_label = format!("{} {name}", t("Parameter Formula"));
    if (p.kind.text() && p.kind != Holds::FamilyType) || p.original.reporting {
        let r = ui.add_enabled_ui(false, |ui| {
            ui.add_sized([FORMULA_W, h], TextEdit::singleline(&mut p.formula.clone()).align(egui::Align2::LEFT_CENTER))
        });
        r.inner.widget_info(|| WidgetInfo::labeled(Role::TextInput, false, formula_label.as_str()));
    } else {
        // As a value is: what is typed stands until the field is left, and one only looked at is never written again.
        let typing = types_dialog
            .typing
            .as_ref()
            .filter(|y| y.name == name && ui.memory(|m| m.has_focus(y.id)) && formulas.typed(&y.text, p.kind) == p.formula);
        let mut text = typing.map_or_else(|| formulas.shown(&p.formula, p.kind), |y| y.text.clone());
        let before = text.clone();
        let cell_id = ui.make_persistent_id(("family-types-formula", owner, &name));
        let mut known = Vec::new();
        if ui.memory(|m| m.has_focus(cell_id)) {
            known.extend(params.iter().map(|o| Known { name: o.name.trim(), formula: &o.formula, kind: o.kind, of: o.original.of }));
            if hosted && known.iter().all(|k| k.name != WALL) {
                known.push(Known { name: WALL, formula: "", kind: Holds::Length, of: None });
            }
        }
        formula_cell(ui, &mut types_dialog.formula, cell_id, &formula_label, &mut text, &name, &known, FORMULA_W);
        if text != before {
            params[i].formula = formulas.typed(&text, params[i].kind);
            types_dialog.typing = Some(Typing { name: name.clone(), id: cell_id, text });
        }
    }
    let p = &mut params[i];
    let lock_label = format!("{} {name}", t("Lock"));
    // Locked, the dimensions it labels: a drag in a view that would change it is refused (T21).
    let labels: Vec<usize> =
        (0..dimensions.len()).filter(|k| dimensions[*k].label.as_deref() == Some(name.as_str()) && !dimensions[*k].alignment).collect();
    let can = !labels.is_empty() && p.formula.trim().is_empty() && !p.original.reporting;
    let mut on = can && labels.iter().all(|k| dimensions[*k].is_locked(0));
    let was = on;
    cell(ui, LOCK_W, |ui| {
        let r = ui.add_enabled(can, egui::Checkbox::without_text(&mut on));
        let r = if can { r.on_hover_text(t(LOCK_TIP)) } else { r.on_disabled_hover_text(t(LOCK_NONE)) };
        r.widget_info(|| WidgetInfo::selected(Role::CheckBox, can, on, lock_label.as_str()));
    });
    if on != was {
        let length = match values.get(&name) {
            Some(Val::Number(x)) if x.is_finite() && *x >= 0.0 => *x,
            _ => 0.0,
        };
        for k in labels {
            let d = &mut dimensions[k];
            d.locked.retain(|l| l.segment != 0);
            if on {
                d.locked.insert(0, bimcraft_core::model::Lock { segment: 0, length });
            }
        }
    }
    clicked
}

/// A group's row: a band across the table, its chevron on the left and its name in semibold, folding the rows under it.
fn group_row(ui: &mut Ui, group: &str, open: bool) -> bool {
    let (r, response) = ui.allocate_exact_size(vec2(ui.available_width(), 28.0), Sense::click());
    response.widget_info(|| WidgetInfo::selected(Role::DisclosureTriangle, true, open, group));
    let p = ui.painter();
    p.rect_filled(r, 0.0, if response.hovered() { pal().hover_fill } else { pal().panel });
    p.hline(r.x_range(), r.top(), Stroke::new(1.0, crate::popup::soft_line()));
    p.hline(r.x_range(), r.bottom(), Stroke::new(1.0, crate::popup::soft_line()));
    let c = pos2(r.left() + 18.0, r.center().y);
    let chevron =
        if open { [vec2(-3.5, -2.0), vec2(0.0, 2.0), vec2(3.5, -2.0)] } else { [vec2(-2.0, -3.5), vec2(2.0, 0.0), vec2(-2.0, 3.5)] };
    p.add(egui::Shape::line(chevron.iter().map(|d| c + *d).collect(), Stroke::new(1.4, pal().muted)));
    p.text(pos2(r.left() + 32.0, r.center().y), egui::Align2::LEFT_CENTER, group, crate::style::semibold(13.0), pal().text);
    if response.has_focus() {
        p.rect_stroke(r, 0.0, crate::style::focus_ring(), egui::StrokeKind::Inside);
    }
    response.clicked()
}

/// A cell of the table `w` wide, its content from the left, so the columns line up from group to group.
fn cell<R>(ui: &mut Ui, w: f32, add: impl FnOnce(&mut Ui) -> R) -> R {
    let h = ui.spacing().interact_size.y;
    ui.allocate_ui_with_layout(vec2(w, h), Layout::left_to_right(Align::Center), |ui| {
        ui.set_min_width(w);
        add(ui)
    })
    .inner
}

/// The buttons under the table: New, Edit and Delete Parameter, Move Up and Move Down within a group, and sorting.
fn buttons(ed: &mut FamilyEditor, ui: &mut Ui, base: &Arc<Model>) {
    let chosen = ed.types_dialog.selected.clone().filter(|n| ed.param_at(n).is_some());
    ui.horizontal(|ui| {
        if with_icon(ui, Icon::NewFile, t("New Parameter"), true).clicked() {
            let editing = Editing {
                was: None,
                name: String::new(),
                kind: Holds::Length,
                instance: false,
                group: Under::Group(Group::Dimensions),
                own: String::new(),
                reporting: false,
                of: None,
                shared: None,
                is_shared: false,
                file: String::new(),
                looked: false,
                read: None,
                error: None,
            };
            (ed.types_dialog.editing, ed.types_dialog.said) = (Some(editing), None);
        }
        if with_icon(ui, Icon::Text, t("Edit Parameter"), chosen.is_some()).clicked()
            && let Some(p) = chosen.as_deref().and_then(|n| ed.param_at(n)).map(|i| &ed.params[i])
        {
            let editing = Editing {
                was: Some(p.name.trim().to_string()),
                name: p.name.trim().to_string(),
                kind: p.kind,
                instance: p.instance,
                group: group_of(p),
                own: String::new(),
                reporting: p.original.reporting,
                of: p.original.of,
                shared: p.original.shared,
                is_shared: p.original.shared.is_some(),
                file: String::new(),
                looked: false,
                read: None,
                error: None,
            };
            (ed.types_dialog.editing, ed.types_dialog.said) = (Some(editing), None);
        }
        if with_icon(ui, Icon::Delete, t("Delete Parameter"), chosen.is_some()).clicked()
            && let Some(name) = chosen.as_deref()
        {
            ed.types_dialog.said = match ed.delete_parameter(base, name) {
                Ok(()) => {
                    ed.types_dialog.selected = None;
                    None
                }
                Err(e) => Some(tf("{} can't be deleted: {}", &[name, &e])),
            };
        }
        divider(ui);
        if icon_square(ui, t("Move Up"), t("Move the parameter up in its group"), chosen.is_some(), Glyph::Up).clicked() {
            ed.move_selected(-1);
        }
        if icon_square(ui, t("Move Down"), t("Move the parameter down in its group"), chosen.is_some(), Glyph::Down).clicked() {
            ed.move_selected(1);
        }
        divider(ui);
        if icon_square(ui, t("Ascending"), t("Sort each group's parameters by name, A to Z"), true, Glyph::SortUp).clicked() {
            ed.sort_groups(true);
        }
        if icon_square(ui, t("Descending"), t("Sort each group's parameters by name, Z to A"), true, Glyph::SortDown).clicked() {
            ed.sort_groups(false);
        }
    });
}

/// The dialogs Family Types opens over itself: Name (New Type, Rename Type) and Parameter Properties (New and Edit Parameter).
pub(super) fn over(ctx: &Context, ed: &mut FamilyEditor, base: &Model) {
    naming(ctx, ed);
    editing(ctx, ed, base);
}

/// Name: a new type's name (a copy of the type shown) or the type's new name. OK refuses a blank or a name taken.
fn naming(ctx: &Context, ed: &mut FamilyEditor) {
    let Some(mut n) = ed.types_dialog.naming.take() else { return };
    let (mut ok, mut cancel) = (false, false);
    let r = Modal::new(UiId::unique("family-type-name"), t("Name")).icon(crate::icons::Icon::FamilyTypes).width(360.0).show(ctx, |ui| {
        crate::popup::body(ui, |ui| {
            ui.horizontal(|ui| {
                let l = ui.label(t("Name:"));
                let r = ui.add_sized([240.0, ui.spacing().interact_size.y], TextEdit::singleline(&mut n.name)).labelled_by(l.id);
                ok |= r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            });
            if let Some(e) = &n.error {
                ui.label(RichText::new(e).color(pal().error));
            }
        });
        crate::popup::footer(ui, |ui| {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                cancel = ui.button(t("Cancel")).clicked();
                ok |= ui.add(crate::popup::primary(t("OK"))).clicked();
            });
        });
    });
    if cancel || r.should_close() {
        return;
    }
    if ok {
        let name = n.name.trim().to_string();
        let taken = ed.types.iter().enumerate().any(|(i, (x, _))| *x == name && !(n.rename && i == ed.picked));
        if name.is_empty() {
            n.error = Some(t("A type needs a name.").to_string());
        } else if taken {
            n.error = Some(tf("The family has a type named {} already.", &[&name]));
        } else {
            if n.rename {
                if let Some((was, _)) = ed.types.get_mut(ed.picked) {
                    *was = name;
                }
            } else {
                // Revit's New Type starts from the type shown: its values copied.
                let set = ed.types.get(ed.picked).map(|(_, s)| s.clone()).unwrap_or_default();
                ed.types.push((name, set));
                ed.picked = ed.types.len() - 1;
            }
            return;
        }
    }
    ed.types_dialog.naming = Some(n);
}

/// Parameter Properties, as T2 describes a parameter: family or shared (picked from a loaded dictionary or a file, its name and
/// kind the file's), its name, Type or Instance, reporting, what it holds, and the group it is listed under.
fn editing(ctx: &Context, ed: &mut FamilyEditor, base: &Model) {
    let Some(mut e) = ed.types_dialog.editing.take() else { return };
    let (mut ok, mut cancel) = (false, false);
    // A shared parameter being edited opens on the loaded dictionary that holds it, looked for once.
    if e.is_shared && !e.looked && e.file.trim().is_empty() {
        e.looked = true;
        if let Some(g) = e.shared
            && let Some((path, list)) = base
                .dictionaries
                .values()
                .map(|r| (r.path.clone(), read_parameters(&r.path)))
                .find(|(_, read)| read.as_ref().is_ok_and(|l| l.iter().any(|q| q.0 == g)))
        {
            (e.file, e.read) = (path.clone(), Some((path, list)));
        }
    }
    // The dictionary read again when its file changes.
    if e.is_shared && e.read.as_ref().is_none_or(|(path, _)| *path != e.file) && !e.file.trim().is_empty() {
        e.read = Some((e.file.clone(), read_parameters(e.file.trim())));
    }
    let title = t("Parameter Properties");
    let r =
        Modal::new(UiId::unique("family-parameter-properties"), title).icon(crate::icons::Icon::Parameters).width(520.0).show(ctx, |ui| {
            crate::popup::body(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.radio_value(&mut e.is_shared, false, t("Family parameter"));
                    ui.radio_value(&mut e.is_shared, true, t("Shared parameter"));
                });
                if e.is_shared {
                    // The project's loaded dictionaries by name, or any other file by its path.
                    let loaded: Vec<(&String, &String)> = base.dictionaries.iter().map(|(n, r)| (n, &r.path)).collect();
                    if !loaded.is_empty() {
                        ui.horizontal(|ui| {
                            let l = ui.label(t("Dictionary:"));
                            let now =
                                loaded.iter().find(|(_, p)| **p == e.file).map_or_else(|| t("(none)").to_string(), |(n, _)| (*n).clone());
                            let c =
                                ComboBox::from_id_salt("family-parameter-dictionary").selected_text(now).width(300.0).show_ui(ui, |ui| {
                                    for (name, path) in &loaded {
                                        if ui.selectable_label(e.file == **path, name.as_str()).clicked() {
                                            e.file = (*path).clone();
                                        }
                                    }
                                });
                            c.response.labelled_by(l.id);
                        });
                    }
                    ui.horizontal(|ui| {
                        let l = ui.label(t("Path"));
                        ui.add_sized([300.0, ui.spacing().interact_size.y], TextEdit::singleline(&mut e.file)).labelled_by(l.id);
                    });
                    match &e.read {
                        Some((_, Ok(list))) => {
                            let names: Vec<String> = list.iter().map(|(_, n, ..)| n.clone()).collect();
                            let now = list.iter().find(|(g, ..)| Some(*g) == e.shared).map(|(_, n, ..)| n.clone()).unwrap_or_default();
                            ui.horizontal(|ui| {
                                ui.label(t("Parameter:"));
                                if let Some(n) = pick(ui, t("Shared parameter").to_string(), &now, &names)
                                    && let Some((g, name, kind, of, instance)) = list.iter().find(|(_, x, ..)| *x == n)
                                {
                                    (e.shared, e.name, e.kind, e.of) = (Some(*g), name.clone(), *kind, *of);
                                    if let Some(instance) = instance {
                                        e.instance = *instance;
                                    }
                                }
                            });
                        }
                        Some((_, Err(why))) => {
                            ui.label(RichText::new(why).color(pal().error));
                        }
                        None => {}
                    }
                }
                // A shared parameter's name and kind are the file's.
                let own = !e.is_shared;
                Grid::new("family-parameter-properties-grid").num_columns(2).spacing(vec2(12.0, 6.0)).show(ui, |ui| {
                    let l = ui.label(t("Name:"));
                    ui.add_enabled_ui(own, |ui| {
                        ui.add_sized([260.0, ui.spacing().interact_size.y], TextEdit::singleline(&mut e.name)).labelled_by(l.id);
                    });
                    ui.end_row();
                    ui.label("");
                    ui.horizontal(|ui| {
                        ui.radio_value(&mut e.instance, false, t("Type"));
                        ui.radio_value(&mut e.instance, true, t("Instance"));
                        let can_report = matches!(e.kind, Holds::Length | Holds::Angle);
                        ui.add_enabled(can_report, egui::Checkbox::new(&mut e.reporting, t("Reporting Parameter")))
                            .on_hover_text(t("Reads a dimension and never drives one: a length or an angle"));
                        e.reporting &= can_report;
                    });
                    ui.end_row();
                    let l = ui.label(t("Type of Parameter:"));
                    ui.add_enabled_ui(own, |ui| {
                        let was = e.kind;
                        let c = ComboBox::from_id_salt("family-parameter-kind").selected_text(t(kind_name(e.kind))).width(180.0).show_ui(
                            ui,
                            |ui| {
                                for k in KINDS {
                                    ui.selectable_value(&mut e.kind, k, t(kind_name(k)));
                                }
                            },
                        );
                        c.response.labelled_by(l.id);
                        // The group follows the kind while it is the kind's own.
                        if e.kind != was && e.group == kind_group(was) {
                            e.group = kind_group(e.kind);
                        }
                    });
                    ui.end_row();
                    if e.kind == Holds::FamilyType {
                        let l = ui.label(t("Category:"));
                        let shown = e.of.map_or_else(|| t("(none)").to_string(), category_label);
                        let c = ComboBox::from_id_salt("family-parameter-of").selected_text(shown).width(180.0).show_ui(ui, |ui| {
                            for c in CATEGORIES {
                                if ui.selectable_label(e.of == Some(c), category_label(c)).clicked() {
                                    e.of = Some(c);
                                }
                            }
                        });
                        c.response.labelled_by(l.id);
                        ui.end_row();
                        if let Some(category) = e.of {
                            ui.label(t("Nested Families"));
                            let names: Vec<_> =
                                ed.nested.iter().filter(|n| n.family.category == category).map(|n| n.name.as_str()).collect();
                            let hint = if names.is_empty() { t("<None>").to_string() } else { names.join(", ") };
                            ui.label(RichText::new(hint).color(pal().muted));
                            ui.end_row();
                        }
                    }
                    let l = ui.label(t("Group parameter under:"));
                    // Revit's groups, then the headings of the family's own.
                    let own: Vec<Under> = headings(&ed.params).into_iter().filter(|g| matches!(g, Under::Own(_))).collect();
                    let c =
                        ComboBox::from_id_salt("family-parameter-group").selected_text(t(e.group.label())).width(180.0).show_ui(ui, |ui| {
                            for g in Group::ALL.into_iter().map(Under::Group).chain(own) {
                                let label = t(g.label()).to_string();
                                ui.selectable_value(&mut e.group, g, label);
                            }
                        });
                    c.response.labelled_by(l.id);
                    ui.end_row();
                    let l = ui.label(t("Or a heading of its own:"));
                    let r = ui.add(egui::TextEdit::singleline(&mut e.own).desired_width(180.0));
                    r.labelled_by(l.id);
                    if let Some(u) = Under::read(&e.own) {
                        e.group = u;
                    }
                    ui.end_row();
                });
                if let Some(why) = &e.error {
                    ui.label(RichText::new(why).color(pal().error));
                }
            });
            crate::popup::footer(ui, |ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    cancel = ui.button(t("Cancel")).clicked();
                    ok = ui.add(crate::popup::primary(t("OK"))).clicked();
                });
            });
        });
    if cancel || r.should_close() {
        return;
    }
    if ok {
        match commit(ed, &e) {
            Ok(()) => return,
            Err(why) => e.error = Some(why),
        }
    }
    ed.types_dialog.editing = Some(e);
}

/// The parameters a shared parameter can be picked from in the file at `path`: a shared parameters file
/// (`.txt`), whose family type parameters keep their category, or a dictionary (`.bimparams`) or table (`.xlsx`, `.csv`),
/// whose definitions bring their kind and scope. A definition without a GUID can't be shared, and is left out.
pub(super) fn read_parameters(path: &str) -> Result<Vec<Listed>, String> {
    if path.to_lowercase().ends_with(".txt") {
        let file = SharedFile::read(std::path::Path::new(path))?;
        return Ok(file.parameters.iter().filter_map(|d| d.kind().ok().map(|(k, of)| (d.guid, d.name.clone(), k, of, None))).collect());
    }
    let read = table::read_file(path)?;
    Ok(read
        .definitions
        .iter()
        .filter_map(|q| Some((q.guid?, q.name.clone(), family_kind(q.kind), None, q.scope.map(|s| s == Scope::Instance))))
        .collect())
}

/// Parameter Properties' OK: the parameter added to the draft, or the one edited changed (renamed wherever it is named).
fn commit(ed: &mut FamilyEditor, e: &Editing) -> Result<(), String> {
    let name = e.name.trim().to_string();
    if name.is_empty() {
        return Err(t("A parameter needs a name.").to_string());
    }
    if e.is_shared && e.shared.is_none() {
        return Err(t("Pick a parameter of the shared parameters file.").to_string());
    }
    if e.kind == Holds::FamilyType && e.of.is_none() {
        return Err(t("A family type parameter needs the category of the families whose types it picks.").to_string());
    }
    if e.was.as_deref() != Some(name.as_str()) && ed.param_at(&name).is_some() {
        return Err(tf("The family has a parameter named {} already.", &[&name]));
    }
    let group = Some(e.group.clone()).filter(|g| *g != kind_group(e.kind));
    let shared = e.shared.filter(|_| e.is_shared);
    let at = match &e.was {
        None => {
            ed.params.push(ParamText {
                original: Parameter::default(),
                name: name.clone(),
                kind: e.kind,
                instance: e.instance,
                value: String::new(),
                formula: String::new(),
                derived: false,
            });
            ed.params.len() - 1
        }
        Some(was) => {
            if *was != name {
                ed.rename_everywhere(was, &name);
            }
            ed.param_at(&name).ok_or_else(|| tf("the family has no parameter `{}`", &[&name]))?
        }
    };
    let p = &mut ed.params[at];
    if p.kind != e.kind {
        // A value typed for another kind starts again from the new kind's.
        p.value = String::new();
        for (_, set) in &mut ed.types {
            set.remove(&name);
        }
    }
    let p = &mut ed.params[at];
    (p.kind, p.instance) = (e.kind, e.instance);
    p.original.group = group;
    p.original.shared = shared;
    p.original.reporting = e.reporting;
    p.original.of = e.of.filter(|_| e.kind == Holds::FamilyType);
    if e.reporting {
        p.formula.clear();
    }
    ed.types_dialog.selected = Some(name);
    Ok(())
}
