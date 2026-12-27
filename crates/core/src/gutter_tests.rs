//! Gutters: a project's profile family carried along a roof's level eaves (`gutter`), hung on the edge given as Revit hangs
//! one on the edge clicked: the roof's edge at its underside or top, or a corner of the fascia that runs there. A gutter
//! follows its roof and its fascia, mitres only with the same gutter wherever their origins meet, never with a fascia, is cut
//! square where it doesn't, draws in 3D and in plan, saves and reads again, follows its profile's rename, and is refused
//! where it can't be.

use serde_json::{Value, json};

use crate::engine::Session;
use crate::gutter::GutterOn;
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

/// The profile families "Cornice", a 100 wide by 200 deep box hanging under its origin and standing out from it (type
/// `Small`; `Large` 150 by 300), and "Gutter", a 125 wide by 100 deep box the same way (type `K5`; `K6` 150 by 110); a
/// fascia type of each Cornice type and a gutter type of each Gutter type, named as it, a gutter type "K5 Concrete" of
/// K5 in concrete, and a fascia type "K5 Fascia" of the gutter's profile.
fn profiles(s: &mut Session) {
    for (name, types) in [
        ("Cornice", json!({"Small": {"Depth": 100, "Height": 200}, "Large": {"Depth": 150, "Height": 300}})),
        ("Gutter", json!({"K5": {"Depth": 125, "Height": 100}, "K6": {"Depth": 150, "Height": 110}})),
    ] {
        run(
            s,
            "family",
            json!({"name": name, "category": "profile",
                   "parameters": [{"name": "Depth", "kind": "length", "value": 100}, {"name": "Height", "kind": "length", "value": 100}],
                   "types": types,
                   "profile": [{"start": [0, 0], "end": [0, "-Height"]}, {"start": [0, "-Height"], "end": ["Depth", "-Height"]},
                               {"start": ["Depth", "-Height"], "end": ["Depth", 0]}, {"start": ["Depth", 0], "end": [0, 0]}]}),
        );
    }
    for t in ["Small", "Large"] {
        run(s, "type", json!({"category": "fascia", "name": t, "profile": "Cornice", "profile_type": t}));
    }
    for t in ["K5", "K6"] {
        run(s, "type", json!({"category": "gutter", "name": t, "profile": "Gutter", "profile_type": t}));
    }
    run(s, "type", json!({"category": "gutter", "name": "K5 Concrete", "profile": "Gutter", "profile_type": "K5", "material": "Concrete"}));
    run(s, "type", json!({"category": "fascia", "name": "K5 Fascia", "profile": "Gutter", "profile_type": "K5"}));
}

/// A 4 m square hip roof, 30°, with no overhang past its boundary (its edges south 0, east 1, north 2, west 3), and the
/// profile families of [`profiles`].
fn hip() -> (Session, Id) {
    let mut s = Session::new();
    profiles(&mut s);
    let id =
        run(&mut s, "roof", json!({"boundary": [[0, 0], [4000, 0], [4000, 4000], [0, 4000]], "slope": 30}))["id"].as_u64().unwrap() as Id;
    (s, id)
}

fn roof(m: &Model, id: Id) -> &Roof {
    let Some(Element::Roof(r)) = m.elements.get(id) else { panic!("no roof {id}") };
    r
}

/// Roof `id`'s gutters' triangles, each run as it is built.
fn gutters(m: &Model, id: Id) -> Vec<Vec<[P3; 3]>> {
    crate::gutter::built(m, id).into_iter().map(|b| b.tris).collect()
}

