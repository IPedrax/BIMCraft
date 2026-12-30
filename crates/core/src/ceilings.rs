//! Ceilings of several slopes: each edge of the boundary slopes up at its own degrees or stands upright, hips, valleys and
//! ridges where the slopes meet, level at `flat_at` where they would rise past it. The slopes are found as a pitched roof's
//! are ([`Model::roof_faces_by_edge`]), over a roof of the ceiling's outline, which is never kept.

use std::sync::Arc;

use crate::geom::{self, P2};
use crate::model::{Ceiling, MAX_ROOF_POINTS, MAX_SLOPE, Model, Roof, TOL};
use crate::walls::{self, Plane};

/// The least mm² a piece of a ceiling has: less is a sliver of rounding where two pieces meet.
const SLIVER: f64 = 1.0;

/// A convex piece of a ceiling's top: the box round it in plan, the piece, and the plane it lies in.
type Top = ([f64; 4], Vec<P2>, Plane);

/// A sloped ceiling worked out, its heights over its `offset`: what it is made of but for where its level stands, so a
/// ceiling raised with its level is never worked out again.
#[derive(Debug, Default)]
pub struct Shape {
    /// Its underside, its openings filled: each piece in plan and the plane it lies in.
    pub under: Vec<(Vec<P2>, Plane)>,
    /// Where its underside turns, in plan: its hips, valleys and ridges, and the edges of what is level.
    pub creases: Vec<(P2, P2)>,
    /// What it is built of, its openings cut out: each piece in plan, from its underside's plane up to its top's.
    pub prisms: Vec<(Vec<P2>, Plane, Plane)>,
    /// How far its underside rises over its offset, mm, at the most.
    pub rise: f64,
}

impl Ceiling {
    /// Whether any of its edges slopes.
    pub fn sloped(&self) -> bool {
        self.slopes.iter().any(|s| *s > 0.0)
    }

    /// The slope of each edge of boundary `new` as this ceiling's edges along them slope, either way round; 0 for an edge
    /// along none. Empty when none of them slopes.
    pub fn slopes_along(&self, new: &[P2]) -> Vec<f64> {
        let on = |q: P2, (a, b): (P2, P2)| geom::dist_to_segment(q, a, b) <= TOL;
        let slopes: Vec<f64> = geom::ring_edges(new)
            .map(|e| {
                let along = |old: (P2, P2)| (on(e.0, old) && on(e.1, old)) || (on(old.0, e) && on(old.1, e));
                geom::ring_edges(&self.boundary).zip(&self.slopes).find(|(old, _)| along(*old)).map_or(0.0, |(_, s)| *s)
            })
            .collect();
        if slopes.iter().any(|s| *s > 0.0) { slopes } else { Vec::new() }
    }

    /// Its slopes, one for each edge or none at all, and what goes with them: with no edge sloping there is nothing for
    /// `flat_at` to stop.
    pub fn tidy_slopes(&mut self) {
        if !self.slopes.is_empty() && self.slopes.iter().all(|s| *s == 0.0) {
            self.slopes.clear();
        }
        if self.slopes.is_empty() {
            self.flat_at = None;
        }
    }
}

/// `faces` no higher than `height`: what of each rises past it is level there. With `over`, no lower than it instead.
fn levelled(faces: Vec<(Vec<P2>, Plane)>, height: f64, over: bool) -> Vec<(Vec<P2>, Plane)> {
    let way = if over { -1.0 } else { 1.0 };
    let mut out = Vec::with_capacity(faces.len());
    for (ring, plane) in faces {
        // How far each point lies on the side that is kept.
        let kept = |q: P2| (height - plane.at(q)) * way;
        let (lo, hi) = ring.iter().map(|q| kept(*q)).fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), x| (lo.min(x), hi.max(x)));
        if lo >= -1e-6 {
            out.push((ring, plane));
        } else if hi <= 1e-6 {
            out.push((ring, Plane::flat(height)));
        } else {
            for piece in walls::convex_pieces(&ring) {
                out.push((geom::clip(&piece, kept), plane));
                out.push((geom::clip(&piece, |q| -kept(q)), Plane::flat(height)));
            }
        }
    }
    out.retain(|(ring, _)| ring.len() >= 3 && geom::area(ring).abs() > SLIVER);
    out
}

