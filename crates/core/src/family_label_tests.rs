//! A label's parts (`Label::parts`), as Revit's Edit Label lists them: each a parameter of the family with words before and
//! after its value, a sample the Family Editor shows when it has none, and a break that starts the next part on a line of its
//! own. Drawn from its parts, its `value` kept as the `{Parameter}` text an older build letters, checked, kept in a file,
//! followed by a parameter's rename, and made from an older family's `{Parameter}` text.

use serde_json::{Value, json};

use crate::engine::Session;
use crate::family::{Family, Label, LabelPart};

fn run(s: &mut Session, id: &str, p: Value) -> Value {
    s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"))
}

/// A Generic Annotation family `Tag`, its parameters a text `Drawn By` (`drawn`) and a length `Width` of 100, its one symbol
/// a label of `parts`.
fn family(drawn: &str, parts: Value) -> Value {
    json!({"name": "Tag", "category": "annotation", "types": {"Standard": {}},
           "parameters": [{"name": "Drawn By", "kind": "text", "value": drawn}, {"name": "Width", "value": 100}],
           "symbols": [{"text": {"at": [0, 0], "height": 2.5, "value": "", "parts": parts}}]})
}

/// What its one label letters for its type's values.
fn lettered(f: &Family) -> String {
    let values = f.values("Standard", &Default::default()).unwrap();
    let marks = crate::family::annotation::marks_indexed(f, &values).unwrap();
    match marks.into_iter().map(|(_, m)| m).next() {
        Some(crate::family::annotation::PaperMark::Label { text, .. }) => text,
        other => panic!("no label: {other:?}"),
    }
}

fn tag(s: &Session) -> &Family {
    &s.model.families["Tag"]
}

#[test]
fn a_label_letters_its_parts_each_with_its_prefix_and_suffix_a_break_starting_a_line() {
    let mut s = Session::new();
    let parts = json!([{"parameter": "Drawn By", "prefix": "by "}, {"parameter": "Width", "prefix": "W=", "suffix": " mm", "break": true},
                       {"parameter": "Width", "suffix": "!"}]);
    run(&mut s, "family", family("AB", parts));
    assert_eq!(lettered(tag(&s)), "by ABW=100 mm\n100!", "nothing between parts on a line but their words, the break after its part");
    // Its value is the `{Parameter}` text an older build letters the same.
    let l = tag(&s).symbols[0].text.as_ref().unwrap();
    assert_eq!(l.value, "by {Drawn By}W={Width} mm\n{Width}!");
}

#[test]
fn a_space_between_two_parts_is_one_a_suffix_or_a_prefix_says() {
    let mut s = Session::new();
    let parts = json!([{"parameter": "Drawn By", "suffix": "-"}, {"parameter": "Width", "suffix": " mm"}]);
    run(&mut s, "family", family("AB", parts));
    assert_eq!(lettered(tag(&s)), "AB-100 mm", "no space added after a suffix");
    let parts = json!([{"parameter": "Drawn By", "suffix": " "}, {"parameter": "Width"}]);
    run(&mut s, "family", family("AB", parts));
    assert_eq!(lettered(tag(&s)), "AB 100");
}

#[test]
fn a_label_an_older_build_wrote_with_a_space_between_its_parts_keeps_it_in_their_suffixes() {
    // An older build put a space between two parts on a line, and wrote its `value` so: that value says which build wrote
    // it, in a project and in a `.bimf` alike, which carries no format.
    let older = |value: &str| {
        let mut f =
            family("AB", json!([{"parameter": "Drawn By", "suffix": "-"}, {"parameter": "Width", "break": true}, {"parameter": "Width"}]));
        f["symbols"][0]["text"]["value"] = json!(value);
        f
    };
    let mut s = Session::new();
    run(&mut s, "family", older("{Drawn By}- {Width}\n{Width}"));
    let l = tag(&s).symbols[0].text.as_ref().unwrap();
    assert_eq!(lettered(tag(&s)), "AB- 100\n100", "lettered as it was");
    assert_eq!((l.parts[0].suffix.as_str(), l.parts[1].suffix.as_str(), l.parts[2].suffix.as_str()), ("- ", "", ""));
    assert_eq!(l.value, "{Drawn By}- {Width}\n{Width}");
    // Read again, it is what it is now: nothing more added.
    let mut again = tag(&s).clone();
    again.settle_labels();
    assert_eq!(again.symbols[0].text.as_ref().unwrap().parts[0].suffix, "- ");
    // A project's family too.
    let mut s = Session::new();
    run(&mut s, "family", family("AB", json!([{"parameter": "Drawn By"}, {"parameter": "Width"}])));
    let file = s.model.to_json().unwrap();
    assert!(file.contains("{Drawn By}{Width}"), "its value now");
    let back = crate::model::Model::read(&file.replace("{Drawn By}{Width}", "{Drawn By} {Width}")).unwrap().0;
    let l = back.families["Tag"].symbols[0].text.as_ref().unwrap();
    assert_eq!(l.parts[0].suffix, " ");
    assert_eq!(l.value, "{Drawn By} {Width}");
}

