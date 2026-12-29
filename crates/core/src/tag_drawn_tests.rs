//! Views that tag as you draw.
use crate::engine::Session;
use crate::model::{Element, Id, Tag};
use serde_json::{Value, json};

fn run(s: &mut Session, command: &str, params: Value) -> Value {
    s.execute(command, &params).unwrap_or_else(|e| panic!("{command}: {e}"))
}

fn id(v: &Value) -> Id {
    (v["id"].as_u64().or(v["ids"][0].as_u64())).unwrap_or_else(|| panic!("{v}")) as Id
}

fn tags(s: &Session) -> Vec<(Id, Tag)> {
    s.model.elements.iter().filter_map(|(id, e)| if let Element::Tag(t) = e { Some((*id, t.clone())) } else { None }).collect()
}

/// What each tag names, in order.
fn named(s: &Session) -> Vec<Id> {
    let mut of: Vec<Id> = tags(s).iter().filter_map(|(_, t)| s.model.elements.id(t.host)).collect();
    of.sort_unstable();
    of
}

/// A wall 12 m long with a door, in a plan that tags nothing yet; the level and the door.
fn house(s: &mut Session) -> (Id, Id) {
    run(s, "wall", json!({"points": [[0, 0], [12000, 0]]}));
    let level = s.model.lookup().levels().next().unwrap();
    (level, id(&run(s, "door", json!({"at": [2000, 0]}))))
}

fn tick(s: &mut Session, view: impl Into<Value>, kinds: Value) -> Value {
    run(s, "graphics", json!({"view": view.into(), "tag_new": kinds}))
}

#[test]
fn a_door_drawn_in_a_plan_that_tags_doors_has_a_tag_in_the_same_step() {
    let mut s = Session::new();
    let (level, first) = house(&mut s);
    let r = tick(&mut s, level, json!(["door"]));
    // What was there is tagged by the tick.
    assert_eq!((named(&s), r["tagged"][0]["view"].as_u64()), (vec![first], Some(level)));
    let r = run(&mut s, "door", json!({"at": [6000, 0]}));
    let second = id(&r);
    assert_eq!(named(&s), [first, second]);
    let (tag, t) = tags(&s).into_iter().find(|(_, t)| s.model.elements.id(t.host) == Some(second)).unwrap();
    assert_eq!((r["tagged"][0]["tags"][0].as_u64(), t.by_view, t.type_name.as_deref()), (Some(tag), true, Some("Door Tag")));
    run(&mut s, "window", json!({"at": [9000, 0]}));
    assert_eq!(named(&s), [first, second], "a window is of no kind it tags");
    run(&mut s, "undo", json!({}));
    run(&mut s, "undo", json!({}));
    assert_eq!(named(&s), [first]);
    // One deleted stays deleted, whatever is done next.
    let one = tags(&s)[0].0;
    run(&mut s, "delete", json!({"ids": [one]}));
    run(&mut s, "modify", json!({"id": first, "mark": "D9"}));
    let third = id(&run(&mut s, "door", json!({"at": [6000, 0]})));
    assert_eq!(named(&s), [third]);
}

#[test]
fn unticking_takes_the_tags_the_view_placed_and_leaves_those_someone_touched() {
    let mut s = Session::new();
    let (level, a) = house(&mut s);
    let b = id(&run(&mut s, "door", json!({"at": [5000, 0]})));
    let c = id(&run(&mut s, "door", json!({"at": [8000, 0]})));
    let own = id(&run(&mut s, "tag", json!({"ids": [c]})));
    tick(&mut s, level, json!(["door"]));
    assert_eq!(named(&s), [a, b, c], "one tagged already isn't again");
    let of = |s: &Session, host: Id| tags(s).into_iter().find(|(_, t)| s.model.elements.id(t.host) == Some(host)).unwrap();
    // Arranging leaves a tag the view's; moving it by hand makes it the person's.
    run(&mut s, "tag_arrange", json!({"view": level}));
    let tag = of(&s, a).0;
    assert!(of(&s, a).1.by_view);
    run(&mut s, "modify", json!({"id": tag, "offset": [0, 2000]}));
    assert!(!of(&s, a).1.by_view && of(&s, b).1.by_view);
    let r = tick(&mut s, level, json!([]));
    assert_eq!((named(&s), &r["untagged"], of(&s, c).0), (vec![a, c], &json!(1), own));
    run(&mut s, "undo", json!({}));
    assert_eq!(named(&s), [a, b, c]);
}

