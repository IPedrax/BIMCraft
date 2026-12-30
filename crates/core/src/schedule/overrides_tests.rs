//! Styles of single rows, columns and cells, title lines, and the styles schedules follow.

use serde_json::{Value, json};

use super::overrides::{Dress, On};
use crate::engine::Session;
use crate::model::{Element, Id, Schedule};
use crate::render::Prim;

fn run(s: &mut Session, cmd: &str, p: Value) -> Value {
    s.execute(cmd, &p).unwrap_or_else(|e| panic!("{cmd}: {e}"))
}

/// Four doors in a wall, marked A to D, in a schedule of them; the schedule's id and the doors'.
fn doors() -> (Session, Id, Vec<Id>) {
    let mut s = Session::new();
    run(&mut s, "wall", json!({"points": [[0, 0], [12000, 0]]}));
    let ids = ["A", "B", "C", "D"]
        .iter()
        .enumerate()
        .map(|(i, mark)| run(&mut s, "door", json!({"at": [1500 + 2500 * i, 0], "mark": mark}))["id"].as_u64().unwrap())
        .collect();
    let r = run(&mut s, "schedule", json!({"name": "Doors", "category": "door", "fields": ["Mark", "Width", "Height"], "sort": ["Mark"]}));
    (s, r["id"].as_u64().unwrap(), ids)
}

fn of(s: &Session, id: Id) -> Schedule {
    let Some(Element::Schedule(sc)) = s.model.elements.get(id) else { panic!("a schedule") };
    sc.clone()
}

/// The fills behind each cell of `id`'s rows, as its sheet has them.
fn fills(s: &Session, id: Id) -> Vec<Vec<Option<[u8; 3]>>> {
    let sc = of(s, id);
    let t = super::table(&s.model, &sc).unwrap();
    let dress = Dress::of(&s.model, &sc, On::Sheet);
    t.rows.iter().enumerate().map(|(j, row)| dress.row(&t, j, row).iter().map(|l| l.background).collect()).collect()
}

#[test]
fn a_rows_style_stays_with_its_element_and_a_cells_goes_over_it() {
    let (mut s, id, ids) = doors();
    let (red, blue, grey) = ([255, 0, 0], [0, 0, 255], [200, 200, 200]);
    run(
        &mut s,
        "schedule",
        json!({"name": "Doors", "override": [{"element": ids[1], "background": red}, {"element": ids[1], "field": "Width", "background": blue},
                                             {"field": "Width", "background": grey}]}),
    );
    let f = fills(&s, id);
    assert_eq!(f[1], [Some(red), Some(blue), Some(red)]);
    assert_eq!(f[0], [None, Some(grey), None]);
    // Sorted the other way, B is the third.
    run(&mut s, "schedule", json!({"name": "Doors", "sort": [{"field": "Mark", "descending": true}]}));
    assert_eq!(fills(&s, id)[2], [Some(red), Some(blue), Some(red)]);
    // One that says nothing takes the place's out.
    run(&mut s, "schedule", json!({"name": "Doors", "override": [{"element": ids[1]}]}));
    assert_eq!(fills(&s, id)[2], [None, Some(blue), None]);
    assert_eq!(of(&s, id).overrides.len(), 2);
}

#[test]
fn a_grouped_rows_style_is_its_groups() {
    let (mut s, id, ids) = doors();
    run(&mut s, "modify", json!({"id": ids[3], "mark": "A"}));
    run(
        &mut s,
        "schedule",
        json!({"name": "Doors", "fields": ["Mark", "Count"], "grouped": true, "override": [{"group": ["A"], "bold": true}]}),
    );
    let sc = of(&s, id);
    let t = super::table(&s.model, &sc).unwrap();
    let dress = Dress::of(&s.model, &sc, On::Sheet);
    let bold: Vec<bool> = t.rows.iter().enumerate().map(|(j, row)| dress.row(&t, j, row)[0].bold).collect();
    assert_eq!(bold, [true, false, false]);
}

#[test]
fn a_format_may_take_the_whole_row_compare_two_fields_and_show_in_one_place() {
    let (mut s, id, _) = doors();
    let yellow = [255, 255, 0];
    let rule = |more: Value| {
        let mut r = json!({"field": "Mark", "op": "equals", "value": "C", "background": yellow});
        r.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        json!({"name": "Doors", "conditional": [r]})
    };
    run(&mut s, "schedule", rule(json!({"row": true})));
    assert_eq!(fills(&s, id)[2], [Some(yellow); 3]);
    assert_eq!(fills(&s, id)[1], [None; 3]);
    run(&mut s, "schedule", rule(json!({"on": "screen"})));
    assert_eq!(fills(&s, id)[2], [None; 3]);
    let less = json!({"name": "Doors", "conditional": [{"field": "Width", "op": "less", "to": "Height", "background": yellow}]});
    run(&mut s, "schedule", less);
    assert!(fills(&s, id).iter().all(|r| *r == [None, Some(yellow), None]));
    assert!(s.execute("schedule", &rule(json!({"to": "Width"}))).unwrap_err().contains("not both"));
}

