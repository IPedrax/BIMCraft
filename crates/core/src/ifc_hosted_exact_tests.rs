//! Doors and windows in walls and in curtain walls, their openings, and curtain walls' cut parts written to IFC4 exactly
//! ([`crate::ifc::exact`]): their families' extrusions and revolves as swept solids, their nested families' too, flipped
//! as the opening is, where every piece of a family has one; beside closed B-reps of the pieces that haven't; triangles, as
//! before, where such a piece isn't closed, where the opening leans with its wall, and in IFC2x3. Synthetic families and
//! the library's only.

use crate::engine::Session;
use crate::family::exact::Solid;
use crate::ifc::{Origin, Schema, exact::faceted, export_as};
use crate::model::{Element, Id};
use crate::view3d::P3;
use serde_json::{Value as Json, json};

fn run(s: &mut Session, id: &str, p: Json) -> Json {
    s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"))
}

fn count(f: &str, entity: &str) -> usize {
    f.matches(&format!("={entity}(")).count()
}

fn ifc4(s: &Session) -> String {
    export_as(&s.model, Origin::Internal, Schema::Ifc4)
}

/// A wall along x from 0 to 12000, 200 thick and 3000 tall, `slant` degrees from upright.
fn wall(s: &mut Session, slant: f64) -> u64 {
    run(s, "type", json!({"category": "wall", "name": "W200", "thickness": 200}));
    run(s, "wall", json!({"points": [[0, 0], [12000, 0]], "type": "W200", "height": 3000, "slant": slant}))["ids"][0].as_u64().unwrap()
}

/// A door or window of `family` in wall `w`, `offset` along it, flipped as `flips` says (hand, facing).
fn opening(s: &mut Session, kind: &str, w: u64, offset: f64, family: &str, flips: (bool, bool)) -> Id {
    let made = run(s, kind, json!({"wall": w, "offset": offset, "family": family, "flip_hand": flips.0, "flip_facing": flips.1}));
    made["id"].as_u64().unwrap()
}

/// The box round `pts`.
fn bounds(pts: impl IntoIterator<Item = P3>) -> (P3, P3) {
    pts.into_iter().fold(([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]), |(lo, hi), p| {
        (std::array::from_fn(|k| lo[k].min(p[k])), std::array::from_fn(|k| hi[k].max(p[k])))
    })
}

fn near(a: (P3, P3), b: (P3, P3), tol: f64) -> bool {
    (0..3).all(|k| (a.0[k] - b.0[k]).abs() <= tol && (a.1[k] - b.1[k]).abs() <= tol)
}

/// Door or window `id`'s exact solids, flipped and placed where it stands in the model: the box round them.
fn exact_box(s: &Session, id: Id) -> (P3, P3) {
    let e = &s.model.elements[id];
    let (Element::Door(o) | Element::Window(o)) = e else { panic!() };
    let placed = s.model.opening_placement(o).unwrap();
    let solids: Vec<Solid> = s.model.opening_solids_local(e).unwrap();
    bounds(solids.iter().flat_map(|(_, x)| x.as_ref().unwrap().iter()).flat_map(|x| x.body.sampled()).map(|p| placed.place(p)))
}

/// Door or window `id`'s mesh where it stands: the box round it.
fn mesh_box(s: &Session, id: Id) -> (P3, P3) {
    bounds(s.model.opening_pieces(&s.model.elements[id]).iter().flat_map(|p| p.tris.iter().flatten().copied()))
}

/// The representation lines of `Body`.
fn bodies(f: &str) -> Vec<&str> {
    f.lines().filter(|l| l.contains("=IFCSHAPEREPRESENTATION(") && l.contains("'Body'")).collect()
}

