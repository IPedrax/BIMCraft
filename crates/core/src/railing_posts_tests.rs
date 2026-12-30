//! Railing types with more than one kind of post: a bigger newel at a stair's foot, others at its landings, each at the places it
//! has to itself, and the usual one everywhere else.

use serde_json::{Value, json};

use crate::engine::Session;
use crate::geom::P2;
use crate::model::{Element, Model, PostStand, RailingPartKind};
use crate::railings::{self, Part, Piece};

fn run(s: &mut Session, id: &str, p: Value) -> Value {
    s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"))
}

/// Railing type `T` of `posts` and a baluster every 100.
fn typed(posts: &[Value]) -> Value {
    let mut all = posts.to_vec();
    all.push(json!({"name": "Bar", "kind": "baluster", "width": 20, "spacing": 100, "top": "Top"}));
    json!({"category": "railing", "name": "T", "rails": [{"name": "Top", "width": 60, "depth": 40, "height": 900}], "posts": all})
}

fn usual() -> Value {
    json!({"name": "Newel", "width": 90, "top": "Top"})
}

fn starting() -> Value {
    json!({"name": "Starting Newel", "width": 150, "top": "Top", "top_offset": 200, "stands": ["start"]})
}

fn parts(s: &Session, id: u64) -> Vec<Part> {
    let Some(Element::Railing(rl)) = s.model.elements.get(id) else { panic!("no railing {id}") };
    railings::parts(&s.model, rl)
}

fn railing(s: &mut Session, p: Value) -> u64 {
    run(s, "railing", p)["ids"][0].as_u64().unwrap()
}

/// Every post of railing `id` in the order its parts come: its kind, its middle, its bottom and its top.
fn posts(s: &Session, id: u64, kind: RailingPartKind) -> Vec<(String, P2, f64, f64)> {
    let of = parts(s, id).into_iter().filter(|p| p.at.kind == kind);
    of.map(|p| {
        let Piece::Prism(ring, low, high) = &p.piece else { panic!("{:?}", p.piece) };
        (p.at.name.clone(), crate::geom::centroid(ring), low.z, high.z)
    })
    .collect()
}

/// The posts along x, rounded.
fn along(s: &Session, id: u64) -> Vec<(String, i64)> {
    let mut at: Vec<(String, i64)> = posts(s, id, RailingPartKind::Post).into_iter().map(|(n, p, ..)| (n, p.0.round() as i64)).collect();
    at.sort_by_key(|x| x.1);
    at
}

fn named(want: &[(&str, i64)]) -> Vec<(String, i64)> {
    want.iter().map(|(n, x)| (n.to_string(), *x)).collect()
}

#[test]
fn a_bigger_newel_stands_at_the_start_and_the_usual_ones_everywhere_else() {
    let mut s = Session::new();
    let mut between = usual();
    between["spacing"] = json!(1000);
    run(&mut s, "type", typed(&[between.clone(), starting()]));
    let id = railing(&mut s, json!({"path": [[0, 0], [3000, 0]], "type": "T"}));
    assert_eq!(along(&s, id), named(&[("Starting Newel", 0), ("Newel", 1000), ("Newel", 2000), ("Newel", 3000)]));
    let top = |name: &str| posts(&s, id, RailingPartKind::Post).into_iter().find(|p| p.0 == name).unwrap().3;
    assert_eq!((top("Starting Newel"), top("Newel")), (1060.0, 860.0));
    // The balusters are clear of the bigger one's face.
    let first = posts(&s, id, RailingPartKind::Baluster).iter().map(|b| b.1.0).fold(f64::MAX, f64::min);
    assert!(first > 75.0 + 10.0, "{first}");
    // Listed first, it is the same: the usual post is the one with no places of its own. So is one where the usual has no ends.
    run(&mut s, "type", typed(&[starting(), between.clone()]));
    assert_eq!(along(&s, id).len(), 4);
    between["skip_ends"] = json!(true);
    run(&mut s, "type", typed(&[between, starting()]));
    assert_eq!(along(&s, id)[0].0, "Starting Newel");
    // Saved and read again, it is as it was.
    let (m, left_out) = Model::read(&s.model.to_json().unwrap()).unwrap();
    assert!(left_out.is_empty(), "{left_out:?}");
    assert_eq!(m.types.railing["T"], s.model.types.railing["T"]);
}

#[test]
fn corners_and_the_end_have_their_own_too() {
    let mut s = Session::new();
    let corner = json!({"name": "Corner", "width": 120, "stands": ["corners"]});
    let last = json!({"name": "Last", "width": 60, "stands": ["end"]});
    run(&mut s, "type", typed(&[usual(), corner, last]));
    let id = railing(&mut s, json!({"path": [[0, 0], [2000, 0], [2000, 1500]], "type": "T"}));
    let at: Vec<(String, P2)> = posts(&s, id, RailingPartKind::Post).into_iter().map(|(n, p, ..)| (n, p)).collect();
    let where_is = |n: &str| at.iter().filter(|x| x.0 == n).map(|x| x.1).collect::<Vec<_>>();
    assert_eq!(at.len(), 3, "{at:?}");
    for (n, p) in [("Newel", P2(0.0, 0.0)), ("Corner", P2(2000.0, 0.0)), ("Last", P2(2000.0, 1500.0))] {
        assert!(where_is(n).len() == 1 && where_is(n)[0].dist(p) < 0.01, "{n}: {at:?}");
    }
}

