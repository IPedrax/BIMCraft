//! A Family Type choice may turn on a nested cut of its actual host.

use super::*;

fn host_with_cutting_choice(cutter_x: i32, cells: i32) -> Value {
    // The same closed imported box with either 12 or 20,172 triangles.
    let extents = [820.0, 820.0, 82.0];
    let mut mesh = Vec::new();
    for axis in 0..3 {
        let u = (axis + 1) % 3;
        let v = (axis + 2) % 3;
        for high in [false, true] {
            let point = |i, j| {
                let mut p = [0.0; 3];
                p[axis] = if high { extents[axis] } else { 0.0 };
                p[u] = extents[u] * f64::from(i) / f64::from(cells);
                p[v] = extents[v] * f64::from(j) / f64::from(cells);
                p
            };
            for i in 0..cells {
                for j in 0..cells {
                    let a = point(i, j);
                    let b = point(i + 1, j);
                    let c = point(i + 1, j + 1);
                    let d = point(i, j + 1);
                    mesh.extend(if high { [[a, b, c], [a, c, d]] } else { [[a, c, b], [a, d, c]] });
                }
            }
        }
    }
    assert!(mesh.len() < crate::family::MAX_TRIANGLES);
    let cutter = json!({
        "category": "generic",
        "parameters": [{"name": "Enabled", "kind": "yesno", "value": false}, {"name": "Width", "value": 40}],
        "types": {"Plain": {}, "Cutting": {"Enabled": true}},
        "forms": [{"void": true, "cuts": "host", "visible": "Enabled",
            "profile": [[0, 0], ["Width", 0], ["Width", 40], [0, 40]], "from": -10, "to": 100}]
    });
    json!({
        "types": {"Standard": {}},
        "parameters": [
            {"name": "ToolType", "kind": "familytype", "of": "generic", "instance": true, "value": choice("Punch", "Plain")},
            {"name": "ToolX", "instance": true, "value": cutter_x}, {"name": "ToolWidth", "value": 40}
        ],
        "forms": [{"mesh": mesh}],
        "nested": [{"name": "Punch", "cut_host": true, "family": cutter}],
        "nested_instances": [{"family": "Punch", "type": "Plain", "label": "ToolType",
            "at": ["ToolX", 410], "params": {"Width": "ToolWidth"}}]
    })
}

#[test]
fn a_failed_host_cut_names_the_active_choice_and_preserves_the_component() {
    let mut s = Session::new();
    s.execute("family", &json!({"name": "Box", "definition": host_with_cutting_choice(1200, 41)}))
        .expect("the authored cutter is clear of the imported box");
    let id = run(&mut s, "component", json!({"family": "Box", "type": "Standard", "at": [0, 0], "params": {"ToolX": 410}}))["id"]
        .as_u64()
        .unwrap();
    let before = s.model.to_json().unwrap();
    let error = err(&mut s, "modify", json!({"id": id, "params": {"ToolType": choice("Punch", "Cutting")}}));
    assert!(s.model.to_json().unwrap() == before, "a failed cut must preserve the previous project state");
    assert!(error.contains("the form cut has 20172 triangles"), "the kernel must reject the overlapping cut: {error}");
    println!("Rejected component override: {error}");
    for detail in ["nested instance 1", "ToolType", "Punch", "Cutting", "20000"] {
        assert!(error.contains(detail), "the kernel refusal must identify the active choice: {error}");
    }
}

#[test]
fn enabling_a_host_cut_checks_the_bound_alternative_at_authoring_time() {
    let mut s = Session::new();
    let mut raw = host_with_cutting_choice(410, 41);
    raw["nested"][0]["cut_host"] = json!(false);
    s.execute("family", &json!({"name": "Box", "definition": raw})).expect("the imported box is valid with the switch off");
    let before = s.model.to_json().unwrap();
    let edit = json!({"name": "Box", "nest": {"name": "Punch", "cut_host": true}});
    let Err(error) = s.execute("family", &edit) else {
        panic!("enabling the cutter accepted the bound Cutting choice even though it overlaps the oversized target mesh");
    };
    assert!(s.model.to_json().unwrap() == before, "a refused edit must preserve the family");
    println!("Rejected family edit: {error}");
    for detail in ["ToolType", "Punch", "Cutting", "the form cut has 20172 triangles", "20000"] {
        assert!(error.contains(detail), "{error}");
    }
}

