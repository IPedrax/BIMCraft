//! Components laid out over an area: the boundary of a selection or a view, the grid over it, placing components in
//! one undo step, and scanning a library folder of `.bimf` families with their previews.

use serde_json::{Value, json};

use crate::engine::Session;
use crate::model::{Element, Id};

fn run(s: &mut Session, c: &str, p: Value) -> Value {
    s.execute(c, &p).unwrap_or_else(|e| panic!("{c} {p}: {e}"))
}

fn err(s: &mut Session, c: &str, p: Value) -> String {
    match s.execute(c, &p) {
        Ok(v) => panic!("{c} {p} was accepted: {v}"),
        Err(e) => e,
    }
}

fn id(v: &Value) -> Id {
    v["id"].as_u64().unwrap_or_else(|| panic!("no id in {v}"))
}

fn house(s: &mut Session) {
    run(s, "wall", json!({"points": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]], "closed": true}));
}

fn tile_family(s: &mut Session) {
    run(
        s,
        "family",
        json!({
            "name": "Tile",
            "category": "generic",
            "types": {"Standard": {}},
            "forms": [{"profile": [[-100, -50], [100, -50], [100, 50], [-100, 50]], "to": 20}]
        }),
    );
}

fn temp_dir(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("bimcraft-components-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn a_floor_keeps_its_holes_and_a_room_reports_its_area() {
    let mut s = Session::new();
    let floor = id(&run(
        &mut s,
        "floor",
        json!({
            "boundary": [[0, 0], [1000, 0], [1000, 500], [0, 500]],
            "openings": [[[100, 100], [200, 100], [200, 200], [100, 200]]]
        }),
    ));
    let b = run(&mut s, "component_boundary", json!({"selection": [floor]}));
    assert_eq!(b["units"], "mm");
    assert_eq!(b["boundary"].as_array().unwrap().len(), 4);
    assert_eq!(b["holes"].as_array().unwrap().len(), 1);
    assert!((b["area_mm2"].as_f64().unwrap() - 490_000.0).abs() < 1e-6, "{b}");
    // The selection can name an element by its id or GUID; a view without a crop bounds the model's plan.
    let by_view = run(&mut s, "component_boundary", json!({"view": "Level 1"}));
    assert!(by_view["area_mm2"].as_f64().unwrap() >= 500_000.0, "{by_view}");
    assert_eq!(by_view["boundary"].as_array().unwrap().len(), 4);

    // A closed detail line is a polygon too.
    let outline = id(&run(&mut s, "detail_line", json!({"points": [[0, 0], [1000, 0], [1000, 500], [0, 500]], "closed": true})));
    let line = run(&mut s, "component_boundary", json!({"selection": [outline]}));
    assert_eq!(line["boundary"].as_array().unwrap().len(), 4);
    assert!((line["area_mm2"].as_f64().unwrap() - 500_000.0).abs() < 1e-6, "{line}");

    // Cropped to the view, a partly inside selection is left out unless `include_partial` clips it.
    run(&mut s, "crop", json!({"view": "Level 1", "region": [[200, -100], [800, 600]]}));
    assert!(err(&mut s, "component_boundary", json!({"selection": [floor], "view": "Level 1"})).contains("no element"));
    let clipped = run(&mut s, "component_boundary", json!({"selection": [floor], "view": "Level 1", "include_partial": true}));
    assert!((clipped["area_mm2"].as_f64().unwrap() - 300_000.0).abs() < 1e-6, "{clipped}");
    let crop_only = run(&mut s, "component_boundary", json!({"view": "Level 1"}));
    assert!((crop_only["area_mm2"].as_f64().unwrap() - 420_000.0).abs() < 1e-6, "{crop_only}");

    let mut s = Session::new();
    house(&mut s);
    let room = id(&run(&mut s, "room", json!({"point": [4000, 3000], "name": "Living"})));
    let b = run(&mut s, "component_boundary", json!({"selection": [room]}));
    assert!((b["area_mm2"].as_f64().unwrap() - 48_000_000.0).abs() < 1.0, "{b}");
    assert!(b["holes"].as_array().unwrap().is_empty());
    assert!(err(&mut s, "component_boundary", json!({})).contains("selection"));
}

#[test]
fn a_grid_counts_the_full_and_partial_components_of_a_boundary() {
    let mut s = Session::new();
    let boundary = json!([[0, 0], [1000, 0], [1000, 1000], [0, 1000]]);
    let g = run(
        &mut s,
        "component_grid",
        json!({
            "boundary": boundary,
            "component_width": 100,
            "component_height": 100,
            "spacing_x": 200,
            "spacing_y": 200
        }),
    );
    assert_eq!((g["full_count"].as_u64(), g["partial_count"].as_u64()), (Some(16), Some(20)), "{g}");
    let positions = g["positions"].as_array().unwrap();
    assert_eq!(positions.len(), 36);
    let full = positions.iter().find(|p| p["center"] == json!([400.0, 400.0])).expect("a full component at 400, 400");
    assert_eq!(full["partial"], false);
    assert_eq!(full["bounds"], json!([[350.0, 350.0], [450.0, 450.0]]));
    let edge = positions.iter().find(|p| p["center"] == json!([0.0, 0.0])).expect("a partial component at the corner");
    assert_eq!(edge["partial"], true);

    // Turned 90 degrees about the box centre (500, 500), the first centre goes to (1000, 0).
    let turned = run(
        &mut s,
        "component_grid",
        json!({
            "boundary": boundary,
            "component_width": 100,
            "component_height": 100,
            "spacing_x": 200,
            "spacing_y": 200,
            "rotation_deg": 90
        }),
    );
    assert_eq!((turned["full_count"].as_u64(), turned["partial_count"].as_u64()), (Some(16), Some(20)), "{turned}");
    let first = &turned["positions"][0];
    assert_eq!(first["center"], json!([1000.0, 0.0]), "{first}");
    assert_eq!(first["rotation"], 90.0);

    // A hole leaves out positions lying wholly in it.
    let holed = run(
        &mut s,
        "component_grid",
        json!({
            "boundary": boundary,
            "holes": [[[300, 300], [700, 300], [700, 700], [300, 700]]],
            "component_width": 100,
            "component_height": 100,
            "spacing_x": 200,
            "spacing_y": 200
        }),
    );
    assert!(holed["full_count"].as_u64().unwrap() < 16, "{holed}");
    let in_hole = holed["positions"].as_array().unwrap().iter().any(|p| p["center"] == json!([400.0, 400.0]));
    assert!(!in_hole, "a component wholly inside the hole isn't placed");

    // Alignment at a side starts the first rectangle on that edge.
    let started = run(
        &mut s,
        "component_grid",
        json!({
            "boundary": boundary,
            "component_width": 100,
            "component_height": 100,
            "spacing_x": 200,
            "spacing_y": 200,
            "alignment": "start"
        }),
    );
    assert_eq!(started["positions"][0]["center"], json!([50.0, 50.0]), "{}", started["positions"][0]);
    assert!(
        (err(
            &mut s,
            "component_grid",
            json!({"boundary": boundary, "component_width": 0, "component_height": 100,
        "spacing_x": 200, "spacing_y": 200})
        ))
        .contains("above zero")
    );
    assert!(
        (err(
            &mut s,
            "component_grid",
            json!({"boundary": boundary, "component_width": 100, "component_height": 100,
        "spacing_x": 200, "spacing_y": 200, "alignment": "left"})
        ))
        .contains("center, start or end")
    );
}

#[test]
fn placing_components_is_one_undo_step_and_loads_a_bimf_file() {
    let mut s = Session::new();
    tile_family(&mut s);
    let placed = run(
        &mut s,
        "component_place",
        json!({
            "family": "Tile",
            "positions": [
                {"center": [1000, 1000], "rotation": 0, "partial": false},
                {"center": [1500, 1000], "rotation": 90}
            ]
        }),
    );
    assert_eq!((placed["count"].as_u64(), placed["family"].as_str(), placed["type"].as_str()), (Some(2), Some("Tile"), Some("Standard")));
    assert_eq!(placed["ids"].as_array().unwrap().len(), 2);
    let at_450 = placed["ids"][1].as_u64().unwrap_or_default();
    match s.model.elements.get(at_450) {
        Some(Element::Component(c)) => assert_eq!((c.at.0, c.at.1, c.angle), (1500.0, 1000.0, 90.0)),
        other => panic!("not a component: {other:?}"),
    }
    run(&mut s, "undo", json!({}));
    assert_eq!(run(&mut s, "elements", json!({"category": "component"}))["count"], 0);

    // A family saved as .bimf is loaded by the call that places it.
    let dir = temp_dir("place");
    let path = dir.join("tile.bimf");
    run(&mut s, "family", json!({"name": "Tile", "save": path.to_string_lossy()}));
    run(&mut s, "family", json!({"name": "Tile", "delete": true}));
    assert!(s.model.families.get("Tile").is_none());
    let loaded = run(&mut s, "component_place", json!({"family": path.to_string_lossy(), "positions": [{"center": [0, 0]}]}));
    assert_eq!(loaded["family"], "Tile");
    assert!(s.model.families.contains_key("Tile"));
    assert!(s.model.elements.values().any(|e| matches!(e, Element::Component(c) if c.family == "Tile")));

    run(
        &mut s,
        "family",
        json!({
            "name": "DoorType", "category": "door",
            "parameters": [{"name": "Width", "value": 900}, {"name": "Height", "value": 2100}],
            "types": {"Standard": {}}
        }),
    );
    assert!(err(&mut s, "component_place", json!({"family": "DoorType", "positions": [{"center": [0, 0]}]})).contains("door"));
    assert!(
        err(&mut s, "component_place", json!({"family": "Tile", "positions": [{"center": [0, 0]}], "type": "Missing"})).contains("Missing")
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_library_lists_its_bimf_families_with_errors_skipped_and_previews() {
    let mut s = Session::new();
    tile_family(&mut s);
    let dir = temp_dir("library");
    run(&mut s, "family", json!({"name": "Tile", "save": dir.join("tile.bimf").to_string_lossy()}));
    std::fs::write(dir.join("broken.bimf"), "not JSON").unwrap();
    std::fs::write(dir.join("notes.txt"), "ignored").unwrap();

    let listed = run(&mut s, "component_library_list", json!({"folder": dir.to_string_lossy()}));
    assert_eq!(listed["count"], 1, "{listed}");
    let tile = &listed["components"][0];
    assert_eq!(tile["id"], "tile");
    assert_eq!(tile["name"], "Tile");
    assert_eq!(tile["category"], "generic");
    assert_eq!(tile["width_mm"], 200.0);
    assert_eq!(tile["height_mm"], 100.0);
    assert_eq!(tile["file"], "tile.bimf");
    assert_eq!(tile["preview"], Value::Null);
    assert_eq!(listed["skipped"].as_array().unwrap().len(), 1);
    assert_eq!(listed["skipped"][0]["file"], "broken.bimf");

    let previews = run(&mut s, "component_library_list", json!({"folder": dir.to_string_lossy(), "include_preview": true}));
    let preview = previews["components"][0]["preview"].as_str().unwrap_or_default();
    assert!(preview.starts_with("data:image/png;base64,iVBOR"), "a PNG data URI: {}", &preview[..preview.len().min(80)]);

    let error = err(&mut s, "component_library_list", json!({"folder": dir.join("missing").to_string_lossy()}));
    assert!(error.contains("component_library_list:"), "{error}");
    let _ = std::fs::remove_dir_all(dir);
}
