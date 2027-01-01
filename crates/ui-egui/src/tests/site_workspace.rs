//! The Site tab in the workspaces, the presets by discipline and the themes: its tools are where each puts a tab's.

use super::*;
use crate::presets::Discipline;
use crate::settings::THEMES;
use crate::style::{Profile, contrast, pal};

/// Tools of each of the tab's newer kinds: ground from a drawing, planting, and what a property allows.
const TOOLS: [&str; 5] = ["Flat Contours", "Hedge", "Season", "Site Check", "Import Toposurface"];

/// Whether anything in the window is called `label`.
fn there(h: &Harness<BimApp>, label: &str) -> bool {
    h.query_all_by_label(label).next().is_some()
}

#[test]
fn a_preset_without_the_site_tab_leaves_its_tools_out_and_one_with_it_has_them_all() {
    for rev in [false, true] {
        let mut h = if rev { app(BOX) } else { bimcraft(BOX) };
        h.state_mut().pick_discipline(Discipline::Structural);
        h.run();
        assert!(!h.state().tab_shown(Tab::Site), "rev {rev}");
        assert!(!there(&h, "Site"), "rev {rev}: no tab of that name");
        h.state_mut().pick_discipline(Discipline::Landscape);
        h.run();
        press(&mut h, "Site");
        assert_eq!(h.state().tab, Tab::Site);
        for tool in TOOLS {
            assert!(there(&h, tool), "rev {rev}: {tool}");
        }
        // Its box taken out of the tabs, and they go with it.
        h.state_mut().toggle_tab(Tab::Site);
        h.run();
        for tool in TOOLS {
            assert!(!there(&h, tool), "rev {rev}: {tool}");
        }
    }
}

/// The Archicad-style workspace has no row of tabs: Site is in its Tools menu, while the preset has it.
#[test]
fn the_archicad_workspace_has_the_site_tools_in_its_tools_menu() {
    let mut h = bimcraft(BOX);
    h.state_mut().change_profile(Profile::Archicad);
    h.run();
    press(&mut h, "Tools");
    press(&mut h, "Site");
    press(&mut h, "Site Check");
    assert!(h.state().status.error, "the tool ran: with no property line it says what it needs");
    key(&mut h, Key::Escape);
    h.state_mut().pick_discipline(Discipline::Structural);
    h.run();
    press(&mut h, "Tools");
    assert!(!there(&h, "Site"), "a tab left out is no menu");
}

/// The preset editor lists the tab's panels before the tab is ever opened, in the order the tab draws them.
#[test]
fn the_preset_editor_knows_every_site_panel_before_the_tab_is_opened() {
    let site = |h: &Harness<BimApp>| h.state().panel_groups().into_iter().find(|(tab, _)| tab == "Site").map(|(_, panels)| panels);
    let mut h = app(BOX);
    let before = site(&h).expect("the tab");
    assert_eq!(before, ["Model Site", "Modify Site", "Surface", "Landscape", "Context"]);
    press(&mut h, "Site");
    assert_eq!(site(&h), Some(before), "and drawing it adds none");
}

/// Flat Contours numbers its lines on the theme's fill, in lettering that reads on it, and Site Check opens in every theme.
#[test]
fn the_site_boxes_read_in_every_theme() {
    let ring = json!([[0, 0], [20000, 0], [20000, 30000], [0, 30000]]);
    let mut h = app(&format!("property_line {}", json!({"name": "Plot 7", "points": ring})));
    press(&mut h, "Site");
    for theme in THEMES {
        h.state_mut().scheme = theme.scheme;
        h.state_mut().light_canvas = theme.light_canvas;
        h.ctx.set_theme(theme.theme);
        h.run();
        let (fill, ink) = (pal().primary_fill, crate::style::on_primary());
        assert!(contrast(ink, fill) >= 4.5, "{}: {ink:?} on {fill:?}", theme.name());
        press(&mut h, "Site Check");
        assert!(h.state().site.limits.is_some(), "{}", theme.name());
        assert!(contrast(pal().text, pal().surface) >= 4.5, "{}: the edges' numbers", theme.name());
        key(&mut h, Key::Escape);
        assert!(h.state().site.limits.is_none(), "{}: Escape closes it", theme.name());
    }
}

/// Escape in a Site box is the box's: it closes, and what is selected behind it stays selected.
#[test]
fn escape_closes_a_site_box_and_leaves_the_selection() {
    let ring = json!([[0, 0], [20000, 0], [20000, 30000], [0, 30000]]);
    let mut h = app(&format!("property_line {}", json!({"name": "Plot 7", "points": ring})));
    press(&mut h, "Site");
    let line = ids(&h, "propertyline");
    h.state_mut().selection = line.clone();
    h.run();
    press(&mut h, "Site Check");
    assert!(h.state().site.limits.is_some());
    key(&mut h, Key::Escape);
    assert!(h.state().site.limits.is_none(), "closed");
    assert_eq!(h.state().selection, line, "and nothing behind it let go of");
}
