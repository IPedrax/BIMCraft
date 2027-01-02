//! The tick boxes at a selected grid's ends in a plan and in Properties (`gridheads.rs`): each shows or hides its head in the
//! view on screen alone.

use super::*;
use bimcraft_core::graphics::{GridHeads, Look};

const GRIDS: &str = r#"grid {"name": "A", "start": [0,0], "end": [0,6000]}
grid {"name": "B", "start": [5000,0], "end": [5000,6000]}"#;

fn grids(h: &Harness<BimApp>) -> [Id; 2] {
    let all = ids(h, "grid");
    [all[0], all[1]]
}

fn heads(h: &Harness<BimApp>, view: Id, grid: Id) -> [bool; 2] {
    Look::of(&h.state().session.model, view).grid_heads(grid)
}

/// What the view keeps of the grid's own; none, it follows the view.
fn own(h: &Harness<BimApp>, view: Id, grid: Id) -> Option<GridHeads> {
    let m = &h.state().session.model;
    bimcraft_core::graphics::graphics_of(m, view)?.elements.get(&m.elements.guid(grid)?)?.heads
}

fn click_label(h: &mut Harness<BimApp>, label: &str) {
    let at = h.get_by_label(label).rect().center();
    h.hover_at(at);
    h.run();
    for pressed in [true, false] {
        h.event(Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE });
    }
    h.run();
}

#[test]
fn a_tick_box_past_each_end_of_a_grid_shows_or_hides_its_head_in_this_view() {
    let mut h = app(GRIDS);
    let [a, b] = grids(&h);
    let view = h.state().session.model.levels()[0].0;
    assert!(h.query_by_label("Head at the start of A").is_none(), "nothing selected, nothing over the plan");
    h.state_mut().selection = vec![a];
    h.run();
    assert!(h.query_by_label("Head at the start of B").is_none(), "of what is selected alone");
    click_label(&mut h, "Head at the end of A");
    assert_eq!((heads(&h, view, a), heads(&h, view, b)), ([true, false], [true, true]), "{}", h.state().status.text);
    assert_eq!(h.state().selection, [a], "the box took the click, not the plan under it");
    let second = h.state().session.model.levels()[1].0;
    assert_eq!(heads(&h, second, a), [true, true], "no other view follows");
    // The box stays at the bare end; ticked again, the grid follows the view again and keeps nothing of its own.
    click_label(&mut h, "Head at the end of A");
    assert_eq!((heads(&h, view, a), own(&h, view, a)), ([true, true], None));
    h.state_mut().run("undo", json!({}));
    h.run();
    assert_eq!(heads(&h, view, a), [true, false], "each click is one step to undo");
}

#[test]
fn a_grid_ticked_as_its_category_has_it_follows_the_category_again() {
    let mut h = app(GRIDS);
    let [a, b] = grids(&h);
    let view = h.state().session.model.levels()[0].0;
    h.state_mut().run("graphics", json!({"view": view, "categories": {"grid": {"heads": "start"}}}));
    h.state_mut().selection = vec![a];
    h.run();
    click_label(&mut h, "Head at the end of A");
    assert_eq!((own(&h, view, a), heads(&h, view, b)), (Some(GridHeads::Both), [true, false]), "its own way over its category's");
    click_label(&mut h, "Head at the end of A");
    assert_eq!((own(&h, view, a), heads(&h, view, a)), (None, [true, false]));
}

#[test]
fn properties_ticks_the_heads_of_every_grid_selected() {
    let mut h = app(GRIDS);
    let [a, b] = grids(&h);
    let view = h.state().session.model.levels()[0].0;
    h.state_mut().selection = vec![a, b];
    h.run();
    pick(&mut h, Role::CheckBox, "Head at Start");
    assert_eq!([a, b].map(|g| heads(&h, view, g)), [[false, true]; 2], "{}", h.state().status.text);
    // Nothing of it with a wall in hand.
    h.state_mut().run("wall", json!({"points": [[0, 9000], [4000, 9000]]}));
    let wall = ids(&h, "wall")[0];
    h.state_mut().selection = vec![wall];
    h.run();
    assert!(h.query_by_label("Head at Start").is_none());
}
