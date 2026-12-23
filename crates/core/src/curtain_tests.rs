//! Curtain walls, through the commands every front end drives.

use serde_json::{Value, json};

use crate::engine::Session;
use crate::model::{FORMAT, Model};

fn run(s: &mut Session, id: &str, p: Value) -> Value {
    s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"))
}

fn fails(s: &mut Session, id: &str, p: Value) -> String {
    let before = s.model.clone();
    let e = s.execute(id, &p).expect_err(&format!("{id} {p} should fail"));
    assert_eq!(*s.model, *before, "a refused {id} changes nothing");
    e
}

fn session() -> Session {
    Session::new()
}

#[test]
fn a_new_project_has_the_generic_panels_and_a_rectangular_mullion() {
    let s = session();
    assert_eq!(s.model.type_names("curtainpanel"), ["Glazed", "Spandrel"]);
    assert_eq!(s.model.type_names("curtain panel"), ["Glazed", "Spandrel"]);
    assert_eq!(s.model.type_names("mullion"), ["50 x 150"]);
    assert_eq!(s.model.default_type("curtainpanel"), Some("Glazed"));
    assert_eq!(s.model.default_type("mullion"), Some("50 x 150"));
    let m = &s.model.types;
    assert_eq!(m.curtain_panel["Glazed"].material, "Glass");
    assert_eq!(m.mullion["50 x 150"].width(), 50.0);
    assert_eq!(m.mullion["50 x 150"].depth(), 150.0);
    assert_eq!(m.mullion["50 x 150"].offset_y, 50.0, "the panels sit toward its back");
}

#[test]
fn panel_types_take_thickness_material_and_offset() {
    let mut s = session();
    let out =
        run(&mut s, "type", json!({"category": "curtain panel", "name": "Tinted", "thickness": 30, "material": "Glass", "offset": 25}));
    assert_eq!(out["type"], json!({"thickness": 30.0, "material": "Glass", "offset": 25.0}));
    // What isn't given stays as it was.
    let out = run(&mut s, "type", json!({"category": "curtainpanel", "name": "Tinted", "offset": -10}));
    assert_eq!(out["type"], json!({"thickness": 30.0, "material": "Glass", "offset": -10.0}));
    assert!(fails(&mut s, "type", json!({"category": "curtainpanel", "name": "New"})).contains("thickness"));
}

#[test]
fn mullion_types_take_width_depth_offsets_and_material() {
    let mut s = session();
    let out = run(
        &mut s,
        "type",
        json!({"category": "mullion", "name": "Deep", "width": 60, "depth": 200, "offset_x": 5, "offset_y": -20, "material": "Metal"}),
    );
    assert_eq!(
        out["type"],
        json!({"profile": {"kind": "rectangular", "width": 60.0, "depth": 200.0}, "offset_x": 5.0, "offset_y": -20.0, "material": "Metal"})
    );
    let out = run(&mut s, "type", json!({"category": "mullion", "name": "Deep", "width": 70}));
    assert_eq!(out["type"]["profile"]["width"], 70.0);
    assert_eq!(out["type"]["profile"]["depth"], 200.0);
    assert_eq!(out["type"]["offset_y"], -20.0);
    assert!(fails(&mut s, "type", json!({"category": "mullion", "name": "New", "width": 60})).contains("depth"));
}

#[test]
fn bad_panel_and_mullion_types_are_refused_saying_what_to_fix() {
    let mut s = session();
    for (p, says) in [
        (json!({"category": "curtainpanel", "name": "X", "thickness": 0}), "thickness"),
        (json!({"category": "curtainpanel", "name": "X", "thickness": -5}), "thickness"),
        (json!({"category": "curtainpanel", "name": "X", "thickness": 1e300}), "thickness"),
        (json!({"category": "curtainpanel", "name": "X", "thickness": 20, "offset": 1e300}), "offset"),
        (json!({"category": "curtainpanel", "name": "X", "thickness": 20, "material": "Nothing"}), "material"),
        (json!({"category": "mullion", "name": "X", "width": 0, "depth": 100}), "width"),
        (json!({"category": "mullion", "name": "X", "width": 50, "depth": -1}), "depth"),
        (json!({"category": "mullion", "name": "X", "width": 50, "depth": 100, "offset_x": 1e300}), "offset"),
        (json!({"category": "mullion", "name": "X", "width": 50, "depth": 100, "material": "Nothing"}), "material"),
    ] {
        let e = fails(&mut s, "type", p.clone());
        assert!(e.contains(says), "{p}: {e}");
    }
}

#[test]
fn panel_and_mullion_types_are_library_entries() {
    let mut s = session();
    run(&mut s, "type", json!({"category": "mullion", "name": "Deep", "width": 60, "depth": 200}));
    let kind = crate::library::Kind::Type("mullion".into());
    assert!(s.model.library.guid(&kind, "Deep").is_some(), "a new type has a GUID");
    run(&mut s, "rename_type", json!({"category": "mullion", "type": "Deep", "name": "Deeper"}));
    assert_eq!(s.model.type_names("mullion"), ["50 x 150", "Deeper"]);
    run(&mut s, "delete_type", json!({"category": "mullion", "type": "Deeper"}));
    assert!(
        fails(&mut s, "delete_type", json!({"category": "mullion", "type": "50 x 150"})).contains("used"),
        "by the starter curtain wall"
    );
    run(&mut s, "delete_type", json!({"category": "curtainpanel", "type": "Spandrel"}));
    assert_eq!(s.model.type_names("curtainpanel"), ["Glazed"]);
}

#[test]
fn a_panel_or_mullion_type_counts_as_a_use_of_its_material() {
    let mut s = session();
    run(&mut s, "material", json!({"name": "Bronze", "color": [120, 90, 60]}));
    run(&mut s, "type", json!({"category": "mullion", "name": "Bronze", "width": 60, "depth": 200, "material": "Bronze"}));
    let uses = s.model.library_uses();
    assert_eq!(uses.get(&(crate::library::Kind::Material, "Bronze".to_string())), Some(&1));
}

#[test]
fn they_go_through_a_file_and_an_older_file_gets_the_starter_set() {
    let mut s = session();
    run(&mut s, "type", json!({"category": "mullion", "name": "Deep", "width": 60, "depth": 200, "offset_x": 5}));
    let text = s.model.to_json().unwrap();
    let (back, left_out) = Model::read(&text).unwrap();
    assert!(left_out.is_empty(), "{left_out:?}");
    assert_eq!(back.types.mullion["Deep"].offset_x, 5.0);
    assert_eq!(back.format, FORMAT);

    let mut old: Value = serde_json::from_str(&text).unwrap();
    old["format"] = json!(16);
    let types = old["types"].as_object_mut().unwrap();
    types.remove("curtain_panel");
    types.remove("mullion");
    let (back, _) = Model::read(&old.to_string()).unwrap();
    assert_eq!(back.format, FORMAT);
    assert_eq!(back.type_names("curtainpanel"), ["Glazed", "Spandrel"]);
    assert_eq!(back.type_names("mullion"), ["50 x 150"]);
    assert!(back.library.guid(&crate::library::Kind::Type("mullion".into()), "50 x 150").is_some());
}

// ---------- the layout ----------

use crate::curtain::{self, Fit, Justify, Layout, PartKind};
use crate::model::{Element, Location, Wall};

/// A curtain wall type of the given grid, a panel in every cell and the starter mullion on every edge unless `extra` says.
fn grid(s: &mut Session, name: &str, columns: &[f64], rows: &[f64], extra: Value) {
    let mut curtain = json!({"columns": {"segments": columns}, "rows": {"segments": rows}});
    if let Value::Object(more) = extra {
        for (k, v) in more {
            curtain[k] = v;
        }
    }
    run(s, "type", json!({"category": "wall", "name": name, "curtain": curtain}));
}

/// A curtain wall `length` long along x, `height` tall.
fn wall(s: &mut Session, name: &str, length: f64, height: f64) -> u64 {
    run(s, "wall", json!({"points": [[0, 0], [length, 0]], "type": name, "height": height}))["ids"][0].as_u64().unwrap()
}

fn wall_of(s: &Session, id: u64) -> &Wall {
    let Some(Element::Wall(w)) = s.model.elements.get(id) else { panic!("no wall {id}") };
    w
}

fn layout_of(s: &Session, id: u64) -> Layout {
    curtain::layout(&s.model, wall_of(s, id))
}

fn built(s: &mut Session, name: &str, length: f64, height: f64) -> Layout {
    let id = wall(s, name, length, height);
    layout_of(s, id)
}

/// Each panel's extent along the wall, in order.
fn panels_along(l: &Layout) -> Vec<(f64, f64)> {
    let mut out: Vec<(f64, f64)> =
        l.parts.iter().filter(|p| l.shapes[p.shape as usize].kind == PartKind::Panel).map(|p| l.along(p)).collect();
    out.sort_by(|a, b| a.0.total_cmp(&b.0));
    out.dedup();
    out
}

fn count(l: &Layout, kind: PartKind) -> usize {
    l.parts.iter().filter(|p| l.shapes[p.shape as usize].kind == kind).count()
}

fn lines(d: &curtain::Direction, length: f64) -> Vec<f64> {
    let spans = curtain::divide(d, length);
    spans.iter().skip(1).map(|s| s.from).collect()
}

#[test]
fn a_pattern_repeats_from_where_its_justified() {
    let at = |justify| curtain::Direction { segments: vec![900.0, 650.0], fit: Fit::Flexible, justify, offsets: Vec::new() };
    assert_eq!(lines(&at(Justify::Start), 3000.0), [900.0, 1550.0, 2450.0]);
    assert_eq!(lines(&at(Justify::End), 3000.0), [800.0, 1450.0, 2350.0]);
    // Whole modules in the middle, what's over shared by the two ends.
    assert_eq!(lines(&at(Justify::Centre), 3000.0), [75.0, 725.0, 1625.0, 2275.0]);
    // A line through the middle.
    assert!(lines(&at(Justify::CentreLine), 3000.0).contains(&1500.0));
    let spans = curtain::divide(&at(Justify::Start), 3000.0);
    assert_eq!(spans.iter().map(|s| s.seg).collect::<Vec<_>>(), [0, 1, 0, 1]);
    assert_eq!(spans.iter().map(|s| s.whole).collect::<Vec<_>>(), [true, true, true, false]);
    // A wall of whole segments has no leftover, nor a sliver of rounding.
    let spans = curtain::divide(&at(Justify::Start), 3100.0);
    assert_eq!(spans.len(), 4);
    assert!(spans.iter().all(|s| s.whole));
}

#[test]
fn a_curtain_walls_thickness_comes_from_what_it_is_made_of() {
    let mut s = session();
    grid(&mut s, "CW", &[1000.0], &[1500.0], json!({}));
    assert_eq!(s.model.types.wall["CW"].thickness, 150.0, "the mullion is the deepest");
    // Moved out, the panel reaches past the mullion on one side only.
    run(&mut s, "type", json!({"category": "curtainpanel", "name": "Glazed", "offset": 200}));
    assert_eq!(s.model.types.wall["CW"].thickness, 212.0 + 25.0);
    // Without mullions, the panel alone.
    grid(&mut s, "Bare", &[1000.0], &[1500.0], json!({"mullion": null}));
    assert_eq!(s.model.types.wall["Bare"].thickness, 24.0);
    assert!(fails(&mut s, "type", json!({"category": "wall", "name": "CW", "thickness": 300})).contains("worked out"));
}

#[test]
fn a_grid_of_cells_has_a_panel_in_each_and_a_mullion_on_each_edge() {
    let mut s = session();
    grid(&mut s, "CW", &[1000.0], &[1500.0], json!({}));
    let l = built(&mut s, "CW", 3000.0, 3000.0);
    assert_eq!((l.columns.len(), l.rows.len()), (3, 2));
    assert_eq!(count(&l, PartKind::Panel), 6);
    assert_eq!(count(&l, PartKind::Mullion), 4 * 2 + 3 * 3);
    assert!(l.malformed.is_empty());
}

#[test]
fn mullions_cut_panels_and_without_one_panels_run_gapless() {
    let mut s = session();
    grid(&mut s, "CW", &[1000.0], &[3000.0], json!({}));
    let l = built(&mut s, "CW", 2000.0, 3000.0);
    // The border stands inside the wall, 50 wide; the mullion between is 25 either way of its line.
    assert_eq!(panels_along(&l), [(50.0, 975.0), (1025.0, 1950.0)]);

    grid(&mut s, "Bare", &[1000.0], &[3000.0], json!({"mullion": null}));
    let l = built(&mut s, "Bare", 2000.0, 3000.0);
    assert_eq!(panels_along(&l), [(0.0, 1000.0), (1000.0, 2000.0)]);
    assert_eq!(count(&l, PartKind::Mullion), 0);
}

