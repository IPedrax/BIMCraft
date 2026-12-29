//! Model by Code: a family form whose shape a script makes from the family's parameters. It flexes with the family's
//! types, makes several solids each of its own material or one or two surfaces, joins, cuts and intersects, refuses what
//! isn't a closed solid and code that reads a parameter the family hasn't, keeps up with a parameter's new name, cuts as a
//! void, saves and reads again, and ends whatever a hostile script does in an error that names the line.

use std::collections::{BTreeMap, HashMap};

use serde_json::{Value, json};

use crate::engine::Session;
use crate::family::Family;
use crate::family::code;
use crate::model::Model;
use crate::view3d::{P3, cross, dot};

fn run(s: &mut Session, id: &str, p: Value) -> Value {
    s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"))
}

fn err(s: &mut Session, id: &str, p: Value) -> String {
    match s.execute(id, &p) {
        Ok(r) => panic!("{id} {p} should have been refused, and did {r}"),
        Err(e) => e,
    }
}

/// A family "D" with lengths W 900 (type B 1200), D 100 and H 2100, a yes/no `Glazed` (B: yes), a whole number `Panels`
/// 2 (B: 3), materials `Frame Material` (Oak) and `Glass Material` (Glass), and `forms`.
fn session(forms: Value) -> Result<Session, String> {
    let mut s = Session::new();
    s.execute("material", &json!({"name": "Oak", "color": "#a0522d"}))?;
    s.execute("material", &json!({"name": "Glass", "color": "#a0c8f0"}))?;
    s.execute(
        "family",
        &json!({"name": "D", "category": "generic",
                "parameters": [
                    {"name": "W", "value": 900}, {"name": "D", "value": 100}, {"name": "H", "value": 2100},
                    {"name": "Glazed", "kind": "yesno", "value": 0},
                    {"name": "Panels", "kind": "integer", "value": 2},
                    {"name": "Frame Material", "kind": "material", "value": "Oak"},
                    {"name": "Glass Material", "kind": "material", "value": "Glass"}],
                "types": {"A": {}, "B": {"W": 1200, "Glazed": 1, "Panels": 3}},
                "forms": forms}),
    )?;
    Ok(s)
}

fn made(code: &str) -> Result<Session, String> {
    session(json!([{"code": code}]))
}

/// Why `r` was refused.
fn refused(r: Result<Session, String>, what: &str) -> String {
    match r {
        Ok(_) => panic!("{what} should have been refused"),
        Err(e) => e,
    }
}

fn family(s: &Session) -> &Family {
    &s.model.families["D"]
}

/// What type `t` builds: each piece's triangles, material and volume.
fn pieces(f: &Family, t: &str) -> Vec<(Vec<[P3; 3]>, String, f64)> {
    let values = f.values(t, &BTreeMap::new()).unwrap();
    f.pieces(&values).unwrap().into_iter().map(|p| (p.tris.clone(), p.material.clone(), volume(&p.tris))).collect()
}

fn volume(tris: &[[P3; 3]]) -> f64 {
    tris.iter().map(|[a, b, c]| dot(*a, cross(*b, *c)) / 6.0).sum()
}

/// Whether every edge of `tris` is shared by exactly two of them, once each way: a closed, consistently turned solid.
fn watertight(tris: &[[P3; 3]]) -> bool {
    let key = |p: &P3| p.map(|x| (x * 1e3).round() as i64);
    let mut edges: HashMap<([i64; 3], [i64; 3]), i32> = HashMap::new();
    for t in tris {
        for k in 0..3 {
            *edges.entry((key(&t[k]), key(&t[(k + 1) % 3]))).or_default() += 1;
        }
    }
    edges.iter().all(|((a, b), n)| *n == 1 && edges.get(&(*b, *a)) == Some(&1))
}

fn near(a: f64, b: f64, rel: f64) -> bool {
    (a - b).abs() <= rel * b.abs().max(1.0)
}

