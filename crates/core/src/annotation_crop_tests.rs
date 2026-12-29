//! The annotation crop, driven through commands and read off what is drawn.

use serde_json::{Value, json};

use crate::annotation_crop::{self, AnnotationCrop};
use crate::engine::Session;
use crate::geom::P2;
use crate::ids::Id;
use crate::model::{Element, Model};
use crate::render;
use crate::sheet;

const PLAN: Id = 100_000;

fn run(s: &mut Session, id: &str, p: Value) -> Value {
    s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"))
}

fn id(v: &Value) -> Id {
    v["id"].as_u64().unwrap()
}

/// A house 8 m by 6 m at 1 : 100.
fn house() -> Session {
    let mut s = Session::new();
    run(&mut s, "wall", json!({"points": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]], "closed": true}));
    run(&mut s, "scale", json!({"view": PLAN, "scale": 100}));
    s
}

/// The elements a plan of the first level draws something of.
fn drawn(m: &Model, view: Id) -> std::collections::BTreeSet<Id> {
    render::plan(m, view, 1200, 900).owners.iter().copied().flatten().collect()
}

fn section_drawn(m: &Model, view: Id) -> std::collections::BTreeSet<Id> {
    render::section(m, view, render::section_fit(m, view, 1200, 900)).owners.iter().copied().flatten().collect()
}

fn note(s: &mut Session, view: Id, at: [f64; 2]) -> Id {
    id(&run(s, "text", json!({"view": view, "at": at, "text": "Note"})))
}

#[test]
fn a_plan_cropped_for_the_first_time_keeps_the_notes_round_it() {
    let mut s = house();
    let (near, far) = (note(&mut s, PLAN, [2000.0, -1500.0]), note(&mut s, PLAN, [2000.0, -4000.0]));
    let r = run(&mut s, "crop", json!({"view": PLAN, "region": [[-200, -200], [4000, 6200]]}));
    // 25 mm of paper at 1 : 100 is 2.5 m.
    assert_eq!(r["annotation_crop"], json!({"on": true, "left": 25.0, "bottom": 25.0, "right": 25.0, "top": 25.0}));
    let seen = drawn(&s.model, PLAN);
    assert!(seen.contains(&near) && !seen.contains(&far));
    // Off, the crop region leaves annotation alone; the model is still cut.
    run(&mut s, "annotation_crop", json!({"view": PLAN, "on": false}));
    let seen = drawn(&s.model, PLAN);
    assert!(seen.contains(&near) && seen.contains(&far));
    // On again with no margin, only what stands in the crop region.
    run(&mut s, "annotation_crop", json!({"view": PLAN, "on": true, "margin": 0}));
    assert!(!drawn(&s.model, PLAN).contains(&near));
    // One side of its own.
    let r = run(&mut s, "annotation_crop", json!({"view": PLAN, "bottom": 45}));
    assert_eq!(r["region"], json!([[-200.0, -4700.0], [4000.0, 6200.0]]));
    let seen = drawn(&s.model, PLAN);
    assert!(seen.contains(&near) && seen.contains(&far));
    // The margins are on paper: at 1 : 50 they reach half as far.
    run(&mut s, "scale", json!({"view": PLAN, "scale": 50}));
    let seen = drawn(&s.model, PLAN);
    assert!(seen.contains(&near) && !seen.contains(&far));
    // They are kept through an uncrop, and one undo takes a change back.
    run(&mut s, "crop", json!({"view": PLAN, "region": null}));
    assert!(drawn(&s.model, PLAN).contains(&far));
    run(&mut s, "crop", json!({"view": PLAN, "region": [[-200, -200], [4000, 6200]]}));
    assert_eq!(annotation_crop::of(&s.model, PLAN).unwrap().bottom, 45.0);
}

