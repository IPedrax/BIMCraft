//! Column families driven through commands: a family of category `column` placed by `column` between two levels, as tall as
//! they make it, and filed with the columns in views, schedules and IFC (docs/areas/families.md, "Column families").

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)] // A test: a fixture that fails is the test failing.

use bimcraft_core::element_json;
use bimcraft_core::engine::Session;
use bimcraft_core::geom::P2;
use bimcraft_core::model::{Component, Element, Id, Model};
use bimcraft_core::render;
use serde_json::{Value, json};

fn run(s: &mut Session, id: &str, p: Value) -> Value {
    s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"))
}

fn refused(s: &mut Session, id: &str, p: Value) -> String {
    let before = serde_json::to_value(&*s.model).unwrap();
    let e = match s.execute(id, &p) {
        Ok(v) => panic!("{id} {p} was taken: {v}"),
        Err(e) => e,
    };
    assert_eq!(serde_json::to_value(&*s.model).unwrap(), before, "{id} {p} refused, but the project changed");
    e
}

/// A porch column: a square shaft of `Width`, wider at its base and its cap, up to `Height`.
fn porch() -> Value {
    let block = |half: &str, from: &str, to: &str| {
        json!({"profile": [[format!("-({half})"), format!("-({half})")], [half, format!("-({half})")], [half, half], [format!("-({half})"), half]],
               "from": from, "to": to})
    };
    json!({"name": "Porch Column", "category": "column",
           "parameters": [{"name": "Width", "kind": "length", "value": 300}, {"name": "Height", "kind": "length", "value": 2400, "instance": true}],
           "types": {"10in": {"Width": 254}, "12in": {"Width": 304.8}},
           "forms": [block("Width / 2 + 50", "0", "200"), block("Width / 2", "200", "Height - 150"), block("Width / 2 + 50", "Height - 150", "Height")]})
}

/// Levels at 0, 3000 and 6000 and the porch column's family.
fn project() -> Session {
    let mut s = Session::new();
    let levels: Vec<Id> = s.model.levels().iter().map(|(id, _)| *id).collect();
    for (id, z) in levels.iter().zip([0.0, 3000.0, 6000.0]) {
        run(&mut s, "modify", json!({"id": id, "elevation": z}));
    }
    if s.model.levels().len() < 3 {
        run(&mut s, "level", json!({"name": "Roof", "elevation": 6000}));
    }
    run(&mut s, "family", porch());
    s
}

fn level(s: &Session, at: usize) -> Id {
    s.model.levels()[at].0
}

fn placed(s: &mut Session, p: Value) -> Id {
    let mut q = json!({"at": [0, 0], "family": "Porch Column"});
    q.as_object_mut().unwrap().extend(p.as_object().unwrap().clone());
    run(s, "column", q)["id"].as_u64().unwrap()
}

fn component(m: &Model, id: Id) -> &Component {
    match m.elements.get(id) {
        Some(Element::Component(c)) => c,
        other => panic!("{id} is no component: {other:?}"),
    }
}

/// How far up from its bottom column `id`'s forms reach, and where its bottom is.
fn stands(s: &Session, id: Id) -> (f64, f64) {
    let pieces = s.model.component_pieces(component(&s.model, id));
    let lo = pieces.iter().map(|p| p.bottom).fold(f64::MAX, f64::min);
    let hi = pieces.iter().map(|p| p.top).fold(f64::MIN, f64::max);
    (lo.round(), hi.round())
}

#[test]
fn it_stands_from_its_level_up_to_the_next_and_follows_both() {
    let mut s = project();
    let id = placed(&mut s, json!({}));
    assert_eq!(stands(&s, id), (0.0, 3000.0));
    let up = level(&s, 1);
    run(&mut s, "modify", json!({"id": up, "elevation": 3500}));
    assert_eq!(stands(&s, id), (0.0, 3500.0), "its cap goes up with the level");
    let ground = level(&s, 0);
    run(&mut s, "modify", json!({"id": ground, "elevation": -200}));
    assert_eq!(stands(&s, id), (-200.0, 3500.0));
    run(&mut s, "modify", json!({"id": id, "top_offset": -300, "base_offset": 100}));
    assert_eq!(stands(&s, id), (-100.0, 3200.0));
    run(&mut s, "undo", json!({}));
    assert_eq!(stands(&s, id), (-200.0, 3500.0));
}

