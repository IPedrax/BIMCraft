//! `route` and `generate_layout` (R-8, Revit's Generate Layout and more): a way from a port to another (or onto a run's
//! side) round what may not be crossed, found by A* (`routing::astar`), and ways to join several components' connectors
//! (`routing::layout`, and a tree grown round obstacles). Either replies what it found and, asked to `apply`, builds it as
//! runs, which the solver step after the command fits with elbows, tees and transitions.

use super::{R, Session, Value, absent, bad, element_id, flag, json, num, only, string};
use crate::model::{Element, Id, Justify, Model, Run, TOL};
use crate::routing::astar::{self, Ask, Costs, Found, Goal};
use crate::routing::dwv::PipeSlopes;
use crate::routing::layout::{self, Solution};
use crate::routing::{Carrier, Size, preference};
use crate::view3d::P3;

/// The most components one `generate_layout` joins.
pub const MAX_LAYOUT_IDS: usize = 200;
/// The most points one polyline built may have.
const MAX_BUILT: usize = 10_000;
/// The clearance round a run by default (mm): a method's default, which `clearance_mm` changes.
const CLEARANCE: f64 = 25.0;
/// The greatest clearance asked (mm).
const MAX_CLEARANCE: f64 = 2000.0;
/// The greatest weight of any cost.
const MAX_COST: f64 = 1e7;
/// How far a perimeter is pulled in from the box round the components by default (mm).
const INSET: f64 = 300.0;
/// How far a network's other mains lie either side of the middle one, at least (mm).
const MAIN_OFFSET: f64 = 300.0;

/// Where a route starts or ends, worked out.
#[derive(Clone, Debug)]
pub(crate) struct End {
    pub at: P3,
    pub out: Option<P3>,
    pub owner: Option<Id>,
    /// A component connector's size (DN).
    pub size: Option<f64>,
    /// The run it is of or lands on: its level, type, size and system are the route's by default.
    pub run: Option<Run>,
    /// A run's side: its axis and how far from its ends a branch may land.
    pub side: Option<(P3, P3, f64)>,
    pub level: Option<crate::ids::Guid>,
}

fn point3(c: &str, v: &Value, what: &str) -> Result<P3, String> {
    let a = v.as_array().filter(|a| a.len() == 3).ok_or_else(|| bad(c, format!("`{what}` is [x, y, z] in mm")))?;
    let mut p = [0.0; 3];
    for (k, x) in a.iter().enumerate() {
        let x = x.as_f64().filter(|x| x.is_finite() && x.abs() <= crate::model::MAX_COORD);
        p[k] = x.ok_or_else(|| bad(c, format!("`{what}` holds finite numbers within {} mm", crate::model::MAX_COORD)))?;
    }
    Ok(p)
}

