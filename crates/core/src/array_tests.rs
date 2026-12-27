//! Arrays driven through commands, as a front end drives them: each kind and fit, the groups an array keeps and what a
//! change to one of them does, and the copies of an array without groups.

use serde_json::{Value, json};

use crate::array::{self, Fit, Kind};
use crate::engine::Session;
use crate::geom::P2;
use crate::groups::instance;
use crate::model::{Element, Id};

fn run(s: &mut Session, c: &str, p: Value) -> Value {
    s.execute(c, &p).unwrap_or_else(|e| panic!("{c} {p}: {e}"))
}

fn err(s: &mut Session, c: &str, p: Value) -> String {
    s.execute(c, &p).err().unwrap_or_else(|| panic!("{c} {p} was accepted"))
}

fn ids_of(v: &Value, key: &str) -> Vec<Id> {
    v[key].as_array().unwrap_or_else(|| panic!("no {key} in {v}")).iter().filter_map(Value::as_u64).collect()
}

fn id_of(v: &Value) -> Id {
    v["id"].as_u64().unwrap_or_else(|| panic!("no id in {v}"))
}

/// A column at the origin, on Level 1: what most tests array.
fn column() -> (Session, Id) {
    let mut s = Session::new();
    let c = run(&mut s, "column", json!({"at": [0, 0]}));
    (s, id_of(&c))
}

/// Where group `id`'s origin is, and its angle.
fn placed(s: &Session, id: Id) -> (P2, f64) {
    let x = s.model.elements.get(id).and_then(instance).unwrap_or_else(|| panic!("{id} is no group"));
    (x.placement.at, x.placement.angle)
}

fn columns(s: &Session) -> Vec<P2> {
    let mut at: Vec<P2> = s
        .model
        .elements
        .values()
        .filter_map(|e| match e {
            Element::Column(c) => Some(c.at),
            _ => None,
        })
        .collect();
    at.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
    at
}

fn near(a: P2, b: P2) -> bool {
    a.dist(b) < 0.01
}

fn the_array(s: &Session, id: Id) -> array::Array {
    array::get(&s.model, id).cloned().unwrap_or_else(|| panic!("{id} is no array"))
}

#[test]
fn a_linear_array_groups_the_selection_and_places_a_group_of_it_at_each_item() {
    let (mut s, col) = column();
    let r = run(&mut s, "array", json!({"ids": [col], "count": 4, "to": [1000, 0]}));
    let id = id_of(&r);
    let groups = ids_of(&r, "groups");
    assert_eq!(groups.len(), 4);
    // The first is the column, grouped where it stands; the others a metre apart.
    for (k, g) in groups.iter().enumerate() {
        let (at, angle) = placed(&s, *g);
        assert!(near(at, P2(1000.0 * k as f64, 0.0)), "item {k} at {at:?}");
        assert_eq!(angle, 0.0);
        assert_eq!(array::of_group(&s.model, *g), Some(id));
    }
    let at = columns(&s);
    assert_eq!(at.len(), 4);
    assert!(at.iter().zip([0.0, 1000.0, 2000.0, 3000.0]).all(|(p, x)| near(*p, P2(x, 0.0))), "{at:?}");
    assert_eq!(r["type"], "Model Group 1");
    // One undo takes the whole array back.
    run(&mut s, "undo", json!({}));
    assert_eq!(columns(&s).len(), 1);
    assert!(s.model.model_groups.is_empty());
}

#[test]
fn last_spreads_the_items_between_the_first_and_the_last_and_last_space_one_space_short() {
    let (mut s, col) = column();
    run(&mut s, "array", json!({"ids": [col], "count": 5, "fit": "last", "to": [4000, 0]}));
    assert!(columns(&s).iter().zip([0.0, 1000.0, 2000.0, 3000.0, 4000.0]).all(|(p, x)| near(*p, P2(x, 0.0))));
    let (mut s, col) = column();
    run(&mut s, "array", json!({"ids": [col], "count": 4, "fit": "last_space", "to": [4000, 0]}));
    assert!(columns(&s).iter().zip([0.0, 1000.0, 2000.0, 3000.0]).all(|(p, x)| near(*p, P2(x, 0.0))), "{:?}", columns(&s));
}

#[test]
fn a_new_count_keeps_the_spacing_or_the_last_item_as_the_fit_says() {
    let (mut s, col) = column();
    let id = id_of(&run(&mut s, "array", json!({"ids": [col], "count": 3, "to": [1000, 0]})));
    let r = run(&mut s, "edit_array", json!({"id": id, "count": 5}));
    assert_eq!(ids_of(&r, "groups").len(), 5);
    assert_eq!(columns(&s).last().copied().map(|p| p.0), Some(4000.0));
    // Fewer: those past the new end go, with their members.
    let r = run(&mut s, "edit_array", json!({"id": id, "count": 2}));
    assert_eq!(ids_of(&r, "deleted").len(), 3);
    assert_eq!(columns(&s).len(), 2);
    // With `last`, the last stays where it is and the items spread between.
    let (mut s, col) = column();
    let r = run(&mut s, "array", json!({"ids": [col], "count": 3, "fit": "last", "to": [2000, 0]}));
    // Any of its groups names it.
    let g = ids_of(&r, "groups")[1];
    run(&mut s, "edit_array", json!({"id": g, "count": 5}));
    assert!(columns(&s).iter().zip([0.0, 500.0, 1000.0, 1500.0, 2000.0]).all(|(p, x)| near(*p, P2(x, 0.0))), "{:?}", columns(&s));
}

