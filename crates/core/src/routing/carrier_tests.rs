//! The duct, cable tray and conduit layers (R-9, WP18 and WP19) driven through commands: taps, transitions, the elbows a
//! rectangular duct falls back through, a duct's roll, tray bends by their plane, a conduit landing on a tray, conduit bends
//! at the code's radius and bent in the run, and `carrier_fill` reading the run's own section.

use serde_json::{Value, json};

use crate::engine::Session;
use crate::model::{Component, Element, Id};

fn run(s: &mut Session, id: &str, p: Value) -> Value {
    s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"))
}

fn fails(s: &mut Session, id: &str, p: Value) -> String {
    let before = s.model.clone();
    let e = s.execute(id, &p).expect_err(&format!("{id} {p} should be refused"));
    assert!(s.model == before, "a refused {id} changes nothing");
    e
}

fn ids(r: &Value) -> Vec<Id> {
    r["ids"].as_array().unwrap().iter().map(|v| v.as_u64().unwrap()).collect()
}

fn fittings(s: &Session) -> Vec<(Id, Component)> {
    s.model
        .elements
        .iter()
        .filter_map(|(id, e)| match e {
            Element::Component(c) if c.fitting.is_some() => Some((*id, c.clone())),
            _ => None,
        })
        .collect()
}

fn role(s: &Session, c: &Component) -> crate::routing::FittingRole {
    s.model.families.get(&c.family).and_then(|f| f.routing.clone()).unwrap()
}

fn length(s: &Session, id: Id) -> f64 {
    crate::commands::element_json(&s.model, id)["length"].as_f64().unwrap()
}

fn number(c: &Component, name: &str) -> f64 {
    c.params.get(name).and_then(Value::as_f64).unwrap_or_else(|| panic!("{name} in {:?}", c.params))
}

fn word(s: &Session, w: &str) -> String {
    s.model.language.word(w).to_string()
}

fn prefer_taps(s: &mut Session, name: &str) {
    let mut t = s.model.types.runs["duct"][name].routing.clone().unwrap();
    t.preferred_junction = crate::routing::Junction::Tap;
    run(s, "type", json!({"category": "duct", "name": name, "routing": t}));
}

#[test]
fn a_rectangular_branch_taps_the_main_and_leaves_it_whole() {
    let mut s = Session::new();
    prefer_taps(&mut s, "Rectangular Duct");
    let main_size = json!({"width": 600, "depth": 300});
    let main =
        ids(&run(&mut s, "duct", json!({"points": [[0, 0], [4000, 0]], "type": "Rectangular Duct", "size": main_size, "offset": 2800})))[0];
    let r = run(
        &mut s,
        "duct",
        json!({"points": [[2000, 0], [2000, 1500]], "type": "Rectangular Duct", "size": {"width": 300, "depth": 200}, "offset": 2800}),
    );
    let branch = ids(&r)[0];
    assert_eq!(r["fittings"]["split"], json!([]), "{r}");
    let m = s.model.elements.get(main).and_then(Element::run).unwrap();
    assert_eq!((m.start.0, m.end.0), (0.0, 4000.0), "the main stays whole");
    let f = fittings(&s);
    assert_eq!(f.len(), 1, "{f:?}");
    assert_eq!(role(&s, &f[0].1).part, crate::routing::Part::Tap);
    assert_eq!(f[0].1.family, word(&s, "Rectangular Duct Tap"));
    // Its base on the main's flat side, 300 mm out from its axis; the branch cut back past its collar.
    let o = crate::routing::fitting::origin(&s.model, &f[0].1);
    assert!((o[1] - 300.0).abs() < 1e-6, "{o:?}");
    let (at, _) = s.model.component_connectors(&f[0].1).into_iter().map(|(_, a, d)| (a.unwrap(), d.unwrap())).next().unwrap();
    assert!((length(&s, branch) - (1500.0 - at[1])).abs() < 0.006);
    // The tap's size is the branch's.
    let (k, _, _) = &s.model.component_connectors(&f[0].1)[0];
    assert_eq!((k.width, k.depth), (Some(300.0), Some(200.0)));
}

