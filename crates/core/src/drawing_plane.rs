//! Coordinates shared by drawing tools and their commands. A vertical drawing's x is distance
//! along its section line from its start; y is world height, never model northing.
use crate::geom::{self, P2};
use crate::ids::{Guid, Id, Key};
use crate::model::{Element, End, Face, Grid, Line, Model, Reference, Section};

/// The section line a vertical drawing is measured along: a detail's is its parent's, so its annotation keeps the parent's
/// coordinates.
pub(crate) fn section_plane(m: &Model, view: impl Key) -> Option<Section> {
    match m.elements.get(view)? {
        Element::DetailView(d) => match m.elements.get(d.parent)? {
            Element::Section(v) | Element::Elevation(v) => Some(v.clone()),
            _ => None,
        },
        _ => m.section_geometry(view),
    }
}

#[derive(Clone, Copy, Debug)]
pub struct DrawingPlane {
    pub origin: [f64; 3],
    pub right: [f64; 3],
    pub up: [f64; 3],
}

impl DrawingPlane {
    pub fn of(m: &Model, view: impl Key) -> Option<Self> {
        // A drafting view is its own 2D sheet: x and y are its millimetres, the origin where it starts.
        if matches!(m.elements.get(view), Some(Element::DraftingView(_))) {
            return Some(Self { origin: [0.0, 0.0, 0.0], right: [1.0, 0.0, 0.0], up: [0.0, 1.0, 0.0] });
        }
        if let Some(s) = section_plane(m, view) {
            let u = (s.end - s.start).unit();
            Some(Self { origin: [s.start.0, s.start.1, 0.0], right: [u.0, u.1, 0.0], up: [0.0, 0.0, 1.0] })
        } else {
            let level = m.plan_level(view)?;
            Some(Self { origin: [0.0, 0.0, m.elevation(level)], right: [1.0, 0.0, 0.0], up: [0.0, 1.0, 0.0] })
        }
    }

    pub fn vector(self, p: P2) -> [f64; 3] {
        std::array::from_fn(|i| self.right[i] * p.0 + self.up[i] * p.1)
    }

    pub fn point(self, p: P2) -> [f64; 3] {
        let by = self.vector(p);
        std::array::from_fn(|i| self.origin[i] + by[i])
    }

    pub fn project(self, p: [f64; 3]) -> P2 {
        let d: [f64; 3] = std::array::from_fn(|i| p[i] - self.origin[i]);
        P2((0..3).map(|i| d[i] * self.right[i]).sum(), (0..3).map(|i| d[i] * self.up[i]).sum())
    }
}

/// A persistent semantic reference resolved in its owning drawing, for validation, dimensions
/// and picking alike. No mesh edge is replaced by a plan reference or an invented endpoint.
pub fn reference(m: &Model, view: Option<Guid>, r: &Reference) -> Result<Line, String> {
    let Some((view, s)) = view.and_then(|v| section_plane(m, v).map(|s| (v, s))) else { return m.reference_geometry(r) };
    match m.elements.get(r.id) {
        Some(Element::DetailLine(l)) if m.same(l.view, view) => m.reference_geometry(r),
        Some(Element::Level(l)) if r.face == Face::Centre && r.point.is_none() => {
            Ok((P2(0.0, l.elevation), P2(s.start.dist(s.end), l.elevation)))
        }
        Some(Element::Grid(g)) if r.face == Face::Centre && r.point.is_none() => {
            let u = (s.end - s.start).unit();
            if u.dot((g.end - g.start).unit()).abs() > 1e-6 {
                return Err("a grid dimension in a section or elevation needs a grid perpendicular to the view line".into());
            }
            let p = geom::line_intersection(s.start, s.end, g.start, g.end).ok_or("the grid does not cross the view plane")?;
            let x = (p - s.start).dot(u);
            // Where only the model's heights say how tall it is, which nothing here knows, a unit of it.
            let (lo, hi) = grid_stands_in(m, view, g).unwrap_or((0.0, 1.0));
            Ok((P2(x, lo), P2(x, hi)))
        }
        Some(Element::Stair(st)) if r.point.is_none() && r.link.is_none() && matches!(r.face, Face::Stair(_)) => {
            let Face::Stair(line) = r.face else { return Err(MEASURES.into()) };
            crate::stairs::measure::in_section(m, st, line, &s).map_err(|e| format!("stair {}: {e}", m.shown(r.id)))
        }
        // A part of an element's family, and a component's centre lines, which are its family's planes.
        Some(e @ (Element::Component(_) | Element::Door(_) | Element::Window(_)))
            if r.point.is_none() && r.link.is_none() && (r.face.of_family() || matches!(e, Element::Component(_))) =>
        {
            m.family_part_line(Some(view), r.id, r.face)
        }
        Some(e) if r.point.is_none() && r.link.is_none() && seen_edge_on(e) => model_reference(m, &s, r, e),
        _ => Err(MEASURES.into()),
    }
}

