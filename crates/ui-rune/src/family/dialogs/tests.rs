//! The family dialogs as data, with no window: opened on a document of an `App`, a button pressed, a box typed in, and what they made read
//! from the commands' effect on the draft (the project's family is never touched). Replays the intent of egui's `family_types_dialog`,
//! `family_formulas` and `family_category_dialog`.

use bimcraft_core::family::{CENTER_FRONT_BACK, CENTER_LEFT_RIGHT, Category, Expr, Family, Group, PlaneRef, Under, Visibility};
use serde_json::json;

use super::Kind;
use crate::app::App;
use crate::discipline::{Cell, Discipline};
use crate::family::select::{How, Picked};

const CABINET: &str = r#"{"name": "Cabinet", "category": "generic", "parameters": [{"name": "Width", "value": 1000}, {"name": "Height", "formula": "Width / 2"}, {"name": "Depth", "value": 600}, {"name": "Show Top", "kind": "yesno", "group": "visibility", "value": true}, {"name": "Note", "kind": "text", "instance": true, "value": "dry"}], "types": {"A": {}, "B": {"Width": 600}}, "forms": [{"profile": [[0, 0], ["Width", 0], ["Width", "Depth"], [0, "Depth"]], "to": "Height"}]}"#;

const BOX: &str = r#"{"name": "Box", "category": "furniture", "parameters": [{"name": "Width", "value": 1000}], "types": {"A": {}}, "forms": [{"profile": [[0, 0], ["Width", 0], ["Width", 1000], [0, 1000]], "to": 500}]}"#;

const LEFT: &str = "11111111-1111-4111-8111-000000000001";
const RIGHT: &str = "11111111-1111-4111-8111-000000000002";

/// A box family with its Width labelling a dimension between two planes: Small 600, Large 1400.
fn labelled() -> String {
    format!(
        r#"{{"name": "Frame", "category": "generic", "parameters": [{{"name": "Width", "value": 1000}}], "types": {{"Small": {{"Width": 600}}, "Large": {{"Width": 1400}}}}, "ref_planes": [{{"guid": "{LEFT}", "name": "Left", "start": [-500, -2000, 0], "end": [-500, 2000, 0], "up": [0, 0, 1]}}, {{"guid": "{RIGHT}", "name": "Right", "start": [500, -2000, 0], "end": [500, 2000, 0], "up": [0, 0, 1]}}], "forms": [{{"profile": [[-100, 0], [100, 0], [100, 50], [-100, 50]], "from": -400, "to": 400}}], "dimensions": [{{"refs": [{{"plane": "{LEFT}"}}, {{"plane": "{RIGHT}"}}], "at": [0, -700, 0], "label": "Width"}}]}}"#
    )
}

/// The sample project with `family` loaded, and its document open.
fn with(family: &str, name: &str) -> App {
    let mut app = App::sample();
    let definition: serde_json::Value = serde_json::from_str(family).expect("a family as JSON");
    let loaded = app.session.execute("family", &definition);
    assert!(loaded.is_ok(), "{loaded:?}");
    assert!(app.edit_family(name), "{:?}", app.message);
    app
}

fn open(app: &mut App, kind: Kind) {
    assert!(app.open_family_dialog(kind), "{:?}", app.message);
}

fn dialog(app: &App) -> &dyn Discipline {
    &*app.families.active_doc().and_then(|d| d.dialogs.open.as_ref()).expect("a dialog is open").dialog
}

fn cells(app: &App) -> Vec<Cell> {
    dialog(app).sections().into_iter().flat_map(|s| s.rows).flatten().collect()
}

/// The place of the box named `name`.
fn edit_named(app: &App, name: &str) -> usize {
    cells(app)
        .into_iter()
        .find_map(|c| match c {
            Cell::Field { edit, name: n, .. } | Cell::Area { edit, name: n, .. } if n == name => Some(edit),
            _ => None,
        })
        .unwrap_or_else(|| panic!("a box named {name}"))
}

fn has_field(app: &App, name: &str) -> bool {
    cells(app).iter().any(|c| matches!(c, Cell::Field { name: n, .. } if n == name))
}

fn has_text(app: &App, words: &str) -> bool {
    cells(app).iter().any(|c| matches!(c, Cell::Text { text, .. } if text == words))
}

fn type_into(app: &mut App, name: &str, text: &str) {
    let i = edit_named(app, name);
    app.family_dialog_edit(i).replace_text(text.to_string());
}

fn press(app: &mut App, action: &str, arg: usize) -> bool {
    app.family_dialog_press(action, arg)
}

fn draft(app: &App) -> Family {
    app.families.active_doc().and_then(|d| d.family().cloned()).expect("the draft")
}

fn error(app: &App) -> String {
    dialog(app).error().unwrap_or_default().to_string()
}

fn names(f: &Family) -> Vec<&str> {
    f.parameters.iter().map(|p| p.name.as_str()).collect()
}

fn place(app: &App, name: &str) -> usize {
    draft(app).parameters.iter().position(|p| p.name == name).unwrap_or_else(|| panic!("a parameter named {name}"))
}

/// The ticks of the buttons named `action`: (arg, on, enabled).
fn checks(app: &App, action: &str) -> Vec<(usize, bool, bool)> {
    cells(app)
        .into_iter()
        .filter_map(|c| match c {
            Cell::Check { action: a, arg, on, enabled, .. } if a == action => Some((arg, on, enabled)),
            _ => None,
        })
        .collect()
}

