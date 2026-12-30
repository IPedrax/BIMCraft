//! Drafting views: drawings of the project's own, in their own 2D coordinates, showing no model; their annotation, their
//! place on a sheet, Revit's Replace View and reference callouts, driven through commands as a front end drives them.

use serde_json::{Value, json};

use crate::engine::Session;
use crate::model::{Element, Id};

fn run(s: &mut Session, c: &str, p: Value) -> Value {
    s.execute(c, &p).unwrap_or_else(|e| panic!("{c} {p}: {e}"))
}

fn err(s: &mut Session, c: &str, p: Value) -> String {
    s.execute(c, &p).err().unwrap_or_else(|| panic!("{c} {p} was accepted"))
}

fn id_of(v: &Value) -> Id {
    v["id"].as_u64().unwrap_or_else(|| panic!("no id in {v}"))
}

/// A room of walls on Level 1, so a callout has a parent that shows something.
fn house() -> Session {
    let mut s = Session::new();
    run(&mut s, "wall", json!({"points": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]], "closed": true}));
    s
}

#[test]
fn a_drafting_view_is_made_in_its_own_coordinates() {
    let mut s = Session::new();
    let made = run(&mut s, "drafting_view", json!({"name": "Roof edge", "scale": 5}));
    let id = id_of(&made);
    let Some(Element::DraftingView(v)) = s.model.elements.get(id) else { panic!("{id} isn't a drafting view") };
    assert_eq!((v.name.as_str(), v.scale, v.number.as_str()), ("Roof edge", 5.0, "DR-01"));
    // A second one takes the next number.
    let second = run(&mut s, "drafting_view", json!({}));
    assert_eq!(second["number"].as_str(), Some("DR-02"));
    // Its scale is its own, and is changed with `drafting_view` or `scale`.
    let changed = run(&mut s, "drafting_view", json!({"id": id, "scale": 10, "name": "Roof edge"}));
    assert_eq!(changed["scale"].as_f64(), Some(10.0));
}

#[test]
fn its_annotation_is_in_its_coordinates_and_draws() {
    let mut s = Session::new();
    let view = id_of(&run(&mut s, "drafting_view", json!({"name": "Edge"})));
    run(&mut s, "detail_line", json!({"view": view, "start": [0, 0], "end": [1000, 0]}));
    run(&mut s, "detail_line", json!({"view": view, "start": [0, 500], "end": [1000, 500]}));
    run(
        &mut s,
        "filled_region",
        json!({"view": view, "sketch": [{"points": [[0, 0], [1000, 0], [1000, 1000], [0, 1000]], "closed": true}]}),
    );
    run(&mut s, "text", json!({"view": view, "at": [0, 900], "text": "Membrane"}));
    let lines: Vec<Id> = s
        .model
        .elements
        .iter()
        .filter(|(_, e)| matches!(e, Element::DetailLine(l) if s.model.same(l.view, view)))
        .map(|(id, _)| *id)
        .collect();
    assert_eq!(lines.len(), 2);
    // A dimension between its two detail lines is allowed, and is anchored to the view.
    let d = run(&mut s, "dimension", json!({"view": view, "refs": [{"id": lines[0]}, {"id": lines[1]}], "at": [500, 500]}));
    let id = id_of(&d);
    let Some(Element::Dimension(dim)) = s.model.elements.get(id) else { panic!("{id} isn't a dimension") };
    assert_eq!(dim.view, Some(s.model.guid(view)));
    // A wall isn't in a drafting view: the dimension refuses it.
    err(&mut s, "dimension", json!({"view": view, "refs": [{"id": 1}], "at": [100, 100]}));
}

