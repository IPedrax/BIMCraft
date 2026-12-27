//! `room_dimension_plan`: the two internal dimensions script 09 places in a room, planned natively without
//! changing the model. The rules are script 09's: the room's axes from its longest edge, candidate lines at
//! fixed fractions, the text zone and the line's thin box kept clear of annotations, solids and each other,
//! and references the `dimension` command accepts.

use super::*;

const FRACTIONS: [f64; 7] = [0.5, 0.35, 0.65, 0.25, 0.75, 0.15, 0.85];
const COMPLEX_FRACTIONS: [f64; 3] = [0.5, 0.35, 0.65];
const MIN_EXTENT: f64 = 100.0;
const MIN_INSIDE: i32 = 3;
const ANNOTATION_MARGIN: f64 = 200.0;
const NEAR_OUTLINE: f64 = 350.0;
const SOLID_Z_LOW: f64 = 100.0;
const SOLID_Z_HIGH: f64 = 2300.0;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Axis {
    U,
    V,
}

impl Axis {
    fn label(self) -> &'static str {
        match self {
            Axis::U => "length",
            Axis::V => "width",
        }
    }
}

#[derive(Clone, Copy)]
struct Edge {
    x1: f64,
    y1: f64,
    x2: f64,
    y2: f64,
    pu: f64,
    pv: f64,
}

struct Info {
    ux: f64,
    uy: f64,
    vx: f64,
    vy: f64,
    rect: bool,
    u_min: Option<f64>,
    u_max: Option<f64>,
    v_min: Option<f64>,
    v_max: Option<f64>,
    u_min_edges: Vec<Edge>,
    u_max_edges: Vec<Edge>,
    v_min_edges: Vec<Edge>,
    v_max_edges: Vec<Edge>,
}

#[derive(Clone, Copy)]
pub(super) struct Zone {
    pub(super) cx: f64,
    pub(super) cy: f64,
    pub(super) ax: f64,
    pub(super) ay: f64,
    pub(super) hl: f64,
    pub(super) hw: f64,
}

struct Chosen {
    center: P2,
    zone: Zone,
    overlap_heuristic: bool,
    inside_heuristic: bool,
}

struct Context<'a> {
    outline: &'a [P2],
    holes: &'a [Vec<P2>],
    z0: f64,
    z1: f64,
    anchors: Vec<P2>,
    created: Vec<Zone>,
    solids: bool,
    bounds: &'a BTreeMap<Id, [view3d::P3; 2]>,
}

struct Placement {
    axis: &'static str,
    ok: bool,
    reason: &'static str,
    heuristic: &'static str,
    refs: Vec<Reference>,
    at: Option<P2>,
    values: Vec<f64>,
}

impl Placement {
    fn failed(axis: &'static str, reason: &'static str) -> Placement {
        Placement { axis, ok: false, reason, heuristic: "", refs: Vec::new(), at: None, values: Vec::new() }
    }
}

fn placement_json(c: &str, p: &Placement) -> Result<Value, String> {
    let refs = serde_json::to_value(&p.refs).map_err(|e| bad(c, format!("the planned references aren't JSON: {e}")))?;
    let at = p.at.map_or(Value::Null, |a| json!([a.0, a.1]));
    Ok(json!({
        "axis": p.axis,
        "ok": p.ok,
        "reason": p.reason,
        "heuristic": p.heuristic,
        "refs": refs,
        "at": at,
        "values": &p.values,
    }))
}

