//! Ordinary overlapping project instances can each be preselected in a model view.
use super::*;

const BOXES: &str = r#"family {"name":"Front Box","category":"generic","types":{"Standard":{}},"forms":[{"profile":[[0,0],[600,0],[600,400],[0,400]],"to":800}]}
family {"name":"Rear Box","category":"generic","types":{"Standard":{}},"forms":[{"profile":[[0,0],[600,0],[600,400],[0,400]],"to":800}]}
component {"family":"Front Box","type":"Standard","at":[5000,0]}"#;

fn other_after_tab(h: &mut Harness<BimApp>, at: Pos2, view: &str) {
    let boxes =
        h.state().session.model.elements.iter().filter_map(|(id, e)| matches!(e, Element::Component(_)).then_some(*id)).collect::<Vec<_>>();
    assert_eq!(boxes.len(), 2);
    click_at(h, at);
    assert_eq!(h.state().selection.len(), 1, "{view} has an ordinary first pick");
    let first = h.state().selection[0];
    if view != "3d" {
        assert_eq!(first, find(h, |e| matches!(e, Element::Component(c) if c.family == "Front Box")), "the nearer instance comes first");
    }
    assert!(boxes.contains(&first), "{view} clicked {first}");
    let other = *boxes.iter().find(|id| **id != first).unwrap();
    h.hover_at(at);
    h.run();
    key(h, Key::Tab);
    h.run();
    assert_eq!(h.state().project_tab.current(), Some(other), "the candidate is preselected before the click");
    let model = &h.state().session.model;
    let Some(Element::Component(component)) = model.elements.get(other) else { panic!("expected a placed component") };
    let label = format!(
        "{} · {} / {}",
        format_args!("{} {other}", crate::lang::category(model.elements.get(other).unwrap().category(), false)),
        component.family,
        component.type_name
    );
    assert!(h.query_by_label(label.as_str()).is_some(), "the status bar names the candidate");
    click_at(h, at);
    assert_eq!(h.state().selection, [other], "Tab and click take the second projected owner in {view}");
    key(h, Key::Tab);
    click_at(h, at);
    assert_eq!(h.state().selection, [first], "cycling wraps to the ordinary first pick in {view}");
    key(h, Key::Tab);
    h.hover_at(at + vec2(12., 0.));
    h.run();
    h.hover_at(at);
    h.run();
    assert_eq!(h.state().project_tab.current(), Some(first), "moving the pointer starts the cycle again");
}

