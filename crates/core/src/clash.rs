//! Category-pair interference checks over the project's tessellated physical solids.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::categories::category;
use crate::csg;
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
    Some(Component { id, guid, category: e.category().to_string(), link, path })
}

/// Check a mesh's oriented edges at the cutting precision. An arbitrary imported open surface
/// has no volume. Primitive boxes and prisms are closed by construction.
fn closed(tris: &[[P3; 3]], origin: P3) -> bool {
    let mut edges = BTreeMap::new();
    for t in tris {
        let [a, b, c] = t.map(|p| sub(p, origin).map(|n| (n / EPS).round() as i64));
        if a == b || b == c || c == a {
            continue;
        }
        for (a, b) in [(a, b), (b, c), (c, a)] {
            let (key, sign) = if a < b { ((a, b), 1) } else { ((b, a), -1) };
            *edges.entry(key).or_insert(0) += sign;
        }
    }
    !edges.is_empty() && edges.values().all(|&balance| balance == 0)
}

fn volume(tris: &[[P3; 3]], origin: P3) -> f64 {
    tris.iter()
        .map(|t| {
            let [a, b, c] = t.map(|p| sub(p, origin));
            dot(a, cross(b, c)) / 6.0
        })
        .sum()
}

fn part(solid: &Solid) -> Result<Part, &'static str> {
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
    if is_mesh && !closed(&tris, bounds.lo) {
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
    let result = csg::intersect(&local(a), &local(b), meter)?;
    let v = volume(&result, [0.0; 3]);
    let bounds = Box3::of(&result).filter(|b| b.overlap(*b).is_some());
    Ok(bounds.filter(|_| v > EPS).map(|b| (Box3 { lo: add(b.lo, origin), hi: add(b.hi, origin) }, v)))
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
        m.elements.iter().filter_map(|(&id, e)| (a.contains(e.category()) || b.contains(e.category())).then_some(id)).collect();
    let mut shapes: BTreeMap<Id, Shape> = BTreeMap::new();
    let mut skipped = BTreeMap::new();
    let solids = solids_among_cancellable(m, Some(&among), &|| false).unwrap_or_default();
    for solid in &solids {
        let id = solid.owner();
        let Some(component) = component(&federation, id) else { continue };
        let part = match part(solid) {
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
