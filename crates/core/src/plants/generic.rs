//! The generic plant families ([planting](../../../../docs/areas/planting.md#the-generic-plant-families)): one for each
//! way a plant grows, made in code, which any plant of a database is placed with. A family's `kind` says which it is.
//!
//! Each is a canopy turned about its trunk, its profile a few points of the family's `Height` and `Spread`, which are
//! not kept: each placed plant's are worked out ([`shown`]) from its plant's mature size and its own `Age` or
//! `Planted Height` ([`super::growth`]), and given to the family's formulas ([`seeds`]) in steps ([`bucket`]), so a
//! thousand trees of one type and a few ages share a few shapes. A planting family of the user's own that has the same
//! parameters grows the same way. Their plan symbols are drawn in code ([`super::symbol`]), so plans leave their forms
//! out.

use std::collections::BTreeMap;

use serde_json::{Value, json};

use crate::family::{Category, Family, Val};
use crate::language::Language;
use crate::model::{Component, Model};
use crate::plants::growth::{self, By, Grown};

/// The family parameters a plant's shown size is given to, mm: read by its forms' formulas, never typed.
pub const HEIGHT: &str = "Height";
pub const SPREAD: &str = "Spread";
/// A placed plant's age, years: 0, it is not said.
pub const AGE: &str = "Age";
/// The height a placed plant is planted at, mm, over its age: 0, it is not said.
pub const PLANTED_HEIGHT: &str = "Planted Height";
/// How a type's plan symbol is drawn: one of [`PLAN_SYMBOLS`].
pub const PLAN_SYMBOL: &str = "Plan Symbol";
/// The material parameters of the canopy and of the trunk.
pub const FOLIAGE: &str = "Foliage";
pub const BARK: &str = "Bark";

/// What `Plan Symbol` may say: the first, the view's detail level chooses (coarse simple, medium outline, fine detailed).
pub const PLAN_SYMBOLS: [&str; 4] = ["By Detail Level", "Simple", "Outline", "Detailed"];

/// The colours the starter foliage and bark materials have, and the greens a plant whose entry gives no foliage colour
/// is drawn in, by how it keeps its leaves: drawing choices, no standard's.
pub const FOLIAGE_COLOR: [u8; 3] = [92, 132, 74];
pub const BARK_COLOR: [u8; 3] = [112, 92, 72];
pub const EVERGREEN_COLOR: [u8; 3] = [56, 98, 62];
pub const DECIDUOUS_COLOR: [u8; 3] = [108, 146, 76];

/// One generic family: its kind, its English name, the height and spread its own type has (mm, a plant of no database),
/// where its trunk stops and how thick it is (shares of its height; none, it has no trunk), and its canopy's profile from
/// its foot up its outside to its top, each point its share of half the spread out and of the height up.
pub struct Generic {
    pub kind: &'static str,
    pub name: &'static str,
    pub size: (f64, f64),
    pub trunk: Option<(f64, f64)>,
    pub canopy: &'static [(f64, f64)],
}

