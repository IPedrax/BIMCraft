//! What a dimension tool picks and how a click on it goes (egui's `editor/dimensions.rs`, its picking half): the reference under the
//! pointer (a plane, an extrusion's end, a sketch line seen edge on, a reference line's face, a circle's centre), the circle or arc
//! Radial and Diameter pick, the line Angular picks, which references may follow which, and the dimension a click makes. Pure: the
//! family as the type previewed flexes it, the staged scratch model and the view's frame go in, a reference or a dimension comes out.

use std::collections::BTreeMap;

use bimcraft_core::family::constraints::{self, DimMark};
use bimcraft_core::family::views::{Staged, Which};
use bimcraft_core::family::{DimKind, DimRef, DimView, Family, FamilyDimension, Spot, Val};
use bimcraft_core::geom::P2;
use bimcraft_core::ids::Guid;

use super::geom::{NEAR, V, off};
use crate::lang::t;

/// The references of `flexed` view `which` sees edge on besides its planes, each as the segment it is drawn as (the view's mm):
/// extrusion ends, sketch lines and extrusions' sides, reference lines' faces.
pub fn traces(flexed: &Family, values: &BTreeMap<String, Val>, st: &Staged, which: Which) -> Vec<(DimRef, P2, P2)> {
    let mut out = constraints::end_faces(flexed, values, st, which);
    out.extend(constraints::sketch_faces(flexed, values, st, which));
    out.extend(constraints::line_faces(flexed, st, which));
    out
}

/// The reference under `p` in view `which`: a circle's centre near it; else an extrusion's end, a sketch line seen edge on or a reference
/// line's face, or a plane (by the view's drawing: `plane`), the nearer.
pub fn reference_at(
    flexed: &Family,
    values: &BTreeMap<String, Val>,
    st: &Staged,
    which: Which,
    plane: Option<Guid>,
    p: V,
    screen: &dyn Fn(P2) -> V,
) -> Option<DimRef> {
    let centre = constraints::sketch_circles(flexed, values, st, which)
        .into_iter()
        .map(|c| ((screen(c.centre) - p).length(), c.r))
        .filter(|(d, _)| *d < NEAR)
        .min_by(|x, y| x.0.total_cmp(&y.0));
    if let Some((_, DimRef::Sketch(f, l))) = centre {
        return Some(DimRef::Point(f, l, Spot::Centre));
    }
    let end = traces(flexed, values, st, which)
        .into_iter()
        .map(|(r, a, b)| (off(p, screen(a), screen(b)), r))
        .filter(|(d, _)| *d < NEAR)
        .min_by(|x, y| x.0.total_cmp(&y.0));
    match (end, plane) {
        (Some((d, r)), Some(_)) if d < 3.0 => Some(r),
        (_, Some(g)) => Some(DimRef::Plane(g)),
        (Some((_, r)), None) => Some(r),
        (None, None) => None,
    }
}

/// The circle or arc of a sketch under `p` in view `which` (near its edge, within an arc's sweep): what Radial and Diameter Dimension pick.
pub fn circle_at(
    flexed: &Family,
    values: &BTreeMap<String, Val>,
    st: &Staged,
    which: Which,
    p: V,
    screen: &dyn Fn(P2) -> V,
) -> Option<constraints::Round> {
    let px = |q: V| P2(f64::from(q.x), f64::from(q.y));
    constraints::sketch_circles(flexed, values, st, which)
        .into_iter()
        .filter_map(|c| {
            let (sc, rim) = (screen(c.centre), screen(P2(c.centre.0 + c.radius, c.centre.1)));
            // Within an arc's sweep, seen on screen (a mirror keeps what lies between its ends).
            let on_screen = constraints::Round { centre: px(sc), arc: c.arc.map(|a| a.map(|q| px(screen(q)))), ..c };
            on_screen.sweeps(px(p)).then_some((((p - sc).length() - (rim - sc).length()).abs(), c))
        })
        .filter(|(d, _)| *d < NEAR)
        .min_by(|x, y| x.0.total_cmp(&y.0))
        .map(|(_, c)| c)
}

