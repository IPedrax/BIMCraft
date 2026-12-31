//! The plant family ([planting](../../../../docs/areas/planting.md#the-plant-family)): one family, made in code, which
//! any plant of a database is placed with, its types Generic Tree and Generic Shrub and those made for plants. A type
//! says how its plants look: its 3D model (`Model`), one of [`MODELS`], a canopy turned about a trunk; its `Plan Symbol`, one of
//! [`super::symbol::SYMBOLS`], drawn in code; and the line style it is drawn in (`Plan Line Style`).
//!
//! The family holds every model's forms, each shown only when its type picks it (`Model Index`, which the family is
//! given and nobody types). Their profiles are a few points of `Height` and `Spread`, which are not kept: each placed
//! plant's are worked out ([`shown`]) from its plant's mature size and its own `Age` or `Planted Height`
//! ([`super::growth`]), and given to the family's formulas ([`seeds`]) in steps ([`bucket`]), so a thousand trees of
//! one type and a few ages share a few shapes. A planting family of the user's own with `Height` and `Spread` grows the
//! same way; one with a `Model` and a `Plan Symbol` is drawn the same way. Plans leave the forms out and draw the
//! symbol.

use std::collections::BTreeMap;

use serde_json::{Value, json};

use crate::family::{Category, Family, Val};
use crate::language::Language;
use crate::model::{Component, Model};
use crate::plants::growth::{self, By, Grown};
use crate::plants::symbol;

/// The family's name, and its two types.
pub const FAMILY: &str = "Plant";
pub const TREE: &str = "Generic Tree";
pub const SHRUB: &str = "Generic Shrub";
/// The family parameters a plant's shown size is given to, mm: read by its forms' formulas, never typed.
pub const HEIGHT: &str = "Height";
pub const SPREAD: &str = "Spread";
/// A placed plant's age, years: 0, it is not said.
pub const AGE: &str = "Age";
/// The height a placed plant is planted at, mm, over its age: 0, it is not said.
pub const PLANTED_HEIGHT: &str = "Planted Height";
/// A type's look: its 3D model (one of [`MODELS`] by name), its plan symbol (one of [`symbol::SYMBOLS`]) and the line
/// style its symbol is drawn in (none, the category's lines).
pub const MODEL: &str = "Model";
pub const PLAN_SYMBOL: &str = "Plan Symbol";
pub const PLAN_LINE_STYLE: &str = "Plan Line Style";
/// Which of [`MODELS`] the forms show, counting from 1: given to the family from its type's `Model`, never typed.
pub const MODEL_INDEX: &str = "Model Index";
/// The material parameters of the canopy and of the trunk.
pub const FOLIAGE: &str = "Foliage";
pub const BARK: &str = "Bark";

/// The colours the starter foliage and bark materials have, and the greens a plant whose entry gives no foliage colour
/// is drawn in, by how it keeps its leaves: drawing choices, no standard's.
pub const FOLIAGE_COLOR: [u8; 3] = [92, 132, 74];
pub const BARK_COLOR: [u8; 3] = [112, 92, 72];
pub const EVERGREEN_COLOR: [u8; 3] = [56, 98, 62];
pub const DECIDUOUS_COLOR: [u8; 3] = [108, 146, 76];

/// The chords a turn a plant's canopy and trunk have in a 3D view at Coarse and at Medium detail, where Fine has them all
/// ([`crate::family::SEGMENTS`]): a drawing's choice, so a view of thousands of trees may be light.
pub const LIGHTER: [usize; 2] = [8, 16];

/// One 3D model: the habit it draws, its name, the height and spread a type of it has (mm, a plant of no database),
/// where its trunk stops and how thick it is (shares of its height; none, it has no trunk), its canopy's profile from
/// its foot up its outside to its top (each point its share of half the spread out and of the height up), and the plan
/// symbol a type of it starts with.
pub struct Shape {
    pub kind: &'static str,
    pub name: &'static str,
    pub size: (f64, f64),
    pub trunk: Option<(f64, f64)>,
    pub canopy: &'static [(f64, f64)],
    pub symbol: &'static str,
}

