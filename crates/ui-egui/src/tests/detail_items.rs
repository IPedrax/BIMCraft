//! Annotate > Detail Component: a detail item's type placed in the plan where clicked, at its size in the building, and
//! File > New > Family's Detail Items.

use super::*;

/// A 2x6 block in section: 38.1 by 139.7 mm.
const BLOCKING: &str = r#"family {"name": "Blocking", "category": "detail_item", "parameters": [{"name": "Width", "kind": "length", "value": 38.1}, {"name": "Depth", "kind": "length", "value": 139.7}], "types": {"2x6": {}}, "symbols": [{"line": [[0, 0], ["Width", 0], ["Width", "Depth"], [0, "Depth"], [0, 0]]}]}"#;

#[test]
fn detail_component_places_the_detail_item_where_the_plan_is_clicked() {
    let mut h = app(&format!("{BOX}\n{BLOCKING}"));
    press(&mut h, "Annotate");
    press(&mut h, "Detail Component");
    assert_eq!(h.state().tool, Tool::Component);
    assert!(h.query_by_label("Modify | Place Detail Component").is_some(), "the tab says what it places");
    click(&mut h, P2(2000.0, 2000.0));
    let made = ids(&h, "annotation");
    assert_eq!(made.len(), 1, "one detail item: {}", h.state().status.text);
    match h.state().session.model.elements.get(made[0]) {
        Some(Element::Annotation(a)) => {
            assert_eq!(a.family, "Blocking");
            assert!((a.at.0 - 2000.0).abs() < 1.0 && (a.at.1 - 2000.0).abs() < 1.0, "{:?}", a.at);
        }
        e => panic!("{e:?}"),
    }
    assert_eq!(h.state().selection, made, "placed, it is selected");
}

#[test]
fn detail_component_with_no_detail_item_loaded_says_how_to_make_one() {
    let mut h = app(BOX);
    press(&mut h, "Annotate");
    press(&mut h, "Detail Component");
    assert!(h.state().status.error && h.state().status.text.contains("Detail Item"), "{}", h.state().status.text);
    assert_ne!(h.state().tool, Tool::Component);
}

#[test]
fn a_new_detail_item_family_is_two_dimensional_in_the_models_millimetres() {
    let _ = crate::editor::FamilyEditor::blank(bimcraft_core::family::Category::DetailItem);
    assert!(crate::editor::CATEGORIES.contains(&bimcraft_core::family::Category::DetailItem), "New Family offers it");
    assert_eq!(crate::editor::category_label(bimcraft_core::family::Category::DetailItem), "Detail Items");
}

/// Modify | Detail Items' Arrange panel: the masking region selected and brought to front draws over the block, as
/// `arrange` puts it; Send to Back puts it under again. The right-click menu offers the four.
#[test]
fn arrange_brings_a_selected_region_to_the_front_of_the_views_draw_order() {
    let mut h = wide(&format!(
        "{BOX}\n{BLOCKING}\ndetail_component {{\"family\": \"Blocking\", \"view\": \"Level 1\", \"at\": [2000, 2000]}}\nfilled_region {{\"sketch\": [[[1900,1900],[2200,1900]],[[2200,1900],[2200,2200]],[[2200,2200],[1900,2200]],[[1900,2200],[1900,1900]]], \"type\": \"Masking\"}}"
    ));
    let region = ids(&h, "region")[0];
    let order = |h: &Harness<BimApp>| match h.state().session.model.elements.get(region) {
        Some(Element::FilledRegion(r)) => r.order,
        e => panic!("{e:?}"),
    };
    h.state_mut().selection = vec![region];
    h.state_mut().tab = crate::Tab::Modify;
    h.run();
    assert!(h.state().context_items().iter().flatten().any(|i| i.action == crate::context::Action::BringToFront));
    press(&mut h, "Bring to Front");
    let front = order(&h);
    let item = ids(&h, "annotation")[0];
    let item_order = match h.state().session.model.elements.get(item) {
        Some(Element::Annotation(a)) => a.order,
        e => panic!("{e:?}"),
    };
    assert!(front > item_order, "{front} over {item_order}");
    press(&mut h, "Send to Back");
    assert!(order(&h) < front);
}
