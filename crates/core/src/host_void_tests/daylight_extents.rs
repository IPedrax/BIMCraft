//! A family void contributes to daylight only where it crosses the actual wall.
use super::{Id, P2, Session, Value, id_of, json, run};
use crate::model::Element;
use crate::walls;

fn wall_and_cutter(mut wall: Value, xs: [f64; 2], ys: [f64; 2], station: f64) -> (Session, Id, Id) {
    let mut s = Session::new();
    run(&mut s, "type", json!({"category":"wall", "name":"Daylight Host", "thickness":300}));
    wall["type"] = json!("Daylight Host");
    wall["location"] = json!("centre");
    wall["height"] = json!(3000);
    let host = run(&mut s, "wall", wall)["ids"][0].as_u64().unwrap();
    let [x0, x1] = xs;
    let [y0, y1] = ys;
    run(
        &mut s,
        "family",
        json!({"name":"Daylight cutter", "category":"window", "types":{"A":{}},
        "parameters":[{"name":"Width", "value":x1-x0},{"name":"Height", "value":1000}],
        "forms":[{"void":true, "cuts":"host", "profile":[[x0,y0],[x1,y0],[x1,y1],[x0,y1]],"from":0,"to":1000}]}),
    );
    let window = id_of(run(&mut s, "window", json!({"family":"Daylight cutter","wall":host,"offset":station,"sill":1400})));
    (s, host, window)
}

fn clear(s: &Session, window: Id) -> f64 {
    let e @ Element::Window(o) = &s.model.elements[&window] else { panic!("expected the shaped window") };
    crate::opening_areas::clear_area(&s.model, e, o).unwrap()
}

#[test]
fn daylight_curved_wall_uses_the_face_chord_split_by_another_windows_jamb() {
    // On this quarter-circle, the middle station is halfway along one of the wall's 25 chords.
    let station = 1000.0 * std::f64::consts::FRAC_PI_2;
    let build = |reach: f64| wall_and_cutter(json!({"points":[[0,0],[2000,2000]],"arc":90}), [-1.0, 1.0], [-reach, 170.0], station);
    let add_lower_window = |s: &mut Session, wall| {
        run(s, "type", json!({"category":"window","name":"Lower window","width":200,"height":300,"sill":100}));
        run(s, "window", json!({"wall":wall,"offset":station+100.0,"sill":100,"type":"Lower window"}));
    };

    let (mut s, wall, window) = build(149.3);
    let Element::Window(o) = &s.model.elements[&window] else { panic!("expected the shaped window") };
    let frame = s.model.opening_placement(o).unwrap();
    // Probe either side of the shared radial edge at 149.7 mm toward the convex face, beyond the cutter.
    let probes = [-0.75, 0.75].map(|x| frame.place([x, -149.7, 500.0]));
    let covered = |s: &Session| {
        let prisms = walls::prisms(&s.model, wall, true);
        probes.map(|[x, y, z]| {
            let q = P2(x, y);
            prisms.iter().any(|p| crate::geom::contains(&p.ring, q) && p.bottom.at(q) < z && z < p.top.at(q))
        })
    };
    assert_eq!(covered(&s), [false; 2], "the unsplit outer chord lies inside both probes");
    let unsplit = clear(&s, window);
    assert!(unsplit > 1500.0 && unsplit < 2500.0, "the unbroken chord admits light through the 2 mm slit: {unsplit} mm²");
    add_lower_window(&mut s, wall);
    assert_eq!(covered(&s), [true; 2], "the lower window's jamb splits the wall faces even at the upper cutter's height");
    let split = clear(&s, window);

    let (mut deep, host, positive) = build(151.0);
    add_lower_window(&mut deep, host);
    let extended = clear(&deep, positive);
    println!("upper slit in curved wall: without jamb {unsplit:.6}, with jamb {split:.6}, with jamb and deeper cutter {extended:.6} mm²");
    assert!(extended > 1500.0 && extended < 2500.0, "extending the cutter reaches the actual convex face");
    assert_eq!(split, 0.0, "solid remains across the full slit after the real face is split at the jamb");
}

