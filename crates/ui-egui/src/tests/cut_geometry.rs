//! Cut Geometry and Uncut Geometry on project plans.

use super::*;

/// A wall along x, and a cutter at (3000, 0): a void 400 by 800 from 900 to 1500 up, which a plan doesn't draw, and a marker
/// 100 square at (3000, -600), which it does. The tool picks the cutter by the void's outline (its east side at x 3200) or its
/// place, not by the marker.
const CUTTER: &str = r#"family {"name": "Cutter", "category": "generic", "types": {"A": {}}, "options": {"cut_with_voids_when_loaded": true}, "forms": [{"void": true, "profile": [[-200, -400], [200, -400], [200, 400], [-200, 400]], "from": 900, "to": 1500}, {"profile": [[-50, -650], [50, -650], [50, -550], [-50, -550]], "from": 0, "to": 50}]}
wall {"points": [[0, 0], [6000, 0]], "height": 3000}
component {"family": "Cutter", "at": [3000, 0]}"#;

/// On the void's east side, clear of the wall.
const EDGE: P2 = P2(3200.0, -300.0);
const CUT_TARGET_PROMPT: &str = "Pick the element to cut: a wall, floor, roof, ceiling, component or toposolid.";
const UNCUT_TARGET_PROMPT: &str = "Pick the element to uncut.";

fn cuts(h: &Harness<BimApp>) -> usize {
    let m = &h.state().session.model;
    ids(h, "wall").iter().map(|w| m.wall(*w).map_or(0, |w| w.void_cuts.len())).sum()
}

#[test]
fn cut_geometry_takes_the_wall_then_the_cutter_and_uncut_takes_it_back() {
    let mut h = app(CUTTER);
    topmost(&mut h, "Modify");
    press_in_panel(&mut h, "Geometry", "Cut");
    press(&mut h, "Cut Geometry");
    assert_eq!(h.state().prompt(), CUT_TARGET_PROMPT);
    // A click on empty canvas selects no target.
    click(&mut h, P2(3000.0, -1000.0));
    assert!(matches!(h.state().tool, Tool::CutGeometry { target: None, .. }));
    click(&mut h, P2(1000.0, 0.0));
    assert_eq!(
        h.state().prompt(),
        "Pick the component whose voids cut the wall, or a toposolid to cut away what lies in the ground. Esc picks another wall."
    );
    h.hover_at(h.state().screen(EDGE));
    super::join_geometry::save_cut_join_screenshot(&mut h, "cut-wall-pick");
    // The marker the plan draws is not what the second pick takes; the void's edge is.
    click(&mut h, P2(3000.0, -600.0));
    assert_eq!(cuts(&h), 0);
    click(&mut h, EDGE);
    assert_eq!(cuts(&h), 1, "{:?}", h.state().status);
    // The tool goes on, for the next wall.
    assert!(matches!(h.state().tool, Tool::CutGeometry { uncut: false, target: None }));
    press_in_panel(&mut h, "Geometry", "Cut");
    press(&mut h, "Uncut Geometry");
    assert_eq!(h.state().prompt(), UNCUT_TARGET_PROMPT);
    click(&mut h, P2(1000.0, 0.0));
    assert_eq!(h.state().prompt(), "Pick the component that no longer cuts the wall. Esc picks another wall.");
    assert_eq!(cuts(&h), 1);
    click(&mut h, EDGE);
    assert_eq!(cuts(&h), 0, "{:?}", h.state().status);
}

#[test]
fn gu_starts_cut_geometry_and_esc_lets_go_of_the_target_then_the_tool() {
    let mut h = app(CUTTER);
    let before = h.state().session.model.elements.clone();
    shortcut(&mut h, "GU");
    assert!(matches!(h.state().tool, Tool::CutGeometry { uncut: false, target: None }));
    click(&mut h, P2(1000.0, 0.0));
    assert!(matches!(h.state().tool, Tool::CutGeometry { target: Some(_), .. }));
    key(&mut h, Key::Escape);
    assert!(matches!(h.state().tool, Tool::CutGeometry { target: None, .. }));
    key(&mut h, Key::Escape);
    assert_eq!(h.state().tool, Tool::Modify);
    assert_eq!(h.state().session.model.elements, before, "Esc twice edits nothing");
}

