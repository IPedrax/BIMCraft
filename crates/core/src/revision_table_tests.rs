//! What a sheet says of its revisions: the revision schedule, on as many sheets as want it, the table in a title block, and
//! numbering by sheet. Driven through commands; the title block read by its marks.

use serde_json::{Value, json};

use crate::engine::Session;
use crate::family::annotation::PaperMark;
use crate::family::title_block::{SHEET_HEIGHT, SHEET_WIDTH, values_on};
use crate::geom::P2;
use crate::model::Id;
use crate::revision_tests::{cloud, id_of, read, refused, revision, run, sheets};

/// Three revisions, `a` on A1 and A2, `b` on A2, `c` on A1.
fn three() -> (Session, Id, [Id; 3]) {
    let (mut s, level) = sheets();
    let [a, b, c] = ["a", "b", "c"].map(|d| revision(&mut s, d));
    cloud(&mut s, json!(level), 0.0, 0.0, json!({"revision": a}));
    cloud(&mut s, json!("A2"), 50.0, 50.0, json!({"revision": a}));
    cloud(&mut s, json!("A2"), 90.0, 50.0, json!({"revision": b}));
    cloud(&mut s, json!(level), 3000.0, 0.0, json!({"revision": c}));
    (s, level, [a, b, c])
}

fn rows(s: &mut Session, p: Value) -> Value {
    run(s, "schedule", p)["rows"].clone()
}

#[test]
fn a_schedule_lists_the_projects_revisions_in_order_and_each_sheets_own() {
    let (mut s, _, [a, b, _]) = three();
    run(&mut s, "revision", json!({"id": b, "date": "1/2/26", "issued_to": "Owner"}));
    let r = run(&mut s, "schedule", json!({"category": "revisions"}));
    assert_eq!(r["name"], "Revision Schedule");
    assert_eq!(r["columns"], json!(["Number", "Date", "Description"]));
    assert_eq!(r["rows"], json!([["1", null, "a"], ["2", "1/2/26", "b"], ["3", null, "c"]]));
    // A row picks its revision's clouds, those of the sheet when it is read there.
    assert_eq!(r["elements"][0].as_array().map(Vec::len), Some(2));
    let on = run(&mut s, "schedule", json!({"category": "revisions", "sheet": "A2"}));
    assert_eq!(on["rows"], json!([["1", null, "a"], ["2", "1/2/26", "b"]]));
    assert_eq!(on["elements"][0].as_array().map(Vec::len), Some(1));
    // Moved in the list, moved in the table.
    run(&mut s, "revision_move", json!({"id": a, "to": 3}));
    assert_eq!(
        rows(&mut s, json!({"category": "revision", "fields": ["Description", "Sequence", "Issued To", "Issued"]})),
        json!([["b", 1.0, "Owner", false], ["c", 2.0, null, false], ["a", 3.0, null, false]])
    );
    let filters = json!([{"field": "Issued To", "op": "has-value"}]);
    assert_eq!(rows(&mut s, json!({"category": "revision", "fields": ["Description"], "filters": filters})), json!([["b"]]));
}

#[test]
fn a_revision_schedule_goes_on_every_sheet_once_and_is_as_tall_as_its_revisions() {
    let (mut s, _, _) = three();
    run(&mut s, "sheet", json!({"number": "A3", "name": "A3"}));
    let [one, two, none] =
        ["A1", "A2", "A3"].map(|n| id_of(&run(&mut s, "place", json!({"sheet": n, "view": "Revision Schedule", "at": [300, 200]}))));
    let e = refused(&mut s, "place", json!({"sheet": "A2", "view": "Revision Schedule"}));
    assert!(e.contains("A2 already"), "{e}");
    let tall = |s: &Session, id: Id| {
        let c = crate::sheet::corners(&s.model, id).expect("on a sheet");
        c[0].1 - c[3].1
    };
    assert_eq!(tall(&s, one), tall(&s, two), "two revisions each");
    assert!(tall(&s, none) < tall(&s, one), "none on A3");
    // Any other schedule goes on many too, the same on each.
    let walls = ["A1", "A2"].map(|n| id_of(&run(&mut s, "place", json!({"sheet": n, "view": "Wall Schedule"}))));
    assert_eq!(tall(&s, walls[0]), tall(&s, walls[1]));
    // Saved and read, and each sheet draws.
    let m = read(&s.model);
    m.check().expect("sound");
    for n in ["A1", "A2", "A3"] {
        assert!(crate::sheet::draw(&m, m.sheet_numbered(n).expect("a sheet")).is_some(), "{n}");
    }
}

