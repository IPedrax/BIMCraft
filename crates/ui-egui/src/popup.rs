//! Shared dialog frame: a draggable title bar, a corner close button, a scrolling body and a fixed footer.

use std::hash::Hash;

use egui::{
    Align2, Area, Context, CursorIcon, Id, Label, ModalResponse, Order, Pos2, RichText, ScrollArea, Sense, Stroke, Ui, UiKind, WidgetInfo,
    WidgetType, vec2,
};

use crate::icons::Icon;
use crate::lang::t;
use crate::style::pal;

/// The Studio dialogs' header and footer: heights, the side padding the window keeps, and the title's size.
const TITLE_HEIGHT: f32 = 59.0;
const FOOTER_HEIGHT: f32 = 61.0;

/// A window this short (the least a window can be is 560) keeps its dialogs' bars lower, so the form still has room.
pub(crate) fn short(ctx: &Context) -> bool {
    ctx.content_rect().height() < 700.0
}

/// How much taller the dialog's bars are than the 30 and 42 they were before the Studio frame: what a form that sizes itself to
/// the window (`style::dialog_room`) takes off, on top of its own margin.
pub(crate) fn extra_chrome(ctx: &Context) -> f32 {
    (title_height(ctx) - 30.0) + (footer_height(ctx) + gap(ctx) - 42.0) + 30.0
}

/// The air between the title's hairline and the form, and between the form and the footer: 16, 8 in a short window.
pub(crate) fn gap(ctx: &Context) -> f32 {
    if short(ctx) { 8.0 } else { 16.0 }
}

/// The dialog's title bar: 59 high, 44 in a short window.
fn title_height(ctx: &Context) -> f32 {
    if short(ctx) { 40.0 } else { TITLE_HEIGHT }
}

/// The dialog's footer row: 61 high, 48 in a short window.
fn footer_height(ctx: &Context) -> f32 {
    if short(ctx) { 44.0 } else { FOOTER_HEIGHT }
}
pub(crate) const PAD: f32 = 24.0;
const TITLE_SIZE: f32 = 22.0;
/// What a dialog leaves of its window: a margin round it and the room its frame takes (the theme's window margin and stroke).
fn frame_margin(ctx: &Context) -> f32 {
    // A tall window leaves a clear band above and below the dialog; a short one (the least a window can be) needs the room.
    if short(ctx) { 26.0 } else { 64.0 }
}
/// Where a dialog leaves its own minimum height for its `body`, under its content's id.
/// The least a dialog is narrowed to by its bottom edge.
const MIN_USER_HEIGHT: f32 = 460.0;
/// Where the dialog on top leaves the tallest it may be, which `body_room` reads.
const HEIGHT_CAP: &str = "popup-height-cap";
const MIN_HEIGHT: &str = "popup-min-height";
/// Where the dialog on top leaves the y of its title's hairline, for a form that runs from it.
const TITLE_LINE: &str = "popup-title-line";

/// The y of the title's hairline of the dialog on top, when it is known.
pub(crate) fn title_line(ctx: &Context) -> Option<f32> {
    ctx.data(|d| d.get_temp(egui::Id::new(TITLE_LINE)))
}

/// The side of the square an icon sits in, beside a dialog's title.
const TILE: f32 = 30.0;

pub(crate) struct Modal {
    id: Id,
    title: String,
    icon: Option<Icon>,
    width: f32,
    min_height: f32,
    closable: bool,
    resizable: bool,
}

impl Modal {
    pub(crate) fn new(id: Id, title: impl Into<String>) -> Self {
        Self { id, title: title.into(), icon: None, width: 580.0, min_height: 0.0, closable: true, resizable: false }
    }

    /// The icon in the tinted square before the title, as the Studio dialogs have it.
    pub(crate) fn icon(mut self, icon: Icon) -> Self {
        self.icon = Some(icon);
        self
    }

    pub(crate) fn width(mut self, width: f32) -> Self {
        self.width = width;
        self
    }

    pub(crate) fn min_height(mut self, height: f32) -> Self {
        self.min_height = height;
        self
    }

    /// An in-progress import or installation cannot be dismissed while it replaces the project or application.
    /// The dialog's height can be narrowed by dragging its bottom edge (a double click gives it the window's again); the
    /// choice is kept while the app runs. It never goes below `MIN_USER_HEIGHT` nor above what the window leaves.
    pub(crate) fn resizable_height(mut self) -> Self {
        self.resizable = true;
        self
    }

