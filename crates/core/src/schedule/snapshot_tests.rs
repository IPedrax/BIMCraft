//! What changed in a schedule since a snapshot, or from another project's file.

use serde_json::{Value, json};

use super::snapshot::{ADDED, CHANGED, Stand, mark, since};
use super::table_kept;
use crate::engine::Session;
use crate::model::{Element, Id, Schedule};

fn run(s: &mut Session, cmd: &str, p: Value) -> Value {
    s.execute(cmd, &p).unwrap_or_else(|e| panic!("{cmd} {p}: {e}"))
}

/// A wall with three doors, and a schedule of them.
fn doors() -> (Session, Vec<Id>) {
    let mut s = Session::new();
    run(&mut s, "wall", json!({"points": [[0, 0], [20000, 0]], "height": 3000}));
    for i in 0..3 {
        run(&mut s, "door", json!({"at": [1000 + 2000 * i, 0], "mark": format!("D-{}", i + 1)}));
    }
    let ids = s.model.elements.iter().filter(|(_, e)| e.category() == "door").map(|(id, _)| *id).collect();
    run(&mut s, "schedule", json!({"name": "Doors", "category": "door", "fields": ["Mark", "Type", "Width"], "sort": ["Mark"]}));
    (s, ids)
}

fn schedule(s: &Session) -> (Id, Schedule) {
    let of = |(id, e): (&Id, &Element)| if let Element::Schedule(sc) = e { Some((*id, sc.clone())) } else { None };
    s.model.elements.iter().find_map(of).unwrap()
}

fn counts(out: &Value) -> [u64; 4] {
    ["added", "removed", "changed", "unchanged"].map(|k| out["counts"][k].as_u64().unwrap())
}

#[test]
fn what_changed_since_an_issue_is_told_by_element() {
    let (mut s, ids) = doors();
    let kept = run(&mut s, "schedule_snapshot", json!({"name": "Tender", "note": "Issued for tender"}));
    assert_eq!(kept["schedules"], json!([{"schedule": "Doors", "rows": 3}]), "{kept}");
    let since = |s: &mut Session| run(s, "schedule_compare", json!({"schedule": "Doors", "snapshot": "Tender"}));
    assert_eq!(counts(&since(&mut s)), [0, 0, 0, 3]);

    // Renumbered to the far end, sorted the other way: one change, not three.
    run(&mut s, "modify", json!({"id": ids[0], "mark": "Z-9"}));
    run(&mut s, "schedule", json!({"name": "Doors", "sort": [{"field": "Mark", "descending": true}]}));
    run(&mut s, "delete", json!({"ids": [ids[1]]}));
    run(&mut s, "door", json!({"at": [15000, 0], "mark": "D-4"}));
    let out = since(&mut s);
    assert_eq!(counts(&out), [1, 1, 1, 1], "{out}");
    let c = &out["changed"][0];
    assert_eq!((&c["field"], &c["was"], &c["now"]), (&json!("Mark"), &json!("D-1"), &json!("Z-9")));
    assert_eq!(c["row"], json!("D-1"), "called what it was");
    assert_eq!((&out["added"][0]["row"], &out["removed"][0]["row"]), (&json!("D-4"), &json!("D-2")));

    // One issue against another.
    run(&mut s, "schedule_snapshot", json!({"name": "Construction", "schedules": "Doors"}));
    run(&mut s, "modify", json!({"id": ids[0], "mark": "Q"}));
    let out = run(&mut s, "schedule_compare", json!({"schedule": "Doors", "snapshot": "Tender", "to": "Construction"}));
    assert_eq!((counts(&out), &out["changed"][0]["now"]), ([1, 1, 1, 1], &json!("Z-9")), "{out}");
}

#[test]
fn columns_come_and_go_and_a_hair_is_no_change() {
    let (mut s, _) = doors();
    run(&mut s, "schedule_snapshot", json!({"name": "A"}));
    run(&mut s, "schedule", json!({"name": "Doors", "fields": ["Height", "Mark"]}));
    let out = run(&mut s, "schedule_compare", json!({"schedule": "Doors", "snapshot": "A"}));
    assert_eq!(counts(&out), [0, 0, 0, 3], "{out}");
    assert_eq!((&out["columns_added"], &out["columns_removed"]), (&json!(["Height"]), &json!(["Type", "Width"])));

    // A wall longer by less than its schedule shows.
    run(&mut s, "schedule", json!({"name": "Walls", "category": "wall", "fields": ["Type", "Length"]}));
    run(&mut s, "schedule_snapshot", json!({"name": "B", "schedules": ["Walls"]}));
    let wall = s.model.elements.iter().find(|(_, e)| e.category() == "wall").map(|(id, _)| *id).unwrap();
    run(&mut s, "modify", json!({"id": wall, "end": [20000.0001, 0]}));
    assert_eq!(counts(&run(&mut s, "schedule_compare", json!({"schedule": "Walls", "snapshot": "B"}))), [0, 0, 0, 1]);
    run(&mut s, "modify", json!({"id": wall, "end": [21000, 0]}));
    assert_eq!(counts(&run(&mut s, "schedule_compare", json!({"schedule": "Walls", "snapshot": "B"}))), [0, 0, 1, 0]);
}

