//! Direct manipulation of an ordinary plan dimension's witnesses.

use bimcraft_core::model::End;

use super::*;

impl BimApp {
    pub(super) fn witness_dimension<'a>(&self, m: &'a Model, key: Id) -> Option<(Id, &'a Dimension)> {
        let &[id] = self.selection.as_slice() else { return None };
        let Some(e @ Element::Dimension(dim)) = m.elements.get(id) else { return None };
        (self.tool == Tool::Modify
            && self.dimension_refs_edit.is_none()
            && matches!(dim.kind, DimKind::Aligned | DimKind::Linear)
            && !dim.alignment
            && !dim.equal
            && dim.locked.is_empty()
            && !m.is_pinned(id)
            // A group's member changes in Edit Group.
            && bimcraft_core::groups::held(m, &[id], self.session.group_scope().as_ref()).is_none()
            && m.annotation_in(e, key, matches!(self.sheet, Sheet::Ceiling(_))))
        .then_some((id, dim))
    }
}

impl Canvas {
    pub(crate) fn cancel_dimension_drag(&mut self) -> bool {
        if matches!(self.drag, Some(Drag::Witness { .. })) {
            self.drag = None;
            return true;
        }
        // A number let go of this way goes back where it was.
        self.dimension_text_snaps = None;
        self.dimension_text_drag.take().is_some()
    }
}

pub(super) fn witness_grips(m: &Model, dim: &Dimension) -> impl Iterator<Item = (P2, Reference)> + use<> {
    let (along, stations) = m.stations(dim);
    let origin = dim.at;
    stations.into_iter().flat_map(move |(dist, (a, b), r)| {
        let tick = origin + along * dist;
        let foot = a + (b - a) * geom::param_on_segment(tick, a, b);
        [(tick, r), (foot, r)]
    })
}

/// Dimension `dim` with its reference `old` replaced by what is at pixel `at`, and the line or point to highlight there. A
/// point (an end, a corner, a midpoint) comes first; then lines as a click of the Dimension tool ranks them: one right under
/// the pointer, a wall's line that `prefer` names, the nearest. A wall's core faces and layer lines are among them.
pub(super) fn retarget(
    m: &Model,
    drawing: &Drawing,
    view: &View,
    dim: &Dimension,
    old: Reference,
    at: (f32, f32),
    prefer: Prefer,
) -> Option<(Dimension, Line)> {
    let index = dim.refs.iter().position(|r| *r == old)?;
    let p = view.mm(at);
    let reach = f64::from(PICK) / view.scale;
    let mut choices = Vec::new();
    for id in drawing.pick_all(at, 2.0 * PICK) {
        for (r, q) in m.reference_points(id) {
            if q.dist(p) <= reach {
                choices.push((0, q.dist(p), r, (q, q)));
            }
        }
        for (r, (a, b)) in m.reference_lines(id) {
            let mid = Reference { point: Some(End::Midpoint), ..r };
            // Layers' lines run too close together for their midpoints to be told apart, as for their ends.
            if !r.face.of_layers()
                && let Ok(q) = m.reference_point(&mid)
                && q.dist(p) <= reach
            {
                choices.push((0, q.dist(p), mid, (q, q)));
            }
            let distance = geom::dist_to_segment(p, a, b);
            let preferred = m.wall(id).is_some() && prefer.faces().contains(&r.face);
            let rank = if distance <= reach / 4.0 {
                1
            } else if preferred {
                2
            } else {
                3
            };
            if preferred || distance <= 2.0 * reach {
                choices.push((rank, distance, r, (a, b)));
            }
        }
    }
    choices.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
    for (_, _, reference, marker) in choices {
        if reference == old {
            return None;
        }
        if dim.refs.contains(&reference) {
            continue;
        }
        let mut trial = dim.clone();
        trial.refs[index] = reference;
        let (along, stations) = m.stations(&trial);
        if stations.len() == trial.refs.len()
            && stations.windows(2).all(|w| w[1].0 - w[0].0 > 1e-6)
            && stations.iter().all(|(_, (a, b), r)| r.point.is_some() || geom::parallel(*a, *b, P2(0.0, 0.0), along.perp()))
        {
            return Some((trial, marker));
        }
    }
    None
}
