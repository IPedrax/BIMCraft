//! How the surface pattern on each side of a wall lies when the wall says so itself (`surface_patterns`): where it starts and how far it
//! is turned, set by lining it up in a section or an elevation ([`align`]). A side that says nothing has its pattern start at the
//! project's zero, so that walls in line share their joints and courses run level round a building.
//!
//! A start is measured as the wall's doors and windows are, along it from its start end and up from its base, so a joint put
//! on a window's jamb is still there after the wall is moved, stretched or turned round.

use serde::{Deserialize, Serialize};

use super::Scale;
use super::lock::PatternLock;
use super::round::Round;
use crate::commands::micron;
use crate::drawing_plane::DrawingPlane;
use crate::engine::Session;
use crate::geom::{self, P2};
use crate::ids::Changed;
use crate::model::{Element, Face, Id, Line, MAX_COORD, Model, Reference, TOL, Wall};
use crate::walls;

/// How square to a view a plane must be to have its pattern laid there, as the cosine of the angle between: what it draws its lines past
/// (`render::surfaces`).
const FACING: f64 = 0.17;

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
/// may be null, the project's zero there: a bed joint lined up says nothing of the head joints. A slanted wall's up is up its side.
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
    /// How many times as big it is there, with the material's picture.
    #[serde(skip_serializing_if = "is_default")]
    pub scale: Scale,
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
    /// This, starting at `at` across and up ([`lies`]), measured along `way` ([`way`]), and turned `angle` degrees.
    pub(super) fn at(self, way: f64, at: P2, angle: f64) -> SidePattern {
        SidePattern { start: Start(Some(micron(P2(at.0 / way, 0.0)).0 + 0.0), Some(at.1)), angle: super::lock::half_turn(angle), ..self }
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
            s.scale.check(who, "scale")?;
            s.lock.map_or(Ok(()), |l| l.check(who))?;
        }
        Ok(())
    }
}

/// What may be null read, null being none of it.
pub(crate) fn or_none<'de, D: serde::Deserializer<'de>, T: Default + Deserialize<'de>>(d: D) -> Result<T, D::Error> {
    Ok(Option::deserialize(d)?.unwrap_or_default())
}

/// The plane of `side` of straight wall `w`: where the wall starts, at its base; across it, to the right of whoever looks at it; and up
/// it, leaning as the wall does.
pub(super) fn plane_of(m: &Model, w: &Wall, side: Side) -> ([f64; 3], [f64; 3], [f64; 3]) {
    let base = m.own_base(w);
    let (exterior, interior) = walls::faces_at(m, w, Some(base));
    let at = walls::Axis::of(w).at(0.0, if side == Side::Exterior { exterior } else { interior });
    let along = (w.end - w.start).unit();
    // A wall leans to its left.
    let (left, (sin, cos)) = (along.perp(), lean(w).sin_cos());
    let x = along * side.way();
    ([at.0, at.1, base], [x.0, x.1, 0.0], [left.0 * sin, left.1 * sin, cos])
}

/// How far wall `w` leans from upright, radians.
pub(crate) fn lean(w: &Wall) -> f64 {
    if w.slant.is_finite() { w.slant.clamp(-walls::MAX_SLANT, walls::MAX_SLANT).to_radians() } else { 0.0 }
}

/// The height that `up` mm up a side of wall `w` from its base is at.
pub(crate) fn height(m: &Model, w: &Wall, up: f64) -> f64 {
    m.own_base(w) + up * lean(w).cos()
}

/// How far across `side` of wall `w` a mm along the wall goes, to the right of whoever looks at it: round a curved wall more on the
/// outside than on the inside.
pub(super) fn way(m: &Model, w: &Wall, side: Side) -> f64 {
    let round = Round::of(m, w, side).zip(walls::Axis::of(w).radius());
    side.way() * round.map_or(1.0, |(side, wall)| side.radius() / wall)
}

