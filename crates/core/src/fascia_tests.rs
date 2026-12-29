//! Fascias: a project's profile family carried along a roof's level eaves (`fascia`), its origin on the roof's edge at the
//! underside of its build-up, so a cornice hangs under the deck and the deck and its finish run over it. A fascia follows its
//! roof, mitres with the same fascia wherever their origins meet (on the same roof or another), is cut square where they
//! don't, draws in 3D and in plan, saves and reads again, follows its profile's rename, and is refused where it can't be.

use serde_json::{Value, json};

use crate::engine::Session;
use crate::geom::P2;
use crate::ids::Id;
use crate::model::{Element, Model, Roof};
use crate::view3d::P3;

pub(crate) fn run(s: &mut Session, id: &str, p: Value) -> Value {
    s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"))
}

pub(crate) fn err(s: &mut Session, id: &str, p: Value) -> String {
    let before = s.model.clone();
    match s.execute(id, &p) {
        Ok(r) => panic!("{id} {p} should have been refused, and did {r}"),
        Err(e) => {
            assert_eq!(*s.model, *before, "a refused {id} changes nothing");
            e
        }
    }
}

/// The profile family "Cornice": a 100 wide by 200 deep box hanging under its origin and standing out from it (type
/// `Small`), 150 by 300 (`Large`); and a fascia type of each, named as it.
pub(crate) fn cornice(s: &mut Session) {
    run(
        s,
        "family",
        json!({"name": "Cornice", "category": "profile",
               "parameters": [{"name": "Depth", "kind": "length", "value": 100}, {"name": "Height", "kind": "length", "value": 200}],
               "types": {"Small": {}, "Large": {"Depth": 150, "Height": 300}},
               "profile": [{"start": [0, 0], "end": [0, "-Height"]}, {"start": [0, "-Height"], "end": ["Depth", "-Height"]},
                           {"start": ["Depth", "-Height"], "end": ["Depth", 0]}, {"start": ["Depth", 0], "end": [0, 0]}]}),
    );
    for t in ["Small", "Large"] {
        run(s, "type", json!({"category": "fascia", "name": t, "profile": "Cornice", "profile_type": t}));
    }
}

/// A 4 m square hip roof, 30°, with no overhang past its boundary (its edges south 0, east 1, north 2, west 3), and the
/// profile family of [`cornice`].
fn hip() -> (Session, Id) {
    let mut s = Session::new();
    cornice(&mut s);
    let id =
        run(&mut s, "roof", json!({"boundary": [[0, 0], [4000, 0], [4000, 4000], [0, 4000]], "slope": 30}))["id"].as_u64().unwrap() as Id;
    (s, id)
}

pub(crate) fn roof(m: &Model, id: Id) -> &Roof {
    let Some(Element::Roof(r)) = m.elements.get(id) else { panic!("no roof {id}") };
    r
}

/// Roof `id`'s fascias' triangles, each as it is built.
pub(crate) fn fascias(m: &Model, id: Id) -> Vec<Vec<[P3; 3]>> {
    crate::fascia::built(m, id).into_iter().map(|b| b.tris).collect()
}

pub(crate) fn all(m: &Model, id: Id) -> Vec<[P3; 3]> {
    fascias(m, id).into_iter().flatten().collect()
}

pub(crate) fn has(tris: &[[P3; 3]], p: [f64; 3]) -> bool {
    tris.iter().flatten().any(|q| (0..3).all(|k| (q[k] - p[k]).abs() < 1e-6))
}

pub(crate) fn volume(tris: &[[P3; 3]]) -> f64 {
    use crate::view3d::{cross, dot};
    tris.iter().map(|[a, b, c]| dot(*a, cross(*b, *c)) / 6.0).sum()
}

/// The underside of roof `id`'s build-up at its eaves.
pub(crate) fn eave(m: &Model, id: Id) -> f64 {
    m.roof_eave_height(roof(m, id))
}

#[test]
fn a_fascia_round_a_hip_roof_hangs_under_its_eaves_and_mitres_at_every_corner() {
    let (mut s, id) = hip();
    let r = run(&mut s, "fascia", json!({"roof": id, "type": "Small"}));
    assert_eq!(r["edges"], json!([0, 1, 2, 3]), "every level eave, when no edge is named");
    let z = eave(&s.model, id);
    let tris = all(&s.model, id);
    // Under the deck: from the eave's underside down by the profile's depth, never above it.
    assert!(tris.iter().flatten().all(|q| q[2] <= z + 1e-6 && q[2] >= z - 200.0 - 1e-6));
    // Out past the roof's edge by the profile's width at each corner, where the mitres meet.
    for p in [[-100.0, -100.0, z], [4100.0, -100.0, z], [4100.0, 4100.0, z - 200.0], [-100.0, 4100.0, z]] {
        assert!(has(&tris, p), "reaches the corner {p:?}");
    }
    // Together they are the profile carried round the outside of the roof.
    let ring = 4200.0_f64.powi(2) - 4000.0_f64.powi(2);
    let total = volume(&tris);
    assert!((total - ring * 200.0).abs() < 1.0, "{total} against {}", ring * 200.0);
}

#[test]
fn a_fascia_with_no_edge_named_runs_along_the_level_eaves() {
    let mut s = Session::new();
    cornice(&mut s);
    // A gable roof: its short ends (east 1, west 3) stand upright, rakes, which a fascia takes only when named.
    let id = run(&mut s, "roof", json!({"boundary": [[0, 0], [6000, 0], [6000, 4000], [0, 4000]], "slope": 30, "gables": [1, 3]}))["id"]
        .as_u64()
        .unwrap() as Id;
    let r = run(&mut s, "fascia", json!({"roof": id, "type": "Small"}));
    assert_eq!(r["edges"], json!([0, 2]));
    let e = err(&mut s, "fascia", json!({"roof": id, "edges": [7], "type": "Small"}));
    assert!(e.contains("edge 7"), "{e}");
    // A free end, at the rake, is cut square to the run: nothing past the gable's line.
    assert!(all(&s.model, id).iter().flatten().all(|q| q[0] >= -1e-6 && q[0] <= 6000.0 + 1e-6));
    // A flat roof's edges are all level eaves.
    let flat = run(&mut s, "roof", json!({"boundary": [[10000, 0], [14000, 0], [14000, 4000], [10000, 4000]], "slope": 0}))["id"]
        .as_u64()
        .unwrap() as Id;
    let r = run(&mut s, "fascia", json!({"roof": flat, "type": "Small"}));
    assert_eq!(r["edges"], json!([0, 1, 2, 3]));
}

