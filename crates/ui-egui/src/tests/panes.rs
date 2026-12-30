//! Views side by side: each keeps what it was drawn with, so only the active one costs a frame anything (`panes.rs`).

use super::*;
use bimcraft_core::render::Drawing;

/// A box with three sections, its plans and its 3D view, tiled with Level 1's plan active: the plan, the other, the sections.
fn tiled() -> (Harness<'static, BimApp>, Sheet, Sheet, Vec<Sheet>) {
    let section = |y: i32| format!("section {{\"start\": [-1000, {y}], \"end\": [9000, {y}]}}");
    let mut h = app(&format!("{BOX}\n{}\n{}\n{}", section(1500), section(3000), section(4500)));
    let levels: Vec<Id> = h.state().session.model.levels().iter().map(|(id, _)| *id).collect();
    let (one, two) = (Sheet::Plan(levels[0]), Sheet::Plan(levels[1]));
    let sections: Vec<Sheet> = ids(&h, "section").into_iter().map(Sheet::Section).collect();
    for sheet in sections.iter().copied().chain([two, Sheet::View3D, one]) {
        h.state_mut().open_sheet(sheet);
        h.run();
    }
    h.state_mut().tile_views();
    h.run();
    h.run();
    assert_eq!(h.state().arrange, crate::dock::Arrange::Tile);
    (h, one, two, sections)
}

/// How many times each section beside the active view had its picture drawn.
fn pictures(h: &Harness<BimApp>, sections: &[Sheet]) -> Vec<usize> {
    sections.iter().map(|s| h.state().panes.get(s).expect("what the section keeps").cut.pictures).collect()
}

fn plan(h: &Harness<BimApp>, sheet: Sheet) -> Arc<Drawing> {
    h.state().panes.get(&sheet).expect("what the plan keeps").plan.shown_drawing().expect("its drawing")
}

fn wheel(h: &mut Harness<BimApp>, at: Pos2) {
    h.hover_at(at);
    h.event(Event::MouseWheel {
        unit: MouseWheelUnit::Point,
        delta: vec2(0.0, 50.0),
        phase: TouchPhase::Move,
        modifiers: Modifiers::NONE,
        source: egui::MouseWheelSource::Unknown,
    });
    h.run();
}

#[test]
fn a_zoom_in_a_tile_draws_none_of_the_views_beside_it() {
    let (mut h, one, two, sections) = tiled();
    let Sheet::Plan(level) = one else { panic!("a plan") };
    let drawn = pictures(&h, &sections);
    for _ in 0..5 {
        h.step();
    }
    assert_eq!(pictures(&h, &sections), drawn, "a section stands, whatever stands beside it");
    let (beside, scale) = (plan(&h, two), h.state().canvas.view(level).unwrap().scale);
    let at = h.state().view_rect.center();
    for _ in 0..5 {
        wheel(&mut h, at);
    }
    assert!(h.state().canvas.view(level).unwrap().scale > scale * 1.5, "the active plan zoomed");
    assert_eq!(pictures(&h, &sections), drawn, "the sections' pictures stand");
    assert!(Arc::ptr_eq(&beside, &plan(&h, two)), "and the other plan's drawing");
}

#[test]
fn a_view_clicked_becomes_active_with_the_picture_it_had_and_the_one_left_keeps_its_own() {
    let (mut h, one, _, sections) = tiled();
    let drawn = pictures(&h, &sections)[1];
    let left = h.state().canvas.drawing.shown_drawing().expect("the active plan's drawing");
    let (_, cell) = h.state().placements.iter().copied().find(|(s, _)| *s == sections[1]).expect("its cell");
    click_at(&mut h, cell.center());
    assert_eq!(h.state().sheet, sections[1]);
    assert_eq!(h.state().cut.pictures, drawn, "its picture came with it");
    assert!(Arc::ptr_eq(&left, &plan(&h, one)), "the plan left is as it was");
    assert!(!h.state().panes.contains_key(&sections[1]), "what is active is in the window's own fields");
    // It answers the hand now.
    let Sheet::Section(id) = sections[1] else { panic!("a section") };
    let scale = h.state().canvas.view(id).unwrap().scale;
    wheel(&mut h, cell.center());
    assert!(h.state().canvas.view(id).unwrap().scale > scale);
    assert!(h.state().cut.pictures > drawn, "and is drawn for its zoom");
}

#[test]
fn an_edit_brings_every_view_on_screen_up_to_date_once() {
    let (mut h, _, two, sections) = tiled();
    let (before, drawn) = (plan(&h, two), pictures(&h, &sections));
    let walls = ids(&h, "wall").len();
    h.state_mut().run("wall", json!({"points": [[2000, 1000], [2000, 5000]]}));
    assert_eq!(ids(&h, "wall").len(), walls + 1, "the wall was made");
    h.run();
    h.run();
    assert_eq!(pictures(&h, &sections), drawn.iter().map(|n| n + 1).collect::<Vec<_>>());
    assert!(!Arc::ptr_eq(&before, &plan(&h, two)));
}

#[test]
fn views_off_the_screen_keep_nothing() {
    let (mut h, _, _, sections) = tiled();
    assert_eq!(h.state().panes.len(), 5, "every view but the active one");
    h.state_mut().close_view(sections[0]);
    h.run();
    assert!(!h.state().panes.contains_key(&sections[0]));
    h.state_mut().dock_all_views();
    h.run();
    assert!(h.state().panes.is_empty(), "one view on screen, and nothing beside it");
}