#[test]
fn a_round_tap_lies_on_its_mains_circle() {
    let mut s = Session::new();
    prefer_taps(&mut s, "Round Duct");
    run(&mut s, "duct", json!({"points": [[0, 0], [4000, 0]], "type": "Round Duct", "size": 400, "offset": 2800}));
    run(&mut s, "duct", json!({"points": [[2000, 0], [2000, 1500]], "type": "Round Duct", "size": 200, "offset": 2800}));
    let f = fittings(&s);
    assert_eq!(f.len(), 1, "{f:?}");
    let tap = &f[0].1;
    // The main's diameter set into the tap, which sinks its collar to the main's circle.
    let main_d = role(&s, tap).host.first().cloned().expect("a round tap names its main's diameter");
    assert!((number(tap, &main_d) - 401.0).abs() < 1e-6, "{:?}", tap.params);
    let solids = crate::view3d::solids(&s.model);
    let mesh: Vec<[f64; 3]> = solids.iter().filter(|x| x.owner() == f[0].0).flat_map(|x| x.corners()).collect();
    assert!(!mesh.is_empty());
    // Nothing of it stands off the main: its lowest reaches into the main's circle, as deep as the collar's edge meets it.
    let r_main: f64 = 401.0 / 2.0;
    let r_tap: f64 = 201.0 / 2.0;
    let deepest = mesh.iter().map(|q| (q[1].powi(2) + (q[2] - 2800.0).powi(2)).sqrt()).fold(f64::MAX, f64::min);
    let sunk = (r_main * r_main - r_tap * r_tap).sqrt();
    assert!(deepest <= sunk + 1.0, "the tap reaches {deepest} from the main's axis; its collar's edge meets the circle at {sunk}");
}

/// A rectangular duct L of 400 × 200: a leg of 3000 along x, then `short` along y.
fn duct_l(short: f64) -> Session {
    let mut s = Session::new();
    let size = json!({"width": 400, "depth": 200});
    run(&mut s, "duct", json!({"points": [[0, 0], [3000, 0], [3000, short]], "type": "Rectangular Duct", "size": size, "offset": 2800}));
    s
}

#[test]
fn a_radius_elbow_that_does_not_fit_falls_back_to_a_square_throat_with_vanes() {
    let elbow = word(&Session::new(), "Rectangular Duct Elbow");
    // Room enough: the code's first ratio, a radius of 1.5 widths.
    let s = duct_l(3000.0);
    let f = fittings(&s);
    assert_eq!(f.len(), 1, "{f:?}");
    assert_eq!((f[0].1.family.as_str(), f[0].1.type_name.as_str()), (elbow.as_str(), "1.5 W"));
    // 500 mm: a 1.5 W elbow takes off 600; the 1.0 W one 400.
    let s = duct_l(500.0);
    let f = fittings(&s);
    assert_eq!((f[0].1.family.as_str(), f[0].1.type_name.as_str()), (elbow.as_str(), "1.0 W"), "{f:?}");
    // 380 mm: neither radius fits; the square throat takes off 250.
    let s = duct_l(380.0);
    let f = fittings(&s);
    assert_eq!(f.len(), 1, "{f:?}");
    let square = word(&s, "Rectangular Duct Square Throat Elbow");
    assert_eq!(f[0].1.family, square);
    let fam = s.model.families.get(&square).unwrap();
    assert!(fam.forms.len() >= 3, "its body and its turning vanes: {} forms", fam.forms.len());
    assert!(s.model.warnings().iter().all(|w| !w.to_string().contains("needs")), "no warning: {:?}", s.model.warnings());
    // The order is the mechanical code's: with 1.0 alone, the starter type's elbows are a 1.0 W one, then the square throat.
    let mut s = Session::new();
    run(&mut s, "building_code", json!({"discipline": "mechanical", "rules": {"duct_fittings": {"elbow_ratios": [1.0]}}}));
    let types = crate::routing::starters::run_types(&s.model, s.model.language);
    let (_, _, rect) = types.iter().find(|(_, n, _)| *n == "Rectangular Duct").unwrap();
    let elbows: Vec<(String, Option<String>, bool)> = rect
        .routing
        .as_ref()
        .unwrap()
        .elbow
        .iter()
        .map(|r| (r.family.clone(), r.type_name.clone(), r.when.as_ref().is_some_and(|w| w.fits)))
        .collect();
    assert_eq!(elbows, vec![(elbow.clone(), Some("1.0 W".into()), true), (square, None, false)]);
}

