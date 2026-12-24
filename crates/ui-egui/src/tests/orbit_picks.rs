//! Picks near the pointer in the 3D view: what a pointer that only moves waits for.
use super::*;
use std::sync::Arc;

/// A wall with a model line 2 m tall in front of it, and forty drums far behind: more triangles than the view looks through
/// whole for a pick near the pointer. The wall, the line, and the 3D view looking north at the line.
fn line_among_drums() -> (Harness<'static, BimApp>, Id, Id) {
    let mut h = app(r#"wall {"points": [[0,0],[5000,0]]}"#);
    let line = json!({"start": [0, 0, 0], "end": [0, 0, 2000], "host": {"plane": bimcraft_core::family::CENTER_FRONT_BACK.to_string()}});
    let stroke = json!({"name": "Stroke", "category": "generic", "types": {"A": {}}, "model_lines": [line]});
    let drum = json!({"name": "Drum", "category": "generic", "types": {"T": {}},
        "forms": [{"sketch": [{"centre": [0, 0], "radius": 800}], "from": 0, "to": 2000}]});
    let s = &mut h.state_mut().session;
    s.execute("family", &stroke).unwrap();
    let line = s.execute("component", &json!({"family": "Stroke", "at": [2500, -500]})).unwrap()["id"].as_u64().unwrap();
    s.execute("family", &drum).unwrap();
    for i in 0..40 {
        s.execute("component", &json!({"family": "Drum", "type": "T", "at": [i * 2000, 60_000]})).unwrap();
    }
    h.run();
    press(&mut h, "Default 3D View");
    h.run();
    let c = h.state().orbit.camera.unwrap();
    h.state_mut().orbit.camera =
        Some(bimcraft_core::view3d::Camera { azimuth: -90., elevation: 0., target: [2500., -500., 1000.], scale: 0.1, lens: None, ..c });
    h.run();
    let wall = ids(&h, "wall")[0];
    (h, wall, line)
}

#[test]
fn a_pointer_moving_over_a_big_model_never_makes_the_window_wait_for_what_picks_look_through() {
    let (mut h, wall, line) = line_among_drums();
    let hover = crate::orbit::rgb(crate::style::canvas_pal().hover);
    // As after an edit: the scene is in the view, and the thread beside it has not made what picks look through yet.
    let model = Arc::clone(&h.state().session.model);
    let scene = Arc::new(bimcraft_core::view3d::Scene::new(&model));
    assert!(!scene.picks_ready(), "a scene big enough to need it, just made");
    h.state_mut().orbit.scene = Some((model, Arc::clone(&scene)));
    // It asks for another frame until that is made: frames are counted here, not run until it is still.
    h.run_steps(3);
    let at = h.state().screen3([2500.0, -500.0, 1000.0]) + vec2(3.0, 0.0);
    h.hover_at(at);
    h.run_steps(3);
    assert!(!scene.picks_ready(), "the pointer beside a line");
    let tints = h.state().orbit.tints_shown();
    assert!(tints.contains(&(wall, hover)), "what the pixel shows is lit meanwhile: {tints:?}");
    h.key_press(Key::Tab);
    h.run_steps(3);
    assert!(!scene.picks_ready(), "Tab");
    // Once it is made, the line near the pointer is lit without the pointer moving again.
    h.hover_at(at + vec2(30.0, 0.0));
    h.run_steps(3);
    h.hover_at(at);
    h.run_steps(3);
    scene.ready_for_picks();
    h.run();
    h.run();
    let tints = h.state().orbit.tints_shown();
    assert!(tints.contains(&(line, hover)), "{tints:?}");
}

#[test]
fn paint_beside_a_line_paints_the_face_under_the_pointer() {
    let (mut h, wall, _) = line_among_drums();
    topmost(&mut h, "Modify");
    h.state_mut().session.execute("material", &json!({"name": "Red", "color": [220, 30, 30]})).unwrap();
    h.run();
    h.state_mut().paint_material = "Red".into();
    press(&mut h, "Paint");
    let at = h.state().screen3([2500.0, -500.0, 1000.0]);
    click_at(&mut h, at + vec2(4.0, 0.0));
    assert_eq!(h.state().session.history().last().copied(), Some("Paint"), "the wall {wall}: {}", h.state().status.text);
}