    pub(crate) fn closable(mut self, closable: bool) -> Self {
        self.closable = closable;
        self
    }

    pub(crate) fn show<R>(self, ctx: &Context, content: impl FnOnce(&mut Ui) -> R) -> Response<R> {
        let previous = ctx.memory(|m| m.area_rect(self.id));
        let position_id = self.id.with("position");
        let position = ctx.data(|d| d.get_temp::<Pos2>(position_id));
        let mut area = Area::new(self.id)
            .kind(UiKind::Modal)
            .order(Order::Foreground)
            .sense(Sense::hover())
            .movable(false)
            .pivot(Align2::CENTER_CENTER)
            .default_pos(ctx.content_rect().center());
        if let Some(position) = position {
            area = area.current_pos(position);
        }
        let (mut close, mut delta) = (false, egui::Vec2::ZERO);
        // The dialog's own frame (the popup's margin, as before) in the surface's colour, as the Studio dialogs are: the footer's band is the panel's.
        let frame = egui::Frame::popup(&ctx.global_style()).fill(pal().surface).inner_margin(egui::Margin {
            left: PAD as i8,
            right: PAD as i8,
            top: 0,
            bottom: 0,
        });
        let response = egui::Modal::new(self.id).area(area).frame(frame).show(ctx, |ui| {
            ui.set_width(self.width.min((ctx.content_rect().width() - 26.0).max(120.0)));
            // The Studio dialogs' buttons are white with a hairline on the white window, not the grey of the ribbon's.
            ui.visuals_mut().widgets.inactive.weak_bg_fill = pal().surface;
            // Their buttons are 32 high with 11 of padding, and their fields as tall.
            ui.spacing_mut().interact_size.y = 32.0;
            ui.spacing_mut().button_padding = vec2(11.0, 6.0);
            // At most the window less a margin; above that the body scrolls (`body`). At least the dialog's own minimum,
            // which `body` fills, so its buttons stay at the bottom: never what the area measured last frame, or a dialog
            // that was once tall would stay tall.
            let room = (ctx.content_rect().height() - frame_margin(ctx)).max(80.0);
            let user_id = self.id.with("user-height");
            let user = if self.resizable { ctx.data(|d| d.get_temp::<f32>(user_id)) } else { None };
            let most = user.map_or(room, |h| h.clamp(MIN_USER_HEIGHT.min(room), room));
            ctx.data_mut(|d| d.insert_temp(egui::Id::new(HEIGHT_CAP), most));
            ui.set_max_height(most);
            let least = self.min_height.min(most);
            ui.set_min_height(least);
            ui.data_mut(|d| d.insert_temp(ui.id().with(MIN_HEIGHT), least));
            let (bar, _) = ui.allocate_exact_size(vec2(ui.available_width(), title_height(ctx)), Sense::hover());
            let close_rect = egui::Rect::from_min_max(egui::pos2(bar.right() - title_height(ctx), bar.top()), bar.right_bottom());
            let title_rect = egui::Rect::from_min_max(bar.left_top(), close_rect.left_bottom());
            let drag = ui.interact(title_rect, self.id.with("title"), Sense::drag()).on_hover_cursor(CursorIcon::Grab);
            if drag.dragged() {
                delta = drag.drag_delta();
            }
            let mut text = title_rect.shrink2(vec2(6.0, 0.0));
            if let Some(icon) = self.icon {
                let tile = egui::Rect::from_min_size(egui::pos2(bar.left(), bar.center().y - TILE / 2.0), vec2(TILE, TILE));
                ui.painter().rect_filled(tile, 5.0, pal().select_fill);
                crate::icons::paint(ui.painter(), icon, tile.shrink(6.0), pal().accent);
                text.min.x = tile.right() + 11.0;
            }
            // From the left, beside the icon, as the Studio dialogs set it.
            ui.scope_builder(egui::UiBuilder::new().max_rect(text).layout(egui::Layout::left_to_right(egui::Align::Center)), |ui| {
                ui.add(Label::new(RichText::new(&self.title).font(crate::style::semibold(TITLE_SIZE))).truncate().selectable(false))
            });
            // The × drawn as two strokes across most of its square, as big as a window's own close button.
            let sense = if self.closable { Sense::click() } else { Sense::hover() };
            let r = ui.interact(close_rect.shrink(3.0), self.id.with("close"), sense);
            let ink = match (self.closable, r.hovered()) {
                (false, _) => pal().muted.gamma_multiply(0.5),
                (true, true) => pal().text,
                (true, false) => pal().muted,
            };
            if self.closable && r.hovered() {
                ui.painter().rect_filled(r.rect, 4.0, pal().hover_fill);
            }
            let (c, arm) = (r.rect.center(), 6.5);
            for (a, b) in [(vec2(-arm, -arm), vec2(arm, arm)), (vec2(-arm, arm), vec2(arm, -arm))] {
                ui.painter().line_segment([c + a, c + b], Stroke::new(1.8, ink));
            }
            let label = t("Close dialog");
            r.widget_info(|| WidgetInfo::labeled(WidgetType::Button, self.closable, label));
            close = r.on_hover_text(t("Close")).clicked();
            // A hairline under the title, out to the window's edges, as the Studio dialogs set their header apart.
            let (left, right) = (ui.max_rect().left() - PAD, ui.max_rect().right() + PAD);
            ui.painter().hline(left..=right, bar.bottom(), Stroke::new(1.0, soft_line()));
            ctx.data_mut(|d| d.insert_temp(egui::Id::new(TITLE_LINE), bar.bottom()));
            ui.add_space(gap(ctx));
            crate::style::dialog_scrollbars(ui);
            let result = content(ui);
            if self.resizable {
                // The bottom edge: a strip to drag. The dialog is centred, so its edge follows the pointer at half the height's change.
                let bottom = ui.min_rect().bottom();
                let strip = egui::Rect::from_min_max(egui::pos2(left, bottom - 5.0), egui::pos2(right, bottom));
                let grip = ui.interact(strip, self.id.with("grip"), Sense::click_and_drag()).on_hover_cursor(CursorIcon::ResizeVertical);
                if grip.dragged() && grip.drag_delta().y != 0.0 {
                    let now = ui.min_rect().height();
                    let wanted = (now + 2.0 * grip.drag_delta().y).clamp(MIN_USER_HEIGHT.min(room), room);
                    ctx.data_mut(|d| d.insert_temp(user_id, wanted));
                    ctx.request_repaint();
                }
                if grip.double_clicked() {
                    ctx.data_mut(|d| d.remove_temp::<f32>(user_id));
                }
            }
            result
        });
        if previous.is_some_and(|rect| (rect.size() - response.response.rect.size()).length() > 0.5) {
            ctx.request_repaint();
        }
        if delta != egui::Vec2::ZERO {
            ctx.data_mut(|d| d.insert_temp(position_id, response.response.rect.center() + delta));
            ctx.request_repaint();
        }
        Response { response, close, closable: self.closable }
    }
}