/// Where a pattern starts on wall `w` unless told, as a [`Start`] measures it: at the project's zero; along a curved wall, which has no
/// joints to share with one in line, at its middle, so a bay's are the same to either side.
pub(crate) fn unset(m: &Model, w: &Wall) -> P2 {
    if w.arc != 0.0 {
        return P2(walls::Axis::of(w).length() / 2.0, -m.own_base(w));
    }
    P2(-(w.end - w.start).unit().dot(w.start), -m.own_base(w) / lean(w).cos())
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
                starts = starts.over((is - was) / lean(now).cos());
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

/// The side of wall `id` that section or elevation `view` sees, and how far across the view a mm across the side goes there. Of a curved
/// wall it is the side that faces the view the squarest somewhere, the nearer of two alike, and there.
pub fn seen(m: &Model, view: Id, id: Id) -> Result<(Side, f64), String> {
    let w = m.wall(id).ok_or_else(|| format!("{} is no wall; in an elevation a wall's pattern is lined up", m.shown(id)))?;
    let plane = DrawingPlane::of(m, view).filter(|p| p.up[2] == 1.0).ok_or("`view` is a section or an elevation")?;
    let away = || format!("wall {id} runs nearly away from this view, which shows none of its pattern");
    if w.arc != 0.0 {
        let (side, _, square) = round_seen(m, w, plane)?;
        return if square < FACING { Err(away()) } else { Ok((side, side.way() * square)) };
    }
    let across = (w.end - w.start).unit().dot(P2(plane.right[0], plane.right[1]));
    if across.abs() < FACING {
        return Err(away());
    }
    // The exterior is to a wall's left: whoever stands there sees it run to the left.
    Ok((if across < 0.0 { Side::Exterior } else { Side::Interior }, across))
}

/// The side of curved wall `w` that `view` sees, the place across it that faces the view the squarest, and how square.
fn round_seen(m: &Model, w: &Wall, view: DrawingPlane) -> Result<(Side, f64, f64), String> {
    if w.slant != 0.0 {
        return Err("a wall both curved and slanted shows no pattern to lay".into());
    }
    let of = |side: Side| {
        let round = Round::of(m, w, side)?;
        let (across, square) = round.squarest(view);
        Some((side, across, square, round.away(view, across)))
    };
    let mut sides = [Side::Exterior, Side::Interior].into_iter().filter_map(of);
    let first = sides.next().ok_or("the wall's curve is too tight to lay a pattern on")?;
    let best = sides.fold(first, |a, b| {
        let nearer = if (a.2 - b.2).abs() < 1e-3 { b.3 < a.3 } else { b.2 > a.2 };
        if nearer { b } else { a }
    });
    Ok((best.0, best.1, best.2))
}

/// What a view shows of the plane a pattern lies in, a wall's side or a roof's slope: points of that plane, across it to the right of
/// whoever looks at it and up it, as the view's own points. And back.
#[derive(Clone, Copy)]
pub(super) struct Shown {
    from: P2,
    /// Where a mm across the plane goes in the view, and a mm up it.
    x: P2,
    y: P2,
}

impl Shown {
    /// Of the plane through `at`, `x` across it and `y` up it, as `view` shows it: none where it faces away from the view or runs nearly
    /// along where that looks, its lines too close together to read.
    pub(super) fn on(view: DrawingPlane, at: [f64; 3], x: [f64; 3], y: [f64; 3]) -> Option<Shown> {
        let way = |v: [f64; 3]| {
            let on = |axis: [f64; 3]| (0..3).map(|i| axis[i] * v[i]).sum::<f64>();
            P2(on(view.right), on(view.up))
        };
        let shown = Shown { from: view.project(at), x: way(x), y: way(y) };
        // As the plane's own axes are square and a mm long, this is the cosine of how far it is turned from the view.
        (shown.from.is_finite() && shown.x.cross(shown.y) >= FACING).then_some(shown)
    }

    /// The same, points of the plane counted from `across` further left.
    pub(super) fn counted_from(self, across: f64) -> Shown {
        Shown { from: self.from - self.x * across, ..self }
    }

    /// Of the side of wall `id` that `view` sees. Round a curved wall it holds about `x` along the view's line alone, by default where the
    /// side faces the view the squarest.
    fn of(m: &Model, view: Id, id: Id, x: Option<f64>) -> Result<(Side, Shown), String> {
        let (side, _) = seen(m, view, id)?;
        let (Some(w), Some(plane)) = (m.wall(id), DrawingPlane::of(m, view)) else { return Err(format!("no wall {id}")) };
        if w.arc != 0.0 {
            let (_, squarest, _) = round_seen(m, w, plane)?;
            let round = Round::of(m, w, side).ok_or_else(|| format!("wall {id} has no side to lay a pattern on"))?;
            let shown = match x {
                Some(x) => round.across(plane, x).and_then(|at| round.shown(plane, at)),
                None => round.shown(plane, squarest),
            };
            let shown = shown.ok_or_else(|| format!("wall {id} shows none of its {} side's pattern there", side.name()))?;
            return Ok((side, shown));
        }
        let (at, x, y) = plane_of(m, w, side);
        let shown =
            Shown::on(plane, at, x, y).ok_or_else(|| format!("wall {id} leans away from this view, which shows none of its pattern"))?;
        Ok((side, shown))
    }

    /// How far across the plane and up it `v` of the view goes.
    fn over(&self, v: P2) -> P2 {
        let k = 1.0 / self.x.cross(self.y);
        P2(v.cross(self.y) * k, self.x.cross(v) * k)
    }

    pub(super) fn on_side(&self, p: P2) -> P2 {
        self.over(p - self.from)
    }

    fn in_view(&self, p: P2) -> P2 {
        self.from + self.x * p.0 + self.y * p.1
    }

    /// How the pattern that starts at `lies` as `was` says lies once its line `line` lies on the line `to`, both in the view's terms: the
    /// whole pattern turned the short way where they don't run the same way, then moved across. A line level on the plane moves the
    /// pattern up or down alone, and one straight up it along, so the other joints stay in line with the next one's. `way` says which way
    /// its start is measured along ([`way`]).
    pub(super) fn aligned(&self, was: SidePattern, lies: P2, way: f64, line: Line, to: Line) -> SidePattern {
        let (line, to) = ((self.on_side(line.0), self.on_side(line.1)), (self.on_side(to.0), self.on_side(to.1)));
        let (at, turn) = super::lock::onto(lies, line, to);
        if turn != 0.0 {
            return was.at(way, at, was.angle + turn);
        }
        let runs = |x: f64, y: f64| geom::parallel(line.0, line.1, P2(0.0, 0.0), P2(x, y));
        let now = was.at(way, at, was.angle);
        let start = Start(if runs(1.0, 0.0) { was.start.0 } else { now.start.0 }, if runs(0.0, 1.0) { was.start.1 } else { now.start.1 });
        SidePattern { start, ..now }
    }

    /// The same turned `by` degrees counter-clockwise about the view's point `about`, as the view shows it: seen askew, a turn on the
    /// plane is another.
    pub(super) fn turned(&self, was: SidePattern, lies: P2, way: f64, about: P2, by: f64) -> SidePattern {
        let by = by.to_radians();
        let at = micron(self.on_side(super::lock::turned_about(self.in_view(lies), about, by)));
        let (sin, cos) = was.angle.to_radians().sin_cos();
        let runs = self.over(super::lock::turned_about(self.x * cos + self.y * sin, P2(0.0, 0.0), by));
        was.at(way, at, runs.1.atan2(runs.0).to_degrees())
    }

    /// The same moved `by` mm in the view. Moved along or up the plane alone, it says nothing of the other way, as [`Shown::aligned`]
    /// doesn't.
    pub(super) fn moved(&self, was: SidePattern, lies: P2, way: f64, by: P2) -> SidePattern {
        let by = self.over(by);
        let now = was.at(way, micron(lies + by), was.angle);
        let start =
            Start(if by.0.abs() < 1e-6 { was.start.0 } else { now.start.0 }, if by.1.abs() < 1e-6 { was.start.1 } else { now.start.1 });
        SidePattern { start, ..now }
    }
}

/// The line `on` of the side of wall `id` that `view` sees (across it and up from its base, as [`super::lock`] lays it) in the view.
pub fn in_view(m: &Model, view: Id, id: Id, on: Line) -> Option<Line> {
    let (_, shown) = Shown::of(m, view, id, None).ok()?;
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
        // Each slope is its top's line, then its underside's, which the roof hides where another of its slopes is in front.
        let seen = |id: Id| slopes(m, view, id).into_iter().step_by(if super::slope::at(m, Some(view), id, at).is_some() { 2 } else { 1 });
        nearest(roofs.into_iter().flat_map(seen).collect())
            .filter(|(r, _)| m.elements.id(r.id).is_some_and(|id| crate::graphics::Look::of(m, view).shows(id)))
    };
    nearest(lines.collect()).or_else(slope)
}

