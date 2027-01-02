//! W1a: door and window linings can be constrained to the faces of the wall they occupy.
use serde_json::{Value, json};

use crate::engine::Session;
use crate::model::Model;

mod signed_offsets;

const EXTERIOR: &str = "9e3c0a10-1f0b-4d8c-8a5e-0000000000a4";
const INTERIOR: &str = "9e3c0a10-1f0b-4d8c-8a5e-0000000000a5";
const CENTER: &str = "9e3c0a10-1f0b-4d8c-8a5e-0000000000a2";
const OUTER_LINING: &str = "22222222-2222-4222-8222-000000000001";
const INNER_LINING: &str = "22222222-2222-4222-8222-000000000002";

fn lined_door() -> Value {
    let lining = |guid, start, end| {
        json!({
            "guid": guid, "host": {"plane": CENTER}, "from": start, "to": end,
            "profile": [[-450, 0], [-400, 0], [-400, 2100], [-450, 2100]],
        })
    };
    let face_lock = |plane, form, end| {
        json!({
            "refs": [{"plane": plane}, {"form": form, "end": end}], "view": "plan", "at": [0, 0, 0],
            "alignment": true, "locked": [{"segment": 0, "length": 0}],
        })
    };
    let thickness = |form| {
        json!({
            "refs": [{"form": form, "end": "start"}, {"form": form, "end": "end"}], "view": "plan",
            "at": [0, 0, 0], "locked": [{"segment": 0, "length": 40}],
        })
    };
    json!({
        "name": "Lined Door", "category": "door", "types": {"A": {}},
        "parameters": [{"name": "Width", "value": 900}, {"name": "Height", "value": 2100}],
        "forms": [lining(OUTER_LINING, -100, -60), lining(INNER_LINING, 60, 100)],
        "dimensions": [face_lock(EXTERIOR, OUTER_LINING, "start"), thickness(OUTER_LINING),
                       face_lock(INTERIOR, INNER_LINING, "end"), thickness(INNER_LINING)]
    })
}

#[test]
fn a_lining_locked_to_a_wall_face_follows_the_wall_thickness() {
    let mut session = Session::new();
    session.execute("family", &lined_door()).unwrap();
    let family = &session.model.families["Lined Door"];
    for wall in [100.0, 200.0, 300.0] {
        let values = family.values_in("A", &Default::default(), wall).unwrap();
        let pieces = family.pieces(&values).unwrap();
        for (index, bounds) in [[wall / 2.0 - 40.0, wall / 2.0], [-wall / 2.0, -wall / 2.0 + 40.0]].into_iter().enumerate() {
            let guid = family.forms[index].guid;
            let ys = pieces.iter().filter(|piece| piece.form == guid).flat_map(|p| p.tris.iter().flatten().map(|v| v[1]));
            let lo = ys.clone().fold(f64::INFINITY, f64::min);
            let hi = ys.fold(f64::NEG_INFINITY, f64::max);
            assert!((lo - bounds[0]).abs() < 1e-6 && (hi - bounds[1]).abs() < 1e-6, "wall {wall}, form {index}: [{lo}, {hi}]");
        }
    }
}

#[test]
fn the_project_reader_keeps_both_host_face_locks_and_both_lining_thicknesses() {
    let mut session = Session::new();
    let mut explicit = lined_door();
    let ref_plane = |guid, y| json!({"guid":guid, "start":[-1000,y,0], "end":[1000,y,0], "up":[0,0,1]});
    explicit["ref_planes"] = json!([ref_plane(EXTERIOR, 100), ref_plane(INTERIOR, -100)]);
    session.execute("family", &explicit).unwrap();
    let mut file: Value = serde_json::from_str(&session.model.to_json().unwrap()).unwrap();
    let planes = file["families"]["Lined Door"]["planes"].as_array_mut().unwrap();
    let before = planes.len();
    planes.retain(|plane| !matches!(plane["guid"].as_str(), Some(EXTERIOR | INTERIOR)));
    assert_eq!(before - planes.len(), 2);
    let (opened, omitted) = Model::read(&file.to_string()).unwrap();
    assert!(omitted.is_empty(), "{omitted:?}");
    assert_eq!(opened.families["Lined Door"].dimensions, session.model.families["Lined Door"].dimensions);
}

