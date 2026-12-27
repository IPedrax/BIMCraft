//! Dimensions that read a stair: its risers and treads, its clear width, its headroom.

use serde_json::{Value, json};

use crate::engine::Session;
use crate::model::Element;

fn run(s: &mut Session, id: &str, p: Value) -> Value {
    s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"))
}

/// A session in feet and inches with a stair 12 ft up on closed 2 in stringers, turning back at a landing half way, and it.
fn turning() -> (Session, u64) {
    let mut s = Session::new();
    run(&mut s, "units", json!({"length": "ft-in"}));
    run(
        &mut s,
        "type",
        json!({"category": "stair", "name": "Pan", "construction": "stringers", "stringer_width": 50.8,
        "stringer_depth": 304.8, "tread_thickness": 50.8}),
    );
    let id = run(
        &mut s,
        "stair",
        json!({"start": [0, 0], "angle": 0, "width": 1219.2, "height": 3657.6, "riser": 174.6, "tread": 279.4,
        "type": "Pan", "landings": [{"at": 11, "turn": 180}]}),
    )["id"]
        .as_u64()
        .unwrap();
    (s, id)
}

fn reads(s: &Session, id: u64) -> Vec<String> {
    let Some(Element::Dimension(d)) = s.model.elements.get(id) else { panic!("{id} is no dimension") };
    s.model.dimension_labels(d)
}

/// What the command says it placed: each dimension's id and what it reads.
fn placed(r: &Value) -> Vec<(u64, Vec<String>)> {
    r["placed"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| (d["id"].as_u64().unwrap(), d["reads"].as_array().unwrap().iter().map(|x| x.as_str().unwrap().to_string()).collect()))
        .collect()
}

#[test]
fn a_plan_s_dimensions_count_the_treads_and_read_the_width_between_the_stringers() {
    let (mut s, id) = turning();
    let level = s.model.levels()[0].0;
    let r = run(&mut s, "stair_dimensions", json!({"id": id, "view": level}));
    let made = placed(&r);
    assert_eq!(made.len(), 3, "a dimension for each flight and one width: {r}");
    assert_eq!(made[0].1, ["10 treads at 11\" = 9'-2\""], "{r}");
    assert_eq!(made[1].1, ["3'-8\""], "between the stringers: {r}");
    assert!(made[2].1[0].contains("treads at 11\""), "{r}");
    // Asked again, nothing is placed twice.
    assert_eq!(placed(&run(&mut s, "stair_dimensions", json!({"id": id, "view": level}))), []);
    // The stair changed, the dimensions read it as it is.
    run(&mut s, "modify", json!({"id": id, "tread": 304.8}));
    assert_eq!(reads(&s, made[0].0), ["10 treads at 1'-0\" = 10'-0\""]);
    // The flights have steps to count, the width none.
    let counts = |s: &Session, id: u64| match s.model.elements.get(id) {
        Some(Element::Dimension(d)) => crate::stairs::measure::countable(&s.model, d),
        _ => panic!("a dimension"),
    };
    assert!(counts(&s, made[0].0) && !counts(&s, made[1].0) && counts(&s, made[2].0));
    // The steps are the dimension's own to show.
    run(&mut s, "dimension", json!({"id": made[0].0, "steps": false}));
    assert_eq!(reads(&s, made[0].0), ["10'-0\""]);
}

