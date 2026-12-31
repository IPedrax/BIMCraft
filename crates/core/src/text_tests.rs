//! Text notes and their types, driven through commands as a front end drives them: the types, the fonts, the parts of
//! a note bold, italic or underlined, a file from before text types, and what is drawn (pixels of the PNG).

use serde_json::{Value, json};

use crate::engine::Session;
use crate::geom::P2;
use crate::model::{Element, Id, LeaderKind, Model, Note};
use crate::render::{self, Prim, View};
use crate::text::flow;
use crate::text::paragraphs::{self, ParagraphFormat};

fn run(s: &mut Session, c: &str, p: Value) -> Value {
    s.execute(c, &p).unwrap_or_else(|e| panic!("{c} {p}: {e}"))
}

fn err(s: &mut Session, c: &str, p: Value) -> String {
    s.execute(c, &p).err().unwrap_or_else(|| panic!("{c} {p} was accepted"))
}

fn id_of(v: &Value) -> Id {
    v["id"].as_u64().unwrap_or_else(|| panic!("no id in {v}"))
}

fn note(s: &Session, id: Id) -> Note {
    match s.model.elements.get(id) {
        Some(Element::Text(n)) => n.clone(),
        e => panic!("{id} is {e:?}"),
    }
}

/// How many dark pixels the plan of the first level draws at 0.1 px a mm round its middle (at 1 : 100, a 5 mm capital
/// is 50 px high), and the leftmost and rightmost of them.
fn ink(m: &Model) -> (usize, u32, u32) {
    let view = View { angle: 0.0, scale: 0.1, cx: 0.0, cy: 0.0, width: 800, height: 400 };
    let d = render::draw(m, 100_000, view);
    let pm = tiny_skia::Pixmap::decode_png(&render::png(&d).unwrap()).unwrap();
    let (mut n, mut lo, mut hi) = (0, u32::MAX, 0);
    for (i, p) in pm.pixels().iter().enumerate() {
        if u32::from(p.red()) + u32::from(p.green()) + u32::from(p.blue()) < 300 {
            n += 1;
            let x = i as u32 % pm.width();
            (lo, hi) = (lo.min(x), hi.max(x));
        }
    }
    (n, lo, hi)
}

/// A session whose plan holds one note saying `text` at the plan's middle, at 1:100, of `type`.
fn with_note(text: &str, kind: &str, more: Value) -> (Session, Id) {
    let mut s = Session::new();
    let mut p = json!({"text": text, "at": [-3000, 500], "type": kind});
    if let (Some(p), Some(more)) = (p.as_object_mut(), more.as_object()) {
        p.extend(more.clone());
    }
    let id = id_of(&run(&mut s, "text", p));
    (s, id)
}

#[test]
fn a_project_starts_with_text_types_that_are_library_entries_and_text_type_makes_renames_and_deletes_them() {
    let mut s = Session::new();
    let listed = run(&mut s, "text_type", json!({}));
    assert_eq!(listed["types"].as_object().unwrap().keys().collect::<Vec<_>>(), ["2.5mm", "3.5mm", "5mm", "BIMCraft Lettering 2.6mm"]);
    let fonts: Vec<&str> = listed["fonts"].as_array().unwrap().iter().filter_map(Value::as_str).collect();
    for f in ["Arial", "IBM Plex Sans", "IBM Plex Mono", "BIMCraft Lettering"] {
        assert!(fonts.contains(&f), "{f} in {fonts:?}");
    }
    assert_eq!(listed["types"]["2.5mm"]["font"], "Arial", "the default font");
    assert!(listed["drawn_with"]["2.5mm"].is_string());
    // A new one, from another, in another font with a border.
    let t = run(&mut s, "text_type", json!({"name": "Title", "like": "5mm", "font": "ibm plex mono", "bold": true, "border": true}));
    assert_eq!(
        (t["type"]["size"].as_f64(), t["type"]["font"].as_str(), t["type"]["border"].as_bool()),
        (Some(5.0), Some("IBM Plex Mono"), Some(true))
    );
    assert!(s.model.library.id(&crate::library::Kind::TextType, "Title").is_some(), "a text type is a library entry");
    let n = id_of(&run(&mut s, "text", json!({"text": "Hall", "at": [0, 0], "type": "Title"})));
    // Its notes follow a rename; it can't go while one is of it.
    run(&mut s, "text_type", json!({"name": "Title", "rename": "Heading"}));
    assert_eq!(note(&s, n).type_name, "Heading");
    assert!(err(&mut s, "text_type", json!({"name": "Heading", "delete": true})).contains(&n.to_string()));
    // A file names it by GUID, and opens with it.
    let file = s.model.to_json().unwrap();
    let guid = s.model.library.guid(&crate::library::Kind::TextType, "Heading").unwrap().to_string();
    assert!(file.contains(&guid));
    let (opened, left_out) = Model::read(&file).unwrap();
    assert!(left_out.is_empty(), "{left_out:?}");
    assert_eq!(opened.elements.get(n).map(|e| matches!(e, Element::Text(t) if t.type_name == "Heading")), Some(true));
    for (p, what) in [
        (json!({"name": "X", "font": "No Such Font Zq"}), "no font `No Such Font Zq`"),
        (json!({"name": "X", "size": 0}), "size"),
        (json!({"name": "X", "width_factor": 20}), "width factor"),
        (json!({"name": "X", "border_offset": -1}), "border offset"),
        (json!({"name": "X", "border_pen": 17}), "pen"),
        (json!({"name": "X", "leader_arrowhead": "harpoon"}), "harpoon"),
        (json!({"name": "X", "arrowhead_size": 51}), "arrowhead size"),
        (json!({"name": "X", "arrowhead_size": -1}), "arrowhead size"),
        (json!({"name": "X", "like": "Nope"}), "Nope"),
        (json!({"name": "2.5mm", "rename": "3.5mm"}), "already"),
        (json!({"name": "X", "colour": "#ff0000"}), "colour"),
    ] {
        let e = err(&mut s, "text_type", p.clone());
        assert!(e.contains(what), "{p}: {e}");
    }
}

#[test]
fn text_type_usage_counts_notes_and_family_fallback_labels_and_rename_follows_them() {
    let mut s = Session::new();
    let note_id = id_of(&run(&mut s, "text", json!({"text": "Note", "at": [0, 0], "type": "2.5mm"})));
    run(
        &mut s,
        "family",
        json!({"name": "Tag", "category": "annotation", "types": {"Standard": {}},
               "symbols": [{"text": {"at": [0, 0], "height": 2.5, "value": "A", "text_type": "2.5mm"}}]}),
    );
    run(
        &mut s,
        "family",
        json!({"name": "Own", "category": "annotation", "types": {"Standard": {}},
               "text_types": {"3.5mm": {"size": 4.0}},
               "symbols": [{"text": {"at": [0, 0], "height": 4, "value": "B", "text_type": "3.5mm"}}]}),
    );
    let listed = run(&mut s, "text_type", json!({}));
    assert_eq!(listed["usage"]["2.5mm"]["notes"], json!([note_id]));
    assert_eq!(listed["usage"]["2.5mm"]["families"], json!([{"family": "Tag", "symbol": 0}]));
    assert_eq!(listed["usage"]["5mm"], json!({"notes": [], "views": [], "families": []}));
    assert_eq!(listed["usage"]["3.5mm"]["families"], json!([]), "a family's own type is not the project's");
    run(&mut s, "text_type", json!({"name": "2.5mm", "rename": "Small"}));
    assert_eq!(note(&s, note_id).type_name, "Small");
    assert_eq!(s.model.families["Tag"].symbols[0].text.as_ref().and_then(|l| l.text_type.as_deref()), Some("Small"));
    assert_eq!(s.model.families["Own"].symbols[0].text.as_ref().and_then(|l| l.text_type.as_deref()), Some("3.5mm"));
    assert!(!s.model.text_types.contains_key("2.5mm"));
    assert_eq!(s.model.check(), Ok(()));
}

#[test]
fn text_type_delete_refuses_notes_and_family_labels_without_changing_the_model_and_unused_ones_undo() {
    let mut s = Session::new();
    let note_id = id_of(&run(&mut s, "text", json!({"text": "Note", "at": [0, 0], "type": "2.5mm"})));
    let e = err(&mut s, "text_type", json!({"name": "2.5mm", "delete": true}));
    assert!(e.contains(&note_id.to_string()) && e.contains("note"), "{e}");
    assert!(s.model.text_types.contains_key("2.5mm"));
    assert_eq!(note(&s, note_id).type_name, "2.5mm");
    run(
        &mut s,
        "family",
        json!({"name": "Tag", "category": "annotation", "types": {"Standard": {}},
               "symbols": [{"text": {"at": [0, 0], "height": 2.5, "value": "A", "text_type": "3.5mm"}}]}),
    );
    let e = err(&mut s, "text_type", json!({"name": "3.5mm", "delete": true}));
    assert!(e.contains("Tag") && e.contains("symbol 0"), "{e}");
    assert!(s.model.text_types.contains_key("3.5mm"));
    run(&mut s, "text_type", json!({"name": "Spare", "like": "5mm", "size": 7.0}));
    assert_eq!(run(&mut s, "text_type", json!({"name": "Spare", "delete": true}))["deleted"], "Spare");
    assert!(!s.model.text_types.contains_key("Spare"));
    run(&mut s, "undo", json!({}));
    assert!(s.model.text_types.get("Spare").is_some_and(|t| t.size == 7.0));
}

#[test]
fn text_type_checks_names_and_refuses_writes_under_a_built_in_standard() {
    let mut s = Session::new();
    let before = s.model.text_types.clone();
    for (p, why) in [
        (json!({"name": "2.5mm", "rename": "   "}), "needs a name"),
        (json!({"name": "2.5mm", "rename": "bad\nname"}), "one line"),
        (json!({"name": "bad\tname"}), "one line"),
    ] {
        let e = err(&mut s, "text_type", p.clone());
        assert!(e.contains(why), "{p}: {e}");
        assert_eq!(s.model.text_types, before);
    }
    run(&mut s, "standard", json!({"set": "nbr"}));
    assert!(s.model.standard_locked());
    for p in [json!({"name": "2.5mm", "size": 3.0}), json!({"name": "2.5mm", "delete": true}), json!({"name": "New", "like": "2.5mm"})] {
        let e = err(&mut s, "text_type", p.clone());
        assert!(e.contains("read-only"), "{p}: {e}");
    }
}

#[test]
fn a_note_is_of_a_type_and_its_runs_override_its_formatting_where_it_lets_them() {
    let mut s = Session::new();
    let n = id_of(&run(&mut s, "text", json!({"text": "Bold and plain", "at": [0, 0]})));
    assert_eq!(note(&s, n).type_name, "2.5mm", "the type a new note gets");
    assert!(err(&mut s, "text", json!({"text": "x", "at": [0, 0], "size": 3})).contains("text type"));
    assert!(err(&mut s, "text", json!({"text": "x", "at": [0, 0], "type": "Nope"})).contains("2.5mm"));
    assert!(err(&mut s, "text", json!({"text": "x", "at": [0, 0], "runs": [{"from": 0, "to": 9, "bold": true}]})).contains("run 0"));
    let runs = json!([{"from": 0, "to": 4, "bold": true}]);
    run(&mut s, "modify", json!({"id": n, "override_format": true, "runs": runs}));
    // A new type keeps them; so does new text, on what didn't change.
    run(&mut s, "modify", json!({"id": n, "type": "5mm"}));
    assert_eq!(serde_json::to_value(&note(&s, n).runs).unwrap(), runs);
    run(&mut s, "modify", json!({"id": n, "text": "Very Bold and plain"}));
    let r = note(&s, n).runs;
    assert_eq!((r[0].from, r[0].to), (5, 9), "the bold word moved along with what came before it");
    // Lines and every character count: a note in Hungarian, Greek and Cyrillic.
    let u = id_of(&run(&mut s, "text", json!({"text": "Árvíztűrő\nΣ Ж", "at": [0, 0], "runs": [{"from": 10, "to": 11, "italic": true}]})));
    assert_eq!(note(&s, u).runs[0].from, 10);
    let e = s.execute("elements", &json!({"ids": [u]})).unwrap();
    assert!(e.to_string().contains("Árvíztűrő"), "{e}");
}

