//! T8: the family document's Family Types as Revit's: the Type name drop-down with New Type, Rename Type and Delete Type, a
//! search, one table (Parameter, Value, Formula, Lock) under the groups' headings, and New, Edit and Delete Parameter under it.
//! Everything goes to the draft; Cancel puts back what the dialog began from.
use super::*;
use crate::dock::{Palette, Side};
use bimcraft_core::family::{Expr, Family, Group};
use egui_kittest::kittest::NodeT;

const CABINET: &str = r#"family {"name": "Cabinet", "category": "generic", "parameters": [{"name": "Width", "value": 1000}, {"name": "Height", "formula": "Width / 2"}, {"name": "Depth", "value": 600}, {"name": "Show Top", "kind": "yesno", "group": "visibility", "value": true}, {"name": "Note", "kind": "text", "instance": true, "value": "dry"}], "types": {"A": {}, "B": {"Width": 600}}, "forms": [{"profile": [[0, 0], ["Width", 0], ["Width", "Depth"], [0, "Depth"]], "to": "Height"}]}"#;

/// Cabinet opened as a document, Family Types open on it.
fn opened() -> Harness<'static, BimApp> {
    let mut h = app(CABINET);
    h.set_size(vec2(1800.0, 1000.0));
    h.state_mut().edit_family("Cabinet");
    h.run();
    press(&mut h, "Family Types");
    h
}

/// The draft as it stands, built.
fn draft(h: &Harness<BimApp>) -> Family {
    h.state().active_family().unwrap().draft_family().unwrap()
}

fn open(h: &Harness<BimApp>) -> bool {
    h.state().active_family().is_some_and(|e| e.dialog.is_some())
}

fn disabled(h: &Harness<BimApp>, label: &str) -> bool {
    h.get_by_label(label).accesskit_node().is_disabled()
}

fn value(h: &Harness<BimApp>, label: &str) -> Option<String> {
    h.get_by_label(label).accesskit_node().value().map(|v| v.to_string())
}

fn names(f: &Family) -> Vec<&str> {
    f.parameters.iter().map(|p| p.name.as_str()).collect()
}

/// The Name or Parameter Properties dialog's OK, over Family Types' own.
fn ok_over(h: &mut Harness<BimApp>) {
    press_near(h, "OK", "Name:");
}

/// The type `name` picked in Type name.
fn pick_type(h: &mut Harness<BimApp>, name: &str) {
    press(h, "Type Name");
    press_near(h, name, "Type Name");
}

#[test]
fn new_rename_and_delete_type_and_the_last_type_stays() {
    let mut h = opened();
    pick_type(&mut h, "B");
    // New Type: a name asked, the type shown copied.
    press(&mut h, "New Type");
    type_into(&mut h, "Name:", "C");
    ok_over(&mut h);
    assert_eq!(value(&h, "Type Name").as_deref(), Some("C"), "the new type is the one shown");
    assert_eq!(draft(&h).types["C"]["Width"], json!(600.0), "a copy of B's values");
    assert_eq!(value(&h, "Parameter Value Width").as_deref(), Some("600 mm"));
    // A name taken is refused, in the Name dialog.
    press(&mut h, "Rename Type");
    type_into(&mut h, "Name:", "A");
    ok_over(&mut h);
    assert!(h.query_by_label_contains("named A already").is_some());
    type_into(&mut h, "Name:", "D");
    ok_over(&mut h);
    assert!(draft(&h).types.contains_key("D") && !draft(&h).types.contains_key("C"));
    // Delete Type, down to the last, which stays, saying why.
    for _ in 0..2 {
        press(&mut h, "Delete Type");
    }
    assert_eq!(draft(&h).types.len(), 1);
    press(&mut h, "Delete Type");
    assert_eq!(draft(&h).types.len(), 1, "the last type stays");
    assert!(h.query_by_label_contains("The last type can't be deleted").is_some());
    // Cancel puts every type back.
    press(&mut h, "Cancel");
    assert!(!open(&h));
    assert_eq!(draft(&h).types.keys().collect::<Vec<_>>(), ["A", "B"]);
}

#[test]
fn search_keeps_the_rows_whose_name_holds_what_is_typed_whatever_its_case() {
    let mut h = opened();
    type_into(&mut h, "Search parameters", "wID");
    assert!(h.query_by_label("Parameter Value Width").is_some());
    assert!(h.query_by_label("Parameter Value Depth").is_none());
    assert!(h.query_by_label("Parameter Value Show Top").is_none());
    type_into(&mut h, "Search parameters", "zzz");
    assert!(h.query_by_label("Nothing matches the search.").is_some());
}

#[test]
fn rows_go_under_their_groups_headings_in_the_palettes_order_and_a_heading_folds_them() {
    let mut h = opened();
    // The dialog's heading: Properties' Other group, under it on the left, is the family's options (T5b).
    let y = |h: &Harness<BimApp>, label: &str| {
        h.get_all_by_label(label).map(|n| n.rect()).max_by(|a, b| a.center().x.total_cmp(&b.center().x)).unwrap().top()
    };
    // Dimensions before Visibility before Other, as `Group::ALL` (the Properties palette's order).
    assert!(y(&h, "Dimensions") < y(&h, "Visibility") && y(&h, "Visibility") < y(&h, "Other"));
    assert!(y(&h, "Dimensions") < y(&h, "Parameter Value Width") && y(&h, "Parameter Value Width") < y(&h, "Visibility"));
    assert!(y(&h, "Visibility") < y(&h, "Parameter Value Show Top"));
    // Folded, Dimensions shows none of its rows; unfolded, they are back.
    press(&mut h, "Dimensions");
    assert!(h.query_by_label("Parameter Value Width").is_none());
    assert!(h.query_by_label("Parameter Value Show Top").is_some(), "the other groups stay open");
    press(&mut h, "Dimensions");
    assert!(h.query_by_label("Parameter Value Width").is_some());
}