#[test]
fn separate_fascias_mitre_where_their_profiles_and_origins_meet_and_are_cut_square_where_they_dont() {
    // Two fascias on the one roof, each its own element, meeting at the south-east corner: the same, so they mitre.
    let (mut s, id) = hip();
    run(&mut s, "fascia", json!({"roof": id, "edges": [0], "type": "Small"}));
    run(&mut s, "fascia", json!({"roof": id, "edges": [1], "type": "Small"}));
    let z = eave(&s.model, id);
    let f = fascias(&s.model, id);
    assert!(has(&f[0], [4100.0, -100.0, z]) && has(&f[1], [4100.0, -100.0, z]), "mitred at the corner");
    // Off by a vertical offset, or another type: the origins don't meet, and each is cut square at the roof's corner.
    for other in [
        json!({"vertical": -50}),
        json!({"type": "Large"}),
        json!({"horizontal": 20}),
        json!({"flip": true}),
        json!({"angle": 5}),
        json!({"upside_down": true}),
    ] {
        let (mut s, id) = hip();
        run(&mut s, "fascia", json!({"roof": id, "edges": [0], "type": "Small"}));
        let mut p = json!({"roof": id, "edges": [1], "type": "Small"});
        for (k, v) in other.as_object().unwrap() {
            p[k] = v.clone();
        }
        run(&mut s, "fascia", p.clone());
        let f = fascias(&s.model, id);
        assert!(has(&f[0], [4000.0, -100.0, z]), "{p}: square at the corner");
        assert!(!f[0].iter().flatten().any(|q| q[0] > 4000.0 + 1e-6), "{p}: nothing past it");
        // Brought back into line, the mitre returns.
        run(
            &mut s,
            "fascia_modify",
            json!({"roof": id, "fascia": 1, "type": "Small", "vertical": 0, "horizontal": 0, "flip": false, "angle": 0, "upside_down": false}),
        );
        assert!(has(&fascias(&s.model, id)[0], [4100.0, -100.0, z]), "{p}: mitred once in line");
    }
}

#[test]
fn fascias_on_two_roofs_mitre_where_their_eaves_meet() {
    let mut s = Session::new();
    cornice(&mut s);
    let flat = |s: &mut Session, b: Value| run(s, "roof", json!({"boundary": b, "slope": 0}))["id"].as_u64().unwrap() as Id;
    // Two flat roofs at one height touching at a corner: the first's east eave runs north into the second's south one there.
    let a = flat(&mut s, json!([[0, 0], [4000, 0], [4000, 4000], [0, 4000]]));
    let b = flat(&mut s, json!([[4000, 4000], [8000, 4000], [8000, 8000], [4000, 8000]]));
    run(&mut s, "fascia", json!({"roof": a, "edges": [1], "type": "Small"}));
    run(&mut s, "fascia", json!({"roof": b, "edges": [0], "type": "Small"}));
    let z = eave(&s.model, a);
    // An inside corner: mitred along the bisector, so each stops short of the other's outer face.
    assert!(has(&all(&s.model, a), [4100.0, 3900.0, z]), "{:?}", all(&s.model, a));
    assert!(has(&all(&s.model, b), [4100.0, 3900.0, z]));
    // The second roof raised: their origins no longer meet, and each is cut square.
    run(&mut s, "modify", json!({"id": b, "offset": 300}));
    assert!(has(&all(&s.model, a), [4100.0, 4000.0, z]));
}

#[test]
fn a_fascia_follows_its_roof_and_its_profiles_offsets() {
    let (mut s, id) = hip();
    run(&mut s, "fascia", json!({"roof": id, "edges": [0], "type": "Small", "horizontal": 25, "vertical": -10}));
    let z = eave(&s.model, id);
    let f = all(&s.model, id);
    // Moved out 25 and down 10: from y -25 to -125, from z-10 down to z-210.
    assert!(f.iter().flatten().all(|q| q[1] <= -25.0 + 1e-6 && q[1] >= -125.0 - 1e-6), "out by its horizontal offset");
    assert!(f.iter().flatten().all(|q| q[2] <= z - 10.0 + 1e-6 && q[2] >= z - 210.0 - 1e-6), "down by its vertical one");
    // Raised with its roof.
    run(&mut s, "modify", json!({"id": id, "offset": 500}));
    let z2 = eave(&s.model, id);
    assert!((z2 - z - 500.0).abs() < 1e-6);
    assert!(all(&s.model, id).iter().flatten().all(|q| q[2] <= z2 - 10.0 + 1e-6 && q[2] >= z2 - 210.0 - 1e-6));
    // Flipped, it stands back under the roof from the edge.
    let (mut s, id) = hip();
    run(&mut s, "fascia", json!({"roof": id, "edges": [0], "type": "Small", "flip": true}));
    assert!(all(&s.model, id).iter().flatten().all(|q| q[1] >= -1e-6));
    // At the top of the roof's edge instead of its underside.
    let (mut s, id) = hip();
    run(&mut s, "fascia", json!({"roof": id, "edges": [0], "type": "Small", "at": "top"}));
    let top = s.model.roof_rise(roof(&s.model, id), &crate::walls::Plane { z: 0.0, g: P2(0.0, 30f64.to_radians().tan()) });
    let hi = all(&s.model, id).iter().flatten().map(|q| q[2]).fold(f64::MIN, f64::max);
    assert!((hi - (eave(&s.model, id) + top)).abs() < 1e-6, "{hi}");
}

#[test]
fn a_fascias_angle_and_its_flips_turn_its_profile_as_revits_do() {
    // Each of Revit's: Angle turns the profile about its origin (+x out, +y up, counter-clockwise seen from the run's start);
    // Flip About Vertical Axis (`flip`) stands it back under the roof; Flip About Horizontal Axis (`upside_down`) stands it up.
    // The south eave runs along y = 0 with the outside toward -y, so a point (x, y) of the profile lands at (-x, z + y).
    let cases: [(Value, [f64; 4]); 4] = [
        (json!({}), [-100.0, 0.0, -200.0, 0.0]),
        (json!({"angle": 90}), [-200.0, 0.0, 0.0, 100.0]),
        (json!({"upside_down": true}), [-100.0, 0.0, 0.0, 200.0]),
        (json!({"upside_down": true, "flip": true, "angle": 180}), [-100.0, 0.0, -200.0, 0.0]),
    ];
    for (extra, [y0, y1, z0, z1]) in cases {
        let (mut s, id) = hip();
        let mut p = json!({"roof": id, "edges": [0], "type": "Small"});
        for (k, v) in extra.as_object().unwrap() {
            p[k] = v.clone();
        }
        run(&mut s, "fascia", p.clone());
        let z = eave(&s.model, id);
        let f = all(&s.model, id);
        let span = |k: usize| f.iter().flatten().map(|q| q[k]).fold((f64::MAX, f64::MIN), |(a, b), v| (a.min(v), b.max(v)));
        let (ya, yb) = span(1);
        let (za, zb) = span(2);
        assert!((ya - y0).abs() < 1e-6 && (yb - y1).abs() < 1e-6, "{p}: y from {ya} to {yb}");
        assert!((za - z - z0).abs() < 1e-6 && (zb - z - z1).abs() < 1e-6, "{p}: z from {} to {}", za - z, zb - z);
    }
    let (mut s, id) = hip();
    for bad in [json!(400), json!(1e300), json!("90")] {
        err(&mut s, "fascia", json!({"roof": id, "type": "Small", "angle": bad}));
    }
}

