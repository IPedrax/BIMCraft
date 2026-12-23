//! The 3D view on the graphics card: the setting that asks for it, and what the view does with a card (drawn on it, picked through
//! its mesh, handed back to the processor for what the card can't draw). A runner with no graphics adapter skips the ones that
//! need a card, and says so.

use super::*;
use crate::gpu::{Card, headless};
use egui_kittest::kittest::NodeT;

#[test]
fn drawing_on_the_card_is_on_until_turned_off_kept_in_the_settings_and_survives_a_new_project() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("settings.json");
    let mut h = app("");
    h.state_mut().use_settings(file.clone());
    assert!(h.state().card.wanted, "on from the start");
    h.state_mut().card.wanted = false;
    h.run();
    let kept: serde_json::Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    assert_eq!(kept["gpu_3d"], false);
    h.state_mut().reopened();
    assert!(!h.state().card.wanted, "File > New keeps it");
    let mut again = app("");
    again.state_mut().use_settings(file);
    assert!(!again.state().card.wanted, "and so does the next start");
}

#[test]
fn the_frame_rate_limit_is_chosen_on_the_performance_page_and_kept_in_the_settings() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("settings.json");
    let mut h = app("");
    h.state_mut().use_settings(file.clone());
    assert_eq!(h.state().frame_limit, crate::pacing::Limit::Auto);
    press(&mut h, "Settings");
    press(&mut h, "Performance");
    h.get_by_role_and_label(Role::ComboBox, "Frame rate limit").click();
    h.run();
    press(&mut h, "15 frames a second");
    assert_eq!(h.state().frame_limit, crate::pacing::Limit::Hz(15));
    h.run();
    let kept: serde_json::Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    assert_eq!(kept["frame_limit"], 15);
    let mut again = app("");
    again.state_mut().use_settings(file.clone());
    assert_eq!(again.state().frame_limit, crate::pacing::Limit::Hz(15), "the next start keeps it");
    // A rate the page doesn't offer, or a word it doesn't know, is Automatic.
    std::fs::write(&file, br#"{"frame_limit": 1000}"#).unwrap();
    let mut odd = app("");
    odd.state_mut().use_settings(file);
    assert_eq!(odd.state().frame_limit, crate::pacing::Limit::Auto);
}

#[test]
fn a_window_drawn_in_software_says_so_and_paces_by_the_frames_cost() {
    let mut h = app("");
    h.state_mut().frames = Some(crate::pacing::Pacer::default());
    h.state_mut().software_rendering("Microsoft Basic Render Driver");
    assert!(h.state().frames.as_ref().is_some_and(|p| p.software && p.active()));
    h.run();
    assert!(h.query_by_label_contains("No graphics card found: drawing in software").is_some(), "the status bar says it");
    press(&mut h, "Settings");
    press(&mut h, "Performance");
    assert!(h.query_by_label_contains("drawn in software, on the processor (Microsoft Basic Render Driver)").is_some());
}

#[test]
fn the_performance_page_says_when_there_is_no_card_and_leaves_the_check_box_greyed() {
    let mut h = app("");
    press(&mut h, "Settings");
    press(&mut h, "Performance");
    assert!(h.query_by_label("This copy has no graphics card it can draw the 3D view on").is_some());
    let on_card = h.get_by_role_and_label(Role::CheckBox, "Draw the 3D view on the graphics card");
    assert!(on_card.accesskit_node().is_disabled(), "nothing to turn on");
}

#[test]
fn the_3d_view_on_the_card_picks_what_it_shows_as_the_processors_does() {
    let Some(gpu) = headless() else {
        eprintln!("no graphics adapter here: the card's 3D view is not driven");
        return;
    };
    let mut h = app(&format!("{BOX}\ndoor {{\"at\": [2000, 0]}}"));
    h.state_mut().card = Card::with(gpu);
    press(&mut h, "Default 3D View");
    assert!(h.state().orbit.on_card, "the card drew it: {:?}", h.state().card.note);
    let wall = find(&h, |e| matches!(e, Element::Wall(w) if w.start == P2(0.0, 0.0)));
    let door = find(&h, |e| matches!(e, Element::Door(_)));
    let at = h.state().screen3([5000.0, -100.0, 1500.0]);
    click_at(&mut h, at);
    assert_eq!(h.state().selection, [wall], "the south wall's face");
    let at = h.state().screen3([2000.0, -25.0, 1000.0]);
    click_at(&mut h, at);
    assert_eq!(h.state().selection, [door], "the door, through its opening");
    let corner = h.state().orbit.rect.min + vec2(4.0, 4.0);
    click_at(&mut h, corner);
    assert!(h.state().selection.is_empty(), "the background selects nothing");
    assert!(h.state().orbit.on_card, "and it is still the card's picture");
}

