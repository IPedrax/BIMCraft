//! New Family > Title Blocks asks for the paper first, as Revit's title block templates come in sizes: a named size or a
//! custom width by height in mm, landscape or portrait. OK opens the Family Editor on a title block of that paper, the active
//! standard's border and title box on it (`family::title_block::starter`); Cancel opens nothing.

use bimcraft_core::model::PAPER_SIZES;
use egui::{Align, ComboBox, Context, Grid, Id as UiId, Layout, RichText, TextEdit, WidgetInfo, WidgetType, vec2};

use super::FamilyEditor;
use crate::BimApp;
use crate::lang::t;
use crate::popup::Modal;
use crate::style::pal;

/// The New Title Block dialog, while it is open.
#[derive(Clone, Debug)]
pub(crate) struct NewTitleBlock {
    /// A named paper, or none for a custom one.
    pub(crate) named: Option<&'static str>,
    /// A custom paper's width and height, mm, as typed.
    pub(crate) width: String,
    pub(crate) height: String,
    pub(crate) portrait: bool,
    /// Opened over the start page: the document then takes its place.
    home: bool,
    error: Option<String>,
}

impl NewTitleBlock {
    /// The paper as the core takes it: a named size, or `width x height`.
    fn size(&self) -> String {
        self.named.map_or_else(|| format!("{} x {}", self.width.trim(), self.height.trim()), str::to_string)
    }
}

impl BimApp {
    /// New Family > Title Blocks: the dialog that asks for the paper, on the standard's default size.
    pub(crate) fn ask_title_block_paper(&mut self) {
        let size = self.session.model.standard().default_sheet_size();
        let named = PAPER_SIZES.iter().copied().find(|p| *p == size).or(Some("A3"));
        let home = self.home.shown;
        self.new_title_block = Some(NewTitleBlock { named, width: "900".into(), height: "400".into(), portrait: false, home, error: None });
    }

    /// The New Title Block dialog, while it is open: the paper's size (or a custom width and height) and orientation.
    pub(crate) fn new_title_block_window(&mut self, ctx: &Context) {
        let Some(mut d) = self.new_title_block.take() else { return };
        let (mut ok, mut cancel) = (false, false);
        let r = Modal::new(UiId::new("new-title-block"), t("New Title Block")).width(420.0).show(ctx, |ui| {
            crate::popup::body(ui, |ui| {
                ui.label(
                    RichText::new(t("The paper its first type is: more sizes are types of it, made in Family Types.")).color(pal().muted),
                );
                ui.add_space(6.0);
                let w = 220.0;
                Grid::new("new-title-block-grid").num_columns(2).spacing(vec2(12.0, 8.0)).show(ui, |ui| {
                    ui.label(t("Sheet Size"));
                    let custom = t("Custom").to_string();
                    let shown = d.named.map_or_else(|| custom.clone(), str::to_string);
                    let c = ComboBox::from_id_salt("new-title-block-size").selected_text(shown).width(w).show_ui(ui, |ui| {
                        for p in PAPER_SIZES {
                            ui.selectable_value(&mut d.named, Some(*p), *p);
                        }
                        ui.selectable_value(&mut d.named, None, custom.as_str());
                    });
                    c.response.widget_info(|| WidgetInfo::labeled(WidgetType::ComboBox, true, t("Sheet Size")));
                    ui.end_row();
                    if d.named.is_none() {
                        for (what, text) in [(t("Width"), &mut d.width), (t("Height"), &mut d.height)] {
                            ui.label(what);
                            let r = ui.add_sized(vec2(w, ui.spacing().interact_size.y), TextEdit::singleline(text));
                            r.widget_info(|| WidgetInfo::labeled(WidgetType::TextEdit, true, format!("{what} (mm)")));
                            ui.end_row();
                        }
                    }
                    ui.label(t("Orientation"));
                    ui.horizontal(|ui| {
                        ui.radio_value(&mut d.portrait, false, t("Landscape"));
                        ui.radio_value(&mut d.portrait, true, t("Portrait"));
                    });
                    ui.end_row();
                });
                if let Some(e) = &d.error {
                    ui.add_space(6.0);
                    ui.label(RichText::new(e.as_str()).color(pal().error));
                }
            });
            crate::popup::footer(ui, |ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    cancel = ui.button(t("Cancel")).clicked();
                    ok = ui.button(t("OK")).clicked();
                });
            });
        });
        if cancel || r.should_close() {
            return;
        }
        if ok {
            match bimcraft_core::family::title_block::starter(&self.session.model, &d.size(), d.portrait) {
                Ok(family) => {
                    let mut editor = FamilyEditor::of(t("New Family"), &family);
                    editor.original = None;
                    editor.name = self.next_family_name();
                    self.open_family_document(editor, None);
                    if d.home {
                        self.family_from_start_page();
                    }
                    return;
                }
                Err(why) => d.error = Some(why),
            }
        }
        self.new_title_block = Some(d);
    }
}
