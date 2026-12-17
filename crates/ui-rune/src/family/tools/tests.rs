//! The tools with no window: a move, a copy, a rotation, a mirror, a scale, an offset and a paste make the family they should (as egui's
//! `family_modify`, `family_drag_move`, `family_drag_copy` and `family_clipboard` read it back), each one step of the document's history; the
//! tools' state machines, Measure, what Create makes, and what each refusal says.

use bimcraft_core::engine::Session;
use bimcraft_core::family::constraints::Transform;
use bimcraft_core::family::sketch::FormCurve;
use bimcraft_core::family::views::Which;
use bimcraft_core::family::{Category, ConnectorKind, Expr, Family, NestedFamily};
use bimcraft_core::geom::P2;
use bimcraft_core::units::Units;
use serde_json::json;

use super::clip::{self, Held};
use super::create::{self, Part};
use super::edit;
use super::measure::Measuring;
use super::modify::{self, Click, Next, Options, Tool};
use super::{Hand, Paste};
use crate::family::select::{How, Picked};
use crate::family::{DocId, FamilyDoc};

fn blank(category: Category, name: &str) -> FamilyDoc {
    let base = Session::new();
    FamilyDoc::blank(DocId(1), &base.model, category, name).unwrap_or_else(|e| panic!("a blank {category:?} family: {e}"))
}

/// A table of two boxes of numbers (no formula), so a move may change them: 100 to 500 and 600 to 800 across, 750 high.
fn doc() -> FamilyDoc {
    let mut d = blank(Category::Furniture, "Table");
    let boxes = json!({"forms": [
        {"profile": [[100, 100], [500, 100], [500, 500], [100, 500]], "from": 0, "to": 750},
        {"profile": [[600, 100], [800, 100], [800, 300], [600, 300]], "from": 0, "to": 750},
    ]});
    d.edit(boxes).expect("two boxes");
    d
}

fn family(d: &FamilyDoc) -> Family {
    d.family().cloned().expect("a family")
}

fn num(e: &Expr) -> f64 {
    match e {
        Expr::Number(x) => *x,
        Expr::Formula(_) => f64::NAN,
    }
}

/// Where each line of form `i`'s sketch starts.
fn corners(f: &Family, i: usize) -> Vec<[f64; 2]> {
    f.forms[i]
        .sketch
        .iter()
        .filter_map(|l| match &l.curve {
            FormCurve::Line { start, .. } => Some([num(&start[0]), num(&start[1])]),
            FormCurve::Circle { .. } => None,
        })
        .collect()
}

fn near(a: [f64; 2], b: [f64; 2]) -> bool {
    (a[0] - b[0]).abs() < 1e-6 && (a[1] - b[1]).abs() < 1e-6
}

/// A reference plane drawn along y = 100 from x = 0 to 1000, standing up: the table's second plane, which is not a datum.
fn with_plane(d: &mut FamilyDoc) -> bimcraft_core::ids::Guid {
    d.edit(json!({"ref_planes": [{"start": [0, 100, 0], "end": [1000, 100, 0], "up": [0, 0, 1]}]})).expect("a plane");
    family(d).planes.last().map(|p| p.guid).expect("the plane")
}

#[test]
fn a_move_shifts_what_is_selected_and_is_one_step_that_undo_takes_back() {
    let mut d = doc();
    let (f, values) = (family(&d), d.tool_values().expect("values"));
    let moved = edit::shift(&f, &values, &[Picked::Form(0)], [300.0, 200.0, 0.0], false).expect("a move");
    assert_eq!(moved.selected, [Picked::Form(0)]);
    edit::put(&mut d, &moved.family).expect("put");
    let now = family(&d);
    assert!(near(corners(&now, 0)[0], [400.0, 300.0]) && near(corners(&now, 0)[2], [800.0, 700.0]), "{:?}", corners(&now, 0));
    assert!(near(corners(&now, 1)[0], [600.0, 100.0]), "the other box stays");
    assert!(d.undo());
    assert!(near(corners(&family(&d), 0)[0], [100.0, 100.0]), "one undo is the whole move");
    // A move that goes nowhere leaves the family as it is.
    let same = edit::shift(&f, &values, &[Picked::Form(0)], [0.0, 0.0, 0.0], false).expect("no move");
    assert!(near(corners(&same.family, 0)[0], [100.0, 100.0]));
    assert!(edit::shift(&f, &values, &[Picked::Form(0)], [f64::NAN, 0.0, 0.0], false).is_err());
}

