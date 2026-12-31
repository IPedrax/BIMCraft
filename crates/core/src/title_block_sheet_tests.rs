//! Sheets, sheet types and their title blocks: a sheet's title block is its sheet type's, a type of a title block family
//! placed on it at its paper's origin, and its paper that title block type's; no title block is built in, so a model
//! starts with the sheet type of none, and the empty project `new` makes with the BIMCraft title block loaded. Labels read the sheet's built-in parameters (Sheet Number, Sheet Name, Scale,
//! Created By, Approved By, Revision, Date), the project's information and the project parameters for sheets, of instance
//! or type scope. Scale is the views' (schedules and legends left out), "As Indicated" for several, or its Scale Override.

use serde_json::{Value, json};

use crate::engine::Session;
use crate::family::Category;
use crate::geom::P2;
use crate::model::Element;

fn run(s: &mut Session, id: &str, p: Value) -> Value {
    s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"))
}

/// The title block family the tests load, `Test Title Block`: types A3, A1 and A4 Portrait, a border, its drawing area 10 mm
/// in, and labels of the sheet's and the project's built-in parameters.
pub(crate) fn load_title_block(s: &mut Session) {
    let f: Value = serde_json::from_str(include_str!("../tests/fixtures/title_block.json")).unwrap();
    run(s, "family", f);
}

/// What the title block on sheet `sheet` letters, label by label.
fn lettered(s: &Session, sheet: u64) -> Vec<String> {
    crate::family::title_block::lettered(&s.model, sheet).unwrap_or_else(|e| panic!("{e}"))
}

/// The title block placed on sheet `sheet`: its family and type.
fn placed(s: &Session, sheet: u64) -> Option<(String, String)> {
    s.model.title_block_on(sheet).map(|(_, a)| (a.family.clone(), a.type_name.clone()))
}

fn sheet_type(s: &Session, sheet: u64) -> String {
    s.model.sheet(sheet).unwrap().type_name.clone()
}

#[test]
fn a_new_project_has_no_title_block_and_its_sheets_are_on_the_standards_paper() {
    let mut s = Session::new();
    assert!(!s.model.families.values().any(|f| f.category == Category::TitleBlock), "no title block is built in");
    assert_eq!(s.model.types.sheet.len(), 1);
    let r = run(&mut s, "sheet", json!({"number": "A101", "name": "Plans"}));
    let sheet = r["id"].as_u64().unwrap();
    assert_eq!(placed(&s, sheet), None);
    assert_eq!(r["title_block"], Value::Null);
    assert_eq!(sheet_type(&s, sheet), crate::model::SHEET_TYPE);
    assert_eq!(s.model.sheet_paper(sheet), Some(P2(420.0, 297.0)));
    assert!(!s.model.families.values().any(|f| f.category == Category::TitleBlock), "and none is made for it");
}

