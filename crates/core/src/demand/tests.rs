//! CPFL's GED 13 (version 46.0, 19/03/2026) as printed, and its Example 3 worked by hand.

use super::*;

/// Tracer BIM's utilities, as a project that changed nothing reads them.
fn method(utility: &str) -> &'static Method {
    &find(utility).unwrap_or_else(|| panic!("{utility}")).0.method
}

fn cpfl() -> &'static ByTerms {
    match method("CPFL") {
        Method::Terms(t) => t,
        _ => panic!("CPFL works out a demand by terms"),
    }
}

fn enel() -> &'static ByAnnexes {
    match method("ENEL") {
        Method::Annexes(a) => a,
        _ => panic!("ENEL frames a supply by annexes"),
    }
}

fn celesc() -> &'static ByTable {
    match method("CELESC") {
        Method::Table(t) => t,
        _ => panic!("CELESC frames a supply by one table"),
    }
}

fn least_outlets(area: f64) -> Option<(u32, u32)> {
    cpfl().least_outlets(area)
}

fn lighting_factor(kw: f64) -> f64 {
    cpfl().lighting.at(kw)
}

fn heater_factor(n: u32) -> f64 {
    cpfl().heaters.at(f64::from(n.max(1)))
}

fn boiler_factor(n: u32) -> f64 {
    cpfl().boilers.at(f64::from(n))
}

fn appliance_factor(n: u32) -> f64 {
    cpfl().appliances.at(f64::from(n))
}

fn stove_factor(n: u32) -> f64 {
    cpfl().stoves.at(f64::from(n))
}

fn air_factor(n: u32) -> f64 {
    cpfl().air.at(f64::from(n))
}

fn motor_factor(rank: u32) -> f64 {
    cpfl().motors.at(f64::from(rank.max(1)))
}

fn window_air(btu: f64) -> Option<(f64, f64)> {
    cpfl().window_air(btu)
}

fn motor(cv: f64, phases: u32) -> Option<(f64, f64)> {
    cpfl().motor(cv, phases)
}

fn compute(i: &Input) -> Result<Output, String> {
    cpfl().compute(i)
}

#[derive(Clone, Copy)]
enum System {
    S127_220,
    S220_380,
}

fn category(system: System, c: f64, d: f64) -> Option<&'static Category> {
    cpfl().category(if matches!(system, System::S127_220) { "127/220" } else { "220/380" }, c, d)
}

#[derive(Clone, Copy, PartialEq)]
enum Network {
    Aerial,
    Aerial120240,
    Underground,
    Submersible,
}

fn annex(n: Network) -> &'static Annex {
    let name = match n {
        Network::Aerial => "aerial",
        Network::Aerial120240 => "aerial_120_240",
        Network::Underground => "underground",
        Network::Submersible => "underground_submersible",
    };
    enel().annex(name).unwrap_or_else(|| panic!("{name}"))
}

/// An annex's row with its columns as the tables print them.
struct Row {
    name: &'static str,
    lo: f64,
    hi: f64,
    breaker: f64,
    connection: (Option<u8>, f64, f64),
    entry: (f64, f64),
    earth: f64,
    junction_box: Option<&'static str>,
}

fn row(r: &'static AnnexRow) -> Row {
    Row {
        name: r.name.as_str(),
        lo: r.over,
        hi: r.up_to,
        breaker: r.breaker,
        connection: (r.connection.conductors_per_phase, r.connection.phase, r.connection.neutral),
        entry: (r.entry.phase, r.entry.neutral),
        earth: r.earthing,
        junction_box: r.junction_box.as_deref(),
    }
}

fn enel_row(n: Network, name: &str) -> Option<Row> {
    annex(n).rows.iter().find(|r| r.name == name).map(row)
}

struct Pick {
    rows: Vec<Row>,
}

fn enel_pick(n: Network, kw: f64, phases: Option<u8>) -> Option<Pick> {
    enel().pick(annex(n), kw, phases).map(|rows| Pick { rows: rows.into_iter().map(row).collect() })
}

struct Delta {
    names: Vec<&'static str>,
    breaker: f64,
    connection: (Option<u8>, f64, f64),
    entry: f64,
    earth: f64,
    measurement: &'static str,
}

fn delta_pick(amps: f64, phases: Option<u8>) -> Option<Vec<Delta>> {
    enel().by_current(amps, phases).map(|rows| {
        rows.into_iter()
            .map(|r| Delta {
                names: r.names.iter().map(String::as_str).collect(),
                breaker: r.breaker,
                connection: (r.connection.conductors_per_phase, r.connection.phase, r.connection.neutral),
                entry: r.entry,
                earth: r.earthing,
                measurement: r.measurement.as_str(),
            })
            .collect()
    })
}

/// A row of Celesc's Tabela 01 with its columns as printed.
struct Celesc {
    name: &'static str,
    lo: f64,
    hi: f64,
    demand: Option<(f64, f64)>,
    breaker: f64,
    phases: u8,
    wires: u8,
    connection: (f64, f64),
    entry: f64,
    earth: (f64, f64),
}

fn celesc_of(r: &'static TableRow) -> Celesc {
    Celesc {
        name: r.name.as_str(),
        lo: r.over,
        hi: r.up_to,
        demand: r.demand_up_to.map(|hi| (r.demand_over.unwrap_or(0.0), hi)),
        breaker: r.breaker,
        phases: r.phases,
        wires: r.wires,
        connection: (r.connection.copper, r.connection.aluminium),
        entry: r.entry,
        earth: (r.earthing.copper, r.earthing.copper_clad_steel),
    }
}

fn celesc_row(name: &str) -> Option<Celesc> {
    celesc().networks.iter().flat_map(|n| &n.rows).find(|r| r.name == name).map(celesc_of)
}

fn celesc_pick(network: &str, kw: f64, phases: Option<u8>) -> Option<Celesc> {
    let n = celesc().networks.iter().find(|n| n.network == network)?;
    celesc().pick(n, kw, phases).map(celesc_of)
}

fn near(a: f64, b: f64, e: f64) -> bool {
    (a - b).abs() <= e
}

