use super::*;
use crate::tests::family_box_select::{near_segment, painted_lines};
use crate::tests::family_drag_move::family;
use bimcraft_core::family::Expr;

#[test]
fn a_selection_box_released_at_its_start_clicks_the_front_form() {
    let (mut h, _) = open(OVERLAP, "Overlap");
    view(&mut h, Some(Which::Elevation(Side::Front)));
    let probe = [700.0, 0.0, 150.0];
    hover_family(&mut h, probe);
    assert_eq!(editor(&h).lit(), Some(Picked::Form(1)));
    let pos = editor(&h).views.screen_of(probe).unwrap();
    h.event(button(pos, true));
    h.run();
    h.hover_at(pos + vec2(24.0, 12.0));
    h.run();
    assert!(editor(&h).boxing());
    h.hover_at(pos);
    h.run();
    h.event(button(pos, false));
    h.run();
    assert!(!editor(&h).boxing());
    assert_eq!(selected(&h), [Picked::Form(1)]);
}

const COVERED: &str = concat!(
    r#"family {"name": "Covered in Front", "category": "generic", "types": {"T": {}}, "forms": ["#,
    r#"{"profile": [[100,100],[1300,100],[1300,300],[100,300]], "to": 700},"#,
    r#"{"profile": [[450,600],[950,600],[950,900],[450,900]], "from": 170, "to": 480}]}"#,
);
const COVERED_FACE: [f64; 3] = [700.0, 0.0, 320.0];

fn covered_in_front() -> Harness<'static, BimApp> {
    let (mut h, _) = open(COVERED, "Covered in Front");
    view(&mut h, Some(Which::Elevation(Side::Front)));
    hover_family(&mut h, COVERED_FACE);
    assert_eq!(editor(&h).views.stack, [Picked::Form(0), Picked::Form(1)]);
    h
}

fn has_hover_line(h: &Harness<BimApp>, point: [f64; 3]) -> bool {
    let at = editor(h).views.screen_of(point).unwrap();
    let color = crate::style::canvas_pal().hover;
    painted_lines(h).iter().any(|(a, b, c)| *c == color && near_segment(at, *a, *b) < 2.0)
}

#[test]
fn tab_draws_the_outline_of_a_form_completely_covered_in_front() {
    let mut h = covered_in_front();
    assert!(has_hover_line(&h, [700.0, 0.0, 700.0]), "the front form is outlined at its own top");
    key(&mut h, Key::Tab);
    assert_eq!(editor(&h).lit(), Some(Picked::Form(1)));
    assert!(
        has_hover_line(&h, [700.0, 0.0, 480.0]) && has_hover_line(&h, [950.0, 0.0, 320.0]),
        "the covered form is outlined at its top and right side"
    );
}

#[test]
fn dragging_the_tabbed_fully_covered_front_elevation_form_moves_only_its_ends() {
    let mut h = covered_in_front();
    assert!(!h.state().drag_on_selection);
    let before = family(&h);
    key(&mut h, Key::Tab);
    assert_eq!(editor(&h).lit(), Some(Picked::Form(1)));
    drag(&mut h, COVERED_FACE, [0.0, 0.0, 200.0], Modifiers::NONE);
    let after = family(&h);
    assert_eq!(selected(&h), [Picked::Form(1)]);
    assert_eq!(after.forms[0], before.forms[0], "the front extrusion stays put");
    let (Expr::Number(from), Expr::Number(to)) = (&after.forms[1].from, &after.forms[1].to) else { panic!("numeric extrusion ends") };
    assert!(near(*from, 370.0) && near(*to, 680.0), "the covered extrusion's ends moved together: {from}, {to}");
    // Selected, it is drawn by its own edges, at the ends it was moved to.
    h.run();
    let at = editor(&h).views.screen_of([700.0, 0.0, 680.0]).unwrap();
    let picked = crate::editor::views::PICKED;
    assert!(painted_lines(&h).iter().any(|(a, b, c)| *c == picked && near_segment(at, *a, *b) < 2.0), "the covered form is shown selected");
}

#[test]
fn a_covered_form_cannot_be_reached_by_its_hidden_edge_with_face_selection_off() {
    let mut h = covered_in_front();
    h.state_mut().select_by_face = false;
    hover_family(&mut h, [700.0, 0.0, 480.0]);
    assert!(editor(&h).views.stack.is_empty());
}

#[test]
fn a_foreground_wall_covers_a_family_part_in_the_elevation_stack() {
    let (mut h, _) = open(JAMB_AND_FLANGE, "Jamb and flange");
    let front = Which::Elevation(Side::Front);
    view(&mut h, Some(front));
    let sample = [750.0, 0.0, 700.0];
    hover_family(&mut h, sample);
    assert!(editor(&h).views.stack.is_empty());
    h.state_mut().active_family_mut().unwrap().views.kept.hide_category(Some(front), "wall", true);
    h.run();
    hover_family(&mut h, sample);
    assert_eq!(editor(&h).views.stack, [Picked::Form(1)]);
}
