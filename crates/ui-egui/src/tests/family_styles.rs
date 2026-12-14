//! A family carries the line styles and filled region types it is drawn in (`family/styles.rs`): Properties picks a line's
//! style and a fill's type among the family's own and the project's, and the family keeps a copy of the project's it uses
//! when it is loaded, so it brings them into another project.
use super::family_views::{click_family, editor};
use super::*;
use bimcraft_core::family::Category;
use egui_kittest::kittest::NodeT;

#[test]
fn a_line_picks_a_project_style_and_the_family_keeps_it_when_loaded() {
    let mut h = app("line_style {\"name\": \"Blue Lines\", \"pen\": 2, \"color\": [0, 0, 255], \"pattern\": \"Dash\"}");
    h.set_size(vec2(1600., 1000.));
    h.state_mut().new_family(Category::Annotation);
    h.run();
    press(&mut h, "Annotate");
    h.get_all_by_label("Line").find(|n| n.accesskit_node().role() == Role::Button).unwrap().click();
    h.run();
    click_family(&mut h, [0.0, 0.0, 0.0]);
    click_family(&mut h, [40.0, 0.0, 0.0]);
    key(&mut h, egui::Key::Enter);
    h.state_mut().active_family_mut().unwrap().select_symbol(0);
    h.run();
    // Line Style is a drop-down of the styles there are.
    h.get_by_label("Symbol Line Style 1").click();
    h.run();
    press_near(&mut h, "Blue Lines", "Symbol Line Style 1");
    assert_eq!(editor(&h).draft_family().unwrap().symbols[0].style.as_deref(), Some("Blue Lines"));
    press(&mut h, "Load into Project");
    let m = &h.state().session.model;
    let (_, f) = m.families.iter().find(|(_, f)| f.is_annotation()).expect("loaded");
    assert_eq!(f.line_styles.get("Blue Lines").map(|s| s.color), Some([0, 0, 255]), "it carries the style it is drawn in");
    assert!(f.line_patterns.contains_key("Dash"), "and the pattern that is drawn in");
}

#[test]
fn the_family_editors_line_styles_edits_the_familys_own_and_its_lines_follow_a_rename() {
    let mut h = app("line_style {\"name\": \"Blue Lines\", \"pen\": 2, \"color\": [0, 0, 255], \"pattern\": \"Dash\"}");
    h.set_size(vec2(1600., 1000.));
    h.state_mut().new_family(Category::Annotation);
    h.run();
    press(&mut h, "Annotate");
    h.get_all_by_label("Line").find(|n| n.accesskit_node().role() == Role::Button).unwrap().click();
    h.run();
    click_family(&mut h, [0.0, 0.0, 0.0]);
    click_family(&mut h, [40.0, 0.0, 0.0]);
    key(&mut h, egui::Key::Enter);
    h.state_mut().active_family_mut().unwrap().select_symbol(0);
    h.run();
    h.get_by_label("Symbol Line Style 1").click();
    h.run();
    press_near(&mut h, "Blue Lines", "Symbol Line Style 1");
    // Manage > Additional Settings > Line Styles, on what the family carries: the project's it is drawn in, taken in.
    h.state_mut().active_family_mut().unwrap().ask.manage = Some(crate::editor::Manage::LineStyles);
    h.run();
    h.run();
    assert!(h.state().line_styles_dialog.as_ref().is_some_and(|d| d.family.is_some()));
    h.get_by_label("Blue Lines: Name");
    h.state_mut().line_styles_dialog.as_mut().unwrap().rename_style("Blue Lines", "Red Lines");
    press(&mut h, "New Style");
    press(&mut h, "OK");
    h.run();
    let ed = editor(&h);
    assert!(ed.styles.line_styles.contains_key("Red Lines") && ed.styles.line_styles.contains_key("Style 1"), "the family's own");
    assert!(ed.styles.line_patterns.contains_key("Dash"), "with the pattern it names");
    assert_eq!(ed.draft_family().unwrap().symbols[0].style.as_deref(), Some("Red Lines"), "its line follows the rename");
    let m = &h.state().session.model;
    assert!(!m.line_styles.contains_key("Red Lines") && !m.line_styles.contains_key("Style 1"), "the project's are as they were");
    assert!(m.line_styles.contains_key("Blue Lines"));
}
