//! T6b: a shared nested instance in the project, Tab-selected inside its host in a plan, a section, an elevation and the
//! 3D view; its Properties and Edit Family. T24: three levels deep, and a Family Type value shown in Properties.
use super::family_views::editor;
use super::*;
use egui_kittest::kittest::NodeT;

/// A cabinet 600 by 400 whose handle, a shared family, is placed at (100, 50), as wide as a tenth of the cabinet; a
/// component of it at (5000, 0), turned 90 degrees.
const CABINET: &str = r#"family {"name": "Cabinet", "category": "furniture", "parameters": [{"name": "Width", "value": 600}], "types": {"Small": {"Width": 600}}, "forms": [{"profile": [[0, 0], ["Width", 0], ["Width", 400], [0, 400]], "to": 800}]}
family {"name": "Cabinet", "nest": {"name": "Handle", "definition": {"category": "generic", "shared": true, "parameters": [{"name": "W", "value": 40}], "types": {"Lever": {}}, "forms": [{"profile": [[0, 0], ["W", 0], ["W", 20], [0, 20]], "to": 30}]}}}
family {"name": "Cabinet", "nested_instance": {"family": "Handle", "type": "Lever", "at": [100, 50], "params": {"W": "Width / 10"}}}
component {"family": "Cabinet", "type": "Small", "at": [5000, 0], "angle": 90}"#;

/// The handle's middle in the project: (130, 60) in the cabinet's axes, turned 90 degrees about (5000, 0).
const HANDLE: P2 = P2(4940.0, 130.0);

fn handle(h: &Harness<BimApp>) -> Id {
    find(h, |e| matches!(e, Element::Nested(_)))
}

#[test]
fn a_click_on_a_shared_nested_instance_takes_its_host_and_tab_reaches_it() {
    let mut h = app(CABINET);
    let cabinet = find(&h, |e| matches!(e, Element::Component(_)));
    let handle = handle(&h);
    click(&mut h, HANDLE);
    assert_eq!(h.state().selection, [cabinet], "a click takes the cabinet");
    // Over it, Tab moves on to the handle, and a click takes that.
    h.hover_at(h.state().screen(HANDLE));
    h.run();
    key(&mut h, Key::Tab);
    click(&mut h, HANDLE);
    assert_eq!(h.state().selection, [handle]);
    // Its properties say what it is; Delete leaves it, saying it goes with its host.
    assert!(h.query_by_label("Handle").is_some() || h.query_by_label("Lever").is_some(), "its family or type shown");
    key(&mut h, Key::Delete);
    assert!(h.state().session.model.elements.get(handle).is_some());
    assert!(h.state().status.text.contains("part of component"), "{}", h.state().status.text);
}

/// The cabinet at (5000, 0), not turned, its handle (a shared family) standing proud of its front at (250, -20), 400 up, a
/// quarter of its width wide and 100 high; an elevation looking north at it from 2 m south.
const FRONT: &str = r#"family {"name": "Cabinet", "category": "furniture", "parameters": [{"name": "Width", "value": 600}], "types": {"Small": {"Width": 600}}, "forms": [{"profile": [[0, 0], ["Width", 0], ["Width", 400], [0, 400]], "to": 800}]}
family {"name": "Cabinet", "nest": {"name": "Handle", "definition": {"category": "generic", "shared": true, "parameters": [{"name": "W", "value": 40}], "types": {"Lever": {}}, "forms": [{"profile": [[0, 0], ["W", 0], ["W", 20], [0, 20]], "to": 100}]}}}
family {"name": "Cabinet", "nested_instance": {"family": "Handle", "type": "Lever", "at": [250, -20], "offset": 400, "params": {"W": "Width / 4"}}}
component {"family": "Cabinet", "type": "Small", "at": [5000, 0]}
elevation {"start": [4000, -2000], "end": [7000, -2000], "name": "Front"}"#;

/// The handle's middle on its front face, in the model.
const FRONT_HANDLE: [f64; 3] = [5325.0, -20.0, 450.0];

