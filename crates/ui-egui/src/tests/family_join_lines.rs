//! Join into Polyline in the Family Editor: symbolic lines that meet made one symbol, and the count of a family's symbols beside
//! the most it holds.
use super::family_views::editor;
use super::*;
use crate::editor::select_box::{How, Picked};

/// A rectangle of four lines, and two more in a row, the second in a colour of its own.
const TAG: &str = r#"family {"name": "Tag", "category": "annotation", "types": {"A": {}}, "symbols": [{"line": [[0, 0], [20, 0]]}, {"line": [[20, 0], [20, 10]]}, {"line": [[20, 10], [0, 10]]}, {"line": [[0, 10], [0, 0]]}, {"line": [[30, 0], [40, 0]]}, {"line": [[40, 0], [50, 0]], "color": [200, 0, 0]}]}"#;

fn open(script: &str) -> Harness<'static, BimApp> {
    let mut h = app(script);
    h.set_size(vec2(1600., 1000.));
    h.state_mut().edit_family("Tag");
    h.run();
    h
}

fn select(h: &mut Harness<BimApp>, symbols: &[usize]) {
    let taken: Vec<Picked> = symbols.iter().map(|i| Picked::Symbol(*i)).collect();
    h.state_mut().active_family_mut().unwrap().selection.apply(&taken, How::Replace);
    h.run();
}

fn press(h: &mut Harness<BimApp>, label: &str) {
    h.get_by_role_and_label(Role::Button, label).click();
    h.run();
}

/// How many points each symbol's line has.
fn points(h: &Harness<BimApp>) -> Vec<usize> {
    editor(h).draft_family().unwrap().symbols.iter().map(|y| y.line.len()).collect()
}

#[test]
fn the_lines_selected_that_meet_are_joined_in_one_step() {
    let mut h = open(TAG);
    assert!(h.query_by_label("Symbols (6 of 256)").is_some(), "counted beside the most there may be");
    let was = editor(&h).draft_family().unwrap();
    let steps = editor(&h).steps();
    select(&mut h, &[0]);
    assert!(h.query_by_label("Join into Polyline").is_none(), "one line has none to join");
    select(&mut h, &[0, 1, 5]);
    press(&mut h, "Join into Polyline");
    assert_eq!(points(&h), [3, 2, 2, 2, 2], "{}", h.state().status.text);
    assert!(!h.state().status.error);
    let now = editor(&h).draft_family().unwrap();
    assert_eq!((now.symbols[0].guid, now.symbols[1].guid), (was.symbols[0].guid, was.symbols[2].guid));
    assert_eq!(editor(&h).selection.items(), [Picked::Symbol(0), Picked::Symbol(4)], "what they are now");
    assert!(h.query_by_label("Symbols (5 of 256)").is_some());
    h.run();
    assert_eq!(editor(&h).steps(), steps + 1);
    // Lines in two colours stay two: it says so, and leaves no step.
    select(&mut h, &[3, 4]);
    press(&mut h, "Join into Polyline");
    assert!(h.state().status.error, "{}", h.state().status.text);
    h.run();
    assert_eq!((points(&h).len(), editor(&h).steps()), (5, steps + 1));
}

#[test]
fn the_headings_menu_joins_all_the_family_has() {
    let mut h = open(TAG);
    h.get_by_label("Symbols (6 of 256)").click_secondary();
    h.run();
    press(&mut h, "Join into Polyline");
    assert_eq!(points(&h), [5, 2, 2]);
    assert!(h.query_by_label("Symbols (3 of 256)").is_some(), "{}", h.state().status.text);
}
