//! Snapping: where a point picked near the cursor lands. It snaps to what the plan has there (the
//! ends, middles and centres of what's drawn, where two lines cross, the foot of the perpendicular
//! from the last point picked), to a guide through the last point picked at an angle (from east,
//! and from the line before it), to a wall's centre line, or to the nearest 10 mm (finer zoomed in: [`step`]). The ruler's
//! numbers and graduations are here too, so every front end reads them alike.

use std::collections::BTreeSet;

use bimcraft_i18n::ui_msg;

use crate::curves::Curve;
use crate::geom::{self, P2, micron};
use crate::graphics::Look;
use crate::model::{Ceiling, Element, Face, Floor, Id, Model, TOL};
use crate::walls::{self, Axis};

/// How far off a guide, degrees, a direction may be and still snap to it (less where guides lie
/// closer together than that).
const TOLERANCE: f64 = 4.0;
/// Points with nothing to snap to round to this, mm, where it is a few pixels: [`step`].
const STEP: f64 = 10.0;
/// The steps a free point rounds to, mm, coarsest first: the first no wider than [`FINE`] of the reach, as Revit's snap
/// increments get finer as a view zooms in.
const STEPS: [f64; 4] = [STEP, 5.0, 2.0, 1.0];
/// How much of the reach (a few pixels, in mm) a free point's step may span, so it moves by no more than a pixel or two.
const FINE: f64 = 0.25;
/// The most lines near the cursor that are tried against each other.
const MAX_NEAR: usize = 64;
/// The most walls' outlines, floors' and ceilings' edges a sketch is snapped to: the nearest. A wall's outline joins it to
/// the walls it meets, which costs the walls there are.
const MAX_OUTLINES: usize = 24;
/// The most components whose plan outlines are built for one pick: the nearest. A family's outline may be as detailed as
/// the family, so a plan full of them must not build every one on every move of the pointer.
const MAX_COMPONENTS: usize = 64;
/// How far past its centre line a wall's face may lie and still be taken for the cursor's, mm: a
/// thicker wall isn't snapped to from farther than the reach plus this.
const MAX_HALF_THICKNESS: f64 = 2500.0;
/// How far over or under a plan's cut plane a scan's point may lie and still be snapped to, mm: where the plan cuts what
/// was scanned.
pub const CUT_BAND: f64 = 100.0;

/// What a point snapped to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Endpoint,
    Midpoint,
    Intersection,
    /// A centre: an arc's, a column's or a component's, and the middle of a door or a window.
    Centre,
    Perpendicular,
    /// A circle's or an ellipse's (or an arc's) point due east, north, west or south of its centre, along its axes.
    Quadrant,
    /// Where a line from the last point picked touches a circle or an arc.
    Tangent,
    /// The nearest point of a wall's centre line, or of a line.
    Nearest,
    /// A point of a scan where the plan's cut plane cuts it.
    Point,
    /// Where an annotation is placed: a note, a dimension, a tag, a spot elevation, a section or elevation mark, a detail
    /// group or a repeating detail.
    Anchor,
    /// A component's connector of a pipe, a duct, a cable tray or a conduit: where a run drawn from it continues it.
    Connector,
    /// A point on an angle guide.
    Angle,
    /// Nothing to snap to: the nearest 10 mm.
    Free,
}

impl Kind {
    /// What it's called, in English.
    pub fn name(self) -> &'static str {
        match self {
            Kind::Endpoint => ui_msg!("Endpoint"),
            Kind::Midpoint => ui_msg!("Midpoint"),
            Kind::Intersection => ui_msg!("Intersection"),
            Kind::Centre => "Centre",
            Kind::Perpendicular => ui_msg!("Perpendicular"),
            Kind::Quadrant => ui_msg!("Quadrant"),
            Kind::Tangent => ui_msg!("Tangent"),
            Kind::Nearest => ui_msg!("Nearest"),
            Kind::Point => "Point Cloud",
            Kind::Anchor => ui_msg!("Annotation Anchor"),
            Kind::Connector => ui_msg!("Connector"),
            Kind::Angle => ui_msg!("Angle"),
            Kind::Free => "",
        }
    }
}

/// The snaps in force.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Snaps {
    pub endpoint: bool,
    pub midpoint: bool,
    pub intersection: bool,
    pub centre: bool,
    pub perpendicular: bool,
    pub quadrant: bool,
    pub tangent: bool,
    pub nearest: bool,
    /// The points of a scan where the plan's cut plane cuts it.
    pub cloud: bool,
    /// Where annotations are placed: notes, dimensions, tags, spot elevations, section and elevation marks, detail groups
    /// and repeating details.
    pub annotation: bool,
    /// Degrees between the angles a direction snaps to, from east and from the line before it,
    /// from 1 to 180; anything else for none.
    pub angle: f64,
    /// Whether temporary alignment guides (smart snapping) are active.
    pub alignment_guides: bool,
    /// Alignment snap tolerance in screen pixels (default 8.0 px).
    pub alignment_tolerance: f32,
    /// A stair snaps only at its location line's corners (its start, each corner of its path, its end), not at its risers,
    /// sides and landings' edges: what the Stair tool asks while a stair is drafted, so it stays quick in a big project.
    pub stair_corners: bool,
    /// Whether structural grids near the cursor lend guides: on, and the grid is a reference only within reach.
    pub guides_from_grids: bool,
    /// Whether resting the pointer on a point or an edge marks it as a temporary snap reference.
    pub mark_on_hover: bool,
    /// Whether the guides are found across the whole model rather than in the drawing's own context: off, the
    /// context is the chain, the wall it started on, the grids near the cursor and the marked references.
    pub guides_from_whole_model: bool,
    /// The wall face `Tab` chose under the pointer: while the pointer stays on that wall, a pick snaps to that face, whatever
    /// line is nearest. None takes the nearest of the wall's three lines.
    pub preferred_face: Option<(Id, Face)>,
    /// Whether a free point rounds to the step ([`step`]); off (Snaps Off), it lands where it is picked, to a micron.
    pub round: bool,
    /// A pipe, a duct, a cable tray, a conduit and their fittings snap only at their centre: a run's ends, its middle and its
    /// centre line, a fitting's joint and its connectors, never their sides. What a tool that draws one of them asks, so the
    /// next goes on along the middle of the last ([`crate::routing::draw`]).
    pub run_centres: bool,
}

impl Snaps {
    /// No snap at all, and no angle steps.
    pub fn none() -> Snaps {
        Snaps {
            endpoint: false,
            midpoint: false,
            intersection: false,
            centre: false,
            perpendicular: false,
            quadrant: false,
            tangent: false,
            nearest: false,
            cloud: false,
            annotation: false,
            angle: 0.0,
            alignment_guides: false,
            alignment_tolerance: 8.0,
            stair_corners: false,
            guides_from_grids: false,
            mark_on_hover: false,
            guides_from_whole_model: false,
            preferred_face: None,
            round: true,
            run_centres: false,
        }
    }

    /// Snaps Off (SO): no snap, no angle steps, and a free point left where it is picked.
    pub fn off() -> Snaps {
        Snaps { round: false, ..Snaps::none() }
    }

    /// Just `kind` snapped to (a kind with no switch of its own is none), and no angle steps: what
    /// Revit's snap shortcuts give the next point.
    pub fn only(kind: Kind) -> Snaps {
        let none = Snaps::none();
        match kind {
            Kind::Endpoint | Kind::Connector => Snaps { endpoint: true, ..none },
            Kind::Midpoint => Snaps { midpoint: true, ..none },
            Kind::Intersection => Snaps { intersection: true, ..none },
            Kind::Centre => Snaps { centre: true, ..none },
            Kind::Perpendicular => Snaps { perpendicular: true, ..none },
            Kind::Quadrant => Snaps { quadrant: true, ..none },
            Kind::Tangent => Snaps { tangent: true, ..none },
            Kind::Nearest => Snaps { nearest: true, ..none },
            Kind::Point => Snaps { cloud: true, ..none },
            Kind::Anchor => Snaps { annotation: true, ..none },
            Kind::Angle | Kind::Free => none,
        }
    }
}

impl Default for Snaps {
    fn default() -> Snaps {
        Snaps {
            endpoint: true,
            midpoint: true,
            intersection: true,
            centre: true,
            perpendicular: true,
            quadrant: true,
            tangent: true,
            nearest: true,
            cloud: true,
            annotation: true,
            angle: 15.0,
            alignment_guides: true,
            alignment_tolerance: 8.0,
            stair_corners: false,
            guides_from_grids: true,
            mark_on_hover: true,
            guides_from_whole_model: false,
            preferred_face: None,
            round: true,
            run_centres: false,
        }
    }
}

/// How far from the cursor a snap reaches, mm: to a point, and to a line.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Reach {
    pub point: f64,
    pub line: f64,
}

/// A line through a point, at an angle, that a pick snapped to.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Guide {
    pub from: P2,
    /// Degrees from east, counter-clockwise, in [0, 360).
    pub angle: f64,
    /// With a line before the last point, the angle between that line and this one, degrees.
    pub corner: Option<f64>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Found {
    pub at: P2,
    pub kind: Kind,
    pub guide: Option<Guide>,
    /// The element it came from, by the id Select by ID finds it by: none for a sketch's own lines, the points picked so far,
    /// a scan, a guide's angle or nothing.
    pub source: Option<Id>,
    /// Which line of a wall it landed on — its exterior face, its centre line or its interior face — when the snap is to a
    /// wall's own line. None for every other snap, and for an arc, whose faces are arcs and not references.
    pub face: Option<Face>,
}

/// `a` degrees turned into [0, 360).
fn norm(a: f64) -> f64 {
    let a = a.rem_euclid(360.0);
    if a >= 360.0 { 0.0 } else { a }
}

/// The direction of `d`, degrees from east, counter-clockwise, in [0, 360).
fn bearing(d: P2) -> f64 {
    if d.0 == 0.0 && d.1 == 0.0 { 0.0 } else { norm(d.1.atan2(d.0).to_degrees()) }
}

/// The step a free point rounds to with `reach`, mm: 10 where that is a few pixels, and 5, 2 or 1 zoomed in, whichever is
/// the coarsest no wider than [`FINE`] of the reach. A reach that says nothing of the zoom keeps 10.
pub fn step(reach: Reach) -> f64 {
    if !(reach.point.is_finite() && reach.point > 0.0) {
        return STEP;
    }
    STEPS.into_iter().find(|s| *s <= FINE * reach.point).unwrap_or(1.0)
}

/// `p` rounded to `step`, or with `o.round` off (Snaps Off) only to a micron.
fn round(p: P2, step: f64, o: &Snaps) -> P2 {
    if o.round { P2((p.0 / step).round() * step, (p.1 / step).round() * step) } else { micron(p) }
}

/// `x` mm along a line rounded to `step` as [`round`] rounds a point.
fn round_along(x: f64, step: f64, o: &Snaps) -> f64 {
    if o.round { (x / step).round() * step } else { x }
}

/// What the plan of a level has to snap to.
/// Each point, line and curve holds the element it comes from, none for a sketch's own lines.
struct Scene<'a> {
    points: Vec<(P2, Kind, Option<Id>)>,
    /// Straight lines: walls' centre lines, and grids.
    lines: Vec<(P2, P2, Option<Id>)>,
    /// The walls, with the exterior face's distance from the location line, their thickness and their ids.
    walls: Vec<(Axis, f64, f64, Id)>,
    /// The detail lines near, of any shape.
    curves: Vec<(Curve, Option<Id>)>,
    /// Their chords near, each with its line's place in `curves`: crossed with other lines, never with their own.
    chords: Vec<(P2, P2, usize)>,
    /// Where a scan's points can be had: the model, the plan asked for and what its view shows.
    cloud: Option<(&'a Model, Id, &'a Look)>,
}

/// Where a view cuts what a snap finds in it: the view, whether it is a plan, the level it is of and the one above (a
/// roof's), and its cut plane. Found once for a snap, and once for all the elements of a [`Far`].
#[derive(Clone, Copy)]
struct Cut {
    view: Id,
    plan: bool,
    level: crate::ids::Guid,
    above: Option<crate::ids::Guid>,
    cut: f64,
}

impl Cut {
    fn of(m: &Model, view: Id) -> Cut {
        // A plan is cut where its view range says, which a plan view of its own may say otherwise than its level does.
        let level = m.guid(m.plan_level(view).unwrap_or(view));
        Cut { view, plan: m.plan_level(view).is_some(), level, above: m.level_above(level), cut: m.shown_range(view).cut }
    }
}

impl<'a> Scene<'a> {
    fn segment(&mut self, a: P2, b: P2, of: Option<Id>) {
        self.points.extend([(a, Kind::Endpoint, of), (b, Kind::Endpoint, of), ((a + b) * 0.5, Kind::Midpoint, of)]);
        self.lines.push((a, b, of));
    }

    fn polyline(&mut self, points: &[P2], closed: bool, of: Option<Id>) {
        for w in points.windows(2) {
            self.segment(w[0], w[1], of);
        }
        if closed && let (Some(a), Some(b)) = (points.last(), points.first()) {
            self.segment(*a, *b, of);
        }
    }

    /// A closed ring as the plan draws it: its corners, edge midpoints and edges, and each edge as a curve too, so
    /// `Nearest` finds it in a plan as it finds a sketch's or a detail line's own line.
    fn ring(&mut self, points: &[P2], of: Option<Id>) {
        self.polyline(points, true, of);
        for w in points.windows(2) {
            self.curves.push((Curve::line(w[0], w[1]), of));
        }
        if let (Some(a), Some(b)) = (points.last(), points.first()) {
            self.curves.push((Curve::line(*a, *b), of));
        }
    }

    /// One real curve supplies its own points and chords, retaining the curve identity for crossings and tangents.
    fn curve(&mut self, curve: &Curve, p: P2, window: f64, of: Option<Id>) {
        let pts = curve.points();
        let (lo, hi) = pts.iter().fold((P2(f64::INFINITY, f64::INFINITY), P2(f64::NEG_INFINITY, f64::NEG_INFINITY)), |(lo, hi), q| {
            (P2(lo.0.min(q.0), lo.1.min(q.1)), P2(hi.0.max(q.0), hi.1.max(q.1)))
        });
        if p.0 < lo.0 - window || p.0 > hi.0 + window || p.1 < lo.1 - window || p.1 > hi.1 + window {
            return;
        }
        if !curve.is_closed() {
            self.points.extend([(curve.start(), Kind::Endpoint, of), (curve.end(), Kind::Endpoint, of)]);
        }
        self.points.extend(curve.vertices().into_iter().filter(|_| curve.is_poly()).map(|q| (q, Kind::Endpoint, of)));
        // A polyline's middles are its segments' own; another curve's is half way along it.
        if curve.is_poly() {
            self.points.extend(curve.segments().iter().map(|seg| (seg.at(seg.length() / 2.0, 0.0), Kind::Midpoint, of)));
        } else {
            self.points.push((curve.middle(), Kind::Midpoint, of));
        }
        self.points.extend(rounds(curve).into_iter().map(|(q, k)| (q, k, of)));
        let n = self.curves.len();
        self.chords.extend(pts.windows(2).filter(|w| geom::dist_to_segment(p, w[0], w[1]) <= window).map(|w| (w[0], w[1], n)));
        self.curves.push((curve.clone(), of));
    }

