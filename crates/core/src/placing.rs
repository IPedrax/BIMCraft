//! A selected straight wall's temporary dimensions: which references each stands between, and what it says. They are the
//! references dimensions measure to ([`Model::reference_lines`]), so a temporary dimension says what a permanent one there
//! would. Here are the two across the wall, to what stands parallel to it on either side; `chains` has its length, and
//! `permanent` where one made permanent stands.

use crate::dims::Prefer;
use crate::geom::P2;
use crate::ids::Guid;
use crate::model::{Element, Face, Id, Line, Location, Model, Reference, TOL, Wall, nearest};
use crate::walls;

mod chains;
mod permanent;

pub use chains::{Between, Chain, Closing, Part, Station};

/// Which of a wall's lines a witness line is on, by how its dimension meets the wall: what another wall has the like of.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Stop {
    #[default]
    Near,
    CoreNear,
    Centre,
    CoreFar,
    Far,
}

impl Stop {
    const ALL: [Stop; 5] = [Stop::Near, Stop::CoreNear, Stop::Centre, Stop::CoreFar, Stop::Far];

    /// The line it is of a wall whose face `near` is met first.
    fn face(self, near: Face) -> Face {
        let core = if near == Face::Left { Face::CoreLeft } else { Face::CoreRight };
        match self {
            Stop::Near => near,
            Stop::CoreNear => core,
            Stop::Centre => Face::Centre,
            Stop::CoreFar => core.flipped(),
            Stop::Far => near.flipped(),
        }
    }

    /// What `face` is of a wall whose face `near` is met first; None for a boundary of its layers, which is its own.
    fn of(face: Face, near: Face) -> Option<Stop> {
        Stop::ALL.into_iter().find(|stop| stop.face(near) == face)
    }
}

/// Where a wall's temporary dimensions open, one stop for each kind of end: whoever draws keeps the last ones picked here. The
/// two across it have each their own: first the one to the west on the plan, or north of a wall that runs east, then the other,
/// whichever way the wall was drawn. The two ends of its length on each of those sides have theirs too, in the same order.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Habit {
    /// The selected wall's own end of a dimension across it.
    pub own: [Stop; 2],
    /// The other end, on another wall.
    pub far: [Stop; 2],
    /// The walls that close its length, on each side.
    pub end: [[Stop; 2]; 2],
    /// The walls that meet it between.
    pub between: Stop,
    /// The two across it open from the wall's location line to the other wall's, whatever was picked last; its length doesn't.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub location_lines: bool,
}

/// A temporary dimension across a selected wall: its two references, and the side of the wall it is of.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placing {
    /// The selected wall's own line, which moves with it.
    pub own: Face,
    /// What it measures to, which stays.
    pub to: Reference,
    /// It is of the wall's side to the left of the way it runs, else to the right: its own end goes through that side's lines,
    /// and where the two references lie on each other, a typed length moves the wall away from there.
    pub left: bool,
}

/// A [`Placing`] measured: from the wall's own reference, `distance` along `toward` to the other.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placed {
    pub from: P2,
    /// Unit, square to the wall.
    pub toward: P2,
    /// Never below 0: references that lie on each other are 0 apart.
    pub distance: f64,
}

/// How much farther a grid counts as than a wall's line it lies on, mm: the wall's comes first.
const BEHIND: f64 = 0.5;

/// A straight wall's middle, on its centre line, and the way square to it to its left.
struct Stand {
    middle: P2,
    left: P2,
}

impl Stand {
    fn of(m: &Model, w: &Wall) -> Option<Stand> {
        let axis = walls::Axis::of(w);
        if w.arc != 0.0 || axis.length() <= TOL {
            return None;
        }
        Some(Stand { middle: axis.at(axis.length() / 2.0, walls::centre(m, w)), left: (w.end - w.start).unit().perp() })
    }

    /// How far along the wall from its middle `p` is, the way it runs.
    fn along(&self, p: P2) -> f64 {
        (p - self.middle).dot(self.left.perp() * -1.0)
    }

    /// How far to the left of the wall's centre line `l` lies; None when it isn't parallel to the wall.
    fn off(&self, (a, b): Line) -> Option<f64> {
        (a.dist(b) > TOL && self.left.dot((b - a).unit()).abs() < 1e-6).then(|| (a - self.middle).dot(self.left))
    }
}