/// A port: `{at: [x, y, z]}`, `{id, connector?}` of a component, `{id, end: start|end}` of a run, or, where `side` is
/// allowed, `{id}` of a run, onto its side. A component's connector, unless named, is its first of the carrier carrying
/// `prefer` (the route's system's classification), else its first of the carrier.
pub(crate) fn port(
    c: &str,
    m: &Model,
    v: Option<&Value>,
    what: &str,
    carrier: Carrier,
    side: bool,
    prefer: Option<&str>,
) -> Result<End, String> {
    let v =
        v.filter(|v| v.is_object()).ok_or_else(|| bad(c, format!("`{what}` is {{at: [x, y, z]}}, {{id, connector?}} or {{id, end}}")))?;
    only(c, v, &["at", "id", "connector", "end"]).map_err(|e| bad(c, format!("`{what}`: {e}")))?;
    let none = End { at: [0.0; 3], out: None, owner: None, size: None, run: None, side: None, level: None };
    if let Some(at) = v.get("at").filter(|x| !absent(Some(*x))) {
        if v.get("id").is_some_and(|x| !x.is_null()) {
            return Err(bad(c, format!("`{what}` is either a point `at` or an element `id`")));
        }
        return Ok(End { at: point3(c, at, &format!("{what}.at"))?, ..none });
    }
    let id = element_id(c, m, v.get("id").unwrap_or(&Value::Null))?;
    let e = m.elements.get(id).ok_or_else(|| bad(c, format!("no element {id}")))?;
    if let Some((k, r)) = preference::routed(e) {
        if k != carrier {
            return Err(bad(c, format!("`{what}` {id} is a {}, and this route is of {}s", k.noun(), carrier.noun())));
        }
        let g = m.run_geom(e).ok_or_else(|| bad(c, format!("run {id} has no line")))?;
        let len = crate::routing::fitting::dist(g.a, g.b);
        if len <= TOL {
            return Err(bad(c, format!("run {id} has no length")));
        }
        let along = crate::view3d::unit(crate::view3d::sub(g.b, g.a));
        let base = End { owner: Some(id), run: Some(r.clone()), level: Some(r.level), ..none.clone() };
        return match string(c, v, "end")?.as_deref() {
            Some("start") => Ok(End { at: g.a, out: Some(along.map(|x| -x)), ..base }),
            Some("end") => Ok(End { at: g.b, out: Some(along), ..base }),
            Some(o) => Err(bad(c, format!("`{what}.end` is start or end, not `{o}`"))),
            None if side => {
                let margin = (2.0 * g.width.max(g.depth)).min(len / 2.0);
                Ok(End { at: astar::nearest_on(g.a, g.b, g.a), side: Some((g.a, g.b, margin)), ..base })
            }
            None => Err(bad(c, format!("`{what}` names run {id}: say which `end` (start or end) it starts from"))),
        };
    }
    let Element::Component(comp) = e else {
        return Err(bad(c, format!("`{what}` {id} is neither a component with a connector nor a {}", carrier.noun())));
    };
    let placed = m.component_connectors(comp);
    let mine: Vec<usize> = placed
        .iter()
        .enumerate()
        .filter(|(_, (cv, at, d))| cv.kind.carrier() == Some(carrier) && at.is_some() && d.is_some())
        .map(|(k, _)| k)
        .collect();
    let k = match v.get("connector").filter(|x| !absent(Some(*x))) {
        None => *mine
            .iter()
            .find(|k| prefer.is_some_and(|d| placed[**k].0.domain.is_some_and(|x| x.word() == d)))
            .or_else(|| mine.first())
            .ok_or_else(|| bad(c, format!("component {id} has no {} connector", carrier.noun())))?,
        Some(x) => {
            let k =
                x.as_u64().and_then(|k| usize::try_from(k).ok()).ok_or_else(|| bad(c, format!("`{what}.connector` is a place from 0")))?;
            if !mine.contains(&k) {
                let have: Vec<String> = mine.iter().map(ToString::to_string).collect();
                return Err(bad(
                    c,
                    format!("connector {k} of component {id} is no {} connector: it has {}", carrier.noun(), have.join(", ")),
                ));
            }
            k
        }
    };
    let (cv, at, d) = &placed[k];
    let (Some(at), Some(d)) = (*at, *d) else { return Err(bad(c, "the connector has no place")) };
    Ok(End { at, out: Some(d), owner: Some(id), size: cv.size, level: Some(comp.level), ..none })
}

/// What a route is of: its carrier, type, size, system, and the section's outside size.
pub(crate) struct Kind {
    pub carrier: Carrier,
    /// The category of the runs it makes: the carrier's, or an irrigation pipe's for a type only irrigation pipes have.
    pub category: &'static str,
    pub type_name: String,
    pub size: Option<Size>,
    pub system: String,
    pub outer: f64,
    pub dn: f64,
}

fn kind(c: &str, m: &Model, p: &Value, ends: &[&End], carrier: Carrier) -> Result<Kind, String> {
    let runs: Vec<&Run> = ends.iter().filter_map(|e| e.run.as_ref()).collect();
    let type_name = match string(c, p, "type")? {
        Some(t) => t,
        None => runs
            .first()
            .map(|r| r.type_name.clone())
            .ok_or_else(|| bad(c, format!("give the `type` of {} to route", carrier.category())))?,
    };
    let cat = carrier.run_category(m, &type_name);
    let t = m.types.runs.get(cat).and_then(|ts| ts.get(&type_name)).ok_or_else(|| {
        let have: Vec<String> = m.types.runs.get(cat).map(|ts| ts.keys().cloned().collect()).unwrap_or_default();
        bad(c, format!("no {cat} type `{type_name}`: there are {}", have.join(", ")))
    })?;
    let size = match p.get("size").filter(|v| !absent(Some(*v))) {
        Some(v) => {
            let s = Size::parse(v).map_err(|e| bad(c, e))?;
            preference::check_size(m, cat, &type_name, t, &s).map_err(|e| bad(c, e))?;
            Some(s)
        }
        None => ends
            .iter()
            .filter_map(|e| e.size.map(|dn| Size::Round { dn }))
            .find(|s| t.routing.is_some() && preference::check_size(m, cat, &type_name, t, s).is_ok())
            .or_else(|| runs.iter().find_map(|r| r.size.filter(|_| r.type_name == type_name))),
    };
    let system = match string(c, p, "system")? {
        Some(s) if !s.is_empty() => {
            if !m.systems(carrier).contains_key(&s) {
                let have: Vec<String> = m.systems(carrier).keys().cloned().collect();
                return Err(bad(c, format!("no {} system `{s}`: there are {}", carrier.noun(), have.join(", "))));
            }
            s
        }
        _ => runs
            .iter()
            .map(|r| m.run_system(cat, r))
            .find(|s| !s.is_empty())
            .or_else(|| m.types.runs.get(cat)?.get(&type_name).map(|t| t.system.as_str()))
            .unwrap_or_default()
            .to_string(),
    };
    let probe = Run {
        size,
        roll: 0.0,
        slope_arrow: true,
        follow: None,
        drip: None,
        imported: None,
        type_name: type_name.clone(),
        level: crate::ids::Guid::default(),
        start: crate::geom::P2(0.0, 0.0),
        end: crate::geom::P2(1.0, 0.0),
        offset: 0.0,
        end_offset: None,
        justify: Justify::Centre,
        join: true,
        system: system.clone(),
        params: Default::default(),
        compositions: Vec::new(),
        curb: None,
        start_extension: 0.0,
        end_extension: 0.0,
        segment: None,
        curve: Default::default(),
    };
    let s = m.run_section(&probe, t);
    let outer = s.width.max(s.depth);
    if !outer.is_finite() || outer <= 0.0 || outer > 10_000.0 {
        return Err(bad(c, format!("the {cat}'s size must be above 0 and at most 10 m, got {outer}")));
    }
    Ok(Kind { carrier, category: cat, type_name, size, system, outer, dn: s.dn.unwrap_or(s.width) })
}

