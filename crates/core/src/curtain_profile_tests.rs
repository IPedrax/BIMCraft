//! Mullions shaped by a profile family (Revit's Profile on a mullion type): the profile's outline carried up a vertical
//! mullion and along a horizontal one, panels stopping where the outline crosses its centre plane, butt joins only, no
//! profile on a corner mullion, and the profile followed through renames, Purge and a file.

use serde_json::{Value, json};

use crate::curtain::{self, Layout, PartKind};
use crate::engine::Session;
use crate::model::{Element, Model};

fn run(s: &mut Session, id: &str, p: Value) -> Value {
    s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"))
}

fn fails(s: &mut Session, id: &str, p: Value) -> String {
    let before = s.model.clone();
    let e = s.execute(id, &p).expect_err(&format!("{id} {p} should fail"));
    assert_eq!(*s.model, *before, "a refused {id} changes nothing");
    e
}

/// The outline of the profile family "Mull" as it stands in a wall, x along the wall's face and y across it toward the
/// exterior (the family is drawn mirrored across y = 0 from this, as Revit's Profile - Mullion template is: exterior down), around the grid
/// line: a body 40 wide (from x -10 to 30) and a cap 80 wide on the exterior side, so its box is 80 by 100 (x -40 to 40,
/// y -60 to 40) and the centre plane, y 0, crosses it from x -10 to 30.
const MULL: [[f64; 2]; 8] =
    [[-10.0, -60.0], [30.0, -60.0], [30.0, 20.0], [40.0, 20.0], [40.0, 40.0], [-40.0, 40.0], [-40.0, 20.0], [-10.0, 20.0]];
const MULL_AREA: f64 = 40.0 * 80.0 + 80.0 * 20.0;

/// A corner of [`MULL`] as the family draws it: mirrored across the centre plane, exterior below, as Revit's Profile-Mullion
/// template has it and as Revit 2027 stands it in a wall (the user's test with an L: x along the wall, y flipped).
fn drawn(c: [f64; 2]) -> [f64; 2] {
    [c[0], -c[1]]
}

/// A session with the profile family "Mull" (types `Std`, `Spare`) and the mullion type "Tee" of it.
fn session() -> Session {
    let mut s = Session::new();
    let lines: Vec<Value> = (0..MULL.len()).map(|i| json!({"start": drawn(MULL[i]), "end": drawn(MULL[(i + 1) % MULL.len()])})).collect();
    run(
        &mut s,
        "family",
        json!({"name": "Mull", "category": "profile",
               "parameters": [{"name": "Cap", "kind": "length", "value": 20}],
               "types": {"Std": {}, "Spare": {}}, "profile": lines}),
    );
    run(&mut s, "type", json!({"category": "mullion", "name": "Tee", "profile": {"family": "Mull", "type": "Std"}}));
    s
}

fn grid(s: &mut Session, name: &str, mut curtain: Value) {
    if curtain["borders"] == json!("none") {
        curtain["borders"] = json!({"left": null, "right": null, "bottom": null, "top": null});
    }
    run(s, "type", json!({"category": "wall", "name": name, "curtain": curtain}));
}

fn wall(s: &mut Session, name: &str, length: f64, height: f64) -> u64 {
    run(s, "wall", json!({"points": [[0, 0], [length, 0]], "type": name, "height": height}))["ids"][0].as_u64().unwrap()
}

fn layout_of(s: &Session, id: u64) -> Layout {
    let Some(Element::Wall(w)) = s.model.elements.get(id) else { panic!("no wall {id}") };
    curtain::layout(&s.model, w)
}

fn mullions(l: &Layout) -> Vec<(&curtain::Part, &curtain::Shape)> {
    l.parts.iter().map(|p| (p, &l.shapes[p.shape as usize])).filter(|(_, s)| s.kind == PartKind::Mullion).collect()
}

fn panels_along(l: &Layout) -> Vec<(f64, f64)> {
    let mut out: Vec<(f64, f64)> =
        l.parts.iter().filter(|p| l.shapes[p.shape as usize].kind == PartKind::Panel).map(|p| l.along(p)).collect();
    out.sort_by(|a, b| a.0.total_cmp(&b.0));
    out.dedup();
    out
}

