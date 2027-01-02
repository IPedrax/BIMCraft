//! Projected lines seen from above. A roof, and with it all else a floor plan sees over something ([`Covers`]: floors, furniture,
//! low walls), splits the lines under it into exposed and hidden stretches. Openings expose the original geometry. The plan
//! decides whether to draw hidden edges dashed.

use rayon::prelude::*;

use super::covers::Covers;
use super::*;
use crate::derived::RoofPrism;

/// How far a roof has to be under what stands there for that to show, mm: a line lying on the roof's top (the eaves of a roof
/// joined to it) is seen.
const OVER: f64 = 5.0;
/// How near a piece's edge, mm, a point is still on it: the pieces meet along their edges, which leaves no gap between them.
const EDGE: f64 = 0.5;
/// How near, mm, where a line goes under a roof is found.
const NEAR: f64 = 1e-3;
/// The shortest piece of a line worth drawing, pixels.
const SPECK: f32 = 0.05;

/// A roof as it is seen from above: its slab's pieces, each a convex or simple ring in plan with the plane of the top over it.
/// Anything else a plan sees from above is one too ([`Covers`]).
pub(super) struct Top {
    pub(super) id: Id,
    /// The roof it runs into, whose top it ends at: that one doesn't hide it, and it hides that one's eave, which goes on under it.
    joins: Option<Id>,
    /// Whether it is a floor's. The tolerance that closes seams between other pieces would extend a slab into its openings.
    pub(super) floor: bool,
    pub(super) bounds: (P2, P2),
    /// The highest its top is anywhere, mm.
    pub(super) high: f64,
    /// Its pieces, which the model keeps from draw to draw, and the box round each.
    pub(super) pieces: std::sync::Arc<Vec<RoofPrism>>,
    pub(super) boxes: Vec<(P2, P2)>,
    /// The edges of each piece of many, by bands, once asked.
    bands: Vec<std::sync::OnceLock<Bands>>,
}

/// How near its edge a point is still on a floor, mm.
const FLUSH: f64 = 1e-8;
/// The most edges a piece has that are gone through each time.
const FEW: usize = 24;

/// A ring's edges by the bands across the plan they come within [`EDGE`] of: a point or a line is asked only of those in its own.
struct Bands {
    from: f64,
    tall: f64,
    edges: Vec<Vec<(P2, P2)>>,
}

impl Bands {
    fn of(ring: &[P2], (lo, hi): (P2, P2)) -> Bands {
        let from = lo.1 - EDGE;
        let made = |n: usize| Bands { from, tall: ((hi.1 + EDGE - from) / n as f64).max(EDGE), edges: vec![Vec::new(); n] };
        let mut bands = made((ring.len() / 3).clamp(1, 512));
        // A comb's edges each run through every band: fewer of those, so as not to hold each edge many times over.
        let spans = |bands: &Bands| -> usize { geom::ring_edges(ring).map(|e| bands.of_edge(e).count()).sum() };
        while bands.edges.len() > 1 && spans(&bands) > ring.len().saturating_mul(8) {
            bands = made(bands.edges.len() / 2);
        }
        for (a, b) in geom::ring_edges(ring) {
            let within = bands.of_edge((a, b));
            bands.edges.get_mut(within).into_iter().flatten().for_each(|band| band.push((a, b)));
        }
        bands
    }

    /// The bands edge `(a, b)` comes near.
    fn of_edge(&self, (a, b): (P2, P2)) -> std::ops::RangeInclusive<usize> {
        self.within(a.1.min(b.1) - EDGE, a.1.max(b.1) + EDGE)
    }

    /// The bands from height `y0` of the plan to `y1`.
    fn within(&self, y0: f64, y1: f64) -> std::ops::RangeInclusive<usize> {
        let last = self.edges.len().saturating_sub(1);
        let band = |y: f64| (((y - self.from) / self.tall).max(0.0) as usize).min(last);
        band(y0)..=band(y1)
    }
}

