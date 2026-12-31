//! Revisions on Sheet, from a sheet's Properties: the project's revisions, ticked for the sheets picked. One a cloud puts on all
//! of them is ticked and stays so, as an issued one does as it is; one on some of the sheets shows as mixed. OK runs
//! `sheet_revisions`, one step of Undo for all the sheets.

use std::collections::BTreeMap;

use bimcraft_core::ids::Guid;
use bimcraft_core::model::{Id, Model};
use bimcraft_core::revisions::Revision;
use egui::{Align, Checkbox, Context, Id as UiId, Layout, RichText, Ui};
use serde_json::json;

use crate::BimApp;
use crate::lang::{t, tf};
use crate::popup::Modal;
use crate::style::pal;

pub(crate) struct Dialog {
    sheets: Vec<Guid>,
    /// What was ticked here, or cleared.
    ticks: BTreeMap<Guid, bool>,
    error: Option<String>,
}

impl BimApp {
    pub(crate) fn open_sheet_revisions(&mut self, ids: &[Id]) {
        let m = &self.session.model;
        let sheets: Vec<Guid> = ids.iter().filter(|id| m.sheet(**id).is_some()).map(|id| m.guid(*id)).collect();
        if !sheets.is_empty() {
            self.sheet_revisions = Some(Dialog { sheets, ticks: BTreeMap::new(), error: None });
        }
    }

    pub(crate) fn sheet_revisions_window(&mut self, ctx: &Context) {
        let Some(mut d) = self.sheet_revisions.take() else { return };
        let m = std::sync::Arc::clone(&self.session.model);
        let (mut ok, mut cancel) = (false, false);
        let title = match d.sheets.as_slice() {
            [one] => tf("Revisions on Sheet {}", &[m.sheet(*one).map_or("", |s| s.number.as_str())]),
            all => tf("Revisions on {} sheets", &[&all.len().to_string()]),
        };
        let r =
            Modal::new(UiId::unique("revisions-on-sheet"), title).icon(crate::icons::Icon::RevisionCloud).width(480.0).show(ctx, |ui| {
                crate::popup::body(ui, |ui| {
                    d.list(ui, &m);
                    if let Some(e) = &d.error {
                        ui.label(RichText::new(e.as_str()).color(pal().error));
                    }
                });
                crate::popup::footer(ui, |ui| {
                    ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                        cancel = ui.button(t("Cancel")).clicked();
                        ok = ui.add(crate::popup::primary(t("OK"))).clicked();
                    });
                });
            });
        if ok && !d.ticks.is_empty() {
            let of = |on: bool| d.ticks.iter().filter(|(_, v)| **v == on).map(|(g, _)| *g).collect::<Vec<_>>();
            let p = json!({"sheets": d.sheets, "add": of(true), "remove": of(false)});
            d.error = self.exec("sheet_revisions", &p).err();
        }
        if !(ok && d.error.is_none() || cancel || r.should_close()) {
            self.sheet_revisions = Some(d);
        }
    }
}

impl Dialog {
    fn list(&mut self, ui: &mut Ui, m: &Model) {
        if m.current_revisions().next().is_none() {
            ui.label(RichText::new(t("No revisions yet. View > Revisions makes them.")).color(pal().muted));
        }
        let numbers = m.revision_numbers();
        for (i, r) in m.current_revisions() {
            self.row(ui, m, r, super::named(m, &numbers, i));
        }
    }

    fn row(&mut self, ui: &mut Ui, m: &Model, r: &Revision, name: String) {
        let why: Vec<_> = self.sheets.iter().map(|s| m.why_on_sheet(r.guid, *s)).collect();
        let on = |w: &bimcraft_core::revisions::Why| w.cloud || w.ticked || w.issued;
        let held = r.issued || why.iter().all(|w| w.cloud);
        let now = self.ticks.get(&r.guid).copied();
        let mut ticked = now.unwrap_or_else(|| why.iter().all(on));
        let mixed = now.is_none() && !ticked && why.iter().any(on);
        let c = ui.add_enabled(!held, Checkbox::new(&mut ticked, name).indeterminate(mixed));
        if c.changed() {
            self.ticks.insert(r.guid, ticked);
        }
        c.on_disabled_hover_text(if r.issued { t("It is issued: clear Issued first") } else { t("It shows a cloud of this revision") });
    }
}
