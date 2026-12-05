#![allow(clippy::unwrap_used)]

use bimcraft_core::engine::Session;
use serde_json::json;

fn run(s: &mut Session, cmd: &str, p: serde_json::Value) -> serde_json::Value {
    s.execute(cmd, &p).unwrap()
}

#[test]
fn wall_sweeps_and_reveals_cut_and_project_the_walls_solid() {
    let mut s = Session::new();
    let w = run(&mut s, "wall", json!({"points": [[0, 0], [4000, 0]], "type": "Exterior - 300mm"}))["ids"][0].as_u64().unwrap();
    let volume =
        |s: &Session| -> f64 { bimcraft_core::walls::prisms(&s.model, w, false).iter().map(bimcraft_core::walls::prism_volume).sum() };
    let plain = volume(&s);
    // A reveal 1000..3000 along, 500..900 up, 100 mm deep cut into the exterior face removes 2000*400*100.
    let r = run(
        &mut s,
        "wall_band",
        json!({"wall": w, "kind": "reveal", "face": "exterior", "from": 1000, "to": 3000, "bottom": 500, "top": 900, "depth": 100}),
    );
    assert_eq!(r["band"].as_u64(), Some(0));
    let cut = volume(&s);
    assert!((plain - cut - 2000.0 * 400.0 * 100.0).abs() < 1.0, "plain {plain}, cut {cut}");
    // A sweep on the interior face adds its prism: 1000 long, 400 up, 300 out.
    let r = run(
        &mut s,
        "wall_band",
        json!({"wall": w, "kind": "sweep", "face": "interior", "from": 1500, "to": 2500, "bottom": 1000, "top": 1400, "depth": 300}),
    );
    assert_eq!(r["band"].as_u64(), Some(1));
    let grown = volume(&s);
    assert!((grown - cut - 1000.0 * 400.0 * 300.0).abs() < 1.0, "cut {cut}, grown {grown}");
    // Removing the reveal leaves the sweep's.
    run(&mut s, "wall_band_remove", json!({"wall": w, "band": 0}));
    let back = volume(&s);
    assert!((back - (plain + 1000.0 * 400.0 * 300.0)).abs() < 1.0, "back {back}");
    // Refused: past the wall's end, deeper than the wall, overlapping the sweep, an unknown kind.
    assert!(
        s.execute(
            "wall_band",
            &json!({"wall": w, "kind": "reveal", "face": "exterior", "from": 3000, "to": 5000, "bottom": 0, "top": 100, "depth": 10})
        )
        .is_err()
    );
    assert!(
        s.execute(
            "wall_band",
            &json!({"wall": w, "kind": "reveal", "face": "exterior", "from": 0, "to": 1000, "bottom": 0, "top": 100, "depth": 400})
        )
        .is_err()
    );
    assert!(
        s.execute(
            "wall_band",
            &json!({"wall": w, "kind": "sweep", "face": "interior", "from": 1600, "to": 2000, "bottom": 1100, "top": 1300, "depth": 50})
        )
        .is_err()
    );
    assert!(
        s.execute(
            "wall_band",
            &json!({"wall": w, "kind": "niche", "face": "exterior", "from": 0, "to": 100, "bottom": 0, "top": 100, "depth": 10})
        )
        .is_err()
    );
    // A slanted wall takes no bands, as it takes no profile.
    let sw = run(&mut s, "wall", json!({"points": [[0, 5000], [4000, 5000]], "slant": 10}))["ids"][0].as_u64().unwrap();
    assert!(
        s.execute(
            "wall_band",
            &json!({"wall": sw, "kind": "reveal", "face": "exterior", "from": 0, "to": 1000, "bottom": 0, "top": 100, "depth": 10})
        )
        .is_err()
    );
}
