//! A curtain wall whose grid doesn't fill a rectangle of its face: one with its profile edited, one attached at its top or its
//! base, or one whose pattern is turned or staggered. Its grid's region on the face ([`Region`], `along` and `up` mm from its
//! start and its base) is its profile, less what lies over what its top is attached to or under what its base is; the two
//! together are one region. Along each of the region's edges stands a border mullion ([`Address::Edge`]), the corners where two
//! meet mitred; the panels and the mullions inside are cut back to them ([`Region::inset`]), so a panel the region cuts is a
//! triangle or whatever shape it leaves, drawn from its own face ([`super::Shape::face`]).
//!
//! A turned or staggered pattern is laid by [`free`]: its columns and rows in the pattern's own frame, turned `angle` degrees
//! from the wall's run, each row's columns shifted `row_offset` mm on from the row below (a brick bond), or each column's rows
//! `column_offset` mm up from the column before it. Turned 45° with square modules, its panels are diamonds.

use std::collections::HashMap;

use crate::geom::{self, P2};

use super::{Address, CurtainLayout, Direction, MullionPick, Span, divide};

/// What a face's piece smaller than this is: none, mm².
const SLIVER: f64 = 100.0;
/// How close two points are one, mm.
const NEAR: f64 = 1e-4;

/// A region of a wall's face, `along` and `up`: its outline counter-clockwise and its holes clockwise.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Region {
    pub outline: Vec<P2>,
    pub holes: Vec<Vec<P2>>,
}

impl Region {
    /// A region from rings of either way round, the first its outline and the rest holes.
    pub fn of(rings: &[Vec<P2>]) -> Region {
        let turned = |r: &Vec<P2>, ccw: bool| {
            let mut r = r.clone();
            if (geom::area(&r) > 0.0) != ccw {
                r.reverse();
            }
            r
        };
        let mut it = rings.iter();
        let outline = it.next().map(|r| turned(r, true)).unwrap_or_default();
        Region { outline, holes: it.map(|r| turned(r, false)).filter(|r| r.len() >= 3).collect() }
    }

    /// A rectangle.
    pub fn rect(u0: f64, u1: f64, v0: f64, v1: f64) -> Region {
        Region { outline: vec![P2(u0, v0), P2(u1, v0), P2(u1, v1), P2(u0, v1)], holes: Vec::new() }
    }

    /// Its outline and then its holes.
    pub fn rings(&self) -> impl Iterator<Item = &Vec<P2>> {
        std::iter::once(&self.outline).chain(&self.holes)
    }

    pub fn is_empty(&self) -> bool {
        self.outline.len() < 3 || geom::area(&self.outline) <= 0.0
    }

    /// Its area, less its holes'.
    pub fn area(&self) -> f64 {
        geom::area(&self.outline) + self.holes.iter().map(|h| geom::area(h)).sum::<f64>()
    }

    /// Whether `p` is inside it: in its outline, in none of its holes.
    pub fn contains(&self, p: P2) -> bool {
        geom::contains(&self.outline, p) && !self.holes.iter().any(|h| geom::contains(h, p))
    }

    /// The box round it: from, to.
    pub fn bounds(&self) -> (P2, P2) {
        self.outline.iter().fold((P2(f64::INFINITY, f64::INFINITY), P2(f64::NEG_INFINITY, f64::NEG_INFINITY)), |(lo, hi), p| {
            (P2(lo.0.min(p.0), lo.1.min(p.1)), P2(hi.0.max(p.0), hi.1.max(p.1)))
        })
    }