/// Where `ring` crosses the line on which `plane` is at `height`, a hair to the side `towards` it rises (1) or falls (-1).
fn level_line(ring: &[P2], plane: &Plane, height: f64, towards: f64) -> Vec<(P2, P2)> {
    let fall = plane.g.length();
    if fall < 1e-9 {
        return Vec::new();
    }
    let up = plane.g * (1.0 / fall);
    let Some(&first) = ring.first() else { return Vec::new() };
    let on = first + up * ((height - plane.at(first)) / fall);
    let u = up.perp();
    crate::view3d::crossings(ring, on + up * (0.01 * towards), u)
        .into_iter()
        .filter(|(a, b)| (b - a).abs() > TOL)
        .map(|(a, b)| (on + u * a, on + u * b))
        .collect()
}

impl Model {
    /// How far ceiling `c`'s top lies over its underside, plumb, where that lies in `plane`: its type's thickness, square to it.
    fn ceiling_rise(thickness: f64, plane: &Plane) -> f64 {
        thickness * plane.g.length().hypot(1.0)
    }

    pub fn ceiling_thickness(&self, c: &Ceiling) -> f64 {
        self.ceiling_thickness_at(c, None)
    }

    /// [`ceiling_thickness`](Self::ceiling_thickness) in `phase` (none: last phase).
    pub fn ceiling_thickness_at(&self, c: &Ceiling, phase: Option<&str>) -> f64 {
        self.ceiling_depth_at(c, phase)
    }

    /// The height of ceiling `c`'s underside at the walls, from which its slopes rise.
    pub fn ceiling_base(&self, c: &Ceiling) -> f64 {
        self.ceiling_base_at(c, None)
    }

    /// [`ceiling_base`](Self::ceiling_base) in `phase` (none: last phase): the finished underside
    /// of the composition in force there.
    pub fn ceiling_base_at(&self, c: &Ceiling, phase: Option<&str>) -> f64 {
        self.elevation(c.level) + self.ceiling_bottom_offset_at(c, phase)
    }

    /// Ceiling `c`'s slopes worked out, or why they can't be: none for a level one. Kept by what they are made of, so the
    /// check after a command, a plan's every redraw and the 3D view work them out once between them.
    pub fn ceiling_shape(&self, c: &Ceiling) -> Result<Option<Arc<Shape>>, String> {
        self.ceiling_shape_at(c, None)
    }

    /// [`ceiling_shape`](Self::ceiling_shape) in `phase` (none: last phase): its depth and where
    /// it goes flat are the composition in force there; the shape is kept by both.
    pub fn ceiling_shape_at(&self, c: &Ceiling, phase: Option<&str>) -> Result<Option<Arc<Shape>>, String> {
        if !c.sloped() {
            return Ok(None);
        }
        let thickness = self.ceiling_thickness_at(c, phase);
        let offset = self.ceiling_bottom_offset_at(c, phase);
        let mut key: Vec<u64> = vec![thickness.to_bits(), c.flat_at.map_or(u64::MAX, |f| (f - offset).to_bits())];
        key.extend(c.slopes.iter().map(|s| s.to_bits()));
        for ring in std::iter::once(&c.boundary).chain(&c.openings) {
            key.push(ring.len() as u64);
            key.extend(ring.iter().flat_map(|q| [q.0.to_bits(), q.1.to_bits()]));
        }
        self.derived.ceiling(key, || self.solve_ceiling(c, thickness, offset)).map(Some)
    }

