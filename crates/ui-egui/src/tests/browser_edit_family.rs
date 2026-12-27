//! Edit Family and Save Family As… on a family's row in the Project Browser: the family opens in the Family Editor, or its
//! project definition is written to a family file, with the project, its history and any open draft left as they are.
use super::*;
use egui_kittest::kittest::NodeT;

const FIND: &str = "Search the Project Browser";
const BOX_FAMILY: &str = r#"family {"name": "Box", "category": "generic", "types": {"Small": {}}, "forms": [{"profile": [[0, 0], [500, 0], [500, 300], [0, 300]], "to": 400}]}"#;
const TAG_FAMILY: &str = r#"family {"name": "Tag", "category": "annotation", "types": {"Standard": {}}, "symbols": [{"text": {"at": [0, 0], "height": 4, "value": "A"}}]}"#;

/// The first entry named `label` in the Project Browser: a button or a disclosure triangle left of the views' tabs.
fn in_browser<'a>(h: &'a Harness<BimApp>, label: &'a str) -> egui_kittest::Node<'a> {
    let entries = h
        .get_all_by_label(label)
        .filter(|n| n.rect().center().x < 290.0 && matches!(n.accesskit_node().role(), Role::Button | Role::DisclosureTriangle));
    entries.min_by(|a, b| a.rect().center().y.total_cmp(&b.rect().center().y)).unwrap()
}

/// Opens the Project Browser's right-click menu on `label`, scrolled into view first.
fn open_menu(h: &mut Harness<BimApp>, label: &str) {
    in_browser(h, label).scroll_to_me();
    h.run();
    in_browser(h, label).click_secondary();
    h.run();
}

/// Opens the right-click menu on family `label`: searching for it opens its category and family first.
fn open_family_menu(h: &mut Harness<BimApp>, label: &str) {
    type_into(h, FIND, label);
    open_menu(h, label);
}

/// Answers the file dialog begun last with `path`.
fn answer(h: &mut Harness<BimApp>, path: &std::path::Path) {
    let tx = crate::dialog::BEGUN.with(|b| b.borrow_mut().pop()).expect("a dialog was begun");
    tx.send(Some(vec![path.to_path_buf()])).unwrap();
    h.run();
}

/// Cancels the file dialog begun last.
fn cancel(h: &mut Harness<BimApp>) {
    let tx = crate::dialog::BEGUN.with(|b| b.borrow_mut().pop()).expect("a dialog was begun");
    tx.send(None).unwrap();
    h.run();
}

fn read_json(path: &std::path::Path) -> Value {
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

fn project() -> Harness<'static, BimApp> {
    let mut h = app(&format!("{BOX}\n{BOX_FAMILY}"));
    h.set_size(vec2(1600.0, 1000.0));
    h.run();
    press(&mut h, "List Families");
    h
}

#[test]
fn edit_family_on_a_browser_family_opens_the_family_document_and_leaves_the_project_untouched() {
    let mut h = project();
    let model = h.state().session.model.to_json().unwrap();
    let steps = h.state().session.history().len();
    open_family_menu(&mut h, "Box");
    let top = |h: &Harness<BimApp>, label: &str| h.get_by_label(label).rect().top();
    assert!(top(&h, "Edit Family") < top(&h, "Save Family As…"), "Edit Family comes first");
    assert!(top(&h, "Save Family As…") < top(&h, "Rename F2"), "before Rename");
    assert!(top(&h, "Rename F2") < top(&h, "Delete Family"), "then Delete Family");
    press(&mut h, "Edit Family");
    assert_eq!(h.state().active_family().map(|ed| ed.title()), Some("Box"));
    let doc = h.state().doc_of_family("Box").expect("the family document is open");
    assert!(h.query_by_label("Load into Project").is_some(), "the family's ribbon is shown");
    assert_eq!(h.state().session.model.to_json().unwrap(), model, "the project is untouched");
    assert_eq!(h.state().session.history().len(), steps, "no undo step");
    assert!(h.state().session.model.families.contains_key("Box"));
    // A change in the draft stays in the document, not in the project.
    type_into(&mut h, "Family name", "Box Draft");
    key(&mut h, Key::Enter);
    h.run();
    assert!(h.state().active_family().unwrap().unsaved());
    press(&mut h, "Level 1");
    assert!(h.state().active_family().is_none(), "back on the project's tab");
    // Again from the browser: the open document comes forward, no second document is made.
    open_family_menu(&mut h, "Box");
    press(&mut h, "Edit Family");
    assert_eq!(h.state().active_doc(), Some(doc));
    assert_eq!(h.state().active_family().map(|ed| ed.title()), Some("Box Draft"), "the draft is kept");
    assert_eq!(h.state().families.len(), 1, "a family is never open twice");
    assert_eq!(h.state().session.model.to_json().unwrap(), model, "the project is still untouched");
    assert_eq!(h.state().session.history().len(), steps);
}

