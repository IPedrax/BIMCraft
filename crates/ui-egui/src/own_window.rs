//! Windows of the app's own on the desktop: a floating view, a floating palette or a dialog as a system window of its own
//! (an egui viewport), so it can be dragged off the main window onto any screen. None wears the system's title bar, on any
//! system: each draws its own header, whose ground moves the window by the system's own move (`StartDrag`), and thin zones
//! along its edges resize it. While BIMCraft has the focus its windows stay over the main one; while another app has it,
//! they go back to being ordinary windows, so they never lie over someone else's work.
//!
//! Where egui can't open a window (the tests' harness), [`native`] is false and the callers draw their windows inside the
//! main one, as they always did.

use egui::{
    Context, Event, Id, LayerId, Order, PointerButton, Pos2, RawInput, Rect, ResizeDirection, Sense, Stroke, StrokeKind, Ui, UiBuilder,
    Vec2, ViewportBuilder, ViewportCommand, ViewportId, WindowLevel, vec2,
};

use crate::style::pal;

/// How deep the zones along a window's edges that resize it are, in points.
const EDGE: f32 = 5.0;

/// Whether windows of the app's own open on the desktop: false where egui embeds them in the main window.
pub(crate) fn native(ctx: &Context) -> bool {
    !ctx.embed_viewports()
}

/// Whether `ui` is drawn in a window of its own, not the main one.
pub(crate) fn inside(ui: &Ui) -> bool {
    ui.ctx().viewport_id() != ViewportId::ROOT
}

/// Where the main window's inside starts on the desktop, in points.
fn origin(ctx: &Context) -> Pos2 {
    ctx.input_for(ViewportId::ROOT, |i| i.viewport().inner_rect.map(|r| r.min)).unwrap_or(Pos2::ZERO)
}

/// Whether any of BIMCraft's windows has the keyboard's focus.
pub(crate) fn app_focused(ctx: &Context) -> bool {
    ctx.input_for(ViewportId::ROOT, |i| i.raw.viewports.values().any(|v| v.focused == Some(true)))
}

/// Over the main window while the app is in front; an ordinary window while another app is.
pub(crate) fn level(focused: bool) -> WindowLevel {
    if focused { WindowLevel::AlwaysOnTop } else { WindowLevel::Normal }
}

/// The desktop the app's windows open on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Desktop {
    Windows,
    Mac,
    Wayland,
    X11,
}

impl Desktop {
    /// This system's: on Linux, Wayland where winit finds one (`WAYLAND_DISPLAY` or `WAYLAND_SOCKET`, as it looks), else X11.
    pub fn here() -> Self {
        let set = |name: &str| std::env::var_os(name).is_some_and(|v| !v.is_empty());
        if cfg!(windows) {
            Desktop::Windows
        } else if cfg!(target_os = "macos") {
            Desktop::Mac
        } else if set("WAYLAND_DISPLAY") || set("WAYLAND_SOCKET") {
            Desktop::Wayland
        } else {
            Desktop::X11
        }
    }
}

/// Whether a window of the app's own can be see-through with its ground painted round, `processor` saying the window is drawn
/// without a graphics card: macOS and Wayland always blend a window with what is behind it. Windows rounds a window itself
/// (`borderless`) and its usual surface has no see-through pixels; X11 may have no compositor, and the corners would be black
/// specks; the processor's pixels have no alpha.
pub fn paints_round(desktop: Desktop, processor: bool) -> bool {
    !processor && matches!(desktop, Desktop::Mac | Desktop::Wayland)
}

/// Tells this frame's windows whether the desktop shows a see-through window (`BimApp::round_windows`). The main window was
/// made see-through for its dialogs' sake (eframe gives every surface the main window's choice) and paints all of itself, so
/// it is told once to be opaque again: the desktop then needn't blend it.
pub(crate) fn round(ctx: &Context, on: bool) {
    let key = Id::unique("round-windows");
    let was = ctx.data_mut(|d| {
        let was = d.get_temp::<bool>(key);
        d.insert_temp(key, on);
        was
    });
    if on && was.is_none() {
        ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::Transparent(false));
    }
}

