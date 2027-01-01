//! The direct host's nested-void switch across geometry, project views, export and the cutting budgets.
use super::*;

#[test]
fn nested_cut_host_respects_rotation_and_the_child_origin() {
    let mut raw = nested_cutter();
    raw["nested"][0]["cut_host"] = json!(true);
    raw["nested_instances"][0]["at"] = json!([500, 500]);
    raw["nested_instances"][0]["angle"] = json!(90);
    let f: Family = serde_json::from_value(raw.clone()).unwrap();
    assert_eq!(volumes(&f), [99_000_000.0]);

    // An insertion origin at x=500 leaves only half the width of the nested void inside this slab.
    raw["nested_instances"][0]["at"] = json!([0, 0]);
    raw["nested_instances"][0]["angle"] = json!(0);
    raw["nested"][0]["family"]["planes"] = json!([{"guid": gs(20), "name": "Insertion X", "start": [500, 0, 0],
        "end": [500, 1000, 0], "up": [0, 0, 1000], "defines_origin": true}]);
    let f: Family = serde_json::from_value(raw).unwrap();
    assert_eq!(f.nested[0].family.origin(), [500.0, 0.0, 0.0]);
    assert_eq!(volumes(&f), [98_000_000.0]);
}

#[test]
fn nested_cut_host_applies_to_its_immediate_hosts_own_solids() {
    let mut raw = nested_cutter();
    raw["nested"][0]["cut_host"] = json!(true);
    raw["nested"].as_array_mut().unwrap().push(json!({"name": "Sibling", "family": {"types": {"S": {}}, "forms": [slab(12)]}}));
    raw["nested_instances"].as_array_mut().unwrap().push(json!({"guid": gs(13), "family": "Sibling", "type": "S"}));
    let host: Family = serde_json::from_value(raw.clone()).unwrap();
    assert_eq!(volumes(&host), [HOLED, WHOLE]);
    let grand: Family = serde_json::from_value(json!({"types":{"A":{}}, "forms": [slab(14)],
        "nested": [{"name": "Host", "cut_host": true, "family": raw}], "nested_instances": [{"family":"Host","type":"A"}]}))
    .unwrap();
    assert_eq!(volumes(&grand), [WHOLE, HOLED, WHOLE]);
}

#[test]
fn nested_cut_host_follows_the_array_placements_of_solids_and_nested_instances() {
    let mut raw = nested_cutter();
    raw["nested"][0]["cut_host"] = json!(true);
    raw["groups"] = json!([{"guid":gs(50),"name":"Panels","forms":[gs(SLAB)]}]);
    raw["arrays"] = json!([{"group":gs(50),"count":2,"to":[1400,0]}]);
    let build = |raw: &Value| {
        let f: Family = serde_json::from_value(raw.clone()).unwrap();
        f.check(&|_| true).unwrap();
        volumes(&f)
    };
    assert_eq!(build(&raw), [HOLED, WHOLE], "only the first copy reaches the fixed cutter");
    raw["groups"][0]["instances"] = json!([gs(4)]);
    assert_eq!(build(&raw), [HOLED, HOLED], "both copied cutters cut their respective panels");
    raw["arrays"][0]["fit"] = json!("between");
    // Two items between the ends stand a third of the reach apart. Each neighboring void reaches 600 mm into its
    // own panel's X span, leaving a clipped cut in the other panel as well as that panel's own complete opening.
    let neighbor_width = 600.0 - 1400.0 / 3.0;
    let with_neighbor = (HOLED - neighbor_width * 200.0 * 100.0).round();
    assert_eq!(build(&raw), [with_neighbor, with_neighbor], "both overlapping panels also receive a clipped cut");
    raw["arrays"][0]["to"] = json!([4200, 0]);
    assert_eq!(build(&raw), [HOLED, HOLED], "separated panels between the array endpoints each retain their own opening");
}

#[test]
fn nested_cut_host_uses_each_arrayed_void_in_the_child() {
    let mut raw = nested_cutter();
    raw["nested"][0]["cut_host"] = json!(true);
    raw["nested_instances"][0]["at"] = json!([-250, 0]);
    raw["nested"][0]["family"]["groups"] = json!([{"guid":gs(51),"name":"Tools","forms":[gs(HOLE)]}]);
    raw["nested"][0]["family"]["arrays"] = json!([{"group":gs(51),"count":2,"to":[500,0]}]);
    let f: Family = serde_json::from_value(raw).unwrap();
    f.check(&|_| true).unwrap();
    assert_eq!(volumes(&f), [WHOLE - 2.0 * (WHOLE - HOLED)]);
}

