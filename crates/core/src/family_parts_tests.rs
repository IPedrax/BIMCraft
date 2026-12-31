//! Dimensions to the parts of a family: its planes and its own solids' faces, on a window, a door and a component.

use serde_json::{Value, json};

use crate::engine::Session;
use crate::family_parts::picks;
use crate::geom::P2;
use crate::model::{Element, Face, Id, Model, Reference};

const SASH: &str = "5a1e0f3c-2b4d-4e6f-8a9b-0c1d2e3f4a5b";
const RAIL: &str = "6b2f1a4d-3c5e-4f70-9bac-1d2e3f4a5b6c";
const MIDDLE: &str = "7c3a2b5e-4d6f-4a81-9cbd-2e3f4a5b6c7d";

fn run(s: &mut Session, c: &str, p: Value) -> Value {
    s.execute(c, &p).unwrap_or_else(|e| panic!("{c} {p}: {e}"))
}

fn id(v: &Value) -> Id {
    v["id"].as_u64().unwrap_or_default()
}

/// A block from `x0` to `x1` along the wall, 40 thick, `z0` to `z1` up.
fn block(x0: Value, x1: Value, z0: Value, z1: Value) -> Value {
    json!({"profile": [[x0, -20], [x1, -20], [x1, 20], [x0, 20]], "from": z0, "to": z1})
}

/// A window whose sash runs from 100 mm in from its left jamb to its middle, with a rail 500 mm up, a named plane where the
/// sash starts and another, with no name of a side, 60 mm right of the middle.
fn window(name: &str, left: bool) -> Value {
    let mut sash = block(json!("-Width / 2 + 100"), json!(0), json!(0), json!("Height"));
    sash["guid"] = json!(SASH);
    let mut rail = block(json!(0), json!("Width / 2 - 70"), json!(500), json!(540));
    rail["guid"] = json!(RAIL);
    let mut planes = vec![json!({"guid": MIDDLE, "start": [60, -500, 0], "end": [60, 500, 0], "up": [0, 0, 1], "reference": "strong"})];
    if left {
        planes.push(json!({"name": "Sash", "start": [-250, -500, 0], "end": [-250, 500, 0], "up": [0, 0, 1], "reference": "left"}));
    }
    json!({"name": name, "category": "window", "types": {"A": {}},
           "parameters": [{"name": "Width", "kind": "length", "value": 1000}, {"name": "Height", "kind": "length", "value": 1200},
                          {"name": "Sill Height", "kind": "length", "value": 900}],
           "forms": [sash, rail], "ref_planes": planes})
}

/// A 5 m wall running east with one such window in its middle.
fn walled(s: &mut Session) -> (Id, Id) {
    run(s, "family", window("Hung", true));
    let w = run(s, "wall", json!({"points": [[0, 0], [5000, 0]]}))["ids"][0].as_u64().unwrap_or_default();
    let o = id(&run(s, "window", json!({"host": w, "at": [2500, 0], "family": "Hung", "type": "A"})));
    (w, o)
}

fn values(m: &Model, d: Id) -> Vec<f64> {
    match m.elements.get(d) {
        Some(Element::Dimension(dim)) => m.dimension_values(dim).into_iter().map(|v| (v * 1e6).round() / 1e6).collect(),
        other => panic!("{d} is {other:?}"),
    }
}

/// The part of `o` a pointer `x` mm along the wall takes first.
fn part(m: &Model, o: Id, x: f64) -> Reference {
    let upright = Some((P2(0.0, 0.0), P2(0.0, 1.0)));
    let found = picks(m, None, o, P2(x, 0.0), 20.0, upright);
    found.first().unwrap_or_else(|| panic!("nothing at {x}")).0
}

fn dimension(s: &mut Session, wall: Id, r: Reference) -> Id {
    let r = serde_json::to_value(r).unwrap_or_default();
    id(&run(s, "dimension", json!({"refs": [{"id": wall, "face": "start"}, r], "at": [600, 900]})))
}

#[test]
fn a_dimension_measures_to_a_window_s_sash_and_follows_its_size_its_flip_and_a_file() {
    let mut s = Session::new();
    let (w, o) = walled(&mut s);
    // The sash ends in the middle, the opening's own centre line, which is the one kept; its rail ends 70 mm in from the jamb.
    let upright = Some((P2(0.0, 0.0), P2(0.0, 1.0)));
    assert_eq!(picks(&s.model, None, o, P2(2500.0, 0.0), 20.0, upright), []);
    let r = part(&s.model, o, 2930.0);
    assert!(matches!(r.face, Face::Solid(f) if f.form.to_string() == RAIL), "{r:?}");
    let d = dimension(&mut s, w, r);
    assert_eq!(values(&s.model, d), [2930.0]);
    run(&mut s, "family", json!({"name": "Hung", "parameter": {"name": "Width", "value": 1400}}));
    assert_eq!(values(&s.model, d), [3130.0]);
    run(&mut s, "modify", json!({"id": o, "flip_hand": true}));
    assert_eq!(values(&s.model, d), [1870.0]);
    let (again, _) = Model::read(&s.model.to_json().unwrap_or_default()).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(values(&again, d), [1870.0]);
}

