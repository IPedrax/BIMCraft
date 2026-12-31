//! How the Asset Manager is painted: its three columns, which are the sources and categories, the entries, and the details of
//! the one picked.

use std::path::{Path, PathBuf};

use bimcraft_core::starters::Brings;
use egui::{
    Align2, Checkbox, Color32, ComboBox, Rect, Role, ScrollArea, Sense, TextEdit, TextStyle, TextWrapMode, UiBuilder, Vec2, WidgetInfo,
    WidgetText, pos2,
};

use super::*;
use crate::icons;

/// A row's height, its picture's side on the screen, and the picked entry's of a library, px.
const ROW: f32 = 44.0;
const PICTURE: f32 = 36.0;
const LARGE: f32 = 110.0;

/// How a use reads: `Wall 100234`, `wall type Generic 200, layer 1`, `material Oak`.
fn use_label(u: &Value) -> String {
    let s = |k: &str| u[k].as_str().unwrap_or_default().to_string();
    match u["kind"].as_str().unwrap_or_default() {
        "element" => format!("{} {}", t(&s("category")), u["id"]),
        "type" => {
            let what = s("what");
            if what.is_empty() {
                tf("{} type {}", &[&s("category"), &s("name")])
            } else {
                tf("{} type {}, {}", &[&s("category"), &s("name"), &what])
            }
        }
        "family" => tf("family {}", &[&s("name")]),
        "material" => tf("material {}", &[&s("name")]),
        "fill_type" => tf("fill type {}", &[&s("name")]),
        "line_style" => tf("line style {}", &[&s("name")]),
        "grid_type" => tf("grid type {}", &[&s("name")]),
        // A row of Object Styles, in its words: no new phrase to translate.
        "object_style" => format!("{}: {}", t("Object Styles"), crate::lang::category(&s("category"), true)),
        "view_template" => tf("view template {}", &[&s("name")]),
        "group" => tf("group {}", &[&s("name")]),
        "schedule_style" => tf("schedule style {}", &[&s("name")]),
        "entry" => format!("{} {}", t(&s("entry")), s("name")),
        "project" => tf("the project's {}", &[&s("name")]),
        "phase_override" => tf("phase override {}", &[&s("name")]),
        other => other.to_string(),
    }
}

/// The window's three columns.
pub(super) fn columns(ui: &mut Ui, d: &mut AssetManager, files: &[PathBuf], asked: &mut Asked) {
    ui.allocate_ui_with_layout(vec2(ui.available_width(), LIST), Layout::left_to_right(Align::Min), |ui| {
        ui.allocate_ui_with_layout(vec2(CATEGORIES, LIST), Layout::top_down(Align::Min), |ui| {
            ui.set_min_size(vec2(CATEGORIES, LIST));
            ui.set_max_width(CATEGORIES);
            ui.horizontal(|ui| sources(ui, d, files, asked));
            ui.add_space(4.0);
            ScrollArea::vertical().id_salt("asset-categories").auto_shrink([false, false]).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                categories(ui, d);
            });
        });
        ui.separator();
        let middle = (ui.available_width() - DETAILS - 2.0 * ui.spacing().item_spacing.x - 6.0).max(200.0);
        ui.allocate_ui_with_layout(vec2(middle, LIST), Layout::top_down(Align::Min), |ui| {
            ui.set_min_size(vec2(middle, LIST));
            ui.set_max_width(middle);
            let hint = t("Search every category");
            let r = ui.add(TextEdit::singleline(&mut d.search).hint_text(hint).desired_width(f32::INFINITY));
            r.widget_info(|| WidgetInfo::labeled(Role::TextInput, true, hint));
            ui.add_space(4.0);
            // A category or a letter typed since this frame began shows now, not on the next.
            d.seek();
            let salt = ("asset-entries", &d.category, d.search.is_empty());
            ScrollArea::vertical().id_salt(salt).auto_shrink([false, false]).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                entries(ui, d, &mut asked.add);
            });
        });
        ui.separator();
        ui.allocate_ui_with_layout(vec2(ui.available_width(), LIST), Layout::top_down(Align::Min), |ui| {
            ui.set_min_height(LIST);
            ui.style_mut().wrap_mode = Some(TextWrapMode::Wrap);
            ScrollArea::vertical().id_salt(("asset-details", &d.picked)).auto_shrink([false, false]).show(ui, |ui| details(ui, d));
        });
    });
}

