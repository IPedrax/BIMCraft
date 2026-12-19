//! Line-based detail items (`line_based`): placed by two points, stretched by their `Length` to the distance between them,
//! and carried end and all by every edit that moves an annotation. Tested through the plan's pixels and the elements.

use serde_json::{Value, json};

use crate::engine::Session;
use crate::geom::P2;
use crate::model::{Element, Id};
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

fn id(v: &Value) -> u64 {
    v["id"].as_u64().or_else(|| v["ids"][0].as_u64()).unwrap_or_else(|| panic!("no id in {v}"))
}

/// A 2x run of blocking in section: a rectangle 38 mm deep, as long as its `Length`, its origin at its start.
fn run_family() -> Value {
    json!({"name": "Blocking Run", "category": "annotation", "options": {"scale_with_view": false, "line_based": true},
        "types": {"2x": {}},
        "symbols": [{"line": [[0, 0], ["Length", 0], ["Length", 38], [0, 38], [0, 0]]}]})
}

/// Level 1's plan a px a mm round (1000, 1000), at pixel (400, 400), y down.
const VIEW: View = View { angle: 0.0, scale: 1.0, cx: 1000.0, cy: 1000.0, width: 800, height: 800 };

fn pixels(s: &Session) -> Vec<u8> {
    let d = render::draw(&s.model, 100000, VIEW);
    render::raster(&d, 800, 800, 1.0, (0.0, 0.0), None).unwrap_or_else(|e| panic!("{e}"))
}

/// Whether plan point (x, y) is drawn dark.
fn dark(px: &[u8], x: f64, y: f64) -> bool {
    let (i, j) = ((x - 1000.0 + 400.0).round() as usize, (400.0 - (y - 1000.0)).round() as usize);
    let k = (j * 800 + i) * 4;
    px[k..k + 3].iter().all(|v| *v < 128)
}

/// The pixel at plan point (x, y), as RGB.
fn shade(px: &[u8], x: f64, y: f64) -> [u8; 3] {
    let (i, j) = ((x - 1000.0 + 400.0).round() as usize, (400.0 - (y - 1000.0)).round() as usize);
    let k = (j * 800 + i) * 4;
    [px[k], px[k + 1], px[k + 2]]
}

/// A session holding the run family, and one run of it from `at` to `end` in Level 1's plan.
fn placed(at: [f64; 2], end: [f64; 2]) -> (Session, u64) {
    let mut s = Session::new();
    run(&mut s, "family", run_family());
    let out = run(&mut s, "detail_component", json!({"family": "Blocking Run", "view": "Level 1", "at": at, "end": end}));
    (s, id(&out))
}

fn ends(s: &Session, id: u64) -> (P2, P2) {
    match s.model.elements.get(id as Id) {
        Some(Element::Annotation(a)) => (a.at, a.end.unwrap_or_else(|| panic!("{id} has no end"))),
        other => panic!("{id} is {other:?}"),
    }
}

fn near(a: P2, b: [f64; 2]) -> bool {
    (a.0 - b[0]).abs() < 1e-6 && (a.1 - b[1]).abs() < 1e-6
}

#[test]
fn a_line_based_family_has_an_instance_length_and_only_a_detail_item_is_one() {
    let mut s = Session::new();
    let out = run(&mut s, "family", run_family());
    assert_eq!(out["options"]["line_based"], json!(true), "{out}");
    let f = &s.model.families["Blocking Run"];
    let length = f.parameters.iter().find(|p| p.name == "Length").unwrap_or_else(|| panic!("no Length"));
    assert!(length.instance, "Length is the instance's");
    // Its Length stays an instance's length, unformulated.
    let e = refused(&mut s, "family", json!({"name": "Blocking Run", "parameters": []}));
    assert!(e.contains("`Length`"), "{e}");
    let e = refused(&mut s, "family", json!({"name": "Blocking Run", "parameters": [{"name": "Length", "kind": "length", "value": 300}]}));
    assert!(e.contains("instance"), "{e}");
    // A Generic Annotation that scales with the view, or a component, is never line-based.
    let mut mark = run_family();
    mark["name"] = json!("Mark");
    mark["options"] = json!({"line_based": true});
    let e = refused(&mut s, "family", mark);
    assert!(e.contains("line_based") && e.contains("detail item"), "{e}");
}

