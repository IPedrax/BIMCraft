//! The eyedropper and the syringe, as Archicad has them: Alt+click takes an element's settings and takes up the tool that makes its
//! like, set to them; Ctrl+Alt+click (⌘+Option+click on a Mac) gives them to the element clicked. What a setting is, and the change, are
//! the core's (`pick_up_settings`, `inject_settings`).

use bimcraft_core::ids::Guid;
use bimcraft_core::model::{Element, Id, Location};
use bimcraft_core::transfer::{TOP_STOREYS, level_up};
use bimcraft_i18n::msg;
use egui::Modifiers;
use serde_json::{Value, json};

use crate::icons::Icon;
use crate::lang::{t, tf};
use crate::{BimApp, Status, Tool};

/// What a click takes or gives, by the keys held.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Transfer {
    PickUp,
    Inject,
}

impl Transfer {
    pub(crate) fn icon(self) -> Icon {
        match self {
            Transfer::PickUp => Icon::Eyedropper,
            Transfer::Inject => Icon::Syringe,
        }
    }
}

fn said(text: String, error: bool) -> Status {
    Status { text, error, folders: Vec::new() }
}

/// A tool that makes something and has no point of it down yet: a click with the keys held is not one of its points.
fn waits(tool: &Tool) -> bool {
    match tool {
        Tool::Wall(p)
        | Tool::Mass(p)
        | Tool::ExtrusionRoof(p)
        | Tool::Stair(p)
        | Tool::Ramp(p)
        | Tool::Railing(p)
        | Tool::DetailLine(p) => p.is_empty(),
        Tool::SketchLine(p) => p.is_empty(),
        Tool::Dimension(_, r) | Tool::Angular(r) | Tool::Round(_, r) => r.is_empty(),
        Tool::Run(_, p) => p.is_none(),
        Tool::Truss(p) => p.is_none(),
        Tool::Shaft(p) | Tool::RoomSeparator(p) | Tool::Grid(p) | Tool::ReferencePlane(p) | Tool::SpotCoordinate(p) | Tool::Section(p) => {
            p.is_none()
        }
        Tool::Door
        | Tool::Window
        | Tool::Floor
        | Tool::Ceiling
        | Tool::Roof
        | Tool::Soffit
        | Tool::Column
        | Tool::Stand(_)
        | Tool::Component
        | Tool::Room
        | Tool::Text
        | Tool::Spot
        | Tool::SpotSlope
        | Tool::NorthArrow
        | Tool::Tag
        | Tool::MaterialTag
        | Tool::Keynote
        | Tool::Elevation => true,
        _ => false,
    }
}

impl BimApp {
    /// The eyedropper or the syringe, by the keys held: with Modify, or with a tool that has nothing down yet, one that has only opened
    /// its contour (the Floor tool's) among them.
    pub(crate) fn transfer_keys(&self, mods: Modifiers) -> Option<Transfer> {
        if !mods.alt || mods.shift || self.passive {
            return None;
        }
        let ready = match &self.sketch {
            Some(sketch) => sketch.untouched() && waits(&self.tool),
            None => self.tool == Tool::Modify || waits(&self.tool),
        };
        // Where a click already answers a question, it goes on answering it.
        let asked = self.outline_pending
            || self.roof_edge_edit.is_some()
            || self.railing_hosts.is_some()
            || self.dimension_refs_edit.is_some()
            || self.work_plane_picking().is_some()
            || self.group_pick().is_some();
        (ready && !asked).then_some(if mods.command { Transfer::Inject } else { Transfer::PickUp })
    }

    /// The eyedropper's or the syringe's click on `found`.
    pub(crate) fn transfer_click(&mut self, transfer: Transfer, found: Option<Id>) {
        match transfer {
            Transfer::PickUp => self.pick_up_parameters(found, true),
            Transfer::Inject => self.inject_parameters(found.as_slice()),
        }
    }

