//! Windows of the app's own (`own_window.rs`: floating views, palettes and dialogs as windows on the desktop), driven as
//! eframe drives them: viewports aren't embedded, and each window's frame runs inside the main window's, with the input
//! sent to that window. The harness reads only the main window's widgets, so a window of its own is told what happens in it
//! by events at points in it.

use super::*;
use egui::{Context, Event, ImmediateViewport, RawInput, Rect, Vec2, ViewportId, ViewportInfo};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;

thread_local! {
    /// Each window of the app's own shown so far: its title and where it stands on the desktop.
    static SHOWN: RefCell<HashMap<ViewportId, (String, Rect)>> = RefCell::new(HashMap::new());
    /// How many passes each window's last frame ran: the last is the one shown.
    static PASSES: RefCell<HashMap<ViewportId, usize>> = RefCell::new(HashMap::new());
    /// The last frame's paint shapes, when a test asks to capture one window.
    static CAPTURE: RefCell<Option<(ViewportId, Vec<egui::epaint::ClippedShape>)>> = const { RefCell::new(None) };
    /// Whether a window takes a new size a frame after it is asked to, as the system's do; at once otherwise.
    static LATE: Cell<bool> = const { Cell::new(false) };
    /// The size each window was last asked to take.
    static ASKED: RefCell<HashMap<ViewportId, Vec2>> = RefCell::new(HashMap::new());
    /// Whether a list is open in each window after its last frame.
    static LISTS: RefCell<HashMap<ViewportId, bool>> = RefCell::new(HashMap::new());
    /// Whether each window was last asked to be see-through.
    static SEE_THROUGH: RefCell<HashMap<ViewportId, Option<bool>>> = RefCell::new(HashMap::new());
    /// The events waiting for a window's next frame.
    static QUEUE: RefCell<HashMap<ViewportId, Vec<Event>>> = RefCell::new(HashMap::new());
}

/// Windows of the app's own open as they do on the desktop: each runs its frame inside the main window's, as eframe's
/// immediate viewports do, with the events sent to it ([`send`]).
pub(super) fn own_windows(h: &mut Harness<BimApp>) {
    h.ctx.set_embed_viewports(false);
    renderer();
    h.run();
}

/// Each window of the app's own runs its frame inside the main window's, as eframe's immediate viewports do.
fn renderer() {
    Context::set_immediate_viewport_renderer(|ctx, viewport| {
        let ImmediateViewport { ids, builder, mut viewport_ui_cb } = viewport;
        let asked = builder.inner_size.unwrap_or(vec2(400.0, 300.0));
        let had = ASKED.with(|a| a.borrow_mut().insert(ids.this, asked)).unwrap_or(asked);
        let size = if LATE.get() { had } else { asked };
        let rect = Rect::from_min_size(builder.position.unwrap_or(Pos2::ZERO), size);
        SHOWN.with(|s| s.borrow_mut().insert(ids.this, (builder.title.clone().unwrap_or_default(), rect)));
        SEE_THROUGH.with(|s| s.borrow_mut().insert(ids.this, builder.transparent));
        let events = QUEUE.with(|q| q.borrow_mut().remove(&ids.this)).unwrap_or_default();
        let time = ctx.input(|i| i.time);
        let mut input = RawInput {
            viewport_id: ids.this,
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
            events,
            focused: true,
            time: Some(time),
            ..RawInput::default()
        };
        let info = ViewportInfo { inner_rect: Some(rect), outer_rect: Some(rect), focused: Some(true), ..ViewportInfo::default() };
        input.viewports.insert(ids.this, info);
        // eframe hands the window's textures to the card; here nothing draws them.
        let mut list = false;
        let mut out = ctx.run_ui(input, |ui| {
            viewport_ui_cb(ui);
            list = egui::Popup::is_any_open(ui.ctx());
        });
        LISTS.with(|l| l.borrow_mut().insert(ids.this, list));
        PASSES.with(|p| p.borrow_mut().insert(ids.this, out.platform_output.num_completed_passes));
        out.textures_delta.clear();
        CAPTURE.with(|capture| {
            if let Some((id, shapes)) = capture.borrow_mut().as_mut()
                && *id == ids.this
            {
                *shapes = out.shapes;
            }
        });
    });
}

