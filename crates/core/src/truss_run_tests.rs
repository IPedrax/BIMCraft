//! Trusses laid across a roof at a spacing (`truss {run}`): each under its own stretch of the roof, alike ones counted as one, drawn,
//! called out, scheduled and written to IFC one by one, and parted.

use serde_json::{Value, json};
use std::sync::Arc;

use crate::engine::Session;
use crate::geom::P2;
use crate::ids::Id;
use crate::model::{Element, Model};
use crate::truss::{Laid, Truss};

fn run(s: &mut Session, id: &str, p: Value) -> Value {
    s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"))
}

fn err(s: &mut Session, id: &str, p: Value) -> String {
    let before = s.model.clone();
    match s.execute(id, &p) {
        Ok(r) => panic!("{id} {p} should have been refused, and did {r}"),
        Err(e) => {
            assert_eq!(*s.model, *before, "a refused {id} changes nothing");
            e
        }
    }
}

fn id_of(v: &Value) -> Id {
    v["id"].as_u64().unwrap()
}

fn truss(m: &Model, id: Id) -> &Truss {
    let Some(Element::Truss(t)) = m.elements.get(id) else { panic!("no truss {id}") };
    t
}

fn laid(s: &Session, id: Id) -> Laid {
    crate::truss::worked(&s.model, id).unwrap().as_ref().clone().unwrap_or_else(|e| panic!("truss {id}: {e}"))
}

fn element(s: &mut Session, id: Id) -> Value {
    let all = run(s, "elements", json!({"category": "truss"}))["elements"].as_array().unwrap().clone();
    all.into_iter().find(|e| e["id"].as_u64() == Some(id)).unwrap()
}

fn tag_of(s: &Session) -> Id {
    s.model.elements.iter().find_map(|(i, e)| matches!(e, Element::Tag(_)).then_some(*i)).expect("a tag")
}

/// Where each of a run stands along x.
fn xs(l: &Laid) -> Vec<f64> {
    l.places.iter().map(|p| (p.truss.start.0 * 10.0).round() / 10.0).collect()
}

/// An 8 by 6 m house of 200 walls centred on their lines, 3 m to Level 2, under a roof there at 30 degrees, 500 out all round: a gable
/// roof with its ridge along x, or a hip roof.
fn house(gables: Value) -> (Session, Id) {
    let mut s = Session::new();
    run(&mut s, "wall", json!({"points": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]], "closed": true, "height": 3000}));
    let edge = [[-500, -500], [8500, -500], [8500, 6500], [-500, 6500]];
    let roof = id_of(&run(&mut s, "roof", json!({"boundary": edge, "gables": gables, "slope": 30, "level": "Level 2"})));
    (s, roof)
}

/// Trusses along the walls of `s`, drawn across its middle.
fn along(s: &mut Session, more: Value) -> Value {
    let mut p = json!({"start": [4000, 0], "end": [4000, 6000], "run": "walls"});
    p.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    run(s, "truss", p)
}

#[test]
fn along_its_walls_a_run_goes_from_outside_to_outside_with_one_at_each_end_and_one_shape() {
    let (mut s, _) = house(json!([1, 3]));
    let r = along(&mut s, json!({}));
    // 38 wide trusses flush with the walls' outside faces at 8100 and -100, the way up the page's left.
    assert_eq!((r["run"].as_f64(), r["spacing"].as_f64(), r["trusses"].as_u64()), (Some(8162.0), Some(600.0), Some(15)), "{r}");
    assert_eq!(r["notes"], json!([]));
    let id = id_of(&r);
    let l = laid(&s, id);
    let mut want: Vec<f64> = (0..14).map(|i| 8081.0 - 600.0 * f64::from(i)).collect();
    want.push(-81.0);
    assert_eq!(xs(&l), want);
    assert!(l.places.iter().all(|p| Arc::ptr_eq(&p.shape, &l.places[0].shape)), "alike trusses are one shape");
    let e = element(&mut s, id);
    assert_eq!((e["trusses"].as_u64(), e["kinds"].is_null()), (Some(15), true), "{e}");
    // The first truss alone, for one truss's wood.
    let one = id_of(&run(&mut s, "truss", json!({"start": [4000, 0], "end": [4000, 6000], "on_walls": true})));
    let single = element(&mut s, one);
    let kg = |e: &Value| e["weight_kg"].as_f64().unwrap();
    assert!((kg(&e) - 15.0 * kg(&single)).abs() < 0.1, "{} of {}", kg(&e), kg(&single));
    assert_eq!(e["cut_list"][0]["count"].as_u64(), single["cut_list"][0]["count"].as_u64().map(|n| 15 * n));
}

