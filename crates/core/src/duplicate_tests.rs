//! Duplicate View's `include`: what a copy of a view takes along, kind by kind, driven through the command.

use serde_json::{Value, json};

use crate::engine::Session;
use crate::graphics::{Graphics, graphics_of};
use crate::model::{Element, Id};

const PLAN: Id = 100000;

fn run(s: &mut Session, c: &str, p: Value) -> Value {
    s.execute(c, &p).unwrap_or_else(|e| panic!("{c} {p}: {e}"))
}

fn err(s: &mut Session, p: Value) -> String {
    s.execute("duplicate_view", &p).err().unwrap_or_else(|| panic!("{p} was accepted"))
}

fn id(v: &Value) -> Id {
    v["id"].as_u64().unwrap_or_else(|| panic!("no id in {v}"))
}

/// Four walls on Level 1, and in its plan: a dimension of two of them, one between two detail lines, a tag, a note; the first
/// wall red, the second hidden, the note halftone; at 1 : 20, with its crop on.
struct Drawn {
    s: Session,
    walls: Vec<Id>,
    note: Id,
}

fn drawn() -> Drawn {
    let mut s = Session::new();
    let made = run(&mut s, "wall", json!({"points": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]], "closed": true}));
    let walls: Vec<Id> = made["ids"].as_array().unwrap().iter().filter_map(Value::as_u64).collect();
    run(&mut s, "dimension", json!({"refs": [{"id": walls[0]}, {"id": walls[2]}], "at": [4000, 3000]}));
    let a = id(&run(&mut s, "detail_line", json!({"start": [1000, 1000], "end": [1000, 2000]})));
    let b = id(&run(&mut s, "detail_line", json!({"start": [2000, 1000], "end": [2000, 2000]})));
    run(&mut s, "dimension", json!({"refs": [{"id": a}, {"id": b}], "at": [1500, 2500]}));
    run(&mut s, "tag", json!({"id": walls[0]}));
    let note = id(&run(&mut s, "text", json!({"text": "Note", "at": [3000, 3000]})));
    run(&mut s, "scale", json!({"view": PLAN, "scale": 20}));
    run(&mut s, "crop", json!({"view": PLAN, "region": [[-500, -500], [9000, 7000]]}));
    let red = json!({"projection": {"color": [255, 0, 0]}});
    let p = json!({"view": PLAN, "hide_elements": [walls[1]], "hide": ["grids"],
        "elements": {(walls[0].to_string()): red, (note.to_string()): {"halftone": true}}});
    run(&mut s, "graphics", p);
    Drawn { s, walls, note }
}

/// How many dimensions, tags and other annotations are in view `view`.
fn held(s: &Session, view: Id) -> [usize; 3] {
    let m = &s.model;
    let mut n = [0; 3];
    for e in m.elements.values().filter(|e| m.annotation_plan(e) == Some(m.guid(view))) {
        n[match e {
            Element::Dimension(_) => 0,
            Element::Tag(_) => 1,
            _ => 2,
        }] += 1;
    }
    n
}

fn graphics(s: &Session, view: Id) -> Graphics {
    graphics_of(&s.model, view).cloned().unwrap_or_default()
}

#[test]
fn each_kind_of_annotation_is_taken_or_left() {
    let Drawn { mut s, .. } = drawn();
    assert_eq!(held(&s, PLAN), [2, 1, 3]);
    let all = id(&run(&mut s, "duplicate_view", json!({"view": PLAN, "mode": "detailing"})));
    assert_eq!(held(&s, all), [2, 1, 3]);
    let tags = id(&run(&mut s, "duplicate_view", json!({"view": PLAN, "include": {"tags": true}})));
    assert_eq!(held(&s, tags), [0, 1, 0]);
    let rest = id(&run(&mut s, "duplicate_view", json!({"view": PLAN, "mode": "detailing", "include": {"tags": false}})));
    assert_eq!(held(&s, rest), [2, 0, 3]);
    let none = id(&run(&mut s, "duplicate_view", json!({"view": PLAN})));
    assert_eq!(held(&s, none), [0, 0, 0]);
}

#[test]
fn a_dimension_of_lines_not_copied_stays_behind_and_is_counted() {
    let Drawn { mut s, .. } = drawn();
    let r = run(&mut s, "duplicate_view", json!({"view": PLAN, "include": {"dimensions": true}}));
    assert_eq!(held(&s, id(&r)), [1, 0, 0], "the one of the walls");
    assert_eq!((r["annotations"].as_u64(), r["left_out"].as_u64()), (Some(1), Some(1)));
}

#[test]
fn a_detail_group_is_copied_whole_or_not_at_all() {
    let mut s = Session::new();
    let a = id(&run(&mut s, "detail_line", json!({"start": [0, 0], "end": [0, 1000]})));
    let b = id(&run(&mut s, "detail_line", json!({"start": [500, 0], "end": [500, 1000]})));
    let d = id(&run(&mut s, "dimension", json!({"refs": [{"id": a}, {"id": b}], "at": [250, 1500]})));
    run(&mut s, "create_group", json!({"ids": [a, b, d], "name": "Detail"}));
    let with = id(&run(&mut s, "duplicate_view", json!({"view": PLAN, "include": {"annotations": true}})));
    assert_eq!(held(&s, with), [1, 0, 3], "its dimension with it, though dimensions aren't taken");
    let without = id(&run(&mut s, "duplicate_view", json!({"view": PLAN, "include": {"dimensions": true}})));
    assert_eq!(held(&s, without), [0, 0, 0]);
}