/// The titles of the windows of the app's own shown so far.
pub(super) fn shown() -> Vec<String> {
    SHOWN.with(|s| s.borrow().values().map(|v| v.0.clone()).collect())
}

/// The window of the app's own whose title is `title`.
fn window(title: &str) -> ViewportId {
    SHOWN.with(|s| s.borrow().iter().find(|(_, (t, _))| t == title).map(|(id, _)| *id)).unwrap_or_else(|| {
        panic!("no window of its own is called {title}: {:?}", SHOWN.with(|s| s.borrow().values().map(|v| v.0.clone()).collect::<Vec<_>>()))
    })
}

/// Where a window of the app's own stands on the desktop.
fn window_rect(id: ViewportId) -> Rect {
    SHOWN.with(|s| s.borrow().get(&id).map(|v| v.1)).unwrap_or(Rect::NOTHING)
}

/// An event for a window's next frame, at points in the window.
fn send(h: &mut Harness<BimApp>, to: ViewportId, events: impl IntoIterator<Item = Event>) {
    QUEUE.with(|q| q.borrow_mut().entry(to).or_default().extend(events));
    h.run();
}

fn hover(h: &mut Harness<BimApp>, to: ViewportId, at: Pos2) {
    send(h, to, [Event::PointerMoved(at)]);
}

/// A primary click at `at` in a window: the pointer comes there a frame before, and the button goes down and comes up in
/// frames of their own, as a hand's does.
fn click_in(h: &mut Harness<BimApp>, to: ViewportId, at: Pos2) {
    hover(h, to, at);
    let button = |pressed| Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
    send(h, to, [button(true)]);
    send(h, to, [button(false)]);
}

fn wheel(h: &mut Harness<BimApp>, to: ViewportId, at: Pos2) {
    hover(h, to, at);
    let notch = Event::MouseWheel {
        unit: MouseWheelUnit::Point,
        delta: vec2(0.0, 120.0),
        modifiers: Modifiers::NONE,
        phase: TouchPhase::Move,
        source: egui::MouseWheelSource::Unknown,
    };
    send(h, to, [notch]);
}

fn first_wall(h: &Harness<BimApp>) -> Id {
    h.state().session.model.elements.iter().find(|(_, e)| e.category() == "wall").map(|(id, _)| *id).unwrap()
}

/// The two plans of a box with two levels, Level 2 in a window of its own and Level 1 the active view.
fn level_two_in_its_own_window() -> (Harness<'static, BimApp>, Sheet, Sheet, ViewportId) {
    let mut h = app(BOX);
    let levels: Vec<Id> = h.state().session.model.levels().iter().map(|(id, _)| *id).collect();
    let (one, two) = (Sheet::Plan(levels[0]), Sheet::Plan(levels[1]));
    h.state_mut().open_sheet(two);
    h.run();
    own_windows(&mut h);
    h.state_mut().float_view(two, pos2(500.0, 300.0));
    h.run();
    h.state_mut().open_sheet(one);
    h.run();
    let w = crate::own_window::OwnWindow::viewport(egui::Id::unique(("view-window", two)));
    (h, one, two, w)
}

fn scale(h: &Harness<BimApp>, sheet: Sheet) -> f64 {
    let Sheet::Plan(level) = sheet else { panic!("{sheet:?}") };
    h.state().canvas.current_view(level).map(|v| v.scale).unwrap()
}

#[test]
fn edit_type_opens_in_a_window_of_its_own_and_escape_there_closes_it() {
    let mut h = app(BOX);
    own_windows(&mut h);
    let wall = first_wall(&h);
    h.state_mut().selection = vec![wall];
    h.state_mut().edit_type();
    // Frames pass with the dialog in its own window: it used to lock the app up for good on its first.
    h.run();
    h.run();
    assert!(h.state().type_dialog.is_some());
    let dialog = window("Type Properties");
    assert!(window_rect(dialog).width() > 100.0, "as wide as what it holds");
    let escape = Event::Key { key: Key::Escape, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE };
    send(&mut h, dialog, [escape]);
    assert!(h.state().type_dialog.is_none(), "Escape in its window closes it");
}