#[test]
fn nested_cut_host_uses_the_selected_type_wrappers_own_switch() {
    let mut raw = nested_cutter();
    raw["nested"][0]["family"]["category"] = json!("generic");
    let mut other = raw["nested"][0].clone();
    other["name"] = json!("Other");
    other["cut_host"] = json!(true);
    raw["nested"].as_array_mut().unwrap().push(other);
    raw["nested_instances"][0]["label"] = json!("Tool");
    raw["parameters"] = json!([{"name":"Tool","kind":"familytype","of":"generic","value":{"family":"Cutter","type":"V"}}]);
    raw["types"]["B"] = json!({"Tool":{"family":"Other","type":"V"}});
    let f: Family = serde_json::from_value(raw).unwrap();
    f.check(&|_| true).unwrap();
    assert_eq!(volumes(&f), [WHOLE], "default Cutter entry, disabled");
    let pieces = f.pieces(&f.values("B", &BTreeMap::new()).unwrap()).unwrap();
    assert_eq!(crate::ifc_geometry_tests::volume(&pieces[0].tris).round(), HOLED, "substituted Other entry, enabled");
}

#[test]
fn nested_cut_host_uses_one_mesh_cut_for_overlapping_drill_and_nested_void() {
    let mut raw = nested_cutter();
    raw["forms"].as_array_mut().unwrap().push(hole(20));
    raw["nested_instances"][0]["at"] = json!([100, 0]);
    raw["nested"][0]["cut_host"] = json!(true);
    let enabled: Family = serde_json::from_value(raw.clone()).unwrap();
    let values = enabled.values("A", &BTreeMap::new()).unwrap();
    let pieces = enabled.pieces(&values).unwrap();
    let mesh = crate::family::with_drill_budget(0, || enabled.pieces(&values).unwrap());
    assert_eq!(pieces[0].tris, mesh[0].tris);
    assert_eq!(crate::ifc_geometry_tests::volume(&pieces[0].tris).round(), 94_000_000.0, "union of two half-overlapping voids");
    raw["nested"][0]["cut_host"] = json!(false);
    let disabled: Family = serde_json::from_value(raw).unwrap();
    let drilled = disabled.pieces(&values).unwrap();
    assert_eq!(volumes(&disabled), [HOLED]);
    assert_ne!(drilled[0].tris, crate::family::with_drill_budget(0, || disabled.pieces(&values).unwrap())[0].tris);
}

#[test]
fn nested_cut_host_preserves_slice_holes_and_the_identity_of_both_placed_cutters() {
    use crate::family::FormFace;
    let mut raw = nested_cutter();
    raw["nested"][0]["cut_host"] = json!(true);
    let mut second = raw["nested_instances"][0].clone();
    second["guid"] = json!(gs(8));
    second["at"] = json!([300, 0]);
    raw["nested_instances"].as_array_mut().unwrap().push(second);
    let built = |raw: Value| {
        let f: Family = serde_json::from_value(raw).unwrap();
        let mut pieces = f.pieces(&f.values("A", &BTreeMap::new()).unwrap()).unwrap();
        assert_eq!(pieces.len(), 1);
        pieces.remove(0)
    };
    let p = built(raw.clone());
    assert_eq!(p.form, g(SLAB));
    assert!(p.path.is_empty());
    let mut areas: Vec<i64> =
        crate::family::views::plan_cut_outlines(&p.tris, 50.0).iter().map(|ring| crate::geom::area(ring).abs().round() as i64).collect();
    areas.sort_unstable();
    assert_eq!(areas, [40_000, 40_000, 1_000_000]);
    for instance in [g(4), g(8)] {
        for side in 0..4 {
            let void = FormFace::Cut { by: g(HOLE), face: Box::new(FormFace::Edge(side)) };
            assert!(p.keys.contains(&FormFace::Cut { by: instance, face: Box::new(void) }));
        }
    }
    raw["nested"][0]["family"]["forms"][0].as_object_mut().unwrap().remove("guid");
    raw["nested_instances"][1].as_object_mut().unwrap().remove("guid");
    let nil = built(raw);
    assert!(nil.keys.contains(&FormFace::Cut { by: g(4), face: Box::new(FormFace::All) }));
    assert!(nil.keys.contains(&FormFace::All));
}

