//! Railings, open edges, stairs and ramps held to a building code's rules for guards and handrails.

use serde_json::{Value, json};

use crate::engine::Session;
use crate::railings::starters::{GLASS, MESH, MIDDLE, PERFORATED, PICKETS, PIPE, RAMP, TYPES, WALL};

fn run(s: &mut Session, id: &str, p: Value) -> Value {
    s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"))
}

/// A project held to the IBC, with the starter library's railings.
fn session() -> Session {
    let mut s = Session::new();
    run(&mut s, "building_code", json!({"set": "ibc"}));
    run(&mut s, "starters", json!({"category": "railing", "names": TYPES}));
    s
}

/// The rules railing `id` breaks, each with its value.
fn broken(s: &mut Session, id: &Value) -> Vec<(String, f64)> {
    let r = run(s, "code_check", json!({"ids": [id]}));
    let all = r["elements"].as_array().unwrap().iter().flat_map(|e| e["findings"].as_array().unwrap().clone());
    all.map(|f| (f["rule"].as_str().unwrap().to_string(), f["value"].as_f64().unwrap())).collect()
}

fn rules(s: &mut Session, id: &Value) -> Vec<String> {
    broken(s, id).into_iter().map(|f| f.0).collect()
}

/// A stair of two flights side by side, 4 feet wide, its well on the right.
fn stair(s: &mut Session, y: f64) -> Value {
    let path = json!([{"to": [0, y + 2500.0]}, {"to": [1400, y + 2500.0], "landing": true}, {"to": [1400, y]}]);
    run(s, "stair", json!({"start": [0, y], "path": path, "width": 1220, "tread": 280}))["id"].clone()
}

#[test]
fn a_low_rail_with_wide_gaps_is_told_what_to_change() {
    let mut s = session();
    let t = json!({"category": "railing", "name": "Low", "rails": [{"name": "Top", "width": 50, "depth": 50, "height": 500}],
        "posts": [{"name": "Bar", "kind": "baluster", "width": 20, "depth": 20, "spacing": 420, "top": "Top"}]});
    run(&mut s, "type", t.clone());
    let id = run(&mut s, "railing", json!({"path": [[0, 0], [4000, 0]], "type": "Low"}))["ids"][0].clone();
    assert_eq!(broken(&mut s, &id), [("guard_min".to_string(), 500.0), ("opening".to_string(), 400.0)]);
    // Said on the element, as a stair's findings are.
    let n = id.as_u64().unwrap();
    let e = crate::commands::element_json(&s.model, n);
    assert_eq!(e["code_check"], "Outside 2 rules", "{e}");
    // No building code, forgiving numbers: a rail that low is still told.
    run(&mut s, "building_code", json!({"set": "generic"}));
    assert_eq!(rules(&mut s, &id), ["guard_min", "opening"]);
}

#[test]
fn the_ready_made_guards_and_handrails_are_inside_the_ibc_on_a_stair_and_a_ramp() {
    let mut s = session();
    let st = stair(&mut s, 0.0);
    let ramp = run(&mut s, "ramp", json!({"start": [9000, 0], "end": [9000, 100], "height": 800}))["id"].clone();
    for name in [PICKETS, GLASS, MESH, PERFORATED, WALL, MIDDLE] {
        for p in [json!({"host": st, "side": "right", "type": name}), json!({"path": [[0, 9000], [5000, 9000]], "type": name})] {
            let id = run(&mut s, "railing", p.clone())["ids"][0].clone();
            assert_eq!(broken(&mut s, &id), [], "{name} {p}");
            run(&mut s, "undo", json!({}));
        }
    }
    let id = run(&mut s, "railing", json!({"host": ramp, "side": "left", "type": RAMP}))["ids"][0].clone();
    assert_eq!(broken(&mut s, &id), []);
    // And with no building code picked, which holds them to its general numbers.
    run(&mut s, "building_code", json!({"set": "generic"}));
    for name in [PICKETS, GLASS, MESH, PERFORATED, WALL, MIDDLE] {
        let id = run(&mut s, "railing", json!({"host": st, "side": "right", "type": name}))["ids"][0].clone();
        assert_eq!(broken(&mut s, &id), [], "{name}");
        run(&mut s, "undo", json!({}));
    }
    run(&mut s, "building_code", json!({"set": "ibc"}));
    // Three pipes are for where the public doesn't go: a ball passes between them.
    let id = run(&mut s, "railing", json!({"path": [[0, 9000], [5000, 9000]], "type": PIPE}))["ids"][0].clone();
    assert_eq!(rules(&mut s, &id), ["opening"]);
}