#[test]
fn a_fascias_eaves_follow_the_footprint_when_it_is_edited() {
    // On the north eave (2); a point put in the south edge numbers the north one 3 now, and the fascia stays on the north.
    let (mut s, id) = hip();
    run(&mut s, "fascia", json!({"roof": id, "edges": [2], "type": "Small"}));
    run(&mut s, "fascia", json!({"roof": id, "edges": [0], "type": "Large"}));
    run(&mut s, "modify", json!({"id": id, "boundary": [[0, 0], [2000, 0], [4000, 0], [4000, 4000], [0, 4000]]}));
    let f = &roof(&s.model, id).fascias;
    assert_eq!(f[0].edges, vec![3], "still the north eave");
    assert_eq!(f[1].edges, vec![0, 1], "the south eave, cut in two, carries it on both");
    assert!(fascias(&s.model, id)[0].iter().flatten().all(|q| q[1] >= 4000.0 - 1e-6), "built along the north");
    // Moved, or turned, its edges keep their numbers.
    run(&mut s, "move", json!({"ids": [id], "by": [500, 300]}));
    assert_eq!(roof(&s.model, id).fascias[0].edges, vec![3]);
    // An eave that goes takes the fascia's run along it; a fascia left with none goes too.
    run(&mut s, "modify", json!({"id": id, "boundary": [[500, 300], [4500, 300], [4500, 4300]]}));
    let f = &roof(&s.model, id).fascias;
    assert_eq!(f.len(), 1, "{f:?}");
    assert_eq!(f[0].type_name, "Large");
    assert_eq!(f[0].edges, vec![0]);
    // And undone, it is as it was.
    run(&mut s, "undo", json!({}));
    assert_eq!(roof(&s.model, id).fascias.len(), 2);
}

#[test]
fn an_eave_takes_the_same_fascia_once_and_its_offsets_stay_near_its_edge() {
    let (mut s, id) = hip();
    run(&mut s, "fascia", json!({"roof": id, "edges": [0, 1], "type": "Small"}));
    let e = err(&mut s, "fascia", json!({"roof": id, "edges": [1, 2], "type": "Small"}));
    assert!(e.contains("edge 1") && e.contains("already"), "{e}");
    // Another type on it, or the same one at another offset, is another fascia: a crown over a board.
    run(&mut s, "fascia", json!({"roof": id, "edges": [1], "type": "Large"}));
    run(&mut s, "fascia", json!({"roof": id, "edges": [1], "type": "Small", "vertical": -200}));
    let cap = crate::fascia::MAX_FASCIA_OFFSET;
    for (k, v) in [("vertical", -50000.0), ("horizontal", cap + 1.0), ("vertical", -cap - 1.0)] {
        let e = err(&mut s, "fascia", json!({"roof": id, "edges": [3], "type": "Small", k: v}));
        assert!(e.contains(k), "{e}");
    }
    run(&mut s, "fascia", json!({"roof": id, "edges": [3], "type": "Small", "horizontal": cap, "vertical": -cap}));
}

#[test]
fn fascias_are_the_roofs_subcategory_a_view_shows_or_hides() {
    // As Revit's Roofs > Fascias, in Visibility/Graphics and Object Styles.
    let subs: Vec<&str> = crate::graphics::subcategories("roof").map(|s| s.key).collect();
    assert!(subs.contains(&"rooffascia"), "{subs:?}");
    let (mut s, id) = hip();
    run(&mut s, "fascia", json!({"roof": id, "type": "Small"}));
    let drawn = |s: &Session| {
        let look = crate::graphics::Look::of_3d(&s.model);
        crate::view3d::shaded(&s.model).into_iter().filter(|x| x.owner() == id && look.forms_show(x.vis(), false)).count()
    };
    let all = drawn(&s);
    run(&mut s, "graphics", json!({"view": "{3D}", "hide": ["rooffascia"]}));
    assert_eq!(drawn(&s), all - 4, "the four runs hidden, the roof kept");
    // In plan too.
    let level = roof(&s.model, id).level;
    let view = crate::render::View { angle: 0.0, scale: 0.2, cx: 2000.0, cy: 2000.0, width: 1600, height: 1200 };
    let count = |s: &Session| crate::render::draw(&s.model, level, view).owners.iter().filter(|o| **o == Some(id)).count();
    let shown = count(&s);
    let name = s.model.view_name(level).unwrap().to_string();
    run(&mut s, "graphics", json!({"view": name, "hide": ["rooffascia"]}));
    let after = count(&s);
    assert!(after < shown, "hidden in the plan: {shown} then {after}");
}

#[test]
fn a_fascia_schedule_lists_each_fascia_with_its_type_length_and_mark() {
    // As Revit's Fascias in a schedule: a row for each fascia, of its roof.
    let (mut s, id) = hip();
    run(&mut s, "fascia", json!({"roof": id, "type": "Small", "mark": "F1"}));
    run(&mut s, "fascia", json!({"roof": id, "edges": [0], "type": "Large", "vertical": -300, "mark": "F2"}));
    let table = run(&mut s, "schedule", json!({"name": "Fascias", "category": "fascia"}));
    let text = table.to_string();
    for want in ["F1", "F2", "Small", "Large", "Length", "Mark"] {
        assert!(text.contains(want), "{want}: {text}");
    }
    let t = crate::schedule::table(&s.model, &crate::model::Schedule { of: "fascia".into(), ..Default::default() }).unwrap();
    assert_eq!(t.rows.len(), 2);
    assert!(t.ids.iter().all(|ids| ids == &vec![id]), "each row picks its roof");
    // The roof by its id, whole, as every schedule's ids are shown.
    let k = t.columns.iter().position(|c| c.field == "Roof").unwrap();
    let shown = |r: &Vec<serde_json::Value>| crate::schedule::shown(s.model.units, t.columns[k].kind, &r[k]);
    assert!(t.rows.iter().all(|r| shown(r) == id.to_string()), "{:?}", t.rows);
}

#[test]
fn a_fascia_never_mitres_with_a_wall_sweep() {
    // The user's rule: wall sweeps and fascias are cut each on its own, even of one profile meeting at one point.
    let (mut s, id) = hip();
    run(&mut s, "fascia", json!({"roof": id, "edges": [0], "type": "Small"}));
    let z = eave(&s.model, id);
    let before = fascias(&s.model, id);
    // A wall running on south from the roof's south-east corner, its sweep of the fascia's profile at the eave's height.
    let w = run(&mut s, "wall", json!({"points": [[4000, 0], [4000, -3000]], "height": z + 500.0}))["ids"][0].as_u64().unwrap() as Id;
    run(&mut s, "wall_sweep", json!({"walls": [w], "profile": "Cornice", "type": "Small", "height": z}));
    let sweep = crate::walls::sweeps::built(&s.model, w, None);
    assert_eq!(fascias(&s.model, id), before, "the fascia as it was");
    // And the sweep as it is with no fascia there.
    run(&mut s, "fascia_remove", json!({"roof": id, "fascia": 0}));
    let bare = crate::walls::sweeps::built(&s.model, w, None);
    assert_eq!(sweep.iter().map(|b| b.tris.clone()).collect::<Vec<_>>(), bare.iter().map(|b| b.tris.clone()).collect::<Vec<_>>());
}

