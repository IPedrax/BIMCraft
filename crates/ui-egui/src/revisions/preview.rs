//! Orthographic views of changed element bounds over simplified model outlines.

use std::collections::BTreeSet;

use bimcraft_core::geom::{self, P2};
use bimcraft_core::model::{Element, Model};
use bimcraft_core::revisions::compare::{Change, ChangeKind};
use bimcraft_core::view3d::box_edges;
use bimcraft_core::walls::Axis;
use bimcraft_i18n::msg;
use egui::{Align2, Color32, CursorIcon, FontId, Painter, Pos2, Rect, Response, Sense, Shape, Stroke, StrokeKind, Ui, vec2};

use crate::lang::{category, t};
use crate::style::{dark, pal};

const MAX_CONTEXT_EDGES: usize = 6_000;
const MIN_BOX_POINTS: f32 = 6.0;
const PICK_RADIUS: f32 = 6.0;

type Point = [f64; 3];
type Bounds = [Point; 2];
type Edge = [Point; 2];

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Projection {
    #[default]
    Iso,
    Plan,
    Front,
}

impl Projection {
    fn name(self) -> &'static str {
        match self {
            Self::Iso => msg!("3D"),
            Self::Plan => msg!("Plan"),
            Self::Front => msg!("Elevation"),
        }
    }

    fn point(self, [x, y, z]: Point) -> P2 {
        match self {
            Self::Iso => P2((x - y) * std::f64::consts::FRAC_1_SQRT_2, (x + y - 2.0 * z) / 6.0_f64.sqrt()),
            Self::Plan => P2(x, -y),
            Self::Front => P2(x, -z),
        }
    }
}

#[derive(Default)]
pub(super) struct Preview {
    projection: Projection,
    context: Option<Vec<Edge>>,
    picture: Option<Picture>,
    frame: Frame,
}

impl Preview {
    pub(super) fn show(
        &mut self,
        ui: &mut Ui,
        before: &Model,
        after: &Model,
        changes: &[Change],
        selected: &BTreeSet<usize>,
        focus: &mut Option<usize>,
    ) {
        let mut projection = self.projection;
        let mut fit_all = false;
        let mut fit_change = false;
        let has_region = |i: usize| changes.get(i).and_then(|c| c.region()).is_some();
        ui.horizontal_wrapped(|ui| {
            for choice in [Projection::Iso, Projection::Plan, Projection::Front] {
                ui.selectable_value(&mut projection, choice, t(choice.name()));
            }
            ui.separator();
            fit_all = ui.button(t(msg!("Fit Model"))).clicked();
            fit_change = ui.add_enabled(focus.is_some_and(has_region), egui::Button::new(t(msg!("Fit Change")))).clicked();
        });

        let context = self.context.get_or_insert_with(|| {
            let current = outlines(after);
            if current.is_empty() { outlines(before) } else { current }
        });
        if self.picture.is_none() || projection != self.projection {
            self.projection = projection;
            self.picture = Some(Picture::new(context, changes, projection));
            fit_all = true;
        }
        let Some(picture) = &self.picture else { return };
        let width = ui.available_width().max(1.0);
        let height = ui.available_height().clamp(170.0, 315.0);
        let (response, painter) = ui.allocate_painter(vec2(width, height), Sense::click_and_drag());
        let viewport = response.rect;
        let palette = pal();
        painter.rect(viewport, 4.0, palette.surface, Stroke::new(1.0, palette.border), StrokeKind::Inside);
        let painter = painter.with_clip_rect(viewport.shrink(1.0));

        if let Some(extent) = picture.extent {
            let fitted = Frame::fit(extent, viewport);
            if fit_all {
                self.frame = fitted;
            }
            if fit_change && let Some(bounds) = focus.and_then(|i| picture.marks.get(i)).and_then(Mark::extent) {
                self.frame = Frame::fit(bounds, viewport);
            }
            navigate(ui, &response, &mut self.frame, fitted.scale);
            let screen = |point| self.frame.screen(viewport, point);
            let context_stroke = Stroke::new(1.0, palette.surface.lerp_to_gamma(palette.muted, 0.40));
            for [a, b] in picture.context.iter().map(|edge| edge.map(screen)) {
                if a.distance(b) >= 0.75 && viewport.intersects(Rect::from_two_pos(a, b)) {
                    painter.line_segment([a, b], context_stroke);
                }
            }
            let hovered = response.hover_pos().filter(|_| !response.dragged()).and_then(|p| picture.pick(p, screen));
            if response.clicked()
                && let Some(i) = hovered
            {
                *focus = Some(i);
            }
            let top = hovered.or(*focus);
            for (i, mark) in picture.marks.iter().enumerate().filter(|(i, _)| Some(*i) != top) {
                mark.paint(&painter, viewport, screen, selected.contains(&i), *focus == Some(i));
            }
            if let Some(i) = top
                && let Some(mark) = picture.marks.get(i)
            {
                mark.paint(&painter, viewport, screen, selected.contains(&i), true);
            }
            draw_axes(&painter, viewport, projection);
            if let Some(i) = hovered {
                let c = &changes[i];
                response.on_hover_cursor(CursorIcon::PointingHand).on_hover_ui_at_pointer(|ui| {
                    ui.label(format!("{} · {}", t(kind_name(c.kind)), category(&c.category, false)));
                    ui.weak(format!("#{}", c.id));
                });
            } else if response.dragged() {
                ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
            } else {
                response.on_hover_text(t(msg!("Drag to pan. Scroll to zoom.")));
            }
        }
        if !picture.marks.iter().any(|m| m.before.is_some() || m.after.is_some()) {
            painter.text(
                viewport.center(),
                Align2::CENTER_CENTER,
                t(msg!("No change geometry to preview")),
                FontId::proportional(12.0),
                palette.muted,
            );
        }

        ui.horizontal_wrapped(|ui| {
            for kind in [ChangeKind::Added, ChangeKind::Modified, ChangeKind::Removed] {
                legend(ui, color(kind), kind_name(kind), false);
            }
            ui.separator();
            legend(ui, color(ChangeKind::Modified), msg!("Before"), true);
        });
    }
}

