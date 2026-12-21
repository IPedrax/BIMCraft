//! A retaining wall: a wall along a line over sloping ground whose top follows the ground, or steps with it in level
//! runs, and whose bottom follows the ground, steps with it or runs straight under its lowest point
//! ([the site](../../../../docs/areas/site.md#retaining-walls)).
//!
//! Each straight leg of the line is one ordinary wall with an edited profile (`walls/profile.rs`): the ground under it is
//! read once, when the command runs. With a railing, each level run of the top carries one.

use serde_json::{Value, json};

use crate::commands::{
    absent, bad, element_id, hundredth, level_param, num, only, points, run_modify, run_railing, run_strip_footing, run_wall, string,
    type_param,
};
use crate::engine::Session;
use crate::geom::P2;
use crate::ids::Guid;
use crate::model::{Element, Id, MAX_COORD, MAX_POINTS, Model};
use crate::site::ground::{Ground, toposolid_opt};

/// The most level runs one retaining wall has, the shortest a run is, mm, and how close the ground is read beside one.
pub const MAX_RUNS: usize = 500;
pub const MIN_RUN: f64 = 100.0;
const SAMPLE: f64 = 250.0;
const MAX_SAMPLES: usize = 64;
/// The least a wall stands anywhere along it, mm.
const MIN_HEIGHT: f64 = 1.0;

/// A line in elevation: `[along, z]`, mm, running on along the wall, upright where two share their `along`.
type Line = Vec<(f64, f64)>;

/// A level run of a stepped top: from and to along its leg, its base and its top, mm.
type Run = (f64, f64, f64, f64);

/// The leg from `a` to `b` cut into equal runs no longer than `step`: where each starts and ends along it.
pub fn runs(length: f64, step: f64) -> Vec<(f64, f64)> {
    if !(length.is_finite() && step.is_finite()) || length < 1e-6 || step <= 0.0 {
        return Vec::new();
    }
    let n = (length / step - 1e-9).ceil().max(1.0) as usize;
    (0..n).map(|i| (length * i as f64 / n as f64, length * (i + 1) as f64 / n as f64)).collect()
}

/// The lowest and the highest ground beside the stretch from `a` to `b`: read along its middle and `half` either side of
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

/// The ground under the line from `a` to `b`, exactly: a point at each place it breaks, two where it jumps (a
/// sub-division's edge). An error naming the first place with no ground under it.
pub fn under(ground: &Ground, a: P2, b: P2) -> Result<Line, P2> {
    let len = (b.0 - a.0).hypot(b.1 - a.1);
    let at = |s: f64| P2(a.0 + (b.0 - a.0) * s / len, a.1 + (b.1 - a.1) * s / len);
    let mut out: Line = Vec::new();
    for w in ground.breaks(a, b).windows(2) {
        let (Some(s0), Some(s1)) = (w.first().copied(), w.get(1).copied()) else { continue };
        // One plane holds between two breaks: the one under the stretch's middle, read out to its ends.
        let mid = at((s0 + s1) / 2.0);
        let (_, _, plane) = ground.at(mid).ok_or(mid)?;
        out.push((s0, hundredth(plane.at(at(s0)))));
        out.push((s1, hundredth(plane.at(at(s1)))));
    }
    Ok(tidy(out))
}

/// `line` without the points that say nothing: one of two at the same place, and one on the straight between its neighbours.
fn tidy(line: Line) -> Line {
    let mut out: Line = Vec::with_capacity(line.len());
    for q in line {
        if out.last().is_some_and(|l| (l.0 - q.0).abs() < 1e-3 && (l.1 - q.1).abs() < 1e-2) {
            continue;
        }
        while let [.., a, b] = out.as_slice() {
            let cross = (b.0 - a.0) * (q.1 - a.1) - (b.1 - a.1) * (q.0 - a.0);
            let span = (q.0 - a.0).hypot(q.1 - a.1).max(1.0);
            // On the straight from `a` to `q`, and between them: `b` goes.
            if cross.abs() / span < 1e-2 && (b.0 - a.0) * (q.0 - b.0) + (b.1 - a.1) * (q.1 - b.1) >= 0.0 {
                out.pop();
            } else {
                break;
            }
        }
        out.push(q);
    }
    out
}

