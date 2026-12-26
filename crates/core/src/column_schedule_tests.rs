//! The graphical column schedule, through the commands every front end drives: where a column stands by its grid lines, its stretches
//! between levels, the choices of the view, and its drawing on a sheet.

use serde_json::{Value, json};

use crate::column_schedule::layout;
use crate::engine::Session;
use crate::model::Element;
use crate::render::{Drawing, MAX_VIEW_PIXELS, MAX_VIEW_SIDE, View, png, png_within};
use crate::sheet;

fn run(s: &mut Session, id: &str, p: Value) -> Value {
    s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"))
}

/// Three levels 3 m apart, grid lines A and B running east (y 0 and 5000) and 1 and 2 running north (x 0 and 6000), and columns:
/// two stretches at A-1 and at B-2, one at A-2, and one 300 mm east and 200 mm south of B-1.
fn frame() -> (Session, Vec<u64>) {
    let mut s = Session::new();
    run(&mut s, "level", json!({"name": "Roof", "elevation": 6000}));
    for (name, a, b) in
        [("A", [-1000, 0], [7000, 0]), ("B", [-1000, 5000], [7000, 5000]), ("1", [0, -1000], [0, 6000]), ("2", [6000, -1000], [6000, 6000])]
    {
        run(&mut s, "grid", json!({"name": name, "start": a, "end": b}));
    }
    let mut ids = Vec::new();
    for (at, level, height) in [
        ([0, 0], "Level 1", 3000),
        ([0, 0], "Level 2", 3000),
        ([6000, 5000], "Level 1", 3000),
        ([6000, 5000], "Level 2", 3000),
        ([6000, 0], "Level 1", 3000),
        ([300, 4800], "Level 1", 3000),
    ] {
        let made = run(&mut s, "structural_column", json!({"at": at, "level": level, "height": height}));
        ids.push(made["id"].as_u64().or_else(|| made["ids"][0].as_u64()).unwrap());
    }
    (s, ids)
}

fn places(v: &Value) -> Vec<Vec<String>> {
    let texts = |c: &Value| c["locations"].as_array().unwrap().iter().map(|t| t.as_str().unwrap().to_string()).collect();
    v["columns"].as_array().unwrap().iter().map(texts).collect()
}

#[test]
fn columns_stand_by_their_grid_lines_in_order_with_their_stretches() {
    let (mut s, ids) = frame();
    let v = run(&mut s, "column_schedule", json!({}));
    assert_eq!(places(&v), [vec!["A-1"], vec!["A-2"], vec!["B(-200)-1(300)"], vec!["B-2"]]);
    // The stretches of one place, from the bottom up, each with its element.
    let first = &v["columns"][0]["pieces"];
    assert_eq!(first.as_array().unwrap().len(), 2);
    assert_eq!((&first[0]["base"], &first[0]["top"], &first[1]["top"]), (&json!(0.0), &json!(3000.0), &json!(6000.0)));
    assert_eq!((&first[0]["ids"], &first[1]["ids"]), (&json!([ids[0]]), &json!([ids[1]])));
    // The levels, from the bottom up.
    let levels: Vec<&str> = v["levels"].as_array().unwrap().iter().map(|l| l["name"].as_str().unwrap()).collect();
    assert_eq!(levels, ["Level 1", "Level 2", "Roof"]);
}

#[test]
fn like_columns_are_drawn_once_and_the_ones_off_the_grid_left_out_when_asked() {
    let (mut s, _) = frame();
    let v = run(&mut s, "column_schedule", json!({"group": true, "off_grid": false}));
    // A-1 and B-2 have the same stretches; the one off the grid is counted, not drawn.
    assert_eq!(places(&v), [vec!["A-1", "B-2"], vec!["A-2"]]);
    assert_eq!(v["left_out"], 1);
}

#[test]
fn it_shows_the_levels_and_kinds_asked_for_and_follows_the_model() {
    let (mut s, ids) = frame();
    let v = run(&mut s, "column_schedule", json!({"name": "Columns above", "from": "Level 2"}));
    assert_eq!(places(&v), [vec!["A-1"], vec!["B-2"]], "what ends at Level 2 isn't above it");
    let id = v["id"].as_u64().unwrap();
    // Changed, it keeps its name; `null` clears a level.
    let v = run(&mut s, "column_schedule", json!({"id": id, "from": null, "kinds": "architectural"}));
    assert_eq!((&v["name"], places(&v).len()), (&json!("Columns above"), 0));
    let v = run(&mut s, "column_schedule", json!({"id": id, "kinds": "both", "hidden_levels": ["Level 2"]}));
    assert_eq!((places(&v).len(), v["levels"].as_array().unwrap().len()), (4, 2));
    // A column deleted is gone from it with no command of its own.
    run(&mut s, "delete", json!({"ids": [ids[4]]}));
    assert_eq!(places(&run(&mut s, "column_schedule", json!({"id": id}))).len(), 3);
}

