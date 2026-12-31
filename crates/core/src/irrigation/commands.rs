//! `sprinkler`, which places a head on the ground or the floor under it, and `coverage`, how well heads water a piece of
//! ground.

use serde_json::{Map, Value, json};

use super::{boxes, check, coverage, head, zones};
use crate::commands::{
    absent, bad, element_id, flag, ids_param, level_param, num, only, point_opt, points, run_component, run_modify, string,
};
use crate::engine::Session;
use crate::family::Category;
use crate::geom::P2;
use crate::hosting::FaceRole;
use crate::ids::Guid;
use crate::model::{Element, Id, Model};

type R = Result<Value, String>;

/// The head family and type `family`, `type` and `kind` name: by default the first family of the kind (a spray), its type of the least throw.
fn chosen(c: &str, m: &Model, p: &Value) -> Result<(String, String), String> {
    let (family, ty, kind) = (string(c, p, "family")?, string(c, p, "type")?, string(c, p, "kind")?);
    let kinds: Vec<&str> = Category::IrrigationSprinkler.kinds().iter().map(|(k, _)| *k).collect();
    if let Some(k) = kind.as_deref().filter(|k| !kinds.contains(k)) {
        return Err(bad(c, format!("`kind` is one of {}, not `{k}`", kinds.join(", "))));
    }
    let heads = || m.families.iter().filter(|(_, f)| head::throws(f));
    let names = || heads().flat_map(|(n, f)| f.types.keys().map(move |t| format!("{n}: {t}"))).collect::<Vec<_>>().join(", ");
    let fits = |n: &str, f: &crate::family::Family| {
        family.as_deref().is_none_or(|x| x == n)
            && ty.as_deref().is_none_or(|t| f.types.contains_key(t))
            && kind.as_deref().is_none_or(|k| f.kind.as_deref() == Some(k))
    };
    // Given none of the three, a spray: the head most gardens begin with.
    let any = family.is_none() && ty.is_none() && kind.is_none();
    let found = heads().filter(|(n, f)| fits(n, f)).min_by_key(|(_, f)| any && f.kind.as_deref() != Some("spray"));
    let (name, f) = found.ok_or_else(|| bad(c, format!("the project has no such sprinkler (there are: {})", names())))?;
    // The type of the least throw, the garden's, where none is named.
    let throw = |t: &str| f.types.get(t).and_then(|v| v.get(head::MAX_RADIUS)).and_then(Value::as_f64).unwrap_or(0.0);
    let least = || f.types.keys().min_by(|a, b| throw(a).total_cmp(&throw(b))).cloned();
    let ty = ty.or_else(least).ok_or_else(|| bad(c, format!("family `{name}` has no type")))?;
    Ok((name.clone(), ty))
}

/// The head placed when nobody says which: a spray, of its family's least throw.
pub fn usual(m: &Model) -> Option<(String, String)> {
    chosen("sprinkler", m, &Value::Null).ok()
}

/// What a head at `q` stands on when nobody says: the ground or the floor of `level` under it, else the ground of any level.
pub fn host_under(m: &Model, level: Guid, q: P2) -> Option<(Guid, FaceRole)> {
    m.face_in_plan(level, q, false).map(|(id, face)| (m.guid(id), face)).or_else(|| {
        let host = super::follow::host_at(m, q)?;
        Some((m.guid(host), FaceRole::Top))
    })
}

/// `sprinkler {at, …}`: a component of a sprinkler family, on what is under it.
pub fn sprinkler(s: &mut Session, p: &Value) -> R {
    let c = "sprinkler";
    only(c, p, &["at", "family", "type", "kind", "radius", "arc", "start_angle", "flow", "popup", "level", "offset", "host"])?;
    let m = &s.model;
    let (family, ty) = chosen(c, m, p)?;
    let mut params = Map::new();
    for (key, name) in
        [("radius", head::RADIUS), ("arc", head::ARC), ("start_angle", head::START), ("flow", head::NOZZLE_FLOW), ("popup", head::POPUP)]
    {
        if let Some(x) = num(c, p, key)? {
            params.insert(name.into(), json!(x));
        }
    }
    // Its throw is always said on it, so it shows and stays when the type's range changes.
    if absent(p.get("radius"))
        && let Some(most) = m.families.get(&family).and_then(|f| f.types.get(&ty)?.get(head::MAX_RADIUS).cloned())
    {
        params.insert(head::RADIUS.into(), most);
    }
    let at = p.get("at").cloned().unwrap_or(Value::Null);
    let mut placed = json!({"family": family, "type": ty, "at": at, "params": params});
    let mut put = |key: &str, v: Value| {
        if let Some(o) = placed.as_object_mut() {
            o.insert(key.into(), v);
        }
    };
    let level = level_param(c, m, p, "level")?;
    let under = || {
        let [x, y, ..] = at.as_array()?.as_slice() else { return None };
        host_under(m, level, P2(x.as_f64()?, y.as_f64()?))
    };
    match p.get("host") {
        // Said: as `component` takes it; an element alone, its top.
        Some(h @ Value::Object(_)) => put("host", h.clone()),
        Some(h) if !h.is_null() => {
            let id = element_id(c, m, h)?;
            put("host", json!({"face": {"element": m.guid(id), "face": "top"}}));
        }
        _ => {
            if let Some((g, face)) = under() {
                put("host", json!({"face": {"element": g, "face": face.name()}}));
            }
        }
    }
    if absent(placed.get("host"))
        && let Some(o) = placed.as_object_mut()
    {
        o.insert("level".into(), json!(level));
    }
    if !absent(p.get("offset"))
        && let (Some(o), Some(x)) = (placed.as_object_mut(), p.get("offset"))
    {
        o.insert("offset".into(), x.clone());
    }
    run_component(s, &placed).map_err(|e| e.replacen("component:", "sprinkler:", 1))
}