/// `room_dimension_plan`: plan the room's length and width dimensions from the current model, changing nothing.
pub(super) fn room_dimension_plan(s: &mut Session, p: &Value) -> R {
    let c = "room_dimension_plan";
    let given = p.get("room").filter(|v| !v.is_null()).ok_or_else(|| bad(c, "`room` is required: a room's id or GUID"))?;
    let id = element_id(c, &s.model, given)?;
    let area = match string(c, p, "room_area")? {
        Some(name) => RoomArea::parse(&name).ok_or_else(|| bad(c, format!("`room_area` is centre, finish or wall, not `{name}`")))?,
        None => RoomArea::Finish,
    };
    let m = &s.model;
    let Some(Element::Room(room)) = m.elements.get(id) else {
        let what = m.elements.get(id).map_or("nothing", |e| e.category());
        return Err(bad(c, format!("`room` must name a room, and {id} is a {what}")));
    };
    let rooms = crate::rooms::Rooms::new(m);
    let placements = match rooms.bound(room, area) {
        Ok(region) if region.outer.len() >= 3 => match analyze_room(&region.outer) {
            Some(info) => plan_room(c, m, &s.views, room, &region.outer, &region.holes, &info)?,
            None => [Placement::failed("length", "degenerate outline"), Placement::failed("width", "degenerate outline")],
        },
        Ok(_) => [Placement::failed("length", "degenerate outline"), Placement::failed("width", "degenerate outline")],
        Err(_) => [Placement::failed("length", "not enclosed"), Placement::failed("width", "not enclosed")],
    };
    let length = placement_json(c, &placements[0])?;
    let width = placement_json(c, &placements[1])?;
    Ok(json!({"room": id, "room_area": area.name(), "placements": [length, width]}))
}

fn plan_room(
    c: &str,
    m: &Arc<Model>,
    views: &crate::link::Views,
    room: &Room,
    outline: &[P2],
    holes: &[Vec<P2>],
    info: &Info,
) -> Result<[Placement; 2], String> {
    let level = room.level;
    let elev = m.elevation(level);
    let (z0, z1) = (elev + SOLID_Z_LOW, elev + SOLID_Z_HIGH);
    let anchors = annotation_anchors(m, level, outline);
    let all: BTreeSet<Id> = m.elements.keys().copied().collect();
    let bounds = view3d::bounds_among(m, &all);
    let solids = room_has_solids(outline, z0, z1, &bounds);
    let mut ctx = Context { outline, holes, z0, z1, anchors, created: Vec::new(), solids, bounds: &bounds };
    let u = place_axis(c, m, views, level, info, &mut ctx, Axis::U);
    let v = place_axis(c, m, views, level, info, &mut ctx, Axis::V);
    Ok([u, v])
}

fn place_axis(c: &str, m: &Arc<Model>, views: &crate::link::Views, level: Guid, info: &Info, ctx: &mut Context, axis: Axis) -> Placement {
    let label = axis.label();
    let (Some(u_min), Some(u_max), Some(v_min), Some(v_max)) = (info.u_min, info.u_max, info.v_min, info.v_max) else {
        return Placement::failed(label, "no parallel opposite edges");
    };
    let extent = match axis {
        Axis::U => u_max - u_min,
        Axis::V => v_max - v_min,
    };
    if extent < MIN_EXTENT {
        return Placement::failed(label, "room too narrow");
    }
    let Some(chosen) = choose_candidate(info, ctx, axis, u_min, u_max, v_min, v_max) else {
        return Placement::failed(label, "no free place inside room");
    };
    let at = chosen.center;
    let Some((refs, values)) = try_dimension(c, m, views, level, info, axis, at) else {
        return Placement::failed(label, "no reference could be attached");
    };
    ctx.created.push(chosen.zone);
    let heuristic = if chosen.overlap_heuristic {
        "overlap"
    } else if chosen.inside_heuristic {
        "inside"
    } else {
        ""
    };
    Placement { axis: label, ok: true, reason: "", heuristic, refs, at: Some(at), values }
}

