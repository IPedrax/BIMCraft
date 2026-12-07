//! Scope boxes driven through commands, as the CLI, scripts and MCP drive them: grids, levels and views following one.

use serde_json::{Value, json};

use crate::engine::Session;
use crate::geom::P2;
use crate::ids::Id;
use crate::model::Element;

fn run(s: &mut Session, id: &str, p: Value) -> Value {
    s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"))
}

fn id(v: &Value) -> Id {
    v["id"].as_u64().unwrap()
}

fn grid(s: &Session, g: Id) -> (P2, P2) {
    match s.model.elements.get(g) {
        Some(Element::Grid(g)) => (g.start, g.end),
        e => panic!("{e:?}"),
    }
}

fn extent(s: &Session, l: Id) -> Option<[P2; 2]> {
    match s.model.elements.get(l) {
        Some(Element::Level(l)) => l.extent,
        e => panic!("{e:?}"),
    }
}

fn level_1(s: &Session) -> Id {
    s.model.levels()[0].0
}

/// A session with a scope box 10 m by 8 m from the origin, a grid across it north to south and one west to east.
fn boxed() -> (Session, Id, Id, Id) {
    let mut s = Session::new();
    let b = id(&run(&mut s, "scope_box", json!({"min": [0, 0], "max": [10000, 8000], "name": "Wing A"})));
    let g1 = id(&run(&mut s, "grid", json!({"start": [2000, -3000], "end": [2000, 12000]})));
    let ga = id(&run(&mut s, "grid", json!({"start": [-5000, 3000], "end": [20000, 3000]})));
    (s, b, g1, ga)
}

#[test]
fn a_scope_box_is_made_from_corners_an_outline_or_a_sketch_and_named() {
    let mut s = Session::new();
    let a = run(&mut s, "scope_box", json!({"min": [0, 0], "max": [4000, 2000]}));
    assert_eq!(a["name"], "Scope Box 1");
    assert_eq!(a["bounds"], json!([[0.0, 0.0], [4000.0, 2000.0]]));
    // Clockwise, it is wound counter-clockwise; an L is any ring.
    let l = run(
        &mut s,
        "scope_box",
        json!({"outline": [[0, 0], [0, 8000], [5000, 8000], [5000, 4000], [10000, 4000], [10000, 0]], "name": "L"}),
    );
    let Some(Element::ScopeBox(lb)) = s.model.elements.get(id(&l)) else { panic!() };
    assert!(crate::geom::area(&lb.outline) > 0.0, "{:?}", lb.outline);
    assert_eq!(lb.outline.len(), 6);
    // Heights by default: a metre under the lowest level, four over the highest.
    // (A new project's levels are at 0 and 3000.)
    assert_eq!((lb.bottom, lb.top), (-1000.0, 7000.0));
    let sketched = run(
        &mut s,
        "scope_box",
        json!({"sketch": [
            {"start": [0, 0], "end": [3000, 0]}, {"start": [3000, 0], "end": [3000, 3000]},
            {"start": [3000, 3000], "end": [0, 3000]}, {"start": [0, 3000], "end": [0, 0]}
        ], "bottom": 0, "top": 3000}),
    );
    assert_eq!(sketched["name"], "Scope Box 2");
    // Turned 30°, its corners turn about its middle.
    let turned = run(&mut s, "scope_box", json!({"min": [0, 0], "max": [4000, 2000], "rotation": 30, "name": "T"}));
    let Some(Element::ScopeBox(t)) = s.model.elements.get(id(&turned)) else { panic!() };
    assert!((t.outline[0].dist(t.outline[1]) - 4000.0).abs() < 0.01 && (t.outline[1].1 - t.outline[0].1 - 2000.0).abs() < 0.01);
    // Its name is its own; a bow tie, a top under its bottom and an outline given twice are refused, saying what to do.
    let err = s.execute("scope_box", &json!({"min": [0, 0], "max": [1000, 1000], "name": "L"})).unwrap_err();
    assert!(err.contains("already named"), "{err}");
    let err =
        s.execute("scope_box", &json!({"outline": [[0, 0], [4000, 0], [4000, 1000], [0, 3000], [0, 4000], [3000, 4000]]})).unwrap_err();
    assert!(err.contains("isn't simple"), "{err}");
    let err = s.execute("scope_box", &json!({"min": [0, 0], "max": [1000, 1000], "bottom": 10, "top": 0})).unwrap_err();
    assert!(err.contains("above its bottom"), "{err}");
    let err = s.execute("scope_box", &json!({"min": [0, 0], "max": [1000, 1000], "outline": [[0, 0], [1, 0], [1, 1]]})).unwrap_err();
    assert!(err.contains("one way"), "{err}");
}

