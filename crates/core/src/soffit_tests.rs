//! Roof soffits (Revit's Roof: Soffit): a sketched element of its own under a roof's eaves. It is made from a sketch, from
//! loops of picked roof edges and wall faces (Pick Roof Edges, Pick Walls), or from a boundary; its picked lines are locked to
//! the roof and the walls and follow them; it has a layered type, a level and a height offset, and slopes by a slope arrow or
//! a slope-defining line; it draws in plan, in ceiling plans and in 3D, goes to IFC, saves and reads again, and is refused
//! where it can't be.

use serde_json::{Value, json};

use crate::engine::Session;
use crate::geom::{self, P2};
use crate::ids::Id;
use crate::model::{Element, Model};
use crate::soffit::Soffit;

fn run(s: &mut Session, id: &str, p: Value) -> Value {
    s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"))
}

fn err(s: &mut Session, id: &str, p: Value) -> String {
    let before = s.model.clone();
    match s.execute(id, &p) {
        Ok(r) => panic!("{id} {p} should have been refused, and did {r}"),
        Err(e) => {
            assert_eq!(*s.model, *before, "a refused {id} changes nothing");
            e
        }
    }
}

fn soffit(m: &Model, id: Id) -> &Soffit {
    let Some(Element::Soffit(so)) = m.elements.get(id) else { panic!("no soffit {id}") };
    so
}

fn id_of(v: &Value) -> Id {
    v["id"].as_u64().unwrap_or_else(|| panic!("no id in {v}")) as Id
}

/// A 4 m square of walls drawn clockwise, so their exterior faces are outside (west, north, east, south), under a flat-topped hip roof whose footprint stands
/// 600 out past the walls' centre lines all round (its edges south 0, east 1, north 2, west 3).
fn house() -> (Session, Vec<Id>, Id) {
    let mut s = Session::new();
    let r = run(&mut s, "wall", json!({"points": [[0, 0], [0, 4000], [4000, 4000], [4000, 0], [0, 0]]}));
    let walls: Vec<Id> = r["ids"].as_array().unwrap().iter().map(|v| v.as_u64().unwrap() as Id).collect();
    assert_eq!(walls.len(), 4);
    let roof = id_of(&run(
        &mut s,
        "roof",
        json!({"boundary": [[-600, -600], [4600, -600], [4600, 4600], [-600, 4600]], "slope": 30, "overhang": 0}),
    ));
    (s, walls, roof)
}

/// The square ring the walls' `face` lines make, as Pick Walls on all four would.
fn wall_loop(walls: &[Id], face: &str) -> Value {
    Value::Array(walls.iter().map(|w| json!({"wall": w, "face": face})).collect())
}

fn roof_loop(roof: Id) -> Value {
    Value::Array((0..4).map(|e| json!({"roof": roof, "edge": e})).collect())
}

/// The side of a square ring, mm.
fn side(ring: &[P2]) -> f64 {
    let xs = ring.iter().map(|p| p.0);
    xs.clone().fold(f64::NEG_INFINITY, f64::max) - xs.fold(f64::INFINITY, f64::min)
}

#[test]
fn a_soffit_is_picked_on_the_roofs_edges_and_the_walls_faces_and_locked_to_them() {
    let (mut s, walls, roof) = house();
    let r = run(&mut s, "soffit", json!({"loops": [roof_loop(roof), wall_loop(&walls, "exterior-finish")], "offset": 2800}));
    let id = id_of(&r);
    assert_eq!(r["locks"], 8, "each picked line is locked to what it was picked on: {r}");
    let so = soffit(&s.model, id);
    assert_eq!(so.type_name, crate::soffit::DEFAULT_TYPE);
    assert_eq!(so.offset, 2800.0);
    assert_eq!(so.sketch.len(), 8);
    // Its outline is the roof's footprint; its one opening is the walls' outer faces, the house it wraps.
    assert!((side(&so.boundary) - 5200.0).abs() < 0.01, "{:?}", so.boundary);
    assert_eq!(so.openings.len(), 1);
    let hole = side(&so.openings[0]);
    assert!(hole > 4000.0 && hole < 4600.0, "the walls' outer faces are outside their centre lines: {hole}");
    let area = r["area_m2"].as_f64().unwrap();
    assert!((area - (5.2 * 5.2 - hole * hole / 1e6)).abs() < 0.01, "{area}");
    // The lines picked on the walls are locked to their faces; those on the roof to its edges.
    let on_walls = so.locks.iter().filter(|k| k.face.as_deref() == Some("exterior-finish")).count();
    let on_roof = so.locks.iter().filter(|k| k.edge.is_some()).count();
    assert_eq!((on_walls, on_roof), (4, 4));
    // Picking the walls' interior faces makes a smaller hole.
    let inner = id_of(&run(&mut s, "soffit", json!({"loops": [roof_loop(roof), wall_loop(&walls, "interior-finish")], "offset": 2500})));
    assert!(side(&soffit(&s.model, inner).openings[0]) < 4000.0);
}

