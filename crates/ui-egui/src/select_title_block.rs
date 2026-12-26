//! Select Title Block, as Revit's New Sheet dialog and its Title Block tool: the project's sheet types, each with the title
//! block it names (the one with none among them), then each type of a title block family no sheet type names yet, and Load…
//! for a family file. For New Sheet, OK makes a sheet of the sheet type picked (`sheet {type}`), or of a new one with the
//! title block picked (`sheet {title_block}`); for the Title Block button (TB) on an open sheet, OK gives it that sheet type
//! (`modify {type}`, or `title_block {sheet, type}`), and so that title block and paper.

use bimcraft_core::model::{Id, Model};
use egui::{Context, Id as UiId, RichText, ScrollArea};
use serde_json::json;

use crate::lang::t;
use crate::popup::Modal;
use crate::{BimApp, Sheet};

/// What Select Title Block picks: one of the project's sheet types, or a title block type (`Family: Type`) no sheet type
/// names yet, which OK makes a sheet type of.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Pick {
    SheetType(String),
    TitleBlock(String),
}

/// The dialog: for a new sheet (`sheet` none) or the sheet given, and what is picked.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct SelectTitleBlock {
    pub(crate) sheet: Option<Id>,
    pub(crate) picked: Option<Pick>,
}

/// Each type of each of the project's title block families, as `Family: Type`, in the order they are listed.
pub(crate) fn choices(m: &Model) -> Vec<String> {
    m.families.iter().filter(|(_, f)| f.is_title_block()).flat_map(|(n, f)| f.types.keys().map(move |t| format!("{n}: {t}"))).collect()
}

/// The row of title block type `c` (`Family: Type`): the sheet type that names it, else the title block itself.
pub(crate) fn pick_of(m: &Model, c: String) -> Pick {
    match m.types.sheet.iter().find(|(_, t)| t.title_block.as_ref().is_some_and(|tb| tb.to_string() == c)) {
        Some((n, _)) => Pick::SheetType(n.clone()),
        None => Pick::TitleBlock(c),
    }
}

/// What the dialog lists: each sheet type with the title block it names (none for none), then the title block types no
/// sheet type names.
fn listed(m: &Model) -> Vec<(Pick, String)> {
    let named: Vec<String> = m.types.sheet.values().filter_map(|t| t.title_block.as_ref().map(ToString::to_string)).collect();
    let types = m.types.sheet.iter().map(|(n, ty)| {
        let shown = match &ty.title_block {
            Some(tb) => format!("{n}  ({tb})"),
            None => n.clone(),
        };
        (Pick::SheetType(n.clone()), shown)
    });
    let loose = choices(m).into_iter().filter(|c| !named.contains(c)).map(|c| (Pick::TitleBlock(c.clone()), c));
    types.chain(loose).collect()
}

impl BimApp {
    /// Select Title Block, for sheet `sheet` (picked on its sheet type) or for a new sheet (picked on the first title block).
    pub(crate) fn open_select_title_block(&mut self, sheet: Option<Id>) {
        let m = &self.session.model;
        let picked = match sheet {
            Some(id) => m.sheet_type(id).map(|(n, _)| Pick::SheetType(n.clone())),
            // The first with a title block: a sheet type's, else one no sheet type names yet, else the first sheet type.
            None => {
                let all = listed(m);
                let titled = m.types.sheet.iter().find(|(_, t)| t.title_block.is_some()).map(|(n, _)| Pick::SheetType(n.clone()));
                // Of those no sheet type names, one of the standard's paper first.
                let standard = bimcraft_core::model::paper(m.standard().default_sheet_size());
                let on_standard = |c: &str| {
                    c.split_once(": ").and_then(|(f, t)| m.families.get(f).and_then(|f| f.paper(t))).is_some_and(|p| Some(p) == standard)
                };
                let loose = all
                    .iter()
                    .filter(|(p, _)| matches!(p, Pick::TitleBlock(_)))
                    .min_by_key(|(p, _)| !matches!(p, Pick::TitleBlock(c) if on_standard(c)))
                    .map(|(p, _)| p.clone());
                titled.or(loose).or_else(|| all.first().map(|(p, _)| p.clone()))
            }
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
        let all = listed(&self.session.model);
        let (mut ok, mut cancel, mut load, mut library) = (false, false, false, false);
        let title = if d.sheet.is_some() { t("Title Block") } else { t("New Sheet") };
        let r = Modal::new(UiId::unique("select-title-block"), title).icon(crate::icons::Icon::Sheet).width(420.0).show(ctx, |ui| {
            crate::popup::body(ui, |ui| {
                ui.label(RichText::new(t("Select a sheet type:")).strong());
                ScrollArea::vertical().auto_shrink([false, true]).id_salt("title-block-choices").max_height(260.0).show(ui, |ui| {
                    for (pick, shown) in &all {
                        if ui.selectable_label(d.picked.as_ref() == Some(pick), shown).clicked() {
                            d.picked = Some(pick.clone());
                        }
                    }
                });
                let tip = t("Load Family: a title block family saved as a .bimf file");
                if ui.button(t("Load…")).on_hover_text(tip).clicked() {
                    load = true;
                }
                let tip = t("Asset Manager: BIMCraft's title blocks, and those of your library files");
                if ui.button(t("Asset Manager…")).on_hover_text(tip).clicked() {
                    library = true;
                }
            });
            crate::popup::footer(ui, |ui| {
                ui.horizontal(|ui| {
                    ok = ui.add(crate::popup::primary(t("OK"))).clicked();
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
            self.open_library(ctx, Some("title_block"), crate::asset_manager::Back::TitleBlock(d));
            return;
        }
        if !ok {
            self.select_title_block = Some(d);
            return;
        }
        let Some(pick) = d.picked.clone() else {
            self.status = crate::Status { text: t("Pick a sheet type").into(), error: true, folders: Vec::new() };
            self.select_title_block = Some(d);
            return;
        };
        let done = match (d.sheet, pick) {
            (Some(sheet), Pick::SheetType(n)) => self.run("modify", json!({"id": sheet, "type": n})).is_some(),
            (Some(sheet), Pick::TitleBlock(c)) => self.run("title_block", json!({"sheet": sheet, "type": c})).is_some(),
            (None, pick) => {
                let p = match pick {
                    Pick::SheetType(n) => json!({"type": n}),
                    Pick::TitleBlock(c) => json!({"title_block": c}),
                };
                match self.run("sheet", p).and_then(|made| made["id"].as_u64()) {
                    Some(id) => {
                        self.open_sheet(Sheet::Paper(id));
                        true
                    }
                    None => false,
                }
            }
        };
        if !done {
            self.select_title_block = Some(d);
        }
    }
}
