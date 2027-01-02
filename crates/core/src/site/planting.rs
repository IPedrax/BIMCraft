//! Planting areas ([planting](../../../../docs/areas/planting.md#planting-areas)): a boundary planted with a mix of
//! plants at a density. Its plants are not kept: where each stands is worked out from the area's seed, the same each
//! time, no two nearer than a share of their mean spacing, each of a plant of the mix by its share. They are drawn and
//! counted, and `planting_area {id, bake: true}` makes them components when each is to be edited by itself.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

use serde_json::{Value, json};

use crate::commands::{absent, bad, flag, level_param, num, only, points, run_component, string};
use crate::engine::Session;
use crate::family::Category;
use crate::geom::{self, P2};
use crate::ids::Guid;
use crate::model::{Component, Element, Id, MAX_COORD, Model, PlantShare, PlantingArea};
use crate::plants::generic;
use crate::site::ground::{Ground, toposolid_opt};
use crate::site::scatter::{MAX_DENSITY, MAX_MIX, MIN_DENSITY, Rng};

/// The most plants an area holds.
pub const MAX_PLANTS: usize = 50_000;
/// The most plants an area shows each as its own shape in a 3D view, and each with its own outline in a plan: over
/// this, a 3D view shows the bed as one mass as tall as its plants, and a plan the simple symbol.
pub const MAX_SHAPES: usize = 2_000;
pub const MAX_OUTLINES: usize = 400;
/// The most plants an area draws each with its canopy's round in a plan: over this, each is its centre mark alone.
pub const MAX_CIRCLES: usize = 5_000;
/// The share of the mean spacing (1 over the root of the density) no two plants stand nearer than: a drawing's
/// choice, low enough that the area always takes its count.
pub const APART: f64 = 0.7;
/// How far the shares of a mix may be off 100 %.
pub const SHARE_SLACK: f64 = 0.01;
const TRIES: usize = 100;

/// How many plants area `a` holds: its area by its density, to the nearest one.
pub fn count(a: &PlantingArea) -> usize {
    let n = geom::area(&a.boundary).abs() / 1e6 * a.density;
    if n.is_finite() && n > 0.0 { n.round() as usize } else { 0 }
}

/// How many of each plant of its mix: its count shared by their shares, what is left over going to the largest
/// remainders, so each is within one plant of its share and together they are the count.
pub fn counts(a: &PlantingArea) -> Vec<usize> {
    let n = count(a);
    let total: f64 = a.mix.iter().map(|s| s.share.max(0.0)).sum();
    if total <= 0.0 {
        return vec![0; a.mix.len()];
    }
    let exact: Vec<f64> = a.mix.iter().map(|s| n as f64 * s.share.max(0.0) / total).collect();
    let mut out: Vec<usize> = exact.iter().map(|x| x.floor() as usize).collect();
    let mut order: Vec<usize> = (0..out.len()).collect();
    order.sort_by(|i, j| (exact[*j] - exact[*j].floor()).total_cmp(&(exact[*i] - exact[*i].floor())).then(i.cmp(j)));
    let mut left = n.saturating_sub(out.iter().sum());
    for i in order.into_iter().cycle().take(left.min(out.len().max(1) * 2)) {
        if left == 0 {
            break;
        }
        out[i] += 1;
        left -= 1;
    }
    out
}

/// One plant of an area: where it stands, which of the mix it is, and how it is turned, degrees.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    pub at: P2,
    pub of: usize,
    pub angle: f64,
}

type Key = (Vec<(u64, u64)>, u64, u64, Vec<u64>);

fn cache() -> &'static Mutex<HashMap<Key, Arc<Vec<Place>>>> {
    static CACHE: OnceLock<Mutex<HashMap<Key, Arc<Vec<Place>>>>> = OnceLock::new();
    CACHE.get_or_init(Default::default)
}