#[test]
fn a_section_s_dimensions_count_the_risers_and_find_the_least_headroom() {
    let (mut s, id) = turning();
    let view = run(&mut s, "section", json!({"start": [-3000, -3000], "end": [6000, -3000], "depth": 9000}))["id"].as_u64().unwrap();
    let r = run(&mut s, "stair_dimensions", json!({"id": id, "view": view}));
    let made = placed(&r);
    let n = s
        .model
        .flight(match s.model.elements.get(id) {
            Some(Element::Stair(st)) => st,
            _ => panic!(),
        })
        .0;
    assert_eq!(n, 21, "12 ft in risers of 6 7/8 in at most");
    assert_eq!(made[0].1.len(), 2, "a flight each, the landing between them once: {r}");
    assert!(made[0].1[0].starts_with("11 risers at 6 "), "{r}");
    assert!(made[0].1[1].starts_with("10 risers at 6 "), "{r}");
    assert_eq!(made[1].1, ["12'-0\""], "the whole rise: {r}");
    // At a quarter inch to the foot they are too long for a flight on one line: on two, each stays beside its own.
    run(&mut s, "scale", json!({"view": view, "scale": 48}));
    let Some(Element::Dimension(d)) = s.model.elements.get(made[0].0) else { panic!() };
    let (places, values) = (crate::render::dimension_text_places(&s.model, d), s.model.dimension_values(d));
    assert!(places.iter().zip(&values).all(|(p, v)| !p.leader && p.size[0] < *v), "{places:?} {values:?}");
    assert_eq!(made[2].1, ["10 treads at 11\" = 9'-2\""], "{r}");
    // A floor over the foot of the stair: the headroom is measured under it, and follows it.
    run(&mut s, "floor", json!({"boundary": [[-500, -700], [2000, -700], [2000, 600], [-500, 600]], "offset": 3657.6}));
    let r = run(&mut s, "stair_dimensions", json!({"id": id, "view": view}));
    let head = placed(&r);
    assert_eq!(head.len(), 1, "only the headroom is new: {r}");
    let Some(Element::Stair(st)) = s.model.elements.get(id) else { panic!() };
    let (_, step, over) = crate::stairs::measure::least_headroom(&s.model, st).unwrap();
    let Some(Element::Dimension(d)) = s.model.elements.get(head[0].0) else { panic!() };
    let value = s.model.dimension_values(d)[0];
    assert!((value - (over - step)).abs() < 1e-6 && value > 1000.0 && value < 3000.0, "{value}");
    run(&mut s, "render", json!({"view": view, "path": std::env::temp_dir().join("stair-dimensions-test.png")}));
}