#[test]
fn a_disjoint_or_cuttable_box_accepts_the_cutting_choice() {
    for (offset, cells, removed) in [(1200, 41, 0.), (410, 1, 40. * 40. * 82.)] {
        let mut s = Session::new();
        crate::family::nested::take_validation_build_peak();
        s.execute("family", &json!({"name":"Box","definition":host_with_cutting_choice(offset, cells)})).unwrap();
        let builds = crate::family::nested::take_validation_build_peak();
        println!("Punch:Cutting control at X={offset}: {builds} nested builds in validation");
        let id = run(&mut s, "component", json!({"family":"Box","type":"Standard","at":[0,0]}))["id"].as_u64().unwrap();
        let volume = |m: &Model| {
            let Some(Element::Component(c)) = m.elements.get(id) else { panic!("expected component") };
            m.component_pieces(c).iter().map(|p| crate::ifc_geometry_tests::volume(&p.tris)).sum::<f64>()
        };
        let before = volume(&s.model);
        run(&mut s, "modify", json!({"id":id,"params":{"ToolType":choice("Punch","Cutting")}}));
        let after = volume(&s.model);
        println!("Punch:Cutting control at X={offset}, {} host triangles: {before:.2} -> {after:.2} mm3", 12 * cells * cells);
        assert!((before - 820. * 820. * 82.).abs() < 0.1);
        assert!((before - after - removed).abs() < 0.1);
    }
}

#[test]
fn a_label_alone_can_select_a_void_that_cuts_its_host() {
    let mut s = Session::new();
    let mut definition = host_with_cutting_choice(410, 41);
    definition["nested_instances"][0].as_object_mut().unwrap().remove("params");
    let Err(error) = s.execute("family", &json!({"name":"Box","definition":definition})) else {
        panic!("the Cutting choice must also be checked when the instance only has a label");
    };
    for detail in ["ToolType", "Punch", "Cutting", "20172", "20000"] {
        assert!(error.contains(detail), "{error}");
    }
}

#[test]
fn equivalent_host_types_share_the_actual_cut_trial() {
    fn builds(types: usize, cut_host: bool) -> usize {
        let mut definition = host_with_cutting_choice(410, 1);
        definition["types"] = Value::Object((0..types).map(|i| (format!("Box {i}"), json!({}))).collect());
        definition["nested"][0]["cut_host"] = json!(cut_host);
        let mut s = Session::new();
        crate::family::nested::take_validation_build_peak();
        run(&mut s, "family", json!({"name":"Box","definition":definition}));
        crate::family::nested::take_validation_build_peak()
    }
    let one = [builds(1, false), builds(1, true)];
    let many = [builds(128, false), builds(128, true)];
    println!("Actual host cut trials: 1 type {one:?} builds, 128 equivalent types {many:?} builds (off/on)");
    assert!(one[1] > one[0], "validation tried the active cutter on the host");
    assert_eq!(many[1] - many[0], one[1] - one[0], "equivalent host inputs run their cut trial once");
}

#[test]
fn a_label_only_checks_possible_cuts_when_the_catalog_gains_uncutting_types() {
    fn builds(types: usize) -> usize {
        let mut definition = host_with_cutting_choice(410, 1);
        definition["nested_instances"][0].as_object_mut().unwrap().remove("params");
        let mut spare = part("generic", "Spare", 5., 5., 5., false);
        spare["types"] = Value::Object((0..types).map(|i| (format!("Spare {i}"), json!({}))).collect());
        definition["nested"].as_array_mut().unwrap().push(json!({"name":"Spare","family":spare}));
        let mut s = Session::new();
        crate::family::nested::take_validation_build_peak();
        run(&mut s, "family", json!({"name":"Box","definition":definition}));
        crate::family::nested::take_validation_build_peak()
    }
    let one = builds(1);
    let many = builds(128);
    println!("Actual host cuts with a label alone: {one} builds with 1 uncutting type, {many} with 128");
    assert_eq!(one, many, "adding prevalidated alternatives that cannot cut adds no nested builds");
}

fn host_with_spare_types(spares: usize, default: Value, fixed_cut: bool, tool_x: i32) -> Value {
    let mut definition = host_with_cutting_choice(tool_x, 41);
    definition["nested_instances"][0].as_object_mut().unwrap().remove("params");
    let mut spare = definition["nested"][0]["family"].clone();
    spare["types"] = Value::Object((0..spares).map(|i| (format!("S{i:02}"), json!({}))).collect());
    definition["nested"].as_array_mut().unwrap().push(json!({"name":"Spare","cut_host":false,"family":spare}));
    definition["parameters"][0]["value"] = default;
    if fixed_cut {
        definition["nested_instances"].as_array_mut().unwrap().push(json!({"family":"Punch","type":"Cutting","at":[1800,410]}));
    }
    definition
}

