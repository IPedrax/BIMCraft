//! The Modify tools on an annotation family's symbols, as on a project's detail lines (`editor/symbol_edit.rs`,
//! `modify.rs`): Rotate, Mirror and Scale take them, Offset makes a line its distance off, Trim/Extend Single and to Corner
//! run lines to each other, and Split Element cuts one in two.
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

fn tag(symbols: &str) -> Harness<'static, BimApp> {
    let mut h = app(&format!(r#"family {{"name": "Tag", "category": "annotation", "types": {{"A": {{}}}}, "symbols": {symbols}}}"#));
    h.set_size(vec2(1600., 1000.));
    h.state_mut().edit_family("Tag");
    h.run();
    h
}

/// Each symbol's line, rounded to a thousandth.
fn lines(h: &Harness<BimApp>) -> Vec<Vec<(f64, f64)>> {
    let r = |x: f64| (x * 1000.0).round() / 1000.0;
    editor(h).draft_family().unwrap().symbols.iter().map(|y| y.line.iter().map(|p| (r(num(&p[0])), r(num(&p[1])))).collect()).collect()
}

fn select(h: &mut Harness<BimApp>, symbols: &[usize]) {
    let taken: Vec<Picked> = symbols.iter().map(|i| Picked::Symbol(*i)).collect();
    h.state_mut().active_family_mut().unwrap().selection.apply(&taken, How::Replace);
    h.run();
}

fn tool(h: &mut Harness<BimApp>, name: &str) {
    topmost(h, "Modify");
    h.get_all_by_label(name).find(|n| n.accesskit_node().role() == Role::Button).expect(name).click();
    h.run();
}

const LINE: &str = r#"[{"line": [[0, 5], [30, 5]]}]"#;

#[test]
fn rotate_turns_a_line_about_its_middle() {
    let mut h = tag(LINE);
    select(&mut h, &[0]);
    tool(&mut h, "Rotate");
    assert!(h.state().status.text.is_empty(), "{}", h.state().status.text);
    click_family(&mut h, [30.0, 5.0, 0.0]);
    click_family(&mut h, [15.0, 20.0, 0.0]);
    assert_eq!(lines(&h)[0], [(15.0, -10.0), (15.0, 20.0)], "{}", h.state().status.text);
}

#[test]
fn mirror_copies_a_line_across_the_axis_drawn() {
    let mut h = tag(LINE);
    select(&mut h, &[0]);
    tool(&mut h, "Mirror - Draw Axis");
    click_family(&mut h, [-10.0, 12.0, 0.0]);
    click_family(&mut h, [50.0, 12.0, 0.0]);
    let l = lines(&h);
    assert_eq!(l.len(), 2, "a copy: {}", h.state().status.text);
    assert_eq!(l[1], [(0.0, 19.0), (30.0, 19.0)]);
}

#[test]
fn scale_sizes_a_line_from_its_origin() {
    let mut h = tag(LINE);
    select(&mut h, &[0]);
    tool(&mut h, "Scale");
    click_family(&mut h, [0.0, 5.0, 0.0]);
    click_family(&mut h, [30.0, 5.0, 0.0]);
    click_family(&mut h, [60.0, 5.0, 0.0]);
    assert_eq!(lines(&h)[0], [(0.0, 5.0), (60.0, 5.0)], "{}", h.state().status.text);
}

#[test]
fn offset_copies_a_line_its_distance_off_on_the_side_clicked() {
    let mut h = tag(LINE);
    tool(&mut h, "Offset");
    // A 2D family's Offset starts at 2 mm, its size on paper.
    assert_eq!(editor(&h).views.modify_options.offset, "2");
    click_family(&mut h, [15.0, 5.6, 0.0]);
    let l = lines(&h);
    assert_eq!(l.len(), 2, "{}", h.state().status.text);
    assert_eq!(l[1], [(0.0, 7.0), (30.0, 7.0)]);
}

#[test]
fn trim_extend_single_runs_a_line_on_to_the_boundary_picked() {
    let mut h = tag(r#"[{"line": [[0, 5], [30, 5]]}, {"line": [[40, -10], [40, 20]]}]"#);
    tool(&mut h, "Trim/Extend Single Element");
    assert!(h.state().status.text.is_empty(), "{}", h.state().status.text);
    click_family(&mut h, [40.0, 15.0, 0.0]);
    click_family(&mut h, [10.0, 5.0, 0.0]);
    assert_eq!(lines(&h)[0], [(0.0, 5.0), (40.0, 5.0)], "{}", h.state().status.text);
}

#[test]
fn trim_extend_to_corner_takes_two_lines_to_where_they_cross() {
    let mut h = tag(r#"[{"line": [[0, 5], [30, 5]]}, {"line": [[40, 15], [40, 35]]}]"#);
    shortcut(&mut h, "TR");
    assert!(editor(&h).views.corner.is_some());
    click_family(&mut h, [10.0, 5.0, 0.0]);
    click_family(&mut h, [40.0, 25.0, 0.0]);
    let l = lines(&h);
    assert_eq!(l[0], [(0.0, 5.0), (40.0, 5.0)], "{}", h.state().status.text);
    assert_eq!(l[1], [(40.0, 5.0), (40.0, 35.0)]);
}

#[test]
fn split_element_cuts_a_line_in_two_where_clicked() {
    let mut h = tag(LINE);
    tool(&mut h, "Split Element");
    click_family(&mut h, [10.0, 5.0, 0.0]);
    let l = lines(&h);
    assert_eq!(l.len(), 2, "{}", h.state().status.text);
    assert_eq!(l[0], [(0.0, 5.0), (10.0, 5.0)]);
    assert_eq!(l[1], [(10.0, 5.0), (30.0, 5.0)]);
}