/// How far past the lowest and highest heights a section or an elevation shows its grids run, mm.
pub(crate) const GRID_PAST: f64 = 600.0;

/// From how low to how high grid `g` is drawn in a section or an elevation that shows the model from `lo` to `hi`: past both,
/// or, on a scope box, from the box's bottom to its top.
pub(crate) fn grid_stands(m: &Model, g: &Grid, (lo, hi): (f64, f64)) -> (f64, f64) {
    match g.scope_box.and_then(|b| m.elements.get(b)) {
        Some(Element::ScopeBox(b)) => (b.bottom, b.top),
        _ => (lo - GRID_PAST, hi + GRID_PAST),
    }
}

/// [`grid_stands`] in section, elevation or callout `view`; none where that takes the heights of the whole model: for a grid
/// on no scope box, in a view that isn't cropped.
pub(crate) fn grid_stands_in(m: &Model, view: impl Key, g: &Grid) -> Option<(f64, f64)> {
    let boxed = g.scope_box.is_some_and(|b| matches!(m.elements.get(b), Some(Element::ScopeBox(_))));
    let crop = m.section_geometry(view).and_then(|v| v.crop).map(|[lo, hi]| (lo, hi));
    crop.or(boxed.then_some((0.0, 0.0))).map(|shown| grid_stands(m, g, shown))
}

/// What a section's or an elevation's dimension measures to, for an error.
const MEASURES: &str = "section/elevation dimensions support levels, perpendicular grids, detail lines of their own view, and the \
     faces, tops and bottoms of walls, floors, ceilings, columns, doors and windows, stairs' flights and headroom, and the parts of a \
     component's, a door's and a window's family";

/// Whether a section or an elevation measures to element `e`'s own lines.
fn seen_edge_on(e: &Element) -> bool {
    matches!(
        e,
        Element::Wall(_)
            | Element::Floor(_)
            | Element::Ceiling(_)
            | Element::Door(_)
            | Element::Window(_)
            | Element::Column(_)
            | Element::StructuralColumn(_)
    )
}

/// Element `e`'s line `r` as section line `s` sees it, in the view's terms (along the line, and up): its top or bottom,
/// level across as far along the view as the element reaches; or one of its upright lines in plan (a wall's or a column's
/// face or end, a door's or a window's jamb or middle), which the view sees edge on only when it stands square to the view
/// line, as tall as the element.
fn model_reference(m: &Model, s: &Section, r: &Reference, e: &Element) -> Result<Line, String> {
    let u = (s.end - s.start).unit();
    let along = |q: P2| (q - s.start).dot(u);
    let what = format!("{} {}", e.category(), m.shown(r.id));
    let (outline, (bottom, top)) = extent(m, r.id, e).ok_or_else(|| format!("{what} has no shape to measure in this view"))?;
    let xs: Vec<f64> = outline.iter().map(|q| along(*q)).collect();
    let (x0, x1) = (xs.iter().copied().fold(f64::INFINITY, f64::min), xs.iter().copied().fold(f64::NEG_INFINITY, f64::max));
    if !(x0.is_finite() && x1.is_finite() && bottom.is_finite() && top.is_finite()) {
        return Err(format!("{what} has no shape to measure in this view"));
    }
    match r.face {
        Face::Top => Ok((P2(x0, top), P2(x1, top))),
        Face::Bottom => Ok((P2(x0, bottom), P2(x1, bottom))),
        _ => {
            let (a, b) = m.reference_line(r)?;
            if a.dist(b) <= 1e-9 || u.dot((b - a).unit()).abs() > 1e-6 {
                return Err(format!(
                    "{what}'s {} isn't square to the view line, so the view doesn't see it edge on; measure to its top or bottom",
                    face_name(r.face)
                ));
            }
            let x = along(a);
            Ok((P2(x, bottom), P2(x, top)))
        }
    }
}

fn face_name(f: Face) -> &'static str {
    f.name()
}