#[test]
fn a_run_goes_to_the_side_and_as_far_as_it_is_told_and_the_last_is_at_its_end() {
    let (mut s, _) = house(json!([1, 3]));
    let lay = |s: &mut Session, run_: f64, by: f64| {
        let r = run(s, "truss", json!({"start": [4000, 0], "end": [4000, 6000], "run": run_, "spacing": by}));
        xs(&laid(s, id_of(&r)))
    };
    // To the right of the line, up the page.
    assert_eq!(lay(&mut s, -1500.0, 600.0), [4000.0, 4600.0, 5200.0, 5500.0]);
    assert_eq!(lay(&mut s, 1200.0, 600.0), [4000.0, 3400.0, 2800.0]);
    // One that would run into the last stands against it: no gap is over the spacing.
    assert_eq!(lay(&mut s, 1220.0, 600.0), [4000.0, 3400.0, 2818.0, 2780.0]);
    assert_eq!(lay(&mut s, 500.0, 600.0), [4000.0, 3500.0]);
    // 24 inches where nothing says, in a project in feet.
    run(&mut s, "units", json!({"length": "ft-in"}));
    let r = run(&mut s, "truss", json!({"start": [4000, 0], "end": [4000, 6000], "run": 1219.2}));
    assert_eq!((r["spacing"].as_f64(), r["trusses"].as_u64()), (Some(609.6), Some(3)));
}

#[test]
fn under_a_hip_each_has_its_own_shape_the_two_ends_share_them_and_those_with_no_room_are_named() {
    let (mut s, roof) = house(json!([]));
    // So shallow that the first and the last, under the eaves of the hip ends, haven't the height of their chords.
    run(&mut s, "modify", json!({"id": roof, "slope": 15}));
    let r = along(&mut s, json!({"spacing": 500, "mark": "H"}));
    let id = id_of(&r);
    let l = laid(&s, id);
    assert!(l.places.len() < l.asked, "the ones at the ends have no room: {} of {}", l.places.len(), l.asked);
    let note = r["notes"][0].as_str().unwrap();
    assert!(note.starts_with("trusses 1") && note.contains(&format!("of {} are left out", l.asked)), "{note}");
    let kinds = l.alike();
    assert!(kinds.len() > 2 && kinds.len() < l.places.len(), "{} shapes of {}", kinds.len(), l.places.len());
    // The highest under the ridge, lower toward each end.
    let heights: Vec<f64> = l.places.iter().map(|p| p.shape.outline.height()).collect();
    let peak = heights.iter().copied().fold(0.0, f64::max);
    assert!(heights[0] < peak - 100.0 && *heights.last().unwrap() < peak - 100.0, "{heights:?}");
    // A row for each shape, with how many it has, all of them together the run.
    let fields = ["Mark", "Truss Height", "Count"];
    let t = run(&mut s, "schedule", json!({"name": "Trusses", "category": "truss", "fields": fields, "grouped": false}));
    let rows = t["rows"].as_array().unwrap();
    assert_eq!(rows.len(), kinds.len(), "{t}");
    let total: f64 = rows.iter().map(|r| r[2].as_f64().or_else(|| r[2].as_str().and_then(|x| x.parse().ok())).unwrap()).sum();
    assert_eq!(total as usize, l.places.len(), "{t}");
    let e = element(&mut s, id);
    assert_eq!(e["kinds"].as_array().map(Vec::len), Some(kinds.len()));
    // A roof lowered at its eaves is said once, and the run follows it.
    run(&mut s, "modify", json!({"id": roof, "slope": 40}));
    assert!(laid(&s, id).places.iter().map(|p| p.shape.outline.height()).fold(0.0, f64::max) > peak + 200.0);
}

#[test]
fn an_edit_makes_again_only_the_shapes_it_changes() {
    let (mut s, roof) = house(json!([]));
    let id = id_of(&along(&mut s, json!({"spacing": 500})));
    let kept = |s: &Session| laid(s, id).places.iter().map(|p| Arc::clone(&p.shape)).collect::<Vec<_>>();
    let was = kept(&s);
    // Nothing of its own: the very same.
    run(&mut s, "wall", json!({"points": [[0, 20000], [5000, 20000]]}));
    assert!(kept(&s).iter().zip(&was).all(|(a, b)| Arc::ptr_eq(a, b)));
    // The hip at one end made a gable: the trusses at the other keep the shapes they had, and those of the ridge.
    run(&mut s, "modify", json!({"id": roof, "gables": [1]}));
    let now = kept(&s);
    let same = now.iter().filter(|x| was.iter().any(|y| Arc::ptr_eq(x, y))).count();
    let tall = |l: &[Arc<crate::truss::Shape>]| l.iter().map(|x| x.outline.height()).sum::<f64>();
    assert!(same * 2 > now.len() && tall(&now) > tall(&was) + 1000.0, "{same} of {} kept", now.len());
}

