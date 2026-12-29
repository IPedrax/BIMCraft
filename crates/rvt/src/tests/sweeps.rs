//! Wall sweeps: rebuilt as BIMCraft's own on the wall they run along, their profile cut from the solid Revit draws, or brought in as
//! that solid with the reason.
//!
//! Revit's solid is made here the round-trip way: the sweep a BIMCraft model builds on the imported wall, its triangles written as
//! the sweep's graphics (a mesh, feet). The import must come back with that sweep.

use std::collections::BTreeMap;

use super::walls::{base, import, straight, wall_of, walls};
use crate::project_fixture::{NameEntry, Project, Rec, V, ginfo, graphics_block, root, tree_bytes};
use bimcraft_core::family::sketch::{FormCurve, FormLine};
use bimcraft_core::family::{Category, Expr, Family};
use bimcraft_core::geom::P2;
use bimcraft_core::model::{Element, Model};
use bimcraft_core::view3d::P3;
use bimcraft_core::walls::sweeps::{SweepFace, SweepReturns, WallSweep, built_sweep, preview};

const CORNICES: i64 = -2_000_181;
const PROFILES: i64 = -2_003_000;

/// A profile family of one type, `name`, its outline the ring `corners` (mm, +x out of the face, +y up).
fn profile(name: &str, corners: &[[f64; 2]]) -> Family {
    let n = corners.len();
    let lines = (0..n)
        .map(|k| {
            let (p, q) = (corners[k], corners[(k + 1) % n]);
            FormLine {
                id: Default::default(),
                guid: Default::default(),
                curve: FormCurve::Line {
                    start: [Expr::Number(p[0]), Expr::Number(p[1])],
                    end: [Expr::Number(q[0]), Expr::Number(q[1])],
                    turn: None,
                },
                axis: false,
            }
        })
        .collect();
    Family {
        category: Category::Profile,
        profile: lines,
        types: BTreeMap::from([(name.to_string(), BTreeMap::new())]),
        ..Default::default()
    }
}

/// An L: 150 out at the bottom for 50 up, then 60 out up to 200.
const ELL: [[f64; 2]; 6] = [[0.0, 0.0], [150.0, 0.0], [150.0, 50.0], [60.0, 50.0], [60.0, 200.0], [0.0, 200.0]];

fn sweep(face: SweepFace, height: f64, offset: f64, flip: bool, (start_offset, end_offset): (f64, f64)) -> WallSweep {
    WallSweep {
        id: Default::default(),
        guid: Default::default(),
        profile: "Cornice".into(),
        type_name: "Cornice".into(),
        face,
        height,
        offset,
        flip,
        material: String::new(),
        comments: String::new(),
        mark: String::new(),
        returns: SweepReturns::default(),
        vertical: false,
        along: 0.0,
        start_offset,
        end_offset,
    }
}

/// The wall project (wall 100) and, in its import, the model and the wall's id: what the sweeps are built on.
fn project() -> (Project, Model, bimcraft_core::model::Id) {
    let mut p = base(2024);
    straight(&mut p, 100, false);
    let i = import(&p);
    let [(wall, _)] = walls(&i)[..] else { panic!("{:?}", i.skipped) };
    let mut m = i.model.clone();
    m.families.insert("Cornice".into(), profile("Cornice", &ELL));
    (p, m, wall)
}

/// The profile families the import made: those a new project (which has fascia and gutter profiles) doesn't start with.
fn profiles_made(i: &bimcraft_core::import::Imported) -> Vec<&str> {
    let starters = Model::new("New").families;
    let made = i.model.families.iter().filter(|(n, f)| f.category == Category::Profile && !starters.contains_key(*n));
    made.map(|(n, _)| n.as_str()).collect()
}

