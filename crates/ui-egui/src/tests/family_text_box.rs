//! A text's and a label's box in an annotation family's document: selected, its corners and sides are grips that resize it
//! (its width is where its text wraps), snapping as a line's end does; Align stretches a side of it onto a line; and its
//! Properties hold Align and Vertical Align, for a label too, with no Wrap Width.
use super::family_drag_move::{press_and_move, release};
use super::family_views::{click_family, editor};
use super::*;
use bimcraft_core::family::{Expr, Label};
use bimcraft_core::geom::P2;

fn num(e: &Expr) -> f64 {
    match e {
        Expr::Number(x) => *x,
        _ => f64::NAN,
    }
}

/// An annotation family `Tag` of `symbols` (JSON), open in its document.
fn tag(symbols: &str) -> Harness<'static, BimApp> {
    let mut h = app(&format!(r#"family {{"name": "Tag", "category": "annotation", "types": {{"A": {{}}}}, "symbols": {symbols}}}"#));
    h.set_size(vec2(1600., 1000.));
    h.state_mut().edit_family("Tag");
    h.run();
    h
}

/// A text at [10, 20], its box 40 wide and 10 tall standing on it by its top left: from [10, 10] to [50, 20].
const BOXED: &str = r#"{"text": {"at": [10, 20], "height": 2.5, "value": "Hello", "valign": "top", "wrap": 40, "box_height": 10}}"#;

/// The family's text `i` in the draft.
fn text(h: &Harness<BimApp>, i: usize) -> Label {
    editor(h).draft_family().unwrap().symbols[i].text.clone().unwrap()
}

/// Its point, width and height, as numbers.
fn placed(l: &Label) -> (f64, f64, f64, f64) {
    (num(&l.at[0]), num(&l.at[1]), l.wrap.as_ref().map_or(f64::NAN, num), l.box_height.as_ref().map_or(f64::NAN, num))
}

/// Drags from `from` to `to` (the family's mm) and lets go.
fn drag(h: &mut Harness<BimApp>, from: [f64; 2], to: [f64; 2]) {
    let at = press_and_move(h, [from[0], from[1], 0.0], [to[0] - from[0], to[1] - from[1], 0.0], Modifiers::NONE);
    release(h, at);
}

#[test]
fn a_selected_texts_box_resizes_by_a_side_or_a_corner_its_text_wrapping_at_its_width() {
    let mut h = tag(&format!("[{BOXED}]"));
    click_family(&mut h, [30.0, 15.0, 0.0]);
    assert_eq!(editor(&h).selected_symbol(), Some(0), "picked inside its box");
    // Its right side: wider, its point where it was.
    drag(&mut h, [50.0, 15.0], [70.0, 15.0]);
    assert_eq!(placed(&text(&h, 0)), (10.0, 20.0, 60.0, 10.0), "{}", h.state().status.text);
    // Its top left corner: up and left, the point it stands on (its top left) taken along.
    drag(&mut h, [10.0, 20.0], [-5.0, 30.0]);
    assert_eq!(placed(&text(&h, 0)), (-5.0, 30.0, 75.0, 20.0), "{}", h.state().status.text);
    assert_eq!(editor(&h).steps(), 2, "each drag one step");
}

#[test]
fn a_box_of_no_size_given_takes_its_letterings_when_a_grip_is_first_dragged() {
    let mut h = tag(r#"[{"text": {"at": [10, 20], "height": 2.5, "value": "Hello"}}]"#);
    click_family(&mut h, [10.5, 20.0, 0.0]);
    assert_eq!(editor(&h).selected_symbol(), Some(0));
    // Where its box is now: as its lettering is.
    let f = editor(&h).draft_family().unwrap();
    let mark = bimcraft_core::family::annotation::marks(&f, &Default::default()).unwrap().remove(0);
    let corners = bimcraft_core::render::annotation_label_box(&h.state().session.model, &f, &mark).unwrap();
    let (right, tall) = (corners[1].0, corners[2].1 - corners[1].1);
    let middle = (corners[1].1 + corners[2].1) / 2.0;
    drag(&mut h, [right, middle], [right + 30.0, middle]);
    let (x, y, w, hgt) = placed(&text(&h, 0));
    assert_eq!((x, y), (10.0, 20.0));
    assert!((w - (right - 10.0 + 30.0)).abs() < 0.05 && (hgt - tall).abs() < 0.05, "{w} {hgt} against {right} {tall}");
}

#[test]
fn a_box_side_dragged_near_a_line_snaps_to_it() {
    let mut h = tag(&format!(r#"[{BOXED}, {{"line": [[80, -10], [80, 40]]}}]"#));
    click_family(&mut h, [30.0, 15.0, 0.0]);
    drag(&mut h, [50.0, 15.0], [79.4, 15.3]);
    assert_eq!(placed(&text(&h, 0)), (10.0, 20.0, 70.0, 10.0), "onto the line at 80: {}", h.state().status.text);
}

#[test]
fn align_stretches_a_side_of_a_texts_box_onto_a_line() {
    let mut h = tag(&format!(r#"[{BOXED}, {{"line": [[100, 0], [100, 40]]}}, {{"line": [[60, 40], [120, 40]]}}]"#));
    shortcut(&mut h, "AL");
    // The line at x 100, then the box's right side: the side goes onto it, the left side stays.
    click_family(&mut h, [100.0, 30.0, 0.0]);
    click_family(&mut h, [50.0, 12.0, 0.0]);
    assert_eq!(placed(&text(&h, 0)), (10.0, 20.0, 90.0, 10.0), "{}", h.state().status.text);
    // The line at y 40, then its top: taller, its point (its top) on the line.
    click_family(&mut h, [110.0, 40.0, 0.0]);
    click_family(&mut h, [30.0, 20.0, 0.0]);
    assert_eq!(placed(&text(&h, 0)), (10.0, 40.0, 90.0, 30.0), "{}", h.state().status.text);
}

#[test]
fn a_text_and_a_label_have_align_and_vertical_align_and_no_wrap_width() {
    let label = r#"{"text": {"at": [10, 60], "height": 2.5, "value": "{Width}", "parts": [{"parameter": "Width"}]}}"#;
    let mut h = app(&format!(
        r#"family {{"name": "Tag", "category": "annotation", "types": {{"A": {{}}}}, "parameters": [{{"name": "Width", "value": 100}}], "symbols": [{BOXED}, {label}]}}"#
    ));
    h.set_size(vec2(1600., 1000.));
    h.state_mut().edit_family("Tag");
    h.run();
    for i in [0, 1] {
        h.state_mut().active_family_mut().unwrap().select_symbol(i);
        h.run();
        let n = i + 1;
        assert!(h.query_by_label(&format!("Symbol Align {n}")).is_some(), "{n}");
        assert!(h.query_by_label(&format!("Symbol Vertical Align {n}")).is_some(), "{n}");
        assert!(h.query_by_label(&format!("Symbol Wrap Width {n}")).is_none(), "its box's width is its grips'");
    }
    // Centred, its box stays where it is: its point goes to the middle of it.
    h.state_mut().active_family_mut().unwrap().select_symbol(0);
    h.run();
    // Below the palette's fold: scrolled to, as a user would.
    h.get_by_label("Symbol Align 1").scroll_to_me();
    h.run();
    h.get_by_label("Symbol Align 1").click();
    h.run();
    press_near(&mut h, "Centre", "Symbol Align 1");
    let l = text(&h, 0);
    assert_eq!(l.align, bimcraft_core::family::Align::Center);
    assert_eq!(placed(&l), (30.0, 20.0, 40.0, 10.0));
    // At its bottom: its point on its bottom side.
    h.get_by_label("Symbol Vertical Align 1").scroll_to_me();
    h.run();
    h.get_by_label("Symbol Vertical Align 1").click();
    h.run();
    press_near(&mut h, "Bottom", "Symbol Vertical Align 1");
    assert_eq!(placed(&text(&h, 0)), (30.0, 10.0, 40.0, 10.0));
    let corners = bimcraft_core::family::annotation::text_box(P2(30.0, 10.0), l.align, text(&h, 0).valign, 40.0, 10.0, 0.0);
    assert_eq!((corners[0], corners[2]), (P2(10.0, 10.0), P2(50.0, 20.0)), "the same box");
}
