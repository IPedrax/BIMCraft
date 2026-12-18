//! Scatter: components placed over an area, on a grid or at random, each standing on the ground under it — a planting
//! bed's shrubs, a car park's lamps, a rockery ([the site](../../../../docs/areas/site.md#scatter)).
//!
//! The places are worked out first, then each is one `component`, so a scatter is one Undo step and what it places are
//! ordinary components. A seed makes the random ones the same each time: a script, a test and Redo place what was placed.

use std::collections::BTreeMap;

use serde_json::{Value, json};

use crate::commands::{absent, bad, flag, hundredth, level_param, num, only, optional_flag, points, ring, run_component, string};
use crate::engine::Session;
use crate::geom::{self, P2};
use crate::ids::Guid;
use crate::model::{Element, Id, MAX_COORD, MAX_TEXT};
use crate::site::ground::{Ground, toposolid_opt};

/// The most components one scatter places, the most kinds it mixes, and the closest a grid's places stand, mm.
pub const MAX_SCATTER: usize = 2000;
pub const MAX_MIX: usize = 20;
pub const MIN_SPACING: f64 = 10.0;
/// The most places of a grid looked at (those over the area's box), and how many times a random place is tried.
const MAX_NODES: f64 = 250_000.0;
const TRIES: usize = 50;

/// Numbers from a seed, the same each time (SplitMix64): enough to shuffle plants, and no clock or system source in it.
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Rng {
        Rng(seed)
    }

    pub fn draw(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// From 0 up to 1.
    pub fn unit(&mut self) -> f64 {
        (self.draw() >> 11) as f64 / (1u64 << 53) as f64
    }
}

/// Whether `q` is in `outline`, and no nearer its edge than `inset`.
fn within(outline: &[P2], q: P2, inset: f64) -> bool {
    if !geom::contains(outline, q) {
        return false;
    }
    if inset <= 0.0 {
        return true;
    }
    let n = outline.len();
    (0..n).all(|i| match (outline.get(i), outline.get((i + 1) % n)) {
        (Some(a), Some(b)) => geom::dist_to_segment(q, *a, *b) >= inset,
        _ => true,
    })
}

/// The box of `points`.
fn extent(points: impl Iterator<Item = P2>) -> [P2; 2] {
    points.fold([P2(f64::INFINITY, f64::INFINITY), P2(f64::NEG_INFINITY, f64::NEG_INFINITY)], |[lo, hi], q| {
        [P2(lo.0.min(q.0), lo.1.min(q.1)), P2(hi.0.max(q.0), hi.1.max(q.1))]
    })
}

/// A grid's places in `outline`: rows `spacing.1` apart along the direction `turn` degrees from +x, a place every
/// `spacing.0` along each, every other row shifted half a place when `stagger`. An error when the grid is too fine.
pub fn grid(outline: &[P2], spacing: (f64, f64), turn: f64, stagger: bool, inset: f64) -> Result<Vec<P2>, String> {
    let (sin, cos) = turn.to_radians().sin_cos();
    // The outline in the grid's own frame, where its rows run along x.
    let to = |q: P2| P2(q.0 * cos + q.1 * sin, -q.0 * sin + q.1 * cos);
    let from = |q: P2| P2(q.0 * cos - q.1 * sin, q.0 * sin + q.1 * cos);
    let [lo, hi] = extent(outline.iter().map(|q| to(*q)));
    let (nx, ny) = (((hi.0 - lo.0) / spacing.0).ceil() + 1.0, ((hi.1 - lo.1) / spacing.1).ceil() + 1.0);
    if !(nx.is_finite() && ny.is_finite()) || nx * ny > MAX_NODES {
        return Err(format!("a grid every {} by {} mm is too fine for this area; space it wider", spacing.0, spacing.1));
    }
    let mut out = Vec::new();
    for j in 0..ny as usize {
        let shift = if stagger && j % 2 == 1 { spacing.0 / 2.0 } else { 0.0 };
        for i in 0..nx as usize {
            let q = from(P2(lo.0 + spacing.0 / 2.0 + shift + i as f64 * spacing.0, lo.1 + spacing.1 / 2.0 + j as f64 * spacing.1));
            if within(outline, q, inset) {
                out.push(q);
            }
        }
    }
    Ok(out)
}

