//! A model pattern picked by Tab from the filled region, floor, ceiling or toposolid selected, or in a section or an elevation from the wall:
//! Rotate turns it and Delete puts it back, the element staying as it is; and the padlocks of Align on a pattern
//! (`bimcraft_core::fills::lock`).

use bimcraft_core::drawing_plane::DrawingPlane;
use bimcraft_core::fills::{lock, side};
use bimcraft_core::geom::P2;
use bimcraft_core::model::{Element, Id, Model};
use bimcraft_core::render::{Drawing, Prim, View};
use bimcraft_i18n::msg;
use egui::{Painter, Pos2, Rect, Role, Sense, Shape, Stroke, Ui, WidgetInfo, pos2, vec2};
use serde_json::{Value, json};

use crate::canvas::{self, padlock_on};
use crate::lang::{t, tf};
use crate::style::canvas_pal;
use crate::{BimApp, Sheet, Status, Tool};

/// The lines of element `id`'s pattern, each point where `f` puts it, in `stroke`.
pub(crate) fn paint(p: &Painter, place: canvas::Place, d: &Drawing, id: Id, stroke: Stroke, f: &dyn Fn(Pos2) -> Pos2) {
    for ((prim, owner), part) in d.prims.iter().zip(&d.owners).zip(&d.parts) {
        if let (Prim::Line { pts, .. }, Some(o)) = (prim, owner)
            && part.laid()
            && *o == id
        {
            p.add(Shape::line(pts.iter().map(|q| f(place.pos(*q))).collect(), stroke));
        }
    }
}

/// What the lines of element `id`'s pattern take up on screen.
fn reach(place: canvas::Place, d: &Drawing, id: Id) -> Rect {
    let mut out = Rect::NOTHING;
    for ((prim, owner), part) in d.prims.iter().zip(&d.owners).zip(&d.parts) {
        if let (Prim::Line { pts, .. }, Some(o)) = (prim, owner)
            && part.laid()
            && *o == id
        {
            pts.iter().for_each(|q| out.extend_with(place.pos(*q)));
        }
    }
    out
}

/// How big a pattern's padlock's round ground is, its radius in points.
const BADGE: f32 = 10.0;

/// How far over the bottom of a view a padlock keeps, points, clear of the bar of the view's scale and detail there.
const BAR: f32 = 64.0;

/// A pattern's padlock on a round ground of its own, so it reads over a wall's fill, a pattern or bare canvas: open, in the accent
/// on the canvas's surface; shut, the other way round.
fn badge(p: &Painter, at: Pos2, shut: bool, hovered: bool) {
    let pal = canvas_pal();
    let ink = if hovered { pal.hover } else { pal.accent };
    let (ground, lock) = if shut { (ink, pal.surface) } else { (pal.surface, ink) };
    p.circle(at, BADGE, ground, Stroke::new(1.0, ink));
    padlock_on(p, at - vec2(0.0, 0.5), shut, lock, ground);
}

/// About the middle of element `id`'s outline in plan, or of a wall as section or elevation `view` shows it, in the view's terms.
pub(crate) fn middle(m: &Model, view: Option<Id>, id: Id) -> Option<P2> {
    let e = m.elements.get(id)?;
    if let (Some(view), Element::Wall(w)) = (view, e) {
        let c = (w.start + w.end) * 0.5;
        let up = (m.base_z(w) + m.top_z(w)) / 2.0;
        return Some(DrawingPlane::of(m, view)?.project([c.0, c.1, up])).filter(|p| p.is_finite());
    }
    let pts: Vec<P2> = match e {
        Element::FilledRegion(r) => r.sketch.iter().flat_map(|l| l.points()).collect(),
        Element::Floor(f) => f.boundary.clone(),
        Element::Ceiling(c) => c.boundary.clone(),
        Element::Toposolid(t) => t.boundary.clone(),
        _ => return None,
    };
    let of = |f: fn(&P2) -> f64| {
        let (lo, hi) = pts.iter().map(f).fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), x| (lo.min(x), hi.max(x)));
        (lo + hi) / 2.0
    };
    Some(P2(of(|p| p.0), of(|p| p.1))).filter(|p| p.is_finite())
}

