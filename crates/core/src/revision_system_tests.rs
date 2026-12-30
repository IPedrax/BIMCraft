//! Revision systems (several lists in one project, one of them current) and the Revision Register of a sheet list, driven
//! through commands.

use serde_json::{Value, json};

use crate::engine::Session;
use crate::model::{Element, Id};
use crate::revision_tests::{cloud, id_of, read, refused, revision, run, sheets};
use crate::schedule;

/// What the current system lists: each revision's number and description.
fn listed(s: &mut Session, p: Value) -> Vec<(String, String)> {
    let said = |r: &Value, k: &str| r[k].as_str().unwrap_or_default().to_string();
    let r = run(s, "revisions", p);
    r["revisions"].as_array().into_iter().flatten().map(|r| (said(r, "number"), said(r, "description"))).collect()
}

fn pairs(of: &[(&str, &str)]) -> Vec<(String, String)> {
    of.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect()
}

/// The clouds and the tags plan `level` draws.
fn drawn(s: &Session, level: Id) -> (usize, usize) {
    let d = crate::render::plan(&s.model, level, 800, 600);
    let all: std::collections::BTreeSet<Id> = d.owners.iter().flatten().copied().collect();
    let is = |id: &Id, tag: bool| match s.model.elements.get(*id) {
        Some(Element::DetailLine(l)) => !tag && l.cloud.is_some(),
        Some(Element::Tag(_)) => tag,
        _ => false,
    };
    (all.iter().filter(|id| is(id, false)).count(), all.iter().filter(|id| is(id, true)).count())
}

/// A project with a revision, `Concept`, whose cloud is on A1, and a system `Construction`, current, with nothing in it.
fn two() -> (Session, Id, Id) {
    let (mut s, level) = sheets();
    let concept = revision(&mut s, "Concept");
    cloud(&mut s, json!(level), 1000.0, 1000.0, json!({}));
    run(&mut s, "revision_system", json!({"name": "Construction", "current": true}));
    (s, level, concept)
}

#[test]
fn a_project_starts_with_one_system_which_its_revisions_are_of() {
    let mut s = Session::new();
    let r = run(&mut s, "revision", json!({"description": "a"}));
    assert_eq!(r["system"], "Main");
    let all = run(&mut s, "revision_system", json!({}));
    assert_eq!(all["current"], "Main");
    assert_eq!(all["systems"], json!([{"name": "Main", "revisions": 1, "clouds": 0, "issued": 0}]));
}

#[test]
fn switching_hides_the_other_systems_revisions_clouds_and_tags_and_brings_them_back() {
    let (mut s, level, _) = two();
    assert_eq!(drawn(&s, level), (0, 0), "Concept's cloud and tag are hidden");
    assert!(listed(&mut s, json!({})).is_empty() && listed(&mut s, json!({"sheet": "A1"})).is_empty());
    let a1 = s.model.sheet_numbered("A1").unwrap();
    assert_eq!(s.model.sheet_revision(a1), "");
    // Its own revisions count from 1 again, and a new cloud is on one of them.
    revision(&mut s, "For construction");
    cloud(&mut s, json!(level), 3000.0, 1000.0, json!({}));
    assert_eq!(drawn(&s, level), (1, 1));
    assert_eq!(listed(&mut s, json!({"sheet": "A1"})), pairs(&[("1", "For construction")]));
    run(&mut s, "revision_system", json!({"name": "Main", "current": true}));
    assert_eq!(drawn(&s, level), (1, 1));
    assert_eq!(listed(&mut s, json!({"sheet": "A1"})), pairs(&[("1", "Concept")]));
    assert_eq!(listed(&mut s, json!({"system": "Construction"})), pairs(&[("1", "For construction")]));
}

#[test]
fn a_cloud_starts_a_revision_in_the_current_system_though_another_has_one_open() {
    let (mut s, level, concept) = two();
    let c = cloud(&mut s, json!(level), 3000.0, 1000.0, json!({}));
    let r = run(&mut s, "revisions", json!({}));
    assert_eq!(r["revisions"].as_array().map(Vec::len), Some(1));
    assert_eq!(r["revisions"][0]["system"], "Construction");
    assert_ne!(id_of(&r["revisions"][0]), concept);
    assert!(s.model.cloud(c).is_some());
}