#[test]
fn native_type_properties_has_one_surface_and_outline() {
    let mut h = app(BOX);
    own_windows(&mut h);
    let dialog = ViewportId::from_hash_of(("dialog", egui::Id::unique("type-properties")));
    CAPTURE.with(|capture| capture.replace(Some((dialog, Vec::new()))));
    h.state_mut().selection = vec![first_wall(&h)];
    h.state_mut().edit_type();
    h.run();
    h.run();

    let (_, shapes) = CAPTURE.with(|capture| capture.take()).expect("capture Type Properties");
    let bounds = Rect::from_min_size(Pos2::ZERO, window_rect(dialog).size());
    let chrome = super::popup::corner_rects(&shapes, bounds);
    assert_eq!(chrome.len(), 1, "{chrome:?}");
    let frame = chrome[0];
    assert_eq!(frame.rect, bounds);
    assert_eq!(frame.corner_radius, egui::CornerRadius::ZERO);
    let palette = crate::style::pal();
    assert_eq!(frame.fill, palette.surface);
    assert_eq!(frame.stroke, egui::Stroke::new(1.0, palette.border));
}

#[test]
fn a_floating_view_in_its_own_window_takes_the_first_wheel_over_it() {
    let (mut h, one, two, w) = level_two_in_its_own_window();
    let before = scale(&h, two);
    let middle = window_rect(w).size().to_pos2() / 2.0 + vec2(0.0, 20.0);
    hover(&mut h, w, middle);
    assert_eq!(h.state().sheet, one, "passing over it leaves the active view as it is");
    wheel(&mut h, w, middle);
    assert_eq!(h.state().sheet, two, "the wheel over it makes it the active view");
    assert!(scale(&h, two) > before * 1.05, "and zooms it, the first notch: {} then {}", before, scale(&h, two));
}

#[test]
fn a_floating_view_in_its_own_window_takes_the_first_click_over_it() {
    let (mut h, one, two, w) = level_two_in_its_own_window();
    tool(&mut h, "Wall");
    assert_eq!(h.state().sheet, one);
    let walls = |h: &Harness<BimApp>| h.state().session.model.elements.values().filter(|e| e.category() == "wall").count();
    let before = walls(&h);
    let middle = window_rect(w).size().to_pos2() / 2.0;
    // The first click starts the wall in Level 2, the second ends it: no click is spent on making the view active.
    click_in(&mut h, w, middle - vec2(80.0, 0.0));
    assert_eq!(h.state().sheet, two);
    click_in(&mut h, w, middle + vec2(80.0, 0.0));
    assert_eq!(walls(&h), before + 1, "two clicks, one wall");
    let Sheet::Plan(level) = two else { panic!("{two:?}") };
    let on = h.state().session.model.elements.values().filter_map(|e| match e {
        Element::Wall(wall) => h.state().session.model.elements.id(wall.level),
        _ => None,
    });
    assert_eq!(on.filter(|l| *l == level).count(), 1, "the new wall stands on Level 2");
}

#[test]
fn a_floating_view_inside_the_main_window_takes_the_first_wheel_over_it_too() {
    let mut h = app(BOX);
    let levels: Vec<Id> = h.state().session.model.levels().iter().map(|(id, _)| *id).collect();
    let (one, two) = (Sheet::Plan(levels[0]), Sheet::Plan(levels[1]));
    h.state_mut().open_sheet(two);
    h.run();
    h.state_mut().float_view(two, pos2(500.0, 300.0));
    h.run();
    h.state_mut().open_sheet(one);
    h.run();
    let before = scale(&h, two);
    let f = h.state().floating[0].clone();
    let middle = f.at + f.size / 2.0;
    h.hover_at(middle);
    h.run();
    assert_eq!(h.state().sheet, one);
    h.event(Event::MouseWheel {
        unit: MouseWheelUnit::Point,
        delta: vec2(0.0, 120.0),
        modifiers: Modifiers::NONE,
        phase: TouchPhase::Move,
        source: egui::MouseWheelSource::Unknown,
    });
    h.run();
    assert_eq!(h.state().sheet, two);
    assert!(scale(&h, two) > before * 1.05, "{} then {}", before, scale(&h, two));
}