fn all(m: &Model, id: Id) -> Vec<[P3; 3]> {
    gutters(m, id).into_iter().flatten().collect()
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
fn a_gutter_hangs_off_the_fascia_round_a_hip_roof_and_mitres_at_every_corner() {
    let (mut s, id) = hip();
    run(&mut s, "fascia", json!({"roof": id, "type": "Small"}));
    let r = run(&mut s, "gutter", json!({"roof": id, "type": "K5", "on": "fascia"}));
    assert_eq!(r["edges"], json!([0, 1, 2, 3]), "every level eave, when no edge is named");
    // Its length, Revit's: along the four eaves, as the command and the roof's `elements` say.
    assert!((r["length"].as_f64().unwrap() - 16000.0).abs() < 1e-6, "{r}");
    let shown = crate::commands::element_json(&s.model, id);
    assert!((shown["gutters"][0]["length"].as_f64().unwrap_or_default() - 16000.0).abs() < 1e-6, "{shown}");
    assert!(shown["gutters"][0]["guid"].is_string(), "{shown}");
    let z = eave(&s.model, id);
    let tris = all(&s.model, id);
    // On the fascia's outer top corner: out from 100 to 225 past the roof's edge, from the deck's underside down by 100.
    assert!(tris.iter().flatten().all(|q| q[2] <= z + 1e-6 && q[2] >= z - 100.0 - 1e-6));
    assert!(
        tris.iter().flatten().all(|q| q[1] <= -100.0 + 1e-6 || q[1] >= 4100.0 - 1e-6 || q[0] <= -100.0 + 1e-6 || q[0] >= 4100.0 - 1e-6)
    );
    for p in [[-225.0, -225.0, z], [4225.0, -225.0, z], [4225.0, 4225.0, z - 100.0], [-225.0, 4225.0, z]] {
        assert!(has(&tris, p), "reaches the corner {p:?}");
    }
    // Together they are the profile carried round the outside of the fascia.
    let ring = 4450.0_f64.powi(2) - 4200.0_f64.powi(2);
    let total = volume(&tris);
    assert!((total - ring * 100.0).abs() < 1.0, "{total} against {}", ring * 100.0);
}

#[test]
fn a_gutter_hangs_on_the_edge_it_is_given_the_roofs_underside_or_top_or_a_fascias_corner() {
    let (mut s, id) = hip();
    let z = eave(&s.model, id);
    // At the roof's edge, at its underside, by default.
    run(&mut s, "gutter", json!({"roof": id, "edges": [0], "type": "K5"}));
    let f = all(&s.model, id);
    assert!(f.iter().flatten().all(|q| q[1] <= 1e-6 && q[1] >= -125.0 - 1e-6), "on the roof's edge");
    assert!(f.iter().flatten().all(|q| q[2] <= z + 1e-6 && q[2] >= z - 100.0 - 1e-6), "under it");
    // At its top: up by the roof's build-up, measured plumb over the eave.
    run(&mut s, "gutter_modify", json!({"roof": id, "gutter": 0, "on": "top"}));
    let top = s.model.roof_rise(roof(&s.model, id), &crate::walls::Plane { z: 0.0, g: crate::geom::P2(0.0, 30f64.to_radians().tan()) });
    let hi = all(&s.model, id).iter().flatten().map(|q| q[2]).fold(f64::MIN, f64::max);
    assert!((hi - (z + top)).abs() < 1e-6, "{hi} against {}", z + top);
    // On a fascia where none runs: refused, saying which eave has none; once one runs there, on its outermost corner.
    let e = err(&mut s, "gutter_modify", json!({"roof": id, "gutter": 0, "on": "fascia"}));
    assert!(e.contains("no fascia") && e.contains("edge 0"), "{e}");
    run(&mut s, "fascia", json!({"roof": id, "edges": [0], "type": "Small"}));
    run(&mut s, "gutter_modify", json!({"roof": id, "gutter": 0, "on": "fascia"}));
    assert!(all(&s.model, id).iter().flatten().all(|q| q[1] <= -100.0 + 1e-6 && q[2] <= z + 1e-6), "on the fascia's outer top edge");
    // Each corner of the fascia's outline is an edge it may hang on: the one at its bottom, 100 out and 200 down.
    let corners = crate::fascia::corners(&s.model, roof(&s.model, id), 0);
    let low = corners.iter().position(|q| (q.0 - 100.0).abs() < 1e-6 && (q.1 - (z - 200.0)).abs() < 1e-6).expect("the outer bottom corner");
    run(&mut s, "gutter_modify", json!({"roof": id, "gutter": 0, "corner": low}));
    let f = all(&s.model, id);
    assert!(f.iter().flatten().all(|q| q[2] <= z - 200.0 + 1e-6 && q[2] >= z - 300.0 - 1e-6), "under the fascia's bottom");
    // A corner is a fascia's, and one the fascia hasn't is refused, saying how many it has; the bottom edge again, on the
    // roof's edge.
    let e = err(&mut s, "gutter_modify", json!({"roof": id, "gutter": 0, "on": "bottom"}));
    assert!(e.contains("corner"), "{e}");
    let e = err(&mut s, "gutter_modify", json!({"roof": id, "gutter": 0, "corner": 40}));
    assert!(e.contains("corner 40") && e.contains(&format!("{} corners", corners.len())), "{e}");
    run(&mut s, "gutter_modify", json!({"roof": id, "gutter": 0, "on": "bottom", "corner": null}));
    assert!(all(&s.model, id).iter().flatten().all(|q| q[1] <= 1e-6 && q[1] >= -125.0 - 1e-6));
    let e = err(&mut s, "gutter_modify", json!({"roof": id, "gutter": 0, "on": "soffit"}));
    assert!(e.contains("on"), "{e}");
}

#[test]
fn a_gutter_follows_its_fascias_size() {
    let (mut s, id) = hip();
    run(&mut s, "fascia", json!({"roof": id, "edges": [0], "type": "Small", "horizontal": 20}));
    run(&mut s, "gutter", json!({"roof": id, "edges": [0], "type": "K5", "on": "fascia"}));
    let z = eave(&s.model, id);
    // The fascia's outer face, 20 out and 100 deep: the gutter from 120 to 245 out.
    assert!(all(&s.model, id).iter().flatten().all(|q| q[1] <= -120.0 + 1e-6 && q[1] >= -245.0 - 1e-6));
    // The fascia made larger and lowered: the gutter goes out with it, and down to its top.
    run(&mut s, "fascia_modify", json!({"roof": id, "fascia": 0, "type": "Large", "horizontal": 0, "vertical": -40}));
    let f = all(&s.model, id);
    assert!(f.iter().flatten().all(|q| q[1] <= -150.0 + 1e-6 && q[1] >= -275.0 - 1e-6), "out past the larger fascia");
    assert!(f.iter().flatten().all(|q| q[2] <= z - 40.0 + 1e-6 && q[2] >= z - 140.0 - 1e-6), "at its top");
    // The fascia taken off: as in Revit, the gutter hung on it goes with it, and the command says so.
    let r = run(&mut s, "fascia_remove", json!({"roof": id, "fascia": 0}));
    let w = r["warning"].as_str().unwrap_or_default();
    assert!(w.contains("gutter 0") && w.contains("deleted"), "{r}");
    assert!(roof(&s.model, id).gutters.is_empty());
    assert!(all(&s.model, id).is_empty());
}

#[test]
fn gutters_mitre_only_with_the_same_gutter_where_their_origins_meet() {
    // Two gutters meeting at the south-east corner, the same: they mitre.
    let (mut s, id) = hip();
    run(&mut s, "gutter", json!({"roof": id, "edges": [0], "type": "K5"}));
    run(&mut s, "gutter", json!({"roof": id, "edges": [1], "type": "K5"}));
    let z = eave(&s.model, id);
    let g = gutters(&s.model, id);
    assert!(has(&g[0], [4125.0, -125.0, z]) && has(&g[1], [4125.0, -125.0, z]), "mitred at the corner");
    // Another type, an offset, a flip or an angle: each is cut square at the roof's corner.
    for other in [
        json!({"type": "K6"}),
        json!({"vertical": -30}),
        json!({"horizontal": 10}),
        json!({"flip": true}),
        json!({"angle": 10}),
        json!({"upside_down": true}),
    ] {
        let (mut s, id) = hip();
        run(&mut s, "gutter", json!({"roof": id, "edges": [0], "type": "K5"}));
        let mut p = json!({"roof": id, "edges": [1], "type": "K5"});
        for (k, v) in other.as_object().unwrap() {
            p[k] = v.clone();
        }
        run(&mut s, "gutter", p.clone());
        let g = gutters(&s.model, id);
        assert!(has(&g[0], [4000.0, -125.0, z]), "{p}: square at the corner");
        assert!(!g[0].iter().flatten().any(|q| q[0] > 4000.0 + 1e-6), "{p}: nothing past it");
        run(
            &mut s,
            "gutter_modify",
            json!({"roof": id, "gutter": 1, "type": "K5", "vertical": 0, "horizontal": 0, "flip": false, "angle": 0, "upside_down": false}),
        );
        assert!(has(&gutters(&s.model, id)[0], [4125.0, -125.0, z]), "{p}: mitred once in line");
    }
    // A fascia on the next edge, though its profile is the gutter's: a gutter never mitres with a fascia.
    let (mut s, id) = hip();
    run(&mut s, "gutter", json!({"roof": id, "edges": [0], "type": "K5"}));
    run(&mut s, "fascia", json!({"roof": id, "edges": [1], "type": "K5 Fascia"}));
    assert!(!all(&s.model, id).iter().flatten().any(|q| q[0] > 4000.0 + 1e-6), "square, not mitred with the fascia");
    // Nor does a gutter on two fascias set out differently, whose corners, and so its origins, stand apart.
    let (mut s, id) = hip();
    run(&mut s, "fascia", json!({"roof": id, "edges": [0], "type": "Small"}));
    run(&mut s, "fascia", json!({"roof": id, "edges": [1], "type": "Small", "horizontal": 50}));
    run(&mut s, "gutter", json!({"roof": id, "edges": [0, 1], "type": "K5", "on": "fascia"}));
    let g = gutters(&s.model, id);
    assert!(!g[0].iter().flatten().any(|q| q[0] > 4100.0 + 1e-6), "square at the fascia's end");
}

#[test]
fn gutters_on_two_roofs_mitre_where_their_origins_meet() {
    let mut s = Session::new();
    profiles(&mut s);
    let flat = |s: &mut Session, b: Value| run(s, "roof", json!({"boundary": b, "slope": 0}))["id"].as_u64().unwrap() as Id;
    let a = flat(&mut s, json!([[0, 0], [4000, 0], [4000, 4000], [0, 4000]]));
    let b = flat(&mut s, json!([[4000, 4000], [8000, 4000], [8000, 8000], [4000, 8000]]));
    run(&mut s, "gutter", json!({"roof": a, "edges": [1], "type": "K5"}));
    run(&mut s, "gutter", json!({"roof": b, "edges": [0], "type": "K5"}));
    let z = eave(&s.model, a);
    assert!(has(&all(&s.model, a), [4125.0, 3875.0, z]), "{:?}", all(&s.model, a));
    assert!(has(&all(&s.model, b), [4125.0, 3875.0, z]));
    run(&mut s, "modify", json!({"id": b, "offset": 300}));
    assert!(has(&all(&s.model, a), [4125.0, 4000.0, z]));
}

#[test]
fn a_gutter_follows_its_roof_and_its_offsets_angle_and_flip() {
    let (mut s, id) = hip();
    run(&mut s, "gutter", json!({"roof": id, "edges": [0], "type": "K5", "horizontal": 25, "vertical": -10}));
    let z = eave(&s.model, id);
    let f = all(&s.model, id);
    assert!(f.iter().flatten().all(|q| q[1] <= -25.0 + 1e-6 && q[1] >= -150.0 - 1e-6), "out by its horizontal offset");
    assert!(f.iter().flatten().all(|q| q[2] <= z - 10.0 + 1e-6 && q[2] >= z - 110.0 - 1e-6), "down by its vertical one");
    run(&mut s, "modify", json!({"id": id, "offset": 500}));
    let z2 = eave(&s.model, id);
    assert!(all(&s.model, id).iter().flatten().all(|q| q[2] <= z2 - 10.0 + 1e-6 && q[2] >= z2 - 110.0 - 1e-6));
    // Flipped, it stands back under the roof.
    let (mut s, id) = hip();
    run(&mut s, "gutter", json!({"roof": id, "edges": [0], "type": "K5", "flip": true}));
    assert!(all(&s.model, id).iter().flatten().all(|q| q[1] >= -1e-6));
    // Turned 90° about its origin (counter-clockwise, looking along the run): the box out and down now stands out and up.
    let (mut s, id) = hip();
    run(&mut s, "gutter", json!({"roof": id, "edges": [0], "type": "K5", "angle": 90}));
    let z = eave(&s.model, id);
    let f = all(&s.model, id);
    assert!(f.iter().flatten().all(|q| q[2] >= z - 1e-6 && q[2] <= z + 125.0 + 1e-6), "{f:?}");
    let e = err(&mut s, "gutter", json!({"roof": id, "type": "K5", "angle": 400}));
    assert!(e.contains("angle"), "{e}");
    // Upside down (Revit's Flip About Horizontal Axis): mirrored across its x axis, so it stands up from its origin.
    let (mut s, id) = hip();
    run(&mut s, "gutter", json!({"roof": id, "edges": [0], "type": "K5", "upside_down": true, "mark": "G-1"}));
    let z = eave(&s.model, id);
    let f = all(&s.model, id);
    assert!(f.iter().flatten().all(|q| q[2] >= z - 1e-6 && q[2] <= z + 100.0 + 1e-6 && q[1] <= 1e-6 && q[1] >= -125.0 - 1e-6), "{f:?}");
    assert_eq!(roof(&s.model, id).gutters[0].mark, "G-1");
}

#[test]
fn a_gutter_draws_in_3d_and_in_plan_saves_reads_again_and_follows_its_profiles_rename() {
    let (mut s, id) = hip();
    let before = crate::view3d::solids(&s.model).len();
    run(&mut s, "gutter", json!({"roof": id, "type": "K5 Concrete"}));
    assert_eq!(crate::view3d::solids(&s.model).len(), before + 4, "one mesh for each run");
    let (back, left_out) = Model::read(&s.model.to_json().unwrap()).unwrap();
    assert!(left_out.is_empty(), "{left_out:?}");
    assert_eq!(roof(&back, id).gutters, roof(&s.model, id).gutters);
    run(&mut s, "family", json!({"name": "Gutter", "rename": "Ogee Gutter"}));
    assert_eq!(s.model.types.gutter["K5 Concrete"].profile, "Ogee Gutter");
    assert_eq!(gutters(&s.model, id).len(), 4);
    run(&mut s, "purge", json!({}));
    assert!(s.model.families.contains_key("Ogee Gutter"), "kept while a gutter uses it");
    // The plan of the roof's level looks down on it.
    let level = roof(&s.model, id).level;
    let view = crate::render::View { angle: 0.0, scale: 0.2, cx: 2000.0, cy: 2000.0, width: 1600, height: 1200 };
    let count = |s: &Session| crate::render::draw(&s.model, level, view).owners.iter().filter(|o| **o == Some(id)).count();
    let with = count(&s);
    run(&mut s, "gutter_remove", json!({"roof": id, "gutter": 0}));
    assert!(count(&s) < with, "the gutter's outline drawn with its roof");
}

#[test]
fn each_gutter_has_its_own_id_and_guid_and_is_named_by_either() {
    let (mut s, id) = hip();
    run(&mut s, "gutter", json!({"roof": id, "edges": [0], "type": "K5"}));
    let r = run(&mut s, "gutter", json!({"roof": id, "edges": [2], "type": "K5"}));
    assert_eq!(r["gutter"], json!(1));
    let g = roof(&s.model, id).gutters.clone();
    assert!(!crate::ids::unset(&g[1].id) && !g[1].guid.is_nil() && g[0].guid != g[1].guid);
    run(&mut s, "gutter_modify", json!({"roof": id, "gutter": g[1].guid.to_string(), "edges": [2, 3]}));
    assert_eq!(roof(&s.model, id).gutters[1].edges, vec![2, 3]);
    run(&mut s, "gutter_remove", json!({"roof": id, "gutter": g[0].id}));
    let left = &roof(&s.model, id).gutters;
    assert_eq!((left.len(), left[0].guid), (1, g[1].guid));
    let parts = crate::library::element_parts(s.model.elements.get(id).unwrap());
    assert!(parts.iter().any(|p| p.0 == "gutter" && p.3 == g[1].guid), "{parts:?}");
    let (back, _) = Model::read(&s.model.to_json().unwrap()).unwrap();
    assert_eq!(roof(&back, id).gutters[0].guid, g[1].guid);
}

#[test]
fn a_gutter_names_a_profile_family_of_the_project_and_runs_along_level_eaves() {
    let (mut s, id) = hip();
    // A gutter is of a gutter type, as Revit's, which holds the profile family's type and the material.
    let e = err(&mut s, "gutter", json!({"roof": id, "type": "Nothing"}));
    assert!(e.contains("Nothing") && e.contains("K5"), "names the gutter types there are: {e}");
    let e = err(&mut s, "gutter", json!({"roof": id, "type": "K5", "profile": "Gutter"}));
    assert!(e.contains("profile"), "the profile is the type's: {e}");
    let e = err(&mut s, "gutter", json!({"roof": id, "type": "K5", "material": "Concrete"}));
    assert!(e.contains("material"), "the material is the type's: {e}");
    for (bad, what) in [
        (json!({"profile": "Nothing", "profile_type": "K5"}), "Nothing"),
        (json!({"profile": "Gutter", "profile_type": "K9"}), "K9"),
        (json!({"profile": "Gutter", "profile_type": "K5", "material": "Unobtainium"}), "Unobtainium"),
    ] {
        let mut p = json!({"category": "gutter", "name": "Bad"});
        for (k, v) in bad.as_object().unwrap() {
            p[k] = v.clone();
        }
        let e = err(&mut s, "type", p);
        assert!(e.contains(what), "{e}");
    }
    // Edit Type changes every gutter of it: a gutter of K5 made of K6's profile is K6's size.
    run(&mut s, "gutter", json!({"roof": id, "edges": [0], "type": "K5"}));
    run(&mut s, "type", json!({"category": "gutter", "name": "K5", "profile_type": "K6"}));
    assert!(all(&s.model, id).iter().flatten().any(|q| (q[1] + 150.0).abs() < 1e-6), "150 out, as K6");
    run(&mut s, "gutter_remove", json!({"roof": id, "gutter": 0}));
    let e = err(&mut s, "gutter", json!({"roof": id, "type": "K5", "edges": [0, 0]}));
    assert!(e.contains("twice"), "{e}");
    let e = err(&mut s, "gutter", json!({"roof": id, "type": "K5", "vertical": f64::MAX}));
    assert!(e.contains("vertical"), "{e}");
    let w = run(&mut s, "wall", json!({"points": [[0, 8000], [4000, 8000]]}))["ids"][0].clone();
    let e = err(&mut s, "gutter", json!({"roof": w, "type": "K5"}));
    assert!(e.contains("isn't a roof"), "{e}");
    // A gable's rakes aren't eaves.
    let g =
        run(&mut s, "roof", json!({"boundary": [[0, 0], [6000, 0], [6000, 4000], [0, 4000]], "slope": 30, "gables": [1, 3]}))["id"].clone();
    assert_eq!(run(&mut s, "gutter", json!({"roof": g, "type": "K5"}))["edges"], json!([0, 2]));
    let e = err(&mut s, "gutter", json!({"roof": g, "edges": [1], "type": "K5"}));
    assert!(e.contains("rake"), "{e}");
}

#[test]
fn the_same_gutter_runs_along_an_eave_once_and_its_offsets_stay_near_its_edge() {
    let (mut s, id) = hip();
    run(&mut s, "gutter", json!({"roof": id, "edges": [0, 1], "type": "K5"}));
    // The same gutter on an eave it already runs along: two would lie in one another.
    let e = err(&mut s, "gutter", json!({"roof": id, "edges": [1, 2], "type": "K5"}));
    assert!(e.contains("edge 1") && e.contains("gutter 0"), "{e}");
    // Another gutter there, or the same one on the other eaves, is fine.
    run(&mut s, "gutter", json!({"roof": id, "edges": [1], "type": "K6"}));
    run(&mut s, "gutter", json!({"roof": id, "edges": [2, 3], "type": "K5"}));
    let e = err(&mut s, "gutter_modify", json!({"roof": id, "gutter": 2, "edges": [0, 2]}));
    assert!(e.contains("edge 0"), "{e}");
    // An offset is a gutter moved off its edge, not somewhere else in the model.
    let cap = crate::gutter::MAX_OFFSET;
    for k in ["horizontal", "vertical"] {
        let e = err(&mut s, "gutter_modify", json!({"roof": id, "gutter": 0, k: -cap - 1.0}));
        assert!(e.contains(k) && e.contains(&cap.to_string()), "{e}");
        run(&mut s, "gutter_modify", json!({"roof": id, "gutter": 0, k: -cap}));
    }
    let e = err(&mut s, "gutter", json!({"roof": id, "edges": [0], "type": "K6", "vertical": -50000}));
    assert!(e.contains("vertical"), "{e}");
}

#[test]
fn a_gutter_on_a_fascia_goes_from_each_eave_the_fascia_leaves_as_in_revit() {
    let (mut s, id) = hip();
    run(&mut s, "fascia", json!({"roof": id, "edges": [0, 1, 2], "type": "Small"}));
    run(&mut s, "gutter", json!({"roof": id, "edges": [0, 1, 2], "type": "K5", "on": "fascia"}));
    run(&mut s, "gutter", json!({"roof": id, "edges": [0, 1], "type": "K6"}));
    // The fascia off one eave (Remove Segments): the gutter on it leaves that eave; the one on the roof's edge stays.
    run(&mut s, "fascia_modify", json!({"roof": id, "fascia": 0, "edges": [1, 2]}));
    let g = &roof(&s.model, id).gutters;
    assert_eq!((g[0].edges.clone(), g[1].edges.clone()), (vec![1, 2], vec![0, 1]));
    // Another fascia still on an eave holds the gutter there.
    run(&mut s, "fascia", json!({"roof": id, "edges": [1], "type": "Large", "vertical": -400}));
    run(&mut s, "fascia_modify", json!({"roof": id, "fascia": 0, "edges": [2]}));
    assert_eq!(roof(&s.model, id).gutters[0].edges, vec![1, 2]);
    // Its last fascia gone, the gutter goes; undone, both come back.
    run(&mut s, "fascia_remove", json!({"roof": id, "fascia": 0}));
    run(&mut s, "fascia_remove", json!({"roof": id, "fascia": 0}));
    let g = &roof(&s.model, id).gutters;
    assert_eq!((g.len(), g[0].type_name.as_str()), (1, "K6"), "only the gutter on the roof's edge is left");
    run(&mut s, "undo", json!({}));
    assert_eq!(roof(&s.model, id).gutters.len(), 2);
}

#[test]
fn a_gutter_keeps_to_its_eaves_when_its_roofs_footprint_changes() {
    let (mut s, id) = hip();
    run(&mut s, "gutter", json!({"roof": id, "edges": [2], "type": "K5", "mark": "north"}));
    // The south edge cut in two: the north eave is edge 3 now, and the gutter goes with it.
    run(&mut s, "modify", json!({"id": id, "boundary": [[0, 0], [2000, 0], [4000, 0], [4000, 4000], [0, 4000]]}));
    assert_eq!(roof(&s.model, id).gutters[0].edges, vec![3]);
    assert!((crate::gutter::length(&s.model, id, 0) - 4000.0).abs() < 1e-6);
    assert!(all(&s.model, id).iter().flatten().all(|q| q[1] >= 4000.0 - 1e-6), "still along the north eave");
    // Undone, it is back on edge 2.
    run(&mut s, "undo", json!({}));
    assert_eq!(roof(&s.model, id).gutters[0].edges, vec![2]);
}

#[test]
fn gutters_are_the_roofs_subcategory_a_view_shows_or_hides() {
    // As Revit's Roofs > Gutters, in Visibility/Graphics and Object Styles.
    let subs: Vec<&str> = crate::graphics::subcategories("roof").map(|s| s.key).collect();
    assert!(subs.contains(&"roofgutter"), "{subs:?}");
    let (mut s, id) = hip();
    run(&mut s, "fascia", json!({"roof": id, "type": "Small"}));
    run(&mut s, "gutter", json!({"roof": id, "type": "K5", "on": "fascia"}));
    let drawn = |s: &Session| {
        let look = crate::graphics::Look::of_3d(&s.model);
        crate::view3d::shaded(&s.model).into_iter().filter(|x| x.owner() == id && look.forms_show(x.vis(), false)).count()
    };
    let all = drawn(&s);
    run(&mut s, "graphics", json!({"view": "{3D}", "hide": ["roofgutter"]}));
    assert_eq!(drawn(&s), all - 4, "the gutter's four runs hidden, the roof and its fascias kept");
    run(&mut s, "graphics", json!({"view": "{3D}", "show": ["roofgutter"], "hide": ["rooffascia"]}));
    assert_eq!(drawn(&s), all - 4, "the fascias hidden, the gutters kept");
    // In plan too.
    let level = roof(&s.model, id).level;
    let view = crate::render::View { angle: 0.0, scale: 0.2, cx: 2000.0, cy: 2000.0, width: 1600, height: 1200 };
    let count = |s: &Session| crate::render::draw(&s.model, level, view).owners.iter().filter(|o| **o == Some(id)).count();
    let shown = count(&s);
    let name = s.model.view_name(level).unwrap().to_string();
    run(&mut s, "graphics", json!({"view": name, "hide": ["roofgutter"]}));
    let after = count(&s);
    assert!(after < shown, "hidden in the plan: {shown} then {after}");
}

#[test]
fn a_gutter_schedule_lists_each_gutter_with_its_type_length_and_mark() {
    // As Revit's Gutters in a schedule: a row for each gutter, of its roof.
    let (mut s, id) = hip();
    run(&mut s, "gutter", json!({"roof": id, "type": "K5", "mark": "G1"}));
    run(&mut s, "gutter", json!({"roof": id, "edges": [0], "type": "K6", "mark": "G2"}));
    let table = run(&mut s, "schedule", json!({"name": "Gutters", "category": "gutter"}));
    let text = table.to_string();
    for want in ["G1", "G2", "K5", "K6", "Length", "Mark"] {
        assert!(text.contains(want), "{want}: {text}");
    }
    let t = crate::schedule::table(&s.model, &crate::model::Schedule { of: "gutter".into(), ..Default::default() }).unwrap();
    assert_eq!(t.rows.len(), 2);
    assert!(t.ids.iter().all(|ids| ids == &vec![id]), "each row picks its roof");
}

#[test]
fn a_roof_edited_under_its_gutter_keeps_it_and_builds_what_still_fits() {
    let (mut s, id) = hip();
    run(&mut s, "gutter", json!({"roof": id, "edges": [3], "type": "K5"}));
    run(&mut s, "modify", json!({"id": id, "gables": [1, 3]}));
    assert_eq!(roof(&s.model, id).gutters.len(), 1);
    assert!(gutters(&s.model, id).is_empty());
    run(&mut s, "modify", json!({"id": id, "gables": []}));
    assert_eq!(gutters(&s.model, id).len(), 1);
}

#[test]
fn a_roofs_gutters_together_are_held_to_a_number_of_triangles() {
    let (mut s, id) = hip();
    let n = 1000;
    let at = |k: usize| {
        let a = std::f64::consts::TAU * k as f64 / n as f64;
        json!([260.0 + 250.0 * a.cos(), -260.0 + 250.0 * a.sin()])
    };
    let lines: Vec<Value> = (0..n).map(|k| json!({"start": at(k), "end": at((k + 1) % n)})).collect();
    run(&mut s, "family", json!({"name": "Round", "category": "profile", "types": {"A": {}}, "profile": lines}));
    run(&mut s, "type", json!({"category": "gutter", "name": "Round", "profile": "Round", "profile_type": "A"}));
    let mut refused = None;
    for k in 0..crate::gutter::MAX_GUTTERS {
        if let Err(e) = s.execute("gutter", &json!({"roof": id, "type": "Round", "vertical": -(k as f64) * 10.0})) {
            refused = Some(e);
            break;
        }
    }
    let e = refused.expect("refused before the roof holds them all");
    assert!(e.contains("triangles"), "{e}");
    let built: usize = gutters(&s.model, id).iter().map(Vec::len).sum();
    assert!(built <= crate::gutter::MAX_GUTTER_TRIANGLES, "{built}");
}

/// For the hostile-parameters sweep: a profile family and a roof with a fascia in `base`, and payloads that place, change
/// and take off gutters with what they can't be.
pub(crate) fn sweep_payloads(base: &mut Session) -> Vec<(&'static str, Value)> {
    run(
        base,
        "family",
        json!({"name": "Half Round", "category": "profile", "types": {"A": {}},
               "profile": [{"start": [0, 0], "end": [0, -90]}, {"start": [0, -90], "end": [125, -90]},
                           {"start": [125, -90], "end": [125, 0]}, {"start": [125, 0], "end": [0, 0]}]}),
    );
    run(base, "type", json!({"category": "gutter", "name": "Half Round", "profile": "Half Round", "profile_type": "A"}));
    let r = run(base, "roof", json!({"boundary": [[50000, -40000], [54000, -40000], [54000, -36000], [50000, -36000]], "slope": 35}));
    let roof = r["id"].clone();
    vec![
        ("gutter", json!({"roof": roof, "type": "Half Round"})),
        ("gutter", json!({"roof": roof, "edges": [0, 1], "type": "Half Round", "on": "top", "angle": -45})),
        ("gutter", json!({"roof": roof, "type": "Half Round", "on": "fascia", "corner": 3, "upside_down": true, "mark": "G"})),
        ("gutter", json!({"roof": roof, "type": "Half Round", "on": "bottom", "corner": 1e300, "upside_down": "x"})),
        ("gutter", json!({"roof": roof, "type": "Half Round", "corner": -1, "mark": 5})),
        ("gutter", json!({"roof": roof, "edges": [1e300], "type": "Half Round"})),
        ("gutter", json!({"roof": roof, "edges": [-1], "type": "Half Round"})),
        ("gutter", json!({"roof": roof, "edges": "all", "type": "Half Round"})),
        ("gutter", json!({"roof": roof, "type": "Half Round", "horizontal": 1e300, "vertical": -1e300})),
        ("gutter", json!({"roof": roof, "type": "Half Round", "angle": f64::NAN, "flip": 3})),
        ("gutter", json!({"roof": roof, "type": "Half Round", "angle": 1e300, "on": 7})),
        ("gutter", json!({"roof": roof, "type": "B", "material": "Nothing"})),
        ("type", json!({"category": "gutter", "name": "G", "profile": "Nothing", "profile_type": 5})),
        ("type", json!({"category": "gutter", "name": "G", "profile": "Half Round", "profile_type": "A", "material": "Nothing"})),
        ("type", json!({"category": "gutter", "name": "", "profile": "Half Round"})),
        ("gutter", json!({"roof": 100000, "profile": "", "type": ""})),
        ("gutter", json!({"roof": "x", "profile": 5})),
        ("gutter_modify", json!({"roof": roof, "gutter": 0, "edges": [0, 0, 0]})),
        ("gutter_modify", json!({"roof": roof, "gutter": 0, "edges": []})),
        ("gutter_modify", json!({"roof": roof, "gutter": 0, "horizontal": 1e9, "type": "Z"})),
        ("gutter_modify", json!({"roof": roof, "gutter": 1e300, "flip": true})),
        ("gutter_modify", json!({"roof": roof, "gutter": "not a guid", "vertical": 5})),
        ("gutter_modify", json!({"roof": roof, "gutter": 0, "on": "fascia", "corner": 99999999})),
        ("gutter_modify", json!({"roof": roof, "gutter": 0, "corner": null, "mark": "x".repeat(1000)})),
        ("gutter_modify", json!({"roof": roof, "gutter": {"id": 1}})),
        ("gutter_remove", json!({"roof": roof, "gutter": 0})),
        ("gutter_remove", json!({"roof": roof, "gutter": -1})),
        ("gutter_remove", json!({"roof": roof, "gutter": "00000000-0000-0000-0000-000000000000"})),
        ("gutter_remove", json!({"roof": 100000, "gutter": f64::NAN})),
    ]
}

/// `n` hip roofs 4 m square in a row, 6 m apart, each with a Small fascia round it and a K5 gutter on the fascia: the roofs.
fn row_of_roofs(n: usize) -> (Session, Vec<Id>) {
    let mut s = Session::new();
    profiles(&mut s);
    let mut ids = Vec::new();
    for i in 0..n {
        let x = i as f64 * 10000.0;
        let b = json!([[x, 0], [x + 4000.0, 0], [x + 4000.0, 4000], [x, 4000]]);
        let id = run(&mut s, "roof", json!({"boundary": b, "slope": 30}))["id"].as_u64().unwrap() as Id;
        run(&mut s, "fascia", json!({"roof": id, "type": "Small"}));
        run(&mut s, "gutter", json!({"roof": id, "type": "K5", "on": "fascia"}));
        ids.push(id);
    }
    (s, ids)
}

/// How many profile outlines `f` works out.
fn evals<T>(f: impl FnOnce() -> T) -> (T, usize) {
    let before = crate::family::profile::evals();
    let out = f();
    (out, crate::family::profile::evals() - before)
}

#[test]
fn building_a_roofs_gutters_reads_only_the_roofs_that_touch_it() {
    let (one, ids) = row_of_roofs(1);
    let alone = crate::gutter::built(&one.model, ids[0]).len();
    let (many, ids) = row_of_roofs(12);
    assert_eq!(alone, crate::gutter::built(&many.model, ids[5]).len(), "the same pieces among other roofs");
    // A roof apart from the rest is built as if it were alone: the other eleven aren't read.
    let Some(Element::Roof(r)) = many.model.elements.get(ids[5]) else { panic!("no roof") };
    let ours: Vec<&crate::gutter::Gutter> = r.gutters.iter().collect();
    assert_eq!(crate::gutter::everyone(&many.model, r, &ours).len(), ours.len());
}

#[test]
fn the_gutter_tools_hover_works_the_fascias_profile_out_once() {
    // An L-shaped roof: six eaves, each with the fascia's four corners to hang a gutter on.
    let mut s = Session::new();
    profiles(&mut s);
    let b = json!([[0, 0], [10000, 0], [10000, 5000], [5000, 5000], [5000, 9000], [0, 9000]]);
    let id = run(&mut s, "roof", json!({"boundary": b, "slope": 30}))["id"].as_u64().unwrap() as Id;
    run(&mut s, "fascia", json!({"roof": id, "type": "Small"}));
    let scene = crate::view3d::Scene::new(&s.model);
    let cam = scene.fit(30.0, 30.0, 1600, 1000);
    let (_, n) = evals(|| crate::gutter::host_at(&s.model, &cam, (800.0, 500.0), 8.0, &|_| true));
    assert!(n <= 1, "the fascia's profile worked out once for the six eaves and every frame after, not {n} times");
}

#[test]
fn the_gutter_tool_keeps_to_the_edge_the_run_hangs_on_unless_right_on_another() {
    use crate::gutter::{GutterOn, host_for, host_line};
    let (mut s, id) = hip();
    // Seen from the south-east with the roof's top and bottom edges some 20 pixels apart.
    let fit = crate::view3d::Scene::new(&s.model).fit(-60.0, 20.0, 1200, 800);
    let edge = |m: &Model, cam: &crate::view3d::Camera, k, on| {
        let [a, b] = host_line(m, id, k, on, None).unwrap().map(|p| cam.project(p));
        ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0)
    };
    let apart = |cam: &crate::view3d::Camera| (edge(&s.model, cam, 0, GutterOn::Bottom).1 - edge(&s.model, cam, 0, GutterOn::Top).1).abs();
    let cam = crate::view3d::Camera { scale: fit.scale * 20.0 / apart(&fit), ..fit };
    assert!((apart(&cam) - 20.0).abs() < 1.0, "{}", apart(&cam));
    let found = |s: &Session, k, on, off: f64, hung| {
        let (x, y) = edge(&s.model, &cam, k, on);
        host_for(&s.model, &cam, (x, y + off), 10.0, &|_| true, "K5", hung).map(|(_, k, on, _)| (k, on))
    };
    // Nothing hung yet: near the top, its underside; right on the top, the top.
    assert_eq!(found(&s, 0, GutterOn::Top, 5.0, None), Some((0, GutterOn::Bottom)));
    assert_eq!(found(&s, 0, GutterOn::Top, 0.0, None), Some((0, GutterOn::Top)));
    // Going on with a gutter on the top: near the next eave's underside, its top; right on the underside, that.
    run(&mut s, "gutter", json!({"roof": id, "type": "K5", "edges": [0], "on": "top"}));
    let hung = Some((id, roof(&s.model, id).gutters[0].guid));
    assert_eq!(found(&s, 1, GutterOn::Bottom, -5.0, hung), Some((1, GutterOn::Top)));
    assert_eq!(found(&s, 1, GutterOn::Bottom, 0.0, hung), Some((1, GutterOn::Bottom)));
    // Near a gutter already there, that one, to be taken off, though no run is going on.
    assert_eq!(found(&s, 0, GutterOn::Top, 5.0, None), Some((0, GutterOn::Top)));
}

