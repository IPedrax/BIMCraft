//! Pick Edges in the family document: a sweep's path taken from edges of another form, which it follows from then on. The edge
//! under the pointer is lit, Tab takes the whole edge of a face, a click adds or lets go, Other Face stands the profile on the
//! other face; a Swept Blend takes a profile family for each end.
use super::family_views::{editor, view};
use super::*;
use bimcraft_core::family::faces::FormFace;
use bimcraft_core::ids::Guid;
use egui::accesskit::Role;

const BOARD: &str = r#"family {"name": "Board", "category": "profile", "types": {"Small": {}, "Large": {"H": 60}}, "parameters": [{"name": "H", "value": 30}], "profile": [{"start": [0, 0], "end": [20, 0]}, {"start": [20, 0], "end": [20, "H"]}, {"start": [20, "H"], "end": [0, "H"]}, {"start": [0, "H"], "end": [0, 0]}]}"#;
const BOX: &str = r#"family {"name": "Box", "category": "generic", "parameters": [{"name": "W", "value": 1000}], "types": {"T": {}, "Wide": {"W": 1400}}, "forms": [{"profile": [[0, 0], ["W", 0], ["W", 500], [0, 500]], "from": 0, "to": 300}]}"#;

/// A gabled house, its front to the south: an eave runs along each side, a rake up each slope.
const GABLE: &str = r#"family {"name": "Box", "category": "generic", "types": {"T": {}}, "forms": [{"plane": "xz", "sketch": [{"start": [-500, 0], "end": [500, 0]}, {"start": [500, 0], "end": [500, 400]}, {"start": [500, 400], "end": [0, 700]}, {"start": [0, 700], "end": [-500, 400]}, {"start": [-500, 400], "end": [-500, 0]}], "from": 0, "to": 1200}]}"#;

fn open(tool: &str) -> Harness<'static, BimApp> {
    open_on(BOX, tool)
}

fn open_on(family: &str, tool: &str) -> Harness<'static, BimApp> {
    open_in(app(&format!("{BOARD}\n{family}")), tool)
}

fn open_in(mut h: Harness<'static, BimApp>, tool: &str) -> Harness<'static, BimApp> {
    h.set_size(vec2(1600.0, 1000.0));
    h.state_mut().edit_family("Box");
    for _ in 0..3 {
        h.run();
    }
    view(&mut h, None);
    button(&mut h, tool);
    button(&mut h, "Pick Edges");
    for _ in 0..3 {
        h.run();
    }
    h
}

fn editor_mut<'a>(h: &'a mut Harness<'_, BimApp>) -> &'a mut crate::editor::FamilyEditor {
    h.state_mut().active_family_mut().expect("a family open")
}

fn button(h: &mut Harness<BimApp>, label: &str) {
    h.get_by_role_and_label(Role::Button, label).click();
    h.run();
    h.run();
}

fn pick(h: &mut Harness<BimApp>, list: &str, item: &str) {
    h.get_by_role_and_label(Role::ComboBox, list).click();
    h.run();
    h.run();
    button(h, item);
}

fn title(h: &Harness<BimApp>) -> &'static str {
    editor(h).sketch_title().unwrap_or("")
}

fn status(h: &Harness<BimApp>) -> String {
    h.state().status.text.clone()
}

/// Where the model's `p` shows in {3D}.
fn at(h: &Harness<BimApp>, p: [f64; 3]) -> Pos2 {
    editor(h).drawn_3d().expect("{3D} drawn").screen(h.state().view_rect, p)
}

fn click(h: &mut Harness<BimApp>, p: [f64; 3]) {
    let at = at(h, p);
    click_at(h, at);
    h.run();
}

fn legs(h: &Harness<BimApp>) -> usize {
    editor(h).sketch.as_ref().map_or(0, |s| s.follow.legs.len())
}

/// The middles of the top's four edges: front, right, back and left.
const TOP: [[f64; 3]; 4] = [[500.0, 0.0, 300.0], [1000.0, 250.0, 300.0], [500.0, 500.0, 300.0], [0.0, 250.0, 300.0]];

/// The box round form 2 for type `t`.
fn bounds(h: &Harness<BimApp>, t: &str) -> ([f64; 3], [f64; 3]) {
    let f = editor(h).draft_family().unwrap();
    let values = f.values(t, &Default::default()).unwrap();
    let s = f.shapes(&values).into_iter().find(|s| s.index == 1).expect("the sweep builds");
    (s.min, s.max)
}

