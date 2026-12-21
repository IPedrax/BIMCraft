//! A planting type's plant: the plant of a database it is linked to, or the values typed for one that is in none, and
//! the parameters every type of every planting family has from it ([planting](../../../../docs/areas/planting.md)).
//! Linked, the parameters are read from the entry each time and kept nowhere else, so they follow it when it changes.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::family::{Category, Family};
use crate::ids::Guid;
use crate::model::Model;
use crate::plants::Entry;

/// What a type says of a plant no database holds: each value as typed, none where nothing was.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Own {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub botanical: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub common: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub family: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub habit: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub leaf: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mature_height: Option<[f64; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mature_spread: Option<[f64; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub years_to_mature: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub growth_rate: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub water_need: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub water_mm_week: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hardiness_zone: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_temp_c: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub light: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub soil: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ph: Option<[f64; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub foliage_color: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flower_color: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bloom: Option<Vec<u8>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub uses: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub native: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub toxic_pets: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub invasive: Option<Vec<String>>,
}

impl Own {
    pub fn is_empty(&self) -> bool {
        *self == Own::default()
    }

    /// The names of the values typed.
    pub fn typed(&self) -> Vec<String> {
        match serde_json::to_value(self) {
            Ok(Value::Object(o)) => o.keys().cloned().collect(),
            _ => Vec::new(),
        }
    }

    /// As an entry, to hold it to an entry's rules and to read its parameters as an entry's: what wasn't typed is what an
    /// entry must have, and `given` says which of those were.
    fn as_entry(&self) -> Entry {
        Entry {
            guid: Guid::default(),
            botanical: self.botanical.clone().unwrap_or_else(|| "plant".into()),
            synonyms: Vec::new(),
            family: self.family.clone(),
            common: self.common.iter().map(|c| ("en".to_string(), c.clone())).collect(),
            habit: self.habit.clone().unwrap_or_else(|| "perennial".into()),
            leaf: self.leaf.clone(),
            mature_height: self.mature_height.unwrap_or([1000.0, 1000.0]),
            mature_spread: self.mature_spread,
            years_to_mature: self.years_to_mature,
            growth_rate: self.growth_rate.clone(),
            water_need: self.water_need.clone(),
            water_mm_week: self.water_mm_week,
            min_temp_c: self.min_temp_c,
            hardiness_zone: self.hardiness_zone,
            light: self.light.clone(),
            soil: self.soil.clone(),
            ph: self.ph,
            foliage_color: self.foliage_color.clone(),
            flower_color: self.flower_color.clone(),
            bloom: self.bloom.clone(),
            uses: self.uses.clone(),
            native: self.native.clone(),
            native_regions: None,
            invasive: self.invasive.clone(),
            toxic_pets: self.toxic_pets.clone().unwrap_or_else(|| "unknown".into()),
            popularity: 0.0,
            sources: BTreeMap::new(),
            ids: BTreeMap::new(),
        }
    }

    pub fn check(&self) -> Result<(), String> {
        crate::plants::check_entry(&self.as_entry(), None)
    }
}

/// A planting type's plant.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TypePlant {
    /// The plant it is: an entry of one of the project's databases, or of the shipped library.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plant: Option<Guid>,
    /// With no plant, the values typed.
    #[serde(default, skip_serializing_if = "Own::is_empty")]
    pub own: Own,
}

/// A plant parameter of a type: its group and name as Type Properties show them, its key, its value (null: none), and
/// whether it is from the plant database (and so not to be typed over).
#[derive(Clone, Debug, PartialEq)]
pub struct Param {
    pub group: &'static str,
    pub name: &'static str,
    pub key: &'static str,
    pub value: Value,
    pub linked: bool,
}

/// The plant parameters, in the order Type Properties lists them: group, name, key.
pub const PARAMS: [(&str, &str, &str); 25] = [
    ("Plant", "Plant", "plant"),
    ("Plant", "Botanical Name", "botanical"),
    ("Plant", "Common Name", "common"),
    ("Plant", "Family", "family"),
    ("Plant", "Habit", "habit"),
    ("Plant", "Leaf Retention", "leaf"),
    ("Dimensions", "Mature Height", "mature_height"),
    ("Dimensions", "Mature Spread", "mature_spread"),
    ("Dimensions", "Years to Maturity", "years_to_mature"),
    ("Growth", "Growth Rate", "growth_rate"),
    ("Growth", "Water Need", "water_need"),
    ("Growth", "Water per Week", "water_mm_week"),
    ("Growth", "Hardiness Zones", "hardiness_zone"),
    ("Growth", "Minimum Temperature", "min_temp_c"),
    ("Growth", "Light", "light"),
    ("Growth", "Soil", "soil"),
    ("Growth", "Soil pH", "ph"),
    ("Appearance", "Foliage Colour", "foliage_color"),
    ("Appearance", "Flower Colour", "flower_color"),
    ("Appearance", "Bloom Months", "bloom"),
    ("Use", "Uses", "uses"),
    ("Use", "Native Regions", "native"),
    ("Use", "Toxic to Pets", "toxic_pets"),
    ("Use", "Invasive In", "invasive"),
    ("Identity Data", "Database Source", "source"),
];

