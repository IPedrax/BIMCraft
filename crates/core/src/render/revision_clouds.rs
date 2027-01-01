//! Revision marks drawn from the model geometry a view shows of its elements.

use std::collections::{BTreeMap, BTreeSet, HashSet};

use super::{Crop, Drawing, PAPER, Part, Prim, Rgb, View, clip, clip_ring};
use crate::curves::Curve;
use crate::geom::{self, P2};
use crate::graphics::Look;
use crate::ids::{Guid, Id};
use crate::model::{Element, Model};
use crate::pen::Pen;
use crate::revisions::{Revision, Show};
use crate::view3d::{Camera, P3};
use crate::{font, sheet};

pub(crate) type Rect = (P2, P2);
pub(crate) type Bounds = BTreeMap<Id, Rect>;

fn point((x, y): (f32, f32)) -> P2 {
    P2(f64::from(x), f64::from(y))
}

fn px(P2(x, y): P2) -> (f32, f32) {
    (x as f32, y as f32)
}

fn merge((a, b): Rect, (c, d): Rect) -> Rect {
    (P2(a.0.min(c.0), a.1.min(c.1)), P2(b.0.max(d.0), b.1.max(d.1)))
}

fn include(bounds: &mut Bounds, id: Id, rect: Rect) {
    bounds.entry(id).and_modify(|b| *b = merge(*b, rect)).or_insert(rect);
}

fn round(points: impl IntoIterator<Item = P2>) -> Option<Rect> {
    let mut points = points.into_iter().filter(|p| p.0.is_finite() && p.1.is_finite());
    let p = points.next()?;
    Some(points.fold((p, p), |rect, q| merge(rect, (q, q))))
}

fn intersect((a, b): Rect, (c, d): Rect) -> Option<Rect> {
    let (lo, hi) = (P2(a.0.max(c.0), a.1.max(c.1)), P2(b.0.min(d.0), b.1.min(d.1)));
    (lo.0 < hi.0 && lo.1 < hi.1).then_some((lo, hi))
}

pub(crate) fn frame(view: View) -> Rect {
    (P2(0.0, 0.0), P2(f64::from(view.width), f64::from(view.height)))
}

/// The model crop in drawing coordinates. A detail of a section has its own origin at the start of its line.
pub(super) fn crop(m: &Model, key: Guid, view: View) -> Option<Rect> {
    if m.plan_level(key).is_some() {
        return round(Crop::of(m, key)?.corners().map(|p| point(view.px(p))));
    }
    let v = m.section_geometry(key)?;
    let [bottom, top] = v.crop?;
    round([P2(0.0, top), P2(v.start.dist(v.end), bottom)].map(|p| point(view.px(p))))
}

/// Measure the visible line or fill itself. In particular a diagonal line's box can reach into a crop that it misses.
fn prim_bounds(prim: &Prim, crop: Option<Rect>) -> Option<Rect> {
    if crop.is_none() {
        return match prim {
            Prim::Line { pts, .. } => round(pts.iter().copied().map(point)),
            Prim::Fill { rings, .. } => round(rings.iter().flatten().copied().map(point)),
            Prim::Image { .. } => round(prim.points().into_iter().map(point)),
            Prim::Text { .. } => None,
        };
    }
    let (lo, hi) = crop?;
    match prim {
        Prim::Line { pts, closed, .. } => {
            let ends = closed.then(|| pts.last().zip(pts.first())).flatten();
            let edges = pts.iter().zip(pts.iter().skip(1)).chain(ends);
            round(edges.filter_map(|(&a, &b)| clip(point(a), point(b), lo, hi)).flat_map(|(a, b)| [a, b]))
        }
        Prim::Fill { rings, .. } => round(rings.iter().map(|r| clip_ring(r, px(lo), px(hi))).filter(|r| r.len() >= 3).flatten().map(point)),
        Prim::Image { .. } => round(clip_ring(&prim.points(), px(lo), px(hi)).into_iter().map(point)),
        Prim::Text { .. } => None,
    }
}

/// Model-owned vector geometry, including the lines and filled gap of a plan's cut opening.
pub(crate) fn drawn(bounds: &mut Bounds, drawing: &Drawing, crop: Option<Rect>, takes: impl Fn(Id) -> bool) {
    for ((prim, owner), part) in drawing.prims.iter().zip(&drawing.owners).zip(&drawing.parts) {
        if let Some(id) = owner.filter(|id| takes(*id))
            && *part != Part::Text
            && let Some(rect) = prim_bounds(prim, crop)
        {
            include(bounds, id, rect);
        }
    }
}