#[test]
fn a_cut_the_core_refuses_says_why_and_leaves_the_wall() {
    // The family's flag off: Cut is refused with the core's reason.
    let script = CUTTER.replace("\"cut_with_voids_when_loaded\": true", "\"cut_with_voids_when_loaded\": false");
    let mut h = app(&script);
    shortcut(&mut h, "GU");
    click(&mut h, P2(1000.0, 0.0));
    click(&mut h, EDGE);
    assert_eq!(cuts(&h), 0);
    // In the window's words: what to do there, not the command's JSON.
    let status = &h.state().status;
    assert!(status.error, "{status:?}");
    assert_eq!(
        status.text,
        "Cutter isn't set to Cut with Voids When Loaded. Turn it on in the family's Family Category and Parameters, then cut."
    );
    // A cutter whose voids miss the wall: offered, refused in the window's words.
    let away = CUTTER.replace(r#""at": [3000, 0]"#, r#""at": [3000, 3000]"#);
    let mut h = app(&away);
    shortcut(&mut h, "GU");
    click(&mut h, P2(1000.0, 0.0));
    click(&mut h, P2(3200.0, 2700.0));
    assert_eq!(cuts(&h), 0);
    assert_eq!(
        h.state().status.text,
        "The component's voids don't reach the wall. Move it so they pass into the wall, then cut.",
        "{:?}",
        h.state().status
    );
}

#[test]
fn a_void_only_family_is_picked_by_its_outline_and_uncut_finds_a_sleeping_tie() {
    // Only the void: the plan draws nothing of the component.
    let script = CUTTER.replace(r#", {"profile": [[-50, -650], [50, -650], [50, -550], [-50, -550]], "from": 0, "to": 50}"#, "");
    assert!(!script.contains("-650"));
    let mut h = app(&script);
    shortcut(&mut h, "GU");
    click(&mut h, P2(1000.0, 0.0));
    click(&mut h, EDGE);
    assert_eq!(cuts(&h), 1, "{:?}", h.state().status);
    // The family's flag off, the tie sleeps and cuts nothing; Uncut still finds it by the void's outline.
    key(&mut h, Key::Escape);
    key(&mut h, Key::Escape);
    h.state_mut().session.execute("family", &json!({"name": "Cutter", "options": {"cut_with_voids_when_loaded": false}})).unwrap();
    h.run();
    topmost(&mut h, "Modify");
    press_in_panel(&mut h, "Geometry", "Cut");
    press(&mut h, "Uncut Geometry");
    click(&mut h, P2(1000.0, 0.0));
    click(&mut h, EDGE);
    assert_eq!(cuts(&h), 0, "{:?}", h.state().status);
}

/// The actual desktop pick, cut and restoration of one of two panel occurrences, in each canvas look.
#[test]
fn a_panel_can_be_cut_and_restored_in_the_desktop_plan() {
    let source = format!(
        r#"{}
family {{"name":"Panel","types":{{"A":{{}}}},"forms":[{{"profile":[[0,-1000],[5000,-1000],[5000,1000],[0,1000]],"from":1050,"to":1250}}]}}
component {{"family":"Panel","at":[0,0]}}
component {{"family":"Panel","at":[5500,0]}}
component {{"family":"Cutter","at":[3000,0]}}"#,
        CUTTER.lines().next().unwrap()
    );
    for (look, dark, light_canvas) in [("light", false, false), ("dark", true, false), ("dark-ui-light-canvas", true, true)] {
        if dark && std::env::var_os("BIMCRAFT_CUT_JOIN_SHOTS").is_none() {
            continue;
        }
        let mut h = wide(&source);
        h.ctx.set_theme(if dark { egui::ThemePreference::Dark } else { egui::ThemePreference::Light });
        h.state_mut().light_canvas = light_canvas;
        h.set_size(egui::vec2(1600., 900.));
        h.run();
        press(&mut h, "Zoom to Fit");
        topmost(&mut h, "Modify");
        let save = |h: &mut Harness<BimApp>, stage: &str| {
            super::join_geometry::save_cut_join_screenshot(h, &format!("cut-panel-{stage}-{look}"));
        };
        shortcut(&mut h, "GU");
        let panel_edge = P2(1500., -1000.);
        h.hover_at(h.state().screen(panel_edge));
        h.run();
        assert_eq!(h.state().prompt(), CUT_TARGET_PROMPT);
        save(&mut h, "01-target");
        click(&mut h, panel_edge);
        let Tool::CutGeometry { target: Some(panel), .. } = h.state().tool else { panic!("expected a selected panel") };
        assert!(
            matches!(h.state().session.model.elements.get(panel),Some(bimcraft_core::model::Element::Component(c)) if c.family=="Panel" && c.at==P2(0.,0.))
        );
        assert_eq!(h.state().prompt(), "Pick the component whose voids cut the element. Esc picks another element.");
        h.hover_at(h.state().screen(EDGE));
        save(&mut h, "02-cutter");
        click(&mut h, EDGE);
        let linked = |h: &Harness<BimApp>| h.state().session.model.elements.get(panel).unwrap().void_cuts().unwrap().len();
        assert_eq!(linked(&h), 1, "{:?}", h.state().status);
        key(&mut h, Key::Escape);
        h.hover_at(h.state().screen(P2(5250., -1250.)));
        save(&mut h, "03-cut");
        topmost(&mut h, "Modify");
        press_in_panel(&mut h, "Geometry", "Cut");
        press(&mut h, "Uncut Geometry");
        assert_eq!(h.state().prompt(), UNCUT_TARGET_PROMPT);
        click(&mut h, panel_edge);
        assert_eq!(h.state().tool, Tool::CutGeometry { uncut: true, target: Some(panel) });
        assert_eq!(h.state().prompt(), "Pick the component to remove its cut. Esc picks another element.");
        assert_eq!(linked(&h), 1);
        click(&mut h, EDGE);
        assert_eq!(linked(&h), 0, "{:?}", h.state().status);
        key(&mut h, Key::Escape);
        h.hover_at(h.state().screen(P2(5250., -1250.)));
        save(&mut h, "04-restored");
    }
}