#[test]
fn a_handrail_is_checked_for_height_grip_clearance_run_on_and_ends() {
    let mut s = session();
    let st = stair(&mut s, 0.0);
    let on = |s: &mut Session, rail: Value| {
        let mut r = json!({"name": "Hand", "shape": "circle", "width": 38.1, "height": 914.4, "at_posts": "beside", "role": "handrail",
            "bracket": {"to": "wall", "spacing": 1200, "reach": 57.15}, "run_on": "code"});
        for (k, v) in rail.as_object().unwrap() {
            r[k] = v.clone();
        }
        run(s, "type", json!({"category": "railing", "name": "H", "rails": [r]}));
        let id = run(s, "railing", json!({"host": st, "side": "left", "type": "H"}))["ids"][0].clone();
        let found = rules(s, &id);
        run(s, "undo", json!({}));
        run(s, "undo", json!({}));
        found
    };
    assert_eq!(on(&mut s, json!({})), Vec::<String>::new());
    assert_eq!(on(&mut s, json!({"height": 800})), ["handrail_min"]);
    assert_eq!(on(&mut s, json!({"height": 1000})), ["handrail_max"]);
    assert_eq!(on(&mut s, json!({"width": 25.4})), ["grip_min"]);
    assert_eq!(on(&mut s, json!({"width": 76.2, "bracket": {"to": "wall", "spacing": 1200, "reach": 100}})), ["grip_max"]);
    assert_eq!(on(&mut s, json!({"shape": "rectangle", "width": 38.1, "depth": 140})), ["perimeter_max", "across_max"]);
    assert_eq!(on(&mut s, json!({"bracket": {"to": "wall", "spacing": 1200, "reach": 40}})), ["wall_clearance"]);
    assert_eq!(on(&mut s, json!({"run_on": {"top": 100, "bottom": 1, "ends": "wall"}})), ["extension_top"]);
    assert_eq!(on(&mut s, json!({"run_on": {"top": 304.8, "bottom": 0.5, "ends": "wall"}})), ["extension_bottom_treads"]);
    assert_eq!(on(&mut s, json!({"run_on": {"top": 304.8, "bottom": 1}})), ["returned"]);
    // One far out from its wall matters where the stair is no wider than it has to be: 48 inches less what is over the 4 1/2.
    assert_eq!(on(&mut s, json!({"bracket": {"to": "wall", "spacing": 1200, "reach": 150}})), Vec::<String>::new());
    assert_eq!(on(&mut s, json!({"bracket": {"to": "wall", "spacing": 1200, "reach": 250}})), ["projection_max"]);
}

#[test]
fn a_bottom_rail_high_over_the_steps_lets_a_ball_in_at_the_corner_of_a_step() {
    let mut s = session();
    let st = stair(&mut s, 0.0);
    let mut at = |height: f64, host: bool| {
        run(
            &mut s,
            "type",
            json!({"category": "railing", "name": "B", "rails": [
                {"name": "Top", "width": 40, "depth": 40, "height": 1070}, {"name": "Bottom", "width": 40, "depth": 40, "height": height}],
                "posts": [{"name": "Bar", "kind": "baluster", "width": 15, "depth": 15, "spacing": 110, "bottom": "Bottom", "top": "Top"}]}),
        );
        let p =
            if host { json!({"host": st, "side": "right", "type": "B"}) } else { json!({"path": [[0, 9000], [5000, 9000]], "type": "B"}) };
        let id = run(&mut s, "railing", p)["ids"][0].clone();
        let found = rules(&mut s, &id);
        run(&mut s, "undo", json!({}));
        found
    };
    assert_eq!(at(65.0, true), Vec::<String>::new(), "low over the nosings, a 6 inch ball stays out");
    assert_eq!(at(170.0, true), ["triangle"]);
    // Level, it is an opening like any other.
    assert_eq!(at(130.0, false), Vec::<String>::new());
    assert_eq!(at(170.0, false), ["opening"]);
}

