//! `building_dimension_plan`: a level's building dimension chains, planned natively without changing the model.
//! The plan classifies the level's walls, finds the outer side of each exterior wall, the building's bounds, centre
//! and junctions, and places the chains of its walls' layers and thickness, its facades' openings, the offsets
//! between parallel facades and the building's overall extents, each checked through a trial `Dimension`.

use std::collections::{BTreeMap, BTreeSet};

use super::room_plan::{Zone, anchor_in_zone, occupied, rect_box, zones_overlap};
use super::*;

const END_OFFSETS: [f64; 6] = [600.0, 1000.0, 1400.0, 1800.0, 2200.0, 2600.0];
const FACADE_OFFSETS: [f64; 6] = [900.0, 1300.0, 1700.0, 2100.0, 2500.0, 2900.0];
const OFFSET_DISTANCES: [f64; 5] = [600.0, 1000.0, 1400.0, 1800.0, 2200.0];
const OVERALL_OFFSETS: [f64; 6] = [1800.0, 2200.0, 2600.0, 3000.0, 3500.0, 4000.0];
const ANNOTATION_MARGIN: f64 = 200.0;
const SOLID_Z_LOW: f64 = 100.0;
const SOLID_Z_HIGH: f64 = 2300.0;
const TIE_TOL: f64 = 0.01;
const PARALLEL_TOL: f64 = 0.01;
const MIN_OFFSET: f64 = 1.0;
const OVERALL_GAP: f64 = 600.0;
const LINE_HALF_WIDTH: f64 = 50.0;
const TEXT_HALF_WIDTH: f64 = 150.0;
const MEASURE_TOL: f64 = 0.01;

/// Which chain groups `building_dimension_plan` includes; all of them by default.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Options {
    pub(crate) layers: bool,
    pub(crate) openings: bool,
    pub(crate) offsets: bool,
    pub(crate) overall: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self { layers: true, openings: true, offsets: true, overall: true }
    }
}

/// One chain of a building dimension plan; one future `dimension` call.
#[derive(Clone, Debug)]
pub(crate) struct Chain {
    pub(crate) key: String,
    pub(crate) group: &'static str,
    pub(crate) wall: Option<Guid>,
    pub(crate) order: i64,
    pub(crate) kind: DimKind,
    pub(crate) orient: Option<Orient>,
    pub(crate) ok: bool,
    pub(crate) reason: &'static str,
    pub(crate) heuristic: &'static str,
    pub(crate) refs: Vec<Reference>,
    pub(crate) at: Option<P2>,
    pub(crate) values: Vec<f64>,
}

