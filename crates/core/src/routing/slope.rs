//! Pipes at a slope (R-7): how a pipe falls, the plumbing code's least slope it is held to, and re-grading a connected
//! run of pipes from an anchor (`slope`). Drawing at a slope is `pipe {slope}` (`commands::runs_of`): each segment starts
//! where the last ended and falls by the slope along its plan length. Everything here reads the runs' lines, never
//! their fittings, which the solver places again after the command.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use super::Carrier;
use super::dwv::{FittingsByOrientation, Orientation, PipeSlopes};
use crate::model::{Element, Id, Model, TOL};
use crate::view3d::P3;

/// The most pipes one `slope` re-grades.
pub const MAX_GRADED: usize = 20_000;

/// Under this fall (a fraction) a pipe is level, and draws no slope arrow.
pub const LEVEL: f64 = 0.0005;

/// How pipe `id` falls: its fall over its plan length (a fraction, positive where it falls from its start to its end), and
/// its centre line's ends. None for what isn't a pipe, or stands upright (its plan length under a millimetre).
pub fn of(m: &Model, id: Id) -> Option<(f64, P3, P3)> {
    let e = m.elements.get(id)?;
    if Carrier::of(e.category()) != Some(Carrier::Pipe) {
        return None;
    }
    let g = m.run_geom(e)?;
    let plan = ((g.b[0] - g.a[0]).powi(2) + (g.b[1] - g.a[1]).powi(2)).sqrt();
    if plan < 1.0 {
        return None;
    }
    Some(((g.a[2] - g.b[2]) / plan, g.a, g.b))
}

/// The classification of pipe `id`'s system (`waste`, `storm`…), where the codes define it.
pub fn domain(m: &Model, id: Id) -> Option<String> {
    let e = m.elements.get(id)?;
    m.systems(Carrier::Pipe).get(m.system_of(e)).map(|s| s.classification.clone())
}

/// Whether pipe `id` runs horizontal, as the plumbing code tells (a drain at 2 % is).
pub fn horizontal(m: &Model, id: Id) -> bool {
    let Some((_, a, b)) = of(m, id) else { return false };
    let d = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
    m.rules::<FittingsByOrientation>().orientation(d) == Orientation::Horizontal
}

/// The nominal size a pipe is held to the least slope by: its own, else its type's outside diameter.
fn nominal(m: &Model, id: Id) -> Option<f64> {
    let e = m.elements.get(id)?;
    let (r, t) = (e.run()?, m.run_type(e)?);
    let s = m.run_section(r, t);
    Some(s.dn.unwrap_or(s.width))
}

/// What falls short of the plumbing code's least slope among `ids`: each horizontal pipe of a system whose classification
/// has a least slope (`pipe_slopes`) and that falls less, either way, with what it falls and what it should.
pub fn below_least(m: &Model, ids: &[Id]) -> Vec<String> {
    let slopes = m.rules::<PipeSlopes>();
    let mut out = Vec::new();
    for &id in ids {
        let (Some((fall, _, _)), Some(domain), Some(dn)) = (of(m, id), domain(m, id), nominal(m, id)) else { continue };
        if !horizontal(m, id) {
            continue;
        }
        let Some(least) = slopes.least(&domain, dn) else { continue };
        if fall.abs() + 1e-9 < least {
            out.push(format!(
                "pipe {id} ({domain}, DN {dn}) falls {} %: the plumbing code's least slope for it is {} %",
                percent(fall.abs()),
                percent(least)
            ));
        }
    }
    out
}

fn percent(f: f64) -> f64 {
    (f * 1000.0).round() / 10.0 + 0.0
}

/// A pipe's end: its id and whether it is the end (else the start).
type End = (Id, bool);

