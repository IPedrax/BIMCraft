//! The family window's sketch mode with no window: Create starts on the plane the view faces, the pointer's clicks over a plan or {3D} draw,
//! Finish makes the form and a refusal is said in the strip with the sketch still open, the keys are the sketch's while it is open, a grip
//! and a box work with Modify, the Dimension tool measures two lines, and an edit follows the view that sees its plane.

use std::collections::BTreeMap;
use std::time::Duration;

use bimcraft_core::draw::Shape;
use bimcraft_core::family::forms::FormKind;
use bimcraft_core::family::views::{Side, Which};
use bimcraft_core::family::{CENTER_FRONT_BACK, Category, DimKind, PlaneRef, REF_LEVEL};
use bimcraft_core::geom::P2;
use rune::{Key, KeyEvent, Mods};

use super::*;
use crate::family::FamilyDoc;
use crate::family::select::Picked;
use crate::family::sketch::{FormSketch, Part, SketchField, plane};

/// A new piece of furniture, its canvas 640 x 480.
fn opened() -> App {
    let mut app = App::sample();
    assert!(app.new_family(Category::Furniture));
    app.family_resize(640.0, 480.0);
    app
}

fn doc(app: &App) -> &FamilyDoc {
    app.families.active_doc().expect("a document")
}

fn sk(app: &App) -> &FormSketch {
    doc(app).sketch.form.as_ref().expect("a form is sketched")
}

