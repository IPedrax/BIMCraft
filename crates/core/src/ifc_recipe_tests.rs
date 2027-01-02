//! Components written to IFC4 from their families' recipes ([`crate::family::exact`]): extrusions and revolves as swept
//! solids over profiles with their arcs, holes through an extrusion in its profile, other cuts as boolean differences, and
//! anything else as triangles, as before. IFC2x3 is written as it was. A file read back in still brings every component in.
//! Synthetic families only.

use crate::engine::Session;
use crate::ifc::{Origin, Schema, exact::faceted, export_as};
use crate::model::Element;
use serde_json::{Value as Json, json};

/// A slot 600 by 200 with round ends, swept `H` up; a round hole right through it and one part way.
fn panel() -> Json {
    json!([
        {"sketch":[{"start":[0,-100],"end":[400,-100]}, {"start":[400,-100],"end":[400,100],"turn":180},
                   {"start":[400,100],"end":[0,100]}, {"start":[0,100],"end":[0,-100],"turn":180}],
         "from":0,"to":"H","material":"Timber"},
        {"sketch":[{"centre":[100,0],"radius":40}],"from":-10,"to":"H + 10","void":true},
        {"sketch":[{"centre":[300,0],"radius":40}],"from":10,"to":"H + 10","void":true}
    ])
}

/// A post: a square base and a ring turned round it.
fn post() -> Json {
    json!([
        {"sketch":[{"start":[-150,-150],"end":[150,-150]}, {"start":[150,-150],"end":[150,150]},
                   {"start":[150,150],"end":[-150,150]}, {"start":[-150,150],"end":[-150,-150]}],
         "from":0,"to":50,"material":"Metal"},
        {"host":{"plane":crate::family::CENTER_FRONT_BACK.to_string()},
         "sketch":[{"start":[40,50],"end":[100,50]}, {"start":[100,50],"end":[100,"H"],"turn":40},
                   {"start":[100,"H"],"end":[40,"H"]}, {"start":[40,"H"],"end":[40,50]},
                   {"start":[0,0],"end":[0,1],"axis":true}],
         "from":0,"to":270,"material":"Metal"}
    ])
}

/// A session with family `name` of `forms` and one component of it at `at`, mirrored if `mirrored`.
fn placed(name: &str, forms: Json, mirrored: bool) -> Session {
    let mut s = Session::new();
    let family = json!({"name": name, "category": "furniture", "parameters": [{"name": "H", "value": 300}],
                        "types": {"A": {}}, "forms": forms});
    s.script(&format!("family {family}")).unwrap();
    let c = json!({"family": name, "type": "A", "at": [1000, 2000], "angle": 30, "mirrored": mirrored});
    s.script(&format!("component {c}")).unwrap();
    s
}

fn count(f: &str, entity: &str) -> usize {
    f.matches(&format!("={entity}(")).count()
}

/// The `Body` representation lines of the file.
fn bodies(f: &str) -> Vec<&str> {
    f.lines().filter(|l| l.contains("=IFCSHAPEREPRESENTATION(") && l.contains("'Body'")).collect()
}

#[test]
fn an_extrusion_with_holes_is_a_swept_solid_over_its_arcs_its_hole_through_in_its_profile_and_the_other_a_difference() {
    let s = placed("Panel", panel(), false);
    let f = export_as(&s.model, Origin::Internal, Schema::Ifc4);
    assert_eq!(count(&f, "IFCTRIANGULATEDFACESET"), 0, "nothing of it as triangles");
    assert_eq!(count(&f, "IFCEXTRUDEDAREASOLID"), 2, "the panel and the void part way");
    assert_eq!(count(&f, "IFCARBITRARYPROFILEDEFWITHVOIDS"), 1);
    assert_eq!(count(&f, "IFCBOOLEANRESULT"), 1);
    assert!(f.contains("IFCBOOLEANRESULT(.DIFFERENCE.,"));
    // The slot's two ends, and two halves of each circle.
    assert_eq!(count(&f, "IFCTRIMMEDCURVE"), 2 + 2 + 2);
    assert_eq!(count(&f, "IFCCIRCLE"), 6);
    assert!(bodies(&f).iter().any(|l| l.contains("'CSG'")), "{:?}", bodies(&f));
    // Styled in its material.
    assert!(f.lines().any(|l| l.contains("=IFCSTYLEDITEM(") && !l.contains("$,$)")));
}

