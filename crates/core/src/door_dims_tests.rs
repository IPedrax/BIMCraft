//! Automatic door-position dimensions: `auto` on `dimension`, validation, copies dropping it, and the
//! host replanning it after commands in the same undo step.

use serde_json::{Value, json};

use crate::engine::Session;

fn run(s: &mut Session, c: &str, p: Value) -> Value {
    s.execute(c, &p).unwrap_or_else(|e| panic!("{c} {p}: {e}"))
}

fn err(s: &mut Session, c: &str, p: Value) -> String {
    s.execute(c, &p).err().unwrap_or_else(|| panic!("{c} {p} was accepted"))
}

fn element(s: &mut Session, id: u64) -> Value {
    run(s, "elements", json!({}))["elements"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["id"] == id)
        .cloned()
        .unwrap_or_else(|| panic!("no element {id}"))
}

fn dimension_count(s: &mut Session) -> usize {
    run(s, "elements", json!({"category": "dimension"}))["count"].as_u64().unwrap() as usize
}

/// An interior vertical wall x = 0 from y = 0 to 4000 with a door at y = 2000, and a free horizontal wall
/// y = 0 through it; another horizontal wall y = 4000 when `other` is true. Returns (host, adjacent, second, door).
fn corner(s: &mut Session, other: bool) -> (u64, u64, Option<u64>, u64) {
    let host = run(s, "wall", json!({"points": [[0, 0], [0, 4000]], "type": "Interior - 100mm"}))["ids"][0].as_u64().unwrap();
    // The adjacent walls stay to the left of the host wall, so moves never drag a join across it.
    let adjacent = run(s, "wall", json!({"points": [[-2000, 0], [-100, 0]], "type": "Interior - 100mm"}))["ids"][0].as_u64().unwrap();
    let second = other
        .then(|| run(s, "wall", json!({"points": [[-2000, 4000], [-100, 4000]], "type": "Interior - 100mm"}))["ids"][0].as_u64().unwrap());
    let door = run(s, "door", json!({"at": [0, 2000]}))["id"].as_u64().unwrap();
    (host, adjacent, second, door)
}

fn make_auto(s: &mut Session, door: u64) -> (u64, Value) {
    let plan = run(s, "door_dimension_plan", json!({"door": door}));
    assert_eq!(plan["ok"], json!(true), "{plan}");
    let made = run(
        s,
        "dimension",
        json!({
            "refs": plan["refs"],
            "at": plan["at"],
            "type": "Diagonal - 2.5mm Arial",
            "prefix": "P",
            "suffix": "S",
            "marker": "bimcraft-scripts:10",
            "auto": {"kind": "door_position", "door": door},
        }),
    );
    (made["id"].as_u64().unwrap(), plan)
}

#[test]
fn auto_is_stored_listed_edited_and_cleared() {
    let mut s = Session::new();
    let (_, _, _, door) = corner(&mut s, false);
    let door_guid = element(&mut s, door)["guid"].clone();
    let (id, plan) = make_auto(&mut s, door);
    let auto = json!({"kind": "door_position", "door": door_guid});
    let made = element(&mut s, id);
    assert_eq!(made["auto"], auto, "{made}");
    assert_eq!(made["marker"], json!("bimcraft-scripts:10"));
    assert_eq!((made["prefix"].clone(), made["suffix"].clone()), (json!("P"), json!("S")));
    assert_eq!(made["type"], json!("Diagonal - 2.5mm Arial"));
    assert_eq!(made["values"], plan["values"]);
    // A plain dimension has no `auto` key; with `id`, a missing `auto` keeps it, null clears it and an object sets it.
    let plain = run(&mut s, "dimension", json!({"refs": plan["refs"], "at": [0, 900]}));
    let plain_e = element(&mut s, plain["id"].as_u64().unwrap());
    assert!(plain_e.get("auto").is_none(), "{plain_e}");
    assert_eq!(plain["auto"], Value::Null);
    let edited = run(&mut s, "dimension", json!({"id": id, "at": [0, 850], "marker": "other"}));
    assert_eq!(edited["auto"], auto, "{edited}");
    let edited_e = element(&mut s, id);
    assert_eq!((edited_e["auto"].clone(), edited_e["marker"].clone()), (auto.clone(), json!("other")));
    let before = element(&mut s, id);
    let cleared = run(&mut s, "dimension", json!({"id": id, "auto": null}));
    assert_eq!(cleared["auto"], Value::Null, "{cleared}");
    let after = element(&mut s, id);
    assert!(after.get("auto").is_none(), "{after}");
    assert_eq!((after["refs"].clone(), after["at"].clone()), (before["refs"].clone(), before["at"].clone()), "refs and at stay");
    assert_eq!(after["marker"], json!("other"), "marker stays");
    let set = run(&mut s, "dimension", json!({"id": id, "auto": {"kind": "door_position", "door": door}}));
    assert_eq!(set["auto"], auto);
    assert_eq!(element(&mut s, id)["auto"], auto);
    // The rule is additive in format 22 and survives a save and read.
    let text = s.model.to_json().unwrap();
    let (back, left_out) = crate::model::Model::read(&text).unwrap_or_else(|e| panic!("{e}"));
    assert!(left_out.is_empty(), "{left_out:?}");
    assert_eq!(back.format, crate::model::FORMAT);
    assert_eq!(crate::element_json(&back, id)["auto"], auto);
}

