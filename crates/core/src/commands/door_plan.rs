//! `door_dimension_plan`: a door's position dimension relative to the nearest adjacent wall, planned natively
//! without changing the model. A door's jambs (its Start and End references) are parallel to an adjacent wall's
//! face; the plan finds the nearest such face along the host wall, validates the references through a trial
//! `Dimension`, and places the line clear of annotations and solids.

use super::room_plan::{Zone, anchor_in_zone, occupied, rect_box};
use crate::model::WallFunction;

use super::*;

const PARALLEL_TOL: f64 = 0.01;
const WALL_GAP_TOL: f64 = 1e-3;
const MIN_DISTANCE: f64 = 1.0;
const MEASURE_TOL: f64 = 0.01;
const OFFSETS: [f64; 9] = [600.0, 900.0, 1200.0, 400.0, 1500.0, 1800.0, 300.0, 2100.0, 2400.0];
const ANNOTATION_MARGIN: f64 = 200.0;
const SOLID_Z_LOW: f64 = 100.0;
const SOLID_Z_HIGH: f64 = 2300.0;
const WALL_FACES: [Face; 4] = [Face::Start, Face::End, Face::Left, Face::Right];

/// What `door_dimension_plan` works out for one door; shared with `crate::door_dims`.
pub(crate) struct DoorPlan {
    pub(crate) door: Guid,
    pub(crate) level: Option<Guid>,
    pub(crate) wall: Option<Guid>,
    pub(crate) internal: bool,
    pub(crate) ok: bool,
    pub(crate) reason: &'static str,
    pub(crate) heuristic: &'static str,
    pub(crate) side: &'static str,
    pub(crate) jamb: &'static str,
    pub(crate) refs: Vec<Reference>,
    pub(crate) at: Option<P2>,
    pub(crate) values: Vec<f64>,
}

struct Candidate {
    jamb_ref: Reference,
    wall_ref: Reference,
    side: &'static str,
    jamb: &'static str,
    d: f64,
    mid: f64,
    value: f64,
}

fn failure(door: Guid, level: Option<Guid>, wall: Option<Guid>, internal: bool, reason: &'static str) -> DoorPlan {
    DoorPlan {
        door,
        level,
        wall,
        internal,
        ok: false,
        reason,
        heuristic: "",
        side: "",
        jamb: "",
        refs: Vec::new(),
        at: None,
        values: Vec::new(),
    }
}

/// Whether `door` is internal: by its host wall type's Wall Function, or, when generic (or the type is
/// missing), by rooms on both sides of the wall at the door's middle.
fn is_internal(m: &Model, host: &Wall, o: &Opening) -> bool {
    let function = m.types.wall.get(&host.type_name).map_or(WallFunction::Generic, |t| t.function);
    match function {
        WallFunction::Interior => true,
        WallFunction::Exterior | WallFunction::Foundation | WallFunction::Retaining | WallFunction::Soffit | WallFunction::CoreShaft => {
            false
        }
        WallFunction::Generic => {
            let axis = Axis::of(host);
            let middle = m.opening_middle(o).0;
            let centre = axis.at(middle, 0.0);
            let left = axis.tangent(middle).perp();
            let (ext, int) = walls::faces(m, host);
            let distance = ext.abs().max(int.abs()) + 300.0;
            let rooms = crate::rooms::Rooms::new(m);
            rooms.room_at(host.level, centre + left * distance).is_some() && rooms.room_at(host.level, centre - left * distance).is_some()
        }
    }
}