/// Where area `a`'s plants stand, worked out from its boundary, density, seed and mix alone, so the same each time and
/// in every copy of the project. Kept from one asking to the next while those stay as they are.
pub fn places(a: &PlantingArea) -> Arc<Vec<Place>> {
    let key: Key = (
        a.boundary.iter().map(|p| (p.0.to_bits(), p.1.to_bits())).collect(),
        a.density.to_bits(),
        a.seed,
        a.mix.iter().map(|s| s.share.to_bits()).collect(),
    );
    if let Some(found) = cache().lock().ok().and_then(|c| c.get(&key).cloned()) {
        return found;
    }
    let made = Arc::new(derive(a));
    if let Ok(mut c) = cache().lock() {
        if c.len() >= 64 {
            c.clear();
        }
        c.insert(key, made.clone());
    }
    made
}

fn derive(a: &PlantingArea) -> Vec<Place> {
    let n = count(a).min(MAX_PLANTS);
    let ring = &a.boundary;
    let tris = geom::triangulate(ring);
    if n == 0 || tris.is_empty() || !(a.density.is_finite() && a.density > 0.0) {
        return Vec::new();
    }
    // A place in the area at random: a triangle of it by its size, and a point of that triangle.
    let corners = |t: &[usize; 3]| -> Option<[P2; 3]> { Some([*ring.get(t[0])?, *ring.get(t[1])?, *ring.get(t[2])?]) };
    let sizes: Vec<f64> = tris.iter().map(|t| corners(t).map_or(0.0, |c| geom::area(&c).abs())).collect();
    let whole: f64 = sizes.iter().sum();
    if !(whole.is_finite() && whole > 0.0) {
        return Vec::new();
    }
    let mut rng = Rng::new(a.seed ^ 0x504C_414E_5453);
    let anywhere = |rng: &mut Rng| -> P2 {
        let mut pick = rng.unit() * whole;
        let mut chosen = tris.len() - 1;
        for (i, s) in sizes.iter().enumerate() {
            pick -= s;
            if pick < 0.0 {
                chosen = i;
                break;
            }
        }
        let [p, q, r] = tris.get(chosen).and_then(corners).unwrap_or([P2(0.0, 0.0); 3]);
        let (mut u, mut v) = (rng.unit(), rng.unit());
        if u + v > 1.0 {
            (u, v) = (1.0 - u, 1.0 - v);
        }
        P2(p.0 + (q.0 - p.0) * u + (r.0 - p.0) * v, p.1 + (q.1 - p.1) * u + (r.1 - p.1) * v)
    };
    // No two nearer than `apart`, found by the cells of a grid that wide; and none nearer the edge than half of it, as if
    // the edge were a neighbour, so the plants along it are planted in from it as a planting plan sets them out.
    let apart = APART * 1000.0 / a.density.sqrt();
    let edges: Vec<(P2, P2)> = geom::ring_edges(ring).collect();
    let off_edge = |q: P2| {
        edges.iter().all(|(p, r)| {
            let d = *r - *p;
            let len = d.dot(d);
            let t = if len > 0.0 { ((q - *p).dot(d) / len).clamp(0.0, 1.0) } else { 0.0 };
            let foot = *p + d * t;
            (q.0 - foot.0).hypot(q.1 - foot.1) >= apart / 2.0
        })
    };
    let cell = |q: P2| ((q.0 / apart).floor() as i64, (q.1 / apart).floor() as i64);
    let mut grid: HashMap<(i64, i64), Vec<P2>> = HashMap::new();
    let mut at: Vec<P2> = Vec::with_capacity(n);
    // Each the first clear place of up to TRIES, else the roomiest of them: in from the edge first, then farthest from
    // the plants round it.
    for _ in 0..n {
        let room = |q: P2| -> (bool, f64) {
            let (cx, cy) = cell(q);
            let mut least = apart;
            for dx in -1..=1 {
                for dy in -1..=1 {
                    for o in grid.get(&(cx + dx, cy + dy)).map_or(&[][..], Vec::as_slice) {
                        least = least.min((o.0 - q.0).hypot(o.1 - q.1));
                    }
                }
            }
            (off_edge(q), least)
        };
        let mut best: Option<(P2, (bool, f64))> = None;
        for _ in 0..TRIES {
            let q = anywhere(&mut rng);
            let r = room(q);
            if best.is_none_or(|(_, b)| (r.0, r.1) > (b.0, b.1)) {
                best = Some((q, r));
            }
            if r.0 && r.1 >= apart {
                break;
            }
        }
        let Some((q, _)) = best else { continue };
        grid.entry(cell(q)).or_default().push(q);
        at.push(q);
    }
    // Which of the mix each is: as many of each as its share gives, dealt over the places in an order of the seed's.
    let mut of: Vec<usize> = counts(a).iter().enumerate().flat_map(|(i, c)| std::iter::repeat_n(i, *c)).collect();
    for i in (1..of.len()).rev() {
        let j = (rng.unit() * (i + 1) as f64) as usize;
        of.swap(i, j.min(i));
    }
    at.into_iter().zip(of).map(|(at, of)| Place { at, of, angle: (rng.unit() * 3600.0).floor() / 10.0 }).collect()
}

