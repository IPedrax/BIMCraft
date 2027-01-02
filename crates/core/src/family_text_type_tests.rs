//! An annotation family's own text types (`Family::text_types`), as Revit's annotation families hold theirs: what its texts
//! and labels are lettered in, before the project's of the same name; their size, alignment round the text's point, its
//! Rotation and border, all drawn on a sheet; checked, kept in a file and read back.

use serde_json::{Value, json};

use crate::engine::Session;
use crate::family::Expr;
use crate::geom::P2;
use crate::model::{Id, Model};
use crate::render;

fn run(s: &mut Session, id: &str, p: Value) -> Value {
    s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"))
}

/// Where the text's point stands on the sheet, paper mm.
const AT: P2 = P2(150.0, 150.0);

/// A project with sheet A101 and a family `Tag` whose one symbol is `text` (`at` [0, 0] unless it says), with its own text
/// types `types`, placed at [`AT`] on the sheet.
fn tagged(types: Value, text: Value) -> (Session, Id) {
    let mut s = Session::new();
    let sheet = run(&mut s, "sheet", json!({"number": "A101", "name": "Tags"}))["id"].as_u64().unwrap();
    let mut text = text;
    if text.get("at").is_none() {
        text["at"] = json!([0, 0]);
    }
    if text.get("height").is_none() {
        text["height"] = json!(2.5);
    }
    run(
        &mut s,
        "family",
        json!({"name": "Tag", "category": "annotation", "types": {"Standard": {}}, "text_types": types,
               "parameters": [{"name": "Turn", "kind": "angle", "value": 0}],
               "symbols": [{"text": text}]}),
    );
    run(&mut s, "annotation", json!({"family": "Tag", "sheet": "A101", "at": [AT.0, AT.1]}));
    (s, sheet)
}

/// The box, paper mm, round the ink the sheet has within 60 mm of [`AT`]: `[lo, hi]`, none when it has none there.
fn ink(s: &Session, sheet: Id) -> Option<[P2; 2]> {
    inked(s, sheet, 128)
}

/// [`ink`], a pixel counted as ink when each of its channels is under `under`: a fine line's grey too, under 230.
fn inked(s: &Session, sheet: Id, under: u8) -> Option<[P2; 2]> {
    let d = crate::sheet::draw(&s.model, sheet).unwrap();
    let pm = tiny_skia::Pixmap::decode_png(&render::png(&d).unwrap()).unwrap();
    let (a, b) = (d.view.px(P2(AT.0 - 60.0, AT.1 + 60.0)), d.view.px(P2(AT.0 + 60.0, AT.1 - 60.0)));
    let (mut lo, mut hi) = ((f32::MAX, f32::MAX), (f32::MIN, f32::MIN));
    for y in a.1.max(0.0) as u32..b.1 as u32 {
        for x in a.0.max(0.0) as u32..b.0 as u32 {
            let c = pm.pixel(x, y).unwrap();
            if c.red() < under && c.green() < under && c.blue() < under {
                lo = (lo.0.min(x as f32), lo.1.min(y as f32));
                hi = (hi.0.max(x as f32), hi.1.max(y as f32));
            }
        }
    }
    if lo.0 > hi.0 {
        return None;
    }
    // Pixels to paper mm: x right, y up.
    let k = crate::sheet::DENSITY as f32;
    let o = d.view.px(P2(0.0, 0.0));
    let mm = |(x, y): (f32, f32)| P2(f64::from((x - o.0) / k), f64::from((o.1 - y) / k));
    let (p, q) = (mm(lo), mm(hi));
    Some([P2(p.0, q.1), P2(q.0, p.1)])
}

fn size(b: [P2; 2]) -> P2 {
    P2(b[1].0 - b[0].0, b[1].1 - b[0].1)
}

#[test]
fn a_text_of_the_familys_own_type_is_lettered_at_the_types_size() {
    let text = |t: &str| json!({"value": "HHHH", "text_type": t, "valign": "bottom"});
    let types = json!({"Small": {"size": 2.5}, "Big": {"size": 10}});
    let (s, sheet) = tagged(types.clone(), text("Small"));
    let small = size(ink(&s, sheet).expect("the small text is drawn"));
    let (s, sheet) = tagged(types, text("Big"));
    let big = size(ink(&s, sheet).expect("the big text is drawn"));
    // Its own height, 2.5, isn't what sizes it: the type is.
    assert!((big.1 / small.1 - 4.0).abs() < 0.6, "10 mm against 2.5 mm: {big:?} and {small:?}");
    assert!((9.0..11.5).contains(&big.1), "capitals 10 mm tall: {big:?}");
}

