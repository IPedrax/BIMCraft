//! A floor laid on the ground: Floor from Toposolid and Shape by Topography
//! ([the site](../../../../docs/areas/site.md#surface-tools)). The floor's shape takes a point at every vertex of the
//! ground's top inside its outline, at each of its own corners and where its outline crosses the top's folds, and a
//! split line along each fold inside it: its top is then the ground's, exactly, raised by an offset.

use std::collections::BTreeMap;

use serde_json::{Value, json};

use crate::commands::{absent, bad, element_id, hundredth, num, only};
use crate::engine::Session;
use crate::geom::{self, P2};
use crate::model::{Element, Floor, Id, MAX_SHAPE_POINTS, MAX_SPLIT_LINES, Model, Shape, ShapePoint, SplitLine, TOL, Toposolid};
use crate::site::ground::in_convex;
use crate::site::topo::Piece;

/// What a floor's shape is, laid on a ground: its points and lines, and what was done to fit them.
pub struct Draped {
    pub shape: Shape,
    /// Points let go to fit a floor's caps: from how many, to how many. None where all fit.
    pub simplified: Option<(usize, usize)>,
    /// Corners of the floor with no ground under them.
    pub off_ground: usize,
}

fn key(q: P2) -> (i64, i64) {
    (q.0.round() as i64, q.1.round() as i64)
}

/// Where segment a–b meets segment c–d, as how far along a–b (0 to 1): inside both, ends included.
fn meeting(a: P2, b: P2, c: P2, d: P2) -> Option<f64> {
    let (r, q) = (b - a, d - c);
    let den = r.0 * q.1 - r.1 * q.0;
    if den.abs() < 1e-9 {
        return None;
    }
    let t = ((c.0 - a.0) * q.1 - (c.1 - a.1) * q.0) / den;
    let u = ((c.0 - a.0) * r.1 - (c.1 - a.1) * r.0) / den;
    let (slack_t, slack_u) = (1e-3 / r.length().max(1e-3), 1e-3 / q.length().max(1e-3));
    (t >= -slack_t && t <= 1.0 + slack_t && u >= -slack_u && u <= 1.0 + slack_u).then_some(t.clamp(0.0, 1.0))
}

