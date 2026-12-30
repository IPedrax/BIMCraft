//! Schedule Properties as four tabs: Fields holds the columns as one list and the picked column's formatting beside it.
use super::*;
use crate::schedgrid::Opens;

/// A door schedule with headings, groups and filters, open on screen.
fn doors() -> Harness<'static, BimApp> {
    let mut script = String::new();
    script += "wall {\"points\": [[0,0],[24000,0],[24000,9000],[0,9000]], \"closed\": true}\n";
    for i in 0..8 {
        script += &format!("door {{\"at\": [{}, {}], \"mark\": \"{}\"}}\n", 1500 + (i % 5) * 4400, if i < 5 { 0 } else { 9000 }, 101 + i);
    }
    let mut h = app(&script);
    let fields = json!([{"name": "Mark", "heading": "No."}, {"name": "Type"}, {"name": "Width", "heading": "W", "over": "Size", "width_mm": 25.4}, {"name": "Height", "heading": "H", "over": "Size"}, {"name": "Level"}, {"name": "Opening Area", "total": true}]);
    let sort = json!([{"field": "Level", "header": true, "count": true}, "Mark"]);
    let filters = json!([{"field": "Level", "op": "equals", "value": "Level 1"}, {"field": "Width", "op": "greater", "value": 700}]);
    let sc = json!({"name": "Door Schedule", "category": "door", "fields": fields, "sort": sort, "filters": filters});
    let id = h.state_mut().run("schedule", sc).unwrap_or_else(|| panic!("{}", h.state().status.text))["id"].as_u64().unwrap();
    h.run();
    h.state_mut().open_sheet(Sheet::Table(id));
    h.run_steps(3);
    h
}

/// The schedule's fields, in their order.
fn names(h: &Harness<BimApp>) -> Vec<String> {
    let Some(Sheet::Table(id)) = Some(h.state().sheet) else { panic!("no schedule is open") };
    match h.state().session.model.elements.get(id) {
        Some(Element::Schedule(s)) => s.fields.iter().map(|f| f.name.clone()).collect(),
        _ => panic!("schedule {id} is gone"),
    }
}

#[test]
fn the_window_has_four_tabs_and_what_was_formatting_opens_fields() {
    let mut h = doors();
    h.state_mut().open_schedule_properties(3, Some(2), Opens::Tab);
    h.run();
    for tab in ["Fields", "Filter", "Sorting/Grouping", "Appearance"] {
        assert!(h.query_by_role_and_label(Role::Button, tab).is_some(), "{tab}");
    }
    assert!(h.query_by_role_and_label(Role::Button, "Formatting").is_none());
    // The picked column's formatting stands beside the list of columns.
    for there in ["Scheduled fields", "Heading Above", "Cells", "Reset field", "Conditional formats for Width"] {
        assert!(h.query_all_by_label(there).next().is_some(), "{there}");
    }
}

#[test]
fn a_field_is_ticked_into_the_schedule_and_out_of_it() {
    let mut h = doors();
    h.state_mut().open_schedule_properties(0, None, Opens::Tab);
    h.run();
    press(&mut h, "Add Field…");
    h.get_by_role_and_label(Role::TextInput, "Search fields").focus();
    h.run();
    h.get_by_role_and_label(Role::TextInput, "Search fields").type_text("fam");
    h.run();
    assert!(h.query_by_role_and_label(Role::CheckBox, "Operation").is_none(), "the search narrows the list");
    h.get_by_role_and_label(Role::CheckBox, "Family").click();
    h.run();
    assert_eq!(names(&h).last().map(String::as_str), Some("Family"));
    h.get_by_role_and_label(Role::CheckBox, "Family").click();
    h.run();
    assert_eq!(names(&h), ["Mark", "Type", "Width", "Height", "Level", "Opening Area"]);
    press(&mut h, "Done");
    assert!(h.query_by_label("Scheduled fields").is_some());
}

#[test]
fn the_picked_column_is_taken_out_by_its_cross() {
    let mut h = doors();
    h.state_mut().open_schedule_properties(0, Some(1), Opens::Tab);
    h.run();
    h.get_by_role_and_label(Role::Button, "Remove").click();
    h.run();
    assert_eq!(names(&h), ["Mark", "Width", "Height", "Level", "Opening Area"]);
}