#[test]
fn the_crop_that_starts_it_says_so_and_can_leave_annotation_alone() {
    let region = json!([[-200, -200], [4000, 6200]]);
    let crop = |p: Value| {
        let mut s = house();
        let mut p = p;
        (p["view"], p["region"]) = (json!(PLAN), region.clone());
        run(&mut s, "crop", p)["annotation_crop"].clone()
    };
    assert_eq!(crop(json!({"annotation": false}))["on"], false);
    assert_eq!(crop(json!({"annotation": 10})), json!(AnnotationCrop::even(true, 10.0)));
    let mut s = house();
    for a in [json!(true), json!(-1), json!(1e9), json!("x")] {
        assert!(s.execute("crop", &json!({"view": PLAN, "region": region.clone(), "annotation": a})).is_err(), "{a}");
    }
    // A plan put on a scope box is cropped for the first time too.
    let b = id(&run(&mut s, "scope_box", json!({"min": [-200, -200], "max": [4000, 6200]})));
    run(&mut s, "modify", json!({"id": PLAN, "view_scope_box": b}));
    assert_eq!(annotation_crop::of(&s.model, PLAN), Some(AnnotationCrop::even(true, 25.0)));
}

#[test]
fn a_project_from_before_it_draws_as_it_did() {
    let mut s = house();
    let near = note(&mut s, PLAN, [2000.0, -1500.0]);
    let inside = note(&mut s, PLAN, [2000.0, 1500.0]);
    run(&mut s, "crop", json!({"view": PLAN, "region": [[-200, -200], [4000, 6200]]}));
    if let Some(slot) = s.model_mut().elements.get_mut(PLAN).and_then(annotation_crop::slot) {
        *slot = None;
    }
    let text = serde_json::to_string(&*s.model).unwrap();
    assert!(!text.contains("annotation_crop"));
    let (back, left_out) = Model::read(&text).unwrap();
    assert!(left_out.is_empty());
    let seen = drawn(&back, PLAN);
    assert!(seen.contains(&inside) && !seen.contains(&near));
    assert_eq!(annotation_crop::of(&back, PLAN), Some(AnnotationCrop::even(true, 0.0)));
    // And one set comes back from a file as it was.
    run(&mut s, "annotation_crop", json!({"view": PLAN, "margin": 12, "top": 30, "on": false}));
    let (back, left_out) = Model::read(&serde_json::to_string(&*s.model).unwrap()).unwrap();
    assert!(left_out.is_empty());
    assert_eq!(annotation_crop::of(&back, PLAN), Some(AnnotationCrop { top: 30.0, ..AnnotationCrop::even(false, 12.0) }));
}

#[test]
fn a_label_in_the_margin_shows_only_with_what_it_names() {
    let mut s = house();
    run(&mut s, "crop", json!({"view": PLAN, "region": [[-200, -200], [4000, 6200]]}));
    let window = |s: &mut Session, offset: f64| id(&run(s, "window", json!({"wall": 100_002, "offset": offset})));
    let (west, east) = (window(&mut s, 2000.0), window(&mut s, 5000.0));
    let tag = |s: &mut Session, host: Id| run(s, "tag", json!({"ids": [host], "offset": [0, -1200]}))["ids"][0].as_u64().unwrap();
    let (named, stray) = (tag(&mut s, west), tag(&mut s, east));
    let dim = |s: &mut Session, refs: [Id; 2], at: [f64; 2]| {
        id(&run(s, "dimension", json!({"refs": [{"id": refs[0]}, {"id": refs[1]}], "at": at})))
    };
    // From the west wall to the east one, its line under the house: the west wall is in the crop region.
    let across = dim(&mut s, [100_005, 100_003], [2000.0, -1500.0]);
    let seen = drawn(&s.model, PLAN);
    assert!(seen.contains(&named), "the tag under the window in the crop region");
    assert!(!seen.contains(&stray), "the tag of a window that isn't drawn");
    assert!(seen.contains(&across), "the dimension outside the wall");
}