/// The value of parameter `key` of entry `e`, its common name in language `code`. With `given`, only what `own` typed.
fn value(e: &Entry, key: &str, code: &str, own: Option<&Own>) -> Value {
    let typed = |has: bool, v: Value| if own.is_none() || has { v } else { Value::Null };
    match key {
        "botanical" => typed(own.is_none_or(|o| o.botanical.is_some()), json!(e.botanical)),
        "common" => json!(e.common_in(code)),
        "family" => json!(e.family),
        "habit" => typed(own.is_none_or(|o| o.habit.is_some()), json!(e.habit)),
        "leaf" => json!(e.leaf),
        "mature_height" => typed(own.is_none_or(|o| o.mature_height.is_some()), json!(e.mature_height)),
        "mature_spread" => json!(e.mature_spread),
        "years_to_mature" => json!(e.years_to_mature),
        "growth_rate" => json!(e.growth_rate),
        "water_need" => json!(e.water_need),
        "water_mm_week" => json!(e.water_mm_week),
        "hardiness_zone" => json!(e.hardiness_zone.map(|z| z.to_string())),
        "min_temp_c" => json!(e.min_temp_c),
        "light" => json!(e.light),
        "soil" => json!(e.soil),
        "ph" => json!(e.ph.map(|[lo, hi]| format!("{lo}–{hi}"))),
        "foliage_color" => json!(e.foliage_color),
        "flower_color" => json!(e.flower_color),
        "bloom" => json!(e.bloom),
        "uses" => json!(e.uses),
        "native" => json!(e.native.as_ref().map(|n| n.join(", "))),
        "toxic_pets" => typed(own.is_none_or(|o| o.toxic_pets.is_some()), json!(e.toxic_pets)),
        "invasive" => json!(e.invasive.as_ref().map(|n| n.join(", "))),
        _ => Value::Null,
    }
}

/// Whether entry `e` gives parameter `key`: a value of its database's, which a type linked to it shows and never types
/// over. What it leaves empty (and a toxicity it calls `unknown`) the type may type.
pub fn given(e: &Entry, key: &str) -> bool {
    match key {
        "plant" | "source" | "botanical" | "habit" | "mature_height" => true,
        "common" => !e.common.is_empty(),
        "family" => e.family.is_some(),
        "leaf" => e.leaf.is_some(),
        "mature_spread" => e.mature_spread.is_some(),
        "years_to_mature" => e.years_to_mature.is_some(),
        "growth_rate" => e.growth_rate.is_some(),
        "water_need" => e.water_need.is_some(),
        "water_mm_week" => e.water_mm_week.is_some(),
        "hardiness_zone" => e.hardiness_zone.is_some(),
        "min_temp_c" => e.min_temp_c.is_some(),
        "light" => e.light.as_ref().is_some_and(|v| !v.is_empty()),
        "soil" => e.soil.as_ref().is_some_and(|v| !v.is_empty()),
        "ph" => e.ph.is_some(),
        "foliage_color" => e.foliage_color.is_some(),
        "flower_color" => e.flower_color.is_some(),
        "bloom" => e.bloom.as_ref().is_some_and(|v| !v.is_empty()),
        "uses" => e.uses.as_ref().is_some_and(|v| !v.is_empty()),
        "native" => e.native.as_ref().is_some_and(|v| !v.is_empty()),
        "toxic_pets" => e.toxic_pets != "unknown",
        "invasive" => e.invasive.as_ref().is_some_and(|v| !v.is_empty()),
        _ => false,
    }
}

/// The keys of `own` that entry `e` gives ([`given`]): typed for a type before it was linked to `e`, they give way to it.
pub fn shadowed(own: &Own, e: &Entry) -> Vec<String> {
    own.typed().into_iter().filter(|k| given(e, k)).collect()
}

/// `own` without what entry `e` gives.
pub fn beside(own: &Own, e: &Entry) -> Own {
    let mut v = serde_json::to_value(own).unwrap_or(Value::Null);
    if let Some(o) = v.as_object_mut() {
        o.retain(|k, _| !given(e, k));
    }
    serde_json::from_value(v).unwrap_or_default()
}

