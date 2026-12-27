//! Annotate > Region: filled and masking regions sketched in the plan, their type and boundary in the Options Bar and
//! Properties; Manage > Fill Patterns: the region types and fill patterns, edited as a draft and applied as one step.

use super::*;
use bimcraft_core::fills::{HatchLine, Target};

fn rectangle(h: &mut Harness<BimApp>, a: P2, b: P2) {
    press(h, "Rectangle");
    click(h, a);
    click(h, b);
}

#[test]
fn a_filled_region_is_sketched_in_the_options_bars_type_and_line_style_any_number_of_loops() {
    let mut h = app(BOX);
    press(&mut h, "Annotate");
    press(&mut h, "Filled Region");
    assert!(h.query_by_label("Modify | Create Filled Region Boundary").is_some());
    // The type is the Type Selector's alone; the Options Bar has the line style.
    assert!(h.query_by_role_and_label(Role::ComboBox, "Region Type").is_none());
    press(&mut h, "Type Selector");
    press(&mut h, "Crosshatch");
    choose(&mut h, "Line Style", "<Invisible lines>");
    rectangle(&mut h, P2(1000.0, 1000.0), P2(3000.0, 3000.0));
    rectangle(&mut h, P2(5000.0, 1000.0), P2(7000.0, 2000.0));
    press(&mut h, "Finish Edit Mode");
    let regions = ids(&h, "region");
    assert_eq!(regions.len(), 1, "{}", h.state().status.text);
    let r = regions[0];
    assert_eq!((field(&h, r, "type"), field(&h, r, "line_style")), (json!("Crosshatch"), json!(null)));
    assert_eq!(field(&h, r, "area_m2"), json!(6.0), "two loops, one region");
    assert_eq!(h.state().selection, vec![r]);
    // Its type only in the Type Selector, its lines in Properties; its sketch with Edit Boundary.
    press(&mut h, "Modify | Filled Regions");
    assert!(h.query_by_role_and_label(Role::ComboBox, "Region Type").is_none(), "type is only in the Type Selector");
    press(&mut h, "Type Selector");
    press(&mut h, "Sand");
    choose(&mut h, "Line Style", "Wide Lines");
    assert_eq!((field(&h, r, "type"), field(&h, r, "line_style")), (json!("Sand"), json!("Wide Lines")));
    press(&mut h, "Edit Boundary");
    assert_eq!(h.state().sketch.as_ref().map(|s| s.lines.len()), Some(8));
    press(&mut h, "Cancel Edit Mode");
}

#[test]
fn a_masking_region_starts_in_masking_with_its_lines_unseen_and_fr_starts_a_filled_one() {
    // Wide: at 1280 the Annotate tab's last panels hand their tools over to their lists.
    let mut h = wide(BOX);
    press(&mut h, "Annotate");
    press_in_panel(&mut h, "Region", "Masking Region");
    assert!(h.query_by_label("Modify | Create Masking Region Boundary").is_some());
    rectangle(&mut h, P2(-500.0, 2000.0), P2(1500.0, 4000.0));
    press(&mut h, "Finish Edit Mode");
    let r = ids(&h, "region")[0];
    assert_eq!((field(&h, r, "type"), field(&h, r, "line_style")), (json!("Masking"), json!(null)));
    key(&mut h, Key::Escape);
    shortcut(&mut h, "FR");
    assert!(h.query_by_label("Modify | Create Filled Region Boundary").is_some());
}

#[test]
fn fill_patterns_are_made_and_changed_in_one_step_and_the_region_types_that_fill_with_them_follow() {
    let mut h = app(BOX);
    annotation(&mut h, "Fill Patterns");
    assert!(h.state().fill_patterns_dialog.is_some());
    // A simple pattern of its own: 30°, 3 mm, crosshatched.
    press(&mut h, "New Pattern");
    press(&mut h, "Simple Lines");
    type_into(&mut h, "Pattern 1: Name", "Lattice");
    // Its lines in Edit Lines: 30° and 120°, 3 mm apart; no columns of a simple pattern in the list.
    assert!(h.query_by_label("Lattice: Angle").is_none() && h.query_by_label("Lattice: Crosshatch").is_none());
    press(&mut h, "Lattice: Edit Lines");
    assert!(h.query_by_label("Lattice line 1: Shift").is_none() && h.query_by_label("Lattice line 1: Dashes").is_none(), "whole lines");
    type_into(&mut h, "Lattice line 1: Angle", "30");
    type_into(&mut h, "Lattice line 1: Spacing", "3");
    press(&mut h, "Add Line");
    type_into(&mut h, "Lattice line 2: Angle", "120");
    type_into(&mut h, "Lattice line 2: Spacing", "3");
    let steps = h.state().session.history().len();
    press(&mut h, "OK");
    assert!(h.state().fill_patterns_dialog.is_none(), "{}", h.state().status.text);
    let m = &h.state().session.model;
    assert_eq!(m.fill_patterns["Lattice"].target, Target::Drafting);
    assert_eq!(m.fill_patterns["Lattice"].lines, vec![HatchLine::simple(30.0, 3.0), HatchLine::simple(120.0, 3.0)]);
    assert_eq!(h.state().session.history().len(), steps + 1);
    assert_eq!(h.state().session.history().last(), Some(&"Fill Patterns"));
    // A type filling with it follows its new name.
    h.state_mut().session.execute("filled_region_type", &json!({"name": "Lattice Red", "foreground": "Lattice"})).unwrap();
    h.run();
    annotation(&mut h, "Fill Patterns");
    type_into(&mut h, "Lattice: Name", "Trellis");
    press(&mut h, "OK");
    assert_eq!(h.state().session.model.region_types["Lattice Red"].foreground.as_deref(), Some("Trellis"));
}