#[test]
fn a_fascia_reports_its_length_and_keeps_its_mark() {
    // Revit's Length: along the fascia's origin, round its mitres. A hip roof's four 4000 eaves, the origin 25 out.
    let (mut s, id) = hip();
    let r = run(&mut s, "fascia", json!({"roof": id, "type": "Small", "horizontal": 25, "mark": "F1"}));
    assert!((r["length"].as_f64().unwrap() - 4.0 * 4050.0).abs() < 1e-6, "{r}");
    assert_eq!(roof(&s.model, id).fascias[0].mark, "F1");
    assert!((crate::fascia::length(&s.model, id, 0) - 16200.0).abs() < 1e-6);
    let r = run(&mut s, "fascia_modify", json!({"roof": id, "fascia": 0, "edges": [0], "mark": ""}));
    // One eave alone has free ends, cut square: its length is the eave's.
    assert!((r["length"].as_f64().unwrap() - 4000.0).abs() < 1e-6, "{r}");
    assert_eq!(roof(&s.model, id).fascias[0].mark, "");
    let long = "x".repeat(crate::model::MAX_TEXT + 1);
    let e = err(&mut s, "fascia_modify", json!({"roof": id, "fascia": 0, "mark": long}));
    assert!(e.contains("mark"), "{e}");
}

#[test]
fn a_roofs_overhang_carries_its_fascia_out_with_its_eaves() {
    let mut s = Session::new();
    cornice(&mut s);
    let id = run(&mut s, "roof", json!({"boundary": [[0, 0], [4000, 0], [4000, 4000], [0, 4000]], "slope": 30, "overhang": 600}))["id"]
        .as_u64()
        .unwrap() as Id;
    run(&mut s, "fascia", json!({"roof": id, "edges": [0], "type": "Small"}));
    let r = roof(&s.model, id);
    let south = r.boundary.iter().map(|p| p.1).fold(f64::MAX, f64::min);
    let z = s.model.roof_eave_height(r);
    let f = all(&s.model, id);
    // Its free end at the west corner is cut square there, out from the eave by the profile's width.
    assert!(has(&f, [r.boundary.iter().map(|p| p.0).fold(f64::MAX, f64::min), south - 100.0, z]), "on the eave's edge");
    assert!(f.iter().flatten().all(|q| q[1] <= south + 1e-6));
}

#[test]
fn a_fascia_draws_in_3d_and_in_plan_saves_reads_again_and_follows_its_profiles_rename() {
    let (mut s, id) = hip();
    let before = crate::view3d::solids(&s.model).len();
    run(&mut s, "type", json!({"category": "fascia", "name": "Small", "material": "Concrete"}));
    run(&mut s, "fascia", json!({"roof": id, "type": "Small"}));
    assert_eq!(crate::view3d::solids(&s.model).len(), before + 4, "one mesh for each run");
    let text = s.model.to_json().unwrap();
    let (back, left_out) = Model::read(&text).unwrap();
    assert!(left_out.is_empty(), "{left_out:?}");
    assert_eq!(roof(&back, id).fascias, roof(&s.model, id).fascias);
    run(&mut s, "family", json!({"name": "Cornice", "rename": "Crown"}));
    assert_eq!(s.model.types.fascia["Small"].profile, "Crown", "its type's profile follows");
    assert_eq!(fascias(&s.model, id).len(), 4);
    // The profile can't be purged while a fascia type uses it, nor the type while a fascia does.
    let purged = run(&mut s, "purge", json!({}));
    assert!(s.model.families.contains_key("Crown"), "{purged}");
    assert!(s.model.types.fascia.contains_key("Small") && !s.model.types.fascia.contains_key("Large"), "{purged}");
    // A fascia type renamed: its fascias follow.
    run(&mut s, "rename_type", json!({"category": "fascia", "type": "Small", "name": "Crown 1"}));
    assert_eq!(roof(&s.model, id).fascias[0].type_name, "Crown 1");
}

#[test]
fn a_plan_draws_a_fascia_it_looks_down_on() {
    let (mut s, id) = hip();
    // The plan of the roof's own level, which looks down on its eaves.
    let level = roof(&s.model, id).level;
    let view = crate::render::View { angle: 0.0, scale: 0.2, cx: 2000.0, cy: 2000.0, width: 1600, height: 1200 };
    let count = |s: &Session| crate::render::draw(&s.model, level, view).owners.iter().filter(|o| **o == Some(id)).count();
    let without = count(&s);
    run(&mut s, "fascia", json!({"roof": id, "type": "Small"}));
    assert!(count(&s) > without, "the fascia's outline drawn with its roof");
}

#[test]
fn each_fascia_has_its_own_id_and_guid_and_is_named_by_either() {
    let (mut s, id) = hip();
    run(&mut s, "fascia", json!({"roof": id, "edges": [0], "type": "Small"}));
    let r = run(&mut s, "fascia", json!({"roof": id, "edges": [2], "type": "Small"}));
    assert_eq!(r["fascia"], json!(1));
    let f = roof(&s.model, id).fascias.clone();
    assert!(!crate::ids::unset(&f[1].id) && !f[1].guid.is_nil() && f[0].guid != f[1].guid);
    // Its edges set again by its GUID, then taken off by its id.
    run(&mut s, "fascia_modify", json!({"roof": id, "fascia": f[1].guid.to_string(), "edges": [2, 3]}));
    assert_eq!(roof(&s.model, id).fascias[1].edges, vec![2, 3]);
    run(&mut s, "fascia_remove", json!({"roof": id, "fascia": f[0].id}));
    let left = &roof(&s.model, id).fascias;
    assert_eq!((left.len(), left[0].guid), (1, f[1].guid));
    // Listed among the roof's parts.
    let parts = crate::library::element_parts(s.model.elements.get(id).unwrap());
    assert!(parts.iter().any(|p| p.0 == "fascia" && p.3 == f[1].guid), "{parts:?}");
    // Kept through a save.
    let (back, _) = Model::read(&s.model.to_json().unwrap()).unwrap();
    assert_eq!(roof(&back, id).fascias[0].guid, f[1].guid);
}

#[test]
fn a_fascia_names_a_profile_family_of_the_project_and_one_of_its_types() {
    let (mut s, id) = hip();
    // Its type is a fascia type of the project's, and that names a profile family's type and a material it has.
    let e = err(&mut s, "fascia", json!({"roof": id, "type": "Nothing"}));
    assert!(e.contains("Nothing") && e.contains("fascia type"), "{e}");
    let e = err(&mut s, "type", json!({"category": "fascia", "name": "F", "profile": "Nothing", "profile_type": "Small"}));
    assert!(e.contains("Nothing"), "{e}");
    let e = err(&mut s, "type", json!({"category": "fascia", "name": "F", "profile": "Cornice", "profile_type": "Huge"}));
    assert!(e.contains("Huge"), "{e}");
    let e = err(
        &mut s,
        "type",
        json!({"category": "fascia", "name": "F", "profile": "Cornice", "profile_type": "Small", "material": "Unobtainium"}),
    );
    assert!(e.contains("Unobtainium"), "{e}");
    let e = err(&mut s, "type", json!({"category": "fascia", "name": "F", "profile": "Cornice"}));
    assert!(e.contains("profile_type"), "{e}");
    let e = err(&mut s, "fascia", json!({"roof": id, "type": "Small", "edges": [0, 0]}));
    assert!(e.contains("twice"), "{e}");
    let e = err(&mut s, "fascia", json!({"roof": id, "type": "Small", "vertical": f64::MAX}));
    assert!(e.contains("vertical"), "{e}");
    let e = err(&mut s, "fascia", json!({"roof": id, "type": "Small", "at": "middle"}));
    assert!(e.contains("at"), "{e}");
    // Not on a wall, nor on a roof by extrusion, which has no eaves by footprint.
    let w = run(&mut s, "wall", json!({"points": [[0, 8000], [4000, 8000]]}))["ids"][0].clone();
    let e = err(&mut s, "fascia", json!({"roof": w, "type": "Small"}));
    assert!(e.contains("isn't a roof"), "{e}");
}