fn plane(guid: &str, y: f64) -> Value {
    json!({"guid":guid,"start":[-1000,y,0],"end":[1000,y,0],"up":[0,0,1]})
}

#[test]
fn removing_a_historical_face_plane_cannot_retarget_a_saved_dimension() {
    for (face, y, form, end, number) in [(EXTERIOR, 63.0, 0, "from", 1), (INTERIOR, -63.0, 1, "to", 3)] {
        let mut s = Session::new();
        let mut definition = lined_door();
        definition["ref_planes"] = json!([plane(face, y)]);
        s.execute("family", &definition).unwrap();
        let (opened, omitted) = Model::read(&s.model.to_json().unwrap()).unwrap();
        assert!(omitted.is_empty());
        s.model = opened.into();
        let query = json!({"name":"Lined Door","solve":"A","wall_thickness":300});
        assert_eq!(s.execute("family", &query).unwrap()["forms"][form][end], json!(-y));
        let saved = s.model.to_json().unwrap();
        let mut edit = json!({"name":"Lined Door","ref_planes":[]});
        let error = s.execute("family", &edit).unwrap_err();
        assert!(
            error.contains(crate::family::constraints::INVALID_DIMENSIONS) && error.contains(&format!("dimension {number} ")),
            "{error}"
        );
        assert_eq!(s.model.to_json().unwrap(), saved);
        edit["invalid_dimensions"] = json!("delete");
        let response = s.execute("family", &edit).unwrap();
        assert_eq!(response["deleted_dimensions"], 1);
        let keep: Vec<_> = definition["dimensions"].as_array().unwrap().iter().enumerate().filter(|(i, _)| i + 1 != number).collect();
        let dimensions = &s.model.families["Lined Door"].dimensions;
        assert_eq!(dimensions.len(), keep.len());
        for (actual, (_, expected)) in dimensions.iter().zip(keep) {
            assert_eq!(serde_json::to_value(&actual.refs).unwrap(), expected["refs"]);
        }
    }
}

#[test]
fn updating_a_historical_face_plane_keeps_its_lock_and_a_new_lock_can_target_the_implicit_face() {
    let mut s = Session::new();
    let mut definition = lined_door();
    definition["ref_planes"] = json!([plane(EXTERIOR, 63.0)]);
    s.execute("family", &definition).unwrap();
    s.execute("family", &json!({"name":"Lined Door","ref_planes":[plane(EXTERIOR, 72.0)]})).unwrap();
    let query = json!({"name":"Lined Door","solve":"A","wall_thickness":300});
    assert_eq!(s.execute("family", &query).unwrap()["forms"][0]["from"], -72.0);
    let mut replacement = definition["dimensions"].clone();
    replacement[0]["guid"] = json!("fca76360-a928-4a31-9f85-85ded3487734");
    s.execute("family", &json!({"name":"Lined Door","ref_planes":[],"dimensions":replacement})).unwrap();
    assert_eq!(s.execute("family", &query).unwrap()["forms"][0]["from"], -150.0);
}

#[test]
fn replacing_a_historical_face_plane_and_its_lock_can_assign_a_fresh_dimension_id() {
    let mut s = Session::new();
    let mut definition = lined_door();
    let lock = definition["dimensions"][0].clone();
    definition["ref_planes"] = json!([plane(EXTERIOR, 63.0)]);
    definition["dimensions"] = json!([lock]);
    s.execute("family", &definition).unwrap();
    let old_id = s.model.families["Lined Door"].dimensions[0].id;
    let edit = json!({"name":"Lined Door","ref_planes":[],"delete_dimension":[old_id],"dimension":lock});
    s.execute("family", &edit).unwrap();
    let dimensions = &s.model.families["Lined Door"].dimensions;
    assert_eq!(dimensions.len(), 1);
    assert_ne!(dimensions[0].id, old_id);
    let query = json!({"name":"Lined Door","solve":"A","wall_thickness":300});
    assert_eq!(s.execute("family", &query).unwrap()["forms"][0]["from"], -150.0);
}

