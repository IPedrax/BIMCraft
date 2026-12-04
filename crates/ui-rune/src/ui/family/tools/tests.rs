//! The family window's tools driven as a person drives them, headless: Rune's `Runtime` on the app's real state and view. The ribbon's buttons
//! put a tool in hand and show its Options Bar, a drag from the piece moves it, Ctrl+C and Ctrl+V go through the system clipboard (Rune's
//! memory clipboard stands for it), and a press on nothing is still a box's.

use std::time::Duration;

use bimcraft_core::family::Category;
use bimcraft_core::family::select::Picked;
use rune::{Env, Key, KeyEvent, Mods, PointerButton, Runtime};
use serde_json::json;

use crate::app::App;
use crate::family::tools::Hand;
use crate::ui::family::tests::find_on_ribbon;
use crate::ui::{on_key, poll, view};

/// A new table of two boxes of numbers, shown in plan with its view made.
fn window(mem: &rune::clipboard::MemoryClipboard) -> Runtime<App> {
    let mut rt = Runtime::new(App::sample(), view, (1280.0, 900.0), Env::new(true, 1.0));
    rt.use_clipboard(mem);
    rt.on_key = Some(on_key);
    rt.poll = Some(poll);
    for _ in 0..3 {
        rt.frame(0.0);
    }
    rt.update(|s, _| {
        assert!(s.new_family(Category::Furniture));
        let boxes = json!({"forms": [
            {"profile": [[100, 100], [500, 100], [500, 500], [100, 500]], "from": 0, "to": 750},
            {"profile": [[600, 100], [800, 100], [800, 300], [600, 300]], "from": 0, "to": 750},
        ]});
        s.families.active_doc_mut().expect("a document").edit(boxes).expect("two boxes");
    });
    made(&mut rt);
    rt
}

/// Frames, with the window's poll, until the view shown is made and nothing is waiting: the thread answers between them.
fn made(rt: &mut Runtime<App>) {
    for _ in 0..1000 {
        rt.frame(0.05);
        if rt.state.families.active_doc().is_some_and(|d| d.views.current().is_some() && !d.views.busy()) {
            for _ in 0..3 {
                rt.frame(0.05);
            }
            return;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("the view was never made");
}

fn tap(rt: &mut Runtime<App>, key: &str) {
    for _ in 0..3 {
        rt.frame(0.05);
    }
    let at = find_on_ribbon(rt, key).unwrap_or_else(|| panic!("an element keyed {key}"));
    rt.pointer_down(at.0, at.1);
    rt.pointer_up(at.0, at.1);
    for _ in 0..3 {
        rt.frame(0.05);
    }
}

fn text_of(rt: &Runtime<App>, key: &str) -> Option<String> {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key)).and_then(|e| e.text)
}

fn hand(rt: &Runtime<App>) -> Option<Hand> {
    rt.state.families.active_doc().and_then(|d| d.tools.hand.clone())
}

/// Point (`x`, `y`) of the family as a window point.
fn at(rt: &Runtime<App>, x: f64, y: f64) -> (f32, f32) {
    let (cx, cy) = rt.find("family-canvas").expect("the canvas");
    let doc = rt.state.families.active_doc().expect("a document");
    let (w, h) = doc.views.size;
    let m = doc.views.current().expect("a view");
    let p = m.lines.view.px(m.staged.to_view(m.which, [x, y, 0.0]));
    (cx - w / 2.0 + p.0, cy - h / 2.0 + p.1)
}

fn first_corner(rt: &Runtime<App>, i: usize) -> [f64; 2] {
    use bimcraft_core::family::Expr;
    use bimcraft_core::family::sketch::FormCurve;
    let family = rt.state.families.active_doc().and_then(|d| d.family()).expect("a family");
    match &family.forms[i].sketch[0].curve {
        FormCurve::Line { start: [Expr::Number(x), Expr::Number(y)], .. } => [*x, *y],
        other => panic!("{other:?}"),
    }
}

fn press(rt: &mut Runtime<App>, key: Key, mods: Mods) {
    rt.key(KeyEvent { key, mods });
    for _ in 0..3 {
        rt.frame(0.05);
    }
}

#[test]
fn the_rows_of_buttons_put_a_tool_in_hand_and_show_its_options() {
    let mem = rune::clipboard::memory();
    let mut rt = window(&mem);
    for key in [
        "family-tool-plane",
        "family-tool-ref-line",
        "family-tool-symbol-line",
        "family-tool-connector-pipe",
        "family-tool-component",
        "family-tool-load",
        "family-tool-move",
        "family-tool-rotate",
        "family-tool-mirror-draw",
        "family-tool-scale",
        "family-tool-offset",
        "family-tool-measure",
        "family-clip-copy",
        "family-clip-paste",
    ] {
        assert!(find_on_ribbon(&mut rt, key).is_some(), "a button keyed {key}");
    }
    assert!(rt.find("family-prompt").is_none(), "no tool, no Options Bar");
    tap(&mut rt, "family-tool-plane");
    assert!(matches!(hand(&rt), Some(Hand::Datum { line: false, .. })));
    assert!(text_of(&rt, "family-prompt").is_some_and(|p| p.contains("Reference Plane")));
    tap(&mut rt, "family-tool-offset");
    assert!(rt.find("family-opt-offset").is_some() && rt.find("family-opt-offset-copy").is_some(), "Offset's distance and Copy");
    // Move wants something selected: the strip says so.
    tap(&mut rt, "family-tool-move");
    assert!(text_of(&rt, "family-message").is_some_and(|m| m.contains("Select what Move takes first")), "{:?}", rt.state.message);
    rt.update(|s, _| {
        s.families.active_doc_mut().expect("a document").selection.apply(&[Picked::Form(0)], crate::family::select::How::Replace);
    });
    tap(&mut rt, "family-tool-rotate");
    assert!(rt.find("family-opt-angle").is_some() && rt.find("family-opt-place").is_some() && rt.find("family-opt-rotate-copy").is_some());
    tap(&mut rt, "family-opt-place");
    assert!(matches!(hand(&rt), Some(Hand::Modify(crate::family::tools::Tool::Rotate { placing: true, .. }))));
    tap(&mut rt, "family-tool-copy");
    tap(&mut rt, "family-opt-multiple");
    assert!(rt.state.families.active_doc().is_some_and(|d| d.tools.options.multiple));
    // A symbolic line is made, selected, at once.
    tap(&mut rt, "family-tool-symbol-line");
    assert_eq!(rt.state.families.active_doc().map(|d| d.selection.items().to_vec()), Some(vec![Picked::Symbol(0)]));
    press(&mut rt, Key::Escape, Mods::default());
}