#[test]
fn a_roof_edited_under_its_fascia_keeps_it_and_builds_what_still_fits() {
    let (mut s, id) = hip();
    run(&mut s, "fascia", json!({"roof": id, "edges": [3], "type": "Small"}));
    // A gable made of the edge the fascia runs on: it runs up it now, a board each side of the peak, and the reply says so.
    let r = run(&mut s, "modify", json!({"id": id, "gables": [1, 3]}));
    assert_eq!(r["fascias_on_rakes"], json!([{"roof": id, "fascia": 0, "edges": [3]}]));
    assert_eq!(roof(&s.model, id).fascias.len(), 1);
    assert_eq!(fascias(&s.model, id).len(), 2);
    let r = run(&mut s, "modify", json!({"id": id, "gables": []}));
    assert!(r.get("fascias_on_rakes").is_none(), "{r}");
    assert_eq!(fascias(&s.model, id).len(), 1);
}

/// For the hostile-parameters sweep: a profile family and a roof in `base`, and payloads that place, change and take off
/// fascias with what they can't be.
pub(crate) fn sweep_payloads(base: &mut Session) -> Vec<(&'static str, Value)> {
    run(
        base,
        "family",
        json!({"name": "Fascia Board", "category": "profile", "types": {"A": {}},
               "profile": [{"start": [0, 0], "end": [0, -180]}, {"start": [0, -180], "end": [25, -180]},
                           {"start": [25, -180], "end": [25, 0]}, {"start": [25, 0], "end": [0, 0]}]}),
    );
    let r = run(base, "roof", json!({"boundary": [[40000, -40000], [44000, -40000], [44000, -36000], [40000, -36000]], "slope": 35}));
    let roof = r["id"].clone();
    let r = run(
        base,
        "roof",
        json!({"boundary": [[50000, -40000], [54000, -40000], [54000, -36000], [50000, -36000]], "slope": 35, "gables": [1, 3]}),
    );
    let gable = r["id"].clone();
    run(base, "type", json!({"category": "fascia", "name": "Board", "profile": "Fascia Board", "profile_type": "A"}));
    vec![
        ("fascia", json!({"roof": roof, "type": "Board"})),
        ("fascia", json!({"roof": roof, "edges": [0, 1], "type": "Board", "at": "top"})),
        ("fascia", json!({"roof": roof, "edges": [1e300], "type": "Board"})),
        ("fascia", json!({"roof": roof, "edges": [-1], "type": "Board"})),
        ("fascia", json!({"roof": roof, "edges": "all", "type": "Board"})),
        ("fascia", json!({"roof": roof, "type": "Board", "horizontal": 1e300, "vertical": -1e300})),
        ("fascia", json!({"roof": roof, "type": "Board", "horizontal": f64::NAN, "flip": 3})),
        ("fascia", json!({"roof": roof, "type": "B"})),
        ("fascia", json!({"roof": 100000, "type": ""})),
        ("fascia", json!({"roof": "x", "type": 5})),
        ("type", json!({"category": "fascia", "name": "Board", "profile": "Nothing"})),
        ("type", json!({"category": "fascia", "name": "Board", "profile_type": "Z", "material": "Nothing"})),
        ("type", json!({"category": "fascia", "name": "", "profile": 3, "profile_type": null})),
        ("fascia_modify", json!({"roof": roof, "fascia": 0, "edges": [0, 0, 0]})),
        ("fascia_modify", json!({"roof": roof, "fascia": 0, "edges": []})),
        ("fascia_modify", json!({"roof": roof, "fascia": 0, "horizontal": 1e9, "type": "Z"})),
        ("fascia_modify", json!({"roof": roof, "fascia": 1e300, "flip": true})),
        ("fascia_modify", json!({"roof": roof, "fascia": "not a guid", "vertical": 5})),
        ("fascia_modify", json!({"roof": roof, "fascia": {"id": 1}})),
        ("fascia", json!({"roof": roof, "type": "Board", "angle": 1e300, "upside_down": "yes"})),
        ("fascia", json!({"roof": roof, "type": "Board", "angle": -720, "mark": 5})),
        ("fascia_modify", json!({"roof": roof, "fascia": 0, "angle": f64::INFINITY, "mark": "M"})),
        ("fascia_modify", json!({"roof": roof, "fascia": 0, "upside_down": true, "angle": 359.9})),
        ("fascia", json!({"roof": roof, "type": "Board", "at": {"layer": 1}})),
        ("fascia_modify", json!({"roof": roof, "fascia": 0, "at": "middle"})),
        ("fascia", json!({"roof": gable, "edges": "rakes", "type": "Board", "rake_cut": "horizontal", "rake_cut_offset": -3000})),
        ("fascia", json!({"roof": gable, "edges": "all", "type": "Board", "rake_cut": "perpendicular", "horizontal": 3000})),
        ("fascia", json!({"roof": gable, "edges": [1], "type": "Board", "rake_cut": "level", "rake_cut_offset": 1e300})),
        ("fascia", json!({"roof": gable, "edges": "eaves", "type": "Board", "rake_cut_offset": f64::NAN})),
        ("fascia", json!({"roof": gable, "edges": [1], "type": "Board", "at": "top", "angle": 90, "vertical": -3000})),
        ("fascia_remove", json!({"roof": roof, "fascia": 0})),
        ("fascia_remove", json!({"roof": roof, "fascia": -1})),
        ("fascia_remove", json!({"roof": roof, "fascia": "00000000-0000-0000-0000-000000000000"})),
        ("fascia_remove", json!({"roof": 100000, "fascia": f64::NAN})),
    ]
}

#[test]
fn a_roofs_fascias_together_are_held_to_a_number_of_triangles() {
    let (mut s, id) = hip();
    let n = 1000;
    let at = |k: usize| {
        let a = std::f64::consts::TAU * k as f64 / n as f64;
        json!([260.0 + 250.0 * a.cos(), -260.0 + 250.0 * a.sin()])
    };
    let lines: Vec<Value> = (0..n).map(|k| json!({"start": at(k), "end": at((k + 1) % n)})).collect();
    run(&mut s, "family", json!({"name": "Round", "category": "profile", "types": {"A": {}}, "profile": lines}));
    run(&mut s, "type", json!({"category": "fascia", "name": "Round", "profile": "Round", "profile_type": "A"}));
    let mut refused = None;
    for k in 0..crate::fascia::MAX_FASCIAS {
        match s.execute("fascia", &json!({"roof": id, "type": "Round", "vertical": -(k as f64) * 10.0})) {
            Ok(_) => {}
            Err(e) => {
                refused = Some(e);
                break;
            }
        }
    }
    let e = refused.expect("refused before the roof holds them all");
    assert!(e.contains("triangles"), "{e}");
    let built: usize = fascias(&s.model, id).iter().map(Vec::len).sum();
    assert!(built <= crate::fascia::MAX_FASCIA_TRIANGLES, "{built}");
}