/// How the pattern that section or elevation `view` shows of wall `id` lies once its line `line` lies on the line `to`, both in the
/// view's terms (along its line, and up): the whole pattern turned the short way where they don't run the same way, then moved across.
/// A level line moves the pattern up or down alone, and an upright one along, so the other joints stay in line with the next walls'.
/// Round a curved wall `to` is level or upright, and the pattern turns as it runs where `line` is.
pub fn align(m: &Model, view: Id, id: Id, line: Line, to: Line) -> Result<(Side, SidePattern), String> {
    let (side, _) = seen(m, view, id)?;
    if crate::render::surface_pattern(m, id, side).is_none() {
        return Err(format!("wall {id}'s {} shows no pattern of lines", side.name()));
    }
    if ![line.0, line.1, to.0, to.1].iter().all(|p| p.is_finite()) || line.0.dist(line.1) < TOL || to.0.dist(to.1) < TOL {
        return Err("a line of no length, or no number, can't be lined up".into());
    }
    let Some(w) = m.wall(id) else { return Err(format!("no wall {id}")) };
    let (_, shown) = Shown::of(m, view, id, Some((line.0.0 + line.1.0) / 2.0))?;
    let to = if w.arc == 0.0 {
        to
    } else if geom::parallel(to.0, to.1, P2(0.0, 0.0), P2(1.0, 0.0)) {
        // Level, it is as high wherever it lies.
        (P2(line.0.0, to.0.1), P2(line.0.0 + 1000.0, to.0.1))
    } else if geom::parallel(to.0, to.1, P2(0.0, 0.0), P2(0.0, 1.0)) {
        // As far round the wall as it is, not as far as it looks from where the line is.
        let there = DrawingPlane::of(m, view).and_then(|plane| Round::of(m, w, side)?.across(plane, to.0.0));
        let x = shown
            .in_view(P2(
                there.ok_or_else(|| {
                    format!("that line passes beside wall {id}, which curves: pick an upright line that crosses its {}", side.name())
                })?,
                0.0,
            ))
            .0;
        (P2(x, 0.0), P2(x, 1000.0))
    } else {
        return Err(format!("wall {id} is curved: its pattern is lined up with a level or an upright line"));
    };
    Ok((side, shown.aligned(w.surface_patterns.of(side), lies(m, w, side), way(m, w, side), line, to)))
}

