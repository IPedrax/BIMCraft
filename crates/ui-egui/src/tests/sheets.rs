//! A sheet drawn with no title block is a choice of its Title Block, beside the built-in one and the project's, not a
//! separate drawing path.
use super::*;

#[test]
fn a_sheets_size_and_orientation_are_chosen_from_dropdowns_and_custom_takes_numbers() {
    // A sheet with a title block is on its type's paper: Size and Orientation are a sheet's of none, as Revit's.
    let mut h = harness("sheet {\"size\": \"A4\"}", 0.25, crate::style::Profile::BimCraft);
    let titled = ids(&h, "sheet")[0];
    h.state_mut().open_sheet(Sheet::Paper(titled));
    h.run();
    assert!(h.query_by_role_and_label(Role::ComboBox, "Size").is_none(), "its title block type's paper");
    let mut h = harness("sheet {\"size\": \"A4\", \"title_block\": \"none\"}", 0.25, crate::style::Profile::BimCraft);
    let sheet = ids(&h, "sheet")[0];
    h.state_mut().open_sheet(Sheet::Paper(sheet));
    h.run();
    assert_eq!(combo_value(&h, "Size"), "A4");
    assert_eq!(combo_value(&h, "Orientation"), "Landscape");
    assert!(h.query_by_role_and_label(Role::TextInput, "Size").is_none(), "Size is a choice, not a typed string");

    choose(&mut h, "Size", "A3");
    assert_eq!(field(&h, sheet, "size"), json!("A3"));
    choose(&mut h, "Orientation", "Portrait");
    assert_eq!(field(&h, sheet, "orientation"), json!("portrait"));
    assert_eq!(h.state().session.model.sheet(sheet).unwrap().paper(), Some(P2(297.0, 420.0)));
    choose(&mut h, "Orientation", "Landscape");
    assert_eq!(h.state().session.model.sheet(sheet).unwrap().paper(), Some(P2(420.0, 297.0)));

    choose(&mut h, "Size", "Custom…");
    type_into(&mut h, "Width", "500");
    key(&mut h, Key::Enter);
    assert_eq!(field(&h, sheet, "size"), json!("500 x 297"));
    type_into(&mut h, "Height", "400");
    key(&mut h, Key::Enter);
    assert_eq!(field(&h, sheet, "size"), json!("500 x 400"));
    choose(&mut h, "Orientation", "Portrait");
    assert_eq!(h.state().session.model.sheet(sheet).unwrap().paper(), Some(P2(400.0, 500.0)));
}

#[test]
fn a_viewport_turns_in_properties_and_by_rotate() {
    let mut h = harness(
        r#"wall {"points": [[0,0],[8000,0],[8000,6000],[0,6000]], "closed": true}
           sheet {"name": "Plans"}
           place {"sheet": "A101", "view": "Level 1"}"#,
        0.25,
        crate::style::Profile::Rev,
    );
    let sheet = ids(&h, "sheet")[0];
    let viewport = ids(&h, "viewport")[0];
    h.state_mut().open_sheet(Sheet::Paper(sheet));
    h.run();
    h.state_mut().selection = vec![viewport];
    h.run();
    let angle = |h: &Harness<BimApp>| match h.state().session.model.elements.get(viewport) {
        Some(Element::Viewport(v)) => v.angle,
        _ => panic!("the viewport is gone"),
    };
    assert_eq!(angle(&h), 0.0);
    h.get_by_label("Rotation").scroll_to_me();
    h.run();
    type_into(&mut h, "Rotation", "90");
    key(&mut h, Key::Enter);
    assert!((angle(&h) - 90.0).abs() < 1e-3);
    h.get_by_label("270°").scroll_to_me();
    h.run();
    press(&mut h, "270°");
    assert!((angle(&h) - 270.0).abs() < 1e-3);
    // The Rotate tool on the sheet: 30° more, typed in its Options Bar.
    shortcut(&mut h, "RO");
    type_into(&mut h, "Angle:", "30");
    key(&mut h, Key::Enter);
    assert!((angle(&h) - 300.0).abs() < 1e-3, "{}", angle(&h));
}