impl BimApp {
    /// The section or elevation on screen.
    fn upright_view(&self) -> Option<Id> {
        match self.sheet {
            Sheet::Section(view) => Some(view),
            _ => None,
        }
    }

    /// Which pattern of element `id` the view on screen shows: the one in plan, or that of the side of a wall it sees.
    fn pattern_place(&self, m: &Model, id: Id) -> Option<lock::Place> {
        let at = match self.upright_view() {
            Some(view) => lock::Place::Side(side::seen(m, view, id).ok()?.0),
            None => lock::Place::Plan,
        };
        let e = m.elements.get(id)?;
        // A floor plan draws no ceiling.
        let drawn = !matches!(e, Element::Ceiling(_)) || matches!(self.sheet, Sheet::Ceiling(_));
        lock::of(m, e, at).filter(|_| drawn).map(|_| at)
    }

    /// The element whose pattern is picked: it is selected alone, in a view that shows it.
    pub(crate) fn picked_pattern(&self) -> Option<Id> {
        let here = matches!(self.sheet, Sheet::Plan(_) | Sheet::Ceiling(_) | Sheet::Section(_));
        self.pattern_picked.filter(|id| here && self.selection == [*id] && self.pattern_place(&self.session.model, *id).is_some())
    }

    /// Tab over a line of the pattern of the element selected alone (`over` it) picks the pattern; again, it goes on to what else is
    /// there. Whether this Tab picked it.
    pub(crate) fn pattern_tab(&mut self, m: &Model, over: impl Fn(Id) -> bool) -> bool {
        let &[id] = self.selection.as_slice() else { return false };
        if self.pattern_picked.take() == Some(id) || self.pattern_place(m, id).is_none() || !over(id) {
            return false;
        }
        self.pattern_picked = Some(id);
        let text = t("Pattern picked: Move and the arrow keys shift it, Rotate turns it, Delete resets it.").into();
        self.status = Status { text, error: false, folders: Vec::new() };
        true
    }

    /// With a pattern picked, Move, a drag and the arrow keys shift it `by`, in the view's terms, and leave its element. Whether one was.
    pub(crate) fn shift_pattern(&mut self, by: P2) -> bool {
        let Some(id) = self.picked_pattern() else { return false };
        let mut params = json!({"id": id, "by": [by.0, by.1]});
        if let Some(view) = self.upright_view() {
            params["view"] = json!(view);
        }
        if self.run("move_pattern", params).is_some() && matches!(self.tool, Tool::Move(_)) {
            self.tool = Tool::Modify;
        }
        true
    }

    /// The pattern picked in a section or an elevation as Move would leave it, `by` pixels on, no further than the side reaches.
    pub(crate) fn paint_shifted(&self, p: &Painter, place: canvas::Place, d: &Drawing, by: egui::Vec2) -> bool {
        let Some(id) = self.picked_pattern() else { return false };
        let within = p.with_clip_rect(p.clip_rect().intersect(reach(place, d, id)));
        paint(&within, place, d, id, Stroke::new(1.0, canvas_pal().accent), &|q| q + by);
        true
    }

    /// With a pattern picked, Rotate turns it about `centre`. Whether one was.
    pub(crate) fn turn_pattern(&mut self, centre: P2, angle: f64) -> bool {
        let Some(id) = self.picked_pattern() else { return false };
        let mut params = json!({"id": id, "about": [centre.0, centre.1], "angle": angle});
        if let Some(view) = self.upright_view() {
            params["view"] = json!(view);
        }
        if self.run("rotate_pattern", params).is_some() {
            self.tool = Tool::Modify;
        }
        true
    }

    /// With a pattern picked, Delete puts it back from the project's zero (a ceiling's tiles through its middle), level, and never takes its element. Whether one was.
    pub(crate) fn reset_picked_pattern(&mut self) -> bool {
        let Some(id) = self.picked_pattern() else { return false };
        let at = self.pattern_place(&self.session.model, id);
        let ceiling = matches!(self.session.model.elements.get(id), Some(Element::Ceiling(_)));
        let start = if ceiling { Value::Null } else { json!([0, 0]) };
        self.change_pattern(id, at, json!({"id": id, "pattern_origin": start, "pattern_angle": 0}), Value::Null);
        true
    }

