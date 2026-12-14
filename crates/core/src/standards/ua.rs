//! The Ukrainian preset, ДСТУ Б А.2.4-4:2009 (СПДБ): its sheets, line weights, object styles, text types and the
//! section, elevation, level and spot heads it owns. The numbers are a starting point for the preset, checked against
//! the standard where the standard is cited; they are not a certification. Each group says its source.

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
const NAME: &str = "UA";

/// ДСТУ Б А.2.4-4:2009 §4–5: A0 to A4, a 20 mm binding margin, 5 mm around, a 185 × 55 mm title block, folding marks
/// on A0 to A3.
pub(super) fn sheet_margins(size: &str) -> SheetMargins {
    SheetMargins {
        left: 20.0,
        top: 5.0,
        right: 5.0,
        bottom: 5.0,
        title_width: 185.0,
        title_height: 55.0,
        folding_marks: matches!(size, "A0" | "A1" | "A2" | "A3"),
    }
}

/// ДСТУ Б А.2.4-4:2009: the metric series 0.18 to 1.40 mm, carried by the project's pens. The pens are the project's own
/// widths (`Pen::mm`), so a standard and a project never disagree about what a pen is.
pub(super) fn line_weights(_units: Units) -> LineWeights {
    LineWeights::default_for(Units::Millimetres)
}

/// ДСТУ Б А.2.4-7:2009 and ДСТУ Б А.2.4-6:2009: the starting hierarchy of cut and projected lines.
pub(super) fn object_styles() -> BTreeMap<&'static str, ObjectStyle> {
    let style = |cut: f64, projection: f64| ObjectStyle { cut: Pen::nearest(cut), projection: Pen::nearest(projection) };
    BTreeMap::from([
        ("wall", style(0.50, 0.35)),
        ("column", style(0.70, 0.35)),
        ("floor", style(0.50, 0.18)),
        ("roof", style(0.50, 0.18)),
        ("ceiling", style(0.35, 0.18)),
        ("door", style(0.25, 0.25)),
        ("window", style(0.25, 0.25)),
        ("stair", style(0.35, 0.25)),
        ("railing", style(0.25, 0.25)),
        ("grid", style(0.18, 0.18)),
        ("level", style(0.18, 0.18)),
        ("section", style(0.25, 0.18)),
        ("elevation", style(0.25, 0.18)),
        ("dimension", style(0.18, 0.18)),
        ("text", style(0.18, 0.18)),
        ("furniture", style(0.18, 0.18)),
        ("plumbing", style(0.18, 0.18)),
        ("equipment", style(0.18, 0.18)),
    ])
}

/// ДСТУ Б А.2.4-4:2009: dimensions read above the line with a 45° tick, 2.5 mm text and a 1 mm gap.
pub(super) fn dimension_style() -> DimensionStyle {
    DimensionStyle {
        terminator: Terminator::Tick45,
        text_placement: TextPlacement::AboveLine,
        witness_overshoot_mm: 2.0,
        witness_gap_mm: 1.0,
        text_height_mm: 2.5,
    }
}