#[test]
fn a_panel_clear_of_a_mullions_depth_isnt_cut() {
    let mut s = session();
    run(&mut s, "type", json!({"category": "curtainpanel", "name": "Glazed", "offset": 200}));
    grid(&mut s, "CW", &[1000.0], &[3000.0], json!({}));
    let l = built(&mut s, "CW", 2000.0, 3000.0);
    assert_eq!(panels_along(&l), [(0.0, 1000.0), (1000.0, 2000.0)], "in front of the mullions: structural glazing");
}

#[test]
fn each_cell_and_edge_of_the_pattern_has_its_own_type_or_none() {
    let mut s = session();
    let pick = json!({"type": "50 x 150"});
    grid(
        &mut s,
        "CW",
        &[1000.0, 500.0],
        &[1000.0, 2000.0],
        json!({
            "panels": [["Spandrel", null], ["Glazed", "Glazed"]],
            "vertical": [[null, pick], [pick, null]],
            "horizontal": [[pick, null], [null, pick]],
            "borders": {"left": null, "right": null, "bottom": null, "top": null},
        }),
    );
    let l = built(&mut s, "CW", 1500.0, 3000.0);
    assert_eq!(count(&l, PartKind::Panel), 3, "one cell left empty");
    let names: Vec<&str> = l.shapes.iter().filter(|x| x.kind == PartKind::Panel).map(|x| x.type_name.as_str()).collect();
    assert!(names.contains(&"Spandrel") && names.contains(&"Glazed"));
    assert_eq!(count(&l, PartKind::Mullion), 2, "the vertical in the bottom row, the horizontal in the second column");
}

#[test]
fn identical_parts_share_one_shape() {
    let mut s = session();
    grid(&mut s, "CW", &[1000.0], &[1000.0], json!({}));
    let l = built(&mut s, "CW", 100_000.0, 10_000.0);
    assert_eq!(l.columns.len() * l.rows.len(), 1000);
    assert_eq!(count(&l, PartKind::Panel), 1000);
    assert!(l.shapes.len() <= 16, "{} shapes for {} parts", l.shapes.len(), l.parts.len());
    assert!(l.parts.len() > 3000);
}

#[test]
fn a_last_segment_too_small_never_draws_a_panel() {
    let mut s = session();
    grid(&mut s, "CW", &[1000.0], &[3000.0], json!({}));
    // 10 over: the mullions would overlap, so only the border is left, and no panel.
    let l = built(&mut s, "CW", 3010.0, 3000.0);
    assert_eq!(panels_along(&l).len(), 3);
    assert_eq!(l.malformed.len(), 1);
    assert_eq!(count(&l, PartKind::Mullion), 4 + 2 * 3, "the last line's mullion is gone, and the sliver's top and bottom");
    // 100 over: the two stand side by side, 25 clear, still no panel.
    let l = built(&mut s, "CW", 3100.0, 3000.0);
    assert_eq!(panels_along(&l).len(), 3);
    assert_eq!(l.malformed.len(), 1);
    assert_eq!(count(&l, PartKind::Mullion), 5 + 2 * 4);
    // 200 over: the gap holds a panel at last.
    let l = built(&mut s, "CW", 3200.0, 3000.0);
    assert_eq!(panels_along(&l).len(), 4);
    assert!(l.malformed.is_empty());
}

#[test]
fn removing_the_last_interior_grid_keeps_the_walls_length() {
    let mut s = session();
    grid(&mut s, "CW", &[1000.0], &[3000.0], json!({}));
    let id = wall(&mut s, "CW", 3100.0, 3000.0);
    run(&mut s, "modify", json!({"id": id, "curtain": {"absorb_columns": true}}));
    let l = layout_of(&s, id);
    assert!(l.malformed.is_empty());
    assert_eq!(panels_along(&l).last(), Some(&(2025.0, 3050.0)));
    assert_eq!(wall_of(&s, id).end.0, 3100.0);
    // It only takes hold while the segment is too small.
    run(&mut s, "modify", json!({"id": id, "end": [3400, 0]}));
    let l = layout_of(&s, id);
    assert_eq!(panels_along(&l).len(), 4);
}

#[test]
fn a_new_curtain_wall_stands_on_its_exterior_face() {
    let mut s = session();
    grid(&mut s, "CW", &[1000.0], &[3000.0], json!({}));
    let id = wall(&mut s, "CW", 2000.0, 3000.0);
    assert_eq!(wall_of(&s, id).location, Location::ExteriorFinish);
    let id = run(&mut s, "wall", json!({"points": [[0, 2000], [2000, 2000]], "type": "CW", "height": 3000, "location": "interior-finish"}))
        ["ids"][0]
        .as_u64()
        .unwrap();
    assert_eq!(wall_of(&s, id).location, Location::InteriorFinish);
}

#[test]
fn what_a_curtain_wall_cant_be_yet_is_refused() {
    let mut s = session();
    grid(&mut s, "CW", &[1000.0], &[3000.0], json!({}));
    let id = wall(&mut s, "CW", 2000.0, 3000.0);
    // Curved, it is faceted; but a segment wider than its arc's circle is no chord of it.
    s.execute("modify", &json!({"id": id, "arc": 45})).unwrap_or_else(|e| panic!("{e}"));
    grid(&mut s, "Wide", &[2500.0], &[3000.0], json!({}));
    let e = fails(&mut s, "modify", json!({"id": id, "arc": 180, "type": "Wide"}));
    assert!(e.contains("chord"), "{e}");
    s.execute("modify", &json!({"id": id, "arc": 0})).unwrap_or_else(|e| panic!("{e}"));
    assert!(fails(&mut s, "modify", json!({"id": id, "location": "centre"})).contains("exterior"));
    let e = fails(&mut s, "door", json!({"wall": id, "offset": 1000}));
    assert!(e.contains("panel"), "{e}");
}

#[test]
fn a_bad_pattern_is_refused_saying_what_to_fix() {
    let mut s = session();
    let grid_of = |extra: Value| {
        let mut c = json!({"columns": {"segments": [1000]}, "rows": {"segments": [1000]}});
        for (k, v) in extra.as_object().unwrap() {
            c[k] = v.clone();
        }
        json!({"category": "wall", "name": "Bad", "curtain": c})
    };
    for (extra, says) in [
        (json!({"columns": {"segments": []}}), "segment"),
        (json!({"columns": {"segments": [0]}}), "segment"),
        (json!({"rows": {"segments": [1]}}), "segment"),
        (json!({"rows": {"segments": [1e300]}}), "segment"),
        (json!({"columns": {"segments": vec![1000; 200]}}), "segments"),
        (json!({"panels": [["Nothing"]]}), "Nothing"),
        (json!({"panels": [["Glazed", "Glazed"]]}), "panels"),
        (json!({"vertical": [[{"type": "Nothing"}]]}), "Nothing"),
        (json!({"min_panel": -1}), "min_panel"),
        (json!({"columns": {"segments": [60]}}), "too small"),
    ] {
        let e = fails(&mut s, "type", grid_of(extra.clone()));
        assert!(e.contains(says), "{extra}: {e}");
    }
}

#[test]
fn a_pattern_of_neither_panels_nor_mullions_is_a_curtain_wall_that_draws_nothing_of_its_own() {
    // As Revit's curtain wall of empty panels and no mullions: a wall, with nothing of its own to draw (an import brings in its
    // panels and mullions as elements of their own).
    let mut s = session();
    grid(&mut s, "Empty", &[1000.0], &[1000.0], json!({"panel": null, "mullion": null}));
    assert_eq!(s.model.types.wall["Empty"].thickness, 0.0);
    let id = wall(&mut s, "Empty", 5000.0, 3000.0);
    assert!(s.model.check().is_ok(), "{:?}", s.model.check());
    assert!(layout_of(&s, id).parts.is_empty());
    let ids: std::collections::HashSet<u64> = [id].into();
    assert!(crate::view3d::Scene::new(&s.model).boxes(&ids).is_empty());
}

#[test]
fn a_wall_of_too_many_cells_is_refused_not_built() {
    let mut s = session();
    grid(&mut s, "Fine", &[200.0], &[200.0], json!({}));
    let e = fails(&mut s, "wall", json!({"points": [[0, 0], [100_000_000, 0]], "type": "Fine", "height": 100000}));
    assert!(e.contains("cells"), "{e}");
}

#[test]
fn a_renamed_panel_or_mullion_stays_on_the_pattern_and_a_used_one_cant_go() {
    let mut s = session();
    grid(&mut s, "CW", &[1000.0], &[3000.0], json!({"panel": "Spandrel"}));
    assert!(fails(&mut s, "delete_type", json!({"category": "curtainpanel", "type": "Spandrel"})).contains("used"));
    assert!(fails(&mut s, "delete_type", json!({"category": "mullion", "type": "50 x 150"})).contains("used"));
    run(&mut s, "rename_type", json!({"category": "curtainpanel", "type": "Spandrel", "name": "Opaque"}));
    let l = built(&mut s, "CW", 2000.0, 3000.0);
    assert!(l.shapes.iter().any(|x| x.type_name == "Opaque"));
}

#[test]
fn a_curtain_wall_goes_through_a_file() {
    let mut s = session();
    grid(&mut s, "CW", &[1000.0, 500.0], &[3000.0], json!({"panels": [["Spandrel", "Glazed"]]}));
    let id = wall(&mut s, "CW", 3000.0, 3000.0);
    let before = layout_of(&s, id);
    let (back, left_out) = Model::read(&s.model.to_json().unwrap()).unwrap();
    assert!(left_out.is_empty(), "{left_out:?}");
    let Some(Element::Wall(w)) = back.elements.get(id) else { panic!() };
    assert_eq!(curtain::layout(&back, w), before);
    assert_eq!(back.types.wall["CW"], s.model.types.wall["CW"]);
}

#[test]
fn a_new_project_has_a_curtain_wall_type() {
    let s = session();
    assert!(s.model.types.wall[curtain::CURTAIN_WALL].curtain.is_some());
    assert!(s.model.types.wall[curtain::CURTAIN_WALL].thickness > 0.0);
}

#[test]
fn the_3d_view_draws_its_parts_in_their_materials() {
    let mut s = session();
    grid(&mut s, "CW", &[1000.0], &[3000.0], json!({}));
    let id = wall(&mut s, "CW", 2000.0, 3000.0);
    let solids: Vec<_> = crate::view3d::solids(&s.model).into_iter().filter(|x| x.owner() == id).collect();
    assert_eq!(solids.len(), layout_of(&s, id).parts.len());
    for x in &solids {
        let (lo, hi) = x.heights();
        assert!(lo >= 0.0 && hi <= 3000.0, "inside the wall's height: {lo} to {hi}");
    }
}

#[test]
fn insert_from_file_brings_a_curtain_wall_with_its_panels_and_mullions() {
    let mut from = session();
    run(&mut from, "type", json!({"category": "curtainpanel", "name": "Tinted", "thickness": 30}));
    run(&mut from, "type", json!({"category": "mullion", "name": "Deep", "width": 60, "depth": 200}));
    grid(&mut from, "CW", &[1000.0], &[3000.0], json!({"panel": "Tinted", "mullion": "Deep"}));
    let id = wall(&mut from, "CW", 2000.0, 3000.0);
    let file = std::env::temp_dir().join(format!("bimcraft-curtain-{}-insert.bimcraft", std::process::id()));
    run(&mut from, "save", json!({"path": file}));
    let mut s = session();
    let out = run(&mut s, "insert", json!({"path": file, "ids": [id]}));
    let _ = std::fs::remove_file(&file);
    assert!(s.model.types.curtain_panel.contains_key("Tinted") && s.model.types.mullion.contains_key("Deep"), "{out}");
    assert_eq!(s.model.types.wall["CW"].thickness, 200.0);
}

#[test]
fn hostile_curtain_params_never_panic() {
    let mut s = session();
    for curtain in [
        json!(null),
        json!(7),
        json!([]),
        json!({}),
        json!({"columns": {"segments": [1000]}}),
        json!({"columns": 1, "rows": 2}),
        json!({"columns": {"segments": ["a"]}, "rows": {"segments": [1000]}}),
        json!({"columns": {"segments": [1000], "nope": 1}, "rows": {"segments": [1000]}}),
        json!({"columns": {"segments": [1000]}, "rows": {"segments": [1000]}, "panel": 3}),
        json!({"columns": {"segments": [1000]}, "rows": {"segments": [1000]}, "borders": 3}),
        json!({"columns": {"segments": [1000]}, "rows": {"segments": [1000]}, "panels": [[1]]}),
        json!({"columns": {"segments": [1000]}, "rows": {"segments": [1000]}, "typo": 1}),
        json!({"columns": {"segments": [1000], "justify": "sideways"}, "rows": {"segments": [1000]}}),
    ] {
        let before = s.model.clone();
        let out = s.execute("type", &json!({"category": "wall", "name": "Hostile", "curtain": curtain}));
        if out.is_err() {
            assert_eq!(*s.model, *before, "{curtain}");
        }
    }
    // Whatever size a wall of a good pattern is drawn at, nothing breaks: a tiny one, a short one.
    grid(&mut s, "CW", &[1000.0], &[1000.0], json!({}));
    for length in [0.5, 1.0, 10.0, 49.0, 50.0, 75.0, 100.0, 1001.0] {
        let out = s.execute("wall", &json!({"points": [[0, 0], [length, 0]], "type": "CW", "height": 3000}));
        if let Some(id) = out.ok().and_then(|o| o["ids"][0].as_u64()) {
            let l = layout_of(&s, id);
            for p in &l.parts {
                let size = l.shapes[p.shape as usize].size;
                assert!(size.iter().all(|x| *x > 0.0), "{length}: {size:?}");
            }
        }
    }
}