#[test]
fn library_doors_and_windows_in_a_wall_are_swept_solids_and_a_cut_sash_a_csg_solid() {
    let mut s = Session::new();
    let w = wall(&mut s, 0.0);
    opening(&mut s, "door", w, 1500.0, "Single Door", (false, false));
    opening(&mut s, "window", w, 4500.0, "Casement Window", (false, false));
    opening(&mut s, "door", w, 8000.0, "Sliding Door", (false, false));
    let f = ifc4(&s);
    assert_eq!(count(&f, "IFCTRIANGULATEDFACESET"), 0, "{:?}", bodies(&f));
    assert_eq!([count(&f, "IFCDOOR"), count(&f, "IFCWINDOW"), count(&f, "IFCOPENINGELEMENT")], [2, 1, 3]);
    // The casement's sashes are cut round their panes by a void of the forms alone: differences, held by CSG solids.
    assert!(bodies(&f).iter().any(|l| l.contains("'SolidModel'")), "{:?}", bodies(&f));
    assert!(count(&f, "IFCCSGSOLID") >= 2 && count(&f, "IFCBOOLEANRESULT") >= 2);
    // Each made of its materials, styled in their colours.
    assert_eq!(count(&f, "IFCRELASSOCIATESMATERIAL"), 3);
    // As before under the switch.
    let flat = faceted(|| ifc4(&s));
    assert!(count(&flat, "IFCTRIANGULATEDFACESET") > 0);
    assert_eq!([count(&flat, "IFCCSGSOLID"), count(&flat, "IFCBOOLEANRESULT")], [0, 0]);
}

#[test]
fn a_flipped_door_or_windows_solids_stand_where_its_mesh_does() {
    let mut s = Session::new();
    let w = wall(&mut s, 0.0);
    let mut ids = Vec::new();
    for (i, flips) in [(false, false), (true, false), (false, true), (true, true)].into_iter().enumerate() {
        let at = 1500.0 + 2500.0 * i as f64;
        ids.push(opening(&mut s, "door", w, at, "Single Door", flips));
        ids.push(opening(&mut s, "window", w, at + 1200.0, "Casement Window", flips));
    }
    for id in ids {
        let (exact, mesh) = (exact_box(&s, id), mesh_box(&s, id));
        assert!(near(exact, mesh, 1e-6), "{id}: {exact:?} vs {mesh:?}");
        // Each uncut solid's volume, its mesh's: all boxes.
        for (piece, e) in s.model.opening_solids_local(&s.model.elements[id]).unwrap() {
            let e = e.unwrap();
            if let [one] = e.as_slice()
                && let Some(v) = one.volume()
            {
                let mesh = crate::ifc_geometry_tests::volume(&piece.tris);
                assert!((v - mesh).abs() < 1e-6 * v, "{id}: {v} vs {mesh}");
            }
        }
    }
    let f = ifc4(&s);
    assert_eq!(count(&f, "IFCTRIANGULATEDFACESET"), 0);
}

#[test]
fn a_slanted_door_is_triangles_and_a_vertical_one_in_a_leaning_wall_exact() {
    let mut s = Session::new();
    let w = wall(&mut s, 8.0);
    run(&mut s, "door", json!({"wall": w, "offset": 2000, "family": "Single Door", "slanted": true}));
    let upright = opening(&mut s, "door", w, 6000.0, "Single Door", (true, false));
    let f = ifc4(&s);
    let reps: Vec<&str> = f
        .lines()
        .filter(|l| l.contains("=IFCDOOR("))
        .map(|d| {
            let shape = d.split(',').nth(6).unwrap();
            let def = f.lines().find(|l| l.starts_with(&format!("{shape}="))).unwrap();
            let rep = def.split("(#").nth(1).unwrap().trim_end_matches("));");
            f.lines().find(|l| l.starts_with(&format!("#{rep}="))).unwrap()
        })
        .collect();
    // The slanted one's forms as face sets; the vertical one's as swept solids.
    assert_eq!(reps.len(), 2);
    assert_eq!(reps.iter().filter(|r| r.contains("'Tessellation'")).count(), 1, "{reps:?}");
    assert_eq!(reps.iter().filter(|r| r.contains("'SweptSolid'")).count(), 1, "{reps:?}");
    assert!(near(exact_box(&s, upright), mesh_box(&s, upright), 1e-6));
}

