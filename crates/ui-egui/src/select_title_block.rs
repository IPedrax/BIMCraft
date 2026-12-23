//! Select Title Block, as Revit's New Sheet dialog and its Title Block tool: the project's title block families' types and
//! None, and Load… for a family file. For New Sheet, OK makes a sheet with the one picked (`sheet {title_block}`); for the
//! Title Block button (TB) on an open sheet, OK puts it there in place of the one it has, or takes it off
//! (`title_block {sheet, type}`).

use bimcraft_core::model::{Id, Model};
use egui::{Context, Id as UiId, RichText, ScrollArea};
use serde_json::json;

use crate::lang::t;
use crate::popup::Modal;
use crate::{BimApp, Sheet};

/// The dialog: for a new sheet (`sheet` none) or the sheet given, and the choice picked: `Family: Type`, or none for None.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct SelectTitleBlock {
    pub(crate) sheet: Option<Id>,
    pub(crate) picked: Option<String>,
}

/// Each type of each of the project's title block families, as `Family: Type`, in the order they are listed.
pub(crate) fn choices(m: &Model) -> Vec<String> {
    m.families.iter().filter(|(_, f)| f.is_title_block()).flat_map(|(n, f)| f.types.keys().map(move |t| format!("{n}: {t}"))).collect()
}

impl BimApp {
    /// Select Title Block, for sheet `sheet` (picked on the one it has) or for a new sheet (picked on the first, which a
    /// project with none makes the Default Title Block of).
    pub(crate) fn open_select_title_block(&mut self, sheet: Option<Id>) {
        let m = &self.session.model;
        let all = choices(m);
        let picked = match sheet {
            Some(id) => m.title_block_on(id).map(|(_, a)| format!("{}: {}", a.family, a.type_name)),
            None => all.first().cloned().or_else(|| Some(String::new())),
        };
        self.select_title_block = Some(SelectTitleBlock { sheet, picked });
    }

    /// The Title Block tool (TB): Select Title Block for the sheet open, or a word on the status bar that it needs one.
    pub(crate) fn title_block_tool(&mut self) {
        match self.sheet {
            Sheet::Paper(id) => self.open_select_title_block(Some(id)),
            _ => {
                self.status = crate::Status { text: t("Open a sheet to put a title block on it").into(), error: true, folders: Vec::new() };
            }
        }
    }

    /// Select Title Block, while it's open.
    pub(crate) fn select_title_block_window(&mut self, ctx: &Context) {
        let Some(mut d) = self.select_title_block.take() else { return };
        let all = choices(&self.session.model);
        let (mut ok, mut cancel, mut load, mut library) = (false, false, false, false);
        let title = if d.sheet.is_some() { t("Title Block") } else { t("New Sheet") };
        let r = Modal::new(UiId::unique("select-title-block"), title).width(420.0).show(ctx, |ui| {
            crate::popup::body(ui, |ui| {
                ui.label(RichText::new(t("Select titleblocks:")).strong());
                ScrollArea::vertical().id_salt("title-block-choices").max_height(260.0).show(ui, |ui| {
                    // A project with none yet: the Default Title Block, made as the sheet is.
                    if all.is_empty() && d.sheet.is_none() {
                        let is = d.picked.as_deref() == Some("");
                        if ui.selectable_label(is, t("Default Title Block")).clicked() {
                            d.picked = Some(String::new());
                        }
                    }
                    for c in &all {
                        if ui.selectable_label(d.picked.as_ref() == Some(c), c).clicked() {
                            d.picked = Some(c.clone());
                        }
                    }
                    if ui.selectable_label(d.picked.is_none(), t("None")).clicked() {
                        d.picked = None;
                    }
                });
                let tip = t("Load Family: a title block family saved as a .bimf file");
                if ui.button(t("Load…")).on_hover_text(tip).clicked() {
                    load = true;
                }
                let tip = t("Starter Library: BIMCraft's title blocks, and those of your library files");
                if ui.button(t("Starter Library…")).on_hover_text(tip).clicked() {
                    library = true;
                }
            });
            crate::popup::footer(ui, |ui| {
                ui.horizontal(|ui| {
                    ok = ui.button(t("OK")).clicked();
                    cancel = ui.button(t("Cancel")).clicked();
                });
            });
        });
        if cancel || r.should_close() {
            return;
        }
        if load {
            let dialog = rfd::AsyncFileDialog::new().add_filter(t("BIMCraft family"), &bimcraft_core::files::FAMILIES);
            self.ask_file(ctx, dialog, false, |app, path| app.load_family_file(&path));
        }
        if library {
            self.open_starter_library(ctx, Some("title_block"), crate::starter_library::Back::TitleBlock(d));
            return;
        }
        if !ok {
            self.select_title_block = Some(d);
            return;
        }
        let which = match &d.picked {
            None => json!("none"),
            Some(c) if c.is_empty() => serde_json::Value::Null,
            Some(c) => json!(c),
        };
        match d.sheet {
            Some(sheet) => {
                if self.run("title_block", json!({"sheet": sheet, "type": which})).is_none() {
                    self.select_title_block = Some(d);
                }
            }
            None => {
                let p = if which.is_null() { json!({}) } else { json!({"title_block": which}) };
                match self.run("sheet", p).and_then(|made| made["id"].as_u64()) {
                    Some(id) => self.open_sheet(Sheet::Paper(id)),
                    None => self.select_title_block = Some(d),
                }
            }
        }
    }
}