#[test]
fn a_sheets_title_block_is_shown_and_set_to_none_in_properties_in_both_profiles_and_every_look() {
    for profile in crate::style::Profile::ALL {
        for (theme, light_canvas) in
            [(egui::ThemePreference::Light, false), (egui::ThemePreference::Dark, false), (egui::ThemePreference::Dark, true)]
        {
            let mut h = harness("sheet {}", 0.25, profile);
            let sheet = ids(&h, "sheet")[0];
            h.state_mut().open_sheet(Sheet::Paper(sheet));
            h.ctx.set_theme(theme);
            h.state_mut().light_canvas = light_canvas;
            h.run();
            assert_eq!(field(&h, sheet, "title_block"), json!("Default Title Block: A3"));
            h.get_by_role_and_label(Role::ComboBox, "Title Block").scroll_to_me();
            h.run();
            assert_eq!(h.get_by_role_and_label(Role::ComboBox, "Title Block").value().as_deref(), Some("Default Title Block: A3"));
            choose(&mut h, "Title Block", "None");
            assert_eq!(field(&h, sheet, "title_block"), Value::Null, "{profile:?}");
            assert!(h.state().session.model.title_block_on(sheet).is_none());
            assert_eq!(h.get_by_role_and_label(Role::ComboBox, "Title Block").value().as_deref(), Some("None"));
            choose(&mut h, "Title Block", "Default Title Block: A3");
            assert_eq!(field(&h, sheet, "title_block"), json!("Default Title Block: A3"), "{profile:?}");
        }
    }
}

/// The middle of sheet `id`'s paper, in paper mm.
fn paper_centre(h: &Harness<BimApp>, id: Id) -> P2 {
    let size = bimcraft_core::model::paper(&h.state().session.model.sheet(id).unwrap().size).unwrap();
    P2(size.0 / 2.0, size.1 / 2.0)
}

/// A schedule dragged from its row in the Project Browser and let go at paper point `at`: the row
/// is its Button; a selected viewport's name in Properties is a Link of the same text.
fn drag_schedule(h: &mut Harness<BimApp>, label: &str, at: P2) {
    h.get_by_role_and_label(Role::Button, label).scroll_to_me();
    h.run();
    let from = h.get_by_role_and_label(Role::Button, label).rect().center();
    let to = h.state().screen(at);
    drag_screen(h, from, to, PointerButton::Primary);
}

/// Viewport `id`'s frame on its sheet, paper mm.
fn viewport_size(h: &Harness<BimApp>, id: Id) -> P2 {
    let m = &h.state().session.model;
    let Some(Element::Viewport(vp)) = m.elements.get(id) else { panic!("viewport {id}") };
    bimcraft_core::sheet::size(m, vp.view, vp.scale).expect("its view's size")
}

#[test]
fn a_viewports_view_name_in_properties_switches_to_the_views_properties() {
    let mut h = app(&format!("{BOX}\nsheet {{\"name\": \"Plans\"}}\nplace {{\"sheet\": \"A101\", \"view\": \"Level 1\"}}"));
    let sheet = ids(&h, "sheet")[0];
    let viewport = ids(&h, "viewport")[0];
    h.state_mut().open_sheet(Sheet::Paper(sheet));
    h.run();
    h.state_mut().selection = vec![viewport];
    h.run();
    h.get_by_role_and_label(Role::Link, "Level 1").click();
    h.run();
    assert!(h.state().selection.is_empty(), "the viewport selection is let go");
    assert!(h.query_by_label("Floor Plans (1)").is_some(), "Properties shows the view's own parameters");
    assert!(h.query_by_label("View Range").is_some());
    assert_eq!(h.state().browser_picked, vec![crate::browser::Pick::View(Sheet::Plan(100000))]);
}

#[test]
fn a_builtin_schedule_dragged_from_the_browser_lands_on_the_sheet_through_place() {
    let mut h = app(&format!("{BOX}\nsheet {{\"name\": \"Plans\"}}"));
    let sheet = ids(&h, "sheet")[0];
    h.state_mut().open_sheet(Sheet::Paper(sheet));
    h.run();
    let at = paper_centre(&h, sheet);
    let steps = h.state().session.history().len();
    drag_schedule(&mut h, "Room Schedule", at);
    let (schedules, viewports) = (ids(&h, "schedule"), ids(&h, "viewport"));
    assert_eq!((schedules.len(), viewports.len()), (1, 1), "the built-in schedule became the project's, and it sits on the sheet");
    let vp = viewports[0];
    assert_eq!(field(&h, vp, "view"), json!(schedules[0]), "the viewport shows the schedule");
    let placed = field(&h, vp, "at");
    let (x, y) = (placed[0].as_f64().unwrap(), placed[1].as_f64().unwrap());
    assert!((x - at.0).abs() <= 0.5 && (y - at.1).abs() <= 0.5, "placed where it was let go: {placed} vs {at:?}");
    assert_eq!(h.state().selection, vec![vp], "the new viewport is selected");
    assert_eq!(h.state().status.text, "Placed Room Schedule on A101 - Plans");
    assert!(!h.state().status.error);
    assert_eq!(h.state().session.history().len(), steps + 1, "one undo step");
    h.state_mut().run("undo", json!({}));
    assert!(ids(&h, "viewport").is_empty(), "undo takes the viewport away");
}