#[test]
fn hidden_line_stays_on_the_card_and_picks_what_it_shows() {
    let Some(gpu) = headless() else {
        eprintln!("no graphics adapter here: the card's 3D view is not driven");
        return;
    };
    let mut h = app(BOX);
    h.state_mut().card = Card::with(gpu);
    press(&mut h, "Default 3D View");
    h.state_mut().run("visual_style", json!({"style": "hidden_line"}));
    h.run();
    assert!(h.state().orbit.on_card, "the card draws it: {:?}", h.state().card.note);
    assert_eq!(h.state().card.note, None);
    let wall = find(&h, |e| matches!(e, Element::Wall(w) if w.start == P2(0.0, 0.0)));
    let at = h.state().screen3([5000.0, -100.0, 1500.0]);
    click_at(&mut h, at);
    assert_eq!(h.state().selection, [wall]);
}

#[test]
fn wireframe_stays_on_the_card_and_picks_what_it_shows() {
    let Some(gpu) = headless() else {
        eprintln!("no graphics adapter here: the card's 3D view is not driven");
        return;
    };
    let mut h = app(BOX);
    h.state_mut().card = Card::with(gpu);
    press(&mut h, "Default 3D View");
    h.state_mut().run("visual_style", json!({"style": "wireframe"}));
    h.run();
    assert!(h.state().orbit.on_card, "the card draws it: {:?}", h.state().card.note);
    assert_eq!(h.state().card.note, None);
    // The south wall's top outer edge: within two pixels of it, the wall; in the middle of a face, nothing.
    let wall = find(&h, |e| matches!(e, Element::Wall(w) if w.start == P2(0.0, 0.0)));
    let empty = h.state().screen3([5000.0, -100.0, 1500.0]);
    click_at(&mut h, empty);
    assert!(h.state().selection.is_empty(), "no line there, whatever face it is: {:?}", h.state().selection);
    let at = h.state().screen3([5000.0, -100.0, 3000.0]);
    click_at(&mut h, at);
    assert_eq!(h.state().selection, [wall]);
    assert!(h.state().orbit.on_card);
}

#[test]
fn on_the_card_the_work_plane_shows_and_its_patch_hidden_by_a_wall_is_the_wall_s() {
    let Some(gpu) = headless() else {
        eprintln!("no graphics adapter here: the card's 3D view is not driven");
        return;
    };
    let mut h = app(BOX);
    h.state_mut().card = Card::with(gpu);
    h.state_mut().show_work_plane = true;
    let patch = super::highlight3d::patch_behind(&mut h);
    assert!(h.state().orbit.on_card, "the card draws it, the work plane too: {:?}", h.state().card.note);
    click_at(&mut h, patch);
    assert!(h.state().work_plane.is_none(), "hidden, the patch opens nothing");
    assert_eq!(h.state().selection.len(), 1, "the wall in front of it is picked");
    assert!(h.state().orbit.on_card);
}

/// The mesh the view draws from now.
fn mesh_now(h: &Harness<BimApp>) -> std::sync::Arc<bimcraft_core::view3d::gpu::Mesh> {
    match h.state().orbit.mesh.as_ref() {
        Some((_, Ok(mesh))) => std::sync::Arc::clone(mesh),
        other => panic!("no mesh: {}", other.is_some()),
    }
}

