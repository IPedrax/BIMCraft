//! Curbs and hardscape driven through commands ([the site](../../../docs/areas/site.md#hardscape)).

use serde_json::{Value, json};

use crate::engine::Session;
use crate::geom::P2;
use crate::model::{Element, Run};

fn run(s: &mut Session, id: &str, p: Value) -> Value {
    s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"))
}

/// The error `id` gives with `p`, the project left as it was.
fn refused(s: &mut Session, id: &str, p: Value) -> String {
    let before = run(s, "elements", json!({}));
    let e = match s.execute(id, &p) {
        Ok(v) => panic!("{id} {p} was taken: {v}"),
        Err(e) => e,
    };
    assert_eq!(run(s, "elements", json!({})), before, "{id} {p} refused, but the project changed");
    e
}

fn id(v: &Value) -> u64 {
    v["id"].as_u64().unwrap_or_default()
}

fn ids(v: &Value) -> Vec<u64> {
    v["ids"].as_array().map(|a| a.iter().filter_map(Value::as_u64).collect()).unwrap_or_default()
}

fn curb_of(s: &Session, id: u64) -> Run {
    match s.model.elements.get(id as crate::model::Id) {
        Some(Element::Curb(r)) => r.clone(),
        other => panic!("{id} is no curb: {other:?}"),
    }
}

/// Every curb of the project, by id.
fn curbs(s: &Session) -> Vec<u64> {
    s.model.elements.iter().filter(|(_, e)| matches!(e, Element::Curb(_))).map(|(id, _)| *id).collect()
}

/// The points curb `id`'s line runs through, as `elements` shows them.
fn line_of(s: &mut Session, id: u64) -> Value {
    let all = run(s, "elements", json!({"category": "curb"}));
    all["elements"].as_array().and_then(|a| a.iter().find(|e| e["id"] == json!(id))).map_or(Value::Null, |e| e["points"].clone())
}

fn square(lo: f64, hi: f64) -> Value {
    json!([[lo, lo], [hi, lo], [hi, hi], [lo, hi]])
}

#[test]
fn a_curb_is_an_element_of_its_own_category_with_types_shapes_and_a_vertical_offset() {
    let mut s = Session::new();
    // A new project has curb types: square, splayed, half battered, bullnose, and a flush edging.
    let names = s.model.type_names("curb");
    for name in ["Curb 150 x 300", "Splayed 150 x 300", "Half Battered 125 x 255", "Bullnose 125 x 255", "Flush Edging 50 x 150"] {
        assert!(names.contains(&name), "{name} of {names:?}");
    }
    // Drawn free along a line: one curb, bent where the line is, of the first type, its top at the offset.
    let made = ids(&run(&mut s, "curb", json!({"points": [[0, 0], [5000, 0], [5000, 3000]], "offset": 100})));
    assert_eq!(made.len(), 1);
    let r = curb_of(&s, made[0]);
    assert_eq!(
        (r.type_name.as_str(), r.start, r.end, r.offset, r.justify),
        ("Curb 150 x 300", P2(0.0, 0.0), P2(5000.0, 3000.0), 100.0, crate::model::Justify::Top)
    );
    let listed = run(&mut s, "elements", json!({"category": "curb"}));
    assert_eq!(listed["elements"].as_array().map(Vec::len), Some(1), "{listed}");
    // Each shape is a section of its own: a square has four corners, a splayed and a half battered one five, a bullnose
    // an arc of them; and each cut is on the paving's side, the left of the way the curb runs.
    let section = |s: &Session, name: &str| -> Vec<P2> {
        let t = &s.model.types.runs["curb"][name];
        t.profile.as_ref().map_or_else(Vec::new, |p| p.rings(t.width, t.depth).into_iter().next().unwrap_or_default())
    };
    assert!(section(&s, "Curb 150 x 300").is_empty(), "a square curb is its box");
    let splayed = section(&s, "Splayed 150 x 300");
    assert_eq!(splayed, vec![P2(-75.0, -150.0), P2(75.0, -150.0), P2(75.0, 75.0), P2(0.0, 150.0), P2(-75.0, 150.0)]);
    let battered = section(&s, "Half Battered 125 x 255");
    assert_eq!(battered.len(), 5);
    assert!(battered.contains(&P2(62.5, 27.5)) && battered.contains(&P2(47.5, 127.5)), "{battered:?}");
    assert!(section(&s, "Bullnose 125 x 255").len() > 6);
    // A type of one's own: its shape, its cut, its material and its Vertical Offset.
    let t = run(
        &mut s,
        "type",
        json!({"category": "curb", "name": "Granite 200 x 250", "width": 200, "depth": 250, "shape": "splayed", "web": 50, "flange": 100, "material": "Concrete", "lift": 125}),
    );
    assert_eq!(
        (t["type"]["lift"].clone(), t["type"]["profile"]["shape"].clone(), t["type"]["profile"]["web"].clone()),
        (json!(125.0), json!("splayed"), json!(50.0)),
        "{t}"
    );
    // A shape that doesn't fit, and a part that isn't the shape's, are refused.
    let no = |s: &mut Session, p: Value| refused(s, "type", p);
    assert!(
        no(&mut s, json!({"category": "curb", "name": "X", "width": 100, "depth": 200, "shape": "splayed", "web": 150}))
            .contains("doesn't fit")
    );
    assert!(
        no(&mut s, json!({"category": "curb", "name": "X", "width": 100, "depth": 200, "shape": "bullnose", "web": 20}))
            .contains("takes radius")
    );
    assert!(no(&mut s, json!({"category": "curb", "name": "X", "width": 100, "depth": 200, "shape": "I"})).contains("square, splayed"));
    assert!(no(&mut s, json!({"category": "curb", "name": "X", "width": 100, "depth": 200, "web": 20})).contains("square curb"));
    // Back to square, the cut goes.
    let t = run(&mut s, "type", json!({"category": "curb", "name": "Granite 200 x 250", "shape": "square"}));
    assert!(t["type"]["profile"].is_null(), "{t}");
}

