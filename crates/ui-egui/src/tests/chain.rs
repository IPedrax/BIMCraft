//! Tab's tangent chain (ТЗ-052): a line's chain of lines meeting it at shared ends, lit whole, taken by a click or Enter,
//! and kept to its own category. The chain builder itself is the core's (`bimcraft_core::chain`).

use super::*;
use crate::editor::select_box::Picked;
use bimcraft_core::family::views::Which;

/// Four detail lines making a rectangle, separate elements as the Line tool makes them.
fn detailed() -> Harness<'static, BimApp> {
    let mut h = app(BOX);
    for (a, b) in [
        ([1000.0, 1000.0], [5000.0, 1000.0]),
        ([5000.0, 1000.0], [5000.0, 4000.0]),
        ([5000.0, 4000.0], [1000.0, 4000.0]),
        ([1000.0, 4000.0], [1000.0, 1000.0]),
    ] {
        h.state_mut().run("detail_line", json!({"view": "Level 1", "start": a, "end": b})).expect("a detail line");
    }
    h.run();
    h
}

#[test]
fn tab_highlights_the_whole_detail_line_chain() {
    let mut h = detailed();
    hover(&mut h, P2(3000.0, 1000.0));
    assert!(h.state().canvas.chain_members().is_empty(), "nothing is lit before Tab");
    key(&mut h, Key::Tab);
    assert_eq!(h.state().canvas.chain_members().len(), 4, "the whole rectangle is one chain");
    assert!(h.state().selection.is_empty(), "lighting is not selecting");
    assert!(h.state().status.text.contains("Chain: 4 lines"), "{}", h.state().status.text);
}

#[test]
fn click_on_a_highlighted_chain_selects_every_line() {
    let mut h = detailed();
    hover(&mut h, P2(3000.0, 1000.0));
    key(&mut h, Key::Tab);
    click(&mut h, P2(3000.0, 1000.0));
    let mut want = ids(&h, "line");
    let mut got = h.state().selection.clone();
    want.sort_unstable();
    got.sort_unstable();
    assert_eq!(got, want, "all four lines are selected");
    assert!(h.state().canvas.chain_members().is_empty(), "the chain goes after the click");
}

#[test]
fn escape_clears_the_chain_without_changing_the_selection() {
    let mut h = detailed();
    hover(&mut h, P2(3000.0, 1000.0));
    key(&mut h, Key::Tab);
    assert_eq!(h.state().canvas.chain_members().len(), 4);
    key(&mut h, Key::Escape);
    assert!(h.state().canvas.chain_members().is_empty());
    assert!(h.state().selection.is_empty(), "nothing was selected by Escape");
}

#[test]
fn moving_the_pointer_away_resets_the_chain() {
    let mut h = detailed();
    hover(&mut h, P2(3000.0, 1000.0));
    key(&mut h, Key::Tab);
    assert_eq!(h.state().canvas.chain_members().len(), 4);
    hover(&mut h, P2(7000.0, 7000.0));
    assert!(h.state().canvas.chain_members().is_empty(), "the pointer left the chain");
    assert!(h.state().selection.is_empty());
}

#[test]
fn the_chain_note_goes_with_the_chain() {
    // The pointer leaves the chain.
    let mut h = detailed();
    hover(&mut h, P2(3000.0, 1000.0));
    key(&mut h, Key::Tab);
    assert!(h.query_by_label("Note").is_some(), "said while the chain is lit");
    hover(&mut h, P2(3200.0, 1000.0));
    assert!(h.query_by_label("Note").is_some(), "kept along the same chain");
    hover(&mut h, P2(7000.0, 7000.0));
    assert!(h.state().status.text.is_empty(), "{}", h.state().status.text);
    assert!(h.query_by_label("Note").is_none());
    // Escape lets the chain go.
    hover(&mut h, P2(3000.0, 1000.0));
    key(&mut h, Key::Tab);
    key(&mut h, Key::Escape);
    assert!(h.state().status.text.is_empty(), "{}", h.state().status.text);
    // A click takes it.
    hover(&mut h, P2(3000.0, 1000.0));
    key(&mut h, Key::Tab);
    click(&mut h, P2(3000.0, 1000.0));
    assert_eq!(h.state().selection.len(), 4);
    assert!(h.state().status.text.is_empty(), "{}", h.state().status.text);
}