#[test]
fn a_revolve_is_a_revolved_solid_about_its_axis() {
    let s = placed("Post", post(), false);
    let f = export_as(&s.model, Origin::Internal, Schema::Ifc4);
    assert_eq!([count(&f, "IFCEXTRUDEDAREASOLID"), count(&f, "IFCREVOLVEDAREASOLID")], [1, 1]);
    assert_eq!(count(&f, "IFCTRIANGULATEDFACESET"), 0);
    let revolved = f.lines().find(|l| l.contains("=IFCREVOLVEDAREASOLID(")).unwrap();
    assert!(revolved.trim_end_matches(';').ends_with(&format!("{})", crate::ifc::ratio(270f64.to_radians()))), "{revolved}");
    assert!(bodies(&f).iter().any(|l| l.contains("'SweptSolid'")));
}

#[test]
fn ifc4x3_writes_the_same_solids_and_ifc2x3_writes_triangles_as_before() {
    let s = placed("Panel", panel(), false);
    let f = export_as(&s.model, Origin::Internal, Schema::Ifc4x3);
    assert_eq!([count(&f, "IFCARBITRARYPROFILEDEFWITHVOIDS"), count(&f, "IFCBOOLEANRESULT")], [1, 1]);
    let old = export_as(&s.model, Origin::Internal, Schema::Ifc2x3);
    for entity in ["IFCEXTRUDEDAREASOLID", "IFCBOOLEANRESULT", "IFCTRIMMEDCURVE", "IFCCOMPOSITECURVE"] {
        assert_eq!(count(&old, entity), 0, "{entity}");
    }
    assert!(count(&old, "IFCFACETEDBREP") > 0);
}

/// The export's text with what differs from run to run taken out: its timestamp and owner history lines, and every GlobalId
/// and GUID (a 22-character or a 36-character quoted string of their alphabets), each as `'G'`.
fn steady(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for line in text.lines().filter(|l| !l.starts_with("FILE_NAME") && !l.contains("IFCOWNERHISTORY")) {
        let mut rest = line;
        while let Some(at) = rest.find('\'') {
            out.push_str(&rest[..at]);
            let tail = &rest[at + 1..];
            let end = tail.find('\'').unwrap_or(tail.len());
            let inner = &tail[..end];
            let global = inner.len() == 22 && inner.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'$');
            let uuid = inner.len() == 36 && inner.bytes().all(|c| c.is_ascii_hexdigit() || c == b'-');
            out.push('\'');
            out.push_str(if global || uuid { "G" } else { inner });
            out.push('\'');
            rest = tail.get(end + 1..).unwrap_or("");
        }
        out.push_str(rest);
        out.push('\n');
    }
    out
}

/// `text` ([`steady`]) with the order the writer happens to put things in taken out: each line without its entity number,
/// each list of references in it sorted, and the lines sorted. Two storeys, say, come in either order run to run.
fn unordered(text: &str) -> String {
    let refs = |inner: &str| {
        let parts: Vec<&str> = inner.split(',').collect();
        parts.len() >= 2 && parts.iter().all(|p| p.len() > 1 && p.starts_with('#') && p[1..].bytes().all(|c| c.is_ascii_digit()))
    };
    let mut lines: Vec<String> = text
        .lines()
        .map(|l| {
            let l = match l.split_once('=') {
                Some((n, rest)) if n.len() > 1 && n.starts_with('#') && n[1..].bytes().all(|c| c.is_ascii_digit()) => rest,
                _ => l,
            };
            let mut out = String::with_capacity(l.len());
            let mut rest = l;
            while let Some(open) = rest.find('(') {
                out.push_str(&rest[..=open]);
                rest = &rest[open + 1..];
                let Some(close) = rest.find(')') else { continue };
                let inner = &rest[..close];
                if !inner.contains('(') && refs(inner) {
                    let mut parts: Vec<&str> = inner.split(',').collect();
                    parts.sort_unstable();
                    out.push_str(&parts.join(","));
                    out.push(')');
                    rest = &rest[close + 1..];
                }
            }
            out.push_str(rest);
            out
        })
        .collect();
    lines.sort();
    lines.join("\n")
}

/// A family of a slot with a hole through and a void part way, a square base and a part-turn ring, placed twice, the second
/// copy of a type of its own mirrored; and the sample house.
fn golden_model() -> crate::engine::Session {
    let mut s = crate::engine::Session::new();
    s.script(crate::sample::SAMPLE).unwrap();
    s.script(GOLDEN_FAMILY).unwrap();
    s
}