#[test]
fn curbs_have_their_own_visibility_and_are_drawn_by_their_shape() {
    let mut s = Session::new();
    let made = ids(&run(&mut s, "curb", json!({"points": [[0, 0], [5000, 0]], "type": "Splayed 150 x 300"})));
    let view = crate::render::View { scale: 0.1, cx: 2500.0, cy: 0.0, width: 800, height: 600, angle: 0.0 };
    let shown = |s: &Session| crate::render::draw(&s.model, 100000, view).owners.contains(&Some(made[0]));
    assert!(shown(&s));
    run(&mut s, "graphics", json!({"view": "Level 1", "categories": {"curb": {"hidden": true}}}));
    assert!(!shown(&s), "the curb category hides curbs, and nothing else");
    // In 3D its section is its shape: five corners swept, not a box.
    let mine = crate::view3d::coloured(&s.model, made[0]).len();
    assert!(mine > 12, "a splayed curb has more faces than a box: {mine} triangles");
}

#[test]
fn curbs_along_a_hosts_edges_stand_outside_it_at_its_top_and_come_off_edge_by_edge() {
    let mut s = Session::new();
    // A floor 4 m square, its top 300 over the level.
    let floor = id(&run(&mut s, "floor", json!({"boundary": square(1000.0, 5000.0), "offset": 300})));
    // Along its south and east edges: outside them by half the curb's width, mitred where they meet, their tops the
    // floor's top raised by the type's Vertical Offset.
    let r = run(&mut s, "curb", json!({"host": floor, "edges": [0, 1]}));
    let made = ids(&r);
    assert_eq!((made.len(), r["edges"].clone()), (1, json!([0, 1])), "{r}");
    let both = curb_of(&s, made[0]);
    assert_eq!(line_of(&mut s, made[0]), json!([[1000.0, 925.0, 400.0], [5075.0, 925.0, 400.0], [5075.0, 5000.0, 400.0]]));
    assert_eq!((both.offset, both.end_offset, both.justify), (400.0, None, crate::model::Justify::Top));
    // An edge that has one is not given another; the rest take theirs when none is named.
    assert!(refused(&mut s, "curb", json!({"host": floor, "edges": [1]})).contains("has a curb already"));
    let rest = run(&mut s, "curb", json!({"host": floor, "type": "Flush Edging 50 x 150"}));
    assert_eq!((ids(&rest).len(), rest["edges"].clone()), (1, json!([2, 3])), "{rest}");
    assert_eq!(curb_of(&s, ids(&rest)[0]).offset, 300.0, "a flush edging's top is the floor's");
    assert!(refused(&mut s, "curb", json!({"host": floor})).contains("every edge"));
    // Off one edge, then off all.
    let off = run(&mut s, "curb", json!({"host": floor, "edges": [0], "remove": true}));
    assert_eq!((off["removed"].clone(), off["ids"].clone()), (json!([]), json!([made[0]])), "{off}");
    // At its far end it still meets the edging in a mitre.
    assert_eq!((curbs(&s).len(), line_of(&mut s, made[0])), (2, json!([[5075.0, 1000.0, 400.0], [5075.0, 5075.0, 400.0]])));
    run(&mut s, "curb", json!({"host": floor, "remove": true}));
    assert!(curbs(&s).is_empty());
    assert!(refused(&mut s, "curb", json!({"host": floor, "remove": true})).contains("no curb lies"));
    assert!(refused(&mut s, "curb", json!({"host": floor, "edges": [7]})).contains("has 4"));
    let wall = run(&mut s, "wall", json!({"points": [[0, 9000], [4000, 9000]]}))["ids"][0].clone();
    assert!(refused(&mut s, "curb", json!({"host": wall})).contains("is a wall"));
}