    /// What `level`'s plan has within `window` mm of `p`, but for what `look` hides: a cheap look at
    /// each element's extent first, so a plan of thousands of walls costs a few microseconds a wall.
    #[allow(clippy::too_many_arguments)]
    fn of(
        m: &'a Model,
        level: Id,
        p: P2,
        window: f64,
        look: &'a Look,
        skip: Option<Id>,
        avoid: &BTreeSet<Id>,
        stair_corners: bool,
    ) -> Scene<'a> {
        let near = candidates(m, level, p, window, stair_corners);
        let at = Cut::of(m, level);
        let s = Scene::of_among(
            m,
            &at,
            p,
            window,
            look,
            skip,
            avoid,
            stair_corners,
            near.iter().filter_map(|id| Some((id, m.elements.get(*id)?))),
        );
        // Its twin, which tests hold it to: every element of the model, each asked the same. What lies farther than `window`
        // from `p` is never snapped to (every pick below is within its reach, and the reach within the window), and the lookup
        // leaves out an element all of whose points and lines do: within the window, the two are the same.
        #[cfg(test)]
        {
            let every = Scene::of_among(m, &at, p, window, look, skip, avoid, stair_corners, m.elements.iter());
            assert!(
                s.within(p, window) == every.within(p, window),
                "what a snap at {p:?} finds among the lookup's candidates isn't what it finds among every element"
            );
        }
        s
    }

    /// What it holds within `window` of `p`, for its twin: the points and lines there, and every wall and curve (which the
    /// scene takes only near), the chords by their curve's element.
    #[cfg(test)]
    #[allow(clippy::type_complexity)]
    fn within(
        &self,
        p: P2,
        window: f64,
    ) -> (
        Vec<(P2, Kind, Option<Id>)>,
        Vec<(P2, P2, Option<Id>)>,
        Vec<(Axis, f64, f64, Id)>,
        Vec<(Curve, Option<Id>)>,
        Vec<(P2, P2, Option<Id>)>,
    ) {
        let of = |k: usize| self.curves.get(k).and_then(|(_, of)| *of);
        (
            self.points.iter().copied().filter(|(q, _, _)| q.dist(p) <= window).collect(),
            self.lines.iter().copied().filter(|(a, b, _)| geom::dist_to_segment(p, *a, *b) <= window).collect(),
            self.walls.clone(),
            self.curves.clone(),
            self.chords.iter().map(|(a, b, k)| (*a, *b, of(*k))).collect(),
        )
    }

    /// The box round everything it holds, `[x0, y0, x1, y1]`; none when it holds nothing.
    fn extent(&self) -> Option<[f64; 4]> {
        let mut b = [f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY];
        let mut add = |q: P2| b = [b[0].min(q.0), b[1].min(q.1), b[2].max(q.0), b[3].max(q.1)];
        self.points.iter().for_each(|(q, _, _)| add(*q));
        self.lines.iter().for_each(|(a, c, _)| [*a, *c].into_iter().for_each(&mut add));
        self.walls.iter().for_each(|(a, _, _, _)| a.extent().into_iter().chain([a.start, a.end]).for_each(&mut add));
        self.curves.iter().for_each(|(c, _)| c.points().into_iter().for_each(&mut add));
        self.chords.iter().for_each(|(a, c, _)| [*a, *c].into_iter().for_each(&mut add));
        (b[0] <= b[2] && b[1] <= b[3]).then_some(b)
    }

    /// [`Scene::of`] among `elements`, in order of id.
    #[allow(clippy::too_many_arguments)]
    fn of_among<'e>(
        m: &'a Model,
        at: &Cut,
        p: P2,
        window: f64,
        look: &'a Look,
        skip: Option<Id>,
        avoid: &BTreeSet<Id>,
        stair_corners: bool,
        elements: impl Iterator<Item = (&'e Id, &'e Element)>,
    ) -> Scene<'a> {
        let mut s = Scene {
            points: Vec::new(),
            lines: Vec::new(),
            walls: Vec::new(),
            curves: Vec::new(),
            chords: Vec::new(),
            cloud: Some((m, at.view, look)),
        };
        let Cut { view, plan, level, above, cut } = *at;
        // Read twice: by the nearest components first, then each in order of id.
        let elements: Vec<(&'e Id, &'e Element)> = elements.collect();
        // Whether the box round `pts` lies within `window` of `p`.
        let near = |pts: &[P2]| {
            let (lo, hi) = pts.iter().fold((P2(f64::INFINITY, f64::INFINITY), P2(f64::NEG_INFINITY, f64::NEG_INFINITY)), |(lo, hi), q| {
                (P2(lo.0.min(q.0), lo.1.min(q.1)), P2(hi.0.max(q.0), hi.1.max(q.1)))
            });
            p.0 >= lo.0 - window && p.0 <= hi.0 + window && p.1 >= lo.1 - window && p.1 <= hi.1 + window
        };
        // A snap doesn't know which of a plan's two drawings it is asked in, its floor plan or its ceiling plan: the
        // annotation of both.
        let in_either = |m: &Model, e: &Element, view: Id| m.annotation_in(e, view, false) || m.annotation_in(e, view, true);
        // The nearest components' plan rings and symbols, found first so the cap takes the nearest and not the lowest ids.
        // A family is as detailed as its author made it, so its envelope decides whether its outline is worth building.
        if plan {
            let mut components = crate::component_geometry::Components::new(m);
            let plain = crate::component_geometry::PlainEnvelopes::default();
            let mut near_components: Vec<(f64, Id)> = elements
                .iter()
                .copied()
                .filter(|(id, _)| look.shows(**id) && skip != Some(**id) && !avoid.contains(*id))
                .filter_map(|(id, e)| {
                    let Element::Component(c) = e else { return None };
                    if c.level != level {
                        return None;
                    }
                    let (distance, hit) = match components.envelope(c, &plain) {
                        Some(b) => {
                            let dx = if p.0 < b[0][0] {
                                b[0][0] - p.0
                            } else if p.0 > b[1][0] {
                                p.0 - b[1][0]
                            } else {
                                0.0
                            };
                            let dy = if p.1 < b[0][1] {
                                b[0][1] - p.1
                            } else if p.1 > b[1][1] {
                                p.1 - b[1][1]
                            } else {
                                0.0
                            };
                            (dx.hypot(dy), dx.hypot(dy) <= window)
                        }
                        None => (p.dist(c.at), near(&[c.at])),
                    };
                    // Symbols moved off its point by a Symbol Offset are found near where they are drawn too.
                    let (distance, hit) = match m.symbol_origin(c) {
                        Some(o) if near(&[o]) => (distance.min(p.dist(o)), true),
                        _ => (distance, hit),
                    };
                    hit.then_some((distance, *id))
                })
                .collect();
            near_components.sort_by(|a, b| a.0.total_cmp(&b.0));
            near_components.truncate(MAX_COMPONENTS);
            for (_, id) in near_components {
                let Some(Element::Component(c)) = m.elements.get(id) else { continue };
                for ring in components.plan_rings(c) {
                    s.ring(&ring, Some(id));
                }
                for (mark, ..) in m.component_marks(c) {
                    match mark {
                        crate::family::Mark::Line { pts, .. } => {
                            for w in pts.windows(2) {
                                s.segment(w[0], w[1], Some(id));
                            }
                        }
                        crate::family::Mark::Dot { centre, .. } => s.points.push((centre, Kind::Centre, Some(id))),
                        crate::family::Mark::Label { at, .. } => s.points.push((at, Kind::Anchor, Some(id))),
                        // A region by its sketch's lines, as a drafting filled region snaps.
                        crate::family::Mark::Fill { shape, .. } => {
                            for line in &shape.lines {
                                s.curve(&line.curve, p, window, Some(id));
                            }
                        }
                    }
                }
            }
        }
        for (&id, e) in elements.iter().copied().filter(|(id, _)| look.shows(**id) && skip != Some(**id) && !avoid.contains(*id)) {
            let of = Some(id);
            let ring = |pts: &[P2]| if near(pts) { pts.iter().map(|q| (*q, Kind::Endpoint, of)).collect::<Vec<_>>() } else { Vec::new() };
            match e {
                // What a view draws of its own, in a section as in a plan.
                Element::FilledRegion(r) if in_either(m, e, view) => {
                    for line in &r.sketch {
                        s.curve(&line.curve, p, window, of);
                    }
                }
                Element::DetailLine(l) if in_either(m, e, view) => s.curve(&l.curve, p, window, of),
                // A section or an elevation snaps to the corners of a stair's steps, landings and stringers where it sees them.
                Element::Stair(st) if !plan => {
                    if let Some(v) = m.section(view) {
                        section_stair(&mut s, m, v, st, p, window, of);
                    }
                }
                // Annotation's anchors: where it is placed, and the points its leader or dimension line reaches; in a section
                // as in a plan.
                Element::Text(n) if in_either(m, e, view) => {
                    s.points.push((n.at, Kind::Anchor, of));
                    for to in n.leader_points() {
                        s.points.push((to, Kind::Anchor, of));
                    }
                }
                Element::Spot(sp) if in_either(m, e, view) => s.points.push((sp.at, Kind::Anchor, of)),
                Element::Dimension(d) if in_either(m, e, view) => {
                    s.points.push((d.at, Kind::Anchor, of));
                    // Kept with the model: finding them asks each reference's line, a wall's outline, at every move.
                    let find = || {
                        let (along, stations) = m.stations(d);
                        (along, stations.into_iter().map(|(at, _, _)| at).collect::<Vec<f64>>())
                    };
                    let anchors = m.derived.anchors(m, id, find);
                    #[cfg(test)]
                    assert_eq!(*anchors, find(), "dimension {id}'s kept anchors aren't those found again");
                    let (along, places) = &*anchors;
                    for at in places {
                        s.points.push((d.at + *along * *at, Kind::Anchor, of));
                    }
                }
                // The rest is a plan's: a section has none of it.
                _ if !plan => {}
                Element::Tag(t)
                    if in_either(m, e, view) && (t.note.is_some() || m.elements.id(t.host).is_some_and(|id| look.shows(id))) =>
                {
                    if let Some((host, head)) = m.tag_head(t) {
                        s.points.push((head, Kind::Anchor, of));
                        // Typed, its leader comes as its type says too; what it says is kept.
                        if t.leader.unwrap_or_else(|| {
                            t.type_name.is_some() && m.tag_leads(t, head - host, &m.tag_words(t, &crate::rooms::Rooms::new(m)))
                        }) {
                            s.points.push((m.tag_end(t, host), Kind::Anchor, of));
                        }
                    }
                }
                Element::DetailGroup(g) if in_either(m, e, view) => s.points.push((g.at, Kind::Anchor, of)),
                Element::RepeatingDetail(r) if in_either(m, e, view) => {
                    s.points.extend([(r.start, Kind::Anchor, of), (r.end, Kind::Anchor, of)]);
                    if let Some(places) = r.places() {
                        s.points.extend(places.into_iter().map(|(at, _)| (at, Kind::Anchor, of)).filter(|(at, _, _)| near(&[*at])));
                    }
                }
                // Their marks stand on every plan.
                Element::Section(v) | Element::Elevation(v) => {
                    s.points.extend([(v.start, Kind::Anchor, of), (v.end, Kind::Anchor, of), ((v.start + v.end) * 0.5, Kind::Anchor, of)]);
                }
                // A camera gives its eye and target, never the mark's body, lens, name or sight line.
                Element::View3D(v) => {
                    if let Some(c) = v.camera
                        && let Some(level_id) = m.elements.id(level)
                        && m.camera_level(c.eye[2]) == Some(level_id)
                    {
                        let eye = P2(c.eye[0], c.eye[1]);
                        let target = P2(c.target[0], c.target[1]);
                        s.points.push((eye, Kind::Endpoint, of));
                        if eye.dist(target) > TOL {
                            s.points.push((target, Kind::Endpoint, of));
                        }
                    }
                }
                Element::Wall(w) => {
                    let a = Axis::of(w);
                    if !near(&a.extent()) || !m.cut_by(w, view) {
                        continue;
                    }
                    s.points.extend([
                        (a.start, Kind::Endpoint, of),
                        (a.end, Kind::Endpoint, of),
                        (a.at(a.length() / 2.0, 0.0), Kind::Midpoint, of),
                    ]);
                    match a.centre() {
                        Some(c) => s.points.push((c, Kind::Centre, of)),
                        None => s.lines.push((a.start, a.end, of)),
                    }
                    s.walls.push((a, walls::faces(m, w).0, m.thickness(w), id));
                }
                Element::Grid(g) if near(&[g.start, g.end]) => {
                    s.points.extend([(g.start, Kind::Endpoint, of), (g.end, Kind::Endpoint, of)]);
                    s.lines.push((g.start, g.end, of));
                }
                // A door or a window lends the plan the two jamb lines a dimension measures to it by, each across the
                // wall, so their ends are points on the wall's two faces, and the middle of the opening is a point of its
                // own. Only where the plan draws the opening: its wall spans the cut plane, and so does its hole.
                Element::Door(o) | Element::Window(o) => {
                    let Some(w) = m.wall(o.host) else { continue };
                    let axis = Axis::of(w);
                    // Its wall's own extent first: the hole's type and the wall's heights are dearer than a far door is.
                    if !near(&axis.extent()) {
                        continue;
                    }
                    // The one answer for "the cut plane passes through this opening", which a plan's ink asks too.
                    let Some(h) = m.opening_hole(e, cut) else { continue };
                    // The hole's own place, which costs nothing, before the wall's heights against the view's range.
                    if !near(&[axis.at(h.s0, 0.0), axis.at(h.s1, 0.0)]) || !m.cut_by(w, view) {
                        continue;
                    }
                    for (r, (a, b)) in m.reference_lines(id) {
                        match r.face {
                            Face::Start | Face::End => {
                                s.points.extend([(a, Kind::Endpoint, of), (b, Kind::Endpoint, of)]);
                                s.lines.push((a, b, of));
                            }
                            // The middle of the opening, which a tag's anchor may share: a centre ranks below an anchor
                            // where the two lie as near, so a tag hovering its host keeps its own point.
                            Face::Centre => s.points.push(((a + b) * 0.5, Kind::Centre, of)),
                            _ => {}
                        }
                    }
                }
                Element::Column(c) | Element::StructuralColumn(c) | Element::Footing(c) if c.level == level => {
                    // Only the columns near the cursor are worked out: the box its type can fill, turned any way. One whose type is
                    // gone has no outline and keeps its centre, as it always had.
                    let half = m.column_size(e).map_or(0.0, |(w, d, _)| w.hypot(d) / 2.0)
                        + crate::model::MemberSide::COLUMN.iter().map(|side| m.member_max_side_thickness(e, *side)).fold(0.0, f64::max);
                    if !near(&[c.at - P2(half, half), c.at + P2(half, half)]) {
                        continue;
                    }
                    let outline = m.column_finished_outline(e, None);
                    s.points.push((c.at, Kind::Centre, of));
                    if m.column_size(e).is_some_and(|(.., round)| round) {
                        // A round one has no corners: the 24-gon's vertices due east, north, west and south of its centre.
                        s.points.extend(outline.iter().step_by(6).map(|q| (*q, Kind::Quadrant, of)));
                    } else {
                        // The corners of its outline, and the middles of its edges, which a wall can start from or run along.
                        s.points.extend(outline.iter().map(|q| (*q, Kind::Endpoint, of)));
                        s.points
                            .extend(outline.iter().zip(outline.iter().cycle().skip(1)).map(|(a, b)| ((*a + *b) * 0.5, Kind::Midpoint, of)));
                    }
                }
                Element::Curb(crate::model::Run { curb: Some(_), level: on, .. }) if *on == level => {
                    // Every point it bends at, the middles of its stretches and its outline's corners.
                    let Some(b) = crate::site::curb::Swept::of(m, e) else { continue };
                    for (a, z) in b.lines().into_iter().filter(|(a, z)| near(&[*a, *z])) {
                        s.points.extend([(a, Kind::Endpoint, of), (z, Kind::Endpoint, of), ((a + z) * 0.5, Kind::Midpoint, of)]);
                        s.lines.push((a, z, of));
                    }
                    s.points.extend(b.rings().into_iter().flatten().filter(|q| near(&[*q])).map(|q| (q, Kind::Endpoint, of)));
                }
                crate::model::run_arm!(r)
                    if r.level == level && {
                        // Its body may reach `width` past its line: a mitred corner lies there.
                        let h = m.run_geom(e).map_or(0.0, |g| g.width / 2.0);
                        let h = P2(h, h);
                        // A bowed one's line leaves the straight one between its ends.
                        let line = if r.curve.bow.is_some() { m.member_line(e) } else { Vec::new() };
                        near(&[r.start - h, r.start + h, r.end - h, r.end + h]) || (line.len() > 2 && near(&line))
                    } =>
                {
                    let middle = m.run_middle(r);
                    s.points.extend([(r.start, Kind::Endpoint, of), (r.end, Kind::Endpoint, of), (middle, Kind::Midpoint, of)]);
                    // The corners of its outline as the plan fills it: mitred where it joins, so a click near a
                    // mitre lands on the corner that is there, not in the air where the rectangle was. The axis
                    // keeps its line, which is what a run is picked and turned by.
                    if matches!(e, Element::Beam(_)) && m.member_clad(e, None) {
                        s.points.extend(m.beam_finished_footprint(e, None).into_iter().map(|q| (q, Kind::Endpoint, of)));
                    } else {
                        s.points.extend(crate::runs::outline(m, id).into_iter().map(|q| (q, Kind::Endpoint, of)));
                    }
                    if r.curve.bow.is_some_and(|b| !b.upright) {
                        let line = m.member_line(e);
                        s.lines.extend(line.iter().zip(line.iter().skip(1)).map(|(a, b)| (*a, *b, of)));
                    } else {
                        s.lines.push((r.start, r.end, of));
                    }
                }
                // Its outline and symbols were added above, among the nearest; its insertion point always.
                Element::Component(c) if c.level == level => {
                    s.points.push((c.at, Kind::Centre, of));
                    // Its connectors of a carrier, where a run drawn from one continues it.
                    s.points.extend(
                        m.component_connectors(c)
                            .into_iter()
                            .filter(|(v, ..)| v.kind.carrier().is_some())
                            .filter_map(|(_, at, _)| at)
                            .map(|at| (P2(at[0], at[1]), Kind::Connector, of)),
                    );
                }
                Element::Floor(f) if f.level == level => {
                    s.points.extend(ring(&f.boundary));
                    f.openings.iter().for_each(|o| s.points.extend(ring(o)));
                    // Its shape's points, and its split lines to run along.
                    s.points.extend(f.shape.points.iter().map(|x| (x.at, Kind::Endpoint, of)));
                    s.lines.extend(f.shape.lines.iter().map(|l| (l.a, l.b, of)));
                }
                Element::Ceiling(c) if c.level == level && m.ceiling_standing_at(c, look.phase()) => {
                    s.points.extend(ring(&c.boundary));
                    c.openings.iter().for_each(|o| s.points.extend(ring(o)));
                }
                // The ground: its outline's and its holes' corners, its shape's points (a survey's), and its split lines
                // to run along, as a floor's.
                Element::Toposolid(t) if t.level == level => {
                    s.points.extend(ring(&t.boundary));
                    t.openings.iter().for_each(|o| s.points.extend(ring(o)));
                    s.points.extend(t.shape.points.iter().filter(|x| near(&[x.at])).map(|x| (x.at, Kind::Endpoint, of)));
                    s.lines.extend(t.shape.lines.iter().map(|l| (l.a, l.b, of)));
                }
                Element::Roof(r) if r.level == level || Some(r.level) == above => {
                    s.points.extend(ring(&r.boundary));
                    r.courtyards.iter().chain(r.holes()).for_each(|o| s.points.extend(ring(o)));
                    // A flat one's shape points, and its split lines to run along, as a floor's.
                    s.points.extend(r.shape.points.iter().map(|x| (x.at, Kind::Endpoint, of)));
                    s.lines.extend(r.shape.lines.iter().map(|l| (l.a, l.b, of)));
                }
                Element::Shaft(sh) if sh.level == level => s.points.extend(ring(&sh.boundary)),
                Element::Mass(ms) if m.mass_cut_by(ms, cut) => s.points.extend(ring(&m.mass_outline(ms, cut))),
                // Its sides, ends, risers and landings' edges, as a dimension finds them: their ends and middles, and the lines.
                // Drafting a stair: only the corners of each one's location line.
                Element::Stair(st) if st.level == level && stair_corners => s.points.extend(ring(&crate::stairs::line_corners(m, st))),
                Element::Stair(st) if st.level == level => {
                    let edges = crate::stairs::reference_edges(m, st);
                    if !near(&edges.iter().flat_map(|(a, b)| [*a, *b]).chain([st.start]).collect::<Vec<_>>()) {
                        continue;
                    }
                    s.points.push((st.start, Kind::Endpoint, of));
                    for (a, b) in edges {
                        s.segment(a, b, of);
                    }
                }
                Element::Ramp(r) if r.level == level && near(&[r.start]) => s.points.push((r.start, Kind::Endpoint, of)),
                Element::Railing(r) if r.level == level => s.points.extend(ring(&r.path)),
                Element::PropertyLine(pl) if pl.level == level => s.polyline(&pl.points, true, of),
                Element::PlantingArea(a) if a.level == level => s.polyline(&a.boundary, true, of),
                Element::Hedge(h) if h.level == level => s.polyline(&h.line, false, of),
                Element::Creeper(x) if x.level == level => x.plan(m).iter().for_each(|r| s.polyline(r, true, of)),
                // A scope box's corners, its edges' middles and its edges, in every plan it may be drawn in.
                Element::ScopeBox(b) if near(&b.outline) => s.ring(&b.outline, of),
                Element::CadImport(ci) if ci.level == level => cad_scene(&mut s, m, ci, p, window, look, id),
                Element::Image(im) if im.snaps && im.level == Some(level) && im.view.is_none_or(|v| v == m.guid(view)) => {
                    pdf_scene(&mut s, m, im, p, window, id)
                }
                _ => {}
            }
        }
        s
    }
}

/// The elements [`Scene::of`] may find within `window` of `p` in `view`, from the model's lookup rather than every element,
/// by id: every one it finds, and others. What a view draws of its own points at the view (or, a plan of a level, at the
/// level), as do a level's own kinds; walls come from the tiles near, with their doors and windows; components from the
/// level's tiles near; columns, ceilings and the kinds a plan finds among all of them (grids, floors, roofs, stairs, views,
/// imports…) whole.
fn candidates(m: &Model, view: Id, p: P2, window: f64, stair_corners: bool) -> BTreeSet<Id> {
    let lookup = m.lookup();
    let level = m.guid(m.plan_level(view).unwrap_or(view));
    let b = [p.0 - window, p.1 - window, p.0 + window, p.1 + window];
    // The rest of the view's candidates by their boxes, kept with the model: a storey of a tower is ten thousand of them,
    // gathered and asked at every move of the pointer.
    let far = m.derived.snap_far(
        m,
        (view, stair_corners),
        || Far::of(m, view, stair_corners),
        |was, ids| was.updated(m, view, stair_corners, ids),
    );
    let mut out: BTreeSet<Id> = far.near(b);
    // A wall shows where it spans the plan's cut ([`Model::cut_by`]): those at its height, a millimetre either side.
    let cut = m.plan_range(view).cut;
    for wall in lookup.walls_near_at(&[(b, cut - 1.0, cut + 1.0)], 1.0) {
        out.insert(wall);
        let g = m.guid(wall);
        out.extend(lookup.referrers(&g).filter(|id| matches!(m.elements.get(*id), Some(Element::Door(_) | Element::Window(_)))));
    }
    // A component's point within `window` of `p` each way is within `window` times the root of two.
    out.extend(lookup.components_near(level, p, window * std::f64::consts::SQRT_2 + 1.0));
    out
}

/// What a view's snap looks for that isn't in the lookup's tiles of walls and components: what the view or its level
/// draws of its own, the level's tags, the kinds a plan finds among all of them, by id.
fn untiled(m: &Model, view: Id) -> BTreeSet<Id> {
    let lookup = m.lookup();
    let key = m.guid(view);
    let level = m.guid(m.plan_level(view).unwrap_or(view));
    let mut out: BTreeSet<Id> = lookup.other().collect();
    out.extend(lookup.referrers(&key));
    if let Some(Element::PlanView(crate::model::PlanView { parent: Some(parent), .. })) = m.elements.get(view) {
        out.extend(lookup.referrers(parent));
    }
    out.extend(lookup.referrers(&level));
    out.extend(crate::render::tags_of_level(m, &lookup, level));
    for kind in ["column", "structuralcolumn", "ceiling", "stair", "shaft", "mass", "cadimport", "image", "refplane"] {
        out.extend(lookup.rare(kind));
    }
    out
}

/// Plan cells of [`Far`], mm on a side.
const FAR_CELL: f64 = 4000.0;
/// The most cells an element's box goes in: one bigger is asked at every snap.
const FAR_CELLS: i64 = 256;

/// A view's [`untiled`] candidates by the box round all they can lend a snap ([`Scene::extent`], each asked with a window
/// that reaches everywhere): an element whose box is farther than the window from the pointer lends nothing near it. An
/// element that lends the view nothing at all is left out; an import (whose lines are found near the pointer, of many) and
/// one whose box is too big or not finite is near everywhere.
#[derive(Clone, Default)]
pub(crate) struct Far {
    /// What each of the view's untiled candidates lends.
    lent: std::collections::HashMap<Id, Lent>,
    cells: std::collections::HashMap<(i64, i64), BTreeSet<Id>>,
    wide: BTreeSet<Id>,
    /// The levels and plan views when it was made: one changed changes what every plan cuts.
    settings: BTreeSet<Id>,
}

/// What an element lends a view's snap, for [`Far`].
#[derive(Clone, Copy, Debug, PartialEq)]
enum Lent {
    Nothing,
    Everywhere,
    Within([f64; 4]),
}

/// The most elements an edit may ask [`Far`] to find again before it is made anew.
const FAR_AGAIN: usize = 20_000;