#[test]
fn a_grid_on_a_box_runs_across_it_and_its_offsets_reach_past_or_stop_short() {
    let (mut s, b, g1, ga) = boxed();
    run(&mut s, "modify", json!({"ids": [g1, ga], "scope_box": b}));
    assert_eq!(grid(&s, g1), (P2(2000.0, 0.0), P2(2000.0, 8000.0)), "both ends at the boundary, by default");
    assert_eq!(grid(&s, ga), (P2(0.0, 3000.0), P2(10000.0, 3000.0)));
    // Each its own offsets, positive past the boundary, negative inside.
    run(&mut s, "modify", json!({"id": g1, "start_offset": 1500, "end_offset": -500}));
    assert_eq!(grid(&s, g1), (P2(2000.0, -1500.0), P2(2000.0, 7500.0)));
    assert_eq!(grid(&s, ga), (P2(0.0, 3000.0), P2(10000.0, 3000.0)), "the other keeps its own");
    // Let go, it keeps where it is; its offsets went with the box.
    run(&mut s, "modify", json!({"id": g1, "scope_box": null, "start_offset": 0, "end_offset": 0}));
    assert_eq!(grid(&s, g1), (P2(2000.0, -1500.0), P2(2000.0, 7500.0)));
    let err = s.execute("modify", &json!({"id": g1, "start_offset": 100})).unwrap_err();
    assert!(err.contains("give it a `scope_box`"), "{err}");
}

#[test]
fn what_is_on_a_box_follows_it_moved_turned_resized_and_redrawn() {
    let (mut s, b, g1, ga) = boxed();
    let l1 = level_1(&s);
    run(&mut s, "modify", json!({"ids": [g1, ga, l1], "scope_box": b}));
    run(&mut s, "modify", json!({"id": l1, "start_offset": 1000, "end_offset": 2000}));
    assert_eq!(extent(&s, l1), Some([P2(-1000.0, -1000.0), P2(12000.0, 10000.0)]));
    // Moved: the grids keep their lines, and run across where it is now.
    run(&mut s, "move", json!({"ids": [b], "by": [0, 1000]}));
    assert_eq!(grid(&s, g1), (P2(2000.0, 1000.0), P2(2000.0, 9000.0)));
    assert_eq!(extent(&s, l1), Some([P2(-1000.0, 0.0), P2(12000.0, 11000.0)]));
    // An edge out by a number: its east edge (edge 1) 2 m out.
    run(&mut s, "scope_box_edge", json!({"id": b, "edge": 1, "offset": 2000}));
    assert_eq!(grid(&s, ga), (P2(0.0, 3000.0), P2(12000.0, 3000.0)));
    // Or out to a point.
    run(&mut s, "scope_box_edge", json!({"id": b, "edge": 2, "to": [0, 10000]}));
    assert_eq!(grid(&s, g1), (P2(2000.0, 1000.0), P2(2000.0, 10000.0)));
    // Redrawn as an L: the west half reaches north, the grid at x = 8000 stops where the L turns.
    let g8 = id(&run(&mut s, "grid", json!({"start": [8000, 0], "end": [8000, 1000]})));
    run(&mut s, "modify", json!({"id": g8, "scope_box": b}));
    run(
        &mut s,
        "edit_boundary",
        json!({"id": b, "sketch": [
            {"start": [0, 0], "end": [10000, 0]}, {"start": [10000, 0], "end": [10000, 4000]},
            {"start": [10000, 4000], "end": [5000, 4000]}, {"start": [5000, 4000], "end": [5000, 8000]},
            {"start": [5000, 8000], "end": [0, 8000]}, {"start": [0, 8000], "end": [0, 0]}
        ]}),
    );
    assert_eq!(grid(&s, g8), (P2(8000.0, 0.0), P2(8000.0, 4000.0)));
    assert_eq!(grid(&s, g1), (P2(2000.0, 0.0), P2(2000.0, 8000.0)));
    // Turned a quarter about its corner, a grid that no longer crosses it is refused, saying what to do.
    let err = s.execute("rotate", &json!({"ids": [b], "angle": 90, "about": [0, 0]})).unwrap_err();
    assert!(err.contains("no longer crosses"), "{err}");
    // Undo takes back the redraw, and the grids with it.
    run(&mut s, "undo", json!({}));
    assert_eq!(grid(&s, g1), (P2(2000.0, 1000.0), P2(2000.0, 10000.0)));
}

