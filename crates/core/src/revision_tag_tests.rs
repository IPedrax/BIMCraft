//! Tags drawn by annotation families, and the revision tag: a triangle with the number, placed with each cloud, changed as any
//! family is.

use serde_json::{Value, json};

use crate::engine::Session;
use crate::geom::P2;
use crate::model::{Element, Id, Tag};
use crate::revisions::{CLOUD, TAG};

fn run(s: &mut Session, id: &str, p: Value) -> Value {
    s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"))
}

fn id_of(v: &Value) -> Id {
    v.as_u64().unwrap_or_else(|| panic!("an id, not {v}"))
}

/// A square cloud, 1 m on a side from the origin, in `view`: it and its tag.
fn cloud(s: &mut Session, view: &str) -> (Id, Id) {
    let points = json!([[0, 0], [1000, 0], [1000, 1000], [0, 1000]]);
    let r = run(s, "detail_line", json!({"view": view, "points": points, "closed": true, "cloud": 200}));
    (id_of(&r["id"]), id_of(&r["tag"]))
}

fn tag(s: &Session, id: Id) -> Tag {
    match s.model.elements.get(id) {
        Some(Element::Tag(t)) => t.clone(),
        e => panic!("a tag, not {e:?}"),
    }
}

fn said(s: &Session, id: Id) -> String {
    s.model.tag_text(&tag(s, id))
}

/// How many of the things drawing `view` draws are of element `id`.
fn drawn(s: &Session, view: &str, id: Id) -> usize {
    let m = &s.model;
    let d = match m.sheet_numbered(view) {
        Some(sheet) => crate::sheet::draw(m, sheet),
        None => crate::sheet::draw_view(m, m.view_named(view).expect("a view"), 0.02),
    }
    .expect("a drawing");
    d.owners.iter().filter(|o| **o == Some(id)).count()
}

#[test]
fn a_cloud_gets_a_triangle_with_its_revisions_number() {
    let mut s = Session::new();
    run(&mut s, "revision", json!({"number": "A7", "date": "2/3/2026"}));
    let (c, t) = cloud(&mut s, "Level 1");
    assert_eq!(said(&s, t), "A7");
    let ty = &s.model.tag_types[TAG];
    assert_eq!((ty.of.as_str(), s.model.tag_defaults[CLOUD].as_str()), (CLOUD, TAG));
    assert_eq!(s.model.families[TAG].symbols.len(), 3, "a mask, a triangle and a label");
    // Past the top right corner of the cloud, at the plan's scale, and clear of it.
    let (_, head) = s.model.tag_head(&tag(&s, t)).expect("a head");
    assert!(head.0 > 1000.0 && head.1 > 1000.0 && head.0 < 2500.0 && head.1 < 2500.0, "{head:?}");
    assert!(drawn(&s, "Level 1", t) >= 3);
    // A second cloud makes no second type; one asked to have none has none.
    let r = run(&mut s, "detail_line", json!({"centre": [9000, 0], "radius": 500, "cloud": "paper", "tag": false}));
    assert!(r.get("tag").is_none());
    cloud(&mut s, "Level 1");
    assert_eq!(s.model.tag_types.values().filter(|t| t.of == CLOUD).count(), 1);
    // The number is read, never kept.
    run(&mut s, "revision", json!({"id": "A7", "number": "B"}));
    assert_eq!(said(&s, t), "B");
    run(&mut s, "delete", json!({"ids": [c]}));
    assert!(s.model.elements.get(t).is_none(), "a tag goes with its cloud");
}

#[test]
fn its_family_is_changed_as_any_other() {
    let mut s = Session::new();
    run(&mut s, "revision", json!({"date": "2/3/2026"}));
    let (_, t) = cloud(&mut s, "Level 1");
    let before = drawn(&s, "Level 1", t);
    let mut symbols = serde_json::to_value(&s.model.families[TAG].symbols).unwrap();
    let list = symbols.as_array_mut().unwrap();
    list.push(json!({"line": [[-8, -5], [8, -5]]}));
    list.push(json!({"text": {"at": [0, -8], "height": 4, "value": "{Revision Date}", "align": "center"}}));
    run(&mut s, "family", json!({"name": TAG, "symbols": symbols}));
    assert_eq!(said(&s, t), "1\n2/3/2026");
    assert!(drawn(&s, "Level 1", t) > before);
    // Wider now, so it stands farther off.
    let far = s.model.tag_head(&tag(&s, t)).unwrap().1;
    assert!(far.0 > 1000.0 + 8.0 * 50.0, "{far:?}");
}

