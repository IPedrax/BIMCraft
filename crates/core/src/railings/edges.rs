//! Where people could fall and nothing stops them: the edges of floors and of their openings (of roofs, where asked) along a
//! drop deeper than the project's code lets be, with no railing, wall or parapet; and the stairs and ramps short of a guard or a
//! handrail. It looks over the whole project, so it is asked for (`guard_check`) and is no part of an element's own check.

use super::{Host, sides};
use crate::codes::guards::{GuardRules, climb, guards, holds, stacked};
use crate::codes::handrails::HandrailRules;
use crate::geom::{self, P2};
use crate::model::{Element, Guid, Id, Model, Railing, Side};

/// How far apart an edge is looked at, mm, and at how many places in all, past which they are further apart.
const EVERY: f64 = 200.0;
const MOST: f64 = 100_000.0;
/// How far inside an edge its own top is read, and how far past it, at the least, what a foot would land on.
const INSIDE: f64 = 20.0;
const PAST: f64 = 250.0;
/// How far from an edge a railing or a wall still guards it; and how much lower or higher than it the railing may run.
const BESIDE: f64 = 400.0;
const STEP: f64 = 100.0;
/// How far short of an edge's end what runs along it may stop; and what way it may turn from the edge at most, the cosine.
const SHORT: f64 = 150.0;
const ALONG: f64 = 0.7;
/// At how many places out from the edge the drop is looked for.
const OUT: u32 = 3;
/// The most edges listed.
pub const MAX_LISTED: usize = 1000;

/// A stretch of an edge with nothing along it.
#[derive(Clone, Debug)]
pub struct Edge {
    pub on: Id,
    pub from: P2,
    pub to: P2,
    /// How high its top is, and how deep the drop at the deepest.
    pub z: f64,
    pub drop: f64,
    /// The highest wall along it, over its top, where that is too low to be a guard (0: none).
    pub parapet: f64,
}

/// What a stair or a ramp is short of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lack {
    Guard,
    Handrail,
    /// So many more up the middle of each flight.
    Middle(usize),
}

/// What stands along an edge: a railing's line with whether it is a guard, or a wall with its faces and heights.
enum Along<'a> {
    Railing(Vec<(P2, f64)>),
    Wall(crate::walls::Axis, (f64, f64), &'a crate::model::Wall, std::cell::OnceCell<(f64, f64)>),
}

type Box2 = (P2, P2);

fn around(points: impl Iterator<Item = P2>) -> Box2 {
    points.fold((P2(f64::MAX, f64::MAX), P2(f64::MIN, f64::MIN)), |(a, b), p| {
        (P2(a.0.min(p.0), a.1.min(p.1)), P2(b.0.max(p.0), b.1.max(p.1)))
    })
}

fn within((lo, hi): Box2, p: P2, by: f64) -> bool {
    p.0 >= lo.0 - by && p.0 <= hi.0 + by && p.1 >= lo.1 - by && p.1 <= hi.1 + by
}