/// The edge of the piece of ground `e` is, and its holes.
fn ground(e: &Element) -> Option<(Vec<P2>, Vec<Vec<P2>>)> {
    match e {
        Element::Toposolid(t) => Some((t.boundary.clone(), t.openings.clone())),
        Element::Floor(f) => Some((f.boundary.clone(), f.openings.clone())),
        Element::PlantingArea(a) => Some((a.boundary.clone(), Vec::new())),
        _ => None,
    }
}

/// `coverage {boundary | on, ids?}`: how much of a piece of ground the heads water.
pub fn coverage(s: &mut Session, p: &Value) -> R {
    let c = "coverage";
    only(c, p, &["boundary", "on", "ids"])?;
    let m = &s.model;
    let asked = if absent(p.get("ids")) { None } else { Some(ids_param(c, m, p)?) };
    let heads = head::all(m);
    if let Some(id) = asked.iter().flatten().find(|id| !heads.iter().any(|(h, ..)| h == *id)) {
        return Err(bad(c, format!("element {id} is no sprinkler with a throw")));
    }
    let heads: Vec<_> = heads.into_iter().filter(|(id, ..)| asked.as_ref().is_none_or(|ids| ids.contains(id))).collect();
    let (ring, holes) = match (absent(p.get("boundary")), absent(p.get("on"))) {
        (false, true) => (points(c, p, "boundary")?, Vec::new()),
        (true, false) => {
            let id = element_id(c, m, p.get("on").unwrap_or(&Value::Null))?;
            m.elements
                .get(id)
                .and_then(ground)
                .ok_or_else(|| bad(c, format!("element {id} is no toposolid, floor or planting area to water")))?
        }
        (true, true) => stands_on(m, &heads).ok_or_else(|| {
            bad(c, "say what to water: `boundary` [[x, y], …], or `on`, a toposolid, a floor or a planting area (the heads stand on none, or on several)")
        })?,
        (false, false) => return Err(bad(c, "`boundary` or `on`, not both")),
    };
    // Only those that reach it.
    let (lo, hi) = ring.iter().fold((P2(f64::INFINITY, f64::INFINITY), P2(f64::NEG_INFINITY, f64::NEG_INFINITY)), |(a, b), q| {
        (P2(a.0.min(q.0), a.1.min(q.1)), P2(b.0.max(q.0), b.1.max(q.1)))
    });
    let near = |s: &head::Sector| {
        let q = P2(s.at.0.clamp(lo.0, hi.0), s.at.1.clamp(lo.1, hi.1));
        q.dist(s.at) <= s.radius
    };
    let heads: Vec<_> = heads.into_iter().filter(|(_, _, s)| near(s)).collect();
    let found = coverage::of(&ring, &holes, &heads).ok_or_else(|| bad(c, "that ground has no area"))?;
    let mut out = found.json();
    if let Some(o) = out.as_object_mut() {
        o.insert("heads".into(), json!(heads.iter().map(|(id, ..)| *id).collect::<Vec<_>>()));
    }
    Ok(out)
}

/// The one piece of ground all of `heads` stand on.
fn stands_on(m: &Model, heads: &[(Id, head::Head, head::Sector)]) -> Option<(Vec<P2>, Vec<Vec<P2>>)> {
    let host = |id: &Id| match m.elements.get(*id) {
        Some(Element::Component(c)) => c.host.map(|h| h.host.guid()),
        _ => None,
    };
    let first = host(&heads.first()?.0)?;
    heads.iter().all(|(id, ..)| host(id) == Some(first)).then(|| m.elements.get(first).and_then(ground)).flatten()
}

/// How far from a pipe's line a valve asked for still goes in it, mm, over half its width.
const ON_PIPE: f64 = 100.0;

