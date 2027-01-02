//! Clear spots for tags.
use crate::engine::Session;
use crate::geom::P2;
use crate::model::{Element, Id, Tag};
use serde_json::{Value, json};

fn run(s: &mut Session, command: &str, params: Value) -> Value {
    s.execute(command, &params).unwrap_or_else(|e| panic!("{command}: {e}"))
}

fn id(v: &Value) -> Id {
    (v["id"].as_u64().or(v["ids"][0].as_u64())).unwrap_or_else(|| panic!("{v}")) as Id
}

fn tag(s: &Session, id: Id) -> Tag {
    match s.model.elements.get(id) {
        Some(Element::Tag(t)) => t.clone(),
        e => panic!("{e:?}"),
    }
}

/// A wall 8 m long with a window in its middle, its tag type putting its tags above.
fn window(s: &mut Session) -> (Id, Id) {
    run(s, "tag_type", json!({"name": "Over", "of": "window", "position": "above", "default": true}));
    let wall = id(&run(s, "wall", json!({"points": [[0, 0], [8000, 0]]})));
    (wall, id(&run(s, "window", json!({"wall": wall, "offset": 4000, "mark": "W1"}))))
}

#[test]
fn a_tag_with_nothing_in_its_way_stands_where_its_type_puts_it() {
    let mut s = Session::new();
    let (_, w) = window(&mut s);
    let r = run(&mut s, "tag", json!({"ids": [w]}));
    let t = tag(&s, id(&r));
    assert_eq!((t.offset, t.found, r.get("crowded")), (None, false, None));
}

#[test]
fn a_tag_goes_to_the_first_side_with_nothing_there() {
    let mut s = Session::new();
    let (_, w) = window(&mut s);
    let first = id(&run(&mut s, "tag", json!({"ids": [w]})));
    let usual = s.model.tag_usual_place(&tag(&s, first));
    run(&mut s, "delete", json!({"ids": [first]}));
    run(&mut s, "text", json!({"at": [4000.0 + usual.0, usual.1], "text": "SEE DETAIL"}));
    let a = id(&run(&mut s, "tag", json!({"ids": [w]})));
    let t = tag(&s, a);
    assert!(t.found && t.offset.unwrap().1 < 0.0, "below: {:?}", t.offset);
    // A second is clear of the first, and of the window.
    let b = id(&run(&mut s, "tag", json!({"ids": [w]})));
    let u = tag(&s, b);
    assert!(u.found && u.offset.unwrap().dist(t.offset.unwrap()) > 200.0, "{:?} {:?}", u.offset, t.offset);
    // Arranged again, nothing moves; the note gone, the first goes home.
    assert_eq!(run(&mut s, "tag_arrange", json!({}))["arranged"], json!([]));
    let note = *s.model.elements.iter().find(|(_, e)| matches!(e, Element::Text(_))).unwrap().0;
    run(&mut s, "delete", json!({"ids": [note]}));
    let r = run(&mut s, "tag_arrange", json!({}));
    assert_eq!((tag(&s, a).offset, tag(&s, a).found), (None, false), "{r}");
}

#[test]
fn arranging_leaves_a_tag_someone_moved_unless_told() {
    let mut s = Session::new();
    let (_, w) = window(&mut s);
    let a = id(&run(&mut s, "tag", json!({"ids": [w]})));
    run(&mut s, "modify", json!({"id": a, "offset": [100, 50]}));
    run(&mut s, "tag_arrange", json!({"ids": [a]}));
    assert_eq!((tag(&s, a).offset, tag(&s, a).found), (Some(P2(100.0, 50.0)), false));
    run(&mut s, "tag_arrange", json!({"ids": [a], "moved": true}));
    assert_eq!(tag(&s, a).offset, None);
    // One found, then dragged, is where it was dragged.
    let usual = s.model.tag_usual_place(&tag(&s, a));
    run(&mut s, "text", json!({"at": [4000.0 + usual.0, usual.1], "text": "SEE DETAIL"}));
    run(&mut s, "tag_arrange", json!({}));
    assert!(tag(&s, a).found);
    run(&mut s, "move", json!({"ids": [a], "by": [10, 0]}));
    assert!(!tag(&s, a).found);
    assert!(s.execute("tag_arrange", &json!({"ids": [w]})).unwrap_err().contains("isn't a tag"));
}

