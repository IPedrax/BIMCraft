//! Curtain walls in the desktop: the tool, Fixed Grid drawing, the message about a malformed last segment, and Edit Pattern.

use super::*;
use bimcraft_core::model::Wall;

/// The walls, as the model has them.
fn walls(h: &Harness<BimApp>) -> Vec<(Id, Wall)> {
    let m = &h.state().session.model;
    m.elements.iter().filter_map(|(id, e)| if let Element::Wall(w) = e { Some((*id, w.clone())) } else { None }).collect()
}

const FIXED: &str =
    r#"type {"category":"wall","name":"Fixed CW","curtain":{"columns":{"segments":[1000],"fit":"fixed"},"rows":{"segments":[3000]}}}"#;
const LOOSE: &str = r#"type {"category":"wall","name":"Loose CW","curtain":{"columns":{"segments":[1000]},"rows":{"segments":[3000]}}}"#;

fn draw_wall(h: &mut Harness<BimApp>, name: &str, from: P2, to: P2) {
    h.state_mut().types.insert("wall", name.to_string());
    tool(h, "Wall");
    h.state_mut().types.insert("wall", name.to_string());
    click(h, from);
    click(h, to);
}

#[test]
fn the_curtain_wall_tool_draws_a_wall_of_a_curtain_type_on_its_face() {
    let mut h = app("");
    press(&mut h, "Architecture");
    press(&mut h, "Build ▾");
    press(&mut h, "Curtain Wall");
    assert_eq!(h.state().types.get("wall").map(String::as_str), Some("Curtain Wall"));
    click(&mut h, P2(0.0, 0.0));
    click(&mut h, P2(6000.0, 0.0));
    key(&mut h, Key::Escape);
    let w = walls(&h);
    assert_eq!(w.len(), 1, "{}", h.state().status.text);
    assert_eq!(w[0].1.type_name, "Curtain Wall");
    assert_eq!(w[0].1.location, bimcraft_core::model::Location::ExteriorFinish);
    // Back to the plain tool, a plain wall.
    key(&mut h, Key::Escape);
    tool(&mut h, "Wall");
    assert_ne!(h.state().types.get("wall").map(String::as_str), Some("Curtain Wall"));
}

#[test]
fn a_fixed_grid_snaps_the_length_drawn_and_a_chain_goes_on_from_there() {
    let mut h = app(FIXED);
    // The background grid's snapping is off for this drawing, whatever it is set to.
    h.state_mut().grid_snapping = true;
    h.state_mut().types.insert("wall", "Fixed CW".to_string());
    tool(&mut h, "Wall");
    h.state_mut().types.insert("wall", "Fixed CW".to_string());
    assert!(h.state().drawing_fixed_curtain().is_some());
    click(&mut h, P2(0.0, 0.0));
    click(&mut h, P2(3300.0, 0.0));
    click(&mut h, P2(3000.0, 2200.0));
    let w = walls(&h);
    assert_eq!(w.len(), 2, "{}", h.state().status.text);
    assert_eq!(w[0].1.end, P2(3000.0, 0.0));
    assert_eq!(w[1].1.start, P2(3000.0, 0.0), "the chain goes on from the end the wall got");
    assert_eq!(w[1].1.end, P2(3000.0, 2000.0));
    key(&mut h, Key::Escape);
    key(&mut h, Key::Escape);
    assert_eq!(h.state().drawing_fixed_curtain(), None);
}

#[test]
fn a_malformed_last_segment_asks_and_removing_the_grid_keeps_the_length() {
    let mut h = app(LOOSE);
    draw_wall(&mut h, "Loose CW", P2(0.0, 0.0), P2(3100.0, 0.0));
    let message = bimcraft_core::curtain::MALFORMED;
    assert!(h.query_by_label(message).is_some(), "{}", h.state().status.text);
    press(&mut h, "Remove last interior grid");
    assert!(h.query_by_label(message).is_none());
    key(&mut h, Key::Escape);
    let (_, w) = walls(&h).remove(0);
    assert!(w.curtain.as_ref().is_some_and(|c| c.absorb_columns));
    assert_eq!(w.end, P2(3100.0, 0.0), "the wall keeps its length");
    assert!(bimcraft_core::curtain::malformed_walls(&h.state().session.model).is_empty());
}

#[test]
fn i_will_fix_it_myself_leaves_the_wall_and_doesnt_ask_again_for_it() {
    let mut h = app(LOOSE);
    draw_wall(&mut h, "Loose CW", P2(0.0, 0.0), P2(3100.0, 0.0));
    let message = bimcraft_core::curtain::MALFORMED;
    press(&mut h, "I will fix it myself");
    assert!(h.query_by_label(message).is_none());
    assert_eq!(walls(&h)[0].1.curtain, None);
    key(&mut h, Key::Escape);
    // Another command: the same wall isn't asked about again; a new malformed one is.
    h.state_mut().run("level", serde_json::json!({"elevation": 9000}));
    h.run();
    assert!(h.query_by_label(message).is_none());
    draw_wall(&mut h, "Loose CW", P2(0.0, 2000.0), P2(3100.0, 2000.0));
    assert!(h.query_by_label(message).is_some());
    press(&mut h, "I will fix it myself");
}

#[test]
fn a_wall_that_fits_asks_nothing_and_opening_a_file_doesnt_ask() {
    let mut h = app(&format!("{LOOSE}\nwall {{\"points\": [[0, 0], [3100, 0]], \"type\": \"Loose CW\", \"height\": 3000}}"));
    assert!(h.query_by_label(bimcraft_core::curtain::MALFORMED).is_none(), "already so when it opened");
    draw_wall(&mut h, "Loose CW", P2(0.0, 2000.0), P2(3000.0, 2000.0));
    assert!(h.query_by_label(bimcraft_core::curtain::MALFORMED).is_none());
}