#[test]
fn a_level_deleted_leaves_the_schedule_and_undo_brings_both_back() {
    let (mut s, _) = frame();
    run(&mut s, "level", json!({"name": "Parapet", "elevation": 7000}));
    let made = run(&mut s, "column_schedule", json!({"to": "Parapet", "hidden_levels": ["Parapet"]}));
    let id = made["id"].as_u64().unwrap();
    let parapet = s.model.levels().last().unwrap().0;
    run(&mut s, "delete", json!({"ids": [parapet]}));
    let Some(Element::ColumnSchedule(cs)) = s.model.elements.get(id) else { panic!("it went with the level") };
    assert!(cs.to.is_none() && cs.hidden_levels.is_empty());
    run(&mut s, "undo", json!({}));
    let Some(Element::ColumnSchedule(cs)) = s.model.elements.get(id) else { panic!() };
    assert!(cs.to.is_some() && cs.hidden_levels.len() == 1);
}

#[test]
fn without_grid_lines_a_column_is_named_by_where_it_stands() {
    let mut s = Session::new();
    run(&mut s, "structural_column", json!({"at": [1500, 250], "level": "Level 1", "height": 3000}));
    let v = run(&mut s, "column_schedule", json!({}));
    assert_eq!(places(&v), [vec!["(1500, 250)"]]);
}

#[test]
fn two_grid_lines_on_one_line_name_the_column_by_the_one_that_reaches_it() {
    let mut s = Session::new();
    for (name, a, b) in
        [("A", [0, 0], [5000, 0]), ("H", [20000, 0], [25000, 0]), ("1", [1000, -500], [1000, 500]), ("9", [21000, -500], [21000, 500])]
    {
        run(&mut s, "grid", json!({"name": name, "start": a, "end": b}));
    }
    for x in [1000, 21000] {
        run(&mut s, "structural_column", json!({"at": [x, 0], "level": "Level 1", "height": 3000}));
    }
    assert_eq!(places(&run(&mut s, "column_schedule", json!({}))), [vec!["A-1"], vec!["H-9"]]);
}

#[test]
fn it_goes_on_a_sheet_and_draws_each_column_between_its_levels() {
    let (mut s, ids) = frame();
    let id = run(&mut s, "column_schedule", json!({"scale": 50, "per_row": 2}))["id"].as_u64().unwrap();
    let Some(Element::ColumnSchedule(cs)) = s.model.elements.get(id) else { panic!() };
    assert_eq!(layout(&s.model, cs).stacks.len(), 4);
    let d = sheet::draw_view(&s.model, id, 50.0).expect("it draws");
    // Six metres at 1:50 are 120 mm on paper, twice over: two rows of two.
    assert!(f64::from(d.view.height) > 2.0 * 120.0 * sheet::DENSITY, "{}", d.view.height);
    // Every column owns what is drawn of it, so a view can pick and highlight it.
    for c in &ids {
        assert!(d.owners.contains(&Some(*c)), "column {c} isn't drawn");
    }
    let sheet_id = run(&mut s, "sheet", json!({"number": "S1", "name": "Columns"}))["id"].as_u64().unwrap();
    let placed = run(&mut s, "place", json!({"sheet": sheet_id, "view": id}));
    assert_eq!(placed["scale"].as_f64().unwrap_or(50.0), 50.0);
    assert!(sheet::draw(&s.model, sheet_id).is_some());
}