/// Which of the two of a [`Habit`] a dimension `toward` there is.
fn hand(toward: P2) -> usize {
    usize::from(if toward.0.abs() > 1e-6 { toward.0 > 0.0 } else { toward.1 < 0.0 })
}

/// The face of a wall on its left, or its right.
fn side(left: bool) -> Face {
    if left { Face::Left } else { Face::Right }
}

impl Model {
    /// How far to the left of wall `stand`'s centre line reference `r` lies; None when it is gone, or not parallel to the wall.
    fn reference_off(&self, stand: &Stand, r: &Reference) -> Option<f64> {
        stand.off(self.reference_line(r).ok()?)
    }

    /// The lines of wall `w` a witness line may stand on, in order from its face `near`: its faces, its centre line, its core's
    /// faces and its layers' boundaries. Those that lie together are one line, called by the first of these.
    fn faces_across(&self, w: &Wall, near: Face) -> Vec<Face> {
        let layers = self.types.wall.get(&w.type_name).map(|t| t.layers.as_slice()).unwrap_or_default();
        let layers = layers.iter().filter(|l| !l.guid.is_nil()).map(|l| Face::Layer(l.guid));
        let mut lines: Vec<(f64, Face)> = Vec::new();
        for face in [near, near.flipped(), Face::Centre, Face::CoreLeft, Face::CoreRight].into_iter().chain(layers) {
            if let Some(at) = self.depth_of(w, near, face)
                && !lines.iter().any(|(x, _)| (x - at).abs() <= TOL)
            {
                lines.push((at, face));
            }
        }
        lines.sort_by(|a, b| a.0.total_cmp(&b.0));
        lines.into_iter().map(|(_, face)| face).collect()
    }

    /// The lines of wall `w` that come after its line `from`, in the order they stand from its face `near`, then round again from
    /// there: what a click on a witness line's grip, of a temporary dimension or of one placed, goes through. None along a wall.
    pub(crate) fn faces_after(&self, w: &Wall, near: Face, from: Face) -> Vec<Face> {
        let Some(at) = self.depth_of(w, near, from) else { return Vec::new() };
        let mut faces = self.faces_across(w, near);
        let past = |face: &Face, by: f64| self.depth_of(w, near, *face).is_some_and(|x| x > at + by);
        let next = faces.iter().position(|face| past(face, TOL)).unwrap_or(0);
        faces.rotate_left(next);
        faces.retain(|face| past(face, TOL) || !past(face, -TOL));
        faces
    }

    /// `r`, or where a line `prefer` names lies in the same place across its wall, that one: a core's face on the wall's centre
    /// line, say. Itself for a point, and for what isn't a wall's.
    pub fn as_preferred(&self, r: Reference, prefer: Prefer) -> Reference {
        let wall = self.elements.id(r.id).and_then(|id| self.wall(id)).filter(|_| r.point.is_none());
        let Some(w) = wall else { return r };
        let faces = prefer.faces();
        let there = |face: &&Face| self.depth_of(w, r.face, **face).is_some_and(|by| by <= TOL);
        let face = if faces.contains(&r.face) { r.face } else { faces.iter().find(there).copied().unwrap_or(r.face) };
        Reference { face, ..r }
    }

    /// How far behind wall `w`'s face `near` its line `face` lies.
    fn depth_of(&self, w: &Wall, near: Face, face: Face) -> Option<f64> {
        let off = |face| walls::reference_offset(self, w, face).and_then(Result::ok);
        Some((off(face)? - off(near)?).abs())
    }

    /// The one of `faces`, lines across wall `w` from its face `near`, that lies at `stop`; `near` where none does.
    fn face_on(&self, w: &Wall, near: Face, stop: Stop, faces: &[Face]) -> Face {
        let depth = |face| self.depth_of(w, near, face);
        let on = |face: &&Face| depth(**face).zip(depth(stop.face(near))).is_some_and(|(a, b)| (a - b).abs() <= TOL);
        faces.iter().find(on).copied().unwrap_or(near)
    }