#[test]
fn nested_cut_host_is_local_to_the_entry_through_a_shared_reload_and_a_command_undo() {
    let mut s = session(vec![slab(SLAB)]);
    let mut slab = slab(SLAB);
    slab.as_object_mut().unwrap().remove("material");
    let other = json!({"name":"Other Host","types":{"A":{}},"forms":[slab]});
    s.execute("family", &other).unwrap();
    let child = json!({"category":"generic","shared":true,"types":{"V":{}},"forms":[hole(HOLE)]});
    for (host, enabled) in [("F", true), ("Other Host", false)] {
        s.execute("family", &json!({"name":host,"nest":{"name":"Tool","definition":child,"cut_host":enabled}})).unwrap();
        s.execute("family", &json!({"name":host,"nested_instance":{"family":"Tool","type":"V"}})).unwrap();
    }
    assert_eq!(volumes(&s.model.families["F"]), [HOLED]);
    assert_eq!(volumes(&s.model.families["Other Host"]), [WHOLE]);
    s.execute("family", &json!({"name":"Tool","types":{"New":{}}})).unwrap();
    for (host, enabled) in [("F", true), ("Other Host", false)] {
        let entry = &s.model.families[host].nested[0];
        assert!(entry.family.types.contains_key("New"));
        assert_eq!(entry.cut_host, enabled);
    }
    // Patching the already loaded entry only changes its host. Undo restores it without moving the instance.
    s.execute("family", &json!({"name":"Other Host","nest":{"name":"Tool","cut_host":true}})).unwrap();
    assert_eq!(volumes(&s.model.families["Other Host"]), [HOLED]);
    s.execute("undo", &json!({})).unwrap();
    assert_eq!(volumes(&s.model.families["Other Host"]), [WHOLE]);
    assert!(s.model.families["F"].nested[0].cut_host);
}

#[test]
fn nested_cut_host_reverses_cutter_winding_on_a_mirrored_host_frame() {
    let mut raw = nested_cutter();
    raw["nested"][0]["cut_host"] = json!(true);
    raw["planes"] = json!([{"guid":gs(32),"start":[0,0,0],"end":[1000,0,0],"up":[0,1000,0]}]);
    raw["nested_instances"][0]["host"] = json!({"plane":gs(32)});
    let mut f: Family = serde_json::from_value(raw).unwrap();
    // The placed instance uses the mirrored local axes produced on a flexed reference plane.
    let plane = f.planes.iter_mut().find(|p| p.guid == g(32)).unwrap();
    plane.turned = Some(crate::family::Frame { origin: [1000.0, 0.0, 0.0], x: [-1.0, 0.0, 0.0], ..crate::family::Frame::LEVEL });
    assert!(!f.frame(&f.nested_instances[0].host).unwrap().right_handed());
    assert_eq!(volumes(&f), [HOLED]);
}

#[test]
fn nested_cut_host_caps_accumulated_cutter_geometry_even_when_every_instance_misses() {
    let mut raw = nested_cutter();
    raw["nested"][0]["cut_host"] = json!(true);
    let count = crate::family::nested::MAX_NESTED_INSTANCES;
    raw["nested_instances"] =
        (0..count).map(|i| json!({"guid":gs(1000 + i as u32),"family":"Cutter","type":"V","at":[2000+i,0]})).collect();
    let one: Family = serde_json::from_value(raw.clone()).unwrap();
    assert_eq!(volumes(&one), [WHOLE], "256 disjoint tools are valid and leave the host whole");
    // 256 placements x 140 rectangular voids x 12 triangles exceeds 400,000 triangles before any BSP is needed.
    raw["nested"][0]["family"]["forms"] = (0..140).map(|i| hole(500 + i)).collect();
    let mut crowded: Family = serde_json::from_value(raw).unwrap();
    crowded.forms[0].material.clear();
    let values = crowded.values("A", &BTreeMap::new()).unwrap();
    let why = crowded.pieces(&values).unwrap_err();
    assert!(why.contains("400000") || why.contains("too many faces to cut"), "{why}");
    let mut session = Session::new();
    let before = session.model.to_json().unwrap();
    let rejected = session.execute("family", &json!({"name":"Over budget","definition":crowded})).unwrap_err();
    assert!(rejected.contains("400000") || rejected.contains("too many faces to cut"), "{rejected}");
    assert_eq!(session.model.to_json().unwrap(), before, "a failed load leaves the project untouched");
}