/// The classification of the system `p` names, if it names one the codes define for `carrier`.
fn system_domain(m: &Model, p: &Value, carrier: Carrier) -> Option<String> {
    let name = p.get("system").and_then(Value::as_str)?;
    m.systems(carrier).get(name).map(|s| s.classification.clone())
}

fn carrier_param(c: &str, p: &Value) -> Result<Carrier, String> {
    let word = string(c, p, "carrier")?.unwrap_or_else(|| "pipe".into());
    Carrier::of(&word).ok_or_else(|| bad(c, format!("`carrier` is pipe, duct, cabletray or conduit, not `{word}`")))
}

fn costs_param(c: &str, p: &Value) -> Result<Costs, String> {
    let mut costs = Costs::default();
    let Some(v) = p.get("costs").filter(|v| !absent(Some(*v))) else { return Ok(costs) };
    if !v.is_object() {
        return Err(bad(c, "`costs` is {bend?, rise?, wall?, band?}, each in mm of run it is worth"));
    }
    only(c, v, &["bend", "rise", "wall", "band"]).map_err(|e| bad(c, format!("`costs`: {e}")))?;
    for (key, slot) in [("bend", &mut costs.bend), ("rise", &mut costs.rise), ("wall", &mut costs.wall), ("band", &mut costs.band)] {
        if let Some(x) = num(c, v, key)? {
            if !x.is_finite() || !(0.0..=MAX_COST).contains(&x) {
                return Err(bad(c, format!("`costs.{key}` is from 0 to {MAX_COST}")));
            }
            *slot = x;
        }
    }
    Ok(costs)
}

/// The size, clearance and angles a search takes: what obstacles are grown by, its cell, and whether 45° is allowed.
fn grid_params(c: &str, p: &Value, k: &Kind) -> Result<(f64, f64, bool), String> {
    let clearance = num(c, p, "clearance_mm")?.unwrap_or(CLEARANCE);
    if !clearance.is_finite() || !(0.0..=MAX_CLEARANCE).contains(&clearance) {
        return Err(bad(c, format!("`clearance_mm` is from 0 to {MAX_CLEARANCE}")));
    }
    let diagonal = match p.get("angles").filter(|v| !absent(Some(*v))) {
        None => false,
        Some(Value::Array(a)) if !a.is_empty() && a.len() <= 2 => {
            let mut d = false;
            for x in a {
                match x.as_f64() {
                    Some(v) if (v - 90.0).abs() < 1e-9 => {}
                    Some(v) if (v - 45.0).abs() < 1e-9 => d = true,
                    _ => return Err(bad(c, "`angles` is [90] or [90, 45]: the bends a route may make")),
                }
            }
            d
        }
        Some(_) => return Err(bad(c, "`angles` is [90] or [90, 45]: the bends a route may make")),
    };
    let cell = ((k.outer + 2.0 * clearance).max(astar::MIN_CELL) / 10.0).ceil() * 10.0;
    Ok((k.outer / 2.0 + clearance, cell, diagonal))
}

fn penetrate_param(c: &str, p: &Value) -> Result<(bool, bool), String> {
    let wrong = || bad(c, "`penetrate` lists what a route may cross, at a cost: walls, floors (none: [])");
    match p.get("penetrate").filter(|v| !absent(Some(*v))) {
        None => Ok((true, false)),
        Some(Value::Array(a)) if a.len() <= 2 => {
            let (mut w, mut f) = (false, false);
            for x in a {
                match x.as_str() {
                    Some("walls") => w = true,
                    Some("floors") => f = true,
                    _ => return Err(wrong()),
                }
            }
            Ok((w, f))
        }
        Some(_) => Err(wrong()),
    }
}

