//! A 3D view's section box fills what it cuts (`view3d::CapSource`), and only that of it which the view draws: the parts of an
//! element whose subcategory the view hides are left out, as its shaded solids leave them out.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)] // A test: a fixture that fails is the test failing.

use bimcraft_core::engine::Session;
use bimcraft_core::graphics::{Detail, Look};
use bimcraft_core::model::Id;
use bimcraft_core::view3d::{CapSource, Caps};
use serde_json::json;

fn caps_of(s: &Session) -> Caps {
    CapSource::new(&s.model).caps(&s.model, &Look::of_3d(&s.model), (100.0, Detail::Fine))
}

/// The top of what the box fills of element `id`; none where it fills nothing of it.
fn filled_to(s: &Session, id: Id) -> Option<f64> {
    caps_of(s).tris.iter().filter(|t| t.owner == id).flat_map(|t| t.p).map(|p| p[2]).reduce(f64::max)
}

fn run(s: &mut Session, id: &str, p: serde_json::Value) -> serde_json::Value {
    s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"))
}

/// How many of the caps on the box's faces are of element `id`.
fn capped(s: &Session, id: Id) -> usize {
    caps_of(s).tris.iter().filter(|t| t.owner == id).count()
}

/// A flight along x from the origin, and a box whose north face runs up its middle.
fn cut_stair() -> (Session, Id) {
    let mut s = Session::new();
    let stair =
        run(&mut s, "stair", json!({"start": [0, 0], "angle": 0, "width": 1200, "type": "Monolithic 150mm"}))["id"].as_u64().unwrap();
    run(&mut s, "section_box", json!({"min": [-3000, -3000, -1000], "max": [9000, 0, 6000]}));
    (s, stair)
}

#[test]
fn a_stairs_headroom_is_capped_only_where_the_view_shows_it() {
    let (mut s, stair) = cut_stair();
    // The flight is cut up to its last tread, under the level it climbs to; the clear height over the treads, which a view hides
    // unless told, isn't.
    let next = s.model.levels()[1].1.elevation;
    let to = filled_to(&s, stair).expect("the box cuts the stair");
    assert!(to > next / 2.0 && to <= next, "the box fills up to {to} over a stair to {next}");
    // Turned on, the cut fills it as it fills the rest; its category hidden, nothing of the stair is filled.
    run(&mut s, "graphics", json!({"view": "{3D}", "show": ["stairheadroom"]}));
    let to = filled_to(&s, stair).expect("still cut");
    assert!(to > next + 1000.0, "shown, the headroom is capped: up to {to}");
    run(&mut s, "graphics", json!({"view": "{3D}", "hide": ["stairs"]}));
    assert_eq!(capped(&s, stair), 0);
}

#[test]
fn a_part_of_an_element_the_view_hides_is_not_capped() {
    // Every part of a stair the box cuts, hidden one after another: none is left to fill.
    let (mut s, stair) = cut_stair();
    let mut left = capped(&s, stair);
    assert!(left > 0);
    for part in ["stairrun", "stairriser", "stairlanding", "stairsupport", "stairfinish"] {
        run(&mut s, "graphics", json!({"view": "{3D}", "hide": [part]}));
        let now = capped(&s, stair);
        assert!(now <= left, "{part}");
        left = now;
    }
    assert_eq!(left, 0, "every part of the stair is hidden, and something of it is capped");
    // A curtain wall's panels and mullions, hidden each with its row.
    let mut s = Session::new();
    let curtain = json!({"columns": {"segments": [1000]}, "rows": {"segments": [1000]}});
    run(&mut s, "type", json!({"category": "wall", "name": "CW", "curtain": curtain}));
    let made = run(&mut s, "wall", json!({"points": [[0, 0], [6000, 0]], "height": 3000, "type": "CW"}));
    let wall = made["ids"][0].as_u64().unwrap();
    // Halfway up a row of panels, so the cut goes through the panes and the mullions between them.
    run(&mut s, "section_box", json!({"min": [-1000, -1000, -1000], "max": [7000, 1000, 1500]}));
    let both = capped(&s, wall);
    run(&mut s, "graphics", json!({"view": "{3D}", "hide": ["mullion"]}));
    let panes = capped(&s, wall);
    run(&mut s, "graphics", json!({"view": "{3D}", "show": ["mullion"], "hide": ["curtainpanel"]}));
    let mullions = capped(&s, wall);
    assert!(panes > 0 && mullions > 0 && panes + mullions == both, "{panes} of panes, {mullions} of mullions, {both} of both");
    run(&mut s, "graphics", json!({"view": "{3D}", "hide": ["mullion"]}));
    assert_eq!(capped(&s, wall), 0);
}

#[test]
fn a_demolished_layer_is_not_capped_where_the_view_shows_no_demolished_work() {
    let mut s = Session::new();
    let boundary = json!([[0, 0], [8000, 0], [8000, 6000], [0, 6000]]);
    let floor = run(&mut s, "floor", json!({"boundary": boundary, "level": "Level 1"}))["id"].as_u64().unwrap();
    let layers = json!([
        {"function": "finish", "material": "Ceramic tile", "thickness": 15, "demolished": true},
        {"function": "structure", "material": "Concrete", "thickness": 185}
    ]);
    run(&mut s, "floor_composition", json!({"id": floor, "phase": "Demolition", "layers": layers, "top_offset": 0}));
    run(&mut s, "section_box", json!({"min": [-1000, -1000, -1000], "max": [9000, 3000, 1000]}));
    let top = |s: &Session| filled_to(s, floor).expect("the box cuts the floor");
    run(&mut s, "graphics", json!({"view": "{3D}", "phase": "Demolition", "phase_filter": "Show Previous + Demolished"}));
    assert!(top(&s).abs() < 1e-6, "the layer coming down is shown, and cut: {}", top(&s));
    run(&mut s, "graphics", json!({"view": "{3D}", "phase_filter": "Show Previous + New"}));
    assert!((top(&s) + 15.0).abs() < 1e-6, "the layer isn't shown, and the cut still fills it: {}", top(&s));
}
