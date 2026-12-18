//! An annotation family's text types in its document, set up as the project's text is: a text or a label placed in the
//! type new texts take, its Type Selector and Edit Type, which opens Text Type Properties on the family's own types (Duplicate,
//! Rename, OK), the type's size its height, and the text's own rows (where it stands, what it says, its Rotation). A family
//! opened takes in the project's types its texts name, and Load into Project carries its types with it, never into the
//! project's.
use super::family_views::{click_family, editor, open};
use super::*;
use crate::editor::text_types::{named, own};
use bimcraft_core::family::Category;
use egui_kittest::kittest::NodeT;

/// A project with a Generic Annotation family `Tag` whose one text is lettered in the project's text type `Note` and has
/// none of its own, as a family made before families had text types; open in its document.
const TAG: &str = r#"text_type {"name": "Note", "size": 4, "font": "Arial"}
family {"name": "Tag", "category": "annotation", "types": {"Standard": {}}, "symbols": [{"text": {"at": [0, 0], "height": 2.5, "value": "A", "text_type": "Note"}}]}"#;

fn tag() -> Harness<'static, BimApp> {
    let (mut h, _) = open(TAG, "Tag");
    h.state_mut().active_family_mut().unwrap().select_symbol(0);
    h.run();
    h
}

/// The text a family document's Text tool placed at `p`, in a new Generic Annotation family.
fn placed(p: [f64; 3]) -> Harness<'static, BimApp> {
    let mut h = app("");
    h.set_size(vec2(1600., 1000.));
    h.state_mut().new_family(Category::Annotation);
    h.run();
    press(&mut h, "Annotate");
    h.get_all_by_label("Text").find(|n| n.accesskit_node().role() == Role::Button).unwrap().click();
    h.run();
    click_family(&mut h, p);
    h
}

#[test]
fn a_text_placed_in_a_new_annotation_family_is_in_the_projects_text_type_taken_as_the_familys_own() {
    let mut h = placed([20.0, 10.0, 0.0]);
    let default = h.state().note_type();
    let ed = editor(&h);
    assert_eq!(named(ed), vec![default.clone()], "the text is in the type new texts take");
    assert!(own(ed).contains_key(&default), "the family has it as its own: {:?}", own(ed).keys());
    // Its Properties, as a note's: the Type Selector and Edit Type over it; where it stands, what it says and its Rotation are
    // its own, and its height is its type's.
    assert!(h.query_by_label("Type Selector").is_some());
    assert!(h.query_by_label("Edit Type").is_some());
    assert!(h.query_by_label("Symbol Rotation 1").is_some());
    assert!(h.query_by_label("Symbol Radius 1").is_none(), "no Height of its own: its type sizes it");
    type_into(&mut h, "Symbol Rotation 1", "30");
    h.get_by_label("Type Selector").focus();
    h.run();
    let f = editor(&h).draft_family().unwrap();
    let text = f.symbols[0].text.as_ref().unwrap();
    assert_eq!(text.angle, Some(bimcraft_core::family::Expr::Number(30.0)));
    assert_eq!(text.text_type.as_deref(), Some(default.as_str()));
    assert!(f.text_types.contains_key(&default));
}

#[test]
fn edit_type_changes_the_familys_own_type_and_never_the_projects() {
    let mut h = tag();
    assert!(own(editor(&h)).contains_key("Note"), "opened, the family took in the project's Note its text names");
    press(&mut h, "Edit Type");
    let doc = h.state().active_doc();
    assert!(h.state().text_type_dialog.as_ref().is_some_and(|d| d.family_doc() == doc), "Text Type Properties, on the family's types");
    pick(&mut h, Role::CheckBox, "Bold");
    press(&mut h, "OK");
    assert!(h.state().text_type_dialog.is_none(), "{}", h.state().status.text);
    assert!(own(editor(&h))["Note"].bold, "the family's Note is bold");
    assert!(!h.state().session.model.text_types["Note"].bold, "the project's Note is as it was");
    // Load into Project, over the project's Tag: the family carries its Note, the project keeps its own.
    press(&mut h, "Load into Project");
    press(&mut h, "Overwrite the existing version");
    let m = &h.state().session.model;
    assert!(m.families["Tag"].text_types["Note"].bold);
    assert!(!m.text_types["Note"].bold);
}

#[test]
fn duplicate_makes_a_type_of_the_familys_and_ok_puts_the_text_on_it_as_tall_as_it_says() {
    let mut h = tag();
    press(&mut h, "Edit Type");
    // A name the family has already is refused, saying so.
    press(&mut h, "Duplicate…");
    type_into(&mut h, "New type", "Note");
    press_near(&mut h, "Create", "New type");
    assert!(h.state().text_type_dialog.as_ref().and_then(|d| d.error()).is_some_and(|e| e.contains("Note")));
    if h.query_by_label("New type").is_none() {
        press(&mut h, "Duplicate…");
    }
    type_into(&mut h, "New type", "Title");
    press_near(&mut h, "Create", "New type");
    assert!(h.state().text_type_dialog.as_ref().is_some_and(|d| d.error().is_none()));
    pick(&mut h, Role::CheckBox, "Underline");
    press(&mut h, "OK");
    let ed = editor(&h);
    assert_eq!(named(ed), vec!["Title".to_string()], "OK puts the text on the type shown");
    assert!(own(ed)["Title"].underline && !own(ed)["Note"].underline);
    let f = ed.draft_family().unwrap();
    assert_eq!(f.symbols[0].text.as_ref().unwrap().height, bimcraft_core::family::Expr::Number(4.0), "as tall as Title says");
    assert!(!h.state().session.model.text_types.contains_key("Title"), "nothing of it reaches the project's types");
}