fn kind_name(kind: ChangeKind) -> &'static str {
    match kind {
        ChangeKind::Added => msg!("Added"),
        ChangeKind::Modified => msg!("Modified"),
        ChangeKind::Removed => msg!("Removed"),
    }
}

fn color(kind: ChangeKind) -> Color32 {
    match (kind, dark()) {
        (ChangeKind::Added, false) => Color32::from_rgb(15, 123, 80),
        (ChangeKind::Modified, false) => Color32::from_rgb(175, 86, 13),
        (ChangeKind::Removed, false) => Color32::from_rgb(179, 52, 65),
        (ChangeKind::Added, true) => Color32::from_rgb(96, 213, 155),
        (ChangeKind::Modified, true) => Color32::from_rgb(251, 174, 87),
        (ChangeKind::Removed, true) => Color32::from_rgb(247, 129, 141),
    }
}

fn legend(ui: &mut Ui, ink: Color32, name: &'static str, dashed: bool) {
    ui.horizontal(|ui| {
        let (response, painter) = ui.allocate_painter(vec2(16.0, 12.0), Sense::hover());
        let edge = [response.rect.left_center(), response.rect.right_center()];
        let stroke = Stroke::new(1.6, ink);
        if dashed {
            painter.extend(Shape::dashed_line(&edge, stroke, 4.0, 3.0));
        } else {
            painter.line_segment(edge, stroke);
        }
        ui.label(t(name));
    });
}

#[derive(Clone, Copy, Default)]
struct Frame {
    center: P2,
    scale: f64,
    fit_scale: f64,
}

impl Frame {
    fn fit([min, max]: [P2; 2], viewport: Rect) -> Self {
        let size = max - min;
        let w = f64::from((viewport.width() - 70.0).max(1.0));
        let h = f64::from((viewport.height() - 70.0).max(1.0));
        let scale = (w / size.0.max(250.0)).min(h / size.1.max(250.0));
        Self { center: min + size * 0.5, scale, fit_scale: scale }
    }

