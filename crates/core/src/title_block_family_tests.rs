//! Title block families (stage 1 of `docs/titleblock-families-plan.md`): a family of category `title_block`, two-dimensional
//! as an annotation family is, whose types each carry a paper, its Sheet Width and Sheet Height (length type parameters, as
//! Revit's), which its formulas and labels read; a drawing area and folding marks; and the starter a new one begins as, its
//! edges reference planes held to the paper and the active standard's border and title box drawn as lines that follow every
//! type.

use serde_json::{Value, json};

use crate::engine::Session;
use crate::family::title_block::{SHEET_HEIGHT, SHEET_RIGHT, SHEET_TOP, SHEET_WIDTH};
use crate::family::{Category, Family};
use crate::geom::P2;

fn run(s: &mut Session, id: &str, p: Value) -> Value {
    s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"))
}

/// A title block family `Sheet` of `types` (each `{"Sheet Width": …, "Sheet Height": …}` over A3's), with `more` keys over it.
fn title_block(types: Value, more: Value) -> Value {
    let mut p = json!({"name": "Sheet", "category": "title_block", "types": types,
        "parameters": [{"name": SHEET_WIDTH, "kind": "length", "value": 420}, {"name": SHEET_HEIGHT, "kind": "length", "value": 297}]});
    if let (Some(o), Value::Object(more)) = (p.as_object_mut(), more) {
        o.extend(more);
    }
    p
}

#[test]
fn each_type_of_a_title_block_is_a_paper_its_sheet_width_by_its_sheet_height() {
    let mut s = Session::new();
    let types = json!({"A3": {}, "A1 Portrait": {SHEET_WIDTH: 594, SHEET_HEIGHT: 841}, "Roll": {SHEET_WIDTH: 900, SHEET_HEIGHT: 400}});
    run(&mut s, "family", title_block(types, json!({})));
    let f = &s.model.families["Sheet"];
    assert_eq!(f.category, Category::TitleBlock);
    assert!(f.is_paper() && !f.is_annotation(), "two-dimensional on paper, and never placed as an annotation symbol");
    for (ty, paper) in [("A3", P2(420.0, 297.0)), ("A1 Portrait", P2(594.0, 841.0)), ("Roll", P2(900.0, 400.0))] {
        assert_eq!(f.paper(ty), Some(paper), "{ty}");
    }
    // Its frame in the Family Editor is its paper.
    let v = f.values("A1 Portrait", &Default::default()).unwrap();
    assert_eq!(crate::family::views::extents(f, &v), ([0.0, 0.0, 0.0], [594.0, 841.0, 0.0]));
}

#[test]
fn a_title_blocks_paper_is_checked() {
    let mut s = Session::new();
    let refused = |s: &mut Session, p: Value| s.execute("family", &p).unwrap_err();
    let e = refused(&mut s, title_block(json!({"Tiny": {SHEET_WIDTH: 50}}), json!({})));
    assert!(e.contains("Tiny") && e.contains(SHEET_WIDTH) && e.contains("100"), "a side less than a sheet takes: {e}");
    let e = refused(&mut s, title_block(json!({"Big": {SHEET_HEIGHT: 20000}}), json!({})));
    assert!(e.contains(SHEET_HEIGHT), "a side past the longest a sheet takes: {e}");
    // Without its Sheet Width it has no paper.
    let e = refused(&mut s, json!({"name": "Sheet", "category": "title_block", "types": {"A3": {}}}));
    assert!(e.contains(SHEET_WIDTH), "{e}");
    // Sheet Width is a type's length: an instance's would let a sheet change its own paper.
    let mut p = title_block(json!({"A3": {}}), json!({}));
    p["parameters"][0]["instance"] = json!(true);
    let e = refused(&mut s, p);
    assert!(e.contains(SHEET_WIDTH) && e.contains("type"), "{e}");
    let mut p = title_block(json!({"A3": {}}), json!({}));
    p["parameters"][1]["kind"] = json!("text");
    p["parameters"][1]["value"] = json!("297");
    let e = refused(&mut s, p);
    assert!(e.contains(SHEET_HEIGHT) && e.contains("length"), "{e}");
    // It is two-dimensional.
    let e = refused(&mut s, title_block(json!({"A3": {}}), json!({"forms": [{"profile": [[0, 0], [1, 0], [1, 1]], "from": 0, "to": 1}]})));
    assert!(e.contains("two-dimensional"), "{e}");
    let line = json!({"start": [0, 0, 0], "end": [200, 0, 0]});
    let e = refused(&mut s, title_block(json!({"A3": {}}), json!({"model_lines": [line]})));
    assert!(e.contains("title block") && e.contains("model_lines"), "{e}");
    assert!(!s.model.families.contains_key("Sheet"));
}