/// The representation of each door's body, in the file's order.
fn door_reps(f: &str) -> Vec<&str> {
    f.lines()
        .filter(|l| l.contains("=IFCDOOR("))
        .map(|d| {
            let shape = d.split(',').nth(6).unwrap();
            let def = f.lines().find(|l| l.starts_with(&format!("{shape}="))).unwrap();
            let rep = def.split("(#").nth(1).unwrap().trim_end_matches("));");
            f.lines().find(|l| l.starts_with(&format!("#{rep}="))).unwrap()
        })
        .collect()
}

#[test]
fn a_door_whose_family_nests_another_is_exact_and_an_industrial_project_door_triangles() {
    let mut s = Session::new();
    let w = wall(&mut s, 0.0);
    run(
        &mut s,
        "family",
        json!({"name": "Nesting Door", "category": "door", "types": {"A": {}},
               "parameters": [{"name": "Width", "value": 900}, {"name": "Height", "value": 2100}],
               "forms": [{"profile": [[-450, -25], [450, -25], [450, 25], [-450, 25]], "to": 2100, "material": "Timber"}]}),
    );
    let part = json!({"category": "generic", "parameters": [{"name": "W", "value": 50}], "types": {"B": {}},
                      "forms": [{"profile": [[0, 0], ["W", 0], ["W", 50], [0, 50]], "to": 100}]});
    run(&mut s, "family", json!({"name": "Nesting Door", "nest": {"definition": part, "name": "Knob"}}));
    run(
        &mut s,
        "family",
        json!({"name": "Nesting Door", "nested_instance": {"family": "Knob", "type": "B", "at": [300, 25], "offset": 1000}}),
    );
    opening(&mut s, "door", w, 2000.0, "Nesting Door", (false, false));
    run(&mut s, "type", json!({"category": "door", "name": "Roll", "width": 2400, "height": 2500, "operation": "roller"}));
    run(&mut s, "door", json!({"wall": w, "offset": 7000, "type": "Roll"}));
    let f = ifc4(&s);
    assert_eq!(count(&f, "IFCDOOR"), 2);
    // The nesting door's leaf and knob as swept solids; the roller door's boxes as face sets.
    let reps = door_reps(&f);
    assert_eq!(reps.iter().filter(|r| r.contains("'SweptSolid'")).count(), 1, "{reps:?}");
    assert_eq!(reps.iter().filter(|r| r.contains("'Tessellation'")).count(), 1, "{reps:?}");
    // As before under the switch: two pieces of the nesting door, and the roller door's boxes.
    let flat = faceted(|| ifc4(&s));
    assert!(count(&flat, "IFCTRIANGULATEDFACESET") >= 2 + 3, "{}", count(&flat, "IFCTRIANGULATEDFACESET"));
    assert!(door_reps(&flat).iter().all(|r| r.contains("'Tessellation'")));
}

/// The entity of each item of representation line `rep` of file `f`.
fn items<'a>(f: &'a str, rep: &str) -> Vec<&'a str> {
    let list = rep.rsplit_once(",(").unwrap().1.trim_end_matches([')', ';']);
    list.split(',')
        .map(|n| {
            let line = f.lines().find(|l| l.starts_with(&format!("{n}="))).unwrap_or_else(|| panic!("no {n}"));
            line.split_once('=').unwrap().1.split('(').next().unwrap()
        })
        .collect()
}