#[test]
fn a_radial_array_turns_each_item_round_its_centre() {
    let (mut s, col) = column();
    let r = run(&mut s, "array", json!({"ids": [col], "kind": "radial", "count": 4, "fit": "last", "angle": 360, "centre": [0, -2000]}));
    let groups = ids_of(&r, "groups");
    // A whole turn with `last` spreads round it, none on the first: a quarter turn apart.
    let want = [(P2(0.0, 0.0), 0.0), (P2(-2000.0, -2000.0), 90.0), (P2(0.0, -4000.0), 180.0), (P2(2000.0, -2000.0), 270.0)];
    for (g, (at, angle)) in groups.iter().zip(want) {
        let (p, a) = placed(&s, *g);
        assert!(near(p, at) && (a - angle).abs() < 1e-6, "{g}: {p:?} {a} for {at:?} {angle}");
    }
    let r = run(&mut s, "edit_array", json!({"id": id_of(&r), "count": 6}));
    let (p, a) = placed(&s, ids_of(&r, "groups")[1]);
    assert!((a - 60.0).abs() < 1e-6, "{a}");
    assert!((p.dist(P2(0.0, -2000.0)) - 2000.0).abs() < 0.01);
}

#[test]
fn a_matrix_lays_items_in_rows_and_columns_and_keeps_each_by_its_place_when_they_change() {
    let (mut s, col) = column();
    let r = run(&mut s, "array", json!({"ids": [col], "kind": "matrix", "count": 3, "rows": 2, "to": [1000, 0], "to2": [0, 2000]}));
    let id = id_of(&r);
    assert_eq!(columns(&s).len(), 6);
    assert!(columns(&s).contains(&P2(2000.0, 2000.0)));
    // A new column keeps each item at its column and row: none moves.
    let before = the_array(&s, id).members;
    run(&mut s, "edit_array", json!({"id": id, "count": 4}));
    let a = the_array(&s, id);
    assert_eq!(a.members[0], before[0]);
    assert_eq!(a.members[2], before[2]);
    assert_eq!(a.members[4], before[3], "the second row's first item moved up a place, not off its place");
    assert_eq!(columns(&s).len(), 8);
    run(&mut s, "edit_array", json!({"id": id, "rows": 1}));
    assert_eq!(columns(&s).len(), 4);
    // Rows along the columns' way are refused.
    let e = err(&mut s, "edit_array", json!({"id": id, "rows": 3, "to2": [500, 0]}));
    assert!(e.contains("rows run the way its columns do"), "{e}");
}

#[test]
fn a_path_array_goes_along_a_wall_turned_with_it_or_not() {
    let (mut s, col) = column();
    // A half circle from the column round to the east.
    let w = run(&mut s, "wall", json!({"points": [[0, 0], [4000, 0]], "arc": -180}));
    let wall = ids_of(&w, "ids")[0];
    let r = run(&mut s, "array", json!({"ids": [col], "kind": "path", "count": 3, "fit": "last", "path_of": wall, "rotate": true}));
    let groups = ids_of(&r, "groups");
    let (mid, turn) = placed(&s, groups[1]);
    assert!(near(mid, P2(2000.0, 2000.0)), "{mid:?}");
    assert!((turn - 270.0).abs() < 0.5, "turned with the path at its top: {turn}");
    let (end, turn) = placed(&s, groups[2]);
    assert!(near(end, P2(4000.0, 0.0)), "{end:?}");
    assert!((turn - 180.0).abs() < 0.5, "{turn}");
    // Spaced by a length along it, too far is refused.
    let e = err(&mut s, "edit_array", json!({"id": id_of(&r), "fit": "second", "spacing": 5000}));
    assert!(e.contains("past the end of its path") && e.contains("2 fit"), "{e}");
}

#[test]
fn without_group_the_copies_are_plain_elements_and_elevate_raises_each() {
    let (mut s, col) = column();
    let r = run(&mut s, "array", json!({"ids": [col], "count": 3, "to": [0, 1500], "group": false}));
    assert_eq!(ids_of(&r, "ids").len(), 2);
    assert!(s.model.model_groups.is_empty());
    assert_eq!(columns(&s), [P2(0.0, 0.0), P2(0.0, 1500.0), P2(0.0, 3000.0)]);
    let (mut s, col) = column();
    let r = run(&mut s, "array", json!({"ids": [col], "kind": "elevate", "count": 3, "rise": 400, "group": false}));
    assert_eq!(column_offsets(&s, &ids_of(&r, "ids")), [400.0, 800.0]);
    // `rise` is elevate's alone: a linear array goes up by its `to`.
    let e = err(&mut s, "array", json!({"ids": [col], "count": 2, "to": [100, 0], "rise": 100}));
    assert!(e.contains("elevate's"), "{e}");
}

/// The base offsets of columns `ids`.
fn column_offsets(s: &Session, ids: &[Id]) -> Vec<f64> {
    ids.iter()
        .filter_map(|id| match s.model.elements.get(*id) {
            Some(Element::Column(c)) => Some(c.base_offset),
            _ => None,
        })
        .collect()
}

/// Every column's base offset, low to high.
fn all_offsets(s: &Session) -> Vec<f64> {
    let mut v: Vec<f64> = s
        .model
        .elements
        .values()
        .filter_map(|e| match e {
            Element::Column(c) => Some(c.base_offset),
            _ => None,
        })
        .collect();
    v.sort_by(f64::total_cmp);
    v
}

#[test]
fn moving_one_item_respaces_the_array_and_moving_all_moves_it() {
    let (mut s, col) = column();
    let r = run(&mut s, "array", json!({"ids": [col], "count": 4, "to": [1000, 0]}));
    let (id, groups) = (id_of(&r), ids_of(&r, "groups"));
    // The third item two metres further: twice as far apart.
    run(&mut s, "move", json!({"ids": [groups[2]], "by": [2000, 0]}));
    assert!(near(the_array(&s, id).to, P2(2000.0, 0.0)), "{:?}", the_array(&s, id).to);
    assert!(columns(&s).iter().zip([0.0, 2000.0, 4000.0, 6000.0]).all(|(p, x)| near(*p, P2(x, 0.0))), "{:?}", columns(&s));
    // All of them up: the array goes with them.
    run(&mut s, "move", json!({"ids": groups, "by": [0, 500]}));
    assert!(near(the_array(&s, id).at, P2(0.0, 500.0)));
    // Turned together, the array turns.
    run(&mut s, "rotate", json!({"ids": groups, "about": [0, 500], "angle": 90}));
    let a = the_array(&s, id);
    assert!(near(a.to, P2(0.0, 2000.0)), "{:?}", a.to);
    assert!((a.turn - 90.0).abs() < 1e-6);
    // The array itself moves its groups.
    run(&mut s, "move", json!({"ids": [id], "by": [100, 0]}));
    assert!(near(placed(&s, groups[3]).0, P2(100.0, 6500.0)), "{:?}", placed(&s, groups[3]).0);
}