#[test]
fn it_draws_in_the_annotations_pens_at_any_scale() {
    use crate::pen::Pen;
    use crate::render::{Drawing, Prim, View, drafting, drafting_at, sketch};

    let mut s = Session::new();
    run(&mut s, "line_style", json!({"name": "Outline", "pen": 4}));
    let view = id_of(&run(&mut s, "drafting_view", json!({"scale": 10})));
    let line = id_of(&run(&mut s, "detail_line", json!({"view": view, "start": [0, 0], "end": [400, 0], "style": "Outline"})));
    let square = json!([{"points": [[0, 100], [400, 100], [400, 300], [0, 300]], "closed": true}]);
    let region = id_of(&run(&mut s, "filled_region", json!({"view": view, "sketch": square, "line_style": "Outline"})));
    let width = |d: &Drawing, id: Id| {
        let mut drawn = d.prims.iter().zip(&d.owners);
        drawn
            .find_map(|(p, owner)| if let (Prim::Line { width, .. }, true) = (p, *owner == Some(id)) { Some(*width) } else { None })
            .unwrap()
    };
    let check = |s: &Session, scale: f64| {
        let m = &s.model;
        let mm = m.line_weights().at(scale).mm(Pen(4), true);
        assert_ne!(mm, m.line_weights().at(scale).mm(Pen(4), false), "the model's pen is another width at 1 : {scale}");
        let window = View { angle: 0.0, scale: 0.5, cx: 200.0, cy: 100.0, width: 800, height: 600 };
        let paper = View { scale: crate::sheet::DENSITY / scale, ..window };
        for id in [line, region] {
            let drawn = sketch(m, window, id, m.elements.get(id).unwrap());
            for (what, got, want) in [
                ("in the window", width(&drafting(m, view, window), id), mm * scale * window.scale),
                ("being drawn", width(&drawn, id), mm * scale * window.scale),
                ("on a sheet", width(&drafting_at(m, view, paper, 1.0), id), mm * crate::sheet::DENSITY),
            ] {
                assert!((f64::from(got) - want).abs() < 1e-4, "{id} {what} at 1 : {scale}: {got}, not {want}");
            }
        }
    };
    check(&s, 10.0);
    run(&mut s, "drafting_view", json!({"id": view, "scale": 25}));
    check(&s, 25.0);
    // The project's own annotation pens.
    run(&mut s, "line_weights", json!({"annotation": vec![0.5; 16]}));
    check(&s, 25.0);
}

#[test]
fn a_drafting_view_goes_on_a_sheet_and_prints() {
    let mut s = Session::new();
    let view = id_of(&run(&mut s, "drafting_view", json!({"name": "Edge"})));
    run(&mut s, "detail_line", json!({"view": view, "start": [0, 0], "end": [2000, 0]}));
    let sheet = id_of(&run(&mut s, "sheet", json!({"number": "A3-01", "name": "Details"})));
    let placed = run(&mut s, "place", json!({"sheet": sheet, "view": view}));
    assert!(placed["at"].is_array());
    let on = s.model.on_sheet(sheet);
    assert!(on.iter().any(|id| matches!(s.model.elements.get(*id), Some(Element::Viewport(v)) if s.model.same(v.view, view))));
    // The view's own drawing has something in it.
    assert!(crate::render::drafting_extent(&s.model, view).is_some());
}

#[test]
fn replace_view_puts_another_view_in_its_place() {
    let mut s = house();
    let drafting = id_of(&run(&mut s, "drafting_view", json!({"name": "Placeholder"})));
    let sheet = id_of(&run(&mut s, "sheet", json!({"number": "A3-01"})));
    let port = id_of(&run(&mut s, "place", json!({"sheet": sheet, "view": drafting})));
    let callout = id_of(&run(&mut s, "detail_view", json!({"parent": "Level 1", "region": [[1000, 1000], [3000, 3000]]})));
    let reply = run(&mut s, "replace_view", json!({"sheet": sheet, "view": drafting, "with": callout}));
    assert_eq!(reply["to"].as_u64(), Some(callout));
    let Some(Element::Viewport(v)) = s.model.elements.get(port) else { panic!("the viewport is gone") };
    assert_eq!(v.view, s.model.guid(callout));
    // The drafting view stays in the project, unplaced, with `delete_source` off.
    assert!(matches!(s.model.elements.get(drafting), Some(Element::DraftingView(_))));
    // And goes with it on.
    run(&mut s, "replace_view", json!({"sheet": sheet, "view": callout, "with": drafting, "delete_source": true}));
    assert!(s.model.elements.get(callout).is_none());
}

