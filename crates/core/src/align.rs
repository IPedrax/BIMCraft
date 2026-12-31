//! Plan alignment: the actual straight edges and axes that can be picked, and the rigid motion
//! that puts one on another. These are independent of dimension references and their face names.

use crate::curves::Curve;
use crate::geom::{self, P2};
use crate::model::{Element, Id, Line, Model, TOL, heading};

fn path(points: &[P2], closed: bool) -> Vec<Line> {
    points.windows(2).map(|w| (w[0], w[1])).chain(closed.then(|| points.last().copied().zip(points.first().copied())).flatten()).collect()
}

/// The real straight segments of a curve, without substituting chords for arcs or splines.
pub fn curve_lines(c: &Curve) -> Vec<Line> {
    match c {
        Curve::Poly { points, arcs, closed } => path(points, *closed)
            .into_iter()
            .enumerate()
            .filter(|(i, _)| arcs.get(*i).copied().unwrap_or(0.0) == 0.0)
            .map(|(_, line)| line)
            .collect(),
        // Curves are not approximated by pickable straight chords.
        _ => Vec::new(),
    }
}

fn axes(at: P2, angle: f64, half: f64) -> Vec<Line> {
    [heading(angle), heading(angle + 90.0)].into_iter().map(|u| (at - u * half, at + u * half)).collect()
}

/// Element `id`'s straight plan edges and reference axes. No lines for view metadata or for a
/// curved edge that cannot be made coincident with a straight reference.
pub fn lines(m: &Model, id: Id) -> Vec<Line> {
    let Some(e) = m.elements.get(id) else { return Vec::new() };
    let refs = m.reference_lines(id);
    let out = if !refs.is_empty() { refs.into_iter().map(|(_, l)| l).collect() } else { element_lines(m, e) };
    out.into_iter().filter(|(a, b)| a.dist(*b) > TOL).collect()
}

