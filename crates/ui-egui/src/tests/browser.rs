//! The Project Browser's search and its tabs, typed into and clicked as a user does.

use super::*;
use crate::browser::{BrowserSel, Pick};

const FIND: &str = "Search the Project Browser";

/// The levels the project has, by name: a plan row is its level's id.
fn level(h: &Harness<BimApp>, name: &str) -> Id {
    h.state().session.model.levels().into_iter().find(|(_, l)| l.name == name).map(|(id, _)| id).expect("the level")
}

/// Presses `label` once it is scrolled to: the browser shows only part of its tree.
fn scrolled_press(h: &mut Harness<BimApp>, label: &str) {
    h.get_by_label(label).scroll_to_me();
    h.run();
    press(h, label);
}

/// How many of the browser's entries are named `label`: those under its search field.
fn count(h: &Harness<BimApp>, label: &str) -> usize {
    let find = h.get_by_label(FIND).rect();
    h.query_all_by_label(label).filter(|n| n.rect().top() > find.bottom() && n.rect().left() < find.right()).count()
}

#[test]
fn the_search_keeps_the_tree_to_what_matches_as_it_is_typed() {
    let mut h = app(BOX);
    assert_eq!((count(&h, "Level 1"), count(&h, "Level 2")), (2, 2), "the floor and ceiling plans");
    // A word for a group, one for an entry in it: Level 2's ceiling plan alone.
    type_into(&mut h, FIND, "ceil 2");
    assert_eq!((count(&h, "Level 1"), count(&h, "Level 2")), (0, 1), "the ceiling plan alone");
    assert!(h.query_by_label("Ceiling Plans").is_some() && h.query_by_label("Floor Plans").is_none());
    assert!(h.query_by_label("Schedules/Quantities (all)").is_none(), "nor anything else");
    browse(&mut h, "Level 2");
    assert!(matches!(h.state().sheet, Sheet::Ceiling(_)), "what's left opens");
    // Wildcards: ? one character, * any run.
    type_into(&mut h, FIND, "l?v*1");
    assert_eq!(count(&h, "Level 1"), 2, "both of Level 1's plans");
    assert_eq!(count(&h, "Level 2"), 0);
    // Nothing: it says so, and clearing the search brings the tree back.
    type_into(&mut h, FIND, "zzz");
    assert!(h.query_by_label("Nothing matches the search.").is_some());
    press(&mut h, "Clear the Search");
    assert!(h.state().browser_find.is_empty());
    assert!(h.query_by_label("Views (all)").is_some() && h.query_by_label("Floor Plans").is_some());
}

#[test]
fn the_tabs_keep_the_browser_to_one_kind_and_legends_list_their_own() {
    let mut h = app(BOX);
    assert!(h.query_by_label("Views (all)").is_some(), "everything, at first");
    press(&mut h, "List Families");
    assert_eq!(h.state().browser_tab, crate::browser::Tab::Families);
    assert!(h.query_by_label("Views (all)").is_none() && h.query_by_label("Schedules/Quantities (all)").is_none());
    // The families are listed under their categories: the table under Furniture, its type under the table.
    for label in ["Furniture", "Table", "2000 x 1000"] {
        h.get_by_label(label).click_accesskit();
        h.run();
    }
    assert_eq!(h.state().tool, Tool::Component);
    press(&mut h, "List Views");
    assert!(h.query_by_label("Floor Plans").is_some() && h.query_by_label("Table").is_none());
    // The search searches the tab.
    type_into(&mut h, FIND, "Wall");
    assert!(h.query_by_label("Nothing matches the search.").is_some(), "the wall schedule is on Schedules");
    press(&mut h, "List Schedules");
    assert!(h.query_by_label("Wall Schedule").is_some());
    press(&mut h, "Clear the Search");
    // Legends: a tab of its own now, listing the tables, legends and note blocks and the views that hold them.
    press(&mut h, "List Legends");
    assert_eq!(h.state().browser_tab, crate::browser::Tab::Legends);
    assert!(h.query_by_label("Wall Schedule").is_none(), "the schedules are on their own tab");
    assert!(h.query_by_label("Nothing here yet.").is_some(), "the box holds no tables");
    press(&mut h, "List All");
    assert!(h.query_by_label("Views (all)").is_some() && h.query_by_label("Families").is_some());
}

#[test]
fn the_families_list_curtain_panels_and_mullions_under_their_system_families() {
    let mut h = app(BOX);
    press(&mut h, "List Families");
    for label in ["Curtain Panels", "Generic Panel", "Spandrel"] {
        h.get_by_label(label).click_accesskit();
        h.run();
    }
    assert_eq!(h.state().types.get("curtainpanel").map(String::as_str), Some("Spandrel"));
    for label in ["Mullions", "Rectangular Mullion", "50 x 150"] {
        h.get_by_label(label).click_accesskit();
        h.run();
    }
    assert_eq!(h.state().types.get("mullion").map(String::as_str), Some("50 x 150"));
}