#[test]
fn rename_carries_the_text_with_it_and_undo_takes_it_back() {
    let mut h = tag();
    press(&mut h, "Edit Type");
    press(&mut h, "Rename…");
    type_into(&mut h, "New name", "Heading");
    press(&mut h, "Rename");
    press(&mut h, "OK");
    assert!(h.state().text_type_dialog.is_none(), "{}", h.state().status.text);
    let ed = editor(&h);
    assert!(own(ed).contains_key("Heading") && !own(ed).contains_key("Note"));
    assert_eq!(named(ed), vec!["Heading".to_string()]);
    assert_eq!(ed.steps(), 1, "the dialog's visit is one step");
    h.state_mut().family_undo();
    h.run();
    let ed = editor(&h);
    assert!(own(ed).contains_key("Note") && !own(ed).contains_key("Heading"), "{:?}", own(ed).keys());
    assert_eq!(named(ed), vec!["Note".to_string()]);
}

#[test]
fn the_type_dialog_saves_letter_spacing_to_the_familys_own_type() {
    let mut h = tag();
    press(&mut h, "Edit Type");
    type_into(&mut h, "Letter Spacing", "1.5");
    press(&mut h, "OK");
    assert!(h.state().text_type_dialog.is_none(), "{}", h.state().status.text);
    let ed = editor(&h);
    assert_eq!(own(ed)["Note"].letter_spacing, 1.5);
    assert_eq!(h.state().session.model.text_types["Note"].letter_spacing, 0.0, "never the project's type");
}

#[test]
fn the_type_selector_puts_the_text_on_another_of_the_familys_types() {
    let mut h = tag();
    h.state_mut()
        .active_family_mut()
        .unwrap()
        .text_types
        .insert("Big".into(), bimcraft_core::text::TextType { size: 7.0, ..bimcraft_core::text::TextType::default() });
    h.run();
    press(&mut h, "Type Selector");
    press(&mut h, "Big");
    let ed = editor(&h);
    assert_eq!(named(ed), vec!["Big".to_string()]);
    assert_eq!(ed.draft_family().unwrap().symbols[0].text.as_ref().unwrap().height, bimcraft_core::family::Expr::Number(7.0));
    assert_eq!(ed.text_type, "Big", "the next text placed is in it too");
}

/// A tag's texts in its own types, one turned and one framed, the selected one's Properties with its Type Selector, and Text
/// Type Properties on the family's type, in the three looks, to look at: run with `BIMCRAFT_TEXT_TYPES_DUMP` a folder.
#[test]
fn family_text_types_in_three_looks() {
    let Ok(folder) = std::env::var("BIMCRAFT_TEXT_TYPES_DUMP") else { return };
    std::fs::create_dir_all(&folder).unwrap_or_else(|e| panic!("{e}"));
    let script = r#"family {"name": "Tag", "category": "annotation", "types": {"Standard": {}},
 "text_types": {"Title": {"size": 6, "bold": true}, "Framed": {"size": 3.5, "border": true, "border_offset": 1.5}},
 "symbols": [{"line": [[-40, -15], [40, -15], [40, 15], [-40, 15], [-40, -15]]},
             {"text": {"at": [0, 5], "height": 6, "value": "SECTION A", "text_type": "Title", "align": "center"}},
             {"text": {"at": [0, -7], "height": 3.5, "value": "Framed note", "text_type": "Framed", "align": "center"}},
             {"text": {"at": [30, 0], "height": 3.5, "value": "Turned", "text_type": "Framed", "angle": 90}}]}"#
        .replace('\n', " ");
    for (name, dark, light_canvas) in [("light", false, false), ("dark", true, false), ("dark-ui-light-canvas", true, true)] {
        let save = |h: &mut Harness<BimApp>, what: &str| {
            let picture = h.render().unwrap_or_else(|e| panic!("{e}"));
            picture.save(std::path::Path::new(&folder).join(format!("{what}-{name}.png"))).unwrap_or_else(|e| panic!("{e}"));
        };
        let mut h = app(&script);
        h.ctx.set_theme(if dark { egui::ThemePreference::Dark } else { egui::ThemePreference::Light });
        h.state_mut().light_canvas = light_canvas;
        h.set_size(vec2(1600., 1400.));
        h.state_mut().edit_family("Tag");
        // The Project Browser put away, so the text's Properties show whole.
        h.state_mut().docking.show(crate::dock::Palette::Browser, false);
        h.run();
        h.state_mut().active_family_mut().unwrap().select_symbol(1);
        h.run();
        // Zoomed in on the tag: the wheel over its middle.
        let middle = editor(&h).views.screen_of([0.0, 0.0, 0.0]).unwrap();
        for _ in 0..5 {
            h.hover_at(middle);
            h.event(Event::MouseWheel {
                phase: egui::TouchPhase::Move,
                unit: egui::MouseWheelUnit::Line,
                delta: vec2(0.0, 3.0),
                modifiers: Modifiers::NONE,
                source: egui::MouseWheelSource::Unknown,
            });
            h.run();
        }
        deliver(&mut h, vec![Event::PointerMoved(pos2(1590.0, 600.0))]);
        h.run_steps(8);
        save(&mut h, "family-text-properties");
        press(&mut h, "Edit Type");
        save(&mut h, "family-text-type-properties");
        press(&mut h, "Cancel");
        // The framed note written where it stands, its caret after what is typed.
        h.state_mut().active_family_mut().unwrap().start_writing(2, false);
        h.run();
        typed(&mut h, "Framed text");
        save(&mut h, "family-text-writing");
    }
}