#[test]
fn which_finds_the_fascia_a_pick_is_on() {
    // As Revit selects a fascia, not its roof, where a click lands on it.
    let (mut s, id) = hip();
    run(&mut s, "fascia", json!({"roof": id, "edges": [0], "type": "Small"}));
    run(&mut s, "fascia", json!({"roof": id, "edges": [2], "type": "Large"}));
    let centre = |tris: &[[P3; 3]]| {
        let n = (tris.len() * 3) as f64;
        tris.iter().flatten().fold([0.0; 3], |c: P3, q| [c[0] + q[0] / n, c[1] + q[1] / n, c[2] + q[2] / n])
    };
    let built = fascias(&s.model, id);
    // A point on a face of each: the first vertex of its first triangle.
    assert_eq!(crate::fascia::which(&s.model, id, built[0][0][0], 1.0), Some(0));
    assert_eq!(crate::fascia::which(&s.model, id, built[1][0][0], 1.0), Some(1));
    let mid = centre(&built[0]);
    assert_eq!(crate::fascia::which(&s.model, id, [mid[0], mid[1], mid[2] + 5000.0], 10.0), None, "far over it");
    assert_eq!(crate::fascia::which(&s.model, id, [f64::NAN, 0.0, 0.0], 10.0), None);
    assert_eq!(crate::fascia::which(&s.model, 999_999, mid, 10.0), None);
}

#[test]
fn two_roofs_sharing_an_edge_or_a_corner_each_keep_their_fascias_and_mitres() {
    // Side by side, the same fascia on every eave of both (as `fascia` with no edges gives): each keeps its four runs, and a
    // run never mitres with the other roof's run going back along the edge they share.
    let mut s = Session::new();
    cornice(&mut s);
    let roof_on = |s: &mut Session, b: Value| run(s, "roof", json!({"boundary": b, "slope": 30}))["id"].as_u64().unwrap() as Id;
    let a = roof_on(&mut s, json!([[0, 0], [4000, 0], [4000, 4000], [0, 4000]]));
    let b = roof_on(&mut s, json!([[4000, 0], [8000, 0], [8000, 4000], [4000, 4000]]));
    run(&mut s, "fascia", json!({"roof": b, "type": "Small"}));
    let alone: Vec<f64> = fascias(&s.model, b).iter().map(|t| volume(t)).collect();
    run(&mut s, "fascia", json!({"roof": a, "type": "Small"}));
    assert_eq!(fascias(&s.model, a).len(), 4);
    let both: Vec<f64> = fascias(&s.model, b).iter().map(|t| volume(t)).collect();
    assert_eq!(both.len(), 4, "the second roof's fascia is still built");
    for (x, y) in alone.iter().zip(&both) {
        assert!((x - y).abs() < 1.0, "its own corners mitre as before: {alone:?} {both:?}");
    }
    // Corner to corner: the second roof's corner there mitres with its own run, as it did alone.
    let mut s = Session::new();
    cornice(&mut s);
    let a = roof_on(&mut s, json!([[0, 0], [4000, 0], [4000, 4000], [0, 4000]]));
    let b = roof_on(&mut s, json!([[4000, 4000], [8000, 4000], [8000, 8000], [4000, 8000]]));
    run(&mut s, "fascia", json!({"roof": b, "type": "Small"}));
    let alone: Vec<f64> = fascias(&s.model, b).iter().map(|t| volume(t)).collect();
    run(&mut s, "fascia", json!({"roof": a, "type": "Small"}));
    let both: Vec<f64> = fascias(&s.model, b).iter().map(|t| volume(t)).collect();
    assert_eq!(both.len(), 4);
    for (x, y) in alone.iter().zip(&both) {
        assert!((x - y).abs() < 1.0, "{alone:?} {both:?}");
    }
}

#[test]
fn a_footprint_given_again_in_another_order_keeps_its_fascia_on_the_same_eave() {
    // On the south eave; the same square given again from its east line: the fascia stays on the south.
    let (mut s, id) = hip();
    run(&mut s, "fascia", json!({"roof": id, "edges": [0], "type": "Small"}));
    let lines = json!([[[4000, 0], [4000, 4000]], [[4000, 4000], [0, 4000]], [[0, 4000], [0, 0]], [[0, 0], [4000, 0]]]);
    run(&mut s, "edit_boundary", json!({"id": id, "sketch": lines}));
    let r = roof(&s.model, id);
    let south: Vec<usize> = r.edges().enumerate().filter(|(_, (a, b))| a.1.abs() < 1e-6 && b.1.abs() < 1e-6).map(|(k, _)| k).collect();
    assert_eq!(r.fascias[0].edges, south, "{:?}", r.boundary);
    assert!(all(&s.model, id).iter().flatten().all(|q| q[1] <= 1e-6), "built along the south");
    // An L given again as another L with as many edges: the fascia keeps to the part of its edge that is left.
    let mut s = Session::new();
    cornice(&mut s);
    let l = run(&mut s, "roof", json!({"boundary": [[0, 0], [8000, 0], [8000, 4000], [4000, 4000], [4000, 8000], [0, 8000]], "slope": 30}))
        ["id"]
        .as_u64()
        .unwrap() as Id;
    run(&mut s, "fascia", json!({"roof": l, "edges": [0], "type": "Small"}));
    let lines = json!([
        [[4000, 0], [8000, 0]],
        [[8000, 0], [8000, 8000]],
        [[8000, 8000], [0, 8000]],
        [[0, 8000], [0, 4000]],
        [[0, 4000], [4000, 4000]],
        [[4000, 4000], [4000, 0]]
    ]);
    run(&mut s, "edit_boundary", json!({"id": l, "sketch": lines}));
    assert!(all(&s.model, l).iter().flatten().all(|q| q[1] <= 1e-6 && q[0] >= 4000.0 - 1e-6), "on what is left of the south edge");
}

#[test]
fn a_fascia_travels_with_its_edge_when_its_roof_is_moved_turned_or_mirrored() {
    // Each lands its edge on a line another edge had: the fascia goes with its own edge, not to the one now on its old line.
    let on = |boundary: Value, edge: usize, cmd: &str, p: Value| {
        let mut s = Session::new();
        cornice(&mut s);
        let id = run(&mut s, "roof", json!({"boundary": boundary, "slope": 30}))["id"].as_u64().unwrap() as Id;
        run(&mut s, "fascia", json!({"roof": id, "edges": [edge], "type": "Small"}));
        let mut p = p;
        p["ids"] = json!([id]);
        run(&mut s, cmd, p);
        let pts: Vec<P3> = all(&s.model, id).into_iter().flatten().collect();
        assert!(!pts.is_empty());
        (roof(&s.model, id).fascias[0].edges.clone(), pts)
    };
    let rect = json!([[0, 0], [6000, 0], [6000, 4000], [0, 4000]]);
    // Moved 4 m north: the north eave's fascia goes north with it.
    let (_, pts) = on(rect.clone(), 2, "move", json!({"by": [0, 4000]}));
    assert!(pts.iter().all(|q| q[1] >= 8000.0 - 1e-6), "{pts:?}");
    // An L moved: the same edge.
    let l = json!([[0, 0], [2000, 0], [2000, 2000], [4000, 2000], [4000, 6000], [0, 6000]]);
    let (edges, pts) = on(l, 2, "move", json!({"by": [2000, 2000]}));
    assert_eq!(edges, vec![2]);
    assert!(pts.iter().all(|q| q[0] >= 4000.0 - 1e-6 && q[0] <= 6100.0 && q[1] >= 3800.0 && q[1] <= 4000.0 + 1e-6), "{pts:?}");
    // Turned half round: the south eave's fascia is on the north now.
    let (_, pts) = on(rect.clone(), 0, "rotate", json!({"about": [3000, 2000], "angle": 180}));
    assert!(pts.iter().all(|q| q[1] >= 4000.0 - 1e-6), "{pts:?}");
    // Mirrored: the west eave's fascia is on the east.
    let (_, pts) = on(rect, 3, "mirror", json!({"axis": [[3000, 0], [3000, 1000]]}));
    assert!(pts.iter().all(|q| q[0] >= 6000.0 - 1e-6), "{pts:?}");
    // A square turned a quarter: the south eave's fascia is on the east.
    let square = json!([[0, 0], [4000, 0], [4000, 4000], [0, 4000]]);
    let (_, pts) = on(square, 0, "rotate", json!({"about": [2000, 2000], "angle": 90}));
    assert!(pts.iter().all(|q| q[0] >= 4000.0 - 1e-6), "{pts:?}");
}