/// A title block family `Office` whose table stands at (100, 20), with `more` keys of its own.
fn office(s: &mut Session, more: Value) {
    let mut table = json!({"at": ["Sheet Width - 100", 20], "row": 6, "height": 2.5, "up": true, "columns": [
        {"say": "number", "width": 10, "heading": "REV"}, {"say": "description", "width": 30}, {"say": "date", "width": 20}]});
    for (k, v) in more.as_object().into_iter().flatten() {
        table[k] = v.clone();
    }
    run(
        s,
        "family",
        json!({"name": "Office", "category": "title_block", "types": {"A3": {}},
        "parameters": [{"name": SHEET_WIDTH, "kind": "length", "value": 420}, {"name": SHEET_HEIGHT, "kind": "length", "value": 297}],
        "symbols": [{"revisions": table}]}),
    );
    for n in ["A1", "A2"] {
        let id = s.model.sheet_numbered(n).expect("a sheet");
        run(s, "title_block", json!({"sheet": id, "type": "Office: A3"}));
    }
}

/// The words of `sheet`'s title block with where each stands, and its rules' box.
fn drawn(s: &Session, sheet: &str) -> (Vec<(String, P2)>, [P2; 2]) {
    let m = &s.model;
    let (_, a) = m.title_block_on(m.sheet_numbered(sheet).expect("a sheet")).expect("a title block");
    let f = &m.families[&a.family];
    let mut words = Vec::new();
    let mut b = [P2(f64::INFINITY, f64::INFINITY), P2(f64::NEG_INFINITY, f64::NEG_INFINITY)];
    for mark in crate::family::annotation::marks(f, &values_on(m, a, f).expect("values")).expect("marks") {
        match mark {
            PaperMark::Label { text, at, .. } => words.push((text, at)),
            PaperMark::Line { pts, .. } => {
                for p in pts {
                    b = [P2(b[0].0.min(p.0), b[0].1.min(p.1)), P2(b[1].0.max(p.0), b[1].1.max(p.1))];
                }
            }
            _ => {}
        }
    }
    (words, b)
}

fn high(words: &[(String, P2)], text: &str) -> f64 {
    words.iter().find(|(t, _)| t == text).unwrap_or_else(|| panic!("{text} in {words:?}")).1.1
}

#[test]
fn a_title_blocks_table_lists_its_sheets_revisions_and_grows_from_its_corner() {
    let (mut s, _, _) = three();
    office(&mut s, json!({}));
    let (words, b) = drawn(&s, "A2");
    assert_eq!(b, [P2(320.0, 20.0), P2(380.0, 38.0)], "a row of headings and two of revisions, up from its corner");
    assert_eq!((high(&words, "REV"), high(&words, "a"), high(&words, "b")), (23.0, 29.0, 35.0), "the latest on top");
    assert!(!words.iter().any(|(t, _)| t == "c"), "{words:?}");
    // One more revision there: the corner stays.
    let d = revision(&mut s, "d");
    run(&mut s, "revision", json!({"id": d, "add_to": ["A2"]}));
    assert_eq!(drawn(&s, "A2").1, [P2(320.0, 20.0), P2(380.0, 44.0)]);
    // Down, the headings on top and the latest at the bottom; the most rows keep the latest.
    office(&mut s, json!({"up": false, "at": [100, 200], "rows": 2}));
    let (words, b) = drawn(&s, "A2");
    assert_eq!(b, [P2(100.0, 182.0), P2(160.0, 200.0)]);
    assert_eq!((high(&words, "REV"), high(&words, "b"), high(&words, "d")), (197.0, 191.0, 185.0));
    let notes =
        |s: &Session, sheet: &str| crate::sheet::draw(&s.model, s.model.sheet_numbered(sheet).expect("a sheet")).expect("drawn").notes;
    assert!(notes(&s, "A2").iter().any(|n| n.contains("latest 2 of its 3")), "{:?}", notes(&s, "A2"));
    assert_eq!(notes(&s, "A1"), Vec::<String>::new());
    // Ruled for its most rows, whatever there is.
    office(&mut s, json!({"rows": 6, "blank": true, "headings": false}));
    assert_eq!(drawn(&s, "A1").1, [P2(320.0, 20.0), P2(380.0, 56.0)]);
}

