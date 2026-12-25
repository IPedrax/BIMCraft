//! The dimension tools, the padlocks and the handles in the app with no window, driven as the canvas drives them (a press, a move, a lift at
//! points of the canvas): egui's `family_dimensions`, `family_shape_handles`, `family_handle_params` and `family_pivots` replayed on a
//! family opened with Edit Family and its plan made by the thread.

use std::time::Duration;

use bimcraft_core::family::constraints::Unsat;
use bimcraft_core::family::views::Which;
use bimcraft_core::family::{DimKind, DimRef, DimView, Expr, Extent, Family, FamilyDimension};
use bimcraft_core::ids::Guid;
use bimcraft_core::model::Lock;
use rune::{Key, KeyEvent, Mods};
use serde_json::{Value, json};

use crate::app::App;
use crate::family::FamilyDoc;
use crate::family::dims::geom::{equal_at, lock_at, v};
use crate::family::dims::{Retry, Tool};
use crate::family::handles::Gesture;
use crate::family::select::{How, Picked, Pt};

const LEFT: &str = "11111111-1111-4111-8111-000000000001";
const RIGHT: &str = "11111111-1111-4111-8111-000000000002";
const BAR: &str = "22222222-2222-4222-8222-000000000001";
const CENTER: &str = "9e3c0a10-1f0b-4d8c-8a5e-0000000000a3";
const L: &str = "55555555-5555-4555-8555-000000000001";
const WEST: &str = "55555555-5555-4555-8555-000000000002";
const LINE: &str = "55555555-5555-4555-8555-0000000000";
const HINGE: &str = "88888888-8888-4888-8888-000000000001";
const LEAF: &str = "88888888-8888-4888-8888-000000000002";

fn g(s: &str) -> Guid {
    serde_json::from_value(json!(s)).expect("a guid")
}