/// The shape a floor of `boundary` and `openings`, its flat top at `base`, takes to lie `lift` mm over `ground`; `own`
/// are the floor's points now, kept where no ground lies under them.
pub fn draped(m: &Model, ground: &[Piece], boundary: &[P2], openings: &[Vec<P2>], (base, lift): (f64, f64), own: &Shape) -> Draped {
    let on_edge = |ring: &[P2], q: P2| geom::ring_edges(ring).any(|(a, b)| geom::dist_to_segment(q, a, b) <= TOL);
    let inside =
        |q: P2| (geom::contains(boundary, q) || on_edge(boundary, q)) && !openings.iter().any(|o| geom::contains(o, q) && !on_edge(o, q));
    // The ground near the floor only: its pieces whose boxes reach the floor's.
    let (lo, hi) = boundary.iter().fold((P2(f64::INFINITY, f64::INFINITY), P2(f64::NEG_INFINITY, f64::NEG_INFINITY)), |(lo, hi), q| {
        (P2(lo.0.min(q.0), lo.1.min(q.1)), P2(hi.0.max(q.0), hi.1.max(q.1)))
    });
    let near: Vec<&Piece> = ground
        .iter()
        .filter(|(ring, _)| {
            let (a, b) = ring.iter().fold((P2(f64::INFINITY, f64::INFINITY), P2(f64::NEG_INFINITY, f64::NEG_INFINITY)), |(a, b), q| {
                (P2(a.0.min(q.0), a.1.min(q.1)), P2(b.0.max(q.0), b.1.max(q.1)))
            });
            a.0 <= hi.0 + TOL && b.0 >= lo.0 - TOL && a.1 <= hi.1 + TOL && b.1 >= lo.1 - TOL
        })
        .collect();
    // The ground's height at a point: the highest piece over it.
    let height = |q: P2| {
        near.iter()
            .filter(|(ring, _)| in_convex(ring, q))
            .map(|(_, plane)| plane.at(q))
            .fold(None, |best: Option<f64>, z| Some(best.map_or(z, |b| b.max(z))))
    };
    let mut points: BTreeMap<(i64, i64), ShapePoint> = BTreeMap::new();
    let mut put = |q: P2, z: f64| {
        let over = z + lift - base;
        let slot = points.entry(key(q)).or_insert(ShapePoint { at: q, z: over, ..Default::default() });
        if over > slot.z {
            slot.z = over;
        }
    };
    // Its own corners, where the ground lies under them.
    let mut off_ground = 0;
    for corner in boundary.iter().chain(openings.iter().flatten()) {
        match height(*corner) {
            Some(z) => put(*corner, z),
            None => off_ground += 1,
        }
    }
    // Every vertex of the ground inside it.
    for (ring, plane) in &near {
        for q in ring.iter().filter(|q| inside(**q)) {
            put(*q, plane.at(*q));
        }
    }
    // The ground's folds: each edge of its pieces once, with the planes either side; and its outer edges, where the
    // ground ends under the floor.
    type Edge = ((i64, i64), (i64, i64));
    let mut edges: BTreeMap<Edge, (P2, P2, usize)> = BTreeMap::new();
    for (ring, _) in &near {
        for (a, b) in geom::ring_edges(ring) {
            let k = if key(a) <= key(b) { (key(a), key(b)) } else { (key(b), key(a)) };
            edges.entry(k).or_insert((a, b, 0)).2 += 1;
        }
    }
    let rings: Vec<&[P2]> = std::iter::once(boundary).chain(openings.iter().map(Vec::as_slice)).collect();
    let mut lines: Vec<SplitLine> = Vec::new();
    for (a, b, _) in edges.values() {
        // Cut where it crosses the floor's outline and openings: each stretch inside is a split line, its ends points.
        let mut stations: Vec<f64> = vec![0.0, 1.0];
        for ring in &rings {
            for (c, d) in geom::ring_edges(ring) {
                stations.extend(meeting(*a, *b, c, d));
            }
        }
        stations.sort_by(f64::total_cmp);
        let length = a.dist(*b);
        stations.dedup_by(|x, y| (*x - *y).abs() * length <= TOL);
        for pair in stations.windows(2) {
            let (p, q) = (*a + (*b - *a) * pair[0], *a + (*b - *a) * pair[1]);
            let middle = P2((p.0 + q.0) / 2.0, (p.1 + q.1) / 2.0);
            if p.dist(q) <= TOL || !inside(middle) || rings.iter().any(|r| on_edge(r, middle)) {
                continue;
            }
            for end in [p, q] {
                if let Some(z) = height(end) {
                    put(end, z);
                }
            }
            lines.push(SplitLine { a: p, b: q, ..Default::default() });
        }
    }
    // The floor's own points and lines, where no ground lies under them.
    for x in own.points.iter().filter(|x| height(x.at).is_none()) {
        points.entry(key(x.at)).or_insert_with(|| x.clone());
    }
    let mut shape = Shape { points: points.into_values().collect(), lines: Vec::new() };
    // A split line runs between points of the shape or corners, never one a millimetre from another.
    let known: std::collections::BTreeSet<(i64, i64)> =
        shape.points.iter().map(|x| key(x.at)).chain(rings.iter().flat_map(|r| r.iter().map(|q| key(*q)))).collect();
    let snapped = |q: P2| shape.points.iter().find(|x| key(x.at) == key(q)).map_or(q, |x| x.at);
    let mut seen: std::collections::BTreeSet<Edge> = std::collections::BTreeSet::new();
    for l in lines.into_iter().chain(own.lines.iter().filter(|l| height(l.a).is_none() && height(l.b).is_none()).cloned()) {
        let (a, b) = (snapped(l.a), snapped(l.b));
        let k = if key(a) <= key(b) { (key(a), key(b)) } else { (key(b), key(a)) };
        if known.contains(&key(a)) && known.contains(&key(b)) && a.dist(b) > TOL && seen.insert(k) {
            shape.lines.push(SplitLine { a, b, ..l });
        }
    }
    // More than a floor holds: the lines are left out, and the points that shape the top least let go.
    let mut simplified = None;
    if shape.points.len() > MAX_SHAPE_POINTS || shape.lines.len() > MAX_SPLIT_LINES {
        let from = shape.points.len();
        shape.lines.clear();
        if from > MAX_SHAPE_POINTS {
            shape = thinned(m, boundary, openings, shape, MAX_SHAPE_POINTS);
        }
        simplified = Some((from, shape.points.len()));
    }
    Draped { shape, simplified, off_ground }
}