/// Two roofs `a` and `b` side by side, the same gutter on every eave of `b`, then of both; and `b`'s gutters' volumes,
/// first alone and then with `a`'s.
fn beside(b_boundary: Value) -> (Vec<f64>, Vec<f64>, usize) {
    let mut s = Session::new();
    profiles(&mut s);
    let a =
        run(&mut s, "roof", json!({"boundary": [[0, 0], [4000, 0], [4000, 4000], [0, 4000]], "slope": 30}))["id"].as_u64().unwrap() as Id;
    let b = run(&mut s, "roof", json!({"boundary": b_boundary, "slope": 30}))["id"].as_u64().unwrap() as Id;
    run(&mut s, "gutter", json!({"roof": b, "type": "K5"}));
    let alone: Vec<f64> = gutters(&s.model, b).iter().map(|t| volume(t)).collect();
    run(&mut s, "gutter", json!({"roof": a, "type": "K5"}));
    let both: Vec<f64> = gutters(&s.model, b).iter().map(|t| volume(t)).collect();
    (alone, both, gutters(&s.model, a).len())
}

#[test]
fn gutters_on_two_roofs_sharing_an_edge_both_build_each_mitred_round_its_own_roof() {
    let (alone, both, a) = beside(json!([[4000, 0], [8000, 0], [8000, 4000], [4000, 4000]]));
    assert_eq!(alone.len(), 4);
    assert_eq!(a, 4, "the first roof's gutter builds on all four eaves");
    assert_eq!(both.len(), 4, "the second roof's gutter doesn't vanish when the first's runs along the edge they share");
    for (x, y) in alone.iter().zip(&both) {
        assert!((x - y).abs() < 1.0, "each run keeps its own roof's mitres: {alone:?} then {both:?}");
    }
}

