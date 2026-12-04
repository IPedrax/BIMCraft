//! The modelling view driven as a person drives it, headless: Rune's `Runtime` on the app's real state and view. A family that is not
//! adaptive offers to become so, and its {3D} is then the modelling view; the tool buttons set the tool, a click on the canvas places a
//! point, a drag moves it, Make Adaptive numbers it, and the Test Placement buttons reach the project.

use bimcraft_core::adaptive::Operation;
use bimcraft_core::family::Category;
use bimcraft_core::view3d::P3;
use rune::{Env, Runtime};

use crate::app::App;
use crate::ui::family::tests::find_on_ribbon;
use crate::ui::{on_key, poll, view};

fn window() -> Runtime<App> {
    let mut rt = Runtime::new(App::sample(), view, (1280.0, 900.0), Env::new(true, 1.0));
    rt.on_key = Some(on_key);
    rt.poll = Some(poll);
    for _ in 0..3 {
        rt.frame(0.0);
    }
    rt.update(|s, _| {
        s.new_family(Category::Generic);
    });
    for _ in 0..3 {
        rt.frame(0.0);
    }
    rt
}

fn tap(rt: &mut Runtime<App>, key: &str) {
    let at = find_on_ribbon(rt, key).unwrap_or_else(|| panic!("an element keyed {key}"));
    rt.pointer_down(at.0, at.1);
    rt.pointer_up(at.0, at.1);
    for _ in 0..3 {
        rt.frame(0.2);
    }
}

fn doc(rt: &Runtime<App>) -> &crate::family::FamilyDoc {
    rt.state.families.active_doc().expect("a document")
}

/// Where model point `p` is in the window: the canvas's middle is what `find` gives, and its size is what the layout told the modeller.
fn on_canvas(rt: &Runtime<App>, p: P3) -> (f32, f32) {
    let m = &doc(rt).adaptive.modeller;
    let (x, y, _) = m.camera.expect("a camera").project(p);
    let (cx, cy) = rt.find("family-adaptive").expect("the canvas");
    (cx - m.size.0 / 2.0 + x as f32, cy - m.size.1 / 2.0 + y as f32)
}

fn click(rt: &mut Runtime<App>, p: P3) {
    let at = on_canvas(rt, p);
    rt.pointer_move(at.0, at.1);
    rt.pointer_down(at.0, at.1);
    rt.pointer_up(at.0, at.1);
    for _ in 0..3 {
        rt.frame(0.2);
    }
}

fn nodes(rt: &Runtime<App>) -> usize {
    doc(rt).family().and_then(|f| f.adaptive.as_ref()).map_or(0, |d| d.nodes.len())
}

/// A window with a new family made adaptive by its button.
fn modelling() -> Runtime<App> {
    let mut rt = window();
    tap(&mut rt, "family-adaptive-make");
    rt
}

#[test]
fn a_family_that_is_not_adaptive_offers_to_become_so_and_its_modelling_view_replaces_3d() {
    let mut rt = window();
    assert!(find_on_ribbon(&mut rt, "family-adaptive-make").is_some() && find_on_ribbon(&mut rt, "family-adaptive-panel").is_some());
    assert!(rt.find("family-adaptive").is_none() && rt.find("family-adaptive-point").is_none(), "no tools before it is adaptive");
    tap(&mut rt, "family-adaptive-make");
    assert!(doc(&rt).is_adaptive() && doc(&rt).modelling());
    assert!(rt.find("family-adaptive").is_some() && rt.find("family3d").is_none() && rt.find("family-canvas").is_none());
    for key in ["family-adaptive-modify", "family-adaptive-point", "family-adaptive-line", "family-adaptive-set", "family-adaptive-show"] {
        assert!(find_on_ribbon(&mut rt, key).is_some(), "{key}");
    }
    assert!(find_on_ribbon(&mut rt, "family-adaptive-make").is_none(), "it is adaptive now");
    assert!(rt.find("family-adaptive-ground").is_some() && rt.find("family-adaptive-datums").is_some(), "the view is drawn");
    assert!(rt.find("family-adaptive-empty").is_some(), "an empty family says where to begin");
    // A plan is one button away, and the modelling view again.
    tap(&mut rt, "family-view-0");
    assert!(rt.find("family-canvas").is_some() && rt.find("family-adaptive").is_none());
    tap(&mut rt, "family-view-3d");
    assert!(rt.find("family-adaptive").is_some());
}

#[test]
fn point_element_places_a_point_where_the_canvas_is_clicked_and_make_adaptive_numbers_it() {
    let mut rt = modelling();
    tap(&mut rt, "family-adaptive-point");
    assert!(rt.find("family-adaptive-placement").is_some(), "Placement Plane shows while a tool draws");
    click(&mut rt, [500., 500., 0.]);
    assert_eq!(nodes(&rt), 1, "{:?}", rt.state.message);
    assert!(rt.find("family-adaptive-empty").is_none(), "something is drawn now");
    // Modify, the point made still selected: Make Adaptive is offered, and numbers it.
    tap(&mut rt, "family-adaptive-modify");
    assert!(find_on_ribbon(&mut rt, "family-adaptive-adaptive").is_some(), "Make Adaptive shows with a point selected");
    assert!(find_on_ribbon(&mut rt, "family-adaptive-solid").is_none(), "Create Form shows with a line selected");
    tap(&mut rt, "family-adaptive-adaptive");
    let numbered = doc(&rt).family().and_then(|f| f.adaptive.as_ref()).and_then(|d| d.number("point1"));
    assert_eq!(numbered, Some(1));
    assert!(rt.find("family-adaptive-number-point1").is_some(), "a placement point is numbered in the view");
    // Make Adaptive again is a toggle.
    tap(&mut rt, "family-adaptive-adaptive");
    assert_eq!(doc(&rt).family().and_then(|f| f.adaptive.as_ref()).and_then(|d| d.number("point1")), None);
    assert!(rt.find("family-adaptive-number-point1").is_none());
}

