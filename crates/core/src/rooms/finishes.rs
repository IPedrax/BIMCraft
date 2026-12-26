//! How much of each finish a room takes: its walls' area, its floor's, its ceiling's and the length of its base. Worked out
//! when a schedule or a reader of the room asks and never stored, and always at the walls' finish faces, wherever the project
//! measures rooms: paint goes on the face, not on the centre line.
//!
//! Each edge of the room's boundary ([`Rooms::bound`]) lies on a wall's face, on a column's, or on a room separation line,
//! which takes no finish. Along a wall's face the height is what there is of the wall between the room's bottom and its top
//! ([`Model::room_span`]), less the doors and windows there. Curtain walls take none: they are glass.
//!
//! A room is found where its walls stand at one height, and may be taller than they are: a living room of two storeys has a wall
//! for each. The walls over and under the one an edge lies on, that carry its face on, count for the heights it leaves.

use super::{Plan, Rooms, in_box};
use crate::geom::{self, P2};
use std::rc::Rc;

use crate::model::{Element, Id, Model, Room, RoomArea, TOL, Wall};
use crate::walls::{self, Axis, Index};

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

/// A wall in a room's height that isn't among those the room was found among: over them, or under.
pub(super) struct Other {
    id: Id,
    ring: Vec<P2>,
    around: [f64; 4],
    thickness: f64,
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
        let near: Vec<_> = plan.walls.iter().filter(|(_, _, b)| meet(b, &around)).collect();
        // The walls' faces first: an edge on none is a separation line's or a column's (a frozen room's, a wall's that has
        // moved since, which goes as a column does).
        let separators = std::cell::OnceCell::new();
        let mut faces: std::collections::BTreeMap<Id, Option<Face>> = std::collections::BTreeMap::new();
        let others = self.others(&plan, span);
        let others: Vec<&Other> = others.iter().filter(|o| meet(&o.around, &around)).collect();
        let (mut area, mut base) = (0.0, 0.0);
        for ring in std::iter::once(&region.outer).chain(&region.holes) {
            // Which side of it the walls are: a room's outer boundary is around it, a hole's around what stands in it.
            let outward = if geom::area(ring) > 0.0 { 1.0 } else { -1.0 } * if std::ptr::eq(ring, &region.outer) { 1.0 } else { -1.0 };
            for (a, b) in geom::ring_edges(ring) {
                let (mid, length) = ((a + b) * 0.5, a.dist(b));
                if length <= TOL {
                    continue;
                }
                let on = |p: P2, q: P2| geom::dist_to_segment(mid, p, q) <= ON;
                let wall = near.iter().find(|(_, ring, b)| in_box(b, mid) && geom::ring_edges(ring).any(|(p, q)| on(p, q)));
                if wall.is_none() && !separators.get_or_init(|| m.separators(r.level)).iter().any(|(p, q)| on(*p, *q)) {
                    area += length * (top - bottom).max(0.0);
                    base += length;
                    continue;
                }
                // The wall the edge lies on, then those that carry its face on.
                let mut tracks: Vec<(Id, (f64, f64))> = wall.iter().map(|(id, _, _)| (*id, (0.0, 1.0))).collect();
                let thickness = wall.and_then(|(id, _, _)| m.wall(*id)).map_or(TOL, |w| m.thickness(w));
                for o in &others {
                    tracks.extend(o.along((a, b), outward, thickness).into_iter().map(|t| (o.id, t)));
                }
                for (id, _) in &tracks {
                    faces.entry(*id).or_insert_with(|| Face::of(m, *id));
                }
                let tracks: Vec<Track> =
                    tracks.iter().filter_map(|(id, t)| Some(Track::new(faces.get(id)?.as_ref()?, (a, b), *t))).collect();
                let (more, along) = covers(m, &tracks, span);
                area += more * length;
                base += along * length;
            }
        }
        let floor = region.area().max(0.0);
        [area, base, floor].iter().all(|x| x.is_finite()).then_some(Finishes { walls: area, floor, ceiling: floor, base })
    }

    /// The room-bounding walls that stand somewhere in `span` and aren't among `plan`'s, kept for the other rooms of those heights.
    fn others(&self, plan: &Plan, span: Span) -> Rc<Vec<Other>> {
        let key = [span.bottom, span.top, span.plane].map(f64::to_bits);
        if let Some(found) = self.others.borrow().get(&key) {
            return Rc::clone(found);
        }
        let m = self.m;
        let ids: Vec<Id> = match m.derived.made(&m.elements) {
            Some(look) => look.walls_between(span.bottom, span.top).into_iter().collect(),
            None => m.elements.iter().filter(|(_, e)| matches!(e, Element::Wall(_))).map(|(id, _)| *id).collect(),
        };
        let index = m.derived.made(&m.elements).is_none().then(|| self.index.get_or_init(|| Index::new(m)));
        let among: std::collections::HashSet<Id> = plan.walls.iter().map(|(id, _, _)| *id).collect();
        let found = ids.into_iter().filter(|id| !among.contains(id)).filter_map(|id| {
            let w = m.wall(id).filter(|w| w.room_bounding)?;
            let (lo, hi) = walls::heights(m, w);
            let (lo, hi) = (lo.max(span.bottom), hi.min(span.top));
            if hi - lo <= TOL {
                return None;
            }
            let ring = walls::outline_at_in(m, id, index, (lo + hi) / 2.0);
            let around = geom::ring_box(&ring, m.thickness(w) + 1.0);
            (ring.len() >= 3).then(|| Other { id, around, thickness: m.thickness(w), ring })
        });
        let found = Rc::new(found.collect::<Vec<_>>());
        self.others.borrow_mut().insert(key, Rc::clone(&found));
        found
    }
}