#[test]
fn a_reference_callout_opens_a_drafting_view() {
    let mut s = house();
    let drafting = id_of(&run(&mut s, "drafting_view", json!({"name": "Roof edge"})));
    let made = run(&mut s, "detail_view", json!({"parent": "Level 1", "region": [[1000, 1000], [3000, 3000]], "drafting": drafting}));
    let id = id_of(&made);
    let Some(Element::DetailView(v)) = s.model.elements.get(id) else { panic!("{id} isn't a callout") };
    assert_eq!(v.target, Some(s.model.guid(drafting)));
    // It has no drawing of its own, so it isn't placed.
    let sheet = id_of(&run(&mut s, "sheet", json!({"number": "A3-01"})));
    err(&mut s, "place", json!({"sheet": sheet, "view": id}));
    // Deleting the view takes the mark.
    run(&mut s, "delete", json!({"ids": [drafting]}));
    assert!(s.model.elements.get(id).is_none());
}

#[test]
fn insert_takes_the_selected_drafting_views_own_drawing_once() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("details.bimc");
    let mut bank = Session::new();
    let view = id_of(&run(&mut bank, "drafting_view", json!({"name": "Edge"})));
    let line = id_of(&run(&mut bank, "detail_line", json!({"view": view, "start": [0, 0], "end": [400, 0]})));
    let note = id_of(&run(&mut bank, "text", json!({"view": view, "at": [0, 100], "text": "Edge flashing"})));
    let refs = json!([{"id": line, "point": "start"}, {"id": line, "point": "end"}]);
    let params = json!({"view": view, "kind": "linear", "orient": "horizontal", "at": [200, -100], "refs": refs});
    let dim = id_of(&run(&mut bank, "dimension", params));
    let other = id_of(&run(&mut bank, "drafting_view", json!({"name": "Base"})));
    run(&mut bank, "text", json!({"view": other, "at": [0, 0], "text": "Not part of Edge"}));
    let sheet = id_of(&run(&mut bank, "sheet", json!({"number": "A101"})));
    run(&mut bank, "place", json!({"sheet": sheet, "view": view}));
    run(&mut bank, "save", json!({"path": path}));

    let mut s = Session::new();
    let first = run(&mut s, "insert", json!({"path": path, "ids": [view]}));
    let again = run(&mut s, "insert", json!({"path": path, "ids": [view, line], "with_contents": true}));
    for result in [&first, &again] {
        let ids = &result["ids"];
        assert_eq!(ids.as_object().unwrap().len(), 4, "{result}");
        let here = |id: Id| ids[id.to_string()].as_u64().unwrap();
        for child in [line, note, dim] {
            let e = s.model.elements.get(here(child)).unwrap();
            assert_eq!(s.model.annotation_plan(e), Some(s.model.guid(here(view))));
        }
        let Some(Element::Dimension(d)) = s.model.elements.get(here(dim)) else { panic!() };
        assert_eq!(d.refs.len(), 2);
        assert!(d.refs.iter().all(|r| r.id == s.model.guid(here(line))));
    }
    assert_eq!(again["copies"].as_array().unwrap().len(), 4);
    run(&mut s, "undo", json!({}));
    assert!(s.model.elements.contains_key(bank.model.guid(note)));
    assert!(!s.model.elements.contains_key(again["ids"][view.to_string()].as_u64().unwrap()));
    run(&mut s, "undo", json!({}));
    assert!(!s.model.elements.contains_key(bank.model.guid(view)));

    // Following one annotation's reference to its owner must never select the rest of the drawing.
    let single = run(&mut s, "insert", json!({"path": path, "ids": [note]}));
    assert_eq!(single["ids"].as_object().unwrap().len(), 2);
    assert!(single["ids"][view.to_string()].is_number());
    run(&mut s, "undo", json!({}));
    let empty = run(&mut s, "insert", json!({"path": path, "ids": [view], "with_contents": false}));
    assert_eq!(empty["ids"].as_object().unwrap().len(), 1);
    err(&mut s, "insert", json!({"path": path, "ids": [view], "with_contents": "yes"}));
}

