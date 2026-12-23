//! How the surface pattern on each side of a wall lies when the wall says so itself (`surface_patterns`): where it starts and how far it
//! is turned, set by lining it up in a section or an elevation ([`align`]). A side that says nothing has its pattern start at the
//! project's zero, so that walls in line share their joints and courses run level round a building.
//!
//! A start is measured as the wall's doors and windows are, along it from its start end and up from its base, so a joint put
//! on a window's jamb is still there after the wall is moved, stretched or turned round.

use serde::{Deserialize, Serialize};

use super::lock::PatternLock;
use crate::commands::micron;
use crate::drawing_plane::DrawingPlane;
use crate::engine::Session;
use crate::geom::{self, P2};
use crate::ids::Changed;
use crate::model::{Element, Face, Id, Line, MAX_COORD, Model, Reference, TOL, Wall};

/// A side of a wall.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Side {
    Exterior,
    Interior,
}

impl Side {
    pub fn name(self) -> &'static str {
        match self {
            Side::Exterior => "exterior",
            Side::Interior => "interior",
        }
    }

    /// Which way a wall runs to whoever looks at the side: 1 to the right, -1 to the left, as they see its exterior.
    pub(super) fn way(self) -> f64 {
        if self == Side::Exterior { -1.0 } else { 1.0 }
    }
}

/// Where a pattern starts on a side of a wall: mm along the wall from its start end, and up from its base, `[along, up]`. Either
/// may be null, the project's zero there: a bed joint lined up says nothing of the head joints.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Start(pub Option<f64>, pub Option<f64>);

/// How the pattern on a side of a wall lies there: where it starts, and how far it is turned about that point, degrees
/// counter-clockwise as whoever looks at that side sees it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SidePattern {
    #[serde(skip_serializing_if = "is_default")]
    pub start: Start,
    #[serde(skip_serializing_if = "is_default")]
    pub angle: f64,
    /// What it is locked to, and follows.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lock: Option<PatternLock>,
}

/// How the pattern on each side of a wall lies.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SidePatterns {
    #[serde(deserialize_with = "or_none", skip_serializing_if = "is_default")]
    pub exterior: SidePattern,
    #[serde(deserialize_with = "or_none", skip_serializing_if = "is_default")]
    pub interior: SidePattern,
}

impl SidePattern {
    /// This, starting at `at` across and up `side` ([`lies`]) and turned `angle` degrees.
    pub(super) fn at(self, side: Side, at: P2, angle: f64) -> SidePattern {
        SidePattern { start: Start(Some(side.way() * at.0 + 0.0), Some(at.1)), angle: super::lock::half_turn(angle), ..self }
    }
}

fn is_default<T: Default + PartialEq>(x: &T) -> bool {
    *x == T::default()
}

impl SidePatterns {
    pub fn is_none(&self) -> bool {
        is_default(self)
    }

    pub fn of(&self, side: Side) -> SidePattern {
        match side {
            Side::Exterior => self.exterior,
            Side::Interior => self.interior,
        }
    }

    pub fn set(&mut self, side: Side, to: SidePattern) {
        match side {
            Side::Exterior => self.exterior = to,
            Side::Interior => self.interior = to,
        }
    }

    fn each(self, f: impl Fn(SidePattern) -> SidePattern) -> SidePatterns {
        SidePatterns { exterior: f(self.exterior), interior: f(self.interior) }
    }

    /// Its ways along, `f` of what they were.
    fn along(self, f: impl Fn(f64) -> f64) -> SidePatterns {
        self.each(|s| SidePattern { start: Start(s.start.0.map(|a| micron(P2(f(a), 0.0)).0), s.start.1), ..s })
    }

    /// Of the wall run back the other way, `length` long: flipped, its finishes changing places and their patterns with them, or
    /// its mirror image. Either way a side is then seen from behind where it was, so what climbed to the right climbs to the left,
    /// and siding laid along a roof's slope still lies along it.
    pub fn reversed(self, length: f64) -> SidePatterns {
        self.along(|a| length - a).each(|s| SidePattern {
            angle: 0.0 - s.angle,
            lock: s.lock.map(|l| PatternLock { turned: 0.0 - l.turned, ..l }),
            ..s
        })
    }

