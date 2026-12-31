//! Tags that lose what they name.
use crate::engine::Session;
use crate::geom::P2;
use crate::model::{Element, Id, Tag};
use serde_json::{Value, json};

fn run(s: &mut Session, command: &str, params: Value) -> Value {
    s.execute(command, &params).unwrap_or_else(|e| panic!("{command}: {e}"))
}

fn id(v: &Value) -> Id {
    (v["id"].as_u64().or(v["ids"][0].as_u64())).unwrap_or_else(|| panic!("{v}")) as Id
}

fn tags(s: &Session) -> Vec<(Id, Tag)> {
    (s.model.elements.iter()).filter_map(|(id, e)| if let Element::Tag(t) = e { Some((*id, t.clone())) } else { None }).collect()
}

fn names(s: &Session, t: &Tag) -> Id {
    s.model.elements.id(t.host).unwrap()
}

/// A wall 8 m long with a window W1 in its middle, tagged 700 mm off its centre: the wall, the window and the tag.
fn window(s: &mut Session) -> (Id, Id, Id) {
    let wall = id(&run(s, "wall", json!({"points": [[0, 0], [8000, 0]]})));
    let w = id(&run(s, "window", json!({"wall": wall, "offset": 4000, "mark": "W1"})));
    let t = id(&run(s, "tag", json!({"ids": [w], "offset": [0, 700]})));
    (wall, w, t)
}

#[test]
fn a_window_deleted_and_another_put_there_has_its_tag_back() {
    let mut s = Session::new();
    let (wall, w, t) = window(&mut s);
    let (guid, was) = (s.model.guid(t), tags(&s)[0].1.clone());
    run(&mut s, "delete", json!({"ids": [w]}));
    assert!(tags(&s).is_empty(), "it goes with what it names");
    // One elsewhere doesn't take it, nor does a door there.
    let far = run(&mut s, "window", json!({"wall": wall, "offset": 1500}));
    assert!(far.get("retagged").is_none() && tags(&s).is_empty());
    let door = id(&run(&mut s, "door", json!({"wall": wall, "offset": 4000})));
    assert!(tags(&s).is_empty());
    run(&mut s, "delete", json!({"ids": [door]}));
    // One 100 mm along does, its words where they were, in the same undo step.
    let r = run(&mut s, "window", json!({"wall": wall, "offset": 4100, "mark": "W2"}));
    let new = id(&r);
    let [(back, tag)] = &tags(&s)[..] else { panic!("one tag") };
    assert_eq!((s.model.guid(*back), names(&s, tag)), (guid, new));
    assert_eq!(r["retagged"], json!([{"tag": back, "element": new}]));
    assert_eq!((tag.offset, &tag.type_name), (Some(P2(-100.0, 700.0)), &was.type_name));
    assert_eq!(s.model.tag_text(tag), "W2");
    run(&mut s, "undo", json!({}));
    assert!(tags(&s).is_empty() && !s.model.elements.contains_key(new));
    // Remembered still: put there again, it is back again; and once only.
    let new = id(&run(&mut s, "window", json!({"wall": wall, "offset": 4100})));
    assert_eq!(tags(&s).len(), 1);
    let t = tags(&s)[0].0;
    run(&mut s, "delete", json!({"ids": [t]}));
    run(&mut s, "delete", json!({"ids": [new]}));
    run(&mut s, "window", json!({"wall": wall, "offset": 4100}));
    assert!(tags(&s).is_empty(), "a tag deleted itself stays deleted");
}

#[test]
fn undoing_the_delete_brings_the_window_and_its_tag_back_and_forgets() {
    let mut s = Session::new();
    let (wall, w, t) = window(&mut s);
    run(&mut s, "delete", json!({"ids": [w]}));
    run(&mut s, "undo", json!({}));
    assert_eq!(tags(&s)[0].0, t);
    // Another window near it doesn't take what the first has.
    run(&mut s, "window", json!({"wall": wall, "offset": 1500}));
    assert_eq!(tags(&s).len(), 1);
    assert_eq!(names(&s, &tags(&s)[0].1), w);
}

#[test]
fn a_tag_deleted_with_its_window_is_not_remembered() {
    let mut s = Session::new();
    let (wall, w, t) = window(&mut s);
    run(&mut s, "delete", json!({"ids": [w, t]}));
    run(&mut s, "window", json!({"wall": wall, "offset": 4000}));
    assert!(tags(&s).is_empty());
}