/// Asks and polls until the plan or elevation shown is made.
fn made(app: &mut App) {
    for _ in 0..2000 {
        app.ask_family_view();
        if let Some(d) = app.families.active_doc_mut() {
            d.views.poll();
            if d.views.current().is_some() && !d.views.busy() {
                return;
            }
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("the view was never made: {:?}", app.families.active_doc().and_then(|d| d.views.error.clone()));
}

/// Asks and polls until {3D} has its picture.
fn pictured(app: &mut App) {
    for _ in 0..2000 {
        app.ask_family_scene();
        if let Some(d) = app.families.active_doc_mut() {
            d.scene.poll();
            if !d.scene.busy() && d.scene.orbit.frame.is_some() && d.scene.staged.is_some() {
                return;
            }
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("{{3D}} was never made");
}

/// Plane point `q` of the plane being sketched on, where the view shown draws it on the canvas.
fn at(app: &App, q: P2) -> Pt {
    let d = doc(app);
    let frame = sk(app).frame(d.family().expect("a family"), &d.sketch_values()).expect("a plane");
    if d.scene.on {
        plane::in_3d(&d.scene.camera().expect("a picture"), &frame, q).expect("on screen")
    } else {
        plane::in_made(d.views.current().expect("a view"), &frame, q)
    }
}

/// The pointer over plane point `q`, then a click there.
fn click(app: &mut App, x: f64, y: f64) {
    let p = at(app, P2(x, y));
    app.family_sketch_hover(p.0, p.1, false);
    app.family_sketch_click(p.0, p.1, false);
}

fn rectangle(app: &mut App, a: (f64, f64), b: (f64, f64)) {
    app.family_sketch_tool(Some(Shape::Rectangle), false);
    click(app, a.0, a.1);
    click(app, b.0, b.1);
}

fn key(key: Key, cmd: bool) -> KeyEvent {
    KeyEvent { key, mods: Mods { cmd, ..Mods::default() } }
}

fn lines(app: &App) -> usize {
    sk(app).lines.lines.len()
}

fn forms(app: &App) -> usize {
    doc(app).family().map_or(0, |f| f.forms.len())
}

fn bounds(app: &App, i: usize) -> ([f64; 3], [f64; 3]) {
    let d = doc(app);
    let f = d.family().expect("a family");
    let values = f.values(&d.preview_type(), &BTreeMap::new()).expect("the type's values");
    let shape = f.shapes(&values).into_iter().find(|x| x.index == i).expect("the form builds");
    (shape.min, shape.max)
}

fn near(a: [f64; 3], b: [f64; 3], tol: f64) -> bool {
    a.iter().zip(b).all(|(x, y)| (x - y).abs() <= tol)
}

#[test]
fn create_sketches_on_ref_level_in_a_plan_and_on_the_plane_an_elevation_faces() {
    let mut app = opened();
    assert!(!app.family_sketching());
    assert!(app.family_create_form(FormKind::Extrusion, false));
    assert!(app.family_sketching());
    assert_eq!(sk(&app).host, PlaneRef::Plane(REF_LEVEL));
    assert_eq!(sk(&app).title(), "Modify | Create Extrusion");
    // A second Create while one is open is refused, said.
    assert!(!app.family_create_form(FormKind::Revolve, false));
    assert!(app.message.as_deref().is_some_and(|m| m.contains("Finish or cancel")), "{:?}", app.message);
    app.family_cancel_sketch();
    assert!(!app.family_sketching() && app.message.is_none());
    // In an elevation the plane is the Center plane it faces.
    app.family_show(Which::Elevation(Side::Front));
    assert!(app.family_create_form(FormKind::Revolve, false));
    assert_eq!(sk(&app).host, PlaneRef::Plane(CENTER_FRONT_BACK));
    assert_eq!(sk(&app).title(), "Modify | Create Revolve");
}

#[test]
fn clicks_in_the_plan_draw_a_rectangle_and_finish_makes_one_form_in_one_step() {
    let mut app = opened();
    made(&mut app);
    assert!(app.family_create_form(FormKind::Extrusion, false));
    rectangle(&mut app, (-1000.0, -800.0), (-600.0, -500.0));
    assert_eq!(lines(&app), 4);
    assert_eq!(forms(&app), 1, "nothing in the draft until Finish");
    // The Depth typed in the Options Bar, in the project's units, and taken on Enter.
    let typed = app.session.model.units.length(450.0);
    app.family_sketch_edit(SketchField::Depth).replace_text(typed);
    app.family_sketch_depth();
    assert!(app.message.is_none(), "{:?}", app.message);
    assert!(sk(&app).to.parse::<f64>().is_ok_and(|d| (d - 450.0).abs() < 1e-6), "{:?}", sk(&app).to);
    assert!(app.family_finish_sketch(), "{:?}", app.message);
    assert!(!app.family_sketching());
    assert_eq!(forms(&app), 2);
    let (lo, hi) = bounds(&app, 1);
    assert!(near(lo, [-1000.0, -800.0, 0.0], 1.0) && near(hi, [-600.0, -500.0, 450.0], 1.0), "{lo:?} {hi:?}");
    assert_eq!(doc(&app).selection.items().to_vec(), vec![Picked::Form(1)]);
    // The document's own Undo takes the whole sketch back.
    assert!(app.family_undo());
    assert_eq!(forms(&app), 1);
}

#[test]
fn a_depth_that_is_no_length_is_said_and_the_box_goes_back_to_the_depth_it_has() {
    let mut app = opened();
    assert!(app.family_create_form(FormKind::Extrusion, false));
    app.family_sketch_edit(SketchField::Depth).replace_text("abc");
    app.family_sketch_depth();
    assert!(app.message.as_deref().is_some_and(|m| m.contains("isn't a length")), "{:?}", app.message);
    assert_eq!(sk(&app).to, "250");
    assert_eq!(app.family_sketch_edit(SketchField::Depth).text, "250");
}

#[test]
fn an_open_loop_is_refused_in_the_strip_and_the_sketch_stays_open_with_the_lines_marked() {
    let mut app = opened();
    made(&mut app);
    let before = doc(&app).family().cloned();
    assert!(app.family_create_form(FormKind::Extrusion, false));
    app.family_sketch_tool(Some(Shape::Line), false);
    for (x, y) in [(-1000.0, -800.0), (-600.0, -800.0), (-600.0, -500.0)] {
        click(&mut app, x, y);
    }
    assert!(!app.family_finish_sketch());
    assert!(app.family_sketching());
    assert!(app.message.as_deref().is_some_and(|m| m.contains("open")), "{:?}", app.message);
    assert!(!sk(&app).lines.wrong.is_empty());
    assert_eq!(doc(&app).family().cloned(), before, "the draft as it was");
    app.family_cancel_sketch();
    assert!(!app.family_sketching() && !doc(&app).unsaved());
}

#[test]
fn the_keys_are_the_sketchs_while_it_is_open() {
    let mut app = opened();
    made(&mut app);
    assert!(app.family_create_form(FormKind::Extrusion, false));
    rectangle(&mut app, (-1000.0, -800.0), (-600.0, -500.0));
    assert_eq!(lines(&app), 4);
    // Ctrl+Z takes back the sketch's own last change, never the document's history.
    assert!(app.family_key(&key(Key::Command('z'), true)));
    assert_eq!(lines(&app), 0);
    assert!(!doc(&app).unsaved());
    // Escape lets go of the tool (Rectangle, still in hand), and with Modify it is not taken.
    assert_eq!(sk(&app).tool, Some(Shape::Rectangle));
    assert!(app.family_key(&key(Key::Escape, false)));
    assert_eq!(sk(&app).tool, None);
    assert!(!app.family_key(&key(Key::Escape, false)), "Modify has nothing to let go");
    // Delete takes the lines picked.
    rectangle(&mut app, (-1000.0, -800.0), (-600.0, -500.0));
    app.family_sketch_tool(None, false);
    click(&mut app, -1000.0, -650.0);
    assert_eq!(sk(&app).lines.picked.len(), 1);
    assert!(app.family_key(&key(Key::Delete, false)));
    assert_eq!(lines(&app), 3);
}

#[test]
fn redo_leaves_the_documents_history_alone_while_a_form_is_sketched() {
    let mut app = opened();
    made(&mut app);
    assert!(app.family_create_form(FormKind::Extrusion, false));
    rectangle(&mut app, (-1000.0, -800.0), (-600.0, -500.0));
    assert!(app.family_finish_sketch(), "{:?}", app.message);
    assert!(app.family_undo());
    assert_eq!(forms(&app), 1);
    // The step Undo took back waits; with a sketch open the button, Ctrl+Y and Ctrl+Shift+Z do not bring it back under the sketch.
    assert!(app.family_create_form(FormKind::Extrusion, false));
    assert!(!app.family_redo());
    assert!(app.family_key(&key(Key::Command('y'), true)));
    assert_eq!(forms(&app), 1);
    assert!(app.family_sketching());
    // With the sketch let go, Redo is the document's again.
    app.family_cancel_sketch();
    assert!(app.family_redo());
    assert_eq!(forms(&app), 2);
}

#[test]
fn modify_boxes_lines_and_drags_a_picked_lines_end_with_the_lines_joined_there() {
    let mut app = opened();
    made(&mut app);
    assert!(app.family_create_form(FormKind::Extrusion, false));
    rectangle(&mut app, (-1000.0, -800.0), (-600.0, -500.0));
    app.family_sketch_tool(None, false);
    // A window left to right takes what it holds.
    let (from, to) = (at(&app, P2(-1100.0, -900.0)), at(&app, P2(-500.0, -400.0)));
    assert!(to.0 > from.0);
    app.family_sketch_grab(from.0, from.1);
    app.family_sketch_sweep(from, to);
    assert!(doc(&app).views.rubber.is_some(), "the box is dragged out");
    app.family_sketch_release(from, to, false);
    assert!(doc(&app).views.rubber.is_none());
    assert_eq!(sk(&app).lines.picked.len(), 4);
    // One line picked, its corner dragged down 100: the two lines that meet there follow.
    app.family_sketch_tool(None, false);
    click(&mut app, -1000.0, -650.0);
    assert_eq!(sk(&app).lines.picked.len(), 1);
    let (corner, goal) = (at(&app, P2(-1000.0, -800.0)), at(&app, P2(-1000.0, -900.0)));
    app.family_sketch_grab(corner.0, corner.1);
    assert!(sk(&app).lines.drag.is_some(), "a picked line's end is a grip");
    app.family_sketch_sweep(corner, goal);
    app.family_sketch_release(corner, goal, false);
    assert!(sk(&app).lines.drag.is_none());
    let moved = sk(&app).lines.lines.iter().filter(|l| l.points().iter().any(|p| p.dist(P2(-1000.0, -900.0)) < 1.0)).count();
    assert_eq!(moved, 2);
}

#[test]
fn the_dimension_tool_measures_two_lines_and_the_dimension_is_written_with_the_form() {
    let mut app = opened();
    made(&mut app);
    assert!(app.family_create_form(FormKind::Extrusion, false));
    rectangle(&mut app, (-1000.0, -800.0), (-600.0, -500.0));
    app.family_sketch_dimension(DimKind::Aligned);
    assert!(sk(&app).dimensioning.is_some(), "{:?}", app.message);
    click(&mut app, -1000.0, -650.0);
    assert!(sk(&app).dims.is_empty() && app.message.is_none(), "{:?}", app.message);
    click(&mut app, -600.0, -650.0);
    assert_eq!(sk(&app).dims.len(), 1, "{:?}", app.message);
    assert!(app.family_finish_sketch(), "{:?}", app.message);
    assert_eq!(doc(&app).family().map(|f| f.dimensions.len()), Some(1));
    assert!(app.family_undo());
    assert_eq!(doc(&app).family().map(|f| (f.forms.len(), f.dimensions.len())), Some((1, 0)));
}

#[test]
fn a_view_that_sees_the_plane_edge_on_refuses_a_click_and_the_dimension_tool_and_says_why() {
    let mut app = opened();
    made(&mut app);
    assert!(app.family_create_form(FormKind::Extrusion, false));
    app.family_sketch_tool(Some(Shape::Line), false);
    app.family_show(Which::Elevation(Side::Front));
    made(&mut app);
    app.family_sketch_click(100.0, 100.0, false);
    assert!(app.message.as_deref().is_some_and(|m| m.contains("edge-on")), "{:?}", app.message);
    assert_eq!(lines(&app), 0);
    app.message = None;
    app.family_sketch_dimension(DimKind::Aligned);
    assert!(app.message.as_deref().is_some_and(|m| m.contains("edge-on")), "{:?}", app.message);
    assert!(sk(&app).dimensioning.is_none());
    // In {3D} there is no dimension tool either.
    app.message = None;
    app.family_show_3d();
    app.family_sketch_dimension(DimKind::Aligned);
    assert!(app.message.as_deref().is_some_and(|m| m.contains("{3D}")), "{:?}", app.message);
}

#[test]
fn edit_sketches_a_form_again_in_the_first_view_that_sees_its_plane() {
    let mut app = opened();
    app.family_show(Which::Elevation(Side::Front));
    // The box stands on Ref. Level, which Front sees edge-on: the view gives way to the plan.
    assert!(app.family_edit_form(0), "{:?}", app.message);
    assert_eq!(sk(&app).index, Some(0));
    assert_eq!(sk(&app).title(), "Modify | Edit Extrusion");
    assert_eq!(lines(&app), 4);
    assert_eq!(doc(&app).views.shown, Which::Plan);
    app.family_cancel_sketch();
    assert_eq!(doc(&app).selection.items().to_vec(), vec![Picked::Form(0)]);
    assert_eq!(app.family_selected_form(), Some(0));
    assert!(app.family_edit_selected_form());
    app.family_cancel_sketch();
    assert!(!app.family_edit_form(7), "no such form");
    assert!(app.message.as_deref().is_some_and(|m| m.contains("gone")), "{:?}", app.message);
}

#[test]
fn a_sweeps_profile_needs_the_path_first_and_its_plane_comes_up_in_a_view_that_sees_it() {
    let mut app = opened();
    made(&mut app);
    assert!(app.family_create_form(FormKind::Sweep, false));
    assert!(!app.family_sketch_part(Part::Profile));
    assert!(app.message.as_deref().is_some_and(|m| m.contains("path")), "{:?}", app.message);
    app.family_sketch_tool(Some(Shape::Line), false);
    for (x, y) in [(0.0, 0.0), (1000.0, 0.0), (1000.0, 800.0)] {
        click(&mut app, x, y);
    }
    assert_eq!(lines(&app), 2);
    assert!(app.family_sketch_part(Part::Profile));
    assert_eq!(sk(&app).title(), "Modify | Sweep > Edit Profile");
    // The path runs east: its profile's plane faces east, which a side elevation sees flat.
    assert!(matches!(doc(&app).views.shown, Which::Elevation(Side::Left | Side::Right)), "{:?}", doc(&app).views.shown);
    assert!(app.family_sketch_part(Part::Main));
    assert_eq!(lines(&app), 2, "the path is back with its lines");
}

#[test]
fn in_3d_the_clicks_land_on_the_plane_through_the_camera_and_a_press_that_turned_it_draws_nothing() {
    let mut app = opened();
    app.family_scene_resize(640.0, 480.0);
    app.family_show_3d();
    pictured(&mut app);
    assert!(app.family_create_form(FormKind::Extrusion, false));
    rectangle(&mut app, (1000.0, 1000.0), (1400.0, 1300.0));
    assert_eq!(lines(&app), 4, "{:?}", app.message);
    assert!(app.family_finish_sketch(), "{:?}", app.message);
    let (lo, hi) = bounds(&app, 1);
    assert!(near(lo, [1000.0, 1000.0, 0.0], 20.0) && near(hi, [1400.0, 1300.0, 250.0], 20.0), "{lo:?} {hi:?}");
    // A press that turned the camera is no click on the plane.
    assert!(app.family_create_form(FormKind::Extrusion, false));
    app.family_sketch_tool(Some(Shape::Line), false);
    let p = at(&app, P2(0.0, 0.0));
    app.families.active_doc_mut().expect("a document").scene.dragged = true;
    app.family_sketch_click_3d(p, p, false);
    assert!(sk(&app).points.is_empty());
    app.family_sketch_click_3d(p, p, false);
    assert_eq!(sk(&app).points.len(), 1, "the next press is a click");
}
