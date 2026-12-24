//! Profile families: a family of category `profile` is a cross-section alone, sized by its parameters, which a Sweep of
//! another family names (`sweep.family`) in place of profile lines of its own, placed on its profile plane by an offset, an
//! angle and a flip. Each builds what the same profile drawn in the sweep builds, flexes with the profile's types and with
//! the host's formulas, saves and reads again, and is refused where it can't be, saying why.

use std::collections::{BTreeMap, HashMap};

use serde_json::{Value, json};

use crate::engine::Session;
use crate::family::Family;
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

fn line(a: [Value; 2], b: [Value; 2]) -> Value {
    json!({"start": a, "end": b})
}

/// A rectangle from (0, 0) to (`w`, `h`), numbers or formulas.
fn rect(w: Value, h: Value) -> Vec<Value> {
    let o = json!(0);
    vec![
        line([o.clone(), o.clone()], [w.clone(), o.clone()]),
        line([w.clone(), o.clone()], [w.clone(), h.clone()]),
        line([w.clone(), h.clone()], [o.clone(), h.clone()]),
        line([o.clone(), h], [o.clone(), o]),
    ]
}

/// A profile family as a family file holds it: a `Depth` by `Height` rectangle standing out from its host face (+x) above
/// its origin, type `Small` 100 by 200 and `Large` 150 by 300.
fn board() -> Value {
    json!({"category": "profile",
           "parameters": [{"name": "Depth", "kind": "length", "value": 100}, {"name": "Height", "kind": "length", "value": 200}],
           "types": {"Small": {}, "Large": {"Depth": 150, "Height": 300}},
           "profile": rect(json!("Depth"), json!("Height"))})
}

/// A generic family "S" with the profile family nested as "Board" and one sweep of it along a straight path 2000 long on
/// Ref. Level, `use_` its `sweep.family`.
fn swept(use_: Value) -> Result<Session, String> {
    let mut s = Session::new();
    s.execute(
        "family",
        &json!({"name": "S", "category": "generic",
                "parameters": [{"name": "Lift", "kind": "length", "value": 0}],
                "types": {"A": {}, "B": {"Lift": 50}},
                "nest": {"name": "Board", "definition": board()}}),
    )?;
    s.execute(
        "family",
        &json!({"name": "S", "forms": [{"sketch": [line([json!(0), json!(0)], [json!(2000), json!(0)])], "sweep": {"family": use_}}]}),
    )?;
    Ok(s)
}

/// Why [`swept`] is refused.
fn refused(use_: Value) -> String {
    match swept(use_) {
        Ok(_) => panic!("should have been refused"),
        Err(e) => e,
    }
}

/// Form `i`'s triangles for type `t`, and the volume they enclose (positive: they face out).
fn solid(f: &Family, t: &str, i: usize) -> (Vec<[P3; 3]>, f64) {
    let values = f.values(t, &BTreeMap::new()).unwrap();
    let piece = f.solid(i, &values, &mut HashMap::new()).unwrap().unwrap();
    let volume = piece.tris.iter().map(|[a, b, c]| dot(*a, cross(*b, *c)) / 6.0).sum();
    (piece.tris, volume)
}

