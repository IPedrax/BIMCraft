//! An orbit in the 3D view turns about what is selected, while that is in the picture.

use super::*;

/// The middle of the box round element `id`, as the 3D scene holds it.
fn middle(h: &Harness<BimApp>, id: Id) -> [f64; 3] {
    let scene = bimcraft_core::view3d::Scene::new(&h.state().session.model);
    let (lo, hi) = scene.extent_of(&[id]).unwrap();
    std::array::from_fn(|i| (lo[i] + hi[i]) / 2.0)
}

#[test]
fn an_orbit_turns_about_the_selection_and_about_the_point_under_the_pointer_without_one() {
    let mut h = app(BOX);
    press(&mut h, "Default 3D View");
    let wall = h.state().session.model.elements.iter().find(|(_, e)| e.category() == "wall").map(|(id, _)| *id).unwrap();
    let at = middle(&h, wall);
    let rect = h.state().orbit.rect;
    // Dragged from a corner of the view, well away from the wall.
    let from = rect.min + vec2(40.0, rect.height() - 40.0);
    // Nothing selected: the wall's middle swings across the picture.
    let before = h.state().screen3(at);
    orbit_screen(&mut h, from, from + vec2(120.0, 0.0));
    let swung = h.state().screen3(at);
    assert!((swung - before).length() > 5.0, "with nothing selected the view turns about the pointer's point: {before:?} {swung:?}");
    // The wall selected: it stays where it is while the view turns about it.
    h.state_mut().selection = vec![wall];
    h.run();
    let (before, was) = (h.state().screen3(at), h.state().orbit.camera.unwrap());
    orbit_screen(&mut h, from, from + vec2(120.0, 0.0));
    let (after, now) = (h.state().screen3(at), h.state().orbit.camera.unwrap());
    assert!((now.azimuth - was.azimuth).abs() > 30.0, "the view turned: {was:?} {now:?}");
    assert!((after - before).length() < 1.0, "what is selected stays put: {before:?} {after:?}");
    assert_eq!(h.state().selection, vec![wall], "and stays selected");
}
