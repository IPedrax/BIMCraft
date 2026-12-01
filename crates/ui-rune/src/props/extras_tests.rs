//! The rows the project's data adds to the palette, with no window: the project's parameters of the category and a component's family
//! parameters, and an edit of each through the palette as `modify` with `params`.

use bimcraft_core::model::{Element, Id};
use rune::TextEdit;
use serde_json::{Value, json};

use super::*;
use crate::app::App;

fn walls(app: &App) -> Vec<Id> {
    app.session.model.elements.iter().filter(|(_, e)| matches!(e, Element::Wall(_))).map(|(id, _)| *id).collect()
}

fn param(app: &App, id: Id, name: &str) -> Option<Value> {
    app.session.model.elements.get(id).and_then(Element::params).and_then(|p| p.get(name)).cloned()
}

fn field(app: &App, key: &str) -> usize {
    app.palette.fields.iter().position(|f| f.key == key).unwrap_or_else(|| panic!("no field {key}"))
}

#[test]
fn a_project_parameter_of_the_category_is_a_row_and_an_edit_sets_it_on_every_wall_selected() {
    let mut app = App::sample();
    for p in [
        json!({"name": "Fire Rating", "kind": "text", "categories": ["wall"]}),
        json!({"name": "Load Bearing", "kind": "yesno", "categories": ["wall"]}),
        json!({"name": "Door Note", "kind": "text", "categories": ["door"]}),
    ] {
        let made = app.session.execute("parameter", &p);
        assert!(made.is_ok(), "{made:?}");
    }
    let two: Vec<Id> = walls(&app).into_iter().take(2).collect();
    assert_eq!(two.len(), 2);
    app.select(two.clone());
    let group = app.palette.panel.groups.iter().find(|g| g.key == "Project Parameters").expect("the group");
    let keys: Vec<&str> = group.rows.iter().map(|r| r.key).collect();
    assert_eq!(keys, ["params.Fire Rating", "params.Load Bearing"], "a door's parameter is not a wall's");
    assert!(matches!(group.rows[1].editor, Editor::Check(false)));

    let at = field(&app, "params.Fire Rating");
    app.palette.fields[at].edit = TextEdit::new("2 h");
    assert!(app.commit_field(at), "{:?}", app.message);
    assert!(app.set_check("params.Load Bearing", true), "{:?}", app.message);
    for w in &two {
        assert_eq!(param(&app, *w, "Fire Rating"), Some(json!("2 h")), "{w}");
        assert_eq!(param(&app, *w, "Load Bearing"), Some(json!(true)), "{w}");
    }
    // Walls that differ show a blank, and a group of one wall shows what it has.
    let other = walls(&app).into_iter().find(|w| !two.contains(w)).expect("a third wall");
    app.select(vec![two[0], other]);
    let blank = app.palette.panel.row("params.Fire Rating").map(|r| r.shown.clone());
    assert_eq!(blank.as_deref(), Some(""), "one has it and the other has not: blank, not a value");
    app.select(vec![two[0]]);
    assert_eq!(app.palette.panel.row("params.Fire Rating").map(|r| r.shown.as_str()), Some("2 h"));
}

#[test]
fn a_number_parameter_is_typed_whole_and_a_read_only_one_is_not_a_field() {
    let mut app = App::sample();
    let made = app.session.execute("parameter", &json!({"name": "Max Load", "kind": "number", "categories": ["wall"]}));
    assert!(made.is_ok(), "{made:?}");
    let made = app.session.execute("parameter", &json!({"name": "Tag", "kind": "text", "categories": ["wall"], "read_only": true}));
    assert!(made.is_ok(), "{made:?}");
    let wall = walls(&app)[0];
    app.select(vec![wall]);
    assert!(app.palette.panel.row("params.Tag").is_some_and(|r| r.editor == Editor::Read));
    assert!(app.palette.fields.iter().all(|f| f.key != "params.Tag"));
    let at = field(&app, "params.Max Load");
    app.palette.fields[at].edit = TextEdit::new("12.5");
    assert!(app.commit_field(at), "{:?}", app.message);
    assert_eq!(param(&app, wall, "Max Load"), Some(json!(12.5)), "a number, as typed");
}

