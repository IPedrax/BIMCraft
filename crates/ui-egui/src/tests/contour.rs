//! The one contour path of a new floor, roof and Framing System: the Roof tool opens an empty Boundary Line sketch, Finish
//! makes one element with that target's own parameters, Cancel changes nothing, and a Framing System is made without a
//! temporary element.

use super::*;
use bimcraft_core::sketch::SketchLine;

fn contour(h: &Harness<BimApp>) -> Option<crate::contour::ContourTarget> {
    match h.state().sketch.as_ref().map(|sk| sk.of) {
        Some(crate::sketch::Of::Contour(draft)) => Some(draft.target),
        _ => None,
    }
}

fn rectangle(h: &mut Harness<BimApp>, a: P2, b: P2) {
    press(h, "Rectangle");
    click(h, a);
    click(h, b);
}

#[test]
fn the_roof_tool_draws_its_own_contour_and_finish_makes_one_roof_in_one_step() {
    let mut h = app(BOX);
    assert!(ids(&h, "roof").is_empty());
    press(&mut h, "Roof");
    assert!(matches!(contour(&h), Some(crate::contour::ContourTarget::Roof { .. })), "Boundary Line at once");
    assert!(h.query_by_label("Modify | Create Roof Footprint").is_some());
    assert!(h.query_by_label("Overhang:").is_none(), "a sketched line is the roof's edge: no overhang is added to it");
    rectangle(&mut h, P2(1000.0, 1000.0), P2(7000.0, 5000.0));
    let steps = h.state().session.history().len();
    press(&mut h, "Finish Edit Mode");
    assert!(h.state().sketch.is_none(), "{}", h.state().status.text);
    let roofs = ids(&h, "roof");
    assert_eq!(roofs.len(), 1, "{}", h.state().status.text);
    assert_eq!(field(&h, roofs[0], "overhang"), json!(0.0), "the roof ends where its sketch does");
    assert_eq!(h.state().selection, roofs, "selected, as Revit leaves it");
    assert_eq!(h.state().session.history().len(), steps + 1, "one undo step");
}

#[test]
fn cancelling_a_roof_contour_leaves_the_model_as_it_was() {
    let mut h = app(BOX);
    let steps = h.state().session.history().len();
    press(&mut h, "Roof");
    rectangle(&mut h, P2(1000.0, 1000.0), P2(7000.0, 5000.0));
    press(&mut h, "Cancel Edit Mode");
    assert!(h.state().sketch.is_none());
    assert!(ids(&h, "roof").is_empty(), "nothing was made");
    assert_eq!(h.state().session.history().len(), steps, "nothing was recorded");
}

#[test]
fn a_roof_contour_with_an_inner_loop_makes_courtyards() {
    let mut h = app(BOX);
    press(&mut h, "Roof");
    rectangle(&mut h, P2(1000.0, 1000.0), P2(7000.0, 5000.0));
    rectangle(&mut h, P2(2000.0, 2000.0), P2(6000.0, 4000.0));
    press(&mut h, "Finish Edit Mode");
    let roofs = ids(&h, "roof");
    assert_eq!(roofs.len(), 1, "{}", h.state().status.text);
    assert_eq!(field(&h, roofs[0], "courtyards").as_array().map(Vec::len), Some(1));
}

#[test]
fn moving_a_framing_system_moves_its_contour() {
    let mut h = app("framing_system {\"kind\": \"manual\", \"name\": \"S\", \"outline\": [[0, 0], [4000, 0], [4000, 3000], [0, 3000]]}");
    let system = ids(&h, "framingsystem")[0];
    h.state_mut().run("move", json!({"ids": [system], "by": [1000, 500]}));
    h.run();
    assert_eq!(field(&h, system, "outline")[0], json!([1000.0, 500.0]), "{}", h.state().status.text);
}

#[test]
fn moving_a_shaft_moves_its_inner_contour() {
    let mut h = app(&format!(
        "{BOX}\nshaft {{\"level\": 100000, \"boundary\": [[1000, 1000], [5000, 1000], [5000, 3000], [1000, 3000]], \
         \"openings\": [[[2000, 1500], [4000, 1500], [4000, 2500], [2000, 2500]]]}}"
    ));
    let shaft = ids(&h, "shaft")[0];
    let before = field(&h, shaft, "openings");
    h.state_mut().run("move", json!({"ids": [shaft], "by": [1000, 500]}));
    h.run();
    assert_eq!(field(&h, shaft, "boundary")[0], json!([2000.0, 1500.0]));
    assert_eq!(field(&h, shaft, "openings")[0][0], json!([3000.0, 2000.0]), "the hole moved with the shaft; before it was {before}");
}