/// Writes triangles `tris` (mm, the project's axes) as element `id`'s graphics, a mesh in feet, and the sweep's record naming `refs`.
fn drawn(p: &mut Project, id: u32, tris: &[[P3; 3]], refs: &[u64]) {
    let feet: Vec<[f32; 3]> = tris.iter().flatten().map(|v| v.map(|c| (c / 304.8) as f32)).collect();
    let mut b = [f64::INFINITY, f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY];
    for v in &feet {
        for k in 0..3 {
            b[k] = b[k].min(f64::from(v[k]));
            b[k + 3] = b[k + 3].max(f64::from(v[k]));
        }
    }
    let points = V::Counted(feet.iter().map(|p| V::Seq(p.iter().map(|v| V::F32(*v)).collect())).collect());
    let facets = V::Counted((0..tris.len()).map(|k| V::Seq((0..3).map(|j| V::U16((3 * k + j) as u16)).collect())).collect());
    let mut objects = crate::project_fixture::Objects::new();
    objects.insert(2, root(id, vec![V::Own(3, "GPolyMesh")], b, b));
    objects.insert(3, ("GPolyMesh", vec![ginfo(0), V::Inline("FloatMesh", vec![points, facets])]));
    p.recs.push(Rec::new(id, CORNICES).at(b, refs));
    p.graphics.extend(graphics_block(id, &tree_bytes(&objects)));
}

fn sweeps_of(i: &bimcraft_core::import::Imported) -> Vec<&WallSweep> {
    i.model
        .elements
        .values()
        .filter_map(|e| match e {
            Element::Wall(w) => Some(w.sweeps.iter()),
            _ => None,
        })
        .flatten()
        .collect()
}

fn components(i: &bimcraft_core::import::Imported) -> usize {
    i.model.elements.values().filter(|e| matches!(e, Element::Component(_))).count()
}

fn outline(f: &Family, t: &str) -> Vec<P2> {
    let r = f.profile_regions(t, &Default::default()).unwrap();
    let [region] = &r[..] else { panic!("{r:?}") };
    region.outer.clone()
}

/// Whether two rings have the same corners, wherever each starts and whichever way it runs.
fn same_corners(a: &[P2], b: &[[f64; 2]]) -> bool {
    let mut a: Vec<(i64, i64)> = a.iter().map(|p| ((p.0 * 10.0).round() as i64, (p.1 * 10.0).round() as i64)).collect();
    let mut b: Vec<(i64, i64)> = b.iter().map(|p| ((p[0] * 10.0).round() as i64, (p[1] * 10.0).round() as i64)).collect();
    a.sort_unstable();
    b.sort_unstable();
    a == b
}

#[test]
fn a_straight_sweep_along_one_wall_comes_in_as_that_walls_sweep_its_profile_cut_from_its_shape() {
    for face in [SweepFace::Exterior, SweepFace::Interior] {
        let (mut p, m, wall) = project();
        let want = sweep(face, 1000.0, 0.0, false, (0.0, 0.0));
        drawn(&mut p, 300, &preview(&m, wall, &want), &[100, 800]);
        p.names.push(NameEntry { id: 800, name: "Cornice".into(), category: PROFILES });
        let i = import(&p);
        assert!(i.model.check().is_ok(), "{:?}", i.model.check());
        let [s] = sweeps_of(&i)[..] else { panic!("{face:?}: {:?}", i.skipped) };
        assert_eq!((s.face, s.flip, s.type_name.as_str()), (face, false, "Cornice"), "{s:?}");
        assert_eq!((s.height, s.offset, s.start_offset, s.end_offset), (1000.0, 0.0, 0.0, 0.0), "{s:?}");
        assert!(same_corners(&outline(&i.model.families[&s.profile], &s.type_name), &ELL));
        assert_eq!(i.model.families[&s.profile].category, Category::Profile);
        // Not a component as well.
        assert_eq!(components(&i), 0, "{:?}", i.skipped);
        let notes = i.skipped.join("\n");
        assert!(notes.contains("1 wall sweep: comes in as a wall sweep on its wall"), "{notes}");
    }
}

#[test]
fn a_sweep_off_its_face_short_of_its_ends_comes_in_so() {
    let (mut p, m, wall) = project();
    let want = sweep(SweepFace::Exterior, 2400.0, 25.0, false, (600.0, 1200.0));
    drawn(&mut p, 300, &preview(&m, wall, &want), &[100, 800]);
    p.names.push(NameEntry { id: 800, name: "Cornice".into(), category: PROFILES });
    let i = import(&p);
    let [s] = sweeps_of(&i)[..] else { panic!("{:?}", i.skipped) };
    assert_eq!((s.height, s.offset, s.start_offset, s.end_offset), (2400.0, 25.0, 600.0, 1200.0), "{s:?}");
}

