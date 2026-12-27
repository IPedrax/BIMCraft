//! The pipe network (`network`), through the command every front end drives: nodes where pipes' ends and connectors meet,
//! the edges between them, the networks they make, the open ends and what looks wrong.

use serde_json::{Value, json};

use crate::engine::Session;

fn run(s: &mut Session, id: &str, p: Value) -> Value {
    s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"))
}

fn made(s: &mut Session, id: &str, p: Value) -> Vec<u64> {
    let r = run(s, id, p);
    match r["ids"].as_array() {
        Some(v) => v.iter().filter_map(Value::as_u64).collect(),
        None => r["id"].as_u64().into_iter().collect(),
    }
}

fn pipe(s: &mut Session, points: Value, extra: Value) -> Vec<u64> {
    let mut p = json!({"points": points});
    if let (Some(o), Some(e)) = (p.as_object_mut(), extra.as_object()) {
        o.extend(e.clone());
    }
    made(s, "pipe", p)
}

fn net(s: &mut Session, p: Value) -> Value {
    run(s, "network", p)
}

fn kinds(n: &Value) -> Vec<String> {
    n["warnings"].as_array().unwrap().iter().map(|w| w["kind"].as_str().unwrap().to_string()).collect()
}

/// A session whose pipe and conduit types join with no fittings and are of no system: networks of runs alone.
fn bare() -> Session {
    let mut s = Session::new();
    for category in ["pipe", "conduit"] {
        let names: Vec<String> = s.model.types.runs[category].keys().cloned().collect();
        for name in names {
            s.execute("type", &json!({"category": category, "name": name, "routing": null, "system": null})).unwrap();
        }
    }
    s
}

#[test]
fn pipes_end_to_end_are_one_network_with_two_open_ends() {
    let mut s = Session::new();
    let ids = pipe(&mut s, json!([[0, 0], [3000, 0], [3000, 2000]]), json!({"offset": 500, "system": "Água fria"}));
    assert_eq!(ids.len(), 2);
    let n = net(&mut s, json!({}));
    assert_eq!(n["nodes"].as_array().unwrap().len(), 3, "{n}");
    assert_eq!(n["edges"].as_array().unwrap().len(), 2);
    assert_eq!(n["groups"].as_array().unwrap().len(), 1);
    assert_eq!(n["groups"][0]["systems"], json!(["Água fria"]));
    assert_eq!(n["open"].as_array().unwrap().len(), 2, "the first pipe's start and the last's end");
    assert_eq!(n["edges"][0]["length"], 3000.0);
    assert_eq!(kinds(&n), Vec::<String>::new());
    // Nothing is stored: the model is as it was, and the command is no step to undo.
    assert_eq!(crate::engine::find("network").map(|c| c.undoable), Some(false));
}

#[test]
fn a_fixtures_connector_is_a_node_and_one_with_no_pipe_is_open() {
    let mut s = Session::new();
    let wc = made(&mut s, "component", json!({"family": "WC", "at": [0, 0]}))[0];
    // Its waste outlet is 300 mm out from the wall, through the floor.
    let drain = pipe(&mut s, json!([[0, -300], [2000, -300]]), json!({"offset": 0, "end_offset": -40, "system": "Esgoto"}))[0];
    let n = net(&mut s, json!({}));
    let groups = n["groups"].as_array().unwrap();
    let with_wc: Vec<&Value> = groups.iter().filter(|g| g["elements"].as_array().unwrap().contains(&json!(wc))).collect();
    let joined = with_wc.iter().find(|g| g["elements"].as_array().unwrap().contains(&json!(drain))).unwrap();
    assert_eq!(joined["domains"], json!(["waste"]), "{n}");
    // Open: the drain's far end and the WC's cold water inlet.
    let open: Vec<&Value> = n["open"].as_array().unwrap().iter().map(|i| &n["nodes"][i.as_u64().unwrap() as usize]).collect();
    assert_eq!(open.len(), 2, "{n}");
    assert!(open.iter().any(|x| x["joins"][0]["domain"] == "cold"), "{open:?}");
    assert!(open.iter().any(|x| x["joins"][0]["pipe"] == drain && x["joins"][0]["end"] == "end"), "{open:?}");
}