// ---------- plans ----------

/// What a plan shows at a point of the model, as the PNG has it.
fn plan_pixel(s: &Session, at: crate::geom::P2) -> (u8, u8, u8) {
    let level = s.model.levels()[0].0;
    let d = crate::render::plan(&s.model, level, 1600, 400);
    let png = crate::render::png(&d).unwrap();
    let (x, y) = d.view.px(at);
    let c = tiny_skia::Pixmap::decode_png(&png).unwrap().pixel(x as u32, y as u32).unwrap();
    (c.red(), c.green(), c.blue())
}

#[test]
fn a_plan_fills_the_mullions_it_cuts_and_not_the_glass_between() {
    use crate::geom::P2;
    let mut s = session();
    grid(&mut s, "CW", &[2000.0], &[3000.0], json!({}));
    let id = wall(&mut s, "CW", 6000.0, 3000.0);
    let plane = curtain::grid_plane(&s.model, wall_of(&s, id));
    let dark = |c: (u8, u8, u8)| c.0 < 200 && c.1 < 200 && c.2 < 200;
    assert!(dark(plan_pixel(&s, P2(2000.0, plane))), "the mullion on the grid line is cut");
    // A little off the panel's plane, between its two faces and the wall's face: nothing is filled there.
    let off = plan_pixel(&s, P2(1000.0, plane + 60.0));
    assert!(!dark(off), "no poche across the glass: {off:?}");
}

#[test]
fn a_click_on_a_curtain_walls_plan_picks_the_wall() {
    use crate::geom::P2;
    let mut s = session();
    grid(&mut s, "CW", &[2000.0], &[3000.0], json!({}));
    let id = wall(&mut s, "CW", 6000.0, 3000.0);
    let plane = curtain::grid_plane(&s.model, wall_of(&s, id));
    let level = s.model.levels()[0].0;
    let d = crate::render::plan(&s.model, level, 1600, 400);
    assert_eq!(d.pick(d.view.px(P2(2000.0, plane)), 2.0), Some(id));
}

#[test]
fn a_plan_below_a_curtain_wall_shows_nothing_of_it_and_above_sees_it() {
    let mut s = session();
    grid(&mut s, "CW", &[2000.0], &[1000.0], json!({}));
    let id = wall(&mut s, "CW", 6000.0, 800.0);
    let level = s.model.levels()[0].0;
    let d = crate::render::plan(&s.model, level, 1600, 400);
    assert!(d.owners.contains(&Some(id)), "seen below the cut plane");
}

// ---------- IFC ----------

fn lines_of(f: &str, entity: &str) -> Vec<String> {
    f.lines().filter(|l| l.split_once('=').is_some_and(|(_, e)| e.starts_with(&format!("{entity}(")))).map(String::from).collect()
}

#[test]
fn ifc_writes_a_curtain_wall_as_the_sum_of_its_members_and_plates() {
    let mut s = session();
    grid(&mut s, "CW", &[1000.0], &[1500.0], json!({"panels": [["Spandrel"]]}));
    let id = wall(&mut s, "CW", 3000.0, 3000.0);
    let l = layout_of(&s, id);
    let f = crate::ifc::export(&s.model);
    assert_eq!(lines_of(&f, "IFCWALL").len(), 0, "not a solid wall");
    let wall = lines_of(&f, "IFCCURTAINWALL");
    assert_eq!(wall.len(), 1);
    assert!(wall[0].contains(",$,'"), "no body of its own: its parts are its shape: {}", wall[0]);
    let (members, plates) = (lines_of(&f, "IFCMEMBER"), lines_of(&f, "IFCPLATE"));
    assert_eq!(members.len(), count(&l, PartKind::Mullion));
    assert_eq!(plates.len(), count(&l, PartKind::Panel));
    assert!(members.iter().all(|m| m.ends_with(".MULLION.);")), "{}", members[0]);
    assert!(plates.iter().all(|p| p.ends_with(".CURTAIN_PANEL.);")), "{}", plates[0]);
    // The parts are aggregated into the wall.
    let wall_ref = wall[0].split_once('=').unwrap().0;
    assert!(f.lines().any(|x| x.contains("IFCRELAGGREGATES(") && x.contains(&format!(",{wall_ref},("))), "{wall_ref} aggregates its parts");
    assert_eq!(lines_of(&f, "IFCCURTAINWALLTYPE").len(), 1);
    assert_eq!(lines_of(&f, "IFCPLATETYPE").len(), 1);
    assert_eq!(lines_of(&f, "IFCMEMBERTYPE").len(), 1);
}

#[test]
fn ifc_writes_identical_parts_with_one_shape_and_each_its_own_lasting_global_id() {
    let mut s = session();
    grid(&mut s, "CW", &[1000.0], &[1000.0], json!({}));
    let id = wall(&mut s, "CW", 20_000.0, 5000.0);
    let l = layout_of(&s, id);
    let f = crate::ifc::export(&s.model);
    let plates = lines_of(&f, "IFCPLATE");
    assert_eq!(plates.len(), 100);
    let shape = |line: &str| line.split(',').nth(6).unwrap().to_string();
    let shapes: std::collections::BTreeSet<String> = plates.iter().map(|p| shape(p)).collect();
    assert!(shapes.len() < 10, "{} shapes for 100 plates", shapes.len());
    assert!(lines_of(&f, "IFCPRODUCTDEFINITIONSHAPE").len() < l.shapes.len() + 10);
    // Each has its own GlobalId, the same at every export.
    let ids = |f: &str| lines_of(f, "IFCPLATE").iter().map(|p| p.split('\'').nth(1).unwrap().to_string()).collect::<Vec<_>>();
    let once = ids(&f);
    assert_eq!(once.iter().collect::<std::collections::BTreeSet<_>>().len(), 100);
    assert_eq!(once, ids(&crate::ifc::export(&s.model)));
}

// ---------- fit ----------

#[test]
fn a_fixed_grid_draws_a_wall_in_the_lengths_of_its_pattern() {
    let mut s = session();
    grid(&mut s, "CW", &[900.0, 600.0], &[3000.0], json!({}));
    let fixed = |s: &mut Session| {
        let mut l = s.model.types.wall["CW"].curtain.clone().unwrap();
        l.columns.fit = Fit::Fixed;
        l.rows.fit = Fit::Fixed;
        run(s, "type", json!({"category": "wall", "name": "CW", "curtain": l}));
    };
    fixed(&mut s);
    let d = s.model.types.wall["CW"].curtain.clone().unwrap().columns;
    assert_eq!(curtain::snap_length(&d, 1000.0), 900.0);
    assert_eq!(curtain::snap_length(&d, 1300.0), 1500.0);
    assert_eq!(curtain::snap_length(&d, 100.0), 900.0, "never shorter than its first segment");
    assert_eq!(curtain::snap_length(&d, 3100.0), 3000.0);
    let out = run(&mut s, "wall", json!({"points": [[0, 0], [3100, 0]], "type": "CW", "height": 3000}));
    let id = out["ids"][0].as_u64().unwrap();
    assert_eq!(wall_of(&s, id).end.0, 3000.0, "{out}");
    assert_eq!(out["adjusted"][0]["length"], 3000.0, "the reply says the length it used: {out}");
    // A chain goes on from where the last wall ended.
    let out = run(&mut s, "wall", json!({"points": [[0, 5000], [1000, 5000], [900, 7000]], "type": "CW", "height": 3000}));
    let (a, b) = (out["ids"][0].as_u64().unwrap(), out["ids"][1].as_u64().unwrap());
    assert_eq!(wall_of(&s, a).end.0, 900.0);
    assert_eq!(wall_of(&s, b).start.0, 900.0);
    assert_eq!(wall_of(&s, b).end.1, 5000.0 + 2400.0);
    // A height set directly snaps too; one a top level sets can't, and the top row takes up the difference.
    let id = run(&mut s, "wall", json!({"points": [[0, 9000], [900, 9000]], "type": "CW", "height": 4000}))["ids"][0].as_u64().unwrap();
    assert_eq!(wall_of(&s, id).height, 3000.0);
    let id =
        run(&mut s, "wall", json!({"points": [[0, 11000], [900, 11000]], "type": "CW", "top_level": "Level 2", "top_offset": 500}))["ids"]
            [0]
        .as_u64()
        .unwrap();
    assert_eq!(layout_of(&s, id).rows.len(), 2, "3500 tall: a whole row and what's left");
}

#[test]
fn a_flexible_grid_keeps_the_length_given() {
    let mut s = session();
    grid(&mut s, "CW", &[900.0], &[3000.0], json!({}));
    let out = run(&mut s, "wall", json!({"points": [[0, 0], [2000, 0]], "type": "CW", "height": 3000}));
    assert_eq!(wall_of(&s, out["ids"][0].as_u64().unwrap()).end.0, 2000.0);
    assert!(out.get("adjusted").is_none(), "{out}");
}

#[test]
fn a_malformed_wall_is_said_in_the_reply_and_the_warnings() {
    let mut s = session();
    grid(&mut s, "CW", &[1000.0], &[3000.0], json!({}));
    let out = run(&mut s, "wall", json!({"points": [[0, 0], [3100, 0]], "type": "CW", "height": 3000}));
    let id = out["ids"][0].as_u64().unwrap();
    assert!(out["warning"].as_str().unwrap().contains(curtain::MALFORMED), "{out}");
    assert_eq!(curtain::malformed_walls(&s.model), [id]);
    assert!(s.model.warnings().iter().any(|w| w.contains(curtain::MALFORMED) && w.contains(&id.to_string())));
    // Fixed by Remove Last Interior Grid.
    run(&mut s, "modify", json!({"id": id, "curtain": {"absorb_columns": true}}));
    assert!(curtain::malformed_walls(&s.model).is_empty());
    assert!(!s.model.warnings().iter().any(|w| w.contains(curtain::MALFORMED)));
    // A wall that's fine says nothing.
    let out = run(&mut s, "wall", json!({"points": [[0, 5000], [3000, 5000]], "type": "CW", "height": 3000}));
    assert!(out.get("warning").is_none(), "{out}");
}

// Joins.

/// A pattern of `columns` by `rows` with its four borders the given mullion joined as `join`.
fn framed(s: &mut Session, name: &str, columns: &[f64], rows: &[f64], mullion: &str, join: &str) {
    let edge = json!({"type": mullion, "join": join});
    let verticals = vec![vec![Value::Null; columns.len()]; rows.len()];
    let horizontals = verticals.clone();
    let borders = json!({"left": edge, "right": edge, "bottom": edge, "top": edge});
    grid(s, name, columns, rows, json!({"vertical": verticals, "horizontal": horizontals, "borders": borders}));
}

fn mullions(l: &Layout) -> Vec<&curtain::Part> {
    l.parts.iter().filter(|p| l.shapes[p.shape as usize].kind == PartKind::Mullion).collect()
}

/// A part's face area on the wall.
fn face_area(l: &Layout, p: &curtain::Part) -> f64 {
    let s = &l.shapes[p.shape as usize];
    match &s.face {
        Some(q) => (0..4).map(|i| q[i][0] * q[(i + 1) % 4][1] - q[(i + 1) % 4][0] * q[i][1]).sum::<f64>() / 2.0,
        None => s.size[0] * s.size[1],
    }
}

#[test]
fn a_butt_joint_is_a_box_and_who_runs_through_is_the_layouts_say() {
    let mut s = session();
    framed(&mut s, "Frame", &[4000.0], &[3000.0], "50 x 150", "butt");
    let l = built(&mut s, "Frame", 4000.0, 3000.0);
    let m = mullions(&l);
    assert_eq!(m.len(), 4);
    assert!(m.iter().all(|p| l.shapes[p.shape as usize].face.is_none()));
    // Verticals run through by default: the horizontals stop between them.
    let area: f64 = m.iter().map(|p| face_area(&l, p)).sum();
    assert!((area - (2.0 * 50.0 * (4000.0 + 3000.0) - 4.0 * 2500.0)).abs() < 1e-6, "{area}");
}

