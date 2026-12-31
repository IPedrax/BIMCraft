//! Sheets in the desktop: their Properties (the built-in parameters, Scale read only, the sheet type and so the title block and
//! its paper), viewports on them, and schedules dragged onto them.
use super::*;

#[test]
fn a_sheets_properties_are_its_built_in_parameters_its_scale_read_only_and_its_paper_its_title_blocks() {
    let script = format!("{}\nsheet {{\"title_block\": \"Test Title Block: A4 Portrait\"}}", title_block_family());
    let mut h = harness(&script, 0.25, crate::style::Profile::BimCraft);
    let sheet = ids(&h, "sheet")[0];
    h.state_mut().open_sheet(Sheet::Paper(sheet));
    h.run();
    // No Size or Orientation of its own: the title block type's paper.
    assert!(
        h.query_by_role_and_label(Role::ComboBox, "Size").is_none() && h.query_by_role_and_label(Role::ComboBox, "Orientation").is_none()
    );
    assert_eq!(h.state().session.model.sheet_paper(sheet), Some(P2(210.0, 297.0)));
    for (label, name, value) in [
        ("Created By", "created_by", "A. Bell"),
        ("Approved By", "approved_by", "K. Lee"),
        ("Revision", "revision", "B"),
        ("Date", "date", "2026-12-14"),
    ] {
        h.get_by_role_and_label(Role::TextInput, label).scroll_to_me();
        h.run();
        type_into(&mut h, label, value);
        key(&mut h, Key::Enter);
        assert_eq!(field(&h, sheet, name), json!(value), "{label}");
    }
    // Scale is worked out, shown and not typed; Scale Override is what it shows when given.
    assert!(h.query_by_role_and_label(Role::TextInput, "Scale").is_none(), "Scale is read only");
    h.get_by_role_and_label(Role::TextInput, "Scale Override").scroll_to_me();
    h.run();
    type_into(&mut h, "Scale Override", "NTS");
    key(&mut h, Key::Enter);
    assert_eq!(field(&h, sheet, "scale"), json!("NTS"));
    let said = bimcraft_core::family::title_block::lettered(&h.state().session.model, sheet).unwrap();
    assert!(said.iter().any(|t| t == "NTS") && said.iter().any(|t| t == "A. Bell"), "{said:?}");
    // Its title block is a parameter read only, the sheet type's: no picker, no buttons here.
    assert!(h.query_by_label("Test Title Block: A4 Portrait").is_some(), "the title block shown");
    assert!(h.query_by_role_and_label(Role::TextInput, "Title Block").is_none(), "read only");
    assert!(h.query_by_label("Select Title Block…").is_none(), "no picker in the sheet's Properties");
}

