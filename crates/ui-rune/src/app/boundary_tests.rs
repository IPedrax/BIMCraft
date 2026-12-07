//! The project's sketch mode through the app, with no window: clicks at model points, Finish and Cancel Edit Mode, Edit Boundary.

use bimcraft_core::draw::Shape;
use bimcraft_core::engine::Session;
use bimcraft_core::geom::{self, P2};
use bimcraft_core::ids::Id;
use bimcraft_core::model::Element;

use crate::app::App;
use crate::boundary::Of;
use crate::select::How;
use crate::views::ViewKind;

/// An 8 by 6 m box of walls on the first level, and nothing else.
const BOX: &str = r#"wall {"points": [[0,0],[8000,0],[8000,6000],[0,6000]], "closed": true}"#;

fn with(script: &str) -> App {
    let mut session = Session::new();
    session.script(script).expect("the test's project");
    App::new(session)
}

fn click(app: &mut App, p: P2) {
    let (x, y) = app.camera.view(app.size.0, app.size.1).px(p);
    app.release((x, y), (x, y), How::Replace);
}

fn drag(app: &mut App, from: P2, to: P2) {
    let view = app.camera.view(app.size.0, app.size.1);
    let (a, b) = (view.px(from), view.px(to));
    app.boundary_press(a.0, a.1);
    app.sweep(a, b);
    app.release(a, b, How::Replace);
}

fn rectangle(app: &mut App, a: P2, b: P2) {
    app.boundary_tool(Some(Shape::Rectangle));
    click(app, a);
    click(app, b);
}

fn ids(app: &App, category: &str) -> Vec<Id> {
    app.session.model.elements.iter().filter(|(_, e)| e.category() == category).map(|(id, _)| *id).collect()
}

fn field(app: &App, id: Id, key: &str) -> serde_json::Value {
    bimcraft_core::element_json(&app.session.model, id)[key].clone()
}

fn structural(app: &App, id: Id) -> bool {
    matches!(app.session.model.elements.get(id), Some(Element::Floor(f)) if f.structural)
}

fn lines(app: &App) -> usize {
    app.boundary.as_ref().map_or(0, |b| b.draft.lines.lines.len())
}

#[test]
fn the_floor_tool_sketches_at_once_and_only_finish_makes_the_floor_of_what_was_drawn() {
    let mut app = with(BOX);
    app.set_tool("floor");
    assert_eq!(app.boundary.as_ref().map(|b| b.of), Some(Of::New("floor")), "{:?}", app.message);
    rectangle(&mut app, P2(1000.0, 1000.0), P2(7000.0, 5000.0));
    assert_eq!((lines(&app), ids(&app, "floor").len()), (4, 0), "drawn, not yet made");
    assert!(app.finish_boundary(), "{:?}", app.message);
    let made = ids(&app, "floor");
    assert_eq!(made.len(), 1);
    assert_eq!(field(&app, made[0], "area_m2"), serde_json::json!(24.0));
    assert!(!structural(&app, made[0]));
    assert!(app.boundary.is_none() && app.tool.is_none(), "back to Modify");
    assert_eq!(app.selection, made, "what was made is selected");
    assert!(app.undo());
    assert!(ids(&app, "floor").is_empty(), "one step");
}

#[test]
fn floor_structural_sketches_a_slab_that_carries_load() {
    let mut app = with(BOX);
    app.set_tool("floor_structural");
    rectangle(&mut app, P2(1000.0, 1000.0), P2(7000.0, 5000.0));
    assert!(app.finish_boundary(), "{:?}", app.message);
    assert!(structural(&app, ids(&app, "floor")[0]));
}

#[test]
fn ceiling_roof_and_shaft_are_sketched_with_what_their_options_bar_says() {
    let mut app = with(BOX);
    // The Ceiling tool still makes one in the room clicked; Sketch Ceiling draws its outline instead.
    app.set_tool("ceiling");
    assert!(app.boundary.is_none());
    assert!(app.start_boundary("ceiling"));
    app.bar.fields.iter_mut().find(|f| f.key == "ceiling.height").expect("its height").edit = rune::TextEdit::new("2400");
    rectangle(&mut app, P2(1000.0, 1000.0), P2(7000.0, 5000.0));
    assert!(app.finish_boundary(), "{:?}", app.message);
    assert_eq!(field(&app, ids(&app, "ceiling")[0], "offset"), serde_json::json!(2400.0));

    app.set_tool("roof");
    app.bar.fields.iter_mut().find(|f| f.key == "roof.overhang").expect("its overhang").edit = rune::TextEdit::new("0");
    rectangle(&mut app, P2(1000.0, 1000.0), P2(7000.0, 5000.0));
    assert!(app.finish_boundary(), "{:?}", app.message);
    let roof = ids(&app, "roof")[0];
    let above = app.session.model.level_above(app.level.expect("a level"));
    let Some(Element::Roof(r)) = app.session.model.elements.get(roof) else { panic!("a roof") };
    assert_eq!(Some(r.level), above, "a roof stands on the level above the plan");
    assert_eq!(field(&app, roof, "slope"), serde_json::json!(30.0));

    app.set_tool("shaft");
    rectangle(&mut app, P2(3000.0, 2000.0), P2(4000.0, 4000.0));
    assert!(app.finish_boundary(), "{:?}", app.message);
    let shaft = ids(&app, "shaft")[0];
    assert_eq!(field(&app, shaft, "area_m2"), serde_json::json!(2.0));
    let Some(Element::Shaft(sh)) = app.session.model.elements.get(shaft) else { panic!("a shaft") };
    assert_eq!(sh.top_level, above, "up to the next level");
}

