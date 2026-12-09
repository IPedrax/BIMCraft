//! A colour's swatch, and the Color dialog it opens, as Revit's: egui's picker in a dialog of its own (on the desktop a window
//! of its own, `popup::Modal`), over the dialog the swatch stands in, so it neither stretches that dialog nor is cut at its
//! edge. The colour changes at OK; Cancel, the corner's × and Escape leave it as it was.

use egui::color_picker::{Alpha, color_picker_hsva_2d, show_color_at};
use egui::ecolor::Hsva;
use egui::{Align, Color32, Layout, Response, RichText, Role, Sense, StrokeKind, Ui, WidgetInfo, vec2};

use bimcraft_i18n::msg;

use crate::lang::t;
use crate::popup::Modal;
use crate::style::pal;

/// The swatch of an sRGB colour, which opens the Color dialog. Its response is changed on the frame OK sets a new colour.
pub(crate) fn srgb(ui: &mut Ui, rgb: &mut [u8; 3]) -> Response {
    let mut colour = Color32::from_rgb(rgb[0], rgb[1], rgb[2]);
    let r = edit(ui, &mut colour, Alpha::Opaque);
    if r.changed() {
        *rgb = [colour.r(), colour.g(), colour.b()];
    }
    r
}

/// The swatch of a colour that may be see-through.
pub(crate) fn srgba(ui: &mut Ui, colour: &mut Color32) -> Response {
    edit(ui, colour, Alpha::BlendOrAdditive)
}

/// Where the Color dialog a swatch opened keeps its draft, and the dialog's id.
fn dialog(swatch: &Response) -> egui::Id {
    swatch.id.with("colour-dialog")
}

fn edit(ui: &mut Ui, colour: &mut Color32, alpha: Alpha) -> Response {
    let (rect, mut r) = ui.allocate_exact_size(ui.spacing().interact_size, Sense::click());
    // The dialog's draft lives under the swatch's place in its form: while the dialog is open, the form behind it takes no
    // clicks, so the place stays the same.
    let id = dialog(&r);
    let mut draft = ui.data(|d| d.get_temp::<Hsva>(id));
    r.widget_info(|| WidgetInfo::new(Role::ColorWell));
    if ui.is_rect_visible(rect) {
        let look = if draft.is_some() { &ui.visuals().widgets.open } else { ui.style().interact(&r) };
        show_color_at(ui.painter(), *colour, rect.shrink(1.0));
        ui.painter().rect_stroke(rect, look.corner_radius.at_most(2), (1.0, look.bg_stroke.color), StrokeKind::Inside);
    }
    if r.clicked() && draft.is_none() {
        draft = Some(Hsva::from(*colour));
    }
    let Some(mut now) = draft else { return r };
    let original = *colour;
    let (mut ok, mut cancel) = (false, false);
    let shown = Modal::new(id, t("Color")).width(300.0).show(ui.ctx(), |ui| {
        crate::popup::body(ui, |ui| {
            // egui draws its picker as wide as a slider: here, the dialog's width.
            ui.spacing_mut().slider_width = ui.available_width();
            color_picker_hsva_2d(ui, &mut now, alpha);
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                for (word, shown) in [(msg!("Original"), original), (msg!("New"), Color32::from(now))] {
                    ui.label(RichText::new(t(word)).color(pal().muted));
                    let (at, _) = ui.allocate_exact_size(vec2(48.0, 18.0), Sense::hover());
                    show_color_at(ui.painter(), shown, at);
                    ui.painter().rect_stroke(at, 0.0, (1.0, pal().border), StrokeKind::Inside);
                    ui.add_space(8.0);
                }
            });
        });
        crate::popup::footer(ui, |ui| {
            ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                cancel = ui.button(t("Cancel")).clicked();
                ok = ui.button(t("OK")).clicked();
            });
        });
    });
    if ok {
        *colour = Color32::from(now);
        if *colour != original {
            r.mark_changed();
        }
    }
    // Asked outside `data_mut`: `should_close` reads the input, whose lock `data_mut` holds.
    let done = ok || cancel || shown.should_close();
    ui.data_mut(|d| {
        if done {
            d.remove::<Hsva>(id);
        } else {
            d.insert_temp(id, now);
        }
    });
    r
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::accesskit::Role;
    use egui_kittest::Harness;
    use egui_kittest::kittest::Queryable;

    /// A swatch of `[40, 40, 40]` and the id its response had.
    fn swatch() -> Harness<'static, ([u8; 3], Option<egui::Id>, bool)> {
        Harness::builder().with_accessibility_check(false).allow_missing_glyphs().build_ui_state(
            |ui, (rgb, id, changed)| {
                let r = srgb(ui, rgb);
                r.widget_info(|| WidgetInfo::labeled(Role::Button, true, "Line color"));
                *changed |= r.changed();
                *id = Some(r.id);
            },
            ([40, 40, 40], None, false),
        )
    }

    #[test]
    fn a_swatch_opens_the_color_dialog_which_changes_the_colour_at_ok_alone() {
        let mut h = swatch();
        h.run();
        assert!(h.query_by_label("Color").is_none());
        h.get_by_role_and_label(Role::Button, "Line color").click();
        h.run();
        assert!(h.query_by_label("Color").is_some(), "a dialog of its own, not a list under the swatch");
        assert!(h.query_by_label("Original").is_some() && h.query_by_label("New").is_some());
        // A new colour picked in the dialog is its draft: the swatch's colour is the same until OK.
        let Some(id) = h.state().1 else { panic!("the swatch was drawn") };
        h.ctx.data_mut(|d| d.insert_temp(dialog_id(id), Hsva::from(Color32::from_rgb(200, 20, 20))));
        h.run();
        assert_eq!(h.state().0, [40, 40, 40]);
        h.get_by_label("Cancel").click();
        h.run();
        assert!(h.query_by_label("Color").is_none() && h.state().0 == [40, 40, 40] && !h.state().2, "Cancel leaves it");
        h.get_by_role_and_label(Role::Button, "Line color").click();
        h.run();
        h.ctx.data_mut(|d| d.insert_temp(dialog_id(id), Hsva::from(Color32::from_rgb(200, 20, 20))));
        h.run();
        h.get_by_label("OK").click();
        h.run();
        assert!(h.query_by_label("Color").is_none());
        assert_eq!(h.state().0, [200, 20, 20], "OK sets it");
        assert!(h.state().2, "and the swatch says it changed");
    }

    fn dialog_id(swatch: egui::Id) -> egui::Id {
        swatch.with("colour-dialog")
    }
}