#[test]
fn tab_reaches_a_second_overlapping_project_instance_in_3d() {
    let mut h = app(&format!("{BOXES}\n{}", r#"component {"family":"Rear Box","type":"Standard","at":[5000,0]}"#));
    press(&mut h, "Default 3D View");
    h.run();
    let at = h.state().screen3([5300.0, 200.0, 400.0]);
    other_after_tab(&mut h, at, "3d");
}

#[test]
fn tab_waits_for_the_pick_buffer_when_the_3d_camera_changes() {
    let mut h = app(&format!("{BOXES}\n{}", r#"component {"family":"Rear Box","type":"Standard","at":[5000,0]}"#));
    press(&mut h, "Default 3D View");
    let camera =
        bimcraft_core::view3d::Camera { target: [20_000., 200., 5_000.], scale: 0.2, lens: None, ..h.state().orbit.camera.unwrap() };
    h.state_mut().orbit.camera = Some(camera);
    let at = h.state().orbit.rect.center();
    h.hover_at(at);
    h.run();
    assert_eq!(h.state().project_tab.current(), None);

    h.state_mut().orbit.camera = Some(bimcraft_core::view3d::Camera { target: [5300., 200., 400.], ..camera });
    key(&mut h, Key::Tab);
    h.run();
    click_at(&mut h, at);
    let alternate = h.state().selection.clone();
    h.hover_at(at + vec2(20., 0.));
    h.run();
    click_at(&mut h, at);
    assert_eq!(alternate.len(), 1);
    assert_eq!(h.state().selection.len(), 1);
    assert_ne!(alternate, h.state().selection, "the Tab on the camera-change frame reached the other owner");
}

#[test]
fn section_tab_preserves_chain_and_individual_line_selection_with_enter() {
    let mut h = app(&format!("{BOXES}\nsection {}", r#"{"start":[4000,-2000],"end":[7000,-2000],"name":"Front"}"#));
    let section = find(&h, |e| matches!(e, Element::Section(_)));
    h.state_mut().run("detail_line", json!({"view":section,"start":[400,450],"end":[800,450]})).unwrap();
    let first = find(&h, |e| matches!(e, Element::DetailLine(_)));
    h.state_mut().open_sheet(Sheet::Section(section));
    h.run();
    h.run();
    let at = h.state().screen(P2(600., 450.));
    h.hover_at(at);
    key(&mut h, Key::Tab);
    key(&mut h, Key::Enter);
    assert_eq!(h.state().selection, [first], "Tab still offers an isolated detail line");

    h.state_mut().selection.clear();
    h.state_mut().run("detail_line", json!({"view":section,"start":[800,450],"end":[900,450]})).unwrap();
    h.run();
    h.hover_at(h.state().screen(P2(600., 450.)));
    key(&mut h, Key::Tab);
    assert_eq!(h.state().canvas.chain_members().len(), 2);
    key(&mut h, Key::Tab);
    key(&mut h, Key::Enter);
    assert_eq!(h.state().selection, [first], "Tab still steps from the chain to the individual line");
}

#[test]
fn tab_follows_the_rear_face_of_a_section_box_during_a_drag() {
    let mut h = app(&format!("{BOXES}\n{}", r#"component {"family":"Rear Box","type":"Standard","at":[5000,700]}"#));
    h.state_mut().run("section_box", json!({"min":[4800,-200,-200],"max":[5800,1150,1100]}));
    h.state_mut().cut_fills_3d = false;
    press(&mut h, "Default 3D View");
    let cam = h.state().orbit.camera.unwrap();
    h.state_mut().orbit.camera =
        Some(bimcraft_core::view3d::Camera { azimuth: -90., elevation: 16., target: [5300., 450., 450.], scale: 0.3, lens: None, ..cam });
    h.run();
    let front = find(&h, |e| matches!(e, Element::Component(c) if c.family == "Front Box"));
    let rear = find(&h, |e| matches!(e, Element::Component(c) if c.family == "Rear Box"));
    let back = |h: &Harness<BimApp>| {
        let m = &h.state().session.model;
        m.default_3d().and_then(|id| m.section_box(id)).unwrap().1[1]
    };
    for (to, expected) in [(550., front), (1150., rear)] {
        let before = back(&h);
        let a = h.state().screen3([5300., before, 450.]);
        let b = h.state().screen3([5300., to, 450.]);
        h.hover_at(a);
        h.run();
        h.event(Event::PointerButton { pos: a, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE });
        h.run();
        for ratio in [0.5, 1.0] {
            h.hover_at(a + (b - a) * ratio);
            h.run();
        }
        h.run();
        assert_eq!(back(&h), before, "the dragged face has not been written to the model");
        assert_eq!(h.state().project_tab.current(), Some(front), "the front item remains under the pointer");
        key(&mut h, Key::Tab);
        assert_eq!(h.state().project_tab.current(), Some(expected), "Tab while dragging the back face from {before} to {to}");
        h.event(Event::PointerButton { pos: b, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE });
        h.run();
        assert!((back(&h) - to).abs() < 20.0, "the grip moved the back face");
    }
}

fn vertical(view: &str) {
    let mut h = app(&format!(
        "{BOXES}\n{}\n{view} {}",
        r#"component {"family":"Rear Box","type":"Standard","at":[5000,600]}"#,
        r#"{"start":[4000,-2000],"end":[7000,-2000],"name":"Front"}"#
    ));
    let id = find(&h, |e| matches!(e, Element::Section(_) | Element::Elevation(_)));
    h.state_mut().open_sheet(Sheet::Section(id));
    h.run();
    h.run();
    let at = h.state().screen(P2(1300., 400.));
    other_after_tab(&mut h, at, view);
}

#[test]
fn tab_reaches_the_instance_behind_the_front_one_in_a_section() {
    vertical("section");
}

#[test]
fn tab_reaches_the_instance_behind_the_front_one_in_an_elevation() {
    vertical("elevation");
}

#[test]
fn shift_tab_steps_through_concealed_owners_in_reverse_depth_order() {
    let mut h = app(&format!(
        "{BOXES}\n{}\n{}\n{}",
        r#"component {"family":"Rear Box","type":"Standard","at":[5000,600]}"#,
        r#"component {"family":"Rear Box","type":"Standard","at":[5000,1200]}"#,
        r#"section {"start":[4000,-2000],"end":[7000,-2000],"name":"Front"}"#
    ));
    let section = find(&h, |e| matches!(e, Element::Section(_)));
    h.state_mut().open_sheet(Sheet::Section(section));
    h.run();
    h.run();
    let at = h.state().screen(P2(1300., 400.));
    let owners: Vec<Id> =
        h.state().session.model.elements.iter().filter_map(|(id, e)| matches!(e, Element::Component(_)).then_some(*id)).collect();
    h.hover_at(at);
    h.run();
    assert_eq!(h.state().project_tab.current(), Some(owners[0]));
    h.state_mut().face_cycle = true;
    h.run();
    assert_eq!(h.state().project_tab.current(), Some(owners[2]));
    key(&mut h, Key::Tab);
    assert_eq!(h.state().project_tab.current(), Some(owners[0]));
    key(&mut h, Key::Tab);
    assert_eq!(h.state().project_tab.current(), Some(owners[1]));
}
