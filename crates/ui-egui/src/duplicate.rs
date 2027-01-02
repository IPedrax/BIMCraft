//! Advanced Duplicate…: which of a view's dimensions, tags, annotation, graphic overrides, hidden elements and settings its
//! duplicate takes along, ticked in a small box (`duplicate_view`'s `include`;
//! [views and graphics](../../../docs/areas/views-and-graphics.md#duplicating-a-view)).

use bimcraft_core::duplicate::Include;
use bimcraft_core::model::{Element, Id};
use bimcraft_i18n::msg;
use egui::{Align, Context, Layout, RichText};
use serde_json::json;

use crate::BimApp;
use crate::lang::t;
use crate::popup::Modal;

/// The box while it is open: the view it duplicates, none for the default `{3D}` before anything has made it.
pub(crate) struct DuplicateDialog {
    view: Option<Id>,
    name: String,
    /// A 3D view, whose only annotation is its dimensions.
    in_3d: bool,
}

/// The box's rows: what `include` calls each, its name, and what it is.
const ROWS: [(&str, &str, &str); 6] = [
    ("dimensions", msg!("Dimensions"), msg!("The dimensions in this view")),
    ("tags", msg!("Tags"), msg!("The tags in this view")),
    (
        "annotations",
        msg!("Other Annotations"),
        msg!("Notes, detail lines, filled regions, symbols, spot elevations and pictures in this view; a detail group comes whole"),
    ),
    ("overrides", msg!("Graphic Overrides of Elements"), msg!("How this view draws single elements, and its Linework")),
    ("hidden", msg!("Hidden Elements"), msg!("The elements hidden in this view one by one")),
    (
        "settings",
        msg!("View Settings"),
        msg!(
            "The template, categories, filters, phase, scale, detail level, view range, crop and underlay. Without them the copy is set as a new view is."
        ),
    ),
];

impl BimApp {
    /// Advanced Duplicate… of `view`, none for the default 3D view.
    pub(crate) fn ask_duplicate(&mut self, view: Option<Id>) {
        let m = &self.session.model;
        let in_3d = view.is_none_or(|v| matches!(m.elements.get(v), Some(Element::View3D(_))));
        let name = view.and_then(|v| m.view_name(v)).map_or_else(|| "{3D}".to_string(), str::to_string);
        self.duplicate_dialog = Some(DuplicateDialog { view, name, in_3d });
    }

    pub(crate) fn duplicate_window(&mut self, ctx: &Context) {
        let Some(d) = &self.duplicate_dialog else { return };
        let take = &mut self.duplicate_include;
        let (mut ok, mut cancel) = (false, false);
        let r = Modal::new(egui::Id::unique("advanced-duplicate"), t("Advanced Duplicate"))
            .icon(crate::icons::Icon::Copy)
            .width(380.0)
            .show(ctx, |ui| {
                crate::popup::body(ui, |ui| {
                    ui.label(crate::lang::tf("The copy of {} takes along:", &[&d.name]));
                    ui.add_space(4.0);
                    for (key, label, tip) in ROWS {
                        let Some(on) = take.get_mut(key) else { continue };
                        if d.in_3d && matches!(key, "tags" | "annotations") {
                            let mut none = false;
                            ui.add_enabled(false, egui::Checkbox::new(&mut none, t(label)))
                                .on_disabled_hover_text(t(msg!("A 3D view holds no annotation but its dimensions")));
                        } else {
                            ui.checkbox(on, t(label)).on_hover_text(t(tip));
                        }
                    }
                    ui.add_space(4.0);
                    ui.label(RichText::new(t(msg!("A dimension of something not copied stays behind."))).weak().small());
                });
                crate::popup::footer(ui, |ui| {
                    ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                        cancel = ui.button(t("Cancel")).clicked();
                        ok = ui.add(crate::popup::primary(t("Duplicate"))).clicked();
                    });
                });
            });
        // Enter duplicates, unless it pressed Cancel.
        if !cancel && (ok || ctx.input(|i| i.key_pressed(egui::Key::Enter))) {
            let view = self.duplicate_dialog.take().and_then(|d| d.view);
            let include: Include = self.duplicate_include;
            self.duplicate_taking(view, json!({"include": include}));
        } else if cancel || r.should_close() {
            self.duplicate_dialog = None;
        }
    }
}