#[test]
fn mirrored_turned_and_copied_a_run_stays_on_its_side() {
    let (mut s, roof) = house(json!([1, 3]));
    let id = id_of(&run(&mut s, "truss", json!({"start": [7000, 0], "end": [7000, 6000], "run": 1200})));
    assert_eq!(xs(&laid(&s, id)), [7000.0, 6400.0, 5800.0]);
    let r = run(&mut s, "copy", json!({"ids": [id, roof], "by": [20000, 0]}));
    let copy =
        r["ids"].as_array().unwrap().iter().filter_map(Value::as_u64).find(|c| matches!(s.model.elements.get(*c), Some(Element::Truss(_))));
    assert_eq!(xs(&laid(&s, copy.unwrap())), [27000.0, 26400.0, 25800.0]);
    run(&mut s, "mirror", json!({"ids": [id], "axis": [[4000, 0], [4000, 1000]], "copy": false}));
    assert_eq!(xs(&laid(&s, id)), [1000.0, 1600.0, 2200.0], "a mirror image goes the other way");
    assert_eq!(truss(&s.model, id).run, Some(-1200.0));
    run(&mut s, "rotate", json!({"ids": [id], "about": [4000, 3000], "angle": 180}));
    assert_eq!(xs(&laid(&s, id)), [7000.0, 6400.0, 5800.0]);
}

#[test]
fn split_at_one_it_is_by_itself_between_two_runs_and_nothing_moves() {
    let (mut s, _) = house(json!([1, 3]));
    let id = id_of(&along(&mut s, json!({"mark": "T1"})));
    let all = xs(&laid(&s, id));
    run(&mut s, "tag", json!({"ids": [id], "level": "Level 2", "span": [[7000, 2000], [0, 2000]]}));
    let tag = tag_of(&s);
    let before = s.model.clone();
    let r = run(&mut s, "truss_split", json!({"id": id, "at": 3}));
    assert_eq!(r["numbers"], json!([[1, 2], [3, 3], [4, 15]]), "{r}");
    let ids: Vec<Id> = r["ids"].as_array().unwrap().iter().filter_map(Value::as_u64).collect();
    assert_eq!(ids[0], id, "the first part is the run it was");
    assert_eq!(ids.iter().flat_map(|i| xs(&laid(&s, *i))).collect::<Vec<_>>(), all);
    assert_eq!(truss(&s.model, ids[1]).run, None);
    assert!(ids.iter().all(|i| truss(&s.model, *i).mark == "T1"));
    let Some(Element::Tag(t)) = s.model.elements.get(tag) else { panic!("its callout is gone") };
    assert_eq!(t.host, s.model.guid(ids[2]), "with the part it crosses most of");
    run(&mut s, "undo", json!({}));
    assert_eq!(s.model.elements, before.elements);
    // The first has no run before it, the last none after.
    let r = run(&mut s, "truss_split", json!({"id": id, "at": 1}));
    assert_eq!(r["numbers"], json!([[1, 1], [2, 15]]));
    assert!(err(&mut s, "truss_split", json!({"id": id, "at": 1})).contains("one by itself"));
    let rest = r["ids"][1].as_u64().unwrap();
    assert!(err(&mut s, "truss_split", json!({"id": rest, "at": 15})).contains("1 to 14"));
    assert!(err(&mut s, "truss_split", json!({"id": rest, "at": "changes"})).contains("all alike"));
}