#[test]
fn the_kinds_have_a_name_and_each_opens_on_a_document() {
    let mut app = with(CABINET, "Cabinet");
    // Visibility Settings, Filter and IDs of Selection are of what is selected.
    select(&mut app, &[Picked::Form(0)]);
    for kind in Kind::ALL {
        assert!(!kind.label().is_empty());
        open(&mut app, kind);
        let d = dialog(&app);
        assert!(!d.title().is_empty() && !d.sections().is_empty() && !d.foot().is_empty(), "{kind:?}");
        assert!(!press(&mut app, "cancel", 0), "Cancel closes {kind:?}");
        assert!(!app.family_dialog_open());
    }
    // With no document shown there is nothing to open one on.
    app.show_project();
    assert!(!app.open_family_dialog(Kind::Types) && !app.family_dialog_open());
}

#[test]
fn a_value_typed_for_a_type_is_the_types_own_and_ok_is_one_undo_step() {
    let mut app = with(CABINET, "Cabinet");
    open(&mut app, Kind::Types);
    app.family_dialog_choose(0, 1);
    type_into(&mut app, "Parameter Value Depth", "450");
    assert!(!draft(&app).types["B"].contains_key("Depth"), "nothing reaches the draft before Apply or OK");
    assert!(!press(&mut app, "ok", 0) && !app.family_dialog_open(), "OK closes it");
    let f = draft(&app);
    assert_eq!(f.types["B"]["Depth"], json!(450.0));
    assert!(!f.types["A"].contains_key("Depth"), "the type shown's own value, not the others'");
    assert!(app.family_undo());
    assert!(!draft(&app).types["B"].contains_key("Depth"), "one step took it back");
    // Another type, blank: the family's value again.
    open(&mut app, Kind::Types);
    app.family_dialog_choose(0, 1);
    type_into(&mut app, "Parameter Value Width", "");
    assert!(!press(&mut app, "ok", 0));
    assert!(!draft(&app).types["B"].contains_key("Width"), "blank: the type goes by the family's");
}

#[test]
fn family_types_preserve_multiline_whitespace_and_exact_currency() {
    let mut app = with(
        r#"{"name":"Details","category":"generic","types":{"A":{}},"parameters":[
            {"name":"Instructions","kind":"multilinetext","instance":true,"value":"Existing"},
            {"name":"Price","kind":"currency","value":"3.0000"},
            {"name":"Credit","kind":"currency","formula":"-0.1234"}
        ],"forms":[{"profile":[[0,0],[1000,0],[1000,500],[0,500]],"to":500}]}"#,
        "Details",
    );
    let before = draft(&app);
    open(&mut app, Kind::Types);
    assert!(cells(&app).iter().any(|c| matches!(c, Cell::Area { name, .. } if name == "Parameter Value Instructions")));
    assert!(has_text(&app, "-0.1234"));
    type_into(&mut app, "Parameter Value Instructions", "  First\r\n\r\nLast  \n");
    type_into(&mut app, "Parameter Value Price", "1.23456");
    assert!(press(&mut app, "apply", 0));
    assert!(!error(&app).is_empty());
    assert_eq!(draft(&app), before);

    type_into(&mut app, "Parameter Value Price", "922337203685477.5807");
    assert!(!press(&mut app, "ok", 0));
    let family = draft(&app);
    assert_eq!(family.parameters[place(&app, "Instructions")].value, json!("  First\n\nLast  \n"));
    assert_eq!(family.types["A"]["Price"], json!("922337203685477.5807"));
}

#[test]
fn a_types_note_cleared_goes_back_to_the_familys() {
    let mut app = with(
        r#"{"name":"Details","category":"generic","types":{"A":{"Notes":"Own note"}},"parameters":[
            {"name":"Notes","kind":"multilinetext","value":"Family note"}
        ],"forms":[{"profile":[[0,0],[1000,0],[1000,500],[0,500]],"to":500}]}"#,
        "Details",
    );
    open(&mut app, Kind::Types);
    type_into(&mut app, "Parameter Value Notes", "");
    assert!(!press(&mut app, "ok", 0));
    assert_eq!(draft(&app).types["A"].get("Notes"), None, "the type inherits the family's note again");
}

#[test]
fn family_types_pick_embedded_images_and_carry_them_into_the_project() {
    let png = include_bytes!("../../../../../assets/app-icon/hicolor/16x16/apps/io.github.ipedrax.bimcraft.png");
    let picture = bimcraft_core::texture::Picture::import("Photo.png", png).expect("the embedded picture");
    let key = picture.id();
    let mut app = with(
        &json!({"name":"Details","category":"generic","types":{"A":{}},"parameters":[
            {"name":"Photo","kind":"image","value":key}],"images":{(key.clone()):picture},
            "forms":[{"profile":[[0,0],[1000,0],[1000,500],[0,500]],"to":500}]})
        .to_string(),
        "Details",
    );
    open(&mut app, Kind::Types);
    let pick = cells(&app)
        .into_iter()
        .filter_map(|cell| match cell {
            Cell::Pick { pick, .. } => Some(pick),
            _ => None,
        })
        .find(|pick| dialog(&app).choice(*pick).is_some_and(|c| c.name == "Parameter Value Photo"))
        .expect("an image picker");
    let choice = dialog(&app).choice(pick).expect("the pictures in the draft");
    // The list holds the project's pictures too: the family's is found by its name.
    let photo = choice.options.iter().position(|o| o == "Photo.png").expect("the family's picture is listed");
    assert_eq!(choice.current, Some(photo));
    app.family_dialog_choose(pick, 0);
    assert!(press(&mut app, "apply", 0));
    assert_eq!(draft(&app).types["A"].get("Photo"), Some(&serde_json::Value::Null));
    app.family_dialog_choose(pick, photo);
    assert!(!press(&mut app, "ok", 0));

    let doc = app.families.active_doc().expect("the draft document");
    let params = doc.load_params(None).expect("the family load parameters");
    let mut fresh = bimcraft_core::engine::Session::new();
    fresh.execute("family", &params).expect("a project that does not have the picture yet can load the family");
    assert!(fresh.model.images.contains_key(&key));
    assert_eq!(fresh.model.families["Details"].types["A"]["Photo"], json!(key));
}