/// A text field of the row being renamed: opened by F2, its whole name selected, saved by Enter.
fn rename_with(h: &mut Harness<BimApp>, text: &str) {
    type_into(h, "New name", text);
    h.key_press(Key::Enter);
    h.run();
}

#[test]
fn f2_with_no_row_picked_is_the_shortcuts_floor_plan() {
    let mut h = app(BOX);
    h.state_mut().sheet = Sheet::View3D;
    h.run();
    let row = h.get_by_label("Views (all)").rect().center();
    click_at(&mut h, row);
    assert!(h.state().browser_ren.is_none(), "a group is no row to rename");
    h.key_press(Key::F2);
    h.run();
    let opened = h.state().sheet;
    assert!(
        matches!(opened, Sheet::Plan(id) if h.state().session.model.plan_level(id).is_some()),
        "F2 is Floor Plan again, and it opens a real level's plan: {opened:?}"
    );
    assert_eq!(h.query_all_by_label("New name").count(), 0, "no name is edited");
}

#[test]
fn f2_renames_the_picked_plan_view_and_one_undo_brings_the_level_name_back() {
    let mut h = app(BOX);
    pick_browser_row(&mut h, "Level 1");
    h.key_press(Key::F2);
    h.run();
    assert_eq!(h.query_all_by_label("New name").count(), 1, "one row edits, not the floor plan and the ceiling plan");
    assert_eq!(h.get_by_role_and_label(Role::TextInput, "New name").value().as_deref(), Some("Level 1"));
    rename_with(&mut h, "Ground");
    let m = &h.state().session.model;
    let level = m.levels().into_iter().find(|(_, l)| l.name == "Level 1").map(|(id, _)| id).expect("the level keeps its name");
    let view = m.primary_plan(level, false).expect("the plan is a view of its own now");
    assert_eq!(m.view_name(view), Some("Ground"), "the view is renamed");
    assert_eq!(m.view_name(level), Some("Ground"), "the level's plan reads the view's name");
    h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    h.run();
    let m = &h.state().session.model;
    assert!(m.primary_plan(level, false).is_none(), "one undo takes the view away");
    assert_eq!(m.view_name(level), Some("Level 1"));
}

#[test]
fn f2_esc_leaves_the_name_and_a_duplicate_stays_in_the_row() {
    let mut h = app(BOX);
    pick_browser_row(&mut h, "Level 1");
    h.key_press(Key::F2);
    h.run();
    type_into(&mut h, "New name", "Ground");
    h.key_press(Key::Escape);
    h.run();
    assert!(h.query_by_role_and_label(Role::TextInput, "New name").is_none(), "the editor closes");
    let m = &h.state().session.model;
    assert!(m.views().into_iter().all(|id| m.view_name(id) != Some("Ground")), "Esc cancels");
    // A name another level has is refused in the row: the field stays open with what was typed.
    h.key_press(Key::F2);
    h.run();
    type_into(&mut h, "New name", "Level 2");
    h.key_press(Key::Enter);
    h.run();
    let field = h.get_by_role_and_label(Role::TextInput, "New name");
    assert_eq!(field.value().as_deref(), Some("Level 2"), "what was typed stays");
    assert!(h.state().session.model.levels().iter().filter(|(_, l)| l.name == "Level 2").count() <= 1);
    h.key_press(Key::Escape);
    h.run();
}

#[test]
fn f2_makes_a_builtin_schedule_its_own_row_and_keeps_one_row_of_it() {
    let mut h = app(BOX);
    press(&mut h, "List Schedules");
    let row = h.get_by_label("Door Schedule").rect().center();
    click_at(&mut h, row);
    h.key_press(Key::F2);
    h.run();
    assert_eq!(h.get_by_role_and_label(Role::TextInput, "New name").value().as_deref(), Some("Door Schedule"));
    rename_with(&mut h, "Doors");
    let m = &h.state().session.model;
    let id = bimcraft_core::schedule::standard(m, "door").0.expect("the built-in is the project's now");
    assert_eq!(m.view_name(id), Some("Doors"));
    assert_eq!(count(&h, "Doors"), 1, "one row, not Door Schedule and Doors");
    assert!(h.query_by_label("Door Schedule").is_none());
}

#[test]
fn the_menu_renames_the_row_it_was_opened_on() {
    let mut h = app(BOX);
    pick_browser_row(&mut h, "Level 1");
    // Right-click another row: Rename names it, not the row picked before.
    // The row is in view first: a short window leaves it under the list's edge.
    browser_row_node(&h, "Level 2").scroll_to_me();
    h.run();
    browser_row_node(&h, "Level 2").click_secondary();
    h.run();
    // The item shows its shortcut beside its name, and that is its label too.
    press(&mut h, "Rename F2");
    h.run();
    assert_eq!(h.get_by_role_and_label(Role::TextInput, "New name").value().as_deref(), Some("Level 2"));
    rename_with(&mut h, "Second");
    let m = &h.state().session.model;
    let level = m.levels().into_iter().find(|(_, l)| l.name == "Level 2").map(|(id, _)| id).expect("the level keeps its name");
    let view = m.primary_plan(level, false).expect("the plan is a view of its own now");
    assert_eq!(m.view_name(view), Some("Second"));
}