fn volume(tris: &[[[f64; 3]; 3]]) -> f64 {
    tris.iter()
        .map(|[a, b, c]| {
            let cross = [b[1] * c[2] - b[2] * c[1], b[2] * c[0] - b[0] * c[2], b[0] * c[1] - b[1] * c[0]];
            (a[0] * cross[0] + a[1] * cross[1] + a[2] * cross[2]) / 6.0
        })
        .sum()
}

fn has(tris: &[[[f64; 3]; 3]], p: [f64; 3]) -> bool {
    tris.iter().flatten().any(|q| (0..3).all(|k| (q[k] - p[k]).abs() < 1e-6))
}

/// A wall type of one vertical grid line at 1000, its mullion "Tee", and no borders.
fn one_vertical(s: &mut Session) {
    grid(
        s,
        "Tees",
        json!({"columns": {"segments": [1000]}, "rows": {"segments": [10000]}, "vertical": [[{"type": "Tee"}]], "horizontal": [[null]], "borders": "none"}),
    );
}

#[test]
fn a_mullion_type_takes_a_profile_family_and_is_as_big_as_its_outline() {
    let s = session();
    let t = &s.model.types.mullion["Tee"];
    assert_eq!(t.profile, curtain::MullionProfile::Family { family: "Mull".into(), type_name: "Std".into() });
    let sec = t.section(&s.model).unwrap();
    assert_eq!((sec.width, sec.depth), (80.0, 100.0));
    assert_eq!(sec.middle, [0.0, -10.0], "its box's centre from its origin");
    assert_eq!(sec.stop, Some((-10.0, 30.0)), "where the centre plane crosses it");
    let rect = s.model.types.mullion["50 x 150"].section(&s.model).unwrap();
    assert_eq!((rect.width, rect.depth, rect.middle), (50.0, 150.0, [0.0, 0.0]));
}

#[test]
fn the_type_command_shows_the_profile_and_turns_a_type_back_into_a_rectangle() {
    let mut s = session();
    let out = run(&mut s, "type", json!({"category": "mullion", "name": "Tee", "offset_y": 30}));
    assert_eq!(out["type"]["profile"], json!({"kind": "family", "family": "Mull", "type": "Std"}));
    assert_eq!(out["type"]["offset_y"], 30.0);
    let out = run(&mut s, "type", json!({"category": "mullion", "name": "Tee", "profile": null, "width": 60, "depth": 120}));
    assert_eq!(out["type"]["profile"], json!({"kind": "rectangular", "width": 60.0, "depth": 120.0}));
    let out = run(&mut s, "type", json!({"category": "mullion", "name": "Tee", "profile": {"family": "Mull", "type": "Spare"}}));
    assert_eq!(out["type"]["profile"]["type"], "Spare");
}

#[test]
fn a_profile_that_cant_be_is_refused_saying_what_to_fix() {
    let mut s = session();
    run(&mut s, "family", json!({"name": "Box", "category": "generic", "types": {"Box": {}}}));
    for (p, says) in [
        (json!({"category": "mullion", "name": "X", "profile": {"family": "Nothing", "type": "Std"}}), "Nothing"),
        (json!({"category": "mullion", "name": "X", "profile": {"family": "Mull", "type": "Nothing"}}), "Nothing"),
        (json!({"category": "mullion", "name": "X", "profile": {"family": "Box", "type": "Box"}}), "profile"),
        (json!({"category": "mullion", "name": "X", "profile": {"family": "Mull", "type": "Std"}, "width": 50}), "width"),
        (json!({"category": "mullion", "name": "X", "profile": {"family": "Mull"}}), "type"),
        (json!({"category": "mullion", "name": "X", "profile": "Mull"}), "profile"),
        (json!({"category": "mullion", "name": "X", "profile": {"family": 5, "type": "Std"}}), "profile"),
        (json!({"category": "cornermullion", "name": "X", "profile": {"family": "Mull", "type": "Std"}}), "corner"),
    ] {
        let e = fails(&mut s, "type", p.clone());
        assert!(e.contains(says), "{p}: {e}");
    }
}

