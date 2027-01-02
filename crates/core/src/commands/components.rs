//! Components over an area: the boundary of a selected area or a view, the grid laid over it, placing the components in
//! one undo step, and the library of `.bimf` families a plugin picks them from. Reads and edits the project through the
//! same `Session` as every command; the previews a library call renders live in a session of their own and touch no
//! project.

use super::*;
use crate::family::{DEFAULT_WALL, Family, OPTION_KEYS, Val};

/// The most positions one `component_grid` call lays out.
const MAX_GRID_POSITIONS: usize = 100_000;
/// The most components one `component_place` call places.
const MAX_PLACE_POSITIONS: usize = 5_000;
/// The most `.bimf` files one `component_library_list` call scans.
const MAX_LIBRARY_FILES: usize = 1_000;
/// The most library previews one `component_library_list` call renders; the rest keep `preview: null`.
const MAX_LIBRARY_PREVIEWS: usize = 200;
/// The width and height, in pixels, of a library preview.
const PREVIEW_SIDE: u32 = 128;

/// The fields of a `.bimf` file that [`Family`] reads besides its options ([`OPTION_KEYS`]).
const FAMILY_FILE_FIELDS: &[&str] = &[
    "adaptive",
    "category",
    "kind",
    "ifc",
    "parameters",
    "types",
    "planes",
    "lines",
    "forms",
    "dimensions",
    "symbols",
    "operation",
    "connectors",
    "nested",
    "nested_instances",
];

fn round6(x: f64) -> f64 {
    let r = (x * 1e6).round() / 1e6;
    if r == 0.0 { 0.0 } else { r }
}

fn round3(x: f64) -> f64 {
    let r = (x * 1e3).round() / 1e3;
    if r == 0.0 { 0.0 } else { r }
}

fn ring_json(ring: &[P2]) -> Value {
    Value::Array(ring.iter().map(|p| json!([p.0, p.1])).collect())
}

/// A ring made counter-clockwise (its area positive) and its holes clockwise, when it makes a region.
fn region_of(outer: Vec<P2>, holes: Vec<Vec<P2>>) -> Option<geom::Region> {
    if outer.len() < 3 {
        return None;
    }
    let mut outer = outer;
    if geom::area(&outer) < 0.0 {
        outer.reverse();
    }
    let holes = holes
        .into_iter()
        .filter(|h| h.len() >= 3)
        .map(|mut h| {
            if geom::area(&h) > 0.0 {
                h.reverse();
            }
            h
        })
        .collect();
    Some(geom::Region { outer, holes })
}

fn rect_region(lo: P2, hi: P2) -> Option<geom::Region> {
    if !(lo.0.is_finite() && lo.1.is_finite() && hi.0.is_finite() && hi.1.is_finite()) || hi.0 <= lo.0 || hi.1 <= lo.1 {
        return None;
    }
    region_of(vec![lo, P2(hi.0, lo.1), hi, P2(lo.0, hi.1)], Vec::new())
}

fn region_json(r: &geom::Region) -> Value {
    json!({
        "boundary": ring_json(&r.outer),
        "holes": r.holes.iter().map(|h| ring_json(h)).collect::<Vec<_>>(),
        "area_mm2": r.area().abs(),
    })
}

fn plan_box(m: &Model) -> Option<[P2; 2]> {
    let (lo, hi) = m.model_box()?;
    Some([P2(lo[0], lo[1]), P2(hi[0], hi[1])])
}

/// The region a view shows: a plan's crop (or the model's plan extents), a detail's region, a section's or elevation's
/// crop (or its extents), a 3D view's section box (or the model's plan extents).
fn view_region(c: &str, m: &Model, p: &Value) -> Result<geom::Region, String> {
    let name = string(c, p, "view")?.ok_or_else(|| bad(c, "`view` is required when `selection` is not given"))?;
    let box_region = |lo: [f64; 3], hi: [f64; 3]| rect_region(P2(lo[0], lo[1]), P2(hi[0], hi[1]));
    let three = if name.eq_ignore_ascii_case("{3D}") || name.eq_ignore_ascii_case("3D") {
        m.default_3d()
    } else {
        let id = view_param(c, m, p, false)?;
        match m.elements.get(id) {
            Some(Element::View3D(_)) => Some(id),
            Some(Element::Level(_) | Element::PlanView(_)) => {
                let [lo, hi] = m
                    .shown_crop(id)
                    .or_else(|| m.crop_of(id))
                    .or_else(|| plan_box(m))
                    .ok_or_else(|| bad(c, "the model has nothing to bound"))?;
                return rect_region(lo, hi).ok_or_else(|| bad(c, "the plan view's boundary is empty"));
            }
            Some(Element::DetailView(v)) => {
                let [lo, hi] = v.region;
                return rect_region(lo, hi).ok_or_else(|| bad(c, "the detail view's region is empty"));
            }
            Some(Element::Section(v) | Element::Elevation(v)) => {
                let [lo, hi] = render::crop_region(m, id).unwrap_or_else(|| {
                    let [bottom, top] = render::section_heights(m, id);
                    [P2(0.0, bottom), P2(v.start.dist(v.end), top)]
                });
                return rect_region(lo, hi).ok_or_else(|| bad(c, "the section's boundary is empty"));
            }
            _ => {
                return Err(bad(c, format!("`view` `{name}` has no planar boundary: name a plan, section, elevation, detail or 3D view")));
            }
        }
    };
    let bounds = three.and_then(|id| m.section_box(id)).or_else(|| m.model_box());
    let Some((lo, hi)) = bounds else {
        return Err(bad(c, "the model has nothing to bound"));
    };
    box_region(lo, hi).ok_or_else(|| bad(c, "the 3D view's box is empty"))
}