/// Up to `count` places in `outline` at random, none nearer another than `apart`: fewer when they will not fit.
pub fn random(outline: &[P2], count: usize, apart: f64, inset: f64, rng: &mut Rng) -> Vec<P2> {
    let [lo, hi] = extent(outline.iter().copied());
    let mut out: Vec<P2> = Vec::with_capacity(count);
    for _ in 0..count.saturating_mul(TRIES) {
        if out.len() >= count {
            break;
        }
        let q = P2(lo.0 + rng.unit() * (hi.0 - lo.0), lo.1 + rng.unit() * (hi.1 - lo.1));
        if within(outline, q, inset) && (apart <= 0.0 || out.iter().all(|o| (o.0 - q.0).hypot(o.1 - q.1) >= apart)) {
            out.push(q);
        }
    }
    out
}

/// A place every `spacing` along the line `path`, from `inset` past its start to `inset` short of its end, each with the
/// way the line runs there, degrees from +x. A place on a corner takes the leg that reaches it.
pub fn line(path: &[P2], spacing: f64, inset: f64) -> Vec<(P2, f64)> {
    let legs: Vec<(P2, P2, f64)> =
        path.windows(2).filter_map(|w| Some((*w.first()?, *w.get(1)?))).map(|(a, b)| (a, b, (b.0 - a.0).hypot(b.1 - a.1))).collect();
    let total: f64 = legs.iter().map(|l| l.2).sum();
    let mut out = Vec::new();
    if !(total.is_finite() && spacing > 0.0) {
        return out;
    }
    let mut k = 0.0;
    loop {
        let d = inset + k * spacing;
        // One more than a scatter places is enough to say it is too many.
        if d > total - inset + 1e-6 || out.len() > MAX_SCATTER {
            break;
        }
        let mut run = 0.0;
        for (a, b, len) in &legs {
            if *len > 1e-9 && d <= run + len + 1e-6 {
                let t = ((d - run) / len).clamp(0.0, 1.0);
                out.push((P2(a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t), (b.1 - a.1).atan2(b.0 - a.0).to_degrees()));
                break;
            }
            run += len;
        }
        k += 1.0;
    }
    out
}

/// A kind in the mix: its family, its type if one is named, and how often it is picked against the others.
struct Kind {
    family: String,
    type_name: Option<String>,
    weight: f64,
}

fn name(c: &str, v: Option<&Value>, what: &str) -> Result<Option<String>, String> {
    match v {
        v if absent(v) => Ok(None),
        Some(Value::String(n)) if !n.trim().is_empty() && n.chars().count() <= MAX_TEXT => Ok(Some(n.clone())),
        Some(v) => Err(bad(c, format!("{what} is a name, not {v}"))),
        None => Ok(None),
    }
}

/// `family` and `type`, or `mix` [{family, type?, weight?}, …]: what is scattered.
fn kinds(c: &str, p: &Value) -> Result<Vec<Kind>, String> {
    match (string(c, p, "family")?, p.get("mix")) {
        (Some(family), v) if absent(v) => Ok(vec![Kind { family, type_name: string(c, p, "type")?, weight: 1.0 }]),
        (None, Some(Value::Array(a))) if !a.is_empty() && a.len() <= MAX_MIX => a
            .iter()
            .map(|k| {
                let o = k.as_object().ok_or_else(|| bad(c, format!("`mix` lists {{family, type?, weight?}}, not {k}")))?;
                if let Some(key) = o.keys().find(|key| !["family", "type", "weight"].contains(&key.as_str())) {
                    return Err(bad(c, format!("`mix`: `{key}` isn't one of family, type, weight")));
                }
                let family = name(c, o.get("family"), "`mix`: a `family`")?.ok_or_else(|| bad(c, "`mix`: each needs its `family`"))?;
                let weight = match o.get("weight") {
                    v if absent(v) => 1.0,
                    Some(v) => v
                        .as_f64()
                        .filter(|w| w.is_finite() && *w > 0.0 && *w <= 1e6)
                        .ok_or_else(|| bad(c, format!("`mix`: a `weight` is a number over 0, not {v}")))?,
                    None => 1.0,
                };
                Ok(Kind { family, type_name: name(c, o.get("type"), "`mix`: a `type`")?, weight })
            })
            .collect(),
        (None, Some(Value::Array(_))) => Err(bad(c, format!("`mix` lists 1 to {MAX_MIX} kinds"))),
        _ => Err(bad(c, "give `family` (with `type`), one kind, or `mix` [{family, type?, weight?}, …], several")),
    }
}