#[test]
fn a_rect_to_round_transition_meets_both_sections() {
    let mut s = Session::new();
    let rect = ids(&run(
        &mut s,
        "duct",
        json!({"points": [[0, 0], [2000, 0]], "type": "Rectangular Duct", "size": {"width": 400, "depth": 200}, "offset": 2800}),
    ))[0];
    let round = ids(&run(&mut s, "duct", json!({"points": [[2000, 0], [4000, 0]], "type": "Round Duct", "size": 250, "offset": 2800})))[0];
    let f = fittings(&s);
    assert_eq!(f.len(), 1, "{f:?}");
    let t = &f[0].1;
    assert_eq!(t.family, word(&s, "Rectangular to Round Transition"));
    assert_eq!(t.fitting.as_ref().unwrap().joins, vec![Some(s.model.guid(rect)), Some(s.model.guid(round))]);
    let placed = s.model.component_connectors(t);
    let (k0, a0, _) = &placed[0];
    let (k1, a1, _) = &placed[1];
    assert_eq!((k0.width, k0.depth), (Some(400.0), Some(200.0)), "the rectangular side is the duct's");
    assert_eq!(k1.size, Some(251.0), "the round side is the round duct's outside");
    let (a0, a1) = (a0.unwrap(), a1.unwrap());
    // Each run ends at its connector.
    assert!((length(&s, rect) - a0[0]).abs() < 0.006 && (length(&s, round) - (4000.0 - a1[0])).abs() < 0.006);
    // Its sides slope at the code's 30° at most: the widest change is 400 − 251, half of it each side.
    let body = (a1[0] - a0[0]) - 2.0 * 50.0;
    assert!(body + 1e-6 >= (400.0 - 251.0) / 2.0 / 30f64.to_radians().tan(), "{body}");
    // A gentler code's angle makes it longer.
    run(&mut s, "building_code", json!({"discipline": "mechanical", "rules": {"duct_fittings": {"transition_angle": 15}}}));
    run(&mut s, "fittings", json!({}));
    let t = &fittings(&s)[0].1;
    let placed = s.model.component_connectors(t);
    let longer = placed[1].1.unwrap()[0] - placed[0].1.unwrap()[0] - 2.0 * 50.0;
    assert!(longer + 1e-6 >= (400.0 - 251.0) / 2.0 / 15f64.to_radians().tan() && longer > body + 100.0, "{longer} {body}");
}

#[test]
fn a_rolled_duct_lies_on_its_side_and_its_elbow_turns_with_it() {
    let mut s = Session::new();
    let size = json!({"width": 400, "depth": 200});
    let r = run(
        &mut s,
        "duct",
        json!({"points": [[0, 0], [3000, 0], [3000, 3000]], "type": "Rectangular Duct", "size": size, "offset": 2800, "roll": 90}),
    );
    let d = ids(&r);
    let j = crate::commands::element_json(&s.model, d[0]);
    assert_eq!((j["width"].as_f64(), j["depth"].as_f64()), (Some(200.0), Some(400.0)), "on its side: {j}");
    assert_eq!(j["roll"].as_f64(), Some(90.0));
    let f = fittings(&s);
    assert_eq!(f.len(), 1, "{f:?}");
    let placed = s.model.component_connectors(&f[0].1);
    assert_eq!((placed[0].0.width, placed[0].0.depth), (Some(200.0), Some(400.0)), "the elbow lies on its side too");
    // Its size stays what it was made in; a quarter turn back stands it up.
    assert_eq!(
        s.model.elements.get(d[0]).and_then(Element::run).unwrap().size,
        Some(crate::routing::Size::Rect { width: 400.0, depth: 200.0 })
    );
    run(&mut s, "modify", json!({"ids": d, "roll": 0}));
    let placed = s.model.component_connectors(&fittings(&s)[0].1);
    assert_eq!((placed[0].0.width, placed[0].0.depth), (Some(400.0), Some(200.0)));
    let e = fails(&mut s, "modify", json!({"id": d[0], "roll": 45}));
    assert!(e.contains("quarter turns"), "{e}");
    let e = fails(&mut s, "pipe", json!({"points": [[0, 5000], [1000, 5000]], "type": "PVC Water", "size": 50, "roll": 90}));
    assert!(e.contains("roll"), "{e}");
}

