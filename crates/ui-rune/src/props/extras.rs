//! The palette's rows that come from the project's own data, not from a table of fields: a component's family parameters (by Revit's headings)
//! and the project's parameters of the category (`Manage > Project Parameters`). An edit is a `modify` with `params` (`kind::nested`), as egui's.
//! The keys of rows are `&'static str`, so each parameter's key is made once and kept (`interned`), which caps how many a session keeps.

use std::collections::BTreeSet;
use std::sync::{Mutex, OnceLock};

use bimcraft_core::family::{Kind as Holds, Under};
use bimcraft_core::model::{Element, Id, Location, Model, ParameterKind, Scope};
use bimcraft_core::phasing;
use bimcraft_core::units::Units;
use serde_json::{Value, json};

use super::kind::{self, Kind};
use super::panel::{Block, Editor, Group, Pick, Row};
use crate::discipline::{Patch, Picture};
use crate::lang::t;
use crate::lang::tf;

/// The most rows the extras give a selection, and the most distinct parameter names a session keeps a key for.
const MOST_ROWS: usize = 200;
const MOST_KEYS: usize = 4096;
/// The longest key kept, and the most materials a list offers.
const MOST_LEN: usize = 200;
const MOST_MATERIALS: usize = 200;

/// `key` as a `&'static str`. shortcut: each distinct key is leaked once, up to `MOST_KEYS`; past that a parameter has no row. Upgrade when rows
/// can hold an owned key.
fn interned(key: String) -> Option<&'static str> {
    static KEYS: OnceLock<Mutex<BTreeSet<&'static str>>> = OnceLock::new();
    let mut keys = KEYS.get_or_init(|| Mutex::new(BTreeSet::new())).lock().ok()?;
    if let Some(known) = keys.get(key.as_str()) {
        return Some(*known);
    }
    if keys.len() >= MOST_KEYS || key.len() > MOST_LEN {
        return None;
    }
    let kept: &'static str = Box::leak(key.into_boxed_str());
    keys.insert(kept);
    Some(kept)
}

/// What every one of `values` holds, or none when they differ (a blank across a selection may be values that differ).
fn shared(values: Vec<Value>) -> Value {
    match values.first() {
        Some(first) if values.iter().all(|v| v == first) => first.clone(),
        _ => Value::Null,
    }
}

fn text_row(key: &'static str, label: &str, kind: Kind, editor: Editor, val: &Value, units: Units) -> Row {
    Row { key, label: label.to_string(), kind, shown: kind::shown(kind, val, units), editor, via: None }
}

/// The project's parameters that mean something for the one category the selection is of, each a row: a field, a check box for a yes or no, or
/// the value read for one a command alone changes. An area is shown, not typed here. None when there is none.
pub fn project_group(m: &Model, ids: &[Id]) -> Option<Group> {
    let cats: BTreeSet<&str> = ids.iter().filter_map(|id| m.elements.get(*id)).map(Element::category).collect();
    let cat = match (cats.len(), cats.first()) {
        (1, Some(c)) => *c,
        _ => return None,
    };
    // One a family has tied to it is the family's, shown with the family's own.
    let family_has = |name: &str| {
        ids.iter().any(|i| {
            let family = m.elements.get(*i).and_then(Element::family).and_then(|(f, _)| m.families.get(f));
            family.is_some_and(|f| f.parameters.iter().any(|q| q.name == name))
        })
    };
    let mut rows = Vec::new();
    for (name, p) in &m.parameters {
        if rows.len() >= MOST_ROWS {
            break;
        }
        if p.scope != Scope::Instance || !p.categories.iter().any(|c| c == cat) || family_has(name) {
            continue;
        }
        let held =
            ids.iter().map(|i| m.elements.get(*i).and_then(Element::params).and_then(|q| q.get(name)).cloned().unwrap_or(Value::Null));
        let val = bimcraft_core::photos::told(m, shared(held.collect()));
        let Some(key) = interned(format!("params.{name}")) else { continue };
        let (kind, editor) = match p.kind {
            ParameterKind::YesNo => (Kind::Flag, Editor::Check(val.as_bool().unwrap_or(false))),
            ParameterKind::Length => (Kind::Length, Editor::Text { hint: "" }),
            ParameterKind::Number | ParameterKind::Integer | ParameterKind::Volume | ParameterKind::Angle => {
                (Kind::Number, Editor::Text { hint: "" })
            }
            ParameterKind::Text | ParameterKind::Key => (Kind::Text, Editor::Text { hint: "" }),
            // Its picture's name; a picture is given in a schedule's cell.
            ParameterKind::Image => (Kind::Text, Editor::Read),
            ParameterKind::Area => (Kind::Number, Editor::Read),
        };
        let editor = if p.read_only { Editor::Read } else { editor };
        rows.push(text_row(key, name, kind, editor, &val, m.units));
    }
    (!rows.is_empty()).then(|| Group { key: "Project Parameters", name: t("Project Parameters").to_string(), rows })
}

