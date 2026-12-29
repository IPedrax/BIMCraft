//! Schedules whose rows aren't elements built: the project's views (Revit's View List) and the materials its walls, floors, roofs
//! and ceilings are made of (a material takeoff), a row for each of them in each element.

use std::collections::BTreeMap;

use bimcraft_i18n::msg;
use serde_json::{Map, Value, json};

use super::EXACT;
use crate::graphics::{graphics_of, scale_of};
use crate::model::{Element, Guid, Id, Model, Viewport};

/// The categories listed here alone: no element is filed under them, and no view filter picks them.
pub(super) const LISTS: [&str; 2] = ["view", "materiallayer"];

/// What kind of view `e` is, in English.
fn kind(e: &Element) -> &'static str {
    match e {
        Element::Level(_) => msg!("Floor Plan"),
        Element::PlanView(v) if v.ceiling => msg!("Ceiling Plan"),
        Element::PlanView(_) => msg!("Floor Plan"),
        Element::Section(_) => msg!("Section"),
        Element::Elevation(_) => msg!("Elevation"),
        Element::View3D(_) => msg!("3D View"),
        Element::DetailView(_) => msg!("Detail View"),
        Element::DraftingView(_) => msg!("Drafting View"),
        Element::Schedule(sc) if sc.takeoff.is_some() => msg!("Material Takeoff"),
        Element::Schedule(_) => msg!("Schedule"),
        Element::PanelSchedule(_) => msg!("Panel Schedule"),
        Element::RebarDetail(_) => msg!("Rebar Detail"),
        _ => msg!("View"),
    }
}

/// Whether view `e` is drawn at a scale.
fn scaled(e: &Element) -> bool {
    !matches!(e, Element::View3D(_) | Element::Schedule(_) | Element::PanelSchedule(_))
}

/// A row for each view of the project: where it stands on several sheets, the first by id.
pub(super) fn views(m: &Model) -> Vec<(Id, &Element, Value)> {
    let mut placed: BTreeMap<Guid, &Viewport> = BTreeMap::new();
    for e in m.elements.values() {
        if let Element::Viewport(v) = e {
            placed.entry(v.view).or_insert(v);
        }
    }
    let mut out = Vec::new();
    for id in m.views() {
        let Some(e) = m.elements.get(id) else { continue };
        let level = match e {
            Element::Level(l) => Some(l.name.clone()),
            Element::PlanView(v) => m.level(v.level).map(|l| l.name.clone()),
            _ => None,
        };
        let mut row = Map::new();
        row.insert("id".into(), json!(id));
        row.insert("name".into(), json!(m.view_name(id)));
        row.insert("kind".into(), json!(m.language.word(kind(e))));
        row.insert("level_name".into(), json!(level));
        if scaled(e) {
            row.insert("scale_text".into(), json!(m.units.scale(scale_of(m, id))));
        }
        if let Some(g) = graphics_of(m, id) {
            row.insert("detail_text".into(), json!(m.language.word(g.resolved(m).detail.name())));
            row.insert("template".into(), json!(g.template));
        }
        if let Some(v) = placed.get(&m.guid(id)) {
            if let Some(s) = m.sheet(v.sheet) {
                row.insert("sheet_number".into(), json!(s.number));
                row.insert("sheet_name".into(), json!(s.name));
            }
            row.insert("detail_number".into(), json!(v.detail_number.as_ref().map(ToString::to_string)));
        }
        out.push((id, e, Value::Object(row)));
    }
    out
}

/// A row for each material in each wall, floor, roof and ceiling: a layer's by the area it has through its thickness, as `takeoff`
/// measures it, and its framing's by its members' volume. An element whose area can't be worked out has none.
pub(super) fn materials(m: &Model) -> Vec<(Id, &Element, Value)> {
    use crate::takeoff::{Mass, function_name, layer_area, layers_of};
    let mut out = Vec::new();
    for (&id, e) in &m.elements {
        let Some((_, type_name, layers)) = layers_of(m, e) else { continue };
        let Some(area) = m.areas(id) else { continue };
        let row = |material: &str, function: &str, layer: Option<(f64, f64)>, volume: f64, mass: Option<f64>, density: f64| {
            let (thickness, area) = layer.unzip();
            let mut exact = json!({"volume_m3": volume});
            if let Some(area) = area {
                exact["area_m2"] = json!(area);
            }
            json!({
                "id": id, "material": material, "type": type_name, "function": m.language.word(function), "thickness": thickness,
                "area_m2": area.map(|x| round(x, 2)), "volume_m3": round(volume, 3), "mass_kg": mass.map(|x| round(x, 1)),
                "density": (density > 0.0).then_some(density), "level": m.level_of(e), "params": e.params(), EXACT: exact,
            })
        };
        // What each layer holds of the places the element shares, where elements cut each other by material.
        let changes = crate::view3d::weave::changes(m, id);
        for (k, layer) in layers.iter().enumerate() {
            if layer.demolished || layer.material.trim().is_empty() {
                continue;
            }
            let mass = m.materials.get(&layer.material).map(|x| Mass { density: x.density, per_area: x.mass_per_m2 }).unwrap_or_default();
            let area = layer_area(area.net, layer, changes.get(&Some(k)).copied()) / 1e6;
            let kg = mass.known().then(|| mass.of(area, layer.thickness));
            let volume = area * layer.thickness / 1000.0;
            let function = function_word(function_name(layer.function));
            out.push((id, e, row(&layer.material, function, Some((layer.thickness, area)), volume, kg, mass.density)));
        }
        if let Ok(Some(framing)) = crate::framing::of(m, id) {
            let material = framing.material.trim();
            if material.is_empty() {
                continue;
            }
            let volume: f64 = framing.members.iter().map(|x| x.section[0] * x.section[1] * x.length * f64::from(x.plies) / 1e9).sum();
            let density = m.materials.get(material).map_or(0.0, |x| x.density);
            let kg = (density > 0.0).then_some(volume * density);
            out.push((id, e, row(material, msg!("Framing"), None, volume, kg, density)));
        }
    }
    out
}

fn round(x: f64, places: i32) -> f64 {
    let k = 10f64.powi(places);
    (x * k).round() / k
}

/// What a layer does, as a schedule says it, in English.
fn function_word(function: &str) -> &'static str {
    match function {
        "structure" => msg!("Structure"),
        "substrate" => msg!("Substrate"),
        "thermal" => msg!("Thermal"),
        "membrane" => msg!("Membrane"),
        _ => msg!("Finish"),
    }
}