    /// Of a wall that starts `by` further along the same line.
    pub fn from(self, by: f64) -> SidePatterns {
        self.along(|a| a - by)
    }

    /// Of the wall `k` times as long.
    pub fn longer(self, k: f64) -> SidePatterns {
        self.along(|a| a * k)
    }

    /// Of a wall whose base came up `by` under courses that stay.
    fn over(self, by: f64) -> SidePatterns {
        self.each(|s| SidePattern { start: Start(s.start.0, s.start.1.map(|u| micron(P2(0.0, u - by)).1)), ..s })
    }

    pub fn check(&self, who: &str) -> Result<(), String> {
        for s in [self.exterior, self.interior] {
            if ![s.start.0, s.start.1].into_iter().flatten().all(|x| x.is_finite() && x.abs() <= MAX_COORD) {
                return Err(format!(
                    "{who}: a side's `start` in `surface_patterns` is [along the wall, up from its base], numbers within {MAX_COORD} mm"
                ));
            }
            if !(s.angle.is_finite() && s.angle.abs() <= 360.0) {
                return Err(format!("{who}: a side's `angle` in `surface_patterns` is degrees between -360 and 360"));
            }
            s.lock.map_or(Ok(()), |l| l.check(who))?;
        }
        Ok(())
    }
}

/// What may be null read, null being none of it.
pub(crate) fn or_none<'de, D: serde::Deserializer<'de>, T: Default + Deserialize<'de>>(d: D) -> Result<T, D::Error> {
    Ok(Option::deserialize(d)?.unwrap_or_default())
}

/// Where the project's zero, which a pattern starts at unless told, is on wall `w` as a [`Start`] measures it.
pub(super) fn unset(m: &Model, w: &Wall) -> P2 {
    P2(-(w.end - w.start).unit().dot(w.start), -m.own_base(w))
}

/// After a command: the starts of each wall whose start end or whose base alone it moved, where they were on the building, as
/// its doors and windows are kept. A wall moved or raised whole takes them along.
pub(crate) fn keep(s: &mut Session, before: &Model) {
    let Changed::Ids(ids) = s.model.elements.changed_since(&before.elements) else { return };
    let kept: Vec<(Id, SidePatterns)> = ids
        .into_iter()
        .filter_map(|id| {
            let (old, now) = (before.wall(id)?, s.model.wall(id)?);
            let mut starts = now.surface_patterns;
            if starts.is_none() || old.surface_patterns != starts {
                return None;
            }
            if old.arc == 0.0 && now.arc == 0.0 && old.end == now.end && old.start != now.start {
                starts = starts.from((now.start - old.start).dot((now.end - now.start).unit()));
            }
            let (was, is) = (before.own_base(old), s.model.own_base(now));
            if (was - is).abs() > 1e-6 && (before.top_z(old) - s.model.top_z(now)).abs() < 1e-6 {
                starts = starts.over(is - was);
            }
            (starts != now.surface_patterns).then_some((id, starts))
        })
        .collect();
    for (id, starts) in kept {
        if let Some(Element::Wall(w)) = s.model_mut().elements.get_mut(id) {
            w.surface_patterns = starts;
        }
    }
}

/// The side of straight upright wall `id` that section or elevation `view` sees, and how far across the view a mm along the wall goes.
pub fn seen(m: &Model, view: Id, id: Id) -> Result<(Side, f64), String> {
    let w = m.wall(id).ok_or_else(|| format!("{} is no wall; in an elevation a wall's pattern is lined up", m.shown(id)))?;
    if w.slant != 0.0 || w.arc != 0.0 {
        return Err(format!("wall {id} is curved or slanted: its pattern can't be turned or lined up"));
    }
    let plane = DrawingPlane::of(m, view).filter(|p| p.up[2] == 1.0).ok_or("`view` is a section or an elevation")?;
    let across = (w.end - w.start).unit().dot(P2(plane.right[0], plane.right[1]));
    if across.abs() < 0.17 {
        return Err(format!("wall {id} runs nearly away from this view, which shows none of its pattern"));
    }
    // The exterior is to a wall's left: whoever stands there sees it run to the left.
    Ok((if across < 0.0 { Side::Exterior } else { Side::Interior }, across))
}

