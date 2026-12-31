//! What else than its roofs a floor plan sees from above hides what lies under it: a counter the floor's boards, a table its
//! chairs' seats, a platform the floor it stands on, a stair's steps the floor under them. What is higher hides what is lower,
//! by how high each is and not by which is drawn first.
//!
//! What hides: components' solids under the cut plane, floors, stairs and ramps up to their break mark, and low walls, columns
//! and beams. Not what is seen through (a material or a view's override with any transparency), what is over the cut plane, what
//! the view's phase takes down, or a plant.
//!
//! What stays whatever is over it: annotation and detail lines, a family's symbolic lines, a room's colour, plumbing fixtures (a
//! sink in a counter with no hole for it), and structure and services, which a plan is drawn to show through what covers them. A
//! floor hides neither the ground, nor a stair with no opening over it, nor the plan's underlay, which is there to be seen under it.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use super::under_roofs::{self, Height, Top, meets};
use super::*;
use crate::component_geometry::Key as ShapeKey;
use crate::component_geometry::index::Candidate;
use crate::derived::RoofPrism;
use crate::walls::Plane;

/// How far over what it hides something has to be, mm: two tops at one height hide nothing of each other.
const LIFT: f64 = 0.5;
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
    tops: Vec<Top>,
    grid: BoxGrid<'static>,
}

/// Whether what pass `stage` drew, `tall` where it says how high it is, may lie under something.
pub(super) fn hideable(stage: u16, tall: Option<f64>) -> bool {
    match stage {
        // A component's symbols and the ground's edges don't say: they show.
        stage::GROUND | stage::COMPONENT => tall.is_some(),
        stage::FLOOR_SOLID | stage::FLOOR | stage::SEEN | stage::SLANT | stage::CURTAIN_SEEN | stage::PROJECTION => true,
        _ => false,
    }
}

/// The box in plan, mm, of all in `d` that may lie under something; none of nothing.
pub(super) fn reach(d: &mut Drawing) -> Option<(P2, P2)> {
    d.mark();
    let heights = d.heights.iter().copied().chain(std::iter::repeat(None));
    let mut all: Option<[f32; 4]> = None;
    for ((prim, stage), tall) in d.prims.iter().zip(&d.stages).zip(heights) {
        let b = pick::bounds(prim);
        if hideable(*stage, tall) && b.iter().all(|v| v.is_finite()) {
            all = Some(all.map_or(b, |a| [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])]));
        }
    }
    let [x0, y0, x1, y1] = all?;
    bounds(&[(x0, y0), (x1, y0), (x0, y1), (x1, y1)].map(|q| d.view.mm(q)))
}

