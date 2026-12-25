//! A toposurface from a scan's points (Site > Import Toposurface > From Point Cloud): the points classified as ground, thinned
//! to one a square, triangulated ([the site](../../../../docs/areas/site.md#ground-from-a-point-cloud)).
//!
//! An aerial survey (LAS, LAZ) says of each point what it lies on. Its ground points are the ground, and a surface of them
//! runs under the trees and the buildings that were scanned over it. A scan nobody classified has only its lowest points to go
//! by: the lowest in each square is near the ground where the square is wider than what stands on it.

use std::collections::{BTreeMap, HashMap};

use serde_json::{Value, json};

use crate::cloud::{GROUND, NEVER_CLASSIFIED};
use crate::commands::{absent, bad, num, only, string};
use crate::engine::Session;
use crate::geom::{self, P2};
use crate::model::{Element, Id, MAX_COORD, Model};

/// The most points a surface made of a scan has: a ground of a square kilometre at two metres and a half.
pub const MAX_GROUND_POINTS: usize = 160_000;
/// The narrowest a square may be, mm.
const MIN_SPACING: f64 = 10.0;
/// The most points one square keeps for its median: past it, those that come later are left out.
const MAX_IN_SQUARE: usize = 4096;

/// Which of a square's points stands for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Method {
    Lowest,
    Median,
}

/// What a class of the LAS specification is called (ASPRS LAS 1.4 R15, the standard point classes).
pub fn class_name(class: u8) -> &'static str {
    use bimcraft_i18n::ui_msg;
    match class {
        0 => ui_msg!("Never Classified"),
        1 => ui_msg!("Unassigned"),
        2 => ui_msg!("Ground"),
        3 => ui_msg!("Low Vegetation"),
        4 => ui_msg!("Medium Vegetation"),
        5 => ui_msg!("High Vegetation"),
        6 => ui_msg!("Building"),
        7 => ui_msg!("Low Point (Noise)"),
        9 => ui_msg!("Water"),
        10 => ui_msg!("Rail"),
        11 => ui_msg!("Road Surface"),
        13 => ui_msg!("Wire Guard"),
        14 => ui_msg!("Wire Conductor"),
        15 => ui_msg!("Transmission Tower"),
        16 => ui_msg!("Wire Connector"),
        17 => ui_msg!("Bridge Deck"),
        18 => ui_msg!("High Noise"),
        19 => ui_msg!("Overhead Structure"),
        20 => ui_msg!("Ignored Ground"),
        21 => ui_msg!("Snow"),
        22 => ui_msg!("Temporal Exclusion"),
        _ => ui_msg!("Other"),
    }
}

/// How many of the points the project holds of scan `cloud` are of each class; empty when its file classified none.
pub fn class_counts(cloud: &crate::cloud::Cloud) -> BTreeMap<u8, usize> {
    let mut counts = BTreeMap::new();
    for c in cloud.classes().unwrap_or_default() {
        *counts.entry(*c).or_default() += 1;
    }
    counts
}

/// The points kept so far, one or more a square.
struct Squares {
    side: f64,
    method: Method,
    kept: HashMap<(i64, i64), Vec<[f64; 3]>>,
}

impl Squares {
    fn add(&mut self, p: [f64; 3]) {
        let at = ((p[0] / self.side).floor() as i64, (p[1] / self.side).floor() as i64);
        let there = self.kept.entry(at).or_default();
        if self.method == Method::Lowest
            && let Some(low) = there.first_mut()
        {
            if p[2] < low[2] {
                *low = p;
            }
        } else if there.len() < MAX_IN_SQUARE {
            there.push(p);
        }
    }

    /// One point for each square, west to east and south to north.
    fn points(self) -> Vec<[f64; 3]> {
        let mut out: Vec<((i64, i64), [f64; 3])> = self
            .kept
            .into_iter()
            .filter_map(|(at, mut all)| {
                all.sort_by(|a, b| a[2].total_cmp(&b[2]));
                all.get((all.len().saturating_sub(1)) / 2).map(|p| (at, *p))
            })
            .collect();
        out.sort_by_key(|(at, _)| *at);
        out.into_iter().map(|(_, p)| p).collect()
    }
}

