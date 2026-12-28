//! The lines of one sketch on screen: what is drawn, what is picked, what the last Finish found wrong and the grip being dragged. These are
//! the pieces of the removed egui window's project `Sketch` that a family's sketch uses; the project's own sketch (a floor's
//! boundary, a roof's footprint) is not in Rune yet, and when it comes it should take this module, not a second `sketch.rs`. The lines
//! are in the plane's own axes, in millimetres.

use std::collections::BTreeSet;

use bimcraft_core::family::sketch::MAX_SKETCH;
use bimcraft_core::geom::{self, P2};
use bimcraft_core::sketch::SketchLine;

/// A drag with Modify: a picked line's end, which every line end there follows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Drag {
    Grip(P2),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Lines {
    pub lines: Vec<SketchLine>,
    /// The lines picked with Modify, by their place.
    pub picked: BTreeSet<usize>,
    /// The lines the last Finish named, shown in the error colour until the sketch changes.
    pub wrong: Vec<usize>,
    pub drag: Option<Drag>,
}

/// Whether `x`, on the line through `a` and `b`, lies between them.
fn on(x: P2, a: P2, b: P2) -> bool {
    geom::dist_to_segment(x, a, b) <= 1e-6 * a.dist(b).max(1.0)
}

impl Lines {
    pub fn new(lines: Vec<SketchLine>) -> Lines {
        Lines { lines, ..Lines::default() }
    }

    /// The line nearest `p`, within `reach` mm of it.
    pub fn line_at(&self, p: P2, reach: f64) -> Option<usize> {
        self.lines
            .iter()
            .enumerate()
            .map(|(i, l)| (i, l.dist(p)))
            .filter(|(_, d)| *d <= reach)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(i, _)| i)
    }

    /// The end of a picked line within `reach` mm of `p`: a grip.
    pub fn grip_at(&self, p: P2, reach: f64) -> Option<P2> {
        self.picked
            .iter()
            .filter_map(|&i| self.lines.get(i))
            .flat_map(|l| l.curve.handles())
            .filter(|q| q.dist(p) <= reach)
            .min_by(|a, b| a.dist(p).total_cmp(&b.dist(p)))
    }

    /// The handle at `from` dragged to `to`: the lines joined there, and those at the ends of an arch it moves, stay joined. A place that is no number moves nothing.
    pub fn move_end(&mut self, from: P2, to: P2) {
        if !(from.is_finite() && to.is_finite()) {
            return;
        }
        let curves = self.dragged(from, to);
        for (l, c) in self.lines.iter_mut().zip(curves) {
            l.curve = c;
        }
        self.wrong.clear();
    }

    /// The lines' curves with the handle at `from` dragged to `to`: what a drag shows before it is let go.
    pub fn dragged(&self, from: P2, to: P2) -> Vec<bimcraft_core::curves::Curve> {
        let curves: Vec<_> = self.lines.iter().map(|l| l.curve.clone()).collect();
        bimcraft_core::draw::drag(&curves, from, to)
    }

    /// The lines a box between `a` and `b` (plane points) takes: wholly inside it, or, `crossing`, touched by it too.
    pub fn in_box(&self, a: P2, b: P2, crossing: bool) -> Vec<usize> {
        let (lo, hi) = (P2(a.0.min(b.0), a.1.min(b.1)), P2(a.0.max(b.0), a.1.max(b.1)));
        let inside = |p: P2| p.0 >= lo.0 && p.0 <= hi.0 && p.1 >= lo.1 && p.1 <= hi.1;
        let corners = [lo, P2(hi.0, lo.1), hi, P2(lo.0, hi.1)];
        let touches = |pts: &[P2]| {
            pts.iter().any(|p| inside(*p))
                || pts.windows(2).any(|w| {
                    geom::ring_edges(&corners)
                        .any(|(c, d)| geom::line_intersection(w[0], w[1], c, d).is_some_and(|x| on(x, w[0], w[1]) && on(x, c, d)))
                })
        };
        self.lines
            .iter()
            .enumerate()
            .filter(|(_, l)| {
                let pts = l.points();
                if crossing { touches(&pts) } else { pts.iter().all(|p| inside(*p)) }
            })
            .map(|(i, _)| i)
            .collect()
    }

    /// A line added, unless it is too short to be one, is out of range, or the sketch is full: its place.
    pub fn add(&mut self, l: SketchLine) -> Option<usize> {
        if self.lines.len() < MAX_SKETCH && l.curve.check("").is_ok() {
            self.lines.push(l);
            self.changed();
            return Some(self.lines.len() - 1);
        }
        None
    }

    /// The lines changed: what was picked and what was found wrong no longer stand.
    pub fn changed(&mut self) {
        self.picked.clear();
        self.wrong.clear();
    }

    /// The lines at `drop` taken out.
    pub fn remove(&mut self, drop: &BTreeSet<usize>) {
        let mut i = 0;
        self.lines.retain(|_| {
            i += 1;
            !drop.contains(&(i - 1))
        });
        self.changed();
    }

    /// Delete: the lines picked taken out.
    pub fn delete_picked(&mut self) {
        let picked = std::mem::take(&mut self.picked);
        self.remove(&picked);
    }
}