#[test]
fn one_item_turned_alone_or_a_radial_item_moved_is_refused_saying_what_to_do() {
    let (mut s, col) = column();
    let r = run(&mut s, "array", json!({"ids": [col], "count": 3, "to": [1000, 0]}));
    let groups = ids_of(&r, "groups");
    let e = err(&mut s, "rotate", json!({"ids": [groups[1]], "about": [1000, 0], "angle": 30}));
    assert!(e.contains(array::APART) && e.contains("edit_array"), "{e}");
    let e = err(&mut s, "mirror", json!({"ids": groups, "axis": [[0, 1000], [10, 1000]]}));
    assert!(e.contains("dissolve"), "{e}");
    let (mut s, col) = column();
    let r = run(&mut s, "array", json!({"ids": [col], "kind": "radial", "count": 3, "angle": 45, "centre": [0, -1000]}));
    let e = err(&mut s, "move", json!({"ids": [ids_of(&r, "groups")[1]], "by": [100, 0]}));
    assert!(e.contains(array::APART), "{e}");
}

#[test]
fn a_group_deleted_or_ungrouped_leaves_its_place_and_two_gone_of_three_take_the_array() {
    let (mut s, col) = column();
    let r = run(&mut s, "array", json!({"ids": [col], "count": 4, "to": [1000, 0]}));
    let (id, groups) = (id_of(&r), ids_of(&r, "groups"));
    run(&mut s, "delete", json!({"ids": [groups[1]]}));
    let a = the_array(&s, id);
    assert!(a.members[1].is_nil());
    assert_eq!(columns(&s).len(), 3);
    // The place stays empty when it is respaced.
    run(&mut s, "edit_array", json!({"id": id, "to": [500, 0]}));
    assert_eq!(columns(&s), [P2(0.0, 0.0), P2(1000.0, 0.0), P2(1500.0, 0.0)]);
    run(&mut s, "ungroup", json!({"id": groups[2]}));
    assert!(the_array(&s, id).members[2].is_nil());
    // One left is no array: its group stays.
    run(&mut s, "delete", json!({"ids": [groups[3]]}));
    assert!(array::get(&s.model, id).is_none());
    assert!(s.model.elements.get(groups[0]).and_then(instance).is_some());
}

#[test]
fn edit_group_changes_every_item_and_dissolve_leaves_the_groups() {
    let (mut s, col) = column();
    let r = run(&mut s, "array", json!({"ids": [col], "count": 3, "to": [1000, 0]}));
    let (id, groups) = (id_of(&r), ids_of(&r, "groups"));
    // A second column added to the group in Edit Group: each item gets one.
    run(&mut s, "edit_group", json!({"id": groups[0]}));
    run(&mut s, "column", json!({"at": [0, 300]}));
    run(&mut s, "finish_group", json!({}));
    assert_eq!(columns(&s).len(), 6);
    assert_eq!(array::get(&s.model, id).map(|a| a.count), Some(3));
    let r = run(&mut s, "edit_array", json!({"id": id, "dissolve": true}));
    assert_eq!(ids_of(&r, "groups").len(), 3);
    assert!(array::get(&s.model, id).is_none());
    // Its groups move apart now.
    run(&mut s, "move", json!({"ids": [groups[1]], "by": [0, 5000]}));
}

#[test]
fn one_group_selected_is_arrayed_as_it_is_and_an_item_is_no_second_arrays() {
    let (mut s, col) = column();
    let g = id_of(&run(&mut s, "create_group", json!({"ids": [col], "name": "Pier"})));
    let r = run(&mut s, "array", json!({"ids": [g], "count": 2, "to": [0, 800]}));
    assert_eq!(r["type"], "Pier");
    assert_eq!(ids_of(&r, "groups")[0], g);
    let e = err(&mut s, "array", json!({"ids": [g], "count": 2, "to": [800, 0]}));
    assert!(e.contains("already"), "{e}");
    let e = err(&mut s, "copy", json!({"ids": [id_of(&r)], "by": [10, 0]}));
    assert!(e.contains("isn't copied"), "{e}");
}

#[test]
fn hostile_layouts_are_refused_before_anything_is_made() {
    let (mut s, col) = column();
    for p in [
        json!({"ids": [col], "count": 1, "to": [10, 0]}),
        json!({"ids": [col], "count": 1001, "to": [10, 0]}),
        json!({"ids": [col], "count": 3, "to": [0, 0]}),
        json!({"ids": [col], "count": 3}),
        json!({"ids": [col], "count": 3, "kind": "radial", "angle": 30}),
        json!({"ids": [col], "count": 3, "kind": "radial", "angle": 900, "centre": [0, 0]}),
        json!({"ids": [col], "count": 40, "kind": "matrix", "rows": 40, "to": [10, 0], "to2": [0, 10]}),
        json!({"ids": [col], "count": 3, "kind": "path", "spacing": 10}),
        json!({"ids": [col], "count": 3, "kind": "spiral", "to": [10, 0]}),
        json!({"ids": [col], "count": 3, "to": [1e300, 0]}),
        json!({"ids": [col], "count": 3, "to": [10, 0], "fit": "middle"}),
        json!({"ids": [col], "count": 3, "to": [10, 0], "wobble": true}),
    ] {
        err(&mut s, "array", p);
    }
    assert_eq!(columns(&s).len(), 1);
    assert!(s.model.model_groups.is_empty());
}

