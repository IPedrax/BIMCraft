//! What a door or a window can flip, and the `flip` command turning them.

use serde_json::{Value, json};

use crate::engine::Session;
use crate::family::Mark;
use crate::flips::FlipWay;
use crate::geom::P2;
use crate::model::{Element, Flips, OpeningType, Operation};

mod locality;

fn run(s: &mut Session, id: &str, p: Value) -> Value {
    s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"))
}

fn fails(s: &mut Session, id: &str, p: Value) -> String {
    let before = s.model.clone();
    let e = s.execute(id, &p).expect_err(&format!("{id} {p} should fail"));
    assert_eq!(*s.model, *before, "a refused {id} changes nothing");
    e
}

/// A wall from [0, 0] to [8000, 0], its exterior side north.
fn wall(s: &mut Session) -> u64 {
    run(s, "wall", json!({"points": [[0, 0], [8000, 0]]}))["ids"][0].as_u64().unwrap()
}

fn flips_of(s: &Session, id: u64) -> (bool, bool) {
    match &s.model.elements[&id] {
        Element::Door(o) | Element::Window(o) => (o.flip_hand, o.flip_facing),
        _ => panic!("no opening {id}"),
    }
}

fn ends(s: &Session, id: u64) -> (P2, P2) {
    let Some(Element::Wall(w)) = s.model.elements.get(id) else { panic!("no wall {id}") };
    (w.start, w.end)
}

#[test]
fn opening_flips_says_what_a_family_s_flip_arrows_do() {
    let mut s = Session::new();
    let w = wall(&mut s);
    let door = run(&mut s, "door", json!({"wall": w, "offset": 1000}))["id"].as_u64().unwrap();
    let sliding = run(&mut s, "door", json!({"wall": w, "offset": 3000, "family": "Sliding Door"}))["id"].as_u64().unwrap();
    let double = run(&mut s, "door", json!({"wall": w, "offset": 7000, "family": "Double Door"}))["id"].as_u64().unwrap();
    let window = run(&mut s, "window", json!({"wall": w, "offset": 5000}))["id"].as_u64().unwrap();
    let other = run(&mut s, "wall", json!({"points": [[0, 9000], [8000, 9000]]}))["ids"][0].as_u64().unwrap();
    let slider = run(&mut s, "window", json!({"wall": other, "offset": 5000, "family": "Sliding Window"}))["id"].as_u64().unwrap();
    let flips = |s: &Session, id: u64| s.model.opening_flips(&s.model.elements[&id]);
    assert_eq!(flips(&s, door), Some(Flips { hand: true, facing: true }));
    assert_eq!(flips(&s, sliding), Some(Flips { hand: true, facing: true }));
    assert_eq!(flips(&s, double), Some(Flips { hand: false, facing: true }));
    assert_eq!(flips(&s, window), Some(Flips { hand: false, facing: true }));
    assert_eq!(flips(&s, slider), Some(Flips { hand: true, facing: true }));
    assert_eq!(s.model.opening_flips(&s.model.elements[&w]), None);
    let column = run(&mut s, "column", json!({"at": [4000, 2000]}))["id"].as_u64().unwrap();
    assert_eq!(s.model.opening_flips(&s.model.elements[&column]), None);
}

#[test]
fn a_door_of_a_project_type_turns_both_ways_and_a_roller_its_face() {
    let mut s = Session::new();
    let w = wall(&mut s);
    let m = s.model_mut();
    m.types.door.insert("Plain 900".into(), OpeningType { width: 900.0, height: 2100.0, sill: 0.0, operation: None });
    m.types.door.insert("Folding 900".into(), OpeningType { width: 900.0, height: 2100.0, sill: 0.0, operation: Some(Operation::Folding) });
    let plain = run(&mut s, "door", json!({"wall": w, "offset": 2000, "type": "Plain 900"}))["id"].as_u64().unwrap();
    let folding = run(&mut s, "door", json!({"wall": w, "offset": 5000, "type": "Folding 900"}))["id"].as_u64().unwrap();
    let flips = |s: &Session, id: u64| s.model.opening_flips(&s.model.elements[&id]);
    assert_eq!(flips(&s, plain), Some(Flips { hand: true, facing: true }));
    assert_eq!(flips(&s, folding), Some(Flips { hand: true, facing: true }));
    let Element::Door(o) = &s.model.elements[&plain] else { panic!("door") };
    assert_eq!((o.flip_hand, o.flip_facing), (false, false));
}

