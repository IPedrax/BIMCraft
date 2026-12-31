//! What the roofs a floor plan sees from above hide of what stands under them, and, with them, all else it sees ([`Covers`]). A roof plan's view range reaches down past the
//! storeys below, so it finds their walls, columns, beams, floors, components and lower roofs: their lines are drawn where they
//! rise through a roof or stand clear of it, and left out where a roof is over them.

use super::covers::Covers;
use super::*;
use crate::derived::RoofPrism;

/// How far a roof has to be under what stands there for that to show, mm: a line lying on the roof's top (the eaves of a roof
/// joined to it) is seen.
const OVER: f64 = 5.0;
/// How near a piece's edge, mm, a point is still on it: the pieces meet along their edges, which leaves no gap between them.
const EDGE: f64 = 0.5;
/// The shortest piece of a line worth drawing, pixels.
const SPECK: f32 = 0.05;

/// A roof as it is seen from above: its slab's pieces, each a convex or simple ring in plan with the plane of the top over it.
/// Anything else a plan sees from above is one too ([`Covers`]).
pub(super) struct Top {
    pub(super) id: Id,
    /// The roof it runs into, whose top it ends at: that one doesn't hide it, and it hides that one's eave, which goes on under it.
    joins: Option<Id>,
    pub(super) bounds: (P2, P2),
    /// Its pieces, which the model keeps from draw to draw, and the box round each.
    pub(super) pieces: std::sync::Arc<Vec<RoofPrism>>,
    pub(super) boxes: Vec<(P2, P2)>,
}

impl Top {
    fn of(m: &Model, id: Id, r: &Roof) -> Option<Top> {
        let top = Top::new(id, m.roof_prisms_kept(id))?;
        Some(Top { joins: r.join.and_then(|g| m.elements.id(g)), ..top })
    }

    /// What `id` covers, as `pieces`; none of no piece.
    pub(super) fn new(id: Id, pieces: std::sync::Arc<Vec<RoofPrism>>) -> Option<Top> {
        let nowhere = (P2(f64::INFINITY, f64::INFINITY), P2(f64::NEG_INFINITY, f64::NEG_INFINITY));
        let boxes: Vec<_> = pieces.iter().map(|(ring, ..)| bounds(ring).unwrap_or(nowhere)).collect();
        let all: Vec<P2> = boxes.iter().flat_map(|b| [b.0, b.1]).collect();
        Some(Top { id, joins: None, bounds: bounds(&all)?, pieces, boxes })
    }

    /// How high its top is over `q`: the highest of the pieces there, where they meet; none beside it or in a hole.
    fn at(&self, q: P2) -> Option<f64> {
        let over = self.pieces.iter().zip(&self.boxes).filter(|((ring, ..), b)| on(ring, **b, q));
        over.map(|((_, _, top), _)| top.at(q)).reduce(f64::max)
    }
}

/// Whether `q` is on the piece `ring`, whose box is `(lo, hi)`, or its edge.
fn on(ring: &[P2], (lo, hi): (P2, P2), q: P2) -> bool {
    let near = lo.0 - EDGE <= q.0 && q.0 <= hi.0 + EDGE && lo.1 - EDGE <= q.1 && q.1 <= hi.1 + EDGE;
    near && (geom::contains(ring, q) || geom::ring_edges(ring).any(|(a, b)| geom::dist_to_segment(q, a, b) <= EDGE))
}

/// Whether two boxes meet.
pub(super) fn meets(a: (P2, P2), b: (P2, P2)) -> bool {
    a.0.0 <= b.1.0 && b.0.0 <= a.1.0 && a.0.1 <= b.1.1 && b.0.1 <= a.1.1
}

/// The roofs of a floor plan that hide what is under them: those of `elements` it shows from above.
pub(super) struct Roofs<'a> {
    m: &'a Model,
    tops: Vec<Top>,
}