#[test]
fn an_instance_parameter_is_marked_default_and_its_value_is_the_familys() {
    let mut app = with(CABINET, "Cabinet");
    open(&mut app, Kind::Types);
    assert!(has_text(&app, "Note (default)") && has_text(&app, "Width") && !has_text(&app, "Width (default)"));
    type_into(&mut app, "Parameter Value Note", "wet");
    assert!(press(&mut app, "apply", 0), "Apply keeps the dialog open");
    assert_eq!(draft(&app).parameters[place(&app, "Note")].value, json!("wet"), "the default a new instance takes");
}

#[test]
fn a_row_a_formula_drives_shows_what_it_comes_to_and_a_good_formula_is_taken_a_bad_one_refused() {
    let mut app = with(CABINET, "Cabinet");
    open(&mut app, Kind::Types);
    assert!(!has_field(&app, "Parameter Value Height"), "a formula drives it");
    assert!(has_text(&app, "500"), "and its row shows what it comes to");
    assert!(has_field(&app, "Parameter Formula Height") && has_field(&app, "Parameter Value Width"));
    type_into(&mut app, "Parameter Formula Depth", "Width * 0.5");
    assert!(press(&mut app, "apply", 0));
    assert_eq!(draft(&app).parameters[place(&app, "Depth")].formula.as_deref(), Some("Width * 0.5"));
    assert!(!has_field(&app, "Parameter Value Depth") && has_text(&app, "500"), "driven now");
    // A name the family hasn't: OK is refused, the dialog stays and says why, the draft is as it was.
    type_into(&mut app, "Parameter Formula Depth", "Nope + 1");
    assert!(press(&mut app, "ok", 0), "refused: Family Types stays open");
    assert!(error(&app).contains("Nope"), "{}", error(&app));
    assert_eq!(draft(&app).parameters[place(&app, "Depth")].formula.as_deref(), Some("Width * 0.5"));
    // Cancel goes back to what Apply kept.
    assert!(!press(&mut app, "cancel", 0));
    assert_eq!(draft(&app).parameters[place(&app, "Depth")].formula.as_deref(), Some("Width * 0.5"));
}

#[test]
fn search_keeps_the_rows_whose_name_holds_what_is_typed_whatever_its_case() {
    let mut app = with(CABINET, "Cabinet");
    open(&mut app, Kind::Types);
    type_into(&mut app, "Search parameters", "wID");
    assert!(has_field(&app, "Parameter Value Width"));
    assert!(!has_field(&app, "Parameter Value Depth") && !has_text(&app, "Show Top"));
    type_into(&mut app, "Search parameters", "zzz");
    assert!(has_text(&app, "Nothing matches the search."));
}

#[test]
fn rows_go_under_their_groups_headings_in_the_palettes_order_and_a_heading_folds_them() {
    let mut app = with(CABINET, "Cabinet");
    open(&mut app, Kind::Types);
    let heads = |app: &App| -> Vec<String> {
        cells(app)
            .into_iter()
            .filter_map(|c| match c {
                Cell::Button { action: "fold", label, .. } => Some(label),
                _ => None,
            })
            .collect()
    };
    assert_eq!(heads(&app), ["- Dimensions", "- Visibility", "- Other"], "Revit's order, as Group::ALL lists them");
    press(&mut app, "fold", 0);
    assert_eq!(heads(&app)[0], "+ Dimensions");
    assert!(!has_field(&app, "Parameter Value Width") && has_text(&app, "Show Top"), "folded: its rows are gone, the others stay");
    press(&mut app, "fold", 0);
    assert!(has_field(&app, "Parameter Value Width"));
}

#[test]
fn new_rename_and_delete_type_and_the_last_type_stays_and_cancel_puts_every_type_back() {
    let mut app = with(CABINET, "Cabinet");
    open(&mut app, Kind::Types);
    app.family_dialog_choose(0, 1);
    // New Type: a name asked, the type shown copied.
    press(&mut app, "new_type", 0);
    assert_eq!(dialog(&app).edit(edit_named(&app, "Name:")).map(|e| e.text.clone()).as_deref(), Some("B 2"), "a name to start from");
    type_into(&mut app, "Name:", "C");
    assert!(press(&mut app, "sub_ok", 0));
    let f = draft(&app);
    assert_eq!(f.types.keys().collect::<Vec<_>>(), ["A", "B", "C"]);
    assert_eq!(f.types["C"]["Width"], json!(600), "a copy of B's values");
    assert_eq!(dialog(&app).choice(0).and_then(|c| c.current), Some(2), "the new type is the one shown");
    assert_eq!(app.families.active_doc().map(|d| d.preview_type()).as_deref(), Some("C"), "and the views preview it");
    // A name taken is refused, in the Name page.
    press(&mut app, "rename_type", 0);
    type_into(&mut app, "Name:", "A");
    press(&mut app, "sub_ok", 0);
    assert!(error(&app).contains("named A already"), "{}", error(&app));
    assert!(has_field(&app, "Name:"), "still asking");
    type_into(&mut app, "Name:", "D");
    press(&mut app, "sub_ok", 0);
    let f = draft(&app);
    assert!(f.types.contains_key("D") && !f.types.contains_key("C"));
    // Delete Type, down to the last, which stays, saying why.
    for _ in 0..2 {
        press(&mut app, "delete_type", 0);
    }
    assert_eq!(draft(&app).types.len(), 1);
    press(&mut app, "delete_type", 0);
    assert_eq!(draft(&app).types.len(), 1, "the last type stays");
    assert!(error(&app).contains("The last type can't be deleted"), "{}", error(&app));
    // Cancel puts every type back.
    assert!(!press(&mut app, "cancel", 0));
    assert_eq!(draft(&app).types.keys().collect::<Vec<_>>(), ["A", "B"]);
}

