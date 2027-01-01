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

/// How low and how high the upright lines of element `of` reach in `view`, mm: a dimension's witness lines.
fn upright(s: &Session, view: Id, of: Id) -> (f64, f64) {
    use crate::render::{Part, Prim, section, section_fit};
    let d = section(&s.model, view, section_fit(&s.model, view, 1600, 1200));
    let mut out = (f64::MAX, f64::MIN);
    for (i, p) in d.prims.iter().enumerate() {
        if d.owners[i] != Some(of) || d.parts[i] == Part::Text {
            continue;
        }
        let Prim::Line { pts, .. } = p else { continue };
        let &[a, b] = pts.as_slice() else { continue };
        if (a.0 - b.0).abs() < 0.05 && (a.1 - b.1).abs() > 0.5 {
            for y in [a, b].map(|q| d.view.mm(q).1) {
                out = (out.0.min(y), out.1.max(y));
            }
        }
    }
    assert!(out.0 <= out.1, "dimension {of} has no upright witness line");
    out
}

/// Grids A and B, 3 m apart, and a section across them along x, cropped from 29 m to 32 m up.
fn high_section(s: &mut Session) -> (Id, Id, Id) {
    let a = id(&run(s, "grid", json!({"start": [500, -1000], "end": [500, 1000], "name": "A"})));
    let b = id(&run(s, "grid", json!({"start": [3500, -1000], "end": [3500, 1000], "name": "B"})));
    let view = id(&run(s, "section", json!({"start": [0, 0], "end": [4000, 0], "depth": 50, "name": "Cut"})));
    (a, b, view)
}

/// What a witness line runs past the dimension line, its gap and the picture's rounding, mm at most.
const SHORT: f64 = 200.0;

/// Issue 1415: the witness lines of two grids ran from elevation 0, through the sheet under a section high up.
#[test]
fn a_dimension_between_grids_starts_at_their_ends_in_the_view() {
    let mut s = Session::new();
    let (a, b, view) = high_section(&mut s);
    run(&mut s, "crop", json!({"view": view, "region": [[0, 29000], [4000, 32000]]}));
    let refs = json!([{"id": a}, {"id": b}]);
    let place = |s: &mut Session, view: Id, y: f64| {
        let r = run(s, "dimension", json!({"view": view, "refs": refs, "at": [2000, y], "kind": "linear", "orient": "horizontal"}));
        assert_eq!(values(&r), [3000.0]);
        let (lo, hi) = upright(s, view, id(&r));
        (lo, hi, id(&r))
    };
    // Across the grids, a tick's length each way.
    let (lo, hi, _) = place(&mut s, view, 32100.0);
    assert!(lo > 32100.0 - SHORT && hi < 32100.0 + SHORT, "{lo} to {hi}");
    // Over their tops, 600 past the crop, and under their feet: from there to the dimension line.
    let (lo, hi, over) = place(&mut s, view, 33500.0);
    assert!(lo > 32600.0 && lo < 32600.0 + SHORT && hi > 33500.0 && hi < 33500.0 + SHORT, "{lo} to {hi}");
    let (lo, hi, _) = place(&mut s, view, 27500.0);
    assert!(hi < 28400.0 && hi > 28400.0 - SHORT && lo < 27500.0 && lo > 27500.0 - SHORT, "{lo} to {hi}");
    // A gap of its own is from the grid's end, and one as long as the whole way leaves what crosses the dimension line.
    run(&mut s, "dimension", json!({"id": over, "gaps": [{"ref": 0, "gap": 500}, {"ref": 1, "gap": 500}]}));
    let (lo, _) = upright(&s, view, over);
    assert!((lo - 33100.0).abs() < 20.0, "{lo}");
    run(&mut s, "dimension", json!({"id": over, "gaps": [{"ref": 0, "gap": 33430}, {"ref": 1, "gap": 33430}]}));
    let (lo, _) = upright(&s, view, over);
    assert!(lo > 33500.0 - SHORT, "{lo}");
}

// A detail keeps its parent's horizontal coordinates and uses its own crop for grid heights.
#[test]
fn grid_references_in_a_section_detail_use_its_own_region() {
    let mut s = Session::new();
    let (a, b, view) = high_section(&mut s);
    run(&mut s, "crop", json!({"view": view, "region": [[0, 29000], [4000, 32000]]}));
    let detail = id(&run(&mut s, "detail_view", json!({"parent": view, "region": [[250, 30000], [3750, 31000]], "name": "Callout"})));
    for (grid, x) in [(a, 500.0), (b, 3500.0)] {
        let r = Reference::line(s.model.guid(grid), Face::Centre);
        let line = reference(&s.model, Some(s.model.guid(detail)), &r).unwrap_or_default();
        assert_eq!(line, (P2(x, 29400.0), P2(x, 31600.0)));
    }
}

#[test]
fn a_dimension_between_grids_starts_at_their_ends_in_a_view_not_cropped_and_on_a_scope_box() {
    let mut s = Session::new();
    let (a, b, view) = high_section(&mut s);
    run(&mut s, "wall", json!({"points": [[0, 20], [4000, 20]], "height": 4200}));
    let refs = json!([{"id": a}, {"id": b}]);
    let place = |s: &mut Session, y: f64| {
        let r = run(s, "dimension", json!({"view": view, "refs": refs, "at": [2000, y]}));
        upright(s, view, id(&r))
    };
    // The wall is the highest thing it shows: its grids end 600 over it.
    let (lo, hi) = place(&mut s, 6500.0);
    assert!(lo > 4800.0 && lo < 4800.0 + SHORT && hi < 6500.0 + SHORT, "{lo} to {hi}");
    let (lo, hi) = place(&mut s, 4500.0);
    assert!(lo > 4500.0 - SHORT && hi < 4500.0 + SHORT, "{lo} to {hi}");
    // On a scope box, they stand from its bottom to its top.
    let scope = run(&mut s, "scope_box", json!({"min": [-500, -900], "max": [4500, 900], "bottom": -200, "top": 5200}));
    run(&mut s, "modify", json!({"ids": [a, b], "scope_box": scope["id"]}));
    let (lo, hi) = place(&mut s, 6500.0);
    assert!(lo > 5200.0 && lo < 5200.0 + SHORT && hi < 6500.0 + SHORT, "{lo} to {hi}");
}

#[test]
fn a_baseline_string_under_a_high_section_steps_away_from_it() {
    let mut s = Session::new();
    let (a, b, view) = high_section(&mut s);
    let c = id(&run(&mut s, "grid", json!({"start": [2000, -1000], "end": [2000, 1000], "name": "C"})));
    run(&mut s, "crop", json!({"view": view, "region": [[0, 29000], [4000, 32000]]}));
    run(&mut s, "dimension_type", json!({"name": "Base", "string": "baseline"}));
    let r = run(&mut s, "dimension", json!({"view": view, "refs": [{"id": a}, {"id": c}, {"id": b}], "at": [2000, 28000], "type": "Base"}));
    let (lo, hi) = upright(&s, view, id(&r));
    assert!(lo < 28000.0 - SHORT && hi < 28400.0, "its second line is under its first: {lo} to {hi}");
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