/// The band of heights a route keeps to: `{min, max}` (mm, the model's heights), or `ceiling_void`: from the top of the
/// ceiling over the start's level to the underside of the floor of the level over it.
fn band_param(c: &str, m: &Model, p: &Value, from: &End) -> Result<Option<(f64, f64)>, String> {
    match p.get("elevation").filter(|v| !absent(Some(*v))) {
        None => Ok(None),
        Some(Value::String(s)) if s == "ceiling_void" => ceiling_void(m, from).map(Some).map_err(|e| bad(c, e)),
        Some(v) if v.is_object() => {
            only(c, v, &["min", "max"]).map_err(|e| bad(c, format!("`elevation`: {e}")))?;
            let (a, b) = (num(c, v, "min")?, num(c, v, "max")?);
            match (a, b) {
                (Some(a), Some(b)) if a.is_finite() && b.is_finite() && a < b && a.abs() <= 1e6 && b.abs() <= 1e6 => Ok(Some((a, b))),
                _ => Err(bad(c, "`elevation` is {min, max}, heights in mm with min under max, or ceiling_void")),
            }
        }
        Some(_) => Err(bad(c, "`elevation` is {min, max} or ceiling_void")),
    }
}

/// The level a height stands on: the highest at or under it, else the lowest.
fn level_at(m: &Model, z: f64) -> Option<(crate::ids::Guid, f64)> {
    let mut levels: Vec<(crate::ids::Guid, f64)> = m.levels().iter().map(|(id, l)| (m.guid(*id), l.elevation)).collect();
    levels.sort_by(|a, b| a.1.total_cmp(&b.1));
    levels.iter().rev().find(|(_, e)| *e <= z + 1.0).or_else(|| levels.first()).copied()
}

fn ceiling_void(m: &Model, from: &End) -> Result<(f64, f64), String> {
    let (level, base) = from.level.map(|g| (g, m.elevation(g))).or_else(|| level_at(m, from.at[2])).ok_or("the project has no level")?;
    let plan = crate::geom::P2(from.at[0], from.at[1]);
    let mut tops: Vec<(bool, f64)> = Vec::new();
    for e in m.elements.values() {
        if let Element::Ceiling(cl) = e
            && cl.level == level
        {
            let thick = m.types.ceiling.get(&cl.type_name).map_or(0.0, |t| t.thickness);
            // A sloped one's void starts over the highest it gets.
            let top = match cl.sloped() {
                true => m
                    .ceiling_prisms(cl)
                    .iter()
                    .flat_map(|(ring, _, top)| ring.iter().map(|q| top.at(*q)))
                    .fold(base + cl.offset + thick, f64::max),
                false => base + cl.offset + thick,
            };
            tops.push((crate::geom::contains(&cl.boundary, plan), top));
        }
    }
    let low = tops
        .iter()
        .filter(|(over, _)| *over)
        .map(|(_, z)| *z)
        .reduce(f64::max)
        .or_else(|| tops.iter().map(|(_, z)| *z).reduce(f64::max))
        .ok_or("no ceiling on the start's level: give `elevation` as {min, max}")?;
    let mut above: Vec<f64> = m.levels().iter().map(|(_, l)| l.elevation).filter(|e| *e > base + 1.0).collect();
    above.sort_by(f64::total_cmp);
    let Some(&next) = above.first() else { return Err("no level over the start's: give `elevation` as {min, max}".into()) };
    let next_guid = m.levels().iter().find(|(_, l)| l.elevation == next).map(|(id, _)| m.guid(*id));
    let slab = m
        .elements
        .values()
        .filter_map(|e| match e {
            Element::Floor(f) if Some(f.level) == next_guid => {
                Some(m.types.floor.get(&f.type_name).map_or(0.0, |t| t.thickness) - f.offset)
            }
            _ => None,
        })
        .fold(0.0, f64::max);
    let high = next - slab;
    if high <= low {
        return Err(format!("the ceiling's top ({low:.0}) is not under the floor over it ({high:.0}): give `elevation` as {{min, max}}"));
    }
    Ok((low, high))
}

fn checker(s: &Session) -> impl Fn() -> Result<(), String> + '_ {
    move || s.progress.as_ref().map_or(Ok(()), |p| p.check())
}

