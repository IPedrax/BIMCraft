use super::*;

#[test]
fn an_alternative_checks_its_plan_symbol_on_the_authored_plane_before_placement() {
    use crate::family::{CENTER_LEFT_RIGHT, REF_LEVEL};
    let plane = "32000000-0000-4000-8000-000000000001";
    let mut marked = part("generic", "Round", 4.0, 4.0, 3.0, false);
    marked["parameters"] = json!([{"name":"Radius", "value":2}]);
    marked["symbols"] = json!([{"dot":{"centre":[0, 0], "radius":"Radius"}}]);
    let mut host = part("furniture", "Tilted", 40.0, 40.0, 4.0, false);
    host["name"] = json!("Tilting mount");
    host["ref_planes"] = json!([{"guid":plane, "name":"Support", "start":[0,0,0], "end":[100,0,0], "up":[0,1,0],
        "pivot":{"to":{"planes":[REF_LEVEL, CENTER_LEFT_RIGHT]}, "angle":45}}]);
    host["parameters"] = json!([{"name":"Part", "kind":"familytype", "of":"generic", "instance":true, "value":choice("Block","Plain")}]);
    host["nested"] = json!([{"name":"Block", "family":part("generic", "Plain", 4.0,4.0,3.0,false)},
        {"name":"Disc", "family":marked}]);
    host["nested_instances"] = json!([{"family":"Block", "type":"Plain", "host":{"plane":plane}, "label":"Part", "params":{"Radius":2}}]);
    let mut s = Session::new();
    run(&mut s, "family", host);
    let placement = json!({"family":"Tilting mount", "type":"Tilted", "at":[0,0], "params":{"Part":choice("Disc","Round")}});
    run(&mut s, "component", placement.clone());
    run(&mut s, "undo", json!({}));
    let guid = s.model.families["Tilting mount"].nested_instances[0].guid;
    let edit = json!({"name":"Tilting mount", "nested_instance":{"guid":guid,"params":{"Radius":0}}});
    let error = match s.execute("family", &edit) {
        Err(error) => error,
        Ok(_) => panic!("the family accepted its invisible invalid symbol until placement: {}", err(&mut s, "component", placement)),
    };
    assert!(error.contains("`Disc`'s type `Round`") && error.contains("dot has radius 0"), "{error}");
    run(&mut s, "component", placement);
}

#[test]
fn forwarding_no_choice_checks_the_childs_own_fallback_with_the_instance_bindings() {
    let safe = part("generic", "Normal", 4.0, 4.0, 4.0, false);
    let mut fallback = part("generic", "Short", 4.0, 4.0, 3.0, false);
    fallback["parameters"] = json!([{"name":"Rise", "value":2}]);
    fallback["forms"][0]["to"] = json!("Rise");
    let mut carrier = part("casework", "C", 20.0, 20.0, 2.0, false);
    carrier["parameters"] = json!([{"name":"Choice", "kind":"familytype", "of":"generic", "value":choice("Safe","Normal")},
        {"name":"Height", "value":2}]);
    carrier["nested"] = json!([{"name":"Safe", "family":safe}, {"name":"Short foot", "family":fallback}]);
    carrier["nested_instances"] = json!([{"family":"Short foot", "type":"Short", "label":"Choice", "params":{"Rise":"Height"}}]);
    let mut host = part("furniture", "H", 40.0, 40.0, 4.0, false);
    host["name"] = json!("Table with short foot");
    host["parameters"] = json!([{"name":"Foot", "kind":"familytype", "of":"generic", "instance":true, "value":choice("Safe","Normal")}]);
    host["nested"] = json!([{"name":"Safe", "family":safe}, {"name":"Carrier", "family":carrier}]);
    host["nested_instances"] = json!([{"family":"Carrier", "type":"C", "params":{"Choice":"Foot", "Height":2}}]);
    let placement = json!({"family":"Table with short foot", "type":"H", "at":[0,0], "params":{"Foot":null}});
    let mut s = Session::new();
    run(&mut s, "family", host);
    run(&mut s, "component", placement.clone());
    run(&mut s, "undo", json!({}));
    let guid = s.model.families["Table with short foot"].nested_instances[0].guid;
    let edit = json!({"name":"Table with short foot", "nested_instance":{"guid":guid,"params":{"Choice":"Foot", "Height":0}}});
    let error = err(&mut s, "family", edit);
    for detail in ["Foot", "`Short foot`'s type `Short`", "sweeps nothing"] {
        assert!(error.contains(detail), "{error}");
    }
    run(&mut s, "family", json!({"name":"Table with short foot", "parameter":{"name":"Foot","value":null}}));
    let table = &s.model.families["Table with short foot"];
    let values = table.values("H", &Default::default()).unwrap();
    assert!(values["Foot"].chosen().is_none());
    let pieces = table.pieces_at(&values, None).unwrap();
    // The table, the carrier and the short foot two levels down, which stands as high as the carrier: 2.
    assert_eq!(pieces.len(), 3);
    assert_eq!(pieces.iter().filter(|p| p.top == 2.0).count(), 2);
    run(&mut s, "component", placement);
}