#[test]
fn a_tag_shows_in_a_section_and_on_a_sheet_as_its_cloud_does() {
    let mut s = Session::new();
    run(&mut s, "section", json!({"name": "S", "start": [0, 0], "end": [5000, 0]}));
    run(&mut s, "sheet", json!({"number": "A1"}));
    for view in ["S", "A1"] {
        let (c, t) = cloud(&mut s, view);
        assert!(drawn(&s, view, t) >= 3, "{view}");
        let r = run(&mut s, "revision", json!({}));
        run(&mut s, "modify", json!({"id": c, "revision": r["id"]}));
        run(&mut s, "revision", json!({"id": r["id"], "show": "tag"}));
        assert!(drawn(&s, view, t) >= 3 && drawn(&s, view, c) == 0, "{view}: the tag alone");
        run(&mut s, "revision", json!({"id": r["id"], "show": "none"}));
        assert_eq!(drawn(&s, view, t), 0, "{view}: neither");
        run(&mut s, "revision", json!({"id": r["id"], "show": "cloud_and_tag"}));
    }
}

#[test]
fn a_moved_tags_leader_ends_on_the_cloud() {
    let mut s = Session::new();
    let (c, t) = cloud(&mut s, "Level 1");
    run(&mut s, "modify", json!({"id": t, "offset": [4000, 0]}));
    let m = &s.model;
    let end = m.anchor(c).unwrap() + m.tag_leader_end(&tag(&s, t), P2(4000.0, 0.0));
    assert!((1000.0..1200.0).contains(&end.0) && (0.0..=1000.0).contains(&end.1), "{end:?}");
    assert!(m.tag_leads(&tag(&s, t), P2(4000.0, 0.0), &"1".to_string().into()));
    // Taken along by the cloud.
    run(&mut s, "move", json!({"ids": [c], "by": [100, 0]}));
    assert_eq!(s.model.tag_head(&tag(&s, t)).unwrap().1, P2(4600.0, 500.0));
}

#[test]
fn clouds_without_a_default_type_get_no_tag_and_are_tagged_by_hand() {
    let mut s = Session::new();
    let (c, t) = cloud(&mut s, "Level 1");
    run(&mut s, "tag_type", json!({"name": TAG, "default": false}));
    let r = run(&mut s, "detail_line", json!({"centre": [9000, 0], "radius": 500, "cloud": "paper"}));
    assert!(r.get("tag").is_none());
    let more = run(&mut s, "tag", json!({"ids": [r["id"], c], "type": TAG}));
    assert_eq!(more["ids"].as_array().map(Vec::len), Some(2));
    assert_eq!(said(&s, id_of(&more["ids"][0])), said(&s, t));
    let e = s.execute("modify", &json!({"id": t, "view": s.model.view_named("Level 1")})).expect_err("a view of its own");
    assert!(e.contains("cloud's view"), "{e}");
}

#[test]
fn a_family_draws_any_kinds_tags_and_reads_its_fields() {
    let mut s = Session::new();
    let w = run(&mut s, "wall", json!({"points": [[0, 0], [6000, 0]]}));
    let d = run(&mut s, "door", json!({"wall": w["ids"][0], "offset": 3000, "mark": "D7"}));
    let label = |v: &str, y: f64| json!({"text": {"at": [0, y], "height": 2.5, "value": v}});
    run(
        &mut s,
        "family",
        json!({"name": "Door Bubble", "category": "annotation", "types": {"Standard": {}}, "parameters": [
        {"name": "Mark", "kind": "text", "instance": true, "value": ""},
        {"name": "Width", "kind": "length", "instance": true, "value": 1},
        {"name": "Note", "kind": "text", "instance": true, "value": "own"}],
        "symbols": [label("{Mark}", 0.0), label("{Note}", -5.0)]}),
    );
    run(&mut s, "tag_type", json!({"name": "Bubble", "of": "door", "family": "Door Bubble"}));
    let t = id_of(&run(&mut s, "tag", json!({"ids": [d["id"]], "type": "Bubble"}))["ids"][0]);
    assert_eq!(said(&s, t), "D7\nown");
    let given = json!({"family": "Door Bubble", "params": {"Note": "fire"}});
    run(&mut s, "tag_type", json!({"name": "Bubble", "family": given}));
    assert_eq!(said(&s, t), "D7\nfire");
    // Its parameter, its type and the family itself renamed, the tag type still is drawn by it.
    run(&mut s, "tag_type", json!({"name": "Bubble", "family": {"family": "Door Bubble", "type": "Standard", "params": {"Note": "fire"}}}));
    run(&mut s, "family", json!({"name": "Door Bubble", "parameter": {"name": "Note", "rename": "Remark"}}));
    assert_eq!(said(&s, t), "D7\nfire");
    run(&mut s, "rename_type", json!({"family": "Door Bubble", "type": "Standard", "name": "Plain"}));
    run(&mut s, "family", json!({"name": "Door Bubble", "rename": "Door Tag 2"}));
    assert_eq!(said(&s, t), "D7\nfire");
    assert_eq!(s.model.tag_types["Bubble"].family.as_ref().map(|f| f.family.as_str()), Some("Door Tag 2"));
    assert!(s.execute("tag_type", &json!({"name": "Bubble", "family": "Nothing"})).is_err());
    run(&mut s, "tag_type", json!({"name": "Bubble", "family": null}));
    assert_eq!(said(&s, t), "D7");
}

