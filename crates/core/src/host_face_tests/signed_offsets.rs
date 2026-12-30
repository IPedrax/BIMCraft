use super::{EXTERIOR, INTERIOR, Session, Value, json, lined_door, plane};

const TARGET: &str = "11111111-cccc-4111-8111-111111111111";
const ORIGIN: &str = "11111111-cccc-4111-8111-222222222222";

fn check_offset(face: &str, drawn_y: f64, origin_y: f64, historical: bool, expectations: &[(i32, f64)]) {
    for reverse in [false, true] {
        let mut family = lined_door();
        let mut planes = vec![plane(TARGET, drawn_y)];
        if origin_y != 0.0 {
            let mut origin = plane(ORIGIN, origin_y);
            origin["defines_origin"] = json!(true);
            planes.push(origin);
        }
        if historical {
            let face_y = if face == EXTERIOR { 100.0 } else { -100.0 };
            planes.push(plane(face, face_y));
        }
        let mut refs = [json!({"plane":face}), json!({"plane":TARGET})];
        if reverse {
            refs.reverse();
        }
        family["ref_planes"] = Value::Array(planes);
        family["dimensions"] = json!([{"refs":refs, "view":"plan", "at":[0,0,0], "locked":[{"segment":0,"length":20}]}]);
        let mut session = Session::new();
        session.execute("family", &family).unwrap();
        for &(wall, expected_y) in expectations {
            let solved = session.execute("family", &json!({"name":"Lined Door","solve":"A","wall_thickness":wall})).unwrap();
            let target = solved["planes"].as_array().unwrap().iter().find(|p| p["guid"] == TARGET).unwrap();
            assert_eq!(target["start"][1].as_f64(), Some(expected_y), "face {face}, drawn {drawn_y}, wall {wall}, reversed {reverse}");
            assert_eq!(target["end"][1].as_f64(), Some(expected_y));
        }
    }
}

#[test]
fn a_lock_inside_exterior_stays_inside_a_thinner_wall() {
    check_offset(EXTERIOR, 80.0, 0.0, false, &[(200, 80.0), (100, 30.0), (300, 130.0)]);
}

#[test]
fn a_lock_outside_exterior_stays_outside_a_thicker_wall() {
    check_offset(EXTERIOR, 120.0, 0.0, false, &[(200, 120.0), (300, 170.0), (100, 70.0)]);
}

#[test]
fn a_lock_inside_interior_stays_inside_a_thinner_wall() {
    check_offset(INTERIOR, -80.0, 0.0, false, &[(200, -80.0), (100, -30.0), (300, -130.0)]);
}

#[test]
fn a_lock_outside_interior_follows_the_drawn_side_at_an_offset_origin() {
    check_offset(INTERIOR, 130.0, 250.0, false, &[(200, 130.0), (300, 80.0), (100, 180.0)]);
}

#[test]
fn a_lock_on_a_historical_explicit_plane_is_independent_of_wall_thickness() {
    for (face, target_y) in [(EXTERIOR, 80.0), (INTERIOR, -80.0)] {
        check_offset(face, target_y, 0.0, true, &[(200, target_y), (100, target_y), (300, target_y)]);
    }
}

#[test]
fn a_formula_drawn_form_keeps_its_offset_from_exterior() {
    let mut session = Session::new();
    let mut family = lined_door();
    family["parameters"].as_array_mut().unwrap().push(json!({"name":"Half Span","kind":"length","formula":"Wall Thickness / 2"}));
    family["forms"][0]["from"] = json!("20 - Half Span");
    family["forms"][0]["to"] = json!("60 - Half Span");
    family["dimensions"] = json!([{"refs":[{"plane":EXTERIOR},{"form":super::OUTER_LINING,"end":"start"}], "view":"plan",
        "at":[0,0,0],"locked":[{"segment":0,"length":20}]}]);
    session.execute("family", &family).unwrap();
    for (wall, expected) in [(200, -80.0), (300, -130.0), (100, -30.0)] {
        let solved = session.execute("family", &json!({"name":"Lined Door","solve":"A","wall_thickness":wall})).unwrap();
        assert_eq!(solved["forms"][0]["from"].as_f64(), Some(expected));
    }
}

