//! Add to Sheet, over the Revisions window: the sheets a revision isn't on yet, searched by number and name and ticked, as many
//! as it goes on. OK runs `sheet_revisions`, one step of Undo for them all. What is ticked stays so under another search.

use std::collections::BTreeSet;

use bimcraft_core::ids::Guid;
use bimcraft_core::model::Model;
use egui::{Align, Context, Id as UiId, Layout, RichText, Role, ScrollArea, TextEdit, Ui, WidgetInfo};
use serde_json::json;

use crate::BimApp;
use crate::lang::{t, tf};
use crate::popup::Modal;
use crate::style::pal;

/// How tall the sheets' list is, whatever is searched for.
const TALL: f32 = 320.0;

pub(super) struct Adding {
    revision: Guid,
    find: String,
    picked: BTreeSet<Guid>,
    error: Option<String>,
}

impl BimApp {
    pub(super) fn add_to_sheets(&mut self, ctx: &Context, d: &mut super::Dialog) {
        let Some(mut a) = d.adding.take() else { return };
        let m = std::sync::Arc::clone(&self.session.model);
        let Some((i, _)) = m.revision(a.revision) else { return };
        let title = tf("Add {} to Sheets", &[&super::named(&m, &m.revision_numbers(), i)]);
        let (mut ok, mut cancel) = (false, false);
        let r = Modal::new(UiId::unique("revision-add-to-sheets"), title).icon(crate::icons::Icon::RevisionCloud).width(460.0).show(
            ctx,
            |ui| {
                crate::popup::body(ui, |ui| a.body(ui, &m));
                crate::popup::footer(ui, |ui| {
                    ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                        cancel = ui.button(t("Cancel")).clicked();
                        ok = ui.add_enabled(!a.picked.is_empty(), crate::popup::primary(t("OK"))).clicked();
                        ui.label(RichText::new(tf("{} picked", &[&a.picked.len().to_string()])).color(pal().muted));
                    });
                });
            },
        );
        if ok {
            a.error = self.exec("sheet_revisions", &json!({"sheets": a.picked, "add": [a.revision]})).err();
        }
        if !(ok && a.error.is_none() || cancel || r.should_close()) {
            d.adding = Some(a);
        }
    }
}

impl Adding {
    pub(super) fn new(revision: Guid) -> Self {
        Self { revision, find: String::new(), picked: BTreeSet::new(), error: None }
    }

    fn body(&mut self, ui: &mut Ui, m: &Model) {
        let on = m.sheets_of_revision(self.revision);
        let find = self.find.trim().to_lowercase();
        let mut rows: Vec<(String, Guid)> = m
            .sheets()
            .into_iter()
            .map(|id| m.guid(id))
            .filter(|g| !on.contains(g))
            .filter_map(|g| m.sheet(g).map(|s| (if s.name.is_empty() { s.number.clone() } else { format!("{} {}", s.number, s.name) }, g)))
            .filter(|(name, _)| name.to_lowercase().contains(&find))
            .collect();
        rows.sort();
        ui.horizontal(|ui| {
            let edit = TextEdit::singleline(&mut self.find).hint_text(t("Search…")).desired_width(260.0);
            ui.add(edit).widget_info(|| WidgetInfo::labeled(Role::TextInput, true, t("Search sheets")));
            if ui.add_enabled(!rows.is_empty(), egui::Button::new(t("Select All"))).clicked() {
                self.picked.extend(rows.iter().map(|(_, g)| *g));
            }
        });
        ui.add_space(4.0);
        let high = ui.spacing().interact_size.y;
        ScrollArea::vertical().max_height(TALL).min_scrolled_height(TALL).auto_shrink([false, false]).show_rows(
            ui,
            high,
            rows.len(),
            |ui, shown| {
                for (name, g) in rows.get(shown).unwrap_or_default() {
                    let mut on = self.picked.contains(g);
                    if ui.checkbox(&mut on, name).changed() {
                        if on {
                            self.picked.insert(*g);
                        } else {
                            self.picked.remove(g);
                        }
                    }
                }
            },
        );
        if rows.is_empty() {
            ui.label(RichText::new(t("No sheet matches")).color(pal().muted));
        }
        if let Some(e) = &self.error {
            ui.label(RichText::new(e.as_str()).color(pal().error));
        }
    }
}
