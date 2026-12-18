//! The Site tab's Landscape panel, driven as a user drives it: Terrain Analysis read and read again with breaks typed,
//! Scatter over the selected toposolid, Number into a project parameter, and Step Walls on the walls selected.

use super::*;

/// A toposolid on the level, 10 m square, rising 2 m to the east.
const GROUND: &str = r#"toposolid {"boundary": [[0, 0], [10000, 0], [10000, 10000], [0, 10000]], "points": [[0, 0, 0], [10000, 0, 2000], [10000, 10000, 2000], [0, 10000, 0]]}"#;

/// The app on the ground, in a window wide enough for the Site tab's panels, with `category`'s elements selected.
fn on(script: &str, category: &str) -> Harness<'static, BimApp> {
    let mut h = wide(script);
    h.state_mut().selection = ids(&h, category);
    h.run();
    press(&mut h, "Site");
    h
}

/// What `elements` tells of the element.
fn told(h: &mut Harness<BimApp>, category: &str, id: Id) -> Value {
    let all = h.state_mut().run("elements", json!({"category": category})).unwrap();
    all["elements"].as_array().unwrap().iter().find(|e| e["id"] == json!(id)).cloned().unwrap()
}

#[test]
fn the_landscape_tools_wait_for_what_they_work_on() {
    let mut h = wide(GROUND);
    press(&mut h, "Site");
    for tool in ["Terrain Analysis", "Scatter", "Number", "Step Walls"] {
        press(&mut h, tool);
        assert!(h.query_by_label("Cancel").is_none() && h.query_by_label("Close").is_none(), "{tool} opened with nothing selected");
    }
}

#[test]
fn terrain_analysis_reads_the_selected_ground_and_again_with_the_breaks_typed() {
    let mut h = on(GROUND, "toposolid");
    press(&mut h, "Terrain Analysis");
    // 2 m up over 10 m: 20 % everywhere, 100 m² in plan and a little more on the slope.
    assert!(h.query_by_label("20 % (11.31°)").is_some());
    assert!(h.query_by_label("101.98 m²").is_some());
    assert!(h.query_by_label("2000 mm").is_some());
    type_into(&mut h, "Slope breaks (%)", "10, 30");
    type_into(&mut h, "Height breaks (mm)", "500");
    press(&mut h, "Analyse");
    assert!(h.query_by_label("10 % – 30 %").is_some(), "{}", h.state().status.text);
    assert!(h.query_by_label("under 500").is_some());
    assert!(h.query_by_label("25.00 m²").is_some());
    // What is no number is said in the box, which stays.
    type_into(&mut h, "Slope breaks (%)", "steep");
    press(&mut h, "Analyse");
    assert!(h.query_by_label("`steep` is not a number").is_some());
    press(&mut h, "Close");
    assert!(h.query_by_label("Analyse").is_none());
}

#[test]
fn scatter_places_components_over_the_selected_toposolid() {
    let mut h = on(GROUND, "toposolid");
    press(&mut h, "Scatter");
    type_into(&mut h, "Spacing", "2500");
    type_into(&mut h, "In from the edge", "100");
    press(&mut h, "OK");
    assert!(h.query_by_label("Cancel").is_none(), "{}", h.state().status.text);
    // A place every 2.5 m, the first half a place in from the corner: 4 by 4, and selected.
    let made = ids(&h, "component");
    assert_eq!(made.len(), 16, "{}", h.state().status.text);
    assert_eq!(h.state().selection, made);
    assert_eq!(h.state().status.text, "Placed 16 components.");
    // One Undo takes them all away.
    h.state_mut().run("undo", json!({})).unwrap();
    assert!(ids(&h, "component").is_empty());
}

#[test]
fn scatter_offers_the_family_it_placed_last() {
    let mut h = on(GROUND, "toposolid");
    let ground = h.state().selection.clone();
    press(&mut h, "Scatter");
    pick(&mut h, Role::ComboBox, "Family");
    press(&mut h, "Chair");
    press(&mut h, "OK");
    assert!(!ids(&h, "component").is_empty(), "{}", h.state().status.text);
    let chairs = h.state().session.model.elements.values().filter(|e| matches!(e, Element::Component(c) if c.family == "Chair")).count();
    assert_eq!(chairs, ids(&h, "component").len());
    h.state_mut().selection = ground;
    h.run();
    press(&mut h, "Scatter");
    type_into(&mut h, "Spacing", "5000");
    press(&mut h, "OK");
    let chairs = h.state().session.model.elements.values().filter(|e| matches!(e, Element::Component(c) if c.family == "Chair")).count();
    assert_eq!(chairs, ids(&h, "component").len(), "the second scatter is of chairs too");
}