#[test]
fn a_vertical_mullion_is_its_profile_carried_up_the_wall() {
    let mut s = session();
    one_vertical(&mut s);
    let id = wall(&mut s, "Tees", 2000.0, 3000.0);
    let l = layout_of(&s, id);
    let m = mullions(&l);
    assert_eq!(m.len(), 1);
    let (p, shape) = m[0];
    assert_eq!(shape.size, [80.0, 3000.0, 100.0]);
    assert_eq!(p.centre, [1000.0, 1500.0, -10.0], "its box's centre: the grid line, and the outline's middle across");
    assert!(shape.is_cut(), "drawn from its triangles, not a box");
    let tris = shape.tris();
    // (along, across, up) from its box's centre: each of the outline's corners, at its foot and its head.
    for c in MULL {
        for up in [-1500.0, 1500.0] {
            assert!(has(&tris, [c[0], c[1] + 10.0, up]), "{c:?} at {up}");
        }
    }
    assert!(!has(&tris, [40.0, -50.0, 1500.0]), "not the box's corner the outline leaves out");
    let v = volume(&tris);
    assert!((v - MULL_AREA * 3000.0).abs() < 1e-3, "outward and closed: {v}");
}

#[test]
fn a_horizontal_mullion_lays_the_profile_up_its_face() {
    let mut s = session();
    grid(
        &mut s,
        "Rails",
        json!({"columns": {"segments": [10000]}, "rows": {"segments": [1500]}, "vertical": [[null]], "horizontal": [[{"type": "Tee"}]], "borders": "none"}),
    );
    let id = wall(&mut s, "Rails", 2000.0, 3000.0);
    let l = layout_of(&s, id);
    let m = mullions(&l);
    assert_eq!(m.len(), 1);
    let (p, shape) = m[0];
    assert_eq!(shape.size, [2000.0, 80.0, 100.0]);
    assert_eq!(p.centre, [1000.0, 1500.0, -10.0]);
    let tris = shape.tris();
    // The profile's x runs up the wall's face for a horizontal mullion.
    for c in MULL {
        for along in [-1000.0, 1000.0] {
            assert!(has(&tris, [along, c[1] + 10.0, c[0]]), "{c:?} at {along}");
        }
    }
    let v = volume(&tris);
    assert!((v - MULL_AREA * 2000.0).abs() < 1e-3, "outward and closed: {v}");
}

#[test]
fn panels_stop_where_the_profile_crosses_its_centre_plane_on_each_side() {
    let mut s = session();
    one_vertical(&mut s);
    let id = wall(&mut s, "Tees", 2000.0, 3000.0);
    assert_eq!(panels_along(&layout_of(&s, id)), [(0.0, 990.0), (1030.0, 2000.0)]);
    // Moved along the face, the stops move with it.
    run(&mut s, "type", json!({"category": "mullion", "name": "Tee", "offset_x": 5}));
    assert_eq!(panels_along(&layout_of(&s, id)), [(0.0, 995.0), (1035.0, 2000.0)]);
}

#[test]
fn the_3d_view_pulls_glass_back_from_a_profiled_mullion_and_the_model_keeps_its_size() {
    use crate::view3d::{GLASS_PULL, Solid};
    let mut s = session();
    one_vertical(&mut s);
    let id = wall(&mut s, "Tees", 2000.0, 3000.0);
    // Along the wall, each panel's box in the 3D view: its end faces would lie on the stem's and fight it through the glass.
    let mut shown: Vec<f64> = crate::view3d::solids(&s.model)
        .iter()
        .filter_map(|x| match x {
            Solid::Box { owner, a, z, .. } if *owner == id && z.1 - z.0 > 2000.0 => Some(a.1 - a.0),
            _ => None,
        })
        .collect();
    shown.sort_by(f64::total_cmp);
    let close = |x: f64, y: f64| (x - y).abs() < 1e-9;
    assert_eq!(shown.len(), 2, "{shown:?}");
    assert!(close(shown[0], 970.0 - 2.0 * GLASS_PULL) && close(shown[1], 990.0 - 2.0 * GLASS_PULL), "{shown:?}");
    // The model, its schedules and IFC keep the panels' own size.
    assert_eq!(panels_along(&layout_of(&s, id)), [(0.0, 990.0), (1030.0, 2000.0)]);
}

#[test]
fn a_rectangular_mullion_still_stops_panels_at_its_box() {
    let mut s = session();
    grid(
        &mut s,
        "Plain",
        json!({"columns": {"segments": [1000]}, "rows": {"segments": [10000]}, "vertical": [[{"type": "50 x 150"}]], "horizontal": [[null]], "borders": "none"}),
    );
    let id = wall(&mut s, "Plain", 2000.0, 3000.0);
    let l = layout_of(&s, id);
    assert_eq!(panels_along(&l), [(0.0, 975.0), (1025.0, 2000.0)]);
    assert!(mullions(&l).iter().all(|(_, s)| !s.is_cut()), "a box");
}