#[test]
fn tags_of_windows_side_by_side_keep_clear_of_each_other() {
    let mut s = Session::new();
    run(
        &mut s,
        "tag_type",
        json!({"name": "Wide", "of": "window", "position": "above", "default": true,
        "parts": [{"parameter": "Mark", "prefix": "WINDOW NUMBER "}]}),
    );
    let wall = id(&run(&mut s, "wall", json!({"points": [[0, 0], [9000, 0]]})));
    for (k, at) in [1500, 3000, 4500, 6000, 7500].into_iter().enumerate() {
        run(&mut s, "window", json!({"wall": wall, "offset": at, "mark": format!("W{k}")}));
    }
    let r = run(&mut s, "tag", json!({"category": "window"}));
    assert!(r.get("crowded").is_none(), "{r}");
    let level = s.model.levels()[0].0;
    let view = crate::render::View { scale: 0.1, cx: 4500.0, cy: 0.0, width: 1600, height: 1600, angle: 0.0 };
    let d = crate::render::draw(&s.model, level, view);
    let mut boxes: std::collections::BTreeMap<Id, [f32; 4]> = std::collections::BTreeMap::new();
    for ((prim, owner), part) in d.prims.iter().zip(&d.owners).zip(&d.parts) {
        let Some(id) = owner.filter(|id| matches!(s.model.elements.get(*id), Some(Element::Tag(_)))) else { continue };
        if *part != crate::render::Part::Text {
            continue;
        }
        let Some(b) = crate::tag_spots::box_of(prim) else { continue };
        let all = boxes.entry(id).or_insert(b);
        *all = [all[0].min(b[0]), all[1].min(b[1]), all[2].max(b[2]), all[3].max(b[3])];
    }
    let boxes: Vec<_> = boxes.into_values().collect();
    assert_eq!(boxes.len(), 5);
    for (i, a) in boxes.iter().enumerate() {
        for b in &boxes[i + 1..] {
            assert!(!(a[0] < b[2] && b[0] < a[2] && a[1] < b[3] && b[1] < a[3]), "{a:?} {b:?}");
        }
    }
}

#[test]
fn the_check_finds_tags_over_each_other_empty_cut_and_pointing_at_nothing() {
    let mut s = Session::new();
    let (wall, w) = window(&mut s);
    let other = id(&run(&mut s, "window", json!({"wall": wall, "offset": 6500})));
    let level = s.model.levels()[0].0;
    let a = id(&run(&mut s, "tag", json!({"ids": [w]})));
    let seen = |s: &mut Session| run(s, "tag_check", json!({"view": level}))["views"][0].clone();
    let r = seen(&mut s);
    assert_eq!((r["count"].clone(), r["maybe_missing"].clone()), (json!(0), json!([other])), "{r}");
    // Another put right on it, a leader ending in the air, a crop through it.
    let place = s.model.tag_usual_place(&tag(&s, a));
    let b = id(&run(&mut s, "tag", json!({"ids": [w], "offset": [place.0 + 20.0, place.1]})));
    assert_eq!(seen(&mut s)["overlapping"], json!([[b, a]]));
    run(&mut s, "modify", json!({"id": b, "offset": [0, 3000], "leader_end": [0, 900]}));
    let r = seen(&mut s);
    assert_eq!((r["overlapping"].clone(), r["leader_off"].clone()), (json!([]), json!([b])), "{r}");
    run(&mut s, "modify", json!({"id": level, "crop": [[-1000, -1000], [9000, 3000]]}));
    assert_eq!(seen(&mut s)["cut"], json!([b]));
    // One with nothing to say.
    run(&mut s, "tag_type", json!({"name": "Over", "parts": [{"parameter": "Type Mark"}]}));
    assert_eq!(seen(&mut s)["empty"], json!([a, b]));
    // Nothing on a sheet, nothing to look over; then its plan, where such tags are blank.
    assert_eq!(run(&mut s, "tag_check", json!({})), json!({"count": 0, "views": [], "tagged_nowhere": []}));
    let sheet = id(&run(&mut s, "sheet", json!({"number": "A101", "name": "Plan"})));
    run(&mut s, "place", json!({"sheet": "A101", "view": level, "at": [200, 150]}));
    assert_eq!(run(&mut s, "tag_check", json!({"sheet": "A101"}))["views"][0]["empty"], json!([a, b]));
    let lettered = |d: &crate::render::Drawing| {
        let words = d.owners.iter().zip(&d.parts).filter(|(_, p)| **p == crate::render::Part::Text);
        [a, b].map(|tag| words.clone().any(|(o, _)| *o == Some(tag)))
    };
    let view = crate::render::View { scale: 0.1, cx: 4000.0, cy: 0.0, width: 1200, height: 1200, angle: 0.0 };
    assert_eq!(lettered(&crate::render::draw(&s.model, level, view)), [true; 2], "a question mark each");
    assert_eq!(lettered(&crate::sheet::draw(&s.model, sheet).unwrap()), [false; 2]);
}

