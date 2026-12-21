//! Hardscape: paving (a path, a drive, a patio), a floor of a category of its own
//! ([the site](../../../../docs/areas/site.md#hardscape)).
//!
//! A hardscape is a floor that says so ([`crate::model::Floor::hardscape`]): its category is `hardscape`, with its own
//! types (floor types that say so too: layers, as a floor's), its own Visibility/Graphics and its own schedule; all a
//! floor is drawn, cut, shaped and exported by serves it. It is made three ways: by a centreline and a width on a
//! toposolid, by an area on one, and by a sketch drawn free as a floor is. On a toposolid its top is the ground's,
//! raised by its Offset from Ground, the ground is cut where it lies in it, and it is laid on the ground again after any
//! command that reshapes the ground ([`follow`]).

use serde_json::{Value, json};

use crate::commands::{absent, bad, element_id, hundredth, num, only, points, type_param};
use crate::engine::Session;
use crate::geom::{self, P2};
use crate::model::{Element, Floor, Hardscape, Id, MAX_COORD, Model, Shape, TOL, Toposolid};
use crate::site::{drape, path, topo};

/// A point of a hardscape that must lie on the ground: in its outline or on it, and in no hole of it.
fn on_ground(t: &Toposolid, q: P2) -> bool {
    let on_edge = |ring: &[P2]| geom::ring_edges(ring).any(|(a, b)| geom::dist_to_segment(q, a, b) <= TOL);
    (geom::contains(&t.boundary, q) || on_edge(&t.boundary)) && !t.openings.iter().any(|o| geom::contains(o, q) && !on_edge(o))
}

/// Where the ray from `from` towards `to` (and past it when `past`) first meets the outline of `t` or a hole in it, as
/// how far along from–to (1 at `to`).
fn meets(t: &Toposolid, from: P2, to: P2, past: bool) -> Option<f64> {
    let way = to - from;
    std::iter::once(&t.boundary)
        .chain(&t.openings)
        .flat_map(|ring| geom::ring_edges(ring))
        .filter_map(|(a, b)| {
            let (e, w) = (b - a, a - from);
            let det = way.0 * e.1 - way.1 * e.0;
            if det.abs() < 1e-12 {
                return None;
            }
            let (along, on) = ((w.0 * e.1 - w.1 * e.0) / det, (w.0 * way.1 - w.1 * way.0) / det);
            (along > 1e-9 && (past || along <= 1.0 + 1e-9) && (-1e-9..=1.0 + 1e-9).contains(&on)).then_some(along)
        })
        .min_by(f64::total_cmp)
}

/// A centreline kept to the ground: an end that lies off it is brought back to where the line comes onto it.
fn trimmed(c: &str, t: &Toposolid, mut line: Vec<P2>) -> Result<Vec<P2>, String> {
    let at = |p: P2| format!("({:.0}, {:.0})", p.0, p.1);
    for end in [false, true] {
        if end {
            line.reverse();
        }
        // The first point of the line that is on the ground, and the stretch before it cut where it comes on.
        let Some(first) = line.iter().position(|q| on_ground(t, *q)) else {
            return Err(bad(c, "the centreline lies nowhere on the toposolid: draw it over the ground"));
        };
        if first > 0 {
            let (inside, outside) = (line[first], line[first - 1]);
            let cut = meets(t, inside, outside, false).map_or(inside, |k| inside + (outside - inside) * k);
            line.drain(..first);
            if cut.dist(inside) > TOL {
                line.insert(0, cut);
            }
        }
        if end {
            line.reverse();
        }
    }
    if let Some(q) = line.iter().find(|q| !on_ground(t, **q)) {
        return Err(bad(
            c,
            format!("the centreline leaves the toposolid at {} and comes back: keep it on the ground between its ends", at(*q)),
        ));
    }
    if line.len() < 2 {
        return Err(bad(c, "the centreline lies on the toposolid at one point only: draw it over the ground"));
    }
    Ok(line)
}