/// What `view` shows as points of the side of wall `id` that it sees: across it to the right, as the view goes, from the wall's start
/// end, and up from the wall's base. And back.
struct Shown {
    from: P2,
    /// How far across the view a mm across the side goes.
    by: f64,
}

impl Shown {
    fn of(m: &Model, view: Id, id: Id) -> Result<(Side, Shown), String> {
        let (side, across) = seen(m, view, id)?;
        let (Some(w), Some(plane)) = (m.wall(id), DrawingPlane::of(m, view)) else { return Err(format!("no wall {id}")) };
        Ok((side, Shown { from: plane.project([w.start.0, w.start.1, m.own_base(w)]), by: across.abs() }))
    }

    fn on_side(&self, p: P2) -> P2 {
        P2((p.0 - self.from.0) / self.by, p.1 - self.from.1)
    }

    fn in_view(&self, p: P2) -> P2 {
        P2(p.0 * self.by + self.from.0, p.1 + self.from.1)
    }
}

/// The line `on` of the side of wall `id` that `view` sees (across it and up from its base, as [`super::lock`] lays it) in the view.
pub fn in_view(m: &Model, view: Id, id: Id, on: Line) -> Option<Line> {
    let (_, shown) = Shown::of(m, view, id).ok()?;
    Some((shown.in_view(on.0), shown.in_view(on.1)))
}

/// The slopes of roof `id` that section or elevation `view` sees edge on, by the footprint's edge each rises from: the line of its top
/// there and that of its underside, in the view's terms. What siding on a dormer's cheek is laid along.
pub fn slopes(m: &Model, view: Id, id: Id) -> Vec<(Reference, Line)> {
    let (Some(Element::Roof(roof)), Some(plane)) = (m.elements.get(id), DrawingPlane::of(m, view).filter(|p| p.up[2] == 1.0)) else {
        return Vec::new();
    };
    let right = P2(plane.right[0], plane.right[1]);
    let mut out = Vec::new();
    for (edge, (rings, p)) in m.roof_faces_by_edge(roof).unwrap_or_default() {
        let along = p.g.dot(right);
        // Level across what the view looks along, and not flat.
        if along.abs() < 1e-6 || p.g.cross(right).abs() > 1e-6 * along.abs() {
            continue;
        }
        let ends = rings.iter().flatten().map(|q| (q.dot(right), p.z + p.g.dot(*q)));
        let Some((lo, hi)) = ends.fold(None, |at: Option<((f64, f64), (f64, f64))>, q| {
            let (lo, hi) = at.unwrap_or((q, q));
            Some((if q.0 < lo.0 { q } else { lo }, if q.0 > hi.0 { q } else { hi }))
        }) else {
            continue;
        };
        let zero = P2(plane.origin[0], plane.origin[1]).dot(right);
        let to = Reference::line(m.guid(id), Face::Edge(edge as u32));
        for over in [m.roof_rise(roof, &p), 0.0] {
            out.push((to, (P2(lo.0 - zero, lo.1 + over), P2(hi.0 - zero, hi.1 + over))));
        }
    }
    out
}

/// What a pattern is lined up with at `at` in section or elevation `view`, within `near` mm: a line of `hovered`, the element under
/// the cursor, or of a roof's slope the view shows edge on.
pub fn reference_at(m: &Model, view: Id, hovered: Option<Id>, at: P2, near: f64) -> Option<(Reference, Line)> {
    let of = m.guid(view);
    let lines = hovered.into_iter().flat_map(|id| crate::drawing_plane::references(m, of, id)).filter(|(r, _)| r.point.is_none());
    // A grid's line, and a level's, is as long as the view.
    let away = |(r, (a, b)): &(Reference, Line)| {
        let datum = matches!(m.elements.get(r.id), Some(Element::Grid(_) | Element::Level(_)));
        if datum { (at - *a).cross((*b - *a).unit()).abs() } else { geom::dist_to_segment(at, *a, *b) }
    };
    let nearest = |lines: Vec<(Reference, Line)>| {
        lines.into_iter().map(|l| (away(&l), l)).filter(|(d, _)| *d <= near).min_by(|a, b| a.0.total_cmp(&b.0)).map(|(_, l)| l)
    };
    let slope = || {
        let roofs = m.lookup().other().filter(|id| matches!(m.elements.get(*id), Some(Element::Roof(_)))).collect::<Vec<_>>();
        nearest(roofs.into_iter().flat_map(|id| slopes(m, view, id)).collect())
            .filter(|(r, _)| m.elements.id(r.id).is_some_and(|id| crate::graphics::Look::of(m, view).shows(id)))
    };
    nearest(lines.collect()).or_else(slope)
}