/// The annotations on `level` near the door, excluding the auto dimension `exclude` being replanned.
fn annotation_anchors(m: &Model, level: Guid, exclude: Option<Id>) -> Vec<P2> {
    let mut anchors = Vec::new();
    for (id, e) in m.elements.iter() {
        if Some(*id) == exclude || m.level_of(e) != Some(level) {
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
        if let Some(a) = anchor {
            anchors.push(a);
        }
    }
    anchors
}

/// Plans the position dimension of door `door_id` relative to the nearest adjacent wall.
pub(crate) fn plan_door(m: &Model, door_id: Id, internal_only: bool, exclude_dim: Option<Id>) -> DoorPlan {
    let door_guid = m.guid(door_id);
    let Some(door_e) = m.elements.get(door_id) else {
        return failure(door_guid, None, None, false, "no host wall");
    };
    let Element::Door(o) = door_e else {
        return failure(door_guid, None, None, false, "no host wall");
    };
    let Some(host_id) = m.elements.id(o.host) else {
        return failure(door_guid, None, None, false, "no host wall");
    };
    let Some(Element::Wall(host)) = m.elements.get(host_id) else {
        return failure(door_guid, None, None, false, "no host wall");
    };
    let host_guid = m.guid(host_id);
    let level = host.level;
    let internal = is_internal(m, host, o);
    if internal_only && !internal {
        return failure(door_guid, Some(level), Some(host_guid), false, "not internal door");
    }
    let axis = Axis::of(host);
    let middle = m.opening_middle(o).0;
    let origin = axis.at(middle, 0.0);
    let start_ref = Reference::line(door_guid, Face::Start);
    let end_ref = Reference::line(door_guid, Face::End);
    let (Ok(js0), Ok(js1)) = (m.reference_line(&start_ref), m.reference_line(&end_ref)) else {
        return failure(door_guid, Some(level), Some(host_guid), internal, "no reference could be attached");
    };
    if js0.0.dist(js0.1) <= WALL_GAP_TOL || js1.0.dist(js1.1) <= WALL_GAP_TOL {
        return failure(door_guid, Some(level), Some(host_guid), internal, "no reference could be attached");
    }
    let mid_start = P2(((js0.0).0 + (js0.1).0) * 0.5, ((js0.0).1 + (js0.1).1) * 0.5);
    let mid_end = P2(((js1.0).0 + (js1.1).0) * 0.5, ((js1.0).1 + (js1.1).1) * 0.5);
    let delta = mid_end - mid_start;
    let delta_len = delta.0.hypot(delta.1);
    if !delta.0.is_finite() || !delta.1.is_finite() || delta_len <= WALL_GAP_TOL {
        return failure(door_guid, Some(level), Some(host_guid), internal, "degenerate door");
    }
    let mut n = axis.tangent(middle);
    let unit = |p: P2| p.0.is_finite() && p.1.is_finite() && (p.0 * p.0 + p.1 * p.1 - 1.0).abs() <= 1e-3;
    if !unit(n) || n.dot(delta).abs() <= 1e-3 {
        n = P2(delta.0 / delta_len, delta.1 / delta_len);
    }
    if n.dot(delta) < 0.0 {
        n = P2(-n.0, -n.1);
    }
    let left = n.perp();
    let s_start = (mid_start - origin).dot(n);
    let s_end = (mid_end - origin).dot(n);
    if s_end - s_start <= WALL_GAP_TOL {
        return failure(door_guid, Some(level), Some(host_guid), internal, "degenerate door");
    }
    let (ext, int) = walls::faces(m, host);
    let mut considered = 0usize;
    let mut candidates: Vec<Candidate> = Vec::new();
    for (wall_id, e) in m.elements.iter() {
        if *wall_id == host_id || *wall_id == door_id {
            continue;
        }
        let Element::Wall(w) = e else { continue };
        if w.level != level {
            continue;
        }
        let wall_guid = m.guid(*wall_id);
        for face in WALL_FACES {
            let wall_ref = Reference::line(wall_guid, face);
            let Ok(line) = m.reference_line(&wall_ref) else { continue };
            if line.0.dist(line.1) <= WALL_GAP_TOL {
                continue;
            }
            let dir = (line.1 - line.0).unit();
            if dir.dot(n).abs() > PARALLEL_TOL {
                continue;
            }
            let mid = P2(((line.0).0 + (line.1).0) * 0.5, ((line.0).1 + (line.1).1) * 0.5);
            let c = (mid - origin).dot(n);
            let (side, jamb, jamb_ref, jamb_s, d) = if c > s_end + WALL_GAP_TOL {
                ("end", "end", end_ref, s_end, c - s_end)
            } else if c < s_start - WALL_GAP_TOL {
                ("start", "start", start_ref, s_start, s_start - c)
            } else {
                continue;
            };
            if d < MIN_DISTANCE {
                continue;
            }
            considered += 1;
            let jamb_line = if jamb_ref.face == Face::End { js1 } else { js0 };
            if !geom::parallel(jamb_line.0, jamb_line.1, line.0, line.1) {
                continue;
            }
            let line_mid = (jamb_s + c) * 0.5;
            let trial = Dimension {
                level,
                refs: vec![jamb_ref, wall_ref],
                at: origin + n * line_mid + left * (ext + OFFSETS[0]),
                type_name: m.dimension_type_for_new(DimKind::Aligned),
                ..Dimension::default()
            };
            let values = m.dimension_values(&trial);
            if values.len() != 1 || !values[0].is_finite() || (values[0] - d).abs() > MEASURE_TOL {
                continue;
            }
            candidates.push(Candidate { jamb_ref, wall_ref, side, jamb, d, mid: line_mid, value: values[0] });
        }
    }
    if considered == 0 {
        return failure(door_guid, Some(level), Some(host_guid), internal, "no adjacent wall");
    }
    let mut best: Option<&Candidate> = None;
    for cand in &candidates {
        if best.is_none_or(|b| cand.d + MEASURE_TOL < b.d) {
            best = Some(cand);
        }
    }
    let Some(best) = best else {
        return failure(door_guid, Some(level), Some(host_guid), internal, "no reference could be attached");
    };
    let anchors = annotation_anchors(m, level, exclude_dim);
    let all: BTreeSet<Id> = m.elements.keys().copied().collect();
    let bounds = view3d::bounds_among(m, &all);
    let elev = m.elevation(level);
    let (z0, z1) = (elev + SOLID_Z_LOW, elev + SOLID_Z_HIGH);
    let text_len = (0.6 * best.d).clamp(400.0_f64.min(best.d), best.d);
    let mut free: Option<P2> = None;
    let mut least: Option<(P2, i32)> = None;
    'offsets: for offset in OFFSETS {
        for side_left in [true, false] {
            let across = if side_left { ext + offset } else { int - offset };
            let at = origin + n * best.mid + left * across;
            let text = Zone { cx: at.0, cy: at.1, ax: n.0, ay: n.1, hl: text_len / 2.0, hw: 150.0 };
            let line = Zone { cx: at.0, cy: at.1, ax: n.0, ay: n.1, hl: best.d / 2.0, hw: 50.0 };
            let mut busy = 0i32;
            for anchor in &anchors {
                if anchor_in_zone(anchor.0, anchor.1, &text, ANNOTATION_MARGIN)
                    || anchor_in_zone(anchor.0, anchor.1, &line, ANNOTATION_MARGIN)
                {
                    busy += 1;
                }
            }
            if occupied(rect_box(&text, 0.5), z0, z1, &bounds) || occupied(rect_box(&line, 0.5), z0, z1, &bounds) {
                busy += 1;
            }
            if busy == 0 {
                free = Some(at);
                break 'offsets;
            }
            if least.is_none_or(|(_, count)| busy < count) {
                least = Some((at, busy));
            }
        }
    }
    let (at, heuristic) = match free {
        Some(at) => (at, ""),
        None => (least.map_or(origin, |(at, _)| at), "overlap"),
    };
    DoorPlan {
        door: door_guid,
        level: Some(level),
        wall: Some(host_guid),
        internal,
        ok: true,
        reason: "",
        heuristic,
        side: best.side,
        jamb: best.jamb,
        refs: vec![best.jamb_ref, best.wall_ref],
        at: Some(at),
        values: vec![hundredth(best.value)],
    }
}