/// The outline of a path `width` wide along `line` on ground `t`: `path::outline`'s, its ends kept to the ground: a
/// corner off the ground is brought back along its edge to the ground's, and where the line ends at the ground's edge
/// a corner short of it is taken on to it, so the path ends along that edge.
fn outline(c: &str, t: &Toposolid, line: &[P2], width: f64) -> Result<Vec<P2>, String> {
    let at = |p: P2| format!("({:.0}, {:.0})", p.0, p.1);
    let mitre = || bad(c, "the centreline turns back too sharply for a path this wide: open the turn, or narrow the path");
    let mut ring = path::outline(line, width).ok_or_else(mitre)?;
    let n = line.len();
    if ring.len() != 2 * n {
        return Err(mitre());
    }
    let on_edge = |q: P2| {
        std::iter::once(&t.boundary).chain(&t.openings).any(|r| geom::ring_edges(r).any(|(a, b)| geom::dist_to_segment(q, a, b) <= TOL))
    };
    // Each end's two corners, with the corner next along its own side: the right side runs out, the left one back.
    let ends = [(0, 1, 2 * n - 1, 2 * n - 2, line[0]), (n - 1, n - 2, n, n + 1, line[n - 1])];
    for (right, right_next, left, left_next, end) in ends {
        let at_edge = on_edge(end);
        for (corner, next) in [(right, right_next), (left, left_next)] {
            let (here, inner) = (ring[corner], ring[next]);
            if !on_ground(t, here) {
                // Back along its side to where that side comes onto the ground.
                if let Some(k) = meets(t, inner, here, false) {
                    ring[corner] = inner + (here - inner) * k;
                }
            } else if at_edge
                && !on_edge(here)
                && let Some(k) = meets(t, inner, here, true).filter(|k| (*k - 1.0) * inner.dist(here) <= 4.0 * width)
            {
                // On along its side to the ground's edge the line ends at.
                ring[corner] = inner + (here - inner) * k;
            }
        }
    }
    if let Some(q) = path::crossing(&ring) {
        return Err(bad(c, format!("the path's outline crosses itself at {}: open its turns, or narrow it", at(q))));
    }
    if let Some(q) = ring.iter().find(|q| !on_ground(t, **q)) {
        return Err(bad(
            c,
            format!("the path's edge runs outside the toposolid at {}: keep it on the ground, narrow it, or draw it By Sketch", at(*q)),
        ));
    }
    Ok(ring)
}

/// The shape a hardscape of `f` takes on its ground: the ground's top inside its outline, raised by `lift`.
fn laid(m: &Model, ground: &Toposolid, f: &Floor, lift: f64) -> Shape {
    let pieces = crate::site::cutfill::ground(m, ground);
    drape::draped(m, &pieces, &f.boundary, &f.openings, (m.floor_top(f).z, lift), &Shape::default()).shape
}

/// Whether two shapes fold a top the same way: their points and lines, whatever ids they have.
fn same(a: &Shape, b: &Shape) -> bool {
    a.points.len() == b.points.len()
        && a.lines.len() == b.lines.len()
        && a.points.iter().zip(&b.points).all(|(x, y)| x.at.dist(y.at) <= 1e-6 && (x.z - y.z).abs() <= 1e-6)
        && a.lines.iter().zip(&b.lines).all(|(x, y)| x.a.dist(y.a) <= 1e-6 && x.b.dist(y.b) <= 1e-6)
}