#[test]
fn a_sketched_soffit_locks_only_the_lines_picked_on_a_roof_or_a_wall_as_revit_does() {
    let (mut s, _, roof) = house();
    // Drawn lines: one along the roof's south edge and three that lie on nothing.
    let sketch = json!([
        {"start": [-300, -600], "end": [4300, -600]},
        {"start": [4300, -600], "end": [4300, -300]},
        {"start": [4300, -300], "end": [-300, -300]},
        {"start": [-300, -300], "end": [-300, -600]}
    ]);
    // Drawn, not picked: nothing is locked, even the line along the roof's edge.
    let drawn = id_of(&run(&mut s, "soffit", json!({"sketch": sketch, "offset": 2800})));
    assert!(soffit(&s.model, drawn).locks.is_empty());
    assert!((geom::area(&soffit(&s.model, drawn).boundary) - 4600.0 * 300.0).abs() < 1.0);
    // Picked (Pick Roof Edges' line, say): it is locked; a picked line on nothing isn't.
    let r = run(&mut s, "soffit", json!({"sketch": sketch, "offset": 2800, "picked": [0, 1]}));
    let so = soffit(&s.model, id_of(&r));
    assert_eq!(so.locks.len(), 1, "{:?}", so.locks);
    assert_eq!((so.locks[0].line, so.locks[0].edge, so.locks[0].host), (0, Some(0), s.model.guid(roof)));
    // What each line lies along, which a selected line shows dashed: the roof's whole edge; a line on nothing, nothing.
    let [a, b] = crate::soffit::reference_of(&s.model, &so.sketch[0], None).unwrap();
    let ends = [P2(-600.0, -600.0), P2(4600.0, -600.0)];
    assert!((a.dist(ends[0]) < 0.01 && b.dist(ends[1]) < 0.01) || (a.dist(ends[1]) < 0.01 && b.dist(ends[0]) < 0.01), "{a:?} {b:?}");
    assert_eq!(crate::soffit::reference_of(&s.model, &so.sketch[2], None), None);
    // Unlocked, as Revit's padlock opens: its locks are `modify`'s to change.
    let id = id_of(&r);
    run(&mut s, "modify", json!({"id": id, "locks": []}));
    assert!(soffit(&s.model, id).locks.is_empty());
    let e = err(&mut s, "soffit", json!({"sketch": sketch, "picked": [4]}));
    assert!(e.contains("line 4"), "{e}");
    // Edit Boundary: a drawn line's padlock clicked shut locks it (`picked`), and a locked one clicked open frees it
    // (`unlocked`), as Revit's sketch padlocks do.
    let kept = &soffit(&s.model, id).sketch;
    let lines: Vec<serde_json::Value> = kept.iter().map(|l| json!({"id": l.id, "start": l.curve.start(), "end": l.curve.end()})).collect();
    run(&mut s, "edit_boundary", json!({"id": id, "sketch": lines, "picked": [0]}));
    assert_eq!(soffit(&s.model, id).locks.len(), 1, "locked from the sketch");
    run(&mut s, "edit_boundary", json!({"id": id, "sketch": lines, "unlocked": [0]}));
    assert!(soffit(&s.model, id).locks.is_empty(), "unlocked from the sketch");
    let e = err(&mut s, "edit_boundary", json!({"id": id, "sketch": lines, "unlocked": [9]}));
    assert!(e.contains("line 9"), "{e}");
}

#[test]
fn a_roof_given_another_edge_keeps_its_soffits_locks_on_the_edges_they_were_on() {
    let (mut s, walls, roof) = house();
    let id = id_of(&run(&mut s, "soffit", json!({"loops": [roof_loop(roof), wall_loop(&walls, "exterior-finish")], "offset": 2800})));
    let before = soffit(&s.model, id).boundary.clone();
    // A point added in the roof's south edge: its edges after it are numbered one on.
    run(&mut s, "modify", json!({"id": roof, "boundary": [[-600, -600], [2000, -600], [4600, -600], [4600, 4600], [-600, 4600]]}));
    let so = soffit(&s.model, id);
    for k in &so.locks {
        let Some(e) = k.edge else { continue };
        let Some(Element::Roof(r)) = s.model.elements.get(roof) else { panic!("no roof") };
        let (a, b) = r.edges().nth(e).unwrap();
        let l = &so.sketch[k.line];
        let off = |p: P2| ((b - a).cross(p - a) / a.dist(b)).abs();
        assert!(off(l.curve.start()) < 1.0 && off(l.curve.end()) < 1.0, "lock {k:?} names an edge its line isn't on");
    }
    assert_eq!(so.boundary, before, "the outline stays where it was");
    assert_eq!(so.locks.len(), 8, "each roof lock went with its edge to its new number: {:?}", so.locks);
}

#[test]
fn a_soffits_locked_lines_follow_the_wall_and_the_roof_they_were_picked_on() {
    let (mut s, walls, roof) = house();
    let id = id_of(&run(&mut s, "soffit", json!({"loops": [roof_loop(roof), wall_loop(&walls, "exterior-finish")], "offset": 2800})));
    let before = side(&soffit(&s.model, id).openings[0]);
    let hole_south = |m: &Model| soffit(m, id).openings[0].iter().map(|p| p.1).fold(f64::INFINITY, f64::min);
    let south = hole_south(&s.model);
    // The south wall moved 200 north: the hole's south side goes with its face, and the east and west sides shorten to meet it.
    run(&mut s, "move", json!({"ids": [walls[3]], "by": [0, 200]}));
    assert!((hole_south(&s.model) - (south + 200.0)).abs() < 0.01, "{:?}", soffit(&s.model, id).openings);
    assert_eq!(soffit(&s.model, id).locks.len(), 8, "still locked");
    // The roof moved 300 east: the outline follows its edges.
    run(&mut s, "move", json!({"ids": [roof], "by": [300, 0]}));
    let so = soffit(&s.model, id);
    let east = so.boundary.iter().map(|p| p.0).fold(f64::NEG_INFINITY, f64::max);
    assert!((east - 4900.0).abs() < 0.01, "{:?}", so.boundary);
    // Undone, it stands as it was.
    run(&mut s, "undo", json!({}));
    run(&mut s, "undo", json!({}));
    assert!((side(&soffit(&s.model, id).openings[0]) - before).abs() < 0.01);
}