fn choose_candidate(info: &Info, ctx: &Context, axis: Axis, u_min: f64, u_max: f64, v_min: f64, v_max: f64) -> Option<Chosen> {
    let (length, along_x, along_y) = match axis {
        Axis::U => (u_max - u_min, info.ux, info.uy),
        Axis::V => (v_max - v_min, info.vx, info.vy),
    };
    let fractions: &[f64] = if info.rect { &FRACTIONS } else { &COMPLEX_FRACTIONS };
    let mid_u = (u_min + u_max) / 2.0;
    let mid_v = (v_min + v_max) / 2.0;
    let mut best: Option<Chosen> = None;
    let mut best_score = 0;
    for &frac in fractions {
        let center = match axis {
            Axis::U => point_at(mid_u, v_min + (v_max - v_min) * frac, info.ux, info.uy, info.vx, info.vy),
            Axis::V => point_at(u_min + (u_max - u_min) * frac, mid_v, info.ux, info.uy, info.vx, info.vy),
        };
        let inside = count_inside(info, ctx, center, along_x, along_y, length);
        if inside < MIN_INSIDE {
            continue;
        }
        let mut text_len = 0.6 * length;
        if text_len < 400.0 {
            text_len = 400.0;
        }
        if text_len > length {
            text_len = length;
        }
        let zone = Zone { cx: center.0, cy: center.1, ax: along_x, ay: along_y, hl: text_len / 2.0, hw: 150.0 };
        let busy = zone_busy(&zone, ctx, length, center, along_x, along_y);
        if inside == 5 && busy == 0 {
            return Some(Chosen { center, zone, overlap_heuristic: false, inside_heuristic: false });
        }
        let score = (5 - inside) + busy;
        if best.is_none() || score < best_score {
            best_score = score;
            best = Some(Chosen { center, zone, overlap_heuristic: busy > 0, inside_heuristic: inside < 5 });
        }
    }
    best
}

fn try_dimension(
    c: &str,
    m: &Arc<Model>,
    views: &crate::link::Views,
    level: Guid,
    info: &Info,
    axis: Axis,
    at: P2,
) -> Option<(Vec<Reference>, Vec<f64>)> {
    let (edges_a, edges_b) = match axis {
        Axis::U => (&info.u_min_edges, &info.u_max_edges),
        Axis::V => (&info.v_min_edges, &info.v_max_edges),
    };
    let mut points_a: Vec<P2> = Vec::new();
    for edge in edges_a {
        points_a.extend(edge_points(edge));
    }
    let mut points_b: Vec<P2> = Vec::new();
    for edge in edges_b {
        points_b.extend(edge_points(edge));
    }
    for pa in &points_a {
        for pb in &points_b {
            let given = [json!([pa.0, pa.1]), json!([pb.0, pb.1])];
            let Ok(refs) = super::dimension_refs(c, m, views, level, None, DimKind::Aligned, &given) else {
                continue;
            };
            if refs.len() != 2 || super::same_reference(&refs[0], &refs[1]) {
                continue;
            }
            let (Ok(a), Ok(b)) = (m.reference_line(&refs[0]), m.reference_line(&refs[1])) else {
                continue;
            };
            if !crate::geom::parallel(a.0, a.1, b.0, b.1) {
                continue;
            }
            let d = Dimension {
                level,
                view: None,
                ceiling: false,
                kind: DimKind::Aligned,
                orient: None,
                refs: refs.clone(),
                at,
                type_name: m.dimension_type_for_new(DimKind::Aligned),
                prefix: String::new(),
                suffix: String::new(),
                above: String::new(),
                below: String::new(),
                replace: String::new(),
                equality: false,
                texts: Vec::new(),
                equal: false,
                locked: Vec::new(),
                alignment: false,
                marker: None,
                auto: None,
                auto_text_outside: true,
            };
            let values: Vec<f64> = m.dimension_values(&d).into_iter().map(hundredth).collect();
            return Some((refs, values));
        }
    }
    None
}

