//! A family's model lines in the family editor: Rotate, Mirror and Scale of the plane one is drawn on take it along, one step
//! of the history, rather than refusing because it no longer lies on that plane.
use super::family_drag_move::{EDGE, ed, family, family_with, g, near, pick, plan_of, status};
use super::family_selection::command;
use super::family_views::editor;
use super::*;
use crate::editor::select_box::Picked;

const MODEL_LINE: &str = "fe700000-0000-4000-8000-0000000000b1";

/// The movers' family with a model line drawn on Edge (the plane at x 1000), from (1000, -400) to (1000, 400), its plan shown.
fn plan_with_model_line() -> Harness<'static, BimApp> {
    let script = family_with("").replacen(
        r#""forms": ["#,
        &format!(
            r#""model_lines": [{{"guid": "{MODEL_LINE}", "start": [1000, -400, 0], "end": [1000, 400, 0], "host": {{"plane": "{EDGE}"}}}}], "forms": ["#
        ),
        1,
    );
    let mut h = plan_of(&script);
    pick(&mut h, &[Picked::Plane(g(EDGE))]);
    h
}

/// The model line's start and end in plan.
fn ends(h: &Harness<BimApp>) -> [[f64; 2]; 2] {
    let f = family(h);
    let l = f.model_lines.iter().find(|l| l.guid == g(MODEL_LINE)).expect("the model line");
    [[l.start[0], l.start[1]], [l.end[0], l.end[1]]]
}

fn at(h: &Harness<BimApp>, want: [[f64; 2]; 2]) -> bool {
    let got = ends(h);
    got.iter().zip(&want).all(|(a, b)| near(a[0], b[0]) && near(a[1], b[1]))
}

/// A click at family point `p` (on Ref. Level) in the view shown.
fn click(h: &mut Harness<BimApp>, p: [f64; 2]) {
    let at = editor(h).views.screen_of([p[0], p[1], 0.0]).expect("a view shown");
    click_at(h, at);
}

#[test]
fn rotating_the_plane_a_model_line_is_drawn_on_turns_the_line_with_it() {
    let mut h = plan_with_model_line();
    command(&mut h, "Rotate");
    type_into(&mut h, "Angle:", "90");
    key(&mut h, Key::Enter);
    h.run();
    // A quarter turn: Edge runs east and west, and the line on it with it, as long as it was.
    let [a, b] = ends(&h);
    let y = family(&h).planes.iter().find(|p| p.guid == g(EDGE)).map(|p| p.start[1]).expect("Edge");
    assert!(near(a[1], y) && near(b[1], y), "{a:?} {b:?} on Edge at y {y} {}", status(&h));
    assert!(near(a[0] - b[0], 800.0), "{a:?} {b:?}");
    assert_eq!(editor(&h).steps(), 1, "{}", status(&h));
}

#[test]
fn mirroring_the_plane_a_model_line_is_drawn_on_mirrors_the_line_with_it() {
    let mut h = plan_with_model_line();
    command(&mut h, "Mirror - Draw Axis");
    ed(&mut h).views.modify_options.mirror_copy = false;
    // Across x 2000, clear of the planes' traces.
    click(&mut h, [2000.0, -300.0]);
    click(&mut h, [2000.0, 300.0]);
    assert!(at(&h, [[3000.0, -400.0], [3000.0, 400.0]]), "{:?} {}", ends(&h), status(&h));
    assert_eq!(editor(&h).steps(), 1, "{}", status(&h));
}

#[test]
fn scaling_the_plane_a_model_line_is_drawn_on_scales_the_line_with_it() {
    let mut h = plan_with_model_line();
    command(&mut h, "Scale");
    {
        let o = &mut ed(&mut h).views.modify_options;
        o.numerical = true;
        o.factor = "2".into();
    }
    click(&mut h, [0.0, 0.0]);
    assert!(at(&h, [[2000.0, -800.0], [2000.0, 800.0]]), "{:?} {}", ends(&h), status(&h));
    assert_eq!(editor(&h).steps(), 1, "{}", status(&h));
}
