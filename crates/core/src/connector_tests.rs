//! Connectors with a place: where a pipe, a data cable or an earthing conductor meets a family, which way it faces and how
//! big it is, worked out for a component where it stands. What a network makes of them is a later piece; these are the
//! connectors themselves, through the commands every front end drives.

use serde_json::{Value, json};

use crate::element_json;
use crate::engine::Session;
use crate::language::Language;
use crate::model::Model;

fn run(s: &mut Session, id: &str, p: Value) -> Value {
    s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"))
}

fn fails(s: &mut Session, id: &str, p: Value) -> String {
    let before = s.model.clone();
    let e = s.execute(id, &p).expect_err(&format!("{id} {p} should fail"));
    assert_eq!(*s.model, *before, "a refused {id} changes nothing");
    e
}

fn made(s: &mut Session, p: Value) -> u64 {
    run(s, "component", p)["id"].as_u64().unwrap()
}

fn connectors(s: &Session, id: u64) -> Vec<Value> {
    element_json(&s.model, id)["connectors"].as_array().cloned().unwrap_or_default()
}

fn near(a: &Value, b: [f64; 3]) -> bool {
    a.as_array().is_some_and(|v| v.len() == 3 && v.iter().zip(b).all(|(x, y)| x.as_f64().is_some_and(|x| (x - y).abs() < 1e-6)))
}

/// A trap with its waste out through the floor and an inlet from the wall, sized by its type.
fn trap(s: &mut Session) {
    run(
        s,
        "family",
        json!({
            "name": "Trap", "category": "plumbing", "kind": "sink",
            "parameters": [{"name": "DN", "kind": "length", "value": 50}],
            "types": {"50": {}, "75": {"DN": 75}},
            "connectors": [
                {"name": "Waste", "kind": "pipe", "domain": "waste", "flow": "out", "at": [100, -200, 0], "direction": [0, 0, -3], "size": "DN"},
                {"kind": "pipe", "domain": "cold", "flow": "in", "at": [0, 0, "DN * 10"], "direction": [0, 1, 0], "size": 20}
            ]
        }),
    );
}

#[test]
fn a_pipe_connector_stands_where_its_component_does_and_faces_with_it() {
    let mut s = Session::new();
    trap(&mut s);
    let plain = made(&mut s, json!({"family": "Trap", "at": [1000, 2000]}));
    let c = connectors(&s, plain);
    assert_eq!(c.len(), 2, "{c:?}");
    assert_eq!((c[0]["name"].as_str(), c[0]["kind"].as_str(), c[0]["domain"].as_str()), (Some("Waste"), Some("pipe"), Some("waste")));
    assert_eq!((c[0]["flow"].as_str(), c[0]["size"].as_f64()), (Some("out"), Some(50.0)));
    assert!(near(&c[0]["at"], [1100.0, 1800.0, 0.0]), "{}", c[0]);
    assert!(near(&c[0]["direction"], [0.0, 0.0, -1.0]), "a direction is a unit vector: {}", c[0]);
    assert!(c[0].get("load_va").is_none() && c[0].get("system").is_none(), "a pipe connector has no load: {}", c[0]);
    assert!(c[0]["guid"].is_string(), "a connector has its GUID: {}", c[0]);
    // The type sets what its formulas read.
    let big = made(&mut s, json!({"family": "Trap", "type": "75", "at": [0, 0]}));
    let c = connectors(&s, big);
    assert_eq!(c[0]["size"].as_f64(), Some(75.0));
    assert!(near(&c[1]["at"], [0.0, 0.0, 750.0]), "{}", c[1]);
    // Turned a quarter, raised and mirrored, its connectors turn, rise and mirror with it.
    let turned = made(&mut s, json!({"family": "Trap", "at": [1000, 2000], "angle": 90, "offset": 50}));
    let c = connectors(&s, turned);
    assert!(near(&c[0]["at"], [1200.0, 2100.0, 50.0]), "{}", c[0]);
    assert!(near(&c[1]["direction"], [-1.0, 0.0, 0.0]), "{}", c[1]);
    let mirrored = made(&mut s, json!({"family": "Trap", "at": [1000, 2000], "mirrored": true}));
    let c = connectors(&s, mirrored);
    assert!(near(&c[0]["at"], [1100.0, 2200.0, 0.0]), "{}", c[0]);
    assert!(near(&c[1]["direction"], [0.0, -1.0, 0.0]), "{}", c[1]);
}

