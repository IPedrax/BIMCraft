//! S2: picking through overlapping elements in a family view.
mod evidence;
mod review_elevation;
mod review_modal;

use super::family_box_select::{BOXES, click_with_mods, selected};
use super::family_drag_move::{drag, ed, near, points, shift};
use super::family_views::{click_family, editor, open, view};
use super::*;
use crate::editor::select_box::Picked;
use bimcraft_core::family::views::{Side, Which};

// The probe lies inside both forms, away from their edges, shape handles and the centre planes.
const OVERLAP: &str = concat!(
    r#"family {"name": "Overlap", "category": "generic", "types": {"T": {}}, "forms": ["#,
    r#"{"profile": [[100, 300], [900, 300], [900, 900], [100, 900]], "to": 600},"#,
    r#"{"profile": [[500, 100], [1300, 100], [1300, 700], [500, 700]], "to": 300}]}"#,
);
const PROBE: [f64; 3] = [700.0, 500.0, 0.0];

pub(super) const JAMB_AND_FLANGE: &str = r#"family {"name":"Jamb and flange","category":"window","parameters":[{"name":"Width","value":1200},{"name":"Height","value":1500}],"types":{"A":{}},"forms":[{"profile":[[440,-30],[560,-30],[560,30],[440,30]],"from":400,"to":1000},{"profile":[[420,240],[860,240],[860,280],[420,280]],"from":400,"to":1000}]}"#;

#[test]
fn tab_over_two_overlapping_forms_in_plan_selects_the_second_then_wraps() {
    let (mut h, _) = open(OVERLAP, "Overlap");
    view(&mut h, Some(Which::Plan));
    assert!(h.state().select_by_face);
    click_family(&mut h, PROBE);
    assert_eq!(selected(&h), vec![Picked::Form(0)], "the taller form is first");
    assert_eq!(editor(&h).views.stack, [Picked::Form(0), Picked::Form(1)]);
    key(&mut h, Key::Tab);
    assert_eq!(editor(&h).views.stack_at, 1);
    assert_eq!(editor(&h).lit_name().as_deref(), Some("2. Extrusion"));
    h.run();
    let bar = h.get_by_label("Filter Selection").rect().center().y;
    assert!(h.get_all_by_label("2. Extrusion").any(|n| (n.rect().center().y - bar).abs() < 10.0));
    click_family(&mut h, PROBE);
    assert_eq!(selected(&h), vec![Picked::Form(1)], "Tab then click selects the lower form");
    shift_key(&mut h, Key::Tab);
    assert_eq!(editor(&h).lit(), Some(Picked::Form(0)), "Shift+Tab highlights the taller form again");
    click_family(&mut h, PROBE);
    assert_eq!(selected(&h), vec![Picked::Form(0)], "Shift+Tab wraps to the taller form");
}

#[test]
fn tab_in_front_elevation_selects_the_farther_form_at_the_same_point() {
    let (mut h, _) = open(OVERLAP, "Overlap");
    view(&mut h, Some(Which::Elevation(Side::Front)));
    let probe = [700.0, 0.0, 150.0];
    click_family(&mut h, probe);
    assert_eq!(selected(&h), vec![Picked::Form(1)], "the nearer front face takes the ordinary click");
    assert_eq!(editor(&h).views.stack, [Picked::Form(1), Picked::Form(0)]);
    key(&mut h, Key::Tab);
    click_family(&mut h, probe);
    assert_eq!(selected(&h), vec![Picked::Form(0)], "Tab reaches the farther form in elevation");
    key(&mut h, Key::Tab);
    click_family(&mut h, probe);
    assert_eq!(selected(&h), vec![Picked::Form(1)], "the same pointer wraps back to the nearer face");
}

#[test]
fn select_pinned_off_leaves_a_pinned_form_out_of_the_stack() {
    let (mut h, _) = open(OVERLAP, "Overlap");
    view(&mut h, Some(Which::Plan));
    click_family(&mut h, PROBE);
    ed(&mut h).pin_selected(true);
    h.run();
    hover_family(&mut h, PROBE);
    assert_eq!(editor(&h).views.stack, [Picked::Form(0), Picked::Form(1)], "what is pinned is taken while the switch is on");
    // The pointer hasn't moved: the switch alone makes the stack again.
    h.state_mut().select_pinned = false;
    h.run();
    assert_eq!(editor(&h).views.stack, [Picked::Form(1)]);
    click_family(&mut h, PROBE);
    assert_eq!(selected(&h), [Picked::Form(1)], "the click passes over the pinned form to the one under it");
}

