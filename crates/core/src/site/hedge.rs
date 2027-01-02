//! Hedges ([the site](../../../../docs/areas/site.md#hedge)): a line drawn in a level's plan, planted in rows. As a planting
//! area's, a hedge's plants are not kept: where each stands is worked out from its line, its spacing and its rows, so its
//! line is redrawn and its plant, its spacing and the rest are changed as any element's, and the plants follow.
//! `hedge {id, bake: true}` makes them components when each is to be edited by itself.

use std::sync::Arc;

use serde_json::{Value, json};

use crate::commands::{absent, bad, flag, hundredth, level_param, num, only, optional_flag, points, string};
use crate::engine::Session;
use crate::family::Category;
use crate::geom::P2;
use crate::model::{Element, Hedge, HedgeTurn, MAX_COORD, MAX_POINTS, Model, PlantShare, TOL};
use crate::plants::generic;
use crate::site::ground::{Ground, toposolid_opt};
use crate::site::planting::{Bed, Place, one, said};
use crate::site::scatter::{MAX_DENSITY, MAX_ROWS, MAX_SCATTER, MIN_DENSITY, MIN_SPACING, Rng, line};

/// The places of a hedge along `path`, `rows` of them, each with the way the line runs there, degrees from +x: rows a
/// `spacing` apart, the middle of them on the line; every other one half a place on when `stagger`. One more than a hedge
/// holds is enough to say it holds too many.
pub fn rows(path: &[P2], spacing: f64, rows: u64, stagger: bool) -> Vec<(P2, f64)> {
    let mut places: Vec<(P2, f64)> = Vec::new();
    // A line that comes back to where it began has one plant there, not two.
    let closed = path.len() > 3 && path.first().zip(path.last()).is_some_and(|(a, b)| a.dist(*b) <= TOL);
    for row in 0..rows {
        let aside = (row as f64 - (rows.max(1) - 1) as f64 / 2.0) * spacing;
        let start = if stagger && row % 2 == 1 { spacing / 2.0 } else { 0.0 };
        let mut along = line(path, spacing, start);
        if closed && along.len() > 1 && along.first().zip(along.last()).is_some_and(|(a, b)| a.0.dist(b.0) < spacing / 2.0) {
            along.pop();
        }
        for (q, way) in along {
            let (sin, cos) = way.to_radians().sin_cos();
            places.push((P2(q.0 - sin * aside, q.1 + cos * aside), way));
            if places.len() > MAX_SCATTER {
                return places;
            }
        }
    }
    places
}

/// What hedge `h` is planted with, as a planting area's mix of one.
pub fn share(h: &Hedge) -> PlantShare {
    PlantShare { family: h.family.clone(), type_name: h.type_name.clone(), share: 100.0, age: h.age, planted_height: h.planted_height }
}

/// Hedge `h` as what is planted: its plants' places, each turned as it says.
pub fn bed(h: &Hedge) -> Bed {
    let mut rng = Rng::new(h.seed);
    let places = rows(&h.line, h.spacing, h.rows, h.stagger)
        .into_iter()
        .map(|(at, way)| Place {
            at,
            of: 0,
            angle: match h.rotate {
                HedgeTurn::None => 0.0,
                HedgeTurn::Random => (rng.unit() * 3600.0).floor() / 10.0,
                HedgeTurn::Along => hundredth(way),
            },
        })
        .collect();
    Bed { name: h.name.clone(), level: h.level, host: h.host, offset: h.offset, mix: vec![share(h)], places: Arc::new(places) }
}

/// How long `h`'s line is, mm.
pub fn length(h: &Hedge) -> f64 {
    h.line.windows(2).map(|w| w[0].dist(w[1])).sum()
}

/// What the model's rules ask of hedge `h` (`who`, as an error names it).
pub fn check(m: &Model, who: &str, h: &Hedge) -> Result<(), String> {
    if !(2..=MAX_POINTS).contains(&h.line.len()) || length(h) <= TOL {
        return Err(format!("{who}: its `line` is 2 to {MAX_POINTS} points, apart from each other"));
    }
    if h.line.iter().any(|q| !(q.0.is_finite() && q.1.is_finite() && q.0.abs() <= MAX_COORD && q.1.abs() <= MAX_COORD)) {
        return Err(format!("{who}: a point of its `line` is not finite or reaches past {MAX_COORD} mm"));
    }
    if !(h.spacing.is_finite() && (MIN_SPACING..=MAX_COORD).contains(&h.spacing)) {
        return Err(format!("{who}: its `spacing` is mm between two plants, {MIN_SPACING} at least, not {}", h.spacing));
    }
    if !(1..=MAX_ROWS).contains(&h.rows) {
        return Err(format!("{who}: its `rows` is 1 to {MAX_ROWS}, not {}", h.rows));
    }
    if !(h.offset.is_finite() && h.offset.abs() <= MAX_COORD) {
        return Err(format!("{who}: its offset is mm over its ground or its level"));
    }
    let f = m.families.get(&h.family).ok_or_else(|| format!("{who}: family `{}` doesn't exist", h.family))?;
    if f.category != Category::Planting {
        return Err(format!("{who}: family `{}` is no planting family", h.family));
    }
    if !f.types.contains_key(&h.type_name) {
        return Err(format!("{who}: family `{}` has no type `{}`", h.family, h.type_name));
    }
    for (key, v) in [("age", h.age), ("planted height", h.planted_height)] {
        if v.is_some_and(|v| !(v.is_finite() && v >= 0.0)) {
            return Err(format!("{who}: its {key} is a number from 0"));
        }
    }
    generic::check_component(&format!("{who}: `{}: {}`", h.family, h.type_name), f, &one(m, h.level, &share(h)))?;
    if let Some(g) = h.host
        && !matches!(m.elements.id(g).and_then(|id| m.elements.get(id)), Some(Element::Toposolid(_)))
    {
        return Err(format!("{who}: its host is a toposolid, and element {} is none", m.shown(g)));
    }
    if rows(&h.line, h.spacing, h.rows, h.stagger).len() > MAX_SCATTER {
        return Err(format!("{who} would hold more than the {MAX_SCATTER} plants a hedge holds: space them wider, or draw it in parts"));
    }
    Ok(())
}