    /// Takes the settings of `from`, and sets the tool that makes its like to them. With `arm`, as Alt+click does, that tool is taken up
    /// too; the ribbon's button leaves Modify in hand, for the next element to be selected.
    pub(crate) fn pick_up_parameters(&mut self, from: Option<Id>, arm: bool) {
        let model = std::sync::Arc::clone(&self.session.model);
        let Some((id, e)) = from.and_then(|id| Some((id, model.elements.get(id)?))) else {
            self.status = said(t(msg!("Pick Up Parameters: click an element, or select one first.")).into(), true);
            return;
        };
        let Some(reply) = self.run("pick_up_settings", json!({"from": id})) else { return };
        self.status = Status::default();
        if arm {
            if self.sketch.is_some() {
                self.cancel_sketch();
            }
            self.take_tool_like(id);
        }
        self.take_defaults(e, &reply["settings"]);
        let kind = crate::lang::category(reply["category"].as_str().unwrap_or_default(), false);
        self.transfer_held = Some(reply);
        // Why the tool could not begin here, as a floor's in a section, stays said.
        if !self.status.error {
            let text = tf("Parameters picked up: {}. Ctrl+Alt+click gives them to another.", &[&kind]);
            self.status = said(text, false);
        }
    }

    /// Gives `ids` what the eyedropper holds.
    pub(crate) fn inject_parameters(&mut self, ids: &[Id]) {
        let Some(mut params) = self.transfer_held.clone() else {
            self.status = said(t(msg!("Inject Parameters: pick up an element's parameters first, with Alt+click.")).into(), true);
            return;
        };
        let model = &self.session.model;
        let ids: Vec<Id> = ids.iter().copied().filter(|id| model.elements.get(*id).is_some()).collect();
        if ids.is_empty() {
            self.status = said(t(msg!("Inject Parameters: click an element, or select some first.")).into(), true);
            return;
        }
        let category = params["category"].as_str().unwrap_or_default().to_owned();
        if !ids.iter().any(|id| model.elements.get(*id).is_some_and(|e| model.filed_category(e) == category)) {
            let kind = crate::lang::category(&category, false);
            self.status = said(tf("Inject Parameters: the parameters held ({}) go only to elements of the same kind.", &[&kind]), true);
            return;
        }
        // A contour with no line yet has nothing to lose, and Ctrl+Z would be its own, not what is given here.
        if self.sketch.is_some() {
            self.cancel_sketch();
        }
        params["ids"] = json!(ids);
        if let Some(reply) = self.run("inject_settings", params) {
            let n = reply["modified"].as_array().map_or(0, Vec::len);
            self.status = said(tf("Parameters given to {} element(s)", &[&n.to_string()]), false);
        }
    }

    /// What the tools keep of `settings`, those of `e`: its type, and what their options show.
    fn take_defaults(&mut self, e: &Element, settings: &Value) {
        let word = |k: &str| settings[k].as_str().map(str::to_owned);
        let category = e.category();
        if let Some(name) = word("type") {
            match (e, word("family")) {
                (Element::Component(_), Some(family)) => _ = self.pick_to_place(family, name),
                (_, family) => {
                    match family {
                        Some(family) => _ = self.opening_families.insert(category, family),
                        None => _ = self.opening_families.remove(category),
                    }
                    self.types.insert(category, name);
                }
            }
        }
        match e {
            Element::Wall(w) => {
                (self.wall_top, self.wall_height) = self.picked_top(w.level, settings, &self.wall_height);
                self.wall_location = serde_json::from_value::<Location>(settings["location"].clone()).unwrap_or_default();
            }
            Element::Column(c) => (self.column_top, self.column_height) = self.picked_top(c.level, settings, &self.column_height),
            Element::DetailLine(l) => self.line_style.clone_from(&l.style),
            _ => {}
        }
    }

    /// The top the next one is drawn with, as the Options Bar keeps it, and its height: up to the next level on whichever storey it is
    /// drawn, to one farther up, or at a height.
    fn picked_top(&self, level: Guid, settings: &Value, height: &str) -> (Option<Option<Id>>, String) {
        let m = &self.session.model;
        match settings[TOP_STOREYS].as_u64().and_then(|n| usize::try_from(n).ok()) {
            Some(1) => (None, height.to_owned()),
            Some(n) => (level_up(m, level, n).and_then(|g| m.elements.id(g)).map(Some), height.to_owned()),
            None => (Some(None), settings["height"].as_f64().map_or_else(|| height.to_owned(), |h| m.field(h))),
        }
    }
}