#[test]
fn a_dependency_first_chain_of_choice_aliases_uses_the_resolved_base_parameter() {
    let mut s = cabinet_with_recessed_pull();
    let mut alias = "Handle".to_owned();
    for i in 1..=17 {
        let name = format!("Alias{i}");
        run(&mut s, "family", json!({"name":"Cabinet", "parameter":{"name":name, "kind":"familytype", "of":"generic", "formula":alias}}));
        alias = name;
    }
    let guid = s.model.families["Cabinet"].nested_instances[0].guid;
    run(&mut s, "family", json!({"name":"Cabinet", "nested_instance":{"guid":guid,"label":alias}}));
    assert_eq!(top(&mut s, "Small", json!({"Handle": choice("Pull", "Shallow")})), 808.0);
    let error = err(&mut s, "family", json!({"name":"Cabinet", "nested_instance":{"guid":guid,"params":{"Recess":10}}}));
    assert!(error.contains("parameter `Handle` picks `Pull`'s type `Shallow`"), "{error}");
}

#[test]
fn a_sole_forwarded_choice_checks_the_empty_symbol_before_an_instance_switch_can_reach_it() {
    let safe = part("generic", "Normal", 4.0, 4.0, 3.0, false);
    let carrier = json!({"category":"casework", "types":{"C":{}},
        "parameters":[{"name":"Choice","kind":"familytype","of":"generic","value":choice("Safe","Normal")}],
        "nested":[{"name":"Safe","family":safe}],
        "symbols":[{"text":{"at":[0,0],"height":10,"value":"{Choice}"}}]});
    let mut host = part("furniture", "H", 40.0, 40.0, 4.0, false);
    host["name"] = json!("Foot symbol carrier");
    host["parameters"] = json!([
        {"name":"ShowFoot","kind":"yesno","instance":true,"value":true},
        {"name":"Preferred","kind":"familytype","of":"generic","value":choice("Safe","Normal")},
        {"name":"Empty","kind":"familytype","of":"generic","value":null},
        {"name":"ActiveFoot","kind":"familytype","of":"generic","formula":"if(ShowFoot, Preferred, Empty)"}
    ]);
    host["nested"] = json!([{"name":"Safe","family":safe}, {"name":"Carrier","family":carrier}]);
    host["nested_instances"] = json!([{"family":"Carrier","type":"C"}]);
    let mut s = Session::new();
    run(&mut s, "family", host);
    let placement = |show| json!({"family":"Foot symbol carrier", "type":"H", "at":[0,0], "params":{"ShowFoot":show}});
    let guid = s.model.families["Foot symbol carrier"].nested_instances[0].guid;
    let edit = json!({"name":"Foot symbol carrier", "nested_instance":{"guid":guid,"params":{"Choice":"ActiveFoot"}}});
    let error = match s.execute("family", &edit) {
        Err(error) => error,
        Ok(_) => {
            run(&mut s, "component", placement(true));
            let failure = err(&mut s, "component", placement(false));
            panic!("one association accepted an empty symbol until ShowFoot was turned off: {failure}");
        }
    };
    assert!(error.contains("parameter `Preferred` passes no choice") && error.contains("its text is empty"), "{error}");
    assert!(s.model.families["Foot symbol carrier"].nested_instances[0].params.is_empty());
    run(&mut s, "component", placement(false));
}

