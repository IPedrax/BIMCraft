//! A pattern turned and moved by one of its lines ([`onto`]), and locked to what it was lined up with ([`PatternLock`]): paving that
//! keeps to a wall that is moved or turned. The pattern follows its reference; the reference never follows the pattern.
//!
//! The lock holds how the pattern lies on its reference's line: how far it is turned from it, and how far across it the pattern
//! starts. After each command [`by_hand`] ends the locks of the patterns it moved itself, and [`keep`] lays the others again.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::commands::micron;
use crate::engine::Session;
use crate::geom::{self, P2};
use crate::ids::Changed;
use crate::model::{Element, Face, Guid, Id, Line, MAX_COORD, Model, Reference, TOL, Wall};

/// How far from where its lock has it a pattern may lie, mm and degrees: numbers are kept to a micron.
const SLACK: f64 = 0.02;

/// What a pattern is locked to, and how it lies on that.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PatternLock {
    /// The line: an element's, as a dimension names it.
    pub to: Reference,
    /// Degrees counter-clockwise from the line to the pattern.
    #[serde(default, skip_serializing_if = "zero")]
    pub turned: f64,
    /// How far to the left of the line the pattern starts, mm.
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

/// How an element's pattern lies: where it starts, how far it is turned (degrees), and what it is locked to.
pub type Laid = (P2, f64, Option<PatternLock>);

/// Where the pattern in plan of filled region, floor or toposolid `e` starts, its angle, and what it is locked to.
pub fn of(e: &Element) -> Option<Laid> {
    match e {
        Element::FilledRegion(r) => Some((r.pattern_origin, r.pattern_angle, r.pattern_lock)),
        Element::Floor(f) => Some((f.pattern_origin, f.pattern_angle, f.pattern_lock)),
        Element::Toposolid(t) => Some((t.pattern_origin, t.pattern_angle, t.pattern_lock)),
        _ => None,
    }
}

/// [`of`], set.
pub(crate) fn put(e: &mut Element, (at, angle, lock): Laid) {
    match e {
        Element::FilledRegion(r) => (r.pattern_origin, r.pattern_angle, r.pattern_lock) = (at, angle, lock),
        Element::Floor(f) => (f.pattern_origin, f.pattern_angle, f.pattern_lock) = (at, angle, lock),
        Element::Toposolid(t) => (t.pattern_origin, t.pattern_angle, t.pattern_lock) = (at, angle, lock),
        _ => {}
    }
}

/// Whether the pattern of `e` is locked.
pub(crate) fn locked(e: &Element) -> bool {
    of(e).is_some_and(|(.., lock)| lock.is_some())
}

/// Of `e`, a copy: its pattern's lock to what `copy` has a copy of, on that copy; else gone, as a copy elsewhere isn't on the line.
pub(crate) fn copied(e: &mut Element, copy: impl Fn(&Guid) -> Option<Guid>) {
    if let Some((at, angle, Some(l))) = of(e) {
        put(e, (at, angle, copy(&l.to.id).map(|id| PatternLock { to: Reference { id, ..l.to }, ..l })));
    }
}

/// The line `r` names, for the pattern of element `id` to lie by.
fn line(m: &Model, id: Id, r: &Reference) -> Result<Line, String> {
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
    let (a, b) = m.reference_line(r)?;
    if !(a.is_finite() && b.is_finite() && a.dist(b) > TOL) {
        return Err(format!("{} gives no line there", m.shown(r.id)));
    }
    Ok((a, b))
}

fn heading((a, b): Line) -> f64 {
    (b.1 - a.1).atan2(b.0 - a.0).to_degrees()
}

/// How far `p` is to the left of the line.
fn across(p: P2, (a, b): Line) -> f64 {
    (p - a).dot((b - a).unit().perp())
}

/// The pattern of element `id` locked to `to` as it lies now.
pub fn lock(m: &Model, id: Id, to: Reference) -> Result<PatternLock, String> {
    let (at, angle, _) = m.elements.get(id).and_then(of).ok_or_else(|| format!("{id} has no pattern to lock"))?;
    let on = line(m, id, &to)?;
    Ok(PatternLock { to, turned: half_turn(angle - heading(on)), across: micron(P2(across(at, on), 0.0)).0 })
}

/// The line of element `of` that `line` in plan lies along, for the pattern of element `id` to be locked to.
pub fn along(m: &Model, id: Id, of: Id, on: Line) -> Option<Reference> {
    let (u, len) = ((on.1 - on.0).unit(), on.0.dist(on.1));
    let lies = |l: Line| len > TOL && l.0.dist(l.1) > TOL && [l.0, l.1].iter().all(|q| (*q - on.0).cross(u).abs() <= TOL);
    m.reference_lines(of).into_iter().map(|(r, _)| r).find(|r| r.point.is_none() && line(m, id, r).is_ok_and(lies))
}