    fn screen(self, viewport: Rect, point: P2) -> Pos2 {
        let p = (point - self.center) * self.scale;
        viewport.center() + vec2(p.0.clamp(-1e7, 1e7) as f32, p.1.clamp(-1e7, 1e7) as f32)
    }
}

fn navigate(ui: &Ui, response: &Response, frame: &mut Frame, fit_scale: f64) {
    let mut pan = response.drag_delta();
    if let Some(at) = response.hover_pos() {
        crate::scrolling::over(ui.ctx());
        let (slide, scroll) = crate::scrolling::read(ui);
        pan += slide;
        let zoom = f64::from(scroll * 0.004).exp() * f64::from(ui.input(|i| i.zoom_delta()));
        if zoom.is_finite() && zoom != 1.0 {
            let scale = (frame.scale * zoom).clamp(fit_scale * 0.15, frame.fit_scale.max(fit_scale) * 250.0);
            let d = at - response.rect.center();
            frame.center = frame.center + P2(f64::from(d.x), f64::from(d.y)) * (1.0 / frame.scale - 1.0 / scale);
            frame.scale = scale;
        }
    }
    frame.center = frame.center - P2(f64::from(pan.x), f64::from(pan.y)) * (1.0 / frame.scale);
}

fn draw_axes(painter: &Painter, viewport: Rect, projection: Projection) {
    let at = viewport.left_bottom() + vec2(30.0, -26.0);
    let ink = pal().muted;
    let stroke = Stroke::new(1.0, ink);
    for (axis, label) in [([1.0, 0.0, 0.0], "X"), ([0.0, 1.0, 0.0], "Y"), ([0.0, 0.0, 1.0], "Z")] {
        let P2(x, y) = projection.point(axis);
        let d = vec2(x as f32, y as f32);
        if d.length_sq() > 0.0 {
            let d = d.normalized();
            painter.arrow(at, d * 14.0, stroke);
            painter.text(at + d * 21.0, Align2::CENTER_CENTER, label, FontId::monospace(9.0), ink);
        }
    }
}

struct Picture {
    context: Vec<[P2; 2]>,
    marks: Vec<Mark>,
    extent: Option<[P2; 2]>,
}

impl Picture {
    fn new(context: &[Edge], changes: &[Change], projection: Projection) -> Self {
        let context: Vec<_> = context.iter().map(|edge| edge.map(|p| projection.point(p))).collect();
        let marks: Vec<_> = changes.iter().map(|c| Mark::new(c, projection)).collect();
        let extent = extent(context.iter().flatten().copied().chain(marks.iter().filter_map(Mark::extent).flatten()));
        Self { context, marks, extent }
    }

    fn pick(&self, cursor: Pos2, screen: impl Fn(P2) -> Pos2 + Copy) -> Option<usize> {
        self.marks
            .iter()
            .enumerate()
            .filter_map(|(i, mark)| mark.bounds().filter_map(|b| b.hit(cursor, screen)).min_by(f32::total_cmp).map(|score| (i, score)))
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(i, _)| i)
    }
}

struct Mark {
    kind: ChangeKind,
    before: Option<Footprint>,
    after: Option<Footprint>,
}

impl Mark {
    fn new(change: &Change, projection: Projection) -> Self {
        let before = change.before.and_then(|b| Footprint::new(b, projection));
        let after = change.after.and_then(|b| Footprint::new(b, projection));
        let before = before.filter(|b| after.as_ref() != Some(b));
        Self { kind: change.kind, before, after }
    }

    fn bounds(&self) -> impl Iterator<Item = &Footprint> {
        self.before.iter().chain(&self.after)
    }

    fn extent(&self) -> Option<[P2; 2]> {
        extent(self.bounds().flat_map(|b| b.rect))
    }