#[test]
fn a_long_description_takes_more_lines_and_its_row_grows() {
    let (mut s, _, [a, _, _]) = three();
    office(&mut s, json!({}));
    run(&mut s, "revision", json!({"id": a, "description": "Moved the stair and the wall beside it, added a door"}));
    let (words, b) = drawn(&s, "A2");
    let lines: Vec<&(String, P2)> = words.iter().filter(|(_, p)| p.0 > 330.0 && p.0 < 340.0 && p.1 > 26.0 && p.1 < b[1].1 - 6.0).collect();
    assert!(lines.len() > 1, "{words:?}");
    assert_eq!(lines.iter().map(|(t, _)| t.as_str()).collect::<Vec<_>>().join(" "), "Moved the stair and the wall beside it, added a door");
    assert!(lines.windows(2).all(|w| w[0].1.1 > w[1].1.1), "read from the top");
    assert!(b[1].1 > 38.0, "taller: {b:?}");
    assert_eq!(high(&words, "b"), b[1].1 - 3.0, "the row over it moved up");
}

#[test]
fn a_word_wider_than_its_column_is_broken_and_stays_inside_the_rules() {
    let (mut s, _, [a, b, _]) = three();
    office(&mut s, json!({}));
    let word = "MEP-COORDINATION-2026-REVISED-ISSUE-0123456789";
    run(&mut s, "revision", json!({"id": a, "description": format!("See {word} now")}));
    let (words, box_) = drawn(&s, "A2");
    let lines: Vec<&str> = words.iter().filter(|(_, p)| p.0 > 330.0 && p.0 < 340.0).map(|(t, _)| t.as_str()).collect();
    let lines: Vec<&str> = lines.into_iter().filter(|t| !["Description", "b"].contains(t)).collect();
    assert!(lines.iter().all(|t| f64::from(crate::font::width(t, 2.5)) <= 28.0), "none runs over its rule: {lines:?}");
    assert_eq!(lines.concat().replace(' ', ""), format!("See{word}now"), "and nothing is lost");
    assert!(box_[1].1 > 38.0, "its row grew: {box_:?}");
    // A column narrower than a letter still gives one a line, and ends.
    office(&mut s, json!({"columns": [{"say": "description", "width": 2.5}]}));
    run(&mut s, "revision", json!({"id": b, "description": "WWW"}));
    assert_eq!(drawn(&s, "A2").0.iter().filter(|(t, _)| t == "W").count(), 3);
}

#[test]
fn a_table_that_cannot_be_is_refused() {
    let mut s = Session::new();
    let family = |table: Value, category: &str| {
        let length = |n: &str, v: f64| json!({"name": n, "kind": "length", "value": v});
        json!({"name": "T", "category": category, "types": {"A3": {}}, "symbols": [{"revisions": table}],
            "parameters": [length(SHEET_WIDTH, 420.0), length(SHEET_HEIGHT, 297.0)]})
    };
    let column = json!({"say": "number", "width": 10});
    let good = json!({"at": [0, 0], "row": 6, "height": 2.5, "columns": [column]});
    run(&mut s, "family", family(good.clone(), "title_block"));
    for (key, v, says) in [
        ("columns", json!([]), "columns"),
        ("columns", json!([column, column]), "two columns"),
        ("rows", json!(0), "rows"),
        ("rows", json!(100_000), "rows"),
        ("row", json!(0), "above zero"),
        ("row", json!("No Such"), "No Such"),
        ("text_type", json!("No Such"), "text type"),
        ("columns", json!([{"say": "number", "width": -4}]), "above zero"),
    ] {
        let mut table = good.clone();
        table[key] = v.clone();
        let e = refused(&mut s, "family", family(table, "title_block"));
        assert!(e.contains(says), "{key} {v}: {e}");
    }
    assert!(refused(&mut s, "family", family(good, "annotation")).contains("title block"));
}

