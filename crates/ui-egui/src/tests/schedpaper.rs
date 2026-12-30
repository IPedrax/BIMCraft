//! A schedule worked on where it stands on its sheet: the grips over its columns, and its Properties there.

use bimcraft_core::sheet::placing::{Columns, columns};

use super::*;

/// Eight doors in a schedule placed on sheet A101, which is open, and its viewport, selected.
fn placed() -> (Harness<'static, BimApp>, Id) {
    let mut script = BOX.to_string();
    for i in 0..8 {
        script += &format!("\ndoor {{\"at\": [{}, {}], \"mark\": \"D-{}\"}}", 1000 + (i % 4) * 1900, if i < 4 { 0 } else { 6000 }, i + 1);
    }
    script +=
        "\nschedule {\"name\": \"Doors\", \"category\": \"door\", \"fields\": [\"Mark\", \"Width\", \"Height\"], \"sort\": [\"Mark\"]}";
    script += "\nsheet {\"number\": \"A101\", \"name\": \"Doors\"}\nplace {\"sheet\": \"A101\", \"view\": \"Doors\", \"at\": [150, 150]}";
    let mut h = app(&script);
    let (sheet, viewport) = (ids(&h, "sheet")[0], ids(&h, "viewport")[0]);
    h.state_mut().open_sheet(Sheet::Paper(sheet));
    h.state_mut().selection = vec![viewport];
    h.run();
    (h, viewport)
}

fn laid(h: &Harness<BimApp>, id: Id) -> Columns {
    columns(&h.state().session.model, id).unwrap()
}

/// Seven points outside the table's edge, mm.
fn out(h: &Harness<BimApp>) -> f64 {
    7.0 / f64::from(h.state().screen(P2(1.0, 0.0)).x - h.state().screen(P2(0.0, 0.0)).x)
}

fn schedule(h: &Harness<BimApp>) -> bimcraft_core::model::Schedule {
    let m = &h.state().session.model;
    m.elements.values().find_map(|e| if let Element::Schedule(s) = e { Some(s.clone()) } else { None }).unwrap()
}

#[test]
fn a_grip_sets_a_columns_width_and_a_drag_elsewhere_moves_the_schedule() {
    let (mut h, id) = placed();
    let l = laid(&h, id);
    let from = l.out(l.edges[1], -out(&h));
    drag(&mut h, from, P2(from.0 + 12.0, from.1));
    let wide = laid(&h, id);
    assert!((wide.edges[1] - l.edges[1] - 12.0).abs() < 1.0, "{} to {}", l.edges[1], wide.edges[1]);
    assert!((wide.edges[2] - wide.edges[1] - (l.edges[2] - l.edges[1])).abs() < 0.1, "the next keeps its own");
    assert!(wide.corner.dist(l.corner) < 0.3, "its corner stays");
    let at = field(&h, id, "at");
    let middle = wide.out(wide.edges[3] / 2.0, wide.tall / 2.0);
    drag(&mut h, middle, P2(middle.0 + 30.0, middle.1));
    assert!(field(&h, id, "at")[0].as_f64().unwrap() > at[0].as_f64().unwrap() + 20.0);
    assert_eq!(schedule(&h).fields.iter().filter(|f| f.width_mm.is_some()).count(), 1);
}

#[test]
fn properties_leave_out_its_headings_and_fit_it_to_a_width() {
    let (mut h, id) = placed();
    let l = laid(&h, id);
    let check = |h: &mut Harness<BimApp>, label: &str| {
        h.get_by_role_and_label(Role::CheckBox, label).scroll_to_me();
        h.run();
        h.get_by_role_and_label(Role::CheckBox, label).click();
        h.run();
    };
    check(&mut h, "Headings on This Sheet");
    assert!(laid(&h, id).tall < l.tall - 3.0);
    check(&mut h, "Headings on This Sheet");
    assert_eq!(laid(&h, id).tall, l.tall);
    check(&mut h, "Fit to Width");
    let fitted = laid(&h, id);
    assert!((fitted.edges[3] - l.edges[3].round()).abs() < 0.2);
    // Its far edge sets the width it is fitted to, and the schedule's own widths stay.
    let from = fitted.out(fitted.edges[3], -out(&h));
    drag(&mut h, from, P2(from.0 + 20.0, from.1));
    let wide = laid(&h, id);
    assert!((wide.edges[3] - fitted.edges[3] - 20.0).abs() < 1.1, "{} to {}", fitted.edges[3], wide.edges[3]);
    assert!(schedule(&h).fields.iter().all(|f| f.width_mm.is_none()));
}
