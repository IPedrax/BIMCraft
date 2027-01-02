//! The eyedropper (Alt+click) and the syringe (Ctrl+Alt+click).
use super::*;
use crate::cursor::Cursor;
use crate::icons::Icon;

const WALLS: &str = r#"wall {"points": [[0,0],[5000,0]], "type": "Exterior - 300mm", "height": 2400, "location": "exterior-finish"}
wall {"points": [[0,3000],[5000,3000]]}
window {"at": [1000, 3000], "sill": 1200}"#;
const A: P2 = P2(2500.0, 0.0);
const B: P2 = P2(3500.0, 3000.0);
const PICK: Modifiers = Modifiers::ALT;

fn inject() -> Modifiers {
    Modifiers::ALT | Modifiers::COMMAND
}

fn wall(h: &Harness<BimApp>, id: Id) -> bimcraft_core::model::Wall {
    h.state().session.model.wall(id).unwrap().clone()
}

fn like(h: &Harness<BimApp>, a: Id, b: Id) -> bool {
    let (a, b) = (wall(h, a), wall(h, b));
    (a.type_name, a.height, a.top_level, a.location) == (b.type_name, b.height, b.top_level, b.location)
}

/// In both profiles: the click takes the settings and the tool, and the next wall is drawn with them.
#[test]
fn alt_click_takes_up_the_tool_of_what_it_is_on_with_its_settings() {
    let mut h = app(WALLS);
    let had = ids(&h, "wall");
    click(&mut h, B);
    click_with(&mut h, A, PICK);
    assert_eq!(h.state().tool, Tool::Wall(Vec::new()), "{}", h.state().status.text);
    assert!(!h.state().status.error, "{}", h.state().status.text);
    click(&mut h, P2(500.0, 1000.0));
    click(&mut h, P2(4500.0, 1000.0));
    let new = ids(&h, "wall").into_iter().find(|id| !had.contains(id));
    let new = new.unwrap_or_else(|| panic!("no wall drawn: {}", h.state().status.text));
    assert!(like(&h, had[0], new), "{:?}", wall(&h, new));
    // With the Wall tool in hand, before its first point: the other wall's, and no point is put down.
    key(&mut h, Key::Escape);
    key(&mut h, Key::Escape);
    tool(&mut h, "Wall");
    click_with(&mut h, B, PICK);
    assert_eq!(h.state().tool, Tool::Wall(Vec::new()));
    click(&mut h, P2(500.0, 2000.0));
    // With a point down, the keys are the wall's.
    assert!(h.state().transfer_keys(PICK).is_none());
    click(&mut h, P2(4500.0, 2000.0));
    let last = ids(&h, "wall").into_iter().find(|id| !had.contains(id) && *id != new).unwrap();
    assert!(like(&h, had[1], last), "{:?}", wall(&h, last));
}

#[test]
fn each_kind_gives_its_own_tool_and_nothing_gives_none() {
    let mut h = app(&format!(
        "{WALLS}\n{}",
        r#"column {"at": [7000, 1000]}
text {"view": "Level 1", "at": [7000, 3000], "text": "Note"}"#
    ));
    for (category, wanted) in [("window", Tool::Window), ("column", Tool::Column), ("text", Tool::Text), ("wall", Tool::Wall(Vec::new()))] {
        let id = ids(&h, category)[0];
        h.state_mut().pick_up_parameters(Some(id), true);
        assert_eq!(h.state().tool, wanted, "{category}: {}", h.state().status.text);
    }
    h.run();
    click_with(&mut h, P2(2500.0, 1500.0), PICK);
    assert_eq!(h.state().tool, Tool::Wall(Vec::new()), "nothing there: the tool stays");
    assert!(h.state().status.error);
}

#[test]
fn ctrl_alt_click_gives_the_settings_in_one_step() {
    let mut h = app(WALLS);
    let [a, b] = ids(&h, "wall")[..] else { panic!() };
    click_with(&mut h, B, inject());
    assert!(h.state().status.error, "nothing is held yet");
    assert!(!like(&h, a, b));
    click_with(&mut h, A, PICK);
    click_with(&mut h, B, inject());
    assert!(like(&h, a, b), "{}", h.state().status.text);
    assert_eq!((wall(&h, b).start, wall(&h, b).end), (P2(0.0, 3000.0), P2(5000.0, 3000.0)));
    assert_eq!(h.state().tool, Tool::Wall(Vec::new()), "the tool in hand stays");
    h.state_mut().run("undo", json!({}));
    assert!(!like(&h, a, b));
    // Over a window: refused, in words, and nothing changes.
    let before = h.state().session.model.clone();
    let w = ids(&h, "window")[0];
    h.state_mut().inject_parameters(&[w]);
    assert!(h.state().status.error);
    assert!(std::sync::Arc::ptr_eq(&before, &h.state().session.model));
}

