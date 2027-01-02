//! The tick boxes at the ends of a selected grid's line in a plan, which show its head there or hide it in that view, and the
//! same two in Properties for plans, sections and elevations. What the view keeps is the core's (`Override::heads`), each
//! change one `graphics`.

use bimcraft_core::graphics::{self, Look};
use bimcraft_core::model::{Element, Id, Model};
use bimcraft_core::render::{self, View};
use bimcraft_i18n::msg;
use egui::accesskit::Role;
use egui::{Rect, Sense, Ui, WidgetInfo, vec2};
use serde_json::{Value, json};

use crate::lang::{t, tf};
use crate::levelheads::{BOX, tick_box};
use crate::{BimApp, Sheet, Tool};

impl BimApp {
    /// The grids selected in the view on screen, when its graphics are its own and draw grids' heads; and the view.
    fn grid_heads_in_hand(&self) -> Option<(Id, Vec<Id>)> {
        let (Sheet::Plan(view) | Sheet::Ceiling(view) | Sheet::Section(view)) = self.sheet else { return None };
        self.graphic_view()?;
        let m = &self.session.model;
        let grids: Vec<Id> = self.selection.iter().copied().filter(|id| matches!(m.elements.get(*id), Some(Element::Grid(_)))).collect();
        (!grids.is_empty()).then_some((view, grids))
    }

    /// Each of `grids` with its head at `end` (0 its start, 1 its end) shown or hidden in `view`, as one command.
    fn set_grid_heads(&mut self, view: Id, grids: &[Id], end: usize, on: bool) {
        let m = &self.session.model;
        let look = Look::of(m, view);
        let elements: serde_json::Map<String, Value> = grids
            .iter()
            .map(|&id| {
                let mut ends = look.grid_heads(id);
                ends[end] = on;
                (id.to_string(), json!({"heads": graphics::grid_heads_patch(m, view, id, ends)}))
            })
            .collect();
        self.run("graphics", json!({"view": view, "elements": elements}));
    }

    /// The tick box past each end of the grids selected with Modify, over plan `key` in `rect` through `view`.
    pub(crate) fn grid_head_boxes(&mut self, ui: &mut Ui, m: &Model, view: &View, rect: Rect, key: Id) {
        if self.tool != Tool::Modify || self.passive || self.sketch.is_some() || self.canvas.dragging() {
            return;
        }
        let Some((_, grids)) = self.grid_heads_in_hand().filter(|(on, _)| *on == key) else { return };
        let p = ui.painter_at(rect);
        let mut clicked = None;
        for id in grids {
            let (Some(Element::Grid(g)), Some(marks)) = (m.elements.get(id), render::grid_marks(m, key, id, view)) else { continue };
            for (end, mark) in marks.into_iter().enumerate() {
                let past = mark.past + if mark.on { BOX } else { BOX * 2.0 };
                let at = rect.min + vec2(mark.at.0 + mark.out.0 * past, mark.at.1 + mark.out.1 * past);
                if !rect.shrink(BOX / 2.0).contains(at) {
                    continue;
                }
                // It takes the press too, so a drag that starts on it moves nothing and boxes nothing.
                let hit = Rect::from_center_size(at, vec2(BOX, BOX));
                let r = ui.interact(hit, ui.scope_id().with(("grid head", id, end)), Sense::click_and_drag());
                let label = if end == 0 { tf("Head at the start of {}", &[&g.name]) } else { tf("Head at the end of {}", &[&g.name]) };
                r.widget_info(|| WidgetInfo::selected(Role::CheckBox, true, mark.on, label.clone()));
                let over = r.hovered() || r.dragged();
                if over {
                    self.over_dimension_control = true;
                }
                p.extend(tick_box(at, mark.on, over));
                if r.on_hover_text(t(msg!("Shows or hides the grid's head at this end, in this view only."))).clicked() {
                    clicked = Some((id, end, !mark.on));
                }
            }
        }
        if let Some((id, end, on)) = clicked {
            self.set_grid_heads(key, &[id], end, on);
        }
    }

    /// The selected grids' heads in the view on screen, in Properties: a tick box for each end.
    pub(crate) fn grid_head_rows(&mut self, ui: &mut Ui, m: &Model, ids: &[Id]) {
        let Some((view, grids)) = self.grid_heads_in_hand().filter(|(_, grids)| ids.iter().all(|id| grids.contains(id))) else {
            return;
        };
        let group = msg!("Heads in This View");
        let open = !self.collapsed.contains(group);
        if crate::properties::group_header(ui, t(group), open) && !self.collapsed.remove(group) {
            self.collapsed.insert(group);
        }
        if !open {
            return;
        }
        let look = Look::of(m, view);
        let mut change = None;
        crate::properties::grid(ui, "grid-heads", |ui| {
            for (end, name) in [msg!("Head at Start"), msg!("Head at End")].into_iter().enumerate() {
                let shown: Vec<bool> = grids.iter().map(|&id| look.grid_heads(id)[end]).collect();
                let mut on = shown.iter().all(|on| *on);
                let mixed = !on && shown.contains(&true);
                let label = ui.label(t(name));
                if ui.add(egui::Checkbox::new(&mut on, "").indeterminate(mixed)).labelled_by(label.id).changed() {
                    change = Some((end, on));
                }
                ui.end_row();
            }
        });
        if let Some((end, on)) = change {
            self.set_grid_heads(view, &grids, end, on);
        }
    }
}