/// `line` at `s`: just after it, or just before, where the line is upright there.
fn at(line: &[(f64, f64)], s: f64, after: bool) -> Option<f64> {
    let mut found = None;
    for w in line.windows(2) {
        let (Some(a), Some(b)) = (w.first(), w.get(1)) else { continue };
        if b.0 - a.0 < 1e-6 || s < a.0 - 1e-6 || s > b.0 + 1e-6 {
            continue;
        }
        let z = a.1 + (b.1 - a.1) * ((s - a.0) / (b.0 - a.0)).clamp(0.0, 1.0);
        if !after {
            // The first stretch that reaches it: the one before a jump.
            return Some(z);
        }
        found = Some(z);
    }
    found
}

/// How a retaining wall's bottom runs.
#[derive(Clone, Copy, PartialEq)]
enum Bottom {
    /// Under the ground all along.
    Ground,
    /// Level under each run of the top, under the lowest ground beside it.
    Stepped,
    /// One level, under the lowest ground of the whole wall.
    Straight,
}

/// What the command was asked, for every leg alike.
struct Asked {
    step: Option<f64>,
    top_offset: f64,
    embed: f64,
    round: f64,
    bottom: Bottom,
}

/// A leg worked out: its profile's bottom and top in the project's z, and the level runs of its top.
struct Shaped {
    bottom: Line,
    top: Line,
    /// Each run of a stepped top.
    runs: Vec<Run>,
}

/// The leg from `a` to `b` of a wall `half` its thickness, over `ground`.
fn shape(c: &str, ground: &Ground, a: P2, b: P2, half: f64, asked: &Asked) -> Result<Shaped, String> {
    let len = (b.0 - a.0).hypot(b.1 - a.1);
    let off = |q: P2| bad(c, format!("the wall leaves the ground at [{:.0}, {:.0}]: keep it over a toposolid", q.0, q.1));
    let along = |s: f64| P2(a.0 + (b.0 - a.0) * s / len, a.1 + (b.1 - a.1) * s / len);
    let exact = under(ground, a, b).map_err(off)?;
    let lowest = exact.iter().map(|q| q.1).fold(f64::INFINITY, f64::min);
    let (mut top, mut bottom, mut told): (Line, Line, Vec<Run>) = (Vec::new(), Vec::new(), Vec::new());
    match asked.step {
        Some(step) => {
            for (s0, s1) in runs(len, step) {
                let (lo, hi) = beside(ground, along(s0), along(s1), half).map_err(off)?;
                // Its top over the highest ground beside it, up to the next round height when asked.
                let over = hi + asked.top_offset;
                let z = if asked.round > 0.0 { (over / asked.round - 1e-9).ceil() * asked.round } else { over };
                top.extend([(s0, z), (s1, z)]);
                bottom.extend([(s0, lo - asked.embed), (s1, lo - asked.embed)]);
                told.push((s0, s1, lo - asked.embed, z));
            }
        }
        None => top = exact.iter().map(|q| (q.0, q.1 + asked.top_offset)).collect(),
    }
    let bottom = match asked.bottom {
        Bottom::Stepped => tidy(bottom),
        Bottom::Ground => exact.iter().map(|q| (q.0, q.1 - asked.embed)).collect(),
        Bottom::Straight => {
            let low = told.iter().map(|r| r.2).fold(lowest - asked.embed, f64::min);
            vec![(0.0, low), (len, low)]
        }
    };
    if asked.bottom != Bottom::Stepped {
        // What each run stands on is then the lowest its bottom reaches under it.
        for r in &mut told {
            let under = bottom.iter().filter(|q| q.0 >= r.0 - 1e-6 && q.0 <= r.1 + 1e-6).map(|q| q.1);
            let ends = [at(&bottom, r.0, true), at(&bottom, r.1, false)];
            r.2 = under.chain(ends.into_iter().flatten()).fold(f64::INFINITY, f64::min);
        }
    }
    Ok(Shaped { bottom, top: tidy(top), runs: told })
}