    /// The line of wall `w` its location line is on, called as [`Model::faces_across`] calls it from its face `near`.
    fn location_face(&self, w: &Wall, near: Face) -> Face {
        let on = match w.location {
            Location::Centre => Face::Centre,
            Location::CoreCentre => Face::CoreCentre,
            Location::ExteriorFinish => Face::Left,
            Location::InteriorFinish => Face::Right,
            Location::ExteriorCore => Face::CoreLeft,
            Location::InteriorCore => Face::CoreRight,
        };
        let Some(at) = self.depth_of(w, near, on) else { return near };
        let same = |face: &Face| self.depth_of(w, near, *face).is_some_and(|x| (x - at).abs() <= TOL);
        self.faces_across(w, near).into_iter().find(same).unwrap_or(on)
    }

    /// The face of parallel wall `of` that looks at wall `stand`.
    fn near_face(&self, stand: &Stand, of: Guid) -> Face {
        let off = |face| self.reference_off(stand, &Reference::line(of, face)).map_or(f64::MAX, f64::abs);
        side(off(Face::Left) <= off(Face::Right))
    }

    /// What of element `of` a dimension across wall `stand` may measure to, from that wall outward: the lines across a straight
    /// parallel wall, or those of any other element's reference lines ([`Model::reference_lines`]) that are parallel to it.
    /// Those that lie together are one line.
    fn references_beyond(&self, stand: &Stand, of: Id) -> Vec<Reference> {
        let guid = self.guid(of);
        if let Some(Element::Wall(w)) = self.elements.get(of) {
            let faces = if w.arc == 0.0 { self.faces_across(w, self.near_face(stand, guid)) } else { Vec::new() };
            let lines = faces.into_iter().map(|face| Reference::line(guid, face));
            return lines.filter(|r| self.reference_off(stand, r).is_some()).collect();
        }
        let lines = self.reference_lines(of).into_iter();
        let mut found: Vec<(f64, Reference)> = lines.filter_map(|(r, l)| Some((stand.off(l)?.abs(), r))).collect();
        found.sort_by(|a, b| a.0.total_cmp(&b.0));
        found.dedup_by(|b, a| (a.0 - b.0).abs() <= TOL);
        found.into_iter().map(|(_, r)| r).collect()
    }

    /// The straight walls and the grids parallel to wall `id` on its level's plan, each by its middle line: where the far end of
    /// a dimension across it is most often put. Those at hand are marked while it is dragged.
    pub fn placing_marks(&self, id: Id) -> Vec<(Reference, Line)> {
        let Some((w, stand)) = self.wall(id).and_then(|w| Some((w, Stand::of(self, w)?))) else { return Vec::new() };
        let me = self.guid(id);
        self.plan_lines(w.level).into_iter().filter(|(r, l)| r.id != me && stand.off(*l).is_some()).collect()
    }

    /// `p`, a temporary dimension across wall `id`, measured. None when a reference is gone, or is no longer parallel to it.
    pub fn placed(&self, id: Id, p: &Placing) -> Option<Placed> {
        let stand = Stand::of(self, self.wall(id)?)?;
        let own = self.reference_off(&stand, &Reference::line(self.guid(id), p.own))?;
        let along = self.reference_off(&stand, &p.to)? - own;
        let (left, distance) = if along.abs() <= TOL { (p.left, 0.0) } else { (along > 0.0, along.abs()) };
        Some(Placed { from: stand.middle + stand.left * own, toward: stand.left * if left { 1.0 } else { -1.0 }, distance })
    }

    /// Whether what `p`, a temporary dimension across wall `id`, measures to still stands clear on the side of the wall it is of.
    pub fn on_its_side(&self, id: Id, p: &Placing) -> bool {
        let left = self.wall(id).and_then(|w| Stand::of(self, w)).map(|stand| stand.left);
        let (Some(left), Some(at)) = (left, self.placed(id, p)) else { return false };
        at.distance > TOL && (at.toward.dot(left) > 0.0) == p.left
    }