#[test]
fn the_default_choice_does_not_change_the_cost_of_every_uncutting_alternative() {
    let mut one_spare = std::collections::BTreeMap::new();
    for (spares, fixed) in [(1, true), (24, false), (24, true)] {
        for selected in [choice("Spare", "S00"), choice("Punch", "Plain")] {
            let mut s = Session::new();
            let definition = host_with_spare_types(spares, selected.clone(), fixed, 1200);
            crate::family::nested::take_validation_build_peak();
            let result = s.execute("family", &json!({"name":"Box","definition":definition}));
            let builds = crate::family::nested::take_validation_build_peak();
            println!(
                "Default {selected}, {spares} uncutting types, fixed cutter {fixed}: {:?}, {builds} builds",
                result.as_ref().map(|_| ())
            );
            result.expect("either default is valid with the cutters outside the host");
            if fixed && spares == 1 {
                one_spare.insert(selected.to_string(), builds);
            } else if fixed {
                assert_eq!(one_spare.get(&selected.to_string()), Some(&builds), "an unrelated fixed cutter is not rebuilt per Spare type");
            }
            let id = run(&mut s, "component", json!({"family":"Box","type":"Standard","at":[0,0]}))["id"].as_u64().unwrap();
            let mesh = |m: &Model| {
                let Some(Element::Component(c)) = m.elements.get(id) else { panic!("expected component") };
                m.component_pieces(c).into_iter().flat_map(|p| p.tris).collect::<Vec<_>>()
            };
            let original = mesh(&s.model);
            assert_eq!(original.len(), 20172);
            assert!((crate::ifc_geometry_tests::volume(&original) - 55_136_800.).abs() < 0.1);
            for pick in [choice("Punch", "Plain"), choice("Punch", "Cutting"), choice("Spare", "S00")] {
                run(&mut s, "modify", json!({"id":id,"params":{"ToolType":pick}}));
                assert!(mesh(&s.model) == original, "the component retains the exact disjoint host mesh");
            }
        }
    }
}

#[test]
fn a_fixed_disjoint_cutter_does_not_hide_the_failure_of_an_overlapping_alternative() {
    let mut s = Session::new();
    let definition = host_with_spare_types(24, choice("Spare", "S00"), true, 410);
    let Err(error) = s.execute("family", &json!({"name":"Box","definition":definition})) else {
        panic!("the overlapping Punch:Cutting option must still be refused");
    };
    println!("Overlapping alternative with a fixed disjoint cutter: {error}");
    for name in ["ToolType", "Punch", "Cutting", "20172", "20000"] {
        assert!(error.contains(name), "{error}");
    }
}

fn with_watcher(spares: usize, placement: Option<(Value, bool)>, x: i32) -> Value {
    let mut definition = host_with_spare_types(spares, choice("Spare", "S00"), true, 1200);
    let mut watcher = definition["nested"][0]["family"].clone();
    watcher["category"] = json!("furniture");
    watcher["parameters"].as_array_mut().unwrap().push(json!({
        "name":"Selection", "kind":"familytype", "of":"generic", "value":choice("Spare","S00")
    }));
    watcher["nested"] = definition["nested"].clone();
    definition["nested"].as_array_mut().unwrap().push(json!({"name":"Watcher","cut_host":true,"family":watcher}));
    if let Some((visible, bound)) = placement {
        let params = if bound { json!({"Selection":"ToolType"}) } else { json!({}) };
        definition["nested_instances"].as_array_mut().unwrap().push(json!({
            "family":"Watcher","type":"Cutting","at":[x,410],"visible":visible,"params":params
        }));
    }
    definition
}

#[test]
fn hiding_a_bound_watcher_keeps_the_same_host_trials_and_mesh_as_an_absent_or_unbound_watcher() {
    let mut reference = None;
    for (count, placement) in [(1, None), (24, None), (24, Some((json!(0), false))), (24, Some((json!(0), true)))] {
        let mut s = Session::new();
        let definition = with_watcher(count, placement.clone(), 2400);
        crate::family::nested::take_validation_build_peak();
        let result = s.execute("family", &json!({"name":"Box","definition":definition}));
        let builds = crate::family::nested::take_validation_build_peak();
        println!("Hidden Watcher with {count} Spare types and {placement:?}: {:?}, {builds} builds", result.as_ref().map(|_| ()));
        result.expect("binding a hidden cutter cannot exhaust the host's triangle budget");
        let id = run(&mut s, "component", json!({"family":"Box","type":"Standard","at":[0,0]}))["id"].as_u64().unwrap();
        let Some(Element::Component(c)) = s.model.elements.get(id) else { panic!("expected component") };
        let mesh = s.model.component_pieces(c).into_iter().flat_map(|p| p.tris).collect::<Vec<_>>();
        assert_eq!(mesh.len(), 20172);
        assert!((crate::ifc_geometry_tests::volume(&mesh) - 55_136_800.).abs() < 0.1);
        let (expected_builds, expected_mesh) = reference.get_or_insert_with(|| (builds, mesh.clone()));
        assert_eq!(builds, *expected_builds);
        assert!(mesh == *expected_mesh);
    }
}

