//! Reference sections: marks that open another section and print its number, name and sheet, driven through commands as a
//! front end drives them.

use serde_json::{Value, json};

use crate::engine::Session;
use crate::geom::P2;
use crate::model::{Element, Id, Section};
use crate::render::{self, Drawing, Part, View};

fn run(s: &mut Session, c: &str, p: Value) -> Value {
    s.execute(c, &p).unwrap_or_else(|e| panic!("{c} {p}: {e}"))
}

/// The error of a command that must be refused, and leave the model as it was.
fn err(s: &mut Session, c: &str, p: Value) -> String {
    let before = s.model.clone();
    let e = s.execute(c, &p).err().unwrap_or_else(|| panic!("{c} {p} was accepted"));
    assert_eq!(s.model, before, "{c} {p} changed the model");
    e
}

fn id_of(v: &Value) -> Id {
    v["id"].as_u64().unwrap_or_else(|| panic!("no id in {v}"))
}

fn section(s: &Session, id: Id) -> &Section {
    let Some(Element::Section(v)) = s.model.elements.get(id) else { panic!("{id} isn't a section") };
    v
}

fn described(s: &Session, id: Id) -> Value {
    crate::commands::element_json(&s.model, id)
}

/// A wall 12 m long, `Cut`, number 1, across it, drawn third on sheet S-301, and a reference section to it 6 m further on.
fn project() -> (Session, Id, Id) {
    let mut s = Session::new();
    run(&mut s, "wall", json!({"points": [[0, 0], [12000, 0]]}));
    let cut = id_of(&run(&mut s, "section", json!({"name": "Cut", "number": "1", "start": [2000, -1000], "end": [2000, 1000]})));
    run(&mut s, "sheet", json!({"number": "S-301", "name": "Sections", "title_block": "none"}));
    run(&mut s, "place", json!({"sheet": "S-301", "view": "Cut", "detail_number": 3}));
    let mark = id_of(&run(&mut s, "section", json!({"target": "Cut", "start": [8000, -1000], "end": [8000, 1000]})));
    (s, cut, mark)
}

fn plan(s: &Session) -> Drawing {
    let level = s.model.view_named("Level 1").unwrap();
    render::draw(&s.model, level, View { scale: 0.05, cx: 5000.0, cy: 0.0, width: 1200, height: 600, angle: 0.0 })
}

/// What a plan letters for `mark`, stroke by stroke, each point from where its line starts.
fn lettered(s: &Session, mark: Id) -> Vec<Vec<(f32, f32)>> {
    let d = plan(s);
    let (x, y) = d.view.px(section(s, mark).start);
    d.paint_prims()
        .filter(|(i, _)| d.owners[*i] == Some(mark) && d.parts[*i] == Part::Text)
        .map(|(_, p)| p.points().into_iter().map(|q| (q.0 - x, q.1 - y)).collect())
        .collect()
}

/// Whether the plan letters `a` and `b` alike, stroke for stroke, to a hundredth of a pixel.
fn lettered_alike(s: &Session, a: Id, b: Id) -> bool {
    let (a, b) = (lettered(s, a), lettered(s, b));
    let near = |p: &(f32, f32), q: &(f32, f32)| (p.0 - q.0).abs() < 0.01 && (p.1 - q.1).abs() < 0.01;
    !a.is_empty() && a.len() == b.len() && a.iter().zip(&b).all(|(a, b)| a.len() == b.len() && a.iter().zip(b).all(|(p, q)| near(p, q)))
}

#[test]
fn a_reference_section_is_a_mark_and_no_view() {
    let (s, cut, mark) = project();
    assert_eq!(section(&s, mark).target, Some(s.model.guid(cut)));
    assert_eq!((s.model.section_opened(mark), s.model.section_opened(cut)), (Some(cut), Some(cut)));
    // It isn't among the views, nor in the browser, and takes no name from them.
    assert!(s.model.view_name(mark).is_none() && !s.model.views().contains(&mark));
    assert_eq!(s.model.view_named("Cut"), Some(cut));
    let rows = crate::browser::rows(&s.model, crate::browser::Tree::Views);
    assert!(rows.iter().any(|r| r.element == Some(cut)) && rows.iter().all(|r| r.element != Some(mark)));
    // It says what it opens.
    let said = described(&s, mark);
    assert_eq!((&said["name"], &said["number"], &said["target_name"]), (&json!("Cut"), &json!("1"), &json!("Cut")), "{said}");
    assert_eq!(said["target_id"], json!(cut));
}