pub(crate) struct Response<R> {
    response: ModalResponse<R>,
    close: bool,
    closable: bool,
}

impl<R> Response<R> {
    /// The corner's × or Escape (when this is the dialog on top and no list of it is open). A click beside the dialog, on the
    /// dimmed window behind it, does nothing: a draft is dropped only by asking.
    pub(crate) fn should_close(&self) -> bool {
        let r = &self.response;
        let escape = || r.response.ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
        self.closable && (self.close || r.response.should_close() || (r.is_top_modal && !r.any_popup_open && escape()))
    }
}

/// The form scrolls independently of the footer. It is as tall as what it holds, up to what the window leaves it; a
/// dialog's own minimum height (`Modal::min_height`) is filled by its body, so tab changes never leave its action buttons
/// halfway up the window. Measured from the dialog's minimum, not from what the dialog's area took last frame
/// (`ui.min_rect()`), which only ever grew: a dialog sized itself to its tallest moment and kept a blank band above its
/// buttons after its content shrank.
pub(crate) fn body<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    body_salted(ui, "dialog-body", add)
}

/// A body whose scroll position is its own, for a dialog that shows a new report each time it opens: the salt makes
/// the next report start at the top instead of where the last one was left.
pub(crate) fn body_salted<R>(ui: &mut Ui, salt: impl Hash + std::fmt::Debug, add: impl FnOnce(&mut Ui) -> R) -> R {
    let footer = footer_height(ui.ctx()) + gap(ui.ctx());
    let max_height = body_room(ui);
    let least = ui.data(|d| d.get_temp::<f32>(ui.id().with(MIN_HEIGHT))).unwrap_or(0.0);
    let min_height = (ui.max_rect().top() + least - ui.cursor().top() - footer).clamp(0.0, max_height);
    ScrollArea::vertical()
        .id_salt(salt)
        .max_height(max_height)
        .min_scrolled_height(0.0)
        .auto_shrink([false, true])
        .show(ui, |ui| {
            ui.set_min_height(min_height);
            add(ui)
        })
        .inner
}

