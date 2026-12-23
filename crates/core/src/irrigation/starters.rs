//! The starter sprinkler families, a type for each head of the irrigation code (`plumbing.sprinkler_heads`): a body in the ground, its
//! top flush with what it stands on, and its nozzle up by `Popup Height`. They stand on a toposolid, a floor or a level, and
//! take a pipe at the bottom of the body. Their plan symbols are [`super::symbol`]'s.

use bimcraft_i18n::msg;
use serde_json::{Map, Value, json};

use super::head::{self, HeadRow, Heads};
use crate::language::Language;

/// How deep the body of a head goes for each mm its nozzle rises, and how much more, mm: room for the riser it hides.
const BODY: (f64, f64) = (1.0, 50.0);

/// The families by name, in `language`.
pub fn library(language: Language) -> Vec<(String, Value)> {
    let heads = crate::codes::library_rules::<Heads>();
    // What the code's names are said by; a family a project's code adds keeps its own.
    let _named = [msg!("Spray Sprinkler"), msg!("Rotor Sprinkler"), msg!("Impact Sprinkler"), msg!("Bubbler"), msg!("Drip Emitter")];
    let mut families: Vec<(&str, Vec<&HeadRow>)> = Vec::new();
    for row in &heads.rows {
        match families.iter_mut().find(|(f, _)| *f == row.family) {
            Some((_, rows)) => rows.push(row),
            None => families.push((&row.family, vec![row])),
        }
    }
    families.into_iter().map(|(name, rows)| (language.word(name).to_string(), family(&rows, language))).collect()
}

fn family(rows: &[&HeadRow], language: Language) -> Value {
    let first = rows.first().copied();
    let kind = first.map_or("spray", |r| r.kind.as_str());
    let values = |r: &HeadRow| -> Map<String, Value> {
        let round = |x: f64| (x * 1e4).round() / 1e4;
        let mut t = Map::new();
        for (name, x) in [
            (head::MIN_RADIUS, r.radius_mm[0]),
            (head::MAX_RADIUS, r.radius_mm[1]),
            (head::MIN_ARC, r.arc_deg[0]),
            (head::MAX_ARC, r.arc_deg[1]),
            (head::MIN_FLOW, round(r.full_flow(r.radius_mm[0]))),
            (head::MAX_FLOW, round(r.full_flow(r.radius_mm[1]))),
            (head::PRESSURE, r.pressure_kpa),
            (CONNECTION, r.dn),
        ] {
            t.insert(name.to_string(), json!(x));
        }
        t
    };
    let types: Map<String, Value> = rows.iter().map(|r| (r.name.clone(), Value::Object(values(r)))).collect();
    let of = |name: &str| first.map(&values).and_then(|t| t.get(name).cloned()).unwrap_or(json!(0));
    let length = |name: &str| json!({"name": name, "kind": "length", "value": of(name)});
    let angle = |name: &str, instance: bool, value: Value| json!({"name": name, "kind": "angle", "instance": instance, "value": value});
    let number = |name: &str, instance: bool, value: Value| json!({"name": name, "kind": "number", "instance": instance, "value": value});
    let plastic = language.word("PVC").to_string();
    let depth = format!("-({} * {} + {})", head::POPUP, BODY.0, BODY.1);
    let post = |r: String, from: Value, to: Value| json!({"circle": {"centre": [0, 0], "radius": r}, "from": from, "to": to, "material": "Material"});
    json!({
        "category": "irrigationsprinkler",
        "kind": kind,
        "work_plane_based": true,
        "parameters": [
            {"name": head::RADIUS, "kind": "length", "instance": true, "value": 0},
            angle(head::ARC, true, json!(360)),
            angle(head::START, true, json!(0)),
            number(head::NOZZLE_FLOW, true, json!(0)),
            {"name": head::POPUP, "kind": "length", "instance": true, "value": first.map_or(100.0, |r| r.popup_mm)},
            length(head::MIN_RADIUS),
            length(head::MAX_RADIUS),
            angle(head::MIN_ARC, false, of(head::MIN_ARC)),
            angle(head::MAX_ARC, false, of(head::MAX_ARC)),
            number(head::MIN_FLOW, false, of(head::MIN_FLOW)),
            number(head::MAX_FLOW, false, of(head::MAX_FLOW)),
            number(head::PRESSURE, false, of(head::PRESSURE)),
            length(CONNECTION),
            {"name": "Material", "kind": "material", "value": plastic}
        ],
        "types": types,
        "forms": [
            post(format!("{CONNECTION} + 5"), json!(depth), json!(0)),
            post(format!("{CONNECTION} / 2"), json!(0), json!(head::POPUP))
        ],
        "connectors": [{
            "name": "Supply", "kind": "pipe", "domain": "irrigation", "flow": "in",
            "at": [0, 0, depth], "direction": [0, 0, -1], "size": CONNECTION
        }]
    })
}

/// The type parameter that is its connector's nominal diameter.
pub const CONNECTION: &str = "Connection Size";