#[test]
fn a_template_says_what_its_views_tag() {
    let mut s = Session::new();
    let (level, door) = house(&mut s);
    let window = id(&run(&mut s, "window", json!({"at": [6000, 0]})));
    let copy = id(&run(&mut s, "duplicate_view", json!({"view": level})));
    run(&mut s, "template", json!({"name": "Tagged", "tag_new": ["door"], "controls": ["tags"]}));
    run(&mut s, "graphics", json!({"view": level, "template": "Tagged"}));
    run(&mut s, "graphics", json!({"view": copy, "template": "Tagged"}));
    assert_eq!(named(&s), [door, door], "one in each plan");
    let e = s.execute("graphics", &json!({"view": level, "tag_new": []})).unwrap_err();
    assert!(e.contains("template `Tagged`"), "{e}");
    run(&mut s, "template", json!({"name": "Tagged", "tag_new": ["window"]}));
    assert_eq!(named(&s), [window, window]);
    run(&mut s, "graphics", json!({"view": copy, "template": null}));
    assert_eq!(named(&s), [window]);
    // A template that says nothing of tags leaves its views' own ticks.
    tick(&mut s, copy, json!(["door"]));
    run(&mut s, "template", json!({"name": "Plain", "hide": ["grid"]}));
    run(&mut s, "graphics", json!({"view": copy, "template": "Plain"}));
    assert_eq!(named(&s), [door, window]);
}

#[test]
fn a_copy_of_a_view_tags_as_it_does_and_a_dependent_shows_its_parents() {
    let mut s = Session::new();
    let (level, door) = house(&mut s);
    tick(&mut s, level, json!(["door"]));
    run(&mut s, "duplicate_view", json!({"view": level}));
    assert_eq!(named(&s), [door, door]);
    run(&mut s, "duplicate_view", json!({"view": level, "mode": "detailing"}));
    assert_eq!(named(&s), [door, door, door], "copied with it, not tagged twice");
    assert!(tags(&s).iter().all(|(_, t)| t.by_view));
    run(&mut s, "duplicate_view", json!({"view": level, "mode": "dependent"}));
    assert_eq!(tags(&s).len(), 3);
    // A copied door has a tag of the view's in each plan; a tag copied along is the person's.
    run(&mut s, "copy", json!({"ids": [door], "by": [4000, 0]}));
    assert_eq!(tags(&s).len(), 6);
}

#[test]
fn what_a_plan_hides_or_crops_away_has_no_tag() {
    let mut s = Session::new();
    let (level, door) = house(&mut s);
    run(&mut s, "graphics", json!({"view": level, "hide_elements": [door]}));
    tick(&mut s, level, json!(["door"]));
    assert!(named(&s).is_empty());
    run(&mut s, "modify", json!({"id": level, "crop": [[-1000, -3000], [7000, 3000]]}));
    run(&mut s, "door", json!({"at": [9000, 0]}));
    assert!(named(&s).is_empty());
    let shown = id(&run(&mut s, "door", json!({"at": [6000, 0]})));
    assert_eq!(named(&s), [shown]);
    // Tag All goes by the same.
    let one = tags(&s)[0].0;
    run(&mut s, "delete", json!({"ids": [one]}));
    let r = run(&mut s, "tag", json!({"level": level}));
    assert_eq!((r["ids"].as_array().map(Vec::len), named(&s)), (Some(1), vec![shown]));
}