#[test]
fn what_needs_a_drawing_refuses_it_and_names_the_section_it_opens() {
    let (mut s, cut, mark) = project();
    run(&mut s, "sheet", json!({"number": "S-302", "title_block": "none"}));
    for (c, p) in [
        ("place", json!({"sheet": "S-302", "view": mark})),
        ("text", json!({"view": mark, "at": [0, 0], "text": "Note"})),
        ("crop", json!({"view": mark, "region": [[0, 0], [1000, 1000]]})),
        ("scale", json!({"view": mark, "scale": 20})),
        ("duplicate_view", json!({"view": mark})),
        ("detail_view", json!({"parent": mark, "region": [[0, 0], [1000, 1000]]})),
    ] {
        let e = err(&mut s, c, p);
        assert!(e.contains("reference section") && e.contains(&format!("Cut ({cut})")), "{c}: {e}");
    }
    assert!(crate::export::kind_of(&s.model, Some(mark)).is_none());
    assert!(!crate::orient::targets(&s.model, None).iter().any(|(_, id, _)| *id == mark));
}

#[test]
fn its_head_is_the_head_of_the_section_it_opens() {
    let (mut s, cut, mark) = project();
    // Of one type, the two are lettered alike: the name, and `3/S-301` under it.
    assert!(lettered_alike(&s, cut, mark));
    // Whatever the section's name, its number and its sheet become.
    let before = lettered(&s, mark);
    run(&mut s, "modify", json!({"id": cut, "name": "Cut at the stair"}));
    assert_ne!(lettered(&s, mark).len(), before.len());
    assert!(lettered_alike(&s, cut, mark));
    let sheet = s.model.sheet_numbered("S-301").unwrap();
    run(&mut s, "modify", json!({"id": sheet, "number": "S-310"}));
    assert!(lettered_alike(&s, cut, mark));
}

#[test]
fn a_section_type_may_letter_the_sheet_and_the_number_there() {
    let (mut s, cut, mark) = project();
    run(&mut s, "section_type", json!({"name": "By sheet", "heading": {"label": "{number}: {detail_number}/{sheet}"}}));
    run(&mut s, "section_type", json!({"name": "Similar", "heading": {"label": "{number} SIM {detail_number}/{sheet}"}}));
    run(&mut s, "modify", json!({"ids": [cut, mark], "type": "By sheet"}));
    assert_eq!(described(&s, cut)["heading_text"], json!("1: 3/S-301"));
    assert_eq!(described(&s, mark)["heading_text"], json!("1: 3/S-301"));
    // How it looks is its own: a type of its own tells it apart.
    run(&mut s, "modify", json!({"id": mark, "type": "Similar"}));
    assert_eq!(described(&s, mark)["heading_text"], json!("1 SIM 3/S-301"));
    // The section's number changed, the mark's follows; on no sheet, the sheet is blank.
    run(&mut s, "modify", json!({"id": cut, "number": "4"}));
    let port = s.model.elements.iter().find_map(|(id, e)| matches!(e, Element::Viewport(_)).then_some(*id)).unwrap();
    run(&mut s, "delete", json!({"id": port}));
    assert_eq!(described(&s, cut)["heading_text"], json!("4: /"));
    assert_eq!(described(&s, mark)["heading_text"], json!("4 SIM /"));
    // An elevation's heading has no such values.
    let e = err(&mut s, "elevation_type", json!({"name": "By sheet", "heading": {"label": "{sheet}"}}));
    assert!(e.contains("isn't a heading value"), "{e}");
}

