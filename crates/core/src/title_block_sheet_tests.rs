//! Sheets use title block families (stage 2 of `docs/titleblock-families-plan.md`): a title block family placed on a sheet at
//! its paper's origin, the sheet's paper its type's; the Default Title Block a project gets; `title_block` placing, changing
//! and taking one off; labels reading the sheet, the project's information and the project parameters for Sheets and Title
//! Blocks; and an old project's title blocks turned into families as it is read.

use serde_json::{Value, json};

use crate::engine::Session;
use crate::family::Category;
use crate::geom::P2;
use crate::model::Element;

fn run(s: &mut Session, id: &str, p: Value) -> Value {
    s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"))
}

/// What the title block on sheet `sheet` letters, label by label.
fn lettered(s: &Session, sheet: u64) -> Vec<String> {
    crate::family::title_block::lettered(&s.model, sheet).unwrap_or_else(|e| panic!("{e}"))
}

/// The title block placed on sheet `sheet`: its family and type.
fn placed(s: &Session, sheet: u64) -> Option<(String, String)> {
    s.model.title_block_on(sheet).map(|(_, a)| (a.family.clone(), a.type_name.clone()))
}

#[test]
fn a_new_sheet_has_the_default_title_block_on_it_and_its_paper_is_the_types() {
    let mut s = Session::new();
    let r = run(&mut s, "sheet", json!({"number": "A101", "name": "Plans"}));
    let sheet = r["id"].as_u64().unwrap();
    let (family, ty) = placed(&s, sheet).expect("a title block on it");
    let f = &s.model.families[&family];
    assert_eq!(f.category, Category::TitleBlock);
    assert_eq!(ty, "A3");
    assert_eq!(s.model.sheet_paper(sheet), Some(P2(420.0, 297.0)));
    assert_eq!(r["title_block"], json!(format!("{family}: {ty}")), "the reply says which");
    // Its labels say the sheet's number and name and the project's.
    let said = lettered(&s, sheet);
    assert!(said.iter().any(|t| t == "A101"), "{said:?}");
    assert!(said.iter().any(|t| t.contains("PLANS") || t.contains("Plans")), "{said:?}");
    // A second sheet takes the same family.
    let other = run(&mut s, "sheet", json!({}))["id"].as_u64().unwrap();
    assert_eq!(placed(&s, other).map(|(f, _)| f), Some(family));
    assert_eq!(s.model.families.values().filter(|f| f.category == Category::TitleBlock).count(), 1);
}

#[test]
fn a_sheet_of_another_size_takes_the_type_of_that_paper_made_when_there_is_none() {
    let mut s = Session::new();
    let a1 = run(&mut s, "sheet", json!({"size": "A1"}))["id"].as_u64().unwrap();
    let (family, ty) = placed(&s, a1).unwrap();
    assert_eq!(ty, "A1");
    assert_eq!(s.model.sheet_paper(a1), Some(P2(841.0, 594.0)));
    let tall = run(&mut s, "sheet", json!({"size": "A1", "orientation": "portrait"}))["id"].as_u64().unwrap();
    assert_eq!(s.model.sheet_paper(tall), Some(P2(594.0, 841.0)));
    let again = run(&mut s, "sheet", json!({"size": "A1"}))["id"].as_u64().unwrap();
    assert_eq!(placed(&s, again), Some((family.clone(), "A1".into())), "the type made before");
    assert_eq!(s.model.families[&family].types.len(), 3, "A3, A1 and the A1 standing up");
}

#[test]
fn a_sheet_with_no_title_block_keeps_its_own_paper() {
    let mut s = Session::new();
    let sheet = run(&mut s, "sheet", json!({"title_block": "none", "size": "A2"}))["id"].as_u64().unwrap();
    assert_eq!(placed(&s, sheet), None);
    assert_eq!(s.model.sheet_paper(sheet), Some(P2(594.0, 420.0)));
    assert!(lettered(&s, sheet).is_empty());
}

