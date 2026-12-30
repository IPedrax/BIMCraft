//! The rows the project's data adds to the palette, with no window: the project's parameters of the category and a component's family
//! parameters, and an edit of each through the palette as `modify` with `params`.

use bimcraft_core::model::{Element, Id, Location};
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
fn properties_edit_currency_exactly_and_keep_multiline_text_read_only() {
    let mut app = App::sample();
    let family = json!({
        "name": "Details",
        "parameters": [
            {"name":"Instructions","kind":"multilinetext","instance":true,"value":"  First\nLast  "},
            {"name":"Price","kind":"currency","instance":true,"value":"0.0000"}
        ],
        "types": {"A": {}},
        "forms": [{"profile": [[0, 0], [1000, 0], [1000, 500], [0, 500]], "to": 500}]
    });
    app.session.execute("family", &family).expect("the family with instance parameters");
    let placed = app.session.execute("component", &json!({"family":"Details","type":"A","at":[-40000,-40000]})).expect("the component");
    let id = placed["id"].as_u64().expect("its id");
    app.select(vec![id]);
    let instructions = app.palette.panel.row("params.Instructions").expect("the multiline row");
    assert_eq!(instructions.editor, Editor::Read);
    assert_eq!(instructions.shown, "  First\nLast  ");

    let price = field(&app, "params.Price");
    app.palette.fields[price].edit = TextEdit::new("922337203685477.5807");
    assert!(app.commit_field(price), "{:?}", app.message);
    assert_eq!(param(&app, id, "Price"), Some(json!("922337203685477.5807")));
    assert_eq!(bimcraft_core::element_json(&app.session.model, id)["values"]["Instructions"], "  First\nLast  ");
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

fn first_of(app: &App, category: &str) -> Id {
    app.session.model.elements.iter().find(|(_, e)| e.category() == category).map(|(id, _)| *id).unwrap_or_else(|| panic!("a {category}"))
}

fn block<'a>(app: &'a App, kind: &str) -> Option<&'a Block> {
    app.palette.panel.blocks.iter().find(|b| b.kind == kind)
}

fn json_of(app: &App, id: Id, key: &str) -> Value {
    bimcraft_core::element_json(&app.session.model, id)[key].clone()
}

#[test]
fn a_walls_layers_are_drawn_to_thickness_with_the_lines_it_is_located_by_and_a_press_moves_the_line() {
    let mut app = App::sample();
    let wall = first_of(&app, "wall");
    app.select(vec![wall]);
    let layers = block(&app, "layers").expect("the layers of the wall's type");
    let (lines, bands): (Vec<&Patch>, Vec<&Patch>) = layers.picture.patches.iter().partition(|q| q.bar > 0.0);
    assert_eq!(lines.len(), 6, "the six lines a wall is located by");
    assert_eq!(lines.iter().filter(|q| q.picked).count(), 1, "and the one it has is picked");
    assert!(
        !bands.is_empty() && (bands.iter().map(|q| q.rect[2]).sum::<f32>() - 260.0).abs() < 0.1,
        "the layers fill the width, to thickness"
    );
    assert!(layers.note.starts_with("Location line"), "{}", layers.note);

    let interior = lines.iter().find(|q| q.name == Location::InteriorFinish.label()).map(|q| q.arg).expect("the interior face's line");
    assert!(app.palette_block("layers", interior), "{:?}", app.message);
    assert_eq!(json_of(&app, wall, "location"), json!("interior-finish"));
    let layers = block(&app, "layers").expect("still there");
    assert!(layers.picture.patches.iter().any(|q| q.picked && q.name == Location::InteriorFinish.label()), "the line moved on the picture");
    assert!(!app.palette_block("layers", usize::MAX), "a layer is no place to press");
    assert!(!app.palette_block("layers", 99) && !app.palette_block("nothing", 0));

    // A slab's layers run down, with no line to press.
    let floor = first_of(&app, "floor");
    app.select(vec![floor]);
    if let Some(b) = block(&app, "layers") {
        assert!(b.picture.patches.iter().all(|q| q.bar == 0.0), "no location lines on a slab");
        assert!(
            b.picture.patches.iter().all(|q| q.rect[2] > 259.0),
            "its layers lie one over the other: {:?}",
            b.picture.patches.iter().map(|q| q.rect).collect::<Vec<_>>()
        );
    }
}

