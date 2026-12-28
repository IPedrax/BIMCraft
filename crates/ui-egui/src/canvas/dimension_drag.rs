//! Direct manipulation of an ordinary plan dimension's witnesses.

use bimcraft_core::model::{End, WitnessGap};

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

impl BimApp {
    /// Whether a plan shows the selected dimension's grips.
    pub(crate) fn witness_grips_shown(&self) -> bool {
        matches!(self.sheet, Sheet::Plan(key) | Sheet::Ceiling(key) if self.witness_dimension(&self.session.model, key).is_some())
    }
}

impl Canvas {
    pub(crate) fn cancel_dimension_drag(&mut self) -> bool {
        if matches!(self.drag, Some(Drag::Witness { .. } | Drag::WitnessGap { .. })) {
            self.drag = None;
            return true;
        }
        false
    }
}

/// A grip of a selected dimension's witness line.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Grip {
    /// Where it meets the dimension line: dragged onto something else, it measures to that.
    Target,
    /// Where it starts, off what it measures: dragged along the witness line, it sets that gap.
    Gap,
}

/// The two grips of each witness line of `dim`: where, whose and which.
pub(super) fn witness_grips(m: &Model, dim: &Dimension) -> impl Iterator<Item = (P2, Reference, Grip)> + use<> {
    render::witness_lines(m, dim)
        .into_iter()
        .flat_map(|w| [Some((w.tick, w.of, Grip::Target)), w.end.map(|end| (end, w.of, Grip::Gap))])
        .flatten()
}

/// The grip under pixel `q`, the nearest; where two are as near, the one on the dimension line.
pub(super) fn witness_grip_at(m: &Model, view: &View, dim: &Dimension, q: (f32, f32)) -> Option<(Reference, Grip)> {
    let away = |p: P2| {
        let (x, y) = view.px(p);
        (x - q.0).hypot(y - q.1)
    };
    witness_grips(m, dim)
        .map(|(p, r, g)| (away(p) + if matches!(g, Grip::Gap) { 0.5 } else { 0.0 }, r, g))
        .filter(|(d, _, _)| *d <= PICK)
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, r, g)| (r, g))
}

/// The gap a drag of `of`'s witness line's end to pixel `q` gives it, model mm, and `dim` with it.
pub(super) fn with_gap(m: &Model, view: &View, dim: &Dimension, of: Reference, q: (f32, f32)) -> Option<(f64, Dimension)> {
    let line = render::witness_lines(m, dim).into_iter().find(|w| w.of == of)?;
    let gap = (line.gap_to(view.mm(q)) * 100.0).round() / 100.0;
    let mut next = dim.clone();
    next.gaps.retain(|g| g.of != of);
    next.gaps.push(WitnessGap { of, gap });
    Some((gap, next))
}

/// What a drag of a witness line's grip may measure to instead: the reference, its line or point, and the dimension with it;
/// no dimension for the reference it has.
pub(super) struct Target {
    pub(super) reference: Reference,
    pub(super) line: Line,
    pub(super) next: Option<Dimension>,
}