#[cfg(test)]
thread_local! {
    /// How many times a [`Far`] was brought up to date rather than made anew, on this thread.
    static FAR_UPDATED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

impl Far {
    fn of(m: &Model, view: Id, stair_corners: bool) -> Far {
        use rayon::prelude::*;
        let mut far = Far { settings: settings(m), ..Far::default() };
        let at = Cut::of(m, view);
        // Each element's box on its own, on every core.
        let ids: Vec<Id> = untiled(m, view).into_iter().collect();
        let lent: Vec<(Id, Option<Lent>)> = ids.par_iter().map(|id| (*id, lent(m, &at, stair_corners, *id))).collect();
        for (id, lent) in lent {
            if let Some(lent) = lent {
                far.place(id, lent);
            }
        }
        far
    }

    /// What element `id` lends, found and put in.
    fn put(&mut self, m: &Model, at: &Cut, stair_corners: bool, id: Id) {
        if let Some(lent) = lent(m, at, stair_corners, id) {
            self.place(id, lent);
        }
    }

    /// Element `id`, which lends `lent`, put in.
    fn place(&mut self, id: Id, lent: Lent) {
        match lent {
            Lent::Within(b) => {
                if let Some([x0, y0, x1, y1]) = cells_of(b) {
                    for x in x0..=x1 {
                        for y in y0..=y1 {
                            self.cells.entry((x, y)).or_default().insert(id);
                        }
                    }
                }
            }
            Lent::Everywhere => {
                self.wide.insert(id);
            }
            Lent::Nothing => {}
        }
        self.lent.insert(id, lent);
    }

    /// Element `id` taken out.
    fn remove(&mut self, id: Id) {
        match self.lent.remove(&id) {
            Some(Lent::Within(b)) => {
                if let Some([x0, y0, x1, y1]) = cells_of(b) {
                    for x in x0..=x1 {
                        for y in y0..=y1 {
                            if let Some(c) = self.cells.get_mut(&(x, y)) {
                                c.remove(&id);
                            }
                        }
                    }
                }
            }
            Some(Lent::Everywhere) => {
                self.wide.remove(&id);
            }
            _ => {}
        }
    }

    /// This, of the model before an edit, brought up to date for `m` by `ids`, the elements the edit touched: they, what refers
    /// to them (a door to its wall, a dimension to what it measures, a tag to its host, and so on), and what lies near where
    /// they were and are (a run mitred to one moved) are found again, and what came into or left the view's candidates. None
    /// where the edit changed a level or a plan view (what every plan cuts), or touched too much: it is made anew.
    fn updated(&self, m: &Model, view: Id, stair_corners: bool, ids: &BTreeSet<Id>) -> Option<Far> {
        let now = settings(m);
        if ids.iter().any(|id| self.settings.contains(id) || now.contains(id)) || ids.contains(&view) || ids.len() > FAR_AGAIN {
            return None;
        }
        let lookup = m.lookup();
        // What refers to what was touched, and what refers to that, in turn.
        let mut again: BTreeSet<Id> = ids.clone();
        let mut edge: Vec<Id> = ids.iter().copied().collect();
        while let Some(id) = edge.pop() {
            for r in lookup.referrers(&m.elements.guid(id).unwrap_or_default()) {
                if again.insert(r) {
                    edge.push(r);
                }
            }
            if again.len() > FAR_AGAIN {
                return None;
            }
        }
        let mut out = self.clone();
        let at = Cut::of(m, view);
        // Where they were and where they are.
        let mut fresh = Far::default();
        for id in ids {
            fresh.put(m, &at, stair_corners, *id);
        }
        let boxes = ids.iter().flat_map(|id| [self.lent.get(id), fresh.lent.get(id)]).flatten();
        for lent in boxes.copied().collect::<Vec<_>>() {
            match lent {
                Lent::Within(b) => again.extend(self.near(b)),
                Lent::Everywhere => again.extend(self.lent.keys().copied()),
                Lent::Nothing => {}
            }
        }
        // What came into the view's candidates, and what left them.
        let untiled = untiled(m, view);
        again.extend(untiled.iter().copied().filter(|id| !self.lent.contains_key(id)));
        again.extend(self.lent.keys().copied().filter(|id| !untiled.contains(id)));
        if again.len() > FAR_AGAIN {
            return None;
        }
        for id in again {
            out.remove(id);
            if untiled.contains(&id) {
                out.put(m, &at, stair_corners, id);
            }
        }
        out.settings = now;
        // Its twin, which tests hold it to: made anew.
        #[cfg(test)]
        {
            let whole = Far::of(m, view, stair_corners);
            assert_eq!(out.lent, whole.lent, "the snap's kept candidates brought up to date differ from those made anew");
            assert_eq!(out.wide, whole.wide);
            let cells = |f: &Far| {
                f.cells.iter().filter(|(_, c)| !c.is_empty()).map(|(k, c)| (*k, c.clone())).collect::<std::collections::BTreeMap<_, _>>()
            };
            assert_eq!(cells(&out), cells(&whole));
            FAR_UPDATED.with(|n| n.set(n.get() + 1));
        }
        Some(out)
    }

    /// Those whose boxes may meet `b`, `[x0, y0, x1, y1]`: every one that does, and others in the same cells.
    fn near(&self, b: [f64; 4]) -> BTreeSet<Id> {
        let mut out: BTreeSet<Id> = self.wide.clone();
        match cells_of(b) {
            Some([x0, y0, x1, y1]) => {
                for x in x0..=x1 {
                    for y in y0..=y1 {
                        out.extend(self.cells.get(&(x, y)).into_iter().flatten().copied());
                    }
                }
            }
            None => out.extend(self.cells.values().flatten().copied()),
        }
        out
    }
}

/// The levels and plan views of `m`, by id.
fn settings(m: &Model) -> BTreeSet<Id> {
    let lookup = m.lookup();
    lookup.levels().chain(lookup.rare("planview")).collect()
}

/// What element `id` lends a snap in the view `at` cuts, wherever the pointer is; none for an element that isn't there.
fn lent(m: &Model, at: &Cut, stair_corners: bool, id: Id) -> Option<Lent> {
    let e = m.elements.get(id)?;
    if matches!(e, Element::CadImport(_) | Element::Image(_)) {
        return Some(Lent::Everywhere);
    }
    let every = Look::default();
    let lends =
        Scene::of_among(m, at, P2(0.0, 0.0), f64::INFINITY, &every, None, &BTreeSet::new(), stair_corners, std::iter::once((&id, e)));
    Some(match lends.extent() {
        None => Lent::Nothing,
        Some(b) if cells_of(b).is_none() => Lent::Everywhere,
        Some(b) => Lent::Within(b),
    })
}

/// The cells of [`Far`] box `b` meets; none where it isn't finite or meets too many.
fn cells_of(b: [f64; 4]) -> Option<[i64; 4]> {
    if !b.iter().all(|v| v.is_finite() && v.abs() < 1e12) {
        return None;
    }
    let c = [b[0] / FAR_CELL, b[1] / FAR_CELL, b[2] / FAR_CELL, b[3] / FAR_CELL].map(|v| v.floor() as i64);
    ((c[2] - c[0] + 1).saturating_mul(c[3] - c[1] + 1) <= FAR_CELLS).then_some(c)
}

/// The corners of stair `st`'s parts as section or elevation `v` sees them, along its line from its start and up, within
/// `window` of `p`, and their edges: what a spot elevation or a detail line drawn over a stair snaps to.
fn section_stair(s: &mut Scene, m: &Model, v: &crate::model::Section, st: &crate::model::Stair, p: P2, window: f64, of: Option<Id>) {
    let Some(solids) = crate::stairs::solids(m, st) else { return };
    let u = (v.end - v.start).unit();
    let look = v.looking();
    let seen = |q: P2| {
        let depth = (q - v.start).dot(look);
        depth >= -TOL && depth <= v.depth.map_or(f64::INFINITY, |d| d + TOL)
    };
    let to_view = |q: P2, z: f64| P2((q - v.start).dot(u), z);
    let near = |a: P2, b: P2| geom::dist_to_segment(p, a, b) <= window;
    // Its corners and its lines; not their middles, which the short edges of a notch would crowd round each corner.
    let edge = |s: &mut Scene, a: P2, b: P2| {
        s.points.extend([(a, Kind::Endpoint, of), (b, Kind::Endpoint, of)]);
        s.lines.push((a, b, of));
    };
    for solid in solids.iter().filter(|s| s.kind != crate::stairs::PartKind::Finishes) {
        let (ring, bottom, top) = match &solid.shape {
            crate::stairs::Shape::Prism(ring, bottom, top) => (ring, bottom, top),
            // A stringer cut to the steps, a nosing: its own edges, not those of the plain solid it stands in.
            mesh => {
                for [a, b] in mesh.creases() {
                    let (p, q) = (P2(a[0], a[1]), P2(b[0], b[1]));
                    if seen(p) || seen(q) {
                        let (a2, b2) = (to_view(p, a[2]), to_view(q, b[2]));
                        if near(a2, b2) && a2.dist(b2) > TOL {
                            edge(s, a2, b2);
                        }
                    }
                }
                continue;
            }
        };
        for (a, b) in geom::ring_edges(ring) {
            if !seen(a) && !seen(b) {
                continue;
            }
            for plane in [bottom, top] {
                let (a2, b2) = (to_view(a, plane.at(a)), to_view(b, plane.at(b)));
                if near(a2, b2) && a2.dist(b2) > TOL {
                    edge(s, a2, b2);
                }
            }
            // The upright edge at its corner.
            let (low, high) = (to_view(a, bottom.at(a)), to_view(a, top.at(a)));
            if near(low, high) && low.dist(high) > TOL {
                edge(s, low, high);
            }
        }
    }
}

/// What of a CAD import lies within `window` mm of `p`, of the layers it and the view show: its lines' ends and middles, its
/// arcs' and circles' centres, and its straight segments, so a wall can be traced over it. They are the import's, `id`.
fn cad_scene(s: &mut Scene, m: &Model, ci: &crate::model::CadImport, p: P2, window: f64, look: &Look, id: Id) {
    use crate::dxf::Shape;
    let of = Some(id);
    let Some(cad) = m.cads.get(&ci.cad) else { return };
    let place = crate::model::cad_place(ci);
    // The window in the drawing's own units: the box round its corners, turned back.
    let corners = [P2(-1.0, -1.0), P2(1.0, -1.0), P2(1.0, 1.0), P2(-1.0, 1.0)].map(|k| {
        let q = crate::model::cad_unplace(ci, p + k * window);
        [q, q]
    });
    let Some([lo, hi]) = crate::dxf::union(corners) else { return };
    let in_view = look.hidden_layers(&ci.cad);
    let near = |b: [P2; 2]| b[0].0 <= hi.0 && b[1].0 >= lo.0 && b[0].1 <= hi.1 && b[1].1 >= lo.1;
    for e in &cad.dxf().entities {
        if !cad.shows(e, &ci.hidden) || in_view.is_some_and(|h| h.contains(&e.layer)) || !near(e.shape.bounds()) {
            continue;
        }
        match &e.shape {
            Shape::Circle { c, .. } => s.points.push((place(*c), Kind::Centre, of)),
            Shape::Arc { c, .. } => s.points.push((place(*c), Kind::Centre, of)),
            Shape::Point(q) => s.points.push((place(*q), Kind::Endpoint, of)),
            Shape::Text { .. } => continue,
            _ => {}
        }
        let straight = matches!(e.shape, Shape::Line(..) | Shape::Polyline { .. } | Shape::Fill { .. });
        for (pts, closed) in crate::cad::paths(&e.shape) {
            let close = closed.then(|| pts.last().copied().zip(pts.first().copied())).flatten();
            let segs = pts.windows(2).filter_map(|w| Some((*w.first()?, *w.get(1)?))).chain(close);
            if !straight {
                // A curve: its ends, and its middle point.
                if let (Some(a), Some(b), false) = (pts.first(), pts.last(), closed) {
                    s.points.extend([(place(*a), Kind::Endpoint, of), (place(*b), Kind::Endpoint, of)]);
                    if let Some(mid) = pts.get(pts.len() / 2) {
                        s.points.push((place(*mid), Kind::Midpoint, of));
                    }
                }
                continue;
            }
            for (a, b) in segs {
                if !near(crate::dxf::union([[a, a], [b, b]]).unwrap_or_default()) {
                    continue;
                }
                s.segment(place(a), place(b), of);
            }
        }
    }
}

/// A PDF's edge shorter than this, points, is taken for a step of a curve followed: its line is snapped to, not its ends.
const CURVE_STEP: f32 = 2.0;
/// The most edges one placed PDF gives one snap.
const MAX_PDF_EDGES: usize = 4_000;

/// What of a placed PDF that snaps (`PlacedImage::snaps`) lies within `window` mm of `p`: its lines' and its shapes' straight
/// edges, their ends and middles, as a CAD import's, so a wall can be traced over a drawing; a step of a curve its line alone,
/// and a letter nothing. They are the image's, `id`.
fn pdf_scene(s: &mut Scene, m: &Model, im: &crate::model::PlacedImage, p: P2, window: f64, id: Id) {
    use crate::pdf_in::Item;
    let of = Some(id);
    let (Some(doc), Some(h)) = (m.pdfs.get(&im.picture), im.height(m)) else { return };
    let page = doc.drawing();
    let [pw, ph] = page.size;
    if !(pw > 0.0 && ph > 0.0 && im.width > 0.0 && h > 0.0) {
        return;
    }
    let place = |q: [f32; 2]| im.place(h, im.shown_at((f64::from(q[0]) / pw, f64::from(q[1]) / ph)));
    // The window on the page, points: its corners taken back through the image, turned, cropped, flipped or not.
    let unplace = |q: P2| {
        let (u, v) = im.picture_at(im.unplace(h, q));
        [(u * pw) as f32, (v * ph) as f32]
    };
    let around = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)].map(|(x, y)| unplace(p + P2(x * window, y * window)));
    let (mut lo, mut hi) = ([f32::INFINITY; 2], [f32::NEG_INFINITY; 2]);
    for q in around {
        (lo, hi) = ([lo[0].min(q[0]), lo[1].min(q[1])], [hi[0].max(q[0]), hi[1].max(q[1])]);
    }
    let near = |b: [f32; 4]| b[0] <= hi[0] && b[2] >= lo[0] && b[1] <= hi[1] && b[3] >= lo[1];
    let [l, t, r, b] = im.crop.unwrap_or_default();
    let on_page = |u: f64, v: f64| [(u * pw) as f32, (v * ph) as f32];
    let cropped = im.crop.map(|_| (on_page(l, t), on_page(1.0 - r, 1.0 - b)));
    let mut edges = 0;
    let mut take = |s: &mut Scene, pts: &[[f32; 2]], closed: bool| {
        let close = closed.then(|| pts.last().copied().zip(pts.first().copied())).flatten();
        for (a, b) in pts.windows(2).filter_map(|w| Some((*w.first()?, *w.get(1)?))).chain(close) {
            if edges >= MAX_PDF_EDGES {
                return;
            }
            // What its crop cuts off isn't there to snap to.
            let (a, b) = match cropped {
                Some((lo, hi)) => {
                    let mm = |q: [f32; 2]| P2(f64::from(q[0]), f64::from(q[1]));
                    let Some((a, b)) = crate::render::clip(mm(a), mm(b), mm(lo), mm(hi)) else { continue };
                    ([a.0 as f32, a.1 as f32], [b.0 as f32, b.1 as f32])
                }
                None => (a, b),
            };
            if !near([a[0].min(b[0]), a[1].min(b[1]), a[0].max(b[0]), a[1].max(b[1])]) {
                continue;
            }
            edges += 1;
            if (a[0] - b[0]).hypot(a[1] - b[1]) >= CURVE_STEP {
                s.segment(place(a), place(b), of);
            } else {
                s.lines.push((place(a), place(b), of));
            }
        }
    };
    for item in page.items.iter().filter(|i| near(i.bounds())) {
        match item {
            Item::Stroke { lines, .. } => {
                for (pts, closed) in lines {
                    take(s, pts, *closed);
                }
            }
            Item::Fill { rings, letter: false, .. } => {
                for r in rings {
                    take(s, r, true);
                }
            }
            _ => {}
        }
    }
}

/// Of the points of the scans `look` shows that lie within [`CUT_BAND`] of `level`'s cut plane, the nearest to `p` seen from
/// above, within `reach`.
fn cloud_point(m: &Model, level: Id, p: P2, reach: f64, look: &Look) -> Option<P2> {
    if m.clouds.is_empty() {
        return None;
    }
    let cut = m.shown_range(level).cut;
    m.elements
        .iter()
        .filter_map(|(&id, e)| match e {
            Element::PointCloud(pc) if pc.visible && look.shows(id) => Some(pc),
            _ => None,
        })
        .filter_map(|pc| {
            let cloud = m.clouds.get(&pc.cloud)?;
            // The cursor in the scan's own terms: from its middle, turned back.
            let base = m.elevation(pc.level) + pc.offset;
            let (sin, cos) = pc.angle.to_radians().sin_cos();
            let d = p - pc.at;
            let local = [d.0 * cos + d.1 * sin, -d.0 * sin + d.1 * cos];
            let q = cloud.nearest_of_all(local, reach, (cut - CUT_BAND - base, cut + CUT_BAND - base))?;
            let [x, y, _] = m.cloud_place(pc)(q);
            Some(P2(x, y))
        })
        .min_by(|a, b| a.dist(p).total_cmp(&b.dist(p)))
}

/// A round curve's centre and its quadrants: a circle's or an ellipse's four points along its axes (those a partial one
/// passes), an arc's centre and the quadrants it passes.
pub(crate) fn rounds(c: &Curve) -> Vec<(P2, Kind)> {
    let on = |q: P2| c.nearest(q).1 < 1e-6;
    match c {
        Curve::Circle { centre, radius } => {
            let mut v = vec![(*centre, Kind::Centre)];
            v.extend([P2(1.0, 0.0), P2(0.0, 1.0), P2(-1.0, 0.0), P2(0.0, -1.0)].map(|u| (*centre + u * *radius, Kind::Quadrant)));
            v
        }
        Curve::Ellipse { centre, radii, angle, .. } => {
            let a = angle.to_radians();
            let (u, w) = (P2(a.cos(), a.sin()), P2(-a.sin(), a.cos()));
            let mut v = vec![(*centre, Kind::Centre)];
            let quads = [u * radii[0], w * radii[1], u * -radii[0], w * -radii[1]].map(|d| *centre + d);
            v.extend(quads.into_iter().filter(|q| on(*q)).map(|q| (q, Kind::Quadrant)));
            v
        }
        Curve::Poly { .. } => {
            let mut v = Vec::new();
            for seg in c.segments() {
                if let (Some(o), Some(r)) = (seg.centre(), seg.radius()) {
                    v.push((o, Kind::Centre));
                    for u in [P2(1.0, 0.0), P2(0.0, 1.0), P2(-1.0, 0.0), P2(0.0, -1.0)] {
                        let q = o + u * r;
                        if seg.distance(q, 0.0) < 1e-6 {
                            v.push((q, Kind::Quadrant));
                        }
                    }
                }
            }
            v
        }
        Curve::Spline { .. } | Curve::Fit { .. } => Vec::new(),
    }
}

/// Where lines from `from` touch the circles and arcs of `curves`: the tangent points, each with its curve's element.
fn tangents(curves: &[(Curve, Option<Id>)], from: P2) -> Vec<(P2, Option<Id>)> {
    let mut out = Vec::new();
    for (c, of) in curves {
        let rounds: Vec<(P2, f64)> = match c {
            Curve::Circle { centre, radius } => vec![(*centre, *radius)],
            Curve::Poly { .. } => c.segments().iter().filter_map(|s| Some((s.centre()?, s.radius()?))).collect(),
            _ => Vec::new(),
        };
        for (o, r) in rounds {
            let d = from.dist(o);
            if d <= r {
                continue;
            }
            // The angle at the centre between the line to `from` and the radius to the tangent point.
            let a = (r / d).acos();
            let base = (from.1 - o.1).atan2(from.0 - o.0);
            for t in [base + a, base - a] {
                let q = o + P2(t.cos(), t.sin()) * r;
                if c.nearest(q).1 < 1e-3 {
                    out.push((q, *of));
                }
            }
        }
    }
    out
}

/// Where the segments `lines` cross each other, each with the element of the first of the two: the nearer, as `solve`
/// sorts them.
fn crossings(lines: &[(P2, P2, Option<Id>)]) -> Vec<(P2, Option<Id>)> {
    let on = |q: P2, (a, b): (P2, P2)| geom::dist_to_segment(q, a, b) <= TOL;
    let mut out = Vec::new();
    for (i, &(a, b, of)) in lines.iter().enumerate() {
        for &(c, d, _) in lines.iter().skip(i + 1) {
            if let Some(q) = geom::line_intersection(a, b, c, d)
                && on(q, (a, b))
                && on(q, (c, d))
            {
                out.push((q, of));
            }
        }
    }
    out
}