#[test]
fn gutters_on_two_roofs_touching_at_a_corner_keep_their_own_roofs_mitres() {
    let (alone, both, a) = beside(json!([[4000, 4000], [8000, 4000], [8000, 8000], [4000, 8000]]));
    assert_eq!((alone.len(), a, both.len()), (4, 4, 4));
    for (x, y) in alone.iter().zip(&both) {
        assert!((x - y).abs() < 1.0, "a corner the other roof touches keeps the mitre round this roof: {alone:?} then {both:?}");
    }
}

#[test]
fn a_gutter_keeps_to_its_eave_when_its_roofs_outline_is_given_again_in_another_order() {
    let (mut s, id) = hip();
    run(&mut s, "gutter", json!({"roof": id, "edges": [0], "type": "K5"}));
    // The same square, its lines given east first: the south eave is edge 3 now, and the gutter goes with it.
    let lines = json!([[[4000, 0], [4000, 4000]], [[4000, 4000], [0, 4000]], [[0, 4000], [0, 0]], [[0, 0], [4000, 0]]]);
    run(&mut s, "edit_boundary", json!({"id": id, "sketch": lines}));
    let r = roof(&s.model, id);
    let south = (0..r.boundary.len())
        .find(|k| crate::fascia::rake::edge_run(r, *k).is_some_and(|(a, b)| a.1.abs() < 1e-6 && b.1.abs() < 1e-6))
        .expect("a south edge");
    assert_eq!(r.gutters[0].edges, vec![south]);
    assert!(all(&s.model, id).iter().flatten().all(|q| q[1] <= 1e-6), "still along the south eave");
}