/// Runs of `k` along polyline `pts`, on `level`: one for each leg.
pub(crate) fn build_runs(m: &Model, k: &Kind, level: crate::ids::Guid, pts: &[P3]) -> Vec<Element> {
    let base = m.elevation(level);
    let own = m.own_system(k.category, &k.type_name, &k.system);
    pts.windows(2)
        .filter(|w| crate::routing::fitting::dist(w[0], w[1]) > TOL)
        .filter_map(|w| {
            let [u, q] = [w[0], w[1]];
            let (zu, zq) = (u[2] - base, q[2] - base);
            Element::of_run(
                k.category,
                Run {
                    size: k.size,
                    roll: 0.0,
                    slope_arrow: true,
                    follow: None,
                    drip: None,
                    imported: None,
                    type_name: k.type_name.clone(),
                    level,
                    start: crate::geom::P2(u[0], u[1]),
                    end: crate::geom::P2(q[0], q[1]),
                    offset: zu,
                    end_offset: ((zq - zu).abs() > 1e-6).then_some(zq),
                    justify: Justify::Centre,
                    join: true,
                    system: own.clone(),
                    params: Default::default(),
                    compositions: Vec::new(),
                    curb: None,
                    start_extension: 0.0,
                    end_extension: 0.0,
                    segment: None,
                    curve: Default::default(),
                },
            )
        })
        .collect()
}

/// The least slope a drain of `k` falls at, a fraction (0.01 for 1 %), where its system is one the plumbing code holds to one.
fn gravity(m: &Model, k: &Kind) -> Option<f64> {
    if k.carrier != Carrier::Pipe || k.system.is_empty() {
        return None;
    }
    let domain = m.systems(Carrier::Pipe).get(&k.system).map(|s| s.classification.clone())?;
    m.rules::<PipeSlopes>().least(&domain, k.dn).filter(|s| s.is_finite() && *s > 0.0)
}

/// A route from `from` to `to` of `k`, as `p` asks: the search, and a drain given its fall.
pub(crate) fn find(c: &str, s: &Session, p: &Value, from: &End, to: &End, k: &Kind) -> Result<(Found, Value), String> {
    let m = &s.model;
    let (reach, cell, diagonal) = grid_params(c, p, k)?;
    let (walls, floors) = penetrate_param(c, p)?;
    let band = band_param(c, m, p, from)?;
    let costs = costs_param(c, p)?;
    let least = gravity(m, k);
    let flat = least.is_some();
    let at_start = |q: P3| if flat { [q[0], q[1], from.at[2]] } else { q };
    let goal = match to.side {
        Some((a, b, margin)) => Goal::Side { a: at_start(a), b: at_start(b), margin },
        None => Goal::Point(at_start(to.at)),
    };
    let ask = Ask { from: from.at, out: from.out, goal, reach, cell, diagonal, band, flat, costs };
    let skip: Vec<Id> = [from.owner, to.owner].into_iter().flatten().collect();
    // The obstacles of the space the search may cover, found by its box.
    let far = match to.side {
        Some((a, b, _)) => astar::nearest_on(a, b, from.at),
        None => to.at,
    };
    let lo: P3 = std::array::from_fn(|i| from.at[i].min(far[i]) - astar::GROW - reach - cell);
    let hi: P3 = std::array::from_fn(|i| from.at[i].max(far[i]) + astar::GROW + reach + cell);
    let (lo, hi) = match band {
        Some((a, b)) => ([lo[0], lo[1], lo[2].min(a)], [hi[0], hi[1], hi[2].max(b)]),
        None => (lo, hi),
    };
    if let Some(pr) = &s.progress {
        pr.stage("Routing", 0);
        pr.check().map_err(|e| bad(c, e))?;
    }
    let obstacles = astar::obstacles(m, &skip, lo, hi, walls, floors).map_err(|e| bad(c, e))?;
    let check = checker(s);
    let mut found = astar::search(&ask, &obstacles, &check).map_err(|e| bad(c, e))?;
    let mut extra = json!({});
    if let Some((a, b)) = band {
        extra["band"] = json!([a, b]);
    }
    if let Some(least) = least {
        fall(c, &mut found, from, to, least)?;
        extra["slope"] = json!((least * 100.0 * 1e6).round() / 1e6);
    }
    Ok((found, extra))
}