/// The least and greatest x, y and z of `tris`.
fn extent(tris: &[[P3; 3]]) -> ([f64; 3], [f64; 3]) {
    let mut lo = [f64::MAX; 3];
    let mut hi = [f64::MIN; 3];
    for p in tris.iter().flatten() {
        for k in 0..3 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    (lo, hi)
}

fn near(a: [f64; 3], b: [f64; 3]) -> bool {
    (0..3).all(|k| (a[k] - b[k]).abs() < 1e-6)
}

#[test]
fn a_profile_family_is_a_cross_section_sized_by_its_types() {
    let mut s = Session::new();
    let mut def = board();
    def["name"] = json!("Board");
    run(&mut s, "family", def);
    let f = &s.model.families["Board"];
    assert!(f.is_profile());
    let area = |t: &str| f.profile_regions(t, &BTreeMap::new()).unwrap().iter().map(crate::geom::Region::area).sum::<f64>();
    assert!((area("Small") - 20_000.0).abs() < 1e-6);
    assert!((area("Large") - 45_000.0).abs() < 1e-6);
    // Its lines are parts of the library, as a form's are.
    assert!(f.profile.iter().all(|l| l.id != 0 && !l.guid.is_nil()));
    // Read back, it says what it holds.
    let read = run(&mut s, "family", json!({"name": "Board"}));
    assert_eq!(read["family"]["category"], json!("profile"), "{read}");
}

#[test]
fn a_profile_family_holds_a_closed_profile_and_nothing_a_component_has() {
    let mut s = Session::new();
    let with = |k: &str, v: Value| {
        let mut d = board();
        d["name"] = json!("P");
        d[k] = v;
        d
    };
    // An open profile, one with no area, forms: each refused, saying why (symbols are its symbolic lines, `wall_sweep_tests`).
    let open = json!([line([json!(0), json!(0)], [json!(100), json!(0)]), line([json!(100), json!(0)], [json!(100), json!(100)])]);
    assert!(!err(&mut s, "family", with("profile", open)).is_empty());
    let flat = rect(json!(0), json!("Height"));
    assert!(!err(&mut s, "family", with("profile", json!(flat))).is_empty());
    let form = json!([{"sketch": rect(json!(10), json!(10)), "to": 10}]);
    assert!(err(&mut s, "family", with("forms", form)).contains("cross-section alone"));
    // A type that sizes it to nothing is refused, though the type the family was drawn at closes.
    let mut d = board();
    d["name"] = json!("P");
    d["types"]["Thin"] = json!({"Depth": 0});
    assert!(err(&mut s, "family", d).contains("Thin"));
    // Only a profile family has profile lines.
    let e = err(&mut s, "family", json!({"name": "G", "category": "generic", "types": {"A": {}}, "profile": rect(json!(10), json!(10))}));
    assert!(e.contains("only a profile family"), "{e}");
    // An empty profile is one being drawn.
    run(&mut s, "family", json!({"name": "Empty", "category": "profile", "types": {"A": {}}}));
}

#[test]
fn a_sweep_of_a_profile_family_builds_what_the_profile_drawn_in_it_builds() {
    let s = swept(json!({"family": "Board", "type": "Small"})).unwrap();
    let (tris, v) = solid(&s.model.families["S"], "A", 0);
    assert!((v - 20_000.0 * 2000.0).abs() < 1e-3, "volume {v}");
    // The profile plane's x is to the right looking along the path (+x along it: -y), its y the host's normal (z).
    let (lo, hi) = extent(&tris);
    assert!(near(lo, [0.0, -100.0, 0.0]) && near(hi, [2000.0, 0.0, 200.0]), "{lo:?} {hi:?}");
    // The same profile drawn in the sweep builds the same solid.
    let mut drawn = Session::new();
    drawn
        .execute(
            "family",
            &json!({"name": "S", "category": "generic", "types": {"A": {}},
                    "forms": [{"sketch": [line([json!(0), json!(0)], [json!(2000), json!(0)])],
                               "sweep": {"profile": rect(json!(100), json!(200))}}]}),
        )
        .unwrap();
    let (other, _) = solid(&drawn.model.families["S"], "A", 0);
    assert_eq!(extent(&other), extent(&tris));
}

#[test]
fn a_profiles_type_and_parameters_size_the_sweep_and_the_hosts_formulas_reach_them() {
    let s = swept(json!({"family": "Board", "type": "Large"})).unwrap();
    let (_, v) = solid(&s.model.families["S"], "A", 0);
    assert!((v - 45_000.0 * 2000.0).abs() < 1e-3, "volume {v}");
    // The host sets the profile's Height by a formula over its own Lift: type B's 50 makes it 250.
    let s = swept(json!({"family": "Board", "type": "Small", "params": {"Height": "200 + Lift"}})).unwrap();
    let (_, a) = solid(&s.model.families["S"], "A", 0);
    let (_, b) = solid(&s.model.families["S"], "B", 0);
    assert!((a - 20_000.0 * 2000.0).abs() < 1e-3 && (b - 25_000.0 * 2000.0).abs() < 1e-3, "{a} {b}");
}

#[test]
fn a_profiles_origin_is_placed_by_its_offset_angle_and_flip() {
    // Moved 30 across and 40 up the profile plane: across is -y here, up is z.
    let s = swept(json!({"family": "Board", "type": "Small", "offset": [30, 40]})).unwrap();
    let (lo, hi) = extent(&solid(&s.model.families["S"], "A", 0).0);
    assert!(near(lo, [0.0, -130.0, 40.0]) && near(hi, [2000.0, -30.0, 240.0]), "{lo:?} {hi:?}");
    // Flipped across its y axis: it stands out the other way.
    let s = swept(json!({"family": "Board", "type": "Small", "flip": true})).unwrap();
    let (tris, v) = solid(&s.model.families["S"], "A", 0);
    let (lo, hi) = extent(&tris);
    assert!(near(lo, [0.0, 0.0, 0.0]) && near(hi, [2000.0, 100.0, 200.0]), "{lo:?} {hi:?}");
    assert!(v > 0.0, "a flipped profile still faces out: {v}");
    // Turned a quarter counter-clockwise: its depth now goes up, its height back across.
    let s = swept(json!({"family": "Board", "type": "Small", "angle": 90})).unwrap();
    let (lo, hi) = extent(&solid(&s.model.families["S"], "A", 0).0);
    assert!(near(lo, [0.0, 0.0, 0.0]) && near(hi, [2000.0, 200.0, 100.0]), "{lo:?} {hi:?}");
}

#[test]
fn a_sweep_names_a_profile_it_nests_of_a_type_it_has() {
    // Not nested; nested but not a profile; no such type; a parameter it hasn't; profile lines as well.
    let e = refused(json!({"family": "Crown", "type": "Small"}));
    assert!(e.contains("`Crown`") && e.contains("nest"), "{e}");
    let e = refused(json!({"family": "Board", "type": "Huge"}));
    assert!(e.contains("Huge") && e.contains("Small"), "{e}");
    let e = refused(json!({"family": "Board", "type": "Small", "params": {"Width": 1}}));
    assert!(e.contains("Width"), "{e}");
    let mut s = swept(json!({"family": "Board", "type": "Small"})).unwrap();
    let both = json!({"name": "S", "forms": [{"sketch": [line([json!(0), json!(0)], [json!(2000), json!(0)])],
                                               "sweep": {"family": {"family": "Board", "type": "Small"}, "profile": rect(json!(1), json!(1))}}]});
    assert!(err(&mut s, "family", both).contains("one of them"));
    let mut s = Session::new();
    run(
        &mut s,
        "family",
        json!({"name": "S", "category": "generic", "types": {"A": {}},
                                 "nest": {"name": "Box", "definition": {"category": "generic", "types": {"A": {}}}}}),
    );
    let e = err(
        &mut s,
        "family",
        json!({"name": "S", "forms": [{"sketch": [line([json!(0), json!(0)], [json!(10), json!(0)])], "sweep": {"family": {"family": "Box", "type": "A"}}}]}),
    );
    assert!(e.contains("isn't a profile family"), "{e}");
}

#[test]
fn a_profile_sweep_saves_reads_again_and_follows_a_renamed_parameter() {
    let mut s = swept(json!({"family": "Board", "type": "Small", "params": {"Height": "200 + Lift"}, "offset": [0, "Lift"]})).unwrap();
    let text = s.model.to_json().unwrap();
    let (back, left_out) = Model::read(&text).unwrap();
    assert!(left_out.is_empty(), "{left_out:?}");
    assert_eq!(back.families["S"], s.model.families["S"]);
    // Renaming the host's parameter renames it in the profile's use.
    run(&mut s, "family", json!({"name": "S", "parameter": {"name": "Lift", "rename": "Rise"}}));
    let used = s.model.families["S"].forms[0].sweep.as_ref().unwrap().family.clone().unwrap();
    assert_eq!(used.params["Height"], crate::family::Expr::Formula("200 + Rise".into()));
    let (_, b) = solid(&s.model.families["S"], "B", 0);
    assert!((b - 25_000.0 * 2000.0).abs() < 1e-3, "{b}");
    // A component of it goes out to IFC with its sweep.
    run(&mut s, "component", json!({"family": "S", "type": "A", "at": [0, 0]}));
    let ifc = crate::ifc::export(&s.model);
    assert!(ifc.contains("IFCTRIANGULATEDFACESET") || ifc.contains("IFCPOLYGONALFACESET"));
}

/// The profile family "`name`", drawn as [`board`] is.
fn load(s: &mut Session, name: &str) {
    let mut f = board();
    f["name"] = json!(name);
    run(s, "family", f);
}

#[test]
fn every_profile_the_project_has_is_one_choice_whichever_tool_asks() {
    use crate::family::profile::{Choice, choices, has, named};
    let mut s = Session::new();
    // Three profiles, one not drawn yet and one with the label's own separator in its name, and a family that is no profile.
    load(&mut s, "Gutter K");
    load(&mut s, "Crown : Big");
    run(&mut s, "family", json!({"name": "Blank", "category": "profile", "types": {"Std": {}}}));
    run(&mut s, "family", json!({"name": "Box", "category": "generic", "types": {"A": {}}}));
    let all = choices(&s.model);
    let labels: Vec<String> = all.iter().map(Choice::label).collect();
    // Every type of every profile family, by name, the new project's gutters and fascia boards among them: nothing says what a
    // profile is for, so none is kept from a tool.
    assert_eq!(
        labels,
        [
            "Blank : Std",
            "Crown : Big : Large",
            "Crown : Big : Small",
            "Fascia Board : 1x6",
            "Fascia Board : 1x8",
            "Gutter K : Large",
            "Gutter K : Small",
            "Half Round Gutter : 5 in",
            "Half Round Gutter : 6 in",
            "K-Style Gutter : 5 in",
            "K-Style Gutter : 6 in",
        ]
    );
    assert!(all.iter().all(|c| s.model.families[&c.family].is_profile()));
    // A label names the choice it was made of, whatever its family is called: it is looked up, never split.
    let crown = named(&s.model, "Crown : Big : Small").expect("the crown");
    assert_eq!((crown.family.as_str(), crown.type_name.as_str()), ("Crown : Big", "Small"));
    assert_eq!(named(&s.model, "Gutter K : Huge"), None, "no such type");
    assert_eq!(named(&s.model, "Box : A"), None, "no profile");
    // Whether the project has one is asked without the list.
    assert!(all.iter().all(|c| has(&s.model, c)));
    assert!(!has(&s.model, &Choice::new("Gutter K", "Huge")) && !has(&s.model, &Choice::new("Box", "A")));
}