/// The value parameter `key` holds for `text` as Type Properties takes it: none for nothing typed; a range (`8000, 12000`,
/// `6–7`, or one number for both ends) for heights, spreads and pH; a number; a list of words parted by commas; bloom
/// months as numbers; else the text. Lengths are millimetres, as the rows show them.
pub fn typed_value(key: &str, text: &str) -> Result<Value, String> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(Value::Null);
    }
    let number = |t: &str| t.trim().parse::<f64>().ok().filter(|x| x.is_finite()).ok_or_else(|| format!("`{t}` is not a number"));
    let words = || text.split(',').map(str::trim).filter(|w| !w.is_empty()).map(String::from).collect::<Vec<_>>();
    Ok(match key {
        "mature_height" | "mature_spread" | "ph" => {
            // Parted by a comma, an en dash, `to`, or a hyphen after the first figure (never a minus sign).
            let cut = text.replace(" to ", ",").replace('–', ",");
            let cut = match cut.get(1..).and_then(|rest| rest.find('-')) {
                Some(i) if !cut.contains(',') => format!("{},{}", cut.get(..=i).unwrap_or(""), cut.get(i + 2..).unwrap_or("")),
                _ => cut,
            };
            let parts: Vec<&str> = cut.split(',').map(str::trim).filter(|w| !w.is_empty()).collect();
            match parts.as_slice() {
                [one] => {
                    let x = number(one)?;
                    json!([x, x])
                }
                [lo, hi] => json!([number(lo)?, number(hi)?]),
                _ => return Err(format!("`{text}` is a range: two numbers, as `8000, 12000`")),
            }
        }
        "years_to_mature" | "water_mm_week" | "min_temp_c" => json!(number(text)?),
        "hardiness_zone" => {
            json!(
                text.parse::<u8>()
                    .ok()
                    .filter(|z| (1..=13).contains(z))
                    .ok_or_else(|| format!("`{text}` is no hardiness zone, 1 to 13"))?
            )
        }
        "bloom" => {
            let months: Result<Vec<u8>, String> = words()
                .iter()
                .map(|w| w.parse::<u8>().ok().filter(|m| (1..=12).contains(m)).ok_or_else(|| format!("`{w}` is no month, 1 to 12")))
                .collect();
            json!(months?)
        }
        "light" | "soil" | "uses" | "native" | "invasive" => json!(words()),
        _ => json!(text),
    })
}

/// The plant parameters of type `ty` of family `f`: none where the family is no planting family. A linked type's are
/// its entry's, each marked so; what its entry leaves empty is the type's own, typed, and not marked. One whose plant no
/// database holds any more has the link and nothing else.
pub fn parameters(m: &Model, f: &Family, ty: &str) -> Option<Vec<Param>> {
    if f.category != Category::Planting {
        return None;
    }
    let code = m.language.code();
    let of = f.plants.get(ty);
    let link = of.and_then(|t| t.plant);
    let found = link.and_then(|g| m.plant(g));
    let own = of.map(|t| t.own.clone()).unwrap_or_default();
    let typed = own.as_entry();
    Some(
        PARAMS
            .iter()
            .map(|&(group, name, key)| {
                let from_database = match (key, found) {
                    ("plant", _) => link.is_some(),
                    (_, Some((e, _))) => given(e, key),
                    (_, None) => link.is_some(),
                };
                let value = match (key, link, found) {
                    ("plant", _, _) => json!(link),
                    ("source", _, Some((e, database))) => {
                        let from: std::collections::BTreeSet<&str> = e.sources.values().flat_map(|s| s.split('+')).collect();
                        let listed = from.into_iter().collect::<Vec<_>>().join(", ");
                        json!(match database {
                            Some(d) if listed.is_empty() => d.to_string(),
                            Some(d) => format!("{d} ({listed})"),
                            None => format!("BIMCraft's plant library ({listed})"),
                        })
                    }
                    ("source", _, None) => Value::Null,
                    (_, Some(_), Some((e, _))) if given(e, key) => value(e, key, code, None),
                    (_, Some(_), Some(_)) => value(&typed, key, code, Some(&own)),
                    (_, Some(_), None) => Value::Null,
                    (_, None, _) => value(&typed, key, code, Some(&own)),
                };
                Param { group, name, key, value, linked: from_database }
            })
            .collect(),
    )
}

/// The plant parameters as a command tells them: `{key: value}`, with `linked`.
pub fn told(m: &Model, f: &Family, ty: &str) -> Option<Value> {
    let params = parameters(m, f, ty)?;
    let mut out = serde_json::Map::new();
    out.insert("linked".into(), json!(params.first().is_some_and(|p| p.linked)));
    for p in params {
        out.insert(p.key.into(), p.value);
    }
    Some(Value::Object(out))
}
