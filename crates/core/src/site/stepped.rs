//! A stepped wall: a wall along a line over sloping ground, cut into lengths that each stand level, its base under the
//! lowest ground beside it and its top a height over the highest, so the wall steps as the ground falls
//! ([the site](../../../../docs/areas/site.md#stepped-walls)). With a railing, each length carries one along its top.
//!
//! The lengths are ordinary walls and railings: each is a `wall` or a `railing`, all of them one Undo step.

use serde_json::{Value, json};

use crate::commands::{
    absent, bad, element_id, hundredth, level_param, num, only, points, run_delete, run_railing, run_wall, string, type_param,
};
use crate::engine::Session;
use crate::geom::P2;
use crate::ids::Guid;
use crate::model::{Element, Id, MAX_COORD, Model};
use crate::site::ground::{Ground, toposolid_opt};

/// The most lengths one stepped wall has, the shortest a length is, mm, and how close the ground is read along one.
pub const MAX_LENGTHS: usize = 500;
pub const MIN_LENGTH: f64 = 100.0;
const SAMPLE: f64 = 250.0;
const MAX_SAMPLES: usize = 64;

/// A length of the wall: its ends, and its base and top, mm in the project's z.
#[derive(Clone, Debug, PartialEq)]
pub struct Length {
    pub a: P2,
    pub b: P2,
    pub base: f64,
    pub top: f64,
}

/// `path` cut into lengths no longer than `step`, each leg into equal ones.
pub fn lengths(path: &[P2], step: f64) -> Vec<(P2, P2)> {
    let mut out = Vec::new();
    for w in path.windows(2) {
        let (Some(a), Some(b)) = (w.first(), w.get(1)) else { continue };
        let len = (b.0 - a.0).hypot(b.1 - a.1);
        if len < 1e-6 {
            continue;
        }
        let n = (len / step).ceil().max(1.0) as usize;
        for i in 0..n {
            let at = |k: usize| P2(a.0 + (b.0 - a.0) * k as f64 / n as f64, a.1 + (b.1 - a.1) * k as f64 / n as f64);
            out.push((at(i), at(i + 1)));
        }
    }
    out
}

/// The lowest and the highest ground beside the length from `a` to `b`: read along its middle and `half` either side of
/// it. An error naming the first place with no ground under it.
pub fn beside(ground: &Ground, a: P2, b: P2, half: f64) -> Result<(f64, f64), P2> {
    let len = (b.0 - a.0).hypot(b.1 - a.1);
    let n = ((len / SAMPLE).ceil() as usize).clamp(1, MAX_SAMPLES);
    // The way across the wall, a unit.
    let across = if len > 0.0 { P2(-(b.1 - a.1) / len, (b.0 - a.0) / len) } else { P2(0.0, 0.0) };
    let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
    for i in 0..=n {
        let t = i as f64 / n as f64;
        let mid = P2(a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t);
        for side in [-half, 0.0, half] {
            let q = P2(mid.0 + across.0 * side, mid.1 + across.1 * side);
            // A face that overhangs the ground's edge reads what its middle stands on.
            let z = ground.height(q).or_else(|| ground.height(mid)).ok_or(mid)?;
            lo = lo.min(z);
            hi = hi.max(z);
        }
    }
    Ok((lo, hi))
}

/// A run to step: its path, its wall type and its level.
struct Run {
    path: Vec<P2>,
    type_name: String,
    level: Guid,
}

/// `walls` [id, …]: straight walls with no door or window in them, to be made again stepped, each its own run.
fn walls_given(c: &str, m: &Model, p: &Value) -> Result<Vec<(Id, Run)>, String> {
    let Some(Value::Array(list)) = p.get("walls") else {
        return Err(bad(c, "`walls` is a list of walls' ids"));
    };
    if list.is_empty() || list.len() > MAX_LENGTHS {
        return Err(bad(c, format!("`walls` names 1 to {MAX_LENGTHS} walls")));
    }
    let mut out: Vec<(Id, Run)> = Vec::with_capacity(list.len());
    for v in list {
        let id = element_id(c, m, v)?;
        let Some(Element::Wall(w)) = m.elements.get(id) else {
            return Err(bad(c, format!("`walls`: {id} is not a wall")));
        };
        if w.arc != 0.0 {
            return Err(bad(c, format!("wall {id} is curved: a stepped wall is cut from straight ones")));
        }
        let guid = m.guid(id);
        if m.elements.values().any(|e| matches!(e, Element::Door(o) | Element::Window(o) if o.host == guid)) {
            return Err(bad(c, format!("wall {id} has a door or a window in it, which a wall cut into lengths would lose")));
        }
        if !out.iter().any(|(x, _)| *x == id) {
            out.push((id, Run { path: vec![w.start, w.end], type_name: w.type_name.clone(), level: w.level }));
        }
    }
    Ok(out)
}

