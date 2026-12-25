//! Type Properties of sections and elevations, the dialogs Edit Type opens for them: the marks at
//! their ends, their heading and numbering, and their lettering. A preview shows the mark and text.

use bimcraft_core::headings::{ElevationMarker, ElevationType, NumberStyle, NumberingMode, SectionMarker, SectionType};
use bimcraft_core::model::{Element, Id, Model};
use egui::{ComboBox, Context, DragValue, Id as UiId, TextEdit};
use serde_json::{Value, json};

use crate::BimApp;
use crate::lang::{t, tf};
use crate::popup::Modal;
use crate::typeprops::{self, Head, Naming, Table};

struct TextForm<'a> {
    font: &'a mut String,
    size: &'a mut f64,
    bold: &'a mut bool,
    italic: &'a mut bool,
    underline: &'a mut bool,
    width: &'a mut f64,
    color: &'a mut [u8; 3],
}

fn text_rows(tb: &mut Table, f: &mut TextForm<'_>, find: &mut String, fonts: &[String]) {
    tb.group("Text");
    tb.row(t("Text Font"), |ui, l| {
        ComboBox::from_id_salt("section-type-font")
            .selected_text(f.font.as_str())
            .width(ui.available_width())
            .height(320.0)
            .show_ui(ui, |ui| {
                ui.add(TextEdit::singleline(find).hint_text(t("Search fonts")).desired_width(180.0));
                let find = find.trim().to_lowercase();
                for name in fonts.iter().filter(|f| f.to_lowercase().contains(&find)) {
                    ui.selectable_value(f.font, name.clone(), name);
                }
            })
            .response
            .labelled_by(l)
    });
    let drawn = bimcraft_core::text::resolve(f.font, false, false);
    if !drawn.family().eq_ignore_ascii_case(f.font.trim()) {
        tb.shown("", &tf("Not on this system: drawn with {}", &[drawn.family()]));
    }
    tb.drag(t("Text Size"), DragValue::new(f.size).range(0.5..=50.0).speed(0.1).max_decimals(2).suffix(" mm"));
    tb.check(t("Bold"), f.bold);
    tb.check(t("Italic"), f.italic);
    tb.check(t("Underline"), f.underline);
    tb.drag(t("Width Factor"), DragValue::new(f.width).range(0.1..=10.0).speed(0.01).max_decimals(2));
    tb.color(t("Color"), f.color);
}

fn numbering_rows(tb: &mut Table, n: &mut bimcraft_core::headings::Numbering) {
    tb.group("Numbering");
    let mut mode = if n.mode == NumberingMode::Auto { t("Automatic").to_string() } else { t("Manual").to_string() };
    tb.pick(t("Mode"), &mut mode, &[t("Manual").to_string(), t("Automatic").to_string()]);
    n.mode = if mode == t("Automatic") { NumberingMode::Auto } else { NumberingMode::Manual };
    let mut style = if n.style == NumberStyle::CyrillicUpper { t("Cyrillic Upper").to_string() } else { t("Arabic").to_string() };
    tb.pick(t("Style"), &mut style, &[t("Arabic").to_string(), t("Cyrillic Upper").to_string()]);
    n.style = if style == t("Cyrillic Upper") { NumberStyle::CyrillicUpper } else { NumberStyle::Arabic };
    let mut next = n.next.clone().unwrap_or_default();
    tb.row(t("Next Number"), |ui, l| {
        let response = ui.add(TextEdit::singleline(&mut next).desired_width(ui.available_width()));
        n.next = (!next.trim().is_empty()).then(|| next.clone());
        response.labelled_by(l)
    });
    tb.row(t("Prefix"), |ui, l| ui.add(TextEdit::singleline(&mut n.prefix)).labelled_by(l));
    tb.row(t("Suffix"), |ui, l| ui.add(TextEdit::singleline(&mut n.suffix)).labelled_by(l));
    tb.row(t("Separator"), |ui, l| ui.add(TextEdit::singleline(&mut n.separator)).labelled_by(l));
    let mut exclude: String = n.exclude.iter().collect();
    tb.row(t("Exclude Letters"), |ui, l| {
        let response = ui.add(TextEdit::singleline(&mut exclude).hint_text("З Й О").desired_width(ui.available_width()));
        n.exclude = exclude.chars().filter(|c| !c.is_whitespace()).collect();
        response.labelled_by(l)
    });
}