#[test]
fn a_level_on_a_box_stands_between_its_heights() {
    let (mut s, b, ..) = boxed();
    let l1 = level_1(&s);
    let up = id(&run(&mut s, "level", json!({"elevation": 9000})));
    let err = s.execute("modify", &json!({"id": up, "scope_box": b})).unwrap_err();
    assert!(err.contains("Wing A") && err.contains("9000 mm"), "{err}");
    run(&mut s, "modify", json!({"id": b, "top": 10000}));
    run(&mut s, "modify", json!({"ids": [l1, up], "scope_box": b}));
    assert_eq!(extent(&s, up), Some([P2(0.0, 0.0), P2(10000.0, 8000.0)]));
    let err = s.execute("modify", &json!({"id": b, "top": 5000})).unwrap_err();
    assert!(err.contains("take its top or bottom past the level"), "{err}");
}

#[test]
fn views_on_a_box_are_cropped_to_it_and_all_follow_it() {
    let (mut s, b, ..) = boxed();
    let l1 = level_1(&s);
    let plan = id(&run(&mut s, "duplicate_view", json!({"view": l1, "name": "Wing A plan"})));
    let section = id(&run(&mut s, "section", json!({"start": [-3000, 4000], "end": [15000, 4000]})));
    run(&mut s, "section_box", json!({"min": [0, 0, 0], "max": [100, 100, 100]}));
    let view3d = s.model.elements.iter().find(|(_, e)| matches!(e, Element::View3D(_))).map(|(id, _)| *id).unwrap();
    run(&mut s, "modify", json!({"id": l1, "view_scope_box": b}));
    run(&mut s, "modify", json!({"ids": [plan, section, view3d], "scope_box": b}));
    let crop = |s: &Session, v: Id| crate::render::crop_region(&s.model, v);
    assert_eq!(crop(&s, l1), Some([P2(0.0, 0.0), P2(10000.0, 8000.0)]));
    assert_eq!(crop(&s, plan), Some([P2(0.0, 0.0), P2(10000.0, 8000.0)]));
    let v = s.model.section(section).unwrap().clone();
    assert_eq!((v.start, v.end, v.crop), (P2(0.0, 4000.0), P2(10000.0, 4000.0), Some([-1000.0, 7000.0])));
    // One change to the box, every view on it at once.
    run(&mut s, "move", json!({"ids": [b], "by": [500, 0]}));
    assert_eq!(crop(&s, l1), Some([P2(500.0, 0.0), P2(10500.0, 8000.0)]));
    assert_eq!(crop(&s, plan), crop(&s, l1));
    assert_eq!(s.model.section(section).unwrap().start, P2(500.0, 4000.0));
    let Some(Element::View3D(v3)) = s.model.elements.get(view3d) else { panic!() };
    let sb = v3.section_box.unwrap();
    assert_eq!((sb.min, sb.max, sb.on), ([500.0, 0.0, -1000.0], [10500.0, 8000.0, 7000.0], true));
    // A duplicate of a plan on a box is on it too.
    let dup = id(&run(&mut s, "duplicate_view", json!({"view": plan, "name": "Wing A dependent", "mode": "dependent"})));
    assert_eq!(crop(&s, dup), crop(&s, plan));
}

#[test]
fn deleting_a_box_lets_what_followed_it_go_where_it_stands() {
    let (mut s, b, g1, _) = boxed();
    let l1 = level_1(&s);
    run(&mut s, "modify", json!({"ids": [g1], "scope_box": b, "start_offset": 250}));
    run(&mut s, "modify", json!({"id": l1, "view_scope_box": b, "scope_box": b}));
    run(&mut s, "modify", json!({"id": b, "hidden_in": [l1]}));
    let ends = grid(&s, g1);
    let out = run(&mut s, "elements", json!({"category": "scopebox"}));
    let list = out.as_array().or_else(|| out["elements"].as_array()).unwrap_or_else(|| panic!("{out}"));
    let me = list.iter().find(|e| e["id"] == json!(b)).unwrap_or_else(|| panic!("{out}"));
    let followed: Vec<u64> = me["followed_by"].as_array().unwrap().iter().filter_map(Value::as_u64).collect();
    assert_eq!(followed, vec![l1, g1]);
    assert_eq!(me["edges"].as_array().unwrap().len(), 4);
    let deleted = run(&mut s, "delete", json!({"ids": [b]}));
    assert_eq!(deleted["deleted"], json!([b]), "nothing goes with it");
    assert_eq!(grid(&s, g1), ends);
    let Some(Element::Grid(g)) = s.model.elements.get(g1) else { panic!() };
    assert_eq!((g.scope_box, g.start_offset), (None, 0.0));
    let Some(Element::Level(l)) = s.model.elements.get(l1) else { panic!() };
    assert_eq!((l.scope_box, l.view_scope_box), (None, None));
    assert!(l.extent.is_some() && l.crop.is_some(), "kept as they were");
}