#[test]
fn a_mitre_cuts_both_mullions_on_the_corners_diagonal() {
    let mut s = session();
    framed(&mut s, "Frame", &[4000.0], &[3000.0], "50 x 150", "mitre");
    let l = built(&mut s, "Frame", 4000.0, 3000.0);
    let m = mullions(&l);
    assert_eq!(m.len(), 4);
    assert!(m.iter().all(|p| l.shapes[p.shape as usize].face.is_some()), "every end is at a corner");
    // Nothing overlaps and nothing's missing: the frame's area exactly.
    let area: f64 = m.iter().map(|p| face_area(&l, p)).sum();
    assert!((area - (2.0 * 50.0 * (4000.0 + 3000.0) - 4.0 * 2500.0)).abs() < 1e-6, "{area}");
    // Each runs out to the wall's corners.
    for p in &m {
        let s = &l.shapes[p.shape as usize];
        if matches!(p.address, curtain::Address::Vertical { .. }) {
            assert_eq!(s.size[1], 3000.0);
        } else {
            assert_eq!(s.size[0], 4000.0);
        }
    }
    // The bottom left corner's diagonal is from the wall's corner to (50, 50), on both bars.
    let left = m.iter().find(|p| matches!(p.address, curtain::Address::Vertical { .. }) && p.centre[0] < 100.0).unwrap();
    let bottom = m.iter().find(|p| matches!(p.address, curtain::Address::Horizontal { .. }) && p.centre[1] < 100.0).unwrap();
    for (part, way) in [(left, "left"), (bottom, "bottom")] {
        let q = l.shapes[part.shape as usize].face.clone().unwrap();
        let at: Vec<[f64; 2]> = q.iter().map(|c| [c[0] + part.centre[0], c[1] + part.centre[1]]).collect();
        for corner in [[0.0, 0.0], [50.0, 50.0]] {
            assert!(at.iter().any(|c| (c[0] - corner[0]).abs() < 1e-6 && (c[1] - corner[1]).abs() < 1e-6), "{way}: {at:?}");
        }
    }
    // The panel is what's inside the frame, as with a butt joint.
    let panel = l.parts.iter().find(|p| l.shapes[p.shape as usize].kind == PartKind::Panel).unwrap();
    assert_eq!(l.shapes[panel.shape as usize].size[..2], [3900.0, 2900.0]);
}

#[test]
fn a_mitre_falls_back_to_butt_where_sizes_differ_or_only_one_asks() {
    let mut s = session();
    run(&mut s, "type", json!({"category": "mullion", "name": "Deep", "width": 50, "depth": 250}));
    let pick = |t: &str, j: &str| json!({"type": t, "join": j});
    let none = json!([[null]]);
    let cases = [
        // Another depth meets it, then the same mullion asking for butt.
        (json!({"left": pick("50 x 150", "mitre"), "right": null, "bottom": pick("Deep", "mitre"), "top": null}), "Sizes"),
        (json!({"left": pick("50 x 150", "mitre"), "right": null, "bottom": pick("50 x 150", "butt"), "top": null}), "One"),
    ];
    for (borders, name) in cases {
        grid(&mut s, name, &[4000.0], &[3000.0], json!({"vertical": none, "horizontal": none, "borders": borders}));
        let l = built(&mut s, name, 4000.0, 3000.0);
        assert!(mullions(&l).iter().all(|p| l.shapes[p.shape as usize].face.is_none()), "{name}");
    }
}

#[test]
fn a_mitre_is_only_at_a_corner_a_t_or_a_crossing_stays_butt() {
    let mut s = session();
    let edge = json!({"type": "50 x 150", "join": "mitre"});
    let borders = json!({"left": edge, "right": edge, "bottom": edge, "top": edge});
    // Two columns: a vertical in the middle makes a T on the top and bottom borders.
    grid(&mut s, "T", &[2000.0], &[3000.0], json!({"vertical": [[edge]], "horizontal": [[null]], "borders": borders}));
    let l = built(&mut s, "T", 4000.0, 3000.0);
    let middle = mullions(&l)
        .into_iter()
        .find(|p| matches!(p.address, curtain::Address::Vertical { .. }) && (p.centre[0] - 2000.0).abs() < 1.0)
        .cloned()
        .unwrap();
    assert!(l.shapes[middle.shape as usize].face.is_none(), "the T's stem is square");
    // The border runs on through the T, mitred only at the wall's corners, and nothing overlaps.
    let area: f64 = mullions(&l).iter().map(|p| face_area(&l, p)).sum();
    let frame = 2.0 * 50.0 * (4000.0 + 3000.0) - 4.0 * 2500.0;
    assert!((area - (frame + 50.0 * (3000.0 - 100.0))).abs() < 1e-6, "{area}");
}

#[test]
fn an_inner_corner_of_mullions_mitres_too() {
    let mut s = session();
    // Only the first cell's right and top edges: one L where they meet, inside the wall.
    let edge = json!({"type": "50 x 150", "join": "mitre"});
    grid(
        &mut s,
        "L",
        &[1000.0, 3000.0],
        &[1000.0, 2000.0],
        json!({
            "vertical": [[null, edge], [null, null]],
            "horizontal": [[null, null], [edge, null]],
            "borders": {"left": null, "right": null, "bottom": null, "top": null},
        }),
    );
    let l = built(&mut s, "L", 4000.0, 3000.0);
    let m = mullions(&l);
    assert_eq!(m.len(), 2, "{:?}", l.parts);
    assert!(m.iter().all(|p| l.shapes[p.shape as usize].face.is_some()));
    // They reach the corner's outer face: 25 past the lines.
    let v = m.iter().find(|p| matches!(p.address, curtain::Address::Vertical { .. })).unwrap();
    let vs = &l.shapes[v.shape as usize];
    assert!((v.centre[1] + vs.size[1] / 2.0 - 1025.0).abs() < 1e-6, "{v:?} {vs:?}");
    let h = m.iter().find(|p| matches!(p.address, curtain::Address::Horizontal { .. })).unwrap();
    let hs = &l.shapes[h.shape as usize];
    assert!((h.centre[0] + hs.size[0] / 2.0 - 1025.0).abs() < 1e-6, "{h:?} {hs:?}");
}

#[test]
fn mitred_parts_share_shapes_too_and_never_make_a_broken_shape() {
    let mut s = session();
    // Left and right mirror each other, so two shapes; every row of a tall wall's verticals share them.
    framed(&mut s, "Frame", &[4000.0], &[3000.0], "50 x 150", "mitre");
    let l = built(&mut s, "Frame", 4000.0, 3000.0);
    let mitred: Vec<_> = l.shapes.iter().filter(|x| x.face.is_some()).collect();
    assert_eq!(mitred.len(), 4);
    // Barely taller than its bars: each bar's two diagonals would cross, so it's left a box rather than a bow tie.
    run(&mut s, "type", json!({"category": "mullion", "name": "Fat", "width": 400, "depth": 100}));
    framed(&mut s, "Tight", &[1000.0], &[1000.0], "Fat", "mitre");
    let l = built(&mut s, "Tight", 1000.0, 700.0);
    for shape in &l.shapes {
        if let Some(q) = &shape.face {
            let area: f64 = (0..4).map(|i| q[i][0] * q[(i + 1) % 4][1] - q[(i + 1) % 4][0] * q[i][1]).sum();
            assert!(area > 0.0, "{q:?}");
            assert!(q.iter().all(|c| c[0].abs() <= shape.size[0] / 2.0 + 1e-6 && c[1].abs() <= shape.size[1] / 2.0 + 1e-6));
        }
    }
}

#[test]
fn a_mitred_mullion_is_a_closed_solid_in_the_3d_scene() {
    use crate::view3d::{self, Solid};
    let mut s = session();
    framed(&mut s, "Frame", &[4000.0], &[3000.0], "50 x 150", "mitre");
    let id = wall(&mut s, "Frame", 4000.0, 3000.0);
    let l = layout_of(&s, id);
    let meshes: Vec<_> = view3d::solids(&s.model)
        .into_iter()
        .filter_map(|x| match x {
            Solid::Mesh { tris, .. } => Some(tris),
            _ => None,
        })
        .collect();
    assert_eq!(meshes.len(), 4);
    // Outward and closed: the divergence theorem gives its bar's volume, the bars' faces times their depth.
    let volume: f64 = meshes
        .iter()
        .flatten()
        .map(|[a, b, c]| {
            let cross = [b[1] * c[2] - b[2] * c[1], b[2] * c[0] - b[0] * c[2], b[0] * c[1] - b[1] * c[0]];
            (a[0] * cross[0] + a[1] * cross[1] + a[2] * cross[2]) / 6.0
        })
        .sum();
    let faces: f64 = mullions(&l).iter().map(|p| face_area(&l, p)).sum();
    assert!((volume - faces * 150.0).abs() < 1.0, "{volume} {}", faces * 150.0);
}

#[test]
fn a_mitred_mullion_goes_to_ifc_as_its_plan_swept_up_or_a_closed_face_set_each_shape_once() {
    let mut s = session();
    framed(&mut s, "Frame", &[4000.0], &[3000.0], "50 x 150", "mitre");
    wall(&mut s, "Frame", 4000.0, 3000.0);
    let text = crate::ifc::export(&s.model);
    assert_eq!(text.matches("IFCMEMBER(").count(), 4);
    assert_eq!(text.matches("IFCTRIANGULATEDFACESET(").count(), 0);
    // Written as triangles, as before.
    let flat = crate::ifc::exact::faceted(|| crate::ifc::export(&s.model));
    assert_eq!(flat.matches("IFCMEMBER(").count(), 4);
    assert_eq!(flat.matches("IFCTRIANGULATEDFACESET(").count(), 4);
    assert_eq!(text.matches("IFCEXTRUDEDAREASOLID(").count(), flat.matches("IFCEXTRUDEDAREASOLID(").count() + 4);
}

// Walls that meet one.

#[test]
fn a_plain_wall_ends_square_against_a_curtain_wall() {
    use crate::geom;
    let mut s = session();
    grid(&mut s, "CW", &[1000.0], &[1000.0], json!({}));
    let plain =
        run(&mut s, "wall", json!({"points": [[-4000, 0], [0, 0]], "height": 3000, "location": "centre"}))["ids"][0].as_u64().unwrap();
    let c = run(&mut s, "wall", json!({"points": [[0, 0], [0, 4000]], "type": "CW", "height": 3000}))["ids"][0].as_u64().unwrap();
    let o = crate::walls::outline(&s.model, plain);
    let w = wall_of(&s, plain);
    let t = s.model.thickness(w);
    // A rectangle, its end reaching the curtain wall's far face: no spike, no gap.
    let far = crate::walls::outline(&s.model, c).iter().map(|p| p.0).fold(f64::MIN, f64::max);
    let (xs, ys): (Vec<f64>, Vec<f64>) = o.iter().map(|p| (p.0, p.1)).unzip();
    let max_x = xs.iter().copied().fold(f64::MIN, f64::max);
    assert!((max_x - far).abs() < 1e-6, "{o:?} to {far}");
    let (lo, hi) = (ys.iter().copied().fold(f64::MAX, f64::min), ys.iter().copied().fold(f64::MIN, f64::max));
    assert!((geom::area(&o).abs() - (max_x + 4000.0) * (hi - lo)).abs() < 1e-3, "{o:?}");
    assert!((hi - lo - t).abs() < 1e-6);
    // Rooms still close on it: its centre line runs on to the curtain wall's.
    let line = crate::walls::centre_line(&s.model, plain);
    assert!(line.last().unwrap().0 != -4000.0);
}

#[test]
fn a_plain_wall_ending_on_a_curtain_walls_side_stops_at_its_face() {
    let mut s = session();
    grid(&mut s, "CW", &[1000.0], &[1000.0], json!({}));
    let c = run(&mut s, "wall", json!({"points": [[0, -2000], [0, 2000]], "type": "CW", "height": 3000}))["ids"][0].as_u64().unwrap();
    let outline = crate::walls::outline(&s.model, c);
    let (lo, hi) = outline.iter().fold((f64::MAX, f64::MIN), |(a, b), p| (a.min(p.0), b.max(p.0)));
    let mid = (lo + hi) / 2.0;
    let plain =
        run(&mut s, "wall", json!({"points": [[-4000, 0], [mid, 0]], "height": 3000, "location": "centre"}))["ids"][0].as_u64().unwrap();
    let reach = crate::walls::outline(&s.model, plain).iter().map(|p| p.0).fold(f64::MIN, f64::max);
    assert!((reach - lo).abs() < 1e-6, "stops at the near face: {reach}, not {lo}");
}

#[test]
fn walls_by_face_cant_be_curtain_walls_yet() {
    let mut s = session();
    grid(&mut s, "CW", &[1000.0], &[1000.0], json!({}));
    let boundary = json!([[0, 0], [8000, 0], [8000, 6000], [0, 6000]]);
    let mass = run(&mut s, "mass", json!({"boundary": boundary, "height": 3000}))["id"].as_u64().unwrap();
    let why = fails(&mut s, "wall_by_face", json!({"mass": mass, "type": "CW", "faces": [0]}));
    assert!(why.contains("by face"), "{why}");
    // Nor can a wall made by face become one afterwards.
    let plain = run(&mut s, "wall_by_face", json!({"mass": mass, "faces": [0]}))["ids"][0].as_u64().unwrap();
    let why = fails(&mut s, "modify", json!({"id": plain, "type": "CW"}));
    assert!(why.contains("by face"), "{why}");
}