#[test]
fn an_unsound_connector_is_refused_and_says_what_to_fix() {
    let mut s = Session::new();
    let pipe = json!({"kind": "pipe", "domain": "waste", "at": [0, 0, 0], "direction": [0, 0, -1], "size": 40});
    let with = |k: &str, v: Value| {
        let mut c = pipe.clone();
        if v.is_null() {
            c.as_object_mut().unwrap().remove(k);
        } else {
            c[k] = v;
        }
        json!({"name": "Bad", "category": "plumbing", "types": {"A": {}}, "connectors": [c]})
    };
    for (k, v, says) in [
        ("domain", Value::Null, "domain"),
        ("at", Value::Null, "`at`"),
        ("direction", Value::Null, "direction"),
        ("size", Value::Null, "size"),
        ("size", json!(0), "size"),
        ("size", json!(5000), "size"),
        ("size", json!("Nothing"), "size"),
        ("direction", json!([0, 0, 0]), "no length"),
        ("at", json!([0, 0, 1e300]), "place"),
        ("system", json!("power-balanced"), "system"),
        ("load_va", json!(100), "load"),
        ("domain", json!("steam"), "`cold`"),
        ("flow", json!("sideways"), "`both`"),
    ] {
        let e = fails(&mut s, "family", with(k, v.clone()));
        assert!(e.contains(says), "{k} = {v}: {e}");
    }
    // An electrical device's connector takes no domain and no size; it may have a place.
    let power = json!({"kind": "power", "system": "power-balanced", "voltage": 127, "load_va": 10});
    for (k, v) in [("domain", json!("cold")), ("size", json!(20)), ("flow", json!("in"))] {
        let mut c = power.clone();
        c[k] = v;
        let e = fails(&mut s, "family", json!({"name": "Bad", "category": "outlet", "types": {"A": {}}, "connectors": [c]}));
        assert!(e.contains(k), "{e}");
    }
    let mut placed = power.clone();
    placed["at"] = json!([0, -20, 300]);
    run(&mut s, "family", json!({"name": "Box", "category": "outlet", "types": {"A": {}}, "connectors": [placed]}));
    let id = made(&mut s, json!({"family": "Box", "at": [500, 0]}));
    let c = &connectors(&s, id)[0];
    assert!(near(&c["at"], [500.0, -20.0, 300.0]) && c["load_va"].as_f64() == Some(10.0), "{c}");
    // A power or a switch connector still needs its system.
    let e = fails(&mut s, "family", json!({"name": "Bad", "types": {"A": {}}, "connectors": [{"kind": "power", "voltage": 127}]}));
    assert!(e.contains("system"), "{e}");
    // A data or an earthing connector needs its place, and nothing more.
    let e = fails(&mut s, "family", json!({"name": "Bad", "types": {"A": {}}, "connectors": [{"kind": "data"}]}));
    assert!(e.contains("`at`"), "{e}");
    let e = fails(
        &mut s,
        "family",
        json!({"name": "Bad", "types": {"A": {}}, "connectors": [{"kind": "data", "at": [0, 0, 0], "domain": "cold"}]}),
    );
    assert!(e.contains("domain"), "{e}");
    run(&mut s, "family", json!({"name": "Jack", "types": {"A": {}}, "connectors": [{"kind": "data", "at": [0, 0, 300]}]}));
}

/// A family's connectors, as (domain, flow, DN).
type Want = &'static [(&'static str, &'static str, f64)];