#[test]
fn a_fitting_joins_the_pipes_at_its_ends_through_it() {
    let mut s = Session::new();
    // A tee of DN 50: its ends 105 mm out from its middle along x, and one toward +y.
    let tee = made(&mut s, "component", json!({"family": "Tee", "type": "50", "at": [0, 0], "offset": 500}))[0];
    for pts in [json!([[-1000, 0], [-105, 0]]), json!([[105, 0], [1000, 0]]), json!([[0, 105], [0, 1000]])] {
        pipe(&mut s, pts, json!({"offset": 500, "system": "Água fria"}));
    }
    let n = net(&mut s, json!({}));
    assert_eq!(n["groups"].as_array().unwrap().len(), 1, "{n}");
    let through: Vec<&Value> = n["edges"].as_array().unwrap().iter().filter(|e| e["through"] == tee).collect();
    assert_eq!(through.len(), 2, "from its first end to the other two: {n}");
    assert_eq!(n["open"].as_array().unwrap().len(), 3, "the three pipes' far ends");
    assert_eq!(kinds(&n), Vec::<String>::new(), "a fitting takes its pipes' domain, so nothing is mixed");
}

#[test]
fn a_fixtures_waste_and_water_are_not_joined_through_it() {
    let mut s = Session::new();
    made(&mut s, "component", json!({"family": "WC", "at": [0, 0]}));
    let n = net(&mut s, json!({}));
    assert_eq!(n["groups"].as_array().unwrap().len(), 2, "its waste and its cold water: {n}");
    assert_eq!(n["edges"].as_array().unwrap().len(), 0);
}

#[test]
fn two_systems_in_one_network_are_warned_of_not_refused() {
    let mut s = Session::new();
    pipe(&mut s, json!([[0, 0], [2000, 0]]), json!({"offset": 500, "system": "Esgoto"}));
    pipe(&mut s, json!([[2000, 0], [4000, 0]]), json!({"offset": 500, "system": "Água fria"}));
    let n = net(&mut s, json!({}));
    assert_eq!(kinds(&n), vec!["systems_meet"], "{n}");
    assert!(n["warnings"][0]["message"].as_str().unwrap().contains("Esgoto"), "{n}");
    assert_eq!(s.model.check(), Ok(()), "a warning is no error");
    // Asked for one system, the network its pipes are in, whole.
    let only = net(&mut s, json!({"system": "Esgoto"}));
    assert_eq!(only["groups"].as_array().unwrap().len(), 1);
    assert_eq!(net(&mut s, json!({"system": "Gás"}))["groups"], json!([]));
}

#[test]
fn a_waste_and_a_cold_water_connector_in_one_network_are_warned_of() {
    let mut s = Session::new();
    made(&mut s, "component", json!({"family": "WC", "at": [0, 0]}));
    // From the WC's waste outlet straight to its cistern's inlet.
    pipe(&mut s, json!([[0, -300], [150, 0]]), json!({"offset": 0, "end_offset": 200}));
    let n = net(&mut s, json!({}));
    assert!(kinds(&n).contains(&"domains_meet".to_string()), "{n}");
}

#[test]
fn a_pipe_met_along_its_length_is_split_there_and_warned_of() {
    let mut s = bare();
    let main = pipe(&mut s, json!([[0, 0], [4000, 0]]), json!({"offset": 500}))[0];
    pipe(&mut s, json!([[1000, 0], [1000, 2000]]), json!({"offset": 500}));
    let n = net(&mut s, json!({}));
    assert_eq!(n["groups"].as_array().unwrap().len(), 1, "{n}");
    let pieces: Vec<f64> =
        n["edges"].as_array().unwrap().iter().filter(|e| e["pipe"] == main).map(|e| e["length"].as_f64().unwrap()).collect();
    assert_eq!(pieces, vec![1000.0, 3000.0], "{n}");
    assert_eq!(kinds(&n), vec!["joined_mid_run"]);
    assert_eq!(n["warnings"][0]["at"], json!([1000.0, 0.0, 500.0]));
    let pipes = s.model.elements.values().filter(|e| matches!(e, crate::model::Element::Pipe(_))).count();
    assert_eq!(pipes, 2, "the pipe stays whole");
}