#[test]
fn a_named_plane_is_taken_before_what_lies_on_it_and_any_other_plane_by_its_guid() {
    let mut s = Session::new();
    let (_, o) = walled(&mut s);
    // The plane named left stands 250 mm left of the middle; the other 60 right of it.
    assert_eq!(part(&s.model, o, 2250.0).face, Face::Named(crate::family::Reference::Left));
    assert!(matches!(part(&s.model, o, 2560.0).face, Face::Plane(g) if g.to_string() == MIDDLE));
    // Without a part under the pointer there is none, and a line the other way has none here.
    assert_eq!(picks(&s.model, None, o, P2(2700.0, 0.0), 20.0, Some((P2(0.0, 0.0), P2(0.0, 1.0)))), []);
}

#[test]
fn another_family_keeps_a_named_plane_and_loses_what_it_hasn_t_with_a_warning() {
    let mut s = Session::new();
    let (w, o) = walled(&mut s);
    let named = part(&s.model, o, 2250.0);
    let rail = part(&s.model, o, 2930.0);
    let both = [json!({"id": w, "face": "start"}), json!(named), json!(rail)];
    let chain = id(&run(&mut s, "dimension", json!({"refs": both, "at": [600, 900]})));
    let alone = dimension(&mut s, w, rail);
    assert_eq!(values(&s.model, chain), [2250.0, 680.0]);
    // One with a left of its own and no such rail.
    let mut other = window("Fixed", true);
    other["forms"] = json!([block(json!(-300), json!(300), json!(0), json!(1200))]);
    run(&mut s, "family", other);
    let said = run(&mut s, "modify", json!({"id": o, "family": "Fixed", "type": "A"}));
    let warning = said["warning"].to_string();
    assert!(warning.contains(&format!("dimension {chain}")) && warning.contains("lost that reference"), "{said}");
    assert!(warning.contains(&format!("dimension {alone}")) && warning.contains("is deleted"), "{said}");
    assert_eq!(values(&s.model, chain), [2250.0]);
    assert!(s.model.elements.get(alone).is_none());
    // In the command's step.
    run(&mut s, "undo", json!({}));
    assert_eq!((values(&s.model, chain), values(&s.model, alone)), (vec![2250.0, 680.0], vec![2930.0]));
}

/// A family of two boxes side by side, given with no ids, and one placed.
fn two_boxes(s: &mut Session) -> (Id, Id, Vec<Value>) {
    let boxes = vec![block(json!(-400), json!(-100), json!(0), json!(100)), block(json!(200), json!(450), json!(0), json!(100))];
    run(s, "family", json!({"name": "Pair", "types": {"A": {}}, "forms": boxes}));
    let w = run(s, "wall", json!({"points": [[0, 0], [0, 3000]]}))["ids"][0].as_u64().unwrap_or_default();
    let c = id(&run(s, "component", json!({"family": "Pair", "type": "A", "at": [2500, 1000]})));
    (w, c, boxes)
}

fn to_box(s: &mut Session, w: Id, c: Id, x: f64) -> Id {
    let found = picks(&s.model, None, c, P2(x, 1000.0), 20.0, Some((P2(0.0, 0.0), P2(0.0, 1.0))));
    let r = json!(found.first().unwrap_or_else(|| panic!("nothing at {x}")).0);
    id(&run(s, "dimension", json!({"refs": [{"id": w}, r], "at": [600, 500]})))
}

#[test]
fn a_form_taken_away_never_leaves_its_name_to_the_next() {
    let mut s = Session::new();
    let (w, c, boxes) = two_boxes(&mut s);
    let (first, second) = (to_box(&mut s, w, c, 2100.0), to_box(&mut s, w, c, 2700.0));
    assert_eq!((values(&s.model, first), values(&s.model, second)), (vec![2100.0], vec![2700.0]));
    // The list given again without the first: the second is still the second, and what measured the first goes.
    run(&mut s, "family", json!({"name": "Pair", "forms": [boxes[1]]}));
    assert_eq!(values(&s.model, second), [2700.0]);
    assert!(s.model.elements.get(first).is_none());
    // One put in before it takes nothing of it either.
    let new = block(json!(-900), json!(-800), json!(0), json!(100));
    run(&mut s, "family", json!({"name": "Pair", "forms": [new, boxes[1]]}));
    assert_eq!(values(&s.model, second), [2700.0]);
}