/// The categories, families and types under one heading and what a project draws with under another.
fn categories(ui: &mut Ui, d: &mut AssetManager) {
    let searching = !d.search.trim().is_empty();
    let (mut clicked, mut under) = (None, None);
    for g in &d.groups {
        let graphics = asset_kind(&g.category).is_some();
        if under != Some(graphics) {
            ui.add_space(if under.is_some() { 8.0 } else { 0.0 });
            ui.label(RichText::new(t(if graphics { msg!("Graphics") } else { msg!("Content") })).small().color(pal().muted));
            under = Some(graphics);
        }
        let on = !searching && d.category == g.category;
        let r = category_row(ui, g, searching, on, d.source == Source::Project);
        // Opened on a category further down, the list shows it.
        if on && std::mem::take(&mut d.reveal) {
            r.scroll_to_me(Some(Align::Center));
        }
        if r.clicked() {
            clicked = Some((g.category.clone(), g.found));
        }
    }
    // While searching, a click goes to that category's hits.
    match clicked {
        Some((category, found)) if searching => d.heading = (found > 0).then_some(category),
        Some((category, _)) => d.category = category,
        None => {}
    }
}

/// What the window lists, in a list: this project, BIMCraft's library, the user's files by name, Add Library… and, of a file
/// shown, Remove from List.
fn sources(ui: &mut Ui, d: &AssetManager, files: &[PathBuf], asked: &mut Asked) {
    let label = |p: &Path| p.file_stem().map_or_else(|| p.display().to_string(), |n| n.to_string_lossy().into_owned());
    let shown = match &d.source {
        Source::Project => t("This Project").to_string(),
        Source::Own => "BIMCraft".to_string(),
        Source::File(p) => label(p),
    };
    let named = ui.label(RichText::new(t("Show")).color(pal().muted)).rect.width() + ui.spacing().item_spacing.x;
    let r = ComboBox::from_id_salt("asset-source").selected_text(shown).width(CATEGORIES - named).truncate().show_ui(ui, |ui| {
        if ui.selectable_label(d.source == Source::Project, t("This Project")).clicked() {
            asked.source = Some(Source::Project);
        }
        ui.separator();
        if ui.selectable_label(d.source == Source::Own, "BIMCraft").clicked() {
            asked.source = Some(Source::Own);
        }
        for f in files {
            let source = Source::File(f.clone());
            if ui.selectable_label(d.source == source, label(f)).on_hover_text(f.display().to_string()).clicked() {
                asked.source = Some(source);
            }
        }
        ui.separator();
        asked.more = ui.selectable_label(false, t("Add Library…")).clicked();
        if matches!(d.source, Source::File(_)) {
            let tip = t("Take this library off the list; its file stays");
            asked.forget = ui.selectable_label(false, t("Remove from List")).on_hover_text(tip).clicked();
        }
    });
    r.response.widget_info(|| WidgetInfo::labeled(Role::ComboBox, true, t("Source")));
    r.response.on_hover_ui(|ui| {
        // The whole of a file's name, which the list may cut short.
        if let Source::File(p) = &d.source {
            ui.label(RichText::new(p.display().to_string()).strong());
        }
        ui.label(t("What is listed: this project's own, or what BIMCraft or a project or template of yours has to bring in"));
    });
}

