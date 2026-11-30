//! PyAddins' ribbon tab with no window: the window's own buttons, a button for each the folder keeps, and what pressing one opens.

use std::path::PathBuf;

use bimcraft_pyaddins::{Button, Store};
use serde_json::Map;

use super::*;

const COUNTER: &str = "import bimcraft as bc\n\n\ndef main(count: int = 2):\n    \"\"\"Prints what it was given.\"\"\"\n    print(\"count\", count)\n    return \"done\"\n";

fn folder(name: &str) -> (PathBuf, Store) {
    let dir = std::env::temp_dir().join(format!("bimcraft-rune-pyaddins-app-{}-{name}", std::process::id()));
    let store = Store::new(&dir);
    assert!(store.save("Counter", COUNTER).is_ok(), "a script");
    (dir, store)
}

fn button(label: &str, panel: &str) -> Button {
    Button { label: label.into(), script: "Counter".into(), panel: panel.into(), tip: String::new(), inputs: Map::new() }
}

/// The PyAddins tab: after the tabs of actions, before the plugins'.
fn tab(app: &App) -> &bimcraft_plugin::RibbonTab {
    app.plugin_tabs.iter().find(|t| t.name.as_deref() == Some("PyAddins")).expect("the PyAddins tab")
}

fn ids(app: &App, panel: usize) -> Vec<String> {
    tab(app).panels[panel].commands.iter().map(|c| c.id.clone()).collect()
}

#[test]
fn the_pyaddins_tab_has_its_own_buttons_and_one_for_each_button_the_folder_keeps_and_reload_reads_them_again() {
    let (dir, store) = folder("tab");
    let mut app = App::sample();
    assert_eq!(tab(&app).panels.len(), 1, "the PyAddins tab is there with no folder and no plugin");
    app.use_pyaddins(Some(store.clone()));
    assert_eq!(ids(&app, 0), ["pyaddin:player", "pyaddin:python", "pyaddin:new"]);
    assert_eq!(tab(&app).panels.len(), 1, "the folder keeps no button yet");
    assert!(store.set_button(button("Count", "Mine")).is_ok() && store.set_button(button("Count again", "Mine")).is_ok());
    assert!(store.set_button(button("Other", "PyAddins")).is_ok());
    let rev = app.plugin_rev;
    app.reload_pyaddin_buttons();
    assert!(app.plugin_rev > rev, "the ribbon is made again");
    let names: Vec<&str> = tab(&app).panels.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(names, ["Scripts", "Mine", "PyAddins"], "the panels in the order they first come: {names:?}");
    assert_eq!(ids(&app, 1), ["pyaddin:run:Count", "pyaddin:run:Count again"]);
    app.use_pyaddins(None);
    assert_eq!(tab(&app).panels.len(), 1, "no folder, no buttons");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_buttons_open_the_player_on_the_page_they_name_and_a_script_button_opens_it_running_or_says_why_not() {
    let (dir, store) = folder("press");
    assert!(store.set_button(button("Count", "Mine")).is_ok());
    let mut app = App::sample();
    app.use_pyaddins(Some(store.clone()));
    let page = |app: &App| app.dialogs.discipline.as_ref().and_then(|o| o.dialog.sections().first().map(|s| s.title.clone()));
    assert!(app.press_plugin_button("pyaddin:new", "New Script"));
    assert_eq!(page(&app).as_deref(), Some("New Script"), "New Script opens on its page");
    assert!(app.press_plugin_button("pyaddin:python", "Python"));
    assert_eq!(page(&app).as_deref(), Some("Python"), "Python opens on the settings");
    assert!(app.press_plugin_button("pyaddin:player", "Player"));
    assert_eq!(app.dialogs.discipline.as_ref().map(|o| o.dialog.title()).as_deref(), Some("PyAddins"));
    assert!(app.dialogs.discipline.as_ref().is_some_and(|o| !o.dialog.busy()), "the Player alone runs nothing");

    // A script button: the Player opens with the script chosen and, where a Python is found, running.
    assert!(app.press_plugin_button("pyaddin:run:Count", "Count"));
    let open = app.dialogs.discipline.as_ref().expect("the Player");
    assert!(open.dialog.busy() || open.dialog.error().is_some(), "it runs, or the dialog says why not: {:?}", open.dialog.error());
    assert!(!app.press_plugin_button("pyaddin:run:Nope", "Nope") && app.message.as_deref().is_some_and(|m| m.contains("Nope")));
    assert!(!app.press_plugin_button("pyaddin:what", "?"), "an id that names nothing does nothing");
    app.dialogs.discipline = None;
    let _ = std::fs::remove_dir_all(dir);
}
