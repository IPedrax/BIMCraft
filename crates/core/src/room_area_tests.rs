//! Room Area Computation: rooms measured at the walls' centre lines or at their finish faces, as a project setting.

use serde_json::{Value, json};

use crate::engine::Session;
use crate::model::Model;

fn run(s: &mut Session, c: &str, p: Value) -> Value {
    s.execute(c, &p).unwrap_or_else(|e| panic!("{c} {p}: {e}"))
}

/// A 4000 x 3000 box of 300 mm walls on their centre lines, with a room in it.
fn box_with_room(s: &mut Session) -> u64 {
    run(s, "wall", json!({"points": [[0, 0], [4000, 0], [4000, 3000], [0, 3000]], "closed": true, "type": "Exterior - 300mm"}));
    run(s, "room", json!({"point": [2000, 1500], "name": "TEST"}))["id"].as_u64().unwrap_or_default()
}

fn area(s: &mut Session) -> f64 {
    run(s, "elements", json!({"category": "room"}))["elements"][0]["area_m2"].as_f64().unwrap_or(f64::NAN)
}

#[test]
fn a_room_is_measured_at_the_centre_lines_or_inside_the_finish_faces() {
    let mut s = Session::new();
    box_with_room(&mut s);
    assert_eq!(run(&mut s, "room_area", json!({})), json!({"at": "centre"}), "centre unless set");
    assert_eq!(area(&mut s), 12.0);
    assert_eq!(run(&mut s, "room_area", json!({"at": "finish"})), json!({"at": "finish"}));
    assert_eq!(area(&mut s), 9.99, "(4000 - 300) x (3000 - 300)");
    assert_eq!(run(&mut s, "inspect", json!({}))["room_area"], "finish");
    // Asking without `at` changes nothing.
    assert_eq!(run(&mut s, "room_area", json!({})), json!({"at": "finish"}));
    run(&mut s, "undo", json!({}));
    assert_eq!(area(&mut s), 12.0);
    assert_eq!(run(&mut s, "inspect", json!({}))["room_area"], "centre");
}

#[test]
fn a_room_separation_line_bounds_a_room_at_the_finish_faces_too() {
    let mut s = Session::new();
    box_with_room(&mut s);
    run(&mut s, "room_separator", json!({"points": [[2000, 0], [2000, 3000]]}));
    // The box's room, its point on the line, has one half; this one the other.
    run(&mut s, "room", json!({"point": [1000, 1500]}));
    run(&mut s, "room_area", json!({"at": "finish"}));
    let rooms = run(&mut s, "elements", json!({"category": "room"}));
    let mut areas: Vec<f64> = rooms["elements"].as_array().unwrap().iter().filter_map(|e| e["area_m2"].as_f64()).collect();
    areas.sort_by(f64::total_cmp);
    // Half the box each: 1850 x 2700 between the finish faces and the separation line, which has no thickness.
    assert_eq!(areas.len(), 2);
    assert!(areas.iter().all(|a| (a - 4.995).abs() <= 0.006), "{areas:?}");
}

#[test]
fn the_setting_is_saved_and_a_file_without_it_reads_as_centre() {
    let mut s = Session::new();
    box_with_room(&mut s);
    run(&mut s, "room_area", json!({"at": "finish"}));
    let path = std::env::temp_dir().join(format!("bimcraft-test-{}-room-area.bimcraft", std::process::id()));
    run(&mut s, "save", json!({"path": path}));
    let mut t = Session::new();
    run(&mut t, "open", json!({"path": path}));
    assert_eq!(run(&mut t, "inspect", json!({}))["room_area"], "finish");
    assert_eq!(area(&mut t), 9.99);
    let _ = std::fs::remove_file(path);
    // A file from before the setting has no such field, and is read with nothing left out.
    let mut file = serde_json::to_value(&*s.model).unwrap();
    assert_eq!(file["room_area"], "finish");
    file["format"] = json!(21);
    file.as_object_mut().unwrap().remove("room_area");
    file.as_object_mut().unwrap().remove("room_area_default");
    let (m, left_out) = Model::read(&file.to_string()).unwrap();
    assert_eq!((m.room_area, m.room_area_default, left_out.len()), (crate::model::RoomArea::Centre, crate::model::WallArea::Centre, 0));
    // And a project on the default doesn't write it.
    assert!(serde_json::to_value(Model::new("t")).unwrap().get("room_area").is_none());
}