#[test]
fn flip_cycles_a_swing_door_through_four_states_one_undo_each() {
    let mut s = Session::new();
    let w = wall(&mut s);
    let door = run(&mut s, "door", json!({"wall": w, "offset": 2000}))["id"].as_u64().unwrap();
    for want in [(true, false), (false, true), (true, true), (false, false)] {
        let steps = s.history().len();
        let r = run(&mut s, "flip", json!({"ids": [door], "cycle": "auto"}));
        assert_eq!(flips_of(&s, door), want);
        assert_eq!(r["states"][door.to_string()], json!({"hand": want.0, "facing": want.1}));
        assert_eq!(s.history().len(), steps + 1, "one press is one Undo step");
        run(&mut s, "undo", json!({}));
        assert_ne!(flips_of(&s, door), want, "one undo takes back just this press");
        run(&mut s, "redo", json!({}));
        assert_eq!(flips_of(&s, door), want);
    }
    // The hand alone, as Revit turns a door while placing it.
    run(&mut s, "flip", json!({"ids": [door], "cycle": "hand"}));
    assert_eq!(flips_of(&s, door), (true, false));
    run(&mut s, "flip", json!({"ids": [door], "cycle": "hand"}));
    assert_eq!(flips_of(&s, door), (false, true));
}

#[test]
fn flip_turns_a_window_and_refuses_a_way_its_family_has_no_arrow_for() {
    let mut s = Session::new();
    let w = wall(&mut s);
    let window = run(&mut s, "window", json!({"wall": w, "offset": 2000}))["id"].as_u64().unwrap();
    run(&mut s, "flip", json!({"ids": [window], "facing": true}));
    assert_eq!(flips_of(&s, window), (false, true));
    run(&mut s, "flip", json!({"ids": [window], "cycle": "auto"}));
    assert_eq!(flips_of(&s, window), (false, false));
    let e = fails(&mut s, "flip", json!({"ids": [window], "hand": true}));
    assert!(e.contains("can't flip `hand`") && e.contains("`facing`"), "{e}");
    let e = fails(&mut s, "flip", json!({"ids": [window]}));
    assert!(e.contains("give `hand`, `facing` or `cycle`"), "{e}");
    // A sliding door turns both ways, as a swinging one does.
    let sliding = run(&mut s, "door", json!({"wall": w, "offset": 5000, "family": "Sliding Door"}))["id"].as_u64().unwrap();
    run(&mut s, "flip", json!({"ids": [sliding], "cycle": "auto"}));
    assert_eq!(flips_of(&s, sliding), (true, false));
    run(&mut s, "flip", json!({"ids": [sliding], "cycle": "hand"}));
    assert_eq!(flips_of(&s, sliding), (false, true));
    let column = run(&mut s, "column", json!({"at": [4000, 2000]}))["id"].as_u64().unwrap();
    let e = fails(&mut s, "flip", json!({"ids": [column]}));
    assert!(e.contains("isn't a wall, a stair, a ramp, a curb, a door, a window or a component"), "{e}");
}