/// Element `e`'s outline in plan and its bottom and top, as a section or an elevation measures it: none where its height
/// isn't one level line (a sloped or shaped floor, a wall or a column attached to what is over or under it, a profiled
/// wall's), so a dimension never measures a height the view doesn't show.
pub(crate) fn extent(m: &Model, id: Guid, e: &Element) -> Option<(Vec<P2>, (f64, f64))> {
    match e {
        Element::Wall(w) => {
            if w.arc != 0.0 || !w.profile.is_empty() || w.attach_top.is_some() || w.attach_base.is_some() {
                return None;
            }
            Some((crate::walls::outline(m, m.elements.id(id)?), (m.base_z(w), m.top_z(w))))
        }
        Element::Floor(f) => {
            if f.slope != 0.0 || !f.shape.is_empty() {
                return None;
            }
            let top = m.floor_top(f).z;
            Some((f.boundary.clone(), (top - m.floor_depth(f), top)))
        }
        Element::Ceiling(c) => {
            if c.sloped() {
                return None;
            }
            let under = m.elevation(c.level) + c.offset;
            let t = m.types.ceiling.get(&c.type_name).map_or(0.0, |t| t.thickness);
            Some((c.boundary.clone(), (under, under + t)))
        }
        Element::Door(o) | Element::Window(o) => {
            let w = m.wall(o.host).filter(|w| w.arc == 0.0)?;
            let h = crate::walls::hole(m, w, e, o)?;
            let (axis, (ext, int)) = (crate::walls::Axis::of(w), crate::walls::faces(m, w));
            let outline = vec![axis.at(h.s0, ext), axis.at(h.s1, ext), axis.at(h.s1, int), axis.at(h.s0, int)];
            Some((outline, (h.bottom, h.top)))
        }
        Element::Column(_) | Element::StructuralColumn(_) => {
            let col = e.column()?;
            if col.attach_top.is_some() || col.attach_base.is_some() {
                return None;
            }
            Some((m.column_outline(e), m.column_span(e)))
        }
        _ => None,
    }
}

/// The lines of element `id` a section's or an elevation's dimension may take in `view`.
pub fn faces_of(e: &Element) -> &'static [Face] {
    match e {
        Element::Wall(_) => &[Face::Centre, Face::Left, Face::Right, Face::Start, Face::End, Face::Top, Face::Bottom],
        Element::Column(_) | Element::StructuralColumn(_) => {
            &[Face::Centre, Face::Across, Face::Left, Face::Right, Face::Start, Face::End, Face::Top, Face::Bottom]
        }
        Element::Door(_) | Element::Window(_) => &[Face::Centre, Face::Start, Face::End, Face::Top, Face::Bottom],
        Element::Floor(_) | Element::Ceiling(_) => &[Face::Top, Face::Bottom],
        _ => &[Face::Centre],
    }
}

/// References available on an already-visible picked element. Datum ends are display extents,
/// not stable model points, so only detail curves offer endpoint references.
pub fn references(m: &Model, view: Guid, id: impl Key) -> Vec<(Reference, Line)> {
    let id = m.guid(id);
    if matches!(m.elements.get(id), Some(Element::Component(_))) {
        return m.component_plane_lines(Some(view), id).into_iter().map(|(face, l)| (Reference::line(id, face), l)).collect();
    }
    let faces = m.elements.get(id).map_or(&[Face::Centre][..], faces_of);
    let mut refs: Vec<Reference> = faces.iter().map(|f| Reference::line(id, *f)).collect();
    // A wall's core's and layers' lines, which a section across it sees edge on.
    if let Some(Element::Wall(w)) = m.elements.get(id) {
        refs.extend(crate::walls::layer_references(m, w).into_iter().map(|f| Reference::line(id, f)));
    }
    // A stair's flights and its headroom.
    if let Some(Element::Stair(st)) = m.elements.get(id) {
        refs = crate::stairs::measure::lines(m, st).into_iter().map(|l| Reference::line(id, Face::Stair(l))).collect();
    }
    if matches!(m.elements.get(id), Some(Element::DetailLine(_))) {
        refs.extend([End::Start, End::End].map(|point| Reference { id, face: Face::Centre, point: Some(point), link: None }));
    }
    refs.into_iter().filter_map(|r| Some((r, reference(m, Some(view), &r).ok()?))).collect()
}