#[test]
fn tabela_2_gives_the_least_outlets_by_built_area() {
    // (area, outlets of 100 W, kitchen outlets of 600 W, total W)
    for (a, n, k, total) in [
        (6.0, 1, 1, 700.0),
        (8.0, 1, 1, 700.0),
        (8.5, 3, 1, 900.0),
        (15.0, 3, 1, 900.0),
        (20.0, 4, 2, 1600.0),
        (30.0, 5, 2, 1700.0),
        (40.0, 6, 3, 2400.0),
        (115.0, 10, 3, 2800.0),
        (180.0, 12, 3, 3000.0),
        (250.0, 14, 3, 3200.0),
    ] {
        let (cn, ck) = least_outlets(a).unwrap();
        assert_eq!((cn, ck), (n, k), "{a} m2");
        assert!(near(f64::from(cn) * 100.0 + f64::from(ck) * 600.0, total, 1e-9), "{a} m2");
    }
    assert!(least_outlets(250.5).is_none(), "above 250 m2 the outlets are declared");
}

#[test]
fn the_factors_are_as_printed() {
    // Tabela 3
    for (c, f) in [(0.5, 0.86), (1.0, 0.86), (1.5, 0.75), (4.2, 0.52), (6.0, 0.45), (10.0, 0.27), (10.1, 0.24), (40.0, 0.24)] {
        assert!(near(lighting_factor(c), f, 1e-9), "{c} kW");
    }
    // Tabela 4
    for (n, f) in [(1, 1.0), (2, 1.0), (3, 0.84), (6, 0.65), (7, 0.60), (13, 0.46), (20, 0.40), (25, 0.38), (40, 0.38)] {
        assert!(near(heater_factor(n), f, 1e-9), "{n}");
    }
    // Tabela 5, 6, 7, 9
    assert_eq!([1, 2, 3, 9].map(boiler_factor), [1.0, 0.72, 0.62, 0.62]);
    assert_eq!([1, 2, 4, 5, 6, 7, 8, 9].map(appliance_factor), [1.0, 0.7, 0.7, 0.6, 0.6, 0.5, 0.5, 0.5]);
    assert_eq!(
        [1, 2, 3, 4, 9, 10, 11, 12, 15, 16, 25, 30].map(stove_factor),
        [1.0, 0.6, 0.48, 0.4, 0.31, 0.3, 0.3, 0.28, 0.28, 0.26, 0.26, 0.26]
    );
    assert_eq!([1, 10, 11, 20, 21, 31, 51, 200].map(air_factor), [1.0, 1.0, 0.9, 0.9, 0.82, 0.8, 0.75, 0.75]);
    // Tabela 10, by the rank of the motor
    assert_eq!([1, 2, 3, 5, 6].map(motor_factor), [1.0, 0.9, 0.8, 0.8, 0.7]);
}

#[test]
fn the_tables_of_equipment_are_as_printed() {
    assert_eq!(window_air(14000.0), Some((2100.0, 1900.0)));
    assert_eq!(window_air(7100.0), Some((1100.0, 900.0)));
    assert_eq!(window_air(30000.0), Some((4000.0, 3600.0)));
    assert_eq!(window_air(13000.0), None);
    assert_eq!(motor(1.0, 3), Some((1.52, 1.05)));
    assert_eq!(motor(10.0, 3), Some((11.54, 8.89)));
    assert_eq!(motor(0.5, 1), Some((1.18, 0.79)));
    assert_eq!(motor(5.0, 1), Some((6.16, 5.11)));
    assert_eq!(motor(20.0, 1), None, "Tabela 13 stops at 15 cv");
    // Tabela 14 goes on to 300 cv in version 46 (above 50 cv the supply is at medium voltage, its note 3).
    assert_eq!(motor(100.0, 3), Some((97.05, 80.55)));
    assert_eq!(motor(300.0, 3), Some((286.97, 232.44)));
    assert_eq!(motor(350.0, 3), None);
    assert_eq!(motor(2.5, 3), None);
}

#[test]
fn the_category_follows_the_load_and_the_demand() {
    let a = |c: f64, d: f64| category(System::S127_220, c, d).map(|k| k.name.as_str());
    assert_eq!(a(5.0, 0.0), Some("A1"));
    assert_eq!(a(10.0, 0.0), Some("A2"));
    assert_eq!(a(15.0, 0.0), Some("B1"));
    assert_eq!(a(20.0, 0.0), Some("B2"));
    assert_eq!(a(40.0, 22.0), Some("C1"));
    assert_eq!(a(46.1, 32.96), Some("C3"));
    assert_eq!(a(60.0, 47.0), Some("C4"));
    assert_eq!(a(70.0, 76.0), Some("C6"));
    assert_eq!(a(70.0, 76.1), None);
    assert_eq!(a(75.1, 10.0), None);
    let b = |c: f64, d: f64| category(System::S220_380, c, d).map(|k| k.name.as_str());
    assert_eq!(b(9.0, 0.0), Some("A3"));
    assert_eq!(b(14.0, 0.0), Some("A4"));
    assert_eq!(b(20.0, 0.0), Some("B3"));
    assert_eq!(b(30.0, 26.0), Some("C7"));
    assert_eq!(b(50.0, 66.0), Some("C10"));
    assert_eq!(b(70.0, 82.0), Some("C11"));
    // Version 46 moved C9's limit from 46 to 52 kVA.
    assert_eq!(b(50.0, 50.0), Some("C9"));
    assert_eq!(b(50.0, 52.1), Some("C10"));
    // The pieces of a category, as Tabelas 1A to 1C print them, aluminium included.
    let c3 = category(System::S127_220, 46.1, 33.0).unwrap();
    assert_eq!((c3.breaker, c3.cable, c3.aluminium, c3.conduit, c3.earthing), (100.0, 35.0, 35.0, 40.0, 10.0));
    let c11 = category(System::S220_380, 70.0, 80.0).unwrap();
    assert_eq!((c11.breaker, c11.cable, c11.aluminium, c11.conduit, c11.earthing), (125.0, 50.0, 50.0, 50.0, 16.0));
    let a1 = category(System::S127_220, 5.0, 0.0).unwrap();
    assert_eq!((a1.cable, a1.aluminium), (6.0, 10.0));
    // Version 46: B1 and B3 in a 32 mm conduit, C7's earthing conductor 6 mm².
    assert_eq!(category(System::S127_220, 15.0, 0.0).map(|k| k.conduit), Some(32.0));
    assert_eq!(category(System::S220_380, 20.0, 0.0).map(|k| k.conduit), Some(32.0));
    assert_eq!(category(System::S127_220, 20.0, 0.0).map(|k| k.conduit), Some(40.0));
    let c7 = category(System::S220_380, 30.0, 20.0).unwrap();
    assert_eq!((c7.breaker, c7.cable, c7.aluminium, c7.earthing), (40.0, 10.0, 16.0, 6.0));
}