#[test]
fn a_section_box_moved_keeps_the_mesh_and_picks_through_the_new_box_and_an_edit_makes_a_new_one() {
    let Some(gpu) = headless() else {
        eprintln!("no graphics adapter here: the card's 3D view is not driven");
        return;
    };
    let mut h = app(BOX);
    h.state_mut().card = Card::with(gpu);
    press(&mut h, "Default 3D View");
    let first = mesh_now(&h);
    let wall = find(&h, |e| matches!(e, Element::Wall(w) if w.start == P2(0.0, 0.0)));
    let high = h.state().screen3([5000.0, -100.0, 2600.0]);
    click_at(&mut h, high);
    assert_eq!(h.state().selection, [wall], "no box: the wall is there");
    let corner = h.state().orbit.rect.min + vec2(4.0, 4.0);
    click_at(&mut h, corner);
    h.state_mut().run("section_box", json!({"min": [-1000, -1000, -1000], "max": [11000, 7000, 1500]}));
    h.run();
    assert!(std::sync::Arc::ptr_eq(&first, &mesh_now(&h)), "nothing but the box changed: the same mesh");
    assert!(h.state().orbit.on_card);
    click_at(&mut h, high);
    assert!(!h.state().selection.contains(&wall), "cut away by the new box, which the mesh wasn't made under");
    // Undone, the same mesh again, and the wall comes back.
    h.state_mut().run("undo", json!({}));
    h.run();
    assert!(std::sync::Arc::ptr_eq(&first, &mesh_now(&h)));
    click_at(&mut h, high);
    assert_eq!(h.state().selection, [wall]);
    // A wall is another matter.
    h.state_mut().run("wall", json!({"points": [[0, 9000], [3000, 9000]]}));
    h.run();
    assert!(!std::sync::Arc::ptr_eq(&first, &mesh_now(&h)), "made again for what changed");
}

#[test]
fn a_view_being_made_keeps_the_last_picture_quietly_then_faded_with_its_bar_and_goes_on_from_there() {
    use crate::orbit::Waiting;
    let mut h = app(BOX);
    press(&mut h, "Default 3D View");
    assert_eq!(h.state().orbit.waiting, None);
    // The view to be fitted again on the worker, as Home does a camera view's (an edit's scene no longer waits: the scene
    // before is drawn meanwhile, `live_edit3d.rs`).
    h.state_mut().orbit.hold_build = true;
    h.state_mut().orbit.camera = None;
    // Not `run`: the step (0.25 s) makes the quiet wait's repaint (200 ms) immediate, so `run` would go on until 200 ms of
    // real time had passed, which 32 frames on a fast machine don't take.
    h.run_steps(2);
    assert!(matches!(h.state().orbit.waiting, Some(Waiting::Quiet | Waiting::Faded)), "the last picture stays");
    let moment = std::time::Duration::from_millis(50);
    let long = std::time::Duration::from_secs(1);
    assert_eq!(Waiting::after(moment, true, false), Waiting::Quiet, "a moment: as it was");
    assert_eq!(Waiting::after(long, true, false), Waiting::Faded);
    assert_eq!(Waiting::after(moment, true, true), Waiting::Faded, "something wrong is said at once");
    assert_eq!(Waiting::after(moment, false, false), Waiting::Bare, "with no picture, the words at once");
    assert!(h.query_by_label("Zoom to Fit").is_some(), "its bar stays");
    // Longer: faded, and it says so.
    h.state_mut().orbit.waiting_since = std::time::Instant::now().checked_sub(long);
    h.run();
    assert_eq!(h.state().orbit.waiting, Some(Waiting::Faded));
    assert!(h.query_by_label("Zoom to Fit").is_some());
    // Made: back, and picking.
    h.state_mut().orbit.hold_build = false;
    h.state_mut().orbit.requested = None;
    h.run();
    assert_eq!(h.state().orbit.waiting, None);
    assert_eq!(h.state().orbit.waiting_since, None, "the next wait starts afresh");
    let wall = find(&h, |e| matches!(e, Element::Wall(w) if w.start == P2(0.0, 0.0)));
    let at = h.state().screen3([5000.0, -100.0, 1500.0]);
    click_at(&mut h, at);
    assert_eq!(h.state().selection, [wall]);
}

#[test]
fn a_view_with_no_picture_yet_says_it_is_being_made_on_the_paper() {
    use crate::orbit::Waiting;
    let mut h = app(BOX);
    h.state_mut().orbit.hold_build = true;
    press(&mut h, "Default 3D View");
    assert_eq!(h.state().orbit.waiting, Some(Waiting::Bare));
}