#[test]
fn edit_pattern_adds_segments_and_sets_each_panel_and_mullion() {
    let mut h = app(LOOSE);
    h.state_mut().open_curtain_editor("Loose CW");
    h.run();
    press(&mut h, "Add Column");
    type_into(&mut h, "Column B", "650");
    press(&mut h, "Panel B1");
    choose(&mut h, "Panel Type", "Spandrel");
    press(&mut h, "Vertical B1");
    choose(&mut h, "Mullion Type", "None");
    press(&mut h, "Horizontal A1");
    choose(&mut h, "Join", "Mitre");
    choose(&mut h, "Column Fit", "Fixed Grid");
    choose(&mut h, "Column Justification", "Centre");
    press(&mut h, "OK");
    let m = &h.state().session.model;
    let l = m.types.wall["Loose CW"].curtain.as_ref().unwrap();
    assert_eq!(l.columns.segments, [1000.0, 650.0]);
    assert_eq!(l.panels[0][0].as_deref(), Some("Glazed"));
    assert_eq!(l.panels[0][1].as_deref(), Some("Spandrel"));
    assert_eq!(l.vertical[0][1], None);
    assert!(l.vertical[0][0].is_some());
    assert_eq!(l.horizontal[0][0].as_ref().unwrap().join, bimcraft_core::curtain::Join::Mitre);
    assert_eq!(l.columns.fit, bimcraft_core::curtain::Fit::Fixed);
    assert_eq!(l.columns.justify, bimcraft_core::curtain::Justify::Centre);
    assert!(h.state().curtain_editor.is_none());
}

#[test]
fn edit_pattern_fits_evenly_and_anchors_rows_to_levels() {
    let mut h = app(LOOSE);
    h.state_mut().open_curtain_editor("Loose CW");
    h.run();
    choose(&mut h, "Column Fit", "Fit Evenly");
    pick(&mut h, Role::CheckBox, "Restart pattern at levels crossing");
    press(&mut h, "OK");
    let l = h.state().session.model.types.wall["Loose CW"].curtain.clone().unwrap();
    assert_eq!(l.columns.fit, bimcraft_core::curtain::Fit::Evenly);
    assert!(l.anchor_rows);
}

#[test]
fn cancel_leaves_the_pattern_as_it_was() {
    let mut h = app(LOOSE);
    let before = h.state().session.model.types.wall["Loose CW"].clone();
    h.state_mut().open_curtain_editor("Loose CW");
    h.run();
    press(&mut h, "Add Row");
    press(&mut h, "Cancel");
    assert_eq!(h.state().session.model.types.wall["Loose CW"], before);
}

#[test]
fn type_properties_of_a_curtain_wall_opens_edit_pattern_and_shows_a_thickness_it_cant_type() {
    let mut h = app(LOOSE);
    h.state_mut().type_dialog =
        Some(crate::properties::TypeDialog::new(&h.state().session.model, "wall", "Loose CW".into(), Vec::new(), true));
    h.run();
    assert!(h.query_by_label("Up").is_none());
    press(&mut h, "Edit…");
    assert!(h.state().curtain_editor.is_some());
    // Over Type Properties, its own Cancel is the later one.
    h.get_all_by_label("Cancel").last().unwrap().click();
    h.run();
    assert!(h.state().curtain_editor.is_none() && h.state().type_dialog.is_some());
    // Duplicate keeps the pattern.
    press(&mut h, "Duplicate…");
    type_into(&mut h, "New type", "Copy CW");
    press(&mut h, "Create");
    let m = &h.state().session.model;
    assert_eq!(m.types.wall.get("Copy CW").and_then(|t| t.curtain.clone()), m.types.wall["Loose CW"].curtain);
}

#[test]
fn the_browser_edits_a_panel_and_a_mullions_type() {
    let mut h = app("");
    let mullion = crate::properties::TypeDialog::new(&h.state().session.model, "mullion", "50 x 150".into(), Vec::new(), true);
    h.state_mut().type_dialog = Some(mullion);
    h.run();
    type_into(&mut h, "Y Offset", "20");
    type_into(&mut h, "Width", "60");
    press(&mut h, "OK");
    let t = &h.state().session.model.types.mullion["50 x 150"];
    assert_eq!((t.width(), t.offset_y), (60.0, 20.0), "{}", h.state().status.text);
}

#[test]
fn a_curtain_wall_shows_no_wall_layers_a_plain_one_does_in_both_profiles() {
    for rev in [false, true] {
        let script = "wall {\"points\":[[0,0],[6000,0]],\"type\":\"Curtain Wall\"}\nwall {\"points\":[[0,3000],[6000,3000]]}";
        let mut h = if rev { app(script) } else { bimcraft(script) };
        let w = walls(&h);
        let (curtain, plain) =
            (w.iter().find(|x| x.1.type_name == "Curtain Wall").unwrap().0, w.iter().find(|x| x.1.type_name != "Curtain Wall").unwrap().0);
        h.state_mut().selection = vec![plain];
        h.run();
        assert!(h.query_by_label("Wall layers").is_some(), "rev {rev}: a plain wall has them");
        h.state_mut().selection = vec![curtain];
        h.run();
        assert!(h.query_by_label("Wall layers").is_none(), "rev {rev}: not a curtain wall");
    }
}

// One part of a wall, picked with Tab.

const TALL: &str = r#"type {"category":"wall","name":"Tall","curtain":{"columns":{"segments":[2000]},"rows":{"segments":[3000]}}}
wall {"points":[[0,0],[4000,0]],"type":"Tall","height":6000}"#;

fn tall_wall(h: &Harness<BimApp>) -> Id {
    walls(h).iter().find(|w| w.1.type_name == "Tall").map(|w| w.0).unwrap()
}

#[test]
fn a_curtain_walls_layout_is_worked_out_once_for_each_model() {
    let mut h = app(TALL);
    let id = tall_wall(&h);
    let laid = crate::curtain::Laid::default();
    let m = h.state().session.model.clone();
    let first = laid.of(&m, id);
    assert!(std::sync::Arc::ptr_eq(&first, &laid.of(&m, id)), "the same model: kept");
    assert_eq!(*first, bimcraft_core::curtain::layout(&m, m.wall(id).unwrap()));
    h.state_mut().run("curtain_grid", serde_json::json!({"wall": id, "way": "vertical", "at": 1500}));
    let m = h.state().session.model.clone();
    let now = laid.of(&m, id);
    assert_eq!(*now, bimcraft_core::curtain::layout(&m, m.wall(id).unwrap()), "a new model: worked out again");
    assert_ne!(*now, *first);
    assert_eq!(*laid.of(&m, 0), bimcraft_core::curtain::Layout::default(), "no such wall, no layout");
}

/// The wall selected, the cursor on it at `along`, and Tab pressed `times` times.
fn tab_to(h: &mut Harness<BimApp>, along: f64, times: usize) {
    let id = tall_wall(h);
    h.state_mut().selection = vec![id];
    let at = h.state().screen(P2(along, 0.0));
    h.hover_at(at);
    h.run();
    for _ in 0..times {
        key(h, Key::Tab);
    }
}