/// The pattern of element `id` where `lock` has it: turned to its line, then as near where it started as its distance across lets it
/// be, so its joints stay where they were as well as they can.
fn relaid(m: &Model, id: Id, lock: &PatternLock) -> Result<(P2, f64), String> {
    let on = line(m, id, &lock.to)?;
    let (at, now, _) = m.elements.get(id).and_then(of).ok_or_else(|| format!("{id} has no pattern"))?;
    let angle = heading(on) + lock.turned;
    // A line runs both ways: the way that turns the pattern least.
    let angle = if half_turn(angle - now).abs() > 90.0 + SLACK { angle + 180.0 } else { angle };
    Ok((micron(at + (on.1 - on.0).unit().perp() * (lock.across - across(at, on))), half_turn(angle)))
}

/// Whether the pattern of element `id` lies as `lock` has it.
pub(crate) fn holds(m: &Model, id: Id, lock: &PatternLock) -> bool {
    m.elements.get(id).and_then(of).is_some_and(|(at, angle, _)| relaid(m, id, lock).is_ok_and(|to| same(to, (at, angle))))
}

/// `lock` of element `id` once the wall it is locked to ran back the other way, as Flip turns it: to the face that is now where its
/// face was, so what draws the same moves nothing.
fn flipped(before: &Model, m: &Model, id: Id, lock: PatternLock) -> PatternLock {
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
    let (Ok(was), Ok(now)) = (line(before, id, &lock.to), line(m, id, &to)) else { return lock };
    if [now.0, now.1].iter().any(|q| across(*q, was).abs() > TOL) {
        return lock;
    }
    let back = (now.1 - now.0).dot(was.1 - was.0) < 0.0;
    let (turned, across) = if back { (half_turn(lock.turned + 180.0), 0.0 - lock.across) } else { (lock.turned, lock.across) };
    PatternLock { to, turned, across }
}

fn same((p, a): (P2, f64), (q, b): (P2, f64)) -> bool {
    p.dist(q) < SLACK && half_turn(a - b).abs() < SLACK
}

/// After a command, before anything follows it: a lock ends where all the command changed of its element was the pattern, and the
/// pattern no longer lies as the lock has it. Slid along its line, it still does.
pub(crate) fn by_hand(s: &mut Session, before: &Model) {
    let Changed::Ids(ids) = s.model.elements.changed_since(&before.elements) else { return };
    let ended: Vec<Id> = ids
        .into_iter()
        .filter(|id| {
            let m = &*s.model;
            let (Some(was), Some(now)) = (before.elements.get(*id), m.elements.get(*id)) else { return false };
            let (Some((p, a, old)), Some((q, b, Some(lock)))) = (of(was), of(now)) else { return false };
            if old != Some(lock) || (p, a) == (q, b) {
                return false;
            }
            let mut bare = now.clone();
            put(&mut bare, (p, a, old));
            bare == *was && !relaid(m, *id, &lock).is_ok_and(|to| same(to, (q, b)))
        })
        .collect();
    for id in ended {
        if let Some(e) = s.model_mut().elements.get_mut(id) {
            copied(e, |_| None);
        }
    }
}

/// After a command and all that follows it: each locked pattern laid again on its line, wherever that is now. A lock whose line is
/// gone, its element deleted, ends, the pattern staying as it lies.
pub(crate) fn keep(s: &mut Session, before: &Model) {
    if std::ptr::eq(&*s.model, before) {
        return;
    }
    let m = &*s.model;
    let set: Vec<(Id, Laid)> = (m.lookup().pattern_locked())
        .filter_map(|id| {
            let (at, angle, lock) = m.elements.get(id).and_then(of)?;
            let now = flipped(before, m, id, lock?);
            match relaid(m, id, &now) {
                Ok(to) if same(to, (at, angle)) => (lock != Some(now)).then_some((id, (at, angle, Some(now)))),
                Ok((at, angle)) => Some((id, (at, angle, Some(now)))),
                Err(_) => Some((id, (at, angle, None))),
            }
        })
        .collect();
    for (id, to) in set {
        if let Some(e) = s.model_mut().elements.get_mut(id) {
            put(e, to);
        }
    }
}

/// `v`, a command's reply, saying which patterns the command unlocked, and from what: `unlocked`, `{id, from}`.
pub(crate) fn say_unlocked(mut v: Value, m: &Model, before: &Model) -> Value {
    let out: Vec<Value> = (before.lookup().pattern_locked())
        .filter_map(|id| {
            let (.., lock) = before.elements.get(id).and_then(of)?;
            m.elements.get(id).filter(|e| !locked(e))?;
            Some(json!({"id": id, "from": before.elements.id(lock?.to.id)}))
        })
        .collect();
    if let (false, Some(o)) = (out.is_empty(), v.as_object_mut()) {
        o.insert("unlocked".into(), json!(out));
    }
    v
}

#[cfg(test)]
mod tests;