#[test]
fn a_tag_its_family_draws_as_a_symbol_without_a_label_is_not_empty() {
    let mut s = Session::new();
    let wall = id(&run(&mut s, "wall", json!({"points": [[0, 0], [8000, 0]]})));
    let w = id(&run(&mut s, "window", json!({"wall": wall, "offset": 4000, "mark": ""})));
    let level = s.model.levels()[0].0;
    let triangle = json!([[-4, -2], [4, -2], [0, 4], [-4, -2]]);
    let label = json!({"text": {"at": [0, 0], "height": 2.5, "value": "{Mark}"}});
    let mut tag_of = |name: &str, symbols: Value, up: i32| {
        run(
            &mut s,
            "family",
            json!({"name": name, "category": "annotation", "types": {"Standard": {}}, "symbols": symbols, "parameters": [
            {"name": "Mark", "kind": "text", "instance": true, "value": ""},
            {"name": "Shown", "kind": "yesno", "instance": true, "value": false}]}),
        );
        run(&mut s, "tag_type", json!({"name": name, "of": "window", "family": name, "parts": [{"parameter": "Type"}], "leader": "never"}));
        id(&run(&mut s, "tag", json!({"ids": [w], "type": name, "offset": [0, up]})))
    };
    tag_of("Triangle", json!([{"line": triangle}]), 800);
    tag_of("Dot", json!([{"dot": {"centre": [0, 0], "radius": 2}}]), 3000);
    // Its label is switched off: what shows is the symbol.
    tag_of("Label off", json!([{"line": triangle}, {"text": label["text"], "visible": "Shown"}]), 5000);
    // Nothing of it shows; it is a line with no length; its label has nothing to say, by itself or by a symbol.
    let empty = [
        tag_of("Hidden", json!([{"line": triangle, "visible": "Shown"}]), 7000),
        tag_of("Point", json!([{"line": [[1, 1], [1, 1]]}]), 9000),
        tag_of("Label", json!([label]), 11_000),
        tag_of("Label by a symbol", json!([{"line": triangle}, label]), 13_000),
    ];
    let found = run(&mut s, "tag_check", json!({"view": level}));
    assert_eq!(found["views"][0]["empty"], json!(empty), "{found}");
    assert_eq!(found["count"], json!(empty.len()), "{found}");
    // With a mark to say, those with a label say it.
    run(&mut s, "modify", json!({"id": w, "mark": "W1"}));
    assert_eq!(run(&mut s, "tag_check", json!({"view": level}))["views"][0]["empty"], json!(empty[..2]));
}