#[test]
fn the_familys_type_comes_before_the_projects_of_the_same_name_and_the_projects_still_letters_an_older_family() {
    // The family's own `Note`, 10 mm, though the project has a `Note` of 2.5.
    let (mut s, sheet) = tagged(json!({"Note": {"size": 10}}), json!({"value": "HHHH", "text_type": "Note", "valign": "bottom"}));
    run(&mut s, "text_type", json!({"name": "Note", "size": 2.5}));
    let own = size(ink(&s, sheet).unwrap());
    assert!(own.1 > 9.0, "the family's own type: {own:?}");
    // A family with none of its own, as every family before them: the project's `Note` letters it, at the project's size.
    run(&mut s, "family", json!({"name": "Tag", "text_types": {}}));
    let projects = size(ink(&s, sheet).unwrap());
    assert!((2.0..3.2).contains(&projects.1), "the project's 2.5 mm: {projects:?}");
}

#[test]
fn alignment_places_the_text_round_its_point_as_a_type_letters_it() {
    let types = json!({"Big": {"size": 10}});
    let placed = |align: &str, valign: &str| {
        let (s, sheet) = tagged(types.clone(), json!({"value": "HHHH", "text_type": "Big", "align": align, "valign": valign}));
        ink(&s, sheet).unwrap()
    };
    let near = |a: f64, b: f64| (a - b).abs() < 1.5;
    // Left: it starts at its point; right: it ends there; centred: its middle is there.
    let [lo, hi] = placed("left", "bottom");
    assert!(near(lo.0, AT.0) && hi.0 > AT.0 + 20.0, "left: {lo:?} {hi:?}");
    let [lo, hi] = placed("right", "bottom");
    assert!(near(hi.0, AT.0) && lo.0 < AT.0 - 20.0, "right: {lo:?} {hi:?}");
    let [lo, hi] = placed("center", "bottom");
    assert!(near((lo.0 + hi.0) / 2.0, AT.0), "centred: {lo:?} {hi:?}");
    // Bottom: it stands over its point; top: it hangs under it; middle: it is round it.
    let [lo, _] = placed("left", "bottom");
    assert!(lo.1 > AT.1 - 4.0, "bottom stands over the point: {lo:?}");
    let [_, hi] = placed("left", "top");
    assert!(hi.1 < AT.1 + 0.5, "top hangs under the point: {hi:?}");
    let [lo, hi] = placed("left", "middle");
    assert!(lo.1 < AT.1 - 2.0 && hi.1 > AT.1 + 2.0, "middle is round the point: {lo:?} {hi:?}");
}

#[test]
fn rotation_turns_a_text_about_its_point() {
    let text = |angle: Value| json!({"value": "HHHHHH", "text_type": "Big", "valign": "bottom", "angle": angle});
    let (s, sheet) = tagged(json!({"Big": {"size": 5}}), text(json!(0)));
    let level = size(ink(&s, sheet).unwrap());
    assert!(level.0 > 2.0 * level.1, "level, it is wide: {level:?}");
    let (s, sheet) = tagged(json!({"Big": {"size": 5}}), text(json!(90)));
    let turned = ink(&s, sheet).unwrap();
    assert!(size(turned).1 > 2.0 * size(turned).0, "a quarter turn, it is tall: {turned:?}");
    assert!(turned[0].1 > AT.1 - 1.0 && turned[1].0 < AT.0 + 0.5, "it turns counter-clockwise about its point: {turned:?}");
    // A formula over a parameter of the family turns it too.
    let (s, sheet) = tagged(json!({"Big": {"size": 5}}), text(json!("Turn + 90")));
    assert_eq!(ink(&s, sheet), Some(turned));
}

#[test]
fn a_types_border_is_drawn_round_the_text_its_offset_out() {
    let text = |t: &str| json!({"value": "HHHH", "text_type": t, "valign": "bottom"});
    let types = json!({"Plain": {"size": 5}, "Framed": {"size": 5, "border": true, "border_offset": 3}});
    let (s, sheet) = tagged(types.clone(), text("Plain"));
    let plain = inked(&s, sheet, 230).unwrap();
    let (s, sheet) = tagged(types, text("Framed"));
    let framed = inked(&s, sheet, 230).unwrap();
    // 3 mm out from its lettering's box on every side, as a note's border is: a little more past the capitals themselves,
    // the letters' side bearings and the line's ascent above them.
    for got in [plain[0].0 - framed[0].0, framed[1].0 - plain[1].0, framed[1].1 - plain[1].1] {
        assert!((3.0..4.5).contains(&got), "a border 3 mm out: {framed:?} round {plain:?}");
    }
    assert!(framed[0].1 < plain[0].1 - 3.0, "and under its baseline: {framed:?} round {plain:?}");
}