#[test]
fn a_framing_system_is_made_only_at_finish_and_keeps_a_hole() {
    let mut h = app(BOX);
    let steps = h.state().session.history().len();
    h.state_mut().new_framing_system();
    h.run();
    assert!(ids(&h, "framingsystem").is_empty(), "no temporary element while drawing");
    press(&mut h, "Cancel Edit Mode");
    assert!(ids(&h, "framingsystem").is_empty(), "Cancel deletes nothing, because nothing was made");
    assert_eq!(h.state().session.history().len(), steps);

    h.state_mut().new_framing_system();
    h.run();
    let corners = [P2(0.0, 0.0), P2(4000.0, 0.0), P2(4000.0, 4000.0), P2(0.0, 4000.0)];
    h.state_mut().sketch.as_mut().expect("its contour is being drawn").lines =
        (0..4).map(|i| SketchLine::new(corners[i], corners[(i + 1) % 4])).collect();
    press(&mut h, "Finish Edit Mode");
    assert_eq!(ids(&h, "framingsystem").len(), 1, "{}", h.state().status.text);

    // A Framing System keeps a hole in its contour: no members are laid in it.
    h.state_mut().new_framing_system();
    h.run();
    let outer = [P2(0.0, 0.0), P2(4000.0, 0.0), P2(4000.0, 4000.0), P2(0.0, 4000.0)];
    let inner = [P2(1000.0, 1000.0), P2(3000.0, 1000.0), P2(3000.0, 3000.0), P2(1000.0, 3000.0)];
    let mut lines: Vec<SketchLine> = (0..4).map(|i| SketchLine::new(outer[i], outer[(i + 1) % 4])).collect();
    lines.extend((0..4).map(|i| SketchLine::new(inner[i], inner[(i + 1) % 4])));
    h.state_mut().sketch.as_mut().expect("its contour is being drawn").lines = lines;
    press(&mut h, "Finish Edit Mode");
    assert!(h.state().sketch.is_none(), "{}", h.state().status.text);
    let systems = ids(&h, "framingsystem");
    assert_eq!(systems.len(), 2, "the hole is kept, not refused");
    assert_eq!(field(&h, systems[1], "holes").as_array().map(Vec::len), Some(1));
}

#[test]
fn edit_boundary_with_an_island_makes_another_floor_in_one_step() {
    let mut h = app(BOX);
    press(&mut h, "Floor");
    rectangle(&mut h, P2(1000.0, 1000.0), P2(7000.0, 5000.0));
    press(&mut h, "Finish Edit Mode");
    let original = ids(&h, "floor")[0];
    press(&mut h, "Modify | Floors");
    press(&mut h, "Edit Boundary");
    rectangle(&mut h, P2(2000.0, 2000.0), P2(6000.0, 4000.0));
    rectangle(&mut h, P2(3000.0, 2500.0), P2(5000.0, 3500.0));
    let steps = h.state().session.history().len();
    press(&mut h, "Finish Edit Mode");
    assert!(h.state().sketch.is_none(), "{}", h.state().status.text);
    assert_eq!(ids(&h, "floor").len(), 2, "the island is another floor");
    assert_eq!(field(&h, original, "openings").as_array().map(Vec::len), Some(1), "the outer floor keeps the hole");
    assert_eq!(h.state().selection.len(), 2, "both are selected");
    assert_eq!(h.state().session.history().len(), steps + 1, "one undo step");
    h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    h.run();
    assert_eq!(ids(&h, "floor").len(), 1, "one undo takes the island back");
}

#[test]
fn a_roof_contour_with_an_island_makes_two_roofs() {
    let mut h = app(BOX);
    press(&mut h, "Roof");
    rectangle(&mut h, P2(1000.0, 1000.0), P2(7000.0, 5000.0));
    rectangle(&mut h, P2(2000.0, 2000.0), P2(6000.0, 4000.0));
    rectangle(&mut h, P2(3000.0, 2500.0), P2(5000.0, 3500.0));
    press(&mut h, "Finish Edit Mode");
    assert!(h.state().sketch.is_none(), "{}", h.state().status.text);
    assert_eq!(ids(&h, "roof").len(), 2, "the island is another roof");
}

#[test]
fn a_framing_contour_with_an_island_makes_two_systems() {
    let mut h = app(BOX);
    h.state_mut().new_framing_system();
    h.run();
    let outer = [P2(0.0, 0.0), P2(4000.0, 0.0), P2(4000.0, 4000.0), P2(0.0, 4000.0)];
    let hole = [P2(1000.0, 1000.0), P2(3000.0, 1000.0), P2(3000.0, 3000.0), P2(1000.0, 3000.0)];
    let island = [P2(1500.0, 1500.0), P2(2500.0, 1500.0), P2(2500.0, 2500.0), P2(1500.0, 2500.0)];
    let mut lines: Vec<SketchLine> = (0..4).map(|i| SketchLine::new(outer[i], outer[(i + 1) % 4])).collect();
    lines.extend((0..4).map(|i| SketchLine::new(hole[i], hole[(i + 1) % 4])));
    lines.extend((0..4).map(|i| SketchLine::new(island[i], island[(i + 1) % 4])));
    h.state_mut().sketch.as_mut().expect("its contour is being drawn").lines = lines;
    press(&mut h, "Finish Edit Mode");
    assert!(h.state().sketch.is_none(), "{}", h.state().status.text);
    let systems = ids(&h, "framingsystem");
    assert_eq!(systems.len(), 2, "the island is another system");
    assert_eq!(field(&h, systems[0], "holes").as_array().map(Vec::len), Some(1), "the outer system keeps the hole");
}