/// The profile of a shaped leg: its outline as `[along, up]` from its lowest point, counter-clockwise, and that point's
/// height. An error where it has no height.
fn profile(c: &str, leg: &Shaped) -> Result<(Vec<P2>, f64), String> {
    let stations = leg.bottom.iter().chain(&leg.top).map(|q| q.0);
    for s in stations {
        for after in [false, true] {
            if let (Some(lo), Some(hi)) = (at(&leg.bottom, s, after), at(&leg.top, s, after))
                && hi - lo < MIN_HEIGHT
            {
                return Err(bad(
                    c,
                    format!(
                        "the wall would have no height {s:.0} mm along it: give it `top_offset`, over the ground, or `embed`, under it"
                    ),
                ));
            }
        }
    }
    let base = leg.bottom.iter().map(|q| q.1).fold(f64::INFINITY, f64::min);
    let ring: Vec<P2> = leg.bottom.iter().chain(leg.top.iter().rev()).map(|q| P2(q.0, q.1 - base)).collect();
    if ring.len() < 3 || !base.is_finite() {
        return Err(bad(c, "a line with no length cannot carry a wall"));
    }
    if ring.len() > MAX_POINTS {
        return Err(bad(c, format!("the ground breaks more than {MAX_POINTS} times along the wall: give `step`, so its top steps")));
    }
    Ok((ring, base))
}

/// A wall to shape: its ends, its wall type and its level; the wall itself where it is there already.
struct Leg {
    wall: Option<Id>,
    a: P2,
    b: P2,
    type_name: String,
    level: Guid,
}

/// `walls` [id, …]: straight walls with no door or window in them, to be shaped as they stand.
fn walls_given(c: &str, m: &Model, p: &Value) -> Result<Vec<Leg>, String> {
    let Some(Value::Array(list)) = p.get("walls") else {
        return Err(bad(c, "`walls` is a list of walls' ids"));
    };
    if list.is_empty() || list.len() > MAX_RUNS {
        return Err(bad(c, format!("`walls` names 1 to {MAX_RUNS} walls")));
    }
    let mut out: Vec<Leg> = Vec::with_capacity(list.len());
    for v in list {
        let id = element_id(c, m, v)?;
        let Some(Element::Wall(w)) = m.elements.get(id) else {
            return Err(bad(c, format!("`walls`: {id} is not a wall")));
        };
        if w.arc != 0.0 {
            return Err(bad(c, format!("wall {id} is curved: only a straight wall's top and bottom can follow the ground")));
        }
        let guid = m.guid(id);
        if m.elements.values().any(|e| matches!(e, Element::Door(o) | Element::Window(o) if o.host == guid)) {
            return Err(bad(c, format!("wall {id} has a door or a window in it, which would move with its base")));
        }
        if !out.iter().any(|l| l.wall == Some(id)) {
            out.push(Leg { wall: Some(id), a: w.start, b: w.end, type_name: w.type_name.clone(), level: w.level });
        }
    }
    Ok(out)
}

