//! What may be built on a property: the setbacks of its edges, how high, how much of the ground and how much floor; the
//! buildable area they leave, in plan and as a volume; and the check of what is built against them
//! ([the site](../../../../docs/areas/site.md#what-may-be-built-on-a-property)).

use std::collections::{BTreeMap, BTreeSet};

use bimcraft_i18n::ui_msg;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::codes::{Discipline, Section};
use crate::commands::{bad, only};
use crate::engine::Session;
use crate::geom::{self, P2, Region};
use crate::model::{Element, Guid, Id, Model, PropertyLine, TOL};
use crate::overlay;
use crate::view3d::P3;

/// The key of the subcategory the buildable area is drawn in: hidden unless a view shows it.
pub const BUILDABLE: &str = "propertybuildable";
/// The key of the subcategory a property line's name and area are drawn in.
pub const LABEL: &str = "propertylabel";
/// The part of a property line its buildable volume is in the 3D scene: after the parts of stairs and railings.
pub const VOLUME_PART: u8 = 15;
/// How far over a limit is not over it, mm: a wall drawn on the line is within it.
const SLACK: f64 = 1.0;
/// The deepest setback, mm, and the highest limit over its base.
const MAX_LENGTH: f64 = 1.0e6;
/// The most issues of one property the reply lists.
const MAX_ISSUES: usize = 500;
/// A mitre longer than this many setbacks is cut off square.
const MITRE: f64 = 4.0;

/// What an edge of a property faces.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EdgeRole {
    Front,
    #[default]
    Side,
    Rear,
}

impl EdgeRole {
    pub const ALL: [EdgeRole; 3] = [EdgeRole::Front, EdgeRole::Side, EdgeRole::Rear];

    pub fn name(self) -> &'static str {
        match self {
            EdgeRole::Front => "front",
            EdgeRole::Side => "side",
            EdgeRole::Rear => "rear",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            EdgeRole::Front => ui_msg!("edge", "Front"),
            EdgeRole::Side => ui_msg!("edge", "Side"),
            EdgeRole::Rear => ui_msg!("edge", "Rear"),
        }
    }
}

/// How far a building stands back from a property's edges, mm: by what each faces, or an edge's own.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Setbacks {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub front: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub side: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rear: Option<f64>,
    /// One for each edge, in the order of the boundary's corners, which wins over what it faces; null leaves it to that.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub per_edge: Vec<Option<f64>>,
}

impl Setbacks {
    fn of(&self, role: EdgeRole) -> Option<f64> {
        match role {
            EdgeRole::Front => self.front,
            EdgeRole::Side => self.side,
            EdgeRole::Rear => self.rear,
        }
    }
}

/// The zoning section of an architectural code: what may be built on a plot where the property says nothing; 0 for no limit.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct ZoningRules {
    /// The most of the plot the building may cover, percent.
    pub max_coverage_pct: f64,
    /// The most floor area for each square metre of plot.
    pub max_far: f64,
    /// The least setbacks, mm.
    pub min_setback_front: f64,
    pub min_setback_side: f64,
    pub min_setback_rear: f64,
    /// The highest a building may stand, mm.
    pub max_height: f64,
}

/// A code's limit: 0 is none.
fn some(v: f64) -> Option<f64> {
    (v > 0.0).then_some(v)
}

impl ZoningRules {
    fn least(&self, role: EdgeRole) -> Option<f64> {
        some(match role {
            EdgeRole::Front => self.min_setback_front,
            EdgeRole::Side => self.min_setback_side,
            EdgeRole::Rear => self.min_setback_rear,
        })
    }
}