#[test]
fn a_curb_follows_a_sloping_top_in_pieces_and_moves_with_its_types_vertical_offset() {
    let mut s = Session::new();
    // A floor folded along its middle: level to x = 3000, then rising 500 to x = 5000.
    let floor = id(&run(&mut s, "floor", json!({"boundary": square(1000.0, 5000.0)})));
    let points =
        json!([{"at": [3000, 1000], "z": 0}, {"at": [3000, 5000], "z": 0}, {"at": [5000, 1000], "z": 500}, {"at": [5000, 5000], "z": 500}]);
    run(&mut s, "edit_shape", json!({"id": floor, "points": points, "lines": [{"a": [3000, 1000], "b": [3000, 5000]}]}));
    let made = ids(&run(&mut s, "curb", json!({"host": floor, "edges": [0]})));
    // One curb along the south edge, level and then climbing with the floor.
    assert_eq!(made.len(), 1);
    assert_eq!(line_of(&mut s, made[0]), json!([[1000.0, 925.0, 100.0], [3000.0, 925.0, 100.0], [5000.0, 925.0, 600.0]]));
    // The type's Vertical Offset lowered by 100: its curbs come down by as much.
    run(&mut s, "type", json!({"category": "curb", "name": "Curb 150 x 300", "lift": 0}));
    assert_eq!(line_of(&mut s, made[0]), json!([[1000.0, 925.0, 0.0], [3000.0, 925.0, 0.0], [5000.0, 925.0, 500.0]]));
}

/// A toposolid over a 20 m square rising to the east, 0.1 mm a mm: its top is `0.1 x`.
fn slope(s: &mut Session) -> u64 {
    let points = json!([[0, 0, 0], [0, 20000, 0], [20000, 0, 2000], [20000, 20000, 2000]]);
    id(&run(s, "toposolid", json!({"boundary": square(0.0, 20000.0), "points": points})))
}

fn floor_of(s: &Session, id: u64) -> crate::model::Floor {
    match s.model.elements.get(id) {
        Some(Element::Floor(f)) => f.clone(),
        other => panic!("{id} is no floor: {other:?}"),
    }
}

/// How high hardscape `id`'s top is at `q`.
fn top_at(s: &Session, id: u64, q: P2) -> f64 {
    let f = floor_of(s, id);
    s.model.floor_top(&f).at(q) + s.model.shape_height(&f, q)
}

