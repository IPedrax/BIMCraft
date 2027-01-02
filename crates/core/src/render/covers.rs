//! What else than its roofs a floor plan sees from above hides what lies under it: a counter the floor's boards, a table its
//! chairs' seats, a platform the floor it stands on, a stair's steps the floor under them. What is higher hides what is lower,
//! by how high each is and not by which is drawn first.
//!
//! What hides: components' solids under the cut plane, floors, stairs and ramps up to their break mark, and low walls, columns
//! and beams. Not what is seen through (a material or a view's override with any transparency) or drawn as its outline alone
//! (`no_fill`), what is over the cut plane, what the view's phase takes down, or a plant.
//!
//! A floor hides what stands under it but the ground, and the floors and roofs of the plan's underlay. What stays whatever else is
//! over it: annotation and detail lines, a family's symbolic lines, a room's colour, plumbing fixtures (a sink in a counter with no
//! hole for it), and structure and services, which a plan is drawn to show through furniture and low walls.

use std::collections::BTreeSet;
use std::sync::Arc;

use rayon::prelude::*;

use super::under_roofs::{self, Behind, Height, Top, meets};
use super::*;
use crate::bounds::Bounds;
use crate::component_geometry::index::Candidate;
use crate::component_geometry::shape::Built as Shape;
use crate::derived::RoofPrism;
use crate::walls::Plane;

/// How far over what it hides something has to be, mm: two tops at one height hide nothing of each other.
const LIFT: f64 = 0.5;
/// The fewest primitives or elements worth handing another core: a room's plan, or what an edit draws again, is done sooner on one.
const SHARE: usize = 1024;
/// How far off two heights worked out apart may be, mm.
const SLACK: f64 = 0.01;
/// The most things near an element that each of its primitives is asked of one by one.
const FEW_NEAR: usize = 32;
/// The least of its outline a solid's faces fill for the outline to say what it covers: an imported mesh's is the hull round it.
const FILLED: f64 = 0.98;
/// The most triangles of a solid whose own outline doesn't say what it covers that are traced for it; past them it hides nothing.
const TRACED: usize = 20_000;
/// The least fill, mm², whose covered part is cut out of it: a lesser one shows whole, or not at all.
const CUT_OUT: f64 = 10_000.0;

/// What a plan looks at, for what it sees to hide what lies under.
pub(super) struct Seen<'a> {
    pub(super) m: &'a Model,
    pub(super) level: Guid,
    pub(super) range: &'a PlanRange,
    pub(super) look: &'a Look,
    pub(super) graphics: &'a crate::graphics::Graphics,
    pub(super) detail: Detail,
    pub(super) index: Option<&'a walls::Index>,
    pub(super) shafts_not_cutting: &'a BTreeSet<Id>,
    pub(super) omitted: &'a BTreeSet<Id>,
    pub(super) underlay: &'a BTreeSet<Id>,
    /// How the view shows its stairs, where it says.
    pub(super) stairs: Option<crate::model::PlanShows>,
}

/// What of a plan hides what lies under it, but for its roofs.
pub(super) struct Covers<'a> {
    m: &'a Model,
    underlay: &'a BTreeSet<Id>,
    /// By box of `grid`: what covers, where something lies under it.
    tops: Vec<Option<Top>>,
    grid: BoxGrid<'static>,
    /// By primitive of the drawing: whether any of them may be over it.
    under: Vec<bool>,
}

/// What may hide something of a plan: a floor, and what else covers.
#[derive(Clone, Copy, Default)]
struct By {
    floors: bool,
    others: bool,
}

impl By {
    fn any(self) -> bool {
        self.floors || self.others
    }

    /// What of them may hide what pass `stage` drew, `said` where it says how high it is.
    fn of(self, stage: u16, said: bool) -> By {
        match stage {
            // The ground's edges don't say how high they are: they show.
            stage::GROUND if !said => By::default(),
            // A component's symbols don't either: they show on what it stands under, and not through the floor over it.
            stage::COMPONENT => By { others: self.others && said, ..self },
            stage::GROUND
            | stage::FLOOR_SOLID
            | stage::FLOOR
            | stage::SEEN
            | stage::SLANT
            | stage::RUN_LINE
            | stage::CURTAIN_SEEN
            | stage::PROJECTION => self,
            _ => By::default(),
        }
    }
}