/// A primitive that may be under something: which it is, whose, and how high where it says.
struct Job {
    i: usize,
    id: Id,
    by_roofs: bool,
    by_covers: bool,
    /// Whether its hidden part is drawn dashed.
    dashed: bool,
    /// Whether it is a floor's solid fill, which covers the drawings and scans laid under it.
    solid: bool,
    tall: Option<f64>,
    prim: Prim,
}

/// What was made of a [`Job`]: what is drawn in its place, the first of it the paper under a floor's fill where `masked`, and
/// the box of what it was, where any of it is hidden.
struct Looked {
    i: usize,
    left: Vec<Prim>,
    masked: bool,
    took: Option<[f32; 4]>,
}

/// The hidden stretches of lines drawn dashed, and the dashes to draw them in, where they are.
pub(super) struct Behind<'d> {
    dash: Option<&'d Option<Vec<f32>>>,
    lines: Vec<Prim>,
}

/// Each of `counts` of `of`'s values, in order, as many times over as it says.
fn spread<T: Clone>(of: &mut Vec<T>, counts: &[(usize, usize)]) {
    let Some(&(first, _)) = counts.first().filter(|(first, _)| *first < of.len()) else { return };
    let mut counts = counts.iter().peekable();
    for (i, x) in (first..).zip(of.split_off(first)) {
        match counts.next_if(|(at, _)| *at == i) {
            Some((_, n)) => of.extend(std::iter::repeat_n(x, *n)),
            None => of.push(x),
        }
    }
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
        // On a piece's edge it is asked a little past it too.
        let highest = |(ring, _, top): &RoofPrism| {
            ring.iter().map(|q| top.at(*q)).fold(f64::NEG_INFINITY, f64::max) + top.g.0.hypot(top.g.1) * EDGE * 2.0
        };
        let high = pieces.iter().map(highest).fold(f64::NEG_INFINITY, f64::max);
        let bands = pieces.iter().map(|_| std::sync::OnceLock::new()).collect();
        Some(Top { id, joins: None, floor: false, bounds: bounds(&all)?, high, pieces, boxes, bands })
    }

    /// How high its top is over `q`: the highest of the pieces there, where they meet; none beside it or in a hole.
    fn at(&self, q: P2) -> Option<f64> {
        let edge = if self.floor { FLUSH } else { EDGE };
        let pieces = self.pieces.iter().zip(&self.boxes).enumerate();
        let over = pieces.filter(|(i, ((ring, ..), b))| {
            if ring.len() <= FEW || !by_edge(**b, q, edge) {
                return on(ring, **b, q, edge);
            }
            let Some(bands) = self.bands(*i) else { return on(ring, **b, q, edge) };
            let near = || bands.edges.get(bands.within(q.1, q.1)).into_iter().flatten().flatten().copied();
            geom::contains_edges(near(), q) || near().any(|(a, b)| geom::dist_to_segment(q, a, b) <= edge)
        });
        over.map(|(_, ((_, _, top), _))| top.at(q)).reduce(f64::max)
    }

    fn bands(&self, piece: usize) -> Option<&Bands> {
        let ((ring, ..), own) = self.pieces.get(piece).zip(self.boxes.get(piece))?;
        Some(self.bands.get(piece)?.get_or_init(|| Bands::of(ring, *own)))
    }

    /// Hands `to` the edges of piece `i` that may cross box `along`, one perhaps more than once.
    fn edges_by(&self, i: usize, along: (P2, P2), to: &mut dyn FnMut((P2, P2))) {
        let Some((ring, ..)) = self.pieces.get(i) else { return };
        match (ring.len() > FEW).then(|| self.bands(i)).flatten() {
            Some(bands) => {
                let near = bands.edges.get(bands.within(along.0.1, along.1.1)).into_iter().flatten().flatten().copied();
                near.filter(|(a, b)| a.0.max(b.0) >= along.0.0 && a.0.min(b.0) <= along.1.0).for_each(to);
            }
            None => geom::ring_edges(ring).for_each(to),
        }
    }
}

