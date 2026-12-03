//! The family dialogs through `App`, with no window: opened on the document shown, the keys that are theirs while one is open, what a press
//! does to the draft and never to the project, and the type Family Types picks being the one the views preview.

use rune::{Key, KeyEvent, Mods};
use serde_json::json;

use super::*;
use crate::family::dialogs::Kind;

const CABINET: &str = r#"{"name": "Cabinet", "category": "generic", "parameters": [{"name": "Width", "value": 1000}, {"name": "Depth", "value": 600}], "types": {"A": {}, "B": {"Width": 600}}, "forms": [{"profile": [[0, 0], ["Width", 0], ["Width", "Depth"], [0, "Depth"]], "to": 500}]}"#;

fn cabinet() -> App {
    let mut app = App::sample();
    let definition: Value = serde_json::from_str(CABINET).expect("JSON");
    let loaded = app.session.execute("family", &definition);
    assert!(loaded.is_ok(), "{loaded:?}");
    assert!(app.edit_family("Cabinet"), "{:?}", app.message);
    app
}

fn key(key: Key) -> KeyEvent {
    KeyEvent { key, mods: Mods::default() }
}

#[test]
fn the_dialogs_keys_are_its_own_and_escape_says_no() {
    let mut app = cabinet();
    assert!(!app.family_dialog_open());
    assert!(app.open_family_dialog(Kind::Types) && app.family_dialog_open());
    // The document's Delete and Ctrl+Z are not the dialog's: the box with the focus takes what it is typed.
    assert!(!app.family_key(&key(Key::Delete)), "a key goes on to the box that has the focus");
    assert!(!app.family_key(&key(Key::Command('z'))));
    assert!(app.family_dialog_open());
    assert!(app.family_key(&key(Key::Escape)), "Escape is taken");
    assert!(!app.family_dialog_open(), "and closes it");
    // With none open the document's keys are the document's again.
    assert!(app.family_key(&key(Key::Delete)), "Delete is the document's");
}

#[test]
fn escape_inside_a_page_goes_back_to_the_table_not_out_of_the_dialog() {
    let mut app = cabinet();
    app.open_family_dialog(Kind::Types);
    assert!(app.family_dialog_press("new_type", 0));
    assert!(app.family_key(&key(Key::Escape)));
    assert!(app.family_dialog_open(), "the Name page closed, the table is back");
    assert!(app.family_key(&key(Key::Escape)));
    assert!(!app.family_dialog_open());
}

#[test]
fn a_press_changes_the_draft_and_never_the_project() {
    let mut app = cabinet();
    let project = app.session.model.families.get("Cabinet").cloned();
    let before = std::sync::Arc::clone(&app.session.model);
    app.open_family_dialog(Kind::Category);
    let i = (0..8).find(|i| app.family_dialog_edit(*i).text == "Cabinet").expect("the name box");
    app.family_dialog_edit(i).replace_text("Chest".to_string());
    assert!(!app.family_dialog_press("ok", 0), "{:?}", app.message);
    assert_eq!(app.families.active_doc().map(|d| d.name()).as_deref(), Some("Chest"));
    assert!(std::sync::Arc::ptr_eq(&before, &app.session.model), "the project's model is the one it was");
    assert_eq!(app.session.model.families.get("Cabinet").cloned(), project);
    assert!(app.family_undo(), "the dialog's step is the document's own");
    assert_eq!(app.families.active_doc().map(|d| d.name()).as_deref(), Some("Cabinet"));
}

#[test]
fn the_type_family_types_picks_is_the_one_the_views_preview() {
    let mut app = cabinet();
    assert_eq!(app.families.active_doc().map(|d| d.preview_type()).as_deref(), Some("A"));
    app.open_family_dialog(Kind::Types);
    app.family_dialog_choose(0, 1);
    assert_eq!(app.families.active_doc().and_then(|d| d.views.type_name.clone()).as_deref(), Some("B"));
    assert_eq!(app.families.active_doc().map(|d| d.preview_type()).as_deref(), Some("B"));
    // Opened again, it starts on the type previewed.
    app.family_dialog_press("cancel", 0);
    app.open_family_dialog(Kind::Types);
    let on = app.families.active_doc().and_then(|d| d.dialogs.open.as_ref()).and_then(|o| o.dialog.choice(0)).and_then(|c| c.current);
    assert_eq!(on, Some(1));
}

#[test]
fn a_dialog_goes_with_its_document_and_a_stale_press_does_nothing() {
    let mut app = cabinet();
    let id = app.families.active.expect("the document");
    app.open_family_dialog(Kind::Types);
    assert!(app.family_dialog_open());
    app.families.remove(id);
    assert!(!app.family_dialog_open() && !app.family_dialog_press("ok", 0));
    app.family_dialog_choose(0, 0);
    assert_eq!(app.family_dialog_edit(0).text, "", "a stale handler's box is nobody's");
    // No document, no dialog to open.
    assert!(!app.open_family_dialog(Kind::Category));
}

#[test]
fn a_refused_command_leaves_the_dialog_open_with_the_cores_words_and_the_draft_as_it_was() {
    let mut app = cabinet();
    let was = app.families.active_doc().and_then(|d| d.family().cloned());
    app.open_family_dialog(Kind::Types);
    let host_refusal = {
        let id = app.families.active.expect("the document");
        let mut host = DocHost { app: &mut app, doc: id };
        host.execute("family", &json!({"parameter": {"name": "  "}}))
    };
    assert!(host_refusal.is_err(), "a parameter with no name is refused");
    assert_eq!(app.families.active_doc().and_then(|d| d.family().cloned()), was);
    assert!(app.family_dialog_open(), "and the dialog is still there");
}