#[test]
fn a_file_from_before_text_types_gives_each_note_a_type_of_its_size() {
    let mut s = Session::new();
    let a = id_of(&run(&mut s, "text", json!({"text": "A", "at": [0, 0]})));
    let b = id_of(&run(&mut s, "text", json!({"text": "B", "at": [0, 0]})));
    let c = id_of(&run(&mut s, "text", json!({"text": "C", "at": [0, 0]})));
    let mut file: Value = serde_json::from_str(&s.model.to_json().unwrap()).unwrap();
    // As 0.9 wrote a project: format 7, no text types or tag types, notes with their sizes (one at the default, which a note
    // left out).
    file["format"] = json!(7);
    for key in ["text_types", "tag_types", "tag_defaults"] {
        file.as_object_mut().unwrap().remove(key);
    }
    let library = file["library"].as_object_mut().unwrap();
    library.retain(|_, v| !v.to_string().contains("text-type") && !v.to_string().contains("tag-type"));
    for (id, size) in [(a, None), (b, Some(3.5)), (c, Some(4.0))] {
        let e = file["elements"][id.to_string()].as_object_mut().unwrap();
        e.remove("type");
        if let Some(size) = size {
            e.insert("size".into(), json!(size));
        }
    }
    let (m, left_out) = Model::read(&file.to_string()).unwrap();
    assert!(left_out.is_empty(), "{left_out:?}");
    let kind = |id: Id| match m.elements.get(id) {
        Some(Element::Text(n)) => (n.type_name.clone(), n.size),
        _ => panic!(),
    };
    assert_eq!([kind(a), kind(b), kind(c)], [("2.5mm".into(), None), ("3.5mm".into(), None), ("4mm".into(), None)]);
    assert_eq!(m.text_types["4mm"].size, 4.0);
    assert_eq!(m.check(), Ok(()));
    assert!(m.library_in_step());
}

#[test]
fn a_note_is_drawn_in_its_types_font_size_and_weight_and_its_bold_runs_draw_heavier() {
    let (plain, _) = with_note("Heavy text", "5mm", json!({}));
    let (bold, _) = with_note("Heavy text", "5mm", json!({"override_format": true, "runs": [{"from": 0, "to": 5, "bold": true}]}));
    let (ignored, _) = with_note("Heavy text", "5mm", json!({"runs": [{"from": 0, "to": 5, "bold": true}]}));
    let (small, _) = with_note("Heavy text", "2.5mm", json!({}));
    let (p, b, i, sm) = (ink(&plain.model), ink(&bold.model), ink(&ignored.model), ink(&small.model));
    assert!(p.0 > 200, "{p:?}");
    assert!(b.0 > p.0 * 11 / 10, "bold draws heavier: {} against {}", b.0, p.0);
    assert_eq!(i, p, "runs do nothing until the note overrides its formatting");
    assert!(sm.0 < p.0 / 2 && sm.2 - sm.1 < (p.2 - p.1) * 2 / 3, "half the size: {sm:?} against {p:?}");
    // Underlined, a line under it; in the stroke lettering, other letters.
    let (under, _) = with_note("Heavy text", "5mm", json!({"override_format": true, "runs": [{"from": 0, "to": 10, "underline": true}]}));
    assert!(ink(&under.model).0 > p.0 + 100);
    let (mut lettered, n) = with_note("Heavy text", "5mm", json!({}));
    run(&mut lettered, "text_type", json!({"name": "5mm", "font": "BIMCraft Lettering"}));
    assert_ne!(ink(&lettered.model), p);
    // A border round it, which a leader starts from.
    let (mut boxed, _) = with_note("Heavy text", "5mm", json!({}));
    run(&mut boxed, "text_type", json!({"name": "5mm", "border": true, "border_offset": 2}));
    let x = ink(&boxed.model);
    assert!(x.0 > p.0 && x.1 < p.1 && x.2 > p.2, "a box round it, past its letters: {x:?} against {p:?}");
    assert!(note(&lettered, n).text == "Heavy text");
}

#[test]
fn an_opaque_text_type_hides_what_its_notes_cross_and_a_transparent_one_does_not() {
    // A thick line through the note's middle, drawn before it.
    let drawn = |types: Value| {
        let (mut s, n) = with_note("Heavy text", "5mm", json!({}));
        let size = render::note_layout(&s.model, &note(&s, n)).height * 100.0;
        run(&mut s, "text_type", types);
        run(&mut s, "detail_line", json!({"points": [[-3800, 500.0 - size / 2.0], [3800, 500.0 - size / 2.0]]}));
        (ink(&s.model), s)
    };
    let (clear, s) = drawn(json!({"name": "5mm"}));
    let kept = serde_json::to_value(&s.model.text_types["5mm"]).unwrap();
    assert!(kept.get("background").is_none(), "transparent is left out of a file: {kept}");
    let (opaque, s) = drawn(json!({"name": "5mm", "background": "opaque"}));
    assert!(opaque.0 < clear.0, "the line stops at the note: {opaque:?} against {clear:?}");
    assert_eq!((opaque.1, opaque.2), (clear.1, clear.2), "and shows on both sides of it");
    // A file keeps it, a copy starts with it, and a wrong word is refused.
    let (back, left_out) = Model::read(&s.model.to_json().unwrap()).unwrap();
    assert!(left_out.is_empty(), "{left_out:?}");
    assert_eq!(back.text_types["5mm"].background, crate::dims::Background::Opaque);
    let mut s = s;
    let copy = run(&mut s, "text_type", json!({"name": "Copy", "like": "5mm"}));
    assert_eq!(copy["type"]["background"], "opaque");
    assert!(err(&mut s, "text_type", json!({"name": "5mm", "background": "solid"})).contains("background"));
}

#[test]
fn an_opaque_note_on_a_sheet_hides_a_line_drawn_after_it() {
    let mut s = Session::new();
    run(&mut s, "sheet", json!({"number": "A1", "name": "Notes", "title_block": "none"}));
    run(&mut s, "text_type", json!({"name": "5mm", "background": "opaque"}));
    let n = id_of(&run(&mut s, "text", json!({"view": "A1", "text": "Heavy text", "at": [100, 100], "type": "5mm"})));
    let line = id_of(&run(&mut s, "detail_line", json!({"view": "A1", "start": [90, 97], "end": [200, 97]})));
    let d = crate::sheet::draw(&s.model, s.model.sheets()[0]).unwrap();
    let at = |id: Id, paper: bool| {
        d.prims
            .iter()
            .zip(&d.owners)
            .position(|(p, o)| *o == Some(id) && matches!(p, Prim::Fill { color, .. } if *color == render::PAPER) == paper)
    };
    let (line, behind, text) = (at(line, false).unwrap(), at(n, true).unwrap(), at(n, false).unwrap());
    assert!(line < behind && behind < text, "the line {line}, the note's background {behind}, its text {text}");
}

#[test]
fn letters_no_font_has_are_question_marks_and_every_other_one_is_drawn() {
    let (hungarian, _) = with_note("őű", "5mm", json!({}));
    // Of the last private-use plane: no font has them.
    let (unknown, _) = with_note("\u{10FFFD}\u{10FFFD}", "5mm", json!({}));
    let (mut asked, n) = with_note("??", "5mm", json!({}));
    run(&mut asked, "text_type", json!({"name": "Lettered", "font": "BIMCraft Lettering", "size": 5}));
    run(&mut asked, "modify", json!({"id": n, "type": "Lettered"}));
    assert_eq!(ink(&unknown.model), ink(&asked.model), "drawn as the lettering's question mark");
    assert_ne!(ink(&hungarian.model), ink(&unknown.model));
    assert!(ink(&hungarian.model).0 > 50);
}

#[test]
fn a_notes_frame_turns_its_layout_into_the_drawing_and_back() {
    let (s, n) = with_note("Turned\nnote", "5mm", json!({"angle": 30}));
    let view = View { angle: 0.0, scale: 0.1, cx: 0.0, cy: 0.0, width: 800, height: 400 };
    let d = render::draw(&s.model, 100_000, view);
    let n = note(&s, n);
    let f = d.note_frame(&n);
    let layout = render::note_layout(&s.model, &n);
    let (x, y) = (layout.lines[1].chars[2].x, layout.lines[1].baseline);
    let back = f.mm(f.px((x, y)));
    assert!((back.0 - x).abs() < 1e-3 && (back.1 - y).abs() < 1e-3, "{back:?}");
    assert_eq!(layout.index_at(back), layout.lines[1].chars[2].index);
}

/// The last line a note draws, past its lettering and its border: its leader.
fn leader_line(s: &Session, id: Id) -> (render::Drawing, Vec<(f32, f32)>) {
    let view = View { scale: 0.1, cx: 0.0, cy: 0.0, width: 800, height: 400, angle: 0.0 };
    let d = render::draw(&s.model, 100_000, view);
    let pts = d
        .prims
        .iter()
        .zip(&d.owners)
        .filter(|(_, o)| **o == Some(id))
        .filter_map(|(p, _)| match p {
            render::Prim::Line { pts, .. } => Some(pts.clone()),
            _ => None,
        })
        .next_back()
        .unwrap_or_else(|| panic!("{id} draws no leader"));
    (d, pts)
}

#[test]
fn one_note_keeps_its_leaders_and_their_elbows_as_the_text_moves() {
    let (mut s, id) = with_note("Seal", "2.5mm", json!({"at": [50, 100], "leaders": [[0, 0], [400, 0]], "leader_kind": "two_segment"}));
    let ends = |s: &Session| crate::commands::element_json(&s.model, id)["leaders"].clone();
    assert_eq!(ends(&s), json!([[0.0, 0.0], [400.0, 0.0]]));
    let leaders = json!([{"end": [0.0, 0.0], "elbow": [20.0, 90.0]}, {"end": [400.0, 0.0], "elbow": [350.0, 80.0]}]);
    run(&mut s, "modify", json!({"id": id, "leaders": leaders}));
    run(&mut s, "modify", json!({"id": id, "text": "Seal both ends"}));
    run(&mut s, "move", json!({"ids": [id], "by": [20, 10]}));
    assert_eq!(note(&s, id).at, P2(70.0, 110.0));
    assert_eq!(ends(&s), leaders);
    let model = Model::from_json(&s.model.to_json().unwrap()).unwrap();
    assert_eq!(crate::commands::element_json(&model, id)["leaders"], leaders);
    // Both paths are owned by the same editable note, each with its own shoulder and arrowhead.
    let view = View { scale: 1.0, cx: 200.0, cy: 50.0, width: 800, height: 600, angle: 0.0 };
    let d = render::draw(&model, 100000, view);
    let paths: Vec<_> = d
        .prims
        .iter()
        .zip(&d.owners)
        .filter_map(|(prim, who)| match prim {
            Prim::Line { pts, closed: false, .. } if *who == Some(id) && pts.len() == 3 => Some((pts[1], pts[2])),
            _ => None,
        })
        .collect();
    assert_eq!(paths, [(view.px(P2(20.0, 90.0)), view.px(P2(0.0, 0.0))), (view.px(P2(350.0, 80.0)), view.px(P2(400.0, 0.0)))]);
    let (fills, _) = heads(&s, id);
    let (drawn, _) = leader_line(&s, id);
    let tips: Vec<_> = fills.iter().rev().take(2).map(|ring| (ring.len(), ring[0])).collect();
    assert_eq!(tips, [(3, drawn.view.px(P2(400.0, 0.0))), (3, drawn.view.px(P2(0.0, 0.0)))]);
    let copy = run(&mut s, "copy", json!({"ids": [id], "by": [5, 15]}))["ids"][0].as_u64().unwrap();
    let moved = crate::commands::element_json(&s.model, copy);
    assert_eq!(moved["leaders"], json!([{"end": [5.0, 15.0], "elbow": [25.0, 105.0]}, {"end": [405.0, 15.0], "elbow": [355.0, 95.0]}]));
    assert_eq!(ends(&s), leaders);
    run(&mut s, "undo", json!({}));
    assert!(s.model.elements.get(copy).is_none());
    run(&mut s, "undo", json!({}));
    assert_eq!(note(&s, id).at, P2(50.0, 100.0));
}

/// A note's text moved on its own leaves the tip of its leader on what it points to, whichever way the leader runs. What is
/// copied, turned or moved with others goes whole.
#[test]
fn a_notes_single_leader_stays_on_its_target_as_the_text_moves() {
    for kind in ["straight", "two_segment", "curved"] {
        let (mut s, id) = with_note("Seal", "2.5mm", json!({"at": [80, 100], "leader": [400, 0], "leader_kind": kind}));
        run(&mut s, "move", json!({"ids": [id], "by": [20, 10]}));
        assert_eq!((note(&s, id).at, note(&s, id).leader), (P2(100.0, 110.0), Some(P2(400.0, 0.0))), "{kind}");
        run(&mut s, "undo", json!({}));
        assert_eq!((note(&s, id).at, note(&s, id).leader), (P2(80.0, 100.0), Some(P2(400.0, 0.0))), "{kind}");
        let copy = run(&mut s, "copy", json!({"ids": [id], "by": [5, 15]}))["ids"][0].as_u64().unwrap();
        assert_eq!(note(&s, copy).leader, Some(P2(405.0, 15.0)), "{kind}");
        run(&mut s, "move", json!({"ids": [id, copy], "by": [1, 2]}));
        assert_eq!(note(&s, id).leader, Some(P2(401.0, 2.0)), "{kind}");
        run(&mut s, "rotate", json!({"ids": [id], "about": [0, 0], "angle": 180}));
        assert!(note(&s, id).leader.unwrap().dist(P2(-401.0, -2.0)) < 0.01, "{kind}");
    }
}