pub const MODELS: [Shape; 14] = [
    Shape {
        kind: "tree_round",
        name: "Round Tree",
        size: (10_000.0, 8_000.0),
        trunk: Some((0.36, 0.02)),
        canopy: &[(0.0, 0.32), (0.5, 0.365), (0.87, 0.49), (1.0, 0.66), (0.87, 0.83), (0.5, 0.955), (0.0, 1.0)],
        symbol: "Branches",
    },
    Shape {
        kind: "tree_oval",
        name: "Oval Tree",
        size: (12_000.0, 7_000.0),
        trunk: Some((0.24, 0.02)),
        canopy: &[(0.0, 0.2), (0.55, 0.26), (0.92, 0.42), (1.0, 0.55), (0.85, 0.78), (0.5, 0.94), (0.0, 1.0)],
        symbol: "Cloud",
    },
    Shape {
        kind: "tree_conical",
        name: "Conical Tree",
        size: (15_000.0, 6_000.0),
        trunk: Some((0.13, 0.015)),
        canopy: &[(0.0, 0.1), (0.9, 0.12), (1.0, 0.16), (0.55, 0.55), (0.2, 0.86), (0.0, 1.0)],
        symbol: "Conifer",
    },
    Shape {
        kind: "tree_columnar",
        name: "Columnar Tree",
        size: (12_000.0, 3_000.0),
        trunk: Some((0.1, 0.012)),
        canopy: &[(0.0, 0.08), (0.8, 0.1), (1.0, 0.2), (1.0, 0.75), (0.75, 0.92), (0.35, 0.99), (0.0, 1.0)],
        symbol: "Conifer",
    },
    Shape {
        kind: "tree_weeping",
        name: "Weeping Tree",
        size: (9_000.0, 8_000.0),
        trunk: Some((0.6, 0.022)),
        canopy: &[(0.0, 0.55), (0.75, 0.45), (0.85, 0.22), (1.0, 0.3), (1.0, 0.6), (0.8, 0.85), (0.45, 0.97), (0.0, 1.0)],
        symbol: "Starburst",
    },
    Shape {
        kind: "tree_spreading",
        name: "Spreading Tree",
        size: (9_000.0, 12_000.0),
        trunk: Some((0.54, 0.025)),
        canopy: &[(0.0, 0.5), (0.35, 0.52), (0.85, 0.6), (1.0, 0.74), (0.9, 0.88), (0.55, 0.97), (0.0, 1.0)],
        symbol: "Branches",
    },
    Shape {
        kind: "palm",
        name: "Palm",
        size: (10_000.0, 5_000.0),
        trunk: Some((0.84, 0.015)),
        canopy: &[(0.0, 0.8), (0.35, 0.84), (0.9, 0.76), (1.0, 0.8), (0.6, 0.94), (0.2, 1.0), (0.0, 1.0)],
        symbol: "Palm",
    },
    Shape {
        kind: "shrub",
        name: "Shrub",
        size: (1_800.0, 1_800.0),
        trunk: None,
        canopy: &[(0.0, 0.0), (0.45, 0.0), (0.9, 0.22), (1.0, 0.5), (0.85, 0.78), (0.5, 0.95), (0.0, 1.0)],
        symbol: "Shrub Mass",
    },
    Shape {
        kind: "climber",
        name: "Climber",
        size: (3_000.0, 1_200.0),
        trunk: None,
        canopy: &[(0.0, 0.0), (0.9, 0.0), (1.0, 0.1), (1.0, 0.8), (0.7, 0.95), (0.0, 1.0)],
        symbol: "Leaves",
    },
    Shape {
        kind: "perennial",
        name: "Perennial",
        size: (700.0, 600.0),
        trunk: None,
        canopy: &[(0.0, 0.0), (0.5, 0.0), (0.9, 0.25), (1.0, 0.5), (0.8, 0.82), (0.45, 0.97), (0.0, 1.0)],
        symbol: "Rosette",
    },
    Shape {
        kind: "grass",
        name: "Grass",
        size: (900.0, 700.0),
        trunk: None,
        canopy: &[(0.0, 0.0), (0.2, 0.0), (0.6, 0.4), (1.0, 0.85), (0.85, 1.0), (0.4, 0.92), (0.0, 0.85)],
        symbol: "Tuft",
    },
    Shape {
        kind: "groundcover",
        name: "Groundcover",
        size: (200.0, 900.0),
        trunk: None,
        canopy: &[(0.0, 0.0), (1.0, 0.0), (1.0, 0.5), (0.85, 0.85), (0.5, 1.0), (0.0, 1.0)],
        symbol: "Stipple",
    },
    Shape {
        kind: "succulent",
        name: "Succulent",
        size: (500.0, 600.0),
        trunk: None,
        canopy: &[(0.0, 0.0), (0.45, 0.0), (0.9, 0.3), (1.0, 0.55), (0.7, 0.85), (0.3, 1.0), (0.0, 0.95)],
        symbol: "Rosette",
    },
    Shape {
        kind: "vegetable",
        name: "Vegetable",
        size: (500.0, 500.0),
        trunk: None,
        canopy: &[(0.0, 0.0), (0.7, 0.0), (1.0, 0.3), (1.0, 0.6), (0.75, 0.9), (0.35, 1.0), (0.0, 1.0)],
        symbol: "Leaves",
    },
];