#[test]
fn finish_names_what_is_wrong_marks_the_lines_and_keeps_sketching_and_cancel_changes_nothing() {
    let mut app = with(BOX);
    let before = std::sync::Arc::clone(&app.session.model);
    app.set_tool("floor");
    assert!(!app.finish_boundary());
    assert!(app.message.as_deref().is_some_and(|m| m.contains("no lines")), "{:?}", app.message);
    app.boundary_tool(Some(Shape::Line));
    click(&mut app, P2(1000.0, 1000.0));
    click(&mut app, P2(7000.0, 1000.0));
    click(&mut app, P2(7000.0, 5000.0));
    assert!(!app.finish_boundary());
    assert!(app.message.as_deref().is_some_and(|m| m.contains("open")), "{:?}", app.message);
    assert!(app.boundary.as_ref().is_some_and(|b| !b.draft.lines.wrong.is_empty()), "the lines at fault are marked");
    app.cancel_boundary();
    assert!(app.boundary.is_none() && app.tool.is_none() && app.message.is_none());
    assert!(std::sync::Arc::ptr_eq(&before, &app.session.model), "the model was never touched");
}

#[test]
fn an_island_in_a_hole_is_another_floor_made_in_the_same_step() {
    let mut app = with(BOX);
    app.set_tool("floor");
    rectangle(&mut app, P2(1000.0, 1000.0), P2(7000.0, 5000.0));
    rectangle(&mut app, P2(2000.0, 2000.0), P2(6000.0, 4000.0));
    rectangle(&mut app, P2(3000.0, 2500.0), P2(5000.0, 3500.0));
    assert!(app.finish_boundary(), "{:?}", app.message);
    assert_eq!(ids(&app, "floor").len(), 2);
    assert_eq!(app.selection.len(), 2);
    assert!(app.undo());
    assert!(ids(&app, "floor").is_empty());
}

#[test]
fn edit_boundary_brings_the_lines_back_with_their_ids_and_finish_redraws_in_one_step() {
    let mut app = with(BOX);
    app.set_tool("floor");
    rectangle(&mut app, P2(1000.0, 1000.0), P2(7000.0, 5000.0));
    assert!(app.finish_boundary());
    let floor = ids(&app, "floor")[0];
    app.select(vec![floor]);
    assert!(app.can_edit_boundary() && app.edit_boundary(), "{:?}", app.message);
    assert_eq!(app.boundary.as_ref().map(|b| b.of), Some(Of::Edit(floor)));
    let kept: Vec<Id> = app.boundary.as_ref().map(|b| b.draft.lines.lines.iter().map(|l| l.id).collect()).unwrap_or_default();
    assert_eq!(kept.len(), 4);
    assert!(kept.iter().all(|id| *id != 0), "{kept:?}");
    assert!(app.selection.is_empty(), "the element is the sketch while it is edited");
    rectangle(&mut app, P2(2000.0, 2000.0), P2(3000.0, 3000.0));
    assert!(app.finish_boundary(), "{:?}", app.message);
    assert_eq!(field(&app, floor, "area_m2"), serde_json::json!(23.0));
    assert_eq!(app.selection, vec![floor]);
    assert!(app.undo());
    assert_eq!(field(&app, floor, "area_m2"), serde_json::json!(24.0));
}

#[test]
fn edit_boundary_is_offered_for_a_ceiling_a_roof_and_a_shaft_and_for_nothing_else() {
    let mut app = with(&format!(
        r#"{BOX}
ceiling {{"boundary": [[1000,1000],[7000,1000],[7000,5000],[1000,5000]]}}
roof {{"boundary": [[1000,1000],[7000,1000],[7000,5000],[1000,5000]]}}
shaft {{"boundary": [[3000,2000],[4000,2000],[4000,4000],[3000,4000]]}}"#
    ));
    for category in ["ceiling", "roof", "shaft"] {
        let id = ids(&app, category)[0];
        app.select(vec![id]);
        assert!(app.edit_boundary(), "{category}: {:?}", app.message);
        assert!(lines(&app) >= 4, "{category}");
        assert!(app.finish_boundary(), "{category}: {:?}", app.message);
        assert_eq!(app.selection, vec![id], "{category}");
    }
    let wall = ids(&app, "wall")[0];
    app.select(vec![wall]);
    assert!(!app.can_edit_boundary() && !app.edit_boundary() && app.boundary.is_none());
}

