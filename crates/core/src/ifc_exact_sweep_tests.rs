//! Sweeps written to IFC4 as solids, one for each line and arc of their path, their corners cut by half spaces
//! ([`crate::family::exact`]), in components, doors and beside other forms; and read back in. Synthetic families only.

use crate::engine::Session;
use crate::ifc::{Origin, Schema, exact::faceted, export_as};
use crate::ifc_geometry_tests::volume;
use crate::model::Element;
use crate::view3d::{P3, add, dot, mul};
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

/// The representation types of the file's bodies.
fn kinds(f: &str) -> Vec<&str> {
    let bodies = f.lines().filter(|l| l.contains("=IFCSHAPEREPRESENTATION(") && l.contains("'Body'"));
    bodies.filter_map(|l| l.split("'Body','").nth(1)?.split('\'').next()).collect()
}

/// A molding's profile, a quarter round on its outside: no mirror image of itself.
pub(crate) fn molding() -> Json {
    json!([{"start":[-10,0],"end":[50,0]}, {"start":[50,0],"end":[50,15]}, {"start":[50,15],"end":[20,45],"turn":90},
           {"start":[20,45],"end":[-10,45]}, {"start":[-10,45],"end":[-10,0]}])
}

/// A molding round a rectangle 800 by `H`, mitred at its corners.
pub(crate) fn frame() -> Json {
    json!({"sketch":[{"start":[0,0],"end":[800,0]}, {"start":[800,0],"end":[800,"H"]}, {"start":[800,"H"],"end":[0,"H"]}, {"start":[0,"H"],"end":[0,0]}],
           "sweep":{"profile":molding()},"material":"Timber"})
}

/// A round tube along a line, round a quarter turn, on along a line and round a corner.
pub(crate) fn rail() -> Json {
    json!({"sketch":[{"start":[0,0],"end":["H",0]}, {"start":["H",0],"end":["H + 200",200],"turn":90},
                     {"start":["H + 200",200],"end":["H + 200",600]}, {"start":["H + 200",600],"end":["H + 500",800]}],
           "sweep":{"profile":[{"centre":[0,60],"radius":25}, {"centre":[0,60],"radius":18}]},"material":"Metal"})
}

/// A panel 700 by 500 with a mitred groove round it.
pub(crate) fn grooved() -> Json {
    json!([{"sketch":[{"start":[0,0],"end":[700,0]}, {"start":[700,0],"end":[700,500]}, {"start":[700,500],"end":[0,500]}, {"start":[0,500],"end":[0,0]}],
            "from":0,"to":40,"material":"Timber"},
           {"sketch":[{"start":[80,80],"end":[620,80]}, {"start":[620,80],"end":[620,420]}, {"start":[620,420],"end":[80,420]}, {"start":[80,420],"end":[80,80]}],
            "sweep":{"profile":[{"start":[-10,30],"end":[10,30]}, {"start":[10,30],"end":[15,60]}, {"start":[15,60],"end":[-15,60]}, {"start":[-15,60],"end":[-10,30]}]},
            "void":true}])
}

/// A session with family `name` of `forms`, types A (H 500) and B (H 650), and copies A at x 0, A mirrored at 5000 and B at
/// 9000.
fn copies(name: &str, forms: Json) -> Session {
    let mut s = Session::new();
    run(
        &mut s,
        "family",
        json!({"name": name, "category": "furniture", "parameters": [{"name": "H", "value": 500}],
                                 "types": {"A": {}, "B": {"H": 650}}, "forms": forms}),
    );
    for (t, x, mirrored) in [("A", 0, false), ("A", 5000, true), ("B", 9000, false)] {
        run(&mut s, "component", json!({"family": name, "type": t, "at": [x, 0], "angle": 20, "mirrored": mirrored}));
    }
    s
}

