//! Preselection of overlapping owners and their shared nested instances in the project's 3D views, sections and elevations.
use std::collections::BTreeSet;
use std::iter::once;
use std::sync::{Arc, Weak};

use bimcraft_core::geom::P2;
use bimcraft_core::model::{Element, Id, Model};
use bimcraft_core::render::View;
use bimcraft_core::view3d::{Camera, P3, PickCandidate};
use egui::{Painter, Pos2, Stroke};

use crate::style::canvas_pal;

/// Which model projection the candidates belong to.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Frame {
    Orbit(Option<Id>, Camera, u64, Option<(P3, P3)>, bool),
    Section(Id, View, View, View),
}

/// Keep the front owner first, then overlays and geometry in view order. Each host's shared nested instances follow it.
pub(crate) fn candidates(
    front: Id,
    overlay: Vec<Id>,
    geometry: Vec<PickCandidate>,
    mut nested: impl FnMut(Id) -> Vec<Id>,
) -> (Vec<Id>, Vec<PickCandidate>) {
    let mut owners = Vec::new();
    let mut seen = BTreeSet::new();
    for id in once(front).chain(overlay).chain(geometry.iter().map(|hit| hit.id)) {
        if seen.insert(id) {
            owners.push(id);
            owners.extend(nested(id).into_iter().filter(|id| seen.insert(*id)));
        }
    }
    (owners, geometry)
}

#[derive(Default)]
pub(crate) struct Cycle {
    model: Weak<Model>,
    pointer: Option<(Frame, (i32, i32))>,
    front: Option<Id>,
    owners: Vec<Id>,
    geometry: Vec<PickCandidate>,
    index: usize,
    expanded: bool,
    parts_finished: bool,
}

impl Cycle {
    /// Drop preselection when the pointer leaves, the model changes or this is a different projection.
    pub(crate) fn track(&mut self, model: &Arc<Model>, frame: Frame, at: Option<(f64, f64)>, front: Option<Id>) {
        let pointer = at.map(|(x, y)| (frame, (x.floor() as i32, y.floor() as i32)));
        if pointer == self.pointer && self.model.as_ptr() == Arc::as_ptr(model) && (front == self.front || front == self.current()) {
            return;
        }
        self.clear();
        if pointer.is_some() {
            self.model = Arc::downgrade(model);
            self.pointer = pointer;
            self.front = front;
            self.owners.extend(front);
        }
    }

    /// Whether a Tab had preselected a different owner before clearing.
    pub(crate) fn clear(&mut self) -> bool {
        let changed = self.index != 0 || self.parts_finished;
        *self = Self::default();
        changed
    }

    pub(crate) fn current(&self) -> Option<Id> {
        self.owners.get(self.index).copied()
    }

    pub(crate) fn advancing_owners(&self) -> bool {
        self.index != 0 || self.parts_finished
    }

    /// Whether an existing chain can hand Tab to another owner when it wraps.
    pub(crate) fn has_alternates(&mut self, candidates: impl FnOnce(Id) -> (Vec<Id>, Vec<PickCandidate>)) -> bool {
        self.expand(candidates);
        self.owners.len() > 1
    }

    /// Give an existing subpart cycle a step on its whole host before passing it on.
    pub(crate) fn finish_parts(&mut self, candidates: impl FnOnce(Id) -> (Vec<Id>, Vec<PickCandidate>)) {
        self.expand(candidates);
        self.parts_finished = self.owners.len() > 1;
    }

    pub(crate) fn advance(&mut self, reverse: bool, candidates: impl FnOnce(Id) -> (Vec<Id>, Vec<PickCandidate>)) {
        if self.pointer.is_none() || self.front.is_none() {
            return;
        }
        self.expand(candidates);
        let count = self.owners.len();
        self.index = if reverse { (self.index + count - 1) % count } else { (self.index + 1) % count };
        self.parts_finished = false;
    }

    fn expand(&mut self, candidates: impl FnOnce(Id) -> (Vec<Id>, Vec<PickCandidate>)) {
        let Some(front) = self.front.filter(|_| !self.expanded) else { return };
        (self.owners, self.geometry) = candidates(front);
        self.expanded = true;
    }

    pub(crate) fn label(&self, model: &Model) -> Option<String> {
        let id = self.current()?;
        let e = model.elements.get(id)?;
        let owner = format!("{} {id}", crate::lang::category(e.category(), false));
        Some(match e {
            Element::Component(c) => format!("{owner} · {} / {}", c.family, c.type_name),
            Element::Nested(n) => format!("{owner} · {} / {}", n.family, n.type_name),
            Element::Level(l) => format!("{owner} · {}", l.name),
            Element::Grid(g) => format!("{owner} · {}", g.name),
            _ => owner,
        })
    }

    pub(crate) fn draw(&self, p: &Painter, at: Pos2, to_screen: impl Fn(P2) -> Pos2) {
        if self.index == 0 {
            return;
        }
        let Some(hit) = self.current().and_then(|id| self.geometry.iter().find(|hit| hit.id == id)) else { return };
        let stroke = Stroke::new(2., canvas_pal().hover);
        if hit.edges.is_empty() {
            p.circle_stroke(at, 6., stroke);
        }
        for [a, b] in &hit.edges {
            p.line_segment([to_screen(*a), to_screen(*b)], stroke);
        }
    }
}