#[test]
fn scatter_at_random_takes_a_count_and_says_what_is_wrong_in_its_box() {
    let mut h = on(GROUND, "toposolid");
    press(&mut h, "Scatter");
    pick(&mut h, Role::RadioButton, "At random");
    type_into(&mut h, "How many", "many");
    press(&mut h, "OK");
    assert!(h.query_by_label("How many: `many` is not a whole number").is_some());
    type_into(&mut h, "How many", "12");
    press(&mut h, "OK");
    assert_eq!(ids(&h, "component").len(), 12, "{}", h.state().status.text);
}

#[test]
fn number_writes_the_selection_in_its_order_into_a_parameter() {
    let script = r#"component {"family": "Chair", "at": [1000, 1000]}
component {"family": "Chair", "at": [2000, 1000]}
component {"family": "Chair", "at": [3000, 1000]}
parameter {"name": "Tree No", "kind": "text", "categories": ["component"]}"#;
    let mut h = wide(script);
    let chairs = ids(&h, "component");
    // Selected last to first.
    h.state_mut().selection = chairs.iter().rev().copied().collect();
    h.run();
    press(&mut h, "Site");
    press(&mut h, "Number");
    assert!(h.query_by_label("3 elements, numbered in the order they were selected.").is_some());
    type_into(&mut h, "Prefix", "T-");
    type_into(&mut h, "Digits", "2");
    press(&mut h, "OK");
    assert_eq!(h.state().status.text, "Numbered 3 elements.");
    assert_eq!(told(&mut h, "component", chairs[2])["params"]["Tree No"], "T-01");
    assert_eq!(told(&mut h, "component", chairs[0])["params"]["Tree No"], "T-03");
}

#[test]
fn number_asks_for_a_parameter_when_the_project_has_none() {
    let mut h = wide(r#"component {"family": "Chair", "at": [1000, 1000]}"#);
    h.state_mut().selection = ids(&h, "component");
    h.run();
    press(&mut h, "Site");
    press(&mut h, "Number");
    assert!(h.query_by_label_contains("no text or number parameter").is_some());
    press(&mut h, "Cancel");
}

#[test]
fn step_walls_makes_the_selected_wall_again_in_level_lengths() {
    let script = format!("{GROUND}\nwall {}", json!({"points": [[0, 5000], [10000, 5000]]}));
    let mut h = on(&script, "wall");
    let old = ids(&h, "wall");
    press(&mut h, "Step Walls");
    type_into(&mut h, "Top over the ground", "1000");
    type_into(&mut h, "Longest length", "2500");
    press(&mut h, "OK");
    assert!(h.query_by_label("Cancel").is_none(), "{}", h.state().status.text);
    let made = ids(&h, "wall");
    assert_eq!(made.len(), 4, "{}", h.state().status.text);
    assert!(!made.contains(&old[0]));
    assert_eq!(h.state().selection, made);
    // The second length, from 2.5 m to 5 m: the ground beside it from 500 to 1000, so it stands 1500 tall from 500.
    let second = told(&mut h, "wall", made[1]);
    assert_eq!((second["base_offset"].as_f64(), second["height"].as_f64()), (Some(500.0), Some(1500.0)), "{second}");
}

/// The Landscape panel and its four boxes, written to `BIMCRAFT_SITE_DUMP` when it is set (nothing otherwise).
#[test]
fn landscape_screenshots() {
    let Ok(folder) = std::env::var("BIMCRAFT_SITE_DUMP") else { return };
    std::fs::create_dir_all(&folder).unwrap();
    let save = |h: &mut Harness<'static, BimApp>, name: &str| {
        h.render().unwrap().save(std::path::Path::new(&folder).join(format!("landscape-{name}.png"))).unwrap();
    };
    let script = format!(
        "{GROUND}\nwall {}\nparameter {}",
        json!({"points": [[0, 5000], [10000, 5000]]}),
        json!({"name": "Tree No", "kind": "text", "categories": ["component"]})
    );
    let mut h = on(&script, "toposolid");
    save(&mut h, "ribbon");
    press(&mut h, "Terrain Analysis");
    save(&mut h, "analysis");
    press(&mut h, "Close");
    press(&mut h, "Scatter");
    save(&mut h, "scatter");
    press(&mut h, "OK");
    save(&mut h, "scattered");
    press(&mut h, "Number");
    save(&mut h, "number");
    press(&mut h, "Cancel");
    h.state_mut().selection = ids(&h, "wall");
    h.run();
    press(&mut h, "Site");
    press(&mut h, "Step Walls");
    save(&mut h, "step");
    press(&mut h, "OK");
    h.state_mut().open_sheet(crate::Sheet::View3D);
    h.run();
    save(&mut h, "stepped-3d");
}
