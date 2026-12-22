//! The Vietnamese preset, TCVN construction drawing conventions (TCVN 5570, TCVN 5671, TCVN 7285,
//! TCVN 7583-1, TCVN 8): its sheets, line weights, object styles, text types and section,
//! elevation, level and spot heads. The numbers are a starting point typed from public standard summaries;
//! they are not a certification.

use std::collections::BTreeMap;

use serde_json::json;

use super::{DimensionStyle, ProjectionMethod, SheetMargins, StandardDefinition, Terminator, TextPlacement};
use crate::elevation_types::{LevelSymbol, LevelType, SpotElevationSymbol, SpotElevationType};
use crate::family::{Align, Category, Expr, Family, Kind, Label, Parameter, Symbol, VAlign};
use crate::headings::{
    ElevationMarker, ElevationType, Heading, HeadingFamily, NumberStyle, Numbering, NumberingMode, SectionMarker, SectionType,
};
use crate::pen::{LineWeights, Pen};
use crate::styles::ObjectStyle;
use crate::text::TextType;
use crate::units::Units;

/// The name the preset gives its owned types.
const NAME: &str = "VN";

/// TCVN 7285:2003 (ISO 5457): A0 to A4, 20 mm left filing margin, 10 mm borders on A0-A1 and 5 mm on A2-A4,
/// folding marks on A0 to A3.
pub(super) fn sheet_margins(size: &str) -> SheetMargins {
    let other = if matches!(size, "A0" | "A1") { 10.0 } else { 5.0 };
    SheetMargins {
        left: 20.0,
        top: other,
        right: other,
        bottom: other,
        title_width: 185.0,
        title_height: 45.0,
        folding_marks: matches!(size, "A0" | "A1" | "A2" | "A3"),
    }
}

/// TCVN 8: metric line weight series anchored to BIMCraft millimetre pens.
pub(super) fn line_weights(_units: Units) -> LineWeights {
    LineWeights::default_for(Units::Millimetres)
}

/// TCVN 5570 / TCVN 5671: hierarchy of cut and projected architectural and structural line weights.
pub(super) fn object_styles() -> BTreeMap<&'static str, ObjectStyle> {
    let style = |cut: f64, projection: f64| ObjectStyle::pens(Pen::nearest(projection), Pen::nearest(cut));
    BTreeMap::from([
        ("wall", style(0.50, 0.25)),
        ("column", style(0.70, 0.25)),
        ("beam", style(0.60, 0.25)),
        ("footing", style(0.50, 0.25)),
        ("floor", style(0.50, 0.18)),
        ("roof", style(0.50, 0.18)),
        ("ceiling", style(0.35, 0.18)),
        ("door", style(0.35, 0.18)),
        ("window", style(0.35, 0.18)),
        ("stair", style(0.50, 0.25)),
        ("railing", style(0.35, 0.20)),
        ("grid", style(0.18, 0.18)),
        ("level", style(0.18, 0.18)),
        ("section", style(0.25, 0.18)),
        ("elevation", style(0.25, 0.18)),
        ("dimension", style(0.18, 0.18)),
        ("text", style(0.18, 0.18)),
        ("furniture", style(0.18, 0.18)),
        ("plumbing", style(0.25, 0.18)),
        ("equipment", style(0.25, 0.18)),
    ])
}

/// TCVN 7583-1 / TCVN 5671: oblique 45-degree architectural ticks with text above the dimension line.
pub(super) fn dimension_style() -> DimensionStyle {
    DimensionStyle {
        terminator: Terminator::Tick45,
        text_placement: TextPlacement::AboveLine,
        witness_overshoot_mm: 2.5,
        witness_gap_mm: 1.5,
        text_height_mm: 2.5,
    }
}

fn lettering(size: f64) -> TextType {
    TextType { font: crate::text::LETTERING.to_string(), size, ..TextType::default() }
}

fn text_parameter(name: &str) -> Parameter {
    Parameter {
        name: name.to_string(),
        kind: Kind::Text,
        instance: true,
        value: json!(""),
        formula: None,
        group: None,
        shared: None,
        reporting: false,
        of: None,
    }
}

fn label(value: &str, at: [f64; 2]) -> Symbol {
    Symbol {
        text: Some(Label {
            at: [Expr::Number(at[0]), Expr::Number(at[1])],
            height: Expr::Number(2.5),
            value: value.to_string(),
            align: Align::Left,
            text_type: None,
            valign: VAlign::Middle,
            wrap: None,
            box_height: None,
            angle: None,
            parts: Vec::new(),
        }),
        ..Symbol::default()
    }
}