#[test]
fn nested_cut_host_reaches_the_project_section_and_the_ifc_component_body() {
    let mut raw = nested_cutter();
    raw["category"] = json!("generic");
    raw["forms"][0].as_object_mut().unwrap().remove("material");
    let mut s = Session::new();
    s.execute("family", &json!({"name":"Host","definition":raw})).unwrap();
    let id = s.execute("component", &json!({"family":"Host","at":[0,0]})).unwrap()["id"].as_u64().unwrap();
    let mut controls = Vec::new();
    for enabled in [false, true] {
        s.execute("family", &json!({"name":"Host","nest":{"name":"Cutter","cut_host":enabled}})).unwrap();
        let tris = crate::ifc_geometry_tests::mesh(&s.model, "Host");
        assert_eq!(crate::ifc_geometry_tests::volume(&tris).round(), if enabled { HOLED } else { WHOLE });
        let section = crate::face_void_tests::filled(&mut s, id, [0.0, 500.0], [1500.0, 500.0]);
        assert!(section(100.0, 50.0));
        assert_eq!(section(500.0, 50.0), !enabled);
        let ifc = crate::ifc::export(&s.model);
        let tris: usize = ifc.lines().filter(|line| line.contains("IFCTRIANGULATEDFACESET(")).map(|line| line.matches('(').count()).sum();
        controls.push(tris);
    }
    assert!(controls[1] > controls[0] + 5, "the exported body gains the cut walls: {controls:?}");
}

#[test]
fn nested_cut_host_cuts_the_door_panels_geometry_and_preserves_the_wall_opening() {
    let mut raw = nested_cutter();
    raw["category"] = json!("door");
    raw["parameters"] = json!([{"name":"Width","value":1000},{"name":"Height","value":2100}]);
    raw["forms"][0].as_object_mut().unwrap().remove("material");
    let mut s = Session::new();
    s.execute("family", &json!({"name":"Host Door","definition":raw})).unwrap();
    let wall = s.execute("wall", &json!({"points":[[0,0],[6000,0]],"height":3000})).unwrap()["ids"][0].as_u64().unwrap();
    let door = s.execute("door", &json!({"at":[3000,0],"family":"Host Door","type":"A"})).unwrap()["id"].as_u64().unwrap();
    for enabled in [false, true] {
        s.execute("family", &json!({"name":"Host Door","nest":{"name":"Cutter","cut_host":enabled}})).unwrap();
        let (pieces, _) = s.model.opening_local(s.model.elements.get(door).unwrap()).unwrap();
        assert_eq!(pieces.len(), 1);
        assert_eq!(crate::ifc_geometry_tests::volume(&pieces[0].tris).round(), if enabled { HOLED } else { WHOLE });
        let wall_fill = crate::face_void_tests::filled(&mut s, wall, [0.0, 10.0], [6000.0, 10.0]);
        assert!(wall_fill(2400.0, 1200.0) && wall_fill(3600.0, 1200.0));
        assert!(!wall_fill(3000.0, 1200.0));
        assert!(s.model.wall(wall).unwrap().void_cuts.is_empty());
    }
}

#[test]
fn nested_cut_host_persists_when_the_shared_cutter_is_hidden_in_a_project_view() {
    let mut raw = nested_cutter();
    raw["category"] = json!("generic");
    raw["forms"][0].as_object_mut().unwrap().remove("material");
    raw["nested"][0]["cut_host"] = json!(true);
    raw["nested"][0]["family"]["shared"] = json!(true);
    let mut s = Session::new();
    s.execute("family", &json!({"name":"Host","definition":raw})).unwrap();
    let host = s.execute("component", &json!({"family":"Host","at":[0,0]})).unwrap()["id"].as_u64().unwrap();
    let cutter = s.model.nested_in(s.model.guid(host))[0].0;
    let visible = crate::ifc_geometry_tests::mesh(&s.model, "Host");
    s.execute("graphics", &json!({"view":100000,"hide_elements":[cutter]})).unwrap();
    let look = crate::graphics::Look::of(&s.model, 100000);
    assert!(look.shows(host) && !look.shows(cutter));
    let hidden = crate::ifc_geometry_tests::mesh(&s.model, "Host");
    assert_eq!(hidden, visible);
    assert_eq!(crate::ifc_geometry_tests::volume(&hidden).round(), HOLED);
    let section = crate::face_void_tests::filled(&mut s, host, [0.0, 500.0], [1500.0, 500.0]);
    assert!(section(100.0, 50.0) && !section(500.0, 50.0));
}

#[test]
fn nested_cut_host_meters_disjoint_pair_checks_and_preserves_the_legacy_build_budget() {
    fn left_after(forms: u32, enabled: bool) -> u64 {
        let mut raw = nested_cutter();
        raw["nested"][0]["cut_host"] = json!(enabled);
        raw["nested_instances"][0]["at"] = json!([9000, 0]);
        raw["forms"] = (0..forms).map(|i| slab(10 + i)).collect();
        let host: Family = serde_json::from_value(raw).unwrap();
        let values = host.values("A", &BTreeMap::new()).unwrap();
        let mut cuts = crate::csg::Meter::poor(100_000);
        let built = host.build_with_nested(&values, &mut std::collections::HashMap::new(), &mut cuts, &mut Default::default()).unwrap();
        assert_eq!(built.len(), forms as usize);
        cuts.left()
    }
    assert_eq!(left_after(1, false), 100_000);
    assert_eq!(left_after(48, false), 100_000);
    let one = left_after(1, true);
    assert!(one < 100_000);
    assert!(left_after(48, true) < one, "more disjoint pairs spent additional work without entering the BSP");
}