    fn paint(&self, painter: &Painter, viewport: Rect, screen: impl Fn(P2) -> Pos2 + Copy, selected: bool, active: bool) {
        let palette = pal();
        let ink = if active || selected { color(self.kind) } else { palette.surface.lerp_to_gamma(color(self.kind), 0.84) };
        let width = if active {
            2.5
        } else if selected {
            1.8
        } else {
            1.4
        };
        let stroke = Stroke::new(width, ink);
        if let Some(after) = &self.after {
            let alpha = if active { 45 } else { 22 };
            after.paint(painter, viewport, screen, stroke, Color32::from_rgba_unmultiplied(ink.r(), ink.g(), ink.b(), alpha), false);
        }
        if let Some(before) = &self.before {
            let dashed = self.kind == ChangeKind::Modified;
            let previous = if dashed { Stroke::new(stroke.width * 0.8, palette.surface.lerp_to_gamma(ink, 0.72)) } else { stroke };
            let fill = if dashed { Color32::TRANSPARENT } else { Color32::from_rgba_unmultiplied(ink.r(), ink.g(), ink.b(), 22) };
            before.paint(painter, viewport, screen, previous, fill, dashed);
            if let Some(after) = &self.after {
                draw_movement(painter, viewport, screen(before.center()), screen(after.center()), previous);
            }
        }
    }
}

fn draw_movement(painter: &Painter, viewport: Rect, a: Pos2, b: Pos2, stroke: Stroke) {
    let delta = b - a;
    if delta.length_sq() < 12.0 * 12.0 || !viewport.intersects(Rect::from_two_pos(a, b)) {
        return;
    }
    painter.line_segment([a, b], stroke);
    let direction = delta.normalized();
    let side = vec2(-direction.y, direction.x);
    let foot = b - direction * 7.0;
    painter.line_segment([foot + side * 3.0, b], stroke);
    painter.line_segment([foot - side * 3.0, b], stroke);
}

#[derive(PartialEq)]
struct Footprint {
    hull: Vec<P2>,
    edges: Vec<[P2; 2]>,
    rect: [P2; 2],
}

impl Footprint {
    fn new([lo, hi]: Bounds, projection: Projection) -> Option<Self> {
        if !lo.into_iter().chain(hi).all(f64::is_finite) {
            return None;
        }
        let projected: Vec<_> = box_edges((lo, hi)).into_iter().map(|edge| edge.map(|p| projection.point(p))).collect();
        let hull = geom::hull(projected.iter().flatten().copied().collect());
        let rect = extent(hull.iter().copied())?;
        let edges = if projection == Projection::Iso && hi.into_iter().zip(lo).all(|(a, b)| a > b) { projected } else { Vec::new() };
        Some(Self { hull, edges, rect })
    }

    fn center(&self) -> P2 {
        self.rect[0] + (self.rect[1] - self.rect[0]) * 0.5
    }

    fn screen_rect(&self, screen: impl Fn(P2) -> Pos2) -> Rect {
        let rect = Rect::from_two_pos(screen(self.rect[0]), screen(self.rect[1]));
        Rect::from_center_size(rect.center(), rect.size().max(vec2(MIN_BOX_POINTS, MIN_BOX_POINTS)))
    }

    fn screen_hull(&self, rect: Rect, screen: impl Fn(P2) -> Pos2) -> Vec<Pos2> {
        match self.hull.as_slice() {
            [a, b] if screen(*a).distance(screen(*b)) >= MIN_BOX_POINTS => {
                let (a, b) = (screen(*a), screen(*b));
                let direction = (b - a).normalized();
                let side = vec2(-direction.y, direction.x) * (MIN_BOX_POINTS * 0.5);
                vec![a - side, b - side, b + side, a + side]
            }
            [..] if self.hull.len() < 3 => vec![rect.left_top(), rect.right_top(), rect.right_bottom(), rect.left_bottom()],
            _ => self.hull.iter().copied().map(screen).collect(),
        }
    }

