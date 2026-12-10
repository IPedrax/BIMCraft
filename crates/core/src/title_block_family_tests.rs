//! Title block families (stage 1 of `docs/titleblock-families-plan.md`): a family of category `title_block`, two-dimensional
//! as an annotation family is, whose types each carry a paper, its Sheet Size and Orientation, which Sheet Width and Sheet
//! Height are worked out from for its formulas and labels; a drawing area and folding marks; and the starter a new one
//! begins as, the active standard's border and title box drawn as lines that follow every paper.

use serde_json::{Value, json};

use crate::engine::Session;
use crate::family::title_block::{ORIENTATION, SHEET_HEIGHT, SHEET_SIZE, SHEET_WIDTH};
use crate::family::{Category, Family, Val};
use crate::geom::P2;

fn run(s: &mut Session, id: &str, p: Value) -> Value {
    s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"))
}

/// A title block family `Sheet` of `types` (each `{"Sheet Size": …, "Orientation": …}` over A3 Landscape), with `more` keys
/// over it.
fn title_block(types: Value, more: Value) -> Value {
    let mut p = json!({"name": "Sheet", "category": "title_block", "types": types,
        "parameters": [{"name": SHEET_SIZE, "kind": "text", "value": "A3"}, {"name": ORIENTATION, "kind": "text", "value": "Landscape"}]});
    if let (Some(o), Value::Object(more)) = (p.as_object_mut(), more) {
        o.extend(more);
    }
    p
}

fn number(v: &std::collections::BTreeMap<String, Val>, name: &str) -> f64 {
    match v.get(name) {
        Some(Val::Number(x)) => *x,
        other => panic!("{name}: {other:?}"),
    }
}

#[test]
fn each_type_of_a_title_block_is_a_paper_its_size_and_orientation_which_its_width_and_height_follow() {
    let mut s = Session::new();
    let types = json!({"A3": {}, "A1 Portrait": {SHEET_SIZE: "A1", ORIENTATION: "Portrait"}, "Roll": {SHEET_SIZE: "900 x 400"}});
    run(&mut s, "family", title_block(types, json!({})));
    let f = &s.model.families["Sheet"];
    assert_eq!(f.category, Category::TitleBlock);
    assert!(f.is_paper() && !f.is_annotation(), "two-dimensional on paper, and never placed as an annotation symbol");
    for (ty, paper) in [("A3", P2(420.0, 297.0)), ("A1 Portrait", P2(594.0, 841.0)), ("Roll", P2(900.0, 400.0))] {
        assert_eq!(f.paper(ty), Some(paper), "{ty}");
        let v = f.values(ty, &Default::default()).unwrap();
        assert_eq!((number(&v, SHEET_WIDTH), number(&v, SHEET_HEIGHT)), (paper.0, paper.1), "{ty}");
    }
    // Its frame in the Family Editor is its paper.
    let v = f.values("A1 Portrait", &Default::default()).unwrap();
    assert_eq!(crate::family::views::extents(f, &v), ([0.0, 0.0, 0.0], [594.0, 841.0, 0.0]));
}

