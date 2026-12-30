//! `building_shell`: the outer walls, the floors at each storey and the roof of a mass, as an agent or the Site tab asks for them.

use serde_json::{Value, json};

use crate::engine::Session;
use crate::geom::P2;
use crate::model::{Element, Id};

fn run(s: &mut Session, id: &str, p: Value) -> Value {
    s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"))
}

fn refused(s: &mut Session, p: Value) -> String {
    s.execute("building_shell", &p).expect_err(&format!("building_shell {p} should be refused"))
}

/// A mass 10 m by 6 m, 9 m tall, on Level 1.
fn house(s: &mut Session) -> Id {
    mass(s, &[[0, 0], [10000, 0], [10000, 6000], [0, 6000]], 9000)
}

fn mass(s: &mut Session, ring: &[[i32; 2]], height: i32) -> Id {
    run(s, "mass", json!({"boundary": ring, "height": height}))["id"].as_u64().unwrap()
}

fn of(s: &Session, category: &str) -> Vec<(Id, Element)> {
    s.model.elements.iter().filter(|(_, e)| e.category() == category).map(|(id, e)| (*id, e.clone())).collect()
}

fn floor_offsets(s: &Session) -> Vec<f64> {
    let mut v: Vec<f64> =
        of(s, "floor").iter().filter_map(|(_, e)| if let Element::Floor(f) = e { Some(f.offset) } else { None }).collect();
    v.sort_by(f64::total_cmp);
    v
}

/// How high a roof's highest point is over its base, mm.
fn peak(s: &Session, id: Id) -> f64 {
    let Some(Element::Roof(r)) = s.model.elements.get(id) else { panic!("not a roof") };
    let base = s.model.elevation(r.level) + r.offset;
    s.model
        .roof_faces(r)
        .unwrap()
        .iter()
        .flat_map(|(loops, plane)| loops.iter().flatten().map(move |p| plane.at(*p)))
        .fold(f64::MIN, f64::max)
        - base
}

fn roof_of(s: &Session) -> (Id, crate::model::Roof) {
    let mut roofs = of(s, "roof");
    assert_eq!(roofs.len(), 1, "one roof");
    let (id, Element::Roof(r)) = roofs.remove(0) else { panic!("a roof") };
    (id, r)
}

#[test]
fn a_shell_is_a_wall_on_each_face_a_floor_at_each_storey_and_a_roof() {
    let mut s = Session::new();
    let m = house(&mut s);
    let r = run(&mut s, "building_shell", json!({"ids": [m]}));
    assert_eq!(of(&s, "wall").len(), 4);
    // 9 m at 3 m a storey: the ground slab and the floors over the first and second storeys; the roof is the third's.
    assert_eq!(floor_offsets(&s), [0.0, 3000.0, 6000.0]);
    let (roof, rf) = roof_of(&s);
    assert_eq!((rf.slope, rf.offset, peak(&s, roof)), (0.0, 9000.0, 0.0), "flat, at the top of the walls");
    assert_eq!((r["walls"].as_u64(), r["floors"].as_u64(), r["roofs"].as_u64()), (Some(4), Some(3), Some(1)), "{r}");
    // One undo step takes the lot back.
    run(&mut s, "undo", json!({}));
    assert!(of(&s, "wall").is_empty() && of(&s, "floor").is_empty() && of(&s, "roof").is_empty());
    assert_eq!(of(&s, "mass").len(), 1);
}

#[test]
fn what_is_asked_for_is_what_is_made_and_the_storeys_are_counted_or_spaced() {
    let mut s = Session::new();
    let m = house(&mut s);
    run(&mut s, "building_shell", json!({"ids": [m], "walls": false, "roof": false, "storeys": 4}));
    assert_eq!((of(&s, "wall").len(), of(&s, "roof").len()), (0, 0));
    // Four storeys in 9 m: a rise of 2.25 m.
    assert_eq!(floor_offsets(&s), [0.0, 2250.0, 4500.0, 6750.0]);
    let mut s = Session::new();
    let m = house(&mut s);
    run(&mut s, "building_shell", json!({"ids": [m], "walls": false, "roof": false, "storey_height": 2500}));
    // By height: 9 m in storeys of 2.5 m is 4 (rounded), one every 2.5 m.
    assert_eq!(floor_offsets(&s), [0.0, 2500.0, 5000.0, 7500.0]);
    let mut s = Session::new();
    let m = house(&mut s);
    run(&mut s, "building_shell", json!({"ids": [m], "walls": false, "roof": false, "floors": false}));
    assert!(of(&s, "floor").is_empty() && of(&s, "wall").is_empty() && of(&s, "roof").is_empty());
}

#[test]
fn a_hipped_roof_peaks_as_high_as_the_height_it_is_given() {
    let mut s = Session::new();
    let m = house(&mut s);
    run(&mut s, "building_shell", json!({"ids": [m], "shape": "hipped", "height": 3000}));
    let (roof, rf) = roof_of(&s);
    assert!(rf.slope > 0.0 && rf.gables.is_empty(), "{rf:?}");
    assert!((peak(&s, roof) - 3000.0).abs() < 0.5, "{}", peak(&s, roof));
    assert_eq!(rf.offset, 9000.0, "the roof stands on the walls");
}

