//! Scatter and Hedge: components placed over an area, at random or on a grid, or in rows along a line, each standing on
//! the ground under it — a rockery, a car park's lamps, a road's trees ([the site](../../../../docs/areas/site.md#scatter)).
//!
//! The places are worked out first, then each is one `component` and the lot one model group, so a scatter is one Undo
//! step and what it places are ordinary components. A seed makes the random ones the same each time: a script, a test and
//! Redo place what was placed.

use std::collections::BTreeMap;

use serde_json::{Value, json};

use crate::commands::{absent, bad, flag, hundredth, level_param, num, only, optional_flag, points, ring, run_component, string};
use crate::engine::Session;
use crate::geom::{self, P2};
use crate::groups::commands::{create_group, free_model_name};
use crate::ids::Guid;
use crate::model::{Element, Id, MAX_COORD, MAX_TEXT, Model};
use crate::site::ground::{Ground, toposolid_opt};

/// The most components one scatter places, the most kinds it mixes, and the closest a grid's places stand, mm.
pub const MAX_SCATTER: usize = 2000;
pub const MAX_MIX: usize = 20;
pub const MIN_SPACING: f64 = 10.0;
/// The fewest and the most a square metre holds, and the most rows a hedge has.
pub const MIN_DENSITY: f64 = 0.01;
pub const MAX_DENSITY: f64 = 100.0;
pub const MAX_ROWS: u64 = 3;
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

/// One of `key`'s {family, type?, weight?}, a family the project has.
fn kind(c: &str, m: &Model, key: &str, k: &Value) -> Result<Kind, String> {
    let o = k.as_object().ok_or_else(|| bad(c, format!("`{key}` lists {{family, type?, weight?}}, not {k}")))?;
    if let Some(other) = o.keys().find(|other| !["family", "type", "weight"].contains(&other.as_str())) {
        return Err(bad(c, format!("`{key}`: `{other}` isn't one of family, type, weight")));
    }
    let family =
        name(c, o.get("family"), &format!("`{key}`: a `family`"))?.ok_or_else(|| bad(c, format!("`{key}`: each needs its `family`")))?;
    let weight = match o.get("weight") {
        v if absent(v) => 1.0,
        Some(v) => v
            .as_f64()
            .filter(|w| w.is_finite() && *w > 0.0 && *w <= 1e6)
            .ok_or_else(|| bad(c, format!("`{key}`: a `weight` is a number over 0, not {v}")))?,
        None => 1.0,
    };
    let type_name = name(c, o.get("type"), &format!("`{key}`: a `type`"))?;
    let f = m.families.get(&family).ok_or_else(|| bad(c, format!("no family `{family}`; `inspect` lists the families")))?;
    if let Some(t) = &type_name
        && !f.types.contains_key(t)
    {
        return Err(bad(c, format!("family `{family}` has no type `{t}`")));
    }
    Ok(Kind { family, type_name, weight })
}