#[test]
fn a_drag_from_the_piece_moves_it_and_a_drag_from_nothing_is_still_a_box() {
    let mem = rune::clipboard::memory();
    let mut rt = window(&mem);
    let start = at(&rt, 300.0, 300.0);
    rt.pointer_move(start.0, start.1);
    rt.frame(0.05);
    rt.pointer_down(start.0, start.1);
    for k in 1..=5 {
        rt.pointer_move(start.0 + 20.0 * k as f32, start.1 + 10.0 * k as f32);
        rt.frame(0.05);
    }
    rt.pointer_up(start.0 + 100.0, start.1 + 50.0);
    rt.frame(0.05);
    let moved = first_corner(&rt, 0);
    assert!(moved != [100.0, 100.0], "the piece moved: {moved:?}");
    assert_eq!(rt.state.families.active_doc().map(|d| d.selection.items().to_vec()), Some(vec![Picked::Form(0)]));
    assert_eq!(rt.state.families.active_doc().map(|d| d.family().map_or(0, |f| f.forms.len())), Some(2));
    // One undo takes the whole drag back.
    press(&mut rt, Key::Command('z'), Mods { cmd: true, ..Mods::default() });
    assert_eq!(first_corner(&rt, 0), [100.0, 100.0]);
    made(&mut rt);
    // From nothing, the press drags a box out and moves nothing.
    let (cx, cy) = rt.find("family-canvas").expect("the canvas");
    let (w, h) = rt.state.families.active_doc().map_or((0.0, 0.0), |d| d.views.size);
    let nothing = (cx - w / 2.0 + 8.0, cy - h / 2.0 + 8.0);
    rt.pointer_move(nothing.0, nothing.1);
    rt.pointer_down(nothing.0, nothing.1);
    rt.pointer_move(nothing.0 + 30.0, nothing.1 + 20.0);
    rt.frame(0.05);
    assert!(rt.state.families.active_doc().is_some_and(|d| d.views.rubber.is_some() && d.tools.moving.is_none()));
    rt.pointer_up(nothing.0 + 30.0, nothing.1 + 20.0);
    rt.frame(0.05);
    assert_eq!(first_corner(&rt, 0), [100.0, 100.0]);
}

#[test]
fn ctrl_c_and_ctrl_v_go_through_the_system_clipboard_and_a_click_puts_the_copy_down() {
    let mem = rune::clipboard::memory();
    let mut rt = window(&mem);
    let ctrl = Mods { cmd: true, ..Mods::default() };
    press(&mut rt, Key::Command('c'), ctrl);
    assert!(mem.text().is_none(), "nothing selected, nothing copied");
    rt.update(|s, _| {
        s.families.active_doc_mut().expect("a document").selection.apply(&[Picked::Form(0)], crate::family::select::How::Replace);
    });
    press(&mut rt, Key::Command('c'), ctrl);
    let text = mem.text().map(|t| t.to_string()).expect("the system clipboard holds the copy");
    assert!(bimcraft_core::family::clipboard::is_family_clipboard(&text), "{text:.40}");
    press(&mut rt, Key::Command('v'), ctrl);
    assert!(matches!(hand(&rt), Some(Hand::Paste(_))), "the paste follows the pointer: {:?}", rt.state.message);
    let to = at(&rt, 500.0, 300.0);
    rt.pointer_move(to.0, to.1);
    rt.frame(0.05);
    rt.pointer_down(to.0, to.1);
    rt.pointer_up(to.0, to.1);
    rt.frame(0.05);
    assert_eq!(rt.state.families.active_doc().map(|d| d.family().map_or(0, |f| f.forms.len())), Some(3), "{:?}", rt.state.message);
    assert!(hand(&rt).is_none());
    // Ctrl+X takes the copy away as one step.
    press(&mut rt, Key::Command('x'), ctrl);
    assert_eq!(rt.state.families.active_doc().map(|d| d.family().map_or(0, |f| f.forms.len())), Some(2));
}

#[test]
fn a_middle_drag_pans_and_neither_picks_nor_holds_a_press() {
    let mem = rune::clipboard::memory();
    let mut rt = window(&mem);
    let (x, y) = at(&rt, 300.0, 300.0);
    rt.button_down(x, y, PointerButton::Middle);
    rt.pointer_move(x + 40.0, y + 10.0);
    rt.frame(0.05);
    rt.button_up(x + 40.0, y + 10.0, PointerButton::Middle);
    rt.frame(0.05);
    let doc = rt.state.families.active_doc().expect("a document");
    assert!(
        doc.selection.items().is_empty() && doc.tools.pressed.is_none(),
        "a pan on a piece selects nothing and leaves no press for Escape"
    );
}
