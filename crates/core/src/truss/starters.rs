//! The truss families a new project has, King Post, Fink, Howe and Pratt: drawn as anyone's own are ([`crate::family::truss`]), to be
//! opened, copied and changed. A project without one that asks for it is given it ([`give`]).

use bimcraft_i18n::msg;
use serde_json::{Value, json};

use crate::family::Family;
use crate::family::truss::{PANEL, PEAK, SPAN, parameters};
use crate::language::Language;
use crate::model::Model;

/// The one type each has.
pub const TYPE: &str = "Standard";

/// Each, as a file of format 81 or 82 called its layout, with the name it has now.
pub const LAYOUTS: [(&str, &str); 4] =
    [("king_post", msg!("King Post Truss")), ("fink", msg!("Fink Truss")), ("howe", msg!("Howe Truss")), ("pratt", msg!("Pratt Truss"))];

/// The webs of `layout`, as the `family` command takes them.
fn webs(layout: &str) -> Value {
    // A vertical at each joint, which two panels beside each other draw as one, and a diagonal. A panel's 0 is its lower end.
    let panel = |bottom: Value, top: Value| {
        json!([
            {"bottom": 0, "top": 0, "repeat": true},
            {"bottom": PANEL, "top": PANEL, "repeat": true},
            {"bottom": bottom, "top": top, "repeat": true}
        ])
    };
    match layout {
        // A post under the peak.
        "king_post" => json!([{"bottom": PEAK, "top": PEAK}]),
        // A W: each slope's middle, the bottom chord's thirds and the peak.
        "fink" => {
            let (near, far) = (format!("{PEAK} * 2 / 3"), format!("{PEAK} + ({SPAN} - {PEAK}) / 3"));
            json!([
                {"bottom": near, "top": format!("{PEAK} / 2")},
                {"bottom": near, "top": PEAK},
                {"bottom": far, "top": PEAK},
                {"bottom": far, "top": format!("({PEAK} + {SPAN}) / 2")}
            ])
        }
        // The diagonals push: from the top's lower end down to the bottom's far one.
        "howe" => panel(json!(PANEL), json!(0)),
        // They pull.
        _ => panel(json!(0), json!(PANEL)),
    }
}

/// The four, each with its name in `language`.
pub(crate) fn library(language: Language) -> Vec<(String, Value)> {
    LAYOUTS
        .iter()
        .map(|(layout, name)| {
            let family = json!({"category": "truss", "parameters": parameters(), "types": {TYPE: {}}, "webs": webs(layout)});
            (language.word(name).to_string(), family)
        })
        .collect()
}

/// The four given to `m`, each where it has no truss family of that name; the name there of the one of `layout` (one of
/// [`LAYOUTS`]; a Fink's for any other).
pub(crate) fn give(m: &mut Model, layout: &str) -> String {
    let wanted = LAYOUTS.iter().position(|(l, _)| *l == layout).unwrap_or(1);
    let names: Vec<String> = library(m.language).into_iter().map(|(name, family)| give_one(m, name, family)).collect();
    names.into_iter().nth(wanted).unwrap_or_default()
}

/// Family `value` given to `m` as `name`, or as `name` and a number where another family has it; the name it has there.
fn give_one(m: &mut Model, name: String, value: Value) -> String {
    let ours = |f: &Family| f.is_truss() && f.types.contains_key(TYPE);
    let free = (1..).map(|n| if n == 1 { name.clone() } else { format!("{name} {n}") });
    let name = free.into_iter().find(|n| m.families.get(n).is_none_or(ours)).unwrap_or(name);
    if !m.families.contains_key(&name)
        && let Ok(family) = serde_json::from_value::<Family>(value)
    {
        m.families.insert(name.clone(), family);
    }
    name
}

/// The types of a file of format 82 or older, which named a layout of the program's own, name its family.
pub(crate) fn of_layouts(m: &mut Model) {
    let old: Vec<(String, String)> = m.types.truss.iter().filter_map(|(name, t)| t.layout.clone().map(|l| (name.clone(), l))).collect();
    for (name, layout) in old {
        let family = give(m, &layout);
        if let Some(t) = m.types.truss.get_mut(&name) {
            (t.family, t.family_type, t.layout) = (family, TYPE.into(), None);
        }
    }
}