/// `families` [{family, type?, weight?}, …]: what is scattered.
fn kinds(c: &str, m: &Model, p: &Value) -> Result<Vec<Kind>, String> {
    match p.get("families") {
        Some(Value::Array(a)) if !a.is_empty() && a.len() <= MAX_MIX => a.iter().map(|k| kind(c, m, "families", k)).collect(),
        Some(Value::Array(_)) => Err(bad(c, format!("`families` lists 1 to {MAX_MIX} kinds"))),
        _ => Err(bad(c, "give `families` [{family, type?, weight?}, …]: what to scatter, each as often as its weight")),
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

fn seed(c: &str, p: &Value) -> Result<u64, String> {
    match p.get("seed") {
        v if absent(v) => Ok(1),
        Some(v) => v.as_u64().ok_or_else(|| bad(c, format!("`seed` is a whole number, 0 or more, not {v}"))),
        None => Ok(1),
    }
}

/// How each is turned.
#[derive(Clone, Copy, PartialEq)]
enum Rotate {
    None,
    Random,
    /// The way the line runs under it: a hedge's.
    Along,
}

fn rotate(c: &str, p: &Value, along: bool) -> Result<Rotate, String> {
    match string(c, p, "rotate")?.as_deref() {
        None | Some("none") => Ok(Rotate::None),
        Some("random") => Ok(Rotate::Random),
        Some("along") if along => Ok(Rotate::Along),
        Some(other) if along => Err(bad(c, format!("`rotate` is none, random or along (the way the line runs), not `{other}`"))),
        Some(other) => Err(bad(c, format!("`rotate` is none or random, not `{other}`"))),
    }
}

/// How the components stand: over which toposolid, on which level, how far over the ground, and how each is turned.
struct Standing {
    host: Option<Id>,
    level: Guid,
    lift: f64,
    ground: Option<Ground>,
    turn: Rotate,
    /// A hedge's plants' `age` or `planted_height`, as `component` takes them.
    sizes: Vec<(&'static str, f64)>,
}

fn standing(c: &str, m: &Model, p: &Value, along: bool) -> Result<Standing, String> {
    let host = toposolid_opt(c, m, p, "host")?;
    let level: Guid = match (absent(p.get("level")), host.and_then(|id| m.elements.get(id))) {
        (true, Some(Element::Toposolid(t))) => t.level,
        _ => level_param(c, m, p, "level")?,
    };
    let lift = num(c, p, "offset")?.unwrap_or(0.0);
    if !(lift.is_finite() && lift.abs() <= MAX_COORD) {
        return Err(bad(c, "`offset` is mm over the ground"));
    }
    let ground = optional_flag(c, p, "ground")?.unwrap_or(true).then(|| Ground::of(m, host));
    Ok(Standing { host, level, lift, ground, turn: rotate(c, p, along)?, sizes: Vec::new() })
}

/// The places made components, each of a kind picked by the weights, and the lot one model group named after `group`.
fn place(
    s: &mut Session,
    c: &str,
    places: &[(P2, f64)],
    kinds: &[Kind],
    on: &Standing,
    rng: &mut Rng,
    group: &str,
) -> Result<Value, String> {
    if places.is_empty() {
        return Err(bad(c, "nothing fits: the area or the line is smaller than the spacing or the inset leaves"));
    }
    if places.len() > MAX_SCATTER {
        let n = places.len();
        return Err(bad(c, format!("{n} places, more than the {MAX_SCATTER} one call makes: space them wider, or cover less")));
    }
    let base = s.model.elevation(on.level);
    let total: f64 = kinds.iter().map(|k| k.weight).sum();
    let mut made: Vec<Value> = Vec::with_capacity(places.len());
    for (q, way) in places {
        // Its kind by the weights, its turn, and its height over the level.
        let mut pick = rng.unit() * total;
        let kind = kinds.iter().find(|k| {
            pick -= k.weight;
            pick < 0.0
        });
        let Some(kind) = kind.or(kinds.last()) else { continue };
        let angle = match on.turn {
            Rotate::None => 0.0,
            Rotate::Random => (rng.unit() * 3600.0).floor() / 10.0,
            Rotate::Along => hundredth(*way),
        };
        let z = on.ground.as_ref().and_then(|g| g.height(*q)).map_or(0.0, |z| z - base);
        let mut one = json!({"family": kind.family, "at": q, "level": on.level, "angle": angle, "offset": hundredth(z + on.lift)});
        if let (Some(t), Some(o)) = (&kind.type_name, one.as_object_mut()) {
            o.insert("type".into(), json!(t));
        }
        for (key, v) in &on.sizes {
            one[*key] = json!(v);
        }
        made.push(one);
    }
    let mut ids: Vec<Id> = Vec::with_capacity(made.len());
    let mut by: BTreeMap<String, usize> = BTreeMap::new();
    for one in &made {
        let r = run_component(s, one)?;
        let id: Id = serde_json::from_value(r["id"].clone()).map_err(|_| bad(c, "a component came back with no id"))?;
        ids.push(id);
        if let Some(family) = one["family"].as_str() {
            *by.entry(family.to_string()).or_default() += 1;
        }
    }
    let name = free_model_name(&s.model, group);
    let g = create_group(s, &json!({"ids": ids, "name": name, "level": on.level}))?;
    Ok(json!({"ids": ids, "count": ids.len(), "by": by, "group": g["id"], "group_name": name}))
}

/// The `scatter` command.
pub fn scatter(s: &mut Session, p: &Value) -> Result<Value, String> {
    let c = "scatter";
    let keys = [
        "boundary",
        "families",
        "density",
        "seed",
        "min_spacing",
        "host",
        "rotate",
        "pattern",
        "spacing",
        "stagger",
        "turn",
        "inset",
        "level",
        "offset",
        "ground",
    ];
    only(c, p, &keys)?;
    let m = &s.model;
    let kinds = kinds(c, m, p)?;
    let on = standing(c, m, p, false)?;
    // Where: an outline given, or the host's own.
    let outline: Vec<P2> = match (absent(p.get("boundary")), on.host.and_then(|id| m.elements.get(id))) {
        (false, _) => ring(points(c, p, "boundary")?),
        (true, Some(Element::Toposolid(t))) => t.boundary.clone(),
        _ => return Err(bad(c, "give `boundary` [[x, y], …], the area, or `host`, a toposolid or a sub-division to cover")),
    };
    let area = geom::area(&outline).abs();
    if outline.len() < 3 || area < 1.0 {
        return Err(bad(c, "`boundary` needs three corners at least, round an area"));
    }
    let inset = num(c, p, "inset")?.unwrap_or(0.0);
    if !(0.0..=MAX_COORD).contains(&inset) {
        return Err(bad(c, "`inset`, how far in from the edge, is 0 or more, mm"));
    }
    let mut rng = Rng::new(seed(c, p)?);
    let places: Vec<P2> = match string(c, p, "pattern")?.as_deref().unwrap_or("random") {
        "random" => {
            if ["spacing", "stagger", "turn"].iter().any(|k| !absent(p.get(*k))) {
                return Err(bad(c, "`spacing`, `stagger` and `turn` are a grid's; a random scatter has `density` and `min_spacing`"));
            }
            let density = num(c, p, "density")?
                .filter(|d| (MIN_DENSITY..=MAX_DENSITY).contains(d))
                .ok_or_else(|| bad(c, format!("a scatter needs its `density`, {MIN_DENSITY} to {MAX_DENSITY} a square metre")))?;
            let count = (density * area / 1e6).round().max(1.0);
            if count > MAX_SCATTER as f64 {
                return Err(bad(
                    c,
                    format!("{count} places, more than the {MAX_SCATTER} one call makes: lower `density`, or scatter a smaller area"),
                ));
            }
            let apart = num(c, p, "min_spacing")?.unwrap_or(0.0);
            if !(0.0..=MAX_COORD).contains(&apart) {
                return Err(bad(c, "`min_spacing`, the least distance between two, is 0 or more, mm"));
            }
            random(&outline, count as usize, apart, inset, &mut rng)
        }
        "grid" => {
            if !absent(p.get("density")) || !absent(p.get("min_spacing")) {
                return Err(bad(c, "`density` and `min_spacing` are a random scatter's; a grid has `spacing`, `stagger` and `turn`"));
            }
            let spacing = spacing(c, p)?.ok_or_else(|| bad(c, "a grid needs its `spacing`, mm"))?;
            let turn = num(c, p, "turn")?.unwrap_or(0.0);
            if turn.abs() > 360.0 {
                return Err(bad(c, "`turn`, the rows' direction, is degrees from -360 to 360"));
            }
            grid(&outline, spacing, turn, flag(c, p, "stagger")?, inset).map_err(|e| bad(c, e))?
        }
        other => return Err(bad(c, format!("`pattern` is random or grid, not `{other}`"))),
    };
    let places: Vec<(P2, f64)> = places.into_iter().map(|q| (q, 0.0)).collect();
    place(s, c, &places, &kinds, &on, &mut rng, "Scatter")
}

/// The `hedge` command.
pub fn hedge(s: &mut Session, p: &Value) -> Result<Value, String> {
    let c = "hedge";
    only(
        c,
        p,
        &[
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
        ],
    )?;
    let m = &s.model;
    // The plant: a family by its name, or {family, type}.
    let plant = match p.get("plant") {
        Some(Value::String(_)) => kind(c, m, "plant", &json!({"family": p["plant"]}))?,
        Some(v @ Value::Object(o)) if !o.contains_key("weight") => kind(c, m, "plant", v)?,
        _ => return Err(bad(c, "give `plant`: a family's name, or {family, type}")),
    };
    // How old or how high each stands, as `component` takes them; one that isn't said, null or 0, is left out.
    let mut sizes = Vec::new();
    for key in ["age", "planted_height"] {
        match p.get(key) {
            v if absent(v) => {}
            Some(v) => match v.as_f64().filter(|x| x.is_finite() && *x >= 0.0) {
                Some(x) if x > 0.0 => sizes.push((key, x)),
                Some(_) => {}
                None => return Err(bad(c, format!("`{key}` is a number from 0, not {v}"))),
            },
            None => {}
        }
    }
    let on = Standing { sizes, ..standing(c, m, p, true)? };
    let path = points(c, p, "line")?;
    // A plant every `spacing` mm, or `density` of them a metre.
    let step = match (num(c, p, "spacing")?, num(c, p, "density")?) {
        (Some(x), None) if x.is_finite() && (MIN_SPACING..=MAX_COORD).contains(&x) => x,
        (None, Some(d)) if (MIN_DENSITY..=MAX_DENSITY).contains(&d) => 1000.0 / d,
        (Some(_), None) => return Err(bad(c, format!("`spacing` is mm, {MIN_SPACING} at least"))),
        (None, Some(_)) => return Err(bad(c, format!("`density` is plants a metre, {MIN_DENSITY} to {MAX_DENSITY}"))),
        _ => return Err(bad(c, "give `spacing`, mm between two plants, or `density`, plants a metre, one of them")),
    };
    let rows = match p.get("rows") {
        v if absent(v) => 1,
        Some(v) => v.as_u64().filter(|n| (1..=MAX_ROWS).contains(n)).ok_or_else(|| bad(c, format!("`rows` is 1 to {MAX_ROWS}")))?,
        None => 1,
    };
    let stagger = flag(c, p, "stagger")?;
    let mut rng = Rng::new(seed(c, p)?);
    let mut places: Vec<(P2, f64)> = Vec::new();
    for row in 0..rows {
        // Rows a spacing apart, the middle of them on the line; every other one half a place on when staggered.
        let aside = (row as f64 - (rows - 1) as f64 / 2.0) * step;
        let start = if stagger && row % 2 == 1 { step / 2.0 } else { 0.0 };
        for (q, way) in line(&path, step, start) {
            let (sin, cos) = way.to_radians().sin_cos();
            places.push((P2(q.0 - sin * aside, q.1 + cos * aside), way));
            if places.len() > MAX_SCATTER {
                break;
            }
        }
    }
    let label = match &plant.type_name {
        Some(t) => format!("Hedge – {} {t}", plant.family),
        None => format!("Hedge – {}", plant.family),
    };
    place(s, c, &places, &[plant], &on, &mut rng, &label)
}