#[test]
fn a_rooms_tag_stays_in_its_room_and_reads_over_furniture_where_all_of_it_is_furnished() {
    let mut s = Session::new();
    run(&mut s, "wall", json!({"points": [[0, 0], [3000, 0], [3000, 3000], [0, 3000]], "closed": true}));
    let room = id(&run(&mut s, "room", json!({"point": [1500, 1500], "name": "Office"})));
    // Desks of 1200 x 600 from wall to wall.
    let desk = |s: &mut Session, x: i32, y: i32| id(&run(s, "component", json!({"family": "Desk", "at": [x, y]})));
    let desks: Vec<Id> =
        [900, 2100].iter().flat_map(|x| [400, 1000, 1600, 2200, 2600].map(|y| (*x, y))).map(|(x, y)| desk(&mut s, x, y)).collect();
    // Nowhere in the room is clear of the desk: the tag lies over it, where its type puts it, and that is no fault.
    let r = run(&mut s, "tag", json!({"ids": [room]}));
    let t = id(&r);
    assert_eq!((tag(&s, t).offset, r.get("crowded")), (None, None));
    // Of a note it does keep clear, but not by leaving the room.
    run(&mut s, "delete", json!({"ids": desks}));
    run(&mut s, "text", json!({"at": [1500, 1500], "text": "NOTE"}));
    run(&mut s, "tag_arrange", json!({"ids": [t]}));
    let to = tag(&s, t).offset.unwrap_or(P2(0.0, 0.0));
    assert!(to.0.abs() < 1500.0 && to.1.abs() < 1500.0, "{to:?}");
}

/// A drawing of one note, METRES, at 5 m by 5 m.
fn note_dxf() -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("bimcraft-tag-spots-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("note.dxf");
    let text = "0\nSECTION\n2\nHEADER\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n\
                0\nTEXT\n8\n0\n10\n5000\n20\n5000\n40\n250\n1\nMETRES\n0\nENDSEC\n0\nEOF\n";
    std::fs::write(&path, text).unwrap();
    path
}

#[test]
fn a_tag_keeps_clear_of_the_lettering_of_whatever_letters_in_a_plan() {
    let note = note_dxf();
    let kinds = [
        ("stair", json!({"start": [5000, 0], "end": [5000, 4000], "width": 1000})),
        ("ramp", json!({"start": [3000, 0], "end": [9000, 0], "width": 1500, "height": 600})),
        ("property_line", json!({"points": [[0, 0], [30000, 0], [30000, 20000], [0, 20000]]})),
        ("import_cad", json!({"path": note, "position": "origin"})),
        ("text", json!({"at": [4000, 4000], "text": "SEE DETAIL"})),
    ];
    for (command, params) in kinds {
        let mut s = Session::new();
        run(&mut s, "tag_type", json!({"name": "On", "of": "component", "position": "centered", "default": true}));
        let v = run(&mut s, command, params);
        let level = s.model.lookup().levels().next().unwrap();
        let d = crate::render::plan(&s.model, level, 1200, 1200);
        // The middle of the first thing it letters.
        let lettered = d.prims.iter().zip(&d.parts).filter(|(_, p)| **p == crate::render::Part::Text);
        let [x0, y0, x1, y1] = lettered.filter_map(|(p, _)| crate::tag_spots::box_of(p)).next().unwrap_or_else(|| panic!("{command} {v}"));
        let at = d.view.mm(((x0 + x1) / 2.0, (y0 + y1) / 2.0));
        let desk = id(&run(&mut s, "component", json!({"family": "Desk", "at": [at.0, at.1]})));
        let r = run(&mut s, "tag", json!({"ids": [desk]}));
        assert!(tag(&s, id(&r)).found, "{command}: {r}, on its lettering at {at:?}");
        let found = crate::tag_spots::check(&s.model, level, false);
        assert!(found.overlapping.is_empty(), "{command}: {found:?}");
    }
}