#[test]
fn a_mitred_sweep_is_extrusions_clipped_by_the_planes_of_its_corners() {
    let s = copies("Frame", json!([frame()]));
    for schema in [Schema::Ifc4, Schema::Ifc4x3] {
        let f = export_as(&s.model, Origin::Internal, schema);
        assert_eq!(kinds(&f), ["Clipping"; 3]);
        assert_eq!(count(&f, "IFCTRIANGULATEDFACESET"), 0);
        // Four sides a copy, each cut at both its ends.
        assert_eq!(
            [count(&f, "IFCEXTRUDEDAREASOLID"), count(&f, "IFCBOOLEANCLIPPINGRESULT"), count(&f, "IFCHALFSPACESOLID")],
            [12, 24, 24]
        );
        // A clipping's first is a swept area or another clipping, its second a half space, as IFC4's rules have it.
        for l in f.lines().filter(|l| l.contains("=IFCBOOLEANCLIPPINGRESULT(")) {
            let args: Vec<&str> = l.split_once('(').unwrap().1.trim_end_matches(");").split(',').collect();
            let is = |id: &str, names: &[&str]| names.iter().any(|n| f.contains(&format!("\n{id}={n}(")));
            assert_eq!(args[0], ".DIFFERENCE.");
            assert!(is(args[1], &["IFCEXTRUDEDAREASOLID", "IFCBOOLEANCLIPPINGRESULT"]) && is(args[2], &["IFCHALFSPACESOLID"]), "{l}");
        }
    }
    let old = export_as(&s.model, Origin::Internal, Schema::Ifc2x3);
    assert_eq!([count(&old, "IFCFACETEDBREP"), count(&old, "IFCBOOLEANCLIPPINGRESULT")], [3, 0]);
    let flat = faceted(|| ifc4(&s));
    assert_eq!([count(&flat, "IFCTRIANGULATEDFACESET"), count(&flat, "IFCHALFSPACESOLID")], [3, 0]);
}

#[test]
fn a_bodys_kind_follows_what_its_sweeps_are_cut_by() {
    let straight = json!({"sketch":[{"start":[0,900],"end":[800,900]}, {"start":[800,900],"end":[1000,1100],"turn":90}], "sweep":{"profile":molding()}});
    let mut both = grooved().as_array().unwrap().clone();
    let notch = json!({"sketch":[{"centre":[800,0],"radius":60}], "from":10, "to":100, "void":true});
    both.push(frame());
    for (forms, kind, solids) in [
        // Lines and arcs along their tangents take no cut.
        (json!([straight]), "SweptSolid", 0),
        (json!([frame()]), "Clipping", 0),
        // Cut by a solid too, wherever that reaches.
        (json!([frame(), notch]), "CSG", 0),
        (grooved(), "CSG", 0),
        (Json::Array(both), "CSG", 0),
        // Beside solids with no cut, each held by a solid of its own.
        (json!([frame(), straight]), "SolidModel", 4),
    ] {
        let f = ifc4(&copies("Mixed", forms.clone()));
        assert_eq!(kinds(&f), [kind; 3], "{forms}");
        assert_eq!(count(&f, "IFCCSGSOLID"), 3 * solids, "{forms}");
        assert_eq!(count(&f, "IFCTRIANGULATEDFACESET") + count(&f, "IFCFACETEDBREP"), 0, "{forms}");
    }
}

/// What a file brings back, by where it stands: each component's type, hand, volume and box.
fn came_back(text: &str) -> Vec<(String, bool, f64, [P3; 2])> {
    let m = crate::import::ifc(text.as_bytes(), "back").unwrap().model;
    let mut out: Vec<_> = m
        .elements
        .values()
        .filter_map(|e| if let Element::Component(c) = e { Some(c) } else { None })
        .map(|c| {
            let tris: Vec<[P3; 3]> = m.component_local_pieces(c).into_iter().flat_map(|p| p.tris).collect();
            (c.at.0, (c.type_name.clone(), c.mirrored, volume(&tris), bounds(&tris)))
        })
        .collect();
    out.sort_by(|a, b| a.0.total_cmp(&b.0));
    out.into_iter().map(|(_, c)| c).collect()
}