const GOLDEN_FAMILY: &str = r#"family {"name": "Golden", "category": "furniture", "parameters": [{"name": "H", "value": 300}], "types": {"A": {}, "B": {"H": 400}}, "forms": [{"sketch": [{"start": [0, -100], "end": [400, -100]}, {"start": [400, -100], "end": [400, 100], "turn": 180}, {"start": [400, 100], "end": [0, 100]}, {"start": [0, 100], "end": [0, -100], "turn": 180}], "from": 0, "to": "H", "material": "Timber"}, {"sketch": [{"centre": [100, 0], "radius": 40}], "from": -10, "to": "H + 10", "void": true}, {"sketch": [{"centre": [300, 0], "radius": 40}], "from": 10, "to": "H + 10", "void": true}, {"sketch": [{"start": [500, 0], "end": [600, 0]}, {"start": [600, 0], "end": [600, 200], "turn": 40}, {"start": [600, 200], "end": [500, 200]}, {"start": [500, 200], "end": [500, 0]}, {"start": [450, 0], "end": [450, 1], "axis": true}], "from": 30, "to": 300, "material": "Metal"}]}
component {"family": "Golden", "type": "A", "at": [20000, 0], "angle": 30}
component {"family": "Golden", "type": "B", "at": [22000, 0], "mirrored": true}"#;

#[test]
fn ifc2x3_is_the_same_with_or_without_exact_solids() {
    let text = |t: String| unordered(&steady(&t));
    let ifc2x3 = || text(export_as(&golden_model().model, Origin::Internal, Schema::Ifc2x3));
    assert!(ifc2x3() == faceted(ifc2x3));
}

#[test]
fn faceted_ifc4_writes_triangles_as_before() {
    let s = placed("Panel", panel(), false);
    let f = faceted(|| export_as(&s.model, Origin::Internal, Schema::Ifc4));
    assert_eq!([count(&f, "IFCTRIANGULATEDFACESET"), count(&f, "IFCEXTRUDEDAREASOLID")], [1, 0]);
}

#[test]
fn a_component_with_a_form_that_has_no_exact_solid_is_all_triangles() {
    let mut forms = post();
    forms.as_array_mut().unwrap().push(json!({"sketch":[{"start":[0,0],"end":[100,0]}, {"start":[100,0],"end":[100,100]},
        {"start":[100,100],"end":[0,100]}, {"start":[0,100],"end":[0,0]}], "top":[{"centre":[50,50],"radius":30}], "from":0, "to":80}));
    let s = placed("Mixed", forms, false);
    let f = export_as(&s.model, Origin::Internal, Schema::Ifc4);
    assert_eq!([count(&f, "IFCTRIANGULATEDFACESET"), count(&f, "IFCREVOLVEDAREASOLID")], [3, 0]);
}

#[test]
fn a_body_of_solids_with_and_without_cuts_is_a_solid_model_its_differences_csg_solids() {
    let mut forms = post();
    forms.as_array_mut().unwrap().extend(panel().as_array().unwrap().iter().cloned());
    // The voids cut what is listed before them: the post's base and ring too, where they reach.
    let s = placed("Both", forms, false);
    let f = export_as(&s.model, Origin::Internal, Schema::Ifc4);
    assert_eq!(count(&f, "IFCTRIANGULATEDFACESET"), 0);
    let body = bodies(&f);
    assert!(body.iter().any(|l| l.contains("'SolidModel'")), "{body:?}");
    // The ring and the panel are cut; the base only drilled through, its hole in its profile.
    assert_eq!([count(&f, "IFCCSGSOLID"), count(&f, "IFCARBITRARYPROFILEDEFWITHVOIDS")], [2, 2], "{body:?}");
    // Every difference with a second solid of its own, each held by a CSG solid at its root.
    for l in f.lines().filter(|l| l.contains("=IFCCSGSOLID(")) {
        let inner = l.split("(#").nth(1).unwrap().trim_end_matches(");");
        assert!(f.contains(&format!("#{inner}=IFCBOOLEANRESULT(.DIFFERENCE.,")), "{l}");
    }
}