#[test]
fn an_angle_sets_the_slope_and_a_pyramid_is_a_hip_on_a_square() {
    let mut s = Session::new();
    let m = mass(&mut s, &[[0, 0], [6000, 0], [6000, 6000], [0, 6000]], 6000);
    run(&mut s, "building_shell", json!({"ids": [m], "shape": "pyramidal", "angle": 45}));
    let (roof, rf) = roof_of(&s);
    assert_eq!(rf.slope, 45.0);
    // Half of 6 m across at 45 degrees: 3 m.
    assert!((peak(&s, roof) - 3000.0).abs() < 0.5, "{}", peak(&s, roof));
    // With no angle and no height, 30 degrees.
    let mut s = Session::new();
    let m = house(&mut s);
    run(&mut s, "building_shell", json!({"ids": [m], "shape": "hipped"}));
    assert_eq!(roof_of(&s).1.slope, 30.0);
    // A height that would need a slope over the limit is cut to it, and said.
    let mut s = Session::new();
    let m = house(&mut s);
    let r = run(&mut s, "building_shell", json!({"ids": [m], "shape": "hipped", "height": 100000}));
    assert!(roof_of(&s).1.slope <= 75.0 && r["notes"].to_string().contains("75"), "{r}");
}

#[test]
fn a_gabled_roof_stands_its_short_ends_upright_and_across_swaps_them() {
    let mut s = Session::new();
    let m = house(&mut s);
    run(&mut s, "building_shell", json!({"ids": [m], "shape": "gabled", "height": 2000}));
    let (roof, rf) = roof_of(&s);
    assert_eq!(rf.gables, [1, 3], "the 6 m ends of a 10 m by 6 m house");
    // The ridge runs the length of the house: the roof is 3 m up to its ridge at the slope that makes 2 m.
    assert!((peak(&s, roof) - 2000.0).abs() < 0.5, "{}", peak(&s, roof));
    let mut s = Session::new();
    let m = house(&mut s);
    run(&mut s, "building_shell", json!({"ids": [m], "shape": "gabled", "orientation": "across", "height": 2000}));
    assert_eq!(roof_of(&s).1.gables, [0, 2]);
}

#[test]
fn a_shape_that_is_not_made_is_a_flat_roof_and_a_note() {
    let mut s = Session::new();
    let m = house(&mut s);
    let r = run(&mut s, "building_shell", json!({"ids": [m], "shape": "crosspitched"}));
    let flat = roof_of(&s).1;
    assert!(flat.slope == 0.0 && flat.shape.is_empty());
    assert!(r["notes"].to_string().contains("crosspitched"), "{r}");
    let mut s = Session::new();
    let l = mass(&mut s, &[[0, 0], [10000, 0], [10000, 3000], [3000, 3000], [3000, 10000], [0, 10000]], 6000);
    let r = run(&mut s, "building_shell", json!({"ids": [l], "shape": "gabled"}));
    assert!(roof_of(&s).1.slope > 0.0 && roof_of(&s).1.gables.is_empty(), "hipped instead");
    assert!(r["notes"].to_string().contains("not near a rectangle"), "{r}");
    // Too many corners for a pitched roof: flat, and said.
    let mut s = Session::new();
    let ring: Vec<[i32; 2]> = (0..300)
        .map(|i| {
            let a = f64::from(i) / 300.0 * std::f64::consts::TAU;
            [(20000.0 * a.cos()) as i32, (20000.0 * a.sin()) as i32]
        })
        .collect();
    let big = mass(&mut s, &ring, 6000);
    let r = run(&mut s, "building_shell", json!({"ids": [big], "shape": "hipped", "walls": false, "floors": false}));
    assert_eq!(roof_of(&s).1.slope, 0.0);
    assert!(r["notes"].to_string().contains("256"), "{r}");
}

#[test]
fn a_mass_that_has_a_shell_already_is_not_given_another() {
    let mut s = Session::new();
    let m = house(&mut s);
    run(&mut s, "building_shell", json!({"ids": [m]}));
    let before = s.model.elements.len();
    let r = run(&mut s, "building_shell", json!({"ids": [m]}));
    assert_eq!(s.model.elements.len(), before, "{r}");
    assert!(r["skipped"].to_string().contains("already"), "{r}");
}

#[test]
fn the_shell_follows_its_mass_when_update_by_face_is_run() {
    let mut s = Session::new();
    let m = house(&mut s);
    run(&mut s, "building_shell", json!({"ids": [m]}));
    run(&mut s, "modify", json!({"id": m, "base_offset": 500, "boundary": [[0, 0], [12000, 0], [12000, 6000], [0, 6000]]}));
    run(&mut s, "update_by_face", json!({"mass": m}));
    assert_eq!(floor_offsets(&s), [500.0, 3500.0, 6500.0], "the storeys keep their rise over the new base");
    for (_, e) in of(&s, "floor") {
        let Element::Floor(f) = e else { panic!("a floor") };
        assert!(f.boundary.contains(&P2(12000.0, 0.0)), "the floor has the new footprint: {:?}", f.boundary);
    }
    let (_, rf) = roof_of(&s);
    assert!(rf.boundary.contains(&P2(12000.0, 0.0)));
    assert!(of(&s, "wall").iter().all(|(_, e)| matches!(e, Element::Wall(w) if w.base_offset == 500.0)));
}