/// What the picked entry is and, of this project, where it is used; of a library, what comes in with it.
fn details(ui: &mut Ui, d: &AssetManager) {
    let of_project = d.of_this_project();
    let at = d.picked.as_ref().and_then(|k| d.items.iter().position(|i| i.category == k.0 && i.name == k.1));
    let (Some(at), Some(held)) = (at, &d.held) else {
        let none = if of_project { msg!("Pick an asset to see where it's used.") } else { msg!("Pick one to see what comes in with it.") };
        ui.label(RichText::new(t(none)).color(pal().muted));
        return;
    };
    let Some(i) = d.items.get(at) else { return };
    let muted = |text: &str| RichText::new(text).color(pal().muted);
    if !of_project {
        let (rect, _) = ui.allocate_exact_size(Vec2::splat(LARGE), Sense::hover());
        paint_picture(ui, i, held, d.pictures.get(&key(i)).and_then(Option::as_ref), rect);
    }
    ui.label(RichText::new(d.label(at)).strong());
    if let Some(row) = d.uses.get(at) {
        if let Some([w, h]) = row["size"].as_array().map(Vec::as_slice) {
            ui.label(tf("{} × {} px", &[&w.to_string(), &h.to_string()]));
        }
        if let Some(g) = row["guid"].as_str() {
            ui.label(muted(&format!("GUID {g}")).small());
        }
    }
    if !i.types.is_empty() {
        ui.add_space(6.0);
        ui.label(muted(t("Types")));
        for (name, _) in &i.types {
            ui.label(name);
        }
    }
    ui.add_space(6.0);
    if let Some(row) = d.uses.get(at) {
        ui.label(muted(t("Used by")));
        let by = row["used_by"].as_array().map_or(&[][..], Vec::as_slice);
        if by.is_empty() {
            ui.label(muted(t("Nothing in the project uses it.")));
        }
        for u in by {
            ui.label(use_label(u));
        }
    } else if let Some(Brings { with, uses }) = d.brings.as_ref().filter(|_| !d.here(i)) {
        if !with.is_empty() {
            ui.label(muted(t("Also adds")));
            for (_, name) in with {
                ui.label(name);
            }
        }
        for (_, name) in uses {
            ui.add_space(6.0);
            ui.label(muted(&tf("Uses this project's {}, which differs from the library's.", &[name])));
        }
    }
}

/// `text` cut short to `width`, painted from `at` rightwards (or leftwards with `right`) and centred on it; the width it took.
fn line(ui: &Ui, text: RichText, at: egui::Pos2, width: f32, right: bool, ink: Color32) -> f32 {
    let g = WidgetText::from(text).into_galley(ui, Some(TextWrapMode::Truncate), width.max(8.0), TextStyle::Body);
    let size = g.size();
    let align = if right { Align2::RIGHT_CENTER } else { Align2::LEFT_CENTER };
    ui.painter().galley(align.anchor_size(at, size).min, g, ink);
    size.x
}

/// A row's ground: the accent of what is picked, or the light of what the pointer is over.
fn ground(ui: &Ui, rect: Rect, on: bool, hovered: bool) {
    let fill = if on {
        pal().accent.gamma_multiply(0.18)
    } else if hovered {
        pal().hover_fill
    } else {
        return;
    };
    ui.painter().rect_filled(rect, 3.0, fill);
}

/// A category at the left: its name, and in weak ink how many entries it has, or while `searching` how many are found. One with
/// nothing to add, or nothing found, is in weak ink whole.
fn category_row(ui: &mut Ui, g: &Group, searching: bool, on: bool, of_project: bool) -> egui::Response {
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::click());
    let n = if searching { g.found } else { g.all };
    r.widget_info(|| WidgetInfo::selected(Role::Button, true, on, format!("{} {n}", g.label)));
    if !ui.is_rect_visible(rect) {
        return r;
    }
    ground(ui, rect, on, r.hovered());
    let count = line(ui, RichText::new(n.to_string()), pos2(rect.right() - 8.0, rect.center().y), 40.0, true, pal().muted);
    let room = rect.width() - count - 24.0;
    let live = if searching {
        g.found > 0
    } else if of_project {
        g.all > 0
    } else {
        g.missing > 0
    };
    line(ui, RichText::new(&g.label), pos2(rect.left() + 8.0, rect.center().y), room, false, if live { pal().text } else { pal().muted });
    if searching || of_project {
        return r;
    }
    r.on_hover_ui(|ui| {
        ui.label(match g.missing {
            0 => t("The project has all of these").to_string(),
            n => tf("{} of {} not in the project", &[&n.to_string(), &g.all.to_string()]),
        });
    })
}