#[test]
fn every_copy_of_a_type_one_copy_of_which_is_mirrored_is_written_as_triangles() {
    // An import knows a mirrored copy of a type by its triangles, mirrored, to the bit: those a reader makes of an exact
    // solid on a mirrored plane differ in their last bits, so the type's copies are all triangles, as before.
    let mut s = Session::new();
    let family = json!({"name": "Post", "category": "furniture", "parameters": [{"name": "H", "value": 300}],
                        "types": {"A": {}, "B": {"H": 400}}, "forms": post()});
    s.script(&format!("family {family}")).unwrap();
    for (t, x, mirrored) in [("A", 0, false), ("A", 5000, true), ("B", 9000, false)] {
        let c = json!({"family": "Post", "type": t, "at": [x, 0], "mirrored": mirrored});
        s.script(&format!("component {c}")).unwrap();
    }
    let f = export_as(&s.model, Origin::Internal, Schema::Ifc4);
    // A's two copies, two face sets each; B's one, a base and a ring.
    assert_eq!([count(&f, "IFCREVOLVEDAREASOLID"), count(&f, "IFCTRIANGULATEDFACESET")], [1, 4]);
}

#[test]
fn the_import_cuts_a_differences_second_solid_from_its_first() {
    // A box 1000 x 600 x 300 less a cylinder 100 across standing 200 into it from its top, both swept solids.
    let mut g = crate::ifc_geometry_tests::G::new();
    let block = g.add("IFCRECTANGLEPROFILEDEF(.AREA.,$,$,1000.,600.)");
    let body = g.add(&format!("IFCEXTRUDEDAREASOLID(#{block},#5,#8,300.)"));
    let round = g.add("IFCCIRCLEPROFILEDEF(.AREA.,$,$,100.)");
    let o = g.add("IFCCARTESIANPOINT((0.,0.,100.))");
    let at = g.add(&format!("IFCAXIS2PLACEMENT3D(#{o},$,$)"));
    let tool = g.add(&format!("IFCEXTRUDEDAREASOLID(#{round},#{at},#8,300.)"));
    let cut = g.add(&format!("IFCBOOLEANRESULT(.DIFFERENCE.,#{body},#{tool})"));
    g.proxy("Cut", &[cut]);
    let m = g.import().model;
    let volume = crate::ifc_geometry_tests::volume(&crate::ifc_geometry_tests::mesh(&m, "Cut"));
    // The import draws the circle in 24 chords: a polygon of area 12 sin(15°) r².
    let hole = 24.0 / 2.0 * (std::f64::consts::TAU / 24.0).sin() * 100.0 * 100.0 * 200.0;
    let want = 1000.0 * 600.0 * 300.0 - hole;
    assert!((volume - want).abs() < 1e-6 * want, "{volume} for {want}");
}

#[test]
fn every_placement_of_an_exact_solid_has_square_axes() {
    let s = placed("Post", post(), false);
    let f = export_as(&s.model, Origin::Internal, Schema::Ifc4);
    // Every placement's axis and reference are square to each other: an IFC reader builds its y as their cross product.
    let dirs: std::collections::BTreeMap<&str, [f64; 3]> = f
        .lines()
        .filter_map(|l| {
            let (id, rest) = l.split_once("=IFCDIRECTION((")?;
            let v: Vec<f64> = rest.trim_end_matches("));").split(',').map(|x| x.parse().unwrap()).collect();
            (v.len() == 3).then(|| (id, [v[0], v[1], v[2]]))
        })
        .collect();
    let mut checked = 0;
    for l in f.lines().filter(|l| l.contains("=IFCAXIS2PLACEMENT3D(") && !l.contains(",$,$)")) {
        let args: Vec<&str> = l.split('(').nth(1).unwrap().trim_end_matches(");").split(',').collect();
        let (a, b) = (dirs[args[1]], dirs[args[2]]);
        assert!(crate::view3d::dot(a, b).abs() < 1e-9, "{l}");
        checked += 1;
    }
    assert!(checked >= 2, "the base's and the ring's");
}

#[test]
fn a_file_read_back_brings_every_component_in_with_its_volume() {
    for (name, forms) in [("Post", post()), ("Panel", panel())] {
        for mirrored in [false, true] {
            let s = placed(name, forms.clone(), mirrored);
            let text = export_as(&s.model, Origin::Internal, Schema::Ifc4);
            let back = crate::import::ifc(text.as_bytes(), "back").unwrap_or_else(|e| panic!("{name}: {e}"));
            let volume = |m: &crate::model::Model| -> f64 {
                m.elements
                    .values()
                    .filter_map(|e| match e {
                        Element::Component(c) => Some(c),
                        _ => None,
                    })
                    .flat_map(|c| m.component_local_pieces(c))
                    .map(|p| crate::ifc_geometry_tests::volume(&p.tris))
                    .sum()
            };
            let (was, is) = (volume(&s.model), volume(&back.model));
            assert!(is > 0.0, "{name}: nothing came back: {:?}", back.skipped);
            // The import draws arcs in its own chords and cuts a difference's second solid from its first: the void
            // part way comes back.
            assert!((is - was).abs() < 0.02 * was, "{name} {mirrored}: {is} back for {was}");
        }
    }
}