#[test]
fn its_duplicate_brings_its_annotation() {
    let mut s = Session::new();
    let view = id_of(&run(&mut s, "drafting_view", json!({"name": "Edge"})));
    run(&mut s, "detail_line", json!({"view": view, "start": [0, 0], "end": [1000, 0]}));
    run(&mut s, "text", json!({"view": view, "at": [0, 500], "text": "Note"}));
    let copy = id_of(&run(&mut s, "duplicate_view", json!({"view": view})));
    let notes = s
        .model
        .elements
        .values()
        .filter(|e| match e {
            Element::DetailLine(l) => s.model.same(l.view, copy),
            Element::Text(n) => s.model.same(n.view, copy),
            _ => false,
        })
        .count();
    assert_eq!(notes, 2);
}

#[test]
fn a_duplicates_dimension_measures_the_duplicates_own_lines() {
    let mut s = Session::new();
    let view = id_of(&run(&mut s, "drafting_view", json!({"name": "Edge"})));
    let a = run(&mut s, "detail_line", json!({"view": view, "start": [0, 0], "end": [1000, 0]}));
    let b = run(&mut s, "detail_line", json!({"view": view, "start": [0, 500], "end": [1000, 500]}));
    let line = |v: &Value| v["id"].as_u64().or_else(|| v["ids"][0].as_u64()).unwrap_or_else(|| panic!("no id in {v}"));
    run(&mut s, "dimension", json!({"view": view, "refs": [{"id": line(&a)}, {"id": line(&b)}], "at": [500, 250]}));
    let copy = id_of(&run(&mut s, "duplicate_view", json!({"view": view})));
    // The old view goes, and the copy is whole without it.
    run(&mut s, "delete", json!({"ids": [view]}));
    let of = |want: &str| s.model.elements.values().filter(|e| e.category() == want).count();
    assert_eq!((of("line"), of("dimension")), (2, 1));
    let dim = s.model.elements.values().find_map(|e| match e {
        Element::Dimension(d) => Some(d),
        _ => None,
    });
    assert!(dim.is_some_and(|d| d.view == Some(s.model.guid(copy)) && d.level == s.model.guid(copy)));
}

#[test]
fn a_drafting_view_draws_its_details_in_their_order() {
    let mut s = Session::new();
    let view = id_of(&run(&mut s, "drafting_view", json!({"name": "Edge"})));
    let region = json!({"view": view, "sketch": [{"points": [[0, 0], [1000, 0], [1000, 1000], [0, 1000]], "closed": true}]});
    let region = run(&mut s, "filled_region", region)["id"].as_u64().unwrap();
    run(&mut s, "detail_line", json!({"view": view, "start": [0, 500], "end": [1000, 500]}));
    let order = |s: &Session| {
        let d = crate::render::drafting(&s.model, view, crate::render::drafting_fit(&s.model, view, 400, 400));
        let last = d.owners.iter().rev().find_map(|o| *o);
        last == Some(region)
    };
    assert!(!order(&s), "the line over the region, as placed");
    run(&mut s, "arrange", json!({"ids": [region], "to": "front"}));
    assert!(order(&s), "the region over the line, brought to the front");
}

#[test]
fn the_browser_lists_drafting_views_and_what_a_reference_callout_opens() {
    use crate::browser::{Opens, RowKind, Tree, rows};
    let mut s = house();
    let view = id_of(&run(&mut s, "drafting_view", json!({"name": "Roof edge"})));
    let mark = id_of(&run(&mut s, "detail_view", json!({"parent": "Level 1", "region": [[1000, 1000], [3000, 3000]], "drafting": view})));
    run(&mut s, "drafting_view", json!({"id": view, "name": "Eave"}));
    let found: Vec<_> = rows(&s.model, Tree::Views).into_iter().filter(|r| r.opens == Opens::Drafting(view)).collect();
    let kinds: Vec<_> = found.iter().map(|r| (r.kind, r.element, r.name.as_str())).collect();
    assert_eq!(kinds, [(RowKind::Callout, Some(mark), "Eave"), (RowKind::Drafting, Some(view), "Eave")]);
}

#[test]
fn a_project_opens_on_a_drafting_view() {
    let mut s = Session::new();
    let view = id_of(&run(&mut s, "drafting_view", json!({"name": "Edge"})));
    run(&mut s, "starting_view", json!({"kind": "section", "view": view}));
    let start = s.model.starting_view.as_ref().and_then(|v| v.resolve(&s.model));
    assert_eq!(start, Some(crate::starting_view::Open::Section(view)));
}