#[test]
fn a_wall_drawn_twice_and_one_deleted_leaves_its_tag_on_the_other() {
    let mut s = Session::new();
    let a = id(&run(&mut s, "wall", json!({"points": [[0, 0], [8000, 0]]})));
    let b = id(&run(&mut s, "wall", json!({"points": [[0, 0], [8000, 0]], "type": "Interior - 100mm"})));
    let t = id(&run(&mut s, "tag", json!({"ids": [a]})));
    let guid = s.model.guid(t);
    let r = run(&mut s, "delete", json!({"ids": [a]}));
    let now = tags(&s);
    assert_eq!((s.model.guid(now[0].0), names(&s, &now[0].1)), (guid, b));
    assert_eq!(r["retagged"][0]["element"], b);
    run(&mut s, "undo", json!({}));
    assert_eq!((tags(&s)[0].0, names(&s, &tags(&s)[0].1)), (t, a));
    // With a tag of its own in that plan already, the other keeps it alone.
    run(&mut s, "tag", json!({"ids": [b]}));
    run(&mut s, "delete", json!({"ids": [a]}));
    assert_eq!(tags(&s).len(), 1);
}

#[test]
fn a_tag_goes_to_what_its_leader_ends_on_and_only_where_its_type_fits() {
    let mut s = Session::new();
    let (wall, w, t) = window(&mut s);
    run(&mut s, "modify", json!({"id": t, "leader": true, "leader_end": [-1500, 0], "leader_bend": [-1500, 600]}));
    run(&mut s, "delete", json!({"ids": [w]}));
    let end = id(&run(&mut s, "window", json!({"wall": wall, "offset": 2500})));
    let now = tags(&s);
    assert_eq!(names(&s, &now[0].1), end);
    assert_eq!((now[0].1.leader_end, now[0].1.leader_bend), (None, None), "they measured from the window that went");
    // On another level is somewhere else.
    run(&mut s, "delete", json!({"ids": [end]}));
    let above = id(&run(&mut s, "wall", json!({"points": [[0, 0], [8000, 0]], "level": "Level 2"})));
    run(&mut s, "window", json!({"wall": above, "offset": 2500}));
    assert!(tags(&s).is_empty());
}

#[test]
fn a_room_put_back_in_its_walls_has_its_tag_wherever_its_point_is() {
    let mut s = Session::new();
    run(&mut s, "wall", json!({"points": [[0, 0], [6000, 0], [6000, 4000], [0, 4000]], "closed": true}));
    let r = id(&run(&mut s, "room", json!({"point": [3000, 2000], "name": "Kitchen"})));
    run(&mut s, "tag", json!({"ids": [r]}));
    run(&mut s, "delete", json!({"ids": [r]}));
    let r = id(&run(&mut s, "room", json!({"point": [1500, 1000], "name": "Dining"})));
    assert_eq!(names(&s, &tags(&s)[0].1), r);
    assert!(s.model.tag_text(&tags(&s)[0].1).starts_with("Dining"));
}

#[test]
fn a_delete_and_its_replacement_in_transactions_remember_too() {
    let mut s = Session::new();
    let (wall, w, _) = window(&mut s);
    s.transaction("Erase", |s| s.execute("delete", &json!({"ids": [w]}))).unwrap();
    s.transaction("Replace", |s| s.execute("window", &json!({"wall": wall, "offset": 4000}))).unwrap();
    assert_eq!(tags(&s).len(), 1);
}

#[test]
fn a_tag_given_another_element_keeps_its_words_where_they_are() {
    let mut s = Session::new();
    let (wall, w, t) = window(&mut s);
    let other = id(&run(&mut s, "window", json!({"wall": wall, "offset": 6000, "mark": "W2"})));
    run(&mut s, "modify", json!({"id": t, "leader": true, "leader_end": [300, 50], "leader_bend": [100, 600]}));
    let tag = tags(&s)[0].1.clone();
    let end = |s: &Session, x: f64, y: f64| s.model.tag_host_at(&tags(s)[0].1, P2(x, y));
    assert_eq!((end(&s, 6300.0, 20.0), end(&s, 4300.0, 20.0), end(&s, 6000.0, 900.0)), (Some(other), None, None));
    let head = s.model.tag_head(&tag).unwrap().1;
    run(&mut s, "modify", json!({"id": t, "host": other}));
    let now = tags(&s)[0].1.clone();
    assert_eq!((names(&s, &now), s.model.tag_text(&now).as_str()), (other, "W2"));
    assert_eq!((s.model.tag_head(&now).unwrap().1, now.leader_end, now.leader_bend), (head, None, None));
    assert_eq!(end(&s, 4000.0, 0.0), Some(w));
}