/// The `stepped_wall` command.
pub fn stepped_wall(s: &mut Session, p: &Value) -> Result<Value, String> {
    let c = "stepped_wall";
    only(c, p, &["points", "walls", "step", "height", "embed", "round", "type", "level", "ground", "railing"])?;
    let m = &s.model;
    let length = |key: &str, default: Option<f64>, lo: f64| -> Result<f64, String> {
        let x = match (num(c, p, key)?, default) {
            (Some(x), _) => x,
            (None, Some(d)) => d,
            (None, None) => return Err(bad(c, format!("`{key}`, mm, is required"))),
        };
        if x.is_finite() && (lo..=MAX_COORD).contains(&x) { Ok(x) } else { Err(bad(c, format!("`{key}` is mm, {lo} at least"))) }
    };
    // What to step: a line drawn, or walls that are there, each made again of its own type on its own level.
    let (old, runs): (Vec<Id>, Vec<Run>) = match (absent(p.get("points")), absent(p.get("walls"))) {
        (false, true) => {
            let path = points(c, p, "points")?;
            if path.len() < 2 {
                return Err(bad(c, "`points` needs at least 2 points"));
            }
            (Vec::new(), vec![Run { path, type_name: type_param(c, p, m, "wall")?, level: level_param(c, m, p, "level")? }])
        }
        (true, false) => {
            if !absent(p.get("type")) || !absent(p.get("level")) {
                return Err(bad(c, "`type` and `level` go with `points`; `walls` keep their own"));
            }
            walls_given(c, m, p)?.into_iter().unzip()
        }
        _ => return Err(bad(c, "give `points` [[x, y], …], a line to build along, or `walls` [id, …], walls to step")),
    };
    let step = length("step", Some(2000.0), MIN_LENGTH)?;
    let height = length("height", None, 1.0)?;
    let embed = length("embed", Some(0.0), 0.0)?;
    let round = length("round", Some(0.0), 0.0)?;
    let ground = Ground::of(m, toposolid_opt(c, m, p, "ground")?);
    if ground.is_empty() {
        return Err(bad(c, "there is no ground to follow: make a toposolid first"));
    }
    // A railing along each top: of a type named, or the project's own when just asked for.
    let railing: Option<Option<String>> = match p.get("railing") {
        v if absent(v) => None,
        Some(Value::Bool(false)) => None,
        Some(Value::Bool(true)) => Some(None),
        Some(Value::String(_)) => Some(string(c, p, "railing")?),
        Some(v) => return Err(bad(c, format!("`railing` is true, or a railing type's name, not {v}"))),
        None => None,
    };
    let mut made: Vec<(Length, usize)> = Vec::new();
    for (i, run) in runs.iter().enumerate() {
        let half = m.types.wall.get(&run.type_name).map_or(0.0, |t| t.thickness / 2.0);
        let cut = lengths(&run.path, step);
        if cut.is_empty() {
            return Err(bad(c, "a line with no length cannot be stepped"));
        }
        if made.len() + cut.len() > MAX_LENGTHS {
            return Err(bad(
                c,
                format!("more than the {MAX_LENGTHS} lengths one stepped wall has: make `step` longer, or step fewer walls"),
            ));
        }
        for (a, b) in cut {
            let (lo, hi) = beside(&ground, a, b, half)
                .map_err(|q| bad(c, format!("the wall leaves the ground at [{:.0}, {:.0}]: keep it over a toposolid", q.0, q.1)))?;
            // Its top a height over the highest ground beside it, up to the next round height when asked.
            let top = if round > 0.0 { ((hi + height) / round - 1e-9).ceil() * round } else { hi + height };
            made.push((Length { a, b, base: lo - embed, top }, i));
        }
    }
    let levels: Vec<f64> = runs.iter().map(|r| m.elevation(r.level)).collect();
    if !old.is_empty() {
        run_delete(s, &json!({"ids": old}))?;
    }
    let (mut walls, mut railings): (Vec<Id>, Vec<Id>) = (Vec::new(), Vec::new());
    let first = |r: &Value| -> Option<Id> { serde_json::from_value(r["ids"][0].clone()).ok() };
    for (l, i) in &made {
        let (Some(run), Some(base_level)) = (runs.get(*i), levels.get(*i)) else { continue };
        let wall = json!({
            "points": [l.a, l.b],
            "level": run.level,
            "type": run.type_name,
            "base_offset": l.base - base_level,
            "height": l.top - l.base,
        });
        walls.extend(first(&run_wall(s, &wall)?));
        if let Some(kind) = &railing {
            let mut rail = json!({"path": [l.a, l.b], "level": run.level, "base_offset": l.top - base_level});
            if let (Some(t), Some(o)) = (kind, rail.as_object_mut()) {
                o.insert("type".into(), json!(t));
            }
            railings.extend(first(&run_railing(s, &rail)?));
        }
    }
    let at = |q: P2| json!([hundredth(q.0), hundredth(q.1)]);
    let told: Vec<Value> =
        made.iter().map(|(l, _)| json!({"from": at(l.a), "to": at(l.b), "base": hundredth(l.base), "top": hundredth(l.top)})).collect();
    Ok(json!({"walls": walls, "railings": railings, "replaced": old, "lengths": told}))
}
