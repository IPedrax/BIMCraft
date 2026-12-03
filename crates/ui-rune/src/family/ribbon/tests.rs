//! Revit's tabs as a table, with no window: the contextual tab's name for what is selected, when it comes up and goes back, the panels of
//! each tab, and which buttons are lit.

use bimcraft_core::engine::Session;
use bimcraft_core::family::Category;
use serde_json::json;

use super::*;
use crate::family::DocId;
use crate::family::select::{How, Picked};

fn doc(category: Category) -> FamilyDoc {
    FamilyDoc::blank(DocId(1), &Session::new().model, category, "Family1").unwrap_or_else(|e| panic!("a blank {category:?} family: {e}"))
}

fn pick(d: &mut FamilyDoc, items: &[Picked]) {
    d.selection.apply(items, How::Replace);
}

fn names(panels: &[Panel]) -> Vec<&str> {
    panels.iter().map(|p| p.name).collect()
}

#[test]
fn the_contextual_tab_is_named_for_what_is_selected_as_revit_names_it() {
    let mut d = doc(Category::Door);
    assert_eq!(context(&d), None);
    pick(&mut d, &[Picked::Form(0)]);
    assert_eq!(context(&d), Some("Modify | Extrusion"));
    let g = d.family().map(|f| f.forms[0].guid).expect("a form");
    d.edit(json!({"form": {"guid": g, "void": true}})).expect("a void");
    assert_eq!(context(&d), Some("Modify | Void Extrusion"));
    pick(&mut d, &[Picked::Form(0), Picked::Form(1)]);
    assert_eq!(context(&d), Some("Modify | Multi-Select"));
    d.edit(json!({"symbols": [{"dot": {"centre": [0, 0], "radius": 20}}]})).expect("a symbol");
    pick(&mut d, &[Picked::Symbol(0)]);
    assert_eq!(context(&d), Some("Modify | Symbols"));
    pick(&mut d, &[Picked::Plane(bimcraft_core::family::REF_LEVEL)]);
    assert_eq!(context(&d), Some("Modify | Reference Planes"));
    d.selection.clear();
    assert_eq!(context(&d), None);
}

#[test]
fn the_contextual_tab_comes_up_with_the_selection_and_goes_back_to_the_tab_it_came_from() {
    let mut r = Ribbon::default();
    assert_eq!((r.tab, r.properties), (Tab::Create, true));
    r.show(Tab::Manage);
    r.follow(None);
    assert_eq!(r.tab, Tab::Manage);
    // A selection: its tab comes up, and Manage is where it goes back to.
    r.follow(Some("Modify | Extrusion"));
    assert_eq!((r.tab, r.back), (Tab::Context, Tab::Manage));
    // Another selection of another kind changes its name and leaves it shown, still going back to Manage.
    r.follow(Some("Modify | Symbols"));
    assert_eq!((r.tab, r.back, r.seen), (Tab::Context, Tab::Manage, Some("Modify | Symbols")));
    // A tab clicked while it is up is shown until the contextual one changes or goes.
    r.show(Tab::View);
    r.follow(Some("Modify | Symbols"));
    assert_eq!(r.tab, Tab::View);
    r.follow(Some("Modify | Extrusion"));
    assert_eq!((r.tab, r.back), (Tab::Context, Tab::View));
    r.follow(None);
    assert_eq!(r.tab, Tab::View);
    // The window draws the tab it came from while there is no contextual one to show.
    r.show(Tab::Context);
    assert_eq!(r.shown(None), Tab::View);
    assert_eq!(r.shown(Some("Modify | Symbols")), Tab::Context);
}

