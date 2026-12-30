//! Create from Import: a toposolid from a survey, a points file's (CSV or text) or a placed drawing's points, contours and
//! breaklines, through the terrain surface ([`crate::site::surface`]) ([the site](../../../../docs/areas/site.md#create-from-import)).

use std::collections::{BTreeMap, BTreeSet};
use std::io::Read;

use serde_json::{Value, json};

use crate::commands::{absent, bad, flag, hundredth, id_opt, level_param, m2, num, only, point_opt, points, ring, string, type_param};
use crate::engine::Session;
use crate::geom::{self, P2};
use crate::model::{Element, Id, MAX_COORD, MAX_TOPO_POINTS, Model, Shape, ShapePoint, Toposolid};
use crate::site::surface::{Line, Options};

/// The most bytes of a points file read, and the most points it gives.
pub const MAX_FILE: u64 = 64 << 20;
pub const MAX_FILE_POINTS: usize = 4 * crate::triangulation::MAX_CORNERS;

/// What a points file's columns are, in order: x, y and z (`xyz`), y, x and z (`yxz`), or a surveyor's point number first,
/// then northing, easting, elevation and a description (`pnezd`) or easting before northing (`penzd`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Order {
    Xyz,
    Yxz,
    Pnezd,
    Penzd,
}

impl Order {
    /// The order named `name` (`xyz`, `yxz`, `pnezd` or `penzd`).
    pub fn named(name: &str) -> Option<Order> {
        match name.to_ascii_lowercase().as_str() {
            "xyz" => Some(Order::Xyz),
            "yxz" => Some(Order::Yxz),
            "pnezd" => Some(Order::Pnezd),
            "penzd" => Some(Order::Penzd),
            _ => None,
        }
    }
}

/// The points `text` (a points file) gives, each [x, y, z] in its own units times `scale`, in `order`.
pub fn parse_points(text: &str, order: Order, scale: f64) -> Result<Vec<[f64; 3]>, String> {
    let mut points: Vec<[f64; 3]> = Vec::new();
    for (n, line) in text.lines().enumerate() {
        let number = n + 1;
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with("//") {
            continue;
        }
        let fields: Vec<&str> = line.split(|c: char| matches!(c, ',' | ';') || c.is_whitespace()).filter(|f| !f.is_empty()).collect();
        let f = |i: usize| -> Option<f64> { fields.get(i)?.parse::<f64>().ok() };
        let raw = match order {
            Order::Xyz => match (f(0), f(1), f(2)) {
                (Some(x), Some(y), Some(z)) => [x, y, z],
                _ => continue,
            },
            Order::Yxz => match (f(0), f(1), f(2)) {
                (Some(y), Some(x), Some(z)) => [x, y, z],
                _ => continue,
            },
            Order::Pnezd => match (f(1), f(2), f(3)) {
                (Some(y), Some(x), Some(z)) => [x, y, z],
                _ => continue,
            },
            Order::Penzd => match (f(1), f(2), f(3)) {
                (Some(x), Some(y), Some(z)) => [x, y, z],
                _ => continue,
            },
        };
        let check = |v: f64| -> Result<f64, String> {
            let scaled = v * scale;
            if scaled.is_finite() && scaled.abs() <= MAX_COORD {
                Ok(scaled)
            } else {
                Err(format!("line {number}: {v} is not a finite coordinate within {MAX_COORD} mm"))
            }
        };
        let [vx, vy, vz] = raw;
        let point = [check(vx)?, check(vy)?, check(vz)?];
        if points.len() >= MAX_FILE_POINTS {
            return Err(format!("more than {MAX_FILE_POINTS} points"));
        }
        points.push(point);
    }
    if points.is_empty() {
        return Err("no points were found in the file".into());
    }
    Ok(points)
}

