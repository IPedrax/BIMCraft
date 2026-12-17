//! Starter title blocks, and the title block a sheet takes for its paper.

use serde_json::{Value, json};

use crate::engine::Session;
use crate::language::Language;
use crate::model::{Element, Id};
use crate::render::png;
use crate::sheet;
use crate::title_starters;

fn run(s: &mut Session, c: &str, p: Value) -> Value {
    s.execute(c, &p).unwrap_or_else(|e| panic!("{c} {p}: {e}"))
}

fn sheet_id(s: &Session, number: &str) -> Id {
    s.model.elements.iter().find_map(|(id, e)| matches!(e, Element::Sheet(sh) if sh.number == number).then_some(*id)).unwrap()
}

/// What sheet `number` draws, as the PNG of its page.
fn picture(s: &Session, number: &str) -> Vec<u8> {
    png(&sheet::draw(&s.model, sheet_id(s, number)).unwrap()).unwrap()
}

fn sheet_json(s: &mut Session, number: &str) -> Value {
    run(s, "elements", json!({"category": "sheet"}))["elements"].as_array().unwrap().iter().find(|e| e["number"] == number).unwrap().clone()
}

#[test]
fn every_starter_makes_a_title_block_family_of_a_type_for_each_of_its_papers() {
    let mut s = Session::new();
    let listed = run(&mut s, "title_block", json!({}));
    let names: Vec<String> = listed["starters"].as_array().unwrap().iter().map(|n| n.as_str().unwrap().to_string()).collect();
    assert_eq!(names.len(), 6, "{listed}");
    for name in &names {
        let made = run(&mut s, "title_block", json!({"starter": name}));
        assert_eq!(made["name"], json!(name));
        let f = &s.model.families[name];
        assert!(f.is_title_block(), "{name}");
        let papers = title_starters::make(name, Language::English).unwrap().sizes;
        assert_eq!(f.types.len(), papers.len(), "{name}: a type for each paper it is for: {made}");
        for t in f.types.keys() {
            assert!(f.paper(t).is_some(), "{name}: type {t} is a paper");
        }
    }
    // Each is in the project now, and a second of the same name is refused.
    let e = s.execute("title_block", &json!({"starter": names[0]})).unwrap_err();
    assert!(e.contains("already"), "{e}");
    let e = s.execute("title_block", &json!({"starter": "No such stamp"})).unwrap_err();
    assert!(e.contains("ISO 7200 A4-A3"), "the starters are named: {e}");
    let e = s.execute("title_block", &json!({"name": "X", "starter": names[0], "path": "x.dxf"})).unwrap_err();
    assert!(e.contains("not both"), "{e}");
}

#[test]
fn a_starter_is_made_in_the_projects_language_and_its_grid_fits_its_cells() {
    // The grids' rows each run as wide as the first, and no label is wider than its cell.
    for spec in super::SPECS {
        let across: Vec<f64> = spec.rows.iter().map(|r| r.1.iter().map(|c| c.w).sum::<f64>()).collect();
        assert!(across.iter().all(|w| (w - across[0]).abs() < 1e-9), "{}: the rows differ in width: {across:?}", spec.name);
        let (sx, k) = (spec.width / across[0], spec.k);
        for (_, cells) in spec.rows {
            for cell in *cells {
                let label = crate::titleblock::Text {
                    at: crate::geom::P2(0.0, 0.0),
                    text: cell.label.into(),
                    size: 1.8 * k,
                    angle: 0.0,
                    align: crate::titleblock::Align::Left,
                    color: None,
                    width_factor: 1.0,
                    wrap: None,
                };
                let wide = label.layout("Arial", cell.label).width;
                assert!(wide <= cell.w * sx - 3.0 * k, "{}: `{}` is {wide} mm in a cell {} mm wide", spec.name, cell.label, cell.w * sx);
            }
        }
    }
    let english = title_starters::make("NBR 16752 A4-A3", Language::English).unwrap();
    let portuguese = title_starters::make("nbr 16752 a4-a3 ", Language::Portuguese).unwrap();
    assert_eq!(english.texts.len(), portuguese.texts.len());
    assert!(english.texts.iter().any(|t| t.text == "Project"));
    assert!(portuguese.texts.iter().all(|t| t.text != "Project"), "a Portuguese project has its labels in Portuguese");
}

#[test]
fn a_sheet_given_a_starters_family_takes_its_type_of_its_paper() {
    let mut s = Session::new();
    run(&mut s, "sheet", json!({"number": "A101", "size": "A3"}));
    let default = picture(&s, "A101");
    run(&mut s, "title_block", json!({"starter": "ISO 7200 A4-A3"}));
    run(&mut s, "sheet", json!({"number": "A102", "size": "A3", "title_block": "ISO 7200 A4-A3"}));
    assert_eq!(sheet_json(&mut s, "A102")["title_block"], "ISO 7200 A4-A3: A3");
    assert_ne!(picture(&s, "A102"), default, "drawn with the starter's");
    run(&mut s, "sheet", json!({"number": "A103", "size": "A3", "title_block": "none"}));
    assert_eq!(sheet_json(&mut s, "A103")["title_block"], Value::Null);
    assert_ne!(picture(&s, "A103"), default, "the sheet with none draws no stamp");
    // Put on the first sheet in place of the one it has.
    run(&mut s, "title_block", json!({"sheet": "A101", "type": "ISO 7200 A4-A3: A3"}));
    assert_eq!(sheet_json(&mut s, "A101")["title_block"], "ISO 7200 A4-A3: A3");
    assert_ne!(picture(&s, "A101"), default);
}

#[test]
fn sizes_are_papers_each_a_type_once() {
    let mut s = Session::new();
    let made = run(&mut s, "title_block", json!({"name": "B", "sizes": ["a3", "A3", "iso a4"]}));
    assert_eq!(made["types"], json!(["A3", "A4"]), "{made}");
    let e = s.execute("title_block", &json!({"name": "C", "sizes": ["Z9"]})).unwrap_err();
    assert!(e.contains("isn't a paper size"), "{e}");
    let e = s.execute("title_block", &json!({"name": "C", "sizes": "A3"})).unwrap_err();
    assert!(e.contains("sizes"), "{e}");
}

#[test]
fn a_starters_family_is_kept_in_the_file_and_its_sheets_with_it() {
    let mut s = Session::new();
    run(&mut s, "title_block", json!({"starter": "ASME Y14.1 A-B"}));
    run(&mut s, "sheet", json!({"number": "A101", "size": "ANSI B", "title_block": "ASME Y14.1 A-B"}));
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("stamps.bimc");
    run(&mut s, "save", json!({"path": path}));
    let mut t = Session::new();
    let opened = run(&mut t, "open", json!({"path": path}));
    assert!(opened.get("left_out").is_none(), "{opened}");
    assert_eq!(t.model.families["ASME Y14.1 A-B"], s.model.families["ASME Y14.1 A-B"]);
    assert_eq!(sheet_json(&mut t, "A101")["title_block"], sheet_json(&mut s, "A101")["title_block"]);
}