#[test]
fn the_command_names_what_there_is_when_given_what_there_isnt() {
    let mut s = Session::new();
    for bad in [json!({"at": "core"}), json!({"at": 5}), json!({"at": [0, 0]})] {
        let e = s.execute("room_area", &bad).unwrap_err();
        assert!(e.contains("centre") && e.contains("finish") && e.contains("wall"), "{bad}: {e}");
    }
    assert_eq!(s.model.room_area, crate::model::RoomArea::Centre);
}

/// The walls of the box, as `(id, length)`.
fn walls(s: &mut Session) -> Vec<(u64, f64)> {
    let list = run(s, "elements", json!({"category": "wall"}));
    list["elements"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|e| {
            let id = e["id"].as_u64()?;
            let start = e["start"].as_array()?;
            let end = e["end"].as_array()?;
            let d = ((end[0].as_f64()? - start[0].as_f64()?).powi(2) + (end[1].as_f64()? - start[1].as_f64()?).powi(2)).sqrt();
            Some((id, d))
        })
        .collect()
}

#[test]
fn by_wall_keeps_the_last_global_measure_until_a_wall_says_otherwise() {
    let mut s = Session::new();
    box_with_room(&mut s);
    run(&mut s, "room_area", json!({"at": "finish"}));
    assert_eq!(area(&mut s), 9.99, "all walls at their finish faces");
    assert_eq!(run(&mut s, "room_area", json!({"at": "wall"})), json!({"at": "wall"}));
    assert_eq!(area(&mut s), 9.99, "a wall without its own follows the last centre/finish setting");
    assert!(s.execute("room_area", &json!({"at": "wall"})).is_ok());
}

#[test]
fn a_wall_can_measure_at_its_centre_while_the_others_keep_a_setting() {
    let mut s = Session::new();
    box_with_room(&mut s);
    run(&mut s, "room_area", json!({"at": "wall"}));
    // Every wall follows the default (centre), so the box is 4000 x 3000.
    assert_eq!(area(&mut s), 12.0);
    let (long, _) = walls(&mut s).into_iter().max_by(|a, b| a.1.total_cmp(&b.1)).unwrap();
    run(&mut s, "modify", json!({"id": long, "room_area": "finish"}));
    // One 4000 mm wall at its finish face leaves 4000 x (3000 - 150).
    assert_eq!(area(&mut s), 11.4);
    // Its own value is in the element, and the row is editable only by wall.
    let wall = run(&mut s, "elements", json!({"category": "wall"}));
    let row = wall["elements"].as_array().unwrap().iter().find(|e| e["id"].as_u64() == Some(long)).unwrap();
    assert_eq!(row["room_area"], "finish");
    run(&mut s, "modify", json!({"id": long, "room_area": null}));
    assert_eq!(area(&mut s), 12.0);
}

#[test]
fn a_walls_room_measurement_is_saved_with_the_project() {
    let mut s = Session::new();
    box_with_room(&mut s);
    run(&mut s, "room_area", json!({"at": "wall"}));
    let (long, _) = walls(&mut s).into_iter().max_by(|a, b| a.1.total_cmp(&b.1)).unwrap();
    run(&mut s, "modify", json!({"id": long, "room_area": "finish"}));
    let path = std::env::temp_dir().join(format!("bimcraft-test-{}-wall-area.bimcraft", std::process::id()));
    run(&mut s, "save", json!({"path": path}));
    let mut t = Session::new();
    run(&mut t, "open", json!({"path": path}));
    assert_eq!(run(&mut t, "inspect", json!({}))["room_area"], "wall");
    assert_eq!(area(&mut t), 11.4);
    let wall = run(&mut t, "elements", json!({"category": "wall"}));
    let row = wall["elements"].as_array().unwrap().iter().find(|e| e["id"].as_u64() == Some(long)).unwrap();
    assert_eq!(row["room_area"], "finish");
    let _ = std::fs::remove_file(path);
}