impl<'a> Roofs<'a> {
    /// `seen` says whether the plan draws a roof from above.
    pub(super) fn new(m: &'a Model, elements: &[(Id, &Element)], seen: impl Fn(Id) -> bool) -> Roofs<'a> {
        let tops = elements
            .iter()
            .filter_map(|(id, e)| match e {
                Element::Roof(r) if seen(*id) => Top::of(m, *id, r),
                _ => None,
            })
            .collect();
        Roofs { m, tops }
    }

    /// Takes out of `d` what its model passes drew under a roof, and under what else `covers` holds: the lines there, a fill a
    /// roof is over the whole of, and what of a fill or a picture something else is over. What it took something of, by the
    /// element it was drawn for, and the box of that, mm: where an edit is to look for it again.
    pub(super) fn hide(&self, d: &mut Drawing, covers: &Covers) -> std::collections::BTreeMap<Id, [f64; 4]> {
        let mut touched = std::collections::BTreeMap::new();
        let mut heights = std::mem::take(&mut d.heights);
        if self.tops.is_empty() && covers.is_empty() {
            return touched;
        }
        heights.resize(d.prims.len(), None);
        d.mark();
        let round = d.caps.is_empty();
        let (subs, caps) = (d.take_subs(), d.take_caps());
        let view = d.view;
        // Each owner's roofs it may be under, and how high it is: worked out once.
        let mut under: std::collections::HashMap<Id, Option<Height<'a>>> = std::collections::HashMap::new();
        let mut covered: std::collections::HashMap<Id, bool> = std::collections::HashMap::new();
        let n = d.prims.len();
        let (prims, owners, parts) = (std::mem::take(&mut d.prims), std::mem::take(&mut d.owners), std::mem::take(&mut d.parts));
        let (pens, stages, drawers) = (std::mem::take(&mut d.pens), std::mem::take(&mut d.stages), std::mem::take(&mut d.drawers));
        d.prims.reserve(n);
        let each = prims.into_iter().zip(owners).zip(parts).zip(pens).zip(subs).zip(caps).zip(stages).zip(drawers).zip(heights);
        for ((((((((prim, owner), part), pen), sub), cap), stage), drawer), tall) in each {
            let by_roofs = owner.filter(|_| hideable(stage) && !self.tops.is_empty());
            // What says its own height is hidden by it; the rest by its owner's.
            let by_covers = owner
                .filter(|_| !covers.is_empty() && super::covers::hideable(stage, tall))
                .filter(|id| *covered.entry(*id).or_insert_with(|| covers.hides(*id)));
            let own = by_roofs.or(by_covers.filter(|_| tall.is_none())).and_then(|id| {
                let h = under.entry(id).or_insert_with(|| Height::of(self.m, id));
                h.as_ref().map(|h| (id, h))
            });
            let whole = pick::bounds(&prim);
            let (mut seen, mut took) = match own.filter(|_| by_roofs.is_some()) {
                Some((id, h)) => {
                    let over = if matches!(h, Height::Roof(_)) { OVER } else { -OVER };
                    seen(prim, h, &view, &|pts| self.near(id, h, pts), over)
                }
                None => (vec![prim], false),
            };
            if let Some(id) = by_covers {
                let said = tall.map(Height::Flat);
                if let Some(h) = said.as_ref().or(own.map(|(_, h)| h)) {
                    let parts = std::mem::take(&mut seen);
                    for prim in parts {
                        let (left, some) = covers.seen(prim, id, h, pen.is_some(), &view);
                        seen.extend(left);
                        took |= some;
                    }
                }
            }
            if let Some(id) = drawer.filter(|_| took) {
                again::grow_box(&mut touched, id, whole, &view);
            }
            for prim in seen {
                d.prims.push(prim);
                d.owners.push(owner);
                d.parts.push(part);
                d.pens.push(pen);
                d.subs.push(sub);
                if !round {
                    d.caps.push(cap);
                }
                d.stages.push(stage);
                d.drawers.push(drawer);
            }
        }
        touched
    }

    /// The roofs that may be over points `pts`, which `id` draws.
    fn near(&self, id: Id, h: &Height, pts: &[P2]) -> Vec<&Top> {
        let Some(b) = bounds(pts) else { return Vec::new() };
        self.tops.iter().filter(|t| t.id != id && h.joins() != Some(t.id)).filter(|t| meets(t.bounds, b)).collect()
    }
}

/// What is seen of `prim`, which reaches as high as `h`, past those `near` finds near points of it that are `over` it or more, and
/// whether they hide any of it.
pub(super) fn seen<'t>(prim: Prim, h: &Height, view: &View, near: &dyn Fn(&[P2]) -> Vec<&'t Top>, over: f64) -> (Vec<Prim>, bool) {
    match prim {
        Prim::Line { pts, width, color, dash, closed } => {
            let mm: Vec<P2> = pts.iter().map(|p| view.mm(*p)).collect();
            let near = near(&mm);
            if near.is_empty() {
                return (vec![Prim::Line { pts, width, color, dash, closed }], false);
            }
            let n = pts.len();
            let segments = if closed { n } else { n.saturating_sub(1) };
            let mut runs: Vec<Vec<(f32, f32)>> = Vec::new();
            let mut whole = true;
            for i in 0..segments {
                let j = (i + 1) % n.max(1);
                let (Some(&a), Some(&b), Some(&p), Some(&q)) = (mm.get(i), mm.get(j), pts.get(i), pts.get(j)) else { continue };
                let hidden = hidden(&near, h, a, b, over);
                whole &= hidden.is_empty();
                let at = |t: f64| (p.0 + (q.0 - p.0) * t as f32, p.1 + (q.1 - p.1) * t as f32);
                let mut from = 0.0;
                for [t0, t1] in hidden.into_iter().chain([[1.0, 1.0]]) {
                    if t0 > from {
                        let ends = (if from == 0.0 { p } else { at(from) }, if t0 == 1.0 { q } else { at(t0) });
                        match runs.last_mut() {
                            Some(run) if from == 0.0 && i > 0 && run.last() == Some(&p) => run.push(ends.1),
                            _ => runs.push(vec![ends.0, ends.1]),
                        }
                    }
                    from = t1;
                }
            }
            if whole {
                return (vec![Prim::Line { pts, width, color, dash, closed }], false);
            }
            let long =
                |run: &Vec<(f32, f32)>| run.iter().zip(run.iter().skip(1)).map(|(a, b)| (a.0 - b.0).hypot(a.1 - b.1)).sum::<f32>() > SPECK;
            let runs = runs.into_iter().filter(long);
            (runs.map(|pts| Prim::Line { pts, width, color, dash: dash.clone(), closed: false }).collect(), true)
        }
        Prim::Fill { rings, color } => {
            let under = |ring: &Vec<(f32, f32)>| {
                let mm: Vec<P2> = ring.iter().map(|p| view.mm(*p)).collect();
                let near = near(&mm);
                !near.is_empty() && geom::ring_edges(&mm).all(|(a, b)| covers(&hidden(&near, h, a, b, over)))
            };
            if !rings.is_empty() && rings.iter().all(under) { (Vec::new(), true) } else { (vec![Prim::Fill { rings, color }], false) }
        }
        other => (vec![other], false),
    }
}

