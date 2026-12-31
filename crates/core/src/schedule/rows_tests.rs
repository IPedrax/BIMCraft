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
    let sort = own.last().map(|(n, _, _)| Sort { field: n.to_string(), ..Sort::default() }).into_iter().collect();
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

/// A door schedule of what a project adds to a category's own fields: a key table's column, heights over the level, a comment,
/// and formulas and totals of the numbers its cells show. The first door picks a row of the table.
fn reckoned(s: &mut Session) -> Schedule {
    run(
        s,
        "key_table",
        json!({"name": "Hardware", "columns": [{"name": "Lock"}, {"name": "Leaves", "kind": "number"}],
            "rows": [{"key": "HW1", "values": {"Lock": "Mortise", "Leaves": 2}}]}),
    );
    run(s, "parameter", json!({"name": "Hardware", "kind": "key", "table": "Hardware", "categories": ["door"]}));
    let door = first(s, "door");
    run(s, "modify", json!({"id": door, "params": {"Hardware": "HW1"}}));
    let fields = json!(["Mark", "Hardware", "Lock", "Leaves", "Head Height", "Elevation from Level", "Comments", {"name": "Width", "total": true},
        {"name": "Clear", "formula": "Width - 2", "kind": "length", "total": true}, {"name": "Twice", "formula": "Clear * 2", "kind": "length"}]);
    run(s, "schedule", json!({"name": "Reckoned", "category": "door", "fields": fields, "sort": ["Lock", "Mark"], "calculate": "shown"}));
    let made = s.model.elements.iter().find_map(|(id, e)| match e {
        crate::model::Element::Schedule(sc) if sc.name == "Reckoned" => Some((*id, sc.clone())),
        _ => None,
    });
    let (id, sc) = made.expect("the schedule");
    run(s, "delete", json!({"ids": [id]}));
    sc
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
        Schedule { of: "room".into(), ..of("rooms", &["Number", "Name", "Placed", "Unbounded Height", "Elevation from Level"]) },
        Schedule {
            of: "room".into(),
            ..of("finishes", &["Number", "Area", "Volume", "Floor Finish Area", "Base Length", "Wall Finish Area", "Ceiling Finish Area"])
        },
        reckoned(s),
    ]);
    let ask = |s: &Session, what: &str| {
        for (i, sc) in schedules.iter().enumerate() {
            // By a key of its own: two of one category are two schedules.
            let kept =
                super::rows::table(&s.model, &TableKey::Builtin(format!("{i}")), sc, None).unwrap_or_else(|e| panic!("{}: {e}", sc.name));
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

#[test]
fn a_key_tables_row_changed_shows_in_the_kept_rows() {
    let mut s = tower();
    let sc = reckoned(&mut s);
    let locks = |s: &Session| table_kept(&s.model, None, &sc).unwrap().rows.iter().filter(|r| r[2] == json!("Mortise")).count();
    assert_eq!(locks(&s), 1);
    let door = s.model.elements.iter().filter(|(_, e)| e.category() == "door").nth(1).map(|(id, _)| *id).unwrap();
    run(&mut s, "modify", json!({"id": door, "params": {"Hardware": "HW1"}}));
    assert_eq!((locks(&s), made(&s, "door")), (2, Some(1)), "one door picked a row");
    run(&mut s, "key_table", json!({"name": "Hardware", "rows": [{"key": "HW1", "values": {"Lock": "Latch"}}]}));
    assert_eq!((locks(&s), made(&s, "door")), (0, None), "the row is every door's");
}

#[test]
fn how_a_schedule_calculates_and_shows_its_numbers_is_told_apart() {
    let mut s = tower();
    let mut sc = reckoned(&mut s);
    // `rows::table` holds each to the table made whole.
    for units in ["ft-in", "m", "mm"] {
        run(&mut s, "units", json!({"length": units}));
        for calculate in [super::Calculate::Shown, super::Calculate::Exact] {
            sc.calculate = calculate;
            for decimals in [None, Some(0), Some(3)] {
                sc.fields[7].format = decimals.map(|d| super::FieldFormat { decimals: Some(d), ..Default::default() });
                super::rows::table(&s.model, &TableKey::Builtin("door".into()), &sc, None).unwrap();
            }
        }
    }
}

#[test]
fn what_a_sheets_plans_show_is_left_out_of_the_kept_rows_and_makes_none_again() {
    let mut s = tower();
    let id = |v: serde_json::Value| v["id"].as_u64().or_else(|| v["ids"][0].as_u64()).unwrap();
    let mut on = Vec::new();
    let m = &s.model;
    let named = |e: &crate::model::Element| m.level_of(e).and_then(|l| m.level(l)).map(|l| l.name.clone());
    let with: std::collections::BTreeSet<String> = m.elements.values().filter(|e| e.category() == "door").filter_map(named).collect();
    let levels: Vec<Id> = m.elements.keys().copied().filter(|id| m.level(*id).is_some_and(|l| with.contains(&l.name))).collect();
    assert!(levels.len() > 1, "doors on two floors");
    let sc = json!({"name": "Doors", "category": "door", "fields": ["Mark", "Level"], "visible_in": "sheet"});
    let schedule = id(s.execute("schedule", &sc).unwrap());
    for (i, level) in levels.iter().take(2).enumerate() {
        let sheet = id(s.execute("sheet", &json!({"number": format!("T{i}")})).unwrap());
        run(&mut s, "place", json!({"sheet": sheet, "view": level, "at": [200, 200]}));
        run(&mut s, "place", json!({"sheet": sheet, "view": schedule, "at": [500, 200]}));
        on.push(sheet);
    }
    let Some(crate::model::Element::Schedule(sc)) = s.model.elements.get(schedule).cloned() else { panic!("the schedule") };
    let rows = |s: &Session, sheet: Option<Id>| super::table_kept_on(&s.model, Some(schedule), &sc, sheet).unwrap().rows.len();
    let made = |s: &Session| s.model.derived.schedule_rows().lock().unwrap().made(&TableKey::Element(s.model.guid(schedule)));
    let all = rows(&s, None);
    let (a, b) = (rows(&s, Some(on[0])), rows(&s, Some(on[1])));
    assert!(a > 0 && b > 0 && a < all && b < all, "{a} and {b} of {all}");
    assert_eq!(made(&s), Some(0), "the sheets' tables are of the rows its own page has");
    let door = super::table_kept_on(&s.model, Some(schedule), &sc, Some(on[0])).unwrap().ids[0][0];
    run(&mut s, "delete", json!({"ids": [door]}));
    let after = rows(&s, Some(on[0])) + rows(&s, Some(on[1]));
    assert_eq!(after + 1, a + b, "the door is gone from its floor's sheet");
    // What the plan shows changes with nothing built: the sheet's table follows, of the same rows.
    run(&mut s, "crop", json!({"view": levels[0], "region": [[900000, 900000], [901000, 901000]]}));
    assert_eq!(rows(&s, Some(on[0])), 0);
    assert_eq!(made(&s), Some(0));
}

/// The numbers in a mark sort by value wherever they stand in it, and what follows one doesn't send it below the rest.
#[test]
fn marks_sort_by_the_numbers_in_them() {
    let mut s = Session::new();
    run(&mut s, "wall", json!({"points": [[0, 0], [20000, 0]]}));
    for (i, mark) in ["D-10", "D-3", "D-101A", "D-2b", "D-102", "D-2", "D-101"].iter().enumerate() {
        run(&mut s, "door", json!({"at": [1500 + 2500 * i, 0], "mark": mark}));
    }
    let mut sc = of("door", &["Mark"]);
    sc.sort = vec![Sort { field: "Mark".into(), ..Sort::default() }];
    let marks: Vec<_> = table(&s.model, &sc).unwrap().rows.into_iter().map(|r| r[0].clone()).collect();
    assert_eq!(marks, ["D-2", "D-2b", "D-3", "D-10", "D-101", "D-101A", "D-102"]);
}

#[test]
fn a_rooms_finishes_are_kept_until_something_built_changes() {
    let mut s = tower();
    let sc = of("room", &["Number", "Floor Finish Area", "Base Length", "Wall Finish Area", "Ceiling Finish Area"]);
    let t = table_kept(&s.model, None, &sc).unwrap();
    assert!(t.rows.iter().any(|r| r[3].as_f64().is_some_and(|x| x > 0.0)), "the tower's rooms have walls");
    assert!(std::sync::Arc::ptr_eq(&t, &table_kept(&s.model, None, &sc).unwrap()), "a repaint, or a turn of the camera, asks for the same");
    let level = first(&s, "level");
    run(&mut s, "text", json!({"at": [0, 0], "text": "Note", "view": level}));
    table_kept(&s.model, None, &sc).unwrap();
    assert_eq!(made(&s, "room"), Some(0), "a note is nothing built");
    // A door is in the walls of the rooms at its sides: those of its floor are asked again, and no other floor's.
    let door = first(&s, "door");
    run(&mut s, "delete", json!({"ids": [door]}));
    let after = table_kept(&s.model, None, &sc).unwrap();
    let n = made(&s, "room").expect("a door gone reaches the rooms of its floor, not every room");
    assert!((1..t.rows.len()).contains(&n), "{n} of {}", t.rows.len());
    assert_ne!(after.rows, t.rows, "the wall it was in has more to paint");
}

#[test]
fn a_tall_rooms_finishes_follow_the_walls_over_its_own() {
    let mut s = Session::new();
    let square = json!([[0, 0], [5000, 0], [5000, 4000], [0, 4000]]);
    run(&mut s, "wall", json!({"height": 3000, "points": square, "closed": true}));
    let up = s.execute("wall", &json!({"height": 3000, "base_offset": 3000, "points": square, "closed": true})).unwrap()["ids"][0].clone();
    run(&mut s, "room", json!({"point": [2000, 2000], "limit_offset": 5500}));
    let sc = of("room", &["Number", "Wall Finish Area"]);
    let area = |s: &Session| table_kept(&s.model, None, &sc).unwrap().rows[0][1].as_f64().unwrap();
    // The kept table is held to the whole one each time it is asked for.
    let whole = area(&s);
    run(&mut s, "window", json!({"wall": up, "at": [2500, 0]}));
    let glazed = area(&s);
    assert!(glazed < whole, "{glazed} {whole}");
    run(&mut s, "modify", json!({"id": up, "height": 1000}));
    assert!(area(&s) < glazed);
    run(&mut s, "delete", json!({"ids": [up]}));
    let without = area(&s);
    run(&mut s, "undo", json!({}));
    assert!(area(&s) > without);
}
