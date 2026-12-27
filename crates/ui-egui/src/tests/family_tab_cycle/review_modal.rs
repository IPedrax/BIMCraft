use super::*;

fn assert_modal_takes_tab(h: &mut Harness<BimApp>, at: egui::Pos2) {
    h.hover_at(at);
    h.run();
    let stack = editor(h).views.stack.clone();
    assert!(stack.len() >= 2, "the canvas initially offers both forms");
    h.state_mut().active_family_mut().unwrap().dialog = Some(crate::editor::DocDialog::Types);
    // The modal opens during this frame, before egui knows its layer from the previous frame.
    let tab = |pressed| Event::Key { key: Key::Tab, physical_key: None, pressed, repeat: false, modifiers: Modifiers::NONE };
    h.event(tab(true));
    h.step();
    assert!(editor(h).modal());
    assert!(editor(h).views.stack.is_empty(), "Family Types takes Tab on its opening frame; behind it: {:?}", editor(h).views.stack);
    assert!(editor(h).views.hover3d.and_then(|(_, _, part)| part).is_none());
    assert!(editor(h).connector_hover.is_none());
    h.event(tab(false));
    h.run();
    press(h, "Cancel");
    h.hover_at(at);
    h.run();
    assert_eq!(editor(h).views.stack, stack);
    key(h, Key::Tab);
    assert_eq!(editor(h).lit(), Some(stack[1]), "normal cycling resumes after closing the dialog");
}

#[test]
fn a_family_modal_takes_tab_before_the_plan_can_cycle() {
    let (mut h, _) = open(OVERLAP, "Overlap");
    view(&mut h, Some(Which::Plan));
    let at = editor(&h).views.screen_of(PROBE).unwrap();
    assert_modal_takes_tab(&mut h, at);
}

#[test]
fn a_family_modal_takes_tab_before_the_3d_view_can_cycle() {
    let (mut h, _) = open(OVERLAP, "Overlap");
    view(&mut h, None);
    h.state_mut().active_family_mut().unwrap().orbit.camera.as_mut().unwrap().elevation = 89.0;
    h.run();
    let at = editor(&h).drawn_3d().unwrap().screen(h.state().view_rect, [700., 500., 600.]);
    assert_modal_takes_tab(&mut h, at);
}

#[test]
fn moving_the_3d_pointer_reuses_the_rendered_scene_for_a_stack_of_forms() {
    let profile = [[-400, -400], [400, -400], [400, 400], [-400, 400]];
    let forms: Vec<_> = (0..32).map(|i| json!({"profile": profile, "from": i * 10, "to": i * 10 + 5})).collect();
    let family = json!({"name":"Plates", "category":"generic", "types":{"T":{}}, "forms":forms});
    let mut h = app_at(&format!("family {family}"), 0.05);
    h.set_size(vec2(1600.0, 1000.0));
    h.state_mut().edit_family("Plates");
    h.run();
    view(&mut h, None);
    h.state_mut().active_family_mut().unwrap().orbit.camera.as_mut().unwrap().elevation = 89.;
    h.run();
    let ed = editor(&h);
    let expected: Vec<_> = (0..32).rev().map(Picked::Form).collect();
    let (model, mesh) = ed.orbit.scene.as_ref().unwrap().clone();
    let start = std::time::Instant::now();
    for i in 0..16 {
        let at = editor(&h).drawn_3d().unwrap().screen(h.state().view_rect, [-150. + f64::from(i) * 20., 100., 315.]);
        h.hover_at(at);
        h.step();
        let ed = editor(&h);
        assert_eq!(ed.views.stack, expected, "ray {i}");
        let (rendered_model, rendered_mesh) = ed.orbit.scene.as_ref().unwrap();
        assert!(std::sync::Arc::ptr_eq(&model, rendered_model));
        assert!(std::sync::Arc::ptr_eq(&mesh, rendered_mesh));
    }
    eprintln!(
        "16 distinct pointer positions, 32 owners on each ray, same staged model and mesh, {:?} for 16 complete frames",
        start.elapsed()
    );
}