/// The sizes a window of its own has been given, frame by frame, while `title` is open.
fn sizes(h: &mut Harness<BimApp>, title: &str, frames: usize) -> Vec<Vec2> {
    (0..frames)
        .filter_map(|_| {
            h.step();
            SHOWN.with(|s| s.borrow().values().find(|v| v.0 == title).map(|v| v.1.size()))
        })
        .collect()
}

#[test]
fn a_dialog_of_its_own_opens_at_its_whole_size_and_stays_so() {
    let mut h = app(BOX);
    own_windows(&mut h);
    h.state_mut().open_graphics(0);
    let title = "Visibility/Graphics Overrides for Floor Plan: Level 1";
    let seen = sizes(&mut h, title, 8);
    let Some(first) = seen.first() else { panic!("no window of its own is called {title}") };
    assert!(first.y > 300.0, "it opens as tall as what it holds: {seen:?}");
    assert!(seen.iter().all(|s| (*s - *first).length() < 0.5), "and never grows after it opened, item by item: {seen:?}");
    // Opened again, it is measured again before its window opens.
    h.state_mut().vg_dialog = None;
    h.run();
    SHOWN.with(|s| s.borrow_mut().clear());
    h.state_mut().open_graphics(0);
    let again = sizes(&mut h, title, 4);
    assert!(again.first().is_some_and(|s| (*s - *first).length() < 0.5), "{again:?} after {seen:?}");
}

/// A colour's swatch clicked in a dialog of its own, in an egui of its own: the dialog's window before and after, and the
/// Color window it opened, if any.
fn colour_swatch_in_a_dialog() -> (Rect, Rect, Option<Rect>) {
    let ctx = Context::default();
    ctx.set_embed_viewports(false);
    renderer();
    SHOWN.with(|s| s.borrow_mut().clear());
    let button = std::cell::Cell::new(Rect::NOTHING);
    let mut rgb = [40, 40, 40];
    let dialog = egui::Id::unique("colour-dialog");
    let window = ViewportId::from_hash_of(("dialog", dialog));
    let mut frame = |events: Vec<Event>| {
        QUEUE.with(|q| q.borrow_mut().entry(window).or_default().extend(events));
        let input = RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1400.0, 1000.0))), ..RawInput::default() };
        let mut out = ctx.run_ui(input, |ui| {
            let _ = crate::popup::Modal::new(dialog, "Line Graphics").width(220.0).show(ui.ctx(), |ui| {
                ui.label("Line color");
                button.set(crate::colour::srgb(ui, &mut rgb).rect);
            });
        });
        out.textures_delta.clear();
    };
    for _ in 0..3 {
        frame(vec![]);
    }
    let before = window_rect(window);
    let at = button.get().center();
    frame(vec![Event::PointerMoved(at)]);
    for pressed in [true, false] {
        frame(vec![Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE }]);
    }
    for _ in 0..6 {
        frame(vec![]);
    }
    let colour = SHOWN.with(|s| s.borrow().values().find(|v| v.0 == "Color").map(|v| v.1));
    (before, window_rect(window), colour)
}

#[test]
fn a_colour_swatch_in_a_dialog_of_its_own_opens_the_color_dialog_in_a_window_of_its_own() {
    let (before, after, colour) = colour_swatch_in_a_dialog();
    let Some(colour) = colour else { panic!("the swatch opened a Color window of its own") };
    assert!(colour.height() > 200.0, "it holds the whole picker: {colour:?}");
    assert_eq!(before, after, "the dialog the swatch is in neither stretches nor moves");
}