#[test]
fn save_family_as_on_a_browser_family_writes_the_family_file_and_leaves_the_project_untouched() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = project();
    let model = h.state().session.model.to_json().unwrap();
    let steps = h.state().session.history().len();
    let dirty = h.state().dirty();
    let sheet = h.state().sheet;
    let selection = h.state().selection.clone();
    let tool = format!("{:?}", h.state().tool);
    let picked = h.state().browser_sel.clone();
    open_family_menu(&mut h, "Box");
    press(&mut h, "Save Family As…");
    let path = dir.path().join("Box.bimf");
    answer(&mut h, &path);
    assert!(path.exists(), "the family file is written");
    let v = read_json(&path);
    assert_eq!(v["name"], json!("Box"));
    assert!(v["types"].get("Small").is_some(), "the family's types are in the file: {v}");
    assert_eq!(v["forms"].as_array().map(Vec::len), Some(1), "and its forms");
    let (name, family) = crate::editor::read_family_file(&path).unwrap();
    assert_eq!(name, "Box");
    assert_eq!(family.types.keys().collect::<Vec<_>>(), ["Small"]);
    assert_eq!(family.forms.len(), 1);
    // Nothing of the project, the window or the Family Editor changed.
    assert_eq!(h.state().session.model.to_json().unwrap(), model);
    assert_eq!(h.state().session.history().len(), steps, "no undo step");
    assert_eq!(h.state().dirty(), dirty, "the dirty flag is as it was");
    assert_eq!(h.state().sheet, sheet, "the active tab is as it was");
    assert_eq!(h.state().selection, selection);
    assert_eq!(format!("{:?}", h.state().tool), tool);
    assert_eq!(h.state().browser_sel, picked);
    assert!(h.state().active_family().is_none(), "the Family Editor did not open");
    assert!(h.state().doc_of_family("Box").is_none());
    assert!(h.query_by_label("Load into Project").is_none());
    // A second Save Family As… asks again; a path without extension gets .bimf; an existing file is overwritten.
    std::fs::write(&path, "old").unwrap();
    open_family_menu(&mut h, "Box");
    press(&mut h, "Save Family As…");
    answer(&mut h, &dir.path().join("No Extension"));
    assert!(dir.path().join("No Extension.bimf").exists(), "the dialog's path without an extension got .bimf");
    open_family_menu(&mut h, "Box");
    press(&mut h, "Save Family As…");
    answer(&mut h, &path);
    assert_eq!(read_json(&path)["name"], json!("Box"), "the existing file is overwritten with the family");
    assert_eq!(h.state().session.history().len(), steps);
}

