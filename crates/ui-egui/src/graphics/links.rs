//! Visibility/Graphics' Linked Models tab, as Revit's for its links: a row for each file the project links, its instances under
//! it, each with its visibility, Halftone, Underlay and Display Settings; and the dialog those settings open, the host view's or
//! the link's own. It edits the Visibility/Graphics dialog's draft.

use std::collections::BTreeMap;

use bimcraft_core::graphics::{Graphics, IMPORTED, MODEL, Override, SCANS};
use bimcraft_core::link::shown::{By, Display, LinkLook, Links};
use bimcraft_core::model::{Element, Guid, Model};
use bimcraft_i18n::msg;
use egui::{Align, Button, Checkbox, ComboBox, Context, Grid, Id as UiId, Layout, RichText, Role, ScrollArea, Ui, WidgetInfo, vec2};
use serde_json::{Map, Value, json};

use super::{VgDialog, categories, cell_window, merge_patch};
use crate::lang::{t, tf};
use crate::popup::Modal;
use crate::style::pal;

/// What a row of the tab is: a link type, or one link of it.
#[derive(Clone, Debug, PartialEq)]
enum Of {
    Type(String),
    Link(Guid),
}

impl Of {
    /// What `links` says of it.
    fn look(&self, links: &Links) -> LinkLook {
        match self {
            Of::Type(n) => links.types.get(n),
            Of::Link(g) => links.instances.get(g),
        }
        .cloned()
        .unwrap_or_default()
    }

    /// `look` said of it in `links`; nothing, where the look says nothing.
    fn put(&self, links: &mut Links, look: LinkLook) {
        match (self, look.is_empty()) {
            (Of::Type(n), true) => drop(links.types.remove(n)),
            (Of::Type(n), false) => drop(links.types.insert(n.clone(), look)),
            (Of::Link(g), true) => drop(links.instances.remove(g)),
            (Of::Link(g), false) => drop(links.instances.insert(*g, look)),
        }
    }
}

/// The tabs of a link's display settings.
const TABS: [&str; 3] = [msg!("Basics"), msg!("Model Categories"), msg!("Imported Categories")];

/// A link's display settings while their dialog is open: whose they are, whether an instance has its own, and the
/// settings as edited. `table` is the categories' table of the tab shown, a Visibility/Graphics dialog of its own, unseen.
pub(super) struct DisplayEdit {
    of: Of,
    name: String,
    own: bool,
    display: Display,
    tab: usize,
    table: Box<VgDialog>,
}

/// The patch the `graphics` and `template` commands take as `links` to turn `old` into `new`.
pub(crate) fn patch(old: &Links, new: &Links) -> Value {
    let mut out = Map::new();
    let sides = [(json!(old.types), json!(new.types)), (json!(old.instances), json!(new.instances))];
    for (a, b) in sides {
        if let Value::Object(o) = merge_patch(&a, &b) {
            out.extend(o);
        }
    }
    Value::Object(out)
}

/// The project's links by their type, each with its name.
fn instances(m: &Model) -> BTreeMap<&str, Vec<(Guid, &str)>> {
    let mut out: BTreeMap<&str, Vec<(Guid, &str)>> = m.link_types.keys().map(|n| (n.as_str(), Vec::new())).collect();
    for id in m.rare("link") {
        if let Some(Element::Link(l)) = m.elements.get(id)
            && let Some(of) = out.get_mut(l.type_name.as_str())
        {
            of.push((m.guid(id), &l.name));
        }
    }
    out
}

/// The tab: `shown` is what the view's graphics come to, its template's links where that controls them.
pub(super) fn tab(ui: &mut Ui, d: &mut VgDialog, m: &Model, shown: &Graphics, enabled: bool) {
    if m.link_types.is_empty() {
        ui.label(RichText::new(t("The project links no models: Insert > Link Model adds one.")).color(pal().muted));
        return;
    }
    let mut edits: Vec<(Of, LinkLook)> = Vec::new();
    let mut open = None;
    ScrollArea::vertical().max_height(360.0).auto_shrink([false, true]).id_salt("vg-links").show(ui, |ui| {
        Grid::new("vg-links-rows").num_columns(4).striped(true).spacing(vec2(24.0, 6.0)).show(ui, |ui| {
            for head in [msg!("Visibility"), "Halftone", msg!("Underlay"), msg!("Display Settings")] {
                ui.label(RichText::new(t(head)).strong());
            }
            ui.end_row();
            for (name, links) in instances(m) {
                let of = Of::Type(name.to_string());
                let key = format!("link:{name}");
                let look = of.look(&shown.links);
                let unfolded = d.unfolded.contains(&key);
                let fold = (!links.is_empty()).then_some(unfolded);
                if row(ui, &of, name, &look, None, fold, enabled, &mut edits, &mut open) && !d.unfolded.remove(&key) {
                    d.unfolded.insert(key);
                }
                if unfolded {
                    for (g, name) in links {
                        let of = Of::Link(g);
                        row(ui, &of, name, &of.look(&shown.links), Some(&look), None, enabled, &mut edits, &mut open);
                    }
                }
            }
        });
    });
    for (of, look) in edits {
        of.put(&mut d.draft.links, look);
    }
    if let Some((of, name)) = open {
        let look = of.look(&shown.links);
        let mut table = VgDialog::for_template(String::new(), Graphics::default(), 0);
        (table.template, table.view, table.whole) = (d.template.clone(), d.view.clone(), true);
        d.link = Some(DisplayEdit {
            own: matches!(of, Of::Type(_)) || look.display.is_some(),
            // An instance's own start as its type's.
            display: look.display.or_else(|| of_type(m, &of).and_then(|n| Of::Type(n).look(&shown.links).display)).unwrap_or_default(),
            of,
            name,
            tab: 0,
            table: Box::new(table),
        });
    }
}

