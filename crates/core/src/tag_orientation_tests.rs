//! Tags' Orientation (Revit's): Horizontal and Vertical in their view, or Model, along what they name; never upside down.
use crate::engine::Session;
use crate::model::{Element, Id, Tag};
use crate::render::{self, Prim};
use serde_json::{Value, json};

fn run(s: &mut Session, command: &str, params: Value) -> Value {
    s.execute(command, &params).unwrap_or_else(|e| panic!("{command}: {e}"))
}

fn element(s: &mut Session, id: u64) -> Value {
    let all = run(s, "elements", json!({}));
    all["elements"].as_array().unwrap().iter().find(|e| e["id"] == id).cloned().unwrap()
}

fn tag(s: &Session, id: u64) -> Tag {
    match s.model.elements.get(id) {
        Some(Element::Tag(t)) => t.clone(),
        other => panic!("{id} is no tag: {other:?}"),
    }
}

/// A wall from `a` to `b` with a door marked D-101 in its middle, and the door's id.
fn door_on(s: &mut Session, a: [f64; 2], b: [f64; 2]) -> u64 {
    let wall = run(s, "wall", json!({"points": [a, b]}))["ids"][0].as_u64().unwrap();
    let half = ((b[0] - a[0]).hypot(b[1] - a[1]) / 2.0).round();
    run(s, "door", json!({"wall": wall, "offset": half, "mark": "D-101"}))["id"].as_u64().unwrap()
}

/// The pixel box of what tag `id` draws in its level's plan, turned `angle` degrees: its width and its height.
fn drawn(s: &Session, id: u64, angle: f64) -> (f32, f32) {
    let ([x0, y0], [x1, y1]) = drawn_box(s, id, angle);
    (x1 - x0, y1 - y0)
}

/// The pixel box of what tag `id` draws in its level's plan, turned `angle` degrees, and that plan's drawing.
fn drawn_box(s: &Session, id: u64, angle: f64) -> ([f32; 2], [f32; 2]) {
    let level = s.model.levels()[0].0;
    let mut view = render::plan_fit(&s.model, level, 1200, 900, false);
    view.angle = angle;
    let d = render::draw(&s.model, level, view);
    let (mut lo, mut hi) = ([f32::MAX; 2], [f32::MIN; 2]);
    let mut grow = |(x, y): (f32, f32)| {
        lo = [lo[0].min(x), lo[1].min(y)];
        hi = [hi[0].max(x), hi[1].max(y)];
    };
    for (p, o) in d.prims.iter().zip(&d.owners) {
        if *o != Some(id as Id) {
            continue;
        }
        match p {
            Prim::Fill { rings, .. } => rings.iter().flatten().copied().for_each(&mut grow),
            Prim::Line { pts, .. } => pts.iter().copied().for_each(&mut grow),
            _ => {}
        }
    }
    assert!(lo[0] <= hi[0], "tag {id} draws nothing");
    (lo, hi)
}

#[test]
fn a_tag_is_horizontal_by_default_and_vertical_when_asked_whichever_way_its_view_turns() {
    let mut s = Session::new();
    let door = door_on(&mut s, [0.0, 0.0], [6000.0, 0.0]);
    let level = run(&mut s, "tag", json!({"ids": [door]}))["ids"][0].as_u64().unwrap();
    let upright = run(&mut s, "tag", json!({"ids": [door], "orientation": "vertical", "offset": [0, 1500]}))["ids"][0].as_u64().unwrap();
    // A file keeps no orientation for a horizontal tag: older projects read the same.
    let saved = serde_json::to_value(tag(&s, level)).unwrap();
    assert!(saved.get("orientation").is_none() && saved.get("angle").is_none(), "{saved}");
    assert_eq!(element(&mut s, level)["orientation"], "horizontal");
    assert_eq!(element(&mut s, upright)["orientation"], "vertical");
    // Its box lies along its lettering: wide when horizontal, tall when vertical.
    let (w, h) = drawn(&s, level, 0.0);
    assert!(w > h * 1.5, "horizontal: {w} x {h}");
    let (w, h) = drawn(&s, upright, 0.0);
    assert!(h > w * 1.5, "vertical: {w} x {h}");
    // Horizontal and vertical are the view's: a plan turned to true north still reads them level and upright.
    for angle in [30.0, 90.0, 200.0] {
        assert_eq!(render::tag_turn(&s.model, &tag(&s, level), angle), 0.0);
        assert_eq!(render::tag_turn(&s.model, &tag(&s, upright), angle), 90.0);
        let (w, h) = drawn(&s, level, angle);
        assert!(w > h * 1.5, "horizontal in a view turned {angle}°: {w} x {h}");
    }
}