#[test]
fn a_project_schedule_dragged_to_a_sheet_is_placed_as_it_is_without_making_another() {
    let mut h =
        app(&format!("{BOX}\nschedule {{\"name\": \"My Schedule\", \"category\": \"multicategory\"}}\nsheet {{\"name\": \"Plans\"}}"));
    let sc = find(&h, |e| matches!(e, Element::Schedule(s) if s.name == "My Schedule"));
    let sheet = ids(&h, "sheet")[0];
    h.state_mut().open_sheet(Sheet::Paper(sheet));
    h.run();
    let at = paper_centre(&h, sheet);
    drag_schedule(&mut h, "My Schedule", at);
    assert_eq!(ids(&h, "schedule"), [sc], "the project's own schedule is the one placed");
    let viewports = ids(&h, "viewport");
    assert_eq!(viewports.len(), 1);
    assert_eq!(field(&h, viewports[0], "view"), json!(sc));
}

#[test]
fn a_schedule_row_is_picked_by_a_click_and_opened_by_a_double_click_now_that_it_can_be_dragged() {
    let mut h = app(&format!("{BOX}\nsheet {{\"name\": \"Plans\"}}"));
    h.get_by_label("Room Schedule").scroll_to_me();
    h.run();
    let row = h.get_by_label("Room Schedule").rect().center();
    click_at(&mut h, row);
    assert!(matches!(h.state().sheet, Sheet::Plan(_)), "a click picks the schedule, it does not open it");
    assert!(matches!(
        h.state().browser_sel.first(),
        Some(crate::browser::BrowserSel::View(crate::browser::Pick::View(Sheet::Schedule("room"))))
    ));
    double_click_at(&mut h, row);
    assert_eq!(h.state().sheet, Sheet::Schedule("room"));
}

#[test]
fn a_schedule_let_go_off_the_paper_or_with_no_sheet_open_places_nothing() {
    let mut h = app(&format!("{BOX}\nsheet {{\"name\": \"Plans\"}}"));
    // No sheet on screen: a drop on the plan says where a schedule may go, and makes nothing.
    let plan = P2(4000.0, 3000.0);
    drag_schedule(&mut h, "Room Schedule", plan);
    assert!(ids(&h, "viewport").is_empty() && ids(&h, "schedule").is_empty());
    assert_eq!(h.state().status.text, "open a sheet to drop a schedule on it");
    // With the sheet open, a release beside its paper makes nothing either.
    let sheet = ids(&h, "sheet")[0];
    h.state_mut().open_sheet(Sheet::Paper(sheet));
    h.run();
    let size = bimcraft_core::model::paper(&h.state().session.model.sheet(sheet).unwrap().size).unwrap();
    drag_schedule(&mut h, "Room Schedule", P2(size.0 / 2.0, -40.0));
    assert!(ids(&h, "viewport").is_empty() && ids(&h, "schedule").is_empty());
}

#[test]
fn a_dragged_schedule_snaps_its_corner_to_a_title_block_corner() {
    let mut h = app(&format!("{BOX}\nsheet {{\"name\": \"Plans\"}}"));
    let sheet = ids(&h, "sheet")[0];
    h.state_mut().open_sheet(Sheet::Paper(sheet));
    h.run();
    let (title, half) = {
        let m = &h.state().session.model;
        // The title box's top left corner: of the ends of the title block's lines in the paper's bottom right, the leftmost
        // of the highest.
        let paper = m.sheet_paper(sheet).unwrap();
        let ends = bimcraft_core::sheet::title_corners(m, sheet);
        let in_box = ends.iter().filter(|p| p.0 > paper.0 * 0.4 && p.1 < paper.1 * 0.5);
        let top = in_box.clone().map(|p| p.1).fold(f64::MIN, f64::max);
        let lo = *in_box.filter(|p| p.1 == top).min_by(|a, b| a.0.total_cmp(&b.0)).expect("a title box");
        let sc = bimcraft_core::schedule::standard(m, "room").1;
        let size = bimcraft_core::sheet::schedule_size(m, &sc);
        (lo, P2(size.0 / 2.0, size.1 / 2.0))
    };
    // Its bottom left corner would meet the title block's, with the pointer a little off.
    let target = P2(title.0 + half.0, title.1 + half.1);
    drag_schedule(&mut h, "Room Schedule", P2(target.0 + 1.5, target.1 + 1.5));
    let vp = ids(&h, "viewport")[0];
    let at = field(&h, vp, "at");
    let (x, y) = (at[0].as_f64().unwrap(), at[1].as_f64().unwrap());
    assert!((x - target.0).abs() < 0.01 && (y - target.1).abs() < 0.01, "snapped to the title block: {at} vs {target:?}");
    assert!((x - half.0 - title.0).abs() < 0.01 && (y - half.1 - title.1).abs() < 0.01, "the schedule's corner is on it");
}