#[test]
fn overrides_hidden_elements_and_settings_are_taken_or_left_each_by_itself() {
    let Drawn { mut s, walls, .. } = drawn();
    let guid = |s: &Session, i: usize| s.model.guid(walls[i]);
    let copy = |s: &mut Session, include: Value| id(&run(s, "duplicate_view", json!({"view": PLAN, "include": include})));

    let all = copy(&mut s, json!({}));
    let g = graphics(&s, all);
    assert!(g.elements[&guid(&s, 0)].projection.color.is_some() && g.elements[&guid(&s, 1)].hidden);
    assert!(g.hides("grid") && g.scale == Some(20.0) && s.model.crop_of(all).is_some());

    let v = copy(&mut s, json!({"overrides": false}));
    let g = graphics(&s, v);
    assert!(!g.elements.contains_key(&guid(&s, 0)) && g.elements[&guid(&s, 1)].hidden && g.hides("grid"));

    let v = copy(&mut s, json!({"hidden": false}));
    let g = graphics(&s, v);
    assert!(g.elements.contains_key(&guid(&s, 0)) && !g.elements.contains_key(&guid(&s, 1)) && g.hides("grid"));

    let v = copy(&mut s, json!({"settings": false}));
    let g = graphics(&s, v);
    assert!(g.elements.contains_key(&guid(&s, 0)) && g.elements[&guid(&s, 1)].hidden);
    assert!(!g.hides("grid") && g.scale.is_none() && s.model.crop_of(v).is_none());
    assert_eq!(graphics(&s, PLAN).scale, Some(20.0), "the source stays as it was");
}

#[test]
fn an_override_of_a_note_is_of_its_copy_in_the_copy() {
    let Drawn { mut s, note, .. } = drawn();
    let with = id(&run(&mut s, "duplicate_view", json!({"view": PLAN, "mode": "detailing"})));
    let m = &s.model;
    let copy = m
        .elements
        .iter()
        .find(|(_, e)| matches!(e, Element::Text(_)) && m.annotation_plan(e) == Some(m.guid(with)))
        .map(|(id, _)| m.guid(*id))
        .unwrap();
    let g = graphics(&s, with);
    assert!(g.elements[&copy].halftone && !g.elements.contains_key(&s.model.guid(note)));
    let without = id(&run(&mut s, "duplicate_view", json!({"view": PLAN})));
    assert!(!graphics(&s, without).elements.contains_key(&s.model.guid(note)));
}

#[test]
fn sections_drafting_views_and_3d_views_choose_too() {
    let Drawn { mut s, walls, .. } = drawn();
    let red = json!({(walls[0].to_string()): {"projection": {"color": [255, 0, 0]}}});
    let sec = id(&run(&mut s, "section", json!({"name": "Cut", "start": [0, 3000], "end": [8000, 3000], "depth": 4000})));
    run(&mut s, "text", json!({"view": sec, "at": [1000, 1000], "text": "In section"}));
    run(&mut s, "graphics", json!({"view": sec, "hide": ["floors"], "elements": red}));
    let v = id(&run(&mut s, "duplicate_view", json!({"view": sec, "include": {"annotations": true, "settings": false}})));
    assert_eq!(held(&s, v), [0, 0, 1]);
    assert!(!graphics(&s, v).hides("floor") && graphics(&s, v).elements.len() == 1);
    assert_eq!(s.model.section(v).and_then(|x| x.depth), Some(4000.0), "its cut stays");

    let draft = id(&run(&mut s, "drafting_view", json!({"name": "Edge", "scale": 5})));
    run(&mut s, "text", json!({"view": draft, "at": [0, 0], "text": "Drip"}));
    let v = id(&run(&mut s, "duplicate_view", json!({"view": draft})));
    assert_eq!(held(&s, v), [0, 0, 1], "a drafting view's annotation comes along unless told");
    let v = id(&run(&mut s, "duplicate_view", json!({"view": draft, "include": {"annotations": false}})));
    assert_eq!(held(&s, v), [0, 0, 0]);

    run(&mut s, "graphics", json!({"view": "{3D}", "hide": ["floors"], "elements": red}));
    let v = id(&run(&mut s, "duplicate_view", json!({"view": "{3D}", "include": {"overrides": false}})));
    assert!(graphics(&s, v).hides("floor") && graphics(&s, v).elements.is_empty());
    let v = id(&run(&mut s, "duplicate_view", json!({"view": "{3D}", "include": {"settings": false}})));
    assert!(!graphics(&s, v).hides("floor") && graphics(&s, v).elements.len() == 1);
}

#[test]
fn what_include_cannot_be_is_refused() {
    let Drawn { mut s, .. } = drawn();
    for (p, says) in [
        (json!({"view": PLAN, "include": {"dims": true}}), "has no `dims`"),
        (json!({"view": PLAN, "include": {"tags": 1}}), "true or false"),
        (json!({"view": PLAN, "include": ["tags"]}), "each true or false"),
        (json!({"view": PLAN, "mode": "dependent", "include": {"tags": true}}), "follows its parent"),
        (json!({"view": "Door Schedule", "include": {"tags": true}}), "duplicated whole"),
    ] {
        let e = err(&mut s, p.clone());
        assert!(e.contains(says), "{p}: {e}");
    }
}