/// The `retaining_wall` command.
pub fn retaining_wall(s: &mut Session, p: &Value) -> Result<Value, String> {
    let c = "retaining_wall";
    only(c, p, &["host", "line", "walls", "step", "top_offset", "type", "level", "bottom", "embed", "round", "railing", "footing"])?;
    let m = &s.model;
    let length = |key: &str, default: f64, lo: f64| -> Result<f64, String> {
        let x = num(c, p, key)?.unwrap_or(default);
        if x.is_finite() && (lo..=MAX_COORD).contains(&x) { Ok(x) } else { Err(bad(c, format!("`{key}` is mm, {lo} at least"))) }
    };
    // What to shape: a line drawn, a wall for each leg; or walls that are there, each kept as it is.
    let legs: Vec<Leg> = match (absent(p.get("line")), absent(p.get("walls"))) {
        (false, true) => {
            let path = points(c, p, "line")?;
            if path.len() < 2 {
                return Err(bad(c, "`line` needs at least 2 points"));
            }
            let (type_name, level) = (type_param(c, p, m, "wall")?, level_param(c, m, p, "level")?);
            path.windows(2)
                .filter_map(|w| Some((*w.first()?, *w.get(1)?)))
                .filter(|(a, b)| (b.0 - a.0).hypot(b.1 - a.1) > 1e-6)
                .map(|(a, b)| Leg { wall: None, a, b, type_name: type_name.clone(), level })
                .collect()
        }
        (true, false) => {
            if !absent(p.get("type")) || !absent(p.get("level")) {
                return Err(bad(c, "`type` and `level` go with `line`; `walls` keep their own"));
            }
            walls_given(c, m, p)?
        }
        _ => return Err(bad(c, "give `line` [[x, y], …], a line to build along, or `walls` [id, …], walls to shape")),
    };
    if legs.is_empty() {
        return Err(bad(c, "a line with no length cannot carry a wall"));
    }
    let step = if absent(p.get("step")) { None } else { Some(length("step", 0.0, MIN_RUN)?) };
    let bottom = match (string(c, p, "bottom")?.as_deref(), step) {
        (None | Some("ground"), _) => Bottom::Ground,
        (Some("straight"), _) => Bottom::Straight,
        (Some("stepped"), Some(_)) => Bottom::Stepped,
        (Some("stepped"), None) => return Err(bad(c, "`bottom` stepped steps with the top's runs: give `step` too")),
        (Some(other), _) => return Err(bad(c, format!("`bottom` is ground, stepped or straight, not `{other}`"))),
    };
    let top_offset = num(c, p, "top_offset")?.unwrap_or(0.0);
    if !(top_offset.is_finite() && top_offset.abs() <= MAX_COORD) {
        return Err(bad(c, "`top_offset` is mm over the ground"));
    }
    if step.is_none() && !absent(p.get("round")) {
        return Err(bad(c, "`round` rounds the tops of a stepped wall: give `step` too"));
    }
    let asked = Asked { step, top_offset, embed: length("embed", 0.0, 0.0)?, round: length("round", 0.0, 0.0)?, bottom };
    let ground = Ground::of(m, toposolid_opt(c, m, p, "host")?);
    if ground.is_empty() {
        return Err(bad(c, "there is no ground to follow: make a toposolid first"));
    }
    // A railing along each level run: of a type named, or the project's own when just asked for.
    let railing: Option<Option<String>> = match p.get("railing") {
        v if absent(v) => None,
        Some(Value::Bool(false)) => None,
        Some(Value::Bool(true)) => Some(None),
        Some(Value::String(_)) => Some(string(c, p, "railing")?),
        Some(v) => return Err(bad(c, format!("`railing` is true, or a railing type's name, not {v}"))),
        None => None,
    };
    if railing.is_some() && step.is_none() {
        return Err(bad(c, "a railing runs along each level run of a stepped top: give `step` too"));
    }
    // A wall footing of a type the project has: one under each wall with a straight bottom, one under each level run of a
    // stepped one. A bottom that follows the ground has none: a footing is level.
    let footing = string(c, p, "footing")?;
    if let Some(name) = &footing {
        if bottom == Bottom::Ground {
            return Err(bad(c, "a footing runs under a straight or a stepped bottom: give `bottom` straight or stepped too"));
        }
        if !m.types.runs.get("stripfooting").is_some_and(|t| t.contains_key(name)) {
            return Err(bad(c, format!("no strip footing type `{name}`; `type` makes one (category stripfooting)")));
        }
    }
    let mut shaped: Vec<(Shaped, Vec<P2>, f64)> = Vec::with_capacity(legs.len());
    let mut count = 0;
    for leg in &legs {
        let half = m.types.wall.get(&leg.type_name).map_or(0.0, |t| t.thickness / 2.0);
        let made = shape(c, &ground, leg.a, leg.b, half, &asked)?;
        count += made.runs.len();
        if count > MAX_RUNS {
            return Err(bad(c, format!("more than the {MAX_RUNS} runs one retaining wall has: make `step` longer, or shape fewer walls")));
        }
        let (ring, base) = profile(c, &made)?;
        shaped.push((made, ring, base));
    }
    let levels: Vec<f64> = legs.iter().map(|l| m.elevation(l.level)).collect();
    let (mut walls, mut railings, mut told): (Vec<Id>, Vec<Id>, Vec<Value>) = (Vec::new(), Vec::new(), Vec::new());
    let mut footings: Vec<Id> = Vec::new();
    let first = |r: &Value| -> Option<Id> { serde_json::from_value(r["ids"][0].clone()).ok() };
    for ((leg, (made, ring, base)), level) in legs.iter().zip(&shaped).zip(&levels) {
        let high = ring.iter().map(|q| q.1).fold(0.0, f64::max);
        let id = match leg.wall {
            Some(id) => id,
            None => {
                let wall = json!({
                    "points": [leg.a, leg.b],
                    "level": leg.level,
                    "type": leg.type_name,
                    "base_offset": base - level,
                    "height": high,
                });
                first(&run_wall(s, &wall)?).ok_or_else(|| bad(c, "a wall came back with no id"))?
            }
        };
        run_modify(s, &json!({"id": id, "base_offset": base - level, "profile": [ring]}))?;
        walls.push(id);
        let len = (leg.b.0 - leg.a.0).hypot(leg.b.1 - leg.a.1);
        let along = |d: f64| P2(leg.a.0 + (leg.b.0 - leg.a.0) * d / len, leg.a.1 + (leg.b.1 - leg.a.1) * d / len);
        if let Some(name) = &footing {
            // Under a stepped bottom each level run has its own, at that run's base; else one under the whole wall.
            let stepped = asked.bottom == Bottom::Stepped && !made.runs.is_empty();
            let under: Vec<(P2, P2, f64)> = if stepped {
                made.runs.iter().map(|(s0, s1, low, _)| (along(*s0), along(*s1), *low)).collect()
            } else {
                vec![(leg.a, leg.b, *base)]
            };
            for (a, b, z) in under {
                let strip = json!({"points": [a, b], "type": name, "level": leg.level, "offset": z - level});
                footings.extend(first(&run_strip_footing(s, &strip)?));
            }
        }
        let xy = |q: P2| json!([hundredth(q.0), hundredth(q.1)]);
        for (s0, s1, low, top) in &made.runs {
            told.push(json!({"wall": id, "from": xy(along(*s0)), "to": xy(along(*s1)), "base": hundredth(*low), "top": hundredth(*top)}));
            if let Some(kind) = &railing {
                let mut rail = json!({"path": [along(*s0), along(*s1)], "level": leg.level, "base_offset": top - level});
                if let (Some(t), Some(o)) = (kind, rail.as_object_mut()) {
                    o.insert("type".into(), json!(t));
                }
                railings.extend(first(&run_railing(s, &rail)?));
            }
        }
        if made.runs.is_empty() {
            told.push(json!({"wall": id, "from": xy(leg.a), "to": xy(leg.b), "base": hundredth(*base), "top": hundredth(base + high)}));
        }
    }
    Ok(json!({"walls": walls, "railings": railings, "footings": footings, "runs": told}))
}
