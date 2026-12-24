//! The dimensions' part of the family window driven as a person drives it, headless: Rune's `Runtime` on the app's real state and view. The
//! ribbon's dimension buttons put a tool in hand, Create Parameter's dialog opens for a dimension selected, and the question "Constraints are not
//! satisfied" is answered by its buttons.

use bimcraft_core::family::constraints::Unsat;
use bimcraft_core::family::select::Picked;
use bimcraft_core::family::views::Which;
use bimcraft_core::family::{Category, DimKind, DimRef, DimView, FamilyDimension};
use bimcraft_core::ids::Guid;
use rune::{Env, Runtime};
use serde_json::json;

use crate::app::App;
use crate::family::dims::{Retry, Tool};
use crate::ui::family::tests::find_on_ribbon;
use crate::ui::{on_key, view};

fn window() -> Runtime<App> {
    let mut rt = Runtime::new(App::sample(), view, (1280.0, 800.0), Env::new(true, 1.0));
    rt.on_key = Some(on_key);
    for _ in 0..3 {
        rt.frame(0.0);
    }
    rt.update(|s, _| {
        s.new_family(Category::Furniture);
        s.family_show(Which::Plan);
    });
    for _ in 0..3 {
        rt.frame(0.0);
    }
    rt
}

fn settle(rt: &mut Runtime<App>) {
    for _ in 0..60 {
        rt.frame(1.0 / 60.0);
    }
}

/// A press on an element keyed `key`; a dialog takes presses once it has come to rest.
fn tap(rt: &mut Runtime<App>, key: &str) {
    settle(rt);
    let at = find_on_ribbon(rt, key).unwrap_or_else(|| panic!("an element keyed {key}"));
    rt.pointer_down(at.0, at.1);
    rt.pointer_up(at.0, at.1);
    for _ in 0..2 {
        rt.frame(0.0);
    }
}

fn tool(rt: &Runtime<App>) -> Option<Tool> {
    rt.state.families.active_doc().and_then(|d| d.dims.tool)
}

#[test]
fn the_tool_bars_buttons_put_a_tool_in_hand() {
    let mut rt = window();
    for key in ["family-tool-dimension", "family-tool-radial", "family-tool-diameter", "family-tool-angular", "family-tool-align"] {
        assert!(find_on_ribbon(&mut rt, key).is_some(), "{key}");
    }
    assert!(rt.find("family-label-none").is_none(), "no dimension selected: no label");
    tap(&mut rt, "family-tool-dimension");
    assert_eq!(tool(&rt), Some(Tool::Dimension(DimKind::Aligned)));
    tap(&mut rt, "family-tool-align");
    assert_eq!(tool(&rt), Some(Tool::Align));
    tap(&mut rt, "family-tool-angular");
    assert_eq!(tool(&rt), Some(Tool::Dimension(DimKind::Angular)));
}

#[test]
fn a_dimension_selected_has_its_label_buttons_and_the_question_is_answered_by_its_buttons() {
    let mut rt = window();
    // A dimension between two planes of the new piece's own, selected: Width (a length parameter of the family) is a label to pick.
    let mut dim = FamilyDimension {
        id: 0,
        pinned: false,
        guid: Guid::new(),
        view: DimView::Plan,
        refs: Vec::new(),
        at: [0.0, -900.0, 0.0],
        label: None,
        locked: Vec::new(),
        equal: false,
        alignment: false,
        kind: DimKind::Aligned,
    };
    rt.update(|s, _| {
        if let Some(doc) = s.families.active_doc_mut() {
            let made = doc.edit(json!({"ref_planes": [
                {"guid": "11111111-1111-4111-8111-000000000001", "name": "Left", "start": [-500, -2000, 0], "end": [-500, 2000, 0], "up": [0, 0, 1]},
                {"guid": "11111111-1111-4111-8111-000000000002", "name": "Right", "start": [500, -2000, 0], "end": [500, 2000, 0], "up": [0, 0, 1]}]}));
            assert!(made.is_ok(), "{made:?}");
        }
    });
    let planes: Vec<Guid> = rt
        .state
        .families
        .active_doc()
        .and_then(|d| d.family())
        .map(|f| f.planes.iter().filter(|p| !p.datum()).map(|p| p.guid).collect())
        .unwrap_or_default();
    assert_eq!(planes.len(), 2);
    dim.refs = planes.iter().map(|g| DimRef::Plane(*g)).collect();
    let guid = dim.guid;
    rt.update(move |s, _| {
        if let Some(doc) = s.families.active_doc_mut() {
            let added = doc.add_dimension(dim);
            assert!(added.is_ok(), "{added:?}");
            doc.selection.apply(&[Picked::Dimension(guid)], crate::family::select::How::Replace);
        }
    });
    for _ in 0..3 {
        rt.frame(0.0);
    }
    assert!(rt.find("family-label-none").is_some() && rt.find("family-label-create").is_some(), "the label buttons");
    tap(&mut rt, "family-label-0");
    let label = rt.state.families.active_doc().and_then(|d| d.family()).and_then(|f| f.dimensions.first().and_then(|d| d.label.clone()));
    assert!(label.is_some(), "the first length parameter is the label");
    tap(&mut rt, "family-label-create");
    assert!(rt.find("family-parameter-ok").is_some(), "Create Parameter's dialog");
    tap(&mut rt, "family-parameter-cancel");
    assert!(rt.find("family-parameter-ok").is_none());
    // The question: asked with no dimension in it, it has no Remove Constraints; Cancel lets it go.
    rt.update(|s, _| {
        if let Some(doc) = s.families.active_doc_mut() {
            doc.ask_unsatisfied(
                Unsat { message: "Constraints are not satisfied: test".into(), dims: Vec::new(), over: false },
                Retry::Patch(json!({})),
            );
        }
    });
    for _ in 0..3 {
        rt.frame(0.0);
    }
    assert!(rt.find("family-constraints-cancel").is_some(), "the question is asked");
    assert!(rt.find("family-constraints-remove").is_none(), "with no dimension in it there is nothing to remove");
    tap(&mut rt, "family-constraints-cancel");
    assert!(rt.state.families.active_doc().is_some_and(|d| d.dims.unsatisfied.is_none()));
}
