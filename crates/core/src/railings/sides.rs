//! Which sides of a stair run along a wall, and where the handrails between its two sides stand.

use crate::geom::P2;
use crate::model::{Element, Guid, Id, Model, Railing, RailingMiddle, Side, Stair};

/// How far from a stair's edge a wall may stand and still be the wall beside it, mm.
const BESIDE: f64 = 150.0;
/// How much of a side runs along walls for it to be a wall's.
const MOST: f64 = 0.8;
/// How often a side is looked at, mm; and how high over the steps, the height a handrail is about at.
const EVERY: f64 = 100.0;
const HAND: f64 = 900.0;

/// Whether `side` of stair or ramp `host` runs along walls: most of its edge has one beside it, as high as a hand on a rail.
pub fn along_wall(m: &Model, host: Id, side: Side) -> bool {
    let Some(e) = m.elements.get(host) else { return false };
    let layouts: Vec<crate::stairs::Layout> = match e {
        Element::Stair(st) => crate::stairs::storeys(m, st).into_iter().map(|(_, l)| l).collect(),
        _ => crate::stairs::layout(m, e).into_iter().collect(),
    };
    let out = if side == Side::Left { 1.0 } else { -1.0 };
    let edges: Vec<Vec<(P2, f64)>> = layouts.iter().map(|l| crate::stairs::offset(&l.walk, out * l.width / 2.0)).collect();
    let near: Vec<(&crate::model::Wall, _, _)> = m
        .elements
        .values()
        .filter_map(|e| if let Element::Wall(w) = e { Some((w, crate::walls::faces(m, w), crate::walls::heights(m, w))) } else { None })
        .collect();
    let up = layouts.iter().flat_map(|l| &l.walk).map(|q| q.1).fold(f64::MIN, f64::max);
    let beside = |p: P2, z: f64| {
        near.iter().any(|(w, faces, (base, top))| {
            // One that stops at the floor the stair climbs to is as high as it is asked to be.
            if z + HAND < *base || (z + HAND).min(up) > *top + 1.0 {
                return false;
            }
            let axis = crate::walls::Axis::of(w);
            let (s, off) = axis.project(p);
            let (low, high) = (faces.0.min(faces.1), faces.0.max(faces.1));
            let past = (low - off).max(off - high).max(0.0);
            past <= BESIDE && p.dist(axis.at(s, off)) <= BESIDE
        })
    };
    let (mut all, mut walled) = (0usize, 0usize);
    for w in edges.iter().flat_map(|edge| edge.windows(2)) {
        let &[(a, za), (b, zb)] = w else { continue };
        let n = (a.dist(b) / EVERY).ceil().clamp(1.0, 1000.0) as usize;
        for k in 0..n {
            let t = (k as f64 + 0.5) / n as f64;
            all += 1;
            walled += usize::from(beside(a + (b - a) * t, za + (zb - za) * t));
        }
    }
    all > 0 && walled as f64 >= MOST * all as f64
}

/// Each railing along a side of a stair of several storeys that people cross at the floors, one for each storey ([`Railing::storey`]);
/// one on the side of the well as it is, going round it from floor to floor.
pub fn by_storey(m: &Model, made: Vec<Railing>) -> Vec<Railing> {
    let split = |r: Railing| {
        let on = r.host.zip(r.side).filter(|_| r.path.is_empty() && r.storey.is_none());
        let levels: Vec<Guid> = match on.and_then(|(h, side)| Some((m.elements.get(h)?, h, side))) {
            Some((Element::Stair(st), h, side)) if st.multistorey && !crate::stairs::goes_round(m, h, side) => {
                m.storeys(st).into_iter().map(|s| s.0).collect()
            }
            _ => Vec::new(),
        };
        if levels.len() < 2 { vec![r] } else { levels.into_iter().map(|on| Railing { storey: Some(on), ..r.clone() }).collect() }
    };
    made.into_iter().flat_map(split).collect()
}

