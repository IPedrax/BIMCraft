//! A pattern turned and moved by one of its lines ([`onto`]), and locked to what it was lined up with ([`PatternLock`]): paving that
//! keeps to a wall that is moved or turned. The pattern follows its reference; the reference never follows the pattern.
//!
//! On a wall's side the line is where the reference's plane meets that side: a roof's slope, so the siding on a dormer's cheek keeps to
//! the roof it stands on, a level, or a window's head or jamb.
//!
//! The lock holds how the pattern lies on its reference's line: how far it is turned from it, and how far across it the pattern
//! starts. After each command [`by_hand`] ends the locks of the patterns it moved itself, and [`keep`] lays the others again.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::side::{self, Side, SidePattern};
use crate::commands::micron;
use crate::engine::Session;
use crate::geom::{self, P2};
use crate::ids::Changed;
use crate::model::{Ceiling, Element, Face, Guid, Id, Line, MAX_COORD, Model, Reference, TOL, Wall};

/// How far from where its lock has it a pattern may lie, mm and degrees: numbers are kept to a micron.
const SLACK: f64 = 0.02;

/// What a pattern is locked to, and how it lies on that.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PatternLock {
    /// The line: an element's, as a dimension names it, or a roof's slope, `edge` being the footprint's edge it rises from.
    pub to: Reference,
    /// Degrees counter-clockwise from the line to the pattern.
    #[serde(default, skip_serializing_if = "zero")]
    pub turned: f64,
    /// How far across the line the pattern starts, mm: to its left in plan, up from it on a wall's side.
    #[serde(default, skip_serializing_if = "zero")]
    pub across: f64,
}

fn zero(x: &f64) -> bool {
    *x == 0.0
}

impl PatternLock {
    pub fn check(&self, who: &str) -> Result<(), String> {
        let ok = self.turned.is_finite() && self.turned.abs() <= 360.0 && self.across.is_finite() && self.across.abs() <= 10.0 * MAX_COORD;
        if !ok {
            return Err(format!("{who}: its pattern's lock is `turned` -360 to 360 degrees and `across` mm within the model's limits"));
        }
        if self.to.link.is_some() || self.to.point.is_some() {
            return Err(format!("{who}: its pattern is locked to a line of an element of this project"));
        }
        Ok(())
    }
}

/// Where a pattern that starts at `at` starts once its line `line` lies on the line `to`, and how far it is turned for that, degrees:
/// the short way, about the middle of `line`, then across `to` alone. Not turned where they run the same way.
pub(crate) fn onto(at: P2, line: Line, to: Line) -> (P2, f64) {
    use std::f64::consts::{FRAC_PI_2, PI};
    let (way, onto) = (line.1 - line.0, to.1 - to.0);
    if geom::parallel(line.0, line.1, to.0, to.1) {
        let out = onto.unit().perp();
        return (micron(at + out * (to.0 - line.0).dot(out)), 0.0);
    }
    let turn = (way.cross(onto).atan2(way.dot(onto)) + FRAC_PI_2).rem_euclid(PI) - FRAC_PI_2;
    let (about, out) = ((line.0 + line.1) * 0.5, onto.unit().perp());
    (micron(turned_about(at, about, turn) + out * (to.0 - about).dot(out)), turn.to_degrees())
}

/// `p` turned `by` radians about `about`.
pub(crate) fn turned_about(p: P2, about: P2, by: f64) -> P2 {
    let (v, (sin, cos)) = (p - about, by.sin_cos());
    about + P2(v.0 * cos - v.1 * sin, v.0 * sin + v.1 * cos)
}

/// `angle` degrees between half a turn either way, without float noise.
pub(crate) fn half_turn(angle: f64) -> f64 {
    let a = (((angle + 180.0).rem_euclid(360.0) - 180.0) * 1e6).round() / 1e6 + 0.0;
    if a <= -180.0 { 180.0 } else { a }
}

