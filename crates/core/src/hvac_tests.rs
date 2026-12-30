//! The capacities and airflows families say, through the commands every front end drives: what schedules, a saved file and IFC make
//! of them.

use serde_json::{Value, json};

use crate::engine::Session;
use crate::model::Element;

fn run(s: &mut Session, id: &str, p: Value) -> Value {
    s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"))
}

fn id(v: &Value) -> u64 {
    v["id"].as_u64().or_else(|| v["ids"][0].as_u64()).unwrap_or_else(|| panic!("no id in {v}"))
}

/// A unit hung in a ceiling, 1000 x 600 x 300, that says its cooling capacity and its airflow.
fn unit(s: &mut Session) {
    let form = json!({"profile": [[-500, -300], [500, -300], [500, 300], [-500, 300]], "from": 0, "to": 300});
    let parameters = json!([
        {"name": "Cooling Capacity", "kind": "power", "value": 5000},
        {"name": "Airflow", "kind": "airflow", "value": 900, "instance": true}
    ]);
    let types = json!({"5 kW": {}, "10 kW": {"Cooling Capacity": 10000}});
    run(s, "family", json!({"name": "Fan Coil", "category": "mechanical", "parameters": parameters, "types": types, "forms": [form]}));
}

#[test]
fn capacity_and_airflow_are_scheduled_and_told_in_the_projects_units() {
    let mut s = Session::new();
    unit(&mut s);
    let a = id(&run(&mut s, "component", json!({"family": "Fan Coil", "type": "10 kW", "at": [0, 0]})));
    run(&mut s, "component", json!({"family": "Fan Coil", "type": "5 kW", "at": [3000, 0], "params": {"Airflow": 340}}));
    let total = json!({"category": "component", "grand_total": true,
        "fields": ["Type", {"name": "Cooling Capacity", "total": true}, {"name": "Airflow", "total": true}]});
    let t = run(&mut s, "schedule", total);
    assert_eq!(t["rows"], json!([["5 kW", 5000.0, 340.0], ["10 kW", 10000.0, 900.0]]), "{t}");
    assert!(t["totals"].to_string().contains("15000") && t["totals"].to_string().contains("1240"), "{t}");
    // The command tells what is stored, and its headings say the unit of that.
    assert_eq!(t["columns"], json!(["Type", "Cooling Capacity (W)", "Airflow (m³/h)"]), "{t}");
    // What a tag says; a schedule's heading gives the unit instead.
    let said = |s: &Session, n: &str| crate::schedule::field_said_with(&s.model, a, n, &crate::rooms::Rooms::new(&s.model)).unwrap();
    assert_eq!(crate::schedule::field_text(&s.model, a, "Airflow").unwrap(), "900");
    assert_eq!((said(&s, "Cooling Capacity"), said(&s, "Airflow")), ("10.00 kW".into(), "900 m³/h".into()));
    run(&mut s, "units", json!({"length": "ft"}));
    assert_eq!((said(&s, "Cooling Capacity"), said(&s, "Airflow")), ("34121 Btu/h".into(), "530 cfm".into()));
}

#[test]
fn a_saved_project_comes_back_as_it_was() {
    let mut s = Session::new();
    unit(&mut s);
    run(&mut s, "component", json!({"family": "Fan Coil", "at": [2000, 3000], "params": {"Airflow": 720}}));
    let file = s.model.to_json().unwrap();
    assert_eq!(crate::model::Model::from_json(&file).unwrap().to_json().unwrap(), file);
}