#[test]
fn a_starting_newel_alone_leaves_the_balusters_the_whole_railing() {
    let mut s = Session::new();
    run(&mut s, "type", typed(&[starting()]));
    let id = railing(&mut s, json!({"path": [[0, 0], [2000, 0], [2000, 1000]], "type": "T"}));
    assert_eq!(posts(&s, id, RailingPartKind::Post).len(), 1);
    let bars: Vec<P2> = posts(&s, id, RailingPartKind::Baluster).into_iter().map(|b| b.1).collect();
    for end in [P2(2000.0, 0.0), P2(2000.0, 1000.0)] {
        assert_eq!(bars.iter().filter(|b| b.dist(end) < 0.01).count(), 1, "one at {end:?}: {bars:?}");
    }
    assert!(bars.iter().all(|b| b.dist(P2(0.0, 0.0)) > 85.0), "none in the newel");
    assert!(bars.len() > 28, "{}", bars.len());
}

/// A stair of two flights with a landing between them, straight on.
fn landed(s: &mut Session) -> u64 {
    run(s, "stair", json!({"start": [0, 0], "angle": 0, "width": 1000, "landings": [{"at": 8, "turn": 0}]}))["id"].as_u64().unwrap()
}

#[test]
fn a_stair_s_starting_newel_stands_on_the_floor_and_its_landings_have_their_own() {
    let mut s = Session::new();
    let landing = json!({"name": "Landing Newel", "width": 110, "top": "Top", "stands": ["landings"]});
    run(&mut s, "type", typed(&[usual(), landing, starting()]));
    let host = landed(&mut s);
    let id = railing(&mut s, json!({"host": host, "side": "left", "type": "T"}));
    let names: Vec<String> = along(&s, id).into_iter().map(|x| x.0).collect();
    assert_eq!(names, ["Starting Newel", "Landing Newel", "Landing Newel", "Newel"]);
    let foot = |s: &Session| posts(s, id, RailingPartKind::Post).into_iter().find(|p| p.0 == "Starting Newel").unwrap();
    let (_, at, low, _) = foot(&s);
    assert!(low.abs() < 0.01, "on the floor: {low}");
    // Its back to the first riser: half of its own 150 before it, not of the usual 90.
    let riser = {
        run(&mut s, "modify", json!({"id": id, "newel_seat": "tread"}));
        foot(&s).1
    };
    assert!((riser.0 - at.0 - 75.0).abs() < 0.01, "{at:?} {riser:?}");
}

#[test]
fn two_kinds_that_would_run_into_each_other_leave_one() {
    let mut s = Session::new();
    let corner = json!({"name": "Corner", "width": 120, "stands": ["corners"]});
    run(&mut s, "type", typed(&[usual(), corner, starting()]));
    // The corner is 100 from the start: under both.
    let id = railing(&mut s, json!({"path": [[0, 0], [100, 0], [100, 2000]], "type": "T"}));
    let names: Vec<String> = posts(&s, id, RailingPartKind::Post).into_iter().map(|p| p.0).collect();
    assert_eq!(names.len(), 2, "{names:?}");
    assert!(!names.contains(&"Corner".to_string()), "the one at the start stays: {names:?}");
}

#[test]
fn the_usual_post_keeps_its_ends_where_another_kind_would_stand_in_it() {
    let mut s = Session::new();
    let corner = json!({"name": "Corner", "width": 120, "stands": ["corners"]});
    run(&mut s, "type", typed(&[usual(), corner]));
    for path in [json!([[0, 0], [100, 0], [100, 2000]]), json!([[0, 0], [2000, 0], [2000, 100]])] {
        let id = railing(&mut s, json!({"path": path, "type": "T"}));
        let names: Vec<String> = posts(&s, id, RailingPartKind::Post).into_iter().map(|p| p.0).collect();
        assert_eq!(names, ["Newel", "Newel"], "one at each end, and no corner in either: {path}");
    }
}

