//! Parameter transfer ([`crate::transfer`]), through `pick_up_settings` and `inject_settings`.

use serde_json::{Value, json};

use crate::commands::element_json;
use crate::engine::Session;
use crate::phasing;

fn run(s: &mut Session, id: &str, p: Value) -> Value {
    s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"))
}

fn made(s: &mut Session, id: &str, p: Value) -> u64 {
    let r = run(s, id, p);
    r["id"].as_u64().or_else(|| r["ids"][0].as_u64()).or_else(|| r["walls"][0]["id"].as_u64()).unwrap_or_else(|| panic!("{id}: {r}"))
}

fn el(s: &Session, id: u64) -> Value {
    element_json(&s.model, id)
}

/// Three storeys, 3000 apart.
fn tower() -> Session {
    let mut s = Session::new();
    let had = s.model.levels().len();
    for i in had..4 {
        run(&mut s, "level", json!({"name": format!("L{i}"), "elevation": 3000 * i}));
    }
    s
}

fn wall(s: &mut Session, y: f64, more: Value) -> u64 {
    let mut p = json!({"points": [[0, y], [5000, y]]});
    p.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    made(s, "wall", p)
}

#[test]
fn a_wall_takes_every_setting_of_another_and_stays_where_it_is() {
    let mut s = tower();
    run(&mut s, "parameter", json!({"name": "Rating", "categories": ["wall"]}));
    run(&mut s, "parameter", json!({"name": "Mark", "categories": ["wall"]}));
    run(&mut s, "parameter", json!({"name": "Only here", "categories": ["wall"]}));
    let a = wall(
        &mut s,
        0.0,
        json!({"type": "Exterior - 300mm", "height": 2400, "location": "exterior-finish", "slant": 5, "room_bounding": false, "base_offset": 100}),
    );
    let b = wall(&mut s, 4000.0, json!({}));
    run(&mut s, "modify", json!({"id": a, "params": {"Rating": "REI 60", "Mark": "W1"}}));
    run(&mut s, "modify", json!({"id": b, "params": {"Mark": "W2", "Only here": "x"}}));
    let before = el(&s, b);
    let door = made(&mut s, "door", json!({"wall": b, "offset": 2000}));
    let r = run(&mut s, "inject_settings", json!({"from": a, "ids": [b, door]}));
    assert_eq!(r, json!({"modified": [b], "skipped": [door]}));
    let (from, to) = (el(&s, a), el(&s, b));
    for k in ["type", "height", "top_level", "location", "slant", "room_bounding", "base_offset"] {
        assert_eq!(to[k], from[k], "{k}");
    }
    for k in ["start", "end", "level"] {
        assert_eq!(to[k], before[k], "{k}");
    }
    assert_eq!(to["params"], json!({"Rating": "REI 60", "Mark": "W2"}), "its Mark is its own; what the other hasn't goes");
    assert_eq!(s.history().last(), Some(&"Inject Parameters"));
    run(&mut s, "undo", json!({}));
    assert_eq!(el(&s, b)["params"], before["params"], "one undo step");
    assert_eq!(el(&s, b)["type"], before["type"]);
    // Again, with everything the same: nothing is changed.
    run(&mut s, "redo", json!({}));
    assert_eq!(run(&mut s, "inject_settings", json!({"from": a, "ids": [b]}))["modified"], json!([]));
    // And back to what a file leaves unsaid.
    let c = wall(&mut s, 8000.0, json!({}));
    run(&mut s, "inject_settings", json!({"from": c, "ids": [b]}));
    let to = el(&s, b);
    for k in ["type", "top_level", "location", "slant", "room_bounding", "base_offset"] {
        assert_eq!(to[k], el(&s, c)[k], "{k}");
    }
}