#[test]
fn a_section_shows_all_its_notes_until_it_is_turned_on() {
    let mut s = house();
    let sec = id(&run(&mut s, "section", json!({"start": [-1000, 3000], "end": [9000, 3000]})));
    let (near, far) = (note(&mut s, sec, [3000.0, 4000.0]), note(&mut s, sec, [3000.0, 9000.0]));
    run(&mut s, "crop", json!({"view": sec, "region": [[500, -200], [6000, 3200]]}));
    let seen = section_drawn(&s.model, sec);
    assert!(seen.contains(&near) && seen.contains(&far));
    run(&mut s, "annotation_crop", json!({"view": sec, "on": true}));
    let seen = section_drawn(&s.model, sec);
    assert!(seen.contains(&near) && !seen.contains(&far));
}

#[test]
fn a_callout_has_one_of_its_own() {
    let mut s = house();
    let plan = id(&run(&mut s, "detail_view", json!({"parent": PLAN, "region": [[-500, -500], [1000, 1000]], "scale": 10})));
    // An inch or 25 mm at 1 : 10 is a quarter of a metre.
    let (near, far) = (note(&mut s, plan, [200.0, -700.0]), note(&mut s, plan, [200.0, -1500.0]));
    let seen = |s: &Session, v: Id| -> std::collections::BTreeSet<Id> {
        render::detail(&s.model, v, render::detail_fit(&s.model, v, 800, 600)).owners.iter().copied().flatten().collect()
    };
    assert!(seen(&s, plan).contains(&near) && !seen(&s, plan).contains(&far));
    let sec = id(&run(&mut s, "section", json!({"start": [-1000, 3000], "end": [9000, 3000]})));
    let cut = id(&run(&mut s, "detail_view", json!({"parent": sec, "region": [[500, -200], [2000, 1300]], "scale": 10})));
    // Its annotation is in its parent's terms.
    let (near, far) = (note(&mut s, cut, [600.0, 1400.0]), note(&mut s, cut, [600.0, 2500.0]));
    assert!(seen(&s, cut).contains(&near) && seen(&s, cut).contains(&far));
    run(&mut s, "annotation_crop", json!({"view": cut, "on": true}));
    assert!(seen(&s, cut).contains(&near) && !seen(&s, cut).contains(&far));
}

#[test]
fn a_view_on_a_sheet_stays_where_it_is_as_its_margins_change() {
    let mut s = house();
    run(&mut s, "crop", json!({"view": PLAN, "region": [[-200, -200], [4000, 6200]]}));
    let near = note(&mut s, PLAN, [2000.0, -1500.0]);
    run(&mut s, "sheet", json!({}));
    let vp = id(&run(&mut s, "place", json!({"sheet": "A101", "view": PLAN})));
    let place = |s: &Session| {
        let (v, (ox, oy)) = sheet::frame(&s.model, vp).unwrap();
        let (x, y) = v.px(P2(0.0, 0.0));
        (x + ox, y + oy)
    };
    let title = |s: &Session| sheet::title_bounds(&s.model, vp).unwrap()[1].1;
    run(&mut s, "annotation_crop", json!({"view": PLAN, "margin": 0}));
    let (at, high) = (place(&s), title(&s));
    run(&mut s, "annotation_crop", json!({"view": PLAN, "margin": 40}));
    assert_eq!(place(&s), at);
    // Its title goes under the margin: 40 mm, less the 12 the frame leaves.
    assert!((high - title(&s) - 28.0).abs() < 1e-6, "{high} {}", title(&s));
    let sheet_id = s.model.sheets()[0];
    let (_, traced) = sheet::draw_with_projection(&s.model, sheet_id, sheet::Edges::Pictured).unwrap().unwrap();
    assert!(traced.iter().any(|(_, e)| *e == near));
    // On paper of its own it takes the margins in, the model where it was from the frame's middle.
    let alone = sheet::draw_view(&s.model, PLAN, 100.0).unwrap();
    let framed = sheet::framing(&s.model, PLAN, 100.0).unwrap();
    assert_eq!((alone.view.width - framed.width, alone.view.height - framed.height), (280, 280));
}