#[test]
fn no_two_of_a_run_are_farther_apart_than_its_spacing_whatever_its_length() {
    let mut t = Truss::plain(crate::ids::Guid::from_u128(1), P2(0.0, 0.0), P2(0.0, 6000.0));
    t.spacing = Some(600.0);
    for wide in [38.0, 76.0, 114.0] {
        for run in (100..4000).step_by(7).map(f64::from) {
            t.run = Some(run);
            let at = t.stations(wide);
            assert_eq!((at[0], *at.last().unwrap()), (0.0, run), "one at each end");
            let gaps: Vec<f64> = at.windows(2).map(|w| w[1] - w[0]).collect();
            assert!(gaps.iter().all(|g| *g <= 600.5), "{run}: {at:?}");
            assert!(gaps.iter().all(|g| *g >= wide - 1e-9 || at.len() == 2), "{run}: {at:?}");
        }
    }
    // Twenty past the second: that one stands against the last.
    t.run = Some(-1220.0);
    assert_eq!(t.stations(38.0), [0.0, -600.0, -1182.0, -1220.0]);
    t.run = Some(1200.3);
    assert_eq!(t.stations(38.0), [0.0, 600.0, 1200.3], "a sum's rounding adds none");
}

#[test]
fn the_last_two_of_a_run_closer_than_a_run_may_be_are_split_into_one_and_one() {
    let (mut s, _) = house(json!([1, 3]));
    let one = json!({"start": [7000, 0], "end": [7000, 6000], "on_walls": true, "level": "Level 2", "run": 6050, "spacing": 600});
    let id = id_of(&run(&mut s, "truss", one));
    let all = xs(&laid(&s, id));
    assert_eq!(all.len(), 12);
    let r = run(&mut s, "truss_split", json!({"id": id, "at": 10}));
    assert_eq!(r["numbers"], json!([[1, 9], [10, 10], [11, 11], [12, 12]]), "{r}");
    let ids: Vec<Id> = r["ids"].as_array().unwrap().iter().filter_map(Value::as_u64).collect();
    assert_eq!(ids.iter().flat_map(|i| xs(&laid(&s, *i))).collect::<Vec<_>>(), all);
    // A run is changed to a length; to null it is one truss, with no spacing.
    assert!(err(&mut s, "modify", json!({"id": id, "run": "walls"})).contains("as it is placed"));
    run(&mut s, "modify", json!({"id": id, "run": null}));
    assert_eq!((truss(&s.model, id).run, truss(&s.model, id).spacing), (None, None));
}

#[test]
fn split_where_the_shape_changes_each_part_has_one_shape() {
    let (mut s, _) = house(json!([]));
    let id = id_of(&along(&mut s, json!({"spacing": 500})));
    let all = xs(&laid(&s, id));
    let r = run(&mut s, "truss_split", json!({"id": id, "at": "changes"}));
    let ids: Vec<Id> = r["ids"].as_array().unwrap().iter().filter_map(Value::as_u64).collect();
    assert!(ids.len() > 3, "{r}");
    assert_eq!(ids.iter().flat_map(|i| xs(&laid(&s, *i))).collect::<Vec<_>>(), all, "those there were, where they were");
    assert!(ids.iter().all(|i| laid(&s, *i).alike().len() == 1));
}

#[test]
fn one_callout_says_how_many_their_mark_and_their_spacing_and_follows_the_run() {
    let (mut s, _) = house(json!([1, 3]));
    let id = id_of(&along(&mut s, json!({})));
    run(&mut s, "tag", json!({"ids": [id], "level": "Level 2", "span": true}));
    let tag = tag_of(&s);
    let text = |s: &Session| {
        let Some(Element::Tag(t)) = s.model.elements.get(tag) else { panic!("no tag") };
        s.model.tag_text(t)
    };
    assert_eq!(text(&s), "(15) ROOF TRUSSES @ 600 O.C.");
    run(&mut s, "modify", json!({"id": id, "mark": "T1", "spacing": 1200}));
    assert_eq!(text(&s), "(8) T1 TRUSSES @ 1200 O.C.");
    run(&mut s, "units", json!({"length": "ft-in"}));
    run(&mut s, "modify", json!({"id": id, "spacing": 609.6}));
    assert_eq!(text(&s), "(15) T1 TRUSSES @ 24\" O.C.");
    // Moved with it, and off it, it names nothing.
    let at = |s: &Session| if let Some(Element::Tag(t)) = s.model.elements.get(tag) { t.span.unwrap()[0] } else { P2(0.0, 0.0) };
    let was = at(&s);
    run(&mut s, "move", json!({"ids": [id], "by": [0, 100]}));
    assert!((at(&s).0 - was.0).abs() < 0.01 && (at(&s).1 - was.1 - 100.0).abs() < 0.01, "{:?}", at(&s));
    run(&mut s, "modify", json!({"id": id, "run": null}));
    assert!(["?", "T1 TRUSS"].contains(&text(&s).as_str()), "{}", text(&s));
    assert!(err(&mut s, "tag", json!({"ids": [id], "level": "Level 2", "span": true})).contains("one truss"));
    // One by itself is tagged by its mark.
    run(&mut s, "tag", json!({"ids": [id], "level": "Level 2"}));
    let marks: Vec<String> = s
        .model
        .elements
        .values()
        .filter_map(|e| if let Element::Tag(t) = e { (t.span.is_none()).then(|| s.model.tag_text(t)) } else { None })
        .collect();
    assert_eq!(marks, ["T1"]);
}

