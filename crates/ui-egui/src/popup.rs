//! Shared dialog frame: a draggable title bar, a corner close button, a scrolling body and a fixed footer.

use std::hash::Hash;

use egui::{
    Align2, Area, Context, CursorIcon, Frame, Id, Label, ModalResponse, Order, Pos2, Rect, RichText, Role, ScrollArea, Sense, Stroke, Ui,
    UiBuilder, UiKind, Vec2, ViewportBuilder, ViewportCommand, ViewportId, WidgetInfo, vec2,
};

use crate::lang::t;
use crate::style::{dialog_row, pal};

const TITLE_HEIGHT: f32 = 30.0;
const FRAME_MARGIN: f32 = 24.0;
/// Where a dialog leaves its own minimum height for its `body`, under its content's id.
const MIN_HEIGHT: &str = "popup-min-height";
/// Where a dialog in a window of its own finds the room the main window gives it, under its viewport.
const ROOM: &str = "popup-room";
/// A dialog's frame round its title and content, in a window of its own: as egui's own dialogs stand off their edge.
const DIALOG_MARGIN: f32 = 8.0;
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
    width: f32,
    min_height: f32,
    closable: bool,
}

impl Modal {
    pub(crate) fn new(id: Id, title: impl Into<String>) -> Self {
        Self { id, title: title.into(), width: 580.0, min_height: 0.0, closable: true }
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
    pub(crate) fn closable(mut self, closable: bool) -> Self {
        self.closable = closable;
        self
    }

    pub(crate) fn show<R>(self, ctx: &Context, mut content: impl FnMut(&mut Ui) -> R) -> Response<R> {
        if crate::own_window::native(ctx) {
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
        let response = egui::Modal::new(self.id).area(area).show(ctx, |ui| {
            self.fit(ui, room);
            let margin = f32::from(ui.spacing().menu_margin.right);
            let (shut, drag) = self.title_bar(ui, margin);
            close = shut;
            if drag.dragged() {
                delta = drag.drag_delta();
            }
            content(ui)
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
        // At most the window less a margin; above that the body scrolls (`body`). At least the dialog's own minimum,
        // which `body` fills, so its buttons stay at the bottom: never what the area measured last frame, or a dialog
        // that was once tall would stay tall.
        let most = (room.y - FRAME_MARGIN).max(80.0);
        ui.set_max_height(most);
        let least = self.min_height.min((room.y - FRAME_MARGIN).max(0.0));
        ui.set_min_height(least);
        ui.data_mut(|d| d.insert_temp(ui.scope_id().with(MIN_HEIGHT), least));
    }

    /// The title bar: the title, which drags the dialog, and the corner's close button. Whether the button was clicked, and
    /// the title's response. The × stands on the frame's outer corner, `margin` out of the content's, on the dialog's own
    /// layer so a dialog above this one covers it.
    fn title_bar(&self, ui: &mut Ui, margin: f32) -> (bool, egui::Response) {
        let (bar, _) = ui.allocate_exact_size(vec2(ui.available_width(), TITLE_HEIGHT), Sense::hover());
        ui.painter().rect_filled(bar, 3.0, pal().panel);
        let corner = bar.right_top() + vec2(margin - 2.0, 2.0 - margin);
        let close_rect = Rect::from_min_size(corner - vec2(TITLE_HEIGHT, 0.0), Vec2::splat(TITLE_HEIGHT));
        let title_rect = Rect::from_min_max(bar.left_top(), egui::pos2(close_rect.left(), bar.bottom()));
        let drag = ui.interact(title_rect, self.id.with("title"), Sense::drag()).on_hover_cursor(CursorIcon::Grab);
        crate::own_window::drag_by(ui, &drag);
        ui.put(title_rect.shrink2(vec2(6.0, 0.0)), Label::new(RichText::new(&self.title).heading()).truncate().selectable(false));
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
        ui.add_space(4.0);
        (close, drag)
    }

    /// The dialog laid out in a window of its own, from its top left corner: its frame, title and content. Whether its × was
    /// clicked, and the rectangle it took.
    fn framed<R>(&self, ui: &mut Ui, room: Vec2, mut content: impl FnMut(&mut Ui) -> R) -> (bool, Rect) {
        let width = self.width.min((room.x - FRAME_MARGIN).max(120.0)) + 2.0 * DIALOG_MARGIN;
        let open = Rect::from_min_size(ui.max_rect().min, vec2(width, room.y));
        let mut close = false;
        let shown = ui.scope_builder(UiBuilder::new().max_rect(open), |ui| {
            Frame::new().inner_margin(DIALOG_MARGIN).show(ui, |ui| {
                self.fit(ui, room);
                let (shut, _) = self.title_bar(ui, DIALOG_MARGIN);
                close = shut;
                content(ui);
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
        let backdrop = egui::Modal::new(self.id.with("backdrop")).frame(Frame::NONE).show(ctx, |_| {});
        // Put away while the system's file dialog is open: shown again, it is a new window, in front.
        if ctx.data(|d| d.get_temp::<bool>(Id::unique(FILE_DIALOG))).unwrap_or(false) {
            return Response { embedded: None, close: false, closable: self.closable };
        }
        if backdrop.backdrop_response.clicked() || backdrop.backdrop_response.drag_started() {
            ctx.send_viewport_cmd_to(id, ViewportCommand::Focus);
        }
        let size_id = self.id.with("own-size");
        let width = self.width.min((room.x - FRAME_MARGIN).max(120.0)) + 2.0 * DIALOG_MARGIN;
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
        if fresh {
            let open = Rect::from_min_size(Pos2::ZERO, vec2(width, room.y));
            let layer = egui::LayerId::new(Order::Background, self.id.with("measure"));
            let mut ui = Ui::new(ctx.clone(), self.id.with("measure"), UiBuilder::new().layer_id(layer).max_rect(open).invisible());
            let (_, dialog) = self.framed(&mut ui, room, &mut content);
            let size = dialog.size().min(room + vec2(2.0 * DIALOG_MARGIN, 0.0));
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
        let builder = crate::own_window::borderless(ViewportBuilder::default())
            .with_title(&self.title)
            .with_position(pos)
            .with_inner_size(size)
            .with_resizable(false)
            .with_minimize_button(false)
            .with_window_level(crate::own_window::level(crate::own_window::app_focused(ctx)));
        let (close, measured) = ctx.show_viewport_immediate(id, builder, |ui, _| {
            let ctx = ui.ctx().clone();
            // The viewport asked outside `data_mut`: the context's lock is held there, and asking for it again never returns.
            let here = ctx.viewport_id();
            ctx.data_mut(|d| d.insert_temp(Id::unique((ROOM, here)), room));
            let all = ui.max_rect();
            ui.painter().rect_filled(all, 0.0, ctx.global_style().visuals.window_fill);
            ui.painter().rect_stroke(all, 0.0, Stroke::new(1.0, pal().border), egui::StrokeKind::Inside);
            // Every pass of the window draws the dialog: egui runs a pass again when it meets something new (a grid), and
            // that pass is the one shown, so a dialog drawn only in the first came up empty and shrank to its title.
            let (close, dialog) = self.framed(ui, room, &mut content);
            let escape = self.closable
                && !egui::Popup::is_any_open(&ctx)
                && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
            let asked = ctx.input(|i| i.viewport().close_requested());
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
                    // A layer with nothing in it (the backdrop of a dialog opened from this one, the Color dialog's) or over the
                    // whole window is no popup: at the window's corner, an empty one was taken for a popup pushed there.
                    .filter(|(r, _)| r.width() > 0.5 && r.height() > 0.5 && !r.contains_rect(all))
                    .collect()
            });
            (close || escape || asked, window_size(all, dialog, &popups, all.size()))
        });
        if ctx.data_mut(|d| d.remove_temp::<bool>(self.id.with("own-focus"))).unwrap_or(false) {
            ctx.send_viewport_cmd_to(id, ViewportCommand::Focus);
        }
        let measured = measured.min(room + vec2(2.0 * DIALOG_MARGIN, 0.0));
        if (measured - size).length() > 0.5 {
            ctx.data_mut(|d| d.insert_temp(size_id, measured));
            ctx.request_repaint();
        }
        Response { embedded: None, close, closable: self.closable }
    }
}

/// How big a dialog's window of its own must be to hold the dialog (`dialog`) and each popup open in it whole: egui keeps a
/// popup inside the window (`window`), pushing it against an edge and cutting it there when the window is too small, so a
/// popup against its bottom or top edge asks for its own height more, and one against its right edge its own width more,
/// where it would stand by what opened it; once it stands there, clear of the edge, the window holds it with a margin for
/// its shadow and no more. One against the left edge only, as a list opened by a button at the dialog's left stands, asks
/// for nothing: a wider window would not move it, and grew by the list's width.
fn holding(window: Rect, dialog: Rect, popups: &[Rect]) -> Vec2 {
    const SHADOW: f32 = 12.0;
    let mut need = dialog;
    for p in popups {
        need = need.union(p.expand(SHADOW));
        let inside = window.shrink(1.0);
        if p.max.x >= inside.max.x {
            need.max.x = need.max.x.max(window.min.x + dialog.width() + p.width() + SHADOW);
        }
        if p.min.y <= inside.min.y || p.max.y >= inside.max.y {
            need.max.y = need.max.y.max(window.min.y + dialog.height() + p.height() + SHADOW);
        }
    }
    need.max - window.min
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
    let footer = dialog_row(ui) + 12.0;
    let max_height = body_room(ui);
    let least = ui.data(|d| d.get_temp::<f32>(ui.scope_id().with(MIN_HEIGHT))).unwrap_or(0.0);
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
    let footer = dialog_row(ui) + 12.0;
    (room(ui.ctx()).y - FRAME_MARGIN - TITLE_HEIGHT - footer - 12.0).max(40.0)
}

/// A footer remains outside the body's scroll area, at the bottom of the dialog.
pub(crate) fn footer<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    ui.add_space(4.0);
    let y = ui.cursor().top();
    ui.painter().hline(ui.max_rect().x_range(), y, Stroke::new(1.0, pal().border));
    ui.add_space(8.0);
    // One row's height to lay out in, not what is left of the window: a right-to-left row centred on the cross axis would
    // otherwise sit halfway down the window's height, and the dialog grow to hold it.
    let row = vec2(ui.available_width(), dialog_row(ui));
    let layout = *ui.layout();
    let result = ui.allocate_ui_with_layout(row, layout, add).inner;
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

    #[test]
    fn a_list_against_the_left_edge_doesnt_widen_a_dialogs_window() {
        let window = Rect::from_min_size(Pos2::ZERO, vec2(575.0, 600.0));
        let dialog = Rect::from_min_size(Pos2::ZERO, vec2(575.0, 560.0));
        // New Pattern's list, under its button at the dialog's left, inside the window but for its left edge.
        let list = Rect::from_min_size(egui::pos2(0.0, 300.0), vec2(100.0, 60.0));
        assert_eq!(holding(window, dialog, &[list]), vec2(575.0, 560.0));
        // Against the right edge, it asks for its width more; against the bottom, its height.
        let right = Rect::from_min_size(egui::pos2(475.0, 300.0), vec2(100.0, 60.0));
        assert_eq!(holding(window, dialog, &[right]).x, 575.0 + 100.0 + 12.0);
        let low = Rect::from_min_size(egui::pos2(40.0, 540.0), vec2(100.0, 60.0));
        assert_eq!(holding(window, dialog, &[low]).y, 560.0 + 60.0 + 12.0);
    }
}