#[test]
fn a_height_of_its_own_lets_its_top_go() {
    let mut s = project();
    let id = placed(&mut s, json!({"height": 2700, "type": "12in"}));
    assert_eq!(stands(&s, id), (0.0, 2700.0));
    let p = json!({"id": id, "top_level": level(&s, 2)});
    run(&mut s, "modify", p);
    assert_eq!(stands(&s, id), (0.0, 6000.0));
    run(&mut s, "modify", json!({"id": id, "height": 2500}));
    assert_eq!(stands(&s, id), (0.0, 2500.0));
    assert_eq!(component(&s.model, id).top_level, None);
    // To no level, it stays as tall as its levels made it.
    let p = json!({"id": id, "top_level": level(&s, 1)});
    run(&mut s, "modify", p);
    run(&mut s, "modify", json!({"id": id, "top_level": null}));
    assert_eq!(stands(&s, id), (0.0, 3000.0));
    let p = json!({"id": id, "top_level": level(&s, 1)});
    run(&mut s, "modify", p);
    let e = refused(&mut s, "modify", json!({"id": id, "params": {"Height": 2000}}));
    assert!(e.contains("its levels") && e.contains("height"), "{e}");
}

#[test]
fn a_column_needs_a_height_and_a_top_over_its_base() {
    let mut s = project();
    let mut f = porch();
    f["parameters"][1]["instance"] = json!(false);
    f["name"] = json!("Stiff");
    let e = refused(&mut s, "family", f);
    assert!(e.contains("`Height`"), "{e}");
    let e = refused(&mut s, "column", json!({"at": [0, 0], "family": "Porch Column", "base_offset": 3000}));
    assert!(e.contains("above its base"), "{e}");
    let chair = s.model.families.iter().find(|(_, f)| f.category == bimcraft_core::family::Category::Furniture).unwrap().0.clone();
    let e = refused(&mut s, "column", json!({"at": [0, 0], "family": chair}));
    assert!(e.contains("isn't a column family") && e.contains("Porch Column"), "{e}");
    let id = run(&mut s, "component", json!({"at": [0, 0], "family": chair}))["id"].as_u64().unwrap();
    let p = json!({"id": id, "top_level": level(&s, 1)});
    let e = refused(&mut s, "modify", p);
    assert!(e.contains("only a column"), "{e}");
}

#[test]
fn a_column_of_a_plain_type_is_put_on_a_family_and_back() {
    let mut s = project();
    let id = run(&mut s, "column", json!({"at": [1000, 2000], "angle": 30, "top_offset": -100}))["id"].as_u64().unwrap();
    let guid = s.model.guid(id);
    run(&mut s, "modify", json!({"id": id, "family": "Porch Column", "type": "12in"}));
    let c = component(&s.model, id);
    assert_eq!((c.at, c.angle, c.type_name.as_str()), (P2(1000.0, 2000.0), 30.0, "12in"));
    assert_eq!(stands(&s, id), (0.0, 2900.0));
    assert_eq!(s.model.guid(id), guid, "it is the same element");
    run(&mut s, "modify", json!({"id": id, "family": null, "type": "Round 300", "angle": 0}));
    let Some(Element::Column(c)) = s.model.elements.get(id) else { panic!("a column again") };
    assert_eq!((c.type_name.as_str(), c.angle, c.top_offset), ("Round 300", 0.0, -100.0));
    assert_eq!((s.model.guid(id), s.model.column_span(s.model.elements.get(id).unwrap())), (guid, (0.0, 2900.0)));
}