#[test]
fn a_file_keeps_a_stair_s_lines_and_a_stair_that_lost_a_flight_says_so() {
    let (mut s, id) = turning();
    let level = s.model.levels()[0].0;
    let made = placed(&run(&mut s, "stair_dimensions", json!({"id": id, "view": level})));
    let text = serde_json::to_string(&*s.model).unwrap();
    assert!(text.contains(r#""face":{"stair":{"foot":0}}"#), "kept by name");
    let (back, left_out) = crate::model::Model::read(&text).unwrap();
    assert!(left_out.is_empty(), "{left_out:?}");
    let Some(Element::Dimension(d)) = back.elements.get(made[0].0) else { panic!() };
    assert_eq!(back.dimension_labels(d), ["10 treads at 11\" = 9'-2\""]);
    let e = s
        .execute(
            "dimension",
            &json!({"level": level, "at": [0, 0],
        "refs": [{"id": id, "face": {"stair": {"foot": 7}}}, {"id": id, "face": {"stair": {"head": 7}}}]}),
        )
        .unwrap_err();
    assert!(e.to_string().contains("no flight 7"), "{e}");
}

#[test]
fn a_plan_dimensions_the_stair_s_own_storey_whatever_levels_stand_between() {
    let (mut s, id) = turning();
    let level = s.model.levels()[0].0;
    // A level drawn at the landing's height is no storey of the stair; nor does a foot under its level leave a flight out.
    run(&mut s, "level", json!({"name": "Mid", "elevation": 1850}));
    run(&mut s, "modify", json!({"id": id, "base_offset": 300}));
    let made = placed(&run(&mut s, "stair_dimensions", json!({"id": id, "view": level})));
    assert_eq!(made.iter().filter(|(_, r)| r[0].contains("treads at")).count(), 2, "both flights: {made:?}");
    let mid = s.model.levels().iter().find(|(_, l)| l.name == "Mid").unwrap().0;
    assert!(s.execute("stair_dimensions", &json!({"id": id, "view": mid})).is_err());
    // A flight taken out from under its dimensions is refused by the name of the view that has them.
    let e = s.execute("modify", &json!({"id": id, "landings": []})).unwrap_err().to_string();
    assert!(e.contains(s.model.view_name(level).unwrap()), "{e}");
}

#[test]
fn a_section_of_three_storeys_keeps_each_count_beside_its_flight_at_1_to_100() {
    let mut s = Session::new();
    for (name, z) in [("Two", 3000), ("Three", 7500), ("Four", 10500)] {
        if !s.model.levels().iter().any(|(_, l)| (l.elevation - f64::from(z)).abs() < 1.0) {
            run(&mut s, "level", json!({"name": name, "elevation": z}));
        }
    }
    let (level, top) = (s.model.levels()[0].0, s.model.levels().iter().find(|(_, l)| l.elevation > 10000.0).unwrap().0);
    let id = run(
        &mut s,
        "stair",
        json!({"start": [0, 0], "angle": 0, "width": 1200, "riser": 180, "tread": 280, "level": level, "top_level": top,
        "multistorey": true, "landings": [{"at": 9, "turn": 180}]}),
    )["id"]
        .as_u64()
        .unwrap();
    let view = run(&mut s, "section", json!({"start": [-3000, -3000], "end": [6000, -3000], "depth": 9000}))["id"].as_u64().unwrap();
    run(&mut s, "scale", json!({"view": view, "scale": 100}));
    let made = placed(&run(&mut s, "stair_dimensions", json!({"id": id, "view": view})));
    assert_eq!(made[0].1[0], "9 risers at 176.5 = 1588", "a size that multiplies out: {made:?}");
    assert!(made[0].1.len() >= 6, "{made:?}");
    let Some(Element::Dimension(d)) = s.model.elements.get(made[0].0) else { panic!() };
    let places = crate::render::dimension_text_places(&s.model, d);
    assert!(places.iter().all(|p| !p.leader), "no count leaves its flight: {places:?}");
    // Nor in feet and inches, longer to write, at an eighth of an inch to the foot.
    run(&mut s, "units", json!({"length": "ft-in"}));
    run(&mut s, "scale", json!({"view": view, "scale": 96}));
    // A sixteenth can't say the size whole, so it is marked as rounded.
    assert_eq!(reads(&s, made[0].0)[2], "13 risers at 7 1/16\"± = 7'-8 1/8\"");
    let Some(Element::Dimension(d)) = s.model.elements.get(made[0].0) else { panic!() };
    let places = crate::render::dimension_text_places(&s.model, d);
    assert!(places.iter().all(|p| !p.leader), "no count leaves its flight: {places:?}");
}

#[test]
fn a_section_dimensions_only_the_flights_it_shows() {
    let (mut s, id) = turning();
    // Between the flights, looking away from the lower one: it shows the upper alone; its far clip short, neither.
    let level = s.model.levels()[0].0;
    let Some(Element::Stair(st)) = s.model.elements.get(id) else { panic!() };
    let runs = crate::stairs::stair(&s.model, st).runs;
    let (low, high) = (runs[0], runs[1]);
    let y = (low.start.1 + high.start.1) / 2.0;
    let line = if high.start.1 > low.start.1 { ([-3000.0, y], [6000.0, y]) } else { ([6000.0, y], [-3000.0, y]) };
    let view = run(&mut s, "section", json!({"start": line.0, "end": line.1, "depth": 5000}))["id"].as_u64().unwrap();
    let made = placed(&run(&mut s, "stair_dimensions", json!({"id": id, "view": view})));
    let all: Vec<&String> = made.iter().flat_map(|(_, r)| r).collect();
    assert_eq!(all.iter().filter(|r| r.contains("risers")).count(), 1, "{all:?}");
    assert!(all.iter().any(|r| r.starts_with("10 risers")) && all.iter().filter(|r| r.contains("treads")).count() == 1, "{all:?}");
    let away = run(&mut s, "section", json!({"start": [-3000, 9000], "end": [6000, 9000], "depth": 2000}))["id"].as_u64().unwrap();
    let e = s.execute("stair_dimensions", &json!({"id": id, "view": away})).unwrap_err().to_string();
    assert!(e.contains("shows none of its flights"), "{e}");
    // Its count is no length to type: its size is the stair's.
    let made = placed(&run(&mut s, "stair_dimensions", json!({"id": id, "view": level})));
    let Some(Element::Dimension(d)) = s.model.elements.get(made[0].0) else { panic!() };
    assert!(!s.model.dimension_takes_value(d, 0));
}
