//! The gutter shapes a new project starts with, BIMCraft's own drawings: a half round with a bead rolled out along its front
//! lip, and a K-style's flat back and bottom with a curved front. Each hangs from its origin, the top of its back, and stands
//! out toward +x. Their overall sizes are the trade's: the half round's from K&M Sheet Metal's 5 in reverse bead submittal
//! (its back 1/4 in over its front, its bead 0.57 in across), the K-style's from the usual 5 and 6 in sections. The metal is
//! drawn 1/16 in thick, thicker than the sheet, so it reads in a section.

use bimcraft_i18n::msg;
use serde_json::{Value, json};

use super::GutterType;
use crate::language::Language;
use crate::model::Model;

/// The metal as drawn, in inches.
const METAL: f64 = 1.0 / 16.0;

/// The starter gutters' profile families, by name, in `language`.
pub(crate) fn library(language: Language) -> Vec<(String, Value)> {
    vec![half_round(language), k_style(language)]
}

/// The starter gutter types: each one's name, its shape's family and that family's type.
const TYPES: [(&str, &str, &str); 4] = [
    ("Half Round 5 in", msg!("Half Round Gutter"), "5 in"),
    ("Half Round 6 in", msg!("Half Round Gutter"), "6 in"),
    ("K-Style 5 in", msg!("K-Style Gutter"), "5 in"),
    ("K-Style 6 in", msg!("K-Style Gutter"), "6 in"),
];

/// The starter types `m` hasn't.
pub(crate) fn missing(m: &Model) -> Vec<&'static str> {
    TYPES.iter().map(|(name, ..)| *name).filter(|name| !m.types.gutter.contains_key(*name)).collect()
}

/// Whether `f`, a family of the project's by a shape's name, has the sizes the starter types carry.
pub(crate) fn has_sizes(f: &crate::family::Family) -> bool {
    f.is_profile() && TYPES.iter().all(|(.., size)| f.types.contains_key(*size))
}

/// Gives `m`, which has the shapes' families, the starter types it hasn't, and says which: in copper, where the library has
/// it. The 5 in half round comes first, so it is what the tool places.
pub(crate) fn types(m: &mut Model, language: Language) -> Vec<&'static str> {
    let added = missing(m);
    let copper = Some(language.word("Copper").to_string()).filter(|c| m.materials.contains_key(c)).unwrap_or_default();
    for (name, family, size) in TYPES.into_iter().filter(|(name, ..)| added.contains(name)) {
        let t = GutterType { profile: language.word(family).to_string(), profile_type: size.into(), material: copper.clone() };
        m.types.gutter.insert(name.into(), t);
    }
    added
}

/// Inches in millimetres, to the thousandth: 0.57 in is 14.478, and not 14.477999999999998.
fn inches(value: f64) -> f64 {
    (value * 25_400.0).round() / 1000.0
}

fn length(name: &str, value: f64) -> Value {
    json!({"name": name, "kind": "length", "value": inches(value)})
}

/// The closed outline through `points`, each with how far the line from it to the next turns (none, straight).
fn outline(points: &[([String; 2], Option<String>)]) -> Value {
    let next = points.iter().cycle().skip(1);
    Value::Array(
        points
            .iter()
            .zip(next)
            .map(|((start, turn), (end, _))| match turn {
                Some(turn) => json!({"start": start, "end": end, "turn": turn}),
                None => json!({"start": start, "end": end}),
            })
            .collect(),
    )
}

fn half_round(language: Language) -> (String, Value) {
    let w = |s: &str| language.word(s).to_string();
    let (width, rise, bead, metal) = (w("Width"), w(msg!("Back Rise")), w(msg!("Bead")), w("Thickness"));
    // The bowl is two arcs about (Width / 2, -Back Rise). The bead, three quarters of a circle, leaves the outer one where it
    // is as far down as `foot` and comes back to the inner one at `lip`, so that its top is level with the front's.
    let (outer, inner) = (format!("({width} / 2)"), format!("({width} / 2 - {metal})"));
    let (foot, lip) = (format!("({bead} / 2 * 1.7071)"), format!("({bead} / 2 * 0.2929)"));
    let along = |r: &str, down: &str| format!("{width} / 2 + sqrt({r} * {r} - {down} * {down})");
    let s = String::from;
    let points = [
        ([s("0"), s("0")], None),
        ([s("0"), format!("-{rise}")], Some(format!("180 - asin({foot} / {outer})"))),
        ([along(&outer, &foot), format!("-{rise} - {foot}")], Some(s("270"))),
        ([along(&inner, &lip), format!("-{rise} - {lip}")], Some(format!("asin({lip} / {inner}) - 180"))),
        ([metal.clone(), format!("-{rise}")], None),
        ([metal.clone(), s("0")], None),
    ];
    let family = json!({
        "category": "profile",
        "parameters": [length(&width, 5.0), length(&rise, 0.25), length(&bead, 0.57), length(&metal, METAL)],
        "types": {"5 in": {}, "6 in": {&width: inches(6.0)}},
        "profile": outline(&points)
    });
    (w(msg!("Half Round Gutter")), family)
}

fn k_style(language: Language) -> (String, Value) {
    let w = |s: &str| language.word(s).to_string();
    let (width, back, front, bottom, metal) =
        (w("Width"), w(msg!("Back Height")), w(msg!("Front Height")), w(msg!("Bottom Width")), w("Thickness"));
    let s = String::from;
    // Its front: up from the bottom, out in a hollow then a swelling curve, and up again to the lip. The inside is the same
    // front moved in and up by the metal.
    let (knee, brow) = (format!("-{back} + {front} * 0.35"), format!("-{back} + {front} * 0.8"));
    let half = format!("({bottom} + {width}) / 2");
    let middle = format!("-{back} + {front} * 0.575");
    let lip = format!("{front} - {back}");
    let points = [
        ([s("0"), s("0")], None),
        ([s("0"), format!("-{back}")], None),
        ([bottom.clone(), format!("-{back}")], None),
        ([bottom.clone(), knee.clone()], Some(s("-40"))),
        ([half.clone(), middle.clone()], Some(s("40"))),
        ([width.clone(), brow.clone()], None),
        ([width.clone(), lip.clone()], None),
        ([format!("{width} - {metal}"), lip], None),
        ([format!("{width} - {metal}"), format!("{brow} + {metal}")], Some(s("-40"))),
        ([format!("{half} - {metal}"), format!("{middle} + {metal}")], Some(s("40"))),
        ([format!("{bottom} - {metal}"), format!("{knee} + {metal}")], None),
        ([format!("{bottom} - {metal}"), format!("-{back} + {metal}")], None),
        ([metal.clone(), format!("-{back} + {metal}")], None),
        ([metal.clone(), s("0")], None),
    ];
    let family = json!({
        "category": "profile",
        "parameters": [
            length(&width, 5.0),
            length(&back, 3.0 + 13.0 / 16.0),
            length(&front, 3.0 + 13.0 / 32.0),
            length(&bottom, 3.25),
            length(&metal, METAL)
        ],
        "types": {"5 in": {}, "6 in": {&width: inches(6.0), &back: inches(5.0), &front: inches(4.5), &bottom: inches(3.875)}},
        "profile": outline(&points)
    });
    (w(msg!("K-Style Gutter")), family)
}