/// A plate 2200 by 2200 by 100 with `n` pockets 60 across and 40 deep in its top, square or `round`, apart, in rows of twenty.
fn pockets(n: usize, round: bool) -> Json {
    let square = |x: f64, y: f64, w: f64| {
        let c = [[x, y], [x + w, y], [x + w, y + w], [x, y + w]];
        (0..4).map(|i| json!({"start": c[i], "end": c[(i + 1) % 4]})).collect::<Vec<_>>()
    };
    let mut forms = vec![json!({"sketch": square(0.0, 0.0, 2200.0), "from": 0, "to": 100})];
    // Eight to a void form, each its own cut.
    for k in (0..n).step_by(8) {
        let at = |i: usize| {
            let (x, y) = (50.0 + 105.0 * (i % 20) as f64, 50.0 + 105.0 * (i / 20) as f64);
            if round { vec![json!({"centre": [x + 30.0, y + 30.0], "radius": 30})] } else { square(x, y, 60.0) }
        };
        let sketch: Vec<Json> = (k..n.min(k + 8)).flat_map(at).collect();
        forms.push(json!({"sketch": sketch, "from": 60, "to": 110, "void": true}));
    }
    json!(forms)
}

#[test]
fn a_form_of_many_cuts_comes_back_with_them_all_and_past_the_limit_is_triangles() {
    let max = crate::csg::MAX_CUTS;
    for (n, round) in [(15, false), (16, false), (17, false), (40, false), (40, true), (max, false), (max + 1, false)] {
        let s = placed("Plate", pockets(n, round), false);
        let text = export_as(&s.model, Origin::Internal, Schema::Ifc4);
        let exact = n <= max;
        assert_eq!(count(&text, "IFCBOOLEANRESULT"), if exact { n } else { 0 }, "{n}");
        assert_eq!(count(&text, "IFCTRIANGULATEDFACESET"), usize::from(!exact), "{n}");
        let back = crate::import::ifc(text.as_bytes(), "back").unwrap();
        let volume = |m: &crate::model::Model| -> f64 {
            let components = m.elements.values().filter_map(|e| if let Element::Component(c) = e { Some(c) } else { None });
            components.flat_map(|c| m.component_local_pieces(c)).map(|p| crate::ifc_geometry_tests::volume(&p.tris)).sum()
        };
        let (is, was) = (volume(&back.model), volume(&s.model));
        assert!(back.skipped.is_empty(), "{n}, round {round}: {:?}", back.skipped);
        // Less than half of one pocket.
        assert!((is - was).abs() < 50_000.0, "{n}, round {round}: {is} back for {was}");
    }
}

#[test]
fn a_body_of_more_cuts_than_the_import_reads_is_left_out_and_said_so() {
    let block = |g: &mut crate::ifc_geometry_tests::G| {
        let p = g.add("IFCRECTANGLEPROFILEDEF(.AREA.,$,$,1000.,600.)");
        g.add(&format!("IFCEXTRUDEDAREASOLID(#{p},#5,#8,300.)"))
    };
    // One cut in another, one too many; and twenty unions each of the one before with itself, two million solids in all.
    let long = |g: &mut crate::ifc_geometry_tests::G| {
        let (body, tool) = (block(g), block(g));
        (0..=256).fold(body, |b, _| g.add(&format!("IFCBOOLEANRESULT(.DIFFERENCE.,#{b},#{tool})")))
    };
    let wide = |g: &mut crate::ifc_geometry_tests::G| {
        let body = block(g);
        (0..20).fold(body, |b, _| g.add(&format!("IFCBOOLEANRESULT(.UNION.,#{b},#{b})")))
    };
    for (name, make) in [("Long", &long as &dyn Fn(&mut crate::ifc_geometry_tests::G) -> u32), ("Wide", &wide)] {
        let mut g = crate::ifc_geometry_tests::G::new();
        let item = make(&mut g);
        g.proxy(name, &[item]);
        let back = g.import();
        assert!(back.skipped.iter().any(|s| s.contains("it is cut more times than BIMCraft reads")), "{name}: {:?}", back.skipped);
    }
}

