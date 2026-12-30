//! Pipes, ducts, cable trays and conduits drawn in every view, and the panels, bars and properties of the routing comments.

use super::*;
use bimcraft_core::view3d::P3;

/// Each carrier's tool and category.
const CARRIERS: [&str; 4] = ["pipe", "duct", "cabletray", "conduit"];

/// The centre lines of the runs of `category`, in id order.
fn axes(h: &Harness<BimApp>, category: &str) -> Vec<(P3, P3)> {
    let m = &h.state().session.model;
    let mut all: Vec<_> =
        m.elements.iter().filter(|(_, e)| e.category() == category).map(|(id, e)| (*id, m.run_geom(e).unwrap())).collect();
    all.sort_by_key(|(id, _)| *id);
    all.into_iter().map(|(_, g)| (g.a, g.b)).collect()
}

fn near(a: P3, b: P3, by: f64) -> bool {
    (0..3).all(|k| (a[k] - b[k]).abs() <= by)
}

/// The tool on with no chain and centre justification, its types joining with no fittings so what is drawn is what is there.
fn drawing(category: &'static str, script: &str) -> Harness<'static, BimApp> {
    let mut h = app(script);
    let names: Vec<String> = h.state().session.model.types.runs[category].keys().cloned().collect();
    for name in names {
        h.state_mut().run("type", json!({"category": category, "name": name, "routing": null}));
    }
    h.state_mut().set_tool(Tool::Run(category, None));
    h.run();
    h
}

#[test]
fn the_offset_changed_a_click_on_the_same_point_of_the_plan_draws_a_riser_and_the_chain_goes_on_at_its_top() {
    for c in CARRIERS {
        let mut h = drawing(c, "");
        type_into(&mut h, "Offset:", "1000");
        click(&mut h, P2(1000.0, 1000.0));
        click(&mut h, P2(4000.0, 1000.0));
        assert_eq!(axes(&h, c).len(), 1, "{c}: {}", h.state().status.text);
        // The same point with nothing changed is nothing.
        click(&mut h, P2(4000.0, 1000.0));
        assert_eq!(axes(&h, c).len(), 1, "{c}");
        type_into(&mut h, "Offset:", "2500");
        click(&mut h, P2(4000.0, 1000.0));
        click(&mut h, P2(4000.0, 3000.0));
        let all = axes(&h, c);
        assert_eq!(all.len(), 3, "{c}: {}", h.state().status.text);
        assert!(near(all[1].0, [4000.0, 1000.0, 1000.0], 0.01) && near(all[1].1, [4000.0, 1000.0, 2500.0], 0.01), "{c}: {:?}", all[1]);
        assert!(near(all[2].0, [4000.0, 1000.0, 2500.0], 0.01) && near(all[2].1, [4000.0, 3000.0, 2500.0], 0.01), "{c}: {:?}", all[2]);
    }
}

#[test]
fn a_run_started_on_the_end_of_another_starts_at_its_height_and_rises_to_the_offset() {
    for c in CARRIERS {
        let script = format!(r#"{} {{"points": [[1000, 1000], [4000, 1000]], "offset": 1000}}"#, bimcraft_core::command_of(c));
        let mut h = drawing(c, &script);
        type_into(&mut h, "Offset:", "2500");
        // Over the same point: the riser alone.
        click(&mut h, P2(4000.0, 1000.0));
        click(&mut h, P2(4000.0, 1000.0));
        let all = axes(&h, c);
        assert_eq!(all.len(), 2, "{c}: {}", h.state().status.text);
        assert!(near(all[1].0, [4000.0, 1000.0, 1000.0], 0.01) && near(all[1].1, [4000.0, 1000.0, 2500.0], 0.01), "{c}: {:?}", all[1]);
    }
}

#[test]
fn drawing_a_carrier_in_plan_snaps_to_the_centre_of_another_and_never_to_its_side() {
    let mut h = drawing("duct", r#"duct {"points": [[1000, 1000], [6000, 1000]]}"#);
    let half = {
        let m = &h.state().session.model;
        m.run_geom(m.elements.values().find(|e| e.category() == "duct").unwrap()).unwrap().width / 2.0
    };
    // Near its side: the free point there, not the side.
    click(&mut h, P2(3333.0, 1000.0 + half + 3.0));
    let Tool::Run(_, Some(start)) = h.state().tool else { panic!("{:?}", h.state().tool) };
    assert!((start.1 - 1000.0 - half).abs() > 0.5 || (start.1 / 10.0).fract() == 0.0, "on its side: {start:?}");
    key(&mut h, Key::Escape);
    // Near its centre line: on it.
    click(&mut h, P2(3337.0, 1012.0));
    let Tool::Run(_, Some(start)) = h.state().tool else { panic!("{:?}", h.state().tool) };
    assert!((start.1 - 1000.0).abs() < 1e-6, "{start:?}");
}

#[test]
fn a_carrier_is_drawn_in_a_section_along_it_and_up_from_the_centre_of_what_is_there() {
    for c in CARRIERS {
        let script = format!(
            r#"{} {{"points": [[1000, 3000], [4000, 3000]], "offset": 1000}}
section {{"name": "S", "start": [0, 0], "end": [8000, 0], "depth": 6000}}"#,
            bimcraft_core::command_of(c)
        );
        let mut h = drawing(c, &script);
        let s = ids(&h, "section")[0];
        // The tool stays on as the section opens.
        h.state_mut().open_sheet(Sheet::Section(s));
        h.run();
        assert!(matches!(h.state().tool, Tool::Run(..)), "{c}: {:?}", h.state().tool);
        // From the end of the run there, up, then along: as deep in the view as it is.
        let end = h.state().screen(P2(4000.0, 1000.0)) + vec2(4.0, 3.0);
        click_at(&mut h, end);
        click(&mut h, P2(4000.0, 2500.0));
        click(&mut h, P2(6000.0, 2500.0));
        let all = axes(&h, c);
        assert_eq!(all.len(), 3, "{c}: {}", h.state().status.text);
        assert!(near(all[1].0, [4000.0, 3000.0, 1000.0], 0.01) && near(all[1].1, [4000.0, 3000.0, 2500.0], 0.01), "{c}: {:?}", all[1]);
        assert!(near(all[2].0, [4000.0, 3000.0, 2500.0], 0.01) && near(all[2].1, [6000.0, 3000.0, 2500.0], 0.01), "{c}: {:?}", all[2]);
    }
}

#[test]
fn a_carrier_is_drawn_in_an_elevation_as_far_as_typed() {
    let mut h = drawing("pipe", r#"section {"name": "S", "start": [0, 0], "end": [8000, 0], "depth": 6000}"#);
    let s = ids(&h, "section")[0];
    h.state_mut().open_sheet(Sheet::Section(s));
    h.run();
    click(&mut h, P2(2000.0, 500.0));
    let cursor = h.state().screen(P2(2000.0, 2000.0));
    h.hover_at(cursor);
    h.run();
    h.event(Event::Text("750".into()));
    h.run();
    key(&mut h, Key::Enter);
    let all = axes(&h, "pipe");
    assert_eq!(all.len(), 1, "{}", h.state().status.text);
    assert!(near(all[0].0, [2000.0, 0.0, 500.0], 0.01) && near(all[0].1, [2000.0, 0.0, 1250.0], 0.01), "{all:?}");
}

#[test]
fn a_carrier_is_drawn_in_3d_on_the_active_work_plane_at_the_offset_and_goes_on_from_another() {
    for c in CARRIERS {
        let mut h = drawing(c, BOX);
        shortcut(&mut h, "3D");
        h.state_mut().set_tool(Tool::Run(c, None));
        h.run();
        type_into(&mut h, "Offset:", "1000");
        for p in [[1000.0, 2000.0, 1000.0], [5000.0, 2000.0, 1000.0]] {
            let at = h.state().screen3(p);
            click_at(&mut h, at);
        }
        let all = axes(&h, c);
        assert_eq!(all.len(), 1, "{c}: {}", h.state().status.text);
        assert!(near(all[0].0, [1000.0, 2000.0, 1000.0], 20.0) && near(all[0].1, [5000.0, 2000.0, 1000.0], 20.0), "{c}: {:?}", all[0]);
        assert!((all[0].0[2] - 1000.0).abs() < 0.01 && (all[0].1[2] - 1000.0).abs() < 0.01, "{c}: on the plane");
        key(&mut h, Key::Escape);
        // Another from its end, a few points off it, to a new offset over the same point: a riser.
        let at = h.state().screen3(all[0].1) + vec2(4.0, -3.0);
        click_at(&mut h, at);
        type_into(&mut h, "Offset:", "2200");
        let at = h.state().screen3(all[0].1);
        click_at(&mut h, at);
        let up = axes(&h, c);
        assert_eq!(up.len(), 2, "{c}: {}", h.state().status.text);
        let top = [all[0].1[0], all[0].1[1], 2200.0];
        assert!(near(up[1].0, all[0].1, 0.01) && near(up[1].1, top, 0.01), "{c}: {:?} from {:?}", up[1], all[0].1);
    }
}

#[test]
fn a_pipe_is_drawn_on_an_upright_and_on_a_leaning_work_plane() {
    // A reference plane standing along x at y = 2000, and a plane leaning 45 degrees through three points.
    for (plane, a, b) in [
        (json!({"points": [[0, 2000, 0], [6000, 2000, 0], [0, 2000, 3000]]}), [1000.0, 2000.0, 500.0], [1000.0, 2000.0, 2500.0]),
        (json!({"points": [[0, 0, 0], [6000, 0, 0], [0, 3000, 3000]]}), [1000.0, 500.0, 500.0], [4000.0, 2500.0, 2500.0]),
    ] {
        let mut h = drawing("pipe", "");
        shortcut(&mut h, "3D");
        let made = h.state_mut().run("work_plane", plane.clone());
        assert!(made.is_some(), "{plane}: {}", h.state().status.text);
        h.state_mut().set_tool(Tool::Run("pipe", None));
        h.run();
        let out = |p: P3| if plane["points"][2][1] == json!(2000) { (p[1] - 2000.0).abs() } else { (p[1] - p[2]).abs() };
        for p in [a, b] {
            let at = h.state().screen3(p);
            click_at(&mut h, at);
        }
        let all = axes(&h, "pipe");
        assert_eq!(all.len(), 1, "{plane}: {}", h.state().status.text);
        assert!(out(all[0].0) < 0.01 && out(all[0].1) < 0.01, "off the plane: {all:?}");
        // The second within the angle it takes, 45 degrees across the plane.
        assert!(near(all[0].0, a, 40.0) && near(all[0].1, b, 150.0), "{plane}: {all:?}");
    }
}

#[test]
fn the_slope_of_selected_pipes_is_typed_in_the_options_bar_and_the_ribbon_keeps_its_height() {
    let mut h = wide(r#"pipe {"points": [[1000, 1000], [5000, 1000]], "offset": 1000}"#);
    h.run();
    let foot = h.state().work.top();
    let id = ids(&h, "pipe")[0];
    h.state_mut().selection = vec![id];
    h.run();
    h.run();
    assert!((h.state().work.top() - foot).abs() < 0.5, "the ribbon grew from {foot} to {}", h.state().work.top());
    let field = h.get_by_label("Slope:").rect();
    assert!(h.state().options_rect.expand(1.0).contains_rect(field), "in the floating bar: {field:?} in {:?}", h.state().options_rect);
    type_into(&mut h, "Slope:", "2");
    press(&mut h, "Apply Slope");
    let (a, b) = axes(&h, "pipe")[0];
    assert!(((a[2] - b[2]).abs() - 80.0).abs() < 0.5, "{a:?} {b:?}: {}", h.state().status.text);
}

#[test]
fn ducts_have_a_tab_of_their_own() {
    let mut h = app(BOX);
    press(&mut h, "Plumbing");
    assert!(h.query_by_label("Duct").is_none());
    press(&mut h, "HVAC");
    press(&mut h, "Duct");
    assert_eq!(h.state().tool, Tool::Run("duct", None));
}

#[test]
fn a_pipes_slope_arrow_is_switched_off_in_its_properties() {
    let mut h = app(r#"pipe {"points": [[1000, 1000], [5000, 1000]], "offset": 1000, "slope": 2}"#);
    let id = ids(&h, "pipe")[0];
    click(&mut h, P2(3000.0, 1000.0));
    assert_eq!((h.state().selection.clone(), field(&h, id, "slope_arrow")), (vec![id], json!(true)));
    press(&mut h, "Slope Arrow");
    assert_eq!(field(&h, id, "slope_arrow"), json!(false), "{}", h.state().status.text);
}

#[test]
fn a_types_system_and_insulation_are_set_in_type_properties() {
    let mut h = app(r#"pipe {"points": [[1000, 1000], [5000, 1000]], "offset": 1000, "type": "PVC Water"}"#);
    click(&mut h, P2(3000.0, 1000.0));
    press(&mut h, "Edit Type");
    assert!(h.query_by_label("System Type").is_some());
    h.get_by_role_and_label(Role::ComboBox, "System Type").click();
    h.run();
    let system = h.state().session.model.systems(bimcraft_core::routing::Carrier::Pipe).keys().find(|s| s.contains("Hot")).unwrap().clone();
    press(&mut h, &system);
    type_into(&mut h, "Insulation Thickness", "25");
    press(&mut h, "OK");
    let t = h.state().session.model.types.runs["pipe"]["PVC Water"].clone();
    assert_eq!((t.system.as_str(), t.insulation.map(|i| i.thickness)), (system.as_str(), Some(25.0)), "{}", h.state().status.text);
}

#[test]
fn routing_preferences_give_a_type_the_standard_fittings() {
    let mut h = drawing("cabletray", "");
    let name = h.state().session.model.default_type("cabletray").unwrap().to_string();
    h.state_mut().open_routing_preferences("cabletray", &name);
    h.run();
    press(&mut h, "Standard Fittings");
    let pref = h.state().session.model.types.runs["cabletray"][&name].routing.clone().expect("a preference");
    assert!(!pref.elbow.is_empty() && !pref.junction.is_empty() && !pref.cross.is_empty(), "{pref:?}");
    assert_eq!(h.state().routing.prefs.as_ref().map(|d| d.pref.clone()), Some(pref), "the dialog shows them");
}

#[test]
fn the_status_line_says_what_a_click_does_in_every_view() {
    let mut h = wide(r#"section {"name": "S", "start": [0, 2000], "end": [8000, 2000], "depth": 6000}"#);
    let s = ids(&h, "section")[0];
    for sheet in [Sheet::Section(s), Sheet::View3D] {
        h.state_mut().open_sheet(sheet);
        for category in ["pipe", "duct", "cabletray", "conduit"] {
            h.state_mut().set_tool(Tool::Run(category, None));
            h.run();
            assert_eq!(h.state().prompt(), crate::structure::hint(&Tool::Run(category, None)).unwrap(), "{category}");
        }
    }
}

/// Pictures of drawing in a section and in 3D on a leaning work plane, of a selected pipe's floating bar, the HVAC tab and Type
/// Properties, when `BIMCRAFT_ROUTING_DUMP` names a folder: what to look at after a change here.
#[test]
fn drawing_in_every_view_gallery() {
    let Ok(folder) = std::env::var("BIMCRAFT_ROUTING_DUMP") else { return };
    let save = |h: &mut Harness<BimApp>, name: &str| {
        h.run();
        h.render().unwrap().save(std::path::Path::new(&folder).join(format!("draw-{name}.png"))).unwrap();
    };
    let script = r#"duct {"points": [[1000, 3000], [4000, 3000]], "offset": 1000}
pipe {"points": [[3000, 1000], [3000, 5000]], "offset": 2000}
cable_tray {"points": [[1000, 4000], [6000, 4000]], "offset": 2600}
section {"name": "S", "start": [0, 2000], "end": [8000, 2000], "depth": 6000}"#;
    let mut h = wide(script);
    let s = ids(&h, "section")[0];
    h.state_mut().open_sheet(Sheet::Section(s));
    h.state_mut().set_tool(Tool::Run("duct", None));
    h.run();
    click(&mut h, P2(4000.0, 1000.0));
    let at = h.state().screen(P2(4000.0, 2300.0));
    h.hover_at(at);
    save(&mut h, "section");
    let mut h = wide(script);
    shortcut(&mut h, "3D");
    h.state_mut().run("work_plane", json!({"points": [[0, 0, 0], [6000, 0, 0], [0, 3000, 3000]]}));
    h.state_mut().set_tool(Tool::Run("duct", None));
    h.run();
    for p in [[1000.0, 500.0, 500.0], [4000.0, 500.0, 500.0]] {
        let at = h.state().screen3(p);
        click_at(&mut h, at);
    }
    let at = h.state().screen3([4000.0, 2500.0, 2500.0]);
    h.hover_at(at);
    save(&mut h, "3d");
    let mut h = wide(script);
    press(&mut h, "HVAC");
    let pipe = ids(&h, "pipe")[0];
    h.state_mut().selection = vec![pipe];
    save(&mut h, "selected");
    h.state_mut().selection.clear();
    press(&mut h, "HVAC");
    save(&mut h, "hvac");
    h.state_mut().selection = vec![pipe];
    h.run();
    press(&mut h, "Edit Type");
    save(&mut h, "type");
}