/// `shape`'s points kept to `most`: those that shape the top least let go (`site/simplify.rs`), read as a toposolid's of
/// the same outline.
fn thinned(m: &Model, boundary: &[P2], openings: &[Vec<P2>], shape: Shape, most: usize) -> Shape {
    let n = shape.points.len();
    let Some(level) = m.levels().first().map(|(id, _)| m.guid(*id)) else { return shape };
    let stand_in = Toposolid {
        type_name: String::new(),
        level,
        boundary: boundary.to_vec(),
        openings: openings.to_vec(),
        offset: 0.0,
        shape: shape.clone(),
        interval: 0.0,
        pattern_origin: P2(0.0, 0.0),
        pattern_angle: 0.0,
        pattern_scale: Default::default(),
        pattern_lock: None,
        name: String::new(),
        params: BTreeMap::new(),
        host: None,
        labels: Vec::new(),
        smooth: false,
        excavated_by: Vec::new(),
        dug_open: Vec::new(),
        filled_under: Vec::new(),
        graded_from: None,
        flat_bottom: None,
        path: None,
        curbs: Vec::new(),
        flat_top: None,
    };
    match crate::site::simplify::simplified(m, &stand_in, most as f64 / n as f64) {
        Ok(mut kept) => {
            kept.points.truncate(most);
            kept
        }
        // What cannot be weighed is thinned evenly.
        Err(_) => Shape { points: shape.points.into_iter().step_by(n.div_ceil(most).max(1)).take(most).collect(), lines: Vec::new() },
    }
}

/// The toposolid a drape command names, and its ground: its own top and its sub-divisions'.
fn ground_of(c: &str, m: &Model, p: &Value) -> Result<(Id, Vec<Piece>), String> {
    let id = element_id(
        c,
        m,
        p.get("toposolid").filter(|v| !v.is_null()).ok_or_else(|| bad(c, "`toposolid`, the ground to follow, is required"))?,
    )?;
    match m.elements.get(id) {
        Some(Element::Toposolid(t)) if t.host.is_none() => Ok((id, crate::site::cutfill::ground(m, t))),
        Some(Element::Toposolid(_)) => Err(bad(c, format!("{id} is a sub-division: name its toposolid, whose ground it is part of"))),
        _ => Err(bad(c, format!("`toposolid`: {id} is not a toposolid"))),
    }
}

/// The shape put on element `id`, and what the command tells.
fn finish(s: &mut Session, c: &str, id: Id, d: Draped) -> Result<Value, String> {
    let (points, lines) = (d.shape.points.len(), d.shape.lines.len());
    match s.model_mut().elements.get_mut(id).and_then(Element::shape_mut) {
        Some(shape) => *shape = d.shape,
        None => return Err(bad(c, format!("{id} has no shape to set"))),
    }
    let m = &s.model;
    let top = m.shapeable(id).ok().map(|f: Floor| {
        m.floor_faces(&f)
            .iter()
            .flat_map(|(ring, plane)| ring.iter().map(move |q| plane.at(*q)))
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), z| (lo.min(z), hi.max(z)))
    });
    Ok(json!({
        "id": id,
        "points": points,
        "lines": lines,
        "simplified": d.simplified.map(|(from, to)| json!({"from": from, "to": to})),
        "off_ground": d.off_ground,
        "top": top.filter(|t| t.0.is_finite()).map(|(lo, hi)| json!([hundredth(lo), hundredth(hi)])),
    }))
}