/// What a command tells of hedge `h`: how long it is and how many plants it holds.
pub fn told(m: &Model, h: &Hedge, extra: &mut serde_json::Map<String, Value>) {
    extra.insert("length".into(), json!(hundredth(length(h))));
    extra.insert("count".into(), json!(bed(h).places.len()));
    if let Some(id) = h.host.and_then(|g| m.elements.id(g)) {
        extra.insert("host_element".into(), json!(m.guid(id)));
    }
}

/// `plant`: a planting family's name, or {family, type?}, its first type where none is said.
pub(crate) fn plant(c: &str, m: &Model, v: &Value) -> Result<(String, String), String> {
    let (family, ty) = match v {
        Value::String(f) => (Some(f.as_str()), None),
        Value::Object(o) => {
            if let Some(other) = o.keys().find(|k| !["family", "type"].contains(&k.as_str())) {
                return Err(bad(c, format!("`plant`: `{other}` isn't one of family, type")));
            }
            (o.get("family").and_then(Value::as_str), o.get("type").filter(|t| !t.is_null()))
        }
        _ => (None, None),
    };
    let family = family.ok_or_else(|| bad(c, "give `plant`: a family's name, or {family, type}"))?;
    let f = m.families.get(family).ok_or_else(|| bad(c, format!("no family `{family}`; `plant` makes a plant's type ready to place")))?;
    let ty = match ty {
        Some(Value::String(t)) if f.types.contains_key(t) => t.clone(),
        Some(t) => return Err(bad(c, format!("family `{family}` has no type {t}"))),
        None => f.types.keys().next().cloned().ok_or_else(|| bad(c, format!("family `{family}` has no type")))?,
    };
    Ok((family.to_string(), ty))
}

/// Whether what `p` asks for is a hedge of things that are no plants (a road's lamps), which are single components.
fn of_things(m: &Model, p: &Value) -> bool {
    let family = match p.get("plant") {
        Some(Value::String(f)) => Some(f.as_str()),
        Some(v) => v.get("family").and_then(Value::as_str),
        None => None,
    };
    absent(p.get("id")) && family.and_then(|f| m.families.get(f)).is_some_and(|f| f.category != Category::Planting)
}