#[test]
fn cut_geometry_takes_the_clicks_and_empties_the_stack() {
    let (mut h, _) = open(OVERLAP, "Overlap");
    view(&mut h, Some(Which::Plan));
    hover_family(&mut h, PROBE);
    assert_eq!(editor(&h).views.stack.len(), 2);
    let cutting = crate::editor::cutting::Cutting { mode: crate::editor::cutting::CutTool::Cut, first: None };
    ed(&mut h).views.cutting = Some(cutting);
    h.run();
    assert!(editor(&h).views.stack.is_empty() && editor(&h).lit().is_none());
    click_family(&mut h, PROBE);
    assert!(editor(&h).views.cutting.is_some_and(|c| c.first.is_some()), "the click picks the tool's first form");
}

fn hover_family(h: &mut Harness<BimApp>, point: [f64; 3]) {
    h.hover_at(editor(h).views.screen_of(point).expect("point in the test view"));
    h.run();
}

#[test]
fn a_drag_after_tab_moves_only_the_unselected_lower_form() {
    let (mut h, _) = open(OVERLAP, "Overlap");
    view(&mut h, Some(Which::Plan));
    assert!(!h.state().drag_on_selection);
    let (top, bottom) = (points(&h, 0), points(&h, 1));
    hover_family(&mut h, PROBE);
    key(&mut h, Key::Tab);
    assert_eq!(editor(&h).lit(), Some(Picked::Form(1)));
    assert!(selected(&h).is_empty());
    drag(&mut h, PROBE, [200.0, 0.0, 0.0], Modifiers::NONE);
    assert_eq!(selected(&h), [Picked::Form(1)]);
    assert_eq!(points(&h, 0), top);
    let [dx, dy] = shift(&bottom, &points(&h, 1));
    assert!(near(dx, 200.0) && near(dy, 0.0), "{dx}, {dy}");
}

#[test]
fn modifiers_apply_to_the_form_chosen_with_tab() {
    let (mut h, _) = open(OVERLAP, "Overlap");
    view(&mut h, Some(Which::Plan));
    click_family(&mut h, PROBE);
    key(&mut h, Key::Tab);
    click_with_mods(&mut h, PROBE, Modifiers::CTRL);
    assert_eq!(selected(&h), [Picked::Form(0), Picked::Form(1)]);
    click_with_mods(&mut h, PROBE, Modifiers::SHIFT);
    assert_eq!(selected(&h), [Picked::Form(0)]);
}

#[test]
fn a_double_click_edits_the_form_chosen_with_tab() {
    // Each queued button event consumes a frame. Keep both clicks within the desktop double-click interval.
    let mut h = app_at(OVERLAP, 0.05);
    h.set_size(vec2(1600.0, 1200.0));
    h.state_mut().edit_family("Overlap");
    h.run();
    view(&mut h, Some(Which::Plan));
    h.run_steps(15);
    hover_family(&mut h, PROBE);
    key(&mut h, Key::Tab);
    assert_eq!(editor(&h).lit(), Some(Picked::Form(1)));
    let p = editor(&h).views.screen_of(PROBE).unwrap();
    for down in [true, false, true, false] {
        h.event(button(p, down));
    }
    h.run();
    assert_eq!(editor(&h).sketch.as_ref().map(|s| s.index), Some(Some(1)));
}

#[test]
fn a_double_click_on_a_tab_highlighted_reference_line_leaves_the_form_sketch_closed() {
    let family = json!({"name":"Lined slab","category":"generic","types":{"T":{}},
        "forms":[{"profile":[[100,300],[1300,300],[1300,900],[100,900]],"to":300}],
        "ref_lines":[{"start":[300,500,0],"end":[1100,500,0]},
                     {"start":[700,330,0],"end":[700,810,0]}]});
    let mut h = app_at(&format!("family {family}"), 0.05);
    h.set_size(vec2(1600.0, 1200.0));
    h.state_mut().edit_family("Lined slab");
    h.run();
    view(&mut h, Some(Which::Plan));
    hover_family(&mut h, PROBE);
    let stack = &editor(&h).views.stack;
    assert!(matches!(stack.as_slice(), [Picked::Line(_), Picked::Line(_), Picked::Form(0)]), "{stack:?}");
    let second_line = stack[1];
    key(&mut h, Key::Tab);
    assert_eq!(editor(&h).lit(), Some(second_line));
    let at = editor(&h).views.screen_of(PROBE).unwrap();
    super::double_click_at(&mut h, at);
    assert!(editor(&h).sketch.is_none(), "double-clicking the highlighted line opened the slab sketch");
    assert_eq!(selected(&h), [second_line]);
}