    /// The references an end of `p`, a temporary dimension across wall `id`, goes through in turn: its `own` end those of the
    /// wall from the side it is of, the other those of what it measures to, from the wall outward, and from anything but a wall
    /// on to the wall it would open to, so it is never left there. With `both`, for a wall with a dimension on either side, its
    /// own end goes no farther than the centre line, so the two never pass each other.
    pub fn placing_references(&self, id: Id, p: &Placing, own: bool, both: bool) -> Vec<Reference> {
        let Some((w, stand)) = self.wall(id).and_then(|w| Some((w, Stand::of(self, w)?))) else { return Vec::new() };
        if !own {
            let Some(to) = self.elements.id(p.to.id) else { return Vec::new() };
            let mut lines = self.references_beyond(&stand, to);
            if self.wall(to).is_none()
                && let Some(opens) = self.wall_placings(id, &Habit::default()).into_iter().flatten().find(|x| x.left == p.left)
                && !lines.contains(&opens.to)
            {
                lines.push(opens.to);
            }
            return lines;
        }
        let guid = self.guid(id);
        self.own_faces(w, p.left, both).into_iter().map(|face| Reference::line(guid, face)).collect()
    }

    fn own_faces(&self, w: &Wall, left: bool, both: bool) -> Vec<Face> {
        let mut faces = self.faces_across(w, side(left));
        if both && let Some(centre) = faces.iter().position(|face| *face == Face::Centre) {
            faces.truncate(centre + 1);
        }
        faces
    }

    /// Which stop an end of `p`, a temporary dimension across wall `id`, is on. None on a grid, and on a boundary of layers.
    pub fn placing_stop(&self, id: Id, p: &Placing, own: bool) -> Option<Stop> {
        if own {
            return Stop::of(p.own, side(p.left));
        }
        let stand = Stand::of(self, self.wall(id)?)?;
        self.wall(self.elements.id(p.to.id)?)?;
        Stop::of(p.to.face, self.near_face(&stand, p.to.id))
    }

    /// Keeps in `habit` where an end of `p`, a temporary dimension across wall `id`, is put, for the next wall's dimension on that
    /// side to open there; not where only this one has such a line ([`Model::placing_stop`]).
    /// With `habit` on location lines, the next opens on those, whatever is picked on this one.
    pub fn keep_placing(&self, id: Id, p: &Placing, own: bool, habit: &mut Habit) {
        if habit.location_lines {
            return;
        }
        let Some((stop, stand)) = self.placing_stop(id, p, own).zip(self.wall(id).and_then(|w| Stand::of(self, w))) else { return };
        let stops = if own { &mut habit.own } else { &mut habit.far };
        if let Some(kept) = stops.get_mut(hand(stand.left * if p.left { 1.0 } else { -1.0 })) {
            *kept = stop;
        }
    }

    /// What the far end of a dimension across wall `id` may be put on with the pointer at `at`, by the elements `near` it: their
    /// lines parallel to the wall, a grid's only within `reach` of it, from the wall outward; and of those the nearest to the
    /// pointer, square to the wall. A grid that lies on a wall's line comes after it. With a wall or a grid within `reach` it is
    /// among those alone, so what stands against a wall doesn't come between its lines, nor is what stands against wall `id`
    /// itself, its line on that wall, anything to measure to. Of the wall the nearest is on, the nearest of the lines `prefer`
    /// names stands for it, as the Dimension tool has it.
    pub fn placings_under(&self, id: Id, near: &[Id], at: P2, reach: f64, prefer: Prefer) -> (Vec<Reference>, Option<Reference>) {
        let Some((w, stand)) = self.wall(id).and_then(|w| Some((w, Stand::of(self, w)?))) else { return (Vec::new(), None) };
        let half = self.thickness(w) / 2.0;
        let building = |of: Id| matches!(self.elements.get(of), Some(Element::Wall(_) | Element::Grid(_)));
        let pointer = (at - stand.middle).dot(stand.left);
        let mut found: Vec<(f64, f64, Reference, bool)> = Vec::new();
        for of in near.iter().copied().filter(|of| *of != id) {
            let grid = matches!(self.elements.get(of), Some(Element::Grid(_)));
            let behind = if grid { BEHIND } else { 0.0 };
            for r in self.references_beyond(&stand, of) {
                let Some(out) = self.reference_off(&stand, &r) else { continue };
                let by = (out - pointer).abs();
                if (!grid || by <= reach) && (building(of) || out.abs() > half + TOL) {
                    found.push((out.abs() + behind, by + behind, r, building(of)));
                }
            }
        }
        found.sort_by(|a, b| a.0.total_cmp(&b.0));
        let first = |among: &[(f64, f64, Reference, bool)]| among.iter().min_by(|a, b| a.1.total_cmp(&b.1)).copied();
        if first(&found).is_some_and(|x| x.3) || found.iter().any(|x| x.3 && x.1 <= reach + BEHIND) {
            found.retain(|x| x.3);
        }
        let nearest = first(&found).map(|x| x.2);
        let preferred = nearest.filter(|r| self.elements.id(r.id).is_some_and(|of| self.wall(of).is_some())).and_then(|r| {
            let lines = prefer.faces().iter().map(|face| Reference { face: *face, ..r });
            let lines = lines.filter_map(|r| Some((self.reference_off(&stand, &r)?, r)));
            lines.min_by(|a, b| (a.0 - pointer).abs().total_cmp(&(b.0 - pointer).abs()))
        });
        let nearest = preferred.map_or(nearest, |(out, r)| {
            // The one line it goes by there, else one more among them (a core's centre).
            let same = found.iter().find(|x| x.2.id == r.id && (x.0 - out.abs()).abs() <= TOL).map(|x| x.2);
            if same.is_none() {
                let i = found.iter().position(|x| x.0 > out.abs()).unwrap_or(found.len());
                found.insert(i, (out.abs(), (out - pointer).abs(), r, true));
            }
            same.or(Some(r))
        });
        (found.into_iter().map(|x| x.2).collect(), nearest)
    }