/// Whether `q` is on the piece `ring`, whose box is `own`, or within `edge` of its edge.
fn on(ring: &[P2], own: (P2, P2), q: P2, edge: f64) -> bool {
    by_edge(own, q, edge) && (geom::contains(ring, q) || geom::ring_edges(ring).any(|(a, b)| geom::dist_to_segment(q, a, b) <= edge))
}

/// Whether `q` is in the box from `lo` to `hi`, or within `edge` of it.
fn by_edge((lo, hi): (P2, P2), q: P2, edge: f64) -> bool {
    lo.0 - edge <= q.0 && q.0 <= hi.0 + edge && lo.1 - edge <= q.1 && q.1 <= hi.1 + edge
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
    /// roof is over the whole of, and what of a fill or a picture something else is over. With `show_hidden` the edges it takes
    /// are drawn dashed. What it took something of, by the element it was drawn for, and the box of that, mm: where an edit is to
    /// look for it again.
    pub(super) fn hide(&self, d: &mut Drawing, covers: &Covers, show_hidden: bool) -> std::collections::BTreeMap<Id, [f64; 4]> {
        let mut touched = std::collections::BTreeMap::new();
        let mut heights = std::mem::take(&mut d.drawn_tops);
        if self.tops.is_empty() && covers.is_empty() {
            return touched;
        }
        let n = d.prims.len();
        heights.resize(n, None);
        d.mark();
        let view = d.view;
        // What may be under something, taken out of the drawing to be looked at; most of a plan mostly isn't.
        let (owners, stages, parts, pens) = (&d.owners, &d.stages, &d.parts, &d.pens);
        let mut jobs: Vec<Job> = Vec::new();
        for (i, (prim, tall)) in d.prims.iter_mut().zip(heights).enumerate() {
            let (Some(Some(id)), Some(stage)) = (owners.get(i).copied(), stages.get(i).copied()) else { continue };
            let (by_roofs, by_covers) = (!self.tops.is_empty() && hideable(stage), covers.may_hide(i));
            if by_roofs || by_covers {
                let prim = std::mem::replace(prim, Prim::Fill { rings: Vec::new(), color: Rgb(0, 0, 0) });
                let (part, e) = (parts.get(i).copied().unwrap_or_default(), || self.m.elements.get(id));
                // Only physical edges. A beam's centre mark must not make a third hidden edge.
                let mark = || stage == stage::RUN_LINE && matches!(e(), Some(Element::Beam(_)));
                let dashed = show_hidden && part == Part::Projection && matches!(prim, Prim::Line { .. }) && !mark();
                let solid = by_covers
                    && part == Part::Pattern
                    && matches!((&prim, pens.get(i)), (Prim::Fill { .. }, Some(None)))
                    && matches!(e(), Some(Element::Floor(_)));
                jobs.push(Job { i, id, by_roofs, by_covers, dashed, solid, tall, prim });
            }
        }
        // How high each of their owners is, worked out once: what says its own height is hidden by it, the rest by its owner's.
        let asked: std::collections::BTreeSet<Id> = jobs.iter().filter(|j| j.by_roofs || j.tall.is_none()).map(|j| j.id).collect();
        let asked: Vec<Id> = asked.into_iter().collect();
        let high: std::collections::HashMap<Id, Height<'a>> =
            asked.into_par_iter().with_min_len(64).filter_map(|id| Some((id, Height::of(self.m, id)?))).collect();
        let dash = d.dash(&DASHED);
        let looked: Vec<Looked> = jobs
            .into_par_iter()
            .with_min_len(64)
            .map(|Job { i, id, by_roofs, by_covers, dashed, solid, tall, prim }| {
                let mut behind = Behind { dash: dashed.then_some(&dash), lines: Vec::new() };
                let own = high.get(&id);
                let whole = pick::bounds(&prim);
                let (mut left, mut took) = match own.filter(|_| by_roofs) {
                    Some(h) => {
                        let over = if matches!(h, Height::Roof(_)) { OVER } else { -OVER };
                        seen(prim, h, &view, &|pts| self.near(id, h, pts), over, &mut behind)
                    }
                    None => (vec![prim], false),
                };
                let mut under = None;
                let said = tall.map(Height::Flat);
                if by_covers && let Some(h) = said.as_ref().or(own) {
                    let dot = pens.get(i).is_some_and(Option::is_some);
                    for prim in std::mem::take(&mut left) {
                        let all = if solid && let Prim::Fill { rings, .. } = &prim { Some(rings.clone()) } else { None };
                        let (seen, some) = covers.seen(prim, id, h, dot, said.is_some(), &view, &mut behind);
                        // What the fill covered of the drawings under it stays covered where something else is over them both.
                        under = all.filter(|_| some).map(|rings| Prim::Fill { rings, color: PAPER });
                        left.extend(seen);
                        took |= some;
                    }
                }
                let masked = under.is_some();
                left.extend(behind.lines);
                left.splice(0..0, under);
                Looked { i, left, masked, took: took.then_some(whole) }
            })
            .collect();
        // One left of one goes back where it was; where more or none are, what is after it moves.
        let mut moved: Vec<(usize, Vec<Prim>)> = Vec::new();
        let mut masks: Vec<usize> = Vec::new();
        let mut later = 0_isize;
        for Looked { i, mut left, masked, took } in looked {
            if masked {
                masks.extend(i.checked_add_signed(later));
            }
            if let (Some(whole), Some(Some(id))) = (took, d.drawers.get(i)) {
                again::grow_box(&mut touched, *id, whole, &view);
            }
            match (left.len(), d.prims.get_mut(i)) {
                (1, Some(at)) => left.pop().into_iter().for_each(|p| *at = p),
                (n, _) => {
                    later += n as isize - 1;
                    moved.push((i, left));
                }
            }
        }
        let counts: Vec<(usize, usize)> = moved.iter().map(|(i, left)| (*i, left.len())).collect();
        // What covers the drawings alone is no one's: not picked, nor kept over a region.
        let unown = |owners: &mut Vec<Option<Id>>| masks.iter().for_each(|&i| owners.get_mut(i).into_iter().for_each(|o| *o = None));
        let Some(&(first, _)) = counts.first() else {
            unown(&mut d.owners);
            return touched;
        };
        d.subs.resize(n, None);
        if !d.caps.is_empty() {
            d.caps.resize(n, crate::lines::LineCap::Round);
        }
        let Drawing { prims, owners, parts, pens, subs, caps, stages, drawers, .. } = d;
        let counts = counts.as_slice();
        rayon::scope(|s| {
            s.spawn(move |_| spread(owners, counts));
            s.spawn(move |_| spread(parts, counts));
            s.spawn(move |_| spread(pens, counts));
            s.spawn(move |_| {
                spread(subs, counts);
                spread(caps, counts);
                spread(stages, counts);
                spread(drawers, counts);
            });
            let mut moved = moved.into_iter().peekable();
            for (i, prim) in (first..).zip(prims.split_off(first)) {
                match moved.next_if(|(at, _)| *at == i) {
                    Some((_, left)) => prims.extend(left),
                    None => prims.push(prim),
                }
            }
        });
        unown(&mut d.owners);
        touched
    }

    /// The roofs that may be over points `pts`, which `id` draws.
    fn near(&self, id: Id, h: &Height, pts: &[P2]) -> Vec<&Top> {
        let Some(b) = bounds(pts) else { return Vec::new() };
        self.tops.iter().filter(|t| t.id != id && h.joins() != Some(t.id)).filter(|t| meets(t.bounds, b)).collect()
    }
}