fn load(w: f64, count: u32) -> Load {
    Load { w, count }
}

/// The residence of the GED's Example 3: 180 m², 12 rooms and the appliances it lists.
fn example_3() -> Input {
    Input {
        residential: true,
        area: Some(180.0),
        outlets: None,
        lighting_points: 12,
        other: None,
        heaters: vec![load(6500.0, 4), load(3000.0, 1), load(1000.0, 1)],
        boilers: vec![],
        appliances: vec![load(1500.0, 1), load(2000.0, 1), load(2500.0, 1)],
        stoves: vec![],
        air: vec![Air { va: 2100.0, w: 1900.0, count: 2 }],
        motors: vec![Motor { kva: 1.52, kw: 1.05, count: 2 }],
        special: vec![],
        hydro: vec![],
        commercial_air: false,
    }
}

#[test]
fn example_3_of_the_ged_comes_out() {
    let r = compute(&example_3()).unwrap();
    // C = 3000 + 1200 + 39800 + 2100 W.
    assert!(near(r.installed_kw, 46.1, 1e-9), "{}", r.installed_kw);
    assert!(near(r.terms.a, 4.2 * 0.52, 1e-9), "{}", r.terms.a);
    assert!(near(r.terms.b, 19.5, 1e-9));
    assert!(near(r.terms.d, 4.2, 1e-9));
    assert!(near(r.terms.f, 4.2, 1e-9));
    assert!(near(r.terms.g, 1.52 + 1.52 * 0.9, 1e-9));
    // The GED gets 32.96 kVA with its rounding of g to 2.88.
    assert!(near(r.demand_kva, 32.97, 0.02), "{}", r.demand_kva);
    assert_eq!(r.demand_kva.ceil(), 33.0);
}

#[test]
fn a_big_flat_declares_its_outlets() {
    let mut i = example_3();
    i.area = Some(300.0);
    assert!(compute(&i).is_err(), "above 250 m2 the outlets must be declared");
    i.outlets = Some(20);
    let r = compute(&i).unwrap();
    // 20 outlets of 100 W, the kitchen's 3 of 600 W and the lights.
    assert!(near(r.lighting_outlets_w, 2000.0 + 1800.0 + 1200.0, 1e-9), "{}", r.lighting_outlets_w);
}

#[test]
fn special_equipment_is_taken_at_a_power_factor_of_0_75_by_rank() {
    let mut i = example_3();
    i.special = vec![Special { kind: "resistance_weld".into(), kw: 4.0, count: 2 }];
    let r = compute(&i).unwrap();
    // 5.333 kVA at 1 and 5.333 at 0.6.
    assert!(near(r.terms.h, 4.0 / 0.75 * (1.0 + 0.6), 1e-9), "{}", r.terms.h);
}

#[test]
fn the_commercial_air_conditioners_have_their_own_factor() {
    let mut i = example_3();
    i.air = vec![Air { va: 2100.0, w: 1900.0, count: 11 }];
    assert!(near(compute(&i).unwrap().terms.f, 11.0 * 2.1, 1e-9));
    i.commercial_air = true;
    assert!(near(compute(&i).unwrap().terms.f, 11.0 * 2.1 * 0.9, 1e-9));
}

mod command {
    use crate::engine::Session;
    use serde_json::{Value, json};

    fn run(s: &mut Session, p: Value) -> Value {
        s.execute("demand", &p).unwrap_or_else(|e| panic!("demand {p}: {e}"))
    }

    fn example_3() -> Value {
        json!({
            "utility": "CPFL",
            "area": 180,
            "lighting_points": 12,
            "heaters": [{"w": 6500, "count": 4}, {"w": 3000}, {"w": 1000}],
            "appliances": [{"w": 1500}, {"w": 2000}, {"w": 2500}],
            "air_conditioners": [{"btu": 14000, "count": 2}],
            "motors": [{"cv": 1, "phases": 3, "count": 2}]
        })
    }

    #[test]
    fn the_ged_example_comes_out() {
        let mut s = Session::new();
        let r = run(&mut s, example_3());
        assert_eq!(r["utility"], "CPFL");
        assert!(r["installed_kw"].as_f64().is_some_and(|x| (x - 46.1).abs() < 1e-6), "{r}");
        assert_eq!(r["installed_kw_rounded_up"], 47.0);
        assert!(r["demand_kva"].as_f64().is_some_and(|x| (x - 32.97).abs() < 0.02), "{r}");
        assert_eq!(r["demand_kva_rounded_up"], 33.0);
        assert_eq!(r["category"]["name"], "C3");
        assert_eq!(r["category"]["breaker_a"], 100.0);
        assert_eq!(r["category"]["aluminium_mm2"], 35.0);
        assert!(r["source"].as_str().is_some_and(|x| x.contains("GED 13") && x.contains("46.0")), "{r}");
        assert_eq!(crate::engine::find("demand").map(|c| c.undoable), Some(false));
    }

    #[test]
    fn a_small_load_takes_its_category_from_the_load() {
        let mut s = Session::new();
        let r = run(&mut s, json!({"utility": "CPFL", "area": 40, "lighting_points": 4, "heaters": [{"w": 6500}], "system": "220/380"}));
        // 2400 + 400 + 6500 W: 9.3 kW.
        assert_eq!(r["category"]["name"], "A3");
    }

    #[test]
    fn another_utility_is_refused_and_named() {
        let mut s = Session::new();
        for u in ["Light", "EDP", "xx"] {
            let e = s.execute("demand", &json!({"utility": u, "area": 40})).unwrap_err();
            assert!(e.contains("CPFL") && e.contains("ENEL") && e.contains("CELESC") && e.contains(u), "{e}");
        }
        let e = s.execute("demand", &json!({"area": 40})).unwrap_err();
        assert!(e.contains("utility"), "{e}");
    }