#[test]
fn flip_turns_a_stair_and_a_door_in_one_call_and_reports_only_the_opening_s_state() {
    let mut s = Session::new();
    let w = wall(&mut s);
    let door = run(&mut s, "door", json!({"wall": w, "offset": 2000}))["id"].as_u64().unwrap();
    let stair = run(&mut s, "stair", json!({"start": [2000, 3000], "angle": 90, "width": 1000, "line": "left"}))["id"].as_u64().unwrap();
    let before = s.model.elements[&stair].clone();
    let steps = s.history().len();
    let r = run(&mut s, "flip", json!({"ids": [stair, door], "cycle": "auto"}));
    assert_ne!(s.model.elements[&stair], before, "the stair climbs the other way");
    assert_ne!(flips_of(&s, door), (false, false), "and the door turns as `auto` says");
    assert!(r["states"].get(door.to_string()).is_some() && r["states"].get(stair.to_string()).is_none(), "{r}");
    assert_eq!(s.history().len(), steps + 1, "one call is one Undo step");
}

#[test]
fn flip_turns_a_wall_and_a_door_in_one_step_and_carries_the_doors_it_hosts() {
    let mut s = Session::new();
    let w = wall(&mut s);
    let door = run(&mut s, "door", json!({"wall": w, "offset": 2000, "flip_hand": true}))["id"].as_u64().unwrap();
    let carried = run(&mut s, "door", json!({"wall": w, "offset": 6000}))["id"].as_u64().unwrap();
    let steps = s.history().len();
    run(&mut s, "flip", json!({"ids": [w, door], "cycle": "auto"}));
    assert_eq!(ends(&s, w), (P2(8000.0, 0.0), P2(0.0, 0.0)));
    // The listed door turns once, and the wall moves it without turning it; the other follows the wall round.
    assert_eq!(flips_of(&s, door), (false, true));
    assert_eq!(flips_of(&s, carried), (true, true));
    let offset = |s: &Session, id: u64| match &s.model.elements[&id] {
        Element::Door(o) | Element::Window(o) => o.offset,
        _ => panic!("no opening {id}"),
    };
    assert_eq!([offset(&s, door), offset(&s, carried)], [6000.0, 2000.0]);
    assert_eq!(s.history().len(), steps + 1, "walls and openings turn in one Undo step");
    run(&mut s, "undo", json!({}));
    assert_eq!(ends(&s, w), (P2(0.0, 0.0), P2(8000.0, 0.0)));
    assert_eq!(flips_of(&s, door), (true, false));
    assert_eq!(flips_of(&s, carried), (false, false));
}

#[test]
fn flip_refuses_a_pinned_opening_and_ignores_opening_flags_on_walls() {
    let mut s = Session::new();
    let w = wall(&mut s);
    let door = run(&mut s, "door", json!({"wall": w, "offset": 2000}))["id"].as_u64().unwrap();
    run(&mut s, "pin", json!({"ids": [door]}));
    let e = fails(&mut s, "flip", json!({"ids": [door], "cycle": "auto"}));
    assert!(e.contains("pinned"), "{e}");
    run(&mut s, "unpin", json!({"ids": [door]}));
    // Walls ignore the openings' flags: one call turns the wall and leaves the doors to their own rules.
    run(&mut s, "flip", json!({"ids": [w], "hand": true, "facing": true}));
    assert_eq!(ends(&s, w), (P2(8000.0, 0.0), P2(0.0, 0.0)));
    assert_eq!(flips_of(&s, door), (true, true), "the wall carries its door round");
    let e = fails(&mut s, "flip", json!({"ids": [door], "cycle": "hand", "hand": true}));
    assert!(e.contains("neither `hand` nor `facing`"), "{e}");
}

fn plan_view() -> crate::render::View {
    crate::render::View { angle: 0.0, scale: 0.1, cx: 3000.0, cy: 1000.0, width: 1000, height: 800 }
}