#[test]
fn a_click_follows_an_edge_and_the_sweep_moves_with_the_form() {
    let mut h = open("Sweep");
    assert_eq!(title(&h), "Modify | Sweep > Pick Edges");
    assert!(h.query_by_role_and_label(Role::Button, "Rectangle").is_none(), "nothing to draw here");
    click(&mut h, TOP[0]);
    assert_eq!(legs(&h), 1, "{}", status(&h));
    click(&mut h, TOP[1]);
    assert_eq!(legs(&h), 2);
    // Down the corner where they meet: off the top's plane. Then let go again by a second click, and back by Ctrl+Z.
    click(&mut h, TOP[1]);
    assert_eq!(legs(&h), 1, "a second click lets it go");
    h.state_mut().family_undo();
    h.run();
    assert_eq!(legs(&h), 2, "Ctrl+Z brings it back");
    button(&mut h, "Finish Edit Mode");
    assert_eq!(title(&h), "Modify | Sweep", "{}", status(&h));
    pick(&mut h, "Select Profile", "Board : Small");
    button(&mut h, "Finish Edit Mode");
    assert!(!editor(&h).sketching(), "{}", status(&h));
    let f = editor(&h).draft_family().unwrap();
    assert!(f.forms[1].routed() && f.forms[1].sketch.is_empty());
    assert!(f.forms[1].legs().iter().all(|l| !l.guid.is_nil()));
    // The profile stands on the top, out past the front and the right, and follows the box as its width changes.
    for (t, w) in [("T", 1000.0), ("Wide", 1400.0)] {
        let (lo, hi) = bounds(&h, t);
        assert!((hi[0] - w - 20.0).abs() < 1e-6 && (lo[1] + 20.0).abs() < 1e-6, "{t}: {lo:?} {hi:?}");
        assert!((lo[2] - 300.0).abs() < 1e-6 && (hi[2] - 330.0).abs() < 1e-6, "{t}: {lo:?} {hi:?}");
    }
    // Edit Sweep opens it as it was, and Finish keeps it the same form.
    let was = f.forms[1].clone();
    editor_mut(&mut h).edit_form_sketch(1).unwrap();
    h.run();
    assert_eq!(legs(&h), 2);
    button(&mut h, "Finish Edit Mode");
    assert_eq!(editor(&h).draft_family().unwrap().forms[1], was, "{}", status(&h));
    // The box can't be deleted from under it.
    editor_mut(&mut h).select_only_form(0);
    let e = editor_mut(&mut h).delete_selected().unwrap_err();
    assert!(e.contains("Form 2's path follows"), "{e}");
}

#[test]
fn tab_takes_the_whole_edge_of_a_face_then_of_the_other() {
    let mut h = open("Sweep");
    let over = at(&h, TOP[0]);
    h.hover_at(over);
    h.run();
    h.key_press(Key::Tab);
    h.run();
    click_at(&mut h, over);
    assert_eq!(legs(&h), 4, "the top's four edges");
    let on = |h: &Harness<BimApp>| editor(h).sketch.as_ref().unwrap().follow.on_face.clone();
    assert_eq!(on(&h), Some(FormFace::End));
    assert!(editor(&h).sketch.as_ref().unwrap().follow.route().is_some_and(|r| r.closed));
    // The same again lets them all go.
    h.hover_at(over);
    h.run();
    let tabs = editor(&h).sketch.as_ref().unwrap().follow.legs.len();
    click_at(&mut h, over);
    assert_eq!(legs(&h), 0, "from {tabs}");
    // Twice: the front's four, down its sides.
    h.hover_at(over + vec2(0.0, 200.0));
    h.run();
    h.hover_at(over);
    h.run();
    h.key_press(Key::Tab);
    h.run();
    h.key_press(Key::Tab);
    h.run();
    click_at(&mut h, over);
    assert_eq!(legs(&h), 4);
    assert!(matches!(on(&h), Some(FormFace::Side { .. })), "{:?}", on(&h));
}

#[test]
fn other_face_stands_the_profile_on_the_side_and_cancel_puts_the_path_back() {
    let mut h = open("Sweep");
    click(&mut h, TOP[0]);
    button(&mut h, "Finish Edit Mode");
    pick(&mut h, "Select Profile", "Board : Small");
    let up = |h: &Harness<BimApp>| editor(h).profile_planes()[0].y;
    assert!(up(&h)[2] > 0.99, "{:?}", up(&h));
    button(&mut h, "Other Face");
    assert!(up(&h)[1] < -0.99, "out of the front: {:?}", up(&h));
    button(&mut h, "Pick Edges");
    click(&mut h, TOP[1]);
    assert_eq!(legs(&h), 2);
    button(&mut h, "Cancel Edit Mode");
    assert_eq!((title(&h), legs(&h)), ("Modify | Sweep", 1));
    // Edges that don't meet are said so at the mode's own Finish, which stays open.
    button(&mut h, "Pick Edges");
    click(&mut h, TOP[2]);
    button(&mut h, "Finish Edit Mode");
    assert_eq!(title(&h), "Modify | Sweep > Pick Edges");
    assert!(status(&h).contains("can't be swept along"), "{}", status(&h));
}

