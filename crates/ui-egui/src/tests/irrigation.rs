//! Site > Irrigation: the Irrigation Pipe tool lays a pipe under the toposolid it is drawn over, as deep as the Options Bar
//! says.

use super::*;

/// A ground rising to the east under the plan's middle.
const GROUND: &str = r#"toposolid {"boundary": [[-2000, -2000], [8000, -2000], [8000, 8000], [-2000, 8000]], "points": [[-2000, -2000, 0], [8000, -2000, 1000], [8000, 8000, 1000], [-2000, 8000, 0]]}"#;

#[test]
fn the_irrigation_panels_pipe_tool_lays_a_pipe_following_the_ground_at_the_depth_given() {
    let mut h = wide(GROUND);
    press(&mut h, "Irrigation");
    assert!(h.query_by_label("Irrigation Pipe").is_some(), "the Irrigation panel's tool is on the Site tab");
    press(&mut h, "Irrigation Pipe");
    assert!(matches!(h.state().tool, Tool::Run("irrigationpipe", None)), "the tool is on");
    assert!(h.state().site.irrigation.follow, "it follows the ground unless turned off");
    h.state_mut().site.irrigation.depth = "400".into();
    h.run();
    click(&mut h, P2(0.0, 1000.0));
    click(&mut h, P2(5000.0, 1000.0));
    let m = &h.state().session.model;
    let pipes: Vec<_> = m.elements.iter().filter(|(_, e)| e.category() == "irrigationpipe").collect();
    assert_eq!(pipes.len(), 1, "one irrigation pipe");
    let (id, e) = pipes[0];
    let f = e.run().and_then(|r| r.follow).expect("it follows the ground");
    assert!((f.depth - 400.0).abs() < 1e-6, "{f:?}");
    let ground = m.elements.iter().find(|(_, e)| matches!(e, Element::Toposolid(_))).map(|(id, _)| *id).expect("the ground");
    assert_eq!(f.host, m.guid(ground));
    // Its start lies 400 under the ground there (0.1 mm a mm up from x = -2000).
    let j = bimcraft_core::element_json(m, *id);
    let z = j["axis"][0][2].as_f64().unwrap_or_default();
    assert!((z - (200.0 - 400.0)).abs() < 0.5, "{j}");
}

#[test]
fn with_follow_ground_off_the_pipe_is_laid_at_its_offset() {
    let mut h = wide(GROUND);
    shortcut(&mut h, "IP");
    h.state_mut().site.irrigation.follow = false;
    click(&mut h, P2(0.0, 1000.0));
    click(&mut h, P2(5000.0, 1000.0));
    let m = &h.state().session.model;
    let r = m.elements.values().find(|e| e.category() == "irrigationpipe").and_then(|e| e.run()).cloned().expect("an irrigation pipe");
    assert!(r.follow.is_none());
}

/// The tool on, its Follow Ground on at 400 mm deep, over the ground.
fn following() -> Harness<'static, BimApp> {
    let mut h = wide(GROUND);
    h.state_mut().site.irrigation.depth = "400".into();
    h
}

/// The one irrigation pipe there is: how deep it follows, and its line in plan.
fn laid(h: &Harness<BimApp>) -> (Option<f64>, P2, P2) {
    let m = &h.state().session.model;
    let runs: Vec<_> = m.elements.values().filter(|e| e.category() == "irrigationpipe").filter_map(|e| e.run()).collect();
    assert_eq!(runs.len(), 1, "one irrigation pipe: {}", h.state().status.text);
    (runs[0].follow.map(|f| f.depth), runs[0].start, runs[0].end)
}