#[test]
fn auto_parameter_and_references_are_validated() {
    let mut s = Session::new();
    let (host, adjacent, _, door) = corner(&mut s, false);
    let plan = run(&mut s, "door_dimension_plan", json!({"door": door}));
    let refs = plan["refs"].clone();
    let at = plan["at"].clone();
    let try_auto = |s: &mut Session, auto: Value| err(s, "dimension", json!({"refs": refs, "at": at, "auto": auto}));
    for (auto, what) in [
        (json!("x"), "`auto`"),
        (json!({"kind": "other", "door": door}), "`auto.kind`"),
        (json!({"kind": "door_position", "door": door, "extra": true}), "extra"),
        (json!({"kind": "door_position"}), "`auto.door`"),
        (json!({"kind": "door_position", "door": host}), "`auto.door` must name a door"),
        (json!({"kind": "door_position", "door": 999999}), "`auto.door` is an unknown element"),
    ] {
        let e = try_auto(&mut s, auto);
        assert!(e.contains(what), "expected `{what}` in: {e}");
    }
    // Not aligned.
    let e = err(&mut s, "dimension", json!({"refs": refs, "at": at, "kind": "linear", "auto": {"kind": "door_position", "door": door}}));
    assert!(e.contains("`auto`") && e.contains("aligned"), "{e}");
    // References: a jamb of the door and a face of a wall other than the host wall, parallel and on its level.
    let with_refs = |s: &mut Session, r: Value, level: Option<&str>| {
        let mut p = json!({"refs": r, "at": at, "auto": {"kind": "door_position", "door": door}});
        if let Some(level) = level {
            p["level"] = json!(level);
        }
        err(s, "dimension", p)
    };
    let door_guid = element(&mut s, door)["guid"].clone();
    let e = with_refs(&mut s, json!([{"id": door, "face": "start"}, {"id": adjacent, "face": "start"}]), None);
    assert!(e.contains("`auto`") && e.contains("parallel"), "{e}");
    let e = with_refs(&mut s, json!([{"id": door, "face": "start"}, {"id": host, "face": "left"}]), None);
    assert!(e.contains("`auto`") && e.contains("own wall"), "{e}");
    let e = with_refs(&mut s, json!([{"id": door_guid, "face": "start"}, {"id": door, "face": "end"}]), None);
    assert!(e.contains("`auto`") && e.contains("wall face"), "{e}");
    let e = with_refs(&mut s, json!([{"id": door, "face": "centre"}, {"id": adjacent, "face": "left"}]), None);
    assert!(e.contains("`auto`") && e.contains("jamb"), "{e}");
    let e = with_refs(&mut s, refs.clone(), Some("Level 2"));
    assert!(e.contains("`auto`") && e.contains("level"), "{e}");
    // One automatic dimension per door; a plain dimension may still use the same references.
    let (id, _) = make_auto(&mut s, door);
    let e = err(&mut s, "dimension", json!({"refs": refs, "at": at, "auto": {"kind": "door_position", "door": door}}));
    assert!(e.contains("another automatic door dimension already tracks door") && e.contains(&id.to_string()), "{e}");
    assert!(e.contains(&door.to_string()), "{e}");
    let _plain = run(&mut s, "dimension", json!({"refs": refs, "at": at}));
    // Editing an auto dimension to a kind it cannot be is refused and keeps the model.
    let e = err(&mut s, "dimension", json!({"id": id, "kind": "linear", "auto": {"kind": "door_position", "door": door}}));
    assert!(e.contains("`auto`") && e.contains("aligned"), "{e}");
    assert_eq!(element(&mut s, id)["kind"], json!("aligned"));
}