#[test]
fn a_leader_ending_on_a_part_of_a_door_goes_round_with_it() {
    let mut s = Session::new();
    let wall = id(&run(&mut s, "wall", json!({"points": [[0, 0], [8000, 0]]})));
    let d = id(&run(&mut s, "door", json!({"wall": wall, "offset": 4000})));
    let t = id(&run(&mut s, "tag", json!({"ids": [d], "offset": [900, 1500], "leader": true})));
    run(&mut s, "modify", json!({"id": t, "leader_end": [300, 200], "leader_bend": [600, 700]}));
    let led = |s: &Session| (tags(s)[0].1.leader_end.unwrap(), tags(s)[0].1.leader_bend.unwrap(), tags(s)[0].1.offset.unwrap());
    run(&mut s, "flip", json!({"ids": [d], "hand": true}));
    assert_eq!(led(&s), (P2(-300.0, 200.0), P2(-600.0, 700.0), P2(900.0, 1500.0)));
    run(&mut s, "modify", json!({"id": d, "flip_facing": true}));
    assert_eq!(led(&s), (P2(-300.0, -200.0), P2(-600.0, -700.0), P2(900.0, 1500.0)));
    // Its wall flipped, the door is where it was, and so is what points at it.
    let was = led(&s);
    run(&mut s, "flip", json!({"ids": [wall]}));
    assert_eq!(led(&s), was);
}

#[test]
fn a_tag_pasted_alone_names_what_it_comes_to() {
    let mut s = Session::new();
    let (wall, _, t) = window(&mut s);
    let other = id(&run(&mut s, "window", json!({"wall": wall, "offset": 6000, "mark": "W2"})));
    let level = s.model.levels()[0].0;
    let clip = crate::clipboard::copy(&s.model, &[t], Some(level)).unwrap();
    let paste = |s: &mut Session, by: [f64; 2]| s.execute("paste", &json!({"clipboard": clip.text, "view": level, "by": by}));
    let e = paste(&mut s, [2000.0, 3000.0]).map(|v| v.to_string()).unwrap_or_else(|e| e);
    assert!(e.contains("nothing of its kind is there") && tags(&s).len() == 1, "{e}");
    paste(&mut s, [2000.0, 0.0]).unwrap();
    let now = tags(&s);
    assert_eq!(now.len(), 2);
    assert_eq!((names(&s, &now[1].1), now[1].1.offset), (other, Some(P2(0.0, 700.0))));
    let e = paste(&mut s, [2000.0, 0.0]).map(|v| v.to_string()).unwrap_or_else(|e| e);
    assert!(e.contains("has a tag in this view already"), "{e}");
}

#[test]
fn a_rooms_empty_floor_is_the_room_to_tag_but_hidden_or_cropped_away() {
    let mut s = Session::default();
    run(&mut s, "wall", json!({"points": [[0, 0], [6000, 0], [6000, 4000], [0, 4000]], "closed": true}));
    let room = id(&run(&mut s, "room", json!({"point": [3000, 2000], "name": "Kitchen"})));
    let level = s.model.elements.iter().find(|(_, e)| matches!(e, Element::Level(_))).map(|(id, _)| *id).unwrap();
    let at = |s: &Session, x: f64| s.model.room_to_tag(level, level, P2(x, 500.0));
    assert_eq!((at(&s, 5000.0), at(&s, 9000.0)), (Some(room), None));
    run(&mut s, "modify", json!({"id": level, "crop": [[0, 0], [4000, 4000]]}));
    assert_eq!((at(&s, 5000.0), at(&s, 1000.0)), (None, Some(room)));
    for (hide, show) in
        [(json!({"hide_elements": [room]}), json!({"show_elements": [room]})), (json!({"hide": ["room"]}), json!({"show": ["room"]}))]
    {
        for (p, seen) in [(hide, None), (show, Some(room))] {
            let mut p = p;
            p["view"] = json!(level);
            run(&mut s, "graphics", p.clone());
            assert_eq!(at(&s, 1000.0), seen, "{p}");
        }
    }
    // Tagged here, it is offered no second one.
    run(&mut s, "tag", json!({"ids": [room]}));
    assert_eq!(at(&s, 1000.0), None);
}