/// What one element drew in a row that may lie under something: the box of it all in plan, mm, the lowest any of it is, where that
/// is known, and what hides it.
struct Low {
    id: Id,
    prims: std::ops::Range<usize>,
    bounds: (P2, P2),
    z: f64,
    by: By,
}

/// What of `d` may lie under something, in one piece for each run of primitives of one element.
struct Lows<'d> {
    d: &'d Drawing,
    runs: Vec<Low>,
}

impl<'d> Lows<'d> {
    /// `hides` says what hides an element.
    fn of(d: &'d mut Drawing, hides: impl Fn(Id) -> By + Sync) -> Lows<'d> {
        d.mark();
        let d = &*d;
        let mut runs: Vec<(Id, std::ops::Range<usize>)> = Vec::new();
        for (i, owner) in d.owners.iter().enumerate() {
            let Some(id) = *owner else { continue };
            match runs.last_mut() {
                Some((of, run)) if *of == id && run.end == i => run.end += 1,
                _ => runs.push((id, i..i + 1)),
            }
        }
        let whole = |(id, prims): (Id, std::ops::Range<usize>)| {
            let by = hides(id);
            let mut low: Option<Low> = None;
            for i in if by.any() { prims.clone() } else { 0..0 } {
                let Some((b, z, pass)) = Self::prim(d, i, by) else { continue };
                match &mut low {
                    Some(low) => {
                        low.bounds = wider(low.bounds, b);
                        low.z = low.z.min(z);
                        low.by = By { floors: low.by.floors || pass.floors, others: low.by.others || pass.others };
                    }
                    None => low = Some(Low { id, prims: prims.clone(), bounds: b, z, by: pass }),
                }
            }
            low
        };
        let runs = runs.into_par_iter().with_min_len(SHARE / 8).filter_map(whole).collect();
        Lows { d, runs }
    }

    /// The box of primitive `i`, of an element `by` hides, how high it is, where that is known, and what of `by` hides it; none of
    /// what nothing does.
    fn prim(d: &Drawing, i: usize, by: By) -> Option<((P2, P2), f64, By)> {
        let tall = d.drawn_tops.get(i).copied().flatten();
        let by = by.of(*d.stages.get(i)?, tall.is_some());
        if !by.any() {
            return None;
        }
        let [x0, y0, x1, y1] = pick::bounds(d.prims.get(i)?);
        if x0 > x1 {
            return None;
        }
        let corners = [(x0, y0), (x1, y0), (x0, y1), (x1, y1)];
        let finite = corners.iter().all(|q| q.0.is_finite() && q.1.is_finite());
        let bounds = if finite { bounds(&corners.map(|q| d.view.mm(q)))? } else { EVERYWHERE };
        Some((bounds, tall.unwrap_or(f64::NEG_INFINITY), by))
    }
}

/// The box round two.
fn wider(a: (P2, P2), b: (P2, P2)) -> (P2, P2) {
    (P2(a.0.0.min(b.0.0), a.0.1.min(b.0.1)), P2(a.1.0.max(b.1.0), a.1.1.max(b.1.1)))
}

/// A box all others meet.
const EVERYWHERE: (P2, P2) = (P2(f64::NEG_INFINITY, f64::NEG_INFINITY), P2(f64::INFINITY, f64::INFINITY));

/// What may hide something: what covers, or a component whose solids are made only once something lies under its box.
enum May<'e> {
    Top(Top),
    Component { id: Id, e: &'e Element, c: &'e crate::model::Component, candidate: &'e Candidate, bounds: (P2, P2), high: f64 },
}

impl May<'_> {
    /// Whose it is, its box in plan, the highest it reaches, and whether it is a floor.
    fn reach(&self) -> (Id, (P2, P2), f64, bool) {
        match self {
            May::Top(t) => (t.id, t.bounds, t.high, t.floor),
            May::Component { id, bounds, high, .. } => (*id, *bounds, *high, false),
        }
    }
}