#[test]
fn copying_a_dimension_drops_auto_and_keeps_the_marker() {
    let mut s = Session::new();
    let (_, _, _, door) = corner(&mut s, false);
    let (id, _) = make_auto(&mut s, door);
    let original = element(&mut s, id);
    let copied = run(&mut s, "copy", json!({"ids": [id], "by": [100, 100]}))["ids"][0].as_u64().unwrap();
    let copy = element(&mut s, copied);
    assert_ne!(copied, id);
    assert!(copy.get("auto").is_none(), "a copied dimension is an ordinary associative one: {copy}");
    assert_eq!(copy["marker"], original["marker"]);
    assert_eq!(copy["prefix"], original["prefix"]);
    assert_eq!(copy["refs"], original["refs"]);
    assert_eq!(element(&mut s, id)["auto"], original["auto"], "the original keeps its rule");
}

#[test]
fn auto_replans_when_the_door_moves_in_the_same_undo_step() {
    let mut s = Session::new();
    let (host, _, _, door) = corner(&mut s, false);
    let _ = host;
    let (id, _) = make_auto(&mut s, door);
    let before = element(&mut s, id);
    assert_eq!(before["values"], json!([1500.0]), "{before}");
    let steps = s.history().len();
    run(&mut s, "modify", json!({"id": door, "offset": 2100}));
    assert_eq!(s.history().len(), steps + 1, "the move and the replanned dimension are one undo step");
    let after = element(&mut s, id);
    assert_eq!(after["values"], json!([1600.0]), "the door moved 100 mm away from the adjacent wall: {after}");
    assert_eq!(after["refs"][0]["face"], json!("start"));
    assert_eq!(after["refs"][1]["id"], before["refs"][1]["id"]);
    assert_ne!(after["at"], before["at"], "{after}");
    assert_eq!(after["marker"], json!("bimcraft-scripts:10"));
    assert_eq!(
        (after["prefix"].clone(), after["suffix"].clone(), after["type"].clone()),
        (json!("P"), json!("S"), json!("Diagonal - 2.5mm Arial"))
    );
    assert_eq!(after["auto"], before["auto"]);
    assert!(s.model.check().is_ok(), "{:?}", s.model.check());
    // Undo takes the door and the dimension back together.
    run(&mut s, "undo", json!({}));
    let undone = element(&mut s, id);
    assert_eq!(
        (undone["refs"].clone(), undone["at"].clone(), undone["values"].clone()),
        (before["refs"].clone(), before["at"].clone(), before["values"].clone())
    );
    assert_eq!(element(&mut s, door)["at"], json!([0.0, 2000.0]));
}

#[test]
fn auto_replans_when_walls_move_or_the_host_wall_moves() {
    // Moving the adjacent wall closer changes the value and keeps its face reference.
    let mut s = Session::new();
    let (_, adjacent, _, door) = corner(&mut s, false);
    let (id, _) = make_auto(&mut s, door);
    let before = element(&mut s, id);
    run(&mut s, "move", json!({"ids": [adjacent], "by": [0, 300]}));
    let after = element(&mut s, id);
    assert_eq!(after["values"], json!([1200.0]), "{after}");
    assert_eq!(after["refs"], before["refs"]);
    assert_ne!(after["at"], before["at"]);
    assert!(s.model.check().is_ok());
    // Another wall becomes nearer: the references and the side move to it.
    let mut s = Session::new();
    let (_, adjacent, second, door) = corner(&mut s, true);
    let second = second.unwrap();
    let (id, _) = make_auto(&mut s, door);
    let before = element(&mut s, id);
    assert_eq!(before["values"], json!([1500.0]));
    run(&mut s, "move", json!({"ids": [adjacent], "by": [0, -100]}));
    let after = element(&mut s, id);
    assert_eq!(after["values"], json!([1500.0]), "{after}");
    assert_eq!(after["refs"][0]["face"], json!("end"), "{after}");
    assert_eq!(after["refs"][1]["id"], element(&mut s, second)["guid"], "{after}");
    assert_ne!(after["refs"], before["refs"]);
    assert!(s.model.check().is_ok());
    // Moving the host wall (with its door) moves the line without changing the distance.
    let mut s = Session::new();
    let host = run(&mut s, "wall", json!({"points": [[0, 0], [0, 4000]], "type": "Interior - 100mm"}))["ids"][0].as_u64().unwrap();
    run(&mut s, "wall", json!({"points": [[-2000, 0], [-100, 0]], "type": "Interior - 100mm"}));
    let door = run(&mut s, "door", json!({"at": [0, 2000]}))["id"].as_u64().unwrap();
    let (id, _) = make_auto(&mut s, door);
    let before = element(&mut s, id);
    run(&mut s, "move", json!({"ids": [host], "by": [500, 0]}));
    let after = element(&mut s, id);
    assert_eq!(after["values"], before["values"], "{after}");
    assert_eq!(after["refs"], before["refs"]);
    assert!((after["at"][0].as_f64().unwrap() - before["at"][0].as_f64().unwrap() - 500.0).abs() <= 1.0, "{after}");
    assert!(s.model.check().is_ok());
}