#[test]
fn an_array_round_trips_through_a_file_and_its_controls_show_its_count_and_grip() {
    let (mut s, col) = column();
    let id = id_of(&run(&mut s, "array", json!({"ids": [col], "count": 3, "fit": "last", "to": [2000, 0]})));
    let text = s.model.to_json().unwrap_or_else(|e| panic!("{e}"));
    let (back, left_out) = crate::model::Model::read(&text).unwrap_or_else(|e| panic!("{e}"));
    assert!(left_out.is_empty(), "{left_out:?}");
    assert_eq!(array::get(&back, id), array::get(&s.model, id));
    let c = array::controls(&s.model, id).unwrap_or_else(|| panic!("no controls"));
    assert_eq!(c.count, 3);
    assert_eq!(c.grip_item, 2);
    assert!(near(c.grip, P2(2000.0, 0.0)));
    assert!(c.count_at.0 > 2000.0);
    // Dragging the grip gives the layout `edit_array` takes.
    let (shown, p) = array::dragged(&s.model, id, P2(3000.0, 0.0)).unwrap_or_else(|| panic!("no drag"));
    assert!(near(shown.placement(2).0, P2(3000.0, 0.0)));
    assert_eq!(p["to"], json!([3000.0, 0.0]));
    run(&mut s, "edit_array", p);
    assert_eq!(columns(&s).last().copied(), Some(P2(3000.0, 0.0)));
    assert_eq!(the_array(&s, id).fit, Fit::Last);
    assert_eq!(the_array(&s, id).kind, Kind::Linear);
}

#[test]
fn a_detail_array_groups_lines_in_their_view() {
    let mut s = Session::new();
    let l = run(&mut s, "detail_line", json!({"start": [0, 0], "end": [500, 0]}));
    let line = l["id"].as_u64().or_else(|| ids_of(&l, "ids").first().copied()).unwrap_or_else(|| panic!("{l}"));
    let r = run(&mut s, "array", json!({"ids": [line], "kind": "radial", "count": 3, "angle": 90, "centre": [0, 0]}));
    let groups = ids_of(&r, "groups");
    assert_eq!(groups.len(), 3);
    assert!(the_array(&s, id_of(&r)).detail);
    let lines = s.model.elements.values().filter(|e| matches!(e, Element::DetailLine(_))).count();
    assert_eq!(lines, 3);
}

/// The openings of `s`: each one's offset along its wall, its sill and its mark, by offset.
fn openings(s: &Session) -> Vec<(f64, f64, String)> {
    let mut v: Vec<(f64, f64, String)> = s
        .model
        .elements
        .values()
        .filter_map(|e| match e {
            Element::Door(o) | Element::Window(o) => Some((o.offset, o.sill, o.mark.clone())),
            _ => None,
        })
        .collect();
    v.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
    v
}

#[test]
fn a_group_rises_by_its_offset_and_a_move_up_raises_it_with_its_members() {
    let (mut s, col) = column();
    let g = id_of(&run(&mut s, "create_group", json!({"ids": [col], "name": "Pier"})));
    run(&mut s, "move", json!({"ids": [g], "by": [0, 0, 500]}));
    let Some(Element::ModelGroup(x)) = s.model.elements.get(g) else { panic!("no group") };
    assert_eq!(x.offset, 500.0);
    assert_eq!(all_offsets(&s), [500.0]);
    // Placed again, its type keeps the column at the level: a second placed with no offset stands there.
    let r = run(&mut s, "model_group", json!({"type": "Pier", "at": [3000, 0], "offset": -200}));
    assert_eq!(all_offsets(&s), [-200.0, 500.0]);
    // Edit Group captures what it holds at its own height.
    run(&mut s, "edit_group", json!({"id": id_of(&r)}));
    run(&mut s, "finish_group", json!({}));
    assert_eq!(all_offsets(&s), [-200.0, 500.0]);
    // A copy up: a new group as far up.
    run(&mut s, "copy", json!({"ids": [g], "by": [0, 0, 1000]}));
    assert_eq!(all_offsets(&s), [-200.0, 500.0, 1500.0]);
    let e = err(&mut s, "model_group", json!({"type": "Pier", "at": [0, 0], "offset": 1e300}));
    assert!(e.contains("offset"), "{e}");
}

#[test]
fn an_array_goes_up_as_well_as_along_and_elevate_stacks_groups() {
    let (mut s, col) = column();
    let r = run(&mut s, "array", json!({"ids": [col], "count": 3, "to": [1000, 0, 500]}));
    let id = id_of(&r);
    assert_eq!(all_offsets(&s), [0.0, 500.0, 1000.0]);
    assert!(columns(&s).iter().zip([0.0, 1000.0, 2000.0]).all(|(p, x)| near(*p, P2(x, 0.0))));
    let a = the_array(&s, id);
    assert_eq!((a.up, a.places[2].z()), (500.0, 1000.0));
    // A new count keeps the rise between them.
    run(&mut s, "edit_array", json!({"id": id, "count": 4}));
    assert_eq!(all_offsets(&s), [0.0, 500.0, 1000.0, 1500.0]);
    // One item raised alone respaces them up.
    let groups = ids_of(&run(&mut s, "edit_array", json!({"id": id, "count": 4})), "groups");
    run(&mut s, "move", json!({"ids": [groups[1]], "by": [0, 0, 100]}));
    assert_eq!(the_array(&s, id).up, 600.0);
    assert_eq!(all_offsets(&s), [0.0, 600.0, 1200.0, 1800.0]);
    // All raised together: the array goes up with them.
    run(&mut s, "move", json!({"ids": groups, "by": [0, 0, 1000]}));
    assert_eq!(the_array(&s, id).rise, 1000.0);
    assert_eq!(all_offsets(&s), [1000.0, 1600.0, 2200.0, 2800.0]);
    // Elevate keeps groups now: each a storey higher.
    let (mut s, col) = column();
    let r = run(&mut s, "array", json!({"ids": [col], "kind": "elevate", "count": 3, "rise": 3000}));
    assert_eq!(ids_of(&r, "groups").len(), 3);
    assert_eq!(all_offsets(&s), [0.0, 3000.0, 6000.0]);
    // A matrix up a face: columns along, rows up.
    let (mut s, col) = column();
    run(&mut s, "array", json!({"ids": [col], "kind": "matrix", "count": 2, "rows": 2, "to": [1000, 0], "to2": [0, 0, 2000]}));
    assert_eq!(all_offsets(&s), [0.0, 0.0, 2000.0, 2000.0]);
    // A rise and a run the same way is no matrix.
    let e = err(&mut s, "array", json!({"ids": [col], "kind": "matrix", "count": 2, "rows": 2, "to": [0, 0, 100], "to2": [0, 0, 300]}));
    assert!(e.contains("rows run the way"), "{e}");
}