#[test]
fn a_title_blocks_paper_is_checked_and_its_own_parameters_are_its_alone() {
    let mut s = Session::new();
    let refused = |s: &mut Session, p: Value| s.execute("family", &p).unwrap_err();
    let e = refused(&mut s, title_block(json!({"A9": {SHEET_SIZE: "A9"}}), json!({})));
    assert!(e.contains("A9") && e.contains("A3") && e.contains("width x height"), "a paper it isn't, with those there are: {e}");
    let e = refused(&mut s, title_block(json!({"A3": {ORIENTATION: "Sideways"}}), json!({})));
    assert!(e.contains("Sideways") && e.contains("Landscape") && e.contains("Portrait"), "{e}");
    let e = refused(&mut s, title_block(json!({"Big": {SHEET_SIZE: "2000 x 400"}}), json!({})));
    assert!(e.contains("2000 x 400"), "a custom paper past the longest a sheet takes: {e}");
    // Without its Sheet Size it has no paper.
    let e = refused(&mut s, json!({"name": "Sheet", "category": "title_block", "types": {"A3": {}}}));
    assert!(e.contains(SHEET_SIZE), "{e}");
    // Sheet Width and Sheet Height are worked out, never typed.
    let mut p = title_block(json!({"A3": {}}), json!({}));
    p["parameters"].as_array_mut().unwrap().push(json!({"name": SHEET_WIDTH, "value": 10}));
    let e = refused(&mut s, p);
    assert!(e.contains(SHEET_WIDTH) && e.contains("worked out"), "{e}");
    // Sheet Size is a type's: an instance's would let a sheet change its own paper.
    let mut p = title_block(json!({"A3": {}}), json!({}));
    p["parameters"][0]["instance"] = json!(true);
    let e = refused(&mut s, p);
    assert!(e.contains(SHEET_SIZE) && e.contains("type"), "{e}");
    // It is two-dimensional.
    let e = refused(&mut s, title_block(json!({"A3": {}}), json!({"forms": [{"profile": [[0, 0], [1, 0], [1, 1]], "from": 0, "to": 1}]})));
    assert!(e.contains("two-dimensional"), "{e}");
    assert!(!s.model.families.contains_key("Sheet"));
}

#[test]
fn its_lines_and_labels_read_its_papers_width_and_height_so_they_follow_every_type() {
    let mut s = Session::new();
    let symbols = json!([{"line": [[10, 10], ["Sheet Width - 10", 10], ["Sheet Width - 10", "Sheet Height - 10"]]},
                         {"text": {"at": [20, 20], "height": 3, "value": "", "parts": [{"parameter": SHEET_WIDTH, "suffix": " mm"}]}}]);
    let types = json!({"A3": {}, "A4 Portrait": {SHEET_SIZE: "A4", ORIENTATION: "Portrait"}});
    run(&mut s, "family", title_block(types, json!({"symbols": symbols})));
    let f = &s.model.families["Sheet"];
    for (ty, (w, h)) in [("A3", (420.0, 297.0)), ("A4 Portrait", (210.0, 297.0))] {
        let v = f.values(ty, &Default::default()).unwrap();
        let marks = crate::family::annotation::marks_indexed(f, &v).unwrap();
        let mut line = None;
        let mut label = None;
        for (_, m) in marks {
            match m {
                crate::family::annotation::PaperMark::Line { pts: points, .. } => line = Some(points),
                crate::family::annotation::PaperMark::Label { text, .. } => label = Some(text),
                _ => {}
            }
        }
        assert_eq!(line.unwrap().last().copied(), Some(P2(w - 10.0, h - 10.0)), "{ty}");
        assert_eq!(label.as_deref(), Some(format!("{w} mm").as_str()), "{ty}");
    }
}

#[test]
fn its_drawing_area_is_inside_every_paper_and_its_folding_marks_are_the_standards_unless_it_says_none() {
    let mut s = Session::new();
    let area = json!([[25, 10], ["Sheet Width - 10", "Sheet Height - 10"]]);
    let types = json!({"A3": {}, "A4": {SHEET_SIZE: "A4"}});
    run(&mut s, "family", title_block(types.clone(), json!({"options": {"drawing_area": area, "folding_marks": false}})));
    let f = &s.model.families["Sheet"];
    assert_eq!(f.drawing_area_of("A4").unwrap(), Some([P2(25.0, 10.0), P2(287.0, 200.0)]));
    assert!(!f.folding_marks);
    assert_eq!(f.options_json()["folding_marks"], json!(false));
    // One that runs off a paper, or is the wrong way round, is refused, naming the type.
    let off = json!([[25, 10], [400, "Sheet Height - 10"]]);
    let e = s.execute("family", &title_block(types.clone(), json!({"options": {"drawing_area": off}}))).unwrap_err();
    assert!(e.contains("A4") && e.contains("drawing_area"), "{e}");
    let back = json!([[300, 10], [25, "Sheet Height - 10"]]);
    let e = s.execute("family", &title_block(types, json!({"options": {"drawing_area": back}}))).unwrap_err();
    assert!(e.contains("drawing_area"), "{e}");
    // A component or a generic annotation has neither.
    let e = s
        .execute("family", &json!({"name": "Tag", "category": "annotation", "types": {"A": {}}, "options": {"folding_marks": false}}))
        .unwrap_err();
    assert!(e.contains("folding_marks") && e.contains("title block"), "{e}");
}