fn meet(a: &[f64; 4], b: &[f64; 4]) -> bool {
    a[0] <= b[2] && b[0] <= a[2] && a[1] <= b[3] && b[1] <= a[3]
}

impl Other {
    /// Where, from 0 at `a` to 1 at `b`, a face of this wall carries on the face of a wall `thickness` thick that a room's edge from
    /// `a` to `b` lies on, the wall being on the edge's right when `outward` is 1 and on its left when -1. Of two walls not as thick,
    /// or not in one line, the one still stands on the other as long as they overlap in plan.
    fn along(&self, (a, b): (P2, P2), outward: f64, thickness: f64) -> Vec<(f64, f64)> {
        let length = a.dist(b);
        let way = (b - a).unit();
        let out = P2(way.1, -way.0) * outward;
        let turned = if geom::area(&self.ring) > 0.0 { 1.0 } else { -1.0 };
        let mut found: Vec<(f64, f64)> = Vec::new();
        for (p, q) in geom::ring_edges(&self.ring) {
            if p.dist(q) <= TOL {
                continue;
            }
            let (p, q) = if turned > 0.0 { (p, q) } else { (q, p) };
            // Seen from the room: its wall is behind the face, as the edge's is.
            let behind = (q - p).unit();
            let behind = P2(-behind.1, behind.0);
            if behind.dot(out) < PARALLEL {
                continue;
            }
            // How far behind the edge the face is.
            let back = ((p + q) * 0.5 - a).dot(out);
            if back >= thickness - TOL.min(thickness / 2.0) || back <= -self.thickness {
                continue;
            }
            let (t, u) = ((p - a).dot(way) / length, (q - a).dot(way) / length);
            let (t, u) = (t.min(u).max(0.0), t.max(u).min(1.0));
            if (u - t) * length > TOL {
                found.push((t, u));
            }
        }
        // One place is one face's: the chords of a curve overlap a little.
        found.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut end = 0.0_f64;
        for t in &mut found {
            t.0 = t.0.max(end);
            end = end.max(t.1);
        }
        found.retain(|(t, u)| u > t);
        found
    }
}

/// How nearly two walls' faces run one way to be one over the other: the chords of one curve cut otherwise do.
const PARALLEL: f64 = 0.98;

/// A stretch of a room's edge and the wall there: where along the wall the edge's ends are, and how far off its location line.
struct Track<'a> {
    face: &'a Face<'a>,
    /// From where to where of the edge, 0 to 1.
    t: (f64, f64),
    /// Along the wall at the edge's start and at its end.
    s: (f64, f64),
    off: f64,
    /// Along it, not across its end, where no door is.
    runs: bool,
}

impl<'a> Track<'a> {
    fn new(face: &'a Face<'a>, (a, b): (P2, P2), t: (f64, f64)) -> Track<'a> {
        let s = (face.along(a), face.along(b));
        let off = face.axis.project((a + b) * 0.5).1;
        Track { face, t, s, off, runs: (s.1 - s.0).abs() > a.dist(b) / 2.0 }
    }

    /// Along the wall at `t` of the edge.
    fn at(&self, t: f64) -> f64 {
        if self.runs { self.s.0 + (self.s.1 - self.s.0) * t } else { (self.s.0 + self.s.1) / 2.0 }
    }

    /// Where on the edge what it covers may change.
    fn cuts(&self, m: &Model, span: Span) -> Vec<f64> {
        let mut cuts = vec![self.t.0, self.t.1];
        if self.runs {
            let (p, q) = (self.at(self.t.0), self.at(self.t.1));
            let along = self.face.cuts(m, (p.min(q), p.max(q)), self.off, span);
            cuts.extend(along.into_iter().map(|s| (s - self.s.0) / (self.s.1 - self.s.0)));
        }
        cuts.retain(|t| *t >= self.t.0 && *t <= self.t.1);
        cuts
    }
}