fn lift(c: &str, p: &Value) -> Result<f64, String> {
    match num(c, p, "offset")? {
        None => Ok(0.0),
        Some(v) if v.is_finite() && v.abs() <= crate::model::MAX_COORD => Ok(v),
        Some(v) => Err(bad(c, format!("`offset` is how far over the ground, mm, not {v}"))),
    }
}

/// The `floor_from_toposolid` command.
pub fn floor_from_toposolid(s: &mut Session, p: &Value) -> Result<Value, String> {
    let c = "floor_from_toposolid";
    only(c, p, &["toposolid", "boundary", "sketch", "offset", "type", "level", "openings"])?;
    let (ground_id, ground) = ground_of(c, &s.model, p)?;
    let over = lift(c, p)?;
    if absent(p.get("boundary")) && absent(p.get("sketch")) {
        return Err(bad(c, "give `boundary` [[x, y], …] or `sketch`, the floor's outline"));
    }
    // The floor, level and flat, as `floor` makes it: on the toposolid's level unless told.
    let mut q = json!({});
    for k in ["boundary", "sketch", "type", "openings"] {
        if let Some(v) = p.get(k).filter(|v| !v.is_null()) {
            q[k] = v.clone();
        }
    }
    q["level"] = match p.get("level").filter(|v| !v.is_null()) {
        Some(v) => v.clone(),
        None => match s.model.elements.get(ground_id) {
            Some(Element::Toposolid(t)) => json!(t.level),
            _ => Value::Null,
        },
    };
    let made = crate::commands::run_floor(s, &q).map_err(|e| e.replacen("floor:", &format!("{c}:"), 1))?;
    let id: Id = serde_json::from_value(made["id"].clone()).map_err(|_| bad(c, "the floor came back with no id"))?;
    let m = &s.model;
    let Some(Element::Floor(f)) = m.elements.get(id) else { return Err(bad(c, "the floor went missing as it was made")) };
    let base = m.floor_top(f).z;
    let d = draped(m, &ground, &f.boundary, &f.openings, (base, over), &Shape::default());
    if d.shape.points.is_empty() {
        return Err(bad(c, "the floor's outline lies nowhere over the toposolid: there is no ground to follow"));
    }
    finish(s, c, id, d)
}

/// The `shape_by_topography` command.
pub fn shape_by_topography(s: &mut Session, p: &Value) -> Result<Value, String> {
    let c = "shape_by_topography";
    only(c, p, &["id", "toposolid", "offset"])?;
    let m = &s.model;
    let (_, ground) = ground_of(c, m, p)?;
    let over = lift(c, p)?;
    let id = element_id(c, m, p.get("id").filter(|v| !v.is_null()).ok_or_else(|| bad(c, "`id`, the floor to shape, is required"))?)?;
    if matches!(m.elements.get(id), Some(Element::Toposolid(_))) {
        return Err(bad(c, format!("{id} is a toposolid: Shape by Topography lays a floor or a flat roof on one")));
    }
    let f = m.shapeable(id).map_err(|e| bad(c, format!("{id}: {e}")))?;
    if f.slope != 0.0 {
        return Err(bad(
            c,
            format!(
                "{id} slopes by its slope arrow: `modify` its `slope` to 0 first, since a shaped floor takes its falls from its points"
            ),
        ));
    }
    let base = m.floor_top(&f).z;
    let d = draped(m, &ground, &f.boundary, &f.openings, (base, over), &f.shape);
    if d.shape.points.len() == f.shape.points.iter().filter(|x| !ground.iter().any(|(ring, _)| in_convex(ring, x.at))).count() {
        return Err(bad(c, format!("{id} lies nowhere over the toposolid: there is no ground to follow")));
    }
    finish(s, c, id, d)
}