#[test]
fn a_part_with_no_value_is_left_out_and_the_family_editor_shows_its_sample_else_its_parameters_name() {
    let mut s = Session::new();
    let parts = json!([{"parameter": "Drawn By", "prefix": "by ", "sample": "XY"}, {"parameter": "Width", "suffix": " mm"}]);
    run(&mut s, "family", family("", parts));
    assert_eq!(lettered(tag(&s)), "100 mm", "nothing drawn of a part whose parameter says nothing, its prefix too");
    let mut sampled = tag(&s).clone();
    sampled.samples = true;
    assert_eq!(lettered(&sampled), "by XYWidth mm", "in the Family Editor, as Revit's: its sample, else its parameter's name");
    // Samples are the editor's alone: never in a file.
    assert!(!serde_json::to_string(&sampled).unwrap().contains("samples"));
}

#[test]
fn a_label_of_no_parameter_says_label_in_the_family_editor_so_it_can_be_seen_and_picked() {
    let mut s = Session::new();
    run(&mut s, "family", family("AB", json!([])));
    assert_eq!(lettered(tag(&s)), "", "in a project, nothing");
    let mut sampled = tag(&s).clone();
    sampled.samples = true;
    assert_eq!(lettered(&sampled), "<Label>");
}

#[test]
fn a_labels_parts_are_checked() {
    let mut s = Session::new();
    let e = s.execute("family", &family("AB", json!([{"parameter": "Drawn"}]))).unwrap_err();
    assert!(e.contains("Drawn") && e.contains("Drawn By"), "a parameter the family hasn't, with those it has: {e}");
    let e = s.execute("family", &family("AB", json!([{"parameter": "Width", "prefix": "{x"}]))).unwrap_err();
    assert!(e.contains("brace"), "{e}");
    let e = s.execute("family", &family("AB", json!([{"parameter": "Width", "suffix": "a\u{7}"}]))).unwrap_err();
    assert!(e.contains("suffix"), "{e}");
    let many: Vec<Value> = (0..33).map(|_| json!({"parameter": "Width"})).collect();
    let e = s.execute("family", &family("AB", json!(many))).unwrap_err();
    assert!(e.contains("32"), "{e}");
    let e = s.execute("family", &family("AB", json!([{"parameter": "Width", "prefx": "x"}]))).unwrap_err();
    assert!(e.contains("prefx"), "a misspelled field: {e}");
    assert!(!s.model.families.contains_key("Tag"));
}

#[test]
fn a_labels_parts_are_kept_in_a_file_and_follow_a_parameters_rename() {
    let mut s = Session::new();
    run(
        &mut s,
        "family",
        family("AB", json!([{"parameter": "Drawn By", "prefix": "by ", "sample": "XY", "break": true}, {"parameter": "Width"}])),
    );
    let back = crate::model::Model::read(&s.model.to_json().unwrap()).unwrap().0;
    assert_eq!(back.families["Tag"].symbols[0].text, tag(&s).symbols[0].text);
    let mut f = tag(&s).clone();
    f.rename_parameter("Drawn By", "Author");
    let l = f.symbols[0].text.as_ref().unwrap();
    assert_eq!(l.parts[0].parameter, "Author");
    assert_eq!(l.value, "by {Author}\n{Width}");
}

#[test]
fn an_older_familys_parameter_text_is_read_as_parts_where_it_says_the_same() {
    let parts = Label::parts_of("by {Drawn By} W={Width} mm\n{Width}!").unwrap();
    assert_eq!(
        parts,
        vec![
            LabelPart { parameter: "Drawn By".into(), prefix: "by ".into(), suffix: " ".into(), ..LabelPart::default() },
            LabelPart { parameter: "Width".into(), prefix: "W=".into(), suffix: " mm".into(), line_break: true, ..LabelPart::default() },
            LabelPart { parameter: "Width".into(), suffix: "!".into(), ..LabelPart::default() },
        ]
    );
    assert_eq!(Label::parts_of("{Width}").unwrap(), vec![LabelPart { parameter: "Width".into(), ..LabelPart::default() }]);
    // Words between two parts: the first's suffix up to and with the space (or up to the line's end), the rest the next
    // one's prefix.
    assert_eq!(
        Label::parts_of("{A} and {B}").unwrap(),
        vec![
            LabelPart { parameter: "A".into(), suffix: " ".into(), ..LabelPart::default() },
            LabelPart { parameter: "B".into(), prefix: "and ".into(), ..LabelPart::default() }
        ]
    );
    // Two run together are two parts with nothing between them.
    assert_eq!(
        Label::parts_of("{A}{B}").unwrap(),
        vec![LabelPart { parameter: "A".into(), ..LabelPart::default() }, LabelPart { parameter: "B".into(), ..LabelPart::default() }]
    );
    // What parts can't say the same is left a text: no parameter, a blank line between two.
    assert_eq!(Label::parts_of("plain words"), None);
    assert_eq!(Label::parts_of("{A}\n\n{B}"), None);
}