/// The irrigation pipe under `q`, within `by` of its body, that a valve there parts: its id, how far along its plan line that is and the line's length, mm.
fn pipe_at(m: &Model, q: P2, by: f64) -> Option<(Id, f64, f64)> {
    let mut best: Option<(f64, Id, f64, f64)> = None;
    for (id, e) in m.elements.iter() {
        let Element::IrrigationPipe(r) = e else { continue };
        let (d, len) = (r.end - r.start, r.start.dist(r.end));
        if len < 1.0 {
            continue;
        }
        let along = (q - r.start).dot(d) / len;
        let off = (q - (r.start + d * (along / len))).length();
        let reach = m.run_geom(e).map_or(0.0, |g| g.width / 2.0) + by;
        if (0.0..=len).contains(&along) && off <= reach && best.is_none_or(|b| off < b.0) {
            best = Some((off, *id, along, len));
        }
    }
    best.map(|(_, id, along, len)| (id, along, len))
}

/// The zones `valve {zones}` asks for: their names, blank for those to be given one.
fn zones_param(c: &str, p: &Value) -> Result<Option<Vec<String>>, String> {
    let wrong = || bad(c, format!("`zones` is how many zone valves the box gets, 0 to {MOST_ZONES}, or their names"));
    match p.get("zones") {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Array(a)) if a.len() <= MOST_ZONES => {
            a.iter().map(|v| v.as_str().map(|n| n.trim().to_string()).ok_or_else(wrong)).collect::<Result<_, _>>().map(Some)
        }
        Some(v) => {
            let n = v.as_u64().and_then(|n| usize::try_from(n).ok()).filter(|n| *n <= MOST_ZONES).ok_or_else(wrong)?;
            Ok(Some(vec![String::new(); n]))
        }
    }
}

/// The most valves one box is asked for.
const MOST_ZONES: usize = boxes::MOST;

/// `valve {at, kind?, …}`: an irrigation valve placed in the ground; one with an inlet and an outlet on a pipe parts it, a zone
/// valve in a valve box goes in its next place, and a box brings the `zones` asked for.
pub fn valve(s: &mut Session, p: &Value) -> R {
    let c = "valve";
    let keys = [
        "at",
        "kind",
        "family",
        "type",
        "size",
        "zone",
        "zones",
        "depth",
        "angle",
        "reversed",
        "level",
        "host",
        "box",
        "branching",
        "box_depth",
    ];
    only(c, p, &keys)?;
    let zones = zones_param(c, p)?;
    if zones.is_none()
        && let Some(id) = into(c, &s.model, p)?
    {
        let made = fill(c, s, id, vec![string(c, p, "zone")?.unwrap_or_default()], p)?;
        let mut out = made.into_iter().next().unwrap_or_default();
        if let Some(o) = out.as_object_mut() {
            o.insert("box".into(), json!(id));
        }
        return Ok(out);
    }
    let mut out = one_valve(s, p, zones.as_ref().map(Vec::len))?;
    let id = out["id"].as_u64().ok_or_else(|| bad(c, "no valve was made"))?;
    let boxed = match s.model.elements.get(id) {
        Some(Element::Component(b)) => {
            let own = s.model.families.get(&b.family).filter(|f| boxes::counts(f));
            boxes::Frame::at(&s.model, id, 0).map(|_| own.map(|f| crate::plants::generic::number(f, b, zones::CAPACITY).unwrap_or(0.0)))
        }
        _ => None,
    };
    let Some(usual) = boxed else {
        return match zones {
            Some(_) => Err(bad(c, "`zones` goes with `kind: valve_box`, of a family that gives its `Length` and `Width`")),
            None => Ok(out),
        };
    };
    // Nobody saying how many, as many as its family's boxes have.
    let zones = zones.unwrap_or_else(|| vec![String::new(); usual.map_or(0, |n| n.clamp(0.0, MOST_ZONES as f64) as usize)]);
    let mut next = boxes::names(&s.model, zones.len()).into_iter();
    let names = zones.into_iter().map(|n| if n.is_empty() { next.next().unwrap_or_default() } else { n }).collect();
    let made = fill(c, s, id, names, p)?;
    let tight = boxes::tight(&s.model, id);
    if let Some(o) = out.as_object_mut() {
        o.insert("valves".into(), json!(made.iter().map(|v| v["id"].clone()).collect::<Vec<_>>()));
        if !tight.is_empty() {
            o.insert("warnings".into(), json!(tight));
        }
    }
    Ok(out)
}

/// The valve box a valve asked for goes in: `box`, or a zone valve's with no angle of its own, the one it is asked for over, but
/// right on a pipe, which it parts.
fn into(c: &str, m: &Model, p: &Value) -> Result<Option<Id>, String> {
    if !absent(p.get("box")) {
        let id = element_id(c, m, p.get("box").unwrap_or(&Value::Null))?;
        if boxes::Frame::at(m, id, 0).is_none() {
            return Err(bad(c, format!("`box`: element {id} is no valve box with a `Length` and a `Width`")));
        }
        return zone_valve(c, m, p)?.map(|_| Some(id)).ok_or_else(|| bad(c, "only a zone valve goes in a valve box"));
    }
    let Some(at) = point_opt(c, p, "at")? else { return Ok(None) };
    if !absent(p.get("angle")) || pipe_at(m, at, 0.0).is_some() || zone_valve(c, m, p)?.is_none() {
        return Ok(None);
    }
    Ok(boxes::over(m, at).map(|(id, _)| id))
}