#[test]
fn a_picture_of_it_fits_the_size_asked_and_never_takes_all_the_memory() {
    let (mut s, _) = frame();
    let id = run(&mut s, "column_schedule", json!({"scale": 50}))["id"].as_u64().unwrap();
    let size = |s: &mut Session, p: Value| {
        let mut p = p;
        p["view"] = json!(id);
        let made = run(s, "render", p);
        let png = crate::texture::unbase64(made["pngBase64"].as_str().unwrap()).unwrap();
        // The size a PNG's header says, which is the one the reply says.
        let side = |at: usize| u64::from(u32::from_be_bytes(png[at..at + 4].try_into().unwrap()));
        assert_eq!((side(16), side(20)), (made["width"].as_u64().unwrap(), made["height"].as_u64().unwrap()));
        (side(16), side(20))
    };
    let own = sheet::draw_view(&s.model, id, 50.0).unwrap().view;
    let own = (u64::from(own.width), u64::from(own.height));
    assert_eq!(size(&mut s, json!({})), own, "at 5 px a mm of paper, asked nothing");
    assert_eq!(size(&mut s, json!({"width": 9000, "height": 9000})), own, "and never made larger");
    let (w, h) = size(&mut s, json!({"width": 300, "height": 200}));
    assert!(w <= 300 && h <= 200 && (w == 300 || h == 200), "{w} × {h}");
    // At its largest scale, one column a row, it is taller than a picture may be.
    run(&mut s, "column_schedule", json!({"id": id, "scale": 1, "per_row": 1}));
    let huge = sheet::draw_view(&s.model, id, 1.0).unwrap().view;
    assert!(huge.height > MAX_VIEW_SIDE, "{huge:?}");
    let (w, h) = size(&mut s, json!({}));
    let most = u64::from(MAX_VIEW_SIDE);
    assert!(w * h <= MAX_VIEW_PIXELS && w <= most && h <= most, "{w} × {h}");
    let (w, h) = size(&mut s, json!({"width": 1400, "height": 900}));
    assert!(w <= 1400 && h <= 900, "{w} × {h}");
    // A tower's would take gigabytes: made smaller too, and refused at its own size.
    let tower = Drawing::new(View { width: 11_000, height: 440_000, ..huge });
    assert!(png(&tower).unwrap_err().contains("too large"));
    let (_, [w, h]) = png_within(&tower, Some(1400), Some(900)).unwrap();
    assert_eq!((w, h), (22, 900));
}

#[test]
fn it_is_kept_in_the_file_and_hostile_values_are_refused() {
    let (mut s, _) = frame();
    let id = run(&mut s, "column_schedule", json!({"group": true, "kinds": "both", "to": "Roof"}))["id"].as_u64().unwrap();
    let text = s.model.to_json().unwrap();
    let back = crate::model::Model::from_json(&text).unwrap();
    assert_eq!(back.elements.get(id), s.model.elements.get(id));
    for p in [
        json!({"scale": 0}),
        json!({"scale": 1e300}),
        json!({"per_row": 0}),
        json!({"per_row": 1e9}),
        json!({"kinds": "walls"}),
        json!({"from": "Nowhere"}),
        json!({"from": "Roof", "to": "Level 1"}),
        json!({"hidden_levels": "Level 1"}),
        json!({"group": "yes"}),
        json!({"id": 100000}),
        json!({"colour": "red"}),
    ] {
        assert!(s.execute("column_schedule", &p).is_err(), "{p} was taken");
    }
    assert_eq!(s.model.elements.values().filter(|e| matches!(e, Element::ColumnSchedule(_))).count(), 1);
}

/// A schedule to change, and values the command must refuse or take without breaking the model.
pub(crate) fn sweep_payloads(base: &mut Session) -> Vec<(&'static str, Value)> {
    let id = run(base, "column_schedule", json!({"kinds": "both"}))["id"].clone();
    let many: Vec<u64> = (0..1_001).collect();
    [
        json!({}),
        json!({"id": id}),
        json!({"id": id, "group": true, "per_row": 1, "scale": 1}),
        json!({"id": id, "scale": f64::NAN}),
        json!({"id": id, "scale": -5}),
        json!({"id": id, "per_row": 1.5}),
        json!({"id": id, "per_row": -1}),
        json!({"id": id, "from": 1e300}),
        json!({"id": id, "from": "Level 1", "to": "Level 1"}),
        json!({"id": id, "hidden_levels": many}),
        json!({"id": id, "hidden_levels": ["Level 1", "Level 1", 5, null]}),
        json!({"id": id, "name": "x".repeat(100_000)}),
        json!({"id": id, "kinds": 7}),
        json!({"id": id, "off_grid": "no"}),
    ]
    .into_iter()
    .map(|p| ("column_schedule", p))
    .collect()
}