    #[test]
    fn hostile_input_is_refused() {
        let mut s = Session::new();
        let ok = || json!({"utility": "CPFL", "area": 40, "lighting_points": 4});
        let mut bad = vec![json!([]), json!({}), json!({"utility": 5})];
        for (k, v) in [
            ("area", json!(-1)),
            ("area", json!("x")),
            ("area", json!(1e300)),
            ("outlets", json!(-1)),
            ("lighting_points", json!(1e10)),
            ("lighting_points", json!(-2)),
            ("system", json!("110")),
            ("building", json!("castle")),
            ("heaters", json!(5)),
            ("heaters", json!([5])),
            ("heaters", json!([{"w": -1}])),
            ("heaters", json!([{"w": 1e300}])),
            ("heaters", json!([{"w": 100, "count": 1e9}])),
            ("heaters", json!([{"w": 100, "colour": 1}])),
            ("air_conditioners", json!([{"btu": 13000}])),
            ("air_conditioners", json!([{}])),
            ("motors", json!([{"cv": 2.5, "phases": 3}])),
            ("motors", json!([{"cv": 1, "phases": 2}])),
            ("motors", json!([{}])),
            ("special", json!([{"kind": "laser", "kw": 1}])),
            ("special", json!([{"kind": "xray"}])),
            ("units", json!(1)),
        ] {
            let mut p = ok();
            p[k] = v;
            bad.push(p);
        }
        for p in bad {
            assert!(s.execute("demand", &p).is_err(), "{p}");
        }
    }
}

#[test]
fn enel_anexo_a_is_as_printed() {
    // GRI-0017 version 02: the ranges reach to what version 01 made available, and C8 (175 A) is new.
    let r = |n: &str| enel_row(Network::Aerial, n).map(|r| (r.lo, r.hi, r.breaker, r.connection, r.entry, r.earth));
    assert_eq!(r("A1"), Some((0.0, 5.0, 40.0, (Some(1), 10.0, 10.0), (10.0, 10.0), 10.0)));
    assert_eq!(r("B1"), Some((0.0, 11.0, 50.0, (Some(2), 10.0, 10.0), (10.0, 10.0), 10.0)));
    assert_eq!(r("B2"), Some((11.0, 14.0, 63.0, (Some(2), 16.0, 10.0), (16.0, 10.0), 16.0)));
    assert_eq!(r("C1"), Some((10.0, 15.0, 40.0, (Some(3), 10.0, 10.0), (10.0, 10.0), 10.0)));
    assert_eq!(r("C3"), Some((19.1, 24.0, 63.0, (Some(3), 16.0, 16.0), (25.0, 25.0), 16.0)));
    assert_eq!(r("C4"), Some((24.0, 30.0, 80.0, (Some(3), 35.0, 54.6), (25.0, 25.0), 16.0)));
    assert_eq!(r("C6"), Some((38.0, 48.0, 125.0, (Some(3), 35.0, 54.6), (50.0, 25.0), 25.0)));
    assert_eq!(r("C8"), Some((57.1, 67.0, 175.0, (Some(3), 50.0, 54.6), (95.0, 50.0), 50.0)));
    assert_eq!(r("C9"), Some((67.0, 75.0, 200.0, (Some(3), 95.0, 54.6), (95.0, 50.0), 50.0)));
    assert!(enel_row(Network::Aerial, "C10").is_none());
}

#[test]
fn enel_anexo_d_is_as_printed() {
    // Version 02: C5 (175 A) is new and the 200 A row is C6.
    let r = |n: &str| enel_row(Network::Underground, n).map(|r| (r.hi, r.breaker, r.connection, r.entry, r.earth));
    assert_eq!(r("A1"), Some((8.0, 63.0, (None, 16.0, 16.0), (16.0, 16.0), 16.0)));
    assert_eq!(r("B2"), Some((18.0, 80.0, (None, 25.0, 25.0), (25.0, 25.0), 16.0)));
    assert_eq!(r("C3"), Some((48.0, 125.0, (None, 50.0, 25.0), (50.0, 25.0), 25.0)));
    assert_eq!(r("C4"), Some((57.1, 150.0, (None, 95.0, 25.0), (50.0, 25.0), 50.0)));
    assert_eq!(r("C5"), Some((67.0, 175.0, (None, 95.0, 25.0), (95.0, 25.0), 95.0)));
    assert_eq!(r("C6"), Some((75.0, 200.0, (None, 150.0, 95.0), (150.0, 95.0), 95.0)));
    assert!(enel_row(Network::Underground, "C7").is_none());
}

#[test]
fn enel_picks_the_row_whose_range_holds_the_load() {
    let name = |n: Network, c: f64, ph: Option<u8>| enel_pick(n, c, ph).map(|p| p.rows.iter().map(|r| r.name).collect::<Vec<_>>());
    // Every range that holds the load, the smaller supply first: version 02's ranges overlap.
    assert_eq!(name(Network::Aerial, 3.0, None), Some(vec!["A1", "B1"]));
    assert_eq!(name(Network::Aerial, 5.0, Some(1)), Some(vec!["A1"]));
    assert_eq!(name(Network::Aerial, 6.0, Some(1)), Some(vec!["A2"]));
    assert_eq!(name(Network::Aerial, 12.0, None), Some(vec!["B2", "C1"]));
    assert_eq!(name(Network::Aerial, 12.0, Some(3)), Some(vec!["C1"]));
    assert_eq!(name(Network::Aerial, 12.0, Some(2)), Some(vec!["B2"]));
    assert_eq!(name(Network::Aerial, 20.5, None), Some(vec!["C3"]));
    assert_eq!(name(Network::Aerial, 60.0, None), Some(vec!["C8"]));
    assert_eq!(name(Network::Aerial, 75.0, None), Some(vec!["C9"]));
    assert_eq!(name(Network::Aerial, 75.1, None), None);
    // A single-phase load past A2 takes nothing single-phase.
    assert_eq!(name(Network::Aerial, 9.0, Some(1)), None);
    assert_eq!(name(Network::Underground, 72.0, None), Some(vec!["C6"]));
    assert_eq!(name(Network::Underground, 62.0, None), Some(vec!["C5"]));
    assert_eq!(name(Network::Underground, 75.5, None), None);
    assert_eq!(name(Network::Underground, 8.5, None), Some(vec!["A2"]));
    assert_eq!(name(Network::Underground, 0.0, None), Some(vec!["A1"]));
}