/// The zone valve family `p` asks for, by default the first; none where it asks for another kind.
fn zone_valve(c: &str, m: &Model, p: &Value) -> Result<Option<String>, String> {
    let family = string(c, p, "family")?;
    let kind = string(c, p, "kind")?.or_else(|| family.is_none().then(|| "zone_valve".into()));
    if !matches!(kind.as_deref(), None | Some("zone_valve")) {
        return Ok(None);
    }
    let is = |f: &crate::family::Family| f.category == Category::IrrigationValve && f.kind.as_deref() == Some("zone_valve");
    Ok(m.families.iter().find(|(n, f)| is(f) && family.as_deref().is_none_or(|x| x == *n)).map(|(n, _)| n.clone()))
}

/// The family and type of the zone valve `p` asks for in box `id`: as the box's others are where it names none, else its family's
/// own size.
fn like(c: &str, m: &Model, id: Id, p: &Value) -> Result<(String, String), String> {
    let first = boxes::valves_in(m, id).first().and_then(|v| match m.elements.get(*v) {
        Some(Element::Component(v)) => Some((v.family.clone(), v.type_name.clone())),
        _ => None,
    });
    let named = |key: &str| !absent(p.get(key));
    // A box's own `family`, `type` and `kind` are the box's.
    let own = if string(c, p, "kind")?.as_deref() == Some("valve_box") || !absent(p.get("zones")) { &Value::Null } else { p };
    if let Some(as_them) = first.filter(|_| own.is_null() || !named("type") && !named("family")).filter(|_| !named("size")) {
        return Ok(as_them);
    }
    let name = zone_valve(c, m, own)?.ok_or_else(|| bad(c, "the project has no zone valve family"))?;
    let f = m.families.get(&name).ok_or_else(|| bad(c, "the project has no zone valve family"))?;
    if let Some(t) = string(c, own, "type")? {
        return if f.types.contains_key(&t) { Ok((name, t)) } else { Err(bad(c, format!("family `{name}` has no type `{t}`"))) };
    }
    let usual = f.parameters.iter().find(|x| x.name == super::starters::CONNECTION).and_then(|x| x.value.as_f64());
    let ty = sized(f, num(c, p, "size")?.or(usual)).ok_or_else(|| bad(c, format!("family `{name}` has no type")))?;
    Ok((name, ty))
}

/// Zone valves put in box `id` after those it has, one for each of `names` (a blank one is named by its valve), of the family,
/// the type and the size `p` says ([`like`]): what `valve` answers of each.
pub(super) fn fill(c: &str, s: &mut Session, id: Id, names: Vec<String>, p: &Value) -> Result<Vec<Value>, String> {
    let (family, ty) = like(c, &s.model, id, p)?;
    let has = boxes::valves_in(&s.model, id).len();
    let total = has + names.len();
    if total > MOST_ZONES {
        return Err(bad(c, format!("a valve box has {MOST_ZONES} valves at the most, not {total}")));
    }
    let mut out = Vec::with_capacity(names.len());
    for (k, name) in names.into_iter().enumerate() {
        let m = &s.model;
        let Some(Element::Component(b)) = m.elements.get(id) else { return Err(bad(c, format!("there is no valve box {id}"))) };
        let frame = boxes::Frame::at(m, id, total).ok_or_else(|| bad(c, format!("element {id} is no valve box")))?;
        let number = has + k + 1;
        let hub = m.families.get(&family).map_or(0.0, |f| boxes::reach(f, &ty, &Default::default()));
        let at = frame.stand(number, hub);
        let deep = m.families.get(&b.family).and_then(|f| crate::plants::generic::number(f, b, super::starters::PIPE_DEPTH));
        let mut q = json!({"at": [at.0, at.1], "family": family, "type": ty, "angle": frame.heading(number), "depth": deep});
        if !name.is_empty() {
            q["zone"] = json!(name);
        }
        // On what the box stands on, as high over it.
        match b.host.map(|h| h.host) {
            Some(crate::hosting::HostRef::Face { element, face }) => q["host"] = json!({"face": {"element": element, "face": face.name()}}),
            Some(crate::hosting::HostRef::Plane(g)) => q["host"] = json!({"plane": g}),
            None => q["host"] = json!({"level": b.level}),
        }
        q["over"] = json!(b.host.map_or(b.offset, |h| h.offset));
        let of = m.guid(id);
        let made = one_valve(s, &q, None)?;
        if let Some(Element::Component(v)) = made["id"].as_u64().and_then(|v| s.model_mut().elements.get_mut(v)) {
            v.in_box = Some(boxes::InBox { of, number });
        }
        out.push(made);
    }
    Ok(out)
}