#[test]
fn each_system_counts_moves_and_names_its_own_revisions() {
    let (mut s, _, concept) = two();
    let (a, b) = (revision(&mut s, "a"), revision(&mut s, "b"));
    let row = run(&mut s, "revision_move", json!({"id": b, "to": 1}));
    assert_eq!((row["sequence"].as_u64(), row["number"].as_str()), (Some(1), Some("1")));
    assert_eq!(listed(&mut s, json!({})), pairs(&[("1", "b"), ("2", "a")]));
    assert_eq!(listed(&mut s, json!({"system": "Main"})), pairs(&[("1", "Concept")]), "another system's list stays");
    refused(&mut s, "revision_move", json!({"id": b, "to": 3}));
    // A number means the current system's; one typed in another is no clash.
    assert_eq!(id_of(&run(&mut s, "revision", json!({"id": "1", "date": "today"}))), b);
    run(&mut s, "revision", json!({"id": concept, "number": "C1"}));
    run(&mut s, "revision", json!({"id": a, "number": "C1"}));
    refused(&mut s, "revision", json!({"id": b, "number": "C1"}));
    refused(&mut s, "revision_merge", json!({"id": concept, "into": a}));
}

#[test]
fn an_issued_revision_keeps_its_row_whatever_system_is_current() {
    for by_sheet in [false, true] {
        let (mut s, level) = sheets();
        run(&mut s, "revision_settings", json!({"by_sheet": by_sheet}));
        let a = revision(&mut s, "a");
        cloud(&mut s, json!(level), 1000.0, 1000.0, json!({}));
        run(&mut s, "revision", json!({"id": a, "issued": true}));
        run(&mut s, "revision_system", json!({"name": "Tender", "current": true}));
        revision(&mut s, "t");
        cloud(&mut s, json!(level), 3000.0, 1000.0, json!({}));
        run(&mut s, "revision_system", json!({"name": "Main", "current": true}));
        assert_eq!(listed(&mut s, json!({"sheet": "A1"})), pairs(&[("1", "a")]));
        refused(&mut s, "revision", json!({"id": a, "system": "Tender"}));
        refused(&mut s, "revision_system", json!({"name": "Main", "delete": true, "clouds": true}));
    }
}

#[test]
fn a_system_is_renamed_duplicated_and_deleted() {
    let (mut s, level, concept) = two();
    run(&mut s, "revision", json!({"id": concept, "date": "2026-01-05", "issued": true}));
    run(&mut s, "revision_system", json!({"name": "Main", "rename": "Design"}));
    assert_eq!(listed(&mut s, json!({"system": "Design"})), pairs(&[("1", "Concept")]));
    // The copy has the rows, open and on no sheet; the clouds stay with the one copied.
    let copy = run(&mut s, "revision_system", json!({"name": "Design", "duplicate": "Design 2", "current": true}));
    assert_eq!(copy["name"], "Design 2");
    let row = run(&mut s, "revisions", json!({}))["revisions"][0].clone();
    assert_eq!((&row["description"], &row["date"], &row["issued"]), (&json!("Concept"), &json!("2026-01-05"), &json!(false)));
    assert_eq!((&row["clouds"], &row["sheets"]), (&json!(0), &json!([])));
    assert_ne!(id_of(&row), concept);
    // Deleted, the current one leaves the first there is.
    run(&mut s, "revision_system", json!({"name": "Design 2", "delete": true}));
    let all = run(&mut s, "revision_system", json!({}));
    assert_eq!(all["current"], "Construction");
    run(&mut s, "revision", json!({"id": concept, "issued": false}));
    // One with clouds asks for them to go too.
    let e = refused(&mut s, "revision_system", json!({"name": "Design", "delete": true}));
    assert!(e.contains("clouds: true"), "{e}");
    run(&mut s, "revision_system", json!({"name": "Design", "delete": true, "clouds": true}));
    assert!(s.model.rare(crate::revisions::CLOUD).is_empty() && s.model.revisions.is_empty());
    let e = refused(&mut s, "revision_system", json!({"name": "Construction", "delete": true}));
    assert!(e.contains("one"), "{e}");
    run(&mut s, "undo", json!({}));
    run(&mut s, "revision_system", json!({"name": "Design", "current": true}));
    assert_eq!(drawn(&s, level), (1, 1));
    for p in [
        json!({"name": "Nothing", "rename": "X"}),
        json!({"name": "Nothing", "duplicate": "X"}),
        json!({"name": "Nothing", "delete": true}),
        json!({"name": "Design", "rename": "Construction"}),
        json!({"name": "Design", "duplicate": "Construction"}),
        json!({"name": " "}),
        json!({"name": "a\nb"}),
        json!({"current": true}),
    ] {
        refused(&mut s, "revision_system", p);
    }
}

