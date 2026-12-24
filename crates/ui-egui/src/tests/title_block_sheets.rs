//! Title blocks on sheets in the desktop: New Sheet asks which sheet type (and so which title block), as Revit's asks which
//! title block; the Title Block tool (TB) gives the open sheet another; Edit Type changes a sheet type's title block; and project
//! parameters for Sheets and Title Blocks, the same parameters in a title block family loaded from its file, take the values
//! typed in the sheet's Properties and the title block's, which its labels letter.
use super::*;

/// What the title block on sheet `sheet` letters, label by label.
fn lettered(h: &Harness<BimApp>, sheet: Id) -> Vec<String> {
    bimcraft_core::family::title_block::lettered(&h.state().session.model, sheet).unwrap()
}

/// The title block on sheet `sheet`, `Family: Type`.
fn on(h: &Harness<BimApp>, sheet: Id) -> Option<String> {
    h.state().session.model.title_block_on(sheet).map(|(_, a)| format!("{}: {}", a.family, a.type_name))
}

#[test]
fn new_sheet_asks_which_sheet_type_and_the_title_block_tool_changes_it() {
    let mut h = app(&format!("{}\nsheet {{\"title_block\": \"Test Title Block: A1\"}}", title_block_family()));
    let first = ids(&h, "sheet")[0];
    // New Sheet: the project's sheet types, each with its title block, then the title block types none names yet.
    press(&mut h, "View");
    press(&mut h, "Sheet");
    assert!(h.query_by_label("A1  (Test Title Block: A1)").is_some(), "the sheet type the first sheet made");
    assert!(h.query_by_label("Test Title Block: A3").is_some() && h.query_by_label("Test Title Block: A1").is_none());
    press(&mut h, bimcraft_core::model::SHEET_TYPE);
    press(&mut h, "OK");
    let sheets = ids(&h, "sheet");
    let made = *sheets.iter().find(|id| **id != first).unwrap();
    assert_eq!(on(&h, made), None);
    assert!(matches!(h.state().sheet, Sheet::Paper(id) if id == made), "the new sheet opens");
    // The Title Block tool on it: a title block no sheet type names, which makes one.
    shortcut(&mut h, "TB");
    press(&mut h, "Test Title Block: A3");
    press(&mut h, "OK");
    assert_eq!(on(&h, made).as_deref(), Some("Test Title Block: A3"));
    assert_eq!(field(&h, made, "type"), json!("A3"));
    assert_eq!(h.state().session.model.sheet_paper(made), Some(P2(420.0, 297.0)));
    // Selected, the title block's Type Selector shows its family and gives its sheet the sheet type of the one picked.
    let tb = h.state().session.model.title_block_on(made).map(|(id, _)| id).unwrap();
    h.state_mut().selection = vec![tb];
    h.run();
    assert!(h.query_by_label("Title Blocks (1)").is_some(), "Properties' heading");
    press(&mut h, "Type Selector");
    press(&mut h, "Test Title Block: A1");
    assert_eq!(on(&h, made).as_deref(), Some("Test Title Block: A1"));
    assert_eq!(field(&h, made, "type"), json!("A1"));
    assert_eq!(h.state().session.model.sheet_paper(made), Some(P2(841.0, 594.0)));
    // Edit Type on the sheet: its type's Title Block, changed for every sheet of it.
    h.state_mut().selection.clear();
    h.run();
    press(&mut h, "Edit Type");
    choose(&mut h, "Title Block", "Test Title Block: A4 Portrait");
    press(&mut h, "OK");
    for sheet in [first, made] {
        assert_eq!(on(&h, sheet).as_deref(), Some("Test Title Block: A4 Portrait"));
        assert_eq!(h.state().session.model.sheet_paper(sheet), Some(P2(210.0, 297.0)));
    }
}