/// What the views, a schedule and an export need of an element whose plants are worked out and not kept, a planting area
/// or a hedge ([`crate::site::hedge`]): the plants it is planted with, and where each stands.
#[derive(Clone, Debug)]
pub struct Bed {
    pub name: String,
    pub level: Guid,
    /// The toposolid they stand on.
    pub host: Option<Guid>,
    pub offset: f64,
    pub mix: Vec<PlantShare>,
    pub places: Arc<Vec<Place>>,
}

impl Bed {
    /// What `e` is planted with, when it is one of these.
    pub fn of(e: &Element) -> Option<Bed> {
        match e {
            Element::PlantingArea(a) => {
                Some(Bed { name: a.name.clone(), level: a.level, host: a.host, offset: a.offset, mix: a.mix.clone(), places: places(a) })
            }
            Element::Hedge(h) => Some(crate::site::hedge::bed(h)),
            _ => None,
        }
    }
}

/// Bed `a`'s plants as the components they would be: each of its family and type, on its ground where it is on one, else at its
/// height over its level. As many as its places, in their order.
pub fn plants(m: &Model, a: &Bed) -> Vec<Component> {
    let base = m.elevation(a.level);
    let ground = a.host.and_then(|g| m.elements.id(g)).map(|id| Ground::of(m, Some(id)));
    a.places
        .iter()
        .filter_map(|p| {
            let share = a.mix.get(p.of)?;
            let z = ground.as_ref().and_then(|g| g.height(p.at)).map_or(a.offset, |z| z - base + a.offset);
            Some(Component { at: p.at, angle: p.angle, offset: z, ..one(m, a.level, share) })
        })
        .collect()
}

/// A plant of `share` of a mix as the component it would be, standing on `level` at the project's zero: its family and type,
/// and its age or planted height where the share says one and its family has the parameter.
pub fn one(m: &Model, level: Guid, share: &PlantShare) -> Component {
    let f = m.families.get(&share.family);
    let has = |name: &str| f.is_some_and(|f| f.parameters.iter().any(|p| p.name == name));
    let params = [(generic::AGE, share.age), (generic::PLANTED_HEIGHT, share.planted_height)]
        .into_iter()
        .filter_map(|(name, v)| Some((name.to_string(), json!(v.filter(|_| has(name))?))))
        .collect();
    Component {
        adaptive: None,
        family: share.family.clone(),
        type_name: share.type_name.clone(),
        level,
        at: P2(0.0, 0.0),
        angle: 0.0,
        offset: 0.0,
        mirrored: false,
        tilt: None,
        params,
        host: None,
        panel: None,
        void_cuts: Vec::new(),
        top_level: None,
        top_offset: 0.0,
        face_paint: Vec::new(),
        fitting: None,
        in_box: None,
        hangs: None,
    }
}

/// How high and how wide a plant of `share` is drawn, mm: at its age or its planted height, else its mature size.
pub fn size(m: &Model, level: Guid, share: &PlantShare) -> Option<(f64, f64)> {
    let f = m.families.get(&share.family)?;
    Some(match generic::shown(m, f, &one(m, level, share)) {
        Some(s) => (s.height, s.spread),
        None => generic::mature(m, f, &share.type_name).0,
    })
}