#[test]
fn a_tray_turning_up_is_a_vertical_inside_bend() {
    let size = json!({"width": 300, "depth": 100});
    let mut s = Session::new();
    run(&mut s, "cable_tray", json!({"points": [[0, 0], [3000, 0]], "type": "Ladder Tray", "size": size, "offset": 2500}));
    run(
        &mut s,
        "cable_tray",
        json!({"points": [[3000, 0], [3000, 0]], "type": "Ladder Tray", "size": size, "offset": 2500, "end_offset": 4500}),
    );
    let f = fittings(&s);
    assert_eq!(f.len(), 1, "{f:?}");
    assert_eq!(role(&s, &f[0].1).orientation, Some(crate::routing::TrayOrientation::VerticalInside));
    assert_eq!(f[0].1.family, word(&s, "Cable Tray Vertical Inside Bend"));
    // Its radius one of the electrical code's.
    assert_eq!(f[0].1.type_name, "R300");
    let radii = &s.model.rules::<crate::routing::carriers::CableTrayBends>().radii;
    let types: Vec<String> = s.model.families[&f[0].1.family].types.keys().cloned().collect();
    assert_eq!(types.len(), radii.len(), "{types:?}");
    // Rising at a slope, not upright: still an inside bend, never a horizontal one tilted.
    let mut s = Session::new();
    run(&mut s, "cable_tray", json!({"points": [[0, 0], [3000, 0]], "type": "Ladder Tray", "size": size, "offset": 2500}));
    run(
        &mut s,
        "cable_tray",
        json!({"points": [[3000, 0], [6000, 0]], "type": "Ladder Tray", "size": size, "offset": 2500, "end_offset": 4232}),
    );
    let f = fittings(&s);
    assert_eq!(f.len(), 1, "{f:?}");
    let r = role(&s, &f[0].1);
    assert_eq!(r.orientation, Some(crate::routing::TrayOrientation::VerticalInside));
}

#[test]
fn a_conduit_ending_on_a_tray_joins_its_network() {
    let mut s = Session::new();
    let tray = ids(&run(
        &mut s,
        "cable_tray",
        json!({"points": [[0, 0], [4000, 0]], "type": "Ladder Tray", "size": {"width": 300, "depth": 100}, "offset": 2500}),
    ))[0];
    let g = s.model.run_geom(s.model.elements.get(tray).unwrap()).unwrap();
    let top = g.a[2] + g.depth / 2.0;
    // Two conduits rising from the tray's top, one to a far box.
    let a = ids(&run(
        &mut s,
        "conduit",
        json!({"points": [[1000, 50], [1000, 50]], "type": "PVC Conduit", "size": 25, "offset": top, "end_offset": top + 1500.0}),
    ))[0];
    let b = ids(&run(
        &mut s,
        "conduit",
        json!({"points": [[3000, -80], [3000, -80]], "type": "PVC Conduit", "size": 25, "offset": top, "end_offset": top + 1500.0}),
    ))[0];
    // One beside the tray, landing on nothing.
    let c = ids(&run(
        &mut s,
        "conduit",
        json!({"points": [[2000, 400], [2000, 400]], "type": "PVC Conduit", "size": 25, "offset": top, "end_offset": top + 1500.0}),
    ))[0];
    assert!(fittings(&s).is_empty(), "no fitting where a conduit lands on a tray");
    let n = run(&mut s, "network", json!({"carrier": "conduit"}));
    let groups = n["groups"].as_array().unwrap();
    let with = |id: Id| groups.iter().position(|g| g["elements"].as_array().unwrap().iter().any(|e| e.as_u64() == Some(id)));
    assert_eq!(with(a), with(b), "the tray joins them: {n}");
    assert!(with(a).is_some_and(|g| groups[g]["elements"].as_array().unwrap().iter().any(|e| e.as_u64() == Some(tray))));
    assert_ne!(with(c), with(a));
    // Their ends on the tray are no open ends; the one beside it is.
    let nodes = n["nodes"].as_array().unwrap();
    let open: Vec<&Value> = n["open"].as_array().unwrap().iter().map(|i| &nodes[i.as_u64().unwrap() as usize]).collect();
    let at_z = |v: &Value| v["at"][2].as_f64().unwrap();
    assert_eq!(open.iter().filter(|v| (at_z(v) - top).abs() < 1.0).count(), 1, "{open:?}");
    let ends = crate::routing::tools::open_ends(&s.model, Some(crate::routing::Carrier::Conduit), None);
    assert_eq!(ends.iter().filter(|p| (p.at[2] - top).abs() < 1.0).map(|p| p.owner).collect::<Vec<_>>(), vec![c]);
}

