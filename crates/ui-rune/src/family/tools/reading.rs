//! What a tool reads of the view shown (slice 6): the made view and the family it was made of, with the points a click lands on, the axis
//! Mirror - Pick Axis takes under the pointer, what Offset takes there, what of the selection the view shows, and the marks a tool lays over
//! the view (`marks`, in the canvas's points: what the window draws, so it is tested with no window). Egui's `views.rs` does the same inside
//! its painting; here the read is a function of the document.

use std::collections::BTreeMap;

use bimcraft_core::family::views::{self as fv, Which};
use bimcraft_core::family::{Family, Val};
use bimcraft_core::geom::{P2, dist_to_segment};
use bimcraft_core::render::View;
use bimcraft_core::units::Units;

use super::modify::{OffsetHit, Space, Tool, delta, offset_line, preview_map, snap_to};
use super::{Hand, measure};
use crate::family::FamilyDoc;
use crate::family::select::{Picked, Pt, plane_trace};
use crate::family::views::Made;
use crate::lang::t;

/// How far a click reaches, in points.
const REACH: f64 = 6.0;

/// The view shown as a tool reads it: the made view, the family the document holds (what an edit changes), its values for the type
/// previewed, and the view's way into the family's axes.
pub struct Reading<'a> {
    pub made: &'a Made,
    pub family: &'a Family,
    pub values: BTreeMap<String, Val>,
    pub which: Which,
    pub view: View,
    pub space: Space,
}

impl<'a> Reading<'a> {
    /// None until the view is made, or when the family has no values for the type previewed.
    pub fn of(doc: &'a FamilyDoc) -> Option<Reading<'a>> {
        let made = doc.views.current()?;
        let family = doc.family()?;
        let values = family.values(&doc.preview_type(), &BTreeMap::new()).ok()?;
        Some(Reading { made, family, values, which: made.which, view: made.lines.view, space: Space::of(&made.staged, made.which) })
    }

    /// The point `p` of the canvas as the view's millimetres.
    pub fn mm(&self, p: Pt) -> P2 {
        self.view.mm(p)
    }

    pub fn px(&self, q: P2) -> Pt {
        self.view.px(q)
    }

    /// How far a click reaches, in the view's millimetres.
    fn reach(&self) -> f64 {
        REACH / self.view.scale.max(1e-9)
    }

    /// The first stroke the view draws `p` with, as a line of the view's mm: none for a point, which has no way.
    fn first_line(&self, p: Picked) -> Option<(P2, P2)> {
        let [a, b] = *self.made.scene().pieces(p).first()?;
        let (a, b) = (self.mm(a), self.mm(b));
        (a.dist(b) > 1e-6).then_some((a, b))
    }

    /// The planes' and lines' traces a Modify tool's points and Measure's snap to, as the view's mm: where they are, as egui's
    /// `snap_targets` has them, not what the view draws of them, which is a plane's name too and would pull a click onto a letter.
    fn traces(&self) -> Vec<(P2, P2)> {
        let st = &self.made.staged;
        let planes = self.made.family.planes.iter().filter_map(|p| plane_trace(st, self.which, &p.frame()));
        let lines = self.made.family.lines.iter().map(|l| (st.to_view(self.which, l.start), st.to_view(self.which, l.end)));
        planes.chain(lines).collect()
    }

    /// The point `p` of the canvas as a Modify tool's or Measure's click takes it: onto the references near it.
    pub fn snapped(&self, p: Pt) -> P2 {
        snap_to(self.mm(p), &self.traces(), self.reach())
    }

    /// The axis Mirror - Pick Axis would take under `p`: a reference plane's trace, a reference line, or a form's edge as the view draws it.
    pub fn axis_at(&self, p: Pt) -> Option<(P2, P2)> {
        let scene = self.made.scene();
        if let Some(g) = scene.planes_under(p).first() {
            return self.first_line(Picked::Plane(*g));
        }
        let (q, reach) = (self.mm(p), self.reach());
        let st = &self.made.staged;
        if let Some(l) = st.line_at(self.which, q, reach).and_then(|i| self.made.family.lines.get(i)) {
            let (a, b) = (st.to_view(self.which, l.start), st.to_view(self.which, l.end));
            return (a.dist(b) > 1e-6).then_some((a, b));
        }
        let mut best: Option<(f64, (P2, P2))> = None;
        for i in 0..self.made.family.forms.len() {
            for (a, b) in fv::outline_edges(&self.made.family, &self.made.values, st, self.which, i) {
                let d = dist_to_segment(q, a, b);
                if d <= reach && a.dist(b) > 1e-6 && best.is_none_or(|(e, _)| d < e) {
                    best = Some((d, (a, b)));
                }
            }
        }
        best.map(|(_, edge)| edge)
    }

    /// What Offset takes under `p`: a reference line, or a plane of the family's own, with its trace; or why not.
    pub fn offset_at(&self, p: Pt) -> OffsetHit {
        let scene = self.made.scene();
        let (q, reach) = (self.mm(p), self.reach());
        let st = &self.made.staged;
        if let Some(l) = st.line_at(self.which, q, reach).and_then(|i| self.made.family.lines.get(i)) {
            return Some(Ok((Picked::Line(l.guid), (st.to_view(self.which, l.start), st.to_view(self.which, l.end)))));
        }
        if let Some(g) = scene.planes_under(p).first() {
            if !self.made.family.planes.iter().any(|x| x.guid == *g && !x.datum()) {
                return Some(Err(t("A datum stays where it is: offset a reference plane of the family's own.").to_string()));
            }
            return self.first_line(Picked::Plane(*g)).map(|trace| Ok((Picked::Plane(*g), trace)));
        }
        fv::form_at(&self.made.family, &self.made.values, st, self.which, q)
            .map(|_| Err(t("Offset takes reference planes and reference lines: edit a form's sketch to offset its lines.").to_string()))
    }

    /// What of `items` the view shows: not a form Temporary Hide hides, and a symbol only in a plan.
    pub fn shown(&self, items: &[Picked]) -> Vec<Picked> {
        let plan = matches!(self.which, Which::Plan | Which::Ceiling);
        items
            .iter()
            .copied()
            .filter(|p| match p {
                Picked::Form(i) => !self.made.hidden.get(*i).copied().unwrap_or(false),
                Picked::Symbol(_) => plan,
                _ => true,
            })
            .collect()
    }

    /// The middle of what `items` are drawn with: the box round their pieces, a dimension left out (it turns nothing).
    pub fn centre(&self, items: &[Picked]) -> Option<P2> {
        let scene = self.made.scene();
        let pts: Vec<P2> = items
            .iter()
            .filter(|p| !matches!(p, Picked::Dimension(_)))
            .flat_map(|p| scene.pieces(*p))
            .flatten()
            .map(|pt| self.mm(pt))
            .collect();
        let lo = pts.iter().copied().reduce(|a, p| P2(a.0.min(p.0), a.1.min(p.1)))?;
        let hi = pts.iter().copied().reduce(|a, p| P2(a.0.max(p.0), a.1.max(p.1)))?;
        Some(P2((lo.0 + hi.0) / 2.0, (lo.1 + hi.1) / 2.0))
    }
}

/// What a tool lays over the view, in the canvas's points: points marked with a ring, lines drawn, the selection where a click would put
/// it (`ghosts`), the squares at a ruler's ends, and the ruler's reading with where it stands.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Marks {
    pub dots: Vec<Pt>,
    pub lines: Vec<[Pt; 2]>,
    pub ghosts: Vec<[Pt; 2]>,
    pub squares: Vec<Pt>,
    pub label: Option<(Pt, String)>,
}