/// Which of an element's patterns: the one that lies in plan on a region, a floor or a toposolid, that of a wall's side,
/// or that of a roof's slope, by the edge of the footprint it rises from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    Plan,
    Side(Side),
    Slope(u32),
}

/// How an element's pattern lies: where it starts, how far it is turned (degrees), and what it is locked to. On a wall's side, across
/// it to the right of whoever looks at it, from the wall's start end, and up from the wall's base; on a roof's slope, across it from where
/// its edge starts and up it from its eave.
pub type Laid = (P2, f64, Option<PatternLock>);

/// The places of element `e` that have a pattern to lay and to lock.
pub fn places(e: &Element) -> &'static [Place] {
    match e {
        Element::Wall(_) => &[Place::Side(Side::Exterior), Place::Side(Side::Interior)],
        Element::FilledRegion(_) | Element::Floor(_) | Element::Ceiling(_) | Element::Toposolid(_) => &[Place::Plan],
        _ => &[],
    }
}

/// Where the tiles and the pattern of ceiling `c` start: where they were laid, else its tiles run through the middle of the box round it
/// as they are turned, and without tiles from the project's zero.
pub fn ceiling_start(m: &Model, c: &Ceiling) -> P2 {
    let zero = P2(0.0, 0.0);
    if c.pattern_origin.is_some() || m.types.ceiling.get(&c.type_name).is_none_or(|t| t.grid <= 0.0) {
        return c.pattern_origin.unwrap_or(zero);
    }
    let turn = c.pattern_angle.to_radians();
    let mut pts = c.boundary.iter().map(|p| turned_about(*p, zero, -turn));
    let Some(first) = pts.next() else { return zero };
    let (lo, hi) = pts.fold((first, first), |(lo, hi), p| (P2(lo.0.min(p.0), lo.1.min(p.1)), P2(hi.0.max(p.0), hi.1.max(p.1))));
    micron(turned_about((lo + hi) * 0.5, zero, turn))
}

/// How the pattern `at` on element `e` of `m` lies.
pub fn of(m: &Model, e: &Element, at: Place) -> Option<Laid> {
    match (e, at) {
        (Element::FilledRegion(r), Place::Plan) => Some((r.pattern_origin, r.pattern_angle, r.pattern_lock)),
        (Element::Floor(f), Place::Plan) => Some((f.pattern_origin, f.pattern_angle, f.pattern_lock)),
        (Element::Ceiling(c), Place::Plan) => Some((ceiling_start(m, c), c.pattern_angle, c.pattern_lock)),
        (Element::Toposolid(t), Place::Plan) => Some((t.pattern_origin, t.pattern_angle, t.pattern_lock)),
        (Element::Wall(w), Place::Side(side)) => {
            let is = w.surface_patterns.of(side);
            Some((side::lies(m, w, side), is.angle, is.lock))
        }
        (Element::Roof(r), Place::Slope(edge)) => {
            let slope = super::slope::slopes(m, r).into_iter().find(|s| s.edges.contains(&(edge as usize)))?;
            Some((slope.lies(), slope.is.angle, None))
        }
        _ => None,
    }
}