#[test]
fn nested_cut_host_preserves_an_invisible_void_and_the_later_adaptive_host_piece() {
    let mut raw = nested_cutter();
    raw["nested"][0]["cut_host"] = json!(true);
    raw["nested"][0]["family"]["forms"][0]["visible"] = json!(0);
    let invisible: Family = serde_json::from_value(raw.clone()).unwrap();
    assert_eq!(volumes(&invisible), [WHOLE]);
    raw["nested"][0]["family"]["forms"][0]["visible"] = json!(1);
    let mut def = crate::adaptive::Definition::default();
    let points = [[400., 400., 0.], [600., 400., 0.], [600., 600., 0.], [400., 600., 0.]].map(|at| def.add_point(at));
    let chain = def.add_chain(&points, true).unwrap();
    def.create_form(&[chain], 100., false).unwrap();
    raw["adaptive"] = json!(def);
    let host: Family = serde_json::from_value(raw).unwrap();
    assert_eq!(volumes(&host), [HOLED, WHOLE - HOLED], "its conventional slab is cut; the adaptive solid inside the opening survives");
}

fn sloping_cutter_xz() -> Value {
    json!({"void":true,"host":{"plane":crate::family::CENTER_FRONT_BACK},
        "profile":[[800,200],[1500,25],[1500,35],[800,210]],"from":-10,"to":10})
}

#[test]
fn nested_cut_host_preserves_drilling_when_a_sloping_cutter_descends_only_between_islands() {
    let mut raw = drilled_circles();
    raw["nested"][0]["family"]["forms"] = json!([sloping_cutter_xz()]);
    assert_drilling_unchanged(raw);
}

#[test]
fn nested_cut_host_takes_material_where_the_same_sloping_cutter_enters_the_slab() {
    let mut raw = nested_cutter();
    raw["nested"][0]["family"]["forms"] = json!([sloping_cutter_xz()]);
    raw["nested_instances"][0]["at"] = json!([0, 500]);
    raw["nested_instances"][0]["offset"] = json!(-125);
    raw["nested"][0]["cut_host"] = json!(true);
    // Over x=800..1000 the strip is 10 mm high, 20 mm wide, and lies wholly between the slab ends.
    let host: Family = serde_json::from_value(raw).unwrap();
    assert_eq!(volumes(&host), [WHOLE - 40_000.0]);
}

fn drilled_circles() -> Value {
    let mut raw = nested_cutter();
    let circles: Vec<_> = (0..165).map(|i| json!({"centre":[3000*i,0],"radius":1000})).collect();
    raw["forms"] = json!([{"guid":gs(SLAB),"sketch":circles,"to":100}, hole(20)]);
    raw
}

fn assert_drilling_unchanged(mut raw: Value) {
    let build = |raw: Value| {
        let family: Family = serde_json::from_value(raw).unwrap();
        family.pieces(&family.values("A", &BTreeMap::new()).unwrap()).unwrap()
    };
    let original = build(raw.clone());
    assert_eq!(original.len(), 165);
    assert!(original[0].keys.iter().any(|key| matches!(key, crate::family::FormFace::Cut { by, .. } if *by == g(20))));
    raw["nested"][0]["cut_host"] = json!(true);
    let with_gap_cutter = build(raw);
    assert_eq!(with_gap_cutter.len(), original.len());
    for (with, without) in with_gap_cutter.iter().zip(&original) {
        assert_eq!(with.tris, without.tris, "a cutter in the gap preserves all islands and drilled holes");
        assert_eq!(with.faces, without.faces);
        assert_eq!(with.keys, without.keys);
    }
}

#[test]
fn nested_cut_host_leaves_profile_drilling_intact_in_the_gap_between_extrusion_regions() {
    let mut raw = drilled_circles();
    raw["nested_instances"][0]["at"] = json!([1000, -500]);
    assert_drilling_unchanged(raw);
}

#[test]
fn nested_cut_host_leaves_drilling_intact_when_a_diagonal_cutter_clears_every_island() {
    let mut raw = drilled_circles();
    // The strip is 20 mm wide around x+y=1500. Even its near edge is more than 50 mm outside the first circle.
    let d = 10.0 / 2.0_f64.sqrt();
    raw["nested"][0]["family"]["forms"][0]["profile"] = json!([[-d, 1500.0 - d], [1500.0 - d, -d], [1500.0 + d, d], [d, 1500.0 + d]]);
    assert_drilling_unchanged(raw);
}