/// Visible model owners of a section picture, optionally a part of a larger frame. Use the same pixels as picking.
pub(super) fn pictured(bounds: &mut Bounds, image: &super::Image, ids: &HashSet<Id>, (origin, scale): (P2, P2), crop: Option<Rect>) {
    for (id, (lo, hi)) in image.visible_bounds(ids) {
        let at = |p: P2| origin + P2(p.0 * scale.0, p.1 * scale.1);
        let rect = (at(lo), at(hi));
        if let Some(rect) = crop.map_or(Some(rect), |c| intersect(rect, c)) {
            include(bounds, id, rect);
        }
    }
}

/// Measure the requested owners only. Keep the whole scene for joins and occlusion.
pub(crate) fn element_cloud_hosts(m: &Model, key: Guid, view: View, ids: &HashSet<Id>) -> BTreeSet<Id> {
    let up = is_ceiling(m, key);
    let crop = crop(m, key, view);
    let frame = frame(view);
    let Some(window) = crop.map_or(Some(frame), |c| intersect(frame, c)) else { return BTreeSet::new() };
    let mut bounds = Bounds::new();
    if m.plan_level(key).is_some() {
        let n = sheet::DENSITY / view.scale;
        let near = super::near_box(&view);
        let mut shapes = super::PlanShapes::new(m, &view);
        let raw = super::plan_raw_with_shapes(m, key, view, up, 1.0, n, true, near, None, near, &mut shapes, None, true);
        drawn(&mut bounds, &raw.d, Some(window), |id| ids.contains(&id));
    } else if let Some(Element::View3D(v)) = m.elements.get(key) {
        return sheet::element_cloud_hosts_3d(m, key, v, view, ids);
    } else if m.section_geometry(key).is_some() {
        let work = super::SectionWork::new_for_view(m, key);
        let n = sheet::DENSITY / view.scale;
        let d = super::section_base(m, &work, key, view, 1.0, n);
        drawn(&mut bounds, &d, Some(window), |id| ids.contains(&id));
        // Sheet views can be wider than one render. Read each tile's visibility without making a full-sized picture.
        if let Some(parts) = super::picture_parts(view) {
            for part in parts {
                let Some(image) = super::section_picture_of_in(m, &work, key, view, part.view, &[]) else { continue };
                let origin = P2(f64::from(part.at.0) - f64::from(part.from.0), f64::from(part.at.1) - f64::from(part.from.1));
                pictured(&mut bounds, &image, ids, (origin, P2(1.0, 1.0)), Some(window));
            }
        } else if let Some(image) = super::section_picture_of_in(m, &work, key, view, view, &[]) {
            pictured(&mut bounds, &image, ids, (P2(0.0, 0.0), P2(1.0, 1.0)), Some(window));
        }
    }
    bounds.into_keys().collect()
}

pub(crate) fn targets(m: &Model, key: Guid) -> HashSet<Id> {
    if !m.has_element_clouds() {
        return HashSet::new();
    }
    let look = Look::of(m, key);
    m.element_clouds_in(key).map(|(id, _, _)| id).filter(|id| look.shows(*id)).collect()
}

/// The portion of a revision region inside a model section box.
pub fn clip_revision_region([mut lo, mut hi]: [P3; 2], section: Option<(P3, P3)>) -> Option<[P3; 2]> {
    if let Some((min, max)) = section {
        for axis in 0..3 {
            lo[axis] = lo[axis].max(min[axis]);
            hi[axis] = hi[axis].min(max[axis]);
        }
    }
    (0..3).all(|axis| lo[axis] < hi[axis]).then_some([lo, hi])
}

pub(crate) fn region_corners([lo, hi]: [P3; 2]) -> [P3; 8] {
    std::array::from_fn(|corner| std::array::from_fn(|axis| if corner & (1 << axis) == 0 { lo[axis] } else { hi[axis] }))
}

fn footprint([a, b]: [P3; 2]) -> [P2; 4] {
    [P2(a[0], a[1]), P2(b[0], a[1]), P2(b[0], b[1]), P2(a[0], b[1])]
}

enum Projection {
    Plan { min: f64, max: f64, section: Option<(P3, P3)>, crop: Option<Crop> },
    Vertical { start: P2, right: P2, forward: P2, near: f64, far: f64 },
}

impl Projection {
    fn of(m: &Model, key: Guid, up: bool) -> Option<Self> {
        if let Some(level) = m.plan_level(key) {
            let range = super::plan_range_of(m, key, m.guid(level), up);
            let min = if up { range.cut } else { range.depth };
            let section = if up { None } else { m.plan_box(key) };
            let crop = Crop::of(m, key);
            return Some(Self::Plan { min, max: range.top, section, crop });
        }
        let section = m.section_geometry(key)?;
        Some(Self::Vertical {
            start: section.start,
            right: (section.end - section.start).unit(),
            forward: section.looking(),
            near: section.near.unwrap_or(0.0),
            far: section.depth.unwrap_or(f64::INFINITY),
        })
    }