/// [`of`], set. What it doesn't move of a side's start goes on from the project's zero, if it did; a ceiling's tiles turned about its
/// middle go on running through it.
pub(crate) fn put(m: &mut Model, id: Id, at: Place, (p, angle, lock): Laid) {
    let was = m.elements.get(id).and_then(|e| of(m, e, at));
    let way = match (m.elements.get(id), at) {
        (Some(Element::Wall(w)), Place::Side(side)) => side::way(m, w, side),
        _ => 1.0,
    };
    let centred = matches!(m.elements.get(id), Some(Element::Ceiling(c)) if c.pattern_origin.is_none()
        && ceiling_start(m, &Ceiling { pattern_angle: angle, ..c.clone() }).dist(p) < SLACK);
    match (m.elements.get_mut(id), at) {
        (Some(Element::Ceiling(c)), Place::Plan) => {
            (c.pattern_origin, c.pattern_angle, c.pattern_lock) = ((!centred).then_some(p), angle, lock);
        }
        (Some(Element::FilledRegion(r)), Place::Plan) => (r.pattern_origin, r.pattern_angle, r.pattern_lock) = (p, angle, lock),
        (Some(Element::Floor(f)), Place::Plan) => (f.pattern_origin, f.pattern_angle, f.pattern_lock) = (p, angle, lock),
        (Some(Element::Toposolid(t)), Place::Plan) => (t.pattern_origin, t.pattern_angle, t.pattern_lock) = (p, angle, lock),
        (Some(Element::Wall(w)), Place::Side(side)) => {
            let old = w.surface_patterns.of(side);
            let mut now = SidePattern { lock, ..old.at(way, p, angle) };
            if let Some((q, a, _)) = was.filter(|(_, a, _)| half_turn(a - angle).abs() < SLACK) {
                now.angle = a;
                if (p.0 - q.0).abs() < SLACK {
                    now.start.0 = old.start.0;
                }
                if (p.1 - q.1).abs() < SLACK {
                    now.start.1 = old.start.1;
                }
            }
            w.surface_patterns.set(side, now);
        }
        _ => {}
    }
}

/// The lock of the pattern `at` on `e`.
pub fn lock_of(e: &Element, at: Place) -> Option<&PatternLock> {
    match (e, at) {
        (Element::Wall(w), Place::Side(Side::Exterior)) => w.surface_patterns.exterior.lock.as_ref(),
        (Element::Wall(w), Place::Side(Side::Interior)) => w.surface_patterns.interior.lock.as_ref(),
        (Element::FilledRegion(r), Place::Plan) => r.pattern_lock.as_ref(),
        (Element::Floor(f), Place::Plan) => f.pattern_lock.as_ref(),
        (Element::Ceiling(c), Place::Plan) => c.pattern_lock.as_ref(),
        (Element::Toposolid(t), Place::Plan) => t.pattern_lock.as_ref(),
        _ => None,
    }
}

/// [`lock_of`], to change: none where `e` has no such pattern.
fn lock_mut(e: &mut Element, at: Place) -> Option<&mut Option<PatternLock>> {
    match (e, at) {
        (Element::Wall(w), Place::Side(Side::Exterior)) => Some(&mut w.surface_patterns.exterior.lock),
        (Element::Wall(w), Place::Side(Side::Interior)) => Some(&mut w.surface_patterns.interior.lock),
        (Element::FilledRegion(r), Place::Plan) => Some(&mut r.pattern_lock),
        (Element::Floor(f), Place::Plan) => Some(&mut f.pattern_lock),
        (Element::Ceiling(c), Place::Plan) => Some(&mut c.pattern_lock),
        (Element::Toposolid(t), Place::Plan) => Some(&mut t.pattern_lock),
        _ => None,
    }
}

/// What the patterns of `e` are locked to.
pub(crate) fn locks(e: &Element) -> impl Iterator<Item = &PatternLock> {
    const ALL: [Place; 3] = [Place::Plan, Place::Side(Side::Exterior), Place::Side(Side::Interior)];
    ALL.into_iter().filter_map(move |at| lock_of(e, at))
}

/// Whether a pattern of `e` is locked.
pub(crate) fn locked(e: &Element) -> bool {
    locks(e).next().is_some()
}

/// Of `e`, a copy: its patterns' locks to what `copy` has a copy of, on that copy; else gone, as a copy elsewhere isn't on the line.
pub(crate) fn copied(e: &mut Element, copy: impl Fn(&Guid) -> Option<Guid>) {
    for at in [Place::Plan, Place::Side(Side::Exterior), Place::Side(Side::Interior)] {
        if let Some(lock) = lock_mut(e, at) {
            *lock = lock.and_then(|l| Some(PatternLock { to: Reference { id: copy(&l.to.id)?, ..l.to }, ..l }));
        }
    }
}