pub const GENERIC: [Generic; 14] = [
    Generic {
        kind: "tree_round",
        name: "Generic Tree - Round",
        size: (10_000.0, 8_000.0),
        trunk: Some((0.36, 0.02)),
        canopy: &[(0.0, 0.32), (0.5, 0.365), (0.87, 0.49), (1.0, 0.66), (0.87, 0.83), (0.5, 0.955), (0.0, 1.0)],
    },
    Generic {
        kind: "tree_oval",
        name: "Generic Tree - Oval",
        size: (12_000.0, 7_000.0),
        trunk: Some((0.24, 0.02)),
        canopy: &[(0.0, 0.2), (0.55, 0.26), (0.92, 0.42), (1.0, 0.55), (0.85, 0.78), (0.5, 0.94), (0.0, 1.0)],
    },
    Generic {
        kind: "tree_conical",
        name: "Generic Tree - Conical",
        size: (15_000.0, 6_000.0),
        trunk: Some((0.13, 0.015)),
        canopy: &[(0.0, 0.1), (0.9, 0.12), (1.0, 0.16), (0.55, 0.55), (0.2, 0.86), (0.0, 1.0)],
    },
    Generic {
        kind: "tree_columnar",
        name: "Generic Tree - Columnar",
        size: (12_000.0, 3_000.0),
        trunk: Some((0.1, 0.012)),
        canopy: &[(0.0, 0.08), (0.8, 0.1), (1.0, 0.2), (1.0, 0.75), (0.75, 0.92), (0.35, 0.99), (0.0, 1.0)],
    },
    Generic {
        kind: "tree_weeping",
        name: "Generic Tree - Weeping",
        size: (9_000.0, 8_000.0),
        trunk: Some((0.6, 0.022)),
        canopy: &[(0.0, 0.55), (0.75, 0.45), (0.85, 0.22), (1.0, 0.3), (1.0, 0.6), (0.8, 0.85), (0.45, 0.97), (0.0, 1.0)],
    },
    Generic {
        kind: "tree_spreading",
        name: "Generic Tree - Spreading",
        size: (9_000.0, 12_000.0),
        trunk: Some((0.54, 0.025)),
        canopy: &[(0.0, 0.5), (0.35, 0.52), (0.85, 0.6), (1.0, 0.74), (0.9, 0.88), (0.55, 0.97), (0.0, 1.0)],
    },
    Generic {
        kind: "palm",
        name: "Generic Palm",
        size: (10_000.0, 5_000.0),
        trunk: Some((0.84, 0.015)),
        canopy: &[(0.0, 0.8), (0.35, 0.84), (0.9, 0.76), (1.0, 0.8), (0.6, 0.94), (0.2, 1.0), (0.0, 1.0)],
    },
    Generic {
        kind: "shrub",
        name: "Generic Shrub",
        size: (1_800.0, 1_800.0),
        trunk: None,
        canopy: &[(0.0, 0.0), (0.45, 0.0), (0.9, 0.22), (1.0, 0.5), (0.85, 0.78), (0.5, 0.95), (0.0, 1.0)],
    },
    Generic {
        kind: "climber",
        name: "Generic Climber",
        size: (3_000.0, 1_200.0),
        trunk: None,
        canopy: &[(0.0, 0.0), (0.9, 0.0), (1.0, 0.1), (1.0, 0.8), (0.7, 0.95), (0.0, 1.0)],
    },
    Generic {
        kind: "perennial",
        name: "Generic Perennial",
        size: (700.0, 600.0),
        trunk: None,
        canopy: &[(0.0, 0.0), (0.5, 0.0), (0.9, 0.25), (1.0, 0.5), (0.8, 0.82), (0.45, 0.97), (0.0, 1.0)],
    },
    Generic {
        kind: "grass",
        name: "Generic Grass",
        size: (900.0, 700.0),
        trunk: None,
        canopy: &[(0.0, 0.0), (0.2, 0.0), (0.6, 0.4), (1.0, 0.85), (0.85, 1.0), (0.4, 0.92), (0.0, 0.85)],
    },
    Generic {
        kind: "groundcover",
        name: "Generic Groundcover",
        size: (200.0, 900.0),
        trunk: None,
        canopy: &[(0.0, 0.0), (1.0, 0.0), (1.0, 0.5), (0.85, 0.85), (0.5, 1.0), (0.0, 1.0)],
    },
    Generic {
        kind: "succulent",
        name: "Generic Succulent",
        size: (500.0, 600.0),
        trunk: None,
        canopy: &[(0.0, 0.0), (0.45, 0.0), (0.9, 0.3), (1.0, 0.55), (0.7, 0.85), (0.3, 1.0), (0.0, 0.95)],
    },
    Generic {
        kind: "vegetable",
        name: "Generic Vegetable",
        size: (500.0, 500.0),
        trunk: None,
        canopy: &[(0.0, 0.0), (0.7, 0.0), (1.0, 0.3), (1.0, 0.6), (0.75, 0.9), (0.35, 1.0), (0.0, 1.0)],
    },
];

/// The generic family of kind `kind`.
pub fn generic(kind: &str) -> Option<&'static Generic> {
    GENERIC.iter().find(|g| g.kind == kind)
}

/// The kind of generic family a plant of habit `habit` ([`super::HABITS`]) is placed with: its own where there is one,
/// a shrub for a dwarf shrub, a perennial for what dies back or is as low (bulbs, annuals, herbs, ferns, water plants).
pub fn kind_of(habit: &str) -> &'static str {
    match habit {
        "shrub_dwarf" => "shrub",
        "bulb" | "annual" | "herb" | "fern" | "aquatic" => "perennial",
        h => generic(h).map_or("perennial", |g| g.kind),
    }
}

/// The generic families as a new project has them, named in `language`: (name, the family as a file writes it).
pub fn library(language: Language) -> Vec<(String, Value)> {
    GENERIC.iter().map(|g| (language.word(g.name).to_string(), definition(g, language))).collect()
}

/// The generic family of kind `kind`, named in `language`: what `plant` loads into a project that has none.
pub fn family(kind: &str, language: Language) -> Option<(String, Family)> {
    let g = generic(kind)?;
    let f = serde_json::from_value(definition(g, language)).ok()?;
    Some((language.word(g.name).to_string(), f))
}