#[test]
fn a_shell_is_copied_and_deleted_like_any_element_and_its_marks_are_checked() {
    let mut s = Session::new();
    let m = house(&mut s);
    run(&mut s, "building_shell", json!({"ids": [m]}));
    // Deleting the mass leaves ordinary walls, floors and a roof.
    run(&mut s, "delete", json!({"ids": [m]}));
    assert_eq!((of(&s, "wall").len(), of(&s, "floor").len(), of(&s, "roof").len()), (4, 3, 1));
    // A floor of a storey whose mark is wrong is refused where it is set.
    let mut s = Session::new();
    let m = house(&mut s);
    run(&mut s, "building_shell", json!({"ids": [m]}));
    let floor = of(&s, "floor")[0].0;
    for bad in [
        json!({"storey": -1, "rise": 3000}),
        json!({"storey": 1, "rise": 0}),
        json!({"storey": 1, "rise": "tall"}),
        json!({"storey": 9999, "rise": 3000}),
        json!(5),
        json!("side"),
    ] {
        let mark = json!({"mass": m, "face": bad});
        assert!(s.execute("modify", &json!({"id": floor, "params": {"Mass Face": mark}})).is_err(), "{bad}");
    }
}

#[test]
fn what_cannot_be_shelled_is_refused_and_the_project_stays_as_it_was() {
    let mut s = Session::new();
    let m = house(&mut s);
    let wall = run(&mut s, "wall", json!({"points": [[0, 0], [1000, 0]]}))["ids"][0].as_u64().unwrap();
    let before = s.model.elements.len();
    assert!(refused(&mut s, json!({})).contains("ids"));
    assert!(refused(&mut s, json!({"ids": []})).contains("ids"));
    assert!(refused(&mut s, json!({"ids": [wall]})).contains("isn't a mass"));
    assert!(refused(&mut s, json!({"ids": [999_999_999u64]})).contains("no element"));
    assert!(refused(&mut s, json!({"ids": [m], "storeys": 0})).contains("storeys"));
    assert!(refused(&mut s, json!({"ids": [m], "storeys": 100_000})).contains("storeys"));
    assert!(refused(&mut s, json!({"ids": [m], "storey_height": 0})).contains("storey_height"));
    assert!(refused(&mut s, json!({"ids": [m], "storey_height": -3000})).contains("storey_height"));
    assert!(refused(&mut s, json!({"ids": [m], "angle": 95})).contains("angle"));
    assert!(refused(&mut s, json!({"ids": [m], "angle": 0})).contains("angle"));
    assert!(refused(&mut s, json!({"ids": [m], "height": -1})).contains("height"));
    assert!(refused(&mut s, json!({"ids": [m], "orientation": "sideways"})).contains("orientation"));
    assert!(refused(&mut s, json!({"ids": [m], "walls": "yes"})).contains("walls"));
    assert!(refused(&mut s, json!({"ids": [m], "colour": "red"})).contains("colour"), "an unknown key is an error");
    assert_eq!(s.model.elements.len(), before);
    // More masses than one command shells.
    let one = s.model.elements[&m].clone();
    let ids: Vec<Id> = (0..=crate::commands::MAX_SHELL).map(|_| s.model_mut().insert(one.clone())).collect();
    assert!(refused(&mut s, json!({"ids": ids})).contains(&crate::commands::MAX_SHELL.to_string()));
}

#[test]
fn many_buildings_are_one_command_one_check_and_one_undo_step() {
    let mut s = Session::new();
    let ids: Vec<Id> = (0..100)
        .map(|i| mass(&mut s, &[[i * 12000, 0], [i * 12000 + 10000, 0], [i * 12000 + 10000, 6000], [i * 12000, 6000]], 6000))
        .collect();
    let start = std::time::Instant::now();
    let r = run(&mut s, "building_shell", json!({"ids": ids, "shape": "gabled", "height": 2000}));
    assert_eq!(r["walls"], 400);
    assert_eq!(of(&s, "roof").len(), 100);
    assert!(start.elapsed().as_secs_f64() < 20.0, "{:?}", start.elapsed());
    run(&mut s, "undo", json!({}));
    assert!(of(&s, "wall").is_empty());
}

// ---- 7c: doors at the entrances ----

/// A house 10 m by 6 m, `height` mm tall, holding `entrances` (`x,y,kind,width,height,door;...`) as an import leaves them.
fn house_with(s: &mut Session, height: i32, entrances: &str) -> Id {
    run(s, "parameter", json!({"name": "OSM Entrances", "kind": "text", "categories": ["mass"]}));
    let m = mass(s, &[[0, 0], [10000, 0], [10000, 6000], [0, 6000]], height);
    run(s, "modify", json!({"id": m, "params": {"OSM Entrances": entrances}}));
    m
}

fn doors(s: &Session) -> Vec<crate::model::Opening> {
    s.model.elements.values().filter_map(|e| if let Element::Door(d) = e { Some(d.clone()) } else { None }).collect()
}

/// The wall a door is in: its start and end.
fn host(s: &Session, d: &crate::model::Opening) -> (P2, P2) {
    let Some(Element::Wall(w)) = s.model.elements.get(d.host) else { panic!("a wall") };
    (w.start, w.end)
}