fn bounds(tris: &[[P3; 3]]) -> [P3; 2] {
    let by = |f: fn(f64, f64) -> f64, from: f64| std::array::from_fn(|k| tris.iter().flatten().fold(from, |a, p| f(a, p[k])));
    [by(f64::min, f64::INFINITY), by(f64::max, f64::NEG_INFINITY)]
}

#[test]
fn copies_of_a_sweep_come_back_as_their_types_their_corners_mitred_and_their_arcs_the_way_they_turn() {
    for (name, forms) in [("Frame", json!([frame()])), ("Rail", json!([rail()])), ("Grooved", grooved())] {
        let s = copies(name, forms);
        let text = ifc4(&s);
        assert_eq!(count(&text, "IFCTRIANGULATEDFACESET"), 0, "{name}");
        let (exact, was) = (came_back(&text), came_back(&faceted(|| ifc4(&s))));
        assert_eq!(exact.iter().map(|c| (c.0.as_str(), c.1)).collect::<Vec<_>>(), [("A", false), ("A", true), ("B", false)], "{name}");
        for (e, w) in exact.iter().zip(&was) {
            assert_eq!((&e.0, e.1), (&w.0, w.1), "{name}");
            // The import's chords are its own, 24 a circle and 32 a turn.
            assert!((e.2 - w.2).abs() < 0.02 * w.2, "{name}: {} for {}", e.2, w.2);
            let off = (0..2).flat_map(|i| (0..3).map(move |k| (i, k))).map(|(i, k)| (e.3[i][k] - w.3[i][k]).abs()).fold(0.0, f64::max);
            assert!(off < 2.0, "{name}: {off} off, {:?} for {:?}", e.3, w.3);
        }
    }
}

/// A door with a molding applied to its leaf's front, mitred at its corners.
pub(crate) fn trimmed_door(s: &mut Session, name: &str) {
    let front = json!({"plane": crate::family::CENTER_FRONT_BACK.to_string()});
    run(
        s,
        "family",
        json!({"name": name, "category": "door", "types": {"A": {}},
               "parameters": [{"name": "Width", "value": 900}, {"name": "Height", "value": 2100}],
               "forms": [{"profile": [[-450, -25], [450, -25], [450, 25], [-450, 25]], "to": 2100, "material": "Timber"},
                         {"host": front, "sketch": [{"start": [-300, 300], "end": [300, 300]}, {"start": [300, 300], "end": [300, 1600]},
                                                    {"start": [300, 1600], "end": [-300, 1600], "turn": 180}, {"start": [-300, 1600], "end": [-300, 300]}],
                          "sweep": {"profile": [{"start": [-20, 25], "end": [30, 25]}, {"start": [30, 25], "end": [30, 35]},
                                                {"start": [30, 35], "end": [-20, 45]}, {"start": [-20, 45], "end": [-20, 25]}]},
                          "material": "Metal"}]}),
    );
}

#[test]
fn a_groove_of_many_segments_comes_back_cut_by_all_of_them() {
    // A zigzag groove, each of its segments a cut of the plate's: under, at and well past sixteen.
    for n in [15, 16, 17, 48] {
        let pts: Vec<[f64; 2]> = (0..=n).map(|i| [100.0 + 120.0 * i as f64, if i % 2 == 0 { 150.0 } else { 350.0 }]).collect();
        let path: Vec<Json> = pts.windows(2).map(|w| json!({"start": w[0], "end": w[1]})).collect();
        let long = 200.0 + 120.0 * n as f64;
        let plate = json!([{"start":[0,0],"end":[long,0]}, {"start":[long,0],"end":[long,500]},
                           {"start":[long,500],"end":[0,500]}, {"start":[0,500],"end":[0,0]}]);
        let mut groove = grooved()[1].clone();
        groove["sketch"] = json!(path);
        let s = copies("Zigzag", json!([{"sketch": plate, "from": 0, "to": 40}, groove]));
        let text = ifc4(&s);
        assert_eq!([count(&text, "IFCBOOLEANRESULT"), count(&text, "IFCTRIANGULATEDFACESET")], [3 * n, 0], "{n}");
        let back = came_back(&text);
        assert_eq!(back.len(), 3, "{n}");
        let skipped = crate::import::ifc(text.as_bytes(), "back").unwrap().skipped;
        assert!(skipped.is_empty(), "{n}: {skipped:?}");
        let Some(Element::Component(c)) = s.model.elements.values().find(|e| matches!(e, Element::Component(_))) else { panic!() };
        let was: f64 = s.model.component_local_pieces(c).iter().map(|p| volume(&p.tris)).sum();
        let whole = long * 500.0 * 40.0;
        for (t, _, is, _) in back {
            // Within a hundredth of what the groove takes.
            assert!((is - was).abs() < 0.01 * (whole - was), "{n} {t}: {is} back for {was} of {whole}");
        }
    }
}