#[test]
fn a_note_that_is_not_the_chains_stays_when_the_chain_goes() {
    let mut h = detailed();
    hover(&mut h, P2(3000.0, 1000.0));
    key(&mut h, Key::Tab);
    h.state_mut().status = crate::Status { text: "Saved".into(), error: false, folders: Vec::new() };
    hover(&mut h, P2(7000.0, 7000.0));
    assert_eq!(h.state().status.text, "Saved", "only the chain's own note goes with it");
}

/// The pointer moved about the plan for `steps` frames, as while working on.
fn work_on(h: &mut Harness<BimApp>, steps: usize) {
    for i in 0..steps {
        hover(h, P2(7000.0 + (i % 2) as f64 * 200.0, 7000.0));
    }
}

fn said(h: &mut Harness<BimApp>, text: &str, error: bool) {
    h.state_mut().status = crate::Status { text: text.into(), error, folders: Vec::new() };
    h.run();
}

#[test]
fn an_error_and_a_note_leave_by_themselves_while_the_work_goes_on() {
    let mut h = detailed();
    said(&mut h, "Pictures go in floor plans: open one, then paste.", true);
    work_on(&mut h, 20);
    assert!(h.query_by_label("Error").is_some(), "there long enough to be read");
    work_on(&mut h, 200);
    assert!(h.state().status.text.is_empty() && h.query_by_label("Error").is_none(), "{}", h.state().status.text);
    said(&mut h, "Copied 3 elements.", false);
    work_on(&mut h, 200);
    assert!(h.state().status.text.is_empty(), "{}", h.state().status.text);
}

#[test]
fn a_message_waits_for_the_user_and_under_the_pointer() {
    let mut h = detailed();
    said(&mut h, "Pictures go in floor plans: open one, then paste.", true);
    // Nobody at the machine: it is there when they come back.
    for _ in 0..300 {
        h.step();
    }
    assert!(h.query_by_label("Error").is_some(), "nobody was there to read it");
    // Read with the pointer on it: it stays however long that takes.
    let at = h.get_by_label("Error").rect().center();
    for i in 0..300 {
        h.hover_at(at + egui::vec2((i % 2) as f32, 0.0));
        h.run();
    }
    assert!(h.query_by_label("Error").is_some(), "the pointer is on it");
    // The pointer off it, it is given a moment more and goes.
    work_on(&mut h, 5);
    assert!(h.query_by_label("Error").is_some(), "not at once");
    work_on(&mut h, 200);
    assert!(h.state().status.text.is_empty(), "{}", h.state().status.text);
}

#[test]
fn a_save_that_failed_is_said_until_it_is_dismissed() {
    let mut h = detailed();
    let nowhere = std::env::temp_dir().join(format!("bimcraft-no-such-{}", std::process::id())).join("deep").join("house.bimc");
    assert!(!h.state_mut().save_to(&nowhere));
    h.run();
    assert!(h.state().status.error, "{}", h.state().status.text);
    work_on(&mut h, 400);
    assert!(h.query_by_label("Error").is_some(), "work that may be lost is said until it is read");
}

#[test]
fn the_chain_note_stays_while_the_chain_is_lit() {
    let mut h = detailed();
    hover(&mut h, P2(3000.0, 1000.0));
    key(&mut h, Key::Tab);
    for i in 0..300 {
        hover(&mut h, P2(3000.0 + (i % 2) as f64 * 100.0, 1000.0));
    }
    assert_eq!(h.state().canvas.chain_members().len(), 4);
    assert!(h.state().status.text.contains("Chain: 4 lines"), "its keys still work");
}

#[test]
fn tab_cycles_a_chain_and_the_elements_under_it() {
    let mut h = app(BOX);
    h.state_mut().run("detail_line", json!({"view": "Level 1", "start": [1000, 0], "end": [7000, 0]})).expect("a line");
    h.run();
    let lines = ids(&h, "line");
    let walls = ids(&h, "wall");
    hover(&mut h, P2(3000.0, 0.0));
    key(&mut h, Key::Tab);
    let members: Vec<Id> = h.state().canvas.chain_candidates.iter().flat_map(|c| c.members()).collect();
    assert!(members.iter().any(|id| lines.contains(id)), "the detail line is a candidate");
    assert!(members.iter().any(|id| walls.contains(id)), "the wall beneath it is a candidate too");
}