#[test]
fn save_family_as_from_the_browser_saves_the_projects_definition_not_an_open_draft_and_survives_a_tab_switch() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = project();
    // Open Box in the Family Editor and change its draft without loading it into the project.
    h.state_mut().edit_family("Box");
    h.run();
    let doc = h.state().doc_of_family("Box").expect("Box open");
    type_into(&mut h, "Family name", "Box Draft");
    key(&mut h, Key::Enter);
    h.run();
    assert!(h.state().family_of(doc).unwrap().unsaved());
    press(&mut h, "Level 1");
    // Choose Save Family As… for the project's Box, then switch to the family document before the dialog answers.
    open_family_menu(&mut h, "Box");
    press(&mut h, "Save Family As…");
    h.state_mut().activate_doc(doc);
    h.run();
    assert_eq!(h.state().active_doc(), Some(doc));
    let path = dir.path().join("Box.bimf");
    answer(&mut h, &path);
    let v = read_json(&path);
    assert_eq!(v["name"], json!("Box"), "the project's family name, not the draft's");
    let (name, family) = crate::editor::read_family_file(&path).unwrap();
    assert_eq!(name, "Box");
    assert_eq!(family.types.keys().collect::<Vec<_>>(), ["Small"]);
    assert_eq!(h.state().active_doc(), Some(doc), "the active tab did not change");
    let ed = h.state().family_of(doc).unwrap();
    assert_eq!(ed.title(), "Box Draft");
    assert!(ed.unsaved(), "the draft stays unsaved");
    assert!(h.state().session.model.families.contains_key("Box"), "the project's family is untouched");

    // A snapshot taken before the dialog still wins if the family is renamed before the answer.
    let mut h = project();
    let steps = h.state().session.history().len();
    open_family_menu(&mut h, "Box");
    press(&mut h, "Save Family As…");
    h.state_mut().session.execute("family", &json!({"name": "Box", "rename": "Crate"})).unwrap();
    h.run();
    let renamed_steps = h.state().session.history().len();
    let path = dir.path().join("Renamed Later.bimf");
    answer(&mut h, &path);
    let v = read_json(&path);
    assert_eq!(v["name"], json!("Box"), "the snapshot's name");
    assert!(v["types"].get("Small").is_some(), "the snapshot's definition");
    assert!(!h.state().session.model.families.contains_key("Box"));
    assert!(h.state().session.model.families.contains_key("Crate"));
    assert_eq!(h.state().session.history().len(), renamed_steps, "saving adds no undo step");
    assert!(h.state().active_family().is_none(), "no Family Editor opened");
    assert!(renamed_steps > steps);
}

#[test]
fn save_family_as_from_the_browser_can_be_cancelled_and_reports_write_errors() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = project();
    let model = h.state().session.model.to_json().unwrap();
    let steps = h.state().session.history().len();
    let status_text = h.state().status.text.clone();
    let status_error = h.state().status.error;
    // Cancel writes nothing and changes nothing.
    open_family_menu(&mut h, "Box");
    press(&mut h, "Save Family As…");
    cancel(&mut h);
    assert!(h.state().dialog.is_none());
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0, "nothing was written");
    assert_eq!(h.state().status.text, status_text);
    assert_eq!(h.state().status.error, status_error);
    assert_eq!(h.state().session.model.to_json().unwrap(), model);
    assert_eq!(h.state().session.history().len(), steps);
    // A path whose folder doesn't exist reports the error in the status, leaving the project as it was.
    open_family_menu(&mut h, "Box");
    press(&mut h, "Save Family As…");
    let missing = dir.path().join("missing").join("Box.bimf");
    answer(&mut h, &missing);
    assert!(h.state().status.error, "a write error is shown");
    assert!(h.state().status.text.contains("Box.bimf"), "{}", h.state().status.text);
    assert_eq!(h.state().session.model.to_json().unwrap(), model);
    assert_eq!(h.state().session.history().len(), steps);
    // A path that is a directory also reports an error.
    let folder = dir.path().join("Folder.bimf");
    std::fs::create_dir(&folder).unwrap();
    open_family_menu(&mut h, "Box");
    press(&mut h, "Save Family As…");
    answer(&mut h, &folder);
    assert!(h.state().status.error, "{}", h.state().status.text);
    assert!(h.state().status.text.contains("Folder.bimf"), "{}", h.state().status.text);
    assert_eq!(h.state().session.model.to_json().unwrap(), model);
    // Another file dialog already open: Save Family As… opens no second one and says so.
    let ctx = h.ctx.clone();
    h.state_mut().ask_file(&ctx, rfd::AsyncFileDialog::new(), false, |_, _| {});
    h.step();
    assert!(h.state().dialog.is_some());
    h.state_mut().dialog.as_mut().unwrap().started = std::time::Instant::now();
    open_family_menu(&mut h, "Box");
    press(&mut h, "Save Family As…");
    assert_eq!(crate::dialog::BEGUN.with(|b| b.borrow().len()), 1, "no second dialog was begun");
    assert_eq!(h.state().status.text, "A file dialog is already open (Open). Close it or wait.");
    cancel(&mut h);
}