#[test]
fn every_one_of_a_run_is_drawn_is_in_3d_and_is_an_assembly_of_its_own_in_ifc() {
    let (mut s, _) = house(json!([1, 3]));
    let before = crate::view3d::solids(&s.model).len();
    let id = id_of(&along(&mut s, json!({"spacing": 2000})));
    let n = laid(&s, id).places.len();
    assert_eq!(n, 6);
    assert_eq!(crate::view3d::solids(&s.model).len(), before + n * 7, "a mesh a piece");
    let view = crate::render::View { angle: 0.0, scale: 0.1, cx: 4000.0, cy: 3000.0, width: 1200, height: 900 };
    let d = crate::render::draw(&s.model, s.model.levels()[1].0, view);
    assert_eq!(d.owners.iter().filter(|o| **o == Some(id)).count(), n, "a rectangle each");
    let ids = |ifc: &str| {
        let whole = ifc.lines().filter(|l| l.contains("IFCELEMENTASSEMBLY("));
        whole.map(|l| l.split('\'').nth(1).unwrap().to_string()).collect::<Vec<_>>()
    };
    let ifc = crate::ifc::export(&s.model);
    let was = ids(&ifc);
    let mut each = was.clone();
    each.sort();
    each.dedup();
    assert_eq!((was.len(), each.len()), (n, n), "each its own GlobalId");
    assert_eq!(ifc.lines().filter(|l| l.contains("IFCMEMBER(")).count(), n * 7);
    // Longer at its far end, those there were are the same.
    run(&mut s, "modify", json!({"id": id, "run": 10_000}));
    let now = ids(&crate::ifc::export(&s.model));
    assert_eq!(now[..4], was[..4]);
    let text = s.model.to_json().unwrap();
    let (back, left_out) = Model::read(&text).unwrap();
    assert!(left_out.is_empty(), "{left_out:?}");
    assert_eq!(back.elements.get(id), s.model.elements.get(id));
}

#[test]
fn under_a_hip_whose_first_truss_is_left_out_none_of_the_others_is_called_by_the_elements_own() {
    let (mut s, roof) = house(json!([]));
    run(&mut s, "modify", json!({"id": roof, "slope": 15}));
    let id = id_of(&along(&mut s, json!({"spacing": 500})));
    assert!(laid(&s, id).places[0].number > 1);
    let ifc = crate::ifc::export(&s.model);
    assert!(!ifc.lines().any(|l| l.contains("IFCELEMENTASSEMBLY(") && l.contains(&format!("'{id}'"))), "each by its number");
}

#[test]
fn what_cannot_be_a_run_is_refused_with_what_to_fix() {
    let (mut s, _) = house(json!([1, 3]));
    let with = |more: Value| {
        let mut p = json!({"start": [4000, 0], "end": [4000, 6000]});
        p.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        p
    };
    for (more, says) in [
        (json!({"spacing": 600}), "`run`"),
        (json!({"run": 1200, "spacing": 10}), "`spacing` is 100 mm or more"),
        (json!({"run": 20}), "100 mm or more"),
        (json!({"run": 900_000, "spacing": 100}), "more than 500"),
        (json!({"run": "roof"}), "\"walls\""),
        (json!({"run": 1e12}), "run"),
    ] {
        let e = err(&mut s, "truss", with(more.clone()));
        assert!(e.contains(says), "{more}: {e}");
    }
    let mut empty = Session::new();
    assert!(err(&mut empty, "truss", with(json!({"run": "walls"}))).contains("no wall under its ends"));
    // Off its walls, along the roof from edge to edge.
    let mut s = Session::new();
    run(
        &mut s,
        "roof",
        json!({"boundary": [[-500, -500], [8500, -500], [8500, 6500], [-500, 6500]], "gables": [1, 3], "slope": 30, "level": "Level 2"}),
    );
    let r = run(&mut s, "truss", with(json!({"run": "walls"})));
    assert_eq!((r["run"].as_f64(), r["start"][0].as_f64()), (Some(8962.0), Some(8481.0)), "{r}");
}