/// The `hedge` command.
pub fn hedge(s: &mut Session, p: &Value) -> Result<Value, String> {
    let c = "hedge";
    let keys = [
        "id",
        "name",
        "line",
        "plant",
        "spacing",
        "density",
        "rows",
        "stagger",
        "seed",
        "rotate",
        "host",
        "level",
        "offset",
        "ground",
        "age",
        "planted_height",
        "bake",
        "places",
    ];
    only(c, p, &keys)?;
    let m = &s.model;
    if of_things(m, p) {
        return crate::site::scatter::row(s, p);
    }
    let existing = match p.get("id") {
        Some(v) if !v.is_null() => {
            let id = crate::commands::element_id(c, m, v)?;
            match m.elements.get(id) {
                Some(Element::Hedge(h)) => Some((id, h.clone())),
                _ => return Err(bad(c, format!("element {id} is no hedge"))),
            }
        }
        _ => None,
    };
    let planted = p.get("plant").filter(|v| !v.is_null()).map(|v| plant(c, m, v)).transpose()?;
    let path = if absent(p.get("line")) { None } else { Some(points(c, p, "line")?) };
    // A plant every `spacing` mm, or `density` of them a metre.
    let step = match (num(c, p, "spacing")?, num(c, p, "density")?) {
        (Some(x), None) if x.is_finite() && (MIN_SPACING..=MAX_COORD).contains(&x) => Some(x),
        (None, Some(d)) if (MIN_DENSITY..=MAX_DENSITY).contains(&d) => Some(1000.0 / d),
        (Some(_), None) => return Err(bad(c, format!("`spacing` is mm, {MIN_SPACING} at least"))),
        (None, Some(_)) => return Err(bad(c, format!("`density` is plants a metre, {MIN_DENSITY} to {MAX_DENSITY}"))),
        (None, None) if existing.is_some() => None,
        _ => return Err(bad(c, "give `spacing`, mm between two plants, or `density`, plants a metre, one of them")),
    };
    let count = match p.get("rows").filter(|v| !v.is_null()) {
        Some(v) => Some(v.as_u64().filter(|n| (1..=MAX_ROWS).contains(n)).ok_or_else(|| bad(c, format!("`rows` is 1 to {MAX_ROWS}")))?),
        None => None,
    };
    let turn = match string(c, p, "rotate")?.as_deref() {
        None => None,
        Some("none") => Some(HedgeTurn::None),
        Some("random") => Some(HedgeTurn::Random),
        Some("along") => Some(HedgeTurn::Along),
        Some(o) => return Err(bad(c, format!("`rotate` is none, random or along (the way the line runs), not `{o}`"))),
    };
    let seed = match p.get("seed").filter(|v| !v.is_null()) {
        Some(v) => {
            Some(v.as_u64().filter(|x| *x <= (1u64 << 53)).ok_or_else(|| bad(c, format!("`seed` is a whole number from 0, not {v}")))?)
        }
        None => None,
    };
    let host = toposolid_opt(c, m, p, "host")?;
    let ground = optional_flag(c, p, "ground")?;
    let level = if absent(p.get("level")) { None } else { Some(level_param(c, m, p, "level")?) };
    let bake = flag(c, p, "bake")?;
    // The ground a line stands on where none is named: the highest toposolid under a point of it, the first that is over one.
    let under = |line: &[P2]| {
        let all = Ground::of(m, None);
        let id = line.iter().find_map(|q| all.at(*q)).map(|(id, ..)| id)?;
        // A sub-division's ground is its toposolid.
        match m.elements.get(id) {
            Some(Element::Toposolid(t)) => t.host.or_else(|| Some(m.guid(id))),
            _ => None,
        }
    };
    let (id, mut h) = match existing {
        Some((id, h)) => (Some(id), h),
        None => {
            let (family, type_name) = planted.clone().ok_or_else(|| bad(c, "give `plant`: a family's name, or {family, type}"))?;
            let line = path.clone().ok_or_else(|| bad(c, "`line` [[x, y], …] is required: what the hedge runs along"))?;
            let on = host.map(|h| m.guid(h)).or_else(|| under(&line).filter(|_| ground != Some(false)));
            let level = match (level, on.and_then(|g| m.elements.id(g)).and_then(|h| m.elements.get(h))) {
                (None, Some(Element::Toposolid(t))) => t.level,
                (Some(l), _) => l,
                _ => level_param(c, m, p, "level")?,
            };
            let h = Hedge {
                name: String::new(),
                level,
                line,
                host: on,
                offset: 0.0,
                family,
                type_name,
                age: None,
                planted_height: None,
                spacing: MIN_SPACING,
                rows: 1,
                stagger: false,
                rotate: HedgeTurn::None,
                seed: 1,
            };
            (None, h)
        }
    };
    if id.is_some() {
        if let Some((family, ty)) = planted {
            (h.family, h.type_name) = (family, ty);
        }
        if let Some(line) = path {
            h.line = line;
        }
        if let Some(l) = level {
            h.level = l;
        }
        // Another ground, none (`host: null`, `ground: false`), or with `ground: true` the one its line is over now.
        if let Some(g) = host {
            h.host = Some(m.guid(g));
        } else if p.get("host").is_some_and(Value::is_null) || ground == Some(false) {
            h.host = None;
        } else if ground == Some(true) {
            h.host = under(&h.line);
        }
    }
    if let Some(name) = string(c, p, "name")? {
        h.name = name;
    }
    h.spacing = step.unwrap_or(h.spacing);
    h.rows = count.unwrap_or(h.rows);
    h.stagger = optional_flag(c, p, "stagger")?.unwrap_or(h.stagger);
    h.rotate = turn.unwrap_or(h.rotate);
    h.seed = seed.unwrap_or(h.seed);
    h.offset = num(c, p, "offset")?.unwrap_or(h.offset);
    if p.get("age").is_some() {
        h.age = said(c, "age", p.get("age"))?;
    }
    if p.get("planted_height").is_some() {
        h.planted_height = said(c, "planted_height", p.get("planted_height"))?;
    }
    // Refused here, before the model is touched, in the command's words.
    check(m, "the hedge", &h).map_err(|e| bad(c, e))?;
    if bake {
        let label = format!("Hedge – {} {}", h.family, h.type_name);
        return crate::site::planting::baked(s, c, id, &bed(&h), &label);
    }
    let id = match id {
        Some(id) => {
            if let Some(Element::Hedge(now)) = s.model_mut().elements.get_mut(id) {
                *now = h;
            }
            id
        }
        None => s.model_mut().insert(Element::Hedge(h)),
    };
    let m = &s.model;
    let mut out = crate::commands::element_json(m, id);
    if flag(c, p, "places")?
        && let (Some(Element::Hedge(h)), Some(o)) = (m.elements.get(id), out.as_object_mut())
    {
        o.insert("places".into(), crate::site::planting::places_json(&bed(h)));
    }
    Ok(out)
}