#[test]
fn the_starter_fixtures_carry_their_waste_and_water_in_every_language() {
    // (family, its connectors as (domain, flow, DN))
    let cases: [(&str, Want); 6] = [
        ("WC", &[("waste", "out", 100.0), ("cold", "in", 20.0)]),
        ("Washbasin", &[("waste", "out", 40.0), ("cold", "in", 20.0)]),
        ("Bathtub", &[("waste", "out", 40.0), ("cold", "in", 20.0), ("hot", "in", 20.0)]),
        ("Kitchen Sink", &[("waste", "out", 50.0), ("cold", "in", 20.0)]),
        ("Shower", &[("waste", "out", 40.0), ("cold", "in", 20.0), ("hot", "in", 20.0)]),
        ("Floor Drain", &[("waste", "out", 40.0)]),
    ];
    for l in Language::ALL {
        let m = Model::new_in("x", l);
        assert_eq!(m.check(), Ok(()), "{l:?}");
        for (family, want) in cases {
            let f = m.families.get(l.word(family)).unwrap_or_else(|| panic!("{l:?}: no {family}"));
            for t in f.types.keys() {
                let got: Vec<(String, String, f64)> = f
                    .connector_values(t, &Default::default())
                    .unwrap()
                    .iter()
                    .map(|c| {
                        let domain = serde_json::to_value(c.domain).unwrap().as_str().unwrap_or_default().to_string();
                        let flow = serde_json::to_value(c.flow).unwrap().as_str().unwrap_or_default().to_string();
                        assert!(c.at.is_some() && c.direction.is_some(), "{l:?} {family} {t}");
                        (domain, flow, c.size.unwrap_or_default())
                    })
                    .collect();
                let want: Vec<(String, String, f64)> = want.iter().map(|(d, f, n)| (d.to_string(), f.to_string(), *n)).collect();
                assert_eq!(got, want, "{l:?} {family} {t}");
            }
        }
    }
}

#[test]
fn a_waste_outlet_through_the_floor_is_under_the_fixture_and_faces_down() {
    let mut s = Session::new();
    let wc = made(&mut s, json!({"family": "WC", "at": [2000, 1000], "angle": 180}));
    let c = connectors(&s, wc);
    let waste = c.iter().find(|c| c["domain"] == "waste").unwrap();
    // 300 mm out from the wall it stands against, which a turn of 180° puts to its north.
    assert!(near(&waste["at"], [2000.0, 1300.0, 0.0]), "{waste}");
    assert!(near(&waste["direction"], [0.0, 0.0, -1.0]), "{waste}");
}

#[test]
fn a_plumbing_fixture_with_pipe_connectors_is_no_electrical_device_in_ifc() {
    let mut s = Session::new();
    made(&mut s, json!({"family": "WC", "at": [0, 0]}));
    made(&mut s, json!({"family": "Outlet", "at": [1000, 0]}));
    let f = crate::ifc::export(&s.model);
    assert_eq!(f.matches("'Pset_ElectricalDeviceCommon'").count(), 1, "the outlet's only");
}

#[test]
fn a_family_with_pipe_connectors_saves_and_opens_as_it_was() {
    let mut s = Session::new();
    trap(&mut s);
    let before = s.model.families["Trap"].clone();
    let back = Model::from_json(&s.model.to_json().unwrap()).unwrap();
    assert_eq!(back.families["Trap"], before);
    // A file's connectors of before keep their system, and read as they did.
    let outlet = &back.families[Language::English.word("Outlet")].connectors[0];
    assert_eq!(serde_json::to_value(outlet.system).unwrap(), json!("power-balanced"));
}