#[test]
fn a_mirrored_sweep_of_a_profile_already_made_is_that_profile_flipped_and_an_unnamed_one_is_named_by_its_id() {
    let (mut p, m, wall) = project();
    let one = sweep(SweepFace::Exterior, 500.0, 0.0, false, (0.0, 0.0));
    // Flipped, the profile mirrors across its origin's upright line: 150 out, it stands on the face.
    let two = sweep(SweepFace::Exterior, 2000.0, 150.0, true, (0.0, 0.0));
    let three = sweep(SweepFace::Interior, 500.0, 0.0, false, (0.0, 0.0));
    drawn(&mut p, 300, &preview(&m, wall, &one), &[100, 800]);
    drawn(&mut p, 301, &preview(&m, wall, &two), &[100, 800]);
    drawn(&mut p, 302, &preview(&m, wall, &three), &[100]);
    p.names.push(NameEntry { id: 800, name: "Cornice".into(), category: PROFILES });
    let i = import(&p);
    assert!(i.model.check().is_ok(), "{:?}", i.model.check());
    let got = sweeps_of(&i);
    assert_eq!(got.len(), 3, "{:?}", i.skipped);
    let by_height = |h: f64, face: SweepFace| got.iter().find(|s| s.height == h && s.face == face).copied();
    let (Some(a), Some(b), Some(c)) =
        (by_height(500.0, SweepFace::Exterior), by_height(2000.0, SweepFace::Exterior), by_height(500.0, SweepFace::Interior))
    else {
        panic!("{got:?}")
    };
    assert_eq!((a.profile.as_str(), a.flip), ("Cornice", false));
    assert_eq!((b.profile.as_str(), b.flip, b.offset), ("Cornice", true, 150.0), "{b:?}");
    assert_eq!(c.profile, "Revit sweep profile 302");
    assert_eq!(profiles_made(&i), ["Cornice", "Revit sweep profile 302"]);
}

#[test]
fn a_sweep_whose_profile_is_named_as_a_starter_ones_makes_its_own() {
    let (mut p, m, wall) = project();
    drawn(&mut p, 300, &preview(&m, wall, &sweep(SweepFace::Exterior, 500.0, 0.0, false, (0.0, 0.0))), &[100, 800]);
    p.names.push(NameEntry { id: 800, name: "Fascia Board".into(), category: PROFILES });
    let i = import(&p);
    assert!(i.model.check().is_ok(), "{:?}", i.model.check());
    let [s] = sweeps_of(&i)[..] else { panic!("{:?}", i.skipped) };
    assert_eq!(s.profile, "Fascia Board (2)");
    assert_eq!(profiles_made(&i), ["Fascia Board (2)"]);
    // The starter is as every new project has it.
    let starter = |m: &Model| m.families["Fascia Board"].profile.iter().map(|l| format!("{:?}", l.curve)).collect::<Vec<_>>();
    assert_eq!(starter(&i.model), starter(&Model::new("New")));
}

#[test]
fn a_sweep_whose_shape_its_rebuilt_sweep_isnt_comes_in_as_its_shape_with_the_reason() {
    // Returns at both ends at 45°: the cut gives its profile, but neither square ends nor right-angled returns hold what Revit's does.
    let (mut p, m, wall) = project();
    let mut returned = sweep(SweepFace::Exterior, 1000.0, 0.0, false, (600.0, 600.0));
    returned.returns = SweepReturns { start: true, end: true, start_angle: Some(45.0), end_angle: Some(45.0), ..Default::default() };
    drawn(&mut p, 300, &preview(&m, wall, &returned), &[100, 800]);
    // One that names no wall.
    let plain = sweep(SweepFace::Exterior, 1500.0, 0.0, false, (0.0, 0.0));
    drawn(&mut p, 301, &preview(&m, wall, &plain), &[800]);
    p.names.push(NameEntry { id: 800, name: "Cornice".into(), category: PROFILES });
    let i = import(&p);
    assert!(i.model.check().is_ok(), "{:?}", i.model.check());
    assert!(sweeps_of(&i).is_empty(), "{:?}", sweeps_of(&i));
    assert_eq!(components(&i), 2, "{:?}", i.skipped);
    let notes = i.skipped.join("\n");
    assert!(notes.contains("isn't rebuilt as a wall sweep, the sweep rebuilt from it doesn't"), "{notes}");
    assert!(notes.contains("isn't rebuilt as a wall sweep, its host wall isn't named"), "{notes}");
    assert!(notes.contains("comes in with its shape"), "{notes}");
    // No profile family is left over from the one that fell back.
    assert!(profiles_made(&i).is_empty(), "{:?}", profiles_made(&i));
}