#[test]
fn patterns_come_in_from_a_pat_file_go_out_to_one_and_a_custom_one_is_kept_as_it_came() {
    let dir = std::env::temp_dir().join(format!("bimcraft-ui-pat-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("in.pat");
    std::fs::write(
        &file,
        ";%UNITS=MM\n*Herringbone\n;%TYPE=MODEL\n45, 0,0, 0,100, 200,-200\n135, 0,0, 0,100, 200,-200\n*Flat\n0,0,0,0,0\n",
    )
    .unwrap();
    let mut h = app(BOX);
    annotation(&mut h, "Fill Patterns");
    h.state_mut().import_patterns(&file);
    h.run();
    assert!(h.query_by_label_contains("Flat").is_some(), "what was left out is said in the dialog");
    // A custom pattern is kept as it came: it has no Edit Lines.
    assert!(h.query_by_label("Herringbone: Edit Lines").is_none());
    press(&mut h, "OK");
    let m = &h.state().session.model;
    let p = &m.fill_patterns["Herringbone"];
    assert_eq!(p.target, Target::Model);
    assert_eq!(p.lines.len(), 2);
    assert_eq!(p.lines[1].dashes, [200.0, -200.0]);
    // And out to a file, read back the same.
    let out = dir.join("out");
    let drafted: Vec<(String, bimcraft_core::fills::FillPattern)> = m.fill_patterns.iter().map(|(n, p)| (n.clone(), p.clone())).collect();
    h.state_mut().export_patterns(&out, &drafted);
    let back = bimcraft_core::pat::read_file(&dir.join("out.pat")).unwrap();
    assert!(back.patterns.iter().any(|(n, q)| n == "Herringbone" && q == &h.state().session.model.fill_patterns["Herringbone"]));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn align_moves_a_regions_model_pattern_onto_the_line_picked_first() {
    let square = r#"[[[1000,1000],[4000,1000]],[[4000,1000],[4000,4000]],[[4000,4000],[1000,4000]],[[1000,4000],[1000,1000]]]"#;
    let mut h = app(&format!(
        "{BOX}\nfilled_region_type {{\"name\": \"Tiles\", \"foreground\": \"Tile 300\"}}\nfilled_region {{\"sketch\": {square}, \"type\": \"Tiles\", \"line_style\": null}}\ndetail_line {{\"start\": [500, 1000], \"end\": [500, 5000]}}"
    ));
    let region = ids(&h, "region")[0];
    shortcut(&mut h, "AL");
    click(&mut h, P2(500.0, 3000.0));
    // A tile line, 2100 mm east: the pattern moves 1600 mm west.
    click(&mut h, P2(2100.0, 2500.0));
    assert_eq!(field(&h, region, "pattern_origin"), json!([-1600.0, 0.0]));
    assert_eq!(h.state().tool, Tool::Align(None));
}

#[test]
fn align_on_a_pattern_asks_the_core_where_it_starts_and_says_what_the_core_refuses() {
    let square = r#"[[[1000,1000],[4000,1000]],[[4000,1000],[4000,4000]],[[4000,4000],[1000,4000]],[[1000,4000],[1000,1000]]]"#;
    let mut h = app(&format!(
        "{BOX}\nfilled_region_type {{\"name\": \"Tiles\", \"foreground\": \"Tile 300\"}}\nfilled_region {{\"sketch\": {square}, \"type\": \"Tiles\", \"line_style\": null}}"
    ));
    let region = ids(&h, "region")[0];
    // A reference of no length: only `Model::align_pattern` refuses it, in its own words, and the tool stays on it.
    let none = (P2(500.0, 3000.0), P2(500.0, 3000.0));
    h.state_mut().tool = Tool::Align(Some(none));
    h.run();
    click(&mut h, P2(2100.0, 2500.0));
    let s = &h.state().status;
    assert!(s.error && s.text.contains("no length"), "{s:?}");
    assert_eq!(field(&h, region, "pattern_origin"), json!([0.0, 0.0]));
    assert_eq!(h.state().tool, Tool::Align(Some(none)));
}

/// A floor tiled 300 mm square on a box's level, and a grid sloping past it.
fn tiled_floor() -> (Harness<'static, BimApp>, Id, Id) {
    let mut h = app(&format!(
        "{BOX}\nfilled_region_type {{\"name\": \"Tiles\", \"foreground\": \"Tile 300\"}}\nfilled_region {{\"sketch\": {SQUARE}, \"type\": \"Tiles\", \"line_style\": null}}\ngrid {{\"start\": [500, 500], \"end\": [7500, 1200]}}"
    ));
    h.run();
    let (region, grid) = (ids(&h, "region")[0], ids(&h, "grid")[0]);
    (h, region, grid)
}

const SQUARE: &str = "[[[1000,1500],[4000,1500]],[[4000,1500],[4000,4500]],[[4000,4500],[1000,4500]],[[1000,4500],[1000,1500]]]";
/// How the grid runs, degrees.
const SLOPE: f64 = 5.7106;

fn angle(h: &Harness<BimApp>, id: Id) -> f64 {
    field(h, id, "pattern_angle").as_f64().unwrap()
}

#[test]
fn align_turns_the_whole_pattern_onto_a_sloping_line_and_offers_a_padlock_that_makes_it_follow() {
    let (mut h, region, grid) = tiled_floor();
    shortcut(&mut h, "AL");
    click(&mut h, P2(6000.0, 1050.0));
    click(&mut h, P2(2550.0, 2100.0));
    assert!((angle(&h, region) - SLOPE).abs() < 0.01, "{} {}", angle(&h, region), h.state().status.text);
    assert_eq!(field(&h, region, "pattern_lock"), json!(null), "locked by nobody");
    press(&mut h, "Lock pattern");
    assert!(!field(&h, region, "pattern_lock").is_null(), "{}", h.state().status.text);
    h.state_mut().run("rotate", json!({"ids": [grid], "about": [500, 500], "angle": 10}));
    h.run();
    assert!((angle(&h, region) - SLOPE - 10.0).abs() < 0.01, "{}", angle(&h, region));
    // Turned by hand it lets go, and says of what, by its name.
    h.state_mut().run("rotate_pattern", json!({"id": region, "about": [0, 0], "angle": 5}));
    assert!(h.state().status.text.ends_with("follows Grid 1."), "{}", h.state().status.text);
    h.state_mut().run("undo", json!({}));
    // The shut padlock shows with Align on, or its element selected, and unlocks on a click.
    key(&mut h, Key::Escape);
    key(&mut h, Key::Escape);
    assert!(h.query_by_label("Unlock pattern").is_none());
    h.state_mut().selection = vec![region];
    h.run();
    press(&mut h, "Unlock pattern");
    assert_eq!(field(&h, region, "pattern_lock"), json!(null));
    assert!(h.state().status.text.contains("unlocked") && !h.state().status.error, "{}", h.state().status.text);
}

#[test]
fn the_options_bars_lock_locks_what_align_lines_up() {
    let (mut h, region, _) = tiled_floor();
    shortcut(&mut h, "AL");
    assert!(!h.state().align_locks, "off at first");
    press(&mut h, "Lock to the line picked");
    click(&mut h, P2(6000.0, 1050.0));
    click(&mut h, P2(2550.0, 2100.0));
    assert!(!field(&h, region, "pattern_lock").is_null(), "{}", h.state().status.text);
    assert!(h.query_by_label("Lock pattern").is_none());
    // One step, and the tick stays for the next.
    h.state_mut().run("undo", json!({}));
    assert_eq!((angle(&h, region), field(&h, region, "pattern_lock")), (0.0, json!(null)));
    assert!(h.state().align_locks);
}

#[test]
fn the_options_bars_lock_locks_elements_too_and_aligns_what_has_no_lock() {
    let script = r#"wall {"points": [[0, 0], [0, 4000]]}
wall {"points": [[500, 6000], [500, 9000]]}"#;
    let mut h = app(script);
    let walls = ids(&h, "wall");
    shortcut(&mut h, "AL");
    press(&mut h, "Lock to the line picked");
    click(&mut h, P2(0.0, 2000.0));
    click(&mut h, P2(500.0, 7500.0));
    assert_eq!(field(&h, walls[1], "start"), json!([0.0, 6000.0]), "{}", h.state().status.text);
    assert_eq!(ids(&h, "dimension").len(), 1, "{}", h.state().status.text);
    assert!(h.query_by_label("Lock alignment").is_none() && h.query_by_label("Unlock alignment").is_some());
}

#[test]
fn tab_picks_a_pattern_by_a_line_of_it_rotate_turns_it_and_delete_puts_it_back() {
    let (mut h, region, _) = tiled_floor();
    h.state_mut().selection = vec![region];
    h.run();
    hover(&mut h, P2(2550.0, 2100.0));
    key(&mut h, Key::Tab);
    assert_eq!(h.state().pattern_picked, Some(region), "{}", h.state().status.text);
    assert_eq!(h.state().selection, [region]);
    let sketch = field(&h, region, "sketch");
    h.state_mut().turn_pattern(P2(2500.0, 3000.0), 30.0);
    h.run();
    assert_eq!((angle(&h, region), field(&h, region, "sketch")), (30.0, sketch));
    // Delete puts the pattern back, and pressed again still leaves the region.
    for _ in 0..2 {
        key(&mut h, Key::Delete);
        assert_eq!(ids(&h, "region"), [region]);
        assert_eq!((angle(&h, region), field(&h, region, "pattern_origin")), (0.0, json!([0.0, 0.0])));
    }
    // Esc lets go of the pattern, then of the region.
    key(&mut h, Key::Escape);
    assert_eq!((h.state().pattern_picked, h.state().selection.as_slice()), (None, [region].as_slice()));
    hover(&mut h, P2(2560.0, 2100.0));
    key(&mut h, Key::Tab);
    assert_eq!(h.state().pattern_picked, Some(region));
    // Another thing selected, it is picked no more.
    h.state_mut().selection.clear();
    h.run();
    assert_eq!(h.state().pattern_picked, None);
}

#[test]
fn move_the_arrow_keys_and_a_drag_shift_a_picked_pattern_and_leave_its_region() {
    let (mut h, region, _) = tiled_floor();
    h.state_mut().selection = vec![region];
    h.run();
    hover(&mut h, P2(2550.0, 2100.0));
    key(&mut h, Key::Tab);
    let sketch = field(&h, region, "sketch");
    let at = |h: &Harness<BimApp>| -> [f64; 2] { serde_json::from_value(field(h, region, "pattern_origin")).unwrap() };
    let was = at(&h);
    shortcut(&mut h, "MV");
    click(&mut h, P2(1500.0, 1500.0));
    assert!(matches!(h.state().tool, Tool::Move(Some(_))), "{:?}", h.state().tool);
    hover(&mut h, P2(3300.0, 2400.0));
    h.event(Event::Text("100".into()));
    h.run();
    key(&mut h, Key::Enter);
    let now = at(&h);
    assert!(((now[0] - was[0]).hypot(now[1] - was[1]) - 100.0).abs() < 0.1, "{was:?} {now:?} {}", h.state().status.text);
    assert_eq!((h.state().tool.clone(), h.state().pattern_picked), (Tool::Modify, Some(region)));
    key(&mut h, Key::ArrowRight);
    let right = at(&h);
    assert!(right[0] > now[0] && right[1] == now[1], "{now:?} {right:?}");
    assert_eq!(field(&h, region, "sketch"), sketch);
    // Undo takes each back.
    h.state_mut().run("undo", json!({}));
    h.state_mut().run("undo", json!({}));
    assert_eq!(at(&h), was);
}

#[test]
fn rotate_with_a_pattern_picked_turns_the_pattern_by_the_two_clicks() {
    let (mut h, region, _) = tiled_floor();
    h.state_mut().selection = vec![region];
    h.run();
    hover(&mut h, P2(2550.0, 2100.0));
    key(&mut h, Key::Tab);
    shortcut(&mut h, "RO");
    let Tool::Rotate { centre, .. } = h.state().tool else { panic!("{:?}", h.state().tool) };
    let sketch = field(&h, region, "sketch");
    click(&mut h, centre + P2(1000.0, 0.0));
    click(&mut h, centre + P2(0.0, 1000.0));
    assert!((angle(&h, region) - 90.0).abs() < 0.5, "{} {}", angle(&h, region), h.state().status.text);
    assert_eq!(field(&h, region, "sketch"), sketch);
}

#[test]
fn edit_type_during_a_region_sketch_creates_a_type_with_independent_fill_layers() {
    let mut h = app(BOX);
    shortcut(&mut h, "FR");
    press(&mut h, "Edit Type");
    assert!(h.query_by_label("Type Properties").is_some());
    press(&mut h, "Duplicate…");
    type_into(&mut h, "New type", "Earth on gray");
    press(&mut h, "Create");
    choose(&mut h, "Foreground Pattern", "Diagonal Up");
    choose(&mut h, "Background Pattern", "Solid fill");
    press(&mut h, "Masking");
    let steps = h.state().session.history().len();
    press(&mut h, "OK");
    let ty = &h.state().session.model.region_types["Earth on gray"];
    assert_eq!(ty.foreground.as_deref(), Some("Diagonal Up"));
    assert_eq!(ty.background.as_deref(), Some("Solid fill"));
    assert!(ty.masking);
    assert_eq!(h.state().session.history().len(), steps + 1);
    assert_eq!(h.state().sketch.as_ref().unwrap().region.0, "Earth on gray");
    rectangle(&mut h, P2(1000.0, 1000.0), P2(3000.0, 3000.0));
    press(&mut h, "Finish Edit Mode");
    assert_eq!(field(&h, ids(&h, "region")[0], "type"), json!("Earth on gray"));
}

#[test]
fn region_edit_type_changes_all_instances_renames_and_cancels_a_duplicate() {
    let mut h = app(&format!(
        r#"{BOX}
filled_region {{"sketch": [[[1000,1000],[3000,1000]],[[3000,1000],[3000,3000]],[[3000,3000],[1000,3000]],[[1000,3000],[1000,1000]]]}}
filled_region {{"sketch": [[[4000,1000],[5000,1000]],[[5000,1000],[5000,2000]],[[5000,2000],[4000,2000]],[[4000,2000],[4000,1000]]]}}"#
    ));
    let regions = ids(&h, "region");
    h.state_mut().selection = vec![regions[0]];
    h.run();
    press(&mut h, "Edit Type");
    press(&mut h, "Rename…");
    type_into(&mut h, "New name", "Shared fill");
    press(&mut h, "Rename");
    choose(&mut h, "Foreground Pattern", "<None>");
    choose(&mut h, "Background Pattern", "Crosshatch");
    h.get_all_by_label("Apply").max_by(|a, b| a.rect().left().total_cmp(&b.rect().left())).unwrap().click_accesskit();
    h.run();
    assert!(h.query_by_label("Type Properties").is_some());
    for r in &regions {
        assert_eq!(field(&h, *r, "type"), json!("Shared fill"));
    }
    assert_eq!(h.state().session.model.region_types["Shared fill"].background.as_deref(), Some("Crosshatch"));
    let before = h.state().session.model.to_json().unwrap();
    press(&mut h, "Duplicate…");
    type_into(&mut h, "New type", "Discard me");
    press(&mut h, "Create");
    press(&mut h, "Cancel");
    assert_eq!(h.state().session.model.to_json().unwrap(), before);
    key(&mut h, Key::Escape);
    h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    h.run();
    assert!(!h.state().session.model.region_types.contains_key("Shared fill"));
}

#[test]
fn region_sketch_snaps_to_detail_lines_and_existing_region_boundaries() {
    use bimcraft_core::snap::Kind;
    let mut h = app(&format!(
        r#"{BOX}
detail_line {{"points": [[1000,1000],[5000,1000]]}}
filled_region {{"sketch": [[[2000,3000],[6000,3000]],[[6000,3000],[6000,5000]],[[6000,5000],[2000,5000]],[[2000,5000],[2000,3000]]]}}"#
    ));
    shortcut(&mut h, "FR");
    let f = hover(&mut h, P2(1030.0, 1020.0)).unwrap();
    assert_eq!((f.kind, f.at), (Kind::Endpoint, P2(1000.0, 1000.0)));
    click(&mut h, P2(1030.0, 1020.0));
    let f = hover(&mut h, P2(4020.0, 3030.0)).unwrap();
    assert_eq!((f.kind, f.at), (Kind::Midpoint, P2(4000.0, 3000.0)));
    click(&mut h, P2(4020.0, 3030.0));
    let line = &h.state().sketch.as_ref().unwrap().lines[0];
    assert_eq!((line.start(), line.end()), (P2(1000.0, 1000.0), P2(4000.0, 3000.0)));
}

#[test]
fn new_region_types_reject_duplicate_names_without_overwriting_existing_types() {
    let mut h = app(BOX);
    shortcut(&mut h, "FR");
    press(&mut h, "Edit Type");
    let before = h.state().session.model.to_json().unwrap();
    // A copy under a name another type has is refused at once, in the dialog, with nothing done.
    press(&mut h, "Duplicate…");
    type_into(&mut h, "New type", "Crosshatch");
    press(&mut h, "Create");
    assert!(h.query_by_label_contains("already in use").is_some());
    press(&mut h, "OK");
    assert!(h.state().fill_patterns_dialog.is_none());
    assert_eq!(h.state().session.model.to_json().unwrap(), before);
    press(&mut h, "Edit Type");
    press(&mut h, "Duplicate…");
    type_into(&mut h, "New type", "My new region");
    press(&mut h, "Create");
    choose(&mut h, "Foreground Pattern", "Sand");
    press(&mut h, "OK");
    assert!(h.state().fill_patterns_dialog.is_none(), "{}", h.state().status.text);
    assert_eq!(h.state().session.model.region_types["My new region"].foreground.as_deref(), Some("Sand"));
}

#[test]
fn edit_type_keeps_annotation_boundary_styles_and_pattern_placement_and_imports_pat_patterns() {
    let mut h = app_tall(BOX);
    shortcut(&mut h, "FR");
    choose(&mut h, "Line Style", "Wide Lines");
    rectangle(&mut h, P2(1000.0, 1000.0), P2(4000.0, 3000.0));
    key(&mut h, Key::Escape);
    click(&mut h, P2(2000.0, 1000.0));
    choose(&mut h, "Line Style", "<Invisible lines>");
    press(&mut h, "Finish Edit Mode");
    let id = ids(&h, "region")[0];
    h.state_mut().session.execute("move", &json!({"ids": [id], "by": [150, 75]})).unwrap();
    h.state_mut().session.execute("rotate", &json!({"ids": [id], "about": [0, 0], "angle": 30})).unwrap();
    h.run();
    let Some(Element::FilledRegion(before)) = h.state().session.model.elements.get(id).cloned() else { panic!("region") };
    assert!(before.sketch.iter().any(|l| l.invisible));
    assert!(before.sketch.iter().any(|l| l.style.as_deref() == Some("Wide Lines")));
    press(&mut h, "Edit Type");
    press(&mut h, "Duplicate…");
    type_into(&mut h, "New type", "Annotation Hatch");
    press(&mut h, "Create");
    press(&mut h, "Foreground Pattern: Edit Patterns");
    let dir = tempfile::tempdir().unwrap();
    let pat = dir.path().join("annotation.pat");
    std::fs::write(&pat, ";%UNITS=MM\n*Annotation Pattern\n;%TYPE=MODEL\n45,0,0,0,100\n").unwrap();
    h.state_mut().import_patterns(&pat);
    h.run();
    press(&mut h, "Annotation Pattern: Edit Lines");
    press(&mut h, "Add Line");
    type_into(&mut h, "Annotation Pattern line 2: Spacing", "200");
    press(&mut h, "‹ Back");
    choose(&mut h, "Foreground Pattern", "Annotation Pattern");
    press(&mut h, "OK");
    assert!(h.state().fill_patterns_dialog.is_none(), "{}", h.state().status.text);
    let Some(Element::FilledRegion(after)) = h.state().session.model.elements.get(id) else { panic!("region") };
    assert_eq!(after.type_name, "Annotation Hatch");
    assert_eq!(
        (&after.sketch, after.pattern_origin, after.pattern_angle, &after.line_style),
        (&before.sketch, before.pattern_origin, before.pattern_angle, &before.line_style)
    );
    let p = &h.state().session.model.fill_patterns["Annotation Pattern"];
    assert_eq!((p.target, p.lines.len()), (Target::Model, 2));
    assert_eq!(p.lines[1].spacing, 200.0);
}

#[test]
fn a_still_section_keeps_its_drawing_and_a_zoom_draws_it_again() {
    let mut h = app(&format!("{BOX}\nsection {{\"start\": [-1000, 3000], \"end\": [9000, 3000]}}"));
    browse(&mut h, "Section 1");
    h.run();
    let drawn = |h: &Harness<BimApp>| h.state().cut.drawings;
    let still = drawn(&h);
    assert!(still >= 1, "the drawing over the picture was made");
    // Frames that change nothing: the pointer resting in the window.
    h.hover_at(pos2(640.0, 400.0));
    h.run();
    let resting = drawn(&h);
    for _ in 0..5 {
        h.step();
    }
    assert_eq!(drawn(&h), resting, "frames that change nothing made the drawing again");
    h.event(Event::MouseWheel {
        unit: MouseWheelUnit::Point,
        delta: vec2(0.0, 120.0),
        phase: TouchPhase::Move,
        modifiers: Modifiers::NONE,
        source: egui::MouseWheelSource::Unknown,
    });
    h.run();
    assert!(drawn(&h) > resting, "a zoom draws it again");
}

#[test]
fn a_pan_or_a_zoom_of_a_section_with_a_region_over_it_draws_the_picture_once_a_frame() {
    let square = r#"[[[1000,1000],[4000,1000]],[[4000,1000],[4000,4000]],[[4000,4000],[1000,4000]],[[1000,4000],[1000,1000]]]"#;
    let mut h = app(&format!(
        "{BOX}\nsection {{\"start\": [-1000, 3000], \"end\": [9000, 3000]}}\nfilled_region_type {{\"name\": \"Tiles\", \"foreground\": \"Tile 300\"}}"
    ));
    let section = ids(&h, "section")[0];
    let sketch: Value = serde_json::from_str(square).unwrap();
    h.state_mut()
        .session
        .execute("filled_region", &json!({"view": section, "type": "Tiles", "line_style": null, "sketch": sketch}))
        .unwrap();
    browse(&mut h, "Section 1");
    h.run();
    let drawn = |h: &Harness<BimApp>| h.state().cut.pictures;
    let still = drawn(&h);
    assert!(still >= 1, "the section's picture was drawn");
    h.run();
    assert_eq!(drawn(&h), still, "a still window draws nothing again");
    // The frames after a wheel notch, which egui spreads over several: a picture each, and one only.
    let centre = pos2(640.0, 400.0);
    h.hover_at(centre);
    h.run();
    h.event(Event::MouseWheel {
        unit: MouseWheelUnit::Point,
        delta: vec2(0.0, 120.0),
        phase: TouchPhase::Move,
        modifiers: Modifiers::NONE,
        source: egui::MouseWheelSource::Unknown,
    });
    let mut zoom = Vec::new();
    for _ in 0..10 {
        let before = drawn(&h);
        h.step();
        zoom.push(drawn(&h) - before);
    }
    assert!(zoom.iter().filter(|n| **n > 0).count() >= 2, "the wheel zoomed over a few frames: {zoom:?}");
    assert!(zoom.iter().all(|n| *n <= 1), "a frame of the zoom drew the picture {zoom:?} times");
    // A pan, by the middle button, frame by frame.
    h.run();
    let to = centre + vec2(80.0, 40.0);
    h.event(Event::PointerButton { pos: centre, button: PointerButton::Middle, pressed: true, modifiers: Modifiers::NONE });
    h.step();
    let mut pan = Vec::new();
    for at in [centre + vec2(20.0, 10.0), centre + vec2(50.0, 25.0), to] {
        let before = drawn(&h);
        h.hover_at(at);
        h.step();
        pan.push(drawn(&h) - before);
    }
    assert!(pan.iter().all(|n| *n == 1), "each frame of the pan drew the picture once: {pan:?}");
}

/// Detail lines drawn in the plan: a brick's bed joint and its head joint, which runs on past the tile.
fn brick_lines(h: &mut Harness<BimApp>) -> Vec<Id> {
    let s = &mut h.state_mut().session;
    let mut made = Vec::new();
    for (a, b) in [([1000, 1000], [3000, 1000]), ([1000, 1000], [1000, 3000])] {
        let r = s.execute("detail_line", &json!({"start": a, "end": b})).unwrap();
        made.push(r["id"].as_u64().unwrap());
    }
    h.run();
    made
}

#[test]
fn a_custom_pattern_is_made_of_the_lines_picked_cut_to_two_corners_previewed_and_kept_on_ok() {
    let mut h = app(BOX);
    let lines = brick_lines(&mut h);
    annotation(&mut h, "Fill Patterns");
    // The Manage dialog is the patterns alone: region types are edited where a region is drawn, with Edit Type.
    assert!(h.query_by_label("Region Types").is_none());
    press(&mut h, "New Pattern");
    pick(&mut h, Role::Button, "Custom");
    // The dialog steps aside for the plan, which says what to do.
    assert!(h.query_by_label("New Pattern").is_none(), "the dialog is hidden while lines are picked");
    assert_eq!(h.state().prompt(), "Select fill pattern lines then press Enter");
    click(&mut h, P2(2000.0, 1000.0));
    click_with(&mut h, P2(1000.0, 2500.0), Modifiers::COMMAND);
    assert_eq!(h.state().selection.len(), 2);
    key(&mut h, Key::Enter);
    assert_eq!(h.state().prompt(), "Click on Bottom Left Corner");
    click(&mut h, P2(1000.0, 1000.0));
    assert_eq!(h.state().prompt(), "Click on Top Right Corner");
    click(&mut h, P2(3000.0, 2000.0));
    // Back in the dialog, the pattern previewed: kept with OK, picked again, or dropped.
    assert!(h.query_by_label("Pick Again").is_some(), "{}", h.state().status.text);
    press(&mut h, "Pick Again");
    assert_eq!(h.state().prompt(), "Select fill pattern lines then press Enter");
    assert_eq!(h.state().selection, lines, "the lines picked are still picked");
    key(&mut h, Key::Enter);
    click(&mut h, P2(3000.0, 2000.0));
    click(&mut h, P2(1000.0, 1000.0));
    press(&mut h, "OK");
    // A row of the list now: named, model or drafting, deleted as any; a custom one has no Edit Lines.
    type_into(&mut h, "Pattern 1: Name", "Drawn Brick");
    assert!(h.query_by_label("Drawn Brick: Edit Lines").is_none());
    assert!(h.query_by_label("Sand: Edit Lines").is_none(), "nor an imported or a starter custom one");
    assert!(h.query_by_label("Crosshatch: Edit Lines").is_some(), "a simple one keeps it");
    assert_eq!(h.state().session.model.fill_patterns.get("Drawn Brick"), None, "nothing is the project's until OK");
    // Drafting, it is the drawing on paper at the plan's scale; Model again, the drawing.
    choose(&mut h, "Drawn Brick: Type", "Drafting");
    choose(&mut h, "Drawn Brick: Type", "Model");
    press(&mut h, "OK");
    let p = h.state().session.model.fill_patterns["Drawn Brick"].clone();
    assert_eq!(p.target, Target::Model);
    // Both joints cross the 2000 x 1000 tile whole: courses 1000 apart, heads 2000 apart.
    let mut spacings: Vec<f64> = p.lines.iter().map(|l| l.spacing).collect();
    spacings.sort_by(f64::total_cmp);
    assert_eq!(spacings, [1000.0, 2000.0]);
    // Made again and kept as a drafting pattern.
    annotation(&mut h, "Fill Patterns");
    press(&mut h, "New Pattern");
    pick(&mut h, Role::Button, "Custom");
    click(&mut h, P2(2000.0, 1000.0));
    click_with(&mut h, P2(1000.0, 2500.0), Modifiers::COMMAND);
    key(&mut h, Key::Enter);
    click(&mut h, P2(1000.0, 1000.0));
    click(&mut h, P2(3000.0, 2000.0));
    press(&mut h, "OK");
    choose(&mut h, "Pattern 1: Type", "Drafting");
    press(&mut h, "OK");
    let p = &h.state().session.model.fill_patterns["Pattern 1"];
    let scale = bimcraft_core::graphics::scale_of(&h.state().session.model, h.state().plan_level().unwrap());
    assert_eq!(p.target, Target::Drafting);
    assert!(p.lines.iter().any(|l| (l.spacing - 1000.0 / scale).abs() < 1e-9), "{p:?}");
}

#[test]
fn escape_while_picking_brings_the_dialog_back_and_nothing_picked_says_so() {
    let mut h = app(BOX);
    brick_lines(&mut h);
    annotation(&mut h, "Fill Patterns");
    press(&mut h, "New Pattern");
    pick(&mut h, Role::Button, "Custom");
    // Enter with nothing picked: said, and still picking.
    key(&mut h, Key::Enter);
    assert!(h.state().status.error, "{}", h.state().status.text);
    assert_eq!(h.state().prompt(), "Select fill pattern lines then press Enter");
    key(&mut h, Key::Escape);
    assert!(h.query_by_label("New Pattern").is_some(), "the dialog is back");
    // Corners around nothing: said, and the corners asked again.
    press(&mut h, "New Pattern");
    pick(&mut h, Role::Button, "Custom");
    click(&mut h, P2(2000.0, 1000.0));
    key(&mut h, Key::Enter);
    click(&mut h, P2(5000.0, 4000.0));
    click(&mut h, P2(6000.0, 5000.0));
    assert!(h.state().status.error, "{}", h.state().status.text);
    assert_eq!(h.state().prompt(), "Click on Bottom Left Corner");
    // The right-click menu's Finish does what Enter does.
    key(&mut h, Key::Escape);
    press(&mut h, "New Pattern");
    pick(&mut h, Role::Button, "Custom");
    click(&mut h, P2(2000.0, 1000.0));
    h.state_mut().act(crate::context::Action::FinishPick);
    assert_eq!(h.state().prompt(), "Click on Bottom Left Corner");
    assert!(h.state().context_items()[0].iter().all(|i| i.action != crate::context::Action::FinishPick), "only while lines are picked");
}

#[test]
fn a_pattern_made_of_lines_is_redefined_from_lines_picked_again_keeping_its_name_and_type() {
    let mut h = app(BOX);
    let lines = brick_lines(&mut h);
    h.state_mut()
        .session
        .execute(
            "make_fill_pattern",
            &json!({"ids": lines, "from": [1000, 1000], "to": [3000, 2000], "name": "Bond", "target": "drafting"}),
        )
        .unwrap();
    h.run();
    let count = h.state().session.model.fill_patterns.len();
    annotation(&mut h, "Fill Patterns");
    // Made of lines, saved and opened again: Redefine where a simple one has Edit Lines, as wide.
    assert!(h.query_by_label("Bond: Edit Lines").is_none());
    let (redefine, edit) = (h.get_by_label("Bond: Redefine").rect(), h.get_by_label("Crosshatch: Edit Lines").rect());
    assert!((redefine.width() - edit.width()).abs() < 0.5 && (redefine.left() - edit.left()).abs() < 0.5, "{redefine:?} {edit:?}");
    press(&mut h, "Bond: Redefine");
    assert_eq!(h.state().prompt(), "Select fill pattern lines then press Enter");
    h.state_mut().selection = lines.clone();
    key(&mut h, Key::Enter);
    // A tile half as wide: the head joints 1000 apart.
    click(&mut h, P2(1000.0, 1000.0));
    click(&mut h, P2(2000.0, 2000.0));
    assert!(h.query_by_label_contains("Bond redefined").is_some(), "the preview says what it redefines");
    press(&mut h, "OK");
    press(&mut h, "OK");
    let m = &h.state().session.model;
    assert_eq!(m.fill_patterns.len(), count, "no new pattern");
    let p = &m.fill_patterns["Bond"];
    let scale = p.drawn.unwrap();
    assert_eq!(p.target, Target::Drafting, "drafting still");
    let mut spacings: Vec<f64> = p.lines.iter().map(|l| (l.spacing * scale).round()).collect();
    spacings.sort_by(f64::total_cmp);
    assert_eq!(spacings, [1000.0, 1000.0]);
}

#[test]
fn the_annotation_settings_list_and_the_fill_patterns_window_are_no_wider_than_what_they_hold() {
    let mut h = app(BOX);
    press(&mut h, "Manage");
    press(&mut h, "Annotation Settings");
    assert!(h.get_by_label("Fill Patterns").rect().width() <= 220.0, "{:?}", h.get_by_label("Fill Patterns").rect());
    press(&mut h, "Fill Patterns");
    let r = h.ctx.memory(|m| m.area_rect(egui::Id::unique("fill-patterns"))).unwrap();
    assert!(r.width() <= 760.0, "{r:?}");
    // Import and Export at the right, with what an import does with a name the list has.
    let (import, new) = (h.get_by_label("Import...").rect(), h.get_by_label("New Pattern").rect());
    assert!(import.left() > r.center().x && new.right() < r.center().x);
    assert!(h.query_by_label("Replace imported by same name").is_some());
}

#[test]
fn the_line_editor_stands_twenty_pixels_clear_of_the_row_of_buttons_under_it() {
    let mut h = app(BOX);
    annotation(&mut h, "Fill Patterns");
    press(&mut h, "Crosshatch: Edit Lines");
    let (done, new) = (h.get_by_label("Done").rect(), h.get_by_label("New Pattern").rect());
    assert!(new.top() - done.bottom() >= 20.0, "{done:?} {new:?}");
}

#[test]
fn section_selection_and_hover_reuse_geometry_and_visibility() {
    let mut h = app(&format!("{BOX}\nsection {{\"start\": [-1000, 3000], \"end\": [9000, 3000]}}"));
    browse(&mut h, "Section 1");
    h.run();
    let pictures = h.state().cut.pictures;
    let drawings = h.state().cut.drawings;
    let wall = ids(&h, "wall")[0];
    h.state_mut().selection = vec![wall];
    h.run();
    h.state_mut().selection.clear();
    for at in [pos2(640.0, 400.0), pos2(700.0, 350.0), pos2(800.0, 450.0)] {
        h.hover_at(at);
        h.run();
    }
    assert_eq!(h.state().cut.pictures, pictures, "interaction rebuilt visibility");
    assert_eq!(h.state().cut.drawings, drawings, "interaction rebuilt cut geometry");
}

/// On screen each siding line of an elevation is one row of pixels, as dark as the next, for a wall that starts at no round
/// height too.
#[test]
fn an_elevations_siding_lines_are_each_one_row_of_pixels() {
    let house = r#"fill_pattern {"name": "Siding", "target": "model", "lines": [{"angle": 0, "spacing": 163}]}
material {"name": "Boards", "color": [230, 230, 230], "surface": "Siding"}
type {"category": "wall", "name": "Boards", "layers": [{"function": "finish", "material": "Boards", "thickness": 200}]}
wall {"points": [[7037, 0], [313, 0]], "type": "Boards", "height": 3000, "base_offset": 437}
elevation {"facing": "south", "name": "South"}"#;
    let mut h = super::software::drawn(house, crate::style::Profile::Rev, false, false);
    let elevation = ids(&h, "elevation")[0];
    h.state_mut().open_sheet(Sheet::Section(elevation));
    // The elevation is drawn on a thread of its own.
    for _ in 0..60 {
        h.step();
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    let image = h.render().unwrap();
    // Down the middle of the canvas: how many rows running are darker than the paper, each time.
    let x = image.width() * 57 / 100;
    let (mut runs, mut run) = (Vec::new(), 0);
    for y in 230..700 {
        if image.get_pixel(x, y).0[0] < 250 {
            run += 1;
        } else if run > 0 {
            runs.push(std::mem::take(&mut run));
        }
    }
    let single = runs.iter().filter(|n| **n == 1).count();
    // The other two are the levels' lines.
    assert!(single >= 15 && runs.len() - single <= 2, "{runs:?}");
}

/// A roof rising north at 30 degrees and a dormer's side wall on it, sided, seen from the west in a section drawn on screen.
fn cheek() -> (Harness<'static, BimApp>, Id, Id) {
    let house = r#"fill_pattern {"name": "Siding", "target": "model", "lines": [{"angle": 0, "spacing": 400}]}
material {"name": "Boards", "surface": "Siding"}
type {"category": "wall", "name": "Boards", "layers": [{"function": "structure", "material": "Boards", "thickness": 100}]}
roof {"boundary": [[0, 0], [8000, 0], [8000, 8000], [0, 8000]], "slope": 30, "gables": [1, 3], "level": "Level 1"}
wall {"points": [[3000, 500], [3000, 3500]], "type": "Boards", "height": 5000, "level": "Level 1"}
section {"start": [-2000, 6000], "end": [-2000, 0]}"#;
    let mut h = app(house);
    let (roof, wall, view) = (ids(&h, "roof")[0], ids(&h, "wall")[0], ids(&h, "section")[0]);
    h.state_mut().open_sheet(Sheet::Section(view));
    h.run();
    h.run();
    (h, roof, wall)
}

/// How far the pattern on the side of `wall` seen from the west is turned, degrees, and whether it is locked.
fn cheek_lies(h: &Harness<BimApp>, wall: Id) -> (f64, bool) {
    let is = h.state().session.model.wall(wall).unwrap().surface_patterns.exterior;
    (is.angle, is.lock.is_some())
}

/// A point on the main roof's slope over the south eave, clear of the wall, and one on a line of the wall's siding, in the view's terms.
fn on_slope_and_siding(h: &Harness<BimApp>, roof: Id, wall: Id) -> (P2, P2) {
    let m = &h.state().session.model;
    let Sheet::Section(view) = h.state().sheet else { panic!() };
    let (_, (a, b)) = bimcraft_core::fills::side::slopes(m, view, roof)
        .into_iter()
        .find(|(_, (a, b))| a.1 > b.1 && b.0 > 5000.0)
        .expect("the south slope falls to the right");
    let on = b + (a - b) * 0.03;
    let d = &h.state().cut.drawn.as_ref().unwrap().4;
    let line = (0..200)
        .map(|i| d.view.px(P2(4000.0, 2600.0 + 12.0 * f64::from(i))))
        .find_map(|q| d.pattern_line(q, 2.0).filter(|(of, _)| *of == wall))
        .expect("a line of the siding");
    (on, P2(4000.0, line.1.0.1))
}

#[test]
fn a_dormers_siding_is_aligned_to_the_main_roofs_slope_in_a_section_locked_by_the_padlock_and_follows_the_pitch() {
    let (mut h, roof, wall) = cheek();
    let (slope, siding) = on_slope_and_siding(&h, roof, wall);
    shortcut(&mut h, "AL");
    click(&mut h, slope);
    assert!(matches!(h.state().tool, Tool::Align(Some(_))), "{}", h.state().status.text);
    click(&mut h, siding);
    let (angle, locked) = cheek_lies(&h, wall);
    assert!((angle.abs() - 30.0).abs() < 0.01 && !locked, "{angle} {locked} {}", h.state().status.text);
    press(&mut h, "Lock pattern");
    assert!(cheek_lies(&h, wall).1, "{}", h.state().status.text);
    h.state_mut().run("modify", json!({"id": roof, "slope": 40}));
    h.run();
    let (angle, locked) = cheek_lies(&h, wall);
    assert!((angle.abs() - 40.0).abs() < 0.01 && locked, "{angle} {locked}");
    // The padlock shows shut, and a click on it lets the pattern stay as it lies, taking nothing behind it.
    key(&mut h, Key::Escape);
    key(&mut h, Key::Escape);
    h.state_mut().selection = vec![wall];
    h.run();
    press(&mut h, "Unlock pattern");
    assert_eq!(h.state().selection, [wall]);
    let (angle, locked) = cheek_lies(&h, wall);
    assert!((angle.abs() - 40.0).abs() < 0.01 && !locked, "{angle} {locked}");
    assert!(h.state().status.text.contains("unlocked"), "{}", h.state().status.text);
}

#[test]
fn the_options_bars_lock_locks_a_walls_pattern_in_a_section_in_the_one_step() {
    let (mut h, roof, wall) = cheek();
    let (slope, siding) = on_slope_and_siding(&h, roof, wall);
    shortcut(&mut h, "AL");
    press(&mut h, "Lock to the line picked");
    click(&mut h, slope);
    click(&mut h, siding);
    assert!(cheek_lies(&h, wall).1, "{}", h.state().status.text);
    assert!(h.query_by_label("Lock pattern").is_none());
    h.state_mut().run("undo", json!({}));
    assert_eq!(cheek_lies(&h, wall), (0.0, false));
}

#[test]
fn tab_picks_a_walls_pattern_in_a_section_and_rotate_and_delete_change_that_side_alone() {
    let (mut h, roof, wall) = cheek();
    let (_, siding) = on_slope_and_siding(&h, roof, wall);
    h.state_mut().selection = vec![wall];
    h.run();
    // An angle typed with no pattern picked turns nothing here.
    shortcut(&mut h, "RO");
    h.state_mut().typed_length = "30".into();
    key(&mut h, Key::Enter);
    assert_eq!(h.state().session.model.wall(wall).unwrap().end, P2(3000.0, 3500.0));
    // Esc drops what is typed, then the tool.
    key(&mut h, Key::Escape);
    key(&mut h, Key::Escape);
    assert_eq!(h.state().tool, Tool::Modify);
    h.state_mut().selection = vec![wall];
    h.run();
    // Between two lines of it too: below this one, as Level 2's line is over it and is what's picked near it.
    hover(&mut h, siding - P2(0.0, 200.0));
    key(&mut h, Key::Tab);
    assert_eq!(h.state().pattern_picked, Some(wall), "{}", h.state().status.text);
    shortcut(&mut h, "RO");
    let Tool::Rotate { centre, .. } = h.state().tool else { panic!("{:?}", h.state().tool) };
    click(&mut h, centre + P2(1000.0, 0.0));
    click(&mut h, centre + P2(1000.0, 1000.0));
    let (angle, _) = cheek_lies(&h, wall);
    assert!((angle - 45.0).abs() < 1.0, "{angle} {}", h.state().status.text);
    let w = h.state().session.model.wall(wall).unwrap();
    assert_eq!((w.surface_patterns.interior, w.start), (Default::default(), P2(3000.0, 500.0)));
    // Move shifts the pattern alone, on that side alone, and stays with it picked.
    let start = |h: &Harness<BimApp>| {
        let to = h.state().session.model.wall(wall).unwrap().surface_patterns.exterior.start;
        P2(to.0.unwrap(), to.1.unwrap())
    };
    let was = start(&h);
    shortcut(&mut h, "MV");
    click(&mut h, siding);
    assert!(matches!(h.state().tool, Tool::Move(Some(_))), "{:?}", h.state().tool);
    hover(&mut h, siding + P2(300.0, 1500.0));
    h.event(Event::Text("130".into()));
    h.run();
    key(&mut h, Key::Enter);
    assert!((was.dist(start(&h)) - 130.0).abs() < 0.1, "{was:?} {:?} {}", start(&h), h.state().status.text);
    let was = start(&h);
    key(&mut h, Key::ArrowUp);
    assert!(start(&h).1 > was.1 && start(&h).0 == was.0);
    let w = h.state().session.model.wall(wall).unwrap();
    assert_eq!((w.start, w.surface_patterns.interior, h.state().pattern_picked), (P2(3000.0, 500.0), Default::default(), Some(wall)));
    // Delete puts the pattern back and leaves the wall.
    key(&mut h, Key::Delete);
    assert_eq!((cheek_lies(&h, wall), ids(&h, "wall").len()), ((0.0, false), 1), "{}", h.state().status.text);
    key(&mut h, Key::Escape);
    assert_eq!((h.state().pattern_picked, h.state().selection.as_slice()), (None, [wall].as_slice()));
}

#[test]
fn a_drag_in_a_section_shifts_the_picked_pattern_and_draws_no_selection_box() {
    let (mut h, roof, wall) = cheek();
    let (_, siding) = on_slope_and_siding(&h, roof, wall);
    h.state_mut().selection = vec![wall];
    h.run();
    hover(&mut h, siding - P2(0.0, 200.0));
    key(&mut h, Key::Tab);
    assert_eq!(h.state().pattern_picked, Some(wall));
    drag(&mut h, siding, siding + P2(0.0, 150.0));
    let start = h.state().session.model.wall(wall).unwrap().surface_patterns.exterior.start;
    assert!(start.1.is_some(), "{start:?} {}", h.state().status.text);
    assert_eq!((h.state().pattern_picked, h.state().selection.as_slice()), (Some(wall), [wall].as_slice()));
}

#[test]
fn a_ceilings_tiles_are_picked_shifted_aligned_and_put_back_in_its_ceiling_plan() {
    let mut h = app(&format!(
        "{BOX}\nceiling {{\"boundary\": [[1000, 1000], [7000, 1000], [7000, 4600], [1000, 4600]], \"type\": \"Tile 600 x 600\"}}\ngrid {{\"start\": [500, 5200], \"end\": [7500, 5200]}}"
    ));
    h.run();
    let (ceiling, level) = (ids(&h, "ceiling")[0], h.state().session.model.levels()[0].0);
    // A floor plan shows none of it to pick.
    h.state_mut().selection = vec![ceiling];
    h.run();
    hover(&mut h, P2(1700.0, 2800.0));
    key(&mut h, Key::Tab);
    assert_eq!(h.state().pattern_picked, None);
    h.state_mut().open_sheet(Sheet::Ceiling(level));
    h.run();
    h.state_mut().selection = vec![ceiling];
    h.run();
    hover(&mut h, P2(1700.0, 2800.0));
    key(&mut h, Key::Tab);
    assert_eq!(h.state().pattern_picked, Some(ceiling), "{}", h.state().status.text);
    key(&mut h, Key::ArrowUp);
    let at: [f64; 2] = serde_json::from_value(field(&h, ceiling, "pattern_origin")).unwrap();
    assert!(at[0] == 4000.0 && at[1] > 2800.0, "{at:?}");
    key(&mut h, Key::Delete);
    assert_eq!((field(&h, ceiling, "pattern_origin"), ids(&h, "ceiling").len()), (json!(null), 1), "through its middle again");
    key(&mut h, Key::Escape);
    key(&mut h, Key::Escape);
    // Align lays a tile line on a grid.
    shortcut(&mut h, "AL");
    click(&mut h, P2(4000.0, 5200.0));
    click(&mut h, P2(1700.0, 2800.0));
    let at: [f64; 2] = serde_json::from_value(field(&h, ceiling, "pattern_origin")).unwrap();
    let off = (at[1] - 5200.0 + 300.0).rem_euclid(600.0) - 300.0;
    assert!(off.abs() < 0.01, "{at:?} {}", h.state().status.text);
    assert!(h.query_by_label("Lock pattern").is_some());
}

#[test]
fn a_ceiling_and_its_pattern_turn_about_its_middle() {
    let mut h = app(&format!(
        "{BOX}\nceiling {{\"boundary\": [[1000, 1000], [7000, 1000], [7000, 4600], [1000, 4600]], \"type\": \"Tile 600 x 600\"}}"
    ));
    let (ceiling, level) = (ids(&h, "ceiling")[0], h.state().session.model.levels()[0].0);
    h.state_mut().open_sheet(Sheet::Ceiling(level));
    h.run();
    h.state_mut().selection = vec![ceiling];
    h.run();
    hover(&mut h, P2(1700.0, 2800.0));
    key(&mut h, Key::Tab);
    assert_eq!(h.state().pattern_picked, Some(ceiling));
    shortcut(&mut h, "RO");
    assert!(matches!(h.state().tool, Tool::Rotate { centre, .. } if centre == P2(4000.0, 2800.0)), "{:?}", h.state().tool);
}

#[test]
fn a_roof_slopes_pattern_is_picked_moved_turned_aligned_and_put_back_in_a_plan() {
    let mut h =
        app(r#"fill_pattern {"name": "Slates", "target": "model", "lines": [{"angle": 0, "spacing": 400}, {"angle": 90, "spacing": 900}]}
material {"name": "Slate", "surface": "Slates"}
type {"category": "roof", "name": "Slated", "layers": [{"material": "Slate", "thickness": 100}]}
roof {"boundary": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]], "slope": 30, "type": "Slated", "level": 100001}
grid {"start": [500, -1000], "end": [7500, -1000]}"#);
    h.state_mut().open_sheet(Sheet::Plan(100001));
    h.run();
    let roof = ids(&h, "roof")[0];
    let told = |h: &Harness<BimApp>| match h.state().session.model.elements.get(roof) {
        Some(Element::Roof(r)) => r.surface_patterns.clone(),
        _ => panic!("no roof"),
    };
    h.state_mut().selection = vec![roof];
    h.run();
    // A seam of the slope to the south, clear of its hips.
    let seam = P2(3600.0, 1120.0);
    hover(&mut h, seam);
    key(&mut h, Key::Tab);
    assert_eq!((h.state().pattern_picked, h.state().pattern_slope), (Some(roof), Some(0)), "{}", h.state().status.text);
    key(&mut h, Key::ArrowRight);
    let is = told(&h);
    assert!(is.len() == 1 && is[0].edge == 0 && is[0].start.0.is_some() && is[0].start.1.is_none(), "{is:?}");
    h.state_mut().turn_pattern(P2(4000.0, 1000.0), 90.0);
    h.run();
    assert_eq!(told(&h)[0].angle, 90.0);
    key(&mut h, Key::Delete);
    assert!(told(&h).is_empty() && ids(&h, "roof") == [roof], "{:?}", told(&h));
    key(&mut h, Key::Escape);
    key(&mut h, Key::Escape);
    // A course laid parallel to a grid, by Align, at the eave's own way: across alone.
    shortcut(&mut h, "AL");
    click(&mut h, P2(4000.0, -1000.0));
    let course = 400.0 * 30f64.to_radians().cos() * 3.0;
    click(&mut h, P2(4000.0, course));
    let is = told(&h);
    assert!(is.len() == 1 && is[0].start.1.is_some() && is[0].angle == 0.0, "{is:?} {}", h.state().status.text);
}

#[test]
fn a_roofs_courses_are_dragged_and_aligned_to_its_ridge_in_a_section_but_not_to_themselves() {
    let mut h = app(r#"fill_pattern {"name": "Slates", "target": "model", "lines": [{"angle": 0, "spacing": 700}]}
material {"name": "Slate", "surface": "Slates"}
type {"category": "roof", "name": "Slated", "layers": [{"material": "Slate", "thickness": 100}]}
roof {"boundary": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]], "slope": 30, "type": "Slated", "level": 100001}
section {"start": [0, -3000], "end": [8000, -3000]}"#);
    let (roof, view) = (ids(&h, "roof")[0], ids(&h, "section")[0]);
    h.state_mut().open_sheet(Sheet::Section(view));
    h.run();
    h.run();
    let told = |h: &Harness<BimApp>| match h.state().session.model.elements.get(roof) {
        Some(Element::Roof(r)) => r.surface_patterns.first().copied(),
        _ => panic!("no roof"),
    };
    let courses = |h: &Harness<BimApp>| -> Vec<P2> {
        let d = &h.state().cut.drawn.as_ref().unwrap().4;
        let mut z: Vec<f64> = (0..600)
            .filter_map(|i| d.pattern_line(d.view.px(P2(4000.0, 10.0 * f64::from(i))), 1.0).filter(|(of, _)| *of == roof).map(|l| l.1.0.1))
            .collect();
        z.dedup_by(|a, b| (*a - *b).abs() < 20.0);
        z.into_iter().map(|z| P2(4000.0, z)).collect()
    };
    let all = courses(&h);
    assert!(all.len() > 2, "{all:?}");
    // Aligned to another line of itself: nothing to do, and it says so.
    shortcut(&mut h, "AL");
    click(&mut h, all[1]);
    click(&mut h, all[2]);
    assert!(told(&h).is_none() && h.state().status.error && h.state().status.text.contains("same pattern"), "{}", h.state().status.text);
    key(&mut h, Key::Escape);
    let m = &h.state().session.model;
    let Some(Element::Roof(r)) = m.elements.get(roof) else { panic!() };
    let top = bimcraft_core::fills::slope::slopes(m, r)[0].top;
    let ridge = top.at(P2(4000.0, 3000.0));
    click(&mut h, P2(4000.0, ridge));
    assert!(matches!(h.state().tool, Tool::Align(Some(l)) if (l.0.1 - ridge).abs() < 1.0), "{:?} {ridge}", h.state().tool);
    click(&mut h, all[1]);
    let is = told(&h).expect("aligned").start.1.unwrap();
    // 700 up the slope is 350 up.
    h.run();
    let off: Vec<f64> = courses(&h).iter().map(|q| (ridge - q.1 + 175.0).rem_euclid(350.0) - 175.0).collect();
    assert!(off.len() > 2 && off.iter().all(|x| x.abs() < 1.0), "{off:?}");
    assert!(!h.state().status.text.contains("lock"), "{}", h.state().status.text);
    key(&mut h, Key::Escape);
    key(&mut h, Key::Escape);
    h.state_mut().selection = vec![roof];
    h.run();
    let on = courses(&h)[1];
    hover(&mut h, on);
    key(&mut h, Key::Tab);
    assert_eq!(h.state().pattern_picked, Some(roof), "{}", h.state().status.text);
    drag(&mut h, on, on + P2(0.0, 100.0));
    let now = told(&h).unwrap().start.1.unwrap();
    assert!((now - is - 200.0).abs() < 25.0, "{is} {now}");
    assert_eq!((h.state().pattern_picked, h.state().selection.as_slice()), (Some(roof), [roof].as_slice()));
}

#[test]
fn a_bays_courses_are_picked_aligned_to_a_level_and_locked_in_an_elevation() {
    let mut h =
        app(r#"fill_pattern {"name": "Siding", "target": "model", "lines": [{"angle": 0, "spacing": 400}, {"angle": 90, "spacing": 900}]}
material {"name": "Boards", "surface": "Siding"}
type {"category": "wall", "name": "Boards", "layers": [{"function": "structure", "material": "Boards", "thickness": 100}]}
wall {"points": [[6000, 0], [2000, 0]], "arc": -120, "type": "Boards", "height": 5000, "level": "Level 1"}
section {"start": [0, -5000], "end": [9000, -5000]}"#);
    let (wall, view) = (ids(&h, "wall")[0], ids(&h, "section")[0]);
    h.state_mut().open_sheet(Sheet::Section(view));
    h.run();
    h.run();
    let is = |h: &Harness<BimApp>| h.state().session.model.wall(wall).unwrap().surface_patterns;
    // A course away from the bay's middle, clear of its joints and of Level 2.
    let d = &h.state().cut.drawn.as_ref().unwrap().4;
    let course = (0..150)
        .map(|i| P2(3300.0, 1200.0 + 10.0 * f64::from(i)))
        .find_map(|q| {
            d.pattern_line(d.view.px(q), 1.0).filter(|(of, (a, b))| *of == wall && (a.1 - b.1).abs() < 1.0).map(|l| P2(q.0, l.1.0.1))
        })
        .expect("a course of the bay");
    h.state_mut().selection = vec![wall];
    h.run();
    hover(&mut h, course);
    key(&mut h, Key::Tab);
    assert_eq!(h.state().pattern_picked, Some(wall), "{}", h.state().status.text);
    key(&mut h, Key::ArrowUp);
    assert!(is(&h).exterior.start.1.is_some() && is(&h).interior == Default::default(), "{:?}", is(&h));
    key(&mut h, Key::Delete);
    assert!(is(&h).is_none() && ids(&h, "wall") == [wall]);
    key(&mut h, Key::Escape);
    key(&mut h, Key::Escape);
    // Level 2 is at 3000: its line right of the bay, then the course.
    shortcut(&mut h, "AL");
    click(&mut h, P2(8000.0, 3000.0));
    assert!(matches!(h.state().tool, Tool::Align(Some(_))), "{}", h.state().status.text);
    click(&mut h, course);
    let up = is(&h).exterior.start.1.expect("aligned");
    assert!(((up - 3000.0 + 200.0).rem_euclid(400.0) - 200.0).abs() < 0.01, "{up} {}", h.state().status.text);
    press(&mut h, "Lock pattern");
    assert!(is(&h).exterior.lock.is_some(), "{}", h.state().status.text);
}