/// `door_dimension_plan`: plan one door's position dimension relative to the nearest adjacent wall.
pub(super) fn door_dimension_plan(s: &mut Session, p: &Value) -> R {
    let c = "door_dimension_plan";
    let given = p.get("door").filter(|v| !v.is_null()).ok_or_else(|| bad(c, "`door` is required: a door's id or GUID"))?;
    let id = element_id(c, &s.model, given)?;
    let m = &s.model;
    let Some(Element::Door(_)) = m.elements.get(id) else {
        let what = m.elements.get(id).map_or("nothing", |e| e.category());
        return Err(bad(c, format!("`door` must name a door, and {id} is a {what}")));
    };
    let internal_only = optional_flag(c, p, "internal_only")?.unwrap_or(true);
    let plan = plan_door(m, id, internal_only, None);
    let refs = serde_json::to_value(&plan.refs).map_err(|e| bad(c, format!("the planned references aren't JSON: {e}")))?;
    let level = plan.level.map_or(Value::Null, |g| json!(g));
    let wall = plan.wall.map_or(Value::Null, |g| json!(g));
    let at = plan.at.map_or(Value::Null, |a| json!([a.0, a.1]));
    Ok(json!({
        "door": plan.door,
        "level": level,
        "wall": wall,
        "internal": plan.internal,
        "ok": plan.ok,
        "reason": plan.reason,
        "heuristic": plan.heuristic,
        "side": plan.side,
        "jamb": plan.jamb,
        "refs": refs,
        "at": at,
        "values": &plan.values,
    }))
}