impl Section for ZoningRules {
    const DISCIPLINE: Discipline = Discipline::Architectural;
    const KEY: &'static str = "zoning";
    fn check(&self) -> Result<(), String> {
        for (what, v, most) in [
            ("max_coverage_pct", self.max_coverage_pct, 100.0),
            ("max_far", self.max_far, 100.0),
            ("min_setback_front", self.min_setback_front, MAX_LENGTH),
            ("min_setback_side", self.min_setback_side, MAX_LENGTH),
            ("min_setback_rear", self.min_setback_rear, MAX_LENGTH),
            ("max_height", self.max_height, MAX_LENGTH),
        ] {
            if !v.is_finite() || !(0.0..=most).contains(&v) {
                return Err(format!("zoning: `{what}` is from 0 (no limit) to {most}, not {v}"));
            }
        }
        Ok(())
    }
}

/// Property line `pl`'s limits are sound: what `Model::check` asks of them.
pub(crate) fn check(who: &str, pl: &PropertyLine) -> Result<(), String> {
    let n = pl.points.len();
    if !pl.edge_roles.is_empty() && pl.edge_roles.len() != n {
        return Err(format!(
            "{who}: `edge_roles` has {} for the {n} edges of its boundary; give one for each, or none",
            pl.edge_roles.len()
        ));
    }
    if let Some(s) = &pl.setbacks {
        if !s.per_edge.is_empty() && s.per_edge.len() != n {
            return Err(format!(
                "{who}: `setbacks.per_edge` has {} for the {n} edges of its boundary; give one (or null) for each, or none",
                s.per_edge.len()
            ));
        }
        for v in [s.front, s.side, s.rear].into_iter().chain(s.per_edge.iter().copied()).flatten() {
            if !v.is_finite() || !(0.0..=MAX_LENGTH).contains(&v) {
                return Err(format!("{who}: a setback is from 0 to {MAX_LENGTH} mm, not {v}"));
            }
        }
    }
    if pl.max_height.is_some_and(|h| !h.is_finite() || h <= 0.0 || h > MAX_LENGTH) {
        return Err(format!("{who}: `max_height` is above 0 and up to {MAX_LENGTH} mm, or null for none"));
    }
    if pl.height_base.is_some_and(|z| !z.is_finite() || z.abs() > MAX_LENGTH) {
        return Err(format!("{who}: `height_base` is an elevation within {MAX_LENGTH} mm of zero, or null for its level's"));
    }
    if pl.max_coverage_pct.is_some_and(|v| !v.is_finite() || v <= 0.0 || v > 100.0) {
        return Err(format!("{who}: `max_coverage_pct` is above 0 and up to 100, or null for none"));
    }
    if pl.max_far.is_some_and(|v| !v.is_finite() || v <= 0.0 || v > 100.0) {
        return Err(format!("{who}: `max_far` is above 0 and up to 100, or null for none"));
    }
    Ok(())
}

/// A property's limits in force: its own, and the project's code's where it has none.
#[derive(Clone, Debug, PartialEq)]
pub struct Limits {
    /// How far a building stands back from each edge, mm.
    pub setbacks: Vec<f64>,
    pub roles: Vec<EdgeRole>,
    /// The elevation the height is measured from, mm.
    pub base: f64,
    pub max_height: Option<f64>,
    pub max_coverage_pct: Option<f64>,
    pub max_far: Option<f64>,
}

/// The limits in force for property line `pl`.
pub fn of(m: &Model, pl: &PropertyLine) -> Limits {
    let code = m.rules::<ZoningRules>();
    let own = pl.setbacks.clone().unwrap_or_default();
    let roles: Vec<EdgeRole> = (0..pl.points.len()).map(|i| pl.edge_roles.get(i).copied().unwrap_or_default()).collect();
    let setbacks = roles
        .iter()
        .enumerate()
        .map(|(i, r)| own.per_edge.get(i).copied().flatten().or(own.of(*r)).or(code.least(*r)).unwrap_or(0.0))
        .collect();
    Limits {
        setbacks,
        roles,
        base: pl.height_base.unwrap_or_else(|| m.elevation(pl.level)),
        max_height: pl.max_height.or(some(code.max_height)),
        max_coverage_pct: pl.max_coverage_pct.or(some(code.max_coverage_pct)),
        max_far: pl.max_far.or(some(code.max_far)),
    }
}

