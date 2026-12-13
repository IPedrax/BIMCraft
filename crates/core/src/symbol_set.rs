//! Plan symbol sets: families loaded on demand with the `symbol_set` command. The one set so far is IEC 60617's graphical
//! symbols for installation plans, as the Belgian AREI/RGIE prints them in Table 2.23 (FOD Economie, Book 1), redrawn: the
//! names are those printed in its Dutch and French versions, and a symbol is drawn at about 30 mm per drawing point, so a
//! socket is about 25 cm wide on a plan. Their drawings are in `data/iec-60617-symbols.json`, in the families' own `symbols`
//! schema (mm, y up). Switches, push buttons, sockets, heaters and water heaters are parametric families, their variants
//! types; every family has an instance `Circuit` label it shows on `Show Circuit`, beside it as `Label Position` says, and
//! `Symbol Offset X` and `Y` that move the plan symbol, label and all, off the component's point in its own axes; the
//! socket and the large appliances (washing machine, tumble dryer, dishwasher, refrigerator, freezer) have 3D forms and a
//! power connector. `arei` is the set's old name, still taken.

use serde_json::{Value, json};

use crate::family::{Category, Family};
use crate::language::Language;

/// The sets a project may load, by the name `symbol_set` takes.
pub const SETS: &[&str] = &["iec60617"];

/// The set a name means: `arei`, the set's old name, is `iec60617`; none for a set that doesn't exist.
pub fn canonical_set(set: &str) -> Option<&'static str> {
    match set {
        "iec60617" | "arei" => Some("iec60617"),
        _ => None,
    }
}

/// The language a set's family names are in: English, or the Dutch and French wording of the source.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Names {
    English,
    Dutch,
    French,
}

impl Names {
    /// By code (`en`, `nl`, `fr`).
    pub fn from_code(code: &str) -> Option<Names> {
        match code.trim().to_lowercase().as_str() {
            "en" => Some(Names::English),
            "nl" => Some(Names::Dutch),
            "fr" => Some(Names::French),
            _ => None,
        }
    }

    /// What a project in `language` gets: the French wording in a French project, the Dutch in a Dutch one, English otherwise.
    pub fn of(language: Language) -> Names {
        match language {
            Language::French => Names::French,
            Language::Dutch => Names::Dutch,
            _ => Names::English,
        }
    }
}

/// The IEC 60617 symbols: English working name, Dutch and French wording, the drawing's layer and its `symbols`, and where a
/// family has them its parameters, types, forms, connectors and default elevation.
const IEC_60617: &str = include_str!("../data/iec-60617-symbols.json");

/// The category of a symbol by its layer in the source: switches, sockets and luminaires are the electrical categories the
/// discipline tabs place; a data socket is a data outlet; everything else is generic.
fn category(layer: &str, english: &str) -> Category {
    match (layer, english) {
        (_, "Data socket") => Category::DataOutlet,
        ("switch", _) => Category::Switch,
        ("socket", _) => Category::Outlet,
        ("light", _) => Category::Lighting,
        _ => Category::Generic,
    }
}

/// The families of set `set`, named in `names`, as (name, family); none for a set that doesn't exist.
pub fn families(set: &str, names: Names) -> Vec<(String, Family)> {
    if canonical_set(set).is_none() {
        return Vec::new();
    }
    let Ok(Value::Object(file)) = serde_json::from_str::<Value>(IEC_60617) else { return Vec::new() };
    let Some(Value::Object(symbols)) = file.get("symbols") else { return Vec::new() };
    symbols
        .iter()
        .filter_map(|(english, v)| {
            let name = match names {
                Names::English => english.as_str(),
                Names::Dutch => v.get("name_nl")?.as_str()?,
                Names::French => v.get("name_fr")?.as_str()?,
            };
            let layer = v.get("layer")?.as_str()?;
            let mut parameters = v.get("parameters").and_then(Value::as_array).cloned().unwrap_or_default();
            let cat = category(layer, english);
            add(&mut parameters, json!({"name": "Circuit", "kind": "text", "instance": true, "value": "-"}));
            add(&mut parameters, json!({"name": "Show Circuit", "kind": "yesno", "instance": true, "value": false}));
            if cat == Category::Switch {
                add(&mut parameters, json!({"name": "Circuit 2", "kind": "text", "instance": true, "value": "-"}));
                add(&mut parameters, json!({"name": "Show Circuit 2", "kind": "yesno", "instance": true, "value": false}));
            }
            add(&mut parameters, json!({"name": "Label Position", "kind": "integer", "instance": true, "value": 0}));
            for offset in [crate::family::SYMBOL_OFFSET_X, crate::family::SYMBOL_OFFSET_Y] {
                add(&mut parameters, json!({"name": offset, "kind": "length", "instance": true, "value": 0.0}));
            }
            let types = v.get("types").cloned().unwrap_or_else(|| json!({"Standard": {}}));
            let mut syms = v.get("symbols")?.as_array()?.clone();
            syms.push(json!({
                "text": {
                    "at": [
                        "if(Label Position = 0, 380, if(Label Position = 2, -380, 0))",
                        "if(Label Position = 1, 420, if(Label Position = 3, -420, 0))"
                    ],
                    "height": 120.0,
                    "value": "{Circuit}",
                    "align": "center"
                },
                "visible": "Show Circuit"
            }));
            if cat == Category::Switch {
                syms.push(json!({
                    "text": {
                        "at": [
                            "if(Label Position = 0, 380, if(Label Position = 2, -380, 0))",
                            "if(Label Position = 1, 280, if(Label Position = 3, -560, -140))"
                        ],
                        "height": 120.0,
                        "value": "{Circuit 2}",
                        "align": "center"
                    },
                    "visible": "Show Circuit 2"
                }));
            }
            let forms = v.get("forms").cloned().unwrap_or_else(|| json!([]));
            let connectors = v.get("connectors").cloned().unwrap_or_else(|| json!([]));
            let default_elevation = v.get("default_elevation").and_then(Value::as_f64).unwrap_or(0.0);
            let family = json!({
                "category": cat,
                "parameters": parameters,
                "types": types,
                "forms": forms,
                "connectors": connectors,
                "default_elevation": default_elevation,
                "symbols": syms,
            });
            Some((name.to_string(), serde_json::from_value(family).ok()?))
        })
        .collect()
}

/// Adds parameter `p` to `parameters` unless the data already has one by its name.
fn add(parameters: &mut Vec<Value>, p: Value) {
    if !parameters.iter().any(|x| x.get("name") == p.get("name")) {
        parameters.push(p);
    }
}

#[cfg(test)]
mod tests;