/// The line under `p` in view `which` an angular dimension may measure to: a reference line, a straight line of a sketch seen flat, or a
/// plane's trace (by the view's drawing), the nearer.
pub fn line_at(
    flexed: &Family,
    values: &BTreeMap<String, Val>,
    st: &Staged,
    which: Which,
    plane: Option<Guid>,
    p: V,
    screen: &dyn Fn(P2) -> V,
) -> Option<DimRef> {
    let view = DimView::of(which);
    let line = constraints::line_faces(flexed, st, which)
        .into_iter()
        .chain(constraints::sketch_faces(flexed, values, st, which))
        .filter(|(r, ..)| constraints::view_way(flexed, r, values, view).is_ok())
        .map(|(r, a, b)| (off(p, screen(a), screen(b)), r))
        .filter(|(d, _)| *d < NEAR)
        .min_by(|x, y| x.0.total_cmp(&y.0));
    let plane = plane.map(DimRef::Plane).filter(|r| constraints::view_way(flexed, r, values, view).is_ok());
    match (line, plane) {
        (Some((d, r)), Some(_)) if d < 3.0 => Some(r),
        (_, Some(r)) => Some(r),
        (Some((_, r)), None) => Some(r),
        (None, None) => None,
    }
}

/// Whether line `b` may follow `refs` in an angular dimension: it crosses the last of them (they aren't parallel).
pub fn crosses_last(flexed: &Family, values: &BTreeMap<String, Val>, which: Which, refs: &[DimRef], b: &DimRef) -> bool {
    let view = DimView::of(which);
    let Ok(n) = constraints::view_way(flexed, b, values, view) else { return false };
    let Some(last) = refs.last() else { return true };
    match constraints::view_way(flexed, last, values, view) {
        Ok(m) => (n.0 * m.1 - n.1 * m.0).abs() > 1e-6 * n.length() * m.length(),
        Err(_) => false,
    }
}

/// Where a plane of `frame` crosses view `which`: its trace across the view's room, ends in the view's millimetres. None for a plane the
/// view looks straight at (or askew), which has none.
fn plane_trace(st: &Staged, which: Which, f: &bimcraft_core::family::Frame) -> Option<(P2, P2)> {
    let eye = which.eye();
    let n = f.z;
    if (n[0] * eye[0] + n[1] * eye[1] + n[2] * eye[2]).abs() > 1e-6 {
        return None;
    }
    let d = [n[1] * eye[2] - n[2] * eye[1], n[2] * eye[0] - n[0] * eye[2], n[0] * eye[1] - n[1] * eye[0]];
    let len = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
    if len < 1e-9 {
        return None;
    }
    let reach = (0..3).map(|i| (st.room.1[i] - st.room.0[i]).abs()).fold(0.0, f64::max);
    let at = |k: f64| -> [f64; 3] { std::array::from_fn(|i| f.origin[i] + d[i] / len * k * reach) };
    Some((st.to_view(which, at(-1.0)), st.to_view(which, at(1.0))))
}

/// The segment reference `r` of `flexed` is drawn as in view `which`, or the point it is at, to show it picked.
pub fn drawn_as(flexed: &Family, values: &BTreeMap<String, Val>, st: &Staged, which: Which, r: &DimRef) -> Option<(P2, P2)> {
    match r {
        DimRef::Plane(g) => flexed.planes.iter().find(|p| p.guid == *g).and_then(|p| plane_trace(st, which, &p.frame())),
        DimRef::Point(f, l, _) => constraints::sketch_circles(flexed, values, st, which)
            .into_iter()
            .find(|c| c.r == DimRef::Sketch(*f, *l))
            .map(|c| (c.centre, c.centre)),
        _ => traces(flexed, values, st, which).into_iter().find(|(e, ..)| e == r).map(|(_, a, b)| (a, b)),
    }
}

/// Whether reference `b` may join `refs` in a dimension: parallel to those that face a way (a point faces none, so it may).
pub fn parallel(flexed: &Family, values: &BTreeMap<String, Val>, refs: &[DimRef], b: &DimRef) -> bool {
    let way = |r: &DimRef| constraints::direction(flexed, r, values);
    let Ok(n) = way(b) else { return false };
    let Some(n) = n else { return true };
    refs.iter().all(|r| match way(r) {
        Ok(Some(m)) => {
            let c = [n[1] * m[2] - n[2] * m[1], n[2] * m[0] - n[0] * m[2], n[0] * m[1] - n[1] * m[0]];
            (c[0] * c[0] + c[1] * c[1] + c[2] * c[2]).sqrt() < 1e-6
        }
        Ok(None) => true,
        Err(_) => false,
    })
}

/// Whether some of `refs` faces a way a dimension between them may measure along: points alone face none.
pub fn has_way(flexed: &Family, values: &BTreeMap<String, Val>, refs: &[DimRef]) -> bool {
    refs.iter().any(|r| matches!(constraints::direction(flexed, r, values), Ok(Some(_))))
}