/// The strip of ground each edge's setback takes: as wide as it, its ends on the mitre with the next edge's.
fn strips(points: &[P2], setbacks: &[f64]) -> Vec<Vec<P2>> {
    let n = points.len();
    let inward = if geom::area(points) >= 0.0 { 1.0 } else { -1.0 };
    let edge = |i: usize| {
        let (a, b) = (points[i % n], points[(i + 1) % n]);
        let s = setbacks.get(i % n).copied().unwrap_or(0.0);
        (a, b, (b - a).unit(), (b - a).unit().perp() * inward * s, s)
    };
    // Where the line `by` inside edge `i` meets the one inside its neighbour at their corner.
    let mitre = |i: usize, j: usize, corner: P2, away: f64| {
        let (_, _, u, off, s) = edge(i);
        let (_, _, v, other, t) = edge(j);
        let most = MITRE * s.max(t);
        let square = corner + off + u * (away * s);
        if u.cross(v).abs() < 1e-6 {
            return corner + off;
        }
        match geom::line_intersection(corner + off, corner + off + u, corner + other, corner + other + v) {
            Some(q) if q.dist(corner) <= most.max(TOL) => q,
            // A corner so sharp that its mitre runs far: square off a corner that turns in, as it is where it turns out.
            Some(q) if (q - corner).dot(u) * away > 0.0 => square,
            Some(q) => q,
            None => corner + off,
        }
    };
    (0..n)
        .filter(|&i| edge(i).4 > 0.0)
        .map(|i| {
            let (a, b, ..) = edge(i);
            vec![a, b, mitre(i, (i + 1) % n, b, 1.0), mitre(i, (i + n - 1) % n, a, -1.0)]
        })
        .collect()
}

/// What of the ground inside `points` each edge's setback leaves to build on: none, one region or several.
pub fn buildable(points: &[P2], setbacks: &[f64]) -> Vec<Region> {
    if points.len() < 3 {
        return Vec::new();
    }
    let strips = strips(points, setbacks);
    let edges: Vec<(P2, P2)> = geom::ring_edges(points).chain(strips.iter().flat_map(|s| geom::ring_edges(s))).collect();
    overlay::regions(&edges, &|p| geom::contains(points, p) && !strips.iter().any(|s| geom::contains(s, p))).unwrap_or_default()
}

/// The buildable area of property line `pl` as its limits in force leave it, and the elevations its volume stands between where
/// its height is limited.
pub fn volume(m: &Model, pl: &PropertyLine) -> (Vec<Region>, Option<(f64, f64)>) {
    let l = of(m, pl);
    (buildable(&pl.points, &l.setbacks), l.max_height.map(|h| (l.base, l.base + h)))
}

/// What is built, of one element: its triangles in the project.
struct Built {
    id: Id,
    category: &'static str,
    tris: Vec<[P3; 3]>,
    top: f64,
    bottom: f64,
}

/// Whether element `e` is part of a building: not the ground, what grows on it, or a neighbour's outline read from a map.
fn is_building(m: &Model, e: &Element) -> bool {
    match e {
        Element::Toposolid(_) | Element::Toposurface(_) | Element::Rebar(_) | Element::PropertyLine(_) => false,
        Element::PlantingArea(_) | Element::Hedge(_) | Element::Creeper(_) => false,
        Element::Component(_) => !crate::view3d::is_plant(m, e),
        Element::Mass(ms) => !ms.params.contains_key("OSM Id"),
        _ => crate::view3d::update::draws(e),
    }
}

/// The elements a check leaves out: those named by id, and those of the categories named.
fn ignored(c: &str, m: &Model, p: &Value) -> Result<(BTreeSet<Id>, BTreeSet<String>), String> {
    let (mut ids, mut categories) = (BTreeSet::new(), BTreeSet::new());
    let list = match p.get("ignore") {
        None | Some(Value::Null) => return Ok((ids, categories)),
        Some(Value::Array(a)) if a.len() <= 10_000 => a,
        Some(_) => return Err(bad(c, "`ignore` is a list of element ids and categories")),
    };
    for v in list {
        match v.as_str() {
            Some(name) if Guid::parse(name).is_none() && name.parse::<Id>().is_err() => {
                categories.insert(crate::commands::category(name));
            }
            _ => {
                ids.insert(crate::commands::element_id(c, m, v)?);
            }
        }
    }
    Ok((ids, categories))
}