/// Where the ray from `l` along the unit vector `u` meets the segment `a`→`b`.
fn ray_hit(l: P2, u: P2, a: P2, b: P2) -> Option<P2> {
    let e = b - a;
    let (len, den) = (e.length(), u.cross(e));
    if den.abs() <= 1e-12 * len {
        return None;
    }
    let (s, t) = ((a - l).cross(e) / den, (a - l).cross(u) / den);
    (s > 0.0 && t * len >= -TOL && t * len <= len + TOL).then(|| l + u * s)
}

/// The angles, degrees, a direction from the last of `from` snaps to, every `inc`: from east, and
/// from the line before the last point.
fn rays(from: &[P2], inc: f64) -> Vec<f64> {
    // As many as it takes to come round: the last short of 360° where the step doesn't divide it.
    let n = (360.0 / inc - 1e-9).ceil().min(360.0) as usize;
    let mut out: Vec<f64> = (0..n).map(|k| k as f64 * inc).collect();
    if let [.., prev, last] = from
        && prev.dist(*last) > TOL
    {
        let base = bearing(*last - *prev);
        out.extend((0..n).map(|k| norm(base + k as f64 * inc)));
    }
    out
}

/// The angle at `last` between the line back to `prev` and the line on to `next`, degrees: a
/// straight run on is 180°, a right-angled turn 90°; none while either line has no length.
pub fn corner(prev: P2, last: P2, next: P2) -> Option<f64> {
    if prev.dist(last) <= TOL || last.dist(next) <= TOL {
        return None;
    }
    let turn = norm(bearing(next - last) - bearing(last - prev));
    Some(180.0 - if turn > 180.0 { 360.0 - turn } else { turn })
}

/// With a line before the last of `from`, the corner it makes with one going on in direction `d`.
fn corner_on(from: &[P2], d: P2) -> Option<f64> {
    let [.., prev, last] = from else { return None };
    // A step long enough to count as a line, whatever length `d` is.
    corner(*prev, *last, *last + d.unit() * (2.0 * TOL))
}

/// How points rank where two lie as near: an end before a crossing before a middle before an annotation's anchor before
/// a centre or any other point.
fn rank(k: Kind) -> u8 {
    match k {
        Kind::Endpoint | Kind::Connector => 0,
        Kind::Intersection => 1,
        Kind::Midpoint => 2,
        Kind::Anchor => 3,
        // A centre — a column's, an arc's, the middle of a door or a window — lets an annotation's own anchor keep the
        // place they share: a tag on a door snaps to the tag's anchor, not to the opening's middle.
        Kind::Centre => 4,
        _ => 4,
    }
}

/// Where a point picked at `p` lands on `level`'s plan: what the plan has there, the foot of the
/// perpendicular from the last of `from` (the points this pick follows), a guide through that
/// point at an angle, a wall's centre line, else the nearest 10 mm. `square` keeps the step from
/// the last of `from` horizontal or vertical.
pub fn snap(m: &Model, level: Id, p: P2, reach: Reach, from: &[P2], square: bool, o: &Snaps) -> Found {
    snap_without(m, level, p, reach, from, square, o, &[], &BTreeSet::new())
}

/// [`snap`], with `under` too: the lines of the view's underlay ([`crate::underlay`]), whose ends, middles and crossings (with
/// each other and with what the plan has) a point snaps to as to the plan's own, owned by nothing.
#[allow(clippy::too_many_arguments)]
pub fn snap_with(m: &Model, level: Id, p: P2, reach: Reach, from: &[P2], square: bool, o: &Snaps, under: &[(P2, P2)]) -> Found {
    snap_without(m, level, p, reach, from, square, o, under, &BTreeSet::new())
}

/// [`snap_with`], but what `avoid` names lends nothing: no point, line, curve or outline. A drag of a selection snaps its end
/// to the rest of the model, never to the element it is moving, which is still where it began.
#[allow(clippy::too_many_arguments)]
pub fn snap_without(
    m: &Model,
    level: Id,
    p: P2,
    reach: Reach,
    from: &[P2],
    square: bool,
    o: &Snaps,
    under: &[(P2, P2)],
    avoid: &BTreeSet<Id>,
) -> Found {
    let look = Look::of(m, level);
    let found = nearest_in(m, level, p, reach, from, square, o, under, avoid, &look);
    // A pipe's tool on the symbol of a sprinkler or an irrigation valve: the connector on that side of it, which at a plan's
    // scale is a point or two from its middle.
    if !o.run_centres || !o.endpoint || square || found.kind == Kind::Connector {
        return found;
    }
    let shown = |id: Id| look.shows(id) && !avoid.contains(&id);
    let side = crate::irrigation::symbol::connector_under(m, level, crate::graphics::scale_of(m, level), p, &shown);
    match side.map(|u| (P2(u.at[0], u.at[1]), u)) {
        Some((at, u))
            if from.iter().all(|q| q.dist(at) > TOL)
                && (matches!(found.kind, Kind::Free | Kind::Angle) || found.source == Some(u.id) || m.ports().near(u.at).len() < 2) =>
        {
            Found { at, kind: Kind::Connector, guide: None, source: Some(u.id), face: None }
        }
        _ => found,
    }
}

/// The connector on the side of a sprinkler's or an irrigation valve's symbol that `p` of plan `view` is on, of those it shows.
pub fn symbol_side(m: &Model, view: Id, p: P2) -> Option<crate::irrigation::symbol::Under> {
    let look = Look::of(m, view);
    crate::irrigation::symbol::connector_under(m, view, crate::graphics::scale_of(m, view), p, &|id| look.shows(id))
}

/// [`snap_without`] but for the symbols' sides.
#[allow(clippy::too_many_arguments)]
fn nearest_in(
    m: &Model,
    level: Id,
    p: P2,
    reach: Reach,
    from: &[P2],
    square: bool,
    o: &Snaps,
    under: &[(P2, P2)],
    avoid: &BTreeSet<Id>,
    look: &Look,
) -> Found {
    let window = reach.point.max(reach.line) + MAX_HALF_THICKNESS;
    let mut scene = Scene::of(m, level, p, window, look, None, avoid, o.stair_corners);
    // The faces of the walls near: a stair or a wall drawn along a room's side starts at its face, not at the wall's middle.
    outlines(m, level, p, window, look, None, avoid, false, &mut scene);
    let near = reach.point.max(reach.line);
    for (a, b) in under.iter().filter(|(a, b)| geom::dist_to_segment(p, *a, *b) <= near).take(MAX_UNDER) {
        scene.segment(*a, *b, None);
    }
    let centres = if o.run_centres { run_centres(m, &mut scene) } else { Vec::new() };
    // A section's or an elevation's lines (its levels, a floor's top) take the nearest point on them, as a sketch's do: it has
    // no walls in plan to take it instead.
    let found = solve(scene, p, reach, from, square, o, m.plan_level(level).is_none());
    if square || !o.nearest || !matches!(found.kind, Kind::Free | Kind::Angle | Kind::Nearest) {
        return found;
    }
    // Over a run, anywhere along its centre line: the next starts or ends on it, not on its side.
    let on = |(a, b, id): &(P2, P2, Id)| {
        let t = ((p - *a).dot(*b - *a) / (*b - *a).dot(*b - *a).max(1e-12)).clamp(0.0, 1.0);
        let at = *a + (*b - *a) * t;
        (at.dist(p) <= reach.line).then_some((at, *id))
    };
    match centres.iter().filter_map(on).min_by(|(a, _), (b, _)| a.dist(p).total_cmp(&b.dist(p))) {
        Some((at, id)) => Found { at, kind: Kind::Nearest, guide: None, source: Some(id), face: None },
        None => found,
    }
}

/// What the routed runs and their fittings lend `scene`, cut down to their centres ([`Snaps::run_centres`]): a run's ends, its
/// middle and its line; a fitting's joint and connectors. And those runs' centre lines.
fn run_centres(m: &Model, scene: &mut Scene<'_>) -> Vec<(P2, P2, Id)> {
    let run = |id: Id| m.elements.get(id).and_then(crate::routing::preference::routed).map(|(_, r)| (r.start, r.end));
    let fitting = |id: Id| matches!(m.elements.get(id), Some(Element::Component(c)) if m.families.get(&c.family).is_some_and(|f| f.routing.is_some()));
    scene.points.retain(|(at, kind, of)| {
        let Some(id) = of else { return true };
        match run(*id) {
            Some((a, b)) => at.dist(a) < 1e-6 || at.dist(b) < 1e-6 || *kind == Kind::Midpoint && at.dist((a + b) * 0.5) < 1e-6,
            None => matches!(kind, Kind::Centre | Kind::Connector) || !fitting(*id),
        }
    });
    scene.lines.retain(|(_, _, of)| of.is_none_or(|id| !fitting(id)));
    scene.lines.iter().filter_map(|(a, b, of)| of.filter(|id| run(*id).is_some()).map(|id| (*a, *b, id))).collect()
}

/// The most of an underlay's lines near the cursor that are snapped to: the first, which a dense hatch would otherwise
/// make thousands of.
const MAX_UNDER: usize = 256;

/// Where a point picked at `p` lands among what is given, not a model's plan: `traces`, lines with no ends of their own (a
/// reference plane's trace across a sketch's plane), crossed with each other and with the rest and taken nearest; `segments`,
/// straight edges with their ends and middles (a form's edges seen on the plane); and `curves`, a sketch's own lines. The
/// same switches, guides and order as [`snap`] and [`in_sketch`]: a family's sketch (F5) is drawn in its plane's own axes.
#[allow(clippy::too_many_arguments)]
pub fn among(
    traces: &[(P2, P2)],
    segments: &[(P2, P2)],
    curves: &[Curve],
    p: P2,
    reach: Reach,
    from: &[P2],
    square: bool,
    o: &Snaps,
) -> Found {
    among_points(traces, segments, curves, &[], p, reach, from, square, o)
}

/// [`among`] with `anchors` too: points that are snapped to as an annotation's (a text's or a label's point), which the
/// Snaps dialog's annotation switch turns off.
#[allow(clippy::too_many_arguments)]
pub fn among_points(
    traces: &[(P2, P2)],
    segments: &[(P2, P2)],
    curves: &[Curve],
    anchors: &[P2],
    p: P2,
    reach: Reach,
    from: &[P2],
    square: bool,
    o: &Snaps,
) -> Found {
    let window = reach.point.max(reach.line);
    let mut scene = Scene { points: Vec::new(), lines: Vec::new(), walls: Vec::new(), curves: Vec::new(), chords: Vec::new(), cloud: None };
    scene.points.extend(anchors.iter().filter(|a| a.dist(p) <= window).map(|a| (*a, Kind::Anchor, None)));
    scene.lines.extend(traces.iter().filter(|(a, b)| geom::dist_to_segment(p, *a, *b) <= window).map(|(a, b)| (*a, *b, None)));
    for (a, b) in segments.iter().filter(|(a, b)| geom::dist_to_segment(p, *a, *b) <= window) {
        scene.segment(*a, *b, None);
    }
    for c in curves {
        scene.curve(c, p, window, None);
    }
    solve(scene, p, reach, from, square, o, true)
}

/// A sketch's view and draft geometry. The element being edited is omitted so its old boundary cannot attract a grip.
pub struct Sketch<'a> {
    pub view: Id,
    pub lines: &'a [crate::sketch::SketchLine],
    pub editing: Option<Id>,
}

#[cfg(test)]
thread_local! {
    /// The outlines [`in_sketch`] has built on this thread: the tests assert on it, not on time, which varies with the load of
    /// the machine.
    static BUILT: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Snap a boundary to visible model edges, view-specific detail, and the sketch's own lines, with the same snap switches
/// and guides as placement. All front ends use the same candidates for preview and the point they commit.
pub fn in_sketch(m: &Model, sk: Sketch<'_>, p: P2, reach: Reach, from: &[P2], square: bool, o: &Snaps) -> Found {
    let look = Look::of(m, sk.view);
    let window = reach.point.max(reach.line) + MAX_HALF_THICKNESS;
    let mut scene = Scene::of(m, sk.view, p, window, &look, sk.editing, &BTreeSet::new(), o.stair_corners);
    outlines(m, sk.view, p, window, &look, sk.editing, &BTreeSet::new(), true, &mut scene);
    for l in sk.lines {
        scene.curve(&l.curve, p, window, None);
    }
    solve(scene, p, reach, from, square, o, true)
}

/// The outlines of what the plan of `view` builds near `p`, as the plan draws them, added to `scene`: the faces of the walls
/// nearest it, and with `slabs` the edges of floors and ceilings too. A section has none of them.
#[allow(clippy::too_many_arguments)]
fn outlines(
    m: &Model,
    view: Id,
    p: P2,
    window: f64,
    look: &Look,
    editing: Option<Id>,
    avoid: &BTreeSet<Id>,
    slabs: bool,
    scene: &mut Scene,
) {
    // A sketch takes every wall whose line is within `window`; a plan only those whose faces the cursor reaches.
    let reach = window - MAX_HALF_THICKNESS;
    if m.plan_level(view).is_none() {
        return;
    }
    let level = m.guid(m.plan_level(view).unwrap_or(view));
    let edge = |ring: &[P2]| geom::ring_edges(ring).map(|(a, b)| geom::dist_to_segment(p, a, b)).fold(f64::INFINITY, f64::min);
    let edges = |outline: &[P2], holes: &[Vec<P2>]| holes.iter().map(|h| edge(h)).fold(edge(outline), f64::min);
    // The walls near from the lookup's tiles, the floors among the kinds it keeps apart and the ceilings it keeps: not every
    // element of the project, at each move of the pointer. In order of id, as every element would give them.
    let lookup = m.lookup();
    let b = [p.0 - window, p.1 - window, p.0 + window, p.1 + window];
    // The walls at the plan's cut, which those it outlines span ([`Model::cut_by`]).
    let cut = m.plan_range(view).cut;
    let mut ids: BTreeSet<Id> = lookup.walls_near_at(&[(b, cut - 1.0, cut + 1.0)], 1.0);
    if slabs {
        ids.extend(lookup.other().filter(|id| matches!(m.elements.get(*id), Some(Element::Floor(_)))));
        ids.extend(lookup.rare("ceiling"));
    }
    let among = |elements: &mut dyn Iterator<Item = (&Id, &Element)>| -> Vec<(f64, Id)> {
        elements
            .filter(|(id, _)| look.shows(**id) && editing != Some(**id) && !avoid.contains(*id))
            .filter_map(|(id, e)| match e {
                Element::Wall(w) => {
                    let d = crate::walls::Axis::of(w).distance(p, 0.0);
                    let within = if slabs { d <= window } else { d - m.thickness(w) / 2.0 <= reach };
                    (within && m.cut_by(w, view)).then_some((d, *id))
                }
                // Near an edge of its outline or of any opening: a big slab's hole in its middle is far from its outer edge.
                Element::Floor(f) if slabs && f.level == level => Some((edges(&f.boundary, &f.openings), *id)),
                Element::Ceiling(c) if slabs && c.level == level && m.ceiling_standing_at(c, look.phase()) => {
                    Some((edges(&c.boundary, &c.openings), *id))
                }
                _ => None,
            })
            .filter(|(d, _)| *d <= window)
            .collect()
    };
    let mut near = among(&mut ids.iter().filter_map(|id| Some((id, m.elements.get(*id)?))));
    // Its twin, which tests hold it to: every element.
    #[cfg(test)]
    assert_eq!(near, among(&mut m.elements.iter()), "the outlines near {p:?} from the lookup aren't every element's");
    near.sort_by(|a, b| a.0.total_cmp(&b.0));
    near.truncate(MAX_OUTLINES);
    for (_, id) in near {
        #[cfg(test)]
        BUILT.with(|n| n.set(n.get() + 1));
        match m.elements.get(id) {
            Some(Element::Wall(_)) => {
                // Its joins from the lookup's tiles and heights, as the plan finds them: not an index made of every element.
                let ring = crate::walls::outline_in(m, id, None);
                if slabs {
                    scene.polyline(&ring, true, Some(id));
                } else {
                    // In a plan its corners and faces, not their middles: a mitred end's middle is the wall's own end.
                    scene.points.extend(ring.iter().map(|q| (*q, Kind::Endpoint, Some(id))));
                    scene.lines.extend(geom::ring_edges(&ring).map(|(a, b)| (a, b, Some(id))));
                }
            }
            Some(Element::Floor(Floor { boundary, openings, .. }) | Element::Ceiling(Ceiling { boundary, openings, .. })) => {
                scene.polyline(boundary, true, Some(id));
                for hole in openings {
                    scene.polyline(hole, true, Some(id));
                }
            }
            _ => {}
        }
    }
}

/// A step kept horizontal or vertical from `from`, along the larger cursor displacement.
/// Returns the constrained point and whether the step runs along x. Shared by plan
/// snapping and family work-plane drawing and movement.
pub fn orthogonal_step(from: P2, to: P2) -> (P2, bool) {
    let along_x = (to.0 - from.0).abs() > (to.1 - from.1).abs();
    (if along_x { P2(to.0, from.1) } else { P2(from.0, to.1) }, along_x)
}

/// Keep a drawn step square and slide its end onto the closest segment crossing its axis within reach.
pub fn on_traces_square(from: P2, q: P2, traces: impl Iterator<Item = (P2, P2)>, reach: f64, o: &Snaps) -> P2 {
    let (at, along_x) = orthogonal_step(from, q);
    if !(o.intersection || o.nearest) || from.dist(at) < 1e-9 {
        return at;
    }
    let axis = if along_x { P2(1.0, 0.0) } else { P2(0.0, 1.0) };
    // Start the ray before the search window so it finds crossings on either side of the cursor.
    let start = at - axis * (2.0 * reach);
    traces
        .filter_map(|(a, b)| {
            let p = ray_hit(start, axis, a, b)?;
            (geom::dist_to_segment(p, a, b) < 1e-6 && p.dist(at) <= reach && p.dist(from) > 1e-6).then_some(p)
        })
        .min_by(|a, b| a.dist(at).total_cmp(&b.dist(at)))
        .unwrap_or(at)
}

fn solve(scene: Scene, p: P2, reach: Reach, from: &[P2], square: bool, o: &Snaps, nearest_lines: bool) -> Found {
    let last = from.last().copied();
    let mut p = p;
    // The coordinate a square step pinned to the last point's: y if it runs along x.
    let mut pinned = None;
    if square && let Some(f) = last {
        let (at, along_x) = orthogonal_step(f, p);
        p = at;
        pinned = Some((along_x, if along_x { f.1 } else { f.0 }));
    }
    // A wall face `Tab` chose holds the pick while the pointer stays on that wall, even at its ends where an end would
    // otherwise win: a Tab that moved nothing you can see would be a Tab you cannot follow.
    if o.nearest
        && o.preferred_face.is_some()
        && let Some(found) = wall_face_snap(&scene, o.preferred_face, p, reach, o)
    {
        return found;
    }
    let by_distance = |a: &P2, b: &P2| a.dist(p).total_cmp(&b.dist(p));
    // The lines that pass near the cursor: what it can cross, or stand square to.
    let mut near: Vec<(P2, P2, Option<Id>)> =
        scene.lines.iter().copied().filter(|(a, b, _)| geom::dist_to_segment(p, *a, *b) <= reach.point).collect();
    near.sort_by(|x, y| geom::dist_to_segment(p, x.0, x.1).total_cmp(&geom::dist_to_segment(p, y.0, y.1)));
    near.truncate(MAX_NEAR);
    // The detail lines' chords near it: crossed with the lines and with other detail lines' chords, and stood square to.
    let mut chords: Vec<(P2, P2, usize)> =
        scene.chords.iter().copied().filter(|(a, b, _)| geom::dist_to_segment(p, *a, *b) <= reach.point).collect();
    chords.sort_by(|x, y| geom::dist_to_segment(p, x.0, x.1).total_cmp(&geom::dist_to_segment(p, y.0, y.1)));
    chords.truncate(MAX_NEAR);

    // What the plan has here: its ends, middles and centres, the points picked so far, crossings.
    let wanted = |k: Kind| match k {
        Kind::Endpoint | Kind::Connector => o.endpoint,
        Kind::Midpoint => o.midpoint,
        Kind::Centre => o.centre,
        Kind::Quadrant => o.quadrant,
        Kind::Anchor => o.annotation,
        _ => true,
    };
    // A chord is its curve's element's.
    let chord_of = |k: usize| scene.curves.get(k).and_then(|(_, of)| *of);
    let mut points: Vec<(P2, Kind, Option<Id>)> = scene.points.iter().copied().filter(|(_, k, _)| wanted(*k)).collect();
    if o.endpoint {
        points.extend(from.iter().map(|q| (*q, Kind::Endpoint, None)));
    }
    if o.intersection {
        points.extend(crossings(&near).into_iter().map(|(q, of)| (q, Kind::Intersection, of)));
        let on = |q: P2, a: P2, b: P2| geom::dist_to_segment(q, a, b) <= TOL;
        for (i, &(a, b, k)) in chords.iter().enumerate() {
            let others =
                near.iter().map(|&(c, d, _)| (c, d)).chain(chords.iter().skip(i + 1).filter(|x| x.2 != k).map(|&(c, d, _)| (c, d)));
            for (c, d) in others {
                if let Some(q) = geom::line_intersection(a, b, c, d)
                    && on(q, a, b)
                    && on(q, c, d)
                {
                    points.push((q, Kind::Intersection, chord_of(k)));
                }
            }
        }
    }
    near.extend(chords.iter().map(|&(a, b, k)| (a, b, chord_of(k))));
    if o.tangent
        && let Some(l) = last
    {
        points.extend(tangents(&scene.curves, l).into_iter().map(|(q, of)| (micron(q), Kind::Tangent, of)));
    }
    let hit = points
        .into_iter()
        .filter(|(q, _, _)| q.dist(p) <= reach.point)
        .min_by(|a, b| by_distance(&a.0, &b.0).then(rank(a.1).cmp(&rank(b.1))));
    if let Some((at, kind, source)) = hit {
        return Found { at, kind, guide: None, source, face: None };
    }
    // Else a scan's point where the cut plane cuts it.
    if o.cloud
        && let Some((m, level, look)) = scene.cloud
        && let Some(at) = cloud_point(m, level, p, reach.point, look)
    {
        return Found { at: micron(at), kind: Kind::Point, guide: None, source: None, face: None };
    }

    // The foot of the perpendicular from the last point.
    if o.perpendicular
        && let Some(l) = last
    {
        let foot = near
            .iter()
            .filter_map(|&(a, b, of)| {
                let (len, u) = ((b - a).length(), (b - a).unit());
                let t = (l - a).dot(u);
                (len > 0.0 && (0.0..=len).contains(&t)).then(|| (a + u * t, of))
            })
            .filter(|(f, _)| f.dist(p) <= reach.point && f.dist(l) > STEP)
            .min_by(|x, y| by_distance(&x.0, &y.0));
        if let Some((f, source)) = foot {
            let guide = Guide { from: l, angle: bearing(f - l), corner: corner_on(from, f - l) };
            return Found { at: micron(f), kind: Kind::Perpendicular, guide: Some(guide), source, face: None };
        }
    }

    let angle = angle_step(&near, p, reach, from, o);
    // Shift's step is asked for, so it may take the pick from the geometry under the pointer; a passive 15° step may not.
    if square && let Some(found) = angle {
        return found;
    }
    // A passive step that crosses a wall or a line is an exact intersection, which outranks the face under it; its bare
    // angle does not, and waits below the geometry.
    if let Some(found) = angle.filter(|f| f.kind == Kind::Intersection) {
        return found;
    }

    if nearest_lines && o.nearest {
        let nearest = scene
            .lines
            .iter()
            .filter_map(|&(a, b, of)| {
                let d = b - a;
                let length = d.dot(d);
                (length > 0.0).then(|| (a + d * ((p - a).dot(d) / length).clamp(0.0, 1.0), of))
            })
            .chain(scene.curves.iter().map(|(c, of)| {
                let (t, _) = c.nearest(p);
                (c.at(t), *of)
            }))
            .filter(|(q, _)| q.dist(p) <= reach.line)
            .min_by(|x, y| by_distance(&x.0, &y.0));
        if let Some((at, source)) = nearest {
            return Found { at: micron(at), kind: Kind::Nearest, guide: None, source, face: None };
        }
    }

    // A wall is three references — its exterior face, its centre line and its interior face — and the pointer takes the
    // nearest of them.
    if o.nearest
        && let Some(found) = wall_face_snap(&scene, None, p, reach, o)
    {
        return found;
    }
    // A line: the point of it nearest the cursor.
    if o.nearest {
        let on = scene
            .curves
            .iter()
            .map(|(c, of)| (c, c.nearest(p), *of))
            .filter(|(_, (_, d), _)| *d <= reach.line)
            .min_by(|x, y| x.1.1.total_cmp(&y.1.1));
        if let Some((c, (t, _), source)) = on {
            return Found { at: micron(c.at(t)), kind: Kind::Nearest, guide: None, source, face: None };
        }
    }
    // A passive angle step comes after the geometry under the pointer: a wall's face or a line wins while the pointer is
    // on it, and the step only takes a free point.
    if let Some(found) = angle {
        return found;
    }
    // Rounded, but not off the line a square step keeps to.
    let mut at = round(p, step(reach), o);
    match pinned {
        Some((true, y)) => at.1 = y,
        Some((false, x)) => at.0 = x,
        None => {}
    }
    Found { at, kind: Kind::Free, guide: None, source: None, face: None }
}

/// A guide through the last point at the angle the cursor is nearest, if `Snaps::angle` names steps and the cursor is
/// within `TOLERANCE` of one: the point where that ray crosses a line near the cursor, else the nearest 10 mm along it.
fn angle_step(near: &[(P2, P2, Option<Id>)], p: P2, reach: Reach, from: &[P2], o: &Snaps) -> Option<Found> {
    let l = from.last().copied()?;
    if !(1.0..=180.0).contains(&o.angle) || p.dist(l) <= 2.0 * STEP {
        return None;
    }
    let d = p - l;
    let tolerance = TOLERANCE.min(0.4 * o.angle);
    let best = rays(from, o.angle)
        .into_iter()
        .map(|a| {
            let u = P2(a.to_radians().cos(), a.to_radians().sin());
            (a, u, u.dot(d), u.cross(d).abs())
        })
        .filter(|(_, _, along, perp)| *along > 0.0 && *perp <= reach.line && (perp / along).atan().to_degrees() <= tolerance)
        .min_by(|x, y| x.3.total_cmp(&y.3));
    let (angle, u, along, _) = best?;
    let guide = Some(Guide { from: l, angle, corner: corner_on(from, u) });
    // Where it crosses a wall or a grid near the cursor.
    let cross = near
        .iter()
        .filter_map(|&(a, b, of)| Some((ray_hit(l, u, a, b)?, of)))
        .filter(|(q, _)| q.dist(p) <= reach.point)
        .min_by(|x, y| x.0.dist(p).total_cmp(&y.0.dist(p)));
    // Else the grid point that lies on it, if one does, else as long as the nearest step.
    let step = step(reach);
    let grid = round(p, step, o);
    let on_grid = u.cross(grid - l).abs() <= 1e-3 && u.dot(grid - l) > 0.0;
    Some(match cross {
        Some((q, source)) if o.intersection => Found { at: micron(q), kind: Kind::Intersection, guide, source, face: None },
        _ if on_grid => Found { at: grid, kind: Kind::Angle, guide, source: None, face: None },
        _ => Found { at: micron(l + u * round_along(along, step, o).max(step)), kind: Kind::Angle, guide, source: None, face: None },
    })
}

/// Where a pick lands on a wall: its exterior face, its centre line or its interior face — `chosen` when `Tab` named one,
/// else the one nearest the pointer — with the point rounded along it as a pick is. `None` when the pointer is off every
/// wall: `reach.line` is how far outside a wall's body it still takes the pick, and `reach.point` says how far the view is
/// zoomed in ([`step`]). An arc has no reference faces, so it lends only its centre line.
fn wall_face_snap(scene: &Scene, chosen: Option<(Id, Face)>, p: P2, reach: Reach, o: &Snaps) -> Option<Found> {
    let step = step(reach);
    let reach = reach.line;
    let band = |w: &(Axis, f64, f64, Id)| w.0.distance(p, 0.0) - w.2 / 2.0;
    let (a, ext, t, id) = scene.walls.iter().filter(|w| band(w) <= reach).min_by(|x, y| band(x).total_cmp(&band(y)))?;
    // `Tab`'s choice holds while its wall is the one under the pointer: on the wall beside it, the nearest line wins again.
    let chosen = chosen.filter(|(want, _)| want == id);
    let (face, off) = match (chosen, a.centre()) {
        // An arc's faces are arcs: its centre line is the only reference it lends.
        (_, Some(_)) => (Face::Centre, 0.0),
        (Some((_, face)), None) => (face, wall_face_offset(*ext, *t, face)),
        (None, None) => nearest_face(*a, *ext, *t, p),
    };
    let s = round_along(a.project(p).0, step, o);
    Some(Found { at: micron(a.at(s, off)), kind: Kind::Nearest, guide: None, source: Some(*id), face: Some(face) })
}

/// How far a wall's `face` stands from its location line: its exterior face on the left, its interior face a thickness to
/// the right, its centre line between them.
fn wall_face_offset(ext: f64, t: f64, face: Face) -> f64 {
    match face {
        Face::Left => ext,
        Face::Right => ext - t,
        _ => ext - t / 2.0,
    }
}

/// Which of `wall`'s three lines passes nearest `p`, with the offset of that line: the centre line first on a tie, so a
/// wall whose faces cannot be told apart still takes the middle.
fn nearest_face(wall: Axis, ext: f64, t: f64, p: P2) -> (Face, f64) {
    let middle = wall_face_offset(ext, t, Face::Centre);
    let mut best = (Face::Centre, middle, wall.distance(p, middle));
    for face in [Face::Left, Face::Right] {
        let off = wall_face_offset(ext, t, face);
        let d = wall.distance(p, off);
        if d < best.2 {
            best = (face, off, d);
        }
    }
    (best.0, best.1)
}

/// A length, its parts and its angle.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ruler {
    pub length: f64,
    pub dx: f64,
    pub dy: f64,
    /// Degrees from east, counter-clockwise, in [0, 360).
    pub angle: f64,
}

