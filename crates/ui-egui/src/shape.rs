//! Shape Editing's actions (MOD-16, [shape editing](../../../docs/shape-editing.md)): what a click or a grip's drag does to
//! the selected floor's or flat roof's shape, the same from a plan and from the 3D view, each one command. The views find
//! the plan point; this runs it.

use bimcraft_core::geom::P2;
use bimcraft_core::model::{Element, Floor, Id, Model, Shape, TOL};
use serde_json::{Value, json};

use bimcraft_core::geom;
use bimcraft_core::view3d::{P3, ShapePicks};
use egui::{Align2, FontId, Key, Painter, Pos2, Rect, Role, Sense, Stroke, TextEdit, Ui, WidgetInfo, vec2};

use crate::lang::{t, tf};
use crate::style::pal;
use crate::{BimApp, Status, Tool};

/// Where a height label with `text` lies, its bottom left at `anchor`, with its margin.
pub(crate) fn label_rect(ui: &Ui, anchor: Pos2, text: &str) -> Rect {
    let size = ui.painter().layout_no_wrap(text.to_string(), FontId::proportional(12.0), pal().accent).size();
    Align2::LEFT_BOTTOM.anchor_size(anchor, size).expand2(vec2(3.0, 1.0))
}

/// What Modify Sub Elements selects of a shape, as Revit's does: a point (a shape point or a corner of the outline or an
/// opening), or an edge (a split line, or an edge of the outline or an opening) by its two ends.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Sub {
    Point(P2),
    Edge(P2, P2),
}

impl Sub {
    /// What a pick of `ends` (one, a point; two, an edge's) selects.
    pub(crate) fn of(ends: &[P2]) -> Option<Sub> {
        match *ends {
            [p] => Some(Sub::Point(p)),
            [a, b] => Some(Sub::Edge(a, b)),
            _ => None,
        }
    }

    /// Its points: itself, or an edge's two ends.
    pub(crate) fn ends(self) -> Vec<P2> {
        match self {
            Sub::Point(p) => vec![p],
            Sub::Edge(a, b) => vec![a, b],
        }
    }

    /// Where its label goes: at the point, or an edge's middle.
    pub(crate) fn at(self) -> P2 {
        match self {
            Sub::Point(p) => p,
            Sub::Edge(a, b) => (a + b) * 0.5,
        }
    }

    fn same(self, o: Sub) -> bool {
        match (self, o) {
            (Sub::Point(p), Sub::Point(q)) => p.dist(q) <= TOL,
            (Sub::Edge(a, b), Sub::Edge(c, d)) => (a.dist(c) <= TOL && b.dist(d) <= TOL) || (a.dist(d) <= TOL && b.dist(c) <= TOL),
            _ => false,
        }
    }
}

fn point(p: P2) -> Value {
    json!([p.0, p.1])
}

/// Floor `f`'s shape with each of its points and corners `all` raised `by` mm from where it is, to the millimetre; none
/// when that leaves it as it is.
pub(crate) fn raised_all(m: &Model, f: &Floor, all: &[P2], by: f64) -> Option<Shape> {
    let mut shape = f.shape.clone();
    for &at in all {
        let now = m.shape_height(f, at);
        let z = (now + by).round();
        if (z - now).abs() >= 0.5 {
            shape = shape.raised(at, z);
        }
    }
    (shape != f.shape).then_some(shape)
}

/// What the Options Bar's elevations are measured from, as Revit's Elevation Base: the floor's top as it would be without
/// its shape, its level, or the project's zero (Revit's Internal Origin; a survey point waits for shared coordinates).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Base {
    #[default]
    Floor,
    Level,
    Project,
}

impl Base {
    pub(crate) const ALL: [Base; 3] = [Base::Floor, Base::Level, Base::Project];

    /// Its name on the Options Bar.
    pub(crate) fn name(self) -> &'static str {
        match self {
            Base::Floor => bimcraft_i18n::msg!("Unshaped Top"),
            Base::Level => bimcraft_i18n::msg!("Level"),
            Base::Project => bimcraft_i18n::msg!("Project Zero"),
        }
    }

    /// How high it is over plan point `q` of floor `f`, in the model: what an elevation there counts from.
    pub(crate) fn at(self, m: &Model, f: &Floor, q: P2) -> f64 {
        match self {
            Base::Floor => m.floor_top(f).at(q),
            Base::Level => m.elevation(f.level),
            Base::Project => 0.0,
        }
    }
}

