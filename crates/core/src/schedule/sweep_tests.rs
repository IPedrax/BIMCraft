use std::f64::consts::FRAC_PI_2;

use serde_json::{Value, json};

use crate::engine::Session;
use crate::walls;

fn run(s: &mut Session, command: &str, params: Value) -> Value {
    s.execute(command, &params).unwrap_or_else(|e| panic!("{command} {params}: {e}"))
}

#[test]
fn wall_sweep_schedule_measures_the_placed_profile_centroid_along_each_arc() {
    let mut s = Session::new();
    run(
        &mut s,
        "family",
        json!({"name": "Band", "category": "profile", "types": {"Small": {}},
               "profile": [{"start": [0, 0], "end": [100, 0]}, {"start": [100, 0], "end": [100, 200]},
                           {"start": [100, 200], "end": [0, 200]}, {"start": [0, 200], "end": [0, 0]},
                           {"start": [50, 50], "end": [50, 150]}, {"start": [50, 150], "end": [90, 150]},
                           {"start": [90, 150], "end": [90, 50]}, {"start": [90, 50], "end": [50, 50]}]}),
    );
    run(&mut s, "type", json!({"category": "door", "name": "Opening", "width": 800, "height": 2100}));
    let wall = run(&mut s, "wall", json!({"points": [[0, 0], [4000, 4000]], "arc": 90, "height": 3000}))["ids"][0].as_u64().unwrap();
    run(&mut s, "door", json!({"wall": wall, "offset": 3000, "type": "Opening"}));
    run(
        &mut s,
        "wall_sweep",
        json!({"walls": [wall], "profile": "Band", "type": "Small", "height": 1000, "offset": 30, "start_offset": 120, "end_offset": 180}),
    );
    run(
        &mut s,
        "wall_sweep",
        json!({"walls": [wall], "profile": "Band", "type": "Small", "height": 2500, "offset": 100, "face": "interior", "flip": true}),
    );
    run(&mut s, "wall_sweep", json!({"walls": [wall], "profile": "Band", "type": "Small", "vertical": true, "along": 3000}));
    let w = s.model.wall(wall).unwrap();
    let (exterior, interior) = walls::faces(&s.model, w);
    let sweep_ids = [w.sweeps[0].id, w.sweeps[1].id, w.sweeps[2].id];
    // The asymmetric hole leaves 16,000 mm² of section and shifts the centroid from x=50 to x=45 mm.
    let radius = 4000.0;
    let length0 = (radius - exterior - 30.0 - 45.0) * (FRAC_PI_2 - 300.0 / (radius - exterior) - 800.0 / radius);
    let length1 = (radius - interior + 100.0 - 45.0) * FRAC_PI_2;
    let length2 = 900.0;
    let t = run(
        &mut s,
        "schedule",
        json!({"category": "wall sweeps", "fields": ["Id", "Wall", "Profile", "Type", {"name": "Length", "total": true}, "Volume"]}),
    );
    assert_eq!(t["elements"], json!([[wall], [wall], [wall]]));
    let rows = t["rows"].as_array().unwrap();
    assert_eq!(rows.len(), 3);
    for (id, length) in sweep_ids.into_iter().zip([length0, length1, length2]) {
        let row = rows.iter().find(|row| row[0] == json!(id as f64)).unwrap();
        assert_eq!(&row.as_array().unwrap()[1..4], &[json!(wall as f64), json!("Band"), json!("Small")]);
        assert!((row[4].as_f64().unwrap() - length).abs() < 1e-5, "{row}, expected length {length}");
        assert!((row[5].as_f64().unwrap() - length * 16_000.0 / 1e9).abs() < 1e-6, "{row}");
    }
    assert!((t["totals"][4].as_f64().unwrap() - length0 - length1 - length2).abs() < 1e-5);
}
