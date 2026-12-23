//! Windows whose frames touch, read as one unit.
use crate::engine::Session;
use crate::model::Id;
use crate::schedule;
use serde_json::{Value, json};

fn run(s: &mut Session, command: &str, params: Value) -> Value {
    s.execute(command, &params).unwrap_or_else(|e| panic!("{command} {params}: {e}"))
}

/// A wall 12 m long and 3.5 m high, and window types 900 x 1500, 900 x 400 and 2700 x 400 in it.
fn wall(s: &mut Session) -> u64 {
    for (name, w, h) in [("3050", 900, 1500), ("Low", 900, 400), ("Transom", 2700, 400)] {
        run(s, "type", json!({"category": "window", "name": name, "width": w, "height": h}));
    }
    run(s, "wall", json!({"points": [[0, 0], [12000, 0]], "height": 3500}))["ids"][0].as_u64().unwrap()
}

fn window(s: &mut Session, wall: u64, ty: &str, offset: f64, sill: f64) -> u64 {
    run(s, "window", json!({"wall": wall, "type": ty, "offset": offset, "sill": sill}))["id"].as_u64().unwrap()
}

/// The unit window `id` is of.
fn unit(s: &Session, id: u64) -> Vec<u64> {
    s.model.window_unit(id).unwrap().members
}

fn read(s: &Session, id: u64, field: &str) -> f64 {
    let v = schedule::field_value_with(&s.model, id, field, &crate::rooms::Rooms::new(&s.model)).unwrap().1;
    v.as_f64().unwrap_or_else(|| panic!("{field}: {v}"))
}

fn mark(s: &Session, id: u64) -> Option<String> {
    schedule::field_text(&s.model, id, "Unit Mark").filter(|t| !t.is_empty())
}

#[test]
fn windows_whose_frames_touch_are_one_unit_whatever_the_order_they_were_drawn_in() {
    let mut s = Session::new();
    let w = wall(&mut s);
    // Drawn from the right, 20 mm of mull between.
    let c = window(&mut s, w, "3050", 3840.0, 600.0);
    let a = window(&mut s, w, "3050", 2000.0, 600.0);
    let b = window(&mut s, w, "3050", 2920.0, 600.0);
    let alone = window(&mut s, w, "3050", 8000.0, 600.0);
    for id in [a, b, c] {
        assert_eq!(unit(&s, id), [a, b, c]);
        assert_eq!((read(&s, id, "Unit Width"), read(&s, id, "Unit Height"), read(&s, id, "Unit Count")), (2740.0, 1500.0, 3.0));
        assert_eq!((read(&s, id, "Unit Head Height"), read(&s, id, "Unit Sill Height")), (2100.0, 600.0));
    }
    // One alone reads as itself, so a tag of these serves both.
    assert_eq!((read(&s, alone, "Unit Width"), read(&s, alone, "Unit Count")), (900.0, 1.0));
    // A transom over all three is of it; one moved off is not.
    let t = window(&mut s, w, "Transom", 2920.0, 2110.0);
    assert_eq!(unit(&s, a), [a, b, c]);
    run(&mut s, "modify", json!({"id": t, "offset": 2900.0}));
    assert_eq!(unit(&s, a), [a, t, b, c], "its left side in line with the first's");
    assert_eq!(read(&s, a, "Unit Height"), 1910.0);
    run(&mut s, "delete", json!({"ids": [t]}));
    run(&mut s, "modify", json!({"id": c, "offset": 3880.0}));
    assert_eq!((unit(&s, a), unit(&s, c)), (vec![a, b], vec![c]));
}

#[test]
fn a_stud_between_two_windows_or_heads_and_sills_apart_part_them() {
    let mut s = Session::new();
    let w = wall(&mut s);
    let a = window(&mut s, w, "3050", 2000.0, 600.0);
    let stud = window(&mut s, w, "3050", 2938.0, 600.0);
    assert_eq!((unit(&s, a), unit(&s, stud)), (vec![a], vec![stud]));
    // Beside each other, but neither their heads nor their sills in line.
    let b = window(&mut s, w, "3050", 6000.0, 600.0);
    let high = window(&mut s, w, "Low", 6900.0, 1200.0);
    assert_eq!((unit(&s, b), unit(&s, high)), (vec![b], vec![high]));
    run(&mut s, "modify", json!({"id": high, "sill": 1700.0}));
    assert_eq!(unit(&s, b), [b, high], "head to head");
}

