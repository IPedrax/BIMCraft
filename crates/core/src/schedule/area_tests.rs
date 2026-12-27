//! Areas in schedules: totals under each group, and what checks, snapshots, spreadsheets and typed cells make of them.

use serde_json::{Value, json};

use super::check::problems;
use super::snapshot::{Stand, since};
use super::{Table, cells, table, table_kept};
use crate::engine::Session;
use crate::model::{Element, Id, Schedule};

fn run(s: &mut Session, cmd: &str, p: Value) -> Value {
    s.execute(cmd, &p).unwrap_or_else(|e| panic!("{cmd} {p}: {e}"))
}

/// A flat of 100 m² and 50 m², a garage of 40 m², and their Area Summary; the areas' ids, and an area line of the garage.
fn flat() -> (Session, [Id; 3], Id) {
    let mut s = Session::new();
    let mut edge = 0;
    let ids = [("MAIN", "Livable", 10_000), ("REC", "Livable", 5_000), ("GARAGE", "Garage", 4_000)].map(|(name, kind, w)| {
        let x = 20_000 * i64::from(name.len() as u32);
        let lines = run(&mut s, "area_line", json!({"points": [[x, 0], [x + w, 0], [x + w, 10_000], [x, 10_000]], "closed": true}));
        edge = lines["ids"][0].as_u64().unwrap();
        run(&mut s, "area", json!({"point": [x + 100, 100], "name": name, "type": kind}))["id"].as_u64().unwrap()
    });
    run(&mut s, "schedule", json!({"template": "area_summary"}));
    (s, ids, edge)
}

fn schedule(s: &Session) -> (Id, Schedule) {
    let of = |(id, e): (&Id, &Element)| if let Element::Schedule(sc) = e { Some((*id, sc.clone())) } else { None };
    s.model.elements.iter().find_map(of).unwrap()
}

/// The table as kept, which is the one made whole.
fn kept(s: &Session) -> Table {
    let (id, sc) = schedule(s);
    let (kept, whole) = (table_kept(&s.model, Some(id), &sc).unwrap(), table(&s.model, &sc).unwrap());
    assert_eq!((&kept.rows, &kept.ids, &kept.bands, &kept.totals), (&whole.rows, &whole.ids, &whole.bands, &whole.totals));
    (*kept).clone()
}

/// Its groups' totals of areas, each with the row it stands before.
fn feet(t: &Table) -> Vec<(usize, Value)> {
    t.bands.iter().filter(|b| b.footer).map(|b| (b.before, b.cells[1].clone())).collect()
}

#[test]
fn kept_rows_and_their_groups_totals_follow_lines_types_and_groups() {
    let (mut s, ids, edge) = flat();
    let t = kept(&s);
    assert_eq!((t.rows.len(), feet(&t)), (3, vec![(2, json!(150.0)), (3, json!(40.0))]), "{:?}", t.rows);

    // The garage's type joins the others' group: one total, of all.
    run(&mut s, "area_type", json!({"name": "Garage", "group": "Livable"}));
    let t = kept(&s);
    assert_eq!(feet(&t), [(3, json!(190.0))], "{:?}", t.rows);
    // An area named anew sorts where its name goes; one gone leaves the total.
    run(&mut s, "modify", json!({"id": ids[0], "name": "ZED"}));
    assert_eq!(kept(&s).rows.iter().filter(|r| r[0] == json!("ZED")).count(), 1);
    run(&mut s, "delete", json!({"ids": [ids[1]]}));
    assert_eq!(feet(&kept(&s)), [(2, json!(140.0))]);
    // Its loop open, an area has no number and neither has the total; undone, both have.
    run(&mut s, "delete", json!({"ids": [edge]}));
    let t = kept(&s);
    assert_eq!(t.rows.iter().filter(|r| r[1] == json!("NOT ENCLOSED")).count(), 1, "{:?}", t.rows);
    assert_eq!(feet(&t), [(2, json!("NOT ENCLOSED"))]);
    run(&mut s, "undo", json!({}));
    assert_eq!(feet(&kept(&s)), [(2, json!(140.0))]);
}

#[test]
fn a_formula_reads_an_area_as_shown_and_has_none_while_its_loop_is_open() {
    let (mut s, _, edge) = flat();
    let fields = json!(["Name", {"name": "Area", "total": true}, {"name": "Tax", "formula": "Area * 2", "kind": "area", "total": true}]);
    run(&mut s, "schedule", json!({"name": "Area Summary", "fields": fields}));
    let t = kept(&s);
    for r in &t.rows {
        assert_eq!(r[2].as_f64(), r[1].as_f64().map(|a| a * 2.0), "{:?}", t.rows);
    }
    run(&mut s, "delete", json!({"ids": [edge]}));
    let t = kept(&s);
    let garage = t.rows.iter().find(|r| r[0] == json!("GARAGE")).unwrap();
    assert!(garage[1] == json!("NOT ENCLOSED") && garage[2].as_f64().is_none(), "{garage:?}");
}