#[test]
fn a_fitting_has_a_connector_at_each_end_of_its_diameter_and_takes_its_pipes_domain() {
    // (family, its ends' directions)
    let cases: [(&str, &[[f64; 3]]); 3] = [
        ("Elbow 90", &[[-1.0, 0.0, 0.0], [0.0, 1.0, 0.0]]),
        ("Tee", &[[-1.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]]),
        ("Gate Valve", &[[-1.0, 0.0, 0.0], [1.0, 0.0, 0.0]]),
    ];
    for l in Language::ALL {
        let m = Model::new_in("x", l);
        for (family, ends) in cases {
            let f = &m.families[l.word(family)];
            for t in f.types.keys() {
                let dn: f64 = t.parse().unwrap();
                let c = f.connector_values(t, &Default::default()).unwrap();
                assert_eq!(c.iter().map(|c| c.direction.unwrap()).collect::<Vec<_>>(), ends.to_vec(), "{l:?} {family} {t}");
                for c in &c {
                    assert_eq!((c.size, c.domain), (Some(dn), None), "{l:?} {family} {t}");
                    // Each end is where its pipe goes in: a diameter and a half and 30 mm out from the middle.
                    let at = c.at.unwrap();
                    let out = at[0].abs().max(at[1].abs());
                    assert!((out - (dn * 1.5 + 30.0)).abs() < 1e-9 && at[2] == 0.0, "{l:?} {family} {t}: {at:?}");
                }
            }
        }
    }
    // Only a fitting's or an accessory's pipe connector may leave its domain to the pipe.
    let mut s = Session::new();
    let open = json!({"kind": "pipe", "at": [0, 0, 0], "direction": [1, 0, 0], "size": 50});
    let e = fails(&mut s, "family", json!({"name": "Bad", "category": "plumbing", "types": {"A": {}}, "connectors": [open]}));
    assert!(e.contains("domain") && e.contains("fitting"), "{e}");
    run(&mut s, "family", json!({"name": "Union", "category": "pipefitting", "types": {"A": {}}, "connectors": [open]}));
}

#[test]
fn a_duct_connector_is_rectangular_with_a_width_and_depth() {
    let mut s = Session::new();
    // A duct elbow's two ends: rectangular, sized by its type; and a round spigot on a damper.
    run(
        &mut s,
        "family",
        json!({
            "name": "Rect Elbow", "category": "ductfitting", "kind": "bend",
            "parameters": [{"name": "W", "kind": "length", "value": 400}, {"name": "D", "kind": "length", "value": 200}],
            "types": {"400x200": {}, "600x300": {"W": 600, "D": 300}},
            "connectors": [
                {"kind": "duct", "shape": "rect", "at": [-300, 0, 0], "direction": [-1, 0, 0], "width": "W", "depth": "D"},
                {"kind": "duct", "shape": "rect", "at": [0, 300, 0], "direction": [0, 1, 0], "width": "W", "depth": "D"}
            ]
        }),
    );
    let id = made(&mut s, json!({"family": "Rect Elbow", "type": "600x300", "at": [1000, 0]}));
    let c = connectors(&s, id);
    assert_eq!(c.len(), 2, "{c:?}");
    for c in &c {
        assert_eq!((c["kind"].as_str(), c["shape"].as_str()), (Some("duct"), Some("rect")), "{c}");
        assert_eq!((c["width"].as_f64(), c["depth"].as_f64(), c.get("size")), (Some(600.0), Some(300.0), None), "{c}");
    }
    assert!(near(&c[0]["at"], [700.0, 0.0, 0.0]), "{:?}", c[0]);
    let f = &s.model.families["Rect Elbow"];
    let v = f.connector_values("400x200", &Default::default()).unwrap();
    assert_eq!(
        (v[0].kind, v[0].shape, v[0].width, v[0].depth, v[0].size),
        (crate::family::ConnectorKind::Duct, crate::family::ConnectorShape::Rect, Some(400.0), Some(200.0), None)
    );
    // An oval one is sized the same way; a round one by its diameter, as a pipe's.
    let duct = |c: Value| json!({"name": "D", "category": "ductaccessory", "types": {"A": {}}, "connectors": [c]});
    let base = json!({"kind": "duct", "at": [0, 0, 0], "direction": [1, 0, 0]});
    let with = |extra: Value| {
        let mut c = base.clone();
        c.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        c
    };
    run(&mut s, "family", duct(with(json!({"shape": "oval", "width": 500, "depth": 250}))));
    run(
        &mut s,
        "family",
        json!({"name": "Spigot", "category": "ductaccessory", "types": {"A": {}}, "connectors": [with(json!({"size": 250}))]}),
    );
    let v = s.model.families["Spigot"].connector_values("A", &Default::default()).unwrap();
    assert_eq!((v[0].shape, v[0].size), (crate::family::ConnectorShape::Round, Some(250.0)));
    // What doesn't fit its shape is refused, and says what to give.
    for (extra, says) in [
        (json!({"shape": "rect", "width": 400}), "depth"),
        (json!({"shape": "rect", "width": 400, "depth": 200, "size": 300}), "size"),
        (json!({"shape": "round"}), "size"),
        (json!({"shape": "round", "size": 200, "width": 400}), "width"),
        (json!({"shape": "rect", "width": 0, "depth": 200}), "width"),
        (json!({"shape": "rect", "width": 5000, "depth": 200}), "width"),
        (json!({"shape": "hexagon", "size": 200}), "rect"),
    ] {
        let e = fails(&mut s, "family", duct(with(extra.clone())));
        assert!(e.contains(says), "{extra}: {e}");
    }
    // A pipe or a conduit is round: it takes no shape.
    let e = fails(
        &mut s,
        "family",
        json!({"name": "P", "category": "pipefitting", "types": {"A": {}},
               "connectors": [{"kind": "pipe", "shape": "rect", "width": 10, "depth": 10, "at": [0, 0, 0], "direction": [1, 0, 0]}]}),
    );
    assert!(e.contains("shape"), "{e}");
    // A cable tray's is rectangular, a conduit's round.
    run(
        &mut s,
        "family",
        json!({"name": "Tray Tee", "category": "cabletrayfitting", "kind": "tee", "types": {"A": {}}, "connectors": [
            {"kind": "tray", "shape": "rect", "width": 300, "depth": 100, "at": [-200, 0, 0], "direction": [-1, 0, 0]},
            {"kind": "tray", "shape": "rect", "width": 300, "depth": 100, "at": [200, 0, 0], "direction": [1, 0, 0]},
            {"kind": "tray", "shape": "rect", "width": 300, "depth": 100, "at": [0, 200, 0], "direction": [0, 1, 0]}
        ]}),
    );
    run(
        &mut s,
        "family",
        json!({"name": "Conduit Bend", "category": "conduitfitting", "kind": "bend", "types": {"A": {}}, "connectors": [
            {"kind": "conduit", "size": 25, "at": [-100, 0, 0], "direction": [-1, 0, 0]},
            {"kind": "conduit", "size": 25, "at": [0, 100, 0], "direction": [0, 1, 0]}
        ]}),
    );
    // It all saves and opens as it was.
    let back = Model::from_json(&s.model.to_json().unwrap()).unwrap();
    for f in ["Rect Elbow", "D", "Spigot", "Tray Tee", "Conduit Bend"] {
        assert_eq!(back.families[f], s.model.families[f], "{f}");
    }
}