    /// Its edges, each with its ring (0 the outline, then the holes) and its place in it.
    pub fn edges(&self) -> impl Iterator<Item = (usize, usize, P2, P2)> + '_ {
        self.rings().enumerate().flat_map(|(k, r)| geom::ring_edges(r).enumerate().map(move |(i, (a, b))| (k, i, a, b)))
    }

    /// Each edge moved into it by its width (`widths[ring][edge]`; none or 0 leaves it), the corners where they meet: what's left
    /// between the border mullions. A ring that turns inside out, too narrow for them, goes: the outline taking the region with it.
    pub fn inset(&self, widths: &[Vec<f64>]) -> Region {
        let width = |k: usize, i: usize| widths.get(k).and_then(|w| w.get(i)).copied().unwrap_or(0.0);
        let moved = |k: usize, r: &[P2]| -> Option<Vec<P2>> {
            let out = inset_ring(r, &|i| width(k, i));
            // The same way round, and no edge turned back on itself.
            let kept = (geom::area(&out) > 0.0) == (geom::area(r) > 0.0)
                && geom::ring_edges(&out).zip(geom::ring_edges(r)).all(|((a, b), (c, d))| (b - a).dot(d - c) >= 0.0);
            kept.then_some(out)
        };
        let Some(outline) = moved(0, &self.outline) else { return Region::default() };
        let holes = self.holes.iter().enumerate().filter_map(|(k, h)| moved(k + 1, h)).collect();
        Region { outline, holes }
    }

    /// The border mullions' faces: for each edge `widths` gives one, the strip between it and where [`Region::inset`] moved it,
    /// counter-clockwise, with its ring and its place.
    pub fn strips(&self, inner: &Region, widths: &[Vec<f64>]) -> Vec<(usize, usize, Vec<P2>)> {
        let mut out = Vec::new();
        let inner_rings: Vec<Option<&Vec<P2>>> = std::iter::once(Some(&inner.outline).filter(|r| !r.is_empty()))
            .chain((0..self.holes.len()).map(|k| inner.holes.get(k)))
            .collect();
        for (k, ring) in self.rings().enumerate() {
            let w = |i: usize| widths.get(k).and_then(|w| w.get(i)).copied().unwrap_or(0.0);
            // Moved by its own widths even where the inside has gone, so a border still stands round a narrow region.
            let moved = inner_rings.get(k).copied().flatten().filter(|r| r.len() == ring.len()).cloned();
            let moved = moved.unwrap_or_else(|| inset_ring(ring, &w));
            let n = ring.len();
            for i in 0..n {
                if w(i) <= 0.0 {
                    continue;
                }
                let j = (i + 1) % n;
                let mut q = vec![ring[i], ring[j], moved[j], moved[i]];
                if geom::area(&q) < 0.0 {
                    q.reverse();
                }
                if geom::area(&q) > SLIVER {
                    out.push((k, i, q));
                }
            }
        }
        out
    }

    /// What of `ring`, a convex ring counter-clockwise, lies in it: pieces of an outline and holes. `ring` whole when it's
    /// inside, nothing when it's outside.
    pub fn clip(&self, ring: &[P2]) -> Vec<Region> {
        let (lo, hi) = ring.iter().fold((P2(f64::INFINITY, f64::INFINITY), P2(f64::NEG_INFINITY, f64::NEG_INFINITY)), |(lo, hi), p| {
            (P2(lo.0.min(p.0), lo.1.min(p.1)), P2(hi.0.max(p.0), hi.1.max(p.1)))
        });
        let near = |a: P2, b: P2| {
            a.0.max(b.0) >= lo.0 - NEAR && a.0.min(b.0) <= hi.0 + NEAR && a.1.max(b.1) >= lo.1 - NEAR && a.1.min(b.1) <= hi.1 + NEAR
        };
        let mine: Vec<(P2, P2)> = self.edges().filter(|(_, _, a, b)| near(*a, *b)).map(|(_, _, a, b)| (a, b)).collect();
        // Nothing of its edges crosses the ring's: all in or all out.
        let theirs: Vec<(P2, P2)> = geom::ring_edges(ring).collect();
        let touches = mine.iter().any(|(a, b)| {
            geom::contains(ring, *a)
                || geom::contains(ring, *b)
                || theirs.iter().any(|(c, d)| geom::crossing(*a, *b, *c, *d).is_some() || geom::dist_to_segment(*a, *c, *d) < NEAR)
        });
        if !touches {
            let inside = self.contains(geom::centroid(ring));
            return if inside { vec![Region { outline: ring.to_vec(), holes: Vec::new() }] } else { Vec::new() };
        }
        let segs: Vec<(P2, P2)> = theirs.iter().copied().chain(mine).collect();
        pieces(&geom::faces(&segs, NEAR), |p| geom::contains(ring, p) && self.contains(p))
    }

    /// What lies in both it and `other`, in pieces.
    pub fn intersect(&self, other: &Region) -> Vec<Region> {
        let segs: Vec<(P2, P2)> = self.edges().chain(other.edges()).map(|(_, _, a, b)| (a, b)).collect();
        pieces(&geom::faces(&segs, NEAR), |p| self.contains(p) && other.contains(p))
    }
}