/// ДСТУ Б А.2.4-4:2009, додаток Д, форма 3: the 185 × 55 mm basic inscription for sheets of main sets of working
/// drawings. The right 120 mm carries the designation, the object, the building, the sheet's images and the organization;
/// the left 65 mm carries the change table's headings (graphs 14–19) and the people who made, checked and approved it
/// (graphs 10–13); the bottom 5 mm carries "Копировал" and the paper size. The 10/15/10/15/5 mm rows follow the form.
pub(super) fn title_block() -> TitleBlock {
    let line = |points: Vec<crate::geom::P2>, pen: Pen| Stroke { points, closed: false, pen, color: None };
    let mut lines = vec![
        Stroke {
            points: vec![crate::geom::P2(0.0, 0.0), crate::geom::P2(185.0, 0.0), crate::geom::P2(185.0, 55.0), crate::geom::P2(0.0, 55.0)],
            closed: true,
            pen: Pen::BORDER,
            color: None,
        },
        // The left table and the bottom row.
        line(vec![crate::geom::P2(65.0, 0.0), crate::geom::P2(65.0, 55.0)], Pen::PROJECTION),
        line(vec![crate::geom::P2(0.0, 5.0), crate::geom::P2(185.0, 5.0)], Pen::PROJECTION),
        // The right 120 mm: rows 10, 15, 10, 15 and 5 mm.
        line(vec![crate::geom::P2(65.0, 45.0), crate::geom::P2(185.0, 45.0)], Pen::PROJECTION),
        line(vec![crate::geom::P2(65.0, 30.0), crate::geom::P2(185.0, 30.0)], Pen::PROJECTION),
        line(vec![crate::geom::P2(65.0, 20.0), crate::geom::P2(185.0, 20.0)], Pen::PROJECTION),
        // Stage, sheet and sheet count, above their values.
        line(vec![crate::geom::P2(135.0, 20.0), crate::geom::P2(135.0, 30.0)], Pen::PROJECTION),
        line(vec![crate::geom::P2(150.0, 20.0), crate::geom::P2(150.0, 30.0)], Pen::PROJECTION),
        line(vec![crate::geom::P2(165.0, 20.0), crate::geom::P2(165.0, 30.0)], Pen::PROJECTION),
        line(vec![crate::geom::P2(135.0, 25.0), crate::geom::P2(185.0, 25.0)], Pen::FINE),
        // The organization, and the "Копировал" / "Формат" row.
        line(vec![crate::geom::P2(135.0, 5.0), crate::geom::P2(135.0, 20.0)], Pen::PROJECTION),
    ];
    // The left 65 mm: the change table's 10, 10, 10, 10, 15, 10 mm columns, and its 5 mm rows.
    for x in [10.0, 20.0, 30.0, 40.0, 55.0] {
        lines.push(line(vec![crate::geom::P2(x, 45.0), crate::geom::P2(x, 55.0)], Pen::PROJECTION));
    }
    for x in [20.0, 40.0, 55.0] {
        lines.push(line(vec![crate::geom::P2(x, 5.0), crate::geom::P2(x, 45.0)], Pen::PROJECTION));
    }
    for y in [10.0, 15.0, 20.0, 25.0, 30.0, 35.0, 40.0, 45.0, 50.0] {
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
        wrapped(125.0, 50.0, "{PROJECT_NUMBER}", 5.0, TbAlign::Center, 110.0, 8.0),
        wrapped(125.0, 37.5, "{PROJECT}", 5.0, TbAlign::Center, 110.0, 13.0),
        wrapped(100.0, 25.0, "{BUILDING}", 4.0, TbAlign::Center, 66.0, 8.0),
        text(142.5, 27.0, "Стадія", 1.8, TbAlign::Center),
        text(157.5, 27.0, "Аркуш", 1.8, TbAlign::Center),
        text(175.0, 27.0, "Аркушів", 1.8, TbAlign::Center),
        text(142.5, 22.0, "{STAGE}", 2.5, TbAlign::Center),
        text(157.5, 22.0, "{SHEET_INDEX}", 2.5, TbAlign::Center),
        text(175.0, 22.0, "{SHEET_COUNT}", 2.5, TbAlign::Center),
        wrapped(100.0, 12.5, "{SHEET_NAME}", 4.0, TbAlign::Center, 66.0, 13.0),
        wrapped(160.0, 12.5, "{ORGANIZATION}", 4.0, TbAlign::Center, 46.0, 13.0),
        text(2.0, 2.5, "Копіював", 2.0, TbAlign::Left),
        wrapped(21.0, 2.5, "{COPIED_BY}", 2.0, TbAlign::Left, 42.0, 4.0),
        text(66.0, 2.5, "Формат", 2.0, TbAlign::Left),
        wrapped(85.0, 2.5, "{PAPER}", 2.0, TbAlign::Left, 90.0, 4.0),
    ];
    // The change table's headings.
    for (x, label) in [(5.0, "Зм."), (15.0, "Кільк."), (25.0, "Арк."), (35.0, "№док."), (47.5, "Підп."), (60.0, "Дата")]
    {
        texts.push(text(x, 46.0, label, 1.8, TbAlign::Center));
    }
    // Graphs 10–13: who made, checked, approved it, and when.
    for (y, role, by, signature, date) in [
        (42.0, "Розробив", "DEVELOPED_BY", "DEVELOPED_SIGNATURE", "DEVELOPED_DATE"),
        (37.0, "Перевірив", "CHECKED_BY", "CHECKED_SIGNATURE", "CHECKED_DATE"),
        (32.0, "Н. контр.", "NORMCHECK_BY", "NORMCHECK_SIGNATURE", "NORMCHECK_DATE"),
        (27.0, "Затв.", "APPROVED_BY", "APPROVED_SIGNATURE", "APPROVED_DATE"),
    ] {
        texts.push(wrapped(2.0, y, role, 2.5, TbAlign::Left, 17.0, 4.0));
        texts.push(wrapped(21.5, y, &format!("{{{by}}}"), 2.5, TbAlign::Left, 17.0, 4.0));
        texts.push(wrapped(41.5, y, &format!("{{{signature}}}"), 2.5, TbAlign::Left, 12.5, 4.0));
        texts.push(wrapped(56.5, y, &format!("{{{date}}}"), 2.5, TbAlign::Left, 7.5, 4.0));
    }
    let field = |key: &str, label: &str, default: &str| Field {
        key: key.to_string(),
        label: label.to_string(),
        scope: Scope::Sheet,
        default: default.to_string(),
    };
    TitleBlock {
        width: 185.0,
        height: 55.0,
        font: crate::text::LETTERING.to_string(),
        drawing_area: None,
        template_border: false,
        sizes: ["A0", "A1", "A2", "A3", "A4"].into_iter().map(str::to_string).collect(),
        lines,
        fills: Vec::new(),
        logos: Vec::new(),
        texts,
        fields: vec![
            field("STAGE", "Стадія", "Р"),
            field("DEVELOPED_BY", "Розробив — ПІБ", ""),
            field("DEVELOPED_SIGNATURE", "Розробив — підпис", ""),
            field("DEVELOPED_DATE", "Розробив — дата", ""),
            field("CHECKED_BY", "Перевірив — ПІБ", ""),
            field("CHECKED_SIGNATURE", "Перевірив — підпис", ""),
            field("CHECKED_DATE", "Перевірив — дата", ""),
            field("NORMCHECK_BY", "Н. контр. — ПІБ", ""),
            field("NORMCHECK_SIGNATURE", "Н. контр. — підпис", ""),
            field("NORMCHECK_DATE", "Н. контр. — дата", ""),
            field("APPROVED_BY", "Затв. — ПІБ", ""),
            field("APPROVED_SIGNATURE", "Затв. — підпис", ""),
            field("APPROVED_DATE", "Затв. — дата", ""),
            field("COPIED_BY", "Копіював", ""),
        ],
    }
}