fn equal_lining_chain(outside: &str, inside: &str, reversed: bool) -> Value {
    let mut door = lined_door();
    door["forms"][0]["from"] = json!("Wall Thickness - 230");
    door["forms"][0]["to"] = json!("Wall Thickness - 210");
    door["forms"][1]["from"] = json!("210 - Wall Thickness");
    door["forms"][1]["to"] = json!("230 - Wall Thickness");
    let mut refs = [
        json!({"plane":outside}),
        json!({"form":super::OUTER_LINING,"end":"start"}),
        json!({"form":super::INNER_LINING,"end":"end"}),
        json!({"plane":inside}),
    ];
    if reversed {
        refs.reverse();
    }
    let mut lining_widths = [door["dimensions"][1].clone(), door["dimensions"][3].clone()];
    for width in &mut lining_widths {
        width["locked"][0]["length"] = json!(20);
    }
    door["dimensions"] = json!([{"refs":refs,"view":"plan","at":[0,0,0],"equal":true}, lining_widths[0], lining_widths[1]]);
    door
}

#[test]
fn equal_spacing_between_wall_faces_keeps_all_witnesses_in_drawn_order() {
    for reversed in [false, true] {
        let mut session = Session::new();
        session.execute("family", &equal_lining_chain(EXTERIOR, INTERIOR, reversed)).unwrap();
        let stored = session.model.to_json().unwrap();
        for wall in [200, 300, 100] {
            let solved = session.execute("family", &json!({"name":"Lined Door","solve":"A","wall_thickness":wall})).unwrap();
            let third = f64::from(wall) / 3.0;
            let outer = &solved["forms"][0];
            let inner = &solved["forms"][1];
            // The Center (Front/Back) work plane's positive extrusion direction points toward Interior.
            for (end, expected) in [(&outer["from"], -third / 2.0), (&inner["to"], third / 2.0)] {
                assert!(
                    (end.as_f64().unwrap() - expected).abs() <= 1e-6,
                    "wall {wall}, reversed {reversed}: got {end}, expected {expected}"
                );
            }
            let lengths = solved["dimensions"][0]["lengths"].as_array().unwrap();
            assert_eq!(lengths.len(), 3);
            for length in lengths {
                assert!((length.as_f64().unwrap() - third).abs() <= 1e-6, "wall {wall}, segment lengths {lengths:?}");
            }
            for form in [outer, inner] {
                assert!((form["to"].as_f64().unwrap() - form["from"].as_f64().unwrap() - 20.0).abs() <= 1e-6);
            }
        }
        assert_eq!(session.model.to_json().unwrap(), stored);
    }
}

#[test]
fn equal_spacing_with_historical_face_guids_behaves_like_other_explicit_planes() {
    let solve = |a, b| {
        let mut session = Session::new();
        let mut door = equal_lining_chain(a, b, false);
        door["ref_planes"] = json!([plane(a, 100.0), plane(b, -100.0)]);
        session.execute("family", &door).unwrap();
        [200, 300].map(|wall| {
            let result = session.execute("family", &json!({"name":"Lined Door","solve":"A","wall_thickness":wall})).unwrap();
            [result["forms"][0]["from"].clone(), result["forms"][1]["to"].clone(), result["dimensions"][0]["lengths"].clone()]
        })
    };
    let ordinary = solve("33333333-3333-4333-8333-000000000001", "33333333-3333-4333-8333-000000000002");
    assert_ne!(ordinary[0], ordinary[1], "the formula witnesses move with wall thickness");
    assert_eq!(solve(EXTERIOR, INTERIOR), ordinary);
}