/// What `dim`'s witness line of `old` may go to at pixel `at`: first what letting go there takes, then what Tab steps to. A
/// point (an end, a corner, a midpoint) comes first; then, as a click of the Dimension tool ranks them, the nearest of a
/// wall's lines that `prefer` names or another element's nearest; then the parts of its
/// family there; last, over a wall, a door or a window, its other lines across it, nearest first. With them, how many letting go may take without a Tab: none, where Tab alone finds any.
pub(super) fn retargets(
    m: &Model,
    drawing: &Shown,
    view: &View,
    dim: &Dimension,
    old: Reference,
    at: (f32, f32),
    prefer: Prefer,
) -> (Vec<Target>, usize) {
    let Some(index) = dim.refs.iter().position(|r| *r == old) else { return (Vec::new(), 0) };
    let was = m.reference_line(&old).ok();
    let p = view.mm(at);
    let reach = f64::from(PICK) / view.scale;
    let mut choices = Vec::new();
    for id in drawing.pick_all(at, 2.0 * PICK) {
        for (r, q) in m.reference_points(id) {
            if q.dist(p) <= reach {
                choices.push((0, q.dist(p), r, (q, q)));
            }
        }
        let wall = m.wall(id).is_some();
        // Of a wall's lines Prefer names, the nearest the dimension hasn't yet: a core's face, say, in the place of another
        // of its lines or not.
        let own = m.guid(id);
        let preferred = prefer
            .faces()
            .iter()
            .map(|&face| Reference::line(own, face))
            .filter(|r| wall && (*r == old || !dim.refs.contains(r)))
            .filter_map(|r| Some((r, m.reference_line(&r).ok()?)))
            .min_by(|x, y| geom::dist_to_segment(p, x.1.0, x.1.1).total_cmp(&geom::dist_to_segment(p, y.1.0, y.1.1)));
        let first = preferred.map(|(r, _)| r);
        for (r, (a, b)) in preferred.into_iter().chain(m.reference_lines(id).into_iter().filter(|(r, _)| Some(*r) != first)) {
            let mid = Reference { point: Some(End::Midpoint), ..r };
            // Layers' lines run too close together for their midpoints to be told apart, as for their ends.
            if !r.face.of_layers()
                && let Ok(q) = m.reference_point(&mid)
                && q.dist(p) <= reach
            {
                // Over a wall, only Prefer's line's comes before that line.
                choices.push((if wall && Some(r) != first { 2 } else { 0 }, q.dist(p), mid, (q, q)));
            }
            let distance = geom::dist_to_segment(p, a, b);
            let near = distance <= 2.0 * reach;
            let rank = match (wall, Some(r) == first) {
                (true, true) => 1,
                (false, _) if near => 1,
                (true, false) if near => 2,
                // Reached by Tab alone.
                (true, false) if !matches!(r.face, Face::Start | Face::End) => 3,
                (false, _) if across_whole(m, id) => 3,
                _ => continue,
            };
            choices.push((rank, distance, r, (a, b)));
        }
        for (r, (a, b)) in family_parts::picks(m, None, id, p, 2.0 * reach, was) {
            choices.push((4, geom::dist_to_segment(p, a, b), r, (a, b)));
        }
    }
    choices.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
    let mut out: Vec<(u8, Target)> = Vec::new();
    // Where nothing is near, Tab reaches no line across a wall, but the parts of a family right there.
    let free = choices.first().is_some_and(|c| c.0 < 3);
    for (rank, _, reference, line) in choices {
        if !free && rank == 3 {
            continue;
        }
        // Two lines in one place are one.
        if out.iter().any(|(_, t)| t.reference.point.is_none() && reference.point.is_none() && same_line(t.line, line)) {
            continue;
        }
        if reference == old {
            out.push((rank, Target { reference, line, next: None }));
            continue;
        }
        if dim.refs.contains(&reference) {
            continue;
        }
        let mut trial = dim.clone();
        trial.refs[index] = reference;
        trial.gaps.retain(|g| g.of != old);
        let (along, stations) = m.stations(&trial);
        if stations.len() == trial.refs.len()
            && stations.windows(2).all(|w| w[1].0 - w[0].0 > 1e-6)
            && stations.iter().all(|(_, (a, b), r)| r.point.is_some() || geom::parallel(*a, *b, P2(0.0, 0.0), along.perp()))
        {
            out.push((rank, Target { reference, line, next: Some(trial) }));
        }
    }
    // What letting go without a Tab takes stays first; then what is near, the parts here, and the lines farther across last.
    let first = out.iter().position(|(rank, _)| *rank != 4).filter(|_| free);
    if let Some((rank, _)) = first.and_then(|i| out.get_mut(i)) {
        *rank = 0;
    }
    out.sort_by_key(|(rank, _)| match rank {
        4 => 3,
        3 => 4,
        near => *near,
    });
    let count = if first.is_some() { out.len() } else { 0 };
    (out.into_iter().map(|(_, t)| t).collect(), count)
}

