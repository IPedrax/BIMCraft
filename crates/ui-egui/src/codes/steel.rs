//! The Building Codes window's Steel Sections: the region whose standard sections columns and beams are picked from, and the
//! sections the project names itself, a row each, the one picked drawn to scale beside them. Both are rules of the structural
//! code's `steel` section, changed here as any other rule is.

use bimcraft_core::codes::Resolved;
use bimcraft_core::model::Model;
use bimcraft_core::profiles::Shape;
use bimcraft_core::steel_library::{self, MAX_OWN, OwnSection};
use bimcraft_core::units::Units;
use bimcraft_i18n::msg;
use egui::{ComboBox, DragValue, Grid, RichText, Role, Sense, TextEdit, Ui, WidgetInfo, vec2};
use serde_json::{Map, Value, json};

use super::{OUTSIDE, changed, from_said, length};
use crate::lang::{t, tf};
use crate::style::pal;

const LISTS: &str = "lists";
const SECTIONS: &str = "sections";

/// How large the section picked is drawn.
const DRAWN: f32 = 190.0;

/// The shapes a section may have, as they are listed.
const SHAPES: [(Shape, &str); 6] = [
    (Shape::I, msg!("I or H Section")),
    (Shape::U, msg!("Channel")),
    (Shape::L, msg!("Angle")),
    (Shape::T, msg!("T Section")),
    (Shape::Rhs, msg!("Rectangular Tube")),
    (Shape::Chs, msg!("Circular Tube")),
];

/// A section's lengths, by the name each has in the rule and in the heading, and the shapes that have it.
const SIZES: [(&str, &str); 6] = [
    ("depth", msg!("Depth")),
    ("width", msg!("Width")),
    ("web", msg!("Web Thickness")),
    ("flange", msg!("Flange Thickness")),
    ("thickness", msg!("Wall Thickness")),
    ("radius", msg!("Radius")),
];

fn has(shape: Shape, size: &str) -> bool {
    match size {
        "depth" => shape != Shape::Chs,
        "web" | "flange" => matches!(shape, Shape::I | Shape::U | Shape::T),
        "thickness" => matches!(shape, Shape::L | Shape::Rhs | Shape::Chs),
        "radius" => shape != Shape::Chs,
        _ => true,
    }
}

/// A section of `shape` about `depth` deep whose plates fit, to start from.
fn plain(name: String, shape: Shape) -> OwnSection {
    let (width, depth) = match shape {
        Shape::I => (150.0, 300.0),
        Shape::U => (100.0, 300.0),
        Shape::L | Shape::Rhs => (100.0, 100.0),
        Shape::T => (150.0, 150.0),
        _ => (168.3, 168.3),
    };
    let on = |size: &str, x: f64| if has(shape, size) { x } else { 0.0 };
    OwnSection {
        name,
        shape,
        width,
        depth,
        web: on("web", 8.0),
        flange: on("flange", 12.0),
        thickness: on("thickness", 8.0),
        radius: 0.0,
        slope: 0.0,
    }
}

/// The lists a code's rule names: none, every one.
fn named(rule: Option<&Value>) -> Vec<&'static steel_library::List> {
    let keys: Vec<&str> = rule.and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).collect();
    steel_library::lists().iter().filter(|l| keys.is_empty() || keys.iter().any(|k| l.key.eq_ignore_ascii_case(k))).collect()
}

fn regions(rule: Option<&Value>) -> String {
    let named = named(rule);
    if named.len() == steel_library::lists().len() {
        return t(msg!("All Regions")).to_string();
    }
    named.iter().map(|l| t(l.region)).collect::<Vec<_>>().join(", ")
}

/// Rule `key`: where it is from, or, changed in this project, the way back to the code's.
fn from(ui: &mut Ui, rules: &mut Map<String, Value>, layered: &Resolved, key: &str) {
    let code = layered.value.get(key).cloned();
    let moved = match (rules.get(key), &code) {
        (Some(now), Some(code)) => changed(now, code),
        (Some(_), None) => true,
        _ => false,
    };
    if !moved {
        ui.label(RichText::new(from_said(layered.from.get(key))).color(pal().muted).small());
        return;
    }
    if key == LISTS {
        ui.label(RichText::new(tf("Changed. The code says {}", &[&regions(code.as_ref())])).color(OUTSIDE).small());
        if ui.small_button(t("Reset")).clicked() {
            match code {
                Some(code) => rules.insert(key.into(), code),
                None => rules.remove(key),
            };
        }
    } else {
        ui.label(RichText::new(t("new in this project")).color(OUTSIDE).small());
    }
}

