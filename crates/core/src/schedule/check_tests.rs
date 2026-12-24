//! A schedule's checks: which cells fail, in rows grouped or not, and how checks follow what they read.

use serde_json::{Value, json};

use super::check::problems;
use super::table_kept;
use crate::engine::Session;
use crate::model::{Element, Id, Schedule};

fn run(s: &mut Session, cmd: &str, p: Value) -> Value {
    s.execute(cmd, &p).unwrap_or_else(|e| panic!("{cmd} {p}: {e}"))
}

fn refused(s: &mut Session, cmd: &str, p: Value) -> String {
    let before = s.model.to_json().unwrap();
    let e = s.execute(cmd, &p).expect_err(&format!("{cmd} {p}"));
    assert_eq!(s.model.to_json().unwrap(), before, "a refused command changes nothing");
    e
}

/// A wall with doors marked `marks`, and a schedule of them sorted by mark.
fn doors(marks: &[&str]) -> (Session, Vec<Id>) {
    let mut s = Session::new();
    run(&mut s, "wall", json!({"points": [[0, 0], [20000, 0]], "height": 3000}));
    for (i, mark) in marks.iter().enumerate() {
        run(&mut s, "door", json!({"at": [1000 + 2000 * i, 0], "mark": mark}));
    }
    let ids = s.model.elements.iter().filter(|(_, e)| e.category() == "door").map(|(id, _)| *id).collect();
    run(&mut s, "schedule", json!({"name": "Doors", "category": "door", "fields": ["Mark", "Type", "Width"], "sort": ["Mark"]}));
    (s, ids)
}

fn schedule(s: &Session) -> (Id, Schedule) {
    let of = |(id, e): (&Id, &Element)| if let Element::Schedule(sc) = e { Some((*id, sc.clone())) } else { None };
    s.model.elements.iter().find_map(of).unwrap()
}

#[test]
fn a_value_missing_or_given_twice_is_a_problem_at_its_row() {
    let (mut s, ids) = doors(&["D-1", "D-2", "d-2", "D-4"]);
    run(&mut s, "modify", json!({"id": ids[3], "mark": ""}));
    let checks = json!([{"field": "Mark", "rule": "required"}, {"field": "Mark", "rule": "unique", "message": "Marks are unique"}]);
    let out = run(&mut s, "schedule_check", json!({"schedule": "Doors", "checks": checks}));
    assert_eq!(out["count"], json!(3), "{out}");
    let said = |rule: &str| -> Vec<Value> {
        let of = |p: &&Value| p["rule"] == rule;
        out["problems"].as_array().unwrap().iter().filter(of).map(|p| p["elements"].clone()).collect()
    };
    assert_eq!(said("required"), [json!([ids[3]])], "{out}");
    assert_eq!(said("unique"), [json!([ids[1]]), json!([ids[2]])], "in any case; an empty one is no other's");
    assert_eq!(out["problems"][2]["message"], json!("Marks are unique"));

    // Each at its row of the table and the column it is shown in.
    let (id, sc) = schedule(&s);
    let t = table_kept(&s.model, Some(id), &sc).unwrap();
    for p in problems(&s.model, Some(id), &sc, &t).unwrap() {
        assert_eq!((t.ids[p.row].clone(), p.column), (p.ids, Some(0)));
    }
}

#[test]
fn a_value_of_a_type_is_no_double_among_elements_of_the_type() {
    let (mut s, _) = doors(&["D-1", "D-2"]);
    let checks = json!([{"field": "Width", "rule": "unique"}]);
    let out = run(&mut s, "schedule_check", json!({"schedule": "Doors", "checks": checks}));
    assert_eq!(out["count"], json!(0), "two doors of one type have one width: {out}");
}

