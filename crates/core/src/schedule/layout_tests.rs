//! Headings down a schedule's side: on its sheet, and what the command takes.

use serde_json::{Value, json};

use super::layout::{Layout, Side};
use crate::engine::Session;
use crate::model::{Element, Id, Schedule};
use crate::render::{Prim, Rgb};

fn run(s: &mut Session, cmd: &str, p: Value) -> Value {
    s.execute(cmd, &p).unwrap_or_else(|e| panic!("{cmd}: {e}"))
}

/// Three doors in a wall, marked A to C, in a schedule of them.
fn doors() -> (Session, Id) {
    let mut s = Session::new();
    run(&mut s, "wall", json!({"points": [[0, 0], [12000, 0]]}));
    for (i, mark) in ["A", "B", "C"].iter().enumerate() {
        run(&mut s, "door", json!({"at": [1500 + 2500 * i, 0], "mark": mark}));
    }
    let p = json!({"name": "Doors", "category": "door", "fields": ["Mark", "Width", {"name": "Count", "total": true}], "sort": ["Mark"]});
    let id = run(&mut s, "schedule", p)["id"].as_u64().unwrap();
    (s, id)
}

fn of(s: &Session, id: Id) -> Schedule {
    let Some(Element::Schedule(sc)) = s.model.elements.get(id) else { panic!("a schedule") };
    sc.clone()
}

/// The box, px, each fill of colour `(n, n, n)` takes on the schedule's sheet: left, top, right, bottom.
fn filled(s: &Session, id: Id, n: u8) -> Vec<[f32; 4]> {
    let d = crate::sheet::draw_view(&s.model, id, 1.0).unwrap();
    let mine = |p: &Prim| match p {
        Prim::Fill { rings, color } if *color == Rgb(n, n, n) => Some([rings[0][0].0, rings[0][0].1, rings[0][2].0, rings[0][2].1]),
        _ => None,
    };
    d.prims.iter().filter_map(mine).collect()
}

/// The doors' marks filled with 10, 11 and 12, the first one's count with 20, the headings with 30.
fn marked(s: &mut Session, more: Value) -> [Vec<[f32; 4]>; 5] {
    let ids: Vec<Id> = s.model.elements.iter().filter(|(_, e)| e.category() == "door").map(|(id, _)| *id).collect();
    let fill = |id: Id, field: &str, n: u8| json!({"element": id, "field": field, "background": [n, n, n]});
    let mut p = json!({"name": "Doors", "appearance": {"heading": {"background": [30, 30, 30]}},
                       "overrides": [fill(ids[0], "Mark", 10), fill(ids[1], "Mark", 11), fill(ids[2], "Mark", 12), fill(ids[0], "Count", 20)]});
    for (k, v) in more.as_object().unwrap() {
        p[k] = v.clone();
    }
    let id = run(s, "schedule", p)["id"].as_u64().unwrap();
    [10, 11, 12, 20, 30].map(|n| filled(s, id, n))
}

#[test]
fn headings_stand_down_the_left_or_the_right_with_an_element_in_each_column() {
    let (mut s, id) = doors();
    let size = |s: &Session| crate::sheet::schedule_size(&s.model, &of(s, id), None);
    let before = size(&s);
    let r = run(&mut s, "schedule", json!({"name": "Doors", "layout": {"headings": "left"}}));
    assert_eq!(r["rows"].as_array().unwrap().len(), 3, "a row for each element still, whichever way it reads");
    assert_ne!(before, size(&s));
    let [a, b, _, count, headings] = marked(&mut s, json!({}));
    let (a, b, count) = (a[0], b[0], count[0]);
    assert!(a[1] == b[1] && a[2] == b[0], "a field is a row, an element a column: {a:?} {b:?}");
    assert!(a[0] == count[0] && count[1] > a[1], "{a:?} {count:?}");
    assert!(headings.len() == 3 && headings[0][2] == a[0] && headings[0][1] == a[1], "each heading beside its row: {headings:?}");
    let [a, _, c, _, headings] = marked(&mut s, json!({"layout": {"headings": "right"}}));
    assert!(headings[0][0] > c[0][2] && c[0][0] > a[0][0], "{headings:?}");
    run(&mut s, "schedule", json!({"name": "Doors", "layout": null}));
    assert_eq!((before, of(&s, id).layout), (size(&s), Layout::default()));
    let [a, b, ..] = marked(&mut s, json!({}));
    assert!(a[0][0] == b[0][0] && a[0][3] == b[0][1], "one under the other again");
}