#[test]
fn a_single_click_picks_a_view_without_opening_it() {
    let mut h = app(BOX);
    let first = level(&h, "Level 1");
    let second = level(&h, "Level 2");
    assert_eq!(h.state().sheet, Sheet::Plan(first));
    pick_browser_row(&mut h, "Level 2");
    assert_eq!(h.state().sheet, Sheet::Plan(first), "a click picks the view, it does not open it");
    assert_eq!(h.state().browser_sel, vec![BrowserSel::View(Pick::View(Sheet::Plan(second)))]);
    assert!(h.state().browser_focus, "a row's click is the browser's focus");
    // F2 renames the picked row, so the click is the pick the browser acts on.
    h.key_press(Key::F2);
    h.run();
    assert_eq!(h.get_by_role_and_label(Role::TextInput, "New name").value().as_deref(), Some("Level 2"));
}

#[test]
fn a_double_click_picks_and_opens_a_view() {
    let mut h = app(BOX);
    let second = level(&h, "Level 2");
    browse(&mut h, "Level 2");
    assert_eq!(h.state().sheet, Sheet::Plan(second));
    assert_eq!(h.state().browser_sel, vec![BrowserSel::View(Pick::View(Sheet::Plan(second)))]);
}

#[test]
fn a_single_click_picks_a_sheet_and_a_double_click_opens_it() {
    let mut h = app(&format!("{BOX}\nsheet {{}}"));
    let plan = level(&h, "Level 1");
    let sheet = h.state().session.model.sheets()[0];
    pick_browser_row(&mut h, "A101 - Unnamed");
    assert_eq!(h.state().sheet, Sheet::Plan(plan), "a click picks the sheet, it does not open it");
    assert_eq!(h.state().browser_sel, vec![BrowserSel::View(Pick::View(Sheet::Paper(sheet)))]);
    browse(&mut h, "A101 - Unnamed");
    assert_eq!(h.state().sheet, Sheet::Paper(sheet));
}

#[test]
fn a_single_click_picks_a_schedule_and_a_double_click_opens_it() {
    let mut h = app(BOX);
    let plan = level(&h, "Level 1");
    press(&mut h, "List Schedules");
    pick_browser_row(&mut h, "Door Schedule");
    assert_eq!(h.state().sheet, Sheet::Plan(plan), "a click picks the schedule, it does not open it");
    assert_eq!(h.state().browser_sel, vec![BrowserSel::View(Pick::View(Sheet::Schedule("door")))]);
    browse(&mut h, "Door Schedule");
    assert_eq!(h.state().sheet, Sheet::Schedule("door"));
}

#[test]
fn a_ctrl_click_picks_a_second_view_without_opening_it() {
    let mut h = app(BOX);
    let first = level(&h, "Level 1");
    let second = level(&h, "Level 2");
    h.run_steps(15);
    browser_row_node(&h, "Level 2").scroll_to_me();
    h.run();
    browser_row_node(&h, "Level 2").click_modifiers(Modifiers::COMMAND);
    h.run();
    assert_eq!(h.state().sheet, Sheet::Plan(first), "Ctrl picks, it does not open");
    assert_eq!(
        h.state().browser_sel,
        vec![BrowserSel::View(Pick::View(Sheet::Plan(first))), BrowserSel::View(Pick::View(Sheet::Plan(second)))]
    );
}

#[test]
fn the_families_categories_are_listed_alphabetically_by_their_names() {
    use egui_kittest::kittest::NodeT;
    let mut h = app(&format!("{BOX}\nfloor {{\"boundary\": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]]}}\ndoor {{\"at\": [2000, 0]}}"));
    // The whole tree, not only the rows a 800-point window shows.
    h.set_size(vec2(1280.0, 2400.0));
    h.run();
    press(&mut h, "List Families");
    let find = h.get_by_label(FIND).rect();
    // The categories' headers (buttons) under the search field, top to bottom; some nodes have no bounds at all.
    let mut headers: Vec<(f32, String)> = h
        .get_all_by_role(Role::Button)
        .chain(h.get_all_by_role(Role::DisclosureTriangle))
        .filter(|n| n.accesskit_node().bounding_box().is_some())
        .filter(|n| n.rect().top() > find.bottom() && n.rect().left() < find.right())
        .filter_map(|n| Some((n.rect().top(), n.accesskit_node().label()?)))
        .filter(|(_, l)| l.as_str() != "Families")
        .collect();
    headers.sort_by(|a, b| a.0.total_cmp(&b.0));
    let names: Vec<String> = headers.into_iter().map(|(_, l)| l).collect();
    // Every group is a category, the system's and the families' alike, listed by the name shown, case aside; their
    // families are inside them, not at the top. The Properties palette's buttons share the column, so look at the names
    // the families list is known to hold.
    let system = ["Beams", "Ceilings", "Columns", "Doors", "Floors", "Roofs", "Stairs", "Walls"];
    let shown: Vec<&str> = names.iter().map(String::as_str).filter(|n| system.contains(n)).collect();
    assert_eq!(shown, system, "{names:?}");
    let categories = ["Casework", "Furniture", "Lighting Fixtures", "Pipe Accessories", "Pipe Fittings", "Plumbing Fixtures"];
    let shown: Vec<&str> = names.iter().map(String::as_str).filter(|n| categories.contains(n)).collect();
    assert_eq!(shown, categories, "{names:?}");
    let at = |name: &str| names.iter().position(|n| n == name);
    for family in ["Washbasin", "WC", "Table", "Chair", "Single Door", "Casement Window"] {
        assert!(at(family).is_none(), "{family} is inside its category, not at the top level: {names:?}");
    }
}

