//! Graphic overrides copied from one element to others, driven through the command.

use serde_json::{Value, json};

use crate::engine::Session;
use crate::graphics::{Override, graphics_of};
use crate::model::Id;

const PLAN: Id = 100000;

fn run(s: &mut Session, c: &str, p: Value) -> Value {
    s.execute(c, &p).unwrap_or_else(|e| panic!("{c} {p}: {e}"))
}

fn err(s: &mut Session, c: &str, p: Value) -> String {
    s.execute(c, &p).err().unwrap_or_else(|| panic!("{c} {p} was accepted"))
}

fn id(v: &Value) -> Id {
    v["id"].as_u64().unwrap_or_else(|| panic!("no id in {v}"))
}

/// Four walls, the first red and half see-through in Level 1's plan, the second hidden there and green.
fn walls() -> (Session, Vec<Id>) {
    let mut s = Session::new();
    let made = run(&mut s, "wall", json!({"points": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]], "closed": true}));
    let w: Vec<Id> = made["ids"].as_array().unwrap().iter().filter_map(Value::as_u64).collect();
    let elements = json!({
        (w[0].to_string()): {"projection": {"color": [255, 0, 0]}, "transparency": 50},
        (w[1].to_string()): {"hidden": true, "cut": {"color": [0, 255, 0]}},
    });
    run(&mut s, "graphics", json!({"view": PLAN, "elements": elements}));
    (s, w)
}

fn of(s: &Session, view: Id, e: Id) -> Option<Override> {
    graphics_of(&s.model, view).and_then(|g| g.elements.get(&s.model.guid(e)).cloned())
}

#[test]
fn others_are_drawn_as_the_first_and_hidden_ones_stay_hidden() {
    let (mut s, w) = walls();
    let red = of(&s, PLAN, w[0]).unwrap();
    let r = run(&mut s, "match_overrides", json!({"view": PLAN, "from": w[0], "to": [w[1], w[2]]}));
    assert_eq!((r["matched"].as_u64(), r["changed"].as_u64()), (Some(2), Some(2)));
    assert_eq!(of(&s, PLAN, w[2]), Some(red.clone()));
    assert_eq!(of(&s, PLAN, w[1]), Some(Override { hidden: true, ..red }), "its green gone, still hidden");
    assert_eq!(of(&s, PLAN, w[3]), None);
    // From one with none, none either; from a hidden one, its look and not that it is hidden.
    run(&mut s, "match_overrides", json!({"view": PLAN, "from": w[3], "to": [w[2]]}));
    assert_eq!(of(&s, PLAN, w[2]), None);
    run(&mut s, "match_overrides", json!({"view": PLAN, "from": w[1], "to": [w[3]]}));
    assert!(of(&s, PLAN, w[3]).is_some_and(|o| !o.hidden && o.transparency == 50));
}

#[test]
fn it_goes_to_another_view_and_as_an_override_itself() {
    let (mut s, w) = walls();
    let red = of(&s, PLAN, w[0]).unwrap();
    let r = run(&mut s, "match_overrides", json!({"view": "{3D}", "from": w[0], "from_view": PLAN, "to": [w[0], w[3]]}));
    let view = r["view"].as_u64().expect("the default 3D view, made by it");
    assert_eq!((of(&s, view, w[0]), of(&s, view, w[3])), (Some(red.clone()), Some(red.clone())));
    run(&mut s, "match_overrides", json!({"view": PLAN, "override": red, "to": [w[3]]}));
    assert_eq!(of(&s, PLAN, w[3]), Some(red));
}

#[test]
fn a_grids_heads_go_to_grids_alone() {
    let (mut s, w) = walls();
    let a = id(&run(&mut s, "grid", json!({"start": [0, -1000], "end": [0, 7000]})));
    let b = id(&run(&mut s, "grid", json!({"start": [4000, -1000], "end": [4000, 7000]})));
    let one = json!({(a.to_string()): {"heads": "start", "projection": {"color": [0, 0, 255]}}});
    run(&mut s, "graphics", json!({"view": PLAN, "elements": one}));
    run(&mut s, "match_overrides", json!({"view": PLAN, "from": a, "to": [b, w[2]]}));
    assert_eq!(of(&s, PLAN, b), of(&s, PLAN, a));
    assert!(of(&s, PLAN, w[2]).is_some_and(|o| o.heads.is_none() && o.projection.color.is_some()));
    // A wall's look leaves a grid's heads as they were.
    run(&mut s, "match_overrides", json!({"view": PLAN, "from": w[0], "to": [b]}));
    assert!(of(&s, PLAN, b).is_some_and(|o| o.heads.is_some() && o.transparency == 50));
}

#[test]
fn a_group_takes_it_as_its_members() {
    let (mut s, w) = walls();
    let group = id(&run(&mut s, "create_group", json!({"ids": [w[2], w[3]], "name": "Pair"})));
    run(&mut s, "match_overrides", json!({"view": PLAN, "from": w[0], "to": [group]}));
    assert!(w[2..].iter().all(|x| of(&s, PLAN, *x) == of(&s, PLAN, w[0])));
}