#[test]
fn daylight_straight_wall_excludes_a_family_cutter_past_its_end() {
    let build = |station| wall_and_cutter(json!({"points":[[0,0],[2000,0]]}), [600.0, 700.0], [-170.0, 170.0], station);
    let (inside, _, control) = build(1000.0);
    let (beyond, host, window) = build(1500.0);
    let e = &beyond.model.elements[&window];
    let cuts = beyond.model.opening_voids(e);
    assert_eq!(cuts.len(), 1);
    assert!(cuts[0].iter().flatten().all(|p| p[0] >= 2100.0 && p[0] <= 2200.0));
    assert!(crate::view3d::own_meshes(&beyond.model, host, None).iter().all(|mesh| !crate::view3d::boxes_overlap(mesh, &cuts[0])));
    let through = clear(&inside, control);
    let outside = clear(&beyond, window);
    println!("straight wall extent: cutter at x=1600..1700 {through:.6}, at x=2100..2200 {outside:.6} mm²");
    assert!((through - 100_000.0).abs() < 1e-5);
    assert_eq!(outside, 0.0, "the displaced cutter misses the 2000 mm wall entirely");
}

fn room_light(s: &mut Session, point: [i32; 2]) -> Option<f64> {
    run(s, "building_code", json!({"set":"ibc"}));
    let room = id_of(run(s, "room", json!({"point":point,"name":"Bedroom"})));
    let checks = run(s, "code_check", json!({"ids":[room]}));
    checks["elements"][0]["findings"].as_array().unwrap().iter().find(|f| f["rule"] == "light_min").map(|f| f["value"].as_f64().unwrap())
}

#[test]
fn daylight_review_curved_wall_end_joins_preserve_the_clear_section_at_its_middle() {
    let build = |height: i32, join: bool| {
        let mut s = Session::new();
        run(&mut s, "type", json!({"category":"wall","name":"Test 300","thickness":300}));
        let wall = run(&mut s, "wall", json!({"points":[[1000,2000],[5000,2000]],"arc":180,"type":"Test 300","height":3000}))["ids"][0]
            .as_u64()
            .unwrap();
        let corners = [[300, 0], [700, 0], [700, height], [300, height]];
        let sketch: Vec<_> =
            corners.iter().zip(corners.iter().cycle().skip(1)).map(|(start, end)| json!({"start":start,"end":end})).collect();
        run(
            &mut s,
            "family",
            json!({"name":"Wall recesses","category":"window","types":{"T":{}},
            "forms":[{"host":{"plane":crate::family::CENTER_FRONT_BACK},"void":true,"cuts":"host","sketch":sketch,"from":-200,"to":350}],
            "parameters":[{"name":"Width","value":1000},{"name":"Height","value":height},{"name":"Sill Height","value":900}]}),
        );
        let window = id_of(run(&mut s, "window", json!({"at":[3000,0],"family":"Wall recesses"})));
        run(&mut s, "wall", json!({"points":[[5000,2000],[1000,2000]],"type":"Test 300","height":3000}));
        if !join {
            run(&mut s, "modify", json!({"id":wall,"join":false}));
        }
        let area = clear(&s, window);
        (area, room_light(&mut s, [3000, 1000]))
    };
    let (square, square_warning) = build(1000, false);
    assert!((square - 126_228.4).abs() < 5.0, "square-ended control: {square} mm²");
    assert_eq!(square_warning, Some(0.0201));
    let (joined, joined_warning) = build(1000, true);
    assert!((joined - square).abs() < 5.0, "curved middle aperture with joined ends: {joined} mm², expected {square}");
    assert_eq!(joined_warning, Some(0.0201));
    let (taller, warning) = build(1500, true);
    assert!((taller - 189_342.6).abs() < 8.0, "taller curved aperture: {taller} mm²");
    assert_eq!(warning, Some(0.0302), "the joined-wall room still falls below the daylight limit");
}