#[test]
fn an_entrance_becomes_a_door_in_the_wall_nearest_it_sized_by_its_tags() {
    let mut s = Session::new();
    let m = house_with(&mut s, 3000, "2000,0,main,1200,2100,hinged");
    let r = run(&mut s, "building_shell", json!({"ids": [m]}));
    assert_eq!(r["doors"], 1, "{r}");
    let d = doors(&s);
    assert_eq!(d.len(), 1);
    let (start, end) = host(&s, &d[0]);
    // The south wall: both ends at y = 0 (its axis is half a wall's thickness in, so within 150 mm of it).
    assert!(start.1.abs() < 200.0 && end.1.abs() < 200.0, "{start:?} {end:?}");
    // It runs east to west from its start, so 2 m from the west end is 8 m from the start.
    let along = (2000.0f64 - end.0).abs().min((2000.0f64 - start.0).abs());
    assert!(along < 200.0 || d[0].offset > 0.0, "{along}");
    assert!(((d[0].offset - (start.0 - 2000.0).abs()).abs()) < 200.0, "offset {} from {start:?}", d[0].offset);
    // A type of its own size, since the project has none of 1200: the door is as wide as the tag says.
    let t = s.model.types.door.get(&d[0].type_name).expect("its type");
    assert_eq!((t.width, t.height), (1200.0, 2100.0));
    assert_eq!(d[0].mark, "main");
    assert_eq!(d[0].params.get("OSM Entrance").and_then(Value::as_str), Some("main"));
    assert_eq!(d[0].params.get("OSM Door").and_then(Value::as_str), Some("hinged"));
    // One undo step.
    run(&mut s, "undo", json!({}));
    assert!(doors(&s).is_empty() && of(&s, "wall").is_empty());
}

#[test]
fn a_size_the_project_has_is_reused_exits_are_marked_and_a_sliding_door_slides() {
    let mut s = Session::new();
    let m = house_with(&mut s, 3000, "2000,0,exit,900,2100,;8000,0,service,,,;5000,6000,emergency,1500,2100,sliding");
    run(&mut s, "building_shell", json!({"ids": [m]}));
    let d = doors(&s);
    assert_eq!(d.len(), 3);
    let types: std::collections::BTreeSet<&str> = d.iter().map(|x| x.type_name.as_str()).collect();
    assert!(types.contains("Single 900 x 2100"), "900 x 2100 is a type the project has: {types:?}");
    let marks: std::collections::BTreeSet<&str> = d.iter().map(|x| x.mark.as_str()).collect();
    assert_eq!(marks, ["emergency", "exit", "service"].into_iter().collect());
    let slider = d.iter().find(|x| x.mark == "emergency").unwrap();
    let t = s.model.types.door.get(&slider.type_name).unwrap();
    assert_eq!((t.width, t.operation), (1500.0, Some(crate::model::Operation::Sliding)));
    // The north wall for the one at y = 6000.
    let (a, b) = host(&s, slider);
    assert!((a.1 - 6000.0).abs() < 200.0 && (b.1 - 6000.0).abs() < 200.0, "{a:?} {b:?}");
}

#[test]
fn an_entrance_that_cannot_have_a_door_is_a_note_not_a_failure() {
    let mut s = Session::new();
    // Too low for a door; inside the house with no wall near; and two on the same stretch of wall.
    let m = house_with(&mut s, 1800, "2000,0,main,,,");
    let r = run(&mut s, "building_shell", json!({"ids": [m], "floors": false, "roof": false}));
    assert_eq!(r["doors"], 0, "{r}");
    assert!(r["notes"].to_string().contains("lower than"), "{r}");
    let mut s = Session::new();
    let m = house_with(&mut s, 3000, "5000,3000,main,,,");
    let r = run(&mut s, "building_shell", json!({"ids": [m]}));
    assert_eq!(r["doors"], 0, "{r}");
    assert!(r["notes"].to_string().contains("no wall"), "{r}");
    let mut s = Session::new();
    let m = house_with(&mut s, 3000, "5000,0,main,1000,,;5300,0,yes,1000,,");
    let r = run(&mut s, "building_shell", json!({"ids": [m]}));
    assert_eq!(r["doors"], 1, "{r}");
    assert!(r["notes"].to_string().contains("overlaps"), "{r}");
    // Absurd sizes take the default size; junk in the text is skipped.
    let mut s = Session::new();
    let m = house_with(&mut s, 3000, "5000,0,main,99999,1,;x,y,z;,,;1e999,0,main,,,");
    let r = run(&mut s, "building_shell", json!({"ids": [m]}));
    assert_eq!(r["doors"], 1, "{r}");
    assert_eq!(
        s.model.types.door.get(&doors(&s)[0].type_name).map(|t| (t.width, t.height)),
        Some((1000.0, 2100.0)),
        "a main door with no width is 1 m"
    );
}

#[test]
fn doors_are_left_out_when_asked_and_when_there_are_no_walls() {
    let mut s = Session::new();
    let m = house_with(&mut s, 3000, "2000,0,main,,,");
    let r = run(&mut s, "building_shell", json!({"ids": [m], "doors": false}));
    assert_eq!((r["doors"].as_u64(), doors(&s).len()), (Some(0), 0), "{r}");
    let mut s = Session::new();
    let m = house_with(&mut s, 3000, "2000,0,main,,,");
    let r = run(&mut s, "building_shell", json!({"ids": [m], "walls": false}));
    assert_eq!(r["doors"], 0, "{r}");
    assert!(refused(&mut s, json!({"ids": [m], "doors": "yes"})).contains("doors"));
    // A house with no entrances has the same shell as before.
    let mut s = Session::new();
    let m = house(&mut s);
    let r = run(&mut s, "building_shell", json!({"ids": [m]}));
    assert_eq!((r["doors"].as_u64(), of(&s, "wall").len()), (Some(0), 4));
}