#[test]
fn a_point_dragged_with_the_pointer_moves_once_the_press_is_let_go() {
    let mut rt = modelling();
    tap(&mut rt, "family-adaptive-point");
    click(&mut rt, [500., 500., 0.]);
    tap(&mut rt, "family-adaptive-modify");
    let before = doc(&rt).adaptive.seen.as_ref().and_then(|s| s.eval.origin("point1")).expect("the point");
    let from = on_canvas(&rt, before);
    rt.pointer_move(from.0, from.1);
    rt.frame(0.2);
    assert_eq!(
        doc(&rt).adaptive.modeller.hovered.as_ref().map(|h| h.id().to_string()),
        Some("point1".to_string()),
        "the pointer is over it"
    );
    rt.pointer_down(from.0, from.1);
    for k in 1..=4 {
        rt.pointer_move(from.0 + 20.0 * k as f32, from.1 - 5.0 * k as f32);
        rt.frame(0.2);
    }
    assert!(doc(&rt).adaptive.work.is_some(), "the working copy follows the pointer");
    rt.pointer_up(from.0 + 80.0, from.1 - 20.0);
    rt.frame(0.2);
    assert!(doc(&rt).adaptive.work.is_none(), "committed on release");
    let after = doc(&rt).adaptive.seen.as_ref().and_then(|s| s.eval.origin("point1")).expect("the point");
    assert!(after[2].abs() < 1e-6 && (after[0] - before[0]).abs() + (after[1] - before[1]).abs() > 100.0, "{before:?} -> {after:?}");
    assert_eq!(nodes(&rt), 1);
    assert!(rt.state.family_undo(), "one Undo");
    rt.frame(0.2);
    assert_eq!(doc(&rt).adaptive.seen.as_ref().and_then(|s| s.eval.origin("point1")), Some(before));
}

#[test]
fn a_closed_profile_selected_offers_create_form_and_the_depth_box_takes_a_number() {
    let mut rt = modelling();
    tap(&mut rt, "family-adaptive-point");
    for p in [[0., 0., 0.], [2000., 0., 0.], [2000., 1500., 0.], [0., 1500., 0.]] {
        click(&mut rt, p);
    }
    tap(&mut rt, "family-adaptive-line");
    for p in [[0., 0., 0.], [2000., 0., 0.], [2000., 1500., 0.], [0., 1500., 0.], [0., 0., 0.]] {
        click(&mut rt, p);
    }
    for key in ["family-adaptive-solid", "family-adaptive-void", "family-adaptive-depth"] {
        assert!(find_on_ribbon(&mut rt, key).is_some(), "{key} shows with a profile selected");
    }
    tap(&mut rt, "family-adaptive-solid");
    let made = doc(&rt)
        .family()
        .and_then(|f| f.adaptive.as_ref())
        .is_some_and(|d| d.nodes.iter().any(|n| matches!(n.operation, Operation::Extrude { .. })));
    assert!(made, "{:?}", rt.state.message);
    assert!(rt.find("family-adaptive-ground").is_some(), "the form is drawn with the rest");
    assert!(find_on_ribbon(&mut rt, "family-adaptive-solid").is_none(), "the form is what is selected now, not a line");
}

#[test]
fn the_test_placement_buttons_reach_the_project() {
    let mut rt = window();
    tap(&mut rt, "family-adaptive-panel");
    assert!(doc(&rt).modelling(), "the four-point panel is adaptive and shown");
    assert!(
        find_on_ribbon(&mut rt, "family-adaptive-replay").is_none() && find_on_ribbon(&mut rt, "family-adaptive-apply").is_none(),
        "no instance to replay or apply to"
    );
    assert!(rt.find("family-adaptive-number-p1").is_some(), "its placement points are numbered in the view");
    tap(&mut rt, "family-adaptive-place");
    assert!(rt.state.session.model.families.get("Family1").is_some_and(|f| f.adaptive.is_some()), "{:?}", rt.state.message);
    let instances = rt.state.session.model.elements.iter().filter(|(_, e)| e.family().is_some_and(|(f, _)| f == "Family1")).count();
    assert_eq!(instances, 1, "{:?}", rt.state.message);
    tap(&mut rt, "family-adaptive-capture");
    assert!(
        rt.state.message.as_deref().is_some_and(|m| m.contains("select adaptive instances")),
        "nothing selected in the project: {:?}",
        rt.state.message
    );
    tap(&mut rt, "family-adaptive-reset");
    assert!(rt.state.message.is_none(), "{:?}", rt.state.message);
}
