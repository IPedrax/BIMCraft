//! Plan symbol sets: families loaded on demand with the `symbol_set` command. The one set so far is IEC 60617's graphical
//! symbols for installation plans, as the Belgian AREI/RGIE prints them in Table 2.23 (FOD Economie, Book 1), redrawn: the
//! names are those printed in its Dutch and French versions, and a symbol is drawn at about 30 mm per drawing point, so a
//! socket is about 25 cm wide on a plan. Their drawings are in `data/iec-60617-symbols.json`, in the families' own `symbols`
//! schema (mm, y up). Switches, push buttons, sockets, heaters and water heaters are parametric families, their variants
//! types; every family has an instance `Circuit` label it shows on `Show Circuit`, beside it as `Label Position` says, and
//! `Symbol Offset X` and `Y` that move the plan symbol, label and all, off the component's point in its own axes; the
//! socket and the large appliances (washing machine, tumble dryer, dishwasher, refrigerator, freezer) have 3D forms and a
//! power connector. `arei` is the set's old name, still taken. A device's `Circuit` follows the circuits it is on
//! ([`circuit_labels`] and [`write_labels`], which the engine runs after every command).

use std::collections::BTreeSet;

use serde_json::{Value, json};

use crate::electrical::Circuit;
use crate::family::{Category, Family};
use crate::ids::{Changed, Guid};
use crate::language::Language;
use crate::model::{Element, Id, MAX_TEXT, Model};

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

/// The instance parameter a symbol-set device shows its circuits by, and the one that shows it.
pub const CIRCUIT: &str = "Circuit";
pub const SHOW_CIRCUIT: &str = "Show Circuit";

/// A device's circuit label: its circuits' names (a circuit with none by its number) in order of number, parted by ", ",
/// and at most [`MAX_TEXT`] characters, as a text parameter holds.
pub fn circuit_label<'a>(circuits: impl IntoIterator<Item = &'a Circuit>) -> String {
    let mut on: Vec<(u32, String)> =
        circuits.into_iter().map(|c| (c.number, if c.name.is_empty() { c.number.to_string() } else { c.name.clone() })).collect();
    on.sort();
    let joined = on.into_iter().map(|(_, t)| t).collect::<Vec<_>>().join(", ");
    joined.chars().take(MAX_TEXT).collect()
}

/// Whether components of family `name` show a circuit label of their own: an instance `Circuit` and `Show Circuit`.
fn labelled(m: &Model, name: &str) -> bool {
    m.families.get(name).is_some_and(|f| [CIRCUIT, SHOW_CIRCUIT].iter().all(|n| f.parameters.iter().any(|p| p.instance && p.name == *n)))
}

/// The devices whose circuits changed from `before` to `m` (made, changed, deleted, by whatever command) and whose label
/// isn't what their circuits now make it: each with that label, none for a device on no circuit now. Only devices in a
/// changed circuit, before or after, are looked at, so one never on a circuit keeps what was typed; what a circuit holds
/// that is no element, no labelled component or a member of a group (whose members are its type's) is passed over.
pub(crate) fn circuit_labels(m: &Model, before: &Model) -> Vec<(Id, Option<String>)> {
    let changed: Vec<Id> = match m.elements.changed_since(&before.elements) {
        Changed::Ids(ids) => ids.into_iter().collect(),
        // Everything may have changed: the circuits, which are few (`derived::RARE`), compared.
        Changed::All => {
            let ids: BTreeSet<Id> = m.rare("circuit").into_iter().chain(before.rare("circuit")).collect();
            ids.into_iter().filter(|id| m.elements.get(*id) != before.elements.get(*id)).collect()
        }
    };
    let mut devices: BTreeSet<Guid> = BTreeSet::new();
    for id in changed {
        for e in [before.elements.get(id), m.elements.get(id)] {
            if let Some(Element::Circuit(c)) = e {
                devices.extend(c.devices.iter().copied());
            }
        }
    }
    if devices.is_empty() {
        return Vec::new();
    }
    let look = m.lookup();
    let mut out = Vec::new();
    for g in devices {
        let Some(id) = m.elements.id(g) else { continue };
        let Some(Element::Component(c)) = m.elements.get(id) else { continue };
        if !labelled(m, &c.family) {
            continue;
        }
        let (mut on, mut grouped) = (Vec::new(), false);
        for r in look.referrers(&g) {
            match m.elements.get(r) {
                Some(Element::Circuit(x)) if x.devices.contains(&g) => on.push(x),
                Some(e) if crate::groups::instance(e).is_some() => grouped = true,
                _ => {}
            }
        }
        if grouped {
            continue;
        }
        let label = Some(circuit_label(on)).filter(|t| !t.is_empty());
        let has = c.params.get(CIRCUIT).and_then(Value::as_str);
        let shown = label.is_none() || c.params.contains_key(SHOW_CIRCUIT);
        if has == label.as_deref() && shown {
            continue;
        }
        out.push((id, label));
    }
    out
}

/// The labels [`circuit_labels`] found, written: `Show Circuit` is turned on where the device holds no value of it, so a label
/// the user turned off stays off; a device on no circuit now loses its own `Circuit` (the family's value shows); `Circuit 2`, a
/// switch's other label, is the user's. The engine runs the two after every command ([`crate::engine::Session`]'s `perform`).
pub(crate) fn write_labels(m: &mut Model, labels: Vec<(Id, Option<String>)>) {
    for (id, label) in labels {
        let Some(Element::Component(c)) = m.elements.get_mut(id) else { continue };
        match label {
            Some(t) => {
                c.params.insert(CIRCUIT.into(), json!(t));
                c.params.entry(SHOW_CIRCUIT.to_string()).or_insert(json!(true));
            }
            None => {
                c.params.remove(CIRCUIT);
            }
        }
    }
}

#[cfg(test)]
mod tests;