#[test]
fn profiled_mullions_butt_where_boxes_would_mitre() {
    let mut s = session();
    let edge = json!({"type": "Tee", "join": "mitre"});
    grid(
        &mut s,
        "Frame",
        json!({"columns": {"segments": [4000]}, "rows": {"segments": [3000]}, "vertical": [[null]], "horizontal": [[null]],
               "borders": {"left": edge, "right": edge, "bottom": edge, "top": edge}}),
    );
    let id = wall(&mut s, "Frame", 4000.0, 3000.0);
    let l = layout_of(&s, id);
    let m = mullions(&l);
    assert_eq!(m.len(), 4);
    assert!(m.iter().all(|(_, s)| s.face.is_none() && s.plan.is_none()), "no mitred cut");
    // The verticals run through, the horizontals stop between them: 3000 + 3000 + 2 × (4000 − 2 × 80) of the profile.
    let total: f64 = m.iter().map(|(_, s)| volume(&s.tris())).sum();
    assert!((total - MULL_AREA * (6000.0 + 2.0 * 3840.0)).abs() < 1e-2, "{total}");
}

#[test]
fn angle_turns_the_profile_about_its_origin() {
    let mut s = session();
    run(&mut s, "type", json!({"category": "mullion", "name": "Tee", "rotation": 90}));
    let sec = s.model.types.mullion["Tee"].section(&s.model).unwrap();
    assert!((sec.width - 100.0).abs() < 1e-9 && (sec.depth - 80.0).abs() < 1e-9, "{} {}", sec.width, sec.depth);
    // Revit's Angle is from -90 to 90.
    let e = fails(&mut s, "type", json!({"category": "mullion", "name": "Tee", "rotation": 120}));
    assert!(e.contains("-90 to 90"), "{e}");
}

#[test]
fn angle_turns_a_rectangle_too_as_revit_does() {
    let mut s = session();
    run(&mut s, "type", json!({"category": "mullion", "name": "50 x 150", "rotation": 90}));
    let sec = s.model.types.mullion["50 x 150"].section(&s.model).unwrap();
    assert!((sec.width - 150.0).abs() < 1e-9 && (sec.depth - 50.0).abs() < 1e-9, "{} {}", sec.width, sec.depth);
    // Turned, it is its outline swept, and stops panels where it crosses the grid's plane, as a profile does.
    let (from, to) = sec.stop.unwrap();
    assert!((from + 75.0).abs() < 1e-9 && (to - 75.0).abs() < 1e-9, "{from} {to}");
    grid(
        &mut s,
        "Plain",
        json!({"columns": {"segments": [1000]}, "rows": {"segments": [10000]}, "vertical": [[{"type": "50 x 150"}]], "horizontal": [[null]], "borders": "none"}),
    );
    let id = wall(&mut s, "Plain", 2000.0, 3000.0);
    let l = layout_of(&s, id);
    assert!(mullions(&l).iter().all(|(_, s)| s.profile.is_some()), "drawn from its outline");
    let along = panels_along(&l);
    let want = [(0.0, 925.0), (1075.0, 2000.0)];
    assert!(along.len() == 2 && along.iter().zip(want).all(|(a, b)| (a.0 - b.0).abs() < 1e-6 && (a.1 - b.1).abs() < 1e-6), "{along:?}");
    // A corner mullion's rotation is its own, and is not Revit's Angle.
    run(&mut s, "type", json!({"category": "cornermullion", "name": "Post", "width": 50, "depth": 50, "rotation": 135}));
}

#[test]
fn position_is_perpendicular_to_face_unless_parallel_to_ground() {
    let mut s = session();
    assert_eq!(run(&mut s, "type", json!({"category": "mullion", "name": "Tee"}))["type"]["position"], json!(null), "the usual, left out");
    let r = run(&mut s, "type", json!({"category": "mullion", "name": "Tee", "position": "parallel_to_ground"}));
    assert_eq!(r["type"]["position"], "parallel_to_ground");
    // Kept when another value changes, and set back.
    run(&mut s, "type", json!({"category": "mullion", "name": "Tee", "offset_x": 1}));
    assert_eq!(s.model.types.mullion["Tee"].position, curtain::MullionPosition::ParallelToGround);
    run(&mut s, "type", json!({"category": "mullion", "name": "Tee", "position": "perpendicular_to_face"}));
    assert_eq!(s.model.types.mullion["Tee"].position, curtain::MullionPosition::PerpendicularToFace);
    let e = fails(&mut s, "type", json!({"category": "mullion", "name": "Tee", "position": "sideways"}));
    assert!(e.contains("perpendicular_to_face") && e.contains("parallel_to_ground"), "{e}");
    let e = fails(
        &mut s,
        "type",
        json!({"category": "cornermullion", "name": "Post", "width": 50, "depth": 50, "position": "parallel_to_ground"}),
    );
    assert!(e.contains("corner"), "{e}");
}