/// A cabinet with an instance length (Height), a yes or no and a text, and two components of it.
fn cabinets(app: &mut App) -> Vec<Id> {
    let family = json!({
        "name": "Cabinet",
        "parameters": [
            {"name": "Width", "value": 600},
            {"name": "Depth", "value": 500},
            {"name": "Height", "instance": true, "value": 900},
            {"name": "Padded", "kind": "yesno", "instance": true, "value": 0},
            {"name": "Label", "kind": "text", "instance": true, "group": "identity-data"}
        ],
        "types": {"Small": {"Width": 500}},
        "forms": [{"profile": [[0, 0], ["Width", 0], ["Width", "Depth"], [0, "Depth"]], "to": "Height"}]
    });
    let made = app.session.execute("family", &family);
    assert!(made.is_ok(), "{made:?}");
    (0..2)
        .map(|i| {
            let at = json!([-40000.0 + 3000.0 * f64::from(i), -40000.0]);
            let made = app.session.execute("component", &json!({"family": "Cabinet", "type": "Small", "at": at}));
            made.ok().and_then(|v| v["id"].as_u64()).unwrap_or_default()
        })
        .collect()
}

#[test]
fn a_components_family_parameters_are_rows_under_the_headings_and_an_edit_reaches_every_component() {
    let mut app = App::sample();
    let ids = cabinets(&mut app);
    assert!(ids.iter().all(|i| *i != 0), "{ids:?}");
    app.select(ids.clone());
    let panel = &app.palette.panel;
    let rows = panel.groups.iter().flat_map(|g| g.rows.iter()).map(|r| r.key);
    let keys: Vec<&str> = rows.filter(|k| k.starts_with("params.") && !k.starts_with("params.Phase")).collect();
    assert_eq!(keys.len(), 3, "the instance parameters, not the type's Width: {keys:?}");
    assert!(panel.row("params.Width").is_none() && panel.row("params.Height").is_some());
    assert!(
        panel.groups.iter().any(|g| g.key == "Identity Data" && g.rows.iter().any(|r| r.key == "params.Label")),
        "{:?}",
        panel.groups.iter().map(|g| g.key).collect::<Vec<_>>()
    );

    let height = field(&app, "params.Height");
    app.palette.fields[height].edit = TextEdit::new("1000");
    assert!(app.commit_field(height), "{:?}", app.message);
    assert!(app.set_check("params.Padded", true), "{:?}", app.message);
    let label = field(&app, "params.Label");
    app.palette.fields[label].edit = TextEdit::new("Kitchen");
    assert!(app.commit_field(label), "{:?}", app.message);
    for id in &ids {
        let values = bimcraft_core::element_json(&app.session.model, *id)["values"].clone();
        assert_eq!(values["Height"], json!(1000.0), "{id}: {values}");
        assert_eq!(values["Label"], json!("Kitchen"), "{id}: {values}");
        assert_ne!(values["Padded"].as_f64().unwrap_or(0.0), 0.0, "{id}: {values}");
    }
}

#[test]
fn a_key_is_made_once_and_the_same_name_gives_the_same_key() {
    let (a, b) = (interned("params.Once".to_string()), interned("params.Once".to_string()));
    assert!(a.is_some() && a.map(str::as_ptr) == b.map(str::as_ptr), "one allocation for one name");
    assert!(interned("x".repeat(MOST_LEN + 1)).is_none(), "a name too long has no row");
}

#[test]
fn phasing_rows_list_the_phases_and_a_pick_sets_the_phase_demolished_on_the_walls() {
    let mut app = App::sample();
    let two: Vec<Id> = walls(&app).into_iter().take(2).collect();
    app.select(two.clone());
    let group = app.palette.panel.groups.iter().find(|g| g.key == "Phasing").expect("the group");
    let labels: Vec<&str> = group.rows.iter().map(|r| r.label.as_str()).collect();
    assert_eq!(&labels[..2], ["Phase Created", "Phase Demolished"], "{labels:?}");
    let created = group.rows[0].shown.clone();
    assert_eq!(created, app.session.model.phases[0], "the first phase, where none was said");
    assert_eq!(group.rows[1].shown, "<None>");
    let Editor::Choice { options, .. } = &group.rows[1].editor else { panic!("a list") };
    assert_eq!(options.len(), app.session.model.phases.len() + 1, "none, and each phase");
    let later = app.session.model.phases.last().cloned().expect("a phase");
    assert!(app.choose_row("params.Phase Demolished", options.len() - 1), "{:?}", app.message);
    for w in &two {
        let e = app.session.model.elements.get(*w).expect("a wall");
        assert_eq!(phasing::value(&app.session.model, e, phasing::DEMOLISHED), Some(later.as_str()), "{w}");
    }
    assert_eq!(app.palette.panel.row("params.Phase Demolished").map(|r| r.shown.clone()), Some(later));
}
