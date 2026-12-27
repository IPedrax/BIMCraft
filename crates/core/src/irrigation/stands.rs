//! What stands over an irrigation pipe is joined to it by a swing joint: a sprinkler, a quick coupler, a valve box or a source,
//! none of which is at its pipe's depth. Nothing of it is stored: the connector counts, in the graph
//! ([`crate::routing::graph`]) and among the open ends, as standing at its foot on the pipe, so a head stays joined while the
//! ground, the pipe or its depth moves, and is no longer when it is moved off the pipe.

use std::collections::HashMap;

use super::follow;
use crate::family::{Category, Domain, Family};
use crate::geom::P2;
use crate::model::{Element, Id, Model};
use crate::routing::Carrier;

/// How far beside a pipe's wall a connector may stand in plan, and how far over or under its centre line, mm.
pub const BESIDE: f64 = 50.0;
pub const APART: f64 = 1500.0;
/// The least the squares pipes are found by are across, mm.
const SQUARE: f64 = 1000.0;

/// Whether connectors of family `f` are joined to the pipe they stand over: a valve water goes through sits in its pipe instead.
pub(crate) fn stands(f: &Family) -> bool {
    match f.category {
        Category::IrrigationSprinkler => true,
        Category::IrrigationValve => !super::zones::goes_through(f),
        _ => super::zones::is_source(f),
    }
}

/// An irrigation pipe as it lies: its line, straight or along the ground, and half its width.
struct Line {
    pts: Vec<[f64; 3]>,
    half: f64,
}

impl Line {
    /// The point of it nearest to `q` in plan, and how far that is.
    fn nearest(&self, q: P2) -> Option<([f64; 3], f64)> {
        let mut best: Option<([f64; 3], f64)> = None;
        for w in self.pts.windows(2) {
            let [a, b] = [w[0], w[1]];
            let (d, from) = (P2(b[0] - a[0], b[1] - a[1]), P2(q.0 - a[0], q.1 - a[1]));
            let len2 = d.dot(d);
            // One straight up stands at a point in plan: a riser is met at its ends alone.
            if len2 < 1.0 {
                continue;
            }
            let t = (from.dot(d) / len2).clamp(0.0, 1.0);
            let p: [f64; 3] = std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t);
            let off = q.dist(P2(p[0], p[1]));
            if best.is_none_or(|(_, o)| off < o) {
                best = Some((p, off));
            }
        }
        best
    }
}

/// The foot on an irrigation pipe of each connector that stands over or under one, by its component and its place in the
/// family's list. One that meets an end of a run where it is stays there, and isn't among them.
pub fn feet(m: &Model) -> HashMap<(Id, usize), [f64; 3]> {
    let mut out = HashMap::new();
    let mut standing: Vec<(Id, usize, [f64; 3])> = Vec::new();
    for (id, e) in m.elements.iter() {
        let Element::Component(c) = e else { continue };
        let Some(f) = m.families.get(&c.family).filter(|f| stands(f)) else { continue };
        for (index, ((k, at, _), own)) in m.component_connectors(c).into_iter().zip(&f.connectors).enumerate() {
            let water = own.kind.carrier() == Some(Carrier::Pipe) && matches!(k.domain, Some(Domain::Irrigation | Domain::Cold));
            if let Some(at) = at.filter(|p| water && p.iter().all(|x| x.is_finite())) {
                standing.push((*id, index, at));
            }
        }
    }
    if standing.is_empty() {
        return out;
    }
    let (mut lines, mut ends) = (Vec::new(), HashMap::<(i64, i64), Vec<[f64; 3]>>::new());
    for (_, e) in m.elements.iter().filter(|(_, e)| e.category() == super::PIPE) {
        let Some(g) = m.run_geom(e) else { continue };
        let pts = follow::course(m, e).unwrap_or_else(|| vec![g.a, g.b]);
        if pts.iter().flatten().all(|x| x.is_finite()) {
            for p in [g.a, g.b] {
                ends.entry(square(P2(p[0], p[1]), SQUARE)).or_default().push(p);
            }
            lines.push(Line { pts, half: g.width / 2.0 });
        }
    }
    // The pipes by the squares they pass through, found by walking each: squares as large as keep the walk to a few steps a pipe.
    let steps = |l: &Line| l.pts.windows(2).map(|w| P2(w[0][0], w[0][1]).dist(P2(w[1][0], w[1][1]))).sum::<f64>();
    let across = (lines.iter().map(steps).sum::<f64>() / (16.0 * lines.len().max(1) as f64)).max(SQUARE);
    let mut by: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
    for (i, l) in lines.iter().enumerate() {
        for w in l.pts.windows(2) {
            let (a, b) = (P2(w[0][0], w[0][1]), P2(w[1][0], w[1][1]));
            let n = (a.dist(b) / (across / 2.0)).ceil().max(1.0) as usize;
            for k in 0..=n {
                let list = by.entry(square(a + (b - a) * (k as f64 / n as f64), across)).or_default();
                if list.last() != Some(&i) {
                    list.push(i);
                }
            }
        }
    }
    let round = |(x, y): (i64, i64)| (-1..=1).flat_map(move |dx| (-1..=1).map(move |dy| (x + dx, y + dy)));
    for (id, index, at) in standing {
        let q = P2(at[0], at[1]);
        let met = |p: &[f64; 3]| crate::routing::fitting::dist(*p, at) <= super::zones::REACH;
        if round(square(q, SQUARE)).filter_map(|s| ends.get(&s)).flatten().any(met) {
            continue;
        }
        // The nearest in plan, and of two as near the nearest in height.
        let mut best: Option<(f64, f64, [f64; 3])> = None;
        for &i in round(square(q, across)).filter_map(|s| by.get(&s)).flatten() {
            let Some((p, off)) = lines[i].nearest(q) else { continue };
            let apart = (p[2] - at[2]).abs();
            let nearer = best.is_none_or(|(o, z, _)| off < o - 1e-6 || (off < o + 1e-6 && apart < z));
            if off <= lines[i].half + BESIDE && apart <= APART && nearer {
                best = Some((off, apart, p));
            }
        }
        if let Some((.., foot)) = best {
            out.insert((id, index), foot);
        }
    }
    out
}

fn square(p: P2, across: f64) -> (i64, i64) {
    ((p.0 / across).floor() as i64, (p.1 / across).floor() as i64)
}