/// How high `ends` lie on floor `f`'s top, raised `by` mm, as the Options Bar's Elevation reads them, over `base`: one
/// height, or the lowest and the highest, `-30…-10`. `top` is how high that is (`Model::shape_tops`), made once for all a view
/// writes: a height looked for in the whole of a survey, for each of its labels, each frame, stops the window.
pub(crate) fn heights_text(m: &Model, f: &Floor, top: &impl Fn(P2) -> f64, ends: &[P2], base: Base, by: f64) -> String {
    let read = |q: P2| top(q) + by - base.at(m, f, q);
    let zs: Vec<f64> = ends.iter().map(|q| read(*q)).collect();
    let (lo, hi) = zs.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), z| (lo.min(*z), hi.max(*z)));
    if hi - lo < 0.5 { m.length(lo) } else { format!("{}…{}", m.length(lo), m.length(hi)) }
}

/// What edit mode draws of a shaped top, in the model: its points and corners (whether on the outline or an opening's
/// edge), the outline's and openings' edges, its split lines, and the creases between its planes that are neither.
pub(crate) struct Marks {
    pub points: Vec<(P2, P3, bool)>,
    pub rims: Vec<[P3; 2]>,
    pub splits: Vec<[P3; 2]>,
    pub creases: Vec<[P3; 2]>,
}

/// Floor `f`'s marks, each where its top is, `picks` being what can be picked of it.
fn marks(m: &Model, f: &Floor, picks: &ShapePicks) -> Marks {
    let height = m.shape_tops(f);
    let lift = |q: P2| [q.0, q.1, height(q)];
    let rings: Vec<(P2, P2)> = std::iter::once(&f.boundary).chain(&f.openings).flat_map(|r| geom::ring_edges(r)).collect();
    let on = |segs: &[(P2, P2)], q: P2| segs.iter().any(|&(a, b)| geom::dist_to_segment(q, a, b) <= TOL);
    let splits: Vec<(P2, P2)> = f.shape.lines.iter().map(|l| (l.a, l.b)).collect();
    Marks {
        points: picks.handles.iter().map(|&(q, p)| (q, p, on(&rings, q))).collect(),
        rims: rings.iter().map(|&(a, b)| [lift(a), lift(b)]).collect(),
        splits: splits.iter().map(|&(a, b)| [lift(a), lift(b)]).collect(),
        creases: picks.folds.iter().map(|(_, at)| *at).collect(),
    }
}