#[test]
fn a_gutter_travels_with_its_edge_when_its_roof_is_moved_turned_or_mirrored() {
    // Each lands its edge on a line another edge had: the gutter goes with its own edge, not to the one now on its old line.
    let on = |boundary: Value, edge: usize, cmd: &str, p: Value| {
        let mut s = Session::new();
        profiles(&mut s);
        let id = run(&mut s, "roof", json!({"boundary": boundary, "slope": 30}))["id"].as_u64().unwrap() as Id;
        run(&mut s, "gutter", json!({"roof": id, "edges": [edge], "type": "K5"}));
        let mut p = p;
        p["ids"] = json!([id]);
        run(&mut s, cmd, p);
        let pts: Vec<P3> = all(&s.model, id).into_iter().flatten().collect();
        assert!(!pts.is_empty());
        pts
    };
    let rect = json!([[0, 0], [6000, 0], [6000, 4000], [0, 4000]]);
    let pts = on(rect.clone(), 2, "move", json!({"by": [0, 4000]}));
    assert!(pts.iter().all(|q| q[1] >= 8000.0 - 1e-6), "moved north with its north eave: {pts:?}");
    let pts = on(rect.clone(), 0, "rotate", json!({"about": [3000, 2000], "angle": 180}));
    assert!(pts.iter().all(|q| q[1] >= 4000.0 - 1e-6), "turned half round, the south eave's gutter is on the north: {pts:?}");
    let pts = on(rect, 3, "mirror", json!({"axis": [[3000, 0], [3000, 1000]]}));
    assert!(pts.iter().all(|q| q[0] >= 6000.0 - 1e-6), "mirrored, the west eave's gutter is on the east: {pts:?}");
}