#[test]
fn the_value_typed_joins_neighbours_a_post_apart_and_parts_those_that_touch() {
    let mut s = Session::new();
    let w = wall(&mut s);
    let [a, b, c, d] = [2000.0, 3100.0, 7000.0, 7900.0].map(|at| window(&mut s, w, "3050", at, 600.0));
    assert!(schedule::fields(&s.model, "window").iter().any(|(n, _)| n == "Window Unit"), "a field before any window has one");
    assert!(s.model.parameters.is_empty());
    let say = |s: &mut Session, id: u64, v: Value| run(s, "modify", json!({"id": id, "params": {"Window Unit": v}}));
    say(&mut s, a, json!("A"));
    assert_eq!(unit(&s, a), [a], "alone in saying so");
    say(&mut s, b, json!("A"));
    assert_eq!((unit(&s, a), mark(&s, b)), (vec![a, b], Some("A".into())));
    // Two that touch, both marked A too: another unit of the same mark, not one of four with the wall between.
    say(&mut s, c, json!("A"));
    assert_eq!((unit(&s, c), unit(&s, d)), (vec![c], vec![d]));
    say(&mut s, d, json!("A"));
    assert_eq!((unit(&s, a), unit(&s, c)), (vec![a, b], vec![c, d]));
    say(&mut s, d, json!("B"));
    assert_eq!(unit(&s, c), [c]);
    // Renamed, it joins as before.
    run(&mut s, "parameter", json!({"name": "Window Unit", "rename": "Mull Group"}));
    assert_eq!((unit(&s, a), mark(&s, a)), (vec![a, b], Some("A".into())));
}

#[test]
fn a_unit_with_nothing_typed_is_called_by_its_first_windows_mark() {
    let mut s = Session::new();
    let w = wall(&mut s);
    let b = window(&mut s, w, "3050", 2900.0, 600.0);
    let a = window(&mut s, w, "3050", 2000.0, 600.0);
    run(&mut s, "modify", json!({"id": a, "mark": "W7"}));
    run(&mut s, "modify", json!({"id": b, "mark": "W1"}));
    assert_eq!((mark(&s, a), mark(&s, b)), (Some("W7".into()), Some("W7".into())));
    run(&mut s, "delete", json!({"ids": [a]}));
    assert_eq!(mark(&s, b), Some("W1".into()));
}

#[test]
fn a_door_s_sidelights_and_transom_are_no_unit() {
    let mut s = Session::new();
    let w = wall(&mut s);
    run(&mut s, "type", json!({"category": "door", "name": "D", "width": 900, "height": 2100}));
    run(&mut s, "door", json!({"wall": w, "type": "D", "offset": 3000}));
    let left = window(&mut s, w, "3050", 2100.0, 600.0);
    let right = window(&mut s, w, "3050", 3900.0, 600.0);
    let over = window(&mut s, w, "Transom", 3000.0, 2100.0);
    for id in [left, right, over] {
        assert_eq!(unit(&s, id), [id]);
    }
}

#[test]
fn a_window_and_what_comes_beside_it_later_are_not_one() {
    let mut s = Session::new();
    let w = wall(&mut s);
    let a = window(&mut s, w, "3050", 2000.0, 600.0);
    let b = window(&mut s, w, "3050", 2900.0, 600.0);
    assert_eq!(unit(&s, a), [a, b]);
    let last = s.model.phases.last().unwrap().clone();
    run(&mut s, "modify", json!({"id": b, "params": {"Phase Demolished": last}}));
    assert_eq!((unit(&s, a), unit(&s, b)), (vec![a], vec![b]));
}

#[test]
fn a_projects_own_parameter_of_a_fields_name_is_what_it_reads() {
    let mut s = Session::new();
    let w = wall(&mut s);
    let a = window(&mut s, w, "3050", 2000.0, 600.0);
    run(&mut s, "parameter", json!({"name": "Unit Count", "kind": "number", "categories": ["window"]}));
    run(&mut s, "modify", json!({"id": a, "params": {"Unit Count": 12}}));
    assert_eq!(read(&s, a, "Unit Count"), 12.0);
}

#[test]
fn a_wall_of_a_hundred_windows_is_read_in_a_moment() {
    let mut s = Session::new();
    run(&mut s, "type", json!({"category": "window", "name": "S", "width": 900, "height": 900}));
    let w = run(&mut s, "wall", json!({"points": [[0, 0], [100_000, 0]], "height": 12000}))["ids"][0].as_u64().unwrap();
    for k in 0..100 {
        window(&mut s, w, "S", 1000.0 + 990.0 * f64::from(k), 0.0);
    }
    let m = &s.model;
    let ids: Vec<Id> = m.elements.iter().filter(|(_, e)| e.category() == "window").map(|(id, _)| *id).collect();
    assert_eq!(ids.len(), 100);
    let from = std::time::Instant::now();
    for _ in 0..100 {
        for id in &ids {
            assert_eq!(m.window_unit(*id).unwrap().members.len(), 1);
        }
    }
    assert!(from.elapsed().as_secs_f64() < 2.0, "{:?}", from.elapsed());
}