/// The 3D model `name` names (its name, whatever its case, or the habit it draws), with its place in [`MODELS`].
pub fn model(name: &str) -> Option<(usize, &'static Shape)> {
    let name = name.trim();
    MODELS.iter().enumerate().find(|(_, g)| g.name.eq_ignore_ascii_case(name) || g.kind == name)
}

/// The 3D model a plant of habit `habit` ([`super::HABITS`]) is drawn with: its own where there is one, a shrub for a
/// dwarf shrub, a perennial for what dies back or is as low (bulbs, annuals, herbs, ferns, water plants).
pub fn model_of(habit: &str) -> &'static Shape {
    let kind = match habit {
        "shrub_dwarf" => "shrub",
        "bulb" | "annual" | "herb" | "fern" | "aquatic" => "perennial",
        h => h,
    };
    model(kind).map_or(&MODELS[9], |(_, g)| g)
}

/// The plant family as a new project has it, named in `language`: (name, the family as a file writes it).
pub fn library(language: Language) -> Vec<(String, Value)> {
    vec![(language.word(FAMILY).to_string(), definition(language))]
}

/// The plant family, named in `language`: what `plant` loads into a project that has none.
pub fn family(language: Language) -> Option<(String, Family)> {
    let f = serde_json::from_value(definition(language)).ok()?;
    Some((language.word(FAMILY).to_string(), f))
}

/// A type's values for 3D model `g`: its model, its symbol and its size.
pub fn type_values(g: &Shape) -> serde_json::Map<String, Value> {
    let mut out = serde_json::Map::new();
    out.insert(MODEL.into(), json!(g.name));
    out.insert(PLAN_SYMBOL.into(), json!(g.symbol));
    out.insert(HEIGHT.into(), json!(g.size.0));
    out.insert(SPREAD.into(), json!(g.size.1));
    out
}

fn definition(language: Language) -> Value {
    let w = |s: &str| language.word(s).to_string();
    let share = |of: &str, x: f64| -> Value { if x == 0.0 { json!(0) } else { json!(format!("{of} * {x}")) } };
    // Plans draw its symbol in its place, so its forms stay out of them.
    let hidden = json!({"plan": false});
    let mut forms = Vec::new();
    for (i, g) in MODELS.iter().enumerate() {
        let shown = format!("{MODEL_INDEX} = {}", i + 1);
        let profile: Vec<Value> = g.canopy.iter().map(|(r, z)| json!([share(SPREAD, r / 2.0), share(HEIGHT, *z)])).collect();
        forms.push(json!({
            "plane": "xz", "profile": profile, "axis": [[0, 0], [0, 1]], "to": 360, "material": FOLIAGE, "visibility": hidden,
            "visible": shown
        }));
        if let Some((top, radius)) = g.trunk {
            forms.push(json!({
                "circle": {"centre": [0, 0], "radius": share(HEIGHT, radius)},
                "from": 0, "to": share(HEIGHT, top), "material": BARK, "visibility": hidden, "visible": shown
            }));
        }
    }
    let (tree, shrub) = (model("tree_round").map(|(_, g)| type_values(g)), model("shrub").map(|(_, g)| type_values(g)));
    json!({
        "category": "planting",
        "parameters": [
            {"name": HEIGHT, "value": MODELS[0].size.0},
            {"name": SPREAD, "value": MODELS[0].size.1},
            {"name": AGE, "kind": "number", "instance": true, "value": 0},
            {"name": PLANTED_HEIGHT, "instance": true, "value": 0},
            {"name": MODEL, "kind": "text", "value": MODELS[0].name},
            {"name": PLAN_SYMBOL, "kind": "text", "value": MODELS[0].symbol},
            {"name": PLAN_LINE_STYLE, "kind": "text", "value": ""},
            {"name": MODEL_INDEX, "kind": "integer", "instance": true, "value": 1},
            {"name": FOLIAGE, "kind": "material", "value": w(FOLIAGE)},
            {"name": BARK, "kind": "material", "value": w(BARK)}
        ],
        "types": {w(TREE): tree, w(SHRUB): shrub},
        "forms": forms
    })
}

/// Whether family `f` is drawn as the plant family is: a planting family whose types say a `Model` and a `Plan
/// Symbol`.
pub fn draws(f: &Family) -> bool {
    let has = |name: &str| f.parameters.iter().any(|p| p.name == name);
    f.category == Category::Planting && has(MODEL) && has(PLAN_SYMBOL)
}

/// Whether parameter `name` is one of the words that choose how a plant is drawn, none of what is bought or planted.
pub fn own_word(name: &str) -> bool {
    [MODEL, PLAN_SYMBOL, PLAN_LINE_STYLE].contains(&name)
}

/// The project's plant family, by name: the first that is drawn as the plant family is ([`draws`]).
pub fn plant_family(m: &Model) -> Option<&str> {
    m.families.iter().find(|(_, f)| draws(f)).map(|(n, _)| n.as_str())
}

