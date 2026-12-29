//! Material priorities: how strong a material is where elements overlap, 0 to 999, after Archicad's building materials. The
//! `material` command sets one, `material_priorities` turns the intersections on for a project and lists them, and [`of`] is
//! what a layer of a material counts as. See `docs/areas/material-priorities.md`.

use serde_json::{Value, json};

use crate::language::Language;
use crate::model::{ColumnType, Element, Model};

/// The strongest a material may be.
pub const MAX: u16 = 999;
/// What a material that says nothing counts as, and a layer of no material.
pub const UNSET: u16 = 500;
/// What a column, a beam or a footing of no material counts as: it carries, whatever it is made of, as the starter's concrete.
pub const CARRIES: u16 = 900;

/// The starter library's priorities, by its materials' English names: what carries stands over what fills, what fills over
/// what finishes, and a wall's finish over a floor's, which stops at it. They are only where a project starts: a project sets its own.
const STARTER: &[(&str, u16)] = &[
    ("Metal", 950),
    ("Concrete", 900),
    ("Concrete block", 750),
    ("Brick", 700),
    ("Timber", 650),
    ("Pine", 640),
    ("Wood", 600),
    ("OSB", 450),
    ("MDF", 420),
    ("Insulation", 400),
    ("Membrane", 380),
    ("Plaster", 370),
    ("Siding", 365),
    ("Gypsum board", 360),
    ("Screed", 350),
    ("Roof tiles", 260),
    ("Marble", 200),
    ("Ceramic tile", 190),
    ("Paving", 120),
    ("Gravel", 60),
    ("Grass", 20),
    ("Water", 10),
];

/// The priority of the starter material `name`, in any of the project's languages; none for any other name.
pub fn starter(name: &str) -> Option<u16> {
    let name = name.trim();
    let is = |english: &str| name.eq_ignore_ascii_case(english) || Language::ALL.iter().any(|l| l.word(english) == name);
    STARTER.iter().find(|(english, _)| is(english)).map(|(_, p)| *p)
}

/// What a layer of material `name` counts as where it meets another: its material's priority, [`UNSET`] where that has none
/// or `name` names none.
pub fn of(m: &Model, name: &str) -> u16 {
    m.materials.get(name).and_then(|x| x.priority).unwrap_or(UNSET)
}

/// Every material with what it counts as and whether it says so itself, the strongest first, then by name: the order the
/// Materials window lists them in by priority.
pub fn ranked(m: &Model) -> Vec<(&str, u16, bool)> {
    let mut out: Vec<(&str, u16, bool)> =
        m.materials.iter().map(|(n, x)| (n.as_str(), x.priority.unwrap_or(UNSET), x.priority.is_some())).collect();
    out.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
    out
}

/// `v` as a priority; none for what isn't one.
pub(crate) fn read(v: &Value) -> Option<u16> {
    v.as_u64().and_then(|p| u16::try_from(p).ok()).filter(|p| *p <= MAX)
}

/// What element `e`'s type is made of, where it is of one material: a column's, a footing's or a run's; none for any other.
pub(crate) fn whole<'a>(m: &'a Model, e: &Element) -> Option<&'a str> {
    m.column_type(e).map(|t| t.material.as_str()).or_else(|| m.run_type(e).map(|t| t.material.as_str()))
}

/// The library's own materials given to the structural columns' and footings' types that name none, so that they join what is
/// made of the same: a steel section's Metal, one named concrete, and a footing, Concrete. How many it gave.
fn fill_types(m: &mut Model) -> usize {
    let [concrete, metal] = ["Concrete", "Metal"].map(|n| m.language.word(n).to_string());
    let has = |n: &str| m.materials.contains_key(n);
    let (concrete, metal) = (Some(&concrete).filter(|n| has(n)), Some(&metal).filter(|n| has(n)));
    let word = concrete.map(|n| n.to_lowercase());
    let mut given = 0;
    let mut give = |t: &mut ColumnType, to: Option<&String>| {
        if let Some(to) = to.filter(|_| t.material.is_empty()) {
            t.material.clone_from(to);
            given += 1;
        }
    };
    for (name, t) in m.types.structural_column.iter_mut() {
        let named = |w: &str| name.to_lowercase().contains(w);
        let of = if t.profile.is_some() { metal } else { concrete.filter(|_| named("concrete") || word.as_deref().is_some_and(named)) };
        give(t, of);
    }
    for t in m.types.footing.values_mut() {
        give(t, concrete);
    }
    given
}

/// The starter's priority given to each of `m`'s materials that has none and is one of the starter's: how many it gave.
fn fill(m: &mut Model) -> usize {
    let mut given = 0;
    let Model { materials, .. } = m;
    for (name, x) in materials.iter_mut().filter(|(_, x)| x.priority.is_none()) {
        if let Some(p) = starter(name) {
            x.priority = Some(p);
            given += 1;
        }
    }
    given
}

/// The `material_priorities` command.
pub(crate) fn command(s: &mut crate::engine::Session, p: &Value) -> Result<Value, String> {
    let c = "material_priorities";
    let keys = p.as_object();
    if let Some(k) = keys.and_then(|o| o.keys().find(|k| !["on", "set"].contains(&k.as_str()))) {
        return Err(format!("{c}: `{k}` isn't one of on, set"));
    }
    let on = match p.get("on") {
        None | Some(Value::Null) => None,
        Some(Value::Bool(b)) => Some(*b),
        Some(v) => return Err(format!("{c}: `on` is true or false, not {v}")),
    };
    let mut set: Vec<(String, Option<u16>)> = Vec::new();
    match p.get("set") {
        None | Some(Value::Null) => {}
        Some(Value::Object(o)) => {
            for (name, v) in o {
                if !s.model.materials.contains_key(name) {
                    return Err(format!("{c}: the library has no `{name}`"));
                }
                let value = if v.is_null() {
                    None
                } else {
                    Some(read(v).ok_or_else(|| format!("{c}: `{name}`: a priority is a whole number from 0 to {MAX}, or null, not {v}"))?)
                };
                set.push((name.clone(), value));
            }
        }
        Some(v) => return Err(format!("{c}: `set` is {{material: priority | null}}, not {v}")),
    }
    let (mut given, mut types) = (0, 0);
    if on.is_some() || !set.is_empty() {
        let m = s.model_mut();
        if let Some(on) = on {
            // The first time, what the project's materials are says how strong they are, where they are the starter's.
            if on && !m.material_priorities {
                (given, types) = (fill(m), fill_types(m));
            }
            m.material_priorities = on;
        }
        for (name, value) in set {
            if let Some(x) = m.materials.get_mut(&name) {
                x.priority = value;
            }
        }
    }
    let m = &s.model;
    let materials: Vec<Value> = ranked(m).into_iter().map(|(name, p, own)| json!({"name": name, "priority": p, "set": own})).collect();
    Ok(json!({"on": m.material_priorities, "given": given, "types": types, "materials": materials}))
}