#[test]
fn an_instance_parameter_is_marked_default_and_its_value_is_the_familys() {
    let mut h = opened();
    assert!(h.query_by_label("Note (default)").is_some(), "an instance parameter, as Revit marks it");
    assert!(h.query_by_label("Width (default)").is_none() && h.query_by_label("Width").is_some());
    type_into(&mut h, "Parameter Value Note", "wet");
    press(&mut h, "Apply");
    let f = draft(&h);
    assert_eq!(f.parameters[4].value, json!("wet"), "the default a new instance takes");
    // A type parameter's value is the type shown's own.
    pick_type(&mut h, "B");
    type_into(&mut h, "Parameter Value Depth", "450");
    press(&mut h, "OK");
    let f = draft(&h);
    assert_eq!(f.types["B"]["Depth"], json!(450.0));
    assert!(!f.types["A"].contains_key("Depth"));
}

#[test]
fn a_row_a_formula_drives_is_greyed_and_shows_what_it_comes_to() {
    let h = opened();
    assert!(disabled(&h, "Parameter Value Height"));
    assert_eq!(value(&h, "Parameter Value Height").as_deref(), Some("500 mm"));
    assert!(!disabled(&h, "Parameter Value Width"));
    assert_eq!(value(&h, "Parameter Formula Height").as_deref(), Some("Width / 2"));
}

#[test]
fn a_good_formula_is_taken_and_a_bad_one_refused_with_t9s_words_in_the_dialog() {
    let mut h = opened();
    type_into(&mut h, "Parameter Formula Depth", "Width * 0.5");
    press(&mut h, "Apply");
    assert!(open(&h));
    assert_eq!(draft(&h).parameters[2].formula.as_deref(), Some("Width * 0.5"));
    assert!(disabled(&h, "Parameter Value Depth"), "driven now");
    assert_eq!(value(&h, "Parameter Value Depth").as_deref(), Some("500 mm"));
    // A name the family hasn't: OK is refused, the dialog stays and says why.
    type_into(&mut h, "Parameter Formula Depth", "Nope + 1");
    press(&mut h, "OK");
    assert!(open(&h), "refused: Family Types stays open");
    assert!(h.query_by_label_contains("the following is not a valid parameter: Nope").is_some());
    // Cancel goes back to what Apply kept.
    press(&mut h, "Cancel");
    assert_eq!(draft(&h).parameters[2].formula.as_deref(), Some("Width * 0.5"));
}

#[test]
fn a_lock_is_greyed_for_a_parameter_that_labels_no_dimension() {
    let h = opened();
    assert!(h.query_by_label("Lock").is_some(), "the column's heading");
    for name in ["Width", "Height", "Depth", "Show Top", "Note"] {
        assert!(disabled(&h, &format!("Lock {name}")), "{name}");
    }
}

#[test]
fn new_edit_and_delete_parameter_and_a_parameter_in_use_is_not_deleted() {
    let mut h = opened();
    // New Parameter: Parameter Properties, an instance parameter under Constraints.
    press(&mut h, "New Parameter");
    type_into(&mut h, "Name:", "Shelf");
    pick(&mut h, Role::RadioButton, "Instance");
    press(&mut h, "Group parameter under:");
    press_near(&mut h, "Constraints", "Group parameter under:");
    ok_over(&mut h);
    let f = draft(&h);
    let shelf = f.parameters.iter().find(|p| p.name == "Shelf").unwrap();
    assert!(shelf.instance);
    assert_eq!(shelf.group(), bimcraft_core::family::Under::Group(Group::Constraints));
    assert!(h.query_by_label("Shelf (default)").is_some());
    assert!(h.get_by_label("Constraints").rect().top() < h.get_by_label("Dimensions").rect().top());
    // A name taken is refused in Parameter Properties.
    press(&mut h, "New Parameter");
    type_into(&mut h, "Name:", "Depth");
    ok_over(&mut h);
    assert!(h.query_by_label_contains("parameter named Depth already").is_some());
    press_near(&mut h, "Cancel", "Name:");
    // Edit Parameter on Width: renamed, and every formula and form saying it follows.
    press(&mut h, "Width");
    press(&mut h, "Edit Parameter");
    type_into(&mut h, "Name:", "Breadth");
    ok_over(&mut h);
    let f = draft(&h);
    assert!(names(&f).contains(&"Breadth") && !names(&f).contains(&"Width"));
    assert_eq!(f.parameters.iter().find(|p| p.name == "Height").unwrap().formula.as_deref(), Some("Breadth / 2"));
    assert_eq!(f.forms[0].corners().unwrap()[1][0], Expr::Formula("Breadth".into()));
    assert_eq!(f.types["B"]["Breadth"], json!(600.0));
    // Delete Parameter: Note goes; Breadth, which the form and Height use, is refused, saying why.
    press(&mut h, "Note (default)");
    press(&mut h, "Delete Parameter");
    assert!(!names(&draft(&h)).contains(&"Note"));
    press(&mut h, "Breadth");
    press(&mut h, "Delete Parameter");
    assert!(names(&draft(&h)).contains(&"Breadth"), "in use: kept");
    assert!(h.query_by_label_contains("Breadth can't be deleted").is_some());
    // Cancel: the dialog's start.
    press(&mut h, "Cancel");
    assert_eq!(names(&draft(&h)), ["Width", "Height", "Depth", "Show Top", "Note"]);
}

