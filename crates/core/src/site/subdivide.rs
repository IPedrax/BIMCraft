//! Sub-Divide and a toposolid's Edit Boundary: a sub-division sketched on a toposolid, and a toposolid's or a
//! sub-division's outline drawn again ([the site](../../../../docs/areas/site.md#sub-divisions)).

use std::collections::BTreeSet;

use serde_json::{Value, json};

use crate::commands::{bad, hundredth, id_opt, m2, num, only, points, ring, sketched, string};
use crate::engine::Session;
use crate::geom::{self, P2};
use crate::model::{Element, Id, Shape, ShapePoint, SplitLine, TOL, Toposolid};
use crate::site::topo;

/// `subdivide`: a sub-division of a toposolid, sketched or given as a boundary.
pub fn subdivide(s: &mut Session, p: &Value) -> Result<Value, String> {
    let c = "subdivide";
    only(c, p, &["id", "sketch", "boundary", "type", "offset", "name", "flat_top"])?;
    let key = id_opt(c, p, "id")?.ok_or_else(|| bad(c, "`id`, the toposolid to sub-divide, is required"))?;
    let id = s.model.elements.id(key).ok_or_else(|| bad(c, format!("no element {key}")))?;
    let Some(Element::Toposolid(host)) = s.model.elements.get(id) else {
        return Err(bad(c, format!("{id} is not a toposolid")));
    };
    if host.host.is_some() {
        return Err(bad(c, format!("{id} is a sub-division; sub-divide the toposolid it divides")));
    }
    let mut boundary = match sketched(c, p, "", &[])? {
        Some((region, _)) if region.holes.is_empty() => region.outer,
        Some(_) => return Err(bad(c, "the sketch has a loop inside its outline; a toposolid is one ring: draw it without")),
        None => {
            if p.get("boundary").is_none_or(Value::is_null) {
                return Err(bad(c, "give the outline as `sketch` or `boundary`"));
            }
            ring(points(c, p, "boundary")?)
        }
    };
    if geom::area(&boundary) < 0.0 {
        boundary.reverse();
    }
    let type_name = match string(c, p, "type")? {
        Some(t) => t,
        // Its toposolid's, as Revit's Sub-Divide starts with.
        None => host.type_name.clone(),
    };
    let offset = num(c, p, "offset")?.unwrap_or(0.0);
    let name = match string(c, p, "name")? {
        Some(n) => n,
        None => {
            let word = s.model.language.word(bimcraft_i18n::msg!("Sub-division"));
            let taken: BTreeSet<&str> = s
                .model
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
    let host_guid = s.model.guid(id);
    let solid = Toposolid {
        type_name,
        level: host.level,
        boundary,
        openings: Vec::new(),
        offset,
        shape: Default::default(),
        interval: host.interval,
        pattern_origin: host.pattern_origin,
        pattern_angle: host.pattern_angle,
        pattern_scale: Default::default(),
        pattern_lock: None,
        name: name.clone(),
        params: Default::default(),
        host: Some(host_guid),
        labels: Vec::new(),
        smooth: false,
        excavated_by: Vec::new(),
        dug_open: Vec::new(),
        filled_under: Vec::new(),
        graded_from: None,
        flat_bottom: None,
        path: None,
        curbs: Vec::new(),
        // A terrace or a pad: its top level at a height of its own.
        flat_top: num(c, p, "flat_top")?,
    };
    let new_id = s.model_mut().insert(Element::Toposolid(solid));
    let Some(Element::Toposolid(t)) = s.model.elements.get(new_id) else {
        return Err(bad(c, "the sub-division went missing as it was made"));
    };
    let area = m2(geom::area(&t.boundary).abs());
    let volume = (topo::volume(&s.model, t) / 1e6).round() / 1e3;
    let excavation = (topo::excavation(t) / 1e6).round() / 1e3;
    let (lo, hi) = s.model.toposolid_range(t);
    Ok(json!({
        "id": new_id,
        "name": name,
        "area_m2": area,
        "volume_m3": volume,
        "excavation_m3": excavation,
        "top": [hundredth(lo), hundredth(hi)],
    }))
}

/// Toposolid `id`'s outline made `ring` (simple, counter-clockwise), as `edit_boundary` asks: a sub-division's is only that;
/// a toposolid's keeps the points of its shape that `ring` holds, and its top's height at each of `ring`'s corners.
pub fn edit_boundary(s: &mut Session, id: Id, ring: Vec<P2>) -> Result<Value, String> {
    let Some(Element::Toposolid(t)) = s.model.elements.get(id).cloned() else {
        return Err(format!("{id} is not a toposolid"));
    };
    let mut ring = ring;
    if geom::area(&ring) < 0.0 {
        ring.reverse();
    }
    let new = if t.host.is_some() || t.shape.points.is_empty() {
        Toposolid { boundary: ring, ..t }
    } else {
        let m = &s.model;
        let base = m.elevation(t.level) + t.offset;
        let near_ring = |q: P2| geom::contains(&ring, q) || geom::ring_edges(&ring).any(|(a, b)| geom::dist_to_segment(q, a, b) <= TOL);
        let mut shape_points: Vec<ShapePoint> = t.shape.points.iter().filter(|x| near_ring(x.at)).cloned().collect();
        let pieces = topo::whole_top(m, &t);
        let piece_at = |q: P2, tol: f64| {
            pieces
                .iter()
                .find(|(r, _)| geom::contains(r, q) || geom::ring_edges(r).any(|(a, b)| geom::dist_to_segment(q, a, b) <= tol))
                .map(|(_, plane)| plane.at(q))
        };
        for corner in &ring {
            let corner = *corner;
            if shape_points.iter().any(|x| x.at.dist(corner) <= TOL) {
                continue;
            }
            let h = piece_at(corner, 1e-6).or_else(|| {
                let nearest = geom::ring_edges(&t.boundary)
                    .map(|(a, b)| a + (b - a) * geom::param_on_segment(corner, a, b))
                    .min_by(|p, q| p.dist(corner).total_cmp(&q.dist(corner)))?;
                piece_at(nearest, 1e-6)
            });
            let z = h.map_or(0.0, |h| h - base);
            shape_points.push(ShapePoint { at: corner, z, ..Default::default() });
        }
        let targets: Vec<P2> = shape_points.iter().map(|x| x.at).chain(ring.iter().copied()).collect();
        let lines: Vec<SplitLine> = t
            .shape
            .lines
            .iter()
            .filter(|l| {
                let at = |q: P2| targets.iter().any(|p| p.dist(q) <= TOL);
                at(l.a) && at(l.b)
            })
            .cloned()
            .collect();
        Toposolid { boundary: ring, shape: Shape { points: shape_points, lines }, ..t }
    };
    s.model_mut().elements.insert(id, Element::Toposolid(new));
    let Some(Element::Toposolid(t)) = s.model.elements.get(id) else {
        return Err(format!("{id} went missing as its boundary was edited"));
    };
    let area = m2(geom::area(&t.boundary).abs());
    let (lo, hi) = s.model.toposolid_range(t);
    Ok(json!({"id": id, "area_m2": area, "top": [hundredth(lo), hundredth(hi)]}))
}