    fn solve_ceiling(&self, c: &Ceiling, thickness: f64, offset: f64) -> Result<Shape, String> {
        #[cfg(test)]
        SOLVED.with(|n| n.set(n.get() + 1));
        let n = c.boundary.len();
        if !(3..=MAX_ROOF_POINTS).contains(&n) {
            return Err(format!("a sloped ceiling's boundary has 3 to {MAX_ROOF_POINTS} points, not {n}"));
        }
        // Counter-clockwise, edge for edge: turned round, edge i is the one that was n - 2 - i.
        let (mut ring, mut slopes) = (c.boundary.clone(), c.slopes.clone());
        slopes.resize(n, 0.0);
        if geom::area(&ring) < 0.0 {
            ring.reverse();
            slopes = (0..n).map(|i| slopes.get((2 * n - 2 - i) % n).copied().unwrap_or(0.0)).collect();
        }
        let sloping: Vec<usize> = slopes.iter().enumerate().filter(|(_, s)| **s > 0.0).map(|(i, _)| i).collect();
        // Edges in one line at one slope rise in one plane: one slope, however the walls between them jog.
        let one_plane = sloping.split_first().is_some_and(|(first, rest)| {
            let edge = |i: usize| Some((*ring.get(i)?, *ring.get((i + 1) % n)?));
            let Some((a, b)) = edge(*first) else { return false };
            let u = (b - a).unit();
            a.dist(b) > TOL
                && rest.iter().all(|i| {
                    slopes.get(*i) == slopes.get(*first)
                        && edge(*i)
                            .is_some_and(|(p, q)| (q - p).dot(u) > 0.0 && [p, q].iter().all(|e| (*e - a).dot(u.perp()).abs() <= 0.01))
                })
        });
        let raise = |p: Plane| Plane { z: p.z + Self::ceiling_rise(thickness, &p), ..p };
        // The undersides, the creases between them (each with a plane it lies in), and their tops where those aren't just the
        // undersides raised; all as if nothing levelled them.
        let (whole, creases, mut tops) = match *sloping.as_slice() {
            // One slope needs no meeting found: a plane from its edge up, level behind the edge where the room turns back.
            [only, ..] if one_plane => {
                let (Some(&a), Some(&b)) = (ring.get(only), ring.get((only + 1) % n)) else { return Err("it has no such edge".into()) };
                if a.dist(b) <= TOL {
                    return Err("two of its points are the same".into());
                }
                let g = (b - a).unit().perp() * slopes.get(only).copied().unwrap_or(0.0).to_radians().tan();
                let plane = Plane { z: -g.dot(a), g };
                if ring.iter().all(|q| plane.at(*q) > -0.05) {
                    (vec![(ring, plane)], Vec::new(), None)
                } else {
                    let creases = level_line(&ring, &plane, 0.0, -1.0).into_iter().map(|e| (e, Plane::flat(0.0))).collect();
                    let tops = levelled(vec![(ring.clone(), raise(plane))], thickness, true);
                    (levelled(vec![(ring, plane)], 0.0, true), creases, Some(tops))
                }
            }
            _ => {
                let roof = Roof {
                    boundary: ring.clone(),
                    slope: slopes.iter().copied().fold(0.0, f64::max),
                    gables: slopes.iter().enumerate().filter(|(_, s)| **s == 0.0).map(|(i, _)| i).collect(),
                    slopes,
                    ..Roof::default()
                };
                let faces = self.roof_faces_by_edge(&roof)?;
                if let Some((gap, i, j)) = widest_step(&faces, c.flat_at.map_or(f64::INFINITY, |f| f - offset)) {
                    let edge = |i: usize| match (ring.get(i), ring.get((i + 1) % n)) {
                        (Some(a), Some(b)) => format!("[{:.0}, {:.0}] to [{:.0}, {:.0}]", a.0, a.1, b.0, b.1),
                        _ => i.to_string(),
                    };
                    return Err(format!(
                        "the slopes from its edges {} and {} stand {gap:.0} mm apart where they meet, which would leave it open there: \
                         where a wall jogs into the room, leave the jog's own edge upright (slope 0); where it jogs out, draw the \
                         boundary straight across the jog and give the jog a ceiling of its own",
                        edge(i),
                        edge(j)
                    ));
                }
                let creases = creases_of(&ring, faces.iter().map(|(_, face)| face));
                let whole =
                    faces.into_iter().flat_map(|(_, (loops, plane))| crate::model::solid(&loops, &[]).into_iter().map(move |r| (r, plane)));
                (whole.collect(), creases, self.roof_tops_of(&roof, thickness))
            }
        };
        // Level from `flat_at` up: a crease ends there, and where the slopes meet the level is one of its own.
        let (mut under, mut turns) = (whole, Vec::new());
        match c.flat_at.map(|f| f - offset) {
            None => turns.extend(creases.into_iter().map(|(e, _)| e)),
            Some(top) => {
                turns.extend(creases.into_iter().filter_map(|(e, plane)| under_level(e, &plane, top)));
                for (ring, plane) in &under {
                    let (lo, hi) = heights(ring, plane);
                    if lo < top - 1e-6 && hi > top + 1e-6 {
                        turns.extend(level_line(ring, plane, top, -1.0));
                    }
                }
                let raised = || under.iter().map(|(ring, p)| (ring.clone(), raise(*p))).collect();
                tops = Some(levelled(tops.unwrap_or_else(raised), top + thickness, false));
                under = levelled(under, top, false);
            }
        }
        let rise = under.iter().map(|(ring, p)| heights(ring, p).1).fold(0.0, f64::max);
        let tops: Option<Vec<Top>> = tops.map(|tops| {
            tops.into_iter()
                .flat_map(|(ring, p)| walls::convex_pieces(&ring).into_iter().map(move |r| (geom::ring_box(&r, 1e-6), r, p)))
                .collect()
        });
        let mut prisms = Vec::new();
        for (ring, p) in &under {
            let [x0, y0, x1, y1] = geom::ring_box(ring, 0.0);
            let holes: Vec<Vec<P2>> = c
                .openings
                .iter()
                .filter(|o| {
                    let [a0, b0, a1, b1] = geom::ring_box(o, 0.0);
                    a0 < x1 && b0 < y1 && a1 > x0 && b1 > y0
                })
                .cloned()
                .collect();
            for piece in crate::model::solid(std::slice::from_ref(ring), &holes) {
                match &tops {
                    None => prisms.push((piece, *p, raise(*p))),
                    Some(tops) => topped(piece, *p, raise(*p), tops, &mut prisms),
                }
            }
        }
        if tops.is_some() {
            prisms = joined(prisms);
        }
        Ok(Shape { under, creases: turns, prisms, rise })
    }