/// The crop rectangle in plan coordinates a plan or a detail view clips its selection to; none for other views or an
/// uncropped plan.
fn view_crop(c: &str, m: &Model, p: &Value) -> Result<Option<[P2; 2]>, String> {
    let Some(name) = string(c, p, "view")? else { return Ok(None) };
    if name.eq_ignore_ascii_case("{3D}") || name.eq_ignore_ascii_case("3D") {
        return Ok(None);
    }
    let id = view_param(c, m, p, false)?;
    match m.elements.get(id) {
        Some(Element::Level(_) | Element::PlanView(_)) => Ok(m.shown_crop(id).or_else(|| m.crop_of(id))),
        Some(Element::DetailView(v)) => Ok(Some(v.region)),
        _ => Ok(None),
    }
}

/// Clips a ring to the axis-aligned rectangle `lo`..`hi` (Sutherland–Hodgman, the rectangle convex).
fn clip_ring_to_rect(ring: &[P2], lo: P2, hi: P2) -> Vec<P2> {
    let mut pts: Vec<P2> = ring.to_vec();
    for edge in 0..4 {
        if pts.is_empty() {
            break;
        }
        let inside = |p: P2| match edge {
            0 => p.0 >= lo.0,
            1 => p.0 <= hi.0,
            2 => p.1 >= lo.1,
            _ => p.1 <= hi.1,
        };
        let cross = |a: P2, b: P2| -> Option<P2> {
            let (da, db) = (b.0 - a.0, b.1 - a.1);
            match edge {
                0 | 1 => {
                    if da.abs() < 1e-12 {
                        return None;
                    }
                    let x = if edge == 0 { lo.0 } else { hi.0 };
                    let t = (x - a.0) / da;
                    Some(P2(x, a.1 + t * db))
                }
                _ => {
                    if db.abs() < 1e-12 {
                        return None;
                    }
                    let y = if edge == 2 { lo.1 } else { hi.1 };
                    let t = (y - a.1) / db;
                    Some(P2(a.0 + t * da, y))
                }
            }
        };
        let n = pts.len();
        let mut out = Vec::with_capacity(n + 2);
        for i in 0..n {
            let cur = pts[i];
            let prev = pts[(i + n - 1) % n];
            let (ci, pi) = (inside(cur), inside(prev));
            if ci {
                if !pi && let Some(q) = cross(prev, cur) {
                    out.push(q);
                }
                out.push(cur);
            } else if pi && let Some(q) = cross(prev, cur) {
                out.push(q);
            }
        }
        pts = out;
    }
    pts
}

fn rotate(p: P2, centre: P2, degrees: f64) -> P2 {
    if degrees == 0.0 {
        return p;
    }
    let (sin, cos) = degrees.to_radians().sin_cos();
    let (dx, dy) = (p.0 - centre.0, p.1 - centre.1);
    P2(centre.0 + dx * cos - dy * sin, centre.1 + dx * sin + dy * cos)
}

fn selection_param(c: &str, m: &Model, p: &Value) -> Result<Vec<Id>, String> {
    let a = p
        .get("selection")
        .and_then(Value::as_array)
        .ok_or_else(|| bad(c, "`selection` [id | GUID, …] is required alongside or instead of `view`"))?;
    if a.len() > MAX_POINTS {
        return Err(bad(c, format!("`selection` lists more than {MAX_POINTS} elements")));
    }
    let mut seen = BTreeSet::new();
    let mut ids = Vec::new();
    for v in a {
        let id = element_id(c, m, v)?;
        if seen.insert(id) {
            ids.push(id);
        }
    }
    Ok(ids)
}