/// A profile family `name` (type `T`) of straight lines round `points`, and a gutter type of it, named as it.
fn open_profile(s: &mut Session, name: &str, points: &[(f64, f64)]) {
    let lines: Vec<Value> = (0..points.len())
        .map(|i| (points[i], points[(i + 1) % points.len()]))
        .map(|(a, b)| json!({"start": [a.0, a.1], "end": [b.0, b.1]}))
        .collect();
    run(s, "family", json!({"name": name, "category": "profile", "types": {"T": {}}, "profile": lines}));
    run(s, "type", json!({"category": "gutter", "name": name, "profile": name, "profile_type": "T"}));
}

/// An open trough 100 wide by 80 deep, 5 thick, its back standing 40 over its front lip: the metal's area is 5·(120 + 90 + 80),
/// and the trough's, up to the lip, 90 by 75.
const TROUGH: [(f64, f64); 8] =
    [(0.0, 0.0), (0.0, -120.0), (100.0, -120.0), (100.0, -40.0), (95.0, -40.0), (95.0, -115.0), (5.0, -115.0), (5.0, 0.0)];
const METAL: f64 = 5.0 * (120.0 + 90.0 + 80.0);
const HOLLOW: f64 = 90.0 * 75.0;

#[test]
fn a_gutters_free_ends_are_closed_by_end_caps_and_its_mitred_ends_are_not() {
    let (mut s, id) = hip();
    open_profile(&mut s, "Trough", &TROUGH);
    let cap = HOLLOW * crate::gutter::CAP;
    let close = |a: f64, b: f64| assert!((a - b).abs() < 1.0, "{a} against {b}");
    // One eave: both ends free, each closed from the trough's bottom to its front lip, inside the run.
    let r = run(&mut s, "gutter", json!({"roof": id, "edges": [0], "type": "Trough"}));
    assert_eq!(r["length"], json!(4000.0), "a cap adds nothing to its length");
    let tris = all(&s.model, id);
    close(volume(&tris), METAL * 4000.0 + 2.0 * cap);
    assert!(tris.iter().flatten().all(|q| q[0] >= -1e-6 && q[0] <= 4000.0 + 1e-6), "inside the run");
    let z = eave(&s.model, id);
    assert!(has(&tris, [crate::gutter::CAP, -5.0, z - 40.0]), "up to the front lip, no higher");
    // All round, every corner mitred: the metal carried round, and no cap. Its walls stand out 0 to 5 and 95 to 100, its
    // bottom 0 to 100.
    run(&mut s, "gutter_modify", json!({"roof": id, "gutter": 0, "edges": [0, 1, 2, 3]}));
    let ring = |a: f64, b: f64| (4000.0 + 2.0 * b).powi(2) - (4000.0 + 2.0 * a).powi(2);
    let round = ring(0.0, 5.0) * 115.0 + ring(95.0, 100.0) * 75.0 + ring(0.0, 100.0) * 5.0;
    close(volume(&all(&s.model, id)), round);
    // Two eaves: the corner between them is mitred, and the two ends away from it are capped. Each run is one quarter of the
    // round with one mitre's end cut back square.
    run(&mut s, "gutter_modify", json!({"roof": id, "gutter": 0, "edges": [0, 1]}));
    let past = |a: f64, b: f64, h: f64| (b * b - a * a) / 2.0 * h;
    let mitre = past(0.0, 5.0, 115.0) + past(95.0, 100.0, 75.0) + past(0.0, 100.0, 5.0);
    close(volume(&all(&s.model, id)), 2.0 * (METAL * 4000.0 + mitre + cap));
}