/// A new dimension in view `which` between `refs`, put in order along the way it measures (its first reference that faces one), its line
/// through `at` (the view's mm). A radial or diameter one (`kind`) measures its one circle.
pub fn new_dimension(
    flexed: &Family,
    values: &BTreeMap<String, Val>,
    st: &Staged,
    which: Which,
    refs: &[DimRef],
    at: P2,
    kind: DimKind,
) -> FamilyDimension {
    let mut placed: Vec<(f64, DimRef)> = Vec::new();
    let m = refs.iter().find_map(|r| constraints::direction(flexed, r, values).ok().flatten());
    for r in refs {
        let s = m.and_then(|m| constraints::place(flexed, r, values, m).ok()).unwrap_or(0.0);
        placed.push((s, *r));
    }
    if kind == DimKind::Aligned {
        placed.sort_by(|a, b| a.0.total_cmp(&b.0));
    }
    FamilyDimension {
        id: Default::default(),
        pinned: false,
        guid: Guid::new(),
        view: DimView::of(which),
        refs: placed.into_iter().map(|(_, r)| r).collect(),
        at: st.from_view(which, at),
        label: None,
        locked: Vec::new(),
        equal: false,
        alignment: false,
        kind,
    }
}

/// The marks of the dimensions of `flexed` (`drawn` flexed) in view `which`.
pub fn marks_of(drawn: &Family, flexed: &Family, values: &BTreeMap<String, Val>, st: &Staged, which: Which) -> Vec<DimMark> {
    constraints::marks(drawn, flexed, values, st, which)
}

/// The reference under `p` the dimension tool of `kind` picks in view `which` (`plane`, the plane the view's drawing has there): a circle
/// or an arc by its edge for Radial and Diameter, a line for Angular, else a reference (`reference_at`).
#[allow(clippy::too_many_arguments)]
pub fn pick_reference(
    f: &Family,
    values: &BTreeMap<String, Val>,
    st: &Staged,
    which: Which,
    kind: DimKind,
    plane: Option<Guid>,
    p: V,
    screen: &dyn Fn(P2) -> V,
) -> Option<DimRef> {
    match kind {
        DimKind::Radial | DimKind::Diameter => circle_at(f, values, st, which, p, screen).map(|c| c.r),
        DimKind::Angular => line_at(f, values, st, which, plane, p, screen),
        DimKind::Aligned => reference_at(f, values, st, which, plane, p, screen),
    }
}

/// A click of the dimension tool of `kind` with `refs` picked so far, over `under` (the reference there, if one), at `q` (the view's mm):
/// `under` picked, or the dimension placed once it has its references (`refs` cleared for the next). What it placed, or why the click did
/// nothing.
#[allow(clippy::too_many_arguments)]
pub fn dimension_click(
    f: &Family,
    values: &BTreeMap<String, Val>,
    st: &Staged,
    which: Which,
    kind: DimKind,
    refs: &mut Vec<DimRef>,
    under: Option<DimRef>,
    q: P2,
) -> Result<Option<FamilyDimension>, String> {
    let place = |refs: &mut Vec<DimRef>| {
        let d = new_dimension(f, values, st, which, refs, q, kind);
        refs.clear();
        Ok(Some(d))
    };
    if kind.is_round() {
        // Radial or Diameter Dimension: a circle, then a click where it goes.
        return match (refs.first(), under) {
            (None, Some(r)) => {
                refs.push(r);
                Ok(None)
            }
            (Some(_), _) => place(refs),
            _ => Err(t("Pick a circle or an arc, then click where the dimension goes.").to_string()),
        };
    }
    if kind == DimKind::Angular {
        // Angular Dimension: lines one after another, each crossing the one before; a click on nothing places it.
        return match under {
            Some(r) if !crosses_last(f, values, which, refs, &r) => Err(t("Pick a line that crosses the one before.").to_string()),
            Some(r) => {
                if !refs.contains(&r) {
                    refs.push(r);
                }
                Ok(None)
            }
            None if refs.len() >= 2 => place(refs),
            None => Err(t("Pick lines that cross, then click where the dimension goes.").to_string()),
        };
    }
    // Aligned Dimension: references one after another, parallel to the first; a click on nothing places it.
    match under {
        Some(r) if !parallel(f, values, refs, &r) => Err(t("Pick a reference parallel to the first.").to_string()),
        Some(r) => {
            if !refs.contains(&r) {
                refs.push(r);
            }
            Ok(None)
        }
        None if refs.len() >= 2 && has_way(f, values, refs) => place(refs),
        None if refs.len() >= 2 => Err(t("Pick a plane or a line too: points alone face no way to measure along.").to_string()),
        None => Err(t("Pick two references or more, then click where the dimension goes.").to_string()),
    }
}
