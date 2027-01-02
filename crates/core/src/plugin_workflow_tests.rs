//! Host-only replays of the workflows a person runs by hand through `bimcraft-scripts`: script 09's room
//! dimensions and script 12's LuxCore materials dialog. No guest module is needed: the tests call the host
//! commands the plugin calls, so a merge that drops any part of their contract fails here.

use serde_json::{Value, json};

use crate::engine::Session;
use crate::model::{FORMAT, Material};
use crate::texture::{Kind, Texture};

fn run(s: &mut Session, c: &str, p: Value) -> Value {
    s.execute(c, &p).unwrap_or_else(|e| panic!("{c} {p}: {e}"))
}

/// A 4000 x 3000 box of 300 mm walls on their centre lines, and the room inside it.
fn boxed_house(s: &mut Session) -> u64 {
    run(s, "wall", json!({"points": [[0, 0], [4000, 0], [4000, 3000], [0, 3000]], "closed": true, "type": "Exterior - 300mm"}));
    run(s, "room", json!({"point": [2000, 1500], "name": "Living"}))["id"].as_u64().unwrap()
}

#[test]
fn a_script_09_room_dimensions_run_reads_the_finish_outline_and_marks_its_dimensions() {
    let mut s = Session::new();
    let room = boxed_house(&mut s);

    // 1. The script's first call: paged rooms at the finish measure, checking `outline` before planning.
    let paged = run(&mut s, "elements", json!({"category": "room", "room_area": "finish", "limit": 1, "offset": 0}));
    assert_eq!(paged["count"], json!(1));
    let r = &paged["elements"][0];
    assert_eq!(r["id"], json!(room));
    assert_eq!(r["enclosed"], json!(true), "script 09 refuses an unclosed room: {r}");
    assert_eq!(r["area_m2"], json!(9.99));
    let outline = r["outline"].as_array().expect("an enclosed room has an outline");
    assert_eq!(outline.len(), 4, "{outline:?}");
    assert_eq!(r["holes"], json!([]));
    let segments = r["segments"].as_array().expect("the outline's edges");
    assert_eq!(segments.len(), outline.len());
    for (i, seg) in segments.iter().enumerate() {
        let a = &outline[i];
        let b = &outline[(i + 1) % outline.len()];
        assert_eq!(seg["from"], *a);
        assert_eq!(seg["to"], *b);
        let dx = b[0].as_f64().unwrap() - a[0].as_f64().unwrap();
        let dy = b[1].as_f64().unwrap() - a[1].as_f64().unwrap();
        let want = (dx * dx + dy * dy).sqrt();
        assert!((seg["length"].as_f64().unwrap() - want).abs() < 0.02, "{seg} vs {want}");
    }

    // 2. The native plan of its two internal dimensions from the same finish outline.
    let plan = run(&mut s, "room_dimension_plan", json!({"room": room, "room_area": "finish"}));
    assert_eq!(plan["room_area"], json!("finish"));
    let placements = plan["placements"].as_array().unwrap();
    assert_eq!(placements.len(), 2);
    let mut made = Vec::new();
    for p in placements {
        assert_eq!(p["ok"], json!(true), "{p}");
        let d = run(&mut s, "dimension", json!({"refs": p["refs"], "at": p["at"], "marker": "bimcraft-scripts:09"}));
        assert_eq!(d["marker"], json!("bimcraft-scripts:09"));
        made.push(d["id"].as_u64().unwrap());
    }

    // 3. The script's own marker is how it finds the dimensions it placed.
    let listed = run(&mut s, "elements", json!({"category": "dimension"}));
    let marked: Vec<u64> = listed["elements"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|e| e["marker"] == json!("bimcraft-scripts:09"))
        .map(|e| e["id"].as_u64().unwrap())
        .collect();
    for id in &made {
        assert!(marked.contains(id), "dimension {id} carries the script's marker");
    }

    // 4. Save and reopen: the room boundary and the marked dimensions survive a round trip.
    let path = std::env::temp_dir().join(format!("bimcraft-plugin-workflow-{}-09.bimcraft", std::process::id()));
    run(&mut s, "save", json!({"path": path}));
    let mut reopened = Session::new();
    run(&mut reopened, "open", json!({"path": path}));
    assert_eq!(reopened.model.format, FORMAT);
    let room_again = run(&mut reopened, "elements", json!({"category": "room", "room_area": "finish", "limit": 1}));
    assert_eq!(room_again["elements"][0]["outline"], json!(outline));
    let dims_again = run(&mut reopened, "elements", json!({"category": "dimension"}));
    let marked_again: Vec<u64> = dims_again["elements"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|e| e["marker"] == json!("bimcraft-scripts:09"))
        .map(|e| e["id"].as_u64().unwrap())
        .collect();
    assert_eq!(marked_again.len(), 2, "{dims_again}");
    let _ = std::fs::remove_file(path);
}

#[test]
fn a_script_12_materials_flow_reads_materials_and_previews_a_swatch_without_luxcore() {
    let mut s = Session::new();
    let mat = Material {
        color: [0xb2, 0x5c, 0x46],
        transparency: 0,
        texture: Some(Texture { kind: Kind::Brick, size: [900.0, 600.0], angle: 0.0, offset: [0.0, 0.0], image: String::new() }),
        ..Material::default()
    };
    s.model_mut().materials.insert("Brick".into(), mat);
    let before = s.seen();
    let undo = s.undo_len();

    // The Materials button asks for availability, the material list and a swatch preview.
    let info = run(&mut s, "luxcore_render_info", json!({}));
    assert!(info.get("available").is_some(), "{info}");
    let list = run(&mut s, "luxcore_materials", json!({}));
    let rows = list["materials"].as_array().expect("the material list");
    let brick = rows.iter().find(|r| r["name"] == json!("Brick")).expect("Brick is listed");
    assert_eq!(brick["color"], json!("#b25c46"));
    assert_eq!(brick["texture"], json!("Brick"));

    let swatch = run(&mut s, "luxcore_material_preview", json!({"name": "Brick", "width": 64, "height": 64}));
    let image = swatch["image"].as_str().expect("a PNG data URI");
    assert!(image.starts_with("data:image/png;base64,"));
    assert_eq!(swatch["width"], json!(64));
    assert_eq!(swatch["height"], json!(64));

    // A dialog override changes the swatch, not the project.
    let overridden = run(&mut s, "luxcore_material_preview", json!({"name": "Brick", "color": "#00ff00", "use_texture": false}));
    assert_ne!(overridden["image"], swatch["image"]);
    assert_eq!(s.seen(), before, "materials and previews never change the model");
    assert_eq!(s.undo_len(), undo, "no Undo step");
}