// Which mullion runs through.

/// A wall 4 × 2 m of a 2 m × 1 m grid, its verticals and horizontals as given, its borders the starter mullion.
fn crossing(s: &mut Session, vertical: &str, horizontal: &str, continuous: &str) -> Layout {
    let (v, h) = (json!({"type": vertical}), json!({"type": horizontal}));
    grid(s, "X", &[2000.0], &[1000.0], json!({"vertical": [[v]], "horizontal": [[h]], "continuous": continuous}));
    built(s, "X", 4000.0, 2000.0)
}

fn size_of(l: &Layout, a: curtain::Address) -> [f64; 3] {
    let p = l.parts.iter().find(|p| p.address == a).unwrap_or_else(|| panic!("{a:?}: {:?}", l.parts));
    l.shapes[p.shape as usize].size
}

const V: curtain::Address = curtain::Address::Vertical { column: 1, row: 0 };
const H: curtain::Address = curtain::Address::Horizontal { column: 0, row: 1 };

#[test]
fn a_deeper_mullion_runs_through_whatever_the_setting_says() {
    let mut s = session();
    run(&mut s, "type", json!({"category": "mullion", "name": "Deep", "width": 50, "depth": 300}));
    // The picture: deep horizontals, shallow verticals, and the setting for verticals. No notch: the horizontal is whole.
    let l = crossing(&mut s, "50 x 150", "Deep", "vertical");
    assert_eq!(size_of(&l, H)[0], 2000.0, "line to line");
    assert_eq!(size_of(&l, V)[1], 975.0, "the vertical stops at it");
    // And the other way round.
    let l = crossing(&mut s, "Deep", "50 x 150", "horizontal");
    assert_eq!(size_of(&l, V)[1], 1000.0);
    assert_eq!(size_of(&l, H)[0], 1975.0, "through the border, as the setting says, to the deep vertical");
}

#[test]
fn of_the_same_depth_the_wider_runs_through() {
    let mut s = session();
    run(&mut s, "type", json!({"category": "mullion", "name": "Wide", "width": 100, "depth": 150, "offset_y": 50}));
    let l = crossing(&mut s, "50 x 150", "Wide", "vertical");
    assert_eq!(size_of(&l, H)[0], 2000.0);
    assert_eq!(size_of(&l, V)[1], 950.0);
}

#[test]
fn of_the_same_size_the_setting_says_which_runs_through() {
    let mut s = session();
    let l = crossing(&mut s, "50 x 150", "50 x 150", "vertical");
    assert_eq!(size_of(&l, V)[1], 1000.0);
    assert_eq!(size_of(&l, H)[0], 1925.0, "between the border and the vertical");
    let l = crossing(&mut s, "50 x 150", "50 x 150", "horizontal");
    assert_eq!(size_of(&l, V)[1], 925.0, "between the border and the horizontal");
    assert_eq!(size_of(&l, H)[0], 2000.0);
}

// Edits of one part of one wall.

/// A wall 4 × 3 m of a 2 m × 1 m grid: two columns, three rows, the starter panels and mullions.
fn gridded(s: &mut Session) -> u64 {
    grid(s, "CW", &[2000.0], &[1000.0], json!({}));
    wall(s, "CW", 4000.0, 3000.0)
}

fn panel_at(l: &Layout, column: i64, row: i64) -> Option<&curtain::Part> {
    l.parts.iter().find(|p| p.address == curtain::Address::Cell { column, row })
}

fn part_type(l: &Layout, p: &curtain::Part) -> String {
    l.shapes[p.shape as usize].type_name.clone()
}

#[test]
fn one_panel_can_take_another_type_or_none_and_go_back() {
    let mut s = session();
    let id = gridded(&mut s);
    run(&mut s, "curtain_part", json!({"wall": id, "part": "panel", "column": 1, "row": 0, "type": "Spandrel"}));
    let l = layout_of(&s, id);
    assert_eq!(part_type(&l, panel_at(&l, 1, 0).unwrap()), "Spandrel");
    assert_eq!(part_type(&l, panel_at(&l, 0, 0).unwrap()), "Glazed", "the rest stay as the pattern says");
    assert_eq!(part_type(&l, panel_at(&l, 1, 1).unwrap()), "Glazed");

    run(&mut s, "curtain_part", json!({"wall": id, "part": "panel", "column": 1, "row": 0, "type": null}));
    assert!(panel_at(&layout_of(&s, id), 1, 0).is_none());

    run(&mut s, "curtain_part", json!({"wall": id, "part": "panel", "column": 1, "row": 0, "reset": true}));
    let l = layout_of(&s, id);
    assert_eq!(part_type(&l, panel_at(&l, 1, 0).unwrap()), "Glazed");
    assert!(wall_of(&s, id).curtain.is_none(), "nothing left to hold");
}

#[test]
fn one_mullion_can_take_another_type_or_none_and_the_panels_follow() {
    let mut s = session();
    let id = gridded(&mut s);
    run(&mut s, "type", json!({"category": "mullion", "name": "Wide", "width": 100, "depth": 150}));
    let width = |l: &Layout, c, r| l.shapes[panel_at(l, c, r).unwrap().shape as usize].size[0];
    let before = layout_of(&s, id);
    let was = width(&before, 0, 0);
    run(&mut s, "curtain_part", json!({"wall": id, "part": "vertical", "column": 1, "row": 0, "type": "Wide"}));
    let l = layout_of(&s, id);
    assert_eq!(width(&l, 0, 0), was - 25.0, "cut back by what it grew");
    assert_eq!(width(&l, 0, 1), was, "the next row is as it was");
    run(&mut s, "curtain_part", json!({"wall": id, "part": "vertical", "column": 1, "row": 0, "type": null}));
    let l = layout_of(&s, id);
    assert!(!l.parts.iter().any(|p| p.address == curtain::Address::Vertical { column: 1, row: 0 }));
    assert_eq!(width(&l, 0, 0), was + 25.0, "runs on to the line");
    run(&mut s, "curtain_part", json!({"wall": id, "part": "horizontal", "column": 0, "row": 1, "type": "Wide"}));
    let l = layout_of(&s, id);
    let p = l.parts.iter().find(|p| p.address == curtain::Address::Horizontal { column: 0, row: 1 }).unwrap();
    assert_eq!(part_type(&l, p), "Wide");
}

#[test]
fn an_edited_part_has_an_id_and_a_guid_the_rest_only_an_address() {
    let mut s = session();
    let id = gridded(&mut s);
    let made = run(&mut s, "curtain_part", json!({"wall": id, "part": "panel", "column": 1, "row": 0, "type": "Spandrel"}));
    let part = made["id"].as_u64().unwrap();
    assert!(s.model.library.part(part).is_some(), "{made}");
    let guid = s.model.library.part(part).unwrap().guid;
    // Editing it again keeps both.
    let again = run(&mut s, "curtain_part", json!({"wall": id, "part": "panel", "column": 1, "row": 0, "type": null}));
    assert_eq!(again["id"].as_u64(), Some(part));
    assert_eq!(s.model.library.part(part).unwrap().guid, guid);
    let listed = run(&mut s, "curtain_parts", json!({"wall": id}));
    let edited: Vec<&Value> = listed["edits"].as_array().unwrap().iter().collect();
    assert_eq!(edited.len(), 1, "{listed}");
    assert_eq!(edited[0]["id"].as_u64(), Some(part));
    // Every part is listed with where it is and what it is.
    let parts = listed["parts"].as_array().unwrap();
    assert_eq!(parts.len(), layout_of(&s, id).parts.len());
    assert!(parts.iter().any(|p| p["part"] == "panel" && p["column"] == 0 && p["row"] == 0 && p["type"] == "Glazed"), "{listed}");
}

#[test]
fn an_edit_stays_through_a_change_of_length_and_sleeps_while_its_cell_is_gone() {
    let mut s = session();
    let id = gridded(&mut s);
    run(&mut s, "curtain_part", json!({"wall": id, "part": "panel", "column": 1, "row": 0, "type": "Spandrel"}));
    run(&mut s, "modify", json!({"id": id, "end": [2000, 0]}));
    let l = layout_of(&s, id);
    assert!(panel_at(&l, 1, 0).is_none(), "no second column now");
    assert_eq!(wall_of(&s, id).curtain.as_ref().unwrap().parts.len(), 1, "kept, asleep");
    run(&mut s, "modify", json!({"id": id, "end": [4000, 0]}));
    let l = layout_of(&s, id);
    assert_eq!(part_type(&l, panel_at(&l, 1, 0).unwrap()), "Spandrel", "and back");
}

#[test]
fn edits_are_refused_where_they_make_no_sense() {
    let mut s = session();
    let id = gridded(&mut s);
    let plain = run(&mut s, "wall", json!({"points": [[0, 5000], [4000, 5000]]}))["ids"][0].as_u64().unwrap();
    let edit =
        |wall: u64, part: &str, column: i64, kind: Value| json!({"wall": wall, "part": part, "column": column, "row": 0, "type": kind});
    assert!(fails(&mut s, "curtain_part", edit(plain, "panel", 0, json!("Glazed"))).contains("isn't a curtain wall"));
    assert!(fails(&mut s, "curtain_part", edit(id, "panel", 0, json!("Nothing"))).contains("Nothing"));
    assert!(fails(&mut s, "curtain_part", edit(id, "vertical", 1, json!("Glazed"))).contains("Glazed"), "a panel isn't a mullion");
    assert!(fails(&mut s, "curtain_part", edit(id, "gusset", 0, json!("Glazed"))).contains("gusset"));
    assert!(fails(&mut s, "curtain_part", edit(id, "panel", 40, json!("Glazed"))).contains("no such"), "off the wall");
    // A type an edit uses can't be deleted, and a rename follows.
    run(&mut s, "curtain_part", edit(id, "panel", 0, json!("Spandrel")));
    assert!(fails(&mut s, "delete_type", json!({"category": "curtainpanel", "type": "Spandrel"})).contains("used"));
    run(&mut s, "rename_type", json!({"category": "curtainpanel", "type": "Spandrel", "name": "Infill"}));
    let l = layout_of(&s, id);
    assert_eq!(part_type(&l, panel_at(&l, 0, 0).unwrap()), "Infill");
}

// A panel replaced by a wall.

/// A wall 4 × 6 m of a 2 m × 3 m grid: a cell a door fits in.
fn tall(s: &mut Session) -> u64 {
    grid(s, "Tall", &[2000.0], &[3000.0], json!({}));
    wall(s, "Tall", 4000.0, 6000.0)
}

fn replaced(s: &mut Session, wall: u64, column: i64, row: i64) -> u64 {
    run(s, "curtain_panel_wall", json!({"wall": wall, "column": column, "row": row}))["id"].as_u64().unwrap()
}

#[test]
fn a_panel_replaced_by_a_wall_is_a_real_wall_fitted_to_its_cell() {
    let mut s = session();
    let id = gridded(&mut s);
    let plane = curtain::grid_plane(&s.model, wall_of(&s, id));
    let in_place = replaced(&mut s, id, 0, 0);
    let w = wall_of(&s, in_place).clone();
    assert!(panel_at(&layout_of(&s, id), 0, 0).is_none(), "the wall is there instead");
    // Between the mullions: 50 inside the wall's end, 25 either side of a line.
    assert!((w.start.0 - 50.0).abs() < 1e-6 && (w.end.0 - 1975.0).abs() < 1e-6, "{:?} {:?}", w.start, w.end);
    assert!((w.start.1 - plane).abs() < 1e-6, "{:?} on {plane}", w.start);
    let (base, top) = (s.model.base_z(&w), s.model.top_z(&w));
    assert!((base - 50.0).abs() < 1e-6 && (top - 975.0).abs() < 1e-6, "{base} {top}");
    assert!(!w.room_bounding, "the curtain wall bounds rooms as a whole");
    assert!(s.model.types.wall[&w.type_name].curtain.is_none());
}

#[test]
fn a_panel_wall_takes_a_type_and_stays_out_of_every_join() {
    let mut s = session();
    let id = gridded(&mut s);
    let a =
        run(&mut s, "curtain_panel_wall", json!({"wall": id, "column": 0, "row": 0, "type": "Exterior - 300mm"}))["id"].as_u64().unwrap();
    assert_eq!(wall_of(&s, a).type_name, "Exterior - 300mm");
    let b = replaced(&mut s, id, 1, 0);
    // Square ends, whatever stands next to them.
    for x in [a, b] {
        let o = crate::walls::outline(&s.model, x);
        assert_eq!(o.len(), 4, "{o:?}");
    }
    // A plain wall ending on the curtain wall's line isn't joined to it either.
    let plain =
        run(&mut s, "wall", json!({"points": [[2000, -3000], [2000, 0]], "location": "centre", "height": 900}))["ids"][0].as_u64().unwrap();
    let cap = crate::walls::outline(&s.model, a);
    assert_eq!(cap.len(), 4);
    assert!(crate::walls::outline(&s.model, plain).len() <= 5);
}