    /// The pattern `at` on element `id` changed by `modify`: a wall's side by `side`, its other side left as it is; else by `plan`.
    fn change_pattern(&mut self, id: Id, at: Option<lock::Place>, plan: Value, side: Value) {
        let params = match at {
            Some(lock::Place::Side(of)) => json!({"id": id, "surface_patterns": {of.name(): side}}),
            _ => plan,
        };
        self.run("modify", params);
    }

    /// Align on a pattern: element `id`'s whole pattern turned and moved so its `line` lies on `reference`, a line of element `to`;
    /// locked to it there with the Options Bar's Lock ticked, else offering an open padlock.
    pub(crate) fn align_pattern(&mut self, m: &Model, reference: (P2, P2), to: Option<Id>, id: Id, line: (P2, P2)) {
        let on = to.and_then(|to| lock::along(m, id, to, reference));
        let mut params = json!({"id": id, "line": [line.0, line.1], "to": [reference.0, reference.1]});
        if let Some(on) = on.filter(|_| self.align_locks) {
            params["lock"] = json!(on);
        }
        if self.run("align_pattern", params).is_none() {
            return;
        }
        if on.is_none() {
            self.say_unlockable();
        }
        self.tool = Tool::Align(None);
        self.drawing.align_reference = None;
        self.drawing.pattern_offer = on.filter(|_| !self.align_locks).map(|on| (id, on, reference));
    }