/// The lettering of the preset: one-line BIMCraft Lettering, as ДСТУ's drawings use.
fn lettering(size: f64) -> TextType {
    TextType { font: crate::text::LETTERING.to_string(), size, ..TextType::default() }
}

/// A text parameter of an annotation family.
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

/// A label of an annotation family, reading `value` (a `{Parameter}`), `at` mm from the family's origin.
fn label(value: &str, at: [f64; 2]) -> Symbol {
    Symbol {
        text: Some(Label {
            parts: Vec::new(),
            at: [Expr::Number(at[0]), Expr::Number(at[1])],
            height: Expr::Number(2.5),
            value: value.to_string(),
            align: Align::Left,
            text_type: None,
            valign: VAlign::Middle,
            wrap: None,
            angle: None,
        }),
        ..Symbol::default()
    }
}

/// An annotation family with text parameters and labels: `UA – Section Head`, `UA – Level Head` and their kin.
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

/// A heading family of `name` with `bindings` from its parameters to the owner's values.
fn heading_family(name: &str, bindings: &[(&str, &str)]) -> HeadingFamily {
    HeadingFamily {
        family: name.to_string(),
        type_name: Some("Standard".to_string()),
        offset: [0.0, 0.0],
        params: BTreeMap::new(),
        bindings: bindings.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect(),
    }
}

/// The four annotation families the preset owns and the types that draw them.
fn annotation_families() -> BTreeMap<String, Family> {
    BTreeMap::from([
        (format!("{NAME} – Section Head"), annotation_family(&[("Title", "{Title}"), ("Mark", "{Mark}")])),
        (format!("{NAME} – Elevation Head"), annotation_family(&[("Title", "{Title}"), ("Mark", "{Mark}")])),
        (format!("{NAME} – Level Head"), annotation_family(&[("Name", "{Name}"), ("Elevation", "{Elevation}")])),
        (format!("{NAME} – Spot Head"), annotation_family(&[("Value", "{Value}")])),
    ])
}