fn host_with_choice_text(choices: Value) -> Value {
    let carrier = json!({"category":"casework","types":{"C":{}}, "nested":choices,
        "parameters":[{"name":"Choice","kind":"familytype","of":"generic","value":choice("Safe","Normal")},
                      {"name":"Alias","kind":"familytype","of":"generic","formula":"Choice"}],
        "symbols":[{"text":{"at":[0,0],"height":10,"value":format!("{}{{Alias}}{{Alias}}", "x".repeat(210))}}]});
    let mut host = part("furniture", "H", 40.0, 40.0, 4.0, false);
    host["name"] = json!("Named symbol host");
    host["parameters"] = json!([{"name":"Foot","kind":"familytype","of":"generic","instance":true,"value":choice("Safe","Normal")}]);
    host["nested"] = choices;
    host["nested"].as_array_mut().unwrap().push(json!({"name":"Carrier","family":carrier}));
    host["nested_instances"] = json!([{"family":"Carrier","type":"C"}]);
    host
}

#[test]
fn a_sole_forwarded_choice_checks_the_longest_name_in_visible_symbol_text() {
    let long = "Extended foot family";
    let medium = "界".repeat(12);
    let leaf = part("generic", "Normal", 4.0, 4.0, 3.0, false);
    let mut safe = leaf.clone();
    let unavailable = format!("Unselectable\n{}", "x".repeat(40));
    safe["types"][&unavailable] = json!({});
    let choices = json!([{"name":"Safe","family":safe}, {"name":medium,"family":leaf}, {"name":long,"family":leaf}]);
    let mut host = host_with_choice_text(choices);
    let mut s = Session::new();
    run(&mut s, "family", host.clone());
    let place = |name: &str| json!({"family":"Named symbol host","type":"H","at":[0,0],"params":{"Foot":choice(name,"Normal")}});
    let association = |s: &Session| {
        let guid = s.model.families["Named symbol host"].nested_instances[0].guid;
        json!({"name":"Named symbol host","nested_instance":{"guid":guid,"params":{"Choice":"Foot"}}})
    };
    let edit = association(&s);
    let error = match s.execute("family", &edit) {
        Err(error) => error,
        Ok(_) => {
            run(&mut s, "component", place(&medium));
            let failure = err(&mut s, "component", place(long));
            panic!("the long Family Type was accepted at authoring but failed at placement: {failure}");
        }
    };
    assert!(
        error.contains("parameter `Foot`") && error.contains(long) && error.contains("its text is longer than 256 characters"),
        "{error}"
    );
    assert!(s.model.families["Named symbol host"].nested_instances[0].params.is_empty());
    run(&mut s, "component", place(long));

    // Both shorter names can actually be forwarded and placed when the overlong option is absent.
    host["nested"].as_array_mut().unwrap().retain(|n| n["name"] != long);
    let mut short = Session::new();
    run(&mut short, "family", host);
    let edit = association(&short);
    run(&mut short, "family", edit);
    run(&mut short, "component", place("Safe"));
    run(&mut short, "component", place(&medium));
}

#[test]
fn a_sole_forwarded_choice_can_bind_and_place_with_an_unselectable_type_in_the_catalog() {
    let mut leaf = part("generic", "Normal", 4.0, 4.0, 3.0, false);
    let multiline = format!("Long\n{}", "x".repeat(40));
    leaf["types"][&multiline] = json!({});
    let mut s = Session::new();
    run(&mut s, "family", host_with_choice_text(json!([{"name":"Safe", "family":leaf}])));
    let place = |ty: &str| json!({"family":"Named symbol host","type":"H","at":[0,0],"params":{"Foot":choice("Safe", ty)}});
    run(&mut s, "component", place("Normal"));
    let error = err(&mut s, "component", place(&multiline));
    assert!(error.contains("names of up to 256 characters on one line"), "{error}");

    let guid = s.model.families["Named symbol host"].nested_instances[0].guid;
    run(&mut s, "family", json!({"name":"Named symbol host","nested_instance":{"guid":guid,"params":{"Choice":"Foot"}}}));
    run(&mut s, "component", place("Normal"));
    let error = err(&mut s, "component", place(&multiline));
    assert!(error.contains("names of up to 256 characters on one line"), "{error}");
}