#[test]
fn it_is_of_the_type_of_the_section_it_opens_unless_told() {
    let (mut s, cut, _) = project();
    run(&mut s, "section_type", json!({"name": "Heads", "numbering": {"mode": "auto"}}));
    run(&mut s, "modify", json!({"id": cut, "type": "Heads"}));
    let like = run(&mut s, "section", json!({"target": cut, "start": [9000, -1000], "end": [9000, 1000]}));
    assert_eq!((&like["type"], &like["name"], &like["number"]), (&json!("Heads"), &json!("Cut"), &json!("1")), "{like}");
    // At an automatic type it takes no number of its own: the next section does.
    assert!(section(&s, id_of(&like)).number.is_none());
    let next = run(&mut s, "section", json!({"type": "Heads", "start": [10000, -1000], "end": [10000, 1000]}));
    assert_eq!(next["number"], json!("2"));
}

#[test]
fn it_opens_a_section_that_is_a_view_and_holds_nothing_of_a_view() {
    let (mut s, _, mark) = project();
    let line = json!({"start": [9000, -1000], "end": [9000, 1000]});
    let with = |more: Value| {
        let mut p = line.clone();
        for (k, v) in more.as_object().unwrap() {
            p[k] = v.clone();
        }
        p
    };
    run(&mut s, "elevation", json!({"facing": "north"}));
    for (more, says) in [
        (json!({"target": "Nowhere"}), "isn't a section with a view of its own"),
        (json!({"target": "Level 1"}), "isn't a section with a view of its own"),
        (json!({"target": "North"}), "isn't a section with a view of its own"),
        (json!({"target": mark}), "isn't a section with a view of its own"),
        (json!({"target": "Cut", "name": "Other"}), "leave `name` out"),
        (json!({"target": "Cut", "number": "9"}), "leave `number` out"),
        (json!({"target": "Cut", "depth": 3000}), "leave `depth` out"),
    ] {
        let e = err(&mut s, "section", with(more));
        assert!(e.contains(says), "{e}");
    }
    for (more, says) in [
        (json!({"id": mark, "target": mark}), "isn't a section with a view of its own"),
        (json!({"id": mark, "name": "Other"}), "its `name` is section"),
        (json!({"id": mark, "crop": [0, 3000]}), "its `crop` is section"),
        (json!({"id": mark, "depth": 3000}), "its `depth` is section"),
    ] {
        let e = err(&mut s, "modify", more);
        assert!(e.contains(says), "{e}");
    }
}

#[test]
fn a_file_edited_by_hand_is_held_to_the_same() {
    let (s, cut, mark) = project();
    let held = |change: &dyn Fn(&mut Section)| {
        let mut m = (*s.model).clone();
        let Some(Element::Section(v)) = m.elements.get_mut(mark) else { panic!() };
        change(v);
        m.check().unwrap_err()
    };
    assert!(held(&|v| v.depth = Some(3000.0)).contains("leave `depth` out"));
    assert!(held(&|v| v.number = Some("9".into())).contains("leave `number` out"));
    let itself = s.model.guid(mark);
    assert!(held(&|v| v.target = Some(itself)).contains("a reference section itself"));
    let wall = s.model.elements.iter().find_map(|(id, e)| matches!(e, Element::Wall(_)).then(|| s.model.guid(*id))).unwrap();
    assert!(held(&|v| v.target = Some(wall)).contains("a reference section opens a section"));
    // The section it opens can't become one while a mark opens it.
    let mut m = (*s.model).clone();
    let Some(Element::Section(v)) = m.elements.get_mut(cut) else { panic!() };
    v.target = Some(itself);
    assert!(m.check().is_err());
}