/// The instance parameters of the family the selected components (or doors, or windows) are of, by Revit's headings and then the family's
/// own as Other. One family only: another across the selection has none to show. A parameter a formula works out, or that only reports, is
/// shown and not typed.
pub fn family_groups(m: &Model, ids: &[Id], all: &[Value]) -> Vec<Group> {
    let families: BTreeSet<&str> = ids.iter().filter_map(|id| m.elements.get(*id)?.family().map(|(f, _)| f)).collect();
    let (1, Some(name)) = (families.len(), families.first()) else { return Vec::new() };
    if !ids.iter().all(|i| m.elements.get(*i).is_some_and(|e| e.family().is_some())) {
        return Vec::new();
    }
    let Some(family) = m.families.get(*name) else { return Vec::new() };
    let materials: Vec<Pick> =
        m.materials.keys().take(MOST_MATERIALS).map(|n| Pick { label: n.clone(), value: json!(n), also: None }).collect();
    let mut groups: Vec<Group> = Vec::new();
    for p in family.parameters.iter().filter(|p| p.instance).take(MOST_ROWS) {
        let val = shared(all.iter().map(|j| j["values"][p.name.as_str()].clone()).collect());
        let Some(key) = interned(format!("params.{}", p.name)) else { continue };
        let (kind, editor) = match p.kind {
            Holds::Length => (Kind::Length, Editor::Text { hint: "" }),
            Holds::Number | Holds::Angle | Holds::Integer | Holds::Area | Holds::Volume => (Kind::Number, Editor::Text { hint: "" }),
            // As the family stores them.
            Holds::Power => (Kind::Number, Editor::Text { hint: "W" }),
            Holds::Airflow => (Kind::Number, Editor::Text { hint: "m³/h" }),
            Holds::Text | Holds::Url => (Kind::Text, Editor::Text { hint: "" }),
            Holds::Currency => (Kind::Currency, Editor::Text { hint: "" }),
            Holds::YesNo => (Kind::Flag, Editor::Check(val.as_f64().is_some_and(|x| x != 0.0))),
            Holds::Material => {
                (Kind::Text, Editor::Choice { current: materials.iter().position(|o| o.value == val), options: materials.clone() })
            }
            Holds::FamilyType | Holds::MultilineText | Holds::Image => (Kind::Text, Editor::Read),
        };
        let editor = if p.formula.is_some() || p.reporting { Editor::Read } else { editor };
        let heading = match p.group() {
            Under::Group(g) => g.label(),
            Under::Own(_) => "Other",
        };
        let val = if p.kind == Holds::Image {
            val.as_str().and_then(|key| m.images.get(key)).map(|picture| json!(picture.name())).unwrap_or(val)
        } else {
            val
        };
        let row = text_row(key, &p.name, kind, editor, &val, m.units);
        match groups.iter_mut().find(|g| g.key == heading) {
            Some(g) => g.rows.push(row),
            None => groups.push(Group { key: heading, name: t(heading).to_string(), rows: vec![row] }),
        }
    }
    groups
}