fn curve_points(curve: &crate::curves::Curve) -> (Vec<P2>, Vec<(P2, P2)>, bool) {
    let mut pts = curve.points();
    let closed = curve.is_closed();
    if closed && pts.len() > 1 && pts.first().zip(pts.last()).is_some_and(|(a, b)| a.dist(*b) < 1e-6) {
        pts.pop();
    }
    let mut segs = Vec::new();
    for pair in pts.windows(2) {
        if pair[0].dist(pair[1]) > 1e-9 {
            segs.push((pair[0], pair[1]));
        }
    }
    if closed && pts.len() >= 2 && pts.first().zip(pts.last()).is_some_and(|(a, b)| a.dist(*b) >= 1e-6) {
        segs.push((*pts.last().unwrap_or(&pts[0]), pts[0]));
    }
    (pts, segs, closed)
}

struct Boundaries {
    regions: Vec<geom::Region>,
    open: Vec<Vec<P2>>,
}

/// The planar boundaries of the selected elements: polygons and filled regions, the faces of lines and sketches that
/// enclose one, and open polylines where they don't.
fn selected_boundaries(m: &Model, ids: &[Id]) -> Boundaries {
    let mut regions = Vec::new();
    let mut open: Vec<Vec<P2>> = Vec::new();
    let mut segments: Vec<(P2, P2)> = Vec::new();
    for id in ids {
        let Some(e) = m.elements.get(*id) else { continue };
        match e {
            Element::Room(r) => {
                if let Some(reg) = m.room_region_at(r, m.room_area).filter(|reg| reg.outer.len() >= 3) {
                    regions.push(reg);
                } else {
                    let (ring, _) = m.room_outline(r);
                    if let Some(reg) = region_of(ring.clone(), Vec::new()) {
                        regions.push(reg);
                    } else if ring.len() >= 2 {
                        open.push(ring);
                    }
                }
            }
            Element::Floor(f) => {
                if let Some(reg) = region_of(f.boundary.clone(), f.openings.clone()) {
                    regions.push(reg);
                }
            }
            Element::Ceiling(v) => {
                if let Some(reg) = region_of(v.boundary.clone(), v.openings.clone()) {
                    regions.push(reg);
                }
            }
            Element::Shaft(v) => {
                if let Some(reg) = region_of(v.boundary.clone(), v.openings.clone()) {
                    regions.push(reg);
                }
            }
            Element::Roof(v) => {
                let holes = v.courtyards.iter().chain(&v.openings).cloned().collect();
                if let Some(reg) = region_of(m.roof_outline(v), holes) {
                    regions.push(reg);
                }
            }
            Element::Mass(v) => {
                let z = m.elevation(v.level) + v.base_offset;
                if let Some(reg) = region_of(m.mass_outline(v, z), Vec::new()) {
                    regions.push(reg);
                }
            }
            Element::Toposolid(v) => {
                if let Some(reg) = region_of(v.boundary.clone(), Vec::new()) {
                    regions.push(reg);
                }
            }
            Element::Wall(_) => {
                if let Some(reg) = region_of(walls::outline(m, *id), Vec::new()) {
                    regions.push(reg);
                }
            }
            Element::Column(_) | Element::StructuralColumn(_) => {
                if let Some(reg) = region_of(m.column_outline(e), Vec::new()) {
                    regions.push(reg);
                }
            }
            Element::FilledRegion(fr) => match sketch::solve(&fr.sketch) {
                Ok(profile) => {
                    for r in profile.regions {
                        if let Some(reg) = region_of(r.outer, r.holes) {
                            regions.push(reg);
                        }
                    }
                }
                Err(_) => {
                    for line in &fr.sketch {
                        let (pts, segs, _) = curve_points(&line.curve);
                        segments.extend(segs);
                        if pts.len() >= 2 {
                            open.push(pts);
                        }
                    }
                }
            },
            Element::DetailLine(l) => {
                let (pts, segs, closed) = curve_points(&l.curve);
                if closed && pts.len() >= 3 {
                    if let Some(reg) = region_of(pts, Vec::new()) {
                        regions.push(reg);
                    }
                } else {
                    segments.extend(segs);
                    if pts.len() >= 2 {
                        open.push(pts);
                    }
                }
            }
            Element::RoomSeparator(rs) => {
                segments.push((rs.start, rs.end));
                open.push(vec![rs.start, rs.end]);
            }
            Element::PropertyLine(pl) => {
                if let Some(reg) = region_of(pl.points.clone(), Vec::new()) {
                    regions.push(reg);
                }
            }
            _ => {}
        }
    }
    if !segments.is_empty() {
        for face in geom::faces(&segments, 1e-3) {
            if geom::area(&face) > 1e-6
                && let Some(reg) = region_of(face, Vec::new())
            {
                regions.push(reg);
            }
        }
    }
    Boundaries { regions, open }
}