/// What placed drawing `import` (a `cadimport`) gives a terrain, in the project's mm: its points with an elevation, and its
/// lines with one (contours and breaklines), of `layers` only when any are named.
pub fn cad_data(m: &Model, import: Id, layers: &[String]) -> Result<(Vec<[f64; 3]>, Vec<Line>), String> {
    let Some(Element::CadImport(ci)) = m.elements.get(import) else {
        return Err(format!("{import} is not a cadimport"));
    };
    let cad = m.cads.get(&ci.cad).ok_or_else(|| format!("the drawing `{}` of cadimport {import} is missing", ci.cad))?;
    let place = crate::model::cad_place(ci);
    let keep_layer = |layer: &str| layers.is_empty() || layers.iter().any(|l| l == layer);
    let mut points: Vec<[f64; 3]> = Vec::new();
    let mut lines: Vec<Line> = Vec::new();
    for e in &cad.dxf().entities {
        if !cad.shows(e, &ci.hidden) || !keep_layer(&e.layer) {
            continue;
        }
        let Some(z) = e.z.as_ref() else { continue };
        match &e.shape {
            crate::dxf::Shape::Point(p) => {
                if let crate::dxf::Z::Flat(z) = z {
                    let q = place(*p);
                    points.push([q.0, q.1, *z * ci.scale]);
                }
            }
            crate::dxf::Shape::Line(a, b) => {
                let zs = match z {
                    crate::dxf::Z::Flat(z) => vec![*z * ci.scale, *z * ci.scale],
                    crate::dxf::Z::Each(each) => match each.as_slice() {
                        [za, zb] => vec![*za * ci.scale, *zb * ci.scale],
                        _ => continue,
                    },
                };
                lines.push(Line { points: vec![place(*a), place(*b)], z: zs, closed: false });
            }
            crate::dxf::Shape::Polyline { pts, closed } => {
                let zs: Vec<f64> = match z {
                    crate::dxf::Z::Flat(z) => vec![*z * ci.scale; pts.len()],
                    crate::dxf::Z::Each(each) if each.len() == pts.len() => each.iter().map(|v| *v * ci.scale).collect(),
                    crate::dxf::Z::Each(_) => continue,
                };
                lines.push(Line { points: pts.iter().map(|&p| place(p)).collect(), z: zs, closed: *closed });
            }
            _ => {}
        }
    }
    if points.is_empty() && lines.is_empty() {
        return Err("the drawing has no points or lines with an elevation".into());
    }
    Ok((points, lines))
}

/// A surface's outline: the edges that belong to one triangle only, chained into one counter-clockwise ring, with corners
/// where it runs straight left out.
fn surface_outline(s: &crate::site::surface::Surface) -> Result<Vec<P2>, String> {
    let not_one = || "the surface's outline is not one ring".to_string();
    let mut edge_count: BTreeMap<(usize, usize), usize> = BTreeMap::new();
    for tri in &s.triangles {
        let [a, b, c] = *tri;
        for (i, j) in [(a, b), (b, c), (c, a)] {
            let key = if i <= j { (i, j) } else { (j, i) };
            *edge_count.entry(key).or_insert(0) += 1;
        }
    }
    let mut adj: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    let mut count = 0usize;
    for (&(a, b), &n) in &edge_count {
        if n == 1 {
            adj.entry(a).or_default().push(b);
            adj.entry(b).or_default().push(a);
            count += 1;
        }
    }
    if count < 3 {
        return Err("the surface has no outline to make a boundary from".into());
    }
    if adj.values().any(|v| v.len() != 2) {
        return Err(not_one());
    }
    let start = *adj.keys().next().ok_or_else(|| "the surface has no outline to make a boundary from".to_string())?;
    let mut ring: Vec<P2> = Vec::with_capacity(adj.len());
    let mut prev: Option<usize> = None;
    let mut cur = start;
    loop {
        let point = *s.points.get(cur).ok_or_else(|| "the surface's outline names a corner it does not have".to_string())?;
        ring.push(point);
        let nbrs = adj.get(&cur).ok_or_else(not_one)?;
        let next = match (prev, nbrs.as_slice()) {
            (None, [a, _]) => *a,
            (Some(p), [a, b]) => {
                if *a == p {
                    *b
                } else {
                    *a
                }
            }
            _ => return Err(not_one()),
        };
        if next == start {
            break;
        }
        if ring.len() > adj.len() {
            return Err(not_one());
        }
        prev = Some(cur);
        cur = next;
    }
    if ring.len() != adj.len() {
        return Err(not_one());
    }
    if geom::area(&ring) < 0.0 {
        ring.reverse();
    }
    let ring = drop_straight(ring);
    if ring.len() < 3 {
        return Err("the surface's outline has fewer than three corners".into());
    }
    Ok(ring)
}

