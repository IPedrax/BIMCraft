//! The lists of views, sheets and annotations, through the `schedule` command.

use serde_json::{Value, json};

use crate::engine::Session;

fn run(s: &mut Session, cmd: &str, p: Value) -> Value {
    s.execute(cmd, &p).unwrap_or_else(|e| panic!("{cmd}: {e}"))
}

/// Two levels, a section and two sheets, the first with a plan and the section on it.
fn project() -> Session {
    let mut s = Session::new();
    run(&mut s, "wall", json!({"points": [[0, 0], [5000, 0]]}));
    run(&mut s, "level", json!({"name": "Upper", "elevation": 3000}));
    run(&mut s, "section", json!({"start": [0, -1000], "end": [5000, -1000], "name": "Cut"}));
    run(&mut s, "sheet", json!({"number": "A1", "name": "Plans"}));
    run(&mut s, "sheet", json!({"number": "A2", "name": "Notes"}));
    run(&mut s, "place", json!({"sheet": "A1", "view": "Cut", "at": [300, 300], "scale": 50}));
    s
}

/// A project with a wall type of two layers, `Lined`.
fn lined() -> Session {
    let mut s = Session::new();
    let layers = json!([{"function": "finish", "material": "Plaster", "thickness": 10},
                        {"function": "structure", "material": "Brick", "thickness": 200}]);
    run(&mut s, "type", json!({"category": "wall", "name": "Lined", "layers": layers}));
    s
}

fn list(s: &mut Session, cat: &str, fields: Value) -> Vec<Value> {
    let r = run(s, "schedule", json!({"name": format!("{cat} list"), "category": cat, "fields": fields, "sort": [fields[0]]}));
    r["rows"].as_array().unwrap().clone()
}

#[test]
fn every_view_is_listed_with_what_it_is_and_the_sheet_it_stands_on() {
    let mut s = project();
    let rows = list(&mut s, "views", json!(["View Name", "View Type", "Associated Level", "Sheet Number", "Sheet Name"]));
    let row = |name: &str| rows.iter().find(|r| r[0] == name).unwrap_or_else(|| panic!("no {name} in {rows:?}")).clone();
    assert_eq!(row("Upper"), json!(["Upper", "Floor Plan", "Upper", null, null]));
    assert_eq!(row("Cut"), json!(["Cut", "Section", null, "A1", "Plans"]));
    assert_eq!(row("views list")[1], "Schedule", "the list is a view itself");
}

#[test]
fn a_view_is_renamed_in_its_list_and_what_is_worked_out_is_refused() {
    let mut s = project();
    list(&mut s, "views", json!(["View Name", "View Type"]));
    let cut = s.model.view_named("Cut").unwrap();
    let set = json!([{"ids": [cut], "field": "View Name", "value": "Long section"}, {"ids": [cut], "field": "View Type", "value": "Plan"}]);
    let r = run(&mut s, "schedule_edit", json!({"schedule": "views list", "set": set}));
    assert_eq!(s.model.view_name(cut), Some("Long section"));
    assert_eq!(r["refused"].as_array().unwrap().len(), 1, "{r}");
}

#[test]
fn a_sheet_says_its_scale_and_may_be_kept_out_of_the_list() {
    let mut s = project();
    let rows = list(&mut s, "sheets", json!(["Number", "Title Block", "Scale", "Views"]));
    assert_eq!(rows.len(), 2);
    assert_eq!((&rows[0][2], &rows[0][3]), (&json!("1 : 50"), &json!(1.0)), "{rows:?}");
    assert_eq!((&rows[1][2], &rows[1][3]), (&Value::Null, &json!(0.0)), "{rows:?}");
    let a2 = s.model.sheets().into_iter().find(|id| s.model.sheet(*id).is_some_and(|x| x.number == "A2")).unwrap();
    run(&mut s, "modify", json!({"id": a2, "unlisted": true}));
    assert_eq!(list(&mut s, "sheets", json!(["Number"])), [json!(["A1"])]);
}

#[test]
fn view_filters_dont_pick_views() {
    let mut s = project();
    assert!(s.execute("filter", &json!({"name": "F", "categories": ["views"]})).is_err());
}

