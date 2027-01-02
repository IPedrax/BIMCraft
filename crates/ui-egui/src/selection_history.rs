//! Selection History (Manage > Settings, under IDs of Selection): what was selected before, newest first, how many elements and
//! when, and a click selects them again. The window keeps each project's while it is open; how many, Settings > Function says
//! ([the desktop](../../../docs/areas/desktop.md#selection-history)).

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use bimcraft_core::ids::Guid;
use bimcraft_core::model::{Id, Model};
use bimcraft_i18n::msg;
use egui::{Align, Button, Context, Grid, Id as UiId, Layout, RichText, ScrollArea};
use jiff::ZonedDateTime as Zoned;

use crate::icons::Icon;
use crate::lang::{category, t, tf};
use crate::popup::Modal;
use crate::{BimApp, Status};

/// How many selections are kept unless the user says, and the most that can be.
pub const KEPT: usize = 20;
pub const MOST: usize = 200;

/// A selection there was: its elements, by their GUIDs, and when it was made.
#[derive(Clone)]
pub(crate) struct Past {
    of: BTreeSet<Guid>,
    at: Zoned,
}

impl Past {
    /// Its elements the project still has.
    fn ids(&self, m: &Model) -> Vec<Id> {
        self.of.iter().filter_map(|g| m.elements.id(*g)).collect()
    }
}

/// A project's selections, the newest first, and the selection last seen.
#[derive(Clone, Default)]
pub(crate) struct History {
    past: VecDeque<Past>,
    seen: Vec<Id>,
}

impl History {
    /// Notes `selection` if it isn't the one last seen. Picking one more element goes on with the newest, so a selection
    /// gathered one by one is there once, whole; one selected again comes to the top.
    fn note(&mut self, m: &Model, selection: &[Id], most: usize, now: impl FnOnce() -> Zoned) {
        if self.seen != selection {
            let before = std::mem::replace(&mut self.seen, selection.to_vec());
            let of: BTreeSet<Guid> = selection.iter().filter_map(|id| m.elements.guid(*id)).collect();
            if of.is_empty() {
                return;
            }
            let grown = !before.is_empty() && of.len() == before.len() + 1;
            if grown && self.past.front().is_some_and(|p| p.of.len() == before.len() && p.of.is_subset(&of)) {
                self.past.pop_front();
            }
            self.past.retain(|p| p.of != of);
            self.past.push_front(Past { of, at: now() });
        }
        self.past.truncate(most);
    }
}

/// When a selection was made, by the computer's clock: the time today, the date too before that.
fn when(at: &Zoned, now: &Zoned) -> String {
    at.strftime(if at.date() == now.date() { "%H:%M:%S" } else { "%Y-%m-%d %H:%M:%S" }).to_string()
}

/// What `ids` are: `4 Walls, 1 Door`.
fn kinds(m: &Model, ids: &[Id]) -> String {
    let mut count: BTreeMap<&str, usize> = BTreeMap::new();
    for e in ids.iter().filter_map(|id| m.elements.get(*id)) {
        *count.entry(m.filed_category(e)).or_default() += 1;
    }
    count.into_iter().map(|(c, n)| format!("{n} {}", category(c, n > 1))).collect::<Vec<_>>().join(", ")
}

impl BimApp {
    /// Each pass: the selection, noted when it has changed.
    pub(crate) fn note_selection(&mut self) {
        self.selections.note(&self.session.model, &self.selection, self.selections_kept, Zoned::now);
    }

    /// Selection History's window: a row for each selection that still has an element in the project.
    pub(crate) fn selection_history_window(&mut self, ctx: &Context) {
        if !self.selection_history {
            return;
        }
        let model = std::sync::Arc::clone(&self.session.model);
        let now = Zoned::now();
        let rows: Vec<(Vec<Id>, String)> =
            self.selections.past.iter().map(|p| (p.ids(&model), when(&p.at, &now))).filter(|(ids, _)| !ids.is_empty()).collect();
        let (mut close, mut picked) = (false, None);
        let r = Modal::new(UiId::unique("selection-history"), t("Selection History")).icon(Icon::SelectionHistory).width(460.0).show(
            ctx,
            |ui| {
                crate::popup::body(ui, |ui| {
                    if rows.is_empty() {
                        ui.label(t("Nothing has been selected in this project yet."));
                        return;
                    }
                    ui.label(RichText::new(t("Click one to select it again.")).weak());
                    ui.add_space(6.0);
                    ScrollArea::vertical().auto_shrink([false, true]).max_height(360.0).show(ui, |ui| {
                        Grid::new("selection-history-grid").num_columns(3).striped(true).spacing([14.0, 4.0]).show(ui, |ui| {
                            for (i, (ids, at)) in rows.iter().enumerate() {
                                let n = ids.len().to_string();
                                let said = if ids.len() == 1 { t("1 element").to_string() } else { tf("{} elements", &[&n]) };
                                if ui.add(Button::new(said).min_size(egui::vec2(110.0, 0.0))).clicked() {
                                    picked = Some(i);
                                }
                                ui.label(RichText::new(at).monospace());
                                ui.add(egui::Label::new(RichText::new(kinds(&model, ids)).weak()).truncate());
                                ui.end_row();
                            }
                        });
                    });
                });
                crate::popup::footer(ui, |ui| {
                    ui.with_layout(Layout::right_to_left(Align::Min), |ui| close = ui.button(t("Close")).clicked());
                });
            },
        );
        if let Some((ids, _)) = picked.and_then(|i| rows.into_iter().nth(i)) {
            let n = ids.len().to_string();
            self.status = Status { text: tf("Selected {}.", &[&n]), error: false, folders: Vec::new() };
            self.selection = ids;
            close = true;
        }
        if close || r.should_close() {
            self.selection_history = false;
        }
    }

    /// Settings > Function: how many selections the history keeps.
    pub(crate) fn selections_kept_row(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            let l = ui.label(t(msg!("Selections kept in Selection History")));
            let tip = msg!("Selection History (Manage) lists this many of each open project's last selections");
            ui.add(egui::DragValue::new(&mut self.selections_kept).range(1..=MOST)).labelled_by(l.id).on_hover_text(t(tip));
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_time_of_another_day_says_its_date() {
        let now: Zoned = "2027-01-02T09:30:00[UTC]".parse().unwrap();
        assert_eq!(when(&"2027-01-02T08:05:09[UTC]".parse().unwrap(), &now), "08:05:09");
        assert_eq!(when(&"2027-01-01T23:59:00[UTC]".parse().unwrap(), &now), "2027-01-01 23:59:00");
    }
}