#[test]
fn every_tab_has_its_panels_and_ends_with_the_familys_way_back_into_the_project() {
    let mut d = doc(Category::Furniture);
    for tab in Tab::PLAIN {
        let panels = panels(tab, &d);
        assert!(!panels.is_empty(), "{tab:?}");
        assert_eq!(panels.last().map(|p| p.name), Some("Family Editor"), "{tab:?}");
    }
    assert_eq!(names(&panels(Tab::Create, &d))[..2], ["Select", "Properties"]);
    assert_eq!(names(&panels(Tab::Manage, &d)), ["Settings", "Inquiry", "Adaptive Component", "Family Editor"]);
    assert_eq!(names(&panels(Tab::Insert, &d)), ["Family", "Import", "Family Editor"]);
    assert_eq!(names(&panels(Tab::Annotate, &d)), ["Detail", "Family Editor"]);
    assert_eq!(names(&panels(Tab::View, &d)), ["Graphics", "Windows", "Family Editor"]);
    assert_eq!(names(&panels(Tab::Modify, &d)), ["Select", "Properties", "Clipboard", "Modify", "Measure", "Family Editor"]);
    // Filter joins Select only while several are selected.
    let filter = |d: &FamilyDoc| panels(Tab::Modify, d).iter().flat_map(|p| p.buttons.iter()).any(|b| b.act == Act::Dialog(Kind::Filter));
    assert!(!filter(&d));
    pick(&mut d, &[Picked::Form(0), Picked::Form(0)]);
    assert!(!filter(&d), "one form, twice, is one");
}

#[test]
fn a_form_selected_adds_its_work_plane_mode_and_visibility_panels_to_the_contextual_tab() {
    let mut d = doc(Category::Furniture);
    pick(&mut d, &[Picked::Form(0)]);
    let tab = panels(Tab::Context, &d);
    let all: Vec<&Panel> = tab.iter().collect();
    let names: Vec<&str> = all.iter().map(|p| p.name).collect();
    assert_eq!(names, ["Select", "Properties", "Clipboard", "Modify", "Measure", "Work Plane", "Mode", "Visibility", "Family Editor"]);
    let button = |panel: &str, id: &str| all.iter().find(|p| p.name == panel).and_then(|p| p.buttons.iter().find(|b| b.id == id)).cloned();
    assert_eq!(button("Work Plane", "edit-work-plane").map(|b| b.act), Some(Act::Dialog(Kind::WorkPlane)));
    assert_eq!(button("Visibility", "visibility").map(|b| b.act), Some(Act::Dialog(Kind::Visibility)));
    assert_eq!(button("Mode", "edit-form").map(|b| b.label), Some("Edit Extrusion"));
    // Several selected: Filter, and none of the form's own.
    pick(&mut d, &[Picked::Form(0)]);
    d.edit(json!({"symbols": [{"dot": {"centre": [0, 0], "radius": 20}}]})).expect("a symbol");
    pick(&mut d, &[Picked::Form(0), Picked::Symbol(0)]);
    let tab = panels(Tab::Context, &d);
    assert!(tab.iter().any(|p| p.buttons.iter().any(|b| b.act == Act::Dialog(Kind::Filter))));
    assert!(!tab.iter().any(|p| p.name == "Work Plane"));
}

#[test]
fn which_buttons_are_lit_and_every_button_has_a_name_an_id_and_a_place_of_its_own() {
    let mut d = doc(Category::Furniture);
    assert!(!enabled(&Act::Delete, &d), "nothing to delete");
    pick(&mut d, &[Picked::Form(0)]);
    assert!(enabled(&Act::Delete, &d));
    for lit in [
        Act::Select,
        Act::Properties,
        Act::Save,
        Act::Favorites,
        Act::Load { close: true },
        Act::Dialog(Kind::Types),
        Act::Manage(Manage::Materials),
    ] {
        assert!(enabled(&lit, &d), "{lit:?}");
    }
    for dark in [Act::Never, Act::Tool("extrusion")] {
        assert!(!enabled(&dark, &d), "{dark:?}");
    }
    for tab in [Tab::Create, Tab::Insert, Tab::Annotate, Tab::View, Tab::Manage, Tab::Modify, Tab::Context] {
        let mut seen = Vec::new();
        for panel in panels(tab, &d) {
            assert!(!panel.name.is_empty() && !panel.buttons.is_empty(), "{tab:?} {}", panel.name);
            for b in panel.buttons {
                assert!(!b.label.is_empty() && !b.id.is_empty());
                assert!(!seen.contains(&b.id), "{tab:?}: {} twice", b.id);
                seen.push(b.id);
            }
        }
    }
}
