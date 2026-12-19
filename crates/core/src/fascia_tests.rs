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

/// The profile family "Cornice": a 100 wide by 200 deep box hanging under its origin and standing out from it (type
/// `Small`), 150 by 300 (`Large`).
fn cornice(s: &mut Session) {
    run(
        s,
        "family",
        json!({"name": "Cornice", "category": "profile",
               "parameters": [{"name": "Depth", "kind": "length", "value": 100}, {"name": "Height", "kind": "length", "value": 200}],
               "types": {"Small": {}, "Large": {"Depth": 150, "Height": 300}},
               "profile": [{"start": [0, 0], "end": [0, "-Height"]}, {"start": [0, "-Height"], "end": ["Depth", "-Height"]},
                           {"start": ["Depth", "-Height"], "end": ["Depth", 0]}, {"start": ["Depth", 0], "end": [0, 0]}]}),
    );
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

fn roof(m: &Model, id: Id) -> &Roof {
    let Some(Element::Roof(r)) = m.elements.get(id) else { panic!("no roof {id}") };
    r
}

/// Roof `id`'s fascias' triangles, each as it is built.
fn fascias(m: &Model, id: Id) -> Vec<Vec<[P3; 3]>> {
    crate::fascia::built(m, id).into_iter().map(|b| b.tris).collect()
}

fn all(m: &Model, id: Id) -> Vec<[P3; 3]> {
    fascias(m, id).into_iter().flatten().collect()
}

fn has(tris: &[[P3; 3]], p: [f64; 3]) -> bool {
    tris.iter().flatten().any(|q| (0..3).all(|k| (q[k] - p[k]).abs() < 1e-6))
}

fn volume(tris: &[[P3; 3]]) -> f64 {
    use crate::view3d::{cross, dot};
    tris.iter().map(|[a, b, c]| dot(*a, cross(*b, *c)) / 6.0).sum()
}

/// The underside of roof `id`'s build-up at its eaves.
fn eave(m: &Model, id: Id) -> f64 {
    m.roof_eave_height(roof(m, id))
}

#[test]
fn a_fascia_round_a_hip_roof_hangs_under_its_eaves_and_mitres_at_every_corner() {
    let (mut s, id) = hip();
    let r = run(&mut s, "fascia", json!({"roof": id, "profile": "Cornice", "type": "Small"}));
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
fn a_fascia_runs_only_along_level_eaves() {
    let mut s = Session::new();
    cornice(&mut s);
    // A gable roof: its short ends (east 1, west 3) stand upright, rakes, not eaves.
    let id = run(&mut s, "roof", json!({"boundary": [[0, 0], [6000, 0], [6000, 4000], [0, 4000]], "slope": 30, "gables": [1, 3]}))["id"]
        .as_u64()
        .unwrap() as Id;
    let r = run(&mut s, "fascia", json!({"roof": id, "profile": "Cornice", "type": "Small"}));
    assert_eq!(r["edges"], json!([0, 2]));
    let e = err(&mut s, "fascia", json!({"roof": id, "edges": [1], "profile": "Cornice", "type": "Small"}));
    assert!(e.contains("rake") || e.contains("upright"), "{e}");
    let e = err(&mut s, "fascia", json!({"roof": id, "edges": [7], "profile": "Cornice", "type": "Small"}));
    assert!(e.contains("edge 7"), "{e}");
    // A free end, at the rake, is cut square to the run: nothing past the gable's line.
    assert!(all(&s.model, id).iter().flatten().all(|q| q[0] >= -1e-6 && q[0] <= 6000.0 + 1e-6));
    // A flat roof's edges are all level eaves.
    let flat = run(&mut s, "roof", json!({"boundary": [[10000, 0], [14000, 0], [14000, 4000], [10000, 4000]], "slope": 0}))["id"]
        .as_u64()
        .unwrap() as Id;
    let r = run(&mut s, "fascia", json!({"roof": flat, "profile": "Cornice", "type": "Small"}));
    assert_eq!(r["edges"], json!([0, 1, 2, 3]));
}

#[test]
fn separate_fascias_mitre_where_their_profiles_and_origins_meet_and_are_cut_square_where_they_dont() {
    // Two fascias on the one roof, each its own element, meeting at the south-east corner: the same, so they mitre.
    let (mut s, id) = hip();
    run(&mut s, "fascia", json!({"roof": id, "edges": [0], "profile": "Cornice", "type": "Small"}));
    run(&mut s, "fascia", json!({"roof": id, "edges": [1], "profile": "Cornice", "type": "Small"}));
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
        run(&mut s, "fascia", json!({"roof": id, "edges": [0], "profile": "Cornice", "type": "Small"}));
        let mut p = json!({"roof": id, "edges": [1], "profile": "Cornice", "type": "Small"});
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
    run(&mut s, "fascia", json!({"roof": a, "edges": [1], "profile": "Cornice", "type": "Small"}));
    run(&mut s, "fascia", json!({"roof": b, "edges": [0], "profile": "Cornice", "type": "Small"}));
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
    run(&mut s, "fascia", json!({"roof": id, "edges": [0], "profile": "Cornice", "type": "Small", "horizontal": 25, "vertical": -10}));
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
    run(&mut s, "fascia", json!({"roof": id, "edges": [0], "profile": "Cornice", "type": "Small", "flip": true}));
    assert!(all(&s.model, id).iter().flatten().all(|q| q[1] >= -1e-6));
    // At the top of the roof's edge instead of its underside.
    let (mut s, id) = hip();
    run(&mut s, "fascia", json!({"roof": id, "edges": [0], "profile": "Cornice", "type": "Small", "at": "top"}));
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
        let mut p = json!({"roof": id, "edges": [0], "profile": "Cornice", "type": "Small"});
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
        err(&mut s, "fascia", json!({"roof": id, "profile": "Cornice", "type": "Small", "angle": bad}));
    }
}

#[test]
fn a_fascia_reports_its_length_and_keeps_its_mark() {
    // Revit's Length: along the fascia's origin, round its mitres. A hip roof's four 4000 eaves, the origin 25 out.
    let (mut s, id) = hip();
    let r = run(&mut s, "fascia", json!({"roof": id, "profile": "Cornice", "type": "Small", "horizontal": 25, "mark": "F1"}));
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
    run(&mut s, "fascia", json!({"roof": id, "edges": [0], "profile": "Cornice", "type": "Small"}));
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
    run(&mut s, "fascia", json!({"roof": id, "profile": "Cornice", "type": "Small", "material": "Concrete"}));
    assert_eq!(crate::view3d::solids(&s.model).len(), before + 4, "one mesh for each run");
    let text = s.model.to_json().unwrap();
    let (back, left_out) = Model::read(&text).unwrap();
    assert!(left_out.is_empty(), "{left_out:?}");
    assert_eq!(roof(&back, id).fascias, roof(&s.model, id).fascias);
    run(&mut s, "family", json!({"name": "Cornice", "rename": "Crown"}));
    assert_eq!(roof(&s.model, id).fascias[0].profile, "Crown");
    assert_eq!(fascias(&s.model, id).len(), 4);
    // The profile can't be purged or removed while the fascia uses it.
    let purged = run(&mut s, "purge", json!({}));
    assert!(s.model.families.contains_key("Crown"), "{purged}");
}

#[test]
fn a_plan_draws_a_fascia_it_looks_down_on() {
    let (mut s, id) = hip();
    // The plan of the roof's own level, which looks down on its eaves.
    let level = roof(&s.model, id).level;
    let view = crate::render::View { angle: 0.0, scale: 0.2, cx: 2000.0, cy: 2000.0, width: 1600, height: 1200 };
    let count = |s: &Session| crate::render::draw(&s.model, level, view).owners.iter().filter(|o| **o == Some(id)).count();
    let without = count(&s);
    run(&mut s, "fascia", json!({"roof": id, "profile": "Cornice", "type": "Small"}));
    assert!(count(&s) > without, "the fascia's outline drawn with its roof");
}

#[test]
fn each_fascia_has_its_own_id_and_guid_and_is_named_by_either() {
    let (mut s, id) = hip();
    run(&mut s, "fascia", json!({"roof": id, "edges": [0], "profile": "Cornice", "type": "Small"}));
    let r = run(&mut s, "fascia", json!({"roof": id, "edges": [2], "profile": "Cornice", "type": "Small"}));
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
    let e = err(&mut s, "fascia", json!({"roof": id, "profile": "Nothing", "type": "Small"}));
    assert!(e.contains("Nothing"), "{e}");
    let e = err(&mut s, "fascia", json!({"roof": id, "profile": "Cornice", "type": "Huge"}));
    assert!(e.contains("Huge"), "{e}");
    let e = err(&mut s, "fascia", json!({"roof": id, "profile": "Cornice", "type": "Small", "material": "Unobtainium"}));
    assert!(e.contains("Unobtainium"), "{e}");
    let e = err(&mut s, "fascia", json!({"roof": id, "profile": "Cornice", "type": "Small", "edges": [0, 0]}));
    assert!(e.contains("twice"), "{e}");
    let e = err(&mut s, "fascia", json!({"roof": id, "profile": "Cornice", "type": "Small", "vertical": f64::MAX}));
    assert!(e.contains("vertical"), "{e}");
    let e = err(&mut s, "fascia", json!({"roof": id, "profile": "Cornice", "type": "Small", "at": "middle"}));
    assert!(e.contains("at"), "{e}");
    // Not on a wall, nor on a roof by extrusion, which has no eaves by footprint.
    let w = run(&mut s, "wall", json!({"points": [[0, 8000], [4000, 8000]]}))["ids"][0].clone();
    let e = err(&mut s, "fascia", json!({"roof": w, "profile": "Cornice", "type": "Small"}));
    assert!(e.contains("isn't a roof"), "{e}");
}

#[test]
fn a_roof_edited_under_its_fascia_keeps_it_and_builds_what_still_fits() {
    let (mut s, id) = hip();
    run(&mut s, "fascia", json!({"roof": id, "edges": [3], "profile": "Cornice", "type": "Small"}));
    // A gable made of the edge the fascia runs on: no error, the fascia kept, and nothing built there until it's an eave again.
    run(&mut s, "modify", json!({"id": id, "gables": [1, 3]}));
    assert_eq!(roof(&s.model, id).fascias.len(), 1);
    assert!(fascias(&s.model, id).is_empty());
    run(&mut s, "modify", json!({"id": id, "gables": []}));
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
    vec![
        ("fascia", json!({"roof": roof, "profile": "Fascia Board", "type": "A"})),
        ("fascia", json!({"roof": roof, "edges": [0, 1], "profile": "Fascia Board", "type": "A", "at": "top"})),
        ("fascia", json!({"roof": roof, "edges": [1e300], "profile": "Fascia Board", "type": "A"})),
        ("fascia", json!({"roof": roof, "edges": [-1], "profile": "Fascia Board", "type": "A"})),
        ("fascia", json!({"roof": roof, "edges": "all", "profile": "Fascia Board", "type": "A"})),
        ("fascia", json!({"roof": roof, "profile": "Fascia Board", "type": "A", "horizontal": 1e300, "vertical": -1e300})),
        ("fascia", json!({"roof": roof, "profile": "Fascia Board", "type": "A", "horizontal": f64::NAN, "flip": 3})),
        ("fascia", json!({"roof": roof, "profile": "Fascia Board", "type": "B", "material": "Nothing"})),
        ("fascia", json!({"roof": 100000, "profile": "", "type": ""})),
        ("fascia", json!({"roof": "x", "profile": 5})),
        ("fascia_modify", json!({"roof": roof, "fascia": 0, "edges": [0, 0, 0]})),
        ("fascia_modify", json!({"roof": roof, "fascia": 0, "edges": []})),
        ("fascia_modify", json!({"roof": roof, "fascia": 0, "horizontal": 1e9, "type": "Z"})),
        ("fascia_modify", json!({"roof": roof, "fascia": 1e300, "flip": true})),
        ("fascia_modify", json!({"roof": roof, "fascia": "not a guid", "vertical": 5})),
        ("fascia_modify", json!({"roof": roof, "fascia": {"id": 1}})),
        ("fascia", json!({"roof": roof, "profile": "Fascia Board", "type": "A", "angle": 1e300, "upside_down": "yes"})),
        ("fascia", json!({"roof": roof, "profile": "Fascia Board", "type": "A", "angle": -720, "mark": 5})),
        ("fascia_modify", json!({"roof": roof, "fascia": 0, "angle": f64::INFINITY, "mark": "M"})),
        ("fascia_modify", json!({"roof": roof, "fascia": 0, "upside_down": true, "angle": 359.9})),
        ("fascia", json!({"roof": roof, "profile": "Fascia Board", "type": "A", "at": {"layer": 1}})),
        ("fascia_modify", json!({"roof": roof, "fascia": 0, "at": "middle"})),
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
    let mut refused = None;
    for k in 0..crate::fascia::MAX_FASCIAS {
        match s.execute("fascia", &json!({"roof": id, "profile": "Round", "type": "A", "vertical": -(k as f64) * 10.0})) {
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