fn annotation_family(parameters: &[(&str, &str)]) -> Family {
    Family {
        category: Category::Annotation,
        text_upright: true,
        parameters: parameters.iter().map(|(name, _)| text_parameter(name)).collect(),
        types: BTreeMap::from([("Standard".to_string(), BTreeMap::new())]),
        symbols: parameters.iter().enumerate().map(|(i, (_, value))| label(value, [0.0, -(i as f64) * 5.0])).collect(),
        ..Family::default()
    }
}

fn heading_family(name: &str, bindings: &[(&str, &str)]) -> HeadingFamily {
    HeadingFamily {
        family: name.to_string(),
        type_name: Some("Standard".to_string()),
        offset: [0.0, 0.0],
        params: BTreeMap::new(),
        bindings: bindings.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect(),
    }
}

fn annotation_families() -> BTreeMap<String, Family> {
    BTreeMap::from([
        (format!("{NAME} – Section Head"), annotation_family(&[("Title", "{Title}"), ("Mark", "{Mark}")])),
        (format!("{NAME} – Elevation Head"), annotation_family(&[("Title", "{Title}"), ("Mark", "{Mark}")])),
        (format!("{NAME} – Level Head"), annotation_family(&[("Name", "{Name}"), ("Elevation", "{Elevation}")])),
        (format!("{NAME} – Spot Head"), annotation_family(&[("Value", "{Value}")])),
    ])
}

/// `VN – Section`: flag and tick, `1—1` Arabic section cut numbering per TCVN 5671.
fn section_type() -> SectionType {
    SectionType {
        start_marker: SectionMarker::Flag,
        end_marker: SectionMarker::Tick,
        heading: Heading {
            family: Some(heading_family(&format!("{NAME} – Section Head"), &[("Title", "{name}"), ("Mark", "{number}")])),
            text_offset: [0.0, 0.0],
            label: Some("{number}".to_string()),
        },
        numbering: Numbering {
            mode: NumberingMode::Auto,
            style: NumberStyle::Arabic,
            next: None,
            prefix: String::new(),
            suffix: String::new(),
            separator: "—".to_string(),
            exclude: Vec::new(),
        },
        font: crate::text::LETTERING.to_string(),
        text_size: 2.5,
        ..SectionType::default()
    }
}

/// `VN – Elevation`: circle-flag elevation marker.
fn elevation_type() -> ElevationType {
    ElevationType {
        marker: ElevationMarker::CircleFlag,
        heading: Heading {
            family: Some(heading_family(&format!("{NAME} – Elevation Head"), &[("Title", "{name}"), ("Mark", "{number}")])),
            text_offset: [0.0, 0.0],
            label: Some("{number}".to_string()),
        },
        numbering: Numbering {
            mode: NumberingMode::Auto,
            style: NumberStyle::Arabic,
            next: None,
            prefix: String::new(),
            suffix: String::new(),
            separator: "—".to_string(),
            exclude: Vec::new(),
        },
        font: crate::text::LETTERING.to_string(),
        text_size: 2.5,
        ..ElevationType::default()
    }
}

/// `VN – Level Head`: metres to three decimal places (`±0.000`, `+3.600`), open triangle marker.
fn level_type() -> LevelType {
    LevelType {
        units: Some(Units::Metres),
        decimals: Some(3),
        heading: Heading {
            family: Some(heading_family(&format!("{NAME} – Level Head"), &[("Name", "{name}"), ("Elevation", "{value}")])),
            text_offset: [0.0, 0.0],
            label: None,
        },
        show_name: true,
        symbol: LevelSymbol::Triangle,
        font: crate::text::LETTERING.to_string(),
        text_size: 2.5,
        ..LevelType::default()
    }
}

/// `VN – Spot Elevation`: metres to three decimal places in rectangular box.
fn spot_type() -> SpotElevationType {
    SpotElevationType {
        units: Some(Units::Metres),
        decimals: Some(3),
        heading: Heading {
            family: Some(heading_family(&format!("{NAME} – Spot Head"), &[("Value", "{value}")])),
            text_offset: [0.0, 0.0],
            label: None,
        },
        symbol: SpotElevationSymbol::Rectangle,
        font: crate::text::LETTERING.to_string(),
        text_size: 2.5,
        ..SpotElevationType::default()
    }
}

