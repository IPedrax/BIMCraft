//! What a command took from under dimensions (a window given another family, a family edited), said once, in the note over the
//! views' corner: how many, and Show, which goes to them.

use bimcraft_core::geom::P2;
use bimcraft_core::inquiry;
use bimcraft_core::model::{Element, Id};
use egui::Ui;
use serde_json::Value;

use crate::lang::{t, tf};
use crate::{BimApp, Sheet};

/// One dimension that lost a line: its view, what it measures or measured to, and whether it went with it.
#[derive(Clone, Debug)]
pub(crate) struct Lost {
    id: Id,
    view: Option<Id>,
    on: Vec<Id>,
    deleted: bool,
}

impl Lost {
    fn read(v: &Value) -> Option<Lost> {
        let id = |v: &Value| v.as_u64().and_then(|n| Id::try_from(n).ok());
        let on = v["on"].as_array()?.iter().filter_map(id).collect();
        Some(Lost { id: id(&v["id"])?, view: id(&v["view"]), on, deleted: v["deleted"].as_bool()? })
    }
}

impl BimApp {
    /// Command `id` ran and said `reply`: what it took from dimensions, in place of what one before it did. Undo and redo end
    /// the note, since what it names is back.
    pub(crate) fn note_dimensions_lost(&mut self, id: &str, reply: &Value) {
        match reply["dimensions_lost"].as_array() {
            Some(list) => self.dimensions_lost = list.iter().filter_map(Lost::read).collect(),
            None if matches!(id, "undo" | "redo") => self.dimensions_lost.clear(),
            None => {}
        }
    }

    /// The note's line and its Show button, while there is something to show.
    pub(crate) fn dimensions_lost_note(&mut self, ui: &mut Ui) {
        if self.dimensions_lost.is_empty() {
            return;
        }
        let (count, gone) = (self.dimensions_lost.len(), self.dimensions_lost.iter().filter(|l| l.deleted).count());
        let mut said = match count {
            1 => t("1 dimension lost a line it measured to.").to_string(),
            n => tf("{} dimensions lost a line they measured to.", &[&n.to_string()]),
        };
        if gone > 0 {
            said.push(' ');
            said.push_str(&tf("Deleted, with fewer than two left: {}", &[&gone.to_string()]));
        }
        ui.horizontal_wrapped(|ui| {
            ui.label(said);
            if ui.button(t("Show")).clicked() {
                self.show_dimensions_lost();
            }
        });
    }

    /// Opens the view of the first of them, with those of that view that are left selected, and what they measure in sight.
    fn show_dimensions_lost(&mut self) {
        let lost = std::mem::take(&mut self.dimensions_lost);
        let Some(view) = lost.first().map(|l| l.view) else { return };
        let here: Vec<&Lost> = lost.iter().filter(|l| l.view == view).collect();
        let model = std::sync::Arc::clone(&self.session.model);
        let on: Vec<Id> = here.iter().flat_map(|l| l.on.iter().copied()).collect();
        if let Some(view) = view {
            let section = matches!(model.elements.get(view), Some(Element::Section(_) | Element::Elevation(_)));
            self.open_sheet(if section { Sheet::Section(view) } else { Sheet::Plan(view) });
            if let (false, Some([lo, hi])) = (section, inquiry::around(&model, &on)) {
                self.canvas.show(view, P2(lo[0], lo[1]), P2(hi[0], hi[1]));
            }
        }
        self.selection = here.iter().filter(|l| !l.deleted).map(|l| l.id).collect();
        // Those of the other views are still to be shown.
        self.dimensions_lost = lost.into_iter().filter(|l| l.view != view).collect();
    }
}
