//! Manage > Object Styles, as Revit's dialog: the pen each model category draws its lines in, in projection and where a view
//! cuts it, and the colour and line pattern of its lines, edited as a draft and applied as one `object_styles` command (OK
//! and Apply), or dropped (Cancel). The subcategories the project's families brought are rows under their categories.
//!
//! Opened from a family document, its family's own subcategories are rows too, which change the family, not the project: a
//! name, the pens, colour and pattern each starts with in a project that hasn't got it; New adds one and Delete takes one away
//! (a symbol drawn in it goes back to its category), as drafting tools' family Object Styles do.
//!
//! A row's line pattern is picked by name, as a line style's: a project's row among the project's line patterns, a family's
//! own among the family's (its template's), Solid first.

use crate::popup::Modal;

use std::collections::BTreeMap;

use bimcraft_core::graphics::{CURTAIN_PARTS, MODEL};
use bimcraft_core::model::Model;
use bimcraft_core::pen::{MAX_PEN, Pen};
use bimcraft_core::styles::ObjectStyle;
use bimcraft_core::subcategory::FamilySubcategory;
use bimcraft_i18n::msg;
use egui::{Align, ComboBox, Context, Grid, Id as UiId, Label, Layout, RichText, Role, ScrollArea, TextEdit, Ui, WidgetInfo, vec2};
use serde_json::{Value, json};

use crate::BimApp;
use crate::editor::tabs::DocId;
use crate::graphics::pen_name;
use crate::lang::{category, t};

/// What the family's own rows say they are (FE-19 and #472).
pub(crate) const FAMILY_NOTE: &str =
    msg!("Rows with Delete are this family's own subcategories: they change the family, and are added to the project's when it is loaded.");

/// A subcategory of the family document's own, as edited: the name it had when the dialog opened (none: new), and it now.
pub(crate) struct OwnRow {
    pub(crate) was: Option<String>,
    pub(crate) sub: FamilySubcategory,
}

/// The Object Styles dialog: every model category's pens as edited and not yet applied.
pub(crate) struct ObjectStylesDialog {
    draft: BTreeMap<String, ObjectStyle>,
    /// What each row of a subcategory a family brought is called (Lighting Fixtures > Lens), by its key.
    names: BTreeMap<String, String>,
    /// The line patterns a project's row picks among, and a family's own row (the family's), by name.
    patterns: Vec<String>,
    own_patterns: Vec<String>,
    /// Opened from a family document (FE-19): its category, whose rows come first, and the note that the project changes.
    family: Option<&'static str>,
    /// The project follows a built-in standard, whose object styles are read-only here.
    locked: bool,
    /// That document, and its own subcategories as edited, with the name typed for a new one.
    pub(crate) doc: Option<DocId>,
    pub(crate) own: Vec<OwnRow>,
    pub(crate) new_name: String,
}

impl ObjectStylesDialog {
    /// Open on the project's object styles.
    pub(crate) fn new(m: &Model) -> ObjectStylesDialog {
        // Every model category, the subcategories that have rows of their own (Doors > Opening), a curtain wall's parts, and
        // the subcategories the project's families brought.
        let mut names = BTreeMap::new();
        let mut keys: Vec<String> =
            MODEL.iter().copied().chain(bimcraft_core::styles::model_subs()).chain(CURTAIN_PARTS).map(str::to_string).collect();
        for s in &m.subcategories {
            let key = s.key();
            names.insert(key.clone(), format!("{} > {}", category(&s.category, true), s.name));
            keys.push(key);
        }
        ObjectStylesDialog {
            draft: keys
                .into_iter()
                .map(|c| {
                    let style = m.object_style(&c);
                    (c, style)
                })
                .collect(),
            names,
            patterns: m.line_patterns.keys().cloned().collect(),
            own_patterns: Vec::new(),
            family: None,
            locked: m.standard_locked(),
            doc: None,
            own: Vec::new(),
            new_name: String::new(),
        }
    }

    /// Open from family document `doc` of category `category` (its graphics category's key): its rows first, its own
    /// subcategories `own` among them, picking among its line patterns `patterns`.
    pub(crate) fn for_family(
        m: &Model,
        category: &'static str,
        doc: Option<DocId>,
        own: &[FamilySubcategory],
        patterns: &BTreeMap<String, bimcraft_core::lines::LinePattern>,
    ) -> ObjectStylesDialog {
        let project_styles = ObjectStylesDialog { family: Some(category), ..ObjectStylesDialog::new(m) };
        if !bimcraft_core::subcategory::supports(category) {
            return project_styles;
        }
        let own = own.iter().map(|s| OwnRow { was: Some(s.name.clone()), sub: s.clone() }).collect();
        let own_patterns = patterns.keys().filter(|n| bimcraft_core::subcategory::pattern_name_ok(n).is_ok()).cloned().collect();
        ObjectStylesDialog { doc, own, own_patterns, ..project_styles }
    }