/// The type of the link `of` is, by name.
fn of_type(m: &Model, of: &Of) -> Option<String> {
    match of {
        Of::Link(g) => m.elements.get(*g).and_then(|e| if let Element::Link(l) = e { Some(l.type_name.clone()) } else { None }),
        Of::Type(_) => None,
    }
}

/// A row: what was ticked goes to `edits`, and the one whose display settings were asked for to `open`. An instance's has its
/// type's look, `under`, which is of it too. Whether its fold arrow was pressed.
#[expect(clippy::too_many_arguments)]
fn row(
    ui: &mut Ui,
    of: &Of,
    name: &str,
    look: &LinkLook,
    under: Option<&LinkLook>,
    fold: Option<bool>,
    enabled: bool,
    edits: &mut Vec<(Of, LinkLook)>,
    open: &mut Option<(Of, String)>,
) -> bool {
    // What its type says is of every instance: ticked there, its box stands so and can't be changed here.
    let said = |f: fn(&LinkLook) -> bool| under.is_some_and(f);
    let mut folded = false;
    ui.horizontal(|ui| {
        match fold {
            Some(unfolded) => {
                let arrow = ui.add(Button::new("").frame(false).min_size(vec2(14.0, 14.0)));
                super::fold_arrow(ui.painter(), arrow.rect.center(), if unfolded { 1.0 } else { 0.0 });
                let what = if unfolded { t("Fold") } else { t("Unfold") };
                arrow.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("{name}: {what}")));
                folded = arrow.clicked();
            }
            None => {
                ui.add_space(if under.is_some() { 38.0 } else { 14.0 });
            }
        }
        let mut visible = !look.hidden && !said(|l| l.hidden);
        if ui.add_enabled(enabled && !said(|l| l.hidden), Checkbox::new(&mut visible, name)).changed() {
            edits.push((of.clone(), LinkLook { hidden: !visible, ..look.clone() }));
        }
    });
    let mut tick = |ui: &mut Ui, what: &str, now: bool, fixed: bool, with: &dyn Fn(bool) -> LinkLook| {
        let mut on = now || fixed;
        let r = ui.add_enabled(enabled && !fixed, Checkbox::without_text(&mut on));
        r.widget_info(|| WidgetInfo::selected(Role::CheckBox, enabled && !fixed, on, format!("{name}: {}", t(what))));
        if r.changed() {
            edits.push((of.clone(), with(on)));
        }
    };
    tick(ui, "Halftone", look.halftone, said(|l| l.halftone), &|on| LinkLook { halftone: on, ..look.clone() });
    tick(ui, "Underlay", look.underlay, said(|l| l.underlay), &|on| LinkLook { underlay: on, ..look.clone() });
    let says = match (&look.display, under) {
        (None, Some(_)) => t(msg!("Not Overridden")),
        (Some(d), _) if d.by == By::Custom => t(msg!("Custom")),
        _ => t(msg!("By Host View")),
    };
    let r = ui.add_enabled(enabled, Button::new(says).min_size(vec2(140.0, 0.0)));
    r.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, format!("{name}: {}", t("Display Settings"))));
    if r.clicked() {
        *open = Some((of.clone(), name.to_string()));
    }
    ui.end_row();
    folded
}

/// What the host view says of the whole categories `mine` picks: what a link's own start as.
fn of_host(shown: &Graphics, mine: fn(&str) -> bool) -> BTreeMap<String, Override> {
    shown.categories.iter().filter(|(c, _)| mine(c)).map(|(c, o)| (c.clone(), o.clone())).collect()
}

