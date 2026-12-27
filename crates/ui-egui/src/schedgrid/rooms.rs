//! Rooms not placed yet, in the window: added and unplaced from a room schedule's bar, and placed by the Room tool, which
//! takes the one picked in its Options Bar and goes on to the next.

use bimcraft_core::model::{Element, Id, Schedule};
use bimcraft_core::rooms::unplaced;
use bimcraft_i18n::msg;
use egui::{ComboBox, Ui};
use serde_json::{Value, json};

use super::Asked;
use crate::lang::{t, tf};
use crate::{BimApp, Sheet, Tool};

impl BimApp {
    /// The bar's Rooms menu, of a room schedule.
    pub(super) fn rooms_menu(&mut self, ui: &mut Ui, sc: &Schedule, asked: &mut Asked) {
        if sc.category() != "room" || sc.takeoff.is_some() {
            return;
        }
        let (mut out, mut placed) = (Vec::new(), Vec::new());
        for &id in &self.selection {
            match self.session.model.elements.get(id) {
                Some(Element::UnplacedRoom(_)) => out.push(id),
                Some(Element::Room(_)) => placed.push(id),
                _ => {}
            }
        }
        ui.menu_button(t(msg!("Rooms")), |ui| {
            if ui.button(t(msg!("Add Room"))).on_hover_text(t(msg!("A room in the schedule, to place on a plan later"))).clicked() {
                ui.close();
                if let Some(id) = self.run("room_add", json!({"rooms": [{}]})).and_then(|r| r["ids"][0].as_u64()) {
                    asked.pick = Some((vec![id], egui::Modifiers::NONE));
                }
            }
            let some = !unplaced::all(&self.session.model).is_empty();
            let tip = t(msg!("Click inside walls to place the room picked here, then the next one not placed yet"));
            if ui.add_enabled(some, egui::Button::new(t(msg!("Place Room")))).on_hover_text(tip).clicked() {
                ui.close();
                self.place_rooms(out.first().copied());
            }
            let tip = t(msg!("Take the rooms picked off their plans, and their tags with them; they stay in the schedule"));
            if ui.add_enabled(!placed.is_empty(), egui::Button::new(t(msg!("Unplace Room")))).on_hover_text(tip).clicked() {
                ui.close();
                self.run("room_unplace", json!({"ids": placed}));
            }
        });
    }

    /// The Room tool on a plan, with `first` to place, or the first room not placed yet.
    fn place_rooms(&mut self, first: Option<Id>) {
        let model = std::sync::Arc::clone(&self.session.model);
        let first = first.or_else(|| unplaced::all(&model).first().map(|(id, _)| *id));
        // The plan opened last, else the lowest level's.
        let open = self.views.iter().rev().copied().find(|v| matches!(v, Sheet::Plan(k) if model.plan_level(*k).is_some()));
        let Some(plan) = open.or_else(|| model.levels().first().map(|(id, _)| Sheet::Plan(*id))) else { return };
        self.open_sheet(plan);
        self.set_tool(Tool::Room);
        self.room_to_place = first;
    }

    /// The Room tool's Options Bar: which room a click places, a new one or one of the schedule's. Nothing while every room
    /// has a place.
    pub(crate) fn room_options(&mut self, ui: &mut Ui) {
        let model = std::sync::Arc::clone(&self.session.model);
        let rooms = unplaced::all(&model);
        if rooms.is_empty() {
            return;
        }
        let said = |r: &unplaced::UnplacedRoom| format!("{} {}", r.number, r.name);
        let new = t(msg!("New")).to_string();
        let shown = rooms.iter().find(|(id, _)| Some(*id) == self.room_to_place).map_or(new.clone(), |(_, r)| said(r));
        let l = ui.label(t("Room:"));
        ComboBox::from_id_salt("room-to-place")
            .selected_text(shown)
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut self.room_to_place, None, new);
                for (id, r) in &rooms {
                    ui.selectable_value(&mut self.room_to_place, Some(*id), said(r));
                }
            })
            .response
            .labelled_by(l.id);
        ui.label(tf(msg!("Not placed: {}"), &[&rooms.len().to_string()]));
    }

    /// A click of the Room tool at `at`, on `level`: the room picked, or a new one.
    pub(crate) fn place_room(&mut self, at: Value, level: Id) {
        let waiting = |app: &BimApp| -> Vec<Id> { unplaced::all(&app.session.model).into_iter().map(|(id, _)| id).collect() };
        let before = waiting(self);
        let Some(id) = self.room_to_place.filter(|id| before.contains(id)) else {
            self.room_to_place = None;
            let p = self.typed("room", json!({"point": at, "level": level}));
            self.run("room", p);
            return;
        };
        if self.run("room", json!({"point": at, "level": level, "place": id})).is_some() {
            // On to the one after it, or round to the first left.
            let next = before.iter().skip_while(|x| **x != id).nth(1).or_else(|| before.iter().find(|x| **x != id));
            self.room_to_place = next.copied();
        }
    }
}