/// A family of `category` with one box off its middle, a mark beside it, and `symbols`.
fn family(s: &mut Session, name: &str, category: &str, symbols: Value) {
    let mut all = vec![json!({"line": [[100, 200], [300, 200]]})];
    all.extend(symbols.as_array().unwrap().iter().cloned());
    run(
        s,
        "family",
        json!({"name": name, "category": category, "parameters": [{"name": "Width", "value": 1000}, {"name": "Height", "value": 1200}], "types": {"A": {}},
               "forms": [{"profile": [[100, 0], [400, 0], [400, 50], [100, 50]], "from": 0, "to": 700}], "symbols": all}),
    );
}

fn arrow(way: &str, at: [f64; 2]) -> Value {
    json!({"flip": {"way": way, "at": at}})
}

fn arrows(s: &Session, id: u64) -> Vec<(FlipWay, [i64; 2])> {
    s.model.flip_arrows(id).iter().map(|a| (a.way, [a.at.0.round() as i64, a.at.1.round() as i64])).collect()
}

/// The first line component `id`'s plan draws, in whole mm.
fn mark(s: &Session, id: u64) -> Vec<[i64; 2]> {
    let Element::Component(c) = &s.model.elements[&id] else { panic!("no component {id}") };
    let marks = s.model.component_marks(c);
    let Some((Mark::Line { pts, .. }, _, _)) = marks.first() else { panic!("no line") };
    pts.iter().map(|p| [p.0.round() as i64, p.1.round() as i64]).collect()
}

#[test]
fn an_older_window_family_with_no_arrow_turns_both_ways_and_one_that_says_none_does_not() {
    let mut s = Session::new();
    let w = wall(&mut s);
    family(&mut s, "Casement", "window", json!([]));
    let id = run(&mut s, "window", json!({"wall": w, "offset": 2000, "family": "Casement"}))["id"].as_u64().unwrap();
    // Its face first, as Space always turned a window; then left to right too.
    for want in [(false, true), (true, false), (true, true), (false, false)] {
        run(&mut s, "flip", json!({"ids": [id], "cycle": "auto"}));
        assert_eq!(flips_of(&s, id), want);
    }
    // Each arrow is on the line it turns the window about, so it stays where it was clicked.
    let half = s.model.thickness(s.model.wall(s.model.guid(w)).unwrap()) / 2.0;
    let inside = -(half + 150.0).round() as i64;
    assert_eq!(arrows(&s, id), [(FlipWay::Hand, [2000, inside]), (FlipWay::Facing, [2250, 0])]);
    run(&mut s, "flip", json!({"ids": [id], "hand": true}));
    assert_eq!(arrows(&s, id), [(FlipWay::Hand, [2000, inside]), (FlipWay::Facing, [1750, 0])]);
    run(&mut s, "flip", json!({"ids": [id], "hand": false, "facing": true}));
    assert_eq!(arrows(&s, id), [(FlipWay::Hand, [2000, -inside]), (FlipWay::Facing, [2250, 0])]);
    run(&mut s, "flip", json!({"ids": [id], "hand": true, "facing": false}));
    // Its author says it has none: the project stands, and the flip it has can only be taken off.
    run(&mut s, "family", json!({"name": "Casement", "options": {"flip_arrows": false}}));
    assert!(arrows(&s, id).is_empty());
    assert_eq!(flips_of(&s, id), (true, false));
    run(&mut s, "flip", json!({"ids": [id], "cycle": "auto"}));
    assert_eq!(flips_of(&s, id), (false, false));
    let e = fails(&mut s, "flip", json!({"ids": [id], "hand": true}));
    assert!(e.contains("can't flip `hand`") && e.contains("nothing"), "{e}");
    let steps = s.history().len();
    let e = fails(&mut s, "flip", json!({"ids": [id], "cycle": "auto"}));
    assert!(e.contains("turns nothing over"), "{e}");
    assert_eq!(s.history().len(), steps, "no empty Undo step");
}