#[test]
fn a_section_box_s_grip_changes_colour_under_the_pointer_and_picks_nothing_behind_it() {
    let mut h = app(BOX);
    press(&mut h, "Default 3D View");
    h.state_mut().run("section_box", json!({"min": [-1000, -1000, -1000], "max": [9000, 7000, 3500]}));
    h.run();
    // The south face's grip, which lies out in front of the wall.
    let (lo, hi) = bimcraft_core::graphics::Look::of_3d(&h.state().session.model).section_box().unwrap();
    let grips = bimcraft_core::view3d::box_grips((lo, hi));
    let k = 2;
    let on = h.state().screen3(grips[k]);
    h.hover_at(on);
    h.run();
    h.run();
    assert_eq!(h.state().orbit.hot_grip, Some(k));
    let off = h.state().orbit.rect.min + vec2(4.0, 4.0);
    h.hover_at(off);
    h.run();
    h.run();
    assert_eq!(h.state().orbit.hot_grip, None);
    let plain = crate::section_box::grip_colours(k, None, None);
    let hot = crate::section_box::grip_colours(k, None, Some(k));
    let held = crate::section_box::grip_colours(k, Some(k), None);
    assert_ne!(plain.0, hot.0, "under the pointer, another fill");
    assert_ne!(hot.0, held.0, "and held another again");
    assert_eq!(crate::section_box::grip_colours(k, None, Some(k + 1)), plain, "only the one under the pointer");
}

#[test]
fn a_section_box_stays_on_the_card_and_what_it_cuts_away_is_not_picked() {
    let Some(gpu) = headless() else {
        eprintln!("no graphics adapter here: the card's 3D view is not driven");
        return;
    };
    let mut h = app(BOX);
    h.state_mut().card = Card::with(gpu);
    press(&mut h, "Default 3D View");
    h.state_mut().run("section_box", json!({"min": [-1000, -1000, -1000], "max": [11000, 7000, 1500]}));
    h.run();
    assert!(h.state().orbit.on_card, "the card cuts it: {:?}", h.state().card.note);
    assert_eq!(h.state().card.note, None);
    let wall = find(&h, |e| matches!(e, Element::Wall(w) if w.start == P2(0.0, 0.0)));
    let kept = h.state().screen3([5000.0, -100.0, 1000.0]);
    click_at(&mut h, kept);
    assert_eq!(h.state().selection, [wall], "below the top of the box");
    let gone = h.state().screen3([5000.0, -100.0, 2600.0]);
    let corner = h.state().orbit.rect.min + vec2(4.0, 4.0);
    click_at(&mut h, corner);
    click_at(&mut h, gone);
    assert!(!h.state().selection.contains(&wall), "above it the wall is cut away");
    assert!(h.state().orbit.on_card);
}

#[test]
fn gpu_parallel_and_oblique_views_with_a_section_box_pick_what_the_processor_does() {
    let Some(gpu) = headless() else {
        eprintln!("no graphics adapter here: the card's 3D view is not driven");
        return;
    };
    let mut h = app(BOX);
    h.state_mut().card = Card::with(gpu);
    h.state_mut().run("camera", json!({"view": "{3D}", "eye": [-6000, -9000, 6000], "target": [4000, 3000, 1500], "parallel": true}));
    h.state_mut().run("section_box", json!({"view": "{3D}", "min": [-1000, -1000, -1000], "max": [9000, 7000, 1500]}));
    press(&mut h, "Default 3D View");
    h.run();
    h.run();
    assert!(h.state().orbit.on_card, "the card draws the parallel camera: {:?}", h.state().card.note);
    let wall = find(&h, |e| matches!(e, Element::Wall(w) if w.start == P2(0.0, 0.0)));
    let kept = h.state().screen3([5000.0, -100.0, 1000.0]);
    click_at(&mut h, kept);
    assert_eq!(h.state().selection, [wall], "below the section box's top");
    h.state_mut().selection.clear();
    h.run();
    let gone = h.state().screen3([7000.0, -100.0, 2600.0]);
    click_at(&mut h, gone);
    assert!(h.state().selection.is_empty(), "the parallel section box cuts the card's pick too");

    h.state_mut().run("axonometric", json!({"view": "{3D}", "kind": "military"}));
    h.run();
    h.run();
    assert!(h.state().orbit.on_card, "the card draws an oblique view: {:?}", h.state().card.note);
    let kept = h.state().screen3([5000.0, -100.0, 1000.0]);
    click_at(&mut h, kept);
    assert_eq!(h.state().selection, [wall], "the oblique card view picks the wall where it shows it");
    assert!(h.state().orbit.on_card);
}