#[test]
fn a_copy_goes_right_after_its_original_and_is_what_is_selected() {
    let mut d = doc();
    let (f, values) = (family(&d), d.tool_values().expect("values"));
    let made = edit::shift(&f, &values, &[Picked::Form(0)], [0.0, 500.0, 0.0], true).expect("a copy");
    assert_eq!(made.selected, [Picked::Form(1)], "the copy is selected in place of what it copies");
    edit::put(&mut d, &made.family).expect("put");
    let now = family(&d);
    assert_eq!(now.forms.len(), 3);
    assert!(near(corners(&now, 0)[0], [100.0, 100.0]), "the original stays");
    assert!(near(corners(&now, 1)[0], [100.0, 600.0]), "the copy is a step further, right after it");
    assert!(near(corners(&now, 2)[0], [600.0, 100.0]), "the other box is the next");
    assert_ne!(now.forms[0].guid, now.forms[1].guid, "a copy is a new part");
    assert!(d.undo());
    assert_eq!(family(&d).forms.len(), 2, "a copy is one step too");
}

#[test]
fn a_number_that_is_a_formula_refuses_a_move_and_says_so() {
    let d = blank(Category::Furniture, "Table");
    let (f, values) = (family(&d), d.tool_values().expect("values"));
    let why = edit::shift(&f, &values, &[Picked::Form(0)], [300.0, 0.0, 0.0], false).err().expect("refused");
    assert!(why.contains("formula"), "{why}");
}

#[test]
fn a_datum_stays_where_it_is() {
    let d = doc();
    let (f, values) = (family(&d), d.tool_values().expect("values"));
    let datum = f.planes.first().map(|p| p.guid).expect("a datum");
    let why = edit::shift(&f, &values, &[Picked::Plane(datum)], [0.0, 100.0, 0.0], false).err().expect("refused");
    assert!(why.contains("datum"), "{why}");
    let why = edit::shift(&f, &values, &[Picked::Plane(datum)], [0.0, 100.0, 0.0], true).err().expect("refused");
    assert!(why.contains("datum"), "a datum isn't copied either: {why}");
}

#[test]
fn rotate_turns_a_form_about_a_centre_and_mirror_turns_it_over() {
    let mut d = doc();
    let (f, values) = (family(&d), d.tool_values().expect("values"));
    let quarter = Transform::Rotate { centre: [300.0, 300.0, 0.0], axis: [0.0, 0.0, 1.0], degrees: 90.0 };
    let turned = edit::transform(&f, &values, &[Picked::Form(0)], quarter, false).map_err(edit::Refusal::message).expect("a turn");
    edit::put(&mut d, &turned.family).expect("put");
    let now = family(&d);
    // A quarter turn counter-clockwise about (300, 300): (x, y) to (600 - y, x).
    for (a, b) in corners(&f, 0).iter().zip(corners(&now, 0)) {
        assert!(near(b, [600.0 - a[1], a[0]]), "{a:?} to {b:?}");
    }
    assert!(near(corners(&now, 1)[0], [600.0, 100.0]), "the other box isn't taken");
    // Across the line x = 300 the second box goes to the other side of it: x to 600 - x.
    let across = Transform::Mirror { point: [300.0, 0.0, 0.0], normal: [1.0, 0.0, 0.0] };
    let mirrored = edit::transform(&f, &values, &[Picked::Form(1)], across, false).map_err(edit::Refusal::message).expect("a mirror");
    let xs: Vec<f64> = corners(&mirrored.family, 1).iter().map(|c| c[0]).collect();
    let (lo, hi) = (xs.iter().copied().fold(f64::INFINITY, f64::min), xs.iter().copied().fold(f64::NEG_INFINITY, f64::max));
    assert!((lo + 200.0).abs() < 1e-6 && hi.abs() < 1e-6, "{xs:?}");
    // Copies of the form, mirrored: both stay.
    let both = edit::transform(&f, &values, &[Picked::Form(1)], across, true).map_err(edit::Refusal::message).expect("a mirrored copy");
    assert_eq!(both.family.forms.len(), 3);
    assert_eq!(both.selected, [Picked::Form(2)]);
}