#[test]
fn a_door_goes_in_a_panel_wall_but_not_in_the_curtain_wall() {
    let mut s = session();
    let id = tall(&mut s);
    assert!(fails(&mut s, "door", json!({"wall": id, "offset": 1000})).contains("panel"));
    let in_place = replaced(&mut s, id, 0, 0);
    run(&mut s, "door", json!({"wall": in_place, "offset": 900}));
    assert_eq!(s.model.elements.values().filter(|e| matches!(e, Element::Door(_))).count(), 1);
}

#[test]
fn a_panel_wall_follows_its_cell_after_every_command() {
    let mut s = session();
    let id = gridded(&mut s);
    let in_place = replaced(&mut s, id, 0, 0);
    // A wider mullion cuts it back.
    run(&mut s, "curtain_part", json!({"wall": id, "part": "vertical", "column": 1, "row": 0, "type": null}));
    assert!((wall_of(&s, in_place).end.0 - 2000.0).abs() < 1e-6, "{:?}", wall_of(&s, in_place).end);
    run(&mut s, "curtain_part", json!({"wall": id, "part": "vertical", "column": 1, "row": 0, "reset": true}));
    assert!((wall_of(&s, in_place).end.0 - 1975.0).abs() < 1e-6);
    // Moved with its wall, whichever way that is.
    let plane = curtain::grid_plane(&s.model, wall_of(&s, id));
    run(&mut s, "modify", json!({"id": id, "start": [0, 1000], "end": [4000, 1000]}));
    let w = wall_of(&s, in_place);
    assert!((w.start.1 - (1000.0 + plane)).abs() < 1e-6, "{:?}", w.start);
    // What it's told to be by hand doesn't last, as its cell says where it is.
    run(&mut s, "modify", json!({"id": in_place, "end": [500, 1000 + plane as i64]}));
    assert!((wall_of(&s, in_place).end.0 - 1975.0).abs() < 1e-6);
    // Its base and top follow the wall's.
    run(&mut s, "modify", json!({"id": id, "base_offset": 500}));
    let w = wall_of(&s, in_place).clone();
    assert!((s.model.base_z(&w) - 550.0).abs() < 1e-6, "{}", s.model.base_z(&w));
}

#[test]
fn a_cell_that_goes_removes_an_empty_wall_with_a_warning_and_refuses_with_a_door() {
    let mut s = session();
    let id = tall(&mut s);
    let empty = replaced(&mut s, id, 1, 0);
    let out = run(&mut s, "modify", json!({"id": id, "end": [2000, 0]}));
    assert!(s.model.elements.get(empty).is_none(), "gone");
    assert!(out["warning"].as_str().is_some_and(|w| w.contains(&empty.to_string())), "{out}");
    // Back to the length it had: the panel, not the wall.
    run(&mut s, "modify", json!({"id": id, "end": [4000, 0]}));
    assert!(panel_at(&layout_of(&s, id), 1, 0).is_some());
    // With a door in it the command that would lose the cell is refused.
    let held = replaced(&mut s, id, 1, 0);
    run(&mut s, "door", json!({"wall": held, "offset": 900}));
    let why = fails(&mut s, "modify", json!({"id": id, "end": [2000, 0]}));
    assert!(why.contains("door") && why.contains(&held.to_string()), "{why}");
}

#[test]
fn deleting_a_panel_wall_brings_the_panel_back_and_deleting_the_host_takes_it() {
    let mut s = session();
    let id = tall(&mut s);
    let in_place = replaced(&mut s, id, 0, 0);
    run(&mut s, "delete", json!({"ids": [in_place]}));
    assert!(panel_at(&layout_of(&s, id), 0, 0).is_some());
    let in_place = replaced(&mut s, id, 0, 0);
    let door = run(&mut s, "door", json!({"wall": in_place, "offset": 900}))["id"].as_u64().unwrap();
    run(&mut s, "delete", json!({"ids": [id]}));
    assert!(s.model.elements.get(in_place).is_none() && s.model.elements.get(door).is_none());
}

#[test]
fn a_cell_holds_one_wall_of_a_plain_type() {
    let mut s = session();
    let id = gridded(&mut s);
    let in_place = replaced(&mut s, id, 0, 0);
    let again = json!({"wall": id, "column": 0, "row": 0});
    assert!(fails(&mut s, "curtain_panel_wall", again).contains("already"));
    let curtain = json!({"wall": id, "column": 1, "row": 0, "type": "CW"});
    assert!(fails(&mut s, "curtain_panel_wall", curtain).contains("plain"));
    assert!(fails(&mut s, "curtain_panel_wall", json!({"wall": id, "column": 40, "row": 0})).contains("no such"));
    assert!(fails(&mut s, "copy", json!({"ids": [in_place], "by": [0, 5000]})).contains("already"));
    // Its host's type can't become plain under it.
    assert!(fails(&mut s, "modify", json!({"id": id, "type": "Generic - 200mm"})).contains("curtain"));
}

#[test]
fn edits_and_panel_walls_go_through_a_file_and_undo() {
    let mut s = session();
    let id = gridded(&mut s);
    run(&mut s, "curtain_part", json!({"wall": id, "part": "panel", "column": 1, "row": 0, "type": "Spandrel"}));
    let in_place = replaced(&mut s, id, 0, 0);
    let (text, _) = (s.model.to_json().unwrap(), ());
    let back = Model::read(&text).unwrap().0;
    assert_eq!(back.check(), Ok(()));
    let w = match back.elements.get(id) {
        Some(Element::Wall(w)) => w.clone(),
        _ => panic!(),
    };
    let l = curtain::layout(&back, &w);
    assert_eq!(part_type(&l, panel_at(&l, 1, 0).unwrap()), "Spandrel");
    assert!(panel_at(&l, 0, 0).is_none());
    assert!(matches!(back.elements.get(in_place), Some(Element::Wall(x)) if x.panel_of.is_some()));
    run(&mut s, "undo", json!({}));
    assert!(s.model.elements.get(in_place).is_none());
    assert!(panel_at(&layout_of(&s, id), 0, 0).is_some());
}

#[test]
fn ifc_writes_a_panel_wall_as_a_wall_with_its_door_in_place_of_a_plate() {
    let mut s = session();
    let id = tall(&mut s);
    let plates = crate::ifc::export(&s.model).matches("IFCPLATE(").count();
    let in_place = replaced(&mut s, id, 0, 0);
    run(&mut s, "door", json!({"wall": in_place, "offset": 900}));
    let f = crate::ifc::export(&s.model);
    assert_eq!(f.matches("IFCPLATE(").count(), plates - 1);
    assert_eq!(f.matches("IFCWALL(").count(), 1);
    assert_eq!(f.matches("IFCDOOR(").count(), 1);
}

#[test]
fn hostile_edits_change_nothing() {
    let mut s = session();
    let id = gridded(&mut s);
    for bad in [
        json!({"wall": id}),
        json!({"wall": id, "part": "panel"}),
        json!({"wall": id, "part": "panel", "column": "x", "row": 0, "type": "Glazed"}),
        json!({"wall": id, "part": "panel", "column": 1e300, "row": 0, "type": "Glazed"}),
        json!({"wall": id, "part": "panel", "column": 0, "row": 0}),
        json!({"wall": id, "part": 3, "column": 0, "row": 0, "type": "Glazed"}),
        json!({"wall": 999999, "part": "panel", "column": 0, "row": 0, "type": "Glazed"}),
    ] {
        fails(&mut s, "curtain_part", bad);
    }
    fails(&mut s, "curtain_panel_wall", json!({"wall": id, "column": i64::MAX, "row": i64::MIN}));
    fails(&mut s, "curtain_parts", json!({"wall": 999999}));
}

#[test]
fn a_copied_curtain_wall_brings_the_walls_in_its_cells_and_their_doors() {
    let mut s = session();
    let id = tall(&mut s);
    let in_place = replaced(&mut s, id, 0, 0);
    run(&mut s, "door", json!({"wall": in_place, "offset": 900}));
    let made = run(&mut s, "copy", json!({"ids": [id], "by": [0, 5000]}));
    assert_eq!(made["ids"].as_array().unwrap().len(), 3, "{made}");
    let walled: Vec<_> = s.model.elements.values().filter(|e| matches!(e, Element::Wall(w) if w.panel_of.is_some())).collect();
    assert_eq!(walled.len(), 2);
    assert_eq!(s.model.elements.values().filter(|e| matches!(e, Element::Door(_))).count(), 2);
    let copy = made["ids"][0].as_u64().unwrap();
    assert!(panel_at(&layout_of(&s, copy), 0, 0).is_none(), "its wall stands there");
}

#[test]
fn a_pasted_curtain_wall_brings_the_walls_in_its_cells_and_their_doors_as_a_copied_one_does() {
    let mut s = session();
    let id = tall(&mut s);
    let in_place = replaced(&mut s, id, 0, 0);
    run(&mut s, "door", json!({"wall": in_place, "offset": 900}));
    let copied = run(&mut s, "copy_to_clipboard", json!({"ids": [id], "view": 100000}));
    assert_eq!(copied["count"], 3, "{copied}");
    let made = run(&mut s, "paste", json!({"view": 100000, "by": [0, 5000]}));
    assert_eq!(made["ids"].as_array().unwrap().len(), 3, "{made}");
    let walled: Vec<_> = s.model.elements.values().filter(|e| matches!(e, Element::Wall(w) if w.panel_of.is_some())).collect();
    assert_eq!(walled.len(), 2);
    assert_eq!(s.model.elements.values().filter(|e| matches!(e, Element::Door(_))).count(), 2);
}

#[test]
fn removing_the_last_interior_grid_keeps_a_walls_edits() {
    let mut s = session();
    let id = gridded(&mut s);
    run(&mut s, "curtain_part", json!({"wall": id, "part": "panel", "column": 0, "row": 0, "type": "Spandrel"}));
    run(&mut s, "modify", json!({"id": id, "curtain": {"absorb_columns": true}}));
    let e = wall_of(&s, id).curtain.as_ref().unwrap();
    assert!(e.absorb_columns);
    assert_eq!(e.parts.len(), 1, "kept: {e:?}");
}

// What's under a point of a wall.

#[test]
fn what_is_at_a_point_is_its_mullions_then_its_cell() {
    use curtain::Address::{Cell, Horizontal, HorizontalGrid, Vertical, VerticalGrid};
    let mut s = session();
    let id = gridded(&mut s);
    let l = layout_of(&s, id);
    assert_eq!(l.at(1000.0, 500.0, 50.0), [Cell { column: 0, row: 0 }]);
    assert_eq!(l.at(2000.0, 500.0, 50.0), [Vertical { column: 1, row: 0 }, VerticalGrid { column: 1, row: 0 }, Cell { column: 1, row: 0 }]);
    assert_eq!(
        l.at(1000.0, 1000.0, 50.0),
        [Horizontal { column: 0, row: 1 }, HorizontalGrid { column: 0, row: 1 }, Cell { column: 0, row: 1 }]
    );
    // At a crossing, both with their grids; at the wall's far end, the border past the last column; off the wall, nothing.
    assert_eq!(l.at(2000.0, 1000.0, 50.0).len(), 5);
    assert_eq!(l.at(3990.0, 500.0, 50.0), [Vertical { column: 2, row: 0 }, Cell { column: 1, row: 0 }]);
    assert!(l.at(5000.0, 500.0, 50.0).is_empty());
    // A place with nothing in it can still be picked, to give it a part again.
    run(&mut s, "curtain_part", json!({"wall": id, "part": "panel", "column": 0, "row": 0, "type": null}));
    assert_eq!(layout_of(&s, id).at(1000.0, 500.0, 50.0), [Cell { column: 0, row: 0 }]);
}

#[test]
fn a_places_extent_is_its_parts_or_its_span() {
    use curtain::Address::{Cell, Vertical};
    let mut s = session();
    let id = gridded(&mut s);
    let [u0, u1, v0, v1] = layout_of(&s, id).extent(Cell { column: 0, row: 0 }).unwrap();
    assert_eq!([u0, u1, v0, v1], [50.0, 1975.0, 50.0, 975.0], "the panel");
    run(&mut s, "curtain_part", json!({"wall": id, "part": "panel", "column": 0, "row": 0, "type": null}));
    assert_eq!(layout_of(&s, id).extent(Cell { column: 0, row: 0 }), Some([0.0, 2000.0, 0.0, 1000.0]), "its cell");
    run(&mut s, "curtain_part", json!({"wall": id, "part": "vertical", "column": 1, "row": 0, "type": null}));
    assert_eq!(layout_of(&s, id).extent(Vertical { column: 1, row: 0 }), Some([1975.0, 2025.0, 0.0, 1000.0]), "its line");
    assert_eq!(layout_of(&s, id).extent(Vertical { column: 40, row: 0 }), None);
}