/// Every piece of door or window `id`'s family, its nested ones too, has its exact solids: their box and each uncut one's
/// volume its mesh's, within the chords. How many of its pieces are nested.
fn nested_solids_hold_their_mesh(s: &Session, id: Id) -> usize {
    let solids = s.model.opening_solids_local(&s.model.elements[id]).unwrap();
    for (piece, e) in &solids {
        let e = e.as_ref().unwrap_or_else(|| panic!("{id}: a piece with no exact solid"));
        let exact = bounds(e.iter().flat_map(|x| x.body.sampled()));
        let mesh = bounds(piece.tris.iter().flatten().copied());
        // The levers' round ends are 10 across: their chords fall inside by at most 10 (1 - cos(π / 32)).
        assert!(near(exact, mesh, 0.1), "{id}: {exact:?} vs {mesh:?}");
        if let [one] = e.as_slice()
            && let Some(v) = one.volume()
        {
            let m = crate::ifc_geometry_tests::volume(&piece.tris);
            assert!(m <= v * (1.0 + 1e-9) && (v - m) / v < 0.01, "{id}: {m} vs {v}");
        }
    }
    solids.iter().filter(|(p, _)| !p.path.is_empty()).count()
}

#[test]
fn a_lever_doors_nested_levers_are_swept_solids_where_its_mesh_stands_each_way_it_is_flipped() {
    let mut s = Session::new();
    let w = wall(&mut s, 0.0);
    crate::ifc_recipe_tests::lever_door(&mut s, "Lever Door", false, &[]);
    let mut ids = Vec::new();
    for (i, flips) in [(false, false), (true, false), (false, true), (true, true)].into_iter().enumerate() {
        ids.push(opening(&mut s, "door", w, 1500.0 + 2500.0 * i as f64, "Lever Door", flips));
    }
    for id in ids {
        // One on a plane turned, one on a reference line's face.
        assert_eq!(nested_solids_hold_their_mesh(&s, id), 2, "{id}");
        assert!(near(exact_box(&s, id), mesh_box(&s, id), 0.1));
    }
    let f = ifc4(&s);
    assert_eq!(count(&f, "IFCTRIANGULATEDFACESET"), 0, "{:?}", bodies(&f));
    assert!(door_reps(&f).iter().all(|r| r.contains("'SweptSolid'")));
    // Each door's leaf and its two levers, their round ends trimmed circles.
    for r in door_reps(&f) {
        assert_eq!(items(&f, r), ["IFCEXTRUDEDAREASOLID"; 3]);
    }
    assert!(count(&f, "IFCTRIMMEDCURVE") >= 4 * 2 * 2);
    let flat = faceted(|| ifc4(&s));
    assert!(door_reps(&flat).iter().all(|r| r.contains("'Tessellation'")));
}

#[test]
fn a_slanted_lever_door_is_triangles_and_a_vertical_one_in_a_leaning_wall_exact() {
    let mut s = Session::new();
    let w = wall(&mut s, 8.0);
    crate::ifc_recipe_tests::lever_door(&mut s, "Lever Door", false, &[]);
    run(&mut s, "door", json!({"wall": w, "offset": 2000, "family": "Lever Door", "slanted": true}));
    let upright = opening(&mut s, "door", w, 6000.0, "Lever Door", (false, true));
    let f = ifc4(&s);
    let reps = door_reps(&f);
    assert_eq!(reps.iter().filter(|r| r.contains("'Tessellation'")).count(), 1, "{reps:?}");
    assert_eq!(reps.iter().filter(|r| r.contains("'SweptSolid'")).count(), 1, "{reps:?}");
    assert!(near(exact_box(&s, upright), mesh_box(&s, upright), 0.1));
}