/// A straight leader given an elbow runs straight to it and straight on to its target, the note's others staying as they are.
/// A note whose leaders are made straight loses the elbows they had.
#[test]
fn a_straight_leader_bends_at_its_elbow() {
    let (mut s, id) = with_note("Seal", "2.5mm", json!({"leader": [3000, 1500]}));
    let (_, straight) = leader_line(&s, id);
    assert_eq!(straight.len(), 2);
    run(&mut s, "modify", json!({"id": id, "leaders": [{"end": [3000, 1500], "elbow": [1000, 200]}]}));
    assert_eq!(note(&s, id).leader_kind, LeaderKind::Straight);
    let (d, bent) = leader_line(&s, id);
    assert_eq!(bent[1..], [d.view.px(P2(1000.0, 200.0)), d.view.px(P2(3000.0, 1500.0))]);
    run(&mut s, "modify", json!({"id": id, "leaders": [{"end": [3000, 1500], "elbow": [1000, 200]}, [3000, -1500]]}));
    let (d, other) = leader_line(&s, id);
    assert_eq!((other.len(), other[1]), (2, d.view.px(P2(3000.0, -1500.0))));
    // Saying it is straight again changes nothing, nor does another way to run.
    run(&mut s, "modify", json!({"id": id, "leader_kind": "straight", "text": "Seals"}));
    assert_eq!(note(&s, id).leaders[0].elbow(), Some(P2(1000.0, 200.0)));
    run(&mut s, "modify", json!({"id": id, "leader_kind": "curved"}));
    assert_eq!(note(&s, id).leaders[0].elbow(), Some(P2(1000.0, 200.0)));
    run(&mut s, "modify", json!({"id": id, "leader_kind": "straight"}));
    let n = note(&s, id);
    assert_eq!(
        n.leaders.iter().map(|l| (l.end(), l.elbow())).collect::<Vec<_>>(),
        [(P2(3000.0, 1500.0), None), (P2(3000.0, -1500.0), None)]
    );
}

/// A curved leader given an elbow is an arc through it, which stays there as the text moves.
#[test]
fn a_curved_leader_passes_through_its_elbow() {
    let leaders = json!([{"end": [3000, 1500], "elbow": [1500, -800]}]);
    let (mut s, id) = with_note("Seal", "2.5mm", json!({"leaders": leaders, "leader_kind": "curved"}));
    for _ in 0..2 {
        let (d, arc) = leader_line(&s, id);
        let at = d.view.px(P2(1500.0, -800.0));
        let middle = arc[arc.len() / 2];
        assert!((middle.0 - at.0).hypot(middle.1 - at.1) < 0.01, "{middle:?}, not {at:?}");
        assert_eq!(arc.last(), Some(&d.view.px(P2(3000.0, 1500.0))));
        run(&mut s, "move", json!({"ids": [id], "by": [-400, 900]}));
    }
}

#[test]
fn note_leaders_accept_old_files_and_reject_ambiguous_or_bad_geometry() {
    let (mut s, id) = with_note("Seal", "2.5mm", json!({"leader": [5, 20]}));
    let mut old = serde_json::to_value(&*s.model).unwrap();
    old["format"] = json!(75);
    let (reopened, skipped) = Model::read(&old.to_string()).unwrap();
    assert!(skipped.is_empty(), "{skipped:?}");
    assert_eq!(crate::commands::element_json(&reopened, id)["leader"], json!([5.0, 20.0]));
    assert!(!reopened.to_json().unwrap().contains("\"leaders\""));
    let before = s.model.clone();
    for bad in [
        json!({"leader": [5, 20], "leaders": [[10, 0]]}),
        json!({"leaders": [[1, 2], [3]]}),
        json!({"leaders": [{"end": [1, 2], "elbow": [0, 1e30]}]}),
        json!({"leaders": [[0, 1e30]]}),
        json!({"leaders": [{"end": [1, 2], "elbow": [2, 3], "extra": 4}]}),
        json!({"leaders": vec![[0, 1]; crate::model::MAX_POINTS + 1]}),
    ] {
        let mut p = bad.clone();
        p["id"] = json!(id);
        err(&mut s, "modify", p);
        let mut p = bad;
        p["text"] = json!("Test");
        p["at"] = json!([0, 0]);
        err(&mut s, "text", p);
        assert_eq!(*s.model, *before);
    }
    run(&mut s, "modify", json!({"id": id, "leaders": [[0, 0], [1, 1]]}));
    assert!(note(&s, id).leader.is_none());
    run(&mut s, "modify", json!({"id": id, "leader": [20, 30]}));
    assert_eq!(note(&s, id).leader, Some(P2(20.0, 30.0)));
    assert!(note(&s, id).leaders.is_empty());
}

/// #381: a note's leader is straight, in two segments (level out of the note for its lettering's height, then to the
/// point), or an arc bowing from that shoulder's corner.
#[test]
fn a_notes_leader_is_straight_two_segments_or_an_arc() {
    let target = [3000.0, 1500.0];
    let at = |d: &render::Drawing| d.view.px(P2(target[0], target[1]));
    // Straight: from the note's side to the point in one stroke.
    let (s, n) = with_note("Lintel", "5mm", json!({"leader": target}));
    let (d, straight) = leader_line(&s, n);
    assert_eq!(straight.len(), 2);
    assert_eq!(straight[1], at(&d));
    // Two segments: level out of the note, then to the point.
    let (s, n) = with_note("Lintel", "5mm", json!({"leader": target, "leader_kind": "two_segment"}));
    let (d, two) = leader_line(&s, n);
    assert_eq!((two.len(), two[2]), (3, at(&d)));
    assert_eq!(two[0].1, two[1].1, "the shoulder runs level");
    assert!(two[1].0 - two[0].0 > 1.0, "the shoulder runs toward the point");
    // A point the note's lettering itself stands over still gets its shoulder away from the note, never back across the
    // text it belongs to: the point sits just inside where its straight leader leaves the note, in the note's own frame.
    let from = d.view.mm(straight[0]);
    let (s, n) = with_note("Lintel", "5mm", json!({"leader": [from.0 - 200.0, 1200.0], "leader_kind": "two_segment"}));
    let (_, over) = leader_line(&s, n);
    assert_eq!(over.len(), 3);
    assert!(over[1].0 > over[0].0, "the shoulder runs away from the note");
    // Curved: an arc, in steps, bowed away from the straight line between its ends.
    let (s, n) = with_note("Lintel", "5mm", json!({"leader": target, "leader_kind": "curved"}));
    let (d, curve) = leader_line(&s, n);
    assert!(curve.len() > 3);
    assert_eq!(curve[curve.len() - 1], at(&d));
    let (a, b) = (curve[0], curve[curve.len() - 1]);
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let len = dx.hypot(dy).max(1e-6);
    let bow = curve.iter().map(|p| ((p.0 - a.0) * dy - (p.1 - a.1) * dx).abs() / len).fold(0.0, f32::max);
    assert!(bow > 1.0, "bowed {bow} px from the chord");
}

/// Closed shapes, each its corners in pixels.
type Rings = Vec<Vec<(f32, f32)>>;

/// The fills and closed outlines note `id` draws past its lettering: its leader's arrowhead, each ring in pixels.
fn heads(s: &Session, id: Id) -> (Rings, Rings) {
    let (d, _) = leader_line(s, id);
    let (mut fills, mut outlines) = (Vec::new(), Vec::new());
    for (p, _) in d.prims.iter().zip(&d.owners).filter(|(_, o)| **o == Some(id)) {
        match p {
            render::Prim::Fill { rings, .. } => fills.extend(rings.iter().cloned()),
            render::Prim::Line { pts, closed: true, .. } => outlines.push(pts.clone()),
            _ => {}
        }
    }
    (fills, outlines)
}

/// A note's leader ends with its text type's arrowhead, of the list tags and spot coordinates end theirs with, whichever
/// way the leader runs; a type that says nothing ends it with the arrow notes always had, and says nothing in the file.
#[test]
fn a_notes_leader_ends_with_its_text_types_arrowhead() {
    for kind in ["straight", "two_segment", "curved"] {
        let (mut s, n) = with_note("Lintel", "5mm", json!({"leader": [3000.0, 1500.0], "leader_kind": kind}));
        let written = serde_json::to_value(&s.model.text_types["5mm"]).unwrap();
        assert!(
            written.get("leader_arrowhead").is_none() && written.get("arrowhead_size").is_none(),
            "the usual arrow writes nothing extra"
        );
        let (d, _) = leader_line(&s, n);
        let tip = d.view.px(P2(3000.0, 1500.0));
        // The arrow notes always had: 2 mm (10 px of a sheet's drawing) long, 0.8 mm either side.
        let (fills, outlines) = heads(&s, n);
        let k = d.px(1.0);
        let usual = fills.last().unwrap().clone();
        let off = |p: (f32, f32), q: (f32, f32)| (p.0 - q.0).hypot(p.1 - q.1);
        assert_eq!((usual.len(), usual[0]), (3, tip), "{kind}");
        assert!((off(usual[1], usual[2]) - 8.0 * k).abs() < 1e-3 * k, "{kind}: {usual:?}");
        let back = ((usual[1].0 + usual[2].0) / 2.0, (usual[1].1 + usual[2].1) / 2.0);
        assert!((off(back, tip) - 10.0 * k).abs() < 1e-3 * k, "{kind}: {usual:?}");
        let (letters, borders) = (fills.len() - 1, outlines.len());
        for (head, filled, outlined, corners) in [
            ("filled", 1, 0, 3),
            ("filled_wide", 1, 0, 3),
            ("empty", 1, 1, 3),
            ("dot", 1, 0, 32),
            ("empty_dot", 1, 1, 32),
            ("none", 0, 0, 0),
        ] {
            run(&mut s, "text_type", json!({"name": "5mm", "leader_arrowhead": head, "arrowhead_size": 4}));
            let (fills, outlines) = heads(&s, n);
            assert_eq!((fills.len() - letters, outlines.len() - borders), (filled, outlined), "{kind} {head}");
            if filled == 1 {
                let ring = fills.last().unwrap();
                assert_eq!(ring.len(), corners, "{kind} {head}");
                // 4 mm long to its back, or a dot 1 mm round the point.
                let reach = ring.iter().map(|p| off(*p, tip)).fold(0.0, f32::max);
                let want = match head {
                    "dot" | "empty_dot" => 5.0,
                    "filled_wide" => 20.0 * 1.0_f32.hypot(0.4),
                    _ => 20.0 * 1.0_f32.hypot(0.268),
                };
                assert!((reach - want * k).abs() < 0.01 * k, "{kind} {head}: {reach}, not {}", want * k);
            }
        }
        // The type keeps it through a file, and a new type takes it from the one it is like.
        run(&mut s, "text_type", json!({"name": "5mm", "leader_arrowhead": "dot"}));
        let (opened, left_out) = Model::read(&s.model.to_json().unwrap()).unwrap();
        assert!(left_out.is_empty(), "{left_out:?}");
        assert_eq!(opened.text_types["5mm"], s.model.text_types["5mm"]);
        let like = run(&mut s, "text_type", json!({"name": "Dots", "like": "5mm"}));
        assert_eq!((&like["type"]["leader_arrowhead"], &like["type"]["arrowhead_size"]), (&json!("dot"), &json!(4.0)));
        // No size, no arrowhead.
        run(&mut s, "text_type", json!({"name": "5mm", "leader_arrowhead": "filled_wide", "arrowhead_size": 0}));
        assert_eq!(heads(&s, n).0.len(), letters, "{kind}");
    }
}