/// A sheet's Revision is typed while it has none of the project's list, and its last one's number, read only, once it has.
#[test]
fn a_sheets_revision_is_typed_until_the_list_gives_it_one() {
    let mut h = app("sheet {\"number\": \"A101\", \"revision\": \"P2\"}\nrevision {\"description\": \"Permit set\"}");
    h.set_size(vec2(1600., 1400.));
    let sheet = ids(&h, "sheet")[0];
    h.state_mut().open_sheet(Sheet::Paper(sheet));
    h.run();
    assert_eq!(field_text(&h, "Revision"), "P2");
    h.state_mut().run("sheet_revisions", json!({"sheets": [sheet], "add": [1]}));
    h.run();
    assert!(h.query_by_role_and_label(Role::TextInput, "Revision").is_none(), "read only");
    assert_eq!((field(&h, sheet, "revision"), field(&h, sheet, "current_revision_description")), (json!("1"), json!("Permit set")));
    h.state_mut().run("sheet_revisions", json!({"sheets": [sheet], "remove": [1]}));
    h.run();
    assert_eq!(field_text(&h, "Revision"), "P2", "what was typed is back");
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
fn a_sheets_type_selector_swaps_its_sheet_type_and_so_its_title_block_in_both_profiles_and_every_look() {
    for profile in crate::style::Profile::ALL {
        for (theme, light_canvas) in
            [(egui::ThemePreference::Light, false), (egui::ThemePreference::Dark, false), (egui::ThemePreference::Dark, true)]
        {
            let script = format!(
                "{}\ntype {{\"category\": \"sheet\", \"name\": \"Large\", \"title_block\": \"Test Title Block: A1\"}}\nsheet {{\"title_block\": \"Test Title Block: A3\"}}",
                title_block_family()
            );
            let mut h = harness(&script, 0.25, profile);
            let sheet = ids(&h, "sheet")[0];
            h.state_mut().open_sheet(Sheet::Paper(sheet));
            h.ctx.set_theme(theme);
            h.state_mut().light_canvas = light_canvas;
            h.run();
            assert_eq!(field(&h, sheet, "title_block"), json!("Test Title Block: A3"));
            assert!(h.query_by_label("Test Title Block: A3").is_some(), "its Title Block group says which");
            press(&mut h, "Type Selector");
            press(&mut h, "Large");
            assert_eq!(field(&h, sheet, "title_block"), json!("Test Title Block: A1"), "{profile:?}");
            assert_eq!(h.state().session.model.sheet_paper(sheet), Some(P2(841.0, 594.0)));
            press(&mut h, "Type Selector");
            press(&mut h, bimcraft_core::model::SHEET_TYPE);
            assert_eq!(field(&h, sheet, "title_block"), Value::Null, "{profile:?}");
            assert!(h.state().session.model.title_block_on(sheet).is_none());
        }
    }
}

/// The middle of sheet `id`'s paper, in paper mm.
fn paper_centre(h: &Harness<BimApp>, id: Id) -> P2 {
    let size = h.state().session.model.sheet_paper(id).unwrap();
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
    assert_eq!(h.state().status.text, "open a sheet to drop a view or a schedule on it");
    // With the sheet open, a release beside its paper makes nothing either.
    let sheet = ids(&h, "sheet")[0];
    h.state_mut().open_sheet(Sheet::Paper(sheet));
    h.run();
    let size = h.state().session.model.sheet_paper(sheet).unwrap();
    drag_schedule(&mut h, "Room Schedule", P2(size.0 / 2.0, -40.0));
    assert!(ids(&h, "viewport").is_empty() && ids(&h, "schedule").is_empty());
}

#[test]
fn a_dragged_schedule_snaps_its_corner_to_a_title_block_corner() {
    let mut h = app(&format!("{BOX}\n{}\nsheet {{\"name\": \"Plans\", \"title_block\": \"Test Title Block: A3\"}}", title_block_family()));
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
        let size = bimcraft_core::sheet::schedule_size(m, &sc, None);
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
    let mut h = app(&format!("{BOX}\n{}\nsheet {{\"name\": \"Plans\", \"title_block\": \"Test Title Block: A3\"}}", title_block_family()));
    let sheet = ids(&h, "sheet")[0];
    h.state_mut().open_sheet(Sheet::Paper(sheet));
    h.run();
    let (border, half) = {
        let m = &h.state().session.model;
        // The border's bottom left corner: the lowest, leftmost end of the title block's lines.
        let lo =
            bimcraft_core::sheet::title_corners(m, sheet).into_iter().min_by(|a, b| (a.0 + a.1).total_cmp(&(b.0 + b.1))).expect("a border");
        let sc = bimcraft_core::schedule::standard(m, "door").1;
        let size = bimcraft_core::sheet::schedule_size(m, &sc, None);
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
    let paper = h.state().session.model.sheet_paper(sheet).unwrap();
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
        bimcraft_core::sheet::schedule_size(m, &sc, None)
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

const FAMILY_TITLE_SCRIPT: &str = r#"family {"name": "Tag", "category": "annotation", "parameters": [{"name": "Name", "kind": "text", "instance": true, "value": ""}], "types": {"Standard": {}}, "symbols": [{"text": {"at": [0, 0], "height": 3, "value": "{Name}"}}]}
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

/// Edit Type on viewport `vp`: Viewport Type Properties is open, and returns the name of its type.
fn open_viewport_type_properties(h: &mut Harness<BimApp>, vp: Id) -> String {
    h.get_by_label("Edit Type").scroll_to_me();
    h.run();
    press(h, "Edit Type");
    assert!(h.state().viewport_type_dialog.is_some(), "Edit Type opens Viewport Type Properties: {}", h.state().status.text);
    match h.state().session.model.elements.get(vp) {
        Some(Element::Viewport(v)) => v.type_name.clone(),
        e => panic!("{vp} is {e:?}"),
    }
}

/// Detail Number is the viewport's, in its Properties: typed, changed, refused and cleared there.
#[test]
fn a_viewports_detail_number_is_edited_in_its_properties() {
    let mut h = harness(TITLE_SCRIPT, 0.25, crate::style::Profile::Rev);
    let (_sheet, vp) = open_title_sheet(&mut h);
    h.get_by_label("Detail Number").scroll_to_me();
    h.run();
    type_into(&mut h, "Detail Number", "7");
    key(&mut h, Key::Enter);
    assert_eq!(field(&h, vp, "detail_number"), json!(7));
    assert_eq!(field(&h, vp, "title_rendered"), json!("7 Level 1"));
    for wrong in ["7a", "0"] {
        type_into(&mut h, "Detail Number", wrong);
        key(&mut h, Key::Enter);
        assert!(h.state().status.error, "`{wrong}` is refused");
        assert_eq!(field(&h, vp, "detail_number"), json!(7));
    }
    type_into(&mut h, "Detail Number", "");
    key(&mut h, Key::Backspace);
    key(&mut h, Key::Enter);
    assert_eq!(field(&h, vp, "title_rendered"), json!("Level 1"));
}

#[test]
fn a_viewports_title_settings_are_edited_on_its_type_except_the_offset_in_its_own_properties() {
    let mut h = harness(TITLE_SCRIPT, 0.25, crate::style::Profile::Rev);
    let (_sheet, vp) = open_title_sheet(&mut h);
    // Every title setting but its position is its viewport type's, not a viewport instance parameter.
    for label in
        ["Title Source", "Title Text", "Show Title", "Show Scale", "Show Rule", "Title Alignment", "Title Margin", "Title Rule Extra"]
    {
        assert!(h.query_by_label(label).is_none(), "`{label}` is not shown as a viewport instance parameter");
    }
    // The title's position is the viewport's own: Title Offset X/Y are in its Properties and edit only it.
    assert!(h.query_by_label("Title Offset X").is_some());
    assert!(h.query_by_label("Title Offset Y").is_some());
    let type_name = match h.state().session.model.elements.get(vp) {
        Some(Element::Viewport(v)) => v.type_name.clone(),
        e => panic!("{vp} is {e:?}"),
    };
    assert_eq!(field(&h, vp, "title_offset"), json!([0.0, 0.0]));
    h.get_by_label("Title Offset X").scroll_to_me();
    h.run();
    type_into(&mut h, "Title Offset X", "-10");
    key(&mut h, Key::Enter);
    assert_eq!(field(&h, vp, "title_offset"), json!([-10.0, 0.0]));
    type_into(&mut h, "Title Offset Y", "5");
    key(&mut h, Key::Enter);
    assert_eq!(field(&h, vp, "title_offset"), json!([-10.0, 5.0]));
    assert_eq!(
        match h.state().session.model.elements.get(vp) {
            Some(Element::Viewport(v)) => v.type_name.clone(),
            _ => panic!("the viewport is gone"),
        },
        type_name,
        "moving a title does not change or make a viewport type"
    );
    // Other title settings are edited in Viewport Type Properties (Edit Type).
    let _name = open_viewport_type_properties(&mut h, vp);
    assert_eq!(h.get_all_by_label("Title Offset X").count(), 1, "the type dialog has no title offset");
    assert_eq!(h.get_all_by_label("Title Offset Y").count(), 1, "the type dialog has no title offset");
    h.get_by_label("Title Text").scroll_to_me();
    h.run();
    type_into(&mut h, "Title Text", "{View Name} - {View Scale}");
    h.get_by_label("Show Title").scroll_to_me();
    h.run();
    pick(&mut h, Role::CheckBox, "Show Title");
    pick(&mut h, Role::CheckBox, "Show Title");
    assert_eq!(field(&h, vp, "title_text"), json!("{View Name}"), "the dialog changes nothing until OK or Apply");
    assert_eq!(field(&h, vp, "title_visible"), json!(true));
    h.get_by_label("Show Scale").scroll_to_me();
    h.run();
    pick(&mut h, Role::CheckBox, "Show Scale");
    h.get_by_label("Show Rule").scroll_to_me();
    h.run();
    pick(&mut h, Role::CheckBox, "Show Rule");
    h.get_by_role_and_label(Role::ComboBox, "Title Alignment").scroll_to_me();
    h.run();
    choose(&mut h, "Title Alignment", "Right");
    h.get_by_label("Title Rule Extra").scroll_to_me();
    h.run();
    type_into(&mut h, "Title Rule Extra", "20");
    h.get_by_label("Title Margin").scroll_to_me();
    h.run();
    type_into(&mut h, "Title Margin", "0");
    press(&mut h, "Apply");
    assert_eq!(field(&h, vp, "title_text"), json!("{View Name} - {View Scale}"));
    assert_eq!(field(&h, vp, "title_rendered"), json!("Level 1 - 1 : 100"));
    assert_eq!(field(&h, vp, "title_visible"), json!(true));
    assert_eq!(field(&h, vp, "title_scale_visible"), json!(false));
    assert_eq!(field(&h, vp, "title_rule_visible"), json!(false));
    assert_eq!(field(&h, vp, "title_alignment"), json!("right"));
    assert_eq!(field(&h, vp, "title_rule_extra"), json!(20.0));
    assert_eq!(field(&h, vp, "title_margin"), json!(0.0));
    assert_eq!(field(&h, vp, "title_offset"), json!([-10.0, 5.0]), "editing the type leaves the viewport's title where it is");
    // Formatting is the type's own too, and makes no project text type.
    let text_types = h.state().session.model.text_types.len();
    h.get_by_label("Bold").scroll_to_me();
    h.run();
    pick(&mut h, Role::CheckBox, "Bold");
    press(&mut h, "Apply");
    let format = field(&h, vp, "title_format");
    assert_eq!(format["bold"], json!(true));
    assert_eq!(format["font"], json!("BIMCraft Lettering"));
    assert_eq!(format["size"], json!(3.0));
    assert_eq!(h.state().session.model.text_types.len(), text_types, "the formatting lives in the viewport type");
}

#[test]
fn the_show_scale_checkbox_keeps_its_value_while_the_title_is_hidden() {
    let mut h = harness(TITLE_SCRIPT, 0.25, crate::style::Profile::Rev);
    let (_sheet, vp) = open_title_sheet(&mut h);
    let _name = open_viewport_type_properties(&mut h, vp);
    h.get_by_label("Show Title").scroll_to_me();
    h.run();
    pick(&mut h, Role::CheckBox, "Show Title");
    press(&mut h, "Apply");
    assert_eq!(field(&h, vp, "title_visible"), json!(false));
    h.get_by_label("Show Scale").scroll_to_me();
    h.run();
    pick(&mut h, Role::CheckBox, "Show Scale");
    press(&mut h, "Apply");
    assert_eq!(field(&h, vp, "title_scale_visible"), json!(false));
    assert_eq!(field(&h, vp, "title_visible"), json!(false), "Show Scale does not show the hidden title");
    pick(&mut h, Role::CheckBox, "Show Title");
    press(&mut h, "Apply");
    assert_eq!(field(&h, vp, "title_visible"), json!(true));
    assert_eq!(field(&h, vp, "title_scale_visible"), json!(false), "Show Scale stays off when the title comes back");
    h.get_by_label("Show Rule").scroll_to_me();
    h.run();
    pick(&mut h, Role::CheckBox, "Show Rule");
    h.get_by_role_and_label(Role::ComboBox, "Title Alignment").scroll_to_me();
    h.run();
    choose(&mut h, "Title Alignment", "Right");
    h.get_by_label("Title Rule Extra").scroll_to_me();
    h.run();
    type_into(&mut h, "Title Rule Extra", "18.5");
    press(&mut h, "Apply");
    assert_eq!(field(&h, vp, "title_rule_visible"), json!(false));
    assert_eq!(field(&h, vp, "title_alignment"), json!("right"));
    assert_eq!(field(&h, vp, "title_rule_extra"), json!(18.5));
}

#[test]
fn formatting_a_builtin_title_in_type_properties_changes_the_viewport_type_in_one_undo() {
    let mut h = harness(TITLE_SCRIPT, 0.25, crate::style::Profile::Rev);
    let (_sheet, vp) = open_title_sheet(&mut h);
    assert_eq!(field(&h, vp, "title_format"), Value::Null);
    let name = open_viewport_type_properties(&mut h, vp);
    let text_types = h.state().session.model.text_types.len();
    h.get_by_label("Bold").scroll_to_me();
    h.run();
    pick(&mut h, Role::CheckBox, "Bold");
    assert!(h.state().viewport_type_dialog.is_some(), "the dialog stays open while editing");
    let steps = h.state().session.history().len();
    press(&mut h, "OK");
    assert!(h.state().viewport_type_dialog.is_none(), "{}", h.state().status.text);
    let ty = &h.state().session.model.viewport_types[&name];
    let tt = ty.title_format.clone().expect("bold title has its formatting inside its viewport type");
    assert!(tt.bold);
    assert_eq!((tt.size, tt.font.as_str()), (3.0, "BIMCraft Lettering"));
    assert_eq!(h.state().session.model.text_types.len(), text_types, "no project text type is made or referenced");
    assert_eq!(h.state().session.history().len(), steps + 1, "the formatting change is one undo step");
    h.state_mut().run("undo", json!({}));
    assert_eq!(field(&h, vp, "title_format"), Value::Null);
}

#[test]
fn choosing_an_annotation_family_title_in_type_properties_hides_the_standard_title_controls() {
    let mut h = harness(FAMILY_TITLE_SCRIPT, 0.25, crate::style::Profile::Rev);
    let (_sheet, vp) = open_title_sheet(&mut h);
    let _name = open_viewport_type_properties(&mut h, vp);
    h.get_by_role_and_label(Role::ComboBox, "Title Source").scroll_to_me();
    h.run();
    choose(&mut h, "Title Source", "Annotation Family");
    // Standard title controls are hidden; the family controls are shown.
    assert!(h.query_by_label("Show Rule").is_none(), "the standard title settings hide for a family title");
    assert!(h.query_by_label("Title Text").is_none());
    assert!(h.query_by_role_and_label(Role::ComboBox, "Title Family").is_some());
    h.get_by_role_and_label(Role::ComboBox, "Title Family").scroll_to_me();
    h.run();
    type_into(&mut h, "Name", "{View Name} — {View Scale}");
    press(&mut h, "Apply");
    assert_eq!(field(&h, vp, "title_source"), json!("family"));
    assert_eq!(field(&h, vp, "title_family")["family"], json!("Tag"));
    assert_eq!(field(&h, vp, "title_family")["bindings"]["Name"], json!("{View Name} — {View Scale}"));
    // Back to the standard title: its controls return and the family is kept.
    h.get_by_role_and_label(Role::ComboBox, "Title Source").scroll_to_me();
    h.run();
    choose(&mut h, "Title Source", "Standard");
    assert!(h.query_by_label("Show Rule").is_some());
    assert!(h.query_by_role_and_label(Role::ComboBox, "Title Family").is_none());
    press(&mut h, "Apply");
    assert_eq!(field(&h, vp, "title_source"), json!("standard"));
    assert_eq!(field(&h, vp, "title_family")["family"], json!("Tag"));
    assert_eq!(field(&h, vp, "title_family")["bindings"]["Name"], json!("{View Name} — {View Scale}"));
}

#[test]
fn edit_type_on_a_viewport_opens_viewport_type_properties_and_changes_the_type() {
    let mut h = harness(TITLE_SCRIPT, 0.25, crate::style::Profile::Rev);
    let (_sheet, vp) = open_title_sheet(&mut h);
    assert!(h.query_by_label("Title Offset X").is_some(), "the title's position is the viewport's own");
    let name = open_viewport_type_properties(&mut h, vp);
    // The dialog has the type's title controls; the title's position stays the viewport's own.
    for label in
        ["Title Source", "Title Text", "Show Title", "Show Scale", "Show Rule", "Title Alignment", "Title Margin", "Title Rule Extra"]
    {
        assert!(h.query_by_label(label).is_some(), "the dialog shows `{label}`");
    }
    for label in ["Title Offset X", "Title Offset Y"] {
        assert_eq!(
            h.get_all_by_label(label).count(),
            1,
            "`{label}` is in the viewport's Properties, not the Viewport Type Properties dialog"
        );
    }
    assert!(h.query_by_role_and_label(Role::ComboBox, "Title Text Type").is_none(), "the title formatting is the viewport type's");
    h.get_by_role_and_label(Role::CheckBox, "Show Rule").scroll_to_me();
    h.run();
    pick(&mut h, Role::CheckBox, "Show Rule");
    h.get_by_role_and_label(Role::CheckBox, "Bold").scroll_to_me();
    h.run();
    pick(&mut h, Role::CheckBox, "Bold");
    press(&mut h, "OK");
    assert!(h.state().viewport_type_dialog.is_none(), "{}", h.state().status.text);
    assert_eq!(field(&h, vp, "title_rule_visible"), json!(false));
    let ty = &h.state().session.model.viewport_types[&name];
    assert!(!ty.title_rule_visible);
    assert!(ty.title_format.as_ref().is_some_and(|t| t.bold), "the dialog edits the type's own title format");
    assert!(h.state().session.model.text_types.keys().all(|n| !n.starts_with("View Title")));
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
    h.state_mut().run("modify", json!({"ids": [vp], "title_visible": true}));
    let full = bimcraft_core::sheet::title_bounds(&h.state().session.model, vp).expect("the title's box with its scale");
    h.state_mut().run("modify", json!({"ids": [vp], "title_scale_visible": false}));
    let shown = bimcraft_core::sheet::title_bounds(&h.state().session.model, vp).expect("the title's box without its scale");
    assert!(full[0].1 < shown[0].1 - 2.0, "the scale line took room below the name and rule: {full:?} vs {shown:?}");
    let scale_spot = P2(full[0].0 + 3.0, full[0].1 + 1.0);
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

/// The lines past the cut of a sheet's sections and elevations are lines on screen, sharp however far it is zoomed in, and made
/// once: a zoom, a pan and a hover draw the ones there are.
#[test]
fn a_sheets_sections_and_elevations_are_lines_kept_through_a_zoom_a_pan_and_a_hover() {
    use bimcraft_core::render::Prim;
    let mut h = harness(bimcraft_core::sample::SAMPLE, 0.25, crate::style::Profile::BimCraft);
    h.set_size(vec2(1600.0, 1000.0));
    let sheet = |h: &Harness<BimApp>| {
        let all = h.state().session.model.elements.iter();
        all.filter_map(|(id, e)| matches!(e, Element::Sheet(sh) if sh.number == "A102").then_some(*id)).next().unwrap()
    };
    let id = sheet(&h);
    h.state_mut().open_sheet(Sheet::Paper(id));
    h.run();
    let first = h.state().paper.drawing().unwrap();
    assert!(!first.prims.iter().any(|p| matches!(p, Prim::Image { .. })), "nothing on it is a picture");
    // In the three looks, to look at: run with `BIMCRAFT_SHARP_DUMP` a folder.
    let dump = |h: &mut Harness<BimApp>, name: &str| {
        let Ok(folder) = std::env::var("BIMCRAFT_SHARP_DUMP") else { return };
        std::fs::create_dir_all(&folder).unwrap();
        for (look, dark, light_canvas, dark_sheets) in [
            ("light", false, false, false),
            ("dark", true, false, false),
            ("dark-ui", true, true, false),
            ("dark-sheets", true, false, true),
        ] {
            h.state_mut().dark_sheets = dark_sheets;
            h.ctx.set_theme(if dark { egui::ThemePreference::Dark } else { egui::ThemePreference::Light });
            h.state_mut().light_canvas = light_canvas;
            h.run();
            h.render().unwrap().save(std::path::Path::new(&folder).join(format!("{name}-{look}.png"))).unwrap();
        }
    };
    dump(&mut h, "whole");
    // The slope of the south elevation's roof.
    let r = h.state().view_rect;
    let at = r.min + vec2(r.width() * 0.2, r.height() * 0.556);
    let turn = |h: &mut Harness<BimApp>| {
        h.hover_at(at);
        h.event(egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: vec2(0.0, 400.0),
            phase: egui::TouchPhase::Move,
            modifiers: egui::Modifiers::NONE,
            source: egui::MouseWheelSource::Unknown,
        });
        h.run();
    };
    turn(&mut h);
    // Off the paper, so the view isn't lit as hovered.
    h.hover_at(r.left_top() - vec2(20.0, 0.0));
    h.run();
    dump(&mut h, "near");
    let button =
        |pos, pressed| egui::Event::PointerButton { pos, button: egui::PointerButton::Middle, pressed, modifiers: egui::Modifiers::NONE };
    h.event(button(at, true));
    h.run();
    h.event(egui::Event::PointerMoved(at + vec2(60.0, 30.0)));
    h.run();
    h.event(button(at + vec2(60.0, 30.0), false));
    h.run();
    h.hover_at(at + vec2(120.0, 40.0));
    h.run();
    assert!(Arc::ptr_eq(&first, &h.state().paper.drawing().unwrap()), "drawn once for a state of the model");
}

/// Thin Lines draws the lines past the cut one pixel wide, as it does the sheet's others.
#[test]
fn thin_lines_thins_a_sheets_elevations() {
    let mut h = harness(bimcraft_core::sample::SAMPLE, 0.25, crate::style::Profile::BimCraft);
    let all = h.state().session.model.elements.iter();
    let id = all.filter_map(|(id, e)| matches!(e, Element::Sheet(sh) if sh.number == "A102").then_some(*id)).next().unwrap();
    h.state_mut().open_sheet(Sheet::Paper(id));
    h.run();
    let r = h.state().view_rect;
    h.hover_at(r.min + vec2(r.width() * 0.2, r.height() * 0.556));
    h.event(egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: vec2(0.0, 400.0),
        phase: egui::TouchPhase::Move,
        modifiers: egui::Modifiers::NONE,
        source: egui::MouseWheelSource::Unknown,
    });
    h.run();
    // The widths of the long sloped lines: the elevation's roof, which was a picture.
    fn slopes(s: &egui::Shape, out: &mut Vec<f32>) {
        let mut line = |a: Pos2, b: Pos2, width: f32| {
            let d = b - a;
            if d.length() > 150.0 && (0.3..1.5).contains(&(d.y / d.x).abs()) {
                out.push(width);
            }
        };
        match s {
            egui::Shape::LineSegment { points, stroke } => line(points[0], points[1], stroke.width),
            egui::Shape::Path(p) => p.points.windows(2).for_each(|w| line(w[0], w[1], p.stroke.width)),
            egui::Shape::Vec(v) => v.iter().for_each(|s| slopes(s, out)),
            _ => {}
        }
    }
    let widths = |h: &Harness<BimApp>| {
        let mut out = Vec::new();
        h.output().shapes.iter().for_each(|c| slopes(&c.shape, &mut out));
        out
    };
    let thick = widths(&h);
    assert!(!thick.is_empty() && thick.iter().all(|w| *w > 1.0), "{thick:?}");
    h.state_mut().thin = true;
    h.run();
    let thin = widths(&h);
    assert!(thin.len() == thick.len() && thin.iter().all(|w| *w == 1.0), "{thin:?}");
}

/// A view of too many edges is a picture on its sheet, and the status bar says which, once.
#[test]
fn a_view_too_busy_for_lines_is_named_once_in_the_status_bar() {
    let mut script = String::from("type {\"category\":\"column\",\"name\":\"Strip\",\"width\":20,\"depth\":100}\n");
    for i in 0..140 {
        script += &format!("column {{\"at\":[{},500],\"type\":\"Strip\",\"height\":37000}}\n", 40 * i);
    }
    script += "section {\"name\":\"Strips\",\"start\":[-500,0],\"end\":[6100,0]}\n";
    script +=
        "sheet {\"name\":\"Views\",\"title_block\":\"none\"}\nplace {\"sheet\":\"A101\",\"view\":\"Strips\",\"at\":[210,145],\"scale\":50}";
    let mut h = harness(&script, 0.25, crate::style::Profile::BimCraft);
    // Its picture is 3940 px high, which a graphics card takes and egui without one does not.
    h.input_mut().max_texture_side = Some(8192);
    let sheet = ids(&h, "sheet")[0];
    h.state_mut().open_sheet(Sheet::Paper(sheet));
    h.run();
    assert!(h.state().status.text.ends_with("shown as a picture: Strips"), "{}", h.state().status.text);
    h.state_mut().status = crate::Status::default();
    h.state_mut().run("modify", json!({"id": sheet, "name": "Renamed"}));
    h.run();
    assert!(!h.state().status.text.contains("shown as a picture"), "{}", h.state().status.text);
}

/// A 3D view in hidden line or wireframe is lines on its sheet, kept through a zoom and a hover, which Thin Lines thins and a click
/// between them picks the viewport of; shaded, it is a picture.
#[test]
fn a_sheets_hidden_line_and_wireframe_3d_views_are_lines() {
    use bimcraft_core::render::Prim;
    for style in ["hidden_line", "wireframe", "shaded"] {
        let script = format!("{}\nvisual_style {{\"style\": \"{style}\"}}", bimcraft_core::sample::SAMPLE);
        let mut h = harness(&script, 0.25, crate::style::Profile::BimCraft);
        h.set_size(vec2(1600.0, 1000.0));
        let model = Arc::clone(&h.state().session.model);
        let view = model.guid(model.default_3d().unwrap());
        let on = model.elements.iter().find_map(|(id, e)| match e {
            Element::Viewport(v) if v.view == view => Some((*id, model.elements.id(v.sheet)?)),
            _ => None,
        });
        let (vp, sheet) = on.unwrap();
        h.state_mut().open_sheet(Sheet::Paper(sheet));
        h.run();
        let first = h.state().paper.drawing().unwrap();
        let of = |d: &bimcraft_core::render::Drawing, image: bool| {
            let own = d.prims.iter().zip(&d.owners).filter(|(_, o)| **o == Some(vp));
            own.filter(|(p, _)| if image { matches!(p, Prim::Image { .. }) } else { matches!(p, Prim::Line { .. }) }).count()
        };
        assert_eq!(of(&first, true), usize::from(style == "shaded"), "{style}");
        if style == "shaded" {
            continue;
        }
        assert!(of(&first, false) > 60, "{style}: {} lines", of(&first, false));
        let r = h.state().view_rect;
        let [a, _, c, _] = bimcraft_core::sheet::corners(&model, vp).unwrap();
        let middle = h.state().screen(P2((a.0 + c.0) / 2.0, (a.1 + c.1) / 2.0));
        let dump = |h: &mut Harness<BimApp>, name: &str| {
            let Ok(folder) = std::env::var("BIMCRAFT_SHARP_DUMP") else { return };
            std::fs::create_dir_all(&folder).unwrap();
            for (look, dark, light_canvas, dark_sheets) in [
                ("light", false, false, false),
                ("dark", true, false, false),
                ("dark-ui", true, true, false),
                ("dark-sheets", true, false, true),
            ] {
                h.state_mut().dark_sheets = dark_sheets;
                h.ctx.set_theme(if dark { egui::ThemePreference::Dark } else { egui::ThemePreference::Light });
                h.state_mut().light_canvas = light_canvas;
                h.run();
                h.render().unwrap().save(std::path::Path::new(&folder).join(format!("{style}-{name}-{look}.png"))).unwrap();
            }
        };
        dump(&mut h, "whole");
        h.hover_at(middle);
        h.event(egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: vec2(0.0, 300.0),
            phase: egui::TouchPhase::Move,
            modifiers: egui::Modifiers::NONE,
            source: egui::MouseWheelSource::Unknown,
        });
        h.run();
        h.hover_at(r.left_top() - vec2(20.0, 0.0));
        h.run();
        dump(&mut h, "near");
        assert!(Arc::ptr_eq(&first, &h.state().paper.drawing().unwrap()), "{style}: drawn once for a state of the model");
        fn widths(s: &egui::Shape, out: &mut Vec<f32>) {
            match s {
                egui::Shape::LineSegment { points, stroke } if points[0].distance(points[1]) > 60.0 => out.push(stroke.width),
                egui::Shape::Path(p) if p.points.len() == 2 && p.points[0].distance(p.points[1]) > 60.0 => out.push(p.stroke.width),
                egui::Shape::Vec(v) => v.iter().for_each(|s| widths(s, out)),
                _ => {}
            }
        }
        let thick = |h: &Harness<BimApp>| {
            let mut out = Vec::new();
            h.output().shapes.iter().filter(|c| c.clip_rect.intersects(r)).for_each(|c| widths(&c.shape, &mut out));
            out.iter().filter(|w| **w > 1.0).count()
        };
        let before = thick(&h);
        h.state_mut().thin = true;
        h.run();
        assert!(before > 5 && thick(&h) * 4 < before, "{style}: {before} thick lines, {} thinned", thick(&h));
        h.hover_at(middle);
        h.run();
        for pressed in [true, false] {
            let button = egui::PointerButton::Primary;
            h.event(egui::Event::PointerButton { pos: middle, button, pressed, modifiers: egui::Modifiers::NONE });
            h.run();
        }
        assert_eq!(h.state().selection, [vp], "{style}: a click over the view picks it");
    }
}
