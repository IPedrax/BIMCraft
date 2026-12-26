//! What an orbit turns about while something is selected: `Scene::extent_of` and `Scene::orbit_pivot`.

use serde_json::{Value, json};

use crate::engine::Session;
use crate::ids::Id;
use crate::model::Element;
use crate::view3d::{Camera, Scene};

fn run(s: &mut Session, cmd: &str, p: Value) -> Value {
    match s.execute(cmd, &p) {
        Ok(v) => v,
        Err(e) => panic!("{cmd} {p}: {e}"),
    }
}

/// A room of four walls 3 m high, 8 m by 6 m, and a column standing 20 m east of it; the walls' ids and the column's.
fn room() -> (Session, Vec<Id>, Id) {
    let mut s = Session::new();
    run(&mut s, "wall", json!({"points": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]], "closed": true, "height": 3000}));
    let column = run(&mut s, "column", json!({"at": [28000, 3000]}))["id"].as_u64().unwrap();
    let walls = s.model.elements.iter().filter(|(_, e)| matches!(e, Element::Wall(_))).map(|(id, _)| *id).collect();
    (s, walls, column)
}

#[test]
fn the_extent_of_elements_is_the_box_round_what_the_scene_holds_of_them() {
    let (s, walls, column) = room();
    let scene = Scene::new(&s.model);
    let (lo, hi) = scene.extent_of(&walls).unwrap();
    // The walls' faces stand a little outside their lines.
    assert!(lo[0] < 0.0 && lo[0] > -500.0 && hi[0] > 8000.0 && hi[0] < 8500.0, "{lo:?} {hi:?}");
    assert!(lo[1] < 0.0 && hi[1] > 6000.0 && hi[1] < 6500.0, "{lo:?} {hi:?}");
    assert!(lo[2].abs() < 1e-6 && (hi[2] - 3000.0).abs() < 1e-6, "{lo:?} {hi:?}");
    // One wall alone is a part of that, and the column joins the box.
    let (one_lo, one_hi) = scene.extent_of(&walls[..1]).unwrap();
    assert!((one_hi[0] - one_lo[0]).min(one_hi[1] - one_lo[1]) < 500.0, "a wall is thin one way: {one_lo:?} {one_hi:?}");
    let (_, far) = scene.extent_of(&[walls[0], column]).unwrap();
    assert!(far[0] > 27000.0);
    // Nothing held: no box.
    assert_eq!(scene.extent_of(&[]), None);
    assert_eq!(scene.extent_of(&[999_999_999]), None);
    // An id the scene doesn't hold is passed over.
    assert_eq!(scene.extent_of(&[999_999_999, column]), scene.extent_of(&[column]));
}

#[test]
fn an_orbit_turns_about_the_middle_of_the_selection_while_that_is_in_the_picture() {
    let (s, walls, column) = room();
    let scene = Scene::new(&s.model);
    // Looking at the room, zoomed so the column 20 m off is out of the picture.
    let cam = Camera {
        azimuth: -60.0,
        elevation: 30.0,
        scale: 0.05,
        target: [4000.0, 3000.0, 1500.0],
        width: 800,
        height: 600,
        lens: None,
        oblique: None,
    };
    let pivot = scene.orbit_pivot(&cam, &walls).unwrap();
    assert!((pivot[0] - 4000.0).abs() < 1.0 && (pivot[1] - 3000.0).abs() < 1.0 && (pivot[2] - 1500.0).abs() < 1.0, "{pivot:?}");
    assert_eq!(scene.orbit_pivot(&cam, &[column]), None, "out of the picture: the orbit keeps to the point under the pointer");
    assert_eq!(scene.orbit_pivot(&cam, &[]), None);
    // Turned about that pivot, what is selected stays where it was in the picture.
    let before = cam.project(pivot);
    let turned = cam.orbit_about(40.0, 10.0, pivot);
    let after = turned.project(pivot);
    assert!((before.0 - after.0).abs() < 1e-6 && (before.1 - after.1).abs() < 1e-6, "{before:?} {after:?}");
    // In perspective a selection behind the eye is no pivot either.
    let eye = Camera::at([4000.0, 3000.0, 1500.0], [-10000.0, 3000.0, 1500.0], 35.0, 800, 600);
    assert_eq!(scene.orbit_pivot(&eye, &[column]), None);
    let facing = Camera::at([4000.0, 3000.0, 1500.0], [28000.0, 3000.0, 1500.0], 35.0, 800, 600);
    assert!(scene.orbit_pivot(&facing, &[column]).is_some());
}