#[test]
fn a_sheet_draws_and_makes_room_for_uneven_margins() {
    let mut s = house();
    run(&mut s, "crop", json!({"view": PLAN, "region": [[-200, -200], [4000, 6200]]}));
    let low = note(&mut s, PLAN, [2000.0, -4900.0]);
    let west = note(&mut s, PLAN, [-1200.0, 3000.0]);
    run(&mut s, "sheet", json!({}));
    let vp = id(&run(&mut s, "place", json!({"sheet": "A101", "view": PLAN})));
    run(&mut s, "annotation_crop", json!({"view": PLAN, "margin": 0}));
    let was = sheet::corners(&s.model, vp).unwrap();
    run(&mut s, "annotation_crop", json!({"view": PLAN, "bottom": 50}));
    let now = sheet::corners(&s.model, vp).unwrap();
    // Down by the 50 mm less the frame's 12 mm of room, and nowhere else.
    assert_eq!([now[0], now[1]], [was[0], was[1]]);
    assert!((was[2].1 - now[2].1 - 38.0).abs() < 1e-6 && (was[3].1 - now[3].1 - 38.0).abs() < 1e-6);
    // The other sides' margins take paper once something stands in them.
    run(&mut s, "annotation_crop", json!({"view": PLAN, "left": 20}));
    assert!((now[0].0 - sheet::corners(&s.model, vp).unwrap()[0].0 - 8.0).abs() < 1e-6);
    run(&mut s, "annotation_crop", json!({"view": PLAN, "left": 0, "right": 60, "top": 60}));
    assert_eq!(sheet::corners(&s.model, vp).unwrap(), now, "an empty margin takes no paper");
    // The note stands on the paper where the model's scale puts it, past the frame.
    let sheet_id = s.model.sheets()[0];
    let (d, traced) = sheet::draw_with_projection(&s.model, sheet_id, sheet::Edges::Pictured).unwrap().unwrap();
    assert!(traced.iter().any(|(_, e)| *e == low) && !traced.iter().any(|(_, e)| *e == west));
    let (v, (ox, oy)) = sheet::frame(&s.model, vp).unwrap();
    let (x, y) = v.px(P2(2000.0, -4900.0));
    assert!(y > v.height as f32, "past the frame");
    let png = render::png(&d).unwrap();
    let pm = tiny_skia::Pixmap::decode_png(&png).unwrap();
    let (cx, cy) = ((x + ox) as u32, (y + oy) as u32);
    let ink = (cx - 5..cx + 60).any(|x| (cy - 20..cy + 30).any(|y| pm.pixel(x, y).is_some_and(|c| c.red() < 120)));
    assert!(ink, "the note is on the sheet's picture");
    // Turned a quarter round, the room goes with it: the view's bottom is at its right.
    run(&mut s, "modify", json!({"id": vp, "angle": 90}));
    let turned = sheet::corners(&s.model, vp).unwrap();
    let Some(Element::Viewport(p)) = s.model.elements.get(vp) else { panic!() };
    let east = turned.iter().map(|q| q.0 - p.at.0).fold(f64::MIN, f64::max);
    let up = p.at.1 - was[2].1;
    assert!((east - (up + 38.0)).abs() < 1e-6, "{east} {up}");
    // A second view keeps clear of the margin.
    run(&mut s, "modify", json!({"id": vp, "angle": 0}));
    let copy = id(&run(&mut s, "duplicate_view", json!({"view": PLAN})));
    let second = id(&run(&mut s, "place", json!({"sheet": "A101", "view": copy, "scale": 200})));
    let (a, b) = (sheet::corners(&s.model, vp).unwrap(), sheet::corners(&s.model, second).unwrap());
    let apart = a[1].0 <= b[0].0 || b[1].0 <= a[0].0 || a[2].1 >= b[0].1 || b[2].1 >= a[0].1;
    assert!(apart, "{a:?} {b:?}");
}

