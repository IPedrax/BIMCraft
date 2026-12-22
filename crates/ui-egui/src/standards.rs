//! Manage > Technical Standards: a built-in standard (NBR, ISO, ANSI, EU, JIS) is read-only, and a copy of the project's is
//! edited whole: its name, region, references, pens, sheets, object styles, dimension style and the level heads and spot
//! elevations it owns. Duplicate starts a copy from the project's current settings, so the drawing doesn't change.

use bimcraft_core::dims::{Background, DimString, DimensionType, Read, Tick, Witness};
use bimcraft_core::elevation_types::{LevelSymbol, LevelType, SpotElevationSymbol, SpotElevationType};
use bimcraft_core::model::Model;
use bimcraft_core::standards::{ProjectionMethod, StandardDefinition, TechnicalStandard};
use bimcraft_core::units::Units;
use egui::{Align, ComboBox, Context, DragValue, Grid, Id as UiId, Key, Layout, RichText, ScrollArea, TextEdit, Ui};
use serde_json::{Value, json};

use crate::BimApp;
use crate::lang::{t, tf};
use crate::popup::{self, Modal};

const TABS: [&str; 5] = ["Overview", "Line Weights", "Sheets & Margins", "Object Styles", "Dimensions & Annotations"];

/// A name for a copy of `base` that the project doesn't have.
pub(crate) fn copy_name(m: &Model, base: &str) -> String {
    let free = |name: &str| !m.standards.contains_key(name) && TechnicalStandard::from_code(name).is_none();
    let first = format!("{base} — copy");
    if free(&first) {
        return first;
    }
    (2..).map(|k| format!("{base} — copy {k}")).find(|name| free(name)).unwrap_or(first)
}

/// A copy of the standard the project follows, from what the project draws now: `custom_standard`'s params.
pub(crate) fn duplicate_params(m: &Model) -> Value {
    let name = copy_name(m, &m.standard_definition().name);
    json!({
        "name": name,
        "like": m.standard_code().unwrap_or("iso"),
        "from_project": true,
        "set": true,
    })
}

/// The Technical Standards dialog.
pub(crate) struct StandardsDialog {
    /// The built-in standard chosen, or the built-in one a chosen standard of the project's is based on.
    pub(crate) selected: TechnicalStandard,
    /// The chosen standard of the project's, if one is chosen.
    pub(crate) selected_custom: Option<String>,
    /// The built-in selected last frame, so choosing another drops the project's.
    base_shown: TechnicalStandard,
    pub(crate) tab: usize,
    pub(crate) adapt_line_weights: bool,
    pub(crate) adapt_object_styles: bool,
    pub(crate) adapt_units: bool,
    /// Whether the project adopts the standard's dimension type and its level heads and spot elevations; kept with the project.
    pub(crate) adopt_dimensions: bool,
    /// The project's standard as edited, while one of the project's is chosen.
    draft: Option<StandardDefinition>,
    /// The name whose definition `draft` holds.
    loaded: Option<String>,
    duplicate: bool,
    duplicate_name: String,
    duplicate_from_project: bool,
    rename: String,
    error: Option<String>,
}

impl StandardsDialog {
    pub(crate) fn new(m: &Model) -> StandardsDialog {
        let (selected, selected_custom) = match &m.standard {
            Some(bimcraft_core::standards::StandardRef::Custom(name)) => (m.standard(), Some(name.clone())),
            Some(bimcraft_core::standards::StandardRef::Builtin(std)) => (*std, None),
            None => (TechnicalStandard::Iso, None),
        };
        let draft = selected_custom.as_ref().and_then(|name| m.standards.get(name)).cloned();
        let loaded = selected_custom.clone();
        StandardsDialog {
            selected,
            selected_custom: selected_custom.clone(),
            base_shown: selected,
            tab: 0,
            adapt_line_weights: true,
            adapt_object_styles: true,
            adapt_units: true,
            adopt_dimensions: m.adopt_dimension_types,
            draft,
            loaded,
            duplicate: false,
            duplicate_name: copy_name(m, &m.standard_definition().name),
            duplicate_from_project: true,
            rename: selected_custom.as_ref().and_then(|name| m.standards.get(name)).map(|d| d.name.clone()).unwrap_or_default(),
            error: None,
        }
    }

    /// The standard the dialog would apply or save: the project's own or a built-in one.
    fn key(&self) -> String {
        self.selected_custom.clone().unwrap_or_else(|| self.selected.code().to_string())
    }

    /// The definition shown: the draft of the project's standard being edited, or the built-in one.
    fn shown(&self) -> StandardDefinition {
        self.draft.clone().unwrap_or_else(|| self.selected.definition().clone())
    }
}

fn text_field(ui: &mut Ui, label: &str, value: &mut String, editable: bool) {
    ui.label(RichText::new(t(label)).strong());
    ui.add_enabled(editable, TextEdit::singleline(value).desired_width(f32::INFINITY));
}

