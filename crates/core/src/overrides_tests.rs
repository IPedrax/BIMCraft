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
