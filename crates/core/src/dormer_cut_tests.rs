//! Dormer cuts: a main roof opened under a dormer of ordinary walls and an ordinary roof, up to the face of each wall picked and
//! the lines the two roofs meet in, out through its eave for a wall dormer, following what it is made of.

use serde_json::{Value, json};

use crate::dormer_cut::pick::{Aim, How, Picking};
use crate::dormer_cut::{Along, DormerCut, SOLVED, solve};
use crate::engine::Session;
use crate::geom::{self, P2};
use crate::ids::Id;
use crate::model::{Element, Roof};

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

fn id(v: Value) -> Id {
    v["id"].as_u64().or_else(|| v["ids"][0].as_u64()).unwrap_or_else(|| panic!("no id in {v}"))
}

/// A main roof 12 m by 8 m, 45°, its ridge along x and its south eave (edge 0) at 3 m, its underside at `3000 + y` and its top
/// 424 mm over that; and on its south slope a dormer: a front wall across it at y = `front`, a cheek each side back from it at
/// x = 5000 and 7000, all 200 thick, and a 30° gable roof over them, its eaves' underside at 5 m, overhanging them by 300.
struct House {
    s: Session,
    main: Id,
    dormer: Id,
    front: Id,
    west: Id,
    east: Id,
}

fn house_at(front: f64) -> House {
    let mut s = Session::new();
    let main = id(run(
        &mut s,
        "roof",
        json!({"level": "Level 2", "boundary": [[0, 0], [12000, 0], [12000, 8000], [0, 8000]], "slope": 45, "gables": [1, 3]}),
    ));
    let dormer = id(run(
        &mut s,
        "roof",
        json!({"level": "Level 2", "boundary": [[4700, front - 300.0], [7300, front - 300.0], [7300, 5000], [4700, 5000]], "slope": 30,
               "gables": [0, 2], "offset": 2000}),
    ));
    let mut wall = |a: [f64; 2], b: [f64; 2]| id(run(&mut s, "wall", json!({"points": [a, b], "level": "Level 2", "height": 3000})));
    let front_wall = wall([5000.0, front], [7000.0, front]);
    let east = wall([7000.0, front], [7000.0, 3000.0]);
    let west = wall([5000.0, 3000.0], [5000.0, front]);
    House { s, main, dormer, front: front_wall, west, east }
}

fn house() -> House {
    house_at(1000.0)
}

impl House {
    fn walls(&self, face: &str) -> Value {
        json!([self.front, self.west, self.east].map(|w| json!({"wall": w, "face": face})))
    }

    fn cut(&mut self, face: &str) -> Id {
        let walls = self.walls(face);
        id(run(&mut self.s, "dormer_cut", json!({"roof": self.main, "dormer": self.dormer, "walls": walls})))
    }

    fn roof(&self, id: Id) -> &Roof {
        let Some(Element::Roof(r)) = self.s.model.elements.get(id) else { panic!("{id} is a roof") };
        r
    }

    fn hole(&self, id: Id) -> &DormerCut {
        let Some(Element::DormerCut(c)) = self.s.model.elements.get(id) else { panic!("{id} is a dormer cut") };
        c
    }

    /// Whether the main roof is over (`x`, `y`).
    fn covers(&self, x: f64, y: f64) -> bool {
        crate::view3d::tops_at(&self.s.model, P2(x, y)).contains_key(&self.main)
    }
}

fn area(c: &DormerCut) -> f64 {
    c.outline.iter().map(|r| geom::area(r).abs()).sum()
}

fn extent(c: &DormerCut) -> [f64; 4] {
    geom::ring_box(&c.outline.concat(), 0.0)
}

fn close(a: [f64; 4], b: [f64; 4]) -> bool {
    a.iter().zip(b).all(|(a, b)| (a - b).abs() < 0.5)
}

/// Where the dormer's underside comes down onto the main roof's top, `x` mm from the ridge line of the dormer.
fn meets(x: f64) -> f64 {
    5000.0 + (1300.0 - x.abs()) * 30f64.to_radians().tan() - 3000.0 - 300.0 * 2f64.sqrt()
}

#[test]
fn a_dormer_cut_joins_the_dormer_to_a_wing_that_already_joins_another_roof() {
    let mut h = house();
    let upper = id(run(
        &mut h.s,
        "roof",
        json!({"level":"Level 2","boundary":[[0,6000],[12000,6000],[12000,14000],[0,14000]],"slope":45,"gables":[1,3]}),
    ));
    run(&mut h.s, "modify", json!({"id":h.main,"join":upper}));
    h.cut("inside");
    assert!(!h.covers(6000., 1500.));
    assert!(h.covers(5050., 1500.));
    assert_eq!(h.roof(h.dormer).join, h.s.model.elements.guid(h.main));
    assert_eq!(h.roof(h.main).join, h.s.model.elements.guid(upper));
}