impl<'a> Covers<'a> {
    /// Those of `elements` the plan `see` shows over anything `d` has drawn. A plan with nothing under anything makes none: it is
    /// asked of the boxes of what it shows first, and what covers is made only of what has something lower in its box.
    pub(super) fn new(
        see: &Seen<'a>,
        elements: &[(Id, &Element)],
        components: &crate::component_geometry::index::Candidates,
        shapes: &mut PlanShapes<'_>,
        d: &mut Drawing,
    ) -> Covers<'a> {
        use std::sync::atomic::{AtomicBool, Ordering};
        let mut covers =
            Covers { m: see.m, underlay: see.underlay, tops: Vec::new(), grid: BoxGrid::owning(Vec::new()), under: Vec::new() };
        let lows = Lows::of(d, |id| covers.hides(id));
        let Some(reach) = lows.runs.iter().map(|low| low.bounds).reduce(wider) else { return covers };
        let may = see.may(elements, components, reach);
        let reaches: Vec<(Id, (P2, P2), f64, bool)> = may.iter().map(May::reach).collect();
        let grid = BoxGrid::owning(reaches.iter().map(|r| r.1).collect());
        let over: Vec<AtomicBool> = may.iter().map(|_| AtomicBool::new(false)).collect();
        let hit = |j: usize, id: Id, z: f64, by: By| {
            reaches
                .get(j)
                .is_some_and(|(of, _, high, floor)| *of != id && *high >= z + LIFT - SLACK && if *floor { by.floors } else { by.others })
        };
        // Each element's whole first: most have nothing over them, and their primitives are not asked one by one.
        let under: Vec<Vec<usize>> = lows
            .runs
            .par_iter()
            .with_min_len(SHARE / 8)
            .filter_map(|low| {
                let mut near: Vec<usize> = Vec::new();
                grid.each_near(&low.bounds, |j| {
                    if hit(j, low.id, low.z, low.by) {
                        near.push(j);
                    }
                });
                if near.is_empty() {
                    return None;
                }
                near.sort_unstable();
                near.dedup();
                let mut under = Vec::new();
                for i in low.prims.clone() {
                    let Some((b, z, by)) = Lows::prim(lows.d, i, low.by) else { continue };
                    let mut any = false;
                    let mut ask = |j: usize| {
                        if let Some(over) = over.get(j).filter(|_| hit(j, low.id, z, by)) {
                            over.store(true, Ordering::Relaxed);
                            any = true;
                        }
                    };
                    // By all near its element, where those are few.
                    if near.len() <= FEW_NEAR {
                        near.iter().copied().filter(|j| reaches.get(*j).is_some_and(|r| meets(r.1, b))).for_each(&mut ask);
                    } else {
                        grid.each_near(&b, &mut ask);
                    }
                    if any {
                        under.push(i);
                    }
                }
                Some(under)
            })
            .collect();
        if under.iter().any(|u| !u.is_empty()) {
            covers.under = vec![false; lows.d.prims.len()];
            under.iter().flatten().for_each(|&i| covers.under.get_mut(i).into_iter().for_each(|u| *u = true));
        }
        let phase = crate::graphics::phase_at(see.m, see.graphics);
        let asked: Vec<Option<Made>> = may
            .into_iter()
            .zip(over)
            .map(|(may, over)| {
                over.into_inner().then(|| match may {
                    May::Top(t) => Made::Top(t),
                    May::Component { id, e, .. } if !see.there(id, e, phase) => Made::Pieces(id, Vec::new()),
                    May::Component { id, e, c, candidate, .. } => see.component(id, e, c, candidate, shapes),
                })
            })
            .collect();
        covers.tops = asked
            .into_par_iter()
            .with_min_len(SHARE / 8)
            .map(|made| match made? {
                Made::Top(t) => Some(t),
                Made::Pieces(id, pieces) => Top::new(id, Arc::new(pieces)),
                Made::Shape { id, e, c, candidate, shape } => Top::new(id, Arc::new(see.shape(e, c, candidate, &shape))),
            })
            .collect();
        covers.grid = grid;
        #[cfg(test)]
        MADE.with(|n| n.borrow_mut().push(covers.tops.iter().flatten().count()));
        covers
    }

    /// Whether something may be over primitive `i` of the drawing these were made of.
    pub(super) fn may_hide(&self, i: usize) -> bool {
        self.under.get(i).copied().unwrap_or(false)
    }

    pub(super) fn is_empty(&self) -> bool {
        self.tops.iter().all(Option::is_none)
    }

    /// What hides element `id` where it is over it.
    fn hides(&self, id: Id) -> By {
        use crate::family::Category;
        let Some(e) = self.m.elements.get(id) else { return By::default() };
        let others = match e {
            Element::Component(c) => {
                let shown = |f: &crate::family::Family| f.category == Category::Plumbing || f.routing.is_some();
                !self.m.families.get(&c.family).is_some_and(shown) && !crate::irrigation::follow::fits(self.m, c)
            }
            Element::Floor(_)
            | Element::Wall(_)
            | Element::Roof(_)
            | Element::Stair(_)
            | Element::Ramp(_)
            | Element::Railing(_)
            | Element::Toposolid(_)
            | Element::Toposurface(_) => true,
            _ => false,
        };
        let floors = match e {
            Element::Floor(_) | Element::Roof(_) => !self.underlay.contains(&id),
            Element::Toposolid(_) | Element::Toposurface(_) => false,
            Element::FramingMember(_) => true,
            _ => others || matches!(e, Element::Component(_)) || e.column().is_some() || e.run().is_some(),
        };
        By { floors, others }
    }

    /// What is seen of `prim`, drawn for `id`, which is `h` high, and whether any of it is hidden; the hidden stretches of a line
    /// go to `behind`. `dot`: a mark of a pattern. `said`: whether its height is its own, and not its element's.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn seen(
        &self,
        prim: Prim,
        id: Id,
        h: &Height,
        dot: bool,
        said: bool,
        view: &View,
        behind: &mut Behind,
    ) -> (Vec<Prim>, bool) {
        let mut by = self.hides(id);
        by.others &= said || !matches!(self.m.elements.get(id), Some(Element::Component(_)));
        let near = |pts: &[P2]| -> Vec<&Top> {
            let Some(b) = bounds(pts) else { return Vec::new() };
            let found = self.grid.near_box(&b).into_iter().filter_map(|i| self.tops.get(i)?.as_ref());
            let low = h.least() + LIFT - SLACK;
            found.filter(|t| t.id != id && t.high >= low && meets(t.bounds, b) && if t.floor { by.floors } else { by.others }).collect()
        };
        match prim {
            Prim::Fill { rings, color } if !dot => {
                let mm: Vec<Vec<P2>> = rings.iter().map(|r| r.iter().map(|p| view.mm(*p)).collect()).collect();
                if mm.iter().map(|r| geom::area(r).abs()).sum::<f64>() < CUT_OUT {
                    return under_roofs::seen(Prim::Fill { rings, color }, h, view, &near, LIFT, behind);
                }
                let points: Vec<P2> = mm.iter().flatten().copied().collect();
                match left_of(&mm, &over(&near(&points), h, bounds(&points))) {
                    None => (vec![Prim::Fill { rings, color }], false),
                    Some(left) if left.is_empty() => (Vec::new(), true),
                    Some(left) => {
                        let rings = left.iter().map(|r| r.iter().map(|p| view.px(*p)).collect()).collect();
                        (vec![Prim::Fill { rings, color }], true)
                    }
                }
            }
            // A material's picture, its pixels its own: clear where something is over it.
            Prim::Image { at, width, height, mut rgba, ink, angle, full } if angle == 0.0 && !rgba.is_empty() => {
                let corners = Prim::corners(at, width, height).into_iter().map(|p| view.mm(p)).collect::<Vec<_>>();
                let mut took = false;
                for ring in over(&near(&corners), h, bounds(&corners)) {
                    let px: Vec<(f32, f32)> = ring.iter().map(|p| view.px(*p)).collect();
                    took |= clear(&mut rgba, (width as usize, height as usize), at, &px);
                }
                (vec![Prim::Image { at, width, height, rgba, ink, angle, full }], took)
            }
            prim => under_roofs::seen(prim, h, view, &near, LIFT, behind),
        }
    }
}