#[test]
fn a_line_based_detail_item_stretches_to_the_distance_picked() {
    // The plan shows x and y from 600 to 1400.
    let (mut s, item) = placed([700.0, 1000.0], [1300.0, 1000.0]);
    let px = pixels(&s);
    assert!(dark(&px, 1200.0, 1000.0) && dark(&px, 1200.0, 1038.0), "its rectangle runs to the end picked");
    let row: Vec<[u8; 3]> = (1298..=1302).map(|x| shade(&px, f64::from(x), 1020.0)).collect();
    assert!(row.iter().any(|c| c.iter().all(|v| *v < 128)), "and closes there: {row:?}");
    assert!(!dark(&px, 1350.0, 1000.0), "and no further");
    // Its end moved, it stretches to the new length.
    run(&mut s, "modify", json!({"id": item, "end": [1100, 1000]}));
    let px = pixels(&s);
    assert!((1098..=1102).any(|x| dark(&px, f64::from(x), 1020.0)) && !dark(&px, 1200.0, 1000.0), "a shorter run");
    // Upright, it runs up the plan: its depth to the left of its line.
    run(&mut s, "modify", json!({"id": item, "at": [1000, 700], "end": [1000, 1300]}));
    let px = pixels(&s);
    assert!(dark(&px, 1000.0, 1200.0) && dark(&px, 962.0, 1200.0), "turned with its line");
    assert!(!dark(&px, 1000.0, 1350.0));
}

#[test]
fn elements_says_its_end_its_length_and_that_it_is_line_based() {
    let (mut s, item) = placed([0.0, 0.0], [300.0, 400.0]);
    let out = run(&mut s, "elements", json!({"category": "annotation"}));
    let e = &out["elements"][0];
    assert_eq!(e["id"], json!(item), "{out}");
    assert_eq!(e["end"], json!([300.0, 400.0]), "{e}");
    assert_eq!(e["length"], json!(500.0), "{e}");
    assert_eq!(e["line_based"], json!(true), "{e}");
    // A file holds its end and never its length, which is the distance.
    let saved = s.model.to_json().unwrap_or_default();
    assert!(saved.contains("\"end\""), "its end is kept");
    let read = crate::model::Model::read(&saved).unwrap_or_else(|e| panic!("{e}")).0;
    assert_eq!(read.elements.get(item as Id), s.model.elements.get(item as Id));
}

#[test]
fn its_two_points_are_checked_as_a_detail_lines_are() {
    let mut s = Session::new();
    run(&mut s, "family", run_family());
    let base = json!({"family": "Blocking Run", "view": "Level 1", "at": [0, 0]});
    let with = |more: Value| {
        let mut p = base.clone();
        for (k, v) in more.as_object().cloned().unwrap_or_default() {
            p[k] = v;
        }
        p
    };
    let e = refused(&mut s, "detail_component", base.clone());
    assert!(e.contains("`end`"), "a line-based one needs both points: {e}");
    let e = refused(&mut s, "detail_component", with(json!({"end": [0, 0]})));
    assert!(e.contains("long"), "two points on one: {e}");
    let e = refused(&mut s, "detail_component", with(json!({"end": [1e300, 0]})));
    assert!(e.contains("end"), "{e}");
    let e = refused(&mut s, "detail_component", with(json!({"end": [100, 0], "angle": 30})));
    assert!(e.contains("angle"), "its direction is its line's: {e}");
    let e = refused(&mut s, "detail_component", with(json!({"end": [100, 0], "params": {"Length": 900}})));
    assert!(e.contains("Length"), "its length is the distance: {e}");
    // A point-based one takes no end.
    run(
        &mut s,
        "family",
        json!({"name": "Block", "category": "annotation", "options": {"scale_with_view": false}, "types": {"A": {}}, "symbols": [{"line": [[0, 0], [10, 0]]}]}),
    );
    let e = refused(&mut s, "detail_component", json!({"family": "Block", "view": "Level 1", "at": [0, 0], "end": [100, 0]}));
    assert!(e.contains("line-based"), "{e}");
    // Nor does modify give one.
    let block = id(&run(&mut s, "detail_component", json!({"family": "Block", "view": "Level 1", "at": [0, 0]})));
    let e = refused(&mut s, "modify", json!({"id": block, "end": [100, 0]}));
    assert!(e.contains("line-based"), "{e}");
}