#[test]
fn a_hardscape_is_a_category_of_its_own_with_its_own_types_and_a_new_project_has_a_paver() {
    let mut s = Session::new();
    // A new project's hardscape type is 75 mm of paving; it is none of the floor types, and the floor's are none of its.
    assert_eq!(s.model.type_names("hardscape"), vec!["Paver - 75mm"]);
    assert!(!s.model.type_names("floor").contains(&"Paver - 75mm"));
    let layers = s.model.type_layers("hardscape", "Paver - 75mm");
    assert_eq!((layers.len(), layers[0].thickness, layers[0].material.as_str()), (1, 75.0, "Paving"));
    // Drawn free, as a floor is: on the level at its offset, of the first hardscape type.
    let r = run(&mut s, "hardscape", json!({"boundary": square(0.0, 4000.0), "offset": 50}));
    let paving = id(&r);
    assert_eq!(
        (r["type"].clone(), r["area_m2"].clone(), r["top"].clone(), r["host"].clone()),
        (json!("Paver - 75mm"), json!(16.0), json!([50.0, 50.0]), Value::Null),
        "{r}"
    );
    let listed = run(&mut s, "elements", json!({"category": "hardscape"}));
    assert_eq!(listed["elements"].as_array().map(Vec::len), Some(1), "{listed}");
    assert_eq!(run(&mut s, "elements", json!({"category": "floor"}))["elements"].as_array().map(Vec::len), Some(0));
    assert!(floor_of(&s, paving).exterior, "rain falls on paving");
    // A type of its own, with layers; a floor type is not a hardscape's, nor the other way.
    let layers = json!([{"function": "finish", "material": "Paving", "thickness": 60}, {"function": "substrate", "material": "Gravel", "thickness": 150}]);
    run(&mut s, "type", json!({"category": "hardscape", "name": "Drive - 210mm", "layers": layers}));
    assert_eq!(s.model.type_names("hardscape"), vec!["Drive - 210mm", "Paver - 75mm"]);
    run(&mut s, "modify", json!({"id": paving, "type": "Drive - 210mm"}));
    assert!(refused(&mut s, "modify", json!({"id": paving, "type": "Generic - 200mm"})).contains("is a floor type"));
    assert!(
        refused(&mut s, "hardscape", json!({"boundary": square(5000.0, 6000.0), "type": "Generic - 200mm"})).contains("no hardscape type")
    );
    assert!(refused(&mut s, "floor", json!({"boundary": square(5000.0, 6000.0), "type": "Paver - 75mm"})).contains("is a hardscape type"));
    assert!(
        refused(&mut s, "type", json!({"category": "floor", "name": "Paver - 75mm", "thickness": 100})).contains("is a hardscape type")
    );
    // Its own Visibility/Graphics: hidden, floors stay.
    let floor = id(&run(&mut s, "floor", json!({"boundary": square(6000.0, 9000.0)})));
    let view = crate::render::View { scale: 0.05, cx: 5000.0, cy: 5000.0, width: 800, height: 800, angle: 0.0 };
    let shown = |s: &Session, id: u64| crate::render::draw(&s.model, 100000, view).owners.contains(&Some(id));
    assert!(shown(&s, paving) && shown(&s, floor));
    run(&mut s, "graphics", json!({"view": "Level 1", "categories": {"hardscape": {"hidden": true}}}));
    assert!(!shown(&s, paving) && shown(&s, floor));
}

#[test]
fn a_hardscape_by_centreline_follows_the_ground_cuts_it_and_ends_at_its_edge() {
    let mut s = Session::new();
    let ground = slope(&mut s);
    // A path 3 m wide along the middle, drawn from past the ground's west edge to a point inside: it starts at the edge.
    let r = run(&mut s, "hardscape", json!({"host": ground, "centreline": [[-2000, 10000], [15000, 10000]], "width": 3000}));
    let path = id(&r);
    assert_eq!(r["boundary"], json!([[0.0, 8500.0], [15000.0, 8500.0], [15000.0, 11500.0], [0.0, 11500.0]]), "{r}");
    assert_eq!(
        (r["length"].clone(), r["width"].clone(), r["host"].clone(), r["offset"].clone()),
        (json!(15000.0), json!(3000.0), json!(ground), json!(0.0)),
        "{r}"
    );
    // Its top is the ground's: 0.1 x.
    for q in [P2(0.0, 9000.0), P2(7500.0, 10000.0), P2(15000.0, 11000.0)] {
        assert!((top_at(&s, path, q) - 0.1 * q.0).abs() < 0.01, "{q:?}: {}", top_at(&s, path, q));
    }
    // The ground is cut where it lies in it: 45 m² of its 75 mm.
    let e = run(&mut s, "elements", json!({"category": "toposolid"}))["elements"][0].clone();
    assert_eq!((e["excavated_by"].clone(), e["excavation_m3"].clone()), (json!([path]), json!(3.375)), "{e}");
    // Raised over the ground by its offset, and wider.
    run(&mut s, "modify", json!({"id": path, "hardscape": {"offset": 100, "width": 4000}}));
    assert!((top_at(&s, path, P2(7500.0, 10000.0)) - 850.0).abs() < 0.01);
    assert_eq!(floor_of(&s, path).boundary, vec![P2(0.0, 8000.0), P2(15000.0, 8000.0), P2(15000.0, 12000.0), P2(0.0, 12000.0)]);
    // The ground reshaped under it: it lies on the ground again.
    run(&mut s, "add_point", json!({"id": ground, "at": [7500, 10000], "z": 3000, "absolute": true}));
    assert!((top_at(&s, path, P2(7500.0, 10000.0)) - 3100.0).abs() < 0.01, "{}", top_at(&s, path, P2(7500.0, 10000.0)));
    // The ground gone, it stays as it lies, a hardscape of its own.
    run(&mut s, "delete", json!({"ids": [ground]}));
    let f = floor_of(&s, path);
    assert!(f.hardscape.as_ref().is_some_and(|h| h.ground.is_none() && h.centreline.is_empty()), "{:?}", f.hardscape);
    assert!((top_at(&s, path, P2(7500.0, 10000.0)) - 3100.0).abs() < 0.01);
}