/// A drop-down between the host view's and `other`, named `label`: whether `other` was picked, when one was.
fn host_or(ui: &mut Ui, salt: &str, label: &str, other: &str, is_other: bool, enabled: bool) -> Option<bool> {
    let l = ui.label(label);
    let mut picked = None;
    ui.add_enabled_ui(enabled, |ui| {
        let host = t("By Host View");
        let c = ComboBox::from_id_salt(salt).selected_text(if is_other { other } else { host }).width(180.0).show_ui(ui, |ui| {
            for (text, v) in [(host, false), (other, true)] {
                if ui.selectable_label(is_other == v, text).clicked() {
                    picked = Some(v);
                }
            }
        });
        c.response.labelled_by(l.id);
    });
    picked.filter(|v| *v != is_other)
}

/// A link's display settings, over Visibility/Graphics, while they're open.
pub(super) fn window(ctx: &Context, d: &mut VgDialog, m: &Model) {
    let Some(mut e) = d.link.take() else { return };
    let (mut ok, mut cancel) = (false, false);
    let mut shown = d.draft.resolved(m).into_owned();
    shown.split_component();
    let over = e.table.cell.is_some();
    let r = Modal::new(UiId::unique("vg-link-display"), tf("Link Display Settings: {}", &[&e.name]))
        .icon(crate::icons::Icon::Link)
        .width(826.0)
        .min_height(460.0)
        .closable(!over)
        .show(ctx, |ui| {
            crate::popup::body(ui, |ui| {
                if matches!(e.of, Of::Link(_)) {
                    ui.checkbox(&mut e.own, t("Override display settings for this instance"));
                    ui.add_space(4.0);
                }
                ui.horizontal(|ui| {
                    for (i, label) in TABS.iter().enumerate() {
                        if ui.selectable_label(e.tab == i, t(label)).clicked() {
                            e.tab = i;
                        }
                    }
                });
                ui.separator();
                let custom = e.own && e.display.by == By::Custom;
                if e.tab == 0 {
                    for (by, label) in [(By::HostView, t("By Host View")), (By::Custom, t("Custom"))] {
                        if ui.add_enabled(e.own, egui::RadioButton::new(e.display.by == by, label)).clicked() {
                            e.display.by = by;
                        }
                    }
                    ui.add_space(8.0);
                    Grid::new("vg-link-basics").num_columns(2).spacing(vec2(16.0, 6.0)).show(ui, |ui| {
                        let none = t("None");
                        if let Some(v) = host_or(ui, "vg-link-filters", t("View filters:"), none, e.display.no_filters, custom) {
                            e.display.no_filters = v;
                        }
                        ui.end_row();
                    });
                    return;
                }
                let (label, names, mine): (_, Vec<&str>, fn(&str) -> bool) = if e.tab == 1 {
                    (t("Model categories:"), MODEL.iter().chain(&SCANS).copied().collect(), bimcraft_core::link::shown::model_category)
                } else {
                    (t("Imported categories:"), IMPORTED.to_vec(), bimcraft_core::link::shown::imported_category)
                };
                let map = if e.tab == 1 { &mut e.display.model } else { &mut e.display.imported };
                ui.horizontal(|ui| {
                    if let Some(own) = host_or(ui, "vg-link-categories", label, t("Custom"), map.is_some(), custom) {
                        *map = own.then(|| of_host(&shown, mine));
                    }
                });
                ui.add_space(4.0);
                // The table edits a draft of its own: the link's categories, or the host view's to read.
                let now = Graphics { categories: map.clone().unwrap_or_else(|| of_host(&shown, mine)), ..Graphics::default() };
                e.table.tab = if e.tab == 1 { 0 } else { 2 };
                e.table.draft = now.clone();
                categories(ui, &mut e.table, m, &now, &names, custom && map.is_some());
                if let Some(map) = map {
                    *map = std::mem::take(&mut e.table.draft.categories);
                }
            });
            crate::popup::footer(ui, |ui| {
                if over {
                    ui.allocate_space(vec2(ui.available_width(), ui.spacing().interact_size.y));
                    return;
                }
                ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                    cancel = ui.button(t("Cancel")).clicked();
                    ok = ui.add(crate::popup::primary(t("OK"))).clicked();
                });
            });
        });
    // A cell's own dialog, over this one: what it says goes to the categories of the tab it was opened on.
    if over {
        let map = if e.tab == 1 { &mut e.display.model } else { &mut e.display.imported };
        e.table.draft.categories = map.clone().unwrap_or_default();
        cell_window(ctx, &mut e.table, m);
        if let Some(map) = map {
            *map = std::mem::take(&mut e.table.draft.categories);
        }
    }
    if ok {
        let mut look = e.of.look(&d.draft.links);
        // A type's by the host view, with nothing of its own kept, is what it is unsaid.
        let says = e.own && (matches!(e.of, Of::Link(_)) || e.display != Display::default());
        look.display = says.then_some(e.display);
        e.of.put(&mut d.draft.links, look);
    } else if !(cancel || (r.should_close() && !over)) {
        d.link = Some(e);
    }
}