/// Right-click > Browser Organization…: Manual folders turns the grouping into folders, each with its folder in front; turned
/// back to parameters, the dialog warns that the folders go, and they do.
#[test]
fn browser_organization_turns_the_groups_into_folders_and_back() {
    let mut h = app(BOX);
    let row = h.get_by_label("Views (all)").rect().center();
    right_click_at(&mut h, row);
    press(&mut h, "Browser Organization…");
    pick(&mut h, Role::RadioButton, "Manual folders");
    assert!(h.query_by_label("The groups below become folders, to rename, nest and fill by dragging. New views go at the top.").is_some());
    press(&mut h, "OK");
    let m = &h.state().session.model;
    assert_eq!(m.browser.mode, bimcraft_core::browser::Mode::Folders);
    assert!(h.query_by_label("Open or close Floor Plans").is_some(), "the group is a folder now, its folder its toggle");
    // A new folder at the top of the views, its name edited at once.
    let row = h.get_by_label("Views (all)").rect().center();
    right_click_at(&mut h, row);
    press(&mut h, "New Folder");
    rename_with(&mut h, "Working");
    assert!(h.state().session.model.browser.find_path(bimcraft_core::browser::Tree::Views, &["Working"]).is_some());
    // Back to parameters: a warning, then the default again. The new folder was scrolled to, so the top row is brought back.
    h.get_by_label("Views (all)").scroll_to_me();
    h.run();
    let row = h.get_by_label("Views (all)").rect().center();
    right_click_at(&mut h, row);
    press(&mut h, "Browser Organization…");
    pick(&mut h, Role::RadioButton, "By parameters");
    assert!(h.query_by_label("Organizing by parameters takes every folder away: the organization is reset to the default.").is_some());
    press(&mut h, "OK");
    assert_eq!(h.state().session.model.browser, bimcraft_core::browser::Organization::default());
    assert!(h.query_by_label("Open or close Floor Plans").is_none() && h.query_by_label("Floor Plans").is_some());
}

/// A scheme made in the dialog groups the sheets by their number's first letter.
#[test]
fn a_scheme_made_in_browser_organization_groups_the_sheets() {
    let mut h =
        app(&format!("{BOX}\nsheet {{\"number\": \"A101\", \"name\": \"Plans\"}}\nsheet {{\"number\": \"S201\", \"name\": \"Frame\"}}"));
    h.get_by_label("Sheets (all)").scroll_to_me();
    h.run();
    let row = h.get_by_label("Sheets (all)").rect().center();
    right_click_at(&mut h, row);
    press(&mut h, "Browser Organization…");
    // The sheets' New: a scheme of one list, given a level by the sheet number's first character.
    // The dialog's three, one for each tree, are the lowest buttons of that name.
    let mut news: Vec<Pos2> = h.get_all_by_role_and_label(Role::Button, "New").map(|n| n.rect().center()).collect();
    news.sort_by(|a, b| a.y.total_cmp(&b.y));
    assert!(news.len() >= 3, "a New for each tree");
    click_at(&mut h, news[news.len() - 2]);
    press(&mut h, "Add a Level");
    type_into(&mut h, "First characters", "1");
    key(&mut h, Key::Enter);
    press(&mut h, "OK");
    let m = &h.state().session.model;
    let scheme = m.browser.sheets.scheme.clone().expect("a scheme in force");
    assert_eq!(m.browser_schemes[&scheme].by[0].chars, 1);
    // A group for each letter, each holding its sheet once all are open.
    assert!(h.query_by_label("A").is_some() && h.query_by_label("S").is_some(), "a group for each letter");
    h.state_mut().browser_fold = Some(true);
    h.run();
    let (a, s) = (h.get_by_label("A").rect(), h.get_by_label("S").rect());
    let plans = h.get_by_role_and_label(Role::Button, "A101 - Plans").rect();
    let frame = h.get_by_role_and_label(Role::Button, "S201 - Frame").rect();
    assert!(a.top() < plans.top() && plans.top() < s.top() && s.top() < frame.top());
}