fn clip_regions(regions: Vec<geom::Region>, lo: P2, hi: P2, include_partial: bool) -> Vec<geom::Region> {
    let mut out = Vec::new();
    for r in regions {
        let area = r.area().abs();
        let outer_clip = clip_ring_to_rect(&r.outer, lo, hi);
        let outer_area = geom::area(&outer_clip).abs();
        if outer_area <= 0.0 {
            continue;
        }
        let holes_clip: Vec<Vec<P2>> =
            r.holes.iter().map(|h| clip_ring_to_rect(h, lo, hi)).filter(|h| h.len() >= 3 && geom::area(h).abs() > 1e-9).collect();
        let hole_area: f64 = holes_clip.iter().map(|h| geom::area(h).abs()).sum();
        let clipped_area = (outer_area - hole_area).max(0.0);
        if clipped_area <= 1e-6 {
            continue;
        }
        let eps = (area * 1e-9).max(1e-6);
        if clipped_area >= area - eps {
            out.push(r);
        } else if include_partial && let Some(clipped) = region_of(outer_clip, holes_clip) {
            out.push(clipped);
        }
    }
    out
}

/// The plan boundary of a selection of elements, or of a view when no `selection` is given.
pub(super) fn component_boundary(s: &mut Session, p: &Value) -> R {
    let c = "component_boundary";
    only(c, p, &["selection", "view", "include_partial"])?;
    let m = &s.model;
    let include_partial = flag(c, p, "include_partial")?;
    let has_selection = p.get("selection").is_some_and(|v| !absent(Some(v)) && !v.as_array().is_some_and(Vec::is_empty));
    let has_view = p.get("view").is_some_and(|v| !absent(Some(v)));
    let mut regions;
    let mut open = Vec::new();
    if has_selection {
        let ids = selection_param(c, m, p)?;
        let got = selected_boundaries(m, &ids);
        regions = got.regions;
        open = got.open;
        if has_view && let Some([lo, hi]) = view_crop(c, m, p)? {
            regions = clip_regions(regions, lo, hi, include_partial);
        }
    } else if has_view {
        regions = vec![view_region(c, m, p)?];
    } else {
        return Err(bad(c, "`selection` [id | GUID, …] or `view` is required"));
    }
    regions.sort_by(|a, b| b.area().abs().total_cmp(&a.area().abs()));
    if regions.is_empty() {
        if let Some(line) = open.into_iter().find(|l| l.len() >= 2) {
            return Ok(json!({
                "boundary": ring_json(&line),
                "holes": [],
                "area_mm2": 0.0,
                "units": "mm",
                "regions": [],
                "closed": false,
            }));
        }
        return Err(bad(c, "the selection has no element with a planar boundary, outline or lines"));
    }
    let main = &regions[0];
    Ok(json!({
        "boundary": ring_json(&main.outer),
        "holes": main.holes.iter().map(|h| ring_json(h)).collect::<Vec<_>>(),
        "area_mm2": main.area().abs(),
        "units": "mm",
        "regions": regions.iter().map(region_json).collect::<Vec<_>>(),
    }))
}

fn num_req(c: &str, p: &Value, key: &str) -> Result<f64, String> {
    num(c, p, key)?.ok_or_else(|| bad(c, format!("`{key}` is required")))
}

fn parse_holes(c: &str, p: &Value) -> Result<Vec<Vec<P2>>, String> {
    let Some(v) = p.get("holes") else { return Ok(Vec::new()) };
    if v.is_null() {
        return Ok(Vec::new());
    }
    let rings = v.as_array().ok_or_else(|| bad(c, "`holes` must be a list of rings [[x, y], …], not a point list"))?;
    let mut out = Vec::new();
    let mut total = 0usize;
    for (i, ring) in rings.iter().enumerate() {
        let pts = ring.as_array().ok_or_else(|| bad(c, format!("`holes[{i}]` must be a ring of points [[x, y], …]")))?;
        total += pts.len();
        if total > MAX_POINTS {
            return Err(bad(c, format!("`holes` has more than {MAX_POINTS} points")));
        }
        let mut r = Vec::with_capacity(pts.len());
        for q in pts {
            r.push(point(q).ok_or_else(|| bad(c, format!("`holes[{i}]`: {q} is not a point [x, y] in mm")))?);
        }
        if r.len() >= 3 {
            out.push(r);
        }
    }
    Ok(out)
}