#[test]
fn a_radial_array_round_a_level_axis_swings_its_items_up_and_over_unturned() {
    let (mut s, col) = column();
    // Round the line east through [0, 0, 2000]: a quarter turn takes the column from under it to its north, level with it.
    let r =
        run(&mut s, "array", json!({"ids": [col], "kind": "radial", "count": 3, "angle": 90, "centre": [0, 0, 2000], "axis": [1, 0, 0]}));
    let groups = ids_of(&r, "groups");
    let (p, turn) = placed(&s, groups[1]);
    assert!(near(p, P2(0.0, 2000.0)), "{p:?}");
    assert_eq!(turn, 0.0, "nothing of a model leans or turns round a level axis");
    assert_eq!(all_offsets(&s), [0.0, 2000.0, 4000.0]);
    assert!(near(placed(&s, groups[2]).0, P2(0.0, 0.0)), "over the top: {:?}", placed(&s, groups[2]).0);
    // On its axis, every item would stand in one place.
    let (mut s, col) = column();
    let e = err(&mut s, "array", json!({"ids": [col], "kind": "radial", "count": 3, "angle": 90, "centre": [0, 0, 0], "axis": [1, 0, 0]}));
    assert!(e.contains("on its axis"), "{e}");
    // Pointing down, an upright axis turns clockwise.
    let r =
        run(&mut s, "array", json!({"ids": [col], "kind": "radial", "count": 2, "angle": 90, "centre": [0, -1000], "axis": [0, 0, -1]}));
    let (p, turn) = placed(&s, ids_of(&r, "groups")[1]);
    assert!(near(p, P2(1000.0, -1000.0)) && (turn - 270.0).abs() < 1e-6, "{p:?} {turn}");
    for bad in [json!([0, 0, 0]), json!([1, "x", 0]), json!([0, 1])] {
        err(&mut s, "array", json!({"ids": [col], "kind": "radial", "count": 2, "angle": 90, "centre": [0, 0, 100], "axis": bad}));
    }
    let e = err(&mut s, "array", json!({"ids": [col], "count": 2, "to": [100, 0], "axis": [1, 0, 0]}));
    assert!(e.contains("only a radial"), "{e}");
}

/// A wall 10 m along x and 9 m tall, and a door on it 1 m from its start.
fn wall_with_door() -> (Session, Id, Id) {
    let mut s = Session::new();
    let w = run(&mut s, "wall", json!({"points": [[0, 0], [10000, 0]], "height": 9000}));
    let wall = ids_of(&w, "ids")[0];
    let d = run(&mut s, "door", json!({"wall": wall, "offset": 1000}));
    (s, wall, id_of(&d))
}

#[test]
fn a_door_arrays_along_its_wall_and_a_change_to_one_is_a_change_to_all() {
    let (mut s, wall, door) = wall_with_door();
    let r = run(&mut s, "array", json!({"ids": [door], "count": 4, "to": [1500, 0]}));
    let (id, items) = (id_of(&r), ids_of(&r, "items"));
    assert_eq!(items.len(), 4);
    assert_eq!(the_array(&s, id).host, Some(s.model.guid(wall)));
    let o = openings(&s);
    assert_eq!(o.iter().map(|x| x.0).collect::<Vec<_>>(), [1000.0, 2500.0, 4000.0, 5500.0]);
    let marks: std::collections::BTreeSet<&String> = o.iter().map(|x| &x.2).collect();
    assert_eq!(marks.len(), 4, "each a mark of its own: {o:?}");
    // A wider door type given to one: every item takes it.
    run(&mut s, "type", json!({"category": "door", "name": "Wide 1200", "width": 1200, "height": 2100}));
    run(&mut s, "modify", json!({"id": items[2], "type": "Wide 1200"}));
    let types: Vec<String> = s
        .model
        .elements
        .values()
        .filter_map(|e| match e {
            Element::Door(o) => Some(o.type_name.clone()),
            _ => None,
        })
        .collect();
    assert!(types.iter().all(|t| t == "Wide 1200"), "{types:?}");
    // The second moved along the wall: they respace about the first.
    run(&mut s, "move", json!({"ids": [items[1]], "by": [500, 0]}));
    assert_eq!(openings(&s).iter().map(|x| x.0).collect::<Vec<_>>(), [1000.0, 3000.0, 5000.0, 7000.0]);
    // The wall moved: the doors go with it, and stay where the array keeps them along it.
    run(&mut s, "move", json!({"ids": [wall], "by": [0, 3000]}));
    assert_eq!(openings(&s).iter().map(|x| x.0).collect::<Vec<_>>(), [1000.0, 3000.0, 5000.0, 7000.0]);
    let c = array::controls(&s.model, id).unwrap_or_else(|| panic!("no controls"));
    assert!(near(c.origins[1], P2(3000.0, 3000.0)), "{:?}", c.origins);
    // More than the wall holds is refused, saying how many fit.
    let e = err(&mut s, "edit_array", json!({"id": id, "count": 6}));
    assert!(e.contains("past the end of the wall") && e.contains("5 fit"), "{e}");
    // Fewer: the last deleted. One left after a delete is no array.
    run(&mut s, "edit_array", json!({"id": id, "count": 2}));
    assert_eq!(openings(&s).len(), 2);
    run(&mut s, "delete", json!({"ids": [items[1]]}));
    assert!(array::get(&s.model, id).is_none());
    // Deleting the wall takes its doors and the array with them.
    let (mut s, wall, door) = wall_with_door();
    let id = id_of(&run(&mut s, "array", json!({"ids": [door], "count": 3, "to": [2000, 0]})));
    run(&mut s, "delete", json!({"ids": [wall]}));
    assert!(array::get(&s.model, id).is_none() && openings(&s).is_empty());
    // A door's array is linear or a matrix.
    let (mut s, _, door) = wall_with_door();
    let e = err(&mut s, "array", json!({"ids": [door], "kind": "radial", "count": 3, "angle": 30, "centre": [0, 0]}));
    assert!(e.contains("along its wall"), "{e}");
    // Without a group, plain doors along the wall.
    let r = run(&mut s, "array", json!({"ids": [door], "count": 3, "to": [2000, 0], "group": false}));
    assert_eq!(ids_of(&r, "ids").len(), 2);
    assert!(s.model.lookup().rare("array").next().is_none());
    assert_eq!(openings(&s).iter().map(|x| x.0).collect::<Vec<_>>(), [1000.0, 3000.0, 5000.0]);
}