#[test]
fn a_component_turns_over_about_its_insertion_point_as_its_arrows_say() {
    let mut s = Session::new();
    family(&mut s, "Base Cabinet", "casework", json!([arrow("hand", [0.0, -300.0]), arrow("facing", [600.0, 0.0])]));
    let id = run(&mut s, "component", json!({"family": "Base Cabinet", "at": [1000, 1000]}))["id"].as_u64().unwrap();
    assert_eq!(mark(&s, id), [[1100, 1200], [1300, 1200]]);
    assert_eq!(arrows(&s, id), [(FlipWay::Hand, [1000, 700]), (FlipWay::Facing, [1600, 1000])]);
    let steps = s.history().len();
    let r = run(&mut s, "flip", json!({"ids": [id], "hand": true}));
    assert_eq!(r["states"][id.to_string()], json!({"mirrored": true, "angle": 180.0}));
    assert_eq!(s.history().len(), steps + 1);
    assert_eq!(mark(&s, id), [[900, 1200], [700, 1200]], "left to right");
    assert_eq!(arrows(&s, id)[0], (FlipWay::Hand, [1000, 700]), "the arrow stays under the pointer");
    run(&mut s, "flip", json!({"ids": [id], "cycle": "hand"}));
    assert_eq!(mark(&s, id), [[1100, 1200], [1300, 1200]], "and back");
    run(&mut s, "flip", json!({"ids": [id], "cycle": "facing"}));
    assert_eq!(mark(&s, id), [[1100, 800], [1300, 800]], "front to back");
    run(&mut s, "flip", json!({"ids": [id], "facing": true, "hand": true}));
    assert_eq!(mark(&s, id), [[900, 1200], [700, 1200]]);
    // Turned on the plan, it turns over about its own axes, and its arrows point along them.
    run(&mut s, "flip", json!({"ids": [id], "cycle": "hand"}));
    run(&mut s, "rotate", json!({"ids": [id], "about": [1000, 1000], "angle": 90}));
    assert_eq!(mark(&s, id), [[800, 1100], [800, 1300]]);
    run(&mut s, "flip", json!({"ids": [id], "cycle": "auto"}));
    assert_eq!(mark(&s, id), [[800, 900], [800, 700]]);
    assert!(s.model.flip_arrows(id)[0].along.1.abs() > 0.999);
    // Without an arrow nothing turns.
    family(&mut s, "Chair", "furniture", json!([]));
    let chair = run(&mut s, "component", json!({"family": "Chair", "at": [4000, 1000]}))["id"].as_u64().unwrap();
    assert!(arrows(&s, chair).is_empty());
    let e = fails(&mut s, "flip", json!({"ids": [chair], "cycle": "auto"}));
    assert!(e.contains("no flip arrow"), "{e}");
    let e = fails(&mut s, "flip", json!({"ids": [chair], "facing": true}));
    assert!(e.contains("can flip nothing"), "{e}");
}

#[test]
fn a_component_on_a_wall_s_face_turns_left_to_right_alone() {
    let mut s = Session::new();
    let w = wall(&mut s);
    let symbols = json!([arrow("hand", [0.0, -300.0]), arrow("facing", [600.0, 0.0])]);
    family(&mut s, "Shelf", "casework", symbols);
    run(&mut s, "family", json!({"name": "Shelf", "options": {"work_plane_based": true}}));
    let host = json!({"face": {"element": w, "face": "exterior"}});
    let id = run(&mut s, "component", json!({"family": "Shelf", "at": [2000, 100, 1000], "host": host}))["id"].as_u64().unwrap();
    assert_eq!(arrows(&s, id).iter().map(|(way, _)| *way).collect::<Vec<_>>(), [FlipWay::Hand]);
    // Front to back would put it through the wall.
    let e = fails(&mut s, "flip", json!({"ids": [id], "facing": true}));
    assert!(e.contains("can flip `hand`"), "{e}");
    let side = |s: &Session| mark(s, id)[0][1] > 0;
    let before = side(&s);
    run(&mut s, "flip", json!({"ids": [id], "cycle": "auto"}));
    assert_eq!(side(&s), before, "on its side of the wall still");
}

