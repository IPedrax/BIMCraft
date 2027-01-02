//! What a planting schedule lists ([planting](../../../../docs/areas/planting.md#the-planting-schedule)): a row for
//! each placed plant, and for each plant of a planting area's mix a row that counts as many as the area holds of it.
//! A row is the element's own details with its plant's values beside them, each under `plant_<key>`, a list as its
//! words in a row, so a schedule's fields read them as any other.

use serde_json::{Value, json};

use crate::commands::element_json_with;
use crate::family::Category;
use crate::model::{Element, Id, Model};
use crate::rooms::Rooms;

/// The key a row's count is under where it stands for more than one: a planting area's plants of one type.
pub const ROW_COUNT: &str = "row_count";

/// The fields the Plant List has, the first what it is sorted and grouped by.
pub const PLANT_LIST: [&str; 5] = ["Botanical Name", "Common Name", "Habit", "Mature Height", "Count"];

/// A plant's values (`plant`, as [`crate::plants::params::told`] gives them) put beside the row's own: text as it is, a
/// number as it is, a list as its words in a row, a range as its two ends.
fn beside(row: &mut Value, plant: &Value) {
    let (Some(row), Some(plant)) = (row.as_object_mut(), plant.as_object()) else { return };
    for (key, v) in plant {
        let shown = match v {
            Value::Array(list) if list.iter().all(Value::is_number) && list.len() == 2 => {
                json!(format!("{}–{}", list[0], list[1]))
            }
            Value::Array(list) => {
                let words: Vec<String> = list.iter().map(|x| x.as_str().map_or_else(|| x.to_string(), str::to_string)).collect();
                json!(words.join(", "))
            }
            Value::Null | Value::Object(_) => continue,
            v => v.clone(),
        };
        row.insert(format!("plant_{key}"), shown);
    }
    // A plant of a family that does not grow still has a mature height to list: the middle of its range.
    for key in ["mature_height", "mature_spread"] {
        if row.contains_key(key) {
            continue;
        }
        let middle =
            plant.get(key).and_then(Value::as_array).filter(|r| r.len() == 2).and_then(|r| Some((r[0].as_f64()? + r[1].as_f64()?) / 2.0));
        if let Some(x) = middle {
            row.insert(key.into(), json!(x));
        }
    }
}

/// What a plant `spread` mm across needs of water in a week, litres, where its plant says its millimetres a week: that
/// depth over its canopy's round.
fn water(row: &mut Value, area_m2: f64) {
    let Some(mm) = row.get("plant_water_mm_week").and_then(Value::as_f64) else { return };
    if let Some(o) = row.as_object_mut() {
        o.insert("water_l_week".into(), json!((area_m2 * mm * 10.0).round() / 10.0));
    }
}

/// The rows of a planting schedule: each placed component of a planting family, then each planting area's plants by type, each
/// hedge's and each creeper.
pub fn rows(m: &Model) -> Vec<(Id, &Element, Value)> {
    let rooms = Rooms::new(m);
    let mut out = Vec::new();
    for (&id, e) in &m.elements {
        match e {
            Element::Component(c) if m.families.get(&c.family).is_some_and(|f| f.category == Category::Planting) => {
                let mut row = element_json_with(m, id, &rooms);
                let plant = row.get("plant").cloned().unwrap_or_default();
                beside(&mut row, &plant);
                let spread = row.get("shown_spread").or_else(|| row.get("mature_spread")).and_then(Value::as_f64).unwrap_or(0.0);
                water(&mut row, std::f64::consts::PI * (spread / 2000.0).powi(2));
                out.push((id, e, row));
            }
            Element::PlantingArea(a) => {
                let own = element_json_with(m, id, &rooms);
                let area_m2 = crate::geom::area(&a.boundary).abs() / 1e6;
                for (share, count) in a.mix.iter().zip(crate::site::planting::counts(a)) {
                    let mut row = own.clone();
                    let plant =
                        m.families.get(&share.family).and_then(|f| crate::plants::params::told(m, f, &share.type_name)).unwrap_or_default();
                    if let Some(o) = row.as_object_mut() {
                        o.insert("family".into(), json!(share.family));
                        o.insert("type".into(), json!(share.type_name));
                        o.insert("share".into(), json!(share.share));
                        o.insert(ROW_COUNT.into(), json!(count));
                        o.insert("area_m2".into(), json!(crate::commands::m2(crate::geom::area(&a.boundary).abs() * share.share / 100.0)));
                        if let Some(f) = m.families.get(&share.family) {
                            let ((height, spread), years, _) = crate::plants::generic::mature(m, f, &share.type_name);
                            if crate::plants::generic::grows(f) {
                                o.insert("mature_height".into(), json!(height));
                                o.insert("mature_spread".into(), json!(spread));
                                let (tall, wide) = crate::site::planting::size(m, a.level, share).unwrap_or((height, spread));
                                o.insert("shown_height".into(), json!(tall));
                                o.insert("shown_spread".into(), json!(wide));
                                o.insert("age".into(), json!(share.age));
                                o.insert("planted_height".into(), json!(share.planted_height));
                                o.insert("years_to_mature".into(), json!(years));
                            }
                        }
                    }
                    beside(&mut row, &plant);
                    water(&mut row, area_m2 * share.share / 100.0);
                    out.push((id, e, row));
                }
            }
            // A creeper is one plant, which takes the water of the area it covers.
            Element::Creeper(x) => {
                let mut row = element_json_with(m, id, &rooms);
                let plant = row.get("plant").cloned().unwrap_or_default();
                if let Some(o) = row.as_object_mut() {
                    o.insert(ROW_COUNT.into(), json!(1));
                    // The plant's family and type, as every row here, not the creeper's own type.
                    if let Some(t) = x.kind(m) {
                        o.insert("family".into(), json!(t.family));
                        o.insert("type".into(), json!(t.type_name));
                    }
                }
                beside(&mut row, &plant);
                water(&mut row, x.area() / 1e6);
                out.push((id, e, row));
            }
            // A hedge's plants are of one type; each takes the water of its own canopy, as a single plant does.
            Element::Hedge(h) => {
                let mut row = element_json_with(m, id, &rooms);
                let share = crate::site::hedge::share(h);
                let count = row.get("count").and_then(Value::as_u64).unwrap_or(0);
                let f = m.families.get(&h.family);
                let plant = f.and_then(|f| crate::plants::params::told(m, f, &h.type_name)).unwrap_or_default();
                let mut wide = 0.0;
                if let (Some(o), Some(f)) = (row.as_object_mut(), f) {
                    let ((height, spread), years, _) = crate::plants::generic::mature(m, f, &h.type_name);
                    o.insert(ROW_COUNT.into(), json!(count));
                    if crate::plants::generic::grows(f) {
                        let shown = crate::site::planting::size(m, h.level, &share).unwrap_or((height, spread));
                        for (key, v) in
                            [("mature_height", height), ("mature_spread", spread), ("shown_height", shown.0), ("shown_spread", shown.1)]
                        {
                            o.insert(key.into(), json!(v));
                        }
                        o.insert("years_to_mature".into(), json!(years));
                        wide = shown.1;
                    }
                }
                beside(&mut row, &plant);
                water(&mut row, count as f64 * std::f64::consts::PI * (wide / 2000.0).powi(2));
                out.push((id, e, row));
            }
            _ => {}
        }
    }
    out
}