#[test]
fn a_ray_finds_where_it_meets_the_walls_plane() {
    let mut s = session();
    let id = gridded(&mut s);
    let w = wall_of(&s, id).clone();
    let plane = curtain::grid_plane(&s.model, &w);
    // Straight through, from in front, at 1 m along and 2.5 m up.
    let at = curtain::on_plane(&s.model, &w, [1000.0, plane + 5000.0, 2500.0], [1000.0, plane - 5000.0, 2500.0]).unwrap();
    assert!((at.0 - 1000.0).abs() < 1e-6 && (at.1 - 2500.0).abs() < 1e-6, "{at:?}");
    // Along the plane, it never does.
    assert!(curtain::on_plane(&s.model, &w, [0.0, plane, 0.0], [10.0, plane, 0.0]).is_none());
}

#[test]
fn insert_from_file_brings_a_curtain_wall_with_its_edits_and_panel_walls() {
    let mut from = session();
    let id = tall(&mut from);
    run(&mut from, "curtain_part", json!({"wall": id, "part": "panel", "column": 1, "row": 0, "type": "Spandrel"}));
    let in_place = replaced(&mut from, id, 0, 0);
    let file = std::env::temp_dir().join(format!("bimcraft-curtain-{}-panelwall.bimcraft", std::process::id()));
    std::fs::write(&file, from.model.to_json().unwrap()).unwrap();
    let mut s = session();
    let path = file.to_string_lossy().to_string();
    run(&mut s, "insert", json!({"path": path, "ids": [id, in_place]}));
    let _ = std::fs::remove_file(&file);
    let host = s.model.elements.iter().find_map(|(i, e)| matches!(e, Element::Wall(w) if w.type_name == "Tall").then_some(*i)).unwrap();
    let l = layout_of(&s, host);
    assert_eq!(part_type(&l, panel_at(&l, 1, 0).unwrap()), "Spandrel");
    assert!(panel_at(&l, 0, 0).is_none(), "its wall stands there: {:?}", l.walls);
    assert_eq!(l.walls.len(), 1);
}

// Where a mullion ends at a crossing.

/// Whether a mullion covers a point of the wall's face.
fn covered(l: &Layout, along: f64, up: f64) -> bool {
    l.parts.iter().filter(|p| l.shapes[p.shape as usize].kind == PartKind::Mullion).any(|p| {
        let [du, dv, _] = l.shapes[p.shape as usize].size.map(|x| x / 2.0);
        (along - p.centre[0]).abs() <= du && (up - p.centre[1]).abs() <= dv
    })
}

#[test]
fn a_mullion_that_ends_at_a_crossing_leaves_no_notch() {
    let mut s = session();
    grid(&mut s, "T", &[2000.0], &[1000.0], json!({}));
    let id = wall(&mut s, "T", 4000.0, 2000.0);
    // The vertical above the crossing taken away: the one below ends there, and the horizontals stop at it.
    run(&mut s, "curtain_part", json!({"wall": id, "part": "vertical", "column": 1, "row": 1, "type": null}));
    let l = layout_of(&s, id);
    assert!(covered(&l, 2000.0, 1010.0), "the crossing is whole");
    let v = size_of(&l, curtain::Address::Vertical { column: 1, row: 0 });
    assert_eq!(v[1], 1025.0, "it runs on to the horizontal's far face");
}

#[test]
fn a_butt_corner_of_mullions_leaves_no_notch_whichever_runs_through() {
    let mut s = session();
    let edge = json!({"type": "50 x 150"});
    let nothing = json!({"left": null, "right": null, "bottom": null, "top": null});
    for (name, continuous, vertical, horizontal) in [("A", "vertical", 1025.0, 975.0), ("B", "horizontal", 975.0, 1025.0)] {
        grid(
            &mut s,
            name,
            &[1000.0, 3000.0],
            &[1000.0, 2000.0],
            json!({
                "vertical": [[null, edge], [null, null]],
                "horizontal": [[null, null], [edge, null]],
                "borders": nothing,
                "continuous": continuous,
            }),
        );
        let l = built(&mut s, name, 4000.0, 3000.0);
        for (along, up) in [(990.0, 990.0), (1010.0, 1010.0), (990.0, 1010.0), (1010.0, 990.0)] {
            assert!(covered(&l, along, up), "{name}: ({along}, {up}) in {:?}", l.parts);
        }
        assert_eq!(size_of(&l, curtain::Address::Vertical { column: 1, row: 0 })[1], vertical, "{name}");
        assert_eq!(size_of(&l, curtain::Address::Horizontal { column: 0, row: 1 })[0], horizontal, "{name}");
    }
}

// Schedules and Object Styles.

#[test]
fn a_curtain_panel_schedule_lists_each_panel_and_counts_them_by_type_and_size() {
    let mut s = session();
    let id = gridded(&mut s);
    run(&mut s, "curtain_part", json!({"wall": id, "part": "panel", "column": 1, "row": 0, "type": "Spandrel"}));
    let t = run(&mut s, "schedule", json!({"name": "Panels", "category": "curtainpanel"}));
    let rows = t["rows"].as_array().unwrap();
    assert_eq!(
        rows.len(),
        layout_of(&s, id).parts.iter().filter(|p| layout_of(&s, id).shapes[p.shape as usize].kind == PartKind::Panel).count(),
        "{t}"
    );
    let headings: Vec<&str> = t["columns"]
        .as_array()
        .unwrap_or_else(|| panic!("{t}"))
        .iter()
        .map(|c| c.as_str().or(c["heading"].as_str()).unwrap_or_else(|| panic!("{c}")))
        .collect();
    assert_eq!(headings, ["Type", "Width", "Height", "Area (m²)", "Wall"], "{t}");
    // One row names the Spandrel, 1925 wide and 925 tall, in that wall.
    let spandrel = rows.iter().find(|r| r[0] == "Spandrel").unwrap();
    assert_eq!((spandrel[1].as_f64(), spandrel[2].as_f64(), spandrel[4].as_f64()), (Some(1925.0), Some(925.0), Some(id as f64)), "{t}");
    // Grouped, the same size and type are one row with a count.
    let g = run(
        &mut s,
        "schedule",
        json!({"name": "By size", "category": "curtainpanel", "fields": ["Type", "Width", "Height", "Count"], "sort": ["Type", "Width", "Height"], "grouped": true}),
    );
    let row = g["rows"].as_array().unwrap().iter().find(|r| r[0] == "Spandrel").unwrap().clone();
    assert_eq!(row[3].as_f64(), Some(1.0), "{g}");
    let glazed: u64 = g["rows"].as_array().unwrap().iter().filter(|r| r[0] == "Glazed").map(|r| r[3].as_f64().unwrap() as u64).sum();
    assert_eq!(glazed, rows.len() as u64 - 1, "{g}");
}

#[test]
fn a_mullion_schedule_gives_each_ones_length() {
    let mut s = session();
    let id = gridded(&mut s);
    let t = run(&mut s, "schedule", json!({"name": "Mullions", "category": "mullion"}));
    let rows = t["rows"].as_array().unwrap();
    assert_eq!(rows.len(), mullions(&layout_of(&s, id)).len(), "{t}");
    let headings: Vec<&str> = t["columns"]
        .as_array()
        .unwrap_or_else(|| panic!("{t}"))
        .iter()
        .map(|c| c.as_str().or(c["heading"].as_str()).unwrap_or_else(|| panic!("{c}")))
        .collect();
    assert_eq!(headings, ["Type", "Length", "Wall"], "{t}");
    assert!(rows.iter().all(|r| r[0] == "50 x 150" && r[1].as_f64().unwrap() > 0.0 && r[2].as_f64() == Some(id as f64)), "{t}");
    // A vertical's length is up the wall: a horizontal's, along it.
    assert!(rows.iter().any(|r| r[1].as_f64() == Some(1000.0)), "{t}");
    assert!(rows.iter().any(|r| r[1].as_f64() == Some(1925.0)), "{t}");
}

#[test]
fn a_part_replaced_by_a_wall_leaves_the_panel_schedule() {
    let mut s = session();
    let id = gridded(&mut s);
    let before = run(&mut s, "schedule", json!({"name": "P", "category": "curtainpanel"}))["rows"].as_array().unwrap().len();
    replaced(&mut s, id, 0, 0);
    let after = run(&mut s, "schedule", json!({"name": "P", "category": "curtainpanel"}))["rows"].as_array().unwrap().len();
    assert_eq!(after, before - 1);
}

#[test]
fn panels_and_mullions_have_object_styles_of_their_own_which_plans_draw_in() {
    let mut s = session();
    let all = run(&mut s, "object_styles", json!({}));
    let row = |all: &Value, c: &str| all["categories"].as_array().unwrap().iter().find(|r| r["category"] == c).cloned();
    assert!(row(&all, "mullion").is_some() && row(&all, "curtainpanel").is_some(), "{all}");
    assert_eq!(s.model.object_style("mullion").cut, s.model.object_style("wall").cut, "they start as what a wall's cut is");
    grid(&mut s, "CW", &[2000.0], &[3000.0], json!({}));
    wall(&mut s, "CW", 4000.0, 3000.0);
    let level = s.model.levels()[0].0;
    let pens = |s: &Session| -> std::collections::BTreeSet<u8> {
        crate::render::plan(&s.model, level, 1600, 400).pens.iter().flatten().map(|p| p.0).collect()
    };
    run(&mut s, "object_styles", json!({"categories": {"mullion": {"cut": 13}}}));
    assert!(pens(&s).contains(&13), "the mullions: {:?}", pens(&s));
    run(&mut s, "object_styles", json!({"categories": {"mullion": {"cut": 10}, "curtainpanel": {"cut": 14}}}));
    assert!(pens(&s).contains(&14) && !pens(&s).contains(&13), "the panels: {:?}", pens(&s));
    // A part's pens are no wall's, and a bad one is refused as any is.
    assert_ne!(s.model.object_style("wall").cut.0, 14);
    assert!(fails(&mut s, "object_styles", json!({"categories": {"mullion": {"cut": 17}}})).contains("0 (a hairline)"));
}

// ---------- panels and mullions apart in a view ----------

#[test]
fn panels_and_mullions_are_rows_under_walls_that_a_view_hides() {
    let sub = crate::graphics::sub("mullion").unwrap();
    assert_eq!(sub.parent, "wall");
    assert_eq!(crate::graphics::sub("curtainpanel").unwrap().parent, "wall");
    // Framing (a wall framed by rules, #467) is a subcategory of walls too: these two are among them.
    let subs: Vec<&str> = crate::graphics::subcategories("wall").map(|s| s.key).collect();
    assert!(subs.contains(&"curtainpanel") && subs.contains(&"mullion"), "{subs:?}");
    let mut s = session();
    let level = s.model.levels()[0].0;
    run(&mut s, "graphics", json!({"view": level, "categories": {"mullion": {"hidden": true}}}));
    let g = crate::graphics::graphics_of(&s.model, level).unwrap();
    assert!(g.hides("mullion") && !g.hides("curtainpanel") && !g.hides("wall"));
    run(&mut s, "graphics", json!({"view": level, "categories": {"mullion": {"hidden": false}, "wall": {"hidden": true}}}));
    let g = crate::graphics::graphics_of(&s.model, level).unwrap();
    assert!(g.hides("mullion") && g.hides("curtainpanel"), "with their category");
}

#[test]
fn a_plan_hides_panels_and_mullions_apart_and_draws_a_mullion_in_its_row_s_pens() {
    use crate::geom::P2;
    let mut s = session();
    grid(&mut s, "CW", &[2000.0], &[3000.0], json!({}));
    let id = wall(&mut s, "CW", 6000.0, 3000.0);
    let plane = curtain::grid_plane(&s.model, wall_of(&s, id));
    let level = s.model.levels()[0].0;
    let dark = |c: (u8, u8, u8)| c.0 < 200 && c.1 < 200 && c.2 < 200;
    let lines = |s: &Session| crate::render::plan(&s.model, level, 1600, 400).prims.len();
    let all = lines(&s);
    run(&mut s, "graphics", json!({"view": level, "categories": {"mullion": {"hidden": true}}}));
    assert!(!dark(plan_pixel(&s, P2(2000.0, plane))), "no mullion");
    let without = lines(&s);
    assert!(without < all, "{without} of {all}");
    let d = crate::render::plan(&s.model, level, 1600, 400);
    assert_eq!(d.pick(d.view.px(P2(1000.0, plane)), 4.0), Some(id), "the panels still pick the wall");
    run(&mut s, "graphics", json!({"view": level, "categories": {"mullion": {"hidden": false}, "curtainpanel": {"hidden": true}}}));
    assert!(dark(plan_pixel(&s, P2(2000.0, plane))), "the mullion is back");
    let d = crate::render::plan(&s.model, level, 1600, 400);
    assert_ne!(d.pick(d.view.px(P2(1000.0, plane)), 1.0), Some(id), "no panel there");
    // A row's own fill, then its lines.
    let row = json!({"hidden": false, "cut": {"fill": [0, 200, 0]}});
    run(&mut s, "graphics", json!({"view": level, "categories": {"curtainpanel": {"hidden": false}, "mullion": row}}));
    let c = plan_pixel(&s, P2(2000.0, plane));
    assert!(c.1 > c.0 && c.1 > c.2, "its fill: {c:?}");
    let row = json!({"cut": {"color": [0, 0, 220], "weight": 13}});
    run(&mut s, "graphics", json!({"view": level, "categories": {"mullion": row}}));
    let d = crate::render::plan(&s.model, level, 1600, 400);
    assert!(d.pens.iter().flatten().any(|p| p.0 == 13), "its weight");
    assert_eq!(plan_pixel(&s, P2(2000.0, plane)), (0, 0, 220), "its line colour, as wide as that pen draws");
}