#[test]
fn a_box_and_what_follows_it_round_trip_through_a_file() {
    let (mut s, b, g1, _) = boxed();
    run(&mut s, "modify", json!({"id": g1, "scope_box": b, "end_offset": -250}));
    let text = serde_json::to_string(&*s.model).unwrap();
    let (back, left_out) = crate::model::Model::read(&text).unwrap();
    assert!(left_out.is_empty(), "{left_out:?}");
    assert!(back.elements.iter().eq(s.model.elements.iter()));
    // An unknown key in a command is an error, as everywhere.
    let err = s.execute("scope_box", &json!({"min": [0, 0], "max": [1, 1], "height": 4})).unwrap_err();
    assert!(err.contains("isn't one of its parameters"), "{err}");
}

/// How many pixels of a plan of view `view`, 20 mm a pixel round the box, are the scope box's violet.
fn violet(s: &Session, view: Id) -> usize {
    let v = crate::render::View { angle: 0.0, scale: 0.05, cx: 5000.0, cy: 4000.0, width: 800, height: 600 };
    let d = crate::render::draw(&s.model, view, v);
    let image = tiny_skia::Pixmap::decode_png(&crate::render::png(&d).unwrap()).unwrap();
    image.pixels().iter().filter(|c| c.blue() > c.green().saturating_add(40) && c.blue() > c.red().saturating_add(20)).count()
}

#[test]
fn a_plan_draws_a_box_it_cuts_unless_the_view_hides_it() {
    let (mut s, b, ..) = boxed();
    let l1 = level_1(&s);
    let drawn = violet(&s, l1);
    assert!(drawn > 40, "its outline and name, dash-dot: {drawn}");
    // Hidden in the view, it isn't drawn; its category hidden, neither.
    run(&mut s, "modify", json!({"id": b, "hidden_in": [l1]}));
    assert_eq!(violet(&s, l1), 0);
    run(&mut s, "modify", json!({"id": b, "hidden_in": []}));
    run(&mut s, "graphics", json!({"view": l1, "hide": ["Scope Boxes"]}));
    assert_eq!(violet(&s, l1), 0);
    // A plan over its top doesn't draw it, unless it is shown there.
    let up = id(&run(&mut s, "level", json!({"elevation": 12000})));
    assert_eq!(violet(&s, up), 0);
    run(&mut s, "modify", json!({"id": b, "shown_in": [up]}));
    assert!(violet(&s, up) > 40);
    // A click on its outline picks it.
    let v = crate::render::View { angle: 0.0, scale: 0.05, cx: 5000.0, cy: 4000.0, width: 800, height: 600 };
    let d = crate::render::draw(&s.model, up, v);
    assert_eq!(d.pick(v.px(P2(5000.0, 0.0)), 4.0), Some(b));
}

#[test]
fn a_section_draws_the_box_its_line_crosses_and_a_grid_on_it_as_tall_as_it() {
    let (mut s, b, g1, _) = boxed();
    run(&mut s, "modify", json!({"id": g1, "scope_box": b, "start_offset": 0}));
    let section = id(&run(&mut s, "section", json!({"start": [-3000, 4000], "end": [15000, 4000]})));
    // Along its line from its start, and up: the box from 3 m to 13 m along, from -1 m to 7 m up.
    let v = crate::render::View { angle: 0.0, scale: 0.05, cx: 8000.0, cy: 3000.0, width: 800, height: 600 };
    let d = crate::render::section(&s.model, section, v);
    let image = tiny_skia::Pixmap::decode_png(&crate::render::png(&d).unwrap()).unwrap();
    let drawn = image.pixels().iter().filter(|c| c.blue() > c.green().saturating_add(40) && c.blue() > c.red().saturating_add(20)).count();
    assert!(drawn > 40, "{drawn}");
    assert_eq!(d.pick(v.px(P2(8000.0, 7000.0)), 4.0), Some(b), "its top");
    // The grid at 2 m east, 5 m along, stands up to the box's top.
    assert_eq!(d.pick(v.px(P2(5000.0, 6500.0)), 4.0), Some(g1));
}

#[test]
fn a_point_drawn_near_a_box_snaps_to_its_corner_and_its_edge() {
    use crate::snap::{Kind, Snaps, snap};
    let (s, b, ..) = boxed();
    let l1 = level_1(&s);
    let reach = crate::snap::Reach { point: 100.0, line: 60.0 };
    let f = snap(&s.model, l1, P2(10_030.0, 8_020.0), reach, &[], false, &Snaps::default());
    assert_eq!((f.kind, f.at, f.source), (Kind::Endpoint, P2(10_000.0, 8_000.0), Some(b)));
    let f = snap(&s.model, l1, P2(5_030.0, 8_020.0), reach, &[], false, &Snaps::default());
    assert_eq!((f.kind, f.at), (Kind::Midpoint, P2(5_000.0, 8_000.0)));
}