#[test]
fn a_window_put_where_another_was_has_that_ones_tag_and_no_second() {
    let mut s = Session::new();
    let (level, _) = house(&mut s);
    let w = id(&run(&mut s, "window", json!({"at": [6000, 0]})));
    tick(&mut s, level, json!(["window"]));
    let tag = tags(&s)[0].0;
    run(&mut s, "modify", json!({"id": tag, "offset": [0, 1500]}));
    run(&mut s, "delete", json!({"ids": [w]}));
    assert!(named(&s).is_empty());
    let new = id(&run(&mut s, "window", json!({"at": [6000, 0]})));
    let now = tags(&s);
    assert_eq!((now.len(), named(&s), now[0].1.by_view), (1, vec![new], false));
}

#[test]
fn each_door_of_a_groups_instances_has_one_tag_however_often_the_group_is_edited() {
    let mut s = Session::new();
    let (level, door) = house(&mut s);
    let wall = s.model.elements.iter().find(|(_, e)| matches!(e, Element::Wall(_))).map(|(id, _)| *id).unwrap();
    let group = run(&mut s, "create_group", json!({"ids": [wall, door], "name": "Bay"}));
    tick(&mut s, level, json!(["door"]));
    for k in 1..=4 {
        run(&mut s, "model_group", json!({"type": "Bay", "at": [6000, 6000 * k], "level": level}));
    }
    let doors =
        |s: &Session| -> Vec<Id> { s.model.elements.iter().filter(|(_, e)| matches!(e, Element::Door(_))).map(|(id, _)| *id).collect() };
    assert_eq!((doors(&s).len(), named(&s)), (5, doors(&s)));
    // One in the last instance put by hand.
    let (tag, _) = tags(&s).pop().unwrap();
    run(&mut s, "modify", json!({"id": tag, "offset": [100, 2500]}));
    for at in [5000, 8000] {
        run(&mut s, "edit_group", json!({"id": id(&group)}));
        run(&mut s, "door", json!({"wall": wall, "offset": at}));
        run(&mut s, "finish_group", json!({}));
        assert_eq!(named(&s), doors(&s), "one each, after a door at {at}");
    }
    assert_eq!(doors(&s).len(), 15);
    assert!(tags(&s).iter().any(|(_, t)| !t.by_view && t.offset == Some(crate::geom::P2(100.0, 2500.0))), "where it was put");
}

#[test]
fn ticks_that_say_nothing_useful_are_refused() {
    let mut s = Session::new();
    let (level, _) = house(&mut s);
    for (kinds, why) in [
        (json!(["sofa"]), "no kind that is tagged"),
        (json!({"door": "Nothing"}), "no tag type `Nothing`"),
        (json!({"door": "Window Tag"}), "is for window"),
        (json!("door"), "a list of kinds"),
        (json!({"door": 5}), "a list of kinds"),
    ] {
        let e = s.execute("graphics", &json!({"view": level, "tag_new": kinds})).unwrap_err();
        assert!(e.contains(why), "{e}");
    }
    let cut = id(&run(&mut s, "section", json!({"start": [0, -2000], "end": [12000, -2000]})));
    let e = s.execute("graphics", &json!({"view": cut, "tag_new": ["door"]})).unwrap_err();
    assert!(e.contains("is a plan's"), "{e}");
    // A type of its own; renamed, it follows; deleted, the kind's default.
    run(&mut s, "tag_type", json!({"name": "Small", "of": "door"}));
    tick(&mut s, level, json!({"door": "Small"}));
    assert_eq!(tags(&s)[0].1.type_name.as_deref(), Some("Small"));
    run(&mut s, "tag_type", json!({"name": "Small", "rename": "Smaller"}));
    let kept = |s: &Session| crate::tag_drawn::ticks_of(&s.model, level).unwrap()["door"].clone();
    assert_eq!(kept(&s).as_deref(), Some("Smaller"));
    let t = tags(&s)[0].0;
    run(&mut s, "delete", json!({"ids": [t]}));
    run(&mut s, "tag_type", json!({"name": "Smaller", "delete": true}));
    assert_eq!(kept(&s), None);
}

#[test]
fn a_renamed_plan_goes_on_tagging_and_loses_nothing() {
    let mut s = Session::new();
    let (level, door) = house(&mut s);
    tick(&mut s, level, json!(["door"]));
    let before = tags(&s);
    run(&mut s, "rename", json!({"level": level, "plan": "floor", "rename": "Ground"}));
    assert_eq!(tags(&s), before);
    let more = id(&run(&mut s, "door", json!({"at": [7000, 0]})));
    assert_eq!(named(&s), [door, more]);
}

