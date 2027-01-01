//! A straight wall's length as the rooms along it have it: on each side, between what closes it at its two ends, broken at
//! the walls that meet it there.

use super::{Habit, Stand, Stop, hand};
use crate::geom::P2;
use crate::ids::Guid;
use crate::model::{End, Face, Id, Model, Reference, TOL, Wall};

/// A straight wall's length on one side of it.
#[derive(Clone, Debug, PartialEq)]
pub struct Chain {
    /// The side of the wall it is on, to the left of the way it runs.
    pub left: bool,
    /// It says the same on the other side.
    pub both: bool,
    /// What closes it at the wall's start, and at its end.
    pub ends: [Closing; 2],
    /// The walls that meet the measured one between, in order along it.
    pub between: Vec<Between>,
}

/// What closes a [`Chain`]: a line of a wall there, or with `at.point`, the measured wall's own end.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Closing {
    pub at: Reference,
    /// The wall's face the chain comes to first.
    near: Face,
}

/// A wall that breaks a [`Chain`] in two, by a reference on either side: each at `stop` from the face on its own side.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Between {
    pub wall: Guid,
    pub stop: Stop,
    /// Its face that comes first along the measured wall.
    first: Face,
}

/// A reference of a [`Chain`], where it stands on the measured wall's centre line.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Station {
    pub at: Reference,
    pub on: P2,
    pub part: Part,
}

/// What of a [`Chain`] a [`Station`] is of: which of its `ends`, or of the walls `between`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    End(usize),
    Between(usize),
}

/// How near a wall's body must come to another's to meet it, mm.
const MEETS: f64 = 1.0;

/// A wall square to the measured one that meets it: its faces, by how far along it they stand from its middle, and how far to
/// its left it reaches, from and to.
struct Met {
    wall: Guid,
    first: (f64, Face),
    last: (f64, Face),
    reach: (f64, f64),
}

impl Met {
    /// Whether it stands where the measured wall ends, `s` along it.
    fn covers(&self, s: f64) -> bool {
        self.first.0 - MEETS <= s && s <= self.last.0 + MEETS
    }
}

/// One side of the measured wall before anything is picked: whether a wall goes off to it, and what its chain stands between,
/// with how far along the wall that is.
struct Side<'a> {
    met: bool,
    ends: [(f64, Closing); 2],
    between: Vec<&'a Met>,
}

impl Side<'_> {
    fn same(&self, other: &Side) -> bool {
        let near = |a: f64, b: f64| (a - b).abs() <= TOL;
        self.met == other.met
            && self.ends.iter().zip(&other.ends).all(|(a, b)| near(a.0, b.0))
            && self.between.len() == other.between.len()
            && self.between.iter().zip(&other.between).all(|(a, b)| near(a.first.0, b.first.0) && near(a.last.0, b.last.0))
    }
}

/// Which side of the plan a length to the left of wall `stand` or not is on, and which end of it closes it at the wall's start
/// (0) or its end (1), as a [`Habit`] has them.
fn place(stand: &Stand, left: bool, n: usize) -> (usize, usize) {
    let back = |flip: bool| if flip { -1.0 } else { 1.0 };
    (hand(stand.left * back(!left)), hand(stand.left.perp() * -back(n == 0)))
}

impl Model {
    /// How far along wall `stand` from its middle reference `r` stands: a point, or a line square to the wall.
    fn reference_along(&self, stand: &Stand, r: &Reference) -> Option<f64> {
        if r.point.is_some() {
            return Some(stand.along(self.reference_point(r).ok()?));
        }
        let (a, b) = self.reference_line(r).ok()?;
        (a.dist(b) > TOL && stand.left.cross((b - a).unit()).abs() < 1e-6).then(|| stand.along(a))
    }