#[test]
fn it_is_filed_with_the_columns() {
    let mut s = project();
    let id = placed(&mut s, json!({"type": "12in"}));
    let plain = run(&mut s, "column", json!({"at": [3000, 0]}))["id"].as_u64().unwrap();
    let ids = |v: &Value| v["elements"].as_array().unwrap().iter().map(|e| e["id"].as_u64().unwrap()).collect::<Vec<_>>();
    assert_eq!(ids(&run(&mut s, "elements", json!({"category": "columns"}))), [id, plain]);
    assert!(ids(&run(&mut s, "elements", json!({"category": "component"}))).is_empty());
    let t = run(&mut s, "schedule", json!({"category": "columns", "fields": ["Id", "Family", "Type", "Width", "Depth", "Height"]}));
    let text = t["rows"].to_string();
    assert_eq!(t["rows"].as_array().unwrap().len(), 2, "{t}");
    assert!(text.contains("Porch Column") && text.contains("12in"), "{text}");
    let j = element_json(&s.model, id);
    assert_eq!((j["width"].as_f64(), j["depth"].as_f64(), j["height"].as_f64()), (Some(304.8), Some(304.8), Some(3000.0)), "{j}");
    // Base 404.8 square and 200 tall, shaft 304.8 by 2650, cap as the base and 150.
    let volume = (404.8_f64.powi(2) * 350.0 + 304.8_f64.powi(2) * 2650.0) / 1e9;
    assert!((j["volume_m3"].as_f64().unwrap() - volume).abs() < 1e-3, "{j}");
    // Hiding the columns of a view hides it.
    let inked = |s: &Session| render::plan(&s.model, level(s, 0), 400, 400).owners.iter().filter(|o| **o == Some(id)).count();
    assert!(inked(&s) > 0);
    let p = json!({"view": level(&s, 0), "hide": ["column"]});
    run(&mut s, "graphics", p);
    assert_eq!(inked(&s), 0);
}

#[test]
fn it_goes_to_ifc_as_a_column() {
    let mut s = project();
    let id = placed(&mut s, json!({}));
    run(&mut s, "modify", json!({"id": id, "params": {"Phase Created": "New Construction"}}));
    let text = bimcraft_core::ifc::export(&s.model);
    let line = text.lines().find(|l| l.contains("=IFCCOLUMN(")).unwrap_or_else(|| panic!("no column"));
    assert!(line.contains("'Porch Column:10in'") && line.contains(".COLUMN."), "{line}");
    assert!(text.contains("=IFCCOLUMNTYPE("), "its type is a column's");
    assert!(!text.contains("IFCBUILDINGELEMENTPROXY("));
    assert!(text.contains("'Pset_ColumnCommon'"), "its phase is in the columns' common set");
}

#[test]
fn it_is_copied_deleted_and_read_back_with_its_levels() {
    let mut s = project();
    let id = placed(&mut s, json!({"top_offset": -150}));
    let read = Model::from_json(&serde_json::to_string(&*s.model).unwrap()).unwrap();
    assert_eq!(component(&read, id), component(&s.model, id));
    let copy = run(&mut s, "copy", json!({"ids": [id], "by": [2000, 0]}));
    let made = copy["ids"][0].as_u64().unwrap_or_else(|| panic!("{copy}"));
    assert_eq!(stands(&s, made), (0.0, 2850.0));
    // Refiled as another category, its column stays as tall as it stood, held to no level.
    let mut f = porch();
    f["category"] = json!("generic");
    f["replace"] = json!(true);
    run(&mut s, "family", f);
    assert_eq!(stands(&s, id), (0.0, 2850.0));
    assert_eq!(component(&s.model, id).top_level, None);
}

#[test]
fn many_of_one_height_share_one_shape() {
    let mut s = project();
    let a = placed(&mut s, json!({}));
    let b = placed(&mut s, json!({"at": [2000, 0]}));
    let up = level(&s, 1);
    run(&mut s, "modify", json!({"id": up, "elevation": 3333.3}));
    assert_eq!(component(&s.model, a).params, component(&s.model, b).params);
}

/// The plan of level 0 at 1 px a mm round the origin, `half` mm each way.
fn plan(s: &Session, half: u32) -> render::Drawing {
    let view = render::View {
        width: 2 * half,
        height: 2 * half,
        cx: 0.0,
        cy: 0.0,
        scale: 1.0,
        ..render::plan_fit(&s.model, level(s, 0), 100, 100, false)
    };
    render::draw(&s.model, level(s, 0), view)
}