/// A reference's line as a pattern is laid on it: a point of it, its way, and which way across it counts.
#[derive(Clone, Copy, Debug)]
struct On {
    at: P2,
    way: P2,
    out: P2,
}

impl On {
    fn angle(&self) -> f64 {
        self.way.1.atan2(self.way.0).to_degrees()
    }

    fn across(&self, p: P2) -> f64 {
        (p - self.at).dot(self.out)
    }
}

/// The plane reference `r` stands in: a point of it, and square to it.
fn plane(m: &Model, r: &Reference) -> Result<([f64; 3], [f64; 3]), String> {
    let e = m.elements.get(r.id).ok_or("it is locked to an element that is gone")?;
    let what = || format!("{} {}", e.category(), m.shown(r.id));
    match (e, r.face) {
        (Element::Roof(roof), Face::Edge(k)) => {
            let faces = m.roof_faces_by_edge(roof)?;
            let (_, (_, p)) =
                faces.into_iter().find(|(edge, _)| *edge == k as usize).ok_or_else(|| format!("{} has no slope from edge {k}", what()))?;
            Ok(([0.0, 0.0, p.z + m.roof_rise(roof, &p)], [-p.g.0, -p.g.1, 1.0]))
        }
        (Element::Roof(_), _) => Err(format!("{}: name a slope of it by its footprint's edge, `face: {{edge}}`", what())),
        (Element::Level(l), Face::Centre) => Ok(([0.0, 0.0, l.elevation], [0.0, 0.0, 1.0])),
        (_, Face::Top | Face::Bottom) => {
            let (_, (low, high)) =
                crate::drawing_plane::extent(m, r.id, e).ok_or_else(|| format!("{} has no level top or bottom", what()))?;
            Ok(([0.0, 0.0, if r.face == Face::Top { high } else { low }], [0.0, 0.0, 1.0]))
        }
        _ => {
            let (a, b) = m.reference_line(r)?;
            let out = (b - a).unit().perp();
            Ok(([a.0, a.1, 0.0], [out.0, out.1, 0.0]))
        }
    }
}

/// The line `r` names, for the pattern `at` on element `id` to lie by.
fn line(m: &Model, id: Id, at: Place, r: &Reference) -> Result<On, String> {
    if r.link.is_some() || r.point.is_some() {
        return Err("a pattern is locked to a line of an element of this project".into());
    }
    if m.elements.id(r.id) == Some(id) {
        return Err(format!("{id}'s own lines go where it goes, and so does its pattern: lock it to another element"));
    }
    // A detail line is one view's: only what is drawn in that view goes by it.
    if let Some(Element::DetailLine(l)) = m.elements.get(r.id)
        && !matches!(m.elements.get(id), Some(Element::FilledRegion(x)) if x.view == l.view)
    {
        return Err("a detail line belongs to one view, so only a filled region of that view is locked to it".into());
    }
    if m.wall(r.id).is_some_and(|w| w.arc != 0.0) {
        return Err(format!("wall {} is curved: a pattern is locked to a straight line", m.shown(r.id)));
    }
    let on = match (m.elements.get(id), at) {
        (Some(Element::Wall(w)), Place::Side(side)) => {
            let of = plane(m, r)?;
            if w.arc != 0.0 && (of.1[0].hypot(of.1[1]) > 1e-9 || w.slant != 0.0) {
                return Err(format!("wall {id} is curved: its pattern is locked to a level line"));
            }
            on_side(m, w, side, of).ok_or_else(|| format!("{} runs along wall {id}'s side and never meets it", m.shown(r.id)))?
        }
        (_, Place::Side(_)) => return Err(format!("{id} is no wall")),
        (_, Place::Slope(_)) => return Err(format!("the pattern of roof {id} can't be locked: it goes with its slope")),
        (_, Place::Plan) => {
            let (a, b) = m.reference_line(r)?;
            let way = if a.dist(b) > TOL { (b - a).unit() } else { P2(0.0, 0.0) };
            On { at: a, way, out: way.perp() }
        }
    };
    let ok = [on.at, on.way, on.out].iter().all(|p| p.is_finite()) && on.way.dot(on.way) > 0.5;
    ok.then_some(on).ok_or_else(|| format!("{} gives no line there", m.shown(r.id)))
}