impl Marks {
    pub fn is_empty(&self) -> bool {
        self.dots.is_empty() && self.lines.is_empty() && self.ghosts.is_empty() && self.squares.is_empty() && self.label.is_none()
    }
}

fn finite(p: Pt) -> bool {
    p.0.is_finite() && p.1.is_finite()
}

/// What the tool in hand, or the drag held, lays over the view shown.
pub fn marks(doc: &FamilyDoc, units: Units) -> Marks {
    let mut out = Marks::default();
    let Some(r) = Reading::of(doc) else { return out };
    let tools = &doc.tools;
    let scene = r.made.scene();
    let shift = tools.shift;
    let pointer = tools.pointer.filter(|p| finite(*p));
    // A selection ghosted through `map`, in the view's mm.
    let ghost = |out: &mut Marks, items: &[Picked], map: &dyn Fn(P2) -> P2| {
        for p in items {
            for [a, b] in scene.pieces(*p) {
                out.ghosts.push([r.px(map(r.mm(a))), r.px(map(r.mm(b)))]);
            }
        }
    };
    // The selection being dragged, where the pointer has it.
    if let Some(d) = &tools.moving {
        if finite(d.from) && finite(d.to) {
            let by = delta(r.mm(d.from), r.mm(d.to), shift);
            ghost(&mut out, &d.items, &|q| q + by);
        }
        return out;
    }
    match &tools.hand {
        Some(Hand::Modify(tool)) => {
            let tool = match *tool {
                Tool::Rotate { centre: None, start, placing } => {
                    Tool::Rotate { centre: r.centre(&r.shown(doc.selection.items())), start, placing }
                }
                other => other,
            };
            let o = &tools.options;
            let hover = pointer.map(|p| if matches!(tool, Tool::Offset) { r.mm(p) } else { r.snapped(p) });
            let axis = if matches!(tool, Tool::Mirror { draw: false, .. }) { pointer.and_then(|p| r.axis_at(p)) } else { None };
            let line = |out: &mut Marks, a: P2, b: P2| out.lines.push([r.px(a), r.px(b)]);
            match tool {
                Tool::Move { from: Some(a), .. } => {
                    out.dots.push(r.px(a));
                    if let Some(h) = hover {
                        line(&mut out, a, a + delta(a, h, shift || o.constrain));
                    }
                }
                Tool::Rotate { centre: Some(c), start, placing: false } => {
                    out.dots.push(r.px(c));
                    if let Some(s) = start {
                        line(&mut out, c, s);
                    }
                    if let Some(h) = hover {
                        line(&mut out, c, h);
                    }
                }
                Tool::Mirror { draw: true, start: Some(a) } => {
                    if let Some(h) = hover {
                        line(&mut out, a, if shift { bimcraft_core::snap::orthogonal_step(a, h).0 } else { h });
                    }
                }
                Tool::Mirror { draw: false, .. } => {
                    if let Some((a, b)) = axis {
                        line(&mut out, a, b);
                    }
                }
                Tool::Scale { origin: Some(c), first } => {
                    out.dots.push(r.px(c));
                    if let Some(f) = first {
                        line(&mut out, c, f);
                    }
                }
                Tool::Offset => {
                    let distance = units.parse(&tools.offset.text).filter(|d| d.is_finite() && *d > 0.0);
                    let hit = pointer.and_then(|p| r.offset_at(p));
                    if let (Some(h), Some(distance), Some(Ok((_, trace)))) = (hover, distance, hit)
                        && let Some((a, b)) = offset_line(trace, h, distance)
                    {
                        line(&mut out, a, b);
                    }
                }
                _ => {}
            }
            if let Some(h) = hover
                && let Some(map) = preview_map(&tool, o, &tools.factor.text, h, shift, axis)
            {
                ghost(&mut out, &r.shown(doc.selection.items()), map.as_ref());
            }
        }
        Some(Hand::Datum { first: Some(a), .. }) => {
            out.dots.push(r.px(*a));
            if let Some(p) = pointer {
                let at = r.mm(p);
                let to = if shift { bimcraft_core::snap::orthogonal_step(*a, at).0 } else { at };
                out.lines.push([r.px(*a), r.px(to)]);
            }
        }
        Some(Hand::Measure(m)) => {
            if let (Some(a), Some(p)) = (m.first, pointer) {
                let at = r.snapped(p);
                let to = if shift { bimcraft_core::snap::orthogonal_step(a, at).0 } else { at };
                out.lines.push([r.px(a), r.px(to)]);
            }
            if let Some((a, b, _)) = m.laid.filter(|l| l.2 == r.which) {
                let (pa, pb) = (r.px(a), r.px(b));
                out.lines.push([pa, pb]);
                out.squares.extend([pa, pb]);
                // Beside the ruler, on its upper side, clear of it whatever its slope.
                let (dx, dy) = (pb.0 - pa.0, pb.1 - pa.1);
                let len = dx.hypot(dy).max(1e-3);
                let (mut nx, mut ny) = (-dy / len, dx / len);
                if ny > 0.0 {
                    (nx, ny) = (-nx, -ny);
                }
                let at = ((pa.0 + pb.0) / 2.0 + nx * 16.0, (pa.1 + pb.1) / 2.0 + ny * 16.0);
                if finite(at) {
                    out.label = Some((at, measure::read(&bimcraft_core::snap::ruler(a, b), units)));
                }
            }
        }
        Some(Hand::Paste(p)) => {
            if let (Some(pt), Some(fam)) = (pointer, doc.family())
                && let Some([lo, hi]) = super::clip::extent(fam, &r.values, &p.clip, &r.made.staged, r.which)
            {
                let mid = P2((lo.0 + hi.0) / 2.0, (lo.1 + hi.1) / 2.0);
                let by = r.mm(pt) - mid;
                let corners = [P2(lo.0, lo.1), P2(hi.0, lo.1), P2(hi.0, hi.1), P2(lo.0, hi.1)].map(|c| r.px(c + by));
                for k in 0..4 {
                    out.ghosts.push([corners[k], corners[(k + 1) % 4]]);
                }
            }
        }
        Some(Hand::Component { .. }) => {
            if let Some(p) = pointer {
                out.dots.push(p);
            }
        }
        _ => {}
    }
    out
}
