//! Numbers typed while drawing: a line's or a wall's length, and with Tab its angle, at the cursor; the same in both profiles.

use super::*;

/// A detail line's tool in hand, a point clicked and the cursor out at `to` from it: what the cursor says then.
fn line_under_the_cursor(to: P2) -> Harness<'static, TracerApp> {
    let mut h = app("");
    press(&mut h, "Annotate");
    press(&mut h, "Detail Line");
    click(&mut h, P2(0.0, 0.0));
    h.hover_at(h.state().screen(to));
    h.run();
    h
}

/// What the cursor says as a shape is drawn from `base` toward `to`, as the line, wall and polyline tools show it: the
/// text `shape_dimensions` puts on screen.
fn cursor_text(h: &Harness<TracerApp>, base: P2, to: P2) -> String {
    let app = h.state();
    let texts = app.shape_texts(&app.session.model, &[base], to);
    assert_eq!(texts.len(), 1, "one number at the cursor: {texts:?}");
    texts[0].1.clone()
}

#[test]
fn a_lines_cursor_says_which_of_its_length_and_angle_enter_takes() {
    let mut h = line_under_the_cursor(P2(3000.0, 0.0));
    let idle = cursor_text(&h, P2(0.0, 0.0), P2(3000.0, 0.0));
    assert!(idle.starts_with("3000 mm") && !idle.contains('['), "no field is in hand until Tab: {idle:?}");
    key(&mut h, Key::Tab);
    let armed = cursor_text(&h, P2(0.0, 0.0), P2(3000.0, 0.0));
    assert!(armed.starts_with("[3000 mm]"), "the first Tab arms the length, the field Enter takes first: {armed:?}");
    key(&mut h, Key::Tab);
    let after = cursor_text(&h, P2(0.0, 0.0), P2(3000.0, 0.0));
    assert!(after.contains("[0°]"), "Tab again puts the angle in brackets, the one Enter takes now: {after:?}");
    key(&mut h, Key::Tab);
    let back = cursor_text(&h, P2(0.0, 0.0), P2(3000.0, 0.0));
    assert!(back.starts_with("[3000 mm]"), "Tab again is the length's: {back:?}");
}

/// The same as seen: the reading painted for the line changes when Tab takes a field. It did not: the line's preview
/// drew its own reading, which knew nothing of Tab, so the angle could be typed but nothing said so. The field in hand is
/// the one in the accent's selection fill.
#[test]
fn tab_changes_what_a_detail_lines_cursor_shows() {
    let mut h = line_under_the_cursor(P2(3000.0, 0.0));
    let boxes = |h: &Harness<TracerApp>| painted_boxes(h, crate::style::canvas_pal().accent);
    let before = boxes(&h);
    key(&mut h, Key::Tab);
    assert_eq!(boxes(&h), before + 1, "Tab must change what the cursor shows: one field in the selection fill");
    assert!(painted_text(&h).iter().any(|t| t.contains('°')), "the angle is still read: {:?}", painted_text(&h));
}

#[test]
fn a_walls_angle_is_typed_after_its_length_with_tab_in_both_profiles() {
    for rev in [false, true] {
        let mut h = if rev { app("") } else { tracer("") };
        tool(&mut h, "Wall");
        click(&mut h, P2(0.0, 0.0));
        h.event(Event::Text("3000".into()));
        h.run();
        key(&mut h, Key::Tab);
        h.event(Event::Text("90".into()));
        h.run();
        key(&mut h, Key::Enter);
        key(&mut h, Key::Escape);
        let w = walls(&h);
        assert_eq!(w.len(), 1, "rev {rev}");
        let (a, b) = w[0];
        assert!(a.dist(P2(0.0, 0.0)) < 1e-6 && b.dist(P2(0.0, 3000.0)) < 1e-6, "rev {rev}: {a:?} {b:?}");
    }
}