fn definition(g: &Generic, language: Language) -> Value {
    let w = |s: &str| language.word(s).to_string();
    let share = |of: &str, x: f64| -> Value { if x == 0.0 { json!(0) } else { json!(format!("{of} * {x}")) } };
    let profile: Vec<Value> = g.canopy.iter().map(|(r, z)| json!([share(SPREAD, r / 2.0), share(HEIGHT, *z)])).collect();
    // Plans draw its symbol in its place, so its forms stay out of them.
    let hidden = json!({"plan": false});
    let mut forms = vec![json!({
        "plane": "xz", "profile": profile, "axis": [[0, 0], [0, 1]], "to": 360, "material": FOLIAGE, "visibility": hidden
    })];
    if let Some((top, radius)) = g.trunk {
        forms.push(json!({
            "circle": {"centre": [0, 0], "radius": share(HEIGHT, radius)},
            "from": 0, "to": share(HEIGHT, top), "material": BARK, "visibility": hidden
        }));
    }
    json!({
        "category": "planting",
        "kind": g.kind,
        "parameters": [
            {"name": HEIGHT, "value": g.size.0},
            {"name": SPREAD, "value": g.size.1},
            {"name": AGE, "kind": "number", "instance": true, "value": 0},
            {"name": PLANTED_HEIGHT, "instance": true, "value": 0},
            {"name": PLAN_SYMBOL, "kind": "text", "value": PLAN_SYMBOLS[0]},
            {"name": FOLIAGE, "kind": "material", "value": w(FOLIAGE)},
            {"name": BARK, "kind": "material", "value": w(BARK)}
        ],
        "types": {w("Default"): {}},
        "forms": forms
    })
}

/// The family of the project that is the generic one of kind `kind`, by name.
pub fn matching<'a>(m: &'a Model, kind: &str) -> Option<&'a str> {
    m.families.iter().find(|(_, f)| f.category == Category::Planting && f.kind.as_deref() == Some(kind)).map(|(n, _)| n.as_str())
}

/// Whether family `f`'s plants are sized by their plant and their age: a planting family whose `Height` and `Spread` are
/// lengths no formula works out. The generic ones are; one of the user's own that names its parameters so is too.
pub fn grows(f: &Family) -> bool {
    let plain = |name: &str| f.parameters.iter().any(|p| p.name == name && p.kind == crate::family::Kind::Length && p.formula.is_none());
    f.category == Category::Planting && plain(HEIGHT) && plain(SPREAD)
}

/// How big a placed plant is shown, and from what.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shown {
    pub height: f64,
    pub spread: f64,
    pub by: By,
    /// Its mature height and spread, mm.
    pub mature: (f64, f64),
    /// Its age, years, and the height it is planted at, mm, where it says them.
    pub age: Option<f64>,
    pub planted_height: Option<f64>,
    /// The years it takes to mature, and whether they are an estimate from its growth rate ([`growth::years`]) because
    /// its plant does not say them.
    pub years: Option<f64>,
    pub years_estimated: bool,
}

/// A number parameter `name` of `c` as its family resolves it: the component's, its type's, the family's own.
fn number(f: &Family, c: &Component, name: &str) -> Option<f64> {
    let p = f.parameters.iter().find(|p| p.name == name)?;
    let typed = || f.types.get(&c.type_name).and_then(|t| t.get(name));
    let own = if p.instance { c.params.get(name) } else { None };
    own.or_else(typed).or(Some(&p.value)).and_then(Value::as_f64).filter(|x| x.is_finite())
}

/// The mature height and spread of type `ty` of family `f`, mm, with the years its plant takes to reach them and how
/// fast it grows: the middle of its plant's ranges (the entry it is linked to, or the values typed for it), and where
/// its plant gives none, the type's own `Height` and `Spread`; a spread its plant doesn't give keeps the proportion the
/// type's own has.
pub fn mature<'a>(m: &'a Model, f: &'a Family, ty: &str) -> ((f64, f64), Option<f64>, Option<String>) {
    let own = |name: &str| {
        let default = f.parameters.iter().find(|p| p.name == name).map(|p| &p.value);
        f.types.get(ty).and_then(|t| t.get(name)).or(default).and_then(Value::as_f64).filter(|x| x.is_finite() && *x > 0.0).unwrap_or(1.0)
    };
    let (height, spread) = (own(HEIGHT), own(SPREAD));
    let middle = |r: [f64; 2]| Some((r[0] + r[1]) / 2.0).filter(|x| x.is_finite() && *x > 0.0);
    let of = f.plants.get(ty);
    let (h, s, years, rate) = match of.and_then(|t| t.plant).and_then(|g| m.plant(g)) {
        Some((e, _)) => (middle(e.mature_height), e.mature_spread.and_then(middle), e.years_to_mature, e.growth_rate.clone()),
        None => match of.map(|t| &t.own) {
            Some(o) => (o.mature_height.and_then(middle), o.mature_spread.and_then(middle), o.years_to_mature, o.growth_rate.clone()),
            None => (None, None, None, None),
        },
    };
    let h = h.unwrap_or(height);
    ((h, s.unwrap_or(h * spread / height)), years, rate)
}