/// The section's page. `picked` is the row of the project's sections that is drawn.
pub(crate) fn show(ui: &mut Ui, m: &Model, rules: &mut Map<String, Value>, layered: &Resolved, picked: &mut usize) {
    ui.horizontal(|ui| {
        let l = ui.label(RichText::new(t("Region")).strong());
        let now = regions(rules.get(LISTS));
        let c = ComboBox::from_id_salt("steel-region").selected_text(&now).width(260.0).show_ui(ui, |ui| {
            for list in steel_library::lists() {
                let name = format!("{}: {}", t(list.region), list.series().join(", "));
                if ui.selectable_label(now == t(list.region), name).clicked() {
                    rules.insert(LISTS.into(), json!([list.key]));
                }
            }
            if ui.selectable_label(now == t(msg!("All Regions")), t(msg!("All Regions"))).clicked() {
                rules.insert(LISTS.into(), json!([]));
            }
        });
        c.response.labelled_by(l.id);
        from(ui, rules, layered, LISTS);
    });
    for l in named(rules.get(LISTS)) {
        let said = format!("{}: {} ({})", l.standard, l.series().join(", "), l.sizes.len());
        ui.add(egui::Label::new(RichText::new(said).color(pal().muted).small()).truncate()).on_hover_text(l.source);
    }
    ui.label(
        RichText::new(t(msg!("A column's or a beam's type picks its series and its size from these, in Type Properties.")))
            .color(pal().muted)
            .small(),
    );
    ui.add_space(10.0);

    let mut own: Vec<OwnSection> = rules.get(SECTIONS).cloned().and_then(|v| serde_json::from_value(v).ok()).unwrap_or_default();
    let before = own.clone();
    ui.horizontal(|ui| {
        ui.label(RichText::new(t(msg!("Project Sections"))).strong());
        if ui.add_enabled(own.len() < MAX_OWN, egui::Button::new(t(msg!("Add Section")))).clicked() {
            let free = (1..).map(|n| tf(msg!("Section {}"), &[&n.to_string()])).find(|n| !own.iter().any(|s| s.name == *n));
            own.push(plain(free.unwrap_or_default(), Shape::I));
            *picked = own.len() - 1;
        }
        let copied = own.get(*picked).cloned();
        if ui.add_enabled(copied.is_some() && own.len() < MAX_OWN, egui::Button::new(t("Duplicate"))).clicked()
            && let Some(mut s) = copied
        {
            s.name = (2..).map(|n| format!("{} {n}", s.name.trim())).find(|n| !own.iter().any(|o| o.name == *n)).unwrap_or_default();
            own.insert(*picked + 1, s);
            *picked += 1;
        }
        if !own.is_empty() {
            from(ui, rules, layered, SECTIONS);
        }
    });
    if own.is_empty() {
        ui.label(
            RichText::new(t(msg!("Sections of your own, by name: a plate girder, a maker's rail. None yet."))).color(pal().muted).small(),
        );
    } else {
        rows(ui, m, &mut own, picked);
        *picked = (*picked).min(own.len().saturating_sub(1));
        if let Some(s) = own.get_mut(*picked) {
            ui.add_space(8.0);
            ui.horizontal_top(|ui| {
                drawn(ui, m, s);
                ui.add_space(12.0);
                sizes(ui, m.units, s);
            });
        }
    }
    if own != before {
        if own.is_empty() && layered.value.get(SECTIONS).is_none() {
            rules.remove(SECTIONS);
        } else {
            rules.insert(SECTIONS.into(), json!(own));
        }
    }
}

