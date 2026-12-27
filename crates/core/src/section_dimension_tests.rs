//! Dimensions and snaps in sections and elevations (issue 682): what the view sees edge on, measured in its terms.

use serde_json::{Value, json};

use crate::drawing_plane::{self, reference};
use crate::engine::Session;
use crate::geom::P2;
use crate::ids::Id;
use crate::model::{Element, Face, Reference};
use crate::snap::{Kind, Reach, Snaps};

fn run(s: &mut Session, cmd: &str, p: Value) -> Value {
    match s.execute(cmd, &p) {
        Ok(v) => v,
        Err(e) => panic!("{cmd} {p}: {e}"),
    }
}

fn id(v: &Value) -> Id {
    v["id"].as_u64().unwrap_or_default()
}

fn values(v: &Value) -> Vec<f64> {
    v["values"].as_array().map(|a| a.iter().filter_map(Value::as_f64).collect()).unwrap_or_default()
}

/// A wall along y = 0 from x 0 to 8000 on Level 1, a window in it 3000 along with its sill at 900, and an elevation looking
/// at it from the south, along x.
fn facade() -> (Session, Id, Id, Id) {
    let mut s = Session::new();
    let wall = run(&mut s, "wall", json!({"points": [[0, 0], [8000, 0]]}))["ids"][0].as_u64().unwrap_or_default();
    let window = id(&run(&mut s, "window", json!({"wall": wall, "offset": 3000, "sill": 900})));
    let view = id(&run(&mut s, "elevation", json!({"start": [0, -3000], "end": [8000, -3000]})));
    (s, wall, window, view)
}

fn dim(s: &mut Session, view: Id, refs: Value, at: [f64; 2]) -> Vec<f64> {
    values(&run(s, "dimension", json!({"view": view, "refs": refs, "at": at})))
}

#[test]
fn an_elevation_measures_a_windows_width_height_and_sill_and_a_walls_top() {
    let (mut s, wall, window, view) = facade();
    let level = s.model.levels()[0].0;
    let (width, height) = s.model.elements.get(window).and_then(|e| s.model.opening_type(e)).map_or((0.0, 0.0), |t| (t.width, t.height));
    let jambs = dim(&mut s, view, json!([{"id": window, "face": "start"}, {"id": window, "face": "end"}]), [3000.0, 3500.0]);
    assert_eq!(jambs, vec![width], "its width, jamb to jamb");
    let tall = dim(&mut s, view, json!([{"id": window, "face": "bottom"}, {"id": window, "face": "top"}]), [5000.0, 1500.0]);
    assert_eq!(tall, vec![height], "its height, sill to head");
    let sill = dim(&mut s, view, json!([{"id": level}, {"id": window, "face": "bottom"}]), [6000.0, 500.0]);
    assert_eq!(sill, vec![900.0], "its sill over the level");
    let top = s.model.wall(wall).map(|w| s.model.top_z(w)).unwrap_or_default();
    let tall = dim(&mut s, view, json!([{"id": level}, {"id": wall, "face": "top"}]), [7000.0, 1000.0]);
    assert_eq!(tall, vec![top], "the wall's top over the level");
    // It follows what it measures: the window raised 100 mm.
    run(&mut s, "modify", json!({"id": window, "sill": 1000}));
    let d = s.model.elements.values().filter_map(|e| if let Element::Dimension(d) = e { Some(d) } else { None }).nth(2).cloned();
    assert_eq!(d.map(|d| s.model.dimension_values(&d)), Some(vec![1000.0]));
}

#[test]
fn a_section_measures_a_walls_thickness_and_a_floors() {
    let mut s = Session::new();
    let wall = run(&mut s, "wall", json!({"points": [[0, 0], [8000, 0]]}))["ids"][0].as_u64().unwrap_or_default();
    let floor = id(&run(&mut s, "floor", json!({"boundary": [[-1000, -3000], [9000, -3000], [9000, 3000], [-1000, 3000]]})));
    // Across the wall, north.
    let view = id(&run(&mut s, "section", json!({"start": [4000, -2000], "end": [4000, 2000]})));
    let thick = s.model.wall(wall).map(|w| s.model.thickness(w)).unwrap_or_default();
    let faces = dim(&mut s, view, json!([{"id": wall, "face": "left"}, {"id": wall, "face": "right"}]), [1000.0, 2500.0]);
    assert_eq!(faces, vec![thick]);
    let depth = match s.model.elements.get(floor) {
        Some(Element::Floor(f)) => s.model.floor_depth(f),
        _ => 0.0,
    };
    let slab = dim(&mut s, view, json!([{"id": floor, "face": "bottom"}, {"id": floor, "face": "top"}]), [500.0, -100.0]);
    assert_eq!(slab, vec![depth]);
}