#[test]
fn a_familys_text_types_are_checked() {
    let mut s = Session::new();
    let family = |types: Value| {
        json!({"name": "Tag", "category": "annotation", "types": {"Standard": {}}, "text_types": types,
               "symbols": [{"text": {"at": [0, 0], "height": 2.5, "value": "A", "text_type": "Note"}}]})
    };
    let e = s.execute("family", &family(json!({"Note": {"size": 0}}))).unwrap_err();
    assert!(e.contains("its text type `Note`") && e.contains("size"), "{e}");
    let e = s.execute("family", &family(json!({" Note ": {}}))).unwrap_err();
    assert!(e.contains("spaces round its name"), "{e}");
    let many: serde_json::Map<String, Value> = (0..65).map(|i| (format!("T{i}"), json!({}))).collect();
    let e = s.execute("family", &family(Value::Object(many))).unwrap_err();
    assert!(e.contains("at most 64"), "{e}");
    assert!(!s.model.families.contains_key("Tag"), "nothing refused is kept");
    let e = s.execute("family", &family(json!({"Note": {"sise": 2}}))).unwrap_err();
    assert!(e.contains("sise"), "a misspelled field is an error: {e}");
    // A component family's are checked as well, though its labels never read them.
    let e = s
        .execute("family", &json!({"name": "Box", "category": "generic", "types": {"A": {}}, "text_types": {"Note": {"width_factor": 50}}}))
        .unwrap_err();
    assert!(e.contains("width factor"), "{e}");
}