#[test]
fn a_list_in_a_dialog_of_its_own_neither_stretches_it_nor_shrinks_it() {
    let ctx = Context::default();
    ctx.set_embed_viewports(false);
    renderer();
    SHOWN.with(|s| s.borrow_mut().clear());
    let combo_id = std::cell::Cell::new(None);
    let want_open = std::cell::Cell::new(None::<bool>);
    let open = std::cell::Cell::new(false);
    let popup_rect = std::cell::Cell::new(None);
    let hidden = std::cell::Cell::new(false);
    let dialog = egui::Id::unique("list-dialog");
    let window = ViewportId::from_hash_of(("dialog", dialog));
    let frame = || {
        let input = RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1400.0, 1000.0))), ..RawInput::default() };
        let mut out = ctx.run_ui(input, |ui| {
            let _ = crate::popup::Modal::new(dialog, "Settings").width(300.0).popup_room(220.0).show(ui.ctx(), |ui| {
                ui.label("Mode");
                let r = egui::ComboBox::from_id_salt("mode").width(220.0).selected_text("embedded").show_ui(ui, |ui| {
                    for i in 0..20 {
                        let _ = ui.selectable_label(i == 0, format!("choice {i}"));
                    }
                });
                let id = r.response.id;
                combo_id.set(Some(id));
                // The dialog is a viewport of its own, and its memory holds the list: the list is opened and read here,
                // where a click on the combo and `ComboBox::is_open` both work, not through the root viewport's memory.
                let popup_id = id.with("popup");
                if let Some(want) = want_open.take() {
                    if want {
                        egui::Popup::open_id(ui.ctx(), popup_id);
                    } else {
                        egui::Popup::close_id(ui.ctx(), popup_id);
                    }
                }
                open.set(egui::ComboBox::is_open(ui.ctx(), id));
                popup_rect.set(ui.ctx().memory(|m| m.area_rect(popup_id)));
                if !hidden.get() {
                    ui.label("Scripts folder");
                }
            });
        });
        out.textures_delta.clear();
    };
    for _ in 0..3 {
        frame();
    }
    let before = window_rect(window);
    assert!(before.height() > 250.0, "the window keeps room for its list: {before:?}");
    assert!(combo_id.get().is_some(), "the list is drawn");
    // Open the list: the window must not stretch to hold it.
    want_open.set(Some(true));
    frame();
    for _ in 0..3 {
        frame();
    }
    assert!(open.get(), "the list is open");
    assert_eq!(window_rect(window), before, "an open list does not stretch the window");
    let local = Rect::from_min_size(Pos2::ZERO, before.size());
    let popup = popup_rect.get().expect("the list has an area");
    assert!(local.contains_rect(popup), "the list stays inside the window: {popup:?} in {local:?}");
    // Close it: the window must not shrink back.
    want_open.set(Some(false));
    frame();
    frame();
    assert!(!open.get(), "the list is closed");
    assert_eq!(window_rect(window), before, "a closed list does not shrink the window");
    // A field that hides, as `visible_when` does, leaves the room it was measured with: no jump.
    hidden.set(true);
    for _ in 0..4 {
        frame();
    }
    assert_eq!(window_rect(window), before, "a hidden field does not shrink the window");
}

