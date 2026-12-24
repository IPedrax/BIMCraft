//! Heights set between known ones: a shape point interpolated on a line or a plane (`interpolate_point`, Revit's
//! Interpolate between Points), and the ground graded linearly from one point to another (`grade`)
//! ([the site](../../../../docs/areas/site.md#surface-tools)). Both change the shape of a toposolid, a floor or a flat
//! roof through its points and split lines, as the shape editor does.

use serde_json::{Value, json};

use crate::commands::{absent, bad, hundredth, id_opt, num, only};
use crate::engine::Session;
use crate::geom::P2;
use crate::model::{Element, Floor, Id, MAX_COORD, Model, ShapePoint, SplitLine, TOL};
use crate::walls::Plane;

/// The element a shape command works on, and it as a floor.
fn shaped(c: &str, s: &Session, p: &Value) -> Result<(Id, Floor), String> {
    let m = &s.model;
    let key = id_opt(c, p, "id")?.ok_or_else(|| bad(c, "`id`, the toposolid, floor or flat roof to shape, is required"))?;
    let id = m.elements.id(key).ok_or_else(|| bad(c, format!("no element {key}")))?;
    m.shapeable(id).map(|f| (id, f)).map_err(|e| bad(c, format!("{id}: {e}")))
}

/// How high `f`'s top stands at `q` now, in the project's z.
pub(super) fn height(m: &Model, f: &Floor, q: P2) -> f64 {
    m.floor_top(f).at(q) + m.shape_height(f, q)
}

/// A point a command gives: [x, y, z], a height in the project, or [x, y], the ground's own there.
fn point(c: &str, m: &Model, f: &Floor, v: &Value, what: &str) -> Result<[f64; 3], String> {
    let n: Vec<f64> = v.as_array().map(|a| a.iter().filter_map(Value::as_f64).collect()).unwrap_or_default();
    let all = v.as_array().map_or(0, Vec::len);
    let fine = |x: &f64| x.is_finite() && x.abs() <= MAX_COORD;
    match n.as_slice() {
        [x, y, z] if all == 3 && fine(x) && fine(y) && fine(z) => Ok([*x, *y, *z]),
        [x, y] if all == 2 && fine(x) && fine(y) => Ok([*x, *y, height(m, f, P2(*x, *y))]),
        _ => Err(bad(c, format!("{what} is [x, y, z], a height in the project (mm), or [x, y], the ground's own height there"))),
    }
}

/// `f`'s shape given a point at `at`, `z` high in the project: one already there takes the height.
pub(super) fn set(m: &Model, f: &mut Floor, at: P2, z: f64) {
    let over = z - m.floor_top(f).at(at);
    match f.shape.points.iter_mut().find(|x| x.at.dist(at) <= TOL) {
        Some(x) => x.z = over,
        None => f.shape.points.push(ShapePoint { at, z: over, ..Default::default() }),
    }
}

/// The shape put back on element `id`, and what a shape command tells of it.
pub(super) fn put(s: &mut Session, id: Id, f: Floor) -> (Value, Value) {
    if let Some(shape) = s.model_mut().elements.get_mut(id).and_then(Element::shape_mut) {
        *shape = f.shape;
    }
    let m = &s.model;
    match m.shapeable(id) {
        Ok(f) => {
            let faces = m.shape_planes(&f).map_or(0, |p| p.len());
            let range = m
                .floor_faces(&f)
                .iter()
                .flat_map(|(ring, plane)| ring.iter().map(move |q| plane.at(*q)))
                .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), z| (lo.min(z), hi.max(z)));
            (json!(faces), json!([hundredth(range.0), hundredth(range.1)]))
        }
        Err(_) => (Value::Null, Value::Null),
    }
}

/// The `interpolate_point` command.
pub fn interpolate_point(s: &mut Session, p: &Value) -> Result<Value, String> {
    let c = "interpolate_point";
    only(c, p, &["id", "at", "from", "from3"])?;
    let (id, mut f) = shaped(c, s, p)?;
    let m = &s.model;
    let at = crate::commands::point_opt(c, p, "at")?.ok_or_else(|| bad(c, "`at` [x, y], where the point goes, is required"))?;
    let given = |key: &str, n: usize| -> Result<Option<Vec<[f64; 3]>>, String> {
        match p.get(key) {
            v if absent(v) => Ok(None),
            Some(Value::Array(a)) if a.len() == n => {
                a.iter().map(|v| point(c, m, &f, v, &format!("each of `{key}`"))).collect::<Result<Vec<_>, _>>().map(Some)
            }
            _ => Err(bad(c, format!("`{key}` is {n} points, each [x, y, z]"))),
        }
    };
    let z = match (given("from", 2)?, given("from3", 3)?) {
        (Some(two), None) => {
            let (a, b) = (two[0], two[1]);
            let (pa, pb) = (P2(a[0], a[1]), P2(b[0], b[1]));
            let along = pb - pa;
            let length2 = along.dot(along);
            if length2 <= TOL * TOL {
                return Err(bad(c, "the two points of `from` are one in plan: no line runs through them"));
            }
            // Where `at` lies along the line in plan: its foot on it, past its ends too.
            let t = (at - pa).dot(along) / length2;
            a[2] + t * (b[2] - a[2])
        }
        (None, Some(three)) => {
            let plane = Plane::of(&[three[0], three[1], three[2]])
                .filter(|pl| pl.z.is_finite() && pl.g.0.is_finite() && pl.g.1.is_finite())
                .ok_or_else(|| bad(c, "the three points of `from3` are in one line in plan: no plane runs through them"))?;
            plane.at(at)
        }
        (None, None) => return Err(bad(c, "give `from`, two points [x, y, z] to run a line through, or `from3`, three for a plane")),
        (Some(_), Some(_)) => return Err(bad(c, "give `from` or `from3`, not both")),
    };
    if !(z.is_finite() && z.abs() <= MAX_COORD) {
        return Err(bad(c, format!("the height there would be {z} mm, past what a model reaches")));
    }
    set(m, &mut f, at, z);
    let offset = z - m.floor_top(&f).at(at);
    let (faces, top) = put(s, id, f);
    Ok(json!({"id": id, "at": at, "z": hundredth(z), "offset": hundredth(offset), "faces": faces, "top": top}))
}