#[test]
fn conduit_bends_take_the_codes_radius_for_their_size() {
    let bends = Session::new().model.rules::<crate::routing::carriers::ConduitBends>();
    for (dn, outer) in [(25.0, 26.2), (50.0, 47.4)] {
        let mut s = Session::new();
        run(&mut s, "conduit", json!({"points": [[0, 0], [3000, 0], [3000, 3000]], "type": "PVC Conduit", "size": dn, "offset": 2800}));
        let f = fittings(&s);
        assert_eq!(f.len(), 1, "{f:?}");
        let r = role(&s, &f[0].1);
        let radius = r.radius.clone().expect("a conduit elbow names its radius");
        let want = bends.radius(outer).unwrap();
        assert!((number(&f[0].1, &radius) - want).abs() < 1e-6, "DN {dn}: {:?}, the code's {want}", f[0].1.params);
        // A 90° bend takes off its radius along each conduit, and the elbow's collar past it.
        let placed = s.model.component_connectors(&f[0].1);
        let takeoff = 3000.0 - placed.iter().map(|p| p.1.unwrap()[0]).fold(f64::MAX, f64::min);
        assert!(takeoff >= want - 1e-6, "{takeoff} {want}");
    }
    // The code changed, the elbow follows.
    let mut s = Session::new();
    run(
        &mut s,
        "building_code",
        json!({"discipline": "electrical", "rules": {"conduit_bends": {"rows": [{"outer": 200, "radius": 500}]}}}),
    );
    run(&mut s, "conduit", json!({"points": [[0, 0], [3000, 0], [3000, 3000]], "type": "PVC Conduit", "size": 25, "offset": 2800}));
    let f = fittings(&s);
    let r = role(&s, &f[0].1).radius.unwrap();
    assert!((number(&f[0].1, &r) - 500.0).abs() < 1e-6);
}

#[test]
fn bend_in_run_bends_a_conduit_without_a_fitting() {
    let mut s = Session::new();
    let mut t = s.model.types.runs["conduit"]["PVC Conduit"].routing.clone().unwrap();
    t.bend_in_run = true;
    run(&mut s, "type", json!({"category": "conduit", "name": "PVC Conduit", "routing": t}));
    let c = ids(&run(
        &mut s,
        "conduit",
        json!({"points": [[0, 0], [3000, 0], [3000, 2000]], "type": "PVC Conduit", "size": 25, "offset": 2800}),
    ));
    assert!(fittings(&s).is_empty(), "the bend is the conduit's own");
    let radius = s.model.rules::<crate::routing::carriers::ConduitBends>().radius(26.2).unwrap();
    // Each conduit's straight stops a radius short of the corner, and its length counts half the bend's arc.
    let [_, cut] = crate::routing::fitting::cuts(&s.model, c[0]);
    assert!((cut - radius).abs() < 1e-6, "{cut} {radius}");
    let arc = radius * std::f64::consts::FRAC_PI_2;
    assert!((length(&s, c[0]) - (3000.0 - radius + arc / 2.0)).abs() < 0.006, "{}", length(&s, c[0]));
    assert!((length(&s, c[1]) - (2000.0 - radius + arc / 2.0)).abs() < 0.006, "{}", length(&s, c[1]));
    // The 3D view draws the bend: something of the conduits stands at the arc's middle.
    let centre = [3000.0 - radius, radius];
    let mid = [centre[0] + radius * 45f64.to_radians().cos(), centre[1] - radius * 45f64.to_radians().sin()];
    let solids = crate::view3d::solids(&s.model);
    let reach = solids
        .iter()
        .filter(|x| c.contains(&x.owner()))
        .flat_map(|x| x.corners())
        .map(|q| ((q[0] - mid[0]).powi(2) + (q[1] - mid[1]).powi(2)).sqrt())
        .fold(f64::MAX, f64::min);
    assert!(reach < 26.2, "the nearest of the conduits to the arc's middle is {reach} mm off");
    // No warning, and the solver stays as a full solve would.
    assert!(s.model.warnings().iter().all(|w| !w.to_string().contains("conduit")), "{:?}", s.model.warnings());
}

