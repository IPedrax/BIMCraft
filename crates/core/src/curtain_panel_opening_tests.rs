//! A door or window that fills a curtain wall's panel (ТЗ-082): the panel goes, the family takes the cell's clear size, and
//! deleting the opening brings the panel back; a panel wall goes back to a panel by its own command.

use serde_json::{Value, json};

use crate::curtain::{self, Address};
use crate::engine::Session;
use crate::model::{Element, Id};

fn run(s: &mut Session, id: &str, p: Value) -> Value {
    s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"))
}

fn id_of(v: &Value) -> Id {
    // A command that makes one element says `id`; one that makes several says `ids`.
    v["id"].as_u64().or_else(|| v["ids"][0].as_u64()).unwrap_or_else(|| panic!("{v} names no element"))
}

/// A curtain wall 4000 by 6000, 2000 wide columns and 3000 high rows, on Level 1.
fn curtain() -> (Session, Id) {
    let mut s = Session::new();
    run(
        &mut s,
        "type",
        json!({"category": "wall", "name": "CW", "curtain": {"columns": {"segments": [2000]}, "rows": {"segments": [3000]}}}),
    );
    let id = id_of(&run(&mut s, "wall", json!({"points": [[0, 0], [4000, 0]], "type": "CW", "height": 6000})));
    (s, id)
}

fn panel_box(s: &Session, wall: Id, column: i64, row: i64) -> [f64; 4] {
    let w = s.model.wall(wall).unwrap_or_else(|| panic!("no wall {wall}"));
    curtain::layout(&s.model, w).openings.get(&(column, row)).copied().unwrap_or_else(|| panic!("no opening box at {column}, {row}"))
}

#[test]
fn a_door_in_a_curtain_panel_fills_its_cell_and_leaves_no_panel() {
    let (mut s, wall) = curtain();
    let clear = {
        let w = s.model.wall(wall).unwrap();
        let l = curtain::layout(&s.model, w);
        let part = l.parts.iter().find(|p| p.address == Address::Cell { column: 0, row: 0 }).expect("a panel");
        let s = l.shapes.get(part.shape as usize).unwrap();
        [
            part.centre[0] - s.size[0] / 2.0,
            part.centre[0] + s.size[0] / 2.0,
            part.centre[1] - s.size[1] / 2.0,
            part.centre[1] + s.size[1] / 2.0,
        ]
    };
    let (family, ty) = s.model.default_family("door").map(|(f, t)| (f.to_string(), t.to_string())).expect("a door family");
    let door = id_of(&run(&mut s, "door", json!({"wall": wall, "column": 0, "row": 0, "family": family, "type": ty})));
    let Some(Element::Door(o)) = s.model.elements.get(door) else { panic!("no door") };
    assert!(o.cell.is_some(), "the door fills a panel");
    let w = s.model.wall(wall).unwrap();
    let l = curtain::layout(&s.model, w);
    assert!(!l.parts.iter().any(|p| p.address == Address::Cell { column: 0, row: 0 }), "the panel is gone");
    let box_ = panel_box(&s, wall, 0, 0);
    assert!(
        (box_[0] - clear[0]).abs() < 0.1 && (box_[1] - clear[1]).abs() < 0.1,
        "the cell's clear width is kept: {box_:?} against {clear:?}"
    );
    let dims = s.model.opening_dims(&Element::Door(o.clone())).unwrap();
    assert!((dims.width - (box_[1] - box_[0])).abs() < 0.1, "the family takes the cell's width: {dims:?}");
    assert!(!s.model.opening_pieces(&Element::Door(o.clone())).is_empty(), "its family draws in the cell");
    // Deleting it gives the Glazed panel back.
    run(&mut s, "delete", json!({"ids": [door]}));
    let w = s.model.wall(wall).unwrap();
    let l = curtain::layout(&s.model, w);
    let part = l.parts.iter().find(|p| p.address == Address::Cell { column: 0, row: 0 }).expect("the panel is back");
    assert_eq!(l.shapes[part.shape as usize].type_name, curtain::GLAZED);
}