/// Where segment a–b crosses segment c–d strictly inside both, as how far along a–b (0 to 1).
pub(super) fn crossing(a: P2, b: P2, c: P2, d: P2) -> Option<f64> {
    let (r, q) = (b - a, d - c);
    let den = r.0 * q.1 - r.1 * q.0;
    if den.abs() < 1e-12 {
        return None;
    }
    let t = ((c.0 - a.0) * q.1 - (c.1 - a.1) * q.0) / den;
    let u = ((c.0 - a.0) * r.1 - (c.1 - a.1) * r.0) / den;
    let (edge_t, edge_u) = (TOL / r.length().max(TOL), TOL / q.length().max(TOL));
    (t > edge_t && t < 1.0 - edge_t && u > edge_u && u < 1.0 - edge_u).then_some(t)
}

/// The `grade` command.
pub fn grade(s: &mut Session, p: &Value) -> Result<Value, String> {
    let c = "grade";
    only(c, p, &["id", "from", "to", "to_xy", "slope"])?;
    let (id, mut f) = shaped(c, s, p)?;
    let m = &s.model;
    let from = point(c, m, &f, p.get("from").ok_or_else(|| bad(c, "`from` [x, y, z], where the grade starts, is required"))?, "`from`")?;
    let slope = num(c, p, "slope")?;
    let to = match (p.get("to").filter(|v| !v.is_null()), p.get("to_xy").filter(|v| !v.is_null())) {
        (Some(v), None) => {
            if slope.is_some() && v.as_array().is_some_and(|a| a.len() == 3) {
                return Err(bad(c, "`to` with a height takes no `slope`: give `to_xy` [x, y] and `slope`, or `to` [x, y, z]"));
            }
            point(c, m, &f, v, "`to`")?
        }
        (None, Some(v)) => {
            let q = point(c, m, &f, v, "`to_xy`")?;
            if v.as_array().is_some_and(|a| a.len() != 2) {
                return Err(bad(c, "`to_xy` is [x, y]: the far end's height comes from `slope`, or stays the ground's"));
            }
            q
        }
        (None, None) => return Err(bad(c, "give `to` [x, y, z], or `to_xy` [x, y] with `slope`")),
        (Some(_), Some(_)) => return Err(bad(c, "give `to` or `to_xy`, not both")),
    };
    let (a, b) = (P2(from[0], from[1]), P2(to[0], to[1]));
    let length = a.dist(b);
    if length <= TOL {
        return Err(bad(c, "the grade's two ends are one point in plan"));
    }
    let end = match slope {
        Some(pct) if pct.is_finite() && pct.abs() <= 1000.0 => from[2] + pct / 100.0 * length,
        Some(pct) => return Err(bad(c, format!("`slope` is percent, -1000 to 1000, not {pct}"))),
        None => to[2],
    };
    if !(end.is_finite() && end.abs() <= MAX_COORD) {
        return Err(bad(c, format!("the far end would be {end} mm high, past what a model reaches")));
    }
    let z_at = |t: f64| from[2] + t * (end - from[2]);
    // Every shape point the segment passes over takes the grade's height there, and so does a point made where it
    // crosses a split line, which the line then runs through: no two lines cross.
    let mut set_points = 0usize;
    let mut stations: Vec<f64> = vec![0.0, 1.0];
    for x in &f.shape.points {
        let t = (x.at - a).dot(b - a) / (length * length);
        if t > 0.0 && t < 1.0 && x.at.dist(a + (b - a) * t) <= TOL {
            stations.push(t);
        }
    }
    for line in &f.shape.lines {
        stations.extend(crossing(a, b, line.a, line.b));
    }
    for (ring_a, ring_b) in std::iter::once(&f.boundary).chain(&f.openings).flat_map(|r| crate::geom::ring_edges(r)) {
        // Past the outline, or through a hole, there is no ground to grade.
        if crossing(a, b, ring_a, ring_b).is_some() {
            return Err(bad(
                c,
                "the grade's line leaves the element's outline, or runs through a hole in it: keep both ends and the line between them on it",
            ));
        }
    }
    stations.sort_by(f64::total_cmp);
    stations.dedup_by(|x, y| (*x - *y).abs() * length <= TOL);
    for t in &stations {
        set(m, &mut f, a + (b - a) * *t, z_at(*t));
        set_points += 1;
    }
    let there = f.shape.lines.iter().any(|l| (l.a.dist(a) <= TOL && l.b.dist(b) <= TOL) || (l.a.dist(b) <= TOL && l.b.dist(a) <= TOL));
    if !there {
        f.shape.lines.push(SplitLine { a, b, ..Default::default() });
    }
    let rise = end - from[2];
    let (faces, top) = put(s, id, f);
    Ok(json!({
        "id": id,
        "from": [hundredth(from[0]), hundredth(from[1]), hundredth(from[2])],
        "to": [hundredth(to[0]), hundredth(to[1]), hundredth(end)],
        "length": hundredth(length),
        "rise": hundredth(rise),
        "grade": hundredth(rise / length * 100.0),
        "grade_degrees": hundredth((rise / length).atan().to_degrees()),
        "points": set_points,
        "faces": faces,
        "top": top,
    }))
}