/// The grid of component positions over `boundary` (less `holes`): each centre, rotation and axis-aligned bounds in mm,
/// with `partial` true for a component that only partly overlaps the area.
pub(super) fn component_grid(_s: &mut Session, p: &Value) -> R {
    let c = "component_grid";
    only(
        c,
        p,
        &["boundary", "holes", "component_width", "component_height", "spacing_x", "spacing_y", "rotation_deg", "alignment", "offset"],
    )?;
    let mut outer = points(c, p, "boundary")?;
    if outer.len() < 3 {
        return Err(bad(c, "`boundary` needs at least 3 points to enclose an area"));
    }
    let holes = parse_holes(c, p)?;
    let width = num_req(c, p, "component_width")?;
    let height = num_req(c, p, "component_height")?;
    if !(width > 0.0 && height > 0.0) {
        return Err(bad(c, format!("`component_width` and `component_height` must be above zero, got {width} and {height}")));
    }
    let spacing_x = num_req(c, p, "spacing_x")?;
    let spacing_y = num_req(c, p, "spacing_y")?;
    if !(spacing_x > 0.0 && spacing_y > 0.0) {
        return Err(bad(c, format!("`spacing_x` and `spacing_y` must be above zero, got {spacing_x} and {spacing_y}")));
    }
    let rotation = num(c, p, "rotation_deg")?.unwrap_or(0.0);
    let alignment = string(c, p, "alignment")?.unwrap_or_else(|| "center".to_string()).to_ascii_lowercase();
    if !matches!(alignment.as_str(), "center" | "start" | "end") {
        return Err(bad(c, format!("`alignment` is center, start or end, not `{alignment}`")));
    }
    let offset = point_opt(c, p, "offset")?.unwrap_or(P2(0.0, 0.0));
    if geom::area(&outer) < 0.0 {
        outer.reverse();
    }
    let (x0, y0, x1, y1) =
        outer.iter().fold((f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY), |(ax0, ay0, ax1, ay1), q| {
            (ax0.min(q.0), ay0.min(q.1), ax1.max(q.0), ay1.max(q.1))
        });
    let centre = P2((x0 + x1) / 2.0, (y0 + y1) / 2.0);
    let local_outer: Vec<P2> = outer.iter().map(|q| rotate(*q, centre, -rotation)).collect();
    let local_holes: Vec<Vec<P2>> = holes.iter().map(|h| h.iter().map(|q| rotate(*q, centre, -rotation)).collect()).collect();
    let (lx0, ly0, lx1, ly1) =
        local_outer.iter().fold((f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY), |(ax0, ay0, ax1, ay1), q| {
            (ax0.min(q.0), ay0.min(q.1), ax1.max(q.0), ay1.max(q.1))
        });
    let (local_w, local_h) = (lx1 - lx0, ly1 - ly0);
    let cols_f = ((local_w - width).max(0.0) / spacing_x).ceil() + 1.0;
    let rows_f = ((local_h - height).max(0.0) / spacing_y).ceil() + 1.0;
    let limit = MAX_GRID_POSITIONS as f64;
    if !(cols_f.is_finite() && rows_f.is_finite()) || cols_f > limit || rows_f > limit || cols_f * rows_f > limit {
        return Err(bad(c, format!("the grid has more than {MAX_GRID_POSITIONS} positions: use a larger spacing or a smaller boundary")));
    }
    let cols = cols_f as usize;
    let rows = rows_f as usize;
    let first_centre = |n: usize, extent: f64, size: f64, spacing: f64, low: f64| -> f64 {
        match alignment.as_str() {
            "start" => low + size / 2.0,
            "end" => low + extent - size / 2.0 - (n as f64 - 1.0) * spacing,
            _ => low + extent / 2.0 - (n as f64 - 1.0) * spacing / 2.0,
        }
    };
    let first_x = first_centre(cols, local_w, width, spacing_x, lx0) + offset.0;
    let first_y = first_centre(rows, local_h, height, spacing_y, ly0) + offset.1;
    let rect_area = width * height;
    let eps = (rect_area * 1e-9).max(1e-6);
    let (half_w, half_h) = (width / 2.0, height / 2.0);
    let mut positions = Vec::new();
    let (mut full_count, mut partial_count) = (0usize, 0usize);
    for iy in 0..rows {
        let cy = first_y + iy as f64 * spacing_y;
        let (min_y, max_y) = (cy - half_h, cy + half_h);
        for ix in 0..cols {
            let cx = first_x + ix as f64 * spacing_x;
            let (min_x, max_x) = (cx - half_w, cx + half_w);
            let (lo, hi) = (P2(min_x, min_y), P2(max_x, max_y));
            let outer_area = geom::area(&clip_ring_to_rect(&local_outer, lo, hi)).abs();
            if outer_area <= 0.0 {
                continue;
            }
            let holes_area: f64 = local_holes.iter().map(|h| geom::area(&clip_ring_to_rect(h, lo, hi)).abs()).sum();
            let overlap = (outer_area - holes_area).clamp(0.0, rect_area);
            if overlap <= eps {
                continue;
            }
            let full = overlap >= rect_area - eps;
            if full {
                full_count += 1;
            } else {
                partial_count += 1;
            }
            let world_centre = rotate(P2(cx, cy), centre, rotation);
            let corners = [P2(min_x, min_y), P2(max_x, min_y), P2(max_x, max_y), P2(min_x, max_y)];
            let bounds = corners
                .iter()
                .map(|q| rotate(*q, centre, rotation))
                .fold([f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY], |b, q| {
                    [b[0].min(q.0), b[1].min(q.1), b[2].max(q.0), b[3].max(q.1)]
                });
            positions.push(json!({
                "center": [round6(world_centre.0), round6(world_centre.1)],
                "rotation": rotation,
                "partial": !full,
                "bounds": [[round6(bounds[0]), round6(bounds[1])], [round6(bounds[2]), round6(bounds[3])]],
            }));
        }
    }
    Ok(json!({"positions": positions, "full_count": full_count, "partial_count": partial_count}))
}