/// Whether a window made this frame is see-through with its ground painted round: where the desktop shows that, in the
/// Floating layout.
pub(crate) fn see_through(ctx: &Context) -> bool {
    !crate::style::compact() && ctx.data(|d| d.get_temp::<bool>(Id::unique("round-windows"))).unwrap_or(false)
}

/// A window with no system title bar or frame, on every system. macOS's borderless windows keep their Minimize (winit leaves
/// them miniaturizable), and the title stays the window's name in the taskbar and the window list.
///
/// Its corners are the layout's, where the system can round a window with no frame (Windows 11): round in Floating, square in
/// Compact. The window stays opaque, so nothing is painted round here: the system cuts the corners.
pub(crate) fn borderless(builder: ViewportBuilder) -> ViewportBuilder {
    egui_winit::round_borderless(!crate::style::compact());
    builder
        .with_decorations(false)
        .with_titlebar_shown(false)
        .with_title_shown(false)
        .with_titlebar_buttons_shown(false)
        .with_has_shadow(true)
        .with_taskbar(true)
}

/// A window of the app's own: where it stands (from the main window's inside, so a layout kept in the settings means the
/// same in either kind of window) and how big it is.
pub(crate) struct OwnWindow {
    key: Id,
    title: String,
    at: Pos2,
    size: Vec2,
    min: Vec2,
    fullscreen: bool,
}

/// What a window of the app's own did this frame.
pub(crate) struct Placed {
    /// Where it stands now, from the main window's inside: on another screen it may be far outside it.
    pub at: Pos2,
    pub size: Vec2,
    /// The system asked to close it (Alt+F4, Cmd+W).
    pub close: bool,
    /// It fills its screen: asked to, and not left by the system's own way out (Escape on macOS, the green button).
    pub fullscreen: bool,
}

/// What the window was last asked to be, and what it last said it was: a new `at` from the caller (the Float menu, a
/// layout read back) moves it, its own report doesn't.
#[derive(Clone, Copy)]
struct Asked {
    pos: Pos2,
    size: Vec2,
    told_at: Pos2,
    told_size: Vec2,
}

impl OwnWindow {
    pub(crate) fn new(key: Id, title: impl Into<String>, at: Pos2, size: Vec2) -> Self {
        Self { key, title: title.into(), at, size, min: vec2(180.0, 120.0), fullscreen: false }
    }

    /// Full screen, on the screen it stands on: the system's own (a space of its own on macOS, the whole monitor on Windows
    /// and Linux).
    pub(crate) fn fullscreen(mut self, on: bool) -> Self {
        self.fullscreen = on;
        self
    }

    pub(crate) fn min_size(mut self, min: Vec2) -> Self {
        self.min = min;
        self
    }

    /// The viewport this window is.
    pub(crate) fn viewport(key: Id) -> ViewportId {
        ViewportId::from_hash_of(("own-window", key))
    }

    pub(crate) fn show(self, ctx: &Context, mut add: impl FnMut(&mut Ui)) -> Placed {
        let id = Self::viewport(self.key);
        let origin = origin(ctx);
        let memo = self.key.with("own-window-asked");
        let fresh = Asked { pos: origin + self.at.to_vec2(), size: self.size, told_at: self.at, told_size: self.size };
        let mut asked = ctx.data(|d| d.get_temp::<Asked>(memo)).unwrap_or(fresh);
        if (asked.told_at - self.at).length() > 1.0 {
            asked.pos = origin + self.at.to_vec2();
        }
        if (asked.told_size - self.size).length() > 1.0 {
            asked.size = self.size;
        }
        let builder = borderless(ViewportBuilder::default())
            .with_title(&self.title)
            .with_position(asked.pos)
            .with_inner_size(asked.size)
            .with_min_inner_size(self.min)
            .with_resizable(true)
            .with_fullscreen(self.fullscreen)
            .with_window_level(level(app_focused(ctx)));
        let (min, want) = (self.min, self.fullscreen);
        let (outer, close, full) = ctx.show_viewport_immediate(id, builder, |ui, _| {
            let all = ui.max_rect();
            ui.painter().rect_filled(all, 0.0, pal().surface);
            add(ui);
            // A change of `with_fullscreen` is the command: egui sends it once, when the builder changes.
            let full = ui.input(|i| i.viewport().fullscreen);
            if !want {
                edges(ui, min);
            }
            ui.input(|i| (i.viewport().inner_rect, i.viewport().close_requested(), full))
        });
        let fullscreen = left_fullscreen(want, ctx.data(|d| d.get_temp::<bool>(memo.with("full"))), full);
        ctx.data_mut(|d| d.insert_temp(memo.with("full"), full == Some(true)));
        let (at, size) = outer.map_or((self.at, self.size), |r| (r.min - origin.to_vec2(), r.size()));
        asked.told_at = at;
        asked.told_size = size;
        ctx.data_mut(|d| d.insert_temp(memo, asked));
        Placed { at, size, close, fullscreen }
    }
}