#[test]
fn a_door_with_a_nested_part_that_has_no_exact_solid_is_a_solid_model_of_its_solids_and_a_closed_brep() {
    let mut s = Session::new();
    let w = wall(&mut s, 0.0);
    crate::ifc_recipe_tests::lever_door(&mut s, "Pull Door", false, &[("Pull", crate::ifc_recipe_tests::tapered_pull(false))]);
    for (i, flips) in [(false, false), (true, true)].into_iter().enumerate() {
        opening(&mut s, "door", w, 1500.0 + 2500.0 * i as f64, "Pull Door", flips);
    }
    let f = ifc4(&s);
    // The blend's triangles a faceted B-rep beside the leaf's and the levers' swept solids: no face set in a body of solids.
    assert_eq!(count(&f, "IFCTRIANGULATEDFACESET"), 0, "{:?}", bodies(&f));
    let reps = door_reps(&f);
    assert!(reps.iter().all(|r| r.contains("'SolidModel'")), "{reps:?}");
    assert_eq!([count(&f, "IFCFACETEDBREP"), count(&f, "IFCCLOSEDSHELL")], [2, 2]);
    // Each holds its leaf's and its levers' swept solids and its pull's B-rep.
    for r in reps {
        let kinds = items(&f, r);
        assert_eq!(kinds.len(), 4, "{kinds:?}");
        assert_eq!(kinds.iter().filter(|k| **k == "IFCFACETEDBREP").count(), 1, "{kinds:?}");
        assert_eq!(kinds.iter().filter(|k| **k == "IFCEXTRUDEDAREASOLID").count(), 3, "{kinds:?}");
    }
    // As before under the switch.
    let flat = faceted(|| ifc4(&s));
    assert_eq!(count(&flat, "IFCFACETEDBREP"), 0);
    assert!(door_reps(&flat).iter().all(|r| r.contains("'Tessellation'")));
}

#[test]
fn a_door_with_a_nested_open_surface_is_all_triangles() {
    let mut s = Session::new();
    let w = wall(&mut s, 0.0);
    crate::ifc_recipe_tests::lever_door(&mut s, "Sheet Door", false, &[]);
    // A sheet of two triangles on the leaf's face, as an imported mesh may be: not closed, so not a B-rep's shell.
    let sheet: crate::family::Form = serde_json::from_value(json!({"mesh": [[[0, -30, 100], [200, -30, 100], [200, -30, 300]],
                                                                            [[0, -30, 100], [200, -30, 300], [0, -30, 300]]]}))
    .unwrap();
    s.model_mut().families.get_mut("Sheet Door").unwrap().forms.push(sheet);
    opening(&mut s, "door", w, 1500.0, "Sheet Door", (false, false));
    let f = ifc4(&s);
    assert!(door_reps(&f).iter().all(|r| r.contains("'Tessellation'")), "{:?}", door_reps(&f));
    assert_eq!(count(&f, "IFCFACETEDBREP"), 0);
}

#[test]
fn a_lever_door_comes_back_from_an_exact_file_as_from_a_faceted_one() {
    let mut s = Session::new();
    let w = wall(&mut s, 0.0);
    crate::ifc_recipe_tests::lever_door(&mut s, "Lever Door", false, &[]);
    crate::ifc_recipe_tests::lever_door(&mut s, "Pull Door", false, &[("Pull", crate::ifc_recipe_tests::tapered_pull(false))]);
    for (i, flips) in [(false, false), (true, false), (false, true), (true, true)].into_iter().enumerate() {
        opening(&mut s, "door", w, 1200.0 + 2800.0 * i as f64, if i % 2 == 0 { "Lever Door" } else { "Pull Door" }, flips);
    }
    let f = ifc4(&s);
    assert!(door_reps(&f).iter().all(|r| !r.contains("'Tessellation'")));
    let (exact, was) = (openings_back(&f), openings_back(&faceted(|| ifc4(&s))));
    assert_eq!(exact.len(), 4);
    assert_eq!(exact, was);
}

/// The doors and windows a file brings back: door or not, type, width, height and hand, sorted.
fn openings_back(text: &str) -> Vec<(bool, String, i64, i64, bool)> {
    let m = crate::import::ifc(text.as_bytes(), "back").unwrap().model;
    let mut out: Vec<_> = m
        .elements
        .values()
        .filter_map(|e| {
            let (Element::Door(o) | Element::Window(o)) = e else { return None };
            let t = m.opening_dims(e).ok()?;
            Some((matches!(e, Element::Door(_)), o.type_name.clone(), t.width.round() as i64, t.height.round() as i64, o.flip_hand))
        })
        .collect();
    out.sort();
    out
}