#[test]
fn a_post_taken_out_or_moved_by_hand_stays_so_when_another_kind_takes_its_place() {
    let mut s = Session::new();
    run(&mut s, "material", json!({"name": "Oak"}));
    run(&mut s, "type", typed(&[usual()]));
    let id = railing(&mut s, json!({"path": [[0, 0], [3000, 0]], "type": "T"}));
    let first = |name: &str| json!({"kind": "post", "name": name, "index": 0});
    run(&mut s, "railing_part", json!({"id": id, "part": first("Newel"), "exclude": true, "material": "Oak"}));
    assert_eq!(along(&s, id), named(&[("Newel", 3000)]));
    run(&mut s, "type", typed(&[usual(), starting()]));
    assert_eq!(along(&s, id), named(&[("Newel", 3000)]), "taken out, whatever kind stands there");
    // Without the other kind it is as it was, and with it again too.
    run(&mut s, "type", typed(&[usual()]));
    assert_eq!(along(&s, id), named(&[("Newel", 3000)]));
    run(&mut s, "type", typed(&[usual(), starting()]));
    // Put back, it is the new kind's; the material was for the other, and waits.
    let back = run(&mut s, "railing_part", json!({"id": id, "part": first("Starting Newel"), "exclude": false}));
    assert_eq!(along(&s, id), named(&[("Starting Newel", 0), ("Newel", 3000)]));
    assert_eq!(back["waiting"].as_array().map(Vec::len), Some(1), "{back}");
    assert!(parts(&s, id).iter().all(|p| p.material != "Oak"));
    // Moved, the other kind is moved; a change of its own goes before that.
    run(&mut s, "type", typed(&[usual()]));
    run(&mut s, "railing_part", json!({"id": id, "part": first("Newel"), "reset": true}));
    run(&mut s, "railing_part", json!({"id": id, "part": first("Newel"), "move": 60}));
    run(&mut s, "type", typed(&[usual(), starting()]));
    assert_eq!(along(&s, id)[0], ("Starting Newel".to_string(), 60));
    let own = run(&mut s, "railing_part", json!({"id": id, "part": first("Starting Newel"), "move": 200}));
    assert_eq!(along(&s, id)[0], ("Starting Newel".to_string(), 200));
    assert!(own.get("waiting").is_none(), "{own}");
}

#[test]
fn along_a_plain_line_a_change_goes_to_another_kind_on_the_very_spot_only() {
    use crate::model::{PartAt, PlaceOn, RailingPartEdit, RailingPlace};
    let at = |name: &str| PartAt { kind: RailingPartKind::Post, name: name.to_string(), index: 0 };
    let place = |on, along| RailingPlace { on, along, ..Default::default() };
    let to = |on, along| {
        let e = RailingPartEdit { at: at("Newel"), place: Some(place(on, 1000.0)), excluded: true, ..Default::default() };
        crate::railings::hand::resolved(&[e], &[(at("Corner"), place(on, along), None)])[0].is_some()
    };
    assert!(to(PlaceOn::Line, 1000.0));
    assert!(!to(PlaceOn::Line, 1150.0), "a post beside it is another post");
    // On a landing each kind stands half its own depth in.
    assert!(to(PlaceOn::Landing, 1150.0));
}

#[test]
fn a_post_put_by_hand_is_the_usual_one_unless_it_is_named() {
    let mut s = Session::new();
    run(&mut s, "type", typed(&[starting(), usual()]));
    let id = railing(&mut s, json!({"path": [[0, 0], [3000, 0]], "type": "T"}));
    run(&mut s, "railing_part", json!({"id": id, "add": {"at": [1000, 0]}}));
    run(&mut s, "railing_part", json!({"id": id, "add": {"at": [2000, 0], "name": "Starting Newel"}}));
    assert_eq!(along(&s, id), named(&[("Starting Newel", 0), ("Newel", 1000), ("Starting Newel", 2000), ("Newel", 3000)]));
}

#[test]
fn kinds_of_post_that_make_no_sense_are_refused() {
    let mut s = Session::new();
    let with = |mut p: Value, more: Value| {
        p.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        p
    };
    let again = json!({"name": "Other", "width": 60, "stands": ["start"]});
    for (posts, why) in [
        (vec![usual(), json!({"name": "Other", "width": 60})], "both its usual post"),
        (vec![usual(), starting(), again], "each place has one kind of post"),
        (vec![with(starting(), json!({"stands": ["start", "start"]}))], "twice"),
        (vec![with(starting(), json!({"spacing": 500}))], "the usual post's"),
        (vec![with(starting(), json!({"flight_ends": true}))], "the usual post's"),
        (vec![with(starting(), json!({"name": "Newel"})), usual()], "two kinds of post are named `Newel`"),
        (vec![with(starting(), json!({"kind": "baluster", "spacing": 100}))], "only a post has places"),
        (vec![with(starting(), json!({"stands": ["middle"]}))], "stands"),
    ] {
        let e = s.execute("type", &typed(&posts)).err().unwrap_or_else(|| panic!("{posts:?} should be refused"));
        assert!(e.contains(why) || (why == "stands" && e.contains("middle")), "{why}: {e}");
    }
    assert!(!s.model.types.railing.contains_key("T"));
}

#[test]
fn the_places_no_kind_has_are_free() {
    let mut s = Session::new();
    run(&mut s, "type", typed(&[usual(), starting()]));
    let t = &s.model.types.railing["T"];
    assert_eq!(railings::posts::free(&t.posts), [PostStand::End, PostStand::Landings, PostStand::Corners]);
}