/// How far point `q` is out of `regions`, mm: 0 in one.
fn out_of(regions: &[Region], q: P2) -> f64 {
    let inside = |r: &Region| geom::contains(&r.outer, q) && !r.holes.iter().any(|h| geom::contains(h, q));
    if regions.iter().any(inside) {
        return 0.0;
    }
    edges_of(regions).map(|(a, b)| geom::dist_to_segment(q, a, b)).fold(f64::INFINITY, f64::min)
}

fn edges_of(regions: &[Region]) -> impl Iterator<Item = (P2, P2)> + '_ {
    regions.iter().flat_map(|r| std::iter::once(&r.outer).chain(&r.holes)).flat_map(|r| geom::ring_edges(r))
}

/// The point of triangle `t`, seen from over it, farthest out of `regions`, and how far, mm: asked at its corners, in the
/// middle of each stretch of its sides between the regions' edges, and by the regions' own corners that lie in it.
fn farthest_out(regions: &[Region], t: [P3; 3]) -> (f64, P2, f64) {
    let q = t.map(|p| P2(p[0], p[1]));
    let mut worst = (0.0, q[0], t[0][2]);
    let mut ask = |p: P2, z: f64| {
        let d = out_of(regions, p);
        if d > worst.0 {
            worst = (d, p, z);
        }
    };
    for i in 0..3 {
        ask(q[i], t[i][2]);
    }
    for i in 0..3 {
        let (a, b, za, zb) = (q[i], q[(i + 1) % 3], t[i][2], t[(i + 1) % 3][2]);
        let mut cuts = vec![0.0, 1.0];
        for (c, d) in edges_of(regions) {
            let (u, v) = (b - a, d - c);
            let across = u.cross(v);
            if across.abs() > 1e-9 {
                let (s, k) = ((c - a).cross(v) / across, (c - a).cross(u) / across);
                if (0.0..=1.0).contains(&s) && (0.0..=1.0).contains(&k) {
                    cuts.push(s);
                }
            }
        }
        cuts.sort_by(f64::total_cmp);
        for w in cuts.windows(2) {
            let s = (w[0] + w[1]) / 2.0;
            ask(a + (b - a) * s, za + (zb - za) * s);
        }
    }
    // A corner of a region well inside the triangle has ground out of the region beside it, in the triangle too.
    let turn = (q[1] - q[0]).cross(q[2] - q[0]);
    if turn.abs() > 1.0 {
        let ring = if turn > 0.0 { q } else { [q[0], q[2], q[1]] };
        for r in regions {
            for (c, _) in std::iter::once(&r.outer).chain(&r.holes).flat_map(|r| geom::ring_edges(r)) {
                let depth = (0..3).map(|i| (ring[(i + 1) % 3] - ring[i]).unit().cross(c - ring[i])).fold(f64::INFINITY, f64::min);
                if depth > SLACK && depth > worst.0 {
                    worst = (depth, c, t[0][2]);
                }
            }
        }
    }
    worst
}

/// Whether segments `a`-`b` and `c`-`d` cross.
fn cross(a: P2, b: P2, c: P2, d: P2) -> bool {
    let side = |p: P2, q: P2, r: P2| (q - p).cross(r - p);
    side(a, b, c) * side(a, b, d) < 0.0 && side(c, d, a) * side(c, d, b) < 0.0
}

/// Whether any of `t`, seen from over it, lies in ring `ring`.
fn touches(ring: &[P2], t: &[P3; 3]) -> bool {
    let q = t.map(|p| P2(p[0], p[1]));
    let middle = (q[0] + q[1] + q[2]) * (1.0 / 3.0);
    q.iter().chain([&middle]).any(|p| geom::contains(ring, *p))
        || (0..3).any(|i| geom::ring_edges(ring).any(|(a, b)| cross(q[i], q[(i + 1) % 3], a, b)))
}