#[test]
fn a_dialog_of_its_own_is_drawn_in_the_pass_that_is_shown_when_a_grid_comes_into_it() {
    let ctx = Context::default();
    ctx.set_embed_viewports(false);
    renderer();
    let dialog = egui::Id::unique("grid-dialog");
    let window = ViewportId::from_hash_of(("dialog", dialog));
    // The last pass the dialog's content was drawn in, in its window.
    let drawn = std::cell::Cell::new(None);
    let frame = |grid: bool| {
        drawn.set(None);
        let input = RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1400.0, 1000.0))), ..RawInput::default() };
        let mut out = ctx.run_ui(input, |ui| {
            let _ = crate::popup::Modal::new(dialog, "Grid").width(300.0).show(ui.ctx(), |ui| {
                if ui.ctx().viewport_id() == window {
                    drawn.set(Some(ui.ctx().current_pass_index()));
                }
                ui.label("A line before the table");
                if grid {
                    egui::Grid::new("new-grid").show(ui, |ui| {
                        for row in 0..8 {
                            ui.label(format!("Row {row}"));
                            ui.label("A value");
                            ui.end_row();
                        }
                    });
                }
            });
        });
        out.textures_delta.clear();
        let passes = PASSES.with(|p| p.borrow().get(&window).copied());
        (drawn.get(), passes)
    };
    for _ in 0..3 {
        frame(false);
    }
    let before = window_rect(window).height();
    let (drawn, passes) = frame(true);
    let Some(passes) = passes else { panic!("the dialog has a window of its own") };
    assert!(passes > 1, "a new grid runs the window's pass again");
    assert_eq!(drawn, Some(passes - 1), "the dialog is drawn in the last pass, the one shown, not left empty there");
    for _ in 0..3 {
        frame(true);
    }
    assert!(window_rect(window).height() > before + 100.0, "the window grows to the grid: {before} then {:?}", window_rect(window));
}

#[test]
fn every_kind_of_type_properties_in_a_window_of_its_own_keeps_its_table() {
    // A table under the dialog's head took the head for room the window had used, though the window is only as tall as
    // the dialog: each frame it came out a row shorter, the window was asked for that much less, and the dialog folded up
    // row by row to the last.
    let script = format!(
        "{BOX}\n{}\ndoor {{\"at\": [2000, 0]}}",
        r#"family {"name": "Chair", "category": "furniture", "parameters": [{"name": "Seat", "kind": "length", "value": 450}], "types": {"Small": {}}, "forms": [{"plane": "xy", "profile": [[-200, -200], [200, -200], [200, 200], [-200, 200]], "to": 450}]}
component {"family": "Chair", "type": "Small", "at": [2000, 2000]}
text {"text": "Note", "at": [5000, 3000]}"#
    );
    for category in ["wall", "door", "component", "text"] {
        let mut h = app(&script);
        own_windows(&mut h);
        let of = h.state().session.model.elements.iter().find(|(_, e)| e.category() == category).map(|(id, _)| *id).unwrap();
        h.state_mut().selection = vec![of];
        h.state_mut().edit_type();
        let seen = sizes(&mut h, "Type Properties", 16);
        let Some(first) = seen.first() else { panic!("{category}: no window of its own is called Type Properties") };
        assert!(first.y > 450.0, "a {category}'s type opens with its table whole: {seen:?}");
        assert!(seen.iter().all(|s| (*s - *first).length() < 0.5), "a {category}'s type keeps its size: {seen:?}");
        SHOWN.with(|s| s.borrow_mut().clear());
    }
}

#[test]
fn standard_colors_in_a_window_of_its_own_keeps_its_list() {
    // Its list was as tall as the window it stands in let it, and that window is only as tall as the dialog.
    let mut h = app(BOX);
    own_windows(&mut h);
    h.state_mut().open_standard_colors();
    let seen = sizes(&mut h, "Standard Colors", 16);
    let Some(first) = seen.first() else { panic!("no window of its own is called Standard Colors") };
    assert!(seen.iter().all(|s| (*s - *first).length() < 0.5), "it keeps its size: {seen:?}");
}