/// What makes plant `index` of the area whose GUID is `area` its own: the seed its plan outline is drawn from.
pub fn seed_of(area: Guid, index: usize) -> Guid {
    Guid::from_u128(area.as_u128() ^ (index as u128 + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15_F39C_C060_5CED_C835))
}

/// What the model's rules ask of planting area `a` (`who`, as an error names it).
pub fn check(m: &Model, who: &str, a: &PlantingArea) -> Result<(), String> {
    if !(a.density.is_finite() && (MIN_DENSITY..=MAX_DENSITY).contains(&a.density)) {
        return Err(format!("{who}: its density is {MIN_DENSITY} to {MAX_DENSITY} plants a m², not {}", a.density));
    }
    if !(a.offset.is_finite() && a.offset.abs() <= MAX_COORD) {
        return Err(format!("{who}: its offset is mm over its ground or its level"));
    }
    if a.mix.is_empty() || a.mix.len() > MAX_MIX {
        return Err(format!("{who}: its mix is 1 to {MAX_MIX} plants"));
    }
    for (i, s) in a.mix.iter().enumerate() {
        let f = m.families.get(&s.family).ok_or_else(|| format!("{who}: family `{}` of its mix doesn't exist", s.family))?;
        if f.category != Category::Planting {
            return Err(format!("{who}: family `{}` of its mix is no planting family", s.family));
        }
        if !f.types.contains_key(&s.type_name) {
            return Err(format!("{who}: family `{}` has no type `{}`", s.family, s.type_name));
        }
        if !(s.share.is_finite() && s.share > 0.0 && s.share <= 100.0) {
            return Err(format!("{who}: the share of `{}: {}` is over 0 and up to 100 %, not {}", s.family, s.type_name, s.share));
        }
        // One type may stand at several ages, each a share of its own.
        let alike = |o: &PlantShare| PlantShare { share: s.share, ..o.clone() } == *s;
        if a.mix.iter().take(i).any(alike) {
            return Err(format!("{who}: `{}: {}` is in its mix twice: give it one share", s.family, s.type_name));
        }
        generic::check_component(&format!("{who}: `{}: {}`", s.family, s.type_name), f, &one(m, a.level, s))?;
    }
    let total: f64 = a.mix.iter().map(|s| s.share).sum();
    if (total - 100.0).abs() > SHARE_SLACK {
        return Err(format!("{who}: the shares of its mix add up to {total} %, not 100"));
    }
    if let Some(g) = a.host
        && !matches!(m.elements.id(g).and_then(|id| m.elements.get(id)), Some(Element::Toposolid(_)))
    {
        return Err(format!("{who}: its host is a toposolid, and element {} is none", m.shown(g)));
    }
    let n = count(a);
    if n > MAX_PLANTS {
        return Err(format!("{who} would hold {n} plants: lower its density or split it (an area holds up to {MAX_PLANTS})"));
    }
    Ok(())
}

/// What a command tells of area `a`: its size, its plants by type, and where they stand when `places` asks.
pub fn told(m: &Model, a: &PlantingArea, extra: &mut serde_json::Map<String, Value>) {
    extra.insert("area_m2".into(), json!(crate::commands::m2(geom::area(&a.boundary).abs())));
    extra.insert("count".into(), json!(count(a)));
    let by: Vec<Value> = a
        .mix
        .iter()
        .zip(counts(a))
        .map(|(s, n)| {
            let mut row = json!({"family": s.family, "type": s.type_name, "share": s.share, "count": n});
            for (key, v) in [("age", s.age), ("planted_height", s.planted_height)] {
                if let Some(v) = v {
                    row[key] = json!(v);
                }
            }
            row
        })
        .collect();
    extra.insert("plants".into(), json!(by));
    extra.insert("spacing".into(), json!(crate::commands::hundredth(1000.0 / a.density.sqrt())));
    if let Some(id) = a.host.and_then(|g| m.elements.id(g)) {
        extra.insert("host_element".into(), json!(m.guid(id)));
    }
}