    /// Ceiling `c`'s solids as prisms: each piece of it in plan, its openings cut out, from its underside's plane up to its
    /// top's. A level one's where its slopes can't be found, which [`Model::check`] refuses.
    pub fn ceiling_prisms(&self, c: &Ceiling) -> Vec<(Vec<P2>, Plane, Plane)> {
        self.ceiling_prisms_at(c, None)
    }

    /// [`ceiling_prisms`](Self::ceiling_prisms) in `phase` (none: last phase).
    pub fn ceiling_prisms_at(&self, c: &Ceiling, phase: Option<&str>) -> Vec<(Vec<P2>, Plane, Plane)> {
        // Nothing standing there, no solids: a build-up demolished whole in an earlier
        // phase is not a zero-thickness ceiling in the phases after it.
        if !self.ceiling_standing_at(c, phase) {
            return Vec::new();
        }
        let base = self.ceiling_base_at(c, phase);
        if let Ok(Some(shape)) = self.ceiling_shape_at(c, phase) {
            let up = |p: &Plane| Plane { z: p.z + base, ..*p };
            return shape.prisms.iter().map(|(ring, bottom, top)| (ring.clone(), up(bottom), up(top))).collect();
        }
        let (under, top) = (Plane::flat(base), Plane::flat(base + self.ceiling_thickness_at(c, phase)));
        let mut ring = c.boundary.clone();
        if geom::area(&ring) < 0.0 {
            ring.reverse();
        }
        crate::model::solid(&[ring], &c.openings).into_iter().map(|r| (r, under, top)).collect()
    }

    /// The lowest and the highest ceiling `c`'s underside is.
    pub fn ceiling_heights(&self, c: &Ceiling) -> (f64, f64) {
        self.ceiling_heights_at(c, None)
    }

    /// [`ceiling_heights`](Self::ceiling_heights) in `phase` (none: last phase).
    pub fn ceiling_heights_at(&self, c: &Ceiling, phase: Option<&str>) -> (f64, f64) {
        let base = self.ceiling_base_at(c, phase);
        (base, base + self.ceiling_shape_at(c, phase).ok().flatten().map_or(0.0, |s| s.rise))
    }

    /// The plane of ceiling `c`'s underside over plan point `q`, or within a millimetre of it; none off it or in an opening.
    pub fn ceiling_under(&self, c: &Ceiling, q: P2) -> Option<Plane> {
        self.ceiling_under_at(c, q, None)
    }

    /// [`ceiling_under`](Self::ceiling_under) in `phase` (none: last phase).
    pub fn ceiling_under_at(&self, c: &Ceiling, q: P2, phase: Option<&str>) -> Option<Plane> {
        if !self.ceiling_standing_at(c, phase) {
            return None;
        }
        let near = |r: &[P2]| geom::contains(r, q) || geom::ring_edges(r).any(|(a, b)| geom::dist_to_segment(q, a, b) <= TOL);
        if !near(&c.boundary) || c.openings.iter().any(|o| geom::contains(o, q)) {
            return None;
        }
        let base = self.ceiling_base_at(c, phase);
        match self.ceiling_shape_at(c, phase).ok().flatten() {
            Some(shape) => shape.under.iter().find(|(r, _)| near(r)).map(|(_, p)| Plane { z: p.z + base, ..*p }),
            None => Some(Plane::flat(base)),
        }
    }