#[test]
fn a_window_matrix_climbs_a_tall_wall_row_over_row() {
    let mut s = Session::new();
    let w = run(&mut s, "wall", json!({"points": [[0, 0], [10000, 0]], "height": 9000}));
    let wall = ids_of(&w, "ids")[0];
    let win = id_of(&run(&mut s, "window", json!({"wall": wall, "offset": 1500})));
    let sill = openings(&s)[0].1;
    run(&mut s, "array", json!({"ids": [win], "kind": "matrix", "count": 3, "rows": 2, "to": [2500, 0], "to2": [0, 0, 3000]}));
    let o = openings(&s);
    assert_eq!(o.len(), 6);
    assert_eq!(o.iter().filter(|x| x.1 == sill + 3000.0).count(), 3, "{o:?}");
    // Rows past the wall's top are refused by the model, as any window over its wall is.
    let mut s2 = Session::new();
    let w = run(&mut s2, "wall", json!({"points": [[0, 0], [10000, 0]], "height": 3000}));
    let win = id_of(&run(&mut s2, "window", json!({"wall": ids_of(&w, "ids")[0], "offset": 1500})));
    let e = err(&mut s2, "array", json!({"ids": [win], "kind": "elevate", "count": 3, "rise": 3000}));
    assert!(e.contains("top"), "{e}");
    assert_eq!(openings(&s2).len(), 1);
}

#[test]
fn items_that_run_out_of_their_path_or_their_turn_are_refused_saying_how_many_fit() {
    let (mut s, col) = column();
    let w = run(&mut s, "wall", json!({"points": [[0, 0], [5000, 0]]}));
    let wall = ids_of(&w, "ids")[0];
    let e = err(&mut s, "array", json!({"ids": [col], "kind": "path", "path_of": wall, "count": 8, "spacing": 1000}));
    assert!(e.contains("past the end of its path") && e.contains("6 fit") && e.contains("714.3 mm or less"), "{e}");
    let a = array::Array {
        kind: Kind::Path,
        count: 8,
        spacing: 1000.0,
        path: Some(crate::curves::Fields::of(&crate::curves::Curve::line(P2(0.0, 0.0), P2(5000.0, 0.0)))),
        ..array::Array::default()
    };
    assert_eq!(a.most(None), Some(6));
    // Round past a whole turn.
    let e = err(&mut s, "array", json!({"ids": [col], "kind": "radial", "count": 6, "angle": 90, "centre": [0, -1000]}));
    assert!(e.contains("past a whole turn") && e.contains("4 fit"), "{e}");
    // Spread to the last, they fit.
    run(&mut s, "array", json!({"ids": [col], "kind": "path", "path_of": wall, "count": 8, "fit": "last"}));
    assert_eq!(columns(&s).len(), 8);
    // A count made too big afterwards is refused the same way, and nothing changes.
    let id = array::of_group(&s.model, crate::groups::group_of(&s.model, col).unwrap_or_default()).unwrap_or_default();
    run(&mut s, "edit_array", json!({"id": id, "fit": "second", "spacing": 500}));
    let e = err(&mut s, "edit_array", json!({"id": id, "count": 12}));
    assert!(e.contains("11 fit"), "{e}");
    assert_eq!(columns(&s).len(), 8);
}

#[test]
fn a_path_of_several_lines_meeting_end_to_end_is_joined_and_a_spline_is_followed_alone() {
    let (mut s, col) = column();
    let line = |s: &mut Session, a: [i64; 2], b: [i64; 2]| {
        let r = run(s, "detail_line", json!({"start": a, "end": b}));
        r["id"].as_u64().or_else(|| ids_of(&r, "ids").first().copied()).unwrap_or_else(|| panic!("{r}"))
    };
    let (l1, l2) = (line(&mut s, [0, 0], [2000, 0]), line(&mut s, [2000, 0], [2000, 2000]));
    run(&mut s, "array", json!({"ids": [col], "kind": "path", "path_of": [l2, l1], "count": 5, "fit": "last"}));
    let at = columns(&s);
    assert!(at.contains(&P2(2000.0, 0.0)) && at.contains(&P2(2000.0, 2000.0)) && at.contains(&P2(1000.0, 0.0)), "{at:?}");
    // A spline drawn as a detail line.
    let (mut s, col) = column();
    let r = run(&mut s, "detail_line", json!({"control": [[0, 0], [1000, 2000], [3000, -1000], [4000, 0]]}));
    let spline = r["id"].as_u64().or_else(|| ids_of(&r, "ids").first().copied()).unwrap_or_else(|| panic!("{r}"));
    let r = run(&mut s, "array", json!({"ids": [col], "kind": "path", "path_of": spline, "count": 4, "fit": "last", "rotate": true}));
    let groups = ids_of(&r, "groups");
    assert!(near(placed(&s, groups[3]).0, P2(4000.0, 0.0)), "{:?}", placed(&s, groups[3]).0);
    // Lines that don't meet make no path.
    let (mut s, col) = column();
    let (a, b) = (line(&mut s, [0, 0], [1000, 0]), line(&mut s, [5000, 0], [6000, 0]));
    let e = err(&mut s, "array", json!({"ids": [col], "kind": "path", "path_of": [a, b], "count": 3, "fit": "last"}));
    assert!(e.contains("end to end"), "{e}");
    let e = err(&mut s, "array", json!({"ids": [col], "kind": "path", "path_of": [], "count": 3, "fit": "last"}));
    assert!(e.contains("at least one"), "{e}");
}