/// A text parameter `name` of type `ty` of family `f`: the type's, else the family's own.
fn text<'a>(f: &'a Family, ty: &str, name: &str) -> Option<&'a str> {
    let default = f.parameters.iter().find(|p| p.name == name).map(|p| &p.value);
    f.types.get(ty).and_then(|t| t.get(name)).or(default).and_then(Value::as_str)
}

/// The 3D model of type `ty` of family `f`, with its place in [`MODELS`]: none where its family is not drawn as the
/// plant family is.
pub fn model_said(f: &Family, ty: &str) -> Option<(usize, &'static Shape)> {
    draws(f).then(|| text(f, ty, MODEL).and_then(model)).flatten()
}

/// The plan symbol of type `ty` of family `f`, one of [`symbol::SYMBOLS`]: a circle where it names none of them.
pub fn plan_symbol(f: &Family, ty: &str) -> &'static str {
    text(f, ty, PLAN_SYMBOL).and_then(symbol::named).unwrap_or(symbol::SYMBOLS[0])
}

/// The line style type `ty` of family `f` draws its plan symbol in; none, the category's lines.
pub fn line_style<'a>(f: &'a Family, ty: &str) -> Option<&'a str> {
    text(f, ty, PLAN_LINE_STYLE).map(str::trim).filter(|s| !s.is_empty())
}

/// The material of the foliage of type `ty` of planting family `f`: what its canopy is made of.
pub fn foliage<'a>(f: &'a Family, ty: &str) -> Option<&'a str> {
    if f.category == Category::Planting { text(f, ty, FOLIAGE).map(str::trim).filter(|n| !n.is_empty()) } else { None }
}

/// The material of the bark of type `ty` of planting family `f`.
pub fn bark<'a>(f: &'a Family, ty: &str) -> Option<&'a str> {
    if f.category == Category::Planting { text(f, ty, BARK).map(str::trim).filter(|n| !n.is_empty()) } else { None }
}

/// Whether family `f`'s plants are sized by their plant and their age: a planting family whose `Height` and `Spread` are
/// lengths no formula works out. The plant family's are; one of the user's own that names its parameters so is too.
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
pub(crate) fn number(f: &Family, c: &Component, name: &str) -> Option<f64> {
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
        // Linked: its entry's, and what the type typed where its entry gives none.
        Some((e, _)) => {
            let own = of.map(|t| &t.own);
            (
                e.mature_height.or(own.and_then(|o| o.mature_height)).and_then(middle),
                e.mature_spread.or(own.and_then(|o| o.mature_spread)).and_then(middle),
                e.years_to_mature.or(own.and_then(|o| o.years_to_mature)),
                e.growth_rate.clone().or(own.and_then(|o| o.growth_rate.clone())),
            )
        }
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
    let mut out =
        BTreeMap::from([(HEIGHT.to_string(), Val::Number(bucket(s.height))), (SPREAD.to_string(), Val::Number(bucket(s.spread)))]);
    // Which model its forms show: its type's.
    if f.parameters.iter().any(|p| p.name == MODEL_INDEX) {
        let i = model_said(f, &c.type_name).map_or(0, |(i, _)| i);
        out.insert(MODEL_INDEX.to_string(), Val::Number((i + 1) as f64));
    }
    Some(out)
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

/// What the model's rules ask of a plant family's types: a `Model` one of [`MODELS`] and a `Plan Symbol` one of
/// [`symbol::SYMBOLS`]. A `Plan Line Style` the project has no longer is drawn in the category's lines, and said so.
pub fn check(m: &Model) -> Result<(), String> {
    for (name, f) in m.families.iter().filter(|(_, f)| draws(f)) {
        let said = |key: &'static str| {
            let default = f.parameters.iter().find(|p| p.name == key).map(|p| (None, &p.value));
            f.types.iter().filter_map(move |(ty, t)| t.get(key).map(|v| (Some(ty), v))).chain(default)
        };
        let of = |ty: Option<&String>| ty.map_or_else(|| format!("family `{name}`"), |ty| format!("type `{name}: {ty}`"));
        for (ty, v) in said(MODEL) {
            if v.as_str().and_then(model).is_none() {
                let names: Vec<&str> = MODELS.iter().map(|g| g.name).collect();
                return Err(format!("{}: `{MODEL}` is one of {}, not {v}", of(ty), names.join(", ")));
            }
        }
        for (ty, v) in said(PLAN_SYMBOL) {
            if v.as_str().and_then(symbol::named).is_none() {
                return Err(format!("{}: `{PLAN_SYMBOL}` is one of {}, not {v}", of(ty), symbol::SYMBOLS.join(", ")));
            }
        }
    }
    Ok(())
}