/// The `hardscape` command.
pub fn hardscape(s: &mut Session, p: &Value) -> Result<Value, String> {
    let c = "hardscape";
    only(c, p, &["host", "centreline", "width", "boundary", "sketch", "openings", "offset", "type", "level"])?;
    let m = &s.model;
    let type_name = type_param(c, p, m, "hardscape")?;
    if !m.types.floor.get(&type_name).is_some_and(|t| t.hardscape) {
        return Err(bad(c, format!("no hardscape type `{type_name}` (there are: {})", m.type_names("hardscape").join(", "))));
    }
    let over = match num(c, p, "offset")? {
        Some(v) if v.is_finite() && v.abs() <= MAX_COORD => v,
        Some(v) => return Err(bad(c, format!("`offset` is a height, mm, not {v}"))),
        None => 0.0,
    };
    let host = match p.get("host") {
        v if absent(v) => None,
        Some(v) => {
            let id = element_id(c, m, v)?;
            match m.elements.get(id) {
                Some(Element::Toposolid(t)) if t.host.is_none() => Some((id, t.clone())),
                Some(Element::Toposolid(_)) => {
                    return Err(bad(c, format!("{id} is a sub-division: name its toposolid, whose ground the hardscape lies on")));
                }
                _ => return Err(bad(c, format!("`host`: {id} is not a toposolid"))),
            }
        }
        None => None,
    };
    let drawn = ["centreline", "boundary", "sketch"].into_iter().filter(|k| !absent(p.get(*k))).count();
    if drawn != 1 {
        return Err(bad(
            c,
            "give one of `centreline` [[x, y], …] with `width`, `boundary` [[x, y], …] or `sketch`: the hardscape's line or outline",
        ));
    }
    let mut q = json!({"type": type_name, "exterior": true});
    let mut spec = Hardscape { ground: host.as_ref().map(|(id, _)| m.guid(*id)), lift: 0.0, centreline: Vec::new(), width: 0.0 };
    if absent(p.get("centreline")) {
        if !absent(p.get("width")) {
            return Err(bad(c, "`width` is a centreline's: an outline is as wide as it is drawn"));
        }
        for k in ["boundary", "sketch", "openings"] {
            if let Some(v) = p.get(k).filter(|v| !v.is_null()) {
                q[k] = v.clone();
            }
        }
    } else {
        let Some((_, ground)) = &host else {
            return Err(bad(c, "a centreline follows a toposolid: give `host`, or draw the outline with `boundary` or `sketch`"));
        };
        if !absent(p.get("openings")) {
            return Err(bad(c, "a path by its centreline has no `openings`: draw it as an area for holes in it"));
        }
        let line = points(c, p, "centreline")?;
        if line.len() < 2 || line.len() > path::MAX_CENTRELINE {
            return Err(bad(c, format!("`centreline` is 2 to {} points", path::MAX_CENTRELINE)));
        }
        let width = num(c, p, "width")?.ok_or_else(|| bad(c, "`width`, how wide the path is, is required with `centreline`"))?;
        if !(width > 0.0 && width <= path::MAX_WIDTH) {
            return Err(bad(c, format!("`width` is over 0 and at most {} m, not {width} mm", path::MAX_WIDTH / 1000.0)));
        }
        let line = trimmed(c, ground, line)?;
        q["boundary"] = json!(outline(c, ground, &line, width)?);
        (spec.centreline, spec.width) = (line, width);
    }
    match &host {
        // On the ground: on its level, its own top level there until it is laid on the ground.
        Some((_, ground)) => {
            if !absent(p.get("level")) {
                return Err(bad(c, "a hardscape on a toposolid is on that toposolid's level: leave `level` out"));
            }
            q["level"] = json!(ground.level);
            spec.lift = over;
        }
        // Free: a floor's level and offset.
        None => {
            if let Some(v) = p.get("level").filter(|v| !v.is_null()) {
                q["level"] = v.clone();
            }
            q["offset"] = json!(over);
        }
    }
    let made = crate::commands::run_floor(s, &q).map_err(|e| e.replacen("floor:", &format!("{c}:"), 1))?;
    let id: Id = serde_json::from_value(made["id"].clone()).map_err(|_| bad(c, "the hardscape came back with no id"))?;
    let m = &s.model;
    let Some(Element::Floor(f)) = m.elements.get(id).cloned() else { return Err(bad(c, "the hardscape went missing as it was made")) };
    let mut f = f;
    f.hardscape = Some(spec.clone());
    if let Some((ground_id, ground)) = &host {
        let at = |p: P2| format!("({:.0}, {:.0})", p.0, p.1);
        if let Some(off) = f.boundary.iter().chain(f.openings.iter().flatten()).find(|q| !on_ground(ground, **q)) {
            return Err(bad(
                c,
                format!("the hardscape's outline runs outside the toposolid at {}: keep it on the ground, or draw it By Sketch", at(*off)),
            ));
        }
        f.shape = laid(m, ground, &f, spec.lift);
        if f.shape.points.is_empty() {
            return Err(bad(c, "the hardscape's outline lies nowhere over the toposolid: there is no ground to follow"));
        }
        // The ground is cut where the hardscape lies in it.
        let guid = m.guid(id);
        let m = s.model_mut();
        if let Some(Element::Toposolid(t)) = m.elements.get_mut(*ground_id)
            && !t.excavated_by.contains(&guid)
        {
            t.excavated_by.push(guid);
        }
    }
    s.model_mut().elements.insert(id, Element::Floor(f));
    Ok(told(&s.model, id))
}