#[test]
fn a_side_taken_out_of_a_sketch_never_leaves_its_name_to_the_next() {
    let mut s = Session::new();
    let (w, c, mut boxes) = two_boxes(&mut s);
    // The second box's right side, its second line: the box cut to a triangle has a slant in its place.
    let right = to_box(&mut s, w, c, 2950.0);
    boxes[1]["profile"] = json!([[200, -20], [450, -20], [200, 20]]);
    run(&mut s, "family", json!({"name": "Pair", "forms": boxes}));
    assert!(s.model.elements.get(right).is_none(), "{:?}", s.model.elements.get(right));
}

#[test]
fn a_section_and_a_plan_see_a_part_as_the_line_each_sees_edge_on() {
    let mut s = Session::new();
    let (w, o) = walled(&mut s);
    let v = id(&run(&mut s, "section", json!({"start": [0, -1500], "end": [5000, -1500], "depth": 3000})));
    let view = Some(s.model.guid(v));
    // The rail's top stands 540 over the sill at 900: a line across, seen here and in no plan.
    let across = Some((P2(0.0, 0.0), P2(1.0, 0.0)));
    let found = picks(&s.model, view, o, P2(2700.0, 1440.0), 5.0, across);
    let (r, (a, b)) = *found.first().unwrap_or_else(|| panic!("no rail in the section"));
    assert!((a.1 - 1440.0).abs() < 1e-6 && (b.1 - 1440.0).abs() < 1e-6 && ((b.0 - a.0).abs() - 430.0).abs() < 1e-6, "{a:?} {b:?}");
    assert!(s.model.reference_line(&r).is_err());
    let d = id(&run(&mut s, "dimension", json!({"view": v, "refs": [{"id": w, "face": "bottom"}, r], "at": [4000, 500]})));
    assert_eq!(values(&s.model, d), [1440.0]);
    // Its side upright, the same face as in plan.
    let upright = Some((P2(0.0, 0.0), P2(0.0, 1.0)));
    let side = picks(&s.model, view, o, P2(2930.0, 1420.0), 5.0, upright);
    assert_eq!(side.first().map(|x| x.0), Some(part(&s.model, o, 2930.0)));
}

#[test]
fn a_component_s_planes_and_faces_are_measured_in_a_section() {
    let mut s = Session::new();
    let (_, c, _) = two_boxes(&mut s);
    let v = id(&run(&mut s, "section", json!({"start": [0, -500], "end": [5000, -500], "depth": 4000})));
    let guid = s.model.guid(v);
    let own = crate::drawing_plane::references(&s.model, guid, c);
    assert!(own.iter().any(|(r, l)| r.face == Face::Across && (l.0.0 - 2500.0).abs() < 1e-6), "{own:?}");
    let top = picks(&s.model, Some(guid), c, P2(2800.0, 100.0), 5.0, Some((P2(0.0, 0.0), P2(1.0, 0.0))));
    let level = s.model.levels()[0].0;
    let d = id(&run(&mut s, "dimension", json!({"view": v, "refs": [{"id": level}, top[0].0], "at": [4000, 50]})));
    assert_eq!(values(&s.model, d), [100.0]);
}

#[test]
fn a_painted_face_stays_on_its_form_when_the_form_is_moved_past_another() {
    let mut s = Session::new();
    let (_, c, boxes) = two_boxes(&mut s);
    run(&mut s, "material", json!({"name": "Red", "color": [200, 0, 0]}));
    let second = s.model.families["Pair"].forms[1].guid;
    run(&mut s, "paint", json!({"id": c, "form": second, "face": "end", "material": "Red"}));
    run(&mut s, "family", json!({"name": "Pair", "forms": [boxes[1], boxes[0]]}));
    assert_eq!(s.model.families["Pair"].forms[0].guid, second);
    // The first taken away, too, the paint is still the second's.
    run(&mut s, "family", json!({"name": "Pair", "forms": [boxes[1]]}));
    assert_eq!(s.model.families["Pair"].forms[0].guid, second);
    assert!(json!(s.model.elements.get(c)).to_string().contains("Red"));
}

#[test]
fn many_dimensions_losing_a_line_at_once_are_one_warning_with_their_ids() {
    let mut s = Session::new();
    let (w, o) = walled(&mut s);
    let rail = part(&s.model, o, 2930.0);
    let ids: Vec<Id> = (0..3).map(|_| dimension(&mut s, w, rail)).collect();
    run(&mut s, "family", json!({"name": "Hung", "forms": [block(json!(-300), json!(300), json!(0), json!(1200))]}));
    run(&mut s, "undo", json!({}));
    assert!(ids.iter().all(|d| values(&s.model, *d) == [2930.0]));
    let r = run(&mut s, "family", json!({"name": "Hung", "forms": [block(json!(-300), json!(300), json!(0), json!(1200))]}));
    let said = r["warning"].as_str().unwrap_or_default();
    assert!(said.starts_with("3 dimensions lost a line") && ids.iter().all(|d| said.contains(&d.to_string())), "{r}");
    assert_eq!(r["dimensions_lost"].as_array().map(Vec::len), Some(3));
}