/// A rectangular plate with an eight-by-four grid of circular openings, each 300 mm across.
fn perforated_plate() -> Value {
    let outer = [[0, 0], [4500, 0], [4500, 2600], [0, 2600]];
    let mut sketch: Vec<_> = (0..4).map(|i| json!({"start":outer[i], "end":outer[(i+1)%4]})).collect();
    let mut instances = Vec::new();
    for i in 0..32_i32 {
        let (x, y) = (500 + 500 * (i % 8), 500 + 500 * (i / 8));
        sketch.push(json!({"centre":[x,y], "radius":150}));
        // Offset alternate cylinders either way, still comfortably clear of each opening's inner wall.
        instances.push(json!({"guid":gs(100+i as u32), "family":"Cutter", "type":"V", "at":[x+5-10*(i%2),y]}));
    }
    let mut raw = nested_cutter();
    raw["forms"] = json!([{"guid":gs(SLAB), "sketch":sketch, "to":100}]);
    raw["nested"][0]["family"]["forms"] =
        json!([{"guid":gs(HOLE), "void":true, "sketch":[{"centre":[0,0], "radius":80}], "from":-10, "to":110}]);
    raw["nested_instances"] = json!(instances);
    raw
}

fn perforated_piece(raw: &Value) -> Piece {
    let f: Family = serde_json::from_value(raw.clone()).unwrap();
    let mut cuts = crate::csg::Meter::default();
    let budget = cuts.left();
    let values = f.values("A", &BTreeMap::new()).unwrap();
    let pieces = f.build_with_nested(&values, &mut Default::default(), &mut cuts, &mut Default::default());
    println!("perforated plate: {} of {budget} work units spent", budget - cuts.left());
    let mut pieces = pieces.expect("the perforated plate builds at the standard cut budget");
    assert_eq!(pieces.len(), 1);
    pieces.pop().unwrap()
}

#[test]
fn nested_cut_host_leaves_32_openings_unchanged_with_offset_cylinders_in_them() {
    let mut raw = perforated_plate();
    let before = perforated_piece(&raw);
    raw["nested"][0]["cut_host"] = json!(true);
    let after = perforated_piece(&raw);
    assert_eq!(after.tris, before.tris);
    assert_eq!(after.keys, before.keys);
    assert_eq!(after.faces, before.faces);
}

#[test]
fn nested_cut_host_removes_material_inside_the_bounds_of_a_round_opening() {
    let mut raw = perforated_plate();
    raw["nested_instances"].as_array_mut().unwrap().truncate(1);
    raw["nested_instances"][0]["at"] = json!([500, 500]);
    // (120, 120) from the centre is outside the 150 mm radius, but inside the opening's bounds.
    raw["nested"][0]["family"]["forms"] = json!([{"guid":gs(HOLE), "void":true, "from":-10, "to":110,
        "profile":[[120,120],[125,120],[125,125],[120,125]]}]);
    let before = crate::ifc_geometry_tests::volume(&perforated_piece(&raw).tris);
    raw["nested"][0]["cut_host"] = json!(true);
    let after = crate::ifc_geometry_tests::volume(&perforated_piece(&raw).tris);
    assert!((before - after - 2500.0).abs() < 0.01, "the 5 × 5 × 100 mm cut removed {} mm³", before - after);
}

#[test]
fn nested_cut_host_preserves_a_real_cut_on_a_tolerated_tilted_reference_line() {
    let mut raw = nested_cutter();
    raw["lines"] = json!([{"guid":gs(9),"start":[0,0,0],"end":[0.01,0,0.0009]}]);
    raw["forms"] = json!([{"guid":gs(SLAB),"host":{"line":gs(9),"face":"horizontal"},"from":10,"to":20,
        "profile":[[0,0],[1,0],[1,100],[0,100]]}]);
    let cutter = json!({"guid":gs(HOLE),"void":true,"from":12,"to":18,"profile":[[0.2,20],[0.8,20],[0.8,80],[0.2,80]]});
    raw["nested"][0]["family"]["forms"] = json!([cutter]);
    let volume = |raw: Value| {
        let family: Family = serde_json::from_value(raw).unwrap();
        let pieces = family.pieces(&family.values("A", &BTreeMap::new()).unwrap()).unwrap();
        crate::ifc_geometry_tests::volume(&pieces[0].tris)
    };
    let whole = volume(raw.clone());
    let mut direct = raw.clone();
    direct["forms"].as_array_mut().unwrap().push(cutter);
    let direct_cut = crate::family::with_drill_budget(0, || volume(direct));
    assert!((whole - direct_cut - 216.0).abs() < 1e-6, "the direct mesh cut removed {} mm³", whole - direct_cut);
    raw["nested"][0]["cut_host"] = json!(true);
    let nested = volume(raw);
    println!("tilted host volume (mm³): switch off {whole:.9}, switch on {nested:.9}, direct mesh cut {direct_cut:.9}");
    assert!((nested - direct_cut).abs() < 1e-6, "the nested cut removed {} mm³, direct mesh cut removed 216 mm³", whole - nested);
}