#[cfg(test)]
thread_local! {
    static MADE: std::cell::RefCell<Vec<usize>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// How many things each plan drawn on this thread since the last asking had to work out what they cover of.
#[cfg(test)]
pub(crate) fn made() -> Vec<usize> {
    MADE.with(std::cell::RefCell::take)
}

/// The pieces of `near` over `h`, in or near box `b`: each by the middle of its corners, as a fill's edges are cut only where a
/// piece ends.
fn over<'t>(near: &[&'t Top], h: &Height, b: Option<(P2, P2)>) -> Vec<&'t [P2]> {
    let Some(b) = b else { return Vec::new() };
    let pieces = near.iter().flat_map(|t| t.pieces.iter().zip(&t.boxes));
    pieces
        .filter(|((ring, _, top), own)| {
            let mid = ring.iter().fold(P2(0.0, 0.0), |s, p| s + *p) * (1.0 / ring.len().max(1) as f64);
            meets(**own, b) && top.at(mid) >= h.at(mid) + LIFT
        })
        .map(|((ring, ..), _)| ring.as_slice())
        .collect()
}

/// What `covers` leave of the area in any of `rings`, as rings without holes; none where that is all of it.
fn left_of(rings: &[Vec<P2>], covers: &[&[P2]]) -> Option<Vec<Vec<P2>>> {
    if covers.is_empty() {
        return None;
    }
    let boxed = |r: &[P2]| bounds(r).unwrap_or((P2(f64::INFINITY, f64::INFINITY), P2(f64::NEG_INFINITY, f64::NEG_INFINITY)));
    let (of, cut): (Vec<_>, Vec<_>) = (rings.iter().map(|r| boxed(r)).collect(), covers.iter().map(|r| boxed(r)).collect());
    let inside = |r: &[P2], b: &(P2, P2), q: P2| meets(*b, (q, q)) && geom::contains(r, q);
    let filled = |q: P2| rings.iter().zip(&of).any(|(r, b)| inside(r, b, q));
    let edges: Vec<(P2, P2)> = rings.iter().map(Vec::as_slice).chain(covers.iter().copied()).flat_map(geom::ring_edges).collect();
    // Too much to put together, it shows whole.
    let area = |of: &[crate::geom::Region]| of.iter().map(crate::geom::Region::area).sum::<f64>();
    let all = crate::overlay::regions(&edges, &filled).ok()?;
    let left = crate::overlay::regions(&edges, &|q| filled(q) && !covers.iter().zip(&cut).any(|(r, b)| inside(r, b, q))).ok()?;
    (area(&all) - area(&left) > 1.0).then(|| left.iter().flat_map(|g| holed(&g.outer, &g.holes)).collect())
}