#[test]
fn daylight_review_recesses_joined_beyond_the_wall_faces_are_separate_inside_the_wall() {
    let cutter = |profile: &[[i32; 2]]| json!({"void":true,"cuts":"host","profile":profile,"from":0,"to":1000});
    let build = |forms| {
        let mut s = Session::new();
        run(&mut s, "type", json!({"category":"wall","name":"Test 300","thickness":300}));
        let wall = run(&mut s, "wall", json!({"points":[[0,0],[5000,0]],"type":"Test 300","height":3000}))["ids"][0].as_u64().unwrap();
        run(&mut s, "wall", json!({"points":[[5000,0],[5000,2000],[0,2000],[0,0]],"type":"Test 300","height":3000}));
        run(
            &mut s,
            "family",
            json!({"name":"Clear section","category":"window","types":{"A":{}},"forms":forms,
            "parameters":[{"name":"Width","value":1000},{"name":"Height","value":1000}]}),
        );
        let window = id_of(run(&mut s, "window", json!({"family":"Clear section","wall":wall,"offset":2500,"sill":1000})));
        let area = clear(&s, window);
        (area, room_light(&mut s, [2500, 1000]))
    };
    let (separate, warning) = build(vec![
        cutter(&[[-50, -150], [50, -150], [50, 150], [-50, 150]]),
        cutter(&[[-1450, -150], [-450, -150], [-450, 60], [-1450, 60]]),
        cutter(&[[450, -60], [1450, -60], [1450, 150], [450, 150]]),
    ]);
    assert!((separate - 100_000.0).abs() < 0.01 && warning == Some(0.01), "separate-cutter control: {separate} mm², {warning:?}");

    let (joined, joined_warning) = build(vec![cutter(&[
        [-1450, -250],
        [50, -250],
        [50, 200],
        [450, 200],
        [450, -60],
        [1450, -60],
        [1450, 250],
        [-50, 250],
        [-50, -200],
        [-450, -200],
        [-450, 60],
        [-1450, 60],
    ])]);
    assert!((joined - separate).abs() < 0.01, "connected outside the faces: {joined} mm², expected {separate}");
    assert_eq!(joined_warning, Some(0.01), "both representations must warn in the 10 m² room");
}

fn joined_end_room_light(reversed: bool, offset: f64, width: f64, reach: f64, straight_width: Option<f64>) -> (f64, Option<f64>) {
    let mut s = Session::new();
    let half = width / 2.0;
    let corners = [[-half, 0.0], [half, 0.0], [half, 1000.0], [-half, 1000.0]];
    let sketch: Vec<_> = corners.iter().zip(corners.iter().cycle().skip(1)).map(|(start, end)| json!({"start":start,"end":end})).collect();
    run(
        &mut s,
        "family",
        json!({
            "name":"Wall recesses","category":"window","types":{"T":{}},
            "forms":[{"host":{"plane":crate::family::CENTER_FRONT_BACK},"void":true,"cuts":"host","sketch":sketch,"from":-reach,"to":400}],
            "parameters":[{"name":"Width","value":width.min(300.0)},{"name":"Height","value":1000},{"name":"Sill Height","value":900}]
        }),
    );
    run(&mut s, "type", json!({"category":"wall","name":"Test 300","thickness":300}));
    let (points, arc, offset) = if reversed {
        ([[5000, 2000], [1000, 2000]], -180, 2000.0 * std::f64::consts::PI - offset)
    } else {
        ([[1000, 2000], [5000, 2000]], 180, offset)
    };
    let wall = run(&mut s, "wall", json!({"points":points,"arc":arc,"type":"Test 300","height":3000}))["ids"][0].as_u64().unwrap();
    let window = id_of(run(&mut s, "window", json!({"wall":wall,"offset":offset,"family":"Wall recesses"})));
    let straight =
        run(&mut s, "wall", json!({"points":[[5000,2000],[1000,2000]],"type":"Test 300","height":3000}))["ids"][0].as_u64().unwrap();
    if let Some(width) = straight_width {
        run(&mut s, "type", json!({"category":"window","name":"Control","width":width,"height":1000,"sill":900}));
        run(&mut s, "window", json!({"wall":straight,"offset":2000,"type":"Control"}));
    }
    let area = clear(&s, window);
    (area, room_light(&mut s, [3000, 1000]))
}

