//! Annotation of a reflected ceiling plan (issue 681): what is placed in a level's or a plan view's ceiling plan is drawn
//! there, and not in its floor plan, and the other way round.

use serde_json::{Value, json};

use crate::engine::Session;
use crate::ids::Id;
use crate::model::{Element, Model};
use crate::render::{Drawing, ceiling_plan, plan};

fn run(s: &mut Session, cmd: &str, p: Value) -> Value {
    match s.execute(cmd, &p) {
        Ok(v) => v,
        Err(e) => panic!("{cmd} {p}: {e}"),
    }
}

fn err(s: &mut Session, cmd: &str, p: Value) -> String {
    s.execute(cmd, &p).err().unwrap_or_else(|| panic!("{cmd} {p} was accepted"))
}

fn id(v: &Value) -> Id {
    v["id"].as_u64().unwrap_or_default()
}

fn ids(v: &Value) -> Vec<Id> {
    v["ids"].as_array().map(|a| a.iter().filter_map(Value::as_u64).collect()).unwrap_or_default()
}

fn draws(d: &Drawing, id: Id) -> bool {
    d.owners.contains(&Some(id))
}

/// A room of four walls on Level 1 (100000), two columns in it and a grid along its west side.
fn room() -> (Session, [Id; 2]) {
    let mut s = Session::new();
    run(&mut s, "wall", json!({"points": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]], "closed": true}));
    let a = id(&run(&mut s, "column", json!({"at": [2000, 3000]})));
    let b = id(&run(&mut s, "column", json!({"at": [6000, 3000]})));
    run(&mut s, "grid", json!({"start": [0, -2000], "end": [0, 8000]}));
    (s, [a, b])
}

const LEVEL: Id = 100000;

/// Drawn in the ceiling plan of `view` and not in its floor plan.
fn in_ceiling_only(s: &Session, view: Id, what: Id) {
    let (up, down) = (ceiling_plan(&s.model, view, 800, 600), plan(&s.model, view, 800, 600));
    assert!(draws(&up, what), "{what} is drawn in the ceiling plan of {view}");
    assert!(!draws(&down, what), "{what} isn't drawn in the floor plan of {view}");
}

/// Drawn in the floor plan of `view` and not in its ceiling plan.
fn in_floor_only(s: &Session, view: Id, what: Id) {
    let (up, down) = (ceiling_plan(&s.model, view, 800, 600), plan(&s.model, view, 800, 600));
    assert!(draws(&down, what), "{what} is drawn in the floor plan of {view}");
    assert!(!draws(&up, what), "{what} isn't drawn in the ceiling plan of {view}");
}

#[test]
fn a_tag_placed_in_a_ceiling_plan_is_drawn_there_and_not_in_the_floor_plan() {
    let (mut s, [a, _]) = room();
    let up = ids(&run(&mut s, "tag", json!({"ids": [a], "level": LEVEL, "ceiling": true})))[0];
    in_ceiling_only(&s, LEVEL, up);
    // The floor plan tags the same column of its own.
    let down = ids(&run(&mut s, "tag", json!({"ids": [a], "level": LEVEL})))[0];
    in_floor_only(&s, LEVEL, down);
}

#[test]
fn tag_all_in_a_ceiling_plan_counts_its_own_tags() {
    let (mut s, [a, b]) = room();
    // The issue's steps: one column tagged in the ceiling plan, then Tag All of the category there tags the other.
    run(&mut s, "tag", json!({"ids": [a], "level": LEVEL, "ceiling": true}));
    let more = ids(&run(&mut s, "tag", json!({"category": "column", "level": LEVEL, "ceiling": true})));
    assert_eq!(more.len(), 1, "the other column");
    assert!(matches!(s.model.elements.get(more[0]), Some(Element::Tag(t)) if t.host == s.model.guid(b) && t.ceiling));
    let e = err(&mut s, "tag", json!({"category": "column", "level": LEVEL, "ceiling": true}));
    assert!(e.contains("nothing to tag"), "{e}");
    // The floor plan has none of them: both are tagged there anew.
    assert_eq!(ids(&run(&mut s, "tag", json!({"category": "column", "level": LEVEL}))).len(), 2);
}

