//! The flip arrows of the one door, window or component selected, over the plan: where they stand and which way each turns it
//! is the core's (`Model::flip_arrows`); a click runs `flip`, one Undo step. They are drawn over the kept picture, a set size on
//! the screen, so selecting redraws no plan, and nothing prints them. And what Space flips while a door or window is placed.

use bimcraft_core::flips::FlipWay;
use bimcraft_core::geom::P2;
use bimcraft_core::model::{Element, Flips, Id, Model};
use bimcraft_core::render::{Drawing, View};
use egui::accesskit::Role;
use egui::{CursorIcon, Painter, Pos2, Rect, Sense, Shape, Stroke, Ui, Vec2, WidgetInfo, vec2};
use serde_json::json;

use crate::lang::t;
use crate::style::pal;
use crate::{BimApp, Tool};

/// Half an arrow's length on the screen, and the radius of the disc it stands on, which takes the click.
const HALF: f32 = 9.0;
pub(crate) const DISC: f32 = 12.0;
/// How long an element is on the screen to show its arrows: half as much again as a disc, so there is some of it left to drag.
const SHOWN: f32 = 3.0 * DISC;

/// What a click on an arrow does to `e`, in words.
fn tip(e: &Element, way: FlipWay) -> &'static str {
    match (way, e) {
        (FlipWay::Hand, Element::Component(_)) => t("Flip left/right, about its insertion point"),
        (FlipWay::Facing, Element::Component(_)) => t("Flip front/back, about its insertion point"),
        (FlipWay::Hand, _) => t("Flip left/right (hand)"),
        (FlipWay::Facing, _) => t("Flip inside/outside (facing)"),
    }
}

/// An arrow with a head at each end, middle at `c`, along unit vector `u`.
pub(crate) fn double_arrow(p: &Painter, c: Pos2, u: Vec2, ink: egui::Color32) {
    let n = u.rot90();
    p.line_segment([c - u * (HALF - 4.0), c + u * (HALF - 4.0)], Stroke::new(2.0, ink));
    for s in [-1.0, 1.0] {
        let neck = c + u * s * (HALF - 5.0);
        p.add(Shape::convex_polygon(vec![c + u * s * HALF, neck + n * 4.0, neck - n * 4.0], ink, Stroke::NONE));
    }
}

/// An arrow on the disc that takes its click, middle at `c`.
pub(crate) fn arrow_disc(p: &Painter, c: Pos2, along: Vec2, rim: egui::Color32, ink: egui::Color32) {
    p.circle(c, DISC, pal().surface.gamma_multiply(0.92), Stroke::new(1.0, rim));
    double_arrow(p, c, along, ink);
}

impl BimApp {
    /// The flip arrows of the selection, drawn and clicked. Only of one element alone, with Modify, that this drawing shows and
    /// that isn't pinned.
    pub(crate) fn flip_arrow_overlay(&mut self, ui: &mut Ui, m: &Model, v: &View, rect: Rect, d: &Drawing) {
        let &[id] = self.selection.as_slice() else { return };
        if self.tool != Tool::Modify || self.sketch.is_some() || self.canvas.dragging() || m.is_pinned(id) {
            return;
        }
        let Some(e) = m.elements.get(id) else { return };
        let arrows = m.flip_arrows(id);
        // Zoomed out they would cover it, and take the drag that moves it: Space still turns it.
        if arrows.is_empty() || d.span(id) < SHOWN {
            return;
        }
        let screen = |q: P2| {
            let (x, y) = v.px(q);
            rect.min + vec2(x, y)
        };
        let mut placed: Vec<Pos2> = Vec::new();
        let mut clicked = None;
        let p = ui.painter_at(rect);
        for arrow in arrows {
            let mut c = screen(arrow.at);
            let along = (screen(arrow.at + arrow.along * 1000.0) - c).normalized();
            // Zoomed out, two arrows that would run into each other are moved apart, the second away from the first.
            if let Some(near) = placed.iter().find(|q| q.distance(c) < 2.0 * DISC + 2.0) {
                let away = if near.distance(c) > 0.5 { (c - *near).normalized() } else { along.rot90() };
                c = *near + away * (2.0 * DISC + 2.0);
            }
            placed.push(c);
            if !rect.contains(c) {
                continue;
            }
            // It takes the press too, so a drag that starts on it moves nothing and boxes nothing.
            let hit = Rect::from_center_size(c, Vec2::splat(2.0 * DISC));
            let r = ui.interact(hit, ui.scope_id().with(("flip arrow", id, arrow.way.key())), Sense::click_and_drag());
            let words = tip(e, arrow.way);
            r.widget_info(|| WidgetInfo::labeled(Role::Button, true, words));
            let over = r.hovered() || r.dragged();
            if over {
                self.over_dimension_control = true;
            }
            let (rim, ink) = if over { (pal().hover, pal().hover) } else { (pal().border, pal().accent) };
            arrow_disc(&p, c, along, rim, ink);
            if r.on_hover_cursor(CursorIcon::PointingHand).on_hover_text(words).clicked() {
                clicked = Some(arrow.way);
            }
        }
        if let Some(way) = clicked {
            self.flip_way(m, id, way);
        }
    }

    /// Element `id` turned over `way` from how it stands.
    fn flip_way(&mut self, m: &Model, id: Id, way: FlipWay) {
        let to = match (m.elements.get(id), way) {
            (Some(Element::Door(o) | Element::Window(o)), FlipWay::Hand) => !o.flip_hand,
            (Some(Element::Door(o) | Element::Window(o)), FlipWay::Facing) => !o.flip_facing,
            _ => true,
        };
        self.run("flip", json!({"ids": [id], way.key(): to}));
    }

    /// What the Door or the Window tool's picked type can turn over.
    pub(crate) fn picked_flips(&self, door: bool) -> Flips {
        let m = &self.session.model;
        let (family, ty) = self.opening_pick(if door { "door" } else { "window" });
        match (door, ty) {
            (true, Some(ty)) => m.door_flips(family.as_deref(), &ty),
            (true, None) => Flips::default(),
            (false, _) => m.window_flips(family.as_deref()),
        }
    }

    /// The flips a door or window is placed with, into `params`: its face from the side of the wall the pointer is on (`side`),
    /// its hand from Space; a window's Space turns its face over that too.
    pub(crate) fn place_flipped(&self, params: &mut serde_json::Value, door: bool, side: bool, flips: Flips) {
        if flips.hand {
            params["flip_hand"] = json!(self.opening_flip_hand);
        }
        // A window's face is always the pointer's side: which way it looks out is where it is put, not a flip.
        if flips.facing || !door {
            params["flip_facing"] = json!(side ^ (!door && self.window_flip_facing));
        }
    }

    /// Space while a door or window is placed: a door's hand; a window's face, then its hand with it. False when it has
    /// nothing to turn.
    pub(crate) fn place_space(&mut self, door: bool) -> bool {
        let flips = self.picked_flips(door);
        if door {
            self.opening_flip_hand ^= flips.hand;
            return flips.hand;
        }
        self.opening_flip_hand ^= flips.hand && (self.window_flip_facing || !flips.facing);
        self.window_flip_facing ^= flips.facing;
        flips.any()
    }

    /// The pending hand and face back to as placed.
    pub(crate) fn forget_flips(&mut self) {
        self.opening_flip_hand = false;
        self.window_flip_facing = false;
    }
}