/// Where a zone valve of `family` and `ty` (none, as the box's others are) placed at `at`, or in box `id`, goes there: its type,
/// its place and its angle. None over no box, on a pipe it parts, and for another family.
pub fn slot_at(m: &Model, family: &str, ty: Option<&str>, at: P2, id: Option<Id>) -> Option<(String, P2, f64)> {
    let mut p = json!({"at": [at.0, at.1], "family": family});
    for (key, v) in [("type", ty.map(|t| json!(t))), ("box", id.map(|id| json!(id)))] {
        if let Some(v) = v {
            p[key] = v;
        }
    }
    let id = into("valve", m, &p).ok()??;
    let (family, ty) = like("valve", m, id, &p).ok()?;
    let number = boxes::valves_in(m, id).len() + 1;
    let frame = boxes::Frame::at(m, id, number)?;
    let hub = boxes::reach(m.families.get(&family)?, &ty, &Default::default());
    Some((ty, frame.stand(number, hub), frame.heading(number)))
}

/// Whether a valve placed at `q` in plan parts a pipe there.
pub fn on_pipe(m: &Model, q: P2) -> bool {
    pipe_at(m, q, 0.0).is_some()
}

/// Whether family `f` is a valve box's that is placed with a number of valves, and whether its boxes may branch.
pub fn box_options(f: &crate::family::Family) -> Option<bool> {
    let instance = |name: &str| f.parameters.iter().any(|q| q.name == name && q.instance);
    (f.kind.as_deref() == Some("valve_box")).then(|| instance(super::starters::BRANCHING))
}

/// The smallest type of box family `f` that `count` valves of the usual size fit in, else its longest.
pub fn roomy(m: &Model, f: &crate::family::Family, count: usize, branching: bool, dn: Option<f64>) -> Option<String> {
    let valves = m.families.values().find(|f| f.category == Category::IrrigationValve && f.kind.as_deref() == Some("zone_valve"));
    let usual = || valves?.parameters.iter().find(|x| x.name == super::starters::CONNECTION)?.value.as_f64();
    let dn = dn.or_else(usual).unwrap_or(25.0);
    let hub = valves.and_then(|v| Some(boxes::reach(v, &sized(v, Some(dn))?, &Default::default()))).unwrap_or(0.0);
    let need = boxes::needs(m.rules::<check::Limits>().valve_space_mm, count, branching, dn, hub);
    let x = |t: &str, name: &str| f.types.get(t).and_then(|v| v.get(name)).and_then(Value::as_f64).unwrap_or(0.0);
    let size = |t: &String| P2(x(t, "Length"), x(t, "Width"));
    let fits = |t: &&String| size(t).0 + 0.5 >= need.0 && size(t).1 + 0.5 >= need.1;
    let least = f.types.keys().filter(fits).min_by(|a, b| (size(a).0 * size(a).1).total_cmp(&(size(b).0 * size(b).1)));
    least.or_else(|| f.types.keys().max_by(|a, b| size(a).0.total_cmp(&size(b).0))).cloned()
}

/// The type of valve family `f` of `size`, or the least that is no smaller; its first given none.
fn sized(f: &crate::family::Family, size: Option<f64>) -> Option<String> {
    let dn = |t: &str| f.types.get(t).and_then(|v| v.get(super::starters::CONNECTION)).and_then(Value::as_f64);
    let mut of: Vec<(&String, f64)> = f.types.keys().filter_map(|t| Some((t, dn(t)?))).collect();
    of.sort_by(|a, b| a.1.total_cmp(&b.1));
    size.and_then(|least| of.iter().find(|(_, d)| *d >= least - 1e-6).or(of.last()).map(|(t, _)| (*t).clone()))
        .or_else(|| f.types.keys().next().cloned())
}