/// `marks` drawn on `p` through `to` (the model to the screen), as Revit's edit mode colours them: the creases grey, the
/// split lines blue, the outline's and openings' edges dashed green; the points as dots, green on an edge, blue inside; the
/// point or edge under the cursor (`lit`) larger, or thick in the hover colour; what's `picked` thick, or filled, in the
/// accent.
pub(crate) fn draw_marks(p: &Painter, marks: &Marks, to: impl Fn(P3) -> Pos2, picked: &[Sub], lit: Option<Sub>) {
    // Only what the view shows: a survey has tens of thousands.
    let sight = p.clip_rect().expand(8.0);
    let seg = |[a, b]: [P3; 2]| {
        Some([to(a), to(b)]).filter(|[a, b]| a.is_finite() && b.is_finite() && sight.intersects(Rect::from_two_pos(*a, *b)))
    };
    // How far apart its points are on the screen, about: a survey seen whole has them closer than their dots are wide, and
    // dots and creases drawn as ever would cover the ground and its contours. They thin out as they crowd.
    let seen: Vec<Pos2> = marks.points.iter().map(|(_, at, _)| to(*at)).filter(|c| c.is_finite() && sight.contains(*c)).collect();
    let apart = (Rect::from_points(&seen).area().max(1.0) / seen.len().max(1) as f32).sqrt();
    let crowded = seen.len() > LABELS;
    let small = if crowded { (apart / 6.0).clamp(0.6, 3.0) } else { 3.0 };
    let green = pal().context;
    for e in marks.creases.iter().filter(|_| !crowded || apart >= 12.0).filter_map(|e| seg(*e)) {
        p.line_segment(e, Stroke::new(1.0, pal().muted));
    }
    for e in marks.splits.iter().filter_map(|e| seg(*e)) {
        p.line_segment(e, Stroke::new(1.5, pal().accent));
    }
    for e in marks.rims.iter().filter_map(|e| seg(*e)) {
        p.extend(egui::Shape::dashed_line(&e, Stroke::new(1.5, green), 6.0, 4.0));
    }
    let lift = |q: P2| marks.points.iter().find(|(r, ..)| r.dist(q) <= TOL).map(|(_, at, _)| *at);
    if let Some(Sub::Edge(a, b)) = lit
        && let (Some(a), Some(b)) = (lift(a), lift(b))
        && let Some(e) = seg([a, b])
    {
        p.line_segment(e, Stroke::new(3.0, pal().hover));
    }
    for s in picked {
        if let Sub::Edge(a, b) = s
            && let (Some(a), Some(b)) = (lift(*a), lift(*b))
            && let Some(e) = seg([a, b])
        {
            p.line_segment(e, Stroke::new(3.0, pal().accent));
        }
    }
    for &(q, at, rim) in &marks.points {
        let c = to(at);
        if !(c.is_finite() && sight.contains(c)) {
            continue;
        }
        let chosen = picked.iter().any(|s| matches!(s, Sub::Point(r) if r.dist(q) <= TOL));
        let lit = matches!(lit, Some(Sub::Point(l)) if l.dist(q) <= TOL);
        if chosen {
            p.circle_filled(c, 5.5, pal().accent);
            p.circle_stroke(c, 5.5, Stroke::new(1.5, pal().surface));
        } else {
            p.circle_filled(c, if lit { 5.0 } else { small }, if rim { green } else { pal().accent });
        }
    }
}

/// A shape snap's marker at `at`, as a plan's snaps draw theirs: a square on a point or corner, a triangle on an edge's
/// middle, a diamond along an edge.
pub(crate) fn snap_marker(p: &Painter, at: Pos2, kind: bimcraft_core::view3d::ShapeSnap) {
    use bimcraft_core::view3d::ShapeSnap;
    let stroke = Stroke::new(2.0, pal().accent);
    match kind {
        ShapeSnap::Endpoint => {
            p.rect_stroke(Rect::from_center_size(at, vec2(11.0, 11.0)), 0.0, stroke, egui::StrokeKind::Middle);
        }
        ShapeSnap::Midpoint => {
            p.add(egui::Shape::closed_line(vec![at + vec2(0.0, -6.0), at + vec2(6.0, 5.0), at + vec2(-6.0, 5.0)], stroke));
        }
        ShapeSnap::Nearest => {
            p.add(egui::Shape::closed_line(
                vec![at + vec2(0.0, -6.0), at + vec2(6.0, 0.0), at + vec2(0.0, 6.0), at + vec2(-6.0, 0.0)],
                stroke,
            ));
        }
    }
}

/// ▲ and ▼ beside a selected point or edge at `c`, as Revit draws them to drag it up or down: where each is.
pub(crate) fn arrows(p: &Painter, c: Pos2) -> [Pos2; 2] {
    let (up, down) = (c + vec2(-12.0, -9.0), c + vec2(-12.0, 9.0));
    p.add(egui::Shape::convex_polygon(vec![up + vec2(0.0, -5.0), up + vec2(5.0, 4.0), up + vec2(-5.0, 4.0)], pal().accent, Stroke::NONE));
    p.add(egui::Shape::convex_polygon(
        vec![down + vec2(0.0, 5.0), down + vec2(-5.0, -4.0), down + vec2(5.0, -4.0)],
        pal().accent,
        Stroke::NONE,
    ));
    [up, down]
}

/// The most height labels a view writes at once: past that they cover the ground and each other, and only the selected
/// points and edges keep theirs, until the view is closer.
pub(crate) const LABELS: usize = 300;

/// What a drag of a shape would change, in plan or in the model: the creases it leaves, and a toposolid's contour lines,
/// each only where they are not as they stand now.
#[derive(Default)]
pub(crate) struct Change {
    pub creases: Vec<[P3; 2]>,
    pub contours: Vec<[P3; 2]>,
}