#[test]
fn direct_plane_deletion_preserves_only_the_new_wall_face_lock() {
    for (face, y, index, form, end) in [(EXTERIOR, 63.0, 0, 0, "from"), (INTERIOR, -63.0, 2, 1, "to")] {
        for delete_old_lock in [true, false] {
            let mut s = Session::new();
            let mut definition = lined_door();
            let alignment = definition["dimensions"][index].clone();
            definition["ref_planes"] = json!([plane(face, y)]);
            definition["dimensions"] = json!([alignment]);
            s.execute("family", &definition).unwrap();
            let old = s.model.families["Lined Door"].dimensions[0].id;
            let query = json!({"name":"Lined Door","solve":"A","wall_thickness":300});
            assert_eq!(s.execute("family", &query).unwrap()["forms"][form][end], -y);
            let mut edit = json!({"name":"Lined Door","delete_ref_plane":[face],"dimension":alignment});
            if delete_old_lock {
                edit["delete_dimension"] = json!([old]);
            }
            let reply = s.execute("family", &edit).unwrap();
            assert_eq!(s.execute("family", &query).unwrap()["forms"][form][end], -y.signum() * 150.0);
            assert_eq!(reply["deleted_dimensions"], usize::from(!delete_old_lock));
            let dimensions = &s.model.families["Lined Door"].dimensions;
            assert_eq!(dimensions.len(), 1);
            assert_ne!(dimensions[0].id, old);
            assert_eq!(serde_json::to_value(&dimensions[0].refs).unwrap(), alignment["refs"]);
            let (reopened, omitted) = Model::read(&s.model.to_json().unwrap()).unwrap();
            assert!(omitted.is_empty());
            assert_eq!(&reopened.families["Lined Door"].dimensions, dimensions);
        }
    }
}

#[test]
fn solve_reports_only_available_faces_at_the_requested_thickness_and_changes_nothing() {
    let mut s = Session::new();
    let mut definition = lined_door();
    definition["dimensions"] = json!([]);
    let mut origin = plane("11111111-cccc-4111-8111-111111111111", 25.0);
    origin["defines_origin"] = json!(true);
    definition["ref_planes"] = json!([origin, plane(EXTERIOR, 63.0)]);
    s.execute("family", &definition).unwrap();
    let before = s.model.to_json().unwrap();
    let history = s.undo_len();
    for (request, wall) in [(json!({}), 200.0), (json!({"wall_thickness":300}), 300.0)] {
        let mut query = request;
        query["name"] = json!("Lined Door");
        query["solve"] = json!("A");
        let answer = s.execute("family", &query).unwrap();
        assert_eq!(answer["wall_thickness"].as_f64(), Some(wall));
        let faces = answer["host_faces"].as_array().unwrap();
        assert_eq!(faces.len(), 1, "the original user plane takes precedence");
        assert_eq!(faces[0]["guid"], INTERIOR);
        assert_eq!(faces[0]["y"].as_f64(), Some(25.0 - wall / 2.0));
        assert!(answer["planes"].as_array().unwrap().iter().any(|p| p["guid"] == EXTERIOR && p["start"][1] == 63.0));
    }
    assert_eq!(s.model.to_json().unwrap(), before);
    assert_eq!(s.undo_len(), history);

    let mut s = Session::new();
    s.execute("family", &lined_door()).unwrap();
    let result = s.execute("family", &json!({"name":"Lined Door","solve":"A","wall_thickness":300})).unwrap();
    assert_eq!(
        result["host_faces"],
        json!([
            {"guid":EXTERIOR,"name":"Exterior","y":150.0}, {"guid":INTERIOR,"name":"Interior","y":-150.0}
        ])
    );
    assert_eq!(result["forms"][0]["from"].as_f64(), Some(-150.0));
}