/// One valve of [`valve`]'s; a box of a type `zones` valves fit in where no type is named. `over`: how far over its host or level.
fn one_valve(s: &mut Session, p: &Value, zones: Option<usize>) -> R {
    let c = "valve";
    let m = &s.model;
    let at = point_opt(c, p, "at")?.ok_or_else(|| bad(c, "`at` [x, y] is required"))?;
    let kinds: Vec<&str> = Category::IrrigationValve.kinds().iter().map(|(k, _)| *k).collect();
    let (family, ty) = (string(c, p, "family")?, string(c, p, "type")?);
    let kind = string(c, p, "kind")?.or_else(|| family.is_none().then(|| "zone_valve".to_string()));
    if let Some(k) = kind.as_deref().filter(|k| !kinds.contains(k)) {
        return Err(bad(c, format!("`kind` is one of {}, not `{k}`", kinds.join(", "))));
    }
    let of = |f: &crate::family::Family| f.category == Category::IrrigationValve;
    let (name, f) = m
        .families
        .iter()
        .find(|(n, f)| of(f) && family.as_deref().is_none_or(|x| x == *n) && kind.as_deref().is_none_or(|k| f.kind.as_deref() == Some(k)))
        .ok_or_else(|| {
            let names: Vec<&str> = m.families.iter().filter(|(_, f)| of(f)).map(|(n, _)| n.as_str()).collect();
            bad(c, format!("the project has no such irrigation valve (there are: {})", names.join(", ")))
        })?;
    let through = zones::goes_through(f);
    // One in a slot of a box is on no pipe, whatever runs under it.
    let on = if absent(p.get("over")) { pipe_at(m, at, ON_PIPE).filter(|_| through) } else { None };
    // Its type: the one named, else the one of `size` or of its pipe's, the least that is no smaller.
    let run = on.and_then(|(id, ..)| m.elements.get(id)).and_then(Element::run);
    let wide = on.and_then(|(id, ..)| {
        let e = m.elements.get(id)?;
        let section = m.run_section(e.run()?, m.run_type(e)?);
        Some(section.dn.unwrap_or(section.width))
    });
    let size = num(c, p, "size")?;
    if zones.is_some() && f.kind.as_deref() != Some("valve_box") {
        return Err(bad(c, "`zones` goes with `kind: valve_box`"));
    }
    // A box asked for with no number has as many as its family's have.
    let usual = || {
        let own = f.parameters.iter().find(|q| q.name == zones::CAPACITY && q.instance)?;
        own.value.as_f64().filter(|_| f.kind.as_deref() == Some("valve_box")).map(|n| n.clamp(0.0, MOST_ZONES as f64) as usize)
    };
    let ty = match (ty, zones.or_else(usual).filter(|n| *n > 0)) {
        (Some(t), _) if f.types.contains_key(&t) => t,
        (Some(t), _) => {
            let names: Vec<&str> = f.types.keys().map(String::as_str).collect();
            return Err(bad(c, format!("family `{name}` has no type `{t}` (there are: {})", names.join(", "))));
        }
        (None, Some(n)) => roomy(m, f, n, flag(c, p, "branching")?, size).ok_or_else(|| bad(c, format!("family `{name}` has no type")))?,
        (None, None) => sized(f, size.or(wide)).ok_or_else(|| bad(c, format!("family `{name}` has no type")))?,
    };
    let (name, kind) = (name.clone(), f.kind.clone().unwrap_or_default());
    let depth = num(c, p, "depth")?;
    if let Some(d) = depth.filter(|d| !d.is_finite() || !(0.0..=5000.0).contains(d)) {
        return Err(bad(c, format!("`depth` is 0 to 5000 mm under the ground, not {d}")));
    }
    let deep = f.parameters.iter().any(|q| q.name == super::starters::PIPE_DEPTH && q.instance);
    let mut params = Map::new();
    if let Some(d) = depth.filter(|_| deep) {
        params.insert(super::starters::PIPE_DEPTH.into(), json!(d));
    }
    // A box's own: how many valves, on which sides, and how deep it is, under its pipes unless it says.
    let mut own = |key: &str, name: &str, v: Option<Value>| -> Result<(), String> {
        let Some(v) = v else { return Ok(()) };
        if !f.parameters.iter().any(|q| q.name == name && q.instance) {
            return Err(bad(
                c,
                format!("`{key}`: this family has no instance parameter `{name}`: a valve box of a new project's `Valve Box` has it"),
            ));
        }
        params.insert(name.into(), v);
        Ok(())
    };
    if boxes::counts(f) && f.kind.as_deref() == Some("valve_box") {
        own("zones", zones::CAPACITY, zones.map(|n| json!(n as f64)))?;
    }
    own(
        "branching",
        super::starters::BRANCHING,
        (!absent(p.get("branching"))).then(|| flag(c, p, "branching")).transpose()?.map(Value::Bool),
    )?;
    let foot = num(c, p, "box_depth")?;
    let boxed = f.parameters.iter().any(|q| q.name == super::starters::BOX_DEPTH && q.instance);
    let foot = foot.or_else(|| depth.filter(|_| boxed).map(|d| d + super::starters::UNDER_PIPES));
    own("box_depth", super::starters::BOX_DEPTH, foot.map(|x| json!(x)))?;
    if let Some(z) = string(c, p, "zone")? {
        if kind != "zone_valve" {
            return Err(bad(c, "only a zone valve has a `zone`"));
        }
        params.insert(zones::ZONE.into(), json!(z));
    }
    let mut placed = json!({"family": name, "type": ty, "at": [at.0, at.1], "params": params});
    let level = level_param(c, m, p, "level")?;
    let put = |placed: &mut Value, key: &str, v: Value| {
        if let Some(o) = placed.as_object_mut() {
            o.insert(key.into(), v);
        }
    };
    // How far its pipe lies straight under where it stands.
    let under = |placed: &mut Value, depth: f64| {
        if deep {
            placed["params"][super::starters::PIPE_DEPTH] = json!(depth);
        }
    };
    let mut angle = num(c, p, "angle")?;
    let mut parted = None;
    if let (Some((id, along, len)), Some(r)) = (on, run) {
        // Where its body's two ends come on the pipe, about the point of the line nearest to the one asked for.
        let made = f.connector_values(&ty, &Default::default()).map_err(|e| bad(c, e))?;
        let hub = made.iter().filter_map(|k| k.at).map(|a| a[0].abs()).fold(0.0, f64::max);
        if along - hub < 1.0 || along + hub > len - 1.0 {
            return Err(bad(c, format!("pipe {id} has no room for it there: it takes {} mm of a pipe", hub * 2.0)));
        }
        let u = (r.end - r.start) * (1.0 / len);
        // The way its water goes, when a source says; else the way it was drawn.
        let water = m.irrigation()?;
        let step = water.steps.iter().find(|x| x.element == Some(id) && water.fed.get(x.from).copied().flatten().is_some());
        let against = step.is_some_and(|x| {
            let (a, b) = (water.nodes[x.from], water.nodes[x.to]);
            (P2(b[0], b[1]) - P2(a[0], a[1])).dot(u) < 0.0
        });
        let q = r.start + u * along;
        let back = against != flag(c, p, "reversed")?;
        angle = Some(u.1.atan2(u.0).to_degrees() + if back { 180.0 } else { 0.0 });
        put(&mut placed, "at", json!([q.0, q.1]));
        match r.follow {
            Some(fo) => {
                put(&mut placed, "host", json!({"face": {"element": fo.host, "face": "top"}}));
                under(&mut placed, fo.depth);
            }
            None => {
                let (z0, z1) = (r.offset, r.end_offset.unwrap_or(r.offset));
                put(&mut placed, "level", json!(r.level));
                under(&mut placed, 0.0);
                put(&mut placed, "offset", json!(z0 + (z1 - z0) * along / len));
            }
        }
        parted = Some((id, r.start + u * (along - hub), r.start + u * (along + hub), (along - hub) / len, (along + hub) / len));
    } else {
        match p.get("host") {
            Some(h @ Value::Object(_)) => put(&mut placed, "host", h.clone()),
            Some(h) if !h.is_null() => {
                let id = element_id(c, m, h)?;
                put(&mut placed, "host", json!({"face": {"element": m.guid(id), "face": "top"}}));
            }
            _ => match host_under(m, level, at) {
                Some((g, face)) => put(&mut placed, "host", json!({"face": {"element": g, "face": face.name()}})),
                None => put(&mut placed, "level", json!(level)),
            },
        }
    }
    if let Some(over) = p.get("over").and_then(Value::as_f64).filter(|x| *x != 0.0) {
        put(&mut placed, "offset", json!(over));
    }
    put(&mut placed, "angle", json!(angle.unwrap_or(0.0).rem_euclid(360.0)));
    let mut out = run_component(s, &placed).map_err(|e| e.replacen("component:", "valve:", 1))?;
    if let Some((id, a, b, ta, tb)) = parted {
        let Some(e) = s.model.elements.get(id).cloned() else { return Ok(out) };
        let (mut first, mut second) = (e.clone(), e);
        let at = |r: &crate::model::Run, t: f64| r.offset + (r.end_offset.unwrap_or(r.offset) - r.offset) * t;
        if let (Some(f), Some(g)) = (first.run_mut(), second.run_mut()) {
            let (za, zb) = (at(f, ta), at(g, tb));
            f.end = a;
            g.start = b;
            if f.end_offset.is_some() {
                (f.end_offset, g.offset) = (Some(za), zb);
            }
        }
        let m = s.model_mut();
        m.elements.insert(id, first);
        let other = m.insert(second);
        if let Some(o) = out.as_object_mut() {
            o.insert("parted".into(), json!([id, other]));
        }
    }
    Ok(out)
}