#[test]
fn cancel_puts_back_what_family_types_began_with() {
    let mut app = with(CABINET, "Cabinet");
    let was = draft(&app);
    open(&mut app, Kind::Types);
    type_into(&mut app, "Parameter Value Width", "1234");
    press(&mut app, "new_type", 0);
    type_into(&mut app, "Name:", "Z");
    press(&mut app, "sub_ok", 0);
    let at = place(&app, "Note");
    press(&mut app, "select", at);
    press(&mut app, "delete_param", 0);
    assert!(!names(&draft(&app)).contains(&"Note"));
    assert!(!press(&mut app, "cancel", 0));
    assert_eq!(draft(&app), was);
    // What Apply kept stays.
    open(&mut app, Kind::Types);
    type_into(&mut app, "Parameter Value Note", "wet");
    press(&mut app, "apply", 0);
    press(&mut app, "new_type", 0);
    type_into(&mut app, "Name:", "Z");
    press(&mut app, "sub_ok", 0);
    assert!(!press(&mut app, "cancel", 0));
    let f = draft(&app);
    assert_eq!(f.parameters[place(&app, "Note")].value, json!("wet"), "applied: kept");
    assert!(!f.types.contains_key("Z"), "not applied: put back");
}

#[test]
fn new_edit_and_delete_parameter_and_a_parameter_in_use_is_not_deleted() {
    let mut app = with(CABINET, "Cabinet");
    open(&mut app, Kind::Types);
    // New Parameter: Parameter Properties, an instance parameter under Constraints.
    press(&mut app, "new_param", 0);
    type_into(&mut app, "Name:", "Shelf");
    press(&mut app, "is_instance", 1);
    app.family_dialog_choose(3, 0);
    assert!(press(&mut app, "sub_ok", 0));
    let f = draft(&app);
    let shelf = f.parameters.iter().find(|p| p.name == "Shelf").expect("the new parameter");
    assert!(shelf.instance);
    assert_eq!(shelf.group(), Under::Group(Group::Constraints));
    assert!(has_text(&app, "Shelf (default)"));
    // A name taken is refused in Parameter Properties.
    press(&mut app, "new_param", 0);
    type_into(&mut app, "Name:", "Depth");
    press(&mut app, "sub_ok", 0);
    assert!(error(&app).contains("parameter named Depth already"), "{}", error(&app));
    press(&mut app, "sub_cancel", 0);
    // Edit Parameter on Width: renamed, and every formula and form saying it follows.
    let at = place(&app, "Width");
    press(&mut app, "select", at);
    press(&mut app, "edit_param", 0);
    type_into(&mut app, "Name:", "Breadth");
    assert!(press(&mut app, "sub_ok", 0));
    let f = draft(&app);
    assert!(names(&f).contains(&"Breadth") && !names(&f).contains(&"Width"));
    assert_eq!(f.parameters.iter().find(|p| p.name == "Height").and_then(|p| p.formula.as_deref()), Some("Breadth / 2"));
    assert_eq!(f.forms[0].corners().expect("corners")[1][0], Expr::Formula("Breadth".into()));
    assert_eq!(f.types["B"]["Breadth"], json!(600));
    // Delete Parameter: Note goes; Breadth, which the form and Height use, is refused, saying why.
    let at = place(&app, "Note");
    press(&mut app, "select", at);
    press(&mut app, "delete_param", 0);
    assert!(!names(&draft(&app)).contains(&"Note"));
    let at = place(&app, "Breadth");
    press(&mut app, "select", at);
    press(&mut app, "delete_param", 0);
    assert!(names(&draft(&app)).contains(&"Breadth"), "in use: kept");
    assert!(error(&app).contains("Breadth can't be deleted"), "{}", error(&app));
}

#[test]
fn a_parameter_goes_under_a_heading_of_the_familys_own_listed_after_revits_groups() {
    let mut app = with(CABINET, "Cabinet");
    open(&mut app, Kind::Types);
    press(&mut app, "new_param", 0);
    type_into(&mut app, "Name:", "Finish Code");
    type_into(&mut app, "Or a heading of its own:", "Finishes");
    assert!(press(&mut app, "sub_ok", 0));
    let code = draft(&app).parameters.into_iter().find(|p| p.name == "Finish Code").expect("the parameter");
    assert_eq!(code.group(), Under::Own("Finishes".into()));
    let heads: Vec<String> = cells(&app)
        .into_iter()
        .filter_map(|c| match c {
            Cell::Button { action: "fold", label, .. } => Some(label),
            _ => None,
        })
        .collect();
    assert_eq!(heads.last().map(String::as_str), Some("- Finishes"), "after the groups of Revit's the family uses");
}

#[test]
fn a_parameter_whose_kind_changes_starts_again_from_the_new_kinds_value() {
    let mut app = with(CABINET, "Cabinet");
    open(&mut app, Kind::Types);
    let at = place(&app, "Note");
    press(&mut app, "select", at);
    press(&mut app, "edit_param", 0);
    // The kinds are listed Length, Number, Integer, ...: Number is the second.
    app.family_dialog_choose(1, 1);
    assert!(press(&mut app, "sub_ok", 0));
    assert!(error(&app).is_empty(), "{}", error(&app));
    let f = draft(&app);
    let note = &f.parameters[place(&app, "Note")];
    assert_eq!((note.kind, note.value.clone()), (bimcraft_core::family::Kind::Number, json!(0.0)));
}

#[test]
fn move_up_and_sort_order_a_groups_rows_and_the_family_keeps_the_order() {
    let mut app = with(CABINET, "Cabinet");
    open(&mut app, Kind::Types);
    let at = place(&app, "Depth");
    press(&mut app, "select", at);
    press(&mut app, "up", 0);
    assert_eq!(names(&draft(&app)), ["Width", "Depth", "Height", "Show Top", "Note"]);
    press(&mut app, "down", 0);
    assert_eq!(names(&draft(&app)), ["Width", "Height", "Depth", "Show Top", "Note"]);
    press(&mut app, "sort", 1);
    assert_eq!(names(&draft(&app)), ["Depth", "Height", "Width", "Show Top", "Note"], "each group sorted in its places");
    press(&mut app, "sort", 0);
    assert_eq!(names(&draft(&app)), ["Width", "Height", "Depth", "Show Top", "Note"]);
}

