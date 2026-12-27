use super::*;
use crate::views::Group;
use serde_json::json;

fn group<'a>(app: &'a App, label: &str) -> &'a Group {
    app.views.groups.iter().find(|g| g.label == label).expect("a group")
}

fn open_menu_over(app: &mut App, target: Target) {
    app.open_browser_menu(target, 40.0, 50.0);
    assert!(app.views.menu.is_some());
}

#[test]
fn a_press_on_a_view_opens_it_and_with_ctrl_or_shift_picks_views_together_and_opens_none() {
    let mut app = App::sample();
    let kinds: Vec<ViewKind> = group(&app, "Sheets (all)").entries.iter().map(|e| e.kind).collect();
    app.press_row(&Pick::Open, kinds[0], false, false);
    assert_eq!((app.view, app.views.picked.clone()), (kinds[0], vec![kinds[0]]));
    app.press_row(&Pick::Open, kinds[2], false, true);
    assert_eq!(app.view, kinds[0], "Ctrl picks and does not open");
    assert_eq!(app.views.picked, [kinds[0], kinds[2]]);
    app.press_row(&Pick::Open, kinds[1], true, false);
    assert_eq!(app.view, kinds[0]);
    assert!(app.views.picked.contains(&kinds[1]), "Shift picks the run from the last one picked: {:?}", app.views.picked);
    app.press_row(&Pick::Open, kinds[1], false, false);
    assert_eq!((app.view, app.views.picked.clone()), (kinds[1], vec![kinds[1]]), "a plain press picks it alone");
}

#[test]
fn the_search_and_the_tab_decide_the_views_a_shift_run_goes_over() {
    let mut app = App::sample();
    app.set_browser_tab(Tab::Sheets);
    app.views_find = rune::TextEdit::new("a10");
    assert_eq!(app.views_find_text(), "a10");
    let order = app.views.order(app.views_find_text());
    assert_eq!(order.len(), 3);
    app.press_row(&Pick::Open, order[0], false, false);
    app.press_row(&Pick::Open, order[2], true, false);
    assert_eq!(app.views.picked, order, "the run is of the sheets the search shows");
}

#[test]
fn a_press_on_a_type_opens_its_type_properties_and_one_on_a_link_selects_it() {
    let mut app = App::sample();
    let (pick, label) = group(&app, "Families")
        .entries
        .iter()
        .find(|e| e.label.starts_with("Wall: "))
        .map(|e| (e.pick.clone(), e.label.clone()))
        .expect("a wall type");
    app.press_row(&pick, ViewKind::Nothing, false, false);
    let open = app.dialogs.types.as_ref().map(|d| d.key.clone());
    assert!(matches!(&pick, Pick::Type(c, n) if open.as_ref().is_some_and(|k| &k.category == c && &k.name == n)), "{label}: {open:?}");
    app.close_dialogs();
    let level = app.level.expect("a level");
    app.press_row(&Pick::Select(level), ViewKind::Nothing, false, false);
    assert_eq!(app.selection, [level]);
}

#[test]
fn the_menu_over_a_plan_duplicates_it_three_ways_and_the_new_view_opens() {
    let mut app = App::sample();
    let level = app.level.expect("a level");
    open_menu_over(&mut app, Target::View(ViewKind::Plan(level)));
    let items = app.browser_menu_items();
    let actions: Vec<Action> = items.iter().flatten().map(|i| i.action).collect();
    for a in [
        Action::Duplicate,
        Action::DuplicateDetailing,
        Action::DuplicateDependent,
        Action::CreatePrintSet,
        Action::ExpandAll,
        Action::CollapseAll,
    ] {
        assert!(actions.contains(&a), "{a:?}");
    }
    assert!(!actions.contains(&Action::DeleteView), "a level's own plan is not deleted");
    app.act(Action::Duplicate);
    assert!(app.views.menu.is_none() && app.message.is_none(), "{:?}", app.message);
    let ViewKind::Plan(copy) = app.view else { panic!("the copy opened: {:?}", app.view) };
    assert_ne!(copy, level);
    assert_eq!(app.level, Some(level), "it stands on the same level");
    assert!(group(&app, "Floor Plans").entries.iter().any(|e| e.kind == app.view));

    open_menu_over(&mut app, Target::View(ViewKind::Plan(copy)));
    assert!(app.browser_menu_items().iter().flatten().any(|i| i.action == Action::DeleteView), "a plan view can be deleted");
    app.act(Action::DeleteView);
    assert_eq!(app.view, ViewKind::Plan(level), "the view that went falls back to its level's plan");
    assert!(app.session.model.elements.get(copy).is_none());
    assert!(app.undo());
    assert!(app.session.model.elements.get(copy).is_some());
}