#[test]
fn numbered_by_sheet_each_sheet_counts_its_own() {
    let (mut s, level, [a, b, c]) = three();
    office(&mut s, json!({}));
    let numbers = |s: &mut Session, sheet: &str| rows(s, json!({"category": "revision", "sheet": sheet}));
    assert_eq!(numbers(&mut s, "A1"), json!([["1", null, "a"], ["3", null, "c"]]));
    run(&mut s, "revision_settings", json!({"by_sheet": true}));
    assert_eq!(numbers(&mut s, "A1"), json!([["1", null, "a"], ["2", null, "c"]]));
    assert_eq!(numbers(&mut s, "A2"), json!([["1", null, "a"], ["2", null, "b"]]));
    assert_eq!(rows(&mut s, json!({"category": "revision"}))[0][0], Value::Null, "no one number in the project's list");
    assert!(drawn(&s, "A1").0.iter().any(|(t, _)| t == "2"), "the title block too");
    // What a cloud's tag says is its sheet's number; a view on no sheet counts its own.
    let number =
        |s: &Session, r: Id, view: Id| s.model.revisions.iter().find(|x| x.id == r).and_then(|x| s.model.revision_number(x.guid, view));
    assert_eq!(number(&s, c, level), Some("2".into()));
    let other = id_of(&run(&mut s, "level", json!({"name": "Upper", "elevation": 3000})));
    cloud(&mut s, json!(other), 0.0, 0.0, json!({"revision": c}));
    assert_eq!(number(&s, c, other), Some("1".into()));
    // A typed number is the same everywhere, and still counts.
    run(&mut s, "revision", json!({"id": a, "number": "P"}));
    assert_eq!(numbers(&mut s, "A2"), json!([["P", null, "a"], ["2", null, "b"]]));
    // Named by its place in the list.
    assert_eq!(s.model.revision_named("2"), s.model.revisions.iter().find(|r| r.id == b).map(|r| r.guid));
    let m = read(&s.model);
    assert!(m.revisions_by_sheet);
}

#[test]
fn an_issued_revision_keeps_its_number_on_each_sheet_it_was_issued_with() {
    let (mut s, level, [a, _, c]) = three();
    run(&mut s, "revision_settings", json!({"by_sheet": true}));
    run(&mut s, "revision", json!({"id": c, "issued": true}));
    // An earlier revision's clouds come and go where it counts for nothing issued.
    cloud(&mut s, json!("A2"), 200.0, 50.0, json!({"revision": a}));
    let e = refused(&mut s, "detail_line", json!({"view": level, "start": [0, 0], "end": [1000, 0], "cloud": "paper", "revision": 2}));
    assert!(e.contains("issued as `2` on sheet A1"), "{e}");
    assert!(refused(&mut s, "revision_settings", json!({"by_sheet": false})).contains("issued"));
    run(&mut s, "revision", json!({"id": c, "issued": false}));
    run(&mut s, "revision_settings", json!({"by_sheet": false}));
}

/// A family's own tools take the table as they do any symbol: a group's copy stands where it is put and Scale makes all of it
/// bigger, and a line drawn beside it snaps to its rules.
#[test]
fn a_table_in_a_title_block_moves_scales_and_is_snapped_to_as_its_other_symbols_are() {
    use crate::family::{Expr, Family, SnapShape, groups::transformed};
    let f: Family = serde_json::from_value(json!({
        "category": "title_block",
        "symbols": [{"revisions": {
            "at": [100, 50], "row": 6, "height": 2.5, "up": true,
            "columns": [{"say": "number", "width": 12}, {"say": "description", "width": 60}],
        }}],
    }))
    .unwrap();
    let values = std::collections::BTreeMap::new();
    let shapes = f.snap_shapes(&values).unwrap();
    let from =
        |p: P2| shapes.iter().any(|(_, s)| matches!(s, SnapShape::Curve(crate::curves::Curve::Poly { points, .. }) if points.contains(&p)));
    assert!(from(P2(100.0, 50.0)) && from(P2(172.0, 50.0)), "{shapes:?}");
    let moved = transformed(&f.symbols[0], &|p| p * 2.0 + P2(10.0, 0.0), 0.0, 2.0, &values).revisions.unwrap();
    assert_eq!(moved.at, [Expr::Number(210.0), Expr::Number(100.0)]);
    assert_eq!((&moved.row, &moved.height, &moved.columns[1].width), (&Expr::Number(12.0), &Expr::Number(5.0), &Expr::Number(120.0)));
}