#[test]
fn a_soffit_moved_on_its_own_is_no_longer_locked_where_it_left_its_hosts() {
    let (mut s, walls, roof) = house();
    let id = id_of(&run(&mut s, "soffit", json!({"loops": [roof_loop(roof), wall_loop(&walls, "exterior-finish")], "offset": 2800})));
    run(&mut s, "move", json!({"ids": [id], "by": [50, 0]}));
    let so = soffit(&s.model, id);
    // Moved east, only its lines running east-west still lie on their roof edge or wall face.
    assert_eq!(so.locks.len(), 4, "{:?}", so.locks);
    let east = so.boundary.iter().map(|p| p.0).fold(f64::NEG_INFINITY, f64::max);
    assert!((east - 4650.0).abs() < 0.01, "it stays where it was moved, not snapped back: {east}");
}

#[test]
fn a_soffit_slopes_by_its_arrow_or_by_a_slope_defining_line() {
    let (mut s, _, _) = house();
    let strip = json!([[-600, -600], [4600, -600], [4600, 0], [-600, 0]]);
    // An arrow from the eave toward the wall: the soffit rises 10° from its tail.
    let id = id_of(&run(&mut s, "soffit", json!({"boundary": strip, "offset": 2600, "slope": 10, "arrow": [[0, -600], [0, 0]]})));
    // Height Offset From Level is its underside's, as Revit's: the top is its 19 mm, plumb across the slope, over that.
    let plumb = 19.0 / 10f64.to_radians().cos();
    let top = s.model.soffit_top(soffit(&s.model, id));
    let at = |y: f64| top.at(P2(0.0, y));
    assert!((at(-600.0) - (2600.0 + plumb)).abs() < 0.01, "{}", at(-600.0));
    assert!((at(0.0) - (2600.0 + plumb + 600.0 * 10f64.to_radians().tan())).abs() < 0.01, "{}", at(0.0));
    let bottom = s.model.soffit_slabs(soffit(&s.model, id)).first().map(|(ring, _)| ring.clone()).unwrap();
    let under = bottom.iter().find(|p| (p[1] + 600.0).abs() < 0.01).map(|p| p[2]).unwrap();
    assert!((under - 2600.0).abs() < 0.01, "the underside at the eave: {under}");
    // A sketch line said to define the slope: the arrow starts at its middle and runs square across it into the outline.
    let sketch = json!([
        {"start": [-600, -600], "end": [4600, -600], "defines_slope": true, "slope": 10},
        {"start": [4600, -600], "end": [4600, 0]},
        {"start": [4600, 0], "end": [-600, 0]},
        {"start": [-600, 0], "end": [-600, -600]}
    ]);
    let id2 = id_of(&run(&mut s, "soffit", json!({"sketch": sketch, "offset": 2600})));
    let so = soffit(&s.model, id2);
    assert_eq!(so.slope, 10.0);
    let [tail, head] = so.arrow.unwrap();
    assert!(tail.dist(P2(2000.0, -600.0)) < 0.01 && head.1 > tail.1, "{tail:?} {head:?}");
    assert!(so.sketch.iter().all(|l| l.defines_slope.is_none() && l.slope.is_none()), "the sketch keeps no slope of its own");
    // Its slab is plumb-thick across the slope: thicker in plan by 1 / cos.
    let rise = s.model.soffit_slabs(so).first().map(|(_, r)| *r).unwrap();
    assert!((rise - 19.0 / 10f64.to_radians().cos()).abs() < 0.01, "{rise}");
    // A slope with nothing to say which way it rises is refused.
    let e = err(&mut s, "soffit", json!({"boundary": strip, "slope": 10}));
    assert!(e.contains("arrow"), "{e}");
}

#[test]
fn a_soffit_has_a_layered_type_of_its_own() {
    let (mut s, _, _) = house();
    run(&mut s, "type", json!({"category": "soffit", "name": "Vented Vinyl", "thickness": 12}));
    let strip = json!([[-600, -600], [4600, -600], [4600, 0], [-600, 0]]);
    let id = id_of(&run(&mut s, "soffit", json!({"boundary": strip, "type": "Vented Vinyl", "offset": 2800})));
    assert_eq!(s.model.soffit_thickness(soffit(&s.model, id)), 12.0);
    // The Type Selector: `modify` changes its type, and a type it doesn't have is refused.
    run(&mut s, "modify", json!({"id": id, "type": crate::soffit::DEFAULT_TYPE}));
    assert_eq!(s.model.soffit_thickness(soffit(&s.model, id)), 19.0);
    let e = err(&mut s, "modify", json!({"id": id, "type": "No Such Soffit"}));
    assert!(e.contains("No Such Soffit"), "{e}");
    // A floor's type isn't a soffit's.
    let e = err(&mut s, "soffit", json!({"boundary": strip, "type": "Generic - 300mm"}));
    assert!(e.contains("Generic - 300mm"), "{e}");
    // Properties: its Perimeter and Volume, as Revit lists them.
    let listed = run(&mut s, "elements", json!({"category": "soffit"}));
    let e = listed["elements"].as_array().and_then(|a| a.iter().find(|e| e["id"].as_u64() == Some(id as u64))).unwrap();
    assert_eq!(e["perimeter_m"].as_f64(), Some(11.6), "{e}");
    assert_eq!(e["volume_m3"].as_f64(), Some(0.059), "5.2 m by 0.6 m by 19 mm: {e}");
}