#[test]
fn tab_goes_from_a_selected_curtain_wall_to_the_parts_under_the_cursor_and_back() {
    use bimcraft_core::curtain::Address::{Cell, Vertical};
    let mut h = app(TALL);
    let id = tall_wall(&h);
    tab_to(&mut h, 1000.0, 1);
    assert_eq!(h.state().curtain_part, Some((id, Cell { column: 0, row: 0 })), "the panel at the cut plane");
    assert_eq!(h.state().selection, [id], "the wall stays selected");
    key(&mut h, Key::Tab);
    assert_eq!(h.state().curtain_part, None, "and back to the whole wall");
    // On a line, its mullion first.
    let mut h = app(TALL);
    tab_to(&mut h, 2000.0, 1);
    assert_eq!(h.state().curtain_part, Some((id, Vertical { column: 1, row: 0 })));
    key(&mut h, Key::Tab);
    key(&mut h, Key::Tab);
    assert_eq!(h.state().curtain_part, Some((id, Cell { column: 1, row: 0 })));
    // Selecting something else lets it go.
    h.state_mut().selection.clear();
    h.run();
    assert_eq!(h.state().curtain_part, None);
}

#[test]
fn cg_as_and_pw_are_curtain_grid_add_remove_segments_and_replace_panel_with_wall() {
    use bimcraft_core::curtain::GridWay;
    let mut h = app(TALL);
    shortcut(&mut h, "CG");
    assert_eq!(h.state().tool, crate::Tool::Modify, "with no curtain wall selected, nothing");
    let id = select_tall(&mut h);
    shortcut(&mut h, "CG");
    assert_eq!(h.state().tool, crate::Tool::CurtainGrid { wall: id, way: GridWay::Vertical });
    key(&mut h, Key::Escape);
    shortcut(&mut h, "AS");
    assert_eq!(h.state().tool, crate::Tool::CurtainSegment { wall: id });
    key(&mut h, Key::Escape);
    assert_eq!(h.state().selection, [id]);
    tab_to(&mut h, 1000.0, 1);
    shortcut(&mut h, "PW");
    let made = walls(&h).into_iter().find(|x| x.1.panel_of.is_some()).map(|x| x.0).expect("a wall in the cell");
    assert_eq!(h.state().selection, [made]);
}

#[test]
fn a_door_clicked_on_a_curtain_panel_fills_the_panel_with_the_family() {
    let mut h = app(TALL);
    tool(&mut h, "Door");
    click(&mut h, P2(1000.0, 0.0));
    let m = &h.state().session.model;
    let wall = tall_wall(&h);
    assert!(!walls(&h).iter().any(|x| x.1.panel_of.is_some()), "no panel wall stands there");
    let door = m.elements.iter().find_map(|(_, e)| match e {
        Element::Door(o) if o.host == m.guid(wall) && o.cell.is_some() => Some(o),
        _ => None,
    });
    assert!(door.is_some(), "the door fills the panel: {}", h.state().status.text);
    assert!(h.state().selection.iter().any(|id| matches!(m.elements.get(*id), Some(Element::Door(_)))));
}

#[test]
fn a_panel_wall_replaces_the_picked_panel_and_takes_a_door() {
    let mut h = app(TALL);
    let id = tall_wall(&h);
    tab_to(&mut h, 1000.0, 1);
    h.state_mut().replace_panel_with_wall();
    let w = walls(&h);
    let (made, wall) = w.iter().find(|x| x.1.panel_of.is_some()).expect("a wall in the cell");
    assert_eq!(wall.panel_of.unwrap().column, 0);
    assert_eq!(h.state().selection, [*made], "the wall is what's selected now");
    assert_eq!(h.state().curtain_part, None);
    let m = &h.state().session.model;
    let host = m.wall(id).unwrap();
    assert!(
        !bimcraft_core::curtain::layout(m, host)
            .parts
            .iter()
            .any(|p| p.address == bimcraft_core::curtain::Address::Cell { column: 0, row: 0 })
    );
}

#[test]
fn a_merged_panel_picked_is_replaced_with_one_wall_over_all_of_it() {
    let mut h = app(TALL);
    let id = tall_wall(&h);
    let gone = serde_json::json!({"part": "vertical", "column": 1, "row": 0});
    h.state_mut().run("curtain_segment", serde_json::json!({"wall": id, "parts": [gone]}));
    // Over the second cell, Tab picks the merged panel, named by its first.
    tab_to(&mut h, 3000.0, 1);
    assert_eq!(h.state().curtain_part, Some((id, bimcraft_core::curtain::Address::Cell { column: 0, row: 0 })));
    h.state_mut().replace_panel_with_wall();
    let w = walls(&h);
    let (made, wall) = w.iter().find(|x| x.1.panel_of.is_some()).expect("a wall in the merged panel");
    assert_eq!(h.state().selection, [*made]);
    let long = wall.start.dist(wall.end);
    assert!(long > 3800.0, "over both cells: {long} mm");
}

#[test]
fn delete_takes_only_the_picked_part_and_reset_brings_it_back() {
    use bimcraft_core::curtain::{self, Address::Cell};
    let mut h = app(TALL);
    let id = tall_wall(&h);
    tab_to(&mut h, 1000.0, 1);
    key(&mut h, Key::Delete);
    let panel = |h: &Harness<BimApp>| {
        let m = &h.state().session.model;
        m.wall(id).is_some_and(|w| curtain::layout(m, w).parts.iter().any(|p| p.address == Cell { column: 0, row: 0 }))
    };
    assert!(h.state().session.model.wall(id).is_some(), "the wall is still there");
    assert!(!panel(&h), "the panel isn't");
    assert_eq!(h.state().curtain_part, Some((id, Cell { column: 0, row: 0 })), "its place stays picked");
    press(&mut h, "As in the Pattern");
    assert!(panel(&h));
}

