//! Detail items (Revit's detail components): Generic Annotation families with `scale_with_view` off, drawn at the size of
//! what they show in the building and placed in a view with `detail_component` ([detail items]). One category serves both.
//!
//! [detail items]: ../../../docs/areas/detail-items.md

use serde_json::{Value, json};

use crate::engine::Session;
use crate::family::{Category, Space};
use crate::model::Id;
use crate::render::{self, View};

fn run(s: &mut Session, id: &str, p: Value) -> Value {
    s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"))
}

fn refused(s: &mut Session, id: &str, p: Value) -> String {
    match s.execute(id, &p) {
        Ok(v) => panic!("{id} {p} should be refused, got {v}"),
        Err(e) => e.to_string(),
    }
}

/// A 2x6 block seen in section: 1-1/2" by 5-1/2" (38.1 by 139.7 mm), a rectangle with a cross through it, its origin at
/// its bottom left corner.
fn blocking() -> Value {
    json!({"name": "Blocking", "category": "annotation", "options": {"scale_with_view": false},
        "parameters": [{"name": "Width", "kind": "length", "value": 38.1},
                       {"name": "Depth", "kind": "length", "value": 139.7}],
        "types": {"2x6": {}},
        "symbols": [{"line": [[0, 0], ["Width", 0], ["Width", "Depth"], [0, "Depth"], [0, 0]]},
                    {"line": [[0, 0], ["Width", "Depth"]]},
                    {"line": [["Width", 0], [0, "Depth"]]}]})
}

/// The same rectangle as a Generic Annotation, whose millimetres are the paper's.
fn symbol() -> Value {
    let mut f = blocking();
    f["name"] = json!("Symbol");
    f.as_object_mut().map(|o| o.remove("options"));
    f
}

fn size_model(s: &Session, id: Id) -> [f64; 2] {
    let e = crate::commands::element_json(&s.model, id);
    let v = &e["size_model"];
    [v[0].as_f64().unwrap_or(f64::NAN), v[1].as_f64().unwrap_or(f64::NAN)]
}

fn close(a: [f64; 2], b: [f64; 2]) -> bool {
    (a[0] - b[0]).abs() < 1e-6 && (a[1] - b[1]).abs() < 1e-6
}

#[test]
fn a_detail_item_family_is_two_dimensional_and_its_millimetres_are_the_models() {
    let mut s = Session::new();
    run(&mut s, "family", blocking());
    let f = &s.model.families["Blocking"];
    assert_eq!(f.category, Category::Annotation, "one category: a Generic Annotation");
    assert!(f.is_paper() && f.is_detail_item(), "2D, and a detail item, its Scale with View off");
    assert_eq!(f.space(), Space::Model, "a detail item is drawn at the model's size");
    assert!(!f.paper_scale(), "it never grows with the view");
    assert_eq!(f.category.graphics_category(), "annotation");
    // A detail item is two-dimensional, as an annotation family is: no forms.
    let mut solid = blocking();
    solid["name"] = json!("Solid");
    solid["forms"] = json!([{"profile": [[0, 0], [10, 0], [10, 10]], "from": 0, "to": 10}]);
    assert!(refused(&mut s, "family", solid).contains("two-dimensional"));
    // Scale with View on, it is a Generic Annotation of the paper's size again.
    run(&mut s, "family", json!({"name": "Blocking", "options": {"scale_with_view": true}}));
    let f = &s.model.families["Blocking"];
    assert!(!f.is_detail_item() && f.paper_scale() && f.space() == Space::Annotation);
}