/// The tallest a dialog's body stands before it scrolls: the window less the dialog's frame, its title and its footer. A
/// dialog that fills the window, as Materials does, lays its columns out this tall.
pub(crate) fn body_room(ui: &Ui) -> f32 {
    let footer = footer_height(ui.ctx()) + gap(ui.ctx());
    let cap = ui.ctx().data(|d| d.get_temp::<f32>(egui::Id::new(HEIGHT_CAP)));
    (cap.unwrap_or(ui.ctx().content_rect().height() - frame_margin(ui.ctx())) - title_height(ui.ctx()) - footer - gap(ui.ctx())).max(40.0)
}

/// The hairlines that set a dialog's header and footer apart: lighter than a field's border.
pub(crate) fn soft_line() -> egui::Color32 {
    pal().border.lerp_to_gamma(pal().surface, 0.5)
}

/// A dialog's main button (OK, Create, Done): the accent solid with its lettering on it, as the library's filled button is; the
/// others beside it stay white with a hairline.
pub(crate) fn primary<'a>(text: impl Into<String>) -> egui::Button<'a> {
    egui::Button::new(RichText::new(text.into()).color(crate::style::on_accent()).strong()).fill(pal().accent)
}

/// A footer remains outside the body's scroll area, at the bottom of the dialog.
pub(crate) fn footer<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    ui.add_space(gap(ui.ctx()));
    let y = ui.cursor().top();
    // The band, painted under the buttons once their row is known: the window's colour and a hairline over it, out to the
    // window's edges and its rounded corners.
    let band = ui.painter().add(egui::Shape::Noop);
    // One row's height to lay out in, not what is left of the window: a right-to-left row centred on the cross axis would
    // otherwise sit halfway down the window's height, and the dialog grow to hold it.
    let row = vec2(ui.available_width(), footer_height(ui.ctx()));
    let layout = *ui.layout();
    let out = ui.allocate_ui_with_layout(row, layout, |ui| {
        // The whole footer's height, so the buttons stand in the middle of it and not against the window's bottom.
        ui.set_min_height(footer_height(ui.ctx()));
        // The footer's buttons are 34 high and at least 82 wide, 8 apart.
        ui.spacing_mut().interact_size = vec2(82.0, 34.0);
        ui.spacing_mut().item_spacing.x = 8.0;
        // The buttons stand in a row of their own height, centred in the footer: a row that took the footer's whole height would
        // put those laid out from the top against its hairline.
        ui.add_space(((footer_height(ui.ctx()) - 34.0) / 2.0).max(0.0));
        ui.allocate_ui_with_layout(vec2(ui.available_width(), 34.0), layout, |ui| add(ui)).inner
    });
    let (left, right) = (ui.max_rect().left() - PAD, ui.max_rect().right() + PAD);
    let edge = egui::CornerRadius { nw: 0, ne: 0, sw: crate::style::WINDOW_RADIUS - 1, se: crate::style::WINDOW_RADIUS - 1 };
    let rect = egui::Rect::from_min_max(egui::pos2(left, y), egui::pos2(right, out.response.rect.bottom()));
    ui.painter().set(band, egui::epaint::RectShape::filled(rect, edge, pal().surface));
    ui.painter().hline(rect.x_range(), y, Stroke::new(1.0, soft_line()));
    let result = out.inner;
    // Dialogs apply their commands after drawing. Paint the resulting validation message on the next frame,
    // even when the pointer stays on a button that was already hovered.
    if ui.input(|i| i.pointer.any_released() || i.key_pressed(egui::Key::Enter)) {
        ui.ctx().request_repaint();
    }
    result
}