    /// Whether `name` would be a new subcategory of the family's: not blank, and no other's in any case, own or built in.
    fn may_add(&self, name: &str) -> bool {
        let name = name.trim();
        let Some(cat) = self.family else { return false };
        !name.is_empty()
            && name.chars().count() <= bimcraft_core::subcategory::MAX_NAME
            && self.own.len() < bimcraft_core::subcategory::MAX_FAMILY
            && !self.own.iter().any(|o| o.sub.name.trim().eq_ignore_ascii_case(name))
            && !bimcraft_core::graphics::subcategories(cat).any(|s| s.name.eq_ignore_ascii_case(name))
    }
}

/// What a row is called: its category's name, a subcategory's under its category's (Doors > Opening), so it sorts beside it.
fn row_name(d: &ObjectStylesDialog, key: &str) -> String {
    if let Some(n) = d.names.get(key) {
        return n.clone();
    }
    match bimcraft_core::graphics::sub(key) {
        Some(s) => format!("{} > {}", category(s.parent, true), t(s.name)),
        None => category(key, true),
    }
}

/// A drop-down of the pens, named `name` for screen readers.
fn pen_field(ui: &mut Ui, pen: &mut Pen, name: String, width: f32) {
    let c = ComboBox::from_id_salt(&name).selected_text(pen_name(*pen)).width(width).show_ui(ui, |ui| {
        for each in (0..=MAX_PEN).map(Pen) {
            ui.selectable_value(pen, each, pen_name(each));
        }
    });
    c.response.widget_info(|| WidgetInfo::labeled(Role::ComboBox, true, name.clone()));
}

/// A colour button for a style's colour (none: black, the ink), named `name`; black picked is the ink again.
fn colour_field(ui: &mut Ui, colour: &mut Option<[u8; 3]>, name: String) {
    let mut c = colour.unwrap_or([0, 0, 0]);
    let r = crate::colour::srgb(ui, &mut c);
    r.widget_info(|| WidgetInfo::labeled(Role::ColorWell, true, name.clone()));
    if r.changed() {
        *colour = (c != [0, 0, 0]).then_some(c);
    }
}

/// A drop-down of the line patterns a style takes by name, `patterns`, with Solid (none) first, named `name`. One it names
/// that isn't among them (gone from the project meanwhile) is shown as it is, and kept until another is picked.
fn pattern_field(ui: &mut Ui, pattern: &mut Option<String>, patterns: &[String], name: String, width: f32) {
    let solid = t(bimcraft_core::lines::SOLID);
    let shown = pattern.clone().unwrap_or_else(|| solid.to_string());
    let c = ComboBox::from_id_salt(&name).selected_text(shown).width(width).truncate().show_ui(ui, |ui| {
        ui.selectable_value(pattern, None, solid);
        for each in patterns {
            ui.selectable_value(pattern, Some(each.clone()), each);
        }
    });
    c.response.widget_info(|| WidgetInfo::labeled(Role::ComboBox, true, name.clone()));
}

/// The room the colour button's column and the Delete button's are left.
const COLOUR_W: f32 = 64.0;
const DELETE_W: f32 = 72.0;

/// The columns that take the dialog's width: the names, and each of the three drop-downs.
#[derive(Clone, Copy)]
struct Widths {
    names: f32,
    fields: f32,
}

/// A row's name in its column `width` wide: one longer than it is cut, and read whole in its tooltip.
fn name_cell(ui: &mut Ui, name: &str, width: f32) {
    let size = vec2(width, ui.spacing().interact_size.y);
    ui.allocate_ui_with_layout(size, Layout::left_to_right(Align::Center), |ui| {
        ui.set_width(width);
        ui.add(Label::new(name).truncate());
    });
}

/// One row of the grid: a project's style, or a family's own subcategory (its name typed, Delete at its end).
enum Row<'a> {
    Project(&'a mut ObjectStyle),
    Own(usize, ObjectStyle),
}