/// An arched door: a void 1000 wide, straight up 1000 and round over the top, a half circle of radius 500, across the wall;
/// then a leaf.
fn arched_door(s: &mut Session) {
    run(
        s,
        "family",
        json!({"name": "Arched Door", "category": "door", "types": {"A": {}},
        "parameters": [{"name": "Width", "value": 1000}, {"name": "Height", "value": 1500}],
        "forms": [
            {"void": true, "plane": "xz",
             "sketch": [{"start": [-500, 0], "end": [500, 0]}, {"start": [500, 0], "end": [500, 1000]},
                        {"start": [500, 1000], "end": [-500, 1000], "turn": 180}, {"start": [-500, 1000], "end": [-500, 0]}],
             "from": -300, "to": 300},
            {"profile": [[-450, -20], [450, -20], [450, 20], [-450, 20]], "from": 0, "to": 1400, "material": "Timber"}
        ]}),
    );
}

/// The items of the opening element of door `id`'s fill: the entity lines its body's representation holds.
fn opening_items(f: &str) -> Vec<&str> {
    let opening = f.lines().find(|l| l.contains("=IFCOPENINGELEMENT(") && l.contains("'Opening'")).unwrap();
    let shape = opening.split(',').nth(6).unwrap();
    let line = |n: &str| f.lines().find(|l| l.starts_with(&format!("{n}="))).unwrap_or_else(|| panic!("no {n}"));
    let rep = line(shape).split("(#").nth(1).unwrap().trim_end_matches("));").to_string();
    let rep = line(&format!("#{rep}"));
    let items = rep.rsplit('(').next().unwrap().split(')').next().unwrap();
    items.split(',').map(|r| line(r.trim())).collect()
}

#[test]
fn an_arched_doors_opening_is_its_void_swept_over_its_arc() {
    let mut s = Session::new();
    let w = wall(&mut s, 0.0);
    arched_door(&mut s);
    let plain = opening(&mut s, "door", w, 3000.0, "Arched Door", (false, false));
    let f = ifc4(&s);
    let items = opening_items(&f);
    assert_eq!(items.len(), 1);
    assert!(items[0].contains("=IFCEXTRUDEDAREASOLID("), "{items:?}");
    assert!(count(&f, "IFCTRIMMEDCURVE") >= 1 && count(&f, "IFCCOMPOSITECURVE") >= 1);
    assert_eq!(count(&f, "IFCTRIANGULATEDFACESET"), 0);
    // Its volume, the half circle's included, is its mesh's to the chords.
    let voids = s.model.opening_void_solids_local(&s.model.elements[plain]);
    let [(tris, Some(solids))] = voids.as_slice() else { panic!("{}", voids.len()) };
    let exact: f64 = solids.iter().map(|x| x.volume()).sum();
    let truth = (1000.0 * 1000.0 + std::f64::consts::PI * 500.0 * 500.0 / 2.0) * 600.0;
    assert!((exact - truth).abs() < 1e-6 * truth, "{exact} vs {truth}");
    let mesh = crate::ifc_geometry_tests::volume(tris);
    assert!(mesh < exact && (exact - mesh) / exact < 0.01, "{mesh} vs {exact}");
    // Under the switch, as before.
    let flat = faceted(|| ifc4(&s));
    assert!(opening_items(&flat)[0].contains("=IFCTRIANGULATEDFACESET("));
}