/// The point cloud `cloud` names: an element's id, or the name of a scan placed once.
fn cloud_of(c: &str, m: &Model, p: &Value) -> Result<Id, String> {
    match p.get("cloud") {
        Some(Value::String(name)) if name.parse::<Id>().is_err() => {
            let placed: Vec<Id> = m
                .elements
                .iter()
                .filter_map(|(id, e)| match e {
                    Element::PointCloud(pc) if pc.cloud == *name => Some(*id),
                    _ => None,
                })
                .collect();
            match placed.as_slice() {
                [one] => Ok(*one),
                [] => Err(bad(c, format!("no point cloud of a scan named `{name}` is placed"))),
                more => Err(bad(c, format!("the scan `{name}` is placed {} times: give one's id", more.len()))),
            }
        }
        Some(v) if !v.is_null() => {
            let key = crate::commands::id_opt(c, p, "cloud")?.ok_or_else(|| bad(c, "`cloud` is a point cloud's id"))?;
            let id = m.elements.id(key).ok_or_else(|| bad(c, format!("no element {key}")))?;
            match m.elements.get(id) {
                Some(Element::PointCloud(_)) => Ok(id),
                _ => Err(bad(c, format!("{id} is no point cloud"))),
            }
        }
        _ => Err(bad(c, "`cloud`, the point cloud to read, is required: its id, or its scan's name")),
    }
}

/// The classes to read: those given; ground when none are, and every point when `null` is said.
fn classes(c: &str, p: &Value) -> Result<Option<Vec<u8>>, String> {
    match p.get("classes") {
        None => Ok(Some(vec![GROUND])),
        Some(Value::Null) => Ok(None),
        Some(Value::Array(a)) if !a.is_empty() && a.len() <= 256 => a
            .iter()
            .map(|v| v.as_u64().and_then(|n| u8::try_from(n).ok()).ok_or_else(|| bad(c, "`classes` lists LAS classes, 0 to 255")))
            .collect::<Result<_, _>>()
            .map(Some),
        Some(_) => Err(bad(c, "`classes` lists LAS classes, as [2] for ground, or is null for every point")),
    }
}