/// Where the plane through `p` square to `n` meets `side` of wall `w`; of a curved one, a level plane.
fn on_side(m: &Model, w: &Wall, side: Side, (p, n): ([f64; 3], [f64; 3])) -> Option<On> {
    let (start, x, y) = side::plane_of(m, w, side);
    let on = |v: [f64; 3]| (0..3).map(|i| n[i] * v[i]).sum::<f64>();
    let (along, rise) = (on(x), on(y));
    let across = along.hypot(rise);
    if !(across > 1e-9 && across.is_finite()) {
        return None;
    }
    // Every point of the side is `along * x + rise * y = far`.
    let far = (0..3).map(|i| n[i] * (p[i] - start[i])).sum::<f64>() / across;
    let out = P2(along / across, rise / across);
    // Up is out, but of an upright line, whose out goes with what it is of and so is the same from either side.
    let (out, far) = if out.1 < -1e-9 { (out * -1.0, -far) } else { (out, far) };
    let way = P2(out.1, -out.0);
    let way = if way.0.abs() < 1e-9 { P2(0.0, 1.0) } else { way };
    Some(On { at: out * far, way, out })
}

/// The line `to` gives the pattern `at` of element `id`, in the terms that pattern is laid in, as two points of it.
pub fn line_on(m: &Model, id: Id, at: Place, to: &Reference) -> Result<Line, String> {
    line(m, id, at, to).map(|on| (on.at, on.at + on.way * 1000.0))
}

/// The line a lock on the pattern `at` of element `id` follows, as [`line_on`] gives it.
pub fn follows(m: &Model, id: Id, at: Place, lock: &PatternLock) -> Option<Line> {
    line_on(m, id, at, &lock.to).ok()
}

/// The pattern `at` on element `id` locked to `to` as it lies now.
pub fn lock(m: &Model, id: Id, at: Place, to: Reference) -> Result<PatternLock, String> {
    let (p, angle, _) = m.elements.get(id).and_then(|e| of(m, e, at)).ok_or_else(|| format!("{id} has no pattern to lock"))?;
    let on = line(m, id, at, &to)?;
    // What rounding left of a line laid on the reference isn't kept for good.
    let turned = Some(half_turn(angle - on.angle())).filter(|t| t.abs() > 1e-3).unwrap_or(0.0);
    Ok(PatternLock { to, turned, across: micron(P2(on.across(p), 0.0)).0 })
}

/// The line of element `of` that `line` in plan lies along, for the pattern of element `id` to be locked to.
pub fn along(m: &Model, id: Id, of: Id, on: Line) -> Option<Reference> {
    let (u, len) = ((on.1 - on.0).unit(), on.0.dist(on.1));
    let lies = |l: On| len > TOL && l.way.cross(u).abs() * len <= TOL && (l.at - on.0).cross(u).abs() <= TOL;
    m.reference_lines(of).into_iter().map(|(r, _)| r).find(|r| r.point.is_none() && line(m, id, Place::Plan, r).is_ok_and(lies))
}

/// The pattern `at` on element `id` where `lock` has it: turned to its line, then as near where it started as its distance across lets
/// it be, so its joints stay where they were as well as they can.
fn relaid(m: &Model, id: Id, at: Place, lock: &PatternLock) -> Result<(P2, f64), String> {
    let on = line(m, id, at, &lock.to)?;
    let (p, now, _) = m.elements.get(id).and_then(|e| of(m, e, at)).ok_or_else(|| format!("{id} has no pattern"))?;
    let angle = on.angle() + lock.turned;
    // A line runs both ways: the way that turns the pattern least.
    let angle = if half_turn(angle - now).abs() > 90.0 + SLACK { angle + 180.0 } else { angle };
    Ok((micron(p + on.out * (lock.across - on.across(p))), half_turn(angle)))
}

