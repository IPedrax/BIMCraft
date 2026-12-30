//! Refinement and picking through the interactive project and family views.

use super::*;
use bimcraft_core::view3d::{Camera, Scene};
use std::time::{Duration, Instant};

const DRUM: &str = r#"family {"name": "Drum", "category": "generic", "types": {"T": {}}, "forms": [{"sketch": [{"centre": [0, 0], "radius": 800}], "from": 0, "to": 2000}]}
component {"family": "Drum", "type": "T", "at": [0, 0]}"#;

fn shown(o: &crate::orbit::Orbit) -> Arc<Scene> {
    Arc::clone(&o.scene.as_ref().unwrap().1)
}

fn close_up(cam: Camera) -> Camera {
    Camera { azimuth: -90.0, elevation: 0.0, scale: 2.0, target: [700.0, 0.0, 1000.0], lens: None, ..cam }
}

fn until(h: &mut Harness<BimApp>, done: impl Fn(&Harness<BimApp>) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(30);
    while !done(h) {
        assert!(Instant::now() < deadline, "the 3D view did not refine");
        h.step();
        std::thread::sleep(Duration::from_millis(2));
    }
}

#[test]
fn the_project_3d_view_refines_and_picks_the_displayed_curve() {
    let mut h = app(DRUM);
    press(&mut h, "Default 3D View");
    let before = shown(&h.state().orbit);
    assert_eq!(before.refined_count(), 0);
    let o = &mut h.state_mut().orbit;
    o.refines = true;
    o.camera = o.camera.map(close_up);
    until(&mut h, |h| shown(&h.state().orbit).refined_count() == 1);
    let refined = shown(&h.state().orbit);
    h.step();
    assert!(Arc::ptr_eq(&shown(&h.state().orbit), &refined));
    let drum = ids(&h, "component")[0];
    let at = h.state().screen3([700.0, -350.0, 1000.0]);
    click_at(&mut h, at);
    assert_eq!(h.state().selection, [drum]);
}

#[test]
fn the_family_3d_view_refines_picks_the_form_and_keeps_its_band_after_an_edit() {
    use super::family_views::{editor, open, view};
    use crate::editor::select_box::Picked;

    let (mut h, _) = open(DRUM, "Drum");
    view(&mut h, None);
    assert_eq!(shown(&editor(&h).orbit).refined_count(), 0);
    let o = &mut h.state_mut().active_family_mut().unwrap().orbit;
    o.refines = true;
    o.camera = o.camera.map(close_up);
    o.fitted = None;
    until(&mut h, |h| shown(&editor(h).orbit).refined_count() == 1);
    let before = Arc::clone(&editor(&h).scene3d.as_ref().unwrap().model);
    h.state_mut().active_family_mut().unwrap().orbit.refines = false;
    super::family_modify_3d::click3(&mut h, [700.0, -350.0, 1000.0]);
    assert!(editor(&h).selection.items().contains(&Picked::Form(0)));

    type_into(&mut h, "Extrusion End", "2100");
    h.get_by_label("Close Family").focus();
    h.run();
    h.run();
    let ed = editor(&h);
    let after = &ed.scene3d.as_ref().unwrap().model;
    assert!(!Arc::ptr_eq(after, &before));
    assert_eq!(ed.draft_family().unwrap().forms[0].to, bimcraft_core::family::Expr::Number(2100.0));
    assert!(ed.orbit.scene.as_ref().is_some_and(|(m, _)| Arc::ptr_eq(m, after)));
    assert_eq!(shown(&ed.orbit).refined_count(), 1);
}