/// How far `p` lies from the segment from `a` to `b`, in space.
fn off(p: P3, [a, b]: &[P3; 2]) -> f64 {
    let d = [0, 1, 2].map(|k| b[k] - a[k]);
    let long: f64 = d.iter().map(|v| v * v).sum();
    let t = if long > 0.0 { ((0..3).map(|k| (p[k] - a[k]) * d[k]).sum::<f64>() / long).clamp(0.0, 1.0) } else { 0.0 };
    (0..3).map(|k| (p[k] - a[k] - d[k] * t).powi(2)).sum::<f64>().sqrt()
}

/// Those of `new` that do not lie along `old`'s: neither one of them, either way round to the hundredth of a millimetre, nor
/// one cut elsewhere, as an even slope's lines are when its planes are merged another way.
fn fresh(old: &[[P3; 2]], new: Vec<[P3; 2]>) -> Vec<[P3; 2]> {
    let key = |[a, b]: &[P3; 2]| {
        let (a, b) = (a.map(|v| (v * 100.0).round() as i64), b.map(|v| (v * 100.0).round() as i64));
        if a <= b { (a, b) } else { (b, a) }
    };
    let have: std::collections::HashSet<_> = old.iter().map(key).collect();
    let mut left: Vec<[P3; 2]> = new.iter().filter(|e| !have.contains(&key(e))).copied().collect();
    let now: std::collections::HashSet<_> = new.iter().map(key).collect();
    let gone: Vec<&[P3; 2]> = old.iter().filter(|e| !now.contains(&key(e))).collect();
    // An edit leaves few of either: past that many, all of them count as changed.
    if left.len().saturating_mul(gone.len()) <= 1_000_000 {
        left.retain(|e| {
            let middle = [0, 1, 2].map(|k| (e[0][k] + e[1][k]) / 2.0);
            ![e[0], middle, e[1]].into_iter().all(|p| gone.iter().any(|g| off(p, g) <= 0.05))
        });
    }
    left
}

/// The contour lines of toposolid `id` as `f` shapes it, in the model, where a view draws them: none over an open pit, and none
/// for a floor or a roof.
fn contour_lines(m: &Model, id: Id, f: &Floor) -> Vec<[P3; 2]> {
    let Some(Element::Toposolid(t)) = m.elements.get(id) else { return Vec::new() };
    let t = bimcraft_core::model::Toposolid { shape: f.shape.clone(), ..t.clone() };
    bimcraft_core::site::contours::shown(m, &t)
        .into_iter()
        .flat_map(|c| c.lines.into_iter().map(move |(a, b)| [[a.0, a.1, c.z], [b.0, b.1, c.z]]))
        .collect()
}

/// What edit mode keeps of the shape it draws, so a big survey's thousands of points are worked out once and not each
/// frame: made of one state of the model, and one element of it.
pub(crate) struct KeptMarks {
    of: std::sync::Weak<Model>,
    id: Id,
    pub marks: Marks,
    pub picks: ShapePicks,
    contours: Vec<[P3; 2]>,
}

/// What a held shape would change, kept while the shape it was worked out from is.
#[derive(Default)]
pub(crate) struct KeptChange {
    shape: Shape,
    pub change: Change,
}

/// The marks of the shape edited, and what its held drag would change, each kept until what it is made of changes.
#[derive(Default)]
pub(crate) struct ShapeCache {
    marks: Option<std::rc::Rc<KeptMarks>>,
    change: Option<std::rc::Rc<KeptChange>>,
}

impl ShapeCache {
    /// What the drag held now is shown to change.
    #[cfg(test)]
    pub(crate) fn shown(&self) -> Option<&Change> {
        self.change.as_ref().map(|k| &k.change)
    }

    /// Element `id`'s marks, `f` being it as shape editing sees it: kept until the model changes.
    pub(crate) fn marks(&mut self, m: &std::sync::Arc<Model>, id: Id, f: &Floor) -> std::rc::Rc<KeptMarks> {
        let of = std::sync::Arc::downgrade(m);
        if let Some(kept) = self.marks.as_ref().filter(|k| k.id == id && k.of.ptr_eq(&of)) {
            return std::rc::Rc::clone(kept);
        }
        let picks = ShapePicks::of(m, f);
        let kept = std::rc::Rc::new(KeptMarks { of, id, marks: self::marks(m, f, &picks), picks, contours: contour_lines(m, id, f) });
        self.marks = Some(std::rc::Rc::clone(&kept));
        self.change = None;
        kept
    }