#[test]
fn a_main_roof_opens_inside_the_faces_picked_up_to_where_the_dormers_roof_meets_it() {
    let mut h = house();
    assert!(h.covers(6000.0, 1500.0), "closed before");
    let cut = h.cut("inside");
    // The inside faces: x 5100 to 6900, from y 1100 up to the V the two roofs meet in.
    let c = h.hole(cut).clone();
    assert_eq!(c.outline.len(), 1, "{c:?}");
    assert_eq!(c.outline[0].len(), 5, "the front, the cheeks and the two lines of the V: {c:?}");
    assert!(close(extent(&c), [5100.0, 1100.0, 6900.0, meets(0.0)]), "{:?}", extent(&c));
    let whole = 1800.0 * ((meets(900.0) + meets(0.0)) / 2.0 - 1100.0);
    assert!((area(&c) - whole).abs() < 10.0, "{} of {whole}", area(&c));
    // Open in 3D inside the walls, whole under them and past the V.
    assert_eq!([(6000.0, 1500.0), (5150.0, 1200.0), (6000.0, meets(0.0) - 20.0)].map(|(x, y)| h.covers(x, y)), [false; 3]);
    assert_eq!([(5050.0, 1500.0), (6000.0, 1050.0), (6000.0, meets(0.0) + 20.0), (2000.0, 1500.0)].map(|(x, y)| h.covers(x, y)), [true; 4]);
    // The dormer's roof runs into the main roof.
    assert_eq!(h.roof(h.dormer).join, h.s.model.elements.guid(h.main));
    // Its sides: a wall each, and the lines the roofs meet in.
    let sides = solve(&h.s.model, &c).unwrap().sides;
    let count = |f: fn(&Along) -> bool| sides.iter().filter(|(_, _, a)| f(a)).count();
    assert_eq!((count(|a| matches!(a, Along::Wall(_))), count(|a| *a == Along::Meeting), sides.len()), (3, 2, 5), "{sides:?}");
}

#[test]
fn each_wall_stops_the_roof_at_the_face_and_offset_it_was_picked_with() {
    let mut h = house();
    let cut = h.cut("outside");
    assert!(close(extent(h.hole(cut)), [4900.0, 900.0, 7100.0, meets(0.0)]), "{:?}", extent(h.hole(cut)));
    // Each wall its own: the front at its outside, one cheek inside and 50 past its face, into the dormer.
    let walls = json!([{"wall": h.front, "face": "outside"}, {"wall": h.west, "offset": 50}, {"wall": h.east, "face": "inside"}]);
    run(&mut h.s, "dormer_cut", json!({"id": cut, "walls": walls}));
    assert!(close(extent(h.hole(cut)), [5150.0, 900.0, 6900.0, meets(0.0)]), "{:?}", extent(h.hole(cut)));
    // The stud face of a layered wall.
    run(
        &mut h.s,
        "type",
        json!({"category": "wall", "name": "Framed", "layers": [{"material": "Brick", "thickness": 90, "function": "finish"},
               {"material": "Wood", "thickness": 140, "function": "structure"}, {"material": "Brick", "thickness": 13, "function": "finish"}]}),
    );
    run(&mut h.s, "modify", json!({"ids": [h.front, h.west, h.east], "type": "Framed"}));
    let finish = extent(h.hole(cut));
    let walls = json!([h.front, h.west, h.east].map(|w| json!({"wall": w, "core": true})));
    run(&mut h.s, "dormer_cut", json!({"id": cut, "walls": walls}));
    let core = extent(h.hole(cut));
    assert!(core[0] < finish[0] && (core[2] - core[0]) > 1700.0, "{core:?} {finish:?}");
}

#[test]
fn the_hole_follows_its_walls_and_both_roofs() {
    let mut h = house();
    let cut = h.cut("inside");
    run(&mut h.s, "move", json!({"ids": [h.front], "by": [0, -200]}));
    assert!((extent(h.hole(cut))[1] - 900.0).abs() < 0.5);
    assert!(!h.covers(6000.0, 950.0));
    // A wall flipped keeps the face picked, which is now the other way out.
    // The dormer's roof steeper: the V runs further up.
    let was = extent(h.hole(cut))[3];
    run(&mut h.s, "modify", json!({"id": h.dormer, "slope": 40}));
    assert!(extent(h.hole(cut))[3] > was + 100.0);
    // The main roof higher: its V comes back down.
    let was = extent(h.hole(cut))[3];
    run(&mut h.s, "modify", json!({"id": h.main, "offset": 300}));
    assert!((extent(h.hole(cut))[3] - (was - 300.0)).abs() < 1.0);
    // A thicker wall: its inside face comes in.
    let was = extent(h.hole(cut))[0];
    run(&mut h.s, "type", json!({"category": "wall", "name": "Thick", "thickness": 300}));
    run(&mut h.s, "modify", json!({"id": h.west, "type": "Thick"}));
    assert!((extent(h.hole(cut))[0] - (was + 50.0)).abs() < 0.5);
    // The whole house moved, the hole with it, and back by undo.
    let was = extent(h.hole(cut));
    run(&mut h.s, "move", json!({"ids": [h.main, h.dormer, h.front, h.west, h.east], "by": [1000, 500]}));
    assert!(close(extent(h.hole(cut)), [was[0] + 1000.0, was[1] + 500.0, was[2] + 1000.0, was[3] + 500.0]));
    run(&mut h.s, "undo", json!({}));
    assert!(close(extent(h.hole(cut)), was));
    // A level raised takes them all.
    run(&mut h.s, "undo", json!({}));
}