#[test]
fn a_swept_blend_runs_along_an_edge_between_two_profile_families() {
    let mut h = open("Swept Blend");
    click(&mut h, TOP[0]);
    button(&mut h, "Finish Edit Mode");
    pick(&mut h, "Select Profile 1", "Board : Small");
    pick(&mut h, "Select Profile 2", "Board : Large");
    button(&mut h, "Finish Edit Mode");
    assert!(!editor(&h).sketching(), "{}", status(&h));
    let f = editor(&h).draft_family().unwrap();
    let w = f.forms[1].sweep.clone().unwrap();
    assert_eq!((w.family.unwrap().type_name.as_str(), w.end_family.unwrap().type_name.as_str()), ("Small", "Large"));
    assert!(w.profile.is_empty() && w.end.is_empty());
    assert_eq!(f.nested.len(), 1, "one copy of it for both ends");
    let (_, hi) = bounds(&h, "T");
    assert!((hi[2] - 360.0).abs() < 1e-6, "{hi:?}");
    // Other Face keeps each profile at the end it was at.
    editor_mut(&mut h).edit_form_sketch(1).unwrap();
    h.run();
    button(&mut h, "Other Face");
    let s = editor(&h).sketch.as_ref().unwrap();
    assert_eq!(s.profiles[0].as_ref().unwrap().used.type_name, "Large");
}

#[test]
fn the_first_edge_let_go_leaves_the_profile_standing_as_it_did() {
    for turned in [false, true] {
        let mut h = open("Sweep");
        for p in &TOP[..3] {
            click(&mut h, *p);
        }
        if turned {
            button(&mut h, "Other Face");
        }
        // How it stands along the second edge picked, which stays.
        let along = |h: &Harness<BimApp>, leg: usize| editor(h).sketch.as_ref().unwrap().follow.route().unwrap().stands_on(leg).unwrap();
        let before = along(&h, 1);
        click(&mut h, TOP[0]);
        assert_eq!(legs(&h), 2);
        let after = along(&h, 0);
        for (a, b) in before.iter().flatten().zip(after.iter().flatten()) {
            assert!((a - b).abs() < 1e-6, "Other Face {turned}: {before:?} then {after:?}");
        }
    }
}

#[test]
fn a_swept_blend_goes_round_corners_each_profile_kept_at_its_end() {
    let mut h = open("Swept Blend");
    // All four close: it needs two ends.
    for p in TOP {
        click(&mut h, p);
    }
    button(&mut h, "Finish Edit Mode");
    assert!(status(&h).contains("two ends"), "{}", status(&h));
    click(&mut h, TOP[3]);
    assert_eq!(legs(&h), 3);
    button(&mut h, "Finish Edit Mode");
    pick(&mut h, "Select Profile 1", "Board : Small");
    pick(&mut h, "Select Profile 2", "Board : Large");
    // Where the small profile stands, whichever end is called the first.
    let small = |h: &Harness<BimApp>| {
        let s = editor(h).sketch.as_ref().unwrap();
        let end = s.profiles.iter().position(|p| p.as_ref().unwrap().used.type_name == "Small").unwrap();
        editor(h).profile_planes()[end].origin
    };
    let large = |h: &Harness<BimApp>| {
        let s = editor(h).sketch.as_ref().unwrap();
        let end = s.profiles.iter().position(|p| p.as_ref().unwrap().used.type_name == "Large").unwrap();
        editor(h).profile_planes()[end].origin
    };
    let (small_at, large_at) = (small(&h), large(&h));
    button(&mut h, "Other Face");
    assert_eq!((small(&h), large(&h)), (small_at, large_at));
    // The first edge let go: the far end keeps its profile.
    button(&mut h, "Pick Edges");
    click(&mut h, TOP[0]);
    assert_eq!(legs(&h), 2);
    let at = [small(&h), large(&h)];
    assert!(at[0] == small_at && at[1] != large_at || at[1] == large_at && at[0] != small_at, "{at:?} {small_at:?} {large_at:?}");
    button(&mut h, "Finish Edit Mode");
    button(&mut h, "Finish Edit Mode");
    assert!(!editor(&h).sketching(), "{}", status(&h));
    assert_eq!(editor(&h).draft_family().unwrap().forms[1].legs().len(), 2);
}

