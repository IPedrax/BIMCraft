//! Rails shaped by a profile family (Revit's Profile on a rail): the profile's outline swept along the rail, its x across
//! the railing (to the left of its line), its y up, its origin at the rail's height on the rail's line (Revit's stock rail
//! profiles hang from their origin, so their top is the height); its box the rail's width and depth, so what stands on it or goes up to it meets it; mirrored on a flipped
//! railing; refused, saying why, where the profile can't be; and followed through renames, Purge and a file.

use serde_json::{Value, json};

use crate::engine::Session;
use crate::model::{Element, Model, RailProfile, RailingPartKind};
use crate::railings::{self, Piece};
use crate::view3d::P3;

fn run(s: &mut Session, id: &str, p: Value) -> Value {
    s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"))
}

fn fails(s: &mut Session, id: &str, p: Value) -> String {
    let before = s.model.clone();
    let e = s.execute(id, &p).expect_err(&format!("{id} {p} should fail"));
    assert_eq!(*s.model, *before, "a refused {id} changes nothing");
    e
}

/// An L-shaped shoe rail as the profile family "Shoe" draws it, its top on the origin: a stem 20 wide (x -20 to 0) and a
/// foot 60 wide (x -20 to 40) under it, so its box is 60 by 60 (x -20 to 40, y -60 to 0), its middle 10 to the left of
/// the origin. Not convex: a fan from its corners' middle (which lies in the notch, outside it) closes its ends wrongly.
const SHOE: [[f64; 2]; 6] = [[-20.0, -60.0], [40.0, -60.0], [40.0, -40.0], [0.0, -40.0], [0.0, 0.0], [-20.0, 0.0]];
const SHOE_AREA: f64 = 60.0 * 20.0 + 20.0 * 40.0;

/// A session with the profile family "Shoe" (types `Std`, `Spare`), the railing type "Shaped" whose one rail "Top" is
/// shaped by it 900 up, with balusters going up to it, and a railing of it along x from 0 to 2000.
fn session() -> (Session, u64) {
    let mut s = Session::new();
    let lines: Vec<Value> = (0..SHOE.len()).map(|i| json!({"start": SHOE[i], "end": SHOE[(i + 1) % SHOE.len()]})).collect();
    run(&mut s, "family", json!({"name": "Shoe", "category": "profile", "types": {"Std": {}, "Spare": {}}, "profile": lines}));
    run(
        &mut s,
        "type",
        json!({"category": "railing", "name": "Shaped",
               "rails": [{"name": "Top", "profile": {"family": "Shoe", "type": "Std"}, "height": 900}],
               "posts": [{"name": "Bar", "kind": "baluster", "width": 15, "spacing": 500, "top": "Top"}]}),
    );
    let id = run(&mut s, "railing", json!({"path": [[0, 0], [2000, 0]], "type": "Shaped"}))["ids"][0].as_u64().unwrap();
    (s, id)
}

fn parts(s: &Session, id: u64) -> Vec<railings::Part> {
    let Some(Element::Railing(rl)) = s.model.elements.get(id) else { panic!("no railing {id}") };
    railings::parts(&s.model, rl)
}

/// The rail's swept triangles, and how many of them close its ends.
fn rail_mesh(s: &Session, id: u64) -> (Vec<[P3; 3]>, usize) {
    let all = parts(s, id);
    let rails: Vec<&railings::Part> = all.iter().filter(|p| p.at.kind == RailingPartKind::Rail).collect();
    assert_eq!(rails.len(), 1, "one rail: {rails:?}");
    let Piece::Sweep { path, profile, .. } = &rails[0].piece else { panic!("a rail is swept") };
    railings::sweep(path, profile)
}

fn bounds(tris: &[[P3; 3]]) -> [(f64, f64); 3] {
    let mut b = [(f64::MAX, f64::MIN); 3];
    for p in tris.iter().flatten() {
        for k in 0..3 {
            b[k] = (b[k].0.min(p[k]), b[k].1.max(p[k]));
        }
    }
    b
}