    fn hit(&self, cursor: Pos2, screen: impl Fn(P2) -> Pos2) -> Option<f32> {
        let rect = self.screen_rect(&screen);
        if !rect.expand(PICK_RADIUS).contains(cursor) {
            return None;
        }
        let hull = self.screen_hull(rect, screen);
        let p = point2(cursor);
        let mut inside = true;
        let mut nearest = f64::INFINITY;
        for (a, b) in hull.iter().zip(hull.iter().cycle().skip(1)) {
            let (a, b) = (point2(*a), point2(*b));
            inside &= (b - a).cross(p - a) >= 0.0;
            nearest = nearest.min(geom::dist_to_segment(p, a, b));
        }
        if nearest <= f64::from(PICK_RADIUS) { Some(nearest as f32) } else { inside.then_some(PICK_RADIUS + rect.area().sqrt() / 100.0) }
    }

    fn paint(&self, painter: &Painter, viewport: Rect, screen: impl Fn(P2) -> Pos2, stroke: Stroke, fill: Color32, dashed: bool) {
        let rect = self.screen_rect(&screen);
        if !viewport.intersects(rect) {
            return;
        }
        let hull = self.screen_hull(rect, &screen);
        if fill != Color32::TRANSPARENT {
            painter.add(Shape::convex_polygon(hull.clone(), fill, Stroke::NONE));
        }
        if self.edges.is_empty() {
            for (&a, &b) in hull.iter().zip(hull.iter().cycle().skip(1)) {
                draw_edge(painter, viewport, [a, b], stroke, dashed);
            }
        } else {
            for edge in &self.edges {
                draw_edge(painter, viewport, edge.map(&screen), stroke, dashed);
            }
        }
    }
}

fn point2(p: Pos2) -> P2 {
    P2(f64::from(p.x), f64::from(p.y))
}

fn draw_edge(painter: &Painter, viewport: Rect, [a, b]: [Pos2; 2], stroke: Stroke, dashed: bool) {
    let delta = b - a;
    if !dashed {
        painter.line_segment([a, b], stroke);
        return;
    }
    // Clip before dividing into dashes, including when a zoomed-in edge spans the viewport.
    let mut start = 0.0_f32;
    let mut end = 1.0_f32;
    for (origin, direction, min, max) in [(a.x, delta.x, viewport.min.x, viewport.max.x), (a.y, delta.y, viewport.min.y, viewport.max.y)] {
        if direction == 0.0 {
            if origin < min || origin > max {
                return;
            }
        } else {
            let (u, v) = ((min - origin) / direction, (max - origin) / direction);
            start = start.max(u.min(v));
            end = end.min(u.max(v));
        }
    }
    if start < end {
        painter.extend(Shape::dashed_line(&[a + delta * start, a + delta * end], stroke, 4.0, 3.0));
    }
}

fn extent(points: impl Iterator<Item = P2>) -> Option<[P2; 2]> {
    let mut points = points.filter(|p| p.0.is_finite() && p.1.is_finite());
    let first = points.next()?;
    Some(points.fold([first; 2], |[min, max], p| [P2(min.0.min(p.0), min.1.min(p.1)), P2(max.0.max(p.0), max.1.max(p.1))]))
}