mod enel {
    use crate::engine::Session;
    use serde_json::{Value, json};

    fn run(s: &mut Session, p: Value) -> Value {
        s.execute("demand", &p).unwrap_or_else(|e| panic!("demand {p}: {e}"))
    }

    #[test]
    fn an_aerial_supply_is_framed_by_its_installed_load() {
        let mut s = Session::new();
        let r = run(&mut s, json!({"utility": "ENEL", "network": "aerial", "installed_kw": 26, "phases": 3}));
        assert_eq!(r["utility"], "ENEL");
        assert_eq!(r["category"]["name"], "C4", "{r}");
        assert_eq!(r["category"]["breaker_a"], 80.0);
        assert_eq!(r["category"]["entry_mm2"], json!({"phase": 25.0, "neutral": 25.0}));
        assert_eq!(r["category"]["available_kw"], Value::Null, "version 02 prints no power made available");
        assert!(r["source"].as_str().is_some_and(|x| x.contains("GRI-0017") && x.contains("06/03/2025")), "{r}");
        assert_eq!(r["demand_kva"], Value::Null, "the ET leaves the demand to the designer");
        assert!(r["demand_note"].as_str().is_some_and(|x| x.contains("note 11")), "{r}");
        assert_eq!(crate::engine::find("demand").map(|c| c.undoable), Some(false));
    }

    #[test]
    fn an_underground_supply_has_its_own_annex() {
        let mut s = Session::new();
        let r = run(&mut s, json!({"utility": "ENEL", "network": "underground", "installed_kw": 40}));
        assert_eq!(r["category"]["name"], "C3");
        assert_eq!(r["category"]["measurement"], "indirect");
        assert_eq!(r["annex"], "D");
    }

    #[test]
    fn the_designers_demand_is_carried_and_never_worked_out() {
        let mut s = Session::new();
        let r = run(&mut s, json!({"utility": "ENEL", "network": "aerial", "installed_kw": 10, "demand_kva": 7.5}));
        assert_eq!(r["demand_kva"], 7.5);
    }

    #[test]
    fn two_candidates_are_both_named() {
        let mut s = Session::new();
        let r = run(&mut s, json!({"utility": "ENEL", "network": "aerial", "installed_kw": 12}));
        assert_eq!(r["candidates"], json!(["B2", "C1"]));
        assert_eq!(r["category"]["name"], "B2");
    }

    #[test]
    fn above_the_table_the_reply_says_where_it_ends() {
        let mut s = Session::new();
        let r = run(&mut s, json!({"utility": "ENEL", "network": "aerial_120_240", "installed_kw": 20}));
        assert_eq!(r["category"], Value::Null);
        assert!(r["category_note"].as_str().is_some_and(|n| n.contains("12")), "{r}");
        let r = run(&mut s, json!({"utility": "ENEL", "network": "aerial", "installed_kw": 80}));
        assert!(r["category_note"].as_str().is_some_and(|n| n.contains("75") && n.contains("primary")), "{r}");
    }

    #[test]
    fn hostile_or_misplaced_input_is_refused() {
        let mut s = Session::new();
        for p in [
            json!({"utility": "ENEL"}),
            json!({"utility": "ENEL", "network": "aerial"}),
            json!({"utility": "ENEL", "installed_kw": 5}),
            json!({"utility": "ENEL", "network": "sky", "installed_kw": 5}),
            json!({"utility": "ENEL", "network": "aerial", "installed_kw": -1}),
            json!({"utility": "ENEL", "network": "aerial", "installed_kw": 1e300}),
            json!({"utility": "ENEL", "network": "aerial", "installed_kw": "x"}),
            json!({"utility": "ENEL", "network": "aerial", "installed_kw": 5, "phases": 2.5}),
            json!({"utility": "ENEL", "network": "aerial", "installed_kw": 5, "phases": 4}),
            json!({"utility": "ENEL", "network": "aerial", "installed_kw": 5, "demand_kva": -2}),
            json!({"utility": "ENEL", "network": "aerial", "installed_kw": 5, "area": 40}),
            json!({"utility": "ENEL", "network": "aerial", "installed_kw": 5, "units": 1}),
            json!({"utility": "CPFL", "area": 40, "network": "aerial"}),
            json!({"utility": "CPFL", "area": 40, "installed_kw": 5}),
        ] {
            assert!(s.execute("demand", &p).is_err(), "{p}");
        }
    }
}

#[test]
fn enel_anexo_c_and_e_are_as_printed() {
    let r = |n: Network, c: &str| enel_row(n, c).map(|r| (r.breaker, r.connection, r.entry, r.earth));
    assert_eq!(r(Network::Aerial120240, "A1"), Some((40.0, (Some(1), 10.0, 10.0), (10.0, 10.0), 10.0)));
    assert_eq!(r(Network::Aerial120240, "A2"), Some((50.0, (Some(1), 16.0, 16.0), (16.0, 16.0), 16.0)));
    assert_eq!(r(Network::Aerial120240, "B1"), Some((50.0, (Some(2), 16.0, 16.0), (16.0, 16.0), 16.0)));
    assert!(enel_row(Network::Aerial120240, "C1").is_none());
    assert_eq!(r(Network::Submersible, "B1"), Some((63.0, (None, 16.0, 16.0), (16.0, 16.0), 16.0)));
    assert_eq!(r(Network::Submersible, "C5"), Some((160.0, (None, 95.0, 95.0), (70.0, 70.0), 35.0)));
    assert_eq!(r(Network::Submersible, "C7"), Some((225.0, (None, 150.0, 150.0), (120.0, 120.0), 70.0)));
    assert_eq!(r(Network::Submersible, "C9"), Some((300.0, (None, 185.0, 185.0), (185.0, 185.0), 95.0)));
    assert_eq!(enel_row(Network::Submersible, "C4").and_then(|r| r.junction_box), Some("type 3"));
    assert_eq!(enel_row(Network::Submersible, "C3").and_then(|r| r.junction_box), Some("type 2"));
    let name = |n: Network, c: f64| enel_pick(n, c, None).map(|p| p.rows.iter().map(|r| r.name).collect::<Vec<_>>());
    // Version 02's limits: A1 up to 5 kW, A2 to 6, B1 to 12.
    assert_eq!(name(Network::Aerial120240, 5.0), Some(vec!["A1"]));
    assert_eq!(name(Network::Aerial120240, 5.5), Some(vec!["A2"]));
    assert_eq!(name(Network::Aerial120240, 12.0), Some(vec!["B1"]));
    assert_eq!(name(Network::Aerial120240, 12.5), None);
    assert_eq!(name(Network::Submersible, 100.0), Some(vec!["C9"]));
    assert_eq!(name(Network::Submersible, 100.5), None);
    assert_eq!(name(Network::Submersible, 19.0), Some(vec!["B3", "C1"]));
}