    fn ring(&self, region: [P3; 2]) -> Option<Vec<P2>> {
        match *self {
            Self::Plan { min, max, section, crop } => {
                let region = clip_revision_region(region, section)?;
                if region[0][2] >= max || region[1][2] <= min {
                    return None;
                }
                let corners = footprint(region);
                match crop {
                    None => Some(corners.to_vec()),
                    Some(crop) => {
                        let framed = corners.map(|p| px(crop.framed(p)));
                        Some(clip_ring(&framed, px(crop.lo), px(crop.hi)).into_iter().map(|p| crop.out_of_frame(point(p))).collect())
                    }
                }
            }
            Self::Vertical { start, right, forward, near, far } => {
                // Clip the footprint in the section's own coordinates before measuring its projected width.
                let outline = footprint(region).map(|p| {
                    let p = p - start;
                    px(P2(p.dot(right), p.dot(forward)))
                });
                let window = (P2(f64::NEG_INFINITY, near), P2(f64::INFINITY, far));
                let (lo, hi) = clipped_bounds(&outline, window)?;
                let (bottom, top) = (region[0][2], region[1][2]);
                (lo.0 < hi.0).then(|| vec![P2(lo.0, bottom), P2(hi.0, bottom), P2(hi.0, top), P2(lo.0, top)])
            }
        }
    }
}

fn clipped_bounds(ring: &[(f32, f32)], (lo, hi): Rect) -> Option<Rect> {
    let clipped = clip_ring(ring, px(lo), px(hi));
    let points: Vec<_> = clipped.into_iter().map(point).collect();
    // A long edge clipped in f32 can overshoot the viewport by a fraction of a pixel.
    if geom::area(&points).abs() == 0.0 {
        return None;
    }
    intersect(round(points)?, (lo, hi))
}

fn projected_bounds(projection: &Projection, region: [P3; 2], view: View, window: Rect) -> Option<Rect> {
    let ring: Vec<_> = projection.ring(region)?.into_iter().map(|p| view.px(p)).collect();
    clipped_bounds(&ring, window)
}

fn region_3d(region: [P3; 2], view: View, cam: &Camera, section: Option<(P3, P3)>, window: Rect) -> Option<Rect> {
    let corners = region_corners(clip_revision_region(region, section)?);
    let projected_at = cam.projected();
    let mut projected = Vec::new();
    let scale = P2(f64::from(view.width) / f64::from(cam.width.max(1)), f64::from(view.height) / f64::from(cam.height.max(1)));
    // A clip may leave no original corner in sight. Include the crossings of the twelve edges and the near plane.
    for (i, &p) in corners.iter().enumerate() {
        for axis in (0..3).filter(|axis| i & (1 << axis) == 0) {
            let q = corners[i | (1 << axis)];
            if let Some(edge) = cam.in_front(p, q) {
                projected.extend(edge.map(|p| {
                    let (x, y, _) = projected_at(p);
                    P2(x * scale.0, y * scale.1)
                }));
            }
        }
    }
    projected.retain(|p| p.0.is_finite() && p.1.is_finite());
    let hull: Vec<_> = geom::hull(projected).into_iter().map(px).collect();
    clipped_bounds(&hull, window)
}

pub(crate) fn is_ceiling(m: &Model, key: Guid) -> bool {
    matches!(m.elements.get(m.plan_source(key)), Some(Element::PlanView(v)) if v.ceiling)
}

/// Free revision regions that meet the view, before filtering by revision system and scope.
pub fn visible_revision_regions(m: &Model, key: Guid, view: View) -> BTreeSet<Id> {
    let up = is_ceiling(m, key);
    let frame = frame(view);
    let Some(window) = crop(m, key, view).map_or(Some(frame), |c| intersect(frame, c)) else { return BTreeSet::new() };
    if let Some(Element::View3D(v)) = m.elements.get(key) {
        let look = Look::of(m, key);
        let cam = sheet::revision_view_camera(m, key, v, view.scale, &look);
        return m
            .project_clouds()
            .filter_map(|(id, mark)| region_3d(mark.region?, view, &cam, look.section_box(), window).map(|_| id))
            .collect();
    }
    let Some(projection) = Projection::of(m, key, up) else { return BTreeSet::new() };
    m.project_clouds().filter_map(|(id, mark)| projected_bounds(&projection, mark.region?, view, window).map(|_| id)).collect()
}

/// In an uncropped plan each active region that meets the view range expands the
/// frame to include itself (see `fit_points`). No model extents need to be measured.
/// Inactive systems and fixed frames still need the actual paper bounds.
pub(crate) fn regions_framing_view(m: &Model, key: Guid) -> Option<BTreeSet<Id>> {
    if !matches!(m.elements.get(key), Some(Element::Level(_) | Element::PlanView(_))) || Crop::of(m, key).is_some() {
        return None;
    }
    let projection = Projection::of(m, key, is_ceiling(m, key))?;
    Some(m.project_clouds_in(key).filter_map(|(id, c, ..)| projection.ring(c.region?).map(|_| id)).collect())
}