#[test]
fn a_linked_top_goes_as_many_storeys_up_on_another_storey() {
    let mut s = tower();
    let levels: Vec<u64> = s.model.levels().iter().map(|(id, _)| *id).collect();
    let guid = |s: &Session, i: usize| json!(s.model.guid(levels[i]));
    let a = wall(&mut s, 0.0, json!({"level": levels[0], "top_level": levels[2]}));
    let picked = run(&mut s, "pick_up_settings", json!({"from": a}));
    assert_eq!((&picked["category"], &picked["settings"]["top_storeys"]), (&json!("wall"), &json!(2)));
    let height = picked["settings"]["height"].clone();
    let b = wall(&mut s, 0.0, json!({"level": levels[1], "height": 1000}));
    run(&mut s, "inject_settings", json!({"from": a, "ids": [b]}));
    let raw = |s: &Session, id: u64| serde_json::to_value(s.model.elements.get(id).unwrap()).unwrap();
    assert_eq!(raw(&s, b)["top_level"], guid(&s, 3));
    // Over the last storeys there are not so many: the same height.
    let top = wall(&mut s, 0.0, json!({"level": levels[2], "height": 1000}));
    run(&mut s, "inject_settings", json!({"from": a, "ids": [top]}));
    assert_eq!((&raw(&s, top)["top_level"], &raw(&s, top)["height"]), (&Value::Null, &height));
}

#[test]
fn settings_picked_up_outlive_their_element_and_one_left_out_is_kept() {
    let mut s = tower();
    let a = wall(&mut s, 0.0, json!({"type": "Exterior - 300mm", "height": 2400}));
    let b = wall(&mut s, 4000.0, json!({"height": 1500}));
    let mut picked = run(&mut s, "pick_up_settings", json!({"from": a}));
    run(&mut s, "delete", json!({"ids": [a]}));
    for k in ["height", "top_storeys"] {
        picked["settings"].as_object_mut().unwrap().remove(k);
    }
    picked["ids"] = json!([b]);
    run(&mut s, "inject_settings", picked);
    assert_eq!((&el(&s, b)["type"], &el(&s, b)["height"]), (&json!("Exterior - 300mm"), &json!(1500.0)));
}

#[test]
fn windows_lines_texts_and_fills_hand_over_what_is_theirs() {
    let mut s = tower();
    let w = wall(&mut s, 0.0, json!({}));
    let level = s.model.levels()[0].0;
    let a = made(&mut s, "window", json!({"wall": w, "offset": 1000, "sill": 1400}));
    let b = made(&mut s, "window", json!({"wall": w, "offset": 3500, "sill": 700, "flip_facing": true}));
    run(&mut s, "inject_settings", json!({"from": a, "ids": [b]}));
    let to = el(&s, b);
    assert_eq!((&to["sill"], &to["offset"], &to["flip_facing"]), (&json!(1400.0), &json!(3500.0), &json!(true)));

    let line = |s: &mut Session, y: f64| made(s, "detail_line", json!({"view": level, "points": [[0, y], [900, y]]}));
    let (a, b) = (line(&mut s, 9000.0), line(&mut s, 9500.0));
    let styled = s.model.elements.get(a).unwrap().category().to_owned();
    assert_eq!(styled, "line");
    run(&mut s, "line_style", json!({"name": "Mine", "pen": 5}));
    run(&mut s, "modify", json!({"id": a, "style": "Mine"}));
    run(&mut s, "inject_settings", json!({"from": a, "ids": [b]}));
    assert_eq!(el(&s, b)["style"], "Mine");

    let note = |s: &mut Session, t: &str| made(s, "text", json!({"view": level, "at": [0, 7000], "text": t}));
    let (a, b) = (note(&mut s, "one"), note(&mut s, "two"));
    run(&mut s, "text_type", json!({"name": "Big", "size": 7}));
    run(&mut s, "modify", json!({"id": a, "type": "Big", "line_spacing": 1.5}));
    run(&mut s, "inject_settings", json!({"from": a, "ids": [b]}));
    let raw = |s: &Session, id: u64| serde_json::to_value(s.model.elements.get(id).unwrap()).unwrap();
    let (from, to) = (raw(&s, a), raw(&s, b));
    assert_eq!((&to["type"], &to["line_spacing"], &to["text"]), (&from["type"], &from["line_spacing"], &json!("two")));
    assert_eq!((&to["type"], &to["line_spacing"]), (&json!("Big"), &json!(1.5)));
    let plain = note(&mut s, "three");
    run(&mut s, "inject_settings", json!({"from": plain, "ids": [b]}));
    assert_eq!((&raw(&s, b)["type"], &raw(&s, b)["line_spacing"]), (&raw(&s, plain)["type"], &Value::Null));
}

