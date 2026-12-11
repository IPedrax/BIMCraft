//! What a view's graphics are asked of by shortcut: Wireframe (WF), Hidden Line (HL) and Shaded (SD) for the 3D view (`visual_style`), and Hide Element
//! (EH) and Hide Category (VH) for the selection in the view shown (`graphics`, as egui's `graphics.rs` runs them). A child of `app` so it reaches
//! the private handlers. The dialogs behind Visibility/Graphics, the temporary hide and isolate, and the unhide commands are not here yet.

use std::collections::BTreeSet;

use bimcraft_core::graphics::{self, VisualStyle};
use bimcraft_core::ids::Id;
use serde_json::json;

use super::App;
use crate::clip;
use crate::lang::t;
use crate::views::ViewKind;

impl App {
    /// WF, HL and SD: how the 3D view draws its surfaces. In another view it says there is none to set. True: the shortcut was understood.
    pub fn orbit_visual_style(&mut self, style: VisualStyle) -> bool {
        match self.view {
            ViewKind::View3D(view) => {
                self.run("visual_style", &json!({"view": view.map_or(json!("{3D}"), |id| json!(id)), "style": style.name()}));
            }
            _ => self.message = Some(t("visual styles are for the 3D view: open it from the Project Browser").to_string()),
        }
        true
    }

    /// EH and VH: the selected elements, or with `category` all the selected elements' categories, hidden in the view shown (a plan, a ceiling
    /// plan, a section or an elevation, a 3D view). In any other view it says there are no graphics to override. True: it was understood.
    pub fn view_hide_selection(&mut self, category: bool) -> bool {
        let view = match self.view {
            ViewKind::Plan(_) | ViewKind::Ceiling(_) | ViewKind::Section(_) | ViewKind::View3D(_) => clip::view_value(self.view),
            _ => None,
        };
        let Some(view) = view else {
            self.message = Some(t("This view has no graphics to override.").to_string());
            return true;
        };
        let m = std::sync::Arc::clone(&self.session.model);
        let picked: Vec<Id> =
            self.selection.iter().copied().filter(|id| m.elements.get(*id).is_some_and(|e| graphics::drawn(e.category()))).collect();
        if picked.is_empty() {
            self.message = Some(t("select what to hide first").to_string());
            return true;
        }
        let mut p = json!({"view": view});
        if category {
            let cats: BTreeSet<&str> = picked.iter().filter_map(|id| m.elements.get(*id)).map(|e| graphics::category_of(&m, e)).collect();
            p["hide"] = json!(cats);
        } else {
            p["hide_elements"] = json!(picked);
        }
        if self.run("graphics", &p) {
            self.select(Vec::new());
        }
        true
    }
}

#[cfg(test)]
#[path = "viewgraphics_tests.rs"]
mod tests;
