//! Graphic overrides copied and pasted: an element's to other elements, from Override on the right-click menu
//! ([views and graphics](../../../docs/areas/views-and-graphics.md#copying-graphic-overrides)).

use bimcraft_core::model::Id;
use bimcraft_i18n::msg;
use serde_json::json;

use crate::lang::{t, tf};
use crate::{BimApp, Status};

impl BimApp {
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
        self.status = Status { text: text.into(), error: false, folders: Vec::new() };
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
            self.status =
                Status { text: tf("Graphic overrides pasted on {} elements.", &[&n.to_string()]), error: false, folders: Vec::new() };
        }
    }
}