#[test]
fn carrier_fill_reads_the_run_section_when_no_clear_section_is_given() {
    let mut s = Session::new();
    let c = ids(&run(&mut s, "conduit", json!({"points": [[0, 0], [3000, 0]], "type": "PVC Conduit", "size": 25, "offset": 2800})))[0];
    let r = run(&mut s, "carrier_fill", json!({"id": c, "profile": "nbr5410_2004", "areas": [20, 20]}));
    let inner = s
        .model
        .run_section(s.model.elements.get(c).and_then(Element::run).unwrap(), s.model.run_type(s.model.elements.get(c).unwrap()).unwrap())
        .inner
        .unwrap();
    let want = std::f64::consts::PI * inner * inner / 4.0;
    assert!((r["inside_mm2"].as_f64().unwrap() - want).abs() < 1e-6, "{r} {inner}");
    let t = ids(&run(
        &mut s,
        "cable_tray",
        json!({"points": [[0, 2000], [3000, 2000]], "type": "Ladder Tray", "size": {"width": 300, "depth": 100}, "offset": 2500}),
    ))[0];
    let r = run(&mut s, "carrier_fill", json!({"id": t, "profile": "ru_sp76_2016_max_fill", "areas": [20], "enclosure": "blind_box"}));
    assert!((r["inside_mm2"].as_f64().unwrap() - 300.0 * 100.0).abs() < 1e-6, "{r}");
}

#[test]
fn a_tapped_branch_is_one_network_with_its_main_and_no_warning() {
    let mut s = Session::new();
    prefer_taps(&mut s, "Round Duct");
    run(&mut s, "duct", json!({"points": [[0, 0], [4000, 0]], "type": "Round Duct", "size": 400, "offset": 2800}));
    run(&mut s, "duct", json!({"points": [[2000, 0], [2000, 1500]], "type": "Round Duct", "size": 200, "offset": 2800}));
    assert_eq!(fittings(&s).len(), 1);
    let n = run(&mut s, "network", json!({"carrier": "duct"}));
    assert_eq!(n["warnings"].as_array().unwrap().len(), 0, "{n}");
    assert_eq!(n["groups"].as_array().unwrap().len(), 1, "{n}");
}

#[test]
fn a_run_drawn_across_the_open_end_of_another_is_parted_there_and_joined() {
    for (cmd, t, size) in [
        ("pipe", "PVC Water", json!(50)),
        ("duct", "Rectangular Duct", json!({"width": 300, "depth": 200})),
        ("cable_tray", "Ladder Tray", json!({"width": 300, "depth": 100})),
    ] {
        let mut s = Session::new();
        run(&mut s, cmd, json!({"points": [[3000, 1500], [3000, 8000]], "type": t, "size": size}));
        // (Tests hold what a command solves to solving every joint of the model.)
        let r = run(&mut s, cmd, json!({"points": [[0, 1500], [9000, 1500]], "type": t, "size": size}));
        assert_eq!(r["fittings"]["placed"].as_array().map(Vec::len), Some(1), "{cmd}: {r}");
        assert_eq!(r["fittings"]["split"].as_array().map(Vec::len), Some(1), "{cmd}: {r}");
        // One moved there after it was drawn, too.
        let mut s = Session::new();
        run(&mut s, cmd, json!({"points": [[3000, 1500], [3000, 8000]], "type": t, "size": size}));
        let across = ids(&run(&mut s, cmd, json!({"points": [[0, 500], [9000, 500]], "type": t, "size": size})))[0];
        run(&mut s, "move", json!({"ids": [across], "by": [0, 1000]}));
        assert_eq!(fittings(&s).len(), 1, "{cmd}");
    }
}