/// The railings along stairs `changed` since `before` that climb more storeys now, as [`by_storey`] would have them, each with its
/// id: one on the side people cross at the floors is the first storey's, and [`risen`] makes the rest; one round the well closes
/// the top floor's opening once there is more than one storey, as a new one does.
pub(crate) fn parted(m: &Model, before: &Model, changed: &[Id]) -> Vec<(Id, Railing)> {
    let mut out = Vec::new();
    for &id in changed {
        let (Some(Element::Stair(st)), Some(Element::Stair(was))) = (m.elements.get(id), before.elements.get(id)) else { continue };
        let (now, was) = (m.storeys(st), before.storeys(was));
        let Some(first) = now.first().filter(|_| st.multistorey && now.len() > was.len().max(1)) else { continue };
        let host = m.guid(id);
        for (rail, e) in &m.elements {
            let Element::Railing(rl) = e else { continue };
            let Some(side) = rl.side.filter(|_| rl.host == Some(host) && rl.storey.is_none() && rl.path.is_empty()) else { continue };
            if !crate::stairs::goes_round(m, host, side) {
                out.push((*rail, Railing { storey: Some(first.0), close_top: false, ..rl.clone() }));
            } else if was.len() < 2 && !rl.close_top {
                out.push((*rail, Railing { close_top: true, ..rl.clone() }));
            }
        }
    }
    out
}

/// The railings stairs `changed` since `before` ask for on storeys they have now and had not: each side's as on the storey below, with
/// nothing changed by hand.
pub(crate) fn risen(m: &Model, before: &Model, changed: &[Id]) -> Vec<Railing> {
    let mut out = Vec::new();
    for &id in changed {
        let (Some(Element::Stair(now)), Some(Element::Stair(was))) = (m.elements.get(id), before.elements.get(id)) else { continue };
        let (now, was) = (m.storeys(now), before.storeys(was));
        if !now.iter().any(|s| was.iter().all(|w| w.0 != s.0)) {
            continue;
        }
        let host = m.guid(id);
        let own: Vec<&Railing> = (m.elements.values())
            .filter_map(|e| if let Element::Railing(rl) = e { Some(rl) } else { None })
            .filter(|rl| rl.host == Some(host) && rl.storey.is_some())
            .collect();
        for (i, on) in now.iter().enumerate().filter(|(_, s)| was.iter().all(|w| w.0 != s.0)) {
            for side in [Side::Left, Side::Right] {
                let up = |level: Guid| own.iter().find(|rl| rl.side == Some(side) && rl.storey == Some(level));
                if up(on.0).is_some() {
                    continue;
                }
                let Some(like) = now.iter().take(i).rev().find_map(|s| up(s.0)) else { continue };
                out.push(Railing { storey: Some(on.0), parts: Vec::new(), junctions: Vec::new(), ..(*like).clone() });
            }
        }
    }
    out
}

/// The railings of stairs `changed` since `before` on storeys they had then and have no more: there is nothing for them to go along.
pub(crate) fn sunk(m: &Model, before: &Model, changed: &[Id]) -> Vec<Id> {
    let mut out = Vec::new();
    for &id in changed {
        let (Some(Element::Stair(now)), Some(Element::Stair(was))) = (m.elements.get(id), before.elements.get(id)) else { continue };
        let (now, was) = (m.storeys(now), before.storeys(was));
        let gone: Vec<Guid> = was.iter().map(|w| w.0).filter(|w| now.iter().all(|s| s.0 != *w)).collect();
        if gone.is_empty() {
            continue;
        }
        let host = m.guid(id);
        let there =
            |e: &Element| matches!(e, Element::Railing(rl) if rl.host == Some(host) && rl.storey.is_some_and(|on| gone.contains(&on)));
        out.extend(m.elements.iter().filter(|(_, e)| there(e)).map(|(id, _)| *id));
    }
    out
}

/// The handrails stair `st` is due between its two sides: `between` of them up each flight, as far from each other as from the
/// sides.
pub fn middles(m: &Model, st: &Stair, between: usize) -> Vec<RailingMiddle> {
    let Some(l) = crate::stairs::layout(m, &Element::Stair(st.clone())) else { return Vec::new() };
    let across = |k: usize| k as f64 / (between + 1) as f64;
    (0..l.runs.len()).flat_map(|flight| (1..=between).map(move |k| RailingMiddle { flight, across: across(k) })).collect()
}

/// The line of a handrail `at` between stair `st`'s sides, up its flight.
pub fn line(l: &crate::stairs::Layout, at: &RailingMiddle) -> Vec<(P2, f64)> {
    let Some(r) = l.runs.get(at.flight) else { return Vec::new() };
    let out = r.u.perp() * (r.width * (0.5 - at.across));
    vec![(r.start + out, r.z.0), (r.end() + out, r.z.1)]
}