/// #381: a leader's kind is the note's, straight unless told, and left out of the file while it is straight.
#[test]
fn a_leader_kind_is_the_notes_and_a_straight_one_is_left_out_of_the_file() {
    let mut s = Session::new();
    let n = id_of(&run(&mut s, "text", json!({"text": "Note", "at": [0, 0], "leader": [1000, 1000]})));
    assert_eq!(note(&s, n).leader_kind, LeaderKind::Straight);
    assert!(!s.model.to_json().unwrap().contains("leader_kind"), "a straight leader writes nothing extra");
    run(&mut s, "modify", json!({"id": n, "leader_kind": "curved"}));
    assert_eq!(note(&s, n).leader_kind, LeaderKind::Curved);
    assert_eq!(serde_json::to_value(note(&s, n)).unwrap()["leader_kind"], json!("curved"));
    // A kind given before the note has a leader is kept for the one it may get.
    let m = id_of(&run(&mut s, "text", json!({"text": "Note", "at": [0, 0], "leader_kind": "two_segment"})));
    assert_eq!(note(&s, m).leader_kind, LeaderKind::TwoSegment);
    let e = err(&mut s, "text", json!({"text": "x", "at": [0, 0], "leader_kind": "zigzag"}));
    assert!(e.contains("two_segment"), "{e}");
}

#[test]
fn a_font_this_system_has_not_opens_and_is_drawn_with_what_stands_in_for_it() {
    let (mut s, n) = with_note("Elsewhere", "5mm", json!({}));
    run(&mut s, "text_type", json!({"name": "5mm", "font": "IBM Plex Sans"}));
    let plex = ink(&s.model);
    // As a project from a machine with Futura Zq names it.
    let mut file: Value = serde_json::from_str(&s.model.to_json().unwrap()).unwrap();
    let types = file["text_types"].as_object_mut().unwrap();
    let five = types.values_mut().find(|t| t["size"] == 5.0).unwrap();
    five["font"] = json!("Futura Zq");
    let (m, left_out) = Model::read(&file.to_string()).unwrap();
    assert!(left_out.is_empty() && m.check().is_ok());
    assert_eq!(m.text_types["5mm"].font, "Futura Zq", "kept as the file has it");
    assert_eq!(ink(&m), plex, "drawn in Plex Sans, which stands in for what no one has");
    // A command may not name it, but Type Properties' OK sends it back unchanged, and that stands.
    let mut t = Session::new();
    t.model = std::sync::Arc::new(m);
    assert!(err(&mut t, "text_type", json!({"name": "3.5mm", "font": "Futura Zq"})).contains("no font"));
    run(&mut t, "text_type", json!({"name": "5mm", "font": "futura zq", "size": 6}));
    assert_eq!(t.model.text_types["5mm"].font, "Futura Zq");
    assert!(note(&s, n).type_name == "5mm");
}

#[test]
fn glyph_identity_keeps_unicode_ranges_fallbacks_and_spacing() {
    use crate::text::{self, Face, Source, TextType};
    let t = TextType { font: text::LETTERING.into(), size: 3.5, width_factor: 1.2, ..TextType::default() };
    let source = "Ae\u{301} Σ\n\té\u{10fffd}";
    let l = text::layout(&t, source, &[]);
    let placed: Vec<_> = l.lines.iter().flat_map(|l| &l.chars).collect();
    let expected: Vec<_> = source.char_indices().filter(|(_, c)| *c != '\n').collect();
    let sans = ttf_parser::Face::parse(text::PLEX_SANS, 0).unwrap();
    for (p, &(start, ch)) in placed.iter().zip(&expected) {
        assert_eq!(p.text_range, start..start + ch.len_utf8());
        assert_eq!(&source[p.text_range.clone()], ch.to_string());
        if matches!(ch, '\u{301}' | 'Σ') {
            let g = p.shape.glyph.as_ref().unwrap();
            assert_eq!(g.face, Face::bundled(Source::Sans, false, false));
            assert_eq!(g.id, sans.glyph_index(ch).unwrap().0);
            assert_eq!(g.cap_to_em, f32::from(sans.units_per_em()) / f32::from(sans.capital_height().unwrap()));
        } else {
            assert!(p.shape.glyph.is_none(), "lettering, tabs and the missing-glyph question mark have no font glyph");
        }
    }
    assert_eq!(placed.len(), expected.len());
    assert_eq!(l.lines[1].chars[0].index, 6, "caret indices still count characters, not bytes");
}

#[test]
fn glyph_identity_keeps_spaces_and_variable_weight_faces() {
    use crate::text::{self, Face, Source, Style, TextType};
    for (font, source, data) in [(text::SANS, Source::Sans, text::PLEX_SANS), (text::MONO, Source::Mono, text::PLEX_MONO)] {
        let t = TextType { font: font.into(), ..TextType::default() };
        let text = "H H";
        let styles = [Style::default(), Style::default(), Style { bold: true, italic: true, underline: false }];
        let l = text::layout(&t, text, &styles);
        let mut parsed = ttf_parser::Face::parse(data, 0).unwrap();
        for p in &l.lines[0].chars {
            let g = p.shape.glyph.as_ref().unwrap();
            assert_eq!(g.face, Face::bundled(source.clone(), p.style.bold, p.style.italic));
            if let Some(w) = g.face.weight {
                assert!(parsed.set_variation(ttf_parser::Tag::from_bytes(b"wght"), f32::from(w)).is_some());
            }
            assert_eq!(g.id, parsed.glyph_index(p.ch).unwrap().0);
            assert_eq!(g.cap_to_em, f32::from(parsed.units_per_em()) / f32::from(parsed.capital_height().unwrap()));
            assert_eq!(p.text_range, p.index..p.index + 1);
        }
        let chars = &l.lines[0].chars;
        let space = &chars[1].shape;
        assert!(space.fill.is_empty() && space.strokes.is_empty() && chars[1].advance > 0.0);
        let bold = &chars[2];
        let glyph = bold.shape.glyph.as_ref().unwrap();
        if source == Source::Sans {
            assert_eq!(glyph.face.weight, Some(700));
            assert_ne!(chars[0].shape.fill, bold.shape.fill);
        } else {
            assert!(glyph.face.heavy && !bold.shape.strokes.is_empty());
            assert!(bold.advance > chars[0].advance, "synthetic bold adds its stroke width to the advance");
        }
    }
}

#[test]
fn letter_spacing_adds_advance_between_characters_only() {
    use crate::text::{self, TextType};
    for font in [text::LETTERING, "Arial"] {
        for letter in [0.0, 1.2, -0.3] {
            let t = TextType { font: font.into(), size: 5.0, letter_spacing: letter, ..TextType::default() };
            let l = text::layout(&t, "AB C\tD\n\nEF", &[]);
            assert_eq!(l.letter_spacing, letter);
            assert_eq!(l.lines.len(), 3, "two line breaks make an empty line");
            let mut widest: f64 = 0.0;
            for (i, line) in l.lines.iter().enumerate() {
                let mut x = 0.0;
                for (n, c) in line.chars.iter().enumerate() {
                    assert!((c.x - x).abs() < 1e-9, "{font} {letter} line {i} char {n}: {} vs {x}", c.x);
                    assert!(c.advance > 0.0, "{font} {letter} line {i} char {n}");
                    x += c.advance;
                    if n + 1 < line.chars.len() {
                        x += letter;
                    }
                }
                assert!((line.width - x).abs() < 1e-9, "{font} {letter} line {i}: {} vs {x}", line.width);
                if let Some(last) = line.chars.last() {
                    assert!(
                        (last.x + last.advance - line.width).abs() < 1e-9,
                        "{font} {letter} line {i}: no trailing spacing after the last character"
                    );
                } else {
                    assert_eq!(line.width, 0.0, "an empty line is 0 wide");
                }
                widest = widest.max(line.width);
            }
            assert!((l.width - widest).abs() < 1e-9, "{font} {letter}: {} vs {widest}", l.width);
            if font == text::LETTERING {
                let chars = &l.lines[0].chars;
                assert_eq!((chars[2].ch, chars[3].ch, chars[4].ch, chars[5].ch), (' ', 'C', '\t', 'D'));
                assert!(chars[4].advance > chars[2].advance, "a tab is wider than a space");
                assert!((chars[5].x - (chars[4].x + chars[4].advance) - letter).abs() < 1e-9, "tracking follows a tab");
            }
        }
    }
    let t0 = TextType { font: text::LETTERING.into(), size: 5.0, ..TextType::default() };
    let a = text::layout(&t0, "ABCD", &[]);
    for letter in [1.2, -0.3] {
        let b = text::layout(&TextType { letter_spacing: letter, ..t0.clone() }, "ABCD", &[]);
        assert!((b.width - a.width - 3.0 * letter).abs() < 1e-9, "{letter}: {} vs {}", b.width, a.width);
        for n in 0..4 {
            let got = b.lines[0].chars[n].x - a.lines[0].chars[n].x;
            assert!((got - n as f64 * letter).abs() < 1e-9, "{letter} char {n}: {got}");
        }
    }
}

#[test]
fn letter_spacing_affects_caret_boxes_frame_and_drawn() {
    use crate::text::{self, Style, TextType};
    let base = TextType { font: "Arial".into(), size: 5.0, ..TextType::default() };
    let letter = 1.2;
    let t = TextType { letter_spacing: letter, ..base.clone() };
    let styles =
        [Style::default(), Style { underline: true, ..Style::default() }, Style { underline: true, ..Style::default() }, Style::default()];
    let l = text::layout(&t, "ABCD", &styles);
    let line = &l.lines[0];
    let c = &line.chars;
    // Caret before every character and after the last.
    for (i, ch) in c.iter().enumerate() {
        assert_eq!(l.caret(i).0, ch.x, "caret {i}");
    }
    assert_eq!(l.caret(4).0, line.width, "caret at the end");
    // A click in the gap between B and C selects C, the next character.
    let gap = c[1].x + c[1].advance + letter / 2.0;
    assert!(gap > c[1].x + c[1].advance && gap < c[2].x);
    assert_eq!(l.index_at((gap, line.baseline)), 2);
    assert_eq!(l.index_at((c[1].x + c[1].advance * 0.25, line.baseline)), 1);
    // Selection boxes stop at the selected glyph's end, not in the gap before the next character.
    let b = l.boxes(1, 3);
    assert_eq!(b.len(), 1);
    assert!((b[0][0] - c[1].x).abs() < 1e-9);
    assert!((b[0][2] - (c[2].x + c[2].advance)).abs() < 1e-9, "{} vs {}", b[0][2], c[2].x + c[2].advance);
    let all = l.boxes(1, 4);
    assert_eq!(all.len(), 1);
    assert!((all[0][2] - line.width).abs() < 1e-9, "through the last character there is no trailing spacing");
    // Border and margins grow with the tracked width, not the height.
    let f = l.frame(1.5);
    assert_eq!(f[0], -1.5);
    assert_eq!(f[1], -0.2 * 5.0 - 1.5);
    assert_eq!(f[2], line.width + 1.5);
    assert_eq!(f[3], l.height + 1.5);
    // Outlines move with their character; the first stays, the last shifts by three gaps.
    let d = l.drawn();
    let d0 = text::layout(&base, "ABCD", &styles).drawn();
    assert_eq!(d.fill.len(), 4, "A, B, C and D outlines");
    assert_eq!(d.fill[0], d0.fill[0]);
    for (n, shift) in [(1, letter), (2, 2.0 * letter), (3, 3.0 * letter)] {
        let got = d.fill[n][0][0].0 - d0.fill[n][0][0].0;
        assert!((got - shift as f32).abs() < 1e-4, "outline {n}: {got} vs {shift}");
    }
    // The underline is one continuous stretch from B to the end of C, across the gap between them only.
    assert_eq!(d.underlines.len(), 1);
    let ((a, y), (b, y2)) = d.underlines[0];
    assert_eq!(y, y2);
    assert!((a - c[1].x).abs() < 1e-9);
    assert!((b - (c[2].x + c[2].advance)).abs() < 1e-9);
    // With 0 spacing the layout is the plain cumulative advance.
    let z = text::layout(&base, "ABCD", &styles);
    let lz = &z.lines[0];
    let mut x = 0.0;
    for ch in &lz.chars {
        assert_eq!(ch.x, x);
        x += ch.advance;
    }
    assert_eq!(lz.width, x);
    assert_eq!(z.boxes(1, 3)[0][2], lz.chars[3].x);
    assert_eq!(z.index_at((lz.chars[1].x + lz.chars[1].advance + 1.0, lz.baseline)), 2);
    assert_eq!(z.frame(0.0), [-0.0, -1.0, lz.width, z.height]);
}

