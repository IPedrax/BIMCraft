//! A selected wall's temporary dimension made a permanent one: whether a plan has it already, and where its line stands clear
//! of the walls that meet the wall there, its numbers and all.

use super::{Habit, Stand};
use crate::geom::P2;
use crate::ids::Key;
use crate::model::{DimKind, Element, Id, Model, Reference, TOL};

/// The gap a permanent dimension keeps from a wall, mm of paper: its line on the side its numbers aren't, and its numbers.
const LINE_GAP: f64 = 3.0;
const TEXT_GAP: f64 = 1.5;

impl Model {
    /// A point of the line of an aligned or linear dimension plan `view` shows, or its `ceiling` plan, that measures from `a` to
    /// `b` with nothing between them.
    pub fn dimension_between(&self, view: impl Key, ceiling: bool, a: &Reference, b: &Reference) -> Option<P2> {
        self.lookup().referrers(&a.id).filter_map(|x| self.elements.get(x)).find_map(|e| match e {
            Element::Dimension(d) if matches!(d.kind, DimKind::Aligned | DimKind::Linear) && self.annotation_in(e, view, ceiling) => {
                let stations = self.stations(d).1;
                let mut pairs = stations.iter().zip(stations.iter().skip(1)).map(|(x, y)| (x.2, y.2));
                pairs.any(|(x, y)| (x, y) == (*a, *b) || (x, y) == (*b, *a)).then_some(d.at)
            }
            _ => None,
        })
    }

    /// The room a new aligned dimension along `u` wants beside its line at 1:`scale`, mm: against `n`, a way square to it, and
    /// along `n`. Its numbers stand on one side, the left of its line, which runs east, or north.
    pub fn dimension_room(&self, u: P2, n: P2, scale: f64) -> (f64, f64) {
        let look = self.dimension_types.get(&self.dimension_type_for_new(DimKind::Aligned)).cloned().unwrap_or_default();
        let (line, text) = (LINE_GAP * scale, (look.text_offset + look.text_size + TEXT_GAP) * scale);
        let u = if u.0 < -1e-6 || (u.0.abs() <= 1e-6 && u.1 < 0.0) { u * -1.0 } else { u };
        if n.dot(u.perp()) > 0.0 { (line, text) } else { (text, line) }
    }

    /// How far along straight wall `id` from its middle a dimension across it, to its `left` or its right, stands clear of the
    /// walls that meet it there: the nearest to `s` with `room` free before it and after it. `s` where there is no such place.
    pub fn clear_along(&self, id: Id, left: bool, s: f64, room: (f64, f64)) -> f64 {
        let Some(stand) = self.wall(id).and_then(|w| Stand::of(self, w)) else { return s };
        let chains = self.wall_chains(id, &Habit::default());
        let Some(stations) = chains.iter().find(|c| c.both || c.left == left).and_then(|c| self.chain_stations(id, c)) else { return s };
        // The stretches between the walls: from one station to the next, unless both are of one wall.
        let free = stations.iter().zip(stations.iter().skip(1)).filter(|(a, b)| a.part != b.part);
        free.filter_map(|(a, b)| {
            let (from, to) = (stand.along(a.on) + room.0, stand.along(b.on) - room.1);
            (from <= to + TOL).then(|| s.clamp(from.min(to), to))
        })
        .min_by(|a, b| (a - s).abs().total_cmp(&(b - s).abs()))
        .unwrap_or(s)
    }
}