#[test]
fn a_drain_that_narrows_downstream_is_warned_of() {
    let mut s = bare();
    made(&mut s, "component", json!({"family": "WC", "at": [0, 0]}));
    // The WC's waste down a 110 to a node, then on down a 50.
    pipe(&mut s, json!([[0, -300], [2000, -300]]), json!({"offset": 0, "end_offset": -40, "type": "PVC 110"}));
    pipe(&mut s, json!([[2000, -300], [4000, -300]]), json!({"offset": -40, "end_offset": -80, "type": "PVC 50"}));
    let n = net(&mut s, json!({}));
    assert_eq!(kinds(&n), vec!["smaller_downstream"], "{n}");
    // The other way round, widening as it goes down, is right.
    let mut s = bare();
    made(&mut s, "component", json!({"family": "WC", "at": [0, 0]}));
    pipe(&mut s, json!([[0, -300], [2000, -300]]), json!({"offset": 0, "end_offset": -40, "type": "PVC 50"}));
    pipe(&mut s, json!([[2000, -300], [4000, -300]]), json!({"offset": -40, "end_offset": -80, "type": "PVC 110"}));
    assert_eq!(kinds(&net(&mut s, json!({}))), Vec::<String>::new());
}

#[test]
fn the_tolerance_says_how_close_is_one_node_and_a_level_keeps_its_own() {
    let mut s = Session::new();
    pipe(&mut s, json!([[0, 0], [2000, 0]]), json!({"offset": 500}));
    pipe(&mut s, json!([[2003, 0], [4000, 0]]), json!({"offset": 500}));
    assert_eq!(net(&mut s, json!({}))["groups"].as_array().unwrap().len(), 2, "3 mm apart, past 1 mm");
    assert_eq!(net(&mut s, json!({"tolerance": 5}))["groups"].as_array().unwrap().len(), 1);
    pipe(&mut s, json!([[0, 0], [2000, 0]]), json!({"offset": 500, "level": "Level 2"}));
    assert_eq!(net(&mut s, json!({"level": "Level 2"}))["groups"].as_array().unwrap().len(), 1);
    assert_eq!(net(&mut s, json!({}))["groups"].as_array().unwrap().len(), 3);
}

#[test]
fn what_it_cant_use_is_refused_and_changes_nothing() {
    let mut s = Session::new();
    for p in [
        json!([]),
        json!({"tolerance": -1}),
        json!({"tolerance": 1000}),
        json!({"tolerance": "x"}),
        json!({"level": "nowhere"}),
        json!({"system": 5}),
        json!({"domain": "waste"}),
    ] {
        let before = s.model.clone();
        assert!(s.execute("network", &p).is_err(), "{p}");
        assert_eq!(*s.model, *before);
    }
}

#[test]
fn a_stack_standing_upright_joins_the_drain_at_its_foot() {
    let mut s = bare();
    // A stack from 2500 down to the floor (the same point twice, two heights), then a drain on from its foot.
    let stack = pipe(&mut s, json!([[0, 0], [0, 0]]), json!({"offset": 2500, "end_offset": 0, "type": "PVC 110"}))[0];
    let drain = pipe(&mut s, json!([[0, 0], [3000, 0]]), json!({"offset": 0, "end_offset": -60, "type": "PVC 110"}))[0];
    let n = net(&mut s, json!({}));
    assert_eq!(n["groups"].as_array().unwrap().len(), 1, "{n}");
    let foot = n["nodes"].as_array().unwrap().iter().find(|x| x["joins"].as_array().unwrap().len() == 2).unwrap();
    assert_eq!(foot["at"], json!([0.0, 0.0, 0.0]));
    let pipes: Vec<&Value> = foot["joins"].as_array().unwrap().iter().map(|j| &j["pipe"]).collect();
    assert!(pipes.contains(&&json!(stack)) && pipes.contains(&&json!(drain)), "{foot}");
    assert_eq!(n["edges"][0]["length"], 2500.0, "a standing pipe's length is its height");
}

#[test]
fn pipes_kilometres_across_are_refused_saying_what_to_fix_not_run_out_of_memory() {
    let mut s = Session::new();
    // A small project of three thousand pipes 1.4 km long on the diagonal: each would go in a million of the plan's
    // squares that are searched for branches along it, and all of them in billions.
    let points: Vec<Value> = (0..3000).map(|i| if i % 2 == 0 { json!([i * 10, 0]) } else { json!([i * 10 + 999_000, 999_000]) }).collect();
    let ids = pipe(&mut s, json!(points), json!({"offset": 500}));
    assert_eq!(ids.len(), 2999);
    let before = s.model.clone();
    let t = std::time::Instant::now();
    let e = s.execute("network", &json!({})).unwrap_err();
    assert!(t.elapsed().as_secs_f64() < 10.0, "{} s: a hang, not a slow machine", t.elapsed().as_secs_f64());
    assert!(e.contains(&crate::network::MAX_CELLS.to_string()) && e.contains("`level`"), "{e}");
    assert!(ids.iter().any(|id| e.contains(&format!("pipe {id}"))), "it names a pipe to look at: {e}");
    assert_eq!(*s.model, *before);
    // What it says to do works: another level's network is worked out.
    assert_eq!(net(&mut s, json!({"level": "Level 2"}))["groups"], json!([]));
}