#[test]
fn an_elements_column_is_as_wide_as_it_is_told_and_its_texts_wrap_in_it() {
    let (mut s, id) = doors();
    run(&mut s, "schedule", json!({"name": "Doors", "layout": {"headings": "left", "column_mm": 40}}));
    let wide = |s: &Session| crate::sheet::schedule_size(&s.model, &of(s, id), None).0;
    let was = wide(&s);
    run(&mut s, "schedule", json!({"name": "Doors", "layout": {"column_mm": 50}}));
    assert_eq!(of(&s, id).layout.headings, Side::Left, "what it leaves out stays");
    assert!((wide(&s) - was - 30.0).abs() < 0.5, "10 mm for each of three doors: {was} to {}", wide(&s));
    let door = s.model.elements.iter().find(|(_, e)| e.category() == "door").map(|(id, _)| *id).unwrap();
    run(&mut s, "modify", json!({"id": door, "mark": "a door with a long mark"}));
    let [a, b, ..] = marked(&mut s, json!({"layout": {"column_mm": 15}, "appearance": {"wrap": true}}));
    let plain = run(&mut s, "schedule", json!({"name": "Doors", "appearance": null}));
    assert!(plain["rows"][0][0].is_string());
    let [c, ..] = marked(&mut s, json!({"appearance": {"wrap": false}}));
    assert!(a[0][3] - a[0][1] > 1.5 * (c[0][3] - c[0][1]), "the mark's row is as tall as its lines: {a:?} {c:?}");
    assert!((b[0][2] - b[0][0] - 75.0).abs() < 0.01, "{b:?}");
    for (p, why) in [
        (json!({"headings": "top", "column_mm": 20}), "width_mm"),
        (json!({"headings": "left", "column_mm": 0}), "2000"),
        (json!({"headings": "under"}), "layout"),
        (json!({"side": "left"}), "layout"),
    ] {
        let e = s.execute("schedule", &json!({"name": "Doors", "layout": p})).unwrap_err();
        assert!(e.contains(why), "{e}");
    }
    run(&mut s, "schedule", json!({"name": "Doors", "layout": {"headings": "top"}}));
    assert_eq!(of(&s, id).layout, Layout::default());
}

#[test]
fn it_stands_whole_and_a_viewport_that_splits_it_says_so() {
    let (mut s, id) = doors();
    let sheet = run(&mut s, "sheet", json!({"number": "A-1", "name": "Doors"}))["id"].clone();
    run(&mut s, "place", json!({"sheet": sheet, "view": id, "at": [200, 200], "split": {"blocks": 2}}));
    let e = s.execute("schedule", &json!({"name": "Doors", "layout": {"headings": "left"}})).unwrap_err();
    assert!(e.contains("split"), "{e}");
}

#[test]
fn groups_totals_and_headings_over_headings_are_laid_out_sideways_too() {
    let (mut s, id) = doors();
    let p = json!({"name": "Doors", "layout": {"headings": "left"},
                   "fields": ["Type", {"name": "Mark", "over": "Opening of the wall"}, {"name": "Width", "over": "Opening of the wall"}, {"name": "Count", "total": true}],
                   "sort": [{"field": "Type", "header": true, "footer": true, "blank": true}, "Mark"],
                   "title_lines": ["Issued"],
                   "overrides": [{"field": "Mark", "background": [40, 40, 40]}]});
    run(&mut s, "schedule", p);
    let mark = filled(&s, id, 40);
    assert!(mark.len() >= 3 && mark.iter().all(|m| m[1] == mark[0][1]), "{mark:?}");
    // The heading over two others stands outside them, and makes the headings wider.
    let from = |s: &Session| filled(s, id, 40)[0][0];
    let was = from(&s);
    run(&mut s, "schedule", json!({"name": "Doors", "fields": ["Type", "Mark", "Width", {"name": "Count", "total": true}]}));
    assert!(from(&s) < was - 10.0);
    // It draws at either side, with and without its title, whatever its lines.
    for side in ["left", "right"] {
        for title in [true, false] {
            let p =
                json!({"name": "Doors", "layout": {"headings": side}, "appearance": {"title_visible": title, "stripe": [240, 240, 240]}});
            run(&mut s, "schedule", p);
            let d = crate::sheet::draw_view(&s.model, id, 1.0).unwrap();
            let all = d.prims.iter().all(|p| match p {
                Prim::Line { pts, .. } => pts.iter().all(|p| p.0.is_finite() && p.1.is_finite()),
                _ => true,
            });
            assert!(all && d.prims.len() > 20);
        }
    }
}
