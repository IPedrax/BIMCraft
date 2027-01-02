//! The window's own title bar, where it draws one: Minimize, Maximize and Close in its corner, the app bar's empty space moving
//! the window, its edges resizing it, on the start page too, and Settings asking for the system's bar instead.

use egui::{Event, PointerButton, Pos2, ResizeDirection, ViewportCommand, ViewportId, pos2, vec2};

use super::*;

const ROOT: ViewportId = ViewportId::ROOT;
const WINDOW: egui::Rect = egui::Rect::from_min_max(pos2(0.0, 0.0), pos2(1280.0, 800.0));

/// The app as it opens on Windows and Linux: drawing its own title bar. Its root `Ui` is the whole window, as eframe's is (not
/// inset by the margin `app()` keeps, which would hide where the window's edges meet the bar's buttons). Its frames are short,
/// so two clicks are a double-click.
pub(super) fn own(script: &str) -> Harness<'static, BimApp> {
    let mut session = Session::new();
    session.script(script).unwrap();
    // The model a test starts on is what the window has open, not an unsaved change of the empty project before it.
    session.mark_saved();
    let show = |ui: &mut egui::Ui, app: &mut BimApp| {
        let screen = ui.ctx().content_rect();
        app.show(&mut ui.new_child(egui::UiBuilder::new().max_rect(screen)));
    };
    let mut h = Harness::builder()
        .with_accessibility_check(false)
        .allow_missing_glyphs()
        .with_size(WINDOW.size())
        .with_max_steps(32)
        .with_step_dt(0.05)
        .build_ui_state(show, BimApp::new(session));
    h.state_mut().own_title_bar = true;
    h.run();
    h
}

/// What the window asked of the system over a few frames.
fn asked(h: &mut Harness<BimApp>) -> Vec<ViewportCommand> {
    let mut all = Vec::new();
    for _ in 0..3 {
        h.step();
        all.extend(h.output().viewport_output.get(&ROOT).map(|v| v.commands.clone()).unwrap_or_default());
    }
    all
}

/// A press at `path[0]`, moved along `path`, let go: what the window asked meanwhile.
fn gesture(h: &mut Harness<BimApp>, path: &[Pos2]) -> Vec<ViewportCommand> {
    let button = |pos, pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Default::default() };
    let mut all = Vec::new();
    let mut frame = |h: &mut Harness<BimApp>, e: Event| {
        h.input_mut().events.push(e);
        h.step();
        all.extend(h.output().viewport_output.get(&ROOT).map(|v| v.commands.clone()).unwrap_or_default());
    };
    frame(h, Event::PointerMoved(path[0]));
    frame(h, button(path[0], true));
    for p in &path[1..] {
        frame(h, Event::PointerMoved(*p));
    }
    frame(h, button(*path.last().unwrap(), false));
    all
}

fn maximized(h: &mut Harness<BimApp>, on: bool) {
    h.input_mut().viewports.entry(ROOT).or_default().maximized = Some(on);
    h.run();
}

fn caption(h: &Harness<BimApp>, label: &str) -> egui::Rect {
    h.get_by_role_and_label(Role::Button, label).rect()
}

#[test]
fn without_its_own_title_bar_the_window_has_no_caption_buttons() {
    let h = app(BOX);
    assert!(h.query_by_label("Minimize").is_none() && h.query_by_label("Maximize").is_none());
}