#[test]
fn a_print_set_holds_the_views_picked_together_or_the_one_clicked_and_names_itself() {
    let mut app = App::sample();
    let sheets: Vec<ViewKind> = group(&app, "Sheets (all)").entries.iter().map(|e| e.kind).collect();
    app.press_row(&Pick::Open, sheets[0], false, false);
    app.press_row(&Pick::Open, sheets[1], false, true);
    open_menu_over(&mut app, Target::View(sheets[0]));
    app.act(Action::CreatePrintSet);
    let set = app.session.model.print_sets.get("Print Set 1").expect("a print set");
    assert_eq!(set.views.len(), 2, "the two picked");
    open_menu_over(&mut app, Target::View(sheets[2]));
    app.act(Action::CreatePrintSet);
    assert_eq!(app.session.model.print_sets.get("Print Set 2").map(|s| s.views.len()), Some(1), "a click outside the picked is the one");
    let level = app.levels[0].0;
    open_menu_over(&mut app, Target::View(ViewKind::Ceiling(level)));
    assert!(
        app.browser_menu_items().iter().flatten().any(|i| i.action == Action::CreatePrintSet && !i.enabled),
        "a ceiling plan cannot yet"
    );
    app.act(Action::CreatePrintSet);
    assert_eq!(app.message.as_deref(), Some("None of these can be printed yet."));
}

#[test]
fn the_menu_over_a_type_a_link_or_a_group_offers_what_each_is_for() {
    let mut app = App::sample();
    let (category, name) = match group(&app, "Families").entries.iter().find_map(|e| match &e.pick {
        Pick::Type(c, n) => Some((c.clone(), n.clone())),
        _ => None,
    }) {
        Some(t) => t,
        None => panic!("a type"),
    };
    open_menu_over(&mut app, Target::Type(category.clone(), name.clone()));
    let actions: Vec<Action> = app.browser_menu_items().iter().flatten().map(|i| i.action).collect();
    assert!(actions.contains(&Action::EditType) && actions.contains(&Action::DeleteType) && actions.contains(&Action::ExpandAll));
    app.act(Action::EditType);
    assert!(app.dialogs.types.is_some() && app.views.menu.is_none());
    app.close_dialogs();
    // A type that a wall of the house uses is refused, and nothing changes.
    open_menu_over(&mut app, Target::Type("wall".into(), "Exterior - 300mm".into()));
    app.act(Action::DeleteType);
    assert!(app.message.is_some(), "the project refuses while an element uses it");
    assert!(app.session.model.elements.values().any(|e| e.category() == "wall"));

    open_menu_over(&mut app, Target::Link(100000));
    let link: Vec<Action> = app.browser_menu_items().iter().flatten().map(|i| i.action).collect();
    assert!(link.contains(&Action::ReloadLink) && link.contains(&Action::RemoveLink));
    app.close_browser_menu();
    assert!(app.views.menu.is_none() && app.browser_menu_items().is_empty());

    open_menu_over(&mut app, Target::Group("Floor Plans"));
    let group_items: Vec<Action> = app.browser_menu_items().iter().flatten().map(|i| i.action).collect();
    assert_eq!(group_items, [Action::ExpandAll, Action::CollapseAll]);
    app.act(Action::CollapseAll);
    assert!(app.views.groups.iter().all(|g| app.views.folded.contains(g.label)));
    open_menu_over(&mut app, Target::Group("Floor Plans"));
    app.act(Action::ExpandAll);
    assert!(app.views.folded.is_empty());
}

#[test]
fn a_menu_at_a_place_that_is_no_number_opens_nothing_and_an_item_with_no_menu_does_nothing() {
    let mut app = App::sample();
    let revision = app.revision;
    app.open_browser_menu(Target::Group("Floor Plans"), f32::NAN, 1.0);
    app.open_browser_menu(Target::Group("Floor Plans"), 1.0, f32::INFINITY);
    assert!(app.views.menu.is_none());
    app.act(Action::Duplicate);
    app.act(Action::DeleteView);
    app.act(Action::RemoveLink);
    assert_eq!((app.revision, app.session.model.elements.len()), (revision, App::sample().session.model.elements.len()));
    // The plan's menu and the browser's are one at a time.
    app.open_menu(5.0, 5.0);
    app.open_browser_menu(Target::Group("Floor Plans"), 5.0, 5.0);
    assert!(app.tooling.menu.is_none() && app.views.menu.is_some());
}

#[test]
fn the_cursor_walks_the_visible_rows_and_enter_opens_the_cursor_row() {
    let mut app = App::sample();
    app.set_browser_tab(Tab::Sheets);
    let sheets: Vec<Entry> = group(&app, "Sheets (all)").entries.clone();
    assert!(sheets.len() >= 3, "the sample hangs several sheets");
    app.browser_set_focus(true);
    let before = app.view;
    let mut tx = Tx::default();
    let press = |app: &mut App, tx: &mut Tx, key: Key| app.browser_key(&KeyEvent { key, mods: Mods::default() }, tx);
    assert!(press(&mut app, &mut tx, Key::Down));
    assert_eq!(app.views.cursor.as_deref(), Some(sheets[0].key.as_str()));
    assert_eq!(app.views.picked, vec![sheets[0].kind]);
    assert_eq!(app.view, before, "moving the cursor opens nothing");
    assert!(press(&mut app, &mut tx, Key::Down));
    assert_eq!(app.views.cursor.as_deref(), Some(sheets[1].key.as_str()));
    assert!(press(&mut app, &mut tx, Key::End));
    assert_eq!(app.views.cursor.as_deref(), Some(sheets.last().expect("a sheet").key.as_str()));
    assert!(press(&mut app, &mut tx, Key::Home));
    assert_eq!(app.views.cursor.as_deref(), Some(sheets[0].key.as_str()));
    assert!(press(&mut app, &mut tx, Key::Enter));
    assert_eq!(app.view, sheets[0].kind, "Enter opens what the cursor is on");
}