/// Synthetic models for [`write_and_time_exact_against_faceted`]: `n` panels and `n` posts, of twenty sizes, `n` of the
/// library's families, the sample house and CI's IFC coverage.
fn bench_models(n: usize) -> Vec<(&'static str, Session)> {
    let grid = |i: usize| [(i % 20) as f64 * 1500.0, (i / 20) as f64 * 1500.0];
    let family = |s: &mut Session, name: &str, forms: Json| {
        // Twenty sizes, as a family's types may hold so many triangles together.
        let types: serde_json::Map<String, Json> = (0..20).map(|i| (format!("T{i}"), json!({"H": 200 + 7 * i}))).collect();
        let f = json!({"name": name, "category": "furniture", "parameters": [{"name": "H", "value": 300}], "types": types, "forms": forms});
        s.script(&format!("family {f}")).unwrap();
    };
    let mut out = Vec::new();
    for (label, name, forms) in [("panels", "Panel", panel()), ("posts", "Post", post())] {
        let mut s = Session::new();
        family(&mut s, name, forms);
        for i in 0..n {
            let c = json!({"family": name, "type": format!("T{}", i % 20), "at": grid(i), "angle": (i * 13) % 360});
            s.script(&format!("component {c}")).unwrap();
        }
        out.push((label, s));
    }
    let mut s = Session::new();
    let names: Vec<String> = s.model.families.keys().cloned().collect();
    for i in 0..n {
        let c = json!({"family": names[i % names.len()], "at": grid(i), "angle": (i * 13) % 360});
        let _ = s.script(&format!("component {c}"));
    }
    out.push(("library", s));
    // The sample house and CI's IFC coverage, as CI writes them.
    let mut s = Session::new();
    s.script(crate::sample::SAMPLE).unwrap();
    out.push(("house", s));
    let mut s = Session::new();
    s.script(include_str!("../../../ci/ifc-coverage.txt")).unwrap();
    out.push(("coverage", s));
    out
}

/// Writes each synthetic model exact and faceted, in IFC4 (and IFC4.3 and IFC2x3 exact) to `BIMCRAFT_IFC_BENCH` (a folder),
/// and prints the size and the export time of each, the median of seven.
#[test]
#[ignore = "writes files and times exports: run alone, with BIMCRAFT_IFC_BENCH set, --nocapture"]
fn write_and_time_exact_against_faceted() {
    let dir = std::path::PathBuf::from(std::env::var("BIMCRAFT_IFC_BENCH").expect("BIMCRAFT_IFC_BENCH, a folder"));
    std::fs::create_dir_all(&dir).unwrap();
    let n: usize = std::env::var("BIMCRAFT_IFC_BENCH_N").ok().and_then(|v| v.parse().ok()).unwrap_or(200);
    let time = |f: &dyn Fn() -> String| {
        let mut runs: Vec<std::time::Duration> = (0..7)
            .map(|_| {
                let t = std::time::Instant::now();
                std::hint::black_box(f());
                t.elapsed()
            })
            .collect();
        runs.sort();
        runs[3]
    };
    println!("| model | components | faceted size | exact size | faceted time | exact time |");
    for (label, s) in bench_models(n) {
        let m = &s.model;
        let exact = export_as(m, Origin::Internal, Schema::Ifc4);
        let flat = faceted(|| export_as(m, Origin::Internal, Schema::Ifc4));
        std::fs::write(dir.join(format!("{label}-exact.ifc")), &exact).unwrap();
        std::fs::write(dir.join(format!("{label}-faceted.ifc")), &flat).unwrap();
        std::fs::write(dir.join(format!("{label}-exact-ifc4x3.ifc")), export_as(m, Origin::Internal, Schema::Ifc4x3)).unwrap();
        std::fs::write(dir.join(format!("{label}-ifc2x3.ifc")), export_as(m, Origin::Internal, Schema::Ifc2x3)).unwrap();
        let te = time(&|| export_as(m, Origin::Internal, Schema::Ifc4));
        let tf = time(&|| faceted(|| export_as(m, Origin::Internal, Schema::Ifc4)));
        let components = m.elements.values().filter(|e| matches!(e, Element::Component(_))).count();
        println!("| {label} | {components} | {} | {} | {tf:?} | {te:?} |", flat.len(), exact.len());
    }
}