#[test]
fn solve_rejects_invalid_host_thickness_and_its_use_outside_a_hosted_solve() {
    let mut s = Session::new();
    let mut definition = lined_door();
    definition["dimensions"] = json!([]);
    s.execute("family", &definition).unwrap();
    let max = crate::model::MAX_COORD;
    for bad in [json!(0), json!(-1), json!("NaN"), json!(true), json!(max + 1.0)] {
        let problem = s.execute("family", &json!({"name":"Lined Door","solve":"A","wall_thickness":bad})).unwrap_err();
        assert!(problem.contains("wall_thickness"), "{problem}");
    }
    let measured = s.execute("family", &json!({"name":"Lined Door","solve":"A","wall_thickness":max})).unwrap();
    assert_eq!(measured["wall_thickness"].as_f64(), Some(max));
    for query in [
        json!({"wall_thickness":100}),
        json!({"name":"Lined Door","wall_thickness":100}),
        json!({"name":"Lined Door","wall_thickness":100,"delete":true,"solve":"A"}),
    ] {
        let problem = s.execute("family", &query).unwrap_err();
        assert!(problem.contains("wall_thickness"), "{problem}");
    }
    definition["name"] = json!("Generic");
    definition["category"] = json!("generic");
    s.execute("family", &definition).unwrap();
    assert!(s.execute("family", &json!({"name":"Generic","solve":"A","wall_thickness":200})).unwrap_err().contains("wall_thickness"));
}

#[test]
fn an_aligned_dimension_between_the_faces_measures_the_actual_wall() {
    let mut s = Session::new();
    let mut definition = lined_door();
    definition["dimensions"] = json!([{"refs":[{"plane":EXTERIOR},{"plane":INTERIOR}],"at":[0,0,0]}]);
    s.execute("family", &definition).unwrap();
    let f = &s.model.families["Lined Door"];
    for wall in [100.0, 300.0] {
        let v = f.values_in("A", &Default::default(), wall).unwrap();
        assert_eq!(f.measured(&v).unwrap(), [vec![wall]]);
    }
}

fn unlocked_door() -> Value {
    let mut definition = lined_door();
    definition["dimensions"] = json!([]);
    definition
}

#[test]
fn align_takes_a_face_first_but_refuses_it_as_a_coincident_parallel_or_sloping_target() {
    use crate::family::{
        CENTER_FRONT_BACK, DimRef, Face, HOST_EXTERIOR,
        constraints::{self, Edit, Extent},
    };
    let mut s = Session::new();
    let mut definition = unlocked_door();
    definition["ref_lines"] = json!([{"start":[0,0,0],"end":[173.20508075688772,100,0]}]);
    s.execute("family", &definition).unwrap();
    let f = &s.model.families["Lined Door"];
    let v = f.values_in("A", &Default::default(), 300.).unwrap();
    let exterior = DimRef::Plane(HOST_EXTERIOR);
    let start = DimRef::Form(f.forms[0].guid, Extent::Start);
    let edits = constraints::align(f, &v, &exterior, &start).unwrap();
    assert!(matches!(edits.as_slice(), [Edit::End(0, Extent::Start, x)] if (*x + 150.).abs() < 1e-6));
    for source in [exterior, DimRef::Plane(CENTER_FRONT_BACK), DimRef::Line(f.lines[0].guid, Face::Vertical)] {
        let refusal = constraints::align(f, &v, &source, &exterior).unwrap_err();
        assert!(refusal.message.contains("wall") && !refusal.over, "{refusal}");
    }
}

#[test]
fn dragging_a_host_face_reports_that_the_wall_fixes_its_position() {
    let mut s = Session::new();
    s.execute("family", &unlocked_door()).unwrap();
    let f = &s.model.families["Lined Door"];
    let v = f.values("A", &Default::default()).unwrap();
    let refusal = f.drag_plane(&v, crate::family::HOST_EXTERIOR, 0.).unwrap_err();
    assert!(refusal.message.contains("wall") && !refusal.over, "{refusal}");
}

#[test]
fn an_angular_dimension_refuses_an_implicit_wall_face() {
    let mut s = Session::new();
    let mut definition = unlocked_door();
    definition["dimensions"] =
        json!([{"kind":"angular","refs":[{"plane":EXTERIOR},{"plane":crate::family::CENTER_LEFT_RIGHT}],"at":[0,0,0]}]);
    let refusal = s.execute("family", &definition).unwrap_err();
    assert!(refusal.contains("angular") && refusal.contains("wall"), "{refusal}");
}

#[test]
fn an_implicit_wall_face_cannot_host_a_form() {
    let mut s = Session::new();
    let mut definition = unlocked_door();
    definition["forms"][0]["host"]["plane"] = json!(EXTERIOR);
    assert!(s.execute("family", &definition).is_err());
}