#[test]
fn a_parameter_renamed_in_edit_parameter_loads_into_the_project_renamed() {
    let mut h = opened();
    press(&mut h, "Width");
    press(&mut h, "Edit Parameter");
    type_into(&mut h, "Name:", "Breadth");
    ok_over(&mut h);
    press(&mut h, "OK");
    press(&mut h, "Load into Project");
    if h.query_by_label("Family Already Exists").is_some() {
        press(&mut h, "Overwrite the existing version and its parameter values");
    }
    let f = &h.state().session.model.families["Cabinet"];
    assert_eq!(names(f), ["Breadth", "Height", "Depth", "Show Top", "Note"]);
    assert_eq!(f.types["B"].get("Breadth"), Some(&json!(600.0)));
    assert!(!f.types["B"].contains_key("Width"));
}

#[test]
fn a_currency_parameter_added_with_no_value_loads_into_the_project() {
    let mut h = opened();
    press(&mut h, "New Parameter");
    type_into(&mut h, "Name:", "Price");
    pick(&mut h, Role::ComboBox, "Type of Parameter:");
    // The kinds list is longer than its popup: scrolled to, as a user would.
    h.get_by_label("Currency").scroll_to_me();
    h.run();
    press(&mut h, "Currency");
    assert_eq!(h.get_by_role_and_label(Role::ComboBox, "Type of Parameter:").value().as_deref(), Some("Currency"));
    ok_over(&mut h);
    let price = draft(&h).parameters.iter().find(|p| p.name == "Price").cloned().unwrap();
    assert_eq!(price.kind, bimcraft_core::family::Kind::Currency);
    assert_eq!(price.value, Value::Null, "a price left blank holds none");
    press(&mut h, "OK");
    press(&mut h, "Load into Project");
    if h.query_by_label("Family Already Exists").is_some() {
        press(&mut h, "Overwrite the existing version and its parameter values");
    }
    let m = &h.state().session.model;
    let f = &m.families["Cabinet"];
    assert!(
        f.parameters.iter().any(|p| p.name == "Price" && p.kind == bimcraft_core::family::Kind::Currency),
        "{:?}",
        h.state().status.text
    );
    let values = f.values("A", &Default::default()).unwrap();
    assert_eq!(serde_json::to_value(&values["Price"]).unwrap(), "0.0000");
}

#[test]
fn move_up_and_sort_order_a_groups_rows_and_the_family_keeps_the_order() {
    let mut h = opened();
    press(&mut h, "Depth");
    press_near(&mut h, "Move Up", "Delete Parameter");
    assert_eq!(names(&draft(&h)), ["Width", "Depth", "Height", "Show Top", "Note"]);
    press_near(&mut h, "Move Down", "Delete Parameter");
    assert_eq!(names(&draft(&h)), ["Width", "Height", "Depth", "Show Top", "Note"]);
    press(&mut h, "Ascending");
    assert_eq!(names(&draft(&h)), ["Depth", "Height", "Width", "Show Top", "Note"], "each group sorted in its places");
    // The dialog's heading: Properties' Other group, under it on the left, is the family's options (T5b).
    let y = |h: &Harness<BimApp>, label: &str| {
        h.get_all_by_label(label).map(|n| n.rect()).max_by(|a, b| a.center().x.total_cmp(&b.center().x)).unwrap().top()
    };
    assert!(y(&h, "Parameter Value Depth") < y(&h, "Parameter Value Width"), "shown in that order");
    press(&mut h, "Descending");
    assert_eq!(names(&draft(&h)), ["Width", "Height", "Depth", "Show Top", "Note"]);
    // Loaded into the project, the family keeps it.
    press(&mut h, "Ascending");
    press(&mut h, "OK");
    press(&mut h, "Load into Project");
    if h.query_by_label("Family Already Exists").is_some() {
        press(&mut h, "Overwrite the existing version");
    }
    let f = &h.state().session.model.families["Cabinet"];
    assert_eq!(names(f), ["Depth", "Height", "Width", "Show Top", "Note"]);
}

#[test]
fn cancel_puts_back_what_family_types_began_with() {
    let mut h = opened();
    let was = draft(&h);
    type_into(&mut h, "Parameter Value Width", "1234");
    press(&mut h, "New Type");
    type_into(&mut h, "Name:", "Z");
    ok_over(&mut h);
    press(&mut h, "Note (default)");
    press(&mut h, "Delete Parameter");
    press(&mut h, "Cancel");
    assert!(!open(&h));
    assert_eq!(draft(&h), was);
}

#[test]
fn a_parameter_goes_under_a_heading_of_the_familys_own_listed_after_revits_groups() {
    let mut h = opened();
    press(&mut h, "New Parameter");
    type_into(&mut h, "Name:", "Finish Code");
    type_into(&mut h, "Or a heading of its own:", "Finishes");
    ok_over(&mut h);
    let code = draft(&h).parameters.iter().find(|p| p.name == "Finish Code").cloned().unwrap();
    assert_eq!(code.group(), bimcraft_core::family::Under::Own("Finishes".into()));
    // Its heading comes after the groups of Revit's the family uses.
    assert!(h.get_by_label("Finishes").rect().top() > h.get_by_label("Dimensions").rect().top());
}

