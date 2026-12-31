//! Snapping and moving an annotation family's symbols as the project's details are: a line's end grip snaps to another's
//! end, Move and Rotate mark what their points snap to (an arc's centre as well as a line's end), a group drawn on the
//! datums drags as a group live, Align moves a symbol's line onto a reference or another symbol's line, and a region's
//! sketch snaps to the symbols drawn.
use super::family_drag_move::{press_and_move, release};
use super::family_views::{click_family, editor};
use super::*;
use crate::editor::select_box::{How, Picked};
use bimcraft_core::family::Expr;
use egui_kittest::kittest::NodeT;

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

const TWO: &str = r#"[{"line": [[0, 0], [30, 0]]}, {"line": [[0, 20], [30, 20]]}]"#;

fn lines(h: &Harness<BimApp>) -> Vec<Vec<(f64, f64)>> {
    editor(h).draft_family().unwrap().symbols.iter().map(|y| y.line.iter().map(|p| (num(&p[0]), num(&p[1]))).collect()).collect()
}

fn select(h: &mut Harness<BimApp>, symbols: &[usize]) {
    let taken: Vec<Picked> = symbols.iter().map(|i| Picked::Symbol(*i)).collect();
    h.state_mut().active_family_mut().unwrap().selection.apply(&taken, How::Replace);
    h.run();
}

fn modify_tool(h: &mut Harness<BimApp>, name: &str) {
    topmost(h, "Modify");
    h.get_all_by_label(name).find(|n| n.accesskit_node().role() == Role::Button).expect(name).click();
    h.run();
}

#[test]
fn a_lines_end_grip_snaps_to_another_lines_end_and_marks_it() {
    let mut h = tag(TWO);
    click_family(&mut h, [15.0, 0.0, 0.0]);
    let (a, b) = super::family_drag_move::ends(&h, [30.0, 0.0, 0.0], [0.4, 19.6, 0.0]);
    h.hover_at(a);
    h.run();
    h.event(Event::PointerButton { pos: a, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE });
    h.run();
    for t in [0.25, 0.5, 0.75, 1.0] {
        h.hover_at(a + (b - a) * t);
        h.run();
    }
    assert!(painted_text(&h).iter().any(|s| s == "Endpoint"), "the snap marked while the grip is held: {:?}", painted_text(&h));
    release(&mut h, b);
    assert_eq!(lines(&h)[0], [(0.0, 0.0), (30.0, 20.0)]);
}