#[test]
fn drawn_in_the_3d_view_it_follows_the_ground_under_the_points_clicked() {
    let mut h = following();
    shortcut(&mut h, "3D");
    h.state_mut().set_tool(Tool::Run("irrigationpipe", None));
    h.run();
    for p in [[0.0, 1000.0, 0.0], [5000.0, 1000.0, 0.0]] {
        let at = h.state().screen3(p);
        click_at(&mut h, at);
    }
    let (depth, a, b) = laid(&h);
    assert_eq!(depth, Some(400.0));
    assert!(a.dist(P2(0.0, 1000.0)) < 60.0 && b.dist(P2(5000.0, 1000.0)) < 60.0, "{a:?} {b:?}");
}

#[test]
fn drawn_in_a_section_it_follows_the_ground_and_straight_up_it_is_a_riser() {
    let mut h = following();
    h.state_mut().run("section", json!({"name": "S", "start": [-1000, 1000], "end": [7000, 1000], "depth": 6000}));
    let s = ids(&h, "section")[0];
    h.state_mut().open_sheet(Sheet::Section(s));
    h.state_mut().set_tool(Tool::Run("irrigationpipe", None));
    h.run();
    click(&mut h, P2(1000.0, 0.0));
    click(&mut h, P2(6000.0, 0.0));
    let (depth, a, b) = laid(&h);
    assert_eq!(depth, Some(400.0));
    assert!(a.dist(P2(0.0, 1000.0)) < 1.0 && b.dist(P2(5000.0, 1000.0)) < 1.0, "{a:?} {b:?}");
    let mut h = following();
    h.state_mut().run("section", json!({"name": "S", "start": [-1000, 1000], "end": [7000, 1000], "depth": 6000}));
    let s = ids(&h, "section")[0];
    h.state_mut().open_sheet(Sheet::Section(s));
    h.state_mut().set_tool(Tool::Run("irrigationpipe", None));
    h.run();
    click(&mut h, P2(1000.0, 0.0));
    click(&mut h, P2(1000.0, 900.0));
    let (depth, a, b) = laid(&h);
    assert_eq!(depth, None, "a riser stands where it is drawn");
    assert!(a.dist(b) < 0.01);
}

#[test]
fn a_selected_irrigation_pipe_shows_its_depth_and_a_drip_lines_flow_and_its_depth_is_typed() {
    let mut h = following();
    let host = ids(&h, "toposolid")[0];
    h.state_mut().run(
        "irrigation_pipe",
        json!({"points": [[0, 1000], [5000, 1000]], "type": "Drip Line 16 mm", "follow": {"host": host, "depth": 400}}),
    );
    let id = ids(&h, "irrigationpipe")[0];
    h.state_mut().selection = vec![id];
    h.run();
    h.run();
    for label in ["Reference Level", "Depth Below Ground", "Drip Rate (L/h per m)", "Flow (L/min)", "Length"] {
        assert!(h.query_all_by_label(label).next().is_some(), "no {label}");
    }
    assert!(h.query_all_by_label("Slope Arrow").next().is_none());
    type_into(&mut h, "Depth Below Ground", "250");
    h.key_press(Key::Enter);
    h.run();
    let m = &h.state().session.model;
    assert_eq!(m.elements.get(id).and_then(|e| e.run()).and_then(|r| r.follow).map(|f| f.depth), Some(250.0), "{}", h.state().status.text);
}

#[test]
fn a_lateral_started_on_a_main_goes_on_at_the_mains_depth_and_joins_it() {
    let mut h = following();
    let host = ids(&h, "toposolid")[0];
    h.state_mut().run("irrigation_pipe", json!({"points": [[0, 1000], [5000, 1000]], "size": 50, "follow": {"host": host, "depth": 700}}));
    h.state_mut().set_tool(Tool::Run("irrigationpipe", None));
    h.run();
    click(&mut h, P2(2000.0, 1000.0));
    click(&mut h, P2(2000.0, 3000.0));
    let m = &h.state().session.model;
    let depths: Vec<_> =
        m.elements.values().filter(|e| e.category() == "irrigationpipe").filter_map(|e| e.run()?.follow).map(|f| f.depth).collect();
    assert_eq!(depths, [700.0; 3], "the main in two parts, and the lateral: {}", h.state().status.text);
    let tees = m.elements.values().filter(|e| matches!(e, Element::Component(c) if c.fitting.is_some())).count();
    assert_eq!(tees, 1);
}