#[test]
fn a_line_a_tags_family_draws_shows_where_a_view_zoomed_in_far_from_its_head_looks_at_it() {
    use crate::render::{self, Drawing, Prim, View};
    let mut s = Session::new();
    let level = s.model.view_named("Level 1").expect("a level");
    run(&mut s, "scale", json!({"view": level, "scale": 48}));
    let b = run(&mut s, "beam", json!({"points": [[0, 0], [9600, 0]], "level": level, "offset": 300, "justify": "bottom"}));
    let beam = id_of(b["ids"].get(0).unwrap_or(&b["id"]));
    // A span line as long as the beam: 200 mm on paper about the beam's middle, 9.6 m at 1 : 48.
    run(
        &mut s,
        "family",
        json!({"name": "Span", "category": "annotation", "types": {"Standard": {}}, "parameters": [
        {"name": "Mark", "kind": "text", "instance": true, "value": ""}],
        "symbols": [{"line": [[-100, 0], [100, 0]]}, {"text": {"at": [0, 5], "height": 2.5, "value": "{Mark}"}}]}),
    );
    run(&mut s, "tag_type", json!({"name": "Span", "of": "beam", "family": "Span"}));
    let t = id_of(&run(&mut s, "tag", json!({"ids": [beam], "type": "Span"}))["ids"][0]);
    let (_, head) = s.model.tag_head(&tag(&s, t)).expect("a head");
    // Beside it, one that draws its words alone.
    let b = run(&mut s, "beam", json!({"points": [[0, 6000], [9600, 6000]], "level": level, "offset": 300, "justify": "bottom"}));
    let beside = id_of(b["ids"].get(0).unwrap_or(&b["id"]));
    let words = id_of(&run(&mut s, "tag", json!({"ids": [beside], "type": null}))["ids"][0]);
    // Its line's right end in the model, and how long it is.
    let line = |d: &Drawing| {
        let xs = d.prims.iter().zip(&d.owners).filter(|(_, o)| **o == Some(t)).filter_map(|(p, _)| match p {
            Prim::Line { pts, .. } if pts.len() == 2 => Some([d.view.mm(pts[0]).0, d.view.mm(pts[1]).0]),
            _ => None,
        });
        xs.max_by(|a, b| (a[1] - a[0]).abs().total_cmp(&(b[1] - b[0]).abs())).map(|[a, b]| (a.max(b), (b - a).abs()))
    };
    // From the whole beam to a few centimetres about the line's end, 4.8 m from the tag's own point.
    for zoom in [0.1, 1.0, 5.0, 20.0] {
        let view = View { angle: 0.0, scale: zoom, cx: head.0 + 4800.0, cy: head.1, width: 1000, height: 800 };
        let d = render::draw_near(&s.model, level, view);
        let (end, long) = line(&d).unwrap_or_else(|| panic!("no line at {zoom} px to the mm"));
        assert_eq!(d.owners.contains(&Some(words)), zoom < 1.0, "the words beside, at {zoom} px to the mm");
        assert!((end - head.0 - 4800.0).abs() < 1.0 && (long - 9600.0).abs() < 1.0, "to {end}, {long} long at {zoom} px to the mm");
    }
    // A tag no sheet that size would hold beside it is left out still.
    let far = View { angle: 0.0, scale: 20.0, cx: head.0 + 50_000.0, cy: head.1, width: 1000, height: 800 };
    assert!(line(&render::draw_near(&s.model, level, far)).is_none());
}