#[test]
fn a_fan_coil_s_duct_connectors_carry_the_air_each_is_for() {
    let mut s = Session::new();
    // A fan coil's two ends: rectangular, sized by its type; and a round spigot.
    run(
        &mut s,
        "family",
        json!({
            "name": "Fan Coil", "category": "mechanical",
            "parameters": [{"name": "W", "kind": "length", "value": 400}, {"name": "D", "kind": "length", "value": 200}],
            "types": {"400x200": {}, "600x300": {"W": 600, "D": 300}},
            "connectors": [
                {"kind": "duct", "domain": "return_air", "shape": "rect", "at": [-300, 0, 0], "direction": [-1, 0, 0], "width": "W", "depth": "D"},
                {"kind": "duct", "domain": "supply_air", "shape": "rect", "at": [0, 300, 0], "direction": [0, 1, 0], "width": "W", "depth": "D"}
            ]
        }),
    );
    let v = s.model.families["Fan Coil"].connector_values("600x300", &Default::default()).unwrap();
    let said = |c: &crate::family::ConnectorValues| (c.domain, c.width, c.depth);
    use crate::family::Domain;
    assert_eq!(
        v.iter().map(said).collect::<Vec<_>>(),
        [(Some(Domain::ReturnAir), Some(600.0), Some(300.0)), (Some(Domain::SupplyAir), Some(600.0), Some(300.0))]
    );
    // Its trays and conduits, on equipment, open as they were.
    run(
        &mut s,
        "family",
        json!({"name": "Panel Entry", "category": "equipment", "types": {"A": {}}, "connectors": [
            {"kind": "tray", "shape": "rect", "width": 300, "depth": 100, "at": [-200, 0, 0], "direction": [-1, 0, 0]},
            {"kind": "conduit", "size": 25, "at": [-100, 0, 0], "direction": [-1, 0, 0]}
        ]}),
    );
    let back = Model::from_json(&s.model.to_json().unwrap()).unwrap();
    for f in ["Fan Coil", "Panel Entry"] {
        assert_eq!(back.families[f], s.model.families[f], "{f}");
    }
}

