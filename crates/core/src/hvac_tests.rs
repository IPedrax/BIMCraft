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
