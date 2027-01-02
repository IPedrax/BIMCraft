//! Parts follow the build-up of their host in the project's last phase.

use serde_json::json;

use crate::engine::Session;
use crate::model::{Guid, Id};
use crate::parts::{BuildingPart, Source};
use crate::parts_tests::{historic, id_of, layers, made, part, run, shown};
use crate::phasing::{self, CREATED, DEMOLISHED, Status};
use crate::schedule::field_text;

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

    assert_eq!(field_text(&s.model, outer, DEMOLISHED).as_deref(), Some(phase.as_str()));
    assert_eq!(field_text(&s.model, core, DEMOLISHED), None);
    assert_eq!(field_text(&s.model, inner, CREATED).as_deref(), Some(phase.as_str()));
    assert_eq!(field_text(&s.model, core, CREATED).as_deref(), Some("Existing"));
    let at = s.model.phases.len() - 1;
    assert_eq!(phasing::status(&s.model, s.model.elements.get(outer).unwrap(), at), Some(Status::Demolished));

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
    assert_eq!(field_text(&s.model, outer, DEMOLISHED).as_deref(), Some(phase.as_str()));
    assert_eq!(phasing::status(&s.model, s.model.elements.get(outer).unwrap(), at + 1), None);
    assert_eq!(field_text(&s.model, inner, CREATED).as_deref(), Some(phase.as_str()));
    assert_eq!(phasing::status(&s.model, s.model.elements.get(inner).unwrap(), at + 1), Some(Status::Existing));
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

#[test]
fn floor_and_ceiling_schedules_follow_the_demolished_layer_even_after_a_replacement() {
    for kind in ["floor", "ceiling"] {
        let mut s = Session::new();
        let host = id_of(&run(&mut s, kind, json!({"boundary": [[0, 0], [3000, 0], [3000, 2000], [0, 2000]]})));
        let command = format!("{kind}_composition");
        let mut layers = json!([
            {"function": "finish", "thickness": 15, "guid": Guid::new()},
            {"function": "structure", "thickness": 150, "guid": Guid::new()}
        ]);
        run(&mut s, &command, json!({"id": host, "phase": "Existing", "layers": layers}));
        let [finish, core]: [Id; 2] = made(&run(&mut s, "create_parts", json!({"id": host}))).try_into().unwrap();
        layers[0]["demolished"] = json!(true);
        run(&mut s, &command, json!({"id": host, "phase": "Demolition", "layers": layers}));
        assert_eq!(field_text(&s.model, finish, DEMOLISHED).as_deref(), Some("Demolition"));
        assert_eq!(field_text(&s.model, core, DEMOLISHED), None);

        // Only the composition holds a phase. A schedule without a filter must still omit the lost finish.
        let schedule = |s: &mut Session, phase: &str, filter: Option<&str>| {
            let r = run(
                s,
                "schedule",
                json!({"name": "Survey", "category": "part", "fields": ["Id", "Phase Demolished"],
                "phase": phase, "phase_filter": filter}),
            );
            r["elements"].as_array().unwrap().iter().map(|e| e[0].as_u64().unwrap()).collect::<Vec<_>>()
        };
        assert_eq!(schedule(&mut s, "Demolition", None).len(), 2);
        assert_eq!(schedule(&mut s, "Demolition", Some("Show Complete")), [core]);
        assert_eq!(schedule(&mut s, "New Construction", None), [core]);
        layers[0] = json!({"function": "finish", "thickness": 15, "guid": Guid::new()});
        run(&mut s, &command, json!({"id": host, "phase": "New Construction", "layers": layers}));
        let replacement = made(&run(&mut s, "create_parts", json!({"id": host})))[0];
        run(&mut s, "phase", json!({"name": "Demolition", "rename": "Strip out"}));
        let back = crate::model::Model::from_json(&s.model.to_json().unwrap()).unwrap();
        assert_eq!(field_text(&back, finish, DEMOLISHED).as_deref(), Some("Strip out"));
        assert!(part(&back, finish).params.is_empty());
        assert_eq!(field_text(&back, replacement, DEMOLISHED), None);
        assert_eq!(field_text(&back, replacement, CREATED).as_deref(), Some("New Construction"));
        assert_eq!(schedule(&mut s, "New Construction", Some("Show New")), [replacement]);
        assert!(!schedule(&mut s, "Existing", None).contains(&replacement));
    }
}