/// A horizontal Tee's corners on a wall leaning `slant` degrees, as (across the wall in plan, up) in the model, from the
/// least of each.
fn horizontal_on_a_slant(position: &str, slant: f64) -> Vec<(i64, i64)> {
    let mut s = session();
    run(&mut s, "type", json!({"category": "mullion", "name": "Tee", "position": position}));
    grid(
        &mut s,
        "Rails",
        json!({"columns": {"segments": [10000]}, "rows": {"segments": [1500]}, "vertical": [[null]], "horizontal": [[{"type": "Tee"}]], "borders": "none"}),
    );
    let id = run(&mut s, "wall", json!({"points": [[0, 0], [2000, 0]], "type": "Rails", "height": 3000, "slant": slant}))["ids"][0]
        .as_u64()
        .unwrap();
    let l = layout_of(&s, id);
    let (p, shape) = mullions(&l)[0];
    let ax = l.surface.axes(p.centre[0], p.turn);
    let world = |c: [f64; 3]| -> [f64; 3] { std::array::from_fn(|k| ax[0][k] * c[0] + ax[1][k] * c[1] + ax[2][k] * c[2]) };
    let pts: Vec<[f64; 3]> = shape.tris().iter().flatten().filter(|c| c[0] < 0.0).map(|&c| world(c)).collect();
    let lo = pts.iter().fold([f64::MAX; 3], |lo, q| std::array::from_fn(|k| lo[k].min(q[k])));
    let mut out: Vec<(i64, i64)> =
        pts.iter().map(|q| (((q[1] - lo[1]) * 100.0).round() as i64, ((q[2] - lo[2]) * 100.0).round() as i64)).collect();
    out.sort();
    out.dedup();
    out
}

#[test]
fn parallel_to_ground_stands_a_horizontals_profile_level_on_a_sloped_face() {
    // The Tee as it stands on an upright wall: across in plan, and up.
    let upright = horizontal_on_a_slant("perpendicular_to_face", 0.0);
    assert_eq!(upright.len(), 8, "{upright:?}");
    // On a face leaning 30°, perpendicular to it the profile leans too; parallel to the ground it stands as on an upright wall.
    assert_ne!(horizontal_on_a_slant("perpendicular_to_face", 30.0), upright);
    assert_eq!(horizontal_on_a_slant("parallel_to_ground", 30.0), upright);
    assert_eq!(horizontal_on_a_slant("parallel_to_ground", -20.0), upright);
}

#[test]
fn the_profile_follows_its_familys_rename_and_purge_keeps_it() {
    let mut s = session();
    run(&mut s, "family", json!({"name": "Mull", "rename": "Mullion Tee"}));
    assert_eq!(
        s.model.types.mullion["Tee"].profile,
        curtain::MullionProfile::Family { family: "Mullion Tee".into(), type_name: "Std".into() }
    );
    run(&mut s, "rename_type", json!({"family": "Mullion Tee", "type": "Std", "name": "Standard"}));
    assert_eq!(
        s.model.types.mullion["Tee"].profile,
        curtain::MullionProfile::Family { family: "Mullion Tee".into(), type_name: "Standard".into() }
    );
    let out = run(&mut s, "purge", json!({"kinds": ["family"], "dry_run": true}));
    assert!(!out.to_string().contains("Mullion Tee"), "a family a mullion type uses stays: {out}");
    // A type of it a mullion type names can't go.
    let e = fails(&mut s, "delete_type", json!({"family": "Mullion Tee", "type": "Standard"}));
    assert!(e.contains("Tee") || e.contains("used"), "{e}");
}

#[test]
fn a_profiled_type_goes_through_a_file() {
    let mut s = session();
    one_vertical(&mut s);
    wall(&mut s, "Tees", 2000.0, 3000.0);
    let text = s.model.to_json().unwrap();
    let (back, left_out) = Model::read(&text).unwrap();
    assert!(left_out.is_empty(), "{left_out:?}");
    assert_eq!(back.types.mullion["Tee"], s.model.types.mullion["Tee"]);
}