/// The edges of the project's floors, and of its roofs with `roofs`, that have nothing along them over a drop deeper than the
/// project's code's; the elements `only`, or all.
pub fn open(m: &Model, only: Option<&[Id]>, roofs: bool) -> Vec<Edge> {
    let rules = m.rules::<GuardRules>();
    if rules.drop <= 0.0 {
        return Vec::new();
    }
    let least = m.stair_rules().guard_min;
    // What a foot lands on, each with its box in plan.
    let mut tops: Vec<(Id, Box2, Host)> = Vec::new();
    let mut along: Vec<(Box2, Along)> = Vec::new();
    for (id, e) in m.elements.iter() {
        let ring: Vec<P2> = match e {
            Element::Floor(f) => f.boundary.clone(),
            Element::Roof(r) => r.boundary.clone(),
            Element::Toposolid(t) => t.boundary.clone(),
            Element::Stair(_) | Element::Ramp(_) => {
                let l = crate::stairs::layout(m, e);
                let reach = l.as_ref().map_or(0.0, |l| l.width);
                let (a, b) = around(l.iter().flat_map(|l| l.walk.iter().map(|q| q.0)));
                vec![a - P2(reach, reach), b + P2(reach, reach)]
            }
            Element::Railing(rl) => {
                if m.types.railing.get(&rl.type_name).is_some_and(|t| guards(&stacked(t)).is_some()) {
                    let line = crate::stairs::railing(m, rl);
                    along.push((around(line.iter().map(|q| q.0)), Along::Railing(line)));
                }
                continue;
            }
            Element::Wall(w) => {
                let (axis, faces) = (crate::walls::Axis::of(w), crate::walls::faces(m, w));
                let deep = faces.0.abs().max(faces.1.abs());
                let line = (0..=16).map(|k| axis.at(axis.length() * f64::from(k) / 16.0, 0.0));
                let (a, b) = around(line);
                // An arc's middle stands out past its points by less than its depth here.
                let bow = deep + axis.length() / 64.0;
                along.push(((a - P2(bow, bow), b + P2(bow, bow)), Along::Wall(axis, faces, w, std::cell::OnceCell::new())));
                continue;
            }
            _ => continue,
        };
        let (lo, hi) = around(ring.iter().copied());
        if lo.0 <= hi.0
            && let Some(host) = Host::of(m, m.guid(*id), &[lo, hi], None)
        {
            tops.push((*id, (lo, hi), host));
        }
    }
    let ground = m.levels().iter().map(|(_, l)| l.elevation).fold(f64::MAX, f64::min);
    let shafts: Vec<&Vec<P2>> =
        m.elements.values().filter_map(|e| if let Element::Shaft(s) = e { Some(&s.boundary) } else { None }).collect();
    let mut loops: Vec<(Id, Vec<P2>)> = Vec::new();
    for (id, e) in m.elements.iter().filter(|(id, _)| only.is_none_or(|o| o.contains(id))) {
        let (outline, holes) = match e {
            Element::Floor(f) => (&f.boundary, &f.openings),
            Element::Roof(r) if roofs => (&r.boundary, &r.openings),
            _ => continue,
        };
        loops.extend(std::iter::once(outline).chain(holes).chain(shafts.iter().copied()).map(|q| (*id, q.clone())));
    }
    let total: f64 = loops.iter().map(|(_, q)| q.iter().zip(q.iter().cycle().skip(1)).map(|(a, b)| a.dist(*b)).sum::<f64>()).sum();
    let every = EVERY.max(total / MOST);
    let mut out: Vec<Edge> = Vec::new();
    for (id, ring) in &loops {
        let Some((_, own_box, own)) = tops.iter().find(|t| t.0 == *id) else { continue };
        let top = |p: P2| within(*own_box, p, PAST).then(|| own.under(0, p, None)).flatten().map(|x| x.1);
        for (&a, &b) in ring.iter().zip(ring.iter().cycle().skip(1)) {
            let len = a.dist(b);
            if len < 1.0 {
                continue;
            }
            let u = (b - a) * (1.0 / len);
            let n = (len / every).ceil().max(1.0) as usize;
            let mut was: Option<Edge> = None;
            for k in 0..n {
                let (s, t) = (len * k as f64 / n as f64, len * (k + 1) as f64 / n as f64);
                let p = a + u * ((s + t) / 2.0);
                let here = (|| {
                    // The side it is on, and nothing of it on the other: an edge of its own, whichever way round the ring goes.
                    let side = [u.perp(), u.perp() * -1.0].into_iter().find(|v| top(p + *v * INSIDE).is_some())?;
                    let z = top(p + side * INSIDE)?;
                    let near = p - side * PAST;
                    if top(p - side * INSIDE).is_some() || top(near).is_some_and(|q| z - q <= rules.drop) {
                        return None;
                    }
                    // Where a stair or a ramp comes up to it, people walk on: its steps are no drop, however soon they go down.
                    let steps = |(other, at, host): &(Id, Box2, Host)| {
                        matches!(m.elements.get(*other), Some(Element::Stair(_) | Element::Ramp(_)))
                            && within(*at, near, 0.0)
                            && host.under(0, near, Some(z)).is_some_and(|x| (z - x.1).abs() <= rules.drop)
                    };
                    if tops.iter().any(steps) {
                        return None;
                    }
                    // How deep it is at `foot`: down to the highest of what is there at or under this edge, else to the ground.
                    let deep = |foot: P2| {
                        let mut found: Option<f64> = None;
                        for (other, at, host) in &tops {
                            if other == id || !within(*at, foot, 0.0) {
                                continue;
                            }
                            // Each turn of a stair that passes over itself: the highest at or under this edge.
                            let Some((_, q, _)) = host.under(0, foot, Some(z)) else { continue };
                            if q <= z + STEP {
                                found = Some(found.map_or(z - q, |d: f64| d.min(z - q)));
                            }
                        }
                        found.unwrap_or(z - ground)
                    };
                    let mut drop = deep(near);
                    // Beside something as high, it is no edge; beside a step down, what is past that step counts too.
                    if drop > STEP {
                        for k in 1..=OUT {
                            let foot = p - side * (rules.drop_within * f64::from(k) / f64::from(OUT)).max(PAST);
                            if top(foot).is_none() {
                                drop = drop.max(deep(foot));
                            }
                        }
                    }
                    if drop <= rules.drop + 0.05 {
                        return None;
                    }
                    // Along the edge, and not across its end round a corner.
                    let runs = |q: P2, way: P2| way.dot(u).abs() >= ALONG && (q - p).dot(u).abs() <= SHORT;
                    let mut parapet: f64 = 0.0;
                    for (_, what) in along.iter().filter(|(at, _)| within(*at, p, BESIDE)) {
                        match what {
                            Along::Railing(line) => {
                                let near = line.windows(2).any(|w| {
                                    let &[(c, zc), (d, zd)] = w else { return false };
                                    let k = geom::param_on_segment(p, c, d);
                                    let q = c + (d - c) * k;
                                    runs(q, (d - c).unit()) && p.dist(q) <= BESIDE && (zc + (zd - zc) * k - z).abs() <= STEP
                                });
                                if near {
                                    return None;
                                }
                            }
                            Along::Wall(axis, faces, w, heights) => {
                                let (s, off) = axis.project(p);
                                let past = (faces.0.min(faces.1) - off).max(off - faces.0.max(faces.1)).max(0.0);
                                let on = s.clamp(0.0, axis.length());
                                let way = (axis.at((on + 1.0).min(axis.length()), 0.0) - axis.at((on - 1.0).max(0.0), 0.0)).unit();
                                if past > BESIDE || !runs(axis.at(on, off), way) {
                                    continue;
                                }
                                let (base, high) = *heights.get_or_init(|| crate::walls::heights(m, w));
                                if base > z + STEP {
                                    continue;
                                }
                                if high >= z + least - 0.05 {
                                    return None;
                                }
                                parapet = parapet.max(high - z);
                            }
                        }
                    }
                    Some((z, drop, parapet))
                })();
                match (here, &mut was) {
                    (Some((z, drop, parapet)), Some(e)) => {
                        e.to = a + u * t;
                        (e.z, e.drop, e.parapet) = (e.z.max(z), e.drop.max(drop), e.parapet.max(parapet));
                    }
                    (Some((z, drop, parapet)), None) => was = Some(Edge { on: *id, from: a + u * s, to: a + u * t, z, drop, parapet }),
                    (None, _) => out.extend(was.take()),
                }
            }
            out.extend(was);
            if out.len() >= MAX_LISTED {
                out.truncate(MAX_LISTED);
                return out;
            }
        }
    }
    out
}