#[test]
fn a_soffit_draws_in_the_ceiling_plan_and_in_3d_and_goes_to_ifc() {
    let (mut s, walls, roof) = house();
    let id = id_of(&run(&mut s, "soffit", json!({"loops": [roof_loop(roof), wall_loop(&walls, "exterior-finish")], "offset": 2800})));
    // Over Level 1's cut plane: seen in its ceiling plan, its outline and its hole, and not in its floor plan.
    let view = crate::render::View { scale: 0.05, cx: 2000.0, cy: 2000.0, width: 1000, height: 1000, angle: 0.0 };
    let mine = |d: &crate::render::Drawing| d.owners.iter().filter(|o| **o == Some(id)).count();
    assert_eq!(mine(&crate::render::draw_ceiling(&s.model, 100000, view)), 2);
    assert_eq!(mine(&crate::render::draw(&s.model, 100000, view)), 0);
    // Lowered under the cut, the floor plan sees it.
    run(&mut s, "modify", json!({"id": id, "offset": 900}));
    assert_eq!(mine(&crate::render::draw(&s.model, 100000, view)), 2);
    // In 3D, a slab.
    assert!(crate::view3d::shaded(&s.model).iter().any(|x| x.owner() == id));
    // IFC: a covering, of a closed solid.
    let ifc = crate::ifc::export(&s.model);
    let line = ifc.lines().find(|l| l.contains("=IFCCOVERING(") && l.contains("'Soffit'")).unwrap_or_else(|| panic!("no soffit"));
    assert!(line.contains(".USERDEFINED."), "{line}");
    assert!(ifc.contains("Qto_CoveringBaseQuantities"));
}

#[test]
fn a_soffit_saves_and_reads_again_with_its_type_and_locks() {
    let (mut s, walls, roof) = house();
    let id = id_of(&run(&mut s, "soffit", json!({"loops": [roof_loop(roof), wall_loop(&walls, "exterior-finish")], "offset": 2800})));
    let text = serde_json::to_string(&*s.model).unwrap();
    let (m, left_out) = Model::read(&text).unwrap();
    assert!(left_out.is_empty(), "{left_out:?}");
    assert_eq!(soffit(&m, id), soffit(&s.model, id));
    assert!(m.types.soffit.contains_key(crate::soffit::DEFAULT_TYPE));
    // Its lines are parts with ids and GUIDs of their own.
    assert!(soffit(&m, id).sketch.iter().all(|l| !l.guid.is_nil()));
}

#[test]
fn a_soffits_host_deleted_leaves_its_lines_where_they_are_and_unlocked() {
    let (mut s, walls, roof) = house();
    let id = id_of(&run(&mut s, "soffit", json!({"loops": [roof_loop(roof), wall_loop(&walls, "exterior-finish")], "offset": 2800})));
    let hole = soffit(&s.model, id).openings[0].clone();
    run(&mut s, "delete", json!({"ids": [walls[0]]}));
    let so = soffit(&s.model, id);
    assert_eq!(so.locks.len(), 7, "the deleted wall's lock goes");
    assert_eq!(so.openings[0], hole, "its line stays where it was");
}

#[test]
fn a_soffit_refuses_what_cant_be() {
    let (mut s, walls, roof) = house();
    let e = err(&mut s, "soffit", json!({}));
    assert!(e.contains("sketch"), "{e}");
    let e = err(&mut s, "soffit", json!({"loops": [[{"roof": roof, "edge": 0}, {"roof": roof, "edge": 2}, {"roof": roof, "edge": 1}]]}));
    assert!(e.contains("never meet"), "parallel picks side by side: {e}");
    let e = err(&mut s, "soffit", json!({"loops": [[{"roof": roof, "edge": 0}, {"roof": roof, "edge": 1}]]}));
    assert!(e.contains("3 to"), "{e}");
    let e = err(&mut s, "soffit", json!({"loops": [[{"roof": roof, "edge": 9}, {"roof": roof, "edge": 1}, {"roof": roof, "edge": 2}]]}));
    assert!(e.contains("edges 0 to 3"), "{e}");
    let e =
        err(&mut s, "soffit", json!({"loops": [[{"roof": walls[0], "edge": 0}, {"roof": roof, "edge": 1}, {"roof": roof, "edge": 2}]]}));
    assert!(e.contains("isn't a roof"), "{e}");
    let e = err(
        &mut s,
        "soffit",
        json!({"loops": [[{"wall": walls[0], "face": "centre"}, {"roof": roof, "edge": 1}, {"roof": roof, "edge": 2}]]}),
    );
    assert!(e.contains("exterior-finish"), "{e}");
    let strip = json!([[-600, -600], [4600, -600], [4600, 0], [-600, 0]]);
    let e = err(&mut s, "soffit", json!({"boundary": strip, "slope": 76, "arrow": [[0, -600], [0, 0]]}));
    assert!(e.contains("slope"), "{e}");
    let e = err(&mut s, "soffit", json!({"boundary": strip, "offset": 1e300}));
    assert!(!e.is_empty());
    let e = err(&mut s, "soffit", json!({"boundary": strip, "sketch": []}));
    assert!(e.contains("not both") || e.contains("sketch"), "{e}");
    let e = err(&mut s, "soffit", json!({"boundary": strip, "colour": 1}));
    assert!(e.contains("colour"), "{e}");
}