#[test]
fn hostile_profiles_never_panic() {
    let mut s = session();
    for p in [
        json!({"category": "mullion", "name": "X", "profile": {"family": "Mull", "type": "Std"}, "offset_x": f64::MAX}),
        json!({"category": "mullion", "name": "X", "profile": {"family": "Mull", "type": "Std"}, "rotation": "x"}),
        json!({"category": "mullion", "name": "X", "profile": {"family": "", "type": ""}}),
        json!({"category": "mullion", "name": "X", "profile": {"family": "Mull", "type": "Std", "extra": 1}}),
        json!({"category": "mullion", "name": "X", "profile": []}),
    ] {
        let _ = s.execute("type", &p);
    }
    assert!(!s.model.types.mullion.contains_key("X"));
}

// ---------- drawn where a view cuts it ----------

/// The fills `owner` has in the plan of the first level, near (1000, 0), as model rings.
fn plan_fills(s: &Session, owner: u64) -> Vec<Vec<crate::geom::P2>> {
    use crate::render::{self, Prim};
    let level = s.model.levels()[0].0;
    let view = render::View { scale: 2.0, cx: 1000.0, cy: 0.0, width: 1200, height: 1200, angle: 0.0 };
    let d = render::draw(&s.model, level, view);
    d.prims
        .iter()
        .zip(&d.owners)
        .filter(|(_, o)| **o == Some(owner))
        .flat_map(|(p, _)| match p {
            Prim::Fill { rings, .. } => rings.iter().map(|r| r.iter().map(|q| view.mm(*q)).collect()).collect(),
            _ => Vec::new(),
        })
        .collect()
}

#[test]
fn a_plan_cuts_a_profiled_mullion_to_its_outline_not_its_box() {
    let mut s = session();
    one_vertical(&mut s);
    let id = wall(&mut s, "Tees", 2000.0, 3000.0);
    let fills = plan_fills(&s, id);
    assert!(!fills.is_empty(), "the mullion is filled where the plan cuts it");
    let area: f64 = fills.iter().map(|r| crate::geom::area(r).abs()).sum();
    // To within a pixel's rounding round the outline (half a millimetre at 2 px a millimetre).
    assert!((area - MULL_AREA).abs() < 0.02 * MULL_AREA, "the T's area, {MULL_AREA}, not its box's, 8000: {area}");
    // Its corners, with the exterior toward the wall's exterior side: the cap's far corner on the cap's side of the body.
    let xs: Vec<f64> = fills.iter().flatten().map(|p| p.0).collect();
    let (lo, hi) = xs.iter().fold((f64::MAX, f64::MIN), |(l, h), x| (l.min(*x), h.max(*x)));
    assert!((lo - 960.0).abs() < 1.0 && (hi - 1040.0).abs() < 1.0, "{lo} {hi}");
}