/// Model points of visible free revision regions in an automatically framed 2D view.
pub(super) fn fit_points(m: &Model, key: Guid, up: bool) -> Vec<P2> {
    if !m.has_element_clouds() || Crop::of(m, key).is_some() || m.section_geometry(key).is_some_and(|s| s.crop.is_some()) {
        return Vec::new();
    }
    let Some(projection) = Projection::of(m, key, up) else { return Vec::new() };
    m.project_clouds_in(key).filter_map(|(_, cloud, ..)| projection.ring(cloud.region?)).flatten().collect()
}

/// Expand current view framing for free clouds independently of the model geometry's cached bounds.
pub(crate) fn fit_around(m: &Model, key: Guid, angle: f64, bare: Option<[P2; 2]>) -> Option<[P2; 2]> {
    let extra = fit_points(m, key, is_ceiling(m, key)).into_iter().map(|p| super::turn(p, angle));
    round(bare.into_iter().flatten().chain(extra)).map(|(lo, hi)| [lo, hi])
}

/// The model corners of current free revision regions for an automatically framed 3D view.
pub fn revision_points_3d(m: &Model, key: Guid, section: Option<(P3, P3)>) -> Vec<P3> {
    m.project_clouds_in(key).filter_map(|(_, mark, ..)| clip_revision_region(mark.region?, section)).flat_map(region_corners).collect()
}

/// Clouds over a 3D canvas. Linked geometry comes from the same visible pixels as picking.
pub fn element_cloud_overlay(
    m: &Model,
    key: Guid,
    view: View,
    bounds: &BTreeMap<Id, (P2, P2)>,
    cam: &Camera,
    section: Option<(P3, P3)>,
) -> Drawing {
    let mut d = Drawing::new(view);
    d.k = super::annotation(m, key, view);
    d.weights = m.line_weights().at(crate::graphics::scale_of(m, key));
    append_3d(&mut d, m, key, bounds, cam, section);
    d
}

pub(crate) fn append_3d(d: &mut Drawing, m: &Model, key: Guid, bounds: &Bounds, cam: &Camera, section: Option<(P3, P3)>) {
    let view = d.view;
    let window = frame(view);
    append(d, m, key, bounds, Some(window), |region, _| region_3d(region, view, cam, section, window));
}

pub(super) fn append_2d(d: &mut Drawing, m: &Model, key: Guid, bounds: &Bounds, crop: Option<Rect>, up: bool) {
    let view = d.view;
    let projection = Projection::of(m, key, up);
    append(d, m, key, bounds, crop, |region, window| projected_bounds(projection.as_ref()?, region, view, window));
}

/// Marks with identical host sets can share an outline. Every mark has its own tag and pick owner.
#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum Anchor {
    Hosts(Vec<Guid>),
    Free(Id),
}

type Mark<'a> = (Id, &'a Revision, Show);