#[test]
fn a_column_is_dragged_by_its_grip_to_another_place() {
    let mut h = doors();
    h.state_mut().open_schedule_properties(0, Some(2), Opens::Tab);
    h.run();
    let mark = h.get_by_role_and_label(Role::Button, "Mark").rect();
    let level = h.get_by_role_and_label(Role::Button, "Level").rect();
    let grip = egui::pos2(mark.left() - 14.0, mark.center().y);
    drag_screen(&mut h, grip, egui::pos2(grip.x, level.bottom() - 2.0), PointerButton::Primary);
    assert_eq!(names(&h), ["Type", "Width", "Height", "Level", "Mark", "Opening Area"]);
    // Let go where it stood, it stays.
    let level = h.get_by_role_and_label(Role::Button, "Level").rect();
    let grip = egui::pos2(level.left() - 14.0, level.center().y);
    drag_screen(&mut h, grip, egui::pos2(grip.x, level.center().y + 3.0), PointerButton::Primary);
    assert_eq!(names(&h), ["Type", "Width", "Height", "Level", "Mark", "Opening Area"]);
}

/// How many turns of the wheel show all of a tab.
fn turns(tab: usize) -> usize {
    match tab {
        0 => 1,
        4 => 1,
        _ => 0,
    }
}

#[test]
#[ignore = "writes pictures"]
fn schedule_window_shots() {
    let folder = std::env::var("SHOTS").expect("SHOTS names a folder");
    let dark = std::env::var("LIGHT").is_err();
    let mut h = doors();
    // As the pictures' reader works: feet and inches, with a size or two set, to show how sizes on paper are written.
    assert!(h.state_mut().run("units", json!({"length": "ft-in"})).is_some(), "{}", h.state().status.text);
    let sized = json!({"name": "Door Schedule", "appearance": {"title_height_mm": 12.7}});
    assert!(h.state_mut().run("schedule", sized).is_some(), "{}", h.state().status.text);
    h.set_size(vec2(1600.0, 1000.0));
    h.ctx.set_theme(if dark { egui::Theme::Dark } else { egui::Theme::Light });
    let shot = |h: &mut Harness<'static, BimApp>, name: &str| {
        h.run_steps(4);
        h.render().unwrap().save(format!("{folder}/{name}.png")).unwrap();
    };
    for (tab, name) in [(0, "2-fields-door"), (1, "3-filter"), (2, "4-sorting"), (4, "5-appearance")] {
        h.state_mut().open_schedule_properties(tab, Some(2), Opens::Tab);
        h.hover_at(egui::pos2(700.0, 905.0));
        h.run();
        shot(&mut h, name);
        // What is below the fold, a wheel's turn at a time.
        for turn in 1..=turns(tab) {
            h.hover_at(if tab == 4 { egui::pos2(1290.0, 300.0) } else { egui::pos2(950.0, 560.0) });
            h.event(egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: vec2(0.0, -480.0),
                modifiers: Default::default(),
                phase: egui::TouchPhase::Move,
                source: egui::MouseWheelSource::Unknown,
            });
            h.run();
            shot(&mut h, &format!("{name}-down{turn}"));
        }
    }
    h.state_mut().open_schedule_properties(0, Some(2), Opens::Tab);
    h.run();
    press(&mut h, "Add Field…");
    shot(&mut h, "2b-fields-door-adding");
    h.key_press(Key::Escape);
    h.run();
    let lv = h
        .state_mut()
        .run("schedule", json!({"name": "Level Schedule", "category": "level", "fields": ["Elevation", "Name"]}))
        .unwrap_or_else(|| panic!("{}", h.state().status.text))["id"]
        .as_u64()
        .unwrap();
    h.run();
    h.state_mut().open_sheet(Sheet::Table(lv));
    h.run_steps(3);
    h.state_mut().open_schedule_properties(0, Some(1), Opens::Tab);
    h.run();
    shot(&mut h, "1-fields-level");
}

#[test]
fn a_tick_put_back_brings_its_column_back_as_it_was() {
    let mut h = doors();
    h.state_mut().open_schedule_properties(0, None, Opens::Tab);
    h.run();
    press(&mut h, "Add Field…");
    h.get_by_role_and_label(Role::CheckBox, "Width").click();
    h.run();
    assert_eq!(names(&h), ["Mark", "Type", "Height", "Level", "Opening Area"]);
    h.get_by_role_and_label(Role::CheckBox, "Width").click();
    h.run();
    assert_eq!(names(&h), ["Mark", "Type", "Width", "Height", "Level", "Opening Area"]);
    let Some(Sheet::Table(id)) = Some(h.state().sheet) else { panic!("no schedule is open") };
    let Some(Element::Schedule(s)) = h.state().session.model.elements.get(id) else { panic!("schedule {id} is gone") };
    assert_eq!((s.fields[2].heading.as_deref(), s.fields[2].over.as_deref()), (Some("W"), Some("Size")));
}
