//! What a door's and a window's schedule reads beyond the category's own fields: its family's parameters, and
//! sizes written as tags letter them.

use serde_json::{Value, json};

use crate::engine::Session;
use crate::schedule::{self, FieldFormat, Kind, Show};
use crate::units::Units;

fn run(s: &mut Session, id: &str, p: Value) -> Value {
    s.execute(id, &p).unwrap_or_else(|e| panic!("{id}: {e}"))
}

fn id(v: &Value) -> u64 {
    v["id"].as_u64().or_else(|| v["ids"][0].as_u64()).unwrap_or_else(|| panic!("no id in {v}"))
}

/// A wall with a window of a family with values of its own, and a door.
fn house() -> (Session, u64, u64) {
    let mut s = Session::new();
    let wall = id(&run(&mut s, "wall", json!({"points": [[0, 0], [8000, 0]]})));
    run(
        &mut s,
        "family",
        json!({"name": "Double Hung", "category": "window", "types": {"A": {}, "B": {"Glazing": "Tempered"}},
            "parameters": [{"name": "Width", "value": 914.4}, {"name": "Height", "value": 1524}, {"name": "Sill Height", "value": 900},
                {"name": "Glazing", "kind": "text", "value": "Low-E"}, {"name": "Jamb Depth", "value": 114.3},
                {"name": "Vent", "kind": "yesno", "instance": true, "value": true}],
            "forms": [{"profile": [[-400, -40], [400, -40], [400, 40], [-400, 40]], "from": 0, "to": 40, "material": ""}]}),
    );
    let window = id(&run(&mut s, "window", json!({"wall": wall, "offset": 2000, "family": "Double Hung", "type": "B", "sill": 900})));
    let door = id(&run(&mut s, "door", json!({"wall": wall, "offset": 5000})));
    (s, window, door)
}

fn read(s: &Session, id: u64, field: &str) -> Option<String> {
    schedule::field_text(&s.model, id, field)
}

/// The rows of a new schedule of `of` showing `fields`.
fn rows(s: &mut Session, of: &str, fields: Value) -> Vec<Vec<Value>> {
    let made = run(s, "schedule", json!({"category": of, "name": "Openings", "fields": fields}));
    let at = s.model.elements.id(id(&made)).unwrap();
    let Some(crate::model::Element::Schedule(sc)) = s.model.elements.get(at).cloned() else { panic!("no schedule") };
    schedule::table(&s.model, &sc).unwrap().rows
}

#[test]
fn a_window_schedule_and_its_tags_read_its_familys_parameters() {
    let (mut s, window, door) = house();
    assert_eq!(read(&s, window, "Glazing").as_deref(), Some("Tempered"));
    assert_eq!(read(&s, window, "Jamb Depth").as_deref(), Some("114"));
    assert_eq!(rows(&mut s, "window", json!(["Glazing", "Vent"])), vec![vec![json!("Tempered"), json!(true)]]);
    run(&mut s, "tag", json!({"id": window, "label": "Glazing"}));
    // A window's family is no door's.
    assert!(!schedule::fields(&s.model, "door").iter().any(|(n, _)| n == "Glazing"));
    let e = s.execute("tag", &json!({"id": door, "label": "Glazing"})).unwrap_err();
    assert!(e.contains("no field `Glazing`"), "{e}");
}

#[test]
fn a_calculated_field_of_a_familys_name_stays_the_schedules() {
    // A schedule's calculated field called as one of its families' parameters, or as the head's height, stays its own.
    let (mut s, ..) = house();
    let fields = json!([{"name": "Head Height", "formula": "Sill + Height + 10", "kind": "length"},
        {"name": "Jamb Depth", "formula": "Width / 2", "kind": "length"}]);
    // Half the 914 mm its Width shows, of 914.4.
    assert_eq!(rows(&mut s, "window", fields), vec![vec![json!(2434.0), json!(457.0)]]);
    // A category's own field's name is still taken.
    let e =
        s.execute("schedule", &json!({"category": "window", "name": "Two", "fields": [{"name": "Sill", "formula": "Width"}]})).unwrap_err();
    assert!(e.contains("have a field of that name"), "{e}");
}

#[test]
fn a_length_reads_as_tags_letter_sizes_where_its_field_says_so() {
    let fmt = FieldFormat { feet_inches: Some(true), ..FieldFormat::default() };
    let said = |units, inches: f64| {
        let display = Default::default();
        let show = Show { units, display: &display, decimals: None, show_units: true, signs: None, rounding: None };
        schedule::shown_formatted(show, Kind::Length, Some(&fmt), &json!(inches * 25.4))
    };
    for (inches, text) in [(36.0, "3⁰"), (34.0, "2¹⁰"), (36.75, "3⁰⁻³⁄⁴"), (0.0, "0⁰"), (-18.0, "-1⁶"), (0.001, "0⁰")] {
        assert_eq!(said(Units::FeetInches, inches), text);
    }
    assert_eq!(said(Units::Millimetres, 36.0), "914 mm", "a metric project's lengths stay metric");
    let (mut s, ..) = house();
    let e = s
        .execute("schedule", &json!({"category": "window", "name": "Two", "fields": [{"name": "Count", "format": {"feet_inches": true}}]}))
        .unwrap_err();
    assert!(e.contains("only a length"), "{e}");
}

#[test]
fn the_built_in_lettering_has_every_figure_a_size_is_written_in() {
    for c in "⁰¹²³⁴⁵⁶⁷⁸⁹⁻⁄".chars() {
        assert!(crate::font::has(c), "{c}");
    }
}

#[test]
fn a_new_parameter_does_not_hide_behind_a_window_familys_own() {
    let mut s = Session::new();
    run(
        &mut s,
        "family",
        json!({"name": "Casement", "category": "window", "types": {"A": {"Width": 900, "Height": 1200}},
            "parameters": [{"name": "Width", "value": 900}, {"name": "Height", "value": 1200}, {"name": "Glazing", "kind": "text", "value": "Low-E"}],
            "forms": [{"profile": [["-Width/2", -20], ["Width/2", -20], ["Width/2", 20], ["-Width/2", 20]], "from": 0, "to": "Height", "material": ""}]}),
    );
    let ask = |categories: Value| json!({"name": "Glazing", "kind": "text", "categories": categories});
    let e = s.execute("parameter", &ask(json!(["wall", "window"]))).unwrap_err().to_string();
    assert!(e.contains("Casement") && e.contains("Glazing"), "{e}");
    run(&mut s, "parameter", ask(json!(["wall", "door"])));
    // Nor by being given to windows afterwards, or renamed to it.
    assert!(s.execute("parameter", &ask(json!(["wall", "window"]))).is_err());
    run(&mut s, "parameter", json!({"name": "Glass", "kind": "text", "categories": ["window"]}));
    assert!(s.execute("parameter", &json!({"name": "Glass", "rename": "Glazing"})).is_err());
    // One that was there first stays, and can be changed.
    std::sync::Arc::make_mut(&mut s.model).parameters.get_mut("Glazing").unwrap().categories = vec!["window".into()];
    run(&mut s, "parameter", json!({"name": "Glazing", "description": "What the glass is"}));
}