/// Waits for what the thread was asked, taken in, then brings the marks and the handles up to date.
fn settle(app: &mut App) {
    for _ in 0..500 {
        app.ask_family_view();
        let Some(doc) = app.families.active_doc_mut() else { return };
        // Whether it is busy is read before the answer is taken: an answer is queued before the thread says it is through.
        let busy = doc.views.busy();
        let took = doc.views.poll();
        if !busy && !took && doc.views.current().is_some() {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    app.family_refresh();
}

/// The family `definition` in the project, opened with Edit Family, its plan shown on a canvas of 640 x 480.
fn opened(definition: &Value, name: &str) -> App {
    let mut app = App::sample();
    let made = app.session.execute("family", definition);
    assert!(made.is_ok(), "{made:?}");
    assert!(app.edit_family(name));
    app.family_resize(640.0, 480.0);
    app.family_show(Which::Plan);
    settle(&mut app);
    app
}

fn boxed(dims: Value) -> App {
    opened(
        &json!({"name": "Box", "category": "generic", "parameters": [{"name": "Width", "value": 1000}],
            "types": {"Small": {"Width": 600}, "Large": {"Width": 1400}},
            "ref_planes": [
                {"guid": LEFT, "name": "Left", "start": [-500, -2000, 0], "end": [-500, 2000, 0], "up": [0, 0, 1]},
                {"guid": RIGHT, "name": "Right", "start": [500, -2000, 0], "end": [500, 2000, 0], "up": [0, 0, 1]}],
            "forms": [{"guid": BAR, "host": {"plane": CENTER}, "profile": [[-100, 0], [100, 0], [100, 50], [-100, 50]], "from": -400, "to": 400}],
            "dimensions": dims}),
        "Box",
    )
}

fn ell() -> App {
    let pts = [(0, 0), (1000, 0), (1000, 500), (500, 500), (500, 1000), (0, 1000)];
    let lines: Vec<Value> = (0..6)
        .map(|i| {
            let (a, b) = (pts[i], pts[(i + 1) % 6]);
            json!({"guid": format!("{LINE}1{i}"), "start": [a.0, a.1], "end": [b.0, b.1]})
        })
        .collect();
    opened(
        &json!({"name": "Ell", "category": "generic", "parameters": [{"name": "Len", "value": 1000}], "types": {"T": {}},
            "ref_planes": [{"guid": WEST, "name": "West", "start": [0, -2000, 0], "end": [0, 2000, 0], "up": [0, 0, 1]}],
            "forms": [{"guid": L, "sketch": lines, "from": 0, "to": 300},
                {"profile": [[1500, 0], [1900, 0], [1900, 400], [1500, 400]], "from": 0, "to": 200, "void": true}],
            "dimensions": [
                {"refs": [{"plane": WEST}, {"form": L, "line": format!("{LINE}15")}], "at": [0, -300, 0],
                 "locked": [{"segment": 0, "length": 0}], "alignment": true},
                {"refs": [{"plane": WEST}, {"form": L, "line": format!("{LINE}11")}], "at": [500, -400, 0], "label": "Len"}]}),
        "Ell",
    )
}

fn doc(app: &App) -> &FamilyDoc {
    app.families.active_doc().expect("a document")
}

fn family(app: &App) -> &Family {
    doc(app).family().expect("the family")
}

fn dimensions(app: &App) -> Vec<FamilyDimension> {
    family(app).dimensions.clone()
}

/// Where family point `p` is on the canvas, in the view shown.
fn screen(app: &App, p: [f64; 3]) -> Pt {
    let m = doc(app).views.current().expect("a view");
    m.lines.view.px(m.staged.to_view(m.which, p))
}

/// What the canvas does with a press: the handles' and the dimensions' first, else the view's.
fn press(app: &mut App, at: Pt) {
    if !app.family_gesture(Gesture::Down, at, at, How::Replace) {
        app.family_grab();
    }
}

fn follow(app: &mut App, from: Pt, to: Pt) {
    if !app.family_gesture(Gesture::Move, from, to, How::Replace) {
        app.family_sweep(from, to);
    }
}

fn lift(app: &mut App, from: Pt, to: Pt) {
    if !app.family_gesture(Gesture::Up, from, to, How::Replace) {
        app.family_release(from, to, How::Replace);
    }
}

fn click_at(app: &mut App, at: Pt) {
    press(app, at);
    lift(app, at, at);
    settle(app);
}

fn click(app: &mut App, p: [f64; 3]) {
    let at = screen(app, p);
    click_at(app, at);
}

/// A drag from `from` to `to`, in two moves.
fn drag_screen(app: &mut App, from: Pt, to: Pt) {
    press(app, from);
    follow(app, from, ((from.0 + to.0) / 2.0, (from.1 + to.1) / 2.0));
    follow(app, from, to);
    lift(app, from, to);
    settle(app);
}

/// The shape handle nearest family point `p`, on the canvas: it must be within a couple of points of it.
fn handle_at(app: &App, p: [f64; 3]) -> Pt {
    let m = doc(app).views.current().expect("a view");
    let want = screen(app, p);
    let best = doc(app)
        .handles
        .shown
        .shape
        .iter()
        .map(|h| m.lines.view.px(h.at))
        .min_by(|a, b| (a.0 - want.0).hypot(a.1 - want.1).total_cmp(&(b.0 - want.0).hypot(b.1 - want.1)))
        .expect("handles shown");
    assert!((best.0 - want.0).hypot(best.1 - want.1) < 2.0, "no handle at {p:?}");
    best
}

/// A drag from the handle at family point `p` by `by` (mm, family axes).
fn drag_handle(app: &mut App, p: [f64; 3], by: [f64; 3]) {
    let from = handle_at(app, p);
    let (a, b) = (screen(app, p), screen(app, [p[0] + by[0], p[1] + by[1], p[2] + by[2]]));
    drag_screen(app, from, (from.0 + b.0 - a.0, from.1 + b.1 - a.1));
}

fn select_form(app: &mut App, i: usize) {
    app.families.active_doc_mut().expect("a document").selection.apply(&[Picked::Form(i)], How::Replace);
    app.family_refresh();
}

fn ends(app: &App, i: usize) -> Vec<[f64; 4]> {
    use bimcraft_core::family::sketch::FormCurve;
    let n = |e: &Expr| match e {
        Expr::Number(x) => *x,
        Expr::Formula(_) => f64::INFINITY,
    };
    family(app).forms[i]
        .sketch
        .iter()
        .map(|l| match &l.curve {
            FormCurve::Line { start, end, .. } => [n(&start[0]), n(&start[1]), n(&end[0]), n(&end[1])],
            FormCurve::Circle { centre, radius } => [n(&centre[0]), n(&centre[1]), n(radius), 0.0],
            _ => panic!("lines, arcs and circles"),
        })
        .collect()
}

#[test]
fn aligned_dimension_picks_two_planes_a_click_on_nothing_places_it_and_a_label_selects_through_the_bar() {
    let mut app = boxed(json!([]));
    assert!(app.family_dimension_tool(DimKind::Aligned));
    click(&mut app, [-500.0, 600.0, 0.0]);
    click(&mut app, [500.0, 600.0, 0.0]);
    assert!(dimensions(&app).is_empty(), "two references picked, none placed yet");
    click(&mut app, [200.0, -700.0, 0.0]);
    let dims = dimensions(&app);
    assert_eq!(dims.len(), 1, "placed by a click on nothing");
    assert_eq!(dims[0].refs, vec![DimRef::Plane(g(LEFT)), DimRef::Plane(g(RIGHT))]);
    assert_eq!(dims[0].view, DimView::Plan);
    // Escape leaves the tool; a click on its line selects it.
    assert!(app.family_escape());
    assert!(doc(&app).dims.tool.is_none());
    click(&mut app, [200.0, -700.0, 0.0]);
    assert_eq!(doc(&app).selected_dimension(), Some(dims[0].guid));
    // Its label: a length parameter of the family's, which flexes the planes for every type.
    app.family_set_label(Some("Width".to_string()));
    assert_eq!(dimensions(&app)[0].label.as_deref(), Some("Width"));
    // Create Parameter: a reporting parameter made and given to the dimension as its label, through its dialog.
    app.family_set_label(None);
    app.family_create_open();
    assert!(doc(&app).dims.creating.is_some());
    app.family_create_edit().replace_text("Span".to_string());
    app.family_create_reporting();
    app.family_create_ok();
    assert!(doc(&app).dims.creating.is_none(), "{:?}", app.message);
    assert_eq!(dimensions(&app)[0].label.as_deref(), Some("Span"));
    assert!(family(&app).parameters.iter().any(|p| p.name == "Span" && p.reporting));
}

#[test]
fn a_selected_strings_padlocks_and_eq_are_clicked_and_one_too_many_is_refused_and_delete_takes_it_away() {
    let mut app = boxed(json!([{"refs": [{"plane": LEFT}, {"plane": CENTER}, {"plane": RIGHT}], "at": [0, -1000, 0]}]));
    click(&mut app, [-250.0, -1000.0, 0.0]);
    let guid = dimensions(&app)[0].guid;
    assert_eq!(doc(&app).selected_dimension(), Some(guid));
    // Where the toggles are, read from the marks as the canvas draws them.
    let (mark, view) = {
        let d = doc(&app);
        (d.dims.shown.marks[0].clone(), d.views.current().expect("a view").lines.view)
    };
    let screen_of = |q: bimcraft_core::geom::P2| {
        let (x, y) = view.px(q);
        v(x, y)
    };
    let at = |p: crate::family::dims::geom::V| (p.x, p.y);
    let eq = at(equal_at(&mark, &screen_of).expect("the EQ toggle"));
    let first = at(lock_at(&mark, 0, &screen_of).expect("a padlock"));
    let second = at(lock_at(&mark, 1, &screen_of).expect("a padlock"));
    click_at(&mut app, eq);
    assert!(dimensions(&app)[0].equal, "EQ on");
    click_at(&mut app, first);
    assert_eq!(dimensions(&app)[0].locked, vec![Lock { segment: 0, length: 500.0 }]);
    // The second's too would say again what EQ and the first say: refused.
    click_at(&mut app, second);
    assert_eq!(dimensions(&app)[0].locked.len(), 1);
    assert!(app.message.as_deref().is_some_and(|m| m.contains("over-constrained")), "{:?}", app.message);
    click_at(&mut app, first);
    click_at(&mut app, eq);
    assert!(dimensions(&app)[0].locked.is_empty() && !dimensions(&app)[0].equal);
    assert!(app.family_delete());
    assert!(dimensions(&app).is_empty());
}

/// The canvas's press and lift with slice 6's tools merged in: the handles' and dimensions' gesture first, then the tools', then the view's.
fn press_merged(app: &mut App, at: Pt) {
    if !app.family_gesture(Gesture::Down, at, at, How::Replace) {
        app.family_grab();
        app.family_tool_press(at, How::Replace);
    }
}

fn lift_merged(app: &mut App, at: Pt) {
    if !app.family_gesture(Gesture::Up, at, at, How::Replace) && !app.family_tool_release(at, at, How::Replace) {
        app.family_release(at, at, How::Replace);
    }
}

#[test]
fn a_padlock_standing_on_a_plane_is_clicked_through_the_tools_press_and_the_dimension_stays_selected() {
    // Left to Right: the padlock stands on the middle, where the Center plane's trace runs, which a press of slice 6's would select.
    let mut app = boxed(json!([{"refs": [{"plane": LEFT}, {"plane": RIGHT}], "at": [0, -1000, 0]}]));
    let guid = dimensions(&app)[0].guid;
    app.families.active_doc_mut().expect("a document").selection.apply(&[Picked::Dimension(guid)], How::Replace);
    app.family_refresh();
    let (mark, view) = {
        let d = doc(&app);
        (d.dims.shown.marks[0].clone(), d.views.current().expect("a view").lines.view)
    };
    let screen_of = |q: bimcraft_core::geom::P2| {
        let (x, y) = view.px(q);
        v(x, y)
    };
    let lock = lock_at(&mark, 0, &screen_of).expect("a padlock");
    let at = (lock.x, lock.y);
    press_merged(&mut app, at);
    lift_merged(&mut app, at);
    settle(&mut app);
    assert_eq!(dimensions(&app)[0].locked.len(), 1, "locked: {:?}", app.message);
    assert_eq!(doc(&app).selected_dimension(), Some(guid), "the click selected nothing else");
}

#[test]
fn align_moves_an_extrusions_end_onto_a_plane_and_its_padlock_when_clicked_locks_them() {
    let mut app = boxed(json!([]));
    assert!(app.family_align_tool());
    click(&mut app, [500.0, 600.0, 0.0]);
    assert_eq!(doc(&app).dims.picked, vec![DimRef::Plane(g(RIGHT))], "the reference");
    click(&mut app, [400.0, 0.0, 0.0]);
    assert_eq!(family(&app).forms[0].to, Expr::Number(500.0), "the bar's end onto Right");
    let offered = doc(&app).dims.shown.offer_at().expect("its padlock, open");
    click_at(&mut app, (offered.x, offered.y));
    let lock = dimensions(&app).last().cloned().expect("locked");
    assert!(lock.alignment && lock.refs == vec![DimRef::Plane(g(RIGHT)), DimRef::Form(g(BAR), Extent::End)]);
    assert!(doc(&app).dims.align_lock.is_none(), "the padlock is used");
}

#[test]
fn an_l_shapes_handles_sit_at_its_edges_but_the_locked_one_and_a_tool_in_hand_hides_them() {
    let mut app = ell();
    assert!(doc(&app).handles.shown.shape.is_empty(), "nothing selected, no handles");
    select_form(&mut app, 0);
    assert_eq!(doc(&app).handles.shown.shape.len(), 5, "the west side is locked to West");
    for m in [[500.0, 0.0], [1000.0, 250.0], [750.0, 500.0], [500.0, 750.0], [250.0, 1000.0]] {
        handle_at(&app, [m[0], m[1], 0.0]);
    }
    assert!(doc(&app).handles.shown.shape.iter().all(|h| h.blocked.is_none()));
    // A tool in hand: no handles.
    assert!(app.family_dimension_tool(DimKind::Aligned));
    assert!(doc(&app).handles.shown.shape.is_empty(), "a tool in hand");
}

#[test]
fn a_drag_offsets_the_edge_its_neighbours_follow_and_it_is_one_step_undone_and_redone() {
    let mut app = ell();
    select_form(&mut app, 0);
    let before = ends(&app, 0);
    // The notch's floor (y 500) up 200: the east side runs to 700, the notch's wall starts there.
    drag_handle(&mut app, [750.0, 500.0, 0.0], [0.0, 200.0, 0.0]);
    let after = ends(&app, 0);
    let rise = after[2][1] - 500.0;
    assert!((rise - 200.0).abs() < 15.0, "{after:?} {:?}", app.message);
    assert_eq!([after[0], after[4], after[5]], [before[0], before[4], before[5]]);
    assert!((after[1][3] - after[2][1]).abs() < 1e-6 && (after[3][1] - after[2][1]).abs() < 1e-6, "the neighbours follow: {after:?}");
    // The bottom down 100: its ends slide along the west side (locked to West) and the east, which still hold.
    drag_handle(&mut app, [500.0, 0.0, 0.0], [0.0, -100.0, 0.0]);
    let low = ends(&app, 0);
    assert!(low[0][1] < -50.0 && low[0][0] == 0.0 && low[0][2] == 1000.0, "{low:?} {:?}", app.message);
    // Undo takes back the bottom's drag alone, then the floor's; Redo does the floor's again.
    assert!(app.family_undo());
    assert_eq!(ends(&app, 0), after);
    assert!(app.family_undo());
    assert_eq!(ends(&app, 0), before);
    assert!(app.family_redo());
    assert_eq!(ends(&app, 0), after);
}

#[test]
fn a_labelled_edge_drags_its_label_and_a_drag_leaving_no_profile_is_refused_and_the_form_stays() {
    let mut app = ell();
    select_form(&mut app, 0);
    let before = ends(&app, 0);
    // The east side's distance from West is Len's: out 200, Len is 1200 for the type.
    drag_handle(&mut app, [1000.0, 250.0, 0.0], [200.0, 0.0, 0.0]);
    let len = family(&app).types["T"].get("Len").and_then(Value::as_f64);
    assert!(len.is_some_and(|x| (x - 1200.0).abs() < 15.0), "{len:?} {:?}", app.message);
    assert!(app.family_undo());
    assert_eq!(ends(&app, 0), before);
    assert!(!family(&app).types["T"].contains_key("Len"));
    // The notch's wall (x 500) right past the east side: the floor would turn back on itself where it is let go.
    drag_handle(&mut app, [500.0, 750.0, 0.0], [800.0, 0.0, 0.0]);
    assert!(app.message.as_deref().is_some_and(|m| m.contains("can't take")), "{:?}", app.message);
    assert_eq!(ends(&app, 0), before);
    assert!(!doc(&app).unsaved(), "no step, nothing unsaved");
}

#[test]
fn escape_gives_up_a_handle_held_and_nothing_is_written() {
    let mut app = ell();
    select_form(&mut app, 0);
    let before = ends(&app, 0);
    let from = handle_at(&app, [750.0, 500.0, 0.0]);
    press(&mut app, from);
    assert!(doc(&app).handles.held.is_some(), "held");
    follow(&mut app, from, (from.0, from.1 - 30.0));
    assert!(app.family_escape());
    assert!(doc(&app).handles.held.is_none());
    lift(&mut app, from, (from.0, from.1 - 30.0));
    settle(&mut app);
    assert_eq!(ends(&app, 0), before);
    assert!(!doc(&app).unsaved());
}

#[test]
fn pivot_pins_a_selected_line_where_two_planes_cross_and_its_grip_swings_it_within_its_limits() {
    let mut app = opened(
        &json!({"name": "Swing", "category": "generic", "parameters": [{"name": "Swing Angle", "kind": "angle", "value": 0}],
            "types": {"Shut": {"Swing Angle": 0}, "Half": {"Swing Angle": 45}},
            "ref_planes": [{"guid": HINGE, "name": "Hinge", "start": [-450, -1500, 0], "end": [-450, 1500, 0], "up": [0, 0, 1]}],
            "ref_lines": [{"guid": LEAF, "start": [-450, 0, 0], "end": [450, 0, 0]}],
            "forms": [{"host": {"line": LEAF, "face": "vertical"}, "profile": [[0, 0], [900, 0], [900, 2000], [0, 2000]], "to": 40}]}),
        "Swing",
    );
    // A click on the line selects it; Pivot, then a click near where Hinge crosses Center (Front/Back): pinned there, at its start.
    click(&mut app, [100.0, 0.0, 0.0]);
    assert_eq!(doc(&app).selected_line(), Some(g(LEAF)));
    assert!(app.family_pivot_tool());
    click(&mut app, [-447.0, 2.0, 0.0]);
    let pivot = doc(&app).draft_pivot(g(LEAF)).cloned().expect("a pivot");
    assert!(matches!(pivot.to, bimcraft_core::family::PivotPoint::Crossing(..)), "{:?}", pivot.to);
    assert_eq!(pivot.at, bimcraft_core::family::PivotAt::Start);
    assert!(doc(&app).dims.tool.is_none(), "the click used the tool");
    // Its Swing Angle tied to the parameter, limits 0 to 90 (the Properties rows' job).
    let tied = app.families.active_doc_mut().expect("a document").change_pivot(g(LEAF), |slot| {
        if let Some(p) = slot {
            p.parameter = Some("Swing Angle".to_string());
            p.min = Some(0.0);
            p.max = Some(90.0);
        }
    });
    assert!(tied.is_ok(), "{tied:?}");
    settle(&mut app);
    // The rotate grip, at the far end, dragged to 30 degrees: the parameter takes it, for the type previewed.
    let round = |deg: f64| [-450.0 + 900.0 * deg.to_radians().cos(), 900.0 * deg.to_radians().sin(), 0.0];
    let grip = doc(&app).handles.shown.grips.first().map(|(_, p)| (p.x, p.y)).expect("a grip shown");
    let to = screen(&app, round(30.2));
    drag_screen(&mut app, grip, to);
    assert_eq!(family(&app).types["Half"]["Swing Angle"].as_f64(), Some(30.0), "{:?}", app.message);
    // Past its maximum it stops there.
    let grip = doc(&app).handles.shown.grips.first().map(|(_, p)| (p.x, p.y)).expect("a grip shown");
    let to = screen(&app, round(140.0));
    drag_screen(&mut app, grip, to);
    assert_eq!(family(&app).types["Half"]["Swing Angle"].as_f64(), Some(90.0));
}

#[test]
fn with_no_document_shown_the_handlers_do_nothing() {
    let mut app = App::sample();
    assert!(!app.family_dimension_tool(DimKind::Aligned) && !app.family_align_tool() && !app.family_pivot_tool());
    assert!(!app.family_gesture(Gesture::Down, (1.0, 1.0), (1.0, 1.0), How::Replace));
    assert!(!app.family_scene_gesture(Gesture::Down, (1.0, 1.0), (1.0, 1.0)));
    assert!(!app.family_cancel_drag() && !app.family_refresh() && !app.family_dims_click((1.0, 1.0), How::Replace));
    app.family_set_label(None);
    app.family_create_ok();
    app.family_answer_unsatisfied(true);
}

fn typed(app: &mut App, letters: &str) {
    for c in letters.chars() {
        app.family_key(&KeyEvent { key: Key::Text(c.to_string()), mods: Mods::default() });
    }
}

#[test]
fn with_the_constraints_dialog_open_a_letter_arms_no_tool_and_escape_closes_it() {
    let mut app = boxed(json!([]));
    if let Some(d) = app.families.active_doc_mut() {
        let why = Unsat { message: "Constraints are not satisfied: test".into(), dims: Vec::new(), over: false };
        d.ask_unsatisfied(why, Retry::Patch(json!({})));
    }
    typed(&mut app, "ALDI");
    assert!(doc(&app).dims.tool.is_none(), "a letter under the dialog arms nothing");
    assert!(doc(&app).dims.unsatisfied.is_some());
    assert!(app.family_key(&KeyEvent { key: Key::Escape, mods: Mods::default() }));
    assert!(doc(&app).dims.unsatisfied.is_none(), "Escape closed it");
}

#[test]
fn di_and_al_are_the_documents_shortcuts_and_escape_puts_the_tool_down() {
    let mut app = boxed(json!([]));
    typed(&mut app, "DI");
    assert_eq!(doc(&app).dims.tool, Some(Tool::Dimension(DimKind::Aligned)));
    typed(&mut app, "AL");
    assert_eq!(doc(&app).dims.tool, Some(Tool::Align));
    assert!(app.family_key(&KeyEvent { key: Key::Escape, mods: Mods::default() }));
    assert!(doc(&app).dims.tool.is_none());
}