#[test]
fn a_shared_parameter_is_picked_from_a_loaded_dictionary_and_edited_from_it() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Practice.bimparams").to_string_lossy().into_owned();
    let mut h = app(CABINET);
    {
        let s = &mut h.state_mut().session;
        let add = json!([{"name": "Fire Rating", "kind": "length", "scope": "instance"}, {"name": "Finish", "kind": "text"}]);
        s.execute("dictionary", &json!({"path": path, "add": add})).unwrap();
        s.execute("dictionary_mount", &json!({"path": path})).unwrap();
    }
    let read = bimcraft_core::parameters::table::read_dictionary_file(&path).unwrap();
    let fire = read.parameters.iter().find(|q| q.name == "Fire Rating").and_then(|q| q.guid).unwrap();
    h.set_size(vec2(1800.0, 1000.0));
    h.state_mut().edit_family("Cabinet");
    h.run();
    press(&mut h, "Family Types");
    // New Parameter, shared: the project's dictionary picked by name, then its parameter, which brings its kind and scope.
    press(&mut h, "New Parameter");
    pick(&mut h, Role::RadioButton, "Shared parameter");
    press(&mut h, "Dictionary:");
    press_near(&mut h, "Practice", "Dictionary:");
    assert_eq!(value(&h, "Path").as_deref(), Some(path.as_str()), "the dictionary's file fills in");
    pick(&mut h, Role::ComboBox, "Shared parameter");
    press_near(&mut h, "Fire Rating", "Parameter:");
    ok_over(&mut h);
    let f = draft(&h);
    let p = f.parameters.iter().find(|p| p.name == "Fire Rating").expect("added from the dictionary");
    assert_eq!(p.shared, Some(fire));
    assert_eq!(p.kind, bimcraft_core::family::Kind::Length);
    assert!(p.instance, "the dictionary's scope");
    // Edit Parameter on it opens on the loaded dictionary that holds its GUID.
    press(&mut h, "Fire Rating (default)");
    press(&mut h, "Edit Parameter");
    assert_eq!(value(&h, "Path").as_deref(), Some(path.as_str()));
    press_near(&mut h, "Cancel", "Name:");
}

#[test]
fn a_value_typed_a_key_at_a_time_stays_as_typed_until_the_field_is_left() {
    let mut h = opened();
    press(&mut h, "Cancel");
    h.state_mut().run("units", json!({"length": "ft-in"})).unwrap();
    h.run();
    press(&mut h, "Family Types");
    let label = "Parameter Value Depth";
    let keys = |h: &mut Harness<BimApp>, text: &str| {
        text_field(h, label).focus();
        h.run();
        h.key_press_modifiers(Modifiers::COMMAND, Key::A);
        h.run();
        for (k, c) in text.char_indices() {
            h.event(egui::Event::Text(c.to_string()));
            h.run();
            assert_eq!(value(h, label).as_deref(), Some(&text[..k + c.len_utf8()]), "as typed so far");
        }
    };
    keys(&mut h, "3 1/2\"");
    // Left, it reads as the project writes a length.
    h.key_press(Key::Tab);
    h.run();
    let shown = value(&h, label).unwrap();
    assert!(shown.starts_with("0'") && shown.ends_with("3 1/2\""), "{shown}");
    // Several feet and inches, and OK pressed with the cursor still in the field.
    keys(&mut h, "2'-6 1/2\"");
    press(&mut h, "OK");
    let f = draft(&h);
    let set = f.types.values().find_map(|t| t.get("Depth")).and_then(|v| v.as_f64());
    assert!((set.unwrap() - 774.7).abs() < 0.01, "{set:?}");
}

#[test]
fn a_formula_in_a_feet_project_is_typed_in_feet_and_inches_and_says_what_it_holds() {
    let script = CABINET.replace("Width / 2", "Width / 2 + 50");
    let mut h = app(&format!("units {{\"length\": \"ft-in\"}}\n{script}"));
    h.set_size(vec2(1800.0, 1000.0));
    h.state_mut().edit_family("Cabinet");
    h.run();
    press(&mut h, "Family Types");
    let formula = |h: &Harness<BimApp>, k: usize| draft(h).parameters[k].formula.clone().unwrap_or_default();
    // A bare length was always in mm: it says so, and looked at and left it is as it was.
    let label = "Parameter Formula Height";
    assert_eq!(value(&h, label).as_deref(), Some("Width / 2 + 50 mm"));
    text_field(&h, label).focus();
    h.run();
    h.key_press(Key::Tab);
    h.run();
    assert_eq!(formula(&h, 1), "Width / 2 + 50");
    let keys = |h: &mut Harness<BimApp>, label: &str, text: &str| {
        text_field(h, label).focus();
        h.run();
        h.key_press_modifiers(Modifiers::COMMAND, Key::A);
        h.run();
        for (k, c) in text.char_indices() {
            h.event(egui::Event::Text(c.to_string()));
            h.run();
            assert_eq!(value(h, label).as_deref(), Some(&text[..k + c.len_utf8()]), "as typed so far");
        }
        h.key_press(Key::Tab);
        h.run();
    };
    keys(&mut h, label, "Width - 2 * 3 1/2\"");
    assert_eq!(formula(&h, 1), "Width - 2 * 3 1/2\"");
    assert_eq!(value(&h, label).as_deref(), Some("Width - 2 * 3 1/2\""));
    // A bare length typed is in feet, as in any field of a feet project, and says so once the field is left.
    keys(&mut h, label, "Width - 2");
    assert_eq!((formula(&h, 1).as_str(), value(&h, label).as_deref()), ("Width - 2'", Some("Width - 2'")));
    let drives = bimcraft_core::family::eval(&formula(&h, 1), &mut |_| Ok(1000.0)).unwrap();
    assert!((drives - 390.4).abs() < 1e-6, "{drives}");
}