#[test]
fn a_sweeps_material_is_the_one_its_lists_name() {
    let (mut p, m, wall) = project();
    drawn(&mut p, 300, &preview(&m, wall, &sweep(SweepFace::Exterior, 1000.0, 0.0, false, (0.0, 0.0))), &[100, 800, 700]);
    p.names.push(NameEntry { id: 800, name: "Cornice".into(), category: PROFILES });
    let i = import(&p);
    let [s] = sweeps_of(&i)[..] else { panic!("{:?}", i.skipped) };
    assert_eq!(s.material, "Brick");
    assert!(i.model.check().is_ok(), "{:?}", i.model.check());
}

#[test]
fn reveals_are_listed_as_not_read_yet() {
    let mut p = base(2024);
    straight(&mut p, 100, false);
    p.recs.push(Rec::new(300, -2_000_182).at([0.0, 0.3, 3.0, 20.0, 0.4, 3.2], &[100]));
    let i = import(&p);
    let notes = i.skipped.join("\n");
    assert!(notes.contains("1 reveal left out, reveals aren't read yet"), "{notes}");
}

#[test]
fn hostile_sweep_shapes_never_panic_and_what_comes_in_checks_out() {
    let (mut p, m, wall) = project();
    let good = preview(&m, wall, &sweep(SweepFace::Exterior, 1000.0, 0.0, false, (0.0, 0.0)));
    // Half its triangles (an open shell), one squashed flat, and one far off.
    drawn(&mut p, 300, &good[..good.len() / 2], &[100, 800]);
    let flat: Vec<[P3; 3]> = good.iter().map(|t| t.map(|v| [v[0], v[1], 1000.0])).collect();
    drawn(&mut p, 301, &flat, &[100, 800]);
    let far: Vec<[P3; 3]> = good.iter().map(|t| t.map(|v| [v[0] + 1e5, v[1], v[2]])).collect();
    drawn(&mut p, 302, &far, &[100, 800, 100, 300, 4_000_000_000]);
    let i = import(&p);
    assert!(i.model.check().is_ok(), "{:?}", i.model.check());
    super::sweep(&p, 0x5eed, 60, |i, _| {
        assert!(i.model.check().is_ok());
    });
}

#[test]
fn a_sweep_round_a_corner_comes_in_as_a_sweep_on_each_wall_mitred_where_they_meet() {
    // Its lists naming both walls, and naming one only (a sweep round a chimney can name some of its sides): found on both.
    for (face, refs) in
        [(SweepFace::Exterior, &[100, 101, 800][..]), (SweepFace::Interior, &[100, 101, 800][..]), (SweepFace::Exterior, &[100, 800][..])]
    {
        let mut p = base(2024);
        straight(&mut p, 100, false);
        let line = crate::project_fixture::line_bytes(0.0, 15.0, [20.0, 0.0, 0.0], [0.0, 1.0, 0.0]);
        wall_of(&mut p, 101, [19.625, 0.0, 0.0, 20.375, 15.0, 10.0], &[10, 11, 500, 101], line);
        let i = import(&p);
        let ids: Vec<_> = walls(&i).into_iter().map(|(id, _)| id).collect();
        assert_eq!(ids.len(), 2, "{:?}", i.skipped);
        let mut m = i.model.clone();
        m.families.insert("Cornice".into(), profile("Cornice", &ELL));
        for &w in &ids {
            if let Some(Element::Wall(x)) = m.elements.get_mut(w) {
                x.sweeps.push(sweep(face, 1000.0, 0.0, false, (0.0, 0.0)));
            }
        }
        let tris: Vec<[P3; 3]> = ids.iter().flat_map(|&w| built_sweep(&m, w, 0)).collect();
        // Revit's one sweep: the solid of both.
        drawn(&mut p, 300, &tris, refs);
        p.names.push(NameEntry { id: 800, name: "Cornice".into(), category: PROFILES });
        let i = import(&p);
        assert!(i.model.check().is_ok(), "{:?}", i.model.check());
        let got = sweeps_of(&i);
        assert_eq!(got.len(), 2, "{face:?}: {:?}", i.skipped);
        assert!(
            got.iter().all(|s| s.face == face && s.height == 1000.0 && s.offset == 0.0 && s.start_offset == 0.0 && s.end_offset == 0.0),
            "{got:?}"
        );
        assert_eq!(components(&i), 0, "{:?}", i.skipped);
        let notes = i.skipped.join("\n");
        assert!(notes.contains("1 wall sweep: comes in as a wall sweep on each wall it runs along"), "{notes}");
    }
}