fn overview_tab(ui: &mut Ui, def: &mut StandardDefinition, editable: bool) {
    ui.label(RichText::new(&def.name).strong());
    if let Some(base) = &def.base {
        let based = match (&base.builtin, &base.custom) {
            (Some(std), _) => std.label().to_string(),
            (_, Some(custom)) => custom.clone(),
            _ => String::new(),
        };
        ui.label(tf("Based on {}", &[&based]));
    }
    ui.add_space(6.0);
    Grid::new("std-overview-grid").striped(true).num_columns(2).min_col_width(180.0).show(ui, |ui| {
        text_field(ui, "Region", &mut def.region, editable);
        ui.end_row();
        text_field(ui, "Governing body", &mut def.governing_body, editable);
        ui.end_row();
        ui.label(RichText::new(t("Default Units")).strong());
        let names: Vec<String> = [Units::Millimetres, Units::Centimetres, Units::Metres, Units::Feet, Units::FeetInches]
            .into_iter()
            .map(|u| u.name().to_string())
            .collect();
        let mut now = def.default_units.name().to_string();
        ui.add_enabled_ui(editable, |ui| {
            ComboBox::from_id_salt("standard-default-units").selected_text(&now).show_ui(ui, |ui| {
                for name in &names {
                    ui.selectable_value(&mut now, name.clone(), name);
                }
            });
        });
        if let Some(units) = Units::from_name(&now) {
            def.default_units = units;
        }
        ui.end_row();
        ui.label(RichText::new(t("Projection Method")).strong());
        let mut projection = def.projection.name().to_string();
        ui.add_enabled_ui(editable, |ui| {
            ComboBox::from_id_salt("standard-projection").selected_text(&projection).show_ui(ui, |ui| {
                for (_, name) in [
                    (ProjectionMethod::FirstAngle, ProjectionMethod::FirstAngle.name()),
                    (ProjectionMethod::ThirdAngle, ProjectionMethod::ThirdAngle.name()),
                ] {
                    ui.selectable_value(&mut projection, name.to_string(), name);
                }
            });
        });
        if projection == ProjectionMethod::ThirdAngle.name() {
            def.projection = ProjectionMethod::ThirdAngle;
        } else {
            def.projection = ProjectionMethod::FirstAngle;
        }
        ui.end_row();
    });
    ui.add_space(8.0);
    ui.label(RichText::new(t("Description")).strong());
    ui.add_enabled(editable, TextEdit::multiline(&mut def.description).desired_width(f32::INFINITY).desired_rows(3));
    ui.add_space(6.0);
    ui.label(RichText::new(t("References")).strong());
    let mut references = def.references.join("\n");
    let r = ui.add_enabled(editable, TextEdit::multiline(&mut references).desired_width(f32::INFINITY).desired_rows(4));
    if r.changed() {
        def.references = references.lines().map(str::trim).filter(|line| !line.is_empty()).map(String::from).collect();
    }
}

fn line_weights_tab(ui: &mut Ui, def: &mut StandardDefinition, editable: bool, units: Units) {
    ui.label(t("What each pen draws on paper, mm. The built-in numbers are read-only; a copy of the project's keeps its own."));
    ui.add_space(4.0);
    ScrollArea::both().max_height(420.0).show(ui, |ui| {
        Grid::new("std-own-lw").striped(true).show(ui, |ui| {
            ui.label(RichText::new(t("Pen")).strong());
            for col in &def.line_weights.model {
                ui.label(RichText::new(units.scale(col.scale)).strong());
            }
            ui.end_row();
            for pen in 0..usize::from(bimcraft_core::pen::MAX_PEN) {
                ui.label((pen + 1).to_string());
                for col in &mut def.line_weights.model {
                    if let Some(width) = col.widths.get_mut(pen) {
                        ui.add_enabled(
                            editable,
                            DragValue::new(width).range(bimcraft_core::pen::WIDTH_RANGE).speed(0.005).fixed_decimals(2),
                        );
                    }
                }
                ui.end_row();
            }
        });
    });
    ui.add_space(6.0);
    ui.label(RichText::new(t("Annotation Pens (mm on paper)")).strong());
    Grid::new("std-own-lw-annotation").striped(true).show(ui, |ui| {
        for (pen, width) in def.line_weights.annotation.iter_mut().enumerate() {
            ui.label((pen + 1).to_string());
            ui.add_enabled(editable, DragValue::new(width).range(bimcraft_core::pen::WIDTH_RANGE).speed(0.005).fixed_decimals(2));
            if pen % 8 == 7 {
                ui.end_row();
            }
        }
    });
}

fn sheets_tab(ui: &mut Ui, def: &mut StandardDefinition, editable: bool) {
    ui.label(t("Each paper size's filing margin, borders and title block, mm. A standard defines A0 to A4; a copy may add sizes."));
    ui.add_space(4.0);
    ScrollArea::vertical().max_height(420.0).show(ui, |ui| {
        Grid::new("std-own-sheets").striped(true).show(ui, |ui| {
            for name in ["Paper", "Left", "Top", "Right", "Bottom", "Title width", "Title height", "Folds"] {
                ui.label(RichText::new(t(name)).strong());
            }
            ui.end_row();
            for (size, m) in &mut def.sheets {
                ui.label(size);
                for value in [&mut m.left, &mut m.top, &mut m.right, &mut m.bottom, &mut m.title_width, &mut m.title_height] {
                    ui.add_enabled(editable, DragValue::new(value).range(0.0..=bimcraft_core::model::MAX_PAPER).speed(0.5).max_decimals(2));
                }
                ui.add_enabled(editable, egui::Checkbox::without_text(&mut m.folding_marks));
                ui.end_row();
            }
        });
    });
}

fn object_styles_tab(ui: &mut Ui, def: &mut StandardDefinition, editable: bool) {
    ui.label(t("The pen each category draws its lines in, seen and cut. Categories a standard doesn't name stay the project's."));
    ui.add_space(4.0);
    ScrollArea::vertical().max_height(420.0).show(ui, |ui| {
        Grid::new("std-own-object-styles").striped(true).num_columns(3).show(ui, |ui| {
            ui.label(RichText::new(t("Category")).strong());
            ui.label(RichText::new(t("Projection Pen")).strong());
            ui.label(RichText::new(t("Cut Pen")).strong());
            ui.end_row();
            for (category, style) in &mut def.object_styles {
                ui.label(crate::lang::category(category, true));
                ui.add_enabled(editable, DragValue::new(&mut style.projection.0).range(0..=bimcraft_core::pen::MAX_PEN));
                ui.add_enabled(editable, DragValue::new(&mut style.cut.0).range(0..=bimcraft_core::pen::MAX_PEN));
                ui.end_row();
            }
        });
    });
}

fn units_option(ui: &mut Ui, salt: &str, units: &mut Option<Units>) {
    let project = t("Project").to_string();
    let names: Vec<String> = std::iter::once(project.clone())
        .chain(
            [Units::Millimetres, Units::Centimetres, Units::Metres, Units::Feet, Units::FeetInches]
                .into_iter()
                .map(|u| u.name().to_string()),
        )
        .collect();
    let mut now = units.map_or_else(|| project.clone(), |u| u.name().to_string());
    ComboBox::from_id_salt((salt, "units")).selected_text(&now).show_ui(ui, |ui| {
        for name in &names {
            ui.selectable_value(&mut now, name.clone(), name);
        }
    });
    *units = if now == project { None } else { Units::from_name(&now) };
}