/// A number of `v` over 0, `key` of command `c`: none where it is left out, null or 0, which says none.
pub(crate) fn said(c: &str, key: &str, v: Option<&Value>) -> Result<Option<f64>, String> {
    match v {
        v if absent(v) => Ok(None),
        Some(v) => match v.as_f64().filter(|x| x.is_finite() && *x >= 0.0) {
            Some(x) => Ok((x > 0.0).then_some(x)),
            None => Err(bad(c, format!("`{key}` is a number from 0 (not said), not {v}"))),
        },
        None => Ok(None),
    }
}

/// `mix`: [{family, type?, share?, age?, planted_height?}, …], or `plant` alone, one family's type: the plants of an area,
/// their shares 100 % together (left out, shared evenly).
fn mix(c: &str, m: &Model, p: &Value) -> Result<Option<Vec<PlantShare>>, String> {
    let one = |v: &Value| -> Result<(PlantShare, Option<f64>), String> {
        let o = v.as_object().ok_or_else(|| bad(c, format!("`mix` lists {{family, type?, share?, age?, planted_height?}}, not {v}")))?;
        if let Some(other) = o.keys().find(|k| !["family", "type", "share", "age", "planted_height"].contains(&k.as_str())) {
            return Err(bad(c, format!("`mix`: `{other}` isn't one of family, type, share, age, planted_height")));
        }
        let family = o.get("family").and_then(Value::as_str).ok_or_else(|| bad(c, "`mix`: each needs its `family`"))?.to_string();
        let f =
            m.families.get(&family).ok_or_else(|| bad(c, format!("no family `{family}`; `plant` makes a plant's type ready to place")))?;
        if f.category != Category::Planting {
            return Err(bad(c, format!("family `{family}` is no planting family")));
        }
        let ty = match o.get("type").filter(|v| !v.is_null()) {
            Some(Value::String(t)) if f.types.contains_key(t) => t.clone(),
            Some(t) => return Err(bad(c, format!("family `{family}` has no type {t}"))),
            None => f.types.keys().next().cloned().ok_or_else(|| bad(c, format!("family `{family}` has no type")))?,
        };
        let share = match o.get("share").filter(|v| !v.is_null()) {
            Some(v) => Some(
                v.as_f64()
                    .filter(|s| s.is_finite() && *s > 0.0 && *s <= 100.0)
                    .ok_or_else(|| bad(c, format!("`mix`: a `share` is over 0 and up to 100 %, not {v}")))?,
            ),
            None => None,
        };
        let (age, planted_height) = (said(c, "age", o.get("age"))?, said(c, "planted_height", o.get("planted_height"))?);
        Ok((PlantShare { family, type_name: ty, share: 0.0, age, planted_height }, share))
    };
    let list = match (p.get("mix"), p.get("plant")) {
        (v, w) if absent(v) && absent(w) => return Ok(None),
        (Some(Value::Array(list)), w) if absent(w) && !list.is_empty() && list.len() <= MAX_MIX => {
            list.iter().map(one).collect::<Result<Vec<_>, _>>()?
        }
        (v, Some(w)) if absent(v) => vec![one(&if w.is_string() { json!({"family": w}) } else { w.clone() })?],
        (Some(Value::Array(_)), _) => return Err(bad(c, format!("`mix` lists 1 to {MAX_MIX} plants, and `plant` is given without it"))),
        _ => return Err(bad(c, "`mix` is [{family, type?, share?}, …]: the plants of the area")),
    };
    // Shares left out take what the others leave, evenly.
    let given: f64 = list.iter().filter_map(|(_, s)| *s).sum();
    let open = list.iter().filter(|(_, s)| s.is_none()).count();
    if open > 0 && given >= 100.0 {
        return Err(bad(c, "`mix`: the shares given leave nothing for the plants with none"));
    }
    let each = if open > 0 { (100.0 - given) / open as f64 } else { 0.0 };
    Ok(Some(list.into_iter().map(|(plant, s)| PlantShare { share: s.unwrap_or(each), ..plant }).collect()))
}