#[test]
fn an_edit_that_leaves_nothing_to_cut_is_refused_and_says_what_stops_it() {
    let mut h = house();
    let cut = h.cut("inside");
    let e = err(&mut h.s, "move", json!({"ids": [h.dormer], "by": [0, 0, 5000]}));
    assert!(e.contains(&format!("dormer cut {cut}")) && e.contains("stands clear"), "{e}");
    let e = err(&mut h.s, "move", json!({"ids": [h.dormer], "by": [0, 0, -4000]}));
    assert!(e.contains("under its top"), "{e}");
    let e = err(&mut h.s, "move", json!({"ids": [h.front, h.west, h.east], "by": [0, 3000]}));
    assert!(e.contains("closes the hole off") && e.contains(&format!("wall {}", h.front)), "{e}");
    // Deleted first, the change goes through.
    run(&mut h.s, "delete", json!({"ids": [cut]}));
    run(&mut h.s, "move", json!({"ids": [h.dormer], "by": [0, 0, 5000]}));
}

#[test]
fn deleting_the_cut_closes_the_roof_and_deleting_what_it_is_made_of_deletes_it() {
    let mut h = house();
    let cut = h.cut("inside");
    run(&mut h.s, "delete", json!({"ids": [cut]}));
    assert!(h.covers(6000.0, 1500.0) && h.roof(h.main).dormer_cuts.is_empty());
    run(&mut h.s, "undo", json!({}));
    assert!(!h.covers(6000.0, 1500.0));
    // One wall of several: the cut keeps the rest and loses that side, out under the dormer roof's overhang.
    run(&mut h.s, "delete", json!({"ids": [h.west]}));
    assert_eq!(h.hole(cut).walls.len(), 2);
    assert!((extent(h.hole(cut))[0] - 4700.0).abs() < 0.5, "{:?}", extent(h.hole(cut)));
    run(&mut h.s, "undo", json!({}));
    // Every wall, or either roof.
    for ids in [vec![h.front, h.west, h.east], vec![h.dormer]] {
        let gone = run(&mut h.s, "delete", json!({"ids": ids}));
        assert!(gone["deleted"].as_array().unwrap().contains(&json!(cut)), "{gone}");
        assert!(h.covers(6000.0, 1500.0));
        run(&mut h.s, "undo", json!({}));
    }
    run(&mut h.s, "delete", json!({"ids": [h.main]}));
    assert!(h.s.model.elements.get(cut).is_none());
}

#[test]
fn a_dormer_copied_along_the_roof_brings_a_cut_of_its_own() {
    let mut h = house();
    let cut = h.cut("inside");
    let ids = json!([h.dormer, h.front, h.west, h.east]);
    let made = run(&mut h.s, "copy", json!({"ids": ids, "by": [3000, 0]}));
    assert_eq!(made["ids"].as_array().unwrap().len(), 5, "{made}");
    assert!(!h.covers(6000.0, 1500.0) && !h.covers(9000.0, 1500.0) && h.covers(7500.0, 1500.0));
    assert_eq!(crate::dormer_cut::cuts_of(&h.s.model, h.s.model.guid(h.main)).len(), 2);
    // Mirrored, too, onto the other slope.
    run(&mut h.s, "undo", json!({}));
    run(&mut h.s, "mirror", json!({"ids": ids, "axis": [[0, 4000], [12000, 4000]], "copy": true}));
    assert!(!h.covers(6000.0, 6500.0) && !h.covers(6000.0, 1500.0) && h.covers(6000.0, 4000.0));
    run(&mut h.s, "undo", json!({}));
    // Copied off the roof there is nothing to open: the dormer is copied without a cut.
    run(&mut h.s, "copy", json!({"ids": ids, "by": [30000, 0]}));
    assert_eq!(crate::dormer_cut::cuts_of(&h.s.model, h.s.model.guid(h.main)).len(), 1);
    // The cut goes only with its dormer.
    assert!(err(&mut h.s, "copy", json!({"ids": [cut], "by": [3000, 0]})).contains("copied with its dormer"));
    // The whole house copied: the copy's dormer cuts the copy's roof.
    let made = run(&mut h.s, "copy", json!({"ids": [h.main, h.dormer, h.front, h.west, h.east], "by": [0, 20000]}));
    let copies: Vec<Id> = made["ids"].as_array().unwrap().iter().filter_map(Value::as_u64).collect();
    let cuts: Vec<&DormerCut> = copies
        .iter()
        .filter_map(|id| match h.s.model.elements.get(*id) {
            Some(Element::DormerCut(c)) => Some(c),
            _ => None,
        })
        .collect();
    assert!(
        cuts.len() == 1
            && cuts[0].roof != h.s.model.guid(h.main)
            && cuts[0].walls.iter().all(|w| copies.contains(&h.s.model.elements.id(w.wall).unwrap()))
    );
}

#[test]
fn two_dormers_that_touch_make_one_hole() {
    let mut h = house();
    h.cut("outside");
    let ids = json!([h.dormer, h.front, h.west, h.east]);
    run(&mut h.s, "copy", json!({"ids": ids, "by": [2100, 0]}));
    assert_eq!(h.roof(h.main).dormer_cuts.len(), 1, "{:?}", h.roof(h.main).dormer_cuts);
    assert!(!h.covers(6000.0, 1500.0) && !h.covers(7050.0, 1000.0) && !h.covers(8000.0, 1500.0) && h.covers(10000.0, 1500.0));
}