/// Every kind of element of the sample house gives its settings to another of its kind, and takes them back.
#[test]
fn every_kind_of_element_takes_the_settings_of_its_own_kind() {
    let mut s = Session::new();
    s.script(crate::sample::SAMPLE).unwrap();
    let mut kinds: std::collections::BTreeMap<&str, Vec<u64>> = Default::default();
    for (id, e) in &s.model.elements {
        kinds.entry(e.category()).or_default().push(*id);
    }
    let mut tried = 0;
    for (kind, ids) in kinds {
        let (first, last) = (ids[0], ids[ids.len() - 1]);
        // Tags are of what they name: `a_tag_takes_the_type_of_a_tag_of_the_same_kind_only`.
        if kind == "tag" || first == last || s.execute("pick_up_settings", &json!({"from": first})).is_err() {
            continue;
        }
        let place = |s: &Session| ["start", "end", "at", "boundary", "sketch", "level", "host"].map(|k| el(s, last)[k].clone());
        let before = place(&s);
        run(&mut s, "inject_settings", json!({"from": first, "ids": [last]}));
        assert_eq!(place(&s), before, "{kind}");
        let again = run(&mut s, "inject_settings", json!({"from": first, "ids": [last]}));
        assert_eq!(again["modified"], json!([]), "{kind}: all given the first time");
        tried += 1;
    }
    assert!(tried >= 3, "{tried}");
}

#[test]
fn a_tag_takes_the_type_of_a_tag_of_the_same_kind_only() {
    let mut s = tower();
    let w = wall(&mut s, 0.0, json!({}));
    let door = |s: &mut Session, x: f64| made(s, "door", json!({"wall": w, "offset": x}));
    let (d1, d2) = (door(&mut s, 1000.0), door(&mut s, 2500.0));
    let window = made(&mut s, "window", json!({"wall": w, "offset": 4200}));
    run(&mut s, "tag_type", json!({"name": "Mine", "of": "door"}));
    let (a, b) = (made(&mut s, "tag", json!({"ids": [d1], "type": "Mine"})), made(&mut s, "tag", json!({"ids": [d2]})));
    let other = made(&mut s, "tag", json!({"ids": [window]}));
    let r = run(&mut s, "inject_settings", json!({"from": a, "ids": [b, other]}));
    assert_eq!(r, json!({"modified": [b], "skipped": [other]}));
    assert_eq!(el(&s, b)["type"], "Mine");
}

