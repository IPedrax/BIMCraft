//! `sprinkler`, which places a head on the ground or the floor under it, and `coverage`, how well heads water a piece of
//! ground.

use serde_json::{Map, Value, json};

use super::{coverage, head};
use crate::commands::{absent, bad, element_id, ids_param, level_param, num, only, points, run_component, string};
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
