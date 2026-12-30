//! Manage > Annotation Settings > Text Types: the dialog lists the project's text types, edits the selected one (font,
//! size, weight, width factor, colour and border) with a Sample preview, and makes, copies, renames and deletes them
//! through `text_type`; a built-in standard is read-only until Duplicate Standard makes the project's copy.

use super::*;
use egui_kittest::kittest::NodeT;

fn open_text_types(h: &mut Harness<BimApp>) {
    annotation(h, "Text Types");
    assert!(h.state().text_types_dialog.is_some(), "{}", h.state().status.text);
}

#[test]
fn annotation_settings_lists_text_types_and_opens_the_dialog_with_fields_and_sample() {
    let mut h = app(BOX);
    press(&mut h, "Manage");
    press(&mut h, "Annotation Settings");
    assert!(h.query_by_label("Text Types").is_some(), "the item is in the list");
    press(&mut h, "Text Types");
    assert!(h.state().text_types_dialog.is_some());
    for name in ["2.5mm", "3.5mm", "5mm"] {
        assert!(h.query_by_label(name).is_some(), "{name} is listed");
    }
    assert!(h.query_by_label("Sample").is_some());
    assert!(h.query_by_role_and_label(Role::ComboBox, "Text Font").is_some());
    assert!(h.query_by_role_and_label(Role::SpinButton, "Text Size").is_some());
    for label in ["Bold", "Italic", "Underline", "Show Border"] {
        assert!(h.query_by_role_and_label(Role::CheckBox, label).is_some(), "no `{label}`");
    }
    let area = h.ctx.memory(|m| m.area_rect(egui::Id::unique("text-types"))).expect("the dialog is open");
    assert!(area.width() <= 812.0, "the dialog stays within its set width: {area:?}");
    key(&mut h, Key::Escape);
    assert!(h.state().text_types_dialog.is_none(), "Esc closes it");
}

#[test]
fn editing_a_text_type_changes_the_model_at_apply_and_undoes_as_one_step() {
    let script = format!("{BOX}\ntext {{\"text\": \"Note\", \"at\": [2000, 3000]}}");
    let mut h = app(&script);
    open_text_types(&mut h);
    assert_eq!(h.state().text_types_dialog.as_ref().and_then(|d| d.selected()), Some("2.5mm"));
    choose(&mut h, "Text Font", "IBM Plex Sans");
    type_role(&mut h, Role::SpinButton, "Text Size", "3");
    pick(&mut h, Role::CheckBox, "Bold");
    choose(&mut h, "Background", "Opaque");
    let before = &h.state().session.model.text_types["2.5mm"];
    assert_eq!((before.font.as_str(), before.size, before.bold), ("Arial", 2.5, false), "nothing is applied until Apply");
    assert_eq!(before.background, bimcraft_core::dims::Background::Transparent);
    let steps = h.state().session.history().len();
    press(&mut h, "Apply");
    assert!(h.state().text_types_dialog.as_ref().is_some_and(|d| d.error().is_none()), "{}", h.state().status.text);
    let after = &h.state().session.model.text_types["2.5mm"];
    assert_eq!((after.font.as_str(), after.size, after.bold), ("IBM Plex Sans", 3.0, true));
    assert_eq!(after.background, bimcraft_core::dims::Background::Opaque);
    assert_eq!(h.state().session.history().len(), steps + 1, "Apply is one undo step");
    press(&mut h, "OK");
    assert!(h.state().text_types_dialog.is_none());
    h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    h.run();
    let undone = &h.state().session.model.text_types["2.5mm"];
    assert_eq!((undone.font.as_str(), undone.size, undone.bold), ("Arial", 2.5, false));
}

#[test]
fn new_duplicate_rename_and_delete_work_and_names_are_checked() {
    let mut h = app(BOX);
    open_text_types(&mut h);
    press(&mut h, "New…");
    type_into(&mut h, "New type", "2.5");
    press(&mut h, "Create");
    assert!(h.state().session.model.text_types.contains_key("2.5"), "{}", h.state().status.text);
    assert_eq!(h.state().text_types_dialog.as_ref().and_then(|d| d.selected()), Some("2.5"));
    // A repeated name is said in the dialog and changes nothing.
    let before = h.state().session.model.text_types.clone();
    press(&mut h, "New…");
    type_into(&mut h, "New type", "2.5");
    press(&mut h, "Create");
    assert!(
        h.state().text_types_dialog.as_ref().and_then(|d| d.error()).is_some_and(|e| e.contains("already")),
        "the duplicate name is refused in the dialog"
    );
    assert_eq!(h.state().session.model.text_types, before);
    // Duplicate the selected `2.5` and rename the copy; references follow the rename.
    press(&mut h, "Duplicate…");
    type_into(&mut h, "New type", "Copy");
    press(&mut h, "Create");
    assert!(h.state().session.model.text_types.contains_key("Copy"));
    press(&mut h, "Rename…");
    type_into(&mut h, "New name", "Arial 2.5");
    press(&mut h, "Rename");
    assert!(!h.state().session.model.text_types.contains_key("Copy"));
    assert!(h.state().session.model.text_types.contains_key("Arial 2.5"));
    // Delete an unused type and choose its neighbour; Undo brings it back.
    press(&mut h, "Delete");
    assert!(!h.state().session.model.text_types.contains_key("Arial 2.5"));
    assert!(h.state().text_types_dialog.is_some(), "the dialog stays open after Delete");
    press(&mut h, "Cancel");
    h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    h.run();
    assert!(h.state().session.model.text_types.contains_key("Arial 2.5"), "Undo restores the deleted type");
}

#[test]
fn delete_refuses_a_type_used_by_a_note_and_names_it() {
    let script = format!("{BOX}\ntext {{\"text\": \"Note\", \"at\": [2000, 3000]}}");
    let mut h = app(&script);
    let note = ids(&h, "text")[0];
    open_text_types(&mut h);
    press(&mut h, "Delete");
    assert!(h.state().session.model.text_types.contains_key("2.5mm"), "the used type stays");
    assert!(
        h.state().text_types_dialog.as_ref().and_then(|d| d.error()).is_some_and(|e| e.contains(&note.to_string())),
        "the refusal names the note"
    );
}

#[test]
fn a_built_in_standard_is_read_only_and_duplicate_standard_opens_the_editor() {
    let mut h = app(BOX);
    h.state_mut().run("standard", json!({"set": "nbr"}));
    open_text_types(&mut h);
    assert!(h.query_by_label("Built-in — read-only").is_some());
    for label in ["New…", "Duplicate…", "Rename…", "Delete"] {
        assert!(h.get_by_role_and_label(Role::Button, label).accesskit_node().is_disabled(), "`{label}` is read-only");
    }
    press(&mut h, "Duplicate Standard…");
    assert!(!h.state().session.model.standard_locked(), "Duplicate Standard makes the project's standard");
    assert!(h.state().text_types_dialog.is_some(), "the dialog stays open on the copy");
    assert!(h.query_by_label("Built-in — read-only").is_none());
    assert!(!h.get_by_role_and_label(Role::Button, "New…").accesskit_node().is_disabled());
}