/// What each stair and ramp of `only`, or of the project, is short of by its code, and on which side.
pub fn lacking(m: &Model, only: Option<&[Id]>) -> Vec<(Id, Option<Side>, Lack)> {
    let (drop, hand, stairs) = (m.rules::<GuardRules>().drop, m.rules::<HandrailRules>(), m.stair_rules());
    let lookup = m.lookup();
    let mut out = Vec::new();
    for (id, e) in m.elements.iter().filter(|(id, _)| only.is_none_or(|o| o.contains(id))) {
        let (rise, width, storeys) = match e {
            Element::Stair(st) => {
                let (n, riser, _) = m.flight(st);
                (f64::from(n) * riser, st.width, m.storeys(st).iter().map(|s| s.0).collect::<Vec<Guid>>())
            }
            Element::Ramp(r) => (climb(m, e), r.width, Vec::new()),
            _ => continue,
        };
        let own: Vec<&Railing> = lookup
            .referrers(&m.guid(*id))
            .filter_map(|r| match m.elements.get(r) {
                Some(Element::Railing(rl)) if rl.host == Some(m.guid(*id)) => Some(rl),
                _ => None,
            })
            .collect();
        // One all the way up, or one in each storey.
        let every = |side: Side, is: &dyn Fn(&Railing) -> bool| {
            let there: Vec<&&Railing> = own.iter().filter(|r| r.side == Some(side) && is(r)).collect();
            there.iter().any(|r| r.storey.is_none())
                || (!storeys.is_empty() && storeys.iter().all(|s| there.iter().any(|r| r.storey == Some(*s))))
        };
        let of = |r: &Railing| m.types.railing.get(&r.type_name).map(stacked);
        let handrails = hand.both_sides && (matches!(e, Element::Stair(_)) || rise > hand.ramp_rise + 0.05);
        for side in [Side::Left, Side::Right] {
            if drop > 0.0
                && rise > drop + 0.05
                && !every(side, &|r| of(r).is_some_and(|t| guards(&t).is_some()))
                && !sides::along_wall(m, *id, side)
            {
                out.push((*id, Some(side), Lack::Guard));
            }
            if handrails && !every(side, &|r| of(r).is_some_and(|t| holds(&t, &stairs))) {
                out.push((*id, Some(side), Lack::Handrail));
            }
        }
        if let Element::Stair(st) = e {
            let due = hand.between(width);
            let flights = crate::stairs::layout(m, e).map_or(0, |l| l.runs.len()).min(sides::middles(m, st, 1).len());
            let has = (0..flights).map(|f| own.iter().filter(|r| r.middle.is_some_and(|x| x.flight == f)).count()).min().unwrap_or(due);
            if due > has {
                out.push((*id, None, Lack::Middle(due - has)));
            }
        }
    }
    out
}