fn analyze_room(outline: &[P2]) -> Option<Info> {
    let n = outline.len();
    if n < 3 {
        return None;
    }
    let mut edges = Vec::with_capacity(n);
    for i in 0..n {
        let a = outline[i];
        let b = outline[(i + 1) % n];
        edges.push([a.0, a.1, b.0, b.1]);
    }
    let mut best_len = 0.0_f64;
    let (mut ux, mut uy) = (0.0, 0.0);
    for e in &edges {
        let (dx, dy) = (e[2] - e[0], e[3] - e[1]);
        let length = (dx * dx + dy * dy).sqrt();
        if length > best_len {
            best_len = length;
            ux = dx / length;
            uy = dy / length;
        }
    }
    if best_len <= 0.0 {
        return None;
    }
    let (vx, vy) = (-uy, ux);
    let mut v_edges: Vec<Edge> = Vec::new();
    let mut u_edges: Vec<Edge> = Vec::new();
    for e in &edges {
        let (dx, dy) = (e[2] - e[0], e[3] - e[1]);
        let length = (dx * dx + dy * dy).sqrt();
        if length <= 0.0 {
            continue;
        }
        let (ex, ey) = (dx / length, dy / length);
        let cross_u = (ex * uy - ey * ux).abs();
        let cross_v = (ex * vy - ey * vx).abs();
        let (mx, my) = ((e[0] + e[2]) / 2.0, (e[1] + e[3]) / 2.0);
        let edge = Edge { x1: e[0], y1: e[1], x2: e[2], y2: e[3], pu: mx * ux + my * uy, pv: mx * vx + my * vy };
        if cross_v <= 0.001 {
            v_edges.push(edge);
        }
        if cross_u <= 0.001 {
            u_edges.push(edge);
        }
    }
    let mut info = Info {
        ux,
        uy,
        vx,
        vy,
        rect: edges.len() == 4 && v_edges.len() == 2 && u_edges.len() == 2,
        u_min: None,
        u_max: None,
        v_min: None,
        v_max: None,
        u_min_edges: Vec::new(),
        u_max_edges: Vec::new(),
        v_min_edges: Vec::new(),
        v_max_edges: Vec::new(),
    };
    if let Some(first) = v_edges.first() {
        let mut u_min = first.pu;
        let mut u_max = u_min;
        for edge in &v_edges {
            u_min = u_min.min(edge.pu);
            u_max = u_max.max(edge.pu);
        }
        info.u_min = Some(u_min);
        info.u_max = Some(u_max);
        for edge in &v_edges {
            if (edge.pu - u_min).abs() <= 1.0 {
                info.u_min_edges.push(*edge);
            }
            if (edge.pu - u_max).abs() <= 1.0 {
                info.u_max_edges.push(*edge);
            }
        }
    }
    if let Some(first) = u_edges.first() {
        let mut v_min = first.pv;
        let mut v_max = v_min;
        for edge in &u_edges {
            v_min = v_min.min(edge.pv);
            v_max = v_max.max(edge.pv);
        }
        info.v_min = Some(v_min);
        info.v_max = Some(v_max);
        for edge in &u_edges {
            if (edge.pv - v_min).abs() <= 1.0 {
                info.v_min_edges.push(*edge);
            }
            if (edge.pv - v_max).abs() <= 1.0 {
                info.v_max_edges.push(*edge);
            }
        }
    }
    Some(info)
}

fn edge_points(edge: &Edge) -> Vec<P2> {
    [0.5, 0.25, 0.75].into_iter().map(|t| P2(edge.x1 + (edge.x2 - edge.x1) * t, edge.y1 + (edge.y2 - edge.y1) * t)).collect()
}

fn point_at(u: f64, v: f64, ux: f64, uy: f64, vx: f64, vy: f64) -> P2 {
    P2(u * ux + v * vx, u * uy + v * vy)
}

fn count_inside(info: &Info, ctx: &Context, center: P2, along_x: f64, along_y: f64, length: f64) -> i32 {
    let samples = [0.0, 0.25, 0.5, 0.75, 1.0];
    let mut inside = 0;
    if info.rect {
        if ctx.holes.is_empty() {
            return 5;
        }
        for t in samples {
            let offset = (t - 0.5) * length;
            let (px, py) = (center.0 + along_x * offset, center.1 + along_y * offset);
            if !ctx.holes.iter().any(|hole| hole.len() >= 3 && point_in_ring(px, py, hole)) {
                inside += 1;
            }
        }
        return inside;
    }
    for t in samples {
        let offset = (t - 0.5) * length;
        let (px, py) = (center.0 + along_x * offset, center.1 + along_y * offset);
        let endpoint = t == 0.0 || t == 1.0;
        if point_in_room(px, py, ctx.outline, ctx.holes, endpoint) {
            inside += 1;
        }
    }
    inside
}