#[test]
fn project_parameters_for_sheets_and_title_blocks_are_filled_in_properties_and_lettered_by_a_loaded_title_block() {
    // The parameters made in the project first, for Sheets, Title Blocks and the project's information.
    let mut h = app(r#"parameter {"name": "Drawn By", "kind": "text", "categories": ["sheet"]}
           parameter {"name": "Checked By", "kind": "text", "categories": ["titleblock"]}
           parameter {"name": "Contract", "kind": "text", "categories": ["project"]}"#);
    // The same in a title block family, each in a label, saved to its file.
    let mut maker = bimcraft_core::engine::Session::new();
    let label = |at: f64, name: &str| json!({"text": {"at": [10, at], "height": 3, "value": "", "parts": [{"parameter": name}]}});
    maker
        .execute(
            "family",
            &json!({
                "name": "Office", "category": "title_block", "types": {"A3": {}},
                "parameters": [
                    {"name": "Sheet Width", "kind": "length", "value": 420}, {"name": "Sheet Height", "kind": "length", "value": 297},
                    {"name": "Drawn By", "kind": "text", "instance": true}, {"name": "Checked By", "kind": "text", "instance": true},
                    {"name": "Contract", "kind": "text", "instance": true},
                ],
                "symbols": [
                    {"line": [[5, 5], ["Sheet Width - 5", 5], ["Sheet Width - 5", "Sheet Height - 5"], [5, "Sheet Height - 5"], [5, 5]]},
                    label(10.0, "Drawn By"), label(20.0, "Checked By"), label(30.0, "Contract"), label(40.0, "Sheet Number"),
                ],
            }),
        )
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Office.bimf");
    maker.execute("family", &json!({"name": "Office", "save": path.to_string_lossy()})).unwrap();
    // Loaded into the project, and put on a new sheet.
    h.state_mut().load_family_file(&path);
    h.run();
    assert!(h.state().session.model.families["Office"].is_title_block());
    press(&mut h, "View");
    press(&mut h, "Sheet");
    press(&mut h, "Office: A3");
    press(&mut h, "OK");
    let sheet = ids(&h, "sheet")[0];
    assert_eq!(on(&h, sheet).as_deref(), Some("Office: A3"));
    // The sheet's Properties: its parameter for sheets, typed.
    type_into(&mut h, "Drawn By", "J. Santa");
    key(&mut h, Key::Enter);
    assert_eq!(h.state().session.model.sheet(sheet).unwrap().params.get("Drawn By"), Some(&json!("J. Santa")));
    // The title block selected: its parameter for title blocks, typed; the one for sheets isn't its own to type.
    let tb = h.state().session.model.title_block_on(sheet).map(|(id, _)| id).unwrap();
    h.state_mut().selection = vec![tb];
    h.run();
    // Properties names it a title block, not an annotation.
    assert!(h.query_by_label("Title Blocks (1)").is_some(), "Properties' heading");
    assert!(h.query_by_label("Annotations (1)").is_none());
    assert!(h.query_by_role_and_label(Role::TextInput, "Drawn By").is_none(), "the sheet's, set on the sheet");
    type_into(&mut h, "Checked By", "A. Bell");
    key(&mut h, Key::Enter);
    // The project's, in its information.
    h.state_mut().run("project_info", json!({"params": {"Contract": "C-42"}}));
    let said = lettered(&h, sheet);
    for want in ["J. Santa", "A. Bell", "C-42", "A101"] {
        assert!(said.iter().any(|t| t == want), "{want}: {said:?}");
    }
    // Changed again on the sheet, the label follows.
    h.state_mut().selection.clear();
    h.run();
    type_into(&mut h, "Drawn By", "K. Lee");
    key(&mut h, Key::Enter);
    assert!(lettered(&h, sheet).iter().any(|t| t == "K. Lee"), "{:?}", lettered(&h, sheet));
}

/// A sheet made as an A3 whose title block is then an A1: the window's paper is the A1 the title block draws.
#[test]
fn the_paper_on_screen_is_the_title_blocks() {
    let mut h = app(&format!(
        "{}\nsheet {{\"number\": \"S1\", \"title_block\": \"Test Title Block: A1\"}}\n\
         sheet {{\"number\": \"S2\", \"title_block\": \"Test Title Block: A3\"}}\n\
         title_block {{\"sheet\": \"S2\", \"type\": \"Test Title Block: A1\"}}",
        title_block_family()
    ));
    let sheet = h.state().session.model.sheet_numbered("S2").unwrap();
    h.state_mut().open_sheet(Sheet::Paper(sheet));
    h.run();
    let (low, high) = (h.state().screen(P2(0.0, 0.0)), h.state().screen(P2(841.0, 594.0)));
    let window = h.ctx.content_rect();
    assert!(window.contains(low) && window.contains(high), "all of the A1 is in the view: {low:?} to {high:?} in {window:?}");
}