fn volume(tris: &[[P3; 3]]) -> f64 {
    tris.iter()
        .map(|[a, b, c]| {
            let cross = [b[1] * c[2] - b[2] * c[1], b[2] * c[0] - b[0] * c[2], b[0] * c[1] - b[1] * c[0]];
            (a[0] * cross[0] + a[1] * cross[1] + a[2] * cross[2]) / 6.0
        })
        .sum()
}

fn normal(t: &[P3; 3]) -> P3 {
    let (u, v) = ([t[1][0] - t[0][0], t[1][1] - t[0][1], t[1][2] - t[0][2]], [t[2][0] - t[0][0], t[2][1] - t[0][1], t[2][2] - t[0][2]]);
    [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]]
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6
}

#[test]
fn a_rail_is_the_profiles_outline_swept_its_top_at_the_rails_height() {
    let (s, id) = session();
    let (tris, caps) = rail_mesh(&s, id);
    let [x, y, z] = bounds(&tris);
    assert!(close(x.0, 0.0) && close(x.1, 2000.0), "along the railing: {x:?}");
    // The railing runs east, so its left is north: the profile's x is +y, its origin on the line.
    assert!(close(y.0, -20.0) && close(y.1, 40.0), "across, as the profile is drawn: {y:?}");
    assert!(close(z.0, 840.0) && close(z.1, 900.0), "its top at the rail's 900, 60 deep: {z:?}");
    assert!((volume(&tris) - SHOE_AREA * 2000.0).abs() < 1e-3, "the outline swept, closed and facing out: {}", volume(&tris));
    // Each end closed by triangles that all face out of it, none folded back over the notch.
    assert!(caps > 0);
    for t in &tris[..caps] {
        let n = normal(t);
        let area = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
        if area < 1e-9 {
            continue;
        }
        let at_start = t.iter().all(|p| p[0].abs() < 1e-6);
        assert!(if at_start { n[0] < 0.0 } else { n[0] > 0.0 }, "an end's triangle faces out of it: {t:?}");
    }
}

#[test]
fn what_goes_up_to_a_profiled_rail_meets_its_underside() {
    let (s, id) = session();
    let rail = s.model.types.railing["Shaped"].rails[0].clone();
    assert_eq!(rail.profile, Some(RailProfile { family: "Shoe".into(), type_name: "Std".into() }));
    assert_eq!(s.model.types.railing["Shaped"].height, 900.0, "the railing's height, the top of its rail");
    let bars: Vec<railings::Part> = parts(&s, id).into_iter().filter(|p| p.at.kind == RailingPartKind::Baluster).collect();
    assert!(!bars.is_empty());
    for b in &bars {
        let (_, bottom, top) = b.piece.prisms()[0].clone();
        assert_eq!((bottom.z, top.z), (0.0, 840.0), "up to the profile's underside, 900 less its 60");
    }
}

#[test]
fn a_flipped_railing_mirrors_its_profiled_rail() {
    let (mut s, id) = session();
    run(&mut s, "modify", json!({"ids": [id], "flip": true}));
    let (tris, _) = rail_mesh(&s, id);
    let [_, y, _] = bounds(&tris);
    assert!(close(y.0, -40.0) && close(y.1, 20.0), "mirrored across the railing's line: {y:?}");
    assert!((volume(&tris) - SHOE_AREA * 2000.0).abs() < 1e-3, "still facing out: {}", volume(&tris));
}

#[test]
fn a_rail_offset_moves_the_profiles_origin() {
    let (mut s, id) = session();
    run(
        &mut s,
        "type",
        json!({"category": "railing", "name": "Shaped",
               "rails": [{"name": "Top", "profile": {"family": "Shoe", "type": "Std"}, "height": 900, "offset": 100}]}),
    );
    let (tris, _) = rail_mesh(&s, id);
    let [_, y, _] = bounds(&tris);
    assert!(close(y.0, 80.0) && close(y.1, 140.0), "the origin 100 to the left: {y:?}");
}

