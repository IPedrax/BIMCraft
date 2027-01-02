//! Graphic overrides copied and pasted: an element's to other elements, from Override on the right-click menu, and a view's to
//! other views, from the menu of a view in the Project Browser or on the canvas
//! ([views and graphics](../../../docs/areas/views-and-graphics.md#copying-graphic-overrides)).

use bimcraft_core::model::Id;
use bimcraft_i18n::msg;
use serde_json::{Value, json};

use crate::lang::{t, tf};
use crate::{BimApp, Status};

pub(crate) const COPY_VIEW: &str = msg!("Copy View's Graphic Overrides");
pub(crate) const PASTE_VIEW: &str = msg!("Paste View's Graphic Overrides");

impl BimApp {
    fn say(&mut self, text: String) {
        self.status = Status { text, error: false, folders: Vec::new() };
    }

    /// Whether `view` overrides how single elements look, more than hiding them.
    pub(crate) fn view_has_overrides(&self, view: Id) -> bool {
        bimcraft_core::graphics::graphics_of(&self.session.model, view).is_some_and(|g| {
            g.elements.values().any(|o| {
                let mut look = o.clone();
                (look.hidden, look.shown) = (false, false);
                !look.is_empty()
            })
        })
    }

    /// The view Copy View's Graphic Overrides was used on, while the project has it.
    pub(crate) fn view_overrides_from(&self) -> Option<Id> {
        self.view_overrides_held.and_then(|g| self.session.model.elements.id(g))
    }

    pub(crate) fn copy_view_overrides(&mut self, view: Option<Id>) {
        let Some(view) = view else { return };
        self.view_overrides_held = Some(self.session.model.guid(view));
        self.say(t(msg!("Graphic overrides copied: paste them from the right-click menu of another view.")).into());
    }

    /// Paste View's Graphic Overrides: those of the view copied given to views `to`, as commands name them.
    pub(crate) fn paste_view_overrides(&mut self, to: Vec<Value>) {
        let Some(from) = self.view_overrides_from() else { return };
        if let Some(r) = self.run("copy_view_overrides", json!({"from": from, "to": to})) {
            let views = r["views"].as_array().cloned().unwrap_or_default();
            let copied: u64 = views.iter().filter_map(|v| v["copied"].as_u64()).sum();
            self.say(tf("{} graphic overrides pasted in {} views.", &[&copied.to_string(), &views.len().to_string()]));
        }
    }

    /// The one element selected that the view on screen draws, whose overrides there Copy Graphic Overrides keeps.
    pub(crate) fn overrides_source(&self) -> Option<Id> {
        match (self.selection.as_slice(), self.drawn_selection(&self.session.model).as_slice()) {
            ([one], [drawn]) if one == drawn => Some(*one),
            _ => None,
        }
    }

    /// Copy Graphic Overrides: how the view on screen draws the element selected.
    pub(crate) fn copy_overrides(&mut self) {
        let Some(id) = self.overrides_source() else { return };
        let g = self.graphics_now();
        let mut held = g.elements.get(&self.session.model.guid(id)).cloned().unwrap_or_default();
        // Whether the view hides an element is never copied.
        held.hidden = false;
        let text = if held.is_empty() {
            t(msg!("This element has no graphic overrides here: pasted, it takes those of others away."))
        } else {
            t(msg!("Graphic overrides copied: select other elements and paste them from the right-click menu."))
        };
        self.say(text.into());
        self.overrides_held = Some(held);
    }

    /// What of the selection Paste Graphic Overrides gives them to: what the view on screen draws, and groups.
    pub(crate) fn overrides_takers(&self) -> Vec<Id> {
        let (groups, elements) = self.graphic_selection(&self.session.model);
        groups.into_iter().chain(elements).collect()
    }

    /// Paste Graphic Overrides: the elements selected drawn in the view on screen as the one copied from.
    pub(crate) fn paste_overrides(&mut self) {
        let (Some(held), Some(view)) = (self.overrides_held.clone(), self.graphic_view()) else { return };
        let p = json!({"view": view, "override": held, "to": self.overrides_takers()});
        if let Some(n) = self.run("match_overrides", p).and_then(|r| r["matched"].as_u64()) {
            self.say(tf("Graphic overrides pasted on {} elements.", &[&n.to_string()]));
        }
    }
}