#[test]
fn the_ways_a_door_opens_are_four_tiles_and_a_press_flips_the_doors_selected() {
    let mut app = App::sample();
    let door = first_of(&app, "door");
    app.select(vec![door]);
    let opens = block(&app, "opens").expect("a swing door has Opens positions");
    assert_eq!(opens.picture.patches.len(), 4);
    assert_eq!(opens.picture.patches.iter().filter(|q| q.picked).count(), 1, "the one it has, as placed or not");
    assert!(app.palette_block("opens", 1), "{:?}", app.message);
    assert_eq!((json_of(&app, door, "flip_hand"), json_of(&app, door, "flip_facing")), (json!(true), json!(false)));
    let opens = block(&app, "opens").expect("still there");
    assert!(opens.picture.patches[1].picked && opens.picture.patches.iter().filter(|q| q.picked).count() == 1);
    assert!(!app.palette_block("opens", 9), "a tile that is none");
    // A wall has no Opens.
    app.select(vec![first_of(&app, "wall")]);
    assert!(block(&app, "opens").is_none());
}

#[test]
fn a_floors_slope_has_presets_that_keep_its_direction_and_one_with_no_arrow_says_it_is_flat() {
    let mut app = App::sample();
    // The sample's floors have no slope arrow: flat, said, with nothing to press.
    app.select(vec![first_of(&app, "floor")]);
    let flat = block(&app, "slope").expect("the slope block");
    assert!(flat.picture.patches.is_empty() && flat.note.contains("no slope arrow"), "{}", flat.note);

    let level = app.level.expect("a level");
    let made = app.session.execute(
        "floor",
        &json!({"boundary": [[-40000.0, -40000.0], [-36000.0, -40000.0], [-36000.0, -36000.0], [-40000.0, -36000.0]], "level": level,
            "slope": 3.0, "arrow": [[-40000.0, -38000.0], [-36000.0, -38000.0]]}),
    );
    assert!(made.is_ok(), "{made:?}");
    let id = app.session.model.elements.iter().filter(|(_, e)| matches!(e, Element::Floor(_))).map(|(id, _)| *id).max().expect("a floor");
    app.select(vec![id]);
    let sloped = block(&app, "slope").expect("the slope block");
    assert_eq!(sloped.picture.patches.len(), 4, "Flat, 1%, 2% and 5%");
    assert!(sloped.picture.patches.iter().all(|q| !q.picked), "3 degrees is none of them");
    assert!(app.palette_block("slope", 2), "{:?}", app.message);
    let want = (0.02_f64).atan().to_degrees();
    assert!((json_of(&app, id, "slope").as_f64().unwrap_or(f64::NAN) - want).abs() < 1e-9, "{}", json_of(&app, id, "slope"));
    assert!(block(&app, "slope").is_some_and(|b| b.picture.patches[2].picked), "2% is picked now");
    assert!(app.palette_block("slope", 0), "{:?}", app.message);
    assert!(json_of(&app, id, "slope").as_f64().unwrap_or(0.0).abs() < 1e-9, "flat (the JSON leaves a zero out)");
    assert!(!app.palette_block("slope", 9));
}

#[test]
fn the_view_template_is_a_list_of_the_projects_templates_and_none() {
    let mut app = App::sample();
    let made = app.session.execute("template", &json!({"name": "Plans", "scale": 100}));
    assert!(made.is_ok(), "{made:?}");
    app.select(Vec::new());
    let Some(Editor::Choice { current, options }) = app.palette.panel.row("template").map(|r| r.editor.clone()) else { panic!("a list") };
    // The project starts with templates of its own: none first, then each by name.
    let mut want = vec!["<None>".to_string()];
    want.extend(app.session.model.view_templates.keys().cloned());
    let labels: Vec<String> = options.iter().map(|o| o.label.clone()).collect();
    assert_eq!((current, labels), (Some(0), want.clone()));
    let at = want.iter().position(|n| n == "Plans").expect("Plans is listed");
    assert!(app.choose_row("template", at), "{:?}", app.message);
    assert_eq!(app.palette.panel.row("template").map(|r| r.shown.as_str()), Some("Plans"));
    assert!(app.choose_row("template", 0), "{:?}", app.message);
    assert_eq!(app.palette.panel.row("template").map(|r| r.shown.as_str()), Some("<None>"));
}