/// The rail "Top" of "Shaped" shaped by a box profile "Hung" from y `low` to `high` (x -20 to 20), 900 up.
fn shaped_by(low: f64, high: f64) -> (Session, u64) {
    let (mut s, id) = session();
    let ring = [[-20.0, low], [20.0, low], [20.0, high], [-20.0, high]];
    let lines: Vec<Value> = (0..4).map(|i| json!({"start": ring[i], "end": ring[(i + 1) % 4]})).collect();
    run(&mut s, "family", json!({"name": "Hung", "category": "profile", "types": {"Std": {}}, "profile": lines}));
    run(
        &mut s,
        "type",
        json!({"category": "railing", "name": "Shaped",
               "rails": [{"name": "Top", "profile": {"family": "Hung", "type": "Std"}, "height": 900}],
               "posts": [{"name": "Bar", "kind": "baluster", "width": 15, "spacing": 500, "top": "Top"}]}),
    );
    (s, id)
}

fn baluster_tops(s: &Session, id: u64) -> Vec<f64> {
    parts(s, id).into_iter().filter(|p| p.at.kind == RailingPartKind::Baluster).map(|b| b.piece.prisms()[0].2.z).collect()
}

#[test]
fn a_profile_hung_below_its_origin_hangs_below_the_rails_height() {
    // Drawn 20 below its origin, as a profile with a gap over it: the origin stays at 900, so its top is 880.
    let (s, id) = shaped_by(-60.0, -20.0);
    let (tris, _) = rail_mesh(&s, id);
    let [_, _, z] = bounds(&tris);
    assert!(close(z.0, 840.0) && close(z.1, 880.0), "hung from its origin at 900: {z:?}");
    let tops = baluster_tops(&s, id);
    assert!(!tops.is_empty() && tops.iter().all(|t| close(*t, 840.0)), "balusters meet its underside: {tops:?}");
    assert_eq!(s.model.types.railing["Shaped"].height, 880.0, "the railing's height, the top of its rail as placed");
}

#[test]
fn a_profile_drawn_above_its_origin_stands_above_the_rails_height() {
    // Drawn from 10 below its origin to 30 above it: its origin at 900, its top at 930.
    let (s, id) = shaped_by(-10.0, 30.0);
    let (tris, _) = rail_mesh(&s, id);
    let [_, _, z] = bounds(&tris);
    assert!(close(z.0, 890.0) && close(z.1, 930.0), "standing on its origin at 900: {z:?}");
    let tops = baluster_tops(&s, id);
    assert!(!tops.is_empty() && tops.iter().all(|t| close(*t, 890.0)), "balusters meet its underside: {tops:?}");
    assert_eq!(s.model.types.railing["Shaped"].height, 930.0);
}

#[test]
fn a_rail_profile_is_refused_where_it_cant_be() {
    let (mut s, _) = session();
    run(&mut s, "family", json!({"name": "Box", "category": "generic", "types": {"Box": {}}}));
    let rail = |p: Value| json!({"category": "railing", "name": "Shaped", "rails": [{"name": "Top", "profile": p, "height": 900}]});
    let e = fails(&mut s, "type", rail(json!({"family": "Nope", "type": "Std"})));
    assert!(e.contains("no family `Nope`"), "{e}");
    let e = fails(&mut s, "type", rail(json!({"family": "Box", "type": "Box"})));
    assert!(e.contains("isn't a profile family"), "{e}");
    let e = fails(&mut s, "type", rail(json!({"family": "Shoe", "type": "Big"})));
    assert!(e.contains("no type `Big`") && e.contains("Std"), "{e}");
    let e = fails(&mut s, "type", rail(json!({"family": "Shoe", "type": "Std", "extra": 1})));
    assert!(e.contains("rails"), "{e}");
    // Without a profile, a rail still has a width.
    let e = fails(&mut s, "type", json!({"category": "railing", "name": "Shaped", "rails": [{"name": "Top", "height": 900}]}));
    assert!(e.contains("width must be above zero"), "{e}");
}