#[test]
fn minimize_maximize_and_close_sit_in_the_windows_corner_and_ask_the_system() {
    let mut h = own(BOX);
    let (min, max, close) = (caption(&h, "Minimize"), caption(&h, "Maximize"), caption(&h, "Close"));
    assert_eq!((close.right(), close.top()), (1280.0, 0.0), "Close is in the corner, so a maximized window's corner hits it");
    assert_eq!((min.right(), max.right()), (max.left(), close.left()), "side by side");
    assert!([min, max, close].iter().all(|r| r.width() == crate::titlebar::BUTTON_WIDTH));
    h.get_by_label("Minimize").click();
    assert!(asked(&mut h).contains(&ViewportCommand::Minimized(true)));
    h.get_by_label("Maximize").click();
    assert!(asked(&mut h).contains(&ViewportCommand::Maximized(true)));
    // Maximized, the middle one restores.
    maximized(&mut h, true);
    assert!(h.query_by_label("Maximize").is_none());
    h.get_by_label("Restore Down").click();
    assert!(asked(&mut h).contains(&ViewportCommand::Maximized(false)));
    // Close asks as the system's own Close does, so unsaved work is still asked about.
    h.get_by_label("Close").click();
    assert!(asked(&mut h).contains(&ViewportCommand::Close));
}

#[test]
fn the_app_bars_empty_space_moves_the_window_and_a_double_click_maximizes_it() {
    let mut h = own(BOX);
    let close = caption(&h, "Close");
    // Between the project's name, in the middle, and the Palettes button by the caption buttons.
    let palettes = h.get_by_label("Palettes").rect();
    let empty = pos2(palettes.left() - 40.0, close.center().y);
    let moved = gesture(&mut h, &[empty, empty + vec2(12.0, 4.0), empty + vec2(30.0, 8.0)]);
    assert_eq!(moved.iter().filter(|c| matches!(c, ViewportCommand::StartDrag)).count(), 1, "{moved:?}");
    let mut twice = gesture(&mut h, &[empty]);
    twice.extend(gesture(&mut h, &[empty]));
    assert!(twice.contains(&ViewportCommand::Maximized(true)), "{twice:?}");
    // The bar's buttons keep their presses: dragging from Undo, or from Palettes, doesn't move the window.
    for button in [h.get_by_label("Undo").rect().center(), palettes.center()] {
        let from = gesture(&mut h, &[button, button + vec2(12.0, 4.0), button + vec2(30.0, 8.0)]);
        assert!(!from.iter().any(|c| matches!(c, ViewportCommand::StartDrag)), "{button:?}: {from:?}");
    }
}

#[test]
fn the_windows_edges_and_corners_resize_it_unless_it_is_maximized() {
    use ResizeDirection::*;
    let mut h = own(BOX);
    for (p, dir) in [
        (pos2(1.0, 400.0), West),
        (pos2(1278.0, 400.0), East),
        (pos2(640.0, 1.0), North),
        (pos2(640.0, 798.0), South),
        (pos2(2.0, 2.0), NorthWest),
        (pos2(3.0, 797.0), SouthWest),
        (pos2(1278.0, 798.0), SouthEast),
        // The top edge runs up to the caption buttons and the right edge starts under them.
        (pos2(1140.0, 1.0), North),
        (pos2(1278.0, 40.0), East),
    ] {
        let now = gesture(&mut h, &[p, p + vec2(6.0, 6.0)]);
        assert!(now.contains(&ViewportCommand::BeginResize(dir)), "{dir:?} at {p:?}: {now:?}");
    }
    // Away from the edges, nothing.
    let inside = gesture(&mut h, &[pos2(640.0, 400.0), pos2(650.0, 410.0)]);
    assert!(!inside.iter().any(|c| matches!(c, ViewportCommand::BeginResize(_))), "{inside:?}");
    maximized(&mut h, true);
    let now = gesture(&mut h, &[pos2(1.0, 400.0), pos2(8.0, 400.0)]);
    assert!(!now.iter().any(|c| matches!(c, ViewportCommand::BeginResize(_))), "a maximized window has no edges: {now:?}");
}