#[test]
fn nothing_is_worked_out_again_by_a_view_or_an_edit_elsewhere() {
    let mut h = house();
    h.cut("inside");
    let far = id(run(&mut h.s, "wall", json!({"points": [[20000, 0], [24000, 0]]})));
    let before = SOLVED.with(std::cell::Cell::get);
    run(&mut h.s, "move", json!({"ids": [far], "by": [100, 0]}));
    run(&mut h.s, "text", json!({"at": [0, 0], "text": "A note"}));
    let scene = crate::view3d::Scene::new(&h.s.model);
    let _ = scene.shown(&crate::graphics::Look::of_3d(&h.s.model));
    for azimuth in [10, 100] {
        run(&mut h.s, "render", json!({"view": "{3D}", "azimuth": azimuth, "width": 64, "height": 64}));
    }
    assert_eq!(SOLVED.with(std::cell::Cell::get), before);
    run(&mut h.s, "move", json!({"ids": [h.front], "by": [0, 100]}));
    assert_eq!(SOLVED.with(std::cell::Cell::get), before + 1, "the edit of its wall works it out once");
}

#[test]
fn a_cut_open_on_a_side_is_refused_saying_which() {
    let mut h = house();
    let p = json!({"roof": h.main, "dormer": h.dormer, "walls": [h.front, h.west]});
    let e = err(&mut h.s, "dormer_cut", p);
    assert!(e.contains("still open") && e.contains(&format!("the edge of roof {}", h.dormer)), "{e}");
    assert!(err(&mut h.s, "dormer_cut", json!({"roof": h.main, "dormer": h.dormer, "walls": []})).contains("one wall or more"));
    assert!(err(&mut h.s, "dormer_cut", json!({"roof": h.main, "dormer": h.main, "walls": [h.front]})).contains("two roofs"));
    let twice = json!({"roof": h.main, "dormer": h.dormer, "walls": [h.front, h.front]});
    assert!(err(&mut h.s, "dormer_cut", twice).contains("picked twice"));
    let far = json!({"roof": h.main, "dormer": h.dormer, "walls": [h.front, h.west, h.east], "edges": [0]});
    assert!(err(&mut h.s, "dormer_cut", far).contains("doesn't reach edge 0"));
}

/// A wall dormer: its front wall stands at the house wall, y = 500, the main eave overhanging it to y = 0 and the dormer's roof
/// overhanging less, to y = 200.
fn wall_dormer() -> House {
    house_at(500.0)
}

#[test]
fn a_wall_dormer_cuts_out_through_the_eave_and_notches_it() {
    let mut h = wall_dormer();
    let p = |edges: Value| json!({"roof": h.main, "dormer": h.dormer, "walls": [{"wall": h.west, "face": "outside"}, {"wall": h.east, "face": "outside"}], "edges": edges});
    let (open, notch, short) = (p(json!([])), p(json!([0])), p(json!([{"edge": 0, "offset": 150}])));
    assert!(err(&mut h.s, "dormer_cut", open).contains("still open"));
    let cut = id(run(&mut h.s, "dormer_cut", notch));
    // Out past the dormer roof's own edge to the eave, between the cheeks' outside faces.
    assert!(close(extent(h.hole(cut)), [4900.0, 0.0, 7100.0, meets(0.0)]), "{:?}", extent(h.hole(cut)));
    assert_eq!([(6000.0, 5.0), (6000.0, 100.0), (5000.0, 300.0)].map(|(x, y)| h.covers(x, y)), [false; 3]);
    assert_eq!([(4850.0, 5.0), (7150.0, 100.0)].map(|(x, y)| h.covers(x, y)), [true; 2]);
    // No sliver of roof along the eave.
    let pieces = h.s.model.roof_pieces(h.roof(h.main)).unwrap();
    assert!(pieces.iter().all(|(r, _)| !geom::contains(r, P2(6000.0, 0.01))));
    // Short of the eave by an offset, a strip of roof along it.
    let mut again = short;
    again["id"] = json!(cut);
    run(&mut h.s, "dormer_cut", again);
    assert!(h.covers(6000.0, 100.0) && !h.covers(6000.0, 160.0));
}

#[test]
fn a_fascia_stops_each_side_of_a_wall_dormer() {
    let mut h = wall_dormer();
    run(
        &mut h.s,
        "family",
        json!({"name": "Board", "category": "profile", "types": {"A": {}},
               "profile": [{"start": [0, 0], "end": [0, -200]}, {"start": [0, -200], "end": [20, -200]},
                           {"start": [20, -200], "end": [20, 0]}, {"start": [20, 0], "end": [0, 0]}]}),
    );
    run(&mut h.s, "type", json!({"category": "fascia", "name": "Board", "profile": "Board", "profile_type": "A"}));
    run(&mut h.s, "fascia", json!({"roof": h.main, "type": "Board", "edges": [0]}));
    assert!((crate::fascia::length(&h.s.model, h.main, 0) - 12000.0).abs() < 1.0);
    let walls = json!([{"wall": h.west, "face": "outside"}, {"wall": h.east, "face": "outside"}]);
    let cut = id(run(&mut h.s, "dormer_cut", json!({"roof": h.main, "dormer": h.dormer, "walls": walls, "edges": [0]})));
    assert!((crate::fascia::length(&h.s.model, h.main, 0) - 9800.0).abs() < 1.0, "{}", crate::fascia::length(&h.s.model, h.main, 0));
    let built = crate::fascia::built(&h.s.model, h.main);
    assert_eq!(built.len(), 2, "one each side");
    run(&mut h.s, "delete", json!({"ids": [cut]}));
    assert_eq!(crate::fascia::built(&h.s.model, h.main).len(), 1);
}

