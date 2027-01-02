//! Category-pair interference checks over the project's tessellated physical solids.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::commands::{bad, category, only};
use crate::csg;
use crate::engine::Session;
use crate::ids::{Guid, Id};
use crate::link::{self, Federation};
use crate::model::Model;
use crate::view3d::{P3, Solid, add, cross, dot, mul, solids_among_cancellable, sub};

/// Numerical accuracy of the existing solid cutter, in millimetres.
const EPS: f64 = 1e-5;
const MAX_SWEEP_PAIRS: usize = 2_000_000;
const MAX_SOLID_PAIRS: usize = 100_000;
const MAX_HITS: usize = 10_000;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Query {
    a: Vec<String>,
    b: Vec<String>,
    #[serde(default)]
    links: bool,
    #[serde(default)]
    exclude: Vec<String>,
}

#[derive(Clone, Serialize)]
pub(crate) struct Component {
    pub id: Id,
    pub guid: Guid,
    pub category: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub link: Option<Guid>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
}

#[derive(Serialize)]
pub(crate) struct Hit {
    pub a: Component,
    pub b: Component,
    pub at: P3,
    pub bounds: [P3; 2],
    /// Largest of the constituent closed-solid intersections, without double-counting overlapping pieces.
    pub volume_mm3: f64,
}

#[derive(Serialize)]
struct Skipped {
    component: Component,
    reason: &'static str,
}

#[derive(Serialize)]
pub(crate) struct Report {
    pub clashes: Vec<Hit>,
    links: Vec<Value>,
    nested_links_checked: bool,
    skipped_geometry: Vec<Skipped>,
    candidate_elements: usize,
    tested_solid_pairs: usize,
}

pub(crate) fn command(s: &mut Session, p: &Value) -> Result<Value, String> {
    let c = "clash";
    only(c, p, &["a", "b", "links", "exclude"])?;
    let q = serde_json::from_value(p.clone()).map_err(|e| bad(c, e))?;
    let report = check(&s.model, q).map_err(|e| bad(c, e))?;
    serde_json::to_value(report).map_err(|e| bad(c, e))
}

fn category_set(values: Vec<String>) -> Result<BTreeSet<String>, String> {
    if values.is_empty() || values.len() > 64 || values.iter().any(|s| s.trim().is_empty() || s.len() > 120) {
        return Err("each side needs one to 64 category names".to_string());
    }
    Ok(values.iter().map(|s| category(s.trim())).collect())
}

#[derive(Clone, Copy)]
struct Box3 {
    lo: P3,
    hi: P3,
}

impl Box3 {
    fn of(tris: &[[P3; 3]]) -> Option<Self> {
        let mut points = tris.iter().flatten();
        let &first = points.next()?;
        Some(points.fold(Self { lo: first, hi: first }, |acc, p| Self {
            lo: std::array::from_fn(|k| acc.lo[k].min(p[k])),
            hi: std::array::from_fn(|k| acc.hi[k].max(p[k])),
        }))
    }

    fn overlap(self, other: Self) -> Option<Self> {
        let lo = std::array::from_fn(|k| self.lo[k].max(other.lo[k]));
        let hi = std::array::from_fn(|k| self.hi[k].min(other.hi[k]));
        (0..3).all(|k| hi[k] - lo[k] > EPS).then_some(Self { lo, hi })
    }

    fn centre(self) -> P3 {
        mul(add(self.lo, self.hi), 0.5)
    }

    fn union(self, other: Self) -> Self {
        Self { lo: std::array::from_fn(|k| self.lo[k].min(other.lo[k])), hi: std::array::from_fn(|k| self.hi[k].max(other.hi[k])) }
    }
}

struct Part {
    bounds: Box3,
    tris: Vec<[P3; 3]>,
}

struct Shape {
    component: Component,
    a: bool,
    b: bool,
    bounds: Box3,
    parts: Vec<Part>,
}

fn component(federation: &Federation, id: Id) -> Option<Component> {
    let model = &federation.model;
    let e = model.elements.get(id)?;
    let (guid, link, path) = match federation.origins.get(&id) {
        Some(&(idx, source)) => {
            let link = federation.links.get(idx)?;
            (source, Some(link.guid), Some(link.path.clone()))
        }
        None => (model.elements.guid(id)?, None, None),
    };
    Some(Component { id, guid, category: model.filed_category(e).to_string(), link, path })
}