#[test]
fn a_box_from_the_family_parameters_flexes_with_its_types() {
    let s = made("box(p.W, p.D, p.H).move(-p.W / 2, 0, 0)").unwrap();
    let f = family(&s);
    for (t, w) in [("A", 900.0), ("B", 1200.0)] {
        let got = pieces(f, t);
        assert_eq!(got.len(), 1, "type {t}");
        assert!(watertight(&got[0].0), "type {t}: the box is closed");
        assert!(near(got[0].2, w * 100.0 * 2100.0, 1e-9), "type {t}: {} mm³", got[0].2);
        let xs = got[0].0.iter().flatten().map(|p| p[0]);
        let (lo, hi) = xs.fold((f64::MAX, f64::MIN), |(lo, hi), x| (lo.min(x), hi.max(x)));
        assert_eq!((lo, hi), (-w / 2.0, w / 2.0), "type {t}: centred on the origin");
    }
}

#[test]
fn several_solids_each_of_their_own_material_and_yes_no_and_whole_numbers_read_as_such() {
    // A frame of Oak, and glass where the type is glazed, its panes as many as `Panels` says; a part with no material is
    // the form's.
    let code = r#"
        let frame = box(p.W, p.D, p.H) - box(p.W - 100, p.D, p.H - 100).move(50, 0, 50);
        let parts = [frame.material(p.Frame_Material)];
        if p.Glazed {
            let pane = (p.W - 100) / p.Panels;
            for i in 0..p.Panels {
                parts.push(box(pane - 10, 10, p.H - 100).move(50 + i * pane + 5, 45, 50).material("Glass Material"));
            }
        }
        parts.push(box(10, 10, 10).move(0, 0, p.H));
        parts
    "#;
    let s = session(json!([{"code": code, "material": "Concrete"}])).unwrap();
    let f = family(&s);
    let a = pieces(f, "A");
    let materials: Vec<&str> = a.iter().map(|p| p.1.as_str()).collect();
    assert_eq!(materials, ["Oak", "Concrete"], "type A: no glass");
    assert!(near(a[0].2, 900.0 * 100.0 * 2100.0 - 800.0 * 100.0 * 2000.0, 1e-6), "the frame less its opening: {}", a[0].2);
    let b = pieces(f, "B");
    let materials: Vec<&str> = b.iter().map(|p| p.1.as_str()).collect();
    assert_eq!(materials, ["Oak", "Glass", "Glass", "Glass", "Concrete"], "type B: three panes of glass");
    assert!(b.iter().all(|p| p.2 > 0.0));
}

#[test]
fn profiles_make_extrusions_revolves_lofts_and_sweeps_and_booleans_take_what_they_should() {
    let tau = std::f64::consts::TAU;
    let cases: [(&str, f64, f64); 9] = [
        ("extrude(rect(100, 200), 300)", 100.0 * 200.0 * 300.0, 1e-9),
        ("extrude(rect(100, 100).hole(circle(50, 50, 20)), 10, 110)", (1e4 - std::f64::consts::PI * 400.0) * 100.0, 2e-3),
        // Round ones are polygons of the fineness's segments, inscribed: a little less than the true volume.
        ("cylinder(50, 100)", std::f64::consts::PI * 2500.0 * 100.0, 1e-2),
        ("cone(50, 0, 300)", std::f64::consts::PI * 2500.0 * 100.0, 1e-2),
        ("sphere(100)", 4.0 / 3.0 * std::f64::consts::PI * 1e6, 3e-2),
        // A ring: a 20 × 20 square 100 from the axis, turned once round it.
        ("revolve(rect(100, 0, 120, 20))", tau * 110.0 * 400.0, 1e-2),
        ("loft(rect(200, 200), rect(100, 100), 300)", 300.0 / 3.0 * (4e4 + 1e4 + 2e4), 1e-9),
        // A 10 × 10 bar along an L: two legs of 500, mitred at the bend.
        ("sweep(rect(-5, -5, 5, 5), [[0, 0, 0], [500, 0, 0], [500, 500, 0]])", 100.0 * 1000.0, 1e-9),
        (
            "(box(100, 100, 100) + box(100, 100, 100).move(50, 0, 0)) - box(20, 20, 20) & box(1000, 1000, 50)",
            150.0 * 100.0 * 50.0 - 20.0 * 20.0 * 20.0,
            1e-9,
        ),
    ];
    for (code, want, rel) in cases {
        let s = made(code).unwrap_or_else(|e| panic!("{code}: {e}"));
        let got = pieces(family(&s), "A");
        assert_eq!(got.len(), 1, "{code}");
        assert!(near(got[0].2, want, rel), "{code}: {} mm³, not {want}", got[0].2);
    }
    // A mesh of its own: a tetrahedron given point by point, closed; and the same with a face left out, refused.
    let tet = "mesh([[0,0,0],[100,0,0],[0,100,0],[0,0,100]], [[0,2,1],[0,1,3],[1,2,3],[0,3,2]])";
    let s = made(tet).unwrap();
    assert!(near(pieces(family(&s), "A")[0].2, 1e6 / 6.0, 1e-9));
    let open = refused(made("mesh([[0,0,0],[100,0,0],[0,100,0],[0,0,100]], [[0,2,1],[0,1,3],[1,2,3]])"), "code");
    assert!(open.contains("line 1") && open.contains("isn't closed") && open.contains("3 edge"), "{open}");
    let turned = refused(made("mesh([[0,0,0],[100,0,0],[0,100,0],[0,0,100]], [[0,1,2],[0,1,3],[1,2,3],[0,3,2]])"), "code");
    assert!(turned.contains("turn the same way") || turned.contains("isn't closed"), "{turned}");
}