#[test]
fn move_marks_its_snap_and_lands_on_a_dots_centre() {
    let mut h = tag(r#"[{"line": [[0, 0], [30, 0]]}, {"dot": {"centre": [60, 40], "radius": 3}}]"#);
    click_family(&mut h, [15.0, 0.0, 0.0]);
    modify_tool(&mut h, "Move");
    let p = editor(&h).views.screen_of([30.3, 0.4, 0.0]).unwrap();
    h.hover_at(p);
    h.run();
    h.run();
    assert!(painted_text(&h).iter().any(|s| s == "Endpoint"), "{:?}", painted_text(&h));
    click_family(&mut h, [30.3, 0.4, 0.0]);
    click_family(&mut h, [60.4, 39.7, 0.0]);
    assert_eq!(lines(&h)[0], [(30.0, 40.0), (60.0, 40.0)], "from the line's end to the dot's centre");
}

#[test]
fn a_group_on_the_datums_drags_as_a_group_and_shows_where_while_held() {
    let mut h = tag(TWO);
    select(&mut h, &[0, 1]);
    shortcut(&mut h, "GP");
    click_family(&mut h, [15.0, 0.0, 0.0]);
    // Pressed on the line along Center (Front/Back): the group moves, not the datum.
    let at = press_and_move(&mut h, [15.0, 0.0, 0.0], [0.0, 40.0, 0.0], Modifiers::NONE);
    assert_eq!(lines(&h)[1], [(0.0, 60.0), (30.0, 60.0)], "moved while held: {}", h.state().status.text);
    release(&mut h, at);
    assert_eq!(lines(&h)[0], [(0.0, 40.0), (30.0, 40.0)]);
}

#[test]
fn align_moves_a_symbols_line_onto_a_reference_or_another_symbols_line() {
    let mut h = tag(r#"[{"line": [[10, 5], [40, 5]]}, {"line": [[50, 20], [50, 60]]}, {"line": [[0, 30], [0, 70]]}]"#);
    shortcut(&mut h, "AL");
    // To another symbol's line: the vertical at x 50 onto the one at x 0... first what it goes onto, off any datum.
    click_family(&mut h, [0.0, 50.0, 0.0]);
    click_family(&mut h, [50.0, 40.0, 0.0]);
    // The first pick is on Center (Left/Right), a reference: it aligns to that, the same line.
    assert_eq!(lines(&h)[1], [(0.0, 20.0), (0.0, 60.0)], "{}", h.state().status.text);
    // A symbol's line onto a datum: the level line at y 5 onto Center (Front/Back).
    click_family(&mut h, [100.0, 0.0, 0.0]);
    click_family(&mut h, [25.0, 5.0, 0.0]);
    assert_eq!(lines(&h)[0], [(10.0, 0.0), (40.0, 0.0)], "{}", h.state().status.text);
}

#[test]
fn align_takes_a_symbols_line_as_the_reference() {
    let mut h = tag(r#"[{"line": [[10, 5], [40, 5]]}, {"line": [[10, 25], [40, 25]]}]"#);
    shortcut(&mut h, "AL");
    click_family(&mut h, [25.0, 25.0, 0.0]);
    click_family(&mut h, [25.0, 5.0, 0.0]);
    assert_eq!(lines(&h)[0], [(10.0, 25.0), (40.0, 25.0)], "{}", h.state().status.text);
}

#[test]
fn align_previews_a_turn_onto_a_symbols_line_and_commits_it_on_click() {
    let mut h = tag(r#"[{"line": [[10, 25], [60, 25]]}, {"line": [[50, 40], [50, 60]]}]"#);
    let initial = lines(&h);
    shortcut(&mut h, "AL");
    click_family(&mut h, [30.0, 25.0, 0.0]);
    let screen = |h: &Harness<BimApp>, x, y| editor(h).views.screen_of([x, y, 0.0]).unwrap();
    let hover = screen(&h, 50.0, 50.0);
    h.hover_at(hover);
    h.run();
    h.run();
    let preview = [screen(&h, 40.0, 25.0), screen(&h, 60.0, 25.0)];
    let near = |p: egui::Pos2, q: egui::Pos2| p.distance(q) < 1.0;
    assert!(h.output().shapes.iter().any(|c| matches!(&c.shape, egui::Shape::Path(p)
        if p.points.len() == 2 && preview.iter().all(|q| p.points.iter().any(|p| near(*p, *q))))));
    assert_eq!(lines(&h), initial);
    click_family(&mut h, [50.0, 50.0, 0.0]);
    let after = lines(&h);
    assert_eq!(after[0], initial[0]);
    assert!(after[1].iter().all(|p| (p.1 - 25.0).abs() < 1e-8), "{:?}", after[1]);
    assert!(((after[1][0].0 - after[1][1].0).abs() - 20.0).abs() < 1e-8, "{:?}", after[1]);
}

#[test]
fn aligned_dimension_measures_two_symbols_and_follows_a_line_move() {
    use bimcraft_core::family::DimRef;
    let mut h = tag(r#"[{"line": [[10, 15], [55, 15]]}, {"line": [[10, 35], [55, 35]]}]"#);
    shortcut(&mut h, "DI");
    click_family(&mut h, [30.0, 15.0, 0.0]);
    click_family(&mut h, [30.0, 35.0, 0.0]);
    click_family(&mut h, [70.0, 25.0, 0.0]);
    let d = editor(&h).dimensions.last().cloned().expect("a dimension between the two lines");
    let f = editor(&h).draft_family().unwrap();
    assert_eq!(d.refs, f.symbols.iter().map(|y| DimRef::Symbol(y.guid, None, 0, 0)).collect::<Vec<_>>());
    assert_eq!(editor(&h).dimension_length(d.guid), Some(20.0));
    key(&mut h, Key::Escape);
    click_family(&mut h, [30.0, 35.0, 0.0]);
    let at = press_and_move(&mut h, [30.0, 35.0, 0.0], [0.0, 15.0, 0.0], Modifiers::NONE);
    release(&mut h, at);
    let moved = lines(&h);
    let y = moved[1][0].1;
    assert!(y > 40.0, "the second line moved: {moved:?}");
    assert_eq!(editor(&h).dimension_length(d.guid), Some(y - moved[0][0].1));
    click_family(&mut h, [30.0, y, 0.0]);
    key(&mut h, Key::Delete);
    assert!(editor(&h).dimensions.is_empty());
}

#[test]
fn a_regions_sketch_snaps_to_the_symbols_drawn() {
    let mut h = tag(r#"[{"line": [[0, 0], [30, 0]]}, {"line": [[30, 0], [30, 30]]}]"#);
    press(&mut h, "Create");
    press(&mut h, "Filled Region");
    let f = editor(&h);
    assert!(f.sketching(), "{}", h.state().status.text);
    // A corner of the plan's lines, picked near: the sketch's point lands on it.
    click_family(&mut h, [30.4, 29.6, 0.0]);
    let pts = editor(&h).sketch.as_ref().map(|s| s.points.clone()).unwrap_or_default();
    assert_eq!(pts.first().copied(), Some(bimcraft_core::geom::P2(30.0, 30.0)), "{pts:?}");
}

#[test]
fn shift_keeps_a_dragged_end_level_with_the_lines_other_end() {
    let mut h = tag(r#"[{"line": [[0, 0], [30, 0]]}]"#);
    click_family(&mut h, [15.0, 0.0, 0.0]);
    let at = press_and_move(&mut h, [30.0, 0.0, 0.0], [10.0, 3.0, 0.0], Modifiers::SHIFT);
    release(&mut h, at);
    let l = &lines(&h)[0];
    assert!((l[1].0 - 40.0).abs() < 0.5 && l[1].1.abs() < 1e-9, "{l:?}");
}

#[test]
fn a_rest_on_a_lines_end_marks_it_and_a_new_line_ends_on_its_guide() {
    let mut h = tag(r#"[{"line": [[0, 0], [30, 0]]}]"#);
    press(&mut h, "Create");
    h.get_all_by_label("Line").find(|n| n.accesskit_node().role() == Role::Button).expect("Line").click();
    h.run();
    // Resting on the line's end: the ring fills, then the point is marked.
    let end = editor(&h).views.screen_of([30.2, 0.3, 0.0]).unwrap();
    h.hover_at(end);
    for _ in 0..90 {
        h.step();
    }
    assert_eq!(editor(&h).views.rest.points, [bimcraft_core::geom::P2(30.0, 0.0)], "marked by the rest");
    // A line from far off, ended upright over the mark: its end on the guide, x 30.
    click_family(&mut h, [-20.0, 50.0, 0.0]);
    click_family(&mut h, [30.6, 80.0, 0.0]);
    let made = lines(&h);
    let last = made.last().unwrap();
    assert!((last[1].0 - 30.0).abs() < 1e-6, "{last:?}");
}