#[test]
fn in_an_elevation_tab_reaches_a_shared_nested_instance_after_its_host() {
    let mut h = app(FRONT);
    let cabinet = find(&h, |e| matches!(e, Element::Component(_)));
    let handle = handle(&h);
    let front = find(&h, |e| matches!(e, Element::Elevation(_)));
    h.state_mut().open_sheet(Sheet::Section(front));
    h.run();
    h.run();
    // Along its line from its start, and up.
    let at = P2(FRONT_HANDLE[0] - 4000.0, FRONT_HANDLE[2]);
    click(&mut h, at);
    assert_eq!(h.state().selection, [cabinet], "a click takes the cabinet");
    h.hover_at(h.state().screen(at));
    h.run();
    key(&mut h, Key::Tab);
    click(&mut h, at);
    assert_eq!(h.state().selection, [handle], "Tab, then a click, takes the handle");
}

#[test]
fn elevation_tab_steps_from_the_host_to_its_nested_instance_then_to_the_concealed_owner() {
    for density in [1.0, 2.0] {
        elevation_tab_at_density(density);
    }
}

fn elevation_tab_at_density(density: f32) {
    let mut h = app(&format!(
        "{FRONT}\n{}\n{}",
        r#"family {"name":"Rear Box","category":"generic","types":{"Standard":{}},"forms":[{"profile":[[0,0],[600,0],[600,400],[0,400]],"to":800}]}"#,
        r#"component {"family":"Rear Box","type":"Standard","at":[5000,600]}"#
    ));
    // Keep the logical viewport fixed as a high-density monitor would. Changing UI zoom
    // instead would also shrink the viewport during the first fit of the elevation.
    h.input_mut().viewports.get_mut(&egui::ViewportId::ROOT).unwrap().native_pixels_per_point = Some(density);
    let cabinet = find(&h, |e| matches!(e, Element::Component(c) if c.family == "Cabinet"));
    let rear = find(&h, |e| matches!(e, Element::Component(c) if c.family == "Rear Box"));
    let handle = handle(&h);
    let front = find(&h, |e| matches!(e, Element::Elevation(_)));
    h.state_mut().open_sheet(Sheet::Section(front));
    h.run();
    h.run();
    assert_eq!(h.ctx.pixels_per_point(), density);
    let at = h.state().screen(P2(FRONT_HANDLE[0] - 4000.0, FRONT_HANDLE[2]));

    click_at(&mut h, at);
    assert_eq!(h.state().selection, [cabinet]);
    h.hover_at(at);
    h.run();

    key(&mut h, Key::Tab);
    assert_eq!(h.state().project_tab.current(), Some(handle));
    click_at(&mut h, at);
    assert_eq!(h.state().selection, [handle]);

    key(&mut h, Key::Tab);
    assert_eq!(h.state().project_tab.current(), Some(rear));
    click_at(&mut h, at);
    assert_eq!(h.state().selection, [rear]);

    h.state_mut().face_cycle = true;
    h.run();
    assert_eq!(h.state().project_tab.current(), Some(handle));
    key(&mut h, Key::Escape);
    click_at(&mut h, at);
    assert_eq!(h.state().selection, [cabinet]);
}

#[test]
fn in_3d_tab_reaches_a_shared_nested_instance_after_its_host() {
    let mut h = app(FRONT);
    let cabinet = find(&h, |e| matches!(e, Element::Component(_)));
    let handle = handle(&h);
    press(&mut h, "Default 3D View");
    h.run();
    let at = h.state().screen3(FRONT_HANDLE);
    click_at(&mut h, at);
    assert_eq!(h.state().selection, [cabinet], "a click takes the cabinet");
    h.hover_at(at);
    h.run();
    key(&mut h, Key::Tab);
    click_at(&mut h, at);
    assert_eq!(h.state().selection, [handle], "Tab, then a click, takes the handle");
    // Its host as people read it.
    assert!(h.query_by_label("Cabinet : Small").is_some(), "its host by family and type");
}