/// `ring` with edge `i` moved `width(i)` to its left (into a counter-clockwise outline, out of a clockwise hole), its corners
/// where the moved edges meet: on the moved edge where two run on in line.
fn inset_ring(ring: &[P2], width: &dyn Fn(usize) -> f64) -> Vec<P2> {
    let n = ring.len();
    let moved = |i: usize| {
        let (a, b) = (ring[i % n], ring[(i + 1) % n]);
        let shift = (b - a).unit().perp() * width(i % n);
        (a + shift, b + shift)
    };
    (0..n)
        .map(|i| {
            let ((a, b), (c, d)) = (moved(i + n - 1), moved(i));
            if geom::parallel(a, b, c, d) { c } else { geom::line_intersection(a, b, c, d).unwrap_or(c) }
        })
        .collect()
}

/// The bounded faces of an arrangement `keep` keeps, by a point inside each, each with the rings of the pieces inside it as
/// its holes.
fn pieces(faces: &[Vec<P2>], keep: impl Fn(P2) -> bool) -> Vec<Region> {
    let mut all: Vec<Region> = Vec::new();
    let mut outer: Vec<&Vec<P2>> = Vec::new();
    for f in faces {
        let a = geom::area(f);
        if a < 0.0 {
            outer.push(f);
        } else if a > SLIVER {
            all.push(Region { outline: f.clone(), holes: Vec::new() });
        }
    }
    // A piece's outline wholly inside a face is a hole in it: the smallest such. Its own faces have it on their edges.
    for ring in outer {
        let Some(first) = ring.first().copied() else { continue };
        let within = |r: &Region| {
            geom::contains(&r.outline, first) && geom::ring_edges(&r.outline).all(|(a, b)| geom::dist_to_segment(first, a, b) > NEAR)
        };
        if let Some(r) = all.iter_mut().filter(|r| within(r)).min_by(|a, b| geom::area(&a.outline).total_cmp(&geom::area(&b.outline))) {
            r.holes.push(ring.clone());
        }
    }
    all.into_iter().filter(|r| keep(inside_point(r))).collect()
}

/// A point inside a region, clear of its holes: the middle of its largest triangle.
fn inside_point(r: &Region) -> P2 {
    let middle = |[a, b, c]: [P2; 3]| P2((a.0 + b.0 + c.0) / 3.0, (a.1 + b.1 + c.1) / 3.0);
    let largest = |tris: Vec<[P2; 3]>| tris.into_iter().max_by(|a, b| geom::area(a).total_cmp(&geom::area(b))).map(middle);
    let found = if r.holes.is_empty() {
        let tri = |t: &[usize; 3]| t.map(|i| r.outline.get(i).copied().unwrap_or_default());
        largest(geom::triangulate(&r.outline).iter().map(tri).collect())
    } else {
        crate::triangulation::constrained(&r.outline, &r.holes, &[], &[])
            .ok()
            .and_then(|t| largest(t.triangles.iter().map(|k| k.map(|i| t.points.get(i).copied().unwrap_or_default())).collect()))
    };
    found.unwrap_or_else(|| geom::centroid(&r.outline))
}