/// A title block family of nothing but revision table `table`.
fn only(table: Value) -> Value {
    let length = |n: &str, v: f64| json!({"name": n, "kind": "length", "value": v});
    json!({"name": "Only", "category": "title_block", "types": {"A3": {}}, "symbols": [{"revisions": table}],
        "parameters": [length(SHEET_WIDTH, 420.0), length(SHEET_HEIGHT, 297.0)]})
}

/// A fourth revision, on A2, which then has three.
fn one_more(s: &mut Session) {
    let d = revision(s, "d");
    run(s, "revision", json!({"id": d, "add_to": ["A2"]}));
}

fn notes(s: &Session, sheet: &str) -> Vec<String> {
    crate::sheet::draw(&s.model, s.model.sheet_numbered(sheet).expect("a sheet")).expect("drawn").notes
}

#[test]
fn a_table_is_sorted_either_way_and_a_hidden_column_takes_no_room() {
    let (mut s, _, _) = three();
    one_more(&mut s);
    office(&mut s, json!({"descending": true, "rows": 2}));
    let (words, b) = drawn(&s, "A2");
    // The latest by the headings, whichever way it grows; the first of them still makes way for it.
    assert_eq!((high(&words, "REV"), high(&words, "d"), high(&words, "b")), (23.0, 29.0, 35.0));
    assert!(b[1].1 == 38.0 && !words.iter().any(|(t, _)| t == "a"), "{words:?}");
    let column = |say: &str, width: f64, hidden: bool| json!({"say": say, "width": width, "hidden": hidden});
    office(&mut s, json!({"columns": [column("number", 10.0, false), column("date", 20.0, true), column("description", 30.0, false)]}));
    let (words, b) = drawn(&s, "A2");
    assert_eq!((b[1].0 - b[0].0, words.iter().any(|(t, _)| t == "Date")), (40.0, false), "{words:?}");
    let all = json!({"at": [0, 0], "row": 6, "height": 2.5, "columns": [column("number", 10.0, true)]});
    assert!(refused(&mut s, "family", only(all)).contains("hidden"));
}

#[test]
fn a_table_of_a_set_height_shows_the_latest_that_fit_it() {
    let (mut s, _, [_, b, _]) = three();
    one_more(&mut s);
    // Headings and two rows of 6 in 20.
    office(&mut s, json!({"tall": 20}));
    let (words, r) = drawn(&s, "A2");
    assert_eq!(r[1].1 - r[0].1, 18.0);
    assert!(words.iter().any(|(t, _)| t == "d") && !words.iter().any(|(t, _)| t == "a"), "{words:?}");
    assert!(notes(&s, "A2").iter().any(|n| n.contains("latest 2 of its 3") && n.contains("taller")), "{:?}", notes(&s, "A2"));
    // A row of two lines or more takes the room of those before it.
    run(&mut s, "revision", json!({"id": b, "description": "Moved the stair and the wall beside it, added a door"}));
    assert!(!drawn(&s, "A2").0.iter().any(|(t, _)| t.starts_with("Moved")));
    // Ruled to its height with blank rows, on a sheet with fewer.
    office(&mut s, json!({"tall": 45, "blank": true}));
    let r = drawn(&s, "A1").1;
    assert_eq!(r[1].1 - r[0].1, 42.0, "seven rows, whole ones");
    assert!(notes(&s, "A2").is_empty());
    let bad = |tall: f64| only(json!({"at": [0, 0], "row": 6, "height": 2.5, "tall": tall, "columns": [{"say": "number", "width": 10}]}));
    assert!(refused(&mut s, "family", bad(0.0)).contains("above zero"));
    refused(&mut s, "family", bad(1e300));
}