/// How the pattern that section or elevation `view` shows of wall `id` lies once its line `line` lies on the line `to`, both in the
/// view's terms (along its line, and up): the whole pattern turned the short way where they don't run the same way, then moved across.
/// A level line moves the pattern up or down alone, and an upright one along, so the other joints stay in line with the next walls'.
pub fn align(m: &Model, view: Id, id: Id, line: Line, to: Line) -> Result<(Side, SidePattern), String> {
    let (side, shown) = Shown::of(m, view, id)?;
    if crate::render::surface_pattern(m, id, side).is_none() {
        return Err(format!("wall {id}'s {} shows no pattern of lines", side.name()));
    }
    if ![line.0, line.1, to.0, to.1].iter().all(|p| p.is_finite()) || line.0.dist(line.1) < TOL || to.0.dist(to.1) < TOL {
        return Err("a line of no length, or no number, can't be lined up".into());
    }
    let (line, to) = ((shown.on_side(line.0), shown.on_side(line.1)), (shown.on_side(to.0), shown.on_side(to.1)));
    let Some(w) = m.wall(id) else { return Err(format!("no wall {id}")) };
    let was = w.surface_patterns.of(side);
    let (at, turn) = super::lock::onto(lies(m, w, side), line, to);
    if turn != 0.0 {
        return Ok((side, was.at(side, at, was.angle + turn)));
    }
    let runs = |x: f64, y: f64| geom::parallel(line.0, line.1, P2(0.0, 0.0), P2(x, y));
    let now = was.at(side, at, was.angle);
    let start = Start(if runs(1.0, 0.0) { was.start.0 } else { now.start.0 }, if runs(0.0, 1.0) { was.start.1 } else { now.start.1 });
    Ok((side, SidePattern { start, ..now }))
}

/// The pattern `view` shows of wall `id`, turned `by` degrees counter-clockwise about the view's point `about`.
pub fn turned(m: &Model, view: Id, id: Id, about: P2, by: f64) -> Result<(Side, SidePattern), String> {
    let (side, shown) = Shown::of(m, view, id)?;
    let Some(w) = m.wall(id) else { return Err(format!("no wall {id}")) };
    let was = w.surface_patterns.of(side);
    let at = micron(super::lock::turned_about(lies(m, w, side), shown.on_side(about), by.to_radians()));
    Ok((side, was.at(side, at, was.angle + by)))
}

/// The pattern `view` shows of wall `id`, moved `by` mm across the view and up it. Moved along or up alone, it says nothing of the
/// other way, as [`align`] doesn't.
pub fn moved(m: &Model, view: Id, id: Id, by: P2) -> Result<(Side, SidePattern), String> {
    let (side, shown) = Shown::of(m, view, id)?;
    let Some(w) = m.wall(id) else { return Err(format!("no wall {id}")) };
    let was = w.surface_patterns.of(side);
    let now = was.at(side, micron(lies(m, w, side) + P2(by.0 / shown.by, by.1)), was.angle);
    let start = Start(if by.0 == 0.0 { was.start.0 } else { now.start.0 }, if by.1 == 0.0 { was.start.1 } else { now.start.1 });
    Ok((side, SidePattern { start, ..now }))
}

/// Where the pattern on `side` of wall `w` starts: across that side from the wall's start end, to the right of whoever looks at it, and
/// up from the wall's base.
pub(super) fn lies(m: &Model, w: &Wall, side: Side) -> P2 {
    let (start, zero) = (w.surface_patterns.of(side).start, unset(m, w));
    P2(side.way() * start.0.unwrap_or(zero.0), start.1.unwrap_or(zero.1))
}

#[cfg(test)]
mod tests;