/// A sheet's `+` unfolds the views placed on it, each in the accent; a double click on one opens the view itself.
#[test]
fn a_sheet_unfolds_the_views_on_it_and_a_double_click_opens_one() {
    let mut h = app(&format!("{BOX}\nsheet {{\"name\": \"Plans\"}}\nplace {{\"sheet\": \"A101\", \"view\": \"Level 1\"}}"));
    // The rows named Level 1 just under the sheet's: none while it is folded, the view on it once its `+` is pressed.
    let under = |h: &Harness<BimApp>| {
        let sheet = browser_row_node(h, "A101 - Plans").rect();
        h.query_all_by_label("Level 1")
            .map(|n| n.rect())
            .filter(|r| r.top() >= sheet.bottom() - 1.0 && r.top() < sheet.bottom() + 30.0)
            .map(|r| r.center())
            .collect::<Vec<_>>()
    };
    browser_row_node(&h, "A101 - Plans").scroll_to_me();
    h.run();
    assert!(under(&h).is_empty(), "folded");
    scrolled_press(&mut h, "Views on A101 - Plans");
    assert_eq!(under(&h).len(), 1, "the view on the sheet");
    h.state_mut().sheet = Sheet::View3D;
    h.run();
    // The lowest row of the name is the one on the sheet, the sheets being the browser's last.
    browse_entry(&mut h, "Level 1");
    assert_eq!(h.state().sheet, Sheet::Plan(level(&h, "Level 1")), "the view itself opens, not the sheet");
}

/// Organized by hand, a view dragged onto a folder goes into it.
#[test]
fn a_view_dragged_onto_a_folder_goes_into_it() {
    let mut h = app(BOX);
    h.state_mut().run("browser_organization", serde_json::json!({"mode": "folders"}));
    h.state_mut().run("browser_folder", serde_json::json!({"tree": "views", "name": "Working"}));
    h.run();
    scrolled_press(&mut h, "Open or close 3D Views");
    browser_row_node(&h, "{3D}").scroll_to_me();
    h.run();
    let from = browser_row(&h, "{3D}");
    let to = h.get_by_label("Working").rect().center();
    drag_screen(&mut h, from, to, PointerButton::Primary);
    let m = &h.state().session.model;
    let working = &m.browser.views.folders.iter().find(|f| f.name == "Working").expect("the folder").items;
    assert_eq!(working, &[bimcraft_core::browser::Item::Builtin("{3D}".into())]);
}

/// A plan dragged out of the browser onto an open sheet is placed where it is let go.
#[test]
fn a_plan_dragged_onto_a_sheet_is_placed_there() {
    let mut h = app(&format!("{BOX}\nsheet {{\"name\": \"Plans\"}}"));
    let sheet = h.state().session.model.sheets()[0];
    h.state_mut().open_sheet(Sheet::Paper(sheet));
    h.run();
    let at = P2(200.0, 150.0);
    let from = browser_row(&h, "Level 2");
    let to = h.state().screen(at);
    drag_screen(&mut h, from, to, PointerButton::Primary);
    let m = &h.state().session.model;
    let vp = m.elements.iter().find_map(|(id, e)| matches!(e, Element::Viewport(_)).then_some(*id)).expect("a viewport");
    let Some(Element::Viewport(v)) = m.elements.get(vp) else { panic!("viewport") };
    assert_eq!(m.elements.id(v.view), Some(level(&h, "Level 2")));
    assert!((v.at.0 - at.0).abs() <= 0.5 && (v.at.1 - at.1).abs() <= 0.5, "{:?}", v.at);
    assert!(h.state().status.text.starts_with("Placed Level 2"), "{}", h.state().status.text);
}

/// What the organized browser looks like, for a person to look at: `BIMCRAFT_BROWSER_DUMP=<folder>` writes the tree with its
/// icons and a sheet unfolded, the tree in folders, and Browser Organization, in the three looks.
#[test]
fn browser_organization_screenshots() {
    let Ok(folder) = std::env::var("BIMCRAFT_BROWSER_DUMP") else { return };
    std::fs::create_dir_all(&folder).unwrap();
    for (theme, light_canvas, look) in
        [(egui::Theme::Light, false, "light"), (egui::Theme::Dark, false, "dark"), (egui::Theme::Dark, true, "dark-light-canvas")]
    {
        let mut s = Session::new();
        s.script(&format!(
            "{BOX}\nsection {{\"start\": [4000, -2000], \"end\": [4000, 8000]}}\nsheet {{\"name\": \"Plans\"}}\nplace {{\"sheet\": \"A101\", \"view\": \"Level 1\"}}"
        ))
        .unwrap();
        // A tall window, so the whole tree shows under Properties.
        let mut h = Harness::builder()
            .with_size([1280.0, 1500.0])
            .with_max_steps(32)
            .with_step_dt(0.25)
            .build_ui_state(|ui, app: &mut BimApp| app.show(ui), BimApp::new(s));
        h.run();
        h.ctx.set_theme(theme);
        h.state_mut().light_canvas = light_canvas;
        h.run();
        scrolled_press(&mut h, "Views on A101 - Plans");
        h.hover_at(browser_row(&h, "Level 2"));
        h.run_steps(4);
        let save = |h: &mut Harness<BimApp>, name: &str| {
            h.run_steps(4);
            h.render().unwrap().save(std::path::Path::new(&folder).join(format!("browser-{name}-{look}.png"))).unwrap();
        };
        save(&mut h, "parameters");
        h.state_mut().run("browser_organization", json!({"mode": "folders"}));
        h.state_mut().run("browser_folder", json!({"tree": "views", "name": "Working", "in": "Floor Plans"}));
        h.run();
        scrolled_press(&mut h, "Open or close Floor Plans");
        save(&mut h, "folders");
        let row = h.get_by_label("Views (all)").rect().center();
        right_click_at(&mut h, row);
        save(&mut h, "menu");
        press(&mut h, "Browser Organization…");
        pick(&mut h, Role::RadioButton, "By parameters");
        save(&mut h, "dialog");
    }
}