/// What a command tells of hardscape `id`.
fn told(m: &Model, id: Id) -> Value {
    let Some(Element::Floor(f)) = m.elements.get(id) else { return json!({"id": id}) };
    let spec = f.hardscape.clone().unwrap_or_default();
    let faces = m.floor_faces(f);
    let (lo, hi) = faces
        .iter()
        .flat_map(|(ring, plane)| ring.iter().map(move |q| plane.at(*q)))
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), z| (lo.min(z), hi.max(z)));
    let area = geom::area(&f.boundary).abs() - f.openings.iter().map(|o| geom::area(o).abs()).sum::<f64>();
    let length: f64 = spec.centreline.windows(2).map(|w| w[0].dist(w[1])).sum();
    json!({
        "id": id,
        "type": f.type_name,
        "host": spec.ground.and_then(|g| m.elements.id(g)),
        "area_m2": (area / 1e4).round() / 100.0,
        "length": if spec.centreline.is_empty() { Value::Null } else { json!(hundredth(length)) },
        "width": if spec.centreline.is_empty() { Value::Null } else { json!(spec.width) },
        "offset": if spec.ground.is_some() { json!(spec.lift) } else { json!(f.offset) },
        "boundary": f.boundary,
        "top": if lo.is_finite() { json!([hundredth(lo), hundredth(hi)]) } else { Value::Null },
    })
}

/// `modify {id, hardscape: {centreline?, width?, offset?}}`: a hardscape's line, width and Offset from Ground changed,
/// its outline worked out again and it laid on its ground again.
pub fn modify(s: &mut Session, c: &str, id: Id, patch: &Value) -> Result<(), String> {
    only(c, patch, &["centreline", "width", "offset"]).map_err(|e| e.replacen(&format!("{c}:"), &format!("{c}: `hardscape`:"), 1))?;
    let m = &s.model;
    let Some(Element::Floor(f)) = m.elements.get(id) else { return Err(bad(c, format!("{id} is not a hardscape"))) };
    let Some(mut spec) = f.hardscape.clone() else { return Err(bad(c, format!("{id} is a floor, not a hardscape"))) };
    let mut f = f.clone();
    if let Some(v) = num(c, patch, "offset")? {
        if spec.ground.is_some() {
            spec.lift = v;
        } else {
            f.offset = v;
        }
    }
    let line = if absent(patch.get("centreline")) { None } else { Some(points(c, patch, "centreline")?) };
    let width = num(c, patch, "width")?;
    if line.is_some() || width.is_some() {
        let ground = spec.ground.and_then(|g| m.elements.id(g)).and_then(|g| match m.elements.get(g) {
            Some(Element::Toposolid(t)) => Some(t.clone()),
            _ => None,
        });
        let (Some(ground), false) = (ground, spec.centreline.is_empty()) else {
            return Err(bad(c, format!("{id} was not drawn by a centreline: edit its boundary to change its outline")));
        };
        let width = width.unwrap_or(spec.width);
        if !(width > 0.0 && width <= path::MAX_WIDTH) {
            return Err(bad(c, format!("`width` is over 0 and at most {} m, not {width} mm", path::MAX_WIDTH / 1000.0)));
        }
        let line = trimmed(c, &ground, line.unwrap_or_else(|| spec.centreline.clone()))?;
        f.boundary = outline(c, &ground, &line, width)?;
        f.sketch.clear();
        (spec.centreline, spec.width) = (line, width);
    }
    f.hardscape = Some(spec);
    let m = s.model_mut();
    m.elements.insert(id, Element::Floor(f));
    // Its sketch's lines are gone with the outline they drew: their ids go with them.
    m.sync_library();
    Ok(())
}

