//! The rows kept between edits, held to the table made whole: how many one edit makes again, and random edits of every
//! category's schedule. [`super::rows::table`] itself holds every kept table a test asks for to the whole one.

use serde_json::json;

use super::{Field, MULTI, OWN, Sort, TableKey, table, table_kept};
use crate::engine::Session;
use crate::model::{Id, Schedule};
use crate::oracle_tests::{Dice, edit, edit_more, edit_rooms, frame_some};
use crate::sample::tower::{Plate, tower_on};

/// A schedule of `cat` with every field the category has, sorted by the last of them.
fn full(cat: &str) -> Schedule {
    let own = if cat == MULTI { super::SHARED.2 } else { super::own(cat).1 };
    let fields: Vec<Field> = own.iter().map(|(n, _, _)| Field { name: n.to_string(), ..Field::default() }).collect();
    let sort = own.last().map(|(n, _, _)| Sort { field: n.to_string(), descending: false }).into_iter().collect();
    Schedule { name: cat.into(), of: cat.into(), fields, sort, ..Schedule::default() }
}

/// A schedule of `cat` with the fields `names`.
fn of(cat: &str, names: &[&str]) -> Schedule {
    let fields = names.iter().map(|n| Field { name: n.to_string(), ..Field::default() }).collect();
    Schedule { name: cat.into(), of: cat.into(), fields, ..Schedule::default() }
}

fn first(s: &Session, cat: &str) -> Id {
    s.model.elements.iter().find(|(_, e)| e.category() == cat).map(|(id, _)| *id).unwrap_or_else(|| panic!("no {cat}"))
}

/// How many elements' rows were made for the schedule of `cat` the last time it was asked for; none where every one was.
fn made(s: &Session, cat: &str) -> Option<usize> {
    s.model.derived.schedule_rows().lock().unwrap().made(&TableKey::Builtin(cat.into()))
}

fn run(s: &mut Session, cmd: &str, p: serde_json::Value) {
    s.execute(cmd, &p).unwrap_or_else(|e| panic!("{cmd} {p}: {e}"));
}

fn tower() -> Session {
    let mut s = Session::new();
    s.reset(tower_on(Plate::SMALL, 2).unwrap(), None);
    s
}

#[test]
fn one_edit_makes_one_row() {
    let mut s = tower();
    let sc = of("door", &["Mark", "Type", "Width", "Level", "Wall"]);
    let rows = table_kept(&s.model, None, &sc).unwrap().rows.len();
    assert!(rows > 10, "the tower has doors to tell apart: {rows}");
    assert_eq!(made(&s, "door"), None, "the first is made whole");
    let door = first(&s, "door");
    run(&mut s, "modify", json!({"id": door, "mark": "Changed"}));
    let t = table_kept(&s.model, None, &sc).unwrap();
    assert_eq!(made(&s, "door"), Some(1), "one door changed");
    let at = t.ids.iter().position(|ids| ids == &[door]).unwrap();
    assert_eq!((at, &t.rows[at][0]), (rows - 1, &json!("Changed")), "and it stands where its new mark sorts it");
    run(&mut s, "undo", json!({}));
    table_kept(&s.model, None, &sc).unwrap();
    assert_eq!(made(&s, "door"), Some(1), "an undo is one more edit");
    run(&mut s, "delete", json!({"ids": [door]}));
    assert_eq!(table_kept(&s.model, None, &sc).unwrap().rows.len(), rows - 1);
    assert_eq!(made(&s, "door"), Some(0), "a door gone takes its row with it, and no other is made");
}

#[test]
fn an_edit_of_something_else_makes_no_row() {
    let mut s = tower();
    let sc = of("structuralcolumn", &["Type", "Height", "Shared East"]);
    table_kept(&s.model, None, &sc).unwrap();
    let door = first(&s, "door");
    run(&mut s, "modify", json!({"id": door, "mark": "Changed"}));
    table_kept(&s.model, None, &sc).unwrap();
    assert_eq!(made(&s, "structuralcolumn"), Some(0), "a door is no column");
}

#[test]
fn a_walls_area_follows_its_door_and_the_walls_at_its_ends_alone() {
    let mut s = tower();
    let sc = of("wall", &["Type", "Length", "Area", "Openings Area", "Volume"]);
    let rows = table_kept(&s.model, None, &sc).unwrap().rows.len();
    let door = first(&s, "door");
    run(&mut s, "delete", json!({"ids": [door]}));
    table_kept(&s.model, None, &sc).unwrap();
    let n = made(&s, "wall").expect("a door gone reaches its wall, not every wall");
    assert!((1..rows / 2).contains(&n), "{n} of {rows}");
}

#[test]
fn a_type_changed_makes_every_row_again() {
    let mut s = tower();
    let sc = of("wall", &["Type", "Thickness"]);
    table_kept(&s.model, None, &sc).unwrap();
    let wall = first(&s, "wall");
    let name = s.model.wall(wall).unwrap().type_name.clone();
    run(&mut s, "type", json!({"category": "wall", "name": name, "layers": [{"function": "structure", "material": "", "thickness": 321}]}));
    let t = table_kept(&s.model, None, &sc).unwrap();
    assert_eq!(made(&s, "wall"), None);
    assert!(t.rows.iter().any(|r| r[1] == json!(321.0)), "the new thickness shows");
}