fn point_in_room(px: f64, py: f64, outline: &[P2], holes: &[Vec<P2>], endpoint: bool) -> bool {
    let mut inside = point_in_ring(px, py, outline);
    if !inside && endpoint {
        inside = near_ring_edge(px, py, outline, 0.5);
    }
    if !inside {
        return false;
    }
    for hole in holes {
        if hole.len() >= 3 {
            if point_in_ring(px, py, hole) {
                return false;
            }
            if near_ring_edge(px, py, hole, 0.5) {
                return false;
            }
        }
    }
    true
}

fn point_in_ring(px: f64, py: f64, ring: &[P2]) -> bool {
    let n = ring.len();
    if n < 3 {
        return false;
    }
    let mut inside = false;
    let mut j = n - 1;
    for i in 0..n {
        let (xi, yi) = (ring[i].0, ring[i].1);
        let (xj, yj) = (ring[j].0, ring[j].1);
        if (yi > py) != (yj > py) {
            let cross_x = (xj - xi) * (py - yi) / (yj - yi) + xi;
            if px < cross_x {
                inside = !inside;
            }
        }
        j = i;
    }
    inside
}

fn near_ring_edge(px: f64, py: f64, ring: &[P2], eps: f64) -> bool {
    let n = ring.len();
    if n < 3 {
        return false;
    }
    for i in 0..n {
        let (ax, ay) = (ring[i].0, ring[i].1);
        let b = ring[(i + 1) % n];
        let (bx, by) = (b.0, b.1);
        let (dx, dy) = (bx - ax, by - ay);
        let length2 = dx * dx + dy * dy;
        let mut t = 0.0;
        if length2 > 0.0 {
            t = (((px - ax) * dx + (py - ay) * dy) / length2).clamp(0.0, 1.0);
        }
        let (qx, qy) = (ax + t * dx, ay + t * dy);
        let (ex, ey) = (px - qx, py - qy);
        if ex * ex + ey * ey <= eps * eps {
            return true;
        }
    }
    false
}

fn zone_busy(zone: &Zone, ctx: &Context, length: f64, center: P2, along_x: f64, along_y: f64) -> i32 {
    let mut busy = 0;
    for anchor in &ctx.anchors {
        if anchor_in_zone(anchor.0, anchor.1, zone, ANNOTATION_MARGIN) {
            busy += 1;
        }
    }
    for previous in &ctx.created {
        if zones_overlap(previous, zone) {
            busy += 1;
        }
    }
    if busy == 0 && ctx.solids {
        if occupied(rect_box(zone, 0.5), ctx.z0, ctx.z1, ctx.bounds) {
            return 1;
        }
        let line_zone = Zone { cx: center.0, cy: center.1, ax: along_x, ay: along_y, hl: length / 2.0, hw: 50.0 };
        if occupied(rect_box(&line_zone, 0.5), ctx.z0, ctx.z1, ctx.bounds) {
            return 1;
        }
    }
    busy
}

pub(super) fn anchor_in_zone(px: f64, py: f64, zone: &Zone, margin: f64) -> bool {
    let dx = px - zone.cx;
    let dy = py - zone.cy;
    let along = (dx * zone.ax + dy * zone.ay).abs();
    let across = (dx * -zone.ay + dy * zone.ax).abs();
    along <= zone.hl + margin && across <= zone.hw + margin
}