/// The area each end cap closes of a gutter of the open profile `points` along one eave: what the gutter holds past its metal.
fn capped_area(points: &[(f64, f64)], more: Value) -> f64 {
    let (mut s, id) = hip();
    open_profile(&mut s, "Open", points);
    let mut p = more;
    (p["roof"], p["edges"], p["type"]) = (json!(id), json!([0]), json!("Open"));
    run(&mut s, "gutter", p);
    let metal = crate::geom::area(&points.iter().map(|p| crate::geom::P2(p.0, p.1)).collect::<Vec<_>>()).abs();
    (volume(&all(&s.model, id)) - metal * 4000.0) / 2.0 / crate::gutter::CAP
}

#[test]
fn an_end_cap_fills_what_holds_water_only() {
    // An ogee-like front, hollowed outside: the hollow under the lip isn't filled. The trough is, either way it is flipped.
    let ogee = [
        (0.0, 0.0),
        (0.0, -100.0),
        (60.0, -100.0),
        (60.0, -60.0),
        (100.0, -30.0),
        (100.0, 0.0),
        (95.0, 0.0),
        (95.0, -27.0),
        (55.0, -57.0),
        (55.0, -95.0),
        (5.0, -95.0),
        (5.0, 0.0),
    ];
    // The inside: 50 by 38 under the slope, the slope's trapezium, 90 by 27 over it.
    let inside = 50.0 * 38.0 + (50.0 + 90.0) / 2.0 * 30.0 + 90.0 * 27.0;
    for (more, want) in [(json!({}), inside), (json!({"flip": true}), inside), (json!({"upside_down": true}), 0.0)] {
        let got = capped_area(&ogee, more.clone());
        assert!((got - want).abs() < 0.5, "{more}: {got} against {want}");
    }
}