fn decimals_option(ui: &mut Ui, salt: &str, decimals: &mut Option<u8>, units: Option<Units>) {
    let project = t("Project").to_string();
    if units.is_some_and(|u| matches!(u, Units::Inches | Units::FeetInches)) {
        *decimals = None;
        ui.label(tf("Not in {}", &[units.map_or("", Units::name)]));
        return;
    }
    let names: Vec<String> = std::iter::once(project.clone()).chain((0..=6).map(|d| d.to_string())).collect();
    let mut now = decimals.map_or_else(|| project.clone(), |d| d.to_string());
    ComboBox::from_id_salt((salt, "decimals")).selected_text(&now).show_ui(ui, |ui| {
        for name in &names {
            ui.selectable_value(&mut now, name.clone(), name);
        }
    });
    *decimals = if now == project { None } else { now.parse().ok() };
}

/// The lettering fields a standard's type edits, borrowed from it.
struct TextForm<'a> {
    font: &'a mut String,
    size: &'a mut f64,
    bold: &'a mut bool,
    italic: &'a mut bool,
    underline: &'a mut bool,
    width: &'a mut f64,
    color: &'a mut [u8; 3],
}

fn text_rows(ui: &mut Ui, salt: &str, f: &mut TextForm<'_>, fonts: &[String]) {
    let mut font = f.font.clone();
    let l = ui.label(t("Text Font"));
    ComboBox::from_id_salt((salt, "type-font")).selected_text(&font).width(240.0).height(320.0).show_ui(ui, |ui| {
        for name in fonts {
            ui.selectable_value(&mut font, name.clone(), name);
        }
    });
    let _ = l;
    *f.font = font;
    ui.end_row();
    ui.label(t("Text Size"));
    ui.add(DragValue::new(f.size).range(0.5..=50.0).speed(0.1).max_decimals(2).suffix(" mm"));
    ui.end_row();
    ui.label(t("Bold"));
    ui.checkbox(f.bold, "");
    ui.end_row();
    ui.label(t("Italic"));
    ui.checkbox(f.italic, "");
    ui.end_row();
    ui.label(t("Underline"));
    ui.checkbox(f.underline, "");
    ui.end_row();
    ui.label(t("Width Factor"));
    ui.add(DragValue::new(f.width).range(0.1..=10.0).speed(0.01).max_decimals(2));
    ui.end_row();
    ui.label(t("Color"));
    crate::colour::srgb(ui, f.color);
    ui.end_row();
}

fn level_type_fields(ui: &mut Ui, name: &str, t: &mut LevelType, fonts: &[String]) {
    Grid::new((name, "level-type-fields")).num_columns(2).min_col_width(140.0).show(ui, |ui| {
        ui.label("Units");
        units_option(ui, name, &mut t.units);
        ui.end_row();
        ui.label("Decimals");
        decimals_option(ui, name, &mut t.decimals, t.units);
        ui.end_row();
        ui.label("Show level name");
        ui.checkbox(&mut t.show_name, "");
        ui.end_row();
        ui.label("Marker");
        let mut symbol = match t.symbol {
            LevelSymbol::None => 0,
            LevelSymbol::Triangle => 1,
            LevelSymbol::Circle => 2,
            LevelSymbol::AnnotationFamily => 3,
        };
        let names = [t0("None"), t0("Triangle"), t0("Circle"), t0("Annotation Family")];
        ComboBox::from_id_salt((name, "level-symbol")).selected_text(&names[symbol]).show_ui(ui, |ui| {
            for (i, label) in names.iter().enumerate() {
                ui.selectable_value(&mut symbol, i, label);
            }
        });
        t.symbol = match symbol {
            1 => LevelSymbol::Triangle,
            2 => LevelSymbol::Circle,
            3 => LevelSymbol::AnnotationFamily,
            _ => LevelSymbol::None,
        };
        ui.end_row();
        ui.label("Symbol size");
        ui.add(DragValue::new(&mut t.symbol_size).range(0.0..=50.0).speed(0.1).max_decimals(2).suffix(" mm"));
        ui.end_row();
        ui.label(t0("Heads"));
        ComboBox::from_id_salt((name, "level-heads")).selected_text(crate::leveltypes::side_name(t.heads)).show_ui(ui, |ui| {
            for side in crate::leveltypes::SIDES {
                ui.selectable_value(&mut t.heads, side, crate::leveltypes::side_name(side));
            }
        });
        ui.end_row();
        let mut form = TextForm {
            font: &mut t.font,
            size: &mut t.text_size,
            bold: &mut t.bold,
            italic: &mut t.italic,
            underline: &mut t.underline,
            width: &mut t.width_factor,
            color: &mut t.text_color,
        };
        text_rows(ui, name, &mut form, fonts);
    });
}

fn spot_type_fields(ui: &mut Ui, name: &str, t: &mut SpotElevationType, fonts: &[String]) {
    Grid::new((name, "spot-type-fields")).num_columns(2).min_col_width(140.0).show(ui, |ui| {
        ui.label("Units");
        units_option(ui, name, &mut t.units);
        ui.end_row();
        ui.label("Decimals");
        decimals_option(ui, name, &mut t.decimals, t.units);
        ui.end_row();
        ui.label("Marker");
        let mut symbol = match t.symbol {
            SpotElevationSymbol::None => 0,
            SpotElevationSymbol::Triangle => 1,
            SpotElevationSymbol::Rectangle => 2,
            SpotElevationSymbol::AnnotationFamily => 3,
        };
        let names = [t0("None"), t0("Triangle"), t0("Rectangle"), t0("Annotation Family")];
        ComboBox::from_id_salt((name, "spot-symbol")).selected_text(&names[symbol]).show_ui(ui, |ui| {
            for (i, label) in names.iter().enumerate() {
                ui.selectable_value(&mut symbol, i, label);
            }
        });
        t.symbol = match symbol {
            1 => SpotElevationSymbol::Triangle,
            2 => SpotElevationSymbol::Rectangle,
            3 => SpotElevationSymbol::AnnotationFamily,
            _ => SpotElevationSymbol::None,
        };
        ui.end_row();
        ui.label("Symbol size");
        ui.add(DragValue::new(&mut t.symbol_size).range(0.0..=50.0).speed(0.1).max_decimals(2).suffix(" mm"));
        ui.end_row();
        let mut form = TextForm {
            font: &mut t.font,
            size: &mut t.text_size,
            bold: &mut t.bold,
            italic: &mut t.italic,
            underline: &mut t.underline,
            width: &mut t.width_factor,
            color: &mut t.text_color,
        };
        text_rows(ui, name, &mut form, fonts);
    });
}

