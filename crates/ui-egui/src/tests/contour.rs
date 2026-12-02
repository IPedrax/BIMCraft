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
    rectangle(&mut h, P2(1000.0, 1000.0), P2(7000.0, 5000.0));
    let steps = h.state().session.history().len();
    press(&mut h, "Finish Edit Mode");
    assert!(h.state().sketch.is_none(), "{}", h.state().status.text);
    let roofs = ids(&h, "roof");
    assert_eq!(roofs.len(), 1, "{}", h.state().status.text);
    assert_eq!(field(&h, roofs[0], "overhang"), json!(500.0), "the Options Bar's overhang at Finish");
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
fn a_framing_system_is_made_only_at_finish_and_a_hole_is_refused() {
    let mut h = app("");
    let steps = h.state().session.history().len();
    h.state_mut().new_framing_system();
    assert!(ids(&h, "framingsystem").is_empty(), "no temporary element while drawing");
    press(&mut h, "Cancel Edit Mode");
    assert!(ids(&h, "framingsystem").is_empty(), "Cancel deletes nothing, because nothing was made");
    assert_eq!(h.state().session.history().len(), steps);

    h.state_mut().new_framing_system();
    let corners = [P2(0.0, 0.0), P2(4000.0, 0.0), P2(4000.0, 4000.0), P2(0.0, 4000.0)];
    h.state_mut().sketch.as_mut().expect("its contour is being drawn").lines =
        (0..4).map(|i| SketchLine::new(corners[i], corners[(i + 1) % 4])).collect();
    press(&mut h, "Finish Edit Mode");
    assert_eq!(ids(&h, "framingsystem").len(), 1, "{}", h.state().status.text);

    // A Framing System takes one simple polygon: a hole is refused by the same contour check.
    h.state_mut().new_framing_system();
    let outer = [P2(0.0, 0.0), P2(4000.0, 0.0), P2(4000.0, 4000.0), P2(0.0, 4000.0)];
    let inner = [P2(1000.0, 1000.0), P2(3000.0, 1000.0), P2(3000.0, 3000.0), P2(1000.0, 3000.0)];
    let mut lines: Vec<SketchLine> = (0..4).map(|i| SketchLine::new(outer[i], outer[(i + 1) % 4])).collect();
    lines.extend((0..4).map(|i| SketchLine::new(inner[i], inner[(i + 1) % 4])));
    h.state_mut().sketch.as_mut().expect("its contour is being drawn").lines = lines;
    press(&mut h, "Finish Edit Mode");
    assert!(h.state().status.error && h.state().status.text.contains("one simple polygon"), "{}", h.state().status.text);
    assert_eq!(ids(&h, "framingsystem").len(), 1, "the second system was not made");
    assert!(h.state().sketch.is_some(), "still drawing the refused contour");
}
