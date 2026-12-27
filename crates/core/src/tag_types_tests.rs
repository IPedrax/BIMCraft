//! Tag types: what they say, how they draw, and where their tags stand.
use crate::engine::Session;
use crate::geom::P2;
use crate::model::{Element, Id, Tag};
use crate::render::{self, Prim};
use serde_json::{Value, json};

fn run(s: &mut Session, command: &str, params: Value) -> Value {
    s.execute(command, &params).unwrap_or_else(|e| panic!("{command}: {e}"))
}

fn tag(s: &Session, id: u64) -> Tag {
    match s.model.elements.get(id) {
        Some(Element::Tag(t)) => t.clone(),
        other => panic!("{id} is no tag: {other:?}"),
    }
}

/// A wall 4 m long with door D-101 in it, and their ids.
fn door(s: &mut Session) -> (u64, u64) {
    let wall = run(s, "wall", json!({"points": [[0, 0], [4000, 0]]}))["ids"][0].as_u64().unwrap();
    let door = run(s, "door", json!({"wall": wall, "offset": 2000, "mark": "D-101"}))["id"].as_u64().unwrap();
    (wall, door)
}

fn placed(s: &mut Session, host: u64, kind: &str) -> u64 {
    run(s, "tag", json!({"ids": [host], "type": kind}))["ids"][0].as_u64().unwrap()
}

/// What element `id` draws in the first level's plan.
fn prims(s: &Session, id: u64) -> Vec<Prim> {
    let level = s.model.levels()[0].0;
    let d = render::plan(&s.model, level, 1200, 900);
    d.prims.iter().zip(&d.owners).filter(|(_, o)| **o == Some(id as Id)).map(|(p, _)| p.clone()).collect()
}

#[test]
fn a_tag_of_a_type_says_its_parts_with_their_words_and_leaves_out_what_has_no_value() {
    let mut s = Session::new();
    let (_, d) = door(&mut s);
    run(&mut s, "parameter", json!({"name": "Comments", "categories": ["door"]}));
    run(
        &mut s,
        "tag_type",
        json!({"name": "Door Full", "of": "door", "parts": [
            {"parameter": "Mark", "prefix": "NO. ", "break": true},
            {"parameter": "Comments", "prefix": "(", "suffix": ")", "break": true},
            {"parameter": "Width"}, {"parameter": "Height", "prefix": "x "}]}),
    );
    let t = placed(&mut s, d, "Door Full");
    assert_eq!(s.model.tag_text(&tag(&s, t)), "NO. D-101\n900 x 2100");
    run(&mut s, "modify", json!({"id": d, "params": {"Comments": "EXISTING"}}));
    assert_eq!(s.model.tag_text(&tag(&s, t)), "NO. D-101\n(EXISTING)\n900 x 2100");
    // Nothing to say at all is a question, as in a tag of no type.
    run(&mut s, "tag_type", json!({"name": "Said", "of": "door", "parts": [{"parameter": "Comments", "prefix": "("}]}));
    run(&mut s, "modify", json!({"id": d, "params": {"Comments": ""}}));
    run(&mut s, "modify", json!({"id": t, "type": "Said"}));
    assert_eq!(s.model.tag_text(&tag(&s, t)), "?");
}

#[test]
fn a_new_type_draws_what_a_tag_of_no_type_draws() {
    for (what, kind) in [("door", "Door Tag"), ("wall", "Wall Tag")] {
        let mut s = Session::new();
        let (w, d) = door(&mut s);
        let host = if what == "door" { d } else { w };
        run(&mut s, "tag_type", json!({"name": kind, "of": what}));
        let plain = run(&mut s, "tag", json!({"ids": [host], "type": null}))["ids"][0].as_u64().unwrap();
        let before = prims(&s, plain);
        assert!(!before.is_empty());
        run(&mut s, "modify", json!({"id": plain, "type": kind}));
        assert_eq!(tag(&s, plain).offset, None, "it stood where tags go, so it holds no place of its own");
        let after = prims(&s, plain);
        assert!(after.len() == before.len() && after.iter().zip(&before).all(|(a, b)| a.same_as(b)), "{what}");
    }
}