#[test]
fn moves_turns_and_mirrors_keep_a_solid_closed_and_turned_out() {
    let code = "box(100, 200, 300).rotate_z(90).move(1000, 0, 0).mirror_x().rotate_x(30).scale(2, 1, 1)";
    let s = made(code).unwrap();
    let got = pieces(family(&s), "A");
    assert!(watertight(&got[0].0));
    assert!(near(got[0].2, 2.0 * 100.0 * 200.0 * 300.0, 1e-9), "{}", got[0].2);
    // A quarter turn lands on whole numbers.
    let s = made("box(100, 200, 300).rotate_z(90)").unwrap();
    let xs: Vec<f64> = pieces(family(&s), "A")[0].0.iter().flatten().map(|p| p[0]).collect();
    assert!(xs.iter().all(|x| *x == 0.0 || *x == -200.0), "{xs:?}");
}

#[test]
fn surfaces_are_one_or_two_and_never_with_solids() {
    let person = "surface(polygon([[0,0],[400,0],[400,1700],[200,1800],[0,1700]]))";
    let s = made(person).unwrap();
    let got = pieces(family(&s), "A");
    assert_eq!(got.len(), 1);
    assert!(got[0].0.iter().flatten().all(|p| p[1] == 0.0), "it stands on the xz plane");
    let plant = format!("[{person}, {person}.rotate_z(90)]");
    assert_eq!(pieces(family(&made(&plant).unwrap()), "A").len(), 2);
    let three = refused(made(&format!("[{person}, {person}, {person}]")), "code");
    assert!(three.contains("one or two") && three.contains("has 3"), "{three}");
    let mixed = refused(made(&format!("[box(1, 1, 1), {person}]")), "code");
    assert!(mixed.contains("never both"), "{mixed}");
    let void = refused(session(json!([{"code": person, "void": true}])), "the family");
    assert!(void.contains("a void cuts with solids"), "{void}");
}

#[test]
fn what_the_code_gets_wrong_is_an_error_that_names_the_line() {
    for (code, says) in [
        ("let a = 1;\nbox(p.Widht, 1, 1)", ["line 2", "`Widht` isn't one of the family's parameters", "it has D, Frame Material"]),
        ("box(100, 100, 100)\n+ 5", ["line 2", "+ (Solid", ""]),
        ("let a = box(0, 1, 1);\na", ["line 1", "each size is more than 0", ""]),
        ("let x = 1;", ["no shape", "", ""]),
        ("42", ["gives i64", "not a shape", ""]),
        ("box(1, 1,", ["line 1", "", ""]),
        ("fn f(x) { box(x, x, -x) }\nf(5)", ["line 1", "in `f`, called on line 2", ""]),
        ("let p = 1; box(1, 1, 1)", ["line 1", "p", ""]),
        ("extrude(polygon([[0,0],[100,100],[100,0],[0,100]]), 10)", ["line 1", "crosses itself", ""]),
        ("sweep(rect(-500, -5, 500, 5), [[0,0,0],[100,0,0],[100,100,0]])", ["line 1", "fold over itself", ""]),
        ("box(1, 1, 1) - box(2, 2, 2).move(-0.5, -0.5, -0.5)", ["line 1", "nothing is left", ""]),
    ] {
        let e = refused(made(code), "code");
        for s in says {
            assert!(e.contains(s), "{code}: {e}");
        }
    }
}