/// The sections by name, a row each: a click on a row's size, or in its name, picks the one drawn and measured under them.
fn rows(ui: &mut Ui, m: &Model, own: &mut Vec<OwnSection>, picked: &mut usize) {
    let mut gone = None;
    Grid::new("own-steel-sections").num_columns(5).spacing(vec2(10.0, 6.0)).show(ui, |ui| {
        let head = |ui: &mut Ui, text: &str| ui.label(RichText::new(text).color(pal().muted).small()).id;
        let name_head = head(ui, t("Name"));
        let shape_head = head(ui, t("Shape"));
        head(ui, t("Size"));
        head(ui, t(msg!("Mass")));
        ui.end_row();
        let height = ui.spacing().interact_size.y;
        for (i, s) in own.iter_mut().enumerate() {
            let r = ui.add_sized(vec2(210.0, height), TextEdit::singleline(&mut s.name)).labelled_by(name_head);
            if r.gained_focus() {
                *picked = i;
            }
            let now = SHAPES.iter().find(|(k, _)| *k == s.shape).map_or("", |(_, l)| t(l));
            let c = ComboBox::from_id_salt(("own-steel-shape", i)).selected_text(now).width(150.0).show_ui(ui, |ui| {
                for (shape, l) in SHAPES {
                    if ui.selectable_label(s.shape == shape, t(l)).clicked() && s.shape != shape {
                        *s = plain(s.name.clone(), shape);
                        *picked = i;
                    }
                }
            });
            c.response.labelled_by(shape_head);
            let (w, d, p) = s.section();
            let size = if s.shape == Shape::Chs { format!("Ø {}", m.length(w)) } else { format!("{} × {}", m.length(d), m.length(w)) };
            let r = ui.selectable_label(*picked == i, size.as_str());
            r.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, *picked == i, format!("{}: {size}", s.name)));
            if r.clicked() {
                *picked = i;
            }
            match s.check() {
                Ok(()) => {
                    ui.label(crate::membertype::mass(&p, (w, d), None));
                }
                Err(why) => {
                    ui.label(RichText::new(t(msg!("Doesn't fit"))).color(OUTSIDE)).on_hover_text(why);
                }
            }
            if crate::properties::row_delete(ui, true, t(msg!("Take this section away"))) {
                gone = Some(i);
            }
            ui.end_row();
        }
    });
    if let Some(i) = gone {
        own.remove(i);
        if *picked > i {
            *picked -= 1;
        }
    }
}

/// The lengths section `s` has, a row each.
fn sizes(ui: &mut Ui, units: Units, s: &mut OwnSection) {
    Grid::new("own-steel-sizes").num_columns(2).spacing(vec2(12.0, 6.0)).show(ui, |ui| {
        for (key, label) in SIZES.iter().filter(|(key, _)| has(s.shape, key)) {
            let x = match *key {
                "depth" => &mut s.depth,
                "width" => &mut s.width,
                "web" => &mut s.web,
                "flange" => &mut s.flange,
                "thickness" => &mut s.thickness,
                _ => &mut s.radius,
            };
            let head = ui.label(t(if *key == "width" && s.shape == Shape::Chs { "Diameter" } else { label }));
            let field = DragValue::new(x)
                .range(0.0..=10_000.0)
                .speed(0.5)
                .custom_formatter(|v, _| length(units, v))
                .custom_parser(|typed| units.parse(typed.trim().trim_end_matches("mm").trim()));
            ui.add_sized(vec2(110.0, ui.spacing().interact_size.y), field).labelled_by(head.id);
            ui.end_row();
        }
    });
}

/// Section `s` to scale with its width and depth, where its plates fit.
fn drawn(ui: &mut Ui, m: &Model, s: &OwnSection) {
    let (rect, r) = ui.allocate_exact_size(vec2(DRAWN * 1.3, DRAWN), Sense::hover());
    r.widget_info(|| WidgetInfo::labeled(Role::Image, true, s.name.as_str()));
    ui.painter().rect(rect, 4.0, pal().control, egui::Stroke::new(1.0, pal().border), egui::StrokeKind::Inside);
    if s.check().is_ok() {
        crate::membertype::steel_section(ui, m, rect, &s.section());
    } else {
        let said = t(msg!("Its plates don't fit in its width and depth"));
        ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, said, egui::FontId::proportional(11.0), OUTSIDE);
    }
}
