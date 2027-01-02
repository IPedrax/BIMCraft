//! The app driven the way a user drives it: clicks on the plan at model points, the ribbon and
//! the browser by their labels, keys. Each test then reads the model the session ended up with,
//! or what the window shows.

use crate::DimMode;
use bimcraft_core::element_json;
use bimcraft_core::engine::Session;
use bimcraft_core::geom::P2;
use bimcraft_core::model::{DimKind, Element, Guid, Id};
use bimcraft_core::pen::Pen;
use bimcraft_core::sample::SAMPLE;
use egui::accesskit::Role;
use egui::{Event, Key, Modifiers, MouseWheelUnit, PointerButton, Pos2, TouchPhase, pos2, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::{Value, json};
use std::sync::Arc;

mod parameter_precision;

use crate::context::Action;
use crate::{BimApp, Sheet, Tab, Tool};

mod cut_geometry;
mod join_geometry;
mod level_heads;
mod rehost;

const BOX: &str = r#"wall {"points": [[0,0],[8000,0],[8000,6000],[0,6000]], "closed": true}"#;

/// A script line that loads the tests' title block family, `Test Title Block` (types A3, A1 and A4 Portrait, a border, a
/// title box and labels of the sheet's and the project's built-in parameters), the core's tests' too.
fn title_block_family() -> String {
    let f: Value = serde_json::from_str(include_str!("../../core/tests/fixtures/title_block.json")).unwrap();
    format!("family {f}")
}

fn app(script: &str) -> Harness<'static, BimApp> {
    app_at(script, 0.25)
}

/// The app with frames `step` seconds apart. Each queued event runs a frame, so a double click
/// (two clicks within 300 ms) needs short ones.
fn app_at(script: &str, step: f32) -> Harness<'static, BimApp> {
    harness(script, step, crate::style::Profile::Rev)
}

/// The project's library as the Materials window shows it: with the changes that wait for its OK, while it is open.
fn library<'a>(h: &'a Harness<BimApp>) -> &'a bimcraft_core::model::Model {
    let app = h.state();
    app.materials_dialog.as_ref().and_then(|d| d.shown()).unwrap_or(&app.session.model)
}

/// `app` in a window wide enough for a selected wall's Modify tab: at 1280 its panels fold into lists (Clipboard, Modify, View...),
/// so the tests that press Rotate, Delete and the like on a selection use this one.
fn wide(script: &str) -> Harness<'static, BimApp> {
    let mut h = app(script);
    h.set_size(vec2(1600.0, 800.0));
    h.run();
    h
}

/// The app on a script in BIMCraft's own profile: no ribbon, the Tools palette down the left, the Inspector and the Navigator down
/// the right. `app` is Rev's, with Revit's palette layout: the tests of what the tools do were written round the ribbon.
fn bimcraft(script: &str) -> Harness<'static, BimApp> {
    harness(script, 0.25, crate::style::Profile::BimCraft)
}

/// The outer rect of a dock side, put down while the dock draws it (`dock.rs`).
fn panel_rect(h: &Harness<BimApp>, side: &str) -> egui::Rect {
    h.ctx
        .data(|d| d.get_temp::<egui::Rect>(egui::Id::unique(("dock-side-rect", side))))
        .unwrap_or_else(|| panic!("the {side} dock is shown"))
}

fn harness(script: &str, step: f32, profile: crate::style::Profile) -> Harness<'static, BimApp> {
    harness_in(script, step, profile, [1280.0, 800.0])
}

/// Rev's window for the tests that press a tool the ribbon folds away at 1280: the DTG metrics (8-pixel steps, 14-point text) make its
/// buttons wider, so a panel of the Manage tab or a long browser list needs more room than it did.
fn app_wide(script: &str) -> Harness<'static, BimApp> {
    harness_in(script, 0.25, crate::style::Profile::Rev, [1520.0, 960.0])
}

/// `app` in a taller window, for the dialogs whose forms the Studio frame (a taller title bar and footer, 32 high fields) makes
/// longer than 800: a row added at the bottom would be under the fold, and so out of reach.
fn app_tall(script: &str) -> Harness<'static, BimApp> {
    harness_in(script, 0.25, crate::style::Profile::Rev, [1280.0, 1100.0])
}

/// `app_wide`, taller for the same reason.
fn app_wide_tall(script: &str) -> Harness<'static, BimApp> {
    harness_in(script, 0.25, crate::style::Profile::Rev, [1520.0, 1300.0])
}

fn harness_in(script: &str, step: f32, profile: crate::style::Profile, size: [f32; 2]) -> Harness<'static, BimApp> {
    bimcraft_core::sheet::kept::HELD.store(true, std::sync::atomic::Ordering::Relaxed);
    let mut s = Session::new();
    s.script(script).unwrap();
    // The model a test starts on is what the window has open, not an unsaved change of the empty project before it.
    s.mark_saved();
    let mut app = BimApp::new(s);
    if profile == crate::style::Profile::Rev {
        (app.profile, app.docking) = (profile, crate::dock::Docking::revit());
    }
    // egui 0.38 checks that every input widget has an accessible name and that every drawn character has a glyph. The
    // window's labels and its ↑/🔍/⌘ symbols are a separate accessibility and typography pass (SPEC-072, section 12);
    // until then both checks would fail tests for the interface's state, not for a change here.
    let mut h = Harness::builder()
        .with_accessibility_check(false)
        .allow_missing_glyphs()
        .with_size(size)
        .with_max_steps(32)
        .with_step_dt(step)
        .build_ui_state(|ui, app: &mut BimApp| app.show(ui), app);
    h.run();
    h
}

/// A tool of the Modify Wall panel: from its list where a narrow ribbon has handed it over.
fn wall_tool(h: &mut Harness<BimApp>, label: &str) {
    if h.query_by_label(label).is_none() {
        press(h, "Modify Wall ▾");
    }
    press(h, label);
}

fn press_in_panel(h: &mut Harness<BimApp>, panel: &str, label: &str) {
    // A narrow ribbon folds a panel under its name.
    if h.query_by_label(label).is_none() {
        press(h, &format!("{panel} ▾"));
    }
    press(h, label);
}

fn press(h: &mut Harness<BimApp>, label: &str) {
    click_named(h, label, false);
}

/// A click sent to the widget's accessibility node, which opens a menu where a pointer's press and release in
/// separate frames did not.
fn press_accesskit(h: &mut Harness<BimApp>, label: &str) {
    click_named(h, label, true);
}

fn click_named(h: &mut Harness<BimApp>, label: &str, accesskit: bool) {
    // In a window just resized, a label is where it stood before until the next frame lays it out again.
    if h.input().screen_rect.is_some_and(|r| r != h.ctx.content_rect()) {
        h.run();
    }
    // A dialog is as tall as its window lets it be, so a control may lie below its form's edge: scrolled to, as a user would.
    named_node(h, label).scroll_to_me();
    h.run();
    let pos = {
        let node = named_node(h, label);
        if accesskit {
            node.click_accesskit();
        }
        node.rect().center()
    };
    if accesskit {
        h.run();
        return;
    }
    // A press and a release a frame apart, as a hand does: a menu that opens on the press would close on the same
    // frame's release.
    h.hover_at(pos);
    h.run();
    h.event(egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE });
    // One frame to the press, without `run`'s settling: each extra frame moves egui's simulated time on by a step
    // (0.25 s), and a press held past `max_click_duration` (0.8 s, three extra frames) is no click but a long press, so a
    // repaint asked of a worker thread just then would lose the click.
    h.step();
    h.event(egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE });
    h.run();
}

/// The node a label names: a view tab before a browser entry of the same name, then the last thing a click can act on,
/// else the last node of that name (a list row may carry a role of its own).
fn named_node<'a>(h: &'a Harness<BimApp>, label: &'a str) -> egui_kittest::Node<'a> {
    let clickable = |role: Role| {
        egui::accessibility::is_input(role)
            || matches!(
                role,
                Role::Tab
                    | Role::MenuItem
                    | Role::MenuItemCheckBox
                    | Role::MenuItemRadio
                    | Role::ListBoxOption
                    | Role::MenuListOption
                    | Role::TreeItem
            )
    };
    let nodes: Vec<_> = h.get_all_by_label(label).collect();
    let hidden = |n: &egui_kittest::Node<'_>| n.accesskit_node().is_hidden();
    let tabs: Vec<egui::Rect> = h.state().tab_rects.iter().map(|(_, r)| *r).collect();
    // An open menu's or dialog's copy of a name before the ribbon's or the quick access bar's: File > Open is not the
    // bar's Open. Their layer is above the window's; a tooltip's is not taken, its words may name a widget.
    let on_top =
        |n: &egui_kittest::Node<'_>| !hidden(n) && h.ctx.layer_id_at(n.rect().center()).is_some_and(|l| l.order == egui::Order::Foreground);
    nodes
        .iter()
        .rev()
        .find(|n| on_top(n))
        .or_else(|| nodes.iter().find(|n| tabs.iter().any(|t| t.contains(n.rect().center()))))
        .or_else(|| nodes.iter().rev().find(|n| !hidden(n) && clickable(n.accesskit_node().role())))
        .or_else(|| nodes.iter().rev().find(|n| clickable(n.accesskit_node().role())))
        .or_else(|| nodes.iter().rev().find(|n| !hidden(n)))
        .or_else(|| nodes.last())
        .copied()
        .unwrap_or_else(|| panic!("no `{label}`"))
}

/// Rests the pointer on `label`, as a hand does: egui 0.38 opens a submenu on hover, where a click on its button may
/// toggle it shut in the frame after it opened.
fn hover_named(h: &mut Harness<BimApp>, label: &str) {
    let pos = named_node(h, label).rect().center();
    h.hover_at(pos);
    h.run();
    // The submenu opens at the end of the hover's frame; another paints it, and its items into the tree.
    h.run();
}

/// The Terrain Analysis box, opened from the tab on screen unless it is open already: what colours the ground and shows
/// the rain water in the view is in it, and stays open while its switches are flipped.
fn terrain(h: &mut Harness<BimApp>) {
    if !h.state().terrain_analysis_open() {
        press(h, "Terrain Analysis");
    }
}

/// File > `menu` > `item`, as Revit's New and Open each have a project and a family; `item` as it reads out, its shortcut too.
fn file_menu(h: &mut Harness<BimApp>, menu: &str, item: &str) {
    // egui 0.38 paints the submenu's arrow; its accessible label is the name alone. An accessibility click opens
    // the bar's menu, where a pointer click in a harness does not; its submenu opens under the pointer.
    press_accesskit(h, "File");
    hover_named(h, menu);
    press(h, item);
}

/// File > New > Family…'s category `name`, then OK: the row in the dialog, under its "Category:", not a ribbon button of the name.
fn new_family_of(h: &mut Harness<BimApp>, name: &str) {
    file_menu(h, "New", "Family…");
    let heading = h.get_by_label("Category:").rect();
    // The list is longer than a small window: scrolled to the row, as a person does, then the row where it stands.
    // Under the heading and in line with it: the window behind the dialog has labels of the same words.
    let below = |n: &egui_kittest::Node<'_>| n.rect().top() > heading.top() && (n.rect().left() - heading.left()).abs() < 20.0;
    let row = h.get_all_by_label(name).filter(below).min_by(|a, b| a.rect().top().total_cmp(&b.rect().top()));
    let row = row.expect("the category is listed");
    row.scroll_to_me();
    let id = row.accesskit_node().id();
    h.run_steps(8);
    let row = h.get_all_by_label(name).find(|n| n.accesskit_node().id() == id).map(|n| n.rect());
    click_at(h, row.expect("the category is still listed").center());
    press_near(h, "OK", "Category:");
}

/// Ctrl+N (Cmd+N) as the File menu reads it out: what the window's context makes of the shortcut, which a test's context
/// spells the same on every system.
fn cmd_n(h: &Harness<BimApp>) -> String {
    h.ctx.format_shortcut(&egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, egui::Key::N))
}

/// File > New > Project, then Empty Project in the popup that asks what to start from.
fn new_project(h: &mut Harness<BimApp>) {
    let n = cmd_n(h);
    file_menu(h, "New", &format!("Project {n}"));
    empty_project(h);
}

/// Empty Project, in the New Project popup, in the interface's language.
fn empty_project(h: &mut Harness<BimApp>) {
    press(h, crate::lang::t("Empty Project"));
}

/// One of Manage > Annotation Settings' dialogs (Line Weights, Line Styles, Line Patterns, Fill Patterns), from its list.
fn annotation(h: &mut Harness<BimApp>, item: &str) {
    if h.query_by_label("Annotation Settings").is_none() {
        press(h, "Manage");
    }
    press(h, "Annotation Settings");
    press(h, item);
}

/// A tool from the Architecture tab: a tool's contextual tab takes the ribbon, as in Revit. With a contextual tab the tabs are
/// wider than the window and scrolled to it, so the Architecture tab is scrolled back into view first, as a user would.
fn tool(h: &mut Harness<BimApp>, label: &str) {
    h.get_by_label("Architecture").scroll_to_me();
    h.run();
    press(h, "Architecture");
    // A kind the ribbon keeps under another's drop-down (Roof by Extrusion under Roof) is in its panel's list.
    if h.query_by_label(label).is_none() {
        press(h, "Build ▾");
    }
    press(h, label);
}

/// The text field named `label`, not the label's own node, which can carry the same words.
fn text_field<'a>(h: &'a Harness<BimApp>, label: &'a str) -> egui_kittest::Node<'a> {
    h.get_all_by_label(label)
        .find(|n| matches!(n.accesskit_node().role(), Role::TextInput | Role::MultilineTextInput | Role::PasswordInput | Role::SpinButton))
        .unwrap_or_else(|| panic!("no text field `{label}`"))
}

/// Replace a text field's contents, as a user selecting all and typing does.
fn type_into(h: &mut Harness<BimApp>, label: &str, text: &str) {
    text_field(h, label).scroll_to_me();
    h.run();
    text_field(h, label).focus();
    h.run();
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    text_field(h, label).type_text(text);
    h.run();
}

/// Of the widgets named `name`, a view tab, else the one highest up: a view tab over the browser's entry and over what a view
/// under the tabs draws, a ribbon tab over the tool of the same name.
fn topmost(h: &mut Harness<BimApp>, name: &str) {
    let tabs: Vec<egui::Rect> = h.state().tab_rects.iter().map(|(_, r)| *r).collect();
    let tab = h.get_all_by_label(name).map(|n| n.rect()).find(|r| tabs.iter().any(|t| t.contains(r.center())));
    if browser_row_in(h, name).is_some() {
        // A browser row picks a view on a click and opens it on a double click.
        browse(h, name);
    } else if let Some(tab) = tab {
        click_at(h, tab.center());
    } else {
        let pos = h.get_all_by_label(name).min_by(|a, b| a.rect().top().total_cmp(&b.rect().top())).map(|n| n.rect().center()).unwrap();
        click_at(h, pos);
    }
}

/// A tool from its panel's list (the panel's name, `Build ▾`), which has it whether the panel is folded to fit the window or not:
/// the first row of that name under the list's button, not the ribbon's own nor one further down the window.
fn from_list(h: &mut Harness<BimApp>, panel: &str, tool: &str) {
    let name = format!("{panel} ▾");
    press(h, &name);
    let under = h.get_by_label(&name).rect().bottom();
    let row = h
        .get_all_by_label(tool)
        .map(|n| n.rect())
        .filter(|r| r.top() >= under)
        .min_by(|a, b| a.top().total_cmp(&b.top()))
        .map(|r| r.center());
    click_at(h, row.unwrap());
}

/// The ribbon's tab scrolled to its right end with the wheel, for a tab wider than the window.
fn scroll_ribbon_right(h: &mut Harness<BimApp>) {
    h.hover_at(pos2(400.0, 110.0));
    h.event(Event::MouseWheel {
        unit: MouseWheelUnit::Point,
        delta: vec2(-3000.0, 0.0),
        phase: TouchPhase::Move,
        modifiers: Modifiers::NONE,
        source: egui::MouseWheelSource::Unknown,
    });
    h.run();
}

/// A button named `name` beside the widget `beside`, when another window has one by that name too: the nearest.
fn press_near(h: &mut Harness<BimApp>, name: &str, beside: &str) {
    let from = h.get_by_label(beside).rect().center();
    let pos = h.get_all_by_label(name).map(|n| n.rect().center()).min_by(|a, b| a.distance(from).total_cmp(&b.distance(from)));
    click_at(h, pos.unwrap());
}

/// A view in the Project Browser, opened by a double click: it may lie below the browser's fold.
fn browse(h: &mut Harness<BimApp>, label: &str) {
    h.run_steps(15); // Age earlier clicks before the scroll moves the row.
    browser_row_node(h, label).scroll_to_me();
    h.run();
    double_click_at(h, browser_row(h, label));
}

/// The Project Browser's row named `label`, if there is one: not a view tab, nor a label elsewhere.
fn browser_row_in<'a>(h: &'a Harness<BimApp>, label: &'a str) -> Option<egui_kittest::Node<'a>> {
    use egui_kittest::kittest::NodeT;
    // A family document has no Project Browser of its own.
    let find = h.query_by_label("Search the Project Browser")?.rect();
    let rect = h.state().browser_rect;
    let tabs: Vec<egui::Rect> = h.state().tab_rects.iter().map(|(_, r)| *r).collect();
    h.get_all_by_label(label)
        .filter(|n| {
            let at = n.rect().center();
            // The browser is the left column; `browser_rect` can be the other copy of a palette drawn twice.
            (rect.contains(at) || at.x < 300.0)
                && at.y > find.bottom()
                && n.accesskit_node().role() == Role::Button
                && !tabs.iter().any(|tab| tab.contains(at))
        })
        .min_by(|a, b| a.rect().top().total_cmp(&b.rect().top()))
}

/// The Project Browser's entry named `label`, the topmost of them, not its view tab; the topmost label when the browser
/// has no such row (a tab or a ribbon button).
fn browser_row_node<'a>(h: &'a Harness<BimApp>, label: &'a str) -> egui_kittest::Node<'a> {
    browser_row_in(h, label).unwrap_or_else(|| h.get_all_by_label(label).min_by(|a, b| a.rect().top().total_cmp(&b.rect().top())).unwrap())
}

/// The point of the Project Browser's row named `label`; not its view tab.
fn browser_row(h: &Harness<BimApp>, label: &str) -> Pos2 {
    browser_row_node(h, label).rect().center()
}

/// Clicks the Project Browser's row named `label`: it is picked; a view opens on a double click.
fn pick_browser_row(h: &mut Harness<BimApp>, label: &str) {
    browser_row_node(h, label).click_accesskit();
    h.run();
}

/// A view's entry in the Project Browser while its tab is open too: the lower of the two, opened by a double click.
fn browse_entry(h: &mut Harness<BimApp>, label: &str) {
    use egui_kittest::kittest::NodeT;
    h.run_steps(15);
    let entry = h.get_all_by_label(label).max_by(|a, b| a.rect().top().total_cmp(&b.rect().top())).map(|n| n.accesskit_node().id());
    h.get_by(|n| Some(n.id()) == entry).scroll_to_me();
    h.run();
    let pos = h.get_by(|n| Some(n.id()) == entry).rect().center();
    double_click_at(h, pos);
}

/// A primary click on the plan at a model point.
fn click(h: &mut Harness<BimApp>, p: P2) {
    click_with(h, p, Modifiers::NONE);
}

/// A click holding modifier keys (Ctrl adds to the selection, Shift takes away).
fn click_with(h: &mut Harness<BimApp>, p: P2, modifiers: Modifiers) {
    let pos = h.state().screen(p);
    h.hover_at(pos);
    h.run();
    for pressed in [true, false] {
        h.event(Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers });
    }
    h.run();
}

/// A primary click at a point on screen.
fn click_at(h: &mut Harness<BimApp>, pos: Pos2) {
    h.hover_at(pos);
    h.run();
    for pressed in [true, false] {
        h.event(Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE });
    }
    h.run();
}

/// The status box's message laid out as its popup draws it, with its link spans.
fn status_layout(h: &Harness<BimApp>, status: &crate::Status) -> (std::sync::Arc<egui::Galley>, Vec<crate::status::LinkSpan>) {
    let spans = crate::status::link_spans(&status.text, &status.folders);
    let style = h.ctx.style_of(h.ctx.theme());
    let font = egui::TextStyle::Body.resolve(&style);
    let job = crate::status::layout_job(&status.text, &spans, font, style.visuals.text_color(), crate::style::pal().accent_ink, 380.0);
    let galley = h.ctx.fonts_mut(|fonts| fonts.layout_job(job));
    (galley, spans)
}

/// A screen point in the middle of the glyph at byte `byte` of the status box's message.
fn status_glyph_pos(h: &Harness<BimApp>, byte: usize) -> Pos2 {
    let status = h.state().status.clone();
    let (galley, _) = status_layout(h, &status);
    let rect = h.get_by_label(&status.text).rect();
    assert!(
        (galley.size().x - rect.width()).abs() < 1.0 && (galley.size().y - rect.height()).abs() < 1.0,
        "the laid-out status {:?} is not the drawn box {:?}",
        galley.size(),
        rect.size()
    );
    let glyph = crate::status::glyph_rect(&galley, byte).expect("a glyph in the status message");
    rect.min + glyph.center().to_vec2()
}

/// Clicks the glyph at byte `byte` of the status box's message.
fn click_status_byte(h: &mut Harness<BimApp>, byte: usize) {
    let at = status_glyph_pos(h, byte);
    click_at(h, at);
}

/// Clicks the first glyph of `needle` in the status box's message.
fn click_status_text(h: &mut Harness<BimApp>, needle: &str) {
    let at = h.state().status.text.find(needle).expect("the status message names it");
    click_status_byte(h, at);
}

/// What the window put on the system clipboard this frame, if anything.
fn copied_text(h: &Harness<BimApp>) -> Option<String> {
    h.output().platform_output.commands.iter().find_map(|c| match c {
        egui::OutputCommand::CopyText(text) => Some(text.clone()),
        _ => None,
    })
}

/// Two primary clicks at a point on screen in one frame: a double click. Callers age earlier clicks first, or they make this
/// pair the third and fourth of a run and egui sees neither as a double click. The events go into one frame directly:
/// `event` queues each one for a frame of its own, and at a 0.25 s step the two clicks would be 0.5 s apart, past egui's
/// double-click delay.
fn double_click_at(h: &mut Harness<BimApp>, pos: Pos2) {
    h.input_mut().events.push(Event::PointerMoved(pos));
    for pressed in [true, false, true, false] {
        h.input_mut().events.push(Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE });
    }
    h.run();
}

/// Two primary clicks at a model point, a frame apart: a double click, in a harness with short
/// frames ([`app_at`]).
fn double_click(h: &mut Harness<BimApp>, p: P2) {
    // Let the last clicks age first: a third click within 600 ms of two others is a triple.
    h.run_steps(15);
    let pos = h.state().screen(p);
    h.hover_at(pos);
    h.run();
    for pressed in [true, false, true, false] {
        h.event(Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE });
    }
    h.run();
}

/// The primary button going down or up at `pos`.
fn button(pos: Pos2, pressed: bool) -> Event {
    Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE }
}

/// What a window hands the app for one frame, then the frames the app asks for to take what it held
/// back (`BimApp::pace`, as `raw_input_hook` runs it): a hand moves on between one frame and the next.
fn deliver(h: &mut Harness<BimApp>, mut events: Vec<Event>) {
    loop {
        let more = h.state_mut().pace(&mut events);
        h.input_mut().events.append(&mut events);
        h.step();
        if !more {
            break;
        }
    }
}

/// A press at `a`, a move halfway and a release at `b`, in three frames: a click made on the move
/// (a quick one in a harness with short frames, [`app_at`]).
fn flick(h: &mut Harness<BimApp>, a: Pos2, b: Pos2, modifiers: Modifiers) {
    let at = |pos, pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers };
    deliver(h, vec![Event::PointerMoved(a), at(a, true)]);
    deliver(h, vec![Event::PointerMoved(a + (b - a) * 0.5)]);
    deliver(h, vec![Event::PointerMoved(b), at(b, false)]);
}

/// A drag with `button` between points on screen, in steps.
fn drag_screen(h: &mut Harness<BimApp>, a: Pos2, b: Pos2, button: PointerButton) {
    h.hover_at(a);
    h.run();
    h.event(Event::PointerButton { pos: a, button, pressed: true, modifiers: Modifiers::NONE });
    h.run();
    for t in [0.25, 0.5, 0.75, 1.0] {
        h.hover_at(a + (b - a) * t);
        h.run();
    }
    h.event(Event::PointerButton { pos: b, button, pressed: false, modifiers: Modifiers::NONE });
    h.run();
}

/// Shift and a middle drag between points on screen: how the 3D view orbits, as in Revit.
fn orbit_screen(h: &mut Harness<BimApp>, a: Pos2, b: Pos2) {
    h.event(Event::ModifiersChanged(Modifiers::SHIFT));
    drag_screen(h, a, b, PointerButton::Middle);
    h.event(Event::ModifiersChanged(Modifiers::NONE));
    h.run();
}

/// A primary drag on the plan between model points, in steps, as a hand makes it.
fn drag(h: &mut Harness<BimApp>, from: P2, to: P2) {
    let (a, b) = (h.state().screen(from), h.state().screen(to));
    h.hover_at(a);
    h.run();
    h.event(Event::PointerButton { pos: a, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE });
    h.run();
    for t in [0.25, 0.5, 0.75, 1.0] {
        h.hover_at(a + (b - a) * t);
        h.run();
    }
    h.event(Event::PointerButton { pos: b, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE });
    h.run();
}

/// The id of the element `f` picks out.
/// Element `id`'s GUID: what views and other elements hold it by.
fn gid(h: &Harness<BimApp>, id: Id) -> Guid {
    h.state().session.model.guid(id)
}

fn find(h: &Harness<BimApp>, f: impl Fn(&Element) -> bool) -> Id {
    h.state().session.model.elements.iter().find(|(_, e)| f(e)).map(|(id, _)| *id).unwrap()
}

/// A click on the widget of `role` named `label`: of those named alike, the one that role picks out.
fn pick(h: &mut Harness<BimApp>, role: Role, label: &str) {
    // A row can start outside its table's or form's viewport; scroll as a user would before clicking.
    h.get_by_role_and_label(role, label).scroll_to_me();
    h.run();
    h.get_by_role_and_label(role, label).click();
    h.run();
}

/// Replace the text of the field of `role` named `label`, and press Enter.
fn type_role(h: &mut Harness<BimApp>, role: Role, label: &str, text: &str) {
    h.get_by_role_and_label(role, label).focus();
    h.run();
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    h.key_press(Key::Backspace);
    h.get_by_role_and_label(role, label).type_text(text);
    h.run();
    key(h, Key::Enter);
}

fn key(h: &mut Harness<BimApp>, k: Key) {
    h.key_press(k);
    h.run();
}

/// `Shift+Tab`: the wall's three lines, before the first point and mid-chain alike.
fn shift_key(h: &mut Harness<BimApp>, k: Key) {
    h.key_combination_modifiers(Modifiers::SHIFT, &[k]);
    h.run();
}

/// Letters typed over the view: a two-letter shortcut, read from the physical keys as the window does.
/// The keys go down and up in turn, as a hand does, with no modifier: a sequence is typed plainly, and Ctrl is left to the
/// combinations Keyboard Shortcuts assigned.
fn shortcut(h: &mut Harness<BimApp>, letters: &str) {
    let keys: Vec<Key> = letters.chars().filter_map(|c| Key::from_name(&c.to_ascii_uppercase().to_string())).collect();
    assert_eq!(keys.len(), letters.chars().count(), "every letter of {letters} is a key");
    for key in keys {
        for pressed in [true, false] {
            h.input_mut().events.push(Event::Key { key, pressed, modifiers: Modifiers::NONE, repeat: false, physical_key: None });
        }
    }
    h.run();
}

fn ids(h: &Harness<BimApp>, category: &str) -> Vec<Id> {
    h.state().session.model.elements.iter().filter(|(_, e)| e.category() == category).map(|(id, _)| *id).collect()
}

fn walls(h: &Harness<BimApp>) -> Vec<(P2, P2)> {
    h.state()
        .session
        .model
        .elements
        .values()
        .filter_map(|e| match e {
            Element::Wall(w) => Some((w.start, w.end)),
            _ => None,
        })
        .collect()
}

/// Element `id`'s `key`, as its JSON has it; what it points at, as the id of that element.
fn field(h: &Harness<BimApp>, id: Id, key: &str) -> serde_json::Value {
    let m = &h.state().session.model;
    let v = element_json(m, id)[key].clone();
    match serde_json::from_value::<Guid>(v.clone()) {
        Ok(g) if v.is_string() => m.elements.id(g).map_or(v, |id| json!(id)),
        _ => v,
    }
}

/// The eye of a camera as its JSON has it, mm; a point that isn't three numbers reads as far off.
fn eye_of(camera: &serde_json::Value) -> [f64; 3] {
    let mut out = [f64::NAN; 3];
    if let Some(a) = camera["eye"].as_array() {
        for (slot, v) in out.iter_mut().zip(a) {
            *slot = v.as_f64().unwrap_or(f64::NAN);
        }
    }
    out
}

/// Whether two points are the same to a tenth of a millimetre, as the camera commands leave them.
fn same_point(a: [f64; 3], b: [f64; 3]) -> bool {
    a.iter().zip(b).all(|(x, y)| (x - y).abs() < 0.1)
}

#[test]
fn the_window_draws_a_thin_stroke_s_soft_edge_past_a_clip_as_the_kept_triangles_do() {
    for h in [app(""), bimcraft("")] {
        assert!(!h.ctx.tessellation_options(|o| o.coarse_tessellation_culling), "style::tessellation");
    }
}

#[test]
fn clicking_the_plan_selects_the_element_drawn_nearest_the_cursor() {
    let mut h = app(SAMPLE);
    let door = find(&h, |e| matches!(e, Element::Door(o) if o.mark == "1"));
    click(&mut h, P2(2000.0, 0.0));
    assert_eq!(h.state().selection, [door]);
    assert!(h.query_by_label("Flip Facing").is_some(), "the palette shows the door's properties");
    assert!(h.query_by_label("Modify | Doors").is_some(), "the selection's contextual tab");
    click(&mut h, P2(3000.0, 1000.0));
    assert!(h.state().selection.is_empty(), "empty floor selects nothing");
}

#[test]
fn each_click_of_the_wall_tool_builds_a_wall_and_the_next_starts_where_it_ends() {
    let mut h = app("");
    tool(&mut h, "Wall");
    click(&mut h, P2(-3000.0, -3000.0));
    assert!(walls(&h).is_empty(), "one point is no wall");
    click(&mut h, P2(3000.0, -3000.0));
    assert_eq!(walls(&h), [(P2(-3000.0, -3000.0), P2(3000.0, -3000.0))], "the second click builds it");
    click(&mut h, P2(3000.0, 2000.0));
    assert_eq!(walls(&h), [(P2(-3000.0, -3000.0), P2(3000.0, -3000.0)), (P2(3000.0, -3000.0), P2(3000.0, 2000.0))]);
    assert_eq!(h.state().session.history(), ["Wall", "Wall"], "each wall its own undo step");
    key(&mut h, Key::Enter);
    assert_eq!(walls(&h).len(), 2, "Enter builds nothing more");
    assert!(matches!(&h.state().tool, Tool::Wall(pts) if pts.is_empty()), "it ends the chain; the tool stays on");
}

#[test]
fn escape_ends_the_chain_keeping_its_walls_and_clicking_its_start_closes_it() {
    let mut h = app("");
    tool(&mut h, "Wall");
    click(&mut h, P2(0.0, 0.0));
    click(&mut h, P2(4000.0, 0.0));
    key(&mut h, Key::Escape);
    assert_eq!(walls(&h), [(P2(0.0, 0.0), P2(4000.0, 0.0))], "what was built stays");
    assert!(matches!(&h.state().tool, Tool::Wall(pts) if pts.is_empty()));
    for p in [P2(0.0, 0.0), P2(0.0, 3000.0), P2(4000.0, 3000.0), P2(4000.0, 0.0), P2(0.0, 0.0)] {
        click(&mut h, p);
    }
    assert_eq!(walls(&h).len(), 5);
    assert!(matches!(&h.state().tool, Tool::Wall(pts) if pts.is_empty()), "back on its start, the chain closes");
    key(&mut h, Key::Escape);
    assert!(matches!(h.state().tool, Tool::Modify), "Escape with no chain leaves the tool");
}

#[test]
fn pace_cuts_the_events_of_a_frame_after_each_button_and_holds_the_rest_in_order() {
    let mut app = BimApp::new(Session::new());
    let (a, b) = (pos2(1.0, 1.0), pos2(9.0, 9.0));
    let mut events = vec![Event::PointerMoved(a), button(a, true), Event::PointerMoved(b), button(b, false), Event::PointerMoved(a)];
    assert!(app.pace(&mut events), "the rest is held");
    assert_eq!(events, [Event::PointerMoved(a), button(a, true)]);
    // What arrives meanwhile waits behind what is held.
    events = vec![Event::Text("w".into())];
    assert!(app.pace(&mut events));
    assert_eq!(events, [Event::PointerMoved(b), button(b, false)]);
    events = Vec::new();
    assert!(!app.pace(&mut events), "nothing left over");
    assert_eq!(events, [Event::PointerMoved(a), Event::Text("w".into())]);
}

#[test]
fn pace_keeps_a_press_and_its_release_in_one_frame_when_the_pointer_stays_within_the_click_distance() {
    let mut app = BimApp::new(Session::new());
    let a = pos2(1.0, 1.0);
    let far = pos2(100.0, 100.0);
    let mut events = vec![Event::PointerMoved(a), button(a, true), button(a, false), Event::PointerMoved(far)];
    assert!(app.pace(&mut events), "what follows the click waits for the next frame");
    assert_eq!(events, [Event::PointerMoved(a), button(a, true), button(a, false)], "the click stays whole");
    let mut rest = Vec::new();
    assert!(!app.pace(&mut rest));
    assert_eq!(rest, [Event::PointerMoved(far)]);
}

#[test]
fn one_press_and_release_in_one_frame_is_one_click() {
    let mut h = app("");
    tool(&mut h, "Wall");
    let at = h.state().screen(P2(1000.0, 1000.0));
    deliver(&mut h, vec![Event::PointerMoved(at), button(at, true), button(at, false)]);
    assert_eq!(h.state().tool, Tool::Wall(vec![P2(1000.0, 1000.0)]), "one click makes one point");
}

#[test]
fn slow_frames_stretch_the_click_limit_and_fast_ones_keep_the_default() {
    let default = egui::InputOptions::default().max_click_duration;
    let fast = app("");
    assert_eq!(fast.ctx.options(|o| o.input_options.max_click_duration), default, "a fast render keeps egui's 0.8 s limit");
    let mut slow = app_at("", 1.0);
    for _ in 0..3 {
        slow.step();
    }
    let stretched = slow.ctx.options(|o| o.input_options.max_click_duration);
    assert!(stretched >= 2.5, "1 s frames stretch the click limit with room: {stretched}");
}

#[test]
fn a_slow_frame_click_on_a_ribbon_tab_switches_it_on_the_first_click() {
    let mut h = app_at("", 1.0);
    let at = named_node(&h, "Annotate").rect().center();
    deliver(&mut h, vec![Event::PointerMoved(at), button(at, true), button(at, false)]);
    assert_eq!(h.state().tab, Tab::Annotate, "one click on a 1 s frame switches the tab");
}

#[test]
fn a_click_split_across_two_slow_frames_still_switches_the_ribbon_tab() {
    let mut h = app_at("", 1.0);
    for _ in 0..2 {
        h.step();
    }
    let at = named_node(&h, "Annotate").rect().center();
    deliver(&mut h, vec![Event::PointerMoved(at), button(at, true)]);
    deliver(&mut h, vec![button(at, false)]);
    assert_eq!(h.state().tab, Tab::Annotate, "the release in the next 1 s frame is still a click");
}

#[test]
fn a_click_is_made_where_the_button_went_down_not_where_the_hand_had_got_to_by_the_frames_end() {
    let mut h = app("");
    tool(&mut h, "Wall");
    let (here, gone) = (h.state().screen(P2(1000.0, 1000.0)), h.state().screen(P2(5000.0, 3000.0)));
    // The button goes down and up at one spot; the hand is far off when the window gets round to the frame.
    deliver(&mut h, vec![Event::PointerMoved(here), button(here, true), button(here, false), Event::PointerMoved(gone)]);
    assert_eq!(h.state().tool, Tool::Wall(vec![P2(1000.0, 1000.0)]));
}

#[test]
fn a_click_made_while_a_software_frame_waits_lands_where_it_was_made() {
    // Without a graphics card the window waits up to a second between frames (`pacing::BUDGET`): all that the hand did meanwhile
    // reaches the app as one frame's events, a sweep across the plan with a click in the middle of it.
    let mut h = app("");
    tool(&mut h, "Wall");
    let here = h.state().screen(P2(1000.0, 1000.0));
    let mut events: Vec<Event> =
        (0..30).map(|i| Event::PointerMoved(h.state().screen(P2(8000.0 - 230.0 * f64::from(i), 4000.0 - 100.0 * f64::from(i))))).collect();
    events.extend([Event::PointerMoved(here), button(here, true), button(here, false)]);
    events.extend((0..30).map(|i| Event::PointerMoved(h.state().screen(P2(1000.0 + 150.0 * f64::from(i), 1000.0 + 90.0 * f64::from(i))))));
    deliver(&mut h, events);
    assert_eq!(h.state().tool, Tool::Wall(vec![P2(1000.0, 1000.0)]));
}

#[test]
fn a_press_belongs_to_what_lay_under_it_though_the_hand_has_left_it_by_the_frames_end() {
    let mut h = app("");
    tool(&mut h, "Wall");
    let (here, off) = (h.state().screen(P2(1000.0, 1000.0)), pos2(h.state().screen(P2(1000.0, 1000.0)).x, 2.0));
    // The hand goes up onto the ribbon in the breath after the button went down on the plan.
    deliver(&mut h, vec![Event::PointerMoved(here), button(here, true), Event::PointerMoved(off), button(off, false)]);
    assert_eq!(h.state().tool, Tool::Wall(vec![P2(1000.0, 1000.0)]));
}

#[test]
fn two_clicks_that_reach_the_app_in_one_frame_are_two_clicks() {
    let mut h = app("");
    tool(&mut h, "Wall");
    let (a, b) = (h.state().screen(P2(1000.0, 1000.0)), h.state().screen(P2(5000.0, 1000.0)));
    let clicks = [Event::PointerMoved(a), button(a, true), button(a, false), Event::PointerMoved(b), button(b, true), button(b, false)];
    deliver(&mut h, clicks.to_vec());
    assert_eq!(h.state().tool, Tool::Wall(vec![P2(1000.0, 1000.0), P2(5000.0, 1000.0)]));
}

#[test]
fn a_tool_takes_the_point_where_the_button_went_down_though_the_hand_travelled_before_it_came_up() {
    let mut h = app("");
    tool(&mut h, "Wall");
    // Fast drawing clicks on the move; egui calls a press and release more than six points apart a
    // drag, which a drawing tool would drop.
    drag(&mut h, P2(1000.0, 1000.0), P2(3000.0, 1000.0));
    assert_eq!(h.state().tool, Tool::Wall(vec![P2(1000.0, 1000.0)]));
    drag(&mut h, P2(5000.0, 1000.0), P2(5000.0, 3000.0));
    assert_eq!(h.state().tool, Tool::Wall(vec![P2(1000.0, 1000.0), P2(5000.0, 1000.0)]));
}

#[test]
fn a_tool_acts_where_the_button_went_down_in_sections_and_on_sheets_too() {
    let mut h = app_at(&format!("{BOX}\nsection {{\"start\": [-1000, 3000], \"end\": [9000, 3000]}}\nsheet {{}}"), 0.05);
    press(&mut h, "Annotate");
    press(&mut h, "Text");
    type_into(&mut h, "Text:", "Tiled floor");
    browse(&mut h, "Section 1");
    drag(&mut h, P2(3000.0, 2500.0), P2(5000.0, 2500.0));
    browse(&mut h, "A101 - Unnamed");
    drag(&mut h, P2(50.0, 50.0), P2(120.0, 50.0));
    let notes = ids(&h, "text");
    assert_eq!(notes.len(), 2, "a note in the section and one on the sheet");
    assert_eq!((field(&h, notes[0], "at"), field(&h, notes[1], "at")), (json!([3000.0, 2500.0]), json!([50.0, 50.0])));
}

#[test]
fn a_click_selects_what_lay_under_the_button_though_the_hand_has_moved_on() {
    let mut h = app(SAMPLE);
    let door = find(&h, |e| matches!(e, Element::Door(o) if o.mark == "1"));
    let (on, off) = (h.state().screen(P2(2000.0, 0.0)), h.state().screen(P2(3000.0, 1000.0)));
    deliver(&mut h, vec![Event::PointerMoved(on), button(on, true), button(on, false), Event::PointerMoved(off)]);
    assert_eq!(h.state().selection, [door]);
}

#[test]
fn a_drag_lets_go_where_the_button_came_up_not_where_the_hand_had_got_to_by_the_frames_end() {
    let mut h = app(BOX);
    click(&mut h, P2(2000.0, 0.0));
    // The south wall's east end, dragged south, with the hand carrying on past where it let go.
    let (grip, half, to, gone) = (
        h.state().screen(P2(8000.0, 0.0)),
        h.state().screen(P2(8000.0, -500.0)),
        h.state().screen(P2(8000.0, -1000.0)),
        h.state().screen(P2(8000.0, -3000.0)),
    );
    deliver(&mut h, vec![Event::PointerMoved(grip), button(grip, true)]);
    deliver(&mut h, vec![Event::PointerMoved(half)]);
    deliver(&mut h, vec![Event::PointerMoved(to), button(to, false), Event::PointerMoved(gone)]);
    assert_eq!(walls(&h)[0], (P2(0.0, 0.0), P2(8000.0, -1000.0)));
}

#[test]
fn a_press_on_the_ribbon_is_no_click_on_the_plan() {
    let mut h = app("");
    tool(&mut h, "Wall");
    press(&mut h, "Annotate");
    assert_eq!(h.state().tool, Tool::Wall(Vec::new()), "the tab took the press: no point went down under it");
}

#[test]
fn the_app_asks_for_a_frame_while_it_holds_events_back() {
    // Else a click's release would sit held until the next event came.
    let mut h = app("");
    h.step();
    assert!(!h.ctx.has_requested_repaint(), "an idle frame asks for none");
    h.state_mut().held.push(Event::WindowFocused(true));
    h.step();
    assert!(h.ctx.has_requested_repaint(), "the held event needs its frame");
}

const COLUMNS: &str = "column {\"at\": [2000, 3000]}\ncolumn {\"at\": [6000, 3000]}";

#[test]
fn a_click_made_on_the_move_selects_in_modify_and_moves_nothing() {
    let mut h = app_at(COLUMNS, 0.05);
    let a = ids(&h, "column")[0];
    let before = Arc::clone(&h.state().session.model);
    let on = h.state().screen(P2(2000.0, 3000.0));
    flick(&mut h, on, on + vec2(90.0, 50.0), Modifiers::NONE);
    assert_eq!(h.state().selection, [a]);
    assert!(Arc::ptr_eq(&before, &h.state().session.model), "no command ran: nothing moved");
}

#[test]
fn a_slower_drag_in_modify_still_moves_what_it_began_on() {
    let mut h = app_at(COLUMNS, 0.05);
    let a = ids(&h, "column")[0];
    let (from, to) = (h.state().screen(P2(2000.0, 3000.0)), h.state().screen(P2(3000.0, 3000.0)));
    // Ten frames of 50 ms from the press to the release: the hand means to move it.
    deliver(&mut h, vec![Event::PointerMoved(from), button(from, true)]);
    for k in 1..=8 {
        deliver(&mut h, vec![Event::PointerMoved(from + (to - from) * (k as f32 / 8.0))]);
    }
    deliver(&mut h, vec![button(to, false)]);
    assert_eq!(field(&h, a, "at"), json!([3000.0, 3000.0]));
    assert_eq!(h.state().session.history().last(), Some(&"Move"));
}

#[test]
fn ctrl_and_a_click_made_on_the_move_adds_to_the_selection_it_found() {
    let mut h = app_at(COLUMNS, 0.05);
    let cols = ids(&h, "column");
    click(&mut h, P2(2000.0, 3000.0));
    assert_eq!(h.state().selection, [cols[0]]);
    let before = Arc::clone(&h.state().session.model);
    let on = h.state().screen(P2(6000.0, 3000.0));
    flick(&mut h, on, on + vec2(90.0, 50.0), Modifiers::COMMAND);
    assert_eq!(h.state().selection, [cols[0], cols[1]], "the first stays selected, the second joins it");
    assert!(Arc::ptr_eq(&before, &h.state().session.model), "nothing moved");
}

#[test]
fn a_quick_flick_from_empty_floor_is_a_click_there_not_a_selection_box() {
    // Two walls give the plan room for the box, which lies between them.
    let mut h = app_at(&format!("{COLUMNS}\nwall {{\"points\": [[0,0],[8000,0]]}}\nwall {{\"points\": [[0,6000],[8000,6000]]}}"), 0.05);
    let cols = ids(&h, "column");
    click(&mut h, P2(2000.0, 3000.0));
    assert_eq!(h.state().selection, [cols[0]]);
    // A window across both columns, if the hand meant one; a click on empty floor if it did not.
    let (from, to) = (h.state().screen(P2(1000.0, 4500.0)), h.state().screen(P2(7000.0, 1500.0)));
    flick(&mut h, from, to, Modifiers::NONE);
    assert!(h.state().selection.is_empty(), "{:?}", h.state().selection);
}

#[test]
fn a_flick_from_a_walls_end_grip_leaves_the_wall_as_it_was() {
    let mut h = app_at(r#"wall {"points": [[0,0],[8000,0]]}"#, 0.05);
    let wall = ids(&h, "wall")[0];
    click(&mut h, P2(4000.0, 0.0));
    let before = Arc::clone(&h.state().session.model);
    let (grip, off) = (h.state().screen(P2(8000.0, 0.0)), h.state().screen(P2(8000.0, -1500.0)));
    flick(&mut h, grip, off, Modifiers::NONE);
    assert!(Arc::ptr_eq(&before, &h.state().session.model), "the end did not move");
    assert_eq!(h.state().selection, [wall]);
}

#[test]
fn a_fast_drag_that_continues_after_taking_a_grip_moves_only_that_end() {
    for category in ["wall", "beam"] {
        let mut h = app_at(&format!(r#"{category} {{"points": [[0,0],[8000,0]]}}"#), 0.01);
        let id = ids(&h, category)[0];
        h.state_mut().selection = vec![id];
        h.run();
        let point = |x| h.state().screen(P2(x, 0.));
        let (start, a, b, to) = (point(8000.), point(7700.), point(7500.), point(7200.));
        let ends = |h: &Harness<BimApp>| match h.state().session.model.elements.get(id).unwrap() {
            Element::Wall(w) => (w.start, w.end),
            e => {
                let r = e.run().unwrap();
                (r.start, r.end)
            }
        };
        let before = ends(&h);
        deliver(&mut h, vec![Event::PointerMoved(start), button(start, true)]);
        for p in [a, b] {
            deliver(&mut h, vec![Event::PointerMoved(p)]);
        }
        // The mouse can move again before this frame is drawn.
        deliver(&mut h, vec![Event::PointerMoved(to), button(to, false), Event::PointerMoved(b)]);
        h.run();
        assert_eq!(ends(&h), (before.0, P2(7200., 0.)), "{category}");
        assert_eq!(h.state().selection, [id]);
        h.state_mut().run("undo", json!({}));
        h.run();
        assert_eq!(ends(&h), before);
    }
}

#[test]
fn a_release_point_is_used_even_if_the_pointer_has_moved_on_in_the_same_frame() {
    let mut h = app(r#"wall {"points":[[0,0],[8000,0]]}"#);
    let id = ids(&h, "wall")[0];
    h.state_mut().selection = vec![id];
    h.run();
    let point = |x| h.state().screen(P2(x, 0.));
    let (a, b, to) = (point(8000.), point(7600.), point(7200.));
    deliver(&mut h, vec![Event::PointerMoved(a), button(a, true)]);
    deliver(&mut h, vec![Event::PointerMoved(b)]);
    // Supply this frame directly, without pace separating the release from the next move.
    h.input_mut().events.extend([Event::PointerMoved(to), button(to, false), Event::PointerMoved(b)]);
    h.step();
    h.run();
    assert_eq!(h.state().session.model.wall(id).unwrap().end, P2(7200., 0.));
}

#[test]
fn a_flick_from_a_crop_regions_grip_leaves_the_crop_as_it_was() {
    let mut h = app_at(BOX, 0.05);
    press(&mut h, "View");
    h.get_by_role_and_label(Role::Button, "Crop View").click();
    h.run();
    let crop = field(&h, 100000, "crop");
    let (lo, hi) = (&crop[0], &crop[1]);
    let east = P2(hi[0].as_f64().unwrap(), (lo[1].as_f64().unwrap() + hi[1].as_f64().unwrap()) / 2.0);
    let grip = h.state().screen(east);
    flick(&mut h, grip, grip - vec2(120.0, 0.0), Modifiers::NONE);
    assert_eq!(field(&h, 100000, "crop"), crop);
}

#[test]
fn a_flick_on_a_sheets_view_selects_it_and_does_not_move_it() {
    let mut h = app_at(BOX, 0.05);
    press(&mut h, "View");
    press(&mut h, "Sheet");
    // New Sheet: the title block picked, the project's first.
    press(&mut h, "OK");
    press(&mut h, "View");
    press_in_panel(&mut h, "Sheet Composition", "Place View");
    press(&mut h, "Floor Plan: Level 1");
    let vp = ids(&h, "viewport")[0];
    let at = field(&h, vp, "at");
    let (x, y) = (at[0].as_f64().unwrap(), at[1].as_f64().unwrap());
    key(&mut h, Key::Escape);
    let on = h.state().screen(P2(x, y));
    flick(&mut h, on, on + vec2(60.0, 0.0), Modifiers::NONE);
    assert_eq!(field(&h, vp, "at"), json!([x, y]));
    assert_eq!(h.state().selection, [vp]);
}

#[test]
fn a_tool_acts_on_what_lay_under_the_press_not_under_where_the_hand_let_go() {
    let mut h = app_at(BOX, 0.05);
    let wall = find(&h, |e| matches!(e, Element::Wall(w) if w.start == P2(0.0, 0.0)));
    shortcut(&mut h, "DW");
    assert_eq!(h.state().tool, Tool::Demolish);
    // Down on the south wall, up on empty floor inside the box.
    drag(&mut h, P2(4000.0, 0.0), P2(4000.0, 3000.0));
    assert_eq!(demolished(&h, wall), Some(json!("New Construction")));
}

#[test]
fn upper_plan_opening_preview_and_placement_use_the_upper_level() {
    let mut h = app(r#"level {"name":"Upper","elevation":3400}
wall {"points":[[0,0],[8000,0],[8000,6000],[0,6000]],"closed":true,"height":7200}"#);
    // The first browser entry is the floor plan; open it by a double click even below the palette's fold.
    browse(&mut h, "Upper");
    let upper = find(&h, |e| matches!(e, Element::Level(l) if l.name == "Upper"));
    assert_eq!(h.state().sheet, Sheet::Plan(upper));
    for (name, point, expected) in [("Window", P2(4000.0, 0.0), 4300.0), ("Door", P2(8000.0, 3000.0), 3400.0)] {
        tool(&mut h, name);
        assert_eq!(h.state().sheet, Sheet::Plan(upper));
        let s = &h.state().session;
        let preview = bimcraft_core::opening_of(&s.model, &json!({"at":[point.0,point.1],"level":"Upper"}), name == "Door").unwrap();
        let (Element::Door(o) | Element::Window(o)) = preview else { panic!("not an opening") };
        assert_eq!(s.model.opening_frame(&o).unwrap().2, expected, "preview {name}");
        click(&mut h, point);
        assert!(!h.state().status.error, "{}", h.state().status.text);
        let id = ids(&h, &name.to_lowercase())[0];
        let (Element::Door(o) | Element::Window(o)) = h.state().session.model.elements.get(id).unwrap() else { panic!("not an opening") };
        assert_eq!(h.state().session.model.opening_frame(o).unwrap().2, expected, "placed {name}");
        key(&mut h, Key::Escape);
        click(&mut h, point);
        assert!(h.state().selection.contains(&id), "placed opening can be picked on Upper");
    }
}

#[test]
fn doors_and_windows_go_into_the_wall_clicked() {
    let mut h = app(BOX);
    let bottom = ids(&h, "wall")[0];
    tool(&mut h, "Door");
    click(&mut h, P2(2000.0, 40.0));
    let door = ids(&h, "door");
    assert_eq!(door.len(), 1);
    assert_eq!((field(&h, door[0], "host"), field(&h, door[0], "offset")), (json!(bottom), json!(2000.0)));
    tool(&mut h, "Window");
    click(&mut h, P2(4000.0, 3000.0));
    assert!(ids(&h, "window").is_empty());
    assert!(h.state().status.error && h.state().status.text.contains("no wall"), "{:?}", h.state().status.text);
    click(&mut h, P2(8000.0, 3000.0));
    assert_eq!(ids(&h, "window").len(), 1);
}

#[test]
fn rooms_go_where_clicked_and_their_area_follows_the_walls() {
    let mut h = app(BOX);
    tool(&mut h, "Room");
    click(&mut h, P2(2000.0, 3000.0));
    let room = ids(&h, "room")[0];
    assert_eq!(field(&h, room, "area_m2"), json!(48.0));
    // A partition clicked a little off the walls' centre lines, away from their middles: its ends
    // snap onto them, so it meets them and splits the room.
    tool(&mut h, "Wall");
    click(&mut h, P2(2040.0, 30.0));
    click(&mut h, P2(2040.0, 5970.0));
    key(&mut h, Key::Enter);
    assert_eq!(walls(&h).last(), Some(&(P2(2040.0, 0.0), P2(2040.0, 6000.0))));
    assert_eq!(field(&h, room, "area_m2"), json!(12.24));
}

#[test]
fn property_boundary_can_be_selected_edited_in_properties_and_undone() {
    let mut h = app(r#"property_line {"name":"Synthetic Plot","points":[[0,0],[6000,0],[6000,4000],[0,4000]]}"#);
    let plot = ids(&h, "propertyline")[0];
    click(&mut h, P2(0.0, 2000.0));
    assert_eq!(h.state().selection, [plot]);
    type_into(&mut h, "Name", "Renamed Plot");
    key(&mut h, Key::Enter);
    assert_eq!(field(&h, plot, "name"), json!("Renamed Plot"));
    assert_eq!(field(&h, plot, "area_m2"), json!(24.0));
    h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    h.run();
    assert_eq!(field(&h, plot, "name"), json!("Synthetic Plot"));
    press(&mut h, "Redo");
    assert_eq!(field(&h, plot, "name"), json!("Renamed Plot"));
    type_into(&mut h, "Boundary", "0, 0; 6000, 0; 0, 4000");
    key(&mut h, Key::Enter);
    assert_eq!(field(&h, plot, "area_m2"), json!(12.0));
    type_into(&mut h, "Boundary", "0, 0; 1, 1");
    key(&mut h, Key::Enter);
    assert!(h.state().status.error);
    assert_eq!(field(&h, plot, "area_m2"), json!(12.0), "invalid boundary edits must leave the plot unchanged");
}

#[test]
fn properties_edit_through_modify_and_undo_puts_them_back() {
    let mut h = app(SAMPLE);
    click(&mut h, P2(3000.0, 2000.0));
    let room = h.state().selection[0];
    assert_eq!(field(&h, room, "name"), json!("Living"));
    type_into(&mut h, "Name", "Lounge");
    key(&mut h, Key::Enter);
    assert_eq!(field(&h, room, "name"), json!("Lounge"));
    assert_eq!(h.state().session.history().last(), Some(&"Modify"));
    h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    h.run();
    assert_eq!(field(&h, room, "name"), json!("Living"));
    press(&mut h, "Redo");
    assert_eq!(field(&h, room, "name"), json!("Lounge"));
}

#[test]
fn a_doors_sill_height_raises_it_off_the_floor_from_properties() {
    let mut h = app(r#"wall {"points": [[0, 0], [5000, 0]], "height": 3000}
           door {"wall": 100002, "offset": 2500}"#);
    let door = find(&h, |e| matches!(e, Element::Door(_)));
    h.state_mut().selection = vec![door];
    h.run();
    type_into(&mut h, "Sill Height", "400");
    key(&mut h, Key::Enter);
    assert_eq!(field(&h, door, "sill"), json!(400.0), "{}", h.state().status.text);
}

#[test]
fn a_doors_and_a_windows_head_height_stand_under_the_sill_in_properties_and_typed_move_it() {
    let mut h = app(r#"wall {"points": [[0, 0], [5000, 0]], "height": 3000, "base_offset": -300}
           type {"category": "window", "name": "W", "width": 900, "height": 1200, "sill": 900}
           type {"category": "door", "name": "D", "width": 900, "height": 2000}
           window {"wall": 100002, "offset": 1200, "type": "W"}
           door {"wall": 100002, "offset": 3500, "type": "D"}"#);
    let door = find(&h, |e| matches!(e, Element::Door(_)));
    let window = find(&h, |e| matches!(e, Element::Window(_)));
    for (id, now, typed, sill) in [(window, "2100", "2300", 1100.0), (door, "2000", "2050", 50.0)] {
        h.state_mut().selection = vec![id];
        h.run();
        assert!(field_text(&h, "Head Height").starts_with(now), "{}", field_text(&h, "Head Height"));
        let top = |label: &str| h.get_all_by_label(label).map(|n| n.rect().top()).fold(f32::MAX, f32::min);
        assert!(top("Sill Height") < top("Head Height") && top("Head Height") < top("Width"));
        type_into(&mut h, "Head Height", typed);
        key(&mut h, Key::Enter);
        assert_eq!(field(&h, id, "sill"), json!(sill), "{}", h.state().status.text);
    }
    // In feet and inches: 8'-0" is 2438.4 over the level, and Undo puts the sill back.
    h.state_mut().run("units", json!({"length": "ft-in"})).unwrap();
    h.state_mut().selection = vec![window];
    h.run();
    type_into(&mut h, "Head Height", "8'");
    key(&mut h, Key::Enter);
    assert_eq!(field(&h, window, "sill"), json!(1238.4), "{}", h.state().status.text);
    assert_eq!(field_text(&h, "Head Height"), "8'-0\"");
    h.state_mut().run("undo", json!({})).unwrap();
    assert_eq!(field(&h, window, "sill"), json!(1100.0));
}

#[test]
fn a_selection_of_several_categories_is_narrowed_to_one_in_properties_and_its_edits_reach_only_that_one() {
    let mut h = app(&format!("{BOX}\ndoor {{\"at\": [2000, 0]}}"));
    let (walls, doors) = (ids(&h, "wall"), ids(&h, "door"));
    let all: Vec<Id> = walls.iter().chain(&doors).copied().collect();
    h.state_mut().selection = all.clone();
    h.run();
    assert!(h.query_by_label("Base Offset").is_none(), "of two categories, no rows");
    // The palette's filter lists the selection's categories, as Revit's does; picking one shows its rows.
    h.get_by_value("Multiple Categories (5)").click();
    h.run();
    h.get_by_label("Walls (4)").click();
    h.run();
    assert_eq!(h.state().selection, all, "the selection stays as it was");
    assert!(h.query_by_value("Walls (4)").is_some(), "the filter says what it shows");
    assert_eq!(h.state().type_subject().map(|(c, _, ids)| (c, ids)), Some(("wall", walls.clone())), "and Edit Type opens the walls' type");
    type_into(&mut h, "Base Offset", "100");
    key(&mut h, Key::Enter);
    assert!(walls.iter().all(|w| field(&h, *w, "base_offset") == json!(100.0)), "{:?}", h.state().status.text);
    assert_eq!(h.state().selection, all);
    // A new selection starts it over.
    h.state_mut().selection = walls.clone();
    h.run();
    h.state_mut().selection = all;
    h.run();
    assert!(h.query_by_value("Multiple Categories (5)").is_some());
}

#[test]
fn the_wheel_zooms_about_the_cursor_and_the_middle_button_pans() {
    let mut h = app(SAMPLE);
    let (p, q) = (P2(8000.0, 3500.0), P2(0.0, 0.0));
    let at = h.state().screen(p);
    let span = (h.state().screen(q) - at).length();
    h.hover_at(at);
    h.event(Event::MouseWheel {
        unit: MouseWheelUnit::Point,
        delta: vec2(0.0, 120.0),
        phase: TouchPhase::Move,
        modifiers: Modifiers::NONE,
        source: egui::MouseWheelSource::Unknown,
    });
    h.run();
    assert!((h.state().screen(p) - at).length() < 1.0, "the point under the cursor stays put");
    assert!((h.state().screen(q) - at).length() > span * 1.2, "zoomed in");
    let to = at + vec2(100.0, 50.0);
    h.event(Event::PointerButton { pos: at, button: PointerButton::Middle, pressed: true, modifiers: Modifiers::NONE });
    h.run();
    h.hover_at(to);
    h.run();
    h.event(Event::PointerButton { pos: to, button: PointerButton::Middle, pressed: false, modifiers: Modifiers::NONE });
    h.run();
    assert!((h.state().screen(p) - to).length() < 1.0, "the plan followed the drag");
    // Hostile wheels: the view stays usable.
    for dy in [1e30, -1e30] {
        h.event(Event::MouseWheel {
            unit: MouseWheelUnit::Point,
            delta: vec2(0.0, dy),
            phase: TouchPhase::Move,
            modifiers: Modifiers::NONE,
            source: egui::MouseWheelSource::Unknown,
        });
        h.run();
        let s = h.state().screen(p);
        assert!(s.x.is_finite() && s.y.is_finite());
    }
}

#[test]
fn a_long_zoom_keeps_the_point_under_the_cursor_on_a_canvas_of_a_fractional_size() {
    // A display at 125% or 150% leaves the canvas a fraction of a point wide and high.
    let mut h = harness_in(SAMPLE, 0.25, crate::style::Profile::Rev, [1280.7, 800.7]);
    let p = P2(8000.0, 3500.0);
    let at = h.state().screen(p);
    h.hover_at(at);
    for dy in [50.0, 50.0, -50.0, -50.0].repeat(5) {
        h.event(Event::MouseWheel {
            unit: MouseWheelUnit::Point,
            delta: vec2(0.0, dy),
            phase: TouchPhase::Move,
            modifiers: Modifiers::NONE,
            source: egui::MouseWheelSource::Unknown,
        });
        h.run();
    }
    let off = h.state().screen(p) - at;
    assert!(off.length() < 0.5, "it slid by {off:?}");
}

#[test]
fn the_browser_opens_level_plans_and_schedules() {
    let mut h = app_wide(SAMPLE);
    for label in ["Views (all)", "Floor Plans", "Schedules/Quantities (all)"] {
        assert!(h.query_by_label(label).is_some(), "{label}");
    }
    // The sheet list every project has, with the other six.
    assert!(h.query_by_label("Sheet List").is_some(), "Sheet List");
    // Its floor plan, over its ceiling plan.
    topmost(&mut h, "Level 2");
    assert_eq!(h.state().sheet, Sheet::Plan(100001));
    // Below the browser's fold, past the elevations and sections: scrolled to, then opened by a double click.
    browse(&mut h, "Room Schedule");
    assert_eq!(h.state().sheet, Sheet::Schedule("room"));
    assert!(h.query_by_label("Kitchen").is_some(), "a row of the room schedule");
}

#[test]
fn the_selection_stays_as_views_change_and_a_schedule_shows_and_picks_it() {
    let mut h = app(&format!(
        "{BOX}\nwall {{\"points\": [[4000,0],[4000,6000]]}}\nroom {{\"point\": [2000, 3000], \"name\": \"Hall\"}}\nroom {{\"point\": [6000, 3000], \"name\": \"Den\"}}"
    ));
    let hall = find(&h, |e| matches!(e, Element::Room(r) if r.name == "Hall"));
    let den = find(&h, |e| matches!(e, Element::Room(r) if r.name == "Den"));
    click(&mut h, P2(2000.0, 3000.0));
    assert_eq!(h.state().selection, [hall]);
    press(&mut h, "Default 3D View");
    assert_eq!(h.state().selection, [hall], "kept in the 3D view");
    browse(&mut h, "Room Schedule");
    assert_eq!(h.state().sheet, Sheet::Schedule("room"));
    assert_eq!(h.state().selection, [hall], "kept in a schedule");
    use egui_kittest::kittest::NodeT;
    let selected = |h: &Harness<BimApp>, name: &str| h.get_by_label(name).accesskit_node().toggled();
    use egui::accesskit::Toggled;
    assert_eq!((selected(&h, "Hall"), selected(&h, "Den")), (Some(Toggled::True), Some(Toggled::False)), "its row is highlighted");
    // A click on a row picks what it lists; Ctrl adds, Shift takes away.
    h.get_by_label("Den").click();
    h.run();
    assert_eq!(h.state().selection, [den]);
    h.get_by_label("Hall").click_modifiers(Modifiers::COMMAND);
    h.run();
    assert_eq!(h.state().selection, [den, hall]);
    h.get_by_label("Hall").click_modifiers(Modifiers::SHIFT);
    h.run();
    assert_eq!(h.state().selection, [den], "Shift takes the row away");
    h.get_by_label("Hall").click();
    h.run();
    assert_eq!(h.state().selection, [hall], "a plain click replaces");
    topmost(&mut h, "Level 1");
    assert_eq!(h.state().sheet, Sheet::Plan(100000));
    assert_eq!(h.state().selection, [hall], "and back in the plan");
}

#[test]
fn a_click_anywhere_on_a_schedule_row_picks_what_the_row_lists() {
    let mut h = app(&format!(
        "{BOX}\nwall {{\"points\": [[4000,0],[4000,6000]]}}\nroom {{\"point\": [2000, 3000], \"name\": \"Hall\"}}\nroom {{\"point\": [6000, 3000], \"name\": \"Den\"}}"
    ));
    let den = find(&h, |e| matches!(e, Element::Room(r) if r.name == "Den"));
    browse(&mut h, "Room Schedule");
    let row = h.get_by_label("Den").rect();
    // The gap between two columns, the empty area to the right, and a blank cell all pick.
    for at in [pos2(row.right() + 12.0, row.center().y), pos2(row.left() + 1.0, row.center().y)] {
        click_at(&mut h, at);
        assert_eq!(h.state().selection, [den], "{at:?}");
    }
    // The heading is not a row: a click on it changes nothing. Properties has a field named Number too,
    // so the one in the view is the heading.
    let view = h.state().view_rect;
    let heading =
        h.get_all_by_label("Number").map(|n| n.rect()).find(|r| view.contains(r.center())).expect("the heading in the schedule").center();
    click_at(&mut h, heading);
    assert_eq!(h.state().selection, [den], "the heading changes nothing");
}

#[test]
fn a_grouped_schedule_row_picks_every_element_it_lists() {
    let mut h = app(&format!("{BOX}\ndoor {{\"at\": [2000, 0]}}\ndoor {{\"at\": [6000, 0]}}"));
    h.state_mut()
        .session
        .execute(
            "schedule",
            &json!({
                "name": "Doors by type", "category": "door", "grouped": true,
                "fields": ["Type", "Count"], "sort": ["Type"]
            }),
        )
        .unwrap();
    h.run();
    browse(&mut h, "Doors by type");
    let doors: Vec<Id> = ids(&h, "door");
    let at = h.state().schedule_rows.iter().find(|(_, _, row)| row.len() > 1).map(|(_, rect, _)| rect.center()).expect("the grouped row");
    click_at(&mut h, at);
    let (mut got, mut want) = (h.state().selection.clone(), doors);
    got.sort_unstable();
    want.sort_unstable();
    assert_eq!(got, want, "both doors of the group are picked");
}

#[test]
fn a_right_click_on_a_schedule_row_opens_its_menu_without_changing_the_pick() {
    let mut h = app(&format!(
        "{BOX}\nwall {{\"points\": [[4000,0],[4000,6000]]}}\nroom {{\"point\": [2000, 3000], \"name\": \"Hall\"}}\nroom {{\"point\": [6000, 3000], \"name\": \"Den\"}}"
    ));
    let den = find(&h, |e| matches!(e, Element::Room(r) if r.name == "Den"));
    browse(&mut h, "Room Schedule");
    let row = h.get_by_label("Den").rect();
    click_at(&mut h, pos2(row.center().x, row.center().y));
    assert_eq!(h.state().selection, [den]);
    assert!(h.query_by_label("Cancel").is_none(), "no menu yet");
    // The gap after the row's text is the row's too: its menu opens there, and the pick is kept. The
    // contextual ribbon may have moved the view, so the row is measured again.
    let row = h.get_by_label("Den").rect();
    let at = pos2(row.right() + 12.0, row.center().y);
    assert_eq!(offered(&mut h, at, &["Cancel"]), ["Cancel"], "the row's menu is open");
    assert_eq!(h.state().selection, [den], "the right click changes nothing");
}

#[test]
fn a_click_on_the_schedules_empty_ground_drops_the_pick() {
    let mut h = app(&format!(
        "{BOX}\nwall {{\"points\": [[4000,0],[4000,6000]]}}\nroom {{\"point\": [2000, 3000], \"name\": \"Hall\"}}\nroom {{\"point\": [6000, 3000], \"name\": \"Den\"}}"
    ));
    let den = find(&h, |e| matches!(e, Element::Room(r) if r.name == "Den"));
    browse(&mut h, "Room Schedule");
    let row = h.get_by_label("Den").rect();
    click_at(&mut h, row.center());
    assert_eq!(h.state().selection, [den]);
    assert!(matches!(h.state().subject(), crate::properties::Subject::Element(id) if id == den));
    // Below the table is the schedule's own ground: a click there drops the pick, as Escape does, and the
    // palette shows the schedule again.
    let bottom = h.state().schedule_rows.iter().map(|(_, rect, _)| rect.bottom()).fold(f32::MIN, f32::max);
    let at = pos2(h.state().view_rect.center().x, bottom + 20.0);
    click_at(&mut h, at);
    assert!(h.state().selection.is_empty(), "the pick is dropped");
    assert!(matches!(h.state().subject(), crate::properties::Subject::Schedule), "Properties shows the schedule");
}

#[test]
fn a_schedule_pick_is_shown_in_the_plan_the_section_and_the_3d_view() {
    let mut h = app(&format!("{BOX}\nwall {{\"points\": [[4000,0],[4000,6000]]}}\nroom {{\"point\": [2000, 3000], \"name\": \"Hall\"}}"));
    let hall = find(&h, |e| matches!(e, Element::Room(r) if r.name == "Hall"));
    browse(&mut h, "Room Schedule");
    let at = h.get_by_label("Hall").rect().center();
    click_at(&mut h, at);
    assert_eq!(h.state().selection, [hall]);
    // Every open view keeps it and lights it; a section is checked when the project has one.
    let mut sheets = vec![Sheet::View3D];
    sheets.extend(h.state().views.iter().copied().filter(|s| matches!(s, Sheet::Section(_))));
    for sheet in sheets {
        h.state_mut().open_sheet(sheet);
        h.run();
        assert_eq!(h.state().selection, [hall], "{sheet:?} keeps it");
        assert!(h.state().lit_selection().contains(&hall), "{sheet:?} lights it");
    }
    topmost(&mut h, "Level 1");
    assert_eq!(h.state().selection, [hall], "and back in the plan");
}

#[test]
fn a_ctrl_chord_runs_at_once_and_ctrl_is_never_part_of_a_sequence() {
    let mut h = app("");
    for y in [0, 3000, 6000] {
        h.state_mut().session.execute("wall", &json!({"points": [[0, y], [4000, y]]})).unwrap();
    }
    h.run();
    let walls = |h: &Harness<BimApp>| ids(h, "wall").len();
    // Ctrl+Z is the Undo chord: it runs the moment the key goes down, with no wait for a second letter.
    let chord = |h: &mut Harness<BimApp>, key: Key, command: Modifiers| {
        for pressed in [true, false] {
            h.input_mut().events.push(Event::Key { key, pressed, modifiers: command, repeat: false, physical_key: None });
        }
    };
    h.input_mut().events.push(Event::ModifiersChanged(Modifiers::COMMAND));
    chord(&mut h, Key::Z, Modifiers::COMMAND);
    h.step();
    assert_eq!(walls(&h), 2, "undone at once");
    // Ctrl held and J is Ctrl+J, which no action has: nothing happens, and no sequence is typed either.
    chord(&mut h, Key::J, Modifiers::COMMAND);
    h.input_mut().events.push(Event::ModifiersChanged(Modifiers::NONE));
    h.run();
    assert_eq!(walls(&h), 2, "Ctrl+J does nothing");
    // A sequence is typed plainly: W and A are Wall, with no Ctrl.
    shortcut(&mut h, "WA");
    assert!(matches!(h.state().tool, Tool::Wall(_)));
}

#[test]
fn a_ctrl_combination_assigned_in_the_dialog_runs_and_one_that_was_never_assigned_does_nothing() {
    let mut h = app(BOX);
    // Ctrl+J is no action's: it touches nothing, and W after it is no sequence either.
    h.input_mut().events.push(Event::ModifiersChanged(Modifiers::COMMAND));
    for pressed in [true, false] {
        h.input_mut().events.push(Event::Key { key: Key::J, pressed, modifiers: Modifiers::COMMAND, repeat: false, physical_key: None });
        h.input_mut().events.push(Event::Key { key: Key::W, pressed, modifiers: Modifiers::COMMAND, repeat: false, physical_key: None });
    }
    h.input_mut().events.push(Event::ModifiersChanged(Modifiers::NONE));
    h.run();
    assert!(matches!(h.state().tool, Tool::Modify), "Ctrl+J, Ctrl+W is nothing");

    // Assigned in the dialog, the same combination runs: Door on Ctrl+J.
    let door = crate::shortcuts::resolve_action("Door").unwrap();
    let ctrl_j = crate::shortcuts::Binding::Chord(crate::shortcuts::KeyChord::new(Key::J, true, false, false, false));
    h.state_mut().shortcuts.add_binding(&door, ctrl_j, true).unwrap();
    h.run();
    h.input_mut().events.push(Event::ModifiersChanged(Modifiers::COMMAND));
    for pressed in [true, false] {
        h.input_mut().events.push(Event::Key { key: Key::J, pressed, modifiers: Modifiers::COMMAND, repeat: false, physical_key: None });
    }
    h.input_mut().events.push(Event::ModifiersChanged(Modifiers::NONE));
    h.run();
    assert!(matches!(h.state().tool, Tool::Door), "the combination assigned runs at once");
}

#[test]
fn a_plain_letter_that_begins_no_sequence_does_nothing() {
    let mut h = app(BOX);
    // Q begins no sequence: typed with another key that would make one, it is dropped, so QW is no Wall.
    h.input_mut().events.push(Event::Key { key: Key::Q, pressed: true, modifiers: Modifiers::NONE, repeat: false, physical_key: None });
    h.input_mut().events.push(Event::Key { key: Key::Q, pressed: false, modifiers: Modifiers::NONE, repeat: false, physical_key: None });
    h.input_mut().events.push(Event::Key { key: Key::W, pressed: true, modifiers: Modifiers::NONE, repeat: false, physical_key: None });
    h.input_mut().events.push(Event::Key { key: Key::W, pressed: false, modifiers: Modifiers::NONE, repeat: false, physical_key: None });
    h.run();
    assert!(matches!(h.state().tool, Tool::Modify), "QW is no shortcut");
    // W alone begins Wall and waits; A completes it.
    shortcut(&mut h, "WA");
    assert!(matches!(h.state().tool, Tool::Wall(_)));
}

#[test]
fn typed_shortcuts_pick_tools_like_revit() {
    let mut h = app(SAMPLE);
    // Text events are no shortcut: the keys themselves are, read from their physical keys.
    h.event(Event::Text("WA".into()));
    h.run();
    assert!(matches!(h.state().tool, Tool::Modify));
    // Two letters, a letter a frame as well as together, without Ctrl.
    let down = |key| Event::Key { key, pressed: true, modifiers: Modifiers::NONE, repeat: false, physical_key: None };
    let up = |key| Event::Key { key, pressed: false, modifiers: Modifiers::NONE, repeat: false, physical_key: None };
    h.input_mut().events.push(down(Key::W));
    h.step();
    h.input_mut().events.push(down(Key::A));
    h.step();
    h.input_mut().events.extend([up(Key::W), up(Key::A)]);
    h.run();
    assert!(matches!(h.state().tool, Tool::Wall(_)));
    shortcut(&mut h, "dr");
    assert!(matches!(h.state().tool, Tool::Door));
    shortcut(&mut h, "DI");
    assert!(matches!(h.state().tool, Tool::Dimension(..)));
    shortcut(&mut h, "tg");
    assert!(matches!(h.state().tool, Tool::Tag));
    shortcut(&mut h, "CR");
    assert!(matches!(h.state().tool, Tool::Section(None)));
    shortcut(&mut h, "DW");
    assert!(matches!(h.state().tool, Tool::Demolish));
    key(&mut h, Key::Escape);
    assert!(matches!(h.state().tool, Tool::Modify));
}

#[test]
fn copy_cut_and_paste_are_no_letters_of_a_sequence() {
    fn press(h: &mut Harness<BimApp>, command: Modifiers, key: Key) {
        for pressed in [true, false] {
            h.input_mut().events.push(Event::Key { key, pressed, modifiers: command, repeat: false, physical_key: None });
        }
    }
    let mut h = app(SAMPLE);
    let command = Modifiers::COMMAND;
    // A key held with Ctrl is no part of a sequence, and the window turns Ctrl+C, Ctrl+X and Ctrl+V into Copy, Cut and
    // Paste events, not key events: none of them types a letter, so CW, VV and TX are not reached this way.
    h.input_mut().events.extend([Event::ModifiersChanged(command), Event::Copy]);
    press(&mut h, command, Key::W);
    h.input_mut().events.push(Event::ModifiersChanged(Modifiers::NONE));
    h.run();
    assert!(h.state().cowork_dialog.is_none(), "Ctrl+C, W is no sequence");
    h.input_mut().events.extend([Event::ModifiersChanged(command), Event::Paste("x".into())]);
    press(&mut h, command, Key::V);
    h.input_mut().events.push(Event::ModifiersChanged(Modifiers::NONE));
    h.run();
    assert!(h.state().vg_dialog.is_none(), "Ctrl+V, V is no sequence");
    // Typed plainly, the same letters are the sequences they name.
    shortcut(&mut h, "CW");
    assert!(h.state().cowork_dialog.is_some(), "CW is Co-Work");
    h.state_mut().cowork_dialog = None;
    h.run();
    shortcut(&mut h, "VV");
    assert!(h.state().vg_dialog.is_some(), "VV is Visibility/Graphics");
    h.state_mut().vg_dialog = None;
    h.run();
    shortcut(&mut h, "TX");
    assert!(matches!(h.state().tool, Tool::Text), "TX is Text");
}

#[test]
fn copy_and_paste_stay_the_clipboard_in_a_text_field() {
    let mut h = app(SAMPLE);
    h.state_mut().find = Some("ab".into());
    h.run();
    // The Find field has the keys: Ctrl+A selects what it holds and Copy puts it on the system's clipboard.
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    h.run();
    h.input_mut().events.extend([Event::ModifiersChanged(Modifiers::COMMAND), Event::Copy]);
    h.input_mut().events.push(Event::ModifiersChanged(Modifiers::NONE));
    h.step();
    let copied: Vec<String> = h
        .output()
        .platform_output
        .commands
        .iter()
        .filter_map(|c| match c {
            egui::OutputCommand::CopyText(text) => Some(text.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(copied, ["ab"], "the field's selection is copied, not taken as the letter C");
    assert!(matches!(h.state().tool, Tool::Modify), "nothing in a field types a sequence");
}

#[test]
fn create_similar_starts_the_selected_elements_tool_placing_its_type() {
    let mut h = app(&format!(
        "{BOX}\ndoor {{\"at\": [2000, 0], \"type\": \"Single 800 x 2100\"}}\n\
         component {{\"family\": \"Table\", \"type\": \"1200 x 800\", \"at\": [4000, 3000]}}"
    ));
    shortcut(&mut h, "CS");
    assert!(h.state().status.error, "nothing selected, nothing to create one like");
    // The narrower door: the Door tool, placing that type.
    click(&mut h, P2(2000.0, 0.0));
    shortcut(&mut h, "CS");
    assert!(matches!(h.state().tool, Tool::Door));
    click(&mut h, P2(6000.0, 6000.0));
    let doors = ids(&h, "door");
    assert_eq!(doors.len(), 2);
    assert_eq!(field(&h, doors[1], "type"), json!("Single 800 x 2100"));
    // A table, by the edge of its top: the Component tool, placing its family's type.
    key(&mut h, Key::Escape);
    click(&mut h, P2(4000.0, 2600.0));
    shortcut(&mut h, "CS");
    assert!(matches!(h.state().tool, Tool::Component));
    click(&mut h, P2(4000.0, 4800.0));
    let placed: Vec<(Value, Value)> = ids(&h, "component").into_iter().map(|id| (field(&h, id, "family"), field(&h, id, "type"))).collect();
    assert_eq!(placed, vec![(json!("Table"), json!("1200 x 800")); 2]);
}

#[test]
fn pp_shows_and_hides_the_properties_palette() {
    let mut h = app(BOX);
    assert!(h.query_by_label("Type Selector").is_some());
    shortcut(&mut h, "PP");
    assert!(h.query_by_label("Type Selector").is_none());
    assert!(h.query_by_label("Floor Plans").is_some(), "the Project Browser stays");
    shortcut(&mut h, "PP");
    assert!(h.query_by_label("Type Selector").is_some());
}

#[test]
fn zf_ze_and_za_zoom_to_fit() {
    let mut h = app(SAMPLE);
    let p = P2(0.0, 0.0);
    press(&mut h, "Zoom to Fit");
    let fitted = h.state().screen(p);
    for letters in ["ZF", "ZE", "ZA"] {
        h.hover_at(h.state().screen(P2(8000.0, 3500.0)));
        h.event(Event::MouseWheel {
            unit: MouseWheelUnit::Point,
            delta: vec2(0.0, 120.0),
            phase: TouchPhase::Move,
            modifiers: Modifiers::NONE,
            source: egui::MouseWheelSource::Unknown,
        });
        h.run();
        assert!((h.state().screen(p) - fitted).length() > 10.0, "zoomed in");
        shortcut(&mut h, letters);
        assert!((h.state().screen(p) - fitted).length() < 1.0, "{letters} fits the plan, as the navigation bar does");
    }
}

#[test]
fn sa_selects_every_element_of_the_selected_ones_type_the_view_shows() {
    let mut h = app_at(
        &format!(
            "{BOX}\ndoor {{\"at\": [2000, 0]}}\ndoor {{\"at\": [6000, 0]}}\ndoor {{\"at\": [2000, 6000]}}\ndoor {{\"at\": [6000, 6000]}}\n\
             door {{\"at\": [4000, 6000], \"type\": \"Single 800 x 2100\"}}\n\
             wall {{\"points\": [[0, 0], [8000, 0]], \"level\": \"Level 2\"}}\ndoor {{\"at\": [2000, 0], \"level\": \"Level 2\"}}\n\
             component {{\"family\": \"Desk\", \"type\": \"1200 x 600\", \"at\": [2000, 2000]}}\n\
             component {{\"family\": \"Desk\", \"type\": \"1200 x 600\", \"at\": [2000, 4500]}}\n\
             component {{\"family\": \"Wardrobe\", \"type\": \"1200 x 600\", \"at\": [5000, 2000]}}\n\
             section {{\"start\": [-1000, 3000], \"end\": [9000, 3000]}}"
        ),
        0.05,
    );
    shortcut(&mut h, "SA");
    assert!(h.state().status.error, "nothing selected, no type to select");
    // The doors as made: the south wall's two, the north wall's two, the narrower one, Level 2's.
    let doors = ids(&h, "door");
    // In Level 1's plan, the doors of the wider type on it: not the narrower one, nor Level 2's.
    click(&mut h, P2(2000.0, 0.0));
    shortcut(&mut h, "SA");
    assert_eq!(h.state().selection, doors[..4]);
    // A component's type is its family's: the desks, not the wardrobe of the same type name.
    key(&mut h, Key::Escape);
    click(&mut h, P2(2000.0, 2000.0));
    shortcut(&mut h, "SA");
    let desks: Vec<Id> = ids(&h, "component").into_iter().filter(|id| field(&h, *id, "family") == json!("Desk")).collect();
    assert_eq!(h.state().selection, desks);
    // A section shows what lies past its line: the north wall's doors, not the south wall's behind it.
    browse(&mut h, "Section 1");
    click(&mut h, P2(3000.0, 1000.0));
    assert_eq!(h.state().selection, [doors[2]], "the door the section shows there");
    shortcut(&mut h, "SA");
    assert_eq!(h.state().selection, doors[2..4]);
}

#[test]
fn ks_lists_every_shortcut_and_every_one_it_lists_works() {
    let mut h = app(BOX);
    shortcut(&mut h, "KS");
    for label in [
        "Create Similar",
        "CS",
        "Select All Instances",
        "SA",
        "CR",
        "WA",
        "KS",
        "ZF",
        "ZE",
        "ZA",
        "Demolish",
        "DW",
        "Select Pinned Elements",
        "PE",
    ] {
        assert!(h.query_by_label(label).is_some(), "{label}");
    }
    shortcut(&mut h, "WA");
    assert!(matches!(h.state().tool, Tool::Modify), "the dialog takes the keys while it's open");
    press(&mut h, "Close");
    assert!(h.query_by_label("Create Similar").is_none());
    // UN, as Revit's opens Project Units: the dialog with every kind of value.
    shortcut(&mut h, "UN");
    assert!(h.state().project_units.is_some(), "Project Units opens");
    press(&mut h, "OK");
    // Any two letters do something exactly when the dialog lists them, and it names each in every language.
    let listed: Vec<&str> = crate::shortcuts().iter().map(|(letters, _)| *letters).collect();
    // One key, one thing: a fixture's (the Plumbing Fixture's PX, once Explode's too) or an alias that a desktop key
    // takes first would be listed twice and reach only the first.
    let mut seen = std::collections::BTreeMap::new();
    for (letters, name) in crate::shortcuts() {
        if let Some(other) = seen.insert(letters, name) {
            assert_eq!(letters, "CL", "{letters} is both {other} and {name}");
        }
    }
    for a in 'A'..='Z' {
        for b in 'A'..='Z' {
            let mut app = BimApp::new(Session::new());
            app.typed = format!("{a}{b}");
            let project_shortcut = app.typed != "PE" && listed.contains(&app.typed.as_str());
            assert_eq!(app.shortcut(), project_shortcut, "{a}{b}");
        }
    }
    use crate::lang::Lang;
    // Names the catalogs don't have yet: KS shows them in English until a translator gives them, as any missing translation.
    let awaiting = [
        "Graphic Display Options",
        "Pin",
        "Unpin",
        "Select Pinned Elements",
        "Duct",
        "Down Conductor",
        "Earthing Conductor",
        "Cabling",
        "Filled Region",
        "Detail Line",
        "Join into Polyline",
        "Explode Polyline",
        "Wall Footing",
        "Co-Work",
        "Building Codes",
        "Code Check",
        "Convert to Sketch",
        "Separate Storeys",
        "Curtain Grid",
        "Add/Remove Segments",
        "Replace Panel with Wall",
        "Player",
        "Run Script",
        "New Script",
        "Underlay Settings",
        "Room Separator",
        "Shaft Opening",
        "Plant Database",
    ];
    for (_, name) in crate::shortcuts().into_iter().filter(|(_, name)| !awaiting.contains(name)) {
        for l in [Lang::Portuguese, Lang::Spanish] {
            assert!(crate::lang::translated_in(l, name).is_some(), "{name} in {l:?}");
        }
    }
}

#[test]
fn manage_tab_opens_keyboard_shortcuts_dialog() {
    let mut h = app(BOX);
    // Wide enough that the Manage tab shows every panel unfolded.
    h.set_size(vec2(1800.0, 900.0));
    press(&mut h, "Manage");
    from_list(&mut h, "Settings", "Shortcuts");
    assert!(h.state().show_shortcuts);
    assert!(h.query_by_label("Import…").is_some());
    assert!(h.query_by_label("Export…").is_some());
    assert!(h.query_by_label("Help (Markdown)…").is_some());
    press(&mut h, "Close");
    assert!(!h.state().show_shortcuts);
}

#[test]
fn typed_3d_opens_the_3d_view() {
    let mut h = app(BOX);
    assert_ne!(h.state().sheet, Sheet::View3D);
    shortcut(&mut h, "3D");
    assert_eq!(h.state().sheet, Sheet::View3D);
}

#[test]
fn ma_gives_the_walls_selected_after_the_first_its_type_in_one_undo_step() {
    let mut h = app(BOX);
    let walls = ids(&h, "wall");
    h.state_mut().run("modify", json!({"id": walls[0], "type": "Exterior - 300mm"}));
    let types = |h: &Harness<BimApp>| [walls[0], walls[1], walls[2]].map(|id| field(h, id, "type"));
    assert_eq!(types(&h), [json!("Exterior - 300mm"), json!("Generic - 200mm"), json!("Generic - 200mm")]);
    // One selected: its type becomes the one the next wall takes, and nothing changes.
    h.state_mut().selection = vec![walls[0]];
    shortcut(&mut h, "MA");
    assert_eq!(h.state().types.get("wall").map(String::as_str), Some("Exterior - 300mm"));
    assert_eq!(types(&h)[1], json!("Generic - 200mm"));
    // Several: the others of its category take the first's type, in one step.
    h.state_mut().selection = vec![walls[0], walls[1], walls[2]];
    shortcut(&mut h, "MA");
    assert!(h.state().status.text.contains("Matched properties") && !h.state().status.error, "{}", h.state().status.text);
    assert_eq!(types(&h), ["Exterior - 300mm"; 3].map(|t| json!(t)));
    h.state_mut().run("undo", json!({}));
    assert_eq!(types(&h), [json!("Exterior - 300mm"), json!("Generic - 200mm"), json!("Generic - 200mm")]);
    // Nothing selected: it says so.
    h.state_mut().selection.clear();
    shortcut(&mut h, "MA");
    assert!(h.state().status.error);
}

#[test]
fn keys_for_tools_bimcraft_lacks_are_bound_to_nothing_rather_than_to_another_tool() {
    // RL is Revit's Reload Latest and SX its Snap to Points, so PyAddins' Reload is LS and its Stop XS.
    for keys in ["SU", "LI", "SF", "BR", "BS", "RN", "CV", "TF", "DA", "FD", "RL", "SX"] {
        let mut app = BimApp::new(Session::new());
        app.typed = keys.into();
        assert!(!app.shortcut(), "{keys}");
    }
}

#[test]
fn the_level_and_grid_tools_add_datums() {
    let mut h = app("");
    tool(&mut h, "Level");
    assert_eq!(h.get_by_label("Elevation").value().as_deref(), Some("6000"), "the Options Bar proposes the next elevation");
    press(&mut h, "Create");
    let levels = h.state().session.model.levels().iter().map(|(_, l)| (l.name.clone(), l.elevation)).collect::<Vec<_>>();
    assert_eq!(levels.last(), Some(&("Level 3".to_string(), 6000.0)));
    topmost(&mut h, "Level 3");
    // Undoing the level leaves its plan open on nothing: the browser falls back to the lowest.
    h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    h.run();
    assert_eq!(h.state().sheet, Sheet::Plan(100000));
    tool(&mut h, "Grid");
    click(&mut h, P2(-3000.0, -3000.0));
    click(&mut h, P2(-3000.0, 3000.0));
    let grid = ids(&h, "grid");
    assert_eq!(grid.len(), 1);
    assert_eq!((field(&h, grid[0], "start"), field(&h, grid[0], "end")), (json!([-3000.0, -3000.0]), json!([-3000.0, 3000.0])));
}

#[test]
fn saving_writes_the_project_and_exports_by_extension() {
    let mut h = app(SAMPLE);
    let dir = std::env::temp_dir().join(format!("bimcraft-ui-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    h.state_mut().session.execute("level", &json!({"elevation": 6000})).unwrap();
    assert!(h.state().dirty());
    let project = dir.join("house.bimcraft");
    assert!(h.state_mut().save_to(&project));
    assert!(!h.state().dirty() && h.state().session.path.as_deref() == Some(project.as_path()));
    for (name, starts) in [("house.ifc", &b"ISO-10303-21"[..]), ("scene.glb", b"glTF"), ("plan.png", b"\x89PNG"), ("plan.svg", b"<svg")] {
        assert!(h.state_mut().save_to(&dir.join(name)), "{name}: {}", h.state().status.text);
        assert!(std::fs::read(dir.join(name)).unwrap().starts_with(starts), "{name}");
    }
    assert_eq!(h.state().session.path.as_deref(), Some(project.as_path()), "exports leave the project's path alone");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A test's harness holds the window's state by value, some tests several of them, on a stack of 2 MB, and an unoptimized build
/// keeps a copy for each move: at 92 KB the export test below ran out of stack on Windows.
#[test]
fn the_windows_state_stays_small_enough_to_move_about_a_stack() {
    let size = std::mem::size_of::<BimApp>();
    assert!(size < 80_000, "BimApp is {size} bytes: put a large member of it in a Box");
}

#[test]
fn file_export_lists_export_publisher_and_print_set_in_both_profiles() {
    // One window after the other: each kept by value takes a good part of the test's stack, of which Windows is short.
    fn lists(name: &str, mut h: Harness<BimApp>) {
        press(&mut h, "File");
        // The submenu's label carries its arrow too.
        h.get_by_label_contains("Export").click();
        h.run();
        for item in ["Export…", "Publisher…", "Print Set…"] {
            // Export…'s label carries its shortcut too.
            assert!(h.query_all_by_label_contains(item).next().is_some(), "{name}: File > Export lists {item}");
        }
        // The exports that saved at once with the defaults are gone: the dialog and the Publisher write them.
        for gone in ["IFC…", "View as PNG…", "Plan as SVG…", "Sheets as PDF…", "3D Scene as glTF…", "Print Sets…"] {
            assert!(h.query_by_label(gone).is_none(), "{name}: File > Export no longer lists {gone}");
        }
    }
    lists("Rev", app(SAMPLE));
    lists("BIMCraft", bimcraft(SAMPLE));
}

#[test]
fn an_export_leaves_the_project_unsaved() {
    let mut h = app(SAMPLE);
    let dir = std::env::temp_dir().join(format!("bimcraft-ui-gltf-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    h.state_mut().session.execute("level", &json!({"elevation": 6000})).unwrap();
    assert!(h.state_mut().save_to(&dir.join("house.glb")), "{}", h.state().status.text);
    assert!(h.state().dirty() && h.state().session.path.is_none(), "the project is still unsaved");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn import_3d_model_brings_an_objs_objects_in_on_the_plans_level_selected_and_says_what_came_in() {
    let mut h = app("");
    let dir = std::env::temp_dir().join(format!("bimcraft-ui-mesh-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let obj = "o Table\nv 0 0 0\nv 1 0 0\nv 1 0 1\nv 0 0 1\nv 0 0.75 0\nf 1 2 3 4\nf 1 2 5\no Lamp\nv 2 0 0\nv 2.2 0 0\nv 2 1.5 0\nf 6 7 8\nl 1 2\n";
    std::fs::write(dir.join("room.obj"), obj).unwrap();
    press(&mut h, "Insert");
    assert!(h.query_by_label("Import 3D Model").is_some(), "Insert > Import lists it");
    h.state_mut().import_mesh_path(dir.join("room.obj"));
    h.run();
    let st = h.state();
    assert_eq!(st.selection.len(), 2, "{}", st.status.text);
    assert!(st.session.model.families.contains_key("Table") && st.session.model.families.contains_key("Lamp"));
    assert!(st.status.text.contains("2 objects") && st.status.text.contains("1 lines and points"), "{}", st.status.text);
    // One undo step.
    assert_eq!(st.session.history().last().copied(), Some("Import Mesh"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn new_opens_another_project_beside_unsaved_work_without_dropping_it() {
    let mut h = app("");
    let first = h.state().project_seq;
    h.state_mut().session.execute("wall", &json!({"points": [[0, 0], [4000, 0]]})).unwrap();
    // Menu items read out their shortcut too: "New Ctrl+N".
    let new = |h: &mut Harness<BimApp>| new_project(h);
    new(&mut h);
    assert!(walls(&h).is_empty(), "the new project is in front");
    assert_eq!(h.state().project_count(), 2, "the unsaved one stayed open");
    assert!(h.state_mut().switch_project_uid(first));
    assert_eq!(walls(&h).len(), 1, "and its work is still there");
}

#[test]
fn the_ribbon_has_revit_tabs_and_a_contextual_tab_for_the_tool_or_selection() {
    let mut h = wide(SAMPLE);
    for label in ["File", "Architecture", "View", "Wall"] {
        assert!(h.query_by_label(label).is_some(), "{label}");
    }
    assert_eq!(h.query_all_by_label("Modify").count(), 2, "the Modify tab, and the Modify tool on Architecture");
    tool(&mut h, "Wall");
    assert!(h.query_by_label("Modify | Place Wall").is_some());
    assert!(h.query_by_label("Wall").is_none(), "the contextual tab took the ribbon");
    key(&mut h, Key::Escape);
    assert!(h.query_by_label("Modify | Place Wall").is_none(), "gone with the tool");
    assert!(h.query_by_label("Wall").is_some(), "back on Architecture");
    let walls_before = ids(&h, "wall").len();
    click(&mut h, P2(10000.0, 2000.0));
    assert!(h.query_by_label("Modify | Walls").is_some());
    press(&mut h, "Delete");
    assert_eq!(ids(&h, "wall").len(), walls_before - 1, "the contextual tab's Delete");
    press(&mut h, "View");
    for label in ["Thin Lines", "Schedules", "Close Inactive", "User Interface"] {
        assert!(h.query_by_label(label).is_some(), "{label}");
    }
}

#[test]
fn the_type_selector_and_edit_type_change_types_as_in_revit() {
    let mut h = app(BOX);
    let wall = ids(&h, "wall")[0];
    click(&mut h, P2(4000.0, 0.0));
    assert_eq!(h.state().selection, [wall]);
    press(&mut h, "Type Selector");
    press(&mut h, "Exterior - 300mm");
    assert_eq!(field(&h, wall, "type"), json!("Exterior - 300mm"));
    // Edit Type changes the type, so every wall of it.
    press(&mut h, "Edit Type");
    type_into(&mut h, "Width", "350");
    press(&mut h, "OK");
    assert_eq!(h.state().session.model.types.wall.get("Exterior - 300mm").map(|t| t.thickness), Some(350.0));
    // Duplicate makes a new type, and OK puts the selected wall on it.
    press(&mut h, "Edit Type");
    press(&mut h, "Duplicate…");
    type_into(&mut h, "New type", "Party - 250mm");
    press(&mut h, "Create");
    type_into(&mut h, "Width", "250");
    press(&mut h, "OK");
    assert_eq!(h.state().session.model.types.wall.get("Party - 250mm").map(|t| t.thickness), Some(250.0));
    assert_eq!(field(&h, wall, "type"), json!("Party - 250mm"));
    // With a tool on, the Type Selector picks the type of what it places.
    key(&mut h, Key::Escape);
    tool(&mut h, "Door");
    press(&mut h, "Type Selector");
    press(&mut h, "Single 800 x 2100");
    click(&mut h, P2(2000.0, 0.0));
    let door = ids(&h, "door");
    assert_eq!(field(&h, door[0], "type"), json!("Single 800 x 2100"));
}

#[test]
fn the_options_bar_sets_the_wall_height_and_chain() {
    let mut h = app("");
    tool(&mut h, "Wall");
    h.get_by_role_and_label(Role::ComboBox, "Height:").click();
    h.run();
    press(&mut h, "Unconnected");
    // Unconnected, a field for the height comes next to the drop-down.
    assert_eq!(h.get_by_role_and_label(Role::TextInput, "Height:").value().as_deref(), Some("3000"));
    h.get_by_role_and_label(Role::TextInput, "Height:").focus();
    h.run();
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    h.get_by_role_and_label(Role::TextInput, "Height:").type_text("2500");
    h.run();
    press(&mut h, "Chain");
    click(&mut h, P2(0.0, 0.0));
    click(&mut h, P2(4000.0, 0.0));
    let wall = ids(&h, "wall");
    assert_eq!(wall.len(), 1, "without Chain, two clicks make a wall");
    assert_eq!((field(&h, wall[0], "top_level"), field(&h, wall[0], "height")), (json!(null), json!(2500.0)));
    click(&mut h, P2(0.0, 3000.0));
    click(&mut h, P2(4000.0, 3000.0));
    assert_eq!(ids(&h, "wall").len(), 2, "and the next two another");
}

#[test]
fn views_open_in_tabs_that_switch_and_close() {
    let mut h = app(SAMPLE);
    topmost(&mut h, "Level 2");
    browse(&mut h, "Room Schedule");
    assert_eq!(h.state().sheet, Sheet::Schedule("room"));
    topmost(&mut h, "Level 1");
    assert_eq!(h.state().sheet, Sheet::Plan(100000));
    press(&mut h, "Close Room Schedule");
    assert!(h.query_by_label("Close Room Schedule").is_none());
    press(&mut h, "View");
    press(&mut h, "Close Inactive");
    assert!(h.query_by_label("Close Level 2").is_none(), "only the active view stays open");
    assert!(h.query_by_label("Close Level 1").is_none(), "and the last view can't close");
    assert_eq!(h.state().sheet, Sheet::Plan(100000));
}

#[test]
fn ctrl_adds_shift_takes_away_and_tab_reaches_what_is_underneath() {
    let mut h = app(SAMPLE);
    let door = find(&h, |e| matches!(e, Element::Door(o) if o.mark == "1"));
    let window = find(&h, |e| matches!(e, Element::Window(o) if o.mark == "1"));
    // The south wall: drawn clockwise, it runs west.
    let wall = find(&h, |e| matches!(e, Element::Wall(w) if w.start == P2(10000.0, 0.0) && w.end == P2(0.0, 0.0)));
    click(&mut h, P2(2000.0, 0.0));
    click_with(&mut h, P2(4300.0, 0.0), Modifiers::COMMAND);
    assert_eq!(h.state().selection, [door, window]);
    assert!(h.query_by_label("Modify | Multi-Select").is_some(), "a door and a window: two categories");
    click_with(&mut h, P2(2000.0, 0.0), Modifiers::SHIFT);
    assert_eq!(h.state().selection, [window]);
    // Over the door, Tab moves on to the wall it's in, and a click takes that.
    h.hover_at(h.state().screen(P2(2000.0, 0.0)));
    h.run();
    key(&mut h, Key::Tab);
    click(&mut h, P2(2000.0, 0.0));
    assert_eq!(h.state().selection, [wall]);
}

#[test]
fn dragging_across_empty_floor_selects_by_window_or_crossing() {
    let mut h = app(SAMPLE);
    let window = find(&h, |e| matches!(e, Element::Window(o) if o.type_name == "Fixed 600 x 900"));
    // The east wall: drawn clockwise, it runs south.
    let wall = find(&h, |e| matches!(e, Element::Wall(w) if w.start == P2(10000.0, 7000.0) && w.end == P2(10000.0, 0.0)));
    let tag = find(&h, |e| matches!(e, Element::Tag(t) if t.host == gid(&h, window)));
    // Left to right: what's wholly inside, the window and its tag. (From empty floor, clear of the
    // Bedroom's tag and the dimension at x = 10900.)
    drag(&mut h, P2(9400.0, 4200.0), P2(11400.0, 6000.0));
    assert_eq!(h.state().selection, [window, tag]);
    // Right to left: what it crosses too.
    drag(&mut h, P2(11400.0, 6000.0), P2(9400.0, 4200.0));
    let sel = &h.state().selection;
    assert!(sel.contains(&window) && sel.contains(&wall), "{sel:?}");
}

#[test]
fn dragging_a_wall_corner_snaps_to_another_wall_corner() {
    let mut h = app("wall {\"points\": [[0,0],[8000,0]]}\ngrid {\"start\": [9000,6000], \"end\": [9000,7000]}");
    let from = h.state().screen(P2(7980.0, 10.0));
    let to = h.state().screen(P2(8990.0, 5990.0));
    drag_screen(&mut h, from, to, PointerButton::Primary);
    assert!(walls(&h).contains(&(P2(1000.0, 6000.0), P2(9000.0, 6000.0))), "{:?}", walls(&h));
    assert_eq!(h.state().session.history().last(), Some(&"Move"));
}

#[test]
fn dragging_a_wall_moves_it_and_the_walls_and_room_around_follow() {
    let mut h = app(&format!("{BOX}\nroom {{\"point\": [2000, 3000]}}"));
    let room = ids(&h, "room")[0];
    drag(&mut h, P2(8000.0, 3000.0), P2(9000.0, 3000.0));
    assert_eq!(walls(&h)[1], (P2(9000.0, 0.0), P2(9000.0, 6000.0)));
    assert_eq!(walls(&h)[0], (P2(0.0, 0.0), P2(9000.0, 0.0)), "the corner went along");
    assert_eq!(field(&h, room, "area_m2"), json!(54.0));
    assert_eq!(h.state().session.history().last(), Some(&"Move"));
}

/// A typed distance is where the click commits, for Move and Copy too: the pointer 6000 away moves the door 1000, and the
/// number is spent for the next gesture.
#[test]
fn a_typed_distance_moves_and_copies_by_it_when_clicked() {
    let mut h = app(&format!("{BOX}\ndoor {{\"at\": [2000, 0]}}"));
    let door = ids(&h, "door")[0];
    click(&mut h, P2(2000.0, 0.0));
    press(&mut h, "Move");
    click(&mut h, P2(2000.0, 0.0));
    hover(&mut h, P2(8000.0, 0.0));
    h.event(Event::Text("1000".into()));
    h.run();
    click(&mut h, P2(8000.0, 0.0));
    assert_eq!(field(&h, door, "at"), json!([3000.0, 0.0]), "moved by the typed 1000, not the 6000 under the pointer");
    assert!(h.state().typed_length.is_empty(), "the number is spent");
    press(&mut h, "Copy");
    click(&mut h, P2(3000.0, 0.0));
    hover(&mut h, P2(9000.0, 0.0));
    h.event(Event::Text("1000".into()));
    h.run();
    click(&mut h, P2(9000.0, 0.0));
    let doors = ids(&h, "door");
    assert_eq!(doors.len(), 2);
    assert_eq!(field(&h, doors[1], "at"), json!([4000.0, 0.0]), "copied by the typed 1000");
    assert!(h.state().typed_length.is_empty());
}

#[test]
fn move_and_copy_take_a_base_point_and_a_destination() {
    let mut h = app(&format!("{BOX}\ndoor {{\"at\": [2000, 0]}}"));
    let door = ids(&h, "door")[0];
    click(&mut h, P2(2000.0, 0.0));
    press(&mut h, "Move");
    click(&mut h, P2(2000.0, 0.0));
    click(&mut h, P2(3000.0, 0.0));
    assert_eq!(field(&h, door, "at"), json!([3000.0, 0.0]));
    assert_eq!(h.state().selection, [door], "what moved stays selected");
    press(&mut h, "Copy");
    click(&mut h, P2(3000.0, 0.0));
    click(&mut h, P2(6000.0, 0.0));
    let doors = ids(&h, "door");
    assert_eq!(doors.len(), 2);
    assert_eq!(field(&h, doors[1], "at"), json!([6000.0, 0.0]));
    assert_eq!(h.state().selection, [doors[1]], "the copy is selected, as in Revit");
}

#[test]
fn typing_a_length_puts_the_next_point_that_far_toward_the_cursor() {
    let mut h = app("");
    tool(&mut h, "Wall");
    click(&mut h, P2(0.0, 0.0));
    // A cursor a degree off horizontal: the length goes along the horizontal.
    h.hover_at(h.state().screen(P2(1000.0, 20.0)));
    h.run();
    h.event(Event::Text("4500".into()));
    h.run();
    key(&mut h, Key::Enter);
    key(&mut h, Key::Enter);
    assert_eq!(walls(&h), [(P2(0.0, 0.0), P2(4500.0, 0.0))]);
}

#[test]
fn a_selected_walls_temporary_dimension_sets_its_length() {
    let mut h = app(BOX);
    click(&mut h, P2(4000.0, 0.0));
    // Between the faces of the walls joined to it, 200 thick: 7800 of its 8000.
    h.get_by_label("Temporary dimension 7800").click();
    h.run();
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    h.event(Event::Text("8800".into()));
    h.run();
    key(&mut h, Key::Enter);
    // Both ends of the south wall are joined: both move evenly, and the walls joined there follow.
    assert_eq!(walls(&h)[0], (P2(-500.0, 0.0), P2(8500.0, 0.0)));
    assert_eq!(walls(&h)[1].0, P2(8500.0, 0.0), "the wall joined at that end followed");
    assert_eq!(walls(&h)[3].1, P2(-500.0, 0.0), "the wall joined at the other end followed too");
}

#[test]
fn a_selected_walls_temporary_dimension_to_a_parallel_wall_moves_it() {
    let mut h = app(&format!("{BOX}\nwall {{\"points\": [[0, 2500], [8000, 2500]], \"type\": \"Interior - 100mm\"}}"));
    let mid = ids(&h, "wall")[4];
    click(&mut h, P2(4000.0, 2500.0));
    assert_eq!(h.state().selection, [mid]);
    // Between the faces, square to it: 2500 to the south wall less 100 and 50, 3500 to the north one less the same.
    assert!(h.query_by_label("Temporary dimension 3350").is_some());
    retype_dimension(&mut h, "2350", "2650");
    assert_eq!((field(&h, mid, "start"), field(&h, mid, "end")), (json!([0.0, 2800.0]), json!([8000.0, 2800.0])));
    assert!(h.query_by_label("Temporary dimension 3050").is_some(), "the other side follows");
}

/// Whether the selection shows a temporary dimension of `n`.
fn reads(h: &Harness<BimApp>, n: &str) -> bool {
    h.query_all_by_label(&format!("Temporary dimension {n}")).next().is_some()
}

/// Where the grip of witness line `n` is, on reference `at`: 1 and 2 are the left dimension's, its own end then the far one, 3
/// and 4 the right one's.
fn witness(h: &Harness<BimApp>, n: usize, at: &str) -> Pos2 {
    h.get_by_label(&format!("Witness line {n}: {at}")).rect().center()
}

/// Presses the grip of witness line `n` and drags it to `to`, the button still down.
fn take_witness(h: &mut Harness<BimApp>, n: usize, at: &str, to: P2) {
    let (from, to) = (witness(h, n, at), h.state().screen(to));
    h.hover_at(from);
    h.run();
    h.event(Event::PointerButton { pos: from, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE });
    h.run();
    for t in [0.25, 0.5, 0.75, 1.0] {
        h.hover_at(from + (to - from) * t);
        h.run();
    }
}

fn let_go(h: &mut Harness<BimApp>, at: P2) {
    let pos = h.state().screen(at);
    h.event(Event::PointerButton { pos, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE });
    h.run();
}

/// Upright walls at x 0, 3000 and 8000 between two level ones, all 100 thick, and grid A along the middle one.
const THREE: &str = r#"wall {"points": [[0,0],[8000,0]], "type": "Interior - 100mm"}
wall {"points": [[0,6000],[8000,6000]], "type": "Interior - 100mm"}
wall {"points": [[0,0],[0,6000]], "type": "Interior - 100mm"}
wall {"points": [[3000,0],[3000,6000]], "type": "Interior - 100mm"}
wall {"points": [[8000,0],[8000,6000]], "type": "Interior - 100mm"}
grid {"name": "A", "start": [3000,-1000], "end": [3000,7000]}"#;

/// [`THREE`] with its middle wall selected, by its body clear of the grid's line.
fn three() -> (Harness<'static, BimApp>, Id) {
    let mut h = app(THREE);
    let mid = ids(&h, "wall")[3];
    h.state_mut().selection = vec![mid];
    h.run();
    (h, mid)
}

#[test]
fn a_walls_four_witness_grips_go_through_its_faces_by_clicks_and_change_nothing() {
    let (mut h, mid) = three();
    let steps = h.state().session.history().len();
    assert!(reads(&h, "2900") && reads(&h, "4900"), "clear, though a grid runs along it");
    let spots: Vec<Pos2> = (1..=4).map(|n| witness(&h, n, "Wall Face")).collect();
    for (i, a) in spots.iter().enumerate() {
        assert!(spots.iter().skip(i + 1).all(|b| a.distance(*b) > 12.0), "{spots:?}");
    }
    let hit = |h: &mut Harness<BimApp>, n: usize, at: &str| {
        let pos = witness(h, n, at);
        h.hover_at(pos);
        h.run();
        for pressed in [true, false] {
            h.event(Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE });
        }
        h.run();
    };
    for (n, was, other, next) in [
        (1, "Wall Face", "4900", "2950"),
        (1, "Wall Centreline", "4900", "2900"),
        (2, "Wall Face", "4900", "2950"),
        (2, "Wall Centreline", "4900", "3000"),
        (2, "Wall Face", "4900", "2900"),
        (3, "Wall Face", "2900", "4950"),
        (4, "Wall Face", "2900", "5000"),
    ] {
        hit(&mut h, n, was);
        assert!(reads(&h, next) && reads(&h, other), "{n} from {was}: {next}");
    }
    assert_eq!(h.state().selection, [mid], "a grip keeps the selection");
    assert_eq!(h.state().session.history().len(), steps, "and changes nothing in the project");
    // Let go of and selected again, it opens where each side's ends were last put: the west's on faces, the east's on centre lines.
    h.state_mut().selection.clear();
    h.run();
    h.state_mut().selection = vec![mid];
    h.run();
    assert!(reads(&h, "2900") && reads(&h, "5000"));
}

#[test]
fn a_walls_witness_lines_open_where_they_were_last_put_in_the_next_session_too() {
    let dir = tempfile::tempdir().unwrap();
    let settings = dir.path().join("settings.json");
    std::fs::write(&settings, "{}").unwrap();
    let select = |h: &mut Harness<BimApp>, wall: usize| {
        h.state_mut().selection = vec![ids(h, "wall")[wall]];
        h.run();
    };
    let mut h = rooms(4);
    h.state_mut().use_settings(settings.clone());
    h.run();
    // Up the middle: an end of its length to the outer wall's centre line, both faces of a wall between to its own; the rest stay.
    h.get_by_label("Length witness line 1: Wall Face").click();
    h.run();
    by_wall_between(&mut h, true);
    h.get_by_label("Length witness line 2: Wall Face").click();
    h.run();
    assert!(reads(&h, "4000") && reads(&h, "2900") && reads(&h, "3350"), "what is picked is that end's alone");
    // The wall square to it, then: its length opens on the centre line at that end alone, 5850 between the faces.
    select(&mut h, 5);
    assert!(reads(&h, "5900"), "its length");
    assert!(reads(&h, "3850") && reads(&h, "2850"), "the ones across it are another kind of end");
    h.get_by_label("Witness line 2: Wall Face").click();
    h.run();
    select(&mut h, 6);
    assert!(reads(&h, "3450") && reads(&h, "3350"), "north, to the outer wall's centre line as last put there; south, to its face");
    let kept: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&settings).unwrap()).unwrap();
    assert_eq!(
        kept["witness_lines"],
        json!({"wall": {"own": ["near", "near"], "far": ["centre", "near"], "end": [["near", "centre"], ["near", "near"]], "between": "centre"}}),
        "{kept}"
    );
    let mut again = app(ROOMS);
    again.state_mut().use_settings(settings);
    select(&mut again, 6);
    assert!(reads(&again, "3450") && reads(&again, "3950"));
}

#[test]
fn a_setting_opens_a_selected_walls_dimensions_on_location_lines_and_is_kept() {
    let dir = tempfile::tempdir().unwrap();
    let settings = dir.path().join("settings.json");
    std::fs::write(&settings, "{}").unwrap();
    let mut h = app(r#"wall {"points": [[0,0],[6000,0]], "type": "Interior - 100mm"}
wall {"points": [[0,3000],[6000,3000]], "type": "Interior - 100mm", "location": "exterior-finish"}"#);
    h.state_mut().use_settings(settings.clone());
    h.state_mut().selection = vec![ids(&h, "wall")[0]];
    h.run();
    assert!(reads(&h, "2850"), "between the faces");
    h.state_mut().settings_page = Some(crate::settings::Page::Interface);
    h.run();
    let label = "Measure a selected wall from its location line";
    h.get_by_role_and_label(Role::CheckBox, label).scroll_to_me();
    h.run();
    h.get_by_role_and_label(Role::CheckBox, label).click();
    h.run();
    press(&mut h, "Close");
    h.state_mut().selection = vec![ids(&h, "wall")[0]];
    h.run();
    assert!(reads(&h, "3000") && !reads(&h, "2850"), "from the one's centre line to the other's exterior face");
    // The setting is the user's, for any project and the next session.
    let kept: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&settings).unwrap()).unwrap();
    assert_eq!(kept["witness_lines"]["wall"]["location_lines"], json!(true), "{kept}");
}

#[test]
fn a_witness_line_goes_on_to_a_walls_core_and_a_permanent_dimension_from_it_measures_to_the_core() {
    // The second wall's south face is 2850 from the first's, its core 10 farther; the third is all core.
    let mut h = app(
        r#"type {"category": "wall", "name": "Cored", "layers": [{"function": "finish", "thickness": 100}, {"function": "structure", "thickness": 190}, {"function": "finish", "thickness": 10}]}
wall {"points": [[0,0],[6000,0]], "type": "Interior - 100mm"}
wall {"points": [[0,3050],[6000,3050]], "type": "Cored"}
wall {"points": [[0,-3000],[6000,-3000]], "type": "Interior - 100mm"}"#,
    );
    let walls = ids(&h, "wall");
    h.state_mut().selection = vec![walls[0]];
    h.run();
    assert!(reads(&h, "2850") && reads(&h, "2900"));
    h.get_by_label("Witness line 2: Wall Face").click();
    h.run();
    assert!(reads(&h, "2860"), "the core's face comes after the finish");
    witness(&h, 2, "Core Face");
    assert_eq!(permanent(&mut h, "2860", "Make Dimension Permanent: 2860"), json!([2860.0]));
    let made = ids(&h, "dimension")[0];
    assert_eq!(field(&h, made, "refs")[1]["face"], json!("core-right"));
    // From the third wall, the first has no core of its own to go to: its face.
    h.state_mut().selection = vec![walls[2]];
    h.run();
    assert!(reads(&h, "2900"));
    // The cored wall's own grip goes through all five, with nothing on its other side.
    h.state_mut().selection = vec![walls[1]];
    h.run();
    for (n, next) in [("Wall Face", "Core Face"), ("Core Face", "Wall Centreline"), ("Wall Centreline", "Core Face")] {
        let at = h.query_all(egui_kittest::kittest::By::new().label_contains("Witness line ")).filter_map(|x| x.accesskit_node().label());
        let at: Vec<String> = at.filter(|l| l.ends_with(n)).collect();
        h.get_by_label(at.first().unwrap_or_else(|| panic!("no {n}"))).click();
        h.run();
        let number = at[0].split(':').next().unwrap().to_string();
        assert!(h.query_by_label(&format!("{number}: {next}")).is_some(), "{n} to {next}");
    }
}

#[test]
fn a_dimension_made_permanent_stands_clear_of_the_wall_and_isnt_said_twice() {
    for zoomed in [false, true] {
        for wall in [4, 5, 6, 0] {
            let mut h = rooms(wall);
            if zoomed {
                h.set_size(vec2(1600.0, 1000.0));
                h.run();
                press(&mut h, "Zoom to Fit");
            }
            // Each number once: made permanent it isn't temporary any more, unless it is one to type.
            let shown = |h: &Harness<BimApp>| -> Vec<String> {
                h.query_all(egui_kittest::kittest::By::new().label_contains("Temporary dimension "))
                    .filter_map(|x| x.accesskit_node().label().or_else(|| x.accesskit_node().value()))
                    .collect()
            };
            let mut all: Vec<String> =
                shown(&h).iter().filter_map(|l| l.strip_prefix("Temporary dimension ").map(str::to_string)).collect();
            all.sort();
            all.dedup();
            for n in all {
                let name = if h.query_by_label("Make Dimension Permanent").is_some()
                    && !h.query_all_by_label(&format!("Make Dimension Permanent: {n}")).any(|_| true)
                {
                    "Make Dimension Permanent".to_string()
                } else {
                    format!("Make Dimension Permanent: {n}")
                };
                let before = shown(&h).len();
                permanent(&mut h, &n, &name);
                // Off the button, where a broken length shows its whole.
                h.hover_at(pos2(5.0, 5.0));
                h.run();
                assert!(shown(&h).len() < before || wall == 0, "{n} of wall {wall} is said twice");
            }
            let m = h.state().session.model.clone();
            for d in ids(&h, "dimension") {
                let dim = dimensions::dimension(&h, d);
                let (n, at) = m.stations(&dim);
                for pair in at.windows(2) {
                    // Its number, 2.5 mm high 1 mm off its line at 1 : 100, four figures long.
                    let middle = dim.at + n * ((pair[0].0 + pair[1].0) / 2.0);
                    for along in [-250.0, 0.0, 250.0] {
                        for up in [0.0, 100.0, 225.0, 350.0] {
                            let p = middle + n * along + n.perp() * up;
                            if pair[1].0 - pair[0].0 < 600.0 {
                                continue;
                            }
                            for w in ids(&h, "wall") {
                                let wall = m.wall(w).unwrap();
                                let off = bimcraft_core::geom::dist_to_segment(p, wall.start, wall.end);
                                assert!(off > m.thickness(wall) / 2.0, "dimension at {:?} lies on wall {w}: {off}", dim.at);
                            }
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn a_witness_grip_dragged_to_another_reference_keeps_it_through_a_typed_length_undo_and_redo() {
    let (mut h, mid) = three();
    let steps = h.state().session.history().len();
    // The left dimension's far grip, from the west wall to the east wall's far face: 8050 less 2950, from its west face.
    take_witness(&mut h, 2, "Wall Face", P2(8060.0, 1500.0));
    assert!(reads(&h, "5100"), "seen before it is let go");
    let_go(&mut h, P2(8060.0, 1500.0));
    assert!(reads(&h, "5100"));
    assert_eq!((h.state().selection.clone(), h.state().session.history().len()), (vec![mid], steps));
    retype_dimension(&mut h, "5100", "4100");
    assert_eq!(field(&h, mid, "start"), json!([4000.0, 0.0]));
    assert!(reads(&h, "4100") && reads(&h, "3900"), "both follow, and what was picked stays");
    let grid = ids(&h, "grid")[0];
    assert_eq!(field(&h, grid, "start"), json!([3000.0, -1000.0]), "what it is measured to stays");
    h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    h.run();
    assert_eq!(field(&h, mid, "start"), json!([3000.0, 0.0]));
    assert!(reads(&h, "5100") && reads(&h, "4900"));
    h.key_press_modifiers(Modifiers::COMMAND, Key::Y);
    h.run();
    assert_eq!(field(&h, mid, "start"), json!([4000.0, 0.0]));
    assert!(reads(&h, "4100"));
    // Let go in the open, and dropped by Esc, it stays where it was.
    take_witness(&mut h, 2, "Wall Face", P2(6000.0, 1500.0));
    let_go(&mut h, P2(6000.0, 1500.0));
    assert!(reads(&h, "4100"));
    take_witness(&mut h, 2, "Wall Face", P2(0.0, 1500.0));
    key(&mut h, Key::Escape);
    let_go(&mut h, P2(0.0, 1500.0));
    assert!(reads(&h, "4100"));
    assert_eq!(h.state().selection, [mid]);
}

#[test]
fn a_witness_grip_dragged_onto_a_wall_takes_the_line_prefer_names_and_tab_the_others() {
    use bimcraft_core::dims::Prefer;
    for (prefer, at, says) in [(Prefer::WallCentrelines, "Wall Centreline", "5050"), (Prefer::WallFaces, "Wall Face", "5100")] {
        let (mut h, _) = three();
        h.state_mut().dim_prefer = prefer;
        h.run();
        assert!(h.query_by_label("Prefer:").is_some(), "the Options Bar has it with a wall selected");
        // Over the east wall's far face, whichever it takes.
        take_witness(&mut h, 2, "Wall Face", P2(8045.0, 1500.0));
        assert!(h.query_by_label(&format!("Witness line 2: {at}")).is_some() && reads(&h, says), "{prefer:?}");
        key(&mut h, Key::Tab);
        assert!(!reads(&h, says), "{prefer:?}: Tab goes on to another of its lines");
        let_go(&mut h, P2(8045.0, 1500.0));
        assert!(!reads(&h, says));
        // What is picked last is where the next wall opens, whatever Prefer names: that is for a drag alone.
        assert_eq!(h.state().dim_prefer, prefer);
    }
}

#[test]
fn a_wall_moved_off_its_grid_is_measured_on_both_sides_to_what_it_was_till_it_is_selected_again() {
    let (mut h, mid) = three();
    assert!(reads(&h, "2900") && reads(&h, "4900"));
    retype_dimension(&mut h, "4900", "4000");
    assert_eq!(field(&h, mid, "start"), json!([3900.0, 0.0]));
    assert!(reads(&h, "3800") && !reads(&h, "850"), "to the west wall still, not to the grid the wall was on");
    h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    h.run();
    assert!(reads(&h, "2900") && reads(&h, "4900"));
    h.key_press_modifiers(Modifiers::COMMAND, Key::Y);
    h.run();
    assert!(reads(&h, "3800") && reads(&h, "4000"));
    // Selected again, it opens to the wall next to it, not to the grid nearer to it.
    for selection in [vec![], vec![mid]] {
        h.state_mut().selection = selection;
        h.run();
    }
    assert!(reads(&h, "3800") && !reads(&h, "850") && reads(&h, "4000"));
}

#[test]
fn a_witness_line_put_on_a_grid_leaves_it_by_a_drag_near_a_wall_and_by_a_click() {
    let (mut h, _) = three();
    retype_dimension(&mut h, "4900", "2900");
    // The wall is 2000 off its grid. Its left dimension's far end to the grid, and back to the west wall by a drag let go near it.
    take_witness(&mut h, 2, "Wall Face", P2(3000.0, 1500.0));
    let_go(&mut h, P2(3000.0, 1500.0));
    assert!(h.query_by_label("Witness line 2: Grid A").is_some() && reads(&h, "1950"));
    let near = 20_000.0 / f64::from(h.state().screen(P2(1000.0, 0.0)).x - h.state().screen(P2(0.0, 0.0)).x);
    take_witness(&mut h, 2, "Grid A", P2(50.0 + near, 1500.0));
    assert!(reads(&h, "4900"), "caught near the wall, before it is over it");
    let_go(&mut h, P2(50.0 + near, 1500.0));
    assert!(reads(&h, "4900"));
    // Again, and by a click.
    take_witness(&mut h, 2, "Wall Face", P2(3000.0, 1500.0));
    let_go(&mut h, P2(3000.0, 1500.0));
    h.get_by_label("Witness line 2: Grid A").click();
    h.run();
    assert!(reads(&h, "4900"));
}

#[test]
fn tab_takes_a_dragged_witness_line_from_a_wall_to_the_grid_that_lies_on_it() {
    let mut h = app(THREE);
    h.state_mut().dim_prefer = bimcraft_core::dims::Prefer::WallCentrelines;
    let west = ids(&h, "wall")[2];
    h.state_mut().selection = vec![west];
    h.run();
    // To the middle wall from the west one, drawn up the page: its right dimension.
    take_witness(&mut h, 4, "Wall Face", P2(3000.0, 1500.0));
    assert!(h.query_by_label("Witness line 4: Wall Centreline").is_some(), "the wall first");
    key(&mut h, Key::Tab);
    assert!(h.query_by_label("Witness line 4: Grid A").is_some());
    let_go(&mut h, P2(3000.0, 1500.0));
    assert!(h.query_by_label("Witness line 4: Grid A").is_some() && reads(&h, "2950"));
}

#[test]
fn a_wall_on_a_grid_is_zero_from_it_once_that_is_picked_and_a_typed_length_takes_it_off() {
    let (mut h, mid) = three();
    // Its left dimension, to the grid under it, from its centre line.
    take_witness(&mut h, 2, "Wall Face", P2(3000.0, 1500.0));
    assert!(h.query_by_label("Witness line 2: Grid A").is_some(), "the wall itself is no reference for its far end");
    let_go(&mut h, P2(3000.0, 1500.0));
    assert!(reads(&h, "50"));
    h.get_by_label("Witness line 1: Wall Face").click();
    h.run();
    assert!(reads(&h, "0") && reads(&h, "4900"));
    retype_dimension(&mut h, "0", "100");
    // The dimension was the one to its left, which is west: the grid is now 100 west of it.
    assert_eq!(field(&h, mid, "start"), json!([3100.0, 0.0]));
    assert!(reads(&h, "100") && reads(&h, "4800"));
    retype_dimension(&mut h, "100", "0");
    assert_eq!(field(&h, mid, "start"), json!([3000.0, 0.0]), "and back onto it");
    assert!(reads(&h, "0"));
}

/// A house of 200 thick walls, 10000 by 7000, its rooms' walls 100: one up the middle at x 6000, met from the west at 4000 and
/// from the east at 3500.
const ROOMS: &str = r#"wall {"points": [[0,0],[10000,0],[10000,7000],[0,7000]], "closed": true}
wall {"points": [[6000,0],[6000,7000]], "type": "Interior - 100mm"}
wall {"points": [[0,4000],[6000,4000]], "type": "Interior - 100mm"}
wall {"points": [[6000,3500],[10000,3500]], "type": "Interior - 100mm"}"#;

fn rooms(wall: usize) -> Harness<'static, BimApp> {
    let mut h = app(ROOMS);
    let id = ids(&h, "wall")[wall];
    h.state_mut().selection = vec![id];
    h.run();
    h
}

/// Rests the pointer where a wall meets the one up the middle of [`ROOMS`], from the west or the east: its grip shows.
fn by_wall_between(h: &mut Harness<BimApp>, west: bool) {
    let at = h.state().screen(if west { P2(5700.0, 4000.0) } else { P2(6300.0, 3500.0) });
    h.hover_at(at);
    h.run();
}

/// Hovers the number `n` and presses the button under it named `name`; what the dimension it makes says.
fn permanent(h: &mut Harness<BimApp>, n: &str, name: &str) -> serde_json::Value {
    let number = h.query_all_by_label(&format!("Temporary dimension {n}")).next().map(|x| x.rect().center());
    h.hover_at(number.unwrap_or_else(|| panic!("no {n}")));
    h.run();
    let was = ids(h, "dimension");
    let pos = h.query_all_by_label(name).next().unwrap_or_else(|| panic!("no {name}")).rect().center();
    h.hover_at(pos);
    h.run();
    for pressed in [true, false] {
        h.event(Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE });
    }
    h.run();
    let made: Vec<Id> = ids(h, "dimension").into_iter().filter(|d| !was.contains(d)).collect();
    assert_eq!(made.len(), 1, "{name}: {}", h.state().status.text);
    let d = dimensions::dimension(h, made[0]);
    assert!(d.locked.is_empty() && !d.equal, "it holds nothing");
    field(h, made[0], "values")
}

#[test]
fn a_walls_length_shows_the_rooms_on_either_side_and_its_grips_stop_at_a_middle_walls_centre_line() {
    let mut h = rooms(4);
    for n in ["3850", "2850", "3350", "5850", "3850"] {
        assert!(reads(&h, n), "{n}");
    }
    let hit = |h: &mut Harness<BimApp>, n: usize, at: &str| {
        h.get_by_label(&format!("Length witness line {n}: {at}")).click();
        h.run();
    };
    // West, from the south: the south wall, the kitchen wall, the north wall. The kitchen's two faces go to its centre line at once.
    by_wall_between(&mut h, true);
    hit(&mut h, 2, "Wall Face");
    assert!(reads(&h, "3900") && reads(&h, "2900"));
    by_wall_between(&mut h, false);
    let thick = h.query_all_by_label("Temporary dimension 100").count();
    assert_eq!(thick, 1, "the east wall's alone: the west one is measured at its centre line");
    // No two grips lie on each other, those of the dimensions across it clear of the ones along it.
    let grips: Vec<egui::Pos2> =
        h.query_all(egui_kittest::kittest::By::new().label_contains("itness line")).map(|x| x.rect().center()).collect();
    assert!(grips.len() >= 9, "{}", grips.len());
    for (i, a) in grips.iter().enumerate() {
        for b in grips.iter().skip(i + 1) {
            assert!(a.distance(*b) >= 12.0, "{a} {b}");
        }
    }
    h.state_mut().selection.clear();
    h.run();
    // An outer wall, seen from inside: its end goes through all three of the wall that closes it. The middle wall's stand on its centre line, as last put.
    let south = ids(&h, "wall")[0];
    h.state_mut().selection = vec![south];
    h.run();
    assert!(reads(&h, "5900") && reads(&h, "3900"));
    hit(&mut h, 1, "Wall Face");
    assert!(reads(&h, "6000"));
    hit(&mut h, 1, "Wall Centreline");
    assert!(reads(&h, "6100"));
    hit(&mut h, 1, "Wall Face");
    assert!(reads(&h, "5900"));
    // Nor does its one dimension across stop at its centre line: to the kitchen wall, from its three.
    let own = if h.query_by_label("Witness line 1: Wall Face").is_some() { 1 } else { 3 };
    for (at, n) in [("Wall Face", "3950"), ("Wall Centreline", "4050"), ("Wall Face", "3850")] {
        h.get_by_label(&format!("Witness line {own}: {at}")).click();
        h.run();
        assert!(reads(&h, n), "{n}");
    }
}

#[test]
fn every_temporary_dimension_of_a_wall_is_made_permanent_on_the_references_it_shows() {
    // The kitchen wall, level: its length, and what is over and under it.
    let mut h = rooms(5);
    assert_eq!(permanent(&mut h, "5850", "Make Dimension Permanent"), json!([5850.0]));
    assert_eq!(permanent(&mut h, "3850", "Make Dimension Permanent: 3850"), json!([3850.0]));
    assert_eq!(permanent(&mut h, "2850", "Make Dimension Permanent: 2850"), json!([2850.0]));
    // The one up the middle: across, one stretch along, the whole, and all of them as one.
    let mut h = rooms(4);
    assert_eq!(permanent(&mut h, "5850", "Make Dimension Permanent: 5850"), json!([5850.0]));
    assert_eq!(permanent(&mut h, "2850", "Make Dimension Permanent: 2850"), json!([2850.0]));
    assert_eq!(permanent(&mut h, "3350", "Make Dimension Permanent: 6800"), json!([6800.0]));
    by_wall_between(&mut h, true);
    assert_eq!(permanent(&mut h, "100", "Make All Its Dimensions Permanent"), json!([3850.0, 100.0, 2850.0]));
    // They follow: the kitchen wall 500 up.
    let kitchen = ids(&h, "wall")[5];
    h.state_mut().run("move", json!({"ids": [kitchen], "by": [0, 500]}));
    h.run();
    let last = ids(&h, "dimension").into_iter().max().unwrap();
    assert_eq!(field(&h, last, "values"), json!([4350.0, 100.0, 2350.0]));
}

#[test]
fn a_length_that_ends_on_other_walls_sides_or_is_broken_is_shown_not_typed() {
    let mut h = rooms(5);
    h.get_by_label("Temporary dimension 5850").click();
    h.run();
    assert!(h.state().dim_edit.is_none(), "its own length moves neither wall it ends on");
    assert_eq!(h.state().selection.len(), 1);
    let mut h = rooms(4);
    h.get_by_label("Temporary dimension 2850").click();
    h.run();
    assert!(h.state().dim_edit.is_none());
}

#[test]
fn a_wall_whose_ends_turn_opposite_ways_has_a_length_to_type_on_each_side() {
    // A Z: the wall at its start goes off to its left and is 200 thick, the one at its end to its right and 100.
    let script = r#"wall {"points": [[0,0],[6000,0]], "type": "Interior - 100mm"}
wall {"points": [[0,0],[0,3000]], "type": "Generic - 200mm"}
wall {"points": [[6000,0],[6000,-3000]], "type": "Interior - 100mm"}"#;
    // From the first's inner face to the second's outer one, and from its outer face to the inner one.
    for (was, now, long) in [("5950", "6050", 6100.0), ("6050", "6250", 6200.0)] {
        let mut h = app(script);
        let wall = ids(&h, "wall")[0];
        h.state_mut().selection = vec![wall];
        h.run();
        assert!(reads(&h, "5950") && reads(&h, "6050"));
        retype_dimension(&mut h, was, now);
        let (a, b) = walls(&h)[0];
        assert_eq!(a.dist(b), long, "{was}");
    }
}

#[test]
fn a_pinned_wall_stays_and_a_joined_one_moves_with_its_openings_and_the_walls_that_meet_it() {
    // A T: the wall from the south one to the north, with a door in it, and a stub that ends on it.
    let script = format!(
        "{THREE}\nwall {{\"points\": [[3000,2200],[5000,2200]], \"type\": \"Interior - 100mm\"}}\ndoor {{\"at\": [3000, 1200]}}\nwindow {{\"at\": [3000, 3800]}}"
    );
    let mut h = app(&script);
    let (mid, stub, door) = (ids(&h, "wall")[3], ids(&h, "wall")[5], ids(&h, "door")[0]);
    h.state_mut().selection = vec![mid];
    h.run();
    retype_dimension(&mut h, "2900", "2400");
    assert_eq!(field(&h, mid, "start"), json!([2500.0, 0.0]));
    assert_eq!(field(&h, stub, "start"), json!([2500.0, 2200.0]), "the wall that ends on it follows");
    assert_eq!(field(&h, door, "at"), json!([2500.0, 1200.0]), "and so does its door");
    let window = ids(&h, "window")[0];
    assert_eq!(field(&h, window, "at"), json!([2500.0, 3800.0]), "and its window");
    h.state_mut().run("pin", json!({"ids": [mid]}));
    h.run();
    retype_dimension(&mut h, "2400", "2900");
    assert_eq!(field(&h, mid, "start"), json!([2500.0, 0.0]));
    assert!(h.state().status.error, "and it says why");
}

#[test]
fn a_selected_doors_temporary_dimensions_set_where_it_stands() {
    let mut h = app(&format!("{BOX}\ndoor {{\"at\": [2000, 0]}}"));
    let door = ids(&h, "door")[0];
    click(&mut h, P2(2000.0, 0.0));
    assert_eq!(h.state().selection, [door]);
    // From the inner face of each wall at the ends of its wall (200 thick, on their centre lines) to the middle of the door.
    assert!(h.query_by_label("Temporary dimension 1900").is_some());
    h.get_by_label("Temporary dimension 5900").click();
    h.run();
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    h.event(Event::Text("5000".into()));
    h.run();
    key(&mut h, Key::Enter);
    assert_eq!(field(&h, door, "offset"), json!(2900.0), "5000 from the far wall's face");
    assert!(h.query_by_label("Temporary dimension 2800").is_some());
}

#[test]
fn a_doors_temporary_dimensions_stop_at_the_face_of_a_wall_crossing_its_wall() {
    let mut h =
        app(&format!("{BOX}\nwall {{\"points\": [[5000, 0], [5000, 6000]], \"type\": \"Interior - 100mm\"}}\ndoor {{\"at\": [2000, 0]}}"));
    let door = ids(&h, "door")[0];
    click(&mut h, P2(2000.0, 0.0));
    assert_eq!(h.state().selection, [door]);
    // 100 to 4950, the faces either side: 1900 and 2950.
    assert!(h.query_by_label("Temporary dimension 2950").is_some());
    retype_dimension(&mut h, "1900", "2400");
    assert_eq!(field(&h, door, "offset"), json!(2500.0), "2400 from the west wall's face");
    assert!(h.query_by_label("Temporary dimension 2450").is_some(), "the rest of the 4850 between the faces");
    // Past a face is off its stretch of wall: nothing moves.
    let steps = h.state().session.history().len();
    retype_dimension(&mut h, "2400", "6000");
    assert_eq!(h.state().session.history().len(), steps);
    assert!(h.state().status.error);
}

#[test]
fn a_door_placed_or_dragged_near_the_middle_between_the_faces_snaps_to_it() {
    let mut h = app(&format!("{BOX}\nwall {{\"points\": [[5000, 0], [5000, 6000]], \"type\": \"Interior - 100mm\"}}"));
    // Between the faces at 100 and 4950 the middle is 2525.
    shortcut(&mut h, "DR");
    click(&mut h, P2(2560.0, 0.0));
    click(&mut h, P2(1000.0, 6000.0));
    let doors = ids(&h, "door");
    assert_eq!(field(&h, doors[0], "offset"), json!(2525.0), "snapped to the middle");
    // The north wall runs west from 8000: x 1000 is 7000 along it, between faces at 3050 and 7900.
    assert_eq!(field(&h, doors[1], "offset"), json!(7000.0), "far from it, where it was put");
    // Dragged: to near the middle, x 2525, then on past it.
    key(&mut h, Key::Escape);
    click(&mut h, P2(1000.0, 6000.0));
    drag(&mut h, P2(1000.0, 6000.0), P2(2490.0, 6000.0));
    assert_eq!(field(&h, doors[1], "offset"), json!(5475.0));
    drag(&mut h, P2(2525.0, 6000.0), P2(3500.0, 6000.0));
    let offset = field(&h, doors[1], "offset").as_f64().unwrap();
    assert!((offset - 4500.0).abs() < 10.0, "free again, as far as a pixel lets the drag say: {offset}");
}

/// Click the number of a temporary dimension and type another.
fn retype_dimension(h: &mut Harness<BimApp>, was: &str, now: &str) {
    h.get_by_label(&format!("Temporary dimension {was}")).click();
    h.run();
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    h.event(Event::Text(now.into()));
    h.run();
    key(h, Key::Enter);
}

#[test]
fn a_selected_columns_temporary_dimensions_set_how_far_it_stands_from_the_walls() {
    let mut h = app(&format!("{BOX}\ncolumn {{\"at\": [3000, 2000]}}"));
    let column = ids(&h, "column")[0];
    click(&mut h, P2(3000.0, 2000.0));
    assert_eq!(h.state().selection, [column]);
    // To the walls east, north, west and south of it.
    for n in ["5000", "4000", "3000", "2000"] {
        assert!(h.query_by_label(&format!("Temporary dimension {n}")).is_some(), "{n}");
    }
    retype_dimension(&mut h, "3000", "1000");
    assert_eq!(field(&h, column, "at"), json!([1000.0, 2000.0]), "1000 from the west wall");
    assert_eq!(h.state().session.history().last(), Some(&"Move"));
    assert!(h.query_by_label("Temporary dimension 7000").is_some(), "the east one follows");
    // From the south wall instead: 2000 up goes to 500.
    retype_dimension(&mut h, "2000", "500");
    assert_eq!(field(&h, column, "at"), json!([1000.0, 500.0]));
    // What isn't a length moves nothing, and says so.
    let steps = h.state().session.history().len();
    retype_dimension(&mut h, "1000", "far");
    assert_eq!(h.state().session.history().len(), steps);
    assert!(h.state().status.error);
}

#[test]
fn a_selected_components_temporary_dimensions_set_how_far_it_stands_from_a_grid_or_wall() {
    let mut h = app(&format!(
        "{BOX}\ngrid {{\"start\": [1000, -500], \"end\": [1000, 6500]}}\n\
         component {{\"family\": \"Table\", \"type\": \"1600 x 900\", \"at\": [3000, 2500]}}"
    ));
    let table = ids(&h, "component")[0];
    // Its top is an outline: click on its east edge.
    click(&mut h, P2(3800.0, 2500.0));
    assert_eq!(h.state().selection, [table]);
    // East 5000 to the wall, north 3500, west 2000 to the grid, south 2500.
    for n in ["5000", "3500", "2000", "2500"] {
        assert!(h.query_by_label(&format!("Temporary dimension {n}")).is_some(), "{n}");
    }
    retype_dimension(&mut h, "5000", "4000");
    assert_eq!(field(&h, table, "at"), json!([4000.0, 2500.0]));
    assert!(h.query_by_label("Temporary dimension 3000").is_some(), "west is now 3000 from the grid");
}

#[test]
fn the_column_and_component_tools_show_how_far_a_click_would_stand_from_the_walls() {
    for (label, east, north, west, south) in [("Column", "5000", "4000", "3000", "2000"), ("Component", "5000", "3500", "3000", "2500")] {
        let mut h = app(BOX);
        tool(&mut h, label);
        let at = P2(3000.0, if label == "Column" { 2000.0 } else { 2500.0 });
        h.hover_at(h.state().screen(at));
        h.run();
        let text = painted_text(&h);
        for n in [east, north, west, south] {
            assert!(text.contains(&n.to_string()), "{label} {n}: {text:?}");
        }
        assert!(h.state().session.model.elements.values().all(|e| !matches!(e, Element::Column(_) | Element::Component(_))));
    }
}

#[test]
fn a_line_weight_is_a_pen_picked_from_a_list_and_a_hairline_is_a_pixel_on_screen() {
    let mut h = app(BOX);
    shortcut(&mut h, "VV");
    pick(&mut h, Role::Button, "Walls: Cut Lines");
    pick(&mut h, Role::CheckBox, "Cut: Line weight");
    assert_eq!(combo_value(&h, "Cut: Line weight"), "10 · 0.35 mm", "a cut wall's own pen to start with");
    choose(&mut h, "Cut: Line weight", "0 · Hairline");
    press(&mut h, "OK");
    press(&mut h, "OK");
    assert_eq!(plan_graphics(&h, 100000).categories["wall"].cut.weight, Some(Pen(0)));
    // On screen a line is its pen's pixels at the zoom, at least one: a hairline is one at any zoom; Thin Lines makes all one.
    use crate::canvas::on_screen;
    assert_eq!((on_screen(2.0, 3.0, false), on_screen(0.0, 3.0, false), on_screen(0.2, 1.0, false)), (6.0, 1.0, 1.0));
    assert_eq!(on_screen(2.0, 3.0, true), 1.0);
}

#[test]
fn a_project_in_feet_and_inches_offers_the_architects_and_engineers_scales() {
    let mut h = app(&format!("{BOX}\nunits {{\"length\": \"ft-in\"}}"));
    // A view with none of its own is at an eighth of an inch to the foot, and says so.
    assert!(painted_text(&h).contains(&"1/8\" = 1'-0\"".to_string()));
    assert_eq!(combo_value(&h, "View Scale"), "1/8\" = 1'-0\"");
    press(&mut h, "Scale");
    assert!(h.query_by_label("1 : 100").is_none());
    press(&mut h, "1\" = 20'-0\"");
    assert_eq!(plan_graphics(&h, 100000).scale, Some(240.0));
    choose(&mut h, "View Scale", "1/4\" = 1'-0\"");
    assert_eq!(plan_graphics(&h, 100000).scale, Some(48.0));
    // Typed as a drawing names it, or as 1 : n.
    press(&mut h, "Scale");
    type_into(&mut h, "Custom", "3/32\" = 1'-0\"");
    key(&mut h, Key::Enter);
    assert_eq!(plan_graphics(&h, 100000).scale, Some(128.0));
    type_role(&mut h, Role::TextInput, "Scale Value 1:", "1 : 300");
    assert_eq!(plan_graphics(&h, 100000).scale, Some(300.0));
    assert_eq!(combo_value(&h, "View Scale"), "1\" = 25'-0\"");
}

#[test]
fn the_view_control_bar_sets_a_views_scale_and_detail_level() {
    use bimcraft_core::graphics::Detail;
    let mut h = app(&format!("{BOX}\nsection {{\"start\": [-1000, 3000], \"end\": [9000, 3000]}}"));
    let section = ids(&h, "section")[0];
    let g = |h: &Harness<BimApp>, id| plan_graphics(h, id);
    // A view with no scale of its own is at 1 : 100; every view starts at fine.
    let shown = painted_text(&h);
    assert!(shown.contains(&"1 : 100".to_string()) && shown.contains(&"Fine".to_string()), "{shown:?}");
    press(&mut h, "Scale");
    press(&mut h, "1 : 50");
    assert_eq!(g(&h, 100000).scale, Some(50.0));
    assert!(painted_text(&h).contains(&"1 : 50".to_string()));
    assert_eq!(h.state().session.history().last(), Some(&"View Scale"));
    pick(&mut h, Role::Button, "Detail Level");
    press(&mut h, "Coarse");
    assert_eq!(g(&h, 100000).detail, Detail::Coarse);
    assert!(painted_text(&h).contains(&"Coarse".to_string()));
    // Another scale, typed; what isn't one is said and changes nothing.
    press(&mut h, "Scale");
    type_into(&mut h, "Custom", "75");
    key(&mut h, Key::Enter);
    assert_eq!(g(&h, 100000).scale, Some(75.0));
    assert!(painted_text(&h).contains(&"1 : 75".to_string()));
    press(&mut h, "Scale");
    type_into(&mut h, "Custom", "big");
    key(&mut h, Key::Enter);
    assert!(h.state().status.error);
    assert_eq!(g(&h, 100000).scale, Some(75.0));
    // A view always has a scale: the menu has no Auto.
    press(&mut h, "Scale");
    assert!(h.query_by_label("Auto").is_none());
    press(&mut h, "1 : 100");
    assert_eq!(g(&h, 100000).scale, Some(100.0));
    // The section has its own, and the bar shows the one of the view on screen.
    browse(&mut h, "Section 1");
    assert_eq!(h.state().sheet, Sheet::Section(section));
    pick(&mut h, Role::Button, "Detail Level");
    press(&mut h, "Medium");
    assert_eq!((g(&h, section).detail, g(&h, 100000).detail), (Detail::Medium, Detail::Coarse));
    assert!(painted_text(&h).contains(&"Medium".to_string()));
}

#[test]
fn the_view_control_bar_sets_the_3d_views_visual_style_and_wf_hl_and_sd_do_too() {
    use bimcraft_core::graphics::{Look, VisualStyle};
    let mut h = app(BOX);
    let style = |h: &Harness<BimApp>| Look::of_3d(&h.state().session.model).style();
    press(&mut h, "Default 3D View");
    assert_eq!(h.state().sheet, Sheet::View3D);
    // Shaded until told otherwise; a 3D view has no scale, and (F8) has a detail level, which a family's forms read.
    assert!(painted_text(&h).contains(&"Shaded".to_string()));
    assert!(h.query_by_label("Scale").is_none() && h.query_all_by_label("Detail Level").count() > 0);
    pick(&mut h, Role::Button, "Visual Style");
    press(&mut h, "Wireframe");
    assert_eq!(style(&h), VisualStyle::Wireframe);
    assert!(painted_text(&h).contains(&"Wireframe".to_string()));
    assert_eq!(h.state().session.history().last(), Some(&"Visual Style"));
    // Revit's letters: hidden line, shading, wireframe.
    for (letters, want) in [("HL", VisualStyle::HiddenLine), ("SD", VisualStyle::Shaded), ("WF", VisualStyle::Wireframe)] {
        shortcut(&mut h, letters);
        assert_eq!(style(&h), want, "{letters}");
    }
    // A plan has no visual style: the letters say so, and the 3D view keeps its own.
    h.state_mut().open_sheet(Sheet::Plan(100000));
    h.run();
    h.state_mut().status = crate::Status { text: String::new(), error: false, folders: Vec::new() };
    shortcut(&mut h, "HL");
    assert!(h.state().status.error);
    assert_eq!(style(&h), VisualStyle::Wireframe);
}

/// What the drop-down named `label` shows, as a screen reader reads it.
fn combo_value(h: &Harness<BimApp>, label: &str) -> String {
    h.get_by_role_and_label(Role::ComboBox, label).value().unwrap_or_default()
}

/// What the text field named `label` holds.
fn field_text(h: &Harness<BimApp>, label: &str) -> String {
    h.get_by_role_and_label(Role::TextInput, label).value().unwrap_or_default()
}

/// Open the drop-down named `label` and pick `option` from it, as screen readers do. A palette's foot, and a list's, can lie below
/// the window.
fn choose(h: &mut Harness<BimApp>, label: &str, option: &str) {
    h.get_by_role_and_label(Role::ComboBox, label).click_accesskit();
    h.run();
    h.get_by_label(option).click_accesskit();
    h.run();
    // Such a click leaves the list open, which a pointer's closes: the drop-down again shuts it.
    if egui::Popup::is_any_open(&h.ctx) {
        h.get_by_role_and_label(Role::ComboBox, label).click_accesskit();
        h.run();
    }
}

#[test]
fn properties_of_a_view_show_and_set_its_scale_detail_level_and_visual_style() {
    use bimcraft_core::graphics::{Detail, Look, VisualStyle};
    let mut h = app(&format!("{BOX}\nsection {{\"start\": [-1000, 3000], \"end\": [9000, 3000]}}"));
    let section = ids(&h, "section")[0];
    let steps = |h: &Harness<BimApp>| h.state().session.history().len();
    // A plan: 1 : 100 and fine detail, until set; a plan has no visual style.
    assert_eq!((combo_value(&h, "View Scale"), combo_value(&h, "Detail Level")), ("1 : 100".into(), "Fine".into()));
    assert_eq!(field_text(&h, "Scale Value 1:"), "100");
    assert!(h.query_by_role_and_label(Role::ComboBox, "Visual Style").is_none());
    let before = steps(&h);
    choose(&mut h, "View Scale", "1 : 50");
    assert_eq!((plan_graphics(&h, 100000).scale, steps(&h)), (Some(50.0), before + 1), "one undo step");
    assert_eq!(h.state().session.history().last(), Some(&"View Scale"));
    assert_eq!(combo_value(&h, "View Scale"), "1 : 50");
    choose(&mut h, "Detail Level", "Coarse");
    assert_eq!((plan_graphics(&h, 100000).detail, steps(&h)), (Detail::Coarse, before + 2));
    assert_eq!(h.state().session.history().last(), Some(&"Detail Level"));
    assert_eq!(combo_value(&h, "Detail Level"), "Coarse");
    // The scale's value, typed: any number a scale may be; what isn't one is said and changes nothing.
    assert_eq!(field_text(&h, "Scale Value 1:"), "50");
    type_role(&mut h, Role::TextInput, "Scale Value 1:", "75");
    assert_eq!((plan_graphics(&h, 100000).scale, steps(&h)), (Some(75.0), before + 3));
    assert_eq!(combo_value(&h, "View Scale"), "1 : 75");
    type_role(&mut h, Role::TextInput, "Scale Value 1:", "big");
    assert!(h.state().status.error);
    assert_eq!((plan_graphics(&h, 100000).scale, steps(&h)), (Some(75.0), before + 3));
    // A view always has a scale: emptied, the field is refused as "big" is, and there's no Auto to choose.
    type_role(&mut h, Role::TextInput, "Scale Value 1:", "");
    assert!(h.state().status.error);
    assert_eq!((plan_graphics(&h, 100000).scale, steps(&h)), (Some(75.0), before + 3));
    h.get_by_role_and_label(Role::ComboBox, "View Scale").click_accesskit();
    h.run();
    assert!(h.query_by_label("1 : 20").is_some() && h.query_by_label("Auto").is_none());
    h.get_by_role_and_label(Role::ComboBox, "View Scale").click_accesskit();
    h.run();
    // A section has its own, and Properties shows the one on screen. Its palette is long: a tall window shows the foot of it.
    h.set_size(vec2(1280.0, 1600.0));
    browse(&mut h, "Section 1");
    assert_eq!(h.state().sheet, Sheet::Section(section));
    assert_eq!((combo_value(&h, "View Scale"), combo_value(&h, "Detail Level")), ("1 : 100".into(), "Fine".into()));
    choose(&mut h, "View Scale", "1 : 200");
    choose(&mut h, "Detail Level", "Medium");
    let g = bimcraft_core::graphics::graphics_of(&h.state().session.model, section).unwrap();
    assert_eq!((g.scale, g.detail), (Some(200.0), Detail::Medium));
    assert_eq!((plan_graphics(&h, 100000).scale, plan_graphics(&h, 100000).detail), (Some(75.0), Detail::Coarse));
    // The 3D view: a visual style and (F8) a detail level, no scale.
    press(&mut h, "Default 3D View");
    assert_eq!(h.state().sheet, Sheet::View3D);
    assert!(h.query_by_role_and_label(Role::ComboBox, "View Scale").is_none());
    assert_eq!(combo_value(&h, "Detail Level"), "Fine");
    assert_eq!(combo_value(&h, "Visual Style"), "Shaded");
    choose(&mut h, "Visual Style", "Hidden Line");
    assert_eq!(Look::of_3d(&h.state().session.model).style(), VisualStyle::HiddenLine);
    assert_eq!(h.state().session.history().last(), Some(&"Visual Style"));
    assert_eq!(combo_value(&h, "Visual Style"), "Hidden Line");
    // Undone, it is shaded again, and so is the drop-down.
    h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    h.run();
    assert_eq!(combo_value(&h, "Visual Style"), "Shaded");
}

/// The text the last frame painted, whatever widget or painter put it there.
fn painted_text(h: &Harness<BimApp>) -> Vec<String> {
    fn walk(s: &egui::Shape, out: &mut Vec<String>) {
        match s {
            egui::Shape::Text(t) => out.push(t.galley.text().to_string()),
            egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, out)),
            _ => {}
        }
    }
    let mut out = Vec::new();
    h.output().shapes.iter().for_each(|c| walk(&c.shape, &mut out));
    out
}

/// How many boxes filled with `fill` the last frame painted: a reading's field in the accent's selection fill, say.
fn painted_boxes(h: &Harness<BimApp>, fill: egui::Color32) -> usize {
    fn walk(s: &egui::Shape, fill: egui::Color32, n: &mut usize) {
        match s {
            egui::Shape::Rect(r) if r.fill == fill => *n += 1,
            egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, fill, n)),
            _ => {}
        }
    }
    let mut n = 0;
    h.output().shapes.iter().for_each(|c| walk(&c.shape, fill, &mut n));
    n
}

#[test]
fn the_door_and_window_tools_sketch_what_a_click_would_put_in_the_wall() {
    for label in ["Door", "Window"] {
        let mut h = app(BOX);
        tool(&mut h, label);
        // Over the south wall, 3 m from its start: 2900 to the west wall's face and 4900 to the east wall's, where the
        // opening would be.
        h.hover_at(h.state().screen(P2(3000.0, 0.0)));
        h.run();
        let text = painted_text(&h);
        assert!(text.contains(&"2900".to_string()) && text.contains(&"4900".to_string()), "{label}: {text:?}");
        assert!(
            h.state().session.model.elements.values().all(|e| !matches!(e, Element::Door(_) | Element::Window(_))),
            "a sketch isn't an element"
        );
        // In the middle of the room there's no wall to put it in.
        h.hover_at(h.state().screen(P2(4000.0, 3000.0)));
        h.run();
        assert!(!painted_text(&h).contains(&"2900".to_string()), "{label}");
    }
}

#[test]
fn a_door_pointed_at_a_wall_shows_how_far_it_stands_from_the_ends() {
    use bimcraft_core::model::Element;
    let m = app(&format!("{BOX}\ndoor {{\"at\": [2000, 0]}}")).state().session.model.clone();
    let Some(Element::Door(o)) = m.elements.values().find(|e| matches!(e, Element::Door(_))) else { panic!("no door") };
    let ctx = egui::Context::default();
    let painter = egui::Painter::new(ctx, egui::LayerId::background(), egui::Rect::from_min_size(Pos2::ZERO, vec2(800.0, 600.0)));
    let v = bimcraft_core::render::View { angle: 0.0, scale: 0.06, cx: 4000.0, cy: 3000.0, width: 800, height: 600 };
    let spans: Vec<String> = crate::canvas::opening_dimensions(&painter, &m, &v, o).into_iter().map(|(_, text, _)| text).collect();
    assert_eq!(spans, ["1900", "5900"]);
}

#[test]
fn properties_edit_every_selected_element_in_one_step() {
    let mut h = app(SAMPLE);
    let one = find(&h, |e| matches!(e, Element::Door(o) if o.mark == "1"));
    let two = find(&h, |e| matches!(e, Element::Door(o) if o.mark == "2"));
    click(&mut h, P2(2000.0, 0.0));
    click_with(&mut h, P2(4500.0, 4000.0), Modifiers::COMMAND);
    assert!(h.query_by_label("Doors (2)").is_some());
    let steps = h.state().session.history().len();
    // The row is below the palette's fold in this window; screen readers click it all the same.
    h.get_by_label("Flip Hand").click_accesskit();
    h.run();
    assert_eq!((field(&h, one, "flip_hand"), field(&h, two, "flip_hand")), (json!(true), json!(true)));
    assert_eq!(h.state().session.history().len(), steps + 1);
}

#[test]
fn properties_show_0_where_the_json_leaves_a_number_out_and_blank_where_it_is_none() {
    let mut h = app(&format!("{BOX}\nfloor {{}}\nfloor {{\"offset\": 300}}\nsection {{\"start\": [-1000, 3000], \"end\": [9000, 3000]}}"));
    let value = |h: &Harness<BimApp>, label: &str| h.get_by_role_and_label(Role::TextInput, label).value().unwrap_or_default();
    let floors = ids(&h, "floor");
    // A floor on its level, flat: its JSON leaves its offset and its slope out.
    h.state_mut().selection = floors[..1].to_vec();
    h.run();
    assert_eq!((value(&h, "Height Offset From Level"), value(&h, "Slope")), ("0 mm".into(), "0.00°".into()));
    // Both floors: the slopes they share show, their offsets differ.
    h.state_mut().selection = floors;
    h.run();
    assert_eq!((value(&h, "Height Offset From Level"), value(&h, "Slope")), (String::new(), "0.00°".into()));
    // None is not 0: a section with no far clip sees all there is, a plan's top is the level above (its View Range says so).
    h.state_mut().selection = ids(&h, "section");
    h.run();
    assert_eq!(value(&h, "Far Clip Offset"), "");
    h.state_mut().selection.clear();
    h.run();
    h.state_mut().open_view_ranges(&[100000]);
    h.run();
    assert_eq!(h.get_by_role_and_label(Role::ComboBox, "Top").value().unwrap_or_default(), "Level 2");
    assert_eq!(value(&h, "Top"), "0");
}

#[test]
fn cumulative_measurements_show_combined_length_and_area_for_multi_selection() {
    let mut h = app(&format!(
        "{BOX}\n\
         wall {{\"points\": [[4000, 0], [4000, 6000]]}}\n\
         room {{\"point\": [2000, 3000], \"name\": \"Hall\"}}\n\
         room {{\"point\": [6000, 3000], \"name\": \"Den\"}}\n\
         detail_line {{\"start\": [0, 0], \"end\": [2000, 0]}}\n\
         detail_line {{\"start\": [0, 1000], \"end\": [3500, 1000]}}\n\
         filled_region {{\"sketch\": [[[0, 0], [2000, 0]], [[2000, 0], [2000, 1000]], [[2000, 1000], [0, 1000]], [[0, 1000], [0, 0]]]}}\n\
         filled_region {{\"sketch\": [[[3000, 0], [6000, 0]], [[6000, 0], [6000, 2000]], [[6000, 2000], [3000, 2000]], [[3000, 2000], [3000, 0]]]}}"
    ));
    // Multiple detail lines: combined Length (2000 + 3500 = 5500 mm).
    h.state_mut().selection = ids(&h, "line");
    h.run();
    assert!(h.query_by_label("5500 mm").is_some(), "combined length of selected lines must show");

    // Multiple walls: combined Length (8000 + 6000 + 8000 + 6000 + 6000 = 34000 mm); shared Thickness stays 200 mm.
    h.state_mut().selection = ids(&h, "wall");
    h.run();
    assert!(h.query_by_label("34000 mm").is_some(), "combined length of selected walls must show");
    assert!(h.query_by_label("200 mm").is_some(), "shared wall thickness must stay per-element, not summed");

    // Multiple filled regions: combined Area (2.00 + 6.00 = 8.00 m²).
    h.state_mut().selection = ids(&h, "region");
    h.run();
    assert!(h.query_by_label("8.00 m²").is_some(), "combined area of selected filled regions must show");

    // Multiple rooms: combined Area (sum of both rooms' enclosed areas).
    let rooms = ids(&h, "room");
    let expected_area: f64 = rooms.iter().map(|&r| field(&h, r, "area_m2").as_f64().unwrap()).sum();
    let expected_text = format!("{expected_area:.2} m²");
    h.state_mut().selection = rooms;
    h.run();
    assert!(h.query_by_label(&expected_text).is_some(), "combined area of selected rooms ({expected_text}) must show");
}

#[test]
fn clearing_a_sections_far_clip_offset_lets_it_see_all_there_is() {
    use egui_kittest::kittest::NodeT;
    let mut h = app(&format!(
        "{BOX}\nsection {{\"start\": [-1000, 3000], \"end\": [9000, 3000], \"depth\": 4000}}\nsection {{\"start\": [4000, -1000], \"end\": [4000, 7000]}}"
    ));
    // What the field holds, and the hint it shows while blank.
    let clip = |h: &Harness<BimApp>| {
        let n = h.get_by_role_and_label(Role::TextInput, "Far Clip Offset");
        (n.value().unwrap_or_default(), n.accesskit_node().placeholder().filter(|p| !p.is_empty()).map(String::from))
    };
    let sections = ids(&h, "section");
    h.state_mut().selection = sections[..1].to_vec();
    h.run();
    h.get_by_label("Far Clip Offset").focus();
    h.run();
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    key(&mut h, Key::Backspace);
    key(&mut h, Key::Enter);
    assert_eq!(field(&h, sections[0], "depth"), Value::Null);
    assert_eq!(clip(&h), (String::new(), Some("No Clip".into())), "blank, saying so");
    h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    h.run();
    assert_eq!(field(&h, sections[0], "depth"), json!(4000.0));
    // Two sections, one clipped: blank because they differ, so no hint that neither clips.
    h.state_mut().selection = sections;
    h.run();
    assert_eq!(clip(&h), (String::new(), None));
}

#[test]
fn a_sections_near_clip_offset_is_in_properties_and_sets_its_band() {
    let mut h = app(&format!("{BOX}\nsection {{\"start\": [-1000, 3000], \"end\": [9000, 3000]}}"));
    let sections = ids(&h, "section");
    h.state_mut().selection = sections.clone();
    h.run();
    let value = |h: &Harness<BimApp>, label: &str| h.get_by_role_and_label(Role::TextInput, label).value().unwrap_or_default();
    // At 0 the band starts at the view's line, which Properties says in mm.
    assert_eq!(value(&h, "Near Clip Offset"), "0 mm");
    type_into(&mut h, "Near Clip Offset", "500");
    key(&mut h, Key::Enter);
    assert_eq!(field(&h, sections[0], "near"), json!(500.0));
    // Cleared, it goes back to the line, as a near clip of 0 is no clip at all.
    h.get_by_label("Near Clip Offset").focus();
    h.run();
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    key(&mut h, Key::Backspace);
    key(&mut h, Key::Enter);
    assert_eq!(field(&h, sections[0], "near"), json!(0.0), "0 is its line, which a file leaves out");
}

#[test]
fn the_palette_keeps_its_fields_and_apply_inside_it_whatever_their_labels() {
    use egui_kittest::kittest::{By, NodeT};
    let mut h = app(&format!("{BOX}\nfloor {{}}"));
    h.state_mut().selection = ids(&h, "floor");
    h.run();
    let panel = panel_rect(&h, "left");
    assert_eq!(panel.width(), 290.0, "the palette at its default width");
    // Height Offset From Level is a long label.
    let fields = h.query_all(By::new().predicate(|n| matches!(n.role(), Role::TextInput | Role::ComboBox)));
    // The palette scrolls, and a floor's has rows enough to run past its foot: only its width is the question.
    for n in fields.filter(|n| n.rect().intersects(panel)).chain([h.get_by_label("Apply")]) {
        let r = n.rect();
        assert!(
            r.min.x >= panel.min.x && r.max.x <= panel.max.x,
            "{:?} at {r:?} runs out of the palette, {panel:?}",
            n.accesskit_node().label()
        );
    }
}

#[test]
fn rotate_turns_the_selection_about_its_middle() {
    let mut h = wide(r#"wall {"points": [[0, 0], [4000, 0]]}"#);
    click(&mut h, P2(3000.0, 0.0));
    press(&mut h, "Rotate");
    // From the middle of the wall: the angle's start along it, its end a quarter turn round.
    click(&mut h, P2(4000.0, 0.0));
    click(&mut h, P2(2000.0, 1000.0));
    assert_eq!(walls(&h), [(P2(2000.0, -2000.0), P2(2000.0, 2000.0))]);
}

#[test]
fn mirror_pick_axis_copies_across_the_line_picked() {
    let mut h = app("wall {\"points\": [[0, 0], [4000, 0]]}\ngrid {\"start\": [6000, -3000], \"end\": [6000, 3000]}");
    click(&mut h, P2(2000.0, 0.0));
    press(&mut h, "Mirror Pick Axis");
    click(&mut h, P2(6000.0, 2000.0));
    // Copy is on, as in Revit; the copy runs back the other way, its exterior mirrored.
    assert_eq!(walls(&h), [(P2(0.0, 0.0), P2(4000.0, 0.0)), (P2(8000.0, 0.0), P2(12000.0, 0.0))]);
}

#[test]
fn align_lines_a_wall_face_up_with_a_grid() {
    let mut h = app("wall {\"points\": [[0, 500], [4000, 500]]}\ngrid {\"start\": [-1000, 0], \"end\": [5000, 0], \"name\": \"A\"}");
    topmost(&mut h, "Modify");
    press(&mut h, "Align");
    click(&mut h, P2(2000.0, 0.0));
    // The wall, picked by its lower face: that face goes onto the grid.
    click(&mut h, P2(2000.0, 420.0));
    assert_eq!(walls(&h), [(P2(0.0, 100.0), P2(4000.0, 100.0))]);
}

#[test]
fn trim_extend_to_corner_takes_two_picks() {
    let mut h = app("wall {\"points\": [[0, 0], [4000, 0]]}\nwall {\"points\": [[5000, 1000], [5000, 6000]]}");
    topmost(&mut h, "Modify");
    press(&mut h, "Trim/Extend to Corner");
    click(&mut h, P2(2000.0, 0.0));
    click(&mut h, P2(5000.0, 3000.0));
    assert_eq!(walls(&h), [(P2(0.0, 0.0), P2(5000.0, 0.0)), (P2(5000.0, 0.0), P2(5000.0, 6000.0))]);
}

#[test]
fn split_element_cuts_the_wall_clicked() {
    let mut h = app(BOX);
    topmost(&mut h, "Modify");
    press(&mut h, "Split Element");
    click(&mut h, P2(4000.0, 0.0));
    let w = walls(&h);
    assert_eq!((w.len(), w[0], w[4]), (5, (P2(0.0, 0.0), P2(4000.0, 0.0)), (P2(4000.0, 0.0), P2(8000.0, 0.0))));
}

#[test]
fn offset_copies_a_wall_to_the_cursors_side() {
    let mut h = app(r#"wall {"points": [[0, 0], [4000, 0]]}"#);
    topmost(&mut h, "Modify");
    press(&mut h, "Offset");
    click(&mut h, P2(2000.0, 60.0));
    assert_eq!(walls(&h), [(P2(0.0, 0.0), P2(4000.0, 0.0)), (P2(0.0, 1000.0), P2(4000.0, 1000.0))]);
}

#[test]
fn aligned_dimensions_pick_parallel_references_then_place_the_line() {
    let mut h = app(BOX);
    press(&mut h, "Annotate");
    press(&mut h, "Aligned");
    assert!(h.query_by_label("Modify | Place Dimensions").is_some());
    // The face nearest the cursor: the left wall's inner face, then the right wall's; then where the line goes.
    click(&mut h, P2(95.0, 3000.0));
    click(&mut h, P2(7905.0, 3000.0));
    click(&mut h, P2(4000.0, -1000.0));
    let dims = ids(&h, "dimension");
    assert_eq!((dims.len(), field(&h, dims[0], "values")), (1, json!([7800.0])));
    assert_eq!(h.state().tool, Tool::Dimension(DimMode::Aligned, Vec::new()), "the tool stays on for the next one");
    // A wall across the first isn't picked; centre lines are, once Prefer names them.
    h.state_mut().dim_prefer = bimcraft_core::dims::Prefer::WallCentrelines;
    click(&mut h, P2(0.0, 3000.0));
    click(&mut h, P2(4000.0, 0.0));
    click(&mut h, P2(8000.0, 3000.0));
    click(&mut h, P2(4000.0, 3000.0));
    let dims = ids(&h, "dimension");
    assert_eq!((dims.len(), field(&h, dims[1], "values")), (2, json!([8000.0])));
    // Esc drops the references picked, then leaves the tool.
    click(&mut h, P2(0.0, 3000.0));
    key(&mut h, Key::Escape);
    assert_eq!(h.state().tool, Tool::Dimension(DimMode::Aligned, Vec::new()));
    key(&mut h, Key::Escape);
    assert_eq!(h.state().tool, Tool::Modify);
}

#[test]
fn tag_by_category_reads_the_section_of_the_joist_clicked() {
    let mut h =
        app(r#"framing_members {"members":[{"key":"A","role":"joist","width":90,"depth":300,"start":[0,200,500],"end":[4000,200,500]}]}"#);
    press(&mut h, "Annotate");
    press(&mut h, "Tag by Category");
    // A joist below the cut plane is drawn by its outline.
    click(&mut h, P2(2000.0, 245.0));
    let tags = ids(&h, "tag");
    assert_eq!(tags.len(), 1);
    assert_eq!(field(&h, tags[0], "text"), "90 x 300");
}

#[test]
fn tag_by_category_tags_the_door_clicked_and_tag_all_the_rest() {
    let mut h = app(&format!("{BOX}\ndoor {{\"at\": [2000, 0]}}\nwindow {{\"at\": [8000, 3000]}}"));
    press(&mut h, "Annotate");
    press(&mut h, "Tag by Category");
    assert!(h.query_by_label("Modify | Tag").is_some());
    click(&mut h, P2(2000.0, 0.0));
    let tags = ids(&h, "tag");
    assert_eq!((tags.len(), field(&h, tags[0], "text")), (1, json!("1")));
    // Any element: a wall names its type, or the field the Options Bar asks for; one without it says so and makes no tag.
    click(&mut h, P2(5000.0, 0.0));
    let tags_now = ids(&h, "tag");
    assert_eq!(tags_now.len(), 2);
    let wall = find(&h, |e| matches!(e, Element::Wall(w) if w.start == P2(0.0, 0.0)));
    assert_eq!(field(&h, tags_now[1], "text"), field(&h, wall, "type"));
    type_into(&mut h, "Label:", "Height");
    click(&mut h, P2(5000.0, 0.0));
    let tags_now = ids(&h, "tag");
    assert_eq!((tags_now.len(), field(&h, tags_now[2], "text"), field(&h, tags_now[2], "label")), (3, json!("3000"), json!("Height")));
    type_into(&mut h, "Label:", "Colour");
    click(&mut h, P2(5000.0, 0.0));
    assert_eq!(ids(&h, "tag").len(), 3);
    assert!(h.state().status.error && h.state().status.text.contains("Colour"), "{:?}", h.state().status);
    type_into(&mut h, "Label:", "");
    // Tag All, back on the Annotate tab: the window too.
    press(&mut h, "Annotate");
    press_in_panel(&mut h, "Tag", "Tag All");
    press(&mut h, "OK");
    assert_eq!(ids(&h, "tag").len(), 4);
    // A tag drags like anything else; it sat outside, the door swinging in.
    key(&mut h, Key::Escape);
    drag(&mut h, P2(2000.0, -500.0), P2(3000.0, -500.0));
    assert_eq!(field(&h, tags[0], "at"), json!([3000.0, -500.0]));
}

#[test]
fn the_default_3d_view_opens_from_the_toolbar_and_clicks_pick_what_it_shows() {
    let mut h = app(&format!("{BOX}\ndoor {{\"at\": [2000, 0]}}"));
    press(&mut h, "Default 3D View");
    assert_eq!(h.state().sheet, Sheet::View3D);
    assert!(h.query_by_label("3D View: {3D}").is_some(), "Properties shows the view");
    assert!(h.query_by_label("3D Views").is_some(), "the browser lists it");
    let wall = find(&h, |e| matches!(e, Element::Wall(w) if w.start == P2(0.0, 0.0)));
    let door = find(&h, |e| matches!(e, Element::Door(_)));
    let at = h.state().screen3([5000.0, -100.0, 1500.0]);
    click_at(&mut h, at);
    assert_eq!(h.state().selection, [wall], "the south wall's face");
    assert!(h.query_by_label("Modify | Walls").is_some());
    let at = h.state().screen3([2000.0, -25.0, 1000.0]);
    click_at(&mut h, at);
    assert_eq!(h.state().selection, [door], "the door, through its opening");
    let corner = h.state().orbit.rect.min + vec2(4.0, 4.0);
    click_at(&mut h, corner);
    assert!(h.state().selection.is_empty(), "the background selects nothing");
}

#[test]
fn a_click_made_on_the_move_in_3d_picks_what_was_under_the_press_and_leaves_the_camera_alone() {
    let mut h = app_at(&format!("{BOX}\ndoor {{\"at\": [2000, 0]}}"), 0.05);
    press(&mut h, "Default 3D View");
    let wall = find(&h, |e| matches!(e, Element::Wall(w) if w.start == P2(0.0, 0.0)));
    let before = h.state().orbit.camera;
    let on = h.state().screen3([5000.0, -100.0, 1500.0]);
    flick(&mut h, on, on + vec2(70.0, 30.0), Modifiers::NONE);
    assert_eq!(h.state().selection, [wall], "the south wall's face, where the button went down");
    assert_eq!(h.state().orbit.camera, before, "the view did not turn");
}

#[test]
fn in_3d_a_primary_drag_boxes_shift_and_the_middle_button_orbit_the_middle_button_pans_and_the_wheel_zooms() {
    let mut h = app(BOX);
    press(&mut h, "Default 3D View");
    let cam = |h: &Harness<BimApp>| h.state().orbit.camera.unwrap();
    let (start, mid) = (cam(&h), h.state().orbit.rect.center());
    // A primary drag is a selection box, as in a plan, with Shift held or not: the view stays.
    drag_screen(&mut h, mid, mid + vec2(100.0, 0.0), PointerButton::Primary);
    assert_eq!(cam(&h), start, "the primary button doesn't turn the view");
    h.event(Event::ModifiersChanged(Modifiers::SHIFT));
    drag_screen(&mut h, mid, mid + vec2(100.0, 0.0), PointerButton::Primary);
    h.event(Event::ModifiersChanged(Modifiers::NONE));
    assert_eq!(cam(&h), start, "Shift and the primary button don't turn it either");
    drag_screen(&mut h, mid, mid + vec2(0.0, 50.0), PointerButton::Middle);
    let panned = cam(&h);
    assert!(panned.target != start.target && panned.azimuth == start.azimuth, "{panned:?}");
    // Shift and the middle button orbit, as in Revit: 100 px to the right turns the model 40°; dragging down looks from higher up.
    h.event(Event::ModifiersChanged(Modifiers::SHIFT));
    drag_screen(&mut h, mid, mid + vec2(100.0, 0.0), PointerButton::Middle);
    let turned = cam(&h);
    assert!((turned.azimuth - (start.azimuth - 40.0)).abs() < 0.5 && turned.elevation == start.elevation, "{turned:?}");
    drag_screen(&mut h, mid, mid + vec2(0.0, 50.0), PointerButton::Middle);
    h.event(Event::ModifiersChanged(Modifiers::NONE));
    h.run();
    let raised = cam(&h);
    assert!(raised.elevation > turned.elevation + 15.0, "{raised:?}");
    h.hover_at(mid);
    h.event(Event::MouseWheel {
        unit: MouseWheelUnit::Point,
        delta: vec2(0.0, 120.0),
        phase: TouchPhase::Move,
        modifiers: Modifiers::NONE,
        source: egui::MouseWheelSource::Unknown,
    });
    h.run();
    let zoomed = cam(&h);
    assert!(zoomed.scale > raised.scale * 1.2, "{zoomed:?}");
    // Zoom to Fit: the whole model again, from where the camera is now.
    press(&mut h, "Zoom to Fit");
    assert!(cam(&h).scale < zoomed.scale && cam(&h).azimuth == zoomed.azimuth);
}

#[test]
fn in_3d_alt_and_a_primary_drag_pan_and_with_shift_orbit_where_there_is_no_middle_button() {
    let mut h = app(BOX);
    press(&mut h, "Default 3D View");
    let cam = |h: &Harness<BimApp>| h.state().orbit.camera.unwrap();
    let (start, mid) = (cam(&h), h.state().orbit.rect.center());
    // Alt (Option on a Mac) and the primary button are the middle button, which a Mac's trackpad and mouse lack: it pans.
    h.event(Event::ModifiersChanged(Modifiers { alt: true, ..Modifiers::NONE }));
    drag_screen(&mut h, mid, mid + vec2(0.0, 50.0), PointerButton::Primary);
    let panned = cam(&h);
    assert!(panned.target != start.target && panned.azimuth == start.azimuth, "{panned:?}");
    // With Shift too it orbits, as Shift and the middle button do: 100 px to the right turns the model 40°.
    h.event(Event::ModifiersChanged(Modifiers { alt: true, shift: true, ..Modifiers::NONE }));
    drag_screen(&mut h, mid, mid + vec2(100.0, 0.0), PointerButton::Primary);
    h.event(Event::ModifiersChanged(Modifiers::NONE));
    h.run();
    let turned = cam(&h);
    assert!((turned.azimuth - (panned.azimuth - 40.0)).abs() < 0.5 && turned.elevation == panned.elevation, "{turned:?}");
}

#[test]
fn in_3d_a_box_from_the_left_picks_what_lies_wholly_inside_and_from_the_right_what_it_touches() {
    let mut h = app(BOX);
    press(&mut h, "Default 3D View");
    let south = find(&h, |e| matches!(e, Element::Wall(w) if w.start == P2(0.0, 0.0)));
    // Round the south wall, its ends and height and all, from the left: it, and nothing else.
    let corners = [[-300.0, -300.0, -100.0], [8300.0, 300.0, 3300.0], [-300.0, 300.0, 3300.0], [8300.0, -300.0, -100.0]];
    let on: Vec<Pos2> = corners.iter().map(|p| h.state().screen3(*p)).collect();
    let (lo, hi) = on.iter().fold((on[0], on[0]), |(lo, hi), p| (lo.min(*p), hi.max(*p)));
    let before = h.state().orbit.camera;
    drag_screen(&mut h, lo, hi, PointerButton::Primary);
    assert_eq!(h.state().selection, [south], "window: wholly inside");
    assert_eq!(h.state().orbit.camera, before);
    key(&mut h, Key::Escape);
    // From the right, a box over the south wall's middle only: the walls it touches, no more.
    let (a, b) = (h.state().screen3([4500.0, 0.0, 1500.0]), h.state().screen3([3500.0, 0.0, 1500.0]));
    h.event(Event::ModifiersChanged(Modifiers::SHIFT));
    drag_screen(&mut h, a + vec2(0.0, -10.0), b + vec2(0.0, 10.0), PointerButton::Primary);
    h.event(Event::ModifiersChanged(Modifiers::NONE));
    assert_eq!(h.state().selection, [south], "crossing: what it touches");
}

#[test]
fn the_section_tool_draws_a_section_whose_view_opens_from_the_browser_or_a_double_click() {
    let mut h = app_at(BOX, 0.05);
    press(&mut h, "View");
    press(&mut h, "Section");
    assert!(h.query_by_label("Modify | Section").is_some());
    // Drawn west to east across the box: it looks north.
    click(&mut h, P2(-1000.0, 3000.0));
    click(&mut h, P2(9000.0, 3000.0));
    let section = ids(&h, "section");
    assert_eq!((section.len(), field(&h, section[0], "looking")), (1, json!([0.0, 1.0])));
    assert!(h.query_by_label("Sections (Building Section)").is_some());
    browse(&mut h, "Section 1");
    assert_eq!(h.state().sheet, Sheet::Section(section[0]));
    // In the section, points run along its line from its start, and up: the west wall is cut at 1000.
    let west = find(&h, |e| matches!(e, Element::Wall(w) if w.start == P2(0.0, 6000.0)));
    click(&mut h, P2(1060.0, 1500.0));
    assert_eq!(h.state().selection, [west]);
    // Back on the plan, a double click on the section's line opens it again.
    topmost(&mut h, "Level 1");
    assert_eq!(h.state().sheet, Sheet::Plan(100000));
    double_click(&mut h, P2(-500.0, 3000.0));
    assert_eq!(h.state().sheet, Sheet::Section(section[0]));
}

#[test]
fn the_elevation_tool_looks_at_the_wall_clicked_and_turns_round_when_dragged_past_it() {
    let mut h = app(BOX);
    press(&mut h, "View");
    press(&mut h, "Elevation");
    // Beside the building there is nothing to look at: no elevation. (West of it: north of it is under the ribbon.)
    click(&mut h, P2(-2500.0, 3000.0));
    assert!(ids(&h, "elevation").is_empty());
    // The north wall, clicked on its outer half: the mark stands 1.5 m outside its centre line, looking south at it.
    click(&mut h, P2(4000.0, 6050.0));
    let made = ids(&h, "elevation");
    assert_eq!(made.len(), 1);
    assert_eq!((field(&h, made[0], "name"), field(&h, made[0], "looking")), (json!("Elevation 1"), json!([0.0, -1.0])));
    // The wall's centre line, as far as its mitred corners reach.
    assert_eq!(field(&h, made[0], "reference"), json!([[8100.0, 6000.0], [-100.0, 6000.0]]));
    let mid = |h: &Harness<'static, BimApp>| {
        let v = h.state().session.model.section(made[0]).unwrap().clone();
        (v.start + v.end) * 0.5
    };
    assert_eq!(mid(&h), P2(4000.0, 7500.0));
    assert!(h.query_by_label("Elevations (Building Elevation)").is_some());
    // Its mark dragged inside the building, to the wall's other side: it looks north at the same wall, and its line comes
    // over with it, as far from the wall as it was.
    key(&mut h, Key::Escape);
    drag(&mut h, P2(4000.0, 7500.0), P2(4000.0, 4000.0));
    assert_eq!(field(&h, made[0], "mark"), json!([4000.0, 4000.0]));
    assert_eq!(mid(&h), P2(4000.0, 4500.0));
    assert_eq!(field(&h, made[0], "looking"), json!([0.0, 1.0]));
    // Selected, its line shows; dragged off the mark, the line alone moves, the way it looks.
    drag(&mut h, P2(1000.0, 4500.0), P2(1300.0, 2500.0));
    assert_eq!(mid(&h), P2(4000.0, 2500.0));
    assert_eq!(field(&h, made[0], "mark"), json!([4000.0, 4000.0]));
}

#[test]
fn a_selected_sections_far_clip_and_cropped_ends_are_grips_in_plan() {
    let mut h = app(&format!(
        "{BOX}\nsection {{\"start\": [-1000, 3000], \"end\": [9000, 3000], \"depth\": 2000}}\ncrop {{\"view\": \"Section 1\"}}"
    ));
    let section = ids(&h, "section")[0];
    let line = |h: &Harness<'static, BimApp>| {
        let v = h.state().session.model.section(section).unwrap().clone();
        (v.start, v.end, v.depth)
    };
    // A drag goes through the screen's pixels, so a point comes back within a thousandth of a millimetre of where it was meant.
    let is = |h: &Harness<'static, BimApp>, start: P2, end: P2, depth: f64| {
        let (s, e, d) = line(h);
        let near = |a: P2, b: P2| (a.0 - b.0).abs() < 0.01 && (a.1 - b.1).abs() < 0.01;
        assert!(near(s, start) && near(e, end) && d == Some(depth), "{s:?} {e:?} {d:?}, not {start:?} {end:?} {depth}");
    };
    assert_eq!(line(&h), (P2(-1000.0, 3000.0), P2(9000.0, 3000.0), Some(2000.0)));
    h.state_mut().selection = vec![section];
    h.run();
    // The arrows in the middle of the far clip line, 2 m the way it looks (north): dragged, the view sees that much further.
    drag(&mut h, P2(4000.0, 5000.0), P2(4000.0, 5500.0));
    is(&h, P2(-1000.0, 3000.0), P2(9000.0, 3000.0), 2500.0);
    // The grip at its end, along the line only.
    drag(&mut h, P2(9000.0, 3000.0), P2(8500.0, 3400.0));
    is(&h, P2(-1000.0, 3000.0), P2(8500.0, 3000.0), 2500.0);
    // Uncropped it has no grips at its ends: a drag there moves it whole.
    h.state_mut().run("crop", json!({"view": section, "region": null}));
    h.run();
    drag(&mut h, P2(8500.0, 3000.0), P2(8500.0, 3500.0));
    is(&h, P2(-1000.0, 3500.0), P2(8500.0, 3500.0), 2500.0);
}

#[test]
fn the_camera_tool_makes_a_perspective_3d_view_from_an_eye_and_a_target() {
    let mut h = app_at(BOX, 0.05);
    press(&mut h, "View");
    press(&mut h, "Camera");
    assert!(h.query_by_label("Modify | Camera").is_some());
    // The eye west of the box, at a person's height; the target inside it.
    click(&mut h, P2(-1000.0, 3000.0));
    click(&mut h, P2(4000.0, 3000.0));
    let made = ids(&h, "view3d");
    assert_eq!(made.len(), 1);
    assert_eq!(field(&h, made[0], "name"), json!("Camera 1"));
    // The eye and target stand where they were clicked, at the Options Bar's heights over Level 1.
    assert_eq!(field(&h, made[0], "camera"), json!({"eye": [-1000.0, 3000.0, 1600.0], "target": [4000.0, 3000.0, 1200.0]}));
    assert_eq!(field(&h, made[0], "perspective"), json!({"lens": 35.0, "on": true}));
    // It opens in the 3D tab, which now shows that camera view.
    assert_eq!(h.state().sheet, Sheet::View3D);
    assert_eq!(h.state().active_3d(), Some(made[0]));
    // The browser lists it under 3D Views; its entry opens it again.
    topmost(&mut h, "Level 1");
    assert_eq!(h.state().sheet, Sheet::Plan(100000));
    assert!(h.query_by_label("3D Views").is_some());
    browse_entry(&mut h, "Camera 1");
    assert_eq!((h.state().sheet, h.state().active_3d()), (Sheet::View3D, Some(made[0])));
    // Properties shows the camera's Focal Length (its angle of view); typing a new one changes the lens, keeping the view.
    assert!(h.query_by_label("Focal Length").is_some());
    type_into(&mut h, "Focal Length", "50");
    h.key_press(Key::Enter);
    h.run();
    assert_eq!(field(&h, made[0], "perspective")["lens"], json!(50.0));
    assert_eq!(ids(&h, "view3d"), made, "the same view, relensed");
    // The camera shows on its level's plan: clicking its mark selects it, and the menu opens its view.
    topmost(&mut h, "Level 1");
    click(&mut h, P2(-1000.0, 3000.0));
    assert_eq!(h.state().selection, vec![made[0]], "its mark is picked on the plan");
    // Dragging the line between eye and target moves the camera as a whole, each point keeping its height.
    let from = h.state().screen(P2(1500.0, 3000.0));
    drag_screen(&mut h, from, from + vec2(60.0, 0.0), PointerButton::Primary);
    h.run();
    let dragged = field(&h, made[0], "camera");
    assert_eq!(dragged["eye"][2], json!(1600.0), "its height stays");
    assert_ne!(dragged["eye"], json!([-1000.0, 3000.0, 1600.0]), "the line drags the camera with it");
    assert_eq!(h.state().selection, vec![made[0]], "the camera stays selected");
    let items: Vec<_> = h.state().context_items().into_iter().flatten().collect();
    assert!(items.iter().any(|i| i.action == Action::OpenView && i.enabled), "the menu offers Open Camera View");
    h.state_mut().act(Action::OpenView);
    h.run();
    assert_eq!((h.state().sheet, h.state().active_3d()), (Sheet::View3D, Some(made[0])));
    // Orbiting writes the camera's eye and target back, so leaving and returning stands it where it was left.
    let before = field(&h, made[0], "camera");
    let mid = h.state().orbit.rect.center();
    orbit_screen(&mut h, mid, mid + vec2(90.0, 0.0));
    h.run();
    let after = field(&h, made[0], "camera");
    assert_ne!(after, before, "the orbit moved the camera's eye and target");
    topmost(&mut h, "Level 1");
    browse_entry(&mut h, "Camera 1");
    assert_eq!((h.state().sheet, h.state().active_3d()), (Sheet::View3D, Some(made[0])));
    let eye = h.state().orbit.camera.unwrap().eye().unwrap();
    let stored: Vec<f64> = after["eye"].as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).collect();
    assert!(eye.iter().zip(&stored).all(|(a, b)| (a - b).abs() < 0.1), "it comes back to where it was left: {eye:?} vs {stored:?}");
}

#[test]
fn a_camera_views_mark_on_the_plan_edits_its_camera_in_properties() {
    let mut h = app_at(BOX, 0.05);
    press(&mut h, "View");
    press(&mut h, "Camera");
    click(&mut h, P2(-1000.0, 3000.0));
    click(&mut h, P2(4000.0, 3000.0));
    let made = ids(&h, "view3d");
    assert_eq!(made.len(), 1);
    let id = made[0];
    // On its level's plan its mark picks the view, and Properties shows the camera itself, not a dead azimuth or elevation.
    topmost(&mut h, "Level 1");
    click(&mut h, P2(-1000.0, 3000.0));
    assert_eq!(h.state().selection, vec![id]);
    for label in ["View Name", "Eye", "Target", "Focal Length"] {
        assert!(h.query_by_label(label).is_some(), "Properties shows {label}");
    }
    assert!(h.query_by_label("Azimuth (°)").is_none(), "a camera view has no azimuth to edit");
    assert!(h.query_by_label("Elevation (°)").is_none(), "a camera view has no elevation to edit");
    // Focal Length is its lens, changed with its points kept.
    type_into(&mut h, "Focal Length", "50");
    h.key_press(Key::Enter);
    h.run();
    assert_eq!(field(&h, id, "perspective")["lens"], json!(50.0));
    assert_eq!(field(&h, id, "camera")["eye"], json!([-1000.0, 3000.0, 1600.0]));
    // Eye and Target are points in the project's units (mm here).
    type_into(&mut h, "Eye", "-2000, 3000, 2500");
    h.key_press(Key::Enter);
    h.run();
    assert_eq!(field(&h, id, "camera")["eye"], json!([-2000.0, 3000.0, 2500.0]));
    assert_eq!(field(&h, id, "camera")["target"], json!([4000.0, 3000.0, 1200.0]));
    type_into(&mut h, "Target", "4000, 2000, 1500");
    h.key_press(Key::Enter);
    h.run();
    assert_eq!(field(&h, id, "camera")["target"], json!([4000.0, 2000.0, 1500.0]));
    // Its name: the view keeps its id, and the old name is gone.
    type_into(&mut h, "View Name", "Camera West");
    h.key_press(Key::Enter);
    h.run();
    assert_eq!((field(&h, id, "name"), ids(&h, "view3d")), (json!("Camera West"), made));
    // The mark stood where its eye was: it has moved with it, and picks there.
    click(&mut h, P2(-2000.0, 3000.0));
    assert_eq!(h.state().selection, vec![id]);
    // Opened, the same panel shows the same values; changing one there updates the camera on screen and is not written back
    // over by the settled hand.
    let items: Vec<_> = h.state().context_items().into_iter().flatten().collect();
    assert!(items.iter().any(|i| i.action == Action::OpenView && i.enabled));
    h.state_mut().act(Action::OpenView);
    h.run();
    assert_eq!((h.state().sheet, h.state().active_3d()), (Sheet::View3D, Some(id)));
    assert!(h.query_by_label("Eye").is_some() && h.query_by_label("Target").is_some());
    type_into(&mut h, "Eye", "-3000, 3000, 2400");
    h.key_press(Key::Enter);
    h.run();
    h.run();
    h.run();
    assert_eq!(field(&h, id, "camera")["eye"], json!([-3000.0, 3000.0, 2400.0]), "the settled hand didn't write the old eye back");
    assert_eq!(field(&h, id, "camera")["target"], json!([4000.0, 2000.0, 1500.0]));
    let eye = h.state().orbit.camera.unwrap().eye().unwrap();
    assert!(eye.iter().zip([-3000.0, 3000.0, 2400.0]).all(|(a, b)| (a - b).abs() < 0.1), "the picture stands at the new eye: {eye:?}");
    type_into(&mut h, "Focal Length", "80");
    h.key_press(Key::Enter);
    h.run();
    h.run();
    assert_eq!(field(&h, id, "perspective")["lens"], json!(80.0));
    assert_eq!(h.state().orbit.camera.unwrap().lens, Some(80.0), "the picture is seen through the new lens");
}

#[test]
fn a_camera_view_follows_its_mark_dragged_on_the_plan() {
    let mut h = app_at(BOX, 0.05);
    press(&mut h, "View");
    press(&mut h, "Camera");
    click(&mut h, P2(-1000.0, 3000.0));
    click(&mut h, P2(4000.0, 3000.0));
    let made = ids(&h, "view3d");
    assert_eq!(made.len(), 1);
    let id = made[0];
    // The 3D view is open; back on the plan its mark is dragged.
    topmost(&mut h, "Level 1");
    assert_eq!(h.state().sheet, Sheet::Plan(100000));
    assert_eq!(h.state().active_3d(), Some(id), "the camera view is still the one the 3D tab holds");
    click(&mut h, P2(-1000.0, 3000.0));
    assert_eq!(h.state().selection, vec![id]);
    let from = h.state().screen(P2(1500.0, 3000.0));
    drag_screen(&mut h, from, from + vec2(80.0, 0.0), PointerButton::Primary);
    h.run();
    let dragged = field(&h, id, "camera");
    let old = [-1000.0, 3000.0, 1600.0];
    assert!(!same_point(eye_of(&dragged), old), "the line moves the camera");
    // Back in the 3D tab: it stands where the camera now is, and the old position it showed isn't written back over the drag.
    topmost(&mut h, "Camera 1");
    h.run();
    h.run();
    assert_eq!(h.state().sheet, Sheet::View3D);
    assert_eq!(field(&h, id, "camera"), dragged, "the dragged camera stays");
    let eye = h.state().orbit.camera.unwrap().eye().unwrap();
    assert!(same_point(eye, eye_of(&dragged)), "the picture stands at the dragged camera: {eye:?} vs {:?}", eye_of(&dragged));
}

#[test]
fn a_camera_view_in_a_window_of_its_own_follows_its_mark_dragged_on_the_plan() {
    let mut h = app_at(BOX, 0.05);
    h.set_size(vec2(2000.0, 900.0));
    h.run();
    press(&mut h, "View");
    press(&mut h, "Camera");
    click(&mut h, P2(-1000.0, 3000.0));
    click(&mut h, P2(4000.0, 3000.0));
    let made = ids(&h, "view3d");
    let id = made[0];
    // The 3D view floats over the plan, which is then the active view.
    assert!(h.state().views.len() >= 2 && h.state().views.contains(&Sheet::View3D));
    h.state_mut().float_view(Sheet::View3D, pos2(1200.0, 300.0));
    h.run();
    topmost(&mut h, "Level 1");
    assert_eq!(h.state().sheet, Sheet::Plan(100000));
    click(&mut h, P2(-1000.0, 3000.0));
    let from = h.state().screen(P2(1500.0, 3000.0));
    drag_screen(&mut h, from, from + vec2(80.0, 0.0), PointerButton::Primary);
    h.run();
    let dragged = field(&h, id, "camera");
    let old = [-1000.0, 3000.0, 1600.0];
    assert!(!same_point(eye_of(&dragged), old), "the line moves the camera");
    // The window of its own follows at once, and writes nothing of its own back over the drag.
    h.run();
    h.run();
    assert_eq!(field(&h, id, "camera"), dragged, "the floating view didn't put the old camera back");
    let eye = h.state().orbit.camera.unwrap().eye().unwrap();
    assert!(same_point(eye, eye_of(&dragged)), "the floating picture stands at the dragged camera: {eye:?} vs {:?}", eye_of(&dragged));
}

#[test]
fn sheets_take_views_from_the_view_tab_and_viewports_move_and_open() {
    let mut h = app_at(BOX, 0.05);
    press(&mut h, "View");
    press(&mut h, "Sheet");
    // New Sheet: the title block picked, the project's first.
    press(&mut h, "OK");
    let sheets = ids(&h, "sheet");
    assert_eq!((sheets.len(), field(&h, sheets[0], "number")), (1, json!("A101")));
    assert_eq!(h.state().sheet, Sheet::Paper(sheets[0]));
    assert!(h.query_by_label("Sheets (all)").is_some());
    assert_eq!(h.query_all_by_label("A101 - Unnamed").count(), 2, "its entry in the browser, and its tab");
    // Place View offers the views on no sheet yet.
    press(&mut h, "View");
    press_in_panel(&mut h, "Sheet Composition", "Place View");
    press(&mut h, "Floor Plan: Level 1");
    let vp = ids(&h, "viewport");
    assert_eq!((vp.len(), field(&h, vp[0], "view")), (1, json!(100000)));
    // Points on a sheet are paper mm: the viewport, picked anywhere over it, drags 40 mm right.
    let at = field(&h, vp[0], "at");
    let (x, y) = (at[0].as_f64().unwrap(), at[1].as_f64().unwrap());
    drag(&mut h, P2(x, y), P2(x + 40.0, y));
    assert_eq!(field(&h, vp[0], "at"), json!([x + 40.0, y]));
    assert!(h.query_by_label("Modify | Viewports").is_some());
    // A double click on it opens its view.
    double_click(&mut h, P2(x + 40.0, y));
    assert_eq!(h.state().sheet, Sheet::Plan(100000));
}

#[test]
fn place_view_offers_a_schedule_on_every_sheet_but_those_it_is_on() {
    let mut h = app(BOX);
    let new_sheet = |h: &mut Harness<BimApp>| {
        press(h, "View");
        press(h, "Sheet");
        press(h, "OK");
        press(h, "View");
        press_in_panel(h, "Sheet Composition", "Place View");
    };
    new_sheet(&mut h);
    press(&mut h, "Schedule: Door Schedule");
    press_in_panel(&mut h, "Sheet Composition", "Place View");
    assert!(h.query_by_label("Schedule: Door Schedule").is_none(), "it's on this sheet");
    press(&mut h, "Floor Plan: Level 1");
    // On the second sheet the schedule is offered again, the plan not.
    new_sheet(&mut h);
    assert!(h.query_by_label("Floor Plan: Level 1").is_none());
    press(&mut h, "Schedule: Door Schedule");
    assert_eq!((ids(&h, "viewport").len(), ids(&h, "schedule").len()), (3, 1));
}

#[test]
fn a_viewport_follows_its_views_scale_until_it_is_given_one() {
    use egui_kittest::kittest::NodeT;
    let mut h = app(BOX);
    press(&mut h, "View");
    press(&mut h, "Sheet");
    // New Sheet: the title block picked, the project's first.
    press(&mut h, "OK");
    let sheet = ids(&h, "sheet")[0];
    press(&mut h, "View");
    press_in_panel(&mut h, "Sheet Composition", "Place View");
    press(&mut h, "Floor Plan: Level 1");
    let vp = ids(&h, "viewport")[0];
    let size = |h: &Harness<BimApp>| field(h, vp, "size");
    let at = field(&h, vp, "at");
    let (x, y) = (at[0].as_f64().unwrap(), at[1].as_f64().unwrap());
    let at_a_hundred = size(&h);
    // The view's own scale, from its control bar: the viewport on the sheet takes it.
    h.state_mut().open_sheet(Sheet::Plan(100000));
    h.run();
    press(&mut h, "Scale");
    press(&mut h, "1 : 50");
    h.state_mut().open_sheet(Sheet::Paper(sheet));
    h.run();
    assert_ne!(size(&h), at_a_hundred, "the viewport takes the view's new scale");
    // Its Properties say so: placed at the view's scale, it follows it.
    click(&mut h, P2(x, y));
    assert_eq!(
        h.get_by_role_and_label(Role::CheckBox, "Follow View Scale").accesskit_node().toggled(),
        Some(egui::accesskit::Toggled::True),
        "placed at the view's scale, it follows it"
    );
    // Given a scale of its own (Follow View Scale unticked): it keeps it, whatever the view's scale.
    pick(&mut h, Role::CheckBox, "Follow View Scale");
    assert_eq!(field(&h, vp, "follow_scale"), json!(false));
    let pinned = size(&h);
    h.state_mut().run("scale", json!({"view": 100000, "scale": 20}));
    h.run();
    assert_eq!(size(&h), pinned, "given a scale of its own, it keeps it");
    // Told to follow again, it takes the view's scale now.
    pick(&mut h, Role::CheckBox, "Follow View Scale");
    assert_eq!(field(&h, vp, "follow_scale"), json!(true));
    assert_eq!(field(&h, vp, "scale"), json!(20.0));
    assert_ne!(size(&h), pinned);
}

#[test]
fn columns_go_where_clicked_up_to_the_options_bars_height() {
    let mut h = app(BOX);
    tool(&mut h, "Column");
    assert!(h.query_by_label("Modify | Place Column").is_some());
    click(&mut h, P2(4000.0, 3000.0));
    let col = ids(&h, "column");
    assert_eq!((col.len(), field(&h, col[0], "at"), field(&h, col[0], "top_level")), (1, json!([4000.0, 3000.0]), json!(100001)));
    // Unconnected, at a height typed: its own Height, not the Wall tool's.
    h.get_by_role_and_label(Role::ComboBox, "Height:").click();
    h.run();
    press(&mut h, "Unconnected");
    h.get_by_role_and_label(Role::TextInput, "Height:").focus();
    h.run();
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    h.get_by_role_and_label(Role::TextInput, "Height:").type_text("2500");
    h.run();
    click(&mut h, P2(2000.0, 3000.0));
    let col = ids(&h, "column");
    assert_eq!((field(&h, col[1], "top_level"), field(&h, col[1], "height")), (json!(null), json!(2500.0)));
    tool(&mut h, "Wall");
    assert!(h.query_by_role_and_label(Role::TextInput, "Height:").is_none(), "the Wall tool still goes up to the next level");
    // Selected, its palette.
    key(&mut h, Key::Escape);
    key(&mut h, Key::Escape);
    click(&mut h, P2(4000.0, 3000.0));
    assert_eq!(h.state().selection, [col[0]]);
    assert!(h.query_by_label("Modify | Columns").is_some() && h.query_by_label("Top Level").is_some());
}

#[test]
fn stairs_start_where_clicked_and_climb_toward_the_second_click() {
    let mut h = app(BOX);
    tool(&mut h, "Stair");
    assert!(h.query_by_label("Modify | Create Stair").is_some());
    type_into(&mut h, "Width:", "1200");
    click(&mut h, P2(1000.0, 1000.0));
    assert!(ids(&h, "stair").is_empty(), "the first click starts it");
    // Past the end of a run of all its risers: one straight run.
    click(&mut h, P2(1000.0, 6000.0));
    let st = ids(&h, "stair");
    assert_eq!((st.len(), field(&h, st[0], "angle"), field(&h, st[0], "width")), (1, json!(90.0), json!(1200.0)));
    assert_eq!(
        (field(&h, st[0], "risers"), field(&h, st[0], "top_level"), field(&h, st[0], "landings")),
        (json!(17), json!(100001), Value::Null),
        "up to Level 2, in risers of 180 at most"
    );
    assert_eq!(ids(&h, "railing").len(), 2, "with its railings, as the Options Bar says");
    assert_eq!(h.state().tool, Tool::Stair(Vec::new()), "ready for the next one");
}

#[test]
fn a_stair_run_ends_where_clicked_and_the_next_goes_on_from_the_corner() {
    let mut h = app(BOX);
    tool(&mut h, "Stair");
    press(&mut h, "Railings");
    // 7 treads north; then east, short of its top: the corner is a landing, and the stair waits.
    click(&mut h, P2(1000.0, 1000.0));
    click(&mut h, P2(1000.0, 2960.0));
    assert!(ids(&h, "stair").is_empty(), "risers are left: the next flight waits");
    click(&mut h, P2(3000.0, 2960.0));
    assert!(ids(&h, "stair").is_empty(), "risers are left still");
    // On east, past its top: done.
    click(&mut h, P2(7900.0, 2960.0));
    let st = ids(&h, "stair");
    assert_eq!(st.len(), 1);
    assert_eq!(field(&h, st[0], "path").as_array().map(Vec::len), Some(3));
    assert!(ids(&h, "railing").is_empty(), "Railings off");
}

#[test]
fn ramps_climb_at_the_options_bars_slope_and_turn_at_landings() {
    let mut h = app(BOX);
    tool(&mut h, "Ramp");
    assert!(h.query_by_label("Modify | Create Ramp").is_some());
    h.get_by_role_and_label(Role::ComboBox, "Height:").click();
    h.run();
    press(&mut h, "Unconnected");
    h.get_by_role_and_label(Role::TextInput, "Height:").focus();
    h.run();
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    h.get_by_role_and_label(Role::TextInput, "Height:").type_text("600");
    h.run();
    type_into(&mut h, "Slope:", "10");
    // A flight east at 10%, a landing north, then a flight back west: done where it reaches its top.
    click(&mut h, P2(1000.0, 1000.0));
    click(&mut h, P2(4600.0, 1000.0));
    press(&mut h, "Landing");
    click(&mut h, P2(4600.0, 2400.0));
    assert!(ids(&h, "ramp").is_empty());
    press(&mut h, "Flight");
    click(&mut h, P2(-2000.0, 2400.0));
    let r = ids(&h, "ramp");
    assert_eq!((r.len(), field(&h, r[0], "height")), (1, json!(600.0)));
    let path = field(&h, r[0], "path");
    assert_eq!(path.as_array().map(Vec::len), Some(3), "{path}");
    assert_eq!(path[1]["landing"], json!(true));
    // The last flight is cut short where it reaches the top, before the point clicked.
    assert!(path[2]["to"][0].as_f64().is_some_and(|x| x > -2000.0 && x < 4600.0), "{path}");
    assert_eq!(ids(&h, "railing").len(), 2, "with its railings");
}

#[test]
fn the_railing_tool_follows_a_stair_picked_or_a_path_clicked() {
    let mut h = app(&format!("{BOX}\nstair {{\"start\": [1000, 1000], \"end\": [1000, 2000]}}"));
    let stair = ids(&h, "stair")[0];
    tool(&mut h, "Railing");
    assert!(h.query_by_label("Modify | Create Railing Path").is_some());
    // The stair picked: a railing down each side.
    click(&mut h, P2(1000.0, 3000.0));
    let on: Vec<Id> = ids(&h, "railing");
    assert_eq!(on.len(), 2);
    assert!(on.iter().all(|r| field(&h, *r, "host") == json!(stair)));
    // A path clicked away from it, then Enter: one railing along it, on the plan's level.
    click(&mut h, P2(4000.0, 4000.0));
    click(&mut h, P2(7000.0, 4000.0));
    click(&mut h, P2(7000.0, 5500.0));
    key(&mut h, Key::Enter);
    let path = ids(&h, "railing")[2];
    assert_eq!(field(&h, path, "path"), json!([[4000.0, 4000.0], [7000.0, 4000.0], [7000.0, 5500.0]]));
}

#[test]
fn the_roof_tool_draws_its_contour_on_the_level_above() {
    let mut h = app(BOX);
    tool(&mut h, "Roof");
    assert!(h.query_by_label("Modify | Create Roof Footprint").is_some());
    type_into(&mut h, "Slope:", "40");
    press(&mut h, "Gable");
    press(&mut h, "Rectangle");
    click(&mut h, P2(1000.0, 1000.0));
    click(&mut h, P2(7000.0, 5000.0));
    press(&mut h, "Finish Edit Mode");
    let roof = ids(&h, "roof");
    assert_eq!(roof.len(), 1, "{}", h.state().status.text);
    assert_eq!(
        (field(&h, roof[0], "level"), field(&h, roof[0], "slope"), field(&h, roof[0], "gable")),
        (json!(100001), json!(40.0), json!(true))
    );
    assert_eq!(h.state().selection, roof, "finished, the roof is selected");
    assert!(h.query_by_label("Modify | Roofs").is_some() && h.query_by_label("Slope").is_some());
}

#[test]
fn the_roof_tool_leaves_a_courtyard_open_inside_a_loop_of_walls_standing_free() {
    let mut h = app(r#"wall {"points": [[0, 0], [16000, 0], [16000, 16000], [0, 16000]], "closed": true}
wall {"points": [[6000, 6000], [10000, 6000], [10000, 10000], [6000, 10000]], "closed": true}"#);
    tool(&mut h, "Roof");
    press(&mut h, "Rectangle");
    click(&mut h, P2(0.0, 0.0));
    click(&mut h, P2(16000.0, 16000.0));
    press(&mut h, "Rectangle");
    click(&mut h, P2(6000.0, 6000.0));
    click(&mut h, P2(10000.0, 10000.0));
    press(&mut h, "Finish Edit Mode");
    let roof = ids(&h, "roof");
    assert_eq!(roof.len(), 1, "{}", h.state().status.text);
    assert_eq!(field(&h, roof[0], "courtyards").as_array().map(Vec::len), Some(1));
}

#[test]
fn files_the_system_opens_open_as_from_the_menu_and_quit_asks_first() {
    // macOS hands the app a file Finder opened, and Quit from the Dock, as Apple events, not arguments.
    use crate::OsEvent;
    use std::{cell::RefCell, rc::Rc};
    let dir = std::env::temp_dir().join(format!("bimcraft-ui-os-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (house, box_) = (dir.join("house.bimcraft"), dir.join("box.bimcraft"));
    for (script, path) in [(SAMPLE, &house), (BOX, &box_)] {
        let mut s = Session::new();
        s.script(script).unwrap();
        s.execute("save", &json!({"path": path})).unwrap();
    }
    let mut h = app(BOX);
    let inbox: Rc<RefCell<Vec<OsEvent>>> = Rc::default();
    let queue = Rc::clone(&inbox);
    h.state_mut().os_events = Some(Box::new(move || queue.borrow_mut().drain(..).collect()));
    let wall = |h: &mut Harness<BimApp>| h.state_mut().session.execute("wall", &json!({"points": [[0, 0], [0, 9000]]})).unwrap();
    wall(&mut h);
    inbox.borrow_mut().push(OsEvent::Open(house.clone()));
    h.run();
    assert_eq!(walls(&h).len(), 7, "the opened project comes forward, the unsaved one stays open behind");
    assert_eq!(h.state().session.path.as_deref(), Some(house.as_path()));
    assert_eq!(h.state().project_count(), 2);
    inbox.borrow_mut().push(OsEvent::Open(box_.clone()));
    h.run();
    assert_eq!(walls(&h).len(), 4, "another project tab again");
    assert_eq!(h.state().project_count(), 3);
    wall(&mut h);
    inbox.borrow_mut().push(OsEvent::Quit);
    h.run();
    assert!(h.query_by_label_contains("Save changes").is_some(), "Quit asks about unsaved changes, as closing the window does");
    press(&mut h, "Cancel");
    assert_eq!(walls(&h).len(), 5);
    let _ = std::fs::remove_dir_all(&dir);
}

/// File > Open Recent: a submenu's label reads out its arrow too, "Open Recent".
fn open_recent(h: &mut Harness<BimApp>) {
    h.get_by_label_contains("Open Recent").click();
    h.run();
}

/// Where a test keeps its recent files, and a folder with two projects to open.
fn recent_rig(tag: &str) -> (Harness<'static, BimApp>, std::path::PathBuf, std::path::PathBuf) {
    let dir = std::env::temp_dir().join(format!("bimcraft-ui-recent-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut h = app(SAMPLE);
    let file = dir.join("recent.json");
    h.state_mut().keep_recent_in(file.clone());
    (h, dir, file)
}

#[test]
fn a_window_told_of_no_file_keeps_no_recent_files_and_offers_none() {
    let mut h = app(SAMPLE);
    let dir = std::env::temp_dir().join(format!("bimcraft-ui-recent-none-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    assert!(h.state_mut().save_to(&dir.join("a.bimcraft")));
    assert!(h.state().recent.paths().is_empty(), "so no test writes the user's own list");
    press(&mut h, "File");
    assert!(h.query_by_label("Open Recent").is_some());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn saved_and_opened_projects_are_listed_in_open_recent_newest_first_and_exports_are_not() {
    let (mut h, dir, file) = recent_rig("list");
    for name in ["a.bimcraft", "b.bimcraft", "plan.png", "house.pdf", "house.ifc", "scene.glb"] {
        assert!(h.state_mut().save_to(&dir.join(name)), "{name}");
    }
    // An IFC or glTF export leaves the project unsaved and is not a file to come back to.
    let names = |h: &Harness<BimApp>| h.state().recent.labels();
    assert_eq!(names(&h), ["b.bimcraft", "a.bimcraft"]);
    // Opening one moves it to the top; an IFC file that is opened (imported) is listed too.
    assert!(h.state_mut().open_path(&dir.join("a.bimcraft")));
    assert!(h.state_mut().open_path(&dir.join("house.ifc")));
    assert!(h.state_mut().open_path(&dir.join("a.bimcraft")));
    assert_eq!(names(&h), ["a.bimcraft", "house.ifc", "b.bimcraft"], "once each, though the window was started over each time");
    // The list is in the file, for the next time the app starts.
    let mut next = BimApp::new(Session::new());
    next.keep_recent_in(file);
    assert_eq!(next.recent.labels(), ["a.bimcraft", "house.ifc", "b.bimcraft"]);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn choosing_a_recent_file_opens_it_as_another_tab_beside_unsaved_work() {
    let (mut h, dir, _) = recent_rig("choose");
    let first = h.state().project_seq;
    assert!(h.state_mut().save_to(&dir.join("sample.bimcraft")));
    // The project goes on as another file, and gains a wall it hasn't saved.
    assert!(h.state_mut().save_to(&dir.join("other.bimcraft")));
    h.state_mut().session.execute("wall", &json!({"points": [[0, 0], [4000, 0]]})).unwrap();
    let walls_now = walls(&h).len();
    press(&mut h, "File");
    open_recent(&mut h);
    press(&mut h, "sample.bimcraft");
    assert_eq!(walls(&h).len(), walls_now - 1, "the saved project, without the wall added since, comes forward");
    assert_eq!(h.state().session.path.as_deref(), Some(dir.join("sample.bimcraft").as_path()));
    assert_eq!(h.state().project_count(), 2, "the unsaved project stayed open");
    assert_eq!(h.state().recent.labels(), ["sample.bimcraft", "other.bimcraft"], "the list survived starting the window over");
    // The file of a project open already brings that project forward, its unsaved wall and all, rather than a second copy.
    press(&mut h, "File");
    open_recent(&mut h);
    press(&mut h, "other.bimcraft");
    assert_eq!(h.state().project_seq, first);
    assert_eq!(h.state().project_count(), 2, "no second copy of other.bimcraft");
    assert_eq!(walls(&h).len(), walls_now, "with its unsaved wall");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_recent_file_that_has_gone_is_said_and_dropped_and_clear_empties_the_list() {
    let (mut h, dir, file) = recent_rig("gone");
    for name in ["gone.bimcraft", "kept.bimcraft"] {
        assert!(h.state_mut().save_to(&dir.join(name)));
    }
    std::fs::remove_file(dir.join("gone.bimcraft")).unwrap();
    press(&mut h, "File");
    open_recent(&mut h);
    press(&mut h, "gone.bimcraft");
    assert!(h.state().status.error, "{}", h.state().status.text);
    assert_eq!(h.state().recent.labels(), ["kept.bimcraft"]);
    assert_eq!(listed_in(&file), 1, "and the file says so");
    press(&mut h, "File");
    open_recent(&mut h);
    press(&mut h, "Clear Recent Files");
    assert!(h.state().recent.paths().is_empty());
    assert_eq!(listed_in(&file), 0);
    let _ = std::fs::remove_dir_all(&dir);
}

fn listed_in(file: &std::path::Path) -> usize {
    crate::recent::Recent::load(file).paths().len()
}

#[test]
fn opening_an_ifc_file_imports_it_and_says_what_came_in() {
    let mut h = app(SAMPLE);
    let dir = std::env::temp_dir().join(format!("bimcraft-ui-ifc-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let ifc = dir.join("house.ifc");
    assert!(h.state_mut().save_to(&ifc));
    assert!(h.state_mut().open_path(&ifc));
    h.run();
    assert_eq!(ids(&h, "wall").len(), 7);
    assert_eq!(h.state().session.path, None, "an import is a new project: Save asks where");
    let note = h.state().status.text.clone();
    assert!(!h.state().status.error && note.contains("7 walls") && note.contains("house.ifc"), "{note}");
    assert!(h.query_by_label("Note").is_some(), "shown over the view until dismissed");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn dark_mode_turns_the_window_and_the_drawing_dark() {
    use bimcraft_core::render::{PAPER, Rgb};
    let mut h = app(BOX);
    assert!(!crate::style::dark(), "light, as the system's theme is here");
    press(&mut h, "View");
    press(&mut h, "Dark Mode");
    assert!(!crate::style::dark(), "opening the menu leaves the current theme in place");
    pick(&mut h, Role::RadioButton, "Dark");
    assert!(crate::style::dark() && h.ctx.theme() == egui::Theme::Dark);
    // Ink light on a dark ground, the grid still blue.
    let (ground, ink, grid) = (crate::canvas::color(PAPER), crate::canvas::color(Rgb(25, 25, 25)), crate::canvas::color(Rgb(60, 100, 150)));
    assert!(ground.r() < 40 && ink.r() > 200 && grid.b() > grid.r() + 40, "{ground:?} {ink:?} {grid:?}");
    assert_eq!(crate::style::pal().surface, crate::style::DARK.surface);
    press(&mut h, "Dark Mode");
    pick(&mut h, Role::RadioButton, "Light");
    assert!(!crate::style::dark() && crate::canvas::color(PAPER) == egui::Color32::WHITE);
}

#[test]
fn dark_ui_with_light_canvas_is_shared_with_settings_and_survives_new_projects() {
    use bimcraft_core::render::{PAPER, Rgb};
    use egui_kittest::kittest::NodeT;
    let mut h = app(BOX);
    press(&mut h, "View");
    press(&mut h, "Dark Mode");
    pick(&mut h, Role::RadioButton, "Dark UI, Light Canvas");
    assert!(crate::style::dark() && h.ctx.theme() == egui::Theme::Dark);
    assert_eq!(crate::style::pal().surface, crate::style::DARK.surface);
    assert_eq!(crate::canvas::color(PAPER), egui::Color32::WHITE);
    assert_eq!(crate::canvas::color(Rgb(25, 25, 25)), egui::Color32::from_gray(25));
    assert!(h.query_by_label("Dark UI, Light Canvas").is_none(), "menu closes after choosing");
    press(&mut h, "Settings");
    assert_eq!(
        h.get_by_role_and_label(Role::RadioButton, "Dark UI, Light Canvas").accesskit_node().toggled(),
        Some(egui::accesskit::Toggled::True)
    );
    pick(&mut h, Role::RadioButton, "Dark");
    assert!(crate::canvas::color(PAPER).r() < 40);
    pick(&mut h, Role::RadioButton, "Dark UI, Light Canvas");
    press(&mut h, "Close");
    h.state_mut().reopened();
    h.run();
    assert!(crate::style::dark());
    assert_eq!(crate::canvas::color(PAPER), egui::Color32::WHITE);
    press(&mut h, "View");
    press(&mut h, "Dark Mode");
    pick(&mut h, Role::RadioButton, "As the System");
    assert_eq!(h.ctx.options(|o| o.theme_preference), egui::ThemePreference::System);
    assert!(!crate::style::dark());
}

#[test]
fn text_notes_go_where_clicked_in_plans_sections_and_sheets() {
    let mut h = app_at(&format!("{BOX}\nsection {{\"start\": [-1000, 3000], \"end\": [9000, 3000]}}\nsheet {{}}"), 0.05);
    let (section, sheet) = (ids(&h, "section")[0], ids(&h, "sheet")[0]);
    press(&mut h, "Annotate");
    press(&mut h, "Text");
    assert!(h.query_by_label("Modify | Place Text").is_some());
    // With nothing typed in the Options Bar, a click opens the note on the canvas; left empty, it makes nothing.
    click(&mut h, P2(2000.0, 2000.0));
    assert!(h.state().note_edit.is_some());
    key(&mut h, Key::Escape);
    assert!(ids(&h, "text").is_empty() && h.state().note_edit.is_none());
    type_into(&mut h, "Text:", "Tiled floor");
    click(&mut h, P2(2000.0, 2000.0));
    let notes = ids(&h, "text");
    assert_eq!(
        (field(&h, notes[0], "text"), field(&h, notes[0], "at"), field(&h, notes[0], "view")),
        (json!("Tiled floor"), json!([2000.0, 2000.0]), json!(100000))
    );
    // The tool goes on working in a section, along it and up, and on a sheet, in paper mm.
    browse(&mut h, "Section 1");
    assert_eq!((h.state().sheet, &h.state().tool), (Sheet::Section(section), &Tool::Text));
    click(&mut h, P2(3000.0, 2500.0));
    browse(&mut h, "A101 - Unnamed");
    click(&mut h, P2(50.0, 50.0));
    let notes = ids(&h, "text");
    assert_eq!((field(&h, notes[1], "view"), field(&h, notes[1], "at")), (json!(section), json!([3000.0, 2500.0])));
    assert_eq!((field(&h, notes[2], "view"), field(&h, notes[2], "at")), (json!(sheet), json!([50.0, 50.0])));
}

/// Text with Leader ticked (#381): the first click is the point the leader reaches, the next where the note goes, in a plan
/// and in a section; Esc between them forgets the first.
#[test]
fn the_text_tool_with_a_leader_takes_its_point_then_the_notes() {
    let mut h = app_at(&format!("{BOX}\nsection {{\"start\": [-1000, 3000], \"end\": [9000, 3000]}}"), 0.05);
    let section = ids(&h, "section")[0];
    press(&mut h, "Annotate");
    press(&mut h, "Text");
    type_into(&mut h, "Text:", "Lintel");
    press(&mut h, "Leader");
    click(&mut h, P2(2000.0, 2000.0));
    assert!(ids(&h, "text").is_empty(), "the first click is the leader's");
    key(&mut h, Key::Escape);
    assert_eq!(h.state().tool, Tool::Text, "Esc forgets the point, the tool stays");
    click(&mut h, P2(3000.0, 2000.0));
    click(&mut h, P2(4000.0, 2500.0));
    let notes = ids(&h, "text");
    assert_eq!((field(&h, notes[0], "at"), field(&h, notes[0], "leader")), (json!([4000.0, 2500.0]), json!([3000.0, 2000.0])));
    browse(&mut h, "Section 1");
    click(&mut h, P2(3000.0, 1000.0));
    click(&mut h, P2(4000.0, 2500.0));
    let notes = ids(&h, "text");
    assert_eq!(
        (field(&h, notes[1], "view"), field(&h, notes[1], "at"), field(&h, notes[1], "leader")),
        (json!(section), json!([4000.0, 2500.0]), json!([3000.0, 1000.0]))
    );
}

/// The Text tool's Leader Type (#381): a note placed with Two Segment or Curved keeps the kind it was placed with.
#[test]
fn the_text_tools_leader_type_goes_with_the_notes_it_places() {
    let mut h = app(BOX);
    press(&mut h, "Annotate");
    press(&mut h, "Text");
    type_into(&mut h, "Text:", "Lintel");
    press(&mut h, "Leader");
    press(&mut h, "Two Segment");
    click(&mut h, P2(2000.0, 2000.0));
    click(&mut h, P2(4000.0, 2500.0));
    press(&mut h, "Curved");
    click(&mut h, P2(3000.0, 2000.0));
    click(&mut h, P2(5000.0, 2500.0));
    let notes = ids(&h, "text");
    assert_eq!(notes.len(), 2);
    assert_eq!((field(&h, notes[0], "leader_kind"), field(&h, notes[1], "leader_kind")), (json!("two_segment"), json!("curved")));
    // Rewritten, a placed note changes its leader's kind from its own Options Bar.
    h.state_mut().edit_note(notes[0]);
    h.run();
    press(&mut h, "Curved");
    press(&mut h, "Finish");
    assert_eq!(field(&h, notes[0], "leader_kind"), json!("curved"));
}

#[test]
fn angular_and_radial_dimensions_and_spot_elevations_from_the_annotate_tab() {
    // Walls 3 to 6, a slanted one 7, a round column 8, the floor 9.
    let mut h = app(&format!(
        "{BOX}\nwall {{\"points\": [[0, 0], [3000, 3000]], \"type\": \"Interior - 100mm\"}}\ncolumn {{\"at\": [6000, 4000], \"type\": \"Round 300\"}}\nfloor {{}}"
    ));
    press(&mut h, "Annotate");
    press(&mut h, "Angular");
    assert!(h.query_by_label("Modify | Place Dimensions").is_some());
    // The south wall, the slanted one, then where the arc goes.
    click(&mut h, P2(4000.0, 0.0));
    click(&mut h, P2(1500.0, 1500.0));
    click(&mut h, P2(2500.0, 1000.0));
    let dims = ids(&h, "dimension");
    assert_eq!((field(&h, dims[0], "kind"), field(&h, dims[0], "values")), (json!("angular"), json!([45.0])));
    assert_eq!(h.state().tool, Tool::Angular(Vec::new()), "ready for the next one");
    press(&mut h, "Annotate");
    press(&mut h, "Radial");
    click(&mut h, P2(6150.0, 4000.0));
    click(&mut h, P2(6800.0, 4800.0));
    let dims = ids(&h, "dimension");
    assert_eq!((field(&h, dims[1], "kind"), field(&h, dims[1], "values")), (json!("radial"), json!([150.0])));
    press(&mut h, "Annotate");
    press(&mut h, "Spot Elevation");
    click(&mut h, P2(5000.0, 2000.0));
    let spots = ids(&h, "spot");
    assert_eq!((field(&h, spots[0], "host"), field(&h, spots[0], "elevation")), (json!(100008), json!(0.0)));
}

#[test]
fn crop_view_and_its_grips_frame_plans_and_sections() {
    let mut h = app(&format!("{BOX}\nsection {{\"start\": [-1000, 3000], \"end\": [9000, 3000]}}"));
    let section = ids(&h, "section")[0];
    let crop_view = |h: &mut Harness<BimApp>| {
        // The ribbon's button; Properties has a Crop View row too.
        h.get_by_role_and_label(Role::Button, "Crop View").click();
        h.run();
    };
    press(&mut h, "View");
    crop_view(&mut h);
    // All the plan shows (the walls, the section's line), a metre past it.
    assert_eq!(field(&h, 100000, "crop"), json!([[-2000.0, -1100.0], [10000.0, 7100.0]]));
    // The east edge, by its grip, dragged west.
    drag(&mut h, P2(10000.0, 3000.0), P2(4000.0, 3000.0));
    assert_eq!(field(&h, 100000, "crop"), json!([[-2000.0, -1100.0], [4000.0, 7100.0]]));
    assert!(h.state().selection.is_empty(), "the grip took the drag, not a selection box");
    crop_view(&mut h);
    assert_eq!(field(&h, 100000, "crop"), Value::Null);
    // A section uncropped has no crop region to drag: it shows all there is along its line.
    browse(&mut h, "Section 1");
    assert_eq!(field(&h, section, "crop"), Value::Null);
    assert!(bimcraft_core::render::crop_region(&h.state().session.model, section).is_none());
    // Cropped, its top dragged down; its start, dragged along its line: what's on screen stays put.
    crop_view(&mut h);
    assert_eq!(field(&h, section, "crop"), json!([-600.0, 3600.0]));
    drag(&mut h, P2(5000.0, 3600.0), P2(5000.0, 2000.0));
    assert_eq!(field(&h, section, "crop"), json!([-600.0, 2000.0]));
    let before = h.state().screen(P2(2000.0, 700.0));
    drag(&mut h, P2(0.0, 700.0), P2(2000.0, 700.0));
    assert_eq!(field(&h, section, "start"), json!([1000.0, 3000.0]));
    assert!((h.state().screen(P2(0.0, 700.0)) - before).length() < 1.0);
    // The west wall now lies before its start: cropped out, nothing is there to pick.
    let west = find(&h, |e| matches!(e, Element::Wall(w) if w.start == P2(0.0, 6000.0)));
    h.get_by_label("Zoom to Fit").click();
    h.run();
    click(&mut h, P2(-1000.0, 1000.0));
    assert!(h.state().selection.is_empty(), "{:?}", h.state().selection);
    // Uncropped, the section shows it again, past its line's start.
    crop_view(&mut h);
    assert_eq!(field(&h, section, "crop"), Value::Null);
    h.get_by_label("Zoom to Fit").click();
    h.run();
    click(&mut h, P2(-1000.0, 1000.0));
    assert_eq!(h.state().selection, [west]);
}

#[test]
fn a_box_dragged_in_a_section_selects_as_in_a_plan() {
    let mut h = app(&format!("{BOX}\nsection {{\"start\": [-1000, 3000], \"end\": [9000, 3000]}}"));
    browse(&mut h, "Section 1");
    let west = find(&h, |e| matches!(e, Element::Wall(w) if w.start == P2(0.0, 6000.0)));
    let north = find(&h, |e| matches!(e, Element::Wall(w) if w.start == P2(8000.0, 6000.0)));
    // Left to right: what lies wholly inside, the west wall's cut and not the north wall seen past it.
    drag(&mut h, P2(600.0, -300.0), P2(1400.0, 3300.0));
    assert_eq!(h.state().selection, [west]);
    // Right to left: what it crosses too.
    key(&mut h, Key::Escape);
    drag(&mut h, P2(1400.0, 1400.0), P2(600.0, 1600.0));
    let mut both = vec![west, north];
    both.sort();
    assert_eq!(h.state().selection, both);
}

#[test]
fn a_plans_view_range_is_edited_in_its_own_dialog_each_plane_from_a_level() {
    let mut h = app(BOX);
    // The palette's last row may lie under its fold: clicked as a screen reader would.
    let open = |h: &mut Harness<BimApp>| {
        h.get_by_label("Edit View Range").click_accesskit();
        h.run();
    };
    let field_in = |h: &mut Harness<BimApp>, plane: &str, text: &str| {
        let f = h.get_by_role_and_label(Role::TextInput, plane);
        f.focus();
        h.run();
        h.key_press_modifiers(Modifiers::COMMAND, Key::A);
        h.get_by_role_and_label(Role::TextInput, plane).type_text(text);
        h.run();
    };
    open(&mut h);
    assert!(h.state().view_range_dialog.is_some());
    field_in(&mut h, "Cut Plane", "1500");
    press(&mut h, "OK");
    assert!(h.state().view_range_dialog.is_none());
    assert_eq!(h.state().session.model.view_range_of(100000u64).cut, 1500.0);
    // Measured from no limit at all: the bottom and the view depth.
    open(&mut h);
    choose(&mut h, "Bottom", "Unlimited");
    choose(&mut h, "View Depth", "Unlimited");
    press(&mut h, "OK");
    let r = h.state().session.model.plan_range(100000u64);
    assert_eq!((r.bottom, r.depth), (f64::NEG_INFINITY, f64::NEG_INFINITY));
    // Out of order: the dialog says so and stays.
    open(&mut h);
    // One plan's planes are measured from its levels by name: no Associated Level. The cut plane's list reads Level 1 too:
    // the open list's item is the last.
    h.get_by_role_and_label(Role::ComboBox, "Bottom").click_accesskit();
    h.run();
    // (Properties' own Associated Level row is the one there is.)
    assert_eq!(h.get_all_by_label("Associated Level").count(), 1);
    assert!(h.query_by_label("Level Below").is_none() && h.query_by_label("Unlimited").is_some());
    h.get_all_by_label("Level 1").last().unwrap().click_accesskit();
    h.run();
    if egui::Popup::is_any_open(&h.ctx) {
        h.get_by_role_and_label(Role::ComboBox, "Bottom").click_accesskit();
        h.run();
    }
    field_in(&mut h, "Bottom", "2000");
    press(&mut h, "OK");
    assert!(h.state().view_range_dialog.is_some(), "the bottom over the cut plane");
    // Which plane is out of place, against which.
    let said = h.state().view_range_dialog.as_ref().and_then(|d| d.error.clone()).unwrap_or_default();
    assert!(said.starts_with("The bottom (2000 mm, Level 1 +2000 mm) is above the cut plane (1500 mm, Level 1 +1500 mm)"), "{said}");
    assert_eq!(h.state().session.model.plan_range(100000u64).bottom, f64::NEG_INFINITY);
    press(&mut h, "Cancel");
    assert!(h.state().view_range_dialog.is_none());
}

#[test]
fn view_range_says_what_is_out_of_order_in_the_interfaces_language() {
    let mut h = app(BOX);
    h.state_mut().lang = crate::lang::Lang::Portuguese;
    h.run();
    let refused = |h: &mut Harness<BimApp>, views: &[u64], range: serde_json::Value| {
        h.state_mut().open_view_ranges(views);
        let m = &h.state().session.model;
        let r = serde_json::from_value(range).unwrap();
        let mode = match views {
            [_] => crate::viewrange::Mode::Plan(m.guid(views[0])),
            _ => crate::viewrange::Mode::Relative,
        };
        let form = crate::viewrange::RangeForm::new(m, &r, mode);
        h.state_mut().view_range_dialog.as_mut().unwrap().form = form;
        h.run();
        press(h, "OK");
        let said = h.state().view_range_dialog.as_ref().and_then(|d| d.error.clone()).unwrap_or_default();
        assert!(h.query_by_label(&said).is_some(), "shown in the dialog: {said}");
        assert!(!h.state().status.error, "and nowhere else");
        press(h, "Cancelar");
        said
    };
    let said = refused(&mut h, &[100000], json!({"bottom_from": "unlimited"}));
    assert!(said.starts_with("O Inferior está ilimitado"), "{said}");
    let said = refused(&mut h, &[100001], json!({"depth": 500}));
    assert!(
        said.starts_with("A Profundidade da vista (3500 mm, Level 2 +500 mm) está acima do Inferior (3000 mm, Level 2 +0 mm)"),
        "{said}"
    );
    let said = refused(&mut h, &[100000], json!({"bottom": 2000}));
    assert!(said.starts_with("O Inferior (2000 mm, Level 1 +2000 mm) está acima do Plano de corte (1200 mm"), "{said}");
    let said = refused(&mut h, &[100000], json!({"top": -100}));
    assert!(said.starts_with("O Plano de corte (1200 mm, Level 1 +1200 mm) está acima do Superior (-100 mm, Level 1 -100 mm)"), "{said}");
    // Of several plans, the one it is wrong in.
    let said = refused(&mut h, &[100000, 100001], json!({"bottom": 2000}));
    assert!(said.starts_with("Level 1: O Inferior"), "{said}");
}

#[test]
fn plans_picked_together_share_a_view_range_each_from_its_own_level() {
    let mut h = app(BOX);
    h.state_mut().open_view_ranges(&[100000, 100001]);
    h.run();
    assert!(h.query_by_label("View Range: 2 plans").is_some());
    assert_eq!(h.get_by_role_and_label(Role::ComboBox, "Bottom").value().unwrap_or_default(), "Associated Level");
    let f = h.get_by_role_and_label(Role::TextInput, "Cut Plane");
    f.focus();
    h.run();
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    h.get_by_role_and_label(Role::TextInput, "Cut Plane").type_text("1500");
    h.run();
    press(&mut h, "OK");
    assert!(h.state().view_range_dialog.is_none());
    let m = &h.state().session.model;
    assert_eq!((m.plan_range(100000u64).cut, m.plan_range(100001u64).cut), (1500.0, 4500.0));
}

#[test]
fn halftone_underlay_sets_how_far_toward_the_paper_halftone_draws() {
    let mut h = app(BOX);
    press(&mut h, "Manage");
    press(&mut h, "Annotation Settings");
    press(&mut h, "Halftone/Underlay");
    assert!(h.state().halftone_dialog.is_some());
    h.state_mut().halftone_dialog.as_mut().unwrap().fade = 70;
    // The dialog's Apply: the last one, over the palette's.
    h.get_all_by(|n| n.role() == Role::Button && n.label().as_deref() == Some("Apply")).last().unwrap().click_accesskit();
    h.run();
    assert_eq!(h.state().session.model.halftone, 70);
    h.get_by_role_and_label(Role::Slider, "Fade").focus();
    h.run();
    key(&mut h, Key::ArrowRight);
    press(&mut h, "OK");
    assert!(h.state().halftone_dialog.is_none());
    assert_eq!(h.state().session.model.halftone, 71);
}

#[test]
fn place_view_menu_keeps_long_view_titles_separate_on_the_sheet() {
    let names = ["A".repeat(80), "B".repeat(80)];
    let script = format!(
        r#"wall {{"points":[[0,0],[1000,0],[1000,1000],[0,1000]],"closed":true}}
        crop {{"view":"Level 1","region":[[0,0],[1000,1000]]}}
        duplicate_view {{"view":"Level 1","name":"{}"}}
        duplicate_view {{"view":"Level 1","name":"{}"}}"#,
        names[0], names[1]
    );
    let mut h = app(&script);
    press(&mut h, "View");
    press(&mut h, "Sheet");
    // New Sheet: the title block picked, the project's first.
    press(&mut h, "OK");
    for name in &names {
        press(&mut h, "View");
        press_in_panel(&mut h, "Sheet Composition", "Place View");
        press(&mut h, &format!("Floor Plan: {name}"));
    }
    let viewports = ids(&h, "viewport");
    assert_eq!(viewports.len(), 2);
    let Sheet::Paper(id) = h.state().sheet else { panic!("placing a view must keep the sheet open") };
    let d = bimcraft_core::sheet::draw(&h.state().session.model, id).unwrap();
    let bounds: Vec<_> = viewports
        .iter()
        .map(|id| {
            d.prims
                .iter()
                .zip(&d.owners)
                .filter(|(_, owner)| **owner == Some(*id))
                .flat_map(|(prim, _)| prim.points())
                .fold([f32::INFINITY, f32::INFINITY, f32::NEG_INFINITY, f32::NEG_INFINITY], |b, (x, y)| {
                    [b[0].min(x), b[1].min(y), b[2].max(x), b[3].max(y)]
                })
        })
        .collect();
    let (a, b) = (bounds[0], bounds[1]);
    assert!(
        a[2] < b[0] || b[2] < a[0] || a[3] < b[1] || b[3] < a[1],
        "the sheet opened through Place View must show separate titles: {a:?}, {b:?}"
    );
}

#[test]
fn place_view_puts_schedules_and_the_3d_view_on_sheets() {
    let mut h = app_at(&format!("{BOX}\nroom {{\"point\": [4000, 3000], \"name\": \"Hall\"}}"), 0.05);
    press(&mut h, "View");
    press(&mut h, "Sheet");
    // New Sheet: the title block picked, the project's first.
    press(&mut h, "OK");
    for view in ["Schedule: Room Schedule", "3D View: {3D}"] {
        press(&mut h, "View");
        press_in_panel(&mut h, "Sheet Composition", "Place View");
        press(&mut h, view);
    }
    let (schedules, views) = (ids(&h, "schedule"), ids(&h, "view3d"));
    assert_eq!((schedules.len(), views.len(), ids(&h, "viewport").len()), (1, 1, 2));
    // Placed, they're no longer offered.
    press(&mut h, "View");
    press_in_panel(&mut h, "Sheet Composition", "Place View");
    assert!(h.query_by_label("Schedule: Room Schedule").is_none() && h.query_by_label("Schedule: Door Schedule").is_some());
    key(&mut h, Key::Escape);
    // A double click on the schedule goes into it there: the project's own by now, on the sheet's tab.
    let vp = ids(&h, "viewport")[0];
    let at = field(&h, vp, "at");
    double_click(&mut h, P2(at[0].as_f64().unwrap(), at[1].as_f64().unwrap()));
    let sheet = ids(&h, "sheet")[0];
    assert_eq!((h.state().sheet, h.state().tab_sheet()), (Sheet::Table(schedules[0]), Sheet::Paper(sheet)));
}

#[test]
fn project_units_show_and_read_lengths_in_feet_and_inches() {
    let mut h = app(BOX);
    press(&mut h, "Manage");
    press(&mut h, "Project Units");
    assert!(h.state().project_units.is_some(), "the Project Units dialog is open");
    press(&mut h, "OK");
    h.state_mut().run("units", json!({"length": "ft-in"})).unwrap();
    assert_eq!(h.state().session.model.units.name(), "ft-in");
    // The bottom wall, 8000 mm long, in Properties; a base offset typed in feet and inches.
    click(&mut h, P2(4000.0, 0.0));
    assert!(h.query_by_label("26'-2 15/16\"").is_some());
    type_into(&mut h, "Base Offset", "1' 6\"");
    key(&mut h, Key::Enter);
    let wall = h.state().selection[0];
    assert_eq!(field(&h, wall, "base_offset"), json!(457.2));
}

#[test]
fn project_units_and_each_kinds_format_are_said_in_portuguese() {
    let mut h = app(BOX);
    h.state_mut().lang = crate::lang::Lang::Portuguese;
    h.state_mut().open_project_units();
    h.run();
    for word in ["Disciplina", "Formato", "Densidade de massa", "Tempo", "Velocidade", "Moeda", "Símbolo decimal/separador de milhar:"] {
        // Properties says some of them too.
        assert!(h.query_all_by_label(word).count() > 0, "{word}");
    }
    for word in ["Discipline", "Common", "Format", "Mass Density", "Time", "Speed", "Currency", "Decimal symbol/digit grouping:"] {
        assert!(h.query_by_label(word).is_none(), "{word} in English");
    }
    press(&mut h, "1234.6 kg/m³");
    for word in
        ["Densidade de massa", "Arredondamento", "Mostrar unidades nos valores", "Mostrar + em valores positivos", "Mostrar ± no zero"]
    {
        assert!(h.query_by_label(word).is_some(), "{word}");
    }
    let units = h.get_all_by_role(Role::ComboBox).filter_map(|c| c.value()).collect::<Vec<_>>();
    assert!(units.iter().any(|u| u == "Quilogramas por metro cúbico"), "{units:?}");
}

#[test]
fn project_units_format_buttons_stand_clear_of_each_other() {
    let mut h = app(BOX);
    h.state_mut().open_project_units();
    h.run();
    let rows = ["1.23 m²", "1.235 m³", "1234.6 kg/m³", "1234.6 s", "12.35 m/s", "1234.57 $"];
    let mut at = rows.map(|r| h.get_by_role_and_label(Role::Button, r).rect());
    at.sort_by(|a, b| a.top().total_cmp(&b.top()));
    for pair in at.windows(2) {
        assert!(pair[0].bottom() <= pair[1].top(), "{:?} runs into {:?}", pair[0], pair[1]);
    }
    let name = h.get_by_label("Speed").rect().center().y;
    let button = h.get_by_role_and_label(Role::Button, "12.35 m/s").rect().center().y;
    assert!((name - button).abs() < 2.0, "a kind's name is level with its button: {name}, {button}");
}

/// Project Units and a kind's format in the three looks, to look at: run with `BIMCRAFT_PROJECT_UNITS_UI_DUMP` a folder.
#[test]
fn project_units_dialogs_in_three_looks() {
    let Ok(folder) = std::env::var("BIMCRAFT_PROJECT_UNITS_UI_DUMP") else { return };
    std::fs::create_dir_all(&folder).unwrap();
    for (name, dark, light_canvas) in [("light", false, false), ("dark", true, false), ("dark-ui-light-canvas", true, true)] {
        let mut h = app(BOX);
        h.ctx.set_theme(if dark { egui::ThemePreference::Dark } else { egui::ThemePreference::Light });
        h.state_mut().light_canvas = light_canvas;
        h.state_mut().lang = crate::lang::Lang::Portuguese;
        h.set_size(vec2(1000., 900.));
        h.state_mut().open_project_units();
        h.run();
        h.render().unwrap().save(std::path::Path::new(&folder).join(format!("units-{name}.png"))).unwrap();
        press(&mut h, "1234.6 kg/m³");
        h.render().unwrap().save(std::path::Path::new(&folder).join(format!("format-{name}.png"))).unwrap();
    }
}

#[test]
fn project_units_offer_the_decimals_their_units_allow_and_the_project_keeps_the_one_picked() {
    use egui::accesskit::Role;
    let mut h = app(&format!("{BOX}\nunits {}", json!({"length": "m"})));
    press(&mut h, "Manage");
    press(&mut h, "Project Units");
    // The Length row's Format opens its own dialog: units and rounding.
    press(&mut h, "1.24 m");
    h.get_all_by_role(Role::ComboBox).find(|n| n.value().as_deref() == Some("0.00 m")).expect("the rounding list").click_accesskit();
    h.run();
    assert!(h.query_by_label("0.000 m").is_some(), "the places metres allow");
    press(&mut h, "0.000 m");
    press(&mut h, "OK");
    press(&mut h, "OK");
    assert_eq!(h.state().session.model.decimals, Some(3), "{}", h.state().status.text);
    assert_eq!(h.state().session.model.length(3.0), "0.003");
    // Inches and feet-inches show fractions of an inch, so their rounding list is 1" to 1/16".
    press(&mut h, "Manage");
    press(&mut h, "Project Units");
    press(&mut h, "1.235 m");
    h.get_all_by_role(Role::ComboBox).find(|n| n.value().as_deref() == Some("Metres")).expect("the units list").click_accesskit();
    h.run();
    press(&mut h, "Feet and inches");
    press(&mut h, "OK");
    press(&mut h, "OK");
    assert_eq!(h.state().session.model.units.name(), "ft-in");
    press(&mut h, "Manage");
    press(&mut h, "Project Units");
    press(&mut h, "4'-1\"");
    h.get_all_by_role(Role::ComboBox).find(|n| n.value().as_deref() == Some("1\"")).expect("the rounding list").click_accesskit();
    h.run();
    press(&mut h, "1/16\"");
    assert!(h.get_all_by_role(Role::ComboBox).any(|n| n.value().as_deref() == Some("1/16\"")), "sixteenths picked");
    press(&mut h, "Cancel");
}

#[test]
fn a_format_writes_the_sign_after_the_number_with_its_text() {
    use bimcraft_core::dims::{PositiveSign, Signs, ZeroSign};
    use bimcraft_core::units::Quantity;
    use egui_kittest::kittest::NodeT;
    let mut h = app(&format!("{BOX}\nunits {}", json!({"length": "m", "decimals": 3})));
    press(&mut h, "Manage");
    press(&mut h, "Project Units");
    press(&mut h, "1.235 m");
    press(&mut h, "Show + for positive values");
    // The zero box keeps its own state: a plus on positives does not turn it on.
    assert_eq!(
        h.get_by_label("Show ± for zero").accesskit_node().toggled(),
        Some(egui::accesskit::Toggled::False),
        "the zero box stays off"
    );
    press(&mut h, "Sign after the number");
    type_into(&mut h, "Text by the sign", "P");
    press(&mut h, "OK");
    press(&mut h, "OK");
    let o = h.state().session.model.display.options(Quantity::Length);
    assert!(o.suffix, "{o:?}");
    assert_eq!(o.text.as_deref(), Some("P"));
    assert_eq!(o.positive, Some(PositiveSign::Always));
    // A drawing label takes the Length format when the project sets no signs of its own: 3.600+P.
    let signs = h.state().session.model.drawing_signs(Signs { positive: PositiveSign::Always, zero: ZeroSign::Signed, ..Signs::default() });
    assert_eq!(bimcraft_core::dims::signed(bimcraft_core::units::Units::Metres, Some(3), &signs, 3600.0), "3.600+P");
}

#[test]
fn lengths_typed_while_drawing_read_in_the_project_units() {
    let mut h = app("units {\"length\": \"ft-in\"}");
    tool(&mut h, "Wall");
    click(&mut h, P2(0.0, 0.0));
    h.hover_at(h.state().screen(P2(1000.0, 20.0)));
    h.run();
    // Feet, inches and a fraction: everything after the first digit is the length's, not a shortcut.
    h.event(Event::Text("10' 6 1/2\"".into()));
    h.run();
    assert_eq!(h.state().tool, Tool::Wall(vec![P2(0.0, 0.0)]), "no letter or mark started a tool");
    key(&mut h, Key::Enter);
    key(&mut h, Key::Enter);
    assert_eq!(walls(&h), [(P2(0.0, 0.0), P2(3213.1, 0.0))]);
    // A metre, typed with its unit, in a project in feet and inches.
    tool(&mut h, "Wall");
    click(&mut h, P2(0.0, 2000.0));
    h.hover_at(h.state().screen(P2(1000.0, 2000.0)));
    h.run();
    h.event(Event::Text("1m".into()));
    h.run();
    key(&mut h, Key::Enter);
    key(&mut h, Key::Enter);
    assert_eq!(walls(&h)[1], (P2(0.0, 2000.0), P2(1000.0, 2000.0)));
}

#[test]
fn the_interface_speaks_portuguese() {
    let mut h = app(BOX);
    press(&mut h, "View");
    from_list(&mut h, "Windows", "User Interface");
    press(&mut h, "Português (Brasil)");
    for label in ["Arquitetura", "Anotar", "Vista", "Gerenciar", "Modificar", "Propriedades", "Plantas de piso", "Intervalo da vista"] {
        assert!(h.query_by_label(label).is_some(), "{label}");
    }
    press(&mut h, "Arquitetura");
    press(&mut h, "Parede");
    assert!(h.query_by_label("Modificar | Inserir parede").is_some());
    // A new project, in the interface's language: its levels named in Portuguese.
    key(&mut h, Key::Escape);
    press(&mut h, "Arquivo");
    // New is a submenu, as Revit's: a project or a family.
    h.get_by_label_contains("Novo").click();
    h.run();
    // Its Project, in the interface's language, read out with its shortcut.
    {
        let n = cmd_n(&h);
        h.get_by_label_contains(&n).click();
    }
    h.run();
    empty_project(&mut h);
    let levels: Vec<String> = h.state().session.model.levels().iter().map(|(_, l)| l.name.clone()).collect();
    assert_eq!(levels, ["Nível 1", "Nível 2"]);
    assert!(h.query_by_label("Plantas de piso").is_some());
    assert!(h.query_all_by_label("Nível 1").count() >= 2, "in the browser, and as the view's tab");
}

#[test]
fn the_interface_speaks_spanish() {
    let mut h = app(BOX);
    press(&mut h, "View");
    from_list(&mut h, "Windows", "User Interface");
    press(&mut h, "Español");
    for label in ["Arquitectura", "Anotar", "Vista", "Gestionar", "Modificar", "Propiedades", "Plantas", "Rango de vista"] {
        assert!(h.query_by_label(label).is_some(), "{label}");
    }
    press(&mut h, "Arquitectura");
    press(&mut h, "Muro");
    assert!(h.query_by_label("Modificar | Colocar muro").is_some());
    key(&mut h, Key::Escape);
    press(&mut h, "Archivo");
    h.get_by_label_contains("Nuevo").click();
    h.run();
    // Its Project, in the interface's language, read out with its shortcut.
    {
        let n = cmd_n(&h);
        h.get_by_label_contains(&n).click();
    }
    h.run();
    empty_project(&mut h);
    let levels: Vec<String> = h.state().session.model.levels().iter().map(|(_, l)| l.name.clone()).collect();
    assert_eq!(levels, ["Nivel 1", "Nivel 2"]);
}

#[test]
fn the_interface_speaks_dutch() {
    let mut h = app(BOX);
    press(&mut h, "View");
    from_list(&mut h, "Windows", "User Interface");
    press(&mut h, "Nederlands");
    assert_eq!(h.state().lang, crate::lang::Lang::Dutch);
    for label in ["Architectuur", "Annoteren", "Beheren", "Wijzigen", "Eigenschappen", "Plattegronden", "Weergavebereik"] {
        assert!(h.query_by_label(label).is_some(), "{label}");
    }
    // A new project, in the interface's language: its levels named in Dutch.
    key(&mut h, Key::Escape);
    press(&mut h, "Bestand");
    h.get_by_label_contains("Nieuw").click();
    h.run();
    // Its Project, in the interface's language, read out with its shortcut.
    {
        let n = cmd_n(&h);
        h.get_by_label_contains(&n).click();
    }
    h.run();
    empty_project(&mut h);
    let levels: Vec<String> = h.state().session.model.levels().iter().map(|(_, l)| l.name.clone()).collect();
    assert_eq!(levels, ["Niveau 1", "Niveau 2"]);
}

#[test]
fn nothing_a_translated_interface_shows_is_left_in_english() {
    use crate::lang::Lang;
    use egui_kittest::kittest::{By, NodeT};
    // A label in English that the table translates is a string the window forgot to translate: a
    // widget's name, or a plain label's text, which egui gives screen readers as its value.
    // A shortcut key (PR, UP) is not English prose: the Keyboard Shortcuts window shows it as it is in every language.
    let mut keys: Vec<String> = crate::shortcuts().into_iter().map(|(k, _)| k.to_string()).collect();
    for a in crate::shortcuts::registry().actions() {
        for b in &a.defaults {
            if let Ok(b) = crate::shortcuts::parse_binding(b) {
                keys.push(crate::shortcuts::display_binding(b));
            }
        }
    }
    for (_, list) in crate::shortcuts::Shortcuts::defaults(crate::shortcuts::Profile::BimCraft).actions() {
        for b in list {
            keys.push(crate::shortcuts::display_binding(*b));
        }
    }
    let english = |h: &Harness<BimApp>, l: Lang| -> Vec<String> {
        h.query_all(By::new())
            // A line of a wrapped label is no label: the label is there with all of its words.
            .filter(|n| n.accesskit_node().role() != egui::accesskit::Role::TextRun)
            .filter_map(|n| n.accesskit_node().label().or_else(|| n.accesskit_node().value()))
            .filter(|s| !keys.contains(s))
            .filter(|s| crate::lang::translated_in(l, s).is_some_and(|x| x != s))
            .collect()
    };
    let extra = r#"parameter {"name": "Finish Height", "kind": "length", "categories": ["wall"]}
schedule {"name": "Areas", "category": "walls", "fields": ["Type", {"name": "Length", "total": true}, {"name": "Twice", "formula": "Length * 2"}], "filters": [{"field": "Length", "op": "greater", "value": 1}], "sort": ["Length"]}
phase {"name": "Existing", "rename": "Survey"}
phase {"name": "Demolition", "rename": "Strip-out"}
phase {"name": "New Construction", "rename": "Works"}
phase_filter {"name": "Show All", "delete": true}
phase_filter {"name": "Show Complete", "delete": true}
phase_filter {"name": "Show New", "delete": true}
phase_filter {"name": "Show Previous + Demolished", "delete": true}
phase_filter {"name": "Show Previous + New", "delete": true}
phase_filter {"name": "Mine", "existing": "overridden"}
option {"set": "Studies", "options": ["Tall", "Squat"]}
mass {"boundary": [[1000, 1000], [3000, 1000], [3000, 2000], [1000, 2000]], "name": "Block A"}"#;
    let mut h =
        app(&format!("{BOX}\ndoor {{\"at\": [2000, 0]}}\nroof {{}}\ncomponent {{\"family\": \"WC\", \"at\": [4000, 5850]}}\n{extra}"));
    // Wide enough for every tab's tools in the longest language: a narrower window hands some over to their panel's list.
    h.set_size(vec2(1800.0, 900.0));
    h.run();
    // A detail group to place and repeat, so the detail tools' Options Bars have one to name.
    let s = &mut h.state_mut().session;
    let line = s.execute("detail_line", &json!({"start": [1000, 1000], "end": [2000, 1000]})).unwrap();
    s.execute("create_group", &json!({"ids": [line["id"]]})).unwrap();
    h.run();
    // The probe finds what it looks for: in English, the same labels are all English.
    assert!(english(&h, Lang::Spanish).contains(&"Architecture".to_string()));
    for l in [Lang::Portuguese, Lang::Spanish, Lang::French, Lang::Dutch, Lang::Chinese, Lang::TraditionalChinese, Lang::Ukrainian] {
        // A machine has the fonts it has: a window is told it has one for Chinese.
        crate::lang::assume_cjk_font(&h.ctx);
        h.state_mut().lang = l;
        h.run();
        let tr = |en: &'static str| crate::lang::translated_in(l, en).unwrap_or(en);
        let mut missed = Vec::new();
        for tab in ["Architecture", "Annotate", "Massing", "View", "Manage", "Modify"] {
            press(&mut h, tr(tab));
            missed.extend(english(&h, l));
        }
        // The Demolish tool on the Modify tab, with its prompt.
        press(&mut h, tr("Demolish"));
        missed.extend(english(&h, l));
        // A wall's Properties and its contextual tab; a door's; a roof's; the tools' Options Bars.
        let tools = ["Wall", "Roof", "Roof by Extrusion", "Floor", "Ceiling", "Shaft", "Dormer", "Stair", "Ramp", "Railing", "Component"]
            .map(|t| (P2(0.0, 0.0), Some(t)));
        // A wall, a door, a roof's edge, a WC's cistern.
        // (and a mass's outline).
        let picks = [
            (P2(5000.0, 0.0), None),
            (P2(2000.0, 0.0), None),
            (P2(-600.0, 3000.0), None),
            (P2(4000.0, 5670.0), None),
            (P2(2000.0, 1000.0), None),
        ];
        for (at, tool) in picks.into_iter().chain(tools) {
            key(&mut h, Key::Escape);
            if let Some(tool) = tool {
                press(&mut h, tr("Architecture"));
                // Roof by Extrusion is under Roof's drop-down on the ribbon, and in its panel's list.
                if h.query_by_label(tr(tool)).is_none() {
                    press(&mut h, &format!("{} ▾", tr("Build")));
                }
                press(&mut h, tr(tool));
            } else {
                click(&mut h, at);
            }
            missed.extend(english(&h, l));
            // Floor sketches at once, and a sketch holds the window in its plan: cancelled before the next.
            if h.state().sketch.is_some() {
                press(&mut h, tr("Cancel Edit Mode"));
            }
        }
        // The Mass tool with its Options Bar and prompts, and the Massing tab with a mass selected.
        key(&mut h, Key::Escape);
        press(&mut h, tr("Massing"));
        press(&mut h, tr("Mass"));
        click(&mut h, P2(4000.0, 3000.0));
        missed.extend(english(&h, l));
        click(&mut h, P2(5000.0, 3000.0));
        missed.extend(english(&h, l));
        key(&mut h, Key::Escape);
        key(&mut h, Key::Escape);
        click(&mut h, P2(2000.0, 1000.0));
        press(&mut h, tr("Massing"));
        missed.extend(english(&h, l));
        // Project Parameters; New Schedule; a schedule, its properties' every tab.
        key(&mut h, Key::Escape);
        press(&mut h, tr("Manage"));
        press(&mut h, tr("Project Parameters"));
        missed.extend(english(&h, l));
        press(&mut h, tr("Close"));
        press(&mut h, tr("View"));
        press(&mut h, tr("Schedules"));
        press(&mut h, tr("Schedule/Quantities…"));
        pick(&mut h, Role::Button, &crate::lang::category("room", true));
        missed.extend(english(&h, l));
        press(&mut h, tr("Cancel"));
        browse_entry(&mut h, "Areas");
        missed.extend(english(&h, l));
        press(&mut h, &tr("Edit {}").replace("{}", tr("Fields")));
        press(&mut h, tr("Add Field…"));
        missed.extend(english(&h, l));
        press(&mut h, tr("Done"));
        press(&mut h, tr("Calculated Value…"));
        missed.extend(english(&h, l));
        for tab in ["Filter", "Sorting/Grouping"] {
            pick(&mut h, Role::Button, tr(tab));
            missed.extend(english(&h, l));
        }
        press(&mut h, tr("Close"));
        // Keyboard Shortcuts.
        shortcut(&mut h, "KS");
        missed.extend(english(&h, l));
        press(&mut h, tr("Close"));
        // Settings, every page; a palette's Dock menu.
        press(&mut h, tr("Architecture"));
        h.key_press_modifiers(Modifiers::COMMAND, Key::Comma);
        h.run();
        missed.extend(english(&h, l));
        for page in ["Performance", "Graphics", "Files", "Updates"] {
            pick(&mut h, Role::Button, tr(page));
            missed.extend(english(&h, l));
        }
        press(&mut h, tr("Close"));
        press(&mut h, &tr("Dock {}").replace("{}", tr("Properties")));
        missed.extend(english(&h, l));
        key(&mut h, Key::Escape);
        // Snaps, and the Measure tool with its prompt.
        key(&mut h, Key::Escape);
        press(&mut h, tr("Manage"));
        press(&mut h, tr("Snaps"));
        missed.extend(english(&h, l));
        press(&mut h, tr("Close"));
        press(&mut h, tr("Annotate"));
        press(&mut h, tr("Measure"));
        missed.extend(english(&h, l));
        // A plan's Properties with its Graphics group; Visibility/Graphics on every tab, with an override
        // being edited; Filters; View Templates; and the Modify tab's View panel.
        key(&mut h, Key::Escape);
        topmost(&mut h, "Level 1");
        missed.extend(english(&h, l));
        shortcut(&mut h, "VV");
        missed.extend(english(&h, l));
        let over = format!("{}: {}", crate::lang::category("wall", true), tr("Cut Lines"));
        pick(&mut h, Role::Button, &over);
        missed.extend(english(&h, l));
        press(&mut h, tr("Cancel"));
        for tab in ["Annotation Categories", "Imported Categories", "Filters", "Elements", "Design Options"] {
            press(&mut h, tr(tab));
            missed.extend(english(&h, l));
        }
        press(&mut h, tr("Cancel"));
        // Phasing on every tab with a status being edited, and Design Options.
        shortcut(&mut h, "PH");
        missed.extend(english(&h, l));
        for tab in ["Phase Filters", "Graphic Overrides"] {
            press(&mut h, tr(tab));
            missed.extend(english(&h, l));
        }
        pick(&mut h, Role::CheckBox, &format!("{}: {}", tr("Cut"), tr("Line weight")));
        missed.extend(english(&h, l));
        press(&mut h, tr("Close"));
        shortcut(&mut h, "DO");
        missed.extend(english(&h, l));
        press(&mut h, tr("Close"));
        shortcut(&mut h, "FT");
        press(&mut h, tr("New"));
        press(&mut h, tr("Add Filter"));
        missed.extend(english(&h, l));
        press(&mut h, tr("Close"));
        shortcut(&mut h, "VT");
        missed.extend(english(&h, l));
        press(&mut h, tr("Cancel"));
        // The detail tools' Options Bars, with a group to place; Linework with its choices.
        for tool in ["Detail Group", "Repeating Detail", "Revision Cloud", "Insulation"] {
            key(&mut h, Key::Escape);
            press(&mut h, tr("Annotate"));
            press(&mut h, tr(tool));
            missed.extend(english(&h, l));
            // Revision Cloud opens a contour sketch now: cancel it before the next tool.
            if h.state().sketch.is_some() {
                press(&mut h, tr("Cancel Edit Mode"));
            }
        }
        key(&mut h, Key::Escape);
        topmost(&mut h, tr("Modify"));
        press(&mut h, tr("Linework"));
        missed.extend(english(&h, l));
        key(&mut h, Key::Escape);
        // Manage > Annotation Settings' list; Fill Patterns, with a pattern's families and New Pattern's choices; Line Styles on
        // both tabs; Edit Type of a region being sketched.
        press(&mut h, tr("Manage"));
        press(&mut h, tr("Annotation Settings"));
        missed.extend(english(&h, l));
        press(&mut h, tr("Fill Patterns"));
        missed.extend(english(&h, l));
        press(&mut h, &tr("{}: Edit Lines").replace("{}", "Crosshatch"));
        missed.extend(english(&h, l));
        press(&mut h, tr("New Pattern"));
        missed.extend(english(&h, l));
        press(&mut h, tr("New Pattern"));
        press(&mut h, tr("Cancel"));
        press(&mut h, tr("Annotation Settings"));
        press(&mut h, tr("Line Styles"));
        missed.extend(english(&h, l));
        topmost(&mut h, tr("Patterns"));
        missed.extend(english(&h, l));
        press(&mut h, tr("Cancel"));
        shortcut(&mut h, "FR");
        press(&mut h, tr("Edit Type"));
        missed.extend(english(&h, l));
        press(&mut h, tr("Cancel"));
        press(&mut h, tr("Cancel Edit Mode"));
        click(&mut h, P2(5000.0, 0.0));
        missed.extend(english(&h, l));
        key(&mut h, Key::Escape);
        // The names of the project's own patterns, types and styles are in the project's language, English here, whatever the
        // interface speaks (`language.rs` knows them, for a project that starts in another).
        let m = &h.state().session.model;
        let own: Vec<&String> =
            m.fill_patterns.keys().chain(m.line_patterns.keys()).chain(m.region_types.keys()).chain(m.line_styles.keys()).collect();
        missed.retain(|s| !own.contains(&s));
        missed.sort();
        missed.dedup();
        assert!(missed.is_empty(), "{l:?}: left in English: {missed:?}");
    }
}

#[test]
fn the_wall_tool_draws_arcs_and_walls_on_the_location_line_picked() {
    let mut h = app("");
    tool(&mut h, "Wall");
    // Revit's Draw panel: a Start-End-Radius Arc takes its start, its end, then a point it passes through.
    press(&mut h, "Start-End-Radius Arc");
    click(&mut h, P2(0.0, 0.0));
    click(&mut h, P2(4000.0, 0.0));
    click(&mut h, P2(2000.0, -2000.0));
    assert_eq!(walls(&h), [(P2(0.0, 0.0), P2(4000.0, 0.0))]);
    let arc = ids(&h, "wall")[0];
    assert!((field(&h, arc, "arc").as_f64().unwrap() - 180.0).abs() < 1e-6, "{}", field(&h, arc, "arc"));
    assert_eq!(h.state().tool, Tool::Wall(vec![P2(4000.0, 0.0)]), "chained, the next one starts where it ends");
    key(&mut h, Key::Escape);
    // Straight again, on the exterior finish face: the Options Bar's Location Line.
    press(&mut h, "Line");
    h.get_by_role_and_label(Role::ComboBox, "Location Line:").click();
    h.run();
    press(&mut h, "Finish Face: Exterior");
    click(&mut h, P2(0.0, 3000.0));
    click(&mut h, P2(4000.0, 3000.0));
    key(&mut h, Key::Enter);
    let line = ids(&h, "wall")[1];
    assert_eq!((field(&h, line, "location"), field(&h, line, "arc")), (json!("exterior-finish"), Value::Null));
}

#[test]
fn a_selected_wall_attaches_flips_and_takes_another_location_line() {
    use egui_kittest::kittest::NodeT;
    let mut h = app(&format!("{BOX}\nroof {{}}"));
    click(&mut h, P2(4000.0, 0.0));
    let wall = h.state().selection[0];
    // Put on its interior face (going east, its exterior is to its left, north), its line stays where it is and the wall moves
    // north across it.
    h.get_by_role_and_label(Role::ComboBox, "Location Line").click();
    h.run();
    press(&mut h, "Finish Face: Interior");
    assert_eq!((field(&h, wall, "location"), field(&h, wall, "start")), (json!("interior-finish"), json!([0.0, 0.0])));
    // Attach Top/Base, then the roof, by its edge seen overhead: the wall's top follows it. Beside the wall's Mode panel a 1280
    // ribbon lists it in the Modify Wall panel.
    wall_tool(&mut h, "Attach Top/Base");
    let roof = ids(&h, "roof")[0];
    click(&mut h, P2(4000.0, -600.0));
    assert_eq!(field(&h, wall, "attach_top"), json!(roof));
    assert_eq!(h.state().selection, [wall], "the wall stays selected");
    let attached = h.get_by_role_and_label(Role::CheckBox, "Top is Attached").accesskit_node().toggled();
    assert_eq!(attached, Some(egui::accesskit::Toggled::True));
    // Flipped from the same tab, it runs the other way; detached, its top is its own again.
    press(&mut h, "Flip");
    assert_eq!(walls(&h)[0], (P2(8000.0, 0.0), P2(0.0, 0.0)));
    wall_tool(&mut h, "Detach Top/Base");
    assert_eq!(field(&h, wall, "attach_top"), Value::Null);
}

#[test]
fn type_properties_build_a_wall_types_layers() {
    use egui_kittest::kittest::{By, NodeT};
    let mut h = app(BOX);
    click(&mut h, P2(4000.0, 0.0));
    press(&mut h, "Edit Type");
    // One structure layer as thick as the type; a finish inserted outside it, a brick 100 thick.
    press(&mut h, "Insert Layer");
    let nth = |h: &Harness<BimApp>, role: Role, label: &'static str, n: usize| {
        h.query_all(By::new().role(role).label(label)).nth(n).map(|n| n.accesskit_node().id()).unwrap()
    };
    // Its material from the library.
    let pick = nth(&h, Role::ComboBox, "Material", 0);
    h.get_by(|n| n.id() == pick).click();
    h.run();
    press(&mut h, "Brick");
    let thick = nth(&h, Role::TextInput, "Thickness", 0);
    h.get_by(|n| n.id() == thick).focus();
    h.run();
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    h.get_by(|n| n.id() == thick).type_text("100");
    h.run();
    press(&mut h, "OK");
    let t = &h.state().session.model.types.wall["Generic - 200mm"];
    assert_eq!((t.thickness, t.layers.len()), (300.0, 2));
    assert_eq!((t.layers[0].material.as_str(), t.layers[0].thickness, t.layers[1].thickness), ("Brick", 100.0, 200.0));
    // Each is the layer it was after another is put in front of them.
    let were: Vec<_> = t.layers.iter().map(|l| l.guid).collect();
    press(&mut h, "Edit Type");
    press(&mut h, "Insert Layer");
    press(&mut h, "OK");
    let now: Vec<_> = h.state().session.model.types.wall["Generic - 200mm"].layers.iter().map(|l| l.guid).collect();
    assert_eq!((now.len(), &now[1..]), (3, &were[..]));
    assert!(!were.contains(&now[0]));
}

#[test]
fn a_layer_inserted_in_type_properties_leaves_the_others_their_guids_and_a_dimension_on_its_layer() {
    let mut h = app(r#"wall {"points": [[0, 0], [8000, 0]], "type": "Exterior - 300mm"}"#);
    let guids =
        |h: &Harness<BimApp>| h.state().session.model.types.wall["Exterior - 300mm"].layers.iter().map(|l| l.guid).collect::<Vec<_>>();
    let had = guids(&h);
    click(&mut h, P2(4000.0, 0.0));
    press(&mut h, "Edit Type");
    press(&mut h, "Insert Layer");
    press(&mut h, "OK");
    // A finish inserted outside: each layer the type had keeps its GUID, so what measures to it stays on it; the new one has its own.
    let now = guids(&h);
    assert_eq!(now.len(), had.len() + 1);
    assert_eq!(now[1..], had[..]);
    assert!(!now[0].is_nil() && !had.contains(&now[0]));
}

#[test]
fn duplicate_copies_a_types_layers() {
    let mut h = app(r#"wall {"points": [[0, 0], [8000, 0]], "type": "Exterior - 300mm"}"#);
    click(&mut h, P2(4000.0, 0.0));
    press(&mut h, "Edit Type");
    press(&mut h, "Duplicate…");
    type_into(&mut h, "New type", "Exterior copy");
    press(&mut h, "Create");
    press(&mut h, "OK");
    let types = &h.state().session.model.types.wall;
    // The same layers, each a copy with an id and a GUID of its own.
    let bare = |n: &str| {
        types[n].layers.iter().map(|l| bimcraft_core::model::Layer { id: 0, guid: Default::default(), ..l.clone() }).collect::<Vec<_>>()
    };
    assert_eq!(bare("Exterior copy"), bare("Exterior - 300mm"));
    assert!(types["Exterior copy"].layers.iter().zip(&types["Exterior - 300mm"].layers).all(|(a, b)| a.id != b.id && a.guid != b.guid));
}

#[test]
fn the_type_selectors_list_stays_in_the_window_and_scrolls() {
    // Issue 64: a component's list holds every family's types, taller than the window; it went off
    // the top and the bottom of it.
    let mut h = app(BOX);
    tool(&mut h, "Component");
    press(&mut h, "Type Selector");
    let list = h.ctx.memory(|m| m.areas().top_layer_id(egui::Order::Foreground).and_then(|l| m.area_rect(l.id)));
    let list = list.expect("the list is open");
    let window = h.ctx.content_rect();
    assert!(window.contains_rect(list), "{list:?} in {window:?}");
}

#[test]
fn a_nudge_is_ten_pixels_worth_rounded_down_to_one_two_or_five() {
    // Pixels a millimetre: 10 px is 125 mm, 250 mm, 667 mm, 33 mm and half a millimetre.
    for (scale, step) in [(0.08, 100.0), (0.04, 200.0), (0.015, 500.0), (0.3, 20.0), (20.0, 1.0), (f64::NAN, 1.0), (0.0, 1.0)] {
        assert_eq!(crate::nudge_step(scale), step, "{scale} px/mm");
    }
}

#[test]
fn the_arrow_keys_nudge_the_selection_a_step_the_zoom_gives_and_shift_ten() {
    // Issue 529: as in Revit, the arrow keys move what is selected a little, without Move.
    let mut h = app(&format!("{BOX}\ncolumn {{\"at\": [4000, 3000]}}"));
    let column = ids(&h, "column")[0];
    let at = |h: &Harness<BimApp>| serde_json::from_value::<[f64; 2]>(field(h, column, "at")).unwrap();
    // Nothing selected: the arrows move nothing.
    key(&mut h, Key::ArrowRight);
    assert_eq!(at(&h), [4000.0, 3000.0]);
    click(&mut h, P2(4000.0, 3000.0));
    assert_eq!(h.state().selection, vec![column]);
    let key_of = h.state().plan_key().unwrap();
    let step = crate::nudge_step(h.state().canvas.view(key_of).unwrap().scale);
    assert!(step >= 1.0);
    key(&mut h, Key::ArrowRight);
    assert_eq!(at(&h), [4000.0 + step, 3000.0]);
    key(&mut h, Key::ArrowUp);
    assert_eq!(at(&h), [4000.0 + step, 3000.0 + step]);
    // Shift: ten steps.
    shift_key(&mut h, Key::ArrowLeft);
    assert_eq!(at(&h), [4000.0 - 9.0 * step, 3000.0 + step]);
    key(&mut h, Key::ArrowDown);
    assert_eq!(at(&h), [4000.0 - 9.0 * step, 3000.0]);
    // Each press is a Move of its own: Undo takes back the last one alone, and the column stays selected for more.
    h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    h.run();
    assert_eq!(at(&h), [4000.0 - 9.0 * step, 3000.0 + step]);
    // Another tool has the arrows to itself.
    key(&mut h, Key::Escape);
    h.state_mut().selection = vec![column];
    h.state_mut().tool = Tool::Wall(Vec::new());
    h.run();
    key(&mut h, Key::ArrowRight);
    assert_eq!(at(&h), [4000.0 - 9.0 * step, 3000.0 + step]);
}

#[test]
fn space_turns_a_column_taken_up_and_dragged_and_the_drag_goes_on() {
    // Issue 470: as in Revit, Space while a placed element is dragged turns it a quarter turn about its own point.
    let mut h = app(&format!("{BOX}\ncolumn {{\"at\": [4000, 3000]}}"));
    let column = ids(&h, "column")[0];
    let (a, b) = (h.state().screen(P2(4000.0, 3000.0)), h.state().screen(P2(5000.0, 2000.0)));
    h.hover_at(a);
    h.run();
    h.event(Event::PointerButton { pos: a, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE });
    h.run();
    for t in [0.25, 0.5] {
        h.hover_at(a + (b - a) * t);
        h.run();
    }
    key(&mut h, Key::Space);
    assert_eq!(field(&h, column, "angle"), json!(90.0), "turned while it is dragged");
    assert_eq!(field(&h, column, "at"), json!([4000.0, 3000.0]), "about its own point, not yet moved");
    for t in [0.75, 1.0] {
        h.hover_at(a + (b - a) * t);
        h.run();
    }
    h.event(Event::PointerButton { pos: b, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE });
    h.run();
    let at = serde_json::from_value::<[f64; 2]>(field(&h, column, "at")).unwrap();
    assert!(at[0] > 4500.0 && at[1] < 2500.0, "the drag went on: {at:?}");
    assert_eq!(field(&h, column, "angle"), json!(90.0));
    // Selected and not dragged, Space turns it again where it stands.
    assert_eq!(h.state().selection, vec![column]);
    key(&mut h, Key::Space);
    assert_eq!(field(&h, column, "angle"), json!(180.0));
    assert_eq!(serde_json::from_value::<[f64; 2]>(field(&h, column, "at")).unwrap(), at);
}

#[test]
fn space_turns_a_selected_component_and_leaves_a_walls_flip_alone() {
    let mut h = app(&format!("{BOX}\ncomponent {{\"family\": \"Bed\", \"type\": \"900 x 2000\", \"at\": [2000, 2000]}}"));
    let bed = ids(&h, "component")[0];
    h.state_mut().selection = vec![bed];
    h.run();
    key(&mut h, Key::Space);
    assert_eq!((field(&h, bed, "angle"), field(&h, bed, "at")), (json!(90.0), json!([2000.0, 2000.0])));
    assert_eq!(h.state().session.history().last(), Some(&"Rotate"));
    // A wall has a flip, which Space keeps doing: it isn't turned.
    let wall = ids(&h, "wall")[0];
    h.state_mut().selection = vec![wall];
    h.run();
    key(&mut h, Key::Space);
    assert_eq!(h.state().session.history().last(), Some(&"Flip"));
}

#[test]
fn the_component_tool_places_a_familys_type_that_space_turns() {
    let mut h = app(BOX);
    tool(&mut h, "Component");
    assert!(h.query_by_label("Modify | Place Component").is_some());
    press(&mut h, "Type Selector");
    // The list holds every family's types: this one lies under its fold.
    h.get_by_label("Bed: 900 x 2000").scroll_to_me();
    h.run();
    press(&mut h, "Bed: 900 x 2000");
    // A quarter turn before it goes down, as Revit's Space gives.
    key(&mut h, Key::Space);
    click(&mut h, P2(4000.0, 3000.0));
    let c = ids(&h, "component");
    assert_eq!(c.len(), 1);
    assert_eq!(
        (field(&h, c[0], "family"), field(&h, c[0], "type"), field(&h, c[0], "angle"), field(&h, c[0], "at")),
        (json!("Bed"), json!("900 x 2000"), json!(90.0), json!([4000.0, 3000.0]))
    );
    // The Project Browser's families: a type of one under its category, picked, is the one the tool places.
    key(&mut h, Key::Escape);
    for label in ["Families", "Furniture", "Table", "2000 x 1000"] {
        h.get_by_label(label).click_accesskit();
        h.run();
    }
    assert_eq!(h.state().tool, Tool::Component);
    click(&mut h, P2(4000.0, 1500.0));
    let c = ids(&h, "component");
    assert_eq!((field(&h, c[1], "family"), field(&h, c[1], "type")), (json!("Table"), json!("2000 x 1000")));
}

#[test]
fn rotate_turns_a_component_about_its_own_point() {
    // Wide: a fixture's Modify tab has its Routing panel (Connect Into) too, which folds Rotate into a list at 1280.
    let mut h = wide(&format!("{BOX}\ncomponent {{\"family\": \"WC\", \"at\": [4000, 5850]}}"));
    let c = ids(&h, "component")[0];
    click(&mut h, P2(4000.0, 5670.0));
    assert_eq!(h.state().selection, [c]);
    press(&mut h, "Rotate");
    assert!(matches!(h.state().tool, Tool::Rotate { centre, .. } if centre == P2(4000.0, 5850.0)), "{:?}", h.state().tool);
}

#[test]
fn rotate_turns_a_camera_about_its_eye_by_default() {
    let mut h = app(&format!("{BOX}\ncamera {{\"eye\": [5000, 5000, 1500], \"target\": [6000, 5000, 1200]}}"));
    let camera = ids(&h, "view3d")[0];
    click(&mut h, P2(5000.0, 5000.0));
    assert_eq!(h.state().selection, [camera]);
    press(&mut h, "Rotate");
    assert!(
        matches!(h.state().tool, Tool::Rotate { centre, .. } if centre == P2(5000.0, 5000.0)),
        "the camera turns about its eye: {:?}",
        h.state().tool
    );
}

#[test]
fn rotating_a_camera_about_its_eye_keeps_the_eye_and_turns_the_target() {
    let mut h = app(&format!("{BOX}\ncamera {{\"eye\": [5000, 5000, 1500], \"target\": [6000, 5000, 1200]}}"));
    let camera = ids(&h, "view3d")[0];
    click(&mut h, P2(5000.0, 5000.0));
    press(&mut h, "Rotate");
    click(&mut h, P2(6000.0, 5000.0));
    click(&mut h, P2(5000.0, 6000.0));
    let cam = field(&h, camera, "camera");
    assert_eq!(cam["eye"], json!([5000.0, 5000.0, 1500.0]), "the eye stays");
    let target = cam["target"].as_array().unwrap();
    assert!((target[0].as_f64().unwrap() - 5000.0).abs() < 0.01 && (target[1].as_f64().unwrap() - 6000.0).abs() < 0.01, "{cam}");
    assert_eq!(target[2], json!(1200.0), "the target keeps its height");
}

#[test]
fn rotate_centre_shows_a_walls_snap_before_the_click_and_takes_it() {
    use bimcraft_core::snap::Kind;
    let mut h = wide(BOX);
    click(&mut h, P2(4000.0, 0.0));
    press(&mut h, "Rotate");
    press(&mut h, "Place Centre");
    let f = hover(&mut h, P2(8030.0, 20.0)).expect("a snap marker before the click");
    assert_eq!((f.kind, f.at), (Kind::Endpoint, P2(8000.0, 0.0)), "{f:?}");
    click(&mut h, P2(8030.0, 20.0));
    assert!(matches!(h.state().tool, Tool::Rotate { centre, .. } if centre == P2(8000.0, 0.0)), "{:?}", h.state().tool);
}

#[test]
fn rotate_snaps_the_angle_s_start_and_end_to_what_is_drawn() {
    let mut h = wide(&format!("{BOX}\nwall {{\"points\": [[1000, 3000], [3000, 3000]]}}"));
    let wall =
        ids(&h, "wall").into_iter().find(|id| h.state().session.model.wall(*id).is_some_and(|w| w.start == P2(1000.0, 3000.0))).unwrap();
    click(&mut h, P2(2000.0, 3000.0));
    press(&mut h, "Rotate");
    // About the wall's middle, from near one of the box's corners to near another: the rays run to the corners themselves.
    click(&mut h, P2(8030.0, 25.0));
    click(&mut h, P2(8030.0, 5975.0));
    let w = h.state().session.model.wall(wall).cloned().unwrap();
    let a = 2.0 * 0.5f64.atan();
    let end = P2(2000.0 + 1000.0 * a.cos(), 3000.0 + 1000.0 * a.sin());
    assert!(w.end.dist(end) < 0.01, "turned {:.3}°: {:?}, not {:?}", a.to_degrees(), w.end, end);
}

#[test]
fn rotate_takes_an_angle_typed_over_the_view() {
    let mut h = wide(BOX);
    let wall = ids(&h, "wall").into_iter().find(|id| h.state().session.model.wall(*id).is_some_and(|w| w.start == P2(0.0, 0.0))).unwrap();
    click(&mut h, P2(4000.0, 0.0));
    press(&mut h, "Rotate");
    // As Revit takes it: typed straight away (or after the start's click), Enter turns by it.
    h.event(Event::Text("-90".into()));
    h.run();
    assert!(matches!(h.state().tool, Tool::Rotate { .. }), "typing is no shortcut here: {:?}", h.state().tool);
    h.key_press(Key::Enter);
    h.run();
    let w = h.state().session.model.wall(wall).cloned().unwrap();
    assert!(w.start.dist(P2(4000.0, 4000.0)) < 1e-6 && w.end.dist(P2(4000.0, -4000.0)) < 1e-6, "{:?} {:?}", w.start, w.end);
    assert_eq!(h.state().tool, Tool::Modify);
}

#[test]
fn rotate_centre_snaps_to_a_notes_anchor() {
    use bimcraft_core::snap::Kind;
    let mut h = wide(&format!("{BOX}\ntext {{\"text\": \"Note\", \"at\": [4000, 3000], \"leader\": [5000, 3000]}}"));
    click(&mut h, P2(4000.0, 0.0));
    press(&mut h, "Rotate");
    press(&mut h, "Place Centre");
    let f = hover(&mut h, P2(4020.0, 3020.0)).expect("the note's anchor");
    assert_eq!((f.kind, f.at), (Kind::Anchor, P2(4000.0, 3000.0)), "{f:?}");
    click(&mut h, P2(4020.0, 3020.0));
    assert!(matches!(h.state().tool, Tool::Rotate { centre, .. } if centre == P2(4000.0, 3000.0)), "{:?}", h.state().tool);
}

#[test]
fn a_click_on_a_cameras_mark_takes_its_eye() {
    let mut h = wide(&format!("{BOX}\ncamera {{\"eye\": [5000, 5000, 1500], \"target\": [6000, 5000, 1200]}}"));
    click(&mut h, P2(4000.0, 0.0));
    press(&mut h, "Rotate");
    press(&mut h, "Place Centre");
    // The body stands behind the eye, against the way the camera looks: ten pixels west of it.
    let eye = h.state().screen(P2(5000.0, 5000.0));
    click_at(&mut h, eye - vec2(10.0, 0.0));
    assert!(matches!(h.state().tool, Tool::Rotate { centre, .. } if centre == P2(5000.0, 5000.0)), "{:?}", h.state().tool);
}

#[test]
fn manage_snaps_has_annotation_anchors() {
    let mut h = app(BOX);
    assert!(h.state().snaps.annotation);
    press(&mut h, "Manage");
    press(&mut h, "Snaps");
    assert!(h.query_by_label("Annotation Anchor").is_some());
    pick(&mut h, Role::CheckBox, "Annotation Anchor");
    press(&mut h, "Close");
    assert!(!h.state().snaps.annotation);
}

#[test]
fn properties_and_type_properties_edit_a_components_parameters() {
    let stool = r#"family {"name": "Stool", "parameters": [{"name": "Seat", "instance": true, "value": 450}, {"name": "Size", "value": 400}], "types": {"A": {}}, "forms": [{"profile": [[0, 0], ["Size", 0], ["Size", "Size"], [0, "Size"]], "to": "Seat"}]}
component {"family": "Stool", "at": [3000, 2000]}"#;
    let mut h = app(&format!("{BOX}\n{stool}"));
    let c = ids(&h, "component")[0];
    // Picked by its outline.
    click(&mut h, P2(3200.0, 2000.0));
    assert_eq!(h.state().selection, [c]);
    // Named for its family's category, as Revit's.
    assert!(h.query_by_label("Modify | Furniture").is_some());
    // Its instance parameter, in Properties.
    type_into(&mut h, "Seat", "500");
    key(&mut h, Key::Enter);
    assert_eq!(field(&h, c, "params")["Seat"], json!(500.0));
    // Its type's, in Type Properties; Duplicate makes another, which OK puts it on.
    press(&mut h, "Edit Type");
    type_into(&mut h, "Size", "600");
    press(&mut h, "OK");
    assert_eq!(h.state().session.model.families["Stool"].types["A"]["Size"], json!(600.0));
    press(&mut h, "Edit Type");
    press(&mut h, "Duplicate…");
    type_into(&mut h, "New type", "B");
    press(&mut h, "Create");
    press(&mut h, "OK");
    assert_eq!(h.state().session.model.families["Stool"].types["B"]["Size"], json!(600.0));
    assert_eq!(field(&h, c, "type"), json!("B"));
}

#[test]
fn floors_go_under_the_walls_and_a_slope_arrow_slopes_them() {
    let mut h = app(BOX);
    tool(&mut h, "Floor");
    press(&mut h, "Walls' Outline");
    choose(&mut h, "Location Line:", "Wall Centre Line");
    press(&mut h, "DRAW");
    press(&mut h, "Finish Edit Mode");
    let floor = ids(&h, "floor");
    assert_eq!((floor.len(), field(&h, floor[0], "area_m2")), (1, json!(48.0)));
    assert_eq!(h.state().selection, floor, "finished, the floor is selected");
    assert!(h.query_by_label("Modify | Floors").is_some() && h.query_by_label("Height Offset From Level").is_some());
    // Its slope arrow, from Shape Editing: its tail, then its head, at the Options Bar's slope.
    press(&mut h, "Slope Arrow");
    type_into(&mut h, "Slope:", "3");
    click(&mut h, P2(1000.0, 3000.0));
    click(&mut h, P2(7000.0, 3000.0));
    assert_eq!((field(&h, floor[0], "slope"), field(&h, floor[0], "arrow")), (json!(3.0), json!([[1000.0, 3000.0], [7000.0, 3000.0]])));
    assert_eq!((h.state().selection.as_slice(), &h.state().tool), (floor.as_slice(), &Tool::Modify), "the floor stays selected");
}

#[test]
fn shape_editing_raises_points_draws_split_lines_and_resets_a_floor() {
    let mut h = wide(BOX);
    tool(&mut h, "Floor");
    press(&mut h, "Walls' Outline");
    choose(&mut h, "Location Line:", "Wall Centre Line");
    press(&mut h, "DRAW");
    press(&mut h, "Finish Edit Mode");
    let floor = ids(&h, "floor");
    // A drain 30 mm down in its middle, from Shape Editing's Add Point at the Options Bar's elevation.
    press(&mut h, "Add Point");
    type_into(&mut h, "Offset from Surface:", "-30");
    click(&mut h, P2(4000.0, 3000.0));
    let shape = field(&h, floor[0], "shape");
    assert_eq!((shape["points"][0]["at"].clone(), shape["points"][0]["z"].clone()), (json!([4000.0, 3000.0]), json!(-30.0)), "{shape}");
    assert_eq!(field(&h, floor[0], "top"), json!([-30.0, 0.0]));
    assert_eq!((h.state().selection.as_slice(), &h.state().tool), (floor.as_slice(), &Tool::AddPoint), "ready for the next point");
    // With Absolute, an elevation above the level, not the top: 10 mm under the level is 10 mm under the top here.
    pick(&mut h, Role::RadioButton, "Absolute");
    type_into(&mut h, "Elevation:", "-10");
    click(&mut h, P2(2000.0, 1500.0));
    assert_eq!(field(&h, floor[0], "shape")["points"].as_array().map(Vec::len), Some(2));
    // A split line from a corner to the drain, each click snapping to them.
    press(&mut h, "Add Split Line");
    click(&mut h, P2(40.0, 5960.0));
    click(&mut h, P2(3970.0, 3030.0));
    let lines = field(&h, floor[0], "shape")["lines"].clone();
    assert_eq!((lines[0]["a"].clone(), lines[0]["b"].clone()), (json!([0.0, 6000.0]), json!([4000.0, 3000.0])), "{lines}");
    assert_eq!(h.state().tool, Tool::AddSplitLine(None), "ready for the next line");
    // Reset Shape takes it all off, the floor still selected.
    press(&mut h, "Reset Shape");
    assert_eq!(field(&h, floor[0], "shape"), json!(null));
    assert_eq!(h.state().selection, floor);
}

#[test]
fn modify_sub_elements_selects_then_sets_a_points_height_or_an_edges_both_ends_and_deletes() {
    let mut h = wide(BOX);
    tool(&mut h, "Floor");
    press(&mut h, "Walls' Outline");
    choose(&mut h, "Location Line:", "Wall Centre Line");
    press(&mut h, "DRAW");
    press(&mut h, "Finish Edit Mode");
    let floor = ids(&h, "floor");
    press(&mut h, "Add Point");
    type_into(&mut h, "Offset from Surface:", "-30");
    click(&mut h, P2(4000.0, 3000.0));
    let id = field(&h, floor[0], "shape")["points"][0]["id"].clone();
    // Nothing picked, the Elevation is blank; the drain picked, a little off it, it reads its height, and what's typed
    // there, Enter, lowers it: the same point.
    press(&mut h, "Modify Sub Elements");
    assert_eq!(h.state().shape_z, "");
    click(&mut h, P2(4030.0, 2970.0));
    assert_eq!((h.state().shape_picked.len(), h.state().shape_z.as_str()), (1, "-30"));
    type_into(&mut h, "Elevation:", "-50");
    key(&mut h, Key::Enter);
    let points = field(&h, floor[0], "shape")["points"].clone();
    assert_eq!((points.as_array().map(Vec::len), points[0]["id"].clone(), points[0]["z"].clone()), (Some(1), id, json!(-50.0)), "{points}");
    // An edge of the outline: both its corners, each a point now.
    click(&mut h, P2(4000.0, 20.0));
    assert_eq!(h.state().shape_z, "0");
    type_into(&mut h, "Elevation:", "20");
    key(&mut h, Key::Enter);
    let points = field(&h, floor[0], "shape")["points"].clone();
    let at = |x: f64, y: f64| points.as_array().unwrap().iter().find(|p| p["at"] == json!([x, y])).map(|p| p["z"].clone());
    assert_eq!((at(0.0, 0.0), at(8000.0, 0.0)), (Some(json!(20.0)), Some(json!(20.0))), "{points}");
    assert_eq!(field(&h, floor[0], "top"), json!([-50.0, 20.0]));
    // The drain added with Shift: two heights, the Elevation blank; one typed sets them all.
    click_with(&mut h, P2(4000.0, 3000.0), Modifiers::SHIFT);
    assert_eq!((h.state().shape_picked.len(), h.state().shape_z.as_str()), (2, ""));
    type_into(&mut h, "Elevation:", "5");
    key(&mut h, Key::Enter);
    let zs: Vec<Value> = field(&h, floor[0], "shape")["points"].as_array().unwrap().iter().map(|p| p["z"].clone()).collect();
    assert!(zs.iter().all(|z| *z == json!(5.0)), "{zs:?}");
    // Delete takes the drain off, the floor kept; its corners go back to the top's height.
    click(&mut h, P2(4000.0, 3000.0));
    key(&mut h, Key::Delete);
    let shape = field(&h, floor[0], "shape");
    assert!(!shape["points"].as_array().unwrap().iter().any(|p| p["at"] == json!([4000.0, 3000.0])), "{shape}");
    assert_eq!((ids(&h, "floor"), &h.state().tool), (floor.clone(), &Tool::ModifySubElements));
}

#[test]
fn modify_sub_elements_drags_a_point_with_its_split_lines_and_labels_its_height() {
    let mut h = wide(BOX);
    tool(&mut h, "Floor");
    press(&mut h, "Walls' Outline");
    choose(&mut h, "Location Line:", "Wall Centre Line");
    press(&mut h, "DRAW");
    press(&mut h, "Finish Edit Mode");
    let floor = ids(&h, "floor");
    press(&mut h, "Add Point");
    type_into(&mut h, "Offset from Surface:", "-30");
    click(&mut h, P2(4000.0, 3000.0));
    press(&mut h, "Add Split Line");
    click(&mut h, P2(40.0, 5960.0));
    click(&mut h, P2(3970.0, 3030.0));
    // While shaping, the point's height beside it.
    assert!(painted(&h).iter().any(|t| t == "-30"), "{:?}", painted(&h));
    let id = field(&h, floor[0], "shape")["points"][0]["id"].clone();
    // Its grip dragged: the same point, at its height, somewhere else, and the split line ending there with it.
    press(&mut h, "Modify Sub Elements");
    drag(&mut h, P2(4000.0, 3000.0), P2(5000.0, 2000.0));
    let shape = field(&h, floor[0], "shape");
    let p = &shape["points"][0];
    assert_eq!((p["id"].clone(), p["at"].clone(), p["z"].clone()), (id, json!([5000.0, 2000.0]), json!(-30.0)), "{shape}");
    assert_eq!(shape["lines"][0]["b"], json!([5000.0, 2000.0]), "{shape}");
    assert_eq!((h.state().selection.as_slice(), &h.state().tool), (floor.as_slice(), &Tool::ModifySubElements));
    // Away from shaping, no labels.
    key(&mut h, Key::Escape);
    key(&mut h, Key::Escape);
    assert!(!painted(&h).iter().any(|t| t == "-30"), "{:?}", painted(&h));
}

#[test]
fn a_shape_points_grip_held_mid_drag_previews_where_it_and_its_creases_will_go() {
    let mut h = app(r#"floor {"boundary": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]]}"#);
    let floor = ids(&h, "floor")[0];
    h.state_mut().run("edit_shape", json!({"id": floor, "points": [{"at": [4000, 3000], "z": -30}]}));
    click(&mut h, P2(4000.0, 0.0));
    press(&mut h, "Modify Sub Elements");
    let (a, b) = (h.state().screen(P2(4000.0, 3000.0)), h.state().screen(P2(5000.0, 2000.0)));
    h.hover_at(a);
    h.run();
    h.event(Event::PointerButton { pos: a, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE });
    h.run();
    for t in [0.5, 1.0] {
        h.hover_at(a + (b - a) * t);
        h.run();
    }
    // Held: the model as it was; the preview with the drain where the cursor is, the creases running to it.
    assert_eq!(field(&h, floor, "shape")["points"][0]["at"], json!([4000.0, 3000.0]));
    let preview = h.state().shape_preview.clone().expect("a preview while the grip is held");
    assert_eq!((preview.shape.points[0].at, preview.shape.points[0].z), (P2(5000.0, 2000.0), -30.0));
    let creases = h.state().session.model.shape_creases(&preview);
    assert_eq!(creases.iter().flatten().filter(|p| (p[0], p[1]) == (5000.0, 2000.0)).count(), 4, "{creases:?}");
    h.event(Event::PointerButton { pos: b, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE });
    h.run();
    assert_eq!(field(&h, floor, "shape")["points"][0]["at"], json!([5000.0, 2000.0]));
    assert!(h.state().shape_preview.is_none());
}

#[test]
fn elevations_read_from_the_elevation_base_the_unshaped_top_the_level_or_the_project_zero() {
    // On Level 2, 3000 mm up, its top 50 mm over the level.
    let mut h = app_wide(r#"floor {"level": 100001, "offset": 50, "boundary": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]]}"#);
    topmost(&mut h, "Level 2");
    let floor = ids(&h, "floor");
    click(&mut h, P2(4000.0, 0.0));
    assert_eq!(h.state().selection, floor);
    // Absolute over the level: 30 mm under Level 2, 80 mm under the top.
    press(&mut h, "Add Point");
    pick(&mut h, Role::RadioButton, "Absolute");
    h.state_mut().shape_base = crate::shape::Base::Level;
    type_into(&mut h, "Elevation:", "-30");
    click(&mut h, P2(4000.0, 3000.0));
    assert_eq!(field(&h, floor[0], "shape")["points"][0]["z"], json!(-80.0), "{}", field(&h, floor[0], "shape"));
    // Modify Sub Elements reads it from each base: 30 under the level, 2970 over the project's zero, 80 under the top.
    press(&mut h, "Modify Sub Elements");
    h.state_mut().shape_base = crate::shape::Base::Level;
    click(&mut h, P2(4000.0, 3000.0));
    assert_eq!(h.state().shape_z, "-30");
    h.state_mut().shape_base = crate::shape::Base::Project;
    h.state_mut().shape_refresh();
    assert_eq!(h.state().shape_z, "2970");
    h.state_mut().shape_base = crate::shape::Base::Floor;
    h.state_mut().shape_refresh();
    assert_eq!(h.state().shape_z, "-80");
    // Typed over the project's zero, set so.
    h.state_mut().shape_base = crate::shape::Base::Project;
    type_into(&mut h, "Elevation:", "3000");
    key(&mut h, Key::Enter);
    assert_eq!(field(&h, floor[0], "shape")["points"][0]["z"], json!(-50.0));
    assert!(h.query_by_label("Elevation Base:").is_some());
}

#[test]
fn the_floor_tool_leaves_a_courtyard_open_inside_a_loop_of_walls_standing_free() {
    let mut h = app(r#"wall {"points": [[0, 0], [16000, 0], [16000, 16000], [0, 16000]], "closed": true}
wall {"points": [[6000, 6000], [10000, 6000], [10000, 10000], [6000, 10000]], "closed": true}"#);
    tool(&mut h, "Floor");
    press(&mut h, "Walls' Outline");
    choose(&mut h, "Location Line:", "Wall Centre Line");
    press(&mut h, "DRAW");
    press(&mut h, "Finish Edit Mode");
    let floor = ids(&h, "floor");
    assert_eq!(floor.len(), 1);
    let courtyard = json!([[[6000.0, 6000.0], [6000.0, 10000.0], [10000.0, 10000.0], [10000.0, 6000.0]]]);
    assert_eq!((field(&h, floor[0], "openings"), field(&h, floor[0], "area_m2")), (courtyard, json!(240.0)), "the loop's centre lines");
}

#[test]
fn ceilings_are_sketched_and_show_in_their_ceiling_plan() {
    use egui_kittest::kittest::NodeT;
    let mut h = app(BOX);
    tool(&mut h, "Ceiling");
    assert!(h.query_by_label("Modify | Create Ceiling Boundary").is_some());
    type_into(&mut h, "Height Offset:", "2400");
    press(&mut h, "Rectangle");
    click(&mut h, P2(1000.0, 1000.0));
    click(&mut h, P2(7000.0, 5000.0));
    press(&mut h, "Finish Edit Mode");
    assert!(h.state().sketch.is_none(), "{}", h.state().status.text);
    let c = ids(&h, "ceiling");
    assert_eq!((c.len(), field(&h, c[0], "offset"), field(&h, c[0], "area_m2")), (1, json!(2400.0), json!(24.0)));
    assert_eq!(h.state().tool, Tool::Modify);
    // The browser's Ceiling Plans open the level's reflected ceiling plan: its tiles pick the ceiling.
    let lowest = h.get_all_by_label("Level 1").max_by(|a, b| a.rect().top().total_cmp(&b.rect().top())).map(|n| n.accesskit_node().id());
    h.get_by(|n| Some(n.id()) == lowest).scroll_to_me();
    h.run();
    let pos = h.get_by(|n| Some(n.id()) == lowest).rect().center();
    double_click_at(&mut h, pos);
    assert_eq!(h.state().sheet, Sheet::Ceiling(100000));
    assert!(h.query_by_label("Ceiling Plan: Level 1").is_some(), "its tab names the view");
    click(&mut h, P2(1000.0, 3000.0));
    assert_eq!(h.state().selection, c, "a click on the ceiling's edge picks it");
    assert!(h.query_by_label("Modify | Ceilings").is_some());
}

/// What the last frame painted as text: labels, and what the canvas writes beside the cursor.
fn painted(h: &Harness<BimApp>) -> Vec<String> {
    fn texts(s: &egui::Shape, out: &mut Vec<String>) {
        match s {
            egui::Shape::Text(t) => out.push(t.galley.text().to_string()),
            egui::Shape::Vec(v) => v.iter().for_each(|s| texts(s, out)),
            _ => {}
        }
    }
    let mut out = Vec::new();
    h.output().shapes.iter().for_each(|c| texts(&c.shape, &mut out));
    out
}

#[test]
fn a_ceiling_contour_with_an_inner_loop_makes_an_opening() {
    let mut h = app(BOX);
    tool(&mut h, "Ceiling");
    press(&mut h, "Rectangle");
    click(&mut h, P2(1000.0, 1000.0));
    click(&mut h, P2(7000.0, 5000.0));
    press(&mut h, "Rectangle");
    click(&mut h, P2(2000.0, 2000.0));
    click(&mut h, P2(6000.0, 4000.0));
    press(&mut h, "Finish Edit Mode");
    let c = ids(&h, "ceiling");
    assert_eq!(c.len(), 1, "{}", h.state().status.text);
    assert_eq!(field(&h, c[0], "openings").as_array().map(Vec::len), Some(1));
    assert_eq!(field(&h, c[0], "area_m2"), json!(16.0), "24 m² less the 8 m² opening");
}

#[test]
fn shaft_openings_are_sketched_and_cut_the_floors_they_pass_through() {
    let mut h = app(&format!("{BOX}\nfloor {{\"level\": 100001, \"boundary\": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]]}}"));
    tool(&mut h, "Shaft");
    assert!(h.query_by_label("Modify | Create Shaft Opening Sketch").is_some());
    press(&mut h, "Rectangle");
    click(&mut h, P2(3000.0, 2000.0));
    click(&mut h, P2(4000.0, 4000.0));
    press(&mut h, "Finish Edit Mode");
    let shaft = ids(&h, "shaft");
    assert_eq!((shaft.len(), field(&h, shaft[0], "area_m2"), field(&h, shaft[0], "top_level")), (1, json!(2.0), json!(100001)));
    assert_eq!(field(&h, ids(&h, "floor")[0], "area_m2"), json!(46.0), "the floor above, less the hole");
    assert_eq!(h.state().tool, Tool::Modify);
    // Selected by its cross, its palette.
    click(&mut h, P2(3500.0, 3000.0));
    assert_eq!(h.state().selection, shaft);
    assert!(h.query_by_label("Modify | Shaft Openings").is_some() && h.query_by_label("Top Constraint").is_some());
}

#[test]
fn a_shaft_contour_with_a_hole_and_an_island_makes_two_shafts() {
    let mut h = app(&format!("{BOX}\nfloor {{\"level\": 100001, \"boundary\": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]]}}"));
    tool(&mut h, "Shaft");
    press(&mut h, "Rectangle");
    click(&mut h, P2(1000.0, 1000.0));
    click(&mut h, P2(7000.0, 5000.0));
    press(&mut h, "Rectangle");
    click(&mut h, P2(2000.0, 2000.0));
    click(&mut h, P2(6000.0, 4000.0));
    press(&mut h, "Rectangle");
    click(&mut h, P2(3000.0, 2500.0));
    click(&mut h, P2(5000.0, 3500.0));
    press(&mut h, "Finish Edit Mode");
    let shafts = ids(&h, "shaft");
    assert_eq!(shafts.len(), 2, "the outer shaft and the island: {}", h.state().status.text);
    assert_eq!(field(&h, shafts[0], "openings").as_array().map(Vec::len), Some(1), "the outer shaft keeps its hole");
    assert_eq!(field(&h, ids(&h, "floor")[0], "area_m2"), json!(30.0), "48 m² less 16 m² round the hole and the 2 m² island");
}

#[test]
fn roofs_by_extrusion_take_a_line_then_how_far_across() {
    let mut h = app(BOX);
    tool(&mut h, "Roof by Extrusion");
    assert!(h.query_by_label("Modify | Create Extrusion Roof").is_some());
    // Along the south wall, then across to the north one: a gable rising 30° to a ridge over the middle.
    click(&mut h, P2(0.0, 0.0));
    click(&mut h, P2(8000.0, 0.0));
    assert!(ids(&h, "roof").is_empty(), "two clicks are its line");
    click(&mut h, P2(4000.0, 6000.0));
    let roof = ids(&h, "roof");
    assert_eq!(roof.len(), 1);
    let x = field(&h, roof[0], "extrusion");
    assert_eq!((&x["line"], &x["from"], &x["to"]), (&json!([[0.0, 0.0], [8000.0, 0.0]]), &json!(0.0), &json!(6000.0)));
    let ridge = field(&h, roof[0], "ridge").as_f64().unwrap();
    assert!((ridge - (3000.0 + 4000.0 * 30f64.to_radians().tan())).abs() < 0.01, "on Level 2: {ridge}");
    assert_eq!(h.state().selection, roof, "finished, the roof is selected");
    assert!(h.query_by_label("Extrusion End").is_some());
    // A shed rises along the whole line; swept the other way, it lies to the line's right.
    tool(&mut h, "Roof by Extrusion");
    press(&mut h, "Shed");
    for p in [P2(0.0, 6000.0), P2(8000.0, 6000.0), P2(4000.0, 0.0)] {
        click(&mut h, p);
    }
    let shed = ids(&h, "roof")[1];
    let x = field(&h, shed, "extrusion");
    assert_eq!((x["profile"].as_array().map(Vec::len), &x["from"], &x["to"]), (Some(2), &json!(-6000.0), &json!(0.0)));
}

#[test]
fn dormers_go_where_a_roof_slope_is_clicked() {
    let mut h = app(&format!("{BOX}\nroof {{\"slope\": 45}}"));
    tool(&mut h, "Dormer");
    assert!(h.query_by_label("Modify | Dormer").is_some());
    type_into(&mut h, "Height:", "1000");
    click(&mut h, P2(4000.0, 800.0));
    let roofs = ids(&h, "roof");
    assert_eq!(roofs.len(), 2, "{}", h.state().status.text);
    assert_eq!(field(&h, roofs[1], "join"), json!(roofs[0]), "its roof runs into the one it stands on");
    assert_eq!((ids(&h, "wall").len(), ids(&h, "window").len()), (7, 1), "its front and sides, a window in its front");
    assert_eq!(h.state().tool, Tool::Dormer, "ready for the next one");
}

#[test]
fn no_slope_and_defines_slope_set_the_roof_edge_clicked() {
    let mut h = app(&format!("{BOX}\nroof {{}}"));
    // The roof, by its edge overhead in Level 1's plan, then Shape Editing's No Slope.
    click(&mut h, P2(-600.0, 3000.0));
    let roof = ids(&h, "roof")[0];
    assert_eq!(h.state().selection, vec![roof]);
    press(&mut h, "No Slope");
    // Its east end and its west end, twice clicked and still without a slope; the east one, sloping again.
    click(&mut h, P2(8600.0, 3000.0));
    click(&mut h, P2(8600.0, 3000.0));
    click(&mut h, P2(-600.0, 3000.0));
    assert_eq!(field(&h, roof, "gables"), json!([1, 3]));
    press(&mut h, "Defines Slope");
    click(&mut h, P2(8600.0, 3000.0));
    assert_eq!(field(&h, roof, "gables"), json!([3]));
    assert_eq!(
        (h.state().selection.as_slice(), &h.state().tool),
        (&[roof][..], &Tool::RoofEdge { slopes: true }),
        "the roof stays selected"
    );
    // A courtyard's edges are the roof's too, numbered on after the outline's.
    let court = r#"roof {"boundary": [[20000, 0], [30000, 0], [30000, 8000], [20000, 8000]], "courtyards": [[[23000, 3000], [27000, 3000], [27000, 5000], [23000, 5000]]]}"#;
    let mut h = app(&format!("{BOX}\n{court}"));
    click(&mut h, P2(20000.0, 4000.0));
    let roof = ids(&h, "roof")[0];
    press(&mut h, "No Slope");
    click(&mut h, P2(25000.0, 3000.0));
    assert_eq!(field(&h, roof, "gables"), json!([4]));
}

#[test]
fn the_materials_window_edits_the_projects_library() {
    use bimcraft_core::model::Pattern;
    let mut h = app(BOX);
    press(&mut h, "Manage");
    press(&mut h, "Materials");
    // A new one, picked: its cut pattern, then its name.
    press(&mut h, "New");
    press(&mut h, "Custom");
    assert!(library(&h).materials.contains_key("Material 1"));
    h.get_by_role_and_label(Role::ComboBox, "Cut Foreground Pattern").click();
    h.run();
    press(&mut h, "Diagonal");
    assert_eq!(library(&h).materials["Material 1"].cut, Pattern::Diagonal);
    // How see-through it is, on its slider (a click on the slider's track, then its arrow keys).
    assert_eq!(library(&h).materials["Material 1"].transparency, 0);
    h.get_by_role_and_label(Role::Slider, "Transparency").focus();
    h.run();
    key(&mut h, Key::ArrowRight);
    key(&mut h, Key::ArrowRight);
    assert_eq!(library(&h).materials["Material 1"].transparency, 2);
    type_into(&mut h, "Name", "Oak");
    key(&mut h, Key::Enter);
    let m = &library(&h).materials;
    assert!(m.contains_key("Oak") && !m.contains_key("Material 1"), "{:?}", m.keys().collect::<Vec<_>>());
    press(&mut h, "Delete");
    assert!(!library(&h).materials.contains_key("Oak"));
    press(&mut h, "Cancel");
    assert!(h.query_by_label("Cut Foreground Pattern").is_none());
}

#[test]
fn a_floor_types_layers_go_from_its_top_down() {
    use egui_kittest::kittest::{By, NodeT};
    let mut h = app(BOX);
    tool(&mut h, "Floor");
    press(&mut h, "Walls' Outline");
    press(&mut h, "DRAW");
    press(&mut h, "Finish Edit Mode");
    press(&mut h, "Edit Type");
    // A layer on top of its structure: tiles, 10 mm.
    press(&mut h, "Insert Layer");
    let first = |h: &Harness<BimApp>, role: Role, label: &'static str| {
        h.query_all(By::new().role(role).label(label)).next().map(|n| n.accesskit_node().id()).unwrap()
    };
    let pick = first(&h, Role::ComboBox, "Material");
    h.get_by(|n| n.id() == pick).click();
    h.run();
    press(&mut h, "Ceramic tile");
    let thick = first(&h, Role::TextInput, "Thickness");
    h.get_by(|n| n.id() == thick).focus();
    h.run();
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    h.get_by(|n| n.id() == thick).type_text("10");
    h.run();
    assert!(h.get_all_by_label("Top Side").count() > 0 && h.query_by_label("In").is_none(), "a floor's layers run from its top");
    // A floor's layer may be variable, to take up a shaped top's falls: one at most, so ticking another unticks it.
    let boxes = |h: &Harness<BimApp>| {
        h.query_all(By::new().role(Role::CheckBox).label("Variable")).map(|n| n.accesskit_node().id()).collect::<Vec<_>>()
    };
    let (top, under) = (boxes(&h)[0], boxes(&h)[1]);
    h.get_by(|n| n.id() == under).click();
    h.run();
    h.get_by(|n| n.id() == top).click();
    h.run();
    press(&mut h, "OK");
    let t = &h.state().session.model.types.floor["Generic - 200mm"];
    assert_eq!((t.thickness, t.layers.len()), (210.0, 2));
    assert_eq!((t.layers[0].material.as_str(), t.layers[0].thickness), ("Ceramic tile", 10.0));
    assert_eq!((t.layers[0].variable, t.layers[1].variable), (true, false));
}

#[test]
fn a_multi_category_schedule_is_made_from_the_new_schedule_dialog_and_lists_walls_and_doors() {
    let mut h = app_at(&format!("{BOX}\ndoor {{\"at\": [2000, 0]}}"), 0.05);
    press(&mut h, "View");
    press(&mut h, "Schedules");
    press(&mut h, "Schedule/Quantities…");
    pick(&mut h, Role::Button, "Multi-Category");
    let named = {
        use egui_kittest::kittest::NodeT;
        h.get_by_role_and_label(Role::TextInput, "Name:").accesskit_node().value()
    };
    assert_eq!(named.as_deref(), Some("Multi-Category Schedule"));
    press(&mut h, "OK");
    let sc = ids(&h, "schedule")[0];
    assert_eq!(h.state().sheet, Sheet::Table(sc));
    let Some(Element::Schedule(s)) = h.state().session.model.elements.get(sc).cloned() else { panic!("no schedule {sc}") };
    assert_eq!(s.of, bimcraft_core::schedule::MULTI);
    let t = bimcraft_core::schedule::table(&h.state().session.model, &s).unwrap();
    let cats: Vec<&str> = t.rows.iter().filter_map(|r| r[0].as_str()).collect();
    assert!(cats.contains(&"wall") && cats.contains(&"door"), "{cats:?}");
}

#[test]
fn the_new_schedule_dialog_lists_categories_alphabetically() {
    let mut expected: Vec<String> = bimcraft_core::schedule::categories().iter().map(|c| crate::lang::category(c, true)).collect();
    expected.sort_by_key(|name| name.to_lowercase());
    expected.insert(0, crate::lang::category(bimcraft_core::schedule::MULTI, true));

    let actual: Vec<String> = std::iter::once(bimcraft_core::schedule::MULTI)
        .chain(crate::properties::new_schedule_categories())
        .map(|c| crate::lang::category(c, true))
        .collect();
    assert_eq!(actual, expected);
    assert_eq!(actual.first().map(String::as_str), Some("Multi-Category"), "Multi-Category stays first");
    assert_eq!(actual.get(1).map(String::as_str), Some("Areas"), "the first category after it");

    // The dialog draws its first rows in the same order.
    let mut h = app(BOX);
    press(&mut h, "View");
    press(&mut h, "Schedules");
    press(&mut h, "Schedule/Quantities…");
    let top = |label: &str| h.get_by_role_and_label(Role::Button, label).rect().top();
    let (multi, areas, beams, trays) = (top("Multi-Category"), top("Areas"), top("Beams"), top("Cable Trays"));
    assert!(multi < areas && areas < beams && beams < trays, "{multi} {areas} {beams} {trays}");
}

#[test]
fn the_new_schedule_dialog_sorts_categories_as_the_interface_names_them() {
    use crate::lang::Lang;
    for language in [Lang::Portuguese, Lang::Spanish, Lang::Polish, Lang::Vietnamese, Lang::Ukrainian] {
        let mut h = app(BOX);
        h.state_mut().lang = language;
        h.run();
        let rows: Vec<String> = std::iter::once(bimcraft_core::schedule::MULTI)
            .chain(crate::properties::new_schedule_categories())
            .map(|c| crate::lang::category(c, true))
            .collect();
        assert_eq!(rows.len(), bimcraft_core::schedule::categories().len() + 1, "{language:?}");
        assert_eq!(rows[0], crate::lang::category(bimcraft_core::schedule::MULTI, true), "{language:?}");
        assert!(
            rows[1..].windows(2).all(|w| crate::lang::sort_key(&w[0]) <= crate::lang::sort_key(&w[1])),
            "{language:?} is not alphabetical: {rows:?}"
        );

        // The dialog's first category after Multi-Category is the one that order names.
        press(&mut h, crate::lang::t("View"));
        press(&mut h, crate::lang::t("Schedules"));
        press(&mut h, crate::lang::t("Schedule/Quantities…"));
        assert!(h.get_all_by_role_and_label(Role::Button, &rows[1]).next().is_some(), "{language:?} {}", rows[1]);
    }
}

/// A label whose words each start with a capital and whose other letters are lower case. Words are
/// split at spaces and hyphens; the category labels have no lowercase particles of their own.
fn is_title_case(name: &str) -> bool {
    let words: Vec<&str> = name.split([' ', '-']).filter(|w| !w.is_empty()).collect();
    !words.is_empty()
        && words.iter().all(|word| {
            let mut chars = word.chars();
            chars.next().is_some_and(char::is_uppercase) && chars.all(|c| !c.is_alphabetic() || c.is_lowercase())
        })
}

#[test]
fn every_schedule_category_name_is_title_case() {
    use crate::lang::{Lang, category, set};
    set(Lang::English);
    for key in std::iter::once(bimcraft_core::schedule::MULTI).chain(bimcraft_core::schedule::categories()) {
        for several in [false, true] {
            let name = category(key, several);
            assert!(is_title_case(&name), "{key} (several: {several}): {name:?}");
        }
    }
}

#[test]
fn every_schedule_category_starts_with_a_capital_in_every_interface_language() {
    use crate::lang::{Lang, category, set};
    for language in Lang::ALL {
        if language.is_chinese() {
            continue; // Hanzi has no case.
        }
        set(language);
        for key in std::iter::once(bimcraft_core::schedule::MULTI).chain(bimcraft_core::schedule::categories()) {
            for several in [false, true] {
                let name = category(key, several);
                assert!(name.chars().next().is_some_and(char::is_uppercase), "{language:?} {key}: {name:?} starts in lower case");
            }
        }
    }
    set(Lang::English);
}

#[test]
fn the_core_category_list_keeps_the_models_order_and_keys() {
    let categories = bimcraft_core::schedule::categories();
    assert_eq!(
        categories.len(),
        65,
        "with Views, Creepers, Material Takeoff, Generic Annotations, Downspouts, Fascias, Gutters, Soffits, Wall Sweeps, Keynotes, Areas, Revisions, Revision Clouds and the four carriers' fittings and irrigation's pipes, sprinklers, valves and zones, stairs by storey, hangers, trusses and Parts"
    );
    assert!(categories.contains(&"part"));
    assert!(categories.contains(&"wallsweep"));
    assert_eq!(categories.first().copied(), Some("area"));
    assert_eq!(&categories[..5], ["area", "propertyline", "room", "door", "window"]);
    assert!(categories.iter().all(|key| key.chars().all(|c| !c.is_uppercase())));
}

#[test]
fn the_first_category_of_the_sorted_list_still_names_its_schedule() {
    let mut h = app(BOX);
    press(&mut h, "View");
    press(&mut h, "Schedules");
    press(&mut h, "Schedule/Quantities…");
    pick(&mut h, Role::Button, "Beams");
    let named = {
        use egui_kittest::kittest::NodeT;
        h.get_by_role_and_label(Role::TextInput, "Name:").accesskit_node().value()
    };
    assert_eq!(named.as_deref(), Some("Beam Schedule"));
    press(&mut h, "OK");
    assert_eq!(ids(&h, "schedule").len(), 1);
}

/// A text table's row in the browser opens the view the table is on: Delete on the row takes the table, never the view.
#[test]
fn delete_on_a_text_tables_browser_row_takes_the_table_not_its_view() {
    let mut h = app(r#"sheet {"name":"Notes"}"#);
    let sheet = ids(&h, "sheet")[0];
    let table = json!({"sheet": sheet, "at": [100, 100], "title": "Doors", "columns": [{"heading": "Mark"}], "rows": [["D1"]]});
    h.state_mut().run("table", table);
    h.run();
    assert_eq!(ids(&h, "table").len(), 1);
    h.get_by_label("TextTable: Doors").scroll_to_me();
    h.run();
    let at = h.get_by_label("TextTable: Doors").rect().center();
    right_click_at(&mut h, at);
    press(&mut h, "Delete");
    assert!(ids(&h, "table").is_empty(), "the table is gone");
    assert_eq!(ids(&h, "sheet"), [sheet], "the sheet it was on stays");
}

#[test]
fn a_material_takeoff_is_made_from_the_schedules_list_and_opened() {
    let mut h = app(SAMPLE);
    let before = ids(&h, "schedule").len();
    press(&mut h, "View");
    press(&mut h, "Schedules");
    press(&mut h, "Material Takeoff…");
    press(&mut h, "OK");
    let after = ids(&h, "schedule");
    assert_eq!(after.len(), before + 1, "the dialog made one view");
    let sc = *after.iter().max().unwrap();
    let Some(Element::Schedule(s)) = h.state().session.model.elements.get(sc) else { panic!("no schedule {sc}") };
    assert!(s.takeoff.is_some(), "it is a material takeoff, not an element schedule");
    assert_eq!(h.state().sheet, Sheet::Table(sc), "its table is open");
}

#[test]
fn a_schedule_of_the_projects_own_is_deleted_from_the_browser_and_its_tab_closes() {
    let mut h = app(&format!("{SAMPLE}\nschedule {{\"name\": \"Extras\", \"category\": \"multicategory\"}}"));
    let sc = find(&h, |e| matches!(e, Element::Schedule(s) if s.name == "Extras"));
    let before = ids(&h, "schedule").len();
    h.get_by_label("Extras").scroll_to_me();
    h.run();
    browse(&mut h, "Extras");
    assert_eq!(h.state().sheet, Sheet::Table(sc));
    // Its entry in the browser, below its tab's: a widget's right click, pressed in one frame and let go in the next.
    let pos = h.get_all_by_label("Extras").map(|n| n.rect()).max_by(|a, b| a.top().total_cmp(&b.top())).unwrap().center();
    h.hover_at(pos);
    h.run();
    for pressed in [true, false] {
        h.event(Event::PointerButton { pos, button: PointerButton::Secondary, pressed, modifiers: Modifiers::NONE });
        h.run();
    }
    choose_item(&mut h, "Delete");
    assert_eq!(ids(&h, "schedule").len(), before - 1, "deleted");
    assert!(!h.state().session.model.elements.contains_key(sc), "it is the one deleted");
    assert_ne!(h.state().sheet, Sheet::Table(sc), "its tab is closed");
    // The seven every project has have no Delete.
    h.get_by_label("Room Schedule").scroll_to_me();
    h.run();
    let pos = h.get_by_label("Room Schedule").rect().center();
    h.hover_at(pos);
    h.run();
    for pressed in [true, false] {
        h.event(Event::PointerButton { pos, button: PointerButton::Secondary, pressed, modifiers: Modifiers::NONE });
        h.run();
    }
    assert!(h.query_by_label("Delete").is_none(), "no Delete on a standard schedule");
}

#[test]
fn a_mark_and_comments_are_typed_in_properties_before_anything_has_one() {
    let mut h = app("wall {\"points\": [[0, 0], [4000, 0]]}");
    let wall = *h.state().session.model.elements.iter().find(|(_, e)| e.category() == "wall").unwrap().0;
    assert!(h.state().session.model.parameters.is_empty());
    h.state_mut().selection = vec![wall];
    h.run();
    type_role(&mut h, Role::TextInput, "Comments", "check on site");
    type_role(&mut h, Role::TextInput, "Mark", "W-1");
    let params = h.state().session.model.elements.get(wall).and_then(|e| e.params()).cloned().unwrap();
    assert_eq!((params["Comments"].as_str(), params["Mark"].as_str()), (Some("check on site"), Some("W-1")));
}

#[test]
fn a_new_schedule_takes_its_fields_filter_and_sorting_from_schedule_properties() {
    use bimcraft_core::schedule::{Filter, Op, Sort};
    let rooms = r#"wall {"points": [[5000,0],[5000,6000]], "type": "Interior - 100mm"}
room {"point": [6500, 3000], "name": "Kitchen"}
room {"point": [2000, 3000], "name": "Living"}"#;
    let mut h = app_at(&format!("{BOX}\n{rooms}"), 0.05);
    press(&mut h, "View");
    press(&mut h, "Schedules");
    press(&mut h, "Schedule/Quantities…");
    pick(&mut h, Role::Button, "Rooms");
    // Named after its category, as no view is yet.
    let named = {
        use egui_kittest::kittest::NodeT;
        h.get_by_role_and_label(Role::TextInput, "Name:").accesskit_node().value()
    };
    assert_eq!(named.as_deref(), Some("Room Schedule 2"));
    type_into(&mut h, "Name:", "Room Areas");
    press(&mut h, "OK");
    let sc = ids(&h, "schedule")[0];
    assert_eq!(h.state().sheet, Sheet::Table(sc));
    let schedule = |h: &Harness<BimApp>| match h.state().session.model.elements.get(sc) {
        Some(Element::Schedule(s)) => s.clone(),
        _ => panic!("schedule {sc} is gone"),
    };
    // Its fields: its perimeter taken away, its area totalled, and a cost worked out from it.
    pick(&mut h, Role::Button, "Perimeter");
    press(&mut h, "Remove");
    pick(&mut h, Role::Button, "Area");
    h.get_by_role_and_label(Role::ComboBox, "Calculation").click_accesskit();
    h.run();
    h.get_all_by_label("Calculate totals").last().expect("the item").click();
    h.run();
    press(&mut h, "Calculated Value…");
    type_role(&mut h, Role::TextInput, "Name", "Cost");
    type_role(&mut h, Role::TextInput, "Formula", "Area * 120");
    assert!(h.query_by_label("Numbers without a unit are in mm, m² and m³").is_some());
    press(&mut h, "OK");
    let s = schedule(&h);
    assert_eq!(s.fields[4].units, Some(bimcraft_core::schedule::reckon::FormulaUnits::of(&h.state().session.model)));
    let names: Vec<&str> = s.fields.iter().map(|f| f.name.as_str()).collect();
    assert_eq!(names, ["Number", "Name", "Level", "Area", "Cost"]);
    assert!(s.fields[3].total && s.fields[4].formula.as_deref() == Some("Area * 120"));
    // Its filter: the rooms over 20 m².
    pick(&mut h, Role::Button, "Filter");
    press(&mut h, "Add Filter");
    pick(&mut h, Role::ComboBox, "Filter by:");
    pick(&mut h, Role::Button, "Area");
    pick(&mut h, Role::ComboBox, "Comparison");
    press(&mut h, "is greater than");
    type_role(&mut h, Role::TextInput, "Filter by:", "20");
    assert_eq!(schedule(&h).filters, [Filter { field: "Area".into(), op: Op::Greater, value: json!(20.0), ..Default::default() }]);
    // Only what plans show: those on its sheet, or some by name, and never both.
    let level = h.state().session.model.elements.iter().find(|(_, e)| e.category() == "level").map(|(id, _)| *id).unwrap();
    pick(&mut h, Role::RadioButton, "What the plans on its sheet show");
    assert!(schedule(&h).visible_in.is_some_and(|v| v.is_sheet()));
    assert!(h.query_by_label("On a sheet, this lists only what that sheet's plans show.").is_some());
    pick(&mut h, Role::RadioButton, "What these plans show:");
    assert_eq!(schedule(&h).visible_in, None, "one choice of three");
    pick(&mut h, Role::ComboBox, "What these plans show:");
    let plan = format!("Floor Plan: {}", h.state().session.model.view_name(level).unwrap());
    pick(&mut h, Role::CheckBox, &plan);
    let guid = h.state().session.model.guid(level);
    assert_eq!(schedule(&h).visible_in, Some(bimcraft_core::schedule::VisibleIn::Views(vec![guid])));
    // A click on the tab closes the list.
    pick(&mut h, Role::Button, "Filter");
    pick(&mut h, Role::RadioButton, "All plans");
    assert_eq!(schedule(&h).visible_in, None);
    // Sorted by its area, largest first, and a row for each.
    pick(&mut h, Role::Button, "Sorting/Grouping");
    press(&mut h, "Add Sort");
    pick(&mut h, Role::ComboBox, "Sort by:");
    pick(&mut h, Role::Button, "Area");
    pick(&mut h, Role::ComboBox, "Order");
    press(&mut h, "Descending");
    pick(&mut h, Role::CheckBox, "Itemize every instance");
    // It adds up what it shows until told not to.
    assert_eq!(schedule(&h).calculate, bimcraft_core::schedule::Calculate::Shown);
    pick(&mut h, Role::CheckBox, "Calculate with the numbers shown");
    assert_eq!(schedule(&h).calculate, bimcraft_core::schedule::Calculate::Exact);
    pick(&mut h, Role::CheckBox, "Calculate with the numbers shown");
    let s = schedule(&h);
    assert_eq!((s.sort, s.grouped), (vec![Sort { field: "Area".into(), descending: true, ..Sort::default() }], true));
    press(&mut h, "Close");
    // The view: the room its filter keeps, its cost, and the totals.
    assert!(h.query_by_label("Living").is_some() && h.query_by_label("Kitchen").is_none());
    assert!(h.query_by_label("3600").is_some(), "Living's cost: 30 m² at 120");
    assert!(h.query_by_label("Total").is_some());
    // On a sheet, Place View offers it; a double click on it there opens it.
    press(&mut h, "View");
    press(&mut h, "Sheet");
    // New Sheet: the title block picked, the project's first.
    press(&mut h, "OK");
    press(&mut h, "View");
    press_in_panel(&mut h, "Sheet Composition", "Place View");
    press(&mut h, "Schedule: Room Areas");
    let vp = ids(&h, "viewport")[0];
    let at = field(&h, vp, "at");
    double_click(&mut h, P2(at[0].as_f64().unwrap(), at[1].as_f64().unwrap()));
    assert_eq!(h.state().sheet, Sheet::Table(sc));
    // Its own name in the browser, under the schedules every project has.
    browse(&mut h, "Room Schedule");
    assert_eq!(h.state().sheet, Sheet::Schedule("room"));
    browse_entry(&mut h, "Room Areas");
    assert_eq!(h.state().sheet, Sheet::Table(sc));
}

#[test]
fn a_length_field_reads_as_tags_letter_sizes_from_its_formatting() {
    let mut h = app(&format!("{BOX}\nunits {{\"length\": \"ft-in\"}}\ndoor {{\"at\": [2000, 0], \"type\": \"Single 900 x 2100\"}}"));
    let make = json!({"category": "door", "name": "Sizes", "fields": ["Mark", "Width", "Head Height"]});
    assert!(h.state_mut().run("schedule", make).is_some());
    let sc = ids(&h, "schedule")[0];
    h.state_mut().open_sheet(Sheet::Table(sc));
    h.run();
    press(&mut h, "Edit Fields");
    // A mark has no size to write so.
    pick(&mut h, Role::Button, "Mark");
    assert!(h.query_by_label("Feet and small inches").is_none());
    pick(&mut h, Role::Button, "Head Height");
    // Low in the window, they lie below its fold: pressed as a screen reader does.
    press_accesskit(&mut h, "Field formatting…");
    h.get_by_role_and_label(Role::CheckBox, "Feet and small inches").click_accesskit();
    h.run();
    let Some(Element::Schedule(s)) = h.state().session.model.elements.get(sc) else { panic!("schedule {sc} is gone") };
    assert_eq!(s.fields[2].format.as_ref().and_then(|f| f.feet_inches), Some(true));
    press(&mut h, "Close");
    // 2100 mm, to 1/64": 6'-10 43/64".
    assert!(h.query_by_label("6¹⁰⁻⁴³⁄⁶⁴").is_some());
}

#[test]
fn changing_a_schedule_every_project_has_makes_it_the_projects() {
    let mut h = app(&format!("{BOX}\ndoor {{\"at\": [2000, 0]}}\ndoor {{\"at\": [6000, 0], \"type\": \"Single 800 x 2100\"}}"));
    browse(&mut h, "Door Schedule");
    assert!(ids(&h, "schedule").is_empty(), "opened, it's still every project's");
    // Low in Properties, it may lie below the palette's fold: pressed as a screen reader does.
    h.get_by_label("Edit Sorting/Grouping").click_accesskit();
    h.run();
    press(&mut h, "Add Sort");
    pick(&mut h, Role::CheckBox, "Itemize every instance");
    press(&mut h, "Close");
    let sc = ids(&h, "schedule");
    assert_eq!(sc.len(), 1);
    assert_eq!(h.state().sheet, Sheet::Schedule("door"), "the same view, the project's now");
    match h.state().session.model.elements.get(sc[0]) {
        Some(Element::Schedule(s)) => assert!(s.grouped && s.sort.len() == 1 && s.name == "Door Schedule"),
        e => panic!("{e:?}"),
    }
    // Grouped by mark, every door its row still; by type, a row for each type.
    assert!(h.query_by_label("Single 800 x 2100").is_some() && h.query_by_label("Single 900 x 2100").is_some());
    // Renamed, it's a schedule of the project's like any other, and its tab stays on it.
    type_role(&mut h, Role::TextInput, "View Name", "Doors by Type");
    assert_eq!(h.state().sheet, Sheet::Table(sc[0]));
    assert!(h.query_by_label("Single 800 x 2100").is_some());
}

#[test]
fn a_new_schedule_named_as_another_view_stays_open_to_be_named_again() {
    let mut h = app(BOX);
    press(&mut h, "View");
    press(&mut h, "Schedules");
    press(&mut h, "Schedule/Quantities…");
    pick(&mut h, Role::Button, "Walls");
    type_into(&mut h, "Name:", "Level 1");
    press(&mut h, "OK");
    assert!(ids(&h, "schedule").is_empty());
    assert!(h.state().status.error, "it says why");
    type_into(&mut h, "Name:", "Wall Lengths");
    press(&mut h, "OK");
    assert_eq!(ids(&h, "schedule").len(), 1);
}

/// Move the cursor over the plan to a model point; what the tool's pick there would snap to.
fn hover(h: &mut Harness<BimApp>, p: P2) -> Option<bimcraft_core::snap::Found> {
    let at = h.state().screen(p);
    h.hover_at(at);
    h.run();
    h.state().canvas.found.get()
}

/// Marks a reference exactly as `Q` does, without the pointer's snap: a test can name a face or a grid the numbers know.
fn mark(h: &mut Harness<BimApp>, target: crate::guide_refs::PinTarget) {
    let level = h.state().plan_key().expect("a plan");
    let lines = {
        let m = &h.state().session.model;
        target.lines(m, level, m.guid(level))
    };
    h.state_mut().canvas.pins.borrow_mut().toggle(level, target, lines);
}

/// Degrees from `a` to `b`, counter-clockwise from east.
fn degrees(a: P2, b: P2) -> f64 {
    (b.1 - a.1).atan2(b.0 - a.0).to_degrees()
}

/// `Tab` over a wall steps its three lines and the pick follows; a digit still types the length. Off every wall, `Tab`
/// steps the length to the angle — and the reading brackets the field that takes the digits, so the move is seen.
#[test]
fn tab_over_a_wall_steps_its_faces_and_away_from_it_the_numbers() {
    use bimcraft_core::model::Face;
    let mut h = app(r#"wall {"points": [[0,0],[6000,0]]}"#);
    let (id, ext) = {
        let m = &h.state().session.model;
        let id = ids(&h, "wall")[0];
        (id, bimcraft_core::walls::faces(m, m.wall(id).expect("the wall")).0)
    };
    tool(&mut h, "Wall");
    click(&mut h, P2(0.0, 1000.0));
    assert_eq!(hover(&mut h, P2(2000.0, ext - 10.0)).and_then(|f| f.face), Some(Face::Left), "the wall is under the pointer");
    // Mid-chain `Tab` is the reading's, even over a wall: the first press arms the length, the second steps to the angle.
    key(&mut h, Key::Tab);
    assert_eq!((h.state().drawing.field, h.state().drawing.armed), (0, true), "the length is armed");
    assert_eq!(h.state().canvas.wall_face, None, "the wall kept its own line");
    key(&mut h, Key::Tab);
    assert_eq!(h.state().drawing.field, 1, "the angle takes the digits");
    assert_eq!(h.state().canvas.wall_face, None, "still the wall's own line");
    // `Shift+Tab` steps the wall's three lines from the one the pick has now.
    shift_key(&mut h, Key::Tab);
    assert!(h.state().canvas.wall_face.is_some_and(|(w, _)| w == id), "the wall's line, from the fields' key");
    // The face key never blocks typing: a number is still the length.
    h.event(Event::Text("350".into()));
    h.run();
    assert_eq!(h.state().typed_length, "350");
    // `Esc` takes the number first, leaving the point it was for.
    key(&mut h, Key::Escape);
    assert_eq!((h.state().typed_length.as_str(), h.state().drawing.field), ("", 0), "the number went and the field came back to Length");
    assert!(!h.state().drawing.armed, "and the reading is back to Idle");
    assert!(matches!(&h.state().tool, Tool::Wall(pts) if pts.len() == 1), "the point is still there");
    // Off every wall, Tab arms the length and steps to the angle, and the reading says which field it is.
    assert_eq!(hover(&mut h, P2(2000.0, 1000.0)).and_then(|f| f.face), None, "no wall under the pointer");
    key(&mut h, Key::Tab);
    key(&mut h, Key::Tab);
    assert_eq!(h.state().drawing.field, 1, "the angle takes the digits now");
    let chain = h.state().points().cloned().unwrap_or_default();
    let m = h.state().session.model.clone();
    let texts = h.state().shape_texts(&m, &chain, P2(2000.0, 2000.0));
    let text = texts.first().map(|(_, t)| t.as_str()).unwrap_or_default();
    assert!(text.contains("[") && text.contains("°"), "one field is bracketed, the angle being the other: {text}");
}

/// In the app the `Tab` never reaches the canvas: the input hook takes the key and leaves `tab_cycle` for the next
/// frame. This is that path.
#[test]
fn tab_taken_by_the_apps_input_hook_steps_the_fields_off_a_wall() {
    let mut h = app(r#"wall {"points": [[0,0],[6000,0]]}"#);
    tool(&mut h, "Wall");
    click(&mut h, P2(0.0, 1000.0));
    hover(&mut h, P2(2000.0, 1000.0));
    // What `raw_input_hook` does: the key is not in this frame's events, only the flag is.
    h.state_mut().tab_cycle = true;
    h.run();
    assert_eq!((h.state().drawing.field, h.state().drawing.armed), (0, true), "the length is armed first");
    h.state_mut().tab_cycle = true;
    h.run();
    assert_eq!(h.state().drawing.field, 1, "the angle takes the digits");
    h.state_mut().tab_cycle = true;
    h.run();
    assert_eq!(h.state().drawing.field, 0, "and the length takes them again");
}

/// The line's reading is one pill in every state: Idle reads plainly, `Tab` puts the selection fill on the field that
/// takes the digits, and typing replaces that field's number while the line itself is drawn at it. The preview drew a
/// reading of its own once, so `Tab` moved the field and nothing on screen said so.
#[test]
fn the_reading_a_line_paints_the_field_tab_is_on_in_the_accent() {
    let mut h = app(r#"wall {"points": [[0,0],[6000,0]]}"#);
    tool(&mut h, "Wall");
    click(&mut h, P2(0.0, 1000.0));
    hover(&mut h, P2(2000.0, 1000.0));
    let boxes = painted_boxes(&h, crate::style::canvas_pal().accent);
    let idle = painted_text(&h).into_iter().find(|t| t.contains("mm")).expect("the reading");
    assert!(!idle.contains('['), "Idle reads plainly, no box: {idle}");
    assert_eq!(boxes, 0, "no field is in hand");
    key(&mut h, Key::Tab);
    assert_eq!(painted_boxes(&h, crate::style::canvas_pal().accent), 1, "one field in the accent's selection fill");
    h.event(Event::Text("500".into()));
    h.run();
    assert!(painted_text(&h).iter().any(|t| t.trim() == "500"), "the typed number is the field's: {:?}", painted_text(&h));
    assert_eq!(painted_boxes(&h, crate::style::canvas_pal().accent), 1, "the pill did not fall back to bare text");
}

/// The numbers lock the geometry as they are typed: the line is drawn at them, the pointer only sets the angle (a length
/// typed) or the length along the ray (an angle typed), and a click places exactly what is shown.
#[test]
fn a_typed_length_draws_the_line_at_it_and_a_click_places_it() {
    let mut h = app("");
    tool(&mut h, "Wall");
    click(&mut h, P2(0.0, 1000.0));
    hover(&mut h, P2(3000.0, 1000.0));
    h.event(Event::Text("500".into()));
    h.run();
    let chain = h.state().points().cloned().unwrap_or_default();
    // The preview's end is the typed length along the pointer's direction, not the pointer's own reach.
    let end = h.state().typed_end(&chain, P2(3000.0, 1000.0));
    assert!(end.dist(P2(500.0, 1000.0)) < 0.01, "the length is the typed one: {end:?}");
    // Sweeping the pointer keeps the length and turns the line.
    let end = h.state().typed_end(&chain, P2(0.0, 4000.0));
    assert!(end.dist(P2(0.0, 1500.0)) < 0.01, "still 500, turned north: {end:?}");
    // A click places what the preview shows.
    click(&mut h, P2(0.0, 4000.0));
    assert!(h.state().typed_length.is_empty() && h.state().drawing.other.is_empty(), "the number is spent");
    let wall = ids(&h, "wall")[0];
    let m = &h.state().session.model;
    let length = bimcraft_core::walls::Axis::of(m.wall(wall).expect("the wall")).length();
    assert!((length - 500.0).abs() < 0.01, "the wall is 500 long: {length}");
}

/// `Tab` back to a locked field selects it, so the first digit replaces its number rather than appending to it.
#[test]
fn tab_back_to_a_locked_length_replaces_it_on_the_first_digit() {
    let mut h = app("");
    tool(&mut h, "Wall");
    click(&mut h, P2(0.0, 0.0));
    hover(&mut h, P2(3000.0, 0.0));
    h.event(Event::Text("500".into()));
    h.run();
    key(&mut h, Key::Tab);
    assert_eq!((h.state().drawing.field, h.state().drawing.other.as_str()), (1, "500"), "500 is locked, the angle is in hand");
    key(&mut h, Key::Tab);
    assert!(h.state().drawing.selected, "the locked length is selected");
    h.event(Event::Text("8".into()));
    h.run();
    assert_eq!(h.state().typed_length, "8", "the first digit replaced the 500");
}

/// `Ctrl+A` with a field in hand selects that field for overwrite, as a text field does: no shortcut starts, the other
/// locked field is untouched, the selection carries no caret, and Backspace or Delete empties the field alone.
#[test]
fn ctrl_a_selects_the_field_in_hand_for_overwrite() {
    let mut h = app("");
    tool(&mut h, "Wall");
    click(&mut h, P2(0.0, 0.0));
    hover(&mut h, P2(3000.0, 1000.0));
    h.event(Event::Text("500".into()));
    h.run();
    key(&mut h, Key::Tab);
    assert_eq!(
        (h.state().drawing.field, h.state().typed_length.as_str(), h.state().drawing.other.as_str()),
        (1, "", "500"),
        "the angle is in hand, the length locked"
    );
    h.key_combination_modifiers(Modifiers::COMMAND, &[Key::A]);
    h.run();
    assert!(h.state().drawing.selected, "the field in hand is selected");
    assert!(h.state().typed.is_empty(), "Ctrl+A neither starts nor joins a two-letter shortcut");
    let chain = h.state().points().cloned().unwrap_or_default();
    let reading = h.state().line_reading(&h.state().session.model, &chain, P2(3000.0, 1000.0)).expect("a reading");
    assert!(!reading.caret, "the whole field is selected, so no caret");
    // A digit replaces the field and leaves the locked length alone.
    h.event(Event::Text("30".into()));
    h.run();
    assert_eq!((h.state().typed_length.as_str(), h.state().drawing.other.as_str(), h.state().drawing.selected), ("30", "500", false));
    // Selected again, Backspace empties the angle only; Delete does the same.
    h.key_combination_modifiers(Modifiers::COMMAND, &[Key::A]);
    h.run();
    key(&mut h, Key::Backspace);
    assert_eq!(
        (h.state().typed_length.as_str(), h.state().drawing.other.as_str(), h.state().drawing.selected),
        ("", "500", false),
        "the angle went, the length is still locked"
    );
    h.event(Event::Text("45".into()));
    h.run();
    h.key_combination_modifiers(Modifiers::COMMAND, &[Key::A]);
    h.run();
    key(&mut h, Key::Delete);
    assert_eq!((h.state().typed_length.as_str(), h.state().drawing.selected), ("", false));
}

/// A typed angle locks the ray and the pointer slides the length along it, so the line is drawn at both before Enter.
#[test]
fn a_typed_angle_locks_the_direction_and_the_pointer_slides_the_length() {
    let mut h = app("");
    tool(&mut h, "Wall");
    click(&mut h, P2(0.0, 0.0));
    hover(&mut h, P2(2000.0, 2000.0));
    key(&mut h, Key::Tab);
    key(&mut h, Key::Tab);
    h.event(Event::Text("90".into()));
    h.run();
    let chain = h.state().points().cloned().unwrap_or_default();
    let end = h.state().typed_end(&chain, P2(2000.0, 2000.0));
    assert!(end.dist(P2(0.0, 2000.0)) < 0.01, "north, as far as the pointer reaches along the ray: {end:?}");
    // The pointer has not moved since the number was typed, so the typed ray stands, a pointer behind included.
    let end = h.state().typed_end(&chain, P2(0.0, -2000.0));
    assert!(end.dist(P2(0.0, 2000.0)) < 0.01, "north 2000 while the pointer has not been swept: {end:?}");
    // Swept behind the base, the angle mirrors: 90 up is 90 down, and the length still slides along the ray.
    hover(&mut h, P2(0.0, -2000.0));
    let end = h.state().typed_end(&chain, P2(0.0, -2000.0));
    assert!(end.dist(P2(0.0, -2000.0)) < 0.01, "the mirror: south, as far as the pointer reaches: {end:?}");
    // With nothing typed the pointer is the point, exactly: the lock never feeds back into the snap.
    h.state_mut().clear_typed();
    let p = P2(1234.0, 567.0);
    assert_eq!(h.state().typed_end(&chain, p), p);
    // A bearing west of east is negative: the angle field takes the sign.
    key(&mut h, Key::Tab);
    key(&mut h, Key::Tab);
    h.event(Event::Text("-45".into()));
    h.run();
    assert_eq!(h.state().typed_length, "-45", "the angle takes its sign");
}

/// A typed angle offers its four symmetric directions — 60 is also -60, 120 and -120 — and the pointer chooses by
/// sweeping: the number itself is the direction until the pointer moves off the spot it was typed at, so `120` Enter is
/// 120, and an explicit minus is the bearing (-30, not 30).
#[test]
fn a_locked_angle_mirrors_to_the_quadrant_the_pointer_is_swept_into() {
    let mut h = app("");
    tool(&mut h, "Wall");
    click(&mut h, P2(0.0, 0.0));
    hover(&mut h, P2(2000.0, 1000.0));
    key(&mut h, Key::Tab);
    key(&mut h, Key::Tab);
    h.event(Event::Text("60".into()));
    h.run();
    let chain = h.state().points().cloned().unwrap_or_default();
    let bearing = |end: P2| end.1.atan2(end.0).to_degrees();
    // The mouse stopped at 26.6 degrees: the typed 60 stands, unmirrored, until it is swept.
    let end = h.state().typed_end(&chain, P2(2000.0, 1000.0));
    assert!((bearing(end) - 60.0).abs() < 0.01, "typed 60, not the mirror nearest where the mouse stopped: {end:?}");
    // Swept into each quadrant, the ray is the symmetric one nearest the pointer, and the length slides along it.
    for (at, want) in
        [(P2(1000.0, 2000.0), 60.0), (P2(1000.0, -2000.0), -60.0), (P2(-1000.0, 2000.0), 120.0), (P2(-1000.0, -2000.0), -120.0)]
    {
        hover(&mut h, at);
        let end = h.state().typed_end(&chain, at);
        assert!((bearing(end) - want).abs() < 0.01, "swept to {at:?}: {end:?} points {} not {want}", bearing(end));
    }
    // A pointer at a tie keeps the typed angle: 0 swept north has 0 and 180 equally near, so 500 and 0 make 500 east.
    h.state_mut().clear_typed();
    h.event(Event::Text("500".into()));
    h.run();
    key(&mut h, Key::Tab);
    h.event(Event::Text("0".into()));
    h.run();
    hover(&mut h, P2(0.0, 2000.0));
    let end = h.state().typed_end(&chain, P2(0.0, 2000.0));
    assert!(end.dist(P2(500.0, 0.0)) < 0.01, "a tie keeps the typed 0: {end:?}");
    // An explicit minus is the direction while it is unswept, though the mouse is north of the base.
    h.state_mut().clear_typed();
    key(&mut h, Key::Tab);
    key(&mut h, Key::Tab);
    h.event(Event::Text("-30".into()));
    h.run();
    let end = h.state().typed_end(&chain, P2(0.0, 2000.0));
    assert!((bearing(end) + 30.0).abs() < 0.01, "-30 is south of east: {end:?} points {}", bearing(end));
    // Typing the same angle again starts as typed: a sweep from before the field was cleared does not carry over.
    h.state_mut().clear_typed();
    key(&mut h, Key::Tab);
    key(&mut h, Key::Tab);
    h.event(Event::Text("60".into()));
    h.run();
    hover(&mut h, P2(0.0, -2000.0));
    h.state_mut().clear_typed();
    key(&mut h, Key::Tab);
    key(&mut h, Key::Tab);
    h.event(Event::Text("60".into()));
    h.run();
    let end = h.state().typed_end(&chain, P2(1000.0, -2000.0));
    assert!((bearing(end) - 60.0).abs() < 0.01, "a fresh 60 is 60, not the mirror from the sweep before: {end:?}");
}

/// Move and Copy share the reading pill: the base point is the chain, so their distance and angle are read and typed as a
/// line's, and the ruler runs from the base to where the copy goes.
#[test]
fn a_move_reads_and_types_its_distance_in_the_same_pill() {
    let mut h = app(BOX);
    h.state_mut().tool = Tool::Move(Some(P2(0.0, 0.0)));
    hover(&mut h, P2(3000.0, 4000.0));
    let texts = painted_text(&h);
    assert!(texts.iter().any(|t| t.contains("mm")), "the length: {texts:?}");
    assert!(texts.iter().any(|t| t.contains('°')), "the angle: {texts:?}");
    key(&mut h, Key::Tab);
    assert_eq!(painted_boxes(&h, crate::style::canvas_pal().accent), 1, "the field in hand");
    h.event(Event::Text("1000".into()));
    h.run();
    let texts = painted_text(&h);
    assert!(texts.iter().any(|t| t.trim() == "1000"), "the typed distance: {texts:?}");
}

/// A shape's own numbers lock its geometry too: a rectangle is previewed at its typed width, not the pointer's.
#[test]
fn a_rectangle_previews_its_typed_width_before_enter() {
    let mut h = app("");
    tool(&mut h, "Wall");
    press(&mut h, "Rectangle");
    click(&mut h, P2(0.0, 0.0));
    hover(&mut h, P2(3000.0, 2000.0));
    h.event(Event::Text("1000".into()));
    h.run();
    let chain = h.state().points().cloned().unwrap_or_default();
    let end = h.state().typed_end(&chain, P2(3000.0, 2000.0));
    assert!((end.0 - 1000.0).abs() < 0.01 && (end.1 - 2000.0).abs() < 0.01, "the width is the typed one: {end:?}");
}

/// Before Point 1 there is no number to type, so `Tab` has the faces to itself.
#[test]
fn tab_cycles_a_walls_faces_before_the_first_point() {
    let mut h = app(r#"wall {"points": [[0,0],[6000,0]]}"#);
    let id = ids(&h, "wall")[0];
    tool(&mut h, "Wall");
    hover(&mut h, P2(2000.0, 0.0));
    key(&mut h, Key::Tab);
    assert!(h.state().canvas.wall_face.is_some_and(|(w, _)| w == id), "Tab chose a face before Point 1");
}

/// `Esc` drops a typed number and the field back to Length before it drops the point it was for.
#[test]
fn esc_drops_a_typed_number_before_the_chain() {
    let mut h = app("");
    tool(&mut h, "Wall");
    click(&mut h, P2(0.0, 0.0));
    h.event(Event::Text("900".into()));
    h.run();
    key(&mut h, Key::Tab);
    assert_eq!(
        (h.state().typed_length.as_str(), h.state().drawing.other.as_str(), h.state().drawing.field),
        ("", "900", 1),
        "the number is the angle's"
    );
    key(&mut h, Key::Escape);
    assert_eq!(
        (h.state().typed_length.as_str(), h.state().drawing.other.as_str(), h.state().drawing.field),
        ("", "", 0),
        "the number went and the field came back to Length"
    );
    assert!(matches!(&h.state().tool, Tool::Wall(pts) if pts.len() == 1), "the point is still there: {:?}", h.state().tool);
    key(&mut h, Key::Escape);
    assert!(matches!(&h.state().tool, Tool::Wall(pts) if pts.is_empty()), "the second Esc drops the chain");
    // A field armed with Tab and no digits in it is still a field in hand: one Esc returns the reading to Idle, the next
    // drops the chain, so a stale lock never lingers while a press meant for it throws away a point.
    tool(&mut h, "Wall");
    click(&mut h, P2(0.0, 0.0));
    hover(&mut h, P2(5000.0, 5000.0));
    key(&mut h, Key::Tab);
    assert_eq!((h.state().drawing.field, h.state().drawing.armed), (0, true), "the length is armed, and none is typed");
    key(&mut h, Key::Escape);
    assert!(!h.state().drawing.armed, "one Esc returns the reading to Idle");
    assert!(matches!(&h.state().tool, Tool::Wall(pts) if pts.len() == 1), "the point is still there: {:?}", h.state().tool);
    key(&mut h, Key::Escape);
    assert!(matches!(&h.state().tool, Tool::Wall(pts) if pts.is_empty()), "the next Esc drops the chain");
}

#[test]
fn the_measure_tool_lays_a_ruler_between_two_snapped_points_and_esc_takes_it_away() {
    let mut h = app(BOX);
    press(&mut h, "Annotate");
    press(&mut h, "Measure");
    assert_eq!(h.state().tool, Tool::Measure(None));
    click(&mut h, P2(0.0, 0.0));
    assert_eq!(h.state().tool, Tool::Measure(Some(P2(0.0, 0.0))));
    click(&mut h, P2(3000.0, 4000.0));
    assert_eq!(h.state().measured, Some((P2(0.0, 0.0), P2(3000.0, 4000.0))));
    assert_eq!(h.state().tool, Tool::Measure(None), "ready for another");
    key(&mut h, Key::Escape);
    assert_eq!((h.state().measured, h.state().tool.clone()), (None, Tool::Measure(None)));
    key(&mut h, Key::Escape);
    assert_eq!(h.state().tool, Tool::Modify);
    // ME is its shortcut, and a ruler left on show goes with the tool.
    shortcut(&mut h, "ME");
    assert_eq!(h.state().tool, Tool::Measure(None));
    click(&mut h, P2(0.0, 0.0));
    click(&mut h, P2(8000.0, 0.0));
    assert!(h.state().measured.is_some());
    tool(&mut h, "Wall");
    assert_eq!(h.state().measured, None);
}

#[test]
fn a_selected_walls_ends_are_grips_to_drag_and_ctrl_turns_it_about_the_other_end() {
    let mut h = app(BOX);
    click(&mut h, P2(2000.0, 0.0));
    drag(&mut h, P2(8000.0, 0.0), P2(8000.0, -1000.0));
    assert_eq!(walls(&h)[0], (P2(0.0, 0.0), P2(8000.0, -1000.0)));
    assert_eq!(walls(&h)[1].0, P2(8000.0, -1000.0), "the wall joined there followed");
    assert_eq!(h.state().selection, ids(&h, "wall")[..1], "still selected, to drag again");
    // Ctrl keeps its length: it turns about its start toward the cursor.
    let length = walls(&h)[0].0.dist(walls(&h)[0].1);
    h.event(Event::ModifiersChanged(Modifiers::COMMAND));
    h.run();
    drag(&mut h, P2(8000.0, -1000.0), P2(4000.0, 1500.0));
    h.event(Event::ModifiersChanged(Modifiers::NONE));
    h.run();
    let (a, b) = walls(&h)[0];
    assert_eq!(a, P2(0.0, 0.0));
    assert!((a.dist(b) - length).abs() < 1e-2, "{} {length}", a.dist(b));
    assert!((degrees(a, b) - degrees(P2(0.0, 0.0), P2(4000.0, 1500.0))).abs() < 1e-2, "{b:?}");
    // The start is a grip too, and the other end stays.
    drag(&mut h, P2(0.0, 0.0), P2(-500.0, 200.0));
    assert_eq!((walls(&h)[0].0, walls(&h)[0].1), (P2(-500.0, 200.0), b));
    // A drag that starts away from the ends moves the wall, as it did, not one end.
    let (a, b) = walls(&h)[0];
    drag(&mut h, (a + b) * 0.5, (a + b) * 0.5 + P2(0.0, 500.0));
    let (c, d) = walls(&h)[0];
    assert!(c.1 > a.1 + 400.0 && d.1 > b.1 + 400.0, "{a:?} {b:?} -> {c:?} {d:?}: both ends went up");
}

#[test]
fn a_selected_runs_ends_are_grips_that_drag_one_end_with_snaps_and_ctrl_keeps_the_length() {
    let mut h = app(r#"strip_footing {"points": [[0,0],[4000,0]]}"#);
    let footing = ids(&h, "stripfooting")[0];
    h.state_mut().selection = vec![footing];
    h.run();
    let ends = |h: &Harness<BimApp>| match h.state().session.model.elements.get(footing).map(|e| e.run().unwrap().clone()) {
        Some(r) => (r.start, r.end),
        None => panic!("the footing is there"),
    };
    assert_eq!(h.state().tool, Tool::Modify, "Modify is the tool that grips");
    // The end is a grip: dragged, only that end goes, with the snap of the point it lands on.
    drag(&mut h, P2(4000.0, 0.0), P2(5500.0, 1200.0));
    let (a, b) = ends(&h);
    assert_eq!(a, P2(0.0, 0.0), "the start stayed");
    assert_eq!(b, P2(5500.0, 1200.0), "the end went where it was dropped");
    assert_eq!(h.state().selection, vec![footing], "still selected, to drag again");
    // Ctrl keeps its length: it turns about its start toward the cursor.
    let length = a.dist(b);
    h.event(Event::ModifiersChanged(Modifiers::COMMAND));
    h.run();
    drag(&mut h, b, P2(2000.0, 4000.0));
    h.event(Event::ModifiersChanged(Modifiers::NONE));
    h.run();
    let (a, b) = ends(&h);
    assert_eq!(a, P2(0.0, 0.0));
    assert!((a.dist(b) - length).abs() < 1e-2, "{} {length}", a.dist(b));
    assert!((degrees(a, b) - degrees(P2(0.0, 0.0), P2(2000.0, 4000.0))).abs() < 1e-2, "{b:?}");
    // The start is a grip too, and the other end stays.
    drag(&mut h, P2(0.0, 0.0), P2(-500.0, 200.0));
    let (a, b) = ends(&h);
    assert_eq!((a, b), (P2(-500.0, 200.0), b));
    // Reframe, so the middle of the run is on screen to drag from.
    h.get_by_label("Zoom to Fit").click();
    h.run();
    // A drag that starts away from the ends moves the whole run, as it did.
    let mid = (a + b) * 0.5;
    drag(&mut h, mid, mid + P2(0.0, 500.0));
    let (c, d) = ends(&h);
    assert!(c.1 > a.1 + 400.0 && d.1 > b.1 + 400.0, "{a:?} {b:?} -> {c:?} {d:?}: both ends went up");
}

#[test]
fn a_selected_grids_ends_are_grips_that_each_drag_one_end_as_one_undo_step_in_both_profiles() {
    let script = r#"grid {"start": [0, -2000], "end": [0, 8000]}"#;
    for (name, mut h) in [("Rev", app(script)), ("BIMCraft", bimcraft(script))] {
        let grid = ids(&h, "grid")[0];
        let ends = |h: &Harness<BimApp>| match h.state().session.model.elements.get(grid) {
            Some(Element::Grid(g)) => (g.start, g.end),
            _ => panic!("the grid is there"),
        };
        // Picked on its line with Modify, a grid has a grip at each end.
        click(&mut h, P2(0.0, 3000.0));
        assert_eq!(h.state().selection, vec![grid], "{name}");
        assert_eq!(h.state().tool, Tool::Modify, "{name}: Modify is the tool that grips");
        let steps = h.state().session.history().len();
        // The end dragged south: the grid is shorter, and the start stayed.
        drag(&mut h, P2(0.0, 8000.0), P2(0.0, 6000.0));
        let (a, b) = ends(&h);
        assert_eq!(a, P2(0.0, -2000.0), "{name}: the start stayed");
        assert!(b.dist(P2(0.0, 6000.0)) < 1.0, "{name}: the end went where it was dropped: {b:?}");
        assert_eq!(h.state().session.history().len(), steps + 1, "{name}: one undo step");
        assert_eq!(h.state().selection, vec![grid], "{name}: still selected, to drag again");
        // The start is a grip too: dragged off to the side, the grid leans, and the end stays.
        drag(&mut h, P2(0.0, -2000.0), P2(-1500.0, -2000.0));
        let (c, d) = ends(&h);
        assert!(c.dist(P2(-1500.0, -2000.0)) < 1.0, "{name}: the start went where it was dropped: {c:?}");
        assert_eq!(d, b, "{name}: the end stayed");
        assert_eq!(h.state().session.history().len(), steps + 2, "{name}: one undo step each");
    }
}

#[test]
fn a_selected_walls_angle_is_typed_to_turn_it_about_either_end() {
    let mut h = app(BOX);
    click(&mut h, P2(2000.0, 0.0));
    h.get_by_label_contains("Turn the wall about its start").click();
    h.run();
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    h.event(Event::Text("10".into()));
    h.run();
    key(&mut h, Key::Enter);
    // The wall joined at its end stays joined: the corner slides up the wall it met.
    let want = 8000.0 * 10f64.to_radians().tan();
    let (a, b) = walls(&h)[0];
    assert_eq!(a, P2(0.0, 0.0));
    assert!(b.0 == 8000.0 && (b.1 - want).abs() < 1e-2, "{b:?}");
    assert!((degrees(a, b) - 10.0).abs() < 1e-3);
    assert_eq!(walls(&h)[1].0, b, "the wall joined at that end followed");
    // About its end: the end stays, the start swings, level again.
    h.get_by_label_contains("Turn the wall about its end").click();
    h.run();
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    h.event(Event::Text("0".into()));
    h.run();
    key(&mut h, Key::Enter);
    let (a2, b2) = walls(&h)[0];
    assert_eq!(b2, b);
    assert!(a2.0 == 0.0 && (a2.1 - want).abs() < 1e-2 && degrees(a2, b2).abs() < 1e-3, "{a2:?}");
    // Not an angle: it says so, and nothing moves.
    h.get_by_label_contains("Turn the wall about its start").click();
    h.run();
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    h.event(Event::Text("steep".into()));
    h.run();
    key(&mut h, Key::Enter);
    assert!(h.state().status.error && h.state().status.text.contains("steep"), "{:?}", h.state().status.text);
    assert_eq!(walls(&h)[0], (a2, b2));
}

#[test]
fn a_wall_with_nothing_joined_turns_about_an_end_at_its_own_length() {
    let mut h = app(r#"wall {"points": [[0,0],[8000,0]]}
wall {"points": [[0,6000],[1000,6000]]}"#);
    click(&mut h, P2(2000.0, 0.0));
    h.get_by_label_contains("Turn the wall about its start").click();
    h.run();
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    h.event(Event::Text("30".into()));
    h.run();
    key(&mut h, Key::Enter);
    let (a, b) = walls(&h)[0];
    assert_eq!(a, P2(0.0, 0.0));
    assert!((degrees(a, b) - 30.0).abs() < 1e-6 && (a.dist(b) - 8000.0).abs() < 1e-2, "{b:?}");
}

#[test]
fn a_snap_shortcut_overrides_the_snaps_for_the_next_pick_only() {
    use crate::Once;
    use bimcraft_core::snap::Kind;
    let mut h = app(BOX);
    tool(&mut h, "Wall");
    let kind = |h: &mut Harness<BimApp>, p: P2| hover(h, p).map(|f| f.kind);
    // SE: ends alone; a middle beside the cursor is passed by.
    shortcut(&mut h, "SE");
    assert!(h.query_by_label("Snap: Endpoint (next point)").is_some(), "the status bar says so");
    assert_eq!(kind(&mut h, P2(4030.0, 20.0)), Some(Kind::Free));
    assert_eq!(kind(&mut h, P2(8030.0, 20.0)), Some(Kind::Endpoint));
    shortcut(&mut h, "SM");
    assert_eq!(kind(&mut h, P2(8030.0, 20.0)), Some(Kind::Free));
    assert_eq!(kind(&mut h, P2(4030.0, 20.0)), Some(Kind::Midpoint));
    // Each letter takes its own snap; SO takes none, SS puts them all back.
    for (letters, once) in [
        ("SE", Once::Only(Kind::Endpoint)),
        ("SM", Once::Only(Kind::Midpoint)),
        ("SI", Once::Only(Kind::Intersection)),
        ("SC", Once::Only(Kind::Centre)),
        ("SP", Once::Only(Kind::Perpendicular)),
        ("SN", Once::Only(Kind::Nearest)),
        ("SO", Once::Off),
    ] {
        shortcut(&mut h, letters);
        assert_eq!(h.state().snap_once, Some(once), "{letters}");
    }
    assert!(h.query_by_label("Snaps off (next point)").is_some());
    assert_eq!(kind(&mut h, P2(4030.0, 20.0)), Some(Kind::Free));
    shortcut(&mut h, "SS");
    assert_eq!(h.state().snap_once, None);
    assert_eq!(kind(&mut h, P2(4030.0, 20.0)), Some(Kind::Midpoint));
    // One pick: the click goes where it was, unsnapped and not rounded to 10 mm (#915), and the snaps are back.
    shortcut(&mut h, "SO");
    click(&mut h, P2(4033.0, 21.0));
    match &h.state().tool {
        Tool::Wall(points) => {
            assert!(points.len() == 1 && points[0].dist(P2(4033.0, 21.0)) < 0.5, "{points:?}");
        }
        other => panic!("{other:?}"),
    }
    assert_eq!((h.state().snap_once, kind(&mut h, P2(8030.0, 20.0))), (None, Some(Kind::Endpoint)));
    // Esc takes it away first, leaving the chain; a second Esc drops that.
    shortcut(&mut h, "SO");
    key(&mut h, Key::Escape);
    assert_eq!(h.state().snap_once, None);
    assert!(matches!(&h.state().tool, Tool::Wall(points) if points.len() == 1), "the chain stays");
    key(&mut h, Key::Escape);
    assert_eq!(h.state().tool, Tool::Wall(Vec::new()));
    // Another tool takes it away too.
    shortcut(&mut h, "SE");
    tool(&mut h, "Door");
    assert_eq!(h.state().snap_once, None);
    // And so does opening another view.
    shortcut(&mut h, "SE");
    browse(&mut h, "{3D}");
    assert_eq!(h.state().snap_once, None);
}

#[test]
fn a_snap_override_is_used_up_by_a_typed_length_and_by_enter_too() {
    let mut h = app(BOX);
    tool(&mut h, "Wall");
    click(&mut h, P2(1000.0, 1000.0));
    hover(&mut h, P2(4000.0, 1000.0));
    shortcut(&mut h, "SO");
    h.event(Event::Text("3000".into()));
    h.run();
    key(&mut h, Key::Enter);
    assert_eq!(h.state().tool, Tool::Wall(vec![P2(1000.0, 1000.0), P2(4000.0, 1000.0)]), "3000 mm along");
    assert_eq!(h.state().snap_once, None, "the typed point was the one");
    shortcut(&mut h, "SE");
    key(&mut h, Key::Enter);
    assert_eq!(h.state().snap_once, None, "so was the Enter that ended the chain");
}

/// Types `text` into the local origin's table's field `label`, after what is there.
fn origin_field(h: &mut Harness<BimApp>, label: &str, text: &str) {
    h.get_by_role_and_label(Role::TextInput, label).focus();
    h.run();
    h.get_by_role_and_label(Role::TextInput, label).type_text(text);
    h.run();
}

#[test]
fn a_local_origin_places_the_next_wall_point_at_the_coordinates_typed_in_its_table() {
    let mut h = app(BOX);
    tool(&mut h, "Wall");
    // Snap From in the menu: the click picks the origin, the middle of the north wall, and places nothing.
    let at = h.state().screen(P2(4000.0, 1000.0));
    right_click_at(&mut h, at);
    choose_item(&mut h, "Snap From");
    click(&mut h, P2(4030.0, 5980.0));
    assert_eq!(h.state().tool, Tool::Wall(Vec::new()), "the origin is not a wall point");
    // The table opens with the origin, the keys in X; Z is out of the plan's plane.
    h.run();
    origin_field(&mut h, "X", "3");
    assert!(h.get_by_role_and_label(Role::TextInput, "Z").accesskit_node().is_disabled(), "Z waits for a view it lies in");
    h.get_by_role_and_label(Role::TextInput, "X").type_text("00");
    h.run();
    origin_field(&mut h, "Y", "-250");
    key(&mut h, Key::Enter);
    assert_eq!(h.state().tool, Tool::Wall(vec![P2(4300.0, 5750.0)]));
    assert!(h.query_by_label("X").is_none(), "the table closed with the point placed");
    // O over the north-east corner: the origin there, as Vertex BD's Q.
    hover(&mut h, P2(8030.0, 5980.0));
    key(&mut h, Key::O);
    assert_eq!(h.state().tool, Tool::Wall(vec![P2(4300.0, 5750.0)]), "O places nothing");
    h.run();
    origin_field(&mut h, "X", "-");
    h.get_by_role_and_label(Role::TextInput, "X").type_text("500");
    h.run();
    origin_field(&mut h, "Y", "-1000");
    key(&mut h, Key::Enter);
    assert!(walls(&h).contains(&(P2(4300.0, 5750.0), P2(7500.0, 5000.0))), "{:?}", walls(&h));
}

#[test]
fn snap_from_angle_leaves_only_length_and_previews_the_wall_outline() {
    let mut h = app(BOX);
    tool(&mut h, "Wall");
    let start = P2(2000.0, 2000.0);
    click(&mut h, start);
    hover(&mut h, start);
    key(&mut h, Key::O);
    origin_field(&mut h, "X", "500");
    origin_field(&mut h, "Angle", "90");
    for axis in ["X", "Y"] {
        assert!(h.get_by_role_and_label(Role::TextInput, axis).accesskit_node().is_disabled());
    }
    key(&mut h, Key::Enter);
    assert_eq!(h.state().tool, Tool::Wall(vec![start]), "an angle without a length cannot place a wall");
    for (cursor, expected) in [(P2(4000.0, 3200.0), P2(2000.0, 3200.0)), (P2(1000.0, 3600.0), P2(2000.0, 3600.0))] {
        hover(&mut h, cursor);
        let target = h.state().origin_target(h.state().canvas.cursor).expect("an angle-guided pointer").unwrap();
        assert!(target.dist(expected) < 0.01, "{target:?} != {expected:?}");
    }

    let before = walls(&h);
    let table = h.get_by_label("Local Origin").rect().center();
    h.hover_at(table);
    for (input, length) in [("120", 120.0), ("0", 1200.0)] {
        origin_field(&mut h, "Length", input);
        let end = start + P2(0.0, length);
        assert_eq!(h.state().origin_target(None), Some(Ok(end)));
        let (a, b) = (h.state().screen(start), h.state().screen(end));
        assert!(
            h.output().shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Path(path)
            if path.closed && path.points.len() == 4
                && path.points.iter().all(|q| (q.y - a.y).abs() < 0.1 || (q.y - b.y).abs() < 0.1)
                && path.points.iter().any(|q| q.x < a.x - 1.0)
                && path.points.iter().any(|q| q.x > a.x + 1.0)
                && path.points.iter().any(|q| (q.y - b.y).abs() < 0.1))),
            "no wall outline at {end:?}"
        );
        assert_eq!(walls(&h), before, "the preview does not build the wall");
    }
    key(&mut h, Key::Enter);
    assert!(walls(&h).contains(&(start, P2(2000.0, 3200.0))));
}

#[test]
fn a_local_origin_s_table_locks_an_axis_takes_a_length_and_angle_and_esc_lets_it_go() {
    let mut h = app(BOX);
    shortcut(&mut h, "ME");
    click(&mut h, P2(0.0, 0.0));
    hover(&mut h, P2(8030.0, 20.0));
    key(&mut h, Key::O);
    // What reads as no length is refused, and the table stays for another try.
    h.run();
    origin_field(&mut h, "X", "1");
    h.get_by_role_and_label(Role::TextInput, "X").type_text(",zz");
    h.run();
    key(&mut h, Key::Enter);
    assert!(h.query_by_label("Type a length in each field, or a length and an angle.").is_some());
    assert_eq!(h.state().measured, None);
    // Esc lets the origin go and keeps the ruler's start.
    key(&mut h, Key::Escape);
    assert!(h.state().from_snap.is_none());
    assert_eq!(h.state().tool, Tool::Measure(Some(P2(0.0, 0.0))));
    // Y ticked: X greys out, and only Y moves the point, whatever X says.
    hover(&mut h, P2(8030.0, 20.0));
    key(&mut h, Key::O);
    h.run();
    origin_field(&mut h, "X", "7");
    h.get_by_role_and_label(Role::CheckBox, "Y").click();
    h.run();
    assert!(h.get_by_role_and_label(Role::TextInput, "X").accesskit_node().is_disabled());
    origin_field(&mut h, "Y", "1000");
    key(&mut h, Key::Enter);
    assert_eq!(h.state().measured, Some((P2(0.0, 0.0), P2(8000.0, 1000.0))));
    // A length and an angle: 2000 at 90°, north of the corner.
    click(&mut h, P2(0.0, 0.0));
    hover(&mut h, P2(8030.0, 20.0));
    key(&mut h, Key::O);
    h.run();
    origin_field(&mut h, "X", "0");
    origin_field(&mut h, "Length", "2000");
    origin_field(&mut h, "Angle", "90");
    key(&mut h, Key::Enter);
    assert_eq!(h.state().measured, Some((P2(0.0, 0.0), P2(8000.0, 2000.0))));
}
#[test]
fn the_menu_places_a_door_by_its_jamb_and_a_column_by_its_far_side() {
    let mut h = app(BOX);
    tool(&mut h, "Door");
    let at = h.state().screen(P2(4000.0, 3000.0));
    right_click_at(&mut h, at);
    choose_item(&mut h, "Place by Start");
    // The Door tool snaps to the south-west corner as the Wall tool does, for O to take it.
    let found = hover(&mut h, P2(30.0, 20.0)).expect("the door tool shows its snap");
    assert!(found.at == P2(0.0, 0.0) && found.kind != bimcraft_core::snap::Kind::Free, "{found:?}");
    // From the corner, 1000 east: the jamb toward the wall's start stands there. The table's buttons pick the point too.
    key(&mut h, Key::O);
    h.get_by_label("Place by End").click();
    h.run();
    assert_eq!(h.state().place_anchor, crate::canvas::Anchor::End);
    h.get_by_label("Place by Start").click();
    h.run();
    assert_eq!(h.state().place_anchor, crate::canvas::Anchor::Start);
    origin_field(&mut h, "X", "1000");
    // X ticked: the door's preview and its dimension stand 1000 along X from the corner, whatever the pointer does.
    h.get_by_role_and_label(Role::CheckBox, "X").click();
    h.run();
    hover(&mut h, P2(3000.0, 2500.0));
    assert_eq!(h.state().origin_target(h.state().canvas.cursor), Some(Ok(P2(1000.0, 0.0))));
    key(&mut h, Key::Enter);
    let m = &h.state().session.model;
    let (offset, width) = m
        .elements
        .values()
        .find_map(|e| match e {
            Element::Door(o) => Some((o.offset, m.opening_dims(e).ok()?.width)),
            _ => None,
        })
        .expect("a door");
    assert!((offset - width / 2.0 - 1000.0).abs() < 0.01, "offset {offset}, width {width}");

    tool(&mut h, "Column");
    let at = h.state().screen(P2(4000.0, 3000.0));
    right_click_at(&mut h, at);
    choose_item(&mut h, "Place by End");
    click(&mut h, P2(2000.0, 3000.0));
    let m = &h.state().session.model;
    let column = m.elements.values().find(|e| matches!(e, Element::Column(_))).expect("a column");
    let east = m.column_outline(column).iter().map(|q| q.0).fold(f64::NEG_INFINITY, f64::max);
    assert!((east - 2000.0).abs() < 0.01, "its east side at {east}");
}

#[test]
fn snap_from_overwrites_a_door_s_dimension_along_its_wall_with_what_is_typed() {
    let door_offsets = |h: &Harness<BimApp>| -> Vec<f64> {
        h.state()
            .session
            .model
            .elements
            .values()
            .filter_map(|e| match e {
                Element::Door(o) => Some(o.offset),
                _ => None,
            })
            .collect()
    };
    let mut h = app(BOX);
    tool(&mut h, "Door");
    // O at the south-west corner, the pointer then on the south wall east of it: typing goes to the dimension along it.
    hover(&mut h, P2(30.0, 20.0));
    key(&mut h, Key::O);
    h.run();
    hover(&mut h, P2(3000.0, 30.0));
    h.event(Event::Text("1500".into()));
    h.run();
    let typed = match &h.state().from_snap {
        Some(crate::canvas::FromSnap::Origin { panel: Some(table), .. }) => table.fields.clone(),
        _ => panic!("the origin's table is open"),
    };
    assert_eq!(typed[3], "1500", "{typed:?}");
    let target = h.state().origin_target(None).expect("a typed length").expect("along the wall");
    assert!((target.0 - 1500.0).abs() < 0.01, "{target:?}");
    assert!(door_offsets(&h).is_empty(), "the preview builds nothing");
    key(&mut h, Key::Enter);
    assert!(door_offsets(&h).iter().any(|o| (o - 1500.0).abs() < 0.01), "{:?}", door_offsets(&h));
    // From the south-east corner, the pointer west of it: the length runs west.
    hover(&mut h, P2(7970.0, 20.0));
    key(&mut h, Key::O);
    h.run();
    hover(&mut h, P2(5000.0, 30.0));
    h.event(Event::Text("1200".into()));
    h.run();
    key(&mut h, Key::Enter);
    assert!(door_offsets(&h).iter().any(|o| (o - 6800.0).abs() < 0.01), "{:?}", door_offsets(&h));
    // The table's Place by Start takes the keys from Length; a number typed next is still the dimension's.
    hover(&mut h, P2(30.0, 20.0));
    key(&mut h, Key::O);
    h.run();
    h.get_by_label("Place by Start").click();
    h.run();
    hover(&mut h, P2(4000.0, 30.0));
    h.event(Event::Text("2".into()));
    h.run();
    h.event(Event::Text("500".into()));
    h.run();
    match &h.state().from_snap {
        Some(crate::canvas::FromSnap::Origin { panel: Some(table), .. }) => assert_eq!(table.fields[3], "2500", "{:?}", table.fields),
        _ => panic!("the origin's table is open"),
    }
}

#[test]
fn snap_from_places_and_dimensions_a_column_from_its_selected_anchor() {
    let mut h = app(BOX);
    tool(&mut h, "Column");
    let base = P2(1200.0, 1400.0);
    hover(&mut h, base);
    key(&mut h, Key::O);
    h.run();
    h.get_by_label("Place by End").click();
    h.run();
    origin_field(&mut h, "X", "1000");
    origin_field(&mut h, "Y", "500");
    let target = P2(2200.0, 1900.0);
    assert_eq!(h.state().origin_target(h.state().canvas.cursor), Some(Ok(target)));
    key(&mut h, Key::Enter);

    let state = h.state();
    let m = &state.session.model;
    let column = m.elements.values().find(|e| matches!(e, Element::Column(_))).expect("a placed column");
    let anchor = state.anchor_point(m, column).expect("the column's selected anchor");
    assert!(anchor.dist(target) < 0.01, "{anchor:?} != {target:?}");
}

#[test]
fn snap_from_places_and_dimensions_a_component_from_its_selected_anchor() {
    let mut h = app(BOX);
    tool(&mut h, "Component");
    press(&mut h, "Type Selector");
    press(&mut h, "Bed: 900 x 2000");
    let base = P2(1200.0, 1400.0);
    hover(&mut h, base);
    key(&mut h, Key::O);
    h.run();
    h.get_by_label("Place by End").click();
    h.run();
    origin_field(&mut h, "X", "1500");
    origin_field(&mut h, "Y", "-500");
    let target = P2(2700.0, 900.0);
    assert_eq!(h.state().origin_target(h.state().canvas.cursor), Some(Ok(target)));
    key(&mut h, Key::Enter);

    let state = h.state();
    let m = &state.session.model;
    let component = m.elements.values().find(|e| matches!(e, Element::Component(_))).expect("a placed component");
    let anchor = state.anchor_point(m, component).expect("the component's selected anchor");
    assert!(anchor.dist(target) < 0.01, "{anchor:?} != {target:?}");
}

#[test]
fn align_to_wall_turns_the_local_origin_s_axes_along_a_slanted_wall() {
    let mut h = app(r#"wall {"points": [[0,0],[3000,4000]]}"#);
    shortcut(&mut h, "ME");
    click(&mut h, P2(-2000.0, 0.0));
    // The origin in the middle of the slanted wall; Align to Wall turns X along it, 3:4.
    hover(&mut h, P2(1500.0, 2000.0));
    key(&mut h, Key::O);
    h.get_by_label("Align to Wall").click();
    h.run();
    origin_field(&mut h, "X", "1000");
    origin_field(&mut h, "Y", "500");
    key(&mut h, Key::Enter);
    // 1000 along the wall (0.6, 0.8) and 500 square to it on its left (-0.8, 0.6).
    assert_eq!(h.state().measured, Some((P2(-2000.0, 0.0), P2(1700.0, 3100.0))));
}

#[test]
fn snap_from_offers_each_wall_at_a_slanted_corner() {
    let mut h = app("wall {\"points\": [[0,0],[3000,4000]]}\nwall {\"points\": [[0,0],[4000,-3000]]}");
    let walls = ids(&h, "wall");
    shortcut(&mut h, "ME");
    click(&mut h, P2(-1000.0, 0.0));
    hover(&mut h, P2(0.0, 0.0));
    key(&mut h, Key::O);
    press(&mut h, "Align to Wall");
    assert!(h.query_by_label_contains(&format!("Wall {}", walls[0])).is_some());
    h.get_by_label_contains(&format!("Wall {}", walls[1])).click();
    h.run();
    origin_field(&mut h, "X", "1000");
    key(&mut h, Key::Enter);
    assert_eq!(h.state().measured, Some((P2(-1000.0, 0.0), P2(800.0, -600.0))));
}

#[test]
fn the_local_origin_s_table_stands_by_the_drawing_s_edge_and_moves_by_its_title() {
    let mut h = app(BOX);
    tool(&mut h, "Wall");
    hover(&mut h, P2(30.0, 20.0));
    key(&mut h, Key::O);
    h.run();
    // At the drawing area's top right, clear of the origin and what is placed from it.
    let field = h.get_by_role_and_label(Role::TextInput, "X").rect();
    let origin = h.state().screen(P2(0.0, 0.0));
    assert!(field.center().x > origin.x + 200.0, "{field:?} by the origin at {origin:?}");
    // Dragged by its title, it goes and stays where it is put, the origin still waiting. A dragged panel asks for frames
    // while it moves, so the drag steps them rather than waiting for the window to settle.
    let title = h.get_by_label("Local Origin").rect().center();
    let to = title + vec2(-250.0, 150.0);
    h.hover_at(title);
    h.run_steps(2);
    h.event(Event::PointerButton { pos: title, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE });
    h.run_steps(2);
    for t in [0.25, 0.5, 0.75, 1.0] {
        h.hover_at(title + (to - title) * t);
        h.run_steps(2);
    }
    h.event(Event::PointerButton { pos: to, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE });
    h.run_steps(3);
    h.run();
    let moved = h.get_by_role_and_label(Role::TextInput, "X").rect();
    assert!((moved.center() - field.center() - vec2(-250.0, 150.0)).length() < 2.0, "{field:?} -> {moved:?}");
    assert!(h.state().from_snap.is_some());
    assert_eq!(h.state().tool, Tool::Wall(Vec::new()), "a drag of the table places nothing");
    // The pointer on the table, off the drawing: the preview still stands where the table says, 1000 east of the corner.
    hover(&mut h, P2(5000.0, 3000.0));
    let on_table = h.get_by_label("Local Origin").rect().center();
    h.hover_at(on_table);
    h.run();
    origin_field(&mut h, "X", "1000");
    h.hover_at(on_table);
    h.run();
    let shown = h.state().canvas.found.get().map(|f| f.at).expect("a preview");
    assert!(shown.dist(P2(1000.0, 0.0)) < 20.0, "the preview at {shown:?}");
}

#[test]
fn a_ruler_stays_in_the_view_it_was_laid_in() {
    let mut h = app(BOX);
    shortcut(&mut h, "ME");
    click(&mut h, P2(0.0, 0.0));
    click(&mut h, P2(6000.0, 4000.0));
    assert!(h.state().measured.is_some());
    browse(&mut h, "{3D}");
    assert_eq!(h.state().measured, None, "not carried to another view");
    shortcut(&mut h, "ME");
    assert_eq!(h.state().measured, None, "nor back from it");
}

#[test]
fn committing_a_walls_angle_unchanged_turns_nothing() {
    // 30.2044°, which the label reads as 30.2°.
    let mut h = app(r#"wall {"points": [[0,0],[3470,2020]]}"#);
    click(&mut h, P2(1735.0, 1010.0));
    let before = (walls(&h), h.state().session.history().len());
    h.get_by_label_contains("Turn the wall about its start").click();
    h.run();
    key(&mut h, Key::Enter);
    assert_eq!((walls(&h), h.state().session.history().len()), before, "nothing moved, and no undo step");
    // Typed over, it turns.
    h.get_by_label_contains("Turn the wall about its start").click();
    h.run();
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    h.event(Event::Text("30".into()));
    h.run();
    key(&mut h, Key::Enter);
    let (a, b) = walls(&h)[0];
    assert!((degrees(a, b) - 30.0).abs() < 1e-6, "{a:?} {b:?}");
}

#[test]
fn an_arcs_through_point_sticks_to_what_is_there_but_not_to_angle_guides() {
    use bimcraft_core::snap::Kind;
    let mut h = app(BOX);
    tool(&mut h, "Wall");
    press(&mut h, "Start-End-Radius Arc");
    click(&mut h, P2(1000.0, 3000.0));
    click(&mut h, P2(5000.0, 3000.0));
    // 90° up from its end is a guide for a line, not for the point an arc passes through.
    let f = hover(&mut h, P2(5030.0, 4500.0)).unwrap();
    assert_eq!((f.kind, f.at), (Kind::Free, P2(5030.0, 4500.0)));
}

#[test]
fn new_keeps_the_snaps_as_they_were_set() {
    let mut h = app(BOX);
    h.state_mut().snaps.angle = 5.0;
    h.state_mut().snaps.midpoint = false;
    h.key_press_modifiers(Modifiers::COMMAND, Key::N);
    h.run();
    empty_project(&mut h);
    assert!(h.state().session.model.elements.values().all(|e| e.category() == "level"), "a new project");
    assert_eq!((h.state().snaps.angle, h.state().snaps.midpoint), (5.0, false));
}

#[test]
fn a_typed_length_too_long_is_refused_and_a_far_point_does_not_stall_the_guide() {
    let mut h = app(BOX);
    tool(&mut h, "Wall");
    click(&mut h, P2(1000.0, 1000.0));
    hover(&mut h, P2(4000.0, 1000.0));
    // Past the largest coordinate: refused, the chain as it was.
    h.event(Event::Text("2000000000".into()));
    h.run();
    key(&mut h, Key::Enter);
    assert!(h.state().status.error, "{:?}", h.state().status.text);
    assert_eq!(h.state().tool, Tool::Wall(vec![P2(1000.0, 1000.0)]));
    // Within it, a point a million metres off: the dashed guide back from it is a screen long, not
    // a dash for every ten pixels of the way.
    h.event(Event::Text("900000000".into()));
    h.run();
    key(&mut h, Key::Enter);
    assert!(matches!(&h.state().tool, Tool::Wall(chain) if chain.len() == 2), "{:?}", h.state().tool);
    // The wall runs along the guide now, and the wall's own line is the nearer reference: the subject here is the guide
    // drawn back from a far start, so `Nearest` steps out of its way for the check.
    h.state_mut().snaps.nearest = false;
    assert!(hover(&mut h, P2(3000.0, 1000.0)).is_some_and(|f| f.guide.is_some()), "its guide, drawn");
}

/// The graphics the plan of `level` holds.
fn plan_graphics(h: &Harness<BimApp>, level: Id) -> bimcraft_core::graphics::Graphics {
    bimcraft_core::graphics::graphics_of(&h.state().session.model, level).cloned().unwrap()
}

#[test]
fn visibility_graphics_hides_and_overrides_by_category_in_the_active_view_alone() {
    let mut h = app(&format!("{BOX}\nroom {{\"point\": [4000, 3000], \"name\": \"Living\"}}"));
    shortcut(&mut h, "VV");
    assert!(h.query_by_label("Visibility/Graphics Overrides for Floor Plan: Level 1").is_some());
    // Edited in the dialog, a draft: nothing is the model's until Apply or OK.
    pick(&mut h, Role::CheckBox, "Rooms");
    assert!(plan_graphics(&h, 100000).is_default());
    // Walls drawn their own way: a cut line weight, overriding it with a box and its start.
    pick(&mut h, Role::Button, "Walls: Cut Lines");
    pick(&mut h, Role::CheckBox, "Cut: Line weight");
    press(&mut h, "OK");
    pick(&mut h, Role::Button, "Walls: Projection Lines");
    pick(&mut h, Role::CheckBox, "Projection: Line color");
    press(&mut h, "OK");
    press(&mut h, "OK");
    let g = plan_graphics(&h, 100000);
    assert!(h.query_by_label("Visibility/Graphics Overrides for Floor Plan: Level 1").is_none(), "OK closes it");
    assert_eq!(g.categories["wall"].cut.weight, Some(Pen(10)), "a cut wall's own pen");
    assert_eq!(g.categories["wall"].projection.color, Some([40, 40, 40]));
    assert!(g.hides("room") && !g.hides("wall"));
    // Level 2's plan is its own view.
    assert!(plan_graphics(&h, 100001).is_default());
    // Cancel throws a draft away; unticking a box again takes the override back.
    shortcut(&mut h, "VG");
    pick(&mut h, Role::CheckBox, "Rooms");
    press(&mut h, "Cancel");
    assert!(plan_graphics(&h, 100000).hides("room"));
    shortcut(&mut h, "VV");
    pick(&mut h, Role::CheckBox, "Rooms");
    pick(&mut h, Role::Button, "Walls: Cut Lines");
    pick(&mut h, Role::CheckBox, "Cut: Line weight");
    press(&mut h, "OK");
    pick(&mut h, Role::Button, "Walls: Projection Lines");
    pick(&mut h, Role::CheckBox, "Projection: Line color");
    press(&mut h, "OK");
    press(&mut h, "OK");
    assert!(plan_graphics(&h, 100000).is_default(), "{:?}", plan_graphics(&h, 100000));
    // The annotation categories have a tab.
    shortcut(&mut h, "VV");
    press(&mut h, "Annotation Categories");
    assert!(h.query_by_role_and_label(Role::CheckBox, "Grids").is_some() && h.query_by_role_and_label(Role::CheckBox, "Walls").is_none());
    press(&mut h, "Cancel");
}

#[test]
fn visibility_graphics_override_buttons_stand_inside_their_row() {
    let mut h = app(BOX);
    shortcut(&mut h, "VV");
    // The row picked by a click beside its boxes, on its Detail Level: its cells read Override….
    // Its row may lie below the table's viewport, under the dialog's buttons: scrolled to, as a user would.
    h.get_by_role_and_label(Role::CheckBox, "Floors: Halftone").scroll_to_me();
    h.run();
    let half = h.get_by_role_and_label(Role::CheckBox, "Floors: Halftone").rect();
    click_at(&mut h, pos2(half.right() + 40.0, half.center().y));
    assert!(painted_text(&h).contains(&"Override…".to_string()), "the click picked the row");
    assert!(half.height() <= 22.5, "the halftone's box reaches into the rows beside its own: {half:?}");
    for cell in ["Projection Lines", "Projection Patterns", "Transparency", "Cut Lines", "Cut Patterns"] {
        let b = h.get_by_role_and_label(Role::Button, &format!("Floors: {cell}")).rect();
        // The row is 22 points tall, and the button stands 2 points in from its edges, as the halftone's box does.
        assert!(b.height() <= 18.5, "{cell}: {b:?} is taller than its row leaves it");
        assert!(b.top() >= half.top() + 1.5 && b.bottom() <= half.bottom() - 1.5, "{cell}: {b:?} sticks out of {half:?}");
    }
}

#[test]
fn visibility_graphics_is_a_table_each_cell_overriding_its_own_part() {
    let mut h = app(BOX);
    shortcut(&mut h, "VV");
    // Each column is a cell to override, with Halftone a box in the row and Detail Level the view's, for now.
    for cell in ["Projection Lines", "Projection Patterns", "Transparency", "Cut Lines", "Cut Patterns"] {
        assert!(h.query_by_role_and_label(Role::Button, &format!("Floors: {cell}")).is_some(), "{cell}");
    }
    assert!(painted_text(&h).contains(&"By View".to_string()));
    pick(&mut h, Role::CheckBox, "Floors: Halftone");
    // A cell's dialog changes only its own part; Cancel drops it.
    pick(&mut h, Role::Button, "Floors: Cut Patterns");
    assert!(h.query_by_label("Pattern Graphics").is_some() && h.query_by_role_and_label(Role::CheckBox, "Cut: Line weight").is_none());
    pick(&mut h, Role::CheckBox, "Cut: Fill color");
    press(&mut h, "Cancel");
    assert!(h.query_by_label("Pattern Graphics").is_none());
    pick(&mut h, Role::Button, "Floors: Transparency");
    assert!(h.query_by_label("Surface Transparency").is_some());
    press(&mut h, "Cancel");
    // The search narrows the rows; None hides what it found and no more.
    type_role(&mut h, Role::TextInput, "Category name search:", "wal");
    assert!(h.query_by_role_and_label(Role::CheckBox, "Floors").is_none());
    press(&mut h, "None");
    press(&mut h, "OK");
    let g = plan_graphics(&h, 100000);
    assert!(g.categories["floor"].halftone && g.categories["floor"].cut.fill.is_none());
    assert!(g.hides("wall") && !g.hides("floor") && !g.hides("door"));
    // Invert shows them again and hides the rest; All shows everything.
    shortcut(&mut h, "VV");
    press(&mut h, "Invert");
    press(&mut h, "All");
    press(&mut h, "OK");
    assert!(!plan_graphics(&h, 100000).hides("wall"));
    // Object Styles… stands in its place, for what isn't overridden, and gives it back as it was.
    shortcut(&mut h, "VV");
    pick(&mut h, Role::CheckBox, "Doors");
    press(&mut h, "Object Styles…");
    assert!(h.query_by_role_and_label(Role::ComboBox, "Walls: Cut").is_some());
    // It settles over a few frames, as a window opened from another does.
    for _ in 0..6 {
        h.step();
    }
    press(&mut h, "Cancel");
    assert!(h.state().object_styles_dialog.is_none());
    press(&mut h, "OK");
    assert!(h.state().vg_dialog.is_none());
    assert!(plan_graphics(&h, 100000).hides("door"), "the draft waited");
}

#[test]
fn plan_discipline_and_hidden_lines_are_set_in_properties() {
    use bimcraft_core::graphics::{Discipline, ShowHiddenLines};
    let mut h = app(BOX);
    assert_eq!(combo_value(&h, "Discipline"), "Architectural");
    assert_eq!(combo_value(&h, "Show Hidden Lines"), "By Discipline");
    choose(&mut h, "Discipline", "Structural");
    assert_eq!(plan_graphics(&h, 100000).discipline, Discipline::Structural);
    choose(&mut h, "Show Hidden Lines", "None");
    assert_eq!(plan_graphics(&h, 100000).show_hidden_lines, ShowHiddenLines::None);
    choose(&mut h, "Show Hidden Lines", "All");
    assert_eq!(plan_graphics(&h, 100000).show_hidden_lines, ShowHiddenLines::All);
    assert_eq!(combo_value(&h, "Hidden Line Style"), "<Automatic>");
    choose(&mut h, "Hidden Line Style", "Thin Lines");
    assert_eq!(plan_graphics(&h, 100000).hidden_line_style.as_deref(), Some("Thin Lines"));
    choose(&mut h, "Hidden Line Style", "<Automatic>");
    assert!(plan_graphics(&h, 100000).hidden_line_style.is_none());
    shortcut(&mut h, "VV");
    pick(&mut h, Role::Button, "Walls: Projection Lines");
    assert!(h.query_by_role_and_label(Role::CheckBox, "Projection: Hidden lines").is_none());
}

/// What Level 1's plan shows of the model it is drawn from, as the view control bar leaves it.
fn plan_shows(h: &mut Harness<BimApp>, id: Id) -> bool {
    let model = h.state_mut().view_model();
    bimcraft_core::graphics::Look::of(&model, 100000).shows(id)
}

#[test]
fn temporary_hide_and_isolate_change_what_a_view_shows_and_nothing_in_the_project() {
    let mut h = app(&format!("{BOX}\ndoor {{\"at\": [2000, 0]}}"));
    let (walls, door) = (ids(&h, "wall"), ids(&h, "door")[0]);
    let (model, steps) = (Arc::clone(&h.state().session.model), h.state().session.history().len());
    // Hide Element (HH): the south wall is gone from the view, and the selection with it.
    click(&mut h, P2(5000.0, 0.0));
    assert_eq!(h.state().selection, [walls[0]]);
    shortcut(&mut h, "HH");
    assert!(h.state().selection.is_empty());
    assert!(!plan_shows(&mut h, walls[0]) && plan_shows(&mut h, walls[1]));
    // Hide Category (HC), from the bar: every wall.
    click(&mut h, P2(8000.0, 3000.0));
    press(&mut h, "Temporary Hide/Isolate");
    press(&mut h, "Hide Category (HC)");
    assert!(walls.iter().all(|w| !plan_shows(&mut h, *w)) && plan_shows(&mut h, door));
    // Nothing of it is the project's: no new model, no undo step, nothing to save.
    assert!(Arc::ptr_eq(&model, &h.state().session.model) && h.state().session.history().len() == steps);
    assert!(!h.state().dirty());
    // Reset (HR) brings it all back.
    shortcut(&mut h, "HR");
    assert!(walls.iter().all(|w| plan_shows(&mut h, *w)));
    // Isolate Element (HI): only the door.
    click(&mut h, P2(2000.0, 0.0));
    assert_eq!(h.state().selection, [door]);
    shortcut(&mut h, "HI");
    assert!(plan_shows(&mut h, door) && walls.iter().all(|w| !plan_shows(&mut h, *w)));
    shortcut(&mut h, "HR");
    // Isolate Element picks the element, not its category: one wall of four, and nothing else.
    click(&mut h, P2(5000.0, 0.0));
    shortcut(&mut h, "HI");
    assert!(plan_shows(&mut h, walls[0]) && walls[1..].iter().all(|w| !plan_shows(&mut h, *w)) && !plan_shows(&mut h, door));
    shortcut(&mut h, "HR");
    // Isolate Category (IC): the walls, and not the door.
    click(&mut h, P2(8000.0, 3000.0));
    shortcut(&mut h, "IC");
    assert!(walls.iter().all(|w| plan_shows(&mut h, *w)) && !plan_shows(&mut h, door));
    // What is hidden for now is the view's: another view has all of it.
    h.state_mut().sheet = Sheet::View3D;
    let model = h.state_mut().view_model();
    assert!(bimcraft_core::graphics::Look::of_3d(&model).shows(door));
}

#[test]
fn the_temporary_hide_menu_greys_out_what_needs_a_selection_as_revits_does() {
    let mut h = app(BOX);
    let items = ["Hide Element (HH)", "Hide Category (HC)", "Isolate Element (HI)", "Isolate Category (IC)"];
    // Nothing selected: nothing to hide or isolate, and the menu says so before it is tried.
    press(&mut h, "Temporary Hide/Isolate");
    for label in items {
        assert!(is_disabled(&h, Role::Button, label), "{label}");
    }
    assert!(is_disabled(&h, Role::Button, "Reset Temporary Hide/Isolate (HR)"));
    key(&mut h, Key::Escape);
    // Something drawn selected: all four work.
    click(&mut h, P2(5000.0, 0.0));
    press(&mut h, "Temporary Hide/Isolate");
    for label in items {
        assert!(!is_disabled(&h, Role::Button, label), "{label}");
    }
    key(&mut h, Key::Escape);
}

/// Whether a frame in the colour Revit draws round a view that hides or reveals for now was painted.
fn framed(h: &Harness<BimApp>) -> bool {
    h.output().shapes.iter().any(|c| matches!(&c.shape, egui::Shape::Rect(r) if r.stroke.color == egui::Color32::from_rgb(0, 190, 220)))
}

/// Whether the bar's button named `label` is lit.
fn lit(h: &Harness<BimApp>, label: &str) -> bool {
    use egui_kittest::kittest::NodeT;
    h.get_by_role_and_label(Role::Button, label).accesskit_node().toggled() == Some(egui::accesskit::Toggled::True)
}

#[test]
fn isolating_leaves_out_the_annotation_the_selection_isnt_too() {
    let mut h = app(&format!("{BOX}\ngrid {{\"start\": [-1000, 3000], \"end\": [9000, 3000]}}"));
    let (walls, grid) = (ids(&h, "wall"), ids(&h, "grid")[0]);
    let seen = |h: &mut Harness<BimApp>, id: Id| {
        let model = h.state_mut().view_model();
        bimcraft_core::graphics::Look::of(&model, 100000).shows(id)
    };
    assert!(seen(&mut h, grid));
    // Isolate Category (IC) on a wall: the walls, and neither the grid nor anything else.
    click(&mut h, P2(5000.0, 0.0));
    shortcut(&mut h, "IC");
    assert!(walls.iter().all(|w| seen(&mut h, *w)) && !seen(&mut h, grid));
    shortcut(&mut h, "HR");
    assert!(seen(&mut h, grid));
    // So does Isolate Element (HI).
    click(&mut h, P2(5000.0, 0.0));
    shortcut(&mut h, "HI");
    assert!(seen(&mut h, walls[0]) && !seen(&mut h, grid) && !seen(&mut h, walls[1]));
}

#[test]
fn a_temporary_hide_the_views_template_forbids_is_dropped_and_says_why() {
    let mut h = app(BOX);
    let walls = ids(&h, "wall");
    h.state_mut().session.execute("template", &json!({"name": "T", "from": 100000})).unwrap();
    h.state_mut().session.execute("graphics", &json!({"view": 100000, "template": "T"})).unwrap();
    h.run();
    // The template sets which categories the view hides; hiding one for now asks the same of it.
    click(&mut h, P2(5000.0, 0.0));
    shortcut(&mut h, "HC");
    h.run();
    let status = &h.state().status;
    assert!(status.error && status.text.contains("`T`"), "{}", status.text);
    assert!(h.state().temporary().is_none(), "what can't be done is not kept");
    assert!(walls.iter().all(|w| plan_shows(&mut h, *w)));
    // An element is the view's own to hide, whatever its template says.
    click(&mut h, P2(5000.0, 0.0));
    shortcut(&mut h, "HH");
    assert!(!plan_shows(&mut h, walls[0]) && h.state().temporary().is_some());
    // And so is revealing what the view hides, and applying an element's hide to it: no category in either.
    h.state_mut().status = crate::Status { text: String::new(), error: false, folders: Vec::new() };
    shortcut(&mut h, "RH");
    assert!(!plan_shows(&mut h, walls[0]), "revealing shows what the view hides for good, and the wall is hidden for now");
    assert!(!h.state().status.error && lit(&h, "Reveal Hidden Elements"), "{}", h.state().status.text);
    shortcut(&mut h, "RH");
    press(&mut h, "Temporary Hide/Isolate");
    press(&mut h, "Apply Hide/Isolate to View");
    assert!(plan_graphics(&h, 100000).elements[&gid(&h, walls[0])].hidden, "{}", h.state().status.text);
}

#[test]
fn a_plan_and_a_section_draw_what_they_hide_for_now() {
    let mut h = app(&format!("{BOX}\nsection {{\"start\": [-1000, 3000], \"end\": [9000, 3000]}}"));
    // The plan: the south wall can't be clicked once the view hides it, and can again after a reset.
    click(&mut h, P2(5000.0, 0.0));
    let south = h.state().selection.first().copied();
    assert_eq!(south, Some(ids(&h, "wall")[0]));
    shortcut(&mut h, "HH");
    h.run();
    click(&mut h, P2(5000.0, 0.0));
    assert_ne!(h.state().selection.first().copied(), south, "what the plan hides for now isn't there to click");
    shortcut(&mut h, "HR");
    h.run();
    click(&mut h, P2(5000.0, 0.0));
    assert_eq!(h.state().selection.first().copied(), south);
    browse(&mut h, "Section 1");
    // The west wall, where the section's line cuts it: 1000 along from its start, half way up.
    click(&mut h, P2(1000.0, 1500.0));
    let wall = h.state().selection.first().copied();
    assert!(
        wall.is_some_and(|w| h.state().session.model.elements.get(w).is_some_and(|e| e.category() == "wall")),
        "{:?}",
        h.state().selection
    );
    shortcut(&mut h, "HH");
    h.run();
    click(&mut h, P2(1000.0, 1500.0));
    assert_ne!(h.state().selection.first().copied(), wall, "what the section hides for now isn't there to click");
    shortcut(&mut h, "HR");
    h.run();
    click(&mut h, P2(1000.0, 1500.0));
    assert_eq!(h.state().selection.first().copied(), wall);
}

#[test]
fn a_3d_view_following_a_template_shows_its_visual_style_greyed_out() {
    let mut h = app(BOX);
    let run = |h: &mut Harness<BimApp>, id: &str, p: serde_json::Value| h.state_mut().session.execute(id, &p).unwrap();
    run(&mut h, "visual_style", json!({"style": "wireframe"}));
    run(&mut h, "template", json!({"name": "Wire", "from": "{3D}"}));
    // Its own is shaded again, but the template says wireframe.
    run(&mut h, "graphics", json!({"view": "{3D}", "reset": true, "template": "Wire"}));
    press(&mut h, "Default 3D View");
    assert_eq!(h.state().sheet, Sheet::View3D);
    assert!(painted_text(&h).contains(&"Wireframe".to_string()) && !painted_text(&h).contains(&"Shaded".to_string()));
    assert!(is_disabled(&h, Role::Button, "Visual Style") && is_disabled(&h, Role::ComboBox, "Visual Style"));
    assert_eq!(combo_value(&h, "Visual Style"), "Wireframe");
    // WF, HL and SD are refused the same way, and say why.
    shortcut(&mut h, "HL");
    assert!(h.state().status.error && h.state().status.text.contains("`Wire`"), "{}", h.state().status.text);
}

#[test]
fn a_view_that_hides_isolates_or_reveals_wears_a_frame_and_lights_the_bar_and_says_so() {
    let mut h = app(BOX);
    let note = |h: &Harness<BimApp>| painted_text(h).into_iter().find(|t| t.contains("(HR resets)") || t.contains("Revealing"));
    assert!(!framed(&h) && !lit(&h, "Temporary Hide/Isolate") && !lit(&h, "Reveal Hidden Elements") && note(&h).is_none());
    click(&mut h, P2(5000.0, 0.0));
    shortcut(&mut h, "HH");
    assert!(framed(&h) && lit(&h, "Temporary Hide/Isolate") && !lit(&h, "Reveal Hidden Elements"));
    assert_eq!(note(&h).as_deref(), Some("Temporary Hide/Isolate (HR resets)"));
    // Revealing too: still hiding, and it says so.
    shortcut(&mut h, "RH");
    assert!(framed(&h) && lit(&h, "Reveal Hidden Elements"));
    assert_eq!(note(&h).as_deref(), Some("Temporary Hide/Isolate (HR resets)"));
    shortcut(&mut h, "HR");
    assert!(!framed(&h) && !lit(&h, "Temporary Hide/Isolate") && !lit(&h, "Reveal Hidden Elements") && note(&h).is_none());
    // Only revealing: framed, and the button's Reset takes it off.
    shortcut(&mut h, "RH");
    assert!(framed(&h) && lit(&h, "Reveal Hidden Elements") && !lit(&h, "Temporary Hide/Isolate"));
    assert_eq!(note(&h).as_deref(), Some("Revealing hidden elements (HR resets)"));
    press(&mut h, "Temporary Hide/Isolate");
    assert!(!is_disabled(&h, Role::Button, "Reset Temporary Hide/Isolate (HR)"), "there is something to reset");
    assert!(is_disabled(&h, Role::Button, "Apply Hide/Isolate to View"), "but nothing to apply");
    press(&mut h, "Reset Temporary Hide/Isolate (HR)");
    assert!(!framed(&h) && h.state().temporary().is_none());
}

#[test]
fn temporary_hide_and_isolate_want_a_selection_and_a_view_with_graphics_and_belong_to_one_view() {
    let mut h = app(&format!("{BOX}\nsheet {{\"name\": \"Plans\"}}"));
    let (walls, sheet) = (ids(&h, "wall"), ids(&h, "sheet")[0]);
    // Nothing selected: each says so, and nothing is hidden, least of all by an isolate of nothing.
    for letters in ["HH", "HC", "HI", "IC"] {
        h.state_mut().status = crate::Status { text: String::new(), error: false, folders: Vec::new() };
        shortcut(&mut h, letters);
        assert!(h.state().status.error && h.state().temporary().is_none(), "{letters}");
        assert!(walls.iter().all(|w| plan_shows(&mut h, *w)), "{letters}");
    }
    // A sheet has no graphics to hide in or reveal.
    h.state_mut().open_sheet(Sheet::Paper(sheet));
    h.run();
    for letters in ["RH", "HR"] {
        shortcut(&mut h, letters);
        assert!(h.state().temporary().is_none(), "{letters}");
    }
    h.state_mut().selection = vec![walls[0]];
    shortcut(&mut h, "HH");
    assert!(h.state().temporary().is_none() && h.state().status.error, "a sheet has no graphics to override");
    // A plan draws walls, not sheets: what it doesn't draw isn't there to hide.
    h.state_mut().open_sheet(Sheet::Plan(100000));
    h.run();
    h.state_mut().status = crate::Status { text: String::new(), error: false, folders: Vec::new() };
    h.state_mut().selection = vec![sheet];
    shortcut(&mut h, "HI");
    assert!(h.state().temporary().is_none() && h.state().status.error, "a sheet isn't drawn in a plan");
    // What one view hides for now another that hides the same keeps shown until it does: each is its own.
    let shows = |h: &mut Harness<BimApp>, level: Id| {
        let model = h.state_mut().view_model();
        bimcraft_core::graphics::Look::of(&model, level).shows(walls[0])
    };
    for level in [100_000, 100_001] {
        h.state_mut().open_sheet(Sheet::Plan(level));
        h.run();
        assert!(shows(&mut h, level), "level {level} shows it before");
        h.state_mut().selection = vec![walls[0]];
        shortcut(&mut h, "HH");
        assert!(!shows(&mut h, level), "level {level} hides it now");
    }
    h.state_mut().open_sheet(Sheet::Plan(100000));
    h.run();
    assert!(!shows(&mut h, 100_000));
}

#[test]
fn the_3d_view_draws_what_it_hides_for_now_and_the_project_again_after_a_reset() {
    let mut h = app(BOX);
    press(&mut h, "Default 3D View");
    assert_eq!(h.state().sheet, Sheet::View3D);
    // The model the 3D view last drew: the project's own, until something is hidden for now.
    let project = |h: &Harness<BimApp>| h.state().orbit.scene.as_ref().is_some_and(|(m, _)| Arc::ptr_eq(m, &h.state().session.model));
    assert!(project(&h));
    h.state_mut().selection = vec![ids(&h, "wall")[0]];
    shortcut(&mut h, "HH");
    h.run();
    assert!(!project(&h), "the picture is of the view's copy");
    shortcut(&mut h, "HR");
    h.run();
    assert!(project(&h));
}

#[test]
fn reveal_hidden_elements_shows_what_the_view_hides_for_good_and_apply_makes_a_hide_stick() {
    let mut h = app(BOX);
    let walls = ids(&h, "wall");
    click(&mut h, P2(5000.0, 0.0));
    shortcut(&mut h, "EH");
    assert!(!plan_shows(&mut h, walls[0]));
    shortcut(&mut h, "RH");
    assert!(plan_shows(&mut h, walls[0]), "revealed");
    let model = h.state_mut().view_model();
    let magenta =
        bimcraft_core::graphics::graphics_of(&model, 100000).and_then(|g| g.elements.get(&gid(&h, walls[0]))).cloned().unwrap_or_default();
    assert_eq!((magenta.projection.color, magenta.cut.color), (Some([255, 0, 255]), Some([255, 0, 255])), "drawn in magenta, cut or seen");
    assert!(
        !plan_graphics(&h, 100000).elements.is_empty() && plan_graphics(&h, 100000).elements[&gid(&h, walls[0])].hidden,
        "the project still hides it"
    );
    shortcut(&mut h, "RH");
    assert!(!plan_shows(&mut h, walls[0]), "hidden again");
    // A category the view hides for good is revealed too: every one of its members, in magenta.
    click(&mut h, P2(8000.0, 3000.0));
    shortcut(&mut h, "VH");
    assert!(plan_graphics(&h, 100000).hides("wall") && !plan_shows(&mut h, walls[2]));
    shortcut(&mut h, "RH");
    let model = h.state_mut().view_model();
    let colours = |id: &Id| {
        let o = bimcraft_core::graphics::graphics_of(&model, 100000)
            .and_then(|g| g.elements.get(&model.guid(*id)))
            .cloned()
            .unwrap_or_default();
        (o.projection.color, o.cut.color)
    };
    assert!(walls.iter().all(|w| plan_shows(&mut h, *w) && colours(w) == (Some([255, 0, 255]), Some([255, 0, 255]))));
    shortcut(&mut h, "RH");
    shortcut(&mut h, "VV");
    pick(&mut h, Role::CheckBox, "Walls");
    press(&mut h, "OK");
    assert!(!plan_graphics(&h, 100000).hides("wall"));
    // Apply Hide/Isolate to View: a temporary hide of another wall becomes the view's own.
    click(&mut h, P2(8000.0, 3000.0));
    shortcut(&mut h, "HH");
    press(&mut h, "Temporary Hide/Isolate");
    press(&mut h, "Apply Hide/Isolate to View");
    assert!(plan_graphics(&h, 100000).elements[&gid(&h, walls[1])].hidden);
    assert!(h.state().temporary().is_none(), "nothing left to hide for now");
    assert!(h.state().dirty(), "it is a change to the project now");
    // A category hidden for now goes in with it.
    click(&mut h, P2(0.0, 3000.0));
    shortcut(&mut h, "HC");
    press(&mut h, "Temporary Hide/Isolate");
    press(&mut h, "Apply Hide/Isolate to View");
    assert!(plan_graphics(&h, 100000).hides("wall") && h.state().temporary().is_none());
}

#[test]
fn unhide_element_and_unhide_category_bring_back_what_the_selection_hides_while_revealing() {
    let mut h = wide(BOX);
    let walls = ids(&h, "wall");
    // A wall hidden for good can't be picked, and offers nothing to unhide.
    click(&mut h, P2(4000.0, 0.0));
    shortcut(&mut h, "EH");
    assert!(h.query_by_label("Unhide Element").is_none());
    // Revealing draws it in magenta, and it can be picked: its panel then offers Unhide Element, not Unhide Category (its
    // category isn't hidden).
    shortcut(&mut h, "RH");
    click(&mut h, P2(4000.0, 0.0));
    assert_eq!(h.state().selection, [walls[0]]);
    assert!(h.query_by_label("Unhide Element").is_some() && h.query_by_label("Unhide Category").is_none());
    press(&mut h, "Unhide Element");
    assert!(plan_graphics(&h, 100000).elements.is_empty(), "no entry for what's visible and plain");
    assert_eq!(h.state().selection, [walls[0]], "it stays selected: it is still there");
    assert!(h.query_by_label("Unhide Element").is_none(), "nothing the selection hides is left");
    // EU on a selection that hides something unhides it, with no dialog; hidden again, and picked, then EU does it too.
    click(&mut h, P2(8000.0, 3000.0));
    shortcut(&mut h, "EH");
    click(&mut h, P2(8000.0, 3000.0));
    shortcut(&mut h, "EU");
    assert!(plan_graphics(&h, 100000).elements.is_empty());
    assert!(h.query_by_label("Visibility/Graphics Overrides for Level 1").is_none(), "the dialog stays shut");
    // A category hidden whole: Unhide Category (VU) brings back all its elements.
    shortcut(&mut h, "VH");
    assert!(plan_graphics(&h, 100000).hides("wall"));
    click(&mut h, P2(0.0, 3000.0));
    assert!(h.query_by_label("Unhide Category").is_some());
    press(&mut h, "Unhide Category");
    assert!(!plan_graphics(&h, 100000).hides("wall"));
    shortcut(&mut h, "VH");
    click(&mut h, P2(0.0, 3000.0));
    shortcut(&mut h, "VU");
    assert!(!plan_graphics(&h, 100000).hides("wall"));
    // With nothing the selection hides, VU says so and changes nothing.
    shortcut(&mut h, "VU");
    assert!(h.state().status.text.contains("Reveal Hidden Elements"), "{:?}", h.state().status);
    key(&mut h, Key::Escape);
}

#[test]
fn the_right_click_menu_unhides_what_the_view_hides_of_what_is_selected() {
    use crate::context::Action;
    let unhides = |h: &Harness<BimApp>| -> Vec<Action> {
        let offered = h.state().context_items().into_iter().flatten().filter(|i| i.enabled).map(|i| i.action);
        offered.filter(|a| matches!(a, Action::UnhideElement | Action::UnhideCategory)).collect()
    };
    let mut h = wide(BOX);
    let walls = ids(&h, "wall");
    let window = h.state_mut().session.execute("window", &json!({"wall": walls[0], "offset": 2000})).unwrap()["id"].as_u64().unwrap();
    h.run();
    // On what the view shows, there is nothing to unhide.
    let on_screen = |h: &Harness<BimApp>, x: f64| h.state().screen(P2(x, 0.0));
    let at = on_screen(&h, 6000.0);
    click_at(&mut h, at);
    right_click_at(&mut h, at);
    assert_eq!((h.state().selection.as_slice(), unhides(&h)), (&walls[..1], Vec::new()));
    key(&mut h, Key::Escape);
    // The window hidden by itself and its wall with every other, revealed, each offers what brings it back, and that alone.
    h.state_mut().run("graphics", json!({"view": "Level 1", "hide_elements": [window], "hide": ["wall"]}));
    shortcut(&mut h, "RH");
    let at = on_screen(&h, 2000.0);
    click_at(&mut h, at);
    right_click_at(&mut h, at);
    assert_eq!((h.state().selection.as_slice(), unhides(&h)), (&[window][..], vec![Action::UnhideElement]));
    let said = h.query_all_by(|n| n.label().is_some_and(|l| l.starts_with("Unhide Element"))).count();
    assert_eq!(said, 2, "the ribbon's and the menu's");
    h.state_mut().act(Action::UnhideElement);
    h.run();
    let g = plan_graphics(&h, 100000);
    assert!(g.elements.is_empty() && g.hides("wall"), "the window alone is back");
    assert!(unhides(&h).is_empty());
    key(&mut h, Key::Escape);
    let at = on_screen(&h, 6000.0);
    click_at(&mut h, at);
    right_click_at(&mut h, at);
    assert_eq!((h.state().selection.as_slice(), unhides(&h)), (&walls[..1], vec![Action::UnhideCategory]));
    h.state_mut().act(Action::UnhideCategory);
    h.run();
    assert!(!plan_graphics(&h, 100000).hides("wall"));
    key(&mut h, Key::Escape);
    // In the 3D view as in a plan.
    shortcut(&mut h, "3D");
    h.state_mut().run("graphics", json!({"view": "{3D}", "hide_elements": [walls[0]], "hide": ["wall"]}));
    shortcut(&mut h, "RH");
    h.state_mut().selection = vec![walls[0]];
    assert_eq!(unhides(&h), [Action::UnhideElement, Action::UnhideCategory]);
    // A dependent view shows what its parent does, whose graphics are changed there: nothing is offered that wouldn't act.
    let mut h = wide(BOX);
    let wall = ids(&h, "wall")[0];
    h.state_mut().run("graphics", json!({"view": "Level 1", "hide_elements": [wall]}));
    let part = h.state_mut().run("duplicate_view", json!({"view": "Level 1", "mode": "dependent"})).and_then(|r| r["id"].as_u64()).unwrap();
    h.state_mut().open_sheet(Sheet::Plan(part));
    shortcut(&mut h, "RH");
    h.state_mut().selection = vec![wall];
    assert!(!h.state().hidden_selection().0.is_empty() && unhides(&h).is_empty());
}

#[test]
fn hide_element_hide_category_and_the_elements_tab_work_on_the_selection() {
    let mut h = app(BOX);
    let walls = ids(&h, "wall");
    click(&mut h, P2(4000.0, 0.0));
    shortcut(&mut h, "EH");
    assert!(h.state().selection.is_empty(), "what is hidden can't stay selected");
    let g = plan_graphics(&h, 100000);
    assert_eq!(g.elements.keys().copied().collect::<Vec<_>>(), [gid(&h, walls[0])]);
    assert!(g.elements[&gid(&h, walls[0])].hidden);
    click(&mut h, P2(8000.0, 3000.0));
    assert_eq!(h.state().selection, [walls[1]]);
    shortcut(&mut h, "VH");
    assert!(plan_graphics(&h, 100000).hides("wall"));
    // Unhide Elements: the Elements tab lists the one hidden; a box brings it back.
    shortcut(&mut h, "EU");
    assert!(h.query_by_role_and_label(Role::CheckBox, "Wall 100002").is_some());
    pick(&mut h, Role::CheckBox, "Wall 100002");
    press(&mut h, "OK");
    assert!(plan_graphics(&h, 100000).elements.is_empty(), "no entry for what's visible and plain");
    // The Modify tab's panel does the same, and Override Graphics adds the selection to the list.
    shortcut(&mut h, "VV");
    pick(&mut h, Role::CheckBox, "Walls");
    press(&mut h, "OK");
    click(&mut h, P2(0.0, 3000.0));
    press(&mut h, "Hide Element");
    assert!(plan_graphics(&h, 100000).elements[&gid(&h, walls[3])].hidden);
    // Override Graphics by Element (EO): the selection goes on the Elements tab, picked, to be drawn its own way.
    click(&mut h, P2(8000.0, 3000.0));
    shortcut(&mut h, "EO");
    assert!(h.query_by_role_and_label(Role::CheckBox, "Wall 100003").is_some(), "listed, though it has no override yet");
    pick(&mut h, Role::Button, "Wall 100003: Cut Patterns");
    pick(&mut h, Role::CheckBox, "Cut: Fill color");
    press(&mut h, "OK");
    press(&mut h, "OK");
    assert_eq!(plan_graphics(&h, 100000).elements[&gid(&h, walls[1])].cut.fill, Some([200, 200, 200]));
    key(&mut h, Key::Escape);
}

#[test]
fn filters_are_made_in_their_dialog_and_applied_by_a_view() {
    let mut h = app(BOX);
    shortcut(&mut h, "FT");
    assert!(h.query_by_label("No filters yet: New makes one.").is_some());
    press(&mut h, "New");
    assert_eq!(h.state().session.model.view_filters["Filter 1"].categories, ["wall"]);
    press(&mut h, "Add Filter");
    pick(&mut h, Role::ComboBox, "Filter by:");
    pick(&mut h, Role::Button, "Type");
    pick(&mut h, Role::ComboBox, "Comparison");
    press(&mut h, "equals");
    type_role(&mut h, Role::TextInput, "Filter by:", "Generic - 200mm");
    let f = h.state().session.model.view_filters["Filter 1"].clone();
    assert_eq!((f.rules[0].field.as_str(), f.rules[0].value.clone()), ("Type", json!("Generic - 200mm")));
    // Another category beside walls, and walls again.
    pick(&mut h, Role::CheckBox, "Columns");
    assert_eq!(h.state().session.model.view_filters["Filter 1"].categories, ["column", "wall"]);
    pick(&mut h, Role::CheckBox, "Columns");
    press(&mut h, "Close");
    // The view applies it: hidden walls, and a colour for the cut.
    shortcut(&mut h, "VV");
    press(&mut h, "Filters");
    pick(&mut h, Role::ComboBox, "Add filter:");
    press(&mut h, "Filter 1");
    pick(&mut h, Role::Button, "Filter 1: Cut Lines");
    pick(&mut h, Role::CheckBox, "Cut: Line color");
    press(&mut h, "OK");
    press(&mut h, "OK");
    let g = plan_graphics(&h, 100000);
    assert_eq!((g.filters.len(), g.filters[0].filter.as_str()), (1, "Filter 1"));
    assert_eq!(g.filters[0].over.cut.color, Some([40, 40, 40]));
    // Visible no more: unticked in the list.
    shortcut(&mut h, "VV");
    press(&mut h, "Filters");
    pick(&mut h, Role::CheckBox, "Filter 1");
    press(&mut h, "OK");
    assert!(plan_graphics(&h, 100000).filters[0].over.hidden);
    // Deleting the filter takes it from the view.
    shortcut(&mut h, "FT");
    press(&mut h, "Delete");
    assert!(plan_graphics(&h, 100000).filters.is_empty());
    press(&mut h, "Close");
}

/// Whether the widget of `role` named `label` is greyed out.
fn is_disabled(h: &Harness<BimApp>, role: Role, label: &str) -> bool {
    use egui_kittest::kittest::NodeT;
    h.get_by_role_and_label(role, label).accesskit_node().is_disabled()
}

#[test]
fn a_templates_controls_are_ticked_and_unticked_one_at_a_time() {
    use bimcraft_core::graphics::Group;
    let mut h = app(BOX);
    h.state_mut().session.execute("template", &json!({"name": "T", "from": 100000, "controls": ["categories"]})).unwrap();
    shortcut(&mut h, "VT");
    press(&mut h, "T");
    let controls = |h: &Harness<BimApp>| h.state().session.model.view_templates["T"].controls.iter().copied().collect::<Vec<_>>();
    assert_eq!(controls(&h), [Group::Categories]);
    // Each is ticked on its own, the others staying as they were; Apply (the dialog's, over the palette's) sends them.
    let apply = |h: &mut Harness<BimApp>| {
        h.get_all_by(|n| n.role() == Role::Button && n.label().as_deref() == Some("Apply")).last().unwrap().click();
        h.run();
    };
    pick(&mut h, Role::CheckBox, "Filters");
    apply(&mut h);
    assert_eq!(controls(&h), [Group::Categories, Group::Filters]);
    pick(&mut h, Role::CheckBox, "Categories");
    apply(&mut h);
    assert_eq!(controls(&h), [Group::Filters], "the others stay as they were");
    pick(&mut h, Role::CheckBox, "Filters");
    pick(&mut h, Role::CheckBox, "View Range");
    press(&mut h, "OK");
    assert_eq!(controls(&h), [Group::Range]);
}

#[test]
fn the_3d_view_leaves_out_what_its_graphics_hide() {
    let mut h = app(&format!("{BOX}\ndoor {{\"at\": [2000, 0]}}"));
    press(&mut h, "Default 3D View");
    let at = h.state().screen3([5000.0, -100.0, 1500.0]);
    click_at(&mut h, at);
    assert_eq!(h.state().selection.len(), 1, "the south wall's face");
    key(&mut h, Key::Escape);
    shortcut(&mut h, "VV");
    assert!(h.query_by_label("Visibility/Graphics Overrides for 3D View: {3D}").is_some());
    pick(&mut h, Role::CheckBox, "Walls");
    press(&mut h, "OK");
    let id = h.state().session.model.default_3d().unwrap();
    assert!(bimcraft_core::graphics::graphics_of(&h.state().session.model, id).unwrap().hides("wall"));
    click_at(&mut h, at);
    assert!(h.state().selection.is_empty(), "no wall to pick");
}

#[test]
fn select_all_instances_in_3d_takes_what_the_view_shows_and_no_more() {
    let mut h = app(BOX);
    let walls = ids(&h, "wall");
    h.state_mut().session.execute("graphics", &json!({"view": "{3D}", "hide_elements": [walls[1], walls[2], walls[3]]})).unwrap();
    press(&mut h, "Default 3D View");
    let at = h.state().screen3([5000.0, -100.0, 1500.0]);
    click_at(&mut h, at);
    assert_eq!(h.state().selection, [walls[0]]);
    shortcut(&mut h, "SA");
    assert_eq!(h.state().selection, [walls[0]], "the walls it can't see aren't selected with it");
    key(&mut h, Key::Escape);
}

#[test]
fn sheets_and_schedules_have_no_graphics_to_override() {
    let mut h = app(&format!("{BOX}\nsheet {{\"name\": \"Plans\"}}"));
    browse(&mut h, "A101 - Plans");
    shortcut(&mut h, "VV");
    assert!(h.query_by_label("Visibility/Graphics Overrides for Sheet: Plans").is_none());
    assert!(h.query_by_label("This view has no graphics to override.").is_some());
}

/// The value of parameter `key` that element `id` holds, if it holds one.
fn param(h: &Harness<BimApp>, id: Id, key: &str) -> Option<Value> {
    h.state().session.model.elements.get(id).and_then(Element::params).and_then(|p| p.get(key)).cloned()
}

/// A wall drawn with the Wall tool from `a` to `b`, the tool left again: its id.
fn draw_wall(h: &mut Harness<BimApp>, a: P2, b: P2) -> Id {
    tool(h, "Wall");
    click(h, a);
    click(h, b);
    key(h, Key::Enter);
    key(h, Key::Escape);
    ids(h, "wall").last().copied().unwrap()
}

/// A drop-down opened the way a screen reader does, for the ones lying below the palette's fold.
fn open_combo(h: &mut Harness<BimApp>, label: &str) {
    h.get_by_role_and_label(Role::ComboBox, label).click_accesskit();
    h.run();
}

const MASSING: &str = r#"option {"set": "Massing", "options": ["Tall", "Low"]}"#;

#[test]
fn ph_and_do_open_phasing_and_design_options_and_so_do_the_manage_tabs_buttons() {
    let mut h = app(BOX);
    shortcut(&mut h, "PH");
    assert!(h.query_by_label("Phases, in order:").is_some());
    press(&mut h, "Close");
    shortcut(&mut h, "DO");
    assert!(h.query_by_label("No design option sets yet: New Set makes one.").is_some());
    press(&mut h, "Close");
    assert!(h.query_by_label("Active design option:").is_none(), "no sets of options, no active one to pick");
    // The Manage tab's buttons, in their panels' lists, as the window folds the tab's last panels to fit; the Properties palette
    // has a Phasing group of its own, below.
    press(&mut h, "Manage");
    from_list(&mut h, "Phasing", "Phasing");
    assert!(h.query_by_label("Phases, in order:").is_some());
    press(&mut h, "Close");
    from_list(&mut h, "Design Options", "Design Options");
    assert!(h.query_by_label("Option set:").is_some());
    press(&mut h, "Close");
    assert!(h.query_by_label("Option set:").is_none());
}

#[test]
fn a_ribbon_tab_wider_than_the_window_folds_its_last_panels_to_buttons_that_list_their_tools() {
    let mut h = app(BOX);
    // Narrow enough that Manage folds its last panels: at 970 Settings, handing its last tools over, makes room enough for
    // Design Options to stay whole.
    h.set_size(vec2(945.0, 800.0));
    h.run();
    let window = h.ctx.content_rect().right();
    // Set, not pressed: this narrow, the tab strip clips the Manage tab (its button runs from about 924 to 993, past the strip's
    // end), so a click on it lands outside the strip and does nothing, upstream too.
    h.state_mut().tab = Tab::Manage;
    h.run();
    assert!(h.query_by_label("Design Options").is_none(), "the last panel is folded at {window}");
    assert!(h.get_by_label("Design Options ▾").rect().right() <= window, "to one button, in the window");
    assert!(h.get_by_label("Materials").rect().left() >= 0.0, "and the first panel is as it was");
    // The folded panel lists its tools, and a tool there works as on the ribbon.
    press(&mut h, "Design Options ▾");
    press(&mut h, "Design Options");
    assert!(h.query_by_label("Option set:").is_some());
}

/// A tool that drops a list of choices down opens it from the list of a panel that has handed the tool over to its name (or folded
/// whole): a click on the row must leave the choices on screen, not close the list and with it the tool's own popup.
#[test]
fn a_tool_with_choices_of_its_own_opens_them_from_a_panels_list() {
    let mut shut = Vec::new();
    for (tab, panel, tool, choice) in [
        (Tab::Manage, "Settings", "Project Language", "Español"),
        (Tab::Manage, "Settings", "Project Language", "Nederlands"),
        (Tab::View, "Create", "Schedules", "Schedule/Quantities…"),
        (Tab::View, "Create", "Duplicate View", "Duplicate with Detailing"),
        (Tab::View, "Windows", "User Interface", "Language"),
        (Tab::View, "Graphics", "Dark Mode", "Dark UI, Light Canvas"),
        (Tab::View, "Sheet Composition", "Place View", "Floor Plan: Level 1"),
    ] {
        let mut h = app(BOX);
        h.state_mut().tab = tab;
        h.run();
        if tool == "Place View" {
            // It places a view on a sheet that is open.
            press(&mut h, "Sheet");
            // New Sheet: the title block picked, the project's first.
            press(&mut h, "OK");
        }
        from_list(&mut h, panel, tool);
        if h.query_by_label(choice).is_none() {
            shut.push(format!("{tool} (in {panel}'s list): `{choice}` is not on screen"));
        }
    }
    assert!(shut.is_empty(), "a click on the row must leave the tool's choices on screen: {shut:#?}");
    // And a choice picked there is made.
    let mut h = app(BOX);
    h.state_mut().tab = Tab::Manage;
    h.run();
    from_list(&mut h, "Settings", "Project Units");
    assert!(h.state().project_units.is_some(), "Project Units opens its dialog");
    press(&mut h, "OK");
}

/// Manage > Project Language lists every language a project can be in, Vietnamese among them as it is in Settings > Language
/// (#367), and picking it puts the project in it.
#[test]
fn project_language_lists_every_project_language_and_picks_vietnamese() {
    use bimcraft_core::language::Language;
    let mut h = app(BOX);
    h.state_mut().tab = Tab::Manage;
    h.run();
    from_list(&mut h, "Settings", "Project Language");
    let missing: Vec<&str> = Language::ALL.iter().map(|l| l.label()).filter(|l| h.query_all_by_label(l).next().is_none()).collect();
    assert!(missing.is_empty(), "not in the list: {missing:?}");
    press(&mut h, "Tiếng Việt");
    assert_eq!(h.state().session.model.language, Language::Vietnamese);
}

/// Manage > Project Language lists Ukrainian too, and picking it puts the project in it.
#[test]
fn project_language_lists_every_project_language_and_picks_ukrainian() {
    use bimcraft_core::language::Language;
    let mut h = app(BOX);
    h.state_mut().tab = Tab::Manage;
    h.run();
    from_list(&mut h, "Settings", "Project Language");
    press(&mut h, "Українська");
    assert_eq!(h.state().session.model.language, Language::Ukrainian);
}

/// Manage > Project Language also lists interface-only languages (those without a project catalog yet), greyed out so users can see
/// why they are unavailable while drawings stay in English (#367).
#[test]
fn project_language_lists_interface_only_languages_greyed_out() {
    use crate::Lang;
    use bimcraft_core::language::Language;
    let mut h = app(BOX);
    h.state_mut().tab = Tab::Manage;
    h.run();
    from_list(&mut h, "Settings", "Project Language");
    let ui_only: Vec<Lang> = Lang::ALL.into_iter().filter(|l| l.project_catalog().is_none()).collect();
    assert!(!ui_only.is_empty(), "expected at least one interface-only language");
    for l in ui_only {
        let node = h.query_all_by_label(l.label()).next().unwrap_or_else(|| panic!("interface-only language missing: {}", l.label()));
        assert!(node.accesskit_node().is_disabled(), "interface-only language should be disabled: {}", l.label());
    }
    assert_eq!(h.state().session.model.language, Language::English);
}

/// UN (Project Units) at the least a window can be: the tool is in its panel's list by then, which the shortcut opens, and the
/// first frame of the tab, which draws every tool, doesn't take the request for a button that is gone the next.
#[test]
fn the_units_shortcut_gets_to_the_choices_in_the_smallest_window_too() {
    let mut h = app(BOX);
    h.set_size(vec2(crate::window::MIN_SIZE[0], crate::window::MIN_SIZE[1]));
    h.run();
    // The Manage tab takes about a hundred frames to fit its Settings panel in the smallest window (measured on CI, 2026-11-16),
    // past the harness's 32: frames until the ribbon has settled, then the list.
    shortcut(&mut h, "UN");
    for _ in 0..400 {
        h.step();
        if !h.ctx.has_requested_repaint() {
            break;
        }
    }
    assert!(h.state().project_units.is_some(), "Project Units opens its dialog");
    press(&mut h, "OK");
}

#[test]
fn a_panels_name_lists_its_tools() {
    let mut h = app(BOX);
    press(&mut h, "Build ▾");
    let lowest =
        |h: &Harness<BimApp>, name: &str| h.get_all_by_label(name).map(|n| n.rect().center()).max_by(|a, b| a.y.total_cmp(&b.y)).unwrap();
    // The list under the name, with the ribbon's own button above it.
    assert_eq!(h.get_all_by_label("Wall").count(), 2);
    let row = lowest(&h, "Wall");
    click_at(&mut h, row);
    assert!(matches!(h.state().tool, Tool::Wall(_)));
    // Its contextual tab has the ribbon now, and the list has closed.
    assert_eq!(h.query_all_by_label("Wall").count(), 0);
}

#[test]
fn a_ribbon_tab_too_wide_even_folded_scrolls_sideways_and_each_tab_keeps_its_place() {
    let mut h = app(BOX);
    h.set_size(vec2(520.0, 800.0));
    h.run();
    let window = h.ctx.content_rect().right();
    assert!(h.get_by_label("Datum ▾").rect().right() > window, "folded, Architecture is still wider than {window}");
    scroll_ribbon_right(&mut h);
    assert!(h.get_by_label("Datum ▾").rect().right() <= window, "at its end the last panel is in the window");
    // The tabs past the window's edge are out of reach at this size.
    h.state_mut().tab = crate::Tab::Manage;
    h.run();
    h.state_mut().tab = crate::Tab::Architecture;
    h.run();
    assert!(h.get_by_label("Datum ▾").rect().right() <= window, "and Architecture is where it was left");
}

#[test]
fn the_phasing_dialog_adds_renames_and_combines_phases() {
    use egui_kittest::kittest::NodeT;
    let mut h = app(BOX);
    let walls = ids(&h, "wall");
    let phases = |h: &Harness<BimApp>| h.state().session.model.phases.clone();
    shortcut(&mut h, "PH");
    // After the one picked.
    pick(&mut h, Role::Button, "Existing");
    type_into(&mut h, "Name:", "Enabling");
    press(&mut h, "Insert After");
    assert_eq!(phases(&h), ["Existing", "Enabling", "Demolition", "New Construction"]);
    // The new one is picked: renamed, it keeps the elements made in it.
    h.state_mut().session.execute("modify", &json!({"ids": [walls[0]], "params": {"Phase Created": "Enabling"}})).unwrap();
    type_into(&mut h, "Name:", "Interim");
    press(&mut h, "Rename");
    assert_eq!(phases(&h), ["Existing", "Interim", "Demolition", "New Construction"]);
    assert_eq!(param(&h, walls[0], "Phase Created"), Some(json!("Interim")));
    // Before it, and at the end.
    type_into(&mut h, "Name:", "Survey");
    press(&mut h, "Insert Before");
    type_into(&mut h, "Name:", "Handover");
    press(&mut h, "Add at End");
    assert_eq!(phases(&h), ["Existing", "Survey", "Interim", "Demolition", "New Construction", "Handover"]);
    // Combined into its neighbour, a phase leaves what was made in it there.
    pick(&mut h, Role::Button, "Interim");
    press(&mut h, "Combine with Previous");
    assert_eq!(phases(&h), ["Existing", "Survey", "Demolition", "New Construction", "Handover"]);
    assert_eq!(param(&h, walls[0], "Phase Created"), Some(json!("Survey")));
    // The first has no one before it; the last none after.
    pick(&mut h, Role::Button, "Existing");
    assert!(h.get_by_label("Combine with Previous").accesskit_node().is_disabled());
    pick(&mut h, Role::Button, "Handover");
    assert!(h.get_by_label("Combine with Next").accesskit_node().is_disabled());
    // A name the project has can't be added again.
    type_into(&mut h, "Name:", "Existing");
    assert!(h.get_by_label("Add at End").accesskit_node().is_disabled());
    press(&mut h, "Close");
}

#[test]
fn phase_filters_are_made_and_set_status_by_status_in_the_phasing_dialog() {
    use bimcraft_core::phasing::{Presentation, Status};
    let mut h = app(BOX);
    let filter = |h: &Harness<BimApp>, name: &str| h.state().session.model.phase_filters.get(name).cloned();
    shortcut(&mut h, "PH");
    press(&mut h, "Phase Filters");
    type_into(&mut h, "New filter:", "Survey Only");
    press(&mut h, "New Filter");
    let made = filter(&h, "Survey Only").unwrap();
    assert!(Status::ALL.iter().all(|s| made.of(*s) == Presentation::ByCategory), "a new one shows everything as its category does");
    // The new one is picked; each status has a drop-down.
    pick(&mut h, Role::ComboBox, "Existing");
    press(&mut h, "Overridden");
    pick(&mut h, Role::ComboBox, "Demolished");
    press(&mut h, "Not Displayed");
    let f = filter(&h, "Survey Only").unwrap();
    assert_eq!((f.existing, f.demolished, f.new), (Presentation::Overridden, Presentation::NotDisplayed, Presentation::ByCategory));
    // The ones a project starts with are listed, and a filter a view uses can't go.
    pick(&mut h, Role::ComboBox, "Phase filter:");
    press(&mut h, "Show New");
    h.state_mut().session.execute("graphics", &json!({"view": 100000, "phase_filter": "Show New"})).unwrap();
    press(&mut h, "Delete");
    assert!(filter(&h, "Show New").is_some() && h.state().status.error, "{:?}", h.state().status.text);
    pick(&mut h, Role::ComboBox, "Phase filter:");
    press(&mut h, "Survey Only");
    press(&mut h, "Delete");
    assert!(filter(&h, "Survey Only").is_none());
    press(&mut h, "Close");
}

#[test]
fn a_statuss_graphic_overrides_are_applied_as_one_command() {
    use bimcraft_core::phasing::Status;
    use egui_kittest::kittest::NodeT;
    let mut h = app(BOX);
    let over = |h: &Harness<BimApp>, s: Status| h.state().session.model.phase_overrides.get(&s).cloned().unwrap_or_default();
    let steps = h.state().session.history().len();
    shortcut(&mut h, "PH");
    press(&mut h, "Graphic Overrides");
    pick(&mut h, Role::Button, "Demolished");
    // Dashed red to begin with. The edit is a draft until Apply.
    pick(&mut h, Role::CheckBox, "Cut: Line weight");
    assert_eq!(over(&h, Status::Demolished).cut.weight, None);
    press(&mut h, "Apply Overrides");
    assert_eq!(over(&h, Status::Demolished).cut.weight, Some(Pen(10)));
    assert_eq!(over(&h, Status::Demolished).cut.dash, Some(bimcraft_core::graphics::Dash::Dashed), "the rest stays as it was");
    assert_eq!(h.state().session.history().len(), steps + 1, "one command");
    // Unticked again, the patch takes that one away and leaves the rest.
    pick(&mut h, Role::CheckBox, "Cut: Line weight");
    press(&mut h, "Apply Overrides");
    assert_eq!(over(&h, Status::Demolished).cut.weight, None);
    assert_eq!(over(&h, Status::Demolished).cut.dash, Some(bimcraft_core::graphics::Dash::Dashed));
    // A phase filter hides what it doesn't display; overrides draw, so no transparency to set.
    assert!(h.query_by_label("Transparency").is_none());
    // Another status, edited and dropped by moving on.
    pick(&mut h, Role::Button, "Temporary");
    pick(&mut h, Role::CheckBox, "Projection: Line color");
    pick(&mut h, Role::Button, "Demolished");
    pick(&mut h, Role::Button, "Temporary");
    assert!(over(&h, Status::Temporary).is_empty());
    assert!(h.get_by_label("Apply Overrides").accesskit_node().is_disabled(), "nothing to apply");
    press(&mut h, "Close");
}

#[test]
fn the_active_design_option_in_the_status_bar_is_what_new_walls_are_made_in() {
    let mut h = app(&format!("{BOX}\n{MASSING}"));
    let option = |h: &Harness<BimApp>, id: Id| param(h, id, "Design Option");
    // The main model first: a wall made there is in no option.
    let main = draw_wall(&mut h, P2(2000.0, 1500.0), P2(6000.0, 1500.0));
    assert!(!ids(&h, "wall")[..4].contains(&main), "a new wall");
    assert_eq!(option(&h, main), None);
    // The option picked is the one new walls are made in, and the view on screen shows it.
    pick(&mut h, Role::ComboBox, "Active design option:");
    press(&mut h, "Massing: Low");
    assert_eq!(h.state().active_option.as_deref(), Some("Massing: Low"));
    assert_eq!(plan_graphics(&h, 100000).options["Massing"], "Low");
    let low = draw_wall(&mut h, P2(2000.0, 3000.0), P2(6000.0, 3000.0));
    assert_eq!(option(&h, low), Some(json!("Massing: Low")));
    let look = bimcraft_core::graphics::Look::of(&h.state().session.model, 1);
    assert!(look.shows(low) && look.shows(main), "what was made in it is in the view");
    // Back to the main model: what is made now is in none.
    pick(&mut h, Role::ComboBox, "Active design option:");
    press(&mut h, "Main Model");
    let again = draw_wall(&mut h, P2(2000.0, 4500.0), P2(6000.0, 4500.0));
    assert_eq!(option(&h, again), None);
    let steps = ["Wall", "Design Options", "Wall", "Visibility/Graphics", "Wall", "Wall"];
    assert_eq!(h.state().session.history(), steps, "picking an option is no undo step, but showing it in the view is");
}

#[test]
fn what_is_drawn_in_a_view_with_a_phase_of_its_own_is_made_in_that_phase() {
    let mut h = app(BOX);
    let made = |h: &Harness<BimApp>, id: Id| param(h, id, "Phase Created");
    // A view with neither a phase nor a phase filter makes nothing phased: the first phase, no value.
    let plain = draw_wall(&mut h, P2(2000.0, 1500.0), P2(6000.0, 1500.0));
    assert_eq!(made(&h, plain), None);
    // A phase filter makes it phased; it shows the project's last phase, and walls are made in it.
    open_combo(&mut h, "Phase Filter");
    press(&mut h, "Show New");
    assert_eq!(plan_graphics(&h, 100000).phase_filter.as_deref(), Some("Show New"));
    let new = draw_wall(&mut h, P2(2000.0, 3000.0), P2(6000.0, 3000.0));
    assert_eq!(made(&h, new), Some(json!("New Construction")));
    // The first phase picked for the view: what is drawn there is made in it, which leaves no value.
    open_combo(&mut h, "Phase");
    press(&mut h, "Existing");
    assert_eq!(plan_graphics(&h, 100000).phase.as_deref(), Some("Existing"));
    let old = draw_wall(&mut h, P2(2000.0, 4500.0), P2(6000.0, 4500.0));
    assert_eq!(made(&h, old), None);
    // The last phase picked again is the view's own now, whatever the project gains after it.
    open_combo(&mut h, "Phase");
    press(&mut h, "New Construction");
    assert_eq!(plan_graphics(&h, 100000).phase.as_deref(), Some("New Construction"));
    // The filter takes the view back to no phasing; the phase stays its own.
    open_combo(&mut h, "Phase Filter");
    press(&mut h, "<None>");
    assert!(plan_graphics(&h, 100000).phase_filter.is_none());
}

#[test]
fn an_elements_phases_and_design_option_are_set_in_properties() {
    use egui_kittest::kittest::NodeT;
    let mut h = app(&format!("{BOX}\n{MASSING}"));
    let wall = ids(&h, "wall")[0];
    let shown = |h: &Harness<BimApp>, label: &str| h.get_by_role_and_label(Role::ComboBox, label).accesskit_node().value();
    click(&mut h, P2(4000.0, 0.0));
    assert_eq!(h.state().selection, [wall]);
    assert_eq!(shown(&h, "Phase Created").as_deref(), Some("Existing"), "no value is the first phase");
    open_combo(&mut h, "Phase Created");
    press(&mut h, "New Construction");
    assert_eq!(param(&h, wall, "Phase Created"), Some(json!("New Construction")));
    // Taken down in the phase it was made in: a temporary thing. None takes it back.
    open_combo(&mut h, "Phase Demolished");
    press(&mut h, "New Construction");
    assert_eq!(param(&h, wall, "Phase Demolished"), Some(json!("New Construction")));
    open_combo(&mut h, "Phase Demolished");
    press(&mut h, "<None>");
    assert_eq!(param(&h, wall, "Phase Demolished"), None);
    // Before it was made is refused, and says why.
    open_combo(&mut h, "Phase Demolished");
    press(&mut h, "Existing");
    assert!(h.state().status.error && param(&h, wall, "Phase Demolished").is_none(), "{:?}", h.state().status);
    // In an option of a set, and back in the main model.
    open_combo(&mut h, "Design Option");
    press(&mut h, "Massing: Tall");
    assert_eq!(param(&h, wall, "Design Option"), Some(json!("Massing: Tall")));
    open_combo(&mut h, "Design Option");
    press(&mut h, "Main Model");
    assert_eq!(param(&h, wall, "Design Option"), None);
    // Two walls that differ leave the field blank rather than say one of them; one pick sets both.
    click_with(&mut h, P2(8000.0, 3000.0), Modifiers::COMMAND);
    assert_eq!(h.state().selection.len(), 2);
    assert_eq!(shown(&h, "Phase Created").as_deref(), Some(""));
    open_combo(&mut h, "Phase Created");
    press(&mut h, "Existing");
    let both: Vec<Option<Value>> = h.state().selection.iter().map(|id| param(&h, *id, "Phase Created")).collect();
    assert_eq!(both, [Some(json!("Existing")), Some(json!("Existing"))]);
}

#[test]
fn the_design_options_dialog_makes_sets_and_options_and_edits_one() {
    let mut h = app(BOX);
    let walls = ids(&h, "wall");
    let set = |h: &Harness<BimApp>| h.state().session.model.option_sets.get("Massing").cloned();
    shortcut(&mut h, "DO");
    type_into(&mut h, "Name:", "Massing");
    press(&mut h, "New Set");
    assert_eq!(set(&h).map(|s| (s.options, s.primary)), Some((vec!["Option 1".to_string()], "Option 1".to_string())));
    // A second option, made the primary.
    type_into(&mut h, "Name:", "Option 2");
    press(&mut h, "Add Option");
    pick(&mut h, Role::Button, "Option 2");
    press(&mut h, "Make Primary");
    assert_eq!(set(&h).map(|s| s.primary).as_deref(), Some("Option 2"));
    // Renamed; an element in it follows.
    h.state_mut().session.execute("modify", &json!({"ids": [walls[0]], "params": {"Design Option": "Massing: Option 1"}})).unwrap();
    pick(&mut h, Role::Button, "Option 1");
    type_into(&mut h, "Name:", "Tall");
    press(&mut h, "Rename Option");
    assert_eq!(set(&h).map(|s| s.options), Some(vec!["Tall".to_string(), "Option 2".to_string()]));
    assert_eq!(param(&h, walls[0], "Design Option"), Some(json!("Massing: Tall")));
    // An option with elements in it can't go; one without can.
    pick(&mut h, Role::Button, "Tall");
    press(&mut h, "Delete Option");
    assert!(h.state().status.error && set(&h).is_some_and(|s| s.options.len() == 2), "{:?}", h.state().status.text);
    pick(&mut h, Role::Button, "Option 2 (primary)");
    type_into(&mut h, "Name:", "Low");
    press(&mut h, "Rename Option");
    // Edit Option: new elements are made in it, and the view shows it.
    pick(&mut h, Role::Button, "Tall");
    press(&mut h, "Edit Option");
    assert_eq!(h.state().active_option.as_deref(), Some("Massing: Tall"));
    assert_eq!(plan_graphics(&h, 100000).options["Massing"], "Tall");
    assert!(h.query_by_label("Active design option:").is_some(), "now there are options to pick from");
    // Accepting the primary keeps its elements, drops the others', and the set with them.
    press(&mut h, "Accept Primary");
    assert!(set(&h).is_none());
    assert!(!h.state().session.model.elements.contains_key(walls[0]), "the wall in Tall went");
    assert_eq!(h.state().active_option, None, "the active option went with its set");
    assert!(plan_graphics(&h, 100000).options.is_empty());
    press(&mut h, "Close");
}

#[test]
fn visibility_graphics_picks_the_option_a_view_shows_of_each_set_unless_a_template_does() {
    use egui_kittest::kittest::NodeT;
    let mut h = app(&format!("{BOX}\n{MASSING}"));
    shortcut(&mut h, "VV");
    press(&mut h, "Design Options");
    pick(&mut h, Role::ComboBox, "Massing");
    press(&mut h, "Low");
    // A draft until OK, as every tab's.
    assert!(plan_graphics(&h, 100000).options.is_empty());
    press(&mut h, "OK");
    assert_eq!(plan_graphics(&h, 100000).options["Massing"], "Low");
    // The primary again takes the choice away.
    shortcut(&mut h, "VV");
    press(&mut h, "Design Options");
    pick(&mut h, Role::ComboBox, "Massing");
    press(&mut h, "Primary (Tall)");
    press(&mut h, "OK");
    assert!(plan_graphics(&h, 100000).options.is_empty());
    // A template that controls the options holds them: the box is there, and can't be used.
    h.state_mut().session.execute("template", &json!({"name": "T", "from": 100000, "controls": ["options"]})).unwrap();
    h.state_mut().session.execute("graphics", &json!({"view": 100000, "template": "T"})).unwrap();
    shortcut(&mut h, "VV");
    press(&mut h, "Design Options");
    assert!(h.get_by_role_and_label(Role::ComboBox, "Massing").accesskit_node().is_disabled());
    assert!(h.query_by_label("Design Options follow view template T: change them there.").is_some());
    press(&mut h, "Cancel");
    // A project with no sets says where to make them.
    let mut h = app(BOX);
    shortcut(&mut h, "VV");
    press(&mut h, "Design Options");
    assert!(h.query_by_label("The project has no design options: Manage > Design Options makes them.").is_some());
}

#[test]
fn an_active_option_the_project_no_longer_has_is_dropped() {
    let mut h = app(&format!("{BOX}\n{MASSING}"));
    pick(&mut h, Role::ComboBox, "Active design option:");
    press(&mut h, "Massing: Low");
    assert_eq!(h.state().active_option.as_deref(), Some("Massing: Low"));
    // Undo takes the choice the view made, then the set itself.
    for _ in 0..2 {
        h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
        h.run();
    }
    assert!(h.state().session.model.option_sets.is_empty());
    assert_eq!(h.state().active_option, None);
    assert!(h.query_by_label("Active design option:").is_none(), "nothing left to pick from");
    // Walls made now are in no option.
    let wall = draw_wall(&mut h, P2(2000.0, 1500.0), P2(6000.0, 1500.0));
    assert_eq!(param(&h, wall, "Design Option"), None);
}

#[test]
fn a_view_that_does_not_show_the_active_option_says_so_and_picking_it_again_shows_it_there() {
    let mut h = app(&format!("{BOX}\n{MASSING}"));
    assert!(!h.state().active_option_unseen(), "no option active: nothing to miss");
    pick(&mut h, Role::ComboBox, "Active design option:");
    press(&mut h, "Massing: Low");
    assert!(!h.state().active_option_unseen(), "Level 1 shows it now");
    // Level 2's plan still shows the primary: what is made there in Low would not be seen.
    // By its row in the browser, whichever side of the palette's fold that lies.
    browse(&mut h, "Level 2");
    assert!(plan_graphics(&h, 100001).options.is_empty());
    assert!(h.state().active_option_unseen());
    // The same pick again shows it in the view on screen.
    pick(&mut h, Role::ComboBox, "Active design option:");
    press(&mut h, "Massing: Low");
    assert_eq!(plan_graphics(&h, 100001).options["Massing"], "Low");
    assert!(!h.state().active_option_unseen());
}

/// The value of `Phase Demolished` that element `id` holds of its own.
fn demolished(h: &Harness<BimApp>, id: Id) -> Option<Value> {
    param(h, id, "Phase Demolished")
}

#[test]
fn demolish_takes_what_is_clicked_down_in_the_views_phase_and_a_second_click_takes_it_back() {
    use bimcraft_core::phasing::{self, Status};
    let mut h = app(&format!("{BOX}\ndoor {{\"at\": [2000, 0]}}"));
    let wall = find(&h, |e| matches!(e, Element::Wall(w) if w.start == P2(0.0, 0.0)));
    let east = find(&h, |e| matches!(e, Element::Wall(w) if w.start == P2(8000.0, 0.0)));
    let door = find(&h, |e| matches!(e, Element::Door(_)));
    let steps = |h: &Harness<BimApp>| h.state().session.history().len();
    // The Modify tab has the tool, in a panel of its own.
    topmost(&mut h, "Modify");
    press(&mut h, "Demolish");
    assert_eq!(h.state().tool, Tool::Demolish);
    // A view with no phase of its own shows the project's last: the wall comes down in it, as one undo step.
    let before = steps(&h);
    click(&mut h, P2(5000.0, 0.0));
    assert_eq!(demolished(&h, wall), Some(json!("New Construction")));
    assert_eq!((steps(&h), h.state().session.history().last()), (before + 1, Some(&"Modify")));
    // The door in it is left alone: with no phase of its own, it follows its wall.
    assert_eq!(demolished(&h, door), None);
    let m = Arc::clone(&h.state().session.model);
    let last = phasing::index(&m, "New Construction").unwrap();
    assert_eq!(phasing::status(&m, &m.elements[&door], last), Some(Status::Demolished));
    // Clicking the door says why nothing happens: it goes back up with its wall.
    click(&mut h, P2(2000.0, 0.0));
    assert_eq!((demolished(&h, door), steps(&h)), (None, before + 1));
    let note = h.state().status.clone();
    assert!(!note.error && note.text.contains("Door follows its wall") && note.text.contains("New Construction"), "{note:?}");
    // A second click on the wall takes it back, and a step back puts it down again.
    click(&mut h, P2(5000.0, 0.0));
    assert_eq!((demolished(&h, wall), steps(&h)), (None, before + 2));
    h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    h.run();
    assert_eq!(demolished(&h, wall), Some(json!("New Construction")));
    // A view with a phase of its own takes things down in that one, and what comes down in another phase, in this one.
    open_combo(&mut h, "Phase");
    press(&mut h, "Demolition");
    click(&mut h, P2(8000.0, 3000.0));
    assert_eq!(demolished(&h, east), Some(json!("Demolition")));
    click(&mut h, P2(5000.0, 0.0));
    assert_eq!(demolished(&h, wall), Some(json!("Demolition")));
    click(&mut h, P2(8000.0, 3000.0));
    assert_eq!(demolished(&h, east), None);
    // The tool stays on until Esc.
    assert_eq!(h.state().tool, Tool::Demolish);
    key(&mut h, Key::Escape);
    assert_eq!(h.state().tool, Tool::Modify);
}

#[test]
fn demolish_works_in_a_section_and_in_the_3d_view_as_in_a_plan() {
    let mut h = app_at(&format!("{BOX}\nsection {{\"start\": [-1000, 3000], \"end\": [9000, 3000]}}\nsheet {{}}"), 0.05);
    let west = find(&h, |e| matches!(e, Element::Wall(w) if w.start == P2(0.0, 6000.0)));
    let south = find(&h, |e| matches!(e, Element::Wall(w) if w.start == P2(0.0, 0.0)));
    let section = ids(&h, "section")[0];
    topmost(&mut h, "Modify");
    press(&mut h, "Demolish");
    // In the section, points run along its line from its start, and up: the west wall is cut at 1000.
    browse(&mut h, "Section 1");
    assert_eq!((h.state().sheet, &h.state().tool), (Sheet::Section(section), &Tool::Demolish));
    assert!(h.query_by_label("Click an element to take it down in the view's phase; click it again to take it back.").is_some());
    click(&mut h, P2(1060.0, 1500.0));
    assert_eq!(demolished(&h, west), Some(json!("New Construction")));
    // And in the default 3D view, on the south wall's face.
    press(&mut h, "Default 3D View");
    assert_eq!((h.state().sheet, &h.state().tool), (Sheet::View3D, &Tool::Demolish));
    let at = h.state().screen3([5000.0, -100.0, 1500.0]);
    click_at(&mut h, at);
    assert_eq!(demolished(&h, south), Some(json!("New Construction")));
    // Where it can't work, on a sheet, it gives way to Modify.
    browse(&mut h, "A101 - Unnamed");
    assert_eq!(h.state().tool, Tool::Modify);
}

#[test]
fn demolish_says_so_when_what_is_clicked_holds_no_parameters_and_changes_nothing() {
    let mut h = app(&format!("{BOX}\ndimension {{\"refs\": [[0, 3000], [8000, 3000]], \"at\": [4000, -1000]}}"));
    let dimension = ids(&h, "dimension")[0];
    topmost(&mut h, "Modify");
    press(&mut h, "Demolish");
    let (model, steps) = (Arc::clone(&h.state().session.model), h.state().session.history().len());
    click(&mut h, P2(4000.0, -1000.0));
    let status = h.state().status.clone();
    assert!(status.error && status.text == "Dimension holds no parameters, so it has no phase to demolish", "{status:?}");
    assert!(Arc::ptr_eq(&model, &h.state().session.model), "the model is the one it was");
    assert_eq!(h.state().session.history().len(), steps);
    assert_eq!(ids(&h, "dimension"), [dimension]);
    // Nothing under the cursor is nothing to say.
    click(&mut h, P2(4000.0, 3000.0));
    assert!(Arc::ptr_eq(&model, &h.state().session.model));
}

#[test]
fn demolish_speaks_portuguese_and_spanish() {
    use crate::lang::Lang;
    let mut h =
        app(&format!("{BOX}\ndoor {{\"at\": [2000, 0]}}\ndimension {{\"refs\": [[0, 3000], [8000, 3000]], \"at\": [4000, -1000]}}"));
    // The wall comes down, so that the door only follows it.
    topmost(&mut h, "Modify");
    press(&mut h, "Demolish");
    click(&mut h, P2(5000.0, 0.0));
    let cases = [
        (
            Lang::Portuguese,
            "Demolir",
            "Clique num elemento para demoli-lo na fase da vista; clique de novo para desfazer.",
            "Porta acompanha a parede, que é demolida em New Construction: desfaça a demolição da parede",
            "Cota não tem parâmetros, então não tem fase a demolir",
        ),
        (
            Lang::Spanish,
            "Demoler",
            "Haga clic en un elemento para demolerlo en la fase de la vista; haga clic otra vez para deshacerlo.",
            "Puerta acompaña al muro, que se demuele en New Construction: deshaga la demolición del muro",
            "Cota no tiene parámetros, así que no tiene fase que demoler",
        ),
    ];
    for (language, button, prompt, follows, none) in cases {
        h.state_mut().lang = language;
        h.run();
        press(&mut h, button);
        assert!(h.query_by_label(prompt).is_some(), "{language:?}: the prompt");
        click(&mut h, P2(2000.0, 0.0));
        assert_eq!(h.state().status.text, follows, "{language:?}: a door that follows its wall");
        click(&mut h, P2(4000.0, -1000.0));
        assert_eq!(h.state().status.text, none, "{language:?}: a dimension");
    }
}

#[test]
fn paint_lays_a_material_on_the_face_clicked_in_3d_and_remove_paint_takes_it_off() {
    let mut h = app(BOX);
    press(&mut h, "Default 3D View");
    topmost(&mut h, "Modify");
    h.state_mut().paint_material = "Timber".into();
    press(&mut h, "Paint");
    assert_eq!(h.state().tool, Tool::Paint);
    assert!(h.query_by_label("Modify | Paint").is_some(), "its contextual tab");
    // The south wall's outer face: a wall's exterior is to the left of its start to its end, so for these walls, drawn the
    // way round they are, it's their interior.
    let wall = find(&h, |e| matches!(e, Element::Wall(w) if w.start == P2(0.0, 0.0)));
    let at = h.state().screen3([5000.0, -100.0, 1500.0]);
    click_at(&mut h, at);
    assert_eq!(field(&h, wall, "params"), json!({"Paint": {"interior": "Timber"}}));
    // Another material for the next click, over the same face; one undo step each.
    h.state_mut().paint_material = "Plaster".into();
    click_at(&mut h, at);
    assert_eq!(field(&h, wall, "params"), json!({"Paint": {"interior": "Plaster"}}));
    press(&mut h, "Remove Paint");
    assert_eq!(h.state().tool, Tool::Unpaint);
    click_at(&mut h, at);
    assert!(field(&h, wall, "params").is_null());
    // The sky has no face to paint, and says so.
    let corner = h.state().orbit.rect.min + vec2(4.0, 4.0);
    click_at(&mut h, corner);
    assert!(h.state().session.history().iter().filter(|l| **l == "Paint").count() == 3);
}

#[test]
fn pt_picks_the_paint_tool_in_3d_from_any_view_and_ks_lists_it() {
    let mut h = app(BOX);
    assert!(matches!(h.state().sheet, Sheet::Plan(_)));
    shortcut(&mut h, "PT");
    assert_eq!(h.state().tool, Tool::Paint);
    assert_eq!(h.state().sheet, Sheet::View3D, "Paint works in the 3D view: it opens it");
    key(&mut h, Key::Escape);
    shortcut(&mut h, "KS");
    assert!(h.query_by_label("PT").is_some() && h.query_by_label("Paint").is_some());
}

#[test]
fn the_materials_window_gives_a_material_a_texture_and_keeps_it_in_the_favorites_for_other_projects() {
    let file = std::env::temp_dir().join(format!("bimcraft-ui-favorites-{}.json", std::process::id()));
    let _ = std::fs::remove_file(&file);
    let mut h = app(BOX);
    h.state_mut().favorites_path = Some(file.clone());
    press(&mut h, "Manage");
    press(&mut h, "Materials");
    // Brick, with its pattern; give it a tile's, of its own size and turned.
    press(&mut h, "Brick");
    let texture = |h: &Harness<BimApp>| library(h).materials["Brick"].texture.clone();
    assert_eq!(texture(&h).map(|t| t.kind.name()), Some("brick"));
    // The form is taller than the dialog's body in this window: its field is brought into view first.
    h.get_by_role_and_label(Role::ComboBox, "Texture").scroll_to_me();
    h.run();
    pick(&mut h, Role::ComboBox, "Texture");
    press(&mut h, "Tile");
    assert_eq!(texture(&h).map(|t| t.kind.name()), Some("tile"));
    type_into(&mut h, "Tile Width", "450");
    key(&mut h, Key::Enter);
    type_into(&mut h, "Texture Angle", "45");
    key(&mut h, Key::Enter);
    let t = texture(&h).unwrap();
    assert_eq!((t.size[0], t.angle), (450.0, 45.0));
    // Typed nonsense is said, and the texture is as it was.
    type_into(&mut h, "Tile Width", "wide");
    key(&mut h, Key::Enter);
    assert!(h.state().status.error && texture(&h) == Some(t));
    // Kept in the Favorites, once, whatever it is now.
    pick(&mut h, Role::CheckBox, "Favorite Brick");
    assert!(!file.exists(), "nothing is kept before OK");
    press(&mut h, "OK");
    let kept = bimcraft_core::favorites::Favorites::read(&file).unwrap();
    assert_eq!(kept.materials["Brick"].material.texture.as_ref().map(|t| t.angle), Some(45.0));
    // And, from the Favorites window, into the project again, under another name, since it has that one.
    press(&mut h, "Favorites");
    press(&mut h, "Add to Project");
    assert_eq!(h.state().session.model.materials["Brick 2"].texture.as_ref().map(|t| t.angle), Some(45.0));
    press(&mut h, "Remove");
    assert!(bimcraft_core::favorites::Favorites::read(&file).unwrap().materials.is_empty());
    let _ = std::fs::remove_file(file);
}

/// Family Types and a few other dialogs, to look at: run with `BIMCRAFT_DIALOG_DUMP` a folder.
#[test]
fn family_types_dialog_picture() {
    let Ok(folder) = std::env::var("BIMCRAFT_DIALOG_DUMP") else { return };
    std::fs::create_dir_all(&folder).unwrap();
    let mut h = app(&format!(
        "{BOX}
component {{\"family\": \"Table\", \"type\": \"1600 x 900\", \"at\": [3000, 3000]}}"
    ));
    click(&mut h, P2(3800.0, 3000.0));
    h.set_size(vec2(1500.0, 900.0));
    h.run();
    press(&mut h, "Edit Family");
    press(&mut h, "Family Types");
    h.run();
    // A parameter picked, as a click on its name does.
    h.get_by_label("Depth").click();
    h.run();
    h.render().unwrap().save(std::path::Path::new(&folder).join("family-types.png")).unwrap();
    // Materials, the same way.
    key(&mut h, Key::Escape);
    press(&mut h, "Cancel");
    press(&mut h, "Close Family");
    press(&mut h, "Manage");
    press(&mut h, "Materials");
    h.run();
    press(&mut h, "Brick");
    h.run();
    h.render().unwrap().save(std::path::Path::new(&folder).join("materials.png")).unwrap();
    // The same, opened from the Family Editor, with the note over it.
    if let Some(d) = h.state_mut().materials_dialog.as_mut() {
        d.from_family = true;
    }
    h.run();
    h.render().unwrap().save(std::path::Path::new(&folder).join("materials-family.png")).unwrap();
    if let Some(d) = h.state_mut().materials_dialog.as_mut() {
        d.from_family = false;
    }
    h.run();
    // Settings.
    press(&mut h, "Cancel");
    press(&mut h, "File");
    press(&mut h, "Settings");
    h.run();
    h.render().unwrap().save(std::path::Path::new(&folder).join("settings.png")).unwrap();
    // Type Properties, of the table.
    press(&mut h, "Close");
    click(&mut h, P2(3800.0, 3000.0));
    press(&mut h, "Edit Type");
    h.run();
    h.render().unwrap().save(std::path::Path::new(&folder).join("type-properties.png")).unwrap();
    // Object Styles, a table that fills the dialog.
    press(&mut h, "Cancel");
    let dialog = crate::objectstyles::ObjectStylesDialog::new(&h.state().session.model);
    h.state_mut().object_styles_dialog = Some(dialog);
    h.run();
    h.render().unwrap().save(std::path::Path::new(&folder).join("object-styles.png")).unwrap();
}

#[test]
fn the_family_editor_edits_a_family_says_what_wont_build_and_starts_a_new_one_of_a_category() {
    let mut h = app(&format!("{BOX}\ncomponent {{\"family\": \"Table\", \"type\": \"1600 x 900\", \"at\": [3000, 3000]}}"));
    let table = find(&h, |e| matches!(e, Element::Component(_)));
    // Its top is drawn as an outline: click on its east edge.
    click(&mut h, P2(3800.0, 3000.0));
    assert_eq!(h.state().selection, [table]);
    h.set_size(vec2(1800.0, 900.0));
    // Laid out at the new size: the Mode panel keeps to the ribbon's right end.
    h.run();
    // Modify | Furniture's Mode panel, as Revit's.
    press(&mut h, "Edit Family");
    assert!(h.state().active_family().is_some(), "the window is open on the table's family");
    // The table's parameters, a row each: its top's Thickness, 40 mm, here the first type's, 1200 x 800.
    press(&mut h, "Family Types");
    type_into(&mut h, "Parameter Value Thickness", "55");
    press(&mut h, "OK");
    press(&mut h, "Load into Project");
    // The project has the table otherwise: its values too, as they were typed.
    press(&mut h, "Overwrite the existing version and its parameter values");
    let thickness = |h: &Harness<BimApp>| h.state().session.model.families["Table"].types["1200 x 800"]["Thickness"].clone();
    assert_eq!(thickness(&h), json!(55.0));
    // A formula naming what isn't there is refused, said in the window; the project's family is as it was.
    press(&mut h, "Family Types");
    type_into(&mut h, "Parameter Formula Thickness", "Nope + 1");
    press_near(&mut h, "Apply", "Cancel");
    assert!(h.state().status.text.is_empty(), "the window says it itself: a box over the view's corner would lie on its buttons");
    assert_eq!(h.query_all_by_label_contains("Nope").count(), 1, "the window says what's wrong, once");
    assert_eq!(h.state().session.model.families["Table"].parameters[3].formula, None);
    press(&mut h, "Cancel");
    assert!(h.state().active_family().is_some(), "Cancel closes Family Types and restores its draft");
    press(&mut h, "Close Family");
    assert!(h.state().active_family().is_none());
    // A new family of a category (File > New > Family…): its name, then OK; a door's has the opening's Width and Height.
    key(&mut h, Key::Escape);
    new_family_of(&mut h, "Door");
    type_into(&mut h, "Family name", "Cupboard Door");
    press(&mut h, "Load into Project and Close");
    let f = &h.state().session.model.families["Cupboard Door"];
    assert_eq!(f.category, bimcraft_core::family::Category::Door);
    assert!(f.parameters.iter().any(|p| p.name == "Width") && !f.forms.is_empty());
}

#[test]
fn the_family_editor_shows_a_familys_connectors_and_keeps_them() {
    let mut h = app(&format!("{BOX}\ncomponent {{\"family\": \"WC\", \"at\": [3000, 3000]}}"));
    let wc = find(&h, |e| matches!(e, Element::Component(_)));
    h.state_mut().selection = vec![wc];
    h.state_mut().tab = Tab::Context;
    h.set_size(vec2(1800.0, 900.0));
    h.run();
    // Modify | Plumbing Fixtures' Mode panel; the family document's Project Browser lists its connectors as it does its forms.
    press(&mut h, "Edit Family");
    assert!(h.query_by_label_contains("pipe · waste · out · Size 100").is_some(), "the waste outlet, its DN");
    let ed = h.state().active_family().expect("the family document");
    let waste = (0..9).map(|i| ed.connector_name(i)).find(|n| n.contains("waste")).expect("listed");
    assert!(h.query_by_label_contains("cold · in").is_some(), "the cistern's cold water");
    // Selected there, Properties show it.
    h.get_by_label(&waste).scroll_to_me();
    h.run();
    press(&mut h, &waste);
    assert!(h.state().active_family().and_then(|ed| ed.selected_connector()).is_some());
    assert!(h.query_all_by_label_contains("Connector Domain").next().is_some_and(|n| n.value().as_deref() == Some("waste")));
    // Loaded into the project, the family keeps them as they were.
    let before = h.state().session.model.families["WC"].connectors.clone();
    press(&mut h, "Load into Project");
    if h.query_by_label("Overwrite the existing version and its parameter values").is_some() {
        press(&mut h, "Overwrite the existing version and its parameter values");
    }
    assert_eq!(h.state().session.model.families["WC"].connectors, before);
    assert!(h.state().status.text.is_empty() || !h.state().status.error, "{}", h.state().status.text);
}

#[test]
fn the_door_tool_places_the_projects_single_door_of_a_family_and_the_type_selector_offers_both_kinds() {
    let mut h = app(BOX);
    tool(&mut h, "Door");
    click(&mut h, P2(2000.0, 0.0));
    let door = ids(&h, "door")[0];
    assert_eq!((field(&h, door, "family"), field(&h, door, "type")), (json!("Single Door"), json!("900 x 2100")));
    // Selected, its Type Selector lists the project's own types, then the families' as `Family: Type`.
    key(&mut h, Key::Escape);
    click(&mut h, P2(2000.0, 0.0));
    press(&mut h, "Type Selector");
    assert!(h.query_by_label("Double Door: 1500 x 2100").is_some() && h.query_by_label("Single 800 x 2100").is_some());
    // One of the project's own takes it off the family; another family's gives it that.
    press(&mut h, "Single 800 x 2100");
    assert_eq!((field(&h, door, "family"), field(&h, door, "type")), (Value::Null, json!("Single 800 x 2100")));
    press(&mut h, "Type Selector");
    press(&mut h, "Double Door: 1500 x 2100");
    assert_eq!((field(&h, door, "family"), field(&h, door, "type")), (json!("Double Door"), json!("1500 x 2100")));
    // Its Edit Type is its family type's, with a family's own parameters.
    press(&mut h, "Edit Type");
    assert!(h.query_by_label("Family:").is_some());
}

// ---------- updates ----------

/// A tool or button from the Massing tab.
fn massing(h: &mut Harness<BimApp>, label: &str) {
    press(h, "Massing");
    press(h, label);
}

#[test]
fn masses_are_clicked_out_as_a_footprint_previewed_and_finished_with_enter_or_the_first_point() {
    let mut h = app(BOX);
    massing(&mut h, "Mass");
    assert!(h.query_by_label("Modify | Create Mass").is_some());
    click(&mut h, P2(1000.0, 1000.0));
    click(&mut h, P2(5000.0, 1000.0));
    // The footprint a third corner would make, with its area.
    h.hover_at(h.state().screen(P2(5000.0, 4000.0)));
    h.run();
    assert!(painted_text(&h).contains(&"6.00 m²".to_string()), "{:?}", painted_text(&h));
    assert!(ids(&h, "mass").is_empty(), "a preview isn't an element, and nothing is made until it is finished");
    click(&mut h, P2(5000.0, 4000.0));
    click(&mut h, P2(1000.0, 4000.0));
    key(&mut h, Key::Enter);
    let first = ids(&h, "mass");
    assert_eq!(first.len(), 1);
    assert_eq!(
        (field(&h, first[0], "area_m2"), field(&h, first[0], "level"), field(&h, first[0], "top_level")),
        (json!(12.0), json!(100000), json!(100001))
    );
    assert_eq!(h.state().tool, Tool::Mass(Vec::new()), "ready for the next one");
    // Clicking back on the first point closes it too; two points make nothing.
    for p in [P2(6000.0, 1000.0), P2(7000.0, 1000.0), P2(7000.0, 2000.0), P2(6000.0, 1000.0)] {
        click(&mut h, p);
    }
    assert_eq!(ids(&h, "mass").len(), 2);
    click(&mut h, P2(6000.0, 3000.0));
    click(&mut h, P2(7000.0, 3000.0));
    key(&mut h, Key::Enter);
    assert_eq!(ids(&h, "mass").len(), 2);
    // Selected by its outline, in the plan of every level it passes through; its palette.
    key(&mut h, Key::Escape);
    key(&mut h, Key::Escape);
    click(&mut h, P2(3000.0, 1000.0));
    assert_eq!(h.state().selection, first);
    assert!(h.query_by_label("Modify | Masses").is_some());
}

#[test]
fn the_massing_tab_makes_floors_walls_a_floor_and_a_roof_from_the_selected_mass() {
    let mut h =
        app("level {\"elevation\": 6000}\nmass {\"boundary\": [[0, 0], [10000, 0], [10000, 6000], [0, 6000]], \"top_level\": \"Level 3\"}");
    let mass = ids(&h, "mass");
    // With nothing selected there's nothing to make them from.
    massing(&mut h, "Mass Floors");
    assert!(ids(&h, "floor").is_empty());
    click(&mut h, P2(5000.0, 0.0));
    assert_eq!(h.state().selection, mass);
    massing(&mut h, "Mass Floors");
    assert_eq!(ids(&h, "floor").len(), 2, "Levels 1 and 2; Level 3 is its top");
    massing(&mut h, "Wall by Face");
    assert_eq!(ids(&h, "wall").len(), 4);
    massing(&mut h, "Floor by Face");
    massing(&mut h, "Roof by Face");
    assert_eq!((ids(&h, "floor").len(), ids(&h, "roof").len()), (3, 1));
    // Each its own undo step.
    key(&mut h, Key::Escape);
    for _ in 0..4 {
        h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
        h.run();
    }
    assert_eq!((ids(&h, "floor").len(), ids(&h, "wall").len(), ids(&h, "roof").len()), (0, 0, 0));
    // Their shortcuts.
    click(&mut h, P2(5000.0, 0.0));
    shortcut(&mut h, "MF");
    assert_eq!(ids(&h, "floor").len(), 2);
    shortcut(&mut h, "WB");
    shortcut(&mut h, "FB");
    shortcut(&mut h, "RB");
    assert_eq!((ids(&h, "wall").len(), ids(&h, "floor").len(), ids(&h, "roof").len()), (4, 3, 1));
    key(&mut h, Key::Escape);
    shortcut(&mut h, "MS");
    assert_eq!(h.state().tool, Tool::Mass(Vec::new()));
}

mod adaptive_modelling;
mod align;
mod align_material;
mod annotation_crop;
mod annotation_views;
mod areas;
mod arrays;
mod asset_library;
mod asset_manager;
mod assistant;
mod autosave;
mod browser;
mod browser_delete;
mod browser_edit_family;
mod by_camera;
mod cad;
mod camera_marks;
mod camera_views;
mod canvas_overlaps;
mod central;
mod central_lifecycle;
mod chain;
mod chinese;
mod classification;
mod clipboard;
mod clouds;
mod codes;
mod column_families;
mod column_schedule;
mod component_paint;
mod connectors;
mod contour;
mod control;
mod coordinates;
mod coordination;
mod cowork;
mod creeper;
mod cursor;
mod curtain;
mod curtain_shapes;
mod dark_sheets;
mod detail_items;
mod dialog;
mod dimensions;
mod dims3d;
mod display;
mod dock;
mod dock_policy;
mod dormer_cut;
mod double_click;
mod downspout;
mod draw;
mod edit_on_sheet;
mod electrical;
mod export;
mod family_browser;
mod family_formulas;
mod fascia;
mod file_extensions;
mod fills;
mod filter;
mod filter_groups;
mod fonts;
mod framing;
mod framing_beams;
mod framing_floors;
mod framing_members;
mod framing_roofs;
mod gpu;
mod graphic_schedule;
mod graphics;
mod grid_heads;
mod groups;
mod guides;
mod gutter;
mod hardscape;
mod inspector;
mod irrigation;
mod join_roofs;
mod key_tables;
mod keynotes;
mod korean;
mod labels;
mod landscape;
mod layer_editor;
mod light_canvas;
mod lines;
mod lineweights;
mod links;
mod live_edit3d;
mod look;
mod manage_links;
mod materials;
mod membershape;
mod membertype;
mod mep;
mod minimap;
mod notes;
mod objectstyles;
mod openings_by_camera;
mod orbit_key;
mod orbit_picks;
mod orbit_selection;
mod origin;
mod override_menu;
mod own_windows;
mod panel_lists;
mod parameters;
mod parts_in_plan;
mod patterns;
mod perspective;
mod picks_in_elevations;
mod pictures;
mod plan_fineness;
mod planting;
mod plants;
mod planviews;
mod plugins;
mod popup;
mod presets;
mod printsets;
mod profile;
mod profile_align;
mod profile_pick;
mod project_tab;
mod project_templates;
mod projectinfo;
mod properties_groups;
mod publisher;
mod purge;
mod pyaddins;
mod qol;
mod railing;
mod ready_made;
mod rebar_detail;
mod reinforce;
mod renovation;
mod repeat;
mod revisions;
mod revit;
mod ribbon_fit;
mod ribbon_tabs;
mod rooms;
mod route_draw;
mod routing;
mod run_script_shortcut;
mod scale;
mod schedfields;
mod schedfilters;
mod schedgrid;
mod schedgroups;
mod schedpaper;
mod schedscope;
mod schedstyle;
mod schedule_tab;
mod scope_boxes;
mod section_box;
mod section_reference;
mod shaded_icons;
mod shape3d;
mod shared_nested;
mod sheets;
mod shortcuts_kept;
mod site;
mod site_flat;
mod site_limits;
mod site_workspace;
mod sketch;
mod sketch3d;
mod sketch_modify;
mod smallest;
mod soffit;
mod software;
mod spacemouse;
mod spots;
mod standards;
mod start;
mod starting_view;
mod status_links;
mod steel;
mod stormwater;
mod surface_tools;
mod tag_orientation;
mod tag_types;
mod templates;
mod texttypes;
mod themes;
mod title_block_labels;
mod title_block_sheets;
mod titlebar;
mod tool_views;
mod tools;
mod toposolid;
mod toposurface;
mod trackpad;
mod triad;
mod trim;
mod typed;
mod typeprops;
mod underlay;
mod unplaced_rooms;
mod vertical_tools;
mod view_controls;
mod view_house;
mod wall_shapes;
mod welcome;
mod window;
mod work_plane_based;
mod working3d;
mod workplane;

#[test]
fn a_mass_edits_its_levels_and_its_top_outline_in_its_properties_which_lofts_it() {
    let mut h =
        app("level {\"elevation\": 6000}\nmass {\"boundary\": [[0, 0], [10000, 0], [10000, 6000], [0, 6000]], \"top_level\": \"Level 3\"}");
    click(&mut h, P2(5000.0, 0.0));
    let mass = h.state().selection[0];
    assert!(h.query_by_label("Base Constraint").is_some() && h.query_by_label("Top Constraint").is_some());
    assert!(h.query_by_label("Top Outline").is_some());
    assert_eq!(field(&h, mass, "volume_m3"), json!(360.0));
    // Typed corner by corner as the footprint's are, twin for twin: 6 x 2 m in the middle.
    type_into(&mut h, "Top Outline", "2000, 2000; 8000, 2000; 8000, 4000; 2000, 4000");
    key(&mut h, Key::Enter);
    assert_eq!(field(&h, mass, "top"), json!([[2000.0, 2000.0], [8000.0, 2000.0], [8000.0, 4000.0], [2000.0, 4000.0]]));
    assert_eq!(field(&h, mass, "volume_m3"), json!(200.0));
    // Three corners blend into the four at the base. An incomplete outline still leaves the last good one in place.
    let triangle = json!([[2000.0, 2000.0], [8000.0, 2000.0], [8000.0, 4000.0]]);
    type_into(&mut h, "Top Outline", "2000, 2000; 8000, 2000; 8000, 4000");
    key(&mut h, Key::Enter);
    assert_eq!(field(&h, mass, "top"), triangle);
    type_into(&mut h, "Top Outline", "2000, 2000; 8000, 2000");
    key(&mut h, Key::Enter);
    assert!(h.state().status.error, "{}", h.state().status.text);
    assert_eq!(field(&h, mass, "top"), triangle);
    // Blank takes the loft away.
    h.get_by_label("Top Outline").focus();
    h.run();
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    key(&mut h, Key::Backspace);
    key(&mut h, Key::Enter);
    assert_eq!(field(&h, mass, "volume_m3"), json!(360.0));
    assert!(field(&h, mass, "top").is_null());
}

#[test]
fn update_to_face_makes_what_was_made_by_face_follow_the_selected_mass_again() {
    let mut h = app(&format!("{BOX}\nmass {{\"boundary\": [[0, 0], [4000, 0], [4000, 3000], [0, 3000]], \"height\": 3000}}"));
    let mass = ids(&h, "mass");
    click(&mut h, P2(4000.0, 1500.0));
    assert_eq!(h.state().selection, mass);
    massing(&mut h, "Floor by Face");
    let floor = *ids(&h, "floor").last().unwrap();
    // The mass grows; nothing follows it until Update to Face.
    h.state_mut().session.execute("modify", &json!({"id": mass[0], "boundary": [[0, 0], [5000, 0], [5000, 3000], [0, 3000]]})).unwrap();
    let area_of = |h: &mut Harness<BimApp>| {
        h.state_mut().session.execute("elements", &json!({"category": "floor"})).unwrap()["elements"]
            .as_array()
            .and_then(|a| a.iter().find(|e| e["id"] == floor).and_then(|e| e["area_m2"].as_f64()))
    };
    assert_eq!(area_of(&mut h), Some(12.0));
    massing(&mut h, "Update to Face");
    assert_eq!(area_of(&mut h), Some(15.0));
    // Its shortcut; and with nothing selected it says to select a mass.
    h.state_mut().session.execute("modify", &json!({"id": mass[0], "boundary": [[0, 0], [6000, 0], [6000, 3000], [0, 3000]]})).unwrap();
    shortcut(&mut h, "UF");
    assert_eq!(area_of(&mut h), Some(18.0));
    key(&mut h, Key::Escape);
    shortcut(&mut h, "UF");
    assert!(h.state().status.error, "{}", h.state().status.text);
}

#[test]
fn show_mass_hides_and_shows_the_masses_in_the_view_on_screen() {
    let mut h = app(&format!("{BOX}\nmass {{\"boundary\": [[0, 0], [4000, 0], [4000, 3000], [0, 3000]], \"height\": 3000}}"));
    let hidden = |h: &Harness<BimApp>, view| {
        bimcraft_core::graphics::graphics_of(&h.state().session.model, view)
            .is_some_and(|g| g.categories.get("mass").is_some_and(|o| o.hidden))
    };
    assert!(!hidden(&h, 100_000));
    massing(&mut h, "Show Mass");
    assert!(hidden(&h, 100_000) && !hidden(&h, 100_001), "Level 1's plan alone");
    // Its shortcut turns them back on; a click on the mass picks nothing while it is hidden.
    shortcut(&mut h, "MH");
    assert!(!hidden(&h, 100_000));
    click(&mut h, P2(4000.0, 1500.0));
    assert_eq!(h.state().selection, ids(&h, "mass"));
    key(&mut h, Key::Escape);
    shortcut(&mut h, "MH");
    click(&mut h, P2(4000.0, 1500.0));
    assert!(h.state().selection.is_empty(), "a hidden mass can't be picked");
    // The 3D view is a view of its own; a sheet has no graphics.
    browse(&mut h, "{3D}");
    massing(&mut h, "Show Mass");
    assert!(hidden(&h, h.state().session.model.default_3d().unwrap_or_default()));
    let mut h = app(&format!("{BOX}\nsheet {{\"name\": \"Plans\"}}"));
    browse(&mut h, "A101 - Plans");
    massing(&mut h, "Show Mass");
    assert!(h.state().status.error, "{}", h.state().status.text);
}

mod reveals;
mod ribbon_groups;
mod roof_menu;
mod sketch_ribbon;
mod structure;
mod sweep_edit;

mod updates {
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    use bimcraft_update::testing::{Fake, Scratch, release_json};
    use bimcraft_update::{Handover, LATEST_URL, State, Target, Updater, Version};

    use super::*;

    const INSTALLER: &[u8] = b"pretend this is an installer";

    /// What the stand-in for the installer's hand-over was given.
    type Handed = Arc<Mutex<Vec<(PathBuf, Option<PathBuf>)>>>;

    struct Rig {
        h: Harness<'static, BimApp>,
        net: Arc<Fake>,
        dir: Scratch,
        handed: Handed,
        /// While set, the stand-in for the install fails.
        failing: Arc<AtomicBool>,
    }

    /// The app, running 0.4.0, with an updater on a network where `tag` is the latest release (with an installer), working as it's
    /// asked; `installing` is whether this copy can be updated in place.
    fn rig(tag: &str, installing: bool) -> Rig {
        let mut h = app(BOX);
        let dir = Scratch::new("ui-updates");
        let installer_url =
            format!("https://github.com/IPedrax/BIMCraft/releases/download/{tag}/bimcraft-{}-windows-x64.msi", tag.trim_start_matches('v'));
        let net = Arc::new(Fake::default().answer(LATEST_URL, release_json(tag, Some(INSTALLER))).answer(&installer_url, INSTALLER));
        let handed: Handed = Arc::default();
        let (log, failing) = (Arc::clone(&handed), Arc::new(AtomicBool::new(false)));
        let fails = Arc::clone(&failing);
        let updater = Updater::new(net.clone(), Version::new(0, 4, 0), Some(dir.0.join("update.json")), || {})
            .inline()
            .target(installing.then_some(Target::Windows))
            .in_folder(dir.0.clone())
            .handing_over(move |job: &Handover| {
                log.lock().unwrap().push((job.file.clone(), job.project.clone()));
                if fails.load(Ordering::SeqCst) { Err("no room".to_string()) } else { Ok(()) }
            });
        h.state_mut().updates = Some(updater);
        Rig { h, net, dir, handed, failing }
    }

    impl Rig {
        fn updater(&mut self) -> &mut Updater {
            self.h.state_mut().updates.as_mut().unwrap()
        }

        /// The startup check, and the frames that take its answer.
        fn start(&mut self) {
            self.updater().check_at_startup();
            self.h.run();
        }

        fn menu(&mut self, item: &str) {
            press(&mut self.h, "File");
            self.h.get_by_label(item).click();
            self.h.run();
        }
    }

    const OFFER: &str = "BIMCraft 0.5.0 is available. You have 0.4.0.";

    #[test]
    fn a_window_without_an_updater_shows_none_of_it() {
        let mut h = app(BOX);
        assert!(h.state().updates.is_none());
        press(&mut h, "File");
        assert!(h.query_by_label("Check for Updates Now").is_none() && h.query_by_label("Check for updates at startup").is_none());
    }

    #[test]
    fn a_newer_release_is_offered_in_a_banner_and_nothing_else_changes() {
        let mut r = rig("v0.5.0", true);
        assert!(r.h.query_by_label(OFFER).is_none(), "nothing before the check comes back");
        let model = Arc::clone(&r.h.state().session.model);
        r.start();
        assert!(r.h.query_by_label(OFFER).is_some());
        for label in ["Update now", "Later", "Skip this version", "What's new"] {
            assert!(r.h.query_by_label(label).is_some(), "{label}");
        }
        assert!(r.h.query_by_label("Download").is_none(), "this copy can install it");
        assert!(Arc::ptr_eq(&model, &r.h.state().session.model) && !r.h.state().dirty(), "the project is as it was");
        assert!(r.h.state().status.text.is_empty(), "and the status box has nothing to say");
        assert_eq!(r.net.asked(), [LATEST_URL], "only the release was asked for");
    }

    #[test]
    fn later_hides_the_banner_and_skip_hides_it_for_good() {
        let mut r = rig("v0.5.0", true);
        r.start();
        press(&mut r.h, "Later");
        assert!(r.h.query_by_label(OFFER).is_none());
        r.start();
        assert!(r.h.query_by_label(OFFER).is_some(), "asked again at the next start");
        press(&mut r.h, "Skip this version");
        assert!(r.h.query_by_label(OFFER).is_none());
        r.start();
        assert!(r.h.query_by_label(OFFER).is_none(), "skipped stays skipped, and is kept in the settings file");
        assert!(r.dir.0.join("update.json").exists());
    }

    #[test]
    fn update_now_downloads_then_restart_hands_the_installer_over_and_closes() {
        let mut r = rig("v0.5.0", true);
        r.start();
        press(&mut r.h, "Update now");
        assert!(r.h.query_by_label("BIMCraft 0.5.0 is ready. It will close, update and start again.").is_some());
        assert!(r.h.query_by_label("Update now").is_none() && r.handed.lock().unwrap().is_empty(), "nothing is installed yet");
        assert!(!r.h.state().closing);
        press(&mut r.h, "Restart and install");
        let handed = r.handed.lock().unwrap().clone();
        assert_eq!(handed.len(), 1);
        assert_eq!(std::fs::read(&handed[0].0).unwrap(), INSTALLER, "what was downloaded and checked");
        assert_eq!(handed[0].1, None, "a project never saved has no file to open again");
        assert!(r.h.state().closing, "the window closes so the installer can replace the program");
        assert!(r.h.query_by_label("Restart and install").is_none(), "the banner goes once the installer is handed over");
    }

    #[test]
    fn restart_keeps_the_project_open_and_asks_about_unsaved_changes_first() {
        let mut r = rig("v0.5.0", true);
        let project = r.dir.0.join("house.bimcraft");
        assert!(r.h.state_mut().save_to(&project));
        r.h.state_mut().session.execute("wall", &json!({"points": [[0, 0], [4000, 0]]})).unwrap();
        assert!(r.h.state().dirty());
        r.start();
        press(&mut r.h, "Update now");
        press(&mut r.h, "Restart and install");
        assert!(r.h.query_by_label_contains("Save changes to").is_some(), "unsaved work is asked about, not dropped");
        assert!(r.handed.lock().unwrap().is_empty() && !r.h.state().closing);
        press(&mut r.h, "Cancel");
        assert!(r.handed.lock().unwrap().is_empty() && !r.h.state().closing, "Cancel leaves everything as it was");
        assert!(r.h.query_by_label("Restart and install").is_some(), "and the update still ready");
        press(&mut r.h, "Restart and install");
        // The Quick Access Toolbar has a Save too: the dialog's is the lower one.
        let save = r.h.get_all_by_label("Save").max_by(|a, b| a.rect().top().total_cmp(&b.rect().top())).map(|n| n.rect().center());
        click_at(&mut r.h, save.unwrap());
        assert!(!r.h.state().dirty(), "saved");
        let handed = r.handed.lock().unwrap().clone();
        assert_eq!(handed[0].1.as_deref(), Some(project.as_path()), "the project is opened again when BIMCraft starts");
        assert!(r.h.state().closing);
    }

    #[test]
    fn an_install_that_fails_says_why_and_the_update_is_ready_to_try_again() {
        let mut r = rig("v0.5.0", true);
        r.failing.store(true, Ordering::SeqCst);
        r.start();
        press(&mut r.h, "Update now");
        press(&mut r.h, "Restart and install");
        let status = r.h.state().status.clone();
        assert!(status.error && status.text == "Couldn't install the update: no room", "{status:?}");
        assert!(!r.h.state().closing, "the window stays, with the project in it");
        assert!(r.h.query_by_label("Restart and install").is_some() && r.h.query_by_label("Installing BIMCraft 0.5.0…").is_none());
        r.failing.store(false, Ordering::SeqCst);
        press(&mut r.h, "Restart and install");
        assert!(r.h.state().closing && r.handed.lock().unwrap().len() == 2, "the second try went through");
    }

    /// Frames a few milliseconds apart until `done`: for an updater on threads of its own, as in the app.
    fn wait(h: &mut Harness<'static, BimApp>, done: impl Fn(&BimApp) -> bool) {
        for _ in 0..2000 {
            h.step();
            if done(h.state()) {
                return;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("gave up waiting: {:?}", h.state().updates.as_ref().map(|u| u.state().clone()));
    }

    #[test]
    fn while_an_update_installs_the_window_says_so_and_holds_still_until_it_closes() {
        let mut r = rig("v0.5.0", true);
        // An install that waits for the test, as a slow one does, and then goes through or fails as it's told.
        let (open, gate) = std::sync::mpsc::channel::<bool>();
        let gate = Mutex::new(gate);
        let updater = Updater::new(r.net.clone(), Version::new(0, 4, 0), None, || {})
            .target(Some(Target::Windows))
            .in_folder(r.dir.0.clone())
            .handing_over(move |_| {
                let works = gate.lock().map_err(|e| e.to_string())?.recv_timeout(Duration::from_secs(20)).map_err(|e| e.to_string())?;
                if works { Ok(()) } else { Err("no room".to_string()) }
            });
        r.h.state_mut().updates = Some(updater);
        // A project that is saved, with a wall in its history that Ctrl+Z could take out: nothing is asked when the install starts.
        let bare = app(BOX).state().view_rect;
        r.h.state_mut().session.execute("wall", &json!({"points": [[0, 0], [0, 9000]]})).unwrap();
        assert!(r.h.state_mut().save_to(&r.dir.0.join("house.bimcraft")));
        r.updater().check_at_startup();
        wait(&mut r.h, |app| app.has_update_banner());
        r.h.get_by_label("Update now").click();
        wait(&mut r.h, |app| app.updates.as_ref().is_some_and(|u| matches!(u.state(), State::Ready { .. })));
        r.h.get_by_label("Restart and install").click();
        // The box has a spinner, which asks for frame after frame: `run` would never settle.
        r.h.step();
        r.h.step();
        assert!(r.h.state().installing());
        assert!(r.h.query_by_label("Installing BIMCraft 0.5.0…").is_some(), "the box says what is going on");
        assert!(r.h.query_by_label("Restart and install").is_none(), "and the banner gives way to it");
        assert_eq!(r.h.state().view_rect, bare, "leaving no empty strip of it over the views");
        // Nothing can start or change under it: a new project, an undo, the system asking to quit or to open a file, or the window's
        // close button, which would end the install half way.
        let model = Arc::clone(&r.h.state().session.model);
        let walls_now = walls(&r.h).len();
        r.h.key_press_modifiers(Modifiers::COMMAND, Key::N);
        r.h.step();
        assert!(Arc::ptr_eq(&model, &r.h.state().session.model), "Ctrl+N started a new project under the box");
        r.h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
        r.h.step();
        assert_eq!(walls(&r.h).len(), walls_now, "Ctrl+Z undid a wall under the box");
        // The system asking to quit waits in its inbox, which is not emptied meanwhile.
        let inbox: std::rc::Rc<std::cell::RefCell<Vec<crate::OsEvent>>> = Default::default();
        let queue = std::rc::Rc::clone(&inbox);
        r.h.state_mut().os_events = Some(Box::new(move || queue.borrow_mut().drain(..).collect()));
        inbox.borrow_mut().push(crate::OsEvent::Quit);
        r.h.step();
        assert_eq!(inbox.borrow().len(), 1, "the system's Quit was left for after the install");
        assert!(!r.h.state().closing && r.h.state().pending.is_none() && r.h.state().status.text.is_empty());
        r.h.input_mut().viewports.entry(egui::ViewportId::ROOT).or_default().events.push(egui::ViewportEvent::Close);
        r.h.step();
        let cancelled =
            r.h.output()
                .viewport_output
                .get(&egui::ViewportId::ROOT)
                .is_some_and(|v| v.commands.contains(&egui::ViewportCommand::CancelClose));
        assert!(cancelled && !r.h.state().closing && r.h.state().pending.is_none(), "closing the window waits for the install");
        // The install fails: the window says so, and is heard about the Quit that waited.
        open.send(false).unwrap();
        wait(&mut r.h, |app| app.closing);
        let status = r.h.state().status.clone();
        assert!(status.error && status.text == "Couldn't install the update: no room", "{status:?}");
        assert!(inbox.borrow().is_empty(), "the Quit was heard once the install was over");
    }

    #[test]
    fn a_copy_that_cannot_update_itself_is_told_and_given_the_link() {
        let mut r = rig("v0.5.0", false);
        r.start();
        assert!(r.h.query_by_label(OFFER).is_some());
        assert!(r.h.query_by_label("Update now").is_none(), "no promise it can't keep");
        // What the frame of the click asked the system to open.
        let opened = |h: &Harness<BimApp>| -> Vec<String> {
            let commands = &h.output().platform_output.commands;
            commands.iter().filter_map(|c| if let egui::OutputCommand::OpenUrl(u) = c { Some(u.url.clone()) } else { None }).collect()
        };
        let page = "https://github.com/IPedrax/BIMCraft/releases/tag/v0.5.0";
        for button in ["Download", "What's new"] {
            r.h.get_by_label(button).click();
            r.h.step();
            assert_eq!(opened(&r.h), [page], "{button} opens the release's page, which was built from its tag");
            r.h.run();
        }
        assert!(matches!(r.h.state().updates.as_ref().unwrap().state(), State::Available(_)), "it only opens the page");
        assert_eq!(r.net.asked(), [LATEST_URL], "and downloads nothing");
        for label in ["Later", "Skip this version"] {
            assert!(r.h.query_by_label(label).is_some(), "{label}");
        }
    }

    #[test]
    fn a_release_without_an_installer_is_only_told_of_even_where_it_could_be_installed() {
        let mut r = rig("v0.5.0", true);
        let net = Arc::new(Fake::default().answer(LATEST_URL, release_json("v0.5.0", None)));
        r.h.state_mut().updates =
            Some(Updater::new(net, Version::new(0, 4, 0), None, || {}).inline().target(Some(Target::Windows)).in_folder(r.dir.0.clone()));
        r.start();
        assert!(r.h.query_by_label(OFFER).is_some());
        assert!(r.h.query_by_label("Update now").is_none(), "there is nothing to download");
        assert!(r.h.query_by_label("Download").is_some(), "so the page is what it offers");
    }

    #[test]
    fn an_updater_with_nothing_to_say_takes_no_room() {
        let mut r = rig("v0.4.0", true);
        let bare = app(BOX).state().view_rect;
        r.start();
        assert!(matches!(r.h.state().updates.as_ref().unwrap().state(), State::Idle));
        assert_eq!(r.h.state().view_rect, bare, "the views sit where they do without one: no empty strip over them");
    }

    #[test]
    fn the_file_menu_checks_by_hand_and_switches_the_startup_check() {
        let mut r = rig("v0.4.0", true);
        r.menu("Check for Updates Now");
        assert_eq!(r.h.state().status.text, "BIMCraft 0.4.0 is up to date.");
        assert!(!r.h.state().status.error);
        assert!(r.h.query_by_label(OFFER).is_none());
        // Off, and it stays off for the next run.
        press(&mut r.h, "File");
        r.h.get_by_label("Check for updates at startup").click();
        r.h.run();
        assert!(!r.updater().checks_at_startup());
        let net = Arc::clone(&r.net);
        r.updater().check_at_startup();
        assert_eq!(net.asked().len(), 1, "no check at startup once it's off");
        let settings = bimcraft_update::prefs::Prefs::load(&r.dir.0.join("update.json"));
        assert!(!settings.check, "kept in the settings file");
    }

    #[test]
    fn a_failed_check_by_hand_says_so_in_the_status_box_and_one_at_startup_does_not() {
        let mut r = rig("v0.5.0", true);
        let net = Arc::new(Fake::default().fail(LATEST_URL, "offline"));
        let updater = Updater::new(net, Version::new(0, 4, 0), None, || {}).inline();
        r.h.state_mut().updates = Some(updater);
        r.start();
        assert!(r.h.state().status.text.is_empty() && r.h.query_by_label(OFFER).is_none());
        r.menu("Check for Updates Now");
        let status = r.h.state().status.clone();
        assert!(status.error && status.text.starts_with("Couldn't check for updates:") && status.text.contains("offline"), "{status:?}");
    }

    #[test]
    fn a_download_that_fails_its_check_says_why_and_the_offer_stays() {
        let mut r = rig("v0.5.0", true);
        let url = "https://github.com/IPedrax/BIMCraft/releases/download/v0.5.0/bimcraft-0.5.0-windows-x64.msi";
        let net = Arc::new(Fake::default().answer(LATEST_URL, release_json("v0.5.0", Some(INSTALLER))).answer(url, "another file"));
        let updater =
            Updater::new(net, Version::new(0, 4, 0), None, || {}).inline().target(Some(Target::Windows)).in_folder(r.dir.0.clone());
        r.h.state_mut().updates = Some(updater);
        r.start();
        press(&mut r.h, "Update now");
        let status = r.h.state().status.clone();
        assert!(status.error && status.text.starts_with("Couldn't download the update:"), "{status:?}");
        assert!(r.h.query_by_label(OFFER).is_some() && r.h.query_by_label("Update now").is_some(), "it can be tried again");
    }

    #[test]
    fn the_updater_survives_new_and_open() {
        let mut r = rig("v0.5.0", true);
        r.start();
        new_project(&mut r.h);
        assert!(r.h.state().updates.is_some() && r.h.query_by_label(OFFER).is_some(), "a new project is still in the version offered");
    }

    #[test]
    fn the_banner_and_the_menu_speak_portuguese_and_spanish() {
        use crate::lang::Lang;
        let cases = [
            (
                Lang::Portuguese,
                "O BIMCraft 0.5.0 está disponível. Você tem a versão 0.4.0.",
                ["Atualizar agora", "Depois", "Ignorar esta versão", "O que há de novo"],
                ["Verificar atualizações ao iniciar", "Verificar atualizações agora"],
                "O BIMCraft 0.5.0 está pronto. Ele vai fechar, atualizar e abrir de novo.",
                "Reiniciar e instalar",
            ),
            (
                Lang::Spanish,
                "BIMCraft 0.5.0 está disponible. Tienes la versión 0.4.0.",
                ["Actualizar ahora", "Más tarde", "Omitir esta versión", "Novedades"],
                ["Buscar actualizaciones al iniciar", "Buscar actualizaciones ahora"],
                "BIMCraft 0.5.0 está listo. Se cerrará, se actualizará y se abrirá de nuevo.",
                "Reiniciar e instalar",
            ),
        ];
        for (language, offer, buttons, menu, ready, restart) in cases {
            let mut r = rig("v0.5.0", true);
            r.h.state_mut().lang = language;
            r.start();
            assert!(r.h.query_by_label(offer).is_some(), "{language:?}: {offer}");
            for label in buttons {
                assert!(r.h.query_by_label(label).is_some(), "{language:?}: {label}");
            }
            press(&mut r.h, buttons[0]);
            assert!(r.h.query_by_label(ready).is_some(), "{language:?}: {ready}");
            assert!(r.h.query_by_label(restart).is_some(), "{language:?}: {restart}");
            press(&mut r.h, crate::lang::translated_in(language, "File").unwrap());
            for label in menu {
                assert!(r.h.query_by_label(label).is_some(), "{language:?}: {label}");
            }
        }
        // Every word the updater's windows use is in the table in both languages, however it got there.
        let words = [
            "BIMCraft {} is available. You have {}.",
            "Update now",
            "Download",
            "Later",
            "Skip this version",
            "What's new",
            "Downloading BIMCraft {}…",
            "BIMCraft {} is ready. It will close, update and start again.",
            "Restart and install",
            "Check for updates at startup",
            "Check for Updates Now",
            "BIMCraft {} is up to date.",
            "Couldn't check for updates: {}",
            "Couldn't download the update: {}",
            "Couldn't install the update: {}",
            "Installing BIMCraft {}…",
            "Couldn't save the setting: {}",
            "Downloads and checks the update; BIMCraft then closes, updates and starts again.",
            "Opens the release page on GitHub. This copy can't update itself.",
            "Asks to save first if there are unsaved changes, then closes BIMCraft, installs the update and starts it again.",
        ];
        for language in [Lang::Portuguese, Lang::Spanish] {
            for word in words {
                assert!(crate::lang::translated_in(language, word).is_some(), "{language:?} has no {word:?}");
            }
        }
    }
}

/// A right click at a point on screen.
fn right_click_at(h: &mut Harness<BimApp>, pos: Pos2) {
    h.hover_at(pos);
    h.run();
    for pressed in [true, false] {
        h.event(Event::PointerButton { pos, button: PointerButton::Secondary, pressed, modifiers: Modifiers::NONE });
    }
    h.run();
}

/// Which of `labels` a right click at `pos` offers: those the menu it opens adds to the window
/// (the navigation bar's Zoom to Fit is there anyway).
fn offered(h: &mut Harness<BimApp>, pos: Pos2, labels: &[&'static str]) -> Vec<&'static str> {
    let count = |h: &Harness<BimApp>, l: &str| h.query_all_by(|n| n.label().is_some_and(|x| x.starts_with(l))).count();
    let before: Vec<usize> = labels.iter().map(|l| count(h, l)).collect();
    right_click_at(h, pos);
    labels.iter().zip(before).filter(|(l, n)| count(h, l) > *n).map(|(l, _)| *l).collect()
}

/// The open menu's item `label` (its shortcut beside it): the one drawn last, over the view.
fn choose_item(h: &mut Harness<BimApp>, label: &str) {
    h.get_all_by(|n| n.label().is_some_and(|x| x.starts_with(label))).last().unwrap().click();
    h.run();
}

const MENU: [&str; 10] =
    ["Cancel", "Zoom to Fit", "Zoom In", "Home View", "Edit Type", "Select All Instances", "Hide Element", "Delete", "Pin", "Unpin"];

#[test]
fn a_right_click_in_a_plan_opens_a_menu_of_what_the_view_and_the_selection_can_do() {
    let mut h = app(BOX);
    // Nothing selected: the view's own items, not the selection's.
    let at = h.state().screen(P2(4000.0, 3000.0));
    assert_eq!(offered(&mut h, at, &MENU), ["Cancel", "Zoom to Fit", "Zoom In"]);
    // Zoom In zooms about the view's middle, and the menu closes.
    let before = h.state().screen(P2(0.0, 0.0));
    choose_item(&mut h, "Zoom In");
    assert_ne!(h.state().screen(P2(0.0, 0.0)), before);
    assert_eq!(h.query_all_by_label("Zoom Out").count(), 1, "the menu closed: only the navigation bar's");
    // A wall selected: Edit Type opens its type's properties.
    let south = find(&h, |e| matches!(e, Element::Wall(w) if w.start == P2(0.0, 0.0)));
    click(&mut h, P2(4000.0, 0.0));
    assert_eq!(h.state().selection, [south]);
    let at = h.state().screen(P2(4000.0, 3000.0));
    assert_eq!(
        offered(&mut h, at, &MENU),
        ["Cancel", "Zoom to Fit", "Zoom In", "Edit Type", "Select All Instances", "Hide Element", "Delete", "Pin", "Unpin"]
    );
    // Pin keeps it where it is, and the menu offers to take the pin out again.
    choose_item(&mut h, "Pin");
    assert!(h.state().session.model.is_pinned(south));
    offered(&mut h, at, &MENU);
    choose_item(&mut h, "Unpin");
    assert!(!h.state().session.model.is_pinned(south));
    choose_item(&mut h, "Edit Type");
    assert!(h.state().type_dialog.is_some(), "Type Properties is open");
    assert_eq!(h.state().selection, [south], "a right click leaves the selection as it was");
}

#[test]
fn a_family_instance_selected_offers_edit_family_on_the_right_click_as_revit_does() {
    let mut h = app("");
    h.state_mut()
        .session
        .execute("family", &json!({"name":"Adaptive panel","types":{"A":{}},"adaptive":bimcraft_core::adaptive::four_point_panel()}))
        .unwrap();
    let result = h.state_mut().session.execute("component", &json!({"family":"Adaptive panel","at":[0,0]})).unwrap();
    let id = serde_json::from_value(result["id"].clone()).unwrap();
    // Nothing selected: no family to edit.
    let at = h.state().screen(P2(4000.0, 3000.0));
    assert!(offered(&mut h, at, &["Edit Family"]).is_empty());
    key(&mut h, Key::Escape);
    // The panel selected: Edit Family opens the Family Editor on it, at its Adaptive tab.
    h.state_mut().selection = vec![id];
    h.run();
    assert_eq!(offered(&mut h, at, &["Edit Family"]), ["Edit Family"]);
    choose_item(&mut h, "Edit Family");
    assert!(h.state().active_family().is_some(), "the Family Editor is open");
    h.set_size(vec2(1800., 1000.));
    h.run();
    assert!(h.query_by_label("Load into Project").is_some(), "it opens as a family document");
    // As Revit's: the family as defined; the instance it was opened from is there to replay.
    assert_eq!(h.query_all_by_label_contains("Replaying instance").count(), 0, "it opens on the family, not on the instance");
    press(&mut h, "Replay Instance");
    assert!(h.query_all_by_label_contains("Replaying instance").count() > 0, "replayed, it shows the instance selected");
}

#[test]
fn a_wall_or_a_run_selected_offers_to_refuse_or_take_up_its_joins() {
    let mut h = app(r#"strip_footing {"points": [[0, 0], [4000, 0]]}"#);
    let footing = ids(&h, "stripfooting")[0];
    let joined = |h: &Harness<BimApp>| h.state().session.model.run_of(footing).unwrap().join;
    click(&mut h, P2(2000.0, 0.0));
    assert_eq!(h.state().selection, [footing]);
    let at = h.state().screen(P2(2000.0, 2000.0));
    let items = offered(&mut h, at, &["Disallow Join", "Allow Join"]);
    assert!(items.contains(&"Disallow Join") && items.contains(&"Allow Join"), "{items:?}");
    assert!(joined(&h));
    // Refused: the flag holds on the element, written only when it is off.
    choose_item(&mut h, "Disallow Join");
    assert!(!joined(&h), "the joins are refused");
    assert_eq!(field(&h, footing, "join"), json!(false));
    // Taken up again.
    let at = h.state().screen(P2(2000.0, 2000.0));
    offered(&mut h, at, &["Disallow Join", "Allow Join"]);
    choose_item(&mut h, "Allow Join");
    assert!(joined(&h), "the joins are back");
    assert_eq!(field(&h, footing, "join"), serde_json::Value::Null, "joining is written nowhere");
    // A wall offers it too; a room offers nothing.
    let mut h2 = app(&format!("{BOX}\nroom {{\"point\": [4000, 3000]}}"));
    click(&mut h2, P2(4000.0, 0.0));
    let at = h2.state().screen(P2(4000.0, 3000.0));
    assert!(offered(&mut h2, at, &["Disallow Join"]).contains(&"Disallow Join"));
    let room = ids(&h2, "room")[0];
    h2.state_mut().selection = vec![room];
    h2.run();
    let at = h2.state().screen(P2(4000.0, 3000.0));
    assert!(offered(&mut h2, at, &["Disallow Join", "Allow Join"]).is_empty());
}

#[test]
fn every_view_has_the_right_click_menu() {
    let mut h = app(&format!(
        "{BOX}\nsection {{\"start\": [-1000, 3000], \"end\": [9000, 3000]}}\nroom {{\"point\": [4000, 3000], \"name\": \"Hall\"}}"
    ));
    // The 3D view: Home View among its items.
    press(&mut h, "Default 3D View");
    let at = h.state().orbit.rect.center();
    assert_eq!(offered(&mut h, at, &MENU), ["Cancel", "Zoom to Fit", "Zoom In", "Home View"]);
    key(&mut h, Key::Escape);
    // A section.
    browse(&mut h, "Section 1");
    let at = h.state().screen(P2(5000.0, 1500.0));
    assert_eq!(offered(&mut h, at, &MENU), ["Cancel", "Zoom to Fit", "Zoom In"]);
    key(&mut h, Key::Escape);
    // A schedule: no zooming; its row's room selected, deleted from the menu.
    browse(&mut h, "Room Schedule");
    h.get_by_label("Hall").click();
    h.run();
    let at = h.get_by_label("Hall").rect().center();
    assert_eq!(offered(&mut h, at, &MENU), ["Cancel", "Edit Type", "Select All Instances", "Delete", "Pin", "Unpin"]);
    choose_item(&mut h, "Delete");
    assert!(ids(&h, "room").is_empty());
}

#[test]
fn a_selected_levels_ends_are_grips_in_a_section_that_drag_its_extent() {
    let mut h = app(&format!(
        "{BOX}\nsection {{\"start\": [-1000, 3000], \"end\": [9000, 3000]}}\nlevel {{\"elevation\": 1500, \"name\": \"Mezzanine\", \"extent\": [[0, 0], [4000, 6000]]}}"
    ));
    let mezz = find(&h, |e| matches!(e, Element::Level(l) if l.name == "Mezzanine"));
    browse(&mut h, "Section 1");
    click(&mut h, P2(3000.0, 1500.0));
    assert_eq!(h.state().selection, [mezz]);
    // Its far end, along the line from 5000 to 7000: the extent's east edge goes 2 m east.
    drag(&mut h, P2(5000.0, 1500.0), P2(7000.0, 1500.0));
    assert_eq!(field(&h, mezz, "extent"), json!([[0.0, 0.0], [6000.0, 6000.0]]));
    assert_eq!(h.state().selection, [mezz], "the grip took the drag, not a selection box");
    // And its near end back west.
    drag(&mut h, P2(1000.0, 1500.0), P2(500.0, 1500.0));
    assert_eq!(field(&h, mezz, "extent"), json!([[-500.0, 0.0], [6000.0, 6000.0]]));
}

#[test]
fn a_selected_levels_plane_has_a_grip_on_each_edge_in_3d_that_drags_it() {
    let mut h = app(&format!("{BOX}\nlevel {{\"elevation\": 9000, \"name\": \"Top\", \"extent\": [[0, 0], [8000, 6000]]}}"));
    let top = find(&h, |e| matches!(e, Element::Level(l) if l.name == "Top"));
    press(&mut h, "Default 3D View");
    // Its far north edge picks it.
    let at = h.state().screen3([4000.0, 6000.0, 9000.0]);
    click_at(&mut h, at);
    assert_eq!(h.state().selection, [top]);
    let before = h.state().orbit.camera;
    // The east edge's grip, dragged a metre east on the level's plane.
    let (a, b) = (h.state().screen3([8000.0, 3000.0, 9000.0]), h.state().screen3([9000.0, 3000.0, 9000.0]));
    drag_screen(&mut h, a, b, PointerButton::Primary);
    let extent = field(&h, top, "extent");
    assert!((extent[1][0].as_f64().unwrap() - 9000.0).abs() <= 10.0, "{extent}");
    assert_eq!((extent[0].clone(), extent[1][1].clone()), (json!([0.0, 0.0]), json!(6000.0)));
    assert_eq!(h.state().orbit.camera, before, "the grip took the drag, not the camera");
}

#[test]
fn run_script_tries_then_runs_in_parts_and_writes_only_when_run() {
    let mut h = app(BOX);
    let walls = ids(&h, "wall").len();
    // Manage grew past what a narrower window shows of it: wide enough for its last panel.
    h.set_size(vec2(2200.0, 900.0));
    press(&mut h, "Manage");
    press(&mut h, "Run Script");
    let field = "Commands, one a line (id {json params}; # starts a comment):";
    let script = "# two walls\nwall {\"points\": [[20000, 0], [24000, 0]]}\nwall {\"points\": [[20000, 3000], [24000, 3000]]}";
    type_into(&mut h, field, script);
    // Try: what it would make, and nothing made.
    press(&mut h, "Try");
    assert!(h.query_by_label("Would make 2, change 0 and remove 0 elements.").is_some());
    assert_eq!(ids(&h, "wall").len(), walls);
    // Run: made, as one undo step, and the dialog closes.
    press(&mut h, "Run");
    assert_eq!(ids(&h, "wall").len(), walls + 2);
    assert!(h.state().run_script.is_none());
    assert!(!h.state().status.error && h.state().status.text.starts_with("Ran 2 lines as one undo step."), "{}", h.state().status.text);
    assert_eq!(h.state().session.history().last().copied(), Some("Script"));
    // A save is a barrier: Try checks it and writes nothing; Run writes it.
    let file = std::env::temp_dir().join(format!("bimcraft-run-script-{}.bimc", std::process::id()));
    let _ = std::fs::remove_file(&file);
    press(&mut h, "Run Script");
    type_into(&mut h, field, &format!("wall {{\"points\": [[30000, 0], [34000, 0]]}}\nsave {{\"path\": {}}}", json!(file)));
    press(&mut h, "Try");
    assert!(!file.exists(), "Try writes no file");
    assert_eq!(ids(&h, "wall").len(), walls + 2);
    press(&mut h, "Run");
    assert!(file.exists(), "Run wrote the file");
    assert_eq!(ids(&h, "wall").len(), walls + 3);
    assert!(!h.state().status.error && h.state().status.text.contains("saved"), "{}", h.state().status.text);
    let _ = std::fs::remove_file(&file);
    press(&mut h, "Run Script");
    type_into(&mut h, field, "wall {\"points\": [[30000, 0], [34000, 0]]}\nnope");
    press(&mut h, "Run");
    assert_eq!(ids(&h, "wall").len(), walls + 3, "the failing part was taken back");
    assert!(h.state().run_script.as_ref().is_some_and(|d| d.said().is_some_and(|(s, error)| error && s.contains("line 2"))));
    press(&mut h, "Close");
    assert!(h.state().run_script.is_none());
}

#[test]
fn select_by_id_finds_elements_by_id_guid_or_ifc_globalid_says_what_it_missed_and_shows_them() {
    let mut h = app(&format!("{BOX}\nwall {{\"points\": [[20000, 20000], [23000, 20000]], \"level\": \"Level 2\"}}"));
    let walls = ids(&h, "wall");
    let (high, low) = (walls[4], walls[1]);
    let ifc = bimcraft_core::ifc::compress(gid(&h, low).as_u128());
    // Manage grew with Room Area Computation and Technical Standards: the ribbon folds Inquiry away in a narrower window.
    h.set_size(vec2(1800.0, 900.0));
    press(&mut h, "Manage");
    press(&mut h, "Select by ID");
    // Live: what the list finds, and what it doesn't, as it is typed.
    let list = format!("{} {ifc} 100099", gid(&h, high));
    type_into(&mut h, "IDs, GUIDs or IFC GlobalIds, as many as you like:", &list);
    assert!(h.query_by_label("Finds 2; nothing has these: 100099").is_some());
    press(&mut h, "OK");
    assert_eq!(h.state().selection, [high, low]);
    assert!(!h.state().status.error && h.state().status.text.contains("100099"), "found some: a note of the rest, no error");
    // Shown: the plan of the first one's level, zoomed in on them.
    assert_eq!(h.state().sheet, Sheet::Plan(100_001));
    h.run();
    let at = h.state().screen(P2(21500.0, 20000.0));
    assert!(h.ctx.content_rect().contains(at), "{at:?}");
    // Added to the selection, unshown: the view stays.
    press(&mut h, "Select by ID");
    type_into(&mut h, "IDs, GUIDs or IFC GlobalIds, as many as you like:", &walls[0].to_string());
    pick(&mut h, Role::CheckBox, "Add to the selection");
    pick(&mut h, Role::CheckBox, "Show: open the plan they are in, zoomed to them");
    press(&mut h, "OK");
    assert_eq!(h.state().selection, [high, low, walls[0]]);
    assert_eq!(h.state().sheet, Sheet::Plan(100_001));
    assert!(!h.state().status.error);
    // A material's id is the library's, not an element to select: it says so, and the selection stays.
    let brick = h.state().session.model.library.id(&bimcraft_core::library::Kind::Material, "Brick").unwrap();
    press(&mut h, "Select by ID");
    type_into(&mut h, "IDs, GUIDs or IFC GlobalIds, as many as you like:", &brick.to_string());
    assert!(h.query_by_label("Finds 1 in the library, not elements.").is_some());
    press(&mut h, "OK");
    assert!(h.state().status.text.contains(&format!("material Brick ({brick})")), "{}", h.state().status.text);
    assert_eq!(h.state().selection.len(), 3);
    // Nothing found: OK waits, and Cancel leaves the selection be.
    press(&mut h, "Select by ID");
    type_into(&mut h, "IDs, GUIDs or IFC GlobalIds, as many as you like:", "nowhere");
    assert!(h.query_by_label("Finds 0; nothing has these: nowhere").is_some());
    h.get_by_label("OK").click();
    h.run();
    press(&mut h, "Cancel");
    assert_eq!(h.state().selection.len(), 3);
}

#[test]
fn ids_of_selection_shows_each_ones_id_guid_and_ifc_globalid_and_copies_them() {
    let mut h = app(BOX);
    let walls = ids(&h, "wall");
    press(&mut h, "Manage");
    // Nothing selected: nothing to show.
    from_list(&mut h, "Settings", "IDs of Selection");
    assert!(h.query_by_label("Copy All").is_none());
    h.state_mut().selection = vec![walls[0], walls[2]];
    h.run();
    from_list(&mut h, "Settings", "IDs of Selection");
    let (a, b) = (gid(&h, walls[0]), gid(&h, walls[2]));
    for text in [walls[0].to_string(), a.to_string(), bimcraft_core::ifc::compress(b.as_u128()), "2 selected.".to_string()] {
        assert!(h.query_by_label(&text).is_some(), "{text}");
    }
    press(&mut h, "Copy GUIDs");
    assert_eq!(h.state().copied.as_deref(), Some(format!("{a}\n{b}").as_str()));
    press(&mut h, "Copy IDs");
    assert_eq!(h.state().copied.as_deref(), Some(format!("{}\n{}", walls[0], walls[2]).as_str()));
    press(&mut h, "Copy All");
    let all = h.state().copied.clone().unwrap();
    let lines: Vec<&str> = all.lines().collect();
    assert_eq!(lines[0], "Category\tName\tID\tGUID\tIFC GlobalId");
    assert!(lines[1].starts_with("wall\tGeneric - 200mm\t") && lines[1].contains(&a.to_string()) && lines.len() == 3, "{all}");
    assert!(h.query_by_label("Copied 2 rows, tab-separated.").is_some());
    h.get_all_by_label("Copy").next().unwrap().click();
    h.run();
    assert!(h.state().copied.as_deref().is_some_and(|c| c.starts_with(&format!("{}\t{a}\t", walls[0]))));
    press(&mut h, "Close");
    assert!(h.query_by_label("Copy All").is_none());
}

#[test]
fn plan_cache_reuses_drawings_and_invalidates_geometry_view_and_ceiling() {
    let mut s = Session::new();
    s.script(BOX).unwrap();
    let level = s.model.levels()[0].0;
    let view = bimcraft_core::render::plan(&s.model, level, 800, 600).view;
    let mut cache = crate::canvas::PlanCache::default();
    let first = cache.drawing(&s.model, level, view, false);
    let again = cache.drawing(&s.model, level, view, false);
    assert!(Arc::ptr_eq(&first, &again), "idle and pointer-only frames reuse geometry");
    let zoom = cache.drawing(&s.model, level, bimcraft_core::render::View { scale: view.scale * 2.0, ..view }, false);
    assert!(!Arc::ptr_eq(&first, &zoom));
    let ceiling = cache.drawing(&s.model, level, view, true);
    assert!(!Arc::ptr_eq(&first, &ceiling));
    s.execute("wall", &json!({"points": [[2000, 0], [2000, 6000]]})).unwrap();
    let changed = cache.drawing(&s.model, level, view, false);
    assert!(!Arc::ptr_eq(&first, &changed));
    assert_ne!(first.prims.len(), changed.prims.len());
    s.execute("undo", &json!({})).unwrap();
    let undone = cache.drawing(&s.model, level, view, false);
    assert!(!Arc::ptr_eq(&changed, &undone));
    assert_eq!(first.prims.len(), undone.prims.len());
    let other = s.model.levels()[1].0;
    let upper = cache.drawing(&s.model, other, view, false);
    assert!(!Arc::ptr_eq(&undone, &upper));
}

#[test]
fn opening_a_file_with_fields_a_newer_version_added_says_they_are_left_out() {
    let dir = tempfile::tempdir().unwrap();
    let project = dir.path().join("newer.bimcraft");
    let mut s = Session::new();
    s.execute("wall", &json!({"points": [[0, 0], [4000, 0]]})).unwrap();
    let mut v = serde_json::to_value(&*s.model).unwrap();
    v["weather"] = json!("sunny");
    v["elements"]["100002"]["finish_date"] = json!("2027-01-01");
    std::fs::write(&project, v.to_string()).unwrap();
    let mut h = app("");
    assert!(h.state_mut().open_path(&project));
    h.run();
    assert_eq!(walls(&h).len(), 1);
    let status = &h.state().status;
    assert!(!status.error && status.text.contains("newer.bimcraft opened without 2 fields"), "{}", status.text);
}

#[test]
fn the_arrows_beside_undo_and_redo_list_the_steps_by_name_and_take_back_as_many_as_picked() {
    let mut h = app("");
    h.state_mut().run("wall", json!({"points": [[0, 0], [4000, 0], [4000, 3000]]}));
    let first = h.state().session.model.elements.iter().find(|(_, e)| matches!(e, Element::Wall(_))).map(|(id, _)| *id).unwrap();
    h.state_mut().run("door", json!({"wall": first, "offset": 1500}));
    // The second wall: the first would take its door with it.
    let first = first + 1;
    h.state_mut().run("delete", json!({"ids": [first]}));
    h.run();
    press(&mut h, "Undo History");
    // Newest first: what each step made or took away.
    h.get_by_label("Delete Wall");
    h.get_by_label("Create Door");
    h.get_by_label("Create Walls");
    // Hovering a step marks it and those above it, and a click undoes them all.
    h.get_by_label("Create Door").hover();
    h.run();
    h.get_by_label("Undo 2 steps");
    press(&mut h, "Create Door");
    assert_eq!(walls(&h).len(), 2);
    assert!(h.state().session.model.elements.values().all(|e| !matches!(e, Element::Door(_))));
    press(&mut h, "Redo History");
    h.get_by_label("Create Door");
    press(&mut h, "Delete Wall");
    assert_eq!(walls(&h).len(), 1, "redone both");
    assert!(h.state().session.steps(true).is_empty());
}

#[test]
fn a_view_tabs_close_button_is_part_of_its_tab() {
    let mut h = app(BOX);
    h.state_mut().open_sheet(Sheet::View3D);
    h.run();
    let tab = h.get_all_by_label("{3D}").min_by(|a, b| a.rect().top().total_cmp(&b.rect().top())).unwrap().rect();
    let close = h.get_by_label("Close {3D}").rect();
    assert!(tab.contains_rect(close), "the × is inside the tab: {tab:?} {close:?}");
    press(&mut h, "Close {3D}");
    assert!(!h.state().views.contains(&Sheet::View3D));
}

/// Manage > Room Area Computation: the button drops the choices down, a pick sets the project's `room_area` through the
/// command, and undo puts it back.
#[test]
fn room_area_computation_is_set_from_manage_and_undone() {
    use bimcraft_core::model::RoomArea;
    let mut h = app(BOX);
    // Manage grew with Electrical Settings: the ribbon folds Room Area Computation away in a narrower window.
    h.set_size(vec2(1800.0, 900.0));
    h.state_mut().tab = Tab::Manage;
    h.run();
    assert_eq!(h.state().session.model.room_area, RoomArea::Centre);
    press(&mut h, "Room Area Computation");
    assert!(h.query_by_label("At wall centre line").is_some(), "all three choices are on screen");
    assert!(h.query_by_label("At wall finish").is_some());
    assert!(h.query_by_label("By Wall").is_some());
    press(&mut h, "At wall finish");
    assert_eq!(h.state().session.model.room_area, RoomArea::Finish);
    h.state_mut().run("undo", json!({}));
    h.run();
    assert_eq!(h.state().session.model.room_area, RoomArea::Centre);
    press(&mut h, "Room Area Computation");
    press(&mut h, "By Wall");
    assert_eq!(h.state().session.model.room_area, RoomArea::Wall);
    h.state_mut().run("undo", json!({}));
    h.run();
    assert_eq!(h.state().session.model.room_area, RoomArea::Centre);
}

#[test]
fn adaptive_family_editor_reopens_exact_failed_instance_and_keeps_valid_dependencies() {
    let mut h = app("");
    h.state_mut()
        .session
        .execute("family", &json!({"name":"Adaptive panel","types":{"A":{}},"adaptive":bimcraft_core::adaptive::four_point_panel()}))
        .unwrap();
    let p = bimcraft_core::adaptive::Placement {
        frames: [(2, bimcraft_core::adaptive::Frame::at([0., 0., 0.]))].into(),
        context: "Failed panel 7".into(),
        ..Default::default()
    };
    let result = h.state_mut().session.execute("component", &json!({"family":"Adaptive panel","at":[0,0],"adaptive":p})).unwrap();
    let id = serde_json::from_value(result["id"].clone()).unwrap();
    h.state_mut().selection = vec![id];
    h.state_mut().edit_family("Adaptive panel");
    h.set_size(vec2(1800., 1000.));
    h.run();
    assert!(h.query_by_label("Load into Project").is_some());
    press(&mut h, "Replay Instance");
    assert!(h.query_all_by_label_contains("Replaying instance").count() > 0);
    press(&mut h, "Load into Project");
    // The replayed placement is the family's preview: the project has the family otherwise.
    press(&mut h, "Overwrite the existing version");
    let Element::Component(c) = &h.state().session.model.elements[&id] else { panic!() };
    assert_eq!(c.adaptive.as_ref(), Some(&p));
    let r = h.state().session.model.component_adaptive_evaluation(c).unwrap();
    assert!(r.failed());
    assert!(r.values.contains_key("p1"));
    press(&mut h, "Close Family");
    assert!(h.state().active_family().is_none());
}

#[test]
fn adaptive_test_frames_place_where_they_are_even_on_a_raised_level() {
    let mut h = app("");
    let level = h.state().session.model.levels()[0].0;
    h.state_mut().session.execute("modify", &json!({"id": level, "elevation": 1000})).unwrap();
    h.state_mut()
        .session
        .execute("family", &json!({"name":"Adaptive panel","types":{"A":{}},"adaptive":bimcraft_core::adaptive::four_point_panel()}))
        .unwrap();
    h.set_size(vec2(1800., 1000.));
    h.state_mut().edit_family("Adaptive panel");
    h.run();
    press(&mut h, "Place Instance");
    let m = &h.state().session.model;
    let mut placed = m.elements.values().filter_map(|e| if let Element::Component(c) = e { Some(c) } else { None });
    let problem = h.state().status.text.clone();
    let c = placed.next().unwrap_or_else(|| panic!("an instance is placed: {problem:?}"));
    let f = &m.families["Adaptive panel"];
    let d = f.adaptive.as_ref().unwrap();
    let low = |pieces: Vec<bimcraft_core::family::Piece>| {
        pieces.iter().flat_map(|p| p.tris.iter().flatten()).map(|q| q[2]).fold(f64::INFINITY, f64::min)
    };
    let want = low(d.evaluate(&f.values("A", &Default::default()).unwrap(), &d.preview).pieces());
    assert!((low(m.component_pieces(c)) - want).abs() < 1e-6, "the test frames are the project's, whatever the level's elevation");
}

/// The Color dialog a swatch opens, over Visibility/Graphics' Line Graphics, in the three looks, to look at: run with
/// `BIMCRAFT_COLOUR_UI_DUMP` a folder.
#[test]
fn the_color_dialog_in_three_looks() {
    let Ok(folder) = std::env::var("BIMCRAFT_COLOUR_UI_DUMP") else { return };
    std::fs::create_dir_all(&folder).unwrap();
    for (name, dark, light_canvas) in [("light", false, false), ("dark", true, false), ("dark-ui-light-canvas", true, true)] {
        let mut h = app(BOX);
        h.ctx.set_theme(if dark { egui::ThemePreference::Dark } else { egui::ThemePreference::Light });
        h.state_mut().light_canvas = light_canvas;
        h.set_size(vec2(1600., 1000.));
        shortcut(&mut h, "VV");
        pick(&mut h, Role::Button, "Walls: Projection Lines");
        pick(&mut h, Role::CheckBox, "Projection: Line color");
        pick(&mut h, Role::Button, "Projection: Line color");
        h.run();
        h.render().unwrap().save(std::path::Path::new(&folder).join(format!("colour-{name}.png"))).unwrap();
    }
}

/// The View Range and Halftone/Underlay dialogs in the three looks, to look at: run with `BIMCRAFT_VIEW_RANGE_UI_DUMP` a folder.
#[test]
fn view_range_and_halftone_dialogs_in_three_looks() {
    let Ok(folder) = std::env::var("BIMCRAFT_VIEW_RANGE_UI_DUMP") else { return };
    std::fs::create_dir_all(&folder).unwrap();
    for (name, dark, light_canvas) in [("light", false, false), ("dark", true, false), ("dark-ui-light-canvas", true, true)] {
        let mut h = app(BOX);
        h.ctx.set_theme(if dark { egui::ThemePreference::Dark } else { egui::ThemePreference::Light });
        h.state_mut().light_canvas = light_canvas;
        h.set_size(vec2(1600., 1000.));
        h.state_mut().open_view_ranges(&[100000]);
        // Its picture's words, and what it says of planes out of order, are set in the interface's language.
        let r = serde_json::from_value(json!({"bottom": 2000})).unwrap();
        let form = crate::viewrange::RangeForm::new(&h.state().session.model, &r, crate::viewrange::Mode::Relative);
        h.state_mut().view_range_dialog.as_mut().unwrap().form = form;
        for lang in crate::lang::Lang::ALL {
            h.state_mut().lang = lang;
            h.run();
            press(&mut h, crate::lang::translated_in(lang, "Apply").unwrap_or("Apply"));
            h.render().unwrap().save(std::path::Path::new(&folder).join(format!("view-range-{name}-{}.png", lang.code()))).unwrap();
        }
        h.state_mut().lang = crate::lang::Lang::English;
        h.run();
        h.state_mut().view_range_dialog = None;
        h.state_mut().open_halftone();
        h.run();
        h.render().unwrap().save(std::path::Path::new(&folder).join(format!("halftone-{name}.png"))).unwrap();
    }
}

#[test]
fn adaptive_editor_visual_preview_in_three_looks() {
    let Ok(folder) = std::env::var("BIMCRAFT_ADAPTIVE_UI_DUMP") else { return };
    std::fs::create_dir_all(&folder).unwrap();
    for (name, dark, light_canvas) in [("light", false, false), ("dark", true, false), ("dark-ui-light-canvas", true, true)] {
        let mut h = app("");
        h.ctx.set_theme(if dark { egui::ThemePreference::Dark } else { egui::ThemePreference::Light });
        h.state_mut().light_canvas = light_canvas;
        h.state_mut()
            .session
            .execute("family", &json!({"name":"Adaptive panel","types":{"A":{}},"adaptive":bimcraft_core::adaptive::four_point_panel()}))
            .unwrap();
        h.set_size(vec2(1600., 1000.));
        h.state_mut().edit_family("Adaptive panel");
        h.run();
        h.render().unwrap().save(std::path::Path::new(&folder).join(format!("adaptive-create-{name}.png"))).unwrap();
        // Point 1 selected, so Properties shows its Revit fields.
        if let Some(ed) = h.state_mut().active_family_mut() {
            ed.modeller.selection = vec!["p1".into()];
        }
        h.run();
        h.render().unwrap().save(std::path::Path::new(&folder).join(format!("adaptive-{name}.png"))).unwrap();
        // Its OffsetZ's "=": Associate Family Parameter.
        h.get_by_label("Associate Family Parameter: OffsetZ (mm)").scroll_to_me();
        h.run();
        h.render().unwrap().save(std::path::Path::new(&folder).join(format!("adaptive-relationship-{name}.png"))).unwrap();
        press(&mut h, "Associate Family Parameter: OffsetZ (mm)");
        h.run();
        h.render().unwrap().save(std::path::Path::new(&folder).join(format!("adaptive-associate-{name}.png"))).unwrap();
    }
}

#[test]
fn a_grids_type_is_chosen_in_the_type_selector_and_edited_in_its_type_properties() {
    let mut h = app(&format!("{BOX}\ngrid {{\"start\": [0, 0], \"end\": [10000, 0], \"name\": \"1\"}}"));
    let g = ids(&h, "grid")[0];
    h.state_mut().selection = vec![g];
    h.run();
    // Its Type Selector is not empty, and picking another type switches the grid at once.
    press(&mut h, "Type Selector");
    press(&mut h, "Grid - DIN 1356");
    assert_eq!(field(&h, g, "type"), json!("Grid - DIN 1356"));
    // Edit Type opens Grid Type Properties; a value changed applies to the type.
    press(&mut h, "Edit Type");
    assert!(h.state().grid_type_dialog.is_some(), "Grid Type Properties is open");
    type_into(&mut h, "Text Size", "3.5");
    press(&mut h, "OK");
    assert_eq!(h.state().session.model.grid_types["Grid - DIN 1356"].text_size, 3.5);
    // Duplicate makes a type, which OK puts the selected grid on.
    press(&mut h, "Edit Type");
    press(&mut h, "Duplicate…");
    type_into(&mut h, "New type", "Mine");
    press(&mut h, "Create");
    press(&mut h, "OK");
    assert!(h.state().session.model.grid_types.contains_key("Mine"));
    assert_eq!(field(&h, g, "type"), json!("Mine"));
    // With the Grid tool on, the type the selector names is what a new grid gets.
    key(&mut h, Key::Escape);
    h.state_mut().tool = Tool::Grid(None);
    h.state_mut().types.insert("grid", "Grid - Compact".into());
    h.run();
    click(&mut h, P2(1000.0, 2000.0));
    click(&mut h, P2(7000.0, 2000.0));
    let grids = ids(&h, "grid");
    assert_eq!(grids.len(), 2, "the new grid");
    assert_eq!(field(&h, grids[1], "type"), json!("Grid - Compact"));
}
mod background_grid;
mod box_preview;
mod stair_display;
mod stair_tools;
mod tag_drawn;

mod extrusion_properties;
mod family_align_forms;
mod family_align_turn;
mod family_already_exists;
mod family_angles;
mod family_blend;
mod family_box_select;
mod family_canvas_clear;
mod family_category_dialog;
mod family_clipboard;
mod family_code;
mod family_curves;
mod family_cut_join;
mod family_dimensions;
mod family_document;
mod family_drag_copy;
mod family_drag_move;
mod family_draw_snaps;
mod family_draw_tools;
mod family_edges_not_hull;
mod family_elevation_lines;
mod family_exit;
mod family_find_replace;
mod family_groups;
mod family_handle_params;
mod family_handle_review;
mod family_handle_snap;
mod family_handles_3d;
mod family_hide_override;
mod family_icons;
mod family_join_lines;
mod family_labels;
mod family_manage;
mod family_measure;
mod family_model_lines;
mod family_modify;
mod family_modify_3d;
mod family_modify_3d_more;
mod family_modify_3d_refs;
mod family_nav3d;
mod family_nested_cut;
mod family_open;
mod family_origin;
mod family_ortho;
mod family_paint;
mod family_path_edges;
mod family_pin;
mod family_pivots;
mod family_properties;
mod family_reference_line;
mod family_selection;
mod family_selection_box;
mod family_shape_handles;
mod family_sketch;
mod family_sketch_dimensions;
mod family_sketch_locks;
mod family_snaps;
mod family_starter;
mod family_styles;
mod family_subcategories;
mod family_sweep_modes;
mod family_sweep_profile;
mod family_symbol_modify;
mod family_symbol_snaps;
mod family_tab_cycle;
mod family_tabs;
mod family_tabs_async;
mod family_temporary_hide;
mod family_text_box;
mod family_text_types;
mod family_title_blocks;
mod family_type_params;
mod family_typed;
mod family_types_dialog;
mod family_view_graphics;
mod family_view_picks;
mod family_views;
mod family_visibility;
mod family_windows;
mod family_witness_lines;
#[cfg(test)]
mod family_work_plane;
mod family_zoom;
mod flip_arrows;
mod fly;
mod highlight3d;
mod industrial_doors;
mod lengths;
mod multi_project;
mod nested_families;
mod plan_window;
mod preview_visibility;
mod refine3d;
mod schedule_window;
mod select_instances;
mod sheet_borders;
mod sheet_fit;

mod mode_sign;
mod panes;
mod tool_tabs;
mod topo_perf;
mod truss;
mod truss_family;
mod view3d_tools;
mod window_drag;

#[test]
fn a_3d_view_of_a_model_bigger_than_the_memory_free_says_so_plainly_and_shows_every_element() {
    let mut h = app_at(&format!("{BOX}\ndoor {{\"at\": [2000, 0]}}"), 0.05);
    press(&mut h, "Default 3D View");
    let door = find(&h, |e| matches!(e, Element::Door(_)));
    h.state_mut().orbit.heavy = Some(crate::orbit::Heavy { needs: 9_000_000_000, free: 2_000_000_000, room: 20_000_000_000 });
    h.run();
    assert!(
        h.query_by_label_contains("needs about 9.0 GB, more than the 2.0 GB free: every element is shown").is_some(),
        "the warning stands over the view"
    );
    // Nothing is left out of what the view shows or picks.
    let at = h.state().screen3([2000.0, -25.0, 1000.0]);
    click_at(&mut h, at);
    assert_eq!(h.state().selection, [door]);
}

/// The 3D view's memory note in the three looks, to look at: run with `BIMCRAFT_HEAVY_UI_DUMP` a folder.
#[test]
fn the_3d_memory_note_in_three_looks() {
    let Ok(folder) = std::env::var("BIMCRAFT_HEAVY_UI_DUMP") else { return };
    std::fs::create_dir_all(&folder).unwrap();
    for (name, dark, light_canvas) in [("light", false, false), ("dark", true, false), ("dark-ui-light-canvas", true, true)] {
        let mut h = app(&format!("{BOX}\ndoor {{\"at\": [2000, 0]}}"));
        h.ctx.set_theme(if dark { egui::ThemePreference::Dark } else { egui::ThemePreference::Light });
        h.state_mut().light_canvas = light_canvas;
        h.set_size(vec2(1600., 1000.));
        press(&mut h, "Default 3D View");
        h.state_mut().orbit.heavy = Some(crate::orbit::Heavy { needs: 9_000_000_000, free: 2_000_000_000, room: 20_000_000_000 });
        h.run();
        h.render().unwrap().save(std::path::Path::new(&folder).join(format!("heavy-{name}.png"))).unwrap();
    }
}

/// The window with a glyph our own faces haven't got — the arrow the assistant's answers are full of. The system's CJK font behind
/// ours has one, and drawing it must not disturb the letters around it: `BIMCRAFT_FALLBACK_DUMP=<folder>` writes what it draws.
#[test]
fn a_glyph_from_the_fallback_font_leaves_the_rest_of_the_text_alone() {
    let Ok(folder) = std::env::var("BIMCRAFT_FALLBACK_DUMP") else { return };
    std::fs::create_dir_all(&folder).unwrap();
    let mut s = Session::new();
    s.script(&format!("{BOX}\ndoor {{\"at\": [2000, 0]}}")).unwrap();
    s.mark_saved();
    let mut app = BimApp::new(s);
    // The window's own look: Revit's profile, with the ribbon across the top (`harness` does the same for the Rev tests).
    (app.profile, app.docking) = (crate::style::Profile::Rev, crate::dock::Docking::revit());
    let mut h = Harness::builder()
        .with_size([1452.0, 861.0])
        .with_pixels_per_point(2.0)
        .with_max_steps(32)
        .build_ui_state(|ui, app: &mut BimApp| app.show(ui), app);
    // The real system fonts, as a window has them: `assume_cjk_font` only says one exists.
    crate::lang::use_cjk_font(&h.ctx, crate::lang::cjk_fonts);
    // The assistant open, with the line whose arrow and check mark come from the fallback.
    h.state_mut().assistant.attach(Arc::new(bimcraft_assistant::testing::Fake::default()));
    h.state_mut().assistant.env = |_| None;
    shortcut(&mut h, "AI");
    let chat = h.state_mut().assistant.chat.as_mut().unwrap();
    chat.log = vec![bimcraft_assistant::Line::You("proba: \u{2192} \u{2713} \u{2248}".into())];
    h.run();
    h.render().unwrap().save(std::path::Path::new(&folder).join("fallback.png")).unwrap();
}

/// The same window at one pixel to the point, to compare against the Retina one: `BIMCRAFT_FALLBACK_DUMP=<folder>` writes it too.
#[test]
fn a_glyph_from_the_fallback_font_at_one_pixel_to_the_point() {
    let Ok(folder) = std::env::var("BIMCRAFT_FALLBACK_DUMP") else { return };
    std::fs::create_dir_all(&folder).unwrap();
    let mut s = Session::new();
    s.script(&format!("{BOX}\ndoor {{\"at\": [2000, 0]}}")).unwrap();
    s.mark_saved();
    let app = BimApp::new(s);
    let mut h = Harness::builder().with_size([1280.0, 800.0]).with_max_steps(32).build_ui_state(|ui, app: &mut BimApp| app.show(ui), app);
    crate::lang::use_cjk_font(&h.ctx, crate::lang::cjk_fonts);
    h.state_mut().assistant.attach(Arc::new(bimcraft_assistant::testing::Fake::default()));
    h.state_mut().assistant.env = |_| None;
    shortcut(&mut h, "AI");
    let chat = h.state_mut().assistant.chat.as_mut().unwrap();
    chat.log = vec![bimcraft_assistant::Line::You("proba: \u{2192} \u{2713} \u{2248}".into())];
    h.run();
    h.render().unwrap().save(std::path::Path::new(&folder).join("fallback-1x.png")).unwrap();
}
/// A formula of an older file says what its numbers are, and one press puts it in the project's units.
#[test]
fn an_older_formula_is_put_in_the_projects_units_by_a_button() {
    let mut h = app(r#"units {"length": "ft-in"}
        schedule {"name": "Old", "category": "rooms", "fields": ["Name", {"name": "People", "formula": "Area / 150"}]}"#);
    let id = ids(&h, "schedule")[0];
    // As a file from before formulas had units holds it.
    let mut m = (*h.state().session.model).clone();
    if let Some(Element::Schedule(sc)) = m.elements.get_mut(id) {
        sc.fields[1].units = None;
    }
    h.state_mut().session.reset(m, None);
    h.state_mut().open_sheet(Sheet::Table(id));
    h.run();
    h.get_by_label("Edit Fields").click_accesskit();
    h.run();
    pick(&mut h, Role::Button, "People");
    assert!(h.query_by_label("An older formula, worked out in mm, m² and m³").is_some());
    press(&mut h, "Use Project Units");
    assert!(h.query_by_label("Numbers without a unit are in ft, ft² and ft³").is_some());
    let Some(Element::Schedule(sc)) = h.state().session.model.elements.get(id) else { panic!("the schedule") };
    assert_eq!(sc.fields[1].units, Some(bimcraft_core::schedule::reckon::FormulaUnits::of(&h.state().session.model)));
}

#[test]
fn the_window_at_a_retina_scale() {
    let Ok(folder) = std::env::var("BIMCRAFT_RETINA_DUMP") else { return };
    std::fs::create_dir_all(&folder).unwrap();
    let mut s = Session::new();
    s.script(&format!("{BOX}\ndoor {{\"at\": [2000, 0]}}")).unwrap();
    s.mark_saved();
    let app = BimApp::new(s);
    let mut h = Harness::builder()
        .with_size([1280.0, 800.0])
        .with_pixels_per_point(2.0)
        .with_max_steps(32)
        .build_ui_state(|ui, app: &mut BimApp| app.show(ui), app);
    // The window's own font path: the system's CJK fonts put behind ours (`assume_cjk_font` only says one exists, which is why a
    // test has never seen what a machine with real ones draws).
    crate::lang::use_cjk_font(&h.ctx, crate::lang::cjk_fonts);
    h.run();
    h.render().unwrap().save(std::path::Path::new(&folder).join("retina.png")).unwrap();
}

/// A floor 6 m by 4 m of 2x8 joists, framed 16" apart with its joists running north.
fn framed_floor() -> (Harness<'static, BimApp>, Id) {
    let script = r#"type {"category": "floor", "name": "2x8 Floor", "layers": [{"function": "substrate", "material": "Timber", "thickness": 18}, {"function": "structure", "material": "Timber", "thickness": 184}]}
type {"category": "framing", "name": "Joists", "spacing": 406.4}
floor {"boundary": [[0,0],[6000,0],[6000,4000],[0,4000]], "type": "2x8 Floor"}"#;
    let mut h = wide(script);
    let floor = find(&h, |e| matches!(e, Element::Floor(_)));
    h.state_mut().session.execute("frame", &json!({"id": floor, "type": "Joists", "angle": 90})).unwrap();
    h.run();
    (h, floor)
}

#[test]
fn framing_callout_takes_two_clicks_across_a_framed_floor_or_one_spot_twice_for_the_field() {
    let (mut h, floor) = framed_floor();
    press(&mut h, "Annotate");
    press_in_panel(&mut h, "Tag", "Framing Callout");
    assert_eq!(h.state().tool, Tool::FramingCallout(None));
    // A line drawn across the joists: its two clicks are its ends.
    click(&mut h, P2(1000.0, 2000.0));
    assert!(matches!(h.state().tool, Tool::FramingCallout(Some((id, _))) if id == floor), "it starts on the floor");
    click(&mut h, P2(4000.0, 2000.0));
    let tags = ids(&h, "tag");
    assert_eq!(tags.len(), 1);
    assert_eq!(field(&h, tags[0], "span"), json!([[1000.0, 2000.0], [4000.0, 2000.0]]));
    assert_eq!(field(&h, tags[0], "text"), json!("38x184 JOISTS @ 406 O.C."));
    // The same spot twice: across the whole field, as the command lays it.
    click(&mut h, P2(3000.0, 1000.0));
    click(&mut h, P2(3000.0, 1000.0));
    let tags = ids(&h, "tag");
    assert_eq!(tags.len(), 2);
    let span = field(&h, tags[1], "span");
    let (a, b) = (span[0][0].as_f64().unwrap(), span[1][0].as_f64().unwrap());
    assert!(a.min(b) < 100.0 && a.max(b) > 5900.0, "from the first joist to the last: {span}");
    // Off the floor, nothing starts.
    click(&mut h, P2(-3000.0, -3000.0));
    assert_eq!(h.state().tool, Tool::FramingCallout(None));
}

#[test]
fn escape_after_a_framing_callouts_first_click_drops_the_line_and_keeps_the_tool_as_revit_does() {
    let (mut h, floor) = framed_floor();
    press(&mut h, "Annotate");
    press_in_panel(&mut h, "Tag", "Framing Callout");
    click(&mut h, P2(1000.0, 2000.0));
    assert!(matches!(h.state().tool, Tool::FramingCallout(Some((id, _))) if id == floor), "it starts on the floor");
    // The first Esc drops the line begun, as Section, Grid and Measure do.
    key(&mut h, Key::Escape);
    assert_eq!(h.state().tool, Tool::FramingCallout(None), "the tool stays");
    assert!(ids(&h, "tag").is_empty(), "no callout was made");
    // The second leaves it.
    key(&mut h, Key::Escape);
    assert!(!matches!(h.state().tool, Tool::FramingCallout(_)), "{:?}", h.state().tool);
}

/// Whether the window draws `text` on the canvas now.
fn paints(h: &Harness<BimApp>, text: &str) -> bool {
    fn holds(shape: &egui::Shape, text: &str) -> bool {
        match shape {
            egui::Shape::Vec(shapes) => shapes.iter().any(|s| holds(s, text)),
            egui::Shape::Text(t) => t.galley.text() == text,
            _ => false,
        }
    }
    h.output().shapes.iter().any(|s| holds(&s.shape, text))
}

#[test]
fn a_framing_callout_shows_what_it_would_read_before_its_second_click_and_a_tag_before_its_first() {
    let (mut h, floor) = framed_floor();
    let joist = {
        let f = bimcraft_core::framing::tags::framing(&h.state().session.model, floor).unwrap();
        let joist = f.members.iter().find(|m| m.role == bimcraft_core::framing::Role::Joist).unwrap();
        bimcraft_core::geom::centroid(&f.ring(joist))
    };
    press(&mut h, "Annotate");
    press_in_panel(&mut h, "Tag", "Framing Callout");
    click(&mut h, P2(1000.0, 2000.0));
    let at = h.state().screen(P2(4000.0, 2000.0));
    h.hover_at(at);
    h.run();
    assert!(paints(&h, "38x184 JOISTS @ 406 O.C."), "the callout a click would make");
    assert!(ids(&h, "tag").is_empty(), "nothing made yet");
    key(&mut h, Key::Escape);
    key(&mut h, Key::Escape);
    press_in_panel(&mut h, "Tag", "Framing Tag");
    let at = h.state().screen(joist);
    h.hover_at(at);
    h.run();
    assert!(paints(&h, "38x184"), "the member a click would tag");
    // Between two joists there is none, and a click says so.
    click(&mut h, joist + P2(203.0, 0.0));
    assert!(ids(&h, "tag").is_empty());
    assert!(h.state().status.text.contains("No framing member here"), "{}", h.state().status.text);
}

#[test]
fn framing_a_type_with_no_structure_layer_says_what_to_tick() {
    let mut h = wide(r#"floor {"boundary": [[0,0],[6000,0],[6000,4000],[0,4000]]}"#);
    let floor = find(&h, |e| matches!(e, Element::Floor(_)));
    h.state_mut().selection = vec![floor];
    h.state_mut().frame_selection(None);
    h.run();
    let said = h.state().status.text.clone();
    assert!(said.contains("Edit Type") && said.contains("Framed") && !said.contains("layers}"), "{said}");
    assert!(field(&h, floor, "framing").is_null());
}

#[test]
fn framing_tag_tags_the_member_clicked() {
    let (mut h, floor) = framed_floor();
    let (key, at) = {
        let f = bimcraft_core::framing::tags::framing(&h.state().session.model, floor).unwrap();
        let joist = f.members.iter().find(|m| m.role == bimcraft_core::framing::Role::Joist).unwrap();
        (joist.key.clone(), bimcraft_core::geom::centroid(&f.ring(joist)))
    };
    press(&mut h, "Annotate");
    press_in_panel(&mut h, "Tag", "Framing Tag");
    click(&mut h, at);
    let tags = ids(&h, "tag");
    assert_eq!(tags.len(), 1, "a tag on the joist");
    assert_eq!(field(&h, tags[0], "member"), json!(key));
    assert_eq!(field(&h, tags[0], "text"), json!("38x184"));
}

/// A wall 1200 mm thick along y = 0, running east so its exterior is north: stone 300, sheathing 200, studs 500 (its core)
/// and board 200; its exterior face at y 600, the studs from y 100 down to y -400. A grid along y = 3000.
const STUD_WALL: &str = r#"type {"category": "wall", "name": "Thick studs", "layers": [{"function": "finish", "thickness": 300}, {"function": "substrate", "thickness": 200}, {"function": "structure", "thickness": 500}, {"function": "finish", "thickness": 200}]}
wall {"points": [[0, 0], [8000, 0]], "type": "Thick studs"}
grid {"start": [-1000, 3000], "end": [9000, 3000]}"#;

#[test]
fn a_dimension_picked_over_a_wall_measures_to_the_line_prefer_names() {
    let mut h = app(STUD_WALL);
    press(&mut h, "Annotate");
    press(&mut h, "Aligned");
    assert!(h.query_by_label("Prefer:").is_some(), "the Options Bar has Prefer");
    assert_eq!(h.state().dim_prefer, bimcraft_core::dims::Prefer::CoreFaces, "it starts on the framing");
    h.state_mut().dim_prefer = bimcraft_core::dims::Prefer::WallCentrelines;
    // Over the wall, between its lines: its centre line, to the grid.
    click(&mut h, P2(4000.0, 200.0));
    click(&mut h, P2(4000.0, 3000.0));
    click(&mut h, P2(2000.0, 1500.0));
    let dims = ids(&h, "dimension");
    assert_eq!(field(&h, dims[0], "values"), json!([3000.0]));
    // Faces of core: the studs' exterior face, the nearer of the core's two.
    h.state_mut().dim_prefer = bimcraft_core::dims::Prefer::CoreFaces;
    click(&mut h, P2(4000.0, 200.0));
    click(&mut h, P2(4000.0, 3000.0));
    click(&mut h, P2(3000.0, 1500.0));
    let dims = ids(&h, "dimension");
    assert_eq!(field(&h, dims[1], "values"), json!([2900.0]));
    assert_eq!(field(&h, dims[1], "refs")[0]["face"], json!("core-left"));
}

#[test]
fn tab_over_a_wall_steps_through_its_core_and_layer_lines() {
    use bimcraft_core::model::Face;
    let mut h = app(STUD_WALL);
    press(&mut h, "Annotate");
    press(&mut h, "Aligned");
    hover(&mut h, P2(4000.0, 200.0));
    let mut seen = Vec::new();
    for _ in 0..12 {
        key(&mut h, Key::Tab);
        if let Some((_, r)) = h.state().dimension_reference_hover {
            seen.push(r.face);
        }
    }
    // The core's face, which Prefer names, is lit before Tab, so the first Tab goes to the nearest of the rest.
    assert_eq!(h.state().dimension_reference_preview.map(|r| r.face), Some(Face::CoreLeft));
    assert!(matches!(seen.first(), Some(Face::Centre | Face::Layer(_))), "{seen:?}");
    for f in [Face::Left, Face::Right, Face::CoreLeft, Face::CoreRight, Face::CoreCentre] {
        assert!(seen.contains(&f), "{f:?} in {seen:?}");
    }
    assert!(seen.iter().any(|f| matches!(f, Face::Layer(_))), "a layer's line in {seen:?}");
}

/// What the Dimension tool's Prefer looks like, for a person to look at: `BIMCRAFT_PREFER_DUMP=<folder>` writes the wall with
/// the core's face Tab reached lit, and Prefer's list open, in both profiles and the three looks.
#[test]
fn prefer_screenshots() {
    let Ok(folder) = std::env::var("BIMCRAFT_PREFER_DUMP") else { return };
    std::fs::create_dir_all(&folder).unwrap();
    type Build = fn(&str) -> Harness<'static, BimApp>;
    let builds: [(&str, Build); 2] = [("rev", app), ("bimcraft", bimcraft)];
    for (profile, build) in builds {
        for (look, dark, light_canvas) in [("light", false, false), ("dark", true, false), ("dark-light-canvas", true, true)] {
            let mut h = build(STUD_WALL);
            h.set_size(vec2(1600.0, 900.0));
            h.ctx.set_theme(if dark { egui::Theme::Dark } else { egui::Theme::Light });
            h.state_mut().light_canvas = light_canvas;
            h.state_mut().dim_prefer = bimcraft_core::dims::Prefer::CoreFaces;
            h.state_mut().set_tool(Tool::Dimension(DimMode::Aligned, Vec::new()));
            h.run();
            hover(&mut h, P2(4000.0, -100.0));
            h.run();
            h.render().unwrap().save(std::path::Path::new(&folder).join(format!("prefer-{profile}-{look}-hover.png"))).unwrap();
            h.get_by_role_and_label(egui::accesskit::Role::ComboBox, "Prefer:").click();
            h.run();
            h.render().unwrap().save(std::path::Path::new(&folder).join(format!("prefer-{profile}-{look}-list.png"))).unwrap();
        }
    }
}

#[test]
fn a_door_taken_down_with_demolish_is_replaced_by_one_placed_where_it_was() {
    let mut h = app(&format!("{BOX}\ndoor {{\"at\": [2000, 0]}}"));
    let old = find(&h, |e| matches!(e, Element::Door(_)));
    open_combo(&mut h, "Phase");
    press(&mut h, "New Construction");
    shortcut(&mut h, "DW");
    let steps = h.state().session.history().len();
    click(&mut h, P2(2000.0, 0.0));
    assert_eq!((demolished(&h, old), h.state().session.history().len()), (Some(json!("New Construction")), steps + 1));
    key(&mut h, Key::Escape);
    shortcut(&mut h, "DR");
    click(&mut h, P2(2000.0, 0.0));
    let doors = ids(&h, "door");
    assert_eq!(doors.len(), 2, "{:?}", h.state().status);
    let new = doors[1];
    assert_eq!(param(&h, new, "Phase Created"), Some(json!("New Construction")));
    // Where the old one stands, a door can't go in its place.
    key(&mut h, Key::Escape);
    open_combo(&mut h, "Phase");
    press(&mut h, "Existing");
    shortcut(&mut h, "DR");
    click(&mut h, P2(2000.0, 0.0));
    assert_eq!(ids(&h, "door").len(), 2);
    let status = h.state().status.clone();
    assert!(status.error && status.text.contains("overlap"), "{status:?}");
}

/// Edit Slopes: an edge clicked slopes as the Options Bar says, one that slopes is picked, and clicked again stops.
#[test]
fn edit_slopes_makes_a_vault_of_a_ceiling_and_takes_a_slope_off_again() {
    let ceiling = r#"ceiling {"boundary": [[500, 500], [7500, 500], [7500, 5500], [500, 5500]], "offset": 2400}"#;
    let mut h = app(&format!("{BOX}\n{ceiling}"));
    let c = ids(&h, "ceiling")[0];
    h.state_mut().open_sheet(Sheet::Ceiling(100000));
    h.run();
    click(&mut h, P2(500.0, 3000.0));
    assert_eq!(h.state().selection, vec![c]);
    // From the ribbon, or from its right-click menu.
    press(&mut h, "Edit Slopes");
    assert_eq!(h.state().tool, Tool::CeilingSlopes(None));
    assert!(!h.state().context_items().iter().flatten().any(|i| i.action == Action::EditSlopes), "it is on already");
    press(&mut h, "Finish");
    assert_eq!((&h.state().tool, h.state().selection.as_slice()), (&Tool::Modify, &[c][..]), "Finish leaves it, the ceiling selected");
    assert!(h.state().context_items().iter().flatten().any(|i| i.action == Action::EditSlopes && i.enabled));
    h.state_mut().act(Action::EditSlopes);
    h.run();
    assert_eq!(h.state().tool, Tool::CeilingSlopes(None));
    // The first click works: the slope is there to begin with.
    click(&mut h, P2(3000.0, 500.0));
    assert_eq!(field(&h, c, "slopes"), json!([30.0, 0.0, 0.0, 0.0]), "{}", h.state().status.text);
    click(&mut h, P2(3000.0, 5500.0));
    assert_eq!(field(&h, c, "slopes"), json!([30.0, 0.0, 30.0, 0.0]));
    assert_eq!((h.state().selection.as_slice(), &h.state().tool), (&[c][..], &Tool::CeilingSlopes(Some(2))), "it stays selected");
    assert!(painted(&h).iter().filter(|s| *s == "30°").count() >= 2, "each slope is written by its edge");
    // The picked edge's slope, typed as a pitch.
    type_into(&mut h, "Slope:", "12/12");
    h.key_press(egui::Key::Enter);
    h.run();
    assert_eq!(field(&h, c, "slopes"), json!([30.0, 0.0, 45.0, 0.0]), "{}", h.state().status.text);
    type_into(&mut h, "Flat Top At:", "3000");
    h.key_press(egui::Key::Enter);
    h.run();
    assert_eq!((field(&h, c, "flat_at"), field(&h, c, "peak")), (json!(3000.0), json!(3000.0)), "{}", h.state().status.text);
    assert_eq!(h.state().ceiling_slopes.flat, "3000 mm", "with its unit, as Peak Height beside it");
    // Picked, the other edge shows its slope; clicked again, it stops sloping.
    click(&mut h, P2(3000.0, 500.0));
    assert_eq!((&h.state().tool, h.state().ceiling_slopes.slope.as_str()), (&Tool::CeilingSlopes(Some(0)), "30°"));
    click(&mut h, P2(3000.0, 500.0));
    assert_eq!(field(&h, c, "slopes"), json!([0.0, 0.0, 45.0, 0.0]));
    press(&mut h, "Slope All Edges");
    assert_eq!(field(&h, c, "slopes"), json!([30.0, 30.0, 30.0, 30.0]));
    press(&mut h, "Make Level");
    assert_eq!((field(&h, c, "slopes"), field(&h, c, "flat_at")), (Value::Null, Value::Null));
}

#[test]
fn a_sloped_ceiling_of_tiles_says_its_grid_is_not_drawn() {
    let mut h = app(BOX);
    let s = &mut h.state_mut().session;
    let square = json!([[0, 0], [6000, 0], [6000, 4000], [0, 4000]]);
    s.execute("type", &json!({"category": "ceiling", "name": "Tiles", "thickness": 20, "grid": 600})).unwrap();
    let c = s.execute("ceiling", &json!({"boundary": square, "type": "Tiles"})).unwrap()["id"].as_u64().unwrap();
    h.state_mut().selection = vec![c];
    h.run();
    assert!(h.query_by_label("Tile Grid Drawn").is_none());
    h.state_mut().session.execute("modify", &json!({"id": c, "slopes": [30, 0, 30, 0]})).unwrap();
    h.run();
    h.get_by_label("Tile Grid Drawn");
}

/// The slopes' labels of a tray whose slopes are too narrow for them stand on its flat top, off the line round it.
#[test]
fn edit_slopes_letters_a_narrow_slope_on_the_flat_top() {
    let tray =
        r#"ceiling {"boundary": [[500, 500], [7500, 500], [7500, 5500], [500, 5500]], "offset": 2400, "slopes": 45, "flat_at": 2700}"#;
    let mut h = app(&format!("{BOX}\n{tray}"));
    let c = ids(&h, "ceiling")[0];
    h.state_mut().open_sheet(Sheet::Ceiling(100000));
    h.run();
    click(&mut h, P2(500.0, 3000.0));
    assert_eq!(h.state().selection, vec![c]);
    press(&mut h, "Edit Slopes");
    h.run();
    // Its flat top, 300 mm in from each edge, on the screen.
    let (a, b) = (h.state().screen(P2(800.0, 5200.0)), h.state().screen(P2(7200.0, 800.0)));
    let flat = egui::Rect::from_two_pos(a, b);
    let labels: Vec<egui::Rect> = h
        .output()
        .shapes
        .iter()
        .filter_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.galley.text() == "45°" => Some(egui::Rect::from_min_size(t.pos, t.galley.size())),
            _ => None,
        })
        .collect();
    assert_eq!(labels.len(), 4);
    assert!(labels.iter().all(|l| flat.contains_rect(*l)), "{labels:?} in {flat:?}");
}

/// Edit Slopes on a vault and on a tray in the three looks, and a sloped ceiling's Properties, to look at: run with
/// `BIMCRAFT_CEILING_SLOPES_UI_DUMP` a folder.
#[test]
fn edit_slopes_in_three_looks() {
    let Ok(folder) = std::env::var("BIMCRAFT_CEILING_SLOPES_UI_DUMP") else { return };
    std::fs::create_dir_all(&folder).unwrap();
    let tray = r#"ceiling {"boundary": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]], "offset": 2400, "slopes": 30, "flat_at": 3000}"#;
    for (name, dark, light_canvas) in [("light", false, false), ("dark", true, false), ("dark-ui-light-canvas", true, true)] {
        let mut h = app(&format!("{BOX}\n{tray}"));
        h.ctx.set_theme(if dark { egui::ThemePreference::Dark } else { egui::ThemePreference::Light });
        h.state_mut().light_canvas = light_canvas;
        h.set_size(vec2(1600., 1000.));
        h.state_mut().open_sheet(Sheet::Ceiling(100000));
        h.run();
        // The edge of its flat top is a line of its own to click.
        click(&mut h, P2(600.0 / 30f64.to_radians().tan(), 3000.0));
        assert_eq!(h.state().selection, ids(&h, "ceiling"));
        h.render().unwrap().save(std::path::Path::new(&folder).join(format!("ceiling-{name}.png"))).unwrap();
        press(&mut h, "Edit Slopes");
        click(&mut h, P2(3000.0, 0.0));
        h.render().unwrap().save(std::path::Path::new(&folder).join(format!("edit-slopes-{name}.png"))).unwrap();
    }
}
#[test]
fn tab_on_a_witness_grip_shows_the_next_line_and_a_click_takes_it() {
    let (mut h, _) = three();
    let at = witness(&h, 2, "Wall Face");
    h.hover_at(at);
    h.run();
    h.key_press(Key::Tab);
    h.run();
    assert!(reads(&h, "2900"), "shown, not taken");
    for pressed in [true, false] {
        h.event(Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE });
    }
    h.run();
    assert!(reads(&h, "2950"), "taken");
    // Left alone, what Tab showed is forgotten.
    let at = witness(&h, 2, "Wall Centreline");
    h.hover_at(at);
    h.run();
    h.key_press(Key::Tab);
    h.run();
    h.hover_at(pos2(5.0, 5.0));
    h.run();
    assert!(!h.state().canvas.witness_stepped() && reads(&h, "2950"));
}

#[test]
fn a_witness_grip_clicked_is_the_pointers_till_it_moves_though_the_grip_goes_on_to_its_line() {
    let mut h = rooms(4);
    let wall = h.state().selection.clone();
    let grip = |h: &Harness<BimApp>, at: &str| h.query_by_label(&format!("Length witness line 1: {at}")).is_some();
    let pos = h.get_by_label("Length witness line 1: Wall Face").rect().center();
    let press = |h: &mut Harness<BimApp>| {
        for pressed in [true, false] {
            h.event(Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE });
        }
        h.run();
    };
    h.hover_at(pos);
    h.run();
    press(&mut h);
    assert!(grip(&h, "Wall Centreline"));
    h.key_press(Key::Tab);
    h.run();
    assert!(h.state().canvas.witness_stepped(), "Tab is still its own");
    press(&mut h);
    assert!(reads(&h, "4050") && h.state().selection == wall, "the far face, and nothing else was clicked");
    press(&mut h);
    assert!(!reads(&h, "4050") && grip(&h, "Wall Face") && h.state().selection == wall, "and round to the near one");
    // Once the pointer goes, only a grip under it is.
    press(&mut h);
    h.hover_at(pos + vec2(40.0, -40.0));
    h.run();
    h.key_press(Key::Tab);
    h.run();
    assert!(!h.state().canvas.witness_stepped());
}

#[test]
fn a_wall_between_has_one_grip_by_the_pointer_for_its_two_faces() {
    let mut h = rooms(4);
    let near = h.state().screen(P2(5800.0, 4000.0));
    assert!(h.query_by_label("Length witness line 2: Wall Face").is_none(), "not till the pointer is by it");
    h.hover_at(near);
    h.run();
    let thick = |h: &Harness<BimApp>| h.query_all_by_label("Temporary dimension 100").count();
    assert_eq!(thick(&h), 2, "its own, and that of the wall on the other side");
    h.get_by_label("Length witness line 2: Wall Face").click();
    h.run();
    assert!(reads(&h, "3900") && reads(&h, "2900") && thick(&h) == 1, "both faces went to its centre line");
}

#[test]
fn a_broken_lengths_whole_shows_its_buttons_with_the_pointer_on_it_and_doesnt_move() {
    let mut h = rooms(4);
    let whole = |h: &Harness<BimApp>| -> Vec<egui::Rect> { h.query_all_by_label("Temporary dimension 6800").map(|x| x.rect()).collect() };
    let was = whole(&h);
    assert_eq!(was.len(), 2, "one on each side, the pointer nowhere near");
    for r in &was {
        h.hover_at(r.center());
        h.run();
        assert_eq!(whole(&h), was);
        let all: Vec<Pos2> = h.query_all_by_label("Make All Its Dimensions Permanent").map(|x| x.rect().center()).collect();
        let pos = all.into_iter().min_by(|a, b| a.distance(r.center()).total_cmp(&b.distance(r.center()))).unwrap();
        h.hover_at(pos);
        h.run();
        assert_eq!(whole(&h), was, "nor as the pointer goes on to the button");
    }
}

#[test]
fn nothing_under_the_pointer_lights_while_a_witness_grip_is_dragged() {
    let (mut h, _) = three();
    // The south wall as it looks away from the pointer, which rests on its other end.
    let look = |h: &mut Harness<BimApp>| -> Vec<[u8; 4]> {
        let at = h.state().screen(P2(6500.0, 0.0)) * h.ctx.pixels_per_point();
        let shot = h.render().unwrap();
        let spots = (-6..=6).flat_map(|x| (-6..=6).map(move |y| (x, y)));
        spots.map(|(x, y)| shot.get_pixel((at.x as i32 + x) as u32, (at.y as i32 + y) as u32).0).collect()
    };
    let level = P2(1500.0, 0.0);
    h.hover_at(pos2(5.0, 5.0));
    h.run();
    let plain = look(&mut h);
    hover(&mut h, level);
    assert_ne!(look(&mut h), plain, "it lights otherwise");
    take_witness(&mut h, 2, "Wall Face", level);
    assert_eq!(look(&mut h), plain);
    let_go(&mut h, level);
}

#[test]
fn a_walls_temporary_dimensions_keep_their_place_on_the_plan_and_all_stay_as_it_is_zoomed() {
    let mut h = rooms(4);
    // Every number, and how far up the plan it is, in mm; those across the wall are said a few pixels off their line.
    let places = |h: &Harness<BimApp>| -> Vec<(String, f64)> {
        let (low, high) = (h.state().screen(P2(0.0, 0.0)).y, h.state().screen(P2(0.0, 1000.0)).y);
        let px = f64::from(low - high) / 1000.0;
        let found = h.query_all(egui_kittest::kittest::By::new().label_contains("Temporary dimension "));
        found
            .map(|x| {
                let n = x.accesskit_node().label().or_else(|| x.accesskit_node().value()).unwrap();
                let east = x.rect().center().x > h.state().screen(P2(6000.0, 0.0)).x;
                let off = if n.ends_with("5850") || n.ends_with("3850") && east { 11.0 } else { 0.0 };
                (n, (f64::from(low - x.rect().center().y) - off) / px)
            })
            .collect()
    };
    h.hover_at(pos2(5.0, 5.0));
    h.run();
    let was = places(&h);
    assert!(was.len() >= 10, "{was:?}");
    for zoom in ["Zoom In", "Zoom In", "Zoom In", "Zoom Out", "Zoom Out", "Zoom Out"] {
        press(&mut h, zoom);
        // Over the wall as well as off it: nothing comes or goes with the pointer.
        for at in [P2(6300.0, 3500.0), P2(6500.0, 2000.0), P2(5700.0, 4000.0)] {
            hover(&mut h, at);
            let now = places(&h);
            assert_eq!(now.len(), was.len(), "{zoom}: {now:?}");
            for ((n, a), (m, b)) in was.iter().zip(&now) {
                assert!(n == m && (a - b).abs() < 60.0, "{zoom}: {n} at {a}, then {m} at {b}");
            }
        }
    }
}

#[test]
fn tab_with_a_witness_grip_held_goes_through_all_the_walls_lines_in_the_order_they_stand() {
    let mut h = app(r#"wall {"points": [[0,3000],[6000,3000]], "type": "Exterior - 300mm"}
wall {"points": [[0,0],[6000,0]], "type": "Interior - 100mm"}
wall {"points": [[0,-3000],[6000,-3000]], "type": "Interior - 100mm"}"#);
    h.state_mut().selection = vec![ids(&h, "wall")[1]];
    h.run();
    let grip = h.query_all(egui_kittest::kittest::By::new().label_contains("Witness line 2: ")).next().unwrap().rect().center();
    h.hover_at(grip);
    h.run();
    h.event(Event::PointerButton { pos: grip, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE });
    h.run();
    for k in [4.0, 7.0] {
        h.hover_at(grip + vec2(k, 0.0));
        h.run();
    }
    let under = h.state().canvas.cycled();
    let name = |h: &Harness<BimApp>| {
        h.query_all(egui_kittest::kittest::By::new().label_contains("Witness line 2: ")).next().unwrap().accesskit_node().label().unwrap()
    };
    let mut seen = vec![];
    for _ in 0..6 {
        seen.push((
            h.query_all(egui_kittest::kittest::By::new().label_contains("Temporary dimension "))
                .filter_map(|x| x.accesskit_node().label().or_else(|| x.accesskit_node().value()))
                .filter(|l| l != "Temporary dimension 2900" && !l.ends_with(" 6000"))
                .collect::<Vec<_>>(),
            name(&h),
        ));
        h.key_press(Key::Tab);
        h.run();
    }
    let at: Vec<&str> = seen.iter().map(|(_, n)| n.trim_start_matches("Witness line 2: ")).collect();
    let out = ["Wall Face", "Core Face", "Wall Centreline", "Layer Face", "Wall Face", "Wall Face"];
    let back = ["Wall Face", "Layer Face", "Wall Centreline", "Core Face", "Wall Face", "Wall Face"];
    assert!(at == out || at == back, "{seen:?}");
    assert_eq!(h.state().canvas.cycled(), under, "nothing under the pointer is stepped to");
}

#[test]
fn two_temporary_dimensions_that_say_the_same_from_one_line_are_each_made_permanent() {
    let mut h = app(r#"wall {"points": [[0,3000],[6000,3000]], "type": "Interior - 100mm"}
wall {"points": [[0,0],[6000,0]], "type": "Interior - 100mm"}
wall {"points": [[0,-3000],[6000,-3000]], "type": "Interior - 100mm"}"#);
    h.state_mut().selection = vec![ids(&h, "wall")[1]];
    h.run();
    for n in [1, 3] {
        h.get_by_label(&format!("Witness line {n}: Wall Face")).click();
        h.run();
    }
    for _ in 0..2 {
        assert_eq!(permanent(&mut h, "2950", "Make Dimension Permanent: 2950"), json!([2950.0]));
    }
    let to: Vec<_> = ids(&h, "dimension").into_iter().map(|d| field(&h, d, "refs")[1]["id"].clone()).collect();
    assert_ne!(to[0], to[1]);
}

#[test]
fn a_click_on_a_walls_witness_grip_is_the_grips_with_another_view_open_beside_it() {
    let (mut h, mid) = three();
    let level = h.state().session.model.levels()[0].0;
    h.state_mut().open_sheet(Sheet::Ceiling(level));
    h.state_mut().open_sheet(Sheet::Plan(level));
    h.state_mut().float_view(Sheet::Ceiling(level), pos2(900.0, 500.0));
    // Small, clear of the grips and the numbers.
    h.state_mut().floating[0].size = vec2(260.0, 200.0);
    h.state_mut().open_sheet(Sheet::Plan(level));
    h.run();
    h.state_mut().selection = vec![mid];
    h.run();
    assert_eq!((h.state().sheet, h.state().floating.len()), (Sheet::Plan(level), 1));
    // Its own, not the other view's.
    let here = |h: &Harness<BimApp>, label: &str| {
        let near = h.state().screen(P2(1500.0, 3000.0));
        let all = h.query_all_by_label(label).map(|n| n.rect().center()).collect::<Vec<_>>();
        all.into_iter().min_by(|a, b| a.distance(near).total_cmp(&b.distance(near)))
    };
    let at = here(&h, "Witness line 2: Wall Face").unwrap();
    let windows = &h.state().floating[0];
    assert!(!egui::Rect::from_min_size(windows.at, windows.size).contains(at), "{windows:?} {at:?}");
    h.hover_at(at);
    h.run();
    for pressed in [true, false] {
        h.event(Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE });
        h.run();
    }
    assert_eq!(h.state().selection, [mid], "the wall behind the grip isn't picked");
    assert!(here(&h, "Witness line 2: Wall Centreline").is_some(), "the grip went on");
    // The numbers are the active view's alone, and one is typed over there.
    assert_eq!(h.query_all_by_label("Temporary dimension 2950").count(), 1);
    let window = &h.state().floating[0];
    let number = h.get_by_label("Temporary dimension 2950").rect();
    assert!(!egui::Rect::from_min_size(window.at, window.size).intersects(number), "{number:?}");
    retype_dimension(&mut h, "2950", "2450");
    assert_eq!(walls(&h)[3].0.0, 2500.0, "typed in the view it shows in");
}

#[test]
fn a_drag_from_where_a_walls_grip_was_clicked_is_the_grips_however_far_it_went_on() {
    let (mut h, mid) = three();
    let level = h.state().session.model.levels()[0].0;
    let scale = h.state().canvas.view(level).unwrap().scale;
    h.state_mut().canvas.zoom(level, 0.2 / scale);
    h.state_mut().canvas.centre(level, P2(1500.0, 3000.0));
    h.run();
    let at = witness(&h, 2, "Wall Face");
    let press = |h: &mut Harness<BimApp>, at: Pos2, pressed: bool| {
        h.event(Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE });
        h.run();
    };
    h.hover_at(at);
    h.run();
    for _ in 0..2 {
        press(&mut h, at, true);
        press(&mut h, at, false);
        for _ in 0..60 {
            h.step();
        }
    }
    assert!(reads(&h, "3000"), "it went on to the far face, 100 from where it was clicked");
    press(&mut h, at, true);
    // Off the spot a little at a time, as a hand does.
    let to = h.state().screen(P2(3000.0, 3000.0)) + vec2(60.0, 0.0);
    for i in 1..=20 {
        h.hover_at(at + (to - at) * (i as f32 / 20.0));
        h.run();
    }
    assert!(h.state_mut().canvas.witnesses.cancel(), "the drag is its witness line's");
    press(&mut h, to, false);
    assert_eq!(h.state().selection, [mid]);
}