/// What a click at `p` over element `id` takes in `view` for a dimension with `refs`, then what Tab steps through after it:
/// its lines parallel to the first line picked, and a detail line's ends, within `near`; of a wall, every one across it. As in
/// a plan, over a wall the click takes the line `prefer` names, however near another is, but for its top or its bottom right
/// under the pointer; and a line the dimension has already, right under the pointer, which it takes out.
pub fn picks(m: &Model, view: Guid, id: impl Key, p: P2, near: f64, refs: &[Reference], prefer: crate::dims::Prefer) -> Vec<Reference> {
    let id = m.guid(id);
    let first = refs.iter().find(|r| r.point.is_none()).and_then(|r| reference(m, Some(view), r).ok());
    let parallel = |(a, b): Line| first.is_none_or(|(c, d)| geom::parallel(a, b, c, d));
    let away = |r: &Reference, (a, b): Line| {
        if r.point.is_some() { p.dist(a) } else { geom::dist_to_segment(p, a, b).min((p - a).cross((b - a).unit()).abs()) }
    };
    let wall = m.wall(id).is_some();
    let mut found: Vec<(Reference, f64)> = references(m, view, id)
        .into_iter()
        .filter(|(r, l)| r.point.is_some() || parallel(*l))
        .map(|(r, l)| (r, away(&r, l)))
        .filter(|(_, d)| wall || *d <= near)
        .collect();
    // A detail line's ends before its line, as near.
    found.sort_by(|x, y| x.1.total_cmp(&y.1).then(y.0.point.is_some().cmp(&x.0.point.is_some())));
    let level = found.iter().find(|(r, d)| matches!(r.face, Face::Top | Face::Bottom) && *d <= near / 2.0);
    let named = || {
        let lines = prefer.faces().iter().map(|f| Reference::line(id, *f)).filter(|_| wall);
        let lines = lines.filter_map(|r| Some((r, reference(m, Some(view), &r).ok().filter(|l| parallel(*l))?)));
        lines.map(|(r, l)| (r, away(&r, l))).min_by(|x, y| x.1.total_cmp(&y.1))
    };
    let pick = level.copied().or_else(named).or_else(|| found.first().copied().filter(|(_, d)| *d <= near));
    let held = refs
        .iter()
        .filter(|r| r.id == id && r.point.is_none())
        .filter_map(|r| Some((*r, away(r, reference(m, Some(view), r).ok()?))))
        .filter(|(_, d)| *d <= near / 2.0 && pick.is_none_or(|(r, far)| r.point.is_none() && *d <= far + 1e-6))
        .min_by(|x, y| x.1.total_cmp(&y.1));
    let Some((pick, _)) = held.or(pick) else { return Vec::new() };
    // Two lines in one place are one: the click's.
    let at = reference(m, Some(view), &pick).ok();
    let same = |r: &Reference| {
        *r == pick
            || r.point.is_none()
                && pick.point.is_none()
                && at
                    .zip(reference(m, Some(view), r).ok())
                    .is_some_and(|((a, b), (c, d))| geom::parallel(a, b, c, d) && (c - a).cross((b - a).unit()).abs() <= 1e-6)
    };
    std::iter::once(pick).chain(found.iter().map(|(r, _)| *r).filter(|r| !same(r))).collect()
}

/// The lines a point snaps to in section or elevation `view`, in its terms: the levels across it, the grids square to it,
/// and the faces, tops and bottoms of `hovered`, the model element under the cursor, as far as each reaches. A point lands
/// on their ends, middles and crossings (a floor's top on a wall's face) as on a plan's.
pub fn snap_lines(m: &Model, view: impl Key, hovered: Option<Id>) -> Vec<Line> {
    let view = m.guid(view);
    if section_plane(m, view).is_none() {
        return Vec::new();
    }
    let lookup = m.lookup();
    let datums = m.levels().into_iter().map(|(id, _)| id).chain(lookup.grids());
    let mut lines: Vec<Line> = datums.filter_map(|id| reference(m, Some(view), &Reference::line(m.guid(id), Face::Centre)).ok()).collect();
    // A grid's line, where it is one point high, stands from the lowest level to the highest.
    let heights: Vec<f64> = m.levels().iter().map(|(_, l)| l.elevation).collect();
    let (lo, hi) = (heights.iter().copied().fold(0.0, f64::min), heights.iter().copied().fold(0.0, f64::max));
    for l in &mut lines {
        if (l.1.1 - l.0.1 - 1.0).abs() < 1e-9 && l.0.0 == l.1.0 {
            *l = (P2(l.0.0, lo - 1000.0), P2(l.0.0, hi + 1000.0));
        }
    }
    if let Some(h) = hovered {
        lines.extend(references(m, view, h).into_iter().filter(|(r, _)| r.point.is_none()).map(|(_, l)| l));
    }
    lines
}

/// Where a point picked at `p` lands in section or elevation `view`: on what the view draws of its own (its detail lines,
/// regions, notes, spots and dimensions: [`crate::snap::snap`]), and on [`snap_lines`], with the same switches, guides and
/// order as a plan's.
#[allow(clippy::too_many_arguments)]
pub fn snap(
    m: &Model,
    view: Id,
    hovered: Option<Id>,
    p: P2,
    reach: crate::snap::Reach,
    from: &[P2],
    square: bool,
    o: &crate::snap::Snaps,
) -> crate::snap::Found {
    crate::snap::snap_with(m, view, p, reach, from, square, o, &snap_lines(m, view, hovered))
}