#[test]
fn a_hardscape_by_area_lies_on_the_ground_and_takes_curbs_on_its_edges() {
    let mut s = Session::new();
    let ground = slope(&mut s);
    let r = run(&mut s, "hardscape", json!({"host": ground, "boundary": square(4000.0, 8000.0)}));
    let patio = id(&r);
    assert_eq!((r["area_m2"].clone(), r["top"].clone(), r["length"].clone()), (json!(16.0), json!([400.0, 800.0]), Value::Null), "{r}");
    // Curbs along its south and east edges: their tops the paving's there, raised by the type's Vertical Offset.
    let made = ids(&run(&mut s, "curb", json!({"host": patio, "edges": [0, 1]})));
    assert_eq!(line_of(&mut s, made[0]), json!([[4000.0, 3925.0, 500.0], [8075.0, 3925.0, 900.0], [8075.0, 8000.0, 900.0]]));
    // What it cannot be: off the ground, on a sub-division, both a line and an outline.
    let no = |s: &mut Session, p: Value| refused(s, "hardscape", p);
    assert!(no(&mut s, json!({"host": ground, "boundary": square(18000.0, 22000.0)})).contains("runs outside the toposolid at"));
    assert!(no(&mut s, json!({"host": ground, "centreline": [[1000, 1000], [5000, 1000]]})).contains("`width`"));
    assert!(no(&mut s, json!({"centreline": [[1000, 1000], [5000, 1000]], "width": 2000})).contains("follows a toposolid"));
    assert!(
        no(&mut s, json!({"host": ground, "centreline": [[1000, 300], [5000, 300]], "width": 2000})).contains("runs outside the toposolid")
    );
    assert!(no(&mut s, json!({"host": ground, "boundary": square(1.0, 2.0), "sketch": []})).contains("give one of"));
    let sub = id(&run(&mut s, "subdivide", json!({"id": ground, "boundary": square(12000.0, 15000.0)})));
    assert!(no(&mut s, json!({"host": sub, "boundary": square(12500.0, 14000.0)})).contains("is a sub-division"));
}