/// A Generic Annotation family `Box` of one text at [10, 20] of `text`'s fields over its own.
fn boxed(text: Value) -> Value {
    let mut t = json!({"at": [10, 20], "height": 2.5, "value": "Hello"});
    t.as_object_mut().unwrap().extend(text.as_object().unwrap().clone());
    json!({"name": "Box", "category": "annotation", "types": {"Standard": {}}, "symbols": [{"text": t}]})
}

#[test]
fn a_texts_box_stands_on_its_point_as_its_align_and_vertical_align_say_and_turns_with_it() {
    use crate::family::annotation::{text_box, text_box_point};
    use crate::family::{Align, VAlign};
    use crate::geom::P2;
    let at = P2(10.0, 20.0);
    let near = |a: [P2; 4], b: [(f64, f64); 4]| a.iter().zip(b).all(|(p, (x, y))| (p.0 - x).abs() < 1e-9 && (p.1 - y).abs() < 1e-9);
    // Left and top: its top left corner on the point.
    assert!(near(text_box(at, Align::Left, VAlign::Top, 40.0, 8.0, 0.0), [(10.0, 12.0), (50.0, 12.0), (50.0, 20.0), (10.0, 20.0)]));
    // Centre and middle: its middle on it.
    assert!(near(text_box(at, Align::Center, VAlign::Middle, 40.0, 8.0, 0.0), [(-10.0, 16.0), (30.0, 16.0), (30.0, 24.0), (-10.0, 24.0)]));
    // Right and bottom: its bottom right corner on it.
    assert!(near(text_box(at, Align::Right, VAlign::Bottom, 40.0, 8.0, 0.0), [(-30.0, 20.0), (10.0, 20.0), (10.0, 28.0), (-30.0, 28.0)]));
    // Turned a quarter about its point.
    assert!(near(text_box(at, Align::Left, VAlign::Bottom, 40.0, 8.0, 90.0), [(10.0, 20.0), (10.0, 60.0), (2.0, 60.0), (2.0, 20.0)]));
    // And the point found again from the box.
    let p = text_box_point(Align::Right, VAlign::Middle, [-30.0, 16.0], [10.0, 24.0]);
    assert!((p.0 - 10.0).abs() < 1e-9 && (p.1 - 20.0).abs() < 1e-9);
}

#[test]
fn a_texts_box_is_kept_checked_and_snapped_to_by_its_sides_and_corners() {
    let mut s = Session::new();
    run(&mut s, "family", boxed(json!({"wrap": 40, "box_height": 8, "valign": "top"})));
    let f = &s.model.families["Box"];
    let l = f.symbols[0].text.as_ref().unwrap();
    assert_eq!(l.box_height, Some(crate::family::Expr::Number(8.0)));
    let back = crate::model::Model::read(&s.model.to_json().unwrap()).unwrap().0;
    assert_eq!(back.families["Box"].symbols[0].text, f.symbols[0].text, "kept in a file");
    // Its sides are a closed rectangle a point snaps to; its point is still an anchor.
    let values = f.values("Standard", &Default::default()).unwrap();
    let shapes = f.snap_shapes(&values).unwrap();
    let rect = shapes.iter().find_map(|(_, sh)| match sh {
        crate::family::SnapShape::Curve(crate::curves::Curve::Poly { points, closed: true, .. }) => Some(points.clone()),
        _ => None,
    });
    let rect = rect.expect("its box");
    assert_eq!(rect.len(), 4);
    assert!(rect.iter().any(|p| (p.0 - 50.0).abs() < 1e-9 && (p.1 - 12.0).abs() < 1e-9), "{rect:?}");
    assert!(shapes.iter().any(|(_, sh)| matches!(sh, crate::family::SnapShape::Anchor(_))));
    // What the family takes reaches its box's corners.
    let [lo, hi] = crate::family::annotation::bounds(&s.model, f, &values).unwrap().unwrap();
    assert!(lo.1 <= 12.0 + 1e-9 && hi.0 >= 50.0 - 1e-9, "{lo:?} {hi:?}");
    // A box of no height is refused, as a wrap of none is.
    let e = s.execute("family", &boxed(json!({"wrap": 40, "box_height": 0}))).unwrap_err();
    assert!(e.contains("height above zero"), "{e}");
}