#[test]
fn the_edges_of_a_mezzanine_with_no_guard_are_listed_until_a_railing_a_parapet_or_a_wall_stands_there() {
    let mut s = session();
    run(&mut s, "floor", json!({"boundary": [[-2000, -2000], [12000, -2000], [12000, 10000], [-2000, 10000]], "level": "Level 1"}));
    let floor = run(
        &mut s,
        "floor",
        json!({"boundary": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]], "level": "Level 2",
        "openings": [[[3000, 2000], [5000, 2000], [5000, 4000], [3000, 4000]]]}),
    )["id"]
        .clone();
    let check = |s: &mut Session| run(s, "guard_check", json!({"ids": [floor]}))["edges"].as_array().unwrap().clone();
    let all = check(&mut s);
    assert_eq!(all.len(), 8, "four sides, and four of the opening: {all:?}");
    assert!(all.iter().all(|e| e["on"] == floor && e["drop"].as_f64().unwrap() > 2000.0), "{all:?}");
    let long: f64 = all.iter().map(|e| e["length"].as_f64().unwrap()).sum();
    assert!((long - 36000.0).abs() < 1.0, "{long}");
    // A wall up to it from under and past it, along one side; a low one and a high one along two others; a railing round the opening.
    let at = |s: &mut Session, a: [f64; 2], b: [f64; 2], level: &str, height: f64| {
        run(s, "wall", json!({"points": [a, b], "level": level, "height": height}));
    };
    at(&mut s, [0.0, 0.0], [8000.0, 0.0], "Level 2", 2700.0);
    at(&mut s, [8000.0, 0.0], [8000.0, 6000.0], "Level 2", 1100.0);
    at(&mut s, [8000.0, 6000.0], [0.0, 6000.0], "Level 2", 600.0);
    let ring = json!([[3000, 2000], [5000, 2000], [5000, 4000], [3000, 4000], [3000, 2000]]);
    run(&mut s, "railing", json!({"path": ring, "level": "Level 2", "type": PICKETS}));
    let left = check(&mut s);
    assert_eq!(left.len(), 2, "{left:?}");
    let low = left.iter().find(|e| e["parapet"].as_f64().unwrap() > 0.0).unwrap();
    assert!((low["parapet"].as_f64().unwrap() - 600.0).abs() < 1.0 && low["message"].as_str().unwrap().contains("raise it"), "{low}");
    // Each its whole side but where its neighbours' ends stand: what runs along one edge guards none round the corner.
    for (e, long) in left.iter().map(|e| (e, if e["parapet"] == 0.0 { 6000.0 } else { 8000.0 })) {
        assert!((e["length"].as_f64().unwrap() - long).abs() < 450.0, "{e}");
    }
    // A handrail alone guards nothing; a guard does.
    let handrail = run(&mut s, "railing", json!({"path": [[0, 6000], [0, 0]], "level": "Level 2", "type": WALL}))["ids"][0].clone();
    assert_eq!(check(&mut s).len(), 2);
    run(&mut s, "modify", json!({"id": handrail, "type": PICKETS}));
    assert_eq!(check(&mut s).len(), 1);
    // A floor close under it is no drop.
    run(
        &mut s,
        "floor",
        json!({"boundary": [[-1500, 5900], [9000, 5900], [9000, 8000], [-1500, 8000]], "level": "Level 2", "offset": -400}),
    );
    assert_eq!(check(&mut s), Vec::<Value>::new());
}

#[test]
fn a_step_down_near_a_deep_drop_and_a_panel_between_posts() {
    let mut s = session();
    let floor = |s: &mut Session, x: [f64; 2], offset: f64| {
        let ring = json!([[x[0], 0], [x[1], 0], [x[1], 4000], [x[0], 4000]]);
        run(s, "floor", json!({"boundary": ring, "level": "Level 2", "offset": offset}))["id"].clone()
    };
    let one = floor(&mut s, [0.0, 4000.0], 0.0);
    let sides = |s: &mut Session| run(s, "guard_check", json!({"ids": [one]}))["edges"].as_array().unwrap().len();
    // A ledge 500 down and 600 wide: the drop past it is within reach of the edge. One 1200 wide keeps it off.
    let ledge = floor(&mut s, [4000.0, 4600.0], -500.0);
    assert_eq!(sides(&mut s), 4);
    run(&mut s, "delete", json!({"ids": [ledge]}));
    floor(&mut s, [4000.0, 5200.0], -500.0);
    assert_eq!(sides(&mut s), 3);
    // The project's first panel railing: nothing passes the panel, and only the gap under it counts.
    let id = run(&mut s, "railing", json!({"path": [[0, 0], [4000, 0]], "level": "Level 2", "type": "Panel Railing - 1000mm"}))["ids"][0]
        .clone();
    assert_eq!(rules(&mut s, &id), ["guard_min"]);
    // A type of one height and one spacing, with no parts of its own, guards an edge as any other.
    run(&mut s, "delete", json!({"ids": [id]}));
    run(&mut s, "railing", json!({"path": [[0, 0], [4000, 0]], "level": "Level 2", "type": "Railing - 1000mm"}));
    assert_eq!(sides(&mut s), 2);
}