/// The sprinklers there are, as `element_json` tells them.
fn heads(h: &Harness<BimApp>) -> Vec<serde_json::Value> {
    let m = &h.state().session.model;
    let is =
        |e: &Element| matches!(e, Element::Component(c) if m.families.get(&c.family).is_some_and(bimcraft_core::irrigation::head::throws));
    m.elements.iter().filter(|(_, e)| is(e)).map(|(id, _)| bimcraft_core::element_json(m, *id)).collect()
}

#[test]
fn the_sprinkler_tool_places_a_head_on_the_ground_with_the_options_bars_arc_and_radius() {
    let mut h = wide(GROUND);
    press(&mut h, "Irrigation");
    shortcut(&mut h, "SK");
    assert!(h.state().placing_sprinkler(), "the tool is on: {}", h.state().status.text);
    type_into(&mut h, "Radius:", "3000");
    type_into(&mut h, "Arc:", "90");
    type_into(&mut h, "Start Angle:", "180");
    click(&mut h, P2(3000.0, 1000.0));
    let placed = heads(&h);
    assert_eq!(placed.len(), 1, "{}", h.state().status.text);
    let e = &placed[0];
    let want = [("radius", 3000.0), ("arc", 90.0), ("start_angle", 180.0)];
    assert!(want.iter().all(|(k, x)| (e[*k].as_f64().unwrap_or(f64::NAN) - x).abs() < 1e-6), "{e}");
    // On the ground there: 0.1 mm a mm up from x = -2000.
    let m = &h.state().session.model;
    let c = m.elements.values().find_map(|e| if let Element::Component(c) = e { Some(c) } else { None }).expect("the head");
    assert!(c.host.is_some() && (c.offset - 500.0).abs() < 1.0, "{c:?}");
    // The tool stays on, and refuses what its type can't throw.
    type_into(&mut h, "Radius:", "90000");
    click(&mut h, P2(5000.0, 5000.0));
    assert_eq!(heads(&h).len(), 1);
    assert!(h.state().status.error && h.state().status.text.contains("Radius"), "{}", h.state().status.text);
    type_into(&mut h, "Radius:", "far");
    click(&mut h, P2(5000.0, 5000.0));
    assert!(h.state().status.error && h.state().status.text.contains("far"), "{}", h.state().status.text);
}

#[test]
fn in_the_3d_view_a_sprinkler_goes_on_the_ground_under_the_cursor() {
    let mut h = wide(GROUND);
    shortcut(&mut h, "3D");
    shortcut(&mut h, "SK");
    let at = h.state().screen3([3000.0, 1000.0, 500.0]);
    click_at(&mut h, at);
    assert_eq!(heads(&h).len(), 1, "{}", h.state().status.text);
    let m = &h.state().session.model;
    let c = m.elements.values().find_map(|e| if let Element::Component(c) = e { Some(c) } else { None }).expect("the head");
    assert!(c.host.is_some() && c.at.dist(P2(3000.0, 1000.0)) < 100.0 && (c.offset - 500.0).abs() < 20.0, "{c:?}");
}

#[test]
fn show_coverage_hatches_what_heads_water_in_this_view_and_takes_it_away() {
    let mut h = wide(GROUND);
    press(&mut h, "Irrigation");
    let shown = |h: &Harness<BimApp>| {
        let view = h.state().annotation_view().expect("a plan");
        !plan_graphics(h, view).hides("irrigationcoverage")
    };
    assert!(!shown(&h));
    press(&mut h, "Show Coverage");
    assert!(shown(&h), "{}", h.state().status.text);
    press(&mut h, "Show Coverage");
    assert!(!shown(&h));
}