#[test]
fn a_flip_arrow_that_makes_no_sense_is_refused() {
    let mut s = Session::new();
    let give = |category: &str, symbols: Value| {
        json!({"name": "F", "category": category, "types": {"A": {}}, "parameters": [{"name": "Width", "value": 900}, {"name": "Height", "value": 900}],
               "forms": [{"profile": [[0, 0], [400, 0], [400, 50]], "from": 0, "to": 700}], "symbols": symbols})
    };
    let mut styled = arrow("hand", [0.0, 0.0]);
    styled["color"] = json!([255, 0, 0]);
    let mut both = arrow("hand", [0.0, 0.0]);
    both["dot"] = json!({"centre": [0, 0], "radius": 5});
    for (symbols, said) in [
        (json!([arrow("hand", [0.0, 0.0]), arrow("hand", [0.0, 9.0])]), "one a way"),
        (json!([styled]), "`color`"),
        (json!([both]), "one of them"),
        (json!([{"flip": {"way": "hand", "at": ["Nothing", 0]}}]), "Nothing"),
    ] {
        let e = fails(&mut s, "family", give("casework", symbols));
        assert!(e.contains(said), "{e}");
    }
    let mut paper = give("annotation", json!([arrow("hand", [0.0, 0.0])]));
    paper["forms"] = json!([]);
    let e = fails(&mut s, "family", paper);
    assert!(e.contains("2D family"), "{e}");
    let mut none = give("window", json!([arrow("hand", [0.0, 0.0])]));
    none["options"] = json!({"flip_arrows": false});
    let e = fails(&mut s, "family", none);
    assert!(e.contains("`flip_arrows` is false"), "{e}");
}

#[test]
fn flip_arrows_are_in_no_drawing_and_a_file_keeps_them() {
    let mut s = Session::new();
    let w = wall(&mut s);
    family(&mut s, "Casement", "window", json!([]));
    run(&mut s, "window", json!({"wall": w, "offset": 2000, "family": "Casement"}));
    family(&mut s, "Cabinet", "casework", json!([]));
    run(&mut s, "component", json!({"family": "Cabinet", "at": [1000, 3000]}));
    let drawn = |s: &Session| {
        let level = *s.model.levels().first().expect("a level");
        crate::render::svg(&crate::render::draw(&s.model, level.0, plan_view()))
    };
    let dir = std::env::temp_dir().join(format!("bimcraft-flip-arrows-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let files = |s: &mut Session| {
        ["dxf", "pdf", "png"].map(|format| {
            let path = dir.join(format!("plan.{format}"));
            run(s, "export", json!({"format": format, "view": "Level 1", "path": path}));
            std::fs::read(&path).unwrap()
        })
    };
    let (before, exported) = (drawn(&s), files(&mut s));
    let own = json!([arrow("hand", [0.0, 0.0]), arrow("facing", [250.0, 0.0])]);
    family(&mut s, "Casement", "window", own.clone());
    family(&mut s, "Cabinet", "casework", own);
    assert_eq!(drawn(&s), before);
    assert!(files(&mut s) == exported, "a DXF, a PDF and a picture of the plan are as they were");
    std::fs::remove_dir_all(&dir).unwrap();
    let text = serde_json::to_string(&*s.model).unwrap();
    let back: crate::model::Model = serde_json::from_str(&text).unwrap();
    assert_eq!(back.families["Cabinet"].flips(), Flips { hand: true, facing: true });
    assert_eq!(back.families["Cabinet"].symbols, s.model.families["Cabinet"].symbols);
    // The Family Editor's own drawing shows them, to pick and drag.
    let mut f = s.model.families["Cabinet"].clone();
    let values = f.values("A", &Default::default()).unwrap();
    assert_eq!(f.symbol_mark(1, &values, None).unwrap(), None);
    f.samples = true;
    assert!(matches!(f.symbol_mark(1, &values, None).unwrap(), Some(Mark::Line { .. })));
}