/// The empty project `new` makes (New Project > Empty Project) has the BIMCraft title block, A3, as its sheet type of
/// that name, which a new sheet takes: on its paper, lettering the sheet's and the project's information.
#[test]
fn an_empty_project_from_new_puts_the_bimcraft_title_block_on_its_sheets() {
    let mut s = Session::new();
    run(&mut s, "new", json!({}));
    let tb = &s.model.families[crate::commands::STARTER_TITLE_BLOCK];
    assert_eq!(tb.category, Category::TitleBlock);
    let types: Vec<&String> = s.model.types.sheet.keys().collect();
    assert_eq!(types, ["A3", crate::model::SHEET_TYPE], "its sheet type, and the one of none");
    run(
        &mut s,
        "project_info",
        json!({"name": "Riverside", "number": "2026-07", "client": "ACME", "address": "1 Quay St", "building": "Block B"}),
    );
    let r = run(&mut s, "sheet", json!({"number": "A101", "name": "Plans", "created_by": "J. Santa", "revision": "R2"}));
    let sheet = r["id"].as_u64().unwrap();
    assert_eq!(sheet_type(&s, sheet), "A3");
    assert_eq!(placed(&s, sheet), Some((crate::commands::STARTER_TITLE_BLOCK.into(), "A3".into())));
    assert_eq!(s.model.sheet_paper(sheet), Some(P2(420.0, 297.0)));
    let said = lettered(&s, sheet);
    for want in ["Plans", "2026-07-A101", "ACME", "Riverside", "1 Quay St", "Block B", "J. Santa", "R2"] {
        assert!(said.iter().any(|t| t.contains(want)), "{want}: {said:?}");
    }
    // As a new project in another language and as a file.
    run(&mut s, "new", json!({"language": "pt"}));
    assert!(s.model.families.contains_key(crate::commands::STARTER_TITLE_BLOCK));
    let dir = std::env::temp_dir().join(format!("bimcraft-new-tb-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    run(&mut s, "new", json!({"file": dir.join("p.bimc").to_string_lossy(), "discard_current": true}));
    assert_eq!(s.model.types.sheet.keys().next().map(String::as_str), Some("A3"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_sheets_paper_and_title_block_are_its_types_and_have_no_size_of_their_own() {
    let mut s = Session::new();
    load_title_block(&mut s);
    run(&mut s, "type", json!({"category": "sheet", "name": "Big", "title_block": "Test Title Block: A1"}));
    let sheet = run(&mut s, "sheet", json!({"type": "Big"}))["id"].as_u64().unwrap();
    assert_eq!(placed(&s, sheet), Some(("Test Title Block".into(), "A1".into())));
    assert_eq!(s.model.sheet_paper(sheet), Some(P2(841.0, 594.0)));
    // Size and orientation aren't a sheet's.
    for p in [json!({"size": "A1"}), json!({"orientation": "portrait"})] {
        let e = s.execute("sheet", &p).unwrap_err();
        assert!(e.contains("title block"), "{e}");
        let e = s.execute("modify", &json!({"ids": [sheet], "params": {}, "size": "A2"})).unwrap_err();
        assert!(e.contains("title block"), "{e}");
    }
    // Another type of the sheet's: another title block and paper.
    run(&mut s, "type", json!({"category": "sheet", "name": "Tall", "title_block": "Test Title Block: A4 Portrait"}));
    run(&mut s, "modify", json!({"ids": [sheet], "type": "Tall"}));
    assert_eq!(placed(&s, sheet), Some(("Test Title Block".into(), "A4 Portrait".into())));
    assert_eq!(s.model.sheet_paper(sheet), Some(P2(210.0, 297.0)));
    assert_eq!(s.model.elements.values().filter(|e| matches!(e, Element::Annotation(_))).count(), 1, "one title block a sheet");
    // The type's title block changed: every sheet of the type follows.
    let other = run(&mut s, "sheet", json!({"type": "Tall"}))["id"].as_u64().unwrap();
    run(&mut s, "type", json!({"category": "sheet", "name": "Tall", "title_block": "Test Title Block: A3"}));
    for id in [sheet, other] {
        assert_eq!(placed(&s, id), Some(("Test Title Block".into(), "A3".into())));
    }
    // And to none: they have none.
    run(&mut s, "type", json!({"category": "sheet", "name": "Tall", "title_block": "none"}));
    assert_eq!(placed(&s, sheet), None);
    assert_eq!(placed(&s, other), None);
    // Undo puts it back.
    run(&mut s, "undo", json!({}));
    assert_eq!(placed(&s, sheet), Some(("Test Title Block".into(), "A3".into())));
}

#[test]
fn a_title_block_given_to_a_sheet_is_a_sheet_type_found_or_made_for_it() {
    let mut s = Session::new();
    load_title_block(&mut s);
    let a = run(&mut s, "sheet", json!({"title_block": "Test Title Block: A1"}));
    assert_eq!(a["type"], "A1", "named after the title block's type");
    assert_eq!(a["title_block"], "Test Title Block: A1");
    let b = run(&mut s, "sheet", json!({"title_block": "Test Title Block: A1"}));
    assert_eq!(b["type"], "A1", "the one made before");
    // The family alone: its type of the standard's paper.
    let c = run(&mut s, "sheet", json!({"title_block": "Test Title Block"}));
    assert_eq!(c["title_block"], "Test Title Block: A3");
    // With none given, the first sheet type with a title block.
    let d = run(&mut s, "sheet", json!({}));
    assert_eq!(d["type"], "A1");
    // `title_block` on a sheet changes its type.
    let sheet = d["id"].as_u64().unwrap();
    let r = run(&mut s, "title_block", json!({"sheet": sheet, "type": "none"}));
    assert_eq!(r["type"], crate::model::SHEET_TYPE);
    assert_eq!(placed(&s, sheet), None);
    let r = run(&mut s, "title_block", json!({"sheet": sheet, "type": "Test Title Block: A4 Portrait"}));
    assert_eq!(r["type"], "A4 Portrait");
    assert_eq!(s.model.sheet_paper(sheet), Some(P2(210.0, 297.0)));
    // A title block's own type isn't changed on its own: it is its sheet type's.
    let tb = s.model.title_block_on(sheet).unwrap().0;
    let e = s.execute("modify", &json!({"ids": [tb], "type": "A1"})).map(|_| placed(&s, sheet));
    assert!(e.is_err() || e == Ok(Some(("Test Title Block".into(), "A4 Portrait".into()))), "{e:?}");
    // Nor is a family or type that isn't a title block's taken.
    assert!(s.execute("type", &json!({"category": "sheet", "name": "X", "title_block": "Nothing: A1"})).is_err());
    assert!(s.execute("type", &json!({"category": "sheet", "name": "X", "title_block": "Test Title Block: B9"})).is_err());
}

#[test]
fn a_title_block_family_used_by_a_sheet_type_is_not_deleted_from_under_it() {
    let mut s = Session::new();
    load_title_block(&mut s);
    let sheet = run(&mut s, "sheet", json!({"title_block": "Test Title Block: A3"}))["id"].as_u64().unwrap();
    // Deleting it either is refused or takes the title block off the sheet type with it: never a sheet type naming nothing.
    let gone = s.execute("delete_type", &json!({"family": "Test Title Block"}));
    if gone.is_ok() {
        assert_eq!(placed(&s, sheet), None);
    }
    s.model.check().unwrap();
}

#[test]
fn the_built_in_sheet_parameters_are_lettered_and_scheduled() {
    let mut s = Session::new();
    load_title_block(&mut s);
    run(&mut s, "project_info", json!({"client": "ACME", "number": "2026-07"}));
    let sheet = run(
        &mut s,
        "sheet",
        json!({"number": "S-7", "name": "Sections", "title_block": "Test Title Block: A3", "created_by": "J. Santa",
            "approved_by": "A. Bell", "revision": "C", "date": "2026-12-14"}),
    )["id"]
        .as_u64()
        .unwrap();
    let said = lettered(&s, sheet);
    for want in ["S-7", "Sections", "J. Santa", "A. Bell", "C", "2026-12-14", "ACME", "2026-07"] {
        assert!(said.iter().any(|t| t == want), "{want}: {said:?}");
    }
    run(&mut s, "modify", json!({"ids": [sheet], "approved_by": "K. Lee", "revision": "D"}));
    let said = lettered(&s, sheet);
    assert!(said.iter().any(|t| t == "K. Lee") && said.iter().any(|t| t == "D"), "{said:?}");
    // In a sheet list, as any field.
    let sched = run(
        &mut s,
        "schedule",
        json!({"category": "sheet", "fields": ["Number", "Scale", "Created By", "Approved By", "Revision", "Date", "Title Block"]}),
    );
    let text = sched.to_string();
    for want in ["S-7", "J. Santa", "K. Lee", "2026-12-14", "Test Title Block: A3"] {
        assert!(text.contains(want), "{want}: {text}");
    }
    // Its title block is read only: its sheet type's, changed with the type.
    let e = s.execute("modify", &json!({"ids": [sheet], "title_block": "Test Title Block: A1"})).unwrap_err();
    assert!(e.contains("sheet type"), "{e}");
}

#[test]
fn scale_is_the_views_as_indicated_for_several_and_the_override_when_given() {
    let mut s = Session::new();
    run(&mut s, "wall", json!({"points": [[0, 0], [8000, 0], [8000, 6000]]}));
    let sheet = run(&mut s, "sheet", json!({}))["id"].as_u64().unwrap();
    let scale = |s: &Session| crate::sheet::scale_text(&s.model, sheet);
    assert_eq!(scale(&s), "", "no view, no scale");
    run(&mut s, "place", json!({"sheet": sheet, "view": "Level 1", "scale": 100}));
    assert_eq!(scale(&s), s.model.units.scale(100.0));
    // A schedule on it has no scale: left out.
    let sched = run(&mut s, "schedule", json!({"name": "Walls", "category": "wall"}))["id"].as_u64().unwrap();
    run(&mut s, "place", json!({"sheet": sheet, "view": sched, "at": [300, 200]}));
    assert_eq!(scale(&s), s.model.units.scale(100.0), "schedules are left out");
    // Two views of different scales.
    let section = run(&mut s, "section", json!({"start": [-1000, 3000], "end": [9000, 3000]}))["id"].as_u64().unwrap();
    run(&mut s, "place", json!({"sheet": sheet, "view": section, "scale": 50, "at": [300, 100]}));
    assert_eq!(scale(&s).to_lowercase(), "as indicated");
    // The override says what it says.
    run(&mut s, "modify", json!({"ids": [sheet], "scale_override": "1 : 100 / 1 : 50"}));
    assert_eq!(scale(&s), "1 : 100 / 1 : 50");
    let json = crate::commands::element_json(&s.model, sheet);
    assert_eq!(json["scale"], "1 : 100 / 1 : 50", "{json}");
    // Scale itself isn't typed.
    assert!(s.execute("modify", &json!({"ids": [sheet], "scale": "1 : 1"})).is_err());
}

#[test]
fn sheet_type_parameters_are_lettered_from_the_sheets_type() {
    let mut s = Session::new();
    load_title_block(&mut s);
    run(&mut s, "parameter", json!({"name": "Discipline", "kind": "text", "categories": ["sheet"], "scope": "type"}));
    run(&mut s, "parameter", json!({"name": "Drawn By", "kind": "text", "categories": ["sheet"]}));
    let mut f: Value = serde_json::from_str(include_str!("../tests/fixtures/title_block.json")).unwrap();
    f["name"] = json!("Office");
    // A project parameter a label shows is the family's too, as Revit's shared parameters are.
    let more = [json!({"name": "Discipline", "kind": "text"}), json!({"name": "Drawn By", "kind": "text", "instance": true})];
    f["parameters"].as_array_mut().unwrap().extend(more);
    let label = |at: f64, name: &str| json!({"text": {"at": [20, at], "height": 3, "value": "", "parts": [{"parameter": name}]}});
    f["symbols"].as_array_mut().unwrap().extend([label(100.0, "Discipline"), label(110.0, "Drawn By")]);
    run(&mut s, "family", f);
    run(&mut s, "type", json!({"category": "sheet", "name": "Architecture", "title_block": "Office: A3"}));
    run(&mut s, "type", json!({"category": "sheet", "name": "Structure", "title_block": "Office: A3"}));
    run(&mut s, "type_parameter", json!({"category": "sheet", "type": "Architecture", "values": {"Discipline": "ARCH"}}));
    let sheet = run(&mut s, "sheet", json!({"type": "Architecture", "params": {"Drawn By": "JS"}}))["id"].as_u64().unwrap();
    let said = lettered(&s, sheet);
    assert!(said.iter().any(|t| t == "ARCH") && said.iter().any(|t| t == "JS"), "{said:?}");
    run(&mut s, "modify", json!({"ids": [sheet], "type": "Structure"}));
    assert!(!lettered(&s, sheet).iter().any(|t| t == "ARCH"), "the other type has no value");
}

#[test]
fn the_title_block_template_is_an_empty_paper_with_a_drawing_area_10_mm_in() {
    let s = Session::new();
    let f = crate::family::title_block::starter(&s.model).unwrap();
    assert!(f.symbols.is_empty(), "nothing drawn on it");
    let t = f.types.keys().next().unwrap().clone();
    let paper = f.paper(&t).unwrap();
    assert_eq!(f.drawing_area_of(&t).unwrap(), Some([P2(10.0, 10.0), P2(paper.0 - 10.0, paper.1 - 10.0)]));
    // Every type's, as its paper changes.
    let mut g = f.clone();
    let mut values = g.types[&t].clone();
    values.insert("Sheet Width".into(), json!(841));
    values.insert("Sheet Height".into(), json!(594));
    g.types.insert("A1".into(), values);
    assert_eq!(g.drawing_area_of("A1").unwrap(), Some([P2(10.0, 10.0), P2(831.0, 584.0)]));
}

#[test]
fn a_project_of_22_gets_a_sheet_type_for_each_title_block_its_sheets_have() {
    a_sheet_type_for_each_title_block(22);
}

/// Routing's own builds, before the list of revisions, marked their files 30 to 37 and held sheets as 22 did.
#[test]
fn a_project_of_routings_own_builds_gets_its_sheet_types_too() {
    for format in [30, 36, 37] {
        a_sheet_type_for_each_title_block(format);
    }
}

fn a_sheet_type_for_each_title_block(format: u32) {
    let mut s = Session::new();
    load_title_block(&mut s);
    run(&mut s, "sheet", json!({"number": "A1", "title_block": "Test Title Block: A1"}));
    run(&mut s, "sheet", json!({"number": "A2", "title_block": "Test Title Block: A1"}));
    run(&mut s, "sheet", json!({"number": "A3", "title_block": "none"}));
    let mut file: Value = serde_json::from_str(&s.model.to_json().unwrap()).unwrap();
    // As 22 wrote it: no sheet types, a sheet's paper its own.
    file["format"] = json!(format);
    file.as_object_mut().unwrap().remove("revision_numberings");
    file["types"].as_object_mut().unwrap().remove("sheet");
    for e in file["elements"].as_object_mut().unwrap().values_mut().filter(|e| e["category"] == "sheet") {
        let o = e.as_object_mut().unwrap();
        o.remove("type");
        o.insert("size".into(), json!("A2"));
        o.insert("orientation".into(), json!("portrait"));
    }
    let (m, left_out) = crate::model::Model::read(&file.to_string()).unwrap();
    assert!(left_out.is_empty(), "{left_out:?}");
    let mut s = Session::new();
    s.model = std::sync::Arc::new(m);
    s.model.check().unwrap();
    let by_number = |n: &str| s.model.sheet_numbered(n).unwrap();
    assert_eq!(sheet_type(&s, by_number("A1")), "A1");
    assert_eq!(sheet_type(&s, by_number("A2")), "A1");
    assert_eq!(sheet_type(&s, by_number("A3")), crate::model::SHEET_TYPE);
    assert_eq!(placed(&s, by_number("A1")), Some(("Test Title Block".into(), "A1".into())));
    // The elements' alone: a cable tray's bend has an orientation of its own.
    let again: Value = serde_json::from_str(&s.model.to_json().unwrap()).unwrap();
    assert!(!again["elements"].to_string().contains("\"orientation\""), "a sheet's paper is never written");
}

#[test]
fn an_old_projects_title_blocks_are_left_out() {
    let mut s = Session::new();
    run(&mut s, "sheet", json!({"number": "A1", "name": "Ground"}));
    let mut file: Value = serde_json::from_str(&s.model.to_json().unwrap()).unwrap();
    // As FORMAT 21 wrote it: the sheets naming a title block of the project's.
    file["format"] = json!(21);
    file["types"].as_object_mut().unwrap().remove("sheet");
    let elements = file["elements"].as_object_mut().unwrap();
    let sheet_key = elements.iter().find(|(_, e)| e["category"] == "sheet").map(|(k, _)| k.clone()).unwrap();
    elements[&sheet_key].as_object_mut().unwrap().remove("type");
    elements[&sheet_key]["size"] = json!("A3");
    elements[&sheet_key]["title_block"] = json!("Stamp");
    elements[&sheet_key]["fields"] = json!({"DRAWN": "JS"});
    file["title_blocks"] = json!({"Stamp": {
        "width": 100, "height": 30, "sizes": ["A3"],
        "texts": [{"at": [5, 20], "text": "{SHEET_NUMBER}", "size": 5}],
        "fields": [{"key": "DRAWN", "scope": "sheet", "label": "Drawn"}],
    }});
    file["title_values"] = json!({"STAGE": "P"});
    let (m, _) = crate::model::Model::read(&file.to_string()).unwrap();
    m.check().unwrap();
    let sheet = m.sheet_numbered("A1").unwrap();
    assert!(m.title_block_on(sheet).is_none());
    assert_eq!(m.sheet(sheet).unwrap().type_name, crate::model::SHEET_TYPE);
    let again = m.to_json().unwrap();
    assert!(!again.contains("\"title_blocks\"") && !again.contains("Stamp"), "{again}");
}

/// A sheet with the test title block, to look at: run with `BIMCRAFT_SHEET_DUMP` a folder.
#[test]
fn a_sheet_with_a_title_block_to_look_at() {
    let Ok(folder) = std::env::var("BIMCRAFT_SHEET_DUMP") else { return };
    let mut s = Session::new();
    load_title_block(&mut s);
    run(&mut s, "project_info", json!({"number": "2026-014", "client": "Ana Lima"}));
    run(&mut s, "wall", json!({"points": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]], "closed": true}));
    let sheet = run(
        &mut s,
        "sheet",
        json!({"number": "A101", "name": "Ground Floor", "created_by": "JS", "title_block": "Test Title Block"}),
    )["id"]
        .as_u64()
        .unwrap();
    run(&mut s, "place", json!({"sheet": "A101", "view": "Level 1", "scale": 100}));
    let d = crate::sheet::draw(&s.model, sheet).unwrap();
    std::fs::write(std::path::Path::new(&folder).join("sheet.png"), crate::render::png(&d).unwrap()).unwrap();
}