/// The passes whose lines a roof can hide: what stands under the cut plane, seen from it.
fn hideable(stage: u16) -> bool {
    matches!(
        stage,
        stage::FLOOR | stage::COMPONENT | stage::SEEN | stage::SLANT | stage::RUN_LINE | stage::CURTAIN_SEEN | stage::PROJECTION
    )
}

/// How high an element reaches over a point of the plan.
pub(super) enum Height<'a> {
    Flat(f64),
    Floor(walls::Plane),
    Wall(&'a Model, &'a crate::model::Wall),
    Roof(Top),
}

impl<'a> Height<'a> {
    /// Element `id`'s; none of one that no roof hides, or whose height isn't known.
    fn of(m: &'a Model, id: Id) -> Option<Height<'a>> {
        let e = m.elements.get(id)?;
        let flat = |z: f64| z.is_finite().then_some(Height::Flat(z));
        let highest = |zs: &mut dyn Iterator<Item = f64>| flat(zs.fold(f64::NEG_INFINITY, f64::max));
        match e {
            Element::Wall(w) => Some(Height::Wall(m, w)),
            Element::Roof(r) => Top::of(m, id, r).map(Height::Roof),
            Element::Floor(f) if f.shape.is_empty() => Some(Height::Floor(m.floor_top(f))),
            Element::Component(_) => match crate::bounds::primitive(m, id) {
                crate::bounds::Bounds::Box([_, hi]) => flat(hi[2]),
                _ => None,
            },
            Element::Floor(f) => highest(&mut m.floor_faces(f).iter().flat_map(|(ring, top)| ring.iter().map(|p| top.at(*p)))),
            Element::Stair(st) => {
                let tops = stairs::storeys(m, st);
                highest(&mut tops.iter().flat_map(|(_, l)| l.walk.iter().map(|w| w.1)))
            }
            Element::Ramp(r) => {
                let l = stairs::ramp(m, r);
                highest(&mut l.runs.iter().map(|run| run.z.0.max(run.z.1)).chain(l.pads.iter().map(|p| p.z)))
            }
            Element::Railing(rl) => {
                let tall = m.types.railing.get(&rl.type_name).map_or(0.0, |t| t.height);
                highest(&mut stairs::railing(m, rl).iter().map(|(_, z)| z + tall))
            }
            Element::FramingMember(mb) => highest(&mut mb.corners().iter().map(|p| p[2])),
            _ if e.column().is_some() => flat(m.column_span(e).1),
            _ if e.run().is_some() => flat(m.run_geom(e)?.z_span().1),
            _ => None,
        }
    }

    fn joins(&self) -> Option<Id> {
        match self {
            Height::Roof(t) => t.joins,
            _ => None,
        }
    }

    pub(super) fn at(&self, q: P2) -> f64 {
        match self {
            Height::Flat(z) => *z,
            Height::Floor(plane) => plane.at(q),
            Height::Wall(m, w) => walls::top_over(m, w, q),
            // Beside its own faces it isn't known to be under anything.
            Height::Roof(t) => t.at(q).unwrap_or(f64::INFINITY),
        }
    }
}

/// The stretches of the line from `a` to `b`, as fractions of it, in order and apart, where one of `near` is `over` mm over `h`, or more:
/// under it by as much, where that is less than nothing.
fn hidden(near: &[&Top], h: &Height, a: P2, b: P2, over: f64) -> Vec<[f64; 2]> {
    let mut found: Vec<[f64; 2]> = Vec::new();
    let d = b - a;
    let at = |t: f64| a + d * t;
    let along = (P2(a.0.min(b.0) - EDGE, a.1.min(b.1) - EDGE), P2(a.0.max(b.0) + EDGE, a.1.max(b.1) + EDGE));
    for roof in near {
        if !roof.boxes.iter().any(|b| meets(*b, along)) {
            continue;
        }
        // Where it passes from one piece to the next, or off the roof.
        let mut cuts = vec![0.0, 1.0];
        for ((ring, ..), _) in roof.pieces.iter().zip(&roof.boxes).filter(|(_, b)| meets(**b, along)) {
            for (p, q) in geom::ring_edges(ring) {
                let e = q - p;
                let across = d.cross(e);
                if across != 0.0 {
                    let (t, u) = ((p - a).cross(e) / across, (p - a).cross(d) / across);
                    if 0.0 < t && t < 1.0 && (-1e-9..=1.0 + 1e-9).contains(&u) {
                        cuts.push(t);
                    }
                }
            }
        }
        cuts.sort_by(f64::total_cmp);
        let under = |t: f64| roof.at(at(t)).is_some_and(|z| z >= h.at(at(t)) + over);
        for (&t0, &t1) in cuts.iter().zip(cuts.iter().skip(1)) {
            if (t1 - t0) * d.length() < EDGE / 10.0 {
                // Too short to tell: as what is before it.
                if let Some(last) = found.last_mut().filter(|l| l[1] == t0) {
                    last[1] = t1;
                }
                continue;
            }
            // Over one face the top is a plane, and so mostly is what is under it: it goes under once at most in each half.
            let inset = (t1 - t0) * 1e-6;
            let ts = [t0 + inset, (t0 + t1) / 2.0, t1 - inset];
            let (u0, u1, u2) = (under(ts[0]), under(ts[1]), under(ts[2]));
            for (from, to, s, e, was, is) in [(t0, ts[1], ts[0], ts[1], u0, u1), (ts[1], t1, ts[1], ts[2], u1, u2)] {
                match (was, is) {
                    (true, true) => found.push([from, to]),
                    (false, false) => {}
                    _ => {
                        let (mut lo, mut hi) = (s, e);
                        for _ in 0..40 {
                            let mid = (lo + hi) / 2.0;
                            if under(mid) == was { lo = mid } else { hi = mid }
                        }
                        found.push(if was { [from, lo] } else { [hi, to] });
                    }
                }
            }
        }
    }
    found.sort_by(|x, y| x[0].total_cmp(&y[0]));
    let mut out: Vec<[f64; 2]> = Vec::new();
    for [t0, t1] in found {
        match out.last_mut() {
            Some(last) if t0 <= last[1] + 1e-9 => last[1] = last[1].max(t1),
            _ => out.push([t0, t1]),
        }
    }
    out
}

/// Whether `hidden`'s stretches are the whole line.
fn covers(hidden: &[[f64; 2]]) -> bool {
    matches!(hidden, [[t0, t1]] if *t0 <= 1e-6 && *t1 >= 1.0 - 1e-6)
}