#[test]
fn a_detail_component_stays_its_model_size_at_any_scale_where_a_symbol_grows() {
    let mut s = Session::new();
    run(&mut s, "family", blocking());
    run(&mut s, "family", symbol());
    let item = run(&mut s, "detail_component", json!({"family": "Blocking", "view": "Level 1", "at": [1000, 1000]}));
    let id = item["id"].as_u64().unwrap();
    assert_eq!(item["type"], "2x6");
    let mark = run(&mut s, "annotation", json!({"family": "Symbol", "view": "Level 1", "at": [3000, 1000]}))["id"].as_u64().unwrap();
    assert!(close(size_model(&s, id), [38.1, 139.7]), "{:?}", size_model(&s, id));
    run(&mut s, "scale", json!({"view": "Level 1", "scale": 50}));
    assert!(close(size_model(&s, id), [38.1, 139.7]), "the same at 1:50");
    assert!(close(size_model(&s, mark), [38.1 * 50.0, 139.7 * 50.0]), "a symbol grows with the view");
    run(&mut s, "scale", json!({"view": "Level 1", "scale": 10}));
    assert!(close(size_model(&s, id), [38.1, 139.7]), "and at 1:10");
    let e = crate::commands::element_json(&s.model, id);
    assert_eq!(e["detail_item"], true, "{e}");
}

#[test]
fn a_detail_component_is_drawn_where_it_stands_in_the_plan() {
    let mut s = Session::new();
    run(&mut s, "family", blocking());
    let id = run(&mut s, "detail_component", json!({"family": "Blocking", "view": "Level 1", "at": [1000, 1000]}))["id"].as_u64().unwrap();
    // A px a mm round (1000, 1000): the block's lines reach 38 px across and 140 px up from its origin.
    let view = View { angle: 0.0, scale: 1.0, cx: 1000.0, cy: 1000.0, width: 800, height: 800 };
    let d = render::draw(&s.model, 100000, view);
    let pts: Vec<(f32, f32)> = d
        .prims
        .iter()
        .zip(&d.owners)
        .filter(|(_, o)| **o == Some(id))
        .flat_map(|(p, _)| match p {
            render::Prim::Line { pts, .. } => pts.clone(),
            _ => Vec::new(),
        })
        .collect();
    assert!(!pts.is_empty(), "the detail item draws its lines");
    let (x0, x1) = pts.iter().fold((f32::MAX, f32::MIN), |(a, b), p| (a.min(p.0), b.max(p.0)));
    let (y0, y1) = pts.iter().fold((f32::MAX, f32::MIN), |(a, b), p| (a.min(p.1), b.max(p.1)));
    // The view's middle is (1000, 1000) at pixel (400, 400), y down.
    assert!((x0 - 400.0).abs() < 1.5 && (x1 - 438.1).abs() < 1.5, "{x0} {x1}");
    assert!((y1 - 400.0).abs() < 1.5 && (y0 - 260.3).abs() < 1.5, "{y0} {y1}");
}

#[test]
fn detail_component_places_a_detail_item_in_a_view_and_annotation_places_either() {
    let mut s = Session::new();
    run(&mut s, "family", blocking());
    run(&mut s, "family", symbol());
    run(&mut s, "sheet", json!({"number": "A101", "name": "Details"}));
    // `detail_component` takes a view alone, and a family drawn at the model's size.
    let e = refused(&mut s, "detail_component", json!({"family": "Blocking", "sheet": "A101", "at": [10, 10]}));
    assert!(e.contains("sheet"), "{e}");
    let e = refused(&mut s, "detail_component", json!({"family": "Symbol", "view": "Level 1", "at": [10, 10]}));
    assert!(e.contains("annotation") && e.contains("scale_with_view"), "{e}");
    // `annotation` places a detail item in a view too, but a sheet holds none, as in Revit; a symbol goes on one.
    let out = run(&mut s, "annotation", json!({"family": "Blocking", "view": "Level 1", "at": [10, 10]}));
    assert!(close(size_model(&s, out["id"].as_u64().unwrap()), [38.1, 139.7]));
    let e = refused(&mut s, "annotation", json!({"family": "Blocking", "sheet": "A101", "at": [10, 10]}));
    assert!(e.contains("sheet") && e.contains("Blocking"), "{e}");
    run(&mut s, "annotation", json!({"family": "Symbol", "sheet": "A101", "at": [10, 10]}));
    // Nor does a symbol on a sheet become a detail item there.
    let e = refused(&mut s, "family", json!({"name": "Symbol", "options": {"scale_with_view": false}}));
    assert!(e.contains("sheet"), "{e}");
}