/// A drain's route, searched at its start's height, given its fall: it drops first by what it has to spare, then falls at
/// `least` (a fraction) to the end, or is refused saying by how much it misses.
fn fall(c: &str, f: &mut Found, from: &End, to: &End, least: f64) -> Result<(), String> {
    let plan: Vec<f64> = f.points.windows(2).map(|w| ((w[1][0] - w[0][0]).powi(2) + (w[1][1] - w[0][1]).powi(2)).sqrt()).collect();
    let total: f64 = plan.iter().sum();
    let last = f.points[f.points.len() - 1];
    let end_z = match to.side {
        Some((a, b, _)) => {
            let q = astar::nearest_on([a[0], a[1], 0.0], [b[0], b[1], 0.0], [last[0], last[1], 0.0]);
            let len = ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2)).sqrt();
            let t = if len > 0.0 { ((q[0] - a[0]).powi(2) + (q[1] - a[1]).powi(2)).sqrt() / len } else { 0.0 };
            a[2] + (b[2] - a[2]) * t
        }
        None => to.at[2],
    };
    let need = least * total;
    let has = from.at[2] - end_z;
    if has + 1e-6 < need {
        return Err(bad(
            c,
            format!(
                "falling at the code's least {} % over its {total:.0} mm in plan, the drain needs {need:.0} mm of fall and \
                 has {has:.0}: it misses by {:.0} mm; lower the end or raise the start",
                least * 100.0,
                need - has
            ),
        ));
    }
    let spare = has - need;
    let mut pts = vec![from.at];
    let mut z = from.at[2];
    if spare > 1.0 {
        z -= spare;
        pts.push([from.at[0], from.at[1], z]);
    }
    let mut gone = 0.0;
    for (k, w) in f.points.windows(2).enumerate() {
        gone += plan[k];
        let zq = if k + 2 == f.points.len() { end_z } else { ((z - least * gone) * 1e6).round() / 1e6 };
        pts.push([w[1][0], w[1][1], zq]);
    }
    if spare <= 1.0 {
        // Its spare (under a millimetre) taken up evenly by the last leg.
        let n = pts.len();
        pts[n - 1][2] = end_z;
    }
    f.bends = pts.len().saturating_sub(2);
    f.points = pts;
    Ok(())
}

fn level_of(m: &Model, from: &End, to: &End) -> Result<crate::ids::Guid, String> {
    to.run
        .as_ref()
        .map(|r| r.level)
        .or(from.level)
        .or(to.level)
        .or_else(|| level_at(m, from.at[2]).map(|(g, _)| g))
        .ok_or_else(|| "the project has no level".to_string())
}

fn reply(f: &Found, extra: Value) -> Value {
    let length: f64 = f.points.windows(2).map(|w| crate::routing::fitting::dist(w[0], w[1])).sum();
    let mut r = json!({"points": f.points, "length": length, "bends": f.bends, "cost": f.cost, "walls": f.walls});
    if let (Some(o), Some(e)) = (r.as_object_mut(), extra.as_object()) {
        for (k, v) in e {
            o.insert(k.clone(), v.clone());
        }
    }
    r
}

pub(super) fn route(s: &mut Session, p: &Value) -> R {
    const C: &str = "route";
    if !p.is_object() {
        return Err(bad(C, "params must be an object"));
    }
    only(C, p, &["from", "to", "carrier", "type", "size", "system", "clearance_mm", "penetrate", "elevation", "angles", "costs", "apply"])?;
    let carrier = carrier_param(C, p)?;
    let apply = flag(C, p, "apply")?;
    let m = &s.model;
    let prefer = system_domain(m, p, carrier);
    let from = port(C, m, p.get("from"), "from", carrier, false, prefer.as_deref())?;
    let to = port(C, m, p.get("to"), "to", carrier, true, prefer.as_deref())?;
    let k = kind(C, m, p, &[&from, &to], carrier)?;
    let (found, extra) = find(C, s, p, &from, &to, &k)?;
    let mut r = reply(&found, extra);
    if apply {
        let level = level_of(&s.model, &from, &to).map_err(|e| bad(C, e))?;
        let made = build_runs(&s.model, &k, level, &found.points);
        let mm = s.model_mut();
        let ids: Vec<Id> = made.into_iter().map(|e| mm.insert(e)).collect();
        if gravity(&s.model, &k).is_some() {
            r["warnings"] = json!(crate::routing::slope::below_least(&s.model, &ids));
        }
        r["runs"] = json!(ids);
    }
    Ok(r)
}