#[test]
fn the_walls_at_a_gabled_roofs_ends_rise_into_its_gable_and_the_others_stay_under_the_eaves() {
    let mut s = Session::new();
    let m = house(&mut s);
    run(&mut s, "building_shell", json!({"ids": [m], "shape": "gabled", "height": 2000, "floors": false}));
    let (roof, rf) = roof_of(&s);
    assert_eq!(rf.gables, [1, 3]);
    let roof_guid = s.model.guid(roof);
    let walls: Vec<(Id, crate::model::Wall)> =
        s.model.elements.iter().filter_map(|(id, e)| if let Element::Wall(w) = e { Some((*id, w.clone())) } else { None }).collect();
    let attached: Vec<&(Id, crate::model::Wall)> = walls.iter().filter(|(_, w)| w.attach_top == Some(roof_guid)).collect();
    assert_eq!(attached.len(), 2, "the two at the ends");
    // The east end wall (x = 10 m) reaches the ridge, 2 m over the eaves, in the middle of its length; the long walls stay at the eaves.
    let tops = |p: P2| crate::view3d::tops_at(&s.model, p);
    let end = attached.iter().find(|(_, w)| w.start.0 > 9000.0 && w.end.0 > 9000.0).expect("the east wall").0;
    assert!((tops(P2(9900.0, 3000.0))[&end] - 11000.0).abs() < 5.0, "{}", tops(P2(9900.0, 3000.0))[&end]);
    let long = walls.iter().find(|(id, _)| !attached.iter().any(|(a, _)| a == id)).unwrap().0;
    let top = tops(P2(5000.0, 100.0))[&long];
    assert!((9000.0..9500.0).contains(&top), "{top}");
    // And the shell is as valid as ever: undone, it is gone.
    run(&mut s, "undo", json!({}));
    assert!(of(&s, "wall").is_empty());
}

// ---- the other roof shapes and the colours of Simple 3D Buildings ----

/// `house` with the text parameters `tags`, as an import leaves them.
fn tagged(s: &mut Session, ring: &[[i32; 2]], tags: &[(&str, &str)]) -> Id {
    let m = mass(s, ring, 9000);
    for (name, value) in tags {
        run(s, "parameter", json!({"name": name, "kind": "text", "categories": ["mass"]}));
        run(s, "modify", json!({"id": m, "params": {*name: value}}));
    }
    m
}

const HOUSE: [[i32; 2]; 4] = [[0, 0], [10000, 0], [10000, 6000], [0, 6000]];

/// How high the roof's underside is over the walls at `p`, mm.
fn rise(s: &Session, p: P2) -> f64 {
    let (_, r) = roof_of(s);
    let base = s.model.elevation(r.level) + r.offset;
    s.model
        .roof_faces(&r)
        .unwrap()
        .iter()
        .filter(|(loops, _)| {
            loops.first().is_some_and(|l| {
                crate::geom::contains(l, p) || crate::geom::ring_edges(l).any(|(a, b)| crate::geom::dist_to_segment(p, a, b) < 0.1)
            })
        })
        .map(|(_, plane)| plane.at(p) - base)
        .fold(f64::MIN, f64::max)
}

fn close(a: f64, b: f64) {
    assert!((a - b).abs() < 1.0, "{a} is not {b}");
}

/// The shell of the 10 m by 6 m house with a roof of `shape`, 3 m tall, and the reply.
fn roofed(shape: &str) -> (Session, Value) {
    let mut s = Session::new();
    let m = house(&mut s);
    let r = run(&mut s, "building_shell", json!({"ids": [m], "shape": shape, "height": 3000}));
    assert_eq!(r["shells"][0]["shape"], shape, "{r}");
    let roof = roof_of(&s).0;
    close(peak(&s, roof), 3000.0);
    (s, r)
}

#[test]
fn a_skillion_falls_the_way_its_direction_says_and_the_walls_rise_to_it() {
    // Down to the east: the west side is the high one.
    let mut s = Session::new();
    let m = tagged(&mut s, &HOUSE, &[("OSM Roof Shape", "skillion"), ("OSM Roof Height", "2000"), ("OSM Roof Direction", "E")]);
    let r = run(&mut s, "building_shell", json!({"ids": [m]}));
    assert_eq!(r["notes"], json!([]), "{r}");
    for (x, z) in [(0.0, 2000.0), (5000.0, 1000.0), (10000.0, 0.0)] {
        close(rise(&s, P2(x, 3000.0)), z);
    }
    assert_eq!(s.model.roof_faces(&roof_of(&s).1).unwrap().len(), 1, "one plane");
    let tops = crate::view3d::tops_at(&s.model, P2(100.0, 3000.0));
    let west = of(&s, "wall").iter().find(|(_, e)| matches!(e, Element::Wall(w) if w.start.0 < 1.0 && w.end.0 < 1.0)).unwrap().0;
    assert!(tops[&west] > 10900.0, "the west wall rises to the roof: {}", tops[&west]);
    // A bearing a little off the walls is the walls'; one well off them is kept.
    for (bearing, level) in [("94", true), ("120", false)] {
        let mut s = Session::new();
        let m = tagged(&mut s, &HOUSE, &[("OSM Roof Shape", "skillion"), ("OSM Roof Height", "2000"), ("OSM Roof Direction", bearing)]);
        run(&mut s, "building_shell", json!({"ids": [m]}));
        assert_eq!((rise(&s, P2(10000.0, 0.0)) - rise(&s, P2(10000.0, 6000.0))).abs() < 1.0, level, "{bearing}");
    }
    // With no direction it falls across the building, and says so.
    let (s, r) = roofed("skillion");
    close(rise(&s, P2(0.0, 3000.0)), 1500.0);
    assert!(r["notes"].to_string().contains("direction"), "{r}");
}