#[test]
fn a_visible_watcher_keeps_its_own_host_void_when_the_forwarded_family_choice_changes() {
    let mut reference = None;
    for count in [1, 24] {
        let mut s = Session::new();
        let definition = with_watcher(count, Some((json!(1), true)), 2400);
        crate::family::nested::take_validation_build_peak();
        let result = s.execute("family", &json!({"name":"Box","definition":definition}));
        let builds = crate::family::nested::take_validation_build_peak();
        println!("Visible Watcher with {count} Spare types: {:?}, {builds} builds", result.as_ref().map(|_| ()));
        result.expect("the visible watcher's disjoint void is unchanged");
        assert_eq!(builds, *reference.get_or_insert(builds));
    }
}

#[test]
fn a_watcher_can_be_shown_on_a_component_and_still_refuses_a_real_overlap_on_a_dense_form() {
    for cells in [1, 41] {
        let mut s = Session::new();
        let mut definition = with_watcher(1, Some((json!("ShowWatcher"), true)), 410);
        definition["parameters"].as_array_mut().unwrap().push(json!({"name":"ShowWatcher","kind":"yesno","instance":true,"value":false}));
        definition["forms"] = host_with_cutting_choice(1200, cells)["forms"].clone();
        run(&mut s, "family", json!({"name":"Box","definition":definition}));
        let id = run(&mut s, "component", json!({"family":"Box","type":"Standard","at":[0,0]}))["id"].as_u64().unwrap();
        let volume = |s: &Session| {
            let Some(Element::Component(c)) = s.model.elements.get(id) else { panic!("expected component") };
            s.model.component_pieces(c).iter().map(|p| crate::ifc_geometry_tests::volume(&p.tris)).sum::<f64>()
        };
        let before = volume(&s);
        assert!((before - 55_136_800.).abs() < 0.1);
        let saved = s.model.to_json().unwrap();
        let result = s.execute("modify", &json!({"id":id,"params":{"ShowWatcher":true}}));
        if cells == 1 {
            result.expect("showing the cutter opens the box");
            let cut = volume(&s);
            println!("Watcher switched on over 12 triangles: {before:.2} -> {cut:.2} mm3");
            assert!((before - cut - 131_200.).abs() < 0.1);
            run(&mut s, "modify", json!({"id":id,"params":{"ShowWatcher":false}}));
        } else {
            let e = result.unwrap_err();
            println!("Watcher switched on over 20172 triangles: {e}");
            assert!(e.contains("20172") && e.contains("20000"), "{e}");
            assert!(s.model.to_json().unwrap() == saved, "refusing an overlapping cutter must preserve the project");
        }
        assert!((volume(&s) - before).abs() < 0.1);
    }
}

#[test]
fn a_hidden_label_does_not_trial_cuts_until_one_host_type_shows_its_instance() {
    // All 24 Spare types can supply a cutter. A visible fixed instance forwards ToolType and
    // starts choice validation; a second placement actually selects a type using that same source.
    let mut definition = with_watcher(24, Some((json!(1), true)), 2400);
    definition["nested"][1]["cut_host"] = json!(true);
    for values in definition["nested"][1]["family"]["types"].as_object_mut().unwrap().values_mut() {
        values["Enabled"] = json!(true);
    }
    definition["parameters"].as_array_mut().unwrap().push(json!({"name":"ShowTool","kind":"yesno","value":false}));
    definition["nested_instances"][0]["visible"] = json!("ShowTool");
    definition["nested_instances"][0]["at"] = json!([410, 410]);
    let mut s = Session::new();
    let hidden = s.execute("family", &json!({"name":"Box","definition":definition}));
    println!("Hidden labelled cutter, 24 eligible alternatives: {:?}", hidden.as_ref().map(|_| ()));
    hidden.expect("the visible watcher's geometry stays disjoint with the other placement hidden");
    let before = s.model.to_json().unwrap();
    definition["types"]["Shown"] = json!({"ShowTool":true});
    let error = err(&mut s, "family", json!({"name":"Box","definition":definition}));
    println!("Shown labelled cutter on a dense host: {error}");
    for token in ["Shown", "ToolType", "Punch", "Cutting", "20172", "20000"] {
        assert!(error.contains(token), "{error}");
    }
    assert!(s.model.to_json().unwrap() == before);
}