/// A corner on the cutter's grid and the net number of times each segment is traversed.
type Corner = [i64; 3];
type Edges = BTreeMap<(Corner, Corner), i32>;

fn count_edge(edges: &mut Edges, a: Corner, b: Corner, count: i32) {
    if count == 0 {
        return;
    }
    let (key, delta) = if a < b { ((a, b), count) } else { ((b, a), -count) };
    let balance = edges.entry(key).or_default();
    *balance += delta;
    if *balance == 0 {
        edges.remove(&key);
    }
}

/// Do the two segments overlap from their common end? The shorter end must lie on the longer
/// segment. Rounding each corner to the grid can shift the end and the line by half a cell each
/// in each coordinate, so allow at most one cell's diagonal, in grid units.
fn same_ray(a: Corner, b: Corner, c: Corner) -> bool {
    let direction = |p: Corner| sub(p.map(|v| v as f64), a.map(|v| v as f64));
    let (u, v) = (direction(b), direction(c));
    let n = cross(u, v);
    dot(u, v) > 0.0 && dot(n, n) <= 3.0 * dot(u, u).max(dot(v, v))
}

/// Check the oriented boundary without changing the mesh used for intersection. A solid cut can
/// leave one long edge facing several shorter ones on the adjacent face. Only those edges left
/// after exact cancellation need to be split. Boxes and prisms are closed by construction.
fn closed(tris: &[[P3; 3]], origin: P3, meter: &mut csg::Meter) -> Result<bool, &'static str> {
    let mut edges = Edges::new();
    let mut any = false;
    for t in tris {
        let [a, b, c] = t.map(|p| sub(p, origin).map(|n| (n / EPS).round() as i64));
        if a == b || b == c || c == a {
            continue;
        }
        any = true;
        for (a, b) in [(a, b), (b, c), (c, a)] {
            count_edge(&mut edges, a, b, 1);
        }
    }
    // At the least remaining corner every incident edge starts there in the map. Cancel the
    // common length of two opposite traversals and put back only the excess. Each step removes
    // at least one segment. Count comparisons too, in case many edges meet at the same corner.
    while let Some(((a, b), n)) = edges.pop_first() {
        let mut mate = None;
        for (&(start, c), &m) in &edges {
            if start != a {
                break;
            }
            meter.spend(1).map_err(|_| "too many split edges to verify the mesh")?;
            if n.signum() != m.signum() && same_ray(a, b, c) {
                mate = Some((c, n.signum() * n.abs().min(m.abs())));
                break;
            }
        }
        let Some((c, paired)) = mate else { return Ok(false) };
        count_edge(&mut edges, a, b, n - paired);
        count_edge(&mut edges, a, c, paired);
        count_edge(&mut edges, c, b, paired);
    }
    Ok(any)
}

/// The volume closed mesh `tris` holds, mm³, reckoned from `origin`: a point near it keeps the sum exact far from zero.
pub(crate) fn volume(tris: &[[P3; 3]], origin: P3) -> f64 {
    tris.iter()
        .map(|t| {
            let [a, b, c] = t.map(|p| sub(p, origin));
            dot(a, cross(b, c)) / 6.0
        })
        .sum()
}

fn part(solid: &Solid, seams: &mut csg::Meter) -> Result<Part, &'static str> {
    let is_mesh = matches!(solid, Solid::Mesh { .. });
    let tris = match solid {
        Solid::Mesh { tris, .. } => {
            if tris.len() > csg::MAX_TRIANGLES {
                return Err("mesh exceeds the solid cutter's triangle limit");
            }
            tris.clone()
        }
        s => {
            let mut tris = Vec::new();
            s.tris(&mut tris);
            tris.into_iter().map(|t| t.p).collect()
        }
    };
    let Some(bounds) = Box3::of(&tris) else {
        return Err("no closed solid");
    };
    if is_mesh && !closed(&tris, bounds.lo, seams)? {
        return Err("open or inconsistently wound mesh");
    }
    let mut tris = tris;
    let signed = volume(&tris, bounds.centre());
    if signed.abs() <= EPS || !signed.is_finite() {
        return Err("zero-volume or invalid solid");
    }
    if signed < 0.0 {
        for t in &mut tris {
            t.swap(1, 2);
        }
    }
    Ok(Part { bounds, tris })
}

