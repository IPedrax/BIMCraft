//! Type Properties of spot elevations and levels, the dialogs Edit Type opens for them: units and places, the marker and
//! whether a level's name shows, and the lettering of the label. A preview reads three heights as the type does.

use bimcraft_core::elevation_types::{ElevationFormat, LevelSymbol, LevelType, SpotElevationSymbol, SpotElevationType};
use bimcraft_core::level_heads::Sides;
use bimcraft_core::model::{Element, Id, Model};
use bimcraft_core::units::Units;
use bimcraft_i18n::msg;
use egui::{ComboBox, Context, DragValue, Id as UiId, RichText, TextEdit};
use serde_json::{Value, json};

use crate::BimApp;
use crate::lang::{t, tf};
use crate::popup::Modal;
use crate::typeprops::{self, Head, Naming, Table};

/// The ends a level type may put its heads at, as its pick lists them.
pub(crate) const SIDES: [Sides; 3] = [Sides::Left, Sides::Right, Sides::Both];

pub(crate) fn side_name(side: Sides) -> &'static str {
    match side {
        Sides::Left => t("Left"),
        Sides::Right => t("Right"),
        Sides::Both => t("Both"),
    }
}

fn units_names() -> Vec<String> {
    std::iter::once(t("Project").to_string())
        .chain(
            [Units::Millimetres, Units::Centimetres, Units::Metres, Units::Feet, Units::FeetInches]
                .into_iter()
                .map(|u| u.name().to_string()),
        )
        .collect()
}

fn unit_row(tb: &mut Table, units: &mut Option<Units>) {
    let names = units_names();
    let mut now = units.map_or_else(|| t("Project").to_string(), |u| u.name().to_string());
    tb.pick(t("Units"), &mut now, &names);
    *units = if now == t("Project") { None } else { Units::from_name(&now) };
}

fn decimals_row(tb: &mut Table, decimals: &mut Option<u8>, units: Option<Units>) {
    let forbidden = units.is_some_and(|u| matches!(u, Units::Inches | Units::FeetInches));
    let names: Vec<String> = std::iter::once(t("Project").to_string()).chain((0..=5).map(|d| d.to_string())).collect();
    let mut now = decimals.map_or_else(|| t("Project").to_string(), |d| d.to_string());
    if forbidden {
        // Inches and feet and inches show sixteenths, whatever a type would ask.
        *decimals = None;
        tb.shown(t("Decimals"), &tf("Not in {}", &[units.map_or("", Units::name)]));
        return;
    }
    tb.pick(t("Decimals"), &mut now, &names);
    *decimals = if now == t("Project") { None } else { now.parse().ok() };
}

/// The lettering fields a dialog edits, borrowed from the type it is changing.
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
        ComboBox::from_id_salt("elevation-type-font")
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

fn preview(tb: &mut Table, m: &Model, format: ElevationFormat, level: bool) {
    tb.group("Preview");
    let signs = if level { bimcraft_core::elevation_types::level_signs(m) } else { bimcraft_core::elevation_types::spot_signs(m) };
    let values = [0.0, 3600.0, -450.0].map(|z| format.text(z, m.units, m.decimals, &signs));
    tb.shown(t("Preview"), &values.join("   "));
}

/// Spot Elevation Type Properties: one type's values, and the spot elevations it opened for, which OK puts on the type shown.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct SpotElevationTypeDialog {
    name: String,
    t: SpotElevationType,
    elements: Vec<Id>,
    naming: Naming,
    error: Option<String>,
    find: String,
}

impl SpotElevationTypeDialog {
    pub(crate) fn new(m: &Model, name: String, elements: Vec<Id>) -> SpotElevationTypeDialog {
        let t = m.spot_elevation_types.get(&name).cloned().unwrap_or_default();
        SpotElevationTypeDialog { name, t, elements, naming: Naming::None, error: None, find: String::new() }
    }

    fn params(&self, name: &str) -> Value {
        let mut p = serde_json::to_value(&self.t).unwrap_or_else(|_| json!({}));
        if let Some(o) = p.as_object_mut() {
            o.insert("name".into(), json!(name));
            o.insert("like".into(), json!(self.name));
            for k in ["units", "decimals"] {
                o.entry(k).or_insert(Value::Null);
            }
            // A false is left out when the type is serialized; send it, or unchecking it would change nothing.
            for (k, v) in [("bold", self.t.bold), ("italic", self.t.italic), ("underline", self.t.underline)] {
                o.insert(k.into(), json!(v));
            }
        }
        p
    }
}