#[test]
fn daylight_joined_end_clear_area_is_independent_of_curved_wall_direction() {
    let (forward, forward_report) = joined_end_room_light(false, 150.0, 400.0, 400.0, None);
    let (reversed, reversed_report) = joined_end_room_light(true, 150.0, 400.0, 400.0, None);
    assert!((forward - reversed).abs() < 0.1, "wall reversal changes clear area: {forward} vs {reversed} mm²");
    // All six radial probes in the exported wall pass through the opening at mid-height.
    assert!(forward > 180_000.0 && forward < 260_000.0, "through aperture: {forward} mm²");
    assert_eq!(forward_report, reversed_report);
}

#[test]
fn daylight_joined_end_warning_is_independent_of_curved_wall_direction() {
    let (_, forward_warning) = joined_end_room_light(false, 150.0, 400.0, 400.0, Some(450.0));
    let (_, reversed_warning) = joined_end_room_light(true, 150.0, 400.0, 400.0, Some(450.0));
    assert_eq!(forward_warning, reversed_warning, "wall reversal changes the daylight warning");
    assert_eq!(forward_warning, None, "the curved and straight openings together clear the 8% threshold");
}

#[test]
fn daylight_joined_end_blind_recess_keeps_the_wall_backing() {
    for reversed in [false, true] {
        let (blind, ratio) = joined_end_room_light(reversed, 205.0, 24.0, 147.0, None);
        assert!(blind < 1e-6, "blind recess through area for reversed={reversed}: {blind} mm²");
        assert_eq!(ratio, Some(0.0));
        let (through, _) = joined_end_room_light(reversed, 205.0, 24.0, 151.0, None);
        assert!((through - 24_000.0).abs() < 100.0, "through control for reversed={reversed}: {through} mm²");
    }
}

#[test]
fn daylight_joined_end_blind_recess_cannot_clear_the_room_warning() {
    for reversed in [false, true] {
        let (_, ratio) = joined_end_room_light(reversed, 205.0, 24.0, 147.0, Some(500.0));
        assert_eq!(ratio, Some(0.0796), "7.96% room must warn for reversed={reversed}");
    }
}

#[test]
fn daylight_straight_slanted_wall_uses_the_cutter_placement_and_the_lofted_faces() {
    // At 30 degrees the 300 mm wall is 346.4 mm thick horizontally.
    let build = |depth: f64| wall_and_cutter(json!({"points":[[0,0],[5000,0]],"slant":30}), [-200.0, 200.0], [-depth, depth], 2500.0);
    let (s, _, through) = build(180.0_f64);
    assert!((clear(&s, through) - 400_000.0).abs() < 0.01);
    let (s, _, recess) = build(160.0_f64);
    assert_eq!(clear(&s, recess), 0.0);
}

#[test]
fn daylight_profiles_limit_the_clear_opening_height() {
    let (mut s, host, window) = wall_and_cutter(json!({"points":[[0,0],[5000,0]]}), [-200.0, 200.0], [-150.0, 150.0], 2500.0);
    run(&mut s, "modify", json!({"id":host,"profile":[[[0,0],[5000,0],[5000,1800],[0,1800]]]}));
    assert!((clear(&s, window) - 160_000.0).abs() < 0.01);
}