    /// What `held`, the shape a drag would leave element `id` with, changes of what `now` marks.
    pub(crate) fn change(&mut self, m: &Model, id: Id, now: &KeptMarks, held: &Floor) -> std::rc::Rc<KeptChange> {
        if let Some(kept) = self.change.as_ref().filter(|k| k.shape == held.shape) {
            return std::rc::Rc::clone(kept);
        }
        let old: Vec<[P3; 2]> = now.marks.creases.iter().chain(&now.marks.rims).chain(&now.marks.splits).copied().collect();
        let change = Change { creases: fresh(&old, m.shape_creases(held)), contours: fresh(&now.contours, contour_lines(m, id, held)) };
        let kept = std::rc::Rc::new(KeptChange { shape: held.shape.clone(), change });
        self.change = Some(std::rc::Rc::clone(&kept));
        kept
    }
}

impl BimApp {
    /// Only the points `change` names changed, in one `edit_shape`: each `{from, at?, z?, remove?}`.
    pub(crate) fn change_shape(&mut self, id: Id, change: &[Value]) -> Option<Value> {
        self.run("edit_shape", json!({"id": id, "change": change}))
    }

    /// The floor or flat roof being shaped: the one selected, while a Shape Editing tool is on.
    pub(crate) fn shaping(&self) -> Option<Id> {
        self.selected_shapeable()
            .filter(|_| matches!(self.tool, Tool::ModifySubElements | Tool::AddPoint | Tool::AddRemovePoint | Tool::AddSplitLine(_)))
    }

    /// The selected floor or flat roof as shape editing sees it now (`Model::shapeable`: a roof's top as a floor's).
    pub(crate) fn floor_selected(&self) -> Option<(Id, Floor)> {
        let id = self.selected_shapeable()?;
        self.session.model.shapeable(id).ok().map(|f| (id, f))
    }

    /// Floor `id`'s shape given anew, its points' and lines' ids kept: one `edit_shape`.
    pub(crate) fn edit_shape(&mut self, id: Id, shape: &Shape) -> Option<Value> {
        let points: Vec<Value> = shape.points.iter().map(|p| json!({"id": p.id, "at": point(p.at), "z": p.z})).collect();
        let lines: Vec<Value> = shape.lines.iter().map(|l| json!({"id": l.id, "a": point(l.a), "b": point(l.b)})).collect();
        self.run("edit_shape", json!({"id": id, "points": points, "lines": lines}))
    }

    /// Add Point at `p` on the selected floor's top, as the Options Bar says: along the surface as it is, the offset over
    /// it; or Absolute, at the elevation above the floor's level (none typed, the top's height there).
    pub(crate) fn shape_add_point(&mut self, p: P2) {
        let Some((floor, f)) = self.floor_selected() else { return };
        let m = &self.session.model;
        let mut q = json!({"id": floor, "at": point(p)});
        let (typed, what) = if self.shape_along { (&self.shape_offset, "an offset") } else { (&self.shape_z, "an elevation") };
        if !typed.trim().is_empty() {
            let Some(v) = m.units.parse(typed) else {
                self.status = Status { text: tf("add point: `{}` is not {}", &[typed, what]), error: true, folders: Vec::new() };
                return;
            };
            if self.shape_along {
                q["offset"] = json!(v);
            } else {
                // `add_point` reads an absolute elevation from the project's zero; the Options Bar's, from its Elevation Base.
                q["z"] = json!(v + self.shape_base.at(m, &f, p));
                q["absolute"] = json!(true);
            }
        }
        self.run("add_point", q);
    }