#[test]
fn a_section_turns_into_a_reference_and_back() {
    let (mut s, cut, _) = project();
    let other =
        id_of(&run(&mut s, "section", json!({"name": "Other", "number": "2", "start": [5000, -1000], "end": [5000, 1000], "depth": 4000})));
    run(&mut s, "crop", json!({"view": other}));
    // It lets go of what only a view has; its line stays.
    run(&mut s, "modify", json!({"id": other, "target": "Cut"}));
    let v = section(&s, other).clone();
    assert_eq!((v.target, v.start), (Some(s.model.guid(cut)), P2(5000.0, -1000.0)));
    assert!(v.number.is_none() && v.depth.is_none() && v.crop.is_none());
    assert!(s.model.view_named("Other").is_none(), "its name is free again");
    // And a view of its own again, it takes a name as a new one does, or the one given.
    run(&mut s, "modify", json!({"id": other, "target": null}));
    assert_eq!(s.model.view_name(other), Some("Section 1"));
    run(&mut s, "modify", json!({"id": other, "target": cut}));
    run(&mut s, "modify", json!({"id": other, "target": null, "name": "Back"}));
    assert_eq!(s.model.view_name(other), Some("Back"));
    // One that is drawn on a sheet, or drawn in, stays a view: what is on it would have nowhere to be.
    let e = err(&mut s, "modify", json!({"id": cut, "target": other}));
    assert!(e.contains("reference section"), "{e}");
    run(&mut s, "text", json!({"view": other, "at": [0, 0], "text": "Note"}));
    let e = err(&mut s, "modify", json!({"id": other, "target": cut}));
    assert!(e.contains("no drawing of its own to hold it"), "{e}");
}

#[test]
fn it_goes_with_the_section_it_opens_and_its_copy_opens_the_same() {
    let (mut s, cut, mark) = project();
    let copy = run(&mut s, "copy", json!({"ids": [mark], "by": [1000, 0]}))["ids"][0].as_u64().unwrap();
    assert_eq!(s.model.section_opened(copy), Some(cut));
    // Its ends stretch along its line, which shows nothing.
    run(&mut s, "move", json!({"ids": [mark], "by": [0, 500], "end": "end"}));
    assert_eq!(section(&s, mark).end, P2(8000.0, 1500.0));
    // Another view takes the section's place on its sheet: the section stays while a mark opens it.
    run(&mut s, "section", json!({"name": "Other", "start": [5000, -1000], "end": [5000, 1000]}));
    let e = err(&mut s, "replace_view", json!({"sheet": "S-301", "view": "Cut", "with": "Other", "delete_source": true}));
    assert!(e.contains("a reference section opens the replaced view"), "{e}");
    run(&mut s, "delete", json!({"id": cut}));
    assert!([cut, mark, copy].iter().all(|id| s.model.elements.get(*id).is_none()));
}

#[test]
fn a_file_keeps_it() {
    let (s, cut, mark) = project();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("reference.bimc");
    let mut saved = s.clone();
    run(&mut saved, "save", json!({"path": path}));
    let mut again = Session::new();
    let opened = run(&mut again, "open", json!({"path": path}));
    assert!(opened.get("left_out").is_none(), "{opened}");
    assert_eq!(again.model.section_opened(mark), Some(cut));
    // A section that is a view says nothing of it in the file.
    let file: Value = serde_json::from_str(&again.model.to_json().unwrap()).unwrap();
    assert!(file["elements"][cut.to_string()].get("target").is_none());
}

#[test]
fn a_plan_drawn_again_letters_the_sheet_a_section_went_on() {
    let (mut s, cut, _) = project();
    let level = s.model.view_named("Level 1").unwrap();
    let view = View { scale: 0.05, cx: 5000.0, cy: 0.0, width: 1200, height: 600, angle: 0.0 };
    let sheet = s.model.sheet_numbered("S-301").unwrap();
    let port = s.model.elements.iter().find_map(|(id, e)| matches!(e, Element::Viewport(_)).then_some(*id)).unwrap();
    let (_, mut kept) = render::draw_near_kept(&s.model, level, view, false, None);
    // The draw again is held to the whole plan by its twin (`draw_kept`).
    for (c, p) in [
        ("modify", json!({"id": sheet, "number": "S-310"})),
        ("modify", json!({"id": port, "detail_number": 7})),
        ("modify", json!({"id": cut, "name": "Cut at the stair"})),
        ("delete", json!({"id": port})),
    ] {
        run(&mut s, c, p);
        let (_, next) = render::draw_near_kept(&s.model, level, view, false, Some(kept));
        // What is gone and had no box in the plan has it drawn whole, which is as right.
        assert!(next.again || c == "delete", "{c} draws the marks again, not the whole plan");
        kept = next;
    }
}