#[test]
fn a_drag_sets_a_margin_on_paper_and_never_one_inside_the_crop_region() {
    let mut s = house();
    run(&mut s, "crop", json!({"view": PLAN, "region": [[-200, -200], [4000, 6200]]}));
    let to = |s: &Session, k: usize, p: P2| annotation_crop::dragged(&s.model, PLAN, k, p).unwrap();
    assert_eq!(to(&s, 1, P2(0.0, -3220.0)).bottom, 30.0);
    assert_eq!(to(&s, 0, P2(500.0, 0.0)).left, 0.0);
    assert_eq!(to(&s, 2, P2(1e12, 0.0)).right, annotation_crop::MAX_MARGIN);
    assert_eq!(to(&s, 3, P2(f64::NAN, f64::NAN)).check("x"), Ok(()));
}

#[test]
fn a_duplicate_takes_it_with_the_crop_region() {
    let mut s = house();
    run(&mut s, "crop", json!({"view": PLAN, "region": [[-200, -200], [4000, 6200]]}));
    run(&mut s, "annotation_crop", json!({"view": PLAN, "margin": 40}));
    let copy = id(&run(&mut s, "duplicate_view", json!({"view": PLAN, "mode": "dependent"})));
    assert_eq!(annotation_crop::of(&s.model, copy), annotation_crop::of(&s.model, PLAN));
}

#[test]
fn what_isnt_a_margin_is_refused_and_what_isnt_a_view_too() {
    let mut s = house();
    let was = s.model.elements.get(PLAN).cloned();
    for p in [
        json!({"view": PLAN, "margin": -1}),
        json!({"view": PLAN, "left": 1e300}),
        json!({"view": PLAN, "top": "x"}),
        json!({"view": PLAN, "on": 3}),
        json!({"view": PLAN, "margins": 3}),
        json!({"view": 100_002, "on": true}),
    ] {
        assert!(s.execute("annotation_crop", &p).is_err(), "{p}");
    }
    assert!(s.execute("modify", &json!({"id": PLAN, "annotation_crop": {"left": -5}})).is_err());
    assert_eq!(s.model.elements.get(PLAN).cloned(), was);
    // `modify` changes part of it, the rest as it stands though it was never set.
    let sec = id(&run(&mut s, "section", json!({"start": [-1000, 3000], "end": [9000, 3000]})));
    run(&mut s, "modify", json!({"id": sec, "annotation_crop": {"on": true}}));
    assert_eq!(annotation_crop::of(&s.model, sec), Some(AnnotationCrop::even(true, 25.0)));
    // A view that isn't cropped takes it, and says it has no effect yet.
    let r = run(&mut s, "annotation_crop", json!({"view": PLAN, "margin": 10}));
    assert!(r["region"].is_null() && r["note"].is_string());
    assert!(matches!(s.model.elements.get(PLAN), Some(Element::Level(l)) if l.annotation_crop.is_some()));
}