#[test]
fn the_check_lists_what_a_plan_that_tags_doors_has_no_tag_for_and_a_set_what_is_tagged_nowhere() {
    let mut s = Session::new();
    let (level, first) = house(&mut s);
    let second = id(&run(&mut s, "door", json!({"at": [6000, 0]})));
    tick(&mut s, level, json!(["door"]));
    let look = |s: &mut Session| run(s, "tag_check", json!({"view": level}))["views"][0].clone();
    assert_eq!((look(&mut s)["missing"].clone(), look(&mut s)["count"].clone()), (json!([]), json!(0)));
    let gone = tags(&s).iter().find(|(_, t)| s.model.elements.id(t.host) == Some(first)).unwrap().0;
    run(&mut s, "delete", json!({"ids": [gone]}));
    let v = look(&mut s);
    assert_eq!((v["missing"].clone(), v["maybe_missing"].clone(), v["count"].clone()), (json!([first]), json!([]), json!(1)));
    // The set: this plan and an enlarged one, where the door has a tag.
    let large = id(&run(&mut s, "duplicate_view", json!({"view": level})));
    tick(&mut s, large, json!([]));
    let sheet = id(&run(&mut s, "sheet", json!({"number": "A101", "name": "Plans"})));
    run(&mut s, "place", json!({"sheet": sheet, "view": level, "at": [200, 200]}));
    let all = |s: &mut Session| run(s, "tag_check", json!({"sheet": "A101"}))["tagged_nowhere"].clone();
    assert_eq!(all(&mut s), json!([first]));
    run(&mut s, "tag", json!({"ids": [first], "level": large}));
    assert_eq!(crate::tag_drawn::tagged_in(&s.model, first, level), [large]);
    assert_eq!(all(&mut s), json!([first]), "that plan is not in the set");
    run(&mut s, "place", json!({"sheet": sheet, "view": large, "at": [500, 200]}));
    assert_eq!(all(&mut s), json!([]));
    assert_eq!(look(&mut s)["missing"], json!([first]), "still missing in its own plan");
    assert!(!named(&s).is_empty() && named(&s).contains(&second));
}

#[test]
fn only_a_plan_and_a_template_for_plans_tag_as_you_draw() {
    let mut s = Session::new();
    house(&mut s);
    let e = s.execute("graphics", &json!({"view": "{3D}", "tag_new": ["door"]})).unwrap_err();
    assert!(e.contains("the 3D view is none"), "{e}");
    for kind in ["3d", "section"] {
        let e = s.execute("template", &json!({"name": "T", "kind": kind, "tag_new": ["door"]})).unwrap_err();
        assert!(e.contains("is for none"), "{e}");
    }
    // One for plans that becomes one for 3D views says no more of tags.
    run(&mut s, "template", json!({"name": "T", "kind": "plan", "tag_new": ["door"]}));
    run(&mut s, "template", json!({"name": "T", "kind": "3d"}));
    assert!(s.model.view_templates["T"].graphics.tag_new.is_empty());
}

#[test]
fn an_insert_says_what_came_in_untagged_only_when_something_did() {
    let mut from = Session::new();
    house(&mut from);
    let path = std::env::temp_dir().join(format!("bimcraft-tag-insert-{}.bimc", std::process::id()));
    run(&mut from, "save", json!({"path": path}));
    let warned = |v: &Value| v["warnings"].to_string().contains("came in from the file was not tagged");
    let mut s = Session::new();
    let level = s.model.lookup().levels().next().unwrap();
    tick(&mut s, level, json!(["window"]));
    let v = run(&mut s, "insert", json!({"path": path}));
    assert!(!warned(&v), "a wall and a door, where windows are tagged: {v}");
    let mut s = Session::new();
    let level = s.model.lookup().levels().next().unwrap();
    tick(&mut s, level, json!(["door"]));
    let v = run(&mut s, "insert", json!({"path": path}));
    assert!(warned(&v), "{v}");
}
