//! Walls whose joins take part of their body, or all of it, through IFC and back (issue 1006): a wall so short it stands inside
//! its neighbour's corner has a body only where the neighbour stops, and comes back with its own base and height all the same.

use serde_json::json;

use crate::engine::Session;
use crate::ifc;
use crate::model::{Element, Model, Wall};

/// The walls `walls` (their points, their height, their base offset) drawn, as the model and the IFC it is saved as.
fn drawn(walls: &[([[f64; 2]; 2], f64, f64)]) -> (Model, String) {
    let mut s = Session::new();
    for (points, height, base) in walls {
        s.execute("wall", &json!({"points": points, "height": height, "base_offset": base})).unwrap();
    }
    let text = ifc::export(&s.model);
    ((*s.model).clone(), text)
}

fn walls(m: &Model) -> Vec<&Wall> {
    m.elements.values().filter_map(|e| if let Element::Wall(w) = e { Some(w) } else { None }).collect()
}

/// Draws `walls`, saves them as IFC and reads that: each comes back where it was, on the same base and as high.
fn come_back(given: &[([[f64; 2]; 2], f64, f64)]) -> String {
    let (m, text) = drawn(given);
    let back = crate::import::ifc(text.as_bytes(), "t").unwrap().model;
    let of = |m: &Model| -> Vec<_> {
        let mut all: Vec<_> = walls(m).iter().map(|w| (w.start, w.end, w.base_offset, w.height, w.type_name.clone())).collect();
        all.sort_by(|a, b| format!("{a:?}").cmp(&format!("{b:?}")));
        all
    };
    assert_eq!(of(&back), of(&m), "{given:?}");
    text
}

#[test]
fn a_short_wall_inside_a_lower_walls_corner_keeps_its_height() {
    let text = come_back(&[([[0.0, 0.0], [3000.0, 0.0]], 2400.0, 0.0), ([[0.0, 0.0], [0.0, 100.0]], 2700.0, 0.0)]);
    // Said only of the wall that lost some: the other's body is all of it.
    assert_eq!(text.matches("IFCPROPERTYSINGLEVALUE('Base',").count(), 1);
}

#[test]
fn a_stub_in_a_corner_of_lower_walls_keeps_its_height() {
    come_back(&[
        ([[0.0, 0.0], [3000.0, 0.0]], 2400.0, 0.0),
        ([[0.0, 0.0], [0.0, 3000.0]], 2400.0, 0.0),
        ([[0.0, 0.0], [40.0, 20.0]], 2700.0, 0.0),
    ]);
}

/// Its neighbour stands from higher up, so what's left of it is its lower part; and its own base is off its level.
#[test]
fn a_short_wall_cut_at_its_top_keeps_its_height_and_base_offset() {
    come_back(&[([[0.0, 0.0], [3000.0, 0.0]], 2700.0, 600.0), ([[0.0, 0.0], [0.0, 100.0]], 2700.0, 150.0)]);
}

/// With nothing left of it, its body is its own box, uncut: an empty body is no body, and other programs would lose the wall.
#[test]
fn a_wall_its_joins_leave_nothing_of_is_written_whole_and_comes_back() {
    let text = come_back(&[
        ([[0.0, 0.0], [3000.0, 0.0]], 2700.0, 0.0),
        ([[0.0, 0.0], [0.0, 100.0]], 2700.0, 0.0),
        ([[0.0, 100.0], [0.0, 3000.0]], 2400.0, 0.0),
    ]);
    assert!(!text.contains("'Brep',()"), "a representation holds at least one item");
}

/// What the file says of a wall's height only adds to its body: a base said over its body's foot leaves it where its body is.
#[test]
fn a_base_said_over_the_foot_of_a_walls_body_takes_nothing_off_it() {
    let (_, text) = drawn(&[([[0.0, 0.0], [3000.0, 0.0]], 2400.0, 0.0), ([[0.0, 0.0], [0.0, 100.0]], 2700.0, 0.0)]);
    let said = |z: &str| format!("IFCPROPERTYSINGLEVALUE('Base',$,IFCLENGTHMEASURE({z})");
    let edited = text.replace(&said("0."), &said("2500."));
    assert!(edited != text, "the short wall's base is said");
    let back = crate::import::ifc(edited.as_bytes(), "t").unwrap().model;
    assert!(walls(&back).iter().any(|w| (w.base_offset, w.height) == (2400.0, 300.0)));
}