/// And so does a callout's mark, of the view it opens.
#[test]
fn a_plan_drawn_again_letters_the_sheet_a_callouts_view_went_on() {
    let (mut s, ..) = project();
    let level = s.model.view_named("Level 1").unwrap();
    let view = View { scale: 0.05, cx: 5000.0, cy: 0.0, width: 1200, height: 600, angle: 0.0 };
    let edge = id_of(&run(&mut s, "drafting_view", json!({"name": "Edge"})));
    run(&mut s, "detail_line", json!({"view": edge, "start": [0, 0], "end": [1000, 0]}));
    let mark = id_of(&run(&mut s, "detail_view", json!({"parent": "Level 1", "region": [[4000, -500], [5000, 500]], "drafting": edge})));
    let port = id_of(&run(&mut s, "place", json!({"sheet": "S-301", "view": edge, "detail_number": 4})));
    let sheet = s.model.sheet_numbered("S-301").unwrap();
    let letters = |d: &Drawing| (0..d.prims.len()).filter(|i| d.owners[*i] == Some(mark) && d.parts[*i] == Part::Text).count();
    let (d, mut kept) = render::draw_near_kept(&s.model, level, view, false, None);
    let mut was = letters(&d);
    for (c, p) in [
        ("modify", json!({"id": port, "detail_number": 444})),
        ("modify", json!({"id": sheet, "number": "S-30111"})),
        ("modify", json!({"id": port, "detail_number": null})),
    ] {
        run(&mut s, c, p);
        // Held to the whole plan by its twin.
        let (d, next) = render::draw_near_kept(&s.model, level, view, false, Some(kept));
        assert!(next.again && letters(&d) != was, "{c} draws the mark again");
        (kept, was) = (next, letters(&d));
    }
}

/// A plan has room for a callout that prints a reference, wherever its mark stands and however the plan is turned. One that prints none
/// takes none, so a sheet drawn before there were such references stays as it was.
#[test]
fn a_plans_frame_takes_in_the_callouts_that_print_a_reference() {
    for (region, mark, turned) in [
        ([[11500, -500], [12500, 500]], None, false),
        ([[-500, -500], [500, 500]], Some(P2(-1500.0, -1800.0)), false),
        ([[-500, -500], [500, 500]], Some(P2(600.0, 2400.0)), true),
    ] {
        let (mut s, ..) = project();
        if turned {
            run(&mut s, "location", json!({"name": "Internal", "angle": 30}));
            run(&mut s, "graphics", json!({"view": "Level 1", "orientation": "true_north"}));
        }
        let level = s.model.view_named("Level 1").unwrap();
        let scale = crate::graphics::scale_of(&s.model, level);
        let framed = |s: &Session| crate::sheet::framing(&s.model, level, scale).unwrap();
        let bare = framed(&s);
        assert_eq!(bare.angle != 0.0, turned);
        let edge = id_of(&run(&mut s, "drafting_view", json!({"name": "Edge"})));
        run(&mut s, "detail_line", json!({"view": edge, "start": [0, 0], "end": [1000, 0]}));
        let callout = id_of(&run(&mut s, "detail_view", json!({"parent": "Level 1", "region": region, "drafting": edge})));
        if let Some(Element::DetailView(v)) = std::sync::Arc::make_mut(&mut s.model).elements.get_mut(callout) {
            v.mark = mark;
        }
        assert_eq!(framed(&s), bare, "a callout that prints no reference");
        run(&mut s, "place", json!({"sheet": "S-301", "view": edge, "detail_number": 4}));
        let view = framed(&s);
        assert_ne!(view, bare);
        let d = render::draw(&s.model, level, view);
        let drawn: Vec<(f32, f32)> = d.paint_prims().filter(|(i, _)| d.owners[*i] == Some(callout)).flat_map(|(_, p)| p.points()).collect();
        assert!(drawn.len() > 40, "its boundary, its circle and its letters");
        for (x, y) in drawn {
            assert!(
                (0.0..=view.width as f32).contains(&x) && (0.0..=view.height as f32).contains(&y),
                "{region:?}: ({x}, {y}) in {view:?}"
            );
        }
    }
}