fn preview(tb: &mut Table, text: &str) {
    tb.group("Preview");
    tb.shown(t("Preview"), text);
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct SectionTypeDialog {
    name: String,
    t: SectionType,
    elements: Vec<Id>,
    naming: Naming,
    error: Option<String>,
    find: String,
}

impl SectionTypeDialog {
    pub(crate) fn new(m: &Model, name: String, elements: Vec<Id>) -> SectionTypeDialog {
        let t = m.section_types.get(&name).cloned().unwrap_or_default();
        SectionTypeDialog { name, t, elements, naming: Naming::None, error: None, find: String::new() }
    }

    fn params(&self, name: &str) -> Value {
        let mut p = serde_json::to_value(&self.t).unwrap_or_else(|_| json!({}));
        if let Some(o) = p.as_object_mut() {
            o.insert("name".into(), json!(name));
            o.insert("like".into(), json!(self.name));
            for (k, v) in [("bold", self.t.bold), ("italic", self.t.italic), ("underline", self.t.underline)] {
                o.insert(k.into(), json!(v));
            }
        }
        p
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ElevationTypeDialog {
    name: String,
    t: ElevationType,
    elements: Vec<Id>,
    naming: Naming,
    error: Option<String>,
    find: String,
}

impl ElevationTypeDialog {
    pub(crate) fn new(m: &Model, name: String, elements: Vec<Id>) -> ElevationTypeDialog {
        let t = m.elevation_types.get(&name).cloned().unwrap_or_default();
        ElevationTypeDialog { name, t, elements, naming: Naming::None, error: None, find: String::new() }
    }

    fn params(&self, name: &str) -> Value {
        let mut p = serde_json::to_value(&self.t).unwrap_or_else(|_| json!({}));
        if let Some(o) = p.as_object_mut() {
            o.insert("name".into(), json!(name));
            o.insert("like".into(), json!(self.name));
            for (k, v) in [("bold", self.t.bold), ("italic", self.t.italic), ("underline", self.t.underline)] {
                o.insert(k.into(), json!(v));
            }
        }
        p
    }
}

fn section_marker(marker: SectionMarker) -> String {
    match marker {
        SectionMarker::Flag => t("Flag").to_string(),
        SectionMarker::Tick => t("Tick").to_string(),
        SectionMarker::AnnotationFamily => t("Annotation Family").to_string(),
        SectionMarker::None => t("None").to_string(),
    }
}

fn section_marker_from(name: &str) -> SectionMarker {
    if name == t("Flag") {
        SectionMarker::Flag
    } else if name == t("Tick") {
        SectionMarker::Tick
    } else if name == t("Annotation Family") {
        SectionMarker::AnnotationFamily
    } else {
        SectionMarker::None
    }
}

fn elevation_marker(marker: ElevationMarker) -> String {
    match marker {
        ElevationMarker::CircleFlag => t("Circle Flag").to_string(),
        ElevationMarker::Arrow => t("Arrow").to_string(),
        ElevationMarker::AnnotationFamily => t("Annotation Family").to_string(),
        ElevationMarker::None => t("None").to_string(),
    }
}

fn elevation_marker_from(name: &str) -> ElevationMarker {
    if name == t("Circle Flag") {
        ElevationMarker::CircleFlag
    } else if name == t("Arrow") {
        ElevationMarker::Arrow
    } else if name == t("Annotation Family") {
        ElevationMarker::AnnotationFamily
    } else {
        ElevationMarker::None
    }
}

impl BimApp {
    pub(crate) fn section_type_window(&mut self, ctx: &Context) {
        let Some(mut d) = self.section_type_dialog.take() else { return };
        let model = std::sync::Arc::clone(&self.session.model);
        let names: Vec<String> = model.section_types.keys().cloned().collect();
        let fonts = bimcraft_core::text::families();
        let locked = model.standard_locked() || model.adopt_dimension_types;
        let (mut ok, mut cancel, mut apply, mut asked) = (false, false, false, None);
        let mut duplicate = false;
        let r = Modal::new(UiId::unique("section-type-properties"), t("Type Properties")).icon(crate::icons::Icon::TypeProperties).width(typeprops::WIDTH).show(ctx, |ui| {
            crate::popup::body(ui, |ui| {
                if model.adopt_dimension_types {
                    ui.label(egui::RichText::new(t("Adopt Dimensions & Annotations")).strong());
                    ui.label(t("The project adopts its technical standard's type: change the standard or turn Adopt Dimensions & Annotations off in Manage > Technical Standards."));
                } else if model.standard_locked() {
                    ui.label(egui::RichText::new(t("Built-in — read-only")).strong());
                    ui.label(t("The built-in standard owns this type: make your own copy of the standard to change it."));
                }
                asked =
                    typeprops::head(
                        ui,
                        "section-type",
                        &tf("System Family: {}", &[t("Sections")]),
                        &names,
                        &d.name,
                        &mut d.naming,
                        !locked,
                        false,
                    );
                let below = typeprops::foot_height(ui, d.error.is_some());
                ui.add_enabled_ui(!locked, |ui| {
                typeprops::table(ui, "section-type", below, |tb| {
                    tb.group("Marker");
                    let mut start = section_marker(d.t.start_marker);
                    let markers = [t("Flag").to_string(), t("Tick").to_string(), t("Annotation Family").to_string(), t("None").to_string()];
                    tb.pick(t("Start Marker"), &mut start, &markers);
                    let start_is_family = start == t("Annotation Family");
                    d.t.start_marker = section_marker_from(&start);
                    let mut end = section_marker(d.t.end_marker);
                    tb.pick(t("End Marker"), &mut end, &markers);
                    let end_is_family = end == t("Annotation Family");
                    d.t.end_marker = section_marker_from(&end);
                    crate::headingui::family_rows(
                        tb,
                        &model,
                        bimcraft_i18n::msg!("Heading Family (Start Marker)"),
                        bimcraft_i18n::msg!("Parameter Links (Start Marker)"),
                        &mut d.t.start_family,
                        crate::headingui::HeadingKind::Section,
                        start_is_family,
                    );
                    crate::headingui::family_rows(
                        tb,
                        &model,
                        bimcraft_i18n::msg!("Heading Family (End Marker)"),
                        bimcraft_i18n::msg!("Parameter Links (End Marker)"),
                        &mut d.t.end_family,
                        crate::headingui::HeadingKind::Section,
                        end_is_family,
                    );
                    crate::headingui::text_rows(tb, &mut d.t.heading, crate::headingui::HeadingKind::Section);
                    numbering_rows(tb, &mut d.t.numbering);
                    let mut form = TextForm {
                        font: &mut d.t.font,
                        size: &mut d.t.text_size,
                        bold: &mut d.t.bold,
                        italic: &mut d.t.italic,
                        underline: &mut d.t.underline,
                        width: &mut d.t.width_factor,
                        color: &mut d.t.text_color,
                    };
                    text_rows(tb, &mut form, &mut d.find, &fonts);
                    preview(tb, "1 — 1    1 — 1");
                });
                });
                typeprops::error(ui, d.error.as_deref());
            });
            crate::popup::footer(ui, |ui| {
                if locked {
                    duplicate = ui.button(t("Duplicate Standard…")).clicked();
                }
                (ok, cancel, apply) = typeprops::foot(ui);
            });
        });
        if cancel || r.should_close() {
            return;
        }
        if duplicate {
            let p = crate::standards::duplicate_params(&self.session.model);
            if self.exec("custom_standard", &p).is_ok() {
                d = SectionTypeDialog { elements: d.elements, ..SectionTypeDialog::new(&self.session.model, d.name.clone(), Vec::new()) };
            } else {
                d.error = Some(self.status.text.clone());
            }
        }
        match asked {
            Some(Head::Switch(name)) => d = SectionTypeDialog { elements: d.elements, ..SectionTypeDialog::new(&model, name, Vec::new()) },
            Some(Head::Duplicate(name)) => match self.exec("section_type", &d.params(&name)) {
                Ok(_) => d = SectionTypeDialog { elements: d.elements, ..SectionTypeDialog::new(&self.session.model, name, Vec::new()) },
                Err(e) => d.error = Some(e),
            },
            Some(Head::Rename(to)) => match self.exec("section_type", &json!({"name": d.name, "rename": to})) {
                Ok(_) => {
                    if self.types.get("section") == Some(&d.name) {
                        self.types.insert("section", to.clone());
                    }
                    let typed = d.t.clone();
                    d = SectionTypeDialog { elements: d.elements, ..SectionTypeDialog::new(&self.session.model, to, Vec::new()) };
                    d.t = typed;
                }
                Err(e) => d.error = Some(e),
            },
            None => {}
        }
        if ok || apply {
            let changed = model.section_types.get(&d.name) != Some(&d.t);
            let mut result = if changed { self.exec("section_type", &d.params(&d.name)).map(|_| ()) } else { Ok(()) };
            let moved: Vec<Id> = d
                .elements
                .iter()
                .copied()
                .filter(|id| matches!(self.session.model.elements.get(*id), Some(Element::Section(v)) if v.type_name.as_deref() != Some(d.name.as_str())))
                .collect();
            if ok && result.is_ok() && !moved.is_empty() {
                result = self.exec("modify", &json!({"ids": moved, "type": d.name})).map(|_| ());
            }
            match result {
                Ok(()) if ok => return,
                Ok(()) => d.error = None,
                Err(e) => d.error = Some(e),
            }
        }
        self.section_type_dialog = Some(d);
    }

    pub(crate) fn elevation_type_window(&mut self, ctx: &Context) {
        let Some(mut d) = self.elevation_type_dialog.take() else { return };
        let model = std::sync::Arc::clone(&self.session.model);
        let names: Vec<String> = model.elevation_types.keys().cloned().collect();
        let fonts = bimcraft_core::text::families();
        let locked = model.standard_locked() || model.adopt_dimension_types;
        let (mut ok, mut cancel, mut apply, mut asked) = (false, false, false, None);
        let mut duplicate = false;
        let r = Modal::new(UiId::unique("elevation-type-properties"), t("Type Properties")).icon(crate::icons::Icon::TypeProperties).width(typeprops::WIDTH).show(ctx, |ui| {
            crate::popup::body(ui, |ui| {
                if model.adopt_dimension_types {
                    ui.label(egui::RichText::new(t("Adopt Dimensions & Annotations")).strong());
                    ui.label(t("The project adopts its technical standard's type: change the standard or turn Adopt Dimensions & Annotations off in Manage > Technical Standards."));
                } else if model.standard_locked() {
                    ui.label(egui::RichText::new(t("Built-in — read-only")).strong());
                    ui.label(t("The built-in standard owns this type: make your own copy of the standard to change it."));
                }
                asked = typeprops::head(
                    ui,
                    "elevation-type",
                    &tf("System Family: {}", &[t("Elevations")]),
                    &names,
                    &d.name,
                    &mut d.naming,
                    !locked,
                    false,
                );
                let below = typeprops::foot_height(ui, d.error.is_some());
                ui.add_enabled_ui(!locked, |ui| {
                typeprops::table(ui, "elevation-type", below, |tb| {
                    tb.group("Marker");
                    let mut marker = elevation_marker(d.t.marker);
                    tb.pick(
                        t("Marker"),
                        &mut marker,
                        &[t("Circle Flag").to_string(), t("Arrow").to_string(), t("Annotation Family").to_string(), t("None").to_string()],
                    );
                    let marker_is_family = marker == t("Annotation Family");
                    d.t.marker = elevation_marker_from(&marker);
                    crate::headingui::heading_rows(
                        tb,
                        &model,
                        &mut d.t.heading,
                        crate::headingui::HeadingKind::Elevation,
                        marker_is_family,
                    );
                    numbering_rows(tb, &mut d.t.numbering);
                    let mut form = TextForm {
                        font: &mut d.t.font,
                        size: &mut d.t.text_size,
                        bold: &mut d.t.bold,
                        italic: &mut d.t.italic,
                        underline: &mut d.t.underline,
                        width: &mut d.t.width_factor,
                        color: &mut d.t.text_color,
                    };
                    text_rows(tb, &mut form, &mut d.find, &fonts);
                    preview(tb, "А — А    А — А");
                });
                });
                typeprops::error(ui, d.error.as_deref());
            });
            crate::popup::footer(ui, |ui| {
                if locked {
                    duplicate = ui.button(t("Duplicate Standard…")).clicked();
                }
                (ok, cancel, apply) = typeprops::foot(ui);
            });
        });
        if cancel || r.should_close() {
            return;
        }
        if duplicate {
            let p = crate::standards::duplicate_params(&self.session.model);
            if self.exec("custom_standard", &p).is_ok() {
                d = ElevationTypeDialog {
                    elements: d.elements,
                    ..ElevationTypeDialog::new(&self.session.model, d.name.clone(), Vec::new())
                };
            } else {
                d.error = Some(self.status.text.clone());
            }
        }
        match asked {
            Some(Head::Switch(name)) => {
                d = ElevationTypeDialog { elements: d.elements, ..ElevationTypeDialog::new(&model, name, Vec::new()) }
            }
            Some(Head::Duplicate(name)) => match self.exec("elevation_type", &d.params(&name)) {
                Ok(_) => {
                    d = ElevationTypeDialog { elements: d.elements, ..ElevationTypeDialog::new(&self.session.model, name, Vec::new()) }
                }
                Err(e) => d.error = Some(e),
            },
            Some(Head::Rename(to)) => match self.exec("elevation_type", &json!({"name": d.name, "rename": to})) {
                Ok(_) => {
                    if self.types.get("elevation") == Some(&d.name) {
                        self.types.insert("elevation", to.clone());
                    }
                    let typed = d.t.clone();
                    d = ElevationTypeDialog { elements: d.elements, ..ElevationTypeDialog::new(&self.session.model, to, Vec::new()) };
                    d.t = typed;
                }
                Err(e) => d.error = Some(e),
            },
            None => {}
        }
        if ok || apply {
            let changed = model.elevation_types.get(&d.name) != Some(&d.t);
            let mut result = if changed { self.exec("elevation_type", &d.params(&d.name)).map(|_| ()) } else { Ok(()) };
            let moved: Vec<Id> = d
                .elements
                .iter()
                .copied()
                .filter(|id| matches!(self.session.model.elements.get(*id), Some(Element::Elevation(v)) if v.type_name.as_deref() != Some(d.name.as_str())))
                .collect();
            if ok && result.is_ok() && !moved.is_empty() {
                result = self.exec("modify", &json!({"ids": moved, "type": d.name})).map(|_| ());
            }
            match result {
                Ok(()) if ok => return,
                Ok(()) => d.error = None,
                Err(e) => d.error = Some(e),
            }
        }
        self.elevation_type_dialog = Some(d);
    }
}