/// Hostile soffits for the sweep in `tests.rs`: every one must be refused or kept without breaking the model.
pub(crate) fn sweep_payloads(base: &mut Session) -> Vec<(&'static str, Value)> {
    let r = run(base, "roof", json!({"boundary": [[50000, -50000], [54000, -50000], [54000, -46000], [50000, -46000]], "slope": 35}));
    let roof = r["id"].clone();
    let w = run(base, "wall", json!({"points": [[50500, -49500], [53500, -49500]]}));
    let wall = w["ids"][0].clone();
    vec![
        ("soffit", json!({"loops": [[{"roof": roof, "edge": 0}, {"roof": roof, "edge": 1}, {"wall": wall}, {"roof": roof, "edge": 3}]]})),
        ("soffit", json!({"loops": [[{"roof": roof, "edge": 1e300}, {"roof": roof, "edge": -1}, {"wall": wall, "face": 5}]]})),
        ("soffit", json!({"loops": [[[[0, 0], [1e300, 0]], [[0, 0], [0, f64::NAN]], [[1, 1], [1, 1]]]]})),
        ("soffit", json!({"loops": [[{"roof": roof, "edge": 0}, {"roof": roof, "edge": 0}, {"roof": roof, "edge": 0}]]})),
        ("soffit", json!({"loops": [[[[0, 0], [1, 0]], [[0, 0], [0, 1]], [[1e9, 1e9], [1e9 + 1e-9, 1e9]]]]})),
        ("soffit", json!({"loops": "all"})),
        ("soffit", json!({"loops": [[]]})),
        ("soffit", json!({"boundary": [[0, 0], [1, 0], [1, 1]], "slope": 1e300, "arrow": [[0, 0], [0, 0]]})),
        ("soffit", json!({"boundary": [[0, 0], [1000, 0], [1000, 1000]], "slope": -30, "arrow": [[0, 0], [0, 1]]})),
        ("soffit", json!({"boundary": [[0, 0], [1000, 0], [1000, 1000]], "offset": f64::INFINITY, "type": 7})),
        ("soffit", json!({"boundary": [[0, 0], [1000, 0], [1000, 1000]], "level": "Nowhere", "arrow": "up"})),
        (
            "soffit",
            json!({"sketch": [{"start": [0, 0], "end": [1000, 0], "defines_slope": true}, {"start": [1000, 0], "end": [0, 1000]},
                              {"start": [0, 1000], "end": [0, 0]}]}),
        ),
        (
            "soffit",
            json!({"sketch": [{"start": [0, 0], "end": [1000, 0], "defines_slope": true, "slope": 20},
                              {"start": [1000, 0], "end": [0, 1000], "defines_slope": true, "slope": 20}, {"start": [0, 1000], "end": [0, 0]}]}),
        ),
        ("soffit", json!({"sketch": [{"start": [0, 0], "end": [1000, 0]}], "loops": [[]]})),
        (
            "soffit",
            json!({"sketch": [{"start": [0, 0], "end": [1000, 0]}, {"start": [1000, 0], "end": [0, 1000]}, {"start": [0, 1000], "end": [0, 0]}],
                   "picked": [{"line": 0, "roof": roof, "edge": 1e300}, {"line": 1, "wall": wall, "face": "centre"}, {"line": 9, "roof": roof}]}),
        ),
        (
            "soffit",
            json!({"sketch": [{"start": [0, 0], "end": [1000, 0]}, {"start": [1000, 0], "end": [0, 1000]}, {"start": [0, 1000], "end": [0, 0]}],
                   "picked": [{"line": 0, "roof": wall, "edge": 0}, {"line": 0, "wall": roof, "edge": 2}, "all", -1]}),
        ),
    ]
}

#[test]
fn pick_roof_edges_finds_the_roof_edge_nearest_the_pointer() {
    let (s, _, roof) = house();
    let near = crate::soffit::roof_edge_near(&s.model, P2(2000.0, -580.0), 50.0);
    assert_eq!(near.map(|(id, k, _)| (id, k)), Some((roof, 0)));
    assert_eq!(crate::soffit::roof_edge_near(&s.model, P2(2000.0, 2000.0), 50.0), None, "nothing within reach");
    assert_eq!(crate::soffit::roof_edge_near(&s.model, P2(f64::NAN, 0.0), 50.0), None);
}

