//! #472, part 2: a family's own subcategories in the Family Editor. The family document's Object Styles (Manage) lists them
//! under its category, with Delete, New adds one by the name typed, its pens, colour and pattern are picked, a rename follows into
//! the symbols drawn in it and Delete sends them back to the category; a selected symbol's Subcategory row offers them. Load
//! into Project merges them into the project's, whose Object Styles then has a row for each.
use super::family_drag_move::pick;
use super::family_views::{editor, open};
use super::*;
use crate::editor::select_box::Picked;
use crate::graphics::pen_name;
use bimcraft_core::graphics::Dash;
use bimcraft_core::pen::Pen;

const LAMP: &str = r#"family {"name": "Lamp", "category": "lighting", "types": {"T": {}}, "symbols": [{"arc": {"centre": [0, 0], "radius": 200, "from": 0, "to": 360}}, {"line": [[-140, -140], [140, 140]]}]}"#;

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
fn new_in_the_familys_object_styles_defines_a_subcategory_with_its_own_style() {
    let mut h = with_lens();
    let row = format!("{} > Lens", crate::lang::category("lighting", true));
    assert!(h.query_by_label(&format!("{row}: Projection")).is_some(), "a row of its own");
    // New is for a name it hasn't got: lens is Lens.
    type_into(&mut h, "Name", "lens");
    press(&mut h, "New");
    choose(&mut h, &format!("{row}: Projection"), &pen_name(Pen(5)));
    choose(&mut h, &format!("{row}: Line Pattern"), "Dashed");
    assert!(draft(&h).subcategories.is_empty(), "nothing is the family's until OK");
    let project = h.state().session.model.object_styles.clone();
    press(&mut h, "OK");
    let subs = draft(&h).subcategories;
    assert_eq!(subs.len(), 1, "one Lens: {subs:?}");
    assert_eq!((subs[0].name.as_str(), subs[0].projection, subs[0].cut, subs[0].pattern), ("Lens", Some(Pen(5)), None, Some(Dash::Dashed)));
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
    press(&mut h, "OK");
    pick(&mut h, &[Picked::Symbol(0)]);
    choose(&mut h, "Symbol Subcategory 1", "Lens");
    press(&mut h, "Load into Project");
    // The project has Lamp: overwriting its version.
    press(&mut h, "Overwrite the existing version");
    let m = &h.state().session.model;
    assert!(m.subcategory("lighting:lens").is_some(), "{:?}", m.subcategories);
    assert_eq!(m.object_style("lighting:lens").projection, Pen(5));
    press(&mut h, "Close Family");
    press(&mut h, "Manage");
    press(&mut h, "Object Styles");
    assert!(h.query_by_label(&format!("{row}: Projection")).is_some(), "the project's row");
    choose(&mut h, &format!("{row}: Cut"), &pen_name(Pen(2)));
    press(&mut h, "OK");
    assert_eq!(h.state().session.model.object_style("lighting:lens").cut, Pen(2));
}