#[test]
fn systems_are_saved_and_a_file_from_before_them_has_its_revisions_in_one() {
    let (mut s, _, _) = two();
    revision(&mut s, "For construction");
    let back = read(&s.model);
    assert!(back.revisions == s.model.revisions && back.revision_systems == s.model.revision_systems);
    assert_eq!(back.revision_system, "Construction");
    // By GUID in the file, as every library entry is.
    let mut v: Value = serde_json::from_str(&s.model.to_json().unwrap()).unwrap();
    assert_ne!(v["revision_system"], "Construction");
    let old = v.as_object_mut().unwrap();
    old.remove("revision_systems");
    old.remove("revision_system");
    old.insert("format".into(), json!(58));
    old["revisions"].as_array_mut().unwrap().iter_mut().for_each(|r| _ = r.as_object_mut().unwrap().remove("system"));
    old["library"].as_object_mut().unwrap().retain(|_, e| e["kind"] != "revision-system");
    let (m, _) = crate::model::Model::read(&v.to_string()).unwrap();
    assert_eq!(m.revision_system, "Main");
    assert!(m.revisions.len() == 2 && m.revisions.iter().all(|r| r.system == "Main"));
    m.check().unwrap();
}

#[test]
fn schedules_of_revisions_and_of_clouds_list_the_current_system() {
    let (mut s, level, _) = two();
    revision(&mut s, "For construction");
    cloud(&mut s, json!(level), 3000.0, 1000.0, json!({}));
    let column = |s: &Session, of: &str, field: &str| -> Vec<Value> {
        let sc: crate::model::Schedule = serde_json::from_value(json!({"name": "x", "of": of, "fields": [{"name": field}]})).unwrap();
        schedule::table(&s.model, &sc).unwrap().rows.concat()
    };
    assert_eq!(column(&s, "revision", "Description"), [json!("For construction")]);
    assert_eq!(column(&s, "revisioncloud", "Revision Description"), [json!("For construction")]);
    run(&mut s, "revision_system", json!({"name": "Main", "current": true}));
    assert_eq!(column(&s, "revision", "Description"), [json!("Concept")]);
    assert_eq!(column(&s, "revisioncloud", "Revision Description"), [json!("Concept")]);
}

/// A sheet list of Number and the register, as `field` has it: its headings and its rows.
fn register(s: &mut Session, field: Value) -> (Vec<String>, Vec<Vec<Value>>) {
    let mut f = json!({"name": "Revision Register"});
    for (k, v) in field.as_object().into_iter().flatten() {
        f[k] = v.clone();
    }
    let t = run(s, "schedule", json!({"category": "sheet", "fields": ["Number", f]}));
    let id = t["id"].as_u64().unwrap();
    let Some(Element::Schedule(sc)) = s.model.elements.get(id).cloned() else { panic!("a schedule") };
    let t = schedule::table_kept(&s.model, Some(id), &sc).unwrap();
    assert_eq!(schedule::columns_of(&s.model, &sc, false).len(), t.columns.len());
    (t.columns.iter().map(|c| c.heading.clone()).collect(), t.rows.clone())
}

/// A project of three revisions: the first's cloud on A1, the second added to both sheets, the third on neither.
fn three() -> Session {
    let (mut s, level) = sheets();
    run(&mut s, "revision", json!({"description": "Permit", "date": "2026-01-05"}));
    cloud(&mut s, json!(level), 1000.0, 1000.0, json!({}));
    run(&mut s, "revision", json!({"description": "Tender", "date": "2026-02-05", "add_to": ["A1", "A2"]}));
    run(&mut s, "revision", json!({"date": "2026-03-05"}));
    s
}

#[test]
fn a_revision_register_has_a_column_for_each_revision_with_its_number_on_each_sheet() {
    let mut s = three();
    let (heads, rows) = register(&mut s, json!({}));
    // One with no description goes by its date.
    assert_eq!(heads, ["Number", "Permit", "Tender", "2026-03-05"]);
    let (a, b) = (json!(["A1", "1", "2", null]), json!(["A2", null, "2", null]));
    assert_eq!(json!(rows), json!([a, b]));
    let (heads, _) = register(&mut s, json!({"register": "date", "heading": "Revisions"}));
    assert_eq!(heads, ["Number", "2026-01-05", "2026-02-05", "2026-03-05"]);
    // Numbered by sheet, each sheet says its own.
    run(&mut s, "revision_settings", json!({"by_sheet": true}));
    let (_, rows) = register(&mut s, json!({}));
    assert_eq!(json!(rows), json!([["A1", "1", "2", null], ["A2", null, "1", null]]));
}

