//! A ground's top as it is kept and handed out: its pieces, and a tree of their boxes in plan, so what lies over a spot of
//! it (a sub-division, a path) meets the few pieces there and not a whole survey's.

use std::collections::HashMap;
use std::ops::Deref;
use std::sync::{Arc, OnceLock};

use super::topo::Piece;
use crate::geom::P2;

/// The box round something in plan: its least x and y, then its greatest.
pub type Box2 = [f64; 4];

/// The box round `ring`: one nothing meets, for none.
pub fn extent(ring: &[P2]) -> Box2 {
    ring.iter().fold([f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY], |b, q| {
        [b[0].min(q.0), b[1].min(q.1), b[2].max(q.0), b[3].max(q.1)]
    })
}

/// Whether two boxes meet, their edges among them.
pub fn meet(a: &Box2, b: &Box2) -> bool {
    a[0] <= b[2] && a[2] >= b[0] && a[1] <= b[3] && a[3] >= b[1]
}

/// How many boxes a node of a [`BoxTree`] holds.
const FAN: usize = 16;

/// Boxes in plan, to be asked which of them meet one: packed in rows across the whole, a node round every [`FAN`] of them,
/// and one round every [`FAN`] of those, up to the one round all.
#[derive(Debug)]
pub(super) struct BoxTree {
    /// The boxes' numbers, in the order the first level's nodes hold them.
    order: Vec<u32>,
    /// The boxes in that order, then each level of nodes over the one before.
    levels: Vec<Vec<Box2>>,
}

impl BoxTree {
    pub(super) fn over(boxes: &[Box2]) -> BoxTree {
        let all = boxes.iter().fold(extent(&[]), |b, x| [b[0].min(x[0]), b[1].min(x[1]), b[2].max(x[2]), b[3].max(x[3])]);
        // Cells about as wide as a node's boxes together, each row taken the other way from the one before.
        let across = ((boxes.len() as f64 / FAN as f64).sqrt().ceil()).clamp(1.0, 32_000.0);
        let cell = |v: f64, lo: f64, hi: f64| if hi > lo { ((v - lo) / (hi - lo) * across).clamp(0.0, across - 1.0) as u64 } else { 0 };
        let mut keyed: Vec<u64> = boxes
            .iter()
            .enumerate()
            .map(|(i, b)| {
                let (x, y) = (cell((b[0] + b[2]) / 2.0, all[0], all[2]), cell((b[1] + b[3]) / 2.0, all[1], all[3]));
                let x = if y % 2 == 0 { x } else { across as u64 - 1 - x };
                ((y * across as u64 + x) << 32) | i as u64
            })
            .collect();
        keyed.sort_unstable();
        let order: Vec<u32> = keyed.into_iter().map(|k| k as u32).collect();
        let mut levels = vec![order.iter().filter_map(|i| boxes.get(*i as usize).copied()).collect::<Vec<Box2>>()];
        while let Some(last) = levels.last().filter(|l| l.len() > 1) {
            let next = last
                .chunks(FAN)
                .map(|c| c.iter().fold(extent(&[]), |b, x| [b[0].min(x[0]), b[1].min(x[1]), b[2].max(x[2]), b[3].max(x[3])]))
                .collect();
            levels.push(next);
        }
        BoxTree { order, levels }
    }

    /// The numbers of the boxes that meet `b`, in order.
    pub(super) fn near(&self, b: &Box2) -> Vec<usize> {
        let mut open: Vec<usize> = vec![0];
        for level in self.levels.iter().rev() {
            // What of this level is open, each node that meets `b` opening the ones under it.
            let last = std::ptr::eq(level, &self.levels[0]);
            open = open
                .into_iter()
                .filter(|i| level.get(*i).is_some_and(|x| meet(x, b)))
                .flat_map(|i| if last { i..i + 1 } else { i * FAN..(i + 1) * FAN })
                .collect();
        }
        let mut found: Vec<usize> = open.into_iter().filter_map(|i| self.order.get(i).map(|n| *n as usize)).collect();
        found.sort_unstable();
        found
    }
}

/// Lines in plan, to be asked whether a place lies on one.
pub(crate) struct Lines {
    tree: BoxTree,
    lines: Vec<(P2, P2)>,
}

impl Lines {
    pub(crate) fn of(lines: Vec<(P2, P2)>) -> Lines {
        Lines { tree: BoxTree::over(&lines.iter().map(|(a, b)| extent(&[*a, *b])).collect::<Vec<_>>()), lines }
    }

    /// Whether `q` lies within `by` of one of them.
    pub(crate) fn pass(&self, q: P2, by: f64) -> bool {
        let near = |(a, b): &(P2, P2)| crate::geom::dist_to_segment(q, *a, *b) <= by;
        // A few are sooner looked at than found.
        if self.lines.len() <= FAN {
            return self.lines.iter().any(near);
        }
        let round = [q.0 - by, q.1 - by, q.0 + by, q.1 + by];
        self.tree.near(&round).into_iter().filter_map(|i| self.lines.get(i)).any(near)
    }
}

/// A top's pieces, shared by whoever asks for them.
#[derive(Debug, Default)]
pub struct Pieces {
    list: Vec<Piece>,
    tree: OnceLock<BoxTree>,
    range: OnceLock<(f64, f64)>,
}

/// Pieces as they are handed out.
pub type Top = Arc<Pieces>;

impl From<Vec<Piece>> for Pieces {
    fn from(list: Vec<Piece>) -> Pieces {
        Pieces { list, ..Pieces::default() }
    }
}

impl Deref for Pieces {
    type Target = [Piece];
    fn deref(&self) -> &[Piece] {
        &self.list
    }
}