#[test]
fn reference_lines_lay_a_path_out_over_two_planes() {
    let mut h = open("Sweep");
    // One flat on the ground before the box, one up from its end.
    let line = |a: [f64; 3], b: [f64; 3]| serde_json::from_value(serde_json::json!({"guid": Guid::new(), "start": a, "end": b})).unwrap();
    editor_mut(&mut h).lines.extend([line([0.0, -600.0, 0.0], [800.0, -600.0, 0.0]), line([800.0, -600.0, 0.0], [800.0, -600.0, 500.0])]);
    h.run();
    h.run();
    // Both are drawn while there is one to pick, wherever the pointer is.
    let green = egui::epaint::ColorMode::Solid(crate::editor::sketch::REFERENCE);
    let shown = h.output().shapes.iter().filter(|s| matches!(&s.shape, egui::Shape::Path(p) if p.stroke.color == green)).count();
    assert_eq!(shown, 2);
    click(&mut h, [400.0, -600.0, 0.0]);
    click(&mut h, [800.0, -600.0, 250.0]);
    assert_eq!(legs(&h), 2, "{}", status(&h));
    button(&mut h, "Finish Edit Mode");
    pick(&mut h, "Select Profile", "Board : Small");
    button(&mut h, "Finish Edit Mode");
    assert!(!editor(&h).sketching(), "{}", status(&h));
    let (lo, hi) = bounds(&h, "T");
    assert!(lo[0].abs() < 1e-6 && (hi[2] - 500.0).abs() < 1e-6, "{lo:?} {hi:?}");
}

#[test]
fn turning_the_camera_and_moving_the_pointer_work_nothing_out() {
    let mut h = open("Sweep");
    click(&mut h, TOP[0]);
    let before = editor(&h).sketch.as_ref().unwrap().follow.worked();
    let cam = editor(&h).orbit.camera.unwrap();
    editor_mut(&mut h).orbit.turn_to(cam, cam.azimuth + 0.2, cam.elevation);
    h.run();
    h.run();
    for p in TOP {
        let to = at(&h, p);
        h.hover_at(to);
        h.run();
    }
    assert_eq!(editor(&h).sketch.as_ref().unwrap().follow.worked(), before);
}

/// The middles of the east eave and of the front's two rakes.
fn gable_ends(h: &Harness<BimApp>) -> [[f64; 3]; 3] {
    let f = editor(h).draft_family().unwrap();
    let ys = f.shapes(&f.values("T", &Default::default()).unwrap())[0];
    let (south, middle) = (ys.min[1], (ys.min[1] + ys.max[1]) / 2.0);
    [[500.0, middle, 400.0], [250.0, south, 550.0], [-250.0, south, 550.0]]
}

#[test]
fn up_a_gable_the_slope_is_the_face_it_lies_flat_on() {
    let mut h = open_on(GABLE, "Sweep");
    for p in gable_ends(&h) {
        click(&mut h, p);
    }
    assert_eq!(legs(&h), 3, "{}", status(&h));
    let route = |h: &Harness<BimApp>| editor(h).sketch.as_ref().unwrap().follow.route().expect("one chain").clone();
    assert!(route(&h).leans().is_empty(), "the upper face, the slope, is where it stands first");
    button(&mut h, "Other Face");
    assert!(!route(&h).leans().is_empty() && route(&h).other_face_lies_flat());
    assert!(h.query_by_label_contains("Profile turned up to").is_some());
    assert!(h.query_by_label_contains("Other Face lays it flat all the way").is_some(), "the status bar says what cures it");
}

#[test]
fn the_path_panel_is_there_from_the_start_and_wakes_with_the_first_edge() {
    let mut h = open("Swept Blend");
    let greyed = |h: &Harness<BimApp>| h.get_by_label("Other Face").accesskit_node().is_disabled();
    let place = |h: &Harness<BimApp>| h.get_by_label("Other Face").rect();
    assert!(greyed(&h));
    let before = place(&h);
    click(&mut h, TOP[0]);
    assert!(!greyed(&h));
    assert_eq!(place(&h), before, "nothing on the ribbon moved");
    assert!(h.query_by_label("Edges: 1").is_some(), "the Options Bar counts them");
    button(&mut h, "Finish Edit Mode");
    pick(&mut h, "Select Profile 2", "Board : Large");
    button(&mut h, "Flip Profile 2");
    let s = editor(&h).sketch.as_ref().unwrap();
    assert!(s.profiles[1].as_ref().unwrap().used.flip && s.profiles[0].is_none());
}