#[test]
fn a_tag_type_sets_only_instance_parameters_of_its_annotation_family() {
    let mut s = Session::new();
    run(
        &mut s,
        "family",
        json!({"name": "Badge", "category": "annotation", "types": {"Standard": {"Note": "BASE"}},
            "parameters": [
                {"name": "Note", "kind": "text", "instance": false, "value": "DEFAULT"},
                {"name": "Suffix", "kind": "text", "instance": true, "value": ""}],
            "symbols": [{"text": {"at": [0, 0], "value": "{Note} {Suffix}", "height": 3}}]}),
    );
    let name = "Badge / wall";
    let badge = |params: Value| json!({"name": name, "of": "wall", "family": {"family": "Badge", "params": params}});
    let mixed = badge(json!({"Note": "OVERRIDE", "Suffix": "OTHER"}));
    let err = s.execute("tag_type", &mixed).expect_err("Note belongs to the family type");
    assert!(err.contains("`Note` is a type parameter of `Badge`"), "{err}");
    assert!(!s.model.tag_types.contains_key(name));

    run(&mut s, "tag_type", badge(json!({"Suffix": "END"})));
    let wall = run(&mut s, "wall", json!({"points": [[0, 0], [4000, 0]]}));
    let t = id_of(&run(&mut s, "tag", json!({"ids": wall["ids"], "type": name}))["ids"][0]);
    assert_eq!(said(&s, t), "BASE END");
    assert!(s.execute("tag_type", &mixed).is_err());
    assert_eq!(said(&s, t), "BASE END", "the failed edit changed neither value");

    // Earlier builds saved the ignored override. Keep the family type's value and the working instance override.
    let mut file: Value = serde_json::from_str(&s.model.to_json().unwrap()).unwrap();
    file["tag_types"][name]["family"]["params"]["Note"] = json!("OVERRIDE");
    let (m, left_out) = crate::model::Model::read(&file.to_string()).unwrap();
    m.check().unwrap();
    assert_eq!(left_out, ["/tag_types/Badge ~1 wall/family/params/Note"]);
    let Some(Element::Tag(loaded)) = m.elements.get(t) else { panic!("the tag was lost") };
    assert_eq!(m.tag_text(loaded), "BASE END");
}

#[test]
fn a_duplicated_view_has_its_clouds_tags_on_its_own_clouds() {
    let mut s = Session::new();
    let (c, _) = cloud(&mut s, "Level 1");
    run(&mut s, "duplicate_view", json!({"view": "Level 1", "mode": "detailing", "name": "Copy"}));
    let m = &s.model;
    let copy = m.clouds_drawn().map(|(id, _)| id).find(|id| *id != c).expect("a copy");
    assert_eq!((m.cloud_tags(c).len(), m.cloud_tags(copy).len()), (1, 1));
}

#[test]
fn a_tags_own_words_stand_by_what_its_family_draws() {
    let mut s = Session::new();
    run(&mut s, "revision", json!({"number": "A7", "date": "2/3/2026"}));
    let (_, t) = cloud(&mut s, "Level 1");
    let (place, bare) = (s.model.tag_place(&tag(&s, t)), drawn(&s, "Level 1", t));
    run(&mut s, "modify", json!({"id": t, "suffix": "TYP."}));
    assert_eq!(said(&s, t), "A7 TYP.");
    assert!(drawn(&s, "Level 1", t) > bare, "the triangle, its number and the words");
    // Past the cloud's corner still, and the words after it move it nowhere.
    let now = s.model.tag_place(&tag(&s, t));
    assert!(now.dist(place) < 1.0, "{now:?} and {place:?}");
    // One whose revision shows no tags draws none, words or not.
    run(&mut s, "revision", json!({"id": "A7", "show": "none"}));
    assert_eq!(drawn(&s, "Level 1", t), 0);
}

#[test]
fn a_family_draws_an_areas_tag_and_says_its_area_as_the_plan_does() {
    let mut s = Session::new();
    run(&mut s, "units", json!({"length": "ft-in"}));
    run(&mut s, "area_line", json!({"points": [[0, 0], [9000, 0], [9000, 7000], [0, 7000]], "closed": true}));
    let a = run(&mut s, "area", json!({"point": [100, 100], "name": "MAIN", "type": "Livable"}));
    let plan = run(&mut s, "area_plan", json!({"level": "Level 1"}));
    let label = |v: &str, y: f64| json!({"text": {"at": [0, y], "height": 2.5, "value": v}});
    run(
        &mut s,
        "family",
        json!({"name": "Area Bubble", "category": "annotation", "types": {"Standard": {}}, "parameters": [
        {"name": "Name", "kind": "text", "instance": true, "value": ""},
        {"name": "Area", "kind": "text", "instance": true, "value": ""}],
        "symbols": [label("{Name}", 0.0), label("{Area}", -5.0)]}),
    );
    run(&mut s, "tag_type", json!({"name": "Bubble", "of": "area", "family": "Area Bubble"}));
    let t = id_of(&run(&mut s, "tag", json!({"ids": [a["id"]], "type": "Bubble", "level": plan["id"]}))["ids"][0]);
    assert_eq!(said(&s, t), "MAIN\n678 SF");
}