#[test]
fn a_lock_is_greyed_for_a_parameter_that_labels_no_dimension_and_locks_the_ones_that_do() {
    let mut app = with(CABINET, "Cabinet");
    open(&mut app, Kind::Types);
    let locks = checks(&app, "lock");
    assert_eq!(locks.len(), 5);
    assert!(locks.iter().all(|(_, _, enabled)| !enabled), "nothing here labels a dimension");
    press(&mut app, "cancel", 0);
    let mut app = with(&labelled(), "Frame");
    open(&mut app, Kind::Types);
    let k = place(&app, "Width");
    assert_eq!(checks(&app, "lock"), [(k, false, true)]);
    press(&mut app, "lock", k);
    assert_eq!(checks(&app, "lock"), [(k, true, true)], "ticked, not yet applied");
    assert!(!draft(&app).dimensions[0].is_locked(0));
    assert!(!press(&mut app, "ok", 0));
    let lock = draft(&app).dimensions[0].locked.first().copied().expect("locked");
    assert_eq!((lock.segment, lock.length), (0, 1400.0), "kept at what the type shown comes to");
    // Unlocked again.
    open(&mut app, Kind::Types);
    assert_eq!(checks(&app, "lock"), [(k, true, true)]);
    press(&mut app, "lock", k);
    assert!(!press(&mut app, "ok", 0));
    assert!(!draft(&app).dimensions[0].is_locked(0));
}

#[test]
fn a_value_the_types_dimensions_cant_hold_is_refused_in_the_dialog_and_the_draft_stays() {
    let mut app = with(&labelled(), "Frame");
    let was = draft(&app);
    open(&mut app, Kind::Types);
    type_into(&mut app, "Parameter Value Width", "0");
    assert!(press(&mut app, "ok", 0), "refused: the dialog stays");
    assert!(!error(&app).is_empty());
    assert_eq!(draft(&app), was);
    type_into(&mut app, "Parameter Value Width", "abc");
    assert!(press(&mut app, "ok", 0));
    assert!(error(&app).contains("isn't a number"), "{}", error(&app));
    assert_eq!(draft(&app), was);
}

#[test]
fn every_option_round_trips_through_family_category_and_parameters_as_one_step() {
    let mut app = with(BOX, "Box");
    open(&mut app, Kind::Category);
    assert_eq!(checks(&app, "always_vertical"), [(0, true, true)], "Revit's default");
    assert_eq!(checks(&app, "work_plane_based"), [(0, false, true)]);
    for action in ["work_plane_based", "always_vertical", "cut_with_voids", "shared"] {
        press(&mut app, action, 0);
    }
    type_into(&mut app, "OmniClass Number", "23.40.20");
    type_into(&mut app, "OmniClass Title", "Tables");
    type_into(&mut app, "Default Elevation", "450");
    assert!(!draft(&app).shared, "nothing reaches the draft before OK");
    assert!(!press(&mut app, "ok", 0) && !app.family_dialog_open(), "{}", app.message.clone().unwrap_or_default());
    let f = draft(&app);
    assert!(f.work_plane_based && !f.always_vertical && f.cut_with_voids_when_loaded && f.shared);
    let o = f.omniclass.clone().expect("an OmniClass");
    assert_eq!((o.number.as_str(), o.title.as_str()), ("23.40.20", "Tables"));
    assert_eq!(f.default_elevation, 450.0);
    // Reopened, it shows them.
    open(&mut app, Kind::Category);
    assert_eq!(checks(&app, "work_plane_based"), [(0, true, true)]);
    assert_eq!(checks(&app, "always_vertical"), [(0, false, true)]);
    assert_eq!(dialog(&app).edit(edit_named(&app, "OmniClass Number")).map(|e| e.text.clone()).as_deref(), Some("23.40.20"));
    assert_eq!(dialog(&app).edit(edit_named(&app, "Default Elevation")).map(|e| e.text.clone()).as_deref(), Some("450"));
    assert!(!press(&mut app, "cancel", 0));
    // The visit was one step: Undo takes every option back.
    assert!(app.family_undo());
    let f = draft(&app);
    assert!(!f.work_plane_based && f.always_vertical && !f.shared && f.omniclass.is_none() && f.default_elevation == 0.0);
    assert!(!app.family_undo(), "and that was the only step");
}

#[test]
fn an_omniclass_number_the_command_refuses_is_said_in_the_dialog_which_stays_open() {
    let mut app = with(BOX, "Box");
    open(&mut app, Kind::Category);
    type_into(&mut app, "OmniClass Number", "abc");
    assert!(press(&mut app, "ok", 0), "refused: the dialog stays open");
    assert!(error(&app).contains("OmniClass"), "with the core's reason: {}", error(&app));
    assert!(draft(&app).omniclass.is_none());
    type_into(&mut app, "OmniClass Number", "23.30.20.17");
    assert!(!press(&mut app, "ok", 0));
    assert_eq!(draft(&app).omniclass.map(|o| o.number).as_deref(), Some("23.30.20.17"));
}