#[test]
fn enter_selects_the_highlighted_candidate() {
    let mut h = app(BOX);
    h.state_mut().run("detail_line", json!({"view": "Level 1", "start": [1000, 1000], "end": [3000, 1000]})).expect("a line");
    h.run();
    let line = ids(&h, "line")[0];
    hover(&mut h, P2(2000.0, 1000.0));
    key(&mut h, Key::Tab);
    key(&mut h, Key::Enter);
    assert_eq!(h.state().selection, vec![line], "Enter takes what Tab lit");
}

#[test]
fn tab_on_a_single_line_still_works() {
    let mut h = app(BOX);
    h.state_mut().run("detail_line", json!({"view": "Level 1", "start": [1000, 1000], "end": [3000, 1000]})).expect("a line");
    h.run();
    hover(&mut h, P2(2000.0, 1000.0));
    key(&mut h, Key::Tab);
    assert_eq!(h.state().canvas.chain_members().len(), 1, "one line is its own chain");
    assert!(h.state().selection.is_empty());
}

#[test]
fn chain_of_walls_at_corners_selects_the_wall_run() {
    let mut h = app(BOX);
    hover(&mut h, P2(4000.0, 0.0));
    key(&mut h, Key::Tab);
    assert_eq!(h.state().canvas.chain_members().len(), 4, "four walls round a corner each way");
    click(&mut h, P2(4000.0, 0.0));
    assert_eq!(h.state().selection.len(), 4);
}

#[test]
fn ctrl_click_adds_and_shift_click_removes_the_chain() {
    let mut h = detailed();
    h.state_mut().run("detail_line", json!({"view": "Level 1", "start": [1000, 5000], "end": [3000, 5000]})).expect("a line");
    h.run();
    let extra = *ids(&h, "line").last().expect("the extra line");
    click(&mut h, P2(2000.0, 5000.0));
    assert_eq!(h.state().selection, vec![extra]);
    hover(&mut h, P2(3000.0, 1000.0));
    key(&mut h, Key::Tab);
    click_with(&mut h, P2(3000.0, 1000.0), Modifiers::COMMAND);
    assert_eq!(h.state().selection.len(), 5, "the chain joins the extra line");
    hover(&mut h, P2(3000.0, 1000.0));
    key(&mut h, Key::Tab);
    click_with(&mut h, P2(3000.0, 1000.0), Modifiers::SHIFT);
    assert_eq!(h.state().selection, vec![extra], "the chain is taken away");
}

#[test]
fn a_hidden_line_is_not_in_the_chain() {
    let mut h = detailed();
    let lines = ids(&h, "line");
    h.state_mut().run("graphics", json!({"view": "Level 1", "hide_elements": [lines[1]]})).expect("hidden");
    h.run();
    hover(&mut h, P2(3000.0, 1000.0));
    key(&mut h, Key::Tab);
    let members = h.state().canvas.chain_members();
    assert!(!members.contains(&lines[1]), "the hidden line is out: {members:?}");
}

#[test]
fn a_right_click_takes_the_highlighted_chain() {
    let mut h = detailed();
    hover(&mut h, P2(3000.0, 1000.0));
    key(&mut h, Key::Tab);
    let at = h.state().screen(P2(3000.0, 1000.0));
    right_click_at(&mut h, at);
    assert_eq!(h.state().selection.len(), 4, "the chain is selected before the menu");
}

#[test]
fn tab_in_3d_chains_the_walls() {
    let mut h = app(BOX);
    shortcut(&mut h, "3D");
    assert_eq!(h.state().sheet, Sheet::View3D);
    // The default view fits the model on its first frame; on a slower run the camera and the scene settle a frame or so
    // later, so wait for the walls to be in the scene and in view before pointing at one.
    for _ in 0..8 {
        let ready = h.state().orbit.camera.is_some()
            && h.state().orbit.rect.width() > 1.0
            && h.state().orbit.scene.as_ref().is_some_and(|(_, scene)| scene.ids().count() > 0);
        if ready {
            break;
        }
        h.run();
    }
    // The south wall's axis, at a few places along it: whichever the picture puts under the pointer, the whole wall run
    // is what Tab lights.
    let mut members = Vec::new();
    for x in [4000.0, 2000.0, 6000.0] {
        let at = h.state().screen3([x, 0.0, 1500.0]);
        h.hover_at(at);
        h.run();
        key(&mut h, Key::Tab);
        members = h.state().canvas.chain_members();
        if members.len() >= 2 {
            break;
        }
    }
    let walls = ids(&h, "wall");
    assert!(members.len() >= 2, "the wall's chain in 3D: {members:?}");
    assert!(members.iter().all(|id| walls.contains(id)), "walls only: {members:?}");
}