    /// Straight wall `id`'s temporary dimensions across it, to its left and to its right: between the faces that look at each
    /// other, or where `habit` opens them (their location lines, where it says so), to the nearest parallel wall across from its
    /// middle on its level's plan; on a side with none, to the nearest grid that stands clear of it. Walls that overlap are measured from centre line to centre line.
    /// None for a curved wall, or a side with neither.
    pub fn wall_placings(&self, id: Id, habit: &Habit) -> [Option<Placing>; 2] {
        let Some((w, stand)) = self.wall(id).and_then(|w| Some((w, Stand::of(self, w)?))) else { return [None, None] };
        let half = self.thickness(w) / 2.0;
        let (mut walls, mut grids) = (Vec::new(), Vec::new());
        for (to, line) in self.plan_lines(w.level) {
            let Some(off) = stand.off(line).filter(|_| to.id != self.guid(id)) else { continue };
            match self.elements.id(to.id).and_then(|x| self.elements.get(x)) {
                Some(Element::Grid(_)) if off.abs() > half + TOL => grids.push((to, line)),
                Some(Element::Wall(_)) => walls.push((to, line)),
                _ => {}
            }
        }
        let opened = [true, false].map(|left| {
            let toward = stand.left * if left { 1.0 } else { -1.0 };
            let own = side(left);
            let Some(wall) = nearest(&walls, stand.middle, toward) else {
                return nearest(&grids, stand.middle, toward).map(|g| Placing { own, to: g.to, left });
            };
            let face = wall.distance - self.thickness(self.wall(self.elements.id(wall.to.id)?)?) / 2.0;
            Some(if face > half + TOL {
                Placing { own, to: Reference { face: self.near_face(&stand, wall.to.id), ..wall.to }, left }
            } else {
                Placing { own: Face::Centre, to: wall.to, left }
            })
        });
        let both = opened.iter().all(Option::is_some);
        opened.map(|p| {
            let p = p?;
            let other = self.elements.id(p.to.id).and_then(|to| self.wall(to));
            if p.own == Face::Centre {
                return Some(p);
            }
            if habit.location_lines {
                let face = other.map_or(p.to.face, |o| self.location_face(o, p.to.face));
                return Some(Placing { own: self.location_face(w, p.own), to: Reference { face, ..p.to }, ..p });
            }
            let hand = hand(stand.left * if p.left { 1.0 } else { -1.0 });
            let [own, far] = [habit.own, habit.far].map(|stops| stops.get(hand).copied().unwrap_or_default());
            let own = self.face_on(w, p.own, own, &self.own_faces(w, p.left, both));
            let face = other.map_or(p.to.face, |o| self.face_on(o, p.to.face, far, &self.faces_across(o, p.to.face)));
            Some(Placing { own, to: Reference { face, ..p.to }, ..p })
        })
    }
}