#[test]
fn rows_hidden_by_the_tab_search_or_fold_are_skipped_by_the_cursor() {
    let mut app = App::sample();
    app.set_browser_tab(Tab::All);
    app.browser_set_focus(true);
    let mut tx = Tx::default();
    let press = |app: &mut App, tx: &mut Tx, key: Key| app.browser_key(&KeyEvent { key, mods: Mods::default() }, tx);
    assert!(press(&mut app, &mut tx, Key::End));
    assert!(app.views.cursor.is_some());
    let families = group(&app, "Families").entries[0].key.clone();
    assert_ne!(app.views.cursor.as_deref(), Some(families.as_str()), "the folded Families group is skipped");
    // The Sheets tab lists only sheets.
    app.set_browser_tab(Tab::Sheets);
    assert!(press(&mut app, &mut tx, Key::Home));
    let sheet = app.views.cursor.clone().expect("a sheet row");
    let row = app.views.visible_rows("").into_iter().find(|e| e.key == sheet).expect("the visible sheet");
    assert!(matches!(row.kind, ViewKind::Sheet(_)));
    // A search opens a folded group it finds a row in, and shows only the rows that match.
    app.set_browser_tab(Tab::All);
    let family_label = group(&app, "Families").entries[0].label.clone();
    app.views_find = rune::TextEdit::new(family_label);
    let shown = app.views.visible_rows(app.views_find_text());
    assert!(shown.iter().any(|e| e.key == families), "the search opens Families for its matching row");
    assert!(press(&mut app, &mut tx, Key::Down));
    assert!(app.views.cursor.is_some());
}

#[test]
fn enter_on_a_type_row_opens_its_type_properties() {
    let mut app = App::sample();
    app.views_find = rune::TextEdit::new("wall");
    let entry = app
        .views
        .visible_rows(app.views_find_text())
        .into_iter()
        .find(|e| matches!(e.pick, Pick::Type(..)))
        .expect("a wall type is listed by the search");
    let Pick::Type(category, name) = entry.pick.clone() else { panic!("a type") };
    app.browser_click(&entry.key);
    let mut tx = Tx::default();
    assert!(app.browser_key(&KeyEvent { key: Key::Enter, mods: Mods::default() }, &mut tx));
    let open = app.dialogs.types.as_ref().map(|d| d.key.clone());
    assert!(
        open.as_ref().is_some_and(|k| k.category == category && k.name == name),
        "Type Properties opened for {category}: {name}: {open:?}"
    );
}

#[test]
fn a_manual_tool_keeps_enter_instead_of_the_browser() {
    let mut app = App::sample();
    app.set_browser_tab(Tab::Sheets);
    let sheet = group(&app, "Sheets (all)").entries[1].clone();
    app.browser_click(&sheet.key);
    app.browser_set_focus(true);
    app.set_tool("wall");
    let before = app.view;
    let mut tx = Tx::default();
    assert!(!app.browser_key(&KeyEvent { key: Key::Enter, mods: Mods::default() }, &mut tx), "the tool's Enter goes on");
    assert_eq!(app.view, before);
    assert_eq!(app.tool, Some("wall"));
}

#[test]
fn a_nested_sheet_row_opens_its_view_or_selects_its_element_and_the_sheet_stays_open() {
    let mut app = App::sample();
    let sheet =
        app.session.model.sheets().into_iter().find(|id| app.session.model.sheet(*id).is_some_and(|s| s.number == "A101")).expect("A101");
    let kind = ViewKind::Sheet(sheet);
    app.session.execute("text", &json!({"view": "A101", "text": "A note", "at": [20, 20]})).expect("a note");
    app.views.rebuild(&app.session.model, ViewKind::Nothing);
    app.views.toggle_sheet(kind);
    let children = group(&app, "Sheets (all)").entries.iter().find(|e| e.kind == kind).expect("the sheet's row").children.clone();
    let view = children.iter().find(|c| c.pick == Pick::Open && matches!(c.kind, ViewKind::Plan(_))).expect("a view on the sheet");
    app.press_row(&view.pick, view.kind, false, false);
    assert_eq!(app.view, view.kind, "the nested row opens its view");
    assert!(app.views.sheet_expanded(kind), "and leaves the sheet as it was");

    let element = children.iter().find(|c| matches!(c.pick, Pick::Select(_))).expect("a 2D element on the sheet");
    let id = match &element.pick {
        Pick::Select(id) => *id,
        _ => panic!("a Select row"),
    };
    app.press_row(&element.pick, element.kind, false, false);
    assert_eq!(app.selection, [id], "a 2D row selects its element");
    assert_eq!(app.view, view.kind, "and opens nothing");
    assert!(app.views.sheet_expanded(kind));
}