#[test]
fn a_drain_as_long_as_a_query_takes_is_checked_in_time() {
    let mut s = Session::new();
    made(&mut s, "component", json!({"family": "WC", "at": [0, 0]}));
    // From the WC's waste outlet, a drain of nearly 100,000 pipes of a metre, close to the 200,000 points a query takes:
    // each node's pipes are found once, not by looking through all the drain's pipes for each of its nodes.
    for k in 0..10 {
        let points: Vec<Value> = (0..10_000).map(|i| json!([(k * 9_999 + i) * 1000, -300])).collect();
        pipe(&mut s, json!(points), json!({"offset": 0}));
    }
    let t = std::time::Instant::now();
    let n = net(&mut s, json!({}));
    assert!(t.elapsed().as_secs_f64() < 10.0, "{} s: a hang, not a slow machine", t.elapsed().as_secs_f64());
    assert_eq!(n["groups"][0]["elements"].as_array().map(Vec::len), Some(99_991), "the WC and its drain");
    assert_eq!(n["groups"][0]["domains"], json!(["waste"]));
    assert_eq!(kinds(&n), Vec::<String>::new());
}

/// The ids of the elements of each group of network `n`.
fn groups(n: &Value) -> Vec<Vec<u64>> {
    n["groups"]
        .as_array()
        .unwrap()
        .iter()
        .map(|g| g["elements"].as_array().unwrap().iter().map(|x| x.as_u64().unwrap()).collect())
        .collect()
}

#[test]
fn the_graph_joins_a_duct_and_its_fitting_by_their_ports() {
    let mut s = Session::new();
    run(
        &mut s,
        "family",
        json!({
            "name": "Rect Elbow", "category": "ductfitting", "kind": "bend", "types": {"A": {}},
            "connectors": [
                {"kind": "duct", "shape": "rect", "width": 400, "depth": 200, "at": [-300, 0, 0], "direction": [-1, 0, 0]},
                {"kind": "duct", "shape": "rect", "width": 400, "depth": 200, "at": [0, 300, 0], "direction": [0, 1, 0]}
            ]
        }),
    );
    let elbow = made(&mut s, "component", json!({"family": "Rect Elbow", "at": [0, 0], "offset": 2700}))[0];
    let a = made(&mut s, "duct", json!({"points": [[-3000, 0], [-300, 0]], "offset": 2700, "system": "Supply Air"}))[0];
    let b = made(&mut s, "duct", json!({"points": [[0, 300], [0, 3000]], "offset": 2700, "system": "Supply Air"}))[0];
    let n = net(&mut s, json!({"carrier": "duct"}));
    let mut all = vec![elbow, a, b];
    all.sort();
    assert_eq!(groups(&n), vec![all], "{n}");
    assert_eq!(n["groups"][0]["systems"], json!(["Supply Air"]));
    let through: Vec<&Value> = n["edges"].as_array().unwrap().iter().filter(|e| e["through"] == elbow).collect();
    assert_eq!(through.len(), 1, "the way through the elbow: {n}");
    assert_eq!(n["open"].as_array().unwrap().len(), 2, "the ducts' far ends: {n}");
    // A duct's end is named as a duct's, and its connector's shape and size come with it.
    let joined = n["nodes"].as_array().unwrap().iter().find(|x| x["joins"].as_array().unwrap().len() == 2).unwrap();
    assert!(joined["joins"].as_array().unwrap().iter().any(|j| j["duct"] == a && j["end"] == "end"), "{joined}");
    let c = joined["joins"].as_array().unwrap().iter().find(|j| j["component"] == elbow).unwrap();
    assert_eq!((c["shape"].as_str(), c["width"].as_f64(), c["depth"].as_f64()), (Some("rect"), Some(400.0), Some(200.0)), "{c}");
    // The pipe network, as before, has none of it.
    let pipes = net(&mut s, json!({}));
    assert_eq!(pipes["nodes"], json!([]), "{pipes}");
    let e = s.execute("network", &json!({"carrier": "wire"})).unwrap_err();
    assert!(e.contains("conduit") && e.contains("cabletray"), "{e}");
}