/// What it looks like: `BIMCRAFT_SHOTS=<folder>` writes Family Types with formulas in feet and inches.
#[test]
#[ignore = "writes pictures: BIMCRAFT_SHOTS=folder"]
fn formula_shots() {
    use crate::style::Profile::{BimCraft, Rev};
    let Ok(folder) = std::env::var("BIMCRAFT_SHOTS") else { return };
    std::fs::create_dir_all(&folder).unwrap();
    let script = r#"units {"length": "ft-in"}
family {"name": "Shelf Unit", "category": "generic", "parameters": [{"name": "Width", "value": 914.4}, {"name": "Depth", "value": 304.8}, {"name": "Side", "value": 19.05}, {"name": "Clear Width", "formula": "Width - 2 * Side"}, {"name": "Shelf Depth", "formula": "Depth - 1 1/2\""}, {"name": "Kick", "formula": "if(Depth > 1'-6\", 4\", 2 3/4\")"}, {"name": "Back", "formula": "Side / 2 + 3"}], "types": {"36\"": {}}, "forms": [{"profile": [[0, 0], ["Width", 0], ["Width", "Shelf Depth"], [0, "Shelf Depth"]], "to": "Side"}]}"#;
    for (name, profile, dark) in
        [("rev-light", Rev, false), ("rev-dark", Rev, true), ("bimcraft-light", BimCraft, false), ("bimcraft-dark", BimCraft, true)]
    {
        let mut h = super::software::drawn(script, profile, dark, false);
        h.state_mut().edit_family("Shelf Unit");
        h.run();
        press(&mut h, "Family Types");
        h.run_steps(5);
        let _ = h.render().unwrap().save(std::path::Path::new(&folder).join(format!("formulas-{name}.png")));
    }
}

fn kinds_script(instance: bool) -> String {
    use bimcraft_core::texture::Picture;
    let mut png = std::io::Cursor::new(Vec::new());
    let tile =
        image::RgbImage::from_fn(
            36,
            24,
            |x, y| {
                if (x / 6 + y / 6) % 2 == 0 { image::Rgb([186, 116, 64]) } else { image::Rgb([104, 60, 36]) }
            },
        );
    tile.write_to(&mut png, image::ImageFormat::Png).unwrap();
    let pic = Picture::import("Walnut sample", png.get_ref()).unwrap();
    let key = pic.id();
    let definition = json!({"name":"Sample cabinet","parameters":[
        {"name":"Installation","kind":"multilinetext","instance":instance,"value":"Anchor to backing.\nLeave clearance."},
        {"name":"Sample","kind":"image","instance":instance,"value":key},
        {"name":"Unit Price","kind":"currency","instance":instance,"value":"134.8500"}],
        "images":{(key):pic}, "types":{"Standard":{}},
        "forms":[{"profile":[[0,0],[750,0],[750,450],[0,450]],"to":700}]});
    format!("family {definition}\ncomponent {{\"family\":\"Sample cabinet\",\"type\":\"Standard\",\"at\":[0,0]}}")
}

fn instance_panel(h: &Harness<BimApp>) -> egui::Rect {
    let side = h.state().docking.docked(Palette::Properties).unwrap();
    let stack = egui::Id::unique(("dock", side, Palette::Properties));
    h.ctx.data(|d| d.get_temp(egui::Id::unique(("dock-stack-rect", stack)))).unwrap()
}

fn instance_dock(h: &Harness<BimApp>) -> egui::Rect {
    let name = match h.state().docking.docked(Palette::Properties) {
        Some(Side::Left) => "left",
        Some(Side::Right) => "right",
        side => panic!("expected the profile's side dock, got {side:?}"),
    };
    panel_rect(h, name)
}

fn widen_instance_dock(h: &mut Harness<BimApp>) {
    let dock = instance_dock(h);
    let left = h.state().docking.docked(Palette::Properties) == Some(Side::Left);
    let (edge, delta) = if left { (dock.right() - 2.0, 80.0) } else { (dock.left() + 2.0, -80.0) };
    let from = pos2(edge, instance_panel(h).center().y);
    drag_screen(h, from, from + vec2(delta, 0.0), PointerButton::Primary);
}

fn make_instance_panel_taller(h: &mut Harness<BimApp>) {
    let from = instance_panel(h).center_bottom();
    drag_screen(h, from, from + vec2(0.0, 140.0), PointerButton::Primary);
    h.run();
}

fn assert_instance_fields_visible(h: &Harness<BimApp>, context: &str) {
    let panel = instance_panel(h);
    for (role, label, text) in [
        (Role::MultilineTextInput, "Installation", "Anchor to backing.\nLeave clearance."),
        (Role::ComboBox, "Sample", "Walnut sample"),
        (Role::TextInput, "Unit Price", "134.8500"),
    ] {
        let node = h
            .query_by_role_and_label(role, label)
            .unwrap_or_else(|| panic!("{context}: missing {role:?} {label:?}, panel {panel:?}, selection {:?}", h.state().selection));
        assert_eq!(node.value().as_deref(), Some(text), "{context}: {label} at {:?} in {panel:?}", node.rect());
        assert!(panel.contains_rect(node.rect()), "{context}: {label} is clipped: {:?} outside {panel:?}", node.rect());
    }
}