#[test]
fn only_implicit_face_refs_are_lost_when_a_hosted_family_becomes_generic() {
    let mut s = Session::new();
    let mut definition = lined_door();
    definition["ref_planes"] = json!([plane(EXTERIOR, 100.0)]);
    s.execute("family", &definition).unwrap();
    let before = s.model.to_json().unwrap();
    let problem = s.execute("family", &json!({"name":"Lined Door","category":"generic"})).unwrap_err();
    assert!(problem.contains("dimension 3") && !problem.contains("1, 3"), "{problem}");
    assert_eq!(before, s.model.to_json().unwrap());
    s.execute("family", &json!({"name":"Lined Door","category":"generic","invalid_dimensions":"delete"})).unwrap();
    let f = &s.model.families["Lined Door"];
    assert_eq!(f.dimensions.len(), 3);
    assert_eq!(f.planes.iter().find(|p| p.guid.to_string() == EXTERIOR).unwrap().start[1], 100.0);
    let mut file: Value = serde_json::from_str(&before).unwrap();
    file["families"]["Lined Door"]["category"] = json!("generic");
    let (reopened, omits) = Model::read(&file.to_string()).unwrap();
    assert_eq!(omits, ["/families/Lined Door/dimensions/2"]);
    assert_eq!(reopened.families["Lined Door"].dimensions, f.dimensions);
}

fn wall(s: &mut Session, thickness: u32, y: u32, location: &str) -> u64 {
    let typ = format!("Host {thickness}");
    s.execute("type", &json!({"category":"wall","name":typ,"thickness":thickness})).unwrap();
    s.execute("wall", &json!({"points":[[0,y],[6000,y]],"height":3000,"type":typ,"location":location})).unwrap()["ids"][0].as_u64().unwrap()
}

#[test]
fn placed_door_and_window_faces_follow_the_host_location_origin_and_facing_flip() {
    for category in ["door", "window"] {
        for (width, location, hand, facing) in [
            (100, "centre", false, false),
            (300, "centre", false, false),
            (300, "exterior-finish", false, false),
            (300, "exterior-finish", true, false),
            (300, "exterior-finish", false, true),
        ] {
            let mut s = Session::new();
            let mut definition = lined_door();
            definition["category"] = json!(category);
            let mut offset = plane("11111111-cccc-4111-8111-111111111111", 25.0);
            offset["defines_origin"] = json!(true);
            definition["ref_planes"] = json!([offset]);
            s.execute("family", &definition).unwrap();
            let host = wall(&mut s, width, 0, location);
            let id = s
                .execute(category, &json!({"family":"Lined Door","wall":host,"offset":3000,"flip_hand":hand,"flip_facing":facing}))
                .unwrap()["id"]
                .as_u64()
                .unwrap();
            let (ext, int) = crate::walls::faces(&s.model, s.model.wall(host).unwrap());
            let pieces = s.model.opening_pieces(&s.model.elements[&id]);
            for (i, (lo, hi)) in [(ext - 40., ext), (int, int + 40.)].into_iter().enumerate() {
                let form = s.model.families["Lined Door"].forms[if facing { 1 - i } else { i }].guid;
                let ys = pieces.iter().filter(|p| p.form == form).flat_map(|p| p.tris.iter().flatten().map(|q| q[1]));
                let bounds = (ys.clone().fold(f64::INFINITY, f64::min), ys.fold(f64::NEG_INFINITY, f64::max));
                assert!(
                    (bounds.0 - lo).abs() < 1e-6 && (bounds.1 - hi).abs() < 1e-6,
                    "{category}, {width}, {location}, {hand}, {facing}: {bounds:?}"
                );
            }
        }
    }
}