#[test]
fn a_familys_text_types_are_kept_in_a_project_and_a_family_file() {
    let (s, _) = tagged(json!({"Big": {"size": 10, "bold": true}}), json!({"value": "A", "text_type": "Big", "angle": 15}));
    let (back, left_out) = Model::read(&s.model.to_json().unwrap()).unwrap();
    assert!(left_out.is_empty(), "{left_out:?}");
    let f = &back.families["Tag"];
    assert_eq!(f.text_types["Big"].size, 10.0);
    assert!(f.text_types["Big"].bold);
    assert_eq!(f.symbols[0].text.as_ref().unwrap().angle, Some(Expr::Number(15.0)));
    // A family file, as Save Family writes one, loaded into another project.
    let dir = std::env::temp_dir().join(format!("bimcraft-family-text-types-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("Tag.bimf");
    std::fs::write(&path, serde_json::to_string(&s.model.families["Tag"]).unwrap()).unwrap();
    let mut other = Session::new();
    let reply = run(&mut other, "family", json!({"path": path}));
    assert!(reply["warnings"].as_array().unwrap().is_empty(), "{reply}");
    assert_eq!(other.model.families["Tag"].text_types["Big"].size, 10.0);
    // Loading it never adds to the project's text types: they are the family's.
    assert!(!other.model.text_types.contains_key("Big"));
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn a_rotation_formula_follows_its_parameter_when_it_is_renamed() {
    let (mut s, _) = tagged(json!({}), json!({"value": "A", "angle": "Turn * 2"}));
    run(&mut s, "family", json!({"name": "Tag", "parameter": {"name": "Turn", "rename": "Spin"}}));
    let angle = s.model.families["Tag"].symbols[0].text.as_ref().unwrap().angle.clone();
    assert_eq!(angle, Some(Expr::Formula("Spin * 2".into())));
}

/// Where the family `Tag`'s one text stands at its origin, as the Family Editor picks it: its corners, and the box round them.
fn corners(s: &Session) -> ([P2; 4], [P2; 2]) {
    let f = &s.model.families["Tag"];
    let marks = crate::family::annotation::marks_indexed(f, &f.values("Standard", &Default::default()).unwrap()).unwrap();
    let c = render::annotation_label_corners(&s.model, f, &marks[0].1).unwrap();
    let lo = c.iter().fold(P2(f64::INFINITY, f64::INFINITY), |a, p| P2(a.0.min(p.0), a.1.min(p.1)));
    let hi = c.iter().fold(P2(f64::NEG_INFINITY, f64::NEG_INFINITY), |a, p| P2(a.0.max(p.0), a.1.max(p.1)));
    (c, [lo, hi])
}

#[test]
fn a_texts_corners_are_where_its_lettering_is_drawn() {
    // Centred on its point, standing on it: half each side, all of it over it, as the sheet draws it.
    let (s, sheet) = tagged(
        json!({"Big": {"size": 10, "font": "Arial"}}),
        json!({"value": "HHHH", "text_type": "Big", "align": "center", "valign": "bottom"}),
    );
    let (_, [lo, hi]) = corners(&s);
    let [a, b] = ink(&s, sheet).unwrap();
    assert!((lo.0 + hi.0).abs() < 1.0, "centred on its point: {lo:?} {hi:?}");
    assert!(lo.0 <= a.0 - AT.0 + 0.5 && hi.0 >= b.0 - AT.0 - 0.5, "the ink {a:?} {b:?} inside the corners {lo:?} {hi:?}");
    assert!(lo.1 > -4.0 && lo.1 < 0.5 && hi.1 >= b.1 - AT.1 - 0.5, "over its point: {lo:?} {hi:?}, ink {a:?} {b:?}");
    // Turned a quarter, it stands up the page, left of its point when it read rightwards from it.
    let (s, _) = tagged(
        json!({"Big": {"size": 10, "font": "Arial"}}),
        json!({"value": "HHHH", "text_type": "Big", "valign": "bottom", "angle": 90}),
    );
    let (_, [lo, hi]) = corners(&s);
    assert!(hi.1 - lo.1 > 2.0 * (hi.0 - lo.0), "taller than wide, turned: {lo:?} {hi:?}");
    assert!(lo.1 > -0.5 && hi.0 < 4.5, "up from its point, to its left: {lo:?} {hi:?}");
    // In the family's own lettering, its strokes' box.
    let (s, _) = tagged(json!({}), json!({"value": "HH", "height": 5}));
    let (_, [lo, hi]) = corners(&s);
    assert!(hi.1 - lo.1 > 3.0 && hi.1 - lo.1 < 7.0 && hi.0 > lo.0, "{lo:?} {hi:?}");
}

/// An instance's frame is round its text's ink, whatever its text type, its alignment and its rotation.
#[test]
fn an_annotations_frame_is_round_its_text_where_it_is_drawn() {
    let types = [("its own", json!({"Big": {"size": 10, "font": "Arial"}})), ("the project's", json!({})), ("none", json!({}))];
    for (whose, own) in types {
        for (align, valign, angle) in [
            ("left", "middle", 0),
            ("center", "top", 0),
            ("center", "bottom", 0),
            ("right", "top", 0),
            ("right", "middle", 0),
            ("left", "bottom", 90),
            ("center", "top", 90),
            ("right", "top", 180),
        ] {
            let case = format!("{whose} type, {align} {valign} at {angle}");
            let mut text = json!({"value": "HHHH", "height": 10, "align": align, "valign": valign, "angle": angle});
            if whose != "none" {
                text["text_type"] = json!("Big");
            }
            let (mut s, sheet) = tagged(own.clone(), text);
            if whose == "the project's" {
                run(&mut s, "text_type", json!({"name": "Big", "size": 10, "font": "Arial"}));
            }
            let f = &s.model.families["Tag"];
            let values = f.values("Standard", &Default::default()).unwrap();
            let [lo, hi] = crate::family::annotation::bounds(&s.model, f, &values).unwrap().unwrap();
            let [a, b] = inked(&s, sheet, 230).unwrap();
            let (a, b) = (a - AT, b - AT);
            // How far the frame runs past the ink, each side: never inside it, and no more than a line's own room.
            for past in [a.0 - lo.0, a.1 - lo.1, hi.0 - b.0, hi.1 - b.1] {
                assert!((-0.5..5.0).contains(&past), "{case}: frame {lo:?} {hi:?}, ink {a:?} {b:?}");
            }
        }
    }
}

#[test]
fn a_selected_symbol_is_drawn_alone_owned_by_whom_the_editor_says() {
    let mut s = Session::new();
    run(
        &mut s,
        "family",
        json!({"name": "Tag", "category": "annotation", "types": {"Standard": {}}, "text_types": {"Big": {"size": 10}},
               "symbols": [{"line": [[-40, -15], [40, -15]]}, {"text": {"at": [0, 0], "height": 10, "value": "A", "text_type": "Big"}}]}),
    );
    let f = &s.model.families["Tag"];
    let values = f.values("Standard", &Default::default()).unwrap();
    let view = render::View { angle: 0.0, scale: 5.0, cx: 0.0, cy: 0.0, width: 600, height: 400 };
    let template = render::Drawing::new(view);
    let owner: Id = 123_456;
    let both = render::annotation_symbols(&template, &s.model, f, &values, &[0, 1], owner);
    let text = render::annotation_symbols(&template, &s.model, f, &values, &[1], owner);
    assert!(!text.prims.is_empty() && text.prims.len() < both.prims.len(), "{} of {}", text.prims.len(), both.prims.len());
    assert!(text.owners.iter().all(|o| *o == Some(owner)));
    assert!(render::annotation_symbols(&template, &s.model, f, &values, &[], owner).prims.is_empty());
}