/// Over a row the pointer stays an arrow; the grabbing hand shows only while a row is carried, here into a folder.
#[test]
fn the_hand_shows_only_while_a_row_is_dragged() {
    let mut h = app(BOX);
    h.state_mut().run("browser_organization", json!({"mode": "folders"}));
    h.state_mut().run("browser_folder", json!({"tree": "views", "name": "Working"}));
    h.run();
    scrolled_press(&mut h, "Open or close 3D Views");
    let from = browser_row(&h, "{3D}");
    let to = h.get_by_label("Working").rect().center();
    h.hover_at(from);
    h.run();
    assert_eq!(h.output().platform_output.cursor_icon, egui::CursorIcon::Default, "a row to drag is no reason for a hand");
    h.event(Event::PointerButton { pos: from, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE });
    h.run();
    h.hover_at(from + (to - from) * 0.5);
    h.run();
    assert_eq!(h.output().platform_output.cursor_icon, egui::CursorIcon::Grabbing, "carried");
    h.hover_at(to);
    h.event(Event::PointerButton { pos: to, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE });
    h.run();
    assert_eq!(h.output().platform_output.cursor_icon, egui::CursorIcon::Default, "let go");
}

#[test]
fn enter_after_a_single_click_opens_the_picked_view_schedule_and_sheet() {
    let mut h = app(BOX);
    let first = level(&h, "Level 1");
    let second = level(&h, "Level 2");
    pick_browser_row(&mut h, "Level 2");
    assert_eq!(h.state().sheet, Sheet::Plan(first), "a click picks the view, it does not open it");
    key(&mut h, Key::Enter);
    assert_eq!(h.state().sheet, Sheet::Plan(second), "Enter opens the picked view");
    assert_eq!(h.state().browser_sel, vec![BrowserSel::View(Pick::View(Sheet::Plan(second)))], "the row stays picked");

    press(&mut h, "List Schedules");
    let plan = h.state().sheet;
    pick_browser_row(&mut h, "Door Schedule");
    assert_eq!(h.state().sheet, plan, "a click picks the schedule");
    key(&mut h, Key::Enter);
    assert_eq!(h.state().sheet, Sheet::Schedule("door"));
    assert_eq!(h.state().browser_sel, vec![BrowserSel::View(Pick::View(Sheet::Schedule("door")))]);

    let mut h = app(&format!("{BOX}\nsheet {{}}"));
    let plan = h.state().sheet;
    let sheet = h.state().session.model.sheets()[0];
    pick_browser_row(&mut h, "A101 - Unnamed");
    assert_eq!(h.state().sheet, plan, "a click picks the sheet");
    key(&mut h, Key::Enter);
    assert_eq!(h.state().sheet, Sheet::Paper(sheet));
    assert_eq!(h.state().browser_sel, vec![BrowserSel::View(Pick::View(Sheet::Paper(sheet)))]);
}

#[test]
fn arrows_home_and_end_walk_the_visible_rows_without_opening_and_enter_opens_the_cursor() {
    let mut h = app(&format!("{BOX}\nsheet {{\"name\": \"Plans\"}}\nsheet {{\"name\": \"Sections\"}}"));
    let plan = h.state().sheet;
    let sheets = h.state().session.model.sheets();
    assert_eq!(sheets.len(), 2);
    press(&mut h, "List Sheets");
    pick_browser_row(&mut h, "A101 - Plans");
    let first = BrowserSel::View(Pick::View(Sheet::Paper(sheets[0])));
    let second = BrowserSel::View(Pick::View(Sheet::Paper(sheets[1])));
    assert_eq!(h.state().browser_sel, vec![first.clone()]);
    key(&mut h, Key::ArrowDown);
    assert_eq!(h.state().sheet, plan, "moving the cursor does not open");
    assert_eq!(h.state().browser_sel, vec![second.clone()]);
    key(&mut h, Key::Home);
    assert_eq!(h.state().browser_sel, vec![first.clone()]);
    key(&mut h, Key::End);
    assert_eq!(h.state().browser_sel, vec![second.clone()]);
    // A search keeps the arrows to the rows it leaves visible.
    h.state_mut().browser_find = "A101".into();
    h.run();
    key(&mut h, Key::Home);
    assert_eq!(h.state().browser_sel, vec![first.clone()], "the hidden A102 is skipped");
    assert_eq!(h.state().sheet, plan, "still not opened");
    h.state_mut().browser_find.clear();
    h.run();
    key(&mut h, Key::End);
    assert_eq!(h.state().browser_sel, vec![second.clone()]);
    key(&mut h, Key::Enter);
    assert_eq!(h.state().sheet, Sheet::Paper(sheets[1]), "Enter opens the row under the cursor");
}