fn intersect(a: &Part, b: &Part, meter: &mut csg::Meter) -> Result<Option<(Box3, f64)>, String> {
    let Some(overlap) = a.bounds.overlap(b.bounds) else {
        return Ok(None);
    };
    let origin = overlap.centre();
    let local = |p: &Part| p.tris.iter().map(|t| t.map(|q| sub(q, origin))).collect::<Vec<_>>();
    let (a, b) = (local(a), local(b));
    let (lo, hi) = (sub(overlap.lo, origin), sub(overlap.hi, origin));
    let measure = |tris: &[[P3; 3]]| {
        let Some(bounds) = Box3::of(tris) else { return Ok(None) };
        let v = volume(tris, [0.0; 3]);
        // No intersection can reach past either part or hold more than its own bounding box.
        let capacity: f64 = sub(bounds.hi, bounds.lo).into_iter().map(|size| size + 2.0 * EPS).product();
        if (0..3).any(|k| bounds.lo[k] < lo[k] - EPS || bounds.hi[k] > hi[k] + EPS) || !v.is_finite() || v < -EPS || v > capacity + EPS {
            return Err("the solid cutter returned an intersection outside the parts' bounds".to_string());
        }
        Ok((v > EPS && bounds.overlap(bounds).is_some()).then(|| (Box3 { lo: add(bounds.lo, origin), hi: add(bounds.hi, origin) }, v)))
    };
    let cut = csg::intersect(&a, &b, meter)?;
    match measure(&cut) {
        Ok(hit) => Ok(hit),
        Err(_) => measure(&csg::intersect_near(&a, &b, (lo, hi), meter)?),
    }
}