/// After a command: each hardscape on a toposolid laid on it again where the command changed the ground, a sub-division
/// of it or the hardscape itself, and kept among what cuts that ground (a copy of one cuts it as the first does). One
/// whose outline is no longer its centreline's (its boundary edited, or it moved) keeps the outline and is an area from
/// then on. One whose ground is gone stays as it lies, a hardscape of its own.
pub fn follow(s: &mut Session, before: &Model) -> Result<(), String> {
    let m = &s.model;
    let mut laid_again: Vec<(Id, Shape)> = Vec::new();
    let mut freed: Vec<Id> = Vec::new();
    let mut digs: Vec<(Id, crate::ids::Guid)> = Vec::new();
    let mut areas: Vec<Id> = Vec::new();
    for (id, e) in m.elements.iter() {
        let Element::Floor(f) = e else { continue };
        let Some(spec) = &f.hardscape else { continue };
        let Some(g) = spec.ground else { continue };
        let Some((ground_id, ground)) = m.elements.id(g).and_then(|i| match m.elements.get(i) {
            Some(Element::Toposolid(t)) => Some((i, t)),
            _ => None,
        }) else {
            freed.push(*id);
            continue;
        };
        let guid = m.guid(*id);
        if !ground.excavated_by.contains(&guid) {
            digs.push((ground_id, guid));
        }
        // Unchanged when the hardscape, its ground and every sub-division of that ground are as they were.
        let as_before = |i: Id| before.elements.get(i) == m.elements.get(i);
        // Drawn by a centreline, and its outline no longer that line's: an area from here on.
        if !spec.centreline.is_empty() && !as_before(*id) {
            let c = "hardscape";
            let drawn = trimmed(c, ground, spec.centreline.clone()).and_then(|line| outline(c, ground, &line, spec.width));
            let kept =
                drawn.is_ok_and(|ring| ring.len() == f.boundary.len() && ring.iter().zip(&f.boundary).all(|(a, b)| a.dist(*b) <= 0.5));
            if !kept {
                areas.push(*id);
            }
        }
        let subs_now: Vec<Id> = topo::subdivisions(m, g).into_iter().map(|(i, _)| i).collect();
        let subs_then: Vec<Id> = topo::subdivisions(before, g).into_iter().map(|(i, _)| i).collect();
        if as_before(*id) && as_before(ground_id) && subs_now == subs_then && subs_now.iter().all(|i| as_before(*i)) {
            continue;
        }
        let shape = laid(m, ground, f, spec.lift);
        if !shape.points.is_empty() && !same(&shape, &f.shape) {
            laid_again.push((*id, shape));
        }
    }
    if laid_again.is_empty() && freed.is_empty() && digs.is_empty() && areas.is_empty() {
        return Ok(());
    }
    let m = s.model_mut();
    for (ground, guid) in digs {
        if let Some(Element::Toposolid(t)) = m.elements.get_mut(ground) {
            t.excavated_by.push(guid);
        }
    }
    for id in areas {
        if let Some(Element::Floor(f)) = m.elements.get_mut(id)
            && let Some(spec) = f.hardscape.as_mut()
        {
            (spec.centreline, spec.width) = (Vec::new(), 0.0);
        }
    }
    for (id, shape) in laid_again {
        if let Some(Element::Floor(f)) = m.elements.get_mut(id) {
            f.shape = shape;
        }
    }
    for id in freed {
        if let Some(Element::Floor(f)) = m.elements.get_mut(id)
            && let Some(spec) = f.hardscape.as_mut()
        {
            // It keeps the top it has, and is a hardscape drawn free from here on.
            *spec = Hardscape::default();
        }
    }
    // The points it was laid on anew are parts with ids of their own.
    m.sync_library();
    Ok(())
}

/// Why floor `f`'s hardscape is not one the model takes, if it is not.
pub fn check(m: &Model, who: &str, f: &Floor, spec: &Hardscape) -> Result<(), String> {
    if !(spec.lift.is_finite() && spec.lift.abs() <= MAX_COORD) {
        return Err(format!("{who}: its Offset from Ground is {}, not a height in mm", spec.lift));
    }
    if spec.centreline.len() > path::MAX_CENTRELINE || spec.centreline.len() == 1 {
        return Err(format!("{who}: its centreline has {} points; it is 2 to {}", spec.centreline.len(), path::MAX_CENTRELINE));
    }
    if spec.centreline.iter().any(|q| !q.is_finite() || q.0.abs() > MAX_COORD || q.1.abs() > MAX_COORD) {
        return Err(format!("{who}: a point of its centreline is not within the model's reach"));
    }
    if spec.centreline.is_empty() != (spec.width == 0.0) || !(spec.width >= 0.0 && spec.width <= path::MAX_WIDTH) {
        return Err(format!("{who}: a width ({} mm) is a centreline's, over 0 and at most {} m", spec.width, path::MAX_WIDTH / 1000.0));
    }
    if let Some(g) = spec.ground {
        match m.elements.id(g).and_then(|i| m.elements.get(i)) {
            Some(Element::Toposolid(t)) if t.host.is_none() => {
                if t.level != f.level {
                    return Err(format!("{who}: a hardscape on a toposolid is on that toposolid's level"));
                }
            }
            _ => return Err(format!("{who}: the ground it lies on, {}, is not a toposolid of its own", m.shown(g))),
        }
    } else if spec.lift != 0.0 || !spec.centreline.is_empty() {
        return Err(format!("{who}: an Offset from Ground and a centreline are a hardscape's on a toposolid; this one lies on none"));
    }
    Ok(())
}