/// The pattern `view` shows of wall `id`, turned `by` degrees counter-clockwise about the view's point `about`.
pub fn turned(m: &Model, view: Id, id: Id, about: P2, by: f64) -> Result<(Side, SidePattern), String> {
    let (side, shown) = Shown::of(m, view, id, Some(about.0)).or_else(|_| Shown::of(m, view, id, None))?;
    let Some(w) = m.wall(id) else { return Err(format!("no wall {id}")) };
    Ok((side, shown.turned(w.surface_patterns.of(side), lies(m, w, side), way(m, w, side), about, by)))
}

/// The pattern `view` shows of wall `id`, moved `by` mm across the view and up it. Moved along or up alone, it says nothing of the
/// other way, as [`align`] doesn't.
pub fn moved(m: &Model, view: Id, id: Id, by: P2) -> Result<(Side, SidePattern), String> {
    let (side, shown) = Shown::of(m, view, id, None)?;
    let Some(w) = m.wall(id) else { return Err(format!("no wall {id}")) };
    Ok((side, shown.moved(w.surface_patterns.of(side), lies(m, w, side), way(m, w, side), by)))
}

/// Where the pattern on `side` of wall `w` starts: across that side from the wall's start end, to the right of whoever looks at it, and
/// up from the wall's base.
pub(crate) fn lies(m: &Model, w: &Wall, side: Side) -> P2 {
    let (start, zero) = (w.surface_patterns.of(side).start, unset(m, w));
    P2(way(m, w, side) * start.0.unwrap_or(zero.0), start.1.unwrap_or(zero.1))
}

#[cfg(test)]
mod tests;
