//! Projected lines seen from above. A visible roof or floor splits the lines below it into exposed and hidden
//! stretches. Openings expose the original geometry. The plan decides whether to draw hidden edges dashed.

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
struct Top {
    id: Id,
    floor: bool,
    /// The roof it runs into, whose top it ends at: that one doesn't hide it, and it hides that one's eave, which goes on under it.
    joins: Option<Id>,
    bounds: (P2, P2),
    /// Its pieces, which the model keeps from draw to draw, and the box round each.
    pieces: std::sync::Arc<Vec<RoofPrism>>,
    boxes: Vec<(P2, P2)>,
}

impl Top {
    fn of(m: &Model, id: Id, r: &Roof) -> Option<Top> {
        Self::from_pieces(id, r.join.and_then(|g| m.elements.id(g)), false, m.roof_prisms_kept(id))
    }

    fn from_pieces(id: Id, joins: Option<Id>, floor: bool, pieces: std::sync::Arc<Vec<RoofPrism>>) -> Option<Top> {
        let nowhere = (P2(f64::INFINITY, f64::INFINITY), P2(f64::NEG_INFINITY, f64::NEG_INFINITY));
        let boxes: Vec<_> = pieces.iter().map(|(ring, ..)| bounds(ring).unwrap_or(nowhere)).collect();
        let all: Vec<P2> = boxes.iter().flat_map(|b| [b.0, b.1]).collect();
        Some(Top { id, floor, joins, bounds: bounds(&all)?, pieces, boxes })
    }

    /// How high its top is over `q`: the highest of the pieces there, where they meet; none beside it or in a hole.
    fn at(&self, q: P2) -> Option<f64> {
        // The tolerance that closes seams between roof pieces would extend a slab into its openings.
        let edge = if self.floor { 1e-8 } else { EDGE };
        let over = self.pieces.iter().zip(&self.boxes).filter(|((ring, ..), b)| on(ring, **b, q, edge));
        over.map(|((_, _, top), _)| top.at(q)).reduce(f64::max)
    }
}

/// Whether `q` is on the piece `ring`, whose box is `(lo, hi)`, or its edge.
fn on(ring: &[P2], (lo, hi): (P2, P2), q: P2, edge: f64) -> bool {
    let near = lo.0 - edge <= q.0 && q.0 <= hi.0 + edge && lo.1 - edge <= q.1 && q.1 <= hi.1 + edge;
    near && (geom::contains(ring, q) || geom::ring_edges(ring).any(|(a, b)| geom::dist_to_segment(q, a, b) <= edge))
}

/// The roofs and floors this plan sees from above.
pub(super) struct Covers<'a> {
    m: &'a Model,
    tops: Vec<Top>,
}