/// The `planting_area` command.
pub fn planting_area(s: &mut Session, p: &Value) -> Result<Value, String> {
    let c = "planting_area";
    only(
        c,
        p,
        &[
            "id",
            "name",
            "boundary",
            "sketch",
            "mix",
            "plant",
            "density",
            "spacing",
            "seed",
            "host",
            "level",
            "offset",
            "bake",
            "places",
            "age",
            "planted_height",
        ],
    )?;
    let m = &s.model;
    let existing = match p.get("id") {
        v if absent(v) => None,
        Some(v) => {
            let id = crate::commands::element_id(c, m, v)?;
            match m.elements.get(id) {
                Some(Element::PlantingArea(a)) => Some((id, a.clone())),
                _ => return Err(bad(c, format!("element {id} is no planting area"))),
            }
        }
        None => None,
    };
    let density = match (num(c, p, "density")?, num(c, p, "spacing")?) {
        (Some(_), Some(_)) => return Err(bad(c, "give `density`, plants a m², or `spacing`, mm between them, not both")),
        (Some(d), None) => Some(d),
        (None, Some(sp)) if sp.is_finite() && sp > 0.0 => Some(1e6 / (sp * sp)),
        (None, Some(sp)) => return Err(bad(c, format!("`spacing` is mm between plants, over 0, not {sp}"))),
        (None, None) => None,
    };
    let seed = match p.get("seed") {
        v if absent(v) => None,
        Some(v) => {
            Some(v.as_u64().filter(|x| *x <= (1u64 << 53)).ok_or_else(|| bad(c, format!("`seed` is a whole number from 0, not {v}")))?)
        }
        None => None,
    };
    // Sketched (the desktop's Planting Area tool), the boundary is its lines solved; an area is one ring.
    let boundary = match crate::commands::sketched(c, p, "", &[])? {
        Some(_) if !absent(p.get("boundary")) => return Err(bad(c, "give the area as `sketch` or `boundary`, not both")),
        Some((r, _)) if r.holes.is_empty() => {
            let mut ring = r.outer;
            if ring.len() > 3 && ring.first() == ring.last() {
                ring.pop();
            }
            Some(ring)
        }
        Some(_) => return Err(bad(c, "the sketch has a loop inside its outline; a planting area is one ring: draw it without")),
        None if absent(p.get("boundary")) => None,
        None => Some(points(c, p, "boundary")?),
    };
    let named = string(c, p, "name")?;
    let mixed = mix(c, m, p)?;
    let offset = num(c, p, "offset")?;
    let host = if absent(p.get("host")) { None } else { toposolid_opt(c, m, p, "host")? };
    let bake = flag(c, p, "bake")?;
    let sizes = (said(c, "age", p.get("age"))?, said(c, "planted_height", p.get("planted_height"))?);
    let fresh = mixed.is_some();
    let (id, mut area) = match existing {
        Some((id, mut a)) => {
            if let Some(b) = boundary {
                a.boundary = b;
            }
            if let Some(x) = mixed {
                a.mix = x;
            }
            if let Some(d) = density {
                a.density = d;
            }
            if let Some(x) = seed {
                a.seed = x;
            }
            if let Some(x) = offset {
                a.offset = x;
            }
            if let Some(n) = named {
                a.name = n;
            }
            if let Some(h) = host {
                a.host = Some(m.guid(h));
            } else if p.get("host").is_some_and(Value::is_null) {
                a.host = None;
            }
            if !absent(p.get("level")) {
                a.level = level_param(c, m, p, "level")?;
            }
            (Some(id), a)
        }
        None => {
            let boundary = boundary.ok_or_else(|| bad(c, "`boundary` [[x, y], …] is required: the area planted"))?;
            let mix = mixed.ok_or_else(|| {
                bad(c, "give `mix` [{family, type?, share?}, …] or `plant`: what is planted (`plant` makes a plant's type)")
            })?;
            let density = density.ok_or_else(|| bad(c, "give `density`, plants a m², or `spacing`, mm between them"))?;
            let level = match (absent(p.get("level")), host.and_then(|h| m.elements.get(h))) {
                (true, Some(Element::Toposolid(t))) => t.level,
                _ => level_param(c, m, p, "level")?,
            };
            let a = PlantingArea {
                name: named.unwrap_or_default(),
                level,
                boundary,
                host: host.map(|h| m.guid(h)),
                offset: offset.unwrap_or(0.0),
                mix,
                density,
                seed: seed.unwrap_or(1),
            };
            (None, a)
        }
    };
    // The area's own age or planted height: of every plant the mix given says neither of; of all of them where no mix is
    // given, and null of them none.
    for s in &mut area.mix {
        if fresh && (s.age.is_some() || s.planted_height.is_some()) {
            continue;
        }
        if p.get("age").is_some() {
            s.age = sizes.0;
        }
        if p.get("planted_height").is_some() {
            s.planted_height = sizes.1;
        }
    }
    // Refused here with the count, before anything is worked out for it.
    let n = count(&area);
    if n > MAX_PLANTS {
        let who = if area.name.is_empty() { "the planting area".to_string() } else { format!("planting area `{}`", area.name) };
        return Err(bad(c, format!("{who} would hold {n} plants: lower its density or split it (an area holds up to {MAX_PLANTS})")));
    }
    if bake {
        let first = area.mix.first().map_or("", |x| x.type_name.as_str());
        let label = format!("Planting – {first}");
        return match Bed::of(&Element::PlantingArea(area)) {
            Some(bed) => baked(s, c, id, &bed, &label),
            None => Err(bad(c, "the area holds no plant to make")),
        };
    }
    let id = match id {
        Some(id) => {
            if let Some(Element::PlantingArea(a)) = s.model_mut().elements.get_mut(id) {
                *a = area;
            }
            id
        }
        None => s.model_mut().insert(Element::PlantingArea(area)),
    };
    let m = &s.model;
    let mut out = crate::commands::element_json(m, id);
    if flag(c, p, "places")?
        && let Some(bed) = m.elements.get(id).and_then(Bed::of)
        && let Some(o) = out.as_object_mut()
    {
        o.insert("places".into(), places_json(&bed));
    }
    Ok(out)
}