#[test]
fn title_block_places_one_changes_its_type_and_takes_it_off() {
    let mut s = Session::new();
    let sheet = run(&mut s, "sheet", json!({"title_block": false}))["id"].as_u64().unwrap();
    run(&mut s, "sheet", json!({"size": "A1"}));
    let (family, _) =
        s.model.families.iter().find(|(_, f)| f.category == Category::TitleBlock).map(|(n, f)| (n.clone(), f.clone())).unwrap();
    let r = run(&mut s, "title_block", json!({"sheet": sheet, "type": format!("{family}: A1")}));
    let id = r["id"].as_u64().unwrap();
    assert_eq!(s.model.sheet_paper(sheet), Some(P2(841.0, 594.0)));
    // Placed again, the one it has changes its type: a sheet has one.
    run(&mut s, "title_block", json!({"sheet": sheet, "type": format!("{family}: A3")}));
    assert_eq!(s.model.title_block_on(sheet).map(|(i, _)| i), Some(id));
    assert_eq!(s.model.sheet_paper(sheet), Some(P2(420.0, 297.0)));
    // It can't be moved off the paper's origin, nor a second put beside it.
    let e = s.execute("move", &json!({"ids": [id], "by": [10, 0]})).unwrap_err();
    assert!(e.contains("title block"), "{e}");
    let e = s.execute("annotation", &json!({"family": family, "sheet": sheet, "at": [0, 0]})).unwrap_err();
    assert!(e.contains("title_block") || e.contains("title block"), "{e}");
    run(&mut s, "title_block", json!({"sheet": sheet, "type": "none"}));
    assert_eq!(placed(&s, sheet), None);
}

#[test]
fn project_parameters_for_sheets_and_title_blocks_are_lettered_by_the_labels_that_name_them() {
    let mut s = Session::new();
    // Made in the project first.
    run(&mut s, "parameter", json!({"name": "Drawn By", "kind": "text", "categories": ["sheet"]}));
    run(&mut s, "parameter", json!({"name": "Checked By", "kind": "text", "categories": ["titleblock"]}));
    run(&mut s, "parameter", json!({"name": "Contract", "kind": "text", "categories": ["project"]}));
    // The same in a title block, each in a label, with the sheet's number.
    let label = |at: f64, name: &str| json!({"text": {"at": [10, at], "height": 3, "value": "", "parts": [{"parameter": name}]}});
    run(
        &mut s,
        "family",
        json!({
            "name": "Office", "category": "title_block", "types": {"A3": {}},
            "parameters": [
                {"name": "Sheet Width", "kind": "length", "value": 420}, {"name": "Sheet Height", "kind": "length", "value": 297},
                {"name": "Drawn By", "kind": "text", "instance": true}, {"name": "Checked By", "kind": "text", "instance": true},
                {"name": "Contract", "kind": "text", "instance": true},
            ],
            "symbols": [label(10.0, "Drawn By"), label(20.0, "Checked By"), label(30.0, "Contract"), label(40.0, "Sheet Number")],
        }),
    );
    let sheet = run(&mut s, "sheet", json!({"number": "S-7", "title_block": "Office: A3"}))["id"].as_u64().unwrap();
    let tb = s.model.title_block_on(sheet).map(|(id, _)| id).unwrap();
    // Their values changed where each is: the sheet's, the title block's, the project's.
    run(&mut s, "modify", json!({"ids": [sheet], "params": {"Drawn By": "J. Santa"}}));
    run(&mut s, "modify", json!({"ids": [tb], "params": {"Checked By": "A. Bell"}}));
    run(&mut s, "project_info", json!({"params": {"Contract": "C-42"}}));
    let said = lettered(&s, sheet);
    for want in ["J. Santa", "A. Bell", "C-42", "S-7"] {
        assert!(said.iter().any(|t| t == want), "{want}: {said:?}");
    }
    // Changed again, the label follows.
    run(&mut s, "modify", json!({"ids": [sheet], "params": {"Drawn By": "K. Lee"}}));
    assert!(lettered(&s, sheet).iter().any(|t| t == "K. Lee"));
    // A title block's own parameter for sheets is the sheet's: its value isn't the title block's to set.
    let e = s.execute("modify", &json!({"ids": [tb], "params": {"Drawn By": "X"}})).unwrap_err();
    assert!(e.contains("sheet"), "{e}");
}