#[test]
fn the_profile_follows_its_familys_rename_and_purge_keeps_it() {
    let (mut s, _) = session();
    run(&mut s, "family", json!({"name": "Shoe", "rename": "Shoe Rail"}));
    assert_eq!(s.model.types.railing["Shaped"].rails[0].profile, Some(RailProfile { family: "Shoe Rail".into(), type_name: "Std".into() }));
    run(&mut s, "rename_type", json!({"family": "Shoe Rail", "type": "Std", "name": "Standard"}));
    assert_eq!(
        s.model.types.railing["Shaped"].rails[0].profile,
        Some(RailProfile { family: "Shoe Rail".into(), type_name: "Standard".into() })
    );
    let out = run(&mut s, "purge", json!({"kinds": ["family"], "dry_run": true}));
    assert!(!out.to_string().contains("Shoe Rail"), "a family a railing type uses stays: {out}");
    let e = fails(&mut s, "delete_type", json!({"family": "Shoe Rail", "type": "Standard"}));
    assert!(e.contains("Shaped") || e.contains("used"), "{e}");
}

#[test]
fn a_family_edit_that_would_break_a_rails_profile_is_refused() {
    let (mut s, id) = session();
    // Lines that close into nothing: the edit is refused, and the rail keeps its outline.
    let open = json!([{"start": [0, 0], "end": [40, 0]}, {"start": [40, 0], "end": [40, -60]}]);
    fails(&mut s, "family", json!({"name": "Shoe", "profile": open}));
    let (tris, _) = rail_mesh(&s, id);
    assert!((volume(&tris) - SHOE_AREA * 2000.0).abs() < 1e-3);
}

#[test]
fn a_railings_height_follows_an_edit_of_its_profile_family() {
    // Standing to 930 on its 900 origin; the profile redrawn to stand 50 higher, the railing's height reads 980.
    let (mut s, id) = shaped_by(-10.0, 30.0);
    let ring = [[-20.0, -10.0], [20.0, -10.0], [20.0, 80.0], [-20.0, 80.0]];
    let lines: Vec<Value> = (0..4).map(|i| json!({"start": ring[i], "end": ring[(i + 1) % 4]})).collect();
    run(&mut s, "family", json!({"name": "Hung", "profile": lines}));
    let t = s.model.types.railing["Shaped"].clone();
    assert_eq!(railings::built_height(&s.model, &t), 980.0, "the top of its rail as built");
    let (tris, _) = rail_mesh(&s, id);
    assert!(close(bounds(&tris)[2].1, 980.0));
}

#[test]
fn a_profiled_rail_goes_through_a_file() {
    let (s, _) = session();
    let text = s.model.to_json().unwrap();
    let (back, left_out) = Model::read(&text).unwrap();
    assert!(left_out.is_empty(), "{left_out:?}");
    assert_eq!(back.types.railing["Shaped"], s.model.types.railing["Shaped"]);
}

#[test]
fn hostile_rail_profiles_never_panic() {
    let (mut s, _) = session();
    for p in [
        json!({"family": "", "type": ""}),
        json!({"family": "Shoe"}),
        json!([]),
        json!("Shoe"),
        json!({"family": "Shoe", "type": "Std", "offset": f64::MAX}),
    ] {
        let _ = s.execute("type", &json!({"category": "railing", "name": "X", "rails": [{"name": "Top", "profile": p, "height": 900}]}));
    }
    assert!(!s.model.types.railing.contains_key("X"));
}

#[test]
fn a_rail_s_outline_is_kept_until_the_families_change() {
    let (mut s, id) = session();
    parts(&s, id);
    let before = crate::family::profile::evals();
    for _ in 0..5 {
        assert!(!parts(&s, id).is_empty());
    }
    assert_eq!(crate::family::profile::evals(), before, "a railing drawn again works no profile out again");
    run(&mut s, "move", json!({"ids": [id], "by": [100, 0]}));
    // (The command checked every family, each type's profile among it.)
    let before = crate::family::profile::evals();
    parts(&s, id);
    assert_eq!(crate::family::profile::evals(), before, "nor does one moved");
    let (mesh, _) = rail_mesh(&s, id);
    let lines: Vec<Value> = (0..SHOE.len())
        .map(|i| json!({"start": SHOE[i], "end": SHOE[(i + 1) % SHOE.len()]}))
        .map(|l| {
            let wide = |q: &Value| json!([q[0].as_f64().unwrap() * 2.0, q[1]]);
            json!({"start": wide(&l["start"]), "end": wide(&l["end"])})
        })
        .collect();
    run(&mut s, "family", json!({"name": "Shoe", "category": "profile", "types": {"Std": {}, "Spare": {}}, "profile": lines}));
    assert_ne!(rail_mesh(&s, id).0, mesh, "a family redrawn is worked out again");
}