#[test]
fn a_new_title_block_starts_with_the_standards_border_and_title_box_on_its_paper() {
    let s = Session::new();
    let m = &s.model;
    let margins = m.standard_margins("A3");
    let f: Family = crate::family::title_block::starter(m, "A3", false).unwrap();
    f.check(&|_| true).unwrap();
    assert_eq!(f.types.keys().collect::<Vec<_>>(), ["A3"]);
    assert_eq!(f.paper("A3"), Some(P2(420.0, 297.0)));
    let v = f.values("A3", &Default::default()).unwrap();
    let marks = crate::family::annotation::marks_indexed(&f, &v).unwrap();
    let lines: Vec<Vec<P2>> = marks
        .into_iter()
        .filter_map(|(_, m)| match m {
            crate::family::annotation::PaperMark::Line { pts: points, .. } => Some(points),
            _ => None,
        })
        .collect();
    // The border at the standard's margins, and the title box in its bottom right corner.
    let (l, b, r, t) = (margins.left, margins.bottom, 420.0 - margins.right, 297.0 - margins.top);
    assert!(lines.iter().any(|p| p.contains(&P2(l, b)) && p.contains(&P2(r, t))), "the border: {lines:?}");
    let (bx, by) = (r - margins.title_width, b + margins.title_height);
    assert!(lines.iter().any(|p| p.contains(&P2(bx, b)) && p.contains(&P2(bx, by))), "the title box: {lines:?}");
    // Its drawing area is the border's inside over the box.
    assert_eq!(f.drawing_area_of("A3").unwrap(), Some([P2(l, by), P2(r, t)]));
    // A portrait custom paper is named for it, and the lines follow it.
    let roll = crate::family::title_block::starter(m, "900 x 400", true).unwrap();
    assert_eq!(roll.types.keys().collect::<Vec<_>>(), ["900 x 400 Portrait"]);
    assert_eq!(roll.paper("900 x 400 Portrait"), Some(P2(400.0, 900.0)));
    assert!(crate::family::title_block::starter(m, "A9", false).is_err());
}

#[test]
fn a_title_block_family_is_kept_in_a_file() {
    let mut s = Session::new();
    let area = json!([[25, 10], ["Sheet Width - 10", "Sheet Height - 10"]]);
    run(&mut s, "family", title_block(json!({"A3": {}}), json!({"options": {"drawing_area": area, "folding_marks": false}})));
    let back = crate::model::Model::read(&s.model.to_json().unwrap()).unwrap().0;
    assert_eq!(back.families["Sheet"], s.model.families["Sheet"]);
}

#[test]
fn a_title_block_is_previewed_on_its_own_paper_its_border_drawn() {
    let mut s = Session::new();
    let f = crate::family::title_block::starter(&s.model, "A3", false).unwrap();
    s.model_mut().families.insert("Sheet".into(), f);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("sheet.png");
    let r = run(&mut s, "render", json!({"family": "Sheet", "width": 840, "height": 594, "path": path}));
    assert_eq!(r["type"], json!("A3"));
    let pm = tiny_skia::Pixmap::decode_png(&std::fs::read(&path).unwrap()).unwrap();
    // A dark pixel is drawn somewhere: the border of the paper, which a preview of nothing wouldn't have.
    let dark =
        pm.pixels().iter().filter(|p| p.alpha() > 0 && u16::from(p.red()) + u16::from(p.green()) + u16::from(p.blue()) < 200).count();
    assert!(dark > 500, "the border and title box drawn: {dark} dark pixels");
}