#[test]
fn a_section_cuts_a_fascia_in_its_own_fill_never_banded_with_its_roofs_layers() {
    // A roof of three layers with the cornice round its eaves, cut across its south eave: the roof's cut is banded by its
    // layers, the fascia's (y -100 to 0, under the eave) is one region with nothing of the roof's drawn across it.
    use crate::render::{self, Part, Prim};
    let mut s = Session::new();
    cornice(&mut s);
    run(
        &mut s,
        "type",
        json!({"category": "roof", "name": "Slate on rafters", "layers": [
            {"material": "Ceramic tile", "thickness": 20, "function": "finish"},
            {"material": "Plaster", "thickness": 19, "function": "substrate"},
            {"material": "Concrete", "thickness": 200, "function": "structure"}]}),
    );
    let id = run(&mut s, "roof", json!({"boundary": [[0, 0], [4000, 0], [4000, 4000], [0, 4000]], "slope": 30, "type": "Slate on rafters"}))
        ["id"]
        .as_u64()
        .unwrap() as Id;
    run(&mut s, "fascia", json!({"roof": id, "type": "Small"}));
    let z = eave(&s.model, id);
    let sec = run(&mut s, "section", json!({"start": [2000, -1000], "end": [2000, 5000]}))["id"].as_u64().unwrap() as Id;
    run(&mut s, "detail", json!({"view": sec, "detail": "fine"}));
    let view = render::section_fit(&s.model, sec, 1200, 800);
    let d = render::section(&s.model, sec, view);
    // Along the section is y + 1000: the fascia is 900 to 1000 along, z - 200 to z.
    let inside = |p: P2| p.0 > 905.0 && p.0 < 995.0 && p.1 > z - 195.0 && p.1 < z - 5.0;
    let mut roofs = 0;
    let mut across = Vec::new();
    for ((p, o), part) in d.prims.iter().zip(&d.owners).zip(&d.parts) {
        if *part == Part::Text || *o != Some(id) {
            continue;
        }
        let rings: Vec<(Vec<(f32, f32)>, bool)> = match p {
            Prim::Line { pts, closed, .. } => vec![(pts.clone(), *closed)],
            Prim::Fill { rings, .. } => rings.iter().map(|r| (r.clone(), true)).collect(),
            _ => continue,
        };
        for (pts, closed) in rings {
            let mut pts: Vec<P2> = pts.iter().map(|q| view.mm(*q)).collect();
            if closed {
                pts.extend(pts.first().copied());
            }
            roofs += 1;
            across.extend(pts.windows(2).map(|w| P2((w[0].0 + w[1].0) / 2.0, (w[0].1 + w[1].1) / 2.0)).filter(|m| inside(*m)));
        }
    }
    assert!(roofs > 0, "the roof is cut");
    assert!(across.is_empty(), "nothing of the roof's layers drawn across the fascia: {across:?}");
}

#[test]
fn a_new_project_has_board_fascia_types_a_fascia_can_be_run_with_at_once() {
    use crate::language::Language;
    for language in Language::ALL {
        let m = Model::new_in("x", language);
        assert_eq!(m.check(), Ok(()), "{language:?}");
        assert_eq!(m.types.fascia.keys().map(String::as_str).collect::<Vec<_>>(), ["1x6", "1x8"], "{language:?}");
        assert_eq!(m.default_type("fascia"), Some("1x6"));
        for t in m.types.fascia.values() {
            assert!(m.materials.contains_key(&t.material), "{language:?}: {t:?}");
        }
    }
    let mut s = Session::new();
    let id = run(&mut s, "roof", json!({"boundary": [[0, 0], [4000, 0], [4000, 4000], [0, 4000]], "slope": 30}))["id"].as_u64().unwrap();
    // 3/4 in thick, hanging its whole depth under the edge it is run along and standing out from it.
    for (t, depth) in [("1x6", 5.5 * 25.4), ("1x8", 7.25 * 25.4)] {
        run(&mut s, "fascia", json!({"roof": id, "type": t}));
        let t = &s.model.types.fascia[t];
        let outline = &s.model.families[&t.profile].profile_regions(&t.profile_type, &Default::default()).unwrap()[0].outer;
        let (lo, hi) = outline.iter().fold((P2(f64::MAX, f64::MAX), P2(f64::MIN, f64::MIN)), |(lo, hi), q| {
            (P2(lo.0.min(q.0), lo.1.min(q.1)), P2(hi.0.max(q.0), hi.1.max(q.1)))
        });
        for (is, should) in [(lo.0, 0.0), (hi.0, 19.05), (lo.1, -depth), (hi.1, 0.0)] {
            assert!((is - should).abs() < 1e-6, "{t:?}: {outline:?}");
        }
    }
}

#[test]
fn fascia_starters_gives_a_project_without_them_the_board_types_and_keeps_what_it_has() {
    // A project from before the starters: neither the types nor their profile.
    let family = Model::new("x").types.fascia["1x6"].profile.clone();
    let bare = || {
        let mut m = Model::new("x");
        m.types.fascia.clear();
        m.families.remove(&family);
        m.sync_library();
        let mut s = Session::new();
        s.reset(m, None);
        s
    };
    let mut s = bare();
    assert!(s.model.types.fascia.is_empty() && !s.model.families.contains_key(&family));
    let before = s.history().len();
    assert_eq!(run(&mut s, "fascia_starters", json!({})), json!({"types": ["1x6", "1x8"]}));
    assert_eq!(s.history().len(), before + 1, "one step to undo");
    assert_eq!(s.model.types.fascia.len(), 2);
    assert_eq!(run(&mut s, "fascia_starters", json!({})), json!({"types": []}), "nothing missing");
    // A type of the project's own by one of the names stays as it is.
    let mut s = bare();
    cornice(&mut s);
    run(&mut s, "type", json!({"category": "fascia", "name": "1x6", "profile": "Cornice", "profile_type": "Small"}));
    assert_eq!(run(&mut s, "fascia_starters", json!({})), json!({"types": ["1x8"]}));
    assert_eq!(s.model.types.fascia["1x6"].profile, "Cornice");
    // A family of the project's by the board's name that isn't one is never taken for it.
    let mut s = bare();
    run(
        &mut s,
        "family",
        json!({"name": family, "category": "furniture", "types": {"A": {}},
               "forms": [{"profile": [[0, 0], [100, 0], [100, 100], [0, 100]], "from": 0, "to": 100}]}),
    );
    assert!(err(&mut s, "fascia_starters", json!({})).contains(&family));
    assert!(err(&mut s, "fascia_starters", json!({"x": 1})).contains('x'));
}