#[test]
fn a_range_a_list_and_a_formula() {
    let (mut s, ids) = doors(&["D-1", "D-2", "X"]);
    let width = run(&mut s, "schedule", json!({"name": "Doors"}))["rows"][0][2].clone();
    let w = width.as_f64().unwrap();
    let mut count = |check: Value| run(&mut s, "schedule_check", json!({"schedule": "Doors", "checks": [check]}))["count"].clone();
    assert_eq!(count(json!({"field": "Width", "rule": "range", "min": w})), json!(0), "from `min`, itself too");
    assert_eq!(count(json!({"field": "Width", "rule": "range", "min": w + 100.0})), json!(3));
    assert_eq!(count(json!({"field": "Width", "rule": "range", "max": w - 100.0})), json!(3));
    assert_eq!(count(json!({"field": "Mark", "rule": "one_of", "values": ["d-1", "D-2"]})), json!(1));
    assert_eq!(count(json!({"field": "Width", "rule": "formula", "formula": format!("Width > {w}")})), json!(3));
    // A field no column shows is checked too: its row is marked, no cell of it.
    let out = run(&mut s, "schedule_check", json!({"schedule": "Doors", "checks": [{"field": "Height", "rule": "range", "max": 10}]}));
    assert_eq!((&out["count"], &out["problems"][0]["elements"]), (&json!(3), &json!([ids[0]])), "{out}");
    let (id, sc) = schedule(&s);
    let t = table_kept(&s.model, Some(id), &sc).unwrap();
    assert!(problems(&s.model, Some(id), &sc, &t).unwrap().iter().all(|p| p.column.is_none()));
}

#[test]
fn a_grouped_row_names_the_elements_of_it_that_fail() {
    let (mut s, ids) = doors(&["D-1", "", "D-3", ""]);
    run(&mut s, "schedule", json!({"name": "Doors", "fields": ["Type", "Mark", "Count"], "sort": ["Type"], "grouped": true}));
    let out = run(&mut s, "schedule_check", json!({"schedule": "Doors", "checks": [{"field": "Mark", "rule": "required"}]}));
    assert_eq!((&out["count"], &out["problems"][0]["elements"]), (&json!(1), &json!([ids[1], ids[3]])), "{out}");
}

#[test]
fn checks_that_make_no_sense_are_refused() {
    let (mut s, _) = doors(&["D-1"]);
    for (check, why) in [
        (json!({"field": "Nothing", "rule": "required"}), "no such field"),
        (json!({"field": "Mark", "rule": "range", "min": 1}), "only numbers have a range"),
        (json!({"field": "Width", "rule": "range"}), "needs a `min`"),
        (json!({"field": "Width", "rule": "range", "min": 5, "max": 1}), "no smaller"),
        (json!({"field": "Width", "rule": "required", "min": 5}), "`min` isn't for the rule"),
        (json!({"field": "Mark", "rule": "one_of"}), "1 to 1000 values"),
        (json!({"field": "Mark", "rule": "formula"}), "needs a `formula`"),
        (json!({"field": "Width", "rule": "formula", "formula": "Nothing > 1"}), "formula"),
        (json!({"field": "Mark", "rule": "sometimes"}), "unknown variant"),
    ] {
        let e = refused(&mut s, "schedule_check", json!({"schedule": "Doors", "checks": [check]}));
        assert!(e.contains(why), "{check}: {e}");
    }
    let many: Vec<Value> = (0..33).map(|_| json!({"field": "Mark", "rule": "required"})).collect();
    assert!(refused(&mut s, "schedule_check", json!({"schedule": "Doors", "checks": many})).contains("up to 32"));
}

#[test]
fn checks_follow_a_parameter_renamed_and_go_with_one_deleted() {
    let (mut s, _) = doors(&["D-1", "D-2"]);
    run(&mut s, "parameter", json!({"name": "Fire", "kind": "number", "categories": ["door"]}));
    let checks = json!([{"field": "Fire", "rule": "required"}, {"field": "Mark", "rule": "formula", "formula": "Fire > 30"},
                        {"field": "Mark", "rule": "unique"}]);
    run(&mut s, "schedule_check", json!({"schedule": "Doors", "checks": checks}));
    run(&mut s, "parameter", json!({"name": "Fire", "rename": "Rating"}));
    let (_, sc) = schedule(&s);
    assert_eq!((sc.checks[0].field.as_str(), sc.checks[1].formula.as_deref()), ("Rating", Some("Rating > 30")));

    // A file holds the parameter by its GUID, and reads back the same.
    let (read, left) = crate::model::Model::read(&s.model.to_json().unwrap()).unwrap();
    assert!(left.is_empty(), "{left:?}");
    assert!(read.elements.values().any(|e| matches!(e, Element::Schedule(x) if x.checks == sc.checks)));

    run(&mut s, "parameter", json!({"name": "Rating", "delete": true}));
    let (_, sc) = schedule(&s);
    assert_eq!(sc.checks.iter().map(|c| c.field.as_str()).collect::<Vec<_>>(), ["Mark"]);
    s.model.check().unwrap();
}