#[test]
fn nested_cut_host_stops_visiting_cutters_after_a_host_disappears_or_shrinks() {
    let mut raw = nested_cutter();
    raw["nested"][0]["cut_host"] = json!(true);
    let rect = |left, right| {
        json!({"void":true,"from":-20,"to":120,
        "profile":[[left,-10],[right,-10],[right,1010],[left,1010]]})
    };
    for (right, remaining) in [(1010, 0.0), (650, 35_000_000.0)] {
        raw["nested"][0]["family"]["forms"] = json!([rect(-10, right), hole(12), hole(13), hole(14)]);
        let family: Family = serde_json::from_value(raw.clone()).unwrap();
        let before = crate::family::kernel::CUT_CALLS.get();
        let built = volumes(&family);
        assert_eq!(built.iter().sum::<f64>(), remaining);
        assert_eq!(crate::family::kernel::CUT_CALLS.get() - before, 1, "only the first tool touches the remaining material at x > {right}");
    }
}

#[test]
fn nested_cut_host_removes_the_enclosed_solid_at_either_side_of_a_section_vertex() {
    // At mid-height z=50, the two triangles of one cutter wall share an edge at y=-16.
    for y in [-15.75, -16.0] {
        let mut raw = nested_cutter();
        raw["forms"] = json!([{"guid":gs(SLAB), "from":0, "to":100,
            "profile":[[0.0,y],[10.0,y],[10.0,y+10.0],[0.0,y+10.0]]}]);
        let cutter = json!({"guid":gs(HOLE), "void":true, "from":-13, "to":101,
            "profile":[[-100,-100],[100,-100],[100,52],[-100,52]]});
        raw["nested"][0]["family"]["forms"] = json!([cutter]);
        let measured = |raw: Value| volumes(&serde_json::from_value(raw).unwrap());
        let off = measured(raw.clone());
        assert_eq!(off, [10_000.0]);
        let mut direct = raw.clone();
        direct["forms"].as_array_mut().unwrap().push(cutter);
        let expected = crate::family::with_drill_budget(0, || measured(direct));
        assert!(expected.is_empty(), "the direct mesh cut consumes the entire solid");
        raw["nested"][0]["cut_host"] = json!(true);
        let nested = measured(raw);
        println!(
            "host y={y}: off {} mm³, direct {} mm³, nested {} mm³",
            off.iter().sum::<f64>().abs(),
            expected.iter().sum::<f64>().abs(),
            nested.iter().sum::<f64>().abs()
        );
        assert_eq!(nested, expected);
    }
}