/// Whether two lines lie along one.
pub(super) fn same_line(a: Line, b: Line) -> bool {
    geom::parallel(a.0, a.1, b.0, b.1) && (b.0 - a.0).cross((a.1 - a.0).unit()).abs() <= 1e-6
}

impl BimApp {
    /// What the witness line being dragged goes to at pixel `at`, Tab's step taken from what the pointer alone finds; the
    /// steps begin again when that changes.
    pub(super) fn witness_target(
        &mut self,
        m: &Model,
        d: &Shown,
        v: &View,
        dim: &Dimension,
        old: Reference,
        at: (f32, f32),
    ) -> Option<Target> {
        let (mut found, free) = retargets(m, d, v, dim, old, at, self.dim_prefer);
        let first = found.first()?.reference;
        let (from, step) = self.canvas.witness_tab;
        if from != Some(first) {
            self.canvas.witness_tab = (Some(first), 0);
            return (free > 0).then(|| found.swap_remove(0));
        }
        // With nothing to take without a Tab, the first step is the first part, and past the last there is none again.
        let i = if free > 0 { step % found.len() } else { (step % (found.len() + 1)).checked_sub(1)? };
        Some(found.swap_remove(i))
    }

    /// The grip of the selected dimension at pixel `q`: the one clicked there last, though it has gone on to its line from
    /// under the pointer, else the nearest.
    pub(super) fn placed_witness_at<'a>(
        &self,
        m: &'a Model,
        view: &View,
        key: Id,
        q: (f32, f32),
    ) -> Option<(Id, &'a Dimension, Reference, Grip)> {
        let (id, dim) = self.witness_dimension(m, key)?;
        let again = self.canvas.witness_click.filter(|(_, _, at)| (at.0 - q.0).hypot(at.1 - q.1) <= PICK);
        let again = again.filter(|(of, r, _)| *of == id && dim.refs.contains(r)).map(|(_, r, _)| (r, Grip::Target));
        let (of, grip) = again.or_else(|| witness_grip_at(m, view, dim, q))?;
        Some((id, dim, of, grip))
    }

    /// What Tab shows for `of`'s grip of dimension `id`.
    fn placed_step(&self, id: Id, of: Reference) -> Option<Reference> {
        self.canvas.witness_step.filter(|(d, r, _)| *d == id && *r == of).map(|(.., to)| to)
    }

    /// Tab with the pointer at `local` on a grip shows where a click takes its witness line, and again the one after: what it
    /// measures to stays. Off the grip, that is forgotten. Whether the Tab was a grip's.
    pub(super) fn placed_witness_tab(&mut self, m: &Model, view: &View, key: Id, local: Option<(f32, f32)>, tabbed: bool) -> bool {
        if self.canvas.drag.is_some() {
            self.canvas.witness_step = None;
            return false;
        }
        let on = local.and_then(|q| self.placed_witness_at(m, view, key, q)).filter(|x| x.3 == Grip::Target);
        let Some((id, dim, of, _)) = on else {
            // Another view of the split window may have the pointer.
            if local.is_some() || self.canvas.witness_step.is_some_and(|(id, ..)| self.selection != [id]) {
                self.canvas.witness_step = None;
            }
            return false;
        };
        let step = self.placed_step(id, of);
        self.canvas.witness_step = step.map(|to| (id, of, to));
        if !tabbed {
            return false;
        }
        let Some(at) = dim.refs.iter().position(|r| *r == of) else { return true };
        let mut shown = dim.clone();
        if let (Some(slot), Some(to)) = (shown.refs.get_mut(at), step) {
            *slot = to;
        }
        // Come round to the line it is on, there is nothing for a click to take there but the next, as before Tab.
        let to = m.next_reference(&shown, at).map(|to| m.as_preferred(to, self.dim_prefer));
        self.canvas.witness_step = to.filter(|to| *to != m.as_preferred(of, self.dim_prefer)).map(|to| (id, of, to));
        true
    }

    /// The line of the grip under the pointer, or the one Tab shows for it, lit and named.
    pub(super) fn placed_witness_named(
        &self,
        p: &Painter,
        m: &Model,
        view: &View,
        key: Id,
        local: Option<(f32, f32)>,
        (d, place): (&Drawing, Place),
    ) {
        let Some((q, (id, _, of, Grip::Target))) = local.and_then(|q| Some((q, self.placed_witness_at(m, view, key, q)?))) else { return };
        let r = self.placed_step(id, of).unwrap_or(of);
        if r.point.is_some() {
            return;
        }
        let min = p.clip_rect().min;
        if !light(p, m, None, place, d, &r, self.thin, canvas_pal().hover)
            && let Ok((a, b)) = m.reference_line(&r)
        {
            p.line_segment([a, b].map(|q| pos(min, view.px(q))), Stroke::new(2.0, canvas_pal().hover));
        }
        tag(p, pos(min, q) + vec2(14.0, -14.0), Align2::LEFT_BOTTOM, witness::reference_name(m, &r));
    }

    /// A click at pixel `q` on a grip of the selected dimension, which is the grip's: on the dimension line, the witness line
    /// goes on to the next line of what it measures ([`Model::next_reference`]). Whether there was one.
    pub(super) fn witness_grip_click(&mut self, m: &Model, view: &View, key: Id, q: (f32, f32)) -> bool {
        let again = self.canvas.witness_click.take().filter(|(_, _, at)| (at.0 - q.0).hypot(at.1 - q.1) <= PICK);
        let Some((id, dim)) = self.witness_dimension(m, key) else { return false };
        let again = again.filter(|(of, r, _)| *of == id && dim.refs.contains(r)).map(|(_, r, _)| (r, Grip::Target));
        let Some((old, grip)) = again.or_else(|| witness_grip_at(m, view, dim, q)) else { return false };
        if matches!(grip, Grip::Gap) {
            return true;
        }
        let Some(at) = dim.refs.iter().position(|r| *r == old) else { return true };
        let Some(next) = step.or_else(|| m.next_reference(dim, at)).map(|to| m.as_preferred(to, self.dim_prefer)) else {
            let text = t("There is no other line here for this witness line to measure to").to_string();
            self.status = Status { text, ..Status::default() };
            return true;
        };
        let mut refs = dim.refs.clone();
        refs[at] = next;
        // Still the same element's, it keeps the gap it was given.
        let gaps: Vec<Value> = dim.gap(&old).map(|gap| json!({"ref": at, "gap": gap})).into_iter().collect();
        self.run("dimension", json!({"id": id, "refs": refs, "gaps": gaps}));
        self.canvas.witness_click = Some((id, next, q));
        true
    }

    /// Delete Witness Line: the selected dimension without the reference whose grip was right-clicked.
    pub(crate) fn delete_witness_line(&mut self) {
        let Some((id, of)) = self.canvas.witness_menu.take() else { return };
        let Some(Element::Dimension(d)) = self.session.model.elements.get(id) else { return };
        let refs: Vec<Reference> = d.refs.iter().filter(|r| **r != of).copied().collect();
        self.run("dimension", json!({"id": id, "refs": refs}));
    }

    /// Whether the right-click menu was opened on the grip of a witness line it may take out: two others are left.
    pub(crate) fn witness_line_in_menu(&self) -> bool {
        self.canvas.witness_menu.is_some_and(|(id, of)| {
            self.selection.as_slice() == [id]
                && matches!(self.session.model.elements.get(id), Some(Element::Dimension(d)) if d.refs.len() > 2 && d.refs.contains(&of))
        })
    }
}