#[test]
fn what_cannot_be_transferred_is_refused_and_changes_nothing() {
    let mut s = tower();
    let a = wall(&mut s, 0.0, json!({"type": "Exterior - 300mm"}));
    let b = wall(&mut s, 4000.0, json!({}));
    let door = made(&mut s, "door", json!({"wall": a, "offset": 2000}));
    let level = s.model.levels()[0].0;
    let before = s.model.clone();
    for p in [
        json!({"ids": [b]}),
        json!({"from": a}),
        json!({"from": a, "ids": [door]}),
        json!({"from": 9_999_999, "ids": [b]}),
        json!({"from": a, "ids": [b], "settings": {}}),
        json!({"category": "wall", "settings": {"start": [0, 0]}, "ids": [b]}),
        json!({"category": "wall", "settings": {"type": "No such type"}, "ids": [b]}),
        json!({"category": "wall", "settings": {"top_storeys": -1}, "ids": [b]}),
        json!({"category": "wall", "settings": {"top_storeys": u64::MAX, "height": -5}, "ids": [b]}),
        json!({"category": "wall", "settings": [], "ids": [b]}),
    ] {
        assert!(s.execute("inject_settings", &p).is_err(), "{p}");
    }
    assert!(s.execute("pick_up_settings", &json!({"from": level})).is_err());
    assert_eq!(*s.model, *before);
}
/// A renovation's status goes along, as the phases an element is made and taken down in; its design option and Mark don't.
#[test]
fn the_phases_go_along_and_what_tells_it_apart_stays() {
    let mut s = tower();
    let a = wall(&mut s, 0.0, json!({}));
    let b = wall(&mut s, 4000.0, json!({}));
    run(&mut s, "renovation", json!({"status": "demolished", "ids": [a]}));
    let down = |s: &Session, id: u64| el(s, id)["params"][phasing::DEMOLISHED].clone();
    assert!(down(&s, a).is_string());
    assert_ne!(down(&s, b), down(&s, a));
    run(&mut s, "inject_settings", json!({"from": a, "ids": [b]}));
    assert_eq!(down(&s, b), down(&s, a));
    let picked = run(&mut s, "pick_up_settings", json!({"from": b}));
    assert!(picked["settings"]["params"].get(phasing::DEMOLISHED).is_some());
    for own in [phasing::OPTION, "Mark"] {
        assert!(picked["settings"]["params"].get(own).is_none(), "{own}");
    }
}

/// A pipe hands over its size and its system with its type, and keeps its run and its heights.
#[test]
fn a_pipe_hands_over_its_type_and_system_and_keeps_its_run() {
    let mut s = tower();
    let pipe = |s: &mut Session, y: f64, system: &str| made(s, "pipe", json!({"points": [[0, y], [3000, y]], "system": system}));
    let (a, b) = (pipe(&mut s, 0.0, "Domestic Hot Water"), pipe(&mut s, 900.0, ""));
    let raw = |s: &Session, id: u64| serde_json::to_value(s.model.elements.get(id).unwrap()).unwrap();
    let before = raw(&s, b);
    run(&mut s, "inject_settings", json!({"from": a, "ids": [b]}));
    let (from, to) = (raw(&s, a), raw(&s, b));
    for k in ["type", "system", "size", "justify"] {
        assert_eq!(to[k], from[k], "{k}");
    }
    for k in ["start", "end", "offset", "end_offset"] {
        assert_eq!(to[k], before[k], "{k}");
    }
}

/// What the hostile sweep tries on the two commands, with their own keys.
pub(crate) fn sweep_payloads() -> Vec<(&'static str, Value)> {
    vec![
        ("pick_up_settings", json!({"from": 100000})),
        ("pick_up_settings", json!({"from": {}})),
        (
            "inject_settings",
            json!({"category": "wall", "ids": [100002], "settings": {"height": -1e300, "top_storeys": null, "slant": 89.9}}),
        ),
        ("inject_settings", json!({"category": "wall", "ids": [100002], "settings": {"top_storeys": u64::MAX, "params": 7, "type": []}})),
        ("inject_settings", json!({"category": [], "ids": [100002], "settings": {}})),
    ]
}

#[test]
fn a_floor_hands_over_how_its_pattern_lies() {
    let mut s = tower();
    let [a, b] = [0, 9000].map(|x| made(&mut s, "floor", json!({"boundary": [[x, 0], [x + 4000, 0], [x + 4000, 3000], [x, 3000]]})));
    run(&mut s, "modify", json!({"id": a, "pattern_angle": 30, "pattern_scale": 2}));
    run(&mut s, "inject_settings", json!({"from": a, "ids": [b]}));
    let to = el(&s, b);
    assert_eq!((to["pattern_angle"].as_f64(), to["pattern_scale"].as_f64()), (Some(30.0), Some(2.0)), "{to}");
}