#[test]
fn arrow_keys_can_reach_and_open_a_family_type_row() {
    let mut h = app(&format!("{BOX}\ntype {{\"category\": \"wall\", \"name\": \"Spare 100\", \"thickness\": 100}}"));
    let plan = h.state().sheet;
    press(&mut h, "List Families");
    type_into(&mut h, FIND, "Spare 100");
    // Leave the search field for the browser's rows, as a click on the palette's empty space does.
    let at = pos2(h.state().browser_rect.left() + 20.0, h.state().browser_rect.bottom() - 10.0);
    click_at(&mut h, at);
    assert!(h.state().browser_focus);
    key(&mut h, Key::ArrowDown);
    let picked = BrowserSel::Type { category: "wall".into(), name: "Spare 100".into() };
    assert_eq!(h.state().browser_sel, vec![picked]);
    h.state_mut().types.insert("wall", "Other".into());
    key(&mut h, Key::Enter);
    assert_eq!(h.state().types.get("wall").map(String::as_str), Some("Spare 100"), "Enter runs the type row's own action");
    assert_eq!(h.state().sheet, plan, "and opens no view");
}

#[test]
fn enter_in_the_search_field_opens_no_browser_row() {
    let mut h = app(BOX);
    let first = level(&h, "Level 1");
    pick_browser_row(&mut h, "Level 2");
    type_into(&mut h, FIND, "Level");
    key(&mut h, Key::Enter);
    assert_eq!(h.state().sheet, Sheet::Plan(first), "Enter in the search opens nothing");
}

#[test]
fn enter_in_the_rename_editor_saves_the_name_and_opens_no_view() {
    let mut h = app(BOX);
    let first = level(&h, "Level 1");
    pick_browser_row(&mut h, "Level 2");
    key(&mut h, Key::F2);
    assert_eq!(h.query_all_by_label("New name").count(), 1);
    rename_with(&mut h, "Second");
    assert_eq!(h.state().sheet, Sheet::Plan(first), "Enter in a rename opens nothing");
    let m = &h.state().session.model;
    let level = m.levels().iter().find(|(_, l)| l.name == "Level 2").map(|(id, _)| *id).expect("the level keeps its name");
    assert_eq!(m.view_name(level), Some("Second"), "the plan view is renamed, not the level");
}

#[test]
fn enter_in_a_dialog_opens_no_browser_row() {
    let mut h = app(BOX);
    let first = level(&h, "Level 1");
    pick_browser_row(&mut h, "Level 2");
    h.state_mut().show_shortcuts = true;
    h.run();
    key(&mut h, Key::Enter);
    assert_eq!(h.state().sheet, Sheet::Plan(first), "a dialog's Enter opens no browser row");
}

#[test]
fn enter_with_a_manual_tool_opens_no_browser_row() {
    let mut h = app(BOX);
    let first = level(&h, "Level 1");
    pick_browser_row(&mut h, "Level 2");
    shortcut(&mut h, "WA");
    assert_ne!(h.state().tool, Tool::Modify);
    assert!(h.state().browser_focus, "the row still has the browser's focus");
    key(&mut h, Key::Enter);
    assert_eq!(h.state().sheet, Sheet::Plan(first), "a manual tool's Enter opens no browser row");
}

/// Organized by hand, the arrow keys walk the rows of the open folders, passing the folders and what a folded one holds; a folder
/// clicked is no row for Enter, which opens nothing then.
#[test]
fn the_arrows_walk_the_rows_of_open_folders_and_enter_leaves_a_folder_be() {
    let mut h = app(BOX);
    let first = level(&h, "Level 1");
    h.state_mut().run("browser_organization", json!({"mode": "folders"}));
    h.run();
    // A folder starts folded: what it holds is no row until it opens.
    assert!(!h.state().browser_rows.iter().any(|r| r.sel == BrowserSel::View(Pick::View(Sheet::Plan(first)))));
    scrolled_press(&mut h, "Open or close Floor Plans");
    let sel = |sheet: Sheet| BrowserSel::View(Pick::View(sheet));
    pick_browser_row(&mut h, "Level 1");
    let rows: Vec<BrowserSel> = h.state().browser_rows.iter().map(|r| r.sel.clone()).collect();
    let at = rows.iter().position(|s| *s == sel(Sheet::Plan(first))).expect("the plan's row");
    key(&mut h, Key::ArrowDown);
    assert_eq!(h.state().browser_sel, vec![rows[at + 1].clone()]);
    key(&mut h, Key::ArrowUp);
    assert_eq!(h.state().browser_sel, vec![sel(Sheet::Plan(first))]);
    let second = level(&h, "Level 2");
    pick_browser_row(&mut h, "Level 2");
    // The folder clicked is what F2 renames now: Enter does not open the view picked before it.
    let folder = h.get_by_label("Floor Plans").rect().center();
    click_at(&mut h, folder);
    key(&mut h, Key::Enter);
    assert_eq!(h.state().sheet, Sheet::Plan(first), "a folder's Enter opens no view");
    pick_browser_row(&mut h, "Level 2");
    key(&mut h, Key::Enter);
    assert_eq!(h.state().sheet, Sheet::Plan(second));
}