/// Letters typed as a hand types them over the canvas: each key down and up, with the text it makes.
fn typed(h: &mut Harness<BimApp>, s: &str) {
    for c in s.chars() {
        let k = Key::from_name(&c.to_ascii_uppercase().to_string());
        if let Some(k) = k {
            h.event(Event::Key { key: k, physical_key: Some(k), pressed: true, repeat: false, modifiers: Modifiers::NONE });
        }
        h.event(Event::Text(c.to_string()));
        if let Some(k) = k {
            h.event(Event::Key { key: k, physical_key: Some(k), pressed: false, repeat: false, modifiers: Modifiers::NONE });
        }
        h.run();
    }
}

/// What the family's text `i` says in the draft.
fn says(h: &Harness<BimApp>, i: usize) -> String {
    editor(h).draft_family().unwrap().symbols[i].text.as_ref().unwrap().value.clone()
}

#[test]
fn the_text_tools_click_writes_the_text_where_it_stands_and_enter_finishes_it() {
    let mut h = placed([20.0, 10.0, 0.0]);
    assert!(editor(&h).writing.is_some(), "written where it stands, as a note is");
    assert_eq!(says(&h, 0), "", "empty until typed");
    // What is typed is the text's, and starts no tool: DL is Detail Line's shortcut in a project.
    typed(&mut h, "Sec DL");
    assert_eq!(says(&h, 0), "Sec DL");
    assert!(editor(&h).writing.is_some() && editor(&h).views.drawing.is_none());
    key(&mut h, Key::Backspace);
    key(&mut h, Key::Enter);
    let ed = editor(&h);
    assert!(ed.writing.is_none());
    assert_eq!(says(&h, 0), "Sec D");
    assert_eq!(ed.steps(), 1, "placed and written, one step");
    assert_eq!(h.state().active_family().and_then(|ed| ed.selected_symbol()), Some(0), "it stays selected");
}

#[test]
fn a_new_text_left_empty_goes() {
    let mut h = placed([20.0, 10.0, 0.0]);
    key(&mut h, Key::Escape);
    let ed = editor(&h);
    assert!(ed.writing.is_none() && named(ed).is_empty(), "nothing written, nothing placed");
}

#[test]
fn a_double_click_on_a_text_writes_over_it_and_a_click_outside_finishes() {
    // Frames short enough for two clicks to be a double click.
    let mut h = app_at(TAG, 0.02);
    h.set_size(vec2(1600., 1000.));
    h.state_mut().edit_family("Tag");
    h.run();
    let at = editor(&h).views.screen_of([0.5, 1.0, 0.0]).unwrap();
    h.run_steps(15);
    h.hover_at(at);
    h.run();
    for pressed in [true, false, true, false] {
        h.event(Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE });
    }
    h.run();
    assert!(editor(&h).writing.is_some(), "the text opened where it is");
    // Its whole text selected, as Revit opens a note: what is typed takes its place.
    typed(&mut h, "B2");
    assert_eq!(says(&h, 0), "B2");
    let away = editor(&h).views.screen_of([40.0, 40.0, 0.0]).unwrap();
    click_at(&mut h, away);
    assert!(editor(&h).writing.is_none(), "a click outside it finishes it");
    assert_eq!(says(&h, 0), "B2");
    h.state_mut().family_undo();
    h.run();
    assert_eq!(says(&h, 0), "A", "one Undo takes the writing back");
}

#[test]
fn a_text_written_over_and_left_empty_says_what_it_said() {
    let mut h = tag();
    h.state_mut().active_family_mut().unwrap().start_writing(0, false);
    h.run();
    key(&mut h, Key::Delete);
    assert_eq!(says(&h, 0), "");
    key(&mut h, Key::Enter);
    assert_eq!(says(&h, 0), "A");
}