/// The widest span across x of what the plan inks of `id` in part `part`.
fn width_of(d: &render::Drawing, id: Id, part: render::Part) -> f64 {
    let xs: Vec<f32> = (0..d.prims.len())
        .filter(|&i| d.owners[i] == Some(id) && d.parts[i] == part)
        .flat_map(|i| d.prims[i].points())
        .map(|(x, _)| x)
        .collect();
    let (lo, hi) = xs.iter().fold((f32::MAX, f32::MIN), |(a, b), x| (a.min(*x), b.max(*x)));
    f64::from((hi - lo).round())
}

#[test]
fn a_plan_cuts_its_shaft_and_shows_its_base_not_its_cap() {
    let mut s = project();
    let mut f = porch();
    // A cap far wider than the base, over the cut plane.
    f["forms"][2]["profile"] = json!([[-400, -400], [400, -400], [400, 400], [-400, 400]]);
    f["replace"] = json!(true);
    run(&mut s, "family", f);
    let id = placed(&mut s, json!({"type": "10in"}));
    let d = plan(&s, 600);
    assert_eq!(width_of(&d, id, render::Part::Cut), 254.0, "its shaft, cut");
    assert_eq!(width_of(&d, id, render::Part::Projection), 354.0, "its base, seen; its cap is over the cut");
    // In a wall, the wall's layers stop at it, as they do at the project's own columns.
    let blank = plan(&s, 600).prims.len();
    run(&mut s, "wall", json!({"points": [[-3000, 0], [3000, 0]]}));
    assert!(plan(&s, 600).prims.len() > blank);
}

#[test]
fn a_turned_column_of_one_form_shows_its_foot_round_its_shaft() {
    let mut s = project();
    // One solid: 200 in radius up to 100, 120 above it.
    run(
        &mut s,
        "family",
        json!({"name": "Turned", "category": "column",
        "parameters": [{"name": "Height", "kind": "length", "value": 2400, "instance": true}], "types": {"A": {}},
        "forms": [{"code": "cylinder(200, 100) + cylinder(120, p.Height)"}]}),
    );
    let id = run(&mut s, "column", json!({"at": [0, 0], "family": "Turned"}))["id"].as_u64().unwrap();
    let d = plan(&s, 600);
    assert!((width_of(&d, id, render::Part::Cut) - 240.0).abs() <= 1.0);
    assert!((width_of(&d, id, render::Part::Projection) - 400.0).abs() <= 1.0);
}

#[test]
fn a_level_its_top_is_held_to_goes_as_it_does_for_the_projects_own_columns() {
    let outcome = |family: bool| {
        let mut s = project();
        let up = level(&s, 1);
        let p = if family { json!({"at": [0, 0], "family": "Porch Column"}) } else { json!({"at": [0, 0]}) };
        run(&mut s, "column", p);
        let columns = |s: &mut Session| run(s, "elements", json!({"category": "column"}))["elements"].as_array().unwrap().len();
        let r = s.execute("delete", &json!({"ids": [up]}));
        (r.is_ok(), columns(&mut s))
    };
    assert_eq!(outcome(true), outcome(false));
}

#[test]
fn matching_a_column_gives_the_others_its_kind() {
    let mut s = project();
    let family = placed(&mut s, json!({"type": "12in"}));
    let plain = run(&mut s, "column", json!({"at": [3000, 0]}))["id"].as_u64().unwrap();
    run(&mut s, "match_properties", json!({"from": family, "ids": [plain]}));
    assert_eq!(component(&s.model, plain).type_name, "12in");
    let round = run(&mut s, "column", json!({"at": [6000, 0], "type": "Round 300"}))["id"].as_u64().unwrap();
    run(&mut s, "match_properties", json!({"from": round, "ids": [plain, family]}));
    assert!([plain, family].iter().all(|id| matches!(s.model.elements.get(*id), Some(Element::Column(c)) if c.type_name == "Round 300")));
}
