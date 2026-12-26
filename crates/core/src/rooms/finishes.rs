//! How much of each finish a room takes: its walls' area, its floor's, its ceiling's and the length of its base. Worked out
//! when a schedule or a reader of the room asks and never stored, and always at the walls' finish faces, wherever the project
//! measures rooms: paint goes on the face, not on the centre line.
//!
//! Each edge of the room's boundary ([`Rooms::bound`]) lies on a wall's face, on a column's, or on a room separation line,
//! which takes no finish. Along a wall's face the height is what there is of the wall between the room's bottom and its top
//! ([`Model::room_span`]), less the doors and windows there. Curtain walls take none: they are glass.

use super::{Rooms, in_box};
use crate::geom::{self, P2};
use crate::model::{Element, Id, Model, Room, RoomArea, TOL, Wall};
use crate::walls::{self, Axis};

/// What a room's finishes cover, mm² and mm.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Finishes {
    pub walls: f64,
    pub floor: f64,
    pub ceiling: f64,
    pub base: f64,
}

/// How far an edge of a boundary may lie from the line it was found on, mm.
const ON: f64 = 1.5 * TOL;

/// A door or a window in a wall's face: from where to where along the wall and up, and whether the base stops at it.
struct Gap {
    s: (f64, f64),
    z: (f64, f64),
    base: bool,
}

/// The heights a room's finishes go between.
#[derive(Clone, Copy)]
struct Span {
    bottom: f64,
    top: f64,
    /// Where rooms are found, the level's Computation Height: what of a wall starts under it stands on the floor.
    plane: f64,
}

impl Rooms<'_> {
    /// What room `r`'s finishes cover; none when it isn't enclosed.
    pub fn finishes(&self, r: &Room) -> Option<Finishes> {
        let m = self.m;
        let region = self.region_at(r, RoomArea::Finish)?;
        let (bottom, top) = m.room_span(r);
        let up = m.level(r.level).map_or(crate::model::CUT_HEIGHT, |l| l.computation_height);
        let span = Span { bottom, top, plane: (m.elevation(r.level) + up).max(bottom) };
        let plan = self.plan(r.level, RoomArea::Finish);
        let around = geom::ring_box(&region.outer, 1.0);
        let near: Vec<_> = plan
            .walls
            .iter()
            .filter(|(_, _, b)| b[0] <= around[2] && around[0] <= b[2] && b[1] <= around[3] && around[1] <= b[3])
            .collect();
        // The walls' faces first: an edge on none is a separation line's or a column's (a frozen room's, a wall's that has
        // moved since, which goes as a column does).
        let separators = std::cell::OnceCell::new();
        let mut faces: std::collections::BTreeMap<Id, Option<Face>> = std::collections::BTreeMap::new();
        let (mut area, mut base) = (0.0, 0.0);
        for (a, b) in std::iter::once(&region.outer).chain(&region.holes).flat_map(|ring| geom::ring_edges(ring)) {
            let (mid, length) = ((a + b) * 0.5, a.dist(b));
            let on = |p: P2, q: P2| geom::dist_to_segment(mid, p, q) <= ON;
            let wall = near.iter().find(|(_, ring, b)| in_box(b, mid) && geom::ring_edges(ring).any(|(p, q)| on(p, q)));
            let (more, along) = match wall {
                Some((id, _, _)) => match faces.entry(*id).or_insert_with(|| Face::of(m, *id)) {
                    Some(face) => face.covers(m, a, b, span),
                    None => (0.0, 0.0),
                },
                None if separators.get_or_init(|| m.separators(r.level)).iter().any(|(p, q)| on(*p, *q)) => (0.0, 0.0),
                None => (length * (top - bottom).max(0.0), length),
            };
            area += more;
            base += along;
        }
        let floor = region.area().max(0.0);
        [area, base, floor].iter().all(|x| x.is_finite()).then_some(Finishes { walls: area, floor, ceiling: floor, base })
    }
}

/// A wall as the finishes of the rooms at its sides see it.
struct Face<'a> {
    wall: &'a Wall,
    axis: Axis,
    /// How much longer a slope of it is than its rise.
    slope: f64,
    gaps: Vec<Gap>,
}