#[test]
fn every_ribbon_tab_stays_in_sight_beside_a_contextual_one_at_the_windows_usual_width() {
    let mut h = app(BOX);
    let manage = h.get_by_label("Manage").rect();
    shortcut(&mut h, "IP");
    assert!(h.query_by_label("Modify | Place Irrigation Pipe").is_some());
    assert_eq!(h.get_by_label("Manage").rect(), manage, "a contextual tab moves none of the others");
    // The first and the last tab, both inside the window.
    for label in ["Architecture", "Irrigation", "Modify | Place Irrigation Pipe"] {
        let r = h.get_by_label(label).rect();
        assert!(r.min.x >= 0.0 && r.max.x <= 1280.0 - 32.0, "{label}: {r:?}");
    }
}

/// The irrigation valves there are, as `element_json` tells them.
fn valves(h: &Harness<BimApp>) -> Vec<serde_json::Value> {
    let m = &h.state().session.model;
    let is = |e: &Element| matches!(e, Element::Component(c) if m.families.get(&c.family).is_some_and(|f| f.category == bimcraft_core::family::Category::IrrigationValve));
    m.elements.iter().filter(|(_, e)| is(e)).map(|(id, _)| bimcraft_core::element_json(m, *id)).collect()
}

#[test]
fn the_valve_tool_puts_a_zone_valve_in_the_pipe_clicked_with_its_zones_name_and_the_pipes_size() {
    let mut h = following();
    let host = ids(&h, "toposolid")[0];
    h.state_mut().run("irrigation_pipe", json!({"points": [[0, 1000], [5000, 1000]], "size": 50, "follow": {"host": host, "depth": 450}}));
    press(&mut h, "Irrigation");
    shortcut(&mut h, "VI");
    assert!(h.state().placing_valve(), "the tool is on: {}", h.state().status.text);
    // The Options Bar is one row.
    let rows = ["Valve:", "Zone:", "Depth:"].map(|l| h.get_by_label(l).rect().center().y);
    assert!(rows.iter().all(|y| (y - rows[0]).abs() < 4.0), "{rows:?}");
    type_into(&mut h, "Zone:", "Front lawn");
    click(&mut h, P2(2000.0, 1000.0));
    let placed = valves(&h);
    assert_eq!(placed.len(), 1, "{}", h.state().status.text);
    let e = &placed[0];
    assert_eq!((&e["zone"], &e["type"], &e["params"]["Pipe Depth"]), (&json!("Front lawn"), &json!("DN 50"), &json!(450.0)), "{e}");
    assert_eq!(ids(&h, "irrigationpipe").len(), 2, "the pipe is parted");
    // Off a pipe, it lies as deep as the Options Bar says.
    type_into(&mut h, "Depth:", "600");
    click(&mut h, P2(3000.0, 5000.0));
    let placed = valves(&h);
    assert_eq!((placed.len(), &placed[1]["params"]["Pipe Depth"]), (2, &json!(600.0)), "{}", h.state().status.text);
}

#[test]
fn irrigation_colors_paint_the_view_by_zone_and_place_their_legend() {
    let mut h = wide(GROUND);
    h.state_mut().run("irrigation_pipe", json!({"points": [[0, 1000], [5000, 1000]], "size": 50}));
    h.state_mut().run("valve", json!({"at": [1000, 1000], "zone": "A"}));
    press(&mut h, "Irrigation");
    let by = |h: &Harness<BimApp>| plan_graphics(h, h.state().annotation_view().expect("a plan")).irrigation_colors;
    press(&mut h, "Irrigation Colors");
    press(&mut h, "By Zone");
    assert_eq!(by(&h), Some(bimcraft_core::irrigation::colours::By::Zone), "{}", h.state().status.text);
    press(&mut h, "Irrigation Colors");
    press(&mut h, "Colors Legend");
    assert_eq!(h.state().tool, Tool::IrrigationLegend);
    click(&mut h, P2(1000.0, 6000.0));
    assert_eq!(ids(&h, "table").len(), 1, "{}", h.state().status.text);
    assert_eq!(h.state().tool, Tool::Modify);
    // The legend is selected, on a tab of its own.
    press(&mut h, "Irrigation");
    press(&mut h, "Irrigation Colors");
    press(&mut h, "By System");
    assert_eq!(by(&h), None);
}