#[test]
fn edit_family_opens_a_shared_nested_family_the_project_has_and_is_greyed_for_one_it_hasnt() {
    // In the plan, the handle's middle: Tab past the cabinet, and a click.
    let take_handle = |h: &mut Harness<BimApp>| {
        let at = P2(5325.0, -10.0);
        h.hover_at(h.state().screen(at));
        h.run();
        key(h, Key::Tab);
        click(h, at);
        assert_eq!(h.state().selection, [handle(h)]);
    };
    // Loading the cabinet loaded its shared Handle into the project too: Edit Family opens it.
    let mut h = app(FRONT);
    assert!(h.state().session.model.families.contains_key("Handle"));
    take_handle(&mut h);
    assert!(!h.get_by_label("Edit Family").accesskit_node().is_disabled());
    press(&mut h, "Edit Family");
    assert!(matches!(h.state().sheet, Sheet::Family(..)), "{:?}", h.state().sheet);
    let opened = editor(&h).draft_family().unwrap();
    assert!(opened.types.contains_key("Lever"), "the Handle family");
    // A project that hasn't it on its own (a file from elsewhere): greyed, saying why.
    let mut h = app(FRONT);
    std::sync::Arc::make_mut(&mut h.state_mut().session.model).families.remove("Handle");
    h.run();
    take_handle(&mut h);
    assert!(h.get_by_label("Edit Family").accesskit_node().is_disabled());
}

/// Three levels (T24's first part): the cabinet's shared handle nests two shared knobs, at (5, 5) and (30, 15) on its top in its
/// axes, the second standing 5 past its back edge.
const KNOBBED: &str = r#"family {"name": "Cabinet", "category": "furniture", "parameters": [{"name": "Width", "value": 600}], "types": {"Small": {"Width": 600}}, "forms": [{"profile": [[0, 0], ["Width", 0], ["Width", 400], [0, 400]], "to": 800}]}
family {"name": "Cabinet", "nest": {"name": "Handle", "definition": {"category": "generic", "shared": true, "parameters": [{"name": "W", "value": 40}], "types": {"Lever": {}}, "forms": [{"profile": [[0, 0], ["W", 0], ["W", 20], [0, 20]], "to": 30}], "nested": [{"name": "Knob", "family": {"category": "generic", "shared": true, "types": {"K": {}}, "forms": [{"profile": [[0, 0], [10, 0], [10, 10], [0, 10]], "to": 5}]}}], "nested_instances": [{"family": "Knob", "type": "K", "at": [5, 5], "offset": 30}, {"family": "Knob", "type": "K", "at": [30, 15], "offset": 30}]}}}
family {"name": "Cabinet", "nested_instance": {"family": "Handle", "type": "Lever", "at": [100, 50], "params": {"W": "Width / 10"}}}
component {"family": "Cabinet", "type": "Small", "at": [5000, 0], "angle": 90}"#;

/// Inside the back knob, 2 past the handle's back edge: (35, 22) in the handle's axes, turned with the cabinet.
const BACK_KNOB: P2 = P2(4928.0, 135.0);

/// The plan in close on the handle, the pointer over the back knob.
fn knobbed() -> Harness<'static, BimApp> {
    let mut h = app(KNOBBED);
    h.set_size(vec2(1600.0, 1000.0));
    h.run();
    let level = match h.state().sheet {
        Sheet::Plan(level) => level,
        _ => panic!("a plan"),
    };
    h.state_mut().canvas.set_view(level, 4880.0, 150.0, 1.5);
    h.run();
    h
}

/// The nested element of family `family` whose origin's x is `x` (any, where `x` is none).
fn nested_of(h: &Harness<BimApp>, family: &str, x: Option<f64>) -> Id {
    let m = &h.state().session.model;
    m.elements
        .iter()
        .find(|(_, e)| matches!(e, Element::Nested(n) if n.family == family && x.is_none_or(|x| (n.origin[0] - x).abs() < 1e-6)))
        .map(|(id, _)| *id)
        .unwrap_or_else(|| panic!("a nested {family}"))
}