impl Pieces {
    /// The pieces whose box meets `b`, each with its place among them all, in their order.
    pub fn near(&self, b: &Box2) -> impl Iterator<Item = (usize, &Piece)> {
        // A few are looked through as quickly as a tree of them is made.
        let found: Vec<usize> = if self.list.len() <= 4 * FAN {
            self.list.iter().enumerate().filter(|(_, (ring, _))| meet(&extent(ring), b)).map(|(i, _)| i).collect()
        } else {
            self.tree.get_or_init(|| BoxTree::over(&self.list.iter().map(|(ring, _)| extent(ring)).collect::<Vec<_>>())).near(b)
        };
        found.into_iter().filter_map(|i| self.list.get(i).map(|p| (i, p)))
    }

    /// Its lowest and its highest, mm: an infinity each way round for none.
    pub fn range(&self) -> (f64, f64) {
        *self.range.get_or_init(|| {
            self.list
                .iter()
                .flat_map(|(ring, plane)| ring.iter().map(move |q| plane.at(*q)))
                .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), z| (lo.min(z), hi.max(z)))
        })
    }
}

/// What was made last, by what it was made of: let go oldest first, past so many of them or past so much of them together,
/// since one ground's may be a million pieces and an undo asks for the one before.
#[derive(Debug)]
pub(crate) struct Recent<T> {
    kept: HashMap<u64, (T, usize, u64)>,
    clock: u64,
    size: usize,
}

impl<T> Default for Recent<T> {
    fn default() -> Self {
        Recent { kept: HashMap::new(), clock: 0, size: 0 }
    }
}

impl<T: Clone> Recent<T> {
    pub(crate) fn get(&mut self, key: u64) -> Option<T> {
        self.clock += 1;
        let (made, _, used) = self.kept.get_mut(&key)?;
        *used = self.clock;
        Some(made.clone())
    }

    /// Keeps `made`, `size` big, with what else fits in `most` of them and `room` together.
    pub(crate) fn put(&mut self, key: u64, made: T, size: usize, most: usize, room: usize) {
        self.clock += 1;
        if let Some((_, was, _)) = self.kept.insert(key, (made, size, self.clock)) {
            self.size -= was;
        }
        self.size += size;
        while self.kept.len() > 1 && (self.kept.len() > most || self.size > room) {
            let Some(oldest) = self.kept.iter().min_by_key(|(_, (_, _, used))| *used).map(|(k, _)| *k) else { return };
            if let Some((_, was, _)) = self.kept.remove(&oldest) {
                self.size -= was;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::walls::Plane;

    #[test]
    fn the_pieces_near_a_box_are_those_every_piece_looked_at_gives() {
        let mut rng = crate::site::scatter::Rng::new(11);
        for n in [0usize, 1, 5, 64, 65, 300, 5_000] {
            let list: Vec<Piece> = (0..n)
                .map(|k| {
                    // Every hundredth a long sliver across the whole.
                    let (x, y) = (rng.unit() * 1e5, rng.unit() * 1e5);
                    let w = if k % 100 == 7 { 1e5 } else { 900.0 };
                    (vec![P2(x, y), P2(x + w, y), P2(x, y + 700.0)], Plane::flat(k as f64))
                })
                .collect();
            let pieces = Pieces::from(list.clone());
            for _ in 0..60 {
                let (x, y) = (rng.unit() * 1.2e5 - 1e4, rng.unit() * 1.2e5 - 1e4);
                let b = [x, y, x + rng.unit() * 2e4, y + rng.unit() * 2e4];
                let found: Vec<usize> = pieces.near(&b).map(|(i, _)| i).collect();
                let every: Vec<usize> = (0..n).filter(|i| meet(&extent(&list[*i].0), &b)).collect();
                assert_eq!(found, every, "{n} pieces, {b:?}");
            }
        }
    }

    #[test]
    fn what_is_kept_is_let_go_oldest_first_by_number_and_by_size() {
        let mut kept: Recent<char> = Recent::default();
        for (k, c) in [(1, 'a'), (2, 'b'), (3, 'c')] {
            kept.put(k, c, 10, 3, 100);
        }
        assert_eq!(kept.get(1), Some('a'));
        kept.put(4, 'd', 10, 3, 100);
        assert_eq!((kept.get(2), kept.get(1)), (None, Some('a')), "the one used longest ago goes");
        kept.put(5, 'e', 95, 3, 100);
        assert_eq!((kept.get(5), kept.kept.len(), kept.size), (Some('e'), 1, 95));
        // One bigger than all the room is kept still: it is what is on the screen.
        kept.put(6, 'f', 500, 3, 100);
        assert_eq!((kept.get(6), kept.kept.len(), kept.size), (Some('f'), 1, 500));
    }

    #[test]
    fn a_place_lies_on_a_line_as_each_line_looked_at_says() {
        let mut rng = crate::site::scatter::Rng::new(9);
        let mut at = |far: f64| P2((rng.unit() * far).round(), (rng.unit() * far).round());
        for n in [0, 5, 300] {
            let lines: Vec<(P2, P2)> = (0..n).map(|_| (at(1000.0), at(1000.0))).collect();
            let found = Lines::of(lines.clone());
            let ends = lines.iter().map(|(a, b)| (*a + *b) * 0.5).collect::<Vec<_>>();
            for q in ends.into_iter().chain((0..2000).map(|_| at(1000.0))) {
                assert_eq!(found.pass(q, 1.0), lines.iter().any(|(a, b)| crate::geom::dist_to_segment(q, *a, *b) <= 1.0));
            }
        }
    }
}