#[test]
fn the_button_is_not_held_once_the_system_has_the_pointer_to_move_or_resize_the_window() {
    let held = |h: &Harness<BimApp>| h.ctx.input(|i| i.pointer.any_down());
    // A frame of the app's: its input passes the hook first, which the harness leaves out.
    let frame = |h: &mut Harness<BimApp>, events: Vec<Event>| {
        let ctx = h.ctx.clone();
        let mut raw = egui::RawInput { events, ..Default::default() };
        h.state_mut().input_hook(&ctx, &mut raw);
        h.input_mut().events.extend(raw.events);
        h.step();
    };
    let press = |pos| {
        vec![
            Event::PointerMoved(pos),
            Event::PointerButton { pos, button: PointerButton::Primary, pressed: true, modifiers: Default::default() },
        ]
    };
    let mut h = own(BOX);
    let empty = pos2(h.get_by_label("Palettes").rect().left() - 40.0, caption(&h, "Close").center().y);
    for from in [empty, pos2(1.0, 400.0)] {
        let was = h.state().session.history().len();
        frame(&mut h, press(from));
        assert!(held(&h), "{from:?}");
        frame(&mut h, vec![Event::PointerMoved(from + vec2(30.0, 8.0))]);
        // The system has the pointer now: it leaves the window, and on Wayland its release is never told.
        frame(&mut h, vec![Event::PointerGone]);
        frame(&mut h, vec![]);
        assert!(!held(&h), "{from:?}: the window moved or resized, and the button counts as held");
        // Where the system does tell it, nothing comes of it.
        frame(
            &mut h,
            vec![Event::PointerButton { pos: from, button: PointerButton::Primary, pressed: false, modifiers: Default::default() }],
        );
        assert!(!held(&h) && h.state().session.history().len() == was);
    }
    // A drag of the window's own stays held, the pointer out of it or not.
    frame(&mut h, press(pos2(640.0, 400.0)));
    for _ in 0..3 {
        frame(&mut h, vec![Event::PointerMoved(pos2(700.0, 430.0))]);
    }
    frame(&mut h, vec![Event::PointerGone]);
    assert!(held(&h));
}

/// What a press at `at` and its release did: the viewport commands, and whether the window would resize.
fn press_at(h: &mut Harness<BimApp>, at: Pos2) -> (Vec<ViewportCommand>, bool) {
    let all = gesture(h, &[at]);
    let resized = all.iter().any(|c| matches!(c, ViewportCommand::BeginResize(_)));
    (all, resized)
}

#[test]
fn the_caption_buttons_keep_every_press_on_them_the_edge_and_the_corner_too() {
    let mut h = own(BOX);
    for (label, asks) in
        [("Minimize", ViewportCommand::Minimized(true)), ("Maximize", ViewportCommand::Maximized(true)), ("Close", ViewportCommand::Close)]
    {
        let r = caption(&h, label);
        // The top row (the window's edge), the corner nearest the window's, and the middle.
        for at in [r.center_top() + vec2(0.0, 0.5), r.right_top() + vec2(-0.5, 0.5), r.center()] {
            let (all, resized) = press_at(&mut h, at);
            assert!(!resized && all.contains(&asks), "{label} at {at:?}: {all:?}");
        }
    }
}

#[test]
fn the_app_bars_buttons_keep_a_press_on_their_top_row_in_both_layouts() {
    // The app bar keeps 5 above its buttons, and the window's edge zone is thinner.
    for compact in [false, true] {
        let mut h = own(BOX);
        h.state_mut().compact = compact;
        h.run();
        let settings = h.get_by_role_and_label(Role::Button, "Settings").rect();
        let (all, resized) = press_at(&mut h, settings.center_top() + vec2(0.0, 0.5));
        assert!(!resized && h.state().settings_page.is_some(), "compact={compact}: {all:?}");
    }
}