#[test]
fn an_end_cap_reaches_the_lower_lip_whatever_the_profiles_back_lip_or_turn() {
    let near = |a: f64, b: f64| assert!((a - b).abs() < 0.5 + b * 1e-6, "{a} against {b}");
    // A half round of radius 50 inside and 52 outside, in 5 degree steps, its back flange standing 150 over the front lip.
    let arc = |r: f64, k: usize| (52.0 + r * (k as f64 * 5.0).to_radians().cos(), -(r * (k as f64 * 5.0).to_radians().sin()));
    let mut half: Vec<(f64, f64)> = vec![(0.0, 150.0)];
    half.extend((0..=36).rev().map(|k| arc(52.0, k)));
    half.extend((0..=36).map(|k| arc(50.0, k)));
    half.push((2.0, 150.0));
    let bowl = 36.0 * 0.5 * 50.0 * 50.0 * 5f64.to_radians().sin();
    near(capped_area(&half, json!({})), bowl);
    // A lip hemmed inwards: the cap goes round under the hem, to its top.
    let hemmed = [
        (0.0, 0.0),
        (0.0, -100.0),
        (100.0, -100.0),
        (100.0, -20.0),
        (85.0, -20.0),
        (85.0, -25.0),
        (95.0, -25.0),
        (95.0, -95.0),
        (5.0, -95.0),
        (5.0, 0.0),
    ];
    near(capped_area(&hemmed, json!({})), 90.0 * 70.0 + 80.0 * 5.0);
    // Turned 10 degrees, the level stays level: less water than upright, over its lower lip none.
    let turned = capped_area(&TROUGH, json!({"angle": -10}));
    assert!(turned > 0.5 * HOLLOW && turned < HOLLOW, "{turned}");
    // A solid crown with a small groove in its top, and a trough with no back: nothing holds water.
    let crown = [(0.0, 0.0), (0.0, -100.0), (60.0, -100.0), (100.0, 0.0), (60.0, 0.0), (58.0, -6.0), (50.0, -6.0), (48.0, 0.0)];
    near(capped_area(&crown, json!({})), 0.0);
    let backless = [(0.0, -100.0), (100.0, -100.0), (100.0, 0.0), (95.0, 0.0), (95.0, -95.0), (0.0, -95.0)];
    near(capped_area(&backless, json!({})), 0.0);
}

#[test]
fn a_very_short_gutters_caps_take_half_of_it_each_at_most() {
    let mut s = Session::new();
    profiles(&mut s);
    open_profile(&mut s, "Trough", &TROUGH);
    let id = run(&mut s, "roof", json!({"boundary": [[0, 0], [3, 0], [3, 4000], [0, 4000]], "slope": 0}))["id"].as_u64().unwrap() as Id;
    run(&mut s, "gutter", json!({"roof": id, "edges": [0], "type": "Trough"}));
    let v = volume(&all(&s.model, id));
    assert!((v - (METAL + HOLLOW) * 3.0).abs() < 1.0, "{v}");
}

#[test]
fn a_new_project_has_half_round_and_k_style_gutters_ready_to_hang() {
    use crate::language::Language;
    const INCH: f64 = 25.4;
    // Each type's width and height over all.
    let sizes =
        [("Half Round 5 in", 5.44, 2.75), ("Half Round 6 in", 6.45, 3.25), ("K-Style 5 in", 5.0, 3.8125), ("K-Style 6 in", 6.0, 5.0)];
    for language in Language::ALL {
        let mut s = Session::new();
        s.reset(Model::new_in("x", language), None);
        assert_eq!(s.model.types.gutter.keys().map(String::as_str).collect::<Vec<_>>(), sizes.map(|(n, ..)| n), "5 in half round first");
        for (name, width, height) in sizes {
            let id =
                run(&mut s, "roof", json!({"boundary": [[0, 0], [4000, 0], [4000, 4000], [0, 4000]], "slope": 30}))["id"].as_u64().unwrap();
            run(&mut s, "gutter", json!({"roof": id, "edges": [0], "type": name}));
            let (tris, z) = (all(&s.model, id as Id), eave(&s.model, id as Id));
            let reach = |f: &dyn Fn(P3) -> f64| tris.iter().flatten().map(|q| f(*q)).fold(f64::MIN, f64::max);
            let (out, down) = (reach(&|q| -q[1]) / INCH, reach(&|q| z - q[2]) / INCH);
            assert!((out - width).abs() < 0.02 && (down - height).abs() < 0.01, "{language:?} {name}: {out} by {down}");
            assert!(reach(&|q| q[1]) < 1e-6 && reach(&|q| q[2] - z) < 1e-6, "{name} hangs from the top of its back");
            // Its ends are closed: near each, the trough's middle is behind a plate.
            let middle = |x: f64| tris.iter().flatten().any(|q| (q[0] - x).abs() < 1e-6);
            assert!(middle(crate::gutter::CAP) && middle(4000.0 - crate::gutter::CAP), "{name}: an end cap at each end");
        }
    }
}

#[test]
fn a_material_renamed_is_renamed_on_the_gutter_types_made_of_it() {
    let (mut s, id) = hip();
    run(&mut s, "material", json!({"name": "Concrete", "duplicate": "Zinc"}));
    run(&mut s, "type", json!({"category": "gutter", "name": "K5", "material": "Zinc"}));
    run(&mut s, "gutter", json!({"roof": id, "type": "K5"}));
    run(&mut s, "material", json!({"name": "Zinc", "rename": "Weathered Zinc"}));
    assert_eq!(s.model.types.gutter["K5"].material, "Weathered Zinc");
    assert_eq!(s.model.types.gutter["K5 Concrete"].material, "Concrete", "the others kept");
    // The gutter on the roof is drawn in it, by its new name.
    let built = crate::gutter::built(&s.model, id);
    assert!(built.len() == 4 && built.iter().all(|b| b.material == "Weathered Zinc"));
}

#[test]
fn a_gutter_and_a_soffit_go_by_their_own_eaves_height_and_cut() {
    // With a plate offset one eave stands over the others, and a two cut ends it short of the underside: what hangs there
    // hangs where a fascia does.
    use crate::fascia::FasciaAt;
    let mut s = Session::new();
    let id = run(
        &mut s,
        "roof",
        json!({"boundary": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]], "slope": 30, "plate_offsets": [300, 0, 0, 0], "offset": 3000}),
    )["id"]
        .as_u64()
        .unwrap();
    run(&mut s, "fascia", json!({"roof": id, "edges": [0, 1], "type": "1x8"}));
    run(&mut s, "gutter", json!({"roof": id, "edges": [0], "type": "K-Style 5 in", "on": "bottom"}));
    for cut in ["plumb", "two_cut_plumb", "two_cut_square"] {
        run(&mut s, "modify", json!({"id": id, "rafter_cut": cut, "fascia_depth": 100}));
        let m = &s.model;
        for (k, on, at) in
            [(0, GutterOn::Bottom, FasciaAt::Bottom), (0, GutterOn::Top, FasciaAt::Top), (1, GutterOn::Bottom, FasciaAt::Bottom)]
        {
            let (hung, eave) = (crate::gutter::host_line(m, id, k, on, None).unwrap(), crate::fascia::eave_line(m, id, k, at).unwrap());
            let far = hung.iter().flatten().zip(eave.iter().flatten()).map(|(a, b)| (a - b).abs()).fold(0.0, f64::max);
            assert!(far < 1e-6, "{cut} edge {k}: {hung:?}, not {eave:?}");
        }
        let Some(Element::Roof(r)) = m.elements.get(id) else { panic!("no roof") };
        // A fascia's corners are those of the board as it is built.
        let low = |k: usize| crate::fascia::corners(m, r, k).iter().map(|c| c.1).fold(f64::MAX, f64::min);
        let built = crate::fascia::built(m, id).iter().map(|b| b.bottom).fold(f64::MIN, f64::max);
        assert!((low(0) - built).abs() < 1e-6 && low(0) > low(1) + 250.0, "{cut}: {} {} {built}", low(0), low(1));
        let host = crate::soffit::Lock { line: 0, host: m.guid(id), edge: Some(0), face: None };
        let eave = crate::fascia::eave_line(m, id, 0, FasciaAt::Bottom).unwrap()[0][2];
        assert!((crate::soffit::eave_offset(m, r.level, &[host]).unwrap() - (eave - m.elevation(r.level))).abs() < 1e-6, "{cut}");
    }
}