#[test]
fn a_schedule_every_project_has_becomes_its_own_by_a_check() {
    let (mut s, _) = doors(&["", ""]);
    run(&mut s, "room", json!({"point": [100, 5000], "name": "Hall"}));
    let out = run(&mut s, "schedule_check", json!({"schedule": "room", "checks": [{"field": "Name", "rule": "required"}]}));
    assert_eq!(out["count"], json!(0), "{out}");
    let kept = s.model.elements.values().any(|e| matches!(e, Element::Schedule(sc) if sc.of == "room" && sc.standard));
    assert!(kept, "it is the project's now");
    // Reading what is wrong changes nothing.
    let before = s.model.to_json().unwrap();
    run(&mut s, "schedule_check", json!({"schedule": "room"}));
    assert_eq!(s.model.to_json().unwrap(), before);
}

#[test]
fn a_cell_that_fails_is_marked_on_a_sheet_when_asked() {
    let (mut s, _) = doors(&["D-1", ""]);
    run(&mut s, "schedule_check", json!({"schedule": "Doors", "checks": [{"field": "Mark", "rule": "required"}]}));
    let marked = |s: &Session| {
        let (id, sc) = schedule(s);
        let t = table_kept(&s.model, Some(id), &sc).unwrap();
        let mut looks = vec![vec![super::CellLook::default(); t.columns.len()]; t.rows.len()];
        super::snapshot::mark(&s.model, Some(id), &sc, &t, &mut looks);
        looks.iter().flatten().filter(|l| l.background == Some(super::snapshot::FAILS)).count()
    };
    assert_eq!(marked(&s), 0, "a sheet is left as it is");
    run(&mut s, "schedule_check", json!({"schedule": "Doors", "on_sheet": true}));
    assert_eq!(marked(&s), 1);
}

#[test]
fn a_checks_formula_is_in_the_units_it_was_written_in() {
    let (mut s, _) = doors(&["D-1", "D-2"]);
    run(&mut s, "units", json!({"length": "ft"}));
    let count = |s: &mut Session, p: Value| run(s, "schedule_check", p)["count"].clone();
    // The doors are 900 mm, which is 2.95 ft.
    assert_eq!(
        count(&mut s, json!({"schedule": "Doors", "checks": [{"field": "Width", "rule": "formula", "formula": "Width >= 2.9"}]})),
        0
    );
    assert_eq!(count(&mut s, json!({"schedule": "Doors", "checks": [{"field": "Width", "rule": "formula", "formula": "Width >= 3"}]})), 2);
    run(&mut s, "units", json!({"length": "mm"}));
    assert_eq!(count(&mut s, json!({"schedule": "Doors"})), 2, "it asks what it asked");
    // Given again as it was, it still does.
    assert_eq!(count(&mut s, json!({"schedule": "Doors", "checks": [{"field": "Width", "rule": "formula", "formula": "Width >= 3"}]})), 2);
}

#[test]
fn a_check_follows_a_key_tables_column() {
    let (mut s, ids) = doors(&["D-1", "D-2"]);
    let table = json!({"name": "Hardware", "columns": [{"name": "Lock"}], "rows": [{"key": "HW1", "values": {"Lock": "Mortise"}}]});
    run(&mut s, "key_table", table);
    run(&mut s, "parameter", json!({"name": "Hardware", "kind": "key", "table": "Hardware", "categories": ["door"]}));
    run(&mut s, "modify", json!({"id": ids[0], "params": {"Hardware": "HW1"}}));
    let out = run(&mut s, "schedule_check", json!({"schedule": "Doors", "checks": [{"field": "Lock", "rule": "required"}]}));
    assert_eq!((out["count"].clone(), out["problems"][0]["elements"].clone()), (json!(1), json!([ids[1]])), "{out}");
    assert!(s.execute("key_table", &json!({"name": "Hardware", "remove_columns": ["Lock"]})).unwrap_err().contains("Doors"));
    run(&mut s, "key_table", json!({"name": "Hardware", "rename_columns": {"Lock": "Latch"}}));
    assert_eq!(schedule(&s).1.checks[0].field, "Latch");
}