#[test]
fn a_plan_cuts_a_hollow_profile_to_its_outline_with_its_holes_open() {
    use crate::geom::P2;
    let mut s = session();
    // A storefront mullion, in inches: a 2" by 5" tube with a glazing pocket each side, a chamfered face and two hollows.
    let inch = |c: &[[f64; 2]]| -> Vec<[f64; 2]> { c.iter().map(|p| [p[0] * 25.4, p[1] * 25.4]).collect() };
    let ring = |c: &[[f64; 2]]| -> Vec<Value> {
        let c = inch(c);
        (0..c.len()).map(|i| json!({"start": c[i], "end": c[(i + 1) % c.len()]})).collect()
    };
    let mut lines = ring(&[
        [-1.0, -2.625],
        [-0.875, -2.75],
        [0.875, -2.75],
        [1.0, -2.625],
        [1.0, -0.5],
        [0.5, -0.5],
        [0.5, 0.5],
        [1.0, 0.5],
        [1.0, 2.25],
        [-1.0, 2.25],
        [-1.0, 0.5],
        [-0.5, 0.5],
        [-0.5, -0.5],
        [-1.0, -0.5],
    ]);
    lines.extend(ring(&[[-0.875, 0.625], [0.875, 0.625], [0.875, 2.125], [-0.875, 2.125]]));
    lines.extend(ring(&[[-0.875, -2.625], [0.875, -2.625], [0.875, -0.625], [-0.875, -0.625]]));
    run(&mut s, "family", json!({"name": "Storefront", "category": "profile", "types": {"T": {}}, "profile": lines}));
    run(&mut s, "type", json!({"category": "mullion", "name": "Storefront", "profile": {"family": "Storefront", "type": "T"}}));
    grid(
        &mut s,
        "Fronts",
        json!({"columns": {"segments": [1000]}, "rows": {"segments": [10000]}, "vertical": [[{"type": "Storefront"}]], "horizontal": [[null]], "borders": "none"}),
    );
    let id = wall(&mut s, "Fronts", 2000.0, 3000.0);
    run(&mut s, "scale", json!({"view": "Level 1", "scale": 5}));
    // The mullion's outline and hollows, in the plan's millimetres: x along the wall from its box's centre, y across it.
    let l = layout_of(&s, id);
    let (p, shape) = mullions(&l)[0];
    let Some(profiled) = &shape.profile else { panic!("profiled") };
    let region = &profiled.rings[0];
    assert_eq!(region.holes.len(), 2);
    let [along, up, across] = p.centre;
    let (ax, o) = (l.surface.axes(along, p.turn), l.surface.at(along, up, across));
    let world = |c: &P2| P2(o[0] + ax[0][0] * c.0 + ax[1][0] * c.1, o[1] + ax[0][1] * c.0 + ax[1][1] * c.1);
    let outline: Vec<P2> = region.outer.iter().map(world).collect();
    let around = |r: &[P2]| -> f64 { (0..r.len()).map(|i| r[i].dist(r[(i + 1) % r.len()])).sum() };
    let edges = std::iter::once(&region.outer).chain(&region.holes).map(|r| around(r)).sum::<f64>();
    // What the plan draws of it, two pixels a millimetre.
    use crate::render::{self, Prim};
    let view = render::View { scale: 2.0, cx: 1000.0, cy: 0.0, width: 1200, height: 1200, angle: 0.0 };
    let d = render::draw(&s.model, s.model.levels()[0].0, view);
    let mine = |q: &(f32, f32)| {
        let q = view.mm(*q);
        let n = outline.len();
        crate::geom::contains(&outline, q) || (0..n).any(|i| crate::geom::dist_to_segment(q, outline[i], outline[(i + 1) % n]) < 1.0)
    };
    // Its cut lines: the outline and each hollow, once each, and nothing across it. Pieces of it each outlined would draw
    // seams across the solid, and their sharp corners, mitred, the spikes a plan showed.
    let lines: Vec<Vec<P2>> = d
        .prims
        .iter()
        .zip(&d.owners)
        .filter(|(_, o)| **o == Some(id))
        .filter_map(|(p, _)| match p {
            Prim::Line { pts, closed: true, .. } if pts.iter().all(mine) => Some(pts.iter().map(|q| view.mm(*q)).collect()),
            _ => None,
        })
        .collect();
    assert_eq!(lines.len(), 3, "the outline and its two hollows: {} rings", lines.len());
    let drawn: f64 = lines.iter().map(|r| around(r)).sum();
    assert!((drawn - edges).abs() < 0.01 * edges, "its edges, {edges} mm long, drawn once: {drawn}");
    // Its fill as a front end draws it, each ring cut in triangles by ear (the desktop's canvas does): together the tube less
    // its pockets, chamfers and hollows.
    let tri = |a: P2, b: P2, c: P2| ((b.0 - a.0) * (c.1 - a.1) - (c.0 - a.0) * (b.1 - a.1)).abs() / 2.0;
    let fills: Vec<Vec<P2>> = d
        .prims
        .iter()
        .zip(&d.owners)
        .filter(|(_, o)| **o == Some(id))
        .filter_map(|(p, _)| match p {
            Prim::Fill { rings, .. } => Some(
                rings.iter().filter(|r| r.iter().all(mine)).map(|r| r.iter().map(|q| view.mm(*q)).collect::<Vec<P2>>()).collect::<Vec<_>>(),
            ),
            _ => None,
        })
        .flatten()
        .collect();
    let cut: f64 = fills.iter().flat_map(|r| crate::geom::triangulate(r).into_iter().map(move |[a, b, c]| tri(r[a], r[b], r[c]))).sum();
    let want = (10.0 - 1.0 - 0.125 * 0.125 - 1.75 * 1.5 - 1.75 * 2.0) * 25.4 * 25.4;
    assert!((cut - want).abs() < 0.03 * want, "its triangles cover the tube less its hollows, {want} square mm: {cut}");
}