/// Whether a window asked to be full screen (`want`) still is: it stays asked until the system says it was full screen
/// (`was`) and now isn't (`now`), the user having left by the system's own way (Escape, the green button), not ours.
fn left_fullscreen(want: bool, was: Option<bool>, now: Option<bool>) -> bool {
    want && !(was == Some(true) && now == Some(false))
}

/// The ground of a header in a window of the app's own: a press and drag on it moves the window, by the system's move, so the
/// window goes to any screen and the system's snapping works. Call where the header's response is.
pub(crate) fn drag_by(ui: &Ui, header: &egui::Response) {
    if inside(ui) && header.drag_started_by(PointerButton::Primary) {
        hand_over(ui.ctx(), ViewportCommand::StartDrag);
    }
}

/// Asks the system to move or resize the window being drawn (`StartDrag`, `BeginResize`). It has the pointer from here on, and
/// where it never says the button came up again (Wayland), the window would take it as held until the next click in it: so the
/// window lets go of it itself, in [`let_go`].
pub(crate) fn hand_over(ctx: &Context, command: ViewportCommand) {
    ctx.send_viewport_cmd(command);
    let given = handed_over(ctx.viewport_id());
    ctx.data_mut(|d| d.insert_temp(given, ()));
    ctx.request_repaint();
}

fn handed_over(window: ViewportId) -> Id {
    Id::unique(("pointer-handed-over", window))
}

/// Where the system was given the pointer last frame ([`hand_over`]), the button comes up in `raw`, the input of the next one.
/// Should the system say so too, later, it changes nothing.
pub(crate) fn let_go(ctx: &Context, raw: &mut RawInput) {
    if ctx.data_mut(|d| d.remove_temp::<()>(handed_over(raw.viewport_id))).is_none() {
        return;
    }
    let held = ctx.viewport_for(raw.viewport_id, |v| v.input.pointer.primary_down().then(|| v.input.pointer.interact_pos()).flatten());
    if let Some(pos) = held {
        raw.events.insert(0, Event::PointerButton { pos, button: PointerButton::Primary, pressed: false, modifiers: Default::default() });
    }
}

/// Minimizes the window `ui` is drawn in.
pub(crate) fn minimize(ui: &Ui) {
    if inside(ui) {
        ui.ctx().send_viewport_cmd(ViewportCommand::Minimized(true));
    }
}