#[test]
fn a_scan_stays_on_the_card_and_picks_its_points() {
    let Some(gpu) = headless() else {
        eprintln!("no graphics adapter here: the card's 3D view is not driven");
        return;
    };
    let mut h = app(BOX);
    h.state_mut().card = Card::with(gpu);
    press(&mut h, "Default 3D View");
    // A face of points 2 m square, its foot on the level, out in front of the south wall.
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("scan.xyz");
    let text: String =
        (0..=100).flat_map(|i| (0..=100).map(move |k| format!("{} 0 {}\n", f64::from(i) * 0.02, f64::from(k) * 0.02))).collect();
    std::fs::write(&path, text).unwrap();
    h.state_mut().run("point_cloud", json!({"path": path, "at": [4000, -2000]}));
    h.run();
    assert!(h.state().orbit.on_card, "the card draws it: {:?}", h.state().card.note);
    assert_eq!(h.state().card.note, None);
    let scan = find(&h, |e| matches!(e, Element::PointCloud(_)));
    let at = h.state().screen3([4000.0, -2000.0, 1000.0]);
    click_at(&mut h, at);
    assert_eq!(h.state().selection, [scan]);
    assert!(h.state().orbit.on_card);
}

#[test]
fn a_card_that_failed_leaves_the_view_on_the_processor_and_the_page_says_why() {
    let mut h = app(BOX);
    h.state_mut().card.failed = true;
    h.state_mut().card.note = Some("the card ran away".into());
    press(&mut h, "Default 3D View");
    assert!(!h.state().orbit.on_card);
    press(&mut h, "Settings");
    press(&mut h, "Performance");
    assert!(h.query_by_label_contains("drawn on the processor").is_some());
    assert!(h.query_by_label_contains("the card ran away").is_some());
}

const RESTART: &str = "The graphics card stopped responding: restart BIMCraft to draw the 3D view again";

#[test]
fn a_lost_card_says_to_restart_and_another_failure_says_why() {
    let lost = crate::orbit::card_failed(&format!("{}: driver reset", crate::gpu::LOST));
    assert_eq!((lost.text.as_str(), lost.error), (RESTART, true));
    let other = crate::orbit::card_failed("out of memory");
    assert!(other.error && other.text.contains("out of memory") && other.text.contains("drawn on the processor"), "{}", other.text);
}

/// An idle view falls back to CPU rendering and picking after device loss.
#[test]
fn a_card_lost_hands_the_3d_view_to_the_processor_which_draws_the_model() {
    let Some(gpu) = headless() else {
        eprintln!("no graphics adapter here: a lost card is not driven");
        return;
    };
    let (mut h, uploads) = super::light_canvas::app_keeping_uploads(BOX);
    h.state_mut().card = Card::with(gpu);
    press(&mut h, "Default 3D View");
    assert!(h.state().orbit.on_card, "the card drew it: {:?}", h.state().card.note);
    drop(uploads.last(&h, "view3d"));
    h.state().card.gpu.as_ref().unwrap().lose();
    h.run();
    assert!(!h.state().orbit.on_card, "the view left the lost card");
    let card = &h.state().card;
    assert!(card.gpu.is_none() && card.failed, "the lost renderer was retired");
    assert!(card.note.as_deref().is_some_and(|n| n.starts_with(crate::gpu::LOST)), "{:?}", card.note);
    assert_eq!(h.state().status.text, RESTART);
    let picture = uploads.last(&h, "view3d").expect("the processor drew the view after the loss");
    let ground = crate::canvas::color(bimcraft_core::render::PAPER);
    let model = picture.pixels().iter().filter(|c| **c != ground).count();
    assert!(model * 10 > picture.pixels().len(), "{model} of {} pixels are the model's", picture.pixels().len());
    let (rect, at) = (h.state().orbit.rect, h.state().screen3([5000.0, -100.0, 1500.0]));
    let [w, ht] = picture.resolution();
    let (x, y) = (((at.x - rect.min.x) / rect.width() * w as f32) as usize, ((at.y - rect.min.y) / rect.height() * ht as f32) as usize);
    assert_ne!(picture.pixels()[y * w + x], ground, "the south wall's face, where it stands");
    let wall = find(&h, |e| matches!(e, Element::Wall(w) if w.start == P2(0.0, 0.0)));
    click_at(&mut h, at);
    assert_eq!(h.state().selection, [wall], "picked through the processor's picture");
    assert!(!h.state().orbit.on_card);
}