#[test]
fn a_table_turned_on_its_side_turns_about_its_corner() {
    let (mut s, _, _) = three();
    let marks = |s: &Session| {
        let m = &s.model;
        let (_, a) = m.title_block_on(m.sheet_numbered("A2").expect("a sheet")).expect("a title block");
        let f = &m.families[&a.family];
        crate::family::annotation::marks(f, &values_on(m, a, f).expect("values")).expect("marks")
    };
    let near = |b: [P2; 2], lo: P2, hi: P2| b[0].dist(lo) < 1e-9 && b[1].dist(hi) < 1e-9;
    office(&mut s, json!({"rotation": 90}));
    let b = drawn(&s, "A2").1;
    assert!(near(b, P2(302.0, 20.0), P2(320.0, 80.0)), "read from the right, growing left: {b:?}");
    assert!(marks(&s).iter().all(|m| !matches!(m, PaperMark::Label { angle, .. } if *angle != 90.0)));
    office(&mut s, json!({"rotation": -90}));
    let b = drawn(&s, "A2").1;
    assert!(near(b, P2(320.0, -40.0), P2(338.0, 20.0)), "{b:?}");
    // Modify > Rotate turns it by quarters, as its words can only read along the sheet or up it.
    use crate::family::groups::transformed;
    let f = s.model.families["Office"].clone();
    let values = f.values_in("A3", &Default::default(), crate::family::DEFAULT_WALL).expect("values");
    let turned = |by: f64| transformed(&f.symbols[0], &|p| p, by, 1.0, &values).revisions.expect("a table").rotation;
    assert_eq!((turned(90.0), turned(180.0), turned(-90.0), turned(30.0)), (0, 90, 180, -90));
    let p = only(json!({"at": [0, 0], "row": 6, "height": 2.5, "rotation": 45, "columns": [{"say": "number", "width": 10}]}));
    assert!(refused(&mut s, "family", p).contains("90"));
}

/// The words sheet `sheet` is drawn with, each text of its title block's text types as laid out on the paper.
fn on_paper(s: &Session, sheet: Id) -> Vec<String> {
    let d = crate::sheet::draw(&s.model, sheet).expect("drawn");
    let mut out: Vec<String> = Vec::new();
    for p in &d.prims {
        if let crate::render::Prim::Text { layout, .. } = p {
            out.extend(layout.lines.iter().map(|l| l.chars.iter().map(|c| c.ch).collect()));
        }
    }
    out
}