#[test]
fn cancelling_an_edit_leaves_the_element_as_it_was_and_selects_it_again() {
    let mut app = with(&format!(
        r#"{BOX}
floor {{"boundary": [[1000,1000],[7000,1000],[7000,5000],[1000,5000]]}}"#
    ));
    let floor = ids(&app, "floor")[0];
    app.select(vec![floor]);
    assert!(app.edit_boundary(), "{:?}", app.message);
    app.boundary_tool(None);
    click(&mut app, P2(4000.0, 1000.0));
    assert!(app.delete_selection(), "Delete takes the picked line, not the floor");
    assert_eq!(lines(&app), 3);
    app.cancel_boundary();
    assert_eq!(app.selection, vec![floor]);
    assert_eq!(field(&app, floor, "area_m2"), serde_json::json!(24.0));
}

#[test]
fn the_sketch_keeps_its_plan_its_tool_and_its_undo() {
    let mut app = with(BOX);
    app.set_tool("floor");
    rectangle(&mut app, P2(1000.0, 1000.0), P2(7000.0, 5000.0));
    app.set_tool("wall");
    assert_eq!(app.tool, Some("floor"), "another tool waits for the sketch");
    assert!(app.message.is_some());
    let view = app.view;
    let other = app.levels.iter().map(|(id, _)| *id).find(|id| Some(*id) != app.level).expect("a second level");
    assert!(!app.open_view(ViewKind::Plan(other)));
    assert_eq!(app.view, view, "the sketch stays in its plan");
    let model = std::sync::Arc::clone(&app.session.model);
    assert!(app.undo(), "Ctrl+Z is the sketch's own");
    assert_eq!(lines(&app), 0);
    assert!(std::sync::Arc::ptr_eq(&model, &app.session.model));
    // Escape: the points of the shape, then the tool (Modify); the sketch stays open.
    app.boundary_tool(Some(Shape::Line));
    click(&mut app, P2(1000.0, 1000.0));
    assert!(app.escape() && app.escape());
    assert!(app.boundary.as_ref().is_some_and(|b| b.draft.tool.is_none() && b.draft.points.is_empty()));
}

#[test]
fn a_picked_lines_end_is_dragged_and_the_lines_joined_there_follow() {
    let mut app = with(BOX);
    app.set_tool("floor");
    rectangle(&mut app, P2(1000.0, 1000.0), P2(6000.0, 5000.0));
    app.boundary_tool(None);
    click(&mut app, P2(3000.0, 1000.0));
    drag(&mut app, P2(6000.0, 1000.0), P2(7000.0, 1000.0));
    assert!(app.finish_boundary(), "{:?}", app.message);
    // The corner moved 1 m out: a trapezium of 6 and 5 m sides, 4 m apart.
    assert_eq!(field(&app, ids(&app, "floor")[0], "area_m2"), serde_json::json!(22.0));
}

#[test]
fn pick_walls_lays_a_line_on_each_walls_near_face_and_they_meet_at_the_corners() {
    let mut app = with(BOX);
    app.set_tool("floor");
    app.boundary_tool(Some(Shape::PickFaces));
    // The inner half of each wall, which is 200 mm thick about its location line.
    for p in [P2(4000.0, 50.0), P2(7950.0, 3000.0), P2(4000.0, 5950.0), P2(50.0, 3000.0)] {
        click(&mut app, p);
    }
    assert_eq!(lines(&app), 4, "{:?}", app.message);
    assert!(app.finish_boundary(), "{:?}", app.message);
    let floor = ids(&app, "floor")[0];
    let Some(Element::Floor(f)) = app.session.model.elements.get(floor) else { panic!("a floor") };
    let area = geom::area(&f.boundary).abs() / 1e6;
    assert!(area > 40.0 && area < 48.0, "inside the walls' location lines: {area}");
}

#[test]
fn walls_outline_puts_the_walls_outline_in_the_sketch_once() {
    let mut app = with(BOX);
    app.set_tool("floor");
    app.boundary_walls_outline();
    assert_eq!(lines(&app), 4, "{:?}", app.message);
    app.boundary_walls_outline();
    assert_eq!(lines(&app), 4, "the same outline is not drawn twice");
    assert!(app.finish_boundary(), "{:?}", app.message);
    assert_eq!(ids(&app, "floor").len(), 1);
}

#[test]
fn a_replaced_project_drops_the_sketch_and_a_view_with_no_plan_starts_none() {
    let mut app = with(BOX);
    app.set_tool("shaft");
    app.forget_old_project();
    assert!(app.boundary.is_none() && app.tool.is_none());
    assert!(app.open_view(ViewKind::View3D(None)));
    app.set_tool("floor");
    assert!(app.boundary.is_none() && app.tool.is_none());
    assert!(app.message.is_some(), "it says to open a plan");
}