#[test]
fn text_type_command_sets_letter_spacing_and_persists() {
    let mut s = Session::new();
    let created = run(&mut s, "text_type", json!({"name": "Base", "letter_spacing": 1.2}));
    assert_eq!(created["type"]["letter_spacing"], 1.2);
    assert_eq!(s.model.text_types["Base"].letter_spacing, 1.2);
    let listed = run(&mut s, "text_type", json!({}));
    assert_eq!(listed["types"]["Base"]["letter_spacing"], 1.2);
    // A type copied from it keeps the spacing; it can be changed to a negative value.
    let copy = run(&mut s, "text_type", json!({"name": "Copy", "like": "Base"}));
    assert_eq!(copy["type"]["letter_spacing"], 1.2);
    run(&mut s, "text_type", json!({"name": "Copy", "letter_spacing": -0.3}));
    assert_eq!(s.model.text_types["Copy"].letter_spacing, -0.3);
    run(&mut s, "text_type", json!({"name": "Copy", "rename": "Renamed"}));
    assert_eq!(s.model.text_types["Renamed"].letter_spacing, -0.3);
    assert!(!s.model.text_types.contains_key("Copy"));
    // 0 resets and is left out of the reply and the file.
    let zero = run(&mut s, "text_type", json!({"name": "Base", "letter_spacing": 0}));
    assert!(zero["type"].get("letter_spacing").is_none(), "{zero}");
    assert_eq!(s.model.text_types["Base"].letter_spacing, 0.0);
    for bad in [-2.01, 20.01] {
        let e = err(&mut s, "text_type", json!({"name": "Base", "letter_spacing": bad}));
        assert!(e.contains("Base") && e.contains("letter spacing"), "{bad}: {e}");
    }
    assert_eq!(s.model.text_types["Base"].letter_spacing, 0.0, "a refused value changes nothing");
    run(&mut s, "text_type", json!({"name": "Gone", "letter_spacing": 2.0}));
    run(&mut s, "text_type", json!({"name": "Gone", "delete": true}));
    assert!(!s.model.text_types.contains_key("Gone"));
    // A family's own text types keep the field too, and check its range.
    run(
        &mut s,
        "family",
        json!({"name": "Tag", "category": "annotation", "types": {"Standard": {}},
        "text_types": {"Fam": {"size": 5.0, "letter_spacing": 1.5}}}),
    );
    assert_eq!(s.model.families["Tag"].text_types["Fam"].letter_spacing, 1.5);
    let e = s
        .execute(
            "family",
            &json!({"name": "Bad", "category": "annotation", "types": {"Standard": {}},
        "text_types": {"Fam": {"letter_spacing": 21.0}}}),
        )
        .unwrap_err();
    assert!(e.contains("letter spacing") && e.contains("Fam"), "{e}");
    // A custom standard made from the project keeps the adopted type's spacing, edits it, exports and imports it.
    run(&mut s, "text_type", json!({"name": "2.5mm", "letter_spacing": 1.2}));
    let made = run(&mut s, "custom_standard", json!({"name": "Office", "from_project": true, "set": true}));
    let owner = made["standard"]["text_types"].as_object().unwrap();
    let (who, owned) = owner.iter().next().expect("the copy owns the adopted text type");
    assert_eq!(owned["letter_spacing"], 1.2);
    let who = who.clone();
    run(&mut s, "text_type", json!({"name": who, "letter_spacing": -0.4}));
    assert_eq!(s.model.standards["Office"].text_types[&who].letter_spacing, -0.4);
    assert_eq!(s.model.text_types[&who].letter_spacing, -0.4);
    let path = std::env::temp_dir().join(format!("bimcraft-letter-spacing-{}.bimstd", std::process::id()));
    let path = path.to_string_lossy().to_string();
    run(&mut s, "custom_standard_export", json!({"name": "Office", "path": path}));
    assert!(std::fs::read_to_string(&path).unwrap().contains("\"letter_spacing\": -0.4"));
    run(&mut s, "standard", json!({"set": "iso"}));
    run(&mut s, "custom_standard", json!({"name": "Office", "delete": true}));
    run(&mut s, "custom_standard_import", json!({"path": path, "set": true}));
    assert_eq!(s.model.standards["Office"].text_types[&who].letter_spacing, -0.4);
    assert_eq!(s.model.text_types[&who].letter_spacing, -0.4);
    let _ = std::fs::remove_file(&path);
    // Saved with the field, read back with it, and left out when it is 0.
    run(&mut s, "text_type", json!({"name": "Base", "letter_spacing": 1.2}));
    let saved = s.model.to_json().unwrap();
    assert!(saved.contains("\"letter_spacing\":1.2") || saved.contains("\"letter_spacing\": 1.2"));
    let (back, left_out) = Model::read(&saved).unwrap();
    assert!(left_out.is_empty(), "{left_out:?}");
    assert_eq!(back.text_types["Base"].letter_spacing, 1.2);
    assert_eq!(back.families["Tag"].text_types["Fam"].letter_spacing, 1.5);
    let value: Value = serde_json::from_str(&saved).unwrap();
    assert_eq!(value["format"], crate::model::FORMAT);
    // An old file (format 21) whose types have no `letter_spacing` opens with 0.
    fn drop_spacing(v: &mut Value) {
        match v {
            Value::Object(o) => {
                o.remove("letter_spacing");
                o.values_mut().for_each(drop_spacing);
            }
            Value::Array(a) => a.iter_mut().for_each(drop_spacing),
            _ => {}
        }
    }
    let mut old = value.clone();
    old["format"] = json!(21);
    drop_spacing(&mut old);
    let (was, left_out) = Model::read(&old.to_string()).unwrap();
    assert!(left_out.is_empty(), "{left_out:?}");
    assert_eq!(was.text_types["Base"].letter_spacing, 0.0);
    assert_eq!(was.text_types["Renamed"].letter_spacing, 0.0);
    assert_eq!(was.families["Tag"].text_types["Fam"].letter_spacing, 0.0);
}

#[test]
fn note_rendered_with_letter_spacing_is_wider_and_keeps_last_glyph() {
    use crate::text;
    let make = |spacing: f64| -> (Session, Id) {
        let mut s = Session::new();
        run(&mut s, "text_type", json!({"name": "Tracked", "font": text::LETTERING, "size": 5.0, "letter_spacing": spacing}));
        let id = id_of(&run(&mut s, "text", json!({"text": "ABC", "at": [-3000, 500], "type": "Tracked"})));
        (s, id)
    };
    let view = View { angle: 0.0, scale: 0.1, cx: 0.0, cy: 0.0, width: 800, height: 400 };
    let (s0, n0) = make(0.0);
    let (s1, n1) = make(1.5);
    let l0 = render::note_layout(&s0.model, &note(&s0, n0));
    let l1 = render::note_layout(&s1.model, &note(&s1, n1));
    assert_eq!(l1.letter_spacing, 1.5);
    assert!((l1.width - l0.width - 2.0 * 1.5).abs() < 1e-9, "two gaps in ABC: {} vs {}", l1.width, l0.width);
    let last = l1.lines[0].chars.last().unwrap();
    assert!((last.x + last.advance - l1.width).abs() < 1e-9, "no trailing spacing after C");
    let d0 = render::draw(&s0.model, 100_000, view);
    let d1 = render::draw(&s1.model, 100_000, view);
    assert!(d0.notes.is_empty() && d1.notes.is_empty(), "{:?} {:?}", d0.notes, d1.notes);
    let placed = |d: &render::Drawing| {
        let texts: Vec<_> = d
            .prims
            .iter()
            .filter_map(|p| match p {
                render::Prim::Text { frame, layout, fallback } => Some((*frame, layout.clone(), fallback.to_vec())),
                _ => None,
            })
            .collect();
        assert!(!texts.is_empty(), "the note is drawn as lettering");
        texts
    };
    let t0 = placed(&d0);
    let t1 = placed(&d1);
    let ((f0, lay0, fb0), (f1, lay1, fb1)) = (&t0[0], &t1[0]);
    assert_eq!(f0.at, f1.at);
    assert_eq!(f0.k, f1.k);
    assert_eq!(lay1.letter_spacing, 1.5);
    assert_eq!(lay0.letter_spacing, 0.0);
    // The drawn letters' fallback paint spans wider by the two gaps, at the view's pixels per mm.
    let bounds = |fallback: &[render::Prim]| -> (f32, f32) {
        let (mut lo, mut hi) = (f32::MAX, f32::MIN);
        for p in fallback {
            let pts: Vec<(f32, f32)> = match p {
                render::Prim::Fill { rings, .. } => rings.iter().flatten().copied().collect(),
                render::Prim::Line { pts, .. } => pts.clone(),
                _ => Vec::new(),
            };
            for (x, _) in pts {
                lo = lo.min(x);
                hi = hi.max(x);
            }
        }
        (lo, hi)
    };
    let (a0, b0) = bounds(fb0);
    let (a1, b1) = bounds(fb1);
    assert!((a0 - a1).abs() < 0.01, "the first letter stays put: {a0} vs {a1}");
    assert!(((b1 - b0) - 3.0 * f1.k).abs() < 0.5, "right edge {}", b1 - b0);
    // Every export carries the tracked lettering.
    let png0 = render::png(&d0).unwrap();
    let png1 = render::png(&d1).unwrap();
    assert!(!png0.is_empty() && png0 != png1);
    assert_ne!(render::svg(&d0), render::svg(&d1));
    let pdf0 = crate::pdf::pdf(&[(&d0, P2(200.0, 200.0))]);
    let pdf1 = crate::pdf::pdf(&[(&d1, P2(200.0, 200.0))]);
    assert!(!pdf0.is_empty() && pdf0 != pdf1);
}

/// What each line of a note says, its number in front, with the column it is in.
fn lines(s: &Session, id: Id) -> Vec<(u32, String)> {
    let n = note(s, id);
    let chars: Vec<char> = n.text.chars().collect();
    let l = render::note_layout(&s.model, &n);
    let say = |l: &crate::text::Line| {
        let mark: String = l.mark.iter().map(|c| c.ch).collect();
        let sep = if mark.is_empty() { "" } else { " " };
        (l.column, format!("{mark}{sep}{}", chars[l.start..l.end].iter().collect::<String>().trim_end()))
    };
    l.lines.iter().map(say).collect()
}

#[test]
fn a_note_with_a_width_breaks_its_lines_to_fit_and_every_character_keeps_its_place() {
    let text = "Contractor shall verify all dimensions, in-field conditions and Supercalifragilisticexpialidocious\nEnd";
    let (mut s, id) = with_note(text, "2.5mm", json!({}));
    let one = render::note_layout(&s.model, &note(&s, id));
    assert_eq!((one.lines.len(), one.lines[0].wrapped), (2, false));
    run(&mut s, "modify", json!({"id": id, "width": 40}));
    let l = render::note_layout(&s.model, &note(&s, id));
    assert!(l.lines.len() > 4 && l.width == 40.0, "{:?}", lines(&s, id));
    assert!(l.lines.iter().all(|l| l.left + l.width <= 40.0 + 1e-6), "nothing sticks out, not even a word wider than the note");
    // Each character is on one line, in order, and a caret put at any place is found there again.
    let mut at = 0;
    for l in &l.lines {
        assert_eq!(l.start, at);
        at = if l.wrapped { l.end } else { l.end + 1 };
    }
    for i in 0..=text.chars().count() {
        let (x, top, bottom) = l.caret(i);
        assert_eq!(l.index_at((x, (top + bottom) / 2.0)), i);
    }
    // Words break after a space or a hyphen, not inside.
    assert!(lines(&s, id)[0].1.ends_with("verify") || lines(&s, id)[0].1.ends_with("all"), "{:?}", lines(&s, id));
    run(&mut s, "modify", json!({"id": id, "width": null}));
    assert_eq!(render::note_layout(&s.model, &note(&s, id)), one);
}

#[test]
fn a_numbered_list_hangs_its_text_beside_its_numbers_and_renumbers_as_it_changes() {
    let item = "Verify all dimensions in the field before starting";
    let text = format!("GENERAL\n{item}\nSub\n{item}\nSITE\n{item}");
    let set = json!([{"from": 1, "to": 2, "list": "number"}, {"from": 2, "to": 3, "list": "lower_letter", "level": 1},
                     {"from": 3, "to": 4, "list": "number"}, {"from": 5, "to": 6, "list": "number", "resume": true}]);
    let (mut s, id) = with_note(&text, "2.5mm", json!({"width": 60, "paragraphs": set}));
    let marks = |s: &Session| -> Vec<String> {
        let l = render::note_layout(&s.model, &note(s, id));
        l.lines.iter().map(|l| l.mark.iter().map(|c| c.ch).collect::<String>()).filter(|m| !m.is_empty()).collect()
    };
    assert_eq!(marks(&s), ["1.", "a.", "2.", "3."]);
    let l = render::note_layout(&s.model, &note(&s, id));
    let of = |p: usize| l.lines.iter().filter(|l| l.paragraph == p).collect::<Vec<_>>();
    let first = of(1);
    assert!(first.len() > 1 && first[1].mark.is_empty());
    assert!(first.iter().all(|l| l.left == first[0].left && l.left > 5.0), "its other lines start under its first's text");
    assert_eq!(first[0].mark[0].x, 0.0);
    assert_eq!(of(2)[0].mark[0].x, first[0].left, "a deeper level's number stands under the text of the one above");
    // An item put in between renumbers what comes after.
    let more = text.replacen("\nSub", "\nNew item\nSub", 1);
    run(&mut s, "modify", json!({"id": id, "text": more}));
    assert_eq!(marks(&s), ["1.", "2.", "a.", "3.", "4."]);
    assert_eq!(note(&s, id).text, more, "the numbers are no part of the text");
    // The numbers are drawn.
    let (plain, _) = with_note("x", "5mm", json!({}));
    let (listed, _) = with_note("x", "5mm", json!({"paragraphs": [{"from": 0, "to": 1, "list": "bullet"}]}));
    assert!(ink(&listed.model).0 > ink(&plain.model).0 && ink(&listed.model).2 > ink(&plain.model).2);
}