#[test]
fn a_skillion_covers_a_footprint_that_is_no_rectangle() {
    let mut s = Session::new();
    let l = [[0, 0], [10000, 0], [10000, 3000], [3000, 3000], [3000, 10000], [0, 10000]];
    let m = tagged(&mut s, &l, &[("OSM Roof Shape", "skillion"), ("OSM Roof Height", "1000"), ("OSM Roof Direction", "180")]);
    run(&mut s, "building_shell", json!({"ids": [m]}));
    for (p, z) in [(P2(1000.0, 10000.0), 1000.0), (P2(9000.0, 3000.0), 300.0), (P2(9000.0, 0.0), 0.0)] {
        close(rise(&s, p), z);
    }
}

#[test]
fn a_gambrel_a_saltbox_and_a_round_roof_fold_along_the_ridge() {
    // The ridge runs along x at y = 3000; the eaves are the long sides.
    let (s, _) = roofed("gambrel");
    close(rise(&s, P2(5000.0, 0.0)), 0.0);
    close(rise(&s, P2(5000.0, 3000.0)), 3000.0);
    assert!(rise(&s, P2(5000.0, 1000.0)) > 1200.0, "steep first, then shallow");
    assert_eq!(s.model.roof_faces(&roof_of(&s).1).unwrap().len(), 4);
    let (s, _) = roofed("saltbox");
    assert_eq!(s.model.roof_faces(&roof_of(&s).1).unwrap().len(), 2);
    assert!((rise(&s, P2(5000.0, 1500.0)) - rise(&s, P2(5000.0, 4500.0))).abs() > 300.0, "its ridge is off the middle");
    let (s, _) = roofed("round");
    // Half a circle of 3 m: at half the radius it is sqrt(3)/2 of the height, less what a chord loses.
    let z = rise(&s, P2(5000.0, 1500.0));
    assert!((2540.0..2600.0).contains(&z), "{z}");
    // The end walls follow it up to the ridge.
    let tops = crate::view3d::tops_at(&s.model, P2(9900.0, 3000.0));
    let east = of(&s, "wall").iter().find(|(_, e)| matches!(e, Element::Wall(w) if w.start.0 > 9999.0 && w.end.0 > 9999.0)).unwrap().0;
    assert!(tops[&east] > 11900.0, "{}", tops[&east]);
}

#[test]
fn a_half_hipped_roof_is_a_gable_whose_ends_slope_from_half_way_up() {
    let (s, _) = roofed("half-hipped");
    close(rise(&s, P2(0.0, 3000.0)), 1500.0);
    close(rise(&s, P2(5000.0, 3000.0)), 3000.0);
    close(rise(&s, P2(5000.0, 0.0)), 0.0);
}

#[test]
fn a_mansard_is_steep_at_its_foot_on_every_side_whatever_the_footprint() {
    let (s, _) = roofed("mansard");
    for p in [P2(5000.0, 900.0), P2(900.0, 3000.0), P2(9100.0, 3000.0), P2(5000.0, 5100.0)] {
        close(rise(&s, p), 2100.0);
    }
    close(rise(&s, P2(5000.0, 3000.0)), 3000.0);
    let mut s = Session::new();
    let l = mass(&mut s, &[[0, 0], [10000, 0], [10000, 4000], [4000, 4000], [4000, 10000], [0, 10000]], 6000);
    let r = run(&mut s, "building_shell", json!({"ids": [l], "shape": "mansard", "height": 2000}));
    assert_eq!(r["shells"][0]["shape"], "mansard", "{r}");
    close(peak(&s, roof_of(&s).0), 2000.0);
}

#[test]
fn a_dome_and_an_onion_rise_to_a_point_over_the_middle_of_a_round_footprint() {
    let ring: Vec<[i32; 2]> = (0..32)
        .map(|i| {
            let a = f64::from(i) / 32.0 * std::f64::consts::TAU;
            [(4000.0 * a.cos()) as i32, (4000.0 * a.sin()) as i32]
        })
        .collect();
    let mut at = Vec::new();
    for shape in ["dome", "onion"] {
        let mut s = Session::new();
        let m = mass(&mut s, &ring, 6000);
        let r = run(&mut s, "building_shell", json!({"ids": [m], "shape": shape, "height": 4000}));
        assert_eq!(r["shells"][0]["shape"], shape, "{r}");
        close(rise(&s, P2(0.0, 0.0)), 4000.0);
        close(rise(&s, P2(4000.0, 0.0)), 0.0);
        at.push(rise(&s, P2(2000.0, 0.0)));
        assert_eq!(r["notes"].to_string().contains("onion"), shape == "onion", "{r}");
    }
    assert!((3300.0..3465.0).contains(&at[0]) && at[1] < at[0], "a hemisphere, and slimmer: {at:?}");
}