#[test]
fn an_old_file_gets_the_wall_default_from_its_saved_measure() {
    let mut s = Session::new();
    box_with_room(&mut s);
    run(&mut s, "room_area", json!({"at": "finish"}));
    let mut file = serde_json::to_value(&*s.model).unwrap();
    // A file of 21: no per-wall field and no wall default, and the setting at its finish.
    file["format"] = json!(21);
    file.as_object_mut().unwrap().remove("room_area_default");
    for e in file["elements"].as_object_mut().unwrap().values_mut() {
        if let Some(o) = e.as_object_mut() {
            o.remove("room_area");
        }
    }
    let (m, left_out) = Model::read(&file.to_string()).unwrap();
    assert!(left_out.is_empty(), "{left_out:?}");
    assert_eq!((m.room_area, m.room_area_default), (crate::model::RoomArea::Finish, crate::model::WallArea::Finish));
}

#[test]
fn code_check_reports_the_project_against_the_codes_room_area() {
    let mut s = Session::new();
    box_with_room(&mut s);
    run(&mut s, "building_code", json!({"set": "it-dm-1975"}));
    let r = run(&mut s, "code_check", json!({}));
    assert_eq!(r["room_area"]["project"], "centre");
    assert_eq!(r["room_area"]["code"], "finish");
    assert_eq!(r["room_area"]["unit_boundary"], "finish");
    assert_eq!(r["room_area"]["agrees"], false);
    assert!(r["room_area"].get("walls").is_none());
    assert!(r["room_area"]["message"].as_str().is_some_and(|m| m.contains("centre") && m.contains("finish")));
    let i = run(&mut s, "inspect", json!({}));
    assert_eq!((i["room_area_code"].clone(), i["room_area_agrees"].clone()), (json!("finish"), json!(false)));
    // The code's measurement, by the command the button sends.
    run(&mut s, "room_area", json!({"at": "finish"}));
    let r = run(&mut s, "code_check", json!({}));
    assert_eq!(r["room_area"]["agrees"], true);
    // By Wall: every wall follows the last setting until one is changed.
    run(&mut s, "room_area", json!({"at": "wall"}));
    let r = run(&mut s, "code_check", json!({}));
    assert_eq!(r["room_area"]["project"], "wall");
    assert_eq!(r["room_area"]["agrees"], true);
    assert_eq!(r["room_area"]["walls"], json!({"finish": 4, "centre": 0}));
    let (long, _) = walls(&mut s).into_iter().max_by(|a, b| a.1.total_cmp(&b.1)).unwrap();
    run(&mut s, "modify", json!({"id": long, "room_area": "centre"}));
    let r = run(&mut s, "code_check", json!({}));
    assert_eq!(r["room_area"]["agrees"], false);
    assert_eq!(r["room_area"]["walls"], json!({"finish": 3, "centre": 1}));
}

/// Every room's area, smallest first.
fn areas(s: &mut Session) -> Vec<f64> {
    let rooms = run(s, "elements", json!({"category": "room"}));
    let mut list: Vec<f64> = rooms["elements"].as_array().unwrap().iter().filter_map(|e| e["area_m2"].as_f64()).collect();
    list.sort_by(f64::total_cmp);
    list
}

fn wall(s: &mut Session, points: Value, closed: bool) {
    run(s, "wall", json!({"points": points, "closed": closed, "type": "Exterior - 300mm"}));
}

fn near(got: f64, want: f64) {
    assert!((got - want).abs() <= 0.006, "{got} isn't {want}");
}

#[test]
fn a_room_cannot_lie_inside_a_wall() {
    let mut s = Session::new();
    run(&mut s, "wall", json!({"points": [[0, 0], [4000, 0]], "type": "Exterior - 300mm"}));
    for at in ["centre", "finish"] {
        run(&mut s, "room_area", json!({"at": at}));
        for point in [[2000, 0], [2000, 100]] {
            // At the faces a point in the wall is refused; at the centre lines nothing encloses it, so it is placed
            // unbounded, and taken back.
            if at == "finish" {
                let e = s.execute("room", &json!({"point": point})).unwrap_err();
                assert!(e.contains("inside wall"), "{at} {point:?}: {e}");
                assert!(areas(&mut s).is_empty(), "{at} {point:?}: no room was made");
            } else {
                let made = run(&mut s, "room", json!({"point": point}));
                assert!(made["warning"].as_str().is_some_and(|w| w.contains("isn't enclosed")), "{made}");
                assert_eq!(areas(&mut s), [0.0]);
                run(&mut s, "undo", json!({}));
            }
        }
    }
}