/// `irrigation_check {}`: each zone against its source, and what is joined wrong.
pub fn irrigation_check(s: &mut Session, p: &Value) -> R {
    let c = "irrigation_check";
    only(c, p, &["zone"])?;
    let m = &s.model;
    let named = string(c, p, "zone")?;
    let (mut checked, faults) = check::check(m).map_err(|e| bad(c, e))?;
    if let Some(n) = &named {
        checked.retain(|z| z.zone.name == *n);
        if checked.is_empty() {
            return Err(bad(c, format!("there is no zone `{n}`")));
        }
    }
    let w = m.irrigation().map_err(|e| bad(c, e))?;
    let masters: Vec<Value> = m
        .elements
        .keys()
        .filter(|id| zones::valve_kind(m, **id) == Some("master_valve"))
        .map(|id| json!({"id": id, "zones": w.after(*id).map(|z| z.name.clone()).collect::<Vec<_>>()}))
        .collect();
    let boxes: Vec<Value> = w.boxes.iter().map(|(id, v)| json!({"id": id, "valves": v, "fits": boxes::tight(m, *id).is_empty()})).collect();
    let sources: Vec<Value> =
        w.sources.iter().map(|x| json!({"id": x.id, "flow_l_min": x.flow_l_min, "pressure_kpa": x.pressure_kpa})).collect();
    let ok = faults.is_empty() && checked.iter().all(|z| z.faults.is_empty());
    Ok(json!({
        "ok": ok, "sources": sources, "masters": masters, "boxes": boxes,
        "zones": checked.iter().map(check::Checked::json).collect::<Vec<_>>(), "faults": check::faults_json(&faults),
        "not_counted": "the pressure valves and fittings lose"
    }))
}