fn positions_param(c: &str, p: &Value) -> Result<Vec<(P2, f64)>, String> {
    let a = p
        .get("positions")
        .and_then(Value::as_array)
        .ok_or_else(|| bad(c, "`positions` [{center: [x, y], rotation?, …}, …] is required"))?;
    if a.len() > MAX_PLACE_POSITIONS {
        return Err(bad(c, format!("`positions` has {} entries; the most is {MAX_PLACE_POSITIONS}", a.len())));
    }
    let mut out = Vec::with_capacity(a.len());
    for (i, v) in a.iter().enumerate() {
        let o = v.as_object().ok_or_else(|| bad(c, format!("`positions[{i}]` must be an object, not {v}")))?;
        for key in o.keys() {
            if !matches!(key.as_str(), "center" | "rotation" | "angle" | "partial" | "bounds") {
                return Err(bad(c, format!("`positions[{i}]` has the field `{key}`, which a position hasn't")));
            }
        }
        let center = o.get("center").ok_or_else(|| bad(c, format!("`positions[{i}]` has no `center`")))?;
        let at = point(center).ok_or_else(|| bad(c, format!("`positions[{i}].center` must be [x, y] in mm, not {center}")))?;
        let rotation = match o.get("rotation").or_else(|| o.get("angle")) {
            None | Some(Value::Null) => 0.0,
            Some(v) => v
                .as_f64()
                .filter(|x| x.is_finite() && x.abs() <= MAX_COORD)
                .ok_or_else(|| bad(c, format!("`positions[{i}].rotation` must be an angle in degrees, not {v}")))?,
        };
        out.push((at, rotation));
    }
    Ok(out)
}

/// Loads a `.bimf` file: the family's definition plus the `name` of the family, which is not a field of [`Family`].
fn load_family_file(c: &str, path: &Path) -> Result<(String, Family), String> {
    let size = std::fs::metadata(path).map_err(|e| bad(c, format!("{}: {e}", path.display())))?.len();
    if size >= MAX_FILE {
        return Err(bad(c, format!("{} is too large ({size} bytes)", path.display())));
    }
    let text = std::fs::read_to_string(path).map_err(|e| bad(c, format!("{}: {e}", path.display())))?;
    let loaded: Value = serde_json::from_str(&text).map_err(|e| bad(c, format!("{} is not a family: {e}", path.display())))?;
    let Value::Object(mut fields) = loaded else {
        return Err(bad(c, format!("{} is not a family: it isn't an object", path.display())));
    };
    let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let name = fields
        .remove("name")
        .and_then(|v| match v {
            Value::String(s) if !s.trim().is_empty() => Some(s),
            _ => None,
        })
        .unwrap_or(stem);
    if name.trim().is_empty() {
        return Err(bad(c, format!("{} names no family: its `name` and file name are empty", path.display())));
    }
    let mut allowed = Map::new();
    for key in FAMILY_FILE_FIELDS.iter().copied().chain(OPTION_KEYS) {
        if let Some(v) = fields.remove(key) {
            allowed.insert(key.to_string(), v);
        }
    }
    // Files from before the flat options may carry an `options` object, and older ones name their planes and lines with `ref_`.
    if let Some(Value::Object(options)) = fields.remove("options") {
        for key in OPTION_KEYS {
            if !allowed.contains_key(key)
                && let Some(v) = options.get(key)
            {
                allowed.insert(key.to_string(), v.clone());
            }
        }
    }
    if !allowed.contains_key("planes")
        && let Some(v) = fields.remove("ref_planes")
    {
        allowed.insert("planes".into(), v);
    }
    if !allowed.contains_key("lines")
        && let Some(v) = fields.remove("ref_lines")
    {
        allowed.insert("lines".into(), v);
    }
    let family: Family =
        serde_json::from_value(Value::Object(allowed)).map_err(|e| bad(c, format!("{} is not a family: {e}", path.display())))?;
    Ok((name, family))
}