#[test]
fn tab_steps_host_then_b_then_c() {
    let mut h = knobbed();
    let cabinet = find(&h, |e| matches!(e, Element::Component(_)));
    click(&mut h, BACK_KNOB);
    assert_eq!(h.state().selection, [cabinet], "a click takes the cabinet");
    // Each from the pointer coming to it afresh, so Tab counts from the cabinet.
    for (tabs, family) in [(1, "Handle"), (2, "Knob")] {
        h = knobbed();
        let want = nested_of(&h, family, if family == "Knob" { Some(4935.0) } else { None });
        h.hover_at(h.state().screen(BACK_KNOB));
        h.run();
        for _ in 0..tabs {
            key(&mut h, Key::Tab);
        }
        click(&mut h, BACK_KNOB);
        assert_eq!(h.state().selection, [want], "{tabs} Tab: the handle, then the knob on it");
    }
    // The knob's Properties say what it is nested in; the handle's don't.
    assert!(h.query_by_label("Nested in").is_some(), "the knob is nested in the handle");
    assert!(h.query_by_label("Handle : Lever").is_some(), "the handle by family and type");
    h.state_mut().selection = vec![nested_of(&h, "Handle", None)];
    h.run();
    assert!(h.query_by_label("Nested in").is_none(), "the handle is the cabinet's own");
}

/// A cabinet whose `Handle`, an instance family type parameter (T24), labels its nested lever, and a component of it set to the
/// knob.
const HANDLED: &str = r#"family {"name": "Cabinet", "category": "furniture", "parameters": [{"name": "Handle", "kind": "familytype", "of": "generic", "instance": true}], "types": {"Small": {}}, "forms": [{"profile": [[0, 0], [600, 0], [600, 400], [0, 400]], "to": 800}]}
family {"name": "Cabinet", "nest": {"name": "Lever", "definition": {"category": "generic", "types": {"L": {}}, "forms": [{"profile": [[0, 0], [40, 0], [40, 20], [0, 20]], "to": 30}]}}}
family {"name": "Cabinet", "nest": {"name": "Knob", "definition": {"category": "generic", "types": {"K": {}}, "forms": [{"profile": [[0, 0], [10, 0], [10, 10], [0, 10]], "to": 50}]}}}
family {"name": "Cabinet", "nested_instance": {"family": "Lever", "type": "L", "at": [100, 50], "offset": 800, "label": "Handle"}}
component {"family": "Cabinet", "type": "Small", "at": [5000, 0], "params": {"Handle": {"family": "Knob", "type": "K"}}}"#;

#[test]
fn properties_show_a_components_existing_family_type_choice() {
    let mut h = app(HANDLED);
    let cabinet = find(&h, |e| matches!(e, Element::Component(_)));
    h.state_mut().selection = vec![cabinet];
    h.run();
    h.run();
    let handle = h.get_by_label("Handle");
    assert_eq!(handle.accesskit_node().value().as_deref(), Some("Knob : K"));
}

/// The screenshots T24's three levels are looked at by, saved where `BIMCRAFT_T24_DUMP` says (only then): Tab over the back
/// knob reaching the handle, then the knob, and the knob selected with its Properties.
#[test]
fn three_levels_screenshots() {
    let Ok(folder) = std::env::var("BIMCRAFT_T24_DUMP") else { return };
    std::fs::create_dir_all(&folder).unwrap();
    let save = |h: &mut Harness<BimApp>, name: &str| {
        h.run();
        h.run();
        h.render().unwrap().save(std::path::Path::new(&folder).join(format!("t24-{name}.png"))).unwrap();
    };
    let mut h = knobbed();
    h.hover_at(h.state().screen(BACK_KNOB));
    h.run();
    save(&mut h, "hover-a");
    key(&mut h, Key::Tab);
    save(&mut h, "tab-b");
    key(&mut h, Key::Tab);
    save(&mut h, "tab-c");
    click(&mut h, BACK_KNOB);
    save(&mut h, "c-selected-nested-in");
}
