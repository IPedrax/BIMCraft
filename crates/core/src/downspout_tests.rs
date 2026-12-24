//! Downspouts: a pipe out of a gutter's trough, back to the wall behind it, down it and out at the foot (`downspout`). It
//! follows its roof, its gutter and its wall, goes when its gutter does, draws in 3D, in plan and in IFC, and is refused where
//! it can't be.

use serde_json::{Value, json};

use crate::engine::Session;
use crate::geom::P2;
use crate::ids::Id;
use crate::model::Element;
use crate::view3d::P3;

fn run(s: &mut Session, id: &str, p: Value) -> Value {
    s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"))
}

fn err(s: &mut Session, id: &str, p: Value) -> String {
    let before = s.model.clone();
    match s.execute(id, &p) {
        Ok(r) => panic!("{id} {p} should have been refused, and did {r}"),
        Err(e) => {
            assert_eq!(*s.model, *before, "a refused {id} changes nothing");
            e
        }
    }
}

fn id_of(v: &Value) -> Id {
    v["id"].as_u64().unwrap() as Id
}

/// An 8 by 6 m house of 200 walls (centred on their lines, the south wall first), under a hip roof on Level 2 whose eaves
/// stand 500 out from the walls' lines, with a 5 in half round all round it.
fn house() -> (Session, Vec<Id>, Id) {
    let mut s = Session::new();
    let r = run(&mut s, "wall", json!({"points": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]], "closed": true, "height": 3000}));
    let walls: Vec<Id> = s.model.elements.iter().filter(|(_, e)| matches!(e, Element::Wall(_))).map(|(id, _)| *id).collect();
    assert_eq!(walls.len(), 4, "{r}");
    let roof = id_of(&run(
        &mut s,
        "roof",
        json!({"boundary": [[-500, -500], [8500, -500], [8500, 6500], [-500, 6500]], "slope": 30, "level": "Level 2"}),
    ));
    run(&mut s, "gutter", json!({"roof": roof, "type": "Half Round 5 in"}));
    (s, walls, roof)
}

fn spout(s: &Session, id: Id) -> &crate::downspout::Downspout {
    let Some(Element::Downspout(d)) = s.model.elements.get(id) else { panic!("no downspout {id}") };
    d
}

fn shape(s: &Session, id: Id) -> crate::downspout::Shape {
    crate::downspout::shape(&s.model, spout(s, id)).unwrap()
}

fn volume(tris: &[[P3; 3]]) -> f64 {
    let v =
        |[a, b, c]: &[P3; 3]| a[0] * (b[1] * c[2] - b[2] * c[1]) + a[1] * (b[2] * c[0] - b[0] * c[2]) + a[2] * (b[0] * c[1] - b[1] * c[0]);
    tris.iter().map(v).sum::<f64>() / 6.0
}

/// How far in y a pipe on the south side reaches at height `z`.
fn reach(s: &Session, id: Id, z: f64) -> (f64, f64) {
    let rings = crate::family::views::plan_cut_outlines(&shape(s, id).tris(), z);
    let ys = rings.iter().flatten().map(|q| q.1);
    ys.fold((f64::MAX, f64::MIN), |(lo, hi), y| (lo.min(y), hi.max(y)))
}

#[test]
fn a_downspout_runs_from_the_trough_back_to_the_wall_and_down_to_the_ground() {
    let (mut s, walls, roof) = house();
    let r = run(&mut s, "downspout", json!({"roof": roof, "at": [2000, -900]}));
    let id = id_of(&r);
    assert_eq!(r["at"], json!([2000.0, -500.0]), "taken onto the eave: {r}");
    assert_eq!(s.model.elements.get(r["wall"].as_u64().unwrap() as Id).map(Element::category), Some("wall"));
    assert!(walls.contains(&(r["wall"].as_u64().unwrap() as Id)));
    // Against the south wall's face (y = -100), a clear 25 off it, 3 in round.
    let (lo, hi) = reach(&s, id, 1200.0);
    assert!((hi - (-125.0)).abs() < 0.5 && (lo - (-125.0 - 76.2)).abs() < 0.5, "{lo} {hi}");
    // Its top is in the trough, past the eave, and its foot turns out on the ground.
    let centre = shape(&s, id).centre();
    let (top, foot) = (centre[0], *centre.last().unwrap());
    assert!(top[1] < -550.0 && top[1] > -500.0 - 140.0, "{top:?}");
    assert!(foot[1] < -200.0, "{foot:?}");
    assert_eq!(r["foot"][0], json!(2000.0));
    let low = shape(&s, id).tris().iter().flatten().map(|p| p[2]).fold(f64::MAX, f64::min);
    assert!(low.abs() < 1.0, "its mouth stands on the ground: {low}");
    // A closed solid, about its section by its length.
    let sh = shape(&s, id);
    let v = volume(&sh.tris());
    assert!(v > 0.0 && (v / (sh.area() * sh.length()) - 1.0).abs() < 0.05, "{v} {}", sh.area() * sh.length());
}