#[test]
fn a_units_size_says_its_windows_alike_ones_once() {
    let mut s = Session::new();
    let w = wall(&mut s);
    let a = window(&mut s, w, "3050", 2000.0, 600.0);
    let size = |s: &Session| schedule::field_text(&s.model, a, "Unit Size").unwrap();
    assert_eq!(size(&s), "900 x 1500");
    window(&mut s, w, "3050", 2900.0, 600.0);
    window(&mut s, w, "3050", 3800.0, 600.0);
    assert_eq!(size(&s), "(3) 900 x 1500");
    run(&mut s, "type", json!({"category": "window", "name": "5050", "width": 1500, "height": 1500}));
    window(&mut s, w, "5050", 5000.0, 600.0);
    assert_eq!(size(&s), "(3) 900 x 1500, 1500 x 1500");
    // In feet as a tag letters them, whatever the types are called.
    let mut s = Session::new();
    run(&mut s, "units", json!({"length": "ft-in"}));
    let w = wall(&mut s);
    run(&mut s, "type", json!({"category": "window", "name": "3050", "width": 914.4, "height": 1524}));
    let a = window(&mut s, w, "3050", 2000.0, 600.0);
    window(&mut s, w, "3050", 2914.4, 600.0);
    assert_eq!(schedule::field_text(&s.model, a, "Unit Size").as_deref(), Some("(2) 3⁰5⁰"));
}

/// Windows 3050, 3050 and 5050 joined, from 1550 to 4850 along the wall, and one alone; the project tags windows by unit.
fn joined(s: &mut Session) -> (u64, [u64; 4]) {
    let w = wall(s);
    run(s, "type", json!({"category": "window", "name": "5050", "width": 1500, "height": 1500}));
    let ids = [
        window(s, w, "3050", 2000.0, 600.0),
        window(s, w, "3050", 2900.0, 600.0),
        window(s, w, "5050", 4100.0, 600.0),
        window(s, w, "3050", 8000.0, 600.0),
    ];
    run(s, "tag_type", json!({"starters": true}));
    run(s, "tag_type", json!({"name": "Window Size", "default": true}));
    (w, ids)
}

fn tags(v: &Value) -> Vec<u64> {
    v["ids"].as_array().unwrap().iter().map(|v| v.as_u64().unwrap()).collect()
}

fn tag_at(s: &Session, id: u64) -> crate::model::Tag {
    match s.model.elements.get(id) {
        Some(crate::model::Element::Tag(t)) => t.clone(),
        e => panic!("{e:?}"),
    }
}

#[test]
fn one_tag_names_the_whole_unit_from_its_middle() {
    let mut s = Session::new();
    let (_, ids) = joined(&mut s);
    let made = tags(&run(&mut s, "tag", json!({"category": "window"})));
    assert_eq!(made.len(), 2);
    let t = tag_at(&s, made[0]);
    assert_eq!(s.model.tag_text(&t), "(2) 900 x 1500, 1500 x 1500");
    assert_eq!(s.model.tag_text(&tag_at(&s, made[1])), "900 x 1500");
    let (anchor, head) = s.model.tag_head(&t).unwrap();
    assert!((anchor.0 - 3200.0).abs() < 1e-6 && (head.0 - 3200.0).abs() < 1e-6, "{anchor:?} {head:?}");
    // Every window has its tag now, so there is nothing more to tag, nor to look at.
    let e = s.execute("tag", &json!({"category": "window"})).unwrap_err();
    assert!(e.contains("nothing to tag"), "{e}");
    let level = s.model.lookup().levels().next().unwrap();
    assert_eq!(crate::tag_spots::check(&s.model, level, false), crate::tag_spots::Checked::default());
    // On another of its windows it is a second tag of the same unit.
    let more = tags(&run(&mut s, "tag", json!({"ids": [ids[2]]})));
    assert_eq!(s.model.tag_head(&tag_at(&s, more[0])).unwrap().0, anchor);
    assert_eq!(crate::tag_spots::check(&s.model, level, false).twice, [ids[0]]);
}

#[test]
fn the_overall_size_is_the_other_tag() {
    let mut s = Session::new();
    joined(&mut s);
    let made = tags(&run(&mut s, "tag", json!({"category": "window", "type": "Window Size, Overall"})));
    let said: Vec<String> = made.iter().map(|t| s.model.tag_text(&tag_at(&s, *t))).collect();
    assert_eq!(said, ["3300 x 1500", "900 x 1500"]);
    // A tag for each window is still a tag for each.
    run(&mut s, "delete", json!({"ids": made}));
    assert_eq!(tags(&run(&mut s, "tag", json!({"category": "window", "type": "Window Tag"}))).len(), 4);
}