    /// How high over the Elevation Base a click at plan point `q` would land: Add Point's point, as the Options Bar
    /// says; Add Split Line's end, on the top. What the cursor reads while they're on.
    pub(crate) fn landing_height(&self, q: P2) -> Option<f64> {
        let (_, f) = self.floor_selected()?;
        let m = &self.session.model;
        let on_top = m.floor_top(&f).at(q) + m.shape_height(&f, q) - self.shape_base.at(m, &f, q);
        match self.tool {
            Tool::AddPoint if self.shape_along => Some(on_top + m.units.parse(&self.shape_offset).unwrap_or(0.0)),
            Tool::AddPoint => Some(m.units.parse(&self.shape_z).unwrap_or(on_top)),
            Tool::AddRemovePoint => Some(m.units.parse(self.site.points_elevation.trim()).unwrap_or(0.0)),
            _ => Some(on_top),
        }
    }

    /// The points and corners `picked` each to elevation `typed`, as the Options Bar's Elevation reads (over its Elevation
    /// Base), in one `edit_shape`; a corner becomes a point.
    pub(crate) fn shape_heights(&mut self, picked: impl FnOnce(&Floor) -> Vec<P2>, typed: &str) {
        let Some((floor, f)) = self.floor_selected() else { return };
        let m = &self.session.model;
        let Some(z) = m.units.parse(typed) else {
            let text = if typed.trim().is_empty() {
                t("type the elevation first").to_string()
            } else {
                tf("modify sub elements: `{}` is not an elevation", &[typed])
            };
            self.status = Status { text, error: true, folders: Vec::new() };
            return;
        };
        let picked = picked(&f);
        if picked.is_empty() {
            return;
        }
        // Over the Elevation Base, in the shape's own terms: over the top as it would be without it.
        let lift = |at: P2| z + self.shape_base.at(m, &f, at) - m.floor_top(&f).at(at);
        let change: Vec<Value> = picked.into_iter().map(|at| json!({"from": point(at), "z": lift(at)})).collect();
        self.change_shape(floor, &change);
    }

    /// Add Split Line: its start at `p`, or its end there; then ready for another. Refused, it keeps its start, to end it
    /// elsewhere.
    pub(crate) fn shape_split(&mut self, p: P2) {
        let Tool::AddSplitLine(start) = self.tool else { return };
        match (start, self.selected_shapeable()) {
            (None, _) => self.tool = Tool::AddSplitLine(Some(p)),
            (Some(a), Some(floor))
                if a.dist(p) > TOL && self.run("add_split_line", json!({"id": floor, "a": point(a), "b": point(p)})).is_some() =>
            {
                self.tool = Tool::AddSplitLine(None);
            }
            _ => {}
        }
    }

    /// A shape point's height label, its bottom left at `anchor`: `text`, which a click turns into a field to type the height
    /// in (as the Options Bar's Elevation reads it); Enter sets it, Esc or leaving it unchanged keeps it. Where it is.
    pub(crate) fn shape_label(&mut self, ui: &mut Ui, anchor: Pos2, q: P2, ends: &[P2], text: &str) -> Rect {
        let at = label_rect(ui, anchor, text);
        let field = ui.scope_id().with(("shape height", (q.0.to_bits(), q.1.to_bits())));
        let mut done = None;
        match &mut self.shape_label_edit {
            Some((p, typed)) if p.dist(q) <= TOL => {
                let edit = ui.put(at.expand2(vec2(18.0, 2.0)), TextEdit::singleline(typed).id(field).align(Align2::CENTER_CENTER));
                if edit.lost_focus() {
                    done = Some(ui.input(|i| !i.key_pressed(Key::Escape)).then(|| typed.clone()));
                } else if !edit.has_focus() {
                    edit.request_focus();
                }
            }
            _ => {
                let r = ui.interact(at, field, Sense::click());
                r.widget_info(|| WidgetInfo::labeled(Role::Button, true, tf("Point height {}", &[text])));
                let p = ui.painter();
                p.rect_filled(at, 2.0, if r.hovered() { pal().accent } else { pal().surface.gamma_multiply(0.85) });
                p.text(
                    at.center(),
                    Align2::CENTER_CENTER,
                    text,
                    FontId::proportional(12.0),
                    if r.hovered() { pal().surface } else { pal().accent },
                );
                if r.clicked() {
                    self.shape_label_edit = Some((q, text.to_string()));
                }
            }
        }
        if let Some(typed) = done {
            self.shape_label_edit = None;
            if let Some(typed) = typed.filter(|t| t.trim() != text) {
                let ends = ends.to_vec();
                self.shape_heights(|_| ends, &typed);
                self.shape_refresh();
            }
        }
        at.expand2(vec2(18.0, 2.0))
    }