/// Which of a pattern's borders an edge from `a` to `b` of a region (its inside on the left) takes: the one it faces.
pub(crate) fn border_of(l: &CurtainLayout, a: P2, b: P2) -> Option<&MullionPick> {
    let out = (b - a).unit().perp() * -1.0;
    let borders = &l.borders;
    let pick = if out.0.abs() > out.1.abs() {
        if out.0 < 0.0 { &borders.left } else { &borders.right }
    } else if out.1 < 0.0 {
        &borders.bottom
    } else {
        &borders.top
    };
    pick.as_ref()
}

/// A rectangle's corners turned `angle` radians about the face's origin: `[u0, u1, v0, v1]` in the pattern's frame, on the face.
pub(crate) fn turned(rect: [f64; 4], angle: f64) -> Vec<P2> {
    let (s, c) = angle.sin_cos();
    let [u0, u1, v0, v1] = rect;
    [P2(u0, v0), P2(u1, v0), P2(u1, v1), P2(u0, v1)].into_iter().map(|p| P2(p.0 * c - p.1 * s, p.0 * s + p.1 * c)).collect()
}

/// A part of a turned or staggered pattern before it's cut to the region: where it is, in the pattern's frame
/// (`[u0, u1, v0, v1]`), and what.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Raw {
    pub address: Address,
    pub mullion: bool,
    pub type_name: String,
    pub rect: [f64; 4],
}

/// The spans a direction lays over `from..to` of the pattern's frame, shifted `shift` mm on, cut where they'd pass either
/// end. The spans keep their names, so a part keeps its place whatever the shift.
pub(crate) fn shifted(d: &Direction, from: f64, to: f64, shift: f64) -> Vec<Span> {
    let module: f64 = d.segments.iter().sum();
    let length = to - from;
    if !(module > 0.0 && length > 0.0) {
        return Vec::new();
    }
    let s = shift.rem_euclid(module);
    let moved = |spans: Vec<Span>, by: f64| -> Vec<Span> {
        spans
            .into_iter()
            .filter_map(|mut x| {
                let (a, b) = (x.from + by, x.to + by);
                if b <= from + super::SAME || a >= to - super::SAME {
                    return None;
                }
                x.whole &= a >= from - super::SAME && b <= to + super::SAME;
                (x.from, x.to) = (a.max(from), b.min(to));
                Some(x)
            })
            .collect()
    };
    if s < super::SAME || module - s < super::SAME {
        return moved(divide(d, length), from);
    }
    // Laid over a module more, from a module before, and moved on by the shift.
    moved(divide(d, length + module), from + s - module)
}

/// How a turned or staggered pattern divides a region whose box, in the pattern's own frame, is `lo` to `hi`: the rows, and each
/// row's columns.
pub(crate) fn rows_and_columns(l: &CurtainLayout, lo: P2, hi: P2) -> (Vec<Span>, Vec<Vec<Span>>) {
    let rows = divide(&l.rows, hi.1 - lo.1).into_iter().map(|r| Span { from: r.from + lo.1, to: r.to + lo.1, ..r }).collect::<Vec<_>>();
    let columns = rows.iter().map(|r| shifted(&l.columns, lo.0, hi.0, r.index as f64 * l.row_offset)).collect();
    (rows, columns)
}