    /// Align in section or elevation `view`: a reference (an edge a dimension measures to, a roof's slope, or a pattern's line), then
    /// the line of a wall's pattern, `line` under the cursor, that goes onto it, the whole pattern turning with it.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn section_align(
        &mut self,
        p: &Painter,
        rect: Rect,
        v: View,
        view: Id,
        cursor: Option<P2>,
        clicked: bool,
        hovered: Option<Id>,
        line: Option<(Id, (P2, P2))>,
    ) {
        let Tool::Align(reference) = self.tool else { return };
        let model = std::sync::Arc::clone(&self.session.model);
        let m = &*model;
        let screen = |q: P2| {
            let (x, y) = v.px(q);
            rect.min + vec2(x, y)
        };
        let near = 2.0 * f64::from(canvas::PICK) / v.scale;
        let to = cursor.filter(|_| reference.is_none()).and_then(|q| side::reference_at(m, view, hovered, q, near));
        // The reference, or the one a pattern was just laid on, drawn on past its ends: the pattern's lines show parallel to it.
        if let Some((a, b)) = reference.or(self.drawing.pattern_offer.map(|(.., line)| line)) {
            let (a, b) = (screen(a), screen(b));
            let u = (b - a).normalized() * 2000.0;
            p.extend(Shape::dashed_line(&[a - u, b + u], Stroke::new(1.5, canvas_pal().accent), 8.0, 4.0));
        }
        let lit = match reference {
            None => to.map(|(_, l)| l).or(line.map(|(_, l)| l)),
            Some(_) => line.filter(|(id, _)| self.pattern_place(m, *id).is_some()).map(|(_, l)| l),
        };
        if let Some((a, b)) = lit {
            p.line_segment([screen(a), screen(b)], Stroke::new(4.0, canvas_pal().hover));
        }
        if !clicked {
            return;
        }
        let say = |text: &'static str| Status { text: t(text).into(), error: true, folders: Vec::new() };
        match (reference, lit, line) {
            (None, Some(l), _) => {
                self.status = Status::default();
                (self.drawing.pattern_to, self.drawing.pattern_offer) = (to.map(|(r, _)| r), None);
                self.tool = Tool::Align(Some(l));
            }
            (None, None, _) => {
                self.status =
                    say(msg!("Pick an edge, a level, a grid, a roof's slope or a pattern's line to line a wall's pattern up with."));
            }
            (Some(to), Some(l), Some((id, _))) => self.align_side(m, view, to, id, l),
            _ => {
                let bent = hovered.and_then(|id| m.wall(id)).is_some_and(|w| w.arc != 0.0 || w.slant != 0.0);
                let text = if bent {
                    msg!("A curved or slanted wall's pattern can't be aligned yet.")
                } else {
                    msg!("Here Align moves a straight wall's pattern: pick one of its lines, zooming in to see them.")
                };
                self.status = Status { text: t(text).into(), error: false, folders: Vec::new() };
            }
        }
    }

    /// The pattern `view` shows of wall `id` aligned by its `line` to `reference`, and locked or offering to be as [`Self::align_pattern`]
    /// has it.
    fn align_side(&mut self, m: &Model, view: Id, reference: (P2, P2), id: Id, line: (P2, P2)) {
        let at = self.pattern_place(m, id);
        let on = self.drawing.pattern_to.filter(|r| at.is_some_and(|at| lock::lock(m, id, at, *r).is_ok()));
        let point = |p: P2| json!([p.0, p.1]);
        let mut params =
            json!({"view": view, "id": id, "line": [point(line.0), point(line.1)], "to": [point(reference.0), point(reference.1)]});
        if let Some(on) = on.filter(|_| self.align_locks) {
            params["lock"] = json!(on);
        }
        if self.run("align_pattern", params).is_none() {
            return;
        }
        if on.is_none() && self.drawing.pattern_to.is_none() {
            let text = t("Aligned. Another pattern's line holds no lock: pick an edge or a level for one.").into();
            self.status = Status { text, error: false, folders: Vec::new() };
        } else if on.is_none() {
            self.say_unlockable();
        }
        self.tool = Tool::Align(None);
        self.drawing.pattern_to = None;
        self.drawing.pattern_offer = on.filter(|_| !self.align_locks).map(|on| (id, on, reference));
    }

    /// Rotate in a section or an elevation, on the pattern picked there: a click for each ray of the angle, about the middle of the wall's
    /// side or where Place Centre puts it, the pattern shown as it would lie.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn section_turn(
        &mut self,
        p: &Painter,
        rect: Rect,
        v: View,
        place: canvas::Place,
        d: &Drawing,
        cursor: Option<P2>,
        clicked: bool,
    ) {
        let (&Tool::Rotate { centre, start, place: placing }, Some(id)) = (&self.tool, self.picked_pattern()) else { return };
        let Some(q) = cursor else { return };
        let screen = |q: P2| {
            let (x, y) = v.px(q);
            rect.min + vec2(x, y)
        };
        let (thin, stroke) = (Stroke::new(1.0, canvas_pal().accent), Stroke::new(2.0, canvas_pal().accent));
        let c = screen(if placing { q } else { centre });
        p.circle_stroke(c, 5.0, stroke);
        p.line_segment([c - vec2(8.0, 0.0), c + vec2(8.0, 0.0)], thin);
        p.line_segment([c - vec2(0.0, 8.0), c + vec2(0.0, 8.0)], thin);
        let turned = start.map(|from| canvas::angle_between(centre, from, q, 0.0));
        if let Some(angle) = self.typed_angle().or(turned).filter(|_| !placing) {
            if let Some(from) = start {
                p.line_segment([c, screen(from)], thin);
            }
            p.line_segment([c, screen(q)], stroke);
            // No further than the side reaches: a turned line's ends stand outside it.
            paint(&p.with_clip_rect(p.clip_rect().intersect(reach(place, d, id))), place, d, id, thin, &canvas::turned(c, angle));
            canvas::tag(p, screen(q) + vec2(12.0, -12.0), egui::Align2::LEFT_BOTTOM, format!("{}°", (angle * 100.0).round() / 100.0));
        }
        if !clicked {
            return;
        }
        match (placing, turned) {
            (true, _) => self.tool = Tool::Rotate { centre: q, start: None, place: false },
            (false, None) => self.tool = Tool::Rotate { centre, start: Some(q), place: false },
            (false, Some(angle)) => self.turn(centre, angle),
        }
    }

    /// With Align's Lock ticked, that what it lined up isn't locked, for want of a line a lock holds to.
    pub(crate) fn say_unlockable(&mut self) {
        if self.align_locks {
            let text = t("Aligned, but not locked: one of the two has no line a lock can hold.").into();
            self.status = Status { text, error: false, folders: Vec::new() };
        }
    }

    /// The padlocks of patterns in the view on screen: a shut one where a pattern on show is locked, while its element is selected or Align is
    /// on, a click on which unlocks it; and the open one Align offers, a click on which locks it.
    pub(crate) fn pattern_locks(&mut self, ui: &mut Ui, m: &Model, rect: Rect, on_screen: &dyn Fn(P2) -> Pos2, shown: &Drawing) {
        let p = ui.painter_at(rect);
        let aligning = matches!(self.tool, Tool::Align(_));
        let view = self.upright_view();
        // Off the line on the pattern's side, clear of a wall's fill, where the line passes the middle of the element.
        let spot = |id: Id, (a, b): (P2, P2)| {
            let c = middle(m, view, id)?;
            let u = (b - a).unit();
            let foot = on_screen(a + u * (c - a).dot(u));
            let to = on_screen(c) - foot;
            let at = foot + if to.length() > 1.0 { to.normalized() } else { vec2(0.0, -1.0) } * (BADGE + 4.0);
            Some(pos2(
                at.x.clamp(rect.left() + 12.0, rect.right() - 12.0),
                at.y.clamp(rect.top() + 12.0, (rect.bottom() - BAR).max(rect.top() + 12.0)),
            ))
        };
        let click = |id: Id, at: Pos2, shut: bool, name: &str| {
            let r = ui.interact(
                Rect::from_center_size(at, egui::Vec2::splat(2.0 * BADGE)),
                ui.scope_id().with(("pattern lock", id)),
                Sense::click(),
            );
            r.widget_info(|| WidgetInfo::selected(Role::CheckBox, true, shut, t(name)));
            badge(&p, at, shut, r.hovered());
            (r.hovered(), r.clicked())
        };
        let mut unlock = None;
        for id in m.lookup().pattern_locked() {
            if !(aligning || self.selection.contains(&id)) || !shown.owners.contains(&Some(id)) {
                continue;
            }
            let Some(place) = self.pattern_place(m, id) else { continue };
            let Some(l) = m.elements.get(id).and_then(|e| lock::lock_of(e, place)) else { continue };
            let line = match view {
                Some(view) => lock::follows(m, id, place, l).and_then(|line| side::in_view(m, view, id, line)),
                None => m.reference_line(&l.to).ok(),
            };
            let Some(at) = line.and_then(|line| spot(id, line)) else { continue };
            let (hovered, clicked) = click(id, at, true, "Unlock pattern");
            self.over_dimension_control |= hovered;
            if clicked {
                unlock = Some((id, place));
            }
        }
        if let Some((id, at)) = unlock {
            self.change_pattern(id, Some(at), json!({"id": id, "pattern_lock": null}), json!({"lock": null}));
        }
        let Some((id, on, line)) = self.drawing.pattern_offer.filter(|_| aligning) else { return };
        let Some(at) = spot(id, line) else { return };
        let (hovered, clicked) = click(id, at, false, "Lock pattern");
        self.over_dimension_control |= hovered;
        let mut params = json!({"id": id, "lock": on});
        if let Some(view) = view {
            params["view"] = json!(view);
        }
        if clicked && self.run("align_pattern", params).is_some() {
            self.drawing.pattern_offer = None;
        }
    }
}

/// Element `id` as people call it: a level by its name, a grid by its number, else as [`canvas::named`] has it.
fn called(m: &Model, id: Id) -> String {
    match m.elements.get(id) {
        Some(Element::Level(l)) => l.name.clone(),
        Some(Element::Grid(g)) => format!("{} {}", crate::lang::category("grid", false), g.name),
        _ => canvas::named(m, id),
    }
}

/// What a command's reply `v` says of the patterns of `m` it unlocked, for the status line.
pub(crate) fn unlocked(m: &Model, v: &serde_json::Value) -> Option<String> {
    let list = v["unlocked"].as_array().filter(|l| !l.is_empty())?;
    match (list.as_slice(), list.first()?["from"].as_u64().filter(|id| m.elements.get(*id).is_some())) {
        ([_], Some(from)) => Some(tf("Pattern unlocked: it no longer follows {}.", &[&called(m, from)])),
        _ => Some(t("Pattern unlocked: it stays where it is.").into()),
    }
}