#[test]
fn a_dragged_schedule_snaps_its_corner_to_the_sheet_border_too() {
    let mut h = app(&format!("{BOX}\nsheet {{\"name\": \"Plans\"}}"));
    let sheet = ids(&h, "sheet")[0];
    h.state_mut().open_sheet(Sheet::Paper(sheet));
    h.run();
    let (border, half) = {
        let m = &h.state().session.model;
        // The border's bottom left corner: the lowest, leftmost end of the title block's lines.
        let lo =
            bimcraft_core::sheet::title_corners(m, sheet).into_iter().min_by(|a, b| (a.0 + a.1).total_cmp(&(b.0 + b.1))).expect("a border");
        let sc = bimcraft_core::schedule::standard(m, "door").1;
        let size = bimcraft_core::sheet::schedule_size(m, &sc);
        (lo, P2(size.0 / 2.0, size.1 / 2.0))
    };
    let target = P2(border.0 + half.0, border.1 + half.1);
    drag_schedule(&mut h, "Door Schedule", P2(target.0 + 1.5, target.1 + 1.5));
    let vp = ids(&h, "viewport")[0];
    let at = field(&h, vp, "at");
    let (x, y) = (at[0].as_f64().unwrap(), at[1].as_f64().unwrap());
    assert!((x - target.0).abs() < 0.01 && (y - target.1).abs() < 0.01, "snapped to the border: {at} vs {target:?}");
    assert!((x - half.0 - border.0).abs() < 0.01 && (y - half.1 - border.1).abs() < 0.01, "the schedule's corner is on it");
}

#[test]
fn a_dragged_schedule_snaps_its_corner_to_another_schedule_on_the_sheet() {
    let mut h = app(&format!("{BOX}\nsheet {{\"name\": \"Plans\"}}"));
    let sheet = ids(&h, "sheet")[0];
    h.state_mut().open_sheet(Sheet::Paper(sheet));
    h.run();
    // A3: the first schedule goes a quarter of the paper in, leaving room for the second at its top right.
    let paper = bimcraft_core::model::paper(&h.state().session.model.sheet(sheet).unwrap().size).unwrap();
    let start = P2(paper.0 * 0.25, paper.1 * 0.25);
    h.state_mut().run("place", json!({"sheet": sheet, "view": "Room Schedule", "at": [start.0, start.1]})).unwrap();
    h.run();
    let first = ids(&h, "viewport")[0];
    let at = field(&h, first, "at");
    let (x, y) = (at[0].as_f64().unwrap(), at[1].as_f64().unwrap());
    let size = viewport_size(&h, first);
    let door = {
        let m = &h.state().session.model;
        let sc = bimcraft_core::schedule::standard(m, "door").1;
        bimcraft_core::sheet::schedule_size(m, &sc)
    };
    // The dragged schedule's bottom left meets the placed one's top right, the pointer a little off.
    let target = P2(x + size.0 / 2.0 + door.0 / 2.0, y + size.1 / 2.0 + door.1 / 2.0);
    drag_schedule(&mut h, "Door Schedule", P2(target.0 + 1.5, target.1 + 1.5));
    let vp = ids(&h, "viewport")[1];
    let placed = field(&h, vp, "at");
    let (px, py) = (placed[0].as_f64().unwrap(), placed[1].as_f64().unwrap());
    assert!((px - target.0).abs() < 0.01 && (py - target.1).abs() < 0.01, "snapped to the schedule: {placed} vs {target:?}");
    assert!(
        (px - door.0 / 2.0 - x - size.0 / 2.0).abs() < 0.01 && (py - door.1 / 2.0 - y - size.1 / 2.0).abs() < 0.01,
        "their corners meet"
    );
}