#[test]
fn nested_cut_host_builds_256_triangular_plates_with_32_cylinders_clear_of_their_diagonal_edges() {
    let mut raw = nested_cutter();
    raw["forms"] = (0..256).map(|i| json!({"profile":[[0,0],[1000,0],[0,1000]], "from":2*i, "to":2*i+1})).collect();
    raw["nested"][0]["family"]["forms"] =
        json!([{"guid":gs(HOLE), "void":true, "circle":{"centre":[0,0],"radius":10}, "from":-10, "to":520}]);
    raw["nested_instances"] =
        (0..32).map(|j| json!({"guid":gs(400+j), "family":"Cutter", "type":"V", "at":[600+40*(j%8),600+40*(j/8)]})).collect();

    let build = |raw: &Value| {
        let f: Family = serde_json::from_value(raw.clone()).unwrap();
        let mut cuts = crate::csg::Meter::default();
        let limit = cuts.left();
        let values = f.values("A", &Default::default()).unwrap();
        let result = f.build_with_nested(&values, &mut Default::default(), &mut cuts, &mut Default::default());
        (result.unwrap(), limit - cuts.left())
    };
    let (off, disabled_work) = build(&raw);
    assert_eq!(disabled_work, 0);
    assert_eq!(off.len(), 256);
    raw["nested"][0]["cut_host"] = json!(true);
    let (on, enabled_work) = build(&raw);
    assert_eq!(on.len(), off.len());
    for (on, off) in on.iter().zip(&off) {
        assert_eq!(on.tris, off.tris);
        assert_eq!(on.faces, off.faces);
        assert_eq!(on.keys, off.keys);
    }

    // Moving the same cylinders beyond the plates' bounding boxes removes only the profile checks.
    let mut distant = raw.clone();
    for instance in distant["nested_instances"].as_array_mut().unwrap() {
        let x = instance["at"][0].as_u64().unwrap();
        instance["at"][0] = json!(x + 2000);
    }
    let (outside, distant_work) = build(&distant);
    assert_eq!(outside.len(), off.len());
    assert!(distant_work < enabled_work);
    println!(
        "8192 disjoint cutter/plate pairs: {} work units in profile checks, {enabled_work} in the full build; {} plates with switch off, {} with switch on",
        enabled_work - distant_work,
        off.len(),
        on.len()
    );

    // The cylinder centre is still outside x+y=1000, but its radius now reaches material.
    raw["forms"].as_array_mut().unwrap().truncate(1);
    raw["nested_instances"].as_array_mut().unwrap().truncate(1);
    raw["nested_instances"][0]["at"] = json!([503, 503]);
    let nested = crate::ifc_geometry_tests::volume(&build(&raw).0[0].tris);
    raw["nested"][0]["cut_host"] = json!(false);
    let mut direct = raw["nested"][0]["family"]["forms"][0].clone();
    direct["circle"]["centre"] = json!([503, 503]);
    raw["forms"].as_array_mut().unwrap().push(direct);
    let expected = crate::family::with_drill_budget(0, || crate::ifc_geometry_tests::volume(&build(&raw).0[0].tris));
    let whole = crate::ifc_geometry_tests::volume(&off[0].tris);
    println!("cylinder crossing the diagonal: off {whole:.6}, direct {expected:.6}, nested {nested:.6} mm³");
    assert!(expected < whole - 1.0);
    assert!((nested - expected).abs() < 1e-6);
}

#[test]
fn nested_cut_host_island_gap_keeps_all_pieces_and_allows_enabling_the_switch() {
    let mut raw = nested_cutter();
    let islands: Vec<_> = (0..40).map(|i| json!({"centre": [3000*i, 0], "radius": 1000})).collect();
    raw["forms"] = (0..32).map(|i| json!({"guid": gs(20+i), "sketch": islands, "from": 2*i, "to": 2*i+1})).collect();
    raw["nested"][0]["family"]["forms"] =
        json!([{"guid": gs(HOLE), "void": true, "profile": [[-5,-5],[5,-5],[5,5],[-5,5]], "from": -10, "to": 80}]);
    // The tools are all in the gap between the first two islands, inside the combined bounds of each plate.
    raw["nested_instances"] = (0..256)
        .map(|i| {
            json!({"guid": gs(400+i), "family": "Cutter", "type": "V",
        "at": [1420+10*(i%16), 10*(i/16)]})
        })
        .collect();
    raw["nested"][0]["cut_host"] = json!(false);
    let mut session = Session::new();
    session.execute("family", &json!({"name": "Island Array", "definition": raw})).unwrap();

    let build = |raw: &Value| {
        let host: Family = serde_json::from_value(raw.clone()).unwrap();
        let values = host.values("A", &BTreeMap::new()).unwrap();
        let mut cuts = crate::csg::Meter::default();
        let limit = cuts.left();
        let result = host.build_with_nested(&values, &mut Default::default(), &mut cuts, &mut Default::default());
        let counts = result.as_ref().map(|pieces| (pieces.len(), pieces.iter().map(|piece| piece.tris.len()).sum::<usize>()));
        println!(
            "40-island plates with cut_host={}: {counts:?}, {} of {limit} work units",
            raw["nested"][0]["cut_host"],
            limit - cuts.left()
        );
        result
    };
    let off = build(&raw).unwrap();
    assert_eq!(off.len(), 32 * 40);
    assert_eq!(off.iter().map(|piece| piece.tris.len()).sum::<usize>(), 158_720);
    raw["nested"][0]["cut_host"] = json!(true);
    let on = build(&raw);
    session.execute("family", &json!({"name": "Island Array", "nest": {"name": "Cutter", "cut_host": true}})).unwrap();
    assert!(session.model.families["Island Array"].nested[0].cut_host);
    let on = on.unwrap();
    assert_eq!(on.len(), off.len());
    for (on, off) in on.iter().zip(&off) {
        assert_eq!(on.tris, off.tris);
        assert_eq!(on.faces, off.faces);
        assert_eq!(on.keys, off.keys);
    }
}