#[test]
fn a_hanging_paragraphs_tab_reaches_where_its_other_lines_start() {
    let text = "A.F.F.\tabove finished floor, measured to the top of the slab\nO.C.\ton center";
    let (s, id) = with_note(text, "2.5mm", json!({"width": 60, "paragraphs": [{"from": 0, "to": 2, "hanging": 20}]}));
    let l = render::note_layout(&s.model, &note(&s, id));
    let x = |ch: usize| l.lines.iter().flat_map(|l| &l.chars).find(|c| c.index == ch).unwrap().x;
    assert_eq!((x(7).round(), l.lines[1].left), (20.0, 20.0));
    let second = text.chars().position(|c| c == 'O').unwrap();
    assert!((x(second + 5) - 20.0).abs() < 1e-6 && x(second) == 0.0);
}

#[test]
fn columns_come_out_even_or_fill_to_their_height_in_turn() {
    let text = (1..=9).map(|i| format!("Item {i}")).collect::<Vec<_>>().join("\n");
    let all = json!([{"from": 0, "to": 9, "list": "number"}]);
    let (mut s, id) = with_note(&text, "2.5mm", json!({"width": 50, "columns": 3, "column_gap": 5, "paragraphs": all}));
    let per = |s: &Session| (0..3).map(|c| lines(s, id).iter().filter(|l| l.0 == c).count()).collect::<Vec<_>>();
    assert_eq!(per(&s), [3, 3, 3]);
    let l = render::note_layout(&s.model, &note(&s, id));
    assert_eq!((l.width, l.lines[3].top, l.lines[3].mark[0].x, l.lines[6].mark[0].x), (160.0, 0.0, 55.0, 110.0));
    assert_eq!(lines(&s, id)[3].1, "4. Item 4", "the numbering goes on from column to column");
    for i in 0..=text.chars().count() {
        let (x, top, bottom) = l.caret(i);
        assert_eq!(l.index_at((x, (top + bottom) / 2.0)), i);
    }
    // Four lines are 3 pitches and a line high: 15.25 mm.
    run(&mut s, "modify", json!({"id": id, "column_height": 16}));
    assert_eq!(per(&s), [4, 4, 1]);
    // What no column has room for stays in the last.
    run(&mut s, "modify", json!({"id": id, "column_height": 5, "columns": 2}));
    assert_eq!(per(&s), [1, 8, 0]);
    assert!(err(&mut s, "modify", json!({"id": id, "width": null})).contains("width"));
    // Columns asked of a note with no width: as wide as its short lines.
    run(&mut s, "modify", json!({"id": id, "columns": 1, "width": null, "column_height": null}));
    let wide = render::note_layout(&s.model, &note(&s, id)).width;
    run(&mut s, "modify", json!({"id": id, "columns": 3}));
    let w = note(&s, id).width.unwrap();
    assert!(w >= wide && w < wide + 0.6, "{w} for {wide}");
    assert_eq!(per(&s), [3, 3, 3]);
}