fn t0(text: &str) -> String {
    t(text).to_string()
}

fn dimension_type_fields(ui: &mut Ui, name: &str, dim: &mut DimensionType, fonts: &[String]) {
    Grid::new((name, "dimension-type-fields")).num_columns(2).min_col_width(180.0).show(ui, |ui| {
        ui.label("Dimension String Type");
        let mut string = dim.string;
        ComboBox::from_id_salt((name, "dim-str"))
            .selected_text(match string {
                DimString::Continuous => t("Continuous"),
                DimString::Baseline => t("Baseline"),
                DimString::Ordinate => t("Ordinate"),
            })
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut string, DimString::Continuous, t("Continuous"));
                ui.selectable_value(&mut string, DimString::Baseline, t("Baseline"));
                ui.selectable_value(&mut string, DimString::Ordinate, t("Ordinate"));
            });
        dim.string = string;
        ui.end_row();

        ui.label("Tick Mark");
        let mut tick = dim.tick;
        ComboBox::from_id_salt((name, "dim-tick"))
            .selected_text(match tick {
                Tick::Diagonal => t("Diagonal"),
                Tick::Arrow => t("Arrow"),
                Tick::OpenArrow => t("Open Arrow"),
                Tick::Dot => t("Dot"),
                Tick::None => t("None"),
            })
            .show_ui(ui, |ui| {
                for (value, label) in [
                    (Tick::Diagonal, "Diagonal"),
                    (Tick::Arrow, "Arrow"),
                    (Tick::OpenArrow, "Open Arrow"),
                    (Tick::Dot, "Dot"),
                    (Tick::None, "None"),
                ] {
                    ui.selectable_value(&mut tick, value, t(label));
                }
            });
        dim.tick = tick;
        ui.end_row();
        ui.label("Tick Mark Size");
        ui.add(DragValue::new(&mut dim.tick_size).range(0.0..=50.0).speed(0.1).max_decimals(2).suffix(" mm"));
        ui.end_row();
        ui.label("Line Weight");
        ui.add(DragValue::new(&mut dim.line_pen.0).range(0..=bimcraft_core::pen::MAX_PEN));
        ui.end_row();
        ui.label("Tick Mark Line Weight");
        ui.add(DragValue::new(&mut dim.tick_pen.0).range(0..=bimcraft_core::pen::MAX_PEN));
        ui.end_row();
        ui.label("Dimension Line Extension");
        ui.add(DragValue::new(&mut dim.line_extension).range(0.0..=50.0).speed(0.1).max_decimals(2).suffix(" mm"));
        ui.end_row();
        ui.label("Witness Line Control");
        let mut witness = dim.witness;
        ComboBox::from_id_salt((name, "dim-witness"))
            .selected_text(match witness {
                Witness::GapToElement => t("Gap to Element"),
                Witness::Fixed => t("Fixed to Dimension Line"),
            })
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut witness, Witness::GapToElement, t("Gap to Element"));
                ui.selectable_value(&mut witness, Witness::Fixed, t("Fixed to Dimension Line"));
            });
        dim.witness = witness;
        ui.end_row();
        for (label, value) in [
            ("Witness Line Length", &mut dim.witness_length),
            ("Witness Line Gap to Element", &mut dim.witness_gap),
            ("Witness Line Extension", &mut dim.witness_extension),
            ("Baseline Spacing", &mut dim.baseline_spacing),
            ("Text Offset", &mut dim.text_offset),
        ] {
            ui.label(label);
            ui.add(DragValue::new(value).range(0.0..=50.0).speed(0.1).max_decimals(2).suffix(" mm"));
            ui.end_row();
        }
        ui.label("Center Marks");
        ui.checkbox(&mut dim.centre_mark, "");
        ui.end_row();
        ui.label("Color");
        crate::colour::srgb(ui, &mut dim.color);
        ui.end_row();
        ui.label("Text Font");
        let mut font = dim.font.clone();
        ComboBox::from_id_salt((name, "dim-font")).selected_text(&font).width(240.0).height(320.0).show_ui(ui, |ui| {
            for font_name in fonts {
                ui.selectable_value(&mut font, font_name.clone(), font_name);
            }
        });
        dim.font = font;
        ui.end_row();
        ui.label("Text Size");
        ui.add(DragValue::new(&mut dim.text_size).range(0.1..=100.0).speed(0.1).max_decimals(2).suffix(" mm"));
        ui.end_row();
        ui.label("Bold");
        ui.checkbox(&mut dim.bold, "");
        ui.end_row();
        ui.label("Italic");
        ui.checkbox(&mut dim.italic, "");
        ui.end_row();
        ui.label("Underline");
        ui.checkbox(&mut dim.underline, "");
        ui.end_row();
        ui.label("Width Factor");
        ui.add(DragValue::new(&mut dim.width_factor).range(0.1..=10.0).speed(0.01).max_decimals(2));
        ui.end_row();
        ui.label("Text Background");
        let mut background = dim.background;
        ComboBox::from_id_salt((name, "dim-background"))
            .selected_text(match background {
                Background::Opaque => t("Opaque"),
                Background::Transparent => t("Transparent"),
            })
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut background, Background::Opaque, t("Opaque"));
                ui.selectable_value(&mut background, Background::Transparent, t("Transparent"));
            });
        dim.background = background;
        ui.end_row();
        ui.label("Read Convention");
        let mut read = dim.read;
        ComboBox::from_id_salt((name, "dim-read"))
            .selected_text(match read {
                Read::UpThenLeft => t("Up, then Left"),
                Read::UpThenRight => t("Up, then Right"),
            })
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut read, Read::UpThenLeft, t("Up, then Left"));
                ui.selectable_value(&mut read, Read::UpThenRight, t("Up, then Right"));
            });
        dim.read = read;
        ui.end_row();
        ui.label("Units Format");
        units_option(ui, name, &mut dim.units);
        ui.end_row();
        ui.label("Decimal Places");
        decimals_option(ui, name, &mut dim.decimals, dim.units);
        ui.end_row();
        for (label, value, hint) in [
            ("Radius Symbol", &mut dim.radius_symbol, "R"),
            ("Diameter Symbol", &mut dim.diameter_symbol, "Ø"),
            ("Equality Text", &mut dim.equality_text, "EQ"),
        ] {
            ui.label(label);
            ui.add(TextEdit::singleline(value).hint_text(hint).desired_width(120.0));
            ui.end_row();
        }
    });
}