pub(crate) fn check(model: &Arc<Model>, q: Query) -> Result<Report, String> {
    let (a, b) = (category_set(q.a)?, category_set(q.b)?);
    if q.exclude.len() > 256 || q.exclude.iter().any(|s| s.len() > 4096) || (!q.links && !q.exclude.is_empty()) {
        return Err("exclude is for linked checks and takes up to 256 names, paths or link GUIDs".to_string());
    }
    let federation = if q.links {
        link::for_coordination(model, &q.exclude)
    } else {
        Federation { model: Arc::clone(model), origins: BTreeMap::new(), links: Vec::new() }
    };
    let m = &federation.model;
    let among: BTreeSet<_> =
        m.elements.iter().filter_map(|(&id, e)| [&a, &b].iter().any(|of| of.contains(m.filed_category(e))).then_some(id)).collect();
    let mut shapes: BTreeMap<Id, Shape> = BTreeMap::new();
    let mut skipped = BTreeMap::new();
    let mut seams = csg::Meter::default();
    let solids = solids_among_cancellable(m, Some(&among), &|| false).unwrap_or_default();
    for solid in &solids {
        let id = solid.owner();
        let Some(component) = component(&federation, id) else { continue };
        let part = match part(solid, &mut seams) {
            Ok(part) => part,
            Err(reason) => {
                skipped.entry(id).or_insert(Skipped { component, reason });
                continue;
            }
        };
        let shape = shapes.entry(id).or_insert_with(|| Shape {
            a: a.contains(&component.category),
            b: b.contains(&component.category),
            component,
            bounds: part.bounds,
            parts: Vec::new(),
        });
        shape.bounds = shape.bounds.union(part.bounds);
        shape.parts.push(part);
    }
    for id in among {
        if !shapes.contains_key(&id)
            && !skipped.contains_key(&id)
            && let Some(component) = component(&federation, id)
        {
            skipped.insert(id, Skipped { component, reason: "no 3D solid" });
        }
    }
    let mut report = Report {
        clashes: Vec::new(),
        links: federation
            .links
            .iter()
            .map(|l| {
                json!({
                    "id": l.id, "guid": l.guid, "name": l.name, "path": l.path, "status": l.status, "reason": l.reason, "nested": l.nested,
                })
            })
            .collect(),
        nested_links_checked: false,
        skipped_geometry: skipped.into_values().collect(),
        candidate_elements: 0,
        tested_solid_pairs: 0,
    };
    let mut shapes: Vec<_> = shapes.into_values().collect();
    let Some(extent) = shapes.iter().map(|s| s.bounds).reduce(Box3::union) else {
        return Ok(report);
    };
    let span = sub(extent.hi, extent.lo);
    let axis = (0..3).max_by(|&a, &b| span[a].total_cmp(&span[b])).unwrap_or(0);
    shapes.sort_by(|a, b| a.bounds.lo[axis].total_cmp(&b.bounds.lo[axis]).then(a.component.id.cmp(&b.component.id)));
    let mut swept = 0;
    let mut meter = csg::Meter::default();
    for (i, left) in shapes.iter().enumerate() {
        for right in shapes.iter().skip(i + 1).take_while(|r| r.bounds.lo[axis] < left.bounds.hi[axis] - EPS) {
            swept += 1;
            if swept > MAX_SWEEP_PAIRS {
                return Err("too many overlapping element extents; use narrower categories or exclude links".to_string());
            }
            let (a, b) = if left.a && right.b {
                (left, right)
            } else if right.a && left.b {
                (right, left)
            } else {
                continue;
            };
            if (a.component.link.is_some() && a.component.link == b.component.link) || a.bounds.overlap(b.bounds).is_none() {
                continue;
            }
            report.candidate_elements += 1;
            let mut largest = None;
            for x in &a.parts {
                for y in &b.parts {
                    report.tested_solid_pairs += 1;
                    if report.tested_solid_pairs > MAX_SOLID_PAIRS {
                        return Err("too many solid pairs; use narrower categories or exclude links".to_string());
                    }
                    let cut =
                        intersect(x, y, &mut meter).map_err(|e| format!("elements {} and {}: {e}", a.component.id, b.component.id))?;
                    if let Some((bounds, v)) = cut
                        && largest.is_none_or(|(_, best)| v > best)
                    {
                        largest = Some((bounds, v));
                    }
                }
            }
            if let Some((bounds, volume_mm3)) = largest {
                if report.clashes.len() >= MAX_HITS {
                    return Err("too many clashes; use narrower categories or exclude links".to_string());
                }
                report.clashes.push(Hit {
                    a: a.component.clone(),
                    b: b.component.clone(),
                    at: bounds.centre(),
                    bounds: [bounds.lo, bounds.hi],
                    volume_mm3,
                });
            }
        }
    }
    report.clashes.sort_by_key(|h| (h.a.id, h.b.id));
    Ok(report)
}