#[test]
fn a_profile_drawn_with_many_short_lines_is_drawn_again_in_lines_a_profile_family_takes() {
    // A quarter round of 200 sides, each well under a millimetre, as Revit facets a cove: run along the wall's exterior face from
    // end to end, 1000 up.
    let (mut p, m, wall) = project();
    let mut ring = vec![P2(0.0, 0.0)];
    for k in 0..=200 {
        let a = std::f64::consts::FRAC_PI_2 * f64::from(k) / 200.0;
        ring.push(P2(40.0 * a.cos(), 40.0 * a.sin()));
    }
    let Some((a, b)) = bimcraft_core::walls::sweeps::face_run(&m, wall, SweepFace::Exterior) else { panic!() };
    let d = (b - a) * (1.0 / a.dist(b));
    let n = P2(-d.1, d.0);
    let at = |t: f64, q: P2| {
        let o = a + d * t + n * q.0;
        [o.0, o.1, 1000.0 + q.1]
    };
    let len = a.dist(b);
    let mut tris: Vec<[P3; 3]> = Vec::new();
    for k in 0..ring.len() {
        let (q, r) = (ring[k], ring[(k + 1) % ring.len()]);
        tris.push([at(0.0, q), at(len, q), at(len, r)]);
        tris.push([at(0.0, q), at(len, r), at(0.0, r)]);
    }
    for k in 1..ring.len() - 1 {
        tris.push([at(0.0, ring[0]), at(0.0, ring[k + 1]), at(0.0, ring[k])]);
        tris.push([at(len, ring[0]), at(len, ring[k]), at(len, ring[k + 1])]);
    }
    // Each triangle facing out of the solid (it is convex, so away from its middle), as a closed mesh's do.
    let mid = at(len / 2.0, P2(15.0, 15.0));
    for t in &mut tris {
        let (u, v) = ([0, 1, 2].map(|k| t[1][k] - t[0][k]), [0, 1, 2].map(|k| t[2][k] - t[0][k]));
        let normal = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
        if (0..3).map(|k| normal[k] * (t[0][k] - mid[k])).sum::<f64>() < 0.0 {
            t.swap(1, 2);
        }
    }
    drawn(&mut p, 300, &tris, &[100, 800]);
    p.names.push(NameEntry { id: 800, name: "Cove".into(), category: PROFILES });
    let i = import(&p);
    assert!(i.model.check().is_ok(), "{:?}", i.model.check());
    let [s] = sweeps_of(&i)[..] else { panic!("{:?}", i.skipped) };
    let corners = outline(&i.model.families[&s.profile], &s.type_name);
    assert!(corners.len() < 60 && corners.len() > 4, "{}", corners.len());
    assert_eq!((s.height, s.offset, s.start_offset, s.end_offset), (1000.0, 0.0, 0.0, 0.0), "{s:?}");
}