#[test]
fn a_gutter_stops_each_side_of_a_wall_dormer_and_its_downspout_moves_off_the_notch() {
    let mut h = wall_dormer();
    run(&mut h.s, "gutter", json!({"roof": h.main, "type": "Half Round 5 in", "edges": [0]}));
    assert!((crate::gutter::length(&h.s.model, h.main, 0) - 12000.0).abs() < 1.0);
    let whole = crate::gutter::triangles(&h.s.model, h.main);
    let spout = id(run(&mut h.s, "downspout", json!({"roof": h.main, "at": [5500, 0]})));
    let walls = json!([{"wall": h.west, "face": "outside"}, {"wall": h.east, "face": "outside"}]);
    let cut = id(run(&mut h.s, "dormer_cut", json!({"roof": h.main, "dormer": h.dormer, "walls": walls, "edges": [0]})));
    assert!((crate::gutter::length(&h.s.model, h.main, 0) - 9800.0).abs() < 1.0, "{}", crate::gutter::length(&h.s.model, h.main, 0));
    let built = crate::gutter::built(&h.s.model, h.main);
    assert_eq!(built.len(), 2, "one each side");
    // Each piece is closed by an end cap at both its ends, those at the notch too.
    assert!(built.iter().all(|b| b.tris.len() == whole), "{whole}");
    let (west, east) = (built[0].footprint.clone(), built[1].footprint.clone());
    assert!(west.iter().chain(&east).all(|p| p.0 <= 4900.5 || p.0 >= 7099.5), "{west:?} {east:?}");
    // The pipe hung where the dormer now stands goes to the end of the gutter nearest it.
    let Some(Element::Downspout(d)) = h.s.model.elements.get(spout) else { panic!("the downspout stays") };
    let top = crate::downspout::shape(&h.s.model, d).unwrap().centre()[0];
    assert!((top[0] - 4840.0).abs() < 1.0, "clear of the end cap: {top:?}");
    run(&mut h.s, "delete", json!({"ids": [cut]}));
    assert_eq!(crate::gutter::built(&h.s.model, h.main).len(), 1);
}

#[test]
fn other_dormers_shed_and_curved_fronts_and_one_wall() {
    // A shed dormer: a flat line across the top.
    let mut h = house();
    run(&mut h.s, "delete", json!({"ids": [h.dormer]}));
    h.dormer = id(run(
        &mut h.s,
        "roof",
        json!({"level": "Level 2", "boundary": [[4700, 700], [7300, 700], [7300, 5000], [4700, 5000]], "slope": 10, "gables": [1, 2, 3], "offset": 2000}),
    ));
    let cut = h.cut("inside");
    let c = h.hole(cut).clone();
    assert_eq!((c.outline.len(), c.outline[0].len()), (1, 4), "{c:?}");
    assert!(!h.covers(6000.0, 1500.0));
    // A front that bows out: its edge in short pieces.
    let mut h = house();
    run(&mut h.s, "delete", json!({"ids": [h.front]}));
    h.front = id(run(&mut h.s, "wall", json!({"points": [[5000, 1000], [7000, 1000]], "level": "Level 2", "height": 3000, "arc": 60})));
    let cut = h.cut("inside");
    let c = h.hole(cut).clone();
    assert!(c.outline.len() == 1 && c.outline[0].len() > 6, "{c:?}");
    assert!(extent(&c)[1] < 950.0, "it bows out past the wall's ends: {:?}", extent(&c));
    // Bowing in, the hole stays behind it.
    let Some(Element::Wall(w)) = h.s.model.elements.get(h.front).cloned() else { panic!() };
    assert!(w.arc > 0.0);
    run(&mut h.s, "modify", json!({"id": h.front, "arc": -60}));
    let c = h.hole(cut).clone();
    assert!(!geom::contains(&c.outline[0], P2(6000.0, 1200.0)) && geom::contains(&c.outline[0], P2(6000.0, 1500.0)), "{c:?}");
    // A roof that comes right down onto the main one needs only its front.
    let mut h = house();
    run(&mut h.s, "modify", json!({"id": h.dormer, "offset": 500}));
    let e = h.s.execute("dormer_cut", &json!({"roof": h.main, "dormer": h.dormer, "walls": [h.front]}));
    assert!(e.is_ok() || e.unwrap_err().contains("open"));
}