#[test]
fn a_model_tag_lies_along_what_it_names_and_follows_it_reading_from_the_bottom_or_the_right() {
    let mut s = Session::new();
    // A wall at 45°: the door's tag lies along it.
    let door = door_on(&mut s, [0.0, 0.0], [4000.0, 4000.0]);
    let t = run(&mut s, "tag", json!({"ids": [door], "orientation": "model"}))["ids"][0].as_u64().unwrap();
    assert_eq!((element(&mut s, t)["orientation"].clone(), element(&mut s, t)["turn"].clone()), (json!("model"), json!(45.0)));
    assert!((render::tag_turn(&s.model, &tag(&s, t), 0.0) - 45.0).abs() < 1e-9);
    // Its box turns with its lettering: square-ish on the screen at 45°, neither wide nor tall.
    let (w, h) = drawn(&s, t, 0.0);
    assert!((w - h).abs() < w * 0.25, "45°: {w} x {h}");
    // The wall turned, the tag follows it; a view turned, it turns too, and stays readable.
    let wall = s.model.elements.iter().find_map(|(id, e)| matches!(e, Element::Wall(_)).then_some(*id)).unwrap();
    run(&mut s, "rotate", json!({"ids": [wall], "about": [0, 0], "angle": -45}));
    assert!(render::tag_turn(&s.model, &tag(&s, t), 0.0).abs() < 1e-6);
    assert!((render::tag_turn(&s.model, &tag(&s, t), 30.0) - 30.0).abs() < 1e-6);
    let (w, h) = drawn(&s, t, 0.0);
    assert!(w > h * 1.5, "along a wall running east: {w} x {h}");
    // Never upside down: a wall running west or south-west reads as one running east or north-east; one running south,
    // from the right, as a vertical tag does.
    for (b, turn) in [([-6000.0, 0.0], 0.0), ([-4000.0, -4000.0], 45.0), ([0.0, -6000.0], 90.0), ([4000.0, -4000.0], -45.0)] {
        let mut s = Session::new();
        let door = door_on(&mut s, [0.0, 0.0], b);
        let t = run(&mut s, "tag", json!({"ids": [door], "orientation": "model"}))["ids"][0].as_u64().unwrap();
        let got = render::tag_turn(&s.model, &tag(&s, t), 0.0);
        assert!((got - turn).abs() < 1e-6, "a wall to {b:?}: {got}");
    }
}

#[test]
fn a_model_tag_on_a_wall_a_hair_off_vertical_reads_from_the_bottom_up_and_lies_along_it() {
    // Walls leaning either way of vertical, drawn up and drawn down, by a rounding error and by half a degree.
    for lean in [0.0, 0.001, -0.001, 52.0, -52.0] {
        for (a, b) in [([0.0, 0.0], [lean, 6000.0]), ([lean, 6000.0], [0.0, 0.0])] {
            let mut s = Session::new();
            let door = door_on(&mut s, a, b);
            let t = run(&mut s, "tag", json!({"ids": [door], "orientation": "model"}))["ids"][0].as_u64().unwrap();
            let wall = f64::atan2(6000.0, lean).to_degrees();
            for view in [0.0, 180.0, 360.0] {
                let got = render::tag_turn(&s.model, &tag(&s, t), view);
                assert!((got - wall).abs() < 1e-6, "from {a:?} to {b:?}, the view turned {view}: {got}, not {wall}");
            }
        }
    }
    // Leaning more, a line reads as any slanted one does: from the left.
    let mut s = Session::new();
    let door = door_on(&mut s, [0.0, 0.0], [-210.0, 6000.0]);
    let t = run(&mut s, "tag", json!({"ids": [door], "orientation": "model"}))["ids"][0].as_u64().unwrap();
    let got = render::tag_turn(&s.model, &tag(&s, t), 0.0);
    assert!((-88.0 - got).abs() < 0.1, "{got}");
}