/// Clears the pixels of a picture whose top left is `at` that lie in `ring`, all in pixels; whether there are any.
fn clear(rgba: &mut [u8], (w, h): (usize, usize), at: (f32, f32), ring: &[(f32, f32)]) -> bool {
    let mut took = false;
    let mut crossings: Vec<f32> = Vec::new();
    for (row, line) in rgba.chunks_exact_mut((w * 4).max(4)).enumerate().take(h) {
        let y = at.1 + row as f32 + 0.5;
        crossings.clear();
        for (a, b) in ring.iter().zip(ring.iter().cycle().skip(1)) {
            if (a.1 <= y) != (b.1 <= y) {
                crossings.push(a.0 + (y - a.1) / (b.1 - a.1) * (b.0 - a.0) - at.0);
            }
        }
        crossings.sort_by(f32::total_cmp);
        for [from, to] in crossings.as_chunks::<2>().0 {
            let (from, to) = ((from - 0.5).ceil().max(0.0) as usize, ((to - 0.5).floor() + 1.0).max(0.0) as usize);
            for px in line.as_chunks_mut::<4>().0.iter_mut().take(to).skip(from) {
                *px = [0; 4];
                took = true;
            }
        }
    }
    took
}

/// What of a plan covers, or the shape of a component whose solids are to be put where it stands.
enum Made<'e> {
    Top(Top),
    Pieces(Id, Vec<RoofPrism>),
    Shape { id: Id, e: &'e Element, c: &'e crate::model::Component, candidate: &'e Candidate, shape: Arc<Shape> },
}