pub(super) fn generate_layout(s: &mut Session, p: &Value) -> R {
    const C: &str = "generate_layout";
    if !p.is_object() {
        return Err(bad(C, "params must be an object"));
    }
    only(
        C,
        p,
        &[
            "ids",
            "to",
            "carrier",
            "type",
            "size",
            "system",
            "solution",
            "index",
            "inset_mm",
            "height",
            "clearance_mm",
            "penetrate",
            "elevation",
            "costs",
            "apply",
        ],
    )?;
    let carrier = carrier_param(C, p)?;
    let apply = flag(C, p, "apply")?;
    let m = &s.model;
    let ids: Vec<Id> = match p.get("ids") {
        Some(Value::Array(a)) if !a.is_empty() && a.len() <= MAX_LAYOUT_IDS => {
            a.iter().map(|v| element_id(C, m, v)).collect::<Result<_, _>>()?
        }
        _ => return Err(bad(C, format!("`ids` lists from 1 to {MAX_LAYOUT_IDS} components whose connectors to join"))),
    };
    let prefer = system_domain(m, p, carrier);
    let mut terms: Vec<End> = Vec::new();
    for id in &ids {
        if terms.iter().any(|t| t.owner == Some(*id)) {
            continue;
        }
        terms.push(port(C, m, Some(&json!({"id": id})), "ids", carrier, false, prefer.as_deref())?);
    }
    let to = match p.get("to").filter(|v| !absent(Some(*v))) {
        Some(v) => Some(port(C, m, Some(v), "to", carrier, true, prefer.as_deref())?),
        None => None,
    };
    let mut ends: Vec<&End> = terms.iter().collect();
    ends.extend(to.as_ref());
    let k = kind(C, m, p, &ends, carrier)?;
    let solution = string(C, p, "solution")?.unwrap_or_else(|| "network".into());
    let pts: Vec<P3> = terms.iter().map(|t| t.at).collect();
    let to_at = to.as_ref().map(|t| match t.side {
        Some((a, b, _)) => astar::nearest_on(a, b, centroid(&pts)),
        None => t.at,
    });
    let z = match num(C, p, "height")? {
        Some(h) if h.is_finite() && h.abs() <= 1e6 => h,
        Some(_) => return Err(bad(C, "`height` is the main's height, mm")),
        None => to_at.map(|t| t[2]).unwrap_or_else(|| pts.iter().map(|q| q[2]).fold(f64::INFINITY, f64::min)),
    };
    let inset = num(C, p, "inset_mm")?.unwrap_or(INSET);
    if !inset.is_finite() || !(0.0..=100_000.0).contains(&inset) {
        return Err(bad(C, "`inset_mm` is from 0 to 100000"));
    }
    let solutions: Vec<Solution> = match solution.as_str() {
        "network" => layout::network(&pts, to_at, z, MAIN_OFFSET),
        "perimeter" => layout::perimeter(&pts, to_at, z, inset),
        "intersections" => layout::intersections(&pts, to_at, z),
        "avoid" => vec![avoid(C, s, p, &terms, to.as_ref(), &k)?],
        o => return Err(bad(C, format!("`solution` is network, perimeter, intersections or avoid, not `{o}`"))),
    };
    if solutions.is_empty() {
        return Err(bad(C, "no solution joins these connectors: they stand on one point"));
    }
    let index = match p.get("index").filter(|v| !absent(Some(*v))) {
        None => None,
        Some(v) => {
            let i = v.as_u64().and_then(|i| usize::try_from(i).ok()).filter(|i| *i < solutions.len());
            Some(i.ok_or_else(|| bad(C, format!("`index` is a solution's place, from 0 to {}", solutions.len() - 1)))?)
        }
    };
    let listed: Vec<Value> =
        solutions.iter().map(|sol| json!({"segments": sol.segments, "length": sol.length(), "bends": sol.bends()})).collect();
    let mut r = json!({"solutions": listed, "solution": solution});
    if let Some(i) = index {
        r["index"] = json!(i);
    }
    if apply {
        let chosen = &solutions[index.unwrap_or(0)];
        let first = terms.first().ok_or_else(|| bad(C, "no component to join"))?;
        let level = match &to {
            Some(t) => level_of(&s.model, first, t),
            None => level_of(&s.model, first, first),
        }
        .map_err(|e| bad(C, e))?;
        let mut made = Vec::new();
        for line in &chosen.segments {
            if line.len() > MAX_BUILT {
                return Err(bad(C, format!("a polyline of more than {MAX_BUILT} points")));
            }
            made.extend(build_runs(&s.model, &k, level, line));
        }
        let mm = s.model_mut();
        let ids: Vec<Id> = made.into_iter().map(|e| mm.insert(e)).collect();
        r["runs"] = json!(ids);
    }
    Ok(r)
}

fn centroid(pts: &[P3]) -> P3 {
    let n = pts.len().max(1) as f64;
    std::array::from_fn(|k| pts.iter().map(|p| p[k]).sum::<f64>() / n)
}