#[test]
fn a_model_tag_of_what_runs_no_way_reads_level_and_says_so_and_orientation_undoes() {
    let mut s = Session::new();
    // At 30° the tag lies at 30°; at 150° it would read upside down, so it lies at -30°.
    for (b, turn) in [([5196.152, 3000.0], 30.0), ([-5196.152, 3000.0], -30.0)] {
        let mut s = Session::new();
        let door = door_on(&mut s, [0.0, 0.0], b);
        let t = run(&mut s, "tag", json!({"ids": [door], "orientation": "model"}))["ids"][0].as_u64().unwrap();
        let got = render::tag_turn(&s.model, &tag(&s, t), 0.0);
        assert!((got - turn).abs() < 1e-3, "a wall to {b:?}: {got}");
    }
    let door = door_on(&mut s, [0.0, 0.0], [6000.0, 0.0]);
    // A room has no direction: its Model tag reads level, and the reply says so; a door's doesn't warn.
    let room = run(&mut s, "room", json!({"point": [3000, 3000], "name": "Hall"}))["id"].as_u64().unwrap();
    let r = run(&mut s, "tag", json!({"ids": [room, door], "orientation": "model"}));
    let warned = r["warnings"].as_array().map(|w| w.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(" ")).unwrap_or_default();
    assert!(warned.contains(&room.to_string()) && !warned.contains(&door.to_string()), "{r}");
    let on_room = r["ids"][0].as_u64().unwrap();
    assert_eq!(render::tag_turn(&s.model, &tag(&s, on_room), 0.0), 0.0);
    assert_eq!(element(&mut s, on_room)["turn"], Value::Null);
    assert!(run(&mut s, "tag", json!({"ids": [door], "orientation": "vertical"})).get("warnings").is_none());
    // `modify` changes it, and undo and redo take it back and forth.
    let t = r["ids"][1].as_u64().unwrap();
    run(&mut s, "modify", json!({"id": t, "orientation": "vertical"}));
    assert_eq!(render::tag_turn(&s.model, &tag(&s, t), 0.0), 90.0);
    run(&mut s, "undo", json!({}));
    assert_eq!(element(&mut s, t)["orientation"], "model");
    run(&mut s, "redo", json!({}));
    assert_eq!(element(&mut s, t)["orientation"], "vertical");
    // Tag All takes the orientation too.
    let more = door_on(&mut s, [0.0, 8000.0], [0.0, 14000.0]);
    let all = run(&mut s, "tag", json!({"orientation": "model"}))["ids"].clone();
    let made = all.as_array().unwrap().iter().map(|v| v.as_u64().unwrap()).find(|id| tag(&s, *id).host == s.model.guid(more)).unwrap();
    assert!((render::tag_turn(&s.model, &tag(&s, made), 0.0) - 90.0).abs() < 1e-6);
}

#[test]
fn a_turned_tag_is_picked_by_its_turned_box() {
    let mut s = Session::new();
    let door = door_on(&mut s, [0.0, 0.0], [6000.0, 0.0]);
    let t = run(&mut s, "tag", json!({"ids": [door], "orientation": "vertical", "offset": [0, 2000]}))["ids"][0].as_u64().unwrap();
    let level = s.model.levels()[0].0;
    let view = render::plan_fit(&s.model, level, 1200, 900, false);
    let d = render::draw(&s.model, level, view);
    let ([x0, y0], [x1, y1]) = drawn_box(&s, t, 0.0);
    let (cx, cy, tall) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0, y1 - y0);
    assert!(tall > (x1 - x0) * 1.5, "vertical: {x0} {y0} {x1} {y1}");
    // Up the turned box, where a level one would leave paper, it is picked; beside it, where a level one would be, it isn't.
    assert_eq!(d.pick((cx, cy - tall * 0.4), 1.0), Some(t as Id));
    assert_ne!(d.pick((cx + tall * 0.4, cy), 1.0), Some(t as Id));
}

#[test]
fn a_tags_orientation_is_checked() {
    let mut s = Session::new();
    let door = door_on(&mut s, [0.0, 0.0], [6000.0, 0.0]);
    for bad in [
        json!({"ids": [door], "orientation": "diagonal"}),
        json!({"ids": [door], "orientation": 3}),
        json!({"ids": [door], "orientation": ""}),
        json!({"ids": [door], "orientation": "model", "angle": 30}),
    ] {
        let e = s.execute("tag", &bad).unwrap_err();
        assert!(e.contains("orientation") || e.contains("angle"), "{bad}: {e}");
    }
    let t = run(&mut s, "tag", json!({"ids": [door]}))["ids"][0].as_u64().unwrap();
    let before = s.model.elements.clone();
    for bad in [json!({"id": t, "orientation": "up"}), json!({"id": t, "orientation": null}), json!({"id": t, "angle": 30})] {
        assert!(s.execute("modify", &bad).is_err(), "{bad}");
        assert_eq!(s.model.elements, before, "{bad} left the model changed");
    }
}