/// The entries shown, under their categories' names when something is searched for.
fn entries(ui: &mut Ui, d: &mut AssetManager, add: &mut Option<BTreeSet<Key>>) {
    if d.reading.is_some() && d.items.is_empty() {
        ui.label(RichText::new(t("Reading the library…")).color(pal().muted));
        return;
    }
    let Some(held) = &d.held else { return };
    let searching = !d.search.trim().is_empty();
    let of_project = d.of_this_project();
    let (mut toggled, mut picked, mut under) = (None, None, None);
    let mut heading = d.heading.take();
    if d.shown.is_empty() {
        let none = match (searching, d.of_this_project()) {
            (true, _) => msg!("Nothing here has that name."),
            (_, true) => msg!("The project has none."),
            _ => msg!("The library has nothing to add."),
        };
        ui.label(RichText::new(t(none)).color(pal().muted));
    }
    for at in &d.shown {
        let (Some(i), Some(beneath)) = (d.items.get(*at), d.under.get(*at)) else { continue };
        if searching && under != Some(&i.category) {
            ui.add_space(if under.is_some() { 8.0 } else { 0.0 });
            let r = ui.label(RichText::new(category_label(&i.category)).color(pal().muted));
            if heading.take_if(|c| *c == i.category).is_some() {
                r.scroll_to_me(Some(Align::Min));
            }
            under = Some(&i.category);
        }
        let k = key(i);
        let on = d.chosen.contains(&k);
        let row = Row {
            i,
            held,
            label: d.label(*at),
            under: beneath,
            beside: d.beside.get(&k).map(String::as_str),
            uses: d.uses.get(*at).and_then(|u| u["uses"].as_u64()),
            on,
            picked: d.picked.as_ref() == Some(&k),
        };
        let (r, ticked) = entry(ui, &row, d.pictures.get(&k).and_then(Option::as_ref));
        if r.clicked() || ticked {
            picked = Some(k.clone());
        }
        if ticked {
            toggled = Some(k);
        } else if !of_project && !d.here(i) {
            if r.double_clicked() {
                *add = Some(BTreeSet::from([k]));
            } else if r.clicked() {
                toggled = Some(k);
            }
        }
    }
    if let Some(k) = toggled
        && !d.chosen.remove(&k)
    {
        d.chosen.insert(k);
    }
    if let Some(k) = picked {
        d.pick(k);
    }
}

/// An entry as its row shows it: what it is called and what is said under that, its name here where it came in beside the
/// project's own, how often this project uses it (none for a library's), whether it is ticked, and whether its details are shown.
struct Row<'a> {
    i: &'a Item,
    held: &'a Held,
    label: &'a str,
    under: &'a str,
    beside: Option<&'a str>,
    uses: Option<u64>,
    on: bool,
    picked: bool,
}

/// An entry's row: its tick box where it can be ticked, its picture, its name over its types or its size, and what the project
/// has of it or how often it uses it: the row's answer, and whether the box itself was clicked.
fn entry(ui: &mut Ui, row: &Row<'_>, picture: Option<&(TextureHandle, On)>) -> (egui::Response, bool) {
    let Row { i, held, label, under, beside, uses, on, picked } = *row;
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::click());
    // Of this project what a .bima holds can be ticked, of a library what the project lacks.
    let offered = if uses.is_some() { asset_kind(&i.category).is_some() } else { i.have != Have::Same && beside.is_none() };
    r.widget_info(|| WidgetInfo::selected(Role::Button, true, on || picked, label));
    if !ui.is_rect_visible(rect) {
        return (r, false);
    }
    ground(ui, rect, on || picked, r.hovered());
    let y = rect.center().y;
    let mut ticked = false;
    if offered {
        let at = Rect::from_center_size(pos2(rect.left() + 16.0, y), Vec2::splat(18.0));
        let mut on = on;
        let mut child = ui.new_child(UiBuilder::new().max_rect(at).id_salt(("tick", &i.category, &i.name)));
        let tick = child.add(Checkbox::without_text(&mut on));
        tick.widget_info(|| WidgetInfo::selected(Role::CheckBox, true, on, tf("Choose {}", &[label])));
        ticked = tick.clicked();
    }
    let square = Rect::from_center_size(pos2(rect.left() + 34.0 + PICTURE / 2.0, y), Vec2::splat(PICTURE));
    paint_picture(ui, i, held, picture, square);

    let (state, tip) = match i.have {
        _ if uses == Some(0) => (t("unused").to_string(), ""),
        _ if uses.is_some() => (tf("used {}×", &[&uses.unwrap_or_default().to_string()]), ""),
        _ if beside.is_some() => (tf("In project as {}", &[beside.unwrap_or_default()]), ""),
        Have::No => (String::new(), ""),
        Have::Same => (t("In project").to_string(), ""),
        Have::Partly => {
            let n = i.types.iter().filter(|(_, have)| !have).count();
            (tf("{} types not in project", &[&n.to_string()]), msg!("Adding it brings in the types the project's family lacks"))
        }
        Have::Differs | Have::Other => (
            t("Different in project").to_string(),
            msg!("The project has its own of this name, and keeps it: adding brings this one in beside it, under another name"),
        ),
    };
    let taken = if state.is_empty() { 0.0 } else { line(ui, RichText::new(state), pos2(rect.right() - 10.0, y), 170.0, true, pal().muted) };
    let left = square.right() + 10.0;
    let room = rect.right() - 20.0 - taken - left;
    let ink = if offered || uses.is_some() { pal().text } else { pal().muted };
    if under.is_empty() {
        line(ui, RichText::new(label), pos2(left, y), room, false, ink);
    } else {
        line(ui, RichText::new(label), pos2(left, y - 9.0), room, false, ink);
        line(ui, RichText::new(under).small(), pos2(left, y + 9.0), room, false, pal().muted);
    }
    // The whole of what the row may cut short, and what adding does.
    let r = r.on_hover_ui(|ui| {
        ui.label(RichText::new(label).strong());
        for text in [under, if tip.is_empty() { "" } else { t(tip) }].into_iter().filter(|s| !s.is_empty()) {
            ui.label(text);
        }
    });
    (r, ticked)
}