    /// The walls square to wall `id` that meet it as its level's plan cuts them.
    fn walls_met(&self, id: Id, w: &Wall, stand: &Stand) -> Vec<Met> {
        let half = self.thickness(w) / 2.0;
        let meets = |x: &Met| {
            x.reach.0 <= half + MEETS
                && x.reach.1 >= -half - MEETS
                && x.last.0 >= stand.along(w.start) - MEETS
                && x.first.0 <= stand.along(w.end) + MEETS
        };
        let met = |to: Guid, (a, b): (P2, P2)| {
            self.wall(self.elements.id(to)?)?;
            let at = |face| Some((self.reference_along(stand, &Reference::line(to, face))?, face));
            let (l, r) = (at(Face::Left)?, at(Face::Right)?);
            let (first, last) = if l.0 <= r.0 { (l, r) } else { (r, l) };
            let (a, b) = ((a - stand.middle).dot(stand.left), (b - stand.middle).dot(stand.left));
            Some(Met { wall: to, first, last, reach: (a.min(b), a.max(b)) })
        };
        let me = self.guid(id);
        self.plan_lines(w.level).into_iter().filter(|(to, _)| to.id != me).filter_map(|(to, l)| met(to.id, l)).filter(meets).collect()
    }

    /// Straight wall `id`'s length as the rooms along it have it: on each side, from what closes it at its start to what does at
    /// its end, by the faces that look along it, or where `habit` opens them, broken at every wall that meets it there. Doors and
    /// windows don't break it. A side no wall goes off to, as the outside of a building, has none unless neither has; one
    /// chain stands for both sides where they say the same. None for a curved wall.
    pub fn wall_chains(&self, id: Id, habit: &Habit) -> Vec<Chain> {
        let Some((w, stand)) = self.wall(id).and_then(|w| Some((w, Stand::of(self, w)?))) else { return Vec::new() };
        let (me, half) = (self.guid(id), self.thickness(w) / 2.0);
        let met = self.walls_met(id, w, &stand);
        let side = |left: bool| {
            let mut on: Vec<&Met> =
                met.iter().filter(|x| if left { x.reach.1 > half + MEETS } else { x.reach.0 < -half - MEETS }).collect();
            on.sort_by(|a, b| a.first.0.total_cmp(&b.first.0));
            // An end is closed by a wall that goes off to this side, by its face that looks along the measured one; else by one
            // that turns the other way there, by its outer face; else by the wall's own end.
            let ends = [(w.start, End::Start), (w.end, End::End)].map(|(p, end)| {
                let s = stand.along(p);
                let inner = on.iter().copied().find(|x| x.covers(s));
                match inner.or_else(|| met.iter().find(|x| x.covers(s))) {
                    Some(x) => {
                        let (at, near) = if (end == End::Start) == inner.is_some() { x.last } else { x.first };
                        (at, Closing { at: Reference::line(x.wall, near), near })
                    }
                    None => (s, Closing { at: Reference { point: Some(end), ..Reference::line(me, Face::Centre) }, near: Face::Centre }),
                }
            });
            let between = on.iter().copied().filter(|x| x.first.0 > ends[0].0 + TOL && x.last.0 < ends[1].0 - TOL).collect();
            Side { met: !on.is_empty(), ends, between }
        };
        let chain = |of: Side, left: bool, both: bool| {
            let closed = |n: usize, end: Closing| {
                let (side, at) = place(&stand, left, n);
                self.closing_at(end, habit.end.get(side).and_then(|ends| ends.get(at)).copied().unwrap_or_default())
            };
            let [(_, start), (_, end)] = of.ends;
            let between = of.between.iter().map(|x| self.between_at(x, habit.between)).collect();
            Chain { left, both, ends: [closed(0, start), closed(1, end)], between }
        };
        let (left, right) = (side(true), side(false));
        if left.same(&right) {
            return vec![chain(left, true, true)];
        }
        let shown = [left.met || !right.met, right.met || !left.met];
        [(left, true), (right, false)]
            .into_iter()
            .zip(shown)
            .filter(|(_, shown)| *shown)
            .map(|((of, on), _)| chain(of, on, false))
            .collect()
    }

    fn closing_at(&self, end: Closing, stop: Stop) -> Closing {
        match self.elements.id(end.at.id).and_then(|x| self.wall(x)).filter(|_| end.at.point.is_none()) {
            Some(w) => {
                let face = self.face_on(w, end.near, stop, &self.faces_across(w, end.near));
                Closing { at: Reference { face, ..end.at }, ..end }
            }
            None => end,
        }
    }