impl<'a> Covers<'a> {
    /// Those of `elements` the plan `see` shows over any of `reach`.
    pub(super) fn new(
        see: &Seen<'a>,
        elements: &[(Id, &Element)],
        components: &crate::component_geometry::index::Candidates,
        shapes: &mut PlanShapes<'_>,
        reach: Option<(P2, P2)>,
    ) -> Covers<'a> {
        let tops = reach.map_or_else(Vec::new, |reach| see.tops(elements, components, shapes, reach));
        let grid = BoxGrid::owning(tops.iter().map(|t| t.bounds).collect());
        Covers { m: see.m, underlay: see.underlay, tops, grid }
    }

    pub(super) fn is_empty(&self) -> bool {
        self.tops.is_empty()
    }

    /// Whether element `id` is hidden by what is over it.
    pub(super) fn hides(&self, id: Id) -> bool {
        use crate::family::Category;
        match self.m.elements.get(id) {
            Some(Element::Component(c)) => {
                let shown = |f: &crate::family::Family| f.category == Category::Plumbing || f.routing.is_some();
                !self.m.families.get(&c.family).is_some_and(shown) && !crate::irrigation::follow::fits(self.m, c)
            }
            Some(
                Element::Floor(_)
                | Element::Wall(_)
                | Element::Roof(_)
                | Element::Stair(_)
                | Element::Ramp(_)
                | Element::Railing(_)
                | Element::Toposolid(_)
                | Element::Toposurface(_),
            ) => true,
            _ => false,
        }
    }

    /// Whether a floor hides element `id`.
    fn under_floors(&self, id: Id) -> bool {
        !self.underlay.contains(&id)
            && matches!(self.m.elements.get(id), Some(Element::Floor(_) | Element::Wall(_) | Element::Roof(_) | Element::Component(_)))
    }

    /// What is seen of `prim`, drawn for `id`, which is `h` high, and whether any of it is hidden. `dot`: a mark of a pattern.
    pub(super) fn seen(&self, prim: Prim, id: Id, h: &Height, dot: bool, view: &View) -> (Vec<Prim>, bool) {
        let floors = self.under_floors(id);
        let near = |pts: &[P2]| -> Vec<&Top> {
            let Some(b) = bounds(pts) else { return Vec::new() };
            let found = self.grid.near_box(&b).into_iter().filter_map(|i| self.tops.get(i));
            found.filter(|t| t.id != id && (floors || !matches!(self.m.elements.get(t.id), Some(Element::Floor(_))))).collect()
        };
        match prim {
            Prim::Fill { rings, color } if !dot => {
                let mm: Vec<Vec<P2>> = rings.iter().map(|r| r.iter().map(|p| view.mm(*p)).collect()).collect();
                if mm.iter().map(|r| geom::area(r).abs()).sum::<f64>() < CUT_OUT {
                    return under_roofs::seen(Prim::Fill { rings, color }, h, view, &near, LIFT);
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
            prim => under_roofs::seen(prim, h, view, &near, LIFT),
        }
    }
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

/// What each shape's solids cover, a list of rings for each of its pieces, in its family's axes.
type Outlines = BTreeMap<Arc<ShapeKey>, Arc<Vec<Vec<Vec<P2>>>>>;

impl Seen<'_> {
    fn tops(
        &self,
        elements: &[(Id, &Element)],
        components: &crate::component_geometry::index::Candidates,
        shapes: &mut PlanShapes<'_>,
        reach: (P2, P2),
    ) -> Vec<Top> {
        let (m, range) = (self.m, self.range);
        let phase = crate::graphics::phase_at(m, self.graphics);
        let stands = |e: &Element| {
            use crate::phasing::Status;
            !matches!(crate::phasing::status(m, e, phase), Some(Status::Demolished | Status::Temporary))
        };
        let near = |id: Id, e: &Element| {
            matches!(e, Element::Component(_))
                || plan_box(m, id, e).is_none_or(|b| meets((P2(b[0], b[1]), P2(b[2], b[3])), (reach.0, reach.1)))
        };
        let shown: Vec<(Id, &Element)> = elements
            .iter()
            .copied()
            .filter(|(id, e)| self.look.shows(*id) && self.look.transparency(*id) == 0 && near(*id, e) && stands(e))
            .collect();
        let mut out = Vec::new();
        let mut put = |id: Id, pieces: Vec<RoofPrism>| {
            out.extend(Top::new(id, Arc::new(pieces)).filter(|t| meets(t.bounds, reach)));
        };
        let mut made = Outlines::new();
        for &(id, e) in &shown {
            match e {
                Element::Component(c) => {
                    if let Some(candidate) = components.get(&id) {
                        put(id, self.component(e, c, candidate, shapes, &mut made));
                    }
                }
                Element::Floor(f) => put(id, self.floor(id, f)),
                Element::Stair(st) => put(id, self.stair(st)),
                Element::Ramp(r) if r.level == self.level => put(id, self.flights(&stairs::ramp(m, r), 0.0)),
                _ => {}
            }
        }
        let low: Vec<(Id, &Element)> = shown.into_iter().filter(|(_, e)| self.low(e)).collect();
        for (id, ring, top) in seen_below(m, &low, self.level, range, self.look, self.index, true) {
            // One that slopes hides what is under its lower end.
            let fall = m.elements.get(id).and_then(|e| m.run_geom(e)).map_or(0.0, |g| (g.a[2] - g.b[2]).abs());
            put(id, vec![prism(ring, Plane::flat(top - fall))]);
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
                None => e.column().is_some() || e.run().is_some(),
            },
        }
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

    /// The solids of component `c`, element `e`, that stand under the cut plane and are drawn, or, where the plan draws only symbols of it, all
    /// that do. `made`: what each shape's solids cover, in its family's axes, worked out once.
    fn component(
        &self,
        e: &Element,
        c: &crate::model::Component,
        candidate: &Candidate,
        shapes: &mut PlanShapes<'_>,
        made: &mut Outlines,
    ) -> Vec<RoofPrism> {
        let (m, range) = (self.m, self.range);
        let Some(f) = m.families.get(&c.family) else { return Vec::new() };
        let seen_through =
            f.category == crate::family::Category::Planting || crate::plants::generic::draws(f) || crate::irrigation::follow::fits(m, c);
        let single = f.routing.as_ref().is_some_and(|r| !crate::routing::display::double(r.carrier, self.detail));
        if seen_through || single || !candidate.forms {
            return Vec::new();
        }
        let by_project = !c.void_cuts.is_empty();
        let whole = by_project || !candidate.placement.upright;
        let ((bottom, top), mut pieces) = shapes.pieces(candidate, c, None, whole);
        if !(bottom < range.cut && top > range.depth) {
            return Vec::new();
        }
        let stands =
            |p: &crate::family::Piece| p.bottom < range.cut && self.opaque(&p.material) && !p.sub.is_some_and(|k| self.graphics.hides(k));
        let drawn = |p: &crate::family::Piece| plan_draws(p, self.detail, range.cut);
        if m.is_column(c) {
            let cut = shapes.column_cut(c, range.cut);
            pieces = under_column_cut(&pieces, &cut, range.cut, by_project, |p| drawn(p) && stands(p));
            return pieces.iter().flat_map(|p| flat(less_holes(vec![p.outline.clone()], &p.holes), p.top)).collect();
        }
        // Drawn by its symbols alone, it is there all the same.
        let symbols = !pieces.iter().any(|p| drawn(p) && !p.sub.is_some_and(|k| self.graphics.hides(k)))
            && m.level_of(e) == Some(self.level)
            && !m.component_marks_in(c, self.detail).is_empty();
        let kept = |p: &crate::family::Piece| stands(p) && (symbols || drawn(p));
        if whole {
            return pieces.iter().filter(|p| kept(p)).flat_map(|p| flat(covered(p, by_project), p.top)).collect();
        }
        let rings = Arc::clone(
            made.entry(Arc::clone(&candidate.key))
                .or_insert_with(|| Arc::new(shapes.local(candidate, c).1.iter().map(|p| covered(p, false)).collect())),
        );
        let place =
            |r: &Vec<P2>| -> Vec<P2> { r.iter().map(|q| candidate.placement.place([q.0, q.1, 0.0])).map(|p| P2(p[0], p[1])).collect() };
        let own = pieces.iter().zip(rings.iter()).filter(|(p, _)| kept(p));
        own.flat_map(|(p, rings)| flat(rings.iter().map(place).collect(), p.top)).collect()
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