#[test]
fn a_window_sill_driven_by_the_reported_face_span_uses_its_actual_host_in_preview_and_placement() {
    let mut definition = lined_door();
    definition["category"] = json!("window");
    let params = definition["parameters"].as_array_mut().unwrap();
    params.push(json!({"name":"Span","kind":"length","reporting":true,"value":0}));
    params.push(json!({"name":"Sill Height","kind":"length","formula":"Span * 3"}));
    definition["dimensions"].as_array_mut().unwrap().push(json!({"refs":[{"plane":EXTERIOR},{"plane":INTERIOR}],
        "view":"plan","at":[0,0,0],"label":"Span"}));

    for (width, explicit_sill, expected) in [(200, None, 600.), (300, None, 900.), (100, None, 300.), (300, Some(740.), 740.)] {
        let mut s = Session::new();
        s.execute("family", &definition).unwrap();
        let host = wall(&mut s, width, 0, "centre");
        let mut args = json!({"family":"Lined Door", "at":[3000,0]});
        if let Some(sill) = explicit_sill {
            args["sill"] = json!(sill);
        }
        let preview = crate::commands::opening_of(&s.model, &args, false).unwrap();
        let crate::model::Element::Window(ref opening) = preview else { panic!("expected a window") };
        assert_eq!(s.model.opening_dims(&preview).unwrap().sill, 3. * f64::from(width), "host-derived formula");
        assert_eq!(opening.sill, expected, "preview on wall {width}, explicit {explicit_sill:?}");

        args["wall"] = json!(host);
        let id = s.execute("window", &args).unwrap()["id"].as_u64().unwrap();
        let crate::model::Element::Window(o) = &s.model.elements[&id] else { panic!("expected a window") };
        assert_eq!(o.sill, expected);
        assert_eq!(s.model.opening_frame(o).unwrap().2, expected);
    }
}

#[test]
fn solve_evaluates_formula_driven_form_ends_without_rewriting_the_family_definition() {
    let mut s = Session::new();
    let mut definition = unlocked_door();
    definition["forms"][0]["from"] = json!("-Wall Thickness / 2");
    definition["forms"][0]["to"] = json!("40 - Wall Thickness / 2");
    s.execute("family", &definition).unwrap();
    let saved = s.model.to_json().unwrap();
    let history = s.undo_len();
    for (thickness, expected) in [(300, [-150., -110.]), (100, [-50., -10.])] {
        let reply = s.execute("family", &json!({"name":"Lined Door","solve":"A","wall_thickness":thickness})).unwrap();
        assert_eq!([reply["forms"][0]["from"].as_f64(), reply["forms"][0]["to"].as_f64()], expected.map(Some));
        assert_eq!(reply["forms"][1]["from"].as_f64(), Some(60.));
    }
    let definition = s.execute("family", &json!({"name":"Lined Door"})).unwrap();
    assert_eq!(definition["family"]["forms"][0]["from"], "-Wall Thickness / 2");
    assert_eq!(definition["family"]["forms"][0]["to"], "40 - Wall Thickness / 2");
    assert_eq!(s.model.to_json().unwrap(), saved);
    assert_eq!(s.undo_len(), history);
}

#[test]
fn the_ifc_points_of_face_locked_linings_match_those_of_a_formula_drawn_door() {
    let points = |mut definition: Value, width| {
        let mut s = Session::new();
        if definition["dimensions"].as_array().unwrap().is_empty() {
            definition["forms"][0]["from"] = json!("-Wall Thickness / 2");
            definition["forms"][0]["to"] = json!("40 - Wall Thickness / 2");
            definition["forms"][1]["from"] = json!("Wall Thickness / 2 - 40");
            definition["forms"][1]["to"] = json!("Wall Thickness / 2");
        }
        s.execute("family", &definition).unwrap();
        let host = wall(&mut s, width, 0, "centre");
        s.execute("door", &json!({"family":"Lined Door","wall":host,"offset":3000})).unwrap();
        let of = |text: String, kind: &str| {
            text.lines()
                .filter_map(|line| {
                    let (_, body) = line.split_once('=')?;
                    body.starts_with(kind).then(|| body.to_owned())
                })
                .collect::<Vec<_>>()
        };
        // As triangles, the two linings' corners; exact, every point their solids and the rest of the file stand on.
        let exact = crate::ifc::export(&s.model);
        assert!(!exact.contains("IFCCARTESIANPOINTLIST3D("), "the linings are exact");
        (of(crate::ifc::exact::faceted(|| crate::ifc::export(&s.model)), "IFCCARTESIANPOINTLIST3D("), of(exact, "IFCCARTESIANPOINT("))
    };
    for width in [100, 300] {
        let mut formula = lined_door();
        formula["dimensions"] = json!([]);
        let expected = points(formula, width);
        assert_eq!(expected.0.len(), 2);
        assert_eq!(points(lined_door(), width), expected);
    }
}