#[test]
fn a_sweep_that_fails_only_beside_a_neighbour_that_falls_back_comes_in_and_names_stay_apart() {
    // Two walls at a corner: sweep 300 along wall 100 to the corner, square there (as it is alone), and sweep 301 along wall 101
    // from the corner, returned at 45° at its far end. Rebuilt, 301 has no such return, so it falls back; beside it 300 would mitre and fail,
    // but alone it holds and comes in.
    let mut p = base(2024);
    straight(&mut p, 100, false);
    let line = crate::project_fixture::line_bytes(0.0, 15.0, [20.0, 0.0, 0.0], [0.0, 1.0, 0.0]);
    wall_of(&mut p, 101, [19.625, 0.0, 0.0, 20.375, 15.0, 10.0], &[10, 11, 500, 101], line);
    let i = import(&p);
    let ids: Vec<_> = walls(&i).into_iter().map(|(id, _)| id).collect();
    assert_eq!(ids.len(), 2, "{:?}", i.skipped);
    let mut m = i.model.clone();
    // The profile is named as generic names the category's family: the sweep that falls back must not take its name.
    m.families.insert("Wall Sweeps".into(), profile("Wall Sweeps", &ELL));
    let mut s = sweep(SweepFace::Exterior, 1000.0, 0.0, false, (0.0, 0.0));
    s.profile = "Wall Sweeps".into();
    s.type_name = "Wall Sweeps".into();
    let mut returned = s.clone();
    returned.end_offset = 600.0;
    returned.returns = SweepReturns { end: true, end_angle: Some(45.0), ..Default::default() };
    let (a, b) = (ids[0], ids[1]);
    let one = preview(&m, a, &s);
    if let Some(Element::Wall(x)) = m.elements.get_mut(b) {
        x.sweeps.push(returned);
    }
    let two = built_sweep(&m, b, 0);
    assert!(!one.is_empty() && !two.is_empty());
    drawn(&mut p, 300, &one, &[100, 800]);
    drawn(&mut p, 301, &two, &[101, 800]);
    p.names.push(NameEntry { id: 800, name: "Wall Sweeps".into(), category: PROFILES });
    let i = import(&p);
    assert!(i.model.check().is_ok(), "{:?}", i.model.check());
    let got = sweeps_of(&i);
    assert_eq!(got.len(), 1, "{:?}", i.skipped);
    assert_eq!(got[0].profile, "Wall Sweeps");
    assert_eq!(i.model.families["Wall Sweeps"].category, Category::Profile);
    // The one that fell back is a component, in a family of its own name beside those a project starts with.
    assert_eq!(components(&i), 1, "{:?}", i.skipped);
    let starts = bimcraft_core::family::library(bimcraft_core::language::Language::English);
    let new = |n: &String, f: &Family| f.category == Category::Generic && !starts.contains_key(n);
    let generic: Vec<&String> = i.model.families.iter().filter(|(n, f)| new(n, f)).map(|(n, _)| n).collect();
    assert_eq!(generic, ["Wall Sweeps (2)"], "{:?}", i.model.families.keys().collect::<Vec<_>>());
    let notes = i.skipped.join("\n");
    assert!(notes.contains("isn't rebuilt as a wall sweep, the sweep rebuilt from it doesn't"), "{notes}");
}

#[test]
fn a_sweep_returned_into_its_wall_comes_in_returned() {
    for (start, end) in [(true, false), (false, true), (true, true)] {
        let (mut p, m, wall) = project();
        let mut want = sweep(SweepFace::Exterior, 1000.0, 0.0, false, (600.0, 900.0));
        want.returns = SweepReturns { start, end, ..Default::default() };
        drawn(&mut p, 300, &preview(&m, wall, &want), &[100, 800]);
        p.names.push(NameEntry { id: 800, name: "Cornice".into(), category: PROFILES });
        let i = import(&p);
        assert!(i.model.check().is_ok(), "{:?}", i.model.check());
        let [s] = sweeps_of(&i)[..] else { panic!("{start} {end}: {:?}", i.skipped) };
        assert_eq!((s.returns.start, s.returns.end), (start, end), "{s:?}");
        assert_eq!((s.height, s.start_offset, s.end_offset), (1000.0, 600.0, 900.0), "{s:?}");
        let notes = i.skipped.join("\n");
        assert!(notes.contains("its free ends returned into the wall"), "{notes}");
    }
}