/// Where each of `bed`'s plants stands, as a command tells it.
pub(crate) fn places_json(bed: &Bed) -> Value {
    let h = crate::commands::hundredth;
    bed.places.iter().map(|q| json!({"at": [h(q.at.0), h(q.at.1)], "of": q.of, "angle": q.angle})).collect()
}

/// `bed`'s plants made components, in one model group named as it is, else `label`, and the element itself gone: each is
/// from then on its own.
pub(crate) fn baked(s: &mut Session, c: &str, id: Option<Id>, area: &Bed, label: &str) -> Result<Value, String> {
    let all = plants(&s.model, area);
    if all.is_empty() {
        return Err(bad(c, "it holds no plant to make: it is planted too thinly for its size"));
    }
    if all.len() > crate::site::scatter::MAX_SCATTER * 5 {
        let n = all.len();
        return Err(bad(
            c,
            format!(
                "{n} plants are more than the {} one call makes components of: bake a smaller one",
                crate::site::scatter::MAX_SCATTER * 5
            ),
        ));
    }
    if let Some(id) = id {
        s.model_mut().elements.remove(id);
    }
    let mut ids: Vec<Id> = Vec::with_capacity(all.len());
    for one in &all {
        let mut p = json!({"family": one.family, "type": one.type_name, "at": one.at, "level": one.level, "angle": one.angle, "offset": crate::commands::hundredth(one.offset)});
        for (key, name) in [("age", generic::AGE), ("planted_height", generic::PLANTED_HEIGHT)] {
            if let Some(v) = one.params.get(name) {
                p[key] = v.clone();
            }
        }
        let r = run_component(s, &p)?;
        ids.push(serde_json::from_value(r["id"].clone()).map_err(|_| bad(c, "a component came back with no id"))?);
    }
    let wanted = if area.name.is_empty() { label.to_string() } else { area.name.clone() };
    let name = crate::groups::commands::free_model_name(&s.model, &wanted);
    let g = crate::groups::commands::create_group(s, &json!({"ids": ids, "name": name, "level": area.level}))?;
    Ok(json!({"baked": true, "ids": ids, "count": ids.len(), "group": g["id"], "group_name": name}))
}