/// Whether the pattern `at` on element `id` lies as `lock` has it.
pub(crate) fn holds(m: &Model, id: Id, at: Place, lock: &PatternLock) -> bool {
    (m.elements.get(id).and_then(|e| of(m, e, at)))
        .is_some_and(|(p, angle, _)| relaid(m, id, at, lock).is_ok_and(|to| same(to, (p, angle))))
}

/// `lock` of the pattern `at` on element `id` once the wall it is locked to ran back the other way, as Flip turns it: to the face that
/// is now where its face was, so what draws the same moves nothing.
fn flipped(before: &Model, m: &Model, id: Id, at: Place, lock: PatternLock) -> PatternLock {
    let turned = |a: &Wall, b: &Wall| a.start == b.end && a.end == b.start;
    if !matches!((before.wall(lock.to.id), m.wall(lock.to.id)), (Some(was), Some(now)) if turned(was, now)) {
        return lock;
    }
    let face = match lock.to.face {
        Face::Left => Face::Right,
        Face::Right => Face::Left,
        other => other.mirrored(),
    };
    let to = Reference { face, ..lock.to };
    let (Ok(was), Ok(now)) = (line(before, id, at, &lock.to), line(m, id, at, &to)) else { return lock };
    if was.across(now.at).abs() > TOL || was.way.cross(now.way).abs() > 1e-6 {
        return lock;
    }
    PatternLock {
        to,
        turned: half_turn(lock.turned + was.angle() - now.angle()),
        across: if was.out.dot(now.out) < 0.0 { 0.0 - lock.across } else { lock.across },
    }
}

fn same((p, a): (P2, f64), (q, b): (P2, f64)) -> bool {
    p.dist(q) < SLACK && half_turn(a - b).abs() < SLACK
}

/// Whether `now` is `was` but for how its patterns lie.
fn only_patterns(was: &Element, now: &Element) -> bool {
    let mut now = now.clone();
    match (&mut now, was) {
        (Element::Wall(n), Element::Wall(w)) => n.surface_patterns = w.surface_patterns,
        (Element::FilledRegion(n), Element::FilledRegion(w)) => {
            (n.pattern_origin, n.pattern_angle) = (w.pattern_origin, w.pattern_angle);
        }
        (Element::Floor(n), Element::Floor(w)) => {
            (n.pattern_origin, n.pattern_angle, n.pattern_scale) = (w.pattern_origin, w.pattern_angle, w.pattern_scale);
        }
        (Element::Ceiling(n), Element::Ceiling(w)) => {
            (n.pattern_origin, n.pattern_angle, n.pattern_scale) = (w.pattern_origin, w.pattern_angle, w.pattern_scale);
        }
        (Element::Toposolid(n), Element::Toposolid(w)) => {
            (n.pattern_origin, n.pattern_angle, n.pattern_scale) = (w.pattern_origin, w.pattern_angle, w.pattern_scale);
        }
        _ => return false,
    }
    now == *was
}

/// After a command, before anything follows it: a lock ends where all the command changed of its element was the pattern, and the
/// pattern no longer lies as the lock has it. Slid along its line, it still does.
pub(crate) fn by_hand(s: &mut Session, before: &Model) {
    let Changed::Ids(ids) = s.model.elements.changed_since(&before.elements) else { return };
    let mut ended: Vec<(Id, Place)> = Vec::new();
    for id in ids {
        let m = &*s.model;
        let (Some(was), Some(now)) = (before.elements.get(id), m.elements.get(id)) else { continue };
        for at in places(now) {
            let (Some((p, a, old)), Some((q, b, Some(lock)))) = (of(before, was, *at), of(m, now, *at)) else { continue };
            if old == Some(lock) && (p, a) != (q, b) && only_patterns(was, now) && !holds(m, id, *at, &lock) {
                ended.push((id, *at));
            }
        }
    }
    for (id, at) in ended {
        if let Some(lock) = s.model_mut().elements.get_mut(id).and_then(|e| lock_mut(e, at)) {
            *lock = None;
        }
    }
}