/// What a turned or staggered pattern lays over a region whose box in its own frame is `lo` to `hi`, before it's cut to it: each
/// mullion inside (none on the box's edges, where the region's borders stand) and each panel, cut back to the mullions round it.
/// `edits`: the types a wall's parts take apart from the pattern's. With every place it lays, a part there or none.
pub(crate) fn free(
    l: &CurtainLayout,
    lo: P2,
    hi: P2,
    width_of: &dyn Fn(&str) -> f64,
    edits: &HashMap<Address, Option<&str>>,
) -> (Vec<Span>, Vec<Vec<Span>>, Vec<Raw>, Vec<Address>) {
    if l.column_offset != 0.0 && l.row_offset == 0.0 {
        // Its columns staggered: its rows' way laid as columns, and turned back.
        let t = transposed(l);
        let theirs: HashMap<Address, Option<&str>> = edits.iter().map(|(a, v)| (swapped(*a), *v)).collect();
        let (rows, columns, laid, places) = free(&t, P2(lo.1, lo.0), P2(hi.1, hi.0), width_of, &theirs);
        let laid = laid.into_iter().map(|x| Raw { address: swapped(x.address), rect: [x.rect[2], x.rect[3], x.rect[0], x.rect[1]], ..x });
        let places = places.into_iter().map(swapped).collect();
        return (columns.into_iter().next().unwrap_or_default(), vec![rows], laid.collect(), places);
    }
    let (rows, columns) = rows_and_columns(l, lo, hi);
    let mut out = Vec::new();
    let mut places = Vec::new();
    let pick = |at: Address, p: Option<&MullionPick>| -> Option<String> {
        edits.get(&at).copied().unwrap_or(p.map(|x| x.type_name.as_str())).map(String::from)
    };
    // Which way runs through where they cross: the rows' when the columns are staggered, the columns' when the rows are.
    let rows_win = l.column_offset == 0.0 && (l.row_offset != 0.0 || l.continuous != super::Continuous::Vertical);
    // The horizontal mullions: along the line at each row's bottom but the first, in that row's columns.
    let mut along_rows: Vec<Vec<(f64, f64, f64)>> = vec![Vec::new(); rows.len()];
    for (j, r) in rows.iter().enumerate().skip(1) {
        for c in columns.get(j).into_iter().flatten() {
            let at = Address::Horizontal { column: c.index, row: r.index };
            places.push(at);
            let p = l.horizontal.get(r.seg).and_then(|x| x.get(c.seg)).and_then(Option::as_ref);
            let Some(name) = pick(at, p) else { continue };
            let w = width_of(&name);
            if w <= 0.0 {
                continue;
            }
            along_rows[j].push((c.from, c.to, w));
            out.push(Raw { address: at, mullion: true, type_name: name, rect: [c.from, c.to, r.from - w / 2.0, r.from + w / 2.0] });
        }
    }
    // The vertical mullions: along the line at each column's start but the first, in its row.
    let mut along_columns: Vec<Vec<(f64, f64)>> = vec![Vec::new(); rows.len()];
    for (j, r) in rows.iter().enumerate() {
        let cols = columns.get(j).map_or(&[][..], Vec::as_slice);
        for c in cols.iter().skip(1) {
            let at = Address::Vertical { column: c.index, row: r.index };
            places.push(at);
            let p = l.vertical.get(r.seg).and_then(|x| x.get(c.seg)).and_then(Option::as_ref);
            let Some(name) = pick(at, p) else { continue };
            let w = width_of(&name);
            if w <= 0.0 {
                continue;
            }
            along_columns[j].push((c.from, w));
            let (mut v0, mut v1) = (r.from, r.to);
            if rows_win {
                let half =
                    |k: usize| along_rows.get(k).and_then(|x| x.iter().find(|h| h.0 <= c.from && c.from <= h.1)).map_or(0.0, |h| h.2 / 2.0);
                v0 += half(j);
                v1 -= half(j + 1);
            }
            out.push(Raw { address: at, mullion: true, type_name: name, rect: [c.from - w / 2.0, c.from + w / 2.0, v0, v1] });
        }
    }
    if !rows_win {
        // The columns' run through: each horizontal stops at the verticals' faces either side.
        for m in out.iter_mut().filter(|x| matches!(x.address, Address::Horizontal { .. })) {
            let Address::Horizontal { row, .. } = m.address else { continue };
            let Some(j) = rows.iter().position(|r| r.index == row) else { continue };
            for k in [j.saturating_sub(1), j] {
                for &(x, w) in along_columns.get(k).into_iter().flatten() {
                    if (x - m.rect[0]).abs() < super::SAME {
                        m.rect[0] = m.rect[0].max(x + w / 2.0);
                    }
                    if (x - m.rect[1]).abs() < super::SAME {
                        m.rect[1] = m.rect[1].min(x - w / 2.0);
                    }
                }
            }
        }
    }
    // The panels, each cut back to the mullions round it.
    for (j, r) in rows.iter().enumerate() {
        for c in columns.get(j).into_iter().flatten() {
            let at = Address::Cell { column: c.index, row: r.index };
            places.push(at);
            let given = l.panels.get(r.seg).and_then(|x| x.get(c.seg)).and_then(|n| n.as_deref());
            let Some(name) = edits.get(&at).copied().unwrap_or(given) else { continue };
            let side = |x: f64| along_columns[j].iter().find(|v| (v.0 - x).abs() < super::SAME).map_or(0.0, |v| v.1 / 2.0);
            let line = |k: usize, u: f64| {
                along_rows.get(k).and_then(|x| x.iter().filter(|h| h.0 < c.to && c.from < h.1).map(|h| h.2).reduce(f64::max)).map_or(
                    0.0,
                    |w| {
                        let _ = u;
                        w / 2.0
                    },
                )
            };
            let rect = [c.from + side(c.from), c.to - side(c.to), r.from + line(j, c.from), r.to - line(j + 1, c.from)];
            if rect[1] > rect[0] && rect[3] > rect[2] {
                out.push(Raw { address: at, mullion: false, type_name: name.to_string(), rect });
            }
        }
    }
    (rows, columns, out, places)
}