#[test]
fn a_hostile_script_ends_in_an_error_not_a_hang_or_a_crash() {
    for (code, says) in [
        ("loop { }", "too many operations"),
        ("let a = 0; while true { a += 1; } a", "too many operations"),
        ("fn f(x) { f(x + 1) } f(0)", "stack"),
        ("let a = [1]; for i in 0..40 { a += a; } a", "too large"),
        ("let s = \"x\"; for i in 0..100 { s += s; } s", "too large"),
        ("box(1e300, 1, 1)", "usable number"),
        ("box(1, 1, 1).move(9e8, 0, 0).move(9e8, 0, 0)", "past where a model may go"),
        ("let all = []; for i in 0..100000 { all.push(sphere(1000)); } all", "triangles"),
        ("eval(\"1\")", "eval"),
        ("import \"x\" as y; box(1, 1, 1)", ""),
        ("timestamp()", "timestamp"),
        ("box(1, 1, 1).move(1.0 / 0.0, 0, 0)", "usable number"),
    ] {
        let e = refused(made(code), code);
        assert!(e.to_lowercase().contains(&says.to_lowercase()), "{code}: {e}");
    }
}

#[test]
fn the_same_parameters_make_the_same_triangles_every_time() {
    let code = "sphere(p.W / 10) + cylinder(20, p.H).move(0, 0, -p.H / 2)";
    let s = made(code).unwrap();
    let first = pieces(family(&s), "B");
    for _ in 0..3 {
        assert_eq!(pieces(family(&s), "B"), first);
    }
}

#[test]
fn types_that_differ_in_what_the_code_doesnt_read_share_one_shape() {
    let code = "print(p.W); if p.Tall { box(p.W, 10, 41.625) } else { box(p.W, p.D, 5) }";
    let mut s = Session::new();
    let types: serde_json::Map<String, Value> = (0..60)
        .map(|k| (format!("T{k}"), json!({"W": 10 + k % 2, "D": 100 + k % 3, "Tall": k < 30, "Article": format!("A-{k}")})))
        .collect();
    let parameters = json!([{"name": "W", "value": 1}, {"name": "D", "value": 1}, {"name": "Tall", "kind": "yesno"},
        {"name": "Article", "kind": "text", "value": ""}]);
    run(&mut s, "family", json!({"name": "Shared", "parameters": parameters, "types": types, "forms": [{"code": code}]}));
    // Tall ones read W alone, two of them; the others D too, two by three.
    assert_eq!(crate::family::code::kept(code), 2 + 6);
    let f = &s.model.families["Shared"];
    for (k, v) in [(0, 10.0 * 10.0 * 41.625), (31, 11.0 * 101.0 * 5.0), (59, 11.0 * 102.0 * 5.0)] {
        let p = pieces(f, &format!("T{k}"));
        assert!(near(volume(&p[0].0), v, 1e-9), "T{k}");
    }
    // What it printed comes back with it.
    let r = run(&mut s, "model_by_code", json!({"family": "Shared", "code": code, "dry_run": true}));
    assert!(r["types"].as_array().unwrap().iter().all(|t| t["printed"].as_array().unwrap().len() == 1), "{r}");
    // Numbers are the same bit for bit: nought and minus nought are two.
    let sign = "box(p.W + 3.0, 1.0, 1.625)";
    let made = |w: f64| crate::family::code::run(sign, [("W".to_string(), crate::family::code::Value::Number(w))].into()).unwrap();
    assert_eq!(made(0.0), made(0.0));
    assert_eq!(crate::family::code::kept(sign), 1);
    made(-0.0);
    assert_eq!(crate::family::code::kept(sign), 2);
}