#[test]
fn scale_takes_a_plane_and_not_a_form_and_offset_copies_a_plane_toward_the_side() {
    let mut d = doc();
    let g = with_plane(&mut d);
    let (f, values) = (family(&d), d.tool_values().expect("values"));
    let plane = |f: &Family, g| f.planes.iter().find(|p| p.guid == g).map(|p| (p.start, p.end)).expect("the plane");
    let twice = Transform::Scale { centre: [0.0, 0.0, 0.0], factor: 2.0, normal: [0.0, 0.0, 1.0] };
    let scaled = edit::transform(&f, &values, &[Picked::Plane(g)], twice, false).map_err(edit::Refusal::message).expect("a scale");
    let (start, end) = plane(&scaled.family, g);
    assert!((start[1] - 200.0).abs() < 1e-6 && (end[0] - 2000.0).abs() < 1e-6, "{start:?} {end:?}");
    let why = edit::transform(&f, &values, &[Picked::Form(0)], twice, false).map_err(edit::Refusal::message).err().expect("refused");
    assert!(why.contains("isn't scaled"), "{why}");
    // Offset is a copy moved 300 mm toward +y: the plane's own normal points the other way, which the move takes along.
    let offset = edit::shift(&f, &values, &[Picked::Plane(g)], [0.0, 300.0, 0.0], true).expect("an offset");
    assert_eq!(offset.family.planes.len(), f.planes.len() + 1);
    let copy = offset.family.planes.last().expect("the copy");
    assert!((copy.start[1] - 400.0).abs() < 1e-6, "{:?}", copy.start);
    assert_eq!(offset.selected, [Picked::Plane(copy.guid)]);
}

#[test]
fn a_paste_puts_the_copies_at_the_end_moved_by_the_click() {
    let mut d = doc();
    let (f, values) = (family(&d), d.tool_values().expect("values"));
    let taken = clip::take(&f, &[Picked::Form(0)]).expect("a copy");
    let pasted = edit::paste(&f, &values, &taken, Some([0.0, 500.0, 0.0])).expect("a paste");
    assert_eq!((pasted.family.forms.len(), pasted.selected.as_slice()), (3, [Picked::Form(2)].as_slice()));
    edit::put(&mut d, &pasted.family).expect("put");
    assert!(near(corners(&family(&d), 2)[0], [100.0, 600.0]));
    // Again: the clipboard pastes again and again, each with new GUIDs.
    let more = edit::paste(&family(&d), &values, &taken, None).expect("another paste");
    assert_eq!(more.family.forms.len(), 4);
    assert_ne!(more.family.forms[2].guid, more.family.forms[3].guid);
    // Its text on the system clipboard is a family's, and this document's own copy knows itself by it.
    let held = Held { family: "Table".into(), copy: bimcraft_core::ids::Guid::new(), clip: taken };
    let text = held.text().expect("a text");
    assert!(bimcraft_core::family::clipboard::is_family_clipboard(&text));
    assert_eq!(clip::foreign(&text, Some(&held)), None);
    let other = Held { copy: bimcraft_core::ids::Guid::new(), ..held.clone() };
    assert!(clip::foreign(&text, Some(&other)).is_some_and(|why| why.contains("another window")));
    assert_eq!(clip::foreign("plain words", Some(&held)), None, "no family's text: this document's copy is pasted");
    assert!(clip::blocked(Some(&held), "Chair").is_some_and(|why| why.contains("Table")));
    assert!(clip::blocked(None, "Table").is_some());
}