    /// The selected floor's points and corners `all` each raised `by` mm from where it is, in one `edit_shape`: an edge's
    /// ▲/▼ dragged in the 3D view.
    pub(crate) fn shape_raise_all(&mut self, all: &[P2], by: f64) {
        let Some((floor, f)) = self.floor_selected() else { return };
        if let Some(shape) = raised_all(&self.session.model, &f, all, by) {
            let change: Vec<Value> = all
                .iter()
                .filter_map(|q| shape.points.iter().find(|p| p.at.dist(*q) <= TOL))
                .map(|p| json!({"from": point(p.at), "z": p.z}))
                .collect();
            self.change_shape(floor, &change);
        }
        self.shape_refresh();
    }

    /// A pick under Modify Sub Elements: what it picked (a point's, or an edge's two ends) selected, or with `add` added to
    /// the selection (or taken off it, if there); nothing picked, none. The Options Bar's Elevation then reads its height.
    pub(crate) fn shape_select(&mut self, picked: impl FnOnce(&Floor) -> Vec<P2>, add: bool) {
        let Some((_, f)) = self.floor_selected() else { return };
        let sub = Sub::of(&picked(&f));
        match (sub, add) {
            (Some(s), true) => match self.shape_picked.iter().position(|o| o.same(s)) {
                Some(k) => {
                    self.shape_picked.remove(k);
                }
                None => self.shape_picked.push(s),
            },
            (Some(s), false) => self.shape_picked = vec![s],
            (None, true) => {}
            (None, false) => self.shape_picked.clear(),
        }
        self.shape_refresh();
    }

    /// How high the selection is, as the Options Bar's Elevation reads it (over its Elevation Base): one height for all, or
    /// none when it's mixed or nothing is selected.
    pub(crate) fn shape_picked_height(&self) -> Option<f64> {
        let (_, f) = self.floor_selected()?;
        let m = &self.session.model;
        let read = |q: P2| m.floor_top(&f).at(q) + m.shape_height(&f, q) - self.shape_base.at(m, &f, q);
        let zs: Vec<f64> = self.shape_picked.iter().flat_map(|s| s.ends()).map(read).collect();
        let first = *zs.first()?;
        zs.iter().all(|z| (z - first).abs() < 0.5).then_some(first)
    }

    /// The Options Bar's Elevation as the selection reads it now.
    pub(crate) fn shape_refresh(&mut self) {
        if self.tool == Tool::ModifySubElements {
            self.shape_z = self.shape_picked_height().map(|z| self.session.model.length(z)).unwrap_or_default();
        }
    }

    /// The Options Bar's Elevation typed, Enter: each point of the selection to it, an edge's both ends.
    pub(crate) fn shape_apply(&mut self) {
        if self.shape_picked.is_empty() {
            self.status = Status { text: t("select a point, a corner or an edge first").into(), error: true, folders: Vec::new() };
            return;
        }
        let ends: Vec<P2> = self.shape_picked.iter().flat_map(|s| s.ends()).collect();
        let typed = self.shape_z.clone();
        self.shape_heights(|_| ends, &typed);
        self.shape_refresh();
    }

    /// The selected edges that are folding lines (`Model::shape_folds`): what Convert Lines would make split lines.
    pub(crate) fn shape_picked_folds(&mut self) -> Vec<(P2, P2)> {
        // Asked every frame: nothing is looked for until an edge is picked, and then in what is kept.
        if !self.shape_picked.iter().any(|s| matches!(s, Sub::Edge(..))) {
            return Vec::new();
        }
        let Some((id, f)) = self.floor_selected() else { return Vec::new() };
        let kept = self.shape_cache.marks(&self.session.model, id, &f);
        let folds = &kept.picks.folds;
        self.shape_picked
            .iter()
            .filter_map(|s| match *s {
                Sub::Edge(a, b) if folds.iter().any(|&((c, d), _)| Sub::Edge(c, d).same(Sub::Edge(a, b))) => Some((a, b)),
                _ => None,
            })
            .collect()
    }