#[test]
fn nothing_of_a_part_shows_for_a_plain_wall_and_tab_still_cycles() {
    let mut h = app(r#"wall {"points":[[0,0],[4000,0]]}"#);
    let id = walls(&h)[0].0;
    h.state_mut().selection = vec![id];
    let at = h.state().screen(P2(1000.0, 0.0));
    h.hover_at(at);
    h.run();
    key(&mut h, Key::Tab);
    assert_eq!(h.state().curtain_part, None);
    assert!(h.query_by_label("Replace with Wall").is_none());
}

#[test]
fn tab_in_3d_reaches_a_part_above_the_plans_cut_plane() {
    use bimcraft_core::curtain::{self, Address::Cell};
    let mut h = app(TALL);
    let id = tall_wall(&h);
    browse(&mut h, "{3D}");
    h.run();
    h.state_mut().selection = vec![id];
    h.run();
    let (m, w) = (&h.state().session.model, walls(&h).into_iter().find(|x| x.0 == id).unwrap().1);
    let plane = curtain::grid_plane(m, &w);
    let at = {
        let q = bimcraft_core::walls::Axis::of(&w).at(1000.0, plane);
        h.state().screen3([q.0, q.1, 4500.0])
    };
    h.hover_at(at);
    h.run();
    key(&mut h, Key::Tab);
    assert_eq!(h.state().curtain_part, Some((id, Cell { column: 0, row: 1 })), "the upper row");
}

#[test]
fn the_pattern_s_preview_says_what_to_do_in_it() {
    let mut h = app(LOOSE);
    h.state_mut().open_curtain_editor("Loose CW");
    h.run();
    let hint = h.get_by_label("Select members in the preview panel to edit them.").rect();
    // What comes after the preview is under it, not over it.
    let module = h.get_by_label_contains("Module").rect();
    assert!(module.top() > hint.bottom() + 200.0, "{module:?} under {hint:?}");
}

#[test]
fn visibility_graphics_lists_panels_and_mullions_under_walls_and_tab_skips_what_a_view_hides() {
    use bimcraft_core::curtain::Address::Cell;
    let mut h = app(TALL);
    let id = tall_wall(&h);
    let level = h.state().session.model.levels()[0].0;
    let hidden = |h: &Harness<BimApp>, c: &str| bimcraft_core::graphics::graphics_of(&h.state().session.model, level).unwrap().hides(c);
    assert!(!hidden(&h, "mullion"));
    h.state_mut().session.execute("graphics", &serde_json::json!({"view": level, "categories": {"mullion": {"hidden": true}}})).unwrap();
    assert!(hidden(&h, "mullion") && !hidden(&h, "curtainpanel"));
    h.run();
    // Beside a grid line, where the mullion would come first, Tab goes to the panel.
    h.state_mut().selection = vec![id];
    let w = walls(&h).into_iter().find(|x| x.0 == id).unwrap().1;
    let plane = bimcraft_core::curtain::grid_plane(&h.state().session.model, &w);
    let at = h.state().screen(bimcraft_core::walls::Axis::of(&w).at(1960.0, plane));
    h.hover_at(at);
    h.run();
    // The mullion is hidden: its grid, which is no part to hide, and the panel.
    key(&mut h, Key::Tab);
    assert_eq!(h.state().curtain_part, Some((id, bimcraft_core::curtain::Address::VerticalGrid { column: 1, row: 0 })));
    key(&mut h, Key::Tab);
    assert_eq!(h.state().curtain_part, Some((id, Cell { column: 0, row: 0 })));
}

#[test]
fn tab_in_a_section_reaches_a_part_of_the_wall_it_looks_at() {
    use bimcraft_core::curtain::Address::Cell;
    let script = format!("{TALL}\nsection {{\"start\": [-1000, -3000], \"end\": [9000, -3000]}}");
    let mut h = app(&script);
    let id = tall_wall(&h);
    let view = {
        let m = &h.state().session.model;
        m.elements.iter().find_map(|(k, e)| matches!(e, Element::Section(_)).then_some(*k)).unwrap()
    };
    h.state_mut().open_sheet(Sheet::Section(view));
    h.run();
    h.state_mut().selection = vec![id];
    h.run();
    let (m, w) = (&h.state().session.model, walls(&h).into_iter().find(|x| x.0 == id).unwrap().1);
    let plane = bimcraft_core::curtain::grid_plane(m, &w);
    let q = bimcraft_core::walls::Axis::of(&w).at(1000.0, plane);
    let shown = h.state().canvas.view(view).unwrap();
    let (cam, _) = bimcraft_core::render::section_camera(m, view, shown).unwrap();
    let (x, y, _) = cam.project([q.0, q.1, 4500.0]);
    let at = h.state().canvas.rect.min + egui::vec2(x as f32, y as f32);
    h.hover_at(at);
    h.run();
    h.run();
    key(&mut h, Key::Tab);
    assert_eq!(h.state().curtain_part, Some((id, Cell { column: 0, row: 1 })), "the upper row");
}

// ---------- mixing curtain parts and project owners ----------

const REAR_WALL: &str = r#"wall {"points":[[0,1000],[4000,1000]],"height":6000}"#;

fn mixed_tab_cycle(h: &mut Harness<BimApp>, at: Pos2, view: &str) {
    use bimcraft_core::curtain::Address::Cell;
    let front = tall_wall(h);
    let rear = walls(h).into_iter().find_map(|(id, _)| (id != front).then_some(id)).unwrap();
    click_at(h, at);
    assert_eq!(h.state().selection, [front], "the first click takes the curtain wall in {view}");

    key(h, Key::Tab);
    assert_eq!(h.state().curtain_part, Some((front, Cell { column: 0, row: 1 })));

    key(h, Key::Tab);
    click_at(h, at);
    assert_eq!(h.state().selection, [front], "one Tab from the panel takes the whole curtain wall in {view}");
    assert_eq!(h.state().curtain_part, None, "the whole-wall stop leaves the panel");

    key(h, Key::Tab);
    assert_eq!(h.state().project_tab.current(), Some(rear), "the next Tab preselects the rear wall in {view}");
    click_at(h, at);
    assert_eq!(h.state().selection, [rear], "Tab and click take the rear wall in {view}");
    assert_eq!(h.state().curtain_part, None);

    key(h, Key::Tab);
    click_at(h, at);
    assert_eq!(h.state().selection, [front], "the cycle wraps to the front wall in {view}");
    assert_eq!(h.state().curtain_part, None);

    key(h, Key::Tab);
    assert_eq!(h.state().curtain_part, Some((front, Cell { column: 0, row: 1 })), "parts remain reachable after wrapping");
    key(h, Key::Tab);
    assert_eq!(h.state().curtain_part, None);
    h.hover_at(at + vec2(4., 0.));
    h.run();
    key(h, Key::Tab);
    assert_eq!(h.state().curtain_part, Some((front, Cell { column: 0, row: 1 })), "moving within the panel resets the cycle");
}

#[test]
fn mixed_curtain_tab_stops_at_the_whole_wall_then_reaches_the_rear_wall_in_a_section() {
    let mut h = app(&format!("{TALL}\n{REAR_WALL}\nsection {{\"start\":[-1000,-3000],\"end\":[9000,-3000]}}"));
    let id = find(&h, |e| matches!(e, Element::Section(_)));
    h.state_mut().open_sheet(Sheet::Section(id));
    h.run();
    h.run();
    let at = h.state().screen(P2(2000., 4500.));
    mixed_tab_cycle(&mut h, at, "section");
}

#[test]
fn mixed_curtain_tab_stops_at_the_whole_wall_then_reaches_the_rear_wall_in_3d() {
    let mut h =
        app(&format!("{TALL}\n{REAR_WALL}\ncamera {}", r#"{"name":"Facing curtain","eye":[2000,-12000,3000],"target":[2000,1000,3000]}"#));
    let id = find(&h, |e| matches!(e, Element::View3D(_)));
    h.state_mut().open_3d(Some(id));
    h.run();
    h.run();
    let at = h.state().screen3([1000., 0., 4500.]);
    mixed_tab_cycle(&mut h, at, "3d");
}

// ---------- grids by hand, and parts by Tab ----------

fn manual_lines(h: &Harness<BimApp>, id: Id) -> Vec<f64> {
    let m = &h.state().session.model;
    let w = m.wall(id).unwrap();
    bimcraft_core::curtain::layout(m, w).columns.iter().filter(|c| c.manual).map(|c| c.from).collect()
}

/// The tall wall selected and the Modify tab's panel on it.
fn select_tall(h: &mut Harness<BimApp>) -> Id {
    let id = tall_wall(h);
    h.state_mut().selection = vec![id];
    h.state_mut().tab = crate::Tab::Modify;
    h.run();
    id
}

#[test]
fn a_selected_curtain_wall_offers_grids_and_a_click_on_it_places_one_with_its_mullion() {
    use bimcraft_core::curtain::{Address, GridWay};
    let mut h = app(TALL);
    assert!(h.query_by_label(crate::lang::t("Add Vertical Grid")).is_none(), "only with a curtain wall selected");
    let id = select_tall(&mut h);
    press(&mut h, "Add Vertical Grid");
    assert_eq!(h.state().tool, crate::Tool::CurtainGrid { wall: id, way: GridWay::Vertical });
    assert_eq!(h.state().selection, [id], "the wall stays selected");
    let at = h.state().screen(P2(1500.0, 0.0));
    h.hover_at(at);
    h.run();
    h.run();
    assert!(h.state().curtain_grid_hover().is_some_and(|(_, x, _)| (x - 1500.0).abs() < 30.0), "the place lights up");
    click(&mut h, P2(1500.0, 0.0));
    let lines = manual_lines(&h, id);
    assert_eq!(lines.len(), 1, "one manual grid");
    assert!((lines[0] - 1500.0).abs() < 30.0, "{lines:?}");
    let m = &h.state().session.model;
    let l = bimcraft_core::curtain::layout(m, m.wall(id).unwrap());
    let c = l.columns.iter().find(|c| c.manual).unwrap().index;
    assert!(l.parts.iter().any(|p| matches!(p.address, Address::Vertical { column, .. } if column == c)), "with mullions");
    // It goes on placing until Esc, the wall still selected.
    click(&mut h, P2(3500.0, 0.0));
    assert_eq!(manual_lines(&h, id).len(), 2);
    key(&mut h, Key::Escape);
    assert_eq!(h.state().tool, crate::Tool::Modify);
    assert_eq!(h.state().selection, [id]);
}

#[test]
fn horizontal_grids_are_placed_on_a_section_not_a_plan() {
    use bimcraft_core::curtain::GridWay;
    let script = format!("{TALL}\nsection {{\"start\": [-1000, -3000], \"end\": [9000, -3000]}}");
    let mut h = wide(&script);
    let id = select_tall(&mut h);
    press(&mut h, "Add Horizontal Grid");
    assert_eq!(h.state().tool, crate::Tool::CurtainGrid { wall: id, way: GridWay::Horizontal });
    click(&mut h, P2(1500.0, 0.0));
    let rows = |h: &Harness<BimApp>| {
        let m = &h.state().session.model;
        bimcraft_core::curtain::layout(m, m.wall(id).unwrap()).rows.iter().filter(|r| r.manual).count()
    };
    assert_eq!(rows(&h), 0, "a plan can't say how high");
    assert!(h.state().status.error, "and says where to do it");
    let view = {
        let m = &h.state().session.model;
        m.elements.iter().find_map(|(k, e)| matches!(e, Element::Section(_)).then_some(*k)).unwrap()
    };
    h.state_mut().open_sheet(Sheet::Section(view));
    h.run();
    let (m, w) = (&h.state().session.model, walls(&h).into_iter().find(|x| x.0 == id).unwrap().1);
    let q = bimcraft_core::walls::Axis::of(&w).at(1000.0, bimcraft_core::curtain::grid_plane(m, &w));
    let shown = h.state().canvas.view(view).unwrap();
    let (cam, _) = bimcraft_core::render::section_camera(m, view, shown).unwrap();
    let (x, y, _) = cam.project([q.0, q.1, 4500.0]);
    let at = h.state().canvas.rect.min + egui::vec2(x as f32, y as f32);
    h.hover_at(at);
    h.run();
    h.run();
    click_at(&mut h, at);
    h.run();
    assert_eq!(rows(&h), 1, "a click on the section places it: {:?} {:?}", h.state().status.text, h.state().tool);
}

#[test]
fn tab_goes_through_the_mullion_the_grid_and_the_panel() {
    use bimcraft_core::curtain::Address::{Cell, Vertical, VerticalGrid};
    let mut h = app(TALL);
    let id = tall_wall(&h);
    tab_to(&mut h, 2000.0, 1);
    assert_eq!(h.state().curtain_part, Some((id, Vertical { column: 1, row: 0 })));
    key(&mut h, Key::Tab);
    assert_eq!(h.state().curtain_part, Some((id, VerticalGrid { column: 1, row: 0 })));
    key(&mut h, Key::Tab);
    assert_eq!(h.state().curtain_part, Some((id, Cell { column: 1, row: 0 })));
    key(&mut h, Key::Tab);
    assert_eq!(h.state().curtain_part, None);
}

#[test]
fn tab_on_a_curtain_wall_not_selected_yet_selects_it_and_its_part() {
    use bimcraft_core::curtain::Address::Cell;
    let mut h = app(TALL);
    let id = tall_wall(&h);
    assert!(h.state().selection.is_empty());
    let at = h.state().screen(P2(1000.0, 0.0));
    h.hover_at(at);
    h.run();
    key(&mut h, Key::Tab);
    assert_eq!(h.state().selection, [id]);
    assert_eq!(h.state().curtain_part, Some((id, Cell { column: 0, row: 0 })));
}

#[test]
fn right_click_on_a_mullion_selects_all_along_its_grid_and_they_change_type_together() {
    use crate::context::Action;
    let mut h = app(TALL);
    let id = tall_wall(&h);
    let offered =
        |h: &Harness<BimApp>| h.state().context_items().iter().flatten().any(|i| i.action == Action::SelectAlongGrid && i.enabled);
    tab_to(&mut h, 2000.0, 1);
    assert!(offered(&h), "a mullion offers it");
    h.state_mut().act(Action::SelectAlongGrid);
    h.run();
    let m = &h.state().session.model;
    let rows = bimcraft_core::curtain::layout(m, m.wall(id).unwrap()).rows.len();
    assert_eq!(h.state().curtain_parts_picked().len(), rows, "every row's");
    let (first, more) = (h.state().curtain_part, h.state().curtain_parts_picked());
    assert!(first.is_some());
    assert!(more.iter().all(|a| matches!(a, bimcraft_core::curtain::Address::Vertical { column: 1, .. })));
    h.state_mut().session.execute("type", &serde_json::json!({"category": "mullion", "name": "Fat", "width": 80, "depth": 150})).unwrap();
    h.state_mut().set_curtain_part_type(Some("Fat".into()));
    h.run();
    let m = &h.state().session.model;
    let l = bimcraft_core::curtain::layout(m, m.wall(id).unwrap());
    let fat = l.parts.iter().filter(|p| l.shapes[p.shape as usize].type_name == "Fat").count();
    assert_eq!(fat, rows);
    // A panel doesn't offer it.
    key(&mut h, Key::Escape);
    let mut h = app(TALL);
    tab_to(&mut h, 1000.0, 1);
    assert!(!offered(&h));
}

#[test]
fn a_grid_picked_by_tab_moves_with_the_move_tool_and_becomes_manual() {
    use bimcraft_core::curtain::Address::VerticalGrid;
    let mut h = app(TALL);
    let id = tall_wall(&h);
    tab_to(&mut h, 2000.0, 2);
    assert_eq!(h.state().curtain_part, Some((id, VerticalGrid { column: 1, row: 0 })));
    assert_eq!(manual_lines(&h, id).len(), 0);
    h.state_mut().set_tool(crate::Tool::Move(None));
    h.run();
    click(&mut h, P2(2000.0, 0.0));
    click(&mut h, P2(2300.0, 0.0));
    let lines = manual_lines(&h, id);
    assert_eq!(lines.len(), 1, "moved, it's manual");
    assert!((lines[0] - 2300.0).abs() < 1.0, "{lines:?}");
    let w = walls(&h).into_iter().find(|x| x.0 == id).unwrap().1;
    assert_eq!((w.start, w.end), (P2(0.0, 0.0), P2(4000.0, 0.0)), "the wall stayed where it is");
    let part = h.state().curtain_part;
    assert!(matches!(part, Some((_, VerticalGrid { .. }))), "and it stays picked: {part:?}");
    // Del on a manual grid takes it off, and the pattern's comes back.
    let picked = part.unwrap().1;
    h.state_mut().delete_curtain_part(id, picked);
    h.run();
    assert!(manual_lines(&h, id).is_empty());
}

#[test]
fn properties_says_whether_a_grid_is_auto_or_manual() {
    let mut h = app(TALL);
    let id = tall_wall(&h);
    tab_to(&mut h, 2000.0, 2);
    h.run();
    assert!(h.query_by_label("Grid Kind: Auto").is_some(), "from the pattern");
    h.state_mut().set_curtain_grid_manual(true);
    h.run();
    h.run();
    assert_eq!(manual_lines(&h, id).len(), 1, "made manual where it stands");
    assert!(h.query_by_label("Grid Kind: Manual").is_some());
}

#[test]
fn the_browser_lists_the_corner_mullion_family_and_its_rotation_is_typed_in_degrees() {
    let h = app(TALL);
    let d = crate::properties::TypeDialog::new(
        &h.state().session.model,
        "cornermullion",
        bimcraft_core::curtain::RECTANGULAR_CORNER.to_string(),
        Vec::new(),
        true,
    );
    let rotation = d.field_text("rotation").unwrap();
    assert_eq!(rotation.trim_end_matches('°').trim(), "45");
    assert!(h.state().session.model.type_names("cornermullion").len() == 2);
}

#[test]
fn a_horizontal_grid_picked_in_a_section_moves_with_the_move_tool() {
    use bimcraft_core::curtain::Address::HorizontalGrid;
    let script = format!("{TALL}\nsection {{\"start\": [-1000, -3000], \"end\": [9000, -3000]}}");
    let mut h = app(&script);
    let id = tall_wall(&h);
    let view = {
        let m = &h.state().session.model;
        m.elements.iter().find_map(|(k, e)| matches!(e, Element::Section(_)).then_some(*k)).unwrap()
    };
    h.state_mut().open_sheet(Sheet::Section(view));
    h.run();
    h.state_mut().selection = vec![id];
    h.state_mut().curtain_part = Some((id, HorizontalGrid { column: 0, row: 1 }));
    h.run();
    h.state_mut().set_tool(crate::Tool::Move(None));
    h.run();
    let (m, w) = (&h.state().session.model, walls(&h).into_iter().find(|x| x.0 == id).unwrap().1);
    let q = bimcraft_core::walls::Axis::of(&w).at(1000.0, bimcraft_core::curtain::grid_plane(m, &w));
    let shown = h.state().canvas.view(view).unwrap();
    let (cam, _) = bimcraft_core::render::section_camera(m, view, shown).unwrap();
    let on = |z: f64| {
        let (x, y, _) = cam.project([q.0, q.1, z]);
        h.state().canvas.rect.min + egui::vec2(x as f32, y as f32)
    };
    let (from, to) = (on(3000.0), on(3600.0));
    click_at(&mut h, from);
    h.run();
    click_at(&mut h, to);
    h.run();
    let m = &h.state().session.model;
    let l = bimcraft_core::curtain::layout(m, m.wall(id).unwrap());
    let moved: Vec<f64> = l.rows.iter().filter(|r| r.manual).map(|r| r.from).collect();
    assert_eq!(moved.len(), 1, "{:?}", h.state().status.text);
    assert!((moved[0] - 3600.0).abs() < 60.0, "{moved:?}");
}

#[test]
fn a_curtain_grid_lands_where_it_is_clicked_with_no_10_mm_grid() {
    let mut h = app(TALL);
    let id = select_tall(&mut h);
    press(&mut h, "Add Vertical Grid");
    click(&mut h, P2(1503.0, 0.0));
    let lines = manual_lines(&h, id);
    assert!((lines[0] - 1503.0).abs() < 0.5, "{lines:?}");
}

#[test]
fn type_properties_of_a_corner_mullion_has_an_auto_rotation_box() {
    let mut h = app("");
    let d = crate::properties::TypeDialog::new(
        &h.state().session.model,
        "cornermullion",
        bimcraft_core::curtain::SQUARE_CORNER.to_string(),
        Vec::new(),
        true,
    );
    h.state_mut().type_dialog = Some(d);
    h.run();
    assert!(!h.state().session.model.types.corner_mullion[bimcraft_core::curtain::SQUARE_CORNER].auto_rotation);
    press(&mut h, "Auto Rotation");
    press(&mut h, "OK");
    assert!(h.state().session.model.types.corner_mullion[bimcraft_core::curtain::SQUARE_CORNER].auto_rotation);
}

#[test]
fn a_curtain_wall_selected_isnt_tinted_and_tab_marks_the_part_in_a_lighter_blue_than_the_hover() {
    let mut h = app(TALL);
    let id = tall_wall(&h);
    let m = &h.state().session.model;
    assert_eq!(crate::curtain::tinted_selection(m, &[id]), Vec::<u64>::new(), "its parts stay as they are drawn");
    assert_eq!(crate::curtain::tinted_hover(m, &[id], Some(id)), None);
    assert_eq!(crate::curtain::tinted_hover(m, &[], Some(id)), Some(id), "until it's selected, hovering it lights it");
    // Lighter than the hover, in each look: more of each channel.
    let (picked, hover) = (crate::curtain::picked_part_color(), crate::style::canvas_pal().accent);
    assert!(picked.r() > hover.r() && picked.g() > hover.g(), "{picked:?} {hover:?}");
    // Under the cursor, what Tab would go to shows; Tab goes there and the next shows.
    tab_to(&mut h, 2000.0, 1);
    let picked = h.state().curtain_part;
    assert!(picked.is_some());
    h.run();
    assert!(h.state().curtain_aim.is_some(), "the next one is lit");
    assert_ne!(h.state().curtain_aim, picked);
}

#[test]
fn tab_reaches_a_grid_line_in_a_section_far_zoomed_out() {
    use bimcraft_core::curtain::Address::VerticalGrid;
    let m_id = |h: &Harness<BimApp>| {
        let m = &h.state().session.model;
        m.elements.iter().find_map(|(k, e)| matches!(e, Element::Section(_)).then_some(*k)).unwrap()
    };
    let script = format!("{TALL}\nsection {{\"start\": [-1000, -3000], \"end\": [9000, -3000]}}");
    let mut h = app(&script);
    let id = select_tall(&mut h);
    let view = m_id(&h);
    let m = h.state().session.model.clone();
    let w = m.wall(id).unwrap();
    // 40 px a metre: a mullion is two pixels, and six pixels off the line is 150 mm.
    let l = bimcraft_core::curtain::layout(&m, w);
    let list = crate::curtain::parts_on_ray(&m, &l, view, id, ray(w, 2000.0 + 140.0).0, ray(w, 2000.0 + 140.0).1, 25.0).unwrap();
    assert!(list.iter().any(|a| matches!(a, VerticalGrid { .. })), "{list:?}");
    let near = crate::curtain::parts_on_ray(&m, &l, view, id, ray(w, 2000.0 + 140.0).0, ray(w, 2000.0 + 140.0).1, 1.0).unwrap();
    assert!(!near.iter().any(|a| matches!(a, VerticalGrid { .. })), "close in it's only 60 mm: {near:?}");
}

/// A ray straight through a wall along x at `along`, 1500 mm up.
fn ray(w: &bimcraft_core::model::Wall, along: f64) -> ([f64; 3], [f64; 3]) {
    let q = bimcraft_core::walls::Axis::of(w).at(along, 0.0);
    ([q.0, q.1 - 1000.0, 1500.0], [q.0, q.1 + 1000.0, 1500.0])
}

#[test]
fn add_remove_segments_clicked_in_a_section_merges_the_panels_and_a_second_click_splits_them() {
    let script = format!("{TALL}\nsection {{\"start\": [-1000, -3000], \"end\": [9000, -3000]}}");
    let mut h = app(&script);
    // Wide enough for the Modify tab to show the curtain wall's tools with the group panels beside them.
    h.set_size(egui::vec2(1800.0, 900.0));
    let id = select_tall(&mut h);
    press(&mut h, "Add/Remove Segments");
    assert_eq!(h.state().tool, crate::Tool::CurtainSegment { wall: id });
    assert_eq!(h.state().selection, [id], "the wall stays selected");
    click(&mut h, P2(1500.0, 0.0));
    assert!(h.state().status.error, "a plan says where to do it");
    let view = {
        let m = &h.state().session.model;
        m.elements.iter().find_map(|(k, e)| matches!(e, Element::Section(_)).then_some(*k)).unwrap()
    };
    h.state_mut().open_sheet(Sheet::Section(view));
    h.run();
    assert_eq!(h.state().tool, crate::Tool::CurtainSegment { wall: id }, "it stays on in a section");
    let line = bimcraft_core::curtain::layout(&h.state().session.model, h.state().session.model.wall(id).unwrap()).columns[1].from;
    let (m, w) = (&h.state().session.model, walls(&h).into_iter().find(|x| x.0 == id).unwrap().1);
    let q = bimcraft_core::walls::Axis::of(&w).at(line + 20.0, bimcraft_core::curtain::grid_plane(m, &w));
    let shown = h.state().canvas.view(view).unwrap();
    let (cam, _) = bimcraft_core::render::section_camera(m, view, shown).unwrap();
    let (x, y, _) = cam.project([q.0, q.1, 500.0]);
    let at = h.state().canvas.rect.min + egui::vec2(x as f32, y as f32);
    let removed = |h: &Harness<BimApp>| h.state().session.model.wall(id).unwrap().curtain.as_ref().map_or(0, |e| e.removed.len());
    h.hover_at(at);
    h.run();
    h.run();
    assert!(h.state().curtain_segment_hover.is_some(), "the stretch lights up");
    click_at(&mut h, at);
    h.run();
    assert_eq!(removed(&h), 1, "{:?}", h.state().status.text);
    click_at(&mut h, at);
    h.run();
    assert_eq!(removed(&h), 0, "and back: {:?}", h.state().status.text);
    key(&mut h, Key::Escape);
    assert_eq!(h.state().tool, crate::Tool::Modify);
    assert_eq!(h.state().selection, [id]);
}

#[test]
fn a_wall_on_its_centre_line_made_a_curtain_wall_asks_which_face_its_line_goes_to() {
    let mut h = app(r#"wall {"points": [[0, 0], [6000, 0]]}"#);
    let wall = walls(&h)[0].0;
    h.state_mut().selection = vec![wall];
    h.run();
    // Cancel: nothing changes, and no error.
    press(&mut h, "Type Selector");
    press(&mut h, "Curtain Wall");
    assert!(h.query_by_label("Curtain Wall Location Line").is_some(), "asked, not refused: {}", h.state().status.text);
    assert_eq!(walls(&h)[0].1.type_name, "Generic - 200mm");
    press(&mut h, "Cancel");
    assert!(h.state().curtain_location.is_none());
    assert_eq!(walls(&h)[0].1.type_name, "Generic - 200mm");
    // The exterior face: a curtain wall on it, its line moved there, the wall where it was, in one step.
    press(&mut h, "Type Selector");
    press(&mut h, "Curtain Wall");
    press(&mut h, "Finish Face: Exterior");
    let w = walls(&h)[0].1.clone();
    assert_eq!(
        (w.type_name.as_str(), w.location),
        ("Curtain Wall", bimcraft_core::model::Location::ExteriorFinish),
        "{}",
        h.state().status.text
    );
    h.state_mut().session.execute("undo", &json!({})).unwrap();
    assert_eq!(walls(&h)[0].1.type_name, "Generic - 200mm", "one step");
}

/// A project with the profile family "Mull" (a T, 80 by 100, type `Std`).
const MULL: &str = r#"family {"name": "Mull", "category": "profile", "types": {"Std": {}}, "profile": [{"start": [-10, -60], "end": [30, -60]}, {"start": [30, -60], "end": [30, 20]}, {"start": [30, 20], "end": [40, 20]}, {"start": [40, 20], "end": [40, 40]}, {"start": [40, 40], "end": [-40, 40]}, {"start": [-40, 40], "end": [-40, 20]}, {"start": [-40, 20], "end": [-10, 20]}, {"start": [-10, 20], "end": [-10, -60]}]}"#;

#[test]
fn a_mullion_types_profile_is_picked_in_type_properties_and_greys_its_width_and_depth() {
    let mut h = app(MULL);
    let mullion = crate::properties::TypeDialog::new(&h.state().session.model, "mullion", "50 x 150".into(), Vec::new(), true);
    h.state_mut().type_dialog = Some(mullion);
    h.run();
    assert_eq!(combo_value(&h, "Profile"), "Default (Rectangular)");
    choose(&mut h, "Profile", "Mull : Std");
    press(&mut h, "OK");
    let m = &h.state().session.model;
    let t = &m.types.mullion["50 x 150"];
    assert!(t.is_profiled(), "{}", h.state().status.text);
    // Opened again: the profile shown, and its width and depth the outline's box, which can't be typed.
    let again = crate::properties::TypeDialog::new(m, "mullion", "50 x 150".into(), Vec::new(), true);
    h.state_mut().type_dialog = Some(again);
    h.run();
    assert_eq!(combo_value(&h, "Profile"), "Mull : Std");
    assert!(field_text(&h, "Width").starts_with("80"), "{}", field_text(&h, "Width"));
    assert!(h.get_by_role_and_label(Role::TextInput, "Width").accesskit_node().is_disabled());
    // Back to the rectangle, as wide and deep as the box.
    choose(&mut h, "Profile", "Default (Rectangular)");
    press(&mut h, "OK");
    let t = &h.state().session.model.types.mullion["50 x 150"];
    assert!(!t.is_profiled() && t.width() == 80.0 && t.depth() == 100.0, "{:?} {}", t.profile, h.state().status.text);
}

#[test]
fn a_corner_mullion_type_has_no_profile_row() {
    let mut h = app(MULL);
    let corner = crate::properties::TypeDialog::new(&h.state().session.model, "cornermullion", "150 x 150".into(), Vec::new(), true);
    h.state_mut().type_dialog = Some(corner);
    h.run();
    assert!(h.query_by_role_and_label(Role::ComboBox, "Profile").is_none());
    assert!(h.query_by_role_and_label(Role::ComboBox, "Position").is_none(), "not a corner mullion's, as in Revit");
}

#[test]
fn a_mullion_types_angle_and_position_are_set_in_type_properties_as_in_revit() {
    let mut h = app(MULL);
    let mullion = crate::properties::TypeDialog::new(&h.state().session.model, "mullion", "50 x 150".into(), Vec::new(), true);
    h.state_mut().type_dialog = Some(mullion);
    h.run();
    assert_eq!(combo_value(&h, "Position"), "Perpendicular to Face");
    choose(&mut h, "Position", "Parallel to Ground");
    type_into(&mut h, "Angle", "15");
    press(&mut h, "OK");
    let t = &h.state().session.model.types.mullion["50 x 150"];
    assert_eq!(t.position, bimcraft_core::curtain::MullionPosition::ParallelToGround, "{}", h.state().status.text);
    assert_eq!(t.rotation, 15.0);
    // Opened again, both as set.
    let again = crate::properties::TypeDialog::new(&h.state().session.model, "mullion", "50 x 150".into(), Vec::new(), true);
    h.state_mut().type_dialog = Some(again);
    h.run();
    assert_eq!(combo_value(&h, "Position"), "Parallel to Ground");
    assert!(field_text(&h, "Angle").starts_with("15"), "{}", field_text(&h, "Angle"));
}

/// Type Properties of a mullion type with its Profile set, for a person to look at: `BIMCRAFT_MULLION_SHOTS=<folder>` writes it in
/// both layouts, light and dark.
#[test]
fn mullion_profile_screenshots() {
    let Ok(folder) = std::env::var("BIMCRAFT_MULLION_SHOTS") else { return };
    std::fs::create_dir_all(&folder).unwrap();
    for (prof, own) in [("bimcraft", true), ("rev", false)] {
        for (dark, look) in [(false, "light"), (true, "dark")] {
            let mut h = if own { bimcraft(MULL) } else { app(MULL) };
            h.set_size(egui::vec2(1400.0, 900.0));
            if dark {
                h.ctx.set_theme(egui::Theme::Dark);
            }
            h.state_mut()
                .run("type", serde_json::json!({"category": "mullion", "name": "50 x 150", "profile": {"family": "Mull", "type": "Std"}}));
            let d = crate::properties::TypeDialog::new(&h.state().session.model, "mullion", "50 x 150".into(), Vec::new(), true);
            h.state_mut().type_dialog = Some(d);
            h.run_steps(8);
            h.render().unwrap().save(std::path::Path::new(&folder).join(format!("type-properties-{prof}-{look}.png"))).unwrap();
        }
    }
}