#[test]
fn mirroring_a_face_locked_lining_is_refused_and_copying_keeps_only_its_own_thickness() {
    use crate::family::constraints::{Copying, Transform, TransformRefused, Transforming};
    let mut s = Session::new();
    s.execute("family", &lined_door()).unwrap();
    let f = &s.model.families["Lined Door"];
    let v = f.values("A", &Default::default()).unwrap();
    let taking = Transforming { forms: vec![0], ..Default::default() };
    let t = Transform::Mirror { point: [0.; 3], normal: [0., 1., 0.] };
    assert!(matches!(f.transformed(&v,&taking,&t),Err(TransformRefused::Unsat(e)) if e.dims==[0]));
    let copies = f.copies(&Copying { forms: vec![0], ..Default::default() }).unwrap();
    assert_eq!(copies.dimensions.len(), 1);
    assert!(copies.dimensions[0].refs.iter().all(|r| r.names(copies.forms[0].guid)));
    assert_eq!(copies.dimensions[0].locked[0].length, 40.);
}

#[test]
fn placement_and_a_wall_type_change_roll_back_if_its_face_locks_collapse_the_frame() {
    let mut s = Session::new();
    let mut f = lined_door();
    f["forms"].as_array_mut().unwrap().truncate(1);
    // At W = 80 the fixed end meets the start held flush to Exterior. An unsigned offset to each
    // wall face would admit solutions on both sides and would not guarantee a collapsed extrusion.
    f["forms"][0]["to"] = json!(-40);
    f["dimensions"].as_array_mut().unwrap().truncate(1);
    s.execute("family", &f).unwrap();
    let thin = wall(&mut s, 80, 0, "centre");
    let thick = wall(&mut s, 200, 5000, "centre");
    let before = s.model.to_json().unwrap();
    let rejected = s.execute("door", &json!({"family":"Lined Door","wall":thin,"offset":3000})).unwrap_err();
    assert!(rejected.contains("sweeps nothing"), "{rejected}");
    assert_eq!(s.model.to_json().unwrap(), before);
    s.execute("door", &json!({"family":"Lined Door","wall":thick,"offset":3000})).unwrap();
    let before = s.model.to_json().unwrap();
    let rejected = s.execute("modify", &json!({"ids":[thick],"type":"Host 80"})).unwrap_err();
    assert!(rejected.contains("sweeps nothing"), "{rejected}");
    assert_eq!(s.model.to_json().unwrap(), before);
}

#[test]
fn copying_a_family_rekeys_its_own_geometry_but_keeps_implicit_face_witnesses() {
    use crate::family::{DimRef, HOST_EXTERIOR};
    for collision in ["form", "line", "plane"] {
        let mut s = Session::new();
        let mut source = lined_door();
        match collision {
            "form" => {
                source["forms"][0]["guid"] = json!(EXTERIOR);
                for reference in source["dimensions"].as_array_mut().unwrap().iter_mut().flat_map(|d| d["refs"].as_array_mut().unwrap()) {
                    if reference.get("form") == Some(&json!(OUTER_LINING)) {
                        reference["form"] = json!(EXTERIOR);
                    }
                }
            }
            "line" => source["ref_lines"] = json!([{"guid":EXTERIOR,"start":[0,0,0],"end":[500,0,0]}]),
            _ => source["ref_planes"] = json!([plane(EXTERIOR, 100.0)]),
        }
        s.execute("family", &source).unwrap();
        source["name"] = json!("Copied Door");
        s.execute("family", &source).unwrap();
        let f = &s.model.families["Copied Door"];
        let expected = if collision == "plane" { f.planes.iter().find(|p| !p.datum()).unwrap().guid } else { HOST_EXTERIOR };
        assert_eq!(f.dimensions[0].refs[0], DimRef::Plane(expected), "{collision}");
        assert_eq!(f.dimensions[0].refs[1], DimRef::Form(f.forms[0].guid, crate::family::constraints::Extent::Start));
        let (reopened, omitted) = Model::read(&s.model.to_json().unwrap()).unwrap();
        assert!(omitted.is_empty(), "{collision}: {omitted:?}");
        assert_eq!(reopened.families["Copied Door"].dimensions, f.dimensions);
    }
}