#[test]
fn a_roof_that_cannot_be_folded_is_flat_and_says_why() {
    // A dome over a U, whose middle does not see its corners; and any of them over a piece of a building cut round its courtyard.
    let mut s = Session::new();
    let u = [[0, 0], [9000, 0], [9000, 9000], [8000, 9000], [8000, 1000], [1000, 1000], [1000, 9000], [0, 9000]];
    let m = mass(&mut s, &u, 6000);
    let r = run(&mut s, "building_shell", json!({"ids": [m], "shape": "dome"}));
    assert_eq!(r["shells"][0]["shape"], "flat", "{r}");
    assert!(r["notes"].to_string().contains("dome"), "{r}");
    let mut s = Session::new();
    let m = tagged(&mut s, &HOUSE, &[("OSM Roof Shape", "round"), ("OSM Cut Edges", "1")]);
    let r = run(&mut s, "building_shell", json!({"ids": [m]}));
    assert_eq!(r["shells"][0]["shape"], "flat", "{r}");
    assert!(r["notes"].to_string().contains("courtyard"), "{r}");
    // A height no roof has is cut, not refused.
    let mut s = Session::new();
    let m = house(&mut s);
    let r = run(&mut s, "building_shell", json!({"ids": [m], "shape": "gambrel", "height": 1e9}));
    assert!(r["notes"].to_string().contains("75"), "{r}");
}

#[test]
fn a_folded_roof_follows_its_mass() {
    let (mut s, r) = roofed("gambrel");
    let m = r["shells"][0]["mass"].clone();
    run(&mut s, "modify", json!({"id": m, "boundary": [[500, 0], [10500, 0], [10500, 6000], [500, 6000]]}));
    run(&mut s, "update_by_face", json!({"mass": m}));
    close(rise(&s, P2(10500.0, 3000.0)), 3000.0);
    close(rise(&s, P2(500.0, 0.0)), 0.0);
    // Shorter: what is inside the new outline stays as it was.
    run(&mut s, "modify", json!({"id": m, "boundary": [[500, 0], [8500, 0], [8500, 6000], [500, 6000]]}));
    run(&mut s, "update_by_face", json!({"mass": m}));
    close(rise(&s, P2(8500.0, 3000.0)), 3000.0);
}

/// The material painted on `face` of `e`.
fn painted(e: &Element, face: &str) -> Option<String> {
    let params = match e {
        Element::Wall(w) => &w.params,
        Element::Roof(r) => &r.params,
        _ => return None,
    };
    params.get(crate::paint::KEY)?.get(face)?.as_str().map(str::to_string)
}

#[test]
fn the_colours_of_the_tags_are_painted_on_the_walls_and_the_roof() {
    let mut s = Session::new();
    let m = tagged(&mut s, &HOUSE, &[("OSM Colour", "#C84"), ("OSM Roof Colour", "Dark Red")]);
    let r = run(&mut s, "building_shell", json!({"ids": [m]}));
    assert_eq!(r["painted"], 5, "{r}");
    for (_, e) in of(&s, "wall") {
        assert_eq!(painted(&e, "exterior").as_deref(), Some("OSM #cc8844"));
        assert_eq!(painted(&e, "interior"), None);
    }
    assert_eq!(painted(&of(&s, "roof")[0].1, "top").as_deref(), Some("CSS darkred"));
    assert_eq!(s.model.materials["OSM #cc8844"].color, [0xcc, 0x88, 0x44]);
    assert_eq!(s.model.materials["CSS darkred"].color, [139, 0, 0]);
    // One undo step takes the materials back too.
    run(&mut s, "undo", json!({}));
    assert!(!s.model.materials.contains_key("OSM #cc8844"));
    let r = run(&mut s, "building_shell", json!({"ids": [m], "colours": false}));
    assert_eq!(r["painted"], 0);
    assert!(of(&s, "wall").iter().all(|(_, e)| painted(e, "exterior").is_none()));
}

#[test]
fn a_material_tag_takes_the_librarys_material_of_that_name_and_a_colour_that_is_none_is_a_note() {
    let mut s = Session::new();
    run(&mut s, "material", json!({"name": "Roof Tiles", "color": [150, 60, 40]}));
    let m = tagged(&mut s, &HOUSE, &[("OSM Roof Material", "roof_tiles"), ("OSM Material", "unobtainium"), ("OSM Colour", "#12\u{e9}")]);
    let r = run(&mut s, "building_shell", json!({"ids": [m]}));
    assert_eq!(painted(&of(&s, "roof")[0].1, "top").as_deref(), Some("Roof Tiles"), "{r}");
    assert!(of(&s, "wall").iter().all(|(_, e)| painted(e, "exterior").is_none()));
    assert!(r["notes"].to_string().contains("not a colour"), "{r}");
}