#[test]
fn enel_anexo_b_is_picked_by_the_current_of_the_demand() {
    let p = |a: f64, ph: Option<u8>| delta_pick(a, ph).map(|rows| rows.iter().map(|r| (r.names.join("/"), r.breaker)).collect::<Vec<_>>());
    assert_eq!(p(40.0, None), Some(vec![("A1".into(), 50.0), ("B3".into(), 50.0), ("C3".into(), 50.0)]));
    assert_eq!(p(40.0, Some(2)), Some(vec![("B3".into(), 50.0)]));
    assert_eq!(p(40.0, Some(3)), Some(vec![("C3".into(), 50.0)]));
    assert_eq!(p(90.0, Some(3)), Some(vec![("B6/C6".into(), 100.0)]));
    assert_eq!(p(300.0, None).map(|r| r[0].1), Some(300.0));
    assert_eq!(p(300.1, None), None);
    // Version 02: B4 and C4 connect by 16 mm² (16), and B9/C9 earth by 50 mm².
    let first = |a: f64, ph: Option<u8>| delta_pick(a, ph).and_then(|r| r.into_iter().next());
    assert_eq!(first(60.0, Some(3)).map(|r| r.connection), Some((Some(3), 16.0, 16.0)));
    assert_eq!(first(60.0, Some(2)).map(|r| r.connection), Some((Some(2), 16.0, 16.0)));
    assert_eq!(first(190.0, None).map(|r| r.earth), Some(50.0));
    let r = delta_pick(250.0, None).and_then(|r| r.into_iter().next());
    assert_eq!(
        r.map(|r| (r.breaker, r.connection, r.entry, r.earth, r.measurement)),
        Some((275.0, (Some(3), 150.0, 80.0), 150.0, 95.0, "indirect"))
    );
}

mod enel_more {
    use crate::engine::Session;
    use serde_json::{Value, json};

    fn run(s: &mut Session, p: Value) -> Value {
        s.execute("demand", &p).unwrap_or_else(|e| panic!("demand {p}: {e}"))
    }

    #[test]
    fn the_other_networks_have_their_annexes() {
        let mut s = Session::new();
        let r = run(&mut s, json!({"utility": "ENEL", "network": "aerial_120_240", "installed_kw": 8}));
        assert_eq!((&r["annex"], &r["category"]["name"]), (&json!("C"), &json!("B1")));
        let r = run(&mut s, json!({"utility": "ENEL", "network": "underground_submersible", "installed_kw": 40}));
        assert_eq!((&r["annex"], &r["category"]["name"], &r["category"]["junction_box"]), (&json!("E"), &json!("C4"), &json!("type 3")));
        assert_eq!(r["category"]["available_kw"], Value::Null);
        let r = run(&mut s, json!({"utility": "ENEL", "network": "aerial_delta", "demand_current_a": 70, "phases": 3}));
        assert_eq!(r["annex"], "B");
        assert_eq!(r["category"]["names"], json!(["C5"]));
        assert_eq!(r["category"]["breaker_a"], 80.0);
        assert_eq!(r["category"]["entry_mm2"], 25.0);
        assert_eq!(r["installed_kw"], Value::Null);
    }

    #[test]
    fn the_delta_network_goes_by_current_and_the_others_by_load() {
        let mut s = Session::new();
        for p in [
            json!({"utility": "ENEL", "network": "aerial_delta", "installed_kw": 10}),
            json!({"utility": "ENEL", "network": "aerial_delta"}),
            json!({"utility": "ENEL", "network": "aerial_delta", "demand_current_a": -1}),
            json!({"utility": "ENEL", "network": "aerial_delta", "demand_current_a": 1e300}),
            json!({"utility": "ENEL", "network": "aerial", "installed_kw": 10, "demand_current_a": 40}),
        ] {
            assert!(s.execute("demand", &p).is_err(), "{p}");
        }
        let r = run(&mut s, json!({"utility": "ENEL", "network": "aerial_delta", "demand_current_a": 400}));
        assert_eq!(r["category"], Value::Null);
        assert!(r["category_note"].as_str().is_some_and(|n| n.contains("300")), "{r}");
    }
}