fn dimension_preview(ui: &mut Ui, m: &Model, _dim: &DimensionType) {
    let values = [-2500.0, 0.0, 3600.0].map(|mm| m.length(mm)).join("   ");
    ui.label(tf("Preview: {}", &[&values]));
}

fn dimensions_tab(ui: &mut Ui, def: &mut StandardDefinition, editable: bool, m: &Model, fonts: &[String]) {
    ui.label(t("The dimension type this standard owns: every setting a project dimension type has."));
    ui.add_space(4.0);
    let mut name = def.dimension_type_name.clone().unwrap_or_else(|| def.standard_dimension().0);
    ui.horizontal(|ui| {
        ui.label(t("Type name"));
        let r = ui.add_enabled(editable, TextEdit::singleline(&mut name).desired_width(280.0));
        if r.changed() {
            def.dimension_type_name = (!name.trim().is_empty()).then(|| name.trim().to_string());
        }
    });
    let (type_name, mut dimension_type) = def.standard_dimension();
    ui.add_enabled_ui(editable, |ui| {
        ui.collapsing(type_name, |ui| dimension_type_fields(ui, "standard-dimension", &mut dimension_type, fonts));
    });
    def.dimension_type = Some(dimension_type.clone());
    dimension_preview(ui, m, &dimension_type);
    ui.add_space(8.0);
    ui.label(RichText::new(t("Level heads owned by this standard")).strong());
    ui.label(t("Their units, precision, marker and lettering are edited here; Save writes them into the standard and the project."));
    let mut adopted_level = def.adopted_level_head().map(|(name, _)| name.clone());
    let mut level_name = adopted_level.clone().unwrap_or_default();
    ui.horizontal(|ui| {
        ui.label(t("Level head type name"));
        let r = ui.add_enabled(editable, TextEdit::singleline(&mut level_name).desired_width(280.0));
        if r.changed()
            && let Some(old) = &adopted_level
        {
            let new = level_name.trim();
            if !new.is_empty()
                && new != old
                && !def.level_heads.contains_key(new)
                && let Some(value) = def.level_heads.remove(old)
            {
                def.level_heads.insert(new.to_string(), value);
                def.level_type_name = Some(new.to_string());
                adopted_level = Some(new.to_string());
            }
        }
    });
    if let Some(name) = adopted_level.clone()
        && let Some(head) = def.level_heads.get_mut(&name)
    {
        let salt = format!("level-{name}");
        ui.collapsing(format!("{name} — {}", t("adopted")), |ui| level_type_fields(ui, &salt, head, fonts));
    }
    if def.level_heads.len() > 1 {
        ui.label(t("Other level types stay with the project and are not edited here."));
    }
    let level_signs = bimcraft_core::elevation_types::level_signs(m);
    let levels = match def.adopted_level_head() {
        Some((_, head)) => [-450.0, 0.0, 3600.0].map(|z| head.format().text(z, m.units, m.decimals, &level_signs)).join("   "),
        None => String::new(),
    };
    ui.label(tf("Preview: levels {}", &[&levels]));
    ui.add_space(6.0);
    ui.label(RichText::new(t("Spot elevations owned by this standard")).strong());
    let mut adopted_spot = def.adopted_spot_elevation().map(|(name, _)| name.clone());
    let mut spot_name = adopted_spot.clone().unwrap_or_default();
    ui.horizontal(|ui| {
        ui.label(t("Spot elevation type name"));
        let r = ui.add_enabled(editable, TextEdit::singleline(&mut spot_name).desired_width(280.0));
        if r.changed()
            && let Some(old) = &adopted_spot
        {
            let new = spot_name.trim();
            if !new.is_empty()
                && new != old
                && !def.spot_elevations.contains_key(new)
                && let Some(value) = def.spot_elevations.remove(old)
            {
                def.spot_elevations.insert(new.to_string(), value);
                def.spot_type_name = Some(new.to_string());
                adopted_spot = Some(new.to_string());
            }
        }
    });
    if let Some(name) = adopted_spot.clone()
        && let Some(spot) = def.spot_elevations.get_mut(&name)
    {
        let salt = format!("spot-{name}");
        ui.collapsing(format!("{name} — {}", t("adopted")), |ui| spot_type_fields(ui, &salt, spot, fonts));
    }
    if def.spot_elevations.len() > 1 {
        ui.label(t("Other spot elevation types stay with the project and are not edited here."));
    }
    let spot_signs = bimcraft_core::elevation_types::spot_signs(m);
    let spots = match def.adopted_spot_elevation() {
        Some((_, spot)) => [-450.0, 0.0, 3600.0].map(|z| spot.format().text(z, m.units, m.decimals, &spot_signs)).join("   "),
        None => String::new(),
    };
    ui.label(tf("Preview: spot elevations {}", &[&spots]));
    ui.add_space(8.0);
    ui.label(RichText::new(t("Title Block")).strong());
    match def.adopted_title_block() {
        Some((name, block)) => ui.label(format!("{name} — {:.0} × {:.0} mm", block.width, block.height)),
        None => ui.label(t("The built-in title box")),
    };
    ui.add_space(8.0);
    ui.label(RichText::new(t("Section Head")).strong());
    let mut adopted_section = def.adopted_section_type().map(|(name, _)| name.clone());
    let mut section_name = adopted_section.clone().unwrap_or_default();
    ui.horizontal(|ui| {
        ui.label(t("Section type name"));
        let r = ui.add_enabled(editable, TextEdit::singleline(&mut section_name).desired_width(280.0));
        if r.changed()
            && let Some(old) = &adopted_section
        {
            let new = section_name.trim();
            if !new.is_empty()
                && new != old
                && !def.section_types.contains_key(new)
                && let Some(value) = def.section_types.remove(old)
            {
                def.section_types.insert(new.to_string(), value);
                def.section_type_name = Some(new.to_string());
                adopted_section = Some(new.to_string());
            }
        }
    });
    if let Some((_, section)) = def.adopted_section_type() {
        let number = section.heading.label.as_deref().unwrap_or("1");
        ui.label(format!("{}: {number}—1", t("Preview")));
        ui.label(format!("{}: {:?} / {:?}", t("Numbering"), section.numbering.mode, section.numbering.style));
    }
    ui.add_space(6.0);
    ui.label(RichText::new(t("Elevation Head")).strong());
    let mut adopted_elevation = def.adopted_elevation_type().map(|(name, _)| name.clone());
    let mut elevation_name = adopted_elevation.clone().unwrap_or_default();
    ui.horizontal(|ui| {
        ui.label(t("Elevation type name"));
        let r = ui.add_enabled(editable, TextEdit::singleline(&mut elevation_name).desired_width(280.0));
        if r.changed()
            && let Some(old) = &adopted_elevation
        {
            let new = elevation_name.trim();
            if !new.is_empty()
                && new != old
                && !def.elevation_types.contains_key(new)
                && let Some(value) = def.elevation_types.remove(old)
            {
                def.elevation_types.insert(new.to_string(), value);
                def.elevation_type_name = Some(new.to_string());
                adopted_elevation = Some(new.to_string());
            }
        }
    });
    if let Some((_, elevation)) = def.adopted_elevation_type() {
        let number = elevation.heading.label.as_deref().unwrap_or("А");
        ui.label(format!("{}: {number}—А", t("Preview")));
        ui.label(format!("{}: {:?} / {:?}", t("Numbering"), elevation.numbering.mode, elevation.numbering.style));
    }
    ui.add_space(6.0);
    ui.label(RichText::new(t("Text Types")).strong());
    if def.text_types.is_empty() {
        ui.label(t("None"));
    }
    for (name, text) in &def.text_types {
        ui.label(format!("{name}  —  {:.1} mm", text.size));
    }
    ui.add_space(6.0);
    ui.label(RichText::new(t("Annotation Families")).strong());
    if def.annotation_families.is_empty() {
        ui.label(t("Built-in heads"));
    }
    for name in def.annotation_families.keys() {
        ui.label(name);
    }
}