fn assert_picture_is_painted(h: &Harness<BimApp>, label: &str, context: &str) {
    fn scan(shape: &egui::Shape, clip: egui::Rect, button: egui::Rect, name: &str, text: &mut Option<bool>, thumbnail: &mut bool) {
        match shape {
            egui::Shape::Vec(shapes) => {
                for shape in shapes {
                    scan(shape, clip, button, name, text, thumbnail);
                }
            }
            egui::Shape::Text(t) if t.galley.text() == name && button.contains(t.visual_bounding_rect().center()) => {
                *text = Some(!t.galley.elided && clip.intersect(button).contains_rect(t.visual_bounding_rect()));
            }
            _ if shape.texture_id() != egui::TextureId::default() => {
                let bounds = shape.visual_bounding_rect();
                let gap = button.left() - bounds.right();
                *thumbnail |= (0.0..=16.0).contains(&gap)
                    && (button.top()..=button.bottom()).contains(&bounds.center().y)
                    && bounds.width() >= 10.0
                    && clip.contains_rect(bounds);
            }
            _ => {}
        }
    }
    let picker = h.get_by_role_and_label(Role::ComboBox, label);
    let button = picker.rect();
    let (mut text, mut thumbnail) = (None, false);
    for paint in &h.output().shapes {
        scan(&paint.shape, paint.clip_rect, button, "Walnut sample", &mut text, &mut thumbnail);
    }
    assert_eq!(text, Some(true), "{context}: the picture name is missing, elided or clipped within {button:?}");
    assert!(thumbnail, "{context}: no thumbnail was painted next to {button:?}");
}

#[test]
fn family_types_edit_a_note_and_a_price_and_clear_a_picture() {
    let mut h = app(&kinds_script(true));
    h.set_size(vec2(1600.0, 1000.0));
    h.state_mut().edit_family("Sample cabinet");
    h.run();
    press(&mut h, "Family Types");
    assert_eq!(value(&h, "Parameter Value Unit Price").as_deref(), Some("134.8500"));
    type_into(&mut h, "Parameter Value Installation", "Fasten to wall.\n\nCheck plumb.");
    type_into(&mut h, "Parameter Value Unit Price", "-0.7654");
    press(&mut h, "Parameter Value Sample");
    press(&mut h, "(none)");
    press(&mut h, "Apply");
    let f = draft(&h);
    let v = f.values("Standard", &Default::default()).unwrap();
    assert_eq!(v["Installation"], bimcraft_core::family::Val::Text("Fasten to wall.\n\nCheck plumb.".into()));
    assert_eq!(serde_json::to_value(&v["Unit Price"]).unwrap(), "-0.7654");
    assert_eq!(serde_json::to_value(&v["Sample"]).unwrap(), Value::Null);
}

/// A note and a price stay as typed until their field is left, as a length does: the spaces at an end and the short decimal.
#[test]
fn a_note_and_a_price_typed_a_key_at_a_time_stay_as_typed_until_the_field_is_left() {
    let mut h = app(&kinds_script(true));
    h.set_size(vec2(1600.0, 1000.0));
    h.state_mut().edit_family("Sample cabinet");
    h.run();
    press(&mut h, "Family Types");
    for (label, text) in [("Parameter Value Installation", "Fix to\n studs  "), ("Parameter Value Unit Price", " -.5 ")] {
        text_field(&h, label).focus();
        h.run();
        h.key_press_modifiers(Modifiers::COMMAND, Key::A);
        h.run();
        for (k, c) in text.char_indices() {
            match c {
                '\n' => h.key_press(Key::Enter),
                c => h.event(egui::Event::Text(c.to_string())),
            }
            h.run();
            assert_eq!(value(&h, label).as_deref(), Some(&text[..k + c.len_utf8()]), "{label}, as typed so far");
        }
    }
    press(&mut h, "OK");
    let v = draft(&h).values("Standard", &Default::default()).unwrap();
    assert_eq!(v["Installation"], bimcraft_core::family::Val::Text("Fix to\n studs  ".into()));
    assert_eq!(serde_json::to_value(&v["Unit Price"]).unwrap(), "-0.5000");
}

#[test]
fn note_picture_and_price_show_in_family_types_and_instance_properties() {
    let script = kinds_script(true);
    for profile in [crate::style::Profile::BimCraft, crate::style::Profile::Rev] {
        let mut h = harness(&script, 0.25, profile);
        h.set_size(vec2(1600.0, 1000.0));
        h.run();
        let (old_dock, old_panel) = (instance_dock(&h), instance_panel(&h));
        widen_instance_dock(&mut h);
        make_instance_panel_taller(&mut h);
        let id = find(&h, |e| matches!(e, Element::Component(_)));
        click(&mut h, P2(750.0, 225.0));
        h.event(Event::PointerGone);
        h.run();
        let (dock, panel) = (instance_dock(&h), instance_panel(&h));
        let context = format!("{profile:?}, dock {old_dock:?} → {dock:?}, panel {old_panel:?} → {panel:?}");
        assert!(dock.width() >= old_dock.width() + 60.0, "{context}: the dock did not widen");
        assert!(panel.height() >= old_panel.height() + 120.0, "{context}: the Properties panel did not grow");
        assert_eq!(h.state().selection, [id], "{context}: the cabinet outline was not selected");
        assert_instance_fields_visible(&h, &context);
        assert_picture_is_painted(&h, "Sample", &context);
        h.state_mut().edit_family("Sample cabinet");
        h.run();
        press(&mut h, "Family Types");
        h.run();
        assert_picture_is_painted(&h, "Parameter Value Sample", &format!("{context}, Family Types"));
    }
}