#[test]
fn a_room_in_the_clear_next_to_a_wall_is_still_a_room_at_the_finish_faces() {
    let mut s = Session::new();
    // The box alone: two rooms can't share it.
    let first = box_with_room(&mut s);
    run(&mut s, "delete", json!({"ids": [first]}));
    run(&mut s, "room_area", json!({"at": "finish"}));
    // In the box, 20 mm from the inner face of the south wall.
    let made = run(&mut s, "room", json!({"point": [2000, 170]}));
    near(made["area_m2"].as_f64().unwrap_or_default(), 9.99);
    // In the south wall's body, 10 mm from that face.
    assert!(s.execute("room", &json!({"point": [2000, 140]})).unwrap_err().contains("inside wall"));
}

#[test]
fn an_l_shaped_room_is_measured_inside_its_walls() {
    let mut s = Session::new();
    wall(&mut s, json!([[0, 0], [6000, 0], [6000, 2000], [2000, 2000], [2000, 5000], [0, 5000]]), true);
    run(&mut s, "room", json!({"point": [1000, 1000]}));
    near(areas(&mut s)[0], 18.0); // 6000 x 2000 + 2000 x 3000 on the centre lines
    run(&mut s, "room_area", json!({"at": "finish"}));
    // 5700 x 1700 + 1700 x 3000
    near(areas(&mut s)[0], 14.79);
}

#[test]
fn an_island_of_walls_is_taken_from_the_room_at_the_finish_faces() {
    let mut s = Session::new();
    wall(&mut s, json!([[0, 0], [6000, 0], [6000, 5000], [0, 5000]]), true);
    wall(&mut s, json!([[2500, 2000], [3500, 2000], [3500, 3000], [2500, 3000]]), true);
    run(&mut s, "room", json!({"point": [1000, 1000]}));
    near(areas(&mut s)[0], 29.0); // 6000 x 5000 less 1000 x 1000, both on centre lines
    run(&mut s, "room_area", json!({"at": "finish"}));
    // 5700 x 4700 less the island's outer faces, 1300 x 1300
    near(areas(&mut s)[0], 25.1);
    // The island is a closed loop of walls, so its clear inside (700 x 700) is a room of its own.
    assert!(
        s.execute("room", &json!({"point": [3000, 2500]})).is_ok_and(|v| v["area_m2"].as_f64().is_some_and(|a| (a - 0.49).abs() < 0.006))
    );
}

#[test]
fn four_rooms_round_a_wall_crossing_are_each_measured_at_the_finish_faces() {
    let mut s = Session::new();
    wall(&mut s, json!([[0, 0], [6000, 0], [6000, 4000], [0, 4000]]), true);
    wall(&mut s, json!([[3000, 0], [3000, 4000]]), false);
    wall(&mut s, json!([[0, 2000], [6000, 2000]]), false);
    for point in [[1500, 1000], [4500, 1000], [1500, 3000], [4500, 3000]] {
        run(&mut s, "room", json!({"point": point}));
    }
    assert_eq!(areas(&mut s), vec![6.0; 4], "3000 x 2000 on the centre lines");
    run(&mut s, "room_area", json!({"at": "finish"}));
    let got = areas(&mut s);
    assert_eq!(got.len(), 4);
    for a in got {
        near(a, 4.59); // (3000 - 300) x (2000 - 300)
    }
    // The crossing itself is wall, not a room.
    assert!(s.execute("room", &json!({"point": [3000, 2000]})).unwrap_err().contains("inside wall"));
}

#[test]
fn the_area_at_the_finish_faces_is_the_same_wherever_the_wall_is_located() {
    let finish = |location: &str, points: Value| {
        let mut s = Session::new();
        run(&mut s, "wall", json!({"points": points, "closed": true, "type": "Exterior - 300mm", "location": location}));
        run(&mut s, "room_area", json!({"at": "finish"}));
        run(&mut s, "room", json!({"point": [2000, 1500]}));
        areas(&mut s)[0]
    };
    let centre = finish("centre", json!([[0, 0], [4000, 0], [4000, 3000], [0, 3000]]));
    near(centre, 9.99);
    // The same walls, drawn clockwise (their exterior side is to the left) from their outer face: the points are 150 mm further out.
    let outer = finish("exterior-finish", json!([[-150, -150], [-150, 3150], [4150, 3150], [4150, -150]]));
    near(outer, centre);
    // And from their inner face, 150 mm further in.
    let inner = finish("interior-finish", json!([[150, 150], [150, 2850], [3850, 2850], [3850, 150]]));
    near(inner, centre);
}