#[test]
fn a_schedule_already_on_the_sheet_is_not_placed_again_and_an_escape_cancels_a_drag() {
    let mut h = app(&format!("{BOX}\nsheet {{\"name\": \"Plans\"}}"));
    let sheet = ids(&h, "sheet")[0];
    h.state_mut().open_sheet(Sheet::Paper(sheet));
    h.run();
    let at = paper_centre(&h, sheet);
    drag_schedule(&mut h, "Room Schedule", at);
    assert_eq!(ids(&h, "viewport").len(), 1);
    // The same schedule again: `place` refuses it and the status says why.
    drag_schedule(&mut h, "Room Schedule", at);
    assert_eq!(ids(&h, "viewport").len(), 1);
    assert!(h.state().status.error && h.state().status.text.contains("already"), "{:?}", h.state().status);
    // Escape mid-drag: nothing is placed and the model stays as it was.
    let steps = h.state().session.history().len();
    h.get_by_label("Door Schedule").scroll_to_me();
    h.run();
    let from = h.get_by_label("Door Schedule").rect().center();
    let to = h.state().screen(paper_centre(&h, sheet));
    h.hover_at(from);
    h.run();
    h.event(button(from, true));
    h.run();
    h.hover_at(to);
    h.run();
    key(&mut h, Key::Escape);
    h.event(button(to, false));
    h.run();
    assert_eq!(ids(&h, "viewport").len(), 1);
    assert_eq!(h.state().session.history().len(), steps);
}

const TITLE_SCRIPT: &str = r#"wall {"points": [[0,0],[8000,0],[8000,6000],[0,6000]], "closed": true}
sheet {"name": "Plans"}
place {"sheet": "A101", "view": "Level 1", "at": [150, 120], "scale": 100}"#;

const FAMILY_TITLE_SCRIPT: &str = r#"family {"name": "Tag", "category": "annotation",
    "parameters": [{"name": "Name", "kind": "text", "instance": true, "value": ""}],
    "types": {"Standard": {}}, "symbols": [{"text": {"at": [0, 0], "height": 3, "value": "{Name}"}}]}
wall {"points": [[0,0],[8000,0],[8000,6000],[0,6000]], "closed": true}
sheet {"name": "Plans"}
place {"sheet": "A101", "view": "Level 1", "at": [150, 120], "scale": 100}"#;

fn open_title_sheet(h: &mut Harness<BimApp>) -> (Id, Id) {
    let sheet = ids(h, "sheet")[0];
    let vp = ids(h, "viewport")[0];
    h.state_mut().open_sheet(Sheet::Paper(sheet));
    h.run();
    h.state_mut().selection = vec![vp];
    h.run();
    (sheet, vp)
}

