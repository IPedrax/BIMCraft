//! Shared dialog frame: a draggable title bar, a corner close button, a scrolling body and a fixed footer.

use std::hash::Hash;

use egui::{
    Align2, Area, Context, CursorIcon, Frame, Id, Label, ModalResponse, Order, Pos2, Rect, RichText, Role, ScrollArea, Sense, Stroke, Ui,
    UiBuilder, UiKind, Vec2, ViewportBuilder, ViewportCommand, ViewportId, WidgetInfo, vec2,
};

use crate::icons::Icon;
use crate::lang::t;
use crate::style::pal;

/// The Studio dialogs' header and footer: heights, the side padding the window keeps, and the title's size.
const TITLE_HEIGHT: f32 = 59.0;
const FOOTER_HEIGHT: f32 = 61.0;

/// A window this short (the least a window can be is 560) keeps its dialogs' bars lower, so the form still has room.
pub(crate) fn short(ctx: &Context) -> bool {
    room(ctx).y < 700.0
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

/// The dialog's title bar: 59 high, 40 in a short window.
fn title_height(ctx: &Context) -> f32 {
    if short(ctx) { 40.0 } else { TITLE_HEIGHT }
}

/// The dialog's footer row: 61 high, 44 in a short window.
fn footer_height(ctx: &Context) -> f32 {
    if short(ctx) { 44.0 } else { FOOTER_HEIGHT }
}
pub(crate) const PAD: f32 = 24.0;
const TITLE_SIZE: f32 = 22.0;
/// What a dialog leaves of its window's width: a margin round it and the room its frame takes.
const FRAME_MARGIN: f32 = 26.0;
/// What it leaves of its height: a tall window leaves a clear band above and below the dialog.
fn frame_margin(ctx: &Context) -> f32 {
    // A tall window leaves a clear band above and below the dialog; a short one (the least a window can be) needs the room.
    if short(ctx) { 26.0 } else { 64.0 }
}
/// The least a dialog is narrowed to by its bottom edge.
const MIN_USER_HEIGHT: f32 = 460.0;
/// Where the dialog on top leaves the tallest it may be, which `body_room` reads.
const HEIGHT_CAP: &str = "popup-height-cap";
/// Where a dialog leaves its own minimum height for its `body`, under its content's id.
const MIN_HEIGHT: &str = "popup-min-height";
/// Where the dialog on top leaves the y of its title's hairline, for a form that runs from it.
const TITLE_LINE: &str = "popup-title-line";

/// The y of the title's hairline of the dialog on top, when it is known.
pub(crate) fn title_line(ctx: &Context) -> Option<f32> {
    ctx.data(|d| d.get_temp(egui::Id::unique(TITLE_LINE)))
}

/// The side of the square an icon sits in, beside a dialog's title.
const TILE: f32 = 30.0;
/// Where a dialog in a window of its own finds the room the main window gives it, under its viewport.
const ROOM: &str = "popup-room";
/// Whether the system's file dialog is open, which a dialog in a window of its own waits behind.
const FILE_DIALOG: &str = "popup-file-dialog-open";

/// Says whether the system's file dialog is open. While it is, a dialog in a window of its own is put away, and comes back
/// as a new window over the main one once it closes. The file dialog belongs to the main window, so closing it brings the
/// main window forward, and a dialog left open would stay behind it. Where the system won't keep a window on top (Wayland),
/// that dialog could then be reached only from the taskbar, with the main window dimmed and taking no clicks.
pub(crate) fn file_dialog_open(ctx: &Context, open: bool) {
    ctx.data_mut(|d| d.insert_temp(Id::unique(FILE_DIALOG), open));
}

pub(crate) struct Modal {
    id: Id,
    title: String,
    icon: Option<Icon>,
    width: f32,
    min_height: f32,
    /// Room kept below the dialog for a popup that opens in it (a list), in points: a window of its own is sized once
    /// with this much extra and never shrinks as the popup opens or a conditional field hides. None in the main window.
    popup_room: f32,
    closable: bool,
    dimmed: bool,
    /// Drawn inside the main window even where dialogs are windows of their own.
    inside: bool,
    resizable: bool,
}

impl Modal {
    pub(crate) fn new(id: Id, title: impl Into<String>) -> Self {
        Self {
            id,
            title: title.into(),
            icon: None,
            width: 580.0,
            min_height: 0.0,
            popup_room: 0.0,
            closable: true,
            resizable: false,
            dimmed: true,
            inside: false,
        }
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

    /// Keeps `room` points below the dialog for a popup that opens in it (a list): a window of its own is measured with
    /// that much extra when it opens, and a popup or a `visible_when` field never resizes it afterwards. A dialog inside
    /// the main window is unaffected.
    pub(crate) fn popup_room(mut self, room: f32) -> Self {
        self.popup_room = room;
        self
    }

    /// Part of the main window, which stays as bright as it was: for a dialog whose choices show there. Never a window of its
    /// own, which a system may leave under the main one while that is still opening.
    pub(crate) fn over_the_window(mut self) -> Self {
        (self.dimmed, self.inside) = (false, true);
        self
    }

    /// egui's dialog under `id`, the window behind it dimmed or not.
    fn over(&self, id: Id) -> egui::Modal {
        let modal = egui::Modal::new(id);
        if self.dimmed { modal } else { modal.backdrop_color(egui::Color32::TRANSPARENT) }
    }

    /// The dialog's height can be narrowed by dragging its bottom edge (a double click gives it the window's again); the
    /// choice is kept while the app runs. It never goes below `MIN_USER_HEIGHT` nor above what the window leaves.
    pub(crate) fn resizable_height(mut self) -> Self {
        self.resizable = true;
        self
    }

    /// An in-progress import or installation cannot be dismissed while it replaces the project or application.
    pub(crate) fn closable(mut self, closable: bool) -> Self {
        self.closable = closable;
        self
    }

    pub(crate) fn show<R>(self, ctx: &Context, mut content: impl FnMut(&mut Ui) -> R) -> Response<R> {
        if crate::own_window::native(ctx) && !self.inside {
            return self.show_own(ctx, content);
        }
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
        let room = room(ctx);
        let response = self.over(self.id).area(area).frame(studio_frame(ctx)).show(ctx, |ui| {
            self.fit(ui, room);
            let (shut, drag) = self.title_bar(ui);
            close = shut;
            if drag.dragged() {
                delta = drag.drag_delta();
            }
            let result = content(ui);
            self.keep_width(ui);
            self.grip(ui, room.y);
            result
        });
        if previous.is_some_and(|rect| (rect.size() - response.response.rect.size()).length() > 0.5) {
            ctx.request_repaint();
        }
        if delta != egui::Vec2::ZERO {
            ctx.data_mut(|d| d.insert_temp(position_id, response.response.rect.center() + delta));
            ctx.request_repaint();
        }
        Response { embedded: Some(response), close, closable: self.closable }
    }

    /// The dialog's width, and its height between its own least and the room it has, the body scrolling past that.
    fn fit(&self, ui: &mut Ui, room: Vec2) {
        ui.set_width(self.width.min((room.x - FRAME_MARGIN).max(120.0)));
        // Buttons share the dialog surface. egui also uses the selection stroke as the lettering on a selected control.
        ui.visuals_mut().widgets.inactive.weak_bg_fill = pal().surface;
        ui.visuals_mut().selection.stroke.color = pal().accent_ink;
        // Their buttons are 32 high with 11 of padding, and their fields as tall.
        ui.spacing_mut().interact_size.y = 32.0;
        ui.spacing_mut().button_padding = vec2(11.0, 6.0);
        // At most the window less a margin; above that the body scrolls (`body`). At least the dialog's own minimum,
        // which `body` fills, so its buttons stay at the bottom: never what the area measured last frame, or a dialog
        // that was once tall would stay tall.
        let tall = (room.y - frame_margin(ui.ctx())).max(80.0);
        // The height the user narrowed it to by its bottom edge, where that is allowed.
        let user = if self.resizable { ui.ctx().data(|d| d.get_temp::<f32>(self.id.with("user-height"))) } else { None };
        let most = user.map_or(tall, |h| h.clamp(MIN_USER_HEIGHT.min(tall), tall));
        ui.ctx().data_mut(|d| d.insert_temp(egui::Id::unique(HEIGHT_CAP), most));
        ui.set_max_height(most);
        let least = self.min_height.min(most);
        ui.set_min_height(least);
        ui.data_mut(|d| d.insert_temp(ui.scope_id().with(MIN_HEIGHT), least));
        // The scrollbars of the library's, thin and grey, in every dialog's form.
        crate::style::dialog_scrollbars(ui);
    }

    /// The bottom edge, a strip to drag, where the dialog can be narrowed: the dialog is centred, so its edge follows the pointer
    /// at half the height's change. A double click gives it the window's height again.
    fn grip(&self, ui: &mut Ui, room: f32) {
        if !self.resizable {
            return;
        }
        let ctx = ui.ctx().clone();
        let tall = (room - frame_margin(&ctx)).max(80.0);
        let user_id = self.id.with("user-height");
        let (left, right) = (ui.max_rect().left() - PAD, ui.max_rect().right() + PAD);
        let bottom = ui.min_rect().bottom();
        let strip = Rect::from_min_max(egui::pos2(left, bottom - 5.0), egui::pos2(right, bottom));
        let grip = ui.interact(strip, self.id.with("grip"), Sense::click_and_drag()).on_hover_cursor(CursorIcon::ResizeVertical);
        if grip.dragged() && grip.drag_delta().y != 0.0 {
            let now = ui.min_rect().height();
            let wanted = (now + 2.0 * grip.drag_delta().y).clamp(MIN_USER_HEIGHT.min(tall), tall);
            ctx.data_mut(|d| d.insert_temp(user_id, wanted));
            ctx.request_repaint();
        }
        if grip.double_clicked() {
            ctx.data_mut(|d| d.remove_temp::<f32>(user_id));
        }
    }

    /// Keeps how wide the content came out, for the next frame's title bar: a table, or a longer language, may be wider than the
    /// dialog asked to be, and the dialog then grows to hold it.
    fn keep_width(&self, ui: &Ui) {
        let id = self.id.with("content-width");
        let width = ui.min_rect().width();
        if ui.data(|d| d.get_temp::<f32>(id)).is_none_or(|last| (last - width).abs() > 0.5) {
            ui.data_mut(|d| d.insert_temp(id, width));
            ui.ctx().request_repaint();
        }
    }

    /// The title bar, as the Studio dialogs set it: the icon in its tinted square, the title from the left, the corner's close
    /// button and a hairline under them out to the window's edges. Whether the button was clicked, and the title's response.
    pub(crate) fn title_bar(&self, ui: &mut Ui) -> (bool, egui::Response) {
        let ctx = ui.ctx().clone();
        let (mut bar, _) = ui.allocate_exact_size(vec2(ui.available_width(), title_height(&ctx)), Sense::hover());
        // Out to the content's edge where that is wider, without taking the room, or a dialog once wide would stay wide.
        bar.set_width(bar.width().max(ui.data(|d| d.get_temp::<f32>(self.id.with("content-width"))).unwrap_or(0.0)));
        // Match the icon tile at the other end of the bar, independent of the title height.
        let close_rect = Rect::from_center_size(bar.right_center() - vec2(TILE / 2.0, 0.0), Vec2::splat(TILE));
        let title_rect = Rect::from_min_max(bar.left_top(), egui::pos2(close_rect.left(), bar.bottom()));
        let drag = ui.interact(title_rect, self.id.with("title"), Sense::drag()).on_hover_cursor(CursorIcon::Grab);
        crate::own_window::drag_by(ui, &drag);
        let mut text = title_rect.shrink2(vec2(6.0, 0.0));
        if let Some(icon) = self.icon {
            let tile = Rect::from_min_size(egui::pos2(bar.left(), bar.center().y - TILE / 2.0), vec2(TILE, TILE));
            ui.painter().rect_filled(tile, 5.0, pal().select_fill);
            crate::icons::paint(ui.painter(), icon, tile.shrink(6.0), pal().accent_ink);
            text.min.x = tile.right() + 11.0;
        }
        // From the left, beside the icon, as the Studio dialogs set it.
        ui.scope_builder(UiBuilder::new().max_rect(text).layout(egui::Layout::left_to_right(egui::Align::Center)), |ui| {
            ui.add(Label::new(RichText::new(&self.title).font(crate::style::semibold(TITLE_SIZE))).truncate().selectable(false))
        });
        // The × drawn as two strokes across most of its square, as big as a window's own close button.
        let sense = if self.closable { Sense::click() } else { Sense::hover() };
        let r = ui.interact(close_rect, self.id.with("close"), sense);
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
        r.widget_info(|| WidgetInfo::labeled(Role::Button, self.closable, label));
        let close = r.on_hover_text(t("Close")).clicked();
        // A hairline under the title, out to the window's edges, as the Studio dialogs set their header apart.
        let (left, right) = (bar.left() - PAD, bar.right() + PAD);
        ui.painter().hline(left..=right, bar.bottom(), Stroke::new(1.0, soft_line()));
        ctx.data_mut(|d| d.insert_temp(egui::Id::unique(TITLE_LINE), bar.bottom()));
        ui.add_space(gap(&ctx));
        (close, drag)
    }

    /// Lays out the title and content from the top left of a native window. Returns whether × was clicked and the space it took.
    fn framed<R>(&self, ui: &mut Ui, room: Vec2, mut content: impl FnMut(&mut Ui) -> R) -> (bool, Rect) {
        let width = self.width.min((room.x - FRAME_MARGIN).max(120.0)) + 2.0 * PAD;
        let open = Rect::from_min_size(ui.max_rect().min, vec2(width, room.y));
        let mut close = false;
        // Under an id of its own, the same for the unseen measuring and the window itself: what the form's scroll areas learned
        // while it was measured (that one needs its bar) is what they know when the window opens.
        // The viewport paints the surface and outline. Keep the dialog's padding and stroke width for layout.
        let mut frame = studio_frame(ui.ctx()).fill(egui::Color32::TRANSPARENT).shadow(egui::epaint::Shadow::NONE);
        frame.stroke.color = egui::Color32::TRANSPARENT;
        let shown = ui.scope_builder(UiBuilder::new().scope_id(self.id.with("own-dialog")).max_rect(open), |ui| {
            frame.show(ui, |ui| {
                self.fit(ui, room);
                let (shut, _) = self.title_bar(ui);
                close = shut;
                content(ui);
                self.keep_width(ui);
            })
        });
        (close, shown.inner.response.rect)
    }

    /// The dialog in a window of the app's own on the desktop, which its title drags to any screen: as big as what it holds,
    /// first centred on the main window, which stays dimmed and takes no clicks behind it (a click there brings the dialog
    /// forward).
    fn show_own<R>(self, ctx: &Context, mut content: impl FnMut(&mut Ui) -> R) -> Response<R> {
        let id = ViewportId::from_hash_of(("dialog", self.id));
        let room = room(ctx);
        let backdrop = self.over(self.id.with("backdrop")).frame(Frame::NONE).show(ctx, |_| {});
        // Put away while the system's file dialog is open: shown again, it is a new window, in front.
        if ctx.data(|d| d.get_temp::<bool>(Id::unique(FILE_DIALOG))).unwrap_or(false) {
            return Response { embedded: None, close: false, closable: self.closable };
        }
        if backdrop.backdrop_response.clicked() || backdrop.backdrop_response.drag_started() {
            ctx.send_viewport_cmd_to(id, ViewportCommand::Focus);
        }
        let size_id = self.id.with("own-size");
        let width = self.width.min((room.x - FRAME_MARGIN).max(120.0)) + 2.0 * PAD;
        let pos_id = self.id.with("own-position");
        // A dialog just asked for is laid out once unseen, in the main window, before its window opens: opened at a guess and
        // grown to what it measured, a window came up small and filled in over the next frames.
        let shown_id = self.id.with("own-shown");
        let frame = ctx.cumulative_frame_nr();
        let last = ctx.data_mut(|d| {
            let last = d.get_temp::<u64>(shown_id);
            d.insert_temp(shown_id, frame);
            last
        });
        // No dialog window on the window's first frame: the font atlas has not reached the card yet, and a dialog's window
        // applies its share of the atlas before the main window's frame does — egui-wgpu panics on a partial atlas update
        // for a texture not yet made. Measured there, it opens on the frame after.
        let fresh = last.is_none_or(|last| last != frame && last.wrapping_add(1) != frame) || frame == 0;
        // Measured twice, in two frames: the first shows the form's scroll areas how tall their content is, the second lays it out
        // with the bars they need, so the window opens at the width it will keep.
        let warm_id = self.id.with("own-warm");
        let warming = !fresh && ctx.data(|d| d.get_temp::<bool>(warm_id)).unwrap_or(false);
        if fresh || warming {
            ctx.data_mut(|d| d.insert_temp(warm_id, fresh));
            let open = Rect::from_min_size(Pos2::ZERO, vec2(width, room.y));
            let layer = egui::LayerId::new(Order::Background, self.id.with("measure"));
            let mut ui = Ui::new(ctx.clone(), self.id.with("measure"), UiBuilder::new().layer_id(layer).max_rect(open).invisible());
            let (_, dialog) = self.framed(&mut ui, room, &mut content);
            let size = (dialog.size() + vec2(0.0, self.popup_room)).min(room + vec2(2.0 * PAD, 0.0));
            let main = ctx.input(|i| i.viewport().inner_rect).unwrap_or(ctx.content_rect());
            ctx.data_mut(|d| {
                d.insert_temp(size_id, size);
                // Where it stood when it last closed, or centred on the main window.
                d.get_temp_mut_or_insert_with(pos_id, || main.center() - size / 2.0);
            });
            // Its window, opened next frame, takes the focus, as a new dialog does.
            ctx.data_mut(|d| d.insert_temp(self.id.with("own-focus"), true));
            ctx.request_repaint();
            return Response { embedded: None, close: false, closable: self.closable };
        }
        let size = ctx.data(|d| d.get_temp::<Vec2>(size_id)).unwrap_or(vec2(width, self.min_height.max(160.0)));
        let main = ctx.input(|i| i.viewport().inner_rect).unwrap_or(ctx.content_rect());
        let pos = ctx.data_mut(|d| *d.get_temp_mut_or_insert_with(pos_id, || main.center() - size / 2.0));
        // See-through with its ground painted round where the desktop shows that (macOS, Wayland), in the Floating layout.
        let round = crate::own_window::see_through(ctx);
        let builder = crate::own_window::borderless(ViewportBuilder::default())
            .with_title(&self.title)
            .with_position(pos)
            .with_inner_size(size)
            .with_resizable(false)
            .with_minimize_button(false)
            .with_transparent(round)
            .with_window_level(crate::own_window::level(crate::own_window::app_focused(ctx)));
        let (close, measured) = ctx.show_viewport_immediate(id, builder, |ui, _| {
            let ctx = ui.ctx().clone();
            // The viewport asked outside `data_mut`: the context's lock is held there, and asking for it again never returns.
            let here = ctx.viewport_id();
            ctx.data_mut(|d| d.insert_temp(Id::unique((ROOM, here)), room));
            let all = ui.max_rect();
            // The window is opaque and its ground square, or see-through and its ground round. One surface also covers any
            // space added for a popup.
            let stroke = ctx.global_style().visuals.window_stroke();
            let corners = if round { crate::style::WINDOW_RADIUS } else { 0 };
            ui.painter().rect(all, corners, pal().surface, stroke, egui::StrokeKind::Inside);
            // Every pass of the window draws the dialog: egui runs a pass again when it meets something new (a grid), and
            // that pass is the one shown, so a dialog drawn only in the first came up empty and shrank to its title.
            let (close, dialog) = self.framed(ui, room, &mut content);
            let escape = self.closable
                && !egui::Popup::is_any_open(&ctx)
                && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
            let asked = ctx.input(|i| i.viewport().close_requested());
            let measured = if self.popup_room > 0.0 {
                // Measured once with room for its lists: a popup that opens, or a `visible_when` field that hides, must
                // not resize the window. `Area` keeps the popup inside it, where its own scroll area scrolls.
                vec2(size.x, size.y.max(dialog.height()))
            } else {
                // What opened in it (a colour picker, a list) is drawn in the same window and cut at its edge, so the window
                // holds it too.
                // Each with whether it showed the frame before: its first is measured unseen (`window_size`).
                let popups: Vec<(Rect, bool)> = ctx.memory(|m| {
                    let areas = m.areas();
                    let layers = areas.visible_layer_ids();
                    layers
                        .iter()
                        .filter(|l| matches!(l.order, Order::Middle | Order::Foreground))
                        .filter_map(|l| Some((m.area_rect(l.id)?, areas.visible_last_frame(l))))
                        // A layer with nothing in it (the backdrop of a dialog opened from this one, the Color dialog's) or over
                        // the whole window is no popup: at the window's corner, an empty one was taken for a popup pushed there.
                        .filter(|(r, _)| r.width() > 0.5 && r.height() > 0.5 && !r.contains_rect(all))
                        .collect()
                });
                window_size(all, dialog, &popups, all.size())
            };
            (close || escape || asked, measured)
        });
        if ctx.data_mut(|d| d.remove_temp::<bool>(self.id.with("own-focus"))).unwrap_or(false) {
            ctx.send_viewport_cmd_to(id, ViewportCommand::Focus);
        }
        let measured = measured.min(room + vec2(2.0 * PAD, 0.0));
        if (measured - size).length() > 0.5 {
            ctx.data_mut(|d| d.insert_temp(size_id, measured));
            ctx.request_repaint();
        }
        Response { embedded: None, close, closable: self.closable }
    }
}

/// How big a dialog's window of its own must be to hold the dialog (`dialog`) and each popup open in it whole: egui keeps a
/// popup inside the window (`window`), pushing it against an edge and cutting it there when the window is too small, so a
/// popup against an edge asks for its own size more, below and to the right, where it would stand by what opened it; once
/// it stands there, clear of the edge, the window holds it with a margin for its shadow and no more.
fn holding(window: Rect, dialog: Rect, popups: &[Rect]) -> Vec2 {
    const SHADOW: f32 = 12.0;
    let mut need = dialog;
    for p in popups {
        need = need.union(p.expand(SHADOW));
        let inside = window.shrink(1.0);
        // Along each axis it was pushed on: a list cut at the bottom asks for its height more, not its width too.
        let across = p.min.x <= inside.min.x || p.max.x >= inside.max.x;
        let down = p.min.y <= inside.min.y || p.max.y >= inside.max.y;
        if across || down {
            let more = vec2(if across { p.width() } else { 0.0 }, if down { p.height() } else { 0.0 });
            need = need.union(Rect::from_min_size(window.min, dialog.size() + more + Vec2::splat(SHADOW)));
        }
    }
    need.max - window.min
}

/// The dialog's own frame in the surface's colour, as the Studio dialogs are: its sides padded and its bars set to its edges.
/// Its corners are the layout's: round in Floating, square in Compact, as the cards are.
pub(crate) fn studio_frame(ctx: &Context) -> Frame {
    let corners = if crate::style::compact() { 0 } else { crate::style::WINDOW_RADIUS };
    Frame::popup(&ctx.global_style()).fill(pal().surface).corner_radius(corners).inner_margin(egui::Margin {
        left: PAD as i8,
        right: PAD as i8,
        top: 0,
        bottom: 0,
    })
}

/// The room a dialog has: the main window's, also for a dialog in a window of its own, whose window is only as big as what it
/// holds.
pub(crate) fn room(ctx: &Context) -> Vec2 {
    let here = ctx.viewport_id();
    ctx.data(|d| d.get_temp::<Vec2>(Id::unique((ROOM, here)))).unwrap_or_else(|| ctx.content_rect().size())
}

pub(crate) struct Response<R> {
    /// The dialog inside the main window; none in a window of its own, whose closing is `close`, Escape and the system's
    /// close included.
    embedded: Option<ModalResponse<R>>,
    close: bool,
    closable: bool,
}

impl<R> Response<R> {
    /// The corner's × or Escape (when this is the dialog on top and no list of it is open). A click beside the dialog, on the
    /// dimmed window behind it, does nothing: a draft is dropped only by asking.
    pub(crate) fn should_close(&self) -> bool {
        let Some(r) = &self.embedded else { return self.closable && self.close };
        let escape = || r.response.ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
        self.closable && (self.close || r.response.should_close() || (r.is_top_modal && !r.any_popup_open && escape()))
    }

    /// Escape on the dialog on top, even with a list or a field open: the panel closes and its draft is dropped, as Cancel does.
    pub(crate) fn escape_anywhere(&self) -> bool {
        let Some(r) = &self.embedded else { return self.closable && self.close };
        self.closable && r.is_top_modal && r.response.ctx.input(|i| i.key_pressed(egui::Key::Escape))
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
    body_scrolling(ui, ScrollArea::vertical(), salt, add)
}

/// Like [`body_salted`], for a body whose content may be wider than the dialog: the scroll is on both axes, and a
/// narrow body looks the same as a vertical one.
pub(crate) fn body_salted_xy<R>(ui: &mut Ui, salt: impl Hash + std::fmt::Debug, add: impl FnOnce(&mut Ui) -> R) -> R {
    body_scrolling(ui, ScrollArea::both(), salt, add)
}

fn body_scrolling<R>(ui: &mut Ui, scroll: ScrollArea, salt: impl Hash + std::fmt::Debug, add: impl FnOnce(&mut Ui) -> R) -> R {
    let footer = footer_height(ui.ctx()) + gap(ui.ctx());
    let max_height = body_room(ui);
    let least = ui.data(|d| d.get_temp::<f32>(ui.scope_id().with(MIN_HEIGHT))).unwrap_or(0.0);
    let min_height = (ui.max_rect().top() + least - ui.cursor().top() - footer).clamp(0.0, max_height);
    scroll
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
    let cap = ui.ctx().data(|d| d.get_temp::<f32>(egui::Id::unique(HEIGHT_CAP)));
    (cap.unwrap_or(room(ui.ctx()).y - frame_margin(ui.ctx())) - title_height(ui.ctx()) - footer - gap(ui.ctx())).max(40.0)
}

/// The hairlines that set a dialog's header and footer apart: lighter than a field's border.
pub(crate) fn soft_line() -> egui::Color32 {
    pal().border.lerp_to_gamma(pal().surface, 0.5)
}

/// The primary button uses a solid fill. Secondary buttons keep the dialog surface and a hairline border.
pub(crate) fn primary<'a>(text: impl Into<String>) -> egui::Button<'a> {
    egui::Button::new(RichText::new(text.into()).font(crate::style::semibold(14.0)).color(crate::style::on_primary()))
        .fill(pal().primary_fill)
}

/// A footer remains outside the body's scroll area, at the bottom of the dialog.
pub(crate) fn footer<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    ui.add_space(gap(ui.ctx()));
    let y = ui.cursor().top();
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
    ui.painter().hline(left..=right, y, Stroke::new(1.0, soft_line()));
    let result = out.inner;
    // Dialogs apply their commands after drawing. Paint the resulting validation message on the next frame,
    // even when the pointer stays on a button that was already hovered.
    if ui.input(|i| i.pointer.any_released() || i.key_pressed(egui::Key::Enter)) {
        ui.ctx().request_repaint();
    }
    result
}

/// How big a dialog's window of its own is to be after this frame, `now` its size: what holds the dialog and its open lists
/// (`holding`), each list as it stands with whether it showed the frame before.
///
/// A list's first frame is measured unseen and placed as if it had no height; the next, egui knows its size and opens it where
/// the window has room (below what opened it, above or beside), so only a list seen before is held. While one is open the
/// window only grows: shrunk round a list egui placed for the bigger window, the list would be placed anew and the window go
/// back and forth. Closed, it is the dialog's size again.
fn window_size(window: Rect, dialog: Rect, popups: &[(Rect, bool)], now: Vec2) -> Vec2 {
    let seen: Vec<Rect> = popups.iter().filter(|(_, seen)| *seen).map(|(r, _)| *r).collect();
    let need = holding(window, dialog, &seen);
    if popups.is_empty() { need } else { need.max(now) }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WINDOW: Rect = Rect { min: Pos2::ZERO, max: Pos2::new(400.0, 300.0) };
    const DIALOG: Rect = Rect { min: Pos2::new(10.0, 10.0), max: Pos2::new(390.0, 290.0) };

    /// A list that ran out of the window, pushed against its bottom: 220 wide, 200 tall.
    fn pushed() -> Rect {
        Rect::from_min_size(Pos2::new(60.0, 100.0), vec2(220.0, 200.0))
    }

    #[test]
    fn a_list_just_opened_leaves_the_window_be() {
        // Its first frame is measured unseen, placed as if it had no height: the next, egui opens it where it fits.
        assert_eq!(window_size(WINDOW, DIALOG, &[(pushed(), false)], WINDOW.size()), WINDOW.size());
    }

    #[test]
    fn a_list_that_fits_nowhere_grows_the_window_once_and_it_stays_until_the_list_closes() {
        let grown = window_size(WINDOW, DIALOG, &[(pushed(), true)], WINDOW.size());
        assert!(grown.y > WINDOW.height() + 150.0, "{grown:?}");
        // In the window grown, the list stands below its combo, clear of the edge: the window keeps its size, never back and
        // forth while the list is open.
        let window = Rect::from_min_size(Pos2::ZERO, grown);
        let below = Rect::from_min_size(Pos2::new(60.0, 150.0), vec2(220.0, 200.0));
        assert_eq!(window_size(window, DIALOG, &[(below, true)], grown), grown);
        // Closed, the window is the dialog's again.
        assert_eq!(window_size(window, DIALOG, &[], grown), DIALOG.max - Pos2::ZERO);
    }
}