/// Celesc's Tabela 01 (N-321.0001, rev. December 2025) as printed: each row's range, demand, breaker, phases and wires, branches and
/// earthing conductor.
#[test]
fn celesc_tabela_01_is_as_printed() {
    type Printed = (&'static str, f64, f64, Option<(f64, f64)>, f64, u8, u8, (f64, f64), f64, (f64, f64));
    let printed: [Printed; 13] = [
        ("A1", 0.0, 11.0, None, 50.0, 1, 2, (10.0, 10.0), 10.0, (10.0, 16.0)),
        ("A2", 11.0, 13.0, None, 63.0, 1, 2, (10.0, 10.0), 10.0, (10.0, 16.0)),
        ("M1", 0.0, 22.0, None, 50.0, 2, 3, (10.0, 10.0), 10.0, (10.0, 16.0)),
        ("M2", 22.0, 28.0, None, 63.0, 2, 3, (10.0, 10.0), 10.0, (10.0, 16.0)),
        ("M3", 28.0, 37.0, None, 90.0, 2, 3, (16.0, 25.0), 16.0, (16.0, 16.0)),
        ("M4", 37.0, 50.0, None, 100.0, 2, 3, (16.0, 25.0), 25.0, (16.0, 25.0)),
        ("B1", 13.0, 20.0, None, 50.0, 2, 3, (10.0, 10.0), 10.0, (10.0, 16.0)),
        ("B2", 20.0, 25.0, None, 63.0, 2, 3, (10.0, 10.0), 10.0, (10.0, 16.0)),
        ("C1", 25.0, 30.0, Some((0.0, 30.0)), 50.0, 3, 4, (10.0, 10.0), 10.0, (10.0, 16.0)),
        ("C2", 30.0, 42.0, Some((30.0, 40.0)), 63.0, 3, 4, (10.0, 25.0), 16.0, (16.0, 16.0)),
        ("C3", 42.0, 50.0, Some((40.0, 45.0)), 80.0, 3, 4, (16.0, 25.0), 16.0, (16.0, 16.0)),
        ("C4", 50.0, 65.0, Some((45.0, 60.0)), 100.0, 3, 4, (25.0, 35.0), 25.0, (16.0, 25.0)),
        ("C5", 65.0, 75.0, Some((60.0, 75.0)), 125.0, 3, 4, (35.0, 50.0), 50.0, (16.0, 35.0)),
    ];
    for (name, lo, hi, demand, breaker, phases, wires, connection, entry, earth) in printed {
        let r = celesc_row(name).unwrap_or_else(|| panic!("{name}"));
        assert_eq!((r.lo, r.hi, r.demand, r.breaker), (lo, hi, demand, breaker), "{name}");
        assert_eq!((r.phases, r.wires, r.connection, r.entry, r.earth), (phases, wires, connection, entry, earth), "{name}");
        // Each row is picked at the top of its range, on its network.
        let network = if name.starts_with('M') { "220/440" } else { "220/380" };
        assert_eq!(celesc_pick(network, hi, Some(phases)).map(|r| r.name), Some(name), "{name} at {hi} kW");
    }
}

#[test]
fn celesc_frames_a_unit_by_its_installed_load() {
    let name = |network: &str, kw: f64, phases: Option<u8>| celesc_pick(network, kw, phases).map(|r| r.name);
    // On 220/380 V: single-phase up to 13 kW, two-phase up to 25 kW, three-phase up to 75 kW (items 5.3.2.1 to 5.3.2.3).
    assert_eq!(name("220/380", 4.0, None), Some("A1"));
    assert_eq!(name("220/380", 12.0, None), Some("A2"));
    assert_eq!(name("220/380", 13.5, None), Some("B1"));
    assert_eq!(name("220/380", 26.0, None), Some("C1"));
    assert_eq!(name("220/380", 75.0, None), Some("C5"));
    assert_eq!(name("220/380", 75.5, None), None);
    // A three-phase appliance asks for three phases whatever the load: the first three-phase row.
    assert_eq!(name("220/380", 8.0, Some(3)), Some("C1"));
    assert_eq!(name("220/380", 8.0, Some(2)), Some("B1"));
    // On 220/440 V a single-phase unit of three wires goes up to 50 kW; below 13 kW two wires at 220 V come first.
    assert_eq!(name("220/440", 8.0, None), Some("A1"));
    assert_eq!(name("220/440", 18.0, None), Some("M1"));
    assert_eq!(name("220/440", 8.0, Some(2)), Some("M1"));
    assert_eq!(name("220/440", 50.5, None), None);
}

mod celesc_command {
    use crate::engine::Session;
    use serde_json::{Value, json};

    fn run(s: &mut Session, p: Value) -> Value {
        s.execute("demand", &p).unwrap_or_else(|e| panic!("demand {p}: {e}"))
    }

    /// An apartment whose electrical design installs 22.4 kW, two-phase at 220/380 V, and works out a demand of 19.24 kVA: by its
    /// installed load Tabela 01 makes it B2, a 63 A breaker, whatever the demand the design took.
    #[test]
    fn an_apartment_is_framed_by_its_installed_load_and_its_demand_is_carried() {
        let mut s = Session::new();
        let r = run(&mut s, json!({"utility": "CELESC", "installed_kw": 22.426, "demand_kva": 19.24}));
        assert_eq!(r["table"], "01");
        assert_eq!(r["network"], "220/380");
        assert_eq!(r["category"]["name"], "B2");
        assert_eq!(r["category"]["breaker_a"], 63.0);
        assert_eq!((&r["category"]["phases"], &r["category"]["wires"]), (&json!(2), &json!(3)));
        assert_eq!(r["category"]["connection_mm2"], json!({"copper": 10.0, "aluminium": 10.0}));
        assert_eq!(r["demand_kva"], 19.24);
        assert!(r["source"].as_str().is_some_and(|t| t.contains("N-321.0001")), "{r}");
        assert!(r["demand_note"].as_str().is_some_and(|t| t.contains("designer")), "{r}");
    }

    #[test]
    fn a_three_phase_unit_says_the_demand_printed_beside_it() {
        let mut s = Session::new();
        let r = run(&mut s, json!({"utility": "CELESC", "installed_kw": 45, "demand_kva": 47}));
        assert_eq!(r["category"]["name"], "C3");
        assert_eq!(r["category"]["demand_kva"], json!({"over": 40.0, "up_to": 45.0}));
        assert!(r["category_note"].as_str().is_some_and(|n| n.contains("47")), "{r}");
        let r = run(&mut s, json!({"utility": "CELESC", "installed_kw": 70}));
        assert!(r["category_note"].as_str().is_some_and(|n| n.contains("note 1")), "{r}");
        let r = run(&mut s, json!({"utility": "CELESC", "installed_kw": 90}));
        assert_eq!(r["category"], Value::Null);
        assert!(r["category_note"].as_str().is_some_and(|n| n.contains("5.2.2.8")), "{r}");
    }

    #[test]
    fn what_celesc_does_not_take_is_refused() {
        let mut s = Session::new();
        for p in [
            json!({"utility": "CELESC"}),
            json!({"utility": "CELESC", "installed_kw": -1}),
            json!({"utility": "CELESC", "installed_kw": 1e300}),
            json!({"utility": "CELESC", "installed_kw": 5, "network": "127/220"}),
            json!({"utility": "CELESC", "installed_kw": 5, "network": "220/440", "phases": 3}),
            json!({"utility": "CELESC", "installed_kw": 5, "phases": 4}),
            json!({"utility": "CELESC", "installed_kw": 5, "area": 40}),
            json!({"utility": "CELESC", "installed_kw": 5, "demand_current_a": 40}),
        ] {
            assert!(s.execute("demand", &p).is_err(), "{p}");
        }
    }
}

mod project_s_utility {
    use crate::engine::Session;
    use serde_json::{Value, json};

    fn run(s: &mut Session, id: &str, p: Value) -> Value {
        s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"))
    }

    /// CPFL's unit demand with its first category's A1 breaker changed to `a`.
    fn cpfl_with_a1(a: u32) -> Value {
        let c = crate::codes::find(crate::codes::Discipline::Electrical, "cpfl").unwrap();
        let mut u = c.sections["unit_demand"].clone();
        let rows = u["method"]["terms"]["categories"][0]["rows"].as_array_mut().unwrap();
        let a1 = rows.iter_mut().find(|r| r["name"] == "A1").unwrap();
        a1["breaker"] = json!(a);
        u
    }

    fn breaker(s: &mut Session, utility: &str) -> Value {
        let r = run(s, "demand", json!({"utility": utility, "area": 40}));
        r["category"]["breaker_a"].clone()
    }

    #[test]
    fn an_amendment_s_change_reaches_its_utility_wherever_it_stands_and_no_other() {
        let mut s = Session::new();
        let library = breaker(&mut s, "CPFL");
        run(&mut s, "building_code", json!({"discipline": "electrical", "set": "nbr-5410", "amendments": ["cpfl", "enel"]}));
        run(&mut s, "building_code", json!({"discipline": "electrical", "amend": "cpfl", "rules": {"unit_demand": cpfl_with_a1(40)}}));
        assert_eq!(breaker(&mut s, "CPFL"), json!(40.0), "CPFL's amendment holds 40 A though Enel stands over it");
        run(&mut s, "building_code", json!({"discipline": "electrical", "amendments": ["enel", "cpfl"]}));
        assert_eq!(breaker(&mut s, "CPFL"), json!(40.0), "in either order");
        run(&mut s, "building_code", json!({"discipline": "electrical", "amendments": ["enel"]}));
        assert_eq!(breaker(&mut s, "CPFL"), library, "CPFL no longer chosen: the library's");
    }

    #[test]
    fn a_project_held_to_a_utility_s_code_has_demand_take_that_utility_when_none_is_named() {
        let mut s = Session::new();
        assert!(s.execute("demand", &json!({"area": 40})).is_err(), "the project holds no utility's code, and none is named");
        for (code, utility, unit) in [("cpfl", "CPFL", json!({"area": 40})), ("hidropan", "HIDROPAN", json!({"installed_kw": 10}))] {
            run(&mut s, "building_code", json!({"discipline": "electrical", "set": "nbr-5410", "amendments": [code]}));
            let held = run(&mut s, "demand", unit.clone());
            assert_eq!(held["utility"], utility);
            let mut named = unit;
            named["utility"] = json!(utility);
            assert_eq!(held, run(&mut s, "demand", named), "the same as naming it");
        }
    }

    #[test]
    fn a_utility_s_tables_are_never_another_s() {
        let mut s = Session::new();
        let library = run(&mut s, "demand", json!({"utility": "CPFL", "area": 40}));
        run(&mut s, "building_code", json!({"discipline": "electrical", "set": "nbr-5410", "amendments": ["cpfl"]}));
        // Taking CPFL's method out of its amendment leaves CPFL's own, never Celesc's.
        let _ =
            s.execute("building_code", &json!({"discipline": "electrical", "amend": "cpfl", "rules": {"unit_demand": {"method": null}}}));
        let r = run(&mut s, "demand", json!({"utility": "CPFL", "area": 40}));
        assert_eq!(r["category"], library["category"], "{r}");
        assert!(!r.to_string().contains("N-321"), "no Celesc source: {r}");
    }

    #[test]
    fn a_change_to_a_utility_s_tables_is_made_in_its_amendment() {
        let mut s = Session::new();
        run(&mut s, "building_code", json!({"discipline": "electrical", "set": "nbr-5410", "amendments": ["cpfl"]}));
        // The project's own change has no utility it belongs to once another is chosen: it is refused, and says how.
        let e = s.execute("building_code", &json!({"discipline": "electrical", "rules": {"unit_demand": cpfl_with_a1(40)}})).unwrap_err();
        assert!(e.contains("amend"), "{e}");
        run(&mut s, "building_code", json!({"discipline": "electrical", "amendments": ["enel"]}));
        let r = run(&mut s, "demand", json!({"utility": "ENEL", "network": "aerial", "installed_kw": 10}));
        assert!(r.get("category").is_some() || r.get("annex").is_some(), "{r}");
    }
}

#[test]
fn every_row_holds_the_load_it_goes_up_to() {
    // At a row's upper end (inclusive) the row answers, never the next one: every utility's every table, by each method.
    for (s, _) in standards() {
        match &s.method {
            Method::Terms(t) => {
                for c in &t.categories {
                    for r in &c.rows {
                        // At its upper end, and at its demand's where it has one: this row, or one with the same ends.
                        let d = r.demand_up_to.unwrap_or(0.0);
                        let got = t.category(&c.system, r.installed_up_to, d).expect("a row up to its own end");
                        assert_eq!(
                            (got.installed_up_to, got.demand_up_to),
                            (r.installed_up_to, r.demand_up_to),
                            "{} {} {}: up to {} kW",
                            s.utility,
                            c.system,
                            r.name,
                            r.installed_up_to
                        );
                    }
                }
            }
            Method::Annexes(a) => {
                for annex in &a.networks {
                    for r in &annex.rows {
                        let got = a.pick(annex, r.up_to, Some(r.phases)).expect("a row up to its own end");
                        assert!(got.iter().any(|g| std::ptr::eq(*g, r)), "{} {}: up to {} kW", s.utility, annex.network, r.up_to);
                    }
                }
            }
            Method::Table(t) => {
                for n in &t.networks {
                    for r in &n.rows {
                        let got = t.pick(n, r.up_to, Some(r.phases)).expect("a row up to its own end");
                        assert_eq!(got.up_to, r.up_to, "{} {}: up to {} kW", s.utility, n.network, r.up_to);
                    }
                }
            }
        }
    }
}