#[test]
fn room_calculation_point_turns_on_at_its_start_takes_coordinates_and_turns_off() {
    let mut app = with(BOX, "Box");
    open(&mut app, Kind::Category);
    assert!(!has_field(&app, "Room Calculation Point X"), "no coordinates while it is off");
    press(&mut app, "room", 0);
    for (axis, start) in [("X", "0"), ("Y", "0"), ("Z", "300")] {
        let name = format!("Room Calculation Point {axis}");
        assert_eq!(dialog(&app).edit(edit_named(&app, &name)).map(|e| e.text.clone()).as_deref(), Some(start), "{axis}");
    }
    type_into(&mut app, "Room Calculation Point X", "500");
    type_into(&mut app, "Room Calculation Point Y", "-250");
    assert!(!press(&mut app, "ok", 0), "{}", error(&app));
    assert_eq!(draft(&app).room_calculation_point, Some([Expr::Number(500.0), Expr::Number(-250.0), Expr::Number(300.0)]));
    open(&mut app, Kind::Category);
    assert_eq!(dialog(&app).edit(edit_named(&app, "Room Calculation Point X")).map(|e| e.text.clone()).as_deref(), Some("500"));
    press(&mut app, "room", 0);
    assert!(!has_field(&app, "Room Calculation Point X"));
    assert!(!press(&mut app, "ok", 0));
    assert_eq!(draft(&app).room_calculation_point, None);
}

#[test]
fn enable_cutting_in_views_is_by_category_unless_said() {
    let mut app = with(BOX, "Box");
    open(&mut app, Kind::Category);
    assert_eq!(checks(&app, "by_category"), [(0, true, true)]);
    assert_eq!(checks(&app, "cut_in_views"), [(0, false, false)], "the category's rule shown (furniture: sections don't cut it), greyed");
    press(&mut app, "by_category", 0);
    assert_eq!(checks(&app, "cut_in_views"), [(0, false, true)], "the family's own now, as the rule was");
    press(&mut app, "cut_in_views", 0);
    assert!(!press(&mut app, "ok", 0));
    assert_eq!(draft(&app).cut_in_views, Some(true));
    open(&mut app, Kind::Category);
    assert_eq!(checks(&app, "by_category"), [(0, false, true)]);
    press(&mut app, "by_category", 0);
    assert!(!press(&mut app, "ok", 0));
    assert_eq!(draft(&app).cut_in_views, None, "back to the category's rule");
}

#[test]
fn the_category_list_filters_a_door_shows_operation_and_refuses_work_plane_based_and_ok_changes_the_category() {
    let mut app = with(BOX, "Box");
    open(&mut app, Kind::Category);
    let options = |app: &App| dialog(app).choice(0).map(|c| c.options).unwrap_or_default();
    let all = options(&app).len();
    assert!(all > 5 && options(&app).iter().any(|o| o == "Furniture"));
    assert!(!cells(&app).iter().any(|c| matches!(c, Cell::Pick { pick: 1, .. })), "Operation is only a door's or a window's");
    type_into(&mut app, "Filter", "DOOR");
    assert_eq!(options(&app), ["Door"], "filtered, whatever the case");
    app.family_dialog_choose(0, 0);
    assert!(cells(&app).iter().any(|c| matches!(c, Cell::Pick { pick: 1, .. })), "a door has an Operation");
    assert_eq!(checks(&app, "work_plane_based"), [(0, false, false)], "a door stands in its wall");
    let ops = dialog(&app).choice(1).map(|c| c.options).unwrap_or_default();
    assert_eq!(ops.first().map(String::as_str), Some("(none)"));
    assert!(ops.len() > 2);
    assert!(!press(&mut app, "cancel", 0));
    assert_eq!(draft(&app).category, Category::Furniture, "Cancel changes nothing");
    // Casework: a category the family may take.
    open(&mut app, Kind::Category);
    type_into(&mut app, "Filter", "case");
    app.family_dialog_choose(0, 0);
    assert!(!press(&mut app, "ok", 0), "{}", error(&app));
    assert_eq!(draft(&app).category, Category::Casework);
}

#[test]
fn the_family_can_be_renamed_in_its_category_dialog_and_the_project_is_untouched() {
    let mut app = with(BOX, "Box");
    let project = app.session.model.families.get("Box").cloned();
    open(&mut app, Kind::Category);
    type_into(&mut app, "Family name", "Crate");
    assert!(!press(&mut app, "ok", 0), "{}", error(&app));
    assert_eq!(app.families.active_doc().map(|d| d.name()).as_deref(), Some("Crate"));
    assert_eq!(app.session.model.families.get("Box").cloned(), project, "the project's family is the project's until it is loaded");
    assert!(!app.session.model.families.contains_key("Crate"));
}

const SHELF: &str = r#"{"name": "Shelf", "category": "furniture", "parameters": [{"name": "Depth", "value": 300}, {"name": "Spare", "value": 7}], "types": {"T": {}}, "forms": [{"profile": [[0, 0], [600, 0], [600, "Depth"], [0, "Depth"]], "to": 20}]}"#;

/// The document's selection made `parts`.
fn select(app: &mut App, parts: &[Picked]) {
    app.families.active_doc_mut().expect("a document").selection.apply(parts, How::Replace);
}

fn selected(app: &App) -> Vec<Picked> {
    app.families.active_doc().map(|d| d.selection.items().to_vec()).unwrap_or_default()
}

fn foot_on(app: &App, action: &str) -> bool {
    dialog(app).foot().iter().find(|f| f.action == action).is_some_and(|f| f.on)
}

#[test]
fn a_dialog_that_needs_a_selection_says_why_it_cannot_open_without_one() {
    let mut app = with(CABINET, "Cabinet");
    for kind in [Kind::Visibility, Kind::Filter, Kind::Ids] {
        assert!(!app.open_family_dialog(kind) && !app.family_dialog_open(), "{kind:?}");
        assert!(app.message.as_deref().is_some_and(|m| m.starts_with("Select")), "{kind:?}: {:?}", app.message);
        app.message = None;
    }
    // Two forms are not one form: Visibility Settings is of one.
    select(&mut app, &[Picked::Form(0), Picked::Plane(CENTER_FRONT_BACK)]);
    assert!(!app.open_family_dialog(Kind::Visibility));
    // Select by ID, Work Plane and Purge Unused need none.
    for kind in [Kind::ById, Kind::WorkPlane, Kind::Purge] {
        assert!(app.open_family_dialog(kind), "{kind:?}: {:?}", app.message);
        assert!(!press(&mut app, "cancel", 0));
    }
}