#[test]
fn tab_does_not_join_a_grid_to_a_detail_line_on_it() {
    let mut h = app(&format!("{BOX}\ngrid {{\"start\": [0, 2000], \"end\": [8000, 2000]}}"));
    h.state_mut().run("detail_line", json!({"view": "Level 1", "start": [2000, 2000], "end": [6000, 2000]})).expect("a line");
    h.run();
    let before = ids(&h, "line");
    hover(&mut h, P2(4000.0, 2000.0));
    key(&mut h, Key::Tab);
    let members = h.state().canvas.chain_members();
    assert!(members.iter().all(|id| before.contains(id) || ids(&h, "grid").contains(id)), "{members:?}");
    assert!(!members.iter().any(|id| before.contains(id)) || !members.iter().any(|id| ids(&h, "grid").contains(id)));
}

#[test]
fn tab_in_a_sketch_picks_the_whole_contour() {
    let mut h = app(&format!("{BOX}\nfloor {{}}"));
    let f = ids(&h, "floor")[0];
    h.state_mut().selection = vec![f];
    h.run();
    press(&mut h, "Modify | Floors");
    press(&mut h, "Edit Boundary");
    key(&mut h, Key::Escape);
    assert_eq!(h.state().tool, Tool::Modify);
    hover(&mut h, P2(4000.0, 6000.0));
    key(&mut h, Key::Tab);
    let sk = h.state().sketch.as_ref().expect("a sketch");
    assert_eq!(sk.chain_members().len(), 4, "the floor's outline is one closed chain");
    assert!(sk.picked.is_empty(), "Tab does not pick before a click");
    click(&mut h, P2(4000.0, 6000.0));
    let sk = h.state().sketch.as_ref().expect("a sketch");
    assert_eq!(sk.picked.len(), 4, "the click takes the chain");
    assert!(sk.chain_members().is_empty());
}

#[test]
fn a_tab_the_input_hook_took_still_chains_in_a_section() {
    let mut h = app(&format!("{BOX}\nsection {{\"start\": [-1000, 3000], \"end\": [9000, 3000]}}"));
    for (a, b) in [([2000.0, 1500.0], [4000.0, 1500.0]), ([4000.0, 1500.0], [6000.0, 1500.0])] {
        h.state_mut().run("detail_line", json!({"view": "Section 1", "start": a, "end": b})).expect("a detail line");
    }
    browse(&mut h, "Section 1");
    hover(&mut h, P2(3000.0, 1500.0));
    // In the app the key is not in the frame's events, only the flag is.
    h.state_mut().tab_cycle = true;
    h.run();
    assert!(!h.state().canvas.chain_members().is_empty(), "the section took the hooked Tab");
}

const TRIANGLE: &str = r#"family {"name": "Triangle", "category": "generic", "types": {"T": {}}, "ref_lines": [{"guid": "f2000000-0000-4000-8000-000000000001", "start": [-1000, -1000, 0], "end": [1000, -1000, 0]}, {"guid": "f2000000-0000-4000-8000-000000000002", "start": [1000, -1000, 0], "end": [0, 1000, 0]}, {"guid": "f2000000-0000-4000-8000-000000000003", "start": [0, 1000, 0], "end": [-1000, -1000, 0]}]}"#;

#[test]
fn tab_in_a_family_selects_reference_lines_as_one_set() {
    use super::family_views::{editor, open, view};
    let (mut h, _) = open(TRIANGLE, "Triangle");
    view(&mut h, Some(Which::Plan));
    let at = editor(&h).views.screen_of([0.0, -1000.0, 0.0]).expect("the plan");
    h.hover_at(at);
    h.run();
    key(&mut h, Key::Tab);
    assert_eq!(editor(&h).views.chain_members().len(), 3, "the triangle is one chain");
    assert!(editor(&h).selection.is_empty(), "Tab does not select");
    click_at(&mut h, at);
    let picked: Vec<Picked> = editor(&h).selection.items().to_vec();
    assert_eq!(picked.len(), 3, "the click takes all three reference lines: {picked:?}");
    assert!(picked.iter().all(|p| matches!(p, Picked::Line(_))));
}