/// How big component `c` of family `f` is shown; none where its family's plants are not sized this way ([`grows`]).
pub fn shown(m: &Model, f: &Family, c: &Component) -> Option<Shown> {
    if !grows(f) {
        return None;
    }
    let (mature, said, rate) = mature(m, f, &c.type_name);
    let said = said.filter(|y| y.is_finite() && *y > 0.0);
    let years = said.or_else(|| growth::years(mature.0, rate.as_deref()));
    let age = number(f, c, AGE).filter(|a| *a > 0.0);
    let planted_height = number(f, c, PLANTED_HEIGHT).filter(|h| *h > 0.0);
    let Grown { height, spread, by } = growth::grown(mature, years, rate.as_deref(), age, planted_height);
    Some(Shown { height, spread, by, mature, age, planted_height, years, years_estimated: said.is_none() && years.is_some() })
}

/// A shown size as its shape is built: in steps, finer for a small plant, so plants of nearly one size share one shape
/// (25 mm under a metre, 100 mm under five, 250 mm over).
pub fn bucket(x: f64) -> f64 {
    let step = if x < 1_000.0 {
        25.0
    } else if x < 5_000.0 {
        100.0
    } else {
        250.0
    };
    ((x / step).round() * step).max(step)
}

/// What component `c`'s family is given over its own values: its shown height and spread, in steps.
pub fn seeds(m: &Model, f: &Family, c: &Component) -> Option<BTreeMap<String, Val>> {
    let s = shown(m, f, c)?;
    Some(BTreeMap::from([(HEIGHT.to_string(), Val::Number(bucket(s.height))), (SPREAD.to_string(), Val::Number(bucket(s.spread)))]))
}

/// The `Plan Symbol` of type `ty` of family `f`: none where it says none or leaves it to the detail level.
pub fn plan_symbol<'a>(f: &'a Family, ty: &str) -> Option<&'a str> {
    let default = f.parameters.iter().find(|p| p.name == PLAN_SYMBOL).map(|p| &p.value);
    let said = f.types.get(ty).and_then(|t| t.get(PLAN_SYMBOL)).or(default).and_then(Value::as_str)?;
    PLAN_SYMBOLS[1..].iter().find(|s| s.eq_ignore_ascii_case(said)).copied()
}

/// What the model's rules ask of a placed plant `c` of family `f` (`who`, as an error names it): an age and a planted
/// height from nothing, which is not said, to more than any plant's.
pub fn check_component(who: &str, f: &Family, c: &Component) -> Result<(), String> {
    if f.category != Category::Planting {
        return Ok(());
    }
    for (name, most, unit) in [(AGE, growth::MAX_AGE, "years"), (PLANTED_HEIGHT, crate::model::MAX_COORD, "mm")] {
        if !f.parameters.iter().any(|p| p.name == name) {
            continue;
        }
        if let Some(v) = c.params.get(name) {
            let ok = v.as_f64().is_some_and(|x| x.is_finite() && (0.0..=most).contains(&x));
            if !ok {
                return Err(format!("{who}: `{name}` is from 0 (not said) to {most} {unit}, not {v}"));
            }
        }
    }
    Ok(())
}

/// What the model's rules ask of the generic families' types: a `Plan Symbol` is one of [`PLAN_SYMBOLS`].
pub fn check(m: &Model) -> Result<(), String> {
    for (name, f) in m.families.iter().filter(|(_, f)| f.category == Category::Planting) {
        if !f.parameters.iter().any(|p| p.name == PLAN_SYMBOL) {
            continue;
        }
        let default = f.parameters.iter().find(|p| p.name == PLAN_SYMBOL).map(|p| &p.value);
        let said = f.types.iter().filter_map(|(ty, t)| t.get(PLAN_SYMBOL).map(|v| (Some(ty), v))).chain(default.map(|v| (None, v)));
        for (ty, v) in said {
            let ok = v.as_str().is_some_and(|s| s.is_empty() || PLAN_SYMBOLS.iter().any(|p| p.eq_ignore_ascii_case(s)));
            if !ok {
                let of = ty.map_or_else(|| format!("family `{name}`"), |ty| format!("type `{name}: {ty}`"));
                return Err(format!("{of}: `{PLAN_SYMBOL}` is one of {}, not {v}", PLAN_SYMBOLS.join(", ")));
            }
        }
    }
    Ok(())
}
