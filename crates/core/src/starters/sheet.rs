//! The library's plain title block: a border and one strip down the right edge, the practice at its top, clear paper under
//! it for stamps, then the project, who drew it and when, and the sheet's name and number at the bottom corner. A type for
//! each paper. Our own drawing; it stands on no title block a standard owns, so the library always has one.

use bimcraft_i18n::msg;
use serde_json::{Value, json};

use crate::family::title_block::{SHEET_HEIGHT, SHEET_WIDTH};
use crate::family::{Expr, Family};
use crate::language::Language;
use crate::model::paper;
use crate::text::SANS;

/// Its name, in the project's language.
pub const NAME: &str = msg!("Plain Title Block");

/// Its papers: the building sheets of 24 x 36 in and the sizes round it, and 11 x 17 in for half-size sets.
const PAPERS: [&str; 6] = ["ARCH D", "ARCH C", "ARCH E1", "ARCH E", "ARCH B", "ANSI B"];

/// The border's distance from the paper's edge, the strip's width and its lettering's distance from its rules, mm.
const EDGE: f64 = 12.0;
const STRIP: f64 = 60.0;
const PAD: f64 = 2.5;
/// The heights of its lettering, mm. Each is a text type of its own, since only a label in a text type wraps to its cell.
const HEIGHTS: [f64; 7] = [1.8, 2.2, 2.5, 3.0, 4.0, 4.5, 10.0];

/// The name of its text type `height` mm high.
fn lettered(height: f64) -> String {
    format!("{height} mm")
}

/// The plain title block, its labels in `language`; none where it won't be a family (it is, as a test holds).
pub fn title_block(language: Language) -> Option<Family> {
    let word = |s: &str| language.word(s).to_string();
    let right = |from: f64| json!(format!("{SHEET_WIDTH} - {}", EDGE + from));
    let top = |from: f64| json!(format!("{SHEET_HEIGHT} - {}", EDGE + from));
    let up = |y: f64| json!(EDGE + y);
    let line = |points: Value, style: &str| json!({"line": points, "style": style});
    // What a cell is, small in its top left corner.
    let label = |from: f64, y: Value, text: &str| json!({"text": {"at": [right(from - PAD), y], "height": 1.8, "text_type": lettered(1.8), "value": word(text), "align": "left", "valign": "top"}});
    let field = |from: f64, y: Value, height: f64, valign: &str, wrap: f64, name: &str, sample: &str| {
        json!({"text": {"at": [right(from - PAD), y], "height": height, "text_type": lettered(height), "value": "", "align": "left", "valign": valign,
            "wrap": wrap, "parts": [{"parameter": name, "sample": sample}]}})
    };
    let (whole, half) = (STRIP - 2.0 * PAD, STRIP / 2.0 - 2.0 * PAD);
    let rule = |y: Value| line(json!([[right(STRIP), y.clone()], [right(0.0), y]]), "Medium Lines");
    let middle = right(STRIP / 2.0);
    let symbols = json!([
        line(json!([[EDGE, EDGE], [right(0.0), EDGE], [right(0.0), top(0.0)], [EDGE, top(0.0)], [EDGE, EDGE]]), "Wide Lines"),
        line(json!([[right(STRIP), EDGE], [right(STRIP), top(0.0)]]), "Wide Lines"),
        // The practice, at the top.
        field(STRIP, top(4.0), 4.0, "top", whole, "Organization Name", "PRACTICE"),
        field(STRIP, top(18.0), 2.2, "top", whole, "Organization Description", "ADDRESS"),
        rule(top(34.0)),
        // The project.
        rule(up(142.0)),
        label(STRIP, up(140.0), msg!("Project")),
        field(STRIP, up(135.0), 4.5, "top", whole, "Project Name", "PROJECT"),
        field(STRIP, up(118.0), 2.5, "top", whole, "Project Address", "ADDRESS"),
        rule(up(106.0)),
        label(STRIP, up(104.0), msg!("Client")),
        field(STRIP, up(99.0), 3.0, "top", whole, "Client Name", "CLIENT"),
        // Two cells a row: the project's number and the revision, then who drew it and the date.
        rule(up(90.0)),
        label(STRIP, up(88.0), msg!("Project no.")),
        field(STRIP, up(79.0), 2.5, "bottom", half, "Project Number", "0001"),
        label(STRIP / 2.0, up(88.0), msg!("Revision")),
        field(STRIP / 2.0, up(79.0), 2.5, "bottom", half, "Current Revision", "1"),
        rule(up(76.0)),
        label(STRIP, up(74.0), msg!("Drawn by")),
        field(STRIP, up(65.0), 2.5, "bottom", half, "Author", "AUTHOR"),
        label(STRIP / 2.0, up(74.0), msg!("Date")),
        field(STRIP / 2.0, up(65.0), 2.5, "bottom", half, "Sheet Issue Date", "DATE"),
        rule(up(62.0)),
        line(json!([[middle, up(62.0)], [middle, up(90.0)]]), "Medium Lines"),
        // The sheet.
        label(STRIP, up(60.0), msg!("Sheet title")),
        field(STRIP, up(55.0), 4.0, "top", whole, "Sheet Name", "SHEET NAME"),
        rule(up(38.0)),
        label(STRIP, up(36.0), msg!("Scale")),
        field(STRIP, up(28.0), 2.5, "bottom", whole, "Scale", "1 : 100"),
        rule(up(24.0)),
        label(STRIP, up(22.0), msg!("Sheet")),
        json!({"text": {"at": [middle, up(4.0)], "height": 10.0, "text_type": lettered(10.0), "value": "", "align": "center", "valign": "bottom",
            "parts": [{"parameter": "Sheet Number", "sample": "A101"}]}}),
    ]);
    // Each paper is a named one, lying as its name has it, so its type takes that name.
    let papers: Vec<_> = PAPERS.iter().filter_map(|s| paper(s).map(|p| (s.to_string(), p))).collect();
    let first = papers.first()?.1;
    let types: serde_json::Map<String, Value> =
        papers.iter().map(|(n, p)| (n.clone(), json!({SHEET_WIDTH: p.0, SHEET_HEIGHT: p.1}))).collect();
    let mut f: Family = serde_json::from_value(json!({
        "category": "title_block",
        "parameters": [
            {"name": SHEET_WIDTH, "kind": "length", "value": first.0},
            {"name": SHEET_HEIGHT, "kind": "length", "value": first.1},
        ],
        "types": types,
        "text_types": HEIGHTS.iter().map(|h| (lettered(*h), json!({"font": SANS, "size": h}))).collect::<serde_json::Map<_, _>>(),
        "symbols": symbols,
    }))
    .ok()?;
    // Views go left of the strip.
    f.drawing_area = Some([
        [Expr::Number(EDGE), Expr::Number(EDGE)],
        [Expr::Formula(format!("{SHEET_WIDTH} - {}", EDGE + STRIP)), Expr::Formula(format!("{SHEET_HEIGHT} - {EDGE}"))],
    ]);
    f.check(&|_| true).ok()?;
    Some(f)
}