/// A component, a wall west of it, and the GUID of its family's plane that is its Left.
fn named_plane(s: &mut Session) -> (Id, Id) {
    let mut f = window("Case", true);
    f["category"] = json!("furniture");
    f["ref_planes"][1]["guid"] = json!(SASH_LEFT);
    run(s, "family", f);
    let w = run(s, "wall", json!({"points": [[0, 0], [0, 3000]]}))["ids"][0].as_u64().unwrap_or_default();
    (w, id(&run(s, "component", json!({"family": "Case", "type": "A", "at": [2500, 1000]}))))
}

const SASH_LEFT: &str = "8d4b3c6f-5e70-4b92-8dce-3f4a5b6c7d8e";

fn faces(m: &Model, d: Id) -> Vec<Face> {
    match m.elements.get(d) {
        Some(Element::Dimension(dim)) => dim.refs.iter().map(|r| r.face).collect(),
        other => panic!("{d} is {other:?}"),
    }
}

#[test]
fn a_plane_with_a_side_s_name_is_held_one_way_whoever_names_it_and_from_an_older_file() {
    let mut s = Session::new();
    let (w, c) = named_plane(&mut s);
    let left = Face::Named(crate::family::Reference::Left);
    let by_guid = json!({"id": c, "face": {"plane": SASH_LEFT}});
    let by_name = json!({"id": c, "face": {"named": "left"}});
    let twice = json!({"refs": [{"id": w}, by_guid, by_name], "at": [600, 500]});
    let e = s.execute("dimension", &twice).err().unwrap_or_default();
    assert!(e.contains("twice"), "{e}");
    let d = id(&run(&mut s, "dimension", json!({"refs": [{"id": w}, by_guid], "at": [600, 500]})));
    assert_eq!((faces(&s.model, d)[1], values(&s.model, d)), (left, vec![2250.0]));
    // As a file of 47 has it, with a gap of its own on that line.
    let c_guid = s.model.guid(c);
    let mut file: Value = serde_json::from_str(&s.model.to_json().unwrap_or_default()).unwrap_or_default();
    file["format"] = json!(47);
    let key = d.to_string();
    let old = json!({"id": c_guid, "face": {"plane": SASH_LEFT}});
    let dim = file["elements"].as_object_mut().and_then(|e| e.get_mut(&key)).unwrap_or_else(|| panic!("no element {key}"));
    let dim = if dim.get("refs").is_some() {
        dim
    } else {
        dim.as_object_mut().and_then(|o| o.values_mut().find(|v| v.get("refs").is_some())).unwrap()
    };
    dim["refs"][1] = old.clone();
    dim["gaps"] = json!([{"of": old, "gap": 5.0}]);
    let (read, left_out) = Model::read(&file.to_string()).unwrap_or_else(|e| panic!("{e}"));
    assert!(left_out.is_empty(), "{left_out:?}");
    assert_eq!((faces(&read, d)[1], values(&read, d)), (left, vec![2250.0]));
    let Some(Element::Dimension(dim)) = read.elements.get(d) else { panic!("no dimension") };
    assert_eq!(dim.gaps.iter().map(|g| g.of).collect::<Vec<_>>(), [dim.refs[1]]);
}

#[test]
fn a_plane_given_another_name_is_still_the_plane_measured_to() {
    let mut s = Session::new();
    let (w, c) = named_plane(&mut s);
    let d = id(&run(&mut s, "dimension", json!({"refs": [{"id": w}, {"id": c, "face": {"named": "left"}}], "at": [600, 500]})));
    for (reference, want) in
        [("strong", None), ("right", Some(crate::family::Reference::Right)), ("left", Some(crate::family::Reference::Left))]
    {
        let r = run(
            &mut s,
            "family",
            json!({"name": "Case", "ref_planes": [
            {"guid": SASH_LEFT, "name": "Sash", "start": [-250, -500, 0], "end": [-250, 500, 0], "up": [0, 0, 1], "reference": reference}]}),
        );
        assert!(r.get("dimensions_lost").is_none(), "{reference}: {r}");
        let face = faces(&s.model, d)[1];
        assert!(want.map_or(matches!(face, Face::Plane(_)), |n| face == Face::Named(n)), "{reference}: {face:?}");
        assert_eq!(values(&s.model, d), [2250.0]);
    }
}