#[test]
fn deleting_unrelated_geometry_with_a_face_guid_keeps_the_other_linings_lock() {
    let mut s = Session::new();
    let mut definition = lined_door();
    let mut unrelated = definition["forms"][0].clone();
    unrelated["guid"] = json!(EXTERIOR);
    unrelated["profile"] = json!([[350, 0], [400, 0], [400, 2100], [350, 2100]]);
    definition["forms"].as_array_mut().unwrap().push(unrelated);
    s.execute("family", &definition).unwrap();
    let locks = s.model.families["Lined Door"].dimensions.clone();
    let reply = s.execute("family", &json!({"name":"Lined Door","delete_form":[EXTERIOR]})).unwrap();
    assert_eq!(reply["deleted_dimensions"], 0, "the deleted form was unrelated to every witness");
    assert_eq!(s.model.families["Lined Door"].dimensions, locks);
    let (reopened, omitted) = Model::read(&s.model.to_json().unwrap()).unwrap();
    assert!(omitted.is_empty());
    assert_eq!(reopened.families["Lined Door"].dimensions, locks);
}

#[test]
fn copying_a_lining_with_the_exterior_face_guid_keeps_its_40_mm_thickness_only() {
    use crate::family::{DimRef, constraints::Copying};
    let mut definition = lined_door();
    definition["forms"][0]["guid"] = json!(EXTERIOR);
    for dimension in definition["dimensions"].as_array_mut().unwrap() {
        for reference in dimension["refs"].as_array_mut().unwrap() {
            if reference.get("form") == Some(&json!(OUTER_LINING)) {
                reference["form"] = json!(EXTERIOR);
            }
        }
    }
    let mut session = Session::new();
    session.execute("family", &definition).unwrap();
    let family = &session.model.families["Lined Door"];
    let take = Copying { forms: vec![0], ..Default::default() };
    let copies = family.copies(&take).unwrap();
    assert_eq!(copies.dimensions_of, [1], "the exterior alignment refers outside the selection");
    let thickness = &copies.dimensions[0];
    assert_eq!(thickness.locked[0].length, 40.0);
    let form = copies.forms[0].guid;
    assert!(thickness.refs.iter().all(|r| matches!(r, DimRef::Form(g, _) if *g == form)));
    let clip = family.clip(&take).unwrap();
    assert_eq!(clip.dropped, 1, "the clipboard reports the external lock");
    let pasted = family.paste(&clip).unwrap();
    assert_eq!(pasted.dimensions.len(), 1);
    assert_eq!(pasted.dimensions[0].locked[0].length, 40.0);

    // Copying a real historical plane together with the lining carries its alignment onto that plane's copy.
    let mut explicit = lined_door();
    explicit["ref_planes"] = json!([plane(EXTERIOR, 100.0)]);
    let mut session = Session::new();
    session.execute("family", &explicit).unwrap();
    let family = &session.model.families["Lined Door"];
    let copies = family.copies(&Copying { planes: vec![crate::family::HOST_EXTERIOR], ..take }).unwrap();
    assert_eq!(copies.dimensions_of, [0, 1]);
    assert_eq!(copies.dimensions[0].refs[0], DimRef::Plane(copies.planes[0].guid));
}

#[test]
fn copying_an_unrelated_form_with_a_face_guid_counts_no_lining_lock_as_dropped() {
    use crate::family::constraints::Copying;
    let mut definition = lined_door();
    let mut other = definition["forms"][0].clone();
    other["guid"] = json!(EXTERIOR);
    definition["forms"].as_array_mut().unwrap().push(other);
    let mut session = Session::new();
    session.execute("family", &definition).unwrap();
    let family = &session.model.families["Lined Door"];
    let clip = family.clip(&Copying { forms: vec![2], ..Default::default() }).unwrap();
    assert_eq!(clip.dropped, 0, "the exterior witness belongs to the wall");
}