#[test]
fn placed_instance_properties_edit_its_note_price_and_picture() {
    let mut h = app(&kinds_script(true));
    h.set_size(vec2(1600.0, 1000.0));
    let id = find(&h, |e| matches!(e, Element::Component(_)));
    h.state_mut().selection = vec![id];
    h.run();
    widen_instance_dock(&mut h);
    make_instance_panel_taller(&mut h);
    assert_instance_fields_visible(&h, "default profile");
    type_into(&mut h, "Installation", "North wall\n\nAlign shelf.");
    type_into(&mut h, "Unit Price", "-9.8765");
    h.key_press(Key::Enter);
    h.run();
    pick(&mut h, Role::ComboBox, "Sample");
    press(&mut h, "(none)");
    let current = bimcraft_core::element_json(&h.state().session.model, id);
    assert_eq!(current["values"]["Installation"], "North wall\n\nAlign shelf.");
    assert_eq!(current["values"]["Unit Price"], "-9.8765");
    assert_eq!(current["values"].get("Sample"), Some(&Value::Null));
    let family = &h.state().session.model.families["Sample cabinet"];
    assert_eq!(family.parameters[0].value, "Anchor to backing.\nLeave clearance.");
}

#[test]
fn edit_type_leaves_inherited_values_and_keeps_edited_values_exact() {
    let mut h = app(&kinds_script(false));
    h.set_size(vec2(1600.0, 1000.0));
    let id = find(&h, |e| matches!(e, Element::Component(_)));
    h.state_mut().selection = vec![id];
    h.run();
    press(&mut h, "Edit Type");
    press(&mut h, "OK");
    assert!(h.state().session.model.families["Sample cabinet"].types["Standard"].is_empty());

    press(&mut h, "Edit Type");
    type_into(&mut h, "Installation", "Level cabinet.\n\nCheck shelf.");
    let note = h.get_by_role_and_label(Role::MultilineTextInput, "Installation").rect();
    let picture = h.get_by_role_and_label(Role::ComboBox, "Sample");
    assert!(note.bottom() <= picture.rect().top(), "the note overlaps the picture selector");
    assert_eq!(picture.value().as_deref(), Some("Walnut sample"));
    type_into(&mut h, "Unit Price", "922337203685477.5807");
    pick(&mut h, Role::ComboBox, "Sample");
    press(&mut h, "(none)");
    press(&mut h, "OK");
    let values = &h.state().session.model.families["Sample cabinet"].types["Standard"];
    assert_eq!(values["Installation"], "Level cabinet.\n\nCheck shelf.");
    assert_eq!(values["Unit Price"], "922337203685477.5807");
    assert_eq!(values.get("Sample"), Some(&Value::Null));
}

#[test]
fn an_uncommitted_note_expires_when_its_properties_row_disappears() {
    let mut h = app(&kinds_script(true));
    h.set_size(vec2(1600.0, 1000.0));
    let id = find(&h, |e| matches!(e, Element::Component(_)));
    h.state_mut().selection = vec![id];
    h.run();
    h.run();
    type_into(&mut h, "Installation", "Uncommitted note");
    assert_eq!(value(&h, "Installation").as_deref(), Some("Uncommitted note"));
    h.state_mut().selection.clear();
    h.run();
    h.run();
    h.state_mut().selection = vec![id];
    h.run();
    h.run();
    assert_eq!(value(&h, "Installation").as_deref(), Some("Anchor to backing.\nLeave clearance."));
}

/// What the list under the formula cell shows, by what each line says: the parameters', and the functions'.
fn offered(h: &Harness<BimApp>, line: &str) -> bool {
    h.query_all_by_label(line).any(|n| n.accesskit_node().role() == Role::Button && n.rect().left() > formula_left(h))
}

/// The left of the Formula column: a parameter's own name is a button too, to its left.
fn formula_left(h: &Harness<BimApp>) -> f32 {
    h.get_by_label("Parameter Formula Depth").rect().left() - 1.0
}

fn formula(h: &Harness<BimApp>, name: &str) -> String {
    value(h, &format!("Parameter Formula {name}")).unwrap_or_default()
}

#[test]
fn a_formula_being_typed_is_offered_parameters_then_functions_and_tab_takes_the_line_lit() {
    let mut h = opened();
    type_into(&mut h, "Parameter Formula Depth", "2 * wi");
    assert!(offered(&h, "Width"), "whatever the case");
    assert!(!offered(&h, "Height") && !offered(&h, "Depth"));
    key(&mut h, Key::Tab);
    assert_eq!(formula(&h, "Depth"), "2 * Width");
    assert!(!offered(&h, "Width"), "taken, the list closes");
    // The caret is after it, in the same cell: what is typed goes on from there.
    h.get_by_label("Parameter Formula Depth").type_text(" + 1");
    h.run();
    assert_eq!(formula(&h, "Depth"), "2 * Width + 1");
    assert_eq!(value(&h, "Parameter Value Depth").as_deref(), Some("2001 mm"));
}