#[test]
fn a_water_source_is_placed_with_the_component_tool() {
    let mut h = wide(GROUND);
    press(&mut h, "Irrigation");
    press(&mut h, "Water Source");
    press(&mut h, "Irrigation Pump: DN 50");
    assert_eq!((h.state().tool.clone(), h.state().placing().map(|p| p.0)), (Tool::Component, Some("Irrigation Pump".into())));
    click(&mut h, P2(3000.0, 1000.0));
    let m = &h.state().session.model;
    let sources = m.elements.keys().filter(|id| bimcraft_core::irrigation::zones::source(m, **id).is_some()).count();
    assert_eq!(sources, 1, "{}", h.state().status.text);
}

/// Two zones off one pump that gives 5 L/min: Beds, one sprinkler, and Lawn, three, which is too many.
fn two_zones() -> Harness<'static, BimApp> {
    let mut h = wide(GROUND);
    let app = h.state_mut();
    let given = json!({"Available Flow": 5, "Available Pressure": 400});
    app.run("component", json!({"family": "Irrigation Pump", "type": "DN 50", "at": [-200, 1000], "offset": -140, "params": given}));
    app.run("irrigation_pipe", json!({"points": [[0, 1000], [7000, 1000]], "offset": 0, "size": 50}));
    for (x, n, zone) in [(2000, 1, "Beds"), (6000, 3, "Lawn")] {
        app.run("irrigation_pipe", json!({"points": [[x, 1000], [x, 1000 + 2000 * n]], "offset": 0, "size": 32}));
        for k in 1..=n {
            let at = [x, 1000 + 2000 * k];
            app.run("sprinkler", json!({"at": at, "radius": 2000, "offset": 150, "host": {"level": "Level 1"}}));
        }
        app.run("valve", json!({"at": [x, 1700], "zone": zone}));
    }
    h.run();
    press(&mut h, "Irrigation");
    h
}

#[test]
fn irrigation_check_dialog_selects_a_zone() {
    let mut h = two_zones();
    press(&mut h, "Irrigation Check");
    let text = painted_text(&h);
    assert!(text.iter().any(|t| t == "Beds") && text.iter().any(|t| t == "Fails") && text.iter().any(|t| t == "OK"), "{text:?}");
    // A soil slower than the sprinklers breaks the watering up.
    assert!(!text.iter().any(|t| t.contains("min a day")), "{text:?}");
    choose(&mut h, "Soil:", "Clay");
    type_role(&mut h, Role::SpinButton, "Days a week:", "1");
    let text = painted_text(&h);
    assert!(text.iter().any(|t| t.contains("min a day")), "{text:?}");
    press(&mut h, "Beds");
    assert!(h.query_by_label("Zone Schedule").is_none(), "the box closes on what it selects");
    let m = &h.state().session.model;
    let picked: Vec<_> = h.state().selection.iter().map(|id| bimcraft_core::element_json(m, *id)).collect();
    assert!(picked.len() >= 3 && picked.iter().all(|e| e["zone"] == json!("Beds")), "{picked:?}");
}