#[test]
fn edit_family_and_save_family_as_on_a_family_no_longer_in_the_project_do_nothing_or_say_so() {
    let mut h = project();
    let model = h.state().session.model.to_json().unwrap();
    let steps = h.state().session.history().len();
    h.state_mut().edit_family("Missing");
    h.run();
    assert!(h.state().active_family().is_none(), "Edit Family opens nothing for a family the project lacks");
    assert_eq!(h.state().session.model.to_json().unwrap(), model);
    assert_eq!(h.state().session.history().len(), steps);
    let ctx = h.ctx.clone();
    let begun = crate::dialog::BEGUN.with(|b| b.borrow().len());
    h.state_mut().save_family_as(&ctx, "Missing");
    h.step();
    assert!(h.state().status.error, "Save Family As… says why no dialog opened");
    assert!(h.state().status.text.contains("Missing"), "{}", h.state().status.text);
    assert_eq!(crate::dialog::BEGUN.with(|b| b.borrow().len()), begun, "no dialog begun");
    assert_eq!(h.state().session.model.to_json().unwrap(), model);
    assert_eq!(h.state().session.history().len(), steps);
}

#[test]
fn edit_family_and_save_family_as_work_for_an_annotation_and_an_unplaced_family() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = app(&format!("{BOX}\n{BOX_FAMILY}\n{TAG_FAMILY}"));
    h.set_size(vec2(1600.0, 1000.0));
    h.run();
    let model = h.state().session.model.to_json().unwrap();
    let steps = h.state().session.history().len();
    assert!(
        !h.state().session.model.elements.values().any(|e| matches!(e, Element::Component(c) if c.family == "Box")),
        "Box is loaded but not placed"
    );
    press(&mut h, "List Families");
    // Annotation family in Generic Annotation: Edit Family and Save Family As….
    type_into(&mut h, FIND, "Tag");
    open_menu(&mut h, "Tag");
    assert!(h.query_by_label("Edit Family").is_some() && h.query_by_label("Save Family As…").is_some());
    press(&mut h, "Edit Family");
    assert_eq!(h.state().active_family().map(|ed| ed.title()), Some("Tag"));
    assert!(h.query_by_label("Load into Project").is_some(), "an annotation family document opens");
    press(&mut h, "Close Family");
    assert!(h.state().active_family().is_none());
    open_menu(&mut h, "Tag");
    press(&mut h, "Save Family As…");
    let tag_path = dir.path().join("Tag.bimf");
    answer(&mut h, &tag_path);
    let v = read_json(&tag_path);
    assert_eq!(v["name"], json!("Tag"));
    assert_eq!(v["category"], json!("annotation"));
    let (name, family) = crate::editor::read_family_file(&tag_path).unwrap();
    assert_eq!(name, "Tag");
    assert!(family.is_annotation(), "the annotation family is written as one");
    // Component family with no instance in the model.
    type_into(&mut h, FIND, "Box");
    open_family_menu(&mut h, "Box");
    assert!(h.query_by_label("Edit Family").is_some() && h.query_by_label("Save Family As…").is_some());
    press(&mut h, "Edit Family");
    assert_eq!(h.state().active_family().map(|ed| ed.title()), Some("Box"));
    press(&mut h, "Close Family");
    open_family_menu(&mut h, "Box");
    press(&mut h, "Save Family As…");
    let box_path = dir.path().join("Box.bimf");
    answer(&mut h, &box_path);
    let v = read_json(&box_path);
    assert_eq!(v["name"], json!("Box"));
    assert!(v["types"].get("Small").is_some() && v["forms"].as_array().is_some_and(|a| a.len() == 1));
    let (name, family) = crate::editor::read_family_file(&box_path).unwrap();
    assert_eq!(name, "Box");
    assert_eq!(family.forms.len(), 1);
    // Opening the documents and writing files left the project and its history as they were.
    assert_eq!(h.state().session.model.to_json().unwrap(), model);
    assert_eq!(h.state().session.history().len(), steps);
    assert!(h.state().active_family().is_none());
}