#[test]
fn an_array_keeps_its_places_so_its_paths_line_moved_or_deleted_leaves_it_standing() {
    let (mut s, col) = column();
    let w = run(&mut s, "wall", json!({"points": [[0, 0], [4000, 0]], "arc": -180}));
    let wall = ids_of(&w, "ids")[0];
    let r = run(&mut s, "array", json!({"ids": [col], "kind": "path", "path_of": wall, "count": 3, "fit": "last", "rotate": true}));
    let id = id_of(&r);
    let kept = the_array(&s, id).places.clone();
    assert_eq!(kept.len(), 3);
    assert_eq!(kept, the_array(&s, id).laid_out(), "kept as laid out");
    let at = columns(&s);
    run(&mut s, "move", json!({"ids": [wall], "by": [0, 5000]}));
    assert_eq!(columns(&s), at, "the path is the array's own, copied from the wall");
    run(&mut s, "delete", json!({"ids": [wall]}));
    assert_eq!(columns(&s), at);
    assert_eq!(the_array(&s, id).places, kept);
    // A file whose places are short is refused by the check: the array keeps one for each item.
    let mut text: Value = serde_json::from_str(&s.model.to_json().unwrap_or_else(|e| panic!("{e}"))).unwrap_or_else(|e| panic!("{e}"));
    fn short(v: &mut Value) -> bool {
        match v {
            Value::Object(o) if o.get("places").is_some_and(Value::is_array) => {
                o.get_mut("places").and_then(Value::as_array_mut).map(Vec::pop).is_some()
            }
            Value::Object(o) => o.values_mut().any(short),
            Value::Array(a) => a.iter_mut().any(short),
            _ => false,
        }
    }
    assert!(short(&mut text), "no array's places in the file");
    let (back, _) = crate::model::Model::read(&text.to_string()).unwrap_or_else(|e| panic!("{e}"));
    let e = back.check().err().unwrap_or_else(|| panic!("a short array passed the check"));
    assert!(e.contains("places"), "{e}");
}

#[test]
fn text_and_annotation_symbols_array_as_detail_groups_in_their_view() {
    let mut s = Session::new();
    let note = id_of(&run(&mut s, "text", json!({"text": "A", "at": [0, 0]})));
    let r = run(&mut s, "array", json!({"ids": [note], "count": 3, "to": [0, 1000]}));
    assert!(the_array(&s, id_of(&r)).detail);
    let notes: Vec<P2> = s
        .model
        .elements
        .values()
        .filter_map(|e| match e {
            Element::Text(n) => Some(n.at),
            _ => None,
        })
        .collect();
    assert_eq!(notes.len(), 3);
    assert!(notes.iter().any(|p| near(*p, P2(0.0, 2000.0))), "{notes:?}");
    // A detail array lies flat in its view.
    let other = id_of(&run(&mut s, "text", json!({"text": "B", "at": [9000, 0]})));
    let e = err(&mut s, "array", json!({"ids": [other], "count": 3, "to": [0, 1000, 300]}));
    assert!(e.contains("flat"), "{e}");
    // An annotation symbol, too.
    let family = crate::family::Family {
        category: crate::family::Category::Annotation,
        types: std::collections::BTreeMap::from([("Standard".to_string(), std::collections::BTreeMap::new())]),
        ..crate::family::Family::default()
    };
    s.model_mut().families.insert("Mark".into(), family);
    let sym = id_of(&run(&mut s, "annotation", json!({"family": "Mark", "view": "Level 1", "at": [5000, 0]})));
    let r = run(&mut s, "array", json!({"ids": [sym], "kind": "radial", "count": 4, "fit": "last", "angle": 360, "centre": [5000, -1000]}));
    assert_eq!(ids_of(&r, "groups").len(), 4);
    let syms = s.model.elements.values().filter(|e| matches!(e, Element::Annotation(_))).count();
    assert_eq!(syms, 4);
}

#[test]
fn malicious_edits_of_an_array_or_its_groups_are_refused_or_leave_it_whole() {
    let (mut s, col) = column();
    let r = run(&mut s, "array", json!({"ids": [col], "count": 3, "to": [1000, 0]}));
    let (id, groups) = (id_of(&r), ids_of(&r, "groups"));
    // A group given a type its members aren't: refused, the array whole.
    let lone = id_of(&run(&mut s, "column", json!({"at": [0, 9000]})));
    run(&mut s, "create_group", json!({"ids": [lone], "name": "Other"}));
    let whole = the_array(&s, id);
    err(&mut s, "modify", json!({"id": groups[2], "type": "Other"}));
    assert_eq!(the_array(&s, id), whole);
    // Editing a member from outside Edit Group is the group's conflict, not the array's.
    let member = crate::groups::members(&s.model, groups[1])[0];
    let e = err(&mut s, "move", json!({"ids": [member], "by": [10, 0]}));
    assert!(crate::groups::is_conflict(&e) || e.contains("group"), "{e}");
    // An item's group in Edit Group, moved inside: every item's member moves with it, the array stays.
    run(&mut s, "edit_group", json!({"id": groups[0]}));
    let inside = crate::groups::members(&s.model, groups[0])[0];
    run(&mut s, "move", json!({"ids": [inside], "by": [0, 250]}));
    run(&mut s, "finish_group", json!({}));
    assert!(columns(&s).iter().filter(|p| p.1 == 250.0).count() >= 2, "{:?}", columns(&s));
    assert_eq!(the_array(&s, id).count, 3);
    // Hostile edits of the array change nothing.
    let before = the_array(&s, id);
    for p in [
        json!({"id": id, "count": 1e300}),
        json!({"id": id, "count": -3}),
        json!({"id": id, "to": [f64::MAX, 0]}),
        json!({"id": id, "to": [0, 0, 0]}),
        json!({"id": id, "to": [1, 2, 3, 4]}),
        json!({"id": id, "axis": [1, 0, 0]}),
        json!({"id": id, "rows": 2}),
        json!({"id": id, "path_of": id}),
        json!({"id": id, "places": []}),
        json!({"id": id, "members": []}),
        json!({"id": col, "count": 4}),
    ] {
        err(&mut s, "edit_array", p);
    }
    assert_eq!(the_array(&s, id), before);
    // The array's own element moved by a hand that isn't the array's: refused for a door's, followed for groups'.
    run(&mut s, "move", json!({"ids": [id], "by": [0, 100]}));
    assert!(near(the_array(&s, id).at, P2(0.0, 100.0)));
    // Two arrays can't share an item, even in a file.
    let (mut s, col) = column();
    let id = id_of(&run(&mut s, "array", json!({"ids": [col], "count": 2, "to": [1000, 0]})));
    let mut twin = the_array(&s, id);
    twin.members.swap(0, 1);
    s.model_mut().insert(Element::Array(twin));
    let e = s.model.check().err().unwrap_or_else(|| panic!("a shared item passed"));
    assert!(e.contains("too"), "{e}");
}

