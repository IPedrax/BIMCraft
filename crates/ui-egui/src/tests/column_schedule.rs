//! View > Schedules > Graphical Column Schedule, and its tab: made, changed from the bar over it, and its columns picked in it.

use super::*;

const FRAME: &str = r#"grid {"name": "A", "start": [-1000, 0], "end": [7000, 0]}
grid {"name": "1", "start": [0, -1000], "end": [0, 1000]}
grid {"name": "2", "start": [6000, -1000], "end": [6000, 1000]}
structural_column {"at": [0, 0], "level": "Level 1", "height": 3000}
structural_column {"at": [6000, 0], "level": "Level 1", "height": 3000}"#;

fn made(h: &mut Harness<'static, BimApp>) -> u64 {
    press(h, "View");
    press(h, "Schedules");
    press(h, "Graphical Column Schedule");
    let id = ids(h, "columnschedule")[0];
    assert_eq!((h.state().sheet, h.state().showing_column_schedule()), (Sheet::Table(id), Some(id)));
    id
}

/// A primary click at a point on screen, holding modifier keys.
fn press_at(h: &mut Harness<'static, BimApp>, pos: Pos2, modifiers: Modifiers) {
    h.hover_at(pos);
    h.run();
    for pressed in [true, false] {
        h.event_modifiers(Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers }, modifiers);
    }
    h.run();
}

#[test]
fn it_opens_in_a_tab_is_listed_and_its_columns_are_picked_in_it() {
    let mut h = app(FRAME);
    let id = made(&mut h);
    assert_eq!(h.state().column_schedules().len(), 1, "the Project Browser lists it");
    let columns = ids(&h, "structuralcolumn");
    // The middle of a column's strip, on screen: its fill's centre in the drawing, through the view's camera.
    let d = Arc::clone(&h.state().paper.detail.as_ref().expect("it is drawn").2);
    let fill = d
        .prims
        .iter()
        .zip(&d.owners)
        .find_map(|(p, o)| match p {
            bimcraft_core::render::Prim::Fill { rings, .. } if *o == Some(columns[1]) => rings.first().cloned(),
            _ => None,
        })
        .expect("the second column has a strip");
    let n = fill.len() as f32;
    let middle = fill.iter().fold((0.0, 0.0), |a, p| (a.0 + p.0 / n, a.1 + p.1 / n));
    let density = bimcraft_core::sheet::DENSITY;
    let paper = P2(f64::from(middle.0) / density, f64::from(d.view.height) / density - f64::from(middle.1) / density);
    let canvas = &h.state().canvas;
    let (x, y) = canvas.view(id).expect("it has a camera").px(paper);
    let at = canvas.rect.min + vec2(x, y);
    click_at(&mut h, at);
    assert_eq!(h.state().selection, [columns[1]]);
    // Ctrl adds to what is selected and Shift takes away, as in any view.
    h.state_mut().selection = vec![columns[0]];
    press_at(&mut h, at, Modifiers::COMMAND);
    assert_eq!(h.state().selection, columns);
    press_at(&mut h, at, Modifiers::SHIFT);
    assert_eq!(h.state().selection, [columns[0]]);
}

#[test]
fn the_bar_changes_it_in_one_step_and_an_empty_one_says_so() {
    let mut h = app(FRAME);
    let id = made(&mut h);
    let steps = h.state().session.history().len();
    press(&mut h, "Group Like Columns");
    h.run();
    let Some(Element::ColumnSchedule(cs)) = h.state().session.model.elements.get(id) else { panic!() };
    assert!(cs.group);
    assert_eq!(h.state().session.history().len(), steps + 1, "one undo step");
    // With its columns gone it says what to do, and nothing breaks.
    let columns = ids(&h, "structuralcolumn");
    h.state_mut().run("delete", json!({"ids": columns}));
    h.run();
    assert!(h.query_by_label_contains("Group Like Columns").is_some());
    assert!(h.state().paper.detail.is_none());
}

/// Screenshots of the tab in the three looks: `SHOTS=<folder> … column_schedule_shots -- --ignored`.
#[test]
#[ignore = "needs a graphics card or Mesa, and someone to look"]
fn column_schedule_shots() {
    let folder = std::env::var("SHOTS").expect("SHOTS names a folder");
    for (look, dark, light_canvas) in [("light", false, false), ("dark", true, false), ("dark-ui-light-canvas", true, true)] {
        let mut h = app(FRAME);
        h.set_size(vec2(1500.0, 850.0));
        if dark {
            h.ctx.set_theme(egui::Theme::Dark);
        }
        h.state_mut().light_canvas = light_canvas;
        made(&mut h);
        h.state_mut().selection = vec![ids(&h, "structuralcolumn")[0]];
        h.run_steps(3);
        h.render().unwrap().save(std::path::Path::new(&folder).join(format!("columns-{look}.png"))).unwrap();
    }
}