#[test]
fn a_doors_molding_stands_on_its_leaf_each_way_it_is_flipped() {
    let mut s = Session::new();
    trimmed_door(&mut s, "Trimmed Door");
    let w = run(&mut s, "wall", json!({"points": [[0, 0], [12000, 0]], "height": 3000}))["ids"][0].as_u64().unwrap();
    for (i, (hand, facing)) in [(false, false), (true, false), (false, true), (true, true)].into_iter().enumerate() {
        run(
            &mut s,
            "door",
            json!({"wall": w, "offset": 1500 + 3000 * i, "family": "Trimmed Door", "flip_hand": hand, "flip_facing": facing}),
        );
    }
    for e in s.model.elements.values().filter(|e| matches!(e, Element::Door(_))) {
        let solids = s.model.opening_solids_local(e).unwrap();
        assert_eq!(solids.len(), 2);
        for (piece, e) in &solids {
            let e = e.as_ref().expect("exact");
            let pts = e.iter().flat_map(|x| x.body.sampled());
            let exact = pts.fold([[f64::INFINITY; 3], [f64::NEG_INFINITY; 3]], |[lo, hi], p| {
                [std::array::from_fn(|k| lo[k].min(p[k])), std::array::from_fn(|k| hi[k].max(p[k]))]
            });
            let mesh = bounds(&piece.tris);
            // The arch's top is on its arc, the triangles' within their chords of it.
            assert!((0..2).all(|i| (0..3).all(|k| (exact[i][k] - mesh[i][k]).abs() < 0.2)), "{exact:?} vs {mesh:?}");
        }
    }
    let f = ifc4(&s);
    // The leaf and the arched top have no cut, the other three sides have.
    let doors = kinds(&f).into_iter().filter(|k| *k == "SolidModel").count();
    assert_eq!([doors, count(&f, "IFCCSGSOLID"), count(&f, "IFCREVOLVEDAREASOLID")], [4, 12, 4]);
    let back = |text: &str| -> Vec<(bool, i64)> {
        let m = crate::import::ifc(text.as_bytes(), "back").unwrap().model;
        m.elements
            .values()
            .filter_map(|e| if let Element::Door(o) = e { Some((o.flip_hand, o.offset.round() as i64)) } else { None })
            .collect()
    };
    assert_eq!(back(&f), back(&faceted(|| ifc4(&s))));
}

#[test]
fn every_clips_plane_holds_the_corner_it_cuts() {
    // A corner's two planes, one from each side, are one plane facing each way.
    let s = copies("Frame", json!([frame()]));
    for c in s.model.elements.values().filter_map(|e| if let Element::Component(c) = e { Some(c) } else { None }) {
        let solids = s.model.component_family_solids(c);
        let sides = solids[0].1.as_ref().unwrap();
        for (a, b) in sides.iter().zip(sides.iter().cycle().skip(1)) {
            let (end, start) = (a.body.clips[1], b.body.clips[0]);
            assert!(dot(end.out, start.out) < -1.0 + 1e-12, "{end:?} {start:?}");
            let gap = add(end.at, mul(start.at, -1.0));
            assert!(dot(gap, end.out).abs() < 1e-9);
        }
    }
}