impl Seen<'_> {
    /// What of `elements` may hide what is drawn in box `reach`.
    fn may<'e>(
        &self,
        elements: &[(Id, &'e Element)],
        components: &'e crate::component_geometry::index::Candidates,
        reach: (P2, P2),
    ) -> Vec<May<'e>> {
        let (m, range) = (self.m, self.range);
        let phase = crate::graphics::phase_at(m, self.graphics);
        // A component's box, and the highest it reaches, where its solids stand in the view's range.
        let box_of = |c: &Candidate| match c.bounds {
            _ if !c.forms => None,
            Bounds::Empty => None,
            Bounds::Unknown => Some((EVERYWHERE, f64::INFINITY)),
            Bounds::Box([lo, hi]) => {
                let seen = lo[2] < range.cut + SLACK && hi[2] > range.depth - SLACK;
                seen.then_some(((P2(lo[0], lo[1]), P2(hi[0], hi[1])), hi[2]))
            }
        };
        // Asked first: after an edit, all but a few elements are nowhere near.
        let near = |id: Id, e: &Element| {
            if matches!(e, Element::Component(_)) {
                return components.get(&id).is_some_and(|c| box_of(c).is_some_and(|(b, _)| meets(b, reach)));
            }
            plan_box(m, id, e).is_none_or(|b| meets((P2(b[0], b[1]), P2(b[2], b[3])), reach))
        };
        let shown: Vec<(Id, &'e Element)> = elements
            .par_iter()
            .with_min_len(SHARE)
            .copied()
            // A component is asked the rest once something lies under it.
            .filter(|(id, e)| near(*id, e) && (matches!(e, Element::Component(_)) || self.there(*id, e, phase)))
            .collect();
        let put = |id: Id, pieces: Vec<RoofPrism>| Top::new(id, Arc::new(pieces)).filter(|t| meets(t.bounds, reach)).map(May::Top);
        let mut out: Vec<May<'e>> = shown
            .par_iter()
            .with_min_len(SHARE / 8)
            .filter_map(|&(id, e)| match e {
                Element::Component(c) => {
                    let candidate = components.get(&id)?;
                    let (bounds, high) = box_of(candidate)?;
                    Some(May::Component { id, e, c, candidate, bounds, high })
                }
                Element::Floor(f) => {
                    let mut top = Top::new(id, Arc::new(self.floor(id, f))).filter(|t| meets(t.bounds, reach))?;
                    top.floor = true;
                    Some(May::Top(top))
                }
                Element::Stair(st) => put(id, self.stair(st)),
                Element::Ramp(r) if r.level == self.level => put(id, self.flights(&stairs::ramp(m, r), 0.0)),
                _ => None,
            })
            .collect();
        let low: Vec<(Id, &Element)> = shown.into_iter().filter(|(_, e)| self.low(e)).collect();
        for (id, ring, top) in seen_below(m, &low, self.level, range, self.look, self.index, None) {
            // One that slopes hides what is under its lower end.
            let fall = m.elements.get(id).and_then(|e| m.run_geom(e)).map_or(0.0, |g| (g.a[2] - g.b[2]).abs());
            out.extend(put(id, vec![prism(ring, Plane::flat(top - fall))]));
        }
        out
    }

    /// Whether `e` is a wall, a column or a run with a body to hide what is under it, where it stands below the cut plane.
    fn low(&self, e: &Element) -> bool {
        match e {
            Element::Curb(_) | Element::IrrigationPipe(_) => false,
            Element::Wall(w) => {
                let layers = self.m.wall_layers_at(w, self.look.phase());
                layers.is_empty() || layers.iter().any(|l| self.opaque(&l.material))
            }
            // A pipe or a duct drawn as one line has no body in this plan.
            _ => match crate::routing::preference::routed(e) {
                Some((carrier, _)) => crate::routing::display::double(carrier, self.detail),
                // Nor has a beam drawn as its centre line.
                None => e.column().is_some() || e.run().is_some() && crate::runs::one_line(self.m, e, self.detail).is_none(),
            },
        }
    }

    /// Whether the view shows element `id`, opaque, and its phase, `phase` of the project's, doesn't take it down.
    fn there(&self, id: Id, e: &Element, phase: usize) -> bool {
        use crate::phasing::Status;
        let gone = || matches!(crate::phasing::status(self.m, e, phase), Some(Status::Demolished | Status::Temporary));
        self.look.shows(id) && self.opaque_in_view(id) && !gone()
    }

    /// Whether the view neither sees through element `id` nor draws it as its outline alone.
    fn opaque_in_view(&self, id: Id) -> bool {
        self.look.transparency(id) == 0 && !self.look.no_fill(id, false)
    }

    fn opaque(&self, material: &str) -> bool {
        self.m.materials.get(material).is_none_or(|x| x.transparency == 0)
    }

    /// A floor less its openings and what cuts it, under its top.
    fn floor(&self, id: Id, f: &crate::model::Floor) -> Vec<RoofPrism> {
        let (m, phase) = (self.m, self.look.phase());
        // Paving is drawn with the ground, which shows through it.
        let on_ground = f.hardscape.as_ref().is_some_and(|h| h.ground.is_some());
        let clear = m.floor_layers_at(f, phase).first().is_some_and(|l| !self.opaque(&l.material));
        if on_ground || clear {
            return Vec::new();
        }
        let cut_by = slab_holes(m, id, crate::hosting::FaceRole::Top, Some(self.omitted));
        let mut out = Vec::new();
        for (ring, bottom, top) in m.floor_prisms_at(f, phase) {
            let highest = ring.iter().map(|q| top.at(*q)).fold(f64::NEG_INFINITY, f64::max);
            let lowest = ring.iter().map(|q| top.at(*q)).fold(f64::INFINITY, f64::min);
            if highest < self.range.depth - TOL || lowest > self.range.cut {
                continue;
            }
            let rise = ring.iter().map(|q| top.at(*q) - bottom.at(*q)).fold(0.0, f64::max);
            let left = m.less_shafts_excluding(&bottom.lift(&ring), rise, Some(self.shafts_not_cutting), &f.shaft_exclusions).0;
            out.extend(less_holes(left, &cut_by).into_iter().map(|r| (r, bottom, top)));
        }
        out
    }

    /// The steps of the storey of `st` that stands on this level, up to its break mark, where the plan draws them.
    fn stair(&self, st: &Stair) -> Vec<RoofPrism> {
        use crate::model::PlanPart;
        let m = self.m;
        let storeys = stairs::storeys(m, st);
        let Some((_, l)) = storeys.iter().find(|(on, _)| *on == self.level) else { return Vec::new() };
        let kind = m.types.stair.get(&st.type_name);
        let ways = self.stairs.unwrap_or_else(|| kind.map(|t| t.plan).unwrap_or_default());
        if !ways.same.look().is_some_and(|(below, ..)| below == PlanPart::Full) {
            return Vec::new();
        }
        self.flights(l, 1.0)
    }

    /// The runs and landings of `l` under the cut plane, each run's top `risers` of its risers over its slope.
    fn flights(&self, l: &stairs::Layout, risers: f64) -> Vec<RoofPrism> {
        let cut = self.range.cut;
        let runs = l.runs.iter().filter(|r| r.length > 0.0).map(|r| {
            let g = r.u * ((r.z.1 - r.z.0) / r.length);
            let step = if r.risers > 0 { risers * (r.z.1 - r.z.0) / f64::from(r.risers) } else { 0.0 };
            let plane = Plane { z: r.z.0 - g.dot(r.start), g };
            (geom::clip(&r.ring(), |q| cut - plane.at(q)), Plane { z: plane.z + step.max(0.0), g })
        });
        let pads = l.pads.iter().filter(|p| p.z <= cut).map(|p| (p.ring.clone(), Plane::flat(p.z)));
        runs.chain(pads).filter(|(r, _)| r.len() >= 3).map(|(r, top)| prism(r, top)).collect()
    }

    /// What of component `c`, element `e`, covers, or its shape, where nothing of the project cuts it and it stands upright.
    fn component<'e>(
        &self,
        id: Id,
        e: &'e Element,
        c: &'e crate::model::Component,
        candidate: &'e Candidate,
        shapes: &mut PlanShapes<'_>,
    ) -> Made<'e> {
        let (m, range) = (self.m, self.range);
        let none = || Made::Pieces(id, Vec::new());
        let Some(f) = m.families.get(&c.family) else { return none() };
        let seen_through =
            f.category == crate::family::Category::Planting || crate::plants::generic::draws(f) || crate::irrigation::follow::fits(m, c);
        let single = f.routing.as_ref().is_some_and(|r| !crate::routing::display::double(r.carrier, self.detail));
        if seen_through || single || !candidate.forms {
            return none();
        }
        let (by_project, column) = (!c.void_cuts.is_empty(), m.is_column(c));
        let whole = by_project || !candidate.placement.upright;
        if !whole && !column {
            return Made::Shape { id, e, c, candidate, shape: shapes.shape(candidate, c) };
        }
        let ((bottom, top), pieces) = shapes.pieces(candidate, c, None, whole);
        if !(bottom < range.cut && top > range.depth) {
            return none();
        }
        if column {
            let cut = shapes.column_cut(c, range.cut);
            let pieces = under_column_cut(&pieces, &cut, range.cut, by_project, |p| self.draws(p, 0.0) && self.stands(p, 0.0));
            return Made::Pieces(id, pieces.iter().flat_map(|p| flat(less_holes(vec![p.outline.clone()], &p.holes), p.top)).collect());
        }
        let symbols = self.by_symbols(e, c, &pieces, 0.0);
        let kept = pieces.iter().filter(|p| self.stands(p, 0.0) && (symbols || self.draws(p, 0.0)));
        Made::Pieces(id, kept.flat_map(|p| flat(covered(p, by_project), p.top)).collect())
    }

    /// The solids of component `c`, element `e`, upright and of `shape`, that stand under the cut plane and are drawn, or, where the
    /// plan draws only symbols of it, all that do.
    fn shape(&self, e: &Element, c: &crate::model::Component, candidate: &Candidate, shape: &Shape) -> Vec<RoofPrism> {
        let (pieces, up) = (shape.pieces(), candidate.placement.origin[2]);
        let under = pieces.iter().any(|p| up + p.bottom < self.range.cut) && pieces.iter().any(|p| up + p.top > self.range.depth);
        if !under {
            return Vec::new();
        }
        let symbols = self.by_symbols(e, c, pieces, up);
        let place =
            |r: &Vec<P2>| -> Vec<P2> { r.iter().map(|q| candidate.placement.place([q.0, q.1, 0.0])).map(|p| P2(p[0], p[1])).collect() };
        let own = pieces.iter().zip(shape.covers(|p| covered(p, false)));
        let kept = own.filter(|(p, _)| self.stands(p, up) && (symbols || self.draws(p, up)));
        kept.flat_map(|(p, rings)| flat(rings.iter().map(place).collect(), up + p.top)).collect()
    }

    /// Whether `p`, `up` mm higher than it says, stands under the cut plane and is opaque, and the view doesn't hide it.
    fn stands(&self, p: &crate::family::Piece, up: f64) -> bool {
        up + p.bottom < self.range.cut && self.opaque(&p.material) && !p.sub.is_some_and(|k| self.graphics.hides(k))
    }

    fn draws(&self, p: &crate::family::Piece, up: f64) -> bool {
        plan_draws_up(p, up, self.detail, self.range.cut)
    }

    /// Whether the plan draws component `c` by its symbols alone: it is there all the same.
    fn by_symbols(&self, e: &Element, c: &crate::model::Component, pieces: &[crate::family::Piece], up: f64) -> bool {
        !pieces.iter().any(|p| self.draws(p, up) && !p.sub.is_some_and(|k| self.graphics.hides(k)))
            && self.m.level_of(e) == Some(self.level)
            && !self.m.component_marks_in(c, self.detail).is_empty()
    }
}