#[test]
fn renaming_a_parameter_rewrites_the_code_and_deleting_one_it_reads_is_refused() {
    let mut s = made("// p.W in a comment stays\nbox(p.W, p[\"D\"], if p.Frame_Material == \"Oak\" { 1 } else { 2 })").unwrap();
    let e = refused(made("box(p.W, p.D, p.Height)"), "code");
    assert!(e.contains("Height"), "{e}");
    run(&mut s, "family", json!({"name": "D", "parameter": {"name": "W", "rename": "Width Total"}}));
    run(&mut s, "family", json!({"name": "D", "parameter": {"name": "Frame Material", "rename": "Jamb"}}));
    let code = &family(&s).forms[0].code;
    assert_eq!(code, "// p.W in a comment stays\nbox(p[\"Width Total\"], p[\"D\"], if p.Jamb == \"Oak\" { 1 } else { 2 })");
    let e = err(&mut s, "family", json!({"name": "D", "delete_parameter": ["D"]}));
    assert!(e.contains("form 1: its code, line 2") && e.contains("D"), "{e}");
}

#[test]
fn a_void_made_by_code_cuts_the_forms_before_it_as_one_solid() {
    let s = session(json!([
        {"code": "box(1000, 100, 1000)", "material": "Oak"},
        {"code": "[box(200, 100, 200).move(100, 0, 100), box(200, 100, 200).move(200, 0, 200)]", "void": true},
    ]))
    .unwrap();
    let got = pieces(family(&s), "A");
    assert_eq!(got.len(), 1);
    // Two overlapping boxes of 200² joined: 7 × 100² taken out, 100 thick.
    assert!(near(got[0].2, 1e8 - 7e4 * 100.0, 1e-9), "{}", got[0].2);
}

#[test]
fn the_code_is_saved_and_read_again_as_it_was() {
    let code = "// a door\nlet w = p.W;\nbox(w, p.D, p.H)\n";
    let s = made(code).unwrap();
    let text = serde_json::to_string(&*s.model).unwrap();
    let (back, left_out) = Model::read(&text).unwrap();
    assert!(left_out.is_empty(), "{left_out:?}");
    assert_eq!(back.families["D"].forms[0].code, code);
    assert_eq!(back.families["D"], s.model.families["D"]);
}

#[test]
fn the_model_by_code_command_adds_a_form_changes_it_and_says_what_each_type_makes() {
    let mut s = session(json!([])).unwrap();
    let code = "let w = p.W; print(`width ${w}`);\n[box(w, p.D, p.H).material(p.Frame_Material), box(10, 10, 10)]";
    let r = run(&mut s, "model_by_code", json!({"family": "D", "code": code, "material": "Concrete"}));
    let guid = r["form"]["guid"].as_str().unwrap().to_string();
    assert_eq!(family(&s).forms.len(), 1);
    assert_eq!(family(&s).forms[0].material, "Concrete");
    let types = r["types"].as_array().unwrap();
    assert_eq!(types.len(), 2);
    assert_eq!(types[0]["type"], "A");
    assert_eq!(types[0]["solids"], 2);
    assert_eq!(types[0]["printed"], json!(["width 900.0"]), "a length is a float");
    assert!(near(types[1]["materials"]["Oak"].as_f64().unwrap(), 1200.0 * 100.0 * 2100.0, 1e-9), "{r}");
    assert!(near(types[1]["materials"]["Concrete"].as_f64().unwrap(), 1000.0, 1e-9), "{r}");
    assert_eq!(types[0]["reads"], json!(["D", "Frame Material", "H", "W"]));
    // Changed by its GUID; a dry run says what it would make and changes nothing.
    run(&mut s, "model_by_code", json!({"family": "D", "form": guid, "code": "box(p.W, p.D, 1)"}));
    assert_eq!(family(&s).forms[0].code, "box(p.W, p.D, 1)");
    let dry = run(&mut s, "model_by_code", json!({"family": "D", "form": guid, "code": "sphere(10)", "dry_run": true}));
    assert_eq!(dry["types"][0]["solids"], 1);
    assert_eq!(family(&s).forms[0].code, "box(p.W, p.D, 1)");
    // Code that fails for a type is refused, naming the type and the line, and nothing changes.
    let e = err(&mut s, "model_by_code", json!({"family": "D", "form": guid, "code": "if p.Glazed { box(1,1,0) } else { box(1,1,1) }"}));
    assert!(e.contains("type `B`") && e.contains("line 1"), "{e}");
    assert_eq!(family(&s).forms[0].code, "box(p.W, p.D, 1)");
    // A form that isn't one of code isn't changed here; a family that isn't is said.
    run(&mut s, "family", json!({"name": "D", "forms": [{"profile": [[0, 0], [10, 0], [10, 10]], "to": 10}]}));
    let other = family(&s).forms[0].guid.to_string();
    let e = err(&mut s, "model_by_code", json!({"family": "D", "form": other, "code": "box(1,1,1)"}));
    assert!(e.contains("isn't a Model by Code"), "{e}");
    let e = err(&mut s, "model_by_code", json!({"family": "Nope", "code": "box(1,1,1)"}));
    assert!(e.contains("Nope"), "{e}");
}