#[test]
fn a_viewports_title_shows_edits_visibility_type_place_and_formatting_in_properties() {
    let mut h = harness(TITLE_SCRIPT, 0.25, crate::style::Profile::Rev);
    let (_sheet, vp) = open_title_sheet(&mut h);
    h.get_by_label("Title Text").scroll_to_me();
    h.run();
    assert_eq!(field(&h, vp, "title_text"), json!("{View Name}"));
    type_into(&mut h, "Title Text", "{View Name} - {View Scale}");
    key(&mut h, Key::Enter);
    assert_eq!(field(&h, vp, "title_text"), json!("{View Name} - {View Scale}"));
    assert_eq!(field(&h, vp, "title_rendered"), json!("Level 1 - 1 : 100"));
    h.get_by_label("Show Title").scroll_to_me();
    h.run();
    pick(&mut h, Role::CheckBox, "Show Title");
    assert_eq!(field(&h, vp, "title_visible"), json!(false));
    pick(&mut h, Role::CheckBox, "Show Title");
    assert_eq!(field(&h, vp, "title_visible"), json!(true));
    h.get_by_label("Show Scale").scroll_to_me();
    h.run();
    pick(&mut h, Role::CheckBox, "Show Scale");
    assert_eq!(field(&h, vp, "title_scale_visible"), json!(false));
    h.state_mut().run("undo", json!({}));
    assert_eq!(field(&h, vp, "title_scale_visible"), json!(true));
    pick(&mut h, Role::CheckBox, "Show Scale");
    assert_eq!(field(&h, vp, "title_scale_visible"), json!(false));
    pick(&mut h, Role::CheckBox, "Show Scale");
    assert_eq!(field(&h, vp, "title_scale_visible"), json!(true));
    h.get_by_label("Show Rule").scroll_to_me();
    h.run();
    pick(&mut h, Role::CheckBox, "Show Rule");
    assert_eq!(field(&h, vp, "title_rule_visible"), json!(false));
    pick(&mut h, Role::CheckBox, "Show Rule");
    assert_eq!(field(&h, vp, "title_rule_visible"), json!(true));
    h.get_by_role_and_label(Role::ComboBox, "Title Alignment").scroll_to_me();
    h.run();
    choose(&mut h, "Title Alignment", "Centre");
    assert_eq!(field(&h, vp, "title_alignment"), json!("center"));
    choose(&mut h, "Title Alignment", "Right");
    assert_eq!(field(&h, vp, "title_alignment"), json!("right"));
    choose(&mut h, "Title Alignment", "Left");
    assert_eq!(field(&h, vp, "title_alignment"), json!("left"));
    h.get_by_label("Title Rule Extra").scroll_to_me();
    h.run();
    type_into(&mut h, "Title Rule Extra", "20");
    key(&mut h, Key::Enter);
    assert_eq!(field(&h, vp, "title_rule_extra"), json!(20.0));
    h.get_by_role_and_label(Role::ComboBox, "Title Text Type").scroll_to_me();
    h.run();
    choose(&mut h, "Title Text Type", "3.5mm");
    assert_eq!(field(&h, vp, "title_type"), json!("3.5mm"));
    h.get_by_label("Title Margin").scroll_to_me();
    h.run();
    type_into(&mut h, "Title Margin", "0");
    key(&mut h, Key::Enter);
    assert_eq!(field(&h, vp, "title_margin"), json!(0.0));
    type_into(&mut h, "Title Offset X", "-10");
    key(&mut h, Key::Enter);
    assert_eq!(field(&h, vp, "title_offset"), json!([-10.0, 0.0]));
    type_into(&mut h, "Title Offset Y", "5");
    key(&mut h, Key::Enter);
    assert_eq!(field(&h, vp, "title_offset"), json!([-10.0, 5.0]));
    // A formatting field of the title changes the project's text type it uses; one change is one Undo.
    h.get_by_label("Bold").scroll_to_me();
    h.run();
    assert!(!h.state().session.model.text_types["3.5mm"].bold);
    pick(&mut h, Role::CheckBox, "Bold");
    assert!(h.state().session.model.text_types["3.5mm"].bold);
    h.state_mut().run("undo", json!({}));
    assert!(!h.state().session.model.text_types["3.5mm"].bold);
}

#[test]
fn the_show_scale_checkbox_keeps_its_value_while_the_title_is_hidden() {
    let mut h = harness(TITLE_SCRIPT, 0.25, crate::style::Profile::Rev);
    let (_sheet, vp) = open_title_sheet(&mut h);
    h.get_by_label("Show Title").scroll_to_me();
    h.run();
    pick(&mut h, Role::CheckBox, "Show Title");
    assert_eq!(field(&h, vp, "title_visible"), json!(false));
    h.get_by_label("Show Scale").scroll_to_me();
    h.run();
    pick(&mut h, Role::CheckBox, "Show Scale");
    assert_eq!(field(&h, vp, "title_scale_visible"), json!(false));
    assert_eq!(field(&h, vp, "title_visible"), json!(false), "Show Scale does not show the hidden title");
    pick(&mut h, Role::CheckBox, "Show Title");
    assert_eq!(field(&h, vp, "title_visible"), json!(true));
    assert_eq!(field(&h, vp, "title_scale_visible"), json!(false), "Show Scale stays off when the title comes back");
    h.get_by_label("Show Rule").scroll_to_me();
    h.run();
    pick(&mut h, Role::CheckBox, "Show Rule");
    assert_eq!(field(&h, vp, "title_rule_visible"), json!(false));
    h.get_by_role_and_label(Role::ComboBox, "Title Alignment").scroll_to_me();
    h.run();
    choose(&mut h, "Title Alignment", "Right");
    assert_eq!(field(&h, vp, "title_alignment"), json!("right"));
    h.get_by_label("Title Rule Extra").scroll_to_me();
    h.run();
    type_into(&mut h, "Title Rule Extra", "18.5");
    key(&mut h, Key::Enter);
    assert_eq!(field(&h, vp, "title_rule_extra"), json!(18.5));
}