/// `UA – Section`: a flag at the start, a tick at the end, `1—1` from one Arabic number on both ends.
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

/// `UA – Elevation`: a circle and flag, `А—А` from one Cyrillic letter on both ends, with ДСТУ's skipped letters.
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
            style: NumberStyle::CyrillicUpper,
            next: None,
            prefix: String::new(),
            suffix: String::new(),
            separator: "—".to_string(),
            exclude: ['З', 'Й', 'О', 'Ч', 'Ь', 'Ы', 'Ъ'].to_vec(),
        },
        font: crate::text::LETTERING.to_string(),
        text_size: 2.5,
        ..ElevationType::default()
    }
}

/// `UA – Level Head`: metres to three places, the name shown, an open triangle, `±0.000`.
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

/// `UA – Spot Elevation`: metres to three places, `+3.600` in the rectangular frame of #703.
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

/// The complete Ukrainian definition.
pub(super) fn definition() -> StandardDefinition {
    let dimension_style = dimension_style();
    let mut text_types = BTreeMap::new();
    for size in [2.5, 3.5, 5.0, 7.0, 10.0] {
        text_types.insert(format!("{NAME} – {size:.1}"), lettering(size));
    }
    StandardDefinition {
        name: super::TechnicalStandard::Ua.name().to_string(),
        base: None,
        region: "Ukraine".to_string(),
        governing_body: "Мінрегіон України / ДП «УкрНДІпроект»".to_string(),
        references: super::TechnicalStandard::Ua.reference_standards().iter().map(|r| (*r).to_string()).collect(),
        description: super::TechnicalStandard::Ua.description().to_string(),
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
    fn the_ukrainian_definition_passes_its_check() {
        definition().check().unwrap_or_else(|e| panic!("{e}"));
    }

    #[test]
    fn the_title_block_fits_an_a4_sheet() {
        let a4 = sheet_margins("A4");
        let (w, h) = a4.least_paper();
        assert!(w <= 210.0 && h <= 297.0, "{w} x {h} mm doesn't fit A4");
        assert_eq!((a4.left, a4.top, a4.right, a4.bottom), (20.0, 5.0, 5.0, 5.0));
        assert_eq!((a4.title_width, a4.title_height), (185.0, 55.0));
        assert!(!a4.folding_marks);
        assert!(sheet_margins("A0").folding_marks);
    }

    #[test]
    fn the_ukrainian_title_block_is_form_3() {
        let block = title_block();
        assert_eq!((block.width, block.height), (185.0, 55.0));
        block.check("UA – Title Block").unwrap_or_else(|e| panic!("{e}"));
        assert!(block.undefined().is_empty(), "{:?}", block.undefined());
        assert!(block.texts.iter().any(|t| t.text == "{PROJECT}"));
        assert!(block.texts.iter().any(|t| t.text == "{SHEET_INDEX}"));
        assert!(block.texts.iter().any(|t| t.text == "Стадія"));
        assert!(block.texts.iter().any(|t| t.text == "Копіював"));
        assert!(!block.texts.iter().any(|t| t.text.contains("Копировал")));
        assert!(block.fields.iter().any(|f| f.key == "STAGE" && f.default == "Р"));
    }

    #[test]
    fn the_ukrainian_annotation_types_say_one_and_a() {
        let section = section_type();
        assert_eq!(section.heading.label.as_deref(), Some("{number}"));
        assert_eq!(section.numbering.style, NumberStyle::Arabic);
        assert_eq!(section.numbering.separator, "—");
        let elevation = elevation_type();
        assert_eq!(elevation.numbering.style, NumberStyle::CyrillicUpper);
        assert!(elevation.numbering.exclude.contains(&'З'));
        assert!(!elevation.numbering.exclude.contains(&'Ґ'));
        assert!(!elevation.numbering.exclude.contains(&'Є'));
        assert!(!elevation.numbering.exclude.contains(&'І'));
        assert!(!elevation.numbering.exclude.contains(&'Ї'));
        assert_eq!(level_type().format().units, Some(Units::Metres));
        assert_eq!(level_type().decimals, Some(3));
        assert_eq!(spot_type().symbol, SpotElevationSymbol::Rectangle);
    }
}