impl BimApp {
    /// The Technical Standards modal dialog.
    pub(crate) fn standards_window(&mut self, ctx: &Context) {
        let Some(mut d) = self.standards_dialog.take() else { return };
        let (mut ok, mut apply, mut cancel) = (false, false, false);
        let (mut create_copy, mut save, mut delete, mut rename) = (false, false, false, false);
        let (mut import_standard, mut export_standard) = (false, false);
        let (mut save_as_mine, mut adopt, mut duplicate_now) = (false, false, false);
        let m = std::sync::Arc::clone(&self.session.model);
        if d.selected != d.base_shown {
            d.selected_custom = None;
            d.base_shown = d.selected;
        }
        if let Some(name) = &d.selected_custom {
            if d.loaded.as_deref() != Some(name.as_str()) {
                d.draft = m.standards.get(name).cloned();
                d.rename = d.draft.as_ref().map(|x| x.name.clone()).unwrap_or_default();
                d.loaded = Some(name.clone());
            }
        } else {
            d.draft = None;
            d.loaded = None;
        }
        let key = d.key();
        let custom = d.selected_custom.is_some();
        let active = self.session.model.standard_code() == Some(key.as_str());
        let differs = active && !self.session.model.standard_differs().is_empty();
        let mut shown = d.shown();
        let editable = custom;
        let fonts = bimcraft_core::text::families();

        let r = Modal::new(UiId::unique("technical-standards-dialog"), t("Technical Standards")).width(820.0).show(ctx, |ui| {
            popup::body(ui, |ui| {
                ui.add_space(4.0);
                ui.label(t(
                    "A built-in standard is read-only: to change its pens, styles, sheets or annotation types, make your own copy. \
                     A standard of the project's is edited whole.",
                ));
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.label(RichText::new(t("Standard Preset:")).strong());
                    let selector = ComboBox::from_id_salt("standards-selector")
                        .selected_text(shown.name.clone())
                        .width(320.0)
                        .show_ui(ui, |ui| {
                            for std in TechnicalStandard::ALL {
                                if ui.selectable_label(d.selected == std && d.selected_custom.is_none(), std.label()).clicked() {
                                    d.selected = std;
                                    d.selected_custom = None;
                                    d.base_shown = std;
                                }
                            }
                            for (name, definition) in &m.standards {
                                let chosen = d.selected_custom.as_ref() == Some(name);
                                if ui.selectable_label(chosen, format!("{} ({})", definition.name, t("Custom"))).clicked() {
                                    d.selected = definition.base_builtin().unwrap_or(TechnicalStandard::Iso);
                                    d.selected_custom = Some(name.clone());
                                    d.base_shown = d.selected;
                                }
                            }
                        });
                    // With the preset selector focused, Up and Down walk the presets: the open tab stays as it is.
                    if selector.response.clicked() {
                        selector.response.request_focus();
                    }
                    if selector.response.has_focus() && !ui.ctx().egui_wants_keyboard_input() {
                        let step = ui.input(|i| {
                            if i.key_pressed(Key::ArrowDown) {
                                Some(1)
                            } else if i.key_pressed(Key::ArrowUp) {
                                Some(-1)
                            } else {
                                None
                            }
                        });
                        if let Some(step) = step {
                            let presets: Vec<(Option<TechnicalStandard>, Option<String>)> = TechnicalStandard::ALL
                                .iter()
                                .map(|std| (Some(*std), None))
                                .chain(m.standards.keys().map(|name| (None, Some(name.clone()))))
                                .collect();
                            let current = if let Some(name) = &d.selected_custom {
                                presets.iter().position(|(_, custom)| custom.as_deref() == Some(name.as_str()))
                            } else {
                                presets.iter().position(|(builtin, _)| *builtin == Some(d.selected))
                            };
                            let next = match current {
                                Some(index) if !presets.is_empty() => {
                                    (index as i32 + step).rem_euclid(presets.len() as i32) as usize
                                }
                                _ => 0,
                            };
                            if let Some((Some(std), _)) = presets.get(next) {
                                d.selected = *std;
                                d.selected_custom = None;
                                d.base_shown = *std;
                            } else if let Some((_, Some(name))) = presets.get(next) {
                                d.selected = m.standards.get(name).and_then(|d| d.base_builtin()).unwrap_or(TechnicalStandard::Iso);
                                d.selected_custom = Some(name.clone());
                                d.base_shown = d.selected;
                            }
                        }
                    }
                    if active {
                        ui.label(RichText::new(t("Active")).strong());
                    }
                    ui.label(if editable { t("Custom") } else { t("Built-in — read-only") });
                });
                if let Some(error) = &d.error {
                    ui.colored_label(ui.visuals().error_fg_color, error);
                }
                if differs {
                    ui.add_space(4.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.label(tf("This project differs from {}", &[&shown.name]));
                        save_as_mine = ui.button(t("Save as my standard")).clicked();
                        adopt = ui.button(tf("Adopt {}", &[&shown.name])).clicked();
                    });
                }
                if d.duplicate {
                    ui.add_space(4.0);
                    ui.group(|ui| {
                        ui.label(RichText::new(t("Duplicate standard")).strong());
                        ui.horizontal(|ui| {
                            ui.label(t("Standard name"));
                            ui.add(TextEdit::singleline(&mut d.duplicate_name).desired_width(260.0));
                        });
                        ui.label(tf("Based on {}", &[&shown.name]));
                        ui.checkbox(&mut d.duplicate_from_project, t("Start from the project's current settings"));
                        ui.horizontal(|ui| {
                            duplicate_now = ui.button(t("Create")).clicked();
                            if ui.button(t("Cancel")).clicked() {
                                d.duplicate = false;
                            }
                        });
                    });
                }
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    for (i, label) in TABS.iter().enumerate() {
                        if ui.selectable_label(d.tab == i, t(label)).clicked() {
                            d.tab = i;
                        }
                    }
                });
                ui.separator();

