//! Windows of the app's own (`own_window.rs`: floating views, palettes and dialogs as windows on the desktop), driven as
//! eframe drives them: viewports aren't embedded, and each window's frame runs inside the main window's, with the input
//! sent to that window. The harness reads only the main window's widgets, so a window of its own is told what happens in it
//! by events at points in it.

use super::*;
use egui::{Context, Event, ImmediateViewport, RawInput, Rect, ViewportId, ViewportInfo};
use std::cell::RefCell;
use std::collections::HashMap;

thread_local! {
    /// Each window of the app's own shown so far: its title and where it stands on the desktop.
    static SHOWN: RefCell<HashMap<ViewportId, (String, Rect)>> = RefCell::new(HashMap::new());
    /// The events waiting for a window's next frame.
    static QUEUE: RefCell<HashMap<ViewportId, Vec<Event>>> = RefCell::new(HashMap::new());
}

/// Windows of the app's own open as they do on the desktop: each runs its frame inside the main window's, as eframe's
/// immediate viewports do, with the events sent to it ([`send`]).
fn own_windows(h: &mut Harness<BimApp>) {
    h.ctx.set_embed_viewports(false);
    Context::set_immediate_viewport_renderer(|ctx, viewport| {
        let ImmediateViewport { ids, builder, mut viewport_ui_cb } = viewport;
        let size = builder.inner_size.unwrap_or(vec2(400.0, 300.0));
        let rect = Rect::from_min_size(builder.position.unwrap_or(Pos2::ZERO), size);
        SHOWN.with(|s| s.borrow_mut().insert(ids.this, (builder.title.clone().unwrap_or_default(), rect)));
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
        let mut out = ctx.run_ui(input, |ui| viewport_ui_cb(ui));
        out.textures_delta.clear();
    });
    h.run();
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
    let notch =
        Event::MouseWheel { unit: MouseWheelUnit::Point, delta: vec2(0.0, 120.0), modifiers: Modifiers::NONE, phase: TouchPhase::Move };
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
    let w = crate::own_window::OwnWindow::viewport(egui::Id::new(("view-window", two)));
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
    });
    h.run();
    assert_eq!(h.state().sheet, two);
    assert!(scale(&h, two) > before * 1.05, "{} then {}", before, scale(&h, two));
}
