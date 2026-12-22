//! Annotate > Detail Component: a detail item's type placed in the plan where clicked, at its size in the building, and
//! File > New > Family's Detail Items.

use super::*;

/// A 2x6 block in section: 38.1 by 139.7 mm.
const BLOCKING: &str = r#"family {"name": "Blocking", "category": "annotation", "options": {"scale_with_view": false}, "parameters": [{"name": "Width", "kind": "length", "value": 38.1}, {"name": "Depth", "kind": "length", "value": 139.7}], "types": {"2x6": {}}, "symbols": [{"line": [[0, 0], ["Width", 0], ["Width", "Depth"], [0, "Depth"], [0, 0]]}]}"#;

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
    // One category: a Generic Annotation with Scale with View off, which New Family offers as Detail Items.
    let f = crate::editor::FamilyEditor::blank_detail(false).family().unwrap_or_else(|e| panic!("{e}"));
    assert!(f.is_detail_item() && f.category == bimcraft_core::family::Category::Annotation, "{f:?}");
    let mut h = app(BOX);
    h.state_mut().new_family_dialog = Some(crate::editor::Template::Of(bimcraft_core::family::Category::Generic));
    h.run();
    assert!(h.query_by_label("Detail Items").is_some(), "the dialog lists it");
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

/// A run of 2x blocking: line-based, as long as the distance between its two points.
const RUN: &str = r#"family {"name": "Blocking Run", "category": "annotation", "options": {"scale_with_view": false, "line_based": true}, "types": {"2x": {}}, "symbols": [{"line": [[0, 0], ["Length", 0], ["Length", 38], [0, 38], [0, 0]]}]}"#;

/// A line-based detail item takes two clicks, its start and its end, as a detail line does; selected, a grip at each end
/// stretches it, the other end staying.
#[test]
fn a_line_based_detail_item_is_placed_by_two_clicks_and_stretched_by_its_end_grip() {
    let mut h = app(&format!("{BOX}\n{RUN}"));
    press(&mut h, "Annotate");
    press(&mut h, "Detail Component");
    click(&mut h, P2(1000.0, 2000.0));
    assert!(ids(&h, "annotation").is_empty(), "the first click is its start");
    assert!(h.state().detail_start.is_some(), "{} {:?}", h.state().status.text, h.state().tool);
    click(&mut h, P2(3000.0, 2000.0));
    let made = ids(&h, "annotation");
    assert_eq!(made.len(), 1, "the second places it: {}", h.state().status.text);
    let ends = |h: &Harness<BimApp>| match h.state().session.model.elements.get(made[0]) {
        Some(Element::Annotation(a)) => (a.at, a.end.unwrap_or_else(|| panic!("no end"))),
        e => panic!("{e:?}"),
    };
    let (a, b) = ends(&h);
    assert!(a.dist(P2(1000.0, 2000.0)) < 1.0 && b.dist(P2(3000.0, 2000.0)) < 1.0, "{a:?} {b:?}");
    assert_eq!(h.state().selection, made);
    h.state_mut().tab = crate::Tab::Modify;
    drag(&mut h, P2(3000.0, 2000.0), P2(2500.0, 2600.0));
    let (a2, b2) = ends(&h);
    assert!(a2.dist(a) < 1e-6, "the start stays: {a2:?}");
    assert!(b2.dist(P2(2500.0, 2600.0)) < 1.0, "the end goes where it is dropped: {b2:?}");
}

#[test]
fn new_family_offers_a_line_based_detail_item_template() {
    let mut h = app(BOX);
    h.state_mut().new_family_dialog = Some(crate::editor::Template::DetailItem { line_based: true });
    h.run();
    assert!(h.query_by_label("Detail Item line based").is_some(), "the dialog lists it");
    press(&mut h, "OK");
    let f = h.state().active_family().map(|d| d.family()).unwrap_or_else(|| panic!("no family document")).unwrap_or_else(|e| panic!("{e}"));
    assert!(f.line_based && f.parameters.iter().any(|p| p.name == "Length" && p.instance), "{f:?}");
}

/// In a section, where blocking is drawn most: two clicks place a run along the section, and its end grip stretches it.
/// Selected, the Inspector counts it under Detail Items, as Revit's does.
#[test]
fn in_a_section_a_line_based_detail_item_is_placed_by_two_clicks_and_stretched_by_its_grip() {
    let mut h = app(&format!("{BOX}\n{RUN}\nsection {{\"name\": \"Across\", \"start\": [-1000, 3000], \"end\": [9000, 3000]}}"));
    let across = ids(&h, "section")[0];
    h.state_mut().open_sheet(Sheet::Section(across));
    h.run();
    press(&mut h, "Annotate");
    press(&mut h, "Detail Component");
    click(&mut h, P2(3000.0, 1500.0));
    click(&mut h, P2(6000.0, 1500.0));
    let made = ids(&h, "annotation");
    assert_eq!(made.len(), 1, "{}", h.state().status.text);
    let ends = |h: &Harness<BimApp>| match h.state().session.model.elements.get(made[0]) {
        Some(Element::Annotation(a)) => (a.at, a.end.unwrap_or_else(|| panic!("no end"))),
        e => panic!("{e:?}"),
    };
    let (a, b) = ends(&h);
    assert!(a.dist(P2(3000.0, 1500.0)) < 1.0 && b.dist(P2(6000.0, 1500.0)) < 1.0, "in the section's terms: {a:?} {b:?}");
    h.state_mut().tab = crate::Tab::Modify;
    h.run();
    assert!(h.query_by_label_contains("Detail Items (1)").is_some(), "counted as a detail item");
    drag(&mut h, P2(6000.0, 1500.0), P2(5000.0, 2200.0));
    let (a2, b2) = ends(&h);
    assert!(a2.dist(a) < 1e-6 && b2.dist(P2(5000.0, 2200.0)) < 1.0, "{a2:?} {b2:?}");
}

/// A line-based family loaded over a point-based one of its name whose items are placed is refused, and the document says
/// what to do.
#[test]
fn loading_a_line_based_family_over_placed_point_based_ones_is_refused_with_what_to_do() {
    let mut h =
        app(&format!("{BOX}\n{BLOCKING}\ndetail_component {{\"family\": \"Blocking\", \"view\": \"Level 1\", \"at\": [2000, 2000]}}"));
    let was = h.state().session.model.to_json().unwrap_or_default();
    let dir = std::env::temp_dir().join(format!("bimcraft-line-based-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap_or_else(|e| panic!("{e}"));
    let file = dir.join("Blocking.bimf");
    let family = r#"{"name": "Blocking", "category": "annotation", "scale_with_view": false, "line_based": true, "parameters": [{"name": "Length", "instance": true, "value": 304.8}], "types": {"2x6": {}}, "symbols": [{"line": [[0, 0], ["Length", 0]]}]}"#;
    std::fs::write(&file, family).unwrap_or_else(|e| panic!("{e}"));
    h.state_mut().open_family_file(&file);
    h.run();
    press(&mut h, "Load into Project");
    if h.query_by_label("Overwrite the existing version").is_some() {
        press(&mut h, "Overwrite the existing version");
    }
    let problem = h.state().active_family().and_then(|e| e.problem().map(String::from)).unwrap_or_default();
    assert!(problem.contains("line_based") && problem.contains("Delete them"), "{problem}");
    assert_eq!(h.state().session.model.to_json().unwrap_or_default(), was, "the project is as it was");
    let _ = std::fs::remove_dir_all(&dir);
}
