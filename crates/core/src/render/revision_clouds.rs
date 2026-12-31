//! Revision marks drawn from the model geometry a view shows of its elements.

use std::collections::{BTreeMap, BTreeSet, HashSet};

use super::{Crop, Drawing, PAPER, Part, Prim, Rgb, View, clip, clip_ring};
use crate::curves::Curve;
use crate::geom::P2;
use crate::graphics::Look;
use crate::ids::{Guid, Id};
use crate::model::{Element, Model};
use crate::pen::Pen;
use crate::revisions::Show;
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
pub(super) fn crop(m: &Model, key: Guid, view: View, up: bool) -> Option<Rect> {
    if m.plan_level(key).is_some() {
        if up {
            return None;
        }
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

/// A view's model owners, without resolving revision numbers, for sheet revision membership.
pub fn element_cloud_hosts(m: &Model, key: Guid, view: View) -> BTreeSet<Id> {
    let crop = crop(m, key, view, false);
    let frame = frame(view);
    let Some(window) = crop.map_or(Some(frame), |c| intersect(frame, c)) else { return BTreeSet::new() };
    let look = Look::of(m, key);
    let mut bounds = Bounds::new();
    if m.plan_level(key).is_some() {
        let n = sheet::DENSITY / view.scale;
        let near = super::near_box(&view);
        let mut shapes = super::PlanShapes::new(m, &view);
        let raw = super::plan_raw_with_shapes(m, key, view, false, 1.0, n, true, near, None, near, &mut shapes, None, true);
        drawn(&mut bounds, &raw.d, Some(window), |id| m.can_revise_element(id) && look.shows(id));
    } else if let Some(Element::View3D(v)) = m.elements.get(key) {
        return sheet::element_cloud_hosts_3d(m, key, v, view, &look);
    } else if m.section_geometry(key).is_some() {
        let work = super::SectionWork::new_for_view(m, key);
        let n = sheet::DENSITY / view.scale;
        let d = super::section_base(m, &work, key, view, 1.0, n);
        drawn(&mut bounds, &d, Some(window), |id| m.can_revise_element(id) && look.shows(id));
        let ids: HashSet<Id> = m.elements.iter().map(|(id, _)| *id).filter(|id| m.can_revise_element(*id) && look.shows(*id)).collect();
        // Sheet views can be wider than one render. Read each tile's visibility without making a full-sized picture.
        if let Some(parts) = super::picture_parts(view) {
            for part in parts {
                let Some(image) = super::section_picture_of_in(m, &work, key, view, part.view, &[]) else { continue };
                let origin = P2(f64::from(part.at.0) - f64::from(part.from.0), f64::from(part.at.1) - f64::from(part.from.1));
                pictured(&mut bounds, &image, &ids, (origin, P2(1.0, 1.0)), Some(window));
            }
        } else if let Some(image) = super::section_picture_of_in(m, &work, key, view, view, &[]) {
            pictured(&mut bounds, &image, &ids, (P2(0.0, 0.0), P2(1.0, 1.0)), Some(window));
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

/// The linked clouds in a 3D canvas from its already projected owner bounds in view pixels.
pub fn element_cloud_overlay(m: &Model, key: Guid, view: View, bounds: &BTreeMap<Id, (P2, P2)>) -> Drawing {
    let mut d = Drawing::new(view);
    d.k = super::annotation(m, key, view);
    d.weights = m.line_weights().at(crate::graphics::scale_of(m, key));
    append(&mut d, m, key, bounds, Some(frame(view)));
    d
}

pub(crate) fn append(d: &mut Drawing, m: &Model, key: Guid, bounds: &Bounds, crop: Option<Rect>) {
    if bounds.is_empty() || d.k <= 0.0 || !d.k.is_finite() {
        return;
    }
    let frame = frame(d.view);
    let Some((lo, hi)) = crop.map_or(Some(frame), |c| intersect(c, frame)) else { return };
    let mut marks = BTreeMap::<Id, Vec<_>>::new();
    let visible = |id: Id| bounds.get(&id).is_some_and(|(a, b)| a.0 <= hi.0 && b.0 >= lo.0 && a.1 <= hi.1 && b.1 >= lo.1);
    for (id, revision, show) in m.element_clouds_in(key).filter(|(id, _, _)| visible(*id)) {
        marks.entry(id).or_default().push((revision, show));
    }
    if marks.is_empty() {
        return;
    }
    let numbers = m.element_cloud_numbers(key, |id| marks.contains_key(&id));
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
    for (&id, revisions) in &marks {
        if !revisions.iter().any(|(_, show)| *show == Show::CloudAndTag) {
            continue;
        }
        let (a, b) = bounds[&id];
        // Construct the native scallops in y-up coordinates, then turn them back to drawing pixels.
        let ring = vec![P2(a.0 - pad, -a.1 + pad), P2(b.0 + pad, -a.1 + pad), P2(b.0 + pad, -b.1 - pad), P2(a.0 - pad, -b.1 - pad)];
        let curve = Curve::Poly { points: ring, arcs: Vec::new(), closed: true };
        let mut pts: Vec<_> = crate::lines::cloud(&curve, arc_of(a, b)).into_iter().map(|P2(x, y)| px(P2(x, -y))).collect();
        pts.pop();
        d.own(Some(id));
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
    for (id, revisions) in marks {
        let labels: Vec<_> = revisions
            .into_iter()
            .filter_map(|(r, _)| m.revision(r.guid).and_then(|(i, _)| numbers.get(i)))
            .map(|n| (n, (f64::from(font::width(n, height as f32)) * 0.9 + unit).max(5.55625 * unit)))
            .collect();
        let (a, b) = bounds[&id];
        let total: f64 = labels.iter().map(|(_, half)| 2.0 * half + gap).sum::<f64>() - gap;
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
        d.own(Some(id));
        for (number, half) in labels {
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
            assert!(element_cloud_hosts(&s.model, s.model.guid(id), frame).contains(&window), "host is visible in {id}");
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

    #[test]
    fn a_projected_line_whose_box_touches_a_crop_is_visible_only_if_the_line_touches_it() {
        let line = Prim::Line { pts: vec![(0.0, 0.0), (20.0, 20.0)], width: 1.0, color: PAPER, dash: None, closed: false };
        assert!(prim_bounds(&line, Some((P2(0.0, 15.0), P2(5.0, 20.0)))).is_none());
        assert_eq!(prim_bounds(&line, Some((P2(3.0, 1.0), P2(7.0, 15.0)))), Some((P2(3.0, 3.0), P2(7.0, 7.0))));
    }
}