/// A folded roof keeps its folds when its mass is turned, mirrored or scaled and Update to Face takes it there: what lay over a place
/// in the building still lies over it, as high.
#[test]
fn a_folded_roof_goes_with_its_mass_turned_mirrored_and_scaled() {
    type Motion = (&'static str, Value, fn(P2) -> P2);
    let motions: [Motion; 6] = [
        ("rotate", json!({"about": [0, 0], "angle": 90}), |p| P2(-p.1, p.0)),
        ("rotate", json!({"about": [0, 0], "angle": 180}), |p| P2(-p.0, -p.1)),
        ("rotate", json!({"about": [0, 0], "angle": 30}), |p| {
            let (s, c) = 30f64.to_radians().sin_cos();
            P2(p.0 * c - p.1 * s, p.0 * s + p.1 * c)
        }),
        ("mirror", json!({"axis": [[0, 0], [0, 1000]], "copy": false}), |p| P2(-p.0, p.1)),
        ("mirror", json!({"axis": [[0, 0], [1000, 1000]], "copy": false}), |p| P2(p.1, p.0)),
        ("scale_elements", json!({"about": [0, 0], "factor": 1.5}), |p| p * 1.5),
    ];
    let places = [P2(1000.0, 1000.0), P2(5000.0, 2000.0), P2(8700.0, 4900.0), P2(2500.0, 4500.0)];
    for (shape, direction) in [("skillion", "NE"), ("gambrel", ""), ("saltbox", ""), ("mansard", ""), ("dome", "")] {
        for (what, p, to) in &motions {
            let mut s = Session::new();
            let mut tags = vec![("OSM Roof Shape", shape), ("OSM Roof Height", "3000")];
            if !direction.is_empty() {
                tags.push(("OSM Roof Direction", direction));
            }
            let m = tagged(&mut s, &HOUSE, &tags);
            run(&mut s, "building_shell", json!({"ids": [m]}));
            let before = places.map(|q| rise(&s, q));
            let creases = roof_of(&s).1.shape.lines.len();
            let mut p = p.clone();
            p["ids"] = json!([m]);
            run(&mut s, what, p);
            assert_eq!(places.map(|q| rise(&s, q)), before, "{shape}, {what}: the roof stays till it is updated");
            run(&mut s, "update_by_face", json!({}));
            for (q, high) in places.iter().zip(before) {
                let now = rise(&s, to(*q));
                assert!((now - high).abs() < 2.0, "{shape}, {what}: over {q:?} it was {high} and is {now}");
            }
            assert_eq!(roof_of(&s).1.shape.lines.len(), creases, "{shape}, {what}");
            assert_eq!(s.model.check(), Ok(()));
            assert_eq!(run(&mut s, "update_by_face", json!({}))["updated"], json!([]), "{shape}, {what}: once is enough");
        }
    }
}

/// A soffit picked on a folded roof's eave stays on that eave when the mass is mirrored, and goes with it to its mirror image.
#[test]
fn a_soffit_stays_on_its_eave_of_a_folded_roof_whose_mass_is_mirrored() {
    let mut s = Session::new();
    let m = tagged(&mut s, &HOUSE, &[("OSM Roof Shape", "gambrel"), ("OSM Roof Height", "3000")]);
    run(&mut s, "building_shell", json!({"ids": [m]}));
    let (roof, r) = roof_of(&s);
    // The strip along the south eave, 600 wide.
    let south = r.edges().position(|(a, b)| a.1.abs() < 1.0 && b.1.abs() < 1.0).unwrap();
    let line = |a: [f64; 2], b: [f64; 2]| json!({"points": [a, b]});
    let sketch = [
        line([0.0, 0.0], [10000.0, 0.0]),
        line([10000.0, 0.0], [10000.0, 600.0]),
        line([10000.0, 600.0], [0.0, 600.0]),
        line([0.0, 600.0], [0.0, 0.0]),
    ];
    let made = run(&mut s, "soffit", json!({"sketch": sketch, "picked": [{"line": 0, "roof": roof, "edge": south}], "offset": 2500}));
    let id = made["id"].as_u64().or_else(|| made["ids"][0].as_u64()).unwrap();
    let strip = |s: &Session| {
        let Some(Element::Soffit(so)) = s.model.elements.get(id) else { panic!("{made}") };
        let ys = so.boundary.iter().map(|p| p.1);
        (so.locks.len(), ys.clone().fold(f64::INFINITY, f64::min).round(), ys.fold(f64::NEG_INFINITY, f64::max).round())
    };
    assert_eq!(strip(&s), (1, 0.0, 600.0), "{made}");
    // Mirrored about a line along it, south to north: the roof stays till it is updated, and so does its soffit.
    run(&mut s, "mirror", json!({"ids": [m], "axis": [[0, 0], [1000, 0]], "copy": false}));
    assert_eq!(strip(&s), (1, 0.0, 600.0), "mirrored");
    run(&mut s, "undo", json!({}));
    assert_eq!(strip(&s), (1, 0.0, 600.0), "undone");
    // Mirrored west to east, the eave is where it was, and the soffit's lock is still on it once the roof has followed.
    run(&mut s, "mirror", json!({"ids": [m], "axis": [[5000, 0], [5000, 1000]], "copy": false}));
    run(&mut s, "update_by_face", json!({}));
    assert_eq!(strip(&s), (1, 0.0, 600.0), "followed");
    assert_eq!(s.model.check(), Ok(()));
}

#[test]
fn a_folded_roof_mirrored_with_its_mass_is_as_its_mass_has_it() {
    let mut s = Session::new();
    let m = tagged(&mut s, &HOUSE, &[("OSM Roof Shape", "skillion"), ("OSM Roof Height", "2000"), ("OSM Roof Direction", "E")]);
    run(&mut s, "building_shell", json!({"ids": [m]}));
    let (west, east) = (rise(&s, P2(1000.0, 3000.0)), rise(&s, P2(9000.0, 3000.0)));
    assert!(west > east + 1000.0);
    let all: Vec<Id> = s.model.elements.iter().filter(|(_, e)| !matches!(e, Element::Level(_))).map(|(id, _)| *id).collect();
    run(&mut s, "mirror", json!({"ids": all, "axis": [[0, 0], [0, 1000]], "copy": false}));
    run(&mut s, "update_by_face", json!({}));
    assert!((rise(&s, P2(-1000.0, 3000.0)) - west).abs() < 1.0 && (rise(&s, P2(-9000.0, 3000.0)) - east).abs() < 1.0);
}