                ScrollArea::vertical().auto_shrink([false, true]).max_height(360.0).show(ui, |ui| {
                    ui.add_enabled_ui(editable, |ui| match d.tab {
                        0 => overview_tab(ui, &mut shown, editable),
                        1 => line_weights_tab(ui, &mut shown, editable, m.units),
                        2 => sheets_tab(ui, &mut shown, editable),
                        3 => object_styles_tab(ui, &mut shown, editable),
                        _ => dimensions_tab(ui, &mut shown, editable, &m, &fonts),
                    });
                });

                ui.separator();
                ui.horizontal(|ui| {
                    ui.checkbox(&mut d.adapt_units, t("Adapt Project Units"));
                    ui.checkbox(&mut d.adapt_line_weights, t("Adapt Line Weights"));
                    ui.checkbox(&mut d.adapt_object_styles, t("Adapt Object Styles"));
                    ui.checkbox(&mut d.adopt_dimensions, t("Adopt Dimensions & Annotations"))
                        .on_hover_text(t("Gives every dimension the standard's dimension type, puts its level heads and spot elevation types into the project, refuses another dimension type while it is on, and keeps that state with the project."));
                });
                if editable {
                    ui.horizontal(|ui| {
                        ui.label(t("Standard name"));
                        ui.add(TextEdit::singleline(&mut d.rename).desired_width(220.0))
                            .on_hover_text(t("Type a new name, then Rename: everything that names the standard follows."));
                        save = ui.button(t("Save")).clicked();
                        rename = ui.button(t("Rename")).clicked();
                        delete = ui.button(t("Delete")).clicked();
                        export_standard = ui.button(t("Export…")).clicked();
                        import_standard = ui.button(t("Import…")).clicked();
                    });
                } else {
                    ui.horizontal(|ui| {
                        create_copy = ui.button(t("Duplicate…")).clicked();
                        import_standard = ui.button(t("Import…")).clicked();
                    });
                }
            });
            popup::footer(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                        apply = ui.button(t("Apply")).clicked();
                        cancel = ui.button(t("Cancel")).clicked();
                        ok = ui.button(t("OK")).clicked();
                    });
                });
            });
        });

        // What the person asked for, one command at a time; a refusal stays in the dialog to fix.
        if custom {
            d.draft = Some(shown.clone());
        }
        let mut done = false;
        if d.duplicate && duplicate_now {
            let like = key.clone();
            let p = json!({
                "name": d.duplicate_name.trim(),
                "like": like,
                "from_project": d.duplicate_from_project,
                "set": true,
            });
            match self.exec("custom_standard", &p) {
                Ok(_) => {
                    if let Some(name) = self.session.model.standards.keys().find(|n| **n == d.duplicate_name.trim()).cloned() {
                        d.selected_custom = Some(name.clone());
                        d.selected = self.session.model.standards[&name].base_builtin().unwrap_or(TechnicalStandard::Iso);
                        d.base_shown = d.selected;
                        d.loaded = Some(name);
                        d.draft = self.session.model.standards.get(d.duplicate_name.trim()).cloned();
                        d.rename = d.draft.as_ref().map(|x| x.name.clone()).unwrap_or_default();
                        d.duplicate = false;
                        d.error = None;
                    }
                }
                Err(e) => d.error = Some(e),
            }
            done = true;
        }
        if create_copy {
            d.duplicate = true;
            d.duplicate_name = copy_name(&self.session.model, &shown.name);
            d.duplicate_from_project = true;
        }
        if save_as_mine {
            let p = duplicate_params(&self.session.model);
            match self.exec("custom_standard", &p) {
                Ok(_) => {
                    let name = p["name"].as_str().unwrap_or_default().to_string();
                    d.selected_custom = Some(name.clone());
                    d.selected = self
                        .session
                        .model
                        .standards
                        .get(&name)
                        .and_then(StandardDefinition::base_builtin)
                        .unwrap_or(TechnicalStandard::Iso);
                    d.base_shown = d.selected;
                    d.loaded = Some(name.clone());
                    d.draft = self.session.model.standards.get(&name).cloned();
                    d.rename = name;
                    d.error = None;
                }
                Err(e) => d.error = Some(e),
            }
            done = true;
        }
        if adopt {
            let set = key.clone();
            if self
                .exec(
                    "standard",
                    &json!({
                        "set": set,
                        "adapt_line_weights": d.adapt_line_weights,
                        "adapt_object_styles": d.adapt_object_styles,
                        "adapt_units": d.adapt_units,
                        "adapt_annotation_types": d.adopt_dimensions,
                        "adopt_dimension_types": d.adopt_dimensions,
                    }),
                )
                .is_err()
            {
                d.error = Some(self.status.text.clone());
            }
            done = true;
        }
        if save || rename {
            let name = d.selected_custom.clone().unwrap_or_default();
            if rename {
                if d.rename.trim().is_empty() || d.rename.trim() == name {
                    d.error = Some(t("Type a new name next to Rename first.").to_string());
                } else {
                    match self.exec("custom_standard", &json!({"name": name, "rename": d.rename.trim()})) {
                        Ok(_) => {
                            let to = d.rename.trim().to_string();
                            d.selected_custom = Some(to.clone());
                            d.loaded = Some(to.clone());
                            d.rename = to.clone();
                            d.draft = self.session.model.standards.get(&to).cloned();
                            d.error = None;
                        }
                        Err(e) => d.error = Some(e),
                    }
                }
            } else if save {
                let mut p = serde_json::to_value(&shown).unwrap_or_else(|_| json!({}));
                if let Some(o) = p.as_object_mut() {
                    o.insert("name".into(), json!(name));
                }
                match self.exec("custom_standard", &p) {
                    Ok(_) => {
                        d.error = None;
                        d.draft = self.session.model.standards.get(&name).cloned();
                    }
                    Err(e) => d.error = Some(e),
                }
            }
            done = true;
        }
        if delete {
            let name = d.selected_custom.clone().unwrap_or_default();
            // The project can't lose the standard it follows: switch to the one this copy is based on first, then delete it.
            let mut can_delete = true;
            if self.session.model.standard_code() == Some(name.as_str()) {
                let target = self
                    .session
                    .model
                    .standards
                    .get(&name)
                    .map(|definition| {
                        definition
                            .base
                            .as_ref()
                            .and_then(|base| base.custom.clone())
                            .or_else(|| definition.base_builtin().map(|std| std.code().to_string()))
                            .unwrap_or_else(|| "iso".to_string())
                    })
                    .unwrap_or_else(|| "iso".to_string());
                if let Err(e) = self.exec("standard", &json!({"set": target, "adapt_all": false, "adopt_dimension_types": false})) {
                    d.error = Some(e);
                    can_delete = false;
                }
            }
            if can_delete {
                match self.exec("custom_standard", &json!({"name": name, "delete": true})) {
                    Ok(_) => {
                        d.selected_custom = None;
                        d.selected = TechnicalStandard::Iso;
                        d.base_shown = d.selected;
                        d.draft = None;
                        d.loaded = None;
                        d.error = None;
                    }
                    Err(e) => d.error = Some(e),
                }
            }
            done = true;
        }
        if import_standard {
            let dialog = rfd::AsyncFileDialog::new().add_filter(t("BIMCraft standard"), &[bimcraft_core::files::STANDARD]);
            self.ask_file(ctx, dialog, false, |app, path| {
                app.import_standard_file(&path);
            });
        }
        if export_standard && let Some(name) = d.selected_custom.clone() {
            let dialog = rfd::AsyncFileDialog::new()
                .add_filter(t("BIMCraft standard"), &[bimcraft_core::files::STANDARD])
                .set_file_name(bimcraft_core::files::file_name(&name, bimcraft_core::files::STANDARD));
            self.ask_file(ctx, dialog, true, move |app, path| {
                app.export_standard_file(&name, &path);
            });
        }
        if (ok || apply) && !done {
            // A standard of the project's is saved first: Apply and OK keep the edits the dialog made, as Save does. Only then
            // is the standard applied to the project.
            let mut failed = false;
            if let Some(name) = d.selected_custom.clone() {
                let mut p = serde_json::to_value(&shown).unwrap_or_else(|_| json!({}));
                if let Some(o) = p.as_object_mut() {
                    o.insert("name".into(), json!(name));
                }
                match self.exec("custom_standard", &p) {
                    Ok(_) => {
                        d.error = None;
                        d.draft = self.session.model.standards.get(&name).cloned();
                    }
                    Err(e) => {
                        d.error = Some(e);
                        failed = true;
                    }
                }
            }
            if !failed {
                let set = key.clone();
                let p = json!({
                    "set": set,
                    "adapt_line_weights": d.adapt_line_weights,
                    "adapt_object_styles": d.adapt_object_styles,
                    "adapt_units": d.adapt_units,
                    "adapt_annotation_types": d.adopt_dimensions,
                    "adopt_dimension_types": d.adopt_dimensions,
                });
                match self.exec("standard", &p) {
                    Ok(_) => {
                        d.error = None;
                        if ok {
                            return;
                        }
                    }
                    Err(e) => d.error = Some(e),
                }
            }
        }
        if cancel || r.should_close() || r.escape_anywhere() {
            return;
        }
        self.standards_dialog = Some(d);
    }

    /// The standard of the `.bimstd` at `path` brought in and made the project's; whether it was.
    pub(crate) fn import_standard_file(&mut self, path: &std::path::Path) -> bool {
        let p = json!({"path": path.to_string_lossy(), "set": true});
        match self.run("custom_standard_import", p) {
            Some(v) => {
                let name = v["name"].as_str().unwrap_or_default().to_string();
                self.status = crate::Status { text: tf("Imported standard {}.", &[&name]), error: false, folders: Vec::new() };
                // The dialog is opened again on the imported standard.
                self.standards_dialog = None;
                true
            }
            None => false,
        }
    }

    /// Standard `name` written to `path` as a `.bimstd`; whether it was.
    pub(crate) fn export_standard_file(&mut self, name: &str, path: &std::path::Path) -> bool {
        let p = json!({"name": name, "path": path.to_string_lossy()});
        match self.run("custom_standard_export", p) {
            Some(v) => {
                let written = v["path"].as_str().unwrap_or_default().to_string();
                self.status = crate::Status { text: tf("Exported standard to {}.", &[&written]), error: false, folders: Vec::new() };
                true
            }
            None => false,
        }
    }
}