impl<'a> Face<'a> {
    /// Wall `id`'s; none for a curtain wall.
    fn of(m: &'a Model, id: Id) -> Option<Face<'a>> {
        let wall = m.wall(id)?;
        if m.types.wall.get(&wall.type_name).is_some_and(|t| t.curtain.is_some()) {
            return None;
        }
        let guid = m.guid(id);
        let gaps = m
            .lookup()
            .referrers(&guid)
            .filter_map(|k| m.elements.get(k))
            .filter_map(|e| {
                let (Element::Door(o) | Element::Window(o)) = e else { return None };
                let h = walls::hole(m, wall, e, o).filter(|_| o.host == guid)?;
                Some(Gap { s: (h.s0, h.s1), z: (h.bottom, h.top), base: matches!(e, Element::Door(_)) })
            })
            .collect();
        let slant = if wall.slant.is_finite() { wall.slant.clamp(-walls::MAX_SLANT, walls::MAX_SLANT) } else { 0.0 };
        Some(Face { wall, axis: Axis::of(wall), slope: 1.0 / slant.to_radians().cos(), gaps })
    }

    /// How far along the wall `p` is, past its ends too where it is straight: a face at a corner runs past its location line.
    fn along(&self, p: P2) -> f64 {
        match self.axis.arc() {
            Some(_) => self.axis.project(p).0,
            None => (p - self.axis.start).dot((self.axis.end - self.axis.start).unit()),
        }
    }

    /// What the wall is made of `s` along it at its face `off` to its left: from what height to what.
    fn stands(&self, m: &Model, s: f64, off: f64) -> Vec<(f64, f64)> {
        let length = self.axis.length();
        let s = s.min(length).max(0.0);
        if !self.wall.profile.is_empty() {
            // Just inside its ends, where its outline has a height.
            let s = s.min(length - TOL).max(TOL);
            let base = m.own_base(self.wall);
            return walls::profile::heights_at(self.wall, s).into_iter().map(|(lo, hi)| (base + lo, base + hi)).collect();
        }
        let (base, top) = walls::bounds(m, self.wall);
        let p = self.axis.at(s, off);
        vec![(base.at(p), top.at(p))]
    }

    /// What of the edge of a room from `a` to `b` on this face takes a finish in `span`: its area, and the length of base.
    fn covers(&self, m: &Model, a: P2, b: P2, span: Span) -> (f64, f64) {
        let length = a.dist(b);
        let (sa, sb) = (self.along(a), self.along(b));
        let (s0, s1) = (sa.min(sb), sa.max(sb));
        let off = self.axis.project((a + b) * 0.5).1;
        // Across the wall, its end: no door is in it.
        if s1 - s0 <= length / 2.0 {
            let (rise, stands) = self.at(m, (s0 + s1) / 2.0, off, &[], span);
            return (rise * length, if stands { length } else { 0.0 });
        }
        let gaps: Vec<&Gap> = self.gaps.iter().filter(|g| g.s.0 < s1 && s0 < g.s.1).collect();
        let (mut area, mut base) = (0.0, 0.0);
        for pair in self.cuts(m, (s0, s1), off, &gaps, span).windows(2) {
            let &[p, q] = pair else { continue };
            // Every height is a straight line from cut to cut, so its middle's is its mean.
            let (rise, stands) = self.at(m, (p + q) / 2.0, off, &gaps, span);
            area += rise * (q - p);
            base += if stands { q - p } else { 0.0 };
        }
        // Along a curved wall its face is longer or shorter than its location line.
        let stretch = length / (s1 - s0);
        (area * stretch * self.slope, base * stretch)
    }

    /// Where, from `s0` to `s1`, what the finishes cover may change its slope: the gaps' sides, and where the wall's own base
    /// or top turns or passes the room's bottom or top or a gap's.
    fn cuts(&self, m: &Model, (s0, s1): (f64, f64), off: f64, gaps: &[&Gap], span: Span) -> Vec<f64> {
        let mut cuts = vec![s0, s1];
        cuts.extend(gaps.iter().flat_map(|g| [g.s.0, g.s.1]));
        let own = m.own_base(self.wall);
        // The wall's sloping edges, each from where to where along it and between which heights.
        let mut edges: Vec<[f64; 4]> = Vec::new();
        if !self.wall.profile.is_empty() {
            cuts.extend(walls::profile::stations(self.wall));
            for ring in &self.wall.profile {
                edges.extend(geom::ring_edges(ring).map(|(a, b)| [a.0, b.0, own + a.1, own + b.1]));
            }
        } else if (self.wall.attach_top.is_some() || self.wall.attach_base.is_some()) && self.axis.arc().is_none() {
            let within = |s: f64| s.min(self.axis.length()).max(0.0);
            let (from, to) = (within(s0), within(s1));
            cuts.extend([from, to]);
            if to - from > 1e-6 {
                for top in [false, true] {
                    edges.extend(walls::profile(m, self.wall, top, off, from, to));
                }
            }
        }
        let heights: Vec<f64> = [span.bottom, span.top, span.plane].into_iter().chain(gaps.iter().flat_map(|g| [g.z.0, g.z.1])).collect();
        for [a, b, za, zb] in edges {
            cuts.extend([a, b]);
            if (zb - za).abs() > 1e-9 {
                cuts.extend(heights.iter().map(|z| (z - za) / (zb - za)).filter(|t| (0.0..=1.0).contains(t)).map(|t| a + t * (b - a)));
            }
        }
        cuts.retain(|s| s.is_finite() && *s >= s0 && *s <= s1);
        cuts.sort_by(f64::total_cmp);
        cuts.dedup_by(|a, b| (*a - *b).abs() < 1e-6);
        cuts
    }

    /// `s` along the wall: how much of its height takes a finish, and whether a base runs there.
    fn at(&self, m: &Model, s: f64, off: f64, gaps: &[&Gap], span: Span) -> (f64, bool) {
        let mut left = self.stands(m, s, off);
        // The wall stands on the floor there, and nothing one walks through, or glass down to the floor, is in it.
        let mut base = left.iter().any(|(lo, hi)| *lo <= span.plane && *hi > span.bottom + TOL);
        for (lo, hi) in &mut left {
            (*lo, *hi) = (lo.max(span.bottom), hi.min(span.top));
        }
        for g in gaps.iter().filter(|g| g.s.0 < s && s < g.s.1) {
            let foot = if g.base { span.plane } else { span.bottom };
            base &= !(g.z.0 <= foot + TOL && g.z.1 > span.bottom + TOL);
            left = left.into_iter().flat_map(|(lo, hi)| [(lo, hi.min(g.z.0)), (lo.max(g.z.1), hi)]).filter(|(lo, hi)| hi > lo).collect();
        }
        (left.iter().map(|(lo, hi)| (hi - lo).max(0.0)).sum(), base)
    }
}