    /// The ceiling a reflected ceiling plan of `level` shows over `q`: of two, the lower.
    pub fn ceiling_over(&self, level: impl crate::ids::Key, q: P2) -> Option<crate::ids::Id> {
        self.referring(level)
            .into_iter()
            .filter_map(|id| match self.elements.get(id) {
                Some(crate::model::Element::Ceiling(c)) if self.same(c.level, level) => Some((id, self.ceiling_under(c, q)?.at(q))),
                _ => None,
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(id, _)| id)
    }

    /// What is wrong with ceiling `c`'s slopes, if anything is.
    pub(crate) fn check_ceiling_slopes(&self, c: &Ceiling) -> Result<(), String> {
        let n = c.boundary.len();
        if !c.slopes.is_empty() && c.slopes.len() != n {
            return Err(format!(
                "`slopes` gives {} slopes, but its boundary has {n} edges: one for each, 0 for an upright one",
                c.slopes.len()
            ));
        }
        if let Some(s) = c.slopes.iter().find(|s| !(s.is_finite() && (0.0..=MAX_SLOPE).contains(*s))) {
            return Err(format!("an edge's slope {s}° isn't from 0° to {MAX_SLOPE}°"));
        }
        if let Some(flat) = c.flat_at {
            if !(flat.is_finite() && flat.abs() <= crate::model::MAX_COORD) {
                return Err(format!("`flat_at` {flat} is out of range"));
            }
            if !c.sloped() {
                return Err("`flat_at` is where its slopes stop, and none of its edges slopes: give `slopes`".into());
            }
            if flat <= c.offset + TOL {
                return Err(format!(
                    "it goes flat at {flat} mm, which isn't above its {} mm at the walls: raise `flat_at` or lower `offset`",
                    c.offset
                ));
            }
        }
        self.ceiling_shape(c).map(|_| ())
    }
}

/// The lowest and the highest `plane` is over `ring`.
fn heights(ring: &[P2], plane: &Plane) -> (f64, f64) {
    ring.iter().map(|q| plane.at(*q)).fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), z| (lo.min(z), hi.max(z)))
}

/// Where two `faces`, level from `top` up, stand furthest apart in height along an edge they share: by how much and the
/// boundary edges they rise from. None where all of them meet.
fn widest_step(faces: &[(usize, crate::model::Slope)], top: f64) -> Option<(f64, usize, usize)> {
    let edges: Vec<(usize, &Plane, P2, P2)> = faces
        .iter()
        .flat_map(|(i, (loops, plane))| loops.iter().flat_map(|l| geom::ring_edges(l)).map(move |(a, b)| (*i, plane, a, b)))
        .collect();
    let mut widest: Option<(f64, usize, usize)> = None;
    for (k, &(i, p, a, b)) in edges.iter().enumerate() {
        let long = a.dist(b);
        if long <= TOL {
            continue;
        }
        let u = (b - a) * (1.0 / long);
        for &(j, q, e, f) in edges.iter().skip(k + 1) {
            if i == j || [e, f].iter().any(|x| (*x - a).dot(u.perp()).abs() > 0.05) {
                continue;
            }
            // The stretch they share, along the first.
            let (s, t) = ((e - a).dot(u), (f - a).dot(u));
            let (lo, hi) = (s.min(t).max(0.0), s.max(t).min(long));
            if hi - lo <= TOL {
                continue;
            }
            // Furthest apart at an end of it, or where one of them goes level.
            let (from, to) = (a + u * lo, a + u * hi);
            let levels = [p, q].into_iter().filter_map(|plane| {
                let (z0, z1) = (plane.at(from), plane.at(to));
                ((z0 < top) != (z1 < top)).then(|| from + (to - from) * ((top - z0) / (z1 - z0)))
            });
            let gap = [from, to].into_iter().chain(levels).map(|x| (p.at(x).min(top) - q.at(x).min(top)).abs()).fold(0.0, f64::max);
            if gap > TOL && widest.is_none_or(|(w, ..)| gap > w) {
                widest = Some((gap, i, j));
            }
        }
    }
    widest
}