/// `irrigation_size {ids? | zone?, max_velocity?, apply?}`: the smallest pipes that carry what each does.
pub fn irrigation_size(s: &mut Session, p: &Value) -> R {
    let c = "irrigation_size";
    only(c, p, &["ids", "zone", "max_velocity", "apply"])?;
    let m = &s.model;
    let limit = num(c, p, "max_velocity")?.unwrap_or(m.rules::<check::Limits>().max_velocity_m_s);
    if !limit.is_finite() || !(0.1..=20.0).contains(&limit) {
        return Err(bad(c, format!("`max_velocity` is 0.1 to 20 m/s, not {limit}")));
    }
    let w = m.irrigation().map_err(|e| bad(c, e))?;
    let asked = if absent(p.get("ids")) { None } else { Some(ids_param(c, m, p)?) };
    let zone = match string(c, p, "zone")? {
        Some(n) => Some(w.zones.iter().find(|z| z.name == n).map(|z| z.valve).ok_or_else(|| bad(c, format!("there is no zone `{n}`")))?),
        None => None,
    };
    let (mut rows, mut changes) = (Vec::new(), Vec::new());
    for (id, l) in &w.lines {
        let irrigation = m.elements.get(*id).is_some_and(|e| e.category() == super::PIPE);
        if !irrigation
            || l.flow_l_min <= 0.0
            || asked.as_ref().is_some_and(|ids| !ids.contains(id))
            || zone.is_some_and(|z| l.zone != Some(z))
        {
            continue;
        }
        let Some((dn, v)) = check::size_for(m, *id, l.flow_l_min, limit) else { continue };
        let now = m.elements.get(*id).and_then(|e| m.run_section(e.run()?, m.run_type(e)?).dn);
        if now != Some(dn) {
            changes.push((*id, dn));
        }
        rows.push(json!({
            "id": id, "flow_l_min": (l.flow_l_min * 100.0).round() / 100.0, "now": now, "size": dn,
            "velocity_m_s": (v * 100.0).round() / 100.0, "ok": v <= limit + 1e-9
        }));
    }
    let apply = flag(c, p, "apply")?;
    if apply {
        for (id, dn) in &changes {
            run_modify(s, &json!({"id": id, "size": dn})).map_err(|e| e.replacen("modify:", "irrigation_size:", 1))?;
        }
    }
    Ok(json!({"max_velocity_m_s": limit, "pipes": rows, "changes": changes.len(), "applied": apply}))
}

/// `irrigation_schedule {weekly_mm?, eto_mm_week?, soil?, days_per_week?, zone?}`: how long each zone waters a week.
pub fn irrigation_schedule(s: &mut Session, p: &Value) -> R {
    use super::runtime::{Asked, WaterNeeds, runtimes};
    let c = "irrigation_schedule";
    only(c, p, &["weekly_mm", "eto_mm_week", "soil", "days_per_week", "zone"])?;
    let m = &s.model;
    let needs = m.rules::<WaterNeeds>();
    let depth = |key: &str| match num(c, p, key)? {
        Some(x) if !x.is_finite() || !(0.0..=200.0).contains(&x) => Err(bad(c, format!("`{key}` is 0 to 200 mm a week, not {x}"))),
        x => Ok(x),
    };
    let soil = string(c, p, "soil")?;
    let intake = match &soil {
        None => None,
        Some(k) => Some(*needs.soils.get(k).ok_or_else(|| {
            let names: Vec<&str> = needs.soils.keys().map(String::as_str).collect();
            bad(c, format!("`soil` is one of {}, not `{k}`", names.join(", ")))
        })?),
    };
    let days = num(c, p, "days_per_week")?.unwrap_or(7.0);
    if !(1.0..=7.0).contains(&days) || days.fract() != 0.0 {
        return Err(bad(c, format!("`days_per_week` is 1 to 7, whole, not {days}")));
    }
    let asked = Asked { weekly_mm: depth("weekly_mm")?, eto_mm_week: depth("eto_mm_week")?, intake, days: days as u32 };
    let w = m.irrigation().map_err(|e| bad(c, e))?;
    let mut zones = w.zones.clone();
    if let Some(n) = string(c, p, "zone")? {
        zones.retain(|z| z.name == n);
        if zones.is_empty() {
            return Err(bad(c, format!("there is no zone `{n}`")));
        }
    }
    let times = runtimes(m, &zones, &asked);
    let sum = |of: fn(&super::runtime::Runtime) -> Option<f64>| times.iter().filter_map(of).sum::<f64>().round();
    Ok(json!({
        "eto_mm_week": asked.eto_mm_week.unwrap_or(needs.eto_mm_week), "days_per_week": asked.days, "soil": soil, "intake_mm_h": intake,
        "zones": zones.iter().zip(&times).map(|(z, t)| t.json(&z.name, asked.days)).collect::<Vec<_>>(),
        "minutes_week": sum(|t| t.minutes_week), "litres_week": sum(|t| t.litres_week),
        "not_counted": "rain, and what sprinklers lose to wind and to watering unevenly"
    }))
}