#[test]
fn a_symbol_stroke_alone_is_lit_and_selected() {
    let (mut h, _) = open(BOXES, "Boxes");
    view(&mut h, Some(Which::Plan));
    let stroke = [70.0, -700.0, 0.0];
    hover_family(&mut h, stroke);
    assert!(editor(&h).views.under.is_empty());
    assert_eq!(editor(&h).views.stack, [Picked::Symbol(0)]);
    click_family(&mut h, stroke);
    assert_eq!(selected(&h), [Picked::Symbol(0)]);
}

#[test]
fn a_dimension_tool_clears_the_free_selection_until_escape() {
    let (mut h, _) = open(OVERLAP, "Overlap");
    view(&mut h, Some(Which::Plan));
    hover_family(&mut h, PROBE);
    assert_eq!(editor(&h).views.stack.len(), 2);
    h.get_by_role_and_label(Role::Button, "Aligned Dimension").click();
    h.run();
    hover_family(&mut h, PROBE);
    key(&mut h, Key::Tab);
    assert!(editor(&h).views.stack.is_empty());
    assert_eq!(editor(&h).views.stack_at, 0);
    key(&mut h, Key::Escape);
    hover_family(&mut h, PROBE);
    assert_eq!(editor(&h).views.stack.len(), 2);
}

#[test]
fn temporarily_hidden_forms_are_excluded() {
    let (mut h, _) = open(OVERLAP, "Overlap");
    view(&mut h, Some(Which::Plan));
    hover_family(&mut h, PROBE);
    assert_eq!(editor(&h).views.stack, [Picked::Form(0), Picked::Form(1)]);
    click_family(&mut h, PROBE);
    shortcut(&mut h, "HH");
    hover_family(&mut h, PROBE);
    assert_eq!(editor(&h).views.stack, [Picked::Form(1)]);
}

#[test]
fn a_void_removes_the_top_form_from_the_plan_stack_where_it_cuts() {
    // Two separate slabs. The opening runs right through the upper slab and stops above the lower one.
    let family = json!({"name":"Overlap","category":"generic","types":{"T":{}},"forms":[
        {"profile":[[100,300],[900,300],[900,900],[100,900]],"from":400,"to":600},
        {"profile":[[500,100],[1300,100],[1300,700],[500,700]],"to":300},
        {"profile":[[600,400],[800,400],[800,600],[600,600]],"from":350,"to":700,"void":true}
    ]});
    let (mut h, _) = open(&format!("family {family}"), "Overlap");
    view(&mut h, Some(Which::Plan));
    hover_family(&mut h, [560.0, 500.0, 0.0]);
    assert_eq!(editor(&h).views.stack, [Picked::Form(0), Picked::Form(1)]);
    hover_family(&mut h, PROBE);
    assert_eq!(editor(&h).views.stack, [Picked::Form(1)]);
}