#[test]
fn a_window_hands_its_family_to_the_next_one_and_its_sill_to_another() {
    let mut h = app(&format!("{WALLS}\nwindow {{\"at\": [1000, 0]}}"));
    let [a, b] = ids(&h, "window")[..] else { panic!() };
    let sill = |h: &Harness<BimApp>, id: Id| match h.state().session.model.elements.get(id) {
        Some(Element::Window(o)) => o.sill,
        _ => panic!(),
    };
    assert_ne!(sill(&h, a), sill(&h, b));
    h.state_mut().pick_up_parameters(Some(a), false);
    let Some(Element::Window(shown)) = h.state().session.model.elements.get(a).cloned() else { panic!() };
    assert_eq!(h.state().opening_pick("window"), (shown.family, Some(shown.type_name)));
    h.state_mut().inject_parameters(&[b]);
    assert_eq!(sill(&h, a), sill(&h, b));
}

/// The Floor tool opens its contour at once: with no line down both keys still work over it, and with one they are the contour's.
#[test]
fn over_a_contour_with_no_line_both_keys_still_work() {
    let mut h = app(&format!(
        "{WALLS}\n{}",
        r#"floor {"boundary": [[0,-4000],[2000,-4000],[2000,-1500],[0,-1500]], "offset": 150}
floor {"boundary": [[3000,-4000],[5000,-4000],[5000,-1500],[3000,-1500]]}"#
    ));
    let [a, b] = ids(&h, "floor")[..] else { panic!() };
    let offset = |h: &Harness<BimApp>, id: Id| match h.state().session.model.elements.get(id) {
        Some(Element::Floor(f)) => f.offset,
        _ => panic!(),
    };
    click_with(&mut h, P2(0.0, -3000.0), PICK);
    assert!(h.state().sketch.is_some(), "the Floor tool's contour: {}", h.state().status.text);
    click_with(&mut h, P2(5000.0, -3000.0), inject());
    assert_eq!((offset(&h, a), offset(&h, b)), (150.0, 150.0), "{}", h.state().status.text);
    assert!(h.state().sketch.is_none(), "the empty contour is put away, so undo is the gift's");
    h.state_mut().run("undo", json!({}));
    assert_eq!(offset(&h, b), 0.0);
    // The eyedropper leaves an empty contour for a wall's tool.
    click_with(&mut h, P2(0.0, -3000.0), PICK);
    click_with(&mut h, A, PICK);
    assert!(h.state().sketch.is_none());
    assert_eq!(h.state().tool, Tool::Wall(Vec::new()));
}

#[test]
fn the_keys_work_in_3d_and_the_buttons_on_the_selection() {
    let mut h = app(WALLS);
    let [a, b] = ids(&h, "wall")[..] else { panic!() };
    // The buttons: from the first selected, into all selected; Modify stays in hand.
    click(&mut h, A);
    h.state_mut().execute_shortcut_action("Pick Up Parameters");
    assert_eq!((h.state().tool.clone(), h.state().selection.clone()), (Tool::Modify, vec![a]));
    assert!(!h.state().status.error, "{}", h.state().status.text);
    click(&mut h, B);
    h.state_mut().execute_shortcut_action("Inject Parameters");
    assert!(like(&h, a, b), "{}", h.state().status.text);
    h.state_mut().run("undo", json!({}));
    h.state_mut().transfer_held = None;
    key(&mut h, Key::Escape);
    press(&mut h, "Default 3D View");
    h.run();
    let click3 = |h: &mut Harness<BimApp>, y: f64, z: f64, modifiers: Modifiers| {
        let pos = h.state().screen3([2500.0, y, z]);
        h.hover_at(pos);
        h.run();
        for pressed in [true, false] {
            h.event(Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers });
        }
        h.run();
    };
    click3(&mut h, 0.0, 2300.0, PICK);
    assert_eq!(h.state().tool, Tool::Wall(Vec::new()), "{}", h.state().status.text);
    click3(&mut h, 3000.0, 2900.0, inject());
    assert!(like(&h, a, b), "{}", h.state().status.text);
}

/// The sign beside the pointer, only while the keys are held and a click would be theirs.
#[test]
fn the_pointer_shows_an_eyedropper_or_a_syringe_while_its_keys_are_held() {
    let mut h = app(WALLS);
    let pos = h.state().screen(A);
    h.hover_at(pos);
    h.run();
    for (keys, wanted) in [
        (Modifiers::NONE, None),
        (PICK, Some(Cursor::Symbol(Icon::Eyedropper))),
        (inject(), Some(Cursor::Symbol(Icon::Syringe))),
        (PICK | Modifiers::SHIFT, None),
    ] {
        h.event(Event::ModifiersChanged(keys));
        h.hover_at(pos);
        h.run();
        assert_eq!(h.state().pointer_shown().map(|s| s.cursor), wanted, "{keys:?}");
    }
}

/// With a tool in hand, the keys put its snap mark away: the click is on an element, not at a point.
#[test]
fn no_snap_is_marked_while_the_keys_are_held() {
    let mut h = app(WALLS);
    tool(&mut h, "Wall");
    let pos = h.state().screen(A);
    for (keys, marked) in [(Modifiers::NONE, true), (PICK, false), (inject(), false)] {
        h.event(Event::ModifiersChanged(keys));
        h.state().canvas.found.set(None);
        h.hover_at(pos);
        h.run();
        assert_eq!(h.state().canvas.found.get().is_some(), marked, "{keys:?}");
    }
}
