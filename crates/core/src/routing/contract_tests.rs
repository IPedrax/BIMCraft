//! The fitting contract (WP7), driven through commands: a family that keeps it is taken, one that breaks it is refused saying
//! what to fix, and a routing preference names only families that keep it.

use serde_json::{Value, json};

use crate::engine::Session;

fn run(s: &mut Session, id: &str, p: Value) -> Value {
    s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"))
}

fn fails(s: &mut Session, id: &str, p: Value) -> String {
    let before = s.model.clone();
    let e = s.execute(id, &p).expect_err(&format!("{id} {p} should be refused"));
    assert!(s.model == before, "a refused {id} changes nothing");
    e
}

/// A user's round duct elbow that keeps the contract: its inlet at −x facing −x, its outlet turning toward +y by `A`, both
/// `D` across, `R` from its origin along the way each faces.
fn elbow() -> Value {
    json!({
        "name": "My Elbow", "category": "ductfitting", "kind": "bend", "types": {"Standard": {}},
        "parameters": [
            {"name": "D", "instance": true, "value": 200},
            {"name": "A", "kind": "angle", "instance": true, "value": 90},
            {"name": "R", "formula": "D", "value": 200}
        ],
        "connectors": [
            {"kind": "duct", "size": "D", "at": ["-R", 0, 0], "direction": [-1, 0, 0]},
            {"kind": "duct", "size": "D", "at": ["R * cos(A)", "R * sin(A)", 0], "direction": ["cos(A)", "sin(A)", 0]}
        ],
        "routing": {"carrier": "duct", "part": "elbow", "angle": "A", "angle_range": [5, 90], "sizes": [["D"], ["D"]]}
    })
}

/// `elbow()` with `edit` done to it.
fn elbow_with(edit: impl FnOnce(&mut Value)) -> Value {
    let mut v = elbow();
    edit(&mut v);
    v
}

#[test]
fn a_fitting_family_keeps_the_connector_convention_or_is_refused_saying_how() {
    let mut s = Session::new();
    run(&mut s, "family", elbow());
    assert!(s.model.families["My Elbow"].routing.is_some(), "the contract is kept with the family");

    // A tee's branch faces +y: one facing −y is refused, naming the connector and the way it should face.
    let tee = json!({
        "name": "My Tee", "category": "ductfitting", "types": {"Standard": {}},
        "parameters": [{"name": "D", "instance": true, "value": 200}],
        "connectors": [
            {"kind": "duct", "size": "D", "at": [-200, 0, 0], "direction": [-1, 0, 0]},
            {"kind": "duct", "size": "D", "at": [200, 0, 0], "direction": [1, 0, 0]},
            {"kind": "duct", "size": "D", "at": [0, -200, 0], "direction": [0, -1, 0]}
        ],
        "routing": {"carrier": "duct", "part": "tee", "sizes": [["D"], ["D"], ["D"]]}
    });
    let e = fails(&mut s, "family", tee.clone());
    assert!(e.contains("connector 3 of a tee") && e.contains("+y"), "{e}");
    let mut good = tee;
    good["connectors"][2] = json!({"kind": "duct", "size": "D", "at": [0, 200, 0], "direction": [0, 1, 0]});
    run(&mut s, "family", good);

    // As many connectors as the part has.
    let e = fails(
        &mut s,
        "family",
        elbow_with(|v| {
            v["routing"]["part"] = json!("cross");
            v["kind"] = json!("cross");
        }),
    );
    assert!(e.contains("a cross has 4 connectors") && e.contains("2"), "{e}");
    let e = fails(&mut s, "family", elbow_with(|v| v["routing"]["part"] = json!("tee")));
    assert!(e.contains("kind is `bend`") && e.contains("`tee`"), "{e}");

    // Each size parameter drives its connector's size.
    let e = fails(&mut s, "family", elbow_with(|v| v["connectors"][1]["size"] = json!(200)));
    assert!(e.contains("connector 2") && e.contains("`D`"), "{e}");

    // The solver sets the sizes on each fitting: an instance parameter, not a type's.
    let e = fails(&mut s, "family", elbow_with(|v| v["parameters"][0]["instance"] = json!(false)));
    assert!(e.contains("`D`") && e.contains("instance"), "{e}");

    // A connector stands on the line out of the origin it faces along, so a fitting placed at a joint meets its runs.
    let e = fails(&mut s, "family", elbow_with(|v| v["connectors"][0]["at"] = json!(["-R", 50, 0])));
    assert!(e.contains("connector 1") && e.contains("origin"), "{e}");

    // A duct's fitting is a duct fitting, and its connectors are a duct's.
    let e = fails(&mut s, "family", elbow_with(|v| v["category"] = json!("pipefitting")));
    assert!(e.contains("duct fitting"), "{e}");
    let e = fails(&mut s, "family", elbow_with(|v| v["routing"]["carrier"] = json!("pipe")));
    assert!(e.contains("pipe fitting") && e.contains("ductfitting"), "{e}");

    // A tee has no angle to set; an elbow's angle is a parameter of its family.
    let e = fails(&mut s, "family", elbow_with(|v| v["routing"]["angle"] = json!("Bend")));
    assert!(e.contains("`Bend`"), "{e}");
    let e = fails(&mut s, "family", elbow_with(|v| v["routing"]["angle_range"] = json!([60, 30])));
    assert!(e.contains("angle"), "{e}");
}

#[test]
fn an_elbow_whose_connector_ignores_its_angle_is_refused() {
    let mut s = Session::new();
    let fixed = elbow_with(|v| {
        v["connectors"][1]["direction"] = json!([0, 1, 0]);
        v["connectors"][1]["at"] = json!([0, "R", 0]);
    });
    let e = fails(&mut s, "family", fixed);
    assert!(e.contains("connector 2 of an elbow should turn by `A`"), "{e}");
    assert!(e.contains("it turns 90°") && e.contains("make its direction depend on `A`"), "{e}");
}

#[test]
fn a_users_family_that_keeps_the_contract_is_chosen_like_a_built_in() {
    let mut s = Session::new();
    run(&mut s, "family", elbow());
    let routing = |elbow: &str| {
        json!({"category": "duct", "name": "Round", "routing": {
            "segments": [{"segment": "Galvanised Steel Round"}],
            "elbow": [{"family": elbow}]
        }})
    };
    run(&mut s, "type", routing("My Elbow"));
    let t = &s.model.types.runs["duct"]["Round"];
    assert_eq!(t.routing.as_ref().unwrap().elbow[0].family, "My Elbow");

    // A family with no contract, or one of another part, is no elbow.
    run(&mut s, "family", json!({"name": "Plain", "category": "ductfitting", "types": {"A": {}}}));
    let e = fails(&mut s, "type", routing("Plain"));
    assert!(e.contains("`Plain`") && e.contains("contract"), "{e}");
    run(
        &mut s,
        "family",
        elbow_with(|v| {
            v["name"] = json!("Bent Cap");
            v["kind"] = json!("cap");
            v["routing"] = json!({"carrier": "duct", "part": "cap", "sizes": [["D"]]});
            v["connectors"] = json!([{"kind": "duct", "size": "D", "at": ["-R", 0, 0], "direction": [-1, 0, 0]}]);
        }),
    );
    let e = fails(&mut s, "type", routing("Bent Cap"));
    assert!(e.contains("`Bent Cap`") && e.contains("cap") && e.contains("elbow"), "{e}");
}