/// Two houses in a row, their roofs' south eaves on one line: a soffit picked on the second's eave is locked to the second,
/// not to the first, whose edge only lines up with it (advisor review 9, S1).
#[test]
fn a_pick_is_locked_to_the_roof_picked_not_to_another_whose_edge_lines_up() {
    let mut s = Session::new();
    let a = id_of(&run(&mut s, "roof", json!({"boundary": [[0, 0], [4000, 0], [4000, 4000], [0, 4000]], "slope": 30})));
    let b = id_of(&run(&mut s, "roof", json!({"boundary": [[6000, 0], [10000, 0], [10000, 4000], [6000, 4000]], "slope": 30})));
    let lines = json!([[[10000, 0], [10000, 600]], [[10000, 600], [6000, 600]], [[6000, 600], [6000, 0]]]);
    let mut picks = vec![json!({"roof": b, "edge": 0})];
    picks.extend(lines.as_array().unwrap().iter().cloned());
    let so = id_of(&run(&mut s, "soffit", json!({"loops": [picks]})));
    assert_eq!(soffit(&s.model, so).locks.iter().map(|k| k.host).collect::<Vec<_>>(), vec![s.model.guid(b)]);
    let before = soffit(&s.model, so).boundary.clone();
    run(&mut s, "move", json!({"ids": [a], "by": [0, -1000]}));
    assert_eq!(soffit(&s.model, so).boundary, before, "the other house's roof moved: the soffit stays");
    run(&mut s, "move", json!({"ids": [b], "by": [0, -1000]}));
    assert!(soffit(&s.model, so).boundary.iter().any(|p| (p.1 + 1000.0).abs() < 0.01), "its own roof moved: it follows");
    // A sketch's line picked with no host named is locked to what it lies along and overlaps: roof B, not A.
    let sketch = json!([
        {"start": [6000, -1000], "end": [10000, -1000]}, {"start": [10000, -1000], "end": [10000, -400]},
        {"start": [10000, -400], "end": [6000, -400]}, {"start": [6000, -400], "end": [6000, -1000]}
    ]);
    run(&mut s, "move", json!({"ids": [a], "by": [0, -1000]}));
    let so = id_of(&run(&mut s, "soffit", json!({"sketch": sketch, "picked": [0]})));
    assert_eq!(soffit(&s.model, so).locks.iter().map(|k| k.host).collect::<Vec<_>>(), vec![s.model.guid(b)]);
    // Or with its host named, as the desktop's Pick Roof Edges sends it: the line must lie along it.
    let so = id_of(&run(&mut s, "soffit", json!({"sketch": sketch, "picked": [{"line": 0, "roof": b, "edge": 0}]})));
    assert_eq!(soffit(&s.model, so).locks.iter().map(|k| (k.host, k.edge)).collect::<Vec<_>>(), vec![(s.model.guid(b), Some(0))]);
    let e = err(&mut s, "soffit", json!({"sketch": sketch, "picked": [{"line": 0, "roof": b, "edge": 1}]}));
    assert!(e.contains("line 0") && e.contains("edge 1"), "{e}");
    let e = err(&mut s, "soffit", json!({"sketch": sketch, "picked": [{"line": 0, "roof": b}]}));
    assert!(e.contains("edge"), "{e}");
}

/// A wall picked whose face lines up with the edge of a roof far off: the line is locked to the wall (S1).
#[test]
fn a_wall_pick_is_locked_to_the_wall_not_to_a_far_roof_in_line_with_it() {
    let (mut s, walls, roof) = house();
    let face = crate::walls::face_line(&s.model, walls[3], crate::walls::Face::ExteriorFinish, 0.0).unwrap().points();
    let y = face[0].1;
    let far =
        id_of(&run(&mut s, "roof", json!({"boundary": [[20000, y - 3000.0], [24000, y - 3000.0], [24000, y], [20000, y]], "slope": 30})));
    let so = id_of(&run(
        &mut s,
        "soffit",
        json!({"loops": [[{"roof": roof, "edge": 0}, [[4600, -600], [4600, 0]], {"wall": walls[3]}, [[-600, 0], [-600, -600]]]]}),
    ));
    let hosts: Vec<_> = soffit(&s.model, so).locks.iter().map(|k| k.host).collect();
    assert_eq!(hosts, vec![s.model.guid(roof), s.model.guid(walls[3])], "not the far roof {far}");
}

/// A soffit copied off its roof isn't pulled back to it: the copy lets go of what it no longer lies along, and a copy made
/// with its roof is locked to the roof's copy (S2).
#[test]
fn a_copied_soffit_stays_where_it_was_copied() {
    let mut s = Session::new();
    let b = id_of(&run(&mut s, "roof", json!({"boundary": [[0, 0], [4000, 0], [4000, 4000], [0, 4000]], "slope": 30})));
    let loops = json!([[{"roof": b, "edge": 0}, [[4000, 0], [4000, 600]], [[4000, 600], [0, 600]], [[0, 600], [0, 0]]]]);
    let so = id_of(&run(&mut s, "soffit", json!({"loops": loops})));
    let area = geom::area(&soffit(&s.model, so).boundary);
    let r = run(&mut s, "copy", json!({"ids": [so], "by": [0, 10000]}));
    let copy = r["ids"][0].as_u64().unwrap() as Id;
    let c = soffit(&s.model, copy);
    assert!((geom::area(&c.boundary) - area).abs() < 1.0, "the copy keeps its size: {:?}", c.boundary);
    assert!(c.boundary.iter().all(|p| p.1 >= 9999.0), "and its place: {:?}", c.boundary);
    assert!(c.locks.is_empty(), "it lies along no roof now: {:?}", c.locks);
    run(&mut s, "undo", json!({}));
    let r = run(&mut s, "copy", json!({"ids": [so, b], "by": [0, 10000]}));
    let ids: Vec<Id> = r["ids"].as_array().unwrap().iter().map(|v| v.as_u64().unwrap() as Id).collect();
    let roof_copy = ids.iter().copied().find(|i| matches!(s.model.elements.get(*i), Some(Element::Roof(_)))).unwrap();
    let soffit_copy = ids.iter().copied().find(|i| matches!(s.model.elements.get(*i), Some(Element::Soffit(_)))).unwrap();
    let c = soffit(&s.model, soffit_copy);
    assert!((geom::area(&c.boundary) - area).abs() < 1.0, "{:?}", c.boundary);
    assert_eq!(c.locks.iter().map(|k| k.host).collect::<Vec<_>>(), vec![s.model.guid(roof_copy)], "locked to the roof's copy");
    run(&mut s, "move", json!({"ids": [roof_copy], "by": [0, -500]}));
    assert!(soffit(&s.model, soffit_copy).boundary.iter().any(|p| (p.1 - 9500.0).abs() < 0.01), "and follows it");
    assert!((geom::area(&soffit(&s.model, so).boundary) - area).abs() < 1.0, "the first is where it was");
}