/// A pattern with its columns and rows changing places.
fn transposed(l: &CurtainLayout) -> CurtainLayout {
    fn flip<T: Clone>(grid: &[Vec<T>]) -> Vec<Vec<T>> {
        let n = grid.first().map_or(0, Vec::len);
        (0..n).map(|c| grid.iter().filter_map(|row| row.get(c).cloned()).collect()).collect()
    }
    let b = &l.borders;
    CurtainLayout {
        columns: l.rows.clone(),
        rows: l.columns.clone(),
        panels: flip(&l.panels),
        vertical: flip(&l.horizontal),
        horizontal: flip(&l.vertical),
        borders: super::Borders { left: b.bottom.clone(), right: b.top.clone(), bottom: b.left.clone(), top: b.right.clone() },
        continuous: match l.continuous {
            super::Continuous::Vertical => super::Continuous::Horizontal,
            super::Continuous::Horizontal => super::Continuous::Vertical,
        },
        row_offset: l.column_offset,
        column_offset: 0.0,
        ..l.clone()
    }
}

/// A place with its column and row changing places, as [`transposed`] lays it.
fn swapped(a: Address) -> Address {
    match a {
        Address::Cell { column, row } => Address::Cell { column: row, row: column },
        Address::Vertical { column, row } => Address::Horizontal { column: row, row: column },
        Address::Horizontal { column, row } => Address::Vertical { column: row, row: column },
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn square() -> Region {
        Region::rect(0.0, 3000.0, 0.0, 3000.0)
    }

    #[test]
    fn a_cell_inside_is_itself_and_outside_nothing() {
        let r = square();
        let cell = Region::rect(100.0, 900.0, 100.0, 900.0).outline;
        assert_eq!(r.clip(&cell), vec![Region { outline: cell.clone(), holes: vec![] }]);
        assert!(r.clip(&Region::rect(4000.0, 5000.0, 0.0, 1000.0).outline).is_empty());
    }

    #[test]
    fn a_gable_cuts_a_cell_into_what_lies_under_its_slope() {
        // A gable: up 3000 at the eaves, 4500 at the ridge.
        let r = Region::of(&[vec![P2(0.0, 0.0), P2(3000.0, 0.0), P2(3000.0, 3000.0), P2(1500.0, 4500.0), P2(0.0, 3000.0)]]);
        let cell = Region::rect(0.0, 1000.0, 3000.0, 4000.0).outline;
        let got = r.clip(&cell);
        assert_eq!(got.len(), 1);
        // A triangle under the slope: 1000 along, rising 1000.
        assert!((got[0].area() - 500_000.0).abs() < 1.0, "{got:?}");
        assert_eq!(geom::corners(&got[0].outline).len(), 3);
    }

    #[test]
    fn a_hole_inside_a_cell_is_a_hole_in_its_piece_and_one_across_it_cuts_it() {
        let r = Region::of(&[square().outline, Region::rect(400.0, 600.0, 400.0, 600.0).outline]);
        let got = r.clip(&Region::rect(0.0, 1000.0, 0.0, 1000.0).outline);
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].holes.len(), 1);
        assert!((got[0].area() - (1_000_000.0 - 40_000.0)).abs() < 1.0, "{got:?}");
        // Across the cell's edge.
        let r = Region::of(&[square().outline, Region::rect(800.0, 1200.0, 400.0, 600.0).outline]);
        let got = r.clip(&Region::rect(0.0, 1000.0, 0.0, 1000.0).outline);
        assert_eq!(got.len(), 1);
        assert!(got[0].holes.is_empty());
        assert!((got[0].area() - (1_000_000.0 - 40_000.0)).abs() < 1.0, "{got:?}");
    }

    #[test]
    fn a_notch_can_leave_a_cell_in_two() {
        // A U: a slot up the middle from the top.
        let r = Region::of(&[vec![
            P2(0.0, 0.0),
            P2(3000.0, 0.0),
            P2(3000.0, 3000.0),
            P2(1600.0, 3000.0),
            P2(1600.0, 1000.0),
            P2(1400.0, 1000.0),
            P2(1400.0, 3000.0),
            P2(0.0, 3000.0),
        ]]);
        let got = r.clip(&Region::rect(1000.0, 2000.0, 2000.0, 3000.0).outline);
        assert_eq!(got.len(), 2, "{got:?}");
    }

    #[test]
    fn inset_moves_each_edge_by_its_own_width_and_mitres_the_corners() {
        let r = square();
        let inner = r.inset(&[vec![50.0, 100.0, 50.0, 100.0]]);
        let (lo, hi) = inner.bounds();
        // The bottom 50, the right 100, the top 50, the left 100.
        assert!((lo.0 - 100.0).abs() < 1e-9 && (lo.1 - 50.0).abs() < 1e-9, "{inner:?}");
        assert!((hi.0 - 2900.0).abs() < 1e-9 && (hi.1 - 2950.0).abs() < 1e-9, "{inner:?}");
        let strips = r.strips(&inner, &[vec![50.0, 100.0, 50.0, 100.0]]);
        assert_eq!(strips.len(), 4);
        // They tile the border, no overlap.
        let total: f64 = strips.iter().map(|s| geom::area(&s.2)).sum();
        assert!((total - (r.area() - inner.area())).abs() < 1.0);
        // A hole's border goes out into the face.
        let holed = Region::of(&[square().outline, Region::rect(1000.0, 2000.0, 1000.0, 2000.0).outline]);
        let inner = holed.inset(&[vec![], vec![50.0; 4]]);
        assert!((inner.area() - (9_000_000.0 - 1_100.0 * 1_100.0)).abs() < 1.0, "{inner:?}");
    }

    #[test]
    fn a_ring_too_narrow_for_its_borders_goes() {
        let thin = Region::rect(0.0, 80.0, 0.0, 3000.0);
        assert!(thin.inset(&[vec![50.0; 4]]).is_empty());
    }

    #[test]
    fn a_shift_moves_the_lines_and_keeps_their_names() {
        let d = Direction { segments: vec![1000.0], ..Default::default() };
        let plain = shifted(&d, 0.0, 3000.0, 0.0);
        assert_eq!(plain.iter().map(|s| s.from).collect::<Vec<_>>(), vec![0.0, 1000.0, 2000.0]);
        let half = shifted(&d, 0.0, 3000.0, 500.0);
        assert_eq!(
            half.iter().map(|s| (s.from, s.to)).collect::<Vec<_>>(),
            vec![(0.0, 500.0), (500.0, 1500.0), (1500.0, 2500.0), (2500.0, 3000.0)]
        );
        assert!(!half[0].whole && half[1].whole && !half[3].whole);
        let names: std::collections::HashSet<i64> = half.iter().map(|s| s.index).collect();
        assert_eq!(names.len(), 4, "each its own name");
    }
}