#[test]
fn a_flipped_arched_doors_opening_stands_where_its_void_does() {
    let mut s = Session::new();
    let w = wall(&mut s, 0.0);
    arched_door(&mut s);
    for (i, flips) in [(false, false), (true, false), (false, true), (true, true)].into_iter().enumerate() {
        let id = opening(&mut s, "door", w, 1500.0 + 2500.0 * i as f64, "Arched Door", flips);
        let e = &s.model.elements[id];
        let (Element::Door(o) | Element::Window(o)) = e else { panic!() };
        // Voids stand slanted where the wall leans, which here it doesn't: the opening's own placement.
        let placed = s.model.opening_placement(o).unwrap();
        let exact = bounds(
            s.model
                .opening_void_solids_local(e)
                .iter()
                .flat_map(|(_, x)| x.clone().unwrap())
                .flat_map(|x| x.sampled())
                .map(|p| placed.place(p)),
        );
        let mesh = bounds(s.model.opening_voids(e).into_iter().flatten().flatten());
        // The mesh's chords of the half circle fall short of its top by at most r (1 - cos(π / 32)), 2.4 mm.
        assert!(near(exact, mesh, 2.5), "{flips:?}: {exact:?} vs {mesh:?}");
        assert!((0..2).all(|k| (exact.0[k] - mesh.0[k]).abs() < 1e-6 && (exact.1[k] - mesh.1[k]).abs() < 1e-6));
    }
}

#[test]
fn every_placement_of_an_exact_door_has_square_axes() {
    let mut s = Session::new();
    let w = wall(&mut s, 0.0);
    opening(&mut s, "door", w, 1500.0, "Single Door", (true, false));
    opening(&mut s, "window", w, 4500.0, "Casement Window", (false, true));
    let f = ifc4(&s);
    let dirs: std::collections::BTreeMap<&str, [f64; 3]> = f
        .lines()
        .filter_map(|l| {
            let (id, rest) = l.split_once("=IFCDIRECTION((")?;
            let v: Vec<f64> = rest.trim_end_matches("));").split(',').map(|x| x.parse().unwrap()).collect();
            (v.len() == 3).then(|| (id, [v[0], v[1], v[2]]))
        })
        .collect();
    for l in f.lines().filter(|l| l.contains("=IFCAXIS2PLACEMENT3D(") && !l.contains(",$,$)")) {
        let args: Vec<&str> = l.split('(').nth(1).unwrap().trim_end_matches(");").split(',').collect();
        let (Some(a), Some(b)) = (dirs.get(args[1]), dirs.get(args[2])) else { continue };
        assert!(crate::view3d::dot(*a, *b).abs() < 1e-9, "{l}");
    }
}

#[test]
fn the_sample_houses_doors_and_windows_come_back_from_an_exact_file_as_from_a_faceted_one() {
    let mut s = Session::new();
    s.script(crate::sample::SAMPLE).unwrap();
    let f = ifc4(&s);
    assert!(bodies(&f).iter().any(|l| l.contains("'SweptSolid'")));
    let flat = faceted(|| ifc4(&s));
    let (exact, was) = (openings_back(&f), openings_back(&flat));
    let count = s.model.elements.values().filter(|e| matches!(e, Element::Door(_) | Element::Window(_))).count();
    assert_eq!(exact.len(), count);
    // The import takes a door's or a window's type by its sizes and how it opens, whatever its body is.
    assert_eq!(exact, was);
}

/// A gabled curtain wall of a 1000 by 1000 pattern, 3000 long and 4500 high at its ridge (its top row's panels and
/// mullions cut by its profile), a Single Door filling its cell at column 1, row 0.
fn gabled_curtain() -> (Session, u64, Id) {
    let mut s = Session::new();
    let c = json!({"columns": {"segments": [1000]}, "rows": {"segments": [1000]}});
    run(&mut s, "type", json!({"category": "wall", "name": "CW", "curtain": c}));
    let id = run(&mut s, "wall", json!({"points": [[0, 0], [3000, 0]], "type": "CW", "height": 3000}))["ids"][0].as_u64().unwrap();
    let gable = json!([[[0, 0], [3000, 0], [3000, 3000], [1500, 4500], [0, 3000]]]);
    run(&mut s, "modify", json!({"id": id, "profile": gable}));
    let door = run(&mut s, "door", json!({"wall": id, "column": 1, "row": 0, "family": "Single Door"}))["id"].as_u64().unwrap();
    (s, id, door)
}