#[test]
fn a_domain_that_does_not_suit_its_connector_is_refused() {
    let mut s = Session::new();
    let family = |category: &str, c: Value| json!({"name": "F", "category": category, "types": {"A": {}}, "connectors": [c]});
    let pipe = |d: &str| json!({"kind": "pipe", "domain": d, "at": [0, 0, 0], "direction": [1, 0, 0], "size": 50});
    let duct = |d: &str| json!({"kind": "duct", "domain": d, "at": [0, 0, 0], "direction": [1, 0, 0], "size": 200});
    let tray = |d: &str| json!({"kind": "tray", "domain": d, "shape": "rect", "width": 300, "depth": 100, "at": [0, 0, 0], "direction": [1, 0, 0]});
    let conduit = |d: &str| json!({"kind": "conduit", "domain": d, "at": [0, 0, 0], "direction": [1, 0, 0], "size": 25});
    // Each carrier's own domains are taken.
    let mut n = 0;
    let mut takes = |s: &mut Session, category: &str, c: Value| {
        n += 1;
        let mut f = family(category, c);
        f["name"] = json!(format!("F{n}"));
        run(s, "family", f);
    };
    for d in [
        "cold",
        "hot",
        "waste",
        "vent",
        "storm",
        "gas",
        "irrigation",
        "fire",
        "recirculation",
        "hydronic_supply",
        "hydronic_return",
        "refrigerant",
        "other",
    ] {
        takes(&mut s, "plumbing", pipe(d));
    }
    for d in ["supply_air", "return_air", "exhaust_air", "outside_air", "other"] {
        takes(&mut s, "equipment", duct(d));
    }
    for d in ["power", "data", "control", "other"] {
        takes(&mut s, "equipment", tray(d));
        takes(&mut s, "equipment", conduit(d));
    }
    // Another's is refused, and the refusal lists what it takes.
    for (category, c, says) in [
        ("plumbing", pipe("supply_air"), "irrigation"),
        ("plumbing", pipe("power"), "cold"),
        ("equipment", duct("cold"), "supply_air"),
        ("equipment", duct("data"), "exhaust_air"),
        ("equipment", tray("waste"), "control"),
        ("equipment", conduit("return_air"), "power"),
    ] {
        let e = fails(&mut s, "family", family(category, c.clone()));
        assert!(e.contains("domain") && e.contains(says), "{c}: {e}");
    }
    // A duct connector needs its domain, unless a duct fitting's or accessory's, which takes its duct's; a tray's and a
    // conduit's may go without one (a tray carries power and data side by side).
    let none = json!({"kind": "duct", "at": [0, 0, 0], "direction": [1, 0, 0], "size": 200});
    let e = fails(&mut s, "family", family("equipment", none.clone()));
    assert!(e.contains("domain") && e.contains("duct fitting"), "{e}");
    let mut f = family("ductfitting", none);
    f["name"] = json!("Coupling");
    run(&mut s, "family", f);
    let mut f = family("equipment", json!({"kind": "conduit", "at": [0, 0, 0], "direction": [1, 0, 0], "size": 25}));
    f["name"] = json!("Box");
    run(&mut s, "family", f);
    // A data or an earthing connector still takes none.
    let e = fails(&mut s, "family", family("equipment", json!({"kind": "data", "at": [0, 0, 0], "domain": "data"})));
    assert!(e.contains("domain"), "{e}");
}