#[test]
fn browser_family_menu_has_edit_family_and_save_family_as_first_and_system_families_do_not() {
    let mut h = app(&format!("{BOX}\n{BOX_FAMILY}\ncomponent {{\"family\": \"Box\", \"type\": \"Small\", \"at\": [3000, 3000]}}"));
    h.set_size(vec2(1600.0, 1000.0));
    h.run();
    press(&mut h, "List Families");
    // The family's menu: Edit Family, Save Family As…, then Rename, Delete Family, the common items.
    open_family_menu(&mut h, "Box");
    let top = |h: &Harness<BimApp>, label: &str| h.get_by_label(label).rect().top();
    assert!(top(&h, "Edit Family") < top(&h, "Save Family As…"));
    assert!(top(&h, "Save Family As…") < top(&h, "Rename F2"));
    assert!(top(&h, "Rename F2") < top(&h, "Delete Family"));
    assert!(top(&h, "Delete Family") < top(&h, "Publisher…"));
    assert!(top(&h, "Publisher…") < top(&h, "Expand All"));
    assert!(top(&h, "Expand All") < top(&h, "Collapse All"));
    key(&mut h, Key::Escape);
    // Delete Family is still refused for a family in use.
    open_family_menu(&mut h, "Box");
    press(&mut h, "Delete Family");
    assert!(h.state().status.error && h.state().status.text.contains("is used"), "{}", h.state().status.text);
    assert!(h.state().session.model.families.contains_key("Box"));
    // Rename still renames it.
    open_family_menu(&mut h, "Box");
    press(&mut h, "Rename F2");
    type_into(&mut h, "New name", "Crate");
    key(&mut h, Key::Enter);
    h.run();
    assert!(h.state().session.model.families.contains_key("Crate") && !h.state().session.model.families.contains_key("Box"));
    // A system family's category has neither item, and keeps its menu.
    press(&mut h, "Clear the Search");
    open_menu(&mut h, "Walls");
    assert!(h.query_by_label("Edit Family").is_none() && h.query_by_label("Save Family As…").is_none());
    assert!(h.query_by_label("Expand All").is_some());
    key(&mut h, Key::Escape);
    // A system type has Delete Type and Select All Instances, and neither family item.
    let wall_type = h.state().session.model.type_names("wall").into_iter().next().expect("a wall type").to_string();
    type_into(&mut h, FIND, &wall_type);
    open_menu(&mut h, &wall_type);
    assert!(h.query_by_label("Delete Type").is_some() && h.query_by_label("Select All Instances").is_some());
    assert!(h.query_by_label("Edit Family").is_none() && h.query_by_label("Save Family As…").is_none());
    key(&mut h, Key::Escape);
    // A type of a component family too: only Select All Instances and Delete Type (and Rename), no family items.
    type_into(&mut h, FIND, "Crate");
    open_menu(&mut h, "Small");
    assert!(h.query_by_label("Delete Type").is_some() && h.query_by_label("Select All Instances").is_some());
    assert!(h.query_by_label("Edit Family").is_none() && h.query_by_label("Save Family As…").is_none());
}