/// What of an edge 1 long takes a finish in `span`, by the walls along it, the one it lies on first: its area, and its base. A
/// height one of them takes, none after it does.
fn covers(m: &Model, tracks: &[Track], span: Span) -> (f64, f64) {
    let mut cuts: Vec<f64> = tracks.iter().flat_map(|t| t.cuts(m, span)).collect();
    cuts.sort_by(f64::total_cmp);
    cuts.dedup_by(|a, b| (*a - *b).abs() < 1e-9);
    let (mut area, mut base) = (0.0, 0.0);
    for pair in cuts.windows(2) {
        let &[p, q] = pair else { continue };
        // Every height is a straight line from cut to cut, so its middle's is its mean.
        let mid = (p + q) / 2.0;
        let mut taken: Vec<(f64, f64)> = Vec::new();
        // The lowest wall's foot, and whether a base runs along it.
        let mut foot: Option<(f64, bool)> = None;
        for t in tracks.iter().filter(|t| t.t.0 < mid && mid < t.t.1) {
            let s = t.at(mid);
            let stands: Vec<(f64, f64)> = t
                .face
                .stands(m, s, t.off)
                .into_iter()
                .map(|(lo, hi)| (lo.max(span.bottom), hi.min(span.top)))
                .filter(|(lo, hi)| hi > lo)
                .collect();
            let free = less(stands.clone(), &taken);
            if let Some(lo) = free.iter().map(|(lo, _)| *lo).reduce(f64::min)
                && foot.is_none_or(|(z, _)| lo < z - TOL)
            {
                foot = Some((lo, t.face.base(s, t.runs, &free, span)));
            }
            area += t.face.finished(s, t.runs, free) * (q - p);
            taken.extend(stands);
        }
        if foot.is_some_and(|(_, base)| base) {
            base += q - p;
        }
    }
    (area, base)
}

/// `heights` less `taken`.
fn less(heights: Vec<(f64, f64)>, taken: &[(f64, f64)]) -> Vec<(f64, f64)> {
    taken.iter().fold(heights, |left, (from, to)| {
        left.into_iter().flat_map(|(lo, hi)| [(lo, hi.min(*from)), (lo.max(*to), hi)]).filter(|(lo, hi)| hi > lo).collect()
    })
}

/// A wall as the finishes of the rooms at its sides see it.
struct Face<'a> {
    wall: &'a Wall,
    /// A curtain wall: it stands there and takes no finish.
    glass: bool,
    axis: Axis,
    /// How much longer a slope of it is than its rise.
    slope: f64,
    gaps: Vec<Gap>,
}

impl<'a> Face<'a> {
    /// Wall `id`'s.
    fn of(m: &'a Model, id: Id) -> Option<Face<'a>> {
        let wall = m.wall(id)?;
        let glass = m.types.wall.get(&wall.type_name).is_some_and(|t| t.curtain.is_some());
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
        Some(Face { wall, glass, axis: Axis::of(wall), slope: 1.0 / slant.to_radians().cos(), gaps })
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

    /// Where, from `s0` to `s1`, what the finishes cover may change its slope: the gaps' sides, and where the wall's own base
    /// or top turns or passes the room's bottom or top or a gap's.
    fn cuts(&self, m: &Model, (s0, s1): (f64, f64), off: f64, span: Span) -> Vec<f64> {
        let gaps: Vec<&Gap> = self.gaps.iter().filter(|g| g.s.0 < s1 && s0 < g.s.1).collect();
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
        cuts
    }

    /// The doors and windows `s` along the wall, where the edge `runs` along it.
    fn gaps_at(&self, s: f64, runs: bool) -> impl Iterator<Item = &Gap> {
        self.gaps.iter().filter(move |g| runs && g.s.0 < s && s < g.s.1)
    }

    /// How much of `heights`, what of the wall is the room's `s` along it, takes a finish.
    fn finished(&self, s: f64, runs: bool, heights: Vec<(f64, f64)>) -> f64 {
        if self.glass {
            return 0.0;
        }
        let gaps: Vec<(f64, f64)> = self.gaps_at(s, runs).map(|g| g.z).collect();
        less(heights, &gaps).iter().map(|(lo, hi)| hi - lo).sum::<f64>() * self.slope
    }

    /// Whether a base runs there: the wall stands on the floor, and nothing one walks through, or glass down to the floor, is in it.
    fn base(&self, s: f64, runs: bool, heights: &[(f64, f64)], span: Span) -> bool {
        let stands = heights.iter().any(|(lo, hi)| *lo <= span.plane && *hi > span.bottom + TOL);
        let through = |g: &Gap| g.z.0 <= if g.base { span.plane } else { span.bottom } + TOL && g.z.1 > span.bottom + TOL;
        !self.glass && stands && !self.gaps_at(s, runs).any(through)
    }
}