pub(super) fn zones_overlap(a: &Zone, b: &Zone) -> bool {
    let (dx, dy) = (b.cx - a.cx, b.cy - a.cy);
    for (ax, ay) in [(a.ax, a.ay), (-a.ay, a.ax), (b.ax, b.ay), (-b.ay, b.ax)] {
        let dist = (dx * ax + dy * ay).abs();
        let ra = a.hl * (a.ax * ax + a.ay * ay).abs() + a.hw * (-a.ay * ax + a.ax * ay).abs();
        let rb = b.hl * (b.ax * ax + b.ay * ay).abs() + b.hw * (-b.ay * ax + b.ax * ay).abs();
        if dist >= ra + rb - 0.001 {
            return false;
        }
    }
    true
}

pub(super) fn rect_box(zone: &Zone, shrink: f64) -> [f64; 4] {
    let hl = (zone.hl - shrink).max(0.0);
    let hw = (zone.hw - shrink).max(0.0);
    let (px, py) = (-zone.ay, zone.ax);
    let mut minx = f64::INFINITY;
    let mut maxx = f64::NEG_INFINITY;
    let mut miny = f64::INFINITY;
    let mut maxy = f64::NEG_INFINITY;
    for sx in [1.0, -1.0] {
        for sy in [1.0, -1.0] {
            let x = zone.cx + zone.ax * hl * sx + px * hw * sy;
            let y = zone.cy + zone.ay * hl * sx + py * hw * sy;
            minx = minx.min(x);
            maxx = maxx.max(x);
            miny = miny.min(y);
            maxy = maxy.max(y);
        }
    }
    [minx, miny, maxx, maxy]
}

fn room_has_solids(outline: &[P2], z0: f64, z1: f64, bounds: &BTreeMap<Id, [view3d::P3; 2]>) -> bool {
    let Some(first) = outline.first() else {
        return false;
    };
    let (mut minx, mut maxx, mut miny, mut maxy) = (first.0, first.0, first.1, first.1);
    for p in outline {
        minx = minx.min(p.0);
        maxx = maxx.max(p.0);
        miny = miny.min(p.1);
        maxy = maxy.max(p.1);
    }
    maxx - minx > 2.0 && maxy - miny > 2.0 && occupied([minx + 1.0, miny + 1.0, maxx - 1.0, maxy - 1.0], z0, z1, bounds)
}

pub(super) fn occupied(b: [f64; 4], z0: f64, z1: f64, bounds: &BTreeMap<Id, [view3d::P3; 2]>) -> bool {
    bounds.values().any(|[lo, hi]| lo[0] <= b[2] && b[0] <= hi[0] && lo[1] <= b[3] && b[1] <= hi[1] && lo[2] <= z1 && z0 <= hi[2])
}

/// The annotations on the room's level near its outline: a text note, tag, dimension, spot or annotation's anchor.
fn annotation_anchors(m: &Model, level: Guid, outline: &[P2]) -> Vec<P2> {
    let Some(first) = outline.first() else {
        return Vec::new();
    };
    let (mut minx, mut maxx, mut miny, mut maxy) = (first.0, first.0, first.1, first.1);
    for p in outline {
        minx = minx.min(p.0);
        maxx = maxx.max(p.0);
        miny = miny.min(p.1);
        maxy = maxy.max(p.1);
    }
    let mut anchors = Vec::new();
    for e in m.elements.values() {
        if m.level_of(e) != Some(level) {
            continue;
        }
        let anchor = match e {
            Element::Text(n) => Some(n.at),
            Element::Tag(t) => m.anchor(t.host).map(|a| a + t.offset.unwrap_or_default()),
            Element::Dimension(d) => Some(d.at),
            Element::Spot(sp) => Some(sp.at),
            Element::Annotation(a) => Some(a.at),
            _ => None,
        };
        if let Some(a) = anchor
            && a.0 >= minx - NEAR_OUTLINE
            && a.0 <= maxx + NEAR_OUTLINE
            && a.1 >= miny - NEAR_OUTLINE
            && a.1 <= maxy + NEAR_OUTLINE
        {
            anchors.push(a);
        }
    }
    anchors
}
