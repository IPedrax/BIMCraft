//! The Vietnamese preset, TCVN construction drawing conventions (TCVN 5570, TCVN 5671, TCVN 7285,
//! TCVN 7583-1, TCVN 8): its sheets, line weights, object styles, text types, title block and section,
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
use crate::titleblock::{Align as TbAlign, Field, Scope, Stroke, Text, TitleBlock};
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
    let style = |cut: f64, projection: f64| ObjectStyle { cut: Pen::nearest(cut), projection: Pen::nearest(projection) };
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

/// Clean-room 185 x 45 mm metric construction title block for Vietnamese design documentation
/// (inspired by common TCVN 5671 / TCVN 3821 sheet blocks, designed to fit A4 inside 20/5/5/5 margins).
pub(super) fn title_block() -> TitleBlock {
    let line = |points: Vec<crate::geom::P2>, pen: Pen| Stroke { points, closed: false, pen, color: None };
    let mut lines = vec![
        Stroke {
            points: vec![crate::geom::P2(0.0, 0.0), crate::geom::P2(185.0, 0.0), crate::geom::P2(185.0, 45.0), crate::geom::P2(0.0, 45.0)],
            closed: true,
            pen: Pen::BORDER,
            color: None,
        },
        // Left approval table (65 mm) and main project/sheet zone (120 mm).
        line(vec![crate::geom::P2(65.0, 0.0), crate::geom::P2(65.0, 45.0)], Pen::PROJECTION),
        line(vec![crate::geom::P2(65.0, 35.0), crate::geom::P2(185.0, 35.0)], Pen::PROJECTION),
        line(vec![crate::geom::P2(65.0, 20.0), crate::geom::P2(185.0, 20.0)], Pen::PROJECTION),
        line(vec![crate::geom::P2(65.0, 10.0), crate::geom::P2(185.0, 10.0)], Pen::PROJECTION),
        // Bottom right cells: stage, scale, sheet index/count.
        line(vec![crate::geom::P2(135.0, 0.0), crate::geom::P2(135.0, 20.0)], Pen::PROJECTION),
        line(vec![crate::geom::P2(150.0, 10.0), crate::geom::P2(150.0, 20.0)], Pen::PROJECTION),
        line(vec![crate::geom::P2(168.0, 10.0), crate::geom::P2(168.0, 20.0)], Pen::PROJECTION),
        line(vec![crate::geom::P2(135.0, 15.0), crate::geom::P2(185.0, 15.0)], Pen::FINE),
    ];
    // Left 65 mm: 4 sign-off rows (9 mm each above bottom 9 mm change/date band).
    for x in [22.0, 45.0] {
        lines.push(line(vec![crate::geom::P2(x, 0.0), crate::geom::P2(x, 45.0)], Pen::PROJECTION));
    }
    for y in [9.0, 18.0, 27.0, 36.0] {
        lines.push(line(vec![crate::geom::P2(0.0, y), crate::geom::P2(65.0, y)], Pen::PROJECTION));
    }

    let text = |x: f64, y: f64, value: &str, size: f64, align: TbAlign| Text {
        at: crate::geom::P2(x, y),
        text: value.to_string(),
        size,
        angle: 0.0,
        align,
        color: None,
        width_factor: 1.0,
        wrap: None,
    };
    let wrapped = |x: f64, y: f64, value: &str, size: f64, align: TbAlign, width: f64, height: f64| Text {
        wrap: Some([width, height]),
        ..text(x, y, value, size, align)
    };
    let mut texts = vec![
        wrapped(125.0, 40.0, "{ORGANIZATION}", 4.0, TbAlign::Center, 114.0, 8.0),
        wrapped(125.0, 27.5, "{PROJECT}", 4.5, TbAlign::Center, 114.0, 13.0),
        wrapped(100.0, 15.0, "{PROJECT_NUMBER}", 3.5, TbAlign::Center, 66.0, 8.0),
        text(142.5, 17.0, "Giai đoạn", 1.8, TbAlign::Center),
        text(159.0, 17.0, "Tỷ lệ", 1.8, TbAlign::Center),
        text(176.5, 17.0, "Ký hiệu", 1.8, TbAlign::Center),
        text(142.5, 12.0, "{STAGE}", 2.5, TbAlign::Center),
        text(159.0, 12.0, "{SCALE}", 2.5, TbAlign::Center),
        text(176.5, 12.0, "{SHEET_INDEX}/{SHEET_COUNT}", 2.5, TbAlign::Center),
        wrapped(100.0, 5.0, "{SHEET_NAME}", 3.8, TbAlign::Center, 66.0, 8.0),
        text(160.0, 5.0, "{SHEET_NUMBER}", 3.5, TbAlign::Center),
    ];
    for (y, role, by, date) in [
        (40.5, "Chủ trì", "LEAD_BY", "LEAD_DATE"),
        (31.5, "Thiết kế", "DESIGNED_BY", "DESIGNED_DATE"),
        (22.5, "Kiểm tra", "CHECKED_BY", "CHECKED_DATE"),
        (13.5, "Phê duyệt", "APPROVED_BY", "APPROVED_DATE"),
        (4.5, "Hoàn thành", "ISSUE_REV", "ISSUE_DATE"),
    ] {
        texts.push(wrapped(2.0, y, role, 2.2, TbAlign::Left, 19.0, 7.0));
        texts.push(wrapped(23.5, y, &format!("{{{by}}}"), 2.2, TbAlign::Left, 20.0, 7.0));
        texts.push(wrapped(46.5, y, &format!("{{{date}}}"), 2.0, TbAlign::Left, 17.5, 7.0));
    }
    let field = |key: &str, label: &str, default: &str| Field {
        key: key.to_string(),
        label: label.to_string(),
        scope: Scope::Sheet,
        default: default.to_string(),
    };
    TitleBlock {
        width: 185.0,
        height: 45.0,
        font: crate::text::LETTERING.to_string(),
        drawing_area: None,
        template_border: false,
        sizes: ["A0", "A1", "A2", "A3", "A4"].into_iter().map(str::to_string).collect(),
        lines,
        fills: Vec::new(),
        logos: Vec::new(),
        texts,
        fields: vec![
            field("STAGE", "Giai đoan thiết kế", "BVTC"),
            field("LEAD_BY", "Chủ trì", ""),
            field("LEAD_DATE", "Ngày chủ trì", ""),
            field("DESIGNED_BY", "Thiết kế", ""),
            field("DESIGNED_DATE", "Ngày thiết kế", ""),
            field("CHECKED_BY", "Kiểm tra", ""),
            field("CHECKED_DATE", "Ngày kiểm tra", ""),
            field("APPROVED_BY", "Phê duyệt", ""),
            field("APPROVED_DATE", "Ngày duyệt", ""),
            field("ISSUE_REV", "Phiên bản", "R0"),
        ],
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
        title_block_name: Some(format!("{NAME} – Title Block")),
        title_block: Some(title_block()),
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
    fn the_vietnamese_title_block_passes_check() {
        let block = title_block();
        assert_eq!((block.width, block.height), (185.0, 45.0));
        block.check("VN – Title Block").unwrap_or_else(|e| panic!("{e}"));
        assert!(block.undefined().is_empty(), "{:?}", block.undefined());
        assert!(block.texts.iter().any(|t| t.text == "{PROJECT}"));
        assert!(block.texts.iter().any(|t| t.text == "Thiết kế"));
        assert!(block.fields.iter().any(|f| f.key == "STAGE" && f.default == "BVTC"));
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