    fn between_at(&self, x: &Met, stop: Stop) -> Between {
        let near = Between { wall: x.wall, stop: Stop::Near, first: x.first.1 };
        if self.between_stops(&near).contains(&stop) { Between { stop, ..near } } else { near }
    }

    /// The references `end` goes through in turn: the lines across the wall that closes the chain. The wall's own end has none.
    pub fn closing_references(&self, end: &Closing) -> Vec<Reference> {
        let wall = self.elements.id(end.at.id).and_then(|x| self.wall(x)).filter(|_| end.at.point.is_none());
        wall.map(|w| self.faces_across(w, end.near).into_iter().map(|face| Reference { face, ..end.at }).collect()).unwrap_or_default()
    }

    /// Which stop `end` is on. None at the wall's own end, and on a boundary of layers.
    pub fn closing_stop(&self, end: &Closing) -> Option<Stop> {
        if end.at.point.is_some() { None } else { Stop::of(end.at.face, end.near) }
    }

    /// Keeps in `habit` where `end`, which closes `chain` of wall `id` at its start (0) or its end (1), is put, for that end of the
    /// next wall's length to open there; on both sides where the chain is of both. Not where only this one has such a line.
    pub fn keep_closing(&self, id: Id, chain: &Chain, n: usize, end: &Closing, habit: &mut Habit) {
        let Some((stop, stand)) = self.closing_stop(end).zip(self.wall(id).and_then(|w| Stand::of(self, w))) else { return };
        for left in [true, false].into_iter().filter(|left| chain.both || *left == chain.left) {
            let (side, at) = place(&stand, left, n);
            if let Some(kept) = habit.end.get_mut(side).and_then(|ends| ends.get_mut(at)) {
                *kept = stop;
            }
        }
    }

    /// The stops the wall `x` goes through in turn: its faces, its core's where they tell another thickness, and its centre line,
    /// where its two references are one.
    pub fn between_stops(&self, x: &Between) -> Vec<Stop> {
        let mut seen: Vec<[Reference; 2]> = Vec::new();
        let mut stops = vec![Stop::Near, Stop::CoreNear, Stop::Centre];
        stops.retain(|stop| {
            let on = self.between_references(&Between { stop: *stop, ..*x });
            let new = !seen.contains(&on);
            seen.push(on);
            new
        });
        stops
    }

    /// The two references of the wall `x`, in order along the measured one.
    pub fn between_references(&self, x: &Between) -> [Reference; 2] {
        let wall = self.elements.id(x.wall).and_then(|id| self.wall(id));
        [x.first, x.first.flipped()].map(|near| {
            let face = wall.map_or(near, |w| self.face_on(w, near, x.stop, &self.faces_across(w, near)));
            Reference::line(x.wall, face)
        })
    }

    /// The references of `chain` along wall `id`, in order. Two that lie together, as those of a wall measured at its centre
    /// line, are one. None when a reference is gone.
    pub fn chain_stations(&self, id: Id, chain: &Chain) -> Option<Vec<Station>> {
        let stand = Stand::of(self, self.wall(id)?)?;
        let ends = chain.ends.iter().enumerate().map(|(i, end)| (Part::End(i), end.at));
        let between = chain.between.iter().enumerate().flat_map(|(i, x)| self.between_references(x).map(|r| (Part::Between(i), r)));
        let mut at: Vec<(f64, Part, Reference)> =
            ends.chain(between).map(|(part, r)| Some((self.reference_along(&stand, &r)?, part, r))).collect::<Option<_>>()?;
        at.sort_by(|a, b| a.0.total_cmp(&b.0));
        at.dedup_by(|b, a| (b.0 - a.0).abs() <= TOL);
        let u = stand.left.perp() * -1.0;
        Some(at.into_iter().map(|(s, part, at)| Station { at, on: stand.middle + u * s, part }).collect())
    }
}