#[test]
fn edit_family_from_the_browser_keeps_the_selected_adaptive_instance() {
    let mut h = app("");
    h.set_size(vec2(1800.0, 1000.0));
    h.run();
    h.state_mut()
        .session
        .execute("family", &json!({"name": "Adaptive panel", "types": {"A": {}}, "adaptive": bimcraft_core::adaptive::four_point_panel()}))
        .unwrap();
    let result = h.state_mut().session.execute("component", &json!({"family": "Adaptive panel", "at": [0, 0]})).unwrap();
    let id: Id = serde_json::from_value(result["id"].clone()).unwrap();
    // The instance selected: Edit Family from the browser remembers it for Replay Instance.
    h.state_mut().selection = vec![id];
    h.run();
    press(&mut h, "List Families");
    type_into(&mut h, FIND, "Adaptive panel");
    let model = h.state().session.model.to_json().unwrap();
    let steps = h.state().session.history().len();
    open_family_menu(&mut h, "Adaptive panel");
    press(&mut h, "Edit Family");
    assert_eq!(h.state().active_family().map(|ed| ed.title()), Some("Adaptive panel"));
    assert!(h.query_by_label("Load into Project").is_some());
    assert_eq!(h.query_all_by_label_contains("Replaying instance").count(), 0, "opens on the family, not the instance");
    press(&mut h, "Create");
    press(&mut h, "Replay Instance");
    assert!(h.query_all_by_label_contains("Replaying instance").count() > 0, "the selected instance is the replay source");
    assert_eq!(h.state().session.model.to_json().unwrap(), model);
    assert_eq!(h.state().session.history().len(), steps);
    // With no instance selected the family opens without a source.
    press(&mut h, "Close Family");
    assert!(h.state().active_family().is_none());
    h.state_mut().selection.clear();
    h.run();
    open_family_menu(&mut h, "Adaptive panel");
    press(&mut h, "Edit Family");
    assert_eq!(h.state().active_family().map(|ed| ed.title()), Some("Adaptive panel"));
    assert_eq!(h.query_all_by_label_contains("Replaying instance").count(), 0);
    press(&mut h, "Create");
    assert!(h.query_by_label("Replay Instance").is_none(), "nothing to replay without a selected instance");
    assert_eq!(h.state().session.model.to_json().unwrap(), model);
    assert_eq!(h.state().session.history().len(), steps);
}

#[test]
fn every_family_is_listed_inside_its_category_and_hosted_families_share_doors_and_windows() {
    let mut h = app(&format!("{BOX}\n{BOX_FAMILY}\n{TAG_FAMILY}"));
    h.set_size(vec2(1600.0, 1800.0));
    h.run();
    press(&mut h, "List Families");
    // Hosted window families are inside Windows, beside its system types, with the family menu.
    in_browser(&h, "Windows").click_accesskit();
    h.run();
    for label in ["Fixed 600 x 900", "Casement Window", "Fixed Window", "Sliding Window"] {
        assert!(h.query_by_label(label).is_some(), "{label} is listed inside Windows");
    }
    let windows = in_browser(&h, "Windows").rect().top();
    for label in ["Casement Window", "Fixed Window", "Sliding Window"] {
        assert!(in_browser(&h, label).rect().top() > windows, "{label} is under Windows");
    }
    open_menu(&mut h, "Casement Window");
    assert!(h.query_by_label("Edit Family").is_some() && h.query_by_label("Save Family As…").is_some());
    key(&mut h, Key::Escape);
    // Hosted door families are inside Doors.
    in_browser(&h, "Doors").click_accesskit();
    h.run();
    assert!(h.query_by_label("Single Door").is_some(), "hosted doors are inside Doors");
    // Every family in the model sits under the header of its own category, not at the top level.
    let families: Vec<(String, String)> =
        h.state().session.model.families.iter().map(|(name, f)| (name.clone(), crate::browser::family_category(f.category).1)).collect();
    for (family, category) in families {
        type_into(&mut h, FIND, &family);
        let cat = in_browser(&h, &category).rect().top();
        let row = in_browser(&h, &family).rect().top();
        assert!(cat < row, "{family} is inside {category}");
    }
}
