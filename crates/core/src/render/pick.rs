//! Where a drawing's primitives are, for picking: a grid of their boxes, made once for a drawing when it is first picked from.
//! A pick looks at the primitives near the point alone, in the order they are drawn, so it finds what looking at all of them
//! finds. A storey of the 100-storey tower draws 70,000 primitives, and the window picks under the pointer at every frame.

use std::collections::HashMap;

use super::*;

/// A cell of the grid, px on a side.
const CELL: f32 = 64.0;
/// The most cells a primitive's box goes in: one bigger (a floor's fill across the plan) is looked at by every pick.
const MAX_CELLS: i64 = 64;

/// A drawing's primitives by the cells of their boxes. A box is of what each primitive paints, grown by half its line's width.
#[derive(Default)]
pub(crate) struct Grid {
    /// How many primitives it was made of: a drawing is picked from once it is finished, and a twin in tests holds it to that.
    len: usize,
    cells: HashMap<(i64, i64), Vec<u32>>,
    /// Those in too many cells, or with no finite box: near every point.
    wide: Vec<u32>,
    boxes: Vec<[f32; 4]>,
}

impl Grid {
    pub(crate) fn of(d: &Drawing) -> Grid {
        let mut g = Grid { len: d.prims.len(), boxes: Vec::with_capacity(d.prims.len()), ..Grid::default() };
        for (i, prim) in d.prims.iter().enumerate() {
            let b = bounds(prim);
            g.boxes.push(b);
            let Ok(i) = u32::try_from(i) else { continue };
            // Lettering isn't picked; what has no box is.
            if b[0] > b[2] {
                continue;
            }
            let c = [b[0] / CELL, b[1] / CELL, b[2] / CELL, b[3] / CELL].map(|v| v.floor());
            if !c.iter().all(|v| v.is_finite() && v.abs() < 1e9) {
                g.wide.push(i);
                continue;
            }
            let [x0, y0, x1, y1] = c.map(|v| v as i64);
            if (x1 - x0 + 1) * (y1 - y0 + 1) > MAX_CELLS {
                g.wide.push(i);
                continue;
            }
            for x in x0..=x1 {
                for y in y0..=y1 {
                    g.cells.entry((x, y)).or_default().push(i);
                }
            }
        }
        g
    }

    /// Whether it was made of a drawing of `len` primitives.
    pub(crate) fn of_len(&self, len: usize) -> bool {
        self.len == len
    }

    /// The primitives whose boxes come within `tol` px of `at`, in the order they are drawn.
    pub(crate) fn near(&self, at: (f32, f32), tol: f32) -> Vec<usize> {
        self.within(at, at, tol)
    }

    /// The primitives whose boxes come within `tol` px of the box between `a` and `b`, in the order they are drawn.
    pub(crate) fn within(&self, a: (f32, f32), b: (f32, f32), tol: f32) -> Vec<usize> {
        let r = tol.max(0.0) + 1.0;
        let (lo, hi) = ((a.0.min(b.0), a.1.min(b.1)), (a.0.max(b.0), a.1.max(b.1)));
        let reach = |b: &[f32; 4]| b[0] - r <= hi.0 && lo.0 <= b[2] + r && b[1] - r <= hi.1 && lo.1 <= b[3] + r;
        let c = [(lo.0 - r) / CELL, (lo.1 - r) / CELL, (hi.0 + r) / CELL, (hi.1 + r) / CELL].map(|v| v.floor());
        let mut out: Vec<u32> = self.wide.clone();
        let few = |c: &[f32; 4]| f64::from(c[2] - c[0] + 1.0) * f64::from(c[3] - c[1] + 1.0) <= self.len.max(64) as f64;
        if c.iter().all(|v| v.is_finite() && v.abs() < 1e9) && few(&c) {
            let [x0, y0, x1, y1] = c.map(|v| v as i64);
            for x in x0..=x1 {
                for y in y0..=y1 {
                    out.extend(
                        self.cells.get(&(x, y)).into_iter().flatten().copied().filter(|i| self.boxes.get(*i as usize).is_some_and(reach)),
                    );
                }
            }
        } else {
            out.extend(0..u32::try_from(self.len).unwrap_or(u32::MAX));
        }
        out.sort_unstable();
        out.dedup();
        out.into_iter().map(|i| i as usize).collect()
    }
}

/// The box of what `prim` paints, px: `[x0, y0, x1, y1]`, a line's grown by half its width; an empty one (`x0 > x1`) for
/// lettering, which nothing picks.
pub(crate) fn bounds(prim: &Prim) -> [f32; 4] {
    let mut b = [f32::INFINITY, f32::INFINITY, f32::NEG_INFINITY, f32::NEG_INFINITY];
    let mut add = |(x, y): (f32, f32), grow: f32| {
        b = [b[0].min(x - grow), b[1].min(y - grow), b[2].max(x + grow), b[3].max(y + grow)];
    };
    for p in prim.paint() {
        match p {
            Prim::Fill { rings, .. } => rings.iter().flatten().for_each(|q| add(*q, 0.0)),
            Prim::Line { pts, width, .. } => pts.iter().for_each(|q| add(*q, width.abs() / 2.0)),
            Prim::Image { at, width, height, .. } => {
                add(*at, 0.0);
                add((at.0 + *width as f32, at.1 + *height as f32), 0.0);
            }
            Prim::Text { .. } => {}
        }
    }
    // A point that isn't finite has a box that is nowhere and everywhere: near every pick.
    if b.iter().any(|v| v.is_nan()) || (b[0] <= b[2] && !b.iter().all(|v| v.is_finite())) {
        return [f32::NEG_INFINITY, f32::NEG_INFINITY, f32::INFINITY, f32::INFINITY];
    }
    b
}

impl Drawing {
    /// How long element `id` is on the screen, px: the longer side of the box round what is drawn of it; 0 for one that isn't.
    pub fn span(&self, id: Id) -> f32 {
        let mut b = [f32::INFINITY, f32::INFINITY, f32::NEG_INFINITY, f32::NEG_INFINITY];
        for (prim, _) in self.prims.iter().zip(&self.owners).filter(|(_, o)| **o == Some(id)) {
            let c = bounds(prim);
            b = [b[0].min(c[0]), b[1].min(c[1]), b[2].max(c[2]), b[3].max(c[3])];
        }
        (b[2] - b[0]).max(b[3] - b[1]).max(0.0)
    }
}