#[test]
fn its_lines_and_labels_read_its_papers_width_and_height_so_they_follow_every_type() {
    let mut s = Session::new();
    let symbols = json!([{"line": [[10, 10], ["Sheet Width - 10", 10], ["Sheet Width - 10", "Sheet Height - 10"]]},
                         {"text": {"at": [20, 20], "height": 3, "value": "", "parts": [{"parameter": SHEET_WIDTH, "suffix": " mm"}]}}]);
    let types = json!({"A3": {}, "A4 Portrait": {SHEET_WIDTH: 210, SHEET_HEIGHT: 297}});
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
    let types = json!({"A3": {}, "A4": {SHEET_WIDTH: 297, SHEET_HEIGHT: 210}});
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
fn a_new_title_block_starts_on_the_standards_paper_its_edges_held_to_it_and_its_border_drawn() {
    let s = Session::new();
    let m = &s.model;
    let size = m.standard().default_sheet_size();
    let margins = m.standard_margins(size);
    let P2(w, h) = crate::model::paper(size).unwrap();
    let mut f: Family = crate::family::title_block::starter(m).unwrap();
    f.check(&|_| true).unwrap();
    assert_eq!(f.types.keys().collect::<Vec<_>>(), [size]);
    assert_eq!(f.paper(size), Some(P2(w, h)));
    let lines = |f: &Family, ty: &str| -> Vec<Vec<P2>> {
        let v = f.values(ty, &Default::default()).unwrap();
        crate::family::annotation::marks_indexed(f, &v)
            .unwrap()
            .into_iter()
            .filter_map(|(_, m)| match m {
                crate::family::annotation::PaperMark::Line { pts, .. } => Some(pts),
                _ => None,
            })
            .collect()
    };
    // The border at the standard's margins, and the title box in its bottom right corner.
    let (l, b, r, t) = (margins.left, margins.bottom, w - margins.right, h - margins.top);
    let drawn = lines(&f, size);
    assert!(drawn.iter().any(|p| p.contains(&P2(l, b)) && p.contains(&P2(r, t))), "the border: {drawn:?}");
    let (bx, by) = (r - margins.title_width, b + margins.title_height);
    assert!(drawn.iter().any(|p| p.contains(&P2(bx, b)) && p.contains(&P2(bx, by))), "the title box: {drawn:?}");
    assert_eq!(f.drawing_area_of(size).unwrap(), Some([P2(l, by), P2(r, t)]));
    // Another size is another type, made as any family's: the border, the box and the edges' planes follow it.
    f.types.insert("A1".into(), [(SHEET_WIDTH.to_string(), json!(841)), (SHEET_HEIGHT.to_string(), json!(594))].into());
    f.check(&|_| true).unwrap();
    assert_eq!(f.paper("A1"), Some(P2(841.0, 594.0)));
    assert!(lines(&f, "A1").iter().any(|p| p.contains(&P2(841.0 - margins.right, 594.0 - margins.top))));
    let v = f.values("A1", &Default::default()).unwrap();
    let flexed = f.flexed(&v).unwrap();
    let at = |name: &str| flexed.planes.iter().find(|p| p.name == name).map(|p| (p.start[0], p.start[1])).unwrap();
    assert_eq!(at(SHEET_RIGHT).0, 841.0, "the right edge's plane is at Sheet Width");
    assert_eq!(at(SHEET_TOP).1, 594.0, "the top edge's plane is at Sheet Height");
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
    let f = crate::family::title_block::starter(&s.model).unwrap();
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