#[test]
fn a_component_of_a_code_family_stands_in_the_project_and_draws() {
    let mut s = made("[box(p.W, p.D, p.H).material(p.Frame_Material), box(100, 100, 100).move(0, 0, p.H)]").unwrap();
    run(&mut s, "component", json!({"family": "D", "type": "B", "at": [0, 0]}));
    let scene = crate::view3d::solids(&s.model);
    assert_eq!(scene.len(), 2, "the 3D scene has its two solids");
    for mode in ["3d", "plan", "elevation"] {
        let r = run(&mut s, "render", json!({"family": "D", "type": "B", "mode": mode}));
        assert!(r["pngBase64"].as_str().is_some_and(|b| b.len() > 100), "{mode}");
    }
    run(&mut s, "render", json!({"view": "Level 1"}));
}

#[test]
fn starter_code_builds_from_the_family_lengths() {
    let s = session(json!([])).unwrap();
    let f = family(&s);
    let starter = code::starter(&f.parameters);
    assert!(starter.contains("p.W") && starter.contains("p.D") && starter.contains("p.H"), "{starter}");
    let s = made(&starter).unwrap();
    assert!(near(pieces(family(&s), "A")[0].2, 900.0 * 100.0 * 2100.0, 1e-9));
}

#[test]
fn angles_are_degrees_and_rhais_own_maths_is_there() {
    // sind, cosd and tand take degrees; ints and floats mix; sqrt, abs, floor, min, max and PI are Rhai's.
    let code = "let a = sind(30) + cosd(60) + tand(45);\nlet b = sqrt(16.0) + abs(-2) + floor(2.7) + max(1, 2) + min(3.0, 4.0) + PI();\nbox(a * 100, b, 10)";
    let s = made(code).unwrap_or_else(|e| panic!("{e}"));
    let want = 200.0 * (13.0 + std::f64::consts::PI) * 10.0;
    assert!(near(pieces(family(&s), "A")[0].2, want, 1e-9));
    // A function reads p as the script does, and can't make one of its own.
    let s = made("fn leaf(t) { box(p.W, t, p.H) }\nleaf(40)").unwrap();
    assert!(near(pieces(family(&s), "B")[0].2, 1200.0 * 40.0 * 2100.0, 1e-9));
}