impl BimApp {
    /// The Object Styles dialog, while it's open.
    pub(crate) fn object_styles_window(&mut self, ctx: &Context) {
        let Some(mut d) = self.object_styles_dialog.take() else { return };
        let (mut ok, mut apply, mut cancel, mut duplicate) = (false, false, false, false);
        let width = if d.family.is_some() { 820.0 } else { 760.0 };
        let r = Modal::new(UiId::unique("object-styles"), t("Object Styles"))
            .icon(crate::icons::Icon::ObjectStyles)
            .width(width)
            .show(ctx, |ui| {
            crate::popup::body(ui, |ui| {
                ui.add_space(6.0);
                ui.label(t(
                    "The pen each category draws its lines in, seen and cut, in every plan and section. A view's Visibility/Graphics overrides them.",
                ));
                if d.locked {
                    ui.add_space(4.0);
                    ui.label(RichText::new(t("Built-in — read-only")).strong());
                    ui.label(t("The project follows a built-in standard: make your own copy to change its object styles."));
                }
                if d.family.is_some() {
                    ui.add_space(4.0);
                    ui.label(RichText::new(t(super::editor::PROJECT_NOTE_STYLES)).strong());
                }
                if d.doc.is_some() {
                    ui.label(t(FAMILY_NOTE));
                }
                ui.add_space(4.0);
                let mut delete = None;
                ScrollArea::vertical().auto_shrink([false, true]).max_height(520.0).show(ui, |ui| {
                    // The table takes the dialog's whole width: the colour and the button at the end keep their own size, the
                    // names a share of the rest and the three drop-downs what is left.
                    let room = ui.available_width() - 5.0 * ui.spacing().item_spacing.x - COLOUR_W - DELETE_W;
                    let wide = Widths { names: (room * 0.4).floor(), fields: ((room * 0.6) / 3.0).floor() };
                    Grid::new("object-styles").striped(true).num_columns(6).show(ui, |ui| {
                        for head in ["Category", "Projection", "Cut", "Colour", "Line Pattern"] {
                            ui.label(RichText::new(t(head)).strong());
                        }
                        ui.label("");
                        ui.end_row();
                        rows(ui, &mut d, &mut delete, wide);
                    });
                });
                if let Some(i) = delete {
                    d.own.remove(i);
                }
                if d.doc.is_some() {
                    // A new subcategory of the family's, by the name typed.
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        let r = ui.add(TextEdit::singleline(&mut d.new_name).hint_text(t("Name")).desired_width(220.0));
                        r.widget_info(|| WidgetInfo::labeled(Role::TextInput, true, t("Name")));
                        let may = d.may_add(&d.new_name);
                        if ui.add_enabled(may, egui::Button::new(t("New"))).clicked() {
                            let name = std::mem::take(&mut d.new_name).trim().to_string();
                            d.own.push(OwnRow { was: None, sub: FamilySubcategory { name, ..FamilySubcategory::default() } });
                        }
                    });
                }
            });
            crate::popup::footer(ui, |ui| {
                ui.horizontal(|ui| {
                    if !d.locked
                        && ui.button(t("Reset")).on_hover_text(t("Back to the pens a project starts with")).clicked()
                    {
                        for (c, s) in &mut d.draft {
                            // As a project starts: a subcategory as its category does, a curtain wall's part with its own.
                            *s = bimcraft_core::styles::inherited(&BTreeMap::new(), c);
                        }
                    }
                    ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                        // Under a built-in standard only a family's own rows change: OK and Apply are theirs.
                        if d.locked && d.family.is_none() {
                            cancel = ui.button(t("Cancel")).clicked();
                            duplicate = ui.button(t("Duplicate…")).clicked();
                        } else {
                        apply = ui.button(t("Apply")).clicked();
                        cancel = ui.button(t("Cancel")).clicked();
                            ok = ui.add(crate::popup::primary(t("OK"))).clicked();
                        }
                    });
                });
            });
        });
        if duplicate {
            let p = crate::standards::duplicate_params(&self.session.model);
            if self.run("custom_standard", p).is_some() {
                self.object_styles_dialog = Some(ObjectStylesDialog::new(&self.session.model));
            }
            return;
        }
        // What changed, as one command: every category whose pens aren't the project's now. A refusal keeps the dialog
        // open to fix it.
        let mut failed = false;
        if ok || apply {
            let m = &self.session.model;
            let changed: serde_json::Map<String, Value> = (d.draft.iter())
                .filter(|(c, s)| m.object_style(c) != **s)
                .map(|(c, s)| (c.clone(), json!({"projection": s.projection, "cut": s.cut, "color": s.color, "pattern": s.pattern})))
                .collect();
            if !changed.is_empty() {
                failed = self.run("object_styles", json!({"categories": changed})).is_none();
            }
            // The family's own, into its document's draft: a step of the family's history.
            if let Some(doc) = d.doc
                && let Some(mut ed) = self.take_family_of(doc)
            {
                ed.set_subcategories(&d.own);
                self.put_family_of(doc, ed);
                for o in &mut d.own {
                    o.was = Some(o.sub.name.clone());
                }
            }
        }
        if failed || !(ok || cancel || r.should_close()) {
            self.object_styles_dialog = Some(d);
        } else if self.vg_dialog.is_some() {
            // Visibility/Graphics, which opened it, comes back on the next frame.
            ctx.request_repaint();
        }
    }
}