/// The `toposurface_from_cloud` command.
pub fn toposurface_from_cloud(s: &mut Session, p: &Value) -> Result<Value, String> {
    let c = "toposurface_from_cloud";
    only(c, p, &["cloud", "classes", "spacing", "boundary", "method", "name"])?;
    let m = &s.model;
    let id = cloud_of(c, m, p)?;
    let Some(Element::PointCloud(pc)) = m.elements.get(id) else { return Err(bad(c, "the point cloud is gone")) };
    let cloud = m.clouds.get(&pc.cloud).ok_or_else(|| bad(c, format!("the project holds no scan `{}`", pc.cloud)))?;
    let wanted = classes(c, p)?;
    if wanted.is_some() && cloud.classes().is_none() {
        return Err(bad(c, "This cloud has no classification: pass classes: null to use every point"));
    }
    let side = num(c, p, "spacing")?.unwrap_or(1000.0);
    if !(side.is_finite() && (MIN_SPACING..=MAX_COORD).contains(&side)) {
        return Err(bad(c, format!("`spacing` is the side of the square one point is kept in, {MIN_SPACING} mm at least")));
    }
    let method = match string(c, p, "method")?.as_deref() {
        None | Some("lowest") => Method::Lowest,
        Some("median") => Method::Median,
        Some(other) => return Err(bad(c, format!("`method` is lowest or median, not `{other}`"))),
    };
    let boundary = if absent(p.get("boundary")) { None } else { Some(crate::commands::points(c, p, "boundary")?) };
    if let Some(ring) = &boundary {
        crate::site::check("the boundary", ring).map_err(|e| bad(c, e))?;
    }

    // Each point where the cloud is placed.
    let (sin, cos) = pc.angle.to_radians().sin_cos();
    let up = m.elevation(pc.level) + pc.offset;
    let place = |q: &[f32; 3]| {
        let (x, y) = (f64::from(q[0]), f64::from(q[1]));
        [pc.at.0 + x * cos - y * sin, pc.at.1 + x * sin + y * cos, up + f64::from(q[2])]
    };
    let mut squares = Squares { side, method, kept: HashMap::new() };
    let (mut read, mut used) = (0usize, 0usize);
    let mut counts: BTreeMap<u8, usize> = BTreeMap::new();
    let mut take = |points: &[[f32; 3]], kinds: Option<&[u8]>| -> Result<(), String> {
        for (i, q) in points.iter().enumerate() {
            read += 1;
            let kind = kinds.and_then(|k| k.get(i).copied()).unwrap_or(NEVER_CLASSIFIED);
            if kinds.is_some() {
                *counts.entry(kind).or_default() += 1;
            }
            if wanted.as_ref().is_some_and(|w| !w.contains(&kind)) {
                continue;
            }
            let at = place(q);
            if !at.iter().all(|v| v.is_finite() && v.abs() <= MAX_COORD)
                || boundary.as_ref().is_some_and(|r| !geom::contains(r, P2(at[0], at[1])))
            {
                continue;
            }
            used += 1;
            squares.add(at);
        }
        // Squares far finer than the points fill are refused before they fill the memory.
        if squares.kept.len() > 8 * MAX_GROUND_POINTS {
            return Err(bad(c, too_many(squares.kept.len(), side, true)));
        }
        Ok(())
    };
    // A big scan's index has every point of it; the project itself holds only the top.
    if cloud.index().is_some() {
        // Not at hand: the top is read, and the reply says how many points there are.
        let _ = cloud.attach_in(s.path.as_deref(), s.index_dir.as_deref());
    }
    match cloud.indexed() {
        Some(index) => {
            let source = index.source();
            let progress = s.progress.clone();
            if let Some(p) = &progress {
                p.stage(bimcraft_i18n::ui_msg!("Reading the points"), source.len() as u64);
            }
            for i in 0..source.len() {
                let node = source.load(i).map_err(|e| bad(c, e))?;
                take(&node.points, node.classes.as_deref())?;
                if let Some(p) = &progress {
                    p.step(1);
                    p.check()?;
                }
            }
        }
        None => take(cloud.shared_points().as_slice(), cloud.classes())?,
    }
    let kept = squares.kept.len();
    let told: Vec<Value> = counts.iter().map(|(k, n)| json!({"class": k, "name": class_name(*k), "points": n})).collect();
    if used == 0 {
        let there = counts.keys().map(|k| format!("{k} ({})", class_name(*k))).collect::<Vec<_>>().join(", ");
        return Err(bad(
            c,
            format!(
                "none of its {read} points is of those classes{}{}",
                if boundary.is_some() { " inside the boundary" } else { "" },
                if there.is_empty() { String::new() } else { format!("; it has {there}") }
            ),
        ));
    }
    if kept > MAX_GROUND_POINTS {
        return Err(bad(c, too_many(kept, side, false)));
    }
    let points = squares.points();
    let source = cloud.source().to_string();
    let t = surface_of(points, &format!("las: {source}")).map_err(|e| bad(c, e))?;
    let name = string(c, p, "name")?.unwrap_or_else(|| pc.cloud.clone());
    let new = crate::site::toposurface::insert(s, t, Some(&name));
    let Some(Element::Toposurface(t)) = s.model.elements.get(new) else {
        return Err(bad(c, "the toposurface went missing as it was made"));
    };
    let mut reply = crate::site::toposurface::told(&s.model, new, t);
    reply["read"] = json!(read);
    reply["used"] = json!(used);
    reply["classes"] = json!(told);
    // Only the top of a scan whose index isn't at hand was read.
    if let Some(all) = cloud_read(&s.model, id).filter(|n| *n > read) {
        reply["of"] = json!(all);
    }
    Ok(reply)
}

/// How many points the file of point cloud `id` held.
fn cloud_read(m: &Model, id: Id) -> Option<usize> {
    let Some(Element::PointCloud(pc)) = m.elements.get(id) else { return None };
    m.clouds.get(&pc.cloud).map(crate::cloud::Cloud::read)
}