/// A list row of `options` (the value each sets and its words) with the one in force by its words, none when the elements differ.
fn phase_row(key: &'static str, label: &str, options: Vec<Pick>, now: Option<&str>) -> Row {
    let current = now.and_then(|n| options.iter().position(|o| o.label == n));
    let shown = current.and_then(|i| options.get(i)).map(|o| o.label.clone()).unwrap_or_default();
    Row { key, label: t(label).to_string(), kind: Kind::Text, shown, editor: Editor::Choice { current, options }, via: None }
}

/// Phasing, for elements that hold parameters: the phase each was made in and the one it comes down in, and its design option while the project
/// has any. A value the elements do not share is blank. A door with no phase follows its wall, so the first phase is written out when it is picked.
pub fn phasing_group(m: &Model, ids: &[Id]) -> Option<Group> {
    let held: Vec<&Element> = ids.iter().filter_map(|id| m.elements.get(*id)).collect();
    if held.is_empty() || held.iter().any(|e| e.params().is_none()) || m.phases.is_empty() {
        return None;
    }
    // What they all say of `key`: `Some(None)` is that none says, and `None` that they differ.
    let one = |key: &str| -> Option<Option<String>> {
        let of = |e: &&Element| phasing::value(m, e, key).map(String::from);
        let first = held.first().and_then(of);
        held.iter().all(|e| of(e) == first).then_some(first)
    };
    let (none, main) = (t("<None>").to_string(), t("Main Model").to_string());
    let pick = |label: &str, value: Value| Pick { label: label.to_string(), value, also: None };
    let phases: Vec<Pick> = m.phases.iter().map(|p| pick(p, json!(p))).collect();
    let said = |v: Option<Option<String>>, default: &str| v.map(|v| v.unwrap_or_else(|| default.to_string()));
    let first_phase = m.phases.first().map(String::as_str).unwrap_or_default();
    let mut rows = Vec::new();
    let (created, demolished) = (interned(format!("params.{}", phasing::CREATED))?, interned(format!("params.{}", phasing::DEMOLISHED))?);
    rows.push(phase_row(created, "Phase Created", phases.clone(), said(one(phasing::CREATED), first_phase).as_deref()));
    let down: Vec<Pick> = std::iter::once(pick(&none, Value::Null)).chain(phases).collect();
    rows.push(phase_row(demolished, "Phase Demolished", down, said(one(phasing::DEMOLISHED), &none).as_deref()));
    if !m.option_sets.is_empty() {
        let all = m.option_sets.iter().flat_map(|(set, s)| s.options.iter().map(move |o| format!("{set}: {o}")));
        let options: Vec<Pick> = std::iter::once(pick(&main, Value::Null)).chain(all.map(|o| pick(&o, json!(o)))).take(MOST_ROWS).collect();
        rows.push(phase_row(
            interned(format!("params.{}", phasing::OPTION))?,
            "Design Option",
            options,
            said(one(phasing::OPTION), &main).as_deref(),
        ));
    }
    Some(Group { key: "Phasing", name: t("Phasing").to_string(), rows })
}

/// How the doors open: as placed, the hand flipped, the facing flipped, both. A tile of the picture is each, by its place.
pub const FLIPS: [(bool, bool); 4] = [(false, false), (true, false), (false, true), (true, true)];
/// The slopes of the presets, in per cent.
pub const PRESETS: [f64; 4] = [0.0, 1.0, 2.0, 5.0];

/// The doors among `ids` that can be flipped at all: one whose leaves slide, fold or stay put has no Opens positions to pick from.
pub fn flippable(m: &Model, ids: &[Id]) -> Vec<Id> {
    ids.iter()
        .copied()
        .filter(|id| matches!(m.elements.get(*id), Some(Element::Door(o)) if m.single_swing_door(o.family.as_deref(), &o.type_name)))
        .collect()
}