#[test]
fn a_section_and_an_elevation_hide_panels_and_mullions_apart() {
    let mut s = session();
    grid(&mut s, "CW", &[2000.0], &[3000.0], json!({}));
    wall(&mut s, "CW", 6000.0, 3000.0);
    // One line that cuts the wall square, looking along it, and one that sees its whole face.
    let across = run(&mut s, "section", json!({"start": [1000, -2000], "end": [1000, 2000]}))["id"].as_u64().unwrap() as crate::model::Id;
    let front = run(&mut s, "section", json!({"start": [-500, -2000], "end": [6500, -2000]}))["id"].as_u64().unwrap() as crate::model::Id;
    let inked = |s: &Session, id: crate::model::Id| {
        let view = crate::render::section_fit(&s.model, id, 800, 500);
        let d = crate::render::section(&s.model, id, view);
        let image = crate::render::section_picture(&s.model, id, view, &[]).unwrap();
        let dark = image.rgba.chunks(4).filter(|p| p[0] < 128).count();
        (dark, d.prims.len())
    };
    let (face, cut) = (inked(&s, front), inked(&s, across));
    assert!(face.0 > 0 && cut.1 > 0, "{face:?} {cut:?}");
    let categories = json!({"curtainpanel": {"hidden": true}});
    run(&mut s, "graphics", json!({"view": across, "categories": categories}));
    assert!(inked(&s, across).1 < cut.1, "the panel cut no more: {:?} of {cut:?}", inked(&s, across));
    run(&mut s, "graphics", json!({"view": front, "categories": {"mullion": {"hidden": true}}}));
    assert!(inked(&s, front).0 < face.0, "fewer lines with the mullions gone");
}

// ---------- Fit Evenly ----------

#[test]
fn fit_evenly_shares_the_length_among_whole_modules_in_their_proportions() {
    let d = |segments: Vec<f64>, justify| curtain::Direction { segments, fit: Fit::Evenly, justify, offsets: Vec::new() };
    // 4300 is nearest four modules of 1000: each takes 1075, and nothing is cut.
    let spans = curtain::divide(&d(vec![1000.0], Justify::Start), 4300.0);
    assert_eq!(
        spans.iter().map(|s| (s.from, s.to)).collect::<Vec<_>>(),
        [(0.0, 1075.0), (1075.0, 2150.0), (2150.0, 3225.0), (3225.0, 4300.0)]
    );
    assert!(spans.iter().all(|s| s.whole));
    // 7000 is nearest five of 1500: 1400 each, shared 900 to 600.
    let spans = curtain::divide(&d(vec![900.0, 600.0], Justify::Start), 7000.0);
    assert_eq!(spans.len(), 10);
    for (i, s) in spans.iter().enumerate() {
        let want = if i % 2 == 0 { 840.0 } else { 560.0 };
        assert!((s.to - s.from - want).abs() < 1e-6, "{i}: {} wide", s.to - s.from);
        assert_eq!(s.seg, i % 2);
        assert_eq!(s.index, i as i64);
    }
    assert_eq!(spans.last().unwrap().to, 7000.0, "it ends on the wall's end exactly");
    // Whichever way it's justified: there's nothing over to place.
    for justify in [Justify::Centre, Justify::CentreLine, Justify::End] {
        assert_eq!(
            curtain::divide(&d(vec![900.0, 600.0], justify), 7000.0),
            curtain::divide(&d(vec![900.0, 600.0], Justify::Start), 7000.0)
        );
    }
    // Shorter than half a module, one module is all it can be.
    let spans = curtain::divide(&d(vec![1000.0], Justify::Start), 300.0);
    assert_eq!(spans.iter().map(|s| (s.from, s.to)).collect::<Vec<_>>(), [(0.0, 300.0)]);
}

#[test]
fn a_wall_fit_evenly_keeps_its_length_and_moves_its_lines_as_it_changes() {
    let mut s = Session::new();
    run(
        &mut s,
        "type",
        json!({"category": "wall", "name": "Even", "curtain": {"columns": {"segments": [1000], "fit": "evenly"}, "rows": {"segments": [1000]}}}),
    );
    let made = run(&mut s, "wall", json!({"points": [[0, 0], [4300, 0]], "type": "Even", "height": 3000}));
    let id = made["ids"][0].as_u64().unwrap();
    assert!(made.get("adjusted").is_none(), "the length stands: {made}");
    assert!(made.get("warning").is_none(), "nothing is malformed: {made}");
    let widths = |s: &Session| {
        let Some(Element::Wall(w)) = s.model.elements.get(id) else { panic!("no wall") };
        curtain::layout(&s.model, w).columns.iter().map(|c| c.to - c.from).collect::<Vec<_>>()
    };
    assert_eq!(widths(&s), [1075.0; 4]);
    run(&mut s, "modify", json!({"id": id, "end": [5000, 0]}));
    assert_eq!(widths(&s), [1000.0; 5]);
}

#[test]
fn a_segment_fit_evenly_too_small_for_a_panel_says_so_as_a_cut_one_does() {
    let mut s = Session::new();
    run(
        &mut s,
        "type",
        json!({"category": "wall", "name": "Even", "curtain": {"columns": {"segments": [1000, 200], "fit": "evenly"}, "rows": {"segments": [1000]}}}),
    );
    let made = run(&mut s, "wall", json!({"points": [[0, 0], [400, 0]], "type": "Even", "height": 3000}));
    let id = made["ids"][0].as_u64().unwrap();
    let Some(Element::Wall(w)) = s.model.elements.get(id) else { panic!("no wall") };
    assert!(!curtain::layout(&s.model, w).malformed.is_empty());
}

// ---------- rows anchored to levels ----------

fn row_lines(s: &Session, id: u64) -> Vec<f64> {
    layout_of(s, id).rows.iter().skip(1).map(|r| (r.from * 1000.0).round() / 1000.0).collect()
}

fn anchored(s: &mut Session, rows: Value) -> u64 {
    let curtain = json!({"columns": {"segments": [1000]}, "rows": rows, "anchor_rows": true});
    run(s, "type", json!({"category": "wall", "name": "Floors", "curtain": curtain}));
    wall(s, "Floors", 3000.0, 8000.0)
}

#[test]
fn anchored_rows_start_their_pattern_again_at_each_level_the_wall_passes() {
    let mut s = Session::new();
    let level = run(&mut s, "level", json!({"elevation": 3500}))["id"].as_u64().unwrap();
    let id = anchored(&mut s, json!({"segments": [1000]}));
    assert_eq!(row_lines(&s, id), [1000.0, 2000.0, 3000.0, 3500.0, 4500.0, 5500.0, 6500.0, 7500.0]);
    // Each row has an index of its own, for what's edited on it.
    let rows: Vec<i64> = layout_of(&s, id).rows.iter().map(|r| r.index).collect();
    assert_eq!(rows.iter().collect::<std::collections::HashSet<_>>().len(), rows.len());
    // A level moved takes its line with it, and undo brings it back.
    run(&mut s, "modify", json!({"id": level, "elevation": 4000}));
    assert!(row_lines(&s, id).contains(&4000.0) && !row_lines(&s, id).contains(&3500.0));
    s.execute("undo", &json!({})).unwrap();
    assert!(row_lines(&s, id).contains(&3500.0));
    // A level above the wall, or at its top, is none of its business.
    run(&mut s, "level", json!({"elevation": 8000}));
    run(&mut s, "level", json!({"elevation": 9000}));
    assert_eq!(row_lines(&s, id), [1000.0, 2000.0, 3000.0, 3500.0, 4500.0, 5500.0, 6500.0, 7500.0]);
    // One more within it is.
    run(&mut s, "level", json!({"elevation": 6000}));
    assert_eq!(row_lines(&s, id), [1000.0, 2000.0, 3000.0, 3500.0, 4500.0, 5500.0, 6000.0, 7000.0]);
}

#[test]
fn rows_fit_evenly_between_levels_fill_each_storey() {
    let mut s = Session::new();
    // A new project has its Level 2: moved up, it's the only one the wall passes.
    let level = s.model.levels()[1].0;
    run(&mut s, "modify", json!({"id": level, "elevation": 3600}));
    let id = anchored(&mut s, json!({"segments": [1000], "fit": "evenly"}));
    // 3600 in four rows of 900; 4400 in four of 1100.
    assert_eq!(row_lines(&s, id), [900.0, 1800.0, 2700.0, 3600.0, 4700.0, 5800.0, 6900.0]);
    assert!(layout_of(&s, id).malformed.is_empty());
}

#[test]
fn turning_the_anchor_off_gives_the_plain_rows_back_and_a_plain_type_ignores_levels() {
    let mut s = Session::new();
    run(&mut s, "level", json!({"elevation": 3500}));
    let id = anchored(&mut s, json!({"segments": [1000]}));
    let plain = |s: &Session| (1..8).map(|k| f64::from(k) * 1000.0).eq(row_lines(s, id));
    assert!(!plain(&s));
    let curtain = json!({"columns": {"segments": [1000]}, "rows": {"segments": [1000]}});
    run(&mut s, "type", json!({"category": "wall", "name": "Floors", "curtain": curtain}));
    assert!(plain(&s), "{:?}", row_lines(&s, id));
    assert!(wall_of(&s, id).curtain.is_none(), "it holds nothing it doesn't need");
}

#[test]
fn a_storey_s_short_last_row_is_malformed_and_taken_in_by_the_row_below_it() {
    let mut s = Session::new();
    run(&mut s, "level", json!({"elevation": 3100}));
    let id = anchored(&mut s, json!({"segments": [1000]}));
    assert!(!layout_of(&s, id).malformed.is_empty(), "100 between the mullions holds no panel");
    run(&mut s, "modify", json!({"id": id, "curtain": {"absorb_rows": true}}));
    assert!(layout_of(&s, id).malformed.is_empty());
    let lines = row_lines(&s, id);
    assert!(!lines.contains(&3000.0) && lines.contains(&3100.0), "{lines:?}");
}

#[test]
fn anchored_rows_go_through_a_file() {
    let mut s = Session::new();
    run(&mut s, "level", json!({"elevation": 3500}));
    let id = anchored(&mut s, json!({"segments": [1000]}));
    let (back, _) = Model::read(&s.model.to_json().unwrap()).unwrap();
    let Some(Element::Wall(w)) = back.elements.get(id) else { panic!("no wall") };
    assert_eq!(curtain::layout(&back, w).rows.len(), layout_of(&s, id).rows.len());
}

/// The window asks about a wall an edit has just left malformed. It lays out again only the walls the edit touched and those
/// meeting their ends, where they were and where they are; its twin lays out every wall and holds it to the same answer.
#[test]
fn the_malformed_walls_follow_an_edit_by_what_it_touched() {
    let mut s = session();
    grid(&mut s, "CW", &[1000.0], &[3000.0], json!({}));
    let ids = |out: Value| out["ids"].as_array().unwrap().iter().map(|v| v.as_u64().unwrap()).collect::<Vec<_>>();
    let a = ids(run(&mut s, "wall", json!({"points": [[0, 0], [3100, 0]], "type": "CW", "height": 3000})))[0];
    let b = ids(run(&mut s, "wall", json!({"points": [[3100, 0], [3100, 3000]], "type": "CW", "height": 3000})))[0];
    let mut seen = std::sync::Arc::clone(&s.model);
    let mut known: std::collections::BTreeSet<u64> = curtain::malformed_walls(&seen).into_iter().collect();
    let steps = [
        json!(["move", {"ids": [b], "by": [0, 2000]}]),
        json!(["move", {"ids": [b], "by": [0, -2000]}]),
        json!(["modify", {"id": a, "curtain": {"absorb_columns": true}}]),
        json!(["wall", {"points": [[0, 0], [0, 3100]], "type": "CW", "height": 3000}]),
        json!(["delete", {"ids": [b]}]),
        json!(["undo", {}]),
        json!(["level", {"name": "Level 3", "elevation": 9000}]),
    ];
    for step in steps {
        run(&mut s, step[0].as_str().unwrap(), step[1].clone());
        known = curtain::malformed_since(&s.model, &seen, &known).into_iter().collect();
        seen = std::sync::Arc::clone(&s.model);
    }
    assert_eq!(known.into_iter().collect::<Vec<_>>(), curtain::malformed_walls(&s.model));
}