fn prism(ring: Vec<P2>, top: Plane) -> RoofPrism {
    (ring, top, top)
}

fn flat(rings: Vec<Vec<P2>>, top: f64) -> Vec<RoofPrism> {
    rings.into_iter().filter(|r| r.len() >= 3).map(|r| prism(r, Plane::flat(top))).collect()
}

/// What solid `p` covers seen from above, as rings without holes: its outline, unless its faces leave some of that open or
/// something of the project's cut it (`traced`), when what its upward faces cover is traced.
fn covered(p: &crate::family::Piece, traced: bool) -> Vec<Vec<P2>> {
    let outline = || less_holes(vec![p.outline.clone()], &p.holes);
    let up = || p.tris.iter().map(|t| t.map(|q| P2(q[0], q[1]))).filter(|r| geom::area(r) > 1e-9);
    if p.tris.is_empty() {
        return outline();
    }
    let whole = geom::area(&p.outline).abs() - p.holes.iter().map(|h| geom::area(h).abs()).sum::<f64>();
    if !traced && up().map(|r| geom::area(&r)).sum::<f64>() >= whole * FILLED {
        return outline();
    }
    if p.tris.len() > TRACED {
        return Vec::new();
    }
    let facets: Vec<(Id, Vec<P2>)> = up().map(|r| (0, r.to_vec())).collect();
    projected_rings(&facets).into_iter().flat_map(|(r, holes)| less_holes(vec![r], &holes)).collect()
}