#[test]
fn a_grouped_row_is_known_by_what_it_says_and_the_elements_it_shares() {
    let (mut s, ids) = doors();
    let fields = json!(["Mark", {"name": "Count", "total": true}]);
    for (id, mark) in ids.iter().zip(["A", "A", "B"]) {
        run(&mut s, "modify", json!({"id": id, "mark": mark}));
    }
    run(&mut s, "schedule", json!({"name": "Doors", "fields": fields, "sort": ["Mark"], "grouped": true}));
    run(&mut s, "schedule_snapshot", json!({"name": "A"}));
    // One of A's two is B's now: both rows are there still, with other counts.
    run(&mut s, "modify", json!({"id": ids[1], "mark": "B"}));
    let out = run(&mut s, "schedule_compare", json!({"schedule": "Doors", "snapshot": "A"}));
    assert_eq!(counts(&out), [0, 0, 2, 0], "{out}");
    let was = |i: usize| (out["changed"][i]["row"].clone(), out["changed"][i]["was"].clone(), out["changed"][i]["now"].clone());
    assert_eq!((was(0), was(1)), ((json!("A"), json!(2.0), json!(1.0)), (json!("B"), json!(1.0), json!(2.0))));
}

#[test]
fn a_schedule_marks_what_changed_until_told_not_to() {
    let (mut s, ids) = doors();
    run(&mut s, "schedule_snapshot", json!({"name": "Tender"}));
    run(&mut s, "modify", json!({"id": ids[2], "mark": "D-9"}));
    run(&mut s, "door", json!({"at": [15000, 0], "mark": "E"}));
    let fills = |s: &Session| {
        let (id, sc) = schedule(s);
        let t = table_kept(&s.model, Some(id), &sc).unwrap();
        let mut looks = vec![vec![super::CellLook::default(); t.columns.len()]; t.rows.len()];
        mark(&s.model, Some(id), &sc, &t, &mut looks);
        let of = |fill: [u8; 3]| looks.iter().flatten().filter(|l| l.background == Some(fill)).count();
        (since(&s.model, Some(id), &sc, &t).map(|c| c.rows.iter().filter(|r| **r != Stand::Same).count()), of(CHANGED), of(ADDED))
    };
    assert_eq!(fills(&s), (None, 0, 0));
    run(&mut s, "schedule_compare", json!({"schedule": "Doors", "snapshot": "Tender", "mark": "screen"}));
    assert_eq!(fills(&s), (Some(2), 0, 0), "a sheet is left as it is");
    run(&mut s, "schedule_compare", json!({"schedule": "Doors", "snapshot": "Tender", "mark": "sheet"}));
    assert_eq!(fills(&s), (Some(2), 1, 3));

    // Renamed, it is the same one; and it is kept in a file.
    run(&mut s, "schedule_snapshot", json!({"name": "Tender", "rename": "Issue 1"}));
    let (read, left) = crate::model::Model::read(&s.model.to_json().unwrap()).unwrap();
    assert!(left.is_empty() && read.schedule_snapshots == s.model.schedule_snapshots, "{left:?}");
    assert_eq!(fills(&s), (Some(2), 1, 3));

    run(&mut s, "schedule_compare", json!({"schedule": "Doors", "mark": "none"}));
    assert_eq!(fills(&s), (None, 0, 0));
    run(&mut s, "schedule_compare", json!({"schedule": "Doors", "snapshot": "Issue 1", "mark": "screen"}));
    run(&mut s, "schedule_snapshot", json!({"name": "Issue 1", "delete": true}));
    assert_eq!((fills(&s), schedule(&s).1.compared), ((None, 0, 0), None));
}

#[test]
fn against_another_project_file() {
    let (mut s, ids) = doors();
    let path = std::env::temp_dir().join(format!("bimcraft-compare-{}.bimc", std::process::id()));
    let at = path.to_string_lossy().into_owned();
    run(&mut s, "save", json!({"path": at}));
    run(&mut s, "modify", json!({"id": ids[1], "mark": "D-7"}));
    let out = s.execute("schedule_compare", &json!({"schedule": "Doors", "path": at}));
    let none = s.execute("schedule_compare", &json!({"schedule": "window", "path": at}));
    let _ = std::fs::remove_file(&path);
    let out = out.unwrap();
    assert_eq!((counts(&out), &out["changed"][0]["was"]), ([0, 0, 1, 2], &json!("D-2")), "{out}");
    assert_eq!(counts(&none.unwrap()), [0, 0, 0, 0], "one every project has, by its category");
}

#[test]
fn snapshots_are_named_once_listed_and_refused_with_reason() {
    let (mut s, _) = doors();
    run(&mut s, "schedule_snapshot", json!({"name": "A"}));
    let e = |s: &mut Session, cmd: &str, p: Value| s.execute(cmd, &p).unwrap_err();
    assert!(e(&mut s, "schedule_snapshot", json!({"name": "A"})).contains("already"));
    let guid = run(&mut s, "schedule_snapshot", json!({}))["snapshots"][0]["guid"].clone();
    run(&mut s, "schedule_snapshot", json!({"name": "A", "replace": true, "note": "again"}));
    let list = run(&mut s, "schedule_snapshot", json!({}));
    assert_eq!((&list["snapshots"][0]["guid"], &list["snapshots"][0]["note"]), (&guid, &json!("again")), "one taken anew is the same one");
    assert!(e(&mut s, "schedule_snapshot", json!({"name": "B", "schedules": ["Nope"]})).contains("no schedule"));
    assert!(e(&mut s, "schedule_compare", json!({"schedule": "Doors"})).contains("`snapshot`"));
    assert!(e(&mut s, "schedule_compare", json!({"schedule": "Doors", "snapshot": "C"})).contains("there are: A"));
    assert!(e(&mut s, "schedule_compare", json!({"schedule": "window", "snapshot": "A"})).contains("doesn't hold"));
    assert!(e(&mut s, "schedule_compare", json!({"schedule": "Doors", "path": "x", "mark": "sheet"})).contains("snapshot"));
    let undone = s.model.to_json().unwrap();
    run(&mut s, "schedule_snapshot", json!({"name": "A", "delete": true}));
    run(&mut s, "undo", json!({}));
    assert_eq!(s.model.to_json().unwrap(), undone);
}