/// Places every position of a family's type in the project, in one undo step. `family` is a family loaded in the project
/// or a `.bimf` file (loaded into it by this call); hosted (door and window) families are refused.
pub(super) fn component_place(s: &mut Session, p: &Value) -> R {
    let c = "component_place";
    only(c, p, &["family", "type", "positions", "view", "level", "offset", "params", "mirrored"])?;
    let given = string(c, p, "family")?
        .filter(|n| !n.trim().is_empty())
        .ok_or_else(|| bad(c, "`family` is required: a loaded family's name or a .bimf file"))?;
    let params: BTreeMap<String, Value> = match p.get("params") {
        Some(Value::Object(o)) => o.iter().filter(|(_, v)| !v.is_null()).map(|(k, v)| (k.clone(), v.clone())).collect(),
        v if absent(v) => BTreeMap::new(),
        v => return Err(bad(c, format!("`params` is {{parameter: value}}, not {}", v.unwrap_or(&Value::Null)))),
    };
    let asked_type = string(c, p, "type")?;
    let given_offset = num(c, p, "offset")?;
    let mirrored = flag(c, p, "mirrored")?;
    let positions = positions_param(c, p)?;
    let m = &s.model;
    let lowest = level_param(c, m, &json!({}), "level")?;
    let level = if p.get("level").is_some_and(|v| !absent(Some(v))) {
        level_param(c, m, p, "level")?
    } else if p.get("view").is_some_and(|v| !absent(Some(v))) {
        let view_name = string(c, p, "view")?;
        if view_name.as_deref().is_some_and(|n| n.eq_ignore_ascii_case("{3D}") || n.eq_ignore_ascii_case("3D")) {
            lowest
        } else {
            let v = view_param(c, m, p, false)?;
            m.plan_level(v).map(|id| m.guid(id)).unwrap_or(lowest)
        }
    } else {
        lowest
    };
    let (family_name, family, to_load) = match m.families.get(&given) {
        Some(f) => (given.clone(), f.clone(), None),
        None => {
            let path_like = given.to_ascii_lowercase().ends_with(".bimf") || given.contains('/') || given.contains('\\');
            if !path_like {
                let names: Vec<&str> = m.families.keys().map(String::as_str).collect();
                return Err(bad(
                    c,
                    format!(
                        "no family `{given}` is loaded: give a loaded family's name or a .bimf file (families here: {})",
                        names.join(", ")
                    ),
                ));
            }
            let path = PathBuf::from(&given);
            let (name, f) = load_family_file(c, &path)?;
            match m.families.get(&name) {
                Some(existing) => (name, existing.clone(), None),
                None => (name.clone(), f.clone(), Some((name, f))),
            }
        }
    };
    let type_name = match asked_type {
        Some(t) => t,
        None if family.types.contains_key("Standard") => "Standard".to_string(),
        None => family.types.keys().next().cloned().ok_or_else(|| bad(c, format!("family `{family_name}` has no type to place")))?,
    };
    if !family.types.contains_key(&type_name) {
        let types: Vec<&str> = family.types.keys().map(String::as_str).collect();
        return Err(bad(c, format!("family `{family_name}` has no type `{type_name}` (there are: {})", types.join(", "))));
    }
    if family.category.hosted() {
        return Err(bad(
            c,
            format!(
                "family `{family_name}` is a door's or a window's: its components stand in a wall and are placed with `door` or `window`, not `component_place`"
            ),
        ));
    }
    if positions.is_empty() {
        return Ok(json!({"ids": [], "count": 0, "family": family_name, "type": type_name}));
    }
    let offset = given_offset.unwrap_or(if family.work_plane_based || family.adaptive.is_some() { 0.0 } else { family.default_elevation });
    let m = s.model_mut();
    if let Some((name, f)) = to_load {
        m.families.insert(name, f);
    }
    let mut ids = Vec::with_capacity(positions.len());
    for (at, angle) in positions {
        let comp = Component {
            tilt: None,
            top_level: None,
            top_offset: 0.0,
            fitting: None,
            in_box: None,
            adaptive: None,
            hangs: None,
            family: family_name.clone(),
            type_name: type_name.clone(),
            level,
            at,
            angle,
            offset,
            mirrored,
            params: params.clone(),
            host: None,
            panel: None,
            void_cuts: Vec::new(),
            face_paint: Vec::new(),
        };
        ids.push(m.insert(Element::Component(comp)));
    }
    Ok(json!({"ids": ids, "count": ids.len(), "family": family_name, "type": type_name}))
}