#[test]
fn the_card_keeps_the_3d_view_when_graphic_display_options_change_it() {
    let Some(gpu) = headless() else {
        eprintln!("no graphics adapter here: the card's 3D view is not driven");
        return;
    };
    let mut h = app(BOX);
    h.state_mut().card = Card::with(gpu);
    press(&mut h, "Default 3D View");
    shortcut(&mut h, "GD");
    pick(&mut h, Role::CheckBox, "Show Edges");
    pick(&mut h, Role::CheckBox, "Show Ambient Shadows");
    press(&mut h, "OK");
    let d = h.state().session.model.default_3d().and_then(|v| match h.state().session.model.elements.get(v) {
        Some(Element::View3D(v)) => Some(v.display),
        _ => None,
    });
    assert_eq!(d.map(|d| (d.edges, d.ambient_shadows)), Some((false, true)));
    assert!(h.state().orbit.on_card, "the card draws them: {:?}", h.state().card.note);
}

#[test]
fn what_the_view_sees_through_is_drawn_on_the_card_and_picked_through_its_mesh() {
    let Some(gpu) = headless() else {
        eprintln!("no graphics adapter here: the card's 3D view is not driven");
        return;
    };
    let mut h = app(&format!("{BOX}\ndoor {{\"at\": [2000, 0]}}"));
    h.state_mut().card = Card::with(gpu);
    press(&mut h, "Default 3D View");
    h.state_mut().session.execute("graphics", &json!({"view": "{3D}", "categories": {"walls": {"transparency": 50}}})).unwrap();
    h.run();
    assert!(h.state().orbit.on_card, "the card draws it: {:?}", h.state().card.note);
    // The wall seen through is the one in front, as the processor's picture picks it.
    let wall = find(&h, |e| matches!(e, Element::Wall(w) if w.start == P2(0.0, 0.0)));
    let at = h.state().screen3([5000.0, -100.0, 1500.0]);
    click_at(&mut h, at);
    assert_eq!(h.state().selection, [wall], "the south wall, seen through");
    // The door is opaque behind nothing: it picks as before.
    let door = find(&h, |e| matches!(e, Element::Door(_)));
    let at = h.state().screen3([2000.0, -25.0, 1000.0]);
    click_at(&mut h, at);
    assert_eq!(h.state().selection, [door]);
    assert!(h.state().orbit.on_card);
}

#[test]
fn a_cap_on_the_card_seeds_project_preselection_only_while_the_cap_is_drawn() {
    let Some(gpu) = headless() else {
        eprintln!("no graphics adapter here: a cap on the card is not picked");
        return;
    };
    let mut h = app(
        r#"family {"name":"Prism","category":"generic","types":{"A":{}},"options":{"cut_in_views":true},"forms":[{"profile":[[-500,-500],[500,-500],[500,500],[-500,500]],"to":1000}]}
component {"family":"Prism","type":"A","at":[5000,0]}"#,
    );
    h.state_mut().card = Card::with(gpu);
    h.state_mut().run("section_box", json!({"min":[4800,-300,200],"max":[5200,300,800]}));
    press(&mut h, "Default 3D View");
    let cam = h.state().orbit.camera.unwrap();
    h.state_mut().orbit.camera =
        Some(bimcraft_core::view3d::Camera { azimuth: -90., elevation: 0., target: [5000., 0., 500.], scale: 0.4, lens: None, ..cam });
    h.run();
    assert!(h.state().orbit.on_card, "the card drew it: {:?}", h.state().card.note);
    let prism = find(&h, |e| matches!(e, Element::Component(c) if c.family == "Prism"));
    let caps = h.state().orbit.caps_shown().0.unwrap();
    assert!(caps.tris.iter().any(|t| t.owner == prism && t.p.iter().all(|p| (p[1] + 300.).abs() < 1e-6)));
    let at = h.state().screen3([5140., -300., 580.]);
    h.hover_at(at);
    h.run();
    assert_eq!(h.state().project_tab.current(), Some(prism), "the cap is the only geometry at the pointer");
    h.state_mut().cut_fills_3d = false;
    h.run();
    h.run();
    assert!(h.state().orbit.on_card);
    assert!(h.state().orbit.caps_shown().0.is_none());
    assert_eq!(h.state().project_tab.current(), None, "the hollow display has no owner there");
}