/// `avoid`: a tree grown one connector at a time, the nearest to what is there first, each joined by a search that ends
/// anywhere on the tree (onto the source, or a run's side, first).
fn avoid(c: &str, s: &Session, p: &Value, terms: &[End], to: Option<&End>, k: &Kind) -> Result<Solution, String> {
    let mut left: Vec<&End> = terms.iter().collect();
    let mut tree: Vec<Vec<P3>> = Vec::new();
    let mut out: Vec<Vec<P3>> = Vec::new();
    let root: Option<End> = match to {
        Some(t) => Some(t.clone()),
        None => {
            // The connector nearest the others' middle is the root.
            let mid = centroid(&terms.iter().map(|t| t.at).collect::<Vec<_>>());
            let i = (0..left.len())
                .min_by(|a, b| crate::routing::fitting::dist(left[*a].at, mid).total_cmp(&crate::routing::fitting::dist(left[*b].at, mid)))
                .ok_or_else(|| bad(c, "no component to join"))?;
            let r = left.remove(i);
            tree.push(vec![r.at]);
            None
        }
    };
    match root.as_ref().map(|r| (r.at, r.side)) {
        // A run's side, kept a fitting's room from its ends, is where the tree starts: any branch may land on it.
        Some((_, Some((a, b, margin)))) => {
            let len = crate::routing::fitting::dist(a, b).max(f64::MIN_POSITIVE);
            let t = (margin / len).min(0.5);
            let at = |u: f64| -> P3 { std::array::from_fn(|i| a[i] + (b[i] - a[i]) * u) };
            tree.push(vec![at(t), at(1.0 - t)]);
        }
        Some((at, None)) => tree.push(vec![at]),
        None => {}
    }
    let l1 = |q: P3, a: P3, b: P3| -> f64 { (0..3).map(|i| (q[i] - q[i].clamp(a[i].min(b[i]), a[i].max(b[i]))).abs()).sum() };
    while !left.is_empty() {
        // The connector nearest the tree goes next.
        let near = |t: &End| -> f64 {
            tree.iter()
                .flat_map(|line| if line.len() == 1 { vec![(line[0], line[0])] } else { line.windows(2).map(|w| (w[0], w[1])).collect() })
                .map(|(a, b)| l1(t.at, a, b))
                .fold(f64::INFINITY, f64::min)
        };
        let i = (0..left.len()).min_by(|a, b| near(left[*a]).total_cmp(&near(left[*b]))).unwrap_or(0);
        let t = left.remove(i);
        let found = tree_search(c, s, p, t, &tree, k, root.as_ref().and_then(|r| r.owner))?;
        tree.push(found.points.clone());
        out.push(found.points);
    }
    Ok(Solution { segments: out })
}

/// A search from `t` onto any point of `tree`.
fn tree_search(c: &str, s: &Session, p: &Value, t: &End, tree: &[Vec<P3>], k: &Kind, root: Option<Id>) -> Result<Found, String> {
    let m = &s.model;
    let (reach, cell, diagonal) = grid_params(c, p, k)?;
    let (walls, floors) = penetrate_param(c, p)?;
    let band = band_param(c, m, p, t)?;
    let costs = costs_param(c, p)?;
    let ask = Ask { from: t.at, out: t.out, goal: Goal::Tree(tree.to_vec()), reach, cell, diagonal, band, flat: false, costs };
    let (mut lo, mut hi) = (t.at, t.at);
    for q in tree.iter().flatten() {
        for i in 0..3 {
            lo[i] = lo[i].min(q[i]);
            hi[i] = hi[i].max(q[i]);
        }
    }
    let grow = astar::GROW + reach + cell;
    let lo: P3 = std::array::from_fn(|i| lo[i] - grow);
    let hi: P3 = std::array::from_fn(|i| hi[i] + grow);
    let skip: Vec<Id> = [t.owner, root].into_iter().flatten().collect();
    let obstacles = astar::obstacles(m, &skip, lo, hi, walls, floors).map_err(|e| bad(c, e))?;
    let check = checker(s);
    astar::search(&ask, &obstacles, &check).map_err(|e| bad(c, e))
}

/// Connect Into's way (`connect`): from component `from`'s connector (its id, place, way out and level) onto run `to`'s
/// side round obstacles, by `route`'s search with its defaults; none where it finds none.
pub(crate) fn connect_path(
    s: &Session,
    from: (Id, P3, P3, crate::ids::Guid),
    to: Id,
    run: &Run,
    size: Option<Size>,
    carrier: Carrier,
) -> Option<Vec<P3>> {
    let m = &s.model;
    let g = m.run_geom(m.elements.get(to)?)?;
    let len = crate::routing::fitting::dist(g.a, g.b);
    let margin = (2.0 * g.width.max(g.depth)).min(len / 2.0);
    let (comp, at, out, level) = from;
    let from = End { at, out: Some(out), owner: Some(comp), size: None, run: None, side: None, level: Some(level) };
    let to = End {
        at: g.a,
        out: None,
        owner: Some(to),
        size: None,
        run: Some(run.clone()),
        side: Some((g.a, g.b, margin)),
        level: Some(run.level),
    };
    let t = m.types.runs.get(carrier.run_category(m, &run.type_name))?.get(&run.type_name)?;
    let probe = Run { size, ..run.clone() };
    let sec = m.run_section(&probe, t);
    let k = Kind {
        carrier,
        category: carrier.run_category(m, &run.type_name),
        type_name: run.type_name.clone(),
        size,
        system: m.run_system(carrier.run_category(m, &run.type_name), run).to_string(),
        outer: sec.width.max(sec.depth),
        dn: sec.dn.unwrap_or(sec.width),
    };
    find("connect", s, &json!({}), &from, &to, &k).ok().map(|(f, _)| f.points).filter(|p| p.len() >= 2)
}