#[test]
fn a_takeoff_of_materials_has_a_row_for_each_layer_and_adds_up_to_the_takeoff_command() {
    let mut s = lined();
    run(&mut s, "wall", json!({"points": [[0, 0], [5000, 0], [5000, 4000]], "type": "Lined"}));
    run(&mut s, "door", json!({"at": [2500, 0]}));
    let fields = json!(["Material", "Function", "Area", {"name": "Volume", "total": true}, "Count"]);
    let r = run(&mut s, "schedule", json!({"name": "Materials", "category": "materiallayer", "fields": fields, "sort": ["Material"]}));
    let rows = r["rows"].as_array().unwrap();
    let layers: usize = s.model.elements.values().filter_map(|e| crate::takeoff::layers_of(&s.model, e)).map(|(_, _, l)| l.len()).sum();
    assert!(layers >= 4 && rows.len() == layers, "{r}");
    let sum: f64 = rows.iter().map(|x| x[3].as_f64().unwrap()).sum();
    let known = run(&mut s, "takeoff", json!({"name": "Old"}));
    let known: f64 = known["rows"].as_array().unwrap().iter().filter_map(|x| x["volume_m3"].as_f64()).sum();
    assert!((sum - known).abs() < 0.01, "{sum} for {known}");
    // Only one material, grouped by type.
    let one = rows[0][0].clone();
    let p = json!({"name": "Materials", "filters": [{"field": "Material", "op": "equals", "value": one}], "grouped": true});
    let r = run(&mut s, "schedule", p);
    assert!(r["rows"].as_array().unwrap().iter().all(|x| x[0] == one), "{r}");
}

#[test]
fn a_materials_density_reaches_the_table_kept() {
    let mut s = lined();
    run(&mut s, "wall", json!({"points": [[0, 0], [5000, 0]], "type": "Lined"}));
    run(&mut s, "schedule", json!({"name": "Materials", "category": "materiallayer", "fields": ["Material", "Mass"]}));
    let id = s.model.view_named("Materials").unwrap();
    let table = |s: &Session| {
        let Some(crate::model::Element::Schedule(sc)) = s.model.elements.get(id) else { panic!("no schedule") };
        super::table_kept(&s.model, Some(id), sc).unwrap().rows.clone()
    };
    let before = table(&s);
    let name = before[0][0].as_str().unwrap().to_string();
    run(&mut s, "material", json!({"name": name, "density": 1234.0}));
    assert_ne!(before, table(&s));
}

#[test]
fn a_view_placed_reaches_the_sheet_list_kept() {
    let mut s = project();
    list(&mut s, "sheets", json!(["Number", "Views"]));
    let id = s.model.view_named("sheets list").unwrap();
    let views = |s: &Session| {
        let Some(crate::model::Element::Schedule(sc)) = s.model.elements.get(id) else { panic!("no schedule") };
        super::table_kept(&s.model, Some(id), sc).unwrap().rows.iter().map(|r| r[1].as_f64().unwrap()).sum::<f64>()
    };
    assert_eq!(views(&s), 1.0);
    run(&mut s, "place", json!({"sheet": "A2", "view": "Upper", "at": [200, 200], "scale": 100}));
    assert_eq!(views(&s), 2.0);
}

#[test]
fn a_schedule_is_duplicated_with_its_fields_and_order() {
    let mut s = project();
    list(&mut s, "sheets", json!(["Number", "Title Block"]));
    let made = run(&mut s, "duplicate_view", json!({"view": "sheets list"}));
    let of = |s: &Session, name: &str| {
        let id = s.model.view_named(name).unwrap();
        let Some(crate::model::Element::Schedule(sc)) = s.model.elements.get(id) else { panic!("no schedule") };
        super::table(&s.model, sc).unwrap().rows
    };
    assert_eq!(of(&s, made["name"].as_str().unwrap()), of(&s, "sheets list"));
    assert!(s.execute("duplicate_view", &json!({"view": "sheets list", "mode": "dependent"})).is_err());
}