/// Pictures of a stair with a moulded handrail, for a person to look at: `BIMCRAFT_RAILING_SHOTS=<folder>` writes its 3D view,
/// a section across the rail at 1:2, and the plan.
#[test]
fn railing_profile_shots() {
    let Ok(folder) = std::env::var("BIMCRAFT_RAILING_SHOTS") else { return };
    std::fs::create_dir_all(&folder).unwrap();
    let mut s = Session::new();
    // A handrail 70 wide, its crown rounded, a finger groove each side, its foot 44 wide; the top on the origin.
    let rail = [
        [-35.0, -12.0],
        [-30.0, -22.0],
        [-18.0, -28.0],
        [-14.0, -34.0],
        [-16.0, -44.0],
        [-22.0, -55.0],
        [-22.0, -62.0],
        [22.0, -62.0],
        [22.0, -55.0],
        [16.0, -44.0],
        [14.0, -34.0],
        [18.0, -28.0],
        [30.0, -22.0],
        [35.0, -12.0],
        [30.0, -4.0],
        [18.0, 0.0],
        [-18.0, 0.0],
        [-30.0, -4.0],
    ];
    let lines: Vec<Value> = (0..rail.len()).map(|i| json!({"start": rail[i], "end": rail[(i + 1) % rail.len()]})).collect();
    run(&mut s, "family", json!({"name": "Colonial Handrail", "category": "profile", "types": {"70": {}}, "profile": lines}));
    let shoe: Vec<Value> = (0..SHOE.len()).map(|i| json!({"start": SHOE[i], "end": SHOE[(i + 1) % SHOE.len()]})).collect();
    run(&mut s, "family", json!({"name": "Shoe", "category": "profile", "types": {"Std": {}}, "profile": shoe}));
    run(
        &mut s,
        "type",
        json!({"category": "railing", "name": "Moulded",
               "rails": [{"name": "Handrail", "profile": {"family": "Colonial Handrail", "type": "70"}, "height": 900, "bend": 150},
                         {"name": "Shoe", "profile": {"family": "Shoe", "type": "Std"}, "height": 80}],
               "posts": [{"name": "Newel", "width": 90, "spacing": 0},
                         {"name": "Baluster", "kind": "baluster", "width": 32, "spacing": 120, "bottom": "Shoe", "top": "Handrail"}]}),
    );
    let stair =
        run(&mut s, "stair", json!({"start": [0, 0], "angle": 90, "width": 1000, "landings": [{"at": 8, "turn": 180}]}))["id"].clone();
    run(&mut s, "railing", json!({"host": stair, "side": "left", "type": "Moulded"}));
    let path = |name: &str| std::path::Path::new(&folder).join(name).to_string_lossy().to_string();
    run(
        &mut s,
        "render",
        json!({"view": "{3D}", "width": 1600, "height": 1200, "azimuth": 220, "elevation": 25, "path": path("rail-3d.png")}),
    );
    let section = run(&mut s, "section", json!({"start": [-1500, 1000], "end": [1500, 1000], "name": "Across"}))["id"].clone();
    run(&mut s, "scale", json!({"view": section, "scale": 5}));
    run(&mut s, "render", json!({"view": section, "width": 1600, "height": 1600, "path": path("rail-section.png")}));
    run(&mut s, "render", json!({"view": "Level 1", "width": 1600, "height": 1200, "path": path("rail-plan.png")}));
}
