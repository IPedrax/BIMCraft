//! The family window's tools in the app with no window: a plan of a table of two boxes made on its thread, then the clicks, presses and drags
//! the canvas hands to the tool in hand or to the drag from an element, the clipboard, the shortcuts that start a tool, and Escape.

use std::time::Duration;

use bimcraft_core::family::sketch::FormCurve;
use bimcraft_core::family::views::Which;
use bimcraft_core::family::{Category, Expr, Family};
use rune::{Key, KeyEvent, Mods};
use serde_json::json;

use super::*;
use crate::family::select::Picked;
use crate::family::tools::{Hand, marks};

/// Waits for the thread's answer to what was asked last, taken in.
fn wait(app: &mut App) {
    for _ in 0..1000 {
        app.ask_family_view();
        if app.families.active_doc_mut().is_some_and(|d| d.views.poll() && d.views.current().is_some()) {
            while app.families.active_doc_mut().is_some_and(|d| d.views.busy()) {
                std::thread::sleep(Duration::from_millis(1));
            }
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("no view was made");
}

/// A new family shown in plan on a canvas of 640 x 480: two boxes of numbers, 100 to 500 and 600 to 800 across.
fn shown() -> App {
    let mut app = App::sample();
    assert!(app.new_family(Category::Furniture));
    let boxes = json!({"forms": [
        {"profile": [[100, 100], [500, 100], [500, 500], [100, 500]], "from": 0, "to": 750},
        {"profile": [[600, 100], [800, 100], [800, 300], [600, 300]], "from": 0, "to": 750},
    ]});
    app.families.active_doc_mut().expect("a document").edit(boxes).expect("two boxes");
    app.family_resize(640.0, 480.0);
    app.family_show(Which::Plan);
    wait(&mut app);
    app
}

/// Point (`x`, `y`) of the family on the canvas.
fn at(app: &App, x: f64, y: f64) -> Pt {
    let m = app.families.active_doc().and_then(|d| d.views.current()).expect("a view");
    m.lines.view.px(m.staged.to_view(m.which, [x, y, 0.0]))
}

fn family(app: &App) -> Family {
    app.families.active_doc().and_then(|d| d.family().cloned()).expect("a family")
}

/// Where each line of form `i` starts.
fn corners(app: &App, i: usize) -> Vec<[f64; 2]> {
    let num = |e: &Expr| if let Expr::Number(x) = e { *x } else { f64::NAN };
    family(app).forms[i]
        .sketch
        .iter()
        .filter_map(|l| match &l.curve {
            FormCurve::Line { start, .. } => Some([num(&start[0]), num(&start[1])]),
            FormCurve::Circle { .. } => None,
        })
        .collect()
}

fn near(a: [f64; 2], b: [f64; 2]) -> bool {
    (a[0] - b[0]).abs() < 0.5 && (a[1] - b[1]).abs() < 0.5
}

fn select(app: &mut App, items: &[Picked]) {
    app.families.active_doc_mut().expect("a document").selection.apply(items, How::Replace);
}

fn selected(app: &App) -> Vec<Picked> {
    app.families.active_doc().map(|d| d.selection.items().to_vec()).unwrap_or_default()
}

fn hand(app: &App) -> Option<Hand> {
    app.families.active_doc().and_then(|d| d.tools.hand.clone())
}

/// A click at point (`x`, `y`) of the family: a press and its release in one place.
fn click(app: &mut App, x: f64, y: f64) -> bool {
    let p = at(app, x, y);
    app.family_tool_press(p, How::Replace);
    app.family_tool_release(p, p, How::Replace)
}

#[test]
fn move_takes_two_clicks_and_is_one_step_that_puts_the_tool_down() {
    let mut app = shown();
    select(&mut app, &[Picked::Form(0)]);
    assert!(app.family_modify_tool(modify::ALL[0]), "{:?}", app.message);
    assert!(matches!(hand(&app), Some(Hand::Modify(Tool::Move { copy: false, from: None }))));
    assert!(click(&mut app, 300.0, 300.0), "a tool in hand takes the click");
    assert!(matches!(hand(&app), Some(Hand::Modify(Tool::Move { from: Some(_), .. }))));
    assert!(click(&mut app, 600.0, 500.0));
    assert!(app.message.is_none(), "{:?}", app.message);
    assert!(near(corners(&app, 0)[0], [400.0, 300.0]), "{:?}", corners(&app, 0));
    assert!(hand(&app).is_none() && selected(&app) == [Picked::Form(0)]);
    assert!(app.family_undo());
    assert!(near(corners(&app, 0)[0], [100.0, 100.0]), "one undo takes the whole move back");
}

#[test]
fn a_tool_that_cant_be_used_says_why_in_the_strip() {
    let mut app = shown();
    assert!(!app.family_modify_tool(modify::ALL[0]));
    assert!(app.message.as_deref().is_some_and(|why| why.contains("Select what Move takes first")), "{:?}", app.message);
    assert!(hand(&app).is_none());
    select(&mut app, &[Picked::Form(0)]);
    assert!(!app.family_modify_tool(modify::ALL[5]), "Scale takes no form");
    assert!(app.message.as_deref().is_some_and(|why| why.contains("Scale takes")));
    assert!(!app.family_component_tool(), "no family is nested yet");
    assert!(app.message.is_some());
}

#[test]
fn rotate_by_a_typed_angle_turns_the_selection_about_its_middle() {
    let mut app = shown();
    select(&mut app, &[Picked::Form(0)]);
    assert!(app.family_modify_tool(modify::ALL[2]));
    match hand(&app) {
        Some(Hand::Modify(Tool::Rotate { centre: Some(c), .. })) => {
            assert!((c.0 - 300.0).abs() < 1.0 && (c.1 - 300.0).abs() < 1.0, "{c:?}")
        }
        other => panic!("{other:?}"),
    }
    app.families.active_doc_mut().expect("a document").tools.angle.text = "90".into();
    assert!(app.family_rotate_typed(), "{:?}", app.message);
    // A quarter turn counter-clockwise about (300, 300): (x, y) to (600 - y, x).
    assert!(near(corners(&app, 0)[0], [500.0, 100.0]), "{:?}", corners(&app, 0));
    assert!(hand(&app).is_none());
    app.families.active_doc_mut().expect("a document").tools.angle.text = "x".into();
    assert!(app.family_modify_tool(modify::ALL[2]));
    assert!(!app.family_rotate_typed() && app.message.as_deref().is_some_and(|why| why.contains("isn't an angle")));
}

#[test]
fn a_drag_from_a_selected_element_moves_it_and_with_ctrl_copies_it() {
    let mut app = shown();
    let (from, to) = (at(&app, 300.0, 300.0), at(&app, 600.0, 500.0));
    // A press on an element selects it, and a drag past a click moves what is selected: no box is dragged out.
    app.family_tool_press(from, How::Replace);
    assert_eq!(selected(&app), [Picked::Form(0)]);
    assert!(app.family_tool_sweep(from, (from.0 + 1.0, from.1)), "within a click the drag moves nothing yet");
    assert!(app.families.active_doc().is_some_and(|d| d.tools.moving.is_none()));
    assert!(app.family_tool_sweep(from, to));
    assert!(app.families.active_doc().is_some_and(|d| d.tools.moving.is_some()));
    let m = app.families.active_doc().map(|d| marks(d, app.session.model.units)).expect("marks");
    assert!(!m.ghosts.is_empty(), "the selection is drawn where the drag has it");
    assert!(app.family_tool_release(from, to, How::Replace));
    assert!(near(corners(&app, 0)[0], [400.0, 300.0]), "{:?}", corners(&app, 0));
    wait(&mut app);
    // With Ctrl as the button comes up, a copy.
    let (from, to) = (at(&app, 700.0, 200.0), at(&app, 700.0, 700.0));
    app.family_tool_press(from, How::Replace);
    assert_eq!(selected(&app), [Picked::Form(1)]);
    assert!(app.family_tool_sweep(from, to));
    assert!(app.family_tool_release(from, to, How::Add));
    assert_eq!(family(&app).forms.len(), 3, "{:?}", app.message);
    assert!(near(corners(&app, 1)[0], [600.0, 100.0]), "the original stays");
    assert!(near(corners(&app, 2)[0], [600.0, 600.0]), "{:?}", corners(&app, 2));
    wait(&mut app);
    // A drag given up leaves everything as it was.
    let (from, to) = (at(&app, 500.0, 400.0), at(&app, 100.0, 100.0));
    let before = family(&app);
    app.family_tool_press(from, How::Replace);
    assert!(app.family_tool_sweep(from, to));
    app.family_tool_cancel();
    assert!(!app.family_tool_release(from, to, How::Replace), "nothing is held now: the box's release goes on");
    assert_eq!(family(&app), before);
    // The same by Escape.
    app.family_tool_press(from, How::Replace);
    assert!(app.family_tool_sweep(from, to));
    assert!(app.family_key(&KeyEvent { key: Key::Escape, mods: Mods::default() }));
    assert!(app.families.active_doc().is_some_and(|d| d.tools.moving.is_none()));
    // A press on nothing is a box's: the tools leave it be.
    let nothing = (2.0, 2.0);
    app.family_tool_press(nothing, How::Replace);
    assert!(!app.family_tool_sweep(nothing, (80.0, 60.0)));
    assert!(!app.family_tool_release(nothing, (80.0, 60.0), How::Replace));
}

#[test]
fn reference_plane_is_drawn_by_two_clicks_and_goes_on_until_escape() {
    let mut app = shown();
    let planes = family(&app).planes.len();
    assert!(app.family_datum_tool(false));
    assert!(matches!(hand(&app), Some(Hand::Datum { line: false, first: None })));
    click(&mut app, 0.0, 900.0);
    assert!(matches!(hand(&app), Some(Hand::Datum { first: Some(_), .. })));
    click(&mut app, 1000.0, 900.0);
    assert!(app.message.is_none(), "{:?}", app.message);
    let f = family(&app);
    assert_eq!(f.planes.len(), planes + 1);
    let plane = f.planes.last().expect("the plane");
    assert!((plane.start[1] - 900.0).abs() < 0.5 && (plane.end[0] - 1000.0).abs() < 0.5, "{:?} {:?}", plane.start, plane.end);
    assert_eq!(selected(&app), [Picked::Plane(plane.guid)], "the new plane is selected");
    assert!(matches!(hand(&app), Some(Hand::Datum { first: None, .. })), "the tool goes on");
    // A line in plan lies on Ref. Level.
    assert!(app.family_datum_tool(true));
    wait(&mut app);
    click(&mut app, 0.0, 1000.0);
    click(&mut app, 1000.0, 1000.0);
    assert!(app.message.is_none(), "{:?}", app.message);
    assert_eq!(family(&app).lines.len(), 1);
    assert!(app.family_key(&KeyEvent { key: Key::Escape, mods: Mods::default() }));
    assert!(hand(&app).is_none());
}

#[test]
fn measure_reads_a_ruler_and_changes_nothing() {
    let mut app = shown();
    let before = family(&app);
    assert!(app.family_measure_tool());
    click(&mut app, 200.0, 100.0);
    assert!(app.message.is_none());
    click(&mut app, 500.0, 500.0);
    assert!(app.message.as_deref().is_some_and(|said| said.contains("53.13")), "{:?}", app.message);
    let m = app.families.active_doc().map(|d| marks(d, app.session.model.units)).expect("marks");
    assert_eq!((m.squares.len(), m.label.is_some()), (2, true), "the ruler stays on show, read beside it");
    assert_eq!(family(&app), before);
    assert!(app.family_key(&KeyEvent { key: Key::Escape, mods: Mods::default() }));
    assert!(hand(&app).is_none());
}

#[test]
fn copy_and_paste_follow_the_pointer_and_the_clipboard_is_queued_for_the_system() {
    let mut app = shown();
    assert!(!app.family_copy(false) && app.message.is_some(), "nothing is selected");
    select(&mut app, &[Picked::Form(0)]);
    assert!(app.family_copy(false), "{:?}", app.message);
    assert!(app.message.as_deref().is_some_and(|said| said.contains('1')));
    let text = app.take_family_clip_out().expect("its text");
    assert!(bimcraft_core::family::clipboard::is_family_clipboard(&text));
    assert!(app.take_family_clip_out().is_none(), "queued once");
    // Paste by hand: the copies' middle goes where the click is, (300, 300) to (700, 700).
    assert!(app.family_pasted(Some(text.clone()), Paste::Manual));
    assert!(app.families.active_doc().is_some_and(|d| d.tool_pasting()));
    assert!(click(&mut app, 700.0, 700.0));
    assert_eq!(family(&app).forms.len(), 3, "{:?}", app.message);
    assert!(near(corners(&app, 2)[0], [500.0, 500.0]), "{:?}", corners(&app, 2));
    assert_eq!(selected(&app), [Picked::Form(2)]);
    assert!(hand(&app).is_none());
    // Cut takes it away as one step, and Aligned to Same Place puts it back.
    assert!(app.family_copy(true) && family(&app).forms.len() == 2);
    assert!(app.family_pasted(None, Paste::SamePlace) && family(&app).forms.len() == 3);
    // The first copy is not what the clipboard holds now (a cut was made since): it is another window's, and refused.
    assert!(!app.family_pasted(Some(text), Paste::Manual));
    assert!(app.message.as_deref().is_some_and(|why| why.contains("another window")), "{:?}", app.message);
}

#[test]
fn a_family_file_loaded_into_the_document_is_placed_with_component() {
    let mut app = shown();
    let dir = std::env::temp_dir().join(format!("rune-family-app-tools-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("a folder");
    let path = dir.join("Chair.bimf");
    let chair = crate::family::FamilyDoc::blank(crate::family::DocId(99), &app.session.model, Category::Furniture, "Chair");
    chair.expect("a chair").save_to(&path).expect("saved");
    assert!(app.family_nest_file(&path), "{:?}", app.message);
    assert!(app.message.as_deref().is_some_and(|said| said.contains("Chair")));
    wait(&mut app);
    assert!(app.family_component_tool(), "{:?}", app.message);
    assert!(matches!(hand(&app), Some(Hand::Component { .. })));
    assert!(click(&mut app, 250.0, 125.0));
    let f = family(&app);
    assert_eq!(f.nested_instances.len(), 1, "{:?}", app.message);
    assert!(matches!(f.nested_instances[0].at, [Expr::Number(x), Expr::Number(y)] if (x - 250.0).abs() < 0.5 && (y - 125.0).abs() < 0.5));
    assert_eq!(selected(&app), [Picked::Nested(0)]);
    assert!(hand(&app).is_none(), "Component places one, and is done");
}

#[test]
fn symbols_and_connectors_are_made_selected_and_shortcuts_start_the_tools() {
    let mut app = shown();
    assert!(app.family_add_symbol(Part::Line) && selected(&app) == [Picked::Symbol(0)]);
    assert!(app.family_add_connector(ConnectorKind::Data) && selected(&app) == [Picked::Connector(0)]);
    // Delete takes the connector and the symbol, one step.
    select(&mut app, &[Picked::Symbol(0), Picked::Connector(0)]);
    assert!(app.family_delete());
    assert!(family(&app).symbols.is_empty() && family(&app).connectors.is_empty());
    // RP, ME and MV are the core commands' shortcuts; MM a desktop action's.
    for c in ['R', 'P'] {
        assert!(app.family_type(c));
    }
    assert!(matches!(hand(&app), Some(Hand::Datum { line: false, .. })));
    for c in ['M', 'E'] {
        assert!(app.family_type(c));
    }
    assert!(matches!(hand(&app), Some(Hand::Measure(_))));
    select(&mut app, &[Picked::Form(0)]);
    for c in ['M', 'V'] {
        assert!(app.family_type(c));
    }
    assert!(matches!(hand(&app), Some(Hand::Modify(Tool::Move { copy: false, .. }))), "{:?}", app.message);
    for c in ['M', 'M'] {
        assert!(app.family_type(c));
    }
    assert!(matches!(hand(&app), Some(Hand::Modify(Tool::Mirror { draw: false, .. }))));
}

fn properties_shown(app: &App) -> bool {
    app.families.active_doc().is_some_and(|d| d.ribbon.properties)
}

#[test]
fn md_and_pp_are_the_modify_and_properties_buttons_and_every_hint_is_the_code_of_its_tool() {
    use crate::family::ribbon::{self, Act, Tab};
    let mut app = shown();
    for c in ['R', 'P'] {
        assert!(app.family_type(c));
    }
    assert!(hand(&app).is_some());
    for c in ['M', 'D'] {
        assert!(app.family_type(c));
    }
    assert!(hand(&app).is_none(), "MD is the Modify button: the tool in hand is put down");
    assert!(properties_shown(&app));
    for c in ['P', 'P'] {
        assert!(app.family_type(c));
    }
    assert!(!properties_shown(&app), "PP is the Properties button: it hides the palette");
    for c in ['P', 'P'] {
        assert!(app.family_type(c));
    }
    assert!(properties_shown(&app));
    // For each tool with a hint: the button and its code leave the same tool in hand.
    let buttons: Vec<ribbon::Button> = {
        let doc = app.families.active_doc().expect("a document");
        [Tab::Create, Tab::Modify].into_iter().flat_map(|t| ribbon::panels(t, doc)).flat_map(|p| p.buttons).collect()
    };
    // Component needs a family to nest and Scale takes no form: their hints are checked, their tools are other tests'.
    for (id, code) in [("component", "CM"), ("scale", "RE")] {
        let b = buttons.iter().find(|b| b.act == Act::Tool(id)).unwrap_or_else(|| panic!("a button for {id}"));
        assert_eq!(ribbon::shortcut(b), Some(code), "{id}");
    }
    for (id, code) in [
        ("ref-plane", "RP"),
        ("measure", "ME"),
        ("move", "MV"),
        ("copy", "CO"),
        ("rotate", "RO"),
        ("mirror-pick", "MM"),
        ("mirror-draw", "DM"),
        ("offset", "OF"),
    ] {
        let b = buttons.iter().find(|b| b.act == Act::Tool(id)).unwrap_or_else(|| panic!("a button for {id}"));
        assert_eq!(ribbon::shortcut(b), Some(code), "{id}");
        let put_down = |app: &mut App| while hand(app).is_some() && app.family_tools_escape() {};
        select(&mut app, &[Picked::Form(0)]);
        put_down(&mut app);
        assert!(app.family_act(b.act, b.label), "{id}: {:?}", app.message);
        let by_button = format!("{:?}", hand(&app));
        put_down(&mut app);
        select(&mut app, &[Picked::Form(0)]);
        for c in code.chars() {
            app.family_type(c);
        }
        assert_eq!(format!("{:?}", hand(&app)), by_button, "{id} typed as {code}");
        put_down(&mut app);
    }
}

#[test]
fn the_options_bar_switches_turn_over_and_escape_goes_back_a_step_at_a_time() {
    let mut app = shown();
    select(&mut app, &[Picked::Form(0)]);
    assert!(app.family_modify_tool(modify::ALL[1]));
    app.family_tool_option("multiple");
    app.family_tool_option("constrain");
    app.family_tool_numerical(true);
    let o = app.families.active_doc().map(|d| d.tools.options.clone()).expect("a document");
    assert!(o.multiple && o.constrain && o.numerical);
    app.family_tool_option("multiple");
    assert!(app.families.active_doc().is_some_and(|d| !d.tools.options.multiple));
    app.family_tool_option("no such switch");
    // The point clicked goes first, then the tool.
    click(&mut app, 300.0, 300.0);
    assert!(matches!(hand(&app), Some(Hand::Modify(Tool::Move { copy: true, from: Some(_) }))));
    assert!(app.family_tools_escape());
    assert!(matches!(hand(&app), Some(Hand::Modify(Tool::Move { copy: true, from: None }))));
    assert!(app.family_tools_escape() && hand(&app).is_none());
    assert!(!app.family_tools_escape());
    // Rotate's Place Centre waits for a click.
    assert!(app.family_modify_tool(modify::ALL[2]));
    app.family_place_centre();
    click(&mut app, 0.0, 0.0);
    assert!(matches!(hand(&app), Some(Hand::Modify(Tool::Rotate { centre: Some(_), start: None, placing: false }))));
}

#[test]
fn with_no_document_shown_the_tools_do_nothing() {
    let mut app = App::sample();
    assert!(!app.family_modify_tool(modify::ALL[0]) && !app.family_datum_tool(false) && !app.family_measure_tool());
    assert!(!app.family_component_tool() && !app.family_copy(false) && !app.family_tools_escape());
    assert!(!app.family_tool_release((1.0, 1.0), (1.0, 1.0), How::Replace) && !app.family_tool_sweep((1.0, 1.0), (50.0, 50.0)));
    app.family_tool_press((1.0, 1.0), How::Replace);
    app.family_tool_hover(1.0, 1.0);
    app.family_tool_cancel();
    assert!(app.take_family_clip_out().is_none() && !app.family_tool_command("move", "MV") && !app.family_tool_label("Mirror Pick Axis"));
}