/// After a command and all that follows it: each locked pattern laid again on its line, wherever that is now. A lock whose line is
/// gone (its element deleted, its slope made a gable) ends, the pattern staying as it lies. A roof the command changed the footprint of
/// has its edges numbered again ([`crate::pick_walls::edges_now`]: `redrawn` where the command gave the outline again, `followed` those
/// that then followed their walls).
pub(crate) fn keep(s: &mut Session, before: &Model, redrawn: bool, followed: &crate::pick_walls::Roofs) {
    if std::ptr::eq(&*s.model, before) {
        return;
    }
    let m = &*s.model;
    let mut set: Vec<(Id, Place, Laid)> = Vec::new();
    for id in m.lookup().pattern_locked() {
        let Some(e) = m.elements.get(id) else { continue };
        for at in [Place::Plan, Place::Side(Side::Exterior), Place::Side(Side::Interior)] {
            let Some((p, angle, Some(lock))) = of(m, e, at) else { continue };
            let told = before.elements.get(id).and_then(|e| lock_of(e, at)).is_some_and(|was| was.to == lock.to);
            let now = if told { renumbered(before, m, lock, redrawn, followed) } else { Some(lock) }.map(|l| flipped(before, m, id, at, l));
            match now.and_then(|now| Some((now, relaid(m, id, at, &now).ok()?))) {
                Some((now, to)) if same(to, (p, angle)) => {
                    if now != lock {
                        set.push((id, at, (p, angle, Some(now))));
                    }
                }
                Some((now, (q, turned))) => set.push((id, at, (q, turned, Some(now)))),
                None => set.push((id, at, (p, angle, None))),
            }
        }
    }
    if !set.is_empty() {
        let m = s.model_mut();
        for (id, at, to) in set {
            put(m, id, at, to);
        }
    }
}

/// `lock` once the footprint of the roof it is locked to a slope of changed: to that slope's edge as it is numbered now, none where it
/// is gone.
fn renumbered(before: &Model, m: &Model, lock: PatternLock, redrawn: bool, followed: &crate::pick_walls::Roofs) -> Option<PatternLock> {
    let (Some(Element::Roof(old)), Some(Element::Roof(now)), Face::Edge(k)) =
        (before.elements.get(lock.to.id), m.elements.get(lock.to.id), lock.to.face)
    else {
        return Some(lock);
    };
    let roof = m.elements.id(lock.to.id)?;
    if !followed.contains_key(&roof) && old.boundary == now.boundary && old.courtyards == now.courtyards {
        return Some(lock);
    }
    let k = *crate::pick_walls::edges_now(followed, roof, (old, now), k as usize, redrawn).first()?;
    Some(PatternLock { to: Reference { face: Face::Edge(k as u32), ..lock.to }, ..lock })
}

/// `v`, a command's reply, saying which patterns the command unlocked, and from what: `unlocked`, `{id, side?, from}`.
pub(crate) fn say_unlocked(mut v: Value, m: &Model, before: &Model) -> Value {
    let mut out = Vec::new();
    for id in before.lookup().pattern_locked() {
        let (Some(was), Some(now)) = (before.elements.get(id), m.elements.get(id)) else { continue };
        for at in [Place::Plan, Place::Side(Side::Exterior), Place::Side(Side::Interior)] {
            let Some(lock) = lock_of(was, at).filter(|_| lock_of(now, at).is_none()) else { continue };
            let mut one = json!({"id": id, "from": before.elements.id(lock.to.id)});
            if let Place::Side(side) = at {
                one["side"] = json!(side);
            }
            out.push(one);
        }
    }
    if let (false, Some(o)) = (out.is_empty(), v.as_object_mut()) {
        o.insert("unlocked".into(), json!(out));
    }
    v
}

#[cfg(test)]
mod tests;