/// What is said under each entry's name: a family's types, or how thick a wall, floor, roof or ceiling type is.
pub(super) fn beneath(items: &[Item], held: &Held, m: &Model) -> Vec<String> {
    let thick: HashMap<(&str, &str), f64> = held.library.model.layered_types().map(|(c, name, mm, _)| ((c, name), mm)).collect();
    items
        .iter()
        .map(|i| match &i.kind {
            Kind::Family => i.types.iter().map(|(t, _)| t.as_str()).collect::<Vec<_>>().join(", "),
            Kind::Type(c) => thick.get(&(c.as_str(), i.name.as_str())).map_or_else(String::new, |mm| m.units.length(*mm)),
            _ => String::new(),
        })
        .collect()
}

/// An entry's picture in `at`: what was drawn of it, its colour, its pattern or its line, or else its category's icon.
fn paint_picture(ui: &Ui, i: &Item, held: &Held, picture: Option<&(TextureHandle, On)>, at: Rect) {
    let p = ui.painter();
    let m = &held.library.model;
    let edge = || p.rect_stroke(at, 2.0, (1.0, pal().border), egui::StrokeKind::Inside);
    match &i.kind {
        Kind::LineStyle | Kind::LinePattern => {
            crate::linestyles::paint_named(ui, m, &i.name, i.kind == Kind::LinePattern, at);
            return;
        }
        Kind::FillPattern => {
            crate::fillpatterns::paint_pattern(ui, at, m.fill_patterns.get(&i.name), pal().text);
            edge();
            return;
        }
        Kind::FilledRegionType => {
            let layers = m.region_types.get(&i.name).map(|x| [(&x.background, x.background_color), (&x.foreground, x.foreground_color)]);
            p.rect_filled(at, 2.0, Color32::WHITE);
            for (pattern, [r, g, b]) in layers.into_iter().flatten() {
                let pattern = pattern.as_ref().and_then(|n| m.fill_patterns.get(n));
                crate::fillpatterns::paint_pattern(ui, at, pattern, Color32::from_rgb(r, g, b));
            }
            edge();
            return;
        }
        _ => {}
    }
    let colour = if i.kind == Kind::Material { m.materials.get(&i.name).map(|x| x.color) } else { None };
    match (picture, colour) {
        (Some((texture, on)), _) => {
            // A thing stands on what the 3D view's ground is; a sheet is white, and has its own edge.
            if *on == On::Canvas {
                p.rect_filled(at, 2.0, crate::canvas::color(bimcraft_core::render::PAPER));
            }
            let tint = if *on == On::Ink { pal().text } else { Color32::WHITE };
            p.image(texture.id(), at, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), tint);
            if *on != On::Canvas && i.kind != Kind::Material {
                return;
            }
        }
        (None, Some([r, g, b])) => {
            p.rect_filled(at, 2.0, Color32::from_rgb(r, g, b));
        }
        (None, None) => {
            let icon = match i.kind {
                Kind::Family => Icon::Component,
                Kind::Type(_) => crate::properties::icon(&i.category),
                Kind::Picture => Icon::Image,
                _ => Icon::Materials,
            };
            icons::paint(p, icon, at.shrink(at.width() / 6.0), pal().muted);
            return;
        }
    }
    edge();
}