/// A roof's footprint drawn again from another corner, as many edges in another order: each lock goes to the edge its line
/// is on, and the soffit stays (S3).
#[test]
fn a_roof_redrawn_from_another_corner_keeps_its_soffits_locks_on_their_edges() {
    let mut s = Session::new();
    let b = id_of(&run(&mut s, "roof", json!({"boundary": [[0, 0], [4000, 0], [4000, 4000], [0, 4000]], "slope": 30})));
    let loops = json!([[{"roof": b, "edge": 0}, [[4000, 0], [4000, 600]], [[4000, 600], [0, 600]], [[0, 600], [0, 0]]]]);
    let so = id_of(&run(&mut s, "soffit", json!({"loops": loops})));
    let before = soffit(&s.model, so).boundary.clone();
    run(&mut s, "modify", json!({"id": b, "boundary": [[4000, 4000], [0, 4000], [0, 0], [4000, 0]]}));
    let after = soffit(&s.model, so);
    assert_eq!(after.boundary, before, "nothing moved, so the soffit stays");
    let Some(Element::Roof(r)) = s.model.elements.get(b) else { panic!("no roof") };
    let k = &after.locks[0];
    let (p, q) = r.edges().nth(k.edge.unwrap()).unwrap();
    assert!(p.1.abs() < 0.01 && q.1.abs() < 0.01, "the lock is on the south edge still: {k:?}");
    // And then the roof moved south: the soffit follows its south edge.
    run(&mut s, "move", json!({"ids": [b], "by": [0, -300]}));
    assert!(soffit(&s.model, so).boundary.iter().any(|p| (p.1 + 300.0).abs() < 0.01), "{:?}", soffit(&s.model, so).boundary);
}

/// A command that touches nothing a soffit is locked to leaves it as it was: a wall far off moved (the skip in `keep`).
#[test]
fn a_wall_far_from_a_soffit_moved_leaves_it_untouched() {
    let (mut s, walls, roof) = house();
    let id = id_of(&run(&mut s, "soffit", json!({"loops": [roof_loop(roof), wall_loop(&walls, "exterior-finish")], "offset": 2800})));
    let far = run(&mut s, "wall", json!({"points": [[30000, 30000], [34000, 30000]]}))["ids"][0].as_u64().unwrap() as Id;
    let before = soffit(&s.model, id).clone();
    run(&mut s, "move", json!({"ids": [far], "by": [500, 700]}));
    assert_eq!(*soffit(&s.model, id), before);
}

/// A wall joined to a locked one moved: the soffit is what a keep of every soffit would make, its locked lines on their faces.
#[test]
fn a_neighbour_of_a_locked_wall_moved_leaves_the_soffit_right() {
    let (mut s, walls, roof) = house();
    let id = id_of(&run(
        &mut s,
        "soffit",
        json!({"loops": [[{"roof": roof, "edge": 0}, [[4600, -600], [4600, 0]], {"wall": walls[3]}, [[-600, 0], [-600, -600]]]]}),
    ));
    assert_eq!(soffit(&s.model, id).locks.len(), 2);
    run(&mut s, "move", json!({"ids": [walls[0]], "by": [-200, 0]}));
    let so = soffit(&s.model, id).clone();
    assert_eq!(so.locks.len(), 2, "{:?}", so.locks);
    assert_eq!(crate::soffit::locks_kept(&s.model, &so.sketch, &so.locks), so.locks, "every locked line lies on its host");
    assert!(crate::soffit::followed(&s.model, &so.sketch, &so.locks).is_none(), "a keep of it would move nothing");
}

/// A locked wall flipped keeps the soffit on the side it was on, and the soffit follows that side when the wall moves after.
#[test]
fn a_flipped_wall_keeps_its_soffit_on_the_same_side() {
    let (mut s, walls, roof) = house();
    let id = id_of(&run(&mut s, "soffit", json!({"loops": [roof_loop(roof), wall_loop(&walls, "exterior-finish")], "offset": 2800})));
    let before = soffit(&s.model, id).clone();
    let south = walls[3];
    let face = |s: &Session| {
        let host = s.model.guid(south);
        soffit(&s.model, id).locks.iter().find(|k| k.host == host).and_then(|k| k.face.clone())
    };
    assert_eq!(face(&s).as_deref(), Some("exterior-finish"));
    run(&mut s, "flip", json!({"ids": [south]}));
    let flipped = soffit(&s.model, id).clone();
    assert_eq!((&flipped.boundary, &flipped.openings, &flipped.sketch), (&before.boundary, &before.openings, &before.sketch));
    assert_eq!(flipped.locks.len(), before.locks.len());
    assert_eq!(face(&s).as_deref(), Some("interior-finish"), "the face now on that side");
    let edge = |s: &Session| soffit(&s.model, id).openings[0].iter().map(|p| p.1).fold(f64::INFINITY, f64::min);
    let y = edge(&s);
    run(&mut s, "move", json!({"ids": [south], "by": [0, -150]}));
    assert!((edge(&s) - (y - 150.0)).abs() < 0.01, "moved with the wall: {y} to {}", edge(&s));
    // Flipped back, it is still where the wall's outer side is.
    run(&mut s, "flip", json!({"ids": [south]}));
    assert!((edge(&s) - (y - 150.0)).abs() < 0.01);
    assert_eq!(face(&s).as_deref(), Some("exterior-finish"));
}