#[test]
fn copy_cut_and_paste_through_the_document() {
    let mut d = doc();
    assert!(d.tool_copy(false).is_err(), "nothing is selected");
    d.selection.apply(&[Picked::Form(0)], How::Replace);
    let said = d.tool_copy(false).expect("a copy");
    assert!(said.contains('1'), "{said}");
    assert!(d.tools.clip_out.take().is_some_and(|text| bimcraft_core::family::clipboard::is_family_clipboard(&text)));
    assert_eq!(family(&d).forms.len(), 2, "a copy changes nothing");
    d.tool_paste(Paste::SamePlace).expect("a paste");
    assert_eq!((family(&d).forms.len(), d.selection.items()), (3, [Picked::Form(2)].as_slice()));
    d.tool_copy(true).expect("a cut");
    assert_eq!(family(&d).forms.len(), 2, "a cut takes it away as Delete does");
    assert!(d.tools.held.is_some() && d.tools.clip_out.is_some());
    // Paste by hand follows the pointer; Escape gives it up.
    d.tool_paste(Paste::Manual).expect("begun");
    assert!(d.tool_pasting() && matches!(d.tools.hand, Some(Hand::Paste(_))));
    assert!(d.tools_escape() && d.tools.hand.is_none());
    // The text of a copy made in another window is refused, naming its family.
    let text = {
        let mut other = blank(Category::Furniture, "Chair");
        other.selection.apply(&[Picked::Form(0)], How::Replace);
        other.tool_copy(false).expect("a copy");
        other.tools.clip_out.take().expect("its text")
    };
    let why = d.tool_pasted(Some(&text), Paste::SamePlace).expect_err("refused");
    assert!(why.contains("Chair") && why.contains("another window"), "{why}");
    // Dimensions copied alone go to views, never Aligned to Same Place.
    assert!(d.tool_paste(Paste::CurrentView).is_err(), "forms go Aligned to Same Place");
}