/// The window's border and the zones along its edges that resize it. On Windows and Linux the system resizes it
/// (`BeginResize`); macOS can't be asked to, so there the window follows the pointer.
fn edges(ui: &mut Ui, min: Vec2) {
    let ctx = ui.ctx().clone();
    let w = ctx.content_rect();
    let layer = LayerId::new(Order::Foreground, Id::unique("own-window-frame"));
    let top = ui.new_child(UiBuilder::new().layer_id(layer).max_rect(w));
    top.painter().rect_stroke(w, 0.0, Stroke::new(1.0, pal().border), StrokeKind::Inside);
    let held = Id::unique("own-window-resize");
    for (i, (r, dir, cursor)) in crate::titlebar::zones(w, EDGE, None).into_iter().enumerate() {
        let resp = top.interact(r, Id::unique(("own-window-edge", i)), Sense::DRAG).on_hover_cursor(cursor);
        if !resp.drag_started_by(PointerButton::Primary) && !resp.dragged() {
            continue;
        }
        if !cfg!(target_os = "macos") {
            if resp.drag_started_by(PointerButton::Primary) {
                hand_over(&ctx, ViewportCommand::BeginResize(dir));
            }
            continue;
        }
        let Some(outer) = ctx.input(|i| i.viewport().outer_rect) else { continue };
        let Some(local) = ctx.input(|i| i.pointer.latest_pos()) else { continue };
        let pointer = outer.min + local.to_vec2();
        if resp.drag_started() {
            ctx.data_mut(|d| d.insert_temp(held, (outer, pointer)));
        }
        let Some((start, from)) = ctx.data(|d| d.get_temp::<(Rect, Pos2)>(held)) else { continue };
        let next = resized(start, dir, pointer - from, min);
        if next != outer {
            ctx.send_viewport_cmd(ViewportCommand::OuterPosition(next.min));
            ctx.send_viewport_cmd(ViewportCommand::InnerSize(next.size()));
        }
    }
}

/// A window's rectangle `start` resized by its `dir` edge moved by `delta`, no smaller than `min`: the opposite edge stays.
pub(crate) fn resized(start: Rect, dir: ResizeDirection, delta: Vec2, min: Vec2) -> Rect {
    use ResizeDirection::*;
    let (mut r, d) = (start, delta);
    if matches!(dir, West | NorthWest | SouthWest) {
        r.min.x = (start.min.x + d.x).min(start.max.x - min.x);
    }
    if matches!(dir, East | NorthEast | SouthEast) {
        r.max.x = (start.max.x + d.x).max(start.min.x + min.x);
    }
    if matches!(dir, North | NorthWest | NorthEast) {
        r.min.y = (start.min.y + d.y).min(start.max.y - min.y);
    }
    if matches!(dir, South | SouthWest | SouthEast) {
        r.max.y = (start.max.y + d.y).max(start.min.y + min.y);
    }
    r
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::pos2;

    #[test]
    fn a_resize_moves_only_the_edge_it_holds_and_keeps_the_least_size() {
        let start = Rect::from_min_max(pos2(100.0, 100.0), pos2(500.0, 400.0));
        let min = vec2(200.0, 100.0);
        let east = resized(start, ResizeDirection::East, vec2(50.0, 30.0), min);
        assert_eq!(east, Rect::from_min_max(pos2(100.0, 100.0), pos2(550.0, 400.0)));
        let nw = resized(start, ResizeDirection::NorthWest, vec2(-20.0, -10.0), min);
        assert_eq!(nw, Rect::from_min_max(pos2(80.0, 90.0), pos2(500.0, 400.0)), "the far corner stays");
        let tiny = resized(start, ResizeDirection::West, vec2(390.0, 0.0), min);
        assert_eq!(tiny.width(), 200.0, "never narrower than its least");
        assert_eq!(tiny.max.x, 500.0);
    }

    #[test]
    fn full_screen_holds_until_the_system_says_it_was_left() {
        assert!(left_fullscreen(true, None, None), "asked, not yet known");
        assert!(left_fullscreen(true, Some(false), Some(false)), "asked, the system not yet there");
        assert!(left_fullscreen(true, Some(true), Some(true)));
        assert!(!left_fullscreen(true, Some(true), Some(false)), "left by the system's own way");
        assert!(!left_fullscreen(false, Some(true), Some(true)), "our Exit Full Screen");
    }

    #[test]
    fn own_windows_lie_over_the_main_one_only_while_the_app_is_in_front() {
        assert_eq!(level(true), WindowLevel::AlwaysOnTop);
        assert_eq!(level(false), WindowLevel::Normal);
    }

    #[test]
    fn no_system_title_bar_on_any_system() {
        let b = borderless(ViewportBuilder::default());
        assert_eq!(b.decorations, Some(false));
        assert_eq!(b.titlebar_shown, Some(false));
        assert_eq!(b.title_shown, Some(false));
        assert_eq!(b.titlebar_buttons_shown, Some(false));
    }
}