/// Without `offset`, a soffit picked on a roof has its top at the underside of the first eave picked, from its own level, its
/// thickness measured plumb where it slopes; one given is kept, and one picked on no eave stays at the level.
#[test]
fn a_soffit_starts_under_the_picked_eave() {
    let (mut s, walls, roof) = house();
    let eave = match s.model.elements.get(roof) {
        Some(Element::Roof(r)) => s.model.roof_eave_height(r),
        _ => f64::NAN,
    };
    assert!(eave > 1000.0, "well over the ground: {eave}");
    let loops = json!([roof_loop(roof), wall_loop(&walls, "exterior-finish")]);
    let id = id_of(&run(&mut s, "soffit", json!({"loops": loops})));
    let so = soffit(&s.model, id);
    let thick = s.model.soffit_thickness(so);
    assert!(thick > 1.0);
    assert!((s.model.elevation(so.level) + so.offset + thick - eave).abs() < 1e-3, "{} for {eave}", so.offset);
    let sloped = json!({"loops": loops, "slope": 30, "arrow": [[4000, -600], [4000, 0]]});
    let id = id_of(&run(&mut s, "soffit", sloped));
    let so = soffit(&s.model, id);
    let plumb = thick / 30f64.to_radians().cos();
    assert!((s.model.elevation(so.level) + so.offset + plumb - eave).abs() < 1e-3, "{} for {eave}", so.offset);
    let id = id_of(&run(&mut s, "soffit", json!({"loops": loops, "offset": 0})));
    assert_eq!(soffit(&s.model, id).offset, 0.0);
    let id = id_of(&run(&mut s, "soffit", json!({"loops": [wall_loop(&walls, "exterior-finish")]})));
    assert_eq!(soffit(&s.model, id).offset, 0.0);
}

/// A soffit hung under an eave goes up and down with it: its roof raised, or the level its roof is on moved. One at a height
/// of its own keeps its distance under it, and undo takes the roof and the soffit back together.
#[test]
fn a_soffit_under_an_eave_goes_up_and_down_with_it() {
    let (mut s, walls, roof) = house();
    let loops = json!([roof_loop(roof), wall_loop(&walls, "exterior-finish")]);
    let hung = id_of(&run(&mut s, "soffit", json!({"loops": loops})));
    let sloped = id_of(&run(&mut s, "soffit", json!({"loops": loops, "slope": 30, "arrow": [[4000, -600], [4000, 0]]})));
    let own = id_of(&run(&mut s, "soffit", json!({"loops": loops, "offset": 1500})));
    let heights = |s: &Session| [hung, sloped, own].map(|id| soffit(&s.model, id).offset);
    let near = |a: [f64; 3], b: [f64; 3]| a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-3);
    let was = heights(&s);
    let offset = match s.model.elements.get(roof) {
        Some(Element::Roof(r)) => r.offset,
        _ => f64::NAN,
    };
    run(&mut s, "modify", json!({"id": roof, "offset": offset + 150.0}));
    assert!(near(heights(&s), [was[0] + 150.0, was[1] + 150.0, was[2] + 150.0]), "{was:?} to {:?}", heights(&s));
    run(&mut s, "undo", json!({}));
    assert!(near(heights(&s), was), "{was:?} to {:?}", heights(&s));
    run(&mut s, "modify", json!({"id": roof, "offset": offset - 100.0}));
    assert!(near(heights(&s), [was[0] - 100.0, was[1] - 100.0, was[2] - 100.0]), "{was:?} to {:?}", heights(&s));
}

/// A thicker board, whose top is no longer at the eave's underside, still goes up with its roof.
#[test]
fn another_type_doesnt_unhook_a_soffit_from_its_eave() {
    let (mut s, walls, roof) = house();
    run(&mut s, "type", json!({"category": "soffit", "name": "Thick", "thickness": 50}));
    let id = id_of(&run(&mut s, "soffit", json!({"loops": [roof_loop(roof), wall_loop(&walls, "exterior-finish")]})));
    let was = soffit(&s.model, id).offset;
    assert_eq!((was * 1e3).round() / 1e3, was, "to the micron: {was}");
    run(&mut s, "modify", json!({"id": id, "type": "Thick"}));
    assert_eq!(soffit(&s.model, id).offset, was);
    let offset = match s.model.elements.get(roof) {
        Some(Element::Roof(r)) => r.offset,
        _ => f64::NAN,
    };
    run(&mut s, "modify", json!({"id": roof, "offset": offset + 500.0}));
    assert!((soffit(&s.model, id).offset - was - 500.0).abs() < 1e-3, "{was} to {}", soffit(&s.model, id).offset);
}

/// The level a roof stands on moved, the soffit on another level under it: the roof itself isn't touched, and the soffit still
/// follows its eave.
#[test]
fn a_soffit_follows_its_eave_when_the_roofs_level_moves() {
    let mut s = Session::new();
    let up = run(&mut s, "level", json!({"name": "Eaves", "elevation": 5000}));
    let roof = id_of(&run(
        &mut s,
        "roof",
        json!({"boundary": [[0, 0], [4000, 0], [4000, 4000], [0, 4000]], "slope": 30, "overhang": 0, "level": "Eaves", "offset": 0}),
    ));
    let id = id_of(&run(&mut s, "soffit", json!({"loops": [roof_loop(roof)], "level": "Level 1"})));
    let was = soffit(&s.model, id).offset;
    assert!(was > 4000.0, "from its own level: {was}");
    run(&mut s, "modify", json!({"id": up["id"], "elevation": 5300}));
    assert!((soffit(&s.model, id).offset - was - 300.0).abs() < 1e-3, "{was} to {}", soffit(&s.model, id).offset);
}