/// What a ruler laid from `a` to `b` reads.
pub fn ruler(a: P2, b: P2) -> Ruler {
    let d = b - a;
    Ruler { length: d.length(), dx: d.0, dy: d.1, angle: bearing(d) }
}

/// How far apart a ruler's graduations lie, mm, at `px_per_mm`: 1, 2 or 5 times a power of ten,
/// at least 10 px apart.
pub fn graduation(px_per_mm: f64) -> f64 {
    if !(px_per_mm.is_finite() && px_per_mm > 0.0) {
        return 100.0;
    }
    let least = 10.0 / px_per_mm;
    let decade = 10f64.powi(least.log10().floor() as i32);
    [1.0, 2.0, 5.0, 10.0].into_iter().map(|k| k * decade).find(|g| *g >= least * (1.0 - 1e-9)).unwrap_or(10.0 * decade)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::Session;
    use serde_json::json;

    const REACH: Reach = Reach { point: 100.0, line: 60.0 };

    fn model(script: &str) -> Model {
        let mut s = Session::new();
        s.script(script).unwrap();
        (*s.model).clone()
    }

    fn at(m: &Model, p: P2, from: &[P2], o: &Snaps) -> Found {
        snap(m, 100000, p, REACH, from, false, o)
    }

    /// A free point steps 10 mm where that is a few pixels, and finer zoomed in, as Revit's snap increments do: 5, 2 and at
    /// most 1 mm, so the pointer never jumps across an invisible 10 mm grid on a close view (#915). `reach` is a few pixels in
    /// mm, so it says how far in the view is.
    #[test]
    fn a_free_point_steps_finer_as_the_view_zooms_in() {
        let m = Model::new("Steps");
        let free = |p: P2, point: f64| snap(&m, 100000, p, Reach { point, line: point * 0.6 }, &[], false, &Snaps::none());
        let p = P2(1234.4, 5677.6);
        for (point, want) in [
            (100.0, P2(1230.0, 5680.0)),
            (40.0, P2(1230.0, 5680.0)),
            (20.0, P2(1235.0, 5680.0)),
            (8.0, P2(1234.0, 5678.0)),
            (3.0, P2(1234.0, 5678.0)),
            (0.5, P2(1234.0, 5678.0)),
        ] {
            let f = free(p, point);
            assert_eq!((f.kind, f.at), (Kind::Free, want), "reach {point} mm");
        }
        // A reach that says nothing of the zoom keeps the 10 mm step.
        for point in [0.0, -1.0, f64::NAN, f64::INFINITY] {
            assert_eq!(free(p, point).at, P2(1230.0, 5680.0), "reach {point}");
        }
        // Along an angle's guide, and along a wall's face, the same step.
        let guide = snap(&m, 100000, P2(1234.4, 3.0), Reach { point: 8.0, line: 5.0 }, &[P2(0.0, 0.0)], false, &Snaps::default());
        assert_eq!((guide.kind, guide.at), (Kind::Angle, P2(1234.0, 0.0)));
        let w = model(r#"wall {"points": [[0, 0], [8000, 0]]}"#);
        let face = snap(&w, 100000, P2(3456.6, 1.0), Reach { point: 8.0, line: 5.0 }, &[], false, &Snaps::only(Kind::Nearest));
        assert_eq!((face.kind, face.at.0), (Kind::Nearest, 3456.0));
    }

    /// Snaps Off (SO) leaves the next point where it is picked, to a micron, as Revit's does: no 10 mm step, no guide, nothing
    /// under the pointer (#915). A square step still keeps to its line.
    #[test]
    fn snaps_off_leaves_a_point_where_it_is_picked() {
        let m = model(r#"wall {"points": [[0, 0], [8000, 0]]}"#);
        let off = Snaps::off();
        let f = at(&m, P2(1234.5678, 23.4321), &[], &off);
        assert_eq!((f.kind, f.at), (Kind::Free, P2(1234.568, 23.432)));
        let f = at(&m, P2(3001.0, 1.7), &[P2(0.0, 0.0)], &off);
        assert_eq!((f.kind, f.at, f.guide), (Kind::Free, P2(3001.0, 1.7), None));
        let f = snap(&m, 100000, P2(3001.3, 40.0), REACH, &[P2(0.0, 500.0)], true, &off);
        assert_eq!(f.at, P2(3001.3, 500.0));
        // Every other switch still rounds a free point.
        assert_eq!(at(&m, P2(1234.5678, 523.4321), &[], &Snaps::none()).at, P2(1230.0, 520.0));
    }

    /// A tag not moved by hand stands where its type puts it: an edit of the type alone, which touches no element, moves the point
    /// a snap finds there.
    #[test]
    fn the_kept_snap_candidates_follow_a_tag_type_changed() {
        let mut s = Session::new();
        s.script(
            r#"wall {"points": [[0, 0], [8000, 0]]}
               tag_type {"name": "Said", "of": "wall", "position": "above", "gap": 1}"#,
        )
        .unwrap();
        let wall = *s.model.elements.iter().find(|(_, e)| matches!(e, Element::Wall(_))).unwrap().0;
        let tag = s.execute("tag", &json!({"ids": [wall], "type": "Said"})).unwrap();
        let head = |m: &Model| {
            let t = m.elements.values().find_map(|e| if let Element::Tag(t) = e { Some(t) } else { None });
            m.tag_head(t.unwrap_or_else(|| panic!("{tag}"))).unwrap().1
        };
        let anchor = |m: &Model, p: P2| at(m, p + P2(20.0, 20.0), &[], &Snaps::only(Kind::Anchor));
        let was = head(&s.model);
        assert_eq!((anchor(&s.model, was).kind, anchor(&s.model, was).at.dist(was) < 1.0), (Kind::Anchor, true));
        s.execute("tag_type", &json!({"name": "Said", "gap": 90})).unwrap();
        let now = head(&s.model);
        assert!(now.dist(was) > FAR_CELL + 200.0, "out of its cells: {was:?} to {now:?}");
        assert_eq!((anchor(&s.model, now).kind, anchor(&s.model, now).at.dist(now) < 1.0), (Kind::Anchor, true));
    }

    /// A snap finds what isn't in the lookup's tiles (a level's columns, floors, notes) by a box kept with the model round all
    /// each could lend. It follows an edit, a column's type made bigger on the model itself, and an element far from the
    /// others; a pointer far from an element doesn't ask it.
    #[test]
    fn the_kept_snap_candidates_follow_an_edit_and_a_type_changed() {
        let mut s = Session::new();
        s.script(
            r#"type {"category": "column", "name": "Square 300", "width": 300, "depth": 300}
               column {"at": [0,0], "type": "Square 300"}
               column {"at": [40000,0], "type": "Square 300"}"#,
        )
        .unwrap();
        let corner = |m: &Model, c: P2, half: f64| at(m, c + P2(half + 20.0, half + 20.0), &[], &Snaps::only(Kind::Endpoint));
        assert_eq!(corner(&s.model, P2(0.0, 0.0), 150.0).at, P2(150.0, 150.0));
        let m = &s.model;
        let far = m.derived.snap_far(m, (100000, false), || panic!("kept"), |_, _| None);
        assert!(
            !far.near([-1000.0, -1000.0, 1000.0, 1000.0]).iter().any(|id| s
                .model
                .elements
                .get(*id)
                .and_then(|e| e.column())
                .is_some_and(|c| c.at.0 > 1.0)),
            "the far column is asked near the first"
        );
        // Its type twice as big, on the model and not by a command: the corner moves out.
        let m = std::sync::Arc::make_mut(&mut s.model);
        for t in m.types.column.values_mut() {
            (t.width, t.depth) = (t.width * 2.0, t.depth * 2.0);
        }
        assert_eq!(corner(&s.model, P2(0.0, 0.0), 300.0).at, P2(300.0, 300.0));
        // A column placed far off is found there, the kept candidates brought up to date by the edit.
        let updated = super::FAR_UPDATED.with(std::cell::Cell::get);
        s.execute("column", &json!({"at": [80000, 5000], "type": "Square 300"})).unwrap();
        assert_eq!(corner(&s.model, P2(80000.0, 5000.0), 300.0).at, P2(80300.0, 5300.0));
        assert_eq!(super::FAR_UPDATED.with(std::cell::Cell::get), updated + 1, "made anew rather than brought up to date");
        // Moved, it is found where it went and not where it was.
        let id = s.model.elements.iter().filter(|(_, e)| e.column().is_some()).map(|(id, _)| *id).max().unwrap();
        s.execute("move", &serde_json::json!({"ids": [id], "by": [0, 3000]})).unwrap();
        assert_eq!(corner(&s.model, P2(80000.0, 8000.0), 300.0).at, P2(80300.0, 8300.0));
        assert_eq!(corner(&s.model, P2(80000.0, 5000.0), 300.0).kind, Kind::Free);
    }

    #[test]
    fn a_dimensions_kept_anchors_follow_a_wall_type_changed_on_the_model_itself() {
        // Two walls 6 m apart and a dimension between their faces: its anchors are kept with the model between snaps. A
        // thicker wall type, changed on the model and not by a command, moves the faces, so the anchors are found again
        // (each snap in tests holds what it kept to what it finds anew).
        let mut s = Session::new();
        s.script(
            r#"wall {"points": [[0, 0], [0, 6000]]}
            wall {"points": [[6000, 0], [6000, 6000]]}
            dimension {"refs": [[100, 3000], [5900, 3000]], "at": [3000, 4000]}"#,
        )
        .unwrap();
        let p = P2(3000.0, 4000.0);
        at(&s.model, p, &[], &Snaps::default());
        let dimension = s.model.elements.iter().find(|(_, e)| matches!(e, Element::Dimension(_))).map(|(id, _)| *id).unwrap();
        let before = s.model.derived.anchors(&s.model, dimension, || (P2(0.0, 0.0), Vec::new())).1.clone();
        assert_eq!(before.len(), 2, "{before:?}");
        let m = std::sync::Arc::make_mut(&mut s.model);
        for t in m.types.wall.values_mut() {
            t.thickness *= 2.0;
            for l in &mut t.layers {
                l.thickness *= 2.0;
            }
        }
        at(&s.model, p, &[], &Snaps::default());
        let Some(Element::Dimension(d)) = s.model.elements.get(dimension) else { panic!("no dimension") };
        let (_, places) = &*s.model.derived.anchors(&s.model, dimension, || (P2(0.0, 0.0), Vec::new()));
        let found: Vec<f64> = s.model.stations(d).1.into_iter().map(|(at, _, _)| at).collect();
        assert_eq!(places, &found);
        assert_ne!(places, &before, "the faces moved, and the anchors with them");
    }

    fn degrees(from: P2, to: P2) -> f64 {
        (to.1 - from.1).atan2(to.0 - from.0).to_degrees()
    }

    #[test]
    fn drafting_snaps_follow_the_active_view_and_its_visibility() {
        let mut s = Session::new();
        s.script(
            r#"detail_line {"points": [[1000,1000],[5000,1000]]}
            duplicate_view {"view": "Level 1", "name": "Other"}"#,
        )
        .unwrap();
        let view = s.model.elements.iter().find(|(_, e)| matches!(e, Element::PlanView(v) if v.name == "Other")).unwrap().0;
        let p = P2(1030.0, 1020.0);
        assert_eq!(at(&s.model, p, &[], &Snaps::default()).kind, Kind::Endpoint);
        assert_eq!(snap(&s.model, *view, p, REACH, &[], false, &Snaps::default()).kind, Kind::Free);
        s.execute("graphics", &serde_json::json!({"view": "Level 1", "hide": ["line"]})).unwrap();
        assert_eq!(at(&s.model, p, &[], &Snaps::default()).kind, Kind::Free);
    }

    #[test]
    fn sketch_snaps_find_crossings_perpendiculars_and_nearest_points_and_obey_switches() {
        use crate::sketch::SketchLine;
        let m = Model::new("Snapping");
        let lines = [SketchLine::new(P2(1000.0, 1000.0), P2(5000.0, 1000.0)), SketchLine::new(P2(2000.0, 0.0), P2(2000.0, 4000.0))];
        let at = |p, from: &[P2], o: Snaps| in_sketch(&m, Sketch { view: 100000, lines: &lines, editing: None }, p, REACH, from, false, &o);
        let f = at(P2(2030.0, 1020.0), &[], Snaps::default());
        assert_eq!((f.kind, f.at), (Kind::Intersection, P2(2000.0, 1000.0)));
        let f = at(P2(3530.0, 1020.0), &[P2(3500.0, 3000.0)], Snaps::default());
        assert_eq!((f.kind, f.at), (Kind::Perpendicular, P2(3500.0, 1000.0)));
        let f = at(P2(3523.0, 1020.0), &[], Snaps::only(Kind::Nearest));
        assert_eq!((f.kind, f.at), (Kind::Nearest, P2(3523.0, 1000.0)));
        let f = at(P2(3523.0, 1023.0), &[], Snaps::none());
        assert_eq!((f.kind, f.at), (Kind::Free, P2(3520.0, 1020.0)));
    }

    #[test]
    fn region_sketch_curves_retain_centres_quadrants_tangents_and_exact_nearest_snaps() {
        use crate::sketch::SketchLine;
        let m = Model::new("Curved region");
        let lines = [SketchLine::from(Curve::Circle { centre: P2(0.0, 0.0), radius: 1000.0 })];
        let at = |p, from: &[P2], o: Snaps| in_sketch(&m, Sketch { view: 100000, lines: &lines, editing: None }, p, REACH, from, false, &o);
        let f = at(P2(20.0, 30.0), &[], Snaps::default());
        assert_eq!((f.kind, f.at), (Kind::Centre, P2(0.0, 0.0)));
        let f = at(P2(20.0, 1040.0), &[], Snaps::only(Kind::Quadrant));
        assert_eq!((f.kind, f.at), (Kind::Quadrant, P2(0.0, 1000.0)));
        let f = at(P2(500.0, 880.0), &[P2(2000.0, 0.0)], Snaps::only(Kind::Tangent));
        assert_eq!(f.kind, Kind::Tangent);
        assert!(f.at.dist(P2(500.0, 866.025)) < 0.01);
        let f = at(P2(707.0, -700.0), &[], Snaps::only(Kind::Nearest));
        assert_eq!(f.kind, Kind::Nearest);
        assert!((f.at.length() - 1000.0).abs() < 0.01);
        assert_eq!(at(P2(20.0, 30.0), &[], Snaps::none()).kind, Kind::Free);
    }

    #[test]
    fn points_snap_to_the_corners_of_a_mass_where_the_plan_cuts_it() {
        let m = model(r#"mass {"boundary": [[1000,1000],[5000,1000],[5000,4000],[1000,4000]], "height": 2000}"#);
        let o = Snaps::default();
        let f = at(&m, P2(5030.0, 4020.0), &[], &o);
        assert_eq!((f.at, f.kind), (P2(5000.0, 4000.0), Kind::Endpoint));
        // Level 2's plan cuts at 4200 mm, over its top at 2000: nothing there to snap to.
        let f = snap(&m, 100001, P2(5030.0, 4020.0), REACH, &[], false, &o);
        assert_eq!((f.at, f.kind), (P2(5030.0, 4020.0), Kind::Free));
    }

    #[test]
    fn points_snap_to_the_corners_of_a_lofted_mass_at_the_height_the_plan_cuts_it() {
        let m = model(
            r#"mass {"boundary": [[0,0],[10000,0],[10000,6000],[0,6000]], "height": 6000, "top": [[2000,2000],[8000,2000],[8000,4000],[2000,4000]]}"#,
        );
        // Level 1's plan cuts 1200 mm up, a fifth of the way to the top outline: the corner is at 400, 400.
        let f = at(&m, P2(430.0, 380.0), &[], &Snaps::default());
        assert_eq!((f.at.0.round(), f.at.1.round(), f.kind), (400.0, 400.0, Kind::Endpoint));
    }

    #[test]
    fn points_snap_to_a_blend_corner_introduced_by_the_top_outline() {
        let m = model(
            r#"mass {"boundary": [[0,0],[8000,0],[8000,8000],[0,8000]], "height": 6000, "top": [[0,0],[3000,-4000],[6000,0],[6000,6000],[0,6000]]}"#,
        );
        // A 28 m perimeter on top. Its second corner pairs with the point 5/28 along the 32 m footprint.
        let x = 0.8 * 32000.0 * 5.0 / 28.0 + 0.2 * 3000.0;
        let f = at(&m, P2(x + 30.0, -780.0), &[], &Snaps::default());
        assert_eq!(f.kind, Kind::Endpoint);
        assert!(f.at.dist(P2(x, -800.0)) < 1e-6);
    }

    #[test]
    fn points_snap_to_the_ends_middles_and_centres_of_walls() {
        let m = model(
            r#"wall {"points": [[0,0],[6000,0]]}
               wall {"points": [[0,5000],[4000,5000]], "arc": 180}"#,
        );
        let o = Snaps::default();
        let f = at(&m, P2(30.0, -20.0), &[], &o);
        assert_eq!((f.at, f.kind), (P2(0.0, 0.0), Kind::Endpoint));
        let f = at(&m, P2(3040.0, 30.0), &[], &o);
        assert_eq!((f.at, f.kind), (P2(3000.0, 0.0), Kind::Midpoint));
        // An arc's centre, and the middle of its length.
        let f = at(&m, P2(2030.0, 4980.0), &[], &o);
        assert_eq!((f.at, f.kind), (P2(2000.0, 5000.0), Kind::Centre));
        let f = at(&m, P2(2030.0, 3020.0), &[], &o);
        assert_eq!((f.kind, (f.at.dist(P2(2000.0, 5000.0)) * 1e3).round() / 1e3), (Kind::Midpoint, 2000.0));
        // Beyond their reach, a wall's centre line, then the nearest 10 mm.
        let f = at(&m, P2(1234.0, 0.0), &[], &o);
        assert_eq!((f.at, f.kind), (P2(1230.0, 0.0), Kind::Nearest));
        let f = at(&m, P2(1234.0, 900.0), &[], &o);
        assert_eq!((f.at, f.kind), (P2(1230.0, 900.0), Kind::Free));
    }

    /// A project with a 300 x 300 column centred at 2000, 1000 (its left edge at x = 1850), as issue #88 draws one.
    const COLUMN: &str = r#"type {"category": "column", "name": "Square 300", "width": 300, "depth": 300}
        column {"at": [2000,1000], "type": "Square 300"}"#;

    #[test]
    fn points_snap_to_the_corners_and_edge_midpoints_of_a_column() {
        let m = model(COLUMN);
        let o = Snaps::default();
        let column = m.elements.iter().find(|(_, e)| matches!(e, Element::Column(_))).map(|(id, _)| *id);
        // The corners are its outline's: ends.
        for (near, corner) in [
            (P2(1830.0, 840.0), P2(1850.0, 850.0)),
            (P2(2170.0, 860.0), P2(2150.0, 850.0)),
            (P2(2160.0, 1140.0), P2(2150.0, 1150.0)),
            (P2(1840.0, 1160.0), P2(1850.0, 1150.0)),
        ] {
            let f = at(&m, near, &[], &o);
            assert_eq!((f.at, f.kind), (corner, Kind::Endpoint), "near {near:?}");
            assert_eq!(f.source, column, "the column's");
        }
        // The middles of its edges, so a 250 mm wall can run along the left edge or start from it.
        for (near, middle) in [
            (P2(1840.0, 1020.0), P2(1850.0, 1000.0)),
            (P2(2020.0, 840.0), P2(2000.0, 850.0)),
            (P2(2160.0, 980.0), P2(2150.0, 1000.0)),
            (P2(1980.0, 1160.0), P2(2000.0, 1150.0)),
        ] {
            let f = at(&m, near, &[], &o);
            assert_eq!((f.at, f.kind), (middle, Kind::Midpoint), "near {near:?}");
        }
        // The centre is still there, and each snap obeys its switch.
        assert_eq!((at(&m, P2(2030.0, 1020.0), &[], &o).at, at(&m, P2(2030.0, 1020.0), &[], &o).kind), (P2(2000.0, 1000.0), Kind::Centre));
        assert_ne!(at(&m, P2(1830.0, 840.0), &[], &Snaps::only(Kind::Midpoint)).at, P2(1850.0, 850.0));
        assert_eq!(at(&m, P2(1830.0, 840.0), &[], &Snaps::only(Kind::Endpoint)).at, P2(1850.0, 850.0));
    }

    #[test]
    fn a_turned_column_snaps_at_its_turned_corners_and_a_round_one_at_its_quadrants() {
        let m = model(
            r#"type {"category": "column", "name": "Square 300", "width": 300, "depth": 300}
               column {"at": [0,0], "type": "Square 300", "angle": 45}
               column {"at": [5000,0], "type": "Round 300"}"#,
        );
        let o = Snaps::default();
        // A square turned 45 degrees stands on a corner: 150 * sqrt 2 east of its centre.
        let reach = 150.0 * std::f64::consts::SQRT_2;
        let f = at(&m, P2(reach + 20.0, 20.0), &[], &o);
        assert_eq!((f.kind, (f.at.0 * 1e3).round() / 1e3, f.at.1.abs() < 1e-6), (Kind::Endpoint, (reach * 1e3).round() / 1e3, true));
        // A round column has its four quadrant points, not corners.
        for (near, quadrant) in [
            (P2(5170.0, 20.0), P2(5150.0, 0.0)),
            (P2(5020.0, 170.0), P2(5000.0, 150.0)),
            (P2(4830.0, -20.0), P2(4850.0, 0.0)),
            (P2(4980.0, -170.0), P2(5000.0, -150.0)),
        ] {
            let f = at(&m, near, &[], &o);
            assert_eq!((f.kind, f.at.dist(quadrant) < 1e-6), (Kind::Quadrant, true), "near {near:?}: {f:?}");
        }
        assert_eq!(at(&m, P2(5170.0, 20.0), &[], &Snaps::only(Kind::Endpoint)).kind, Kind::Free, "no corners on a round one");
    }

    #[test]
    fn structural_columns_and_footings_snap_at_their_edges_too() {
        let m = model(
            r#"structural_column {"at": [0,0]}
               footing {"at": [6000,0]}"#,
        );
        let o = Snaps::default();
        let ids: Vec<Id> = m.elements.iter().filter(|(_, e)| e.column().is_some()).map(|(id, _)| *id).collect();
        assert_eq!(ids.len(), 2);
        for id in ids {
            let Some(e) = m.elements.get(id) else { panic!("{id} is there") };
            let outline = m.column_outline(e);
            assert_eq!(outline.len(), 4);
            let corner = outline[2];
            let f = at(&m, corner + P2(15.0, 15.0), &[], &o);
            assert_eq!((f.at.dist(corner) < 1e-6, f.kind, f.source), (true, Kind::Endpoint, Some(id)));
        }
    }

    #[test]
    fn a_wall_drawn_from_a_columns_edge_middle_starts_there() {
        let mut s = Session::new();
        s.script(COLUMN).unwrap();
        // Picked near the left edge's middle: it lands on the edge, 150 mm from the centre.
        let start = at(&s.model, P2(1842.0, 1013.0), &[], &Snaps::default());
        assert_eq!((start.at, start.kind), (P2(1850.0, 1000.0), Kind::Midpoint));
        // And a wall to the west of it ends flush with the column, on the edge itself.
        let end = at(&s.model, P2(-1000.0, 1000.0), &[start.at], &Snaps::default());
        s.execute("wall", &serde_json::json!({"points": [[end.at.0, end.at.1], [start.at.0, start.at.1]]})).unwrap();
        let wall = s.model.elements.values().find_map(|e| if let Element::Wall(w) = e { Some(w.clone()) } else { None }).unwrap();
        assert_eq!(wall.end, P2(1850.0, 1000.0));
    }

    #[test]
    fn walls_snap_where_they_cross_and_the_points_picked_so_far_are_ends() {
        let m = model(
            r#"wall {"points": [[0,0],[6000,0]]}
               wall {"points": [[2000,-1000],[2000,3000]]}"#,
        );
        let f = at(&m, P2(2040.0, 30.0), &[], &Snaps::default());
        assert_eq!((f.at, f.kind), (P2(2000.0, 0.0), Kind::Intersection));
        // Closing a loop: the first point picked.
        let f = at(&m, P2(5030.0, 5020.0), &[P2(5000.0, 5000.0), P2(5000.0, 4000.0), P2(3000.0, 4000.0)], &Snaps::default());
        assert_eq!((f.at, f.kind), (P2(5000.0, 5000.0), Kind::Endpoint));
    }

    #[test]
    fn a_point_snaps_to_the_foot_of_the_perpendicular_from_the_last_one() {
        let m = model(r#"wall {"points": [[0,0],[6000,2000]]}"#);
        // 14e6 / 40e6 along the wall: (2100, 700), straight down no multiple of 15°.
        let f = at(&m, P2(2130.0, 680.0), &[P2(1000.0, 4000.0)], &Snaps::default());
        assert_eq!(f.kind, Kind::Perpendicular);
        assert!(f.at.dist(P2(2100.0, 700.0)) < 1e-6, "{:?}", f.at);
        let g = f.guide.unwrap();
        assert_eq!(g.from, P2(1000.0, 4000.0));
        assert!((g.angle - degrees(P2(1000.0, 4000.0), P2(2100.0, 700.0)).rem_euclid(360.0)).abs() < 1e-6, "{}", g.angle);
        // Not there once it's off.
        let f = at(&m, P2(2130.0, 680.0), &[P2(1000.0, 4000.0)], &Snaps { perpendicular: false, ..Snaps::default() });
        assert_ne!(f.kind, Kind::Perpendicular);
    }

    /// A door or a window lends the plan the two jambs the model measures to it by, across its wall, and the middle of
    /// the opening: their ends are points of the plan, and the opening itself is never `Free`.
    #[test]
    fn a_door_lends_its_jambs_and_its_centre_to_a_plan() {
        let m = model(
            r#"wall {"points": [[0, 1000], [6000, 1000]]}
               door {"wall": 100002, "offset": 2000}"#,
        );
        let (door, o) = m
            .elements
            .iter()
            .find_map(|(&id, e)| match e {
                Element::Door(o) => Some((id, o.clone())),
                _ => None,
            })
            .expect("the door");
        let w = m.wall(o.host).expect("its wall");
        let (axis, (ext, int)) = (Axis::of(w), crate::walls::faces(&m, w));
        let half = m.opening_type(&Element::Door(o.clone())).expect("its type").width / 2.0;
        let sn = Snaps::default();
        // The left jamb, at both of the wall's faces: an end of the opening, not the wall's own line.
        for (across, face) in [(int, "interior"), (ext, "exterior")] {
            let jamb = axis.at(o.offset - half, across);
            let f = at(&m, jamb + P2(20.0, 10.0), &[], &sn);
            // Where the jamb meets the wall's face the wall's outline (a snap line) also crosses it, at the same point: the
            // door's end or the intersection of the two lines, whichever the ranking takes, is that point.
            assert!(matches!(f.kind, Kind::Endpoint | Kind::Intersection), "the left jamb's {face} end: {f:?}");
            if f.kind == Kind::Endpoint {
                assert_eq!(f.source, Some(door), "the left jamb's {face} end: {f:?}");
            }
            assert!(f.at.dist(jamb) < 0.01, "{:?}", f.at);
        }
        // The middle of the opening, half way across the wall: a centre of its own, where a tag's anchor may stand too, so
        // it ranks below an anchor and a tag hovering its host keeps its own point.
        let middle = axis.at(o.offset, (ext + int) / 2.0);
        let f = at(&m, middle + P2(10.0, 10.0), &[], &sn);
        assert_eq!((f.kind, f.source), (Kind::Centre, Some(door)), "{f:?}");
        assert!(f.at.dist(middle) < 0.01, "{:?}", f.at);
        // Manage > Snaps turns them off: the jambs' ends go with Snap to Endpoints, the middle with Snap to Centres, and
        // each alone keeps its own. (The jamb lines themselves stay for crossings, the perpendicular and the angle guides.)
        let jamb = axis.at(o.offset - half, int);
        let off = Snaps { endpoint: false, ..sn };
        let f = at(&m, jamb + P2(20.0, 10.0), &[], &off);
        assert!(!(f.kind == Kind::Endpoint && f.source == Some(door)), "Endpoints off, no jamb end: {f:?}");
        let f = at(&m, middle + P2(10.0, 10.0), &[], &Snaps { centre: false, ..sn });
        assert!(!(f.kind == Kind::Centre && f.source == Some(door)), "Centres off, no middle: {f:?}");
        assert_eq!(at(&m, jamb + P2(20.0, 10.0), &[], &Snaps::only(Kind::Endpoint)).kind, Kind::Endpoint);
        assert_eq!(at(&m, middle + P2(10.0, 10.0), &[], &Snaps::only(Kind::Centre)).kind, Kind::Centre);
        // A door in a wall this plan doesn't cut is not in it at all.
        let m = model(
            r#"wall {"points": [[0, 1000], [6000, 1000]]}
               wall {"points": [[0, 9000], [6000, 9000]], "level": "Level 2"}
               door {"wall": 100003, "offset": 2000}"#,
        );
        assert!(m.levels().len() > 1, "the script made a second level");
        let f = at(&m, P2(2000.0, 9000.0), &[], &sn);
        assert_eq!((f.kind, f.source), (Kind::Free, None), "a Level 2 door lends nothing on Level 1: {f:?}");
        // A window whose sill stands over the cut plane is drawn in projection, if at all: no jambs to snap to either.
        let m = model(
            r#"wall {"points": [[0, 1000], [6000, 1000]]}
               window {"wall": 100002, "offset": 3000, "sill": 2000}"#,
        );
        let (window, o) = m
            .elements
            .iter()
            .find_map(|(&id, e)| match e {
                Element::Window(o) => Some((id, o.clone())),
                _ => None,
            })
            .expect("the window");
        let w = m.wall(o.host).expect("its wall");
        let (axis, (ext, _)) = (Axis::of(w), crate::walls::faces(&m, w));
        let half = m.opening_type(&Element::Window(o.clone())).expect("its type").width / 2.0;
        let jamb = axis.at(o.offset - half, ext);
        let f = at(&m, jamb + P2(20.0, 10.0), &[], &sn);
        assert_ne!(f.source, Some(window), "a window over the cut plane lends no jamb: {f:?}");
    }

    #[test]
    fn directions_snap_to_the_angle_from_east_and_from_the_line_before() {
        let m = model("");
        let o = Snaps::default();
        // 30.2° from the first point: onto 30°, its length to the nearest 10 mm.
        let f = at(&m, P2(3470.0, 2020.0), &[P2(0.0, 0.0)], &o);
        assert_eq!(f.kind, Kind::Angle);
        assert!((degrees(P2(0.0, 0.0), f.at) - 30.0).abs() < 1e-4, "{:?}", f.at);
        assert!((f.at.length() / 10.0 - (f.at.length() / 10.0).round()).abs() < 1e-3, "{}", f.at.length());
        let g = f.guide.unwrap();
        assert_eq!((g.from, g.angle.round(), g.corner), (P2(0.0, 0.0), 30.0, None));
        // 22.5° is between guides: free.
        let f = at(&m, P2(3000.0, 1243.0), &[P2(0.0, 0.0)], &o);
        assert_eq!((f.kind, f.guide), (Kind::Free, None));
        // Off: free.
        let f = at(&m, P2(3470.0, 2020.0), &[P2(0.0, 0.0)], &Snaps { angle: 0.0, ..o });
        assert_eq!((f.at, f.kind), (P2(3470.0, 2020.0), Kind::Free));
        // From the line before: after a wall at 20°, 90° to it is 110°, no multiple of 15°.
        let (prev, last) = (P2(0.0, 0.0), P2(20f64.to_radians().cos(), 20f64.to_radians().sin()) * 3000.0);
        let want = last + P2(110f64.to_radians().cos(), 110f64.to_radians().sin()) * 2000.0;
        let f = at(&m, want + P2(25.0, 10.0), &[prev, last], &o);
        assert_eq!(f.kind, Kind::Angle);
        assert!((degrees(last, f.at) - 110.0).abs() < 1e-3, "{:?}", f.at);
        assert!(f.guide.and_then(|g| g.corner).is_some_and(|c| (c - 90.0).abs() < 1e-9), "{:?}", f.guide);
    }

    #[test]
    fn a_point_on_the_grid_that_lies_on_the_guide_stays_where_it_is() {
        let m = model("");
        // 225° from (4000, 0) runs through (2000, -2000), a whole 2828.4 mm out: not rounded to 2830.
        let f = at(&m, P2(2000.0, -2000.0), &[P2(4000.0, 0.0)], &Snaps::default());
        assert_eq!((f.at, f.kind), (P2(2000.0, -2000.0), Kind::Angle));
        // Near it, the same; where no grid point lies on the guide, its length goes to the nearest 10 mm.
        let f = at(&m, P2(2003.0, -2003.0), &[P2(4000.0, 0.0)], &Snaps::default());
        assert_eq!((f.at, f.kind), (P2(2000.0, -2000.0), Kind::Angle));
        let f = at(&m, P2(3470.0, 2020.0), &[P2(0.0, 0.0)], &Snaps::default());
        assert!((f.at.length() % 10.0).min(10.0 - f.at.length() % 10.0) < 1e-3, "{:?}", f.at);
    }

    #[test]
    fn a_guide_ends_where_it_crosses_a_wall() {
        let m = model(r#"wall {"points": [[3000,-3000],[3000,3000]]}"#);
        // 30° from the origin meets x = 3000 at y = 1732.05.
        let f = at(&m, P2(3010.0, 1700.0), &[P2(0.0, 0.0)], &Snaps::default());
        assert_eq!(f.kind, Kind::Intersection);
        assert!(f.at.dist(P2(3000.0, 3000.0 * 30f64.to_radians().tan())) < 1e-2, "{:?}", f.at);
        assert!(f.guide.is_some());
    }

    /// A wall is three references — its exterior face, its centre line and its interior face — and the pointer takes the one
    /// nearest it. Its left face is its exterior one, as its dimensions have it.
    #[test]
    fn a_wall_snaps_to_the_line_nearest_the_pointer() {
        let m = model(r#"wall {"points": [[0,0],[6000,0]]}"#);
        let (id, w) = m
            .elements
            .iter()
            .find_map(|(id, e)| match e {
                Element::Wall(w) => Some((*id, w.clone())),
                _ => None,
            })
            .expect("the wall");
        let axis = Axis::of(&w);
        let (ext, int) = walls::faces(&m, &w);
        // Only the wall's own line: the points are their own test.
        let o = Snaps::only(Kind::Nearest);
        // Just inside the exterior face: that face, not the centre line.
        let f = at(&m, P2(2970.0, ext - 10.0), &[], &o);
        assert_eq!((f.kind, f.source, f.face), (Kind::Nearest, Some(id), Some(Face::Left)), "{f:?}");
        assert!(f.at.dist(axis.at(2970.0, ext)) < 1e-6, "on the face, along it to the 10 mm: {:?}", f.at);
        // Its middle: the centre line.
        let f = at(&m, P2(2970.0, (ext + int) / 2.0 + 10.0), &[], &o);
        assert_eq!(f.face, Some(Face::Centre), "{f:?}");
        assert!(f.at.dist(axis.at(2970.0, (ext + int) / 2.0)) < 1e-6, "{:?}", f.at);
        // Just inside the interior face: that one, a thickness to the right of the location line.
        let f = at(&m, P2(2970.0, int + 10.0), &[], &o);
        assert_eq!(f.face, Some(Face::Right), "{f:?}");
        assert!(f.at.dist(axis.at(2970.0, int)) < 1e-6, "{:?}", f.at);
    }

    /// A face `Tab` chose holds the pick while the pointer stays on that wall, even at its end, where an end would otherwise
    /// win: a Tab that changed nothing visible would be a Tab the user cannot see.
    #[test]
    fn a_chosen_wall_face_holds_the_pick_even_at_its_end() {
        let m = model(r#"wall {"points": [[0,0],[6000,0]]}"#);
        let (id, w) = m
            .elements
            .iter()
            .find_map(|(id, e)| match e {
                Element::Wall(w) => Some((*id, w.clone())),
                _ => None,
            })
            .expect("the wall");
        let (ext, _) = walls::faces(&m, &w);
        let o = Snaps::default();
        // Near the end, the end is what a pick takes.
        let f = at(&m, P2(5990.0, ext - 10.0), &[], &o);
        assert_eq!((f.kind, f.source), (Kind::Endpoint, Some(id)), "{f:?}");
        // Tab's choice holds the exterior face there instead.
        let chosen = Snaps { preferred_face: Some((id, Face::Left)), ..o };
        let f = at(&m, P2(5990.0, ext - 10.0), &[], &chosen);
        assert_eq!((f.kind, f.face), (Kind::Nearest, Some(Face::Left)), "{f:?}");
        // Off the wall, the choice does nothing: the face is no reference there.
        let f = at(&m, P2(2990.0, ext + 400.0), &[], &chosen);
        assert_ne!(f.face, Some(Face::Left), "{f:?}");
    }

    /// `Tab`'s choice belongs to one wall: on the wall beside it, that wall's own nearest line wins, so a choice made a
    /// moment ago cannot hold a pick two walls away.
    #[test]
    fn a_chosen_face_does_not_hold_a_pick_on_the_wall_beside_it() {
        let m = model(
            r#"wall {"points": [[0,0],[6000,0]]}
               wall {"points": [[0,200],[6000,200]]}"#,
        );
        let mut walls: Vec<(Id, P2)> = m
            .elements
            .iter()
            .filter_map(|(id, e)| match e {
                Element::Wall(w) => Some((*id, w.start)),
                _ => None,
            })
            .collect();
        walls.sort_by(|a, b| a.1.1.total_cmp(&b.1.1));
        let (first, second) = (walls[0].0, walls[1].0);
        // `Tab` chose the far wall's exterior face; the pointer is on the wall in front, 20 mm inside its interior one.
        let o = Snaps { preferred_face: Some((first, Face::Left)), ..Snaps::only(Kind::Nearest) };
        let f = at(&m, P2(2000.0, 120.0), &[], &o);
        assert_eq!((f.source, f.face), (Some(second), Some(Face::Right)), "{f:?}");
    }

    /// An arc's faces are arcs, which no reference line is: its centre line is the one line it lends.
    #[test]
    fn an_arcs_only_reference_is_its_centre_line() {
        let m = model(r#"wall {"points": [[0,0],[6000,0]], "arc": 30}"#);
        let w = m.elements.values().find_map(|e| if let Element::Wall(w) = e { Some(w.clone()) } else { None }).expect("the wall");
        let axis = Axis::of(&w);
        let mid = axis.at(axis.length() / 2.0, 0.0);
        let f = at(&m, mid + P2(0.0, 10.0), &[], &Snaps::only(Kind::Nearest));
        assert_eq!((f.kind, f.face), (Kind::Nearest, Some(Face::Centre)), "{f:?}");
    }

    #[test]
    fn a_snap_names_the_element_it_came_from() {
        let m = model(
            r#"wall {"points": [[0,0],[6000,0]]}
               wall {"points": [[2000,-1000],[2000,3000]]}"#,
        );
        let walls: Vec<Id> = m.elements.iter().filter(|(_, e)| matches!(e, Element::Wall(_))).map(|(id, _)| *id).collect();
        let o = Snaps::default();
        let f = at(&m, P2(5970.0, -20.0), &[], &o);
        assert_eq!((f.kind, f.source), (Kind::Endpoint, Some(walls[0])));
        let f = at(&m, P2(2030.0, 2020.0), &[], &o);
        assert_eq!((f.kind, f.source), (Kind::Nearest, Some(walls[1])));
        // Where two cross, the one nearer the cursor.
        let f = at(&m, P2(2040.0, 30.0), &[], &o);
        assert_eq!((f.kind, f.source), (Kind::Intersection, Some(walls[0])));
        let f = at(&m, P2(4000.0, 2000.0), &[], &o);
        assert_eq!((f.kind, f.source), (Kind::Free, None));
        // In a sketch, a wall's outline is the wall's; the sketch's own lines are no element's.
        use crate::sketch::SketchLine;
        let lines = [SketchLine::new(P2(4000.0, 2000.0), P2(5000.0, 2000.0))];
        let sketch = |p| in_sketch(&m, Sketch { view: 100000, lines: &lines, editing: None }, p, REACH, &[], false, &o);
        let f = sketch(P2(4030.0, 2020.0));
        assert_eq!((f.kind, f.source), (Kind::Endpoint, None));
        let f = sketch(P2(3500.0, 120.0));
        assert_eq!((f.kind, f.source), (Kind::Nearest, Some(walls[0])));
    }

    #[test]
    fn each_snap_switches_off_on_its_own() {
        let m = model(r#"wall {"points": [[0,0],[6000,0]]}"#);
        let o = Snaps::default();
        // The middle of its end, where its outline's end crosses its centre line, is still a middle.
        assert_ne!(at(&m, P2(30.0, -20.0), &[], &Snaps { endpoint: false, ..o }).kind, Kind::Endpoint);
        assert_eq!(at(&m, P2(30.0, -20.0), &[], &Snaps { endpoint: false, midpoint: false, intersection: false, ..o }).kind, Kind::Nearest);
        assert_eq!(at(&m, P2(3040.0, 30.0), &[], &Snaps { midpoint: false, ..o }).kind, Kind::Nearest);
        let none = Snaps { nearest: false, midpoint: false, intersection: false, ..Snaps { endpoint: false, ..o } };
        assert_eq!(at(&m, P2(34.0, -20.0), &[], &none).at, P2(30.0, -20.0));
    }

    #[test]
    fn nothing_a_cursor_or_a_chain_holds_makes_it_panic() {
        let m = model(r#"wall {"points": [[0,0],[6000,0]]}"#);
        let (nan, inf) = (f64::NAN, f64::INFINITY);
        let chains: [&[P2]; 5] = [&[], &[P2(0.0, 0.0)], &[P2(nan, 1.0), P2(1.0, 1.0)], &[P2(5.0, 5.0), P2(5.0, 5.0)], &[P2(inf, -inf)]];
        for p in [P2(nan, 0.0), P2(inf, -inf), P2(1e300, 1e300), P2(0.0, 0.0), P2(-0.0, 1e-300)] {
            for from in chains {
                for o in [
                    Snaps::default(),
                    Snaps { angle: nan, ..Snaps::default() },
                    Snaps { angle: 1.0, ..Snaps::default() },
                    Snaps { angle: 1e9, ..Snaps::default() },
                ] {
                    for square in [true, false] {
                        let _ = snap(&m, 100000, p, REACH, from, square, &o);
                    }
                }
            }
        }
        for reach in [Reach { point: 0.0, line: 0.0 }, Reach { point: nan, line: -1.0 }, Reach { point: inf, line: inf }] {
            let _ = snap(&m, 100000, P2(10.0, 10.0), reach, &[P2(0.0, 0.0)], false, &Snaps::default());
        }
    }

    #[test]
    fn a_wall_is_found_far_from_both_its_ends_and_an_arc_where_it_bulges() {
        let m = model(
            r#"wall {"points": [[0,0],[60000,0]]}
               wall {"points": [[0,30000],[10000,30000]], "arc": 180}"#,
        );
        let f = at(&m, P2(31234.0, 0.0), &[], &Snaps::default());
        assert_eq!((f.at, f.kind), (P2(31230.0, 0.0), Kind::Nearest));
        // Out where the arc bulges, 5000 mm from its chord: past the reach and the thickest wall.
        let want = m
            .elements
            .values()
            .find_map(|e| match e {
                Element::Wall(w) if w.arc != 0.0 => {
                    let a = Axis::of(w);
                    Some(a.at(a.length() / 2.0, 0.0))
                }
                _ => None,
            })
            .unwrap_or_default();
        assert!((want.1 - 30000.0).abs() > 4999.0, "{want:?}");
        let f = at(&m, want + P2(30.0, 20.0), &[], &Snaps::default());
        assert_eq!(f.kind, Kind::Midpoint, "{f:?}");
        assert!(f.at.dist(want) < 1e-3, "{:?}", f.at);
    }

    #[test]
    fn a_guides_corner_is_read_whichever_way_it_runs() {
        let m = model("");
        // A right angle off a line along an axis: the step the corner is read from is 1 mm long.
        let f = at(&m, P2(1000.0, 2000.0), &[P2(0.0, 0.0), P2(1000.0, 0.0)], &Snaps::default());
        assert_eq!(f.kind, Kind::Angle);
        assert!(f.guide.and_then(|g| g.corner).is_some_and(|c| (c - 90.0).abs() < 1e-9), "{:?}", f.guide);
        // Every one of the 24 guides, off lines along each axis and at 20°.
        for line in [P2(1000.0, 0.0), P2(0.0, 1000.0), P2(-1000.0, 0.0), P2(0.0, -1000.0), P2(940.0, 342.0)] {
            for k in 0..24 {
                let (a, last) = (f64::from(k) * 15f64.to_radians(), line);
                let to = last + P2(a.cos(), a.sin()) * 2000.0;
                let f = at(&m, to, &[P2(0.0, 0.0), last], &Snaps::default());
                let corner = f.guide.and_then(|g| g.corner);
                assert!(corner.is_some(), "off {line:?} at {}°: {f:?}", k * 15);
            }
        }
    }

    /// A Shift-constrained point slides along its axis onto an intersecting trace within reach.
    #[test]
    fn a_square_point_snaps_along_its_square_line() {
        let traces = [(P2(1000.0, -1500.0), P2(1000.0, 1500.0)), (P2(-1500.0, 400.0), P2(1500.0, 400.0))];
        let from = P2(500.0, 0.0);
        // Across: along x from the first, onto x 1000.
        assert_eq!(on_traces_square(from, P2(1010.0, 30.0), traces.into_iter(), 60.0, &Snaps::default()), P2(1000.0, 0.0));
        // Up: along y, onto y 400, not onto the nearer point of x 1000's trace off the line.
        assert_eq!(on_traces_square(P2(980.0, 0.0), P2(985.0, 420.0), traces.into_iter(), 60.0, &Snaps::default()), P2(980.0, 400.0));
        // Along a trace's own line: none crosses it there, so squared only.
        assert_eq!(on_traces_square(P2(1020.0, 0.0), P2(1030.0, 900.0), traces.into_iter(), 60.0, &Snaps::default()), P2(1020.0, 900.0));
        // Nothing near, and snaps off.
        assert_eq!(on_traces_square(from, P2(700.0, 30.0), traces.into_iter(), 60.0, &Snaps::default()), P2(700.0, 0.0));
        assert_eq!(on_traces_square(from, P2(1010.0, 30.0), traces.into_iter(), 60.0, &Snaps::none()), P2(1010.0, 0.0));
        // From on the trace itself, the crossing at the first point is no snap for the second.
        assert_eq!(on_traces_square(P2(1000.0, 0.0), P2(1030.0, 10.0), traces.into_iter(), 60.0, &Snaps::default()), P2(1030.0, 0.0));
    }

    #[test]
    fn shift_keeps_a_step_square_from_a_point_off_the_grid() {
        let m = model("");
        let from = [P2(2501.5, 1000.25)];
        let f = snap(&m, 100000, P2(5000.0, 1003.0), REACH, &from, true, &Snaps::none());
        assert_eq!(f.at, P2(5000.0, 1000.25));
        let f = snap(&m, 100000, P2(2503.0, 4000.0), REACH, &from, true, &Snaps::none());
        assert_eq!(f.at, P2(2501.5, 4000.0));
    }

    #[test]
    fn every_step_of_an_angle_gets_its_guides_round_to_the_last() {
        let from = [P2(0.0, 0.0)];
        // 7° doesn't go into 360°: the last guide is at 357°, and 170° has one at 340°.
        assert_eq!(rays(&from, 7.0).last(), Some(&357.0));
        assert_eq!(rays(&from, 170.0), [0.0, 170.0, 340.0]);
        assert_eq!(rays(&from, 15.0).len(), 24);
        assert_eq!(rays(&from, 90.0), [0.0, 90.0, 180.0, 270.0]);
    }

    #[test]
    fn at_the_same_distance_an_end_wins_over_a_middle() {
        // A wall 100 mm long: its middle is 50 mm from either end; the cursor in the middle of it.
        let m = model(r#"wall {"points": [[0,0],[100,0]]}"#);
        let f = at(&m, P2(25.0, 0.0), &[], &Snaps::default());
        assert_eq!((f.at, f.kind), (P2(0.0, 0.0), Kind::Endpoint));
        let f = at(&m, P2(50.0, 0.0), &[], &Snaps::default());
        assert_eq!((f.at, f.kind), (P2(50.0, 0.0), Kind::Midpoint));
    }

    #[test]
    fn the_ruler_reads_length_parts_and_angle_and_its_graduations_are_round() {
        let r = ruler(P2(0.0, 0.0), P2(3000.0, 4000.0));
        assert_eq!((r.length, r.dx, r.dy), (5000.0, 3000.0, 4000.0));
        assert!((r.angle - 53.130102354).abs() < 1e-6);
        assert_eq!(ruler(P2(0.0, 0.0), P2(-1000.0, 0.0)).angle, 180.0);
        assert_eq!(ruler(P2(0.0, 0.0), P2(0.0, -1000.0)).angle, 270.0);
        assert_eq!(ruler(P2(5.0, 5.0), P2(5.0, 5.0)).angle, 0.0);
        // 1, 2 or 5 times a power of ten, at least 10 px apart.
        assert_eq!(
            [graduation(1.0), graduation(0.5), graduation(0.1), graduation(0.02), graduation(0.004)],
            [10.0, 20.0, 100.0, 500.0, 5000.0]
        );
        assert_eq!(graduation(0.0), 100.0);
        assert_eq!(graduation(f64::NAN), 100.0);
    }

    /// A 4 x 3 m box of 1 m walls, and a plan view of its level, "Low", cut at 500 mm: its level is cut at 1200.
    fn low() -> (Session, Id) {
        let mut s = Session::new();
        s.script(
            r#"wall {"points": [[0,0],[4000,0],[4000,3000],[0,3000]], "closed": true, "height": 1000}
               duplicate_view {"view": "Level 1", "name": "Low"}"#,
        )
        .unwrap();
        let view = *s.model.elements.iter().find(|(_, e)| matches!(e, Element::PlanView(v) if v.name == "Low")).unwrap().0;
        s.execute("modify", &serde_json::json!({"id": view, "view_range": {"cut": 500}})).unwrap();
        (s, view)
    }

    #[test]
    fn a_plan_view_snaps_to_what_its_own_cut_plane_cuts_not_its_levels() {
        let (s, view) = low();
        let near = P2(4030.0, 20.0);
        // The wall is 1000 tall: the level's plan cuts at 1200, over it, and Low's at 500, through it.
        assert_eq!(snap(&s.model, 100000, near, REACH, &[], false, &Snaps::default()).kind, Kind::Free);
        assert_eq!(snap(&s.model, view, near, REACH, &[], false, &Snaps::default()).kind, Kind::Endpoint);
        let sketch = |view| in_sketch(&s.model, Sketch { view, lines: &[], editing: None }, near, REACH, &[], false, &Snaps::default());
        assert_eq!(sketch(100000).kind, Kind::Free);
        // The outline's corner, where the walls' faces meet, a wall thickness out from the centre lines.
        assert_eq!(sketch(view).kind, Kind::Endpoint);
    }

    #[test]
    fn a_sketch_snaps_to_the_edges_of_an_opening_far_from_its_floors_outer_edge_too() {
        // A 20 m floor with a metre-wide opening at its middle, the cursor 9.5 m from the nearest outer edge.
        let mut s = Session::new();
        s.script(
            r#"floor {"boundary": [[0,0],[20000,0],[20000,20000],[0,20000]], "openings": [[[9500,9500],[10500,9500],[10500,10500],[9500,10500]]]}
               ceiling {"boundary": [[0,0],[20000,0],[20000,20000],[0,20000]], "openings": [[[9500,9500],[10500,9500],[10500,10500],[9500,10500]]]}"#,
        )
        .unwrap();
        let sketch = |p, o: &Snaps| in_sketch(&s.model, Sketch { view: 100000, lines: &[], editing: None }, p, REACH, &[], false, o);
        let f = sketch(P2(9800.0, 10530.0), &Snaps::only(Kind::Nearest));
        assert_eq!((f.kind, f.at), (Kind::Nearest, P2(9800.0, 10500.0)), "{f:?}");
        let f = sketch(P2(10030.0, 10520.0), &Snaps::only(Kind::Midpoint));
        assert_eq!((f.kind, f.at), (Kind::Midpoint, P2(10000.0, 10500.0)), "{f:?}");
        // The opening's corner, as before, and the outer edge, near it.
        assert_eq!(sketch(P2(10520.0, 10530.0), &Snaps::default()).kind, Kind::Endpoint);
        assert_eq!(sketch(P2(5000.0, 30.0), &Snaps::only(Kind::Nearest)).kind, Kind::Nearest);
    }

    #[test]
    fn two_walls_that_meet_snap_where_they_cross() {
        let m = model(r#"wall {"points": [[0,0],[4000,0],[4000,3000]]}"#);
        let f = at(&m, P2(4030.0, 20.0), &[], &Snaps::only(Kind::Intersection));
        assert_eq!((f.kind, f.at), (Kind::Intersection, P2(4000.0, 0.0)));
    }

    #[test]
    fn a_stair_snaps_at_its_corners_and_riser_ends_and_a_wall_at_its_faces() {
        let m = model(
            r#"wall {"points": [[0,0],[6000,0]]}
               stair {"start": [2000, 1000], "angle": 90, "width": 1000}"#,
        );
        let o = Snaps::default();
        let stair = m.elements.iter().find(|(_, e)| matches!(e, Element::Stair(_))).map(|(id, _)| *id);
        // A corner of its foot: the start is its middle, 500 to each side.
        let f = at(&m, P2(1530.0, 1020.0), &[], &o);
        assert_eq!((f.at, f.kind, f.source), (P2(1500.0, 1000.0), Kind::Endpoint, stair));
        // Along its side, far from any corner: on it.
        let f = at(&m, P2(2530.0, 1000.0 + 1234.0), &[P2(4000.0, 1000.0 + 1234.0)], &Snaps { angle: 0.0, ..o });
        assert_eq!(f.kind, Kind::Perpendicular, "{f:?}");
        assert!((f.at.0 - 2500.0).abs() < 1e-6, "{f:?}");
        // Near a wall's face, the face rather than its centre line.
        let half = m.elements.values().find_map(|e| if let Element::Wall(w) = e { Some(m.thickness(w) / 2.0) } else { None }).unwrap();
        let f = at(&m, P2(3234.0, half + 20.0), &[], &o);
        assert_eq!(f.kind, Kind::Nearest);
        assert!((f.at.1 - half).abs() < 1e-6 && (f.at.0 - 3230.0).abs() < 1e-6, "{f:?}");
    }

    #[test]
    fn drafting_a_stair_snaps_to_a_stair_only_at_its_location_line_s_corners() {
        let m = model(
            r#"stair {"start": [2000, 1000], "angle": 90, "width": 1000}
               stair {"start": [8000, 0], "width": 1000, "path": [{"to": [8000, 3000]}, {"to": [11000, 3000], "landing": true}]}"#,
        );
        let o = Snaps { stair_corners: true, ..Snaps::default() };
        // Not the corner of its foot, which the other snaps take…
        assert_eq!(at(&m, P2(1530.0, 1020.0), &[], &Snaps::default()).at, P2(1500.0, 1000.0));
        let f = at(&m, P2(1530.0, 1020.0), &[], &o);
        assert_ne!(f.at, P2(1500.0, 1000.0), "{f:?}");
        // …but its start, on the line it was drawn along, and that line's far end.
        let f = at(&m, P2(2020.0, 1015.0), &[], &o);
        assert_eq!((f.at, f.kind), (P2(2000.0, 1000.0), Kind::Endpoint));
        let st = m.elements.values().find_map(|e| if let Element::Stair(st) = e { Some(st.clone()) } else { None }).unwrap();
        let top = *crate::stairs::line_corners(&m, &st).last().unwrap();
        assert!((top.0 - 2000.0).abs() < 1e-6 && top.1 > 3000.0, "{top:?}");
        let f = at(&m, top + P2(15.0, -10.0), &[], &o);
        assert_eq!((f.at, f.kind), (top, Kind::Endpoint));
        // One drawn along a path: the points it was drawn through.
        for q in [P2(8000.0, 0.0), P2(8000.0, 3000.0), P2(11000.0, 3000.0)] {
            let f = at(&m, q + P2(12.0, 9.0), &[], &o);
            assert_eq!((f.at, f.kind), (q, Kind::Endpoint));
        }
    }

    #[test]
    fn a_section_snaps_to_the_corners_of_a_stair_s_steps() {
        let mut s = Session::new();
        s.script(
            r#"stair {"start": [0, 0], "angle": 0, "width": 1000, "type": "Monolithic 150mm"}
               section {"start": [-1000, 0], "end": [6000, 0], "depth": 2000}"#,
        )
        .unwrap();
        let section = *s.model.elements.iter().find(|(_, e)| matches!(e, Element::Section(_))).unwrap().0;
        let st = s.model.elements.values().find_map(|e| if let Element::Stair(st) = e { Some(st.clone()) } else { None }).unwrap();
        // The nosing of the first tread: a tread along the line from the start, a riser up.
        let (_, each, _) = s.model.flight(&st);
        let along = 1000.0 + crate::stairs::stair(&s.model, &st).runs[0].going();
        let f = snap(&s.model, section, P2(along + 20.0, each - 15.0), REACH, &[], false, &Snaps::default());
        assert_ne!(f.kind, Kind::Free, "{f:?}");
        assert!(f.at.dist(P2(along, each)) < 1.0, "{f:?} {along}");
    }

    #[test]
    fn a_section_has_no_plan_to_snap_to() {
        let mut s = Session::new();
        s.script(
            r#"wall {"points": [[0,0],[4000,0],[4000,3000]]}
               elevation {"facing": "south"}"#,
        )
        .unwrap();
        let elevation = *s.model.elements.iter().find(|(_, e)| matches!(e, Element::Elevation(_))).unwrap().0;
        let sketch = |view, p| in_sketch(&s.model, Sketch { view, lines: &[], editing: None }, p, REACH, &[], false, &Snaps::default());
        assert_eq!(sketch(100000, P2(4030.0, 20.0)).kind, Kind::Endpoint, "the plan has the corner");
        assert_eq!(sketch(elevation, P2(4030.0, 20.0)).kind, Kind::Free, "the elevation looks at it from the side");
        assert_eq!(snap(&s.model, elevation, P2(4030.0, 20.0), REACH, &[], false, &Snaps::default()).kind, Kind::Free);
    }

    #[test]
    fn a_polylines_middles_are_each_segments() {
        use crate::sketch::SketchLine;
        let m = Model::new("Box");
        let lines = [SketchLine::from(Curve::Poly {
            points: vec![P2(0.0, 0.0), P2(4000.0, 0.0), P2(4000.0, 3000.0), P2(0.0, 3000.0)],
            arcs: Vec::new(),
            closed: true,
        })];
        let at = |p: P2| {
            in_sketch(&m, Sketch { view: 100000, lines: &lines, editing: None }, p, REACH, &[], false, &Snaps::only(Kind::Midpoint))
        };
        for (near, middle) in
            [(P2(2030.0, 20.0), P2(2000.0, 0.0)), (P2(4020.0, 1530.0), P2(4000.0, 1500.0)), (P2(2020.0, 3030.0), P2(2000.0, 3000.0))]
        {
            let f = at(near);
            assert_eq!((f.kind, f.at), (Kind::Midpoint, middle), "{f:?}");
        }
    }

    #[test]
    fn the_nearest_chords_are_the_ones_tried_when_there_are_too_many_near() {
        use crate::sketch::SketchLine;
        let m = Model::new("Many");
        // A line of a hundred 10 mm chords, and one across it at 950: more chords near the cursor than are tried.
        let line = Curve::Poly { points: (0..=100).map(|i| P2(f64::from(i) * 10.0, 0.0)).collect(), arcs: Vec::new(), closed: false };
        let lines = [SketchLine::from(line), SketchLine::new(P2(955.0, -500.0), P2(955.0, 500.0))];
        let reach = Reach { point: 800.0, line: 60.0 };
        let f = in_sketch(
            &m,
            Sketch { view: 100000, lines: &lines, editing: None },
            P2(958.0, 4.0),
            reach,
            &[],
            false,
            &Snaps::only(Kind::Intersection),
        );
        assert_eq!((f.kind, f.at), (Kind::Intersection, P2(955.0, 0.0)), "{f:?}");
    }

    #[test]
    fn a_sketch_builds_the_outlines_of_the_nearest_walls_and_no_more_than_it_can_try() {
        // Forty walls 100 mm apart, all within the window of the cursor: more than are tried, which are the nearest.
        let mut s = Session::new();
        for i in 0..40 {
            s.execute("wall", &serde_json::json!({"points": [[0, i * 100], [3000, i * 100]]})).unwrap_or_default();
        }
        let level = s.model.levels()[0].0;
        let before = BUILT.with(std::cell::Cell::get);
        let sk = Sketch { view: level, lines: &[], editing: None };
        in_sketch(&s.model, sk, P2(1500.0, 20.0), REACH, &[], false, &Snaps::default());
        let built = BUILT.with(std::cell::Cell::get) - before;
        assert_eq!(built, MAX_OUTLINES, "{built} outlines built of 40 walls");
    }

    #[test]
    fn a_sketch_in_a_big_plan_snaps_as_quickly_as_it_has_walls_near_it() {
        let m = crate::sample::highrise(20).unwrap();
        let level = m.levels()[0].0;
        // By the service core's corner, where walls of every storey meet.
        let p = P2(18030.0, 12020.0);
        let sk = |_: ()| Sketch { view: level, lines: &[], editing: None };
        let before = BUILT.with(std::cell::Cell::get);
        let f = in_sketch(&m, sk(()), p, REACH, &[], false, &Snaps::default());
        let built = BUILT.with(std::cell::Cell::get) - before;
        let walls = m.elements.values().filter(|e| matches!(e, Element::Wall(_))).count();
        eprintln!("{walls} walls: in_sketch built {built} outlines -> {f:?}");
        assert!(f.kind == Kind::Endpoint && f.at.dist(P2(18000.0, 12000.0)) < 400.0, "a corner of the core's walls: {f:?}");
        // The outlines of the walls near the cursor, not of the hundreds there are.
        assert!(built <= MAX_OUTLINES && built * 10 < walls, "{built} outlines built of {walls} walls");
    }

    #[test]
    fn a_note_a_section_and_a_camera_snap_where_they_are_placed() {
        let mut s = Session::new();
        s.script(
            r#"text {"text": "Note", "at": [1000, 1000], "leader": [2000, 1500]}
               section {"start": [-1000, 3000], "end": [5000, 3000]}
               camera {"eye": [5000, 5000, 1500], "target": [6000, 5000, 1200]}"#,
        )
        .unwrap();
        let o = Snaps::default();
        let text_id = *s.model.elements.iter().find(|(_, e)| matches!(e, Element::Text(_))).unwrap().0;
        let section_id = *s.model.elements.iter().find(|(_, e)| matches!(e, Element::Section(_))).unwrap().0;
        let camera_id = *s.model.elements.iter().find(|(_, e)| matches!(e, Element::View3D(_))).unwrap().0;
        assert_eq!(at(&s.model, P2(1030.0, 1020.0), &[], &o).kind, Kind::Anchor);
        assert_eq!(
            at(&s.model, P2(2030.0, 1520.0), &[], &o),
            Found { at: P2(2000.0, 1500.0), kind: Kind::Anchor, guide: None, source: Some(text_id), face: None }
        );
        assert_eq!(
            at(&s.model, P2(-980.0, 3020.0), &[], &o),
            Found { at: P2(-1000.0, 3000.0), kind: Kind::Anchor, guide: None, source: Some(section_id), face: None }
        );
        assert_eq!(
            at(&s.model, P2(5030.0, 5020.0), &[], &o),
            Found { at: P2(5000.0, 5000.0), kind: Kind::Endpoint, guide: None, source: Some(camera_id), face: None }
        );
        assert_eq!(
            at(&s.model, P2(6030.0, 5020.0), &[], &o),
            Found { at: P2(6000.0, 5000.0), kind: Kind::Endpoint, guide: None, source: Some(camera_id), face: None }
        );
        // The annotation's switch turns its anchors off; endpoints keep the camera's eye and target.
        let off = Snaps { annotation: false, ..o };
        assert_eq!(at(&s.model, P2(1030.0, 1020.0), &[], &off).kind, Kind::Free);
        assert_eq!(at(&s.model, P2(2030.0, 1520.0), &[], &off).kind, Kind::Free);
        assert_eq!(at(&s.model, P2(5030.0, 5020.0), &[], &off).kind, Kind::Endpoint);
        assert_eq!(at(&s.model, P2(1030.0, 1020.0), &[], &Snaps::only(Kind::Anchor)).kind, Kind::Anchor);
        assert_eq!(at(&s.model, P2(5030.0, 5020.0), &[], &Snaps::only(Kind::Anchor)).kind, Kind::Free);
        assert_eq!(at(&s.model, P2(5030.0, 5020.0), &[], &Snaps::only(Kind::Endpoint)).kind, Kind::Endpoint);
        assert_eq!(at(&s.model, P2(1030.0, 1020.0), &[], &Snaps::none()).kind, Kind::Free);
    }

    #[test]
    fn a_dimension_snaps_at_its_line_and_its_stations() {
        let m = model(
            r#"wall {"points": [[0, 0], [0, 4000]]}
               wall {"points": [[4000, 0], [4000, 4000]]}
               dimension {"refs": [[0, 3000], [4000, 3000]], "at": [2000, 5000]}"#,
        );
        let o = Snaps::default();
        let dimension_id = *m.elements.iter().find(|(_, e)| matches!(e, Element::Dimension(_))).unwrap().0;
        assert_eq!(
            at(&m, P2(30.0, 5020.0), &[], &o),
            Found { at: P2(0.0, 5000.0), kind: Kind::Anchor, guide: None, source: Some(dimension_id), face: None }
        );
        assert_eq!(
            at(&m, P2(2000.0, 5010.0), &[], &o),
            Found { at: P2(2000.0, 5000.0), kind: Kind::Anchor, guide: None, source: Some(dimension_id), face: None }
        );
        assert_eq!(
            at(&m, P2(4030.0, 5020.0), &[], &o),
            Found { at: P2(4000.0, 5000.0), kind: Kind::Anchor, guide: None, source: Some(dimension_id), face: None }
        );
        assert_eq!(at(&m, P2(2000.0, 5010.0), &[], &Snaps { annotation: false, ..o }).kind, Kind::Free);
    }

    #[test]
    fn a_tag_snaps_at_its_head_and_where_its_leader_holds() {
        let mut s = Session::new();
        s.script(
            r#"wall {"points": [[0, 1000], [6000, 1000]]}
                   door {"wall": 100002, "offset": 2000}"#,
        )
        .unwrap();
        let door = *s.model.elements.iter().find(|(_, e)| matches!(e, Element::Door(_))).unwrap().0;
        s.execute("tag", &serde_json::json!({"ids": [door], "leader": true})).unwrap();
        let (tag_id, tag) = s
            .model
            .elements
            .iter()
            .find_map(|(&id, e)| match e {
                Element::Tag(t) => Some((id, t)),
                _ => None,
            })
            .expect("the tag the command made");
        let host = s.model.anchor(tag.host).unwrap();
        let head = s.model.tag_head(tag).unwrap().1;
        let o = Snaps::default();
        assert_eq!(
            at(&s.model, host + P2(20.0, 20.0), &[], &o),
            Found { at: host, kind: Kind::Anchor, guide: None, source: Some(tag_id), face: None }
        );
        assert_eq!(
            at(&s.model, head + P2(20.0, 20.0), &[], &o),
            Found { at: head, kind: Kind::Anchor, guide: None, source: Some(tag_id), face: None }
        );
        // Without a leader the place it holds is not drawn, so it is no anchor.
        let mut s = Session::new();
        s.script(
            r#"wall {"points": [[0, 1000], [6000, 1000]]}
                   door {"wall": 100002, "offset": 2000}"#,
        )
        .unwrap();
        let door = *s.model.elements.iter().find(|(_, e)| matches!(e, Element::Door(_))).unwrap().0;
        s.execute("tag", &serde_json::json!({"ids": [door]})).unwrap();
        let host = s.model.anchor(door).unwrap();
        assert_ne!(at(&s.model, host + P2(20.0, 20.0), &[], &o).kind, Kind::Anchor);
    }

    #[test]
    fn a_spot_a_group_and_a_repeating_detail_snap_where_they_are_placed() {
        let mut s = Session::new();
        s.script(
            r#"floor {"boundary": [[0, 0], [6000, 0], [6000, 4000], [0, 4000]]}
               spot {"at": [3000, 2000]}"#,
        )
        .unwrap();
        let member = crate::groups::Member {
            id: 0,
            guid: crate::ids::Guid::default(),
            element: Element::DetailLine(crate::lines::DetailLine {
                order: 0,
                view: crate::ids::Guid::default(),
                ceiling: false,
                curve: Curve::line(P2(0.0, 0.0), P2(0.0, 5.0)),
                style: "Thin Lines".into(),
                insulation: None,
                centre_mark: false,
                cloud: None,
                revision: None,
                mark: String::new(),
                comments: String::new(),
            }),
        };
        s.model_mut().detail_groups.insert("G".into(), crate::groups::GroupType { members: vec![member], ..Default::default() });
        s.model_mut().sync_library();
        s.execute("detail_group", &serde_json::json!({"type": "G", "at": [1000, 1000]})).unwrap();
        s.execute("repeating_detail", &serde_json::json!({"type": "G", "start": [2000, 3000], "end": [4000, 3000], "spacing": 1000}))
            .unwrap();
        let o = Snaps::default();
        let group_id = *s.model.elements.iter().find(|(_, e)| matches!(e, Element::DetailGroup(_))).unwrap().0;
        let repeating_id = *s.model.elements.iter().find(|(_, e)| matches!(e, Element::RepeatingDetail(_))).unwrap().0;
        assert_eq!(at(&s.model, P2(3020.0, 2020.0), &[], &o).kind, Kind::Anchor);
        // The group's origin is its member line's end too: either snaps there.
        let found = at(&s.model, P2(1010.0, 990.0), &[], &o);
        assert_eq!(found.at, P2(1000.0, 1000.0), "{found:?}");
        assert!(found.source == Some(group_id) || crate::groups::group_of(&s.model, found.source.unwrap_or(0)) == Some(group_id));
        assert_eq!(
            at(&s.model, P2(2020.0, 3020.0), &[], &o),
            Found { at: P2(2000.0, 3000.0), kind: Kind::Anchor, guide: None, source: Some(repeating_id), face: None }
        );
        assert_eq!(
            at(&s.model, P2(3020.0, 3020.0), &[], &o),
            Found { at: P2(3000.0, 3000.0), kind: Kind::Anchor, guide: None, source: Some(repeating_id), face: None }
        );
    }

    #[test]
    fn a_camera_on_another_level_has_no_points_here() {
        let mut s = Session::new();
        s.script(
            r#"level {"name": "Roof", "elevation": 3000}
                   camera {"eye": [5000, 5000, 3500], "target": [6000, 5000, 3200]}"#,
        )
        .unwrap();
        assert_eq!(at(&s.model, P2(5030.0, 5020.0), &[], &Snaps::default()).kind, Kind::Free);
        let level = s.model.levels().last().unwrap().0;
        assert_eq!(snap(&s.model, level, P2(5030.0, 5020.0), REACH, &[], false, &Snaps::default()).kind, Kind::Endpoint);
    }

    #[test]
    fn points_snap_to_a_components_plan_corners_edges_and_midpoints() {
        let m = model(
            r#"family {"name": "Box", "types": {"A": {}}, "forms": [{"profile": [[0,0],[1000,0],[1000,600],[0,600]], "to": 600}]}
               component {"family": "Box", "at": [2000, 3000]}"#,
        );
        let o = Snaps::default();
        let f = at(&m, P2(3010.0, 3590.0), &[], &o);
        assert_eq!((f.at, f.kind), (P2(3000.0, 3600.0), Kind::Endpoint));
        let f = at(&m, P2(2510.0, 3004.0), &[], &o);
        assert_eq!((f.at, f.kind), (P2(2500.0, 3000.0), Kind::Midpoint));
        let f = at(&m, P2(2504.0, 3040.0), &[], &Snaps::only(Kind::Nearest));
        assert_eq!(f.kind, Kind::Nearest);
        assert!(f.at.dist(P2(2504.0, 3000.0)) < 1e-6, "{f:?}");
    }

    #[test]
    fn snapping_avoids_the_elements_a_move_carries() {
        let m = model(r#"column {"at": [2000, 3000]}"#);
        let id = *m.elements.iter().find(|(_, e)| matches!(e, Element::Column(_))).unwrap().0;
        let avoid: BTreeSet<Id> = [id].into_iter().collect();
        let f = snap_without(&m, 100000, P2(2010.0, 3010.0), REACH, &[], false, &Snaps::default(), &[], &avoid);
        assert_eq!(f.kind, Kind::Free);
        // Without `avoid` the same point lands on the column's centre.
        assert_eq!(at(&m, P2(2010.0, 3010.0), &[], &Snaps::default()).kind, Kind::Centre);
    }
}
