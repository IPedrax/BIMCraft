//! A model pattern picked by Tab from the filled region, floor or toposolid selected: Rotate turns it and Delete puts it back, the
//! element staying as it is; and the padlocks of Align on a pattern (`bimcraft_core::fills::lock`).

use bimcraft_core::fills::lock;
use bimcraft_core::geom::P2;
use bimcraft_core::model::{Element, Id, Model};
use bimcraft_core::render::{Drawing, Part, Prim};
use egui::{Painter, Pos2, Rect, Role, Sense, Shape, Stroke, Ui, WidgetInfo, pos2, vec2};
use serde_json::json;

use crate::canvas::{Place, padlock_on};
use crate::lang::{t, tf};
use crate::style::canvas_pal;
use crate::{BimApp, Sheet, Status, Tool};

/// The lines of element `id`'s pattern, each point where `f` puts it, in `stroke`.
pub(crate) fn paint(p: &Painter, place: Place, d: &Drawing, id: Id, stroke: Stroke, f: &dyn Fn(Pos2) -> Pos2) {
    for ((prim, owner), part) in d.prims.iter().zip(&d.owners).zip(&d.parts) {
        if let (Prim::Line { pts, .. }, Some(o), Part::Pattern) = (prim, owner, part)
            && *o == id
        {
            p.add(Shape::line(pts.iter().map(|q| f(place.pos(*q))).collect(), stroke));
        }
    }
}

/// How big a pattern's padlock's round ground is, its radius in points.
const BADGE: f32 = 10.0;

/// A pattern's padlock on a round ground of its own, so it reads over a wall's fill, a pattern or bare canvas: open, in the accent
/// on the canvas's surface; shut, the other way round.
fn badge(p: &Painter, at: Pos2, shut: bool, hovered: bool) {
    let pal = canvas_pal();
    let ink = if hovered { pal.hover } else { pal.accent };
    let (ground, lock) = if shut { (ink, pal.surface) } else { (pal.surface, ink) };
    p.circle(at, BADGE, ground, Stroke::new(1.0, ink));
    padlock_on(p, at - vec2(0.0, 0.5), shut, lock, ground);
}

/// About the middle of element `e`'s outline.
fn middle(e: &Element) -> Option<P2> {
    let pts: Vec<P2> = match e {
        Element::FilledRegion(r) => r.sketch.iter().flat_map(|l| l.points()).collect(),
        Element::Floor(f) => f.boundary.clone(),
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
    /// The element whose pattern is picked: it is selected alone, in a plan.
    pub(crate) fn picked_pattern(&self) -> Option<Id> {
        self.pattern_picked.filter(|id| self.selection == [*id] && matches!(self.sheet, Sheet::Plan(_) | Sheet::Ceiling(_)))
    }

    /// Tab over a line of the pattern of the element selected alone picks the pattern; again, it goes on to what else is there.
    /// Whether this Tab picked it.
    pub(crate) fn pattern_tab(&mut self, m: &Model, key: Id, at: P2, near: f64) -> bool {
        let &[id] = self.selection.as_slice() else { return false };
        if self.pattern_picked.take() == Some(id) || !m.elements.get(id).is_some_and(|e| lock::of(e).is_some()) {
            return false;
        }
        if bimcraft_core::render::pattern_line_at(m, key, id, at, near).is_none() {
            return false;
        }
        self.pattern_picked = Some(id);
        let text = t("Pattern picked: Rotate turns it, Delete resets it.").into();
        self.status = Status { text, error: false, folders: Vec::new() };
        true
    }

    /// With a pattern picked, Rotate turns it about `centre`. Whether one was.
    pub(crate) fn turn_pattern(&mut self, centre: P2, angle: f64) -> bool {
        let Some(id) = self.picked_pattern() else { return false };
        if self.run("rotate_pattern", json!({"id": id, "about": [centre.0, centre.1], "angle": angle})).is_some() {
            self.tool = Tool::Modify;
        }
        true
    }

    /// With a pattern picked, Delete puts it back from the project's zero, level, and never takes its element. Whether one was.
    pub(crate) fn reset_picked_pattern(&mut self) -> bool {
        let Some(id) = self.picked_pattern() else { return false };
        self.run("modify", json!({"id": id, "pattern_origin": [0, 0], "pattern_angle": 0}));
        true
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

    /// With Align's Lock ticked, that what it lined up isn't locked, for want of a line a lock holds to.
    pub(crate) fn say_unlockable(&mut self) {
        if self.align_locks {
            let text = t("Aligned, but not locked: one of the two has no line a lock can hold.").into();
            self.status = Status { text, error: false, folders: Vec::new() };
        }
    }

    /// The padlocks of patterns in plan `key`: a shut one where a pattern on show is locked, while its element is selected or Align is
    /// on, a click on which unlocks it; and the open one Align offers, a click on which locks it.
    pub(crate) fn pattern_locks(&mut self, ui: &mut Ui, m: &Model, rect: Rect, on_screen: &dyn Fn(P2) -> Pos2, shown: &Drawing) {
        let p = ui.painter_at(rect);
        let aligning = matches!(self.tool, Tool::Align(_));
        // Off the line on the pattern's side, clear of a wall's fill, where the line passes the middle of the element.
        let spot = |id: Id, (a, b): (P2, P2)| {
            let c = middle(m.elements.get(id)?)?;
            let u = (b - a).unit();
            let foot = on_screen(a + u * (c - a).dot(u));
            let to = on_screen(c) - foot;
            let at = foot + if to.length() > 1.0 { to.normalized() } else { vec2(0.0, -1.0) } * (BADGE + 4.0);
            Some(pos2(at.x.clamp(rect.left() + 12.0, rect.right() - 12.0), at.y.clamp(rect.top() + 12.0, rect.bottom() - 12.0)))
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
            let Some((.., Some(l))) = m.elements.get(id).and_then(lock::of) else { continue };
            let Some(at) = m.reference_line(&l.to).ok().and_then(|line| spot(id, line)) else { continue };
            let (hovered, clicked) = click(id, at, true, "Unlock pattern");
            self.over_dimension_control |= hovered;
            if clicked {
                unlock = Some(id);
            }
        }
        if let Some(id) = unlock {
            self.run("modify", json!({"id": id, "pattern_lock": null}));
        }
        let Some((id, on, line)) = self.drawing.pattern_offer.filter(|_| aligning) else { return };
        let Some(at) = spot(id, line) else { return };
        let (hovered, clicked) = click(id, at, false, "Lock pattern");
        self.over_dimension_control |= hovered;
        if clicked && self.run("align_pattern", json!({"id": id, "lock": on})).is_some() {
            self.drawing.pattern_offer = None;
        }
    }
}

/// What a command's reply `v` says of the patterns of `m` it unlocked, for the status line.
pub(crate) fn unlocked(m: &Model, v: &serde_json::Value) -> Option<String> {
    let list = v["unlocked"].as_array().filter(|l| !l.is_empty())?;
    match (list.as_slice(), list.first()?["from"].as_u64().filter(|id| m.elements.get(*id).is_some())) {
        ([_], Some(from)) => Some(tf("Pattern unlocked: it no longer follows {}.", &[&crate::canvas::named(m, from)])),
        _ => Some(t("Pattern unlocked: it stays where it is.").into()),
    }
}