/// A ring without the corners where it runs straight: its two edges' cross product is within a billionth of their lengths'
/// product.
pub(crate) fn drop_straight(mut ring: Vec<P2>) -> Vec<P2> {
    while ring.len() > 3 {
        let n = ring.len();
        let straight = |a: P2, b: P2, c: P2| {
            let (u, v) = (b - a, c - b);
            u.cross(v).abs() <= 1e-9 * u.length() * v.length()
        };
        let prevs = ring.iter().cycle().skip(n - 1).take(n);
        let nexts = ring.iter().cycle().skip(1).take(n);
        let mut keep = Vec::with_capacity(n);
        let mut changed = false;
        for ((&prev, &cur), &next) in prevs.zip(ring.iter()).zip(nexts) {
            if straight(prev, cur, next) {
                changed = true;
            } else {
                keep.push(cur);
            }
        }
        if !changed {
            break;
        }
        if keep.len() >= 3 {
            ring = keep;
        } else {
            break;
        }
    }
    ring
}

/// `toposolid_import`: a toposolid from a points file or a placed drawing.
pub fn toposolid_import(s: &mut Session, p: &Value) -> Result<Value, String> {
    let c = "toposolid_import";
    only(
        c,
        p,
        &[
            "file",
            "text",
            "order",
            "units",
            "import",
            "layers",
            "position",
            "at",
            "acquire",
            "boundary",
            "simplify",
            "ignore_loops_under",
            "outliers",
            "flat",
            "type",
            "level",
            "name",
        ],
    )?;
    let given = |key: &str| !matches!(p.get(key), None | Some(Value::Null));
    let (has_file, has_text, has_import) = (given("file"), given("text"), given("import"));
    let sources = usize::from(has_file) + usize::from(has_text) + usize::from(has_import);
    if sources == 0 {
        return Err(bad(c, "give `file`, `text` or `import`"));
    }
    if sources > 1 {
        return if has_import {
            Err(bad(c, "give one of `file`, `text` or `import`, not `import` with another"))
        } else {
            Err(bad(c, "give `file` or `text`, not both"))
        };
    }
    let order_name = string(c, p, "order")?.unwrap_or_else(|| "xyz".to_string());
    let order = Order::named(&order_name).ok_or_else(|| bad(c, format!("`order` is xyz, yxz, pnezd or penzd, not `{order_name}`")))?;
    let unit_name = string(c, p, "units")?.unwrap_or_else(|| "m".to_string());
    let scale = match unit_name.to_ascii_lowercase().as_str() {
        "mm" => 1.0,
        "cm" => 10.0,
        "m" => 1000.0,
        "in" => 25.4,
        "ft" => 304.8,
        _ => return Err(bad(c, format!("`units` is mm, cm, m, in or ft, not `{unit_name}`"))),
    };
    if given("flat") && !has_import {
        return Err(bad(c, "`flat` gives heights to a drawing's contours: it goes with `import`"));
    }
    let mut flat = None;
    let (data_points, data_lines): (Vec<[f64; 3]>, Vec<Line>) = if has_file {
        let path = string(c, p, "file")?.ok_or_else(|| bad(c, "`file` must be a path"))?;
        // Read no more than the cap, whatever the file says its size is: a device, a pipe or a file of /proc says 0 and
        // may never end.
        let mut text = String::new();
        std::fs::File::open(&path)
            .and_then(|f| f.take(MAX_FILE + 1).read_to_string(&mut text))
            .map_err(|e| bad(c, format!("{path}: {e}")))?;
        if text.len() as u64 > MAX_FILE {
            return Err(bad(c, format!("{path} is more than the {MAX_FILE} bytes a points file may be")));
        }
        let points = parse_points(&text, order, scale).map_err(|e| bad(c, format!("{path}: {e}")))?;
        (points, Vec::new())
    } else if has_text {
        let text = match p.get("text") {
            Some(Value::String(t)) => t.clone(),
            _ => return Err(bad(c, "`text` must be the points file's text")),
        };
        if text.len() as u64 > MAX_FILE {
            return Err(bad(c, format!("`text` is more than the {MAX_FILE} bytes a points file may be")));
        }
        let text_points = parse_points(&text, order, scale).map_err(|e| bad(c, e))?;
        (text_points, Vec::new())
    } else {
        let key = id_opt(c, p, "import")?.ok_or_else(|| bad(c, "`import` must be a cadimport's id or GUID"))?;
        let import = s.model.elements.id(key).ok_or_else(|| bad(c, format!("no element {key}")))?;
        if given("flat") {
            let (lines, said) = crate::site::flat::import(c, &s.model, import, p)?;
            flat = Some(said);
            (Vec::new(), lines)
        } else {
            let layers: Vec<String> = match p.get("layers") {
                None | Some(Value::Null) => Vec::new(),
                Some(Value::Array(a)) if a.len() <= crate::model::MAX_HIDDEN => a
                    .iter()
                    .map(|v| match v {
                        Value::String(name) if name.chars().count() <= crate::model::MAX_TEXT => Ok(name.clone()),
                        _ => Err(bad(c, format!("`layers` lists layers by name, not {v}"))),
                    })
                    .collect::<Result<Vec<String>, String>>()?,
                Some(v) => {
                    return Err(bad(c, format!("`layers` is a list of layer names, of up to {}, not {v}", crate::model::MAX_HIDDEN)));
                }
            };
            let (points, lines) = cad_data(&s.model, import, &layers).map_err(|e| bad(c, e))?;
            (points, lines)
        }
    };
    let level = level_param(c, &s.model, p, "level")?;
    let base = s.model.elevation(level);
    let (data_points, placed) = if has_import {
        if given("position") || given("at") || p.get("acquire").is_some_and(|v| v != &Value::Bool(false)) {
            return Err(bad(c, "a drawing's points are where the drawing is placed: `position`, `at` and `acquire` are for a points file"));
        }
        (data_points, Placed::default())
    } else {
        let how = Placing {
            position: string(c, p, "position")?,
            at: point_opt(c, p, "at")?,
            acquire: flag(c, p, "acquire")?,
            base,
            site: s.model.site().clone(),
            survey: s.model.coordinates.survey,
        };
        place(data_points, how).map_err(|e| bad(c, e))?
    };
    // Spikes and holes taken out, when asked: each said in the reply.
    let (data_points, dropped) = match p.get("outliers") {
        None | Some(Value::Null) | Some(Value::Bool(false)) => (data_points, Vec::new()),
        Some(v) => {
            let (k, sigma) = match v {
                Value::Bool(true) => (OUTLIER_K, OUTLIER_SIGMA),
                Value::Object(o) if o.keys().all(|key| key == "k" || key == "sigma") => {
                    let k = match o.get("k") {
                        None | Some(Value::Null) => OUTLIER_K,
                        Some(k) => k.as_u64().and_then(|k| usize::try_from(k).ok()).filter(|k| (3..=64).contains(k)).ok_or_else(|| {
                            bad(c, format!("`outliers`: `k`, the neighbours a point is held against, is 3 to 64, not {k}"))
                        })?,
                    };
                    let sigma = match o.get("sigma") {
                        None | Some(Value::Null) => OUTLIER_SIGMA,
                        Some(x) => x
                            .as_f64()
                            .filter(|x| x.is_finite() && *x > 0.0 && *x <= 100.0)
                            .ok_or_else(|| bad(c, format!("`outliers`: `sigma` is over 0, up to 100, not {x}")))?,
                    };
                    (k, sigma)
                }
                _ => return Err(bad(c, "`outliers` is {k?, sigma?}, true for 8 and 3.0, or null to keep every point")),
            };
            let out = outliers(&data_points, k, sigma);
            let gone: BTreeSet<usize> = out.iter().map(|(i, _)| *i).collect();
            let dropped: Vec<Value> = out
                .iter()
                .filter_map(|(i, median)| data_points.get(*i).map(|q| (q, median)))
                .map(|(q, median)| json!({"at": [hundredth(q[0]), hundredth(q[1])], "z": hundredth(q[2]), "median": hundredth(*median)}))
                .collect();
            let kept = data_points.into_iter().enumerate().filter(|(i, _)| !gone.contains(i)).map(|(_, q)| q).collect();
            (kept, dropped)
        }
    };
    let boundary = match p.get("boundary") {
        None | Some(Value::Null) => None,
        _ => Some(ring(points(c, p, "boundary")?)),
    };
    let simplify = num(c, p, "simplify")?.unwrap_or(50.0);
    if !(simplify.is_finite() && simplify >= 0.0) {
        return Err(bad(
            c,
            format!("`simplify` is how far, mm, a contour's vertex may lie off the line through its neighbours: 0 or more, not {simplify}"),
        ));
    }
    let loops_m2 = num(c, p, "ignore_loops_under")?.unwrap_or(0.0);
    let ignore_loops_under = loops_m2 * 1e6;
    if !(loops_m2.is_finite() && loops_m2 >= 0.0 && ignore_loops_under.is_finite()) {
        return Err(bad(
            c,
            format!("`ignore_loops_under` is the area, m², under which a closed contour is left out: 0 or more, not {loops_m2}"),
        ));
    }
    let surface = crate::site::surface::build(&data_points, &data_lines, &Options { simplify, ignore_loops_under, boundary })
        .map_err(|e| bad(c, e))?;
    let outline = surface_outline(&surface).map_err(|e| bad(c, e))?;
    let area = m2(geom::area(&outline).abs());
    let m = &s.model;
    let type_name = type_param(c, p, m, "toposolid")?;
    let name = match string(c, p, "name")? {
        Some(n) => n,
        None => {
            let word = m.language.word(bimcraft_i18n::msg!("Toposolid"));
            let taken: BTreeSet<&str> = m
                .elements
                .values()
                .filter_map(|e| match e {
                    Element::Toposolid(t) => Some(t.name.as_str()),
                    _ => None,
                })
                .collect();
            (1..).map(|k| format!("{word} {k}")).find(|n| !taken.contains(n.as_str())).unwrap_or_default()
        }
    };
    let mut shape_points: Vec<ShapePoint> = Vec::with_capacity(surface.points.len());
    for (i, &at) in surface.points.iter().enumerate() {
        let z = surface.z.get(i).copied().ok_or_else(|| bad(c, "a surface point has no elevation"))?;
        shape_points.push(ShapePoint { at, z: z - base, ..Default::default() });
    }
    let n = shape_points.len();
    let mut notes = surface.notes;
    let mut solid = Toposolid {
        type_name,
        level,
        boundary: outline,
        openings: Vec::new(),
        offset: 0.0,
        shape: Shape { points: shape_points, lines: Vec::new() },
        interval: 1000.0,
        pattern_origin: P2(0.0, 0.0),
        pattern_angle: 0.0,
        pattern_scale: Default::default(),
        pattern_lock: None,
        name: name.clone(),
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
    if n > MAX_TOPO_POINTS {
        let keep = MAX_TOPO_POINTS as f64 / n as f64;
        let shape = crate::site::simplify::simplified(&s.model, &solid, keep).map_err(|e| bad(c, e))?;
        let made = shape.points.len();
        solid.shape = shape;
        notes.push(format!("simplified from {n} to {made} points"));
    }
    if let Some(site) = placed.site {
        s.model_mut().set_site(site);
    }
    let id = s.model_mut().insert(Element::Toposolid(solid));
    let Some(Element::Toposolid(t)) = s.model.elements.get(id) else {
        return Err(bad(c, "the toposolid went missing as it was made"));
    };
    let (lo, hi) = s.model.toposolid_range(t);
    let point_count = t.shape.points.len();
    let mut reply = json!({
        "id": id,
        "name": name,
        "points": point_count,
        "area_m2": area,
        "top": [hundredth(lo), hundredth(hi)],
        "notes": notes,
    });
    if !absent(p.get("outliers")) && p.get("outliers") != Some(&Value::Bool(false)) {
        reply["outliers"] = json!({"count": dropped.len(), "dropped": dropped});
    }
    if let Some(d) = placed.moved {
        reply["moved"] = json!(d.map(hundredth));
    }
    if let Some(l) = placed.acquired {
        reply["acquired"] = json!(l);
    }
    if let Some(said) = flat {
        reply["flat"] = said;
    }
    Ok(reply)
}

/// The neighbours a point is held against, and how many of their median deviations off their median it may stand:
/// statistics' usual settings, not a standard's values.
pub const OUTLIER_K: usize = 8;
pub const OUTLIER_SIGMA: f64 = 3.0;
/// The least a deviation is taken as, mm: neighbours that agree to the hair still allow a point this much times sigma.
const OUTLIER_FLOOR: f64 = 1.0;

/// The outliers among survey `points`: each one's index and the median height of its `k` nearest neighbours in plan. A
/// point is one when its height is more than `sigma` times its neighbours' median absolute deviation off their median,
/// and it stands alone there: none of those neighbours is as near its own height. So a spike or a hole goes, and a
/// ridge, a kerb or a wall's top, each of whose points has a neighbour at its height (the last of a row too), stays.
/// Fewer points than `k` + 1 have none.
pub fn outliers(points: &[[f64; 3]], k: usize, sigma: f64) -> Vec<(usize, f64)> {
    let n = points.len();
    if k == 0 || n <= k {
        return Vec::new();
    }
    // A grid of cells about as wide as two points stand apart, to find a point's neighbours without looking at all.
    let (mut lo, mut hi) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
    for q in points {
        for i in 0..2 {
            if let (Some(l), Some(h), Some(v)) = (lo.get_mut(i), hi.get_mut(i), q.get(i)) {
                *l = l.min(*v);
                *h = h.max(*v);
            }
        }
    }
    let (w, h) = (hi[0] - lo[0], hi[1] - lo[1]);
    if !(w.is_finite() && h.is_finite()) {
        return Vec::new();
    }
    let cell = ((w * h).max(1.0) / n as f64).sqrt().max(1.0) * 2.0;
    let key = |q: &[f64; 3]| (((q[0] - lo[0]) / cell).floor() as i64, ((q[1] - lo[1]) / cell).floor() as i64);
    let mut grid: BTreeMap<(i64, i64), Vec<usize>> = BTreeMap::new();
    for (i, q) in points.iter().enumerate() {
        grid.entry(key(q)).or_default().push(i);
    }
    let reach = ((w.max(h) / cell).ceil() as i64).max(1) + 1;
    let median = |v: &mut Vec<f64>| -> f64 {
        v.sort_by(f64::total_cmp);
        let mid = v.len() / 2;
        match (v.get(mid), v.len().is_multiple_of(2) && mid > 0) {
            (Some(x), true) => (x + v.get(mid - 1).copied().unwrap_or(*x)) / 2.0,
            (Some(x), false) => *x,
            (None, _) => 0.0,
        }
    };
    let mut out = Vec::new();
    for (i, q) in points.iter().enumerate() {
        let (cx, cy) = key(q);
        // Rings of cells outwards until there are enough, then one ring more: a nearer one may lie just past a corner.
        let mut near: Vec<(f64, f64)> = Vec::new();
        let mut enough_at: Option<i64> = None;
        for r in 0..=reach {
            for dx in -r..=r {
                for dy in -r..=r {
                    if dx.abs().max(dy.abs()) != r {
                        continue;
                    }
                    for &j in grid.get(&(cx + dx, cy + dy)).into_iter().flatten() {
                        if let (true, Some(o)) = (j != i, points.get(j)) {
                            near.push(((o[0] - q[0]).hypot(o[1] - q[1]), o[2]));
                        }
                    }
                }
            }
            match enough_at {
                None if near.len() >= k => enough_at = Some(r),
                Some(at) if r > at => break,
                _ => {}
            }
        }
        if near.len() < k {
            continue;
        }
        near.sort_by(|a, b| a.0.total_cmp(&b.0));
        near.truncate(k);
        let mut heights: Vec<f64> = near.iter().map(|(_, z)| *z).collect();
        let mid = median(&mut heights);
        let mut off: Vec<f64> = heights.iter().map(|z| (z - mid).abs()).collect();
        let allowed = sigma * median(&mut off).max(OUTLIER_FLOOR);
        let alone = !heights.iter().any(|z| (*z - q[2]).abs() <= allowed);
        if (q[2] - mid).abs() > allowed && alone {
            out.push((i, mid));
        }
    }
    out
}

/// How a points file's survey is placed: `position` center (the default: its middle on `at`, the origin unless given, its
/// lowest point on the level at `base`), origin (its coordinates the project's, moved by `at`) or shared (its coordinates the
/// site's, `site`, placed where the site puts them; `acquire` first sets the site from the survey, so its middle lands on the
/// origin and its foot on 0, rounded to the metre).
pub struct Placing {
    pub position: Option<String>,
    pub at: Option<P2>,
    pub acquire: bool,
    pub base: f64,
    pub site: crate::model::Georeference,
    /// The Survey Point, internal: where an acquired site is reported at.
    pub survey: [f64; 3],
}

/// A survey placed: what was added to every point (center and origin), and the site acquired.
#[derive(Default)]
pub struct Placed {
    pub moved: Option<[f64; 3]>,
    pub site: Option<crate::model::Georeference>,
    pub acquired: Option<crate::coordinates::Location>,
}

/// `points`, a survey's in its own coordinates (mm), placed in the project as `how` says; refused where one would land past
/// what a model reaches.
pub fn place(points: Vec<[f64; 3]>, how: Placing) -> Result<(Vec<[f64; 3]>, Placed), String> {
    let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    for q in &points {
        for k in 0..3 {
            lo[k] = lo[k].min(q[k]);
            hi[k] = hi[k].max(q[k]);
        }
    }
    let middle = [(lo[0] + hi[0]) * 0.5, (lo[1] + hi[1]) * 0.5];
    let shared_only = |what: &str| format!("`{what}` takes the site from the survey: give it with `position`: shared");
    let mut placed = Placed::default();
    let out: Vec<[f64; 3]> = match how.position.as_deref() {
        None | Some("center" | "centre") => {
            if how.acquire {
                return Err(shared_only("acquire"));
            }
            let at = how.at.unwrap_or(P2(0.0, 0.0));
            let d = [at.0 - middle[0], at.1 - middle[1], how.base - lo[2]];
            placed.moved = Some(d);
            points.iter().map(|q| [q[0] + d[0], q[1] + d[1], q[2] + d[2]]).collect()
        }
        Some("origin") => {
            if how.acquire {
                return Err(shared_only("acquire"));
            }
            match how.at {
                Some(at) => {
                    placed.moved = Some([at.0, at.1, 0.0]);
                    points.iter().map(|q| [q[0] + at.0, q[1] + at.1, q[2]]).collect()
                }
                None => points,
            }
        }
        Some("shared") => {
            if how.at.is_some() {
                return Err("`at` places a survey by its middle or its origin; by shared coordinates the site places it".into());
            }
            let mut site = how.site;
            if how.acquire {
                site.acquire([middle[0], middle[1], lo[2]]);
                site.check()?;
                placed.acquired = Some(site.location(how.survey));
                placed.site = Some(site.clone());
            }
            points.iter().map(|&q| site.to_internal(q)).collect()
        }
        Some(o) => {
            return Err(format!(
                "`position` is center (its middle on the origin, its lowest point on the level), origin (its coordinates the \
                 project's) or shared (its coordinates the site's), not {o}"
            ));
        }
    };
    if let Some(q) = out.iter().find(|q| !q.iter().all(|v| v.is_finite() && v.abs() <= MAX_COORD)) {
        return Err(format!(
            "it would land at [{:.0}, {:.0}, {:.0}] mm, past the {MAX_COORD} mm a model reaches: place it by its middle \
             (`position`: center), or set the site (`georeference`) and place it by shared coordinates",
            q[0], q[1], q[2]
        ));
    }
    Ok((out, placed))
}