#[test]
fn visibility_settings_of_a_form_are_ticked_as_it_has_them_and_ok_is_one_undo_step() {
    let mut app = with(CABINET, "Cabinet");
    select(&mut app, &[Picked::Form(0)]);
    open(&mut app, Kind::Visibility);
    for action in ["plan", "front_back", "left_right", "only_when_cut", "coarse", "medium", "fine"] {
        let ticks = checks(&app, action);
        assert_eq!(ticks.len(), 1, "{action}");
        assert_eq!((ticks[0].1, ticks[0].2), (action != "only_when_cut", true), "{action}: Revit's default, and none greyed");
    }
    press(&mut app, "plan", 0);
    press(&mut app, "only_when_cut", 0);
    assert!(draft(&app).forms[0].visibility.is_none(), "nothing reaches the draft before OK");
    assert!(!press(&mut app, "ok", 0) && !app.family_dialog_open());
    let want = Visibility { plan: false, only_when_cut: true, ..Visibility::default() };
    assert_eq!(draft(&app).forms[0].visibility, Some(want));
    // Opened again it shows them; Default ticks them as a new element is.
    open(&mut app, Kind::Visibility);
    assert!(!checks(&app, "plan")[0].1);
    press(&mut app, "default", 0);
    assert!(checks(&app, "plan")[0].1);
    assert!(!press(&mut app, "ok", 0));
    assert_eq!(draft(&app).forms[0].visibility.unwrap_or_default(), Visibility::default());
    // Cancel leaves them; ticking what it has makes no step.
    open(&mut app, Kind::Visibility);
    press(&mut app, "fine", 0);
    assert!(!press(&mut app, "cancel", 0));
    assert_eq!(draft(&app).forms[0].visibility.unwrap_or_default(), Visibility::default());
    assert!(app.family_undo() && app.family_undo(), "the two visits were two steps");
    assert!(draft(&app).forms[0].visibility.is_none());
}

#[test]
fn a_symbol_takes_only_its_detail_levels() {
    let mut app = with(CABINET, "Cabinet");
    let added = app.families.active_doc_mut().expect("a document").edit(json!({"symbols": [{"line": [[0, 0], [100, 0]]}]}));
    assert!(added.is_ok(), "{added:?}");
    select(&mut app, &[Picked::Symbol(0)]);
    open(&mut app, Kind::Visibility);
    assert_eq!(checks(&app, "plan"), [(0, true, false)], "a symbol is drawn only in plan");
    assert_eq!(checks(&app, "coarse"), [(0, false, true)], "a symbol with none is drawn at Medium and Fine");
    press(&mut app, "coarse", 0);
    assert!(!press(&mut app, "ok", 0), "{}", error(&app));
    assert!(draft(&app).symbols[0].visibility.is_some_and(|v| v.coarse));
}

#[test]
fn work_plane_names_the_current_plane_and_ok_sets_the_documents_or_moves_the_form() {
    let mut app = with(CABINET, "Cabinet");
    open(&mut app, Kind::WorkPlane);
    assert_eq!(dialog(&app).title(), "Work Plane");
    assert!(has_text(&app, "Level : Ref. Level"), "the current work plane, by name");
    let options = dialog(&app).choice(0).map(|c| c.options).unwrap_or_default();
    assert_eq!(options.first().map(String::as_str), Some("Level : Ref. Level"));
    let pick = |app: &mut App, name: &str| {
        let i =
            dialog(app).choice(0).and_then(|c| c.options.iter().position(|o| o == name)).unwrap_or_else(|| panic!("a plane named {name}"));
        app.family_dialog_choose(0, i);
    };
    pick(&mut app, "Reference Plane : Center (Left/Right)");
    assert!(!press(&mut app, "ok", 0), "{}", error(&app));
    assert_eq!(app.families.active_doc().map(|d| d.dialogs.work_plane), Some(PlaneRef::Plane(CENTER_LEFT_RIGHT)));
    open(&mut app, Kind::WorkPlane);
    assert!(has_text(&app, "Reference Plane : Center (Left/Right)"), "kept");
    assert!(!press(&mut app, "cancel", 0));
    // A form selected: Edit Work Plane puts it on another plane, as one step of the draft's history.
    select(&mut app, &[Picked::Form(0)]);
    open(&mut app, Kind::WorkPlane);
    assert_eq!(dialog(&app).title(), "Edit Work Plane");
    pick(&mut app, "Reference Plane : Center (Front/Back)");
    assert!(!press(&mut app, "ok", 0), "{}", error(&app));
    assert_eq!(draft(&app).forms[0].host, PlaneRef::Plane(CENTER_FRONT_BACK));
    assert!(app.family_undo());
    assert_eq!(draft(&app).forms[0].host, PlaneRef::default(), "back on Ref. Level");
}

#[test]
fn purge_unused_offers_what_nothing_uses_unticked_and_takes_it_out_as_one_step() {
    let mut app = with(SHELF, "Shelf");
    open(&mut app, Kind::Purge);
    // Spare is offered; Depth, which the form reads, is not.
    let offered: Vec<(String, bool)> = cells(&app)
        .into_iter()
        .filter_map(|c| match c {
            Cell::Check { action: "parameter", label, on, .. } => Some((label, on)),
            _ => None,
        })
        .collect();
    assert_eq!(offered, [("Spare".to_string(), false)], "offered unticked");
    press(&mut app, "parameter", 0);
    assert!(!press(&mut app, "ok", 0), "{}", error(&app));
    assert!(!names(&draft(&app)).contains(&"Spare") && names(&draft(&app)).contains(&"Depth"));
    assert!(app.session.model.families["Shelf"].parameters.iter().any(|p| p.name == "Spare"), "the project's family, not yet");
    assert!(app.family_undo());
    assert!(names(&draft(&app)).contains(&"Spare"), "back with the family's Undo");
    // Nothing ticked, nothing taken out.
    open(&mut app, Kind::Purge);
    assert!(!press(&mut app, "ok", 0));
    assert!(names(&draft(&app)).contains(&"Spare"));
}