#[test]
fn free_selection_steps_the_stacked_sill_independently_of_the_tool_and_drags_it() {
    use bimcraft_core::family::REF_LEVEL;
    // Coincident traces follow their draw order. A small separation within picking tolerance lets Tab reach the
    // Sill behind Ref. Level, so dragging also exercises the choice that an ordinary press would miss.
    for height in [0.0, 10.0] {
        let family = serde_json::json!({
            "name": "Loose Sill", "category": "window", "types": {"T": {}},
            "parameters": [{"name": "Width", "value": 900}, {"name": "Height", "value": 1200}],
            "ref_planes": [{"guid": "f1000000-0000-4000-8000-000000000004", "name": "Sill",
                "start": [-1500, 0, height], "end": [1500, 0, height], "up": [0, 1, 0]}],
            "forms": [{"plane": "xz", "profile": [[-450, 0], [450, 0], [450, 1200], [-450, 1200]], "from": -40, "to": 40}]
        });
        let (mut h, _) = open(&format!("family {family}"), "Loose Sill");
        view(&mut h, Some(Which::Elevation(Side::Front)));
        let probe = [-1300.0, 0.0, 0.0];
        let sill = editor(&h).planes.iter().find(|p| p.name == "Sill").unwrap().guid;
        let level = editor(&h).planes.iter().find(|p| p.guid == REF_LEVEL).unwrap().clone();
        hover_family(&mut h, probe);
        let views = &editor(&h).views;
        assert_eq!(views.stack, views.under.iter().copied().map(Picked::Plane).collect::<Vec<_>>());
        assert_eq!(views.under.len(), 2);
        assert!(views.under.contains(&sill) && views.under.contains(&REF_LEVEL));
        if height > 0.0 {
            assert_eq!(views.under, [REF_LEVEL, sill], "the pointer is closer to Ref. Level than to Sill");
        }
        let second = editor(&h).views.stack[1];
        key(&mut h, Key::Tab);
        assert_eq!(editor(&h).lit(), Some(second));
        assert_eq!(editor(&h).views.cycle, 0);
        if second == Picked::Plane(REF_LEVEL) {
            key(&mut h, Key::Tab);
        }
        assert_eq!(editor(&h).lit(), Some(Picked::Plane(sill)));
        click_family(&mut h, probe);
        assert_eq!(editor(&h).selected_plane(), Some(sill));
        assert_eq!(editor(&h).lit(), Some(Picked::Plane(sill)), "the Sill remains the drag candidate after the click");
        drag(&mut h, probe, [0.0, 0.0, 200.0], Modifiers::NONE);
        let plane = editor(&h).planes.iter().find(|p| p.guid == sill).unwrap();
        assert!(near(plane.start[2], height + 200.0) && near(plane.end[2], height + 200.0), "Sill endpoints after dragging: {plane:?}");
        assert_eq!(editor(&h).planes.iter().find(|p| p.guid == REF_LEVEL), Some(&level));
    }
}

#[test]
fn shift_tab_in_a_ceiling_plan_steps_forward_and_wraps() {
    let (mut h, _) = open(OVERLAP, "Overlap");
    view(&mut h, Some(Which::Ceiling));
    hover_family(&mut h, PROBE);
    let stack = editor(&h).views.stack.clone();
    assert_eq!(stack.len(), 2);
    shift_key(&mut h, Key::Tab);
    click_family(&mut h, PROBE);
    assert_eq!(selected(&h), [stack[1]]);
    key(&mut h, Key::Tab);
    assert_eq!(editor(&h).lit(), Some(stack[0]));
}

#[test]
fn the_apps_tab_hook_leaves_tab_and_shift_tab_to_a_family_view() {
    use eframe::App as _;

    let (mut h, _) = open(OVERLAP, "Overlap");
    view(&mut h, Some(Which::Plan));
    let at = editor(&h).views.screen_of(PROBE).unwrap();
    h.hover_at(at);
    h.run();
    let ctx = h.ctx.clone();
    for modifiers in [Modifiers::NONE, Modifiers::SHIFT] {
        let event = Event::Key { key: Key::Tab, physical_key: None, pressed: true, repeat: false, modifiers };
        let mut raw = egui::RawInput { events: vec![event.clone()], ..Default::default() };
        h.state_mut().raw_input_hook(&ctx, &mut raw);
        assert_eq!(raw.events, [event], "the family view receives the key");
    }
}

#[test]
fn switching_from_a_hovered_project_to_a_family_leaves_the_next_tab_to_the_family() {
    use eframe::App as _;

    let (mut h, _) = open(OVERLAP, "Overlap");
    view(&mut h, Some(Which::Plan));
    let family_plan = h.state().sheet;
    let project_plan = h.state().views.iter().copied().find(|v| matches!(v, Sheet::Plan(_))).unwrap();
    h.state_mut().open_sheet(project_plan);
    h.run();
    let at = h.state().canvas.rect.center();
    h.hover_at(at);
    h.run();
    let ctx = h.ctx.clone();
    assert!(h.state().canvas.hovering() && !ctx.egui_wants_keyboard_input());
    let tab = Event::Key { key: Key::Tab, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE };
    let mut project_input = egui::RawInput { events: vec![tab.clone()], ..Default::default() };
    h.state_mut().raw_input_hook(&ctx, &mut project_input);
    assert!(project_input.events.is_empty(), "the hovered project consumes Tab");

    // The input hook runs before the family view can clear the previous frame's project cursor.
    h.state_mut().open_sheet(family_plan);
    assert!(h.state().active_family().is_some() && h.state().canvas.hovering());
    let mut family_input = egui::RawInput { events: vec![tab.clone()], ..Default::default() };
    h.state_mut().raw_input_hook(&ctx, &mut family_input);
    assert_eq!(family_input.events, [tab]);
}