/// What is seen of `prim`, which reaches as high as `h`, past those `near` finds near points of it that are `over` it or more, and
/// whether they hide any of it. `behind` takes the hidden stretches of a line.
pub(super) fn seen<'t>(
    prim: Prim,
    h: &Height,
    view: &View,
    near: &dyn Fn(&[P2]) -> Vec<&'t Top>,
    over: f64,
    behind: &mut Behind,
) -> (Vec<Prim>, bool) {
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
                if let Some(dash) = behind.dash {
                    for &[t0, t1] in &hidden {
                        let (u, v) = (at(t0), at(t1));
                        if (u.0 - v.0).hypot(u.1 - v.1) > SPECK {
                            behind.lines.push(Prim::Line { pts: vec![u, v], width, color, dash: dash.clone(), closed: false });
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

    /// The least it reaches anywhere, where that is known without asking of a point.
    pub(super) fn least(&self) -> f64 {
        match self {
            Height::Flat(z) => *z,
            Height::Floor(plane) if plane.g == P2(0.0, 0.0) => plane.z,
            _ => f64::NEG_INFINITY,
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
        for (i, _) in roof.boxes.iter().enumerate().filter(|(_, b)| meets(**b, along)) {
            roof.edges_by(i, along, &mut |(p, q)| {
                let e = q - p;
                let across = d.cross(e);
                if across != 0.0 {
                    let (t, u) = ((p - a).cross(e) / across, (p - a).cross(d) / across);
                    if 0.0 < t && t < 1.0 && (-1e-9..=1.0 + 1e-9).contains(&u) {
                        cuts.push(t);
                    }
                }
            });
        }
        cuts.sort_by(f64::total_cmp);
        cuts.dedup();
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
                        // Mostly it changes at a piece's own edge, which reaches [`EDGE`] past it: looked for there first.
                        let by = 2.0 * EDGE / d.length();
                        if by < (e - s) / 2.0 {
                            if was && !under(s + by) {
                                hi = s + by;
                            } else if is && !under(e - by) {
                                lo = e - by;
                            }
                        }
                        // Far finer than a pixel, and no finer: each step asks the whole roof again.
                        while (hi - lo) * d.length() > NEAR {
                            let mid = (lo + hi) / 2.0;
                            if mid <= lo || mid >= hi {
                                break;
                            }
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

#[cfg(test)]
mod tests {
    use super::*;

    /// A ring of many sides is asked of its edges by bands, and says what going through all of them says.
    #[test]
    fn a_ring_of_many_sides_covers_by_its_bands_what_it_covers_by_all_its_edges() {
        let star: Vec<P2> = (0..200)
            .map(|i| (f64::from(i) * std::f64::consts::TAU / 200.0, if i % 2 == 0 { 1000.0 } else { 700.0 }))
            .map(|(a, r)| P2(r * a.cos(), r * a.sin()))
            .collect();
        let comb: Vec<P2> = (0..100).flat_map(|i| [P2(f64::from(i) * 20.0, 0.0), P2(f64::from(i) * 20.0 + 10.0, 1000.0)]).collect();
        for ring in [star, comb] {
            let plane = walls::Plane::flat(900.0);
            let top = Top::new(1, std::sync::Arc::new(vec![(ring.clone(), plane, plane)])).unwrap();
            let own = bounds(&ring).unwrap();
            let held: usize = top.bands(0).unwrap().edges.iter().map(Vec::len).sum();
            assert!(held <= ring.len() * 8, "{held} of {}", ring.len());
            let mut hit = 0;
            for (i, j) in (-55..=105).flat_map(|i| (-55..=55).map(move |j| (i, j))) {
                let q = P2(f64::from(i) * 20.0 + 0.3, f64::from(j) * 20.0 - 0.2);
                assert_eq!(top.at(q).is_some(), on(&ring, own, q, EDGE), "{q:?}");
                hit += usize::from(top.at(q).is_some());
            }
            assert!(hit > 1000, "{hit}");
            for q in &ring {
                assert!(top.at(*q).is_some(), "its corner {q:?}");
            }
        }
    }
}