#[test]
fn a_face_the_view_doesnt_see_edge_on_is_refused_with_what_to_measure_instead() {
    let mut s = Session::new();
    let wall = run(&mut s, "wall", json!({"points": [[0, 0], [3000, 3000]]}))["ids"][0].as_u64().unwrap_or_default();
    let view = id(&run(&mut s, "section", json!({"start": [0, -1000], "end": [5000, -1000]})));
    let e = s
        .execute("dimension", &json!({"view": view, "refs": [{"id": wall, "face": "left"}, {"id": wall, "face": "right"}], "at": [0, 0]}))
        .err()
        .unwrap_or_default();
    assert!(e.contains("square to the view line"), "{e}");
    // Its top and bottom it does see.
    let (base, top) = s.model.wall(wall).map(|w| (s.model.base_z(w), s.model.top_z(w))).unwrap_or_default();
    let tall = dim(&mut s, view, json!([{"id": wall, "face": "bottom"}, {"id": wall, "face": "top"}]), [0.0, 1000.0]);
    assert_eq!(tall, vec![top - base]);
}

#[test]
fn a_point_in_an_elevation_snaps_to_a_windows_corner_and_a_notes_anchor() {
    let (mut s, _, window, view) = facade();
    let g = s.model.guid(window);
    let line = |s: &Session, face| reference(&s.model, Some(s.model.guid(view)), &Reference::line(g, face)).unwrap_or_default();
    let corner = P2(line(&s, Face::Start).0.0, line(&s, Face::Bottom).0.1);
    let reach = Reach { point: 100.0, line: 50.0 };
    let o = Snaps::default();
    let found = drawing_plane::snap(&s.model, view, Some(window), corner + P2(30.0, 20.0), reach, &[], false, &o);
    assert_eq!((found.at, found.kind), (corner, Kind::Endpoint), "the window's sill at its jamb");
    // The level line, whatever is under the cursor.
    let found = drawing_plane::snap(&s.model, view, None, P2(500.0, 15.0), reach, &[], false, &o);
    assert_eq!(found.at.1, 0.0, "{found:?}");
    let note = id(&run(&mut s, "text", json!({"text": "BRICK", "at": [1000, 2000], "view": view})));
    let found = drawing_plane::snap(&s.model, view, None, P2(1010.0, 2010.0), reach, &[], false, &o);
    assert_eq!((found.at, found.source), (P2(1000.0, 2000.0), Some(note)), "the note's anchor");
}

#[test]
fn a_section_measures_to_a_walls_core_and_its_layers_and_offers_them_to_pick() {
    let mut s = Session::new();
    run(
        &mut s,
        "type",
        json!({"category": "wall", "name": "Siding on studs", "layers": [
            {"function": "finish", "thickness": 20},
            {"function": "substrate", "thickness": 12},
            {"function": "structure", "thickness": 140},
            {"function": "finish", "thickness": 13}
        ]}),
    );
    let wall =
        run(&mut s, "wall", json!({"points": [[0, 0], [8000, 0]], "type": "Siding on studs"}))["ids"][0].as_u64().unwrap_or_default();
    let view = id(&run(&mut s, "section", json!({"start": [4000, -2000], "end": [4000, 2000]})));
    // The studs, core face to core face, and the exterior face to the studs.
    let studs = dim(&mut s, view, json!([{"id": wall, "face": "core-left"}, {"id": wall, "face": "core-right"}]), [1000.0, 2500.0]);
    assert!((studs[0] - 140.0).abs() < 1e-6, "{studs:?}");
    let sheathing = s.model.types.wall.get("Siding on studs").map(|t| t.layers[1].guid).unwrap_or_default();
    let out = dim(&mut s, view, json!([{"id": wall, "face": "left"}, {"id": wall, "face": {"layer": sheathing}}]), [1000.0, 2000.0]);
    assert!((out[0] - 20.0).abs() < 1e-6, "{out:?}");
    // The view offers them to pick.
    let offered: Vec<Face> = drawing_plane::references(&s.model, s.model.guid(view), wall).into_iter().map(|(r, _)| r.face).collect();
    for f in [Face::CoreLeft, Face::CoreRight, Face::CoreCentre, Face::Layer(sheathing)] {
        assert!(offered.contains(&f), "{f:?} in {offered:?}");
    }
}