#[test]
fn purge_unused_in_a_family_with_nothing_unused_says_so() {
    let mut app = with(&SHELF.replace(r#", {"name": "Spare", "value": 7}"#, ""), "Shelf");
    open(&mut app, Kind::Purge);
    assert!(has_text(&app, "Nothing in the family is unused."));
}

#[test]
fn filter_keeps_the_kinds_ticked_and_check_none_and_all_say_every_one() {
    let mut app = with(CABINET, "Cabinet");
    select(&mut app, &[Picked::Form(0), Picked::Plane(CENTER_FRONT_BACK)]);
    open(&mut app, Kind::Filter);
    let rows = |app: &App| -> Vec<(String, bool)> {
        cells(app)
            .into_iter()
            .filter_map(|c| match c {
                Cell::Check { action: "keep", label, on, .. } => Some((label, on)),
                _ => None,
            })
            .collect()
    };
    let now = rows(&app);
    assert_eq!(now.len(), 2, "the forms, then the datums: {now:?}");
    assert!(now.iter().all(|(label, on)| *on && label.ends_with("(1)")), "{now:?}");
    press(&mut app, "none", 0);
    assert!(rows(&app).iter().all(|(_, on)| !*on));
    press(&mut app, "all", 0);
    press(&mut app, "keep", 1);
    assert!(!press(&mut app, "ok", 0));
    assert_eq!(selected(&app), [Picked::Form(0)], "the planes were unticked");
    // Cancel keeps what was selected.
    select(&mut app, &[Picked::Form(0), Picked::Plane(CENTER_FRONT_BACK)]);
    open(&mut app, Kind::Filter);
    press(&mut app, "none", 0);
    assert!(!press(&mut app, "cancel", 0));
    assert_eq!(selected(&app).len(), 2);
}

#[test]
fn select_by_id_selects_or_adds_what_the_list_names_and_says_what_names_nothing() {
    let mut app = with(CABINET, "Cabinet");
    let guid = draft(&app).forms[0].guid.to_string();
    open(&mut app, Kind::ById);
    assert!(!foot_on(&app, "ok"), "nothing typed names nothing");
    app.family_dialog_edit(0).replace_text("zzz".to_string());
    assert!(!foot_on(&app, "ok"));
    app.family_dialog_edit(0).replace_text(format!("{guid}, 999999999"));
    assert!(has_text(&app, "Finds 1; nothing has these: 999999999"), "said as it is typed");
    assert!(foot_on(&app, "ok"));
    assert!(!press(&mut app, "ok", 0));
    assert_eq!(selected(&app), [Picked::Form(0)]);
    assert!(app.message.as_deref().is_some_and(|m| m.contains("Selected 1") && m.contains("999999999")), "{:?}", app.message);
    // Added to the selection, not replacing it.
    select(&mut app, &[Picked::Plane(CENTER_FRONT_BACK)]);
    open(&mut app, Kind::ById);
    app.family_dialog_edit(0).replace_text(guid);
    press(&mut app, "add", 0);
    assert!(!press(&mut app, "ok", 0));
    assert_eq!(selected(&app), [Picked::Plane(CENTER_FRONT_BACK), Picked::Form(0)]);
}

#[test]
fn ids_of_selection_names_each_part_and_copies_ids_and_guids() {
    let mut app = with(CABINET, "Cabinet");
    select(&mut app, &[Picked::Form(0), Picked::Plane(CENTER_FRONT_BACK)]);
    open(&mut app, Kind::Ids);
    assert!(dialog(&app).notes().iter().any(|n| n == "2 selected."), "{:?}", dialog(&app).notes());
    assert!(has_text(&app, &CENTER_FRONT_BACK.to_string()), "a part's GUID");
    let named =
        cells(&app).iter().any(|c| matches!(c, Cell::Text { text, .. } if text.contains("Front/Back") || text == "Reference Plane"));
    assert!(named, "a plane by its name");
    press(&mut app, "copy_guids", 0);
    let copied = app.clip_out.clone().unwrap_or_default();
    assert!(copied.contains(&CENTER_FRONT_BACK.to_string()) && copied.contains(&draft(&app).forms[0].guid.to_string()), "{copied}");
    assert!(dialog(&app).notes().iter().any(|n| n == "Copied 2 GUIDs."), "{:?}", dialog(&app).notes());
    press(&mut app, "copy_all", 0);
    assert!(app.clip_out.clone().unwrap_or_default().starts_with("Name\tID\tGUID\n"));
    assert!(!press(&mut app, "close", 0));
}

#[test]
fn a_part_travels_to_the_document_and_back_as_a_pseudo_command() {
    use super::{decode, encode};
    let parts = [
        Picked::Form(3),
        Picked::Symbol(1),
        Picked::Connector(0),
        Picked::Nested(2),
        Picked::Plane(CENTER_FRONT_BACK),
        Picked::Line(CENTER_LEFT_RIGHT),
        Picked::Dimension(CENTER_FRONT_BACK),
    ];
    for p in parts {
        assert_eq!(decode(&encode(p)), Some(p), "{p:?}");
    }
    for junk in [json!(5), json!({}), json!({"form": -1}), json!({"form": "x"}), json!({"plane": "nope"}), json!({"unknown": 1})] {
        assert_eq!(decode(&junk), None, "{junk}");
    }
}