#[test]
fn a_register_grows_with_the_list_and_follows_the_system() {
    let mut s = three();
    assert_eq!(register(&mut s, json!({})).0.len(), 4);
    run(&mut s, "revision", json!({"description": "Late", "add_to": ["A2"]}));
    let (heads, rows) = register(&mut s, json!({}));
    assert_eq!((heads.last().map(String::as_str), &rows[1][4]), (Some("Late"), &json!("4")));
    run(&mut s, "revision_system", json!({"name": "Construction", "current": true}));
    // With no revisions, its one column stands empty.
    let (heads, rows) = register(&mut s, json!({}));
    assert_eq!((heads, json!(rows)), (vec!["Number".into(), "Revision Register".into()], json!([["A1", null], ["A2", null]])));
}

#[test]
fn a_registers_heading_stands_over_its_columns_and_its_looks_are_all_theirs() {
    let mut s = three();
    register(&mut s, json!({"heading": "Revisions", "width_mm": 12.0, "heading_orientation": "vertical"}));
    let id = schedule::standard_id(&s.model, "sheet").unwrap();
    let Some(Element::Schedule(sc)) = s.model.elements.get(id).cloned() else { panic!("a schedule") };
    let t = schedule::table(&s.model, &sc).unwrap();
    assert_eq!(schedule::columns_of(&s.model, &sc, false), [0, 1, 1, 1]);
    assert!(t.columns[1..].iter().all(|c| c.over.as_deref() == Some("Revisions") && c.width_mm == Some(12.0)));
    // What a conditional format says of the register it says of each of its columns.
    let rules = [serde_json::from_value(json!({"field": "Revision Register", "op": "equals", "value": "2", "bold": true})).unwrap()];
    let look = |v: &str| schedule::cell_look(&rules, &t.columns[2].field, t.columns[2].kind, &json!(v), s.model.units).bold;
    assert!(look("2") && !look("1"));
}

#[test]
fn a_register_sorts_and_filters_by_the_sheets_numbers_and_goes_to_a_file() {
    let mut s = three();
    let p = json!({"category": "sheet", "fields": ["Number", "Revision Register"],
        "filters": [{"field": "Revision Register", "op": "contains", "value": "1"}]});
    let t = run(&mut s, "schedule", p);
    assert_eq!(t["rows"].as_array().map(Vec::len), Some(1), "{t}");
    let id = t["id"].as_u64().unwrap();
    let Some(Element::Schedule(sc)) = s.model.elements.get(id).cloned() else { panic!("a schedule") };
    let csv = schedule::to_csv(&schedule::table(&s.model, &sc).unwrap(), &schedule::FileUnits::of(&s.model));
    assert!(csv.starts_with("Number,Permit,Tender,2026-03-05"), "{csv}");
    for p in [
        json!({"category": "wall", "fields": ["Type", "Revision Register"]}),
        json!({"category": "sheet", "fields": [{"name": "Number", "register": "date"}]}),
        json!({"category": "sheet", "fields": ["Number", {"name": "Revision Register", "register": "id"}]}),
        json!({"category": "sheet", "fields": ["Number", {"name": "Revision Register", "total": true}]}),
    ] {
        refused(&mut s, "schedule", p);
    }
}

#[test]
fn a_sheet_draws_a_register_as_wide_as_its_revisions() {
    let mut s = three();
    let wide = |s: &Session, id: Id| match s.model.elements.get(id) {
        Some(Element::Schedule(sc)) => crate::sheet::schedule_size(&s.model, sc, None).0,
        _ => panic!("a schedule"),
    };
    register(&mut s, json!({"width_mm": 20.0}));
    let id = schedule::standard_id(&s.model, "sheet").unwrap();
    let before = wide(&s, id);
    revision(&mut s, "Late");
    assert!((wide(&s, id) - before - 20.0).abs() < 1e-6, "one more column of 20 mm");
    run(&mut s, "place", json!({"sheet": "A2", "view": id}));
    assert!(crate::sheet::draw(&s.model, s.model.sheet_numbered("A2").unwrap()).is_some());
}

#[test]
fn a_registers_cell_is_worked_out_and_never_typed_in() {
    let mut s = three();
    run(&mut s, "schedule", json!({"category": "sheet", "fields": ["Number", "Revision Register"]}));
    let id = schedule::standard_id(&s.model, "sheet").unwrap();
    let Some(Element::Schedule(sc)) = s.model.elements.get(id).cloned() else { panic!() };
    let table = schedule::table_kept(&s.model, Some(id), &sc).unwrap();
    let sheet = s.model.sheets()[0];
    let why = |name: &str| schedule::cells::editable(&s.model, &sc, sheet, name);
    assert!(table.columns.len() > 2);
    for c in &table.columns[1..] {
        assert!(why(&c.field).unwrap_err().starts_with("Worked out"), "{}", c.field);
    }
    assert!(why("Revision Register").unwrap_err().starts_with("Worked out"));
    assert_eq!(why("Number"), Ok(()));
}