/// Re-grades the connected pipes `ids` to fall `percent` toward the anchor `from` (one of them; none: the one with the
/// lowest end), which keeps the height of its lower end: every pipe rises away from it at that slope, each starting where
/// the one before it ended, a pipe standing upright keeping its rise. Pipes are connected where their ends meet. What
/// the anchor's pipes don't reach is left as it was and named. Replies the pipes re-graded, in the order they were.
pub fn regrade(m: &mut Model, ids: &[Id], percent: f64, from: Option<Id>) -> Result<(Vec<Id>, Vec<Id>), String> {
    if ids.len() > MAX_GRADED {
        return Err(format!("{} pipes at once; up to {MAX_GRADED}", ids.len()));
    }
    let mut ends: BTreeMap<Id, (P3, P3)> = BTreeMap::new();
    for &id in ids {
        let e = m.elements.get(id).ok_or_else(|| format!("no element {id}"))?;
        if Carrier::of(e.category()) != Some(Carrier::Pipe) {
            return Err(format!("{id} is a {}, not a pipe: `slope` re-grades pipes", e.category()));
        }
        if e.run().is_some_and(|r| r.follow.is_some()) {
            return Err(format!(
                "pipe {id} follows the ground: its slope is the ground's; freeze it first (`modify {{id, follow: null}}`)"
            ));
        }
        let g = m.run_geom(e).ok_or_else(|| format!("pipe {id} has no line"))?;
        ends.insert(id, (g.a, g.b));
    }
    let at = |e: End| ends.get(&e.0).map(|(a, b)| if e.1 { *b } else { *a });
    let near = |p: P3, q: P3| (p[0] - q[0]).abs() <= TOL && (p[1] - q[1]).abs() <= TOL && (p[2] - q[2]).abs() <= TOL;
    // The anchor and the end of it that keeps its height.
    let anchor = match from {
        Some(a) if ends.contains_key(&a) => a,
        Some(a) => return Err(format!("`from` is {a}, which isn't among the pipes to re-grade")),
        None => *ends
            .iter()
            .min_by(|x, y| x.1.0[2].min(x.1.1[2]).total_cmp(&y.1.0[2].min(y.1.1[2])).then(x.0.cmp(y.0)))
            .map(|(id, _)| id)
            .ok_or("no pipes to re-grade")?,
    };
    let (a0, b0) = ends.get(&anchor).copied().ok_or("no pipes to re-grade")?;
    let joined = |p: P3, not: Id| ends.iter().any(|(id, (a, b))| *id != not && (near(*a, p) || near(*b, p)));
    let kept_end = if (a0[2] - b0[2]).abs() > 1e-6 {
        b0[2] < a0[2]
    } else {
        // Level: the end nothing else meets, the start otherwise.
        !joined(b0, anchor) && joined(a0, anchor)
    };
    let rise = percent / 100.0;
    let mut heights: BTreeMap<Id, (f64, f64)> = BTreeMap::new();
    let mut order = Vec::new();
    let mut queue: VecDeque<(End, f64)> = VecDeque::new();
    let start = (anchor, kept_end);
    queue.push_back((start, at(start).map_or(0.0, |p| p[2])));
    let mut seen: BTreeSet<Id> = BTreeSet::new();
    while let Some(((id, entered_end), h)) = queue.pop_front() {
        if !seen.insert(id) {
            continue;
        }
        let (Some(p), Some(q)) = (at((id, entered_end)), at((id, !entered_end))) else { continue };
        let plan = ((q[0] - p[0]).powi(2) + (q[1] - p[1]).powi(2)).sqrt();
        let far = if plan < 1.0 { h + (q[2] - p[2]) } else { h + rise * plan };
        let (za, zb) = if entered_end { (far, h) } else { (h, far) };
        heights.insert(id, (za, zb));
        order.push(id);
        for (point, height) in [(p, h), (q, far)] {
            for (other, (a, b)) in &ends {
                if seen.contains(other) {
                    continue;
                }
                if near(*a, point) {
                    queue.push_back(((*other, false), height));
                } else if near(*b, point) {
                    queue.push_back(((*other, true), height));
                }
            }
        }
    }
    for (&id, &(za, zb)) in &heights {
        let Some((a, b)) = ends.get(&id).copied() else { continue };
        let (da, db) = (za - a[2], zb - b[2]);
        if let Some(r) = m.elements.get_mut(id).and_then(Element::run_mut) {
            let end = r.end_offset.unwrap_or(r.offset);
            r.offset = round(r.offset + da);
            r.end_offset = Some(round(end + db));
            r.imported = None;
        }
    }
    let missed: Vec<Id> = ends.keys().copied().filter(|id| !seen.contains(id)).collect();
    Ok((order, missed))
}

fn round(v: f64) -> f64 {
    (v * 1e6).round() / 1e6 + 0.0
}
