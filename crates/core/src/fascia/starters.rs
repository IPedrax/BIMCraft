//! The fascias a new project starts with: a plain board hung from the eave by its top back edge, in the two sizes most eaves
//! take, 1x6 and 1x8 (dressed, 3/4 in thick by 5 1/2 and 7 1/4 in deep), of the library's timber. A project without them (an
//! older one, or one from another program) takes them with `fascia_starters`.

use bimcraft_i18n::msg;
use serde_json::{Value, json};

use super::FasciaType;
use crate::language::Language;
use crate::model::Model;

/// How thick a board is, mm: 3/4 in.
const THICKNESS: f64 = 19.05;
/// Each starter type, its board's name, with how deep the board is, mm: 5 1/2 and 7 1/4 in.
pub(crate) const SIZES: [(&str, f64); 2] = [("1x6", 139.7), ("1x8", 184.15)];

/// The board's profile family, with its name in `language`.
pub(crate) fn family(language: Language) -> (String, Value) {
    let w = |s: &str| language.word(s).to_string();
    let (thickness, height) = (w("Thickness"), w("Height"));
    let length = |name: &str, value: f64| json!({"name": name, "kind": "length", "value": value});
    let types: serde_json::Map<String, Value> = SIZES.iter().map(|(name, deep)| ((*name).to_string(), json!({&height: deep}))).collect();
    let foot = format!("-{height}");
    let family = json!({
        "category": "profile",
        "parameters": [length(&thickness, THICKNESS), length(&height, SIZES[0].1)],
        "types": types,
        "profile": [
            {"start": [0, 0], "end": [0, &foot]},
            {"start": [0, &foot], "end": [&thickness, &foot]},
            {"start": [&thickness, &foot], "end": [&thickness, 0]},
            {"start": [&thickness, 0], "end": [0, 0]}
        ]
    });
    (w(msg!("Fascia Board")), family)
}

/// The starter types `m` hasn't.
pub(crate) fn missing(m: &Model) -> Vec<&'static str> {
    SIZES.iter().map(|(name, _)| *name).filter(|name| !m.types.fascia.contains_key(*name)).collect()
}

/// Gives `m`, which has the board's family, the starter types it hasn't, and says which. Of timber where the library has it.
pub(crate) fn types(m: &mut Model, language: Language) -> Vec<&'static str> {
    let added = missing(m);
    let timber = Some(language.word("Timber").to_string()).filter(|t| m.materials.contains_key(t)).unwrap_or_default();
    for name in &added {
        let t =
            FasciaType { profile: language.word("Fascia Board").to_string(), profile_type: (*name).to_string(), material: timber.clone() };
        m.types.fascia.insert((*name).to_string(), t);
    }
    added
}