#[test]
fn a_view_hides_its_detail_items_with_its_generic_annotations() {
    let mut s = Session::new();
    run(&mut s, "family", blocking());
    run(&mut s, "family", symbol());
    let id = run(&mut s, "detail_component", json!({"family": "Blocking", "view": "Level 1", "at": [1000, 1000]}))["id"].as_u64().unwrap();
    let mark = run(&mut s, "annotation", json!({"family": "Symbol", "view": "Level 1", "at": [3000, 1000]}))["id"].as_u64().unwrap();
    assert_eq!(crate::graphics::category_of(&s.model, &s.model.elements[id]), "annotation");
    assert_eq!(crate::graphics::category_of(&s.model, &s.model.elements[mark]), "annotation");
    let view = View { angle: 0.0, scale: 0.1, cx: 2000.0, cy: 1000.0, width: 800, height: 800 };
    let d = render::draw(&s.model, 100000, view);
    assert!(d.owners.contains(&Some(id)) && d.owners.contains(&Some(mark)), "both are drawn");
}

#[test]
fn a_detail_item_is_left_out_of_3d_and_ifc() {
    let mut s = Session::new();
    run(&mut s, "family", blocking());
    run(&mut s, "detail_component", json!({"family": "Blocking", "view": "Level 1", "at": [1000, 1000]}));
    let ifc = crate::ifc::export(&s.model);
    assert!(!ifc.contains("Blocking"), "no detail item in IFC");
}

/// A placed family keeps the kind its items are placed by: Scale with View may change (they are drawn at the other size, as a
/// Generic Annotation's always were), and `line_based` waits until none stands (`detail_line_based_tests`).
#[test]
fn a_placed_detail_item_follows_its_familys_scale_with_view() {
    let mut s = Session::new();
    run(&mut s, "family", blocking());
    let id = run(&mut s, "detail_component", json!({"family": "Blocking", "type": "2x6", "view": "Level 1", "at": [0, 0]}))["id"]
        .as_u64()
        .unwrap();
    run(&mut s, "scale", json!({"view": "Level 1", "scale": 50}));
    run(&mut s, "family", json!({"name": "Blocking", "options": {"scale_with_view": true}}));
    assert!(close(size_model(&s, id), [38.1 * 50.0, 139.7 * 50.0]), "{:?}", size_model(&s, id));
}

/// The rule that a sheet holds no detail item is the commands', not `Model::check`'s: a file from before it, with a Generic
/// Annotation whose Scale with View is off standing on a sheet, still opens and edits; only copying or pasting one there
/// is refused.
#[test]
fn a_file_with_a_detail_item_already_on_a_sheet_still_opens_and_edits() {
    let mut s = Session::new();
    run(&mut s, "family", symbol());
    run(&mut s, "sheet", json!({"number": "A101", "name": "Details"}));
    let id = run(&mut s, "annotation", json!({"family": "Symbol", "sheet": "A101", "at": [10, 10]}))["id"].as_u64().unwrap();
    // As an older file had it.
    if let Some(f) = s.model_mut().families.get_mut("Symbol") {
        f.scale_with_view = false;
    }
    assert!(s.model.families["Symbol"].is_detail_item());
    s.model.check().unwrap_or_else(|e| panic!("the model still checks: {e}"));
    let text = serde_json::to_string(&*s.model).unwrap();
    let (opened, _) = crate::model::Model::read(&text).unwrap_or_else(|e| panic!("the file still opens: {e}"));
    let mut s = Session::new();
    s.reset(opened, None);
    run(&mut s, "move", json!({"ids": [id], "by": [5, 0]}));
    run(&mut s, "rotate", json!({"ids": [id], "about": [10, 10], "angle": 15}));
    let e = refused(&mut s, "copy", json!({"ids": [id], "by": [20, 0]}));
    assert!(e.contains("sheet") && e.contains("Symbol"), "{e}");
    let clip = run(&mut s, "copy_to_clipboard", json!({"ids": [id]}));
    let sheet = s.model.sheet_numbered("A101").unwrap();
    let e = refused(&mut s, "paste", json!({"clipboard": clip["clipboard"].clone(), "by": [0, 20], "view": sheet}));
    assert!(e.contains("sheet"), "{e}");
    run(&mut s, "delete", json!({"ids": [id]}));
}