#[test]
fn deleting_the_door_host_or_referenced_wall_prunes_the_auto_dimension() {
    let mut s = Session::new();
    let (_host, adjacent, _, door) = corner(&mut s, false);
    let (id, _) = make_auto(&mut s, door);
    let wall_count = run(&mut s, "elements", json!({"category": "wall"}))["count"].as_u64().unwrap();
    run(&mut s, "delete", json!({"ids": [adjacent]}));
    assert_eq!(dimension_count(&mut s), 0, "one of the two references is gone, so the dimension goes");
    assert!(run(&mut s, "elements", json!({"category": "door"}))["count"].as_u64().unwrap() > 0, "the door stays");
    assert_eq!(run(&mut s, "elements", json!({"category": "wall"}))["count"], json!(wall_count - 1));
    assert_eq!(
        run(&mut s, "elements", json!({"category": "dimension"}))["elements"].as_array().unwrap().iter().filter(|e| e["id"] == id).count(),
        0
    );
    // Deleting the host wall takes its door and the auto dimension too.
    let mut s = Session::new();
    let (host, _, _, door) = corner(&mut s, false);
    let _ = make_auto(&mut s, door);
    run(&mut s, "delete", json!({"ids": [host]}));
    assert_eq!(run(&mut s, "elements", json!({"category": "door"}))["count"], json!(0));
    assert_eq!(dimension_count(&mut s), 0);
    assert!(s.model.check().is_ok());
    // Deleting just the door prunes the dimension as its reference.
    let mut s = Session::new();
    let (_, _, _, door) = corner(&mut s, false);
    let _ = make_auto(&mut s, door);
    run(&mut s, "delete", json!({"ids": [door]}));
    assert_eq!(dimension_count(&mut s), 0);
}

#[test]
fn a_locked_auto_dimension_stays_and_unrelated_changes_do_not_replan() {
    // Locked: a closer new wall doesn't move the dimension.
    let mut s = Session::new();
    let (_, _, _, door) = corner(&mut s, false);
    let (id, _) = make_auto(&mut s, door);
    run(&mut s, "dimension_constraint", json!({"id": id, "locked": [0]}));
    let locked = element(&mut s, id);
    assert!(!locked["locked"].as_array().unwrap().is_empty(), "{locked}");
    run(&mut s, "wall", json!({"points": [[-2000, 1200], [-100, 1200]], "type": "Interior - 100mm"}));
    let after = element(&mut s, id);
    assert_eq!(
        (after["refs"].clone(), after["at"].clone(), after["values"].clone()),
        (locked["refs"].clone(), locked["at"].clone(), locked["values"].clone())
    );
    assert!(s.model.check().is_ok());
    assert!(
        run(&mut s, "door_dimension_plan", json!({"door": door}))["values"][0].as_f64().unwrap() < 1500.0,
        "a free plan would prefer the closer wall"
    );
    // Annotations, furniture and walls on another level don't trigger a replan.
    let mut s = Session::new();
    let (_, _, _, door) = corner(&mut s, false);
    let (id, _) = make_auto(&mut s, door);
    let before = element(&mut s, id);
    run(&mut s, "text", json!({"text": "Note", "at": [1000, 1000]}));
    let outlet = run(&mut s, "component", json!({"family": "Outlet", "at": [1000, 2000]}))["id"].as_u64().unwrap();
    run(&mut s, "move", json!({"ids": [outlet], "by": [10, 0]}));
    run(&mut s, "wall", json!({"points": [[-2000, 1500], [-100, 1500]], "type": "Interior - 100mm", "level": "Level 2"}));
    let after = element(&mut s, id);
    assert_eq!(
        (after["refs"].clone(), after["at"].clone(), after["values"].clone()),
        (before["refs"].clone(), before["at"].clone(), before["values"].clone())
    );
    assert!(s.model.check().is_ok());
}
