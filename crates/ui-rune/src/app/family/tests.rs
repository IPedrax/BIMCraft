//! The Family Editor's handlers with no window: opening a family three ways, Save and Favorites, Load into Project with its question,
//! closing and its question, the document's own keys.

use std::path::PathBuf;

use bimcraft_core::family::Category;
use bimcraft_core::ids::Id;
use bimcraft_core::model::Element;
use rune::{Key, KeyEvent, Mods};
use serde_json::json;

use super::*;
use crate::context::Action;
use crate::family::exists::{Choice, Overwrite};
use crate::family::select::{How, Picked};

fn folder(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("rune-family-app-{}-{name}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("a folder");
    dir
}

/// The sample house, with the Favorites in a folder of the test's own.
fn app(name: &str) -> App {
    let mut app = App::sample();
    app.families.favorites = Some(folder(name).join("favorites.json"));
    app
}

/// The project with a family `Family1` loaded, and a component of it placed and selected.
fn with_family(name: &str) -> (App, Id) {
    let mut app = app(name);
    assert!(app.new_family(Category::Furniture));
    let id = app.families.active.expect("the document shown");
    assert!(app.load_family(id, true), "{:?}", app.message);
    assert!(app.families.is_empty() && app.session.model.families.contains_key("Family1"));
    let placed = app.session.execute("component", &json!({"family": "Family1", "type": "1000 x 600", "at": [0, 0]}));
    assert!(placed.is_ok(), "{placed:?}");
    let component = app
        .session
        .model
        .elements
        .iter()
        .find(|(_, e)| e.family().is_some_and(|(f, _)| f == "Family1"))
        .map(|(id, _)| *id)
        .expect("the component");
    app.select(vec![component]);
    (app, component)
}

fn key(key: Key, cmd: bool, shift: bool) -> KeyEvent {
    KeyEvent { key, mods: Mods { cmd, shift, ..Mods::default() } }
}

fn types(app: &App) -> Option<usize> {
    app.session.model.families.get("Family1").map(|f| f.types.len())
}

#[test]
fn edit_family_opens_the_family_of_what_is_selected_and_an_open_one_comes_forward() {
    let (mut app, component) = with_family("edit");
    let offered: Vec<Action> = app.menu_items().iter().flatten().map(|i| i.action).collect();
    assert!(offered.contains(&Action::EditFamily), "a component of a family offers it: {offered:?}");
    app.act(Action::EditFamily);
    let doc = app.families.active_doc().expect("the document is shown");
    assert_eq!((doc.name().as_str(), doc.original.as_deref(), doc.unsaved()), ("Family1", Some("Family1"), false));
    app.show_project();
    assert!(app.families.active.is_none());
    app.select(vec![component]);
    app.act(Action::EditFamily);
    assert_eq!(app.families.docs().len(), 1, "one document for one family");
    assert!(app.families.active.is_some());
    // What is not a family's does not offer it.
    let wall = app.session.model.elements.iter().find(|(_, e)| matches!(e, Element::Wall(_))).map(|(id, _)| *id).expect("a wall");
    app.show_project();
    app.select(vec![wall]);
    assert!(!app.menu_items().iter().flatten().any(|i| i.action == Action::EditFamily));
    assert!(!app.edit_selected_family(), "and asking anyway opens nothing");
    assert_eq!(app.families.docs().len(), 1);
}

#[test]
fn new_family_opens_a_blank_one_and_the_next_takes_the_next_name() {
    let mut app = app("new");
    assert!(app.new_family(Category::Door) && app.new_family(Category::Furniture));
    let names: Vec<String> = app.families.docs().iter().map(|d| d.name()).collect();
    assert_eq!(names, ["Family1", "Family2"]);
    assert!(app.message.is_none() && app.families.active_doc().is_some_and(|d| d.name() == "Family2"));
    // The Start dialog closes when a document opens from it.
    app.open_start();
    assert!(app.dialogs.start.is_some());
    app.start_categories(true);
    assert!(app.dialogs.start.as_ref().is_some_and(|d| d.categories));
    assert!(app.start_new_family(Category::Window));
    assert!(app.dialogs.start.is_none() && app.families.docs().len() == 3);
}

#[test]
fn open_family_brings_an_open_file_forward_and_says_why_a_file_is_not_a_family() {
    let dir = folder("open");
    let mut app = app("open");
    assert!(app.new_family(Category::Furniture));
    let id = app.families.active.expect("a document");
    let path = dir.join("Table.bimf");
    assert!(app.save_family_to(id, path.clone()), "{:?}", app.message);
    app.show_project();
    assert!(app.open_family_file(&path));
    assert_eq!((app.families.docs().len(), app.families.active), (1, Some(id)), "the file is open already");
    // Another file: opened as a document of its own, the project untouched.
    let before = app.session.model.families.len();
    let other = dir.join("Other.bimf");
    std::fs::copy(&path, &other).expect("a copy");
    assert!(app.open_family_file(&other) && app.families.docs().len() == 2);
    assert_eq!(app.session.model.families.len(), before);
    // What is not a family says so in the status bar and opens nothing.
    let junk = dir.join("junk.bimf");
    std::fs::write(&junk, "not a family").expect("a file");
    assert!(!app.open_family_file(&junk) && app.message.is_some() && app.families.docs().len() == 2);
    app.message = None;
    assert!(!app.open_family_file(&dir.join("missing.bimf")) && app.message.is_some());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_family_the_project_has_not_goes_straight_in_and_load_and_close_closes() {
    let mut app = app("load");
    assert!(app.new_family(Category::Furniture));
    let id = app.families.active.expect("a document");
    assert!(app.load_family(id, false), "{:?}", app.message);
    assert!(app.families.asking.is_none() && app.session.model.families.contains_key("Family1"));
    assert!(!app.families.get(id).expect("still open").unsaved(), "loaded counts as saved");
    // The project's own family, opened again and loaded unchanged: nothing is asked and nothing changes.
    assert!(app.edit_family("Family1"));
    let again = app.families.active.expect("a document");
    assert!(app.load_family(again, true));
    assert!(app.families.asking.is_none() && app.families.docs().len() == 1, "only the document that was not closed is left");
    assert!(app.families.get(again).is_none());
}

#[test]
fn a_load_over_a_family_defined_otherwise_asks_and_the_answer_decides() {
    let (mut app, _) = with_family("exists");
    assert!(app.edit_family("Family1"));
    let id = app.families.active.expect("a document");
    app.families.get_mut(id).expect("open").edit(json!({"types": {"1200 x 600": {"Width": 1200.0}}})).expect("a type added");
    assert!(app.families.get(id).expect("open").unsaved());
    assert!(app.load_family(id, false));
    assert_eq!(app.families.asking.as_ref().map(|a| a.name.as_str()), Some("Family1"));
    assert_eq!(types(&app), Some(1), "nothing went in before the answer");
    // Cancel keeps the project's family as it is, and the document open and changed.
    assert!(!app.answer_exists(None));
    assert!(app.families.asking.is_none() && types(&app) == Some(1) && app.families.get(id).expect("open").unsaved());
    // Overwrite takes the draft's.
    assert!(app.load_family(id, true));
    assert!(app.answer_exists(Some(Overwrite::Version)), "{:?}", app.message);
    assert_eq!(types(&app), Some(2));
    assert!(app.families.is_empty(), "Load into Project and Close closed it once it went in");
}

#[test]
fn an_answer_that_comes_after_the_document_closed_loads_nothing() {
    let (mut app, _) = with_family("gone");
    assert!(app.edit_family("Family1"));
    let id = app.families.active.expect("a document");
    app.families.get_mut(id).expect("open").edit(json!({"types": {"1200 x 600": {"Width": 1200.0}}})).expect("a type added");
    assert!(app.load_family(id, false));
    app.families.asking = app.families.asking.take().map(|a| crate::family::exists::Asking { doc: crate::family::DocId(99), ..a });
    assert!(!app.answer_exists(Some(Overwrite::Version)));
    assert!(app.message.is_some() && types(&app) == Some(1));
}

#[test]
fn closing_a_changed_document_asks_and_each_answer_does_its_own() {
    let mut app = app("close");
    assert!(app.new_family(Category::Furniture));
    let id = app.families.active.expect("a document");
    assert!(app.close_family(id) && app.families.is_empty(), "nothing changed, nothing asked");
    assert!(app.new_family(Category::Furniture));
    let id = app.families.active.expect("a document");
    app.families.get_mut(id).expect("open").edit(json!({"rename": "Stool"})).expect("a rename");
    assert!(app.close_family(id));
    assert_eq!((app.families.closing, app.families.docs().len()), (Some(id), 1), "it asks, and the document stays");
    assert!(app.answer_close(Choice::Cancel) && app.families.closing.is_none() && app.families.docs().len() == 1);
    assert!(app.close_family(id) && app.answer_close(Choice::Discard));
    assert!(app.families.is_empty() && !app.session.model.families.contains_key("Stool"));
    // Load into Project and Close puts it in the project and closes it.
    assert!(app.new_family(Category::Furniture));
    let id = app.families.active.expect("a document");
    app.families.get_mut(id).expect("open").edit(json!({"rename": "Stool"})).expect("a rename");
    assert!(app.close_family(id) && app.answer_close(Choice::Load));
    assert!(app.families.is_empty() && app.session.model.families.contains_key("Stool"), "{:?}", app.message);
    assert!(!app.close_family(id), "a document that is gone cannot be closed");
}

#[test]
fn save_goes_to_the_documents_file_and_favorites_to_the_favorites_file() {
    let dir = folder("save");
    let mut app = app("save");
    assert!(app.new_family(Category::Furniture));
    let id = app.families.active.expect("a document");
    assert!(!app.family_has_file(id) && !app.save_family(id), "no file yet: Save asks where");
    let path = dir.join("Table.bimf");
    assert!(app.save_family_to(id, path.clone()) && app.family_has_file(id), "{:?}", app.message);
    app.families.get_mut(id).expect("open").edit(json!({"rename": "Table"})).expect("a rename");
    assert!(app.families.get(id).expect("open").unsaved());
    assert!(app.save_family(id) && !app.families.get(id).expect("open").unsaved());
    assert!(app.add_family_to_favorites(id), "{:?}", app.message);
    assert!(app.families.favorites.as_ref().is_some_and(|f| f.is_file()));
    assert!(!app.save_family_to(crate::family::DocId(99), dir.join("x.bimf")), "a document that is not open is not saved");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_documents_keys_are_its_own_and_the_projects_history_is_not_touched() {
    let mut app = app("keys");
    assert!(app.new_family(Category::Door));
    let id = app.families.active.expect("a document");
    let project_before = std::sync::Arc::clone(&app.session.model);
    app.families.get_mut(id).expect("open").edit(json!({"rename": "Gate"})).expect("a rename");
    assert!(app.family_key(&key(Key::Command('z'), true, false)));
    assert_eq!(app.families.get(id).map(|d| d.name()).as_deref(), Some("Family1"));
    assert!(app.family_key(&key(Key::Command('z'), true, true)));
    assert_eq!(app.families.get(id).map(|d| d.name()).as_deref(), Some("Gate"));
    app.family_undo();
    assert!(app.family_key(&key(Key::Command('y'), true, false)));
    assert_eq!(app.families.get(id).map(|d| d.name()).as_deref(), Some("Gate"));
    assert!(std::sync::Arc::ptr_eq(&project_before, &app.session.model), "the project was not touched");
    // Delete takes the selected form, Escape lets go of a selection and then falls through.
    app.families.get_mut(id).expect("open").selection.apply(&[Picked::Form(0)], How::Replace);
    assert!(app.family_key(&key(Key::Delete, false, false)));
    assert_eq!(app.families.get(id).and_then(|d| d.family()).map(|f| f.forms.len()), Some(2));
    app.families.get_mut(id).expect("open").selection.apply(&[Picked::Form(1)], How::Replace);
    assert!(app.family_key(&key(Key::Escape, false, false)) && app.families.get(id).is_some_and(|d| d.selection.is_empty()));
    assert!(!app.family_key(&key(Key::Escape, false, false)), "nothing selected: Escape is not taken");
    assert!(!app.family_key(&key(Key::Text("-".into()), false, false)), "a key that is no shortcut's is not taken");
    // A letter that begins a shortcut waits for the next, and Escape drops it before it lets go of anything.
    assert!(app.family_key(&key(Key::Text("x".into()), false, false)) && app.family_key(&key(Key::Escape, false, false)));
    assert!(!app.family_key(&key(Key::Escape, false, false)));
}

#[test]
fn with_a_question_open_the_keys_are_its_and_escape_says_no() {
    let (mut app, _) = with_family("question");
    assert!(app.edit_family("Family1"));
    let id = app.families.active.expect("a document");
    app.families.get_mut(id).expect("open").edit(json!({"types": {"1200 x 600": {"Width": 1200.0}}})).expect("a type added");
    assert!(app.load_family(id, false) && app.families.asking.is_some());
    assert!(app.family_key(&key(Key::Command('z'), true, false)), "the key is swallowed");
    assert!(app.families.get(id).is_some_and(|d| d.unsaved()), "and does nothing to the document");
    assert!(app.family_key(&key(Key::Escape, false, false)) && app.families.asking.is_none());
    assert!(app.close_family(id) && app.families.closing.is_some());
    assert!(app.family_key(&key(Key::Escape, false, false)) && app.families.closing.is_none() && app.families.docs().len() == 1);
}