/// The edges between `faces` over `outline`, once each: its hips, valleys and ridges, with a plane each lies in.
fn creases_of<'a>(outline: &[P2], faces: impl Iterator<Item = &'a crate::model::Slope>) -> Vec<((P2, P2), Plane)> {
    let on = |q: P2, (a, b): (P2, P2)| geom::dist_to_segment(q, a, b) <= 0.01;
    let mut out: Vec<((P2, P2), Plane)> = Vec::new();
    for (loops, plane) in faces {
        for (a, b) in loops.iter().flat_map(|l| geom::ring_edges(l)) {
            let known = out.iter().any(|(e, _)| on(a, *e) && on(b, *e));
            if a.dist(b) > TOL && !known && !geom::ring_edges(outline).any(|e| on(a, e) && on(b, e)) {
                out.push(((a, b), *plane));
            }
        }
    }
    out
}

/// The part of segment `(a, b)` over which `plane` is no higher than `height`.
fn under_level((a, b): (P2, P2), plane: &Plane, height: f64) -> Option<(P2, P2)> {
    let (za, zb) = (plane.at(a) - height, plane.at(b) - height);
    let (a, b) = match (za <= 1e-6, zb <= 1e-6) {
        (true, true) => (a, b),
        (false, false) => return None,
        (true, false) => (a, a + (b - a) * (za / (za - zb))),
        (false, true) => (a + (b - a) * (za / (za - zb)), b),
    };
    (a.dist(b) > TOL).then_some((a, b))
}

/// `piece` of an underside in `bottom` under the convex `tops` over it, each part with the top it has; `own` where none is.
fn topped(piece: Vec<P2>, bottom: Plane, own: Plane, tops: &[Top], out: &mut Vec<(Vec<P2>, Plane, Plane)>) {
    let mut rest = walls::convex_pieces(&piece);
    for ([x0, y0, x1, y1], over, top) in tops {
        if rest.is_empty() {
            return;
        }
        let mut outside = Vec::new();
        for part in rest {
            let [a0, b0, a1, b1] = geom::ring_box(&part, 0.0);
            if a0 > *x1 || b0 > *y1 || a1 < *x0 || b1 < *y0 {
                outside.push(part);
                continue;
            }
            let (inside, others) = walls::split(part, over);
            out.extend(inside.map(|cell| (cell, bottom, *top)));
            outside.extend(others);
        }
        rest = outside;
    }
    out.extend(rest.into_iter().map(|part| (part, bottom, own)));
}

/// `prisms` with those between the same two planes that touch made one, so a section through a flat top cuts one slab and not
/// the pieces it was found in. Those that go round a hole stay as they are.
fn joined(prisms: Vec<(Vec<P2>, Plane, Plane)>) -> Vec<(Vec<P2>, Plane, Plane)> {
    let same = |a: &Plane, b: &Plane| (a.z - b.z).abs() < 1e-6 && a.g.dist(b.g) < 1e-9;
    let mut groups: Vec<(Vec<Vec<P2>>, Plane, Plane)> = Vec::new();
    for (ring, bottom, top) in prisms {
        match groups.iter_mut().find(|(_, b, t)| same(b, &bottom) && same(t, &top)) {
            Some((rings, ..)) => rings.push(ring),
            None => groups.push((vec![ring], bottom, top)),
        }
    }
    groups
        .into_iter()
        .flat_map(|(rings, bottom, top)| outlines(&rings).unwrap_or(rings).into_iter().map(move |r| (r, bottom, top)))
        .collect()
}

/// The outlines of what `rings`, side by side, cover together. None where that leaves a hole or doesn't cover as much.
fn outlines(rings: &[Vec<P2>]) -> Option<Vec<Vec<P2>>> {
    if rings.len() < 2 {
        return None;
    }
    let regions = crate::overlay::union(rings).ok()?;
    if regions.iter().any(|r| !r.holes.is_empty()) {
        return None;
    }
    let out: Vec<Vec<P2>> = regions.into_iter().map(|r| geom::corners(&r.outer)).collect();
    let whole: f64 = rings.iter().map(|r| geom::area(r).abs()).sum();
    ((out.iter().map(|r| geom::area(r)).sum::<f64>() - whole).abs() <= 100.0 + whole * 1e-6).then_some(out)
}

#[cfg(test)]
thread_local! {
    /// How many times a ceiling's slopes were worked out on this thread: what tests of keeping them count.
    pub(crate) static SOLVED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}