#[test]
fn a_conduit_network_is_found_as_a_pipe_one_is() {
    let mut s = bare();
    let ids = made(&mut s, "conduit", json!({"points": [[0, 0], [3000, 0], [3000, 2000]], "offset": 2500}));
    assert_eq!(ids.len(), 2);
    let n = net(&mut s, json!({"carrier": "conduit"}));
    assert_eq!(n["nodes"].as_array().unwrap().len(), 3, "{n}");
    assert_eq!(n["edges"].as_array().unwrap().len(), 2);
    assert_eq!(n["edges"][0]["length"], 3000.0);
    assert_eq!(n["edges"][0]["conduit"], ids[0], "{n}");
    assert_eq!(groups(&n).len(), 1);
    assert_eq!(n["open"].as_array().unwrap().len(), 2);
    assert_eq!(kinds(&n), Vec::<String>::new());
    // A branch drawn to the first one's length, with no fitting, splits it in the network and is warned of, as a pipe's is.
    made(&mut s, "conduit", json!({"points": [[1500, 0], [1500, -2000]], "offset": 2500}));
    let n = net(&mut s, json!({"carrier": "conduit"}));
    assert_eq!(n["edges"].as_array().unwrap().len(), 4, "{n}");
    assert_eq!(kinds(&n), ["joined_mid_run"], "{n}");
    assert!(n["warnings"][0]["message"].as_str().unwrap().contains("conduit"), "{n}");
}

#[test]
fn carriers_never_join_each_other() {
    let mut s = Session::new();
    // Four carriers' runs from one point: a pipe, a conduit, a duct and a cable tray.
    let mut by = Vec::new();
    for (command, points) in [
        ("pipe", json!([[0, 0], [3000, 0]])),
        ("conduit", json!([[3000, 0], [6000, 0]])),
        ("duct", json!([[3000, 0], [3000, 3000]])),
        ("cable_tray", json!([[3000, 0], [3000, -3000]])),
    ] {
        by.push(made(&mut s, command, json!({"points": points, "offset": 2500}))[0]);
    }
    for (carrier, id) in ["pipe", "conduit", "duct", "cabletray"].into_iter().zip(&by) {
        let n = net(&mut s, json!({"carrier": carrier}));
        assert_eq!(groups(&n), vec![vec![*id]], "{carrier}: {n}");
        assert_eq!(n["open"].as_array().unwrap().len(), 2, "{carrier}: both its ends are open: {n}");
        assert!(n["nodes"].as_array().unwrap().iter().all(|x| x["joins"].as_array().unwrap().len() == 1), "{carrier}: {n}");
    }
    // The ports index holds all four there, each of its carrier.
    let mut carriers: Vec<_> = s.model.ports().near([3000.0, 0.0, 2500.0]).iter().map(|p| p.carrier).collect();
    carriers.sort();
    carriers.dedup();
    assert_eq!(carriers.len(), 4, "{carriers:?}");
}

#[test]
fn fittings_the_solver_placed_join_their_pipes_at_the_joint_with_no_loop_or_warning() {
    let mut s = Session::new();
    // An L and a branch onto its first leg: an elbow at the corner, a tee splitting the leg.
    pipe(&mut s, json!([[0, 0], [3000, 0], [3000, 2000]]), json!({"type": "PVC Water"}));
    pipe(&mut s, json!([[1500, 0], [1500, -1500]]), json!({"type": "PVC Water"}));
    let n = net(&mut s, json!({}));
    assert_eq!(kinds(&n), Vec::<String>::new(), "{n}");
    assert_eq!(n["groups"].as_array().unwrap().len(), 1, "{n}");
    // A tree: one edge fewer than its nodes, so no second way round a joint through a fitting's connectors.
    let (nodes, edges) = (n["nodes"].as_array().unwrap().len(), n["edges"].as_array().unwrap().len());
    assert_eq!(edges + 1, nodes, "{n}");
    // The pipes' open ends are the three far ends.
    assert_eq!(n["open"].as_array().unwrap().len(), 3, "{n}");
}
