//! Parts follow the build-up of their host in the project's last phase.

use serde_json::json;

use crate::engine::Session;
use crate::model::{Guid, Id};
use crate::parts::{BuildingPart, Source};
use crate::parts_tests::{historic, id_of, layers, made, part, run, shown};

#[track_caller]
fn check_layer(s: &mut Session, host: Id, id: Id, expected: (Guid, usize, &str, f64, f64, f64)) {
    let (guid, index, material, thickness, area, volume) = expected;
    assert_eq!(*part(&s.model, id), BuildingPart::new(s.model.guid(host), Source::Layer(guid)));
    let row = shown(s, id);
    assert!(row.get("conflict").is_none(), "{row}");
    assert_eq!(row["layer"], index);
    assert_eq!(row["material"], material);
    assert_eq!(row["thickness"], thickness);
    assert_eq!(row["area_m2"], area);
    assert_eq!(row["volume_m3"], volume);
}

#[test]
fn wall_parts_follow_the_layer_survey_through_demolition() {
    let (mut s, wall) = historic();
    let guids = layers(&s.model, "Historic - 500mm");
    let (plaster, masonry, lining) = (guids[0], guids[1], Guid::new());
    let phase = s.model.phases.last().unwrap().clone();
    run(&mut s, "material", json!({"name": "Cork Lining", "color": "#ad835d"}));
    run(
        &mut s,
        "wall_composition",
        json!({"id": wall, "phase": phase, "layers": [
            {"function": "finish", "material": "Lime Plaster", "thickness": 20, "guid": plaster, "demolished": true},
            {"function": "structure", "material": "Rubble Masonry", "thickness": 460, "guid": masonry},
            {"function": "finish", "material": "Cork Lining", "thickness": 50, "guid": lining},
        ]}),
    );
    let [outer, core, inner]: [Id; 3] = made(&run(&mut s, "create_parts", json!({"id": wall}))).try_into().unwrap();
    check_layer(&mut s, wall, outer, (plaster, 1, "Lime Plaster", 20.0, 12.0, 0.24));
    check_layer(&mut s, wall, core, (masonry, 2, "Rubble Masonry", 460.0, 12.0, 5.52));
    check_layer(&mut s, wall, inner, (lining, 3, "Cork Lining", 50.0, 12.0, 0.6));

    // The survey holds the plaster at its drawn thickness in this phase. The takeoff counts the material standing.
    let drawn = crate::parts_quantity_tests::drawn(&s.model, wall);
    assert!((drawn[&0] - 0.24).abs() < 1e-8, "{drawn:?}");
    let takeoff = run(&mut s, "takeoff", json!({"category": "wall"}));
    let materials: Vec<_> = takeoff["rows"].as_array().unwrap().iter().map(|row| row["material"].as_str().unwrap()).collect();
    assert_eq!(materials, ["Cork Lining", "Rubble Masonry"]);

    // Adding a phase changes wall thickness without editing the wall. A warm index must match a fresh one.
    let before = s.model.wall_index();
    run(&mut s, "phase", json!({"name": "Completed Survey"}));
    let after = s.model.wall_index();
    assert!(!before.same(&after) && after.same(&crate::walls::Index::new(&s.model)));
    let row = shown(&mut s, outer);
    assert!(row["conflict"].is_string() && row.get("volume_m3").is_none(), "{row}");
    check_layer(&mut s, wall, core, (masonry, 1, "Rubble Masonry", 460.0, 12.0, 5.52));

    // The lining now occupies the shared type's structure index. A shallow niche reduces only the lining's room face.
    crate::parts_quantity_tests::niche(&mut s, 10.0);
    let face = json!({"face": {"element": wall, "face": "interior"}});
    run(&mut s, "component", json!({"family": "Niche", "host": face, "at": [2000, 0, 1500]}));
    check_layer(&mut s, wall, inner, (lining, 2, "Cork Lining", 50.0, 11.75, 0.5975));
}

#[test]
fn ceiling_parts_follow_the_layer_order_and_underside_of_the_last_phase() {
    let mut s = Session::new();
    for (name, color) in [("Ceiling Lath", "#ab8c58"), ("Backing Board", "#998877"), ("Acoustic Lining", "#ddddee")] {
        run(&mut s, "material", json!({"name": name, "color": color}));
    }
    run(
        &mut s,
        "type",
        json!({"category": "ceiling", "name": "Lath Ceiling", "layers": [
            {"function": "structure", "material": "Ceiling Lath", "thickness": 25},
        ]}),
    );
    let boundary = json!([[0, 0], [3000, 0], [3000, 2000], [0, 2000]]);
    let ceiling = id_of(&run(&mut s, "ceiling", json!({"boundary": boundary, "type": "Lath Ceiling", "offset": 2400})));
    let core = made(&run(&mut s, "create_parts", json!({"id": ceiling})))[0];
    let lath = s.model.types.ceiling["Lath Ceiling"].layers[0].guid;
    let (board, lining) = (Guid::new(), Guid::new());
    let phase = s.model.phases.last().unwrap().clone();
    run(
        &mut s,
        "ceiling_composition",
        json!({"id": ceiling, "phase": phase, "bottom_offset": 2370, "layers": [
            {"function": "finish", "material": "Backing Board", "thickness": 10, "guid": board},
            {"function": "structure", "material": "Ceiling Lath", "thickness": 25, "guid": lath},
            {"function": "finish", "material": "Acoustic Lining", "thickness": 30, "guid": lining},
        ]}),
    );
    let whole = BuildingPart::new(s.model.guid(ceiling), Source::Whole);
    assert_eq!(s.model.part_thickness(&whole), Some(65.0));
    let [top, bottom]: [Id; 2] = made(&run(&mut s, "create_parts", json!({"id": ceiling}))).try_into().unwrap();
    check_layer(&mut s, ceiling, top, (board, 1, "Backing Board", 10.0, 6.0, 0.06));
    check_layer(&mut s, ceiling, core, (lath, 2, "Ceiling Lath", 25.0, 6.0, 0.15));
    check_layer(&mut s, ceiling, bottom, (lining, 3, "Acoustic Lining", 30.0, 6.0, 0.18));

    for (id, (want_low, want_high)) in [(top, (2425.0, 2435.0)), (core, (2400.0, 2425.0)), (bottom, (2370.0, 2400.0))] {
        let mesh = s.model.part_solid(part(&s.model, id)).unwrap();
        let (low, high) = mesh
            .iter()
            .flatten()
            .flatten()
            .map(|p| p[2])
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(low, high), z| (low.min(z), high.max(z)));
        assert!((low - want_low).abs() < 1e-6 && (high - want_high).abs() < 1e-6, "part {id} spans {low}–{high} mm");
    }
}
