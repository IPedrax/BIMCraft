//! Stair Display: one row of a plan's Properties opening a dialog of the three levels' ways, and a view template's own
//! setting, which greys the row of a plan following it.

use egui_kittest::kittest::NodeT;

use super::*;
use bimcraft_core::model::PlanShow;

const STAIR: &str = r#"stair {"start": [1000, 1000], "angle": 0, "height": 2800, "width": 1200}"#;

/// How the plan of `Level 1` shows stairs now: none for by each type.
fn shows(h: &Harness<BimApp>) -> Option<bimcraft_core::model::PlanShows> {
    let m = &h.state().session.model;
    let level = m.levels()[0].0;
    bimcraft_core::graphics::graphics_of(m, level).and_then(|g| g.resolved(m).stairs)
}

/// The way `name` picked in the list open: the last ways are below its fold, so scrolled to first.
fn way(h: &mut Harness<BimApp>, name: &str) {
    h.get_by_label(name).scroll_to_me();
    h.run();
    press(h, name);
}

/// Properties scrolled to the Graphics group's Stair Display.
fn to_stair_display(h: &mut Harness<BimApp>) {
    h.state_mut().selection.clear();
    h.run();
    h.get_by_label("Edit Stair Display").scroll_to_me();
    h.run();
}

#[test]
fn a_plan_says_how_its_stairs_show_in_one_row_that_opens_a_dialog() {
    let mut h = app(STAIR);
    to_stair_display(&mut h);
    for gone in ["Stairs on the Level Below", "Stairs on Their Own Level", "Stairs on the Level Above"] {
        assert!(h.query_by_label(gone).is_none(), "{gone} is in the dialog, not Properties");
    }
    press(&mut h, "Edit Stair Display");
    assert!(h.state().stair_dialog.is_some());
    // By Type to start with, its levels greyed; cleared, each level says its way.
    assert!(h.get_by_role_and_label(Role::ComboBox, "Stairs on Their Own Level").accesskit_node().is_disabled());
    pick(&mut h, Role::CheckBox, "By Type");
    pick(&mut h, Role::ComboBox, "Stairs on Their Own Level");
    way(&mut h, "Not Shown");
    assert_eq!(shows(&h), None, "nothing set before OK");
    press(&mut h, "OK");
    assert!(h.state().stair_dialog.is_none());
    assert_eq!(shows(&h).map(|w| w.same), Some(PlanShow::NotShown));
    // By Type again: each stair as its type says.
    press(&mut h, "Edit Stair Display");
    pick(&mut h, Role::CheckBox, "By Type");
    press(&mut h, "OK");
    assert_eq!(shows(&h), None);
}

#[test]
fn a_view_template_says_how_its_plans_show_stairs_and_greys_their_row() {
    let mut h = app(&format!(
        "{STAIR}\ntemplate {{\"name\": \"Plain\", \"controls\": [\"stairs\"], \"stairs\": {{\"same\": \"no_break_visible\"}}}}\n\
         graphics {{\"view\": \"Level 1\", \"template\": \"Plain\"}}"
    ));
    assert_eq!(shows(&h).map(|w| w.same), Some(PlanShow::NoBreakVisible), "as the template says");
    to_stair_display(&mut h);
    assert!(h.get_by_label("Edit Stair Display").accesskit_node().is_disabled(), "the template's to say");
    // The template's own row, in View Templates: its OK puts it in the dialog's draft, which the dialog's OK sends.
    shortcut(&mut h, "VT");
    h.get_all_by_label("Edit Stair Display").find(|n| !n.accesskit_node().is_disabled()).expect("the template's row").click();
    h.run();
    assert!(h.state().stair_dialog.is_some());
    pick(&mut h, Role::ComboBox, "Stairs on the Level Above");
    way(&mut h, "Not Shown");
    press(&mut h, "OK");
    assert_eq!(shows(&h).map(|w| w.above), Some(PlanShow::NoBreakVisible), "not yet: the template's OK sends it");
    assert!(h.state().templates_dialog.is_some());
    press(&mut h, "OK");
    let now = shows(&h);
    assert_eq!(now.map(|w| (w.same, w.above)), Some((PlanShow::NoBreakVisible, PlanShow::NotShown)), "{now:?}");
}

/// A plan's Stair Display row and its dialog, and a 3D view's Background row, in the three looks, to look at: run with
/// `BIMCRAFT_STAIR_DISPLAY_DUMP` a folder.
#[test]
fn stair_display_in_three_looks() {
    let Ok(folder) = std::env::var("BIMCRAFT_STAIR_DISPLAY_DUMP") else { return };
    std::fs::create_dir_all(&folder).unwrap();
    for (name, dark, light_canvas) in [("light", false, false), ("dark", true, false), ("dark-ui-light-canvas", true, true)] {
        let mut h = app(STAIR);
        h.ctx.set_theme(if dark { egui::ThemePreference::Dark } else { egui::ThemePreference::Light });
        h.state_mut().light_canvas = light_canvas;
        h.set_size(vec2(1600., 1000.));
        to_stair_display(&mut h);
        let save = |h: &mut Harness<BimApp>, what: &str| {
            h.render().unwrap().save(std::path::Path::new(&folder).join(format!("{what}-{name}.png"))).unwrap();
        };
        save(&mut h, "stair-row");
        press(&mut h, "Edit Stair Display");
        pick(&mut h, Role::CheckBox, "By Type");
        save(&mut h, "stair-dialog");
        press(&mut h, "Cancel");
        press(&mut h, "Default 3D View");
        h.get_by_label("None…").scroll_to_me();
        h.run();
        save(&mut h, "background-row");
    }
}

/// A plan says how its stairs show before it has any, as its template's row does: the row is the view's, not its stairs'.
#[test]
fn every_plan_has_its_stair_display_row_stairs_or_none() {
    for mut h in [app(""), bimcraft("")] {
        h.state_mut().selection.clear();
        h.run();
        assert!(h.query_by_label("Edit Stair Display").is_some(), "a plan of a project with no stair");
    }
}