#[test]
fn formatting_a_builtin_title_makes_a_project_text_type_in_one_undo() {
    let mut h = harness(TITLE_SCRIPT, 0.25, crate::style::Profile::Rev);
    let (_sheet, vp) = open_title_sheet(&mut h);
    assert_eq!(field(&h, vp, "title_type"), Value::Null);
    h.get_by_label("Bold").scroll_to_me();
    h.run();
    let steps = h.state().session.history().len();
    pick(&mut h, Role::CheckBox, "Bold");
    let name = match h.state().session.model.elements.get(vp) {
        Some(Element::Viewport(v)) => h
            .state()
            .session
            .model
            .viewport_types
            .get(&v.type_name)
            .and_then(|t| t.title_type.clone())
            .expect("promotion assigns a project text type"),
        e => panic!("{vp} is {e:?}"),
    };
    assert_eq!(name, "View Title");
    let tt = &h.state().session.model.text_types[&name];
    assert!(tt.bold);
    assert_eq!((tt.size, tt.font.as_str()), (3.0, "BIMCraft Lettering"));
    assert_eq!(h.state().session.history().len(), steps + 1, "promotion is one undo step");
    h.state_mut().run("undo", json!({}));
    assert_eq!(field(&h, vp, "title_type"), Value::Null);
    assert!(!h.state().session.model.text_types.contains_key("View Title"));
}

#[test]
fn edit_type_on_a_title_opens_the_shared_text_type_dialog_and_assigns_the_made_type() {
    let mut h = harness(TITLE_SCRIPT, 0.25, crate::style::Profile::Rev);
    let (_sheet, vp) = open_title_sheet(&mut h);
    h.get_by_label("Edit Type…").scroll_to_me();
    h.run();
    press(&mut h, "Edit Type…");
    assert!(h.state().text_type_dialog.is_some());
    // The properties palette shows its own Show Border behind the dialog; the dialog's box is the one on top.
    h.get_all_by_role_and_label(Role::CheckBox, "Show Border").last().expect("the dialog's Show Border").click();
    h.run();
    press(&mut h, "OK");
    assert!(h.state().text_type_dialog.is_none(), "{}", h.state().status.text);
    assert!(h.state().session.model.text_types["View Title"].border);
    assert_eq!(field(&h, vp, "title_type"), json!("View Title"));
}

#[test]
fn choosing_an_annotation_family_title_in_properties_hides_the_standard_title_controls() {
    let mut h = harness(FAMILY_TITLE_SCRIPT, 0.25, crate::style::Profile::Rev);
    let (_sheet, vp) = open_title_sheet(&mut h);
    h.get_by_role_and_label(Role::ComboBox, "Title Source").scroll_to_me();
    h.run();
    choose(&mut h, "Title Source", "Annotation Family");
    assert_eq!(field(&h, vp, "title_source"), json!("family"));
    assert_eq!(field(&h, vp, "title_family")["family"], json!("Tag"));
    assert_eq!(field(&h, vp, "title_family")["bindings"], json!({"Name": "{View Name}"}));
    // Standard title controls are hidden; the family controls are shown.
    assert!(h.query_by_label("Show Rule").is_none(), "the standard title settings hide for a family title");
    assert!(h.query_by_label("Title Text").is_none());
    assert!(h.query_by_role_and_label(Role::ComboBox, "Title Family").is_some());
    h.get_by_role_and_label(Role::ComboBox, "Title Family").scroll_to_me();
    h.run();
    type_into(&mut h, "Name", "{View Name} — {View Scale}");
    key(&mut h, Key::Enter);
    let tf = field(&h, vp, "title_family");
    assert_eq!(tf["bindings"]["Name"], json!("{View Name} — {View Scale}"));
    // Back to the standard title: its controls return and the family is kept.
    h.get_by_role_and_label(Role::ComboBox, "Title Source").scroll_to_me();
    h.run();
    choose(&mut h, "Title Source", "Standard");
    assert_eq!(field(&h, vp, "title_source"), json!("standard"));
    assert_eq!(field(&h, vp, "title_family")["family"], json!("Tag"));
    assert!(h.query_by_label("Show Rule").is_some());
    assert!(h.query_by_role_and_label(Role::ComboBox, "Title Family").is_none());
}