#[test]
fn a_cut_is_saved_read_and_counted_in_quantities_and_ifc() {
    let mut h = house();
    let gross = h.s.model.quantities(h.main).unwrap();
    let cut = h.cut("inside");
    let net = h.s.model.quantities(h.main).unwrap();
    let hole = area(h.hole(cut)) * 2f64.sqrt();
    assert!((gross.areas.net - net.areas.net - hole).abs() < 100.0 && (net.areas.openings - hole).abs() < 100.0);
    let dir = std::env::temp_dir().join(format!("dormer-cut-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("a.bimc");
    run(&mut h.s, "save", json!({"path": path}));
    let was = h.hole(cut).clone();
    let mut again = Session::new();
    let said = run(&mut again, "open", json!({"path": path}));
    assert!(said["left_out"].as_array().is_none_or(Vec::is_empty), "{said}");
    let Some(Element::DormerCut(c)) = again.model.elements.get(cut) else { panic!("the cut is read") };
    assert_eq!(*c, was);
    let ifc = dir.join("a.ifc");
    run(&mut h.s, "save", json!({"path": ifc}));
    let mut read = Session::new();
    run(&mut read, "open", json!({"path": ifc}));
    let roofs = |s: &Session, x: f64| {
        crate::view3d::tops_at(&s.model, P2(x, 1500.0))
            .keys()
            .filter(|id| s.model.elements.get(**id).is_some_and(|e| e.category() == "roof"))
            .count()
    };
    assert_eq!((roofs(&read, 6000.0), roofs(&read, 2000.0)), (1, 1), "the dormer's alone over the hole, the main one beside it");
    let _ = std::fs::remove_dir_all(dir);
    let e = run(&mut h.s, "elements", json!({"category": "dormer cuts"}));
    assert!(e.to_string().contains("area_m2"), "{e}");
}

#[test]
fn a_wall_standing_on_the_main_roof_runs_down_where_it_is_open_under_it() {
    let mut h = house();
    run(&mut h.s, "modify", json!({"ids": [h.front, h.west, h.east], "attach_base": h.main, "attach_top": h.dormer}));
    let cut = h.cut("inside");
    let base = |h: &House| crate::walls::base_at(&h.s.model, h.s.model.wall(h.front).unwrap(), 1000.0);
    // Inside faces: it stands on the roof's top.
    assert!((base(&h) - (3000.0 + 1000.0 + 300.0 * 2f64.sqrt())).abs() < 1.0, "{}", base(&h));
    let walls = h.walls("outside");
    run(&mut h.s, "dormer_cut", json!({"id": cut, "walls": walls}));
    // The cheeks run on past where the dormer's roof, joined now, ends: under it still, and not up through the main roof.
    let cheek = h.s.model.wall(h.west).unwrap();
    let past = crate::walls::top_at(&h.s.model, cheek, 100.0);
    assert!(past < 3000.0 + 2900.0 + 300.0 * 2f64.sqrt(), "{past}");
    // Outside: nothing under it, down to its own base.
    assert!((base(&h) - 3000.0).abs() < 1.0, "{}", base(&h));
}

/// What the tool's clicks at points of the plan take, told by what is drawn there.
fn click(h: &House, picks: &mut Picking, at: [f64; 2], how: How) -> Result<(), String> {
    let (m, q) = (&h.s.model, P2(at[0], at[1]));
    let wall = [h.front, h.west, h.east].into_iter().find(|w| {
        let ring = crate::walls::outline(m, *w);
        geom::contains(&ring, q) || geom::ring_edges(&ring).any(|(a, b)| geom::dist_to_segment(q, a, b) < 20.0)
    });
    let level = m.elements.id(h.roof(h.main).level).unwrap();
    let aim = picks.aim_plan(m, level, q, wall, 100.0, how).unwrap_or_else(|| panic!("nothing to pick at {at:?}"));
    picks.click(m, &aim)
}

/// The cut the picks come to.
fn made(h: &mut House, picks: &Picking) -> Id {
    let p = picks.params(&h.s.model).unwrap();
    id(run(&mut h.s, "dormer_cut", p))
}

#[test]
fn the_picks_take_the_side_of_a_wall_clicked_and_the_lines_the_roofs_meet_in() {
    let mut h = house();
    let (mut picks, how) = (Picking::default(), How::default());
    // The dormer's roof first is the same pick the other way round.
    click(&h, &mut picks, [2000.0, 1000.0], how).unwrap();
    click(&h, &mut picks, [6000.0, 1500.0], how).unwrap();
    assert_eq!((picks.roof, picks.dormer), (h.s.model.elements.guid(h.main), h.s.model.elements.guid(h.dormer)));
    let mut other = Picking::default();
    other.click(&h.s.model, &Aim::Roof(h.s.model.guid(h.dormer))).unwrap();
    other.click(&h.s.model, &Aim::Roof(h.s.model.guid(h.main))).unwrap();
    assert_eq!((other.roof, other.dormer), (picks.roof, picks.dormer));
    // Two lines, each one pick; no eave within reach of this dormer's hole.
    assert_eq!(picks.lines.len(), 2, "{:?}", picks.lines);
    // Each wall on its inner side, then the front moved across to its outer, and clicked again there, let go of.
    for at in [[6000.0, 1050.0], [5050.0, 1500.0], [6950.0, 1500.0]] {
        click(&h, &mut picks, at, how).unwrap();
    }
    assert!(!picks.closed() && picks.open_sides().iter().all(|(_, _, a)| *a == Along::Meeting), "{:?}", picks.open_sides());
    click(&h, &mut picks, [5500.0, meets(500.0)], how).unwrap();
    assert!(!picks.closed() && picks.outline().is_empty());
    click(&h, &mut picks, [6500.0, meets(500.0)], how).unwrap();
    assert!(picks.closed() && picks.outline().len() == 1);
    let cut = made(&mut h, &picks);
    assert!(close(extent(h.hole(cut)), [5100.0, 1100.0, 6900.0, meets(0.0)]), "{:?}", extent(h.hole(cut)));
    // Picked again: everything it was made of, closed.
    let mut again = Picking::of(&h.s.model, cut).unwrap();
    assert!(again.closed() && again.walls.len() == 3 && again.meeting.len() == 2);
    click(&h, &mut again, [6000.0, 950.0], how).unwrap();
    assert!(again.closed() && again.walls.len() == 3);
    made(&mut h, &again);
    assert!((extent(h.hole(cut))[1] - 900.0).abs() < 0.5);
    click(&h, &mut again, [6000.0, 950.0], how).unwrap();
    assert!(!again.closed() && again.walls.len() == 2);
    // Exactly on the centre line: the inside. Turned by Space: the other side. With an offset: past the face.
    click(&h, &mut again, [6000.0, 1000.0], How { offset: 25.0, ..how }).unwrap();
    let front = again.walls.iter().find(|w| w.wall == h.s.model.guid(h.front)).unwrap().clone();
    made(&mut h, &again);
    assert!((extent(h.hole(cut))[1] - 1125.0).abs() < 0.5, "{front:?}");
    click(&h, &mut again, [6000.0, 1050.0], How { flip: true, ..how }).unwrap();
    made(&mut h, &again);
    assert!((extent(h.hole(cut))[1] - 900.0).abs() < 0.5);
}

#[test]
fn a_wall_dormers_eave_is_a_pick_and_an_offset_leaves_a_strip() {
    let mut h = wall_dormer();
    let (mut picks, how) = (Picking::default(), How::default());
    for at in [[2000.0, 1000.0], [6000.0, 1500.0], [4950.0, 1500.0], [7050.0, 1500.0], [5500.0, meets(500.0)], [6500.0, meets(500.0)]] {
        click(&h, &mut picks, at, how).unwrap();
    }
    assert_eq!(picks.reachable.iter().map(|(k, _)| *k).collect::<Vec<_>>(), [0]);
    assert!(!picks.closed(), "open at the eave");
    click(&h, &mut picks, [6000.0, 20.0], how).unwrap();
    assert!(picks.closed(), "{:?}", picks.open_sides());
    let cut = made(&mut h, &picks);
    assert!((extent(h.hole(cut))[1]).abs() < 0.5);
    // A model changed under the picks: the wall gone leaves them.
    run(&mut h.s, "delete", json!({"ids": [cut]}));
    run(&mut h.s, "delete", json!({"ids": [h.west]}));
    picks.refresh(&h.s.model);
    assert!(picks.walls.len() == 1 && !picks.closed());
}

#[test]
fn a_dormer_roof_that_comes_out_over_the_ridge_opens_the_main_roof_only_by_its_walls() {
    let mut h = house();
    // Higher, and on past the main ridge at y = 4000: its underside is over the back slope too.
    run(&mut h.s, "delete", json!({"ids": [h.dormer]}));
    h.dormer = id(run(
        &mut h.s,
        "roof",
        json!({"level": "Level 2", "boundary": [[4700, 700], [7300, 700], [7300, 7500], [4700, 7500]], "slope": 30, "gables": [0, 2], "offset": 3000}),
    ));
    let cut = h.cut("inside");
    let c = h.hole(cut).clone();
    assert!(c.outline.len() == 1 && extent(&c)[3] < 4001.0, "{:?}", c.outline);
    assert!(h.covers(6000.0, 7000.0));
}

#[test]
fn an_edit_that_opens_a_side_of_the_hole_is_refused() {
    let mut h = house();
    let cut = h.cut("inside");
    // The front wall back past the hole's peak: what is left would run out in front of it, under no wall.
    let e = err(&mut h.s, "move", json!({"ids": [h.front], "by": [0, 1700]}));
    assert!(e.contains(&format!("dormer cut {cut}")), "{e}");
    // A little way back, and the dormer moved whole, are fine.
    run(&mut h.s, "move", json!({"ids": [h.front], "by": [0, 300]}));
    run(&mut h.s, "undo", json!({}));
    run(&mut h.s, "move", json!({"ids": [h.dormer, h.front, h.west, h.east], "by": [400, 0]}));
    assert!((extent(h.hole(cut))[0] - 5500.0).abs() < 0.5, "{:?}", extent(h.hole(cut)));
}

#[test]
fn a_cut_leaves_the_dormers_roof_in_the_pieces_its_slopes_are() {
    for face in ["inside", "outside"] {
        let mut h = house();
        h.cut(face);
        let pieces = |m: &crate::model::Model| m.roof_faces(h.roof(h.dormer)).unwrap().len();
        // As the two roofs run into each other with no hole.
        let mut closed = (*h.s.model).clone();
        let Some(Element::Roof(r)) = closed.elements.get_mut(h.main) else { panic!("a roof") };
        assert!(!r.dormer_cuts.is_empty() && h.roof(h.dormer).join.is_some());
        r.dormer_cuts.clear();
        assert_eq!(pieces(&h.s.model), pieces(&closed), "{face}");
    }
}

#[test]
fn the_valley_that_shows_is_picked_as_the_line_the_hole_ends_on() {
    let mut h = house();
    let mut picks = Picking::default();
    let none = How::default();
    click(&h, &mut picks, [2000.0, 1000.0], none).unwrap();
    click(&h, &mut picks, [6000.0, 1600.0], none).unwrap();
    assert_eq!((picks.lines.len(), picks.valleys.len()), (2, 2));
    // The dormer's top is 300 / cos 30° over its underside, so the valley is that far up the 45° slope from the hole's end.
    let up = 300.0 / 30f64.to_radians().cos();
    for x in [5500.0, 6500.0] {
        let level = h.s.model.elements.id(h.roof(h.main).level).unwrap();
        let aim = picks.aim_plan(&h.s.model, level, P2(x, meets(500.0) + up), None, 20.0, none);
        let there = picks.aim_plan(&h.s.model, level, P2(x, meets(500.0)), None, 20.0, none);
        assert!(matches!(aim, Some(Aim::Meeting(_))) && aim == there, "{aim:?} {there:?}");
    }
    h.cut("inside");
}

#[test]
fn a_plan_breaks_the_eave_where_a_wall_dormer_cuts_through_it() {
    let mut h = wall_dormer();
    let walls = json!([{"wall": h.west, "face": "outside"}, {"wall": h.east, "face": "outside"}]);
    run(&mut h.s, "dormer_cut", json!({"roof": h.main, "dormer": h.dormer, "walls": walls, "edges": [0]}));
    let r = h.roof(h.main);
    let runs = crate::dormer_cut::broken_edge(r, &r.boundary).expect("a broken eave");
    let on = |x: f64, y: f64| runs.iter().flat_map(|l| l.windows(2)).any(|w| geom::dist_to_segment(P2(x, y), w[0], w[1]) < 0.1);
    assert!(!on(6000.0, 0.0) && !on(4950.0, 0.0) && !on(7050.0, 0.0));
    assert!(on(4850.0, 0.0) && on(7150.0, 0.0) && on(0.0, 4000.0) && on(6000.0, 8000.0));
    // The notch's two sides show from the eave to the dormer roof's own, 200 mm up.
    let sides = crate::dormer_cut::notch_sides(&h.s.model, h.s.model.guid(h.main));
    assert_eq!(sides.len(), 2, "{sides:?}");
    assert!(sides.iter().all(|(a, b)| (a.0 - b.0).abs() < 0.5 && (a.dist(*b) - 201.0).abs() < 0.5), "{sides:?}");
    // A hole that stays inside the roof breaks nothing.
    let mut h = house();
    h.cut("inside");
    let r = h.roof(h.main);
    assert!(crate::dormer_cut::broken_edge(r, &r.boundary).is_none());
    assert!(crate::dormer_cut::notch_sides(&h.s.model, h.s.model.guid(h.main)).is_empty());
}

#[test]
fn flipping_a_wall_keeps_the_hole_on_the_side_of_the_dormer_it_was_picked_on() {
    for face in ["inside", "outside"] {
        let mut h = house();
        let cut = h.cut(face);
        let (hole, faces) = (h.hole(cut).outline.clone(), h.hole(cut).walls.iter().map(|w| w.face).collect::<Vec<_>>());
        run(&mut h.s, "flip", json!({"ids": [h.east]}));
        assert_eq!(h.hole(cut).outline, hole, "{face}");
        let now: Vec<_> = h.hole(cut).walls.iter().map(|w| w.face).collect();
        assert_eq!(now, [faces[0], faces[1], faces[2].flipped()]);
        // All three together, with the dormer moved along the roof after.
        run(&mut h.s, "flip", json!({"ids": [h.front, h.west, h.east]}));
        assert_eq!(h.hole(cut).outline, hole, "{face}");
        run(&mut h.s, "move", json!({"ids": [h.dormer, h.front, h.west, h.east], "by": [500, 0]}));
        assert!((extent(h.hole(cut))[0] - extent(&DormerCut { outline: hole, ..Default::default() })[0] - 500.0).abs() < 0.5);
    }
}

#[test]
fn roofs_the_wrong_way_round_a_wall_out_of_reach_and_the_same_cut_twice_are_refused() {
    let mut h = house();
    let walls = h.walls("inside");
    let e = err(&mut h.s, "dormer_cut", json!({"roof": h.dormer, "dormer": h.main, "walls": walls}));
    assert!(e.contains("wrong way round"), "{e}");
    let far = id(run(&mut h.s, "wall", json!({"points": [[500, 500], [500, 7500]], "level": "Level 2", "height": 3000})));
    let mut more = walls.as_array().unwrap().clone();
    more.push(json!(far));
    let e = err(&mut h.s, "dormer_cut", json!({"roof": h.main, "dormer": h.dormer, "walls": more}));
    assert!(e.contains(&format!("doesn't reach wall {far}")), "{e}");
    let cut = h.cut("inside");
    let others = h.walls("outside");
    let e = err(&mut h.s, "dormer_cut", json!({"roof": h.main, "dormer": h.dormer, "walls": others.clone()}));
    assert!(e.contains(&format!("dormer cut {cut} already")), "{e}");
    run(&mut h.s, "dormer_cut", json!({"id": cut, "walls": others}));
}
