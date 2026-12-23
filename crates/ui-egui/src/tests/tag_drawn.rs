//! Tag as You Draw: one row of a plan's Properties opening a list of kinds to tick, and a view template's own, which greys the row of a
//! plan following it.

use egui_kittest::kittest::NodeT;

use super::*;

const DOORS: &str = r#"
wall {"points": [[0,0],[9000,0]]}
door {"at": [2000, 0]}
door {"at": [5000, 0]}
"#;

/// Properties scrolled to the Graphics group's row.
fn to_row(h: &mut Harness<BimApp>) {
    h.state_mut().selection.clear();
    h.run();
    h.get_by_label("Edit Tag as You Draw").scroll_to_me();
    h.run();
}

fn open(h: &mut Harness<BimApp>) {
    to_row(h);
    press(h, "Edit Tag as You Draw");
}

#[test]
fn a_kind_ticked_tags_what_is_there_and_what_is_drawn_next() {
    let mut h = app(DOORS);
    open(&mut h);
    // The list says what a tick will do.
    let y = |h: &Harness<BimApp>, label: &str| h.get_by_role_and_label(Role::CheckBox, label).rect().min.y;
    assert!(y(&h, "Doors (2 without a tag)") < y(&h, "Beams"), "what is there to tag is first");
    pick(&mut h, Role::CheckBox, "Doors (2 without a tag)");
    assert!(ids(&h, "tag").is_empty(), "nothing before OK");
    press(&mut h, "OK");
    assert_eq!(ids(&h, "tag").len(), 2);
    assert_eq!(h.state().status.text, "Tags placed: 2.");
    h.state_mut().run("door", json!({"at": [7500, 0]}));
    assert_eq!((ids(&h, "tag").len(), h.state().status.text.as_str()), (3, ""), "one in sight needs no saying");
    to_row(&mut h);
    assert!(h.get_by_label("Edit Tag as You Draw").accesskit_node().value().is_some_and(|v| v == "Doors"));
    // One moved by hand stays when the tick goes.
    let one = ids(&h, "tag")[0];
    h.state_mut().run("modify", json!({"id": one, "offset": [0, 2000]}));
    open(&mut h);
    pick(&mut h, Role::CheckBox, "Doors");
    press(&mut h, "OK");
    assert_eq!(ids(&h, "tag"), [one]);
    assert_eq!(h.state().status.text, "Tags removed: 2. Those you placed or changed stay: 1.");
}

#[test]
fn a_view_template_ticks_kinds_for_its_plans_and_greys_their_row() {
    let mut h = app(&format!(
        "{DOORS}\ntemplate {{\"name\": \"Tagged\", \"controls\": [\"tags\"], \"tag_new\": [\"door\"]}}\n\
         graphics {{\"view\": \"Level 1\", \"template\": \"Tagged\"}}"
    ));
    assert_eq!(ids(&h, "tag").len(), 2);
    to_row(&mut h);
    assert!(h.get_by_label("Edit Tag as You Draw").accesskit_node().is_disabled(), "the template's to say");
    shortcut(&mut h, "VT");
    h.get_all_by_label("Edit Tag as You Draw").find(|n| !n.accesskit_node().is_disabled()).expect("the template's row").click();
    h.run();
    pick(&mut h, Role::CheckBox, "Doors");
    press(&mut h, "OK");
    assert_eq!(ids(&h, "tag").len(), 2, "not yet: the template's OK sends it");
    press(&mut h, "OK");
    assert!(ids(&h, "tag").is_empty());
}

#[test]
fn check_tags_lists_the_missing_ones_first_with_a_button_that_tags_them_and_export_counts_them() {
    let mut h = app(DOORS);
    let level = h.state().session.model.levels()[0].0;
    h.state_mut().run("graphics", json!({"view": level, "tag_new": ["door"]}));
    let tags = ids(&h, "tag");
    h.state_mut().run("delete", json!({"ids": tags}));
    h.state_mut().open_export(Some("pdf"));
    h.run();
    assert!(h.query_by_label("Without a tag in any of these plans: 2").is_some());
    press(&mut h, "Cancel");
    h.state_mut().open_tag_check();
    h.run();
    assert_eq!(h.get_all_by_role_and_label(Role::Button, "Tag").count(), 2, "a row each");
    assert!(h.query_by_label("Level 1 (2)").is_some());
    assert!(h.query_by_label("Findings: 2. Plans: 1.").is_some());
    press(&mut h, "Tag All 2");
    assert_eq!(ids(&h, "tag").len(), 2);
    assert!(h.query_by_label("Every tag reads and none overlap.").is_some());
    h.state_mut().run("undo", json!({}));
    assert!(ids(&h, "tag").is_empty(), "one step");
}

/// The row and its list in the three looks, to look at: run with `BIMCRAFT_TAG_TYPE_UI_DUMP` a folder.
#[test]
fn tag_as_you_draw_in_three_looks() {
    let Ok(folder) = std::env::var("BIMCRAFT_TAG_TYPE_UI_DUMP") else { return };
    std::fs::create_dir_all(&folder).unwrap();
    for (name, dark, light_canvas) in [("light", false, false), ("dark", true, false), ("dark-ui-light-canvas", true, true)] {
        let mut h = app(DOORS);
        h.ctx.set_theme(if dark { egui::ThemePreference::Dark } else { egui::ThemePreference::Light });
        h.state_mut().light_canvas = light_canvas;
        h.set_size(vec2(1600., 1000.));
        h.state_mut().run("window", json!({"at": [7500, 0]}));
        h.state_mut().run("graphics", json!({"view": "Level 1", "tag_new": ["window"]}));
        open(&mut h);
        h.render().unwrap().save(std::path::Path::new(&folder).join(format!("tag-as-you-draw-{name}.png"))).unwrap();
    }
}