/// Simplified silhouettes of the current model, taken straight from its stored elements.
fn outlines(model: &Model) -> Vec<Edge> {
    let mut edges = Vec::new();
    for element in model.elements.values() {
        match element {
            Element::Wall(wall) => {
                let axis = Axis::of(wall);
                let from = model.own_base(wall);
                let to = model.own_top(wall);
                let segments = if axis.arc().is_some() { 12 } else { 1 };
                let points: Vec<_> = (0..=segments).map(|i| axis.at(axis.length() * f64::from(i) / f64::from(segments), 0.0)).collect();
                extruded(&mut edges, &points, from, to, false);
            }
            Element::Floor(floor) => {
                let plane = model.floor_top(floor);
                ring(&mut edges, &floor.boundary, |p| plane.at(p));
                for opening in &floor.openings {
                    ring(&mut edges, opening, |p| plane.at(p));
                    if edges.len() >= MAX_CONTEXT_EDGES {
                        break;
                    }
                }
            }
            Element::Roof(roof) => {
                let z = model.elevation(roof.level) + roof.offset;
                ring(&mut edges, &roof.boundary, |_| z);
            }
            Element::Toposolid(topography) => {
                let z = model.elevation(topography.level) + topography.offset;
                ring(&mut edges, &topography.boundary, |_| z);
            }
            Element::Mass(mass) => {
                let base = model.elevation(mass.level) + mass.base_offset;
                let (level, offset) = mass.top_face();
                let top = model.elevation(level) + offset;
                if let Some(outline) = &mass.top {
                    ring(&mut edges, &mass.boundary, |_| base);
                    ring(&mut edges, outline, |_| top);
                } else {
                    extruded(&mut edges, &mass.boundary, base, top, true);
                }
            }
            _ => {
                if let Some(column) = element.column() {
                    extruded(&mut edges, &model.column_outline(element), model.column_own_base(column), model.column_own_top(column), true);
                } else if let Some(run) = element.run() {
                    let level = model.elevation(run.level);
                    push_edge(
                        &mut edges,
                        [point3(run.start, level + run.offset), point3(run.end, level + run.end_offset.unwrap_or(run.offset))],
                    );
                }
            }
        }
        if edges.len() >= MAX_CONTEXT_EDGES {
            break;
        }
    }
    edges
}

fn ring(edges: &mut Vec<Edge>, points: &[P2], z: impl Fn(P2) -> f64) {
    let capacity = MAX_CONTEXT_EDGES.saturating_sub(edges.len());
    for (&a, &b) in points.iter().zip(points.iter().cycle().skip(1)).take(capacity) {
        push_edge(edges, [point3(a, z(a)), point3(b, z(b))]);
    }
}

fn extruded(edges: &mut Vec<Edge>, points: &[P2], lo: f64, hi: f64, closed: bool) {
    let capacity = MAX_CONTEXT_EDGES.saturating_sub(edges.len()) / 3;
    let count = points.len().saturating_sub(usize::from(!closed));
    for (&a, &b) in points.iter().zip(points.iter().cycle().skip(1)).take(count.min(capacity)) {
        push_edge(edges, [point3(a, lo), point3(b, lo)]);
        push_edge(edges, [point3(a, hi), point3(b, hi)]);
        push_edge(edges, [point3(a, lo), point3(a, hi)]);
    }
    if !closed
        && edges.len() < MAX_CONTEXT_EDGES
        && let Some(&end) = points.last()
    {
        push_edge(edges, [point3(end, lo), point3(end, hi)]);
    }
}

fn point3(P2(x, y): P2, z: f64) -> Point {
    [x, y, z]
}

fn push_edge(edges: &mut Vec<Edge>, [a, b]: Edge) {
    if a != b && a.into_iter().chain(b).all(f64::is_finite) {
        edges.push([a, b]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn height_change_keeps_both_extents_in_elevation() {
        let change = Change {
            kind: ChangeKind::Modified,
            guid: bimcraft_core::ids::Guid::new(),
            id: 1,
            category: String::new(),
            before: Some([[0.0, 0.0, 0.0], [100.0, 100.0, 100.0]]),
            after: Some([[0.0, 0.0, 0.0], [100.0, 100.0, 200.0]]),
        };
        let plan = Mark::new(&change, Projection::Plan);
        assert!(plan.before.is_none());
        assert!(plan.after.is_some());
        let elevation = Mark::new(&change, Projection::Front);
        assert_eq!(elevation.extent(), Some([P2(0.0, -200.0), P2(100.0, 0.0)]));
        assert!(elevation.before.is_some());
    }

    #[test]
    fn isometric_picking_uses_the_projected_silhouette() {
        let box_ = Footprint::new([[0.0, 0.0, 0.0], [100.0, 100.0, 100.0]], Projection::Iso).unwrap();
        let screen = |P2(x, y)| egui::pos2(x as f32, y as f32);
        assert!(box_.hit(screen(box_.center()), screen).is_some());
        assert!(box_.hit(screen(box_.rect[0]), screen).is_none());
    }
}