#[test]
fn changing_a_layer_mark_respects_the_parts_own_dates_and_the_hosts_lifetime() {
    let (mut s, wall) = historic();
    let [finish, core, _] = crate::parts_tests::three(&mut s, wall);
    let mut layers = s.model.types.wall["Historic - 500mm"].layers.clone();
    layers[0].demolished = true;
    run(&mut s, "wall_composition", json!({"id": wall, "phase": "Demolition", "layers": layers}));
    run(&mut s, "modify", json!({"id": wall, "params": {"Phase Demolished": "New Construction"}}));
    assert_eq!(field_text(&s.model, finish, DEMOLISHED).as_deref(), Some("Demolition"));
    assert_eq!(field_text(&s.model, core, DEMOLISHED).as_deref(), Some("New Construction"));
    run(&mut s, "modify", json!({"id": finish, "params": {"Phase Demolished": "Existing"}}));
    assert_eq!(field_text(&s.model, finish, DEMOLISHED).as_deref(), Some("Existing"));
    run(&mut s, "modify", json!({"id": finish, "params": {"Phase Demolished": null}}));
    assert_eq!(field_text(&s.model, finish, DEMOLISHED).as_deref(), Some("Demolition"));

    // A copy made later must not be taken down before it was made.
    run(&mut s, "phase", json!({"now": "New Construction"}));
    let copy = made(&run(&mut s, "copy", json!({"ids": [wall], "by": [0, 5000]})))[0];
    let copied = s.model.parts_of(copy);
    assert_eq!(copied.len(), 3);
    for id in copied {
        assert_eq!(field_text(&s.model, id, DEMOLISHED), None);
    }
    run(&mut s, "modify", json!({"id": finish, "params": {"Phase Created": "New Construction"}}));
    assert_eq!(field_text(&s.model, finish, DEMOLISHED).as_deref(), Some("New Construction"));
    run(&mut s, "modify", json!({"id": finish, "params": {"Phase Created": null}}));
    layers[0].demolished = false;
    run(&mut s, "wall_composition", json!({"id": wall, "phase": "New Construction", "layers": layers}));
    assert_eq!(field_text(&s.model, finish, DEMOLISHED).as_deref(), Some("New Construction"));
}

#[test]
fn the_effective_snapshot_during_the_hosts_life_decides_demolition() {
    let (mut s, wall) = historic();
    let [finish, _, _] = crate::parts_tests::three(&mut s, wall);
    let mut layers = s.model.types.wall["Historic - 500mm"].layers.clone();
    layers[0].demolished = true;
    run(&mut s, "wall_composition", json!({"id": wall, "phase": "Demolition", "layers": layers}));
    run(&mut s, "modify", json!({"id": wall, "params": {"Phase Demolished": "New Construction"}}));
    run(&mut s, "phase", json!({"name": "Later"}));
    layers[0].demolished = false;
    run(&mut s, "wall_composition", json!({"id": wall, "phase": "Later", "layers": layers}));
    assert_eq!(field_text(&s.model, finish, DEMOLISHED).as_deref(), Some("Demolition"));

    // A file can contain a superseded snapshot. Only the last one in that phase applies.
    let Some(crate::model::Element::Wall(w)) = s.model_mut().elements.get_mut(wall) else { panic!("wall") };
    let mut corrected = w.compositions[0].clone();
    corrected.layers.remove(0);
    w.compositions.push(corrected);
    assert_eq!(field_text(&s.model, finish, DEMOLISHED).as_deref(), Some("New Construction"));
}