#[test]
fn move_rotate_mirror_copy_and_paste_carry_both_ends() {
    let (mut s, item) = placed([0.0, 0.0], [1000.0, 0.0]);
    run(&mut s, "move", json!({"ids": [item], "by": [100, 200]}));
    let (a, b) = ends(&s, item);
    assert!(near(a, [100.0, 200.0]) && near(b, [1100.0, 200.0]), "moved: {a:?} {b:?}");
    run(&mut s, "rotate", json!({"ids": [item], "about": [100, 200], "angle": 90}));
    let (a, b) = ends(&s, item);
    assert!(near(a, [100.0, 200.0]) && near(b, [100.0, 1200.0]), "rotated: {a:?} {b:?}");
    run(&mut s, "mirror", json!({"ids": [item], "axis": [[0, 0], [1000, 0]]}));
    let (a, b) = ends(&s, item);
    assert!(near(a, [100.0, -200.0]) && near(b, [100.0, -1200.0]), "mirrored: {a:?} {b:?}");
    let copied = run(&mut s, "copy", json!({"ids": [item], "by": [500, 0]}));
    let (a, b) = ends(&s, id(&copied));
    assert!(near(a, [600.0, -200.0]) && near(b, [600.0, -1200.0]), "copied: {a:?} {b:?}");
    let clip = run(&mut s, "copy_to_clipboard", json!({"ids": [item]}));
    let pasted = run(&mut s, "paste", json!({"clipboard": clip["clipboard"].clone(), "by": [0, 2000], "view": 100000}));
    let (a, b) = ends(&s, id(&pasted));
    assert!(near(a, [100.0, 1800.0]) && near(b, [100.0, 800.0]), "pasted: {a:?} {b:?}");
}

#[test]
fn a_detail_group_holds_detail_items_and_carries_them_through_move_rotate_mirror_and_copy() {
    let (mut s, item) = placed([0.0, 0.0], [1000.0, 0.0]);
    run(
        &mut s,
        "family",
        json!({"name": "Block", "category": "annotation", "options": {"scale_with_view": false}, "types": {"A": {}}, "symbols": [{"line": [[0, 0], [10, 0]]}]}),
    );
    let block = id(&run(&mut s, "detail_component", json!({"family": "Block", "view": "Level 1", "at": [0, 500]})));
    let group = id(&run(&mut s, "create_group", json!({"ids": [item, block], "name": "Blocking"})));
    let member = |s: &Session, g: u64, of: &str| -> u64 {
        crate::groups::members(&s.model, g as Id)
            .into_iter()
            .find(|m| matches!(s.model.elements.get(*m), Some(Element::Annotation(a)) if a.family == of))
            .unwrap_or_else(|| panic!("no {of} in group {g}"))
    };
    let at = |s: &Session, id: u64| match s.model.elements.get(id as Id) {
        Some(Element::Annotation(a)) => a.at,
        other => panic!("{other:?}"),
    };
    run(&mut s, "move", json!({"ids": [group], "by": [100, 0]}));
    let (a, b) = ends(&s, member(&s, group, "Blocking Run"));
    assert!(near(a, [100.0, 0.0]) && near(b, [1100.0, 0.0]), "moved: {a:?} {b:?}");
    assert!(near(at(&s, member(&s, group, "Block")), [100.0, 500.0]));
    run(&mut s, "rotate", json!({"ids": [group], "about": [100, 0], "angle": 90}));
    let (a, b) = ends(&s, member(&s, group, "Blocking Run"));
    assert!(near(a, [100.0, 0.0]) && near(b, [100.0, 1000.0]), "rotated: {a:?} {b:?}");
    assert!(near(at(&s, member(&s, group, "Block")), [-400.0, 0.0]));
    run(&mut s, "mirror", json!({"ids": [group], "axis": [[0, 0], [0, 1000]]}));
    let (a, b) = ends(&s, member(&s, group, "Blocking Run"));
    assert!(near(a, [-100.0, 0.0]) && near(b, [-100.0, 1000.0]), "mirrored: {a:?} {b:?}");
    let copy = id(&run(&mut s, "copy", json!({"ids": [group], "by": [0, 2000]})));
    let (a, b) = ends(&s, member(&s, copy, "Blocking Run"));
    assert!(near(a, [-100.0, 2000.0]) && near(b, [-100.0, 3000.0]), "copied: {a:?} {b:?}");
    // A Generic Annotation stays out of groups: it is a mark, drawn over the detail.
    let mut mark = run_family();
    mark["name"] = json!("Mark");
    mark["category"] = json!("annotation");
    mark["options"] = json!({});
    mark["parameters"] = json!([{"name": "Length", "kind": "length", "value": 10}]);
    run(&mut s, "family", mark);
    let m = id(&run(&mut s, "annotation", json!({"family": "Mark", "view": "Level 1", "at": [0, 0]})));
    let e = refused(&mut s, "create_group", json!({"ids": [m]}));
    assert!(e.contains("can't be grouped"), "{e}");
}

#[test]
fn line_based_doesnt_change_while_the_familys_items_stand() {
    let (mut s, _) = placed([0.0, 0.0], [1000.0, 0.0]);
    let e = refused(
        &mut s,
        "family",
        json!({"name": "Blocking Run", "options": {"line_based": false}, "symbols": [{"line": [[0, 0], [100, 0]]}]}),
    );
    assert!(e.contains("1 placed") && e.contains("Delete them"), "{e}");
}