#[test]
fn symbols_connectors_and_nested_families_are_made_selected_one_step_each() {
    let mut d = blank(Category::Plumbing, "Basin");
    d.tool_add_symbol(Part::Line).expect("a symbolic line");
    d.tool_add_symbol(Part::Arc).expect("an arc");
    d.tool_add_symbol(Part::Text).expect("a text");
    d.tool_add_symbol(Part::Dot).expect("a dot");
    assert_eq!((family(&d).symbols.len(), d.selection.items()), (4, [Picked::Symbol(3)].as_slice()));
    d.tool_add_connector(ConnectorKind::Pipe).expect("a pipe connector");
    d.tool_add_connector(ConnectorKind::Data).expect("a data connector");
    assert_eq!((family(&d).connectors.len(), d.selection.items()), (2, [Picked::Connector(1)].as_slice()));
    assert!(d.undo() && family(&d).connectors.len() == 1, "each is a step");
    // A symbol moves with a drag; a connector with a place of its own does.
    let (f, values) = (family(&d), d.tool_values().expect("values"));
    let moved = edit::shift(&f, &values, &[Picked::Symbol(0), Picked::Connector(0)], [10.0, 20.0, 0.0], false).expect("moved");
    assert_eq!(moved.family.symbols[0].line[1].clone().map(|e| num(&e)), [10.0, 920.0]);
    assert_eq!(moved.family.connectors[0].at.clone().map(|a| a.map(|e| num(&e))), Some([10.0, 20.0, 0.0]));
    // A family file loaded into this one is nested, to place with Component.
    let dir = std::env::temp_dir().join(format!("rune-family-tools-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("a folder");
    let path = dir.join("Chair.bimf");
    blank(Category::Furniture, "Chair").save_to(&path).expect("saved");
    let said = d.tool_nest_file(&path).expect("nested");
    assert!(said.contains("Chair"), "{said}");
    let nested = create::nested_types(&family(&d));
    assert_eq!(nested.len(), 1);
    assert_eq!(nested[0].0, "Chair");
    d.tool_component_on().expect("Component in hand");
    assert!(matches!(&d.tools.hand, Some(Hand::Component { family, .. }) if family == "Chair"));
    let (name, ty) = nested[0].clone();
    assert!(d.tool_component_is(&name, &ty));
    // One instance placed where a click on the work plane is.
    let f = family(&d);
    let host = create::default_work_plane(Which::Plan);
    let made = create::nested_instance(&f, &name, &ty, host, [250.0, 125.0, 0.0]).expect("an instance");
    assert!(matches!(made.at, [Expr::Number(x), Expr::Number(y)] if (x - 250.0).abs() < 1e-9 && (y - 125.0).abs() < 1e-9));
    let mut g = f.clone();
    g.nested_instances.push(made);
    edit::put(&mut d, &g).expect("put");
    assert_eq!(family(&d).nested_instances.len(), 1);
    // A family can't be loaded into itself.
    let again = dir.join("Basin.bimf");
    d.save_to(&again).expect("saved");
    assert!(d.tool_nest_file(&again).is_err());
}

#[test]
fn a_shared_family_is_refused_because_the_draft_would_hold_two_families() {
    let mut d = blank(Category::Furniture, "Table");
    let dir = std::env::temp_dir().join(format!("rune-family-tools-shared-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("a folder");
    let mut chair = blank(Category::Furniture, "Chair");
    chair.edit(json!({"options": {"shared": true}})).expect("flagged Shared");
    let path = dir.join("Chair.bimf");
    chair.save_to(&path).expect("saved");
    let why = d.tool_nest_file(&path).expect_err("refused");
    assert!(why.contains("Shared"), "{why}");
    // A family that isn't Shared but nests one brings it into the draft as well.
    let mut leg = serde_json::to_value(family(&blank(Category::Furniture, "Leg"))).expect("json");
    leg["name"] = json!("Leg");
    leg["nested"] =
        serde_json::to_value(vec![NestedFamily { name: "Chair".into(), family: family(&chair), ..Default::default() }]).expect("json");
    let holder = dir.join("Leg.bimf");
    std::fs::write(&holder, leg.to_string()).expect("written");
    assert!(d.tool_nest_file(&holder).is_err());
    assert!(d.model().families.len() == 1 && create::nested_types(&family(&d)).is_empty(), "the draft is as it was");
}

#[test]
fn what_a_nested_instance_is_moved_with_and_a_formula_refuses() {
    let mut d = blank(Category::Furniture, "Table");
    let dir = std::env::temp_dir().join(format!("rune-family-tools-nested-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("a folder");
    let path = dir.join("Leg.bimf");
    blank(Category::Furniture, "Leg").save_to(&path).expect("saved");
    d.tool_nest_file(&path).expect("nested");
    let (name, ty) = create::nested_types(&family(&d)).remove(0);
    let mut f = family(&d);
    f.nested_instances
        .push(create::nested_instance(&f, &name, &ty, create::default_work_plane(Which::Plan), [50.0, 60.0, 0.0]).expect("one"));
    edit::put(&mut d, &f).expect("put");
    let (f, values) = (family(&d), d.tool_values().expect("values"));
    let moved = edit::shift(&f, &values, &[Picked::Nested(0)], [100.0, 0.0, 0.0], false).expect("moved");
    assert!(
        matches!(moved.family.nested_instances[0].at, [Expr::Number(x), Expr::Number(y)] if (x - 150.0).abs() < 1e-6 && (y - 60.0).abs() < 1e-6)
    );
    // Turned about a point, a nested instance is no part of what Rotate takes.
    let quarter = Transform::Rotate { centre: [0.0, 0.0, 0.0], axis: [0.0, 0.0, 1.0], degrees: 90.0 };
    assert!(edit::transform(&f, &values, &[Picked::Nested(0)], quarter, false).is_err());
    // The same copied: a nested instance of its own.
    let copied = edit::shift(&f, &values, &[Picked::Nested(0)], [0.0, 100.0, 0.0], true).expect("copied");
    assert_eq!((copied.family.nested_instances.len(), copied.selected.as_slice()), (2, [Picked::Nested(1)].as_slice()));
}

fn click_with<'a>(q: P2, o: &'a Options, offset: modify::OffsetHit) -> Click<'a> {
    Click { q, shift: false, axis: None, offset, o, units: Units::default(), offset_text: "300", factor_text: "2" }
}

#[test]
fn move_and_copy_take_two_clicks_and_copy_with_multiple_goes_on() {
    let o = Options::default();
    let move_ = Tool::Move { copy: false, from: None };
    let first = modify::click(move_, &click_with(P2(300.0, 300.0), &o, None));
    assert_eq!(first, Next::Tool(Tool::Move { copy: false, from: Some(P2(300.0, 300.0)) }));
    let Next::Tool(held) = first else { panic!("a point kept") };
    let done = modify::click(held, &click_with(P2(600.0, 500.0), &o, None));
    assert_eq!(done, Next::Shift { d: P2(300.0, 200.0), copy: false, again: None });
    // Shift keeps it square: along the longer way.
    let square = Click { shift: true, ..click_with(P2(600.0, 500.0), &o, None) };
    assert_eq!(modify::click(held, &square), Next::Shift { d: P2(300.0, 0.0), copy: false, again: None });
    // Copy with Multiple: the next copy from where this one went.
    let many = Options { multiple: true, ..Options::default() };
    let copying = Tool::Move { copy: true, from: Some(P2(0.0, 0.0)) };
    let next = modify::click(copying, &click_with(P2(0.0, 500.0), &many, None));
    assert_eq!(next, Next::Shift { d: P2(0.0, 500.0), copy: true, again: Some(Tool::Move { copy: true, from: Some(P2(0.0, 500.0)) }) });
    // Escape lets the start go, then the tool.
    assert_eq!(held.back(), Some(Tool::Move { copy: false, from: None }));
    assert_eq!(held.back().and_then(|t| t.back()), None);
}

#[test]
fn rotate_mirror_scale_and_offset_come_to_what_their_clicks_say() {
    let o = Options::default();
    let centre = P2(300.0, 300.0);
    let rotating = Tool::Rotate { centre: Some(centre), start: None, placing: false };
    let Next::Tool(ray) = modify::click(rotating, &click_with(P2(700.0, 300.0), &o, None)) else { panic!("the ray") };
    match modify::click(ray, &click_with(P2(300.0, 700.0), &o, None)) {
        Next::Rotate { centre: c, degrees, copy } => assert!(c == centre && (degrees - 90.0).abs() < 1e-9 && !copy, "{degrees}"),
        other => panic!("{other:?}"),
    }
    assert!(matches!(modify::click(ray, &click_with(centre, &o, None)), Next::Said(_)), "away from the centre");
    // Place Centre moves the centre, and the ray is asked again.
    let placing = Tool::Rotate { centre: Some(centre), start: None, placing: true };
    assert_eq!(
        modify::click(placing, &click_with(P2(1.0, 2.0), &o, None)),
        Next::Tool(Tool::Rotate { centre: Some(P2(1.0, 2.0)), start: None, placing: false })
    );
    // Mirror - Pick Axis takes the axis under the click; with none, it says so. Draw Axis takes two points, copying at first.
    let pick = Tool::Mirror { draw: false, start: None };
    assert!(matches!(modify::click(pick, &click_with(centre, &o, None)), Next::Said(_)));
    let axis = Click { axis: Some((P2(0.0, 0.0), P2(0.0, 10.0))), ..click_with(centre, &o, None) };
    assert_eq!(modify::click(pick, &axis), Next::Mirror { axis: (P2(0.0, 0.0), P2(0.0, 10.0)), copy: true });
    let draw = Tool::Mirror { draw: true, start: Some(P2(0.0, 0.0)) };
    assert_eq!(modify::click(draw, &click_with(P2(0.0, 5.0), &o, None)), Next::Mirror { axis: (P2(0.0, 0.0), P2(0.0, 5.0)), copy: true });
    assert!(matches!(modify::click(draw, &click_with(P2(0.0, 0.0), &o, None)), Next::Said(_)));
    // Scale Graphical: the origin, the point measured from, where it goes; Numerical: the typed factor at the origin's click.
    let scale = Tool::Scale { origin: None, first: None };
    let Next::Tool(origin) = modify::click(scale, &click_with(P2(0.0, 0.0), &o, None)) else { panic!("the origin") };
    let Next::Tool(measured) = modify::click(origin, &click_with(P2(100.0, 0.0), &o, None)) else { panic!("the point") };
    assert_eq!(modify::click(measured, &click_with(P2(300.0, 0.0), &o, None)), Next::Scale { origin: P2(0.0, 0.0), factor: 3.0 });
    let typed = Options { numerical: true, ..Options::default() };
    assert_eq!(modify::click(scale, &click_with(P2(5.0, 5.0), &typed, None)), Next::Scale { origin: P2(5.0, 5.0), factor: 2.0 });
    let bad = Click { factor_text: "none", ..click_with(P2(5.0, 5.0), &typed, None) };
    assert!(matches!(modify::click(scale, &bad), Next::Said(why) if why.contains("none")));
    // Offset goes the typed distance toward the side clicked, off what it takes, copying at first.
    let line = (P2(0.0, 0.0), P2(1000.0, 0.0));
    let hit = Some(Ok((Picked::Plane(bimcraft_core::ids::Guid::new()), line)));
    let want = Units::default().parse("300").expect("a distance");
    match modify::click(Tool::Offset, &click_with(P2(500.0, 200.0), &o, hit)) {
        Next::Offset { by, copy, .. } => assert!(by.0.abs() < 1e-9 && (by.1 - want).abs() < 1e-9 && copy, "{by:?}"),
        other => panic!("{other:?}"),
    }
    let below = Some(Ok((Picked::Line(bimcraft_core::ids::Guid::new()), line)));
    match modify::click(Tool::Offset, &click_with(P2(500.0, -200.0), &o, below)) {
        Next::Offset { by, .. } => assert!((by.1 + want).abs() < 1e-9, "{by:?}"),
        other => panic!("{other:?}"),
    }
    assert!(matches!(modify::click(Tool::Offset, &click_with(P2(0.0, 0.0), &o, None)), Next::Said(_)));
    assert!(
        matches!(modify::click(Tool::Offset, &click_with(P2(0.0, 0.0), &o, Some(Err("a datum".into())))), Next::Said(why) if why == "a datum")
    );
}

#[test]
fn a_tool_that_cant_be_used_says_why() {
    let plane = Picked::Plane(bimcraft_core::ids::Guid::new());
    let [moving, copying, rotating, mirroring, _, scaling, offsetting] = modify::ALL;
    for tool in [moving, copying, rotating, mirroring, scaling] {
        assert!(modify::blocked(&tool, &[]).is_some_and(|why| why.contains("Select what")), "{tool:?}");
    }
    assert_eq!(modify::blocked(&offsetting, &[]), None, "Offset takes what is clicked");
    assert_eq!(modify::blocked(&moving, &[Picked::Symbol(0), Picked::Nested(0)]), None, "they move");
    assert!(modify::blocked(&rotating, &[Picked::Symbol(0), Picked::Form(0)]).is_some_and(|why| why.contains("symbols")));
    assert!(modify::blocked(&rotating, &[Picked::Dimension(bimcraft_core::ids::Guid::new())]).is_some());
    assert!(modify::blocked(&scaling, &[Picked::Form(0), plane]).is_some_and(|why| why.contains("Scale takes")));
    assert_eq!(modify::blocked(&scaling, &[plane]), None);
    assert!(modify::ALL.iter().all(|t| !modify::prompt(t, &Options::default()).is_empty() && !t.key().is_empty()));
}

#[test]
fn measure_lays_a_ruler_by_two_clicks_and_reads_it() {
    let mut m = Measuring::default();
    let units = Units::default();
    assert_eq!(m.click(P2(0.0, 0.0), Which::Plan, units), None, "the first click says nothing");
    assert_eq!(m.first, Some(P2(0.0, 0.0)));
    assert_eq!(m.click(P2(0.0, 0.0), Which::Plan, units), None, "a second click on the first lays nothing");
    let said = m.click(P2(3000.0, 4000.0), Which::Plan, units).expect("a reading");
    assert!(said.contains("53.13"), "its angle: {said}");
    let r = m.measured().expect("a ruler");
    assert!((r.length - 5000.0).abs() < 1e-6 && (r.dx - 3000.0).abs() < 1e-9 && (r.dy - 4000.0).abs() < 1e-9);
    assert!(m.first.is_none() && m.laid.is_some(), "the ruler stays on show");
    assert!(!m.escape(), "no first click to let go: the tool is put down");
    // The next first click begins another and takes the ruler off.
    m.click(P2(1.0, 1.0), Which::Plan, units);
    assert!(m.laid.is_none() && m.escape());
}

#[test]
fn a_tool_is_put_in_hand_and_put_down_a_step_at_a_time() {
    let mut d = doc();
    assert!(d.tool_modify_on(modify::ALL[0]).err().is_some_and(|why| why.contains("Select what Move takes first")));
    d.selection.apply(&[Picked::Form(0)], How::Replace);
    d.tool_modify_on(modify::ALL[0]).expect("Move");
    assert!(matches!(d.tools.hand, Some(Hand::Modify(Tool::Move { copy: false, from: None }))));
    d.tool_datum_on(false).expect("Reference Plane");
    assert!(d.selection.is_empty(), "the selection goes with Reference Plane");
    assert!(matches!(d.tools.hand, Some(Hand::Datum { line: false, first: None })));
    d.tools.hand = Some(Hand::Datum { line: false, first: Some(P2(1.0, 1.0)) });
    assert!(d.tools_escape() && matches!(d.tools.hand, Some(Hand::Datum { first: None, .. })), "the first click goes first");
    assert!(d.tools_escape() && d.tools.hand.is_none(), "then the tool");
    assert!(!d.tools_escape(), "nothing left to put down");
    d.tool_measure_on().expect("Measure");
    assert!(matches!(d.tools.hand, Some(Hand::Measure(_))));
    assert!(d.tool_component_on().is_err(), "no family is nested yet");
    // A tool in {3D} has no plan to click in.
    d.scene.on = true;
    assert!(d.tool_datum_on(true).is_err() && d.tool_modify_on(modify::ALL[6]).is_err());
}

#[test]
fn the_prompts_follow_the_tool() {
    let o = Options::default();
    let tool = Hand::Modify(Tool::Move { copy: false, from: None });
    assert!(tool.prompt(&o).contains("point to move from"));
    assert!(Hand::Datum { line: false, first: None }.prompt(&o).contains("Reference Plane"));
    assert_ne!(
        Hand::Measure(Measuring::default()).prompt(&o),
        Hand::Measure(Measuring { first: Some(P2(0.0, 0.0)), laid: None }).prompt(&o)
    );
}

#[test]
fn what_create_draws_is_the_views_and_the_work_planes() {
    use bimcraft_core::family::views::Side;
    use bimcraft_core::family::{CENTER_FRONT_BACK, CENTER_LEFT_RIGHT, PlaneRef, REF_LEVEL};
    assert_eq!(create::default_work_plane(Which::Plan), PlaneRef::Plane(REF_LEVEL));
    assert_eq!(create::default_work_plane(Which::Elevation(Side::Back)), PlaneRef::Plane(CENTER_FRONT_BACK));
    assert_eq!(create::default_work_plane(Which::Elevation(Side::Right)), PlaneRef::Plane(CENTER_LEFT_RIGHT));
    // Work Plane > Set wins over the view's own; Ref. Level, which is what none set means, leaves it.
    assert_eq!(create::work_plane(PlaneRef::Plane(CENTER_LEFT_RIGHT), Which::Plan), PlaneRef::Plane(CENTER_LEFT_RIGHT));
    assert_eq!(create::work_plane(PlaneRef::Plane(REF_LEVEL), Which::Elevation(Side::Front)), PlaneRef::Plane(CENTER_FRONT_BACK));
    for (_, key, label) in create::PARTS {
        assert!(!key.is_empty() && !label.is_empty());
    }
    // Each kind of connector is whole as made: the family takes it.
    for (kind, ..) in create::KINDS {
        let c = create::connector(kind, Category::Plumbing);
        assert_eq!(c.kind, kind);
        assert!(c.at.is_some());
    }
}