#[test]
fn a_downspout_stands_against_the_wall_farthest_out_and_runs_straight_down_without_one() {
    let (mut s, _, roof) = house();
    // A thicker wall below stands proud of the one above.
    run(&mut s, "wall", json!({"points": [[0, -200], [8000, -200]], "height": 900}));
    let id = id_of(&run(&mut s, "downspout", json!({"roof": roof, "at": [2000, -500]})));
    assert!((reach(&s, id, 1500.0).1 - (-325.0)).abs() < 0.5, "{:?}", reach(&s, id, 1500.0));
    let free = id_of(&run(&mut s, "downspout", json!({"roof": roof, "at": [5000, -500], "wall": null})));
    assert_eq!(spout(&s, free).wall, None);
    let centre = shape(&s, free).centre();
    assert!((reach(&s, free, 1500.0).1 - (centre[0][1] + 38.1)).abs() < 0.5);
}

#[test]
fn a_downspouts_distance_back_is_worked_out_until_it_is_given_and_again_when_it_is_cleared() {
    let (mut s, walls, roof) = house();
    let r = run(&mut s, "downspout", json!({"roof": roof, "at": [2000, -500]}));
    let id = id_of(&r);
    let back = |s: &mut Session| run(s, "elements", json!({"category": "downspout"}))["elements"][0]["back"].as_f64().unwrap();
    // How far back of the outlet the pipe stands over the ground.
    let stands = |s: &Session| {
        let (lo, hi) = reach(s, id, 1500.0);
        (lo + hi) / 2.0 - shape(s, id).centre()[0][1]
    };
    let worked_out = back(&mut s);
    assert!((worked_out - stands(&s)).abs() < 0.5 && worked_out > 200.0, "{worked_out}, {}", stands(&s));
    assert_eq!(r["back"], json!(worked_out));
    assert_eq!(spout(&s, id).back, None, "worked out, not kept");
    // Left alone, it follows the wall.
    run(&mut s, "move", json!({"ids": [walls[0]], "by": [0, 100]}));
    assert!((back(&mut s) - worked_out - 100.0).abs() < 0.5, "{}", back(&mut s));
    run(&mut s, "undo", json!({}));
    // Given, it is kept, whatever the wall does.
    run(&mut s, "modify", json!({"id": id, "back": 150}));
    assert!((stands(&s) - 150.0).abs() < 0.5 && back(&mut s) == 150.0, "{}", stands(&s));
    run(&mut s, "move", json!({"ids": [walls[0]], "by": [0, 100]}));
    assert!((stands(&s) - 150.0).abs() < 0.5);
    // More than the wall leaves: done, and said.
    let r = run(&mut s, "modify", json!({"id": id, "back": 600}));
    assert!((stands(&s) - 600.0).abs() < 0.5);
    assert!(r["downspouts"][0]["note"].as_str().is_some_and(|n| n.contains("into its wall")), "{r}");
    // 0 hangs it straight down; cleared, it goes back to the wall.
    run(&mut s, "modify", json!({"id": id, "back": 0}));
    assert!(stands(&s).abs() < 0.5);
    run(&mut s, "undo", json!({}));
    run(&mut s, "modify", json!({"id": id, "back": null}));
    assert!((back(&mut s) - worked_out - 100.0).abs() < 0.5 && spout(&s, id).back.is_none());
    // Not outward, nor past what it reaches.
    for bad in [-1.0, 3001.0] {
        assert!(err(&mut s, "modify", json!({"id": id, "back": bad})).contains("0 to 3000 mm"));
    }
    run(&mut s, "units", json!({"length": "ft-in"}));
    assert!(err(&mut s, "modify", json!({"id": id, "back": 3001})).contains("9'-10"));
}