#[test]
fn the_check_names_what_is_tagged_twice_alike_without_counting_it() {
    let mut s = Session::new();
    let (_, w) = window(&mut s);
    let level = s.model.lookup().levels().next().unwrap();
    run(&mut s, "tag", json!({"ids": [w]}));
    // Its height beside its mark is another tag.
    run(&mut s, "tag_type", json!({"name": "Height", "of": "window", "parts": [{"parameter": "Height"}]}));
    run(&mut s, "tag", json!({"ids": [w], "type": "Height"}));
    let twice = |s: &Session| crate::tag_spots::check(&s.model, level, false).twice;
    assert!(twice(&s).is_empty());
    run(&mut s, "tag", json!({"ids": [w]}));
    assert_eq!(twice(&s), [w]);
    let v = run(&mut s, "tag_check", json!({"view": level}));
    assert_eq!((&v["views"][0]["maybe_twice"], &v["count"]), (&json!([w]), &json!(0)));
}

/// A room 8 m by 6 with two doors in its south wall and a window in its east one, everything with its starter's tag type.
fn room_with_doors(s: &mut Session) -> (Vec<Id>, [Id; 2]) {
    let v = run(s, "wall", json!({"points": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]], "closed": true, "height": 3000}));
    let walls: Vec<Id> = v["ids"].as_array().unwrap().iter().map(|v| v.as_u64().unwrap() as Id).collect();
    let doors = [2000, 5000].map(|at| id(&run(s, "door", json!({"wall": walls[0], "offset": at}))));
    run(s, "window", json!({"wall": walls[1], "offset": 3000}));
    run(s, "tag_type", json!({"starters": true}));
    (walls, doors)
}

fn tag_of(s: &Session, host: Id) -> (Id, Tag) {
    let g = s.model.elements.guid(host).unwrap();
    let tags = s.model.elements.iter().filter_map(|(id, e)| if let Element::Tag(t) = e { Some((*id, t.clone())) } else { None });
    tags.filter(|(_, t)| t.host == g).max_by_key(|(id, _)| *id).unwrap()
}

#[test]
fn a_walls_tag_slides_along_its_wall_before_it_goes_past_an_end() {
    let mut s = Session::new();
    let (walls, _) = room_with_doors(&mut s);
    run(&mut s, "tag", json!({"category": ["door", "window", "wall"]}));
    // Beside its own wall, between its ends: never past them, where it reads as another's.
    for (k, w) in walls.iter().enumerate() {
        let wall = s.model.wall(*w).unwrap().clone();
        let (_, t) = tag_of(&s, *w);
        let (_, head) = s.model.tag_head(&t).unwrap();
        let (along, off) = crate::walls::Axis::of(&wall).project(head);
        let long = wall.start.dist(wall.end);
        // Nor do its words.
        let half = s.model.tag_type(&t).map_or(0.0, |ty| {
            let words = s.model.tag_words(&t, &crate::rooms::Rooms::new(&s.model));
            ty.size(&s.model, &words).0 * crate::graphics::scale_of(&s.model, s.model.level_of(&s.model.elements[w]).unwrap())
        });
        assert!(
            (half - 1.0..=long - half + 1.0).contains(&along) && off.abs() < 2000.0,
            "wall {k}: {head:?} is {along} along it and {off} off"
        );
    }
    // Level tags too, by a wall that runs up the page.
    run(&mut s, "tag_type", json!({"name": "Level", "of": "wall", "position": "right", "orientation": "horizontal"}));
    let w = walls[3];
    for _ in 0..3 {
        let t = id(&run(&mut s, "tag", json!({"ids": [w], "type": "Level"})));
        let head = s.model.tag_head(&tag(&s, t)).unwrap().1;
        assert!((0.0..=6000.0).contains(&head.1), "{head:?}");
    }
}