#[test]
fn an_old_projects_title_blocks_become_families_placed_on_its_sheets() {
    let mut s = Session::new();
    run(&mut s, "sheet", json!({"number": "A1", "name": "Ground"}));
    let mut file: Value = serde_json::from_str(&s.model.to_json().unwrap()).unwrap();
    // As FORMAT 21 wrote it: no title block family, the sheets naming a title block of the project's, or the built-in one.
    file["format"] = json!(21);
    let families = file["families"].as_object_mut().unwrap();
    families.clear();
    let elements = file["elements"].as_object_mut().unwrap();
    elements.retain(|_, e| e["category"] != "annotation");
    let sheet_key = elements.iter().find(|(_, e)| e["category"] == "sheet").map(|(k, _)| k.clone()).unwrap();
    elements[&sheet_key]["title_block"] = json!("Stamp");
    elements[&sheet_key]["fields"] = json!({"DRAWN": "JS"});
    file["title_blocks"] = json!({"Stamp": {
        "width": 100, "height": 30, "sizes": ["A3"],
        "lines": [{"points": [[0, 0], [100, 0], [100, 30], [0, 30]], "closed": true, "pen": 5}],
        "texts": [{"at": [5, 20], "text": "{SHEET_NUMBER}", "size": 5}, {"at": [5, 10], "text": "By {DRAWN}", "size": 3}],
        "fields": [{"key": "DRAWN", "scope": "sheet", "label": "Drawn"}],
    }});
    let (m, _) = crate::model::Model::read(&file.to_string()).unwrap();
    let mut s = Session::new();
    s.model = std::sync::Arc::new(m);
    let sheet = s.model.elements.iter().find_map(|(id, e)| matches!(e, Element::Sheet(_)).then_some(*id)).unwrap();
    assert_eq!(placed(&s, sheet).map(|(f, _)| f), Some("Stamp".into()));
    assert_eq!(s.model.families["Stamp"].category, Category::TitleBlock);
    let said = lettered(&s, sheet);
    assert!(said.iter().any(|t| t == "A1"), "{said:?}");
    assert!(said.iter().any(|t| t == "By JS"), "the sheet's field, now the title block's: {said:?}");
    // Written again, it holds no old title block.
    let again = s.model.to_json().unwrap();
    assert!(!again.contains("\"title_blocks\""));
}

/// A sheet with the Default Title Block, to look at: run with `BIMCRAFT_SHEET_DUMP` a folder.
#[test]
fn a_sheet_with_the_default_title_block_to_look_at() {
    let Ok(folder) = std::env::var("BIMCRAFT_SHEET_DUMP") else { return };
    let mut s = Session::new();
    run(&mut s, "project_info", json!({"number": "2026-014", "client": "Ana Lima", "status": "Permit", "issue_date": "2026-11-09"}));
    run(&mut s, "wall", json!({"points": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]], "closed": true}));
    let sheet = run(&mut s, "sheet", json!({"number": "A101", "name": "Ground Floor"}))["id"].as_u64().unwrap();
    run(&mut s, "place", json!({"sheet": "A101", "view": "Level 1", "scale": 100}));
    let d = crate::sheet::draw(&s.model, sheet).unwrap();
    std::fs::write(std::path::Path::new(&folder).join("sheet.png"), crate::render::png(&d).unwrap()).unwrap();
}

/// A sheet has one title block however a second comes: one copied from another sheet and pasted is refused as the command
/// runs, not when the saved project is next opened.
#[test]
fn a_title_block_pasted_onto_a_sheet_that_has_one_is_refused() {
    let mut s = Session::new();
    let one = run(&mut s, "sheet", json!({"number": "A101"}))["id"].as_u64().unwrap();
    let two = run(&mut s, "sheet", json!({"number": "A102"}))["id"].as_u64().unwrap();
    let title = s.model.title_block_on(one).map(|(id, _)| id).unwrap();
    run(&mut s, "copy_to_clipboard", json!({"ids": [title]}));
    let before = s.model.clone();
    let e = s.execute("paste", &json!({"mode": "current_view", "view": two})).unwrap_err();
    assert!(e.contains("sheet A102 has a title block already"), "{e}");
    assert_eq!(s.model, before, "and nothing is left of it");
    // Onto a sheet with none, it is that sheet's.
    let bare = run(&mut s, "sheet", json!({"number": "A103", "title_block": "none"}))["id"].as_u64().unwrap();
    run(&mut s, "paste", json!({"mode": "current_view", "view": bare}));
    assert_eq!(placed(&s, bare), placed(&s, one));
    assert_eq!(s.model.check(), Ok(()));
}