#[test]
fn irrigation_check_brings_the_view_to_what_it_shows() {
    let mut h = two_zones();
    // The plan left somewhere else, close in.
    let far = |h: &mut Harness<BimApp>| {
        let level = h.state().session.model.levels()[0].0;
        h.state_mut().canvas.show(level, P2(90_000.0, 90_000.0), P2(91_000.0, 91_000.0));
        h.run();
    };
    let seen = |h: &Harness<BimApp>, p: P2| h.state().canvas.rect.contains(h.state().screen(p));
    far(&mut h);
    assert!(!seen(&h, P2(2000.0, 3000.0)));
    press(&mut h, "Irrigation Check");
    press(&mut h, "Beds");
    assert!(seen(&h, P2(2000.0, 1700.0)) && seen(&h, P2(2000.0, 3000.0)), "its valve and its sprinkler are on screen");
    // Show, beside a warning.
    far(&mut h);
    press(&mut h, "Irrigation");
    press(&mut h, "Irrigation Check");
    let at = h.get_all_by_label("Show").next().expect("a warning to show").rect().center();
    click_at(&mut h, at);
    assert!(!h.state().selection.is_empty());
    let first = h.state().selection[0];
    let m = std::sync::Arc::clone(&h.state().session.model);
    let [lo, hi] = bimcraft_core::inquiry::around(&m, &[first]).unwrap();
    assert!(seen(&h, P2((lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0)));
    // In the 3D view the camera goes there, looking as it did.
    shortcut(&mut h, "3D");
    let was = h.state().orbit.camera.unwrap();
    h.state_mut().go_to(vec![first]);
    h.run();
    let now = h.state().orbit.camera.unwrap();
    assert!((was.azimuth, was.elevation) == (now.azimuth, now.elevation) && now.scale > was.scale, "{now:?}");
    assert!((now.target[0] - (lo[0] + hi[0]) / 2.0).abs() < 1.0);
}

#[test]
fn the_zone_schedule_opens_from_the_check_and_is_made_once() {
    let mut h = two_zones();
    for _ in 0..2 {
        press(&mut h, "Irrigation");
        press(&mut h, "Irrigation Check");
        press(&mut h, "Zone Schedule");
        assert!(matches!(h.state().sheet, Sheet::Table(_)), "{}", h.state().status.text);
    }
    assert_eq!(ids(&h, "schedule").len(), 1);
    let text = painted_text(&h);
    assert!(text.iter().any(|t| t == "Lawn") && text.iter().any(|t| t.contains("Precipitation Rate")), "{text:?}");
}

/// A garden in the window with the Valve tool in hand, coloured by zone, in the three looks, to look at: run with
/// `BIMCRAFT_IRRIGATION_UI_DUMP` a folder.
#[test]
fn the_irrigation_tab_in_three_looks() {
    let Ok(folder) = std::env::var("BIMCRAFT_IRRIGATION_UI_DUMP") else { return };
    std::fs::create_dir_all(&folder).unwrap();
    for (name, dark, light_canvas) in [("light", false, false), ("dark", true, false), ("dark-ui-light-canvas", true, true)] {
        let mut h = following();
        h.ctx.set_theme(if dark { egui::ThemePreference::Dark } else { egui::ThemePreference::Light });
        h.state_mut().light_canvas = light_canvas;
        h.set_size(vec2(1600.0, 1000.0));
        let host = ids(&h, "toposolid")[0];
        let follow = json!({"host": host, "depth": 300});
        for (y, zone) in [(1000.0, "Front lawn"), (4000.0, "Beds")] {
            h.state_mut().run("irrigation_pipe", json!({"points": [[0, y], [6000, y]], "size": 32, "follow": follow}));
            h.state_mut().run("valve", json!({"at": [1000, y], "zone": zone}));
            h.state_mut().run("sprinkler", json!({"at": [4000, y], "radius": 2000}));
        }
        let view = h.state().annotation_view().unwrap();
        h.state_mut().run("graphics", json!({"view": view, "irrigation_colors": "zone"}));
        shortcut(&mut h, "VI");
        press(&mut h, "Irrigation");
        h.run();
        h.render().unwrap().save(std::path::Path::new(&folder).join(format!("irrigation-{name}.png"))).unwrap();
        press(&mut h, "Irrigation Check");
        h.render().unwrap().save(std::path::Path::new(&folder).join(format!("irrigation-check-{name}.png"))).unwrap();
    }
}