/// A preset's slope in degrees, falling when the floors fall (`sign` is -1 for those, so one that falls keeps falling).
pub fn preset_degrees(percent: f64, sign: f64) -> f64 {
    sign * f64::atan(percent / 100.0).to_degrees()
}

fn patch(rect: [f32; 4], fill: [u8; 3], bar: f32, picked: bool, name: &str, arg: usize) -> Patch {
    Patch { rect, fill, bar, picked, name: name.to_string(), arg }
}

/// The drawings under the rows of the elements selected: their type's layers to thickness (a wall's with its location lines, which a press picks), how
/// the doors open and the slope of the floors, as egui's palette has them. A picture is only for what is selected of one type, door or floor.
pub fn blocks(m: &Model, ids: &[Id], all: &[Value]) -> Vec<Block> {
    [layers_block(m, ids, all), opens_block(m, ids, all), slope_block(m, ids)].into_iter().flatten().collect()
}

fn layers_block(m: &Model, ids: &[Id], all: &[Value]) -> Option<Block> {
    const W: f32 = 260.0;
    // The category is the one the selection shares; the type is what each element's JSON says, so the types are not read again for every id.
    let first = crate::typeprops::of_element(m, *ids.first()?)?;
    if !all.iter().all(|j| j["type"].as_str() == Some(first.name.as_str())) {
        return None;
    }
    if !matches!(first.category.as_str(), "wall" | "floor" | "roof" | "ceiling" | "ramp") {
        return None;
    }
    let (_, _, thickness, layers) = m.layered_types().find(|(c, n, ..)| *c == first.category && *n == first.name)?;
    // A curtain wall has no layers, only its panels and mullions.
    let wall = first.category == "wall";
    if (wall && m.types.wall.get(&first.name).is_some_and(|w| w.curtain.is_some())) || !thickness.is_finite() || thickness <= 0.0 {
        return None;
    }
    let height = if wall { 40.0 } else { 64.0 };
    let bands: Vec<([u8; 3], f64)> = match layers {
        [] => vec![([180, 180, 190], thickness)],
        layers => {
            layers.iter().map(|l| (m.materials.get(&l.material).map_or([200, 200, 205], |x| x.color), l.thickness.max(0.0))).collect()
        }
    };
    let mut patches = Vec::new();
    let mut at = 0.0;
    for (i, (fill, band)) in bands.iter().enumerate() {
        let (a, b) = ((at / thickness) as f32, ((at + band) / thickness) as f32);
        // A wall's layers run across, a slab's down; none of these takes a press.
        let rect = if wall { [a * W, 0.0, (b - a) * W, height] } else { [0.0, a * height, W, (b - a) * height] };
        patches.push(patch(rect, *fill, 0.0, false, &tf("Layer {}", &[&(i + 1).to_string()]), usize::MAX));
        at += band;
    }
    let mut note = String::new();
    if wall {
        // The lines a wall can be located by, each a place to press; the one the walls share is picked.
        let shared: Vec<Location> = all.iter().map(|j| j["location"].as_str().and_then(Location::from_name).unwrap_or_default()).collect();
        let held = shared.first().filter(|l| shared.iter().all(|x| x == *l)).copied();
        // The first of `ALL` ends on top where lines share a place, as the first wins a tie in egui.
        for (i, loc) in Location::ALL.into_iter().enumerate().rev() {
            let x = (bimcraft_core::walls::depth(thickness, layers, loc) / thickness) as f32 * W;
            patches.push(patch([x - 6.0, 0.0, 12.0, height], [30, 30, 30], 2.0, held == Some(loc), t(loc.label()), i));
        }
        if let Some(loc) = held {
            note = tf("Location line: {}", &[t(loc.label())]);
        }
    }
    let title = if wall { t("Wall layers") } else { t("Layers, top down") };
    let hint = if wall { t("Press where the location line should run").to_string() } else { String::new() };
    Some(Block { kind: "layers", title: title.to_string(), picture: Picture { width: W, height, patches, labels: Vec::new(), hint }, note })
}