/// Export one topic per clash without creating project views.
pub(crate) fn export(s: &mut Session, p: &Value) -> Result<Value, String> {
    use crate::export::formats::coordination::{Reference, Topic, Version, archive, uuid};
    use crate::view3d::{Camera, LENS};
    let c = "clash_export";
    only(c, p, &["a", "b", "links", "exclude", "path", "version"])?;
    let path = crate::commands::string(c, p, "path")?.ok_or_else(|| bad(c, "path is required"))?;
    if !std::path::Path::new(&path)
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("bcfzip") || ext.eq_ignore_ascii_case("bcf"))
    {
        return Err(bad(c, "the path must end in .bcfzip or .bcf"));
    }
    let version = crate::commands::string(c, p, "version")?.unwrap_or_else(|| "2.1".to_string());
    let version = Version::parse(&version).map_err(|e| bad(c, e))?;
    let mut arguments = p.clone();
    if let Some(obj) = arguments.as_object_mut() {
        obj.remove("path");
        obj.remove("version");
    }
    let q = serde_json::from_value(arguments).map_err(|e| bad(c, e))?;
    let report = check(&s.model, q).map_err(|e| bad(c, e))?;
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let topics: Vec<_> = report
        .clashes
        .iter()
        .map(|h| {
            let a = &h.a;
            let b = &h.b;
            let selection = [a, b];
            // Hash stable source identities, independent of runtime IDs, sweep order or input side.
            let mut identity = selection.map(|e| (e.link.map(Guid::as_u128), e.guid.as_u128()));
            identity.sort_unstable();
            let guid = |salt: u8| {
                let mut value = u128::from(salt) + 0x6c62272e07bb014262b821756295c58d;
                for (link, source) in identity {
                    for byte in link.unwrap_or(0).to_le_bytes().into_iter().chain(source.to_le_bytes()) {
                        value = (value ^ u128::from(byte)).wrapping_mul(0x0000000001000000000000000000013b);
                    }
                }
                uuid((value & !((0xf << 76) | (3 << 62))) | (4 << 76) | (2 << 62))
            };
            let describe = |e: &Component| format!("{} {} ({})", e.category, e.guid, e.path.as_deref().unwrap_or("host project"));
            let extent = sub(h.bounds[1], h.bounds[0]);
            let distance = (2.0 * dot(extent, extent).sqrt()).max(1200.0);
            let direction = crate::view3d::unit([0.8, -1.0, 0.7]);
            Topic {
                guid: guid(1),
                viewpoint: guid(2),
                kind: "Clash",
                title: format!("{} {} / {} {}", a.category, a.id, b.category, b.id),
                description: format!(
                    "{} intersects {}. Largest closed-solid intersection: {:.1} mm3.",
                    describe(a),
                    describe(b),
                    h.volume_mm3,
                ),
                camera: Camera::at(add(h.at, mul(direction, distance)), h.at, LENS, 1000, 750),
                selected: selection
                    .into_iter()
                    .map(|e| Reference {
                        ifc: crate::ifc::compress(e.guid.as_u128()),
                        host: e.link.is_none(),
                        source: e.path.clone().zip(e.link),
                    })
                    .collect(),
                hidden: Vec::new(),
                snapshot: None,
            }
        })
        .collect();
    let bytes = archive(version, &topics, &crate::ifc::utc(now));
    crate::export::write_file(std::path::Path::new(&path), &bytes).map_err(|e| bad(c, e))?;
    Ok(json!({"path": path, "topics": topics.len(), "report": report}))
}

#[cfg(test)]
mod seam_tests {
    use super::*;

    /// Two faces of the same tetrahedron divide AB at different stations. No triangle
    /// on the first face shares a whole AB edge with a triangle on the second.
    fn split(along: P3) -> Vec<[P3; 3]> {
        let a = [12345.67891, -151.11, 43094.22];
        let b = add(a, along);
        let c = add(a, [75.0, 210.0, 10.0]);
        let d = add(a, [-39.0, 12.0, 240.0]);
        let at = |k| add(a, mul(along, k));
        let (p, q, r) = (at(0.21), at(0.375), at(0.88));
        vec![[a, p, c], [p, r, c], [r, b, c], [a, d, q], [q, d, b], [a, c, d], [b, d, c]]
    }

    fn seals(tris: &[[P3; 3]]) -> bool {
        closed(tris, [0.0; 3], &mut csg::Meter::default()).unwrap()
    }

    #[test]
    fn oppositely_traversed_subdivisions_close_even_on_an_oblique_edge() {
        for v in [[1000.0, 0.0, 0.0], [0.0, 0.0, -250.0], [-312.31414, 803.6003, 220.19001]] {
            let mut t = split(v);
            assert!(seals(&t));
            t.reverse();
            for face in &mut t {
                face.swap(0, 2);
            }
            assert!(seals(&t));
            assert!(closed(&t, [0.0; 3], &mut csg::Meter::poor(0)).is_err());
        }
    }

    #[test]
    fn open_faces_reversed_winding_and_a_real_gap_still_fail() {
        let t = split([1000.0, 0.0, 0.0]);
        assert!(!seals(&[]));
        assert!(!seals(&[[[0.0; 3]; 3]]));
        assert!(!seals(&t[1..]));
        let mut reversed = t.clone();
        reversed[1].swap(0, 1);
        assert!(!seals(&reversed));
        let mut gap = t;
        // The two edges still meet each other, but no longer lie on AB.
        gap[0][1][1] += 0.01;
        gap[1][0][1] += 0.01;
        assert!(!seals(&gap));
    }
}