#[test]
fn a_check_minds_an_open_area_and_never_a_groups_total() {
    let (mut s, ids, edge) = flat();
    run(&mut s, "delete", json!({"ids": [edge]}));
    let checks = json!([{"field": "Area", "rule": "required"}, {"field": "Area", "rule": "range", "max": 90}]);
    let out = run(&mut s, "schedule_check", json!({"schedule": "Area Summary", "checks": checks}));
    let of = |rule: &str| -> Vec<Value> {
        out["problems"].as_array().unwrap().iter().filter(|p| p["rule"] == rule).map(|p| p["elements"].clone()).collect()
    };
    assert_eq!((of("required"), of("range")), (vec![json!([ids[2]])], vec![json!([ids[0]])]), "{out}");
    let (id, sc) = schedule(&s);
    let t = table_kept(&s.model, Some(id), &sc).unwrap();
    for p in problems(&s.model, Some(id), &sc, &t).unwrap() {
        assert_eq!((&t.ids[p.row], p.column), (&p.ids, Some(1)));
    }
}

#[test]
fn what_changed_since_an_issue_is_told_of_areas_and_not_of_their_totals() {
    let (mut s, ids, _) = flat();
    run(&mut s, "schedule_snapshot", json!({"name": "Tender"}));
    let compare = |s: &mut Session| run(s, "schedule_compare", json!({"schedule": "Area Summary", "snapshot": "Tender", "mark": "screen"}));
    let out = compare(&mut s);
    assert_eq!(out["counts"], json!({"added": 0, "removed": 0, "changed": 0, "unchanged": 3}), "{out}");
    run(&mut s, "delete", json!({"ids": [ids[1]]}));
    run(&mut s, "modify", json!({"id": ids[2], "name": "CARPORT"}));
    let out = compare(&mut s);
    assert_eq!((&out["counts"]["removed"], &out["counts"]["unchanged"]), (&json!(1), &json!(1)), "{out}");
    // A mark is at its area's row, though the totals stand between.
    let (id, sc) = schedule(&s);
    let t = table_kept(&s.model, Some(id), &sc).unwrap();
    let stands = since(&s.model, Some(id), &sc, &t).unwrap().rows;
    assert_eq!(stands.len(), t.rows.len());
    let marked: Vec<&Value> = stands.iter().zip(&t.rows).filter(|(st, _)| **st != Stand::Same).map(|(_, r)| &r[0]).collect();
    assert_eq!(marked, [&json!("CARPORT")]);
}

#[test]
fn an_area_summary_goes_to_a_spreadsheet_and_comes_back() {
    let (mut s, ids, _) = flat();
    let dir = tempfile::tempdir().unwrap();
    for file in ["areas.xlsx", "areas.csv"] {
        let path = dir.path().join(file);
        run(&mut s, "schedule_export", json!({"path": path, "schedules": ["Area Summary"]}));
        let before = s.model.clone();
        let out = run(&mut s, "schedule_import", json!({"path": path, "schedule": "Area Summary"}));
        for nothing in ["changed", "conflicts", "refused", "gone", "new_rows"] {
            assert_eq!(out[nothing], json!([]), "{file}: {out}");
        }
        assert!(*s.model == *before, "{file}");
    }
    let path = dir.path().join("areas.csv");
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains("Total Livable") && text.contains("150"), "{text}");
    std::fs::write(&path, text.replace("REC", "DEN").replace("Total Livable", "Total Anything")).unwrap();
    let out = run(&mut s, "schedule_import", json!({"path": path, "schedule": "Area Summary"}));
    assert_eq!((out["changed"].as_array().unwrap().len(), &out["refused"]), (1, &json!([])), "{out}");
    assert!(matches!(s.model.elements.get(ids[1]), Some(Element::Area(a)) if a.name == "DEN"));
}

#[test]
fn an_areas_name_type_and_comments_are_typed_in_its_cells() {
    let (mut s, ids, _) = flat();
    let fields = json!(["Name", "Type", "Comments", "Area", "Area Set"]);
    run(&mut s, "schedule", json!({"name": "Every Area", "category": "area", "fields": fields}));
    let set = |field: &str, value: Value| json!({"schedule": "Every Area", "set": [{"id": ids[1], "field": field, "value": value}]});
    for (field, value) in [("Name", "DEN"), ("Type", "Porch"), ("Comments", "Glazed")] {
        run(&mut s, "schedule_edit", set(field, json!(value)));
    }
    let Some(Element::Area(a)) = s.model.elements.get(ids[1]) else { panic!("no area") };
    assert_eq!((a.name.as_str(), a.type_name.as_str(), a.comments.as_str()), ("DEN", "Porch", "Glazed"));
    // The list is its set's types, and another set's is refused with the reason.
    let list = cells::choices(&s.model, ids[1], "Type");
    let of = |set: &str| s.model.area_types.iter().filter(|(_, t)| t.set == set).map(|(n, _)| n.clone()).collect::<Vec<_>>();
    assert_eq!(list, of("Gross Building"));
    let other = of("Rentable")[0].clone();
    assert!(s.execute("schedule_edit", &set("Type", json!(other))).unwrap_err().contains("area set"));
    assert!(s.execute("schedule_edit", &set("Area", json!(3))).is_err(), "its lines say how large it is");
    run(&mut s, "schedule_edit", set("Comments", Value::Null));
    assert!(matches!(s.model.elements.get(ids[1]), Some(Element::Area(a)) if a.comments.is_empty()));
}
