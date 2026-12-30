//! Where a truss drawn between two points goes: its ends on its walls' outside faces, the roof over it and the height it bears
//! at. What a tool or a command works out once, as the truss is placed; the truss keeps the result and knows no wall.

use super::{Truss, outline};
use crate::geom::{self, P2};
use crate::ids::{Guid, Id};
use crate::model::{Element, Model, TOL, Wall};
use crate::walls::{self, Axis, Face};

/// A place found for a truss.
#[derive(Clone, Debug, PartialEq)]
pub struct Place {
    pub start: P2,
    pub end: P2,
    pub level: Guid,
    pub offset: f64,
    pub roof: Option<Guid>,
    /// How far its top chords run past its start and its end: 0 past one inside the roof, none, to the roof's edge.
    pub overhangs: [Option<f64>; 2],
}

/// The place of a truss drawn from `a` to `b` on the plan of `level`: each end that is on a wall there goes to the wall's
/// outside face, of its core where it has one. It is under the lowest roof that covers it, and bears where [`bearing`] says; with
/// nothing to say, on `level`.
pub fn between(m: &Model, level: Guid, a: P2, b: P2) -> Place {
    let elevation = m.elevation(level);
    let walls = walls_at(m, elevation);
    let on = |at: P2, other: P2| under_end(m, &walls, at).and_then(|id| outside(m, id, at, other).map(|q| (id, q)));
    let (first, last) = (on(a, b), on(b, a));
    let (start, end) = (first.map_or(a, |x| x.1), last.map_or(b, |x| x.1));
    let roof = over(m, start, end);
    let bears = bearing(m, [first, last].map(|x| x.map(|x| x.0)), roof);
    let offset = bears.map_or(0.0, |z| ((z - elevation) * 1e3).round() / 1e3);
    let tidy = |q: P2| P2((q.0 * 1e3).round() / 1e3, (q.1 * 1e3).round() / 1e3);
    let (start, end) = (tidy(start), tidy(end));
    let held = [first, last].map(|x| x.map(|x| x.0));
    Place { start, end, level, offset, roof, overhangs: tails(m, &walls, held, roof, start, end) }
}

/// How far a truss's top chords run past each end under `roof`: none, to its edge, where the end is at an eave; 0 where another
/// of `walls` stands between the end and that edge, as past an inside wall, so the roof there is another truss's.
fn tails(m: &Model, walls: &[(Id, &Wall)], held: [Option<Id>; 2], roof: Option<Guid>, start: P2, end: P2) -> [Option<f64>; 2] {
    let reach = || {
        let level = m.levels().first().map(|(id, _)| m.guid(*id))?;
        let t = Truss { attach_top: Some(roof?), ..Truss::plain(level, start, end) };
        let top = outline::under_roof(super::under(m, &t)?.as_ref().as_ref().ok()?, &t).ok()?;
        Some([t.at(top.first()?.0, 0.0), t.at(top.last()?.0, 0.0)])
    };
    let Some(edges) = reach() else { return [None, None] };
    let mut out = [None, None];
    for (((tail, from), to), own) in out.iter_mut().zip([start, end]).zip(edges).zip(held) {
        if walls.iter().any(|(id, w)| Some(*id) != own && geom::crossing(from, to, w.start, w.end).is_some()) {
            *tail = Some(0.0);
        }
    }
    out
}

/// The straight walls that stand at `elevation` or end there, or within a step over it.
fn walls_at(m: &Model, elevation: f64) -> Vec<(Id, &Wall)> {
    let (lo, hi) = (elevation - 1.0, elevation + 1200.0);
    let near = |w: &Wall| m.base_z(w) <= hi && m.top_z(w) >= lo;
    let all = m.lookup().walls_between(lo, hi).into_iter().filter_map(|id| Some((id, m.wall(id)?)));
    all.filter(|(_, w)| w.arc == 0.0 && near(w)).collect()
}

/// The one of `walls` that `at` is on in plan; the highest, where they stand on each other.
fn under_end(m: &Model, walls: &[(Id, &Wall)], at: P2) -> Option<Id> {
    let holds = |w: &Wall| {
        let axis = Axis::of(w);
        // How far along its line `at` is, off either end of it too, which `project` never says.
        let s = (at - axis.start).dot((axis.end - axis.start).unit());
        let (left, right) = walls::faces(m, w);
        // Past its end as far as a corner's mitre goes.
        let past = (left - right).abs() + 1.0;
        (right - 1.0..=left + 1.0).contains(&axis.project(at).1) && (-past..=axis.length() + past).contains(&s)
    };
    walls.iter().filter(|(_, w)| holds(w)).max_by(|a, b| m.top_z(a.1).total_cmp(&m.top_z(b.1))).map(|(id, _)| *id)
}

/// The height a truss under `roof` bears at: the top of the `walls` its ends are on, the higher where they
/// differ; with none, the roof's base; none with neither. A wall attached to the roof counts as high as it would be unattached:
/// where it ends now is the roof's slope, not what a truss stands on.
pub(crate) fn bearing(m: &Model, walls: [Option<Id>; 2], roof: Option<Guid>) -> Option<f64> {
    let own = |w: &Wall| if w.attach_top.is_none() { m.top_z(w) } else { m.top_z(&Wall { attach_top: None, ..w.clone() }) };
    let tops = walls.into_iter().flatten().filter_map(|id| m.wall(id)).map(own);
    tops.reduce(f64::max).or_else(|| match roof.and_then(|g| m.elements.get(g)) {
        Some(Element::Roof(r)) => Some(m.elevation(r.level) + r.offset),
        _ => None,
    })
}

/// Where the line from `other` through `at` leaves wall `id`: on its outside face, of its core where it has one. None where the
/// line runs along the wall.
fn outside(m: &Model, id: Id, at: P2, other: P2) -> Option<P2> {
    let line = |face: Face| walls::face_line_plan(m, id, face, 0.0).or_else(|| walls::face_line_plan(m, id, face.with_core(false), 0.0));
    let along = (at - other).unit();
    [Face::ExteriorCore, Face::InteriorCore]
        .into_iter()
        .filter_map(line)
        .filter(|l| (l.end() - l.start()).unit().cross(along).abs() > 0.1)
        .filter_map(|l| geom::line_intersection(other, at, l.start(), l.end()))
        .filter(|q| (*q - other).dot(along) > TOL)
        .max_by(|p, q| (*p - other).dot(along).total_cmp(&(*q - other).dot(along)))
}

/// The lowest roof that covers a truss from `start` to `end`.
pub(crate) fn over(m: &Model, start: P2, end: P2) -> Option<Guid> {
    let middle = (start + end) * 0.5;
    let level = m.levels().first().map(|(id, _)| m.guid(*id))?;
    m.rare("roof")
        .into_iter()
        .filter_map(|id| {
            let mut t = Truss::plain(level, start, end);
            t.attach_top = Some(m.guid(id));
            let under = super::under(m, &t)?;
            let top = outline::under_roof(under.as_ref().as_ref().ok()?, &t).ok()?;
            Some((m.guid(id), outline::on(&top, middle.dist(start))))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(g, _)| g)
}