// ---------- IFC ----------

#[test]
fn ifc_writes_a_profiled_mullion_as_its_outline_swept() {
    let mut s = session();
    one_vertical(&mut s);
    wall(&mut s, "Tees", 2000.0, 3000.0);
    let f = crate::ifc::export(&s.model);
    let line = |n: &str| f.lines().find(|l| l.starts_with(&format!("{n}="))).unwrap_or_else(|| panic!("no {n}")).to_string();
    // The references a line makes, in order, after its own number.
    let refs = |l: &str| -> Vec<String> {
        let body = l.split_once('=').map_or("", |x| x.1);
        body.split('#').skip(1).map(|x| format!("#{}", x.chars().take_while(char::is_ascii_digit).collect::<String>())).collect()
    };
    let members: Vec<&str> = f.lines().filter(|l| l.contains("=IFCMEMBER(")).collect();
    assert_eq!(members.len(), 1);
    // The member's shape (its last reference but its placement's), its representation, its solid, its profile and its outline:
    // the T's eight corners from its box's centre.
    let shape = refs(members[0])[1].clone();
    let rep = line(&refs(&line(&shape))[0]);
    assert!(rep.contains("'SweptSolid'"), "{rep}");
    let solid = line(refs(&rep).last().unwrap());
    assert!(solid.contains("=IFCEXTRUDEDAREASOLID(") && solid.contains(",3000.)"), "{solid}");
    let profile = line(&refs(&solid)[0]);
    assert!(profile.contains("IFCARBITRARYCLOSEDPROFILEDEF"), "{profile}");
    let poly = line(&refs(&profile)[0]);
    let points: Vec<String> = refs(&poly).iter().map(|p| line(p)).collect();
    for c in MULL {
        let want = format!("IFCCARTESIANPOINT(({}.,{}.));", c[0], c[1] + 10.0);
        assert!(points.iter().any(|p| p.ends_with(&want)), "{want} in {points:?}");
    }
    let f2 = crate::ifc::export_as(&s.model, crate::ifc::Origin::default(), crate::ifc::Schema::Ifc2x3);
    assert!(f2.contains("IFCEXTRUDEDAREASOLID"), "IFC2x3 too");
}

/// Pictures of a curtain wall framed in "Tee" mullions, for a person to look at: `BIMCRAFT_MULLION_SHOTS=<folder>` writes its
/// 3D view from the south-east and from the north-east, and its plan.
#[test]
fn mullion_shots() {
    let Ok(folder) = std::env::var("BIMCRAFT_MULLION_SHOTS") else { return };
    std::fs::create_dir_all(&folder).unwrap();
    let mut s = session();
    let edge = json!({"type": "Tee"});
    grid(
        &mut s,
        "Tees",
        json!({"columns": {"segments": [600]}, "rows": {"segments": [700]}, "vertical": [[edge]], "horizontal": [[edge]],
               "borders": {"left": edge, "right": edge, "bottom": edge, "top": edge}}),
    );
    wall(&mut s, "Tees", 1800.0, 1800.0);
    let path = |name: &str| std::path::Path::new(&folder).join(name).to_string_lossy().to_string();
    run(
        &mut s,
        "render",
        json!({"view": "{3D}", "width": 1600, "height": 1200, "azimuth": 300, "elevation": 20, "path": path("mullions-3d-exterior.png")}),
    );
    run(
        &mut s,
        "render",
        json!({"view": "{3D}", "width": 1600, "height": 1200, "azimuth": 60, "elevation": 20, "path": path("mullions-3d-interior.png")}),
    );
    // At 1:5, for the pens to be a detail's, not a 1:100 plan's.
    run(&mut s, "scale", json!({"view": "Level 1", "scale": 5}));
    let level = s.model.levels()[0].0;
    let view = crate::render::View { scale: 4.0, cx: 600.0, cy: 0.0, width: 1600, height: 1000, angle: 0.0 };
    let png = crate::render::png(&crate::render::draw(&s.model, level, view)).unwrap();
    std::fs::write(path("mullions-plan.png"), png).unwrap();
    let section = run(&mut s, "section", json!({"start": [900, 600], "end": [900, -600], "name": "Across"}))["id"].clone();
    run(&mut s, "scale", json!({"view": section, "scale": 5}));
    run(&mut s, "render", json!({"view": section, "width": 1600, "height": 1600, "path": path("mullions-section.png")}));
}
