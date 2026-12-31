//! #472, part 2: a family's own subcategories in the Family Editor. The family document's Object Styles (Manage) lists them
//! under its category, with Delete, New adds one by the name typed, its pens, colour and pattern are picked, a rename follows into
//! the symbols drawn in it and Delete sends them back to the category; a selected symbol's Subcategory row offers them. Load
//! into Project merges them into the project's, whose Object Styles then has a row for each. A family's own row picks among
//! the family's line patterns, which its template starts it with; loaded, they merge into the project's by name. A selected solid
//! form's Subcategory row offers them too, and a rename and a delete follow into the forms drawn in them.
use super::family_drag_move::pick;
use super::family_views::{editor, open};
use super::*;
use crate::editor::select_box::Picked;
use crate::graphics::pen_name;
use bimcraft_core::family::Category;
use bimcraft_core::pen::Pen;

const LAMP: &str = r#"family {"name": "Lamp", "category": "lighting", "types": {"T": {}}, "line_patterns": {"Lens Dash": [{"dash": 6}, {"space": 2}]}, "symbols": [{"arc": {"centre": [0, 0], "radius": 200, "from": 0, "to": 360}}, {"line": [[-140, -140], [140, 140]]}]}"#;

fn manage(h: &mut Harness<BimApp>) {
    h.state_mut().active_family_mut().unwrap().doc_tab = crate::editor::DocTab::Manage;
    h.run();
}

fn draft(h: &Harness<BimApp>) -> bimcraft_core::family::Family {
    editor(h).draft_family().unwrap()
}

/// Object Styles from the family document, with Lens made by New.
fn with_lens() -> Harness<'static, BimApp> {
    let (mut h, _) = open(LAMP, "Lamp");
    manage(&mut h);
    press(&mut h, "Object Styles");
    assert!(h.query_by_label_contains("this family's own subcategories").is_some(), "the dialog says which rows are the family's");
    type_into(&mut h, "Name", "Lens");
    press(&mut h, "New");
    h
}

#[test]
fn paper_families_open_project_object_styles_without_controls_for_their_own_subcategories() {
    for category in [Category::Annotation, Category::TitleBlock] {
        let mut h = app("");
        h.state_mut().new_family(category);
        manage(&mut h);
        press(&mut h, "Object Styles");
        assert!(h.query_by_role_and_label(Role::ComboBox, "Walls: Cut").is_some(), "{category:?}");
        assert!(h.query_by_label_contains("this family's own subcategories").is_none(), "{category:?}");
        assert!(h.query_by_role_and_label(Role::Button, "New").is_none(), "{category:?}");
    }
}

#[test]
fn new_in_the_familys_object_styles_defines_a_subcategory_with_its_own_style() {
    let mut h = with_lens();
    let row = format!("{} > Lens", crate::lang::category("lighting", true));
    assert!(h.query_by_label(&format!("{row}: Projection")).is_some(), "a row of its own");
    // New is for a name it hasn't got: lens is Lens.
    type_into(&mut h, "Name", "lens");
    press(&mut h, "New");
    choose(&mut h, &format!("{row}: Projection"), &pen_name(Pen(5)));
    choose(&mut h, &format!("{row}: Line Pattern"), "Lens Dash");
    assert!(draft(&h).subcategories.is_empty(), "nothing is the family's until OK");
    let project = h.state().session.model.object_styles.clone();
    press(&mut h, "OK");
    let subs = draft(&h).subcategories;
    assert_eq!(subs.len(), 1, "one Lens: {subs:?}");
    assert_eq!(
        (subs[0].name.as_str(), subs[0].projection, subs[0].cut, subs[0].pattern.as_deref()),
        ("Lens", Some(Pen(5)), None, Some("Lens Dash"))
    );
    assert_eq!(h.state().session.model.object_styles, project, "the project's object styles as they were");
    assert!(h.state().session.model.subcategories.is_empty(), "the project has it on Load into Project");
}

#[test]
fn a_symbols_subcategory_row_offers_the_familys_own_and_a_rename_and_a_delete_follow_into_it() {
    let mut h = with_lens();
    press(&mut h, "OK");
    pick(&mut h, &[Picked::Symbol(0)]);
    choose(&mut h, "Symbol Subcategory 1", "Lens");
    assert_eq!(draft(&h).symbols[0].subcategory.as_deref(), Some("Lens"));
    // Renamed in Object Styles, the symbol follows.
    manage(&mut h);
    press(&mut h, "Object Styles");
    let row = format!("{} > Lens", crate::lang::category("lighting", true));
    type_into(&mut h, &format!("{row}: Name"), "Glass");
    press(&mut h, "OK");
    let f = draft(&h);
    assert_eq!(f.subcategories[0].name, "Glass");
    assert_eq!(f.symbols[0].subcategory.as_deref(), Some("Glass"));
    // Deleted, the symbol goes back to its category.
    manage(&mut h);
    press(&mut h, "Object Styles");
    press(&mut h, "Delete");
    press(&mut h, "OK");
    let f = draft(&h);
    assert!(f.subcategories.is_empty());
    assert_eq!(f.symbols[0].subcategory, None);
    f.check(&|_| true).unwrap();
}