#[test]
fn no_scrollbar_reaches_the_zones_that_resize_the_window_even_docked_flush_to_its_right_edge() {
    use egui_kittest::kittest::NodeT;
    for compact in [false, true] {
        let mut h = own(BOX);
        h.state_mut().compact = compact;
        h.state_mut().docking.put(crate::dock::Palette::Properties, crate::dock::Target::Side(crate::dock::Side::Right));
        h.run();
        let captions = Some(h.get_by_label("Close").rect().union(h.get_by_label("Minimize").rect()));
        let zones = crate::titlebar::zones(WINDOW, crate::titlebar::EDGE, captions);
        let bars: Vec<egui::Rect> =
            h.root().children_recursive().filter(|n| n.accesskit_node().role() == Role::ScrollBar).map(|n| n.rect()).collect();
        assert!(!bars.is_empty(), "a palette that overflows has a scrollbar (compact={compact})");
        for bar in bars {
            assert!(zones.iter().all(|(z, ..)| !z.intersect(bar).is_positive()), "{bar:?} lies in a resize zone (compact={compact})");
        }
    }
}

#[test]
fn the_start_page_has_the_title_bar_too() {
    let mut h = own("");
    h.state_mut().show_start_page();
    h.run();
    assert!(h.state().home.shown);
    let close = caption(&h, "Close");
    assert_eq!((close.right(), close.top()), (1280.0, 0.0));
    h.get_by_label("Close").click();
    assert!(asked(&mut h).contains(&ViewportCommand::Close));
    let p = pos2(1279.0, 400.0);
    assert!(gesture(&mut h, &[p, p + vec2(6.0, 0.0)]).contains(&ViewportCommand::BeginResize(ResizeDirection::East)));
    let empty = pos2(640.0, close.center().y);
    let moved = gesture(&mut h, &[empty, empty + vec2(12.0, 4.0), empty + vec2(30.0, 8.0)]);
    assert!(moved.contains(&ViewportCommand::StartDrag), "{moved:?}");
}

#[test]
fn settings_can_ask_for_the_systems_title_bar_and_keep_it() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("settings.json");
    let mut h = own(BOX);
    h.state_mut().use_settings(file.clone());
    assert!(!crate::settings::system_title_bar_in(&file), "nothing kept yet: the window's own bar");
    press(&mut h, "Settings");
    // Below the page's fold, so it is pressed as a screen reader does.
    h.get_by_role_and_label(Role::CheckBox, "Use the system's title bar").click_accesskit();
    let now = asked(&mut h);
    assert!(now.contains(&ViewportCommand::Decorations(true)), "the system's bar comes back at once: {now:?}");
    press(&mut h, "Close");
    assert!(h.query_by_label("Minimize").is_none(), "and the window's own caption buttons go");
    assert!(crate::settings::system_title_bar_in(&file), "kept for the next start");
    // Off again: the window's own.
    press(&mut h, "Settings");
    h.get_by_role_and_label(Role::CheckBox, "Use the system's title bar").click_accesskit();
    assert!(asked(&mut h).contains(&ViewportCommand::Decorations(false)));
    assert!(!crate::settings::system_title_bar_in(&file));
    // A file that says something else keeps the window's own.
    std::fs::write(&file, r#"{"system_title_bar": "yes"}"#).unwrap();
    assert!(!crate::settings::system_title_bar_in(&file));
}

/// A keyboard user tabs through what has a name: the bar's ground and the window's edges are for the pointer (the caption buttons are
/// the keyboard's), so they're no stops. The panels' resize handles are egui's, thin strips with no name.
#[test]
fn the_bars_ground_and_the_windows_edges_are_no_unnamed_tab_stops() {
    use egui::accesskit::Action;
    use egui_kittest::kittest::NodeT;
    let h = own(BOX);
    for n in h.root().children_recursive() {
        let ak = n.accesskit_node();
        if ak.data().supports_action(Action::Focus) && ak.label().is_none() && ak.value().is_none() {
            let r = n.rect();
            assert!(r.width().min(r.height()) <= 6.0, "an unnamed stop that is no thin handle: {:?} {r:?}", ak.role());
        }
    }
}

