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
        false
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

pub(super) fn retarget(
    m: &Model,
    drawing: &Drawing,
    view: &View,
    dim: &Dimension,
    old: Reference,
    at: (f32, f32),
) -> Option<(Dimension, Line)> {
    let index = dim.refs.iter().position(|r| *r == old)?;
    let p = view.mm(at);
    let reach = f64::from(PICK) / view.scale;
    let mut choices = Vec::new();
    for id in drawing.pick_all(at, 2.0 * PICK) {
        for (r, q) in m.reference_points(id) {
            if q.dist(p) <= reach {
                choices.push((false, q.dist(p), r, (q, q)));
            }
        }
        for (r, (a, b)) in m.reference_lines(id) {
            let mid = Reference { point: Some(End::Midpoint), ..r };
            if let Ok(q) = m.reference_point(&mid)
                && q.dist(p) <= reach
            {
                choices.push((false, q.dist(p), mid, (q, q)));
            }
            let distance = geom::dist_to_segment(p, a, b);
            if distance <= 2.0 * reach {
                choices.push((true, distance, r, (a, b)));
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