#[test]
fn a_fascia_with_no_type_named_takes_the_projects_first_and_says_what_to_do_where_there_is_none() {
    let mut s = Session::new();
    let id = run(&mut s, "roof", json!({"boundary": [[0, 0], [4000, 0], [4000, 4000], [0, 4000]], "slope": 30}))["id"].as_u64().unwrap();
    run(&mut s, "fascia", json!({"roof": id}));
    assert_eq!(roof(&s.model, id).fascias[0].type_name, "1x6");
    let e = err(&mut s, "fascia", json!({"roof": id, "type": "2x12"}));
    assert!(e.contains("2x12") && e.contains("there are: 1x6, 1x8"), "{e}");
    // A project with no fascia type: named or not, the refusal names both ways to one.
    let mut m = (*s.model).clone();
    m.types.fascia.clear();
    let Some(Element::Roof(r)) = m.elements.get_mut(id) else { panic!("no roof") };
    r.fascias.clear();
    m.sync_library();
    s.reset(m, None);
    for p in [json!({"roof": id}), json!({"roof": id, "type": "1x6"})] {
        let e = err(&mut s, "fascia", p);
        assert!(e.contains("fascia_starters") && e.contains("category: fascia") && !e.contains("there are: )"), "{e}");
    }
}

#[test]
fn the_fascia_tool_keeps_to_the_edge_the_run_is_on_unless_right_on_the_other() {
    use crate::fascia::{FasciaAt, eave_at, eave_for, eave_line};
    use crate::view3d::{Camera, Scene};
    let (mut s, id) = hip();
    // Seen from the south-east with the roof's top and bottom edges some 20 pixels apart.
    let fit = Scene::new(&s.model).fit(-60.0, 20.0, 1200, 800);
    let edge = |m: &Model, cam: &Camera, k, on| {
        let [a, b] = eave_line(m, id, k, on).unwrap().map(|p| cam.project(p));
        ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0)
    };
    let apart = |cam: &Camera| (edge(&s.model, cam, 0, FasciaAt::Bottom).1 - edge(&s.model, cam, 0, FasciaAt::Top).1).abs();
    let cam = Camera { scale: fit.scale * 20.0 / apart(&fit), ..fit };
    assert!((apart(&cam) - 20.0).abs() < 1.0, "{}", apart(&cam));
    let found = |s: &Session, k, on, off: f64, current| {
        let (x, y) = edge(&s.model, &cam, k, on);
        eave_for(&s.model, &cam, (x, y + off), 10.0, &|_| true, "Small", current).map(|(_, k, on)| (k, on))
    };
    // The nearest line alone is the top one here, and the next eave's fascia would miss at the corner.
    let (x, y) = edge(&s.model, &cam, 0, FasciaAt::Top);
    assert_eq!(eave_at(&s.model, &cam, (x, y + 5.0), 10.0, &|_| true), Some((id, 0, FasciaAt::Top)));
    // No fascia started: near the top, the underside; right on the top, the top.
    assert_eq!(found(&s, 0, FasciaAt::Top, 5.0, None), Some((0, FasciaAt::Bottom)));
    assert_eq!(found(&s, 0, FasciaAt::Top, 0.0, None), Some((0, FasciaAt::Top)));
    // Going on with a fascia on the top: near the next eave's underside, its top; right on the underside, that.
    run(&mut s, "fascia", json!({"roof": id, "type": "Small", "edges": [0], "at": "top"}));
    let current = Some((id, roof(&s.model, id).fascias[0].guid));
    assert_eq!(found(&s, 1, FasciaAt::Bottom, -5.0, current), Some((1, FasciaAt::Top)));
    assert_eq!(found(&s, 1, FasciaAt::Bottom, 0.0, current), Some((1, FasciaAt::Bottom)));
    // Near a fascia already there, that one, to be taken off, though no run is going on.
    assert_eq!(found(&s, 0, FasciaAt::Top, 5.0, None), Some((0, FasciaAt::Top)));
}

#[test]
fn a_fascia_hangs_from_a_two_cuts_face_square_to_the_slope_on_two_cut_square() {
    // Two Cut - Plumb: the fascia's top at the foot of the plumb face, Fascia Depth down from the roof's top at the edge.
    // Two Cut - Square: at the foot of the square face, in from the edge, its profile turned square to the slope.
    let (mut s, id) = hip();
    let thick = s.model.types.roof.get(&roof(&s.model, id).type_name).map_or(0.0, |t| t.thickness);
    let (sin, cos) = (30f64.to_radians().sin(), 30f64.to_radians().cos());
    let top = eave(&s.model, id) + thick / cos;
    run(&mut s, "fascia", json!({"roof": id, "type": "Small"}));
    run(&mut s, "modify", json!({"id": id, "rafter_cut": "two_cut_plumb", "fascia_depth": 100}));
    let tris = all(&s.model, id);
    let high = tris.iter().flatten().map(|q| q[2]).fold(f64::MIN, f64::max);
    assert!((high - (top - 100.0)).abs() < 1e-6, "under the plumb face: {high} vs {}", top - 100.0);
    assert!(has(&tris, [-100.0, -100.0, top - 100.0]), "mitred at the corner, as on a plumb eave");
    run(&mut s, "modify", json!({"id": id, "rafter_cut": "two_cut_square", "fascia_depth": 100}));
    let tris = all(&s.model, id);
    let (inward, z) = (100.0 * sin, top - 100.0 * cos);
    assert!(has(&tris, [inward, inward, z]), "its origin at the square face's foot, at the mitred corner");
    // The profile's outer top corner: 100 out along the slope's fall, square to the face.
    let out = [inward - 100.0 * cos, inward - 100.0 * cos, z - 100.0 * sin];
    assert!(tris.iter().flatten().any(|q| (q[2] - out[2]).abs() < 1e-6), "turned square to the slope: {out:?}");
    // What the tool lights is where the fascia hangs, and its length is its origin's path, in from the edge.
    let line = crate::fascia::eave_line(&s.model, id, 0, crate::fascia::FasciaAt::Bottom).unwrap();
    assert!(line.iter().all(|q| (q[1] - inward).abs() < 1e-6 && (q[2] - z).abs() < 1e-6), "{line:?}");
    assert!((crate::fascia::length(&s.model, id, 0) - 4.0 * (4000.0 - 2.0 * inward)).abs() < 1e-6);
    // Past the roof's thickness, both cuts are all of it: the fascia hangs where the plumb face or the square one ends.
    run(&mut s, "modify", json!({"id": id, "fascia_depth": 5000}));
    assert!(has(&all(&s.model, id), [thick * sin, thick * sin, top - thick * cos]));
    run(&mut s, "modify", json!({"id": id, "rafter_cut": "two_cut_plumb"}));
    assert!(has(&all(&s.model, id), [0.0, 0.0, top - thick / cos]), "at the underside, as a plumb cut's");
}