pub(crate) fn element_lines(m: &Model, e: &Element) -> Vec<Line> {
    if let Some(sketch) = e.sketch().filter(|s| !s.is_empty()) {
        return sketch.iter().filter(|l| !l.invisible).flat_map(|l| curve_lines(&l.curve)).collect();
    }
    match e {
        // Its sides lie on its walls' faces, which are aligned to instead.
        Element::DormerCut(_) => Vec::new(),
        Element::Column(c) | Element::StructuralColumn(c) | Element::Footing(c) => {
            let Some((width, depth, round)) = m.column_size(e) else { return Vec::new() };
            let mut out = if round { Vec::new() } else { path(&m.column_finished_outline(e, None), true) };
            out.extend(axes(c.at, c.angle, width.max(depth) / 2.0));
            out
        }
        Element::Curb(crate::model::Run { curb: Some(_), .. }) => crate::site::curb::Swept::of(m, e).map_or_else(Vec::new, |b| {
            let mut out: Vec<Line> = b.rings().iter().flat_map(|ring| path(ring, true)).collect();
            out.extend(b.lines());
            out
        }),
        crate::model::run_arm!(r) => {
            let mut out = m.run_geom(e).map_or_else(Vec::new, |g| {
                if g.vertical() && g.round {
                    axes(r.start, 0.0, g.width / 2.0)
                } else if matches!(e, Element::Beam(_)) && m.member_clad(e, None) {
                    path(&m.beam_finished_footprint(e, None), true)
                } else if r.curve.bow.is_some_and(|b| !b.upright) {
                    // Bowed in plan, it has no straight side to line up with: only its ends' line.
                    Vec::new()
                } else {
                    path(&m.run_footprint(e), true)
                }
            });
            out.push((r.start, r.end));
            out
        }
        Element::Truss(t) => vec![(t.start, t.end)],
        Element::FramingMember(mb) => vec![(P2(mb.start[0], mb.start[1]), P2(mb.end[0], mb.end[1]))],
        Element::FramingSystem(sys) => sys.path.map(|[a, b]| (a, b)).into_iter().collect(),
        // Its place along its gutter.
        Element::Downspout(d) => axes(d.at, 0.0, 100.0),
        // It goes where its members do.
        Element::Connection(_) => Vec::new(),
        Element::Component(c) => {
            let mut out: Vec<Line> = m.component_pieces(c).into_iter().filter(|p| !p.round).flat_map(|p| path(&p.outline, true)).collect();
            out.extend(axes(c.at, c.angle, 100.0));
            out
        }
        // A shared nested instance (T6b): the outlines of its own solids.
        Element::Nested(n) => m.nested_pieces(n).into_iter().filter(|p| !p.round).flat_map(|p| path(&p.outline, true)).collect(),
        // An upright one, its line; one that isn't upright has no line in plan.
        Element::RefPlane(p) if p.upright() => vec![(P2(p.start[0], p.start[1]), P2(p.end[0], p.end[1]))],
        Element::RefPlane(_) => Vec::new(),
        Element::Floor(f) => std::iter::once(&f.boundary).chain(&f.openings).flat_map(|r| path(r, true)).collect(),
        Element::Ceiling(c) => std::iter::once(&c.boundary).chain(&c.openings).flat_map(|r| path(r, true)).collect(),
        Element::Roof(r) => {
            std::iter::once(m.roof_outline(r)).chain(r.courtyards.clone()).chain(r.holes().cloned()).flat_map(|r| path(&r, true)).collect()
        }
        Element::Shaft(s) => path(&s.boundary, true),
        Element::Mass(ms) => path(&ms.boundary, true),
        Element::Toposolid(t) => path(&t.boundary, true),
        Element::Soffit(so) => std::iter::once(&so.boundary).chain(&so.openings).flat_map(|r| path(r, true)).collect(),
        Element::Toposurface(t) => t.edges().iter().flat_map(|r| path(r, true)).collect(),
        Element::DetailLine(l) => curve_lines(&l.curve),
        Element::FilledRegion(r) => r.sketch.iter().filter(|l| !l.invisible).flat_map(|l| curve_lines(&l.curve)).collect(),
        // A group's members are elements of their own, with their own lines.
        Element::DetailGroup(_) | Element::ModelGroup(_) | Element::Array(_) => Vec::new(),
        Element::RepeatingDetail(r) => r.members(m).iter().flat_map(|e| element_lines(m, e)).collect(),
        Element::Stair(_) | Element::Ramp(_) => crate::stairs::layout(m, e).map_or_else(Vec::new, |l| {
            l.runs.iter().flat_map(|r| path(&r.ring(), true)).chain(l.pads.iter().flat_map(|p| path(&p.ring, true))).collect()
        }),
        Element::Railing(r) => path(&crate::stairs::railing(m, r).iter().map(|(p, _)| *p).collect::<Vec<_>>(), false),
        Element::RoomSeparator(r) => vec![(r.start, r.end)],
        Element::AreaLine(l) => curve_lines(&l.curve),
        Element::PropertyLine(pl) => geom::ring_edges(&pl.points).collect(),
        Element::PlantingArea(a) => geom::ring_edges(&a.boundary).collect(),
        Element::Hedge(h) => path(&h.line, false),
        Element::Creeper(x) => x.plan(m).iter().flat_map(|r| path(r, true)).collect(),
        // Its outline's edges, which another element lines up with and which line up with another.
        Element::RevisionCloud(_) => vec![],
        Element::ScopeBox(b) => geom::ring_edges(&b.outline).collect(),
        Element::Section(s) | Element::Elevation(s) => vec![(s.start, s.end)],
        Element::Text(n) => axes(n.at, n.angle, m.text_types.get(&n.type_name).map_or(crate::model::NOTE_SIZE, |t| t.size)),
        Element::PointCloud(p) => axes(p.at, p.angle, 100.0),
        Element::Link(l) => axes(l.at, l.angle, 100.0),
        // Its edges, square to the plan.
        Element::Image(im) => im.corners(m).map_or(Vec::new(), |c| path(&c, true)),
        Element::CadImport(ci) => {
            let Some(cad) = m.cads.get(&ci.cad) else { return Vec::new() };
            let place = crate::model::cad_place(ci);
            cad.dxf()
                .entities
                .iter()
                .filter(|e| cad.shows(e, &ci.hidden))
                .filter(|e| {
                    matches!(e.shape, crate::dxf::Shape::Line(..) | crate::dxf::Shape::Polyline { .. } | crate::dxf::Shape::Fill { .. })
                })
                .flat_map(|e| crate::cad::paths(&e.shape))
                .flat_map(|(pts, closed)| path(&pts, closed))
                .map(|(a, b)| (place(a), place(b)))
                .collect()
        }
        // These have stable references above, or no location in a plan.
        Element::Wall(_)
        | Element::Door(_)
        | Element::Window(_)
        | Element::Grid(_)
        | Element::Level(_)
        | Element::Dimension(_)
        | Element::Dimension3D(_)
        | Element::Area(_)
        | Element::Sheet(_)
        | Element::Viewport(_)
        | Element::Schedule(_)
        | Element::PanelSchedule(_)
        | Element::RebarDetail(_)
        | Element::ColumnSchedule(_)
        | Element::Table(_)
        | Element::GraphicLegend(_)
        | Element::ProjectInfo(_)
        | Element::UnplacedRoom(_)
        | Element::View3D(_)
        | Element::PlanView(_)
        | Element::DraftingView(_)
        | Element::DetailView(_) => Vec::new(),
        Element::Room(_)
        | Element::Spot(_)
        | Element::Tag(_)
        | Element::Rebar(_)
        | Element::Part(_)
        | Element::Circuit(_)
        | Element::Annotation(_)
        | Element::NorthArrow(_) => Vec::new(),
    }
}