/// Settings' Assistant page with OpenRouter's long model list open: the window grows once at most to hold it, and rests. On a
/// desktop, where a window takes its new size a frame after it is asked to, it was asked to grow and to shrink back in turn
/// for as long as the list was open, a flicker (issue 869).
#[test]
fn settings_rests_while_openrouters_model_list_is_open() {
    for long in [4, 20, 44] {
        LATE.set(true);
        let mut h = app(BOX);
        h.set_size(vec2(1600.0, 1000.0));
        own_windows(&mut h);
        let a = &mut h.state_mut().assistant;
        a.env = |_| None;
        a.provider = bimcraft_assistant::Provider::OpenRouter;
        a.catalog = Some((0..350).map(|i| format!("{i}{}", "m".repeat(long))).collect());
        h.state_mut().settings_page = Some(crate::settings::Page::Assistant);
        // Frames are stepped, not run to rest: a window that flickers never rests.
        h.run_steps(8);
        let w = window("Settings");
        // The list's button ends the Model row, at the page's right edge: looked for down that edge, under the title, as the harness reads only the main
        // window's widgets.
        let open = || LISTS.with(|l| l.borrow().get(&w).copied()).unwrap_or(false);
        let right = window_rect(w).width();
        for (back, y) in (20..=60).step_by(8).flat_map(|back| (72..300).step_by(8).map(move |y| (back, y))) {
            let at = pos2(right - back as f32, y as f32);
            let button = |pressed| Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
            for e in [Event::PointerMoved(at), button(true), button(false)] {
                QUEUE.with(|q| q.borrow_mut().entry(w).or_default().push(e));
                h.step();
            }
            if open() {
                break;
            }
        }
        let mut sizes = vec![window_rect(w).size()];
        for _ in 0..20 {
            h.step();
            sizes.push(window_rect(w).size());
        }
        assert!(open(), "the model list is open");
        sizes.dedup();
        assert!(sizes.len() <= 2, "names of {long}: the window went through {sizes:?}");
    }
}

/// Type Properties' window on a system that shows a see-through window (`round_windows`), in the layout asked for: whether it
/// was asked to be see-through, and the corners its ground is painted with.
fn dialog_ground(compact: bool) -> (Option<bool>, egui::CornerRadius) {
    let mut h = app(BOX);
    h.state_mut().round_windows = true;
    h.state_mut().compact = compact;
    own_windows(&mut h);
    let dialog = ViewportId::from_hash_of(("dialog", egui::Id::unique("type-properties")));
    CAPTURE.with(|capture| capture.replace(Some((dialog, Vec::new()))));
    h.state_mut().selection = vec![first_wall(&h)];
    h.state_mut().edit_type();
    h.run();
    h.run();
    let (_, shapes) = CAPTURE.with(|capture| capture.take()).expect("capture Type Properties");
    let bounds = Rect::from_min_size(Pos2::ZERO, window_rect(dialog).size());
    let chrome = super::popup::corner_rects(&shapes, bounds);
    assert_eq!(chrome.len(), 1, "{chrome:?}");
    assert_eq!(chrome[0].rect, bounds);
    (SEE_THROUGH.with(|s| s.borrow().get(&dialog).copied().flatten()), chrome[0].corner_radius)
}

/// Where the system shows a see-through window (macOS, Wayland), a dialog's window is one in the Floating layout and its
/// ground is painted round, so the desktop shows at its corners.
#[test]
fn a_dialog_s_window_is_see_through_and_painted_round_in_the_floating_layout() {
    let (see_through, corners) = dialog_ground(false);
    assert_eq!(see_through, Some(true));
    assert_eq!(corners, egui::CornerRadius::same(crate::style::WINDOW_RADIUS));
}

/// In Compact the same window is opaque and square.
#[test]
fn a_dialog_s_window_is_opaque_and_square_in_the_compact_layout() {
    let (see_through, corners) = dialog_ground(true);
    assert_eq!(see_through, Some(false));
    assert_eq!(corners, egui::CornerRadius::ZERO);
}

/// Only macOS and a Wayland desktop show a see-through window drawn by the graphics card: Windows rounds a window itself, X11
/// may have no compositor, and the processor's renderer has no see-through pixels.
#[test]
fn only_macos_and_wayland_on_a_graphics_card_paint_their_windows_round() {
    use crate::own_window::{Desktop, paints_round};
    assert!(paints_round(Desktop::Mac, false));
    assert!(paints_round(Desktop::Wayland, false));
    assert!(!paints_round(Desktop::X11, false));
    assert!(!paints_round(Desktop::Windows, false));
    for desktop in [Desktop::Mac, Desktop::Wayland, Desktop::X11, Desktop::Windows] {
        assert!(!paints_round(desktop, true));
    }
}