impl<'a> Covers<'a> {
    /// `seen` says whether the plan draws a roof from above.
    pub(super) fn new(m: &'a Model, elements: &[(Id, &Element)], seen: impl Fn(Id) -> bool) -> Covers<'a> {
        let tops = elements
            .iter()
            .filter_map(|(id, e)| match e {
                Element::Roof(r) if seen(*id) => Top::of(m, *id, r),
                _ => None,
            })
            .collect();
        Covers { m, tops }
    }

    /// Use the slab's real faces including slopes, openings, shafts and face-hosted voids.
    pub(super) fn add_floor(
        &mut self,
        id: Id,
        f: &Floor,
        range: &PlanRange,
        phase: Option<&str>,
        shafts: &std::collections::BTreeSet<Id>,
        omitted: &std::collections::BTreeSet<Id>,
    ) {
        let m = self.m;
        let plane = m.floor_top_at(f, phase);
        if f.boundary.iter().all(|q| plane.at(*q) < range.depth - TOL) || f.boundary.iter().all(|q| plane.at(*q) > range.cut) {
            return;
        }
        let holes = slab_holes(m, id, crate::hosting::FaceRole::Top, Some(omitted));
        let mut pieces = Vec::new();
        for (ring, bottom, top) in m.floor_prisms_at(f, phase) {
            let rise = ring.iter().map(|q| top.at(*q) - bottom.at(*q)).fold(0.0, f64::max);
            let base = m.less_shafts_excluding(&bottom.lift(&ring), rise, Some(shafts), &f.shaft_exclusions).0;
            for r in less_holes(base, &holes) {
                pieces.push((r, bottom, top));
            }
        }
        if let Some(t) = Top::from_pieces(id, None, true, std::sync::Arc::new(pieces)) {
            self.tops.push(t);
        }
    }

    /// Keep the visible pieces and, when requested, the actual edges below each cover.
    pub(super) fn hide(&self, d: &mut Drawing, hidden_part: Option<Part>) {
        if self.tops.is_empty() {
            return;
        }
        d.mark();
        let subs = d.take_subs();
        let caps = d.take_caps();
        let pattern = d.dash(&DASHED);
        let view = d.view;
        // Each owner's roofs it may be under, and how high it is: worked out once.
        let mut under: std::collections::HashMap<Id, Option<Height<'a>>> = std::collections::HashMap::new();
        let taken = |v: &mut Vec<_>| std::mem::take(v);
        let (prims, owners, parts) = (taken(&mut d.prims), std::mem::take(&mut d.owners), std::mem::take(&mut d.parts));
        let (pens, stages, drawers) = (std::mem::take(&mut d.pens), std::mem::take(&mut d.stages), std::mem::take(&mut d.drawers));
        for (((((((prim, owner), part), pen), sub), stage), drawer), cap) in
            prims.into_iter().zip(owners).zip(parts).zip(pens).zip(subs).zip(stages).zip(drawers).zip(caps)
        {
            let height = owner.filter(|_| hideable(stage)).and_then(|id| {
                let h = under.entry(id).or_insert_with(|| Height::of(self.m, id));
                h.as_ref().map(|h| (id, h))
            });
            let mut behind = Vec::new();
            let seen = match height {
                Some((id, h)) => {
                    // Only physical edges. A beam's optional centre mark must not make a third hidden edge.
                    let edge = hidden_part.is_some()
                        && part == Part::Projection
                        && !(stage == stage::RUN_LINE && matches!(self.m.elements.get(id), Some(Element::Beam(_))));
                    self.seen(prim, id, h, &view, edge.then_some(pattern.as_deref().unwrap_or_default()), &mut behind)
                }
                None => vec![prim],
            };
            let visible = seen.into_iter().map(|p| (p, part));
            for (prim, of) in visible.chain(behind.into_iter().map(|p| (p, hidden_part.unwrap_or(part)))) {
                d.prims.push(prim);
                d.owners.push(owner);
                d.parts.push(of);
                d.pens.push(pen);
                d.subs.push(sub);
                d.caps.push(cap);
                d.stages.push(stage);
                d.drawers.push(drawer);
            }
        }
    }

    /// What is seen of `prim`, drawn for `id`, which reaches as high as `h`.
    fn seen(&self, prim: Prim, id: Id, h: &Height, view: &View, concealed: Option<&[f32]>, behind: &mut Vec<Prim>) -> Vec<Prim> {
        match prim {
            Prim::Line { pts, width, color, dash, closed } => {
                let mm: Vec<P2> = pts.iter().map(|p| view.mm(*p)).collect();
                let near = self.near(id, h, &mm);
                if near.is_empty() {
                    return vec![Prim::Line { pts, width, color, dash, closed }];
                }
                let n = pts.len();
                let segments = if closed { n } else { n.saturating_sub(1) };
                let mut runs: Vec<Vec<(f32, f32)>> = Vec::new();
                let mut whole = true;
                for i in 0..segments {
                    let j = (i + 1) % n.max(1);
                    let (Some(&a), Some(&b), Some(&p), Some(&q)) = (mm.get(i), mm.get(j), pts.get(i), pts.get(j)) else { continue };
                    let hidden = hidden(&near, h, a, b);
                    whole &= hidden.is_empty();
                    let at = |t: f64| (p.0 + (q.0 - p.0) * t as f32, p.1 + (q.1 - p.1) * t as f32);
                    if let Some(pattern) = concealed {
                        for &[t0, t1] in &hidden {
                            let (u, v) = (at(t0), at(t1));
                            if (u.0 - v.0).hypot(u.1 - v.1) > SPECK {
                                behind.push(Prim::Line {
                                    pts: vec![u, v],
                                    width,
                                    color,
                                    dash: (!pattern.is_empty()).then(|| pattern.to_vec()),
                                    closed: false,
                                });
                            }
                        }
                    }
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
                    return vec![Prim::Line { pts, width, color, dash, closed }];
                }
                let long = |run: &Vec<(f32, f32)>| {
                    run.iter().zip(run.iter().skip(1)).map(|(a, b)| (a.0 - b.0).hypot(a.1 - b.1)).sum::<f32>() > SPECK
                };
                let runs = runs.into_iter().filter(long);
                runs.map(|pts| Prim::Line { pts, width, color, dash: dash.clone(), closed: false }).collect()
            }
            Prim::Fill { rings, color } => {
                let over = |ring: &Vec<(f32, f32)>| {
                    let mm: Vec<P2> = ring.iter().map(|p| view.mm(*p)).collect();
                    let near = self.near(id, h, &mm);
                    !near.is_empty() && geom::ring_edges(&mm).all(|(a, b)| covers(&hidden(&near, h, a, b)))
                };
                if !rings.is_empty() && rings.iter().all(over) { Vec::new() } else { vec![Prim::Fill { rings, color }] }
            }
            other => vec![other],
        }
    }

    /// The roofs that may be over `pts`, which `id` draws.
    fn near(&self, id: Id, h: &Height, pts: &[P2]) -> Vec<&Top> {
        let Some((lo, hi)) = bounds(pts) else { return Vec::new() };
        self.tops
            .iter()
            .filter(|t| t.id != id && h.joins() != Some(t.id))
            // A slab masks projected model edges. Floor and roof symbols have their own drawing conventions.
            .filter(|t| {
                !t.floor || !matches!(h, Height::Floor(_) | Height::Roof(_)) && !matches!(self.m.elements.get(id), Some(Element::Floor(_)))
            })
            .filter(|t| t.bounds.0.0 <= hi.0 && lo.0 <= t.bounds.1.0 && t.bounds.0.1 <= hi.1 && lo.1 <= t.bounds.1.1)
            .collect()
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
enum Height<'a> {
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

    fn at(&self, q: P2) -> f64 {
        match self {
            Height::Flat(z) => *z,
            Height::Floor(plane) => plane.at(q),
            Height::Wall(m, w) => walls::top_over(m, w, q),
            // Beside its own faces it isn't known to be under anything.
            Height::Roof(t) => t.at(q).unwrap_or(f64::INFINITY),
        }
    }
}

/// The stretches of the line from `a` to `b`, as fractions of it, in order and apart, where a roof of `near` is over `h`.
fn hidden(near: &[&Top], h: &Height, a: P2, b: P2) -> Vec<[f64; 2]> {
    let mut found: Vec<[f64; 2]> = Vec::new();
    let d = b - a;
    let at = |t: f64| a + d * t;
    for roof in near {
        // Where it passes from one piece to the next, or off the roof.
        let mut cuts = vec![0.0, 1.0];
        for (ring, ..) in roof.pieces.iter() {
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
        let under = |t: f64| {
            roof.at(at(t)).is_some_and(|z| {
                z >= h.at(at(t))
                    + if roof.floor {
                        TOL
                    } else if matches!(h, Height::Roof(_)) {
                        OVER
                    } else {
                        -OVER
                    }
            })
        };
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