#[test]
fn an_elevation_tags_a_unit_once_at_its_middle() {
    let mut s = Session::new();
    joined(&mut s);
    let v = run(&mut s, "section", json!({"start": [0, -3000], "end": [12000, -3000], "depth": 6000}))["id"].as_u64().unwrap();
    let made = tags(&run(&mut s, "tag", json!({"view": v, "category": "window"})));
    assert_eq!(made.len(), 2);
    let anchor = s.model.tag_anchor(&tag_at(&s, made[0])).unwrap();
    let alone = s.model.tag_anchor(&tag_at(&s, made[1])).unwrap();
    assert!((alone.0 - anchor.0).abs() - 4800.0 < 1e-6 && (anchor.1 - 1350.0).abs() < 1e-6, "{anchor:?} {alone:?}");
}

#[test]
fn a_plan_that_tags_as_you_draw_gives_a_unit_one_tag() {
    let mut s = Session::new();
    joined(&mut s);
    let level = s.model.lookup().levels().next().unwrap();
    run(&mut s, "graphics", json!({"view": level, "tag_new": ["window"]}));
    let count = |s: &Session| s.model.elements.values().filter(|e| matches!(e, crate::model::Element::Tag(_))).count();
    assert_eq!(count(&s), 2);
    // Another joins the unit, which has its tag; one alone gets its own.
    let w = s.model.elements.iter().find(|(_, e)| e.category() == "wall").map(|(id, _)| *id).unwrap();
    window(&mut s, w, "3050", 5300.0, 600.0);
    assert_eq!(count(&s), 2);
    window(&mut s, w, "3050", 10000.0, 600.0);
    assert_eq!(count(&s), 3);
}

#[test]
fn only_windows_have_a_whole_unit() {
    let mut s = Session::new();
    let e = s.execute("tag_type", &json!({"name": "D", "of": "door", "whole_unit": true})).unwrap_err();
    assert!(e.contains("whole_unit"), "{e}");
}

#[test]
fn a_units_tag_stays_with_what_is_left_of_it() {
    let mut s = Session::new();
    let (_, ids) = joined(&mut s);
    let made = tags(&run(&mut s, "tag", json!({"category": "window"})));
    // The window it is on goes: the tag names the two that stay, from their middle.
    let guid = s.model.guid(made[0]);
    run(&mut s, "delete", json!({"ids": [ids[0]]}));
    let t = tag_at(&s, s.model.elements.id(guid).unwrap());
    assert_eq!(s.model.tag_text(&t), "900 x 1500, 1500 x 1500");
    assert!((s.model.tag_head(&t).unwrap().0.0 - 3650.0).abs() < 1e-6);
    // One pulled away has no tag: nothing was added for it, and Check Tags says so where the plan tags windows.
    run(&mut s, "modify", json!({"id": ids[2], "offset": 6000}));
    let level = s.model.lookup().levels().next().unwrap();
    assert_eq!(crate::tag_spots::check(&s.model, level, false).untagged, [ids[2]]);
}

#[test]
fn a_window_schedule_has_a_row_for_each_unit() {
    let mut s = Session::new();
    let (_, ids) = joined(&mut s);
    let r = run(
        &mut s,
        "schedule",
        json!({"name": "W", "category": "windows", "by_unit": true, "sort": ["Unit Width"],
               "fields": ["Unit Size", "Type", {"name": "Count", "total": true}, {"name": "Unit Count", "total": true},
                          {"name": "Width", "total": true}]}),
    );
    let Some(crate::model::Element::Schedule(sc)) = s.model.elements.get(r["id"].as_u64().unwrap()) else { panic!("{r}") };
    let table = schedule::table(&s.model, sc).unwrap();
    assert_eq!(
        table.rows,
        [
            [json!("900 x 1500"), json!("3050"), json!(1.0), json!(1), json!(900.0)],
            [json!("(2) 900 x 1500, 1500 x 1500"), json!("<varies>"), json!(1.0), json!(3), json!(3300.0)],
        ]
    );
    assert_eq!(table.ids, [vec![ids[3]], vec![ids[0], ids[1], ids[2]]]);
    assert_eq!(table.totals.unwrap()[2..], [json!(2.0), json!(4.0), json!(4200.0)]);
    let e = s.execute("schedule", &json!({"name": "D", "category": "doors", "by_unit": true})).unwrap_err();
    assert!(e.contains("by_unit"), "{e}");
}