fn opens_block(m: &Model, ids: &[Id], all: &[Value]) -> Option<Block> {
    if ids.is_empty() || !ids.iter().all(|i| matches!(m.elements.get(*i), Some(Element::Door(_)))) {
        return None;
    }
    let can = flippable(m, ids);
    if can.is_empty() {
        return None;
    }
    let flag = |j: &Value, key: &str| j[key].as_bool().unwrap_or(false);
    let now: Vec<(bool, bool)> =
        ids.iter().zip(all).filter(|(id, _)| can.contains(id)).map(|(_, j)| (flag(j, "flip_hand"), flag(j, "flip_facing"))).collect();
    let shared = now.first().copied().filter(|f| now.iter().all(|g| g == f));
    let words = [t("As placed"), t("Flipped hand"), t("Flipped facing"), t("Flipped both")];
    let (mut patches, mut labels) = (Vec::new(), Vec::new());
    for (i, ((hand, facing), word)) in FLIPS.into_iter().zip(words).enumerate() {
        let (x, y) = ((i % 2) as f32 * 130.0, (i / 2) as f32 * 38.0);
        let on = shared == Some((hand, facing));
        patches.push(patch([x, y, 122.0, 30.0], if on { [200, 220, 250] } else { [235, 235, 235] }, 0.0, on, word, i));
        labels.push((x + 8.0, y + 8.0, word.to_string()));
    }
    let picture = Picture { width: 260.0, height: 68.0, patches, labels, hint: String::new() };
    Some(Block { kind: "opens", title: t("Opens").to_string(), picture, note: String::new() })
}

fn slope_block(m: &Model, ids: &[Id]) -> Option<Block> {
    let floors: Vec<(f64, bool)> = ids
        .iter()
        .map(|i| match m.elements.get(*i) {
            Some(Element::Floor(f)) => Some((f.slope, f.arrow.is_some())),
            _ => None,
        })
        .collect::<Option<Vec<(f64, bool)>>>()
        .filter(|f| !f.is_empty())?;
    let title = t("Slope").to_string();
    let empty = Picture { width: 260.0, height: 0.0, ..Picture::default() };
    // A floor with no slope arrow is flat until one is drawn, which the Slope Arrow tool does.
    if floors.iter().any(|(_, arrow)| !arrow) {
        let note = t("Flat: it has no slope arrow. Draw one from where its top stays toward where it rises.").to_string();
        return Some(Block { kind: "slope", title, picture: empty, note });
    }
    let slope = floors.first().map_or(0.0, |f| f.0);
    let shared = floors.iter().all(|(s, _)| *s == slope);
    let sign = if slope < 0.0 { -1.0 } else { 1.0 };
    let words = [t("Flat"), "1%", "2%", "5%"];
    let (mut patches, mut labels) = (Vec::new(), Vec::new());
    for (i, (percent, word)) in PRESETS.into_iter().zip(words).enumerate() {
        let x = i as f32 * 66.0;
        let on = shared && (slope - preset_degrees(percent, sign)).abs() < 1e-9;
        patches.push(patch([x, 0.0, 60.0, 30.0], if on { [200, 220, 250] } else { [235, 235, 235] }, 0.0, on, word, i));
        labels.push((x + 8.0, 8.0, word.to_string()));
    }
    let note = if shared { format!("{slope:.2}\u{b0} ({:.1}%)", slope.to_radians().tan() * 100.0) } else { String::new() };
    Some(Block { kind: "slope", title, picture: Picture { width: 260.0, height: 30.0, patches, labels, hint: String::new() }, note })
}

#[cfg(test)]
#[path = "extras_tests.rs"]
mod tests;