/// A view on an unfolded sheet has a row there and one among the views: the arrows go on from the one they are on.
#[test]
fn the_arrows_pass_through_the_views_of_an_unfolded_sheet() {
    let mut h = app(&format!(
        "{BOX}\nsheet {{\"name\": \"Plans\"}}\nsheet {{\"name\": \"Sections\"}}\nplace {{\"sheet\": \"A101\", \"view\": \"Level 1\"}}"
    ));
    let (sheets, plan) = (h.state().session.model.sheets(), level(&h, "Level 1"));
    scrolled_press(&mut h, "Views on A101 - Plans");
    pick_browser_row(&mut h, "A101 - Plans");
    let on = |h: &Harness<BimApp>, sheet: Sheet| assert_eq!(h.state().browser_sel, vec![BrowserSel::View(Pick::View(sheet))]);
    on(&h, Sheet::Paper(sheets[0]));
    key(&mut h, Key::ArrowDown);
    on(&h, Sheet::Plan(plan));
    key(&mut h, Key::ArrowDown);
    on(&h, Sheet::Paper(sheets[1]));
    key(&mut h, Key::ArrowUp);
    key(&mut h, Key::ArrowUp);
    on(&h, Sheet::Paper(sheets[0]));
}

#[test]
fn title_block_families_are_listed_under_title_blocks_with_their_types() {
    let mut h = app(&title_block_family());
    press(&mut h, "List Families");
    // Under Title Blocks, not among the component families: the group, the family in it, its types in that.
    let group = h.get_by_label("Title Blocks").rect();
    let family = h.get_by_label("Test Title Block").rect();
    assert!(family.left() > group.left() && family.top() > group.top(), "the family under Title Blocks: {group:?} {family:?}");
    h.get_by_label("Test Title Block").click_accesskit();
    h.run();
    for ty in ["A1", "A3", "A4 Portrait"] {
        let row = h.get_by_label(ty).rect();
        assert!(row.left() > family.left() && row.top() > family.top(), "{ty} under its family");
    }
}

/// The rows a sheet unfolds: what is drawn on it in 2D after its views, each picking its element; not its title block.
#[test]
fn an_unfolded_sheet_lists_what_is_drawn_on_it_after_its_views() {
    let script = format!(
        "{BOX}\nsheet {{\"name\": \"Plans\"}}\nplace {{\"sheet\": \"A101\", \"view\": \"Level 1\"}}\ntext {{\"view\": \"A101\", \"text\": \"Note on the sheet\", \"at\": [20, 20]}}\ntable {{\"sheet\": \"A101\", \"at\": [20, 200], \"title\": \"Parts\", \"columns\": [\"Item\"], \"rows\": [[\"Screw\"]]}}"
    );
    let mut h = app(&script);
    h.set_size(vec2(1280.0, 1400.0));
    h.run();
    const NOTE: &str = "Text Note: Note on the sheet";
    let there = |h: &Harness<BimApp>, label: &str| h.query_all_by_label(label).count();
    assert_eq!(there(&h, NOTE), 0, "the sheet starts folded");
    scrolled_press(&mut h, "Views on A101 - Plans");
    // The table has a row among the project's tables too, as a view on a sheet has one among the views.
    assert_eq!((there(&h, NOTE), there(&h, "TextTable: Parts")), (1, 2));
    let sheet = h.state().session.model.sheets()[0];
    let drawn = bimcraft_core::browser::drawn_on(&h.state().session.model, sheet);
    assert_eq!(drawn.len(), 2, "the table and the note, not the title block");
    let top = |h: &Harness<BimApp>, label: &str| h.query_all_by_label(label).map(|n| n.rect().top()).fold(f32::INFINITY, f32::min);
    assert!(top(&h, "TextTable: Parts") < top(&h, NOTE), "tables first");
    h.get_by_label(NOTE).scroll_to_me();
    h.run();
    let at = h.get_by_label(NOTE).rect().center();
    click_at(&mut h, at);
    assert_eq!(h.state().selection, [drawn[1]], "a 2D row selects its element");
    // Folded again, a search still finds what is on it.
    scrolled_press(&mut h, "Views on A101 - Plans");
    assert_eq!(there(&h, NOTE), 0);
    type_into(&mut h, FIND, "Note on the sheet");
    assert!(browser_row_in(&h, "A101 - Plans").is_some(), "the sheet stays for what is on it");
}