/// A context with its fonts begun, for measuring a title as the bar does.
fn measuring() -> egui::Context {
    let ctx = egui::Context::default();
    ctx.begin_pass(egui::RawInput::default());
    ctx
}

#[test]
fn the_windows_title_names_the_file_before_the_project() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = own(BOX);
    h.state_mut().session.path = Some(dir.path().join("Sample House.bimcraft"));
    let title = "Sample House · Project · Floor Plan: Level 1 · BIMCraft";
    assert_eq!(h.state().window_title("Floor Plan: Level 1"), title);
    assert!(asked(&mut h).contains(&ViewportCommand::Title(title.to_owned())), "the system's bar hears it");
}

#[test]
fn a_project_never_saved_keeps_the_title_it_had() {
    let h = own(BOX);
    assert_eq!(h.state().window_title("Floor Plan: Level 1"), "Project · Floor Plan: Level 1 · BIMCraft");
    assert_eq!(h.state().bar_title("Floor Plan: Level 1", 2000.0, &measuring()), "Project · Floor Plan: Level 1");
}

#[test]
fn the_windows_own_title_bar_names_the_file_too() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = own(BOX);
    h.state_mut().session.path = Some(dir.path().join("Sample House.bimcraft"));
    let title = h.state().bar_title("Floor Plan: Level 1", 2000.0, &measuring());
    assert_eq!(title, "Sample House · Project · Floor Plan: Level 1");
    assert_eq!(title.split(" · ").count(), 3, "the file, the project and the view");
    assert!(!title.contains(".bimcraft"), "the file's extension stays out of the bar");
}

#[test]
fn the_unsaved_star_stays_on_the_project_name() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = own(BOX);
    h.state_mut().session.path = Some(dir.path().join("Sample House.bimcraft"));
    let _ = h.state_mut().run("wall", json!({"points": [[0, 0], [1000, 0]]}));
    assert_eq!(h.state().window_title("Floor Plan: Level 1"), "Sample House · Project* · Floor Plan: Level 1 · BIMCraft");
    assert_eq!(h.state().bar_title("Floor Plan: Level 1", 2000.0, &measuring()), "Sample House · Project · Floor Plan: Level 1");
}

#[test]
fn a_long_file_name_gives_way_to_the_project_and_the_view() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = own(BOX);
    let stem = "a".repeat(120);
    h.state_mut().session.path = Some(dir.path().join(format!("{stem}.bimcraft")));
    let ctx = measuring();
    assert_eq!(h.state().bar_title("Floor Plan: Level 1", 200.0, &ctx), "Project · Floor Plan: Level 1");
    assert!(h.state().bar_title("Floor Plan: Level 1", 2000.0, &ctx).starts_with(&format!("{stem} · ")));
    assert!(h.state().window_title("Floor Plan: Level 1").starts_with(&format!("{stem} · ")));
}

#[test]
fn save_as_renames_the_file_in_the_title_at_once() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = own(BOX);
    h.state_mut().session.path = Some(dir.path().join("First.bimcraft"));
    assert!(h.state().window_title("Floor Plan: Level 1").starts_with("First · "));
    h.state_mut().session.path = Some(dir.path().join("Second.bimcraft"));
    let title = "Second · Project · Floor Plan: Level 1 · BIMCraft";
    assert_eq!(h.state().window_title("Floor Plan: Level 1"), title);
    assert!(asked(&mut h).contains(&ViewportCommand::Title(title.to_owned())));
}

#[test]
fn a_family_document_keeps_its_own_title_and_never_the_projects_file() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = own(BOX);
    h.state_mut().session.path = Some(dir.path().join("Sample House.bimcraft"));
    h.state_mut().edit_family("Table");
    let family = h.state().family_title().expect("the family document has the window");
    assert!(!family.contains("Sample House"), "the project's file is no part of a family's title");
    assert!(asked(&mut h).contains(&ViewportCommand::Title(format!("{family} · BIMCraft"))));
}