#[test]
fn a_new_finish_identical_to_the_old_one_keeps_its_date_through_later_edits() {
    let (mut s, wall) = historic();
    let [finish, core, inner] = crate::parts_tests::three(&mut s, wall);
    let mut layers = s.model.types.wall["Historic - 500mm"].layers.clone();
    layers[0].new = true;
    run(&mut s, "wall_composition", json!({"id": wall, "phase": "New Construction", "layers": layers}));
    assert_eq!(field_text(&s.model, finish, CREATED).as_deref(), Some("New Construction"));
    for id in [core, inner] {
        assert_eq!(field_text(&s.model, id, CREATED).as_deref(), Some("Existing"));
    }
    run(&mut s, "phase", json!({"name": "Repair"}));
    layers[0].new = false;
    layers[2].demolished = true;
    run(&mut s, "wall_composition", json!({"id": wall, "phase": "Repair", "layers": layers}));
    assert_eq!(field_text(&s.model, finish, CREATED).as_deref(), Some("New Construction"));
    run(&mut s, "modify", json!({"id": finish, "params": {"Phase Created": "Demolition"}}));
    assert_eq!(field_text(&s.model, finish, CREATED).as_deref(), Some("Demolition"));
    run(&mut s, "modify", json!({"id": finish, "params": {"Phase Created": null, "Phase Demolished": "Demolition"}}));
    assert_eq!(field_text(&s.model, finish, CREATED).as_deref(), Some("Existing"));
    run(&mut s, "modify", json!({"id": finish, "params": {"Phase Demolished": null}}));
    assert_eq!(field_text(&s.model, finish, CREATED).as_deref(), Some("New Construction"));
    layers[0].demolished = true;
    run(&mut s, "wall_composition", json!({"id": wall, "phase": "Repair", "layers": layers}));
    assert_eq!(field_text(&s.model, finish, CREATED).as_deref(), Some("New Construction"));
    assert_eq!(field_text(&s.model, finish, DEMOLISHED).as_deref(), Some("Repair"));
}

#[test]
fn offset_and_grid_edits_keep_the_original_phase_of_a_new_finish() {
    for (kind, setting) in [("floor", "top_offset"), ("ceiling", "bottom_offset"), ("ceiling", "grid")] {
        let mut s = Session::new();
        let host = id_of(&run(&mut s, kind, json!({"boundary": [[0, 0], [3000, 0], [3000, 2000], [0, 2000]]})));
        let command = format!("{kind}_composition");
        let layers = json!([
            {"function": "finish", "thickness": 15, "guid": Guid::new(), "new": true},
            {"function": "structure", "thickness": 150, "guid": Guid::new()}
        ]);
        run(&mut s, &command, json!({"id": host, "phase": "New Construction", "layers": layers}));
        let finish = made(&run(&mut s, "create_parts", json!({"id": host})))[0];
        run(&mut s, &command, json!({"id": host, "phase": "New Construction", (setting): 60}));
        let marked = run(&mut s, &command, json!({"id": host, "phase": "New Construction"}));
        assert_eq!(marked["layers"][0]["new"], true);
        run(&mut s, "phase", json!({"name": "Later"}));
        run(&mut s, &command, json!({"id": host, "phase": "Later", (setting): 75}));
        assert_eq!(field_text(&s.model, finish, CREATED).as_deref(), Some("New Construction"));
    }
}

#[test]
fn inserting_identical_plaster_keeps_both_original_parts_existing() {
    use crate::model::LayerStatus::{Existing, New};
    let (mut s, wall) = historic();
    let existing = crate::parts_tests::three(&mut s, wall);
    let mut layers = s.model.types.wall["Historic - 500mm"].layers.clone();
    let added = Guid::new();
    layers.insert(0, crate::model::Layer { id: 0, guid: added, ..layers[0].clone() });
    run(&mut s, "wall_composition", json!({"id": wall, "phase": "New Construction", "layers": layers}));
    let [finish]: [Id; 1] = made(&run(&mut s, "create_parts", json!({"id": wall}))).try_into().unwrap();
    assert_eq!(part(&s.model, finish).source, Source::Layer(added));
    let statuses = s.model.wall_layer_statuses_at(s.model.wall(wall).unwrap(), Some("New Construction"));
    assert_eq!(statuses, [New, Existing, Existing, Existing]);
    assert_eq!(field_text(&s.model, finish, CREATED).as_deref(), Some("New Construction"));
    for id in existing {
        assert_eq!(field_text(&s.model, id, CREATED).as_deref(), Some("Existing"));
    }
}