/// What a spacing that keeps too many points is told, with one that would do.
fn too_many(kept: usize, side: f64, more: bool) -> String {
    let wider = (side * (kept as f64 / MAX_GROUND_POINTS as f64).sqrt() / 100.0).ceil() * 100.0;
    format!(
        "one point every {side} mm keeps {}{kept} points, more than the {MAX_GROUND_POINTS} a surface made of a scan has: give a \
         `spacing` of {wider} mm or more, or a `boundary` round less of it",
        if more { "over " } else { "" }
    )
}

/// A toposurface of scattered `points`, triangulated within their hull.
pub(crate) fn surface_of(points: Vec<[f64; 3]>, source: &str) -> Result<crate::site::toposurface::Toposurface, String> {
    let plan: Vec<P2> = points.iter().map(|p| P2(p[0], p[1])).collect();
    let hull = geom::hull(plan.clone());
    if hull.len() < 3 || geom::area(&hull).abs() < 1.0 {
        return Err("the points kept are all on one line, so they make no surface: give a smaller `spacing`".into());
    }
    let t = crate::triangulation::scattered(&hull, &plan, MAX_GROUND_POINTS + 1024)?;
    // Each corner is a point given: its height is that point's. Both are in order of place, or found near it.
    let key = |p: P2| ((p.0 / 2.0).floor() as i64, (p.1 / 2.0).floor() as i64);
    let mut near: HashMap<(i64, i64), Vec<[f64; 3]>> = HashMap::new();
    for p in points {
        near.entry(key(P2(p[0], p[1]))).or_default().push(p);
    }
    let height = |q: P2| {
        let (x, y) = key(q);
        (x - 1..=x + 1)
            .flat_map(|i| (y - 1..=y + 1).map(move |j| (i, j)))
            .filter_map(|k| near.get(&k))
            .flatten()
            .min_by(|a, b| P2(a[0], a[1]).dist(q).total_cmp(&P2(b[0], b[1]).dist(q)))
            .map(|p| p[2])
    };
    let corners = t.points.iter().map(|q| height(*q).map(|z| [q.0, q.1, z])).collect::<Option<Vec<_>>>().ok_or("a corner has no height")?;
    let triangles = t.triangles.iter().map(|k| k.map(|i| i as u32)).collect();
    crate::site::toposurface::make(corners, Some(triangles), Vec::new(), source)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::cloud::tests::{classified, las};

    fn run(s: &mut Session, id: &str, p: Value) -> Value {
        s.execute(id, &p).unwrap_or_else(|e| panic!("{id}: {e}"))
    }

    /// A square of 20 m scanned every half a metre: ground rising 0.1 a metre to the east, and over every other point a
    /// canopy 4 m up; brought in standing on Level 1 with its middle on the origin.
    fn scanned(classes: bool) -> (Session, Value) {
        let mut pts = Vec::new();
        for i in 0..=40 {
            for j in 0..=40 {
                let z = i * 50;
                pts.push(([i * 500, j * 500, z], 0, [0; 3]));
                if i < 40 {
                    pts.push(([i * 500 + 20, j * 500, z + 4000], 0, [0; 3]));
                }
            }
        }
        let mut bytes = las(2, 1, [1.0; 3], [0.0; 3], 0, &pts);
        if classes {
            let kinds: Vec<u8> = pts.iter().map(|(p, ..)| if p[0] % 500 == 0 { 2 } else { 5 }).collect();
            bytes = classified(bytes, &kinds);
        }
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("survey.las");
        std::fs::write(&path, bytes).unwrap();
        let mut s = Session::new();
        let r = run(&mut s, "point_cloud", json!({"path": path, "units": "mm", "level": "Level 1", "spacing": 0}));
        (s, r["id"].clone())
    }

    fn surface(s: &Session, r: &Value) -> crate::site::toposurface::Toposurface {
        let id = s.model.elements.id(serde_json::from_value::<crate::ids::Guid>(r["id"].clone()).unwrap()).unwrap();
        match s.model.elements.get(id) {
            Some(Element::Toposurface(t)) => t.clone(),
            _ => panic!("no toposurface"),
        }
    }

    #[test]
    fn ground_points_make_a_toposurface_thinned_to_the_spacing() {
        let (mut s, id) = scanned(true);
        let r = run(&mut s, "toposurface_from_cloud", json!({"cloud": id, "spacing": 2000}));
        assert_eq!((&r["read"], &r["used"]), (&json!(3321), &json!(1681)), "{r}");
        assert_eq!(
            r["classes"],
            json!([{"class": 2, "name": "Ground", "points": 1681}, {"class": 5, "name": "High Vegetation", "points": 1640}])
        );
        let t = surface(&s, &r);
        assert_eq!(t.source, "las: survey.las");
        assert!((100..=144).contains(&t.points.len()), "one in each 2 m: {}", t.points.len());
        // Every corner is on the ground, where the cloud was placed: none on the canopy.
        let (lo, hi) = t.points.iter().fold((f64::MAX, f64::MIN), |(l, h), p| (l.min(p[2]), h.max(p[2])));
        assert!(hi - lo <= 2000.0 + 1e-6, "{lo} to {hi}");
        for p in &t.points {
            let q = t.points[0];
            assert!(((p[2] - q[2]) - (p[0] - q[0]) * 0.1).abs() < 1.0, "{p:?} is on the slope");
        }
        // Only inside a boundary, and by the middle of each square.
        let r = run(
            &mut s,
            "toposurface_from_cloud",
            json!({"cloud": "survey", "spacing": 2000, "method": "median", "boundary": [[-5000, -5000], [5000, -5000], [5000, 5000], [-5000, 5000]]}),
        );
        assert!(surface(&s, &r).points.iter().all(|p| p[0].abs() <= 5000.0 && p[1].abs() <= 5000.0));
        // What it can't do is said with what would.
        for (p, why) in [
            (json!({"cloud": id, "classes": [9]}), "it has 2 (Ground), 5 (High Vegetation)"),
            (json!({"cloud": id, "spacing": 1}), "`spacing`"),
            (json!({"cloud": id, "spacing": 100000, "boundary": [[1000, 1000], [9000, 1000], [9000, 9000]]}), "smaller `spacing`"),
            (json!({"cloud": "nothing"}), "no point cloud"),
            (json!({"cloud": id, "method": "mean"}), "lowest or median"),
        ] {
            let e = s.execute("toposurface_from_cloud", &p).unwrap_err().to_string();
            assert!(e.contains(why), "{p}: {e}");
        }
    }

    #[test]
    fn without_classes_the_lowest_per_cell_is_taken() {
        let (mut s, id) = scanned(false);
        let e = s.execute("toposurface_from_cloud", &json!({"cloud": id})).unwrap_err().to_string();
        assert!(e.contains("This cloud has no classification: pass classes: null to use every point"), "{e}");
        let r = run(&mut s, "toposurface_from_cloud", json!({"cloud": id, "classes": null, "spacing": 1000}));
        let t = surface(&s, &r);
        let (lo, hi) = t.points.iter().fold((f64::MAX, f64::MIN), |(l, h), p| (l.min(p[2]), h.max(p[2])));
        assert!(hi - lo <= 2000.0 + 1e-6, "under the canopy: {lo} to {hi}");
        assert_eq!(r["classes"], json!([]));
    }

    /// Real surveys, downloaded for a test by hand and never kept with the source: `BIMCRAFT_LAS_DIR` is their folder.
    #[test]
    fn real_surveys_make_ground() {
        let Ok(folder) = std::env::var("BIMCRAFT_LAS_DIR") else { return };
        for file in std::fs::read_dir(folder).unwrap().flatten().map(|f| f.path()) {
            if !file.extension().is_some_and(|e| e == "las" || e == "laz") {
                continue;
            }
            for units in ["m", "ft"] {
                let mut s = Session::new();
                let placed = s.execute("point_cloud", &json!({"path": file, "units": units, "level": "Level 1", "spacing": 0})).unwrap();
                let t0 = std::time::Instant::now();
                let r = s.execute("toposurface_from_cloud", &json!({"cloud": placed["id"], "spacing": 3000}));
                println!("{} in {units}: {:?} {:?}", file.display(), t0.elapsed(), r);
            }
        }
    }
}