#[test]
fn the_arrows_step_through_the_functions_and_enter_leaves_the_caret_in_the_parentheses() {
    let mut h = opened();
    type_into(&mut h, "Parameter Formula Depth", "ro");
    assert!(offered(&h, "round(x)") && offered(&h, "rounddown(x)"));
    key(&mut h, Key::ArrowDown);
    key(&mut h, Key::Enter);
    assert_eq!(formula(&h, "Depth"), "roundup()");
    assert!(open(&h), "Enter took the line, not the dialog's OK");
    h.get_by_label("Parameter Formula Depth").type_text("7.2");
    h.run();
    assert_eq!(formula(&h, "Depth"), "roundup(7.2)");
    // Up from the first line is the last.
    type_into(&mut h, "Parameter Formula Depth", "ro");
    key(&mut h, Key::ArrowUp);
    key(&mut h, Key::Tab);
    assert_eq!(formula(&h, "Depth"), "rounddown()");
}

#[test]
fn escape_closes_the_list_alone_and_then_does_what_it_does_in_any_cell() {
    let mut h = opened();
    type_into(&mut h, "Parameter Formula Depth", "Wi");
    assert!(offered(&h, "Width"));
    key(&mut h, Key::Escape);
    assert!(open(&h) && !offered(&h, "Width"));
    assert_eq!(formula(&h, "Depth"), "Wi", "what was typed stays");
    // Typed on, it opens again.
    h.get_by_label("Parameter Formula Depth").type_text("d");
    h.run();
    assert!(offered(&h, "Width"));
    key(&mut h, Key::Escape);
    // With no list it is any other cell's Escape, the dialog's Cancel.
    key(&mut h, Key::Escape);
    assert!(!open(&h));
}

#[test]
fn a_click_on_a_line_takes_it_and_the_cell_keeps_the_focus() {
    let mut h = opened();
    type_into(&mut h, "Parameter Formula Depth", "Wi");
    let left = formula_left(&h);
    let at = h.query_all_by_label("Width").map(|n| n.rect()).find(|r| r.left() > left).unwrap().center();
    click_at(&mut h, at);
    assert_eq!(formula(&h, "Depth"), "Width");
    h.get_by_label("Parameter Formula Depth").type_text(" / 4");
    h.run();
    assert_eq!(formula(&h, "Depth"), "Width / 4", "the caret after it");
}

#[test]
fn a_parameter_that_would_come_back_to_the_formula_is_not_offered_and_a_cell_come_to_opens_no_list() {
    let mut h = opened();
    // Height is Width / 2.
    type_into(&mut h, "Parameter Formula Width", "e");
    assert!(offered(&h, "Depth") && !offered(&h, "Height") && !offered(&h, "Note"), "Note is words");
    key(&mut h, Key::Escape);
    type_into(&mut h, "Parameter Formula Width", "");
    // Come to, not typed in: Tab goes on to the next cell as it does anywhere.
    h.get_by_label("Parameter Formula Height").focus();
    h.run();
    assert!(!offered(&h, "Width"));
    key(&mut h, Key::Tab);
    assert_eq!(formula(&h, "Height"), "Width / 2");
    assert!(!h.get_by_label("Parameter Formula Height").accesskit_node().is_focused());
}

/// A family whose names begin others: `W` a parameter's, `a` a function's.
const SHORT: &str = r#"family {"name": "Short", "category": "generic", "parameters": [{"name": "W", "value": 100}, {"name": "Width", "value": 1000}, {"name": "a", "value": 3}, {"name": "Depth", "value": 600}], "types": {"A": {}}, "forms": [{"profile": [[0, 0], ["Width", 0], ["Width", "Depth"], [0, "Depth"]], "to": 100}]}"#;

fn short() -> Harness<'static, BimApp> {
    let mut h = app(SHORT);
    h.set_size(vec2(1800.0, 1000.0));
    h.state_mut().edit_family("Short");
    h.run();
    press(&mut h, "Family Types");
    h
}

#[test]
fn enter_and_tab_leave_a_name_already_whole_as_it_was_typed() {
    for (typed, other) in [("2 * W", "Width"), ("2 * a", "and(a, b)"), ("2 * W ", ""), ("2 * a ", "")] {
        for k in [Key::Enter, Key::Tab] {
            let mut h = short();
            type_into(&mut h, "Parameter Formula Depth", typed);
            assert!(other.is_empty() || offered(&h, other), "`{typed}`: what else begins so is still shown");
            key(&mut h, k);
            assert!(open(&h));
            assert_eq!(formula(&h, "Depth"), typed, "{k:?}");
            assert!(!h.get_by_label("Parameter Formula Depth").accesskit_node().is_focused(), "`{typed}`, {k:?}: any cell's");
        }
    }
}

#[test]
fn an_arrow_steps_to_a_line_under_a_whole_name_and_then_enter_and_tab_take_it() {
    for (k, step) in [(Key::Enter, Key::ArrowDown), (Key::Tab, Key::ArrowUp)] {
        let mut h = short();
        type_into(&mut h, "Parameter Formula Depth", "2 * W");
        key(&mut h, step);
        key(&mut h, k);
        assert_eq!(formula(&h, "Depth"), "2 * Width", "{k:?}");
        assert!(h.get_by_label("Parameter Formula Depth").accesskit_node().is_focused());
    }
}

/// Looking at the result: with `BIMCRAFT_FORMULA_DUMP` naming a folder, the list under a formula being typed.
#[test]
fn formula_list_screenshot() {
    let Ok(dir) = std::env::var("BIMCRAFT_FORMULA_DUMP") else { return };
    let mut h = opened();
    type_into(&mut h, "Parameter Formula Depth", "Width + h");
    h.render().unwrap().save(std::path::Path::new(&dir).join("formula-parameters.png")).unwrap();
    type_into(&mut h, "Parameter Formula Depth", "ro");
    h.render().unwrap().save(std::path::Path::new(&dir).join("formula-functions.png")).unwrap();
}