#[test]
fn a_hardscape_moved_or_copied_lies_on_its_ground_there_and_cuts_it() {
    let mut s = Session::new();
    let ground = slope(&mut s);
    let path = id(&run(&mut s, "hardscape", json!({"host": ground, "centreline": [[2000, 10000], [8000, 10000]], "width": 2000})));
    assert!((top_at(&s, path, P2(5000.0, 10000.0)) - 500.0).abs() < 0.01);
    // Moved 4 m east: it lies on the ground there, and is an area from then on, with the outline it has.
    run(&mut s, "move", json!({"ids": [path], "by": [4000, 0]}));
    let f = floor_of(&s, path);
    assert_eq!(f.boundary, vec![P2(6000.0, 9000.0), P2(12000.0, 9000.0), P2(12000.0, 11000.0), P2(6000.0, 11000.0)]);
    assert!(f.hardscape.as_ref().is_some_and(|h| h.centreline.is_empty() && h.width == 0.0 && h.ground.is_some()), "{:?}", f.hardscape);
    assert!((top_at(&s, path, P2(9000.0, 10000.0)) - 900.0).abs() < 0.01, "{}", top_at(&s, path, P2(9000.0, 10000.0)));
    // A copy lies on the ground too, and cuts it as the first does.
    let copy = ids(&run(&mut s, "copy", json!({"ids": [path], "by": [0, 5000]})))[0];
    assert!((top_at(&s, copy, P2(9000.0, 15000.0)) - 900.0).abs() < 0.01);
    let e = run(&mut s, "elements", json!({"category": "toposolid"}))["elements"][0].clone();
    assert_eq!(e["excavated_by"], json!([path, copy]), "{e}");
    // Both are in the hardscape schedule, none in the floors'.
    let rows = |s: &mut Session, category: &str| run(s, "schedule", json!({"category": category}))["rows"].as_array().map_or(0, Vec::len);
    assert_eq!((rows(&mut s, "hardscape"), rows(&mut s, "floor")), (2, 0));
}

#[test]
fn ifc_writes_paving_as_a_slab_of_its_own_kind_and_a_curb_as_a_member_with_its_section() {
    let mut s = Session::new();
    let ground = slope(&mut s);
    let patio = id(&run(&mut s, "hardscape", json!({"host": ground, "boundary": square(4000.0, 8000.0)})));
    run(&mut s, "curb", json!({"host": patio, "edges": [0], "type": "Splayed 150 x 300"}));
    run(&mut s, "floor", json!({"boundary": square(12000.0, 15000.0)}));
    let file = crate::ifc::export(&s.model);
    let slabs: Vec<&str> = file.lines().filter(|l| l.contains("=IFCSLAB(")).collect();
    assert_eq!(slabs.len(), 2, "{slabs:?}");
    assert!(slabs.iter().any(|l| l.contains("'PAVING'") && l.ends_with(".USERDEFINED.);")), "{slabs:?}");
    assert!(slabs.iter().any(|l| l.ends_with(".FLOOR.);")), "{slabs:?}");
    // The curb: a member, user defined, its profile the splayed outline (five corners, closed).
    let member = file.lines().find(|l| l.contains("=IFCMEMBER(")).expect("a member");
    assert!(member.contains(".USERDEFINED.") && member.to_uppercase().contains("'CURB'"), "{member}");
    assert!(file.contains("IFCARBITRARYCLOSEDPROFILEDEF"), "its section's outline");
}

/// The plans above the ground agree on a curb: it shows on its own level's whatever the view range, as the ground does, and on
/// another's where that one's range reaches it, the highest level's no more than the rest.
#[test]
fn a_curb_shows_on_its_own_levels_plan_and_where_another_plans_range_reaches_it() {
    // Straight, and bent: a line of its own.
    for points in [json!([[0, 0], [5000, 0]]), json!([[0, 0], [5000, 0], [5000, 2000]])] {
        let mut s = Session::new();
        let three = id(&run(&mut s, "level", json!({"name": "Level 3", "elevation": 6000})));
        let four = id(&run(&mut s, "level", json!({"name": "Level 4", "elevation": 9000})));
        let c = ids(&run(&mut s, "curb", json!({"points": points})))[0];
        let view = crate::render::View { scale: 0.1, cx: 2500.0, cy: 0.0, width: 800, height: 600, angle: 0.0 };
        let shown = |s: &Session, plan: u64| crate::render::draw(&s.model, plan, view).owners.contains(&Some(c));
        assert_eq!([100000, 100001, three, four].map(|l| shown(&s, l)), [true, false, false, false]);
        // Far under its level, as at the foot of a slope, its own plan still shows it.
        run(&mut s, "modify", json!({"id": c, "offset": -4000}));
        assert!(shown(&s, 100000));
        run(&mut s, "modify", json!({"id": c, "offset": 0}));
        run(&mut s, "modify", json!({"id": 100001, "view_range": {"depth": -4000}}));
        assert!(shown(&s, 100001), "a view depth down to the ground shows it");
    }
}