#[test]
fn a_steep_stair_that_comes_up_to_an_edge_opens_it() {
    let mut s = session();
    let ring = json!([[0, 0], [4000, 0], [4000, 4000], [0, 4000]]);
    let floor = run(&mut s, "floor", json!({"boundary": ring, "level": "Level 2"}))["id"].clone();
    run(&mut s, "building_code", json!({"set": "generic"}));
    run(&mut s, "building_code", json!({"rules": {"guards": {"drop": 762.0, "drop_within": 914.4}}}));
    // Its steps go down 860 mm within the reach the drop is looked for in.
    run(&mut s, "stair", json!({"start": [7200, 2000], "end": [4000, 2000], "width": 1000, "tread": 220}));
    let all = run(&mut s, "guard_check", json!({"ids": [floor]}))["edges"].as_array().unwrap().clone();
    let open: f64 = all.iter().map(|e| e["length"].as_f64().unwrap()).sum();
    assert!((open - 15000.0).abs() < 450.0, "{open}: {all:?}");
}

#[test]
fn a_shaft_opens_an_edge_and_a_floor_beside_a_floor_does_not() {
    let mut s = session();
    let one = run(&mut s, "floor", json!({"boundary": [[0, 0], [4000, 0], [4000, 4000], [0, 4000]], "level": "Level 2"}))["id"].clone();
    run(&mut s, "floor", json!({"boundary": [[4000, 0], [8000, 0], [8000, 4000], [4000, 4000]], "level": "Level 2"}));
    let edges = |s: &mut Session| run(s, "guard_check", json!({"ids": [one]}))["edges"].as_array().unwrap().len();
    assert_eq!(edges(&mut s), 3, "the side they share is no edge");
    run(&mut s, "shaft", json!({"boundary": [[1000, 1000], [2000, 1000], [2000, 2000], [1000, 2000]], "level": "Level 1", "height": 4000}));
    assert_eq!(edges(&mut s), 7);
}

#[test]
fn a_stair_and_a_ramp_say_which_side_is_short_of_what() {
    let mut s = session();
    let lacks = |s: &mut Session, id: &Value| {
        let r = run(s, "guard_check", json!({"ids": [id]}));
        let row = |x: &Value| format!("{} {}", x["side"].as_str().unwrap_or("middle"), x["lacks"].as_str().unwrap());
        r["stairs"].as_array().unwrap().iter().map(row).collect::<Vec<_>>()
    };
    let st = stair(&mut s, 0.0);
    assert_eq!(lacks(&mut s, &st), ["left guard", "left handrail", "right guard", "right handrail"]);
    run(&mut s, "railing", json!({"host": st, "side": "left", "type": PICKETS}));
    run(&mut s, "railing", json!({"host": st, "side": "right", "type": MIDDLE}));
    assert_eq!(lacks(&mut s, &st), ["right guard"]);
    // A wide one is due a handrail up the middle.
    let wide =
        run(&mut s, "stair", json!({"start": [9000, 0], "end": [9000, 100], "width": 2400, "railings": {"type": PICKETS}}))["id"].clone();
    assert_eq!(lacks(&mut s, &wide), ["middle middle"]);
    // A ramp that hardly rises needs neither; one that does needs handrails, and guards once it is high.
    let low = run(&mut s, "ramp", json!({"start": [20000, 0], "end": [20000, 100], "height": 150}))["id"].clone();
    let mid = run(&mut s, "ramp", json!({"start": [30000, 0], "end": [30000, 100], "height": 600}))["id"].clone();
    let high =
        run(&mut s, "ramp", json!({"start": [40000, 0], "end": [40000, 100], "height": 1500, "railings": {"type": RAMP}}))["id"].clone();
    assert_eq!(lacks(&mut s, &low), Vec::<String>::new());
    assert_eq!(lacks(&mut s, &mid), ["left handrail", "right handrail"]);
    assert_eq!(lacks(&mut s, &high), ["left guard", "right guard"]);
    // The generic code asks for none of it but a guard over a deep drop.
    run(&mut s, "building_code", json!({"set": "generic"}));
    assert_eq!(lacks(&mut s, &mid), Vec::<String>::new());
}