fn append(d: &mut Drawing, m: &Model, key: Guid, bounds: &Bounds, crop: Option<Rect>, project: impl Fn([P3; 2], Rect) -> Option<Rect>) {
    if d.k <= 0.0 || !d.k.is_finite() {
        return;
    }
    let frame = frame(d.view);
    let Some(window @ (lo, hi)) = crop.map_or(Some(frame), |c| intersect(c, frame)) else { return };
    let mut marks = BTreeMap::<Anchor, (Rect, Vec<Mark<'_>>)>::new();
    let visible = |(a, b): Rect| a.0 <= hi.0 && b.0 >= lo.0 && a.1 <= hi.1 && b.1 >= lo.1;
    let mut visible_ids = BTreeSet::new();
    for (id, cloud, revision, show) in m.project_clouds_in(key) {
        let (anchor, rect) = if let Some(region) = cloud.region {
            (Anchor::Free(id), project(region, window))
        } else {
            let mut hosts = cloud.hosts.clone();
            hosts.sort_unstable();
            let rect = hosts.iter().filter_map(|g| bounds.get(&m.elements.id(*g)?).copied()).filter(|r| visible(*r)).reduce(merge);
            (Anchor::Hosts(hosts), rect)
        };
        if let Some(rect) = rect {
            marks.entry(anchor).or_insert_with(|| (rect, Vec::new())).1.push((id, revision, show));
            visible_ids.insert(id);
        }
    }
    if marks.is_empty() {
        return;
    }
    let numbers = m.element_cloud_numbers(key, |id| visible_ids.contains(&id));
    let unit = sheet::DENSITY * f64::from(d.k);
    let requested_arc = m.cloud_arc * unit;
    let style = crate::graphics::graphics_of(m, key).and_then(|g| g.resolved(m).categories.get(crate::revisions::CLOUD).cloned());
    let [red, green, blue] = style.as_ref().and_then(|s| s.projection.color).unwrap_or([189, 40, 49]);
    let ink = Rgb(red, green, blue);
    let pen = style.and_then(|s| s.projection.weight).unwrap_or(Pen::PROJECTION);
    let width = (d.weights.mm(pen, true) * unit) as f32;
    let part = d.part;
    let owner = d.owner;
    d.part(Part::Revision);
    let pad = 2.0 * unit;
    // The usual paper arc may be larger than a window in plan. Keep at least five scallops along its long side.
    let arc_of = |a: P2, b: P2| requested_arc.min(((b.0 - a.0).max(b.1 - a.1) + 2.0 * pad) / 5.0);
    for ((a, b), revisions) in marks.values() {
        let (a, b) = (*a, *b);
        let Some((id, _, _)) = revisions.iter().find(|(_, _, show)| *show == Show::CloudAndTag) else { continue };
        // Construct the native scallops in y-up coordinates, then turn them back to drawing pixels.
        let ring = vec![P2(a.0 - pad, -a.1 + pad), P2(b.0 + pad, -a.1 + pad), P2(b.0 + pad, -b.1 - pad), P2(a.0 - pad, -b.1 - pad)];
        let curve = Curve::Poly { points: ring, arcs: Vec::new(), closed: true };
        let mut pts: Vec<_> = crate::lines::cloud(&curve, arc_of(a, b)).into_iter().map(|P2(x, y)| px(P2(x, -y))).collect();
        pts.pop();
        d.own(Some(*id));
        let line = Prim::Line { pts, width, color: ink, dash: None, closed: true };
        match crop {
            Some((lo, hi)) => {
                for piece in line.cropped(px(lo), px(hi)) {
                    d.push(piece);
                }
            }
            None => d.push(line),
        }
    }
    let height = 2.38125 * unit;
    let half_height = 4.7625 * unit;
    let gap = unit;
    for ((a, b), revisions) in marks.into_values() {
        let labels: Vec<_> = revisions
            .into_iter()
            .filter_map(|(id, r, _)| m.revision(r.guid).and_then(|(i, _)| numbers.get(i)).map(|n| (id, n)))
            .map(|(id, n)| (id, n, (f64::from(font::width(n, height as f32)) * 0.9 + unit).max(5.55625 * unit)))
            .collect();
        let total: f64 = labels.iter().map(|(_, _, half)| 2.0 * half + gap).sum::<f64>() - gap;
        let clearance = pad + 0.4 * arc_of(a, b) + gap;
        // The upper right corner keeps the tag clear of the host and lets the eye follow the frame.
        // Fall back to the left, then above, when the view edge would cut off the number.
        let (x, y) = if b.0 + clearance + total <= hi.0 - gap {
            (b.0 + clearance, a.1 - half_height * 1.5)
        } else if a.0 - clearance - total >= lo.0 + gap {
            (a.0 - clearance - total, a.1 - half_height * 1.5)
        } else {
            (b.0 - total, a.1 - clearance - 2.0 * half_height)
        };
        let mut x = x.max(lo.0 + gap).min((hi.0 - total - gap).max(lo.0 + gap));
        let top = y.min(hi.1 - 2.0 * half_height - gap).max(lo.1 + gap);
        for (id, number, half) in labels {
            d.own(Some(id));
            let mid = x + half;
            let bottom = top + 2.0 * half_height;
            let ring = vec![px(P2(mid, top)), px(P2(mid + half, bottom)), px(P2(mid - half, bottom))];
            d.push(Prim::Fill { rings: vec![ring.clone()], color: PAPER });
            d.push(Prim::Line { pts: ring, width, color: ink, dash: None, closed: true });
            let start = d.parts.len();
            d.text(number, px(P2(mid, top + 1.38 * half_height)), height as f32, ink);
            d.parts[start..].fill(Part::Revision);
            x += 2.0 * half + gap;
        }
    }
    d.part(part);
    d.own(owner);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::Session;
    use crate::render;
    use serde_json::json;

    fn red_lines(d: &Drawing) -> impl Iterator<Item = &[(f32, f32)]> {
        d.prims.iter().zip(&d.parts).filter_map(|(p, part)| match p {
            Prim::Line { pts, color: Rgb(189, 40, 49), closed: true, .. } if *part == Part::Revision => Some(pts.as_slice()),
            _ => None,
        })
    }

    #[test]
    fn element_clouds_render_the_same_window_in_plan_section_elevation_3d_and_sheet() {
        let mut s = Session::new();
        s.script(
            r#"wall {"points":[[0,0],[6000,0]]}
            window {"at":[2700,0]}
            section {"name":"Across window","start":[2700,-1000],"end":[2700,1000]}
            elevation {"facing":"south","name":"South elevation"}
            sheet {"number":"A1","name":"Revised window","title_block":"none"}
            place {"sheet":"A1","view":"Level 1","at":[105,220],"scale":50}
            place {"sheet":"A1","view":"Across window","at":[105,85],"scale":50}
            place {"sheet":"A1","view":"South elevation","at":[315,220],"scale":50}
            place {"sheet":"A1","view":"{3D}","at":[315,85],"scale":50}
            place {"sheet":"A1","view":"Revision Schedule","at":[210,25]}"#,
        )
        .unwrap();
        let window = *s.model.elements.iter().find(|(_, e)| matches!(e, Element::Window(_))).unwrap().0;
        let sheet = s.model.sheet_numbered("A1").unwrap();
        let plan = s.model.view_named("Level 1").unwrap();
        let section = s.model.view_named("Across window").unwrap();
        let elevation = s.model.view_named("South elevation").unwrap();
        let three = s.model.default_3d().unwrap();
        let views = [plan, section, elevation, three];
        let one = s.execute("revision", &json!({"description":"Window geometry"})).unwrap()["id"].as_u64().unwrap();
        s.execute("element_revision", &json!({"revision":one, "id":window, "views":views})).unwrap();
        let two = s.execute("revision", &json!({"description":"Window finish"})).unwrap()["id"].as_u64().unwrap();
        s.execute("element_revision", &json!({"revision":two, "id":window, "views":[plan], "show":"tag"})).unwrap();
        s.execute("revision_settings", &json!({"by_sheet":true})).unwrap();

        if let Some(dir) = std::env::var_os("BIMCRAFT_ELEMENT_CLOUD_DUMP") {
            let dir = std::path::PathBuf::from(dir);
            std::fs::create_dir_all(&dir).unwrap();
            for (file, id) in [("plan", plan), ("section", section), ("elevation", elevation), ("3d", three), ("sheet", sheet)] {
                let path = dir.join(format!("{file}.png"));
                s.execute("render", &json!({"view":id, "path":path, "width":1000, "height":700})).unwrap();
            }
            s.execute(
                "export",
                &json!({"view":sheet, "path":dir.join("sheet.pdf"), "format":"pdf", "overwrite":true, "pdf":{"vector_projected_edges":true}}),
            )
            .unwrap();
        }

        assert_eq!(s.model.revisions_on(sheet).len(), 2);
        for id in views {
            let frame = sheet::framing(&s.model, id, 50.0).unwrap();
            assert!(
                element_cloud_hosts(&s.model, s.model.guid(id), frame, &HashSet::from([window])).contains(&window),
                "host is visible in {id}"
            );
            let drawing = sheet::draw_view(&s.model, id, 50.0).unwrap();
            let outline = red_lines(&drawing).find(|p| p.len() > 10).expect("a native scalloped outline");
            let (lo, hi) = round(outline.iter().copied().map(point)).unwrap();
            assert!(hi.0 - lo.0 < 260.0, "the outline encloses a window and its clearance in {id}: {lo:?} to {hi:?}");
            assert_eq!(red_lines(&drawing).filter(|p| p.len() > 10).count(), 1);
            assert_eq!(red_lines(&drawing).filter(|p| p.len() == 3).count(), if id == plan { 2 } else { 1 });
        }
        let sheet_drawing = sheet::draw(&s.model, sheet).unwrap();
        assert_eq!(red_lines(&sheet_drawing).filter(|p| p.len() > 10).count(), 4);
        assert_eq!(red_lines(&sheet_drawing).filter(|p| p.len() == 3).count(), 5);

        // Moving the crop clear of the host removes its annotations, including the tag-only revision.
        s.execute("crop", &json!({"view":plan, "region":[[4000,-1000],[6000,1000]]})).unwrap();
        let view = render::plan_fit(&s.model, plan, 600, 400, false);
        assert_eq!(red_lines(&render::draw(&s.model, plan, view)).count(), 0);
        assert_eq!(s.model.revisions_on(sheet).len(), 1);
    }

    fn revision_parts(d: &Drawing, id: Id) -> Vec<&Prim> {
        d.prims
            .iter()
            .zip(&d.owners)
            .zip(&d.parts)
            .filter_map(|((p, owner), part)| (*owner == Some(id) && *part == Part::Revision).then_some(p))
            .collect()
    }

    #[test]
    fn free_regions_fit_orthographic_views_and_respect_their_depth_and_crops() {
        let mut s = Session::new();
        s.script(
            r#"wall {"points":[[0,0],[3000,0]]}
            graphics {"view":"{3D}","hide":["level"]}
            section {"name":"Across region","start":[-1000,-1000],"end":[7000,-1000],"near":1000,"depth":2000}
            section {"name":"Short section","start":[-1000,-1000],"end":[7000,-1000],"depth":500}
            elevation {"facing":"south","name":"South elevation"}
            sheet {"number":"A1","title_block":"none"}
            place {"sheet":"A1","view":"Level 1","at":[105,140],"scale":50}"#,
        )
        .unwrap();
        let added = |s: &mut Session, command, p| s.execute(command, &p).unwrap()["id"].as_u64().unwrap();
        let plan = s.model.view_named("Level 1").unwrap();
        let elevation = s.model.view_named("South elevation").unwrap();
        let section = s.model.view_named("Across region").unwrap();
        let short = s.model.view_named("Short section").unwrap();
        let three = s.model.default_3d().unwrap();
        let sheet_id = s.model.sheet_numbered("A1").unwrap();
        s.execute("modify", &json!({"id":plan,"view_range":{"top":3000}})).unwrap();

        let revision = added(&mut s, "revision", json!({"description":"Clearance"}));
        let cloud = added(&mut s, "revision_cloud", json!({"revision":revision,"region":[[4200,200,600],[5200,700,1400]]}));
        let high = added(&mut s, "revision_cloud", json!({"revision":revision,"region":[[4200,200,4000],[5200,700,4500]]}));
        for id in [plan, section, elevation, three] {
            let frame = sheet::framing(&s.model, id, 50.0).unwrap();
            let visible = visible_revision_regions(&s.model, s.model.guid(id), frame);
            assert!(visible.contains(&cloud), "expected region in view {id}");
            if id == plan {
                assert!(!visible.contains(&high));
            }
            let drawing = sheet::draw_view(&s.model, id, 50.0).unwrap();
            let parts = revision_parts(&drawing, cloud);
            assert!(parts.iter().any(|p| matches!(p, Prim::Line { closed: true, pts, .. } if pts.len() > 10)), "view {id}");
            assert!(parts.iter().any(|p| matches!(p, Prim::Fill { rings, .. } if rings[0].len() == 3)), "view {id}");
        }
        let frame = sheet::framing(&s.model, short, 50.0).unwrap();
        assert!(!visible_revision_regions(&s.model, s.model.guid(short), frame).contains(&cloud));
        assert_eq!(s.model.revisions_on(sheet_id).len(), 1);
        let paper = sheet::draw_on_screen(&s.model, sheet_id, &mut sheet::Busy::default()).unwrap();
        let cloud_parts = revision_parts(&paper, cloud);
        let outline = cloud_parts.iter().find_map(|p| match p {
            Prim::Line { closed: true, pts, .. } if pts.len() > 10 => Some(pts[0]),
            _ => None,
        });
        let tag = cloud_parts.iter().find_map(|p| match p {
            Prim::Fill { rings, .. } if rings[0].len() == 3 => {
                Some(px(geom::centroid(&rings[0].iter().copied().map(point).collect::<Vec<_>>())))
            }
            _ => None,
        });
        for at in [outline.unwrap(), tag.unwrap()] {
            assert_eq!(paper.pick_all_kept(at, 2.0).first(), Some(&cloud));
        }

        s.execute("crop", &json!({"view":plan,"region":[[-100,-100],[3000,1000]]})).unwrap();
        let frame = sheet::framing(&s.model, plan, 50.0).unwrap();
        assert!(!visible_revision_regions(&s.model, s.model.guid(plan), frame).contains(&cloud));
        assert!(s.model.revisions_on(sheet_id).is_empty());

        s.execute("section_box", &json!({"view":three,"min":[0,-500,0],"max":[3000,1000,3000]})).unwrap();
        let frame = sheet::framing(&s.model, three, 50.0).unwrap();
        assert!(!visible_revision_regions(&s.model, s.model.guid(three), frame).contains(&cloud));
        assert!(revision_parts(&sheet::draw_view(&s.model, three, 50.0).unwrap(), cloud).is_empty());
    }

    #[test]
    fn switching_revision_systems_refreshes_the_frame_and_its_visible_regions() {
        let mut s = Session::new();
        s.script(
            r#"wall {"points":[[0,0],[3000,0]]}
            sheet {"number":"A1","title_block":"none"}
            place {"sheet":"A1","view":"Level 1","at":[105,140],"scale":50}
            revision_system {"name":"Alternate"}"#,
        )
        .unwrap();
        let reply = s.execute("revision", &json!({"description":"Clearance","system":"Alternate"})).unwrap();
        let revision = reply["id"].as_u64().unwrap();
        let cloud = s.execute("revision_cloud", &json!({"revision":revision,"region":[[20000,200,600],[21000,700,1400]]})).unwrap()["id"]
            .as_u64()
            .unwrap();
        let revision = s.model.revision_named(&revision.to_string()).unwrap();
        let plan = s.model.view_named("Level 1").unwrap();
        let sheet_id = s.model.guid(s.model.sheet_numbered("A1").unwrap());
        let before = sheet::framing(&s.model, plan, 50.0).unwrap();
        assert!(!s.model.why_on_sheet(revision, sheet_id).cloud, "the current frame excludes the distant inactive region");

        let mut alternate = (*s.model).clone();
        alternate.revision_system = "Alternate".to_string();
        let after = sheet::framing(&alternate, plan, 50.0).unwrap();
        assert!(after.width > before.width);
        assert!(alternate.why_on_sheet(revision, sheet_id).cloud);
        assert!(visible_revision_regions(&alternate, alternate.guid(plan), after).contains(&cloud));
    }

    #[test]
    fn linked_regions_union_visible_hosts_and_share_one_outline_with_separate_pick_owners() {
        let mut s = Session::new();
        let added = |s: &mut Session, command, p| s.execute(command, &p).unwrap()["id"].as_u64().unwrap();
        let left = s.execute("wall", &json!({"points":[[0,0],[1000,0]]})).unwrap()["ids"][0].as_u64().unwrap();
        let right = s.execute("wall", &json!({"points":[[3000,0],[4000,0]]})).unwrap()["ids"][0].as_u64().unwrap();
        let plan = s.model.view_named("Level 1").unwrap();
        let first = added(&mut s, "revision", json!({"description":"First"}));
        let second = added(&mut s, "revision", json!({"description":"Second"}));
        let one = added(&mut s, "revision_cloud", json!({"revision":first,"hosts":[left,right]}));
        let two = added(&mut s, "revision_cloud", json!({"revision":second,"hosts":[right,left]}));

        let frame = sheet::framing(&s.model, plan, 50.0).unwrap();
        let drawing = sheet::draw_view(&s.model, plan, 50.0).unwrap();
        let lines: Vec<_> = red_lines(&drawing).filter(|p| p.len() > 10).collect();
        assert_eq!(lines.len(), 1);
        let (lo, hi) = round(lines[0].iter().copied().map(point)).unwrap();
        assert!(hi.0 - lo.0 > 4000.0 * frame.scale);
        for id in [one, two] {
            assert!(revision_parts(&drawing, id).iter().any(|p| matches!(p, Prim::Fill { rings, .. } if rings[0].len() == 3)));
        }
        assert!(revision_parts(&drawing, left).is_empty());
        assert!(revision_parts(&drawing, right).is_empty());
    }

    #[test]
    fn a_region_touching_the_plan_range_without_entering_it_is_excluded() {
        let cuboid = [[0.0, 0.0, 0.0], [100.0, 100.0, 3000.0]];
        let plan = |min, max| Projection::Plan { min, max, section: None, crop: None };
        assert!(plan(0.0, 3000.0).ring(cuboid).is_some());
        assert!(plan(3000.0, 6000.0).ring(cuboid).is_none());
        assert!(plan(-3000.0, 0.0).ring(cuboid).is_none());
        assert!(plan(1200.0, 1200.0).ring(cuboid).is_some());
    }

    #[test]
    fn a_perspective_region_is_clipped_to_the_camera_near_plane_and_the_viewport() {
        let cam = Camera::at([0.0, -1000.0, 0.0], [0.0; 3], 35.0, 500, 300);
        let view = View { width: cam.width, height: cam.height, scale: cam.scale, cx: 0.0, cy: 0.0, angle: 0.0 };
        let window = frame(view);
        let across_eye = [[-100.0, -1100.0, -100.0], [100.0, -900.0, 100.0]];
        assert_eq!(region_3d(across_eye, view, &cam, None, window), Some(window));
        let behind = [[-100.0, -1200.0, -100.0], [100.0, -1100.0, 100.0]];
        assert_eq!(region_3d(behind, view, &cam, None, window), None);
        let outside = [[2000.0, -100.0, 0.0], [2100.0, 100.0, 100.0]];
        assert_eq!(region_3d(outside, view, &cam, None, window), None);
    }

    #[test]
    fn a_projected_line_whose_box_touches_a_crop_is_visible_only_if_the_line_touches_it() {
        let line = Prim::Line { pts: vec![(0.0, 0.0), (20.0, 20.0)], width: 1.0, color: PAPER, dash: None, closed: false };
        assert!(prim_bounds(&line, Some((P2(0.0, 15.0), P2(5.0, 20.0)))).is_none());
        assert_eq!(prim_bounds(&line, Some((P2(3.0, 1.0), P2(7.0, 15.0)))), Some((P2(3.0, 3.0), P2(7.0, 7.0))));
    }
}