#[test]
fn a_baseboard_that_runs_on_under_a_doors_raised_sill_comes_in_stopped_at_the_door() {
    const DOORS: i64 = -2_000_023;
    // The baseboard is 200 tall; the door's opening begins `sill` ft up its wall, 3 ft wide.
    let with_door = |p: &mut Project, sill: f64| {
        p.recs.push(Rec { placed: false, ..Rec::new(600, DOORS) });
        p.names.push(NameEntry { id: 600, name: "Single-Flush".into(), category: DOORS });
        p.names.push(NameEntry { id: 800, name: "Base".into(), category: PROFILES });
        p.recs.push(Rec::new(200, DOORS).at([8.5, -0.4, sill, 11.5, 1.2, sill + 7.0], &[100, 600, 200]));
    };
    let (mut p, m, wall) = project();
    let whole = preview(&m, wall, &sweep(SweepFace::Exterior, 0.0, 0.0, false, (0.0, 0.0)));
    with_door(&mut p, 1.0);
    drawn(&mut p, 300, &whole, &[100, 800]);
    let i = import(&p);
    let notes = i.skipped.join("\n");
    assert!(i.model.check().is_ok(), "{:?}", i.model.check());
    assert!(i.model.elements.values().any(|e| matches!(e, Element::Door(_))), "{notes}");
    let [s] = sweeps_of(&i)[..] else { panic!("{notes}") };
    assert_eq!((s.height, s.start_offset, s.end_offset), (0.0, 0.0, 0.0), "{s:?}");
    assert_eq!(components(&i), 0, "{notes}");
    assert!(notes.contains("stopped at a door it runs on under in Revit"), "{notes}");
    // The model builds it as a piece each side of the door.
    let [(id, _)] = walls(&i)[..] else { panic!("{notes}") };
    let xs: Vec<f64> = built_sweep(&i.model, id, 0).iter().flatten().map(|v| v[0]).collect();
    assert!(!xs.iter().any(|x| *x > 8.6 * 304.8 && *x < 11.4 * 304.8) && xs.iter().any(|x| *x > 11.4 * 304.8), "{xs:?}");

    // What Revit stops at the door as the model does holds as it is, with nothing to say.
    let (mut q, _, _) = project();
    with_door(&mut q, 1.0);
    drawn(&mut q, 300, &built_sweep(&i.model, id, 0), &[100, 800]);
    let i = import(&q);
    let notes = i.skipped.join("\n");
    assert_eq!(sweeps_of(&i).len(), 1, "{notes}");
    assert!(!notes.contains("stopped at a door"), "{notes}");

    // One that runs on across the door's own opening isn't what the model builds either way: its shape, with the reason.
    let (mut p, _, _) = project();
    with_door(&mut p, 0.0);
    drawn(&mut p, 300, &whole, &[100, 800]);
    let i = import(&p);
    let notes = i.skipped.join("\n");
    assert!(sweeps_of(&i).is_empty() && components(&i) == 1, "{notes}");
    assert!(notes.contains("isn't rebuilt as a wall sweep"), "{notes}");
}

#[test]
fn a_refused_sweep_leaves_the_profile_a_sweep_before_it_made() {
    use crate::project_fixture::{Block, TypeRec, line_bytes, name_bytes};
    const WALLS: i64 = -2_000_011;
    let (mut p, m, wall) = project();
    // A storefront (a curtain wall in BIMCraft, which takes no sweep) 30 ft north, the same way and length.
    p.types.push(TypeRec::new(503, WALLS));
    p.data.push(Block { id: 503, payload: name_bytes("Storefront") });
    p.recs.push(Rec::new(101, WALLS).at([0.0, 29.6, 0.0, 20.0, 30.4, 10.0], &[10, 11, 503, 101]));
    p.data.push(Block { id: 101, payload: line_bytes(0.0, 20.0, [0.0, 30.0, 0.0], [1.0, 0.0, 0.0]) });
    p.recs.push(Rec::new(201, -2_000_171).at([1.0, 30.0, 1.0, 1.2, 30.2, 9.0], &[101, 201]));
    let tris = preview(&m, wall, &sweep(SweepFace::Exterior, 1000.0, 0.0, false, (0.0, 0.0)));
    drawn(&mut p, 300, &tris, &[100, 800]);
    // The same solid standing out of the storefront's face, its line at y = 30 ft: the model refuses it there.
    let face_y = tris.iter().flatten().map(|v| v[1]).fold(f64::INFINITY, f64::min);
    let dy = 30.0 * 304.8 - face_y;
    let moved: Vec<[P3; 3]> = tris.iter().map(|t| t.map(|v| [v[0], v[1] + dy, v[2]])).collect();
    drawn(&mut p, 301, &moved, &[101, 800]);
    p.names.push(NameEntry { id: 800, name: "Cornice".into(), category: PROFILES });
    let i = import(&p);
    let notes = i.skipped.join("\n");
    assert!(i.model.check().is_ok(), "{:?}", i.model.check());
    let [s] = sweeps_of(&i)[..] else { panic!("{notes}") };
    assert_eq!(i.model.families[&s.profile].category, Category::Profile);
    assert!(notes.contains("isn't rebuilt as a wall sweep, the model refuses it"), "{notes}");
}