/// The first type's (Standard's when it has one) width and height in plan, and its name, as `component_library_list`
/// reports them. An unknown envelope falls back to the family's Width and Height parameters, then zero.
fn family_size(f: &Family) -> (String, f64, f64) {
    let type_name =
        if f.types.contains_key("Standard") { "Standard".to_string() } else { f.types.keys().next().cloned().unwrap_or_default() };
    let values =
        if type_name.is_empty() { BTreeMap::new() } else { f.values_in(&type_name, &BTreeMap::new(), DEFAULT_WALL).unwrap_or_default() };
    let param = |name: &str| {
        values.get(name).and_then(|v| match v {
            Val::Number(x) if x.is_finite() && *x > 0.0 => Some(*x),
            _ => None,
        })
    };
    let (mut width, mut height) = match f.conservative_bounds(&values) {
        Some([lo, hi]) => ((hi[0] - lo[0]).max(0.0), (hi[1] - lo[1]).max(0.0)),
        None => (0.0, 0.0),
    };
    if width <= 0.0 {
        width = param(crate::family::WIDTH).unwrap_or(0.0);
    }
    if height <= 0.0 {
        height = param(crate::family::HEIGHT).unwrap_or(0.0);
    }
    (type_name, width, height)
}

/// A small PNG of family `name`'s type as a data URI, drawn in a session of its own; none when it can't be drawn.
fn family_preview_data(name: &str, type_name: &str, family: &Family) -> Option<String> {
    if type_name.is_empty() || !family.types.contains_key(type_name) {
        return None;
    }
    let mut scratch = Session::new();
    scratch.model_mut().families.insert(name.to_string(), family.clone());
    let reply =
        scratch.execute("render", &json!({"family": name, "type": type_name, "width": PREVIEW_SIDE, "height": PREVIEW_SIDE})).ok()?;
    let png = reply.get("pngBase64")?.as_str()?;
    Some(format!("data:image/png;base64,{png}"))
}

/// Scans a folder of `.bimf` families and lists its components with their category, plan size and optional preview.
pub(super) fn component_library_list(_s: &mut Session, p: &Value) -> R {
    let c = "component_library_list";
    only(c, p, &["folder", "include_preview"])?;
    let folder = string(c, p, "folder")?
        .filter(|f| !f.trim().is_empty())
        .ok_or_else(|| bad(c, "`folder` is required: the library folder to scan"))?;
    let include_preview = flag(c, p, "include_preview")?;
    let dir = PathBuf::from(&folder);
    let entries = std::fs::read_dir(&dir).map_err(|e| bad(c, format!("{folder}: {e}")))?;
    let mut files: Vec<PathBuf> = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|e| bad(c, format!("{folder}: {e}")))?;
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        if !path.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("bimf")) {
            continue;
        }
        files.push(path);
    }
    files.sort_by(|a, b| a.file_name().cmp(&b.file_name()));
    if files.len() > MAX_LIBRARY_FILES {
        return Err(bad(c, format!("`{folder}` has {} .bimf files; the most is {MAX_LIBRARY_FILES}", files.len())));
    }
    let mut components = Vec::with_capacity(files.len());
    let mut skipped: Vec<Value> = Vec::new();
    for (index, path) in files.iter().enumerate() {
        let file = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let (name, family) = match load_family_file(c, path) {
            Ok(found) => found,
            Err(error) => {
                skipped.push(json!({"file": file, "error": error}));
                continue;
            }
        };
        let id = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        let category = serde_json::to_value(family.category)
            .ok()
            .and_then(|v| v.as_str().map(str::to_string))
            .unwrap_or_else(|| "generic".to_string());
        let (type_name, width_mm, height_mm) = family_size(&family);
        let preview = if include_preview && index < MAX_LIBRARY_PREVIEWS { family_preview_data(&name, &type_name, &family) } else { None };
        components.push(json!({
            "id": id,
            "name": name,
            "category": category,
            "width_mm": round3(width_mm),
            "height_mm": round3(height_mm),
            "preview": preview,
            "file": file,
        }));
    }
    Ok(json!({"components": components, "skipped": skipped, "count": components.len()}))
}