/// The rows: a family's category, its subcategories and its own first (FE-19), the rest by name. A project's row of a
/// subcategory the family defines too isn't shown beside the family's own: the family's changes the family.
fn rows(ui: &mut Ui, d: &mut ObjectStylesDialog, delete: &mut Option<usize>, wide: Widths) {
    let (family, locked) = (d.family, d.locked);
    let theirs = |c: &str| family.is_some_and(|f| c == f || bimcraft_core::graphics::parent_of(c) == Some(f));
    let own_keys: Vec<String> =
        family.map(|f| d.own.iter().map(|o| bimcraft_core::subcategory::key(f, &o.sub.name)).collect()).unwrap_or_default();
    let names: Vec<String> = d.draft.keys().map(|c| row_name(d, c)).collect();
    let base = family.map(|f| d.draft.get(f).cloned().unwrap_or_else(|| bimcraft_core::styles::inherited(&BTreeMap::new(), f)));
    let (patterns, own_patterns) = (d.patterns.clone(), d.own_patterns.clone());
    let mut all: Vec<(bool, String, Row)> = d
        .draft
        .iter_mut()
        .zip(names)
        .filter(|((c, _), _)| !own_keys.iter().any(|k| k == *c))
        .map(|((c, s), n)| (!theirs(c), n, Row::Project(s)))
        .collect();
    if let (Some(f), Some(base)) = (family, base) {
        for (i, o) in d.own.iter().enumerate() {
            all.push((false, format!("{} > {}", category(f, true), o.sub.name), Row::Own(i, o.sub.style(base.clone()))));
        }
    }
    all.sort_by(|a, b| (a.0, &a.1).cmp(&(b.0, &b.1)));
    for (_, name, row) in all {
        match row {
            Row::Project(style) => {
                name_cell(ui, &name, wide.names);
                ui.add_enabled_ui(!locked, |ui| pen_field(ui, &mut style.projection, format!("{name}: {}", t("Projection")), wide.fields));
                ui.add_enabled_ui(!locked, |ui| pen_field(ui, &mut style.cut, format!("{name}: {}", t("Cut")), wide.fields));
                ui.add_enabled_ui(!locked, |ui| colour_field(ui, &mut style.color, format!("{name}: {}", t("Colour"))));
                ui.add_enabled_ui(!locked, |ui| {
                    pattern_field(ui, &mut style.pattern, &patterns, format!("{name}: {}", t("Line Pattern")), wide.fields)
                });
                ui.label("");
            }
            Row::Own(i, mut style) => {
                let Some(o) = d.own.get_mut(i) else { continue };
                let parent = name.rsplit_once(" > ").map_or(String::new(), |(p, _)| p.to_string());
                ui.horizontal(|ui| {
                    ui.label(RichText::new(format!("{parent} >")).strong());
                    let r = ui.add(TextEdit::singleline(&mut o.sub.name).desired_width(140.0).font(egui::TextStyle::Body));
                    r.widget_info(|| WidgetInfo::labeled(Role::TextInput, true, format!("{name}: {}", t("Name"))));
                });
                let was = style.clone();
                pen_field(ui, &mut style.projection, format!("{name}: {}", t("Projection")), wide.fields);
                pen_field(ui, &mut style.cut, format!("{name}: {}", t("Cut")), wide.fields);
                colour_field(ui, &mut style.color, format!("{name}: {}", t("Colour")));
                pattern_field(ui, &mut style.pattern, &own_patterns, format!("{name}: {}", t("Line Pattern")), wide.fields);
                if style.projection != was.projection {
                    o.sub.projection = Some(style.projection);
                }
                if style.cut != was.cut {
                    o.sub.cut = Some(style.cut);
                }
                (o.sub.color, o.sub.pattern) = (style.color, style.pattern);
                if ui.button(t("Delete")).on_hover_text(format!("{name}: {}", t("Delete"))).clicked() {
                    *delete = Some(i);
                }
            }
        }
        ui.end_row();
    }
}