    /// Convert Lines, as Revit's: the selected folding lines made split lines, in one `edit_shape`, so the top keeps folding
    /// along them whatever its points do; one way (a split line goes back only by being deleted).
    pub(crate) fn shape_convert_lines(&mut self) {
        let folds = self.shape_picked_folds();
        let Some((floor, f)) = self.floor_selected().filter(|_| !folds.is_empty()) else { return };
        let mut shape = f.shape.clone();
        shape.lines.extend(folds.into_iter().map(|(a, b)| bimcraft_core::model::SplitLine { a, b, ..Default::default() }));
        self.edit_shape(floor, &shape);
    }

    /// Add or Remove Point's absolute elevation (project z, mm) for a click on `f`: the Options Bar's Elevation, relative
    /// to the element's level unless Absolute Elevation is on.
    pub(crate) fn add_remove_point_elevation(&self, m: &Model, f: &Floor) -> Result<f64, String> {
        let typed = self.site.points_elevation.trim();
        let value =
            if typed.is_empty() { 0.0 } else { m.units.parse(typed).ok_or_else(|| tf("Elevation: `{}` is not a length", &[typed]))? };
        Ok(if self.site.points_absolute { value } else { m.elevation(f.level) + value })
    }

    /// Add or Remove Point: a point on the selected floor's, roof's or toposolid's top at `at`, at the Options Bar's
    /// Elevation (relative to its level, unless Absolute Elevation is on).
    pub(crate) fn shape_add_point_here(&mut self, at: P2) {
        let Some((id, f)) = self.floor_selected() else { return };
        let z = match self.add_remove_point_elevation(&self.session.model, &f) {
            Ok(z) => z,
            Err(e) => {
                self.status = Status { text: e, error: true, folders: Vec::new() };
                return;
            }
        };
        self.run("add_point", json!({"id": id, "at": point(at), "z": z, "absolute": true}));
    }

    /// Add or Remove Point at plan point `at`: the shape point there taken off, else a point added at the Options Bar's
    /// Elevation. One command either way.
    pub(crate) fn shape_add_or_remove_point(&mut self, at: P2) {
        let Some((_, f)) = self.floor_selected() else { return };
        if f.shape.points.iter().any(|p| p.at.dist(at) <= TOL) {
            self.shape_remove_point(at);
        } else {
            self.shape_add_point_here(at);
        }
    }

    /// Add or Remove Point: the shape point at `at` taken off, and the split lines ending there unless it is a corner;
    /// the top is re-triangulated in one `edit_shape`. False when there is no point there.
    pub(crate) fn shape_remove_point(&mut self, at: P2) -> bool {
        let Some((id, f)) = self.floor_selected() else { return false };
        if !f.shape.points.iter().any(|x| x.at.dist(at) <= TOL) {
            return false;
        }
        self.change_shape(id, &[json!({"from": point(at), "remove": true})]).is_some()
    }

    /// Delete under Modify Sub Elements: the selected shape points and split lines taken off, and the lines that ended at a
    /// point taken; a selected corner back at the top's height, an outline's edge left. Whether there was a selection.
    pub(crate) fn shape_delete(&mut self) -> bool {
        if self.tool != Tool::ModifySubElements || self.shape_picked.is_empty() {
            return false;
        }
        let Some((floor, f)) = self.floor_selected() else { return false };
        let corners: Vec<P2> = f.boundary.iter().chain(f.openings.iter().flatten()).copied().collect();
        let corner = |q: P2| corners.iter().any(|c| c.dist(q) <= TOL);
        let mut shape = f.shape.clone();
        let points: Vec<P2> = self.shape_picked.iter().filter_map(|s| if let Sub::Point(p) = s { Some(*p) } else { None }).collect();
        shape.points.retain(|x| !points.iter().any(|p| p.dist(x.at) <= TOL));
        // A line goes with an inner point it ended at, or when it's itself selected.
        let gone = |q: P2| !corner(q) && points.iter().any(|p| p.dist(q) <= TOL);
        let picked = self.shape_picked.clone();
        shape.lines.retain(|l| !gone(l.a) && !gone(l.b) && !picked.iter().any(|s| s.same(Sub::Edge(l.a, l.b))));
        self.shape_picked.clear();
        if shape != f.shape {
            self.edit_shape(floor, &shape);
        }
        self.shape_refresh();
        true
    }
}