/// Pick Edges step by step, light and dark, saved where `BIMCRAFT_PATH_EDGES_DUMP` says (only then).
#[test]
fn path_edges_screenshots() {
    let Ok(folder) = std::env::var("BIMCRAFT_PATH_EDGES_DUMP") else { return };
    std::fs::create_dir_all(&folder).unwrap();
    for (look, dark) in [("light", false), ("dark", true)] {
        let mut h = open("Sweep");
        h.ctx.set_theme(if dark { egui::ThemePreference::Dark } else { egui::ThemePreference::Light });
        let save = |h: &mut Harness<BimApp>, name: &str| {
            h.run();
            h.render().unwrap().save(std::path::Path::new(&folder).join(format!("path-edges-{name}-{look}.png"))).unwrap();
        };
        let over = at(&h, TOP[0]);
        h.hover_at(over);
        h.run();
        h.key_press(Key::Tab);
        h.run();
        save(&mut h, "1-tab");
        click_at(&mut h, over);
        save(&mut h, "2-picked");
        button(&mut h, "Finish Edit Mode");
        pick(&mut h, "Select Profile", "Board : Large");
        save(&mut h, "3-profile");
        button(&mut h, "Finish Edit Mode");
        save(&mut h, "4-made");
        let mut h = open("Swept Blend");
        h.ctx.set_theme(if dark { egui::ThemePreference::Dark } else { egui::ThemePreference::Light });
        click(&mut h, TOP[0]);
        button(&mut h, "Finish Edit Mode");
        pick(&mut h, "Select Profile 1", "Board : Small");
        pick(&mut h, "Select Profile 2", "Board : Large");
        save(&mut h, "5-blend");
        // Up a gable: the eave, the front's two rakes, on the slope.
        let mut h = open_on(GABLE, "Sweep");
        h.ctx.set_theme(if dark { egui::ThemePreference::Dark } else { egui::ThemePreference::Light });
        let ends = gable_ends(&h);
        for p in ends {
            click(&mut h, p);
        }
        button(&mut h, "Finish Edit Mode");
        pick(&mut h, "Select Profile", "Board : Large");
        save(&mut h, "6-gable");
        button(&mut h, "Other Face");
        save(&mut h, "7-gable-other-face");
        button(&mut h, "Other Face");
        button(&mut h, "Finish Edit Mode");
        save(&mut h, "8-gable-made");
        // A swept blend round two corners.
        let mut h = open("Swept Blend");
        h.ctx.set_theme(if dark { egui::ThemePreference::Dark } else { egui::ThemePreference::Light });
        for p in [TOP[3], TOP[0], TOP[1]] {
            click(&mut h, p);
        }
        button(&mut h, "Finish Edit Mode");
        pick(&mut h, "Select Profile 1", "Board : Small");
        pick(&mut h, "Select Profile 2", "Board : Large");
        save(&mut h, "10-blend-corners");
        button(&mut h, "Finish Edit Mode");
        save(&mut h, "11-blend-corners-made");
        // Seen from above it is the strip it covers.
        h.get_all_by_label("Ref. Level").next().unwrap().click();
        h.run();
        save(&mut h, "12-blend-corners-plan");
        // Reference lines there are to pick.
        let mut h = open("Sweep");
        h.ctx.set_theme(if dark { egui::ThemePreference::Dark } else { egui::ThemePreference::Light });
        let line =
            |a: [f64; 3], b: [f64; 3]| serde_json::from_value(serde_json::json!({"guid": Guid::new(), "start": a, "end": b})).unwrap();
        editor_mut(&mut h)
            .lines
            .extend([line([0.0, -300.0, 0.0], [800.0, -300.0, 0.0]), line([800.0, -300.0, 0.0], [800.0, -300.0, 300.0])]);
        h.run();
        save(&mut h, "13-reference-lines");
        // The other layout, a swept blend's own mode.
        let mut h = open_in(bimcraft(&format!("{BOARD}\n{BOX}")), "Swept Blend");
        h.ctx.set_theme(if dark { egui::ThemePreference::Dark } else { egui::ThemePreference::Light });
        click(&mut h, TOP[0]);
        button(&mut h, "Finish Edit Mode");
        pick(&mut h, "Select Profile 1", "Board : Small");
        save(&mut h, "9-blend-bimcraft");
    }
}