/// The whole way: a title block family with a label of each revision parameter and a revision table, on a sheet through its
/// sheet type; a revision added by a cloud, one ticked for the sheet, one issued; what is drawn and printed follows the list.
#[test]
fn a_title_blocks_labels_and_table_follow_the_list_on_a_sheet_of_its_sheet_type() {
    let (mut s, level) = sheets();
    let names = [
        "Revision",
        "Current Revision",
        "Current Revision Date",
        "Current Revision Description",
        "Current Revision Issued To",
        "Current Revision Issued By",
    ];
    // Offered to a title block's labels, with the sheet's other parameters.
    let offered = run(&mut s, "title_block", json!({}))["sheet"].clone();
    for n in names {
        assert!(offered.as_array().is_some_and(|o| o.contains(&json!(n))), "{n}: {offered}");
    }
    let label = |i: usize, n: &str| {
        json!({"text": {"at": [20, 20 + 8 * i], "height": 2.5, "value": "", "text_type": "Small",
            "parts": [{"parameter": n, "prefix": format!("{i}=")}]}})
    };
    let mut symbols: Vec<Value> = names.iter().enumerate().map(|(i, n)| label(i, n)).collect();
    let column = |say: &str, width: f64| json!({"say": say, "width": width});
    symbols.push(json!({"revisions": {"at": ["Sheet Width - 150", 20], "row": 6, "height": 2.5, "text_type": "Small", "up": true,
        "columns": [column("number", 12.0), column("description", 60.0), column("date", 25.0), column("issued_to", 25.0)]}}));
    let length = |n: &str, v: f64| json!({"name": n, "kind": "length", "value": v});
    run(
        &mut s,
        "family",
        json!({"name": "Office Sheet", "category": "title_block", "types": {"A3": {}}, "symbols": symbols,
            "text_types": {"Small": {"font": "IBM Plex Sans", "size": 2.5}},
            "parameters": [length(SHEET_WIDTH, 420.0), length(SHEET_HEIGHT, 297.0)]}),
    );
    let r = run(&mut s, "sheet", json!({"number": "A9", "name": "Issued", "title_block": "Office Sheet: A3", "revision": "P1"}));
    let sheet = id_of(&r);
    assert_eq!(
        s.model.sheet_type(sheet).and_then(|(_, t)| t.title_block.as_ref()).map(ToString::to_string),
        Some("Office Sheet: A3".into())
    );
    let labels = |s: &Session| -> Vec<String> {
        let said = on_paper(s, sheet);
        (0..names.len()).map(|i| said.iter().find_map(|t| t.strip_prefix(&format!("{i}="))).unwrap_or_default().to_string()).collect()
    };
    let has = |s: &Session, t: &str| on_paper(s, sheet).iter().any(|w| w == t);
    // No revision of the list yet: the text typed, and a table of its headings alone.
    assert_eq!(labels(&s), ["P1", "", "", "", "", ""]);
    assert!(has(&s, "Description") && !has(&s, "Permit set"), "{:?}", on_paper(&s, sheet));
    let printed = |s: &Session| {
        let paper = s.model.sheet_paper(sheet).expect("a paper");
        let d = crate::sheet::draw(&s.model, sheet).expect("drawn");
        crate::pdf::document(&[crate::pdf::Page::new(&d, paper)], &crate::pdf::Settings::default()).expect("a PDF")
    };
    let before = printed(&s);
    // One by a cloud drawn on the sheet, one ticked for it, and one that is another sheet's.
    let a =
        id_of(&run(&mut s, "revision", json!({"description": "Permit set", "date": "2026-11-07", "issued_to": "City", "issued_by": "RT"})));
    let elsewhere = revision(&mut s, "Elsewhere");
    let b = id_of(&run(
        &mut s,
        "revision",
        json!({"description": "Stair moved", "date": "2026-12-01", "issued_to": "Owner", "issued_by": "JS"}),
    ));
    cloud(&mut s, json!("A9"), 100.0, 100.0, json!({"revision": a, "cloud": 5}));
    cloud(&mut s, json!(level), 0.0, 0.0, json!({"revision": elsewhere}));
    assert_eq!(labels(&s), ["1", "1", "2026-11-07", "Permit set", "City", "RT"]);
    assert!(has(&s, "Permit set") && !has(&s, "Elsewhere") && !has(&s, "Stair moved"));
    run(&mut s, "sheet_revisions", json!({"sheets": ["A9"], "add": [b]}));
    let last = ["3", "3", "2026-12-01", "Stair moved", "Owner", "JS"];
    assert_eq!(labels(&s), last);
    for t in ["Permit set", "2026-11-07", "City", "Stair moved", "2026-12-01", "Owner"] {
        assert!(has(&s, t), "a row of the table says {t}: {:?}", on_paper(&s, sheet));
    }
    assert!(printed(&s) != before, "and its PDF");
    // Issued, it stays on the sheet and its row can't change until Issued is cleared.
    run(&mut s, "revision", json!({"id": b, "issued": true}));
    assert_eq!(labels(&s), last);
    assert!(refused(&mut s, "sheet_revisions", json!({"sheets": ["A9"], "remove": [b]})).contains("issued"));
    // Numbered by sheet, the labels and the table are the sheet's own count.
    run(&mut s, "revision", json!({"id": b, "issued": false}));
    run(&mut s, "revision_settings", json!({"by_sheet": true}));
    assert_eq!(labels(&s)[..2], ["2", "2"]);
    // Saved and read, the same; off the sheet, the one before it.
    let m = read(&s.model);
    m.check().unwrap_or_else(|e| panic!("{e}"));
    s.model = std::sync::Arc::new(m);
    assert_eq!(labels(&s)[3], "Stair moved");
    run(&mut s, "revision", json!({"id": b, "remove_from": ["A9"]}));
    assert_eq!(labels(&s), ["1", "1", "2026-11-07", "Permit set", "City", "RT"]);
    assert!(!has(&s, "Stair moved"));
}