#[test]
fn load_into_project_merges_them_and_the_projects_object_styles_has_their_rows() {
    let mut h = with_lens();
    let row = format!("{} > Lens", crate::lang::category("lighting", true));
    choose(&mut h, &format!("{row}: Projection"), &pen_name(Pen(5)));
    choose(&mut h, &format!("{row}: Line Pattern"), "Lens Dash");
    press(&mut h, "OK");
    pick(&mut h, &[Picked::Symbol(0)]);
    choose(&mut h, "Symbol Subcategory 1", "Lens");
    press(&mut h, "Load into Project");
    // The project has Lamp: overwriting its version.
    press(&mut h, "Overwrite the existing version");
    let m = &h.state().session.model;
    assert!(m.subcategory("lighting:lens").is_some(), "{:?}", m.subcategories);
    assert_eq!(m.object_style("lighting:lens").projection, Pen(5));
    // Its pattern came with it, as the family has it: the project hadn't one of that name.
    assert_eq!(m.object_style("lighting:lens").pattern.as_deref(), Some("Lens Dash"));
    assert!(m.line_patterns.contains_key("Lens Dash"));
    press(&mut h, "Close Family");
    press(&mut h, "Manage");
    press(&mut h, "Object Styles");
    assert!(h.query_by_label(&format!("{row}: Projection")).is_some(), "the project's row");
    choose(&mut h, &format!("{row}: Cut"), &pen_name(Pen(2)));
    // The project's row picks among the project's patterns.
    choose(&mut h, &format!("{row}: Line Pattern"), "Hidden");
    press(&mut h, "OK");
    let lens = h.state().session.model.object_style("lighting:lens");
    assert_eq!((lens.cut, lens.pattern.as_deref()), (Pen(2), Some("Hidden")));
}

#[test]
fn a_new_family_carries_its_templates_line_patterns_and_its_own_rows_pick_among_them() {
    let mut h = app("");
    new_family_of(&mut h, "Lighting");
    let language = h.state().session.model.language;
    let patterns = &h.state().active_family().unwrap().styles.line_patterns;
    assert_eq!(*patterns, bimcraft_core::lines::family_patterns(language), "its template's");
    assert!(patterns.contains_key("Dash") && !patterns.keys().any(|n| n.starts_with("Grid")));
    manage(&mut h);
    press(&mut h, "Object Styles");
    type_into(&mut h, "Name", "Glow");
    press(&mut h, "New");
    let row = format!("{} > Glow", crate::lang::category("lighting", true));
    choose(&mut h, &format!("{row}: Line Pattern"), "Dash Dot");
    press(&mut h, "OK");
    let f = draft(&h);
    assert_eq!(f.subcategories[0].pattern.as_deref(), Some("Dash Dot"));
    assert!(f.line_patterns.contains_key("Dash Dot"));
    f.check(&|_| true).unwrap();
}

const CABINET: &str = r#"family {"name": "Cabinet", "category": "generic", "types": {"T": {}}, "forms": [{"profile": [[0, 0], [1000, 0], [1000, 400], [0, 400]], "to": 2000}]}"#;

#[test]
fn a_forms_subcategory_row_offers_the_familys_own_and_a_rename_and_a_delete_follow_into_it() {
    let (mut h, _) = open(CABINET, "Cabinet");
    manage(&mut h);
    press(&mut h, "Object Styles");
    type_into(&mut h, "Name", "Glass");
    press(&mut h, "New");
    press(&mut h, "OK");
    pick(&mut h, &[Picked::Form(0)]);
    assert_eq!(h.get_by_role_and_label(Role::ComboBox, "Subcategory").value().as_deref(), Some("None"));
    choose(&mut h, "Subcategory", "Glass");
    assert_eq!(draft(&h).forms[0].subcategory.as_deref(), Some("Glass"));
    draft(&h).check(&|_| true).unwrap();
    // Renamed in Object Styles, the form follows.
    manage(&mut h);
    press(&mut h, "Object Styles");
    let row = format!("{} > Glass", crate::lang::category("generic", true));
    type_into(&mut h, &format!("{row}: Name"), "Pane");
    press(&mut h, "OK");
    assert_eq!(draft(&h).forms[0].subcategory.as_deref(), Some("Pane"));
    // Deleted, the form goes back to its category.
    manage(&mut h);
    press(&mut h, "Object Styles");
    press(&mut h, "Delete");
    press(&mut h, "OK");
    let f = draft(&h);
    assert!(f.subcategories.is_empty());
    assert_eq!(f.forms[0].subcategory, None);
    f.check(&|_| true).unwrap();
}