/// Two columns in `base`, one kept in an array of three groups along x; the payloads that make, change and dissolve
/// arrays of each kind with their real keys, and with what is wrong in each.
pub(crate) fn sweep_payloads(base: &mut Session) -> Vec<(&'static str, Value)> {
    // On a base of several levels a column answers with its `ids`.
    let first = |v: Value| v["id"].as_u64().or_else(|| v["ids"][0].as_u64()).unwrap_or_else(|| panic!("nothing made: {v}"));
    let one = first(run(base, "column", json!({"at": [20000, 20000]})));
    let made = run(base, "array", json!({"ids": [one], "count": 3, "to": [1000, 0]}));
    let (array, item) = (id_of(&made), ids_of(&made, "groups")[1]);
    let other = first(run(base, "column", json!({"at": [20000, 25000]})));
    let wall = first(run(base, "wall", json!({"points": [[18000, 27000], [26000, 27000]]})));
    let door = first(run(base, "door", json!({"wall": wall, "offset": 1000})));
    vec![
        ("array", json!({"ids": [other], "count": 4, "to": [0, 1000], "fit": "last"})),
        ("array", json!({"ids": [other], "kind": "radial", "count": 6, "centre": [20000, 23000], "angle": 360, "fit": "last"})),
        ("array", json!({"ids": [other], "kind": "matrix", "count": 2, "rows": 3, "to": [800, 0], "to2": [0, 800]})),
        ("array", json!({"ids": [other], "kind": "path", "path_of": wall, "count": 3, "rotate": true})),
        ("array", json!({"ids": [other], "kind": "elevate", "count": 3, "rise": 3000})),
        ("array", json!({"ids": [other], "count": 3, "to": [500, 0], "group": false})),
        ("edit_array", json!({"id": array, "count": 5})),
        ("edit_array", json!({"id": item, "fit": "last_space", "to": [3000, 0]})),
        ("edit_array", json!({"id": array, "dissolve": true})),
        ("move", json!({"ids": [item], "by": [100, 0]})),
        ("rotate", json!({"ids": [item], "about": [20000, 20000], "angle": 30})),
        // And with what is wrong in each.
        ("array", json!({"ids": [other], "kind": "matrix", "count": 1e300, "rows": -1, "to": [1e300, 0], "to2": [0, 0]})),
        ("array", json!({"ids": [other], "kind": "radial", "count": 1000, "centre": [20000, 25000], "angle": -1e-300})),
        ("array", json!({"ids": [other], "kind": "path", "path_of": other, "count": 1000, "spacing": 1e-9})),
        ("array", json!({"ids": [other], "kind": "path", "path": {"points": [[0, 0]]}, "count": 3})),
        ("array", json!({"ids": [other], "kind": "elevate", "count": 1000, "rise": 1e300, "group": true})),
        ("array", json!({"ids": [item], "count": 2, "to": [1, 0]})),
        ("array", json!({"ids": [array], "count": 2, "to": [1000, 0]})),
        ("array", json!({"ids": [], "kind": "spiral", "fit": "first", "count": "x"})),
        ("edit_array", json!({"id": array, "count": 0, "rows": 4, "dissolve": "x"})),
        ("edit_array", json!({"id": other, "count": 3})),
        ("edit_array", json!({"id": array, "angle": 1e300, "path_of": array, "centre": "x"})),
        ("mirror", json!({"ids": [item], "axis": [[0, 0], [0, 1]]})),
        ("mirror", json!({"ids": [array], "axis": [[0, 0], [0, 1]]})),
        // In space: up as well as along, round a level axis, a door along its wall.
        ("array", json!({"ids": [other], "count": 3, "to": [500, 0, 400]})),
        ("array", json!({"ids": [other], "kind": "radial", "count": 3, "angle": 60, "centre": [20000, 25000, 2000], "axis": [0, 1, 0]})),
        ("array", json!({"ids": [door], "count": 3, "to": [1500, 0]})),
        ("array", json!({"ids": [door], "kind": "matrix", "count": 2, "rows": 2, "to": [1500, 0], "to2": [0, 0, 1e300]})),
        ("array", json!({"ids": [door], "count": 50, "to": [1500, 0]})),
        ("array", json!({"ids": [other], "kind": "path", "path_of": [wall, wall], "count": 3, "fit": "last"})),
        ("array", json!({"ids": [other], "kind": "radial", "count": 3, "angle": 60, "centre": [0, 0, 0], "axis": [1e-300, 0, 0]})),
        ("edit_array", json!({"id": array, "to": [1000, 0, 1e300], "axis": [0, 0, 1]})),
        ("move", json!({"ids": [item], "by": [0, 0, 300]})),
    ]
}