#[test]
fn a_filter_lets_a_row_back_in_after_an_edit() {
    let mut s = tower();
    let mut sc = of("door", &["Mark"]);
    sc.filters = vec![serde_json::from_value(json!({"field": "Mark", "op": "equals", "value": "Shown"})).unwrap()];
    assert!(table_kept(&s.model, None, &sc).unwrap().rows.is_empty());
    let door = first(&s, "door");
    run(&mut s, "modify", json!({"id": door, "mark": "Shown"}));
    assert_eq!(table_kept(&s.model, None, &sc).unwrap().ids, [vec![door]]);
    run(&mut s, "modify", json!({"id": door, "mark": "Hidden"}));
    assert!(table_kept(&s.model, None, &sc).unwrap().rows.is_empty());
}

#[test]
fn a_takeoff_is_kept_until_something_built_or_a_material_changes() {
    let mut s = tower();
    run(&mut s, "takeoff", json!({"name": "Materials"}));
    let (id, sc) = s
        .model
        .elements
        .iter()
        .find_map(
            |(id, e)| if let crate::model::Element::Schedule(sc) = e { sc.takeoff.is_some().then(|| (*id, sc.clone())) } else { None },
        )
        .expect("the takeoff");
    let a = table_kept(&s.model, Some(id), &sc).unwrap();
    let b = table_kept(&s.model, Some(id), &sc).unwrap();
    assert!(std::sync::Arc::ptr_eq(&a, &b), "a second look finds the table");
    let wall = first(&s, "wall");
    run(&mut s, "delete", json!({"ids": [wall]}));
    let c = table_kept(&s.model, Some(id), &sc).unwrap();
    assert!(!std::sync::Arc::ptr_eq(&a, &c));
    let whole = table(&s.model, &sc).unwrap();
    assert_eq!((&c.rows, &c.ids, &c.totals), (&whole.rows, &whole.ids, &whole.totals));
}

/// Random edits, some undone, each followed by every category's schedule with every field.
fn held(s: &mut Session, seed: u64, edits: usize, edit: impl Fn(&mut Session, &mut Dice) -> (String, serde_json::Value)) {
    let mut dice = Dice(0x9e37_79b9_7f4a_7c15 ^ seed);
    let mut schedules: Vec<Schedule> = OWN.iter().map(|(cat, _, _)| full(cat)).collect();
    schedules.push(full(MULTI));
    // The fields read from near alone, so their rows are kept through the edits.
    schedules.extend([
        Schedule { of: "door".into(), ..of("doors", &["Mark", "Type", "Width", "Height", "Level", "Wall", "Phase Created", "Count"]) },
        Schedule { of: "wall".into(), ..of("walls", &["ID", "Type", "Level", "Length", "Height", "Area", "Openings Area", "Volume"]) },
        Schedule { of: "component".into(), ..of("components", &["Family", "Type", "Level", "Work Plane", "Room Number", "Shared East"]) },
    ]);
    let ask = |s: &Session, what: &str| {
        for (i, sc) in schedules.iter().enumerate() {
            // By a key of its own: two of one category are two schedules.
            let kept = super::rows::table(&s.model, &TableKey::Builtin(format!("{i}")), sc).unwrap_or_else(|e| panic!("{}: {e}", sc.name));
            let whole = table(&s.model, sc).unwrap();
            assert_eq!((&kept.rows, &kept.ids, &kept.totals), (&whole.rows, &whole.ids, &whole.totals), "{} after {what}", sc.name);
        }
    };
    ask(s, "nothing");
    let mut done = 0;
    for n in 0..edits {
        let (cmd, p) = edit(s, &mut dice);
        if s.execute(&cmd, &p).is_ok() {
            done += 1;
            ask(s, &format!("{cmd} {p} (seed {seed}, edit {n})"));
            if n % 5 == 4 {
                run(s, "undo", json!({}));
                ask(s, &format!("the undo of {cmd} {p} (seed {seed}, edit {n})"));
            }
        }
    }
    assert!(done * 3 > edits, "most edits are made: {done} of {edits}");
}

#[test]
fn kept_rows_are_the_full_table_after_random_edits_of_a_tower() {
    let mut s = Session::new();
    s.reset(tower_on(Plate::SMALL, 1).unwrap(), None);
    frame_some(&mut s);
    held(&mut s, 7, 40, edit);
}

#[test]
fn kept_rows_are_the_full_table_after_random_edits_of_the_other_kinds() {
    let mut s = Session::new();
    s.reset(tower_on(Plate::SMALL, 1).unwrap(), None);
    held(&mut s, 11, 40, edit_more);
}

#[test]
fn kept_rows_are_the_full_table_as_rooms_are_listed_placed_and_unplaced() {
    let mut s = Session::new();
    s.reset(tower_on(Plate::SMALL, 1).unwrap(), None);
    held(&mut s, 13, 40, edit_rooms);
}

#[test]
fn the_hidden_columns_are_there_for_a_window_to_show_and_for_nothing_else() {
    let mut s = tower();
    run(&mut s, "schedule", json!({"name": "Doors", "category": "door", "fields": ["Mark", {"name": "Width", "hidden": true}, "Type"]}));
    let id = first(&s, "schedule");
    let Some(crate::model::Element::Schedule(sc)) = s.model.elements.get(id).cloned() else { panic!("the schedule") };
    let names = |t: &super::Table| t.columns.iter().map(|c| c.field.clone()).collect::<Vec<_>>();
    assert_eq!(names(&table_kept(&s.model, Some(id), &sc).unwrap()), ["Mark", "Type"]);
    let all = super::table_with_hidden(&s.model, Some(id), &sc).unwrap();
    assert_eq!(names(&all), ["Mark", "Width", "Type"]);
    assert!(all.rows.iter().all(|r| r[1].as_f64().is_some_and(|w| w > 0.0)));
    assert_eq!(names(&table_kept(&s.model, Some(id), &sc).unwrap()), ["Mark", "Type"], "the two are kept apart");
}
