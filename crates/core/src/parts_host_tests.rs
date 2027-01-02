//! Parts of components with nested voids and eligibility of structural members with finishes.

use serde_json::json;

use crate::engine::Session;
use crate::parts::Source;
use crate::parts_tests::{fails, id_of, made, part, run};

#[test]
fn a_component_part_follows_its_nested_familys_host_cut() {
    let mut s = Session::new();
    run(
        &mut s,
        "family",
        json!({"name": "Panel", "definition": {"category": "generic", "types": {"A": {}},
            "forms": [{"profile": [[0, 0], [1000, 0], [1000, 1000], [0, 1000]], "to": 100}],
            "nested": [{"name": "Cutter", "family": {"types": {"V": {}}, "forms": [{
                "profile": [[400, 400], [600, 400], [600, 600], [400, 600]],
                "from": -10, "to": 110, "void": true, "cuts": "host"
            }]}}],
            "nested_instances": [{"family": "Cutter", "type": "V"}]
        }}),
    );
    let component = id_of(&run(&mut s, "component", json!({"family": "Panel", "at": [0, 0]})));
    let ids = made(&run(&mut s, "create_parts", json!({"id": component})));
    let [id] = ids.as_slice() else { panic!("expected one part, got {ids:?}") };

    let whole = 1000.0 * 1000.0 * 100.0;
    let hole = 200.0 * 200.0 * 100.0;
    for (enabled, expected) in [(false, whole), (true, whole - hole), (false, whole)] {
        run(&mut s, "family", json!({"name": "Panel", "nest": {"name": "Cutter", "cut_host": enabled}}));
        assert_eq!(s.model.parts_of(component), [*id]);
        let p = part(&s.model, *id);
        assert_eq!(p.source, Source::Whole);
        let (area, volume) = s.model.part_quantities(p).unwrap();
        assert_eq!(area, None);
        assert!((volume - expected).abs() < 1.0, "cut_host={enabled}: expected {expected} mm³, got {volume} mm³");
    }
}

#[test]
fn a_structural_column_with_member_finishes_has_no_parts() {
    let mut s = Session::new();
    let column = id_of(&run(&mut s, "structural_column", json!({"at": [0, 0], "level": "Level 1", "height": 3000})));
    let finished = run(
        &mut s,
        "member_composition",
        json!({"id": column, "phase": "New Construction", "side": "right", "layers": [{"material": "Plaster", "thickness": 20}]}),
    );
    assert_eq!(finished["sides"]["right"][0]["thickness"], json!(20.0));
    assert!(!s.model.member_bands(column, Some("New Construction")).is_empty());

    let error = fails(&mut s, "create_parts", json!({"id": column}));
    assert!(error.contains(&format!("structuralcolumn {column} has no parts")), "{error}");
    assert!(s.model.parts_of(column).is_empty());
}