#[test]
fn a_schedules_file_says_the_unit_its_numbers_are_in() {
    let mut s = Session::new();
    unit(&mut s);
    run(&mut s, "component", json!({"family": "Fan Coil", "type": "5 kW", "at": [0, 0]}));
    let dir = std::env::temp_dir().join(format!("bimcraft-hvac-schedule-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("units.csv");
    let mut told = |units: &str| {
        let p = json!({"category": "component", "fields": ["Cooling Capacity", "Airflow"], "units": units, "path": path});
        run(&mut s, "schedule", p);
        std::fs::read_to_string(&path).unwrap().trim_start_matches('\u{feff}').lines().map(String::from).collect::<Vec<_>>()
    };
    assert_eq!(told("metric")[..2], ["Cooling Capacity (W),Airflow (m³/h)", "5000.0,900.0"]);
    assert_eq!(told("project")[..2], ["Cooling Capacity (kW),Airflow (m³/h)", "5.0,900.0"]);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_cell_reads_a_power_and_an_airflow_with_a_decimal_comma() {
    use crate::schedule::{Kind, cells::typed};
    let s = Session::new();
    let read = |kind, text: &str| typed(&s.model, kind, &json!(text));
    for (text, w) in [("3,5 kW", 3500.0), ("3.5 kW", 3500.0), ("3,5", 3500.0), ("3500 W", 3500.0), ("1,234.5 kW", 1_234_500.0)] {
        assert_eq!(read(Kind::Power, text), Ok(json!(w)), "{text}");
    }
    for (text, q) in [("600,5 m³/h", 600.5), ("600.5", 600.5), ("1 200 m³/h", 1200.0), ("100 l/s", 360.0)] {
        assert_eq!(read(Kind::Airflow, text), Ok(json!(q)), "{text}");
    }
    for bad in ["cold", "kW", "3 kW kW"] {
        assert!(read(Kind::Power, bad).is_err() && read(Kind::Airflow, bad).is_err(), "{bad}");
    }
}

/// A tag's family says a power and an airflow as a tag of no family does, whatever kind its own parameter is.
#[test]
fn a_tags_family_says_a_capacity_in_the_projects_units() {
    let mut s = Session::new();
    unit(&mut s);
    let a = id(&run(&mut s, "component", json!({"family": "Fan Coil", "type": "10 kW", "at": [0, 0]})));
    let label = |v: &str, y: f64| json!({"text": {"at": [0, y], "height": 2.5, "value": v}});
    // The box shows only for a large unit: a formula still reads the watts.
    let mut large = json!({"line": [[0, 0], [10, 0]]});
    large["visible"] = json!("Cooling Capacity > 9000");
    let parameters = json!([
        {"name": "Cooling Capacity", "kind": "power", "instance": true, "value": 0},
        {"name": "Airflow", "kind": "airflow", "instance": true, "value": 0}
    ]);
    let symbols = json!([label("{Cooling Capacity}", 0.0), label("{Airflow}", -5.0), large]);
    run(
        &mut s,
        "family",
        json!({"name": "Load Tag", "category": "annotation", "types": {"Standard": {}}, "parameters": parameters, "symbols": symbols}),
    );
    run(&mut s, "tag_type", json!({"name": "Load", "of": "component", "family": "Load Tag"}));
    let says = |s: &Session| s.model.tag_types["Load"].text(&s.model, s.model.guid(a), &crate::rooms::Rooms::new(&s.model));
    assert_eq!(says(&s), "10.00 kW\n900 m³/h");
    run(&mut s, "units", json!({"length": "ft"}));
    assert_eq!(says(&s), "34121 Btu/h\n530 cfm");
}

fn entities<'a>(ifc: &'a str, class: &str) -> Vec<&'a str> {
    ifc.lines().filter(|l| l.contains(&format!("={class}("))).collect()
}

#[test]
fn ifc_writes_capacities_and_airflows_and_reads_them_back() {
    let mut s = Session::new();
    let bare = crate::ifc::export(&s.model);
    assert!(!bare.contains("POWERUNIT") && !bare.contains("VOLUMETRICFLOWRATEUNIT"), "a file with neither is as it was");
    unit(&mut s);
    run(&mut s, "component", json!({"family": "Fan Coil", "type": "5 kW", "at": [2000, 3000], "offset": 2500, "params": {"Airflow": 720}}));
    let ifc = crate::ifc::export(&s.model);
    assert!(ifc.contains("'Cooling Capacity',$,IFCPOWERMEASURE(5000.)"), "W");
    assert!(ifc.contains("'Airflow',$,IFCVOLUMETRICFLOWRATEMEASURE(0.2)"), "m³/s");
    assert_eq!(entities(&ifc, "IFCDERIVEDUNIT").len(), 1);
    // IFC4.3 gives a derived unit a name.
    let v43 = crate::ifc::export_with(&s.model, false, crate::ifc::Origin::default(), crate::ifc::Schema::Ifc4x3);
    assert!(entities(&v43, "IFCDERIVEDUNIT")[0].ends_with(".VOLUMETRICFLOWRATEUNIT.,$,$);"), "{:?}", entities(&v43, "IFCDERIVEDUNIT"));

    let back = crate::import::ifc(ifc.as_bytes(), "back").unwrap().model;
    let held = |e: &Element| if let Element::Component(x) = e { Some(x.clone()) } else { None };
    let c = back.elements.values().find_map(held).unwrap();
    let f = &back.families[&c.family];
    let kind = |n: &str| f.parameters.iter().find(|p| p.name == n).map(|p| p.kind);
    assert_eq!((kind("Cooling Capacity"), kind("Airflow")), (Some(crate::family::Kind::Power), Some(crate::family::Kind::Airflow)));
    assert_eq!((&c.params["Cooling Capacity"], &c.params["Airflow"]), (&json!(5000.0), &json!(720.0)));
}

#[test]
fn an_airflow_too_large_to_convert_is_left_out() {
    let mut s = Session::new();
    unit(&mut s);
    run(&mut s, "component", json!({"family": "Fan Coil", "type": "5 kW", "at": [0, 0], "params": {"Airflow": 720}}));
    let ifc = crate::ifc::export(&s.model).replace("IFCVOLUMETRICFLOWRATEMEASURE(0.2)", "IFCVOLUMETRICFLOWRATEMEASURE(1.E303)");
    let back = crate::import::ifc(ifc.as_bytes(), "back").unwrap().model;
    let params = back.elements.values().find_map(|e| if let Element::Component(c) = e { Some(c.params.clone()) } else { None }).unwrap();
    assert_eq!((params.get("Airflow"), params.get("Cooling Capacity")), (None, Some(&json!(5000.0))));
}

/// A file's values are counted wherever they land, so shared sets can't grow a project past what it holds.
#[test]
fn a_family_value_read_from_ifc_counts_and_a_types_leaves_the_components_own() {
    use crate::import::{MAX_VALUES, OnFamily, put_on_family};
    let mut s = Session::new();
    unit(&mut s);
    let c = id(&run(&mut s, "component", json!({"family": "Fan Coil", "type": "5 kW", "at": [0, 0]})));
    let flow = ("Airflow", crate::family::Kind::Airflow);
    let m = s.model_mut();
    let says = |m: &crate::model::Model| m.elements.get(c).and_then(|e| e.params()?.get("Airflow").cloned());
    let mut values = MAX_VALUES - 1;
    assert_eq!(put_on_family(m, c, flow, &json!(720), true, &mut values), OnFamily::Put, "a type's, where nothing is said");
    assert_eq!((says(m), values), (Some(json!(720)), MAX_VALUES));
    assert_eq!(put_on_family(m, c, flow, &json!(1), true, &mut values), OnFamily::Kept);
    assert_eq!(put_on_family(m, c, flow, &json!(1), false, &mut values), OnFamily::Full);
    assert_eq!((says(m), values), (Some(json!(720)), MAX_VALUES));
}

/// For the hostile sweep (`tests::hostile_params_never_panic_or_break_the_model`): powers and airflows that aren't.
pub(crate) fn sweep_payloads() -> Vec<(&'static str, Value)> {
    let family = |kind: &str, value: Value| {
        let form = json!({"profile": [[0, 0], [100, 0], [100, 100]], "from": 0, "to": 100});
        let parameters = json!([{"name": "Load", "kind": kind, "value": value}]);
        ("family", json!({"name": "Sweep Unit", "category": "mechanical", "parameters": parameters, "types": {"A": {}}, "forms": [form]}))
    };
    vec![
        family("power", json!(1e300)),
        family("power", json!("x")),
        family("airflow", json!(-1)),
        family("airflow", json!(f64::MAX)),
        family("airflow", json!(600)),
    ]
}

/// A field that shows 1,200 reads it back as 1200, as a cell copied and pasted has it; without grouped thousands, and where a
/// comma groups nothing, it is a decimal comma.
#[test]
fn a_cell_reads_back_the_grouped_thousands_its_field_shows() {
    let mut s = Session::new();
    unit(&mut s);
    let a = id(&run(&mut s, "component", json!({"family": "Fan Coil", "at": [0, 0]})));
    let field = |name: &str, thousands: bool| json!({"name": name, "format": {"thousands": thousands}});
    for (name, thousands) in [("Grouped", true), ("Plain", false)] {
        run(&mut s, "schedule", json!({"category": "component", "name": name, "fields": [field("Airflow", thousands)]}));
    }
    for (schedule, typed, kept) in [
        ("Grouped", "1,200 m³/h", 1200.0),
        ("Grouped", "1,234,567", 1_234_567.0),
        ("Grouped", "600,5 m³/h", 600.5),
        ("Grouped", "0,125", 0.125),
        ("Plain", "1,200 m³/h", 1.2),
    ] {
        let set = json!([{"id": a, "field": "Airflow", "value": typed}]);
        let out = run(&mut s, "schedule_edit", json!({"schedule": schedule, "set": set}));
        let t = run(&mut s, "schedule", json!({"category": "component", "fields": ["Airflow"]}));
        assert_eq!(t["rows"], json!([[kept]]), "{schedule}: {typed}: {out}");
    }
}

#[test]
fn a_filter_and_a_check_hold_a_capacity_between_two_values() {
    let mut s = Session::new();
    unit(&mut s);
    run(&mut s, "component", json!({"family": "Fan Coil", "type": "10 kW", "at": [0, 0]}));
    run(&mut s, "component", json!({"family": "Fan Coil", "type": "5 kW", "at": [3000, 0]}));
    let filter = json!({"field": "Cooling Capacity", "op": "between", "value": [4000, 6000]});
    let t = run(
        &mut s,
        "schedule",
        json!({"name": "Some", "category": "component", "fields": ["Type", "Cooling Capacity"], "filters": [filter]}),
    );
    assert_eq!(t["rows"], json!([["5 kW", 5000.0]]), "{t}");
    run(
        &mut s,
        "schedule",
        json!({"name": "All", "category": "component", "fields": ["Type", {"name": "Cooling Capacity", "least": true}]}),
    );
    let check = json!({"field": "Cooling Capacity", "rule": "range", "max": 6000});
    let out = run(&mut s, "schedule_check", json!({"schedule": "All", "checks": [check]}));
    assert_eq!(out["count"], json!(1), "{out}");
}