/// What `building_dimension_plan` works out for one level; shared with `crate::building_dims`.
pub(crate) struct BuildingPlan {
    pub(crate) level: Guid,
    pub(crate) bounds: Vec<f64>,
    pub(crate) center: Option<P2>,
    pub(crate) exterior: Vec<Guid>,
    pub(crate) internal: Vec<Guid>,
    pub(crate) junctions: Vec<P2>,
    pub(crate) chains: Vec<Chain>,
    pub(crate) skipped: Vec<(Option<Guid>, &'static str)>,
}

/// The model-wide geometry the planner reuses across a level's plan and several automatic chains: 3D bounds of
/// every element once per call.
pub(crate) struct ModelCache {
    solids: BTreeMap<Id, [view3d::P3; 2]>,
}

impl ModelCache {
    pub(crate) fn new(m: &Model) -> ModelCache {
        let all: BTreeSet<Id> = m.elements.keys().copied().collect();
        ModelCache { solids: view3d::bounds_among(m, &all) }
    }
}

/// One level's analyzed walls, facade points, junctions, annotations and hosted openings; built once per level
/// and call (`building_dims::keep` reuses it for every automatic chain of the level).
pub(crate) struct Analysis {
    level: Guid,
    infos: Vec<WallInfo>,
    points: Vec<PointRef>,
    junctions: Vec<P2>,
    exterior: Vec<Guid>,
    internal: Vec<Guid>,
    skipped: Vec<(Option<Guid>, &'static str)>,
    bounds: Option<[f64; 4]>,
    anchors: Vec<(Option<Id>, P2)>,
    hosted: BTreeMap<Guid, Vec<(f64, Id)>>,
    z0: f64,
    z1: f64,
}

struct WallInfo {
    guid: Guid,
    axis: Axis,
    length: f64,
    boundaries: Vec<f64>,
    outer_layer: u32,
    external: bool,
    outer: &'static str,
    layered: bool,
    curtain: bool,
    chainable: bool,
}

struct PointRef {
    id: Guid,
    layer: u32,
    end: End,
    point: P2,
}

struct Candidate {
    at: P2,
    line_center: P2,
    dir: P2,
    half_span: f64,
    texts: Vec<(P2, f64)>,
    /// The distance `D` of an overall chain, and which side of the building it lies on.
    overall: Option<(&'static str, f64)>,
}

struct Pending {
    key: String,
    group: &'static str,
    wall: Option<Guid>,
    rank: (u8, u8),
    kind: DimKind,
    orient: Option<Orient>,
    refs: Vec<Reference>,
    expected: Vec<f64>,
    candidates: Vec<Candidate>,
    failure: &'static str,
}

/// A wall's outer face beyond its layers: `"left"` or `"right"`.
fn is_curtain(m: &Model, w: &Wall) -> bool {
    w.panel_of.is_some() || m.types.wall.get(&w.type_name).is_some_and(|t| t.curtain.is_some())
}

/// Whether a wall is external and which side is its outer one: by its type's Wall Function, or for a generic
/// type by rooms on either side of it.
fn classify(m: &Model, w: &Wall, axis: &Axis, rooms: &crate::rooms::Rooms) -> (bool, &'static str) {
    let function = m.types.wall.get(&w.type_name).map_or(WallFunction::Generic, |t| t.function);
    let sides = || {
        let len = axis.length();
        if len <= TOL {
            return (false, false);
        }
        let mid = len / 2.0;
        let centre = axis.at(mid, 0.0);
        let left = axis.tangent(mid).perp();
        let (ext, int) = walls::faces(m, w);
        let distance = ext.abs().max(int.abs()) + 300.0;
        (rooms.room_at(w.level, centre + left * distance).is_some(), rooms.room_at(w.level, centre - left * distance).is_some())
    };
    match function {
        WallFunction::Exterior => {
            let (l, r) = sides();
            (true, if l && !r { "right" } else { "left" })
        }
        WallFunction::Generic => {
            let (l, r) = sides();
            if l && !r {
                (true, "right")
            } else if r && !l {
                (true, "left")
            } else {
                (false, "left")
            }
        }
        WallFunction::Interior | WallFunction::Foundation | WallFunction::Retaining | WallFunction::Soffit | WallFunction::CoreShaft => {
            (false, "left")
        }
    }
}

fn text_len(segment: f64) -> f64 {
    let s = segment.abs();
    (0.6 * s).clamp(400.0_f64.min(s), s)
}

fn end_rank(end: End) -> u8 {
    match end {
        End::Start => 0,
        End::End => 1,
    }
}

fn dedup_points(mut pts: Vec<P2>) -> Vec<P2> {
    pts.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
    pts.dedup_by(|a, b| a.dist(*b) <= TIE_TOL);
    pts
}

#[inline]
fn rounded(x: f64) -> f64 {
    let v = hundredth(x);
    if v == 0.0 { 0.0 } else { v }
}

fn round_point(p: P2) -> P2 {
    P2(rounded(p.0), rounded(p.1))
}

fn round_points(pts: Vec<P2>) -> Vec<P2> {
    let mut out: Vec<P2> = pts.into_iter().map(round_point).collect();
    out.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
    out.dedup_by(|a, b| a.dist(*b) <= TIE_TOL);
    out
}

fn zones_of(c: &Candidate) -> Vec<Zone> {
    let mut zones = Vec::with_capacity(1 + c.texts.len());
    zones.push(Zone { cx: c.line_center.0, cy: c.line_center.1, ax: c.dir.0, ay: c.dir.1, hl: c.half_span, hw: LINE_HALF_WIDTH });
    for &(p, len) in &c.texts {
        zones.push(Zone { cx: p.0, cy: p.1, ax: c.dir.0, ay: c.dir.1, hl: len / 2.0, hw: TEXT_HALF_WIDTH });
    }
    zones
}

fn rect_overlap(a: [f64; 4], b: [f64; 4]) -> f64 {
    let w = a[2].min(b[2]) - a[0].max(b[0]);
    let h = a[3].min(b[3]) - a[1].max(b[1]);
    if w > 0.0 && h > 0.0 { w * h } else { 0.0 }
}

/// How much a candidate overlaps what is there: 0 when free; the area of its intersections otherwise.
fn overlap_score(zones: &[Zone], anchors: &[P2], solids: &BTreeMap<Id, [view3d::P3; 2]>, z0: f64, z1: f64, created: &[Zone]) -> f64 {
    let mut score = 0.0;
    for zone in zones {
        let box_now = rect_box(zone, 0.0);
        for a in anchors {
            if anchor_in_zone(a.0, a.1, zone, ANNOTATION_MARGIN) {
                let anchor_box = [a.0 - ANNOTATION_MARGIN, a.1 - ANNOTATION_MARGIN, a.0 + ANNOTATION_MARGIN, a.1 + ANNOTATION_MARGIN];
                score += rect_overlap(box_now, anchor_box).max(1.0);
            }
        }
        for [lo, hi] in solids.values() {
            if lo[2] <= z1 && z0 <= hi[2] {
                score += rect_overlap(box_now, [lo[0], lo[1], hi[0], hi[1]]);
            }
        }
        for other in created {
            score += rect_overlap(box_now, rect_box(other, 0.0));
        }
    }
    score
}

fn is_free(zones: &[Zone], anchors: &[P2], solids: &BTreeMap<Id, [view3d::P3; 2]>, z0: f64, z1: f64, created: &[Zone]) -> bool {
    for zone in zones {
        if anchors.iter().any(|a| anchor_in_zone(a.0, a.1, zone, ANNOTATION_MARGIN)) {
            return false;
        }
        if occupied(rect_box(zone, 0.5), z0, z1, solids) {
            return false;
        }
        if created.iter().any(|other| zones_overlap(zone, other)) {
            return false;
        }
    }
    true
}

fn values_match(values: &[f64], expected: &[f64]) -> bool {
    if values.len() != expected.len() || values.is_empty() {
        return false;
    }
    let close = |a: f64, b: f64| (a.abs() - b.abs()).abs() <= MEASURE_TOL;
    values.iter().zip(expected).all(|(v, e)| close(*v, *e)) || values.iter().rev().zip(expected).all(|(v, e)| close(*v, *e))
}

/// Analyzes `level` once: walls and their classification, exterior faces' ends, junctions, annotations and hosted
/// openings. [`plan_with`] reuses it for every automatic chain of the level.
pub(crate) fn analyze(m: &Model, level: Guid) -> Analysis {
    let mut walls: Vec<(Id, &Wall)> = m
        .elements
        .iter()
        .filter_map(|(id, e)| match e {
            Element::Wall(w) if w.level == level => Some((*id, w)),
            _ => None,
        })
        .collect();
    walls.sort_by_key(|(id, _)| *id);
    let rooms = crate::rooms::Rooms::new(m);
    let mut infos: Vec<WallInfo> = Vec::new();
    let mut skipped: Vec<(Option<Guid>, &'static str)> = Vec::new();
    let mut exterior: Vec<Guid> = Vec::new();
    let mut internal: Vec<Guid> = Vec::new();
    for (id, w) in &walls {
        let guid = m.guid(*id);
        let axis = Axis::of(w);
        let length = axis.length();
        let boundaries = walls::boundaries(m, w);
        let thickness = (boundaries[0] - boundaries[boundaries.len() - 1]).abs();
        let curtain = is_curtain(m, w);
        let (external, outer) = classify(m, w, &axis, &rooms);
        let outer_layer = if outer == "left" { 0 } else { boundaries.len().saturating_sub(1) as u32 };
        let layered = m.types.wall.get(&w.type_name).is_some_and(|t| t.layers.len() >= 2);
        let chainable = !curtain && w.arc == 0.0 && length > TOL && thickness > TOL;
        if curtain {
            skipped.push((Some(guid), "curtain wall"));
        } else if w.arc != 0.0 {
            skipped.push((Some(guid), "curved wall"));
        } else if length <= TOL || thickness <= TOL {
            skipped.push((Some(guid), "degenerate wall"));
        }
        if external {
            exterior.push(guid);
        } else {
            internal.push(guid);
        }
        infos.push(WallInfo { guid, axis, length, boundaries, outer_layer, external, outer, layered, curtain, chainable });
    }

    // The ends of every exterior wall's outer face, and their references, for the bounds and overall extents.
    let mut points: Vec<PointRef> = Vec::new();
    for info in infos.iter().filter(|i| i.external && i.chainable) {
        let off = info.boundaries[info.outer_layer as usize];
        for (end, station) in [(End::Start, 0.0), (End::End, info.length)] {
            points.push(PointRef { id: info.guid, layer: info.outer_layer, end, point: info.axis.at(station, off) });
        }
    }

    // Junctions: every wall's ends that meet another wall's end or lie on another wall's location line.
    let loc: Vec<(Guid, P2, P2)> = infos.iter().filter(|i| !i.curtain).map(|i| (i.guid, i.axis.start, i.axis.end)).collect();
    let mut junction_pts = Vec::new();
    for (guid, a, b) in &loc {
        for p in [*a, *b] {
            let hit = loc
                .iter()
                .any(|(other, c, d)| other != guid && (p.dist(*c) <= 1.0 || p.dist(*d) <= 1.0 || geom::dist_to_segment(p, *c, *d) <= 1.0));
            if hit {
                junction_pts.push(p);
            }
        }
    }
    let junctions = round_points(dedup_points(junction_pts));

    // Hosted openings of the level's walls in one pass, ordered along each wall.
    let wall_guids: BTreeSet<Guid> = infos.iter().map(|i| i.guid).collect();
    let mut hosted: BTreeMap<Guid, Vec<(f64, Id)>> = BTreeMap::new();
    let mut anchors: Vec<(Option<Id>, P2)> = Vec::new();
    for (id, e) in m.elements.iter() {
        if let Element::Door(o) | Element::Window(o) = e
            && wall_guids.contains(&o.host)
        {
            hosted.entry(o.host).or_default().push((m.opening_middle(o).0, *id));
        }
        if m.level_of(e) != Some(level) {
            continue;
        }
        let anchor = match e {
            Element::Text(n) => Some(n.at),
            Element::Tag(t) => m.anchor(t.host).map(|a| a + t.offset),
            Element::Dimension(d) => Some(d.at),
            Element::Spot(sp) => Some(sp.at),
            Element::Annotation(a) => Some(a.at),
            _ => None,
        };
        if let Some(a) = anchor {
            anchors.push((matches!(e, Element::Dimension(_)).then_some(*id), a));
        }
    }
    for list in hosted.values_mut() {
        list.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    }

    let bounds = if points.is_empty() {
        None
    } else {
        let min_x = points.iter().map(|p| p.point.0).fold(f64::INFINITY, f64::min);
        let max_x = points.iter().map(|p| p.point.0).fold(f64::NEG_INFINITY, f64::max);
        let min_y = points.iter().map(|p| p.point.1).fold(f64::INFINITY, f64::min);
        let max_y = points.iter().map(|p| p.point.1).fold(f64::NEG_INFINITY, f64::max);
        Some([min_x, min_y, max_x, max_y])
    };
    let elev = m.elevation(level);
    Analysis {
        level,
        infos,
        points,
        junctions,
        exterior,
        internal,
        skipped,
        bounds,
        anchors,
        hosted,
        z0: elev + SOLID_Z_LOW,
        z1: elev + SOLID_Z_HIGH,
    }
}

/// Plans the building dimension chains of `analysis`'s level.
pub(crate) fn plan_with(m: &Model, analysis: &Analysis, cache: &ModelCache, options: &Options, exclude_dim: Option<Id>) -> BuildingPlan {
    let Some([min_x, min_y, max_x, max_y]) = analysis.bounds else {
        return BuildingPlan {
            level: analysis.level,
            bounds: Vec::new(),
            center: None,
            exterior: Vec::new(),
            internal: analysis.internal.clone(),
            junctions: analysis.junctions.clone(),
            chains: Vec::new(),
            skipped: analysis.skipped.clone(),
        };
    };
    let infos = &analysis.infos;
    let points = &analysis.points;
    let center = P2((min_x + max_x) / 2.0, (min_y + max_y) / 2.0);

    let mut pendings: Vec<Pending> = Vec::new();

    if options.layers {
        for info in infos.iter().filter(|i| i.external && i.chainable && i.layered) {
            let bs = &info.boundaries;
            let n = bs.len() - 1;
            let mid = info.length / 2.0;
            let dir = info.axis.tangent(mid).perp();
            let mid_off = (bs[0] + bs[n]) / 2.0;
            let at_end = info.axis.start.dist(center) <= info.axis.end.dist(center);
            let station = |d: f64| if at_end { info.length + d } else { -d };

            let refs: Vec<Reference> = (0..=n).map(|k| Reference::line(info.guid, Face::Layer(k as u32))).collect();
            let expected: Vec<f64> = (0..n).map(|k| (bs[k] - bs[k + 1]).abs()).collect();
            let candidates: Vec<Candidate> = END_OFFSETS
                .iter()
                .map(|&d| {
                    let s = station(d);
                    let at = info.axis.at(s, 0.0);
                    let texts = (0..n).map(|k| (info.axis.at(s, (bs[k] + bs[k + 1]) / 2.0), text_len(bs[k] - bs[k + 1]))).collect();
                    Candidate {
                        at,
                        line_center: info.axis.at(s, mid_off),
                        dir,
                        half_span: (bs[0] - bs[n]).abs() / 2.0,
                        texts,
                        overall: None,
                    }
                })
                .filter(|c| c.at.is_finite() && c.line_center.is_finite())
                .collect();
            pendings.push(Pending {
                key: format!("wall:{}:layers", info.guid),
                group: "layers",
                wall: Some(info.guid),
                rank: (0, 0),
                kind: DimKind::Aligned,
                orient: None,
                refs,
                expected,
                candidates,
                failure: "",
            });

            let thick_refs = vec![Reference::line(info.guid, Face::Layer(0)), Reference::line(info.guid, Face::Layer(n as u32))];
            let thick_candidates: Vec<Candidate> = END_OFFSETS
                .iter()
                .map(|&d| {
                    let s = station(d + 400.0);
                    let at = info.axis.at(s, 0.0);
                    let texts = vec![(info.axis.at(s, mid_off), text_len(bs[0] - bs[n]))];
                    Candidate {
                        at,
                        line_center: info.axis.at(s, mid_off),
                        dir,
                        half_span: (bs[0] - bs[n]).abs() / 2.0,
                        texts,
                        overall: None,
                    }
                })
                .filter(|c| c.at.is_finite() && c.line_center.is_finite())
                .collect();
            pendings.push(Pending {
                key: format!("wall:{}:thickness", info.guid),
                group: "thickness",
                wall: Some(info.guid),
                rank: (0, 1),
                kind: DimKind::Aligned,
                orient: None,
                refs: thick_refs,
                expected: vec![(bs[0] - bs[n]).abs()],
                candidates: thick_candidates,
                failure: "",
            });
        }
    }

    if options.openings {
        for info in infos.iter().filter(|i| i.external && i.chainable) {
            let Some(hosted) = analysis.hosted.get(&info.guid) else { continue };
            if hosted.is_empty() {
                continue;
            }
            let key = format!("wall:{}:openings", info.guid);
            let mut stations: Vec<(f64, Reference)> = Vec::with_capacity(hosted.len() * 2 + 2);
            let mut broken = false;
            // A reference's station is where its line stands along the wall: a joined wall's end face line lies
            // on its outline (a corner past the centre line), so it is taken from the line, not 0 or the length.
            let mut push = |r: Reference| {
                let Ok(line) = m.reference_line(&r) else {
                    broken = true;
                    return;
                };
                let p = P2((line.0.0 + line.1.0) / 2.0, (line.0.1 + line.1.1) / 2.0);
                let s = (p - info.axis.start).dot(info.axis.tangent(0.0));
                if s.is_finite() {
                    stations.push((s, r));
                } else {
                    broken = true;
                }
            };
            push(Reference::line(info.guid, Face::Start));
            for &(_, id) in hosted {
                let og = m.guid(id);
                for face in [Face::Start, Face::End] {
                    push(Reference::line(og, face));
                }
            }
            push(Reference::line(info.guid, Face::End));
            // Stations along the wall in order; those within 0.01 mm of the previous one drop the later ref.
            stations.sort_by(|a, b| a.0.total_cmp(&b.0));
            let mut kept: Vec<(f64, Reference)> = Vec::with_capacity(stations.len());
            for (s, r) in stations {
                if kept.last().is_some_and(|(prev, _)| s <= *prev + TIE_TOL) {
                    continue;
                }
                kept.push((s, r));
            }
            let failed = broken || kept.len() < 2 || kept.windows(2).any(|w| w[1].0 - w[0].0 <= TIE_TOL);
            if failed {
                pendings.push(Pending {
                    key,
                    group: "openings",
                    wall: Some(info.guid),
                    rank: (1, 0),
                    kind: DimKind::Aligned,
                    orient: None,
                    refs: Vec::new(),
                    expected: Vec::new(),
                    candidates: Vec::new(),
                    failure: "",
                });
                continue;
            }
            let refs: Vec<Reference> = kept.iter().map(|(_, r)| *r).collect();
            let expected: Vec<f64> = kept.windows(2).map(|w| w[1].0 - w[0].0).collect();
            let len = info.length;
            let dir = info.axis.tangent(len / 2.0);
            let outer_off = info.boundaries[info.outer_layer as usize];
            let sign = if info.outer == "left" { 1.0 } else { -1.0 };
            let (lo, hi) = (kept[0].0, kept[kept.len() - 1].0);
            let span_mid = (lo + hi) / 2.0;
            let candidates: Vec<Candidate> = FACADE_OFFSETS
                .iter()
                .map(|&d| {
                    let off = outer_off + sign * d;
                    let at = info.axis.at(len / 2.0, off);
                    let line_center = info.axis.at(span_mid, off);
                    let texts = kept.windows(2).map(|w| (info.axis.at((w[0].0 + w[1].0) / 2.0, off), text_len(w[1].0 - w[0].0))).collect();
                    Candidate { at, line_center, dir, half_span: (hi - lo) / 2.0, texts, overall: None }
                })
                .filter(|c| c.at.is_finite() && c.line_center.is_finite())
                .collect();
            pendings.push(Pending {
                key,
                group: "openings",
                wall: Some(info.guid),
                rank: (1, 0),
                kind: DimKind::Aligned,
                orient: None,
                refs,
                expected,
                candidates,
                failure: "",
            });
        }
    }

    if options.offsets {
        struct Facade {
            guid: Guid,
            layer: u32,
            p0: P2,
            p1: P2,
            off: f64,
        }
        let mut groups: Vec<(P2, Vec<Facade>)> = Vec::new();
        for info in infos.iter().filter(|i| i.external && i.chainable) {
            let off = info.boundaries[info.outer_layer as usize];
            let p0 = info.axis.at(0.0, off);
            let p1 = info.axis.at(info.length, off);
            let raw = (p1 - p0).unit();
            let u = if raw.0 < 0.0 || (raw.0 == 0.0 && raw.1 < 0.0) { P2(-raw.0, -raw.1) } else { raw };
            let n = u.perp();
            let facade = Facade { guid: info.guid, layer: info.outer_layer, p0, p1, off: p0.dot(n) };
            match groups.iter_mut().find(|(gu, _)| gu.cross(u).abs() <= PARALLEL_TOL) {
                Some((_, list)) => list.push(facade),
                None => groups.push((u, vec![facade])),
            }
        }
        let mut seen: BTreeSet<String> = BTreeSet::new();
        for (u, list) in &groups {
            let normal = u.perp();
            // One representative (the smallest id) per unique offset, rounded to 0.01 mm.
            let mut unique: Vec<(f64, &Facade)> = Vec::new();
            for f in list {
                let key = (f.off * 100.0).round();
                if !unique.iter().any(|(o, _)| (o * 100.0).round() == key) {
                    unique.push((f.off, f));
                }
            }
            unique.sort_by(|a, b| a.0.total_cmp(&b.0));
            for pair in unique.windows(2) {
                let (off_a, a) = pair[0];
                let (off_b, b) = pair[1];
                let delta = off_b - off_a;
                if delta < MIN_OFFSET {
                    continue;
                }
                let ta: Vec<f64> = [a.p0, a.p1].iter().map(|p| p.dot(*u)).collect();
                let tb: Vec<f64> = [b.p0, b.p1].iter().map(|p| p.dot(*u)).collect();
                let lo = ta[0].min(ta[1]).max(tb[0].min(tb[1]));
                let hi = ta[0].max(ta[1]).min(tb[0].max(tb[1]));
                if hi - lo < MIN_OFFSET {
                    continue;
                }
                let (first, second) = if a.guid <= b.guid { (a, b) } else { (b, a) };
                let key = format!("offset:{}:{}", first.guid, second.guid);
                if !seen.insert(key.clone()) {
                    continue;
                }
                let mid = (off_a + off_b) / 2.0;
                let refs = vec![Reference::line(a.guid, Face::Layer(a.layer)), Reference::line(b.guid, Face::Layer(b.layer))];
                let dir = normal;
                let candidates: Vec<Candidate> = OFFSET_DISTANCES
                    .iter()
                    .map(|&d| {
                        let at = *u * (hi + d) + normal * mid;
                        Candidate { at, line_center: at, dir, half_span: delta / 2.0, texts: vec![(at, text_len(delta))], overall: None }
                    })
                    .filter(|c| c.at.is_finite())
                    .collect();
                pendings.push(Pending {
                    key,
                    group: "offsets",
                    wall: None,
                    rank: (2, 0),
                    kind: DimKind::Aligned,
                    orient: None,
                    refs,
                    expected: vec![delta],
                    candidates,
                    failure: "",
                });
            }
        }
    }

    if options.overall {
        let ref_of = |p: &PointRef| Reference { id: p.id, face: Face::Layer(p.layer), point: Some(p.end), link: None };
        let pick_min_x = points
            .iter()
            .filter(|p| (p.point.0 - min_x).abs() <= TIE_TOL)
            .min_by(|a, b| a.point.1.total_cmp(&b.point.1).then_with(|| a.id.cmp(&b.id)).then(end_rank(a.end).cmp(&end_rank(b.end))));
        let pick_max_x = points
            .iter()
            .filter(|p| (p.point.0 - max_x).abs() <= TIE_TOL)
            .min_by(|a, b| a.point.1.total_cmp(&b.point.1).then_with(|| a.id.cmp(&b.id)).then(end_rank(a.end).cmp(&end_rank(b.end))));
        if let (Some(lo), Some(hi)) = (pick_min_x, pick_max_x) {
            let span = (hi.point.0 - lo.point.0).abs();
            let xs = (min_x + max_x) / 2.0;
            let candidates: Vec<Candidate> = OVERALL_OFFSETS
                .iter()
                .map(|&d| {
                    let at = P2(xs, min_y - d);
                    Candidate {
                        at,
                        line_center: at,
                        dir: P2(1.0, 0.0),
                        half_span: span / 2.0,
                        texts: vec![(at, text_len(span))],
                        overall: Some(("bottom", d)),
                    }
                })
                .filter(|c| c.at.is_finite())
                .collect();
            pendings.push(Pending {
                key: "overall:horizontal".into(),
                group: "overall",
                wall: None,
                rank: (3, 0),
                kind: DimKind::Linear,
                orient: Some(Orient::Horizontal),
                refs: vec![ref_of(lo), ref_of(hi)],
                expected: vec![span],
                candidates,
                failure: "",
            });
        }
        let pick_min_y = points
            .iter()
            .filter(|p| (p.point.1 - min_y).abs() <= TIE_TOL)
            .min_by(|a, b| a.point.0.total_cmp(&b.point.0).then_with(|| a.id.cmp(&b.id)).then(end_rank(a.end).cmp(&end_rank(b.end))));
        let pick_max_y = points
            .iter()
            .filter(|p| (p.point.1 - max_y).abs() <= TIE_TOL)
            .min_by(|a, b| a.point.0.total_cmp(&b.point.0).then_with(|| a.id.cmp(&b.id)).then(end_rank(a.end).cmp(&end_rank(b.end))));
        if let (Some(lo), Some(hi)) = (pick_min_y, pick_max_y) {
            let span = (hi.point.1 - lo.point.1).abs();
            let ys = (min_y + max_y) / 2.0;
            let candidates: Vec<Candidate> = OVERALL_OFFSETS
                .iter()
                .map(|&d| {
                    let at = P2(max_x + d, ys);
                    Candidate {
                        at,
                        line_center: at,
                        dir: P2(0.0, 1.0),
                        half_span: span / 2.0,
                        texts: vec![(at, text_len(span))],
                        overall: Some(("right", d)),
                    }
                })
                .filter(|c| c.at.is_finite())
                .collect();
            pendings.push(Pending {
                key: "overall:vertical".into(),
                group: "overall",
                wall: None,
                rank: (3, 0),
                kind: DimKind::Linear,
                orient: Some(Orient::Vertical),
                refs: vec![ref_of(lo), ref_of(hi)],
                expected: vec![span],
                candidates,
                failure: "",
            });
        }
    }

    pendings.sort_by(|a, b| a.rank.cmp(&b.rank).then_with(|| a.key.cmp(&b.key)));

    let anchors: Vec<P2> = analysis.anchors.iter().filter(|(id, _)| exclude_dim.is_none() || *id != exclude_dim).map(|(_, p)| *p).collect();
    let solids = &cache.solids;
    let (z0, z1) = (analysis.z0, analysis.z1);
    let mut created: Vec<Zone> = Vec::new();
    let mut placed_at: Vec<P2> = Vec::new();
    let mut chains: Vec<Chain> = Vec::new();
    for (order, pending) in pendings.into_iter().enumerate() {
        let mut chosen: Option<(&Candidate, &'static str)> = None;
        let mut least: Option<(&Candidate, f64)> = None;
        for cand in &pending.candidates {
            if let Some((side, d)) = cand.overall {
                let need = placed_at
                    .iter()
                    .map(|p| match side {
                        "bottom" => (min_y - p.1).max(0.0),
                        _ => (p.0 - max_x).max(0.0),
                    })
                    .fold(0.0_f64, f64::max);
                if d < need + OVERALL_GAP {
                    continue;
                }
            }
            let zones = zones_of(cand);
            if is_free(&zones, &anchors, solids, z0, z1, &created) {
                chosen = Some((cand, ""));
                break;
            }
            let score = overlap_score(&zones, &anchors, solids, z0, z1, &created);
            if least.is_none_or(|(_, best)| score < best) {
                least = Some((cand, score));
            }
        }
        let picked = chosen.or_else(|| least.map(|(c, _)| (c, "overlap")));
        let failure = if pending.failure.is_empty() { "no reference could be attached" } else { pending.failure };
        let Some((cand, heuristic)) = picked else {
            chains.push(failed_chain(pending, order, failure));
            continue;
        };
        let zones = zones_of(cand);
        let at = cand.at;
        let trial = Dimension {
            level: analysis.level,
            kind: pending.kind,
            orient: pending.orient,
            refs: pending.refs.clone(),
            at,
            ..Dimension::default()
        };
        let values: Vec<f64> = m.dimension_values(&trial);
        if !values_match(&values, &pending.expected) {
            chains.push(failed_chain(pending, order, failure));
            continue;
        }
        created.extend(zones);
        placed_at.push(at);
        chains.push(Chain {
            key: pending.key,
            group: pending.group,
            wall: pending.wall,
            order: order as i64,
            kind: pending.kind,
            orient: pending.orient,
            ok: true,
            reason: "",
            heuristic,
            refs: pending.refs,
            at: Some(round_point(at)),
            values: values.into_iter().map(rounded).collect(),
        });
    }

    BuildingPlan {
        level: analysis.level,
        bounds: vec![rounded(min_x), rounded(min_y), rounded(max_x), rounded(max_y)],
        center: Some(round_point(center)),
        exterior: analysis.exterior.clone(),
        internal: analysis.internal.clone(),
        junctions: analysis.junctions.clone(),
        chains,
        skipped: analysis.skipped.clone(),
    }
}

fn failed_chain(pending: Pending, order: usize, reason: &'static str) -> Chain {
    Chain {
        key: pending.key,
        group: pending.group,
        wall: pending.wall,
        order: order as i64,
        kind: pending.kind,
        orient: pending.orient,
        ok: false,
        reason,
        heuristic: "",
        refs: Vec::new(),
        at: None,
        values: Vec::new(),
    }
}

/// `building_dimension_plan`: plan a level's building dimension chains without changing the model.
pub(super) fn building_dimension_plan(s: &mut Session, p: &Value) -> R {
    let c = "building_dimension_plan";
    let given = p.get("level").filter(|v| !v.is_null()).ok_or_else(|| bad(c, "`level` is required: a level's id or GUID"))?;
    let id = element_id(c, &s.model, given)?;
    let m = &s.model;
    let Some(Element::Level(_)) = m.elements.get(id) else {
        let what = m.elements.get(id).map_or("nothing", |e| e.category());
        return Err(bad(c, format!("`level` must name a level, and {id} is a {what}")));
    };
    let level = m.guid(id);
    let options = Options {
        layers: optional_flag(c, p, "layers")?.unwrap_or(true),
        openings: optional_flag(c, p, "openings")?.unwrap_or(true),
        offsets: optional_flag(c, p, "offsets")?.unwrap_or(true),
        overall: optional_flag(c, p, "overall")?.unwrap_or(true),
    };
    let analysis = analyze(m, level);
    let cache = ModelCache::new(m);
    let plan = plan_with(m, &analysis, &cache, &options, None);
    let chains: Vec<Value> = plan
        .chains
        .iter()
        .map(|ch| {
            json!({
                "key": ch.key,
                "group": ch.group,
                "wall": ch.wall,
                "order": ch.order,
                "kind": ch.kind,
                "orient": ch.orient,
                "ok": ch.ok,
                "reason": ch.reason,
                "heuristic": ch.heuristic,
                "refs": &ch.refs,
                "at": ch.at.map(|a| json!([a.0, a.1])),
                "values": &ch.values,
            })
        })
        .collect();
    Ok(json!({
        "level": plan.level,
        "bounds": &plan.bounds,
        "center": plan.center.map(|p| json!([p.0, p.1])),
        "exterior_walls": &plan.exterior,
        "internal_walls": &plan.internal,
        "junctions": plan.junctions.iter().map(|p| json!([p.0, p.1])).collect::<Vec<_>>(),
        "chains": chains,
        "skipped": plan.skipped.iter().map(|(w, r)| json!({"wall": w, "reason": r})).collect::<Vec<_>>(),
    }))
}