#[test]
fn dimensions_notes_lines_regions_and_spots_of_a_ceiling_plan_are_its_own() {
    let (mut s, _) = room();
    let grid = s.model.elements.iter().find_map(|(id, e)| matches!(e, Element::Grid(_)).then_some(*id)).unwrap_or_default();
    // The grid and the east wall, parallel to it.
    let east = s
        .model
        .elements
        .iter()
        .find_map(|(id, e)| matches!(e, Element::Wall(w) if w.start.0 == 8000.0 && w.end.0 == 8000.0).then_some(*id));
    let refs = json!([{"id": grid}, {"id": east, "face": "centre"}]);
    let dim = id(&run(&mut s, "dimension", json!({"refs": refs, "at": [1000, 7000], "level": LEVEL, "ceiling": true})));
    let note = id(&run(&mut s, "text", json!({"text": "GYP. BD. CLG.", "at": [4000, 1000], "view": LEVEL, "ceiling": true})));
    let line = id(&run(&mut s, "detail_line", json!({"start": [1000, 1000], "end": [3000, 1000], "view": LEVEL, "ceiling": true})));
    let region = id(&run(
        &mut s,
        "filled_region",
        json!({"view": LEVEL, "ceiling": true, "sketch": [{"start": [5000, 1000], "end": [7000, 1000]}, {"start": [7000, 1000], "end": [7000, 2000]}, {"start": [7000, 2000], "end": [5000, 2000]}, {"start": [5000, 2000], "end": [5000, 1000]}]}),
    ));
    for what in [dim, note, line, region] {
        in_ceiling_only(&s, LEVEL, what);
    }
    // Without `ceiling`, the floor plan's, as before.
    let floor = id(&run(&mut s, "text", json!({"text": "FLOOR", "at": [4000, 5000], "view": LEVEL})));
    in_floor_only(&s, LEVEL, floor);
}

#[test]
fn a_plan_views_ceiling_plan_has_its_own_annotation_too() {
    let (mut s, [a, _]) = room();
    let view = id(&run(&mut s, "duplicate_view", json!({"view": LEVEL})));
    let up = ids(&run(&mut s, "tag", json!({"ids": [a], "level": view, "ceiling": true})))[0];
    in_ceiling_only(&s, view, up);
    assert!(!draws(&ceiling_plan(&s.model, LEVEL, 800, 600), up), "not the level's own ceiling plan");
}

#[test]
fn only_a_plan_has_a_ceiling_plan() {
    let (mut s, _) = room();
    let section = id(&run(&mut s, "section", json!({"start": [-1000, 3000], "end": [9000, 3000]})));
    let e = err(&mut s, "text", json!({"text": "X", "at": [0, 0], "view": section, "ceiling": true}));
    assert!(e.contains("ceiling plan"), "{e}");
    let e = err(&mut s, "detail_line", json!({"start": [0, 0], "end": [1000, 0], "view": section, "ceiling": true}));
    assert!(e.contains("ceiling plan"), "{e}");
    // A detail group's members are drawn in its view's floor plan: it isn't placed in a ceiling plan.
    let e = err(&mut s, "detail_group", json!({"type": "Any", "at": [0, 0], "view": LEVEL, "ceiling": true}));
    assert!(e.contains("ceiling plan"), "{e}");
}

#[test]
fn a_file_keeps_which_plan_annotation_is_in() {
    let (mut s, [a, _]) = room();
    let up = ids(&run(&mut s, "tag", json!({"ids": [a], "level": LEVEL, "ceiling": true})))[0];
    let down = ids(&run(&mut s, "tag", json!({"ids": [a], "level": LEVEL})))[0];
    let text = serde_json::to_string(&*s.model).unwrap_or_default();
    let (back, left_out) = Model::read(&text).unwrap_or_else(|e| panic!("{e}"));
    assert!(left_out.is_empty(), "{left_out:?}");
    assert!(matches!(back.elements.get(up), Some(Element::Tag(t)) if t.ceiling));
    assert!(matches!(back.elements.get(down), Some(Element::Tag(t)) if !t.ceiling));
}

#[test]
fn a_tag_and_a_dimension_in_a_callout_of_a_plan_are_the_callouts() {
    let (mut s, [a, _]) = room();
    let callout = id(&run(&mut s, "detail_view", json!({"parent": LEVEL, "region": [[1000, 2000], [3000, 4000]]})));
    let tag = ids(&run(&mut s, "tag", json!({"ids": [a], "level": callout})))[0];
    let grid = s.model.elements.iter().find_map(|(id, e)| matches!(e, Element::Grid(_)).then_some(*id)).unwrap_or_default();
    let refs = json!([{"id": grid}, {"id": a, "face": "start"}]);
    let dim = id(&run(&mut s, "dimension", json!({"refs": refs, "at": [1000, 3500], "level": callout})));
    for what in [tag, dim] {
        let e = s.model.elements.get(what).unwrap_or_else(|| panic!("{what}"));
        assert_eq!(s.model.annotation_plan(e), Some(s.model.guid(callout)), "{what} is the callout's");
        assert!(!draws(&plan(&s.model, LEVEL, 800, 600), what), "{what} isn't in the level's plan");
    }
}