#[test]
fn a_line_under_the_title_says_the_projects_values() {
    let (mut s, id, _) = doors();
    run(&mut s, "project_info", json!({"client": "Oak Ltd"}));
    run(&mut s, "schedule", json!({"name": "Doors", "title_lines": ["For [Project: Client Name] [sic]"]}));
    assert_eq!(super::titles::said(&s.model, &of(&s, id).title_lines[0].text), "For Oak Ltd [sic]");
    let e = s.execute("schedule", &json!({"name": "Doors", "title_lines": ["a\nb"]}));
    assert!(e.unwrap_err().contains("one line"));
}

#[test]
fn the_sheet_draws_the_fills_and_the_lines_under_the_title() {
    let (mut s, id, ids) = doors();
    let sheet = run(&mut s, "sheet", json!({"number": "A-1", "name": "Doors"}))["id"].clone();
    run(&mut s, "place", json!({"sheet": sheet, "view": id, "at": [100, 100]}));
    let drawn = |s: &Session| crate::sheet::draw(&s.model, sheet.as_u64().unwrap()).unwrap();
    let before = drawn(&s).prims.len();
    let p = json!({"name": "Doors", "override": [{"element": ids[0], "background": [1, 2, 3], "height_mm": 20}],
                   "title_lines": ["Issued"]});
    run(&mut s, "schedule", p);
    let after = drawn(&s);
    let filled = |p: &&Prim| matches!(p, Prim::Fill { color: crate::render::Rgb(1, 2, 3), .. });
    let cells: Vec<f32> = after
        .prims
        .iter()
        .filter(filled)
        .filter_map(|p| if let Prim::Fill { rings, .. } = p { Some(rings[0][2].1 - rings[0][0].1) } else { None })
        .collect();
    assert_eq!(cells.len(), 3, "a fill for each cell of the row");
    assert!(cells.iter().all(|h| (h / cells[0] - 1.0).abs() < 0.01));
    assert!(after.prims.len() > before);
}

#[test]
fn schedules_follow_a_style_and_new_ones_take_the_projects() {
    let (mut s, id, _) = doors();
    run(&mut s, "schedule", json!({"name": "Doors", "appearance": {"stripe": [10, 10, 10]}, "save_style": "House"}));
    run(&mut s, "schedule_style", json!({"name": "House", "default": true, "follow": [id]}));
    let r = run(&mut s, "schedule", json!({"name": "Walls", "category": "wall", "fields": ["Type"]}));
    let walls = r["id"].as_u64().unwrap();
    assert_eq!(of(&s, walls).appearance.stripe, Some([10, 10, 10]));
    // Saved again, both take it.
    run(&mut s, "schedule", json!({"name": "Doors", "appearance": {"stripe": [20, 20, 20]}, "save_style": "House"}));
    assert_eq!(of(&s, walls).appearance.stripe, Some([20, 20, 20]));
    run(&mut s, "schedule_style", json!({"name": "House", "rename": "Office"}));
    assert_eq!((of(&s, walls).style.as_deref(), s.model.schedule_style.as_deref()), (Some("Office"), Some("Office")));
    let path = std::env::temp_dir().join(format!("schedule-style-{}.bimc", std::process::id()));
    run(&mut s, "save", json!({"path": path.to_str().unwrap()}));
    let mut other = Session::new();
    let r = other.execute("schedule_style", &json!({"path": path.to_str().unwrap()}));
    let _ = std::fs::remove_file(&path);
    assert_eq!(r.unwrap()["brought"], json!(["Office"]));
    run(&mut s, "schedule_style", json!({"name": "Office", "delete": true}));
    assert_eq!((of(&s, walls).style, of(&s, walls).appearance.stripe), (None, Some([20, 20, 20])));
}

#[test]
fn a_parameter_renamed_or_deleted_is_followed_by_what_is_styled_by_it() {
    let (mut s, id, _) = doors();
    run(&mut s, "parameter", json!({"name": "Rating", "kind": "text", "categories": ["door"]}));
    let p = json!({"name": "Doors", "fields": ["Mark", "Rating", "Width"],
                   "overrides": [{"field": "Rating", "bold": true}],
                   "conditional": [{"field": "Rating", "op": "equals", "value": "60", "bold": true}]});
    run(&mut s, "schedule", p);
    run(&mut s, "parameter", json!({"name": "Rating", "rename": "Fire Class"}));
    let sc = of(&s, id);
    assert_eq!(sc.overrides[0].field.as_deref(), Some("Fire Class"));
    assert_eq!(sc.conditional[0].field, "Fire Class");
    run(&mut s, "parameter", json!({"name": "Fire Class", "delete": true}));
    let sc = of(&s, id);
    assert!(sc.overrides.is_empty() && sc.conditional.is_empty());
}