/// Level Type Properties: one type's values, and the levels it opened for.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct LevelTypeDialog {
    name: String,
    t: LevelType,
    elements: Vec<Id>,
    naming: Naming,
    error: Option<String>,
    find: String,
}

impl LevelTypeDialog {
    pub(crate) fn new(m: &Model, name: String, elements: Vec<Id>) -> LevelTypeDialog {
        let t = m.level_types.get(&name).cloned().unwrap_or_default();
        LevelTypeDialog { name, t, elements, naming: Naming::None, error: None, find: String::new() }
    }

    fn params(&self, name: &str) -> Value {
        let mut p = serde_json::to_value(&self.t).unwrap_or_else(|_| json!({}));
        if let Some(o) = p.as_object_mut() {
            o.insert("name".into(), json!(name));
            o.insert("like".into(), json!(self.name));
            for k in ["units", "decimals"] {
                o.entry(k).or_insert(Value::Null);
            }
            // The default is left out when the type is serialized: sent, or going back to it would change nothing.
            o.insert("heads".into(), json!(self.t.heads));
            for (k, v) in [("bold", self.t.bold), ("italic", self.t.italic), ("underline", self.t.underline)] {
                o.insert(k.into(), json!(v));
            }
        }
        p
    }
}

impl BimApp {
    pub(crate) fn spot_elevation_type_window(&mut self, ctx: &Context) {
        let Some(mut d) = self.spot_elevation_type_dialog.take() else { return };
        let model = std::sync::Arc::clone(&self.session.model);
        let names: Vec<String> = model.spot_elevation_types.keys().cloned().collect();
        let fonts = bimcraft_core::text::families();
        let locked = model.standard_locked() || model.adopt_dimension_types;
        let (mut ok, mut cancel, mut apply, mut asked) = (false, false, false, None);
        let mut duplicate = false;
        let r = Modal::new(UiId::unique("spot-elevation-type-properties"), t("Type Properties")).width(typeprops::WIDTH).show(ctx, |ui| {
            crate::popup::body(ui, |ui| {
                if model.adopt_dimension_types {
                    ui.label(RichText::new(t("Adopt Dimensions & Annotations")).strong());
                    ui.label(t("The project adopts its technical standard's type: change the standard or turn Adopt Dimensions & Annotations off in Manage > Technical Standards."));
                } else if model.standard_locked() {
                    ui.label(RichText::new(t("Built-in — read-only")).strong());
                    ui.label(t("The built-in standard owns this type: make your own copy of the standard to change it."));
                }
                asked = typeprops::head(
                    ui,
                    "spot-elevation-type",
                    &tf("System Family: {}", &[t("Spot Elevations")]),
                    &names,
                    &d.name,
                    &mut d.naming,
                    true,
                    !locked,
                );
                let below = typeprops::foot_height(ui, d.error.is_some());
                ui.add_enabled_ui(!locked, |ui| {
                    typeprops::table(ui, "spot-elevation-type", below, |tb| {
                        tb.group("Units");
                        unit_row(tb, &mut d.t.units);
                        decimals_row(tb, &mut d.t.decimals, d.t.units);
                        let marker = t("Marker");
                        tb.group(marker);
                        let mut symbol = match d.t.symbol {
                            SpotElevationSymbol::None => t("None").to_string(),
                            SpotElevationSymbol::Triangle => t("Triangle").to_string(),
                            SpotElevationSymbol::Rectangle => t("Rectangle").to_string(),
                            SpotElevationSymbol::AnnotationFamily => t("Annotation Family").to_string(),
                        };
                        let symbols = [
                            t("None").to_string(),
                            t("Triangle").to_string(),
                            t("Rectangle").to_string(),
                            t("Annotation Family").to_string(),
                        ];
                        tb.pick(t("Symbol"), &mut symbol, &symbols);
                        let family_symbol = symbol == t("Annotation Family");
                        d.t.symbol = if symbol == t("None") {
                            SpotElevationSymbol::None
                        } else if symbol == t("Triangle") {
                            SpotElevationSymbol::Triangle
                        } else if symbol == t("Rectangle") {
                            SpotElevationSymbol::Rectangle
                        } else {
                            SpotElevationSymbol::AnnotationFamily
                        };
                        tb.drag(t("Symbol Size"), DragValue::new(&mut d.t.symbol_size).range(0.0..=50.0).speed(0.1).max_decimals(2));
                        let mut form = TextForm {
                            font: &mut d.t.font,
                            size: &mut d.t.text_size,
                            bold: &mut d.t.bold,
                            italic: &mut d.t.italic,
                            underline: &mut d.t.underline,
                            width: &mut d.t.width_factor,
                            color: &mut d.t.text_color,
                        };
                        crate::headingui::heading_rows(tb, &model, &mut d.t.heading, crate::headingui::HeadingKind::Spot, family_symbol);
                        text_rows(tb, &mut form, &mut d.find, &fonts);
                        preview(tb, &model, d.t.format(), false);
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
                let name = d.name.clone();
                d = SpotElevationTypeDialog { elements: d.elements, ..SpotElevationTypeDialog::new(&self.session.model, name, Vec::new()) };
            } else {
                d.error = Some(self.status.text.clone());
            }
        }
        match asked {
            Some(Head::Switch(name)) => {
                d = SpotElevationTypeDialog { elements: d.elements, ..SpotElevationTypeDialog::new(&model, name, Vec::new()) }
            }
            Some(Head::Duplicate(name)) => match self.exec("spot_elevation_type", &d.params(&name)) {
                Ok(_) => {
                    d = SpotElevationTypeDialog {
                        elements: d.elements,
                        ..SpotElevationTypeDialog::new(&self.session.model, name, Vec::new())
                    }
                }
                Err(e) => d.error = Some(e),
            },
            Some(Head::Rename(to)) => match self.exec("spot_elevation_type", &json!({"name": d.name, "rename": to})) {
                Ok(_) => {
                    if self.types.get("spot") == Some(&d.name) {
                        self.types.insert("spot", to.clone());
                    }
                    let typed = d.t.clone();
                    d = SpotElevationTypeDialog {
                        elements: d.elements,
                        ..SpotElevationTypeDialog::new(&self.session.model, to, Vec::new())
                    };
                    d.t = typed;
                }
                Err(e) => d.error = Some(e),
            },
            None => {}
        }
        if ok || apply {
            let changed = model.spot_elevation_types.get(&d.name) != Some(&d.t);
            let mut result = if changed { self.exec("spot_elevation_type", &d.params(&d.name)).map(|_| ()) } else { Ok(()) };
            let moved: Vec<Id> = d
                .elements
                .iter()
                .copied()
                .filter(|id| {
                    matches!(self.session.model.elements.get(*id), Some(Element::Spot(x)) if !x.coordinate && x.type_name.as_deref() != Some(d.name.as_str()))
                })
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
        self.spot_elevation_type_dialog = Some(d);
    }

    pub(crate) fn level_type_window(&mut self, ctx: &Context) {
        let Some(mut d) = self.level_type_dialog.take() else { return };
        let model = std::sync::Arc::clone(&self.session.model);
        let names: Vec<String> = model.level_types.keys().cloned().collect();
        let fonts = bimcraft_core::text::families();
        let locked = model.standard_locked() || model.adopt_dimension_types;
        let (mut ok, mut cancel, mut apply, mut asked) = (false, false, false, None);
        let mut duplicate = false;
        let r = Modal::new(UiId::unique("level-type-properties"), t("Type Properties")).width(typeprops::WIDTH).show(ctx, |ui| {
            crate::popup::body(ui, |ui| {
                if model.adopt_dimension_types {
                    ui.label(RichText::new(t("Adopt Dimensions & Annotations")).strong());
                    ui.label(t("The project adopts its technical standard's type: change the standard or turn Adopt Dimensions & Annotations off in Manage > Technical Standards."));
                } else if model.standard_locked() {
                    ui.label(RichText::new(t("Built-in — read-only")).strong());
                    ui.label(t("The built-in standard owns this type: make your own copy of the standard to change it."));
                }
                asked = typeprops::head(
                    ui,
                    "level-type",
                    &tf("System Family: {}", &[t("Levels")]),
                    &names,
                    &d.name,
                    &mut d.naming,
                    !locked,
                    !locked,
                );
                let below = typeprops::foot_height(ui, d.error.is_some());
                ui.add_enabled_ui(!locked, |ui| {
                    typeprops::table(ui, "level-type", below, |tb| {
                        tb.group("Units");
                        unit_row(tb, &mut d.t.units);
                        decimals_row(tb, &mut d.t.decimals, d.t.units);
                        tb.check(t("Show level name"), &mut d.t.show_name);
                        let marker = t("Marker");
                        tb.group(marker);
                        let mut symbol = match d.t.symbol {
                            LevelSymbol::None => t("None").to_string(),
                            LevelSymbol::Triangle => t("Triangle").to_string(),
                            LevelSymbol::Circle => t("Circle").to_string(),
                            LevelSymbol::AnnotationFamily => t("Annotation Family").to_string(),
                        };
                        let symbols = [
                            t("None").to_string(),
                            t("Triangle").to_string(),
                            t("Circle").to_string(),
                            t("Annotation Family").to_string(),
                        ];
                        tb.pick(t("Symbol"), &mut symbol, &symbols);
                        let family_symbol = symbol == t("Annotation Family");
                        d.t.symbol = if symbol == t("None") {
                            LevelSymbol::None
                        } else if symbol == t("Triangle") {
                            LevelSymbol::Triangle
                        } else if symbol == t("Circle") {
                            LevelSymbol::Circle
                        } else {
                            LevelSymbol::AnnotationFamily
                        };
                        tb.drag(t("Symbol Size"), DragValue::new(&mut d.t.symbol_size).range(0.0..=50.0).speed(0.1).max_decimals(2));
                        let mut heads = side_name(d.t.heads).to_string();
                        tb.pick(t(msg!("Heads")), &mut heads, &SIDES.map(|s| side_name(s).to_string()));
                        if let Some(side) = SIDES.into_iter().find(|s| side_name(*s) == heads) {
                            d.t.heads = side;
                        }
                        let mut form = TextForm {
                            font: &mut d.t.font,
                            size: &mut d.t.text_size,
                            bold: &mut d.t.bold,
                            italic: &mut d.t.italic,
                            underline: &mut d.t.underline,
                            width: &mut d.t.width_factor,
                            color: &mut d.t.text_color,
                        };
                        crate::headingui::heading_rows(tb, &model, &mut d.t.heading, crate::headingui::HeadingKind::Level, family_symbol);
                        text_rows(tb, &mut form, &mut d.find, &fonts);
                        preview(tb, &model, d.t.format(), true);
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
                let name = d.name.clone();
                d = LevelTypeDialog { elements: d.elements, ..LevelTypeDialog::new(&self.session.model, name, Vec::new()) };
            } else {
                d.error = Some(self.status.text.clone());
            }
        }
        match asked {
            Some(Head::Switch(name)) => d = LevelTypeDialog { elements: d.elements, ..LevelTypeDialog::new(&model, name, Vec::new()) },
            Some(Head::Duplicate(name)) => match self.exec("level_type", &d.params(&name)) {
                Ok(_) => d = LevelTypeDialog { elements: d.elements, ..LevelTypeDialog::new(&self.session.model, name, Vec::new()) },
                Err(e) => d.error = Some(e),
            },
            Some(Head::Rename(to)) => match self.exec("level_type", &json!({"name": d.name, "rename": to})) {
                Ok(_) => {
                    if self.types.get("level") == Some(&d.name) {
                        self.types.insert("level", to.clone());
                    }
                    let typed = d.t.clone();
                    d = LevelTypeDialog { elements: d.elements, ..LevelTypeDialog::new(&self.session.model, to, Vec::new()) };
                    d.t = typed;
                }
                Err(e) => d.error = Some(e),
            },
            None => {}
        }
        if ok || apply {
            let changed = model.level_types.get(&d.name) != Some(&d.t);
            let mut result = if changed { self.exec("level_type", &d.params(&d.name)).map(|_| ()) } else { Ok(()) };
            let moved: Vec<Id> = d
                .elements
                .iter()
                .copied()
                .filter(|id| matches!(self.session.model.elements.get(*id), Some(Element::Level(l)) if l.type_name.as_deref() != Some(d.name.as_str())))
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
        self.level_type_dialog = Some(d);
    }
}