/// Complete Vietnamese TCVN drafting standard definition.
pub(super) fn definition() -> StandardDefinition {
    let dimension_style = dimension_style();
    let mut text_types = BTreeMap::new();
    for size in [2.5, 3.5, 5.0, 7.0, 10.0] {
        text_types.insert(format!("{NAME} – {size:.1}"), lettering(size));
    }
    StandardDefinition {
        name: super::TechnicalStandard::Vn.name().to_string(),
        base: None,
        region: "Vietnam".to_string(),
        governing_body: "MOST / Bộ Xây dựng (TCVN)".to_string(),
        references: super::TechnicalStandard::Vn.reference_standards().iter().map(|r| (*r).to_string()).collect(),
        description: super::TechnicalStandard::Vn.description().to_string(),
        projection: ProjectionMethod::FirstAngle,
        default_units: Units::Millimetres,
        sheets: ["A0", "A1", "A2", "A3", "A4"].into_iter().map(|size| (size.to_string(), sheet_margins(size))).collect(),
        line_weights: line_weights(Units::Millimetres),
        object_styles: object_styles().into_iter().map(|(c, s)| (c.to_string(), s)).collect(),
        dimension_style,
        dimension_type_name: Some(format!("{NAME} – Standard")),
        dimension_type: Some(dimension_style.dimension_type()),
        level_type_name: Some(format!("{NAME} – Level Head")),
        spot_type_name: Some(format!("{NAME} – Spot Elevation")),
        level_heads: BTreeMap::from([(format!("{NAME} – Level Head"), level_type())]),
        spot_elevations: BTreeMap::from([(format!("{NAME} – Spot Elevation"), spot_type())]),
        section_types: BTreeMap::from([(format!("{NAME} – Section"), section_type())]),
        elevation_types: BTreeMap::from([(format!("{NAME} – Elevation"), elevation_type())]),
        section_type_name: Some(format!("{NAME} – Section")),
        elevation_type_name: Some(format!("{NAME} – Elevation")),
        text_types,
        text_type_name: Some(format!("{NAME} – 2.5")),
        annotation_families: annotation_families(),
        title_block_name: None,
        title_block: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_vietnamese_definition_passes_its_check() {
        definition().check().unwrap_or_else(|e| panic!("{e}"));
    }

    #[test]
    fn the_vietnamese_title_block_fits_an_a4_sheet() {
        let a4 = sheet_margins("A4");
        let (w, h) = a4.least_paper();
        assert!(w <= 210.0 && h <= 297.0, "{w} x {h} mm doesn't fit A4");
        assert_eq!((a4.left, a4.top, a4.right, a4.bottom), (20.0, 5.0, 5.0, 5.0));
        assert_eq!((a4.title_width, a4.title_height), (185.0, 45.0));
        assert!(!a4.folding_marks);
        assert!(sheet_margins("A0").folding_marks);
    }

    #[test]
    fn the_vietnamese_annotation_types_use_metres_and_arabic_sections() {
        let section = section_type();
        assert_eq!(section.numbering.style, NumberStyle::Arabic);
        assert_eq!(section.numbering.separator, "—");
        assert_eq!(level_type().format().units, Some(Units::Metres));
        assert_eq!(level_type().decimals, Some(3));
        assert_eq!(spot_type().symbol, SpotElevationSymbol::Rectangle);
    }

    #[test]
    fn the_vietnamese_standard_round_trips_through_a_bimstd_file() {
        use crate::engine::Session;
        let mut s = Session::new();
        s.execute("custom_standard", &json!({"name": "VN Office", "like": "vn", "set": true})).unwrap();
        let path = std::env::temp_dir().join(format!("bimcraft-vn-standard-{}.bimstd", std::process::id()));
        let text = path.to_string_lossy().to_string();
        s.execute("custom_standard_export", &json!({"name": "VN Office", "path": text})).unwrap();
        s.execute("standard", &json!({"set": "iso"})).unwrap();
        s.execute("custom_standard", &json!({"name": "VN Office", "delete": true})).unwrap();
        let imported = s.execute("custom_standard_import", &json!({"path": text, "set": true})).unwrap();
        assert_eq!(imported["name"], "VN Office");
        let def = s.model.standard_definition();
        assert_eq!(def.section_type_name.as_deref(), Some("VN Office – Section"));
        assert!(def.annotation_families.contains_key("VN Office – Level Head"));
        s.model.check().unwrap();
        let _ = std::fs::remove_file(path);
    }
}