#[test]
fn what_an_agent_reads_has_a_notes_numbers_and_deep_levels_keep_room_for_their_text() {
    let deep: Vec<_> = (0..9).map(|i| json!({"from": i, "to": i + 1, "list": "number", "level": i})).collect();
    let (mut s, id) = with_note(&["Some words here"; 9].join("\n"), "2.5mm", json!({"width": 50, "paragraphs": deep}));
    let l = render::note_layout(&s.model, &note(&s, id));
    assert!(l.lines.iter().all(|l| l.end - l.start >= 4), "{:?}", lines(&s, id));
    run(&mut s, "modify", json!({"id": id, "text": "Head\nOne\nTwo", "paragraphs": [{"from": 1, "to": 3, "list": "number"}]}));
    let read = run(&mut s, "elements", json!({"ids": [id]}));
    assert!(read.to_string().contains(r#""marks":[null,"1.","2."]"#), "{read}");
}

#[test]
fn line_and_paragraph_spacing_are_the_types_unless_the_note_has_its_own() {
    let (mut s, id) = with_note("a\nb\nc", "2.5mm", json!({}));
    let tops = |s: &Session| render::note_layout(&s.model, &note(s, id)).lines.iter().map(|l| l.top).collect::<Vec<_>>();
    assert_eq!(tops(&s), [0.0, 4.0, 8.0]);
    run(&mut s, "text_type", json!({"name": "2.5mm", "line_spacing": 1.5, "paragraph_spacing": 2}));
    assert_eq!(tops(&s), [0.0, 8.0, 16.0]);
    run(&mut s, "modify", json!({"id": id, "line_spacing": 1, "paragraph_spacing": 1}));
    assert_eq!(tops(&s), [0.0, 5.0, 10.0]);
    assert!(err(&mut s, "text_type", json!({"name": "2.5mm", "line_spacing": 0.1})).contains("line spacing"));
}

#[test]
fn a_set_note_survives_its_file_and_a_plain_one_writes_nothing_new() {
    let (s, id) = with_note(
        "a\nb",
        "2.5mm",
        json!({"width": 50, "columns": 2, "column_height": 30, "line_spacing": 1.2,
        "paragraph_spacing": 1.5, "paragraphs": [{"from": 0, "to": 1, "list": "roman", "start": 4}, {"from": 1, "to": 2, "list": "roman"}]}),
    );
    let back = Model::read(&s.model.to_json().unwrap()).unwrap().0;
    assert_eq!(back.elements.get(id), s.model.elements.get(id));
    assert_eq!(lines(&s, id).iter().map(|l| l.1.as_str()).collect::<Vec<_>>(), ["IV. a", "V. b"]);
    let (s, id) = with_note("a", "2.5mm", json!({}));
    let v = serde_json::to_value(s.model.elements.get(id).unwrap()).unwrap().to_string();
    for key in ["width", "columns", "paragraphs", "spacing"] {
        assert!(!v.contains(key), "{v}");
    }
}

#[test]
fn a_note_set_in_what_it_cant_be_laid_out_in_is_refused() {
    let (mut s, id) = with_note("a\nb", "2.5mm", json!({}));
    for bad in [
        json!({"width": 0}),
        json!({"width": 1e6}),
        json!({"width": 50, "columns": 0}),
        json!({"width": 50, "columns": 13}),
        json!({"column_gap": -1}),
        json!({"line_spacing": 0}),
        json!({"paragraph_spacing": 1e5}),
        json!({"paragraphs": [{"from": 0, "to": 3, "list": "number"}]}),
        json!({"paragraphs": [{"from": 0, "to": 1, "list": "stars"}]}),
    ] {
        let mut p = bad.clone();
        p["id"] = json!(id);
        err(&mut s, "modify", p);
        let mut p = bad;
        p["text"] = json!("a\nb");
        p["at"] = json!([0, 0]);
        err(&mut s, "text", p);
    }
}

/// Twelve numbered items under a heading, ten lines to a column, carried on in a second note.
fn carried() -> (Session, Id, Id) {
    let text = std::iter::once("GENERAL".to_string()).chain((1..=12).map(|i| format!("Item {i}"))).collect::<Vec<_>>().join("\n");
    let (mut s, id) =
        with_note(&text, "2.5mm", json!({"width": 50, "column_height": 24, "paragraphs": [{"from": 1, "to": 13, "list": "number"}]}));
    let next = run(&mut s, "text", json!({"continues": id, "at": [9000, 0]}))["id"].as_u64().unwrap();
    (s, id, next)
}

/// Each note's lines, first to last.
fn said(s: &Session, ids: &[Id]) -> Vec<Vec<String>> {
    let of = |id: &Id| {
        let n = note(s, *id);
        let chars: Vec<char> = crate::text::flow::story(&s.model, &n).text.chars().collect();
        let l = render::note_layout(&s.model, &n);
        l.lines
            .iter()
            .map(|l| {
                let mark: String = l.mark.iter().map(|c| c.ch).collect();
                format!("{mark} {}", chars[l.start..l.end].iter().collect::<String>()).trim().to_string()
            })
            .collect()
    };
    ids.iter().map(of).collect()
}

#[test]
fn a_note_carries_on_in_another_with_its_numbers_and_every_line_is_in_one_of_them() {
    let (mut s, a, b) = carried();
    let two = said(&s, &[a, b]);
    assert_eq!((two[0].len(), two[0][5].as_str()), (6, "5. Item 5"), "{two:?}");
    assert_eq!((two[1].len(), two[1][0].as_str(), two[1][6].as_str()), (7, "6. Item 6", "12. Item 12"));
    assert_eq!(render::note_layout(&s.model, &note(&s, b)).lines[0].top, 0.0);
    // An item put in at the top moves one over; a third note takes what the second has no room for.
    let more = note(&s, a).text.replacen("\nItem 1\n", "\nNew\nItem 1\n", 1);
    run(&mut s, "modify", json!({"id": a, "text": more}));
    assert_eq!(said(&s, &[a, b])[1][0], "5. Item 5", "the heading and the line under it are in no list");
    let c = run(&mut s, "text", json!({"continues": b, "at": [18000, 0], "width": 30}))["id"].as_u64().unwrap();
    let three = said(&s, &[a, b, c]);
    assert_eq!(three.iter().map(Vec::len).sum::<usize>(), 14, "{three:?}");
    assert!(three.iter().all(|t| !t.is_empty()));
    assert_eq!((note(&s, c).width, note(&s, c).part, note(&s, a).then.len()), (Some(30.0), 2, 2));
    // One put in after the first goes between them.
    let d = run(&mut s, "text", json!({"continues": a, "at": [0, 9000], "column_height": 5}))["id"].as_u64().unwrap();
    assert_eq!(crate::text::flow::run_of(&s.model, c), [a, d, b, c]);
    assert_eq!(said(&s, &[a, d, b, c]).concat(), three.concat());
    // It lives through its file.
    let back = Model::read(&s.model.to_json().unwrap()).unwrap().0;
    assert_eq!(back.check(), Ok(()));
    assert_eq!(back.elements.get(b), s.model.elements.get(b));
}

#[test]
fn a_line_broken_between_two_notes_goes_on_at_the_width_of_the_second() {
    let words = "Contractor shall verify all dimensions and conditions at the site before starting any of the work shown here";
    let set = json!([{"from": 0, "to": 1, "list": "number"}]);
    let (mut s, a) = with_note(words, "2.5mm", json!({"width": 40, "column_height": 8, "paragraphs": set}));
    let b = run(&mut s, "text", json!({"continues": a, "at": [9000, 0], "width": 90}))["id"].as_u64().unwrap();
    let l = [a, b].map(|id| render::note_layout(&s.model, &note(&s, id)));
    assert_eq!((l[0].lines.len(), l[0].next, l[1].from), (2, Some(l[1].lines[0].start), l[1].lines[0].start));
    assert!(l[1].lines[0].mark.is_empty() && l[1].lines[0].left == l[0].lines[1].left, "under the item's text");
    assert!(l[1].lines[0].width > 40.0);
    assert_eq!(said(&s, &[a, b]).concat().join(" ").replace("  ", " "), format!("1. {words}"));
}

#[test]
fn an_item_goes_over_to_the_next_note_whole_unless_it_is_taller_than_the_note() {
    let item = "Contractor shall verify all dimensions at the site";
    let set = json!([{"from": 0, "to": 3, "list": "number"}]);
    // Two lines to an item, and room for three lines.
    let (mut s, a) = with_note(&[item; 3].join("\n"), "2.5mm", json!({"width": 50, "column_height": 12, "paragraphs": set}));
    let b = run(&mut s, "text", json!({"continues": a, "at": [9000, 0]}))["id"].as_u64().unwrap();
    let got = said(&s, &[a, b]);
    assert_eq!((got[0].len(), got[1].len()), (2, 4), "{got:?}");
    assert!(got[1][0].starts_with("2. "), "{got:?}");
    // One alone taller than the note breaks inside.
    run(&mut s, "modify", json!({"id": a, "column_height": 5}));
    let got = said(&s, &[a, b]);
    assert_eq!((got[0].len(), got[1].len()), (1, 5), "{got:?}");
}

/// A plan drawn again after an edit (held in tests to the whole plan) draws the notes after the one edited too.
#[test]
fn a_plan_drawn_again_draws_every_note_of_the_run_an_edit_moves() {
    let (mut s, _, b) = carried();
    run(&mut s, "modify", json!({"id": b, "column_height": 12}));
    let c = run(&mut s, "text", json!({"continues": b, "at": [18000, 0]}))["id"].as_u64().unwrap();
    let (level, view) = (100_000, render::plan_fit(&s.model, 100_000, 1200, 800, false));
    let (_, kept) = render::draw_near_kept(&s.model, level, view, false, None);
    let was = said(&s, &[c]);
    run(&mut s, "modify", json!({"id": b, "column_height": 18}));
    render::draw_near_kept(&s.model, level, view, false, Some(kept));
    assert_ne!(said(&s, &[c]), was);
}

#[test]
fn what_is_done_to_one_of_a_run_of_notes_holds_for_the_run() {
    let (mut s, a, b) = carried();
    // Its type and spacing are said to any of them, its text to the first.
    let text = note(&s, a).text;
    for bad in [json!({"text": "Item 9"}), json!({"runs": []}), json!({"paragraphs": []}), json!({"part": 2}), json!({"continues": null})] {
        let mut p = bad.clone();
        p["id"] = json!(b);
        let e = err(&mut s, "modify", p);
        assert!(bad.get("text").is_none() || e.contains(&format!("note {a}'s text")), "{e}");
    }
    assert!(err(&mut s, "modify", json!({"id": a, "then": []})).contains("delete"));
    let from = flow::shown(&s.model, &note(&s, b)).0;
    assert!(run(&mut s, "elements", json!({"ids": [b]})).to_string().contains(&format!("\"from\":{from},")));
    assert_eq!(text.chars().skip(from).collect::<String>(), flow::shown_text(&s.model, &note(&s, b)));
    run(&mut s, "modify", json!({"id": b, "type": "5mm"}));
    run(&mut s, "modify", json!({"id": a, "text": format!("{text}\nItem 13")}));
    assert_eq!(note(&s, a).text, format!("{text}\nItem 13"));
    assert_eq!((note(&s, a).type_name.as_str(), note(&s, b).text.as_str()), ("5mm", ""));
    assert_eq!(said(&s, &[a, b])[1].last().unwrap(), "13. Item 13", "its lists are kept");
    run(&mut s, "modify", json!({"id": b, "type": "2.5mm", "line_spacing": 1.2}));
    assert_eq!((note(&s, a).line_spacing, note(&s, a).type_name.as_str()), (Some(1.2), "2.5mm"));
    run(&mut s, "undo", json!({}));
    // The first deleted leaves the text to the next.
    let all = note(&s, a).text;
    run(&mut s, "delete", json!({"ids": [a]}));
    assert_eq!((note(&s, b).text, note(&s, b).linked()), (all.clone(), false));
    run(&mut s, "undo", json!({}));
    // The other deleted gives back what it showed.
    run(&mut s, "delete", json!({"ids": [b]}));
    assert_eq!((note(&s, a).text, note(&s, a).linked()), (all, false));
    assert_eq!(said(&s, &[a])[0].len(), 14);
    // What makes no sense is refused in words.
    assert!(err(&mut s, "text", json!({"continues": a, "text": "x", "at": [0, 0]})).contains("leave `text` out"));
    assert!(err(&mut s, "text", json!({"continues": 12, "at": [0, 0]})).contains("12"));
}

#[test]
fn copies_of_a_run_of_notes_are_a_run_and_a_copy_of_one_says_what_it_shows() {
    let (mut s, a, b) = carried();
    let two = said(&s, &[a, b]);
    let ids = |v: &serde_json::Value| v["ids"].as_array().unwrap().iter().map(|x| x.as_u64().unwrap()).collect::<Vec<_>>();
    let made = ids(&run(&mut s, "copy", json!({"ids": [a, b], "by": [0, 20000]})));
    assert_eq!(said(&s, &made), two);
    assert!(note(&s, made[1]).continues == Some(s.model.guid(made[0])));
    for (one, says) in [(a, &two[0]), (b, &two[1])] {
        let made = ids(&run(&mut s, "copy", json!({"ids": [one], "by": [0, 40000]})));
        assert!(!note(&s, made[0]).linked());
        assert_eq!(&said(&s, &made)[0], says, "as it is there, numbers and all");
    }
    assert_eq!(said(&s, &[a, b]), two, "and the run is as it was");
    // By the clipboard the same; one alone isn't cut, as the rest would say its text too.
    let pasted = |s: &mut Session, all: &[Id]| {
        run(s, "copy_to_clipboard", json!({"ids": all}));
        ids(&run(s, "paste", json!({"view": 100_000, "at": [50000, 0]})))
    };
    let made = pasted(&mut s, &[a, b]);
    assert_eq!((said(&s, &made), note(&s, made[1]).continues), (two.clone(), Some(s.model.guid(made[0]))));
    let made = pasted(&mut s, &[b]);
    assert!(!note(&s, made[0]).linked() && said(&s, &made)[0] == two[1]);
    assert!(err(&mut s, "cut_to_clipboard", json!({"ids": [b]})).contains("carries on with others"));
    run(&mut s, "cut_to_clipboard", json!({"ids": [a, b]}));
    let made = ids(&run(&mut s, "paste", json!({"view": 100_000, "at": [0, 0]})));
    assert_eq!(said(&s, &made), two);
}

/// A run is laid out once however many notes it has, and again only when one of them changes.
#[test]
fn a_long_run_is_laid_out_once() {
    let text = (1..=400).map(|i| format!("Item {i} of the general notes of this set")).collect::<Vec<_>>().join("\n");
    let (mut s, a) =
        with_note(&text, "2.5mm", json!({"width": 80, "column_height": 16, "paragraphs": [{"from": 0, "to": 400, "list": "number"}]}));
    let mut all = vec![a];
    for i in 1..=60 {
        let last = *all.last().unwrap();
        let p = json!({"continues": last, "at": [i * 9000, 0], "column_height": 16});
        all.push(run(&mut s, "text", p)["id"].as_u64().unwrap());
    }
    let first = flow::layout(&s.model, &note(&s, all[60]));
    assert!(std::sync::Arc::ptr_eq(&first, &flow::layout(&s.model, &note(&s, all[60]))));
    assert_eq!(all.iter().map(|id| flow::shown_text(&s.model, &note(&s, *id))).collect::<Vec<_>>().join("\n"), text);
    run(&mut s, "modify", json!({"id": a, "column_height": 24}));
    let l = flow::layout(&s.model, &note(&s, all[60]));
    assert!(l.from > first.from);
}

/// A document as Word puts one on the clipboard: a style sheet, a bold heading, a list in two levels whose numbers are text of
/// their own, bold in an item, a tab, an empty line and an indented paragraph.
const WORD: &str = r#"<html xmlns:o="urn:schemas-microsoft-com:office:office"><head><title>x</title><!--[if gte mso 9]><xml><w:View>Normal</w:View></xml><![endif]-->
<style><!-- /* Style Definitions */ p.MsoNormal, li.MsoNormal {margin:0in; font-size:11.0pt;}
h1 {mso-style-link:"Heading 1 Char"; margin-left:0in; font-weight:normal;}
p.Head {font-weight:bold; text-transform:uppercase}
p.MsoListParagraph {margin-left:.5in;} --></style></head><body lang=EN-US><!--StartFragment-->
<p class=Head>General notes<o:p></o:p></p>
<h1>Scope</h1>
<p class=MsoListParagraph style='text-indent:-.25in;mso-list:l0 level1 lfo1'><![if !supportLists]><span
style='mso-list:Ignore'>4.<span style='font:7.0pt "Times New Roman"'>&nbsp;&nbsp;&nbsp;&nbsp; </span></span><![endif]>Verify
all <b>dimensions</b> &amp; conditions.<o:p></o:p></p>
<p class=MsoListParagraph style='margin-left:1.0in;text-indent:-.25in;mso-list:l0 level2 lfo1'><!--[if !supportLists]--><span style='mso-list:Ignore'>a.<span>&nbsp; </span></span><!--[endif]-->At&nbsp;site</p>
<p class=MsoListParagraph style='margin-left:1.0in;text-indent:-.25in;mso-list:l0 level2 lfo1'><span style='mso-list:Ignore'>b.<span>&nbsp; </span></span>In shop</p>
<p class=MsoListParagraph style='text-indent:-.25in;mso-list:l0 level1 lfo1'><span style='mso-list:Ignore'>5.<span>&nbsp; </span></span>Paint<del>gone</del></p>
<p class=MsoNormal><o:p>&nbsp;</o:p></p>
<p class=MsoNormal style='margin-left:.5in;text-indent:-.5in'>AFF<span style='mso-tab-count:1'>&nbsp;&nbsp;&nbsp; </span>Above finished floor</p>
<p class=MsoNormal style='margin-left:.5in'>In a step</p>
<!--EndFragment--></body></html>"#;

fn listed(p: &crate::text::paste::Pasted) -> Vec<String> {
    let marks = paragraphs::marks(&p.text, &p.paragraphs);
    let line =
        |(l, (m, f)): (&str, (Option<String>, &ParagraphFormat))| format!("{}{}|{l}", "-".repeat(f.level.into()), m.unwrap_or_default());
    p.text.split('\n').zip(marks.into_iter().zip(&p.paragraphs)).map(line).collect()
}

fn bold(p: &crate::text::paste::Pasted) -> String {
    p.text.chars().zip(&p.formats).filter(|(_, f)| f.bold == Some(true)).map(|c| c.0).collect()
}

#[test]
fn word_s_numbers_indents_and_bold_come_in_as_the_notes_own() {
    let p = crate::text::paste::from_html(WORD).unwrap();
    assert_eq!(
        listed(&p),
        [
            "|GENERAL NOTES",
            "|Scope",
            "4.|Verify all dimensions & conditions.",
            "-a.|At site",
            "-b.|In shop",
            "5.|Paint",
            "|",
            "|AFF\tAbove finished floor",
            "-|In a step"
        ]
    );
    assert_eq!(bold(&p), "GENERAL NOTESdimensions");
    assert_eq!(p.paragraphs[7].hanging, Some(12.7));
    // By the command, one more item renumbers the rest.
    let (mut s, _) = with_note("x", "2.5mm", json!({}));
    let id = run(&mut s, "text", json!({"html": WORD, "at": [0, 0], "width": 80}))["id"].as_u64().unwrap();
    let n = note(&s, id);
    assert_eq!((n.text.as_str(), n.override_format), (p.text.as_str(), true));
    let mut session = Session::default();
    for bad in [json!({"html": ""}), json!({"html": "<p></p>"}), json!({"html": 3}), json!({"html": "<p>a", "text": "b"})] {
        let mut b = bad.clone();
        b["at"] = json!([0, 0]);
        assert!(session.execute("text", &b).is_err(), "{bad}");
    }
}

#[test]
fn lists_of_a_web_page_and_of_google_docs_come_in_with_their_kinds_and_starts() {
    let html = "<meta charset='utf-8'><b style=\"font-weight:normal;\" id=\"docs-internal\"><ol start=3><li>three<ul><li>dot</ul><li><p>four</p><p>more of four</p>\
        <ol type=a><li style=\"list-style-type:lower-roman\"><p><span style=\"font-weight:700\">deep</span></p></li></ol><li value=9>nine</ol></b>\
        <div>after<br>broken</div><table><tr><td><p>A</p></td><td><b>B</b></td></tr><tr><td>C<td>D</table>";
    let p = crate::text::paste::from_html(html).unwrap();
    assert_eq!(
        listed(&p),
        ["3.|three", "-•|dot", "4.|four", "-|more of four", "-i.|deep", "9.|nine", "|after", "|broken", "|A\tB", "|C\tD"]
    );
    assert_eq!(bold(&p), "deepB");
    // A number a note can't write stays as it was written.
    let p = crate::text::paste::from_html(
        "<p style='mso-list:l0 level2 lfo1'><span style='mso-list:Ignore'>1.2<span>&nbsp;</span></span>Doors</p>",
    );
    assert_eq!(listed(&p.unwrap()), ["|1.2\tDoors"]);
}

#[test]
fn numbers_typed_or_pasted_as_text_are_read_where_they_are_a_list() {
    let p = |s: &str| listed(&crate::text::paste::from_text(s));
    assert_eq!(
        p("NOTES\r\n1.\tOne\r\na.\tSub\r\nb.\tSub\r\ni.\tDeep\r\n2.\tTwo\r\n•\tDot\r\n3.\tThree\r\n"),
        ["|NOTES", "1.|One", "-a.|Sub", "-b.|Sub", "--i.|Deep", "2.|Two", "-•|Dot", "3.|Three"]
    );
    assert_eq!(p("7) seven\n8) eight"), ["7.|seven", "8.|eight"]);
    assert_eq!(p("h.\tx\ni.\ty\nj.\tz"), ["h.|x", "i.|y", "j.|z"]);
    // No list: an initial, a year, a sum, a dash alone.
    for s in ["A. Smith, architect", "In 1998. Then", "1. only this", "- 4 mm", "1.5 m wide\n2.5 m high", "see note\n"] {
        assert_eq!(crate::text::paste::from_text(s).paragraphs.iter().filter(|f| f.list.is_some()).count(), 0, "{s}");
    }
}

#[test]
fn any_html_is_read_without_harm() {
    use crate::text::paste::{from_html, from_text};
    let mut seed = 7u64;
    let mut rand = |n: usize| {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (seed >> 33) as usize % n
    };
    let bits = [
        "<",
        ">",
        "</",
        "<p",
        "<li>",
        "<ol start=",
        "<table><tr><td>",
        "'",
        "\"",
        "=",
        "style='",
        "mso-list:l0 level9 lfo1",
        "mso-list:Ignore",
        "&",
        "&#x110000;",
        "&#0;",
        ";",
        "<!--",
        "-->",
        "<style>",
        "a.b{margin:1e999in}",
        "é",
        "字",
        " ",
        "<br>",
        "4.",
        "</p>",
        "</li>",
        "<span ",
        "mso-tab-count:99",
        "99999999999.",
        "\n",
    ];
    for _ in 0..3000 {
        let s: String = (0..rand(40)).map(|_| bits[rand(bits.len())]).collect();
        for p in [from_html(&s), Some(from_text(&s))].into_iter().flatten() {
            assert_eq!((p.paragraphs.len(), p.formats.len()), (paragraphs::count(&p.text), p.text.chars().count()), "{s:?}");
            let set = paragraphs::paragraphs(&p.paragraphs);
            paragraphs::check("t", &set, p.paragraphs.len()).unwrap_or_else(|e| panic!("{s:?}: {e}"));
        }
    }
    let long = from_html(&"<p>word word</p>".repeat(20_000)).unwrap();
    assert!(long.cut && long.text.chars().count() <= crate::text::MAX_NOTE);
    from_html(&"<a \"".repeat(200_000));
    from_html(&"<div>".repeat(200_000));
}

#[test]
fn words_are_found_and_replaced_in_every_kind_of_text_and_a_note_keeps_its_lists_and_bold() {
    let set = json!([{"from": 1, "to": 3, "list": "number"}]);
    let bold = json!([{"from": 6, "to": 12, "bold": true}]);
    let (mut s, a) =
        with_note("Paint\nMaster suite\nThe MASTER bath", "2.5mm", json!({"paragraphs": set, "runs": bold, "override_format": true}));
    let sheet = id_of(&run(&mut s, "sheet", json!({"number": "A1", "name": "Master Plan"})));
    let on = id_of(&run(&mut s, "text", json!({"text": "Masterpiece", "at": [10, 10], "view": "A1"})));
    let find = |s: &mut Session, p: Value| {
        let r = run(s, "find_replace", p);
        let ids: Vec<Id> = r["texts"].as_array().unwrap().iter().map(|t| t["id"].as_u64().unwrap()).collect();
        (r["found"].as_u64().unwrap(), ids)
    };
    let before = s.model.clone();
    let mut all = vec![a, sheet, on];
    all.sort_unstable();
    assert_eq!(find(&mut s, json!({"find": "master"})), (4, all));
    assert_eq!(find(&mut s, json!({"find": "master", "whole": true, "in": ["notes"]})), (2, vec![a]));
    assert_eq!(find(&mut s, json!({"find": "MASTER", "case": true})), (1, vec![a]));
    assert_eq!(find(&mut s, json!({"find": "master", "view": "A1"})).0, 2);
    assert_eq!(find(&mut s, json!({"find": "master", "ids": [on]})), (1, vec![on]));
    assert!(s.model.elements.iter().eq(before.elements.iter()), "finding changes nothing");
    let steps = s.history().len();
    assert_eq!(run(&mut s, "find_replace", json!({"find": "master", "with": "Primary", "whole": true}))["replaced"], 3);
    assert_eq!(s.history().len(), steps + 1);
    let n = note(&s, a);
    assert_eq!(n.text, "Paint\nPrimary suite\nThe Primary bath");
    assert_eq!((n.runs.len(), n.runs[0].from, n.runs[0].to, n.paragraphs[0].to), (1, 6, 13, 3), "bold on the word, the list as it was");
    assert!(matches!(s.model.elements.get(sheet), Some(Element::Sheet(x)) if x.name == "Primary Plan"));
    assert_eq!(note(&s, on).text, "Masterpiece");
    assert_eq!(run(&mut s, "find_replace", json!({"find": "zzz", "with": "a"}))["replaced"], 0);
    for bad in
        [json!({}), json!({"find": ""}), json!({"find": "a\nb"}), json!({"find": "a", "in": ["walls"]}), json!({"find": "a", "with": 3})]
    {
        err(&mut s, "find_replace", bad);
    }
    // All of a note taken out leaves none: refused, and nothing is changed.
    assert!(err(&mut s, "find_replace", json!({"find": "Masterpiece", "with": ""})).contains("needs text"));
}

#[test]
fn words_are_found_in_the_note_of_a_run_that_shows_them() {
    let (mut s, a, b) = carried();
    let of = |s: &mut Session, p: Value| {
        run(s, "find_replace", p)["texts"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| (t["id"].as_u64().unwrap(), t["count"].as_u64().unwrap()))
            .collect::<Vec<_>>()
    };
    let got = of(&mut s, json!({"find": "item"}));
    assert_eq!((got[0].0, got[1].0, got[0].1 + got[1].1), (a, b, 12));
    run(&mut s, "find_replace", json!({"find": "Item", "with": "Note", "ids": [b]}));
    let two = said(&s, &[a, b]);
    assert!(two[0].iter().skip(1).all(|l| l.contains("Item")) && two[1].iter().all(|l| l.contains("Note")), "{two:?}");
}

#[test]
fn a_type_of_all_capitals_draws_capitals_and_keeps_the_text_as_typed() {
    let (mut s, id) = with_note("Verify é ß 2x4", "2.5mm", json!({}));
    let wide = render::note_layout(&s.model, &note(&s, id)).width;
    run(&mut s, "text_type", json!({"name": "2.5mm", "all_caps": true}));
    let l = render::note_layout(&s.model, &note(&s, id));
    assert_eq!(l.lines[0].chars.iter().map(|c| c.ch).collect::<String>(), "VERIFY É ß 2X4");
    assert!(l.width > wide && note(&s, id).text == "Verify é ß 2x4");
    let back = Model::from_json(&s.model.to_json().unwrap()).unwrap();
    assert!(back.text_types["2.5mm"].all_caps);
    run(&mut s, "text_type", json!({"name": "2.5mm", "all_caps": false}));
    assert_eq!(render::note_layout(&s.model, &note(&s, id)).width, wide);
}

#[test]
fn misspelled_words_are_listed_where_asked_and_the_projects_own_are_right() {
    let (mut s, id) = with_note("Contracter to recieve muntins, recieve ADAAG", "2.5mm", json!({}));
    run(&mut s, "sheet", json!({"number": "A1", "name": "Detials"}));
    let words = |v: Value| {
        v["words"]
            .as_array()
            .unwrap()
            .iter()
            .map(|w| (w["word"].as_str().unwrap().to_string(), w["count"].as_u64().unwrap()))
            .collect::<Vec<_>>()
    };
    let steps = s.history().len();
    let all = run(&mut s, "check_spelling", json!({}));
    let mut found = words(all);
    found.sort();
    let is = |w: &str, n: u64| (w.to_string(), n);
    assert_eq!(found, [is("ADAAG", 1), is("Contracter", 1), is("Detials", 1), is("recieve", 2)]);
    assert_eq!(words(run(&mut s, "check_spelling", json!({"in": ["sheets"]}))), [is("Detials", 1)]);
    assert_eq!(s.history().len(), steps);
    run(&mut s, "spelling_words", json!({"add": ["Adaag"]}));
    assert_eq!(words(run(&mut s, "check_spelling", json!({"ids": [id]}))), [is("Contracter", 1), is("recieve", 2)]);
    let back = Model::from_json(&s.model.to_json().unwrap()).unwrap();
    assert!(back.spelling_words.contains("Adaag"));
    run(&mut s, "spelling_words", json!({"remove": ["Adaag"]}));
    assert!(s.model.spelling_words.is_empty());
    assert!(
        s.execute("spelling_words", &json!({"add": ["two words"]})).is_err()
            && s.execute("spelling_words", &json!({"remove": ["nope"]})).is_err()
    );
    assert!(s.execute("check_spelling", &json!({"english": "scots"})).is_err());
    s.model_mut().language = crate::language::Language::French;
    assert!(s.execute("check_spelling", &json!({})).is_err() && s.execute("check_spelling", &json!({"english": "both"})).is_ok());
}

#[test]
fn a_replace_leaves_the_texts_in_groups_and_says_how_many() {
    let (mut s, grouped) = with_note("Master bath, master bed", "2.5mm", json!({}));
    let free = run(&mut s, "text", json!({"text": "Master plan", "at": [0, 3000]}))["id"].as_u64().unwrap() as Id;
    let table = run(&mut s, "table", json!({"at": [0, 9000], "columns": [{"heading": "Master"}], "rows": [["x"]]}));
    let _ = table;
    run(&mut s, "create_group", json!({"ids": [grouped]}));
    let r = run(&mut s, "find_replace", json!({"find": "master", "with": "Primary", "in": ["notes"]}));
    assert_eq!((r["replaced"].as_u64(), r["in_groups"].as_u64()), (Some(1), Some(2)), "{r}");
    assert_eq!((note(&s, free).text.as_str(), note(&s, grouped).text.as_str()), ("Primary plan", "Master bath, master bed"));
    let steps = s.history().len();
    let r = run(&mut s, "find_replace", json!({"find": "master", "with": "Primary", "in": ["notes"]}));
    assert_eq!((r["replaced"].as_u64(), s.history().len()), (Some(0), steps));
    let r = run(&mut s, "find_replace", json!({"find": "master", "with": "Primary", "in": ["tables"]}));
    assert_eq!(r["replaced"].as_u64(), Some(1), "a column's heading: {r}");
}

#[test]
fn marks_that_begin_no_element_are_read_once() {
    let start = std::time::Instant::now();
    for html in ["<".repeat(300_000), "< ".repeat(200_000)] {
        assert!(crate::text::paste::from_html(&html).unwrap().text.starts_with('<'));
    }
    assert!(start.elapsed().as_secs() < 20);
}

/// A note on a sheet is written and pulled at the size it is drawn there, whatever scale the project's views are at.
#[test]
fn a_note_sketched_on_a_sheet_is_drawn_as_the_sheet_draws_it() {
    let mut s = Session::new();
    run(&mut s, "sheet", json!({"number": "A1", "name": "Notes"}));
    let id = id_of(&run(&mut s, "text", json!({"text": "Verify", "view": "A1", "at": [100, 200], "leader": [60, 150]})));
    let on = crate::sheet::draw(&s.model, s.model.sheets()[0]).unwrap();
    // Each line drawn: where from, and its width.
    fn lines<'a>(of: impl Iterator<Item = &'a Prim>, out: &mut Vec<((f32, f32), f32)>) {
        for p in of {
            match p {
                Prim::Line { pts, width, .. } => out.push((pts[0], *width)),
                Prim::Fill { rings, .. } => out.push((rings[0][0], 0.0)),
                Prim::Text { fallback, .. } => lines(fallback.iter(), out),
                _ => {}
            }
        }
    }
    let (mut drawn, mut sketched) = (Vec::new(), Vec::new());
    lines(on.prims.iter().zip(&on.owners).filter(|(_, o)| **o == Some(id)).map(|(p, _)| p), &mut drawn);
    lines(render::sketch(&s.model, on.view, id, &s.model.elements[&id]).prims.iter(), &mut sketched);
    assert!(drawn.len() > 2);
    assert_eq!(sketched, drawn);
}