#[test]
fn what_it_cannot_do_is_refused() {
    let (mut s, w) = walls();
    let dependent = id(&run(&mut s, "duplicate_view", json!({"view": PLAN, "mode": "dependent"})));
    for (p, says) in [
        (json!({"view": PLAN, "to": [w[1]]}), "give `from`"),
        (json!({"view": PLAN, "from": w[0], "override": {}, "to": [w[1]]}), "give `from`"),
        (json!({"view": PLAN, "from": w[0]}), "`to` is a list"),
        (json!({"view": PLAN, "from": w[0], "to": []}), "`to` is a list"),
        (json!({"view": PLAN, "from": w[0], "to": [5]}), "no element"),
        (json!({"view": PLAN, "override": {"transparency": 101}, "to": [w[1]]}), "0 to 100"),
        (json!({"view": dependent, "override": {"halftone": true}, "to": [w[1]]}), "dependent view"),
    ] {
        let e = err(&mut s, "match_overrides", p.clone());
        assert!(e.contains(says), "{p}: {e}");
    }
}

#[test]
fn a_views_overrides_go_to_other_views_and_leave_what_they_say_of_others() {
    let (mut s, w) = walls();
    let red = of(&s, PLAN, w[0]).unwrap();
    let upper = id(&run(&mut s, "level", json!({"elevation": 3000})));
    let own = json!({(w[3].to_string()): {"halftone": true}, (w[0].to_string()): {"halftone": true}});
    run(&mut s, "graphics", json!({"view": upper, "elements": own}));
    let r = run(&mut s, "copy_view_overrides", json!({"from": PLAN, "to": [upper, "{3D}", upper, PLAN]}));
    let views = r["views"].as_array().unwrap();
    assert_eq!(views.len(), 2, "each once and not the source: {r}");
    assert!(views.iter().all(|v| v["copied"] == 2), "{r}");
    let three = views[1]["view"].as_u64().expect("the default 3D view, made by it");
    for v in [upper, three] {
        assert_eq!(of(&s, v, w[0]), Some(red.clone()), "in place of its halftone");
        assert!(of(&s, v, w[1]).is_some_and(|o| !o.hidden && o.cut.color == Some([0, 255, 0])), "the look, not that it is hidden");
    }
    assert!(of(&s, upper, w[3]).is_some_and(|o| o.halftone), "the source says nothing of it");
    run(&mut s, "copy_view_overrides", json!({"from": PLAN, "to": [upper], "hidden": true}));
    assert!(of(&s, upper, w[1]).is_some_and(|o| o.hidden));
}

#[test]
fn a_views_annotation_and_its_dependents_stay_out_of_it() {
    let (mut s, w) = walls();
    let upper = id(&run(&mut s, "level", json!({"elevation": 3000})));
    let note = id(&run(&mut s, "text", json!({"at": [1000, 1000], "text": "Here", "view": PLAN})));
    run(&mut s, "graphics", json!({"view": PLAN, "elements": {(note.to_string()): {"halftone": true}}}));
    run(&mut s, "copy_view_overrides", json!({"from": PLAN, "to": [upper]}));
    assert_eq!((of(&s, upper, note), of(&s, upper, w[0]).is_some()), (None, true));
    let dependent = id(&run(&mut s, "duplicate_view", json!({"view": PLAN, "mode": "dependent"})));
    for (p, says) in [
        (json!({"from": upper, "to": [dependent]}), "dependent view"),
        (json!({"from": dependent, "to": [PLAN]}), "name another"),
        (json!({"from": PLAN, "to": []}), "a list of 1 to"),
        (json!({"to": [upper]}), "give `from`"),
        (json!({"from": PLAN, "to": [upper], "hidden": "yes"}), "true or false"),
        (json!({"from": w[0], "to": [upper]}), "view"),
    ] {
        let e = err(&mut s, "copy_view_overrides", p.clone());
        assert!(e.contains(says), "{p}: {e}");
    }
}

#[test]
fn a_section_boxs_override_goes_to_the_other_views_box() {
    let (mut s, _) = walls();
    let a = id(&run(&mut s, "duplicate_view", json!({"view": "{3D}"})));
    let b = id(&run(&mut s, "duplicate_view", json!({"view": a})));
    let plain = id(&run(&mut s, "duplicate_view", json!({"view": a})));
    for v in [a, b] {
        run(&mut s, "section_box", json!({"view": v, "min": [0, 0, 0], "max": [5000, 5000, 3000]}));
    }
    run(&mut s, "graphics", json!({"view": a, "elements": {(a.to_string()): {"projection": {"color": [255, 0, 255]}}}}));
    run(&mut s, "copy_view_overrides", json!({"from": a, "to": [b, plain]}));
    assert_eq!(of(&s, b, b), of(&s, a, a));
    assert_eq!((of(&s, b, a), of(&s, plain, plain), of(&s, plain, a)), (None, None, None));
}