#[test]
fn a_window_in_a_panel_takes_its_family_and_sill_from_the_cell() {
    let (mut s, wall) = curtain();
    let Some((family, ty)) = s.model.default_family("window").map(|(f, t)| (f.to_string(), t.to_string())) else {
        return;
    };
    let made = id_of(&run(&mut s, "window", json!({"wall": wall, "column": 1, "row": 0, "family": family, "type": ty})));
    let Some(Element::Window(o)) = s.model.elements.get(made) else { panic!("no window") };
    let box_ = panel_box(&s, wall, 1, 0);
    assert!((o.sill - box_[2]).abs() < 0.1, "its sill is the cell's bottom: {} against {}", o.sill, box_[2]);
}

#[test]
fn a_door_in_a_panel_goes_back_to_glazed_by_restore_panel() {
    let (mut s, wall) = curtain();
    let Some((family, ty)) = s.model.default_family("door").map(|(f, t)| (f.to_string(), t.to_string())) else { return };
    let door = id_of(&run(&mut s, "door", json!({"wall": wall, "column": 0, "row": 0, "family": family, "type": ty})));
    let made = run(&mut s, "curtain_panel_restore", json!({"id": door}));
    assert_eq!(made["panel"]["row"], 0);
    assert!(s.model.elements.get(door).is_none(), "the door is gone");
    let w = s.model.wall(wall).unwrap();
    let l = curtain::layout(&s.model, w);
    let part = l.parts.iter().find(|p| p.address == Address::Cell { column: 0, row: 0 }).expect("the panel is back");
    assert_eq!(l.shapes[part.shape as usize].type_name, curtain::GLAZED);
}

#[test]
fn a_wall_in_a_panel_goes_back_to_glazed_by_restore_panel() {
    let (mut s, wall) = curtain();
    let panel = id_of(&run(&mut s, "curtain_panel_wall", json!({"wall": wall, "column": 0, "row": 0})));
    let made = run(&mut s, "curtain_panel_restore", json!({"id": panel}));
    assert_eq!(made["panel"]["column"], 0);
    assert!(s.model.elements.get(panel).is_none(), "the panel wall is gone");
    let w = s.model.wall(wall).unwrap();
    let l = curtain::layout(&s.model, w);
    let part = l.parts.iter().find(|p| p.address == Address::Cell { column: 0, row: 0 }).expect("the panel is back");
    assert_eq!(l.shapes[part.shape as usize].type_name, curtain::GLAZED);
}

#[test]
fn a_panel_opening_is_written_as_an_ifc_door_in_the_curtain_wall() {
    let (mut s, wall) = curtain();
    let Some((family, ty)) = s.model.default_family("door").map(|(f, t)| (f.to_string(), t.to_string())) else { return };
    run(&mut s, "door", json!({"wall": wall, "column": 0, "row": 0, "family": family, "type": ty}));
    let f = crate::ifc::export(&s.model);
    assert!(f.contains("IFCCURTAINWALL("), "the wall is a curtain wall");
    assert!(f.contains("IFCDOOR("), "the panel door is an IfcDoor");
    assert!(!f.contains("IFCOPENINGELEMENT("), "a panel opening leaves no wall to void");
}

#[test]
fn a_panel_opening_outside_a_curtain_wall_is_refused() {
    let mut s = Session::new();
    let wall = id_of(&run(&mut s, "wall", json!({"points": [[0, 0], [4000, 0]], "height": 3000})));
    let (family, ty) = s.model.default_family("door").map(|(f, t)| (f.to_string(), t.to_string())).expect("a door family");
    let e = s
        .execute("door", &json!({"wall": wall, "column": 0, "row": 0, "family": family, "type": ty}))
        .expect_err("a plain wall has no panel");
    assert!(e.contains("curtain"), "{e}");
}