/// The farthest any middle of a triangle's side is from the pipe's centre line.
fn strays(shape: &crate::downspout::Shape) -> f64 {
    let line = shape.centre();
    let sub = |a: P3, b: P3| [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    let dot = |a: P3, b: P3| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let off = |p: P3| {
        let to = line.windows(2).map(|w| {
            let (d, v) = (sub(w[1], w[0]), sub(p, w[0]));
            let t = (dot(v, d) / dot(d, d)).clamp(0.0, 1.0);
            let r = sub(v, [d[0] * t, d[1] * t, d[2] * t]);
            dot(r, r).sqrt()
        });
        to.fold(f64::MAX, f64::min)
    };
    shape.tris().iter().flatten().map(|p| off(*p)).fold(0.0, f64::max)
}

#[test]
fn a_downspout_that_goes_back_a_little_bends_without_spikes_or_folds() {
    let (mut s, _, roof) = house();
    run(&mut s, "type", json!({"category": "downspout", "name": "Rect", "round": false, "width": 101.6, "depth": 76.2}));
    for kind in ["Round 3 in", "Rect"] {
        let id =
            id_of(&run(&mut s, "downspout", json!({"roof": roof, "at": [if kind == "Rect" { 5000 } else { 2000 }, -500], "type": kind})));
        let mut d = spout(&s, id).clone();
        for back in 0..=200 {
            d.back = Some(f64::from(back));
            let made = crate::downspout::shape(&s.model, &d).unwrap();
            assert!((made.back - f64::from(back)).abs() <= 1.0, "{kind} {back}: {}", made.back);
            assert!(strays(&made) < 76.2, "{kind} {back}: {}", strays(&made));
            // As much as its section carried along its centre line: nothing folded into itself, nor pulled out.
            let (v, want) = (volume(&made.tris()).abs(), made.area() * made.length());
            assert!((v / want - 1.0).abs() < 0.03, "{kind} {back}: {v} against {want}");
            // Never up, and never sharper than an elbow's piece at a turn.
            let c = made.centre();
            assert!(c.windows(2).all(|w| w[1][2] < w[0][2]), "{kind} {back}");
        }
    }
    // Worked out, from a wall moved in under the gutter.
    for y in [-440, -420, -400, -380, -360, -340, -320, -300] {
        let (mut s, _, roof) = house();
        run(&mut s, "wall", json!({"points": [[0, y], [8000, y]], "height": 2800}));
        let id = id_of(&run(&mut s, "downspout", json!({"roof": roof, "at": [2000, -500]})));
        let made = shape(&s, id);
        assert!(strays(&made) < 76.2, "{y}, {} back: {}", made.back, strays(&made));
    }
}

#[test]
fn a_downspouts_note_is_said_when_it_comes_and_not_after_every_command() {
    let (mut s, _, roof) = house();
    let id = id_of(&run(&mut s, "downspout", json!({"roof": roof, "at": [2000, -500]})));
    let r = run(&mut s, "modify", json!({"id": id, "back": 600}));
    assert!(r["downspouts"][0]["note"].is_string(), "{r}");
    let r = run(&mut s, "modify", json!({"id": roof, "slope": 31}));
    assert!(r["downspouts"].is_null(), "it was so already: {r}");
    let r = run(&mut s, "modify", json!({"id": id, "back": 700}));
    assert!(r["downspouts"][0]["note"].is_string(), "asked for again: {r}");
}

#[test]
fn a_downspout_asked_for_in_a_corners_overhang_stands_before_the_walls_end() {
    // The house's walls end 100 past their lines, at -100 and 8100; the eaves 500 past.
    for (asked, stands) in [(8450.0, 8061.9), (8101.0 + 1.0, 8061.9), (-480.0, -61.9), (8090.0, 8090.0)] {
        let (mut s, walls, roof) = house();
        let r = run(&mut s, "downspout", json!({"roof": roof, "at": [asked, -500]}));
        assert!((r["at"][0].as_f64().unwrap() - stands).abs() < 1.5, "{asked}: {r}");
        assert_eq!(r["wall"], json!(walls[0]), "{r}");
    }
    let (mut s, _, roof) = house();
    // Told to have no wall, it is where it was put.
    let r = run(&mut s, "downspout", json!({"roof": roof, "at": [8450, -500], "wall": null}));
    assert_eq!(r["at"], json!([8450.0, -500.0]));
    // Far past the wall's end, as on a porch, too.
    let porch = id_of(&run(
        &mut s,
        "roof",
        json!({"boundary": [[20000, -500], [28500, -500], [28500, 6500], [20000, 6500]], "slope": 30, "level": "Level 2"}),
    ));
    run(&mut s, "gutter", json!({"roof": porch, "type": "Half Round 5 in"}));
    run(&mut s, "wall", json!({"points": [[24000, 0], [28000, 0]], "height": 3000}));
    let r = run(&mut s, "downspout", json!({"roof": porch, "at": [22000, -500]}));
    assert_eq!((&r["at"], &r["wall"]), (&json!([22000.0, -500.0]), &json!(null)), "{r}");
}

#[test]
fn pointing_at_gutters_and_downspouts_works_no_profile_out_again() {
    let (mut s, _, roof) = house();
    run(&mut s, "wall", json!({"points": [[20000, 0], [21000, 0]], "height": 1000}));
    let m = &s.model;
    let Some(Element::Roof(r)) = m.elements.get(roof) else { panic!("no roof") };
    let r = r.clone();
    let cam = crate::view3d::Scene::new(m).fit(-60.0, 20.0, 800, 600);
    let point = |m: &crate::model::Model| {
        let all = &|_| true;
        let seen = (0..40).filter(|i| crate::downspout::pick(m, &cam, (f64::from(*i) * 20.0, 300.0), 400.0, all).is_some()).count();
        assert!(seen > 0, "a gutter is pointed at");
        assert!(crate::gutter::host_at(m, &cam, (400.0, 300.0), 400.0, all).is_some());
        assert!(crate::downspout::preview(m, roof, P2(2000.0, -500.0), "Round 3 in").is_ok());
        assert!(!crate::gutter::preview(m, roof, &r.gutters[0]).is_empty());
    };
    point(m);
    let before = crate::family::profile::evals();
    point(m);
    assert_eq!(crate::family::profile::evals(), before, "the outlines are kept");
}

#[test]
fn a_worked_out_downspout_says_when_its_wall_leaves_it_no_room() {
    let (mut s, _, roof) = house();
    let id = id_of(&run(&mut s, "downspout", json!({"roof": roof, "at": [2000, -500]})));
    assert_eq!(shape(&s, id).note, None);
    let out = shape(&s, id).centre()[0][1];
    // A wall whose face is 28 mm behind the outlet's middle: the pipe, 38 mm from its middle to its side, is in it.
    run(&mut s, "wall", json!({"points": [[0, out + 128.0], [8000, out + 128.0]], "height": 2600}));
    let id = id_of(&run(&mut s, "downspout", json!({"roof": roof, "at": [5000, -500]})));
    assert!(shape(&s, id).note.is_some_and(|n| n.contains("into its wall")), "{:?}", shape(&s, id).note);
}

#[test]
fn a_downspout_with_no_wall_goes_as_far_back_as_it_is_told() {
    let (mut s, _, roof) = house();
    let r = run(&mut s, "downspout", json!({"roof": roof, "at": [2000, -500], "wall": null}));
    assert_eq!(r["back"], json!(0.0));
    let r = run(&mut s, "downspout", json!({"roof": roof, "at": [5000, -500], "wall": null, "back": 200}));
    let id = id_of(&r);
    let centre = shape(&s, id).centre();
    let (lo, hi) = reach(&s, id, 1500.0);
    assert!(((lo + hi) / 2.0 - centre[0][1] - 200.0).abs() < 0.5 && r["back"] == json!(200.0));
    // No height to go so far back in: straight down, and it says so, the distance kept for when there is.
    let r = run(&mut s, "modify", json!({"id": id, "back": 3000, "offset": 2000}));
    assert!(r["downspouts"][0]["note"].as_str().is_some_and(|n| n.contains("height")), "{r}");
    assert_eq!(spout(&s, id).back, Some(3000.0));
}

#[test]
fn a_downspout_from_a_gutter_on_the_roofs_top_edge_drops_clear_of_the_roof_before_it_turns() {
    let (mut s, _, roof) = house();
    run(&mut s, "gutter_remove", json!({"roof": roof, "gutter": 0}));
    run(&mut s, "gutter", json!({"roof": roof, "type": "Half Round 5 in", "on": "top"}));
    let id = id_of(&run(&mut s, "downspout", json!({"roof": roof, "at": [2000, -900]})));
    let Some(Element::Roof(r)) = s.model.elements.get(roof) else { panic!("no roof") };
    let under = s.model.roof_eave_height(r);
    let made = shape(&s, id);
    assert!(made.centre()[0][2] > under + 100.0, "the gutter hangs well above the underside");
    // Beside the roof's edge, which stands 500 out from the walls' lines, all of the pipe is outside it.
    for z in [under + 100.0, under + 50.0, under + 1.0] {
        assert!(reach(&s, id, z).1 < -500.0, "{z}: {:?}", reach(&s, id, z));
    }
    // And then it goes back to the wall, whose face is 100 out.
    let foot = made.span().0;
    let (near, far) = reach(&s, id, foot + 1000.0);
    assert!(made.note.is_none() && near > -300.0 && far < -100.0, "{near} to {far}");
}

#[test]
fn a_downspout_follows_its_roof_and_its_wall() {
    let (mut s, walls, roof) = house();
    let id = id_of(&run(&mut s, "downspout", json!({"roof": roof, "at": [7500, -500]})));
    let south = s.model.elements.id(spout(&s, id).wall.unwrap()).unwrap();
    assert!(walls.contains(&south));
    // The wall gets thicker about its line: the pipe stays 25 off its face.
    run(&mut s, "type", json!({"category": "wall", "name": "Stone", "thickness": 400}));
    run(&mut s, "modify", json!({"id": south, "type": "Stone"}));
    assert!((reach(&s, id, 1200.0).1 - (-225.0)).abs() < 0.5);
    // The eave gets longer at the end it is nearer to: it keeps its distance from that end.
    run(&mut s, "modify", json!({"id": roof, "boundary": [[-500, -500], [9500, -500], [9500, 6500], [-500, 6500]]}));
    assert_eq!(spout(&s, id).at, P2(8500.0, -500.0));
    // And there no wall is behind it: it runs straight down, and the reply says so.
    assert_eq!(spout(&s, id).wall, None);
    // Past the south wall's line but on its mitred corner, that is behind it.
    let (mut s, _, roof) = house();
    let id = id_of(&run(&mut s, "downspout", json!({"roof": roof, "at": [8080, -500]})));
    assert!(spout(&s, id).wall.is_some());
    // Farther out it would go onto the wall's end, where that one is already.
    let e = err(&mut s, "downspout", json!({"roof": roof, "at": [8300, -500]}));
    assert!(e.contains("already there"), "{e}");
    // The house moved, its downspout with it.
    let (mut s, walls, roof) = house();
    let id = id_of(&run(&mut s, "downspout", json!({"roof": roof, "at": [1000, -500]})));
    let mut all = walls.clone();
    all.push(roof);
    run(&mut s, "move", json!({"ids": all, "by": [300, 200]}));
    assert_eq!(spout(&s, id).at, P2(1300.0, -300.0));
    assert!((reach(&s, id, 1200.0).1 - 75.0).abs() < 0.5);
    all.push(id);
    run(&mut s, "move", json!({"ids": all, "by": [-300, -200]}));
    assert_eq!(spout(&s, id).at, P2(1000.0, -500.0));
}

#[test]
fn a_downspout_slides_along_its_gutter_and_copies() {
    let (mut s, _, roof) = house();
    let id = id_of(&run(&mut s, "downspout", json!({"roof": roof, "at": [2000, -500]})));
    run(&mut s, "move", json!({"ids": [id], "by": [500, 70]}));
    assert_eq!(spout(&s, id).at, P2(2500.0, -500.0));
    run(&mut s, "copy", json!({"ids": [id], "by": [3000, 0]}));
    let all = s.model.rare("downspout");
    assert_eq!(all.len(), 2);
    assert_eq!(spout(&s, *all.iter().find(|x| **x != id).unwrap()).at, P2(5500.0, -500.0));
    // Moved round the corner, it is on the east eave, against the east wall.
    run(&mut s, "modify", json!({"id": id, "at": [8500, 3000]}));
    assert_eq!(spout(&s, id).at, P2(8500.0, 3000.0));
    let foot = shape(&s, id).foot();
    assert!(foot[0] > 8100.0 && (foot[1] - 3000.0).abs() < 1e-6, "{foot:?}");
}

#[test]
fn a_downspout_goes_with_its_gutter_and_runs_straight_when_its_wall_is_deleted() {
    let (mut s, _, roof) = house();
    let id = id_of(&run(&mut s, "downspout", json!({"roof": roof, "at": [2000, -500]})));
    let wall = s.model.elements.id(spout(&s, id).wall.unwrap()).unwrap();
    let r = run(&mut s, "delete", json!({"ids": [wall]}));
    assert_eq!(spout(&s, id).wall, None);
    assert_eq!(r["downspouts"][0]["id"], json!(id), "{r}");
    run(&mut s, "undo", json!({}));
    assert!(spout(&s, id).wall.is_some());
    // Its gutter taken off its eave.
    let r = run(&mut s, "gutter_modify", json!({"roof": roof, "gutter": 0, "edges": [1, 2, 3]}));
    assert!(s.model.elements.get(id).is_none());
    assert!(r["downspouts"][0]["note"].as_str().unwrap().contains("gutter"), "{r}");
    run(&mut s, "undo", json!({}));
    run(&mut s, "delete", json!({"ids": [roof]}));
    assert!(s.model.elements.get(id).is_none(), "it goes with its roof");
}

#[test]
fn a_downspout_copied_with_its_house_is_on_the_copy() {
    let (mut s, walls, roof) = house();
    let id = id_of(&run(&mut s, "downspout", json!({"roof": roof, "at": [2000, -500]})));
    let mut all = walls.clone();
    all.extend([roof, id]);
    let on_the_copy = |s: &mut Session, command: &str, p: Value, at: P2| {
        let r = run(s, command, p);
        let made: Vec<Id> = r["ids"].as_array().unwrap().iter().map(|v| v.as_u64().unwrap() as Id).collect();
        let find = |s: &Session, f: &dyn Fn(&Element) -> bool| *made.iter().find(|id| s.model.elements.get(**id).is_some_and(f)).unwrap();
        let copy = find(s, &|e| matches!(e, Element::Downspout(_)));
        let its_roof = find(s, &|e| matches!(e, Element::Roof(_)));
        assert_eq!(spout(s, copy).roof, s.model.guid(its_roof), "{command}");
        let wall = s.model.elements.id(spout(s, copy).wall.expect("its wall")).unwrap();
        assert!(made.contains(&wall), "{command}: the copy's wall, not the original's");
        assert_eq!(spout(s, copy).at, at, "{command}");
        assert!(r.get("downspouts").is_none(), "{r}");
    };
    on_the_copy(&mut s, "copy", json!({"ids": all, "by": [20000, 0]}), P2(22000.0, -500.0));
    let mirrored = json!({"ids": all, "axis": [[0, -10000], [1000, -10000]], "copy": true});
    on_the_copy(&mut s, "mirror", mirrored, P2(2000.0, -19500.0));
    assert_eq!(spout(&s, id).at, P2(2000.0, -500.0));
}

#[test]
fn a_pinned_downspout_stays_when_its_gutter_goes_and_the_others_go() {
    let (mut s, _, roof) = house();
    let pinned = id_of(&run(&mut s, "downspout", json!({"roof": roof, "at": [2000, -500]})));
    let free = id_of(&run(&mut s, "downspout", json!({"roof": roof, "at": [6000, -500]})));
    run(&mut s, "pin", json!({"ids": [pinned]}));
    let r = run(&mut s, "gutter_remove", json!({"roof": roof, "gutter": 0}));
    assert!(s.model.elements.get(pinned).is_some() && s.model.elements.get(free).is_none(), "{r}");
    let notes = r["downspouts"].as_array().unwrap();
    assert_eq!(notes.len(), 2, "{r}");
    let of = |id: Id| notes.iter().find(|n| n["id"] == json!(id)).unwrap()["note"].as_str().unwrap().to_string();
    assert!(of(pinned).contains("pinned") && of(free).starts_with("deleted"), "{r}");
    // Its gutter back, it drains it again.
    run(&mut s, "gutter", json!({"roof": roof, "type": "Half Round 5 in"}));
    assert!(shape(&s, pinned).length() > 3000.0);
}

#[test]
fn a_downspouts_type_is_round_or_rectangular_with_its_size_and_material() {
    let (mut s, _, roof) = house();
    run(&mut s, "type", json!({"category": "downspout", "name": "Box", "width": 100, "depth": 75, "material": "Concrete"}));
    let id = id_of(&run(&mut s, "downspout", json!({"roof": roof, "at": [2000, -500], "type": "Box"})));
    let (lo, hi) = reach(&s, id, 1200.0);
    assert!((hi - lo - 75.0).abs() < 0.5);
    assert!((shape(&s, id).area() - 7500.0).abs() < 1e-6);
    assert!(err(&mut s, "type", json!({"category": "downspout", "name": "Bad", "width": 0, "round": true})).contains("width"));
    assert!(err(&mut s, "downspout", json!({"roof": roof, "at": [2000, -500], "type": "None"})).contains("Box"));
    run(&mut s, "rename_type", json!({"category": "downspout", "type": "Box", "name": "Leader"}));
    assert_eq!(spout(&s, id).type_name, "Leader");
}

#[test]
fn a_downspout_is_refused_where_it_cant_be() {
    let (mut s, walls, roof) = house();
    assert!(err(&mut s, "downspout", json!({"roof": roof})).contains("`at`"));
    assert!(err(&mut s, "downspout", json!({"roof": walls[0], "at": [0, 0]})).contains("roof"));
    assert!(err(&mut s, "downspout", json!({"roof": roof, "at": [2000, -500], "offset": 2900})).contains("foot"));
    // Where one is already, less than their width along.
    run(&mut s, "downspout", json!({"roof": roof, "at": [5000, -500]}));
    assert!(err(&mut s, "downspout", json!({"roof": roof, "at": [5000, -500]})).contains("already there"));
    assert!(err(&mut s, "downspout", json!({"roof": roof, "at": [5070, -500]})).contains("already there"));
    run(&mut s, "downspout", json!({"roof": roof, "at": [5080, -500]}));
    run(&mut s, "gutter_remove", json!({"roof": roof, "gutter": 0}));
    assert!(err(&mut s, "downspout", json!({"roof": roof, "at": [2000, -500]})).contains("gutter"));
}

#[test]
fn a_downspout_draws_in_3d_in_plan_and_in_ifc_is_scheduled_and_reads_again() {
    let (mut s, _, roof) = house();
    let before = crate::view3d::solids(&s.model).len();
    let id = id_of(&run(&mut s, "downspout", json!({"roof": roof, "at": [2000, -500], "mark": "DS-1"})));
    assert_eq!(crate::view3d::solids(&s.model).len(), before + 1, "one mesh");
    // The plan of Level 1 cuts it by the south wall.
    let level = s.model.levels()[0].0;
    let view = crate::render::View { angle: 0.0, scale: 0.2, cx: 2000.0, cy: 0.0, width: 1600, height: 1200 };
    let plan = crate::render::draw(&s.model, level, view);
    assert!(plan.owners.contains(&Some(id)), "its cut outline");
    let ifc = crate::ifc::export(&s.model);
    let pipe = ifc.lines().find(|l| l.contains("IFCPIPESEGMENT(")).expect("a pipe segment");
    assert!(pipe.contains("'Downspout'") && pipe.contains(&format!("'{id}'")), "{pipe}");
    let r = run(&mut s, "schedule", json!({"name": "Downspouts", "category": "downspout", "fields": ["Type", "Mark", "Length"]}));
    assert!(r.to_string().contains("DS-1") && r.to_string().contains("Round 3 in"), "{r}");
    let text = s.model.to_json().unwrap();
    let (back, left_out) = crate::model::Model::read(&text).unwrap();
    assert!(left_out.is_empty(), "{left_out:?}");
    assert_eq!(back.elements.get(id), s.model.elements.get(id));
    assert_eq!(back.types.downspout, s.model.types.downspout);
}

#[test]
fn the_downspout_tool_picks_the_place_on_the_gutter_under_the_cursor() {
    let (mut s, _, roof) = house();
    let at = P2(2345.0, -500.0);
    let line = crate::downspout::preview(&s.model, roof, at, "Round 3 in").unwrap();
    for lens in [None, Some(50.0)] {
        let cam = crate::view3d::Camera { lens, ..crate::view3d::Scene::new(&s.model).fit(-60.0, 20.0, 1200, 800) };
        let px = cam.project(line[0]);
        let (id, found) = crate::downspout::pick(&s.model, &cam, (px.0, px.1 + 3.0), 14.0, &|_| true).expect("the gutter picked");
        assert_eq!(id, roof);
        assert!(found.dist(at) < 60.0, "{lens:?}: {found:?}");
        assert!(crate::downspout::pick(&s.model, &cam, (px.0, px.1 + 200.0), 14.0, &|_| true).is_none());
    }
    // At the corner: a little along one eave or the other, not on the point both share.
    let cam = crate::view3d::Scene::new(&s.model).fit(-60.0, 20.0, 1200, 800);
    let end = crate::downspout::preview(&s.model, roof, P2(8500.0, -500.0), "Round 3 in").unwrap()[0];
    let px = cam.project(end);
    let (_, found) = crate::downspout::pick(&s.model, &cam, (px.0, px.1), 14.0, &|_| true).expect("a gutter picked");
    assert!(found.dist(P2(8500.0, -500.0)) > 49.0, "{found:?}");
    // A project from before downspouts has no type yet: the line is the one its first will have.
    let mut old = (*s.model).clone();
    old.types.downspout.clear();
    assert_eq!(crate::downspout::preview(&old, roof, at, crate::downspout::DEFAULT_TYPE).unwrap(), line);
    run(&mut s, "gutter_remove", json!({"roof": roof, "gutter": 0}));
    assert!(crate::downspout::preview(&s.model, roof, at, "Round 3 in").is_err());
}

#[test]
fn a_material_renamed_is_renamed_on_the_gutters_and_downspouts_made_of_it() {
    let mut s = Session::new();
    run(&mut s, "material", json!({"name": "Zinc", "color": [150, 155, 160]}));
    run(&mut s, "type", json!({"category": "gutter", "name": "Half Round 5 in", "material": "Zinc"}));
    run(&mut s, "type", json!({"category": "downspout", "name": "Round 3 in", "material": "Zinc"}));
    run(&mut s, "material", json!({"name": "Zinc", "rename": "Weathered Zinc"}));
    let t = &s.model.types;
    assert_eq!(t.gutter["Half Round 5 in"].material, "Weathered Zinc");
    assert_eq!(t.gutter["K-Style 5 in"].material, "Copper", "the others kept");
    assert_eq!(t.downspout["Round 3 in"].material, "Weathered Zinc");
}

#[test]
fn gutter_starters_gives_a_project_without_them_the_starter_gutters_and_keeps_what_it_has() {
    // A project from before the starters: neither the types nor their profiles, nor copper.
    let bare = || {
        let mut m = crate::model::Model::new("x");
        m.types.gutter.clear();
        m.types.downspout.clear();
        for name in ["Half Round Gutter", "K-Style Gutter"] {
            m.families.remove(name).expect(name);
        }
        m.sync_library();
        let mut s = Session::new();
        s.reset(m, None);
        s
    };
    let all = ["Half Round 5 in", "Half Round 6 in", "K-Style 5 in", "K-Style 6 in"];
    let mut s = bare();
    let before = s.history().len();
    assert_eq!(run(&mut s, "gutter_starters", json!({})), json!({"types": all}));
    assert_eq!(s.history().len(), before + 1, "one step to undo");
    assert_eq!(s.model.types.gutter, crate::model::Model::new("x").types.gutter);
    assert_eq!(run(&mut s, "gutter_starters", json!({})), json!({"types": []}), "nothing missing");
    // A type of the project's own by one of the names stays as it is.
    let mut own = (*s.model).clone();
    own.types.gutter.retain(|name, _| name == "K-Style 5 in");
    own.types.gutter.values_mut().for_each(|t| t.profile_type = "6 in".into());
    let mut s = Session::new();
    s.reset(own, None);
    assert_eq!(run(&mut s, "gutter_starters", json!({})), json!({"types": ["Half Round 5 in", "Half Round 6 in", "K-Style 6 in"]}));
    assert_eq!(s.model.types.gutter["K-Style 5 in"].profile_type, "6 in");
    // A family of the project's by a shape's name that isn't one is never taken for it.
    let mut s = bare();
    run(
        &mut s,
        "family",
        json!({"name": "K-Style Gutter", "category": "furniture", "types": {"A": {}},
               "forms": [{"profile": [[0, 0], [100, 0], [100, 100], [0, 100]], "from": 0, "to": 100}]}),
    );
    assert!(err(&mut s, "gutter_starters", json!({})).contains("K-Style Gutter"));
    assert!(err(&mut s, "gutter_starters", json!({"x": 1})).contains('x'));
}

#[test]
fn a_downspout_lets_go_of_a_wall_that_a_lock_takes_away_in_the_same_command() {
    let (mut s, walls, roof) = house();
    let id = id_of(&run(&mut s, "downspout", json!({"roof": roof, "at": [2000, -500]})));
    let south = s.model.elements.id(spout(&s, id).wall.unwrap()).unwrap();
    assert!(walls.contains(&south));
    let garden = run(&mut s, "wall", json!({"points": [[0, -4000], [8000, -4000]], "height": 1000}))["ids"][0].clone();
    let d = id_of(&run(&mut s, "dimension", json!({"refs": [{"id": garden}, {"id": south}], "at": [4000, -2000]})));
    run(&mut s, "dimension_constraint", json!({"id": d, "locked": [0]}));
    // The wall held to the garden's comes out past the eave: the pipe has nothing behind it now, and the reply says so.
    let r = run(&mut s, "move", json!({"ids": [garden], "by": [0, -1500]}));
    let Some(Element::Wall(w)) = s.model.elements.get(south) else { panic!("no wall") };
    assert_eq!(w.start.1, -1500.0, "the lock moved it");
    assert_eq!(spout(&s, id).wall, None);
    assert!(r["downspouts"][0]["note"].as_str().is_some_and(|n| n.contains("no longer behind it")), "{r}");
}