#[test]
fn off_a_view_takes_the_paper_its_annotation_reaches() {
    let mut s = house();
    run(&mut s, "crop", json!({"view": PLAN, "region": [[-200, -200], [4000, 6200]], "annotation": false}));
    run(&mut s, "sheet", json!({}));
    let vp = id(&run(&mut s, "place", json!({"sheet": "A101", "view": PLAN})));
    let title = |s: &Session| sheet::title_bounds(&s.model, vp).unwrap()[1].1;
    let height = |s: &Session| sheet::draw_view(&s.model, PLAN, 100.0).unwrap().view.height;
    let (was, high) = (title(&s), height(&s));
    // 40 mm of paper under the crop region, and 10 for itself, less the 12 the frame leaves.
    note(&mut s, PLAN, [2000.0, -4200.0]);
    assert!((was - title(&s) - 38.0).abs() < 1e-6, "{was} {}", title(&s));
    assert_eq!(height(&s) - high, 190);
    // One far out is left out of it: the title stays under what stands near the view.
    note(&mut s, PLAN, [2000.0, -60000.0]);
    assert!((was - title(&s) - 38.0).abs() < 1e-6, "{was} {}", title(&s));
    // A section never set is left as it was; turned off by hand, it makes the room too.
    let sec = id(&run(&mut s, "section", json!({"start": [-1000, 3000], "end": [9000, 3000]})));
    run(&mut s, "scale", json!({"view": sec, "scale": 100}));
    run(&mut s, "crop", json!({"view": sec, "region": [[500, -200], [6000, 3200]]}));
    let width = |s: &Session| sheet::draw_view(&s.model, sec, 100.0).unwrap().view.width;
    let was = width(&s);
    note(&mut s, sec, [9000.0, 1000.0]);
    assert_eq!(width(&s), was);
    run(&mut s, "annotation_crop", json!({"view": sec, "on": false}));
    // The cropped section runs 5.5 m from its new start: 35 mm past it and 10 for itself, less the frame's 12.
    assert_eq!(width(&s) - was, 165);
}

#[test]
fn it_tells_what_it_hides() {
    let mut s = house();
    let far = note(&mut s, PLAN, [2000.0, -4000.0]);
    assert!(!annotation_crop::hides(&s.model, PLAN, far), "not cropped");
    run(&mut s, "crop", json!({"view": PLAN, "region": [[-200, -200], [4000, 6200]]}));
    let near = note(&mut s, PLAN, [2000.0, -1500.0]);
    assert!(annotation_crop::hides(&s.model, PLAN, far) && !annotation_crop::hides(&s.model, PLAN, near));
    assert!(!annotation_crop::hides(&s.model, PLAN, 100_002), "a wall is no annotation");
    run(&mut s, "annotation_crop", json!({"view": PLAN, "on": false}));
    assert!(!annotation_crop::hides(&s.model, PLAN, far));
}

/// Bring to Front moves a view's detail items to another pass of its drawing: which of them its annotation crop shows stays.
#[test]
fn a_detail_item_shows_by_the_annotation_crop_whether_its_view_is_arranged_or_not() {
    let mut s = house();
    let family = json!({"name": "Block", "category": "annotation", "options": {"scale_with_view": false}, "types": {"A": {}},
        "symbols": [{"line": [[0, 0], [300, 0], [300, 300]]}]});
    run(&mut s, "family", family);
    let section = id(&run(&mut s, "section", json!({"start": [-1000, 3000], "end": [9000, 3000]})));
    run(&mut s, "crop", json!({"view": section, "region": [[1000, 0], [5000, 3000]]}));
    run(&mut s, "crop", json!({"view": PLAN, "region": [[1000, 0], [5000, 3000]]}));
    for view in [PLAN, section] {
        run(&mut s, "annotation_crop", json!({"view": view, "on": true, "margin": 10}));
        // In the crop region, in the margin below it, and past that.
        let items =
            [500.0, -500.0, -1500.0].map(|y| id(&run(&mut s, "annotation", json!({"family": "Block", "view": view, "at": [3000.0, y]}))));
        let shows = |s: &Session| {
            let seen = if view == PLAN { drawn(&s.model, view) } else { section_drawn(&s.model, view) };
            items.map(|i| seen.contains(&i))
        };
        assert_eq!(shows(&s), [true, true, false], "{view}");
        run(&mut s, "arrange", json!({"ids": [items[0]], "to": "front"}));
        assert!(crate::draw_order::arranged(&s.model, s.model.elements.iter().map(|(id, e)| (*id, e))));
        assert_eq!(shows(&s), [true, true, false], "{view}, arranged");
    }
}