/// The nearest alignment edge/axis, and its distance from the cursor in model millimetres.
pub fn nearest(m: &Model, id: Id, at: P2) -> Option<(Line, f64)> {
    lines(m, id).into_iter().map(|l| (l, geom::dist_to_segment(at, l.0, l.1))).min_by(|a, b| a.1.total_cmp(&b.1))
}

/// Align a draft sketch's picked curve, keeping its identity and the endpoints joined to it.
/// `fixed` is the sketch reference, when there is one: that curve stays where it was. The
/// returned draft is validated before the caller replaces any lines; Finish still solves its loops.
pub fn sketch_lines(
    lines: &[crate::sketch::SketchLine],
    target: usize,
    reference: Line,
    line: Line,
    fixed: Option<usize>,
) -> Result<Vec<crate::sketch::SketchLine>, String> {
    if fixed == Some(target) {
        return Err("align: pick a different sketch line to align".into());
    }
    let before = lines.get(target).ok_or_else(|| "align: the sketch line no longer exists".to_string())?;
    let placement = Placement::onto(reference, line)?;
    let moved = before.map(|q| placement.map(q));
    let junctions = [(before.start(), moved.start()), (before.end(), moved.end())];
    let mut out = lines.to_vec();
    for (i, l) in out.iter_mut().enumerate() {
        if i == target {
            *l = moved.clone();
        } else if fixed != Some(i) && !before.curve.is_closed() {
            match &mut l.curve {
                Curve::Poly { points, .. } | Curve::Fit { points, .. } | Curve::Spline { control: points, .. } => {
                    // Read each old point once: a new endpoint can coincide with another old one.
                    for p in points {
                        if let Some((_, to)) = junctions.iter().find(|(from, _)| from.dist(*p) <= TOL) {
                            *p = *to;
                        }
                    }
                }
                curve if !curve.is_closed() => {
                    let old = curve.clone();
                    for (from, to) in junctions {
                        if old.start().dist(from) <= TOL || old.end().dist(from) <= TOL {
                            *curve = curve.moved(from, to);
                        }
                    }
                }
                _ => {}
            }
        }
        l.curve.check("align")?;
    }
    Ok(out)
}

/// A turn around the target line's midpoint, then the shortest translation onto the reference.
/// Parallel lines pointing in opposite directions do not cause a half turn.
pub struct Placement {
    pub(crate) about: P2,
    pub angle: f64,
    pub(crate) by: P2,
}

impl Placement {
    pub fn new(reference: Line, line: Line) -> Result<Self, String> {
        if reference.0.dist(reference.1) <= 1e-6 || line.0.dist(line.1) <= 1e-6 {
            return Err("align: a reference or target line has no length".into());
        }
        let (u, v) = ((reference.1 - reference.0).unit(), (line.1 - line.0).unit());
        let angle = (v.cross(u).atan2(v.dot(u)).to_degrees() + 90.0).rem_euclid(180.0) - 90.0;
        let about = (line.0 + line.1) * 0.5;
        let n = u.perp();
        Ok(Self { about, angle, by: n * (reference.0 - about).dot(n) })
    }

    /// The Family Editor's Align of a line that turns: about where it crosses the reference when it reaches it there, else
    /// about its end nearer the crossing, then slid square onto the reference. Already parallel, it only slides.
    pub(crate) fn onto(reference: Line, line: Line) -> Result<Self, String> {
        let mut p = Self::new(reference, line)?;
        let (u, v) = ((reference.1 - reference.0).unit(), line.1 - line.0);
        let across = v.cross(u);
        if across.abs() > 1e-12 {
            // Along the line from its start to the reference's line, as a share of its length.
            let s = (reference.0 - line.0).cross(u) / across;
            p.about = line.0 + v * s.clamp(0.0, 1.0);
            let n = u.perp();
            p.by = n * (reference.0 - p.about).dot(n);
        }
        Ok(p)
    }

    /// Apply the motion in model coordinates before any rounding for storage.
    pub fn point(&self, q: P2) -> P2 {
        let (s, c) = self.angle.to_radians().sin_cos();
        let d = q - self.about;
        self.about + P2(d.0 * c - d.1 * s, d.0 * s + d.1 * c) + self.by
    }

    pub(crate) fn map(&self, q: P2) -> P2 {
        crate::commands::micron(self.point(q))
    }
}