#[test]
fn an_unmoved_tag_stands_where_its_type_puts_it_whatever_happens_to_its_host() {
    let mut s = Session::new();
    let (w, d) = door(&mut s);
    run(&mut s, "tag_type", json!({"name": "Door Tag", "of": "door"}));
    let t = placed(&mut s, d, "Door Tag");
    let head = |s: &Session| s.model.tag_head(&tag(s, t)).unwrap().1;
    let thin = head(&s);
    run(&mut s, "type", json!({"category": "wall", "name": "Thick", "thickness": 600}));
    run(&mut s, "modify", json!({"id": w, "type": "Thick"}));
    assert!((head(&s).1 - thin.1).abs() > 100.0, "a thicker wall pushes it out: {:?} {thin:?}", head(&s));
    // Moved with its door, it still holds nothing; so does its copy, and its mirror image.
    run(&mut s, "move", json!({"ids": [w, d, t], "by": [1000, 500]}));
    assert_eq!(tag(&s, t).offset, None);
    let made = run(&mut s, "copy", json!({"ids": [w, d, t], "by": [0, 5000]}));
    let copy = made["ids"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(Value::as_u64)
        .find(|id| matches!(s.model.elements.get(*id), Some(Element::Tag(_))));
    assert_eq!(tag(&s, copy.unwrap()).offset, None);
    // Moved alone it stays where it is put, and `offset: null` puts it back.
    let from = head(&s);
    run(&mut s, "move", json!({"ids": [t], "by": [300, 700]}));
    assert!(head(&s).dist(from + P2(300.0, 700.0)) < 0.1, "{:?}", head(&s));
    assert!(tag(&s, t).offset.is_some());
    run(&mut s, "modify", json!({"id": t, "offset": null}));
    assert_eq!((tag(&s, t).offset, head(&s)), (None, from));
    // A tag of no type holds its own, as it always did.
    run(&mut s, "modify", json!({"id": t, "type": null}));
    assert_eq!(tag(&s, t).offset, Some(s.model.tag_offset(d as Id)));
}

#[test]
fn a_tag_type_draws_its_shape_and_background_in_its_text_type() {
    let mut s = Session::new();
    let (_, d) = door(&mut s);
    let text = s.model.text_types.keys().next().cloned().unwrap();
    run(&mut s, "text_type", json!({"name": "Tag Text", "like": text, "size": 5, "color": "#ff0000"}));
    run(&mut s, "tag_type", json!({"name": "Round", "of": "door", "shape": "circle", "text_type": "Tag Text"}));
    let t = placed(&mut s, d, "Round");
    let drawn = prims(&s, t);
    assert!(matches!(&drawn[0], Prim::Fill { rings, .. } if rings[0].len() == 48), "paper behind it");
    assert!(drawn.iter().any(|p| matches!(p, Prim::Line { closed: true, pts, .. } if pts.len() == 48)));
    assert!(drawn.iter().any(|p| matches!(p, Prim::Text { layout, .. } if layout.size == 5.0)));
    // However near the plan is seen, it is as big as any other lettering of 5 mm.
    let level = s.model.levels()[0].0;
    for wide in [300, 1200, 2400] {
        let d = render::plan(&s.model, level, wide, wide);
        let k = d.prims.iter().zip(&d.owners).find_map(|(p, o)| match p {
            Prim::Text { frame, .. } if *o == Some(t as Id) => Some(frame.k),
            _ => None,
        });
        assert!((k.unwrap() - d.k * crate::sheet::DENSITY as f32).abs() < 1e-3, "{wide}: {k:?} at {}", d.k);
    }
    run(&mut s, "tag_type", json!({"name": "Round", "background": "clear", "shape": "none"}));
    let drawn = prims(&s, t);
    assert!(drawn.iter().all(|p| matches!(p, Prim::Text { .. })), "its words alone");
    assert!(s.execute("text_type", &json!({"name": "Tag Text", "delete": true})).unwrap_err().contains("Round"));
}

#[test]
fn a_type_is_for_one_category_and_goes_only_when_no_tag_is_of_it() {
    let mut s = Session::new();
    let (w, d) = door(&mut s);
    let no = |s: &mut Session, c: &str, p: Value, says: &str| {
        let before = s.model.clone();
        let e = s.execute(c, &p).unwrap_err();
        assert!(e.contains(says), "{e}");
        assert!(*before == *s.model);
    };
    no(&mut s, "tag_type", json!({"name": "X"}), "needs `of`");
    no(&mut s, "tag_type", json!({"name": "X", "of": "grid"}), "no tags of `grid`");
    no(&mut s, "tag_type", json!({"name": "X", "of": "door", "parts": []}), "1 to 32");
    no(&mut s, "tag_type", json!({"name": "X", "of": "door", "parts": [{"parameter": "Nope"}]}), "no field `Nope`");
    no(&mut s, "tag_type", json!({"name": "X", "of": "door", "text_type": "Nope"}), "no text type `Nope`");
    no(&mut s, "tag_type", json!({"name": "X", "of": "door", "shape": "star"}), "star");
    run(&mut s, "tag_type", json!({"name": "Door Tag", "of": "door"}));
    no(&mut s, "tag", json!({"ids": [w], "type": "Door Tag"}), "is for a door");
    no(&mut s, "tag", json!({"ids": [d], "type": "Door Tag", "label": "Width"}), "not both");
    no(&mut s, "tag", json!({"ids": [d], "type": "Nope"}), "no tag type `Nope`");
    // Without ids, every one of its category that has no tag.
    let ids = run(&mut s, "tag", json!({"type": "Door Tag"}))["ids"].clone();
    let t = ids[0].as_u64().unwrap();
    assert_eq!((ids.as_array().unwrap().len(), tag(&s, t).host), (1, s.model.guid(d as Id)));
    no(&mut s, "modify", json!({"id": t, "label": "Width", "type": "Door Tag 2"}), "Door Tag 2");
    no(&mut s, "tag_type", json!({"name": "Door Tag", "delete": true}), "another type first");
    no(&mut s, "tag_type", json!({"name": "Door Tag", "of": "window"}), "stays for a door");
    run(&mut s, "tag_type", json!({"name": "Door Tag", "rename": "Doors"}));
    assert_eq!(tag(&s, t).type_name.as_deref(), Some("Doors"));
    run(&mut s, "delete", json!({"ids": [t]}));
    run(&mut s, "tag_type", json!({"name": "Doors", "delete": true}));
    assert!(!s.model.tag_types.contains_key("Doors"));
}

#[test]
fn a_project_parameter_a_tag_type_shows_is_followed_and_kept_and_all_of_it_is_saved() {
    let mut s = Session::new();
    let (_, d) = door(&mut s);
    run(&mut s, "parameter", json!({"name": "Rating", "categories": ["door"]}));
    run(&mut s, "modify", json!({"id": d, "params": {"Rating": "60 MIN"}}));
    run(&mut s, "tag_type", json!({"name": "Fire", "of": "door", "parts": [{"parameter": "Rating"}]}));
    let t = placed(&mut s, d, "Fire");
    run(&mut s, "parameter", json!({"name": "Rating", "rename": "Fire Rating"}));
    assert_eq!(s.model.tag_text(&tag(&s, t)), "60 MIN");
    let e = s.execute("parameter", &json!({"name": "Fire Rating", "delete": true})).unwrap_err();
    assert!(e.contains("Fire"), "{e}");
    let path = std::env::temp_dir().join(format!("bimcraft-tag-types-{}.bimc", std::process::id()));
    run(&mut s, "save", json!({"path": path}));
    let mut again = Session::new();
    run(&mut again, "open", json!({"path": path}));
    let _ = std::fs::remove_file(&path);
    assert_eq!(again.model.tag_types, s.model.tag_types);
    assert_eq!(tag(&again, t), tag(&s, t));
}

#[test]
fn a_new_project_tags_each_kind_with_its_default_type() {
    let mut s = Session::new();
    let (w, d) = door(&mut s);
    let ids = run(&mut s, "tag", json!({"ids": [w, d]}))["ids"].clone();
    let names: Vec<_> = ids.as_array().unwrap().iter().map(|id| tag(&s, id.as_u64().unwrap()).type_name).collect();
    assert_eq!(names, [Some("Wall Tag".to_string()), Some("Door Tag".to_string())]);
    // Told to be of no type, or given a field of its own, it is of none.
    for p in [json!({"ids": [d], "type": null}), json!({"ids": [d], "label": "Width"})] {
        let t = run(&mut s, "tag", p)["ids"][0].as_u64().unwrap();
        assert_eq!((tag(&s, t).type_name, tag(&s, t).offset), (None, Some(s.model.tag_offset(d as Id))));
    }
    // Another type made the default is what the next takes; deleted, there is none.
    run(&mut s, "tag_type", json!({"name": "Big", "of": "door", "shape": "circle", "default": true}));
    let t = run(&mut s, "tag", json!({"ids": [d]}))["ids"][0].as_u64().unwrap();
    assert_eq!(tag(&s, t).type_name.as_deref(), Some("Big"));
    run(&mut s, "delete", json!({"ids": [t]}));
    run(&mut s, "tag_type", json!({"name": "Big", "delete": true}));
    let t = run(&mut s, "tag", json!({"ids": [d]}))["ids"][0].as_u64().unwrap();
    assert_eq!(tag(&s, t).type_name, None);
    // The starters again: doors have a default once more, and what there is stays.
    let made = run(&mut s, "tag_type", json!({"starters": true}));
    assert_eq!((made["made"].as_array().unwrap().len(), &made["defaults"]["door"]), (0, &json!("Door Tag")));
    // In another language they come named in it.
    let pt = crate::model::Model::new_in("", crate::language::Language::Portuguese);
    assert_eq!(pt.tag_defaults.len(), s.model.tag_defaults.len());
    assert_eq!(pt.check(), Ok(()));
}

#[test]
fn components_take_the_default_of_their_family_s_category_and_follow_a_swap() {
    let mut s = Session::new();
    let form = json!([{"profile": [[-200, -200], [200, -200], [200, 200], [-200, 200]], "from": 0, "to": 400, "material": ""}]);
    for (name, category) in [("Sink One", "plumbing"), ("Seat One", "furniture")] {
        run(&mut s, "family", json!({"name": name, "category": category, "types": {"A": {}}, "forms": form}));
    }
    run(&mut s, "tag_type", json!({"name": "Fixture", "of": "component/plumbing", "default": true}));
    let sink = run(&mut s, "component", json!({"family": "Sink One", "type": "A", "at": [0, 0]}))["id"].as_u64().unwrap();
    let seat = run(&mut s, "component", json!({"family": "Seat One", "type": "A", "at": [3000, 0]}))["id"].as_u64().unwrap();
    // Tag All of the kind takes the plumbing alone.
    let ids = run(&mut s, "tag", json!({"category": "component/plumbing"}))["ids"].clone();
    let t = ids[0].as_u64().unwrap();
    assert_eq!((ids.as_array().unwrap().len(), tag(&s, t).host), (1, s.model.guid(sink as Id)));
    assert_eq!(tag(&s, t).type_name.as_deref(), Some("Fixture"));
    assert!(s.execute("tag", &json!({"ids": [seat], "type": "Fixture"})).is_err());
    // Swapped for a seat, its tag is of the seat's kind, in the same step, and the reply says so.
    let r = run(&mut s, "modify", json!({"id": sink, "family": "Seat One", "type": "A"}));
    assert!(r["warning"].as_str().is_some_and(|w| w.contains(&t.to_string())), "{r}");
    assert_eq!(tag(&s, t).type_name.as_deref(), Some("Component Tag"));
    run(&mut s, "undo", json!({}));
    assert_eq!(tag(&s, t).type_name.as_deref(), Some("Fixture"));
    let e = s.execute("tag_type", &json!({"name": "X", "of": "component/profile"})).unwrap_err();
    assert!(e.contains("no tags of"), "{e}");
}

#[test]
fn tag_all_takes_several_kinds_at_once() {
    let mut s = Session::new();
    let (w, d) = door(&mut s);
    let level = s.model.levels()[0].0;
    assert_eq!(crate::tag_types::untagged(&s.model, level, false), [("door", 1), ("wall", 1)]);
    let ids = run(&mut s, "tag", json!({"category": ["walls", "door"]}))["ids"].clone();
    let hosts: Vec<_> = ids.as_array().unwrap().iter().map(|id| tag(&s, id.as_u64().unwrap()).host).collect();
    assert_eq!(hosts, [s.model.guid(w as Id), s.model.guid(d as Id)]);
    assert!(crate::tag_types::untagged(&s.model, level, false).is_empty());
}

/// The four corners of the box tag `id` draws its words in, in the model, and the plan it is in.
fn box_of(s: &Session, id: u64) -> Vec<P2> {
    let level = s.model.levels()[0].0;
    // As near as shows lettering at its size on paper: it is held to a tenth and ten times.
    let d =
        [4000, 2000, 1000, 500, 250].into_iter().map(|w| render::plan(&s.model, level, w, w)).find(|d| d.k > 0.11 && d.k < 9.9).unwrap();
    let ring = d.prims.iter().zip(&d.owners).find_map(|(p, o)| match p {
        Prim::Fill { rings, .. } if *o == Some(id as Id) => Some(rings[0].clone()),
        _ => None,
    });
    ring.unwrap().into_iter().map(|p| d.view.mm(p)).collect()
}

#[test]
fn a_type_s_position_stands_its_tags_clear_of_what_they_name_by_its_gap() {
    let mut s = Session::new();
    let ids = run(&mut s, "wall", json!({"points": [[0, 0], [8000, 0]]}))["ids"].clone();
    let wall = ids[0].as_u64().unwrap();
    run(&mut s, "tag_type", json!({"name": "W", "of": "wall", "position": "above", "gap": 2}));
    let t = placed(&mut s, wall, "W");
    let level = s.model.levels()[0].0;
    let scale = crate::graphics::scale_of(&s.model, level);
    let half = s.model.thickness(s.model.wall(s.model.guid(wall as Id)).unwrap()) / 2.0;
    let low = |b: &[P2]| b.iter().map(|p| p.1).fold(f64::INFINITY, f64::min);
    let high = |b: &[P2]| b.iter().map(|p| p.1).fold(f64::NEG_INFINITY, f64::max);
    let near = |a: f64, b: f64| assert!((a - b).abs() < 2.0, "{a} is not {b}");
    near(low(&box_of(&s, t)), half + 2.0 * scale);
    assert_eq!(tag(&s, t).offset, None);
    // A type's change moves it, a thicker wall too, and no tag is written to.
    run(&mut s, "tag_type", json!({"name": "W", "position": "below"}));
    near(high(&box_of(&s, t)), -half - 2.0 * scale);
    run(&mut s, "tag_type", json!({"name": "W", "position": "centered"}));
    assert_eq!(s.model.tag_head(&tag(&s, t)).unwrap().1, P2(4000.0, 0.0));
    // To the left it is past the wall's end, on its line.
    run(&mut s, "tag_type", json!({"name": "W", "position": "left"}));
    let b = box_of(&s, t);
    near(b.iter().map(|p| p.0).fold(f64::NEG_INFINITY, f64::max), -2.0 * scale);
    // Moved by hand, a type's change leaves it; put back, it is its type's.
    run(&mut s, "move", json!({"ids": [t], "by": [0, 3000]}));
    let head = s.model.tag_head(&tag(&s, t)).unwrap().1;
    run(&mut s, "tag_type", json!({"name": "W", "position": "above"}));
    assert_eq!(s.model.tag_head(&tag(&s, t)).unwrap().1, head);
    run(&mut s, "modify", json!({"id": t, "offset": null}));
    near(low(&box_of(&s, t)), half + 2.0 * scale);
    // The view at another scale: the gap is paper's.
    run(&mut s, "scale", json!({"view": level, "scale": scale * 2.0}));
    near(low(&box_of(&s, t)), half + 4.0 * scale);
}

#[test]
fn a_tag_that_lies_along_its_element_stands_above_it_along_its_own_up() {
    let mut s = Session::new();
    run(&mut s, "tag_type", json!({"name": "W", "of": "wall", "position": "above", "orientation": "model", "gap": 1}));
    for (n, angle) in [0.0_f64, 30.0, 90.0, 135.0].into_iter().enumerate() {
        let from = P2(n as f64 * 20000.0, 0.0);
        let to = from + crate::model::heading(angle) * 6000.0;
        let wall = run(&mut s, "wall", json!({"points": [[from.0, from.1], [to.0, to.1]]}))["ids"][0].as_u64().unwrap();
        let t = placed(&mut s, wall, "W");
        assert_eq!(tag(&s, t).orientation, crate::model::TagOrientation::Model, "as the type starts one");
        let (at, head) = s.model.tag_head(&tag(&s, t)).unwrap();
        let way = (head - at).unit();
        // Square to the wall, on the side that is up from words read from the bottom or the right.
        let up = crate::model::heading(render::tag_turn(&s.model, &tag(&s, t), 0.0)).perp();
        assert!(way.dist(up) < 1e-6, "{angle}: {way:?} is not {up:?}");
        assert!(way.dot((to - from).unit()).abs() < 1e-6, "{angle}");
    }
}

#[test]
fn level_words_over_a_slanting_wall_touch_neither_it_nor_float_off() {
    let mut s = Session::new();
    let wall = run(&mut s, "wall", json!({"points": [[0, 0], [6000, 6000]]}))["ids"][0].as_u64().unwrap();
    run(&mut s, "tag_type", json!({"name": "W", "of": "wall", "position": "above", "gap": 0}));
    let t = placed(&mut s, wall, "W");
    let half = s.model.thickness(s.model.wall(s.model.guid(wall as Id)).unwrap()) / 2.0;
    // The nearest corner of its box just touches the wall's face.
    let across = P2(-1.0, 1.0).unit();
    let nearest = box_of(&s, t).iter().map(|p| p.dot(across)).fold(f64::INFINITY, f64::min);
    assert!((nearest - half).abs() < 3.0, "{nearest} from the line, the face at {half}");
}

#[test]
fn a_leader_comes_when_a_tag_is_moved_away_and_goes_when_it_is_back() {
    let mut s = Session::new();
    let (_, d) = door(&mut s);
    run(&mut s, "tag_type", json!({"name": "D", "of": "door", "position": "above"}));
    let t = placed(&mut s, d, "D");
    let led = |s: &Session| {
        let d = render::plan(&s.model, s.model.levels()[0].0, 1200, 900);
        let from = d.view.px(s.model.tag_head(&tag(s, t)).unwrap().0);
        prims(s, t).iter().any(|p| matches!(p, Prim::Line { pts, closed: false, .. } if pts.len() == 2 && pts[0] == from))
    };
    assert!(!led(&s));
    run(&mut s, "move", json!({"ids": [t], "by": [2500, 1500]}));
    assert!(led(&s), "clear of its door, it says which");
    run(&mut s, "tag_type", json!({"name": "D", "leader": "never"}));
    assert!(!led(&s));
    run(&mut s, "modify", json!({"id": t, "leader": true}));
    assert!(led(&s), "this tag's own");
    run(&mut s, "modify", json!({"id": t, "leader": null, "offset": null}));
    run(&mut s, "tag_type", json!({"name": "D", "leader": "auto"}));
    assert!(!led(&s));
    run(&mut s, "tag_type", json!({"name": "D", "leader": "always"}));
    assert!(led(&s));
    run(&mut s, "modify", json!({"id": t, "leader": false}));
    assert!(!led(&s), "this one told to have none");
    run(&mut s, "modify", json!({"id": t, "leader": null}));
    assert!(led(&s), "as its type says again");
}

#[test]
fn a_tag_dragged_near_its_place_goes_home_and_one_nudged_farther_stays() {
    let mut s = Session::new();
    let (_, d) = door(&mut s);
    run(&mut s, "tag_type", json!({"name": "D", "of": "door", "position": "above"}));
    let t = placed(&mut s, d, "D");
    let home = s.model.tag_head(&tag(&s, t)).unwrap().1;
    run(&mut s, "move", json!({"ids": [t], "by": [1000, 700]}));
    let scale = crate::graphics::scale_of(&s.model, s.model.levels()[0].0);
    let back = s.model.tag_home(&tag(&s, t), P2(-1000.0 + scale, -700.0)).unwrap();
    assert!((s.model.tag_head(&tag(&s, t)).unwrap().1 + back).dist(home) < 0.01);
    assert_eq!(s.model.tag_home(&tag(&s, t), P2(-1000.0 + 3.0 * scale, -700.0)), None);
    // Moved by command, however little, it stays where it was put.
    run(&mut s, "modify", json!({"id": t, "offset": null}));
    run(&mut s, "move", json!({"ids": [t], "by": [1, 0]}));
    assert!(tag(&s, t).offset.is_some());
}

#[test]
fn a_mirrored_or_turned_element_s_tag_stays_above_it() {
    let mut s = Session::new();
    let form = json!([{"profile": [[0, -200], [1200, -200], [1200, 600], [0, 600]], "from": 0, "to": 400, "material": ""}]);
    run(&mut s, "family", json!({"name": "Desk", "category": "furniture", "types": {"A": {}}, "forms": form}));
    run(&mut s, "tag_type", json!({"name": "C", "of": "component", "position": "above", "gap": 1}));
    let c = run(&mut s, "component", json!({"family": "Desk", "type": "A", "at": [0, 0]}))["id"].as_u64().unwrap();
    let t = placed(&mut s, c, "C");
    let scale = crate::graphics::scale_of(&s.model, s.model.levels()[0].0);
    let low = |s: &Session| box_of(s, t).iter().map(|p| p.1).fold(f64::INFINITY, f64::min);
    assert!((low(&s) - 600.0 - scale).abs() < 3.0, "{}", low(&s));
    run(&mut s, "rotate", json!({"ids": [c], "about": [0, 0], "angle": 180}));
    assert!((low(&s) - 200.0 - scale).abs() < 3.0, "{}", low(&s));
    run(&mut s, "rotate", json!({"ids": [c], "about": [0, 0], "angle": 90}));
    assert!((low(&s) - scale).abs() < 3.0, "{}", low(&s));
    assert_eq!(tag(&s, t).offset, None);
    let e = s.execute("tag_type", &json!({"name": "C", "gap": -1})).unwrap_err();
    assert!(e.contains("`gap`"), "{e}");
}

#[test]
fn a_kept_place_follows_what_it_was_worked_out_from() {
    let mut s = Session::new();
    // A hole in it: its box is its shape's, which one mirrored has the other way round.
    let forms = |deep: f64| {
        json!([
            {"profile": [[0, -200], [1200, -200], [1200, deep], [0, deep]], "from": 0, "to": 400, "material": ""},
            {"profile": [[100, 0], [200, 0], [200, 100], [100, 100]], "from": 0, "to": 400, "material": "", "void": true},
        ])
    };
    run(&mut s, "family", json!({"name": "Desk", "category": "furniture", "types": {"A": {}, "A LONG NAME": {}}, "forms": forms(600.0)}));
    run(&mut s, "tag_type", json!({"name": "C", "of": "component", "position": "above", "gap": 1, "parts": [{"parameter": "Type"}]}));
    let c = run(&mut s, "component", json!({"family": "Desk", "type": "A", "at": [0, 0]}))["id"].as_u64().unwrap();
    let t = placed(&mut s, c, "C");
    let scale = crate::graphics::scale_of(&s.model, s.model.levels()[0].0);
    let low = |s: &Session| box_of(s, t).iter().map(|p| p.1).fold(f64::INFINITY, f64::min);
    let near = |a: f64, b: f64| assert!((a - b).abs() < 3.0, "{a} is not {b}");
    near(low(&s), 600.0 + scale);
    run(&mut s, "family", json!({"name": "Desk", "category": "furniture", "types": {"A": {}, "A LONG NAME": {}}, "forms": forms(900.0)}));
    near(low(&s), 900.0 + scale);
    run(&mut s, "modify", json!({"id": c, "mirrored": true}));
    near(low(&s), 200.0 + scale);
    // Its words, longer: off to the right they start where they did, so their middle is farther.
    run(&mut s, "tag_type", json!({"name": "C", "position": "right"}));
    let reach = |s: &Session| s.model.tag_place(&tag(s, t)).0;
    let short = reach(&s);
    run(&mut s, "modify", json!({"id": c, "type": "A LONG NAME"}));
    assert!(reach(&s) > short + scale, "{} after {short}", reach(&s));
}

#[test]
fn a_part_names_the_type_mark_by_its_first_name_after_a_rename() {
    let mut s = Session::new();
    let (wall, _) = door(&mut s);
    let name = crate::element_json(&s.model, wall)["type"].clone();
    run(&mut s, "type_parameter", json!({"category": "wall", "type": name, "values": {"Type Mark": "W1"}}));
    run(&mut s, "parameter", json!({"name": "Type Mark", "rename": "Build up"}));
    run(&mut s, "tag_type", json!({"name": "Walls", "of": "wall", "parts": [{"parameter": "Type Mark", "prefix": "("}]}));
    assert_eq!(s.model.tag_types["Walls"].parts[0].parameter, "Build up");
}

/// The leader tag `id` draws, in the model: from its end to its words. Empty when it draws none.
fn leader(s: &Session, id: u64) -> Vec<P2> {
    let level = s.model.levels()[0].0;
    let view = render::plan(&s.model, level, 1200, 900).view;
    render::tag_leader(&s.model, view, &tag(s, id), level).unwrap_or_default()
}

fn near(a: P2, b: P2) -> bool {
    a.dist(b) < 0.02
}

#[test]
fn a_leader_bends_ends_and_leaves_its_words_where_it_is_told_and_goes_with_its_door() {
    let mut s = Session::new();
    let (wall, d) = door(&mut s);
    run(&mut s, "tag_type", json!({"name": "D", "of": "door", "position": "above"}));
    let t = placed(&mut s, d, "D");
    run(
        &mut s,
        "modify",
        json!({"id": t, "offset": [2000, 1500], "leader_bend": [900, 1500], "leader_end": [300, 100], "leader_side": "left"}),
    );
    let at = s.model.anchor(d as Id).unwrap();
    let line = leader(&s, t);
    assert_eq!(line.len(), 3);
    assert!(near(line[0], at + P2(300.0, 100.0)) && near(line[1], at + P2(900.0, 1500.0)), "{line:?}");
    assert!(line[2].0 < at.0 + 1999.0 && (line[2].1 - at.1 - 1500.0).abs() < 0.02, "from the left of its words: {line:?}");
    let drawn = prims(&s, t);
    assert!(drawn.iter().any(|p| matches!(p, Prim::Line { pts, closed: false, .. } if pts.len() == 3)), "drawn as it is");
    // Its door moves, and all of it with the door; the tag alone, and its bend and end stay.
    run(&mut s, "move", json!({"ids": [d], "by": [500, 0]}));
    assert!(near(leader(&s, t)[1], line[1] + P2(500.0, 0.0)));
    run(&mut s, "move", json!({"ids": [d], "by": [-500, 0]}));
    run(&mut s, "move", json!({"ids": [t], "by": [0, 400]}));
    let moved = leader(&s, t);
    assert!(near(moved[0], line[0]) && near(moved[1], line[1]) && near(moved[2], line[2] + P2(0.0, 400.0)), "{moved:?}");
    // Mirrored with its wall across a line up the page, it leaves from the other side.
    run(&mut s, "mirror", json!({"ids": [wall, d, t], "axis": [[0, 0], [0, 1000]]}));
    let over = leader(&s, t);
    assert_eq!(tag(&s, t).leader_side, Some(crate::model::TagSide::Right));
    assert!(moved.iter().zip(&over).all(|(a, b)| near(P2(-a.0, a.1), *b)), "{moved:?} {over:?}");
    // Put back where it belongs, it is as at first.
    run(&mut s, "modify", json!({"id": t, "offset": null}));
    let back = tag(&s, t);
    assert_eq!((back.leader_bend, back.leader_end, back.leader_side), (None, None, None));
    assert!(leader(&s, t).is_empty());
    let e = s.execute("modify", &json!({"id": t, "leader_bend": [1e300, 0]})).unwrap_err();
    assert!(e.contains("leader_bend"), "{e}");
}

#[test]
fn a_leader_bent_or_ended_by_hand_stays_near_its_door_and_ends_as_its_type_says() {
    let mut s = Session::new();
    let (_, d) = door(&mut s);
    run(&mut s, "tag_type", json!({"name": "D", "of": "door", "position": "above"}));
    let t = placed(&mut s, d, "D");
    assert!(leader(&s, t).is_empty());
    let plain = prims(&s, t).len();
    run(&mut s, "modify", json!({"id": t, "leader_end": [600, 0]}));
    assert_eq!(leader(&s, t).len(), 2);
    assert_eq!(prims(&s, t).len(), plain + 1, "a line and no head, as before there were any");
    for (kind, more) in [("filled", 2), ("empty", 3), ("dot", 2), ("empty_dot", 3), ("none", 1)] {
        run(&mut s, "tag_type", json!({"name": "D", "leader_arrowhead": kind}));
        assert_eq!(prims(&s, t).len(), plain + more, "{kind}");
    }
    run(&mut s, "tag_type", json!({"name": "D", "leader": "never"}));
    assert!(leader(&s, t).is_empty());
    let e = s.execute("tag_type", &json!({"name": "D", "arrowhead_size": 51})).unwrap_err();
    assert!(e.contains("arrowhead_size"), "{e}");
}

#[test]
fn a_leader_stops_at_the_outline_of_words_on_clear_paper() {
    let mut s = Session::new();
    let (_, d) = door(&mut s);
    run(&mut s, "tag_type", json!({"name": "D", "of": "door", "position": "above", "background": "clear", "leader": "always"}));
    let t = placed(&mut s, d, "D");
    run(&mut s, "modify", json!({"id": t, "offset": [0, 2000]}));
    let gap = |s: &Session| {
        let view = render::plan(&s.model, s.model.levels()[0].0, 1200, 900).view;
        let head = view.px(s.model.tag_head(&tag(s, t)).unwrap().1);
        let line = prims(s, t).into_iter().find_map(|p| match p {
            Prim::Line { pts, closed: false, .. } if pts.len() == 2 => pts.last().copied(),
            _ => None,
        });
        line.map(|p| (p.0 - head.0).hypot(p.1 - head.1)).unwrap()
    };
    assert!(gap(&s) > 5.0, "{}", gap(&s));
    run(&mut s, "tag_type", json!({"name": "D", "background": "solid"}));
    assert!(gap(&s) < 0.02, "under its background, as ever");
    // What a tool previews is drawn as outlines alone, so its line stops there too.
    let view = render::plan(&s.model, s.model.levels()[0].0, 1200, 900).view;
    let d = render::sketch(&s.model, view, 999, &s.model.elements[&(t as Id)]);
    let head = view.px(s.model.tag_head(&tag(&s, t)).unwrap().1);
    let end = d.prims.iter().find_map(|p| match p {
        Prim::Line { pts, closed: false, .. } if pts.len() == 2 => pts.last().copied(),
        _ => None,
    });
    let end = end.unwrap();
    assert!((end.0 - head.0).hypot(end.1 - head.1) > 5.0, "{end:?} is under the words at {head:?}");
}

#[test]
fn a_door_s_tag_clears_the_leaf_on_the_side_it_opens_to() {
    let mut s = Session::new();
    let (wall, d) = door(&mut s);
    run(&mut s, "tag_type", json!({"name": "D", "of": "door", "position": "above", "gap": 2}));
    let t = placed(&mut s, d, "D");
    let scale = crate::graphics::scale_of(&s.model, s.model.levels()[0].0);
    let width = s.model.opening_type(s.model.elements.get(d as Id).unwrap()).unwrap().width;
    let half = s.model.thickness(s.model.wall(s.model.guid(wall as Id)).unwrap()) / 2.0;
    let low = |s: &Session| box_of(s, t).iter().map(|p| p.1).fold(f64::INFINITY, f64::min);
    let high = |s: &Session| box_of(s, t).iter().map(|p| p.1).fold(f64::NEG_INFINITY, f64::max);
    let near = |a: f64, b: f64| assert!((a - b).abs() < 2.0, "{a} is not {b}");
    near(low(&s), half + width + 2.0 * scale);
    // Opening the other way, there is only the wall above it, and the leaf below.
    run(&mut s, "modify", json!({"id": d, "flip_facing": true}));
    near(low(&s), half + 2.0 * scale);
    run(&mut s, "tag_type", json!({"name": "D", "position": "below"}));
    near(high(&s), -half - width - 2.0 * scale);
}

#[test]
fn what_a_tag_says_follows_the_project_s_units_and_language() {
    let mut s = Session::new();
    let (_, d) = door(&mut s);
    run(&mut s, "tag_type", json!({"name": "D", "of": "door", "position": "above", "parts": [{"parameter": "Width"}]}));
    let t = placed(&mut s, d, "D");
    let says = |s: &Session| s.model.tag_text(&tag(s, t));
    // Drawn, so what it says is kept; a kept answer is held to the one found again wherever tests ask.
    assert!(!prims(&s, t).is_empty());
    assert_eq!(says(&s), "900");
    run(&mut s, "units", json!({"length": "ft-in"}));
    assert!(!prims(&s, t).is_empty());
    assert_eq!(says(&s), "2'-11 7/16\"");
    run(&mut s, "undo", json!({}));
    assert_eq!(says(&s), "900");
    run(&mut s, "language", json!({"code": "de"}));
    assert!(!prims(&s, t).is_empty());
    assert_eq!(says(&s), "900");
}

#[test]
fn a_room_s_tag_says_its_area_with_the_unit() {
    let mut s = Session::new();
    run(&mut s, "wall", json!({"points": [[0, 0], [4000, 0], [4000, 3000], [0, 3000]], "closed": true}));
    let r = run(&mut s, "room", json!({"point": [2000, 1500]}))["id"].as_u64().unwrap();
    run(&mut s, "tag_type", json!({"name": "R", "of": "room", "parts": [{"parameter": "Area"}]}));
    let t = placed(&mut s, r, "R");
    assert!(s.model.tag_text(&tag(&s, t)).ends_with(" m²"), "{}", s.model.tag_text(&tag(&s, t)));
    let e = {
        run(&mut s, "text_type", json!({"name": "Big", "size": 5}));
        run(&mut s, "tag_type", json!({"name": "R", "text_type": "Big"}));
        s.execute("text_type", &json!({"name": "Big", "delete": true})).unwrap_err()
    };
    assert!(e.contains("tag type `R`"), "{e}");
}

/// A room 6 by 4 m in walls, and its id.
fn room(s: &mut Session) -> u64 {
    run(s, "wall", json!({"points": [[0, 0], [6000, 0], [6000, 4000], [0, 4000]], "closed": true}));
    run(s, "room", json!({"point": [3000, 2000], "name": "Kitchen", "number": "101"}))["id"].as_u64().unwrap()
}

/// The text types' sizes and tops, px down the plan, of the lettering `prims` hold.
fn lettered(prims: &[Prim]) -> Vec<(String, f64, f32)> {
    let mut out: Vec<(String, f64, f32)> = (prims.iter())
        .filter_map(|p| match p {
            Prim::Text { layout, frame, .. } => {
                Some((layout.lines.iter().flat_map(|l| l.chars.iter().map(|c| c.ch)).collect(), layout.size, frame.at.1))
            }
            _ => None,
        })
        .collect();
    out.sort_by(|a, b| a.2.total_cmp(&b.2));
    out
}

#[test]
fn each_line_of_a_tag_is_lettered_in_its_own_text_type() {
    let mut s = Session::new();
    let r = room(&mut s);
    let t = placed(&mut s, r, "Room Name and Area");
    let text = s.model.tag_text(&tag(&s, t));
    assert!(text.starts_with("Kitchen\n"), "{text}");
    // The ready-made one in our own lettering, as tags are: the name as large as in the label it takes the place of (13 px at
    // 5 px to the millimetre), the area as any tag says it.
    let drawn = prims(&s, t);
    let said: Vec<(String, f64)> = lettered(&drawn).into_iter().map(|(t, size, _)| (t, size)).collect();
    assert_eq!(said, [("Kitchen".to_string(), 2.6)]);
    assert_eq!(s.model.text_types["BIMCraft Lettering 2.6mm"].font, crate::text::LETTERING);
    let lines = drawn.iter().filter(|p| matches!(p, Prim::Line { .. })).count();
    assert_eq!(lines, strokes(text.trim_start_matches("Kitchen\n")));
    // Whole square feet, where the project shows them so.
    run(&mut s, "units", json!({"length": "ft-in"}));
    run(&mut s, "units", json!({"format": {"quantity": "area", "decimals": 0, "symbol": "SF"}}));
    let text = s.model.tag_text(&tag(&s, t));
    let feet = text.trim_start_matches("Kitchen\n").strip_suffix(" SF").unwrap_or_else(|| panic!("{text}"));
    assert!(feet.parse::<u32>().is_ok(), "{text}");
    // Any line in any text type.
    // Its first line without a value, the next keeps its own size.
    run(&mut s, "parameter", json!({"name": "Finish", "categories": ["room"]}));
    run(
        &mut s,
        "tag_type",
        json!({"name": "Finishes", "of": "room", "text_type": "2.5mm", "parts": [
            {"parameter": "Finish", "break": true, "text_type": "5mm"}, {"parameter": "Name", "text_type": "3.5mm"}, {"parameter": "Number"}]}),
    );
    run(&mut s, "modify", json!({"ids": [t], "type": "Finishes"}));
    let says = |s: &Session| lettered(&prims(s, t)).into_iter().map(|(t, size, _)| (t, size)).collect::<Vec<_>>();
    assert_eq!(says(&s), [("Kitchen 101".to_string(), 3.5)]);
    run(&mut s, "modify", json!({"ids": [r], "params": {"Finish": "OAK"}}));
    assert_eq!(says(&s), [("OAK".to_string(), 5.0), ("Kitchen 101".to_string(), 3.5)]);
    // A text type a line is in changed, the line follows; renamed, so does the type; deleted, it is refused.
    run(&mut s, "text_type", json!({"name": "5mm", "size": 7}));
    assert_eq!(says(&s)[0].1, 7.0);
    run(&mut s, "text_type", json!({"name": "5mm", "rename": "Huge"}));
    assert_eq!(s.model.tag_types["Finishes"].parts[0].text_type.as_deref(), Some("Huge"));
    assert!(s.execute("text_type", &json!({"name": "Huge", "delete": true})).unwrap_err().contains("Finishes"));
}

#[test]
fn a_line_s_text_type_goes_on_the_part_that_starts_it() {
    let mut s = Session::new();
    let no = |s: &mut Session, parts: Value, why: &str| {
        let e = s.execute("tag_type", &json!({"name": "X", "of": "room", "parts": parts})).unwrap_err();
        assert!(e.contains(why), "{e}");
    };
    no(&mut s, json!([{"parameter": "Name"}, {"parameter": "Area", "text_type": "5mm"}]), "`Area`");
    no(&mut s, json!([{"parameter": "Name", "text_type": "Nope"}]), "no text type `Nope`");
}

#[test]
fn a_room_with_a_tag_in_a_plan_gives_up_its_own_label_there() {
    let mut s = Session::new();
    let r = room(&mut s);
    let own = prims(&s, r).len();
    assert!(own > 0);
    // Tagged with nothing named, it says what its label did.
    let usual = run(&mut s, "tag", json!({"ids": [r]}))["ids"][0].as_u64().unwrap() as Id;
    let said = s.model.tag_text(&tag(&s, usual));
    assert!(said.starts_with("Kitchen\n101\n") && said.ends_with("m²"), "{said}");
    run(&mut s, "delete", json!({"ids": [usual]}));
    let t = placed(&mut s, r, "Room Name and Area");
    assert!(prims(&s, r).is_empty(), "the tag says it");
    // In a plan the tag isn't in, the label stays.
    let level = s.model.levels()[0].0;
    let other = run(&mut s, "duplicate_view", json!({"view": level, "name": "Other"}))["id"].as_u64().unwrap();
    let d = render::plan(&s.model, other as Id, 1200, 900);
    assert_eq!(d.owners.iter().filter(|o| **o == Some(r as Id)).count(), own);
    run(&mut s, "delete", json!({"ids": [t]}));
    assert_eq!(prims(&s, r).len(), own, "its label is back");
    // Hidden with its category it isn't back: whoever hides tags wants fewer words.
    let t = placed(&mut s, r, "Room Name and Area");
    run(&mut s, "graphics", json!({"view": level, "hide_elements": [t]}));
    assert!(prims(&s, t).is_empty() && prims(&s, r).is_empty());
    run(&mut s, "delete", json!({"ids": [t]}));
    // It has a switch of its own.
    run(&mut s, "graphics", json!({"view": level, "hide": ["roomlabel"]}));
    assert!(prims(&s, r).is_empty());
    run(&mut s, "graphics", json!({"view": level, "show": ["roomlabel"]}));
    assert_eq!(prims(&s, r).len(), own);
}

/// The words of the drawing's own lettering `prims` hold are strokes; how many lines `word` alone takes.
fn strokes(word: &str) -> usize {
    let mut d = render::Drawing::new(render::View { angle: 0.0, scale: 1.0, cx: 0.0, cy: 0.0, width: 400, height: 200 });
    d.text(word, (200.0, 100.0), 10.0, render::Rgb(0, 0, 0));
    d.prims.len()
}

#[test]
fn a_room_that_is_not_enclosed_says_so_once_whatever_its_tag_says() {
    let mut s = Session::new();
    let r = run(&mut s, "room", json!({"point": [3000, 2000], "name": "Kitchen", "number": "101"}))["id"].as_u64().unwrap();
    for (kind, says) in [("Room Name and Area", "Kitchen"), ("Room Tag", "Kitchen")] {
        let t = placed(&mut s, r, kind);
        assert_eq!(prims(&s, r).len(), strokes("NOT ENCLOSED"), "{kind}");
        assert_eq!(s.model.tag_text(&tag(&s, t)), says, "{kind}");
        // Clear of the tag, whose background would hide it.
        let ys = |prims: &[Prim]| -> Vec<f32> {
            let points = |p: &Prim| match p {
                Prim::Line { pts, .. } => pts.iter().map(|p| p.1).collect(),
                Prim::Fill { rings, .. } => rings.iter().flatten().map(|p| p.1).collect::<Vec<f32>>(),
                _ => Vec::new(),
            };
            prims.iter().flat_map(points).collect()
        };
        let top = ys(&prims(&s, r)).into_iter().fold(f32::MAX, f32::min);
        let bottom = ys(&prims(&s, t)).into_iter().fold(f32::MIN, f32::max);
        assert!(kind != "Room Name and Area" || top >= bottom, "{kind}: said from {top}, the tag to {bottom}");
        run(&mut s, "delete", json!({"ids": [t]}));
    }
}

#[test]
fn lines_under_a_big_one_are_evenly_spaced_and_those_of_one_text_type_as_always() {
    let mut s = Session::new();
    let r = room(&mut s);
    let kind = |s: &mut Session, name: &str, first: Value| {
        run(
            s,
            "tag_type",
            json!({"name": name, "of": "room", "position": "centered", "text_type": "2.5mm",
            "parts": [{"parameter": "Name", "break": true, "text_type": first}, {"parameter": "Number"}]}),
        );
    };
    kind(&mut s, "Plain", Value::Null);
    kind(&mut s, "Same", json!("2.5mm"));
    kind(&mut s, "Big", json!("5mm"));
    let t = placed(&mut s, r, "Plain");
    let one = prims(&s, t);
    let [Prim::Text { layout, frame, .. }] = &one[1..] else { panic!("one text") };
    let tops: Vec<f32> = layout.lines.iter().map(|l| frame.at.1 + l.top as f32 * frame.k).collect();
    run(&mut s, "modify", json!({"ids": [t], "type": "Same"}));
    let same = lettered(&prims(&s, t));
    assert!(same.iter().zip(&tops).all(|(a, b)| (a.2 - b).abs() < 1e-3), "{same:?} {tops:?}");
    run(&mut s, "modify", json!({"ids": [t], "type": "Big"}));
    let big = lettered(&prims(&s, t));
    let k = f64::from(frame.k);
    let between = f64::from(big[1].2 - big[0].2) / k - 5.0;
    let usual = crate::text::LINE_PITCH - 1.0;
    assert!((between - usual * 2.5).abs() < 1e-3, "{between} mm of white between them");
}

#[test]
fn tag_all_in_a_plan_view_goes_by_what_that_view_hides_not_its_level_s() {
    let mut s = Session::default();
    run(&mut s, "wall", json!({"points": [[0, 0], [9000, 0]]}));
    let a = run(&mut s, "door", json!({"at": [2000, 0]}))["id"].as_u64().unwrap();
    let b = run(&mut s, "door", json!({"at": [6000, 0]}))["id"].as_u64().unwrap();
    let view = run(&mut s, "duplicate_view", json!({"view": "Level 1"}))["id"].as_u64().unwrap();
    run(&mut s, "graphics", json!({"view": view, "hide_elements": [a]}));
    run(&mut s, "graphics", json!({"view": "Level 1", "hide_elements": [b]}));
    let r = run(&mut s, "tag", json!({"level": view}));
    let hosts: Vec<_> = r["ids"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| match s.model.elements.get(t.as_u64().unwrap()) {
            Some(Element::Tag(t)) => s.model.elements.id(t.host).unwrap(),
            other => panic!("a tag, not {other:?}"),
        })
        .collect();
    assert_eq!(hosts, [b]);
}

#[test]
fn a_railing_a_mass_and_a_bar_have_tags_that_stand_by_them_and_lie_along_them() {
    let mut s = Session::new();
    let level = s.model.lookup().levels().next().unwrap();
    let one = |v: Value| (v["id"].as_u64().or(v["ids"][0].as_u64())).unwrap() as Id;
    let railing = one(run(&mut s, "railing", json!({"path": [[0, 0], [2000, 0], [2000, 6000]]})));
    let mass = one(run(
        &mut s,
        "mass",
        json!({"boundary": [[10000, 0], [14000, 0], [14000, 2000], [10000, 2000]], "height": 3000, "name": "Tower"}),
    ));
    let bar = one(run(&mut s, "rebar", json!({"points": [[0, 9000, 100], [3000, 9000, 100]], "diameter": 12})));
    // Halfway along the railing's line, not between its ends.
    assert_eq!(s.model.anchor(railing), Some(P2(2000.0, 2000.0)));
    assert_eq!((s.model.anchor(mass), s.model.anchor(bar)), (Some(P2(12000.0, 1000.0)), Some(P2(1500.0, 9000.0))));
    assert_eq!([railing, mass, bar].map(|id| s.model.tag_direction(id)), [Some(90.0), None, Some(0.0)]);
    let r = run(&mut s, "tag", json!({"ids": [railing, mass, bar], "level": level}));
    let text = |s: &Session, k: usize| {
        let Some(Element::Tag(t)) = s.model.elements.get(r["ids"][k].as_u64().unwrap() as Id) else { panic!() };
        s.model.tag_text(t)
    };
    let Some(Element::Railing(rl)) = s.model.elements.get(railing) else { panic!() };
    assert_eq!((text(&s, 0), text(&s, 1)), (rl.type_name.clone(), "Tower".to_string()));
    // One on a stair, which has no line of its own, is halfway up it; and Tag All takes their kinds.
    let stair = one(run(&mut s, "stair", json!({"start": [20000, 0], "angle": 0, "height": 2800, "width": 1200})));
    run(&mut s, "railing", json!({"host": stair}));
    let r = run(&mut s, "tag", json!({"category": "railing", "level": level}));
    assert_eq!(r["ids"].as_array().map(Vec::len), Some(2));
    // A type of one, as of any kind; what has nothing to say is still refused.
    run(&mut s, "tag_type", json!({"name": "Railing Tag", "of": "railing", "parts": [{"parameter": "Type"}]}));
    let shaft = one(run(&mut s, "shaft", json!({"boundary": [[0, 20000], [1000, 20000], [1000, 21000], [0, 21000]]})));
    assert!(s.execute("tag", &json!({"ids": [shaft]})).is_err());
}

#[test]
fn the_tag_of_a_mass_shaped_like_an_l_points_inside_it() {
    let mut s = Session::new();
    let ring = [[0, 0], [12000, 0], [12000, 2000], [2000, 2000], [2000, 12000], [0, 12000]];
    let mass = run(&mut s, "mass", json!({"boundary": ring, "height": 3000}))["id"].as_u64().unwrap();
    let at = s.model.anchor(mass).unwrap();
    let Some(Element::Mass(ms)) = s.model.elements.get(mass) else { panic!("a mass") };
    assert!(crate::geom::contains(&ms.boundary, at), "{at:?}");
}

#[test]
fn one_type_tags_elements_of_any_kind_and_says_what_they_share() {
    let mut s = Session::new();
    s.script(
        r#"wall {"points": [[0,0],[8000,0]]}
           door {"at": [2000, 0], "mark": "D1"}
           column {"at": [4000, 3000]}
           parameter {"name": "Phase Note", "kind": "text", "categories": ["wall", "door"]}"#,
    )
    .unwrap();
    let parts = json!([{"parameter": "Category", "break": true}, {"parameter": "Type"}, {"parameter": "Mark", "prefix": "#"}]);
    run(&mut s, "tag_type", json!({"name": "Any", "of": "multicategory", "parts": parts}));
    let of = |s: &Session, c: &str| s.model.elements.iter().find(|(_, e)| e.category() == c).map(|(id, _)| *id).unwrap();
    let (wall, door, column) = (of(&s, "wall"), of(&s, "door"), of(&s, "column"));
    let t = run(&mut s, "tag", json!({"ids": [wall, door, column], "type": "Any"}))["ids"].clone();
    let says = |s: &Session, i: usize| s.model.tag_text(&tag(s, t[i].as_u64().unwrap()));
    assert!(says(&s, 1).starts_with("Door\n") && says(&s, 1).ends_with("#D1"), "{}", says(&s, 1));
    assert!(says(&s, 0).starts_with("Wall\n") && says(&s, 2).starts_with("Column\n"), "{} {}", says(&s, 0), says(&s, 2));
    // It is offered beside a kind's own types, though not for materials, and is the default only of kinds that have none.
    assert!(s.model.tag_types_for("door").any(|n| n == "Any") && !s.model.tag_types_for("material").any(|n| n == "Any"));
    run(&mut s, "tag_type", json!({"name": "Any", "default": true}));
    assert_eq!(s.model.default_tag_type(door).map(String::as_str), Some("Door Tag"));
    assert_eq!(s.model.default_tag_type(of(&s, "wall")).map(String::as_str), Some("Wall Tag"));
    run(&mut s, "tag_type", json!({"name": "Wall Tag", "delete": true}));
    assert_eq!(s.model.default_tag_type(wall).map(String::as_str), Some("Any"));
    // A parameter of the project's that some of its kinds have, which the others leave out.
    s.execute("modify", &json!({"id": door, "params": {"Phase Note": "New"}})).unwrap();
    run(&mut s, "tag_type", json!({"name": "Any", "parts": [{"parameter": "Category"}, {"parameter": "Phase Note", "prefix": "/ "}]}));
    assert_eq!([says(&s, 1), says(&s, 2)], ["Door / New", "Column"]);
    // The kinds a type may be for list it, and in the project's language it says the kind in that.
    let listed = run(&mut s, "tag_type", json!({}));
    assert!(listed["kinds"].as_array().unwrap().iter().any(|k| k == "multicategory"));
    run(&mut s, "language", json!({"code": "uk"}));
    assert!(says(&s, 2) != "Column" && !says(&s, 2).is_empty());
    run(&mut s, "language", json!({"code": "en"}));
    // Of no field its kinds don't share, and a level is nothing to tag.
    let e = s.execute("tag_type", &json!({"name": "Any", "parts": [{"parameter": "Sill"}]})).unwrap_err();
    assert!(e.contains("no field `Sill`"), "{e}");
    let level = s.model.elements.iter().find(|(_, e)| e.category() == "level").map(|(id, _)| *id).unwrap();
    assert!(s.model.tag_kinds(level).iter().all(|k| k != "multicategory"));
}

#[test]
fn a_kinds_default_is_not_made_another_kinds_unsaid() {
    let mut s = Session::new();
    s.script(r#"wall {"points": [[0,0],[8000,0]]}"#).unwrap();
    let e = s.execute("tag_type", &json!({"name": "Door Tag", "of": "multicategory"})).unwrap_err();
    assert!(e.contains("default for door"), "{e}");
    run(&mut s, "tag_type", json!({"name": "Door Tag", "of": "multicategory", "default": false}));
    assert!(!s.model.tag_defaults.contains_key("door"));
    // A stair has no type: the starter still says what it is.
    run(&mut s, "stair", json!({"start": [2000, 2000], "end": [6000, 2000]}));
    let stair = s.model.elements.iter().find(|(_, e)| e.category() == "stair").map(|(id, _)| *id).unwrap();
    let t = run(&mut s, "tag", json!({"ids": [stair], "type": "Multi-Category Tag"}))["ids"][0].as_u64().unwrap();
    assert_eq!(s.model.tag_text(&tag(&s, t)), "Stair");
}

/// The box about `prims`: left, top, right, bottom.
fn about<'a>(prims: impl IntoIterator<Item = &'a Prim>) -> [f32; 4] {
    let pts = prims.into_iter().flat_map(|p| p.points());
    pts.fold([f32::MAX, f32::MAX, f32::MIN, f32::MIN], |b, (x, y)| [b[0].min(x), b[1].min(y), b[2].max(x), b[3].max(y)])
}

/// The box about the shape tag `id` draws.
fn shape(s: &Session, id: u64) -> [f32; 4] {
    about(prims(s, id).iter().filter(|p| matches!(p, Prim::Line { closed: true, .. })).take(1))
}

#[test]
fn a_tag_has_words_of_its_own_by_what_it_says_and_no_other_tag_has_them() {
    let mut s = Session::new();
    let (_, d) = door(&mut s);
    run(&mut s, "modify", json!({"id": d, "mark": "D7"}));
    run(&mut s, "tag_type", json!({"name": "D", "of": "door", "position": "above", "shape": "box"}));
    run(&mut s, "tag_type", json!({"name": "Bare", "of": "door", "position": "above", "shape": "none"}));
    let (one, other) = (placed(&mut s, d, "D"), placed(&mut s, d, "D"));
    let says = |s: &Session, id| s.model.tag_text(&tag(s, id));
    let plain = says(&s, other);
    let size = |b: [f32; 4]| (b[2] - b[0], b[3] - b[1]);
    let same = |a: (f32, f32), b: (f32, f32)| (a.0 - b.0).abs() < 0.01 && (a.1 - b.1).abs() < 0.01;
    let small = size(shape(&s, one));
    for of in ["D", ""] {
        // Of a type and of none, whose door is boxed too.
        if of.is_empty() {
            run(&mut s, "modify", json!({"id": one, "type": null, "label": "Mark"}));
        }
        run(&mut s, "modify", json!({"id": one, "prefix": "", "suffix": "", "above": "", "below": ""}));
        let small = size(shape(&s, one));
        run(&mut s, "modify", json!({"id": one, "suffix": " TYP. ", "prefix": "(E)"}));
        assert_eq!((says(&s, one), says(&s, other)), (format!("(E) {plain} TYP."), plain.clone()));
        run(&mut s, "modify", json!({"id": one, "above": "VERIFY", "below": "IN FIELD"}));
        assert_eq!(says(&s, one), format!("VERIFY\n(E) {plain} TYP.\nIN FIELD"));
        // They stand round the shape, which is as big as it was.
        let (b, all) = (shape(&s, one), about(&prims(&s, one)));
        assert!(same(size(b), small), "{of}: {:?} was {small:?}", size(b));
        assert!(all[0] < b[0] - 5.0 && all[1] < b[1] - 5.0 && all[2] > b[2] + 5.0 && all[3] > b[3] + 5.0, "{of}: {all:?} round {b:?}");
    }
    // With no shape they are among its lines.
    run(&mut s, "modify", json!({"id": one, "type": "Bare"}));
    assert_eq!(says(&s, one), format!("VERIFY\n(E) {plain} TYP.\nIN FIELD"));
    assert!(size(about(&prims(&s, one))).1 > 1.5 * small.1);
    // A file keeps them, and "" takes them off.
    let again = crate::model::Model::from_json(&s.model.to_json().unwrap()).unwrap();
    assert!(again == *s.model);
    run(&mut s, "modify", json!({"id": one, "type": null, "label": "Mark"}));
    run(&mut s, "modify", json!({"id": one, "prefix": "", "suffix": "", "above": "", "below": ""}));
    assert_eq!(says(&s, one), "D7");
    // What says nothing still says so, and what isn't a line of words is refused.
    run(&mut s, "modify", json!({"id": one, "suffix": "TYP.", "label": "Comments"}));
    assert_eq!(says(&s, one), "?");
    for bad in [json!("a\nb"), json!("x".repeat(201)), json!(7)] {
        assert!(s.execute("modify", &json!({"id": one, "above": bad})).is_err(), "{bad}");
    }
}

#[test]
fn a_tag_stands_clear_of_what_it_names_by_the_words_under_it() {
    let mut s = Session::new();
    let (_, d) = door(&mut s);
    run(&mut s, "tag_type", json!({"name": "D", "of": "door", "position": "above", "shape": "box"}));
    let t = placed(&mut s, d, "D");
    let up = |s: &Session| s.model.tag_place(&tag(s, t)).length();
    let was = up(&s);
    run(&mut s, "modify", json!({"id": t, "above": "NEW"}));
    assert!((up(&s) - was).abs() < 1e-6, "words on its far side move it nowhere");
    run(&mut s, "modify", json!({"id": t, "below": "NEW"}));
    assert!(up(&s) > was + 100.0, "{} was {was}", up(&s));
}

#[test]
fn a_leader_keeps_clear_of_a_tag_s_own_words() {
    let mut s = Session::new();
    let (_, d) = door(&mut s);
    run(&mut s, "modify", json!({"id": d, "mark": "D7"}));
    for (shape, background) in [("box", "solid"), ("box", "clear"), ("hexagon", "clear"), ("circle", "clear")] {
        run(&mut s, "tag_type", json!({"name": "D", "of": "door", "position": "above", "shape": shape, "background": background}));
        let t = placed(&mut s, d, "D");
        run(&mut s, "modify", json!({"id": t, "leader": true}));
        for (way, words) in [
            ([0.0, 3000.0], json!({"below": "VERIFY IN FIELD"})),
            ([0.0, 3000.0], json!({"below": "VERIFY IN FIELD", "prefix": "(E)", "suffix": "TYP."})),
            ([4000.0, 0.0], json!({"prefix": "(E)"})),
            ([-4000.0, 0.0], json!({"suffix": "TYP.", "prefix": "(E)"})),
            ([2500.0, 2500.0], json!({"below": "VERIFY IN FIELD", "prefix": "(E)"})),
        ] {
            let mut p = json!({"id": t, "offset": way, "prefix": "", "suffix": "", "above": "", "below": ""});
            for (k, v) in words.as_object().unwrap() {
                p[k] = v.clone();
            }
            run(&mut s, "modify", p);
            let line = leader(&s, t);
            let (view, at) = (render::plan(&s.model, s.model.levels()[0].0, 1200, 900).view, s.model.tag_head(&tag(&s, t)).unwrap());
            assert!(line.len() >= 2 && near(line[0], at.0), "{shape} {way:?} {words}: {line:?}");
            // No part of it is where words of its own are drawn.
            let d = render::plan(&s.model, s.model.levels()[0].0, 1200, 900);
            let boxed = self::shape(&s, t);
            let own: Vec<[f32; 4]> = (d.prims.iter().zip(&d.owners).zip(&d.parts))
                .filter(|((_, o), part)| **o == Some(t as Id) && **part == render::Part::Text)
                .map(|((p, _), _)| about([p]))
                .filter(|b| b[2] < boxed[0] || b[0] > boxed[2] || b[3] < boxed[1] || b[1] > boxed[3])
                .collect();
            assert!(own.len() > 2, "{shape} {words}: its words are drawn outside its shape");
            // Toward a side with a word, from that word's outer end, level at first.
            if way == [4000.0, 0.0] {
                let (corner, start) = (view.px(line[1]), view.px(line[2]));
                assert!(
                    corner.0 < start.0 && (corner.1 - start.1).abs() < 0.01 && own.iter().all(|b| start.0 < b[0]),
                    "{shape}: {line:?} by {own:?}"
                );
            }
            for pair in line.windows(2) {
                for i in 0..=200 {
                    let (x, y) = view.px(pair[0] + (pair[1] - pair[0]) * (f64::from(i) / 200.0));
                    assert!(
                        own.iter().all(|b| x < b[0] || x > b[2] || y < b[1] || y > b[3]),
                        "{shape} {way:?} {words}: {line:?} over its words"
                    );
                }
            }
        }
        run(&mut s, "delete", json!({"ids": [t]}));
    }
}