/// `spacing`: one number both ways, or [along the rows, between them], mm.
fn spacing(c: &str, p: &Value) -> Result<Option<(f64, f64)>, String> {
    let ok = |x: f64| x.is_finite() && (MIN_SPACING..=MAX_COORD).contains(&x);
    let pair = match p.get("spacing") {
        v if absent(v) => return Ok(None),
        Some(Value::Array(a)) if a.len() == 2 => a.first().and_then(Value::as_f64).zip(a.get(1).and_then(Value::as_f64)),
        Some(v) => v.as_f64().map(|x| (x, x)),
        None => return Ok(None),
    };
    pair.filter(|(x, y)| ok(*x) && ok(*y))
        .map(Some)
        .ok_or_else(|| bad(c, format!("`spacing` is mm, {MIN_SPACING} at least: one number, or [along the rows, between them]")))
}

/// The `scatter` command.
pub fn scatter(s: &mut Session, p: &Value) -> Result<Value, String> {
    let c = "scatter";
    only(
        c,
        p,
        &[
            "family", "type", "mix", "boundary", "on", "along", "pattern", "spacing", "stagger", "turn", "count", "apart", "inset", "seed",
            "angle", "level", "offset", "ground",
        ],
    )?;
    let m = &s.model;
    let kinds = kinds(c, p)?;
    for k in &kinds {
        let f = m.families.get(&k.family).ok_or_else(|| bad(c, format!("no family `{}`; `inspect` lists the families", k.family)))?;
        if let Some(t) = &k.type_name
            && !f.types.contains_key(t)
        {
            return Err(bad(c, format!("family `{}` has no type `{t}`", k.family)));
        }
    }
    // Where: an outline given, or the toposolid's (or sub-division's) own.
    let on = toposolid_opt(c, m, p, "on")?;
    // Or along a line: a row of trees by a road, lamps down a path.
    let along: Option<Vec<P2>> = if absent(p.get("along")) { None } else { Some(points(c, p, "along")?) };
    let outline: Vec<P2> = match (absent(p.get("boundary")), on.and_then(|id| m.elements.get(id)), &along) {
        (true, _, Some(_)) => Vec::new(),
        (false, _, Some(_)) => return Err(bad(c, "give `boundary`, an area, or `along`, a line, not both")),
        (false, _, None) => ring(points(c, p, "boundary")?),
        (true, Some(Element::Toposolid(t)), None) => t.boundary.clone(),
        _ => {
            let how = "give `boundary` [[x, y], …], the area, `on`, a toposolid or a sub-division to cover, or `along`, a line";
            return Err(bad(c, how));
        }
    };
    if along.is_none() && (outline.len() < 3 || geom::area(&outline).abs() < 1.0) {
        return Err(bad(c, "`boundary` needs three corners at least, round an area"));
    }
    let inset = num(c, p, "inset")?.unwrap_or(0.0);
    if !(0.0..=MAX_COORD).contains(&inset) {
        return Err(bad(c, "`inset`, how far in from the edge, is 0 or more, mm"));
    }
    let seed = match p.get("seed") {
        v if absent(v) => 1,
        Some(v) => v.as_u64().ok_or_else(|| bad(c, format!("`seed` is a whole number, 0 or more, not {v}")))?,
        None => 1,
    };
    let mut rng = Rng::new(seed);
    // The way the line runs at each place, for the ones along one.
    let mut ways: Vec<f64> = Vec::new();
    let pattern = string(c, p, "pattern")?;
    let places: Vec<P2> = match (pattern.as_deref().unwrap_or(if along.is_some() { "line" } else { "grid" }), &along) {
        ("line", Some(path)) => {
            if ["stagger", "turn", "count", "apart"].iter().any(|k| !absent(p.get(*k))) {
                return Err(bad(c, "along a line there is `spacing` and `inset` (from its ends); the others are an area's"));
            }
            let step = match p.get("spacing") {
                Some(Value::Number(_)) => spacing(c, p)?.map(|(x, _)| x),
                _ => None,
            };
            let step = step.ok_or_else(|| bad(c, format!("along a line, `spacing` is one number, mm, {MIN_SPACING} at least")))?;
            let (at, way): (Vec<P2>, Vec<f64>) = line(path, step, inset).into_iter().unzip();
            ways = way;
            at
        }
        ("line", None) => return Err(bad(c, "`pattern` line needs `along` [[x, y], …], the line")),
        (_, Some(_)) => return Err(bad(c, "`along` is a line's: leave `pattern` out, or make it line")),
        ("grid", None) => {
            if !absent(p.get("count")) || !absent(p.get("apart")) {
                return Err(bad(c, "`count` and `apart` are a random scatter's; a grid has `spacing`, `stagger` and `turn`"));
            }
            let spacing = spacing(c, p)?.ok_or_else(|| bad(c, "a grid needs its `spacing`, mm"))?;
            let turn = num(c, p, "turn")?.unwrap_or(0.0);
            if turn.abs() > 360.0 {
                return Err(bad(c, "`turn`, the rows' direction, is degrees from -360 to 360"));
            }
            grid(&outline, spacing, turn, flag(c, p, "stagger")?, inset).map_err(|e| bad(c, e))?
        }
        ("random", None) => {
            if !absent(p.get("spacing")) || !absent(p.get("stagger")) || !absent(p.get("turn")) {
                return Err(bad(c, "`spacing`, `stagger` and `turn` are a grid's; a random scatter has `count` and `apart`"));
            }
            let count = p
                .get("count")
                .and_then(Value::as_u64)
                .and_then(|n| usize::try_from(n).ok())
                .filter(|n| (1..=MAX_SCATTER).contains(n))
                .ok_or_else(|| bad(c, format!("a random scatter needs its `count`, 1 to {MAX_SCATTER}")))?;
            let apart = num(c, p, "apart")?.unwrap_or(0.0);
            if !(0.0..=MAX_COORD).contains(&apart) {
                return Err(bad(c, "`apart`, the least distance between two, is 0 or more, mm"));
            }
            random(&outline, count, apart, inset, &mut rng)
        }
        (other, None) => return Err(bad(c, format!("`pattern` is grid, random or line, not `{other}`"))),
    };
    if places.is_empty() {
        return Err(bad(c, "nothing fits: the area or the line is smaller than the spacing or the inset leaves"));
    }
    if places.len() > MAX_SCATTER {
        return Err(bad(
            c,
            format!("{} places, more than the {MAX_SCATTER} one scatter makes: space them wider, or scatter a smaller area", places.len()),
        ));
    }
    // How each stands: turned by `angle` (or each its own way), on the ground under it unless told not to.
    let follows = matches!(p.get("angle"), Some(Value::String(a)) if a == "along");
    if follows && along.is_none() {
        return Err(bad(c, "`angle` \"along\" turns each the way a line runs: it needs `along`"));
    }
    let turned: Option<f64> = match p.get("angle") {
        v if absent(v) || follows => Some(0.0),
        Some(Value::String(r)) if r == "random" => None,
        Some(v) => {
            let how = "`angle` is degrees, \"random\", or \"along\" a line";
            Some(v.as_f64().filter(|a| a.is_finite() && a.abs() <= 360.0).ok_or_else(|| bad(c, how))?)
        }
        None => Some(0.0),
    };
    let level: Guid = match (absent(p.get("level")), on.and_then(|id| m.elements.get(id))) {
        (true, Some(Element::Toposolid(t))) => t.level,
        _ => level_param(c, m, p, "level")?,
    };
    let lift = num(c, p, "offset")?.unwrap_or(0.0);
    if lift.abs() > MAX_COORD {
        return Err(bad(c, "`offset` is mm over the ground"));
    }
    let ground = optional_flag(c, p, "ground")?.unwrap_or(true).then(|| Ground::of(m, on));
    let base = m.elevation(level);
    let total: f64 = kinds.iter().map(|k| k.weight).sum();
    let mut made: Vec<Value> = Vec::with_capacity(places.len());
    for (i, q) in places.iter().enumerate() {
        // Its kind by the weights, its turn, and its height over the level.
        let mut pick = rng.unit() * total;
        let kind = kinds.iter().find(|k| {
            pick -= k.weight;
            pick < 0.0
        });
        let Some(kind) = kind.or(kinds.last()) else { continue };
        let angle = match (follows, ways.get(i)) {
            (true, Some(way)) => hundredth(*way),
            _ => turned.unwrap_or_else(|| (rng.unit() * 3600.0).floor() / 10.0),
        };
        let z = ground.as_ref().and_then(|g| g.height(*q)).map_or(0.0, |z| z - base);
        let mut place = json!({"family": kind.family, "at": q, "level": level, "angle": angle, "offset": z + lift});
        if let (Some(t), Some(o)) = (&kind.type_name, place.as_object_mut()) {
            o.insert("type".into(), json!(t));
        }
        made.push(place);
    }
    let mut ids: Vec<Id> = Vec::with_capacity(made.len());
    let mut by: BTreeMap<String, usize> = BTreeMap::new();
    for place in &made {
        let r = run_component(s, place)?;
        let id: Id = serde_json::from_value(r["id"].clone()).map_err(|_| bad(c, "a component came back with no id"))?;
        ids.push(id);
        if let Some(family) = place["family"].as_str() {
            *by.entry(family.to_string()).or_default() += 1;
        }
    }
    Ok(json!({"ids": ids, "count": ids.len(), "by": by}))
}