/// A plan shows what a solid is from above, not the hull round it: an H column's flanges and the gaps between them, a
/// tube's hole. A solid that hangs over itself keeps its hull.
#[test]
fn a_plan_outlines_a_concave_solid_as_it_is() {
    let rings = |code: &str| {
        let s = made(code).unwrap();
        let f = family(&s);
        let pieces = f.pieces(&f.values("A", &BTreeMap::new()).unwrap()).unwrap();
        (
            crate::geom::area(&pieces[0].outline),
            pieces[0].outline.len(),
            pieces[0].holes.iter().map(|h| crate::geom::area(h)).collect::<Vec<_>>(),
        )
    };
    let h = "extrude(polygon([[-100,-100],[100,-100],[100,-85],[5,-85],[5,85],[100,85],[100,100],[-100,100],[-100,85],[-5,85],[-5,-85],[-100,-85]]), 3000)";
    let (area, corners, holes) = rings(h);
    assert!((area - (200.0 * 30.0 + 10.0 * 170.0)).abs() < 1e-3, "an H: {area}");
    assert_eq!((corners, holes.len()), (12, 0));
    let (area, _, holes) = rings("extrude(rect(0,0,200,100).hole(rect(10,10,190,90)), 3000)");
    assert!((area - 20000.0).abs() < 1e-3 && holes.len() == 1 && (holes[0] + 180.0 * 80.0).abs() < 1e-3, "a tube: {area} {holes:?}");
    // A block with a step in its top, whose upward faces meet along the riser, is one rectangle; an arch's legs join over it.
    let (area, corners, _) = rings("join([extrude(rect(0,0,200,100), 50), extrude(rect(0,0,80,100), 90)])");
    assert!((area - 20000.0).abs() < 1e-3 && corners == 4, "a step: {area} {corners}");
    let (area, _, holes) = rings("extrude(polygon([[0,0],[50,0],[50,400],[250,400],[250,0],[300,0],[300,500],[0,500]]), 100).rotate_x(90)");
    assert!((area - 30000.0).abs() < 1e-3 && holes.is_empty(), "an arch: {area}");
}

/// A component's symbol draws in the line style it names, dashes and all; one of a style the project hasn't, as one that names
/// none.
#[test]
fn a_components_symbol_draws_in_its_line_style() {
    let plan = |style: Option<&str>| {
        let mut s = Session::new();
        let mut line = json!({"line": [[0, 0], [2000, 0]]});
        if let Some(style) = style {
            line["style"] = json!(style);
        }
        s.execute("family", &json!({"name": "Shelf", "category": "furniture", "types": {"A": {}}, "symbols": [line]})).unwrap();
        s.execute("component", &json!({"family": "Shelf", "type": "A", "at": [0, 0]})).unwrap();
        let level = s.model.levels()[0].0;
        let view = crate::render::View { angle: 0.0, scale: 0.2, cx: 1000.0, cy: 0.0, width: 600, height: 200 };
        crate::render::svg(&crate::render::draw(&s.model, level, view))
    };
    let (plain, dashed) = (plan(None), plan(Some("Overhead Lines")));
    assert_ne!(plain, dashed, "the style shows");
    assert!(dashed.contains("stroke-dasharray") && !plain.contains("stroke-dasharray"), "in dashes");
    assert_eq!(plan(Some("Nobody Has This")), plain);
}

/// A chimney's cap, with its flue open, hides the shaft under it whole: no dot of the shaft's edges shows where the pieces the
/// cap is split into round its hole meet.
#[test]
fn a_form_with_a_hole_hides_what_is_under_it_without_a_gap() {
    let ring = "let q = []; for i in 0..24 { let a = i * 15; q.push([110 * cosd(a), 110 * sind(a)]); } let f = polygon(q);";
    let code = format!(
        "{ring} [extrude(rect(-300, -300, 300, 300).hole(f), 900), extrude(rect(-360, -360, 360, 360).hole(f), 90).move(0, 0, 900)]"
    );
    let mut s = made(&code).unwrap();
    run(&mut s, "component", json!({"family": "D", "type": "A", "at": [0, 0]}));
    let level = s.model.levels()[0].0;
    let view = crate::render::View { angle: 0.0, scale: 1.0, cx: 0.0, cy: 0.0, width: 1000, height: 1000 };
    let d = crate::render::draw(&s.model, level, view);
    let lines: Vec<f32> = d
        .prims
        .iter()
        .filter_map(|p| match p {
            crate::render::Prim::Line { pts, .. } if pts.iter().all(|p| (p.0 - 500.0).abs().max((p.1 - 500.0).abs()) < 365.0) => {
                Some(pts.windows(2).map(|w| (w[0].0 - w[1].0).hypot(w[0].1 - w[1].1)).sum())
            }
            _ => None,
        })
        .collect();
    assert_eq!(lines.iter().filter(|l| **l > 700.0).count(), 4, "the cap's four edges: {lines:?}");
    assert!(lines.iter().all(|l| *l > 1.0), "no dots: {lines:?}");
}