fn m2(mm2: f64) -> f64 {
    (mm2 / 1e4).round() / 100.0
}

fn hundredth(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

/// A length as a message says it: to the millimetre.
fn mm(v: f64) -> String {
    format!("{:.0} mm", v)
}

/// A storey's floor area on a property.
struct Storey {
    level: Id,
    area: f64,
    counted: bool,
}

/// `outlines` as one shape, m² apart from its courts: `filled`, what its outer edges go round.
fn covered(c: &str, outlines: &[Vec<P2>], filled: bool) -> Result<f64, String> {
    let regions = overlay::union(outlines).map_err(|e| bad(c, e))?;
    Ok(regions.iter().map(|r| if filled { geom::area(&r.outer) } else { r.area() }).sum())
}

/// The plan outline of element `id` that its building's footprint and its storey's floor area are made of; none for what
/// counts in neither (a roof's eaves, a railing, a beam).
fn outline(m: &Model, id: Id, index: &crate::walls::Index) -> Option<Vec<P2>> {
    let e = m.elements.get(id)?;
    let ring = match e {
        Element::Wall(_) => crate::walls::outline_in(m, id, Some(index)),
        Element::Floor(f) => f.boundary.clone(),
        Element::Mass(ms) => ms.footprint(),
        _ if m.is_shaped(e) && e.column().is_some() => m.member_footprint(e, 0.0),
        _ if e.column().is_some() => m.column_outline(e),
        _ => return None,
    };
    (ring.len() >= 3).then_some(ring)
}

/// `site_check {property_line?, ignore?}`: what is built on each property against what may be.
pub fn site_check(s: &mut Session, p: &Value) -> Result<Value, String> {
    let c = "site_check";
    only(c, p, &["property_line", "ignore"])?;
    let m = &s.model;
    let asked = match p.get("property_line") {
        None | Some(Value::Null) => None,
        Some(v) => Some(crate::commands::element_id(c, m, v)?),
    };
    let all: Vec<(Id, &PropertyLine)> =
        m.elements.iter().filter_map(|(id, e)| if let Element::PropertyLine(pl) = e { Some((*id, pl)) } else { None }).collect();
    if let Some(id) = asked.filter(|id| !all.iter().any(|(x, _)| x == id)) {
        return Err(bad(c, format!("element {id} is not a property line")));
    }
    if all.is_empty() {
        return Err(bad(c, "the project has no property line: draw one first (`property_line`)"));
    }
    let (skip, skip_categories) = ignored(c, m, p)?;
    // What stands now, as the 3D view shows it: nothing demolished, and nothing of a linked model.
    let own = m.default_3d().and_then(|v| crate::graphics::graphics_of(m, v)).cloned().unwrap_or_default();
    let gone = crate::graphics::omitted_by_phase(m, &own);
    let among: BTreeSet<Id> = m
        .elements
        .iter()
        .filter(|(id, e)| {
            is_building(m, e)
                && !crate::link::is_linked(**id)
                && !gone.contains(id)
                && !skip.contains(id)
                && !skip_categories.contains(e.category())
        })
        .map(|(id, _)| *id)
        .collect();
    let mut built: BTreeMap<Id, Built> = BTreeMap::new();
    let mut tris = Vec::new();
    for solid in crate::view3d::solids_among_cancellable(m, Some(&among), &|| false).unwrap_or_default() {
        // A stair's headroom is room, not building.
        if solid.part() == crate::stairs::PartKind::Headroom.tag() {
            continue;
        }
        let id = solid.owner();
        let Some(e) = m.elements.get(id) else { continue };
        tris.clear();
        solid.tris(&mut tris);
        let b = built.entry(id).or_insert_with(|| Built {
            id,
            category: e.category(),
            tris: Vec::new(),
            top: f64::NEG_INFINITY,
            bottom: f64::INFINITY,
        });
        for t in tris.iter().filter(|t| t.p.iter().flatten().all(|v| v.is_finite())) {
            for q in &t.p {
                (b.top, b.bottom) = (b.top.max(q[2]), b.bottom.min(q[2]));
            }
            b.tris.push(t.p);
        }
    }
    built.retain(|_, b| !b.tris.is_empty());
    // Each element is checked against the property most of it stands on, the first of several alike; one that stands on none,
    // against the nearest.
    let mut on: BTreeMap<Id, Vec<Id>> = BTreeMap::new();
    for b in built.values() {
        let area = |t: &[P3; 3]| {
            let q = t.map(|p| P2(p[0], p[1]));
            (q[1] - q[0]).cross(q[2] - q[0]).abs() + 1.0
        };
        let mut best: Option<(f64, Id)> = None;
        for (id, pl) in &all {
            let on: f64 = b.tris.iter().filter(|t| touches(&pl.points, t)).map(area).sum();
            if on > 0.0 && best.is_none_or(|(most, _)| on > most) {
                best = Some((on, *id));
            }
        }
        let nearest = || {
            let q = b.tris.first().map_or(P2(0.0, 0.0), |t| P2(t[0][0], t[0][1]));
            let far =
                |pl: &PropertyLine| geom::ring_edges(&pl.points).map(|(a, b)| geom::dist_to_segment(q, a, b)).fold(f64::INFINITY, f64::min);
            all.iter().min_by(|a, b| far(a.1).total_cmp(&far(b.1))).map(|(id, _)| *id)
        };
        if let Some(id) = best.map(|b| b.1).or_else(nearest) {
            on.entry(id).or_default().push(b.id);
        }
    }
    let index = crate::walls::Index::new(m);
    let ground = crate::site::ground::Ground::of(m, None);
    let mut out = Vec::new();
    for (id, pl) in all.iter().filter(|(id, _)| asked.is_none_or(|a| a == *id)) {
        let mine: Vec<&Built> = on.get(id).into_iter().flatten().filter_map(|b| built.get(b)).collect();
        out.push(checked(c, m, *id, pl, &mine, &index, &ground)?);
    }
    let ok = out.iter().all(|v| v["issues"].as_array().is_none_or(Vec::is_empty));
    Ok(json!({"ok": ok, "properties": out}))
}

/// One property's figures and issues.
fn checked(
    c: &str,
    m: &Model,
    id: Id,
    pl: &PropertyLine,
    mine: &[&Built],
    index: &crate::walls::Index,
    ground: &crate::site::ground::Ground,
) -> Result<Value, String> {
    let l = of(m, pl);
    let regions = buildable(&pl.points, &l.setbacks);
    let property = [Region { outer: pl.points.clone(), holes: Vec::new() }];
    let site = geom::area(&pl.points).abs();
    let mut issues: Vec<Value> = Vec::new();
    let mut issue = |kind: &str, ids: Vec<Id>, message: String, more: Value| {
        let mut v = json!({"kind": kind, "ids": ids, "message": message});
        if let (Some(v), Some(more)) = (v.as_object_mut(), more.as_object()) {
            v.extend(more.clone());
        }
        issues.push(v);
    };
    // The code's least setbacks, where the property's own are less.
    let code = m.rules::<ZoningRules>();
    for (i, (role, own)) in l.roles.iter().zip(&l.setbacks).enumerate() {
        if let Some(least) = code.least(*role).filter(|v| own + SLACK < *v) {
            issue(
                "setback_under_code",
                vec![id],
                format!("edge {} ({}) is set back {}, under the {} its code asks", i + 1, role.name(), mm(*own), mm(least)),
                json!({"edge": i + 1}),
            );
        }
    }
    let is = |b: &Built, k: &str| b.category == k;
    // The floor of a storey whose walls rise over the base stands on the ground though its own top lies at the base.
    let level_of = |b: &Built| m.elements.get(b.id).and_then(|e| m.level_of(e));
    let rises = |b: &Built| b.top > l.base + TOL;
    let risen: BTreeSet<_> = mine.iter().filter(|b| is(b, "wall") && rises(b)).filter_map(|b| level_of(b)).collect();
    let stands = |b: &Built| rises(b) || (is(b, "floor") && level_of(b).is_some_and(|g| risen.contains(&g)));
    // Every part of what is built, in plan and in height.
    let strips = strips_by_edge(pl, &l);
    for b in mine {
        let worst = |regions: &[Region]| {
            b.tris
                .iter()
                .map(|t| farthest_out(regions, *t))
                .fold((0.0, P2(0.0, 0.0), 0.0), |w: (f64, P2, f64), x| if x.0 > w.0 { x } else { w })
        };
        let who = format!("{} {}", b.category, b.id);
        let under = !rises(b) && !(stands(b) && b.top >= l.base - TOL);
        let (over, at, _) = worst(&property);
        if over > SLACK {
            issue(
                if under { "underground_outside_property" } else { "outside_property" },
                vec![b.id, id],
                format!("{who} reaches {} outside property line `{}`", mm(over), pl.name),
                json!({"by": hundredth(over), "at": at}),
            );
        } else {
            let (over, at, _) = worst(&regions);
            // No buildable area at all: everything is over it, by no length that says anything.
            if over > SLACK {
                let edge = strips.iter().filter(|(_, strip)| geom::contains(strip, at)).map(|(i, _)| *i).min_by(|x, y| {
                    let d = |i: usize| geom::ring_edges(&pl.points).nth(i).map_or(f64::MAX, |(a, b)| geom::dist_to_segment(at, a, b));
                    d(*x).total_cmp(&d(*y))
                });
                let of = edge.map_or(String::new(), |i| {
                    let (s, r) = (l.setbacks.get(i).copied().unwrap_or(0.0), l.roles.get(i).copied().unwrap_or_default());
                    format!(" of edge {} ({}, {})", i + 1, r.name(), mm(s))
                });
                let by = if over.is_finite() { format!("{} ", mm(over)) } else { String::new() };
                issue(
                    if under { "underground_over_setback" } else { "over_setback" },
                    vec![b.id, id],
                    format!("{who} stands {by}into the setback{of}"),
                    json!({"by": over.is_finite().then(|| hundredth(over)), "at": at, "edge": edge.map(|i| i + 1)}),
                );
            }
        }
        if let Some(h) = l.max_height.filter(|h| b.top > l.base + h + SLACK) {
            let over = b.top - l.base - h;
            issue(
                "over_height",
                vec![b.id, id],
                format!("{who} stands {} over the height limit of {}", mm(over), mm(h)),
                json!({"by": hundredth(over)}),
            );
        }
    }
    // The footprint: walls, floors and columns that rise over the base, as one shape. Without a floor, what the walls go round.
    let floors = mine.iter().any(|b| is(b, "floor"));
    let above: Vec<Vec<P2>> = mine.iter().filter(|b| stands(b)).filter_map(|b| outline(m, b.id, index)).collect();
    let footprint = covered(c, &above, !floors)?;
    // Each storey's floor area: its floors and the walls on it, to their outer faces. A level with floors and no walls is a
    // roof or a terrace; one with walls and no floor counts only where nothing has floors.
    let mut storeys: Vec<Storey> = Vec::new();
    let levels = m.levels();
    for (k, (level, l0)) in levels.iter().enumerate() {
        let here = |b: &&&Built| level_of(b).is_some_and(|g| m.elements.id(g) == Some(*level));
        let walls = mine.iter().filter(here).any(|b| is(b, "wall"));
        let floored = mine.iter().filter(here).any(|b| is(b, "floor"));
        if !walls || floors != floored {
            continue;
        }
        let rings: Vec<Vec<P2>> = mine.iter().filter(here).filter(|b| !is(b, "mass")).filter_map(|b| outline(m, b.id, index)).collect();
        let area = covered(c, &rings, !floors)?;
        // A storey most of which lies under the base is a basement.
        let top = levels.get(k + 1).map_or(f64::INFINITY, |n| n.1.elevation);
        let counted = (l0.elevation + top.min(l0.elevation + 1.0e5)) / 2.0 > l.base;
        storeys.push(Storey { level: *level, area, counted });
    }
    // Nothing but masses: their floors.
    if storeys.is_empty() {
        for b in mine {
            if let Some(Element::Mass(ms)) = m.elements.get(b.id) {
                for (level, z, high) in m.mass_slices(ms) {
                    let area = geom::area(&m.mass_outline(ms, z)).abs();
                    let counted = z + high / 2.0 > l.base;
                    match storeys.iter_mut().find(|s| s.level == level) {
                        Some(s) => s.area += area,
                        None => storeys.push(Storey { level, area, counted }),
                    }
                }
            }
        }
    }
    let gross: f64 = storeys.iter().filter(|s| s.counted).map(|s| s.area).sum();
    let (coverage, far) = (footprint / site * 100.0, gross / site);
    let on: Vec<Id> = std::iter::once(id).collect();
    if let Some(most) = l.max_coverage_pct.filter(|v| coverage > v + 0.005) {
        issue(
            "over_coverage",
            on.clone(),
            format!(
                "the building covers {coverage:.2}% of the site, over the {most}% allowed: {:.2} m² too much",
                m2(footprint - site * most / 100.0)
            ),
            json!({}),
        );
    }
    if let Some(most) = l.max_far.filter(|v| far > v + 0.0005) {
        issue(
            "over_far",
            on,
            format!("the floor area ratio is {far:.3}, over the {most} allowed: {:.2} m² too much", m2(gross - site * most)),
            json!({}),
        );
    }
    let height = mine.iter().map(|b| b.top - l.base).fold(0.0, f64::max);
    let left: f64 = regions.iter().map(Region::area).sum();
    let count = issues.len();
    issues.truncate(MAX_ISSUES);
    // The ground's height along the boundary, at its corners and the middles of its edges: what a height is often measured from.
    let heights: Vec<f64> = geom::ring_edges(&pl.points).flat_map(|(a, b)| [a, (a + b) * 0.5]).filter_map(|q| ground.height(q)).collect();
    let average = (!heights.is_empty()).then(|| hundredth(heights.iter().sum::<f64>() / heights.len() as f64));
    Ok(json!({
        "id": id,
        "name": pl.name,
        "site_area_m2": m2(site),
        "buildable": regions.iter().map(|r| json!({"outer": r.outer, "holes": r.holes, "area_m2": m2(r.area())})).collect::<Vec<_>>(),
        "buildable_m2": m2(left),
        "buildable_m3": l.max_height.map(|h| (left * h / 1e7).round() / 100.0),
        "footprint_m2": m2(footprint),
        "coverage_pct": hundredth(coverage),
        "gross_floor_area_m2": m2(gross),
        "storeys": storeys.iter().map(|s| json!({"level": s.level, "name": m.level(s.level).map(|l| l.name.clone()), "area_m2": m2(s.area), "counted": s.counted})).collect::<Vec<_>>(),
        "far": (far * 1000.0).round() / 1000.0,
        "height": hundredth(height),
        "elements": mine.len(),
        "ground": average,
        "limits": {
            "setbacks": l.setbacks,
            "edge_roles": l.roles,
            "height_base": hundredth(l.base),
            "max_height": l.max_height,
            "max_coverage_pct": l.max_coverage_pct,
            "max_far": l.max_far,
        },
        "issue_count": count,
        "issues": issues,
    }))
}

/// Each setback's strip with the edge it is of.
fn strips_by_edge(pl: &PropertyLine, l: &Limits) -> Vec<(usize, Vec<P2>)> {
    let edges = l.setbacks.iter().enumerate().filter(|(_, s)| **s > 0.0).map(|(i, _)| i);
    edges.zip(strips(&pl.points, &l.setbacks)).collect()
}