#[test]
fn edit_type_on_a_viewport_opens_viewport_type_properties_and_changes_the_type() {
    let mut h = harness(TITLE_SCRIPT, 0.25, crate::style::Profile::Rev);
    let (_sheet, vp) = open_title_sheet(&mut h);
    h.get_by_label("Edit Type").scroll_to_me();
    h.run();
    press(&mut h, "Edit Type");
    assert!(h.state().viewport_type_dialog.is_some(), "Edit Type opens Viewport Type Properties: {}", h.state().status.text);
    // The dialog has the type's title controls, including the offset.
    assert!(h.get_all_by_label("Title Offset X").count() >= 2, "Properties and the dialog both show it");
    assert!(h.get_all_by_label("Title Offset Y").count() >= 2, "Properties and the dialog both show it");
    h.get_all_by_label("Title Offset X").last().unwrap().scroll_to_me();
    h.run();
    h.get_all_by_role_and_label(Role::CheckBox, "Show Rule").last().expect("the dialog's Show Rule").click();
    h.run();
    press(&mut h, "OK");
    assert!(h.state().viewport_type_dialog.is_none(), "{}", h.state().status.text);
    assert_eq!(field(&h, vp, "title_rule_visible"), json!(false));
    let name = match h.state().session.model.elements.get(vp) {
        Some(Element::Viewport(v)) => v.type_name.clone(),
        _ => panic!("the viewport is gone"),
    };
    assert!(!h.state().session.model.viewport_types[&name].title_rule_visible);
}

#[test]
fn dragging_a_viewports_title_moves_only_its_offset_from_the_base_place_in_one_undo() {
    let mut h = harness(TITLE_SCRIPT, 0.25, crate::style::Profile::Rev);
    let (_sheet, vp) = open_title_sheet(&mut h);
    let bounds = bimcraft_core::sheet::title_bounds(&h.state().session.model, vp).expect("the title's box");
    let centre = P2((bounds[0].0 + bounds[1].0) / 2.0, (bounds[0].1 + bounds[1].1) / 2.0);
    let at_before = field(&h, vp, "at");
    let from = h.state().screen(centre);
    let to = h.state().screen(P2(centre.0 + 12.0, centre.1 - 8.0));
    drag_screen(&mut h, from, to, PointerButton::Primary);
    let off = field(&h, vp, "title_offset");
    let (dx, dy) = (off[0].as_f64().unwrap(), off[1].as_f64().unwrap());
    assert!((dx - 12.0).abs() <= 2.0 && (dy + 8.0).abs() <= 2.0, "the title moved by the paper delta: {off}");
    assert_eq!(field(&h, vp, "at"), at_before, "the viewport itself stays where it was");
    assert_eq!(h.state().selection, vec![vp]);
    h.state_mut().run("undo", json!({}));
    assert_eq!(field(&h, vp, "title_offset"), json!([0.0, 0.0]));
    // A second drag adds to the present offset.
    drag_screen(&mut h, from, to, PointerButton::Primary);
    let moved = field(&h, vp, "title_offset");
    assert!((moved[0].as_f64().unwrap() - 12.0).abs() <= 2.0 && (moved[1].as_f64().unwrap() + 8.0).abs() <= 2.0);
    // A hidden title is not there to drag; the viewport can still be picked by its frame.
    h.state_mut().run("modify", json!({"ids": [vp], "title_visible": false}));
    let before = field(&h, vp, "title_offset");
    drag_screen(&mut h, from, to, PointerButton::Primary);
    assert_eq!(field(&h, vp, "title_offset"), before);

    // With the title shown and its automatic scale line hidden, the name and rule still drag the title;
    // where the scale line used to be there is no title to drag.
    h.state_mut().run("modify", json!({"ids": [vp], "title_visible": true, "title_scale_visible": false}));
    let shown = bimcraft_core::sheet::title_bounds(&h.state().session.model, vp).expect("the title's box");
    let scale_spot = P2(shown[0].0 + 3.0, shown[0].1 + 1.0);
    let before = field(&h, vp, "title_offset");
    let s_from = h.state().screen(scale_spot);
    let s_to = h.state().screen(P2(scale_spot.0 + 10.0, scale_spot.1));
    drag_screen(&mut h, s_from, s_to, PointerButton::Primary);
    assert_eq!(field(&h, vp, "title_offset"), before, "the hidden scale line is no title handle");
    let bounds = bimcraft_core::sheet::title_bounds(&h.state().session.model, vp).expect("the title's box without its scale");
    let centre = P2((bounds[0].0 + bounds[1].0) / 2.0, (bounds[0].1 + bounds[1].1) / 2.0);
    let from = h.state().screen(centre);
    let to = h.state().screen(P2(centre.0 + 8.0, centre.1 - 4.0));
    drag_screen(&mut h, from, to, PointerButton::Primary);
    let moved = field(&h, vp, "title_offset");
    let (dx, dy) = (moved[0].as_f64().unwrap() - before[0].as_f64().unwrap(), moved[1].as_f64().unwrap() - before[1].as_f64().unwrap());
    assert!((dx - 8.0).abs() <= 2.0 && (dy + 4.0).abs() <= 2.0, "the hidden-scale title moved by the paper delta: {moved}");
}