#[test]
fn a_walls_tag_makes_way_for_its_doors_drawn_after_it_unless_someone_put_it_there() {
    let mut s = Session::new();
    let (walls, doors) = room_with_doors(&mut s);
    run(&mut s, "tag", json!({"category": ["wall"]}));
    // Wherever the walls' tags went, each door's tag, given one by one, stands where its type puts it.
    for d in doors {
        let first = tag_of(&s, walls[0]).1.offset;
        let t = id(&run(&mut s, "tag", json!({"ids": [d]})));
        assert_eq!(tag(&s, t).offset, None, "the wall's was at {first:?}");
    }
    let level = s.model.lookup().levels().next().unwrap();
    assert_eq!(crate::tag_spots::check(&s.model, level, false).count(), 0);
    let mut s = Session::new();
    let (walls, doors) = room_with_doors(&mut s);
    // Where the door's goes with no other there.
    let d = id(&run(&mut s, "tag", json!({"ids": [doors[0]]})));
    let (_, place) = s.model.tag_head(&tag(&s, d)).unwrap();
    run(&mut s, "delete", json!({"ids": [d]}));
    let t = id(&run(&mut s, "tag", json!({"ids": [walls[0]]})));
    let off = place - s.model.anchor(walls[0]).unwrap();
    // Put over the door's place by hand, it stays, and the door's goes elsewhere.
    run(&mut s, "modify", json!({"id": t, "offset": [off.0, off.1]}));
    let d = id(&run(&mut s, "tag", json!({"ids": [doors[0]]})));
    assert!(tag(&s, d).offset.is_some());
    assert!(tag(&s, t).offset.is_some_and(|p| p.dist(off) < 1e-6));
}

#[test]
fn doors_in_a_wall_have_their_tags_where_their_type_puts_them_whatever_the_wall_was_given() {
    let mut s = Session::new();
    let (walls, doors) = room_with_doors(&mut s);
    let ids: Vec<Id> = walls.iter().chain(&doors).copied().collect();
    let made = run(&mut s, "tag", json!({"ids": ids}));
    for d in doors {
        assert_eq!(tag_of(&s, d).1.offset, None, "{made}");
    }
    // The reply is in the order asked for.
    for (tag, host) in made["ids"].as_array().unwrap().iter().zip(&ids) {
        assert_eq!(tag_of(&s, *host).0, tag.as_u64().unwrap() as Id);
    }
}

#[test]
fn a_tag_copied_alone_names_the_door_it_comes_to() {
    let mut s = Session::new();
    let (_, [a, b]) = room_with_doors(&mut s);
    let t = id(&run(&mut s, "tag", json!({"ids": [a]})));
    let from = s.model.anchor(a).unwrap();
    let by = s.model.anchor(b).unwrap() - from;
    let copy = id(&run(&mut s, "copy", json!({"ids": [t], "by": [by.0, by.1]})));
    let c = tag(&s, copy);
    assert_eq!((c.host, c.offset), (s.model.elements.guid(b).unwrap(), None));
    assert_eq!(s.model.tag_text(&c), s.model.tag_text(&tag_of(&s, b).1));
    // Where there is no door it is another of the same door's, where it was put.
    let copy = id(&run(&mut s, "copy", json!({"ids": [t], "by": [0, 3000]})));
    assert_eq!(tag(&s, copy).host, s.model.elements.guid(a).unwrap());
    assert!(tag(&s, copy).offset.is_some());
    // With its door, its door's copy.
    let v = run(&mut s, "copy", json!({"ids": [a, t], "by": [1200, 0]}));
    let made: Vec<Id> = v["ids"].as_array().unwrap().iter().map(|v| v.as_u64().unwrap() as Id).collect();
    let (door, tagged) = (
        made.iter().find(|id| s.model.elements.get(**id).unwrap().category() == "door").unwrap(),
        made.iter().find(|id| matches!(s.model.elements.get(**id), Some(Element::Tag(_)))).unwrap(),
    );
    assert_eq!(tag(&s, *tagged).host, s.model.elements.guid(*door).unwrap());
}