#[test]
fn a_curtain_walls_cut_parts_and_the_door_in_its_cell_are_swept_solids() {
    let (s, id, door) = gabled_curtain();
    let l = crate::curtain::layout(&s.model, s.model.wall(id).unwrap());
    let cut: Vec<&crate::curtain::Shape> = l.shapes.iter().filter(|x| x.face.is_some()).collect();
    assert!(!cut.is_empty(), "the gable cuts the top row");
    // Each cut part's swept face holds what its face set does.
    for x in &cut {
        let ring = |r: &[[f64; 2]]| r.iter().map(|c| crate::geom::P2(c[0], c[1])).collect::<Vec<_>>();
        let area = crate::geom::area(&ring(x.face.as_ref().unwrap())).abs()
            - x.holes.iter().map(|h| crate::geom::area(&ring(h)).abs()).sum::<f64>();
        let mesh = crate::ifc_geometry_tests::volume(&x.tris());
        assert!((area * x.size[2] - mesh).abs() < 1e-6 * mesh, "{} vs {mesh}", area * x.size[2]);
    }
    let f = ifc4(&s);
    assert_eq!(count(&f, "IFCTRIANGULATEDFACESET"), 0, "{:?}", bodies(&f));
    assert_eq!(count(&f, "IFCDOOR"), 1);
    assert!(near(exact_box(&s, door), mesh_box(&s, door), 1e-6));
    // The door's materials are its family's, as a door's in an opening are.
    let entity = f.lines().find(|l| l.contains("=IFCDOOR(")).and_then(|l| l.split('=').next()).unwrap();
    let made_of = f.lines().find(|l| l.contains("=IFCRELASSOCIATESMATERIAL(") && l.contains(&format!(",({entity}),"))).unwrap();
    let set = made_of.rsplit(',').next().unwrap().trim_end_matches(");");
    let materials = f.lines().find(|l| l.starts_with(&format!("{set}="))).unwrap();
    assert!(materials.contains("IFCMATERIAL"), "{materials}");
    // As before under the switch: the cut parts and the door as face sets.
    let flat = faceted(|| ifc4(&s));
    assert!(count(&flat, "IFCTRIANGULATEDFACESET") > cut.len());
}

#[test]
fn a_lever_door_in_a_curtain_walls_cell_is_swept_solids_its_levers_too() {
    let mut s = Session::new();
    crate::ifc_recipe_tests::lever_door(&mut s, "Lever Door", false, &[]);
    let c = json!({"columns": {"segments": [1000]}, "rows": {"segments": [1000]}});
    run(&mut s, "type", json!({"category": "wall", "name": "CW", "curtain": c}));
    let id = run(&mut s, "wall", json!({"points": [[0, 0], [3000, 0]], "type": "CW", "height": 3000}))["ids"][0].as_u64().unwrap();
    let door = run(&mut s, "door", json!({"wall": id, "column": 1, "row": 0, "family": "Lever Door"}))["id"].as_u64().unwrap();
    assert_eq!(nested_solids_hold_their_mesh(&s, door), 2);
    let f = ifc4(&s);
    assert_eq!(count(&f, "IFCTRIANGULATEDFACESET"), 0, "{:?}", bodies(&f));
    assert!(door_reps(&f).iter().all(|r| r.contains("'SweptSolid'")));
    assert!(near(exact_box(&s, door), mesh_box(&s, door), 0.1));
    let flat = faceted(|| ifc4(&s));
    assert!(door_reps(&flat).iter().all(|r| r.contains("'Tessellation'")));
}
