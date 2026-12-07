//! The Project Browser's search and its tabs, typed into and clicked as a user does.

use super::*;

const FIND: &str = "Search the Project Browser";

/// How many of the browser's entries are named `label`: those under its search field.
fn count(h: &Harness<BimApp>, label: &str) -> usize {
    let find = h.get_by_label(FIND).rect();
    h.query_all_by_label(label).filter(|n| n.rect().top() > find.bottom() && n.rect().left() < find.right()).count()
}

#[test]
fn the_search_keeps_the_tree_to_what_matches_as_it_is_typed() {
    let mut h = app(BOX);
    assert_eq!((count(&h, "Level 1"), count(&h, "Level 2")), (2, 2), "the floor and ceiling plans");
    // A word for a group, one for an entry in it: Level 2's ceiling plan alone.
    type_into(&mut h, FIND, "ceil 2");
    assert_eq!((count(&h, "Level 1"), count(&h, "Level 2")), (0, 1), "the ceiling plan alone");
    assert!(h.query_by_label("Ceiling Plans").is_some() && h.query_by_label("Floor Plans").is_none());
    assert!(h.query_by_label("Schedules/Quantities (all)").is_none(), "nor anything else");
    h.get_by_label("Level 2").click_accesskit();
    h.run();
    assert!(matches!(h.state().sheet, Sheet::Ceiling(_)), "what's left opens");
    // Wildcards: ? one character, * any run.
    type_into(&mut h, FIND, "l?v*1");
    assert_eq!(count(&h, "Level 1"), 2, "both of Level 1's plans");
    assert_eq!(count(&h, "Level 2"), 0);
    // Nothing: it says so, and clearing the search brings the tree back.
    type_into(&mut h, FIND, "zzz");
    assert!(h.query_by_label("Nothing matches the search.").is_some());
    press(&mut h, "Clear the Search");
    assert!(h.state().browser_find.is_empty());
    assert!(h.query_by_label("Views (all)").is_some() && h.query_by_label("Floor Plans").is_some());
}

#[test]
fn the_tabs_keep_the_browser_to_one_kind_and_legends_list_their_own() {
    let mut h = app(BOX);
    assert!(h.query_by_label("Views (all)").is_some(), "everything, at first");
    press(&mut h, "List Families");
    assert_eq!(h.state().browser_tab, crate::browser::Tab::Families);
    assert!(h.query_by_label("Views (all)").is_none() && h.query_by_label("Schedules/Quantities (all)").is_none());
    // The family is at the top, its group's title gone, and its types under it.
    h.get_by_label("Table").click_accesskit();
    h.run();
    h.get_by_label("2000 x 1000").click_accesskit();
    h.run();
    assert_eq!(h.state().tool, Tool::Component);
    press(&mut h, "List Views");
    assert!(h.query_by_label("Floor Plans").is_some() && h.query_by_label("Table").is_none());
    // The search searches the tab.
    type_into(&mut h, FIND, "Wall");
    assert!(h.query_by_label("Nothing matches the search.").is_some(), "the wall schedule is on Schedules");
    press(&mut h, "List Schedules");
    assert!(h.query_by_label("Wall Schedule").is_some());
    press(&mut h, "Clear the Search");
    // Legends: a tab of its own now, listing the tables, legends and note blocks and the views that hold them.
    press(&mut h, "List Legends");
    assert_eq!(h.state().browser_tab, crate::browser::Tab::Legends);
    assert!(h.query_by_label("Wall Schedule").is_none(), "the schedules are on their own tab");
    assert!(h.query_by_label("Nothing here yet.").is_some(), "the box holds no tables");
    press(&mut h, "List All");
    assert!(h.query_by_label("Views (all)").is_some() && h.query_by_label("Families").is_some());
}

#[test]
fn the_families_list_curtain_panels_and_mullions_under_their_system_families() {
    let mut h = app(BOX);
    press(&mut h, "List Families");
    for label in ["Curtain Panels", "Generic Panel", "Spandrel"] {
        h.get_by_label(label).click_accesskit();
        h.run();
    }
    assert_eq!(h.state().types.get("curtainpanel").map(String::as_str), Some("Spandrel"));
    for label in ["Mullions", "Rectangular Mullion", "50 x 150"] {
        h.get_by_label(label).click_accesskit();
        h.run();
    }
    assert_eq!(h.state().types.get("mullion").map(String::as_str), Some("50 x 150"));
}

#[test]
fn the_families_categories_are_listed_alphabetically_by_their_names() {
    use egui_kittest::kittest::NodeT;
    let mut h = app(&format!("{BOX}\nfloor {{\"boundary\": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]]}}\ndoor {{\"at\": [2000, 0]}}"));
    press(&mut h, "List Families");
    let find = h.get_by_label(FIND).rect();
    // The categories' headers (buttons) under the search field, top to bottom; some nodes have no bounds at all.
    let mut headers: Vec<(f32, String)> = h
        .get_all_by_role(Role::Button)
        .filter(|n| n.accesskit_node().bounding_box().is_some())
        .filter(|n| n.rect().top() > find.bottom() && n.rect().left() < find.right())
        .filter_map(|n| Some((n.rect().top(), n.accesskit_node().label()?)))
        .filter(|(_, l)| l.as_str() != "Families")
        .collect();
    headers.sort_by(|a, b| a.0.total_cmp(&b.0));
    let names: Vec<String> = headers.into_iter().map(|(_, l)| l).collect();
    // The system's categories come first, then the component families, each group by the name shown, case aside; the
    // Properties palette's buttons share the column, so look at the names the families list is known to hold.
    let system = ["Beams", "Ceilings", "Columns", "Doors", "Floors", "Roofs", "Stairs", "Walls"];
    let shown: Vec<&str> = names.iter().map(String::as_str).filter(|n| system.contains(n)).collect();
    assert_eq!(shown, system, "{names:?}");
    let at = |name: &str| names.iter().position(|n| n == name);
    assert!(matches!((at("Washbasin"), at("WC")), (Some(a), Some(b)) if a < b), "case aside: {names:?}");
}
