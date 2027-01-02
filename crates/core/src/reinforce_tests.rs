//! Bars by rules: `reinforce` arms a beam, a column, a footing, a strip footing or a floor from the cover and the bars, stirrups and meshes it is
//! told, through the commands every front end drives.

use serde_json::{Value, json};

use crate::element_json;
use crate::engine::Session;
use crate::model::Element;

fn run(s: &mut Session, id: &str, p: Value) -> Value {
    s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"))
}

fn ids(r: &Value) -> Vec<u64> {
    r["ids"].as_array().unwrap().iter().map(|v| v.as_u64().unwrap()).collect()
}

fn fails(s: &mut Session, id: &str, p: Value) -> String {
    let before = s.model.clone();
    let e = s.execute(id, &p).expect_err(&format!("{id} {p} should fail"));
    assert_eq!(*s.model, *before, "a refused {id} changes nothing");
    e
}

/// A beam 200 x 500 and 6 m long with its top at the level: its centre line is at z -250, its section spans z -500 to 0 and y
/// -100 to 100.
fn beam(s: &mut Session) -> u64 {
    ids(&run(s, "beam", json!({"points": [[0, 0], [6000, 0]]})))[0]
}

/// The bars of `host` on `layer`, by id.
fn on(s: &Session, host: u64, layer: &str) -> Vec<Value> {
    let guid = s.model.elements.guid(host).unwrap();
    s.model
        .elements
        .iter()
        .filter(|(_, e)| matches!(e, Element::Rebar(r) if r.host == Some(guid) && r.layer == layer))
        .map(|(id, _)| element_json(&s.model, *id))
        .collect()
}

/// What a check found: its notes, what it couldn't check being apart (`not_checked`).
fn findings(r: &Value) -> Value {
    r["notes"].clone()
}

fn near(a: &Value, b: f64) -> bool {
    a.as_f64().is_some_and(|x| (x - b).abs() < 1e-6)
}

#[test]
fn a_beam_is_armed_with_bars_below_bars_above_and_stirrups_spread_to_their_spacing() {
    let mut s = Session::new();
    let host = beam(&mut s);
    let r = run(
        &mut s,
        "reinforce",
        json!({
            "host": host, "cover": 25,
            "bottom": {"count": 3, "diameter": 16}, "top": {"count": 2, "diameter": 12.5},
            "stirrup": {"diameter": 5, "spacing": 150}, "grade_stirrup": "CA-60"
        }),
    );
    // 3 + 2 bars and stirrups from 27.5 to 5972.5 mm, no further apart than 150: 40 gaps of 148.625, 41 stirrups.
    assert_eq!(ids(&r).len(), 46);
    assert_eq!((r["count"].as_u64(), r["removed"].as_u64()), (Some(46), Some(0)));
    let (bottom, top, stirrups) = (on(&s, host, "bottom"), on(&s, host, "top"), on(&s, host, "stirrup"));
    assert_eq!((bottom.len(), top.len(), stirrups.len()), (3, 2, 41));

    // Bottom bars: 25 mm cover, 5 mm stirrup and half a bar in from the bottom face and the sides, 25 mm short of each end.
    let mut ys: Vec<f64> = bottom.iter().map(|b| b["path"][0][1].as_f64().unwrap()).collect();
    ys.sort_by(f64::total_cmp);
    assert_eq!(ys, [-62.0, 0.0, 62.0]);
    for b in &bottom {
        assert!(near(&b["path"][0][0], 25.0) && near(&b["path"][1][0], 5975.0) && near(&b["path"][0][2], -462.0), "{b}");
        assert_eq!((b["diameter"].as_f64(), b["grade"].as_str(), b["length"].as_f64()), (Some(16.0), Some("CA-50"), Some(5950.0)));
    }
    let mut ys: Vec<f64> = top.iter().map(|b| b["path"][0][1].as_f64().unwrap()).collect();
    ys.sort_by(f64::total_cmp);
    assert_eq!(ys, [-63.75, 63.75]);
    assert!(top.iter().all(|b| near(&b["path"][0][2], -36.25)), "{top:?}");

    // A stirrup is a closed loop of 1180 mm in the section, 25 mm of cover round it, of the grade told for stirrups.
    let first = stirrups.iter().min_by(|a, b| a["path"][0][0].as_f64().unwrap().total_cmp(&b["path"][0][0].as_f64().unwrap())).unwrap();
    assert!(near(&first["path"][0][0], 27.5), "{first}");
    assert_eq!(
        (first["length"].as_f64(), first["grade"].as_str(), first["path"].as_array().map(Vec::len)),
        (Some(1180.0), Some("CA-60"), Some(5))
    );
    let zs: Vec<f64> = first["path"].as_array().unwrap().iter().map(|p| p[2].as_f64().unwrap()).collect();
    assert!(zs.iter().all(|z| near(&json!(*z), -472.5) || near(&json!(*z), -27.5)), "{zs:?}");
    let last = stirrups.iter().map(|b| b["path"][0][0].as_f64().unwrap()).fold(0.0, f64::max);
    assert!((last - 5972.5).abs() < 1e-6);
}

#[test]
fn stirrups_get_closer_near_the_ends_and_skin_bars_fill_the_web() {
    let mut s = Session::new();
    let host = beam(&mut s);
    run(
        &mut s,
        "reinforce",
        json!({
            "host": host, "cover": 25, "bottom": {"count": 3, "diameter": 16}, "top": {"count": 2, "diameter": 12.5},
            "stirrup": {"diameter": 5, "spacing": 150, "ends": {"length": 600, "spacing": 100}},
            "skin": {"diameter": 8, "spacing": 150}
        }),
    );
    // 600 mm each end at no more than 100 (7 each, the 600 mm point shared with the middle), 4745 mm between at no more than 150.
    assert_eq!(on(&s, host, "stirrup").len(), 7 + 31 + 7);
    // The web between the bars' centres, 425.75 mm, in three gaps: two rows a side.
    let skin = on(&s, host, "skin");
    assert_eq!(skin.len(), 4);
    assert!(skin.iter().all(|b| near(&b["path"][0][1], 66.0) || near(&b["path"][0][1], -66.0)), "{skin:?}");
}

#[test]
fn a_hook_adds_its_tails_to_a_stirrup_and_an_anchor_runs_a_bar_past_the_end() {
    let mut s = Session::new();
    let host = beam(&mut s);
    run(
        &mut s,
        "reinforce",
        json!({
            "host": host, "cover": 25, "bottom": {"count": 2, "diameter": 16},
            "stirrup": {"diameter": 5, "spacing": 200, "hook": 50}, "anchor": {"start": 0, "end": 300}
        }),
    );
    let bottom = on(&s, host, "bottom");
    // Flush with the start face, 300 mm past the end face.
    assert!(bottom.iter().all(|b| near(&b["path"][0][0], 0.0) && near(&b["path"][1][0], 6300.0)), "{bottom:?}");
    // A loop and a tail of 50 mm at each end: 7 points, 1180 + 100 mm of bar.
    let st = on(&s, host, "stirrup");
    assert!(st.iter().all(|b| b["path"].as_array().map(Vec::len) == Some(7) && near(&b["length"], 1280.0)), "{:?}", st.first());
}

#[test]
fn the_cover_comes_from_the_hosts_own_parameter_when_none_is_given() {
    let mut s = Session::new();
    let host = beam(&mut s);
    let e = fails(&mut s, "reinforce", json!({"host": host, "bottom": {"count": 2, "diameter": 16}}));
    assert!(e.contains("cover"), "{e}");
    run(&mut s, "parameter", json!({"name": "Cobrimento", "kind": "length", "categories": ["beam"]}));
    run(&mut s, "modify", json!({"id": host, "params": {"Cobrimento": 30}}));
    run(&mut s, "reinforce", json!({"host": host, "bottom": {"count": 2, "diameter": 16}}));
    let bars = on(&s, host, "bottom");
    // 30 cover and half a bar: 250 - 30 - 8 = 212 down from the centre line; 30 short of each end.
    assert!(bars.iter().all(|b| near(&b["path"][0][2], -462.0) && near(&b["path"][0][0], 30.0)), "{bars:?}");
    // A face of its own wins: 40 at the bottom face.
    run(&mut s, "reinforce", json!({"host": host, "cover": {"bottom": 40}, "bottom": {"count": 2, "diameter": 16}}));
    assert!(on(&s, host, "bottom").iter().all(|b| near(&b["path"][0][2], -452.0)));
}

#[test]
fn reinforcing_again_replaces_its_bars_and_leaves_the_ones_drawn_by_hand() {
    let mut s = Session::new();
    let host = beam(&mut s);
    let hand = ids(&run(&mut s, "rebar", json!({"points": [[50, 0, -400], [5950, 0, -400]], "diameter": 20, "host": host})))[0];
    let spec = json!({"host": host, "cover": 25, "bottom": {"count": 3, "diameter": 16}, "stirrup": {"diameter": 5, "spacing": 150}});
    let first = run(&mut s, "reinforce", spec.clone());
    let again = run(&mut s, "reinforce", spec);
    assert_eq!((ids(&again).len(), again["removed"].as_u64()), (44, Some(44)));
    assert!(ids(&first).iter().all(|id| s.model.elements.get(*id).is_none()));
    assert!(s.model.elements.get(hand).is_some());
    let bars = s.model.elements.values().filter(|e| matches!(e, Element::Rebar(_))).count();
    assert_eq!(bars, 1 + 44);
    // Undo puts back the bars it replaced.
    run(&mut s, "undo", json!({}));
    assert_eq!(s.model.elements.values().filter(|e| matches!(e, Element::Rebar(_))).count(), 1 + 44);
    // They go with their host.
    run(&mut s, "delete", json!({"ids": [host]}));
    assert_eq!(s.model.elements.values().filter(|e| matches!(e, Element::Rebar(_))).count(), 0);
}

#[test]
fn reinforcing_again_replaces_a_pinned_bar_and_its_pin_goes_with_it() {
    let mut s = Session::new();
    let host = beam(&mut s);
    let spec = json!({"host": host, "cover": 25, "bottom": {"count": 3, "diameter": 16}, "stirrup": {"diameter": 5, "spacing": 150}});
    let first = ids(&run(&mut s, "reinforce", spec.clone()));
    run(&mut s, "pin", json!({"ids": [first[0]]}));
    // The bars a rule made are the rule's: armed again, the pinned one is replaced as the rest, and no pin is left naming it.
    let again = run(&mut s, "reinforce", spec);
    assert_eq!(again["removed"].as_u64(), Some(44));
    assert!(s.model.elements.get(first[0]).is_none(), "the pinned bar is replaced as the others");
    assert!(s.model.pinned.is_empty(), "its pin goes with it");
    s.model.check().unwrap();
    // Undo puts it back, pinned.
    run(&mut s, "undo", json!({}));
    assert!(s.model.is_pinned(first[0]));
}

#[test]
fn a_beam_that_cannot_hold_what_it_is_told_is_refused_and_says_what_to_change() {
    let mut s = Session::new();
    let host = beam(&mut s);
    let base = json!({"host": host, "cover": 25});
    let with = |extra: Value| -> Value {
        let mut v = base.clone();
        v.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        v
    };
    for (extra, says) in [
        // Six 25 mm bars in 200 mm touch: 0 mm between them, where a bar's own thickness is the least.
        (json!({"bottom": {"count": 6, "diameter": 25}}), "clearance"),
        (json!({"bottom": {"count": 3, "diameter": 16}, "clearance": 60}), "clearance"),
        // Cover and stirrup leave no room.
        (json!({"cover": 100, "bottom": {"count": 1, "diameter": 16}}), "narrow"),
        // Nothing to make.
        (json!({}), "nothing"),
        // Top and bottom bars 24 mm apart centre to centre meet.
        (
            json!({"cover": {"top": 230, "bottom": 230, "sides": 25}, "top": {"count": 2, "diameter": 16}, "bottom": {"count": 2, "diameter": 16}}),
            "meet",
        ),
        // Not a parameter of a beam, and not a parameter of anything.
        (json!({"mesh": {"x": {"diameter": 10, "spacing": 200}}}), "mesh"),
        (json!({"bottom": {"count": 2, "diameter": 16}, "colour": "red"}), "colour"),
        // Counts, diameters and spacings out of range.
        (json!({"bottom": {"count": 0, "diameter": 16}}), "count"),
        (json!({"bottom": {"count": 2, "diameter": 1}}), "diameter"),
        (json!({"bottom": {"count": 2, "diameter": 200}}), "diameter"),
        (json!({"stirrup": {"diameter": 5, "spacing": 0}}), "spacing"),
        (json!({"stirrup": {"diameter": 5, "spacing": 3}}), "spacing"),
        (json!({"stirrup": {"diameter": 5, "spacing": 1e-9}}), "spacing"),
        (json!({"stirrup": {"diameter": 5, "spacing": 150, "ends": {"length": -1, "spacing": 100}}}), "ends"),
        (json!({"stirrup": {"diameter": 5, "spacing": 150, "hook": -3}}), "hook"),
        (json!({"cover": -5, "bottom": {"count": 2, "diameter": 16}}), "cover"),
        (json!({"cover": 1e300, "bottom": {"count": 2, "diameter": 16}}), "cover"),
        (json!({"cover": "thick", "bottom": {"count": 2, "diameter": 16}}), "cover"),
        (json!({"bottom": {"count": 2, "diameter": 16}, "grade": ""}), "grade"),
        // So many stirrups the command would make more bars than it may.
        (json!({"stirrup": {"diameter": 5, "spacing": 5.5}}), "1000"),
    ] {
        let e = fails(&mut s, "reinforce", with(extra.clone()));
        assert!(e.contains(says), "{extra}: {e}");
    }
    for (p, says) in [
        (json!({"cover": 25, "bottom": {"count": 2, "diameter": 16}}), "host"),
        (json!({"host": 999999, "cover": 25, "bottom": {"count": 2, "diameter": 16}}), "no element"),
        (json!({"host": "x", "cover": 25, "bottom": {"count": 2, "diameter": 16}}), "host"),
    ] {
        let e = fails(&mut s, "reinforce", p.clone());
        assert!(e.contains(says), "{p}: {e}");
    }
}

/// A structural column 300 x 300 and 3 m tall at 1 m east, 2 m north, on the ground level.
fn column(s: &mut Session, angle: f64) -> u64 {
    run(s, "structural_column", json!({"at": [1000, 2000], "type": "Concrete 300 x 300", "height": 3000, "angle": angle}))["id"]
        .as_u64()
        .unwrap()
}

fn xy(b: &Value, i: usize) -> (f64, f64, f64) {
    let p = &b["path"][i];
    (p[0].as_f64().unwrap(), p[1].as_f64().unwrap(), p[2].as_f64().unwrap())
}

#[test]
fn a_column_gets_bars_on_every_face_stirrups_up_its_height_and_ties_across() {
    let mut s = Session::new();
    let host = column(&mut s, 0.0);
    let r = run(
        &mut s,
        "reinforce",
        json!({"host": host, "cover": 25, "bars": {"diameter": 16, "x": 3, "y": 3}, "stirrup": {"diameter": 5, "spacing": 150}, "ties": {"diameter": 6.3}}),
    );
    // Eight bars (a corner at each, a bar in the middle of each face), 21 stirrups from 27.5 to 2972.5 mm, a tie across the
    // section both ways at each of them.
    let (bars, stirrups, ties) = (on(&s, host, "bars"), on(&s, host, "stirrup"), on(&s, host, "tie"));
    assert_eq!((bars.len(), stirrups.len(), ties.len(), ids(&r).len()), (8, 21, 42, 71));
    // 25 cover, 5 stirrup, half a bar: bars sit 112 mm from the middle; they run from 25 to 2975 up the column.
    let mut at: Vec<(f64, f64)> = bars.iter().map(|b| (xy(b, 0).0, xy(b, 0).1)).collect();
    at.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let want = [
        (888.0, 1888.0),
        (888.0, 2000.0),
        (888.0, 2112.0),
        (1000.0, 1888.0),
        (1000.0, 2112.0),
        (1112.0, 1888.0),
        (1112.0, 2000.0),
        (1112.0, 2112.0),
    ];
    assert_eq!(at, want);
    assert!(bars.iter().all(|b| near(&json!(xy(b, 0).2), 25.0) && near(&json!(xy(b, 1).2), 2975.0)), "{bars:?}");
    assert!(near(&stirrups[0]["length"], 980.0), "{}", stirrups[0]);
    // A tie runs from the outer face of one bar to the outer face of the one across.
    assert!(ties.iter().all(|b| near(&b["length"], 240.0) && b["path"].as_array().map(Vec::len) == Some(2)), "{ties:?}");
}

#[test]
fn a_column_turned_to_an_angle_has_its_bars_turned_with_it_and_anchors_run_past_its_ends() {
    let mut s = Session::new();
    let host = column(&mut s, 90.0);
    run(
        &mut s,
        "reinforce",
        json!({"host": host, "cover": {"top": 25, "bottom": 50, "sides": 25}, "bars": {"diameter": 16, "x": 2, "y": 3}, "anchor": {"below": 400, "above": 600}}),
    );
    // Width along north: four corners and one bar in the middle of each face along the depth, six bars.
    let bars = on(&s, host, "bars");
    assert_eq!(bars.len(), 6);
    // No stirrup, so 25 cover and half a bar: 117 mm from the middle; north-west of the middle is a corner too.
    let corner = bars.iter().find(|b| (xy(b, 0).0 - 883.0).abs() < 1e-6 && (xy(b, 0).1 - 2117.0).abs() < 1e-6);
    assert!(corner.is_some(), "{bars:?}");
    // 400 below the base, 600 above the top.
    assert!(bars.iter().all(|b| near(&json!(xy(b, 0).2), -400.0) && near(&json!(xy(b, 1).2), 3600.0)), "{bars:?}");
    // The cover at the base is the bottom's, 50, when the bars stop short of it.
    run(&mut s, "reinforce", json!({"host": host, "cover": {"top": 25, "bottom": 50, "sides": 25}, "bars": {"diameter": 16}}));
    let bars = on(&s, host, "bars");
    assert_eq!(bars.len(), 4);
    assert!(bars.iter().all(|b| near(&json!(xy(b, 0).2), 50.0) && near(&json!(xy(b, 1).2), 2975.0)), "{bars:?}");
}

#[test]
fn a_column_that_cannot_be_armed_as_asked_is_refused() {
    let mut s = Session::new();
    let host = column(&mut s, 0.0);
    let round = run(&mut s, "structural_column", json!({"at": [5000, 0], "type": "Concrete Round 400"}))["id"].as_u64().unwrap();
    let base = json!({"host": host, "cover": 25});
    let with = |extra: Value| -> Value {
        let mut v = base.clone();
        v.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        v
    };
    for (extra, says) in [
        (json!({"bars": {"diameter": 16, "x": 1}}), "bars"),
        (json!({"bars": {"diameter": 16, "x": 2000}}), "bars"),
        (json!({"bars": {"diameter": 16, "x": 9, "y": 9}}), "clearance"),
        (json!({"bars": {"diameter": 16}, "ties": {"diameter": 6.3}}), "tie"),
        (json!({"bars": {"diameter": 16}, "mesh": {}}), "mesh"),
        (json!({"bars": {"diameter": 16}, "bottom": {"count": 2, "diameter": 16}}), "bottom"),
        (json!({"stirrup": {"diameter": 5, "spacing": 150}, "anchor": {"below": -5}}), "anchor"),
        (json!({"cover": 200, "bars": {"diameter": 16}}), "narrow"),
        (json!({}), "nothing"),
    ] {
        let e = fails(&mut s, "reinforce", with(extra.clone()));
        assert!(e.contains(says), "{extra}: {e}");
    }
    let e = fails(&mut s, "reinforce", json!({"host": round, "cover": 25, "bars": {"diameter": 16}}));
    assert!(e.contains("round"), "{e}");
}

/// A footing 1200 x 1200 and 400 thick with its top at the level, at 3 m east, 3 m north.
fn footing(s: &mut Session) -> u64 {
    run(s, "footing", json!({"at": [3000, 3000], "type": "Footing 1200 x 1200"}))["id"].as_u64().unwrap()
}

#[test]
fn a_footing_gets_two_layers_of_mesh_with_their_ends_turned_up() {
    let mut s = Session::new();
    let host = footing(&mut s);
    let r = run(
        &mut s,
        "reinforce",
        json!({"host": host, "cover": 50, "mesh": {"x": {"diameter": 10, "spacing": 150}, "y": {"diameter": 10, "spacing": 150}, "hook": 100}}),
    );
    // 1090 mm between the outer bars' centres at no more than 150: eight gaps, nine bars each way.
    let (mx, my) = (on(&s, host, "mesh x"), on(&s, host, "mesh y"));
    assert_eq!((mx.len(), my.len(), ids(&r).len()), (9, 9, 18));
    // The x bars lie on the cover and run 50 short of each end, 1100 mm, with a leg of 100 turned up at both: 1300 mm.
    let mut ys: Vec<f64> = mx.iter().map(|b| xy(b, 1).1).collect();
    ys.sort_by(f64::total_cmp);
    assert!((ys[0] - (3000.0 - 545.0)).abs() < 1e-6 && (ys[8] - (3000.0 + 545.0)).abs() < 1e-6, "{ys:?}");
    for b in &mx {
        // The footing's bottom is at z -400; a 10 mm bar on 50 of cover is centred 55 above it, the second layer 65.
        assert!(near(&b["length"], 1300.0) && b["path"].as_array().map(Vec::len) == Some(4), "{b}");
        assert!(near(&json!(xy(b, 1).2), -345.0) && near(&json!(xy(b, 0).2), -245.0), "{b}");
        assert!((xy(b, 1).0 - 2450.0).abs() < 1e-6 && (xy(b, 2).0 - 3550.0).abs() < 1e-6, "{b}");
    }
    assert!(my.iter().all(|b| near(&json!(xy(b, 1).2), -335.0)), "{my:?}");
}

#[test]
fn a_footing_refuses_a_mesh_that_does_not_fit_its_depth() {
    let mut s = Session::new();
    let host = footing(&mut s);
    let m = json!({"x": {"diameter": 10, "spacing": 150}});
    for (extra, says) in [
        (json!({"mesh": {"x": {"diameter": 10, "spacing": 150}, "hook": 400}}), "hook"),
        (json!({"cover": 200, "mesh": m.clone()}), "thickness"),
        (json!({"mesh": {}}), "nothing"),
        (json!({"mesh": {"z": {"diameter": 10, "spacing": 150}}}), "z"),
        (json!({"bottom": {"count": 2, "diameter": 10}}), "bottom"),
        (json!({"mesh": {"x": {"diameter": 10, "spacing": 10}}}), "spacing"),
    ] {
        let mut p = json!({"host": host, "cover": 50});
        p.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        let e = fails(&mut s, "reinforce", p);
        assert!(e.contains(says), "{extra}: {e}");
    }
}

/// A floor 4 m by 3 m, 200 thick, its top at the level.
fn slab(s: &mut Session, extra: Value) -> u64 {
    let mut p = json!({"boundary": [[0, 0], [4000, 0], [4000, 3000], [0, 3000]]});
    p.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
    run(s, "floor", p)["id"].as_u64().unwrap()
}

#[test]
fn a_floor_gets_a_mesh_at_the_bottom_and_one_at_the_top() {
    let mut s = Session::new();
    let host = slab(&mut s, json!({}));
    let r = run(
        &mut s,
        "reinforce",
        json!({
            "host": host, "cover": 20,
            "bottom": {"x": {"diameter": 8, "spacing": 150}, "y": {"diameter": 8, "spacing": 200}},
            "top": {"x": {"diameter": 6.3, "spacing": 200}}
        }),
    );
    let (bx, by, tx) = (on(&s, host, "bottom x"), on(&s, host, "bottom y"), on(&s, host, "top x"));
    // 2952 mm of room across the 3 m at no more than 150: 20 gaps, 21 bars; 3952 along the 4 m at 200: 21; the top x bars at 200
    // across 2955.7: 15 gaps, 16 bars.
    assert_eq!((bx.len(), by.len(), tx.len(), ids(&r).len()), (21, 21, 16, 58));
    // The x bars run 20 in from each edge: 3960. The bottom is at z -200: 20 cover and half a bar up, then the y layer on them.
    assert!(bx.iter().all(|b| near(&b["length"], 3960.0) && near(&json!(xy(b, 0).2), -176.0)), "{bx:?}");
    assert!(by.iter().all(|b| near(&b["length"], 2960.0) && near(&json!(xy(b, 0).2), -168.0)), "{by:?}");
    // The top mesh hangs from the top face, 20 cover and half a bar down.
    assert!(tx.iter().all(|b| near(&json!(xy(b, 0).2), -23.15)), "{tx:?}");
}

#[test]
fn a_floors_bars_stop_at_its_outline_and_round_its_openings() {
    let mut s = Session::new();
    // An L: 4 m wide below 1.4 m, 1.5 m wide above it, up to 3 m.
    let host = slab(&mut s, json!({"boundary": [[0, 0], [4000, 0], [4000, 1400], [1500, 1400], [1500, 3000], [0, 3000]]}));
    run(
        &mut s,
        "reinforce",
        json!({"host": host, "cover": 20, "bottom": {"x": {"diameter": 8, "spacing": 150}, "y": {"diameter": 8, "spacing": 200}}}),
    );
    let (bx, by) = (on(&s, host, "bottom x"), on(&s, host, "bottom y"));
    // Bars across y at 24 + 147.6 k: ten below 1400 run the whole 4 m (3960), eleven above run 1500 less the covers (1460).
    assert_eq!(
        (bx.iter().filter(|b| near(&b["length"], 3960.0)).count(), bx.iter().filter(|b| near(&b["length"], 1460.0)).count()),
        (10, 11)
    );
    // Bars along y at 24 + 197.6 k: eight in the tall arm (2960), thirteen in the low one, 1400 less the covers (1360).
    assert_eq!(
        (by.iter().filter(|b| near(&b["length"], 2960.0)).count(), by.iter().filter(|b| near(&b["length"], 1360.0)).count()),
        (8, 13)
    );

    // A hole is gone round: the bars it crosses are in two pieces, each a cover short of it.
    let host = slab(&mut s, json!({"openings": [[[1000, 1000], [2000, 1000], [2000, 2000], [1000, 2000]]]}));
    run(&mut s, "reinforce", json!({"host": host, "cover": 20, "bottom": {"x": {"diameter": 8, "spacing": 150}}}));
    let bx = on(&s, host, "bottom x");
    // y = 24 + 147.6 k is inside the hole for k = 7 to 13: seven bars of two pieces, 14 of 3960 less nothing: 14 whole, 7 * 2.
    assert_eq!(bx.len(), 14 + 14);
    assert_eq!(bx.iter().filter(|b| near(&b["length"], 960.0)).count(), 7);
    assert_eq!(bx.iter().filter(|b| near(&b["length"], 1960.0)).count(), 7);
}

#[test]
fn a_floor_that_cannot_be_armed_is_refused() {
    let mut s = Session::new();
    let host = slab(&mut s, json!({}));
    let bottom = json!({"x": {"diameter": 8, "spacing": 150}});
    for (extra, says) in [
        // 90 of cover at both faces in 200 of slab: the meshes meet.
        (json!({"cover": 90, "bottom": bottom.clone(), "top": bottom.clone()}), "meet"),
        (json!({"bottom": {}}), "nothing"),
        (json!({"stirrup": {"diameter": 5, "spacing": 150}, "bottom": bottom.clone()}), "stirrup"),
    ] {
        let mut p = json!({"host": host, "cover": 20});
        p.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        let e = fails(&mut s, "reinforce", p);
        assert!(e.contains(says), "{extra}: {e}");
    }
}

#[test]
fn a_floor_too_big_for_one_command_is_refused_not_cut_short() {
    let mut s = Session::new();
    let host = slab(&mut s, json!({"boundary": [[0, 0], [40000, 0], [40000, 30000], [0, 30000]]}));
    let e = fails(&mut s, "reinforce", json!({"host": host, "cover": 20, "bottom": {"x": {"diameter": 8, "spacing": 28}}}));
    assert!(e.contains("1000"), "{e}");
}

#[test]
fn hostile_parameters_for_every_kind_of_host_are_refused_or_made_never_a_crash() {
    let mut s = Session::new();
    s.model_mut().types.footing.insert(
        "Round 1000".into(),
        crate::model::ColumnType {
            width: 1000.0,
            depth: 1000.0,
            round: true,
            profile: None,
            material: String::new(),
            ..Default::default()
        },
    );
    let round_column =
        run(&mut s, "structural_column", json!({"at": [9000, 0], "type": "Concrete Round 400", "height": 3000}))["id"].as_u64().unwrap();
    let round_footing = run(&mut s, "footing", json!({"at": [9000, 5000], "type": "Round 1000"}))["id"].as_u64().unwrap();
    let sloped = slab(&mut s, json!({"slope": 7, "arrow": [[0, 0], [4000, 3000]]}));
    let hosts = [beam(&mut s), column(&mut s, 33.0), footing(&mut s), slab(&mut s, json!({})), round_column, round_footing, sloped];
    let row = |k: Value, d: Value| json!({"count": k, "diameter": d});
    let pitch = |d: Value, sp: Value| json!({"diameter": d, "spacing": sp});
    let mut hostile = Vec::new();
    for n in [json!(0), json!(-1), json!(1e300), json!(5e-324), json!(2.5), json!("x"), json!(null), json!([]), json!({}), json!(1e9)] {
        hostile.push(json!({"cover": n.clone(), "bottom": row(json!(2), json!(16)), "bars": {"diameter": 16}}));
        hostile.push(json!({"cover": 25, "bottom": row(n.clone(), json!(16)), "top": row(json!(2), n.clone())}));
        hostile.push(
            json!({"cover": 25, "stirrup": pitch(json!(5), n.clone()), "bars": {"diameter": n.clone(), "x": n.clone(), "y": n.clone()}}),
        );
        hostile
            .push(json!({"cover": 25, "mesh": {"x": pitch(n.clone(), json!(150)), "y": pitch(json!(10), n.clone()), "hook": n.clone()}}));
        hostile.push(json!({"cover": 25, "bottom": {"x": pitch(n.clone(), n.clone()), "y": pitch(json!(8), json!(100))}, "top": {"y": pitch(json!(8), n.clone())}}));
        hostile.push(json!({"cover": {"top": n.clone(), "bottom": n.clone(), "sides": n.clone()}, "stirrup": pitch(json!(5), json!(150)), "bars": {"diameter": 16}}));
        hostile.push(json!({"cover": 25, "stirrup": {"diameter": 5, "spacing": 150, "ends": {"length": n.clone(), "spacing": n.clone()}, "hook": n.clone()}, "ties": {"diameter": n.clone()}}));
        hostile.push(json!({"cover": 25, "bottom": row(json!(2), json!(16)), "top": {"count": 2, "diameter": 16, "hook": {"start": n.clone()}}, "bars": {"diameter": 16, "hook": {"below": n.clone(), "above": n.clone()}}}));
        hostile.push(
            json!({"cover": 25, "bottom": {"count": 2, "diameter": 16, "hook": n.clone()}, "bars": {"diameter": 16, "hook": n.clone()}}),
        );
        hostile.push(
            json!({"cover": 25, "bars": {"diameter": 16, "count": n.clone(), "hook": n.clone()}, "stirrup": pitch(json!(5), json!(150)), "ties": {"diameter": 5, "hook": n.clone()}}),
        );
        hostile.push(
            json!({"cover": 25, "bottom": {"x": pitch(json!(8), json!(150)), "hook": n.clone()}, "top": {"y": pitch(json!(8), json!(150)), "hook": n.clone()}}),
        );
        hostile.push(json!({"cover": 25, "bottom": {"count": 4, "diameter": 16, "bent": {"count": n.clone(), "angle": n.clone(), "top": n.clone()}}, "bars": {"diameter": 16, "x": 3, "y": 3, "jog": {"by": n.clone(), "from_top": n.clone(), "slope": n.clone()}}, "stirrup": pitch(json!(5), json!(150))}));
        hostile.push(json!({"cover": 25, "bottom": row(json!(2), json!(16)), "bars": {"diameter": 16}, "check": n.clone(), "aggressiveness": n.clone(), "fck": n.clone()}));
        hostile.push(json!({"cover": 25, "bottom": row(json!(2), json!(16)), "bars": {"diameter": 16}, "check": "EN 1992-1-1", "exposure": n.clone(), "fyk": n.clone(), "fck": n.clone()}));
        hostile.push(json!({"cover": 25, "bars": {"diameter": 16}, "anchor": {"start": n.clone(), "end": n.clone(), "below": n.clone(), "above": n.clone()}, "skin": pitch(json!(8), n.clone()), "clearance": n}));
    }
    for host in hosts {
        for p in &hostile {
            let mut p = p.clone();
            if let Some(o) = p.as_object_mut() {
                o.insert("host".into(), json!(host));
            }
            let before = s.model.clone();
            match s.execute("reinforce", &p) {
                Ok(_) => assert!(s.model.check().is_ok(), "{p}"),
                Err(e) => {
                    assert!(!e.contains("internal error"), "{p}: {e}");
                    assert_eq!(*s.model, *before, "{p}");
                }
            }
        }
    }
}

#[test]
fn several_hosts_are_armed_by_one_command_or_none_is() {
    let mut s = Session::new();
    let a = beam(&mut s);
    let b = ids(&run(&mut s, "beam", json!({"points": [[0, 1000], [4000, 1000]]})))[0];
    let spec = json!({"hosts": [a, b], "cover": 25, "bottom": {"count": 2, "diameter": 16}, "stirrup": {"diameter": 5, "spacing": 150}});
    let r = run(&mut s, "reinforce", spec.clone());
    // 6 m: 2 bars and 41 stirrups; 4 m: 2 and 28.
    assert_eq!((ids(&r).len(), r["hosts"].as_u64(), r["removed"].as_u64()), (73, Some(2), Some(0)));
    assert_eq!((on(&s, a, "stirrup").len(), on(&s, b, "stirrup").len(), on(&s, b, "bottom").len()), (41, 28, 2));
    // Again: each host's bars are replaced, and a host given twice is armed once.
    let mut again = spec.clone();
    again["hosts"] = json!([a, b, a]);
    let r = run(&mut s, "reinforce", again);
    assert_eq!((ids(&r).len(), r["removed"].as_u64()), (73, Some(73)));
    // A beam that cannot take it refuses the lot, and says which: four 16 mm bars do not go in 150 mm.
    let narrow = ids(&run(&mut s, "beam", json!({"points": [[0, 3000], [4000, 3000]], "type": "Beam 150 x 400"})))[0];
    let mut four = spec;
    four["hosts"] = json!([a, narrow]);
    four["bottom"] = json!({"count": 4, "diameter": 16});
    let e = fails(&mut s, "reinforce", four);
    assert!(e.contains(&narrow.to_string()) && e.contains("beam") && e.contains("clearance"), "{e}");
    assert_eq!(on(&s, a, "bottom").len(), 2, "the first host keeps its bars");
}

#[test]
fn hosts_and_host_are_one_or_the_other_and_a_list_has_a_size() {
    let mut s = Session::new();
    let a = beam(&mut s);
    let one = json!({"cover": 25, "bottom": {"count": 2, "diameter": 16}});
    let with = |k: &str, v: Value| -> Value {
        let mut p = one.clone();
        p[k] = v;
        p
    };
    for (p, says) in [
        (with("hosts", json!([])), "hosts"),
        (with("hosts", json!("x")), "hosts"),
        (with("hosts", json!([999999])), "no element"),
        (with("hosts", json!(vec![a; 1001])), "hosts"),
    ] {
        let e = fails(&mut s, "reinforce", p.clone());
        assert!(e.contains(says), "{p}: {e}");
    }
    let mut both = with("hosts", json!([a]));
    both["host"] = json!(a);
    assert!(fails(&mut s, "reinforce", both).contains("not both"));
    // A list of one is armed as `host` arms it.
    assert_eq!(ids(&run(&mut s, "reinforce", with("hosts", json!([a])))).len(), 2);
}

#[test]
fn more_bars_than_a_command_may_make_across_its_hosts_are_refused() {
    let mut s = Session::new();
    // Each floor takes 965 bars, a little under what one host may have; twenty-one are past what a command makes.
    let floors: Vec<u64> = (0..21)
        .map(|_| run(&mut s, "floor", json!({"boundary": [[0, 0], [27000, 0], [27000, 1000], [0, 1000]]}))["id"].as_u64().unwrap())
        .collect();
    let e = fails(&mut s, "reinforce", json!({"hosts": floors, "cover": 20, "bottom": {"y": {"diameter": 8, "spacing": 28}}}));
    assert!(e.contains("20000"), "{e}");
}

#[test]
fn a_beams_bars_end_in_hooks_up_at_the_bottom_and_down_at_the_top() {
    let mut s = Session::new();
    let host = beam(&mut s);
    run(
        &mut s,
        "reinforce",
        json!({
            "host": host, "cover": 25, "stirrup": {"diameter": 5, "spacing": 150},
            "bottom": {"count": 2, "diameter": 16, "hook": 200}, "top": {"count": 2, "diameter": 12.5, "hook": {"start": 100}}
        }),
    );
    // Bottom bars: a leg of 200 turned up at each end, from 462 below the top of the beam to 262: 5950 + 400.
    for b in on(&s, host, "bottom") {
        assert_eq!(b["path"].as_array().map(Vec::len), Some(4), "{b}");
        assert!(near(&b["length"], 6350.0), "{b}");
        assert!((xy(&b, 0).2 + 262.0).abs() < 1e-6 && (xy(&b, 1).2 + 462.0).abs() < 1e-6 && (xy(&b, 3).2 + 262.0).abs() < 1e-6, "{b}");
        assert!((xy(&b, 0).0 - 25.0).abs() < 1e-6 && (xy(&b, 3).0 - 5975.0).abs() < 1e-6, "{b}");
    }
    // Top bars: a leg of 100 turned down at the start only.
    for b in on(&s, host, "top") {
        assert_eq!(b["path"].as_array().map(Vec::len), Some(3), "{b}");
        assert!(near(&b["length"], 6050.0), "{b}");
        assert!((xy(&b, 0).2 + 136.25).abs() < 1e-6 && (xy(&b, 1).2 + 36.25).abs() < 1e-6, "{b}");
    }
    // A hook that does not go inside the stirrup, or is not a length, is refused.
    for (hook, says) in
        [(json!(500), "hook"), (json!(-5), "hook"), (json!({"start": 1e300}), "hook"), (json!("x"), "hook"), (json!({"middle": 5}), "hook")]
    {
        let e = fails(
            &mut s,
            "reinforce",
            json!({"host": host, "cover": 25, "stirrup": {"diameter": 5, "spacing": 150}, "bottom": {"count": 2, "diameter": 16, "hook": hook}}),
        );
        assert!(e.contains(says), "{e}");
    }
}

#[test]
fn a_columns_bars_end_in_hooks_turned_into_the_section() {
    let mut s = Session::new();
    let host = column(&mut s, 0.0);
    run(
        &mut s,
        "reinforce",
        json!({"host": host, "cover": 25, "stirrup": {"diameter": 5, "spacing": 150}, "bars": {"diameter": 16, "x": 3, "y": 3, "hook": {"below": 150}}}),
    );
    let bars = on(&s, host, "bars");
    assert_eq!(bars.len(), 8);
    // Every bar has its leg at the foot, toward the middle of the section, and none at the top.
    assert!(bars.iter().all(|b| b["path"].as_array().map(Vec::len) == Some(3) && near(&b["length"], 2950.0 + 150.0)), "{bars:?}");
    // The corner at 888, 2112: its leg runs south from y 2112 to 1962 at the foot.
    let corner = bars.iter().find(|b| (xy(b, 1).0 - 888.0).abs() < 1e-6 && (xy(b, 1).1 - 2112.0).abs() < 1e-6).expect("corner");
    assert!(
        (xy(corner, 0).1 - 1962.0).abs() < 1e-6 && (xy(corner, 0).0 - 888.0).abs() < 1e-6 && (xy(corner, 0).2 - 25.0).abs() < 1e-6,
        "{corner}"
    );
    // The bar in the middle of a side runs across: 112 in from the west face it goes east.
    let side = bars.iter().find(|b| (xy(b, 1).0 - 888.0).abs() < 1e-6 && (xy(b, 1).1 - 2000.0).abs() < 1e-6).expect("side");
    assert!((xy(side, 0).0 - 1038.0).abs() < 1e-6, "{side}");
    // Past the middle of the section is no hook.
    let e = fails(
        &mut s,
        "reinforce",
        json!({"host": host, "cover": 25, "stirrup": {"diameter": 5, "spacing": 150}, "bars": {"diameter": 16, "hook": 300}}),
    );
    assert!(e.contains("hook"), "{e}");
    run(&mut s, "reinforce", json!({"host": host, "cover": 25, "bars": {"diameter": 16, "hook": {"above": 100}}}));
    assert!(on(&s, host, "bars").iter().all(|b| b["path"].as_array().map(Vec::len) == Some(3) && (xy(b, 2).2 - 2975.0).abs() < 1e-6));
}

use crate::render::{self, Drawing, Prim, View};

fn plan_view() -> View {
    View { angle: 0.0, scale: 0.1, cx: 3000.0, cy: 2000.0, width: 1400, height: 800 }
}

/// What a drawing draws of element `id`.
fn drawn(d: &Drawing, id: u64) -> Vec<&Prim> {
    d.prims.iter().zip(&d.owners).filter(|(_, o)| **o == Some(id)).map(|(p, _)| p).collect()
}

#[test]
fn a_plan_draws_the_bars_under_its_cut_plane_solid_the_ones_over_it_dashed_and_a_standing_bar_as_a_dot() {
    let mut s = Session::new();
    let slab = slab(&mut s, json!({}));
    run(&mut s, "reinforce", json!({"host": slab, "cover": 20, "bottom": {"x": {"diameter": 8, "spacing": 150}}}));
    // A beam over the cut plane, 1200 up, and a column the plane cuts.
    let over = ids(&run(&mut s, "beam", json!({"points": [[0, 5000], [6000, 5000]], "offset": 2800})))[0];
    run(
        &mut s,
        "reinforce",
        json!({"host": over, "cover": 25, "bottom": {"count": 2, "diameter": 16}, "stirrup": {"diameter": 5, "spacing": 150}}),
    );
    let col =
        run(&mut s, "structural_column", json!({"at": [8000, 1000], "type": "Concrete 300 x 300", "height": 3000}))["id"].as_u64().unwrap();
    run(
        &mut s,
        "reinforce",
        json!({"host": col, "cover": 25, "bars": {"diameter": 16, "x": 3, "y": 3}, "stirrup": {"diameter": 5, "spacing": 150}}),
    );
    let d = render::draw(&s.model, 100000, plan_view());
    let of_host = |host: u64, layer: &str| -> Vec<u64> { on(&s, host, layer).iter().map(|b| b["id"].as_u64().unwrap()).collect() };

    // Under the cut plane: a thin solid line along each bar.
    let low = of_host(slab, "bottom x");
    assert_eq!(low.len(), 21);
    for id in &low {
        let prims = drawn(&d, *id);
        assert!(
            matches!(prims.as_slice(), [Prim::Line { dash: None, closed: false, pts, .. }] if pts.len() == 2),
            "{id}: {} prims",
            prims.len()
        );
    }
    // Over it, and under the view range's top: dashed.
    for id in of_host(over, "bottom") {
        assert!(matches!(drawn(&d, id).as_slice(), [Prim::Line { dash: Some(_), .. }]), "{id}");
    }
    // Stirrups over it too, but those at one place are drawn once: along the beam they are 41 places, each a tick across it.
    let ticks: usize = of_host(over, "stirrup").iter().map(|id| drawn(&d, *id).len()).sum();
    assert_eq!(ticks, 41, "a stirrup is seen from above as a line across the beam");
    // A column's bars stand: a dot each, and its stirrups, all at one place, are one square.
    let dots: Vec<u64> = of_host(col, "bars");
    assert_eq!(dots.len(), 8);
    assert!(dots.iter().all(|id| matches!(drawn(&d, *id).as_slice(), [Prim::Fill { .. }])), "dots");
    let squares: usize = of_host(col, "stirrup").iter().map(|id| drawn(&d, *id).len()).sum();
    assert_eq!(squares, 1);
    // The plan above sees none of the bars under it, nor the ones of its own level's neighbours.
    let up = render::draw(&s.model, 100001, plan_view());
    assert!(low.iter().all(|id| drawn(&up, *id).is_empty()));
    // Hidden by category, they are gone.
    s.execute("graphics", &json!({"view": "Level 1", "hide": ["rebar"]})).unwrap();
    let d = render::draw(&s.model, 100000, plan_view());
    assert!(low.iter().all(|id| drawn(&d, *id).is_empty()));
}

fn presets(s: &Session) -> Value {
    s.model
        .reinforcement
        .iter()
        .map(|(n, p)| (n.clone(), json!({"kind": p.kind, "params": p.params})))
        .collect::<serde_json::Map<_, _>>()
        .into()
}

#[test]
fn a_preset_keeps_a_kind_of_hosts_parameters_and_arms_by_its_name() {
    let mut s = Session::new();
    let (a, b) = (beam(&mut s), ids(&run(&mut s, "beam", json!({"points": [[0, 1000], [4000, 1000]]})))[0]);
    let r = run(
        &mut s,
        "reinforcement_preset",
        json!({"name": "V 20 x 50", "kind": "beam", "params": {"cover": 25, "bottom": {"count": 3, "diameter": 16}, "stirrup": {"diameter": 5, "spacing": 150}}}),
    );
    assert_eq!(r["name"], json!("V 20 x 50"));
    assert_eq!(presets(&s)["V 20 x 50"]["kind"], json!("beam"));
    // Without a name, they are listed.
    assert_eq!(run(&mut s, "reinforcement_preset", json!({}))["presets"]["V 20 x 50"]["params"]["cover"], json!(25));
    // By its name: both beams armed alike.
    let r = run(&mut s, "reinforce", json!({"hosts": [a, b], "preset": "V 20 x 50"}));
    assert_eq!((ids(&r).len(), on(&s, a, "bottom").len(), on(&s, b, "stirrup").len()), (44 + 31, 3, 28));
    // What is given with it wins: stirrups every 100.
    run(&mut s, "reinforce", json!({"host": a, "preset": "V 20 x 50", "stirrup": {"diameter": 5, "spacing": 100}}));
    assert_eq!(on(&s, a, "stirrup").len(), 61);
    // It belongs to a kind of host, and a name it does not have is no preset.
    let column = column(&mut s, 0.0);
    let e = fails(&mut s, "reinforce", json!({"host": column, "preset": "V 20 x 50"}));
    assert!(e.contains("beam") && e.contains("column"), "{e}");
    let e = fails(&mut s, "reinforce", json!({"host": a, "preset": "nope"}));
    assert!(e.contains("nope"), "{e}");
    // The project keeps it, as an entry of its library with an id and a GUID of its own, and gives it again on opening.
    let path = std::env::temp_dir().join(format!("bimcraft-preset-{}.bimcraft", std::process::id()));
    run(&mut s, "save", json!({"path": path.to_str().unwrap()}));
    let mut t = Session::new();
    run(&mut t, "open", json!({"path": path.to_str().unwrap()}));
    assert_eq!(presets(&t), presets(&s));
    let _ = std::fs::remove_file(&path);
    assert!(s.model.library.entries().any(|(_, e)| e.name == "V 20 x 50" && e.kind == crate::library::Kind::ReinforcementPreset));
    // Renamed, and deleted.
    run(&mut s, "reinforcement_preset", json!({"name": "V 20 x 50", "rename": "Viga padrão"}));
    assert!(presets(&s).get("Viga padrão").is_some() && presets(&s).get("V 20 x 50").is_none());
    run(&mut s, "reinforce", json!({"host": a, "preset": "Viga padrão"}));
    run(&mut s, "reinforcement_preset", json!({"name": "Viga padrão", "delete": true}));
    assert!(presets(&s).as_object().is_some_and(serde_json::Map::is_empty));
}

#[test]
fn a_preset_that_is_not_one_of_a_kind_of_host_is_refused() {
    let mut s = Session::new();
    let ok = json!({"cover": 25, "bottom": {"count": 3, "diameter": 16}});
    for (p, says) in [
        (json!({"name": "A", "params": ok}), "kind"),
        (json!({"name": "A", "kind": "wall", "params": ok}), "kind"),
        (json!({"name": "A", "kind": "beam"}), "params"),
        (json!({"name": "A", "kind": "beam", "params": "x"}), "params"),
        (json!({"name": "A", "kind": "beam", "params": {"mesh": {}}}), "mesh"),
        (json!({"name": "A", "kind": "beam", "params": {"host": 100002}}), "host"),
        (json!({"name": "A", "kind": "beam", "params": {"preset": "B"}}), "preset"),
        (json!({"name": "  ", "kind": "beam", "params": ok}), ""),
        (json!({"name": "A", "kind": "beam", "params": ok, "colour": 1}), "colour"),
        (json!({"name": "x".repeat(100_000), "kind": "beam", "params": ok}), "name"),
        (json!({"name": "A", "kind": "beam", "params": {"cover": "y".repeat(100_000)}}), "params"),
        (json!({"name": "A", "delete": true}), "no reinforcement preset"),
        (json!({"name": "A", "rename": "B"}), "kind"),
    ] {
        let before = s.model.clone();
        match s.execute("reinforcement_preset", &p) {
            Err(e) => assert!(e.contains(says), "{p}: {e}"),
            Ok(_) if p["name"].as_str().is_some_and(|n| n.trim().is_empty()) => {}
            Ok(r) => panic!("{p} made {r}"),
        }
        assert!(s.model.check().is_ok());
        let _ = before;
    }
    // A preset is not checked against any host until it is used: this one fits no beam, and says so then.
    run(
        &mut s,
        "reinforcement_preset",
        json!({"name": "wide", "kind": "beam", "params": {"cover": 25, "bottom": {"count": 9, "diameter": 25}}}),
    );
    let host = beam(&mut s);
    let e = fails(&mut s, "reinforce", json!({"host": host, "preset": "wide"}));
    assert!(e.contains("clearance"), "{e}");
    // The most presets a project holds.
    for i in 0..crate::reinforce::MAX_PRESETS - 1 {
        run(&mut s, "reinforcement_preset", json!({"name": format!("p{i}"), "kind": "beam", "params": {"cover": 25}}));
    }
    let e = fails(&mut s, "reinforcement_preset", json!({"name": "one too many", "kind": "beam", "params": {"cover": 25}}));
    assert!(e.contains(&crate::reinforce::MAX_PRESETS.to_string()), "{e}");
}

fn distance_from(b: &Value, i: usize, x: f64, y: f64) -> f64 {
    let (px, py, _) = xy(b, i);
    (px - x).hypot(py - y)
}

#[test]
fn a_round_column_gets_bars_round_a_circle_and_round_hoops() {
    let mut s = Session::new();
    let host =
        run(&mut s, "structural_column", json!({"at": [1000, 2000], "type": "Concrete Round 400", "height": 3000}))["id"].as_u64().unwrap();
    run(
        &mut s,
        "reinforce",
        json!({"host": host, "cover": 25, "stirrup": {"diameter": 5, "spacing": 150, "hook": 50}, "bars": {"diameter": 16, "count": 8, "hook": {"below": 100}}}),
    );
    // Eight bars on a circle 162 mm from the middle (200 less 25 of cover, 5 of hoop, 8 for half the bar), a leg at the foot.
    let bars = on(&s, host, "bars");
    assert_eq!(bars.len(), 8);
    for b in &bars {
        assert_eq!(b["path"].as_array().map(Vec::len), Some(3), "{b}");
        assert!((distance_from(b, 1, 1000.0, 2000.0) - 162.0).abs() < 1e-6, "{b}");
        // The leg runs 100 toward the middle: 62 from it.
        assert!((distance_from(b, 0, 1000.0, 2000.0) - 62.0).abs() < 1e-6, "{b}");
        assert!(near(&b["length"], 2950.0 + 100.0), "{b}");
    }
    assert!(bars.iter().any(|b| (xy(b, 1).0 - 1162.0).abs() < 1e-6 && (xy(b, 1).1 - 2000.0).abs() < 1e-6));
    // Hoops of 24 sides 172.5 from the middle, a tail of 50 at each end: 27 points, the perimeter and the tails.
    let hoops = on(&s, host, "stirrup");
    assert_eq!(hoops.len(), 21);
    let side = 2.0 * 172.5 * (std::f64::consts::PI / 24.0).sin();
    assert!(
        hoops
            .iter()
            .all(|b| b["path"].as_array().map(Vec::len) == Some(27) && near(&b["length"], ((24.0 * side + 100.0) * 100.0).round() / 100.0)),
        "{:?}",
        hoops.first()
    );
}

#[test]
fn a_round_column_takes_a_count_and_a_rectangular_one_takes_x_and_y() {
    let mut s = Session::new();
    let round =
        run(&mut s, "structural_column", json!({"at": [5000, 0], "type": "Concrete Round 400", "height": 3000}))["id"].as_u64().unwrap();
    let rect = column(&mut s, 0.0);
    for (host, extra, says) in [
        (round, json!({"bars": {"diameter": 16, "x": 3}}), "round"),
        (round, json!({"bars": {"diameter": 16}}), "count"),
        (round, json!({"bars": {"diameter": 16, "count": 2}}), "count"),
        (round, json!({"bars": {"diameter": 16, "count": 60}}), "clearance"),
        (round, json!({"bars": {"diameter": 16, "count": 8}, "stirrup": {"diameter": 5, "spacing": 150}, "ties": {"diameter": 5}}), "tie"),
        (round, json!({"bars": {"diameter": 16, "count": 8, "hook": 500}}), "hook"),
        (round, json!({"cover": 195, "bars": {"diameter": 16, "count": 8}}), "narrow"),
        (rect, json!({"bars": {"diameter": 16, "count": 8}}), "rectangular"),
    ] {
        let mut p = json!({"host": host, "cover": 25});
        p.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        let e = fails(&mut s, "reinforce", p);
        assert!(e.contains(says), "{extra}: {e}");
    }
}

#[test]
fn a_round_footing_gets_a_mesh_whose_bars_stop_at_its_circle() {
    let mut s = Session::new();
    s.model_mut().types.footing.insert(
        "Round 1000".into(),
        crate::model::ColumnType {
            width: 1000.0,
            depth: 1000.0,
            round: true,
            profile: None,
            material: String::new(),
            ..Default::default()
        },
    );
    let host = run(&mut s, "footing", json!({"at": [3000, 3000], "type": "Round 1000"}))["id"].as_u64().unwrap();
    run(
        &mut s,
        "reinforce",
        json!({"host": host, "cover": 50, "mesh": {"x": {"diameter": 10, "spacing": 150}, "y": {"diameter": 10, "spacing": 150}, "hook": 100}}),
    );
    let (mx, my) = (on(&s, host, "mesh x"), on(&s, host, "mesh y"));
    // 890 mm between the outer bars at no more than 150: six gaps, seven bars each way.
    assert_eq!((mx.len(), my.len()), (7, 7));
    for b in mx.iter().chain(&my) {
        // Each bar runs from the circle 450 from the middle (500 less the cover) to the circle, a leg of 100 turned up at each end.
        assert_eq!(b["path"].as_array().map(Vec::len), Some(4), "{b}");
        for i in [1, 2] {
            assert!((distance_from(b, i, 3000.0, 3000.0) - 450.0).abs() < 1e-6, "{b}");
        }
    }
    // The middle bar crosses the whole circle: 900, and its legs 200.
    assert!(mx.iter().any(|b| near(&b["length"], 1100.0)), "{:?}", mx.iter().map(|b| b["length"].clone()).collect::<Vec<_>>());
    let e = fails(&mut s, "reinforce", json!({"host": host, "cover": 500, "mesh": {"x": {"diameter": 10, "spacing": 150}}}));
    assert!(e.contains("fit") || e.contains("small") || e.contains("inside"), "{e}");
}

#[test]
fn a_sloped_floors_bars_follow_its_top_a_perpendicular_cover_below_it() {
    let mut s = Session::new();
    let host = slab(&mut s, json!({"slope": 5, "arrow": [[0, 0], [4000, 0]]}));
    run(
        &mut s,
        "reinforce",
        json!({"host": host, "cover": 20, "bottom": {"x": {"diameter": 8, "spacing": 150}, "y": {"diameter": 8, "spacing": 200}}}),
    );
    let (tan, sec) = (5f64.to_radians().tan(), 1.0 / 5f64.to_radians().cos());
    let (bx, by) = (on(&s, host, "bottom x"), on(&s, host, "bottom y"));
    assert_eq!((bx.len(), by.len()), (21, 21));
    // The top rises with x from z 0 at x 0; the bars lie 20 + 4 mm from the underside, 176 from the top, square to it, which is
    // 176 / cos 5 plumb. They run from x 20 to 3980 along the slope.
    for b in &bx {
        let (z0, z1) = (xy(b, 0).2, xy(b, 1).2);
        assert!((z0 - (20.0 * tan - 176.0 * sec)).abs() < 1e-6 && (z1 - (3980.0 * tan - 176.0 * sec)).abs() < 1e-6, "{b}");
        assert!(near(&b["length"], ((3960.0 * (1.0 + tan * tan).sqrt()) * 100.0).round() / 100.0), "{b}");
    }
    // Across the slope the bars are level, on the layer above: 168 from the top.
    for b in &by {
        let x = xy(b, 0).0;
        assert!((xy(b, 0).2 - (x * tan - 168.0 * sec)).abs() < 1e-6 && (xy(b, 1).2 - xy(b, 0).2).abs() < 1e-9, "{b}");
    }
    // A mesh that does not fit the thickness is refused as on a level floor.
    let e = fails(
        &mut s,
        "reinforce",
        json!({"host": host, "cover": 90, "bottom": {"x": {"diameter": 8, "spacing": 150}}, "top": {"x": {"diameter": 8, "spacing": 200}}}),
    );
    assert!(e.contains("meet"), "{e}");
}

#[test]
fn a_floors_bars_end_in_hooks_up_at_the_bottom_and_down_at_the_top() {
    let mut s = Session::new();
    let host = slab(&mut s, json!({}));
    run(
        &mut s,
        "reinforce",
        json!({"host": host, "cover": 20, "bottom": {"x": {"diameter": 8, "spacing": 150}, "hook": 100}, "top": {"x": {"diameter": 6.3, "spacing": 200}, "hook": 60}}),
    );
    for b in on(&s, host, "bottom x") {
        assert_eq!(b["path"].as_array().map(Vec::len), Some(4), "{b}");
        assert!(near(&b["length"], 3960.0 + 200.0), "{b}");
        assert!((xy(&b, 0).2 + 76.0).abs() < 1e-6 && (xy(&b, 1).2 + 176.0).abs() < 1e-6, "{b}");
    }
    for b in on(&s, host, "top x") {
        assert!(near(&b["length"], 3960.0 + 120.0), "{b}");
        assert!((xy(&b, 0).2 - (-23.15 - 60.0)).abs() < 1e-6, "{b}");
    }
    // A leg past the cover on the other face, or no length, is refused.
    for hook in [json!(160), json!(-1), json!(1e300)] {
        let e =
            fails(&mut s, "reinforce", json!({"host": host, "cover": 20, "bottom": {"x": {"diameter": 8, "spacing": 150}, "hook": hook}}));
        assert!(e.contains("hook"), "{e}");
    }
}

#[test]
fn a_tie_ends_in_tails_when_it_is_told_to() {
    let mut s = Session::new();
    let host = column(&mut s, 0.0);
    run(
        &mut s,
        "reinforce",
        json!({"host": host, "cover": 25, "stirrup": {"diameter": 5, "spacing": 150}, "bars": {"diameter": 16, "x": 3, "y": 3}, "ties": {"diameter": 6.3, "hook": 50}}),
    );
    let ties = on(&s, host, "tie");
    assert_eq!(ties.len(), 42);
    // Across 240 between the bars' outer faces, and a tail of 50 at each end.
    assert!(ties.iter().all(|b| b["path"].as_array().map(Vec::len) == Some(4) && near(&b["length"], 240.0 + 100.0)), "{:?}", ties.first());
    let e = fails(
        &mut s,
        "reinforce",
        json!({"host": host, "cover": 25, "stirrup": {"diameter": 5, "spacing": 150}, "bars": {"diameter": 16, "x": 3, "y": 3}, "ties": {"diameter": 6.3, "hook": -1}}),
    );
    assert!(e.contains("hook"), "{e}");
}

#[test]
fn a_bar_lying_in_a_sections_plane_is_drawn_along_it_and_one_it_crosses_as_a_dot() {
    let mut s = Session::new();
    let host = beam(&mut s);
    run(
        &mut s,
        "reinforce",
        json!({"host": host, "cover": 25, "bottom": {"count": 1, "diameter": 16}, "stirrup": {"diameter": 5, "spacing": 1000}}),
    );
    let along = run(&mut s, "section", json!({"start": [-500, 0], "end": [6500, 0]}))["id"].as_u64().unwrap();
    let view = render::section_fit(&s.model, along, 1400, 600);
    let d = render::section(&s.model, along, view);
    // The one bar below, in the plane y 0 of the beam's axis: a strip from one end to the other, 25 in from each.
    let bar = on(&s, host, "bottom")[0]["id"].as_u64().unwrap();
    let fills: Vec<(f64, f64)> = d
        .prims
        .iter()
        .zip(&d.owners)
        .filter(|(_, o)| **o == Some(bar))
        .filter_map(|(p, _)| if let Prim::Fill { rings, .. } = p { Some(rings) } else { None })
        .map(|rings| {
            let xs: Vec<f64> = rings.iter().flatten().map(|q| d.view.mm(*q).0).collect();
            (xs.iter().copied().fold(f64::MAX, f64::min), xs.iter().copied().fold(f64::MIN, f64::max))
        })
        .collect();
    assert!(fills.iter().any(|(lo, hi)| hi - lo > 5900.0 && hi - lo < 6000.0), "{fills:?}");
    // The section across the beam cuts the same bar once, a dot of about its thickness.
    let across = run(&mut s, "section", json!({"start": [3000, -1000], "end": [3000, 1000]}))["id"].as_u64().unwrap();
    let d = render::section(&s.model, across, render::section_fit(&s.model, across, 1400, 600));
    let dots: Vec<f64> = d
        .prims
        .iter()
        .zip(&d.owners)
        .filter(|(_, o)| **o == Some(bar))
        .filter_map(|(p, _)| if let Prim::Fill { rings, .. } = p { Some(rings) } else { None })
        .map(|rings| {
            let xs: Vec<f64> = rings.iter().flatten().map(|q| d.view.mm(*q).0).collect();
            xs.iter().copied().fold(f64::MIN, f64::max) - xs.iter().copied().fold(f64::MAX, f64::min)
        })
        .collect();
    assert!(dots.iter().any(|w| (10.0..30.0).contains(w)), "{dots:?}");
}

fn near_to(x: f64, y: f64) -> bool {
    (x - y).abs() < 0.01
}

#[test]
fn some_bottom_bars_bend_up_at_each_end_to_the_top_and_run_on_there() {
    let mut s = Session::new();
    let host = beam(&mut s);
    let r = run(
        &mut s,
        "reinforce",
        json!({"host": host, "cover": 25, "bottom": {"count": 4, "diameter": 16, "bent": {"count": 2, "top": 500}}, "stirrup": {"diameter": 5, "spacing": 150}}),
    );
    // Four bottom bars, the two inner ones bent: no longer one of the "bottom" layer.
    let (bent, bottom) = (on(&s, host, "bent"), on(&s, host, "bottom"));
    assert_eq!((bent.len(), bottom.len(), r["count"].as_u64()), (2, 2, Some(2 + 2 + 41)));
    // Inside the stirrup the bar's centre is 212 mm either side of the beam's axis: z -462 at the bottom, -38 at the top, a rise of
    // 424 mm, so a slope at 45 degrees runs 424 mm along. Along the top for 500 from the end 25 mm short of the face.
    let b = &bent[0];
    let at: Vec<(f64, f64)> = (0..6).map(|i| (xy(b, i).0, xy(b, i).2)).collect();
    let want = [(25.0, -38.0), (525.0, -38.0), (949.0, -462.0), (5051.0, -462.0), (5475.0, -38.0), (5975.0, -38.0)];
    assert!(at.iter().zip(want).all(|(p, q)| near_to(p.0, q.0) && near_to(p.1, q.1)), "{at:?}");
    // 500 + 424 * sqrt 2 + 4102 + 424 * sqrt 2 + 500.
    assert!(near_to(b["length"].as_f64().unwrap(), 6301.253), "{b}");
    // They are the inner two, and the corner bars stay straight.
    let mut ys: Vec<f64> = bent.iter().map(|b| xy(b, 0).1).collect();
    ys.sort_by(f64::total_cmp);
    assert!(near_to(ys[0], -20.667) && near_to(ys[1], 20.667), "{ys:?}");
    assert!(bottom.iter().all(|b| near_to(xy(b, 0).1.abs(), 62.0) && b["path"].as_array().map(Vec::len) == Some(2)), "{bottom:?}");
    // A steeper angle makes a shorter slope: 60 degrees, 424 / tan 60 = 244.8 mm.
    run(
        &mut s,
        "reinforce",
        json!({"host": host, "cover": 25, "bottom": {"count": 3, "diameter": 16, "bent": {"count": 1, "angle": 60, "top": 400}}, "stirrup": {"diameter": 5, "spacing": 150}}),
    );
    let b = &on(&s, host, "bent")[0];
    assert!(near_to(xy(b, 2).0 - xy(b, 1).0, 244.8) && near_to(xy(b, 1).0, 425.0), "{b}");
    // By default the bar runs along the top for a fifth of the length between its ends.
    run(
        &mut s,
        "reinforce",
        json!({"host": host, "cover": 25, "bottom": {"count": 3, "diameter": 16, "bent": {"count": 1}}, "stirrup": {"diameter": 5, "spacing": 150}}),
    );
    assert!(near_to(xy(&on(&s, host, "bent")[0], 1).0 - 25.0, 5950.0 / 5.0));
}

#[test]
fn bent_up_bars_that_cannot_be_made_are_refused_and_say_what_to_change() {
    let mut s = Session::new();
    let host = beam(&mut s);
    let mut with = |bottom: Value, top: Option<Value>| {
        let mut p = json!({"host": host, "cover": 25, "bottom": bottom});
        if let Some(t) = top {
            p["top"] = t;
        }
        fails(&mut s, "reinforce", p)
    };
    let bent = |count: u64, extra: Value| {
        let mut b = json!({"count": count});
        b.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        json!({"count": 4, "diameter": 16, "bent": b})
    };
    assert!(with(bent(3, json!({})), None).contains("1 to 2"));
    assert!(with(bent(0, json!({})), None).contains("1 to 2"));
    assert!(with(json!({"count": 2, "diameter": 16, "bent": {"count": 1}}), None).contains("1 to 0"));
    assert!(with(bent(1, json!({"angle": 10})), None).contains("15 and 75"));
    assert!(with(bent(1, json!({"top": 2800})), None).contains("meet in the middle"));
    assert!(with(bent(1, json!({"top": -1})), None).contains("`bent top`"));
    assert!(
        with(json!({"count": 4, "diameter": 16}), Some(json!({"count": 2, "diameter": 12.5, "bent": {"count": 1}})))
            .contains("only bottom bars")
    );
    // At the top the bent bars come to the top bars' level: three top bars leave 6 mm to a bent one; two leave room.
    assert!(with(bent(2, json!({})), Some(json!({"count": 3, "diameter": 12.5}))).contains("bent-up bar meets a top bar"));
    run(&mut s, "reinforce", json!({"host": host, "cover": 25, "bottom": bent(2, json!({})), "top": {"count": 2, "diameter": 12.5}}));
}

#[test]
fn a_columns_bars_step_in_near_the_top_to_leave_room_for_the_ones_above() {
    let mut s = Session::new();
    let host = column(&mut s, 0.0);
    run(
        &mut s,
        "reinforce",
        json!({"host": host, "cover": 25, "bars": {"diameter": 16, "x": 3, "y": 3, "jog": {"by": 30, "from_top": 400}}, "stirrup": {"diameter": 5, "spacing": 150}}),
    );
    let bars = on(&s, host, "bars");
    assert_eq!(bars.len(), 8);
    // A corner bar: 112 mm from the axis each way, straight up to 2600, in 30 mm each way over 6 x 30 = 180 mm, then straight on.
    let corner = bars.iter().find(|b| near_to(xy(b, 0).0, 1112.0) && near_to(xy(b, 0).1, 2112.0)).unwrap();
    let want = [(1112.0, 2112.0, 25.0), (1112.0, 2112.0, 2600.0), (1082.0, 2082.0, 2780.0), (1082.0, 2082.0, 2975.0)];
    let got: Vec<_> = (0..4).map(|i| xy(corner, i)).collect();
    assert!(got.iter().zip(want).all(|(p, q)| near_to(p.0, q.0) && near_to(p.1, q.1) && near_to(p.2, q.2)), "{got:?}");
    // A bar in the middle of a face steps in across that face only.
    let side = bars.iter().find(|b| near_to(xy(b, 0).0, 1000.0) && near_to(xy(b, 0).1, 2112.0)).unwrap();
    assert!(near_to(xy(side, 3).0, 1000.0) && near_to(xy(side, 3).1, 2082.0), "{side}");
    // A gentler slope runs further: 1 in 10 over 300 mm.
    run(&mut s, "reinforce", json!({"host": host, "cover": 25, "bars": {"diameter": 16, "jog": {"by": 30, "from_top": 500, "slope": 10}}}));
    let b = &on(&s, host, "bars")[0];
    assert!(near_to(xy(b, 1).2, 2500.0) && near_to(xy(b, 2).2, 2800.0), "{b}");
}

#[test]
fn a_jog_that_does_not_fit_or_squeezes_the_bars_together_is_refused() {
    let mut s = Session::new();
    let host = column(&mut s, 0.0);
    let mut jog =
        |j: Value| fails(&mut s, "reinforce", json!({"host": host, "cover": 25, "bars": {"diameter": 16, "x": 3, "y": 3, "jog": j}}));
    assert!(jog(json!({"by": 30, "from_top": 3000})).contains("doesn't fit"));
    assert!(jog(json!({"by": 30, "from_top": 100})).contains("doesn't fit"));
    assert!(jog(json!({"by": 30, "from_top": 400, "slope": 0.5})).contains("slope"));
    assert!(jog(json!({"by": 0, "from_top": 400})).contains("`jog by`"));
    // 100 mm in from 112 leaves the bars of opposite faces 24 mm apart centre to centre, under a bar's own thickness and the gap.
    assert!(jog(json!({"by": 100, "from_top": 800})).contains("after the jog"));
}

#[test]
fn a_round_columns_bars_step_in_toward_the_axis() {
    let mut s = Session::new();
    let host =
        run(&mut s, "structural_column", json!({"at": [0, 0], "type": "Concrete Round 400", "height": 3000}))["id"].as_u64().unwrap();
    run(
        &mut s,
        "reinforce",
        json!({"host": host, "cover": 25, "bars": {"diameter": 16, "count": 8, "jog": {"by": 20, "from_top": 400}}, "stirrup": {"diameter": 5, "spacing": 150}}),
    );
    for b in on(&s, host, "bars") {
        let (low, high) = (xy(&b, 0), xy(&b, 3));
        assert!(near_to(low.0.hypot(low.1) - high.0.hypot(high.1), 20.0), "{b}");
    }
}

#[test]
fn a_check_names_what_the_bars_made_do_not_meet_and_changes_nothing_else() {
    let mut s = Session::new();
    let host = beam(&mut s);
    let arm = json!({
        "host": host, "cover": 25, "bottom": {"count": 3, "diameter": 16}, "top": {"count": 2, "diameter": 12.5},
        "stirrup": {"diameter": 5, "spacing": 150}
    });
    // No check, no notes.
    assert_eq!(run(&mut s, "reinforce", arm.clone())["notes"], json!([]));
    let with = |extra: Value| {
        let mut p = arm.clone();
        p.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        p
    };
    // A beam's cover is 25 mm for class I and 30 for II.
    let r = run(&mut s, "reinforce", with(json!({"check": "NBR 6118", "aggressiveness": 1})));
    assert_eq!(findings(&r), json!([]), "{r}");
    let r = run(&mut s, "reinforce", with(json!({"check": "nbr6118:2014", "aggressiveness": 2})));
    let found = findings(&r);
    let notes = found.as_array().unwrap();
    assert_eq!(notes.len(), 3, "{notes:?}");
    assert!(notes.iter().all(|n| n.as_str().unwrap().contains("7.4.7.2") && n.as_str().unwrap().contains("class II")), "{notes:?}");
    // The bars are made all the same: a note is not a refusal.
    assert_eq!(r["count"].as_u64(), Some(46));
    // Thin stirrups too far apart for a 500 mm beam: 0.6 d is 277 mm.
    let r = run(&mut s, "reinforce", with(json!({"check": "NBR 6118", "stirrup": {"diameter": 4, "spacing": 400}})));
    let text = r["notes"].to_string();
    assert!(text.contains("18.3.3.2") && text.contains("under the 5 mm") && text.contains("apart"), "{text}");
    // A beam over 600 mm deep wants skin bars; with them the note goes.
    let deep_type = crate::model::RunType { width: 200.0, depth: 800.0, ..Default::default() };
    s.model_mut().types.runs.entry("beam".into()).or_default().insert("Deep".into(), deep_type);
    let tall = ids(&run(&mut s, "beam", json!({"points": [[0, 8000], [6000, 8000]], "type": "Deep"})))[0];
    let deep = |skin: Option<Value>| {
        let mut p = json!({
            "host": tall, "cover": 25, "bottom": {"count": 3, "diameter": 16}, "stirrup": {"diameter": 5, "spacing": 150}, "check": "NBR 6118"
        });
        if let Some(k) = skin {
            p["skin"] = k;
        }
        p
    };
    let r = run(&mut s, "reinforce", deep(None));
    assert!(r["notes"].to_string().contains("skin bars"), "{r}");
    let r = run(&mut s, "reinforce", deep(Some(json!({"diameter": 8, "spacing": 150}))));
    assert_eq!(findings(&r), json!([]), "{r}");
    // Only the checks that were asked for run: `aggressiveness` and `fck` go with `check`, and the standard must be one it knows.
    assert!(fails(&mut s, "reinforce", with(json!({"aggressiveness": 2}))).contains("go with `check`"));
    assert!(fails(&mut s, "reinforce", with(json!({"check": "NBR 9999"}))).contains("NBR 6118"));
    assert!(fails(&mut s, "reinforce", with(json!({"check": "NBR 6118", "aggressiveness": 5}))).contains("1 to 4"));
    assert!(fails(&mut s, "reinforce", with(json!({"check": "NBR 6118", "fck": 5}))).contains("MPa"));
}

#[test]
fn a_check_of_a_column_and_a_floor_names_what_is_off() {
    let mut s = Session::new();
    let host = column(&mut s, 0.0);
    let r = run(
        &mut s,
        "reinforce",
        json!({
            "host": host, "cover": 25, "check": "NBR 6118",
            "bars": {"diameter": 8, "x": 2, "y": 2}, "stirrup": {"diameter": 4, "spacing": 300}
        }),
    );
    let text = r["notes"].to_string();
    // 8 mm bars are under 10; 4 bars of 8 mm are 0.22 % of 90000 mm2; 4 mm stirrups are under 5; 300 apart is over 12 bars' worth.
    for want in ["under the 10 mm", "0.22 %", "stirrups of 4 mm", "stirrups 295 mm apart"] {
        assert!(text.contains(want), "{want}: {text}");
    }
    // Sound bars get no notes.
    let r = run(
        &mut s,
        "reinforce",
        json!({"host": host, "cover": 25, "check": "NBR 6118", "bars": {"diameter": 16, "x": 3, "y": 3}, "stirrup": {"diameter": 5, "spacing": 150}}),
    );
    assert_eq!(findings(&r), json!([]), "{r}");
    // A floor with thick bars far apart.
    let fl = slab(&mut s, json!({}));
    let r = run(
        &mut s,
        "reinforce",
        json!({"host": fl, "cover": 20, "check": "NBR 6118", "aggressiveness": 4, "bottom": {"x": {"diameter": 32, "spacing": 300}}}),
    );
    let text = r["notes"].to_string();
    for want in ["20.1", "1/8 of the slab", "293 mm apart", "7.4.7.2"] {
        assert!(text.contains(want), "{want}: {text}");
    }
}

/// `reinforce`'s parameters plus `extra`, for a check that names the Eurocode, with an aggregate of 16 mm unless told.
fn en(base: &Value, extra: Value) -> Value {
    let mut p = base.clone();
    p.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
    p.as_object_mut().unwrap().insert("check".into(), json!("EN 1992-1-1"));
    p.as_object_mut().unwrap().entry("aggregate").or_insert(json!(16));
    p
}

#[test]
fn an_eurocode_check_of_a_beam_names_clauses_of_en_1992_1_1_and_changes_nothing_else() {
    let mut s = Session::new();
    let host = beam(&mut s);
    let arm = json!({
        "host": host, "cover": 25, "bottom": {"count": 3, "diameter": 16}, "top": {"count": 2, "diameter": 12.5},
        "stirrup": {"diameter": 5, "spacing": 150}
    });
    let notes = |s: &mut Session, extra: Value| run(s, "reinforce", en(&arm, extra))["notes"].clone();
    // A beam 200 x 500: sound bars, a cover of 25 mm for XC1 (15 + the 10 mm for deviation), nothing to say.
    assert_eq!(notes(&mut s, json!({"exposure": "XC1", "fck": 25, "fyk": 500})), json!([]));
    // The standard's name is read as NBR 6118's is: any case, punctuation and edition.
    let r = run(&mut s, "reinforce", en(&arm, json!({"exposure": "xc1", "fck": 25, "fyk": 500})));
    assert_eq!(r["notes"], json!([]), "{r}");
    let r = run(&mut s, "reinforce", {
        let mut p = en(&arm, json!({"exposure": "XC1", "fck": 25, "fyk": 500}));
        p["check"] = json!("en1992-1-1:2004");
        p
    });
    assert_eq!(r["notes"], json!([]), "{r}");
    // XC4 asks 30 + 10 = 40 mm: the top, the bottom and the sides are under it. The bars are made all the same.
    let r = run(&mut s, "reinforce", en(&arm, json!({"exposure": "XC4", "fck": 25, "fyk": 500})));
    let list = r["notes"].as_array().unwrap();
    assert_eq!(list.len(), 3, "{list:?}");
    assert!(list.iter().all(|n| n.as_str().unwrap().starts_with("EN 1992-1-1 4.4.1.2") && n.as_str().unwrap().contains("XC4")), "{list:?}");
    assert_eq!(r["count"].as_u64(), Some(46));
    // Stirrups of 4 mm every 400: under the least ratio (0.08 sqrt(fck) / fyk) and further apart than 0.75 d, d being 462 mm.
    let text = notes(&mut s, json!({"exposure": "XC1", "fck": 25, "fyk": 500, "stirrup": {"diameter": 4, "spacing": 400}})).to_string();
    for want in ["9.2.2", "under the", "0.75 d", "apart"] {
        assert!(text.contains(want), "{want}: {text}");
    }
    // One bar of 8 mm below is under the least steel, 0.26 fctm / fyk of b d (123 mm2, for C25 and a d of 462).
    let text = notes(&mut s, json!({"exposure": "XC1", "fck": 25, "fyk": 500, "bottom": {"count": 1, "diameter": 8}})).to_string();
    assert!(text.contains("9.2.1.1") && text.contains("least"), "{text}");
    // Without `fck` and `fyk` the two limits that need them are named as not checked, once, apart from the notes.
    let r = run(&mut s, "reinforce", en(&arm, json!({"exposure": "XC1"})));
    assert_eq!(r["notes"], json!([]), "{r}");
    assert_eq!(r["not_checked"], json!(["least steel and stirrup ratio (no fck, fyk)"]), "{r}");
    // With them there is nothing it couldn't check.
    let r = run(&mut s, "reinforce", en(&arm, json!({"exposure": "XC1", "fck": 25, "fyk": 500})));
    assert_eq!(r["not_checked"], json!([]), "{r}");
    // Without `exposure` the cover is not asked about.
    let text = notes(&mut s, json!({"fck": 25, "fyk": 500})).to_string();
    assert!(!text.contains("4.4.1.2"), "{text}");
}

#[test]
fn an_eurocode_check_of_a_column_a_floor_and_a_footing_names_what_is_off() {
    let mut s = Session::new();
    let host = column(&mut s, 0.0);
    let sound = json!({"host": host, "cover": 25, "bars": {"diameter": 16, "x": 3, "y": 3}, "stirrup": {"diameter": 6.3, "spacing": 150}});
    let known = json!({"exposure": "XC1", "fck": 25, "fyk": 500});
    let r = run(&mut s, "reinforce", en(&sound, known.clone()));
    assert_eq!(r["notes"], json!([]), "{r}");
    // 6 mm bars are under the 8 mm; four of them are 0.13 % of 90000 mm2, under the 0.2 %; 4 mm stirrups are under 6 mm
    // and 300 mm apart is over min(20 x 6, 300, 400) = 120.
    let thin = json!({"host": host, "cover": 25, "bars": {"diameter": 6, "x": 2, "y": 2}, "stirrup": {"diameter": 4, "spacing": 300}});
    let text = run(&mut s, "reinforce", en(&thin, known.clone()))["notes"].to_string();
    for want in ["9.5.2", "under the 8 mm", "0.13 %", "9.5.3", "stirrups of 4 mm", "apart"] {
        assert!(text.contains(want), "{want}: {text}");
    }
    // Eight bars of 32 mm are 7 % of the section, over the 4 %.
    let fat = json!({"host": host, "cover": 25, "bars": {"diameter": 32, "x": 3, "y": 3}, "stirrup": {"diameter": 8, "spacing": 150}});
    let text = run(&mut s, "reinforce", en(&fat, known.clone()))["notes"].to_string();
    assert!(text.contains("9.5.2") && text.contains("4 % most"), "{text}");
    // A floor is one structural class under a beam (4.4.1.2): XC3 asks 20 + 10 = 30 mm, and 450 mm between bars is over min(3 h, 400).
    let fl = slab(&mut s, json!({}));
    let floor = json!({"host": fl, "cover": 20, "bottom": {"x": {"diameter": 12, "spacing": 450}}});
    let text = run(&mut s, "reinforce", en(&floor, json!({"exposure": "XC3"})))["notes"].to_string();
    for want in ["4.4.1.2", "XC3", "30 mm", "9.3.1.1", "400 mm"] {
        assert!(text.contains(want), "{want}: {text}");
    }
    let sound = json!({"host": fl, "cover": 30, "bottom": {"x": {"diameter": 12, "spacing": 200}}});
    assert_eq!(run(&mut s, "reinforce", en(&sound, json!({"exposure": "XC3"})))["notes"], json!([]));
    // A footing cast on blinding concrete has 40 mm at least, whatever the exposure.
    let foot = footing(&mut s);
    let mesh = json!({"x": {"diameter": 10, "spacing": 200}, "y": {"diameter": 10, "spacing": 200}});
    let text =
        run(&mut s, "reinforce", en(&json!({"host": foot, "cover": 25, "mesh": mesh}), json!({"exposure": "XC1"})))["notes"].to_string();
    assert!(text.contains("4.4.1.3") && text.contains("40 mm"), "{text}");
}

#[test]
fn either_standard_takes_its_class_by_number_or_by_name_and_its_strengths() {
    let mut s = Session::new();
    let host = beam(&mut s);
    let arm = json!({"host": host, "cover": 25, "bottom": {"count": 3, "diameter": 16}, "stirrup": {"diameter": 5, "spacing": 150}});
    let with = |extra: Value| {
        let mut p = arm.clone();
        p.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        p
    };
    // What goes with `check` and nothing else.
    for key in [json!({"exposure": "XC1"}), json!({"fyk": 500})] {
        assert!(fails(&mut s, "reinforce", with(key)).contains("go with `check`"));
    }
    // One set of checks reads each standard's classes: by number from 1 (`aggressiveness`) or by name (`exposure`), the same.
    let by_number = run(&mut s, "reinforce", with(json!({"check": "EN 1992-1-1", "aggressiveness": 5})))["notes"].clone();
    assert!(by_number.to_string().contains("XC4"), "{by_number}");
    assert_eq!(run(&mut s, "reinforce", with(json!({"check": "EN 1992-1-1", "exposure": "XC4"})))["notes"], by_number);
    let by_name = run(&mut s, "reinforce", with(json!({"check": "NBR 6118", "exposure": "ii"})))["notes"].clone();
    assert!(by_name.to_string().contains("class II"), "{by_name}");
    assert_eq!(run(&mut s, "reinforce", with(json!({"check": "NBR 6118", "aggressiveness": 2})))["notes"], by_name);
    let e = fails(&mut s, "reinforce", with(json!({"check": "NBR 6118", "aggressiveness": 2, "exposure": "II"})));
    assert!(e.contains("not both"), "{e}");
    // The values are read for what they are, and a class is one of the standard's.
    let e = fails(&mut s, "reinforce", with(json!({"check": "EN 1992-1-1", "exposure": "XZ9"})));
    assert!(e.contains("exposure") && e.contains("XC1") && e.contains("XD3"), "{e}");
    assert!(fails(&mut s, "reinforce", with(json!({"check": "EN 1992-1-1", "aggressiveness": 12}))).contains("1 to 11"));
    assert!(fails(&mut s, "reinforce", with(json!({"check": "EN 1992-1-1", "fyk": 50}))).contains("MPa"));
    assert!(fails(&mut s, "reinforce", with(json!({"check": "EN 1992-1-1", "fck": 5}))).contains("MPa"));
    // A standard it doesn't know is told the ones it does.
    let e = fails(&mut s, "reinforce", with(json!({"check": "ACI 318"})));
    assert!(e.contains("NBR 6118") && e.contains("EN 1992-1-1"), "{e}");
}

#[test]
fn every_note_of_either_standard_starts_with_the_standard_and_a_clause() {
    let mut s = Session::new();
    let host = beam(&mut s);
    let arm = json!({
        "host": host, "cover": 25, "bottom": {"count": 1, "diameter": 8}, "stirrup": {"diameter": 4, "spacing": 400}
    });
    for p in [en(&arm, json!({"exposure": "XD3", "fck": 25, "fyk": 500})), en(&arm, json!({"exposure": "XS3", "fck": 70, "fyk": 500})), {
        let mut p = arm.clone();
        p.as_object_mut().unwrap().extend(json!({"check": "NBR 6118", "aggressiveness": 4}).as_object().unwrap().clone());
        p
    }] {
        let r = run(&mut s, "reinforce", p);
        let notes = r["notes"].as_array().unwrap();
        assert!(!notes.is_empty());
        for n in notes {
            let n = n.as_str().unwrap();
            let rest = n.strip_prefix("EN 1992-1-1 ").or_else(|| n.strip_prefix("NBR 6118 ")).unwrap_or_else(|| panic!("no standard: {n}"));
            assert!(rest.starts_with(|c: char| c.is_ascii_digit()), "no clause: {n}");
        }
    }
}

/// A strip footing 5 m long along x, 600 x 300 (the default type), its top at the level: z -300 to 0, y -300 to 300.
fn strip(s: &mut Session) -> u64 {
    ids(&run(s, "strip_footing", json!({"points": [[0, 0], [5000, 0]]})))[0]
}

#[test]
fn a_strip_footing_gets_bars_across_it_at_the_bottom_and_bars_along_it_over_them() {
    let mut s = Session::new();
    let host = strip(&mut s);
    let r = run(
        &mut s,
        "reinforce",
        json!({"host": host, "cover": 50, "transverse": {"diameter": 12, "spacing": 200}, "longitudinal": {"diameter": 10, "spacing": 150}, "hook": 100}),
    );
    let (across, along) = (on(&s, host, "transverse"), on(&s, host, "longitudinal"));
    // 4888 mm between the outer bars' centres along it at no more than 200: 25 gaps, 26 bars.
    assert_eq!((across.len(), along.len(), ids(&r).len()), (26, 5, 31), "{r}");
    for b in &across {
        // On the bottom cover, centred 56 over the bottom; 500 mm across inside the side cover, a leg of 100 up at each end.
        assert!(near(&b["length"], 700.0) && b["path"].as_array().map(Vec::len) == Some(4), "{b}");
        assert!(near(&json!(xy(b, 1).2), -244.0) && near(&json!(xy(b, 0).2), -144.0), "{b}");
        assert!((xy(b, 1).1 + 250.0).abs() < 1e-6 && (xy(b, 2).1 - 250.0).abs() < 1e-6, "{b}");
    }
    let mut xs: Vec<f64> = across.iter().map(|b| xy(b, 1).0).collect();
    xs.sort_by(f64::total_cmp);
    assert!((xs[0] - 56.0).abs() < 1e-6 && (xs[25] - 4944.0).abs() < 1e-6, "{xs:?}");
    // The bars along it lie on the ones across: centred 50 + 12 + 5 over the bottom, 4900 mm long inside the end cover.
    for b in &along {
        assert!(near(&b["length"], 4900.0) && near(&json!(xy(b, 0).2), -233.0), "{b}");
    }
    let mut ys: Vec<f64> = along.iter().map(|b| xy(b, 0).1).collect();
    ys.sort_by(f64::total_cmp);
    assert!((ys[0] + 245.0).abs() < 1e-6 && (ys[4] - 245.0).abs() < 1e-6, "{ys:?}");
}

#[test]
fn a_strip_footing_refuses_bars_that_do_not_fit_it_and_another_hosts_parameters() {
    let mut s = Session::new();
    let host = strip(&mut s);
    let across = json!({"diameter": 12, "spacing": 200});
    for (extra, says) in [
        (json!({}), "nothing"),
        (json!({"transverse": across.clone(), "hook": 300}), "hook"),
        (json!({"cover": 160, "transverse": across.clone()}), "cover"),
        (json!({"mesh": {"x": across.clone()}}), "mesh"),
        (json!({"transverse": {"diameter": 12, "spacing": 10}}), "spacing"),
    ] {
        let mut p = json!({"host": host, "cover": 50});
        p.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        let e = fails(&mut s, "reinforce", p);
        assert!(e.contains(says), "{extra}: {e}");
    }
}

/// A strip footing 600 x 300 from `a` to `b`, its top at the level.
fn strip_from(s: &mut Session, a: [f64; 2], b: [f64; 2]) -> u64 {
    ids(&run(s, "strip_footing", json!({"points": [a, b]})))[0]
}

fn arm_strip(s: &mut Session, host: u64) {
    run(
        s,
        "reinforce",
        json!({"host": host, "cover": 50, "transverse": {"diameter": 12, "spacing": 200}, "longitudinal": {"diameter": 10, "spacing": 150}}),
    );
}

/// The least and the most of coordinate `axis` over every point of `bars`.
fn reach_of(bars: &[Value], axis: usize) -> (f64, f64) {
    let all = bars.iter().flat_map(|b| b["path"].as_array().unwrap().iter().map(|p| p[axis].as_f64().unwrap()));
    all.fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), v| (lo.min(v), hi.max(v)))
}

/// At a corner the bars along each strip run on across the other to its far face, a cover short, and its bars across stop
/// at the other's face: the corner is meshed by the two strips' bars along them, never twice by bars across.
#[test]
fn at_a_corner_the_bars_along_each_strip_footing_run_across_the_other_and_the_bars_across_stop_at_its_face() {
    let mut s = Session::new();
    let a = strip_from(&mut s, [0.0, 0.0], [4000.0, 0.0]);
    let b = strip_from(&mut s, [4000.0, 0.0], [4000.0, 3000.0]);
    arm_strip(&mut s, a);
    arm_strip(&mut s, b);
    // A's bars along it: from a cover short of its free end to 50 short of B's far face, 4300 - 50.
    let along = on(&s, a, "longitudinal");
    assert_eq!(reach_of(&along, 0), (50.0, 4250.0), "{along:?}");
    assert!(along.iter().all(|b| near(&b["length"], 4200.0)), "{along:?}");
    // Its bars across stop at B's face, x 3700: the last one's centre a half bar inside.
    let across = on(&s, a, "transverse");
    let (lo, hi) = reach_of(&across, 0);
    assert!((lo - 56.0).abs() < 1e-6 && hi <= 3700.0 - 6.0 + 1e-6 && hi > 3500.0, "{lo} {hi}");
    // B alike, from its start: its bars along it from y -250, A's far face a cover in; its bars across from A's face.
    let along = on(&s, b, "longitudinal");
    assert_eq!(reach_of(&along, 1), (-250.0, 2950.0), "{along:?}");
    let (lo, _) = reach_of(&on(&s, b, "transverse"), 1);
    assert!((306.0 - 1e-6..500.0).contains(&lo), "{lo}");
}

/// Where a strip footing ends on another (a T), its bars along it run on across the other to its far face, and its bars across
/// stop at the other's face; the other's bars run on through as if nothing met it.
#[test]
fn at_a_t_the_bars_of_the_strip_that_ends_run_across_the_one_it_ends_on_which_is_armed_as_it_was() {
    let mut s = Session::new();
    let through = strip_from(&mut s, [0.0, 0.0], [6000.0, 0.0]);
    let stem = strip_from(&mut s, [3000.0, 0.0], [3000.0, 3000.0]);
    arm_strip(&mut s, through);
    arm_strip(&mut s, stem);
    assert_eq!(reach_of(&on(&s, stem, "longitudinal"), 1), (-250.0, 2950.0));
    let (lo, _) = reach_of(&on(&s, stem, "transverse"), 1);
    assert!((306.0 - 1e-6..500.0).contains(&lo), "{lo}");
    assert_eq!(reach_of(&on(&s, through, "longitudinal"), 0), (50.0, 5950.0));
    assert_eq!(reach_of(&on(&s, through, "transverse"), 0).0, 56.0);
    // A strip that meets nothing keeps its square ends.
    let alone = strip_from(&mut s, [3000.0, 10000.0], [3000.0, 13000.0]);
    arm_strip(&mut s, alone);
    assert_eq!(reach_of(&on(&s, alone, "longitudinal"), 1), (10050.0, 12950.0));
}

/// The height of the bars along `host`: all at one.
fn layer_z(s: &Session, host: u64) -> f64 {
    let bars = on(s, host, "longitudinal");
    let (lo, hi) = reach_of(&bars, 2);
    assert!((hi - lo).abs() < 1e-9, "one layer: {bars:?}");
    lo
}

/// Where two strip footings meet, the bars along the one that runs more nearly north lie a bar higher, on the other's, so the two
/// never cut through each other: whichever is armed first, and at a corner, a T and a T the other way round alike. A strip that
/// meets none keeps its bars on the ones across it.
#[test]
fn where_strip_footings_meet_the_bars_along_the_one_running_north_lie_on_the_others() {
    for first_b in [false, true] {
        let mut s = Session::new();
        let a = strip_from(&mut s, [0.0, 0.0], [4000.0, 0.0]);
        let b = strip_from(&mut s, [4000.0, 0.0], [4000.0, 3000.0]);
        for host in if first_b { [b, a] } else { [a, b] } {
            arm_strip(&mut s, host);
        }
        // A's on its bars across: 50 + 12 + 5 over its bottom at -300; B's 10 higher, still under its top cover.
        assert!(near(&json!(layer_z(&s, a)), -233.0) && near(&json!(layer_z(&s, b)), -223.0), "{} {}", layer_z(&s, a), layer_z(&s, b));
    }
    // A T: the stem running north lies on the strip it ends on; the other way round, the strip it ends on is the one lifted.
    let mut s = Session::new();
    let through = strip_from(&mut s, [0.0, 0.0], [6000.0, 0.0]);
    let stem = strip_from(&mut s, [3000.0, 0.0], [3000.0, 3000.0]);
    let north = strip_from(&mut s, [20000.0, 0.0], [20000.0, 6000.0]);
    let east = strip_from(&mut s, [20000.0, 3000.0], [24000.0, 3000.0]);
    let alone = strip_from(&mut s, [40000.0, 0.0], [40000.0, 3000.0]);
    for host in [through, stem, north, east, alone] {
        arm_strip(&mut s, host);
    }
    let z = |h| layer_z(&s, h);
    assert!(near(&json!(z(through)), -233.0) && near(&json!(z(stem)), -223.0));
    assert!(near(&json!(z(east)), -233.0) && near(&json!(z(north)), -223.0));
    assert!(near(&json!(z(alone)), -233.0));
}

/// At a corner that is not square the bars along each strip still stop a cover short of the concrete: each bar where its own
/// line leaves the two strips, not where the centre line does, which on the outer side of the corner is past the concrete.
fn arm_strip_with(s: &mut Session, host: u64, extra: Value) -> Value {
    let mut p = json!({"host": host, "cover": 50, "transverse": {"diameter": 12, "spacing": 200}, "longitudinal": {"diameter": 10, "spacing": 150}});
    p.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
    run(s, "reinforce", p)
}

/// With `corner_arm`, where a strip footing ends on another the bars along it bend in plan into the other by the arm, nested: a
/// bar `q` across its own strip bends on the other's line `q` across it, so the outer bar turns on the outer line and the bars
/// never cross. Given in diameters (`{"diameters": 50}`) or in mm. A free end stays straight, and so does every end without it.
#[test]
fn with_a_corner_arm_the_bars_along_a_strip_footing_bend_into_the_one_it_meets() {
    let mut s = Session::new();
    let a = strip_from(&mut s, [0.0, 0.0], [5000.0, 0.0]);
    let b = strip_from(&mut s, [5000.0, 0.0], [5000.0, 4000.0]);
    arm_strip_with(&mut s, a, json!({"corner_arm": {"diameters": 50}}));
    let along = on(&s, a, "longitudinal");
    assert_eq!(along.len(), 5, "{along:?}");
    for bar in &along {
        // Three points: from a cover short of the free start, to the bend, then 50 x 10 = 500 mm north into B.
        assert_eq!(bar["path"].as_array().map(Vec::len), Some(3), "{bar}");
        let (start, bend, end) = (xy(bar, 0), xy(bar, 1), xy(bar, 2));
        let q = start.1;
        assert!((start.0 - 50.0).abs() < 1e-6, "{bar}");
        assert!((bend.0 - (5000.0 - q)).abs() < 1e-6 && (bend.1 - q).abs() < 1e-6, "nested: {bar}");
        assert!((end.0 - bend.0).abs() < 1e-6 && (end.1 - bend.1 - 500.0).abs() < 1e-6, "{bar}");
    }
    // In mm, and B's own, bending west into A on A's lines: its outer bar (x 5245) turns on A's outer line, y -245.
    arm_strip_with(&mut s, b, json!({"corner_arm": 300}));
    for bar in on(&s, b, "longitudinal") {
        let n = bar["path"].as_array().map_or(0, Vec::len);
        assert_eq!(n, 3, "{bar}");
        let (bend, end) = (xy(&bar, 1), xy(&bar, 0));
        assert!((bend.1 + (bend.0 - 5000.0)).abs() < 1e-6, "{bar}");
        assert!((end.1 - bend.1).abs() < 1e-6 && (bend.0 - end.0 - 300.0).abs() < 1e-6, "{bar}");
    }
    // Without it, straight as before.
    arm_strip_with(&mut s, a, json!({}));
    assert!(on(&s, a, "longitudinal").iter().all(|b| b["path"].as_array().map(Vec::len) == Some(2)));
    // At a T, the stem's bars bend each to its own side along the strip it ends on.
    let mut s = Session::new();
    let through = strip_from(&mut s, [0.0, 0.0], [6000.0, 0.0]);
    let stem = strip_from(&mut s, [3000.0, 0.0], [3000.0, 3000.0]);
    let _ = through;
    arm_strip_with(&mut s, stem, json!({"corner_arm": {"diameters": 40}}));
    for bar in on(&s, stem, "longitudinal") {
        let (end, bend) = (xy(&bar, 0), xy(&bar, 1));
        let side = bend.0 - 3000.0;
        if side.abs() > 1.0 {
            assert!((end.0 - bend.0).signum() == side.signum() && ((end.0 - bend.0).abs() - 400.0).abs() < 1e-6, "{bar}");
        }
    }
    assert!(
        fails(&mut s, "reinforce", json!({"host": stem, "cover": 50, "longitudinal": {"diameter": 10, "spacing": 150}, "corner_arm": -5}))
            .contains("corner_arm")
    );
}

/// The arm is an anchorage in the strip it bends into: checked against lbd (EN 1992-1-1 8.4.4) where fck and fyk are told, and
/// said as not checked where they aren't.
#[test]
fn a_corner_arm_is_checked_as_an_anchorage() {
    let mut s = Session::new();
    let a = strip_from(&mut s, [0.0, 0.0], [5000.0, 0.0]);
    strip_from(&mut s, [5000.0, 0.0], [5000.0, 4000.0]);
    let arm = |s: &mut Session, extra: Value| arm_strip_with(s, a, en(&json!({}), extra));
    // lb,rqd of a 10 mm bar of fyk 500 in C25/30 in good bond: 10/4 x 434.8 / 2.70 = 403 mm.
    let r = arm(&mut s, json!({"corner_arm": 100, "exposure": "XC2", "fck": 25, "fyk": 500}));
    let text = r["notes"].to_string();
    assert!(text.contains("8.4.4") && text.contains("corner arm") && text.contains("100 mm"), "{r}");
    let r = arm(&mut s, json!({"corner_arm": {"diameters": 50}, "exposure": "XC2", "fck": 25, "fyk": 500}));
    assert!(!r["notes"].to_string().contains("corner arm"), "{r}");
    let r = arm(&mut s, json!({"corner_arm": 100, "exposure": "XC2"}));
    assert!(r["not_checked"].to_string().contains("corner arm"), "{r}");
}

/// EN 1992-1-1 9.8.2.1 (1) asks a footing's main bars 8 mm at least (recommended): a strip footing's are the bars across it.
/// Their anchorage (9.8.2.2) is found from the soil's pressure, which a bar list doesn't hold: it isn't checked, and says so.
#[test]
fn a_strip_footing_s_bars_across_it_are_8_mm_at_least_by_the_eurocode() {
    let mut s = Session::new();
    let host = strip(&mut s);
    let arm = |d: f64| {
        en(
            &json!({"host": host, "cover": 50, "transverse": {"diameter": d, "spacing": 200}, "longitudinal": {"diameter": 10, "spacing": 150}}),
            json!({"exposure": "XC2", "fck": 25, "fyk": 500}),
        )
    };
    let r = run(&mut s, "reinforce", arm(6.0));
    let text = r["notes"].to_string();
    assert!(text.contains("EN 1992-1-1 9.8.2.1") && text.contains("6 mm") && text.contains("under the 8 mm"), "{r}");
    assert!(r["not_checked"].to_string().contains("9.8.2.2"), "{r}");
    let r = run(&mut s, "reinforce", arm(10.0));
    assert!(!r["notes"].to_string().contains("9.8.2.1"), "{r}");
}

/// Held to Romania's: the annex asks 10 mm (9.8.2.1 (1)), and NP 112-2014 has a strip footing's bars across it (II.7.6 (3) a) as a
/// footing's mesh (II.6.1.1 (3) a): 100 to 250 mm apart, their ends turned up by d, which the top cover may not let them reach,
/// so as far as it does. The bars along it under a concrete wall are a foundation beam's (II.7.6 (3) b): not known here.
#[test]
fn held_to_romania_s_a_strip_footing_s_bars_across_it_follow_np_112() {
    let mut s = Session::new();
    let host = strip(&mut s);
    run(&mut s, "building_code", json!({"discipline": "structural", "set": "eurocode", "amendments": ["ro-na"]}));
    let arm = |d: f64, spacing: f64, hook: f64| {
        en(
            &json!({"host": host, "cover": 50, "transverse": {"diameter": d, "spacing": spacing}, "longitudinal": {"diameter": 10, "spacing": 150}, "hook": hook}),
            json!({"exposure": "XC2", "fck": 25, "fyk": 500}),
        )
    };
    // 300 thick, 50 of cover top and bottom: a bar of 10 mm is centred 55 up, d = 245, and a hook reaches 300 − 50 − 55 − 5 = 190 at most.
    let r = run(&mut s, "reinforce", arm(10.0, 200.0, 190.0));
    assert_eq!(findings(&r), json!([]), "{r}");
    assert!(r["not_checked"].to_string().contains("II.7.6 (3) b"), "{r}");
    let text = run(&mut s, "reinforce", arm(8.0, 200.0, 190.0))["notes"].to_string();
    assert!(text.contains("EN 1992-1-1 9.8.2.1") && text.contains("under the 10 mm"), "{text}");
    let text = run(&mut s, "reinforce", arm(10.0, 260.0, 190.0))["notes"].to_string();
    assert!(text.contains("NP 112-2014 II.6.1.1 (3) a") && text.contains("over the 250 mm most"), "{text}");
    let text = run(&mut s, "reinforce", arm(10.0, 90.0, 190.0))["notes"].to_string();
    assert!(text.contains("NP 112-2014 II.6.1.1 (3) a") && text.contains("under the 100 mm least"), "{text}");
    let text = run(&mut s, "reinforce", arm(10.0, 200.0, 100.0))["notes"].to_string();
    assert!(text.contains("NP 112-2014 II.6.1.1 (3) a") && text.contains("190 mm") && text.contains("d = 245 mm"), "{text}");
    let text = run(&mut s, "reinforce", arm(10.0, 200.0, 0.0))["notes"].to_string();
    assert!(text.contains("NP 112-2014 II.6.1.1 (3) a") && text.contains("no ends turned up"), "{text}");
}

/// A footing's mesh is NP 112-2014 II.6.1.1 (3) a's own: 10 mm at least each way, 100 to 250 apart, the ends turned up.
#[test]
fn held_to_romania_s_a_footing_s_mesh_follows_np_112() {
    let mut s = Session::new();
    let host = footing(&mut s);
    run(&mut s, "building_code", json!({"discipline": "structural", "set": "eurocode", "amendments": ["ro-na"]}));
    let arm = |d: f64, hook: f64| {
        en(
            &json!({"host": host, "cover": 50, "mesh": {"x": {"diameter": d, "spacing": 150}, "y": {"diameter": d, "spacing": 150}, "hook": hook}}),
            json!({"exposure": "XC2", "fck": 25, "fyk": 500}),
        )
    };
    // 400 thick: the x bars of 10 mm are centred 55 up and the y bars 65, so one hook for both reaches 280 at most.
    assert_eq!(findings(&run(&mut s, "reinforce", arm(10.0, 280.0))), json!([]));
    let text = run(&mut s, "reinforce", arm(8.0, 280.0))["notes"].to_string();
    assert!(text.contains("under the 10 mm"), "{text}");
    let text = run(&mut s, "reinforce", arm(10.0, 100.0))["notes"].to_string();
    assert!(text.contains("II.6.1.1 (3) a") && text.contains("mesh x") && text.contains("mesh y"), "{text}");
}

#[test]
fn at_a_slanted_corner_each_bar_along_a_strip_footing_stops_a_cover_short_of_the_concrete() {
    let mut s = Session::new();
    let b = strip_from(&mut s, [8000.0, 0.0], [8000.0, 6000.0]);
    let d = strip_from(&mut s, [8000.0, 6000.0], [12000.0, 9000.0]);
    arm_strip(&mut s, b);
    arm_strip(&mut s, d);
    let rings = [crate::runs::outline(&s.model, b), crate::runs::outline(&s.model, d)];
    let inside = |p: crate::geom::P2| rings.iter().any(|r| crate::geom::contains(r, p));
    for host in [b, d] {
        for bar in on(&s, host, "longitudinal") {
            let (p, q) = (xy(&bar, 0), xy(&bar, 1));
            let way = crate::geom::P2(q.0 - p.0, q.1 - p.1).unit();
            for (end, out) in [(crate::geom::P2(q.0, q.1), way), (crate::geom::P2(p.0, p.1), way * -1.0)] {
                // The concrete goes on a cover past the bar's end, and no farther.
                assert!(inside(end) && inside(end + out * 49.0) && !inside(end + out * 51.0), "{host}: {bar}");
            }
        }
    }
}

/// The Eurocode's concrete limits are data of its building code, read as NBR 6118's are, so a country's National Annex is an
/// amendment over them, holding only the sections it changes, and needs no code of its own.
#[test]
fn a_national_annex_is_an_amendment_over_the_eurocode_s_concrete_limits() {
    use crate::codes::{BuildingCode, Discipline};
    let structural = Discipline::Structural;
    // The library's own: NBR 6118 stays what a project that chose nothing is held to.
    assert_eq!(crate::codes::library_rules::<crate::reinforce::norm::ConcreteRules>().standard, "NBR 6118");
    let eurocode = crate::codes::find(structural, "eurocode").unwrap().section("concrete").expect("the Eurocode's concrete section");
    assert_eq!(eurocode["standard"], json!("EN 1992-1-1"));

    let mut s = Session::new();
    let host = column(&mut s, 0.0);
    let arm = json!({
        "host": host, "cover": 25, "check": "EN 1992-1-1", "exposure": "XC1", "fck": 25, "fyk": 500, "aggregate": 16,
        "bars": {"diameter": 10, "x": 3, "y": 3}, "stirrup": {"diameter": 6, "spacing": 150}
    });
    assert_eq!(run(&mut s, "reinforce", arm.clone())["notes"], json!([]), "10 mm bars are over the recommended 8");
    // An annex that asks 12 mm at least: the project chooses the Eurocode and the annex over it.
    let mut column = eurocode["column"].clone();
    column["bar_dia_min"] = json!(12.0);
    let mut annex = BuildingCode {
        code: "Annex".into(),
        name: "National Annex".into(),
        discipline: structural,
        amends: "eurocode".into(),
        ..BuildingCode::default()
    };
    annex.sections.insert("concrete".into(), json!({"column": column}));
    s.model_mut().codes.own.push(annex);
    run(&mut s, "building_code", json!({"discipline": "structural", "set": "eurocode", "amendments": ["Annex"]}));
    let text = run(&mut s, "reinforce", arm)["notes"].to_string();
    assert!(text.contains("EN 1992-1-1 9.5.2") && text.contains("under the 12 mm"), "{text}");
}

/// EN 1992-1-1's cover is computed (4.4.1): c_min,b from the bar, c_min,dur from the exposure and the structural class, which a
/// strong concrete and a slab take down, then Δc_dev.
#[test]
fn an_eurocode_cover_is_computed_from_the_bar_the_class_and_the_concrete() {
    let mut s = Session::new();
    let host = beam(&mut s);
    let arm = |cover: f64, d: f64, st: f64| json!({"host": host, "cover": cover, "bottom": {"count": 2, "diameter": d}, "stirrup": {"diameter": st, "spacing": 150}});
    let notes = |s: &mut Session, p: &Value, extra: Value| run(s, "reinforce", en(p, extra))["notes"].to_string();
    let xc1 = json!({"exposure": "XC1", "fck": 25, "fyk": 500});
    // Bars of 25 mm in stirrups of 8: their cover is 25 + 8, under c_min,b = 25 + 10, so the stirrups want 27 mm.
    let text = notes(&mut s, &arm(25.0, 25.0, 8.0), xc1.clone());
    assert!(text.contains("4.4.1.2") && text.contains("27 mm") && text.contains("round 25 mm ones"), "{text}");
    assert_eq!(notes(&mut s, &arm(27.0, 25.0, 8.0), xc1.clone()), "[]");
    // XC4 is 30 mm in S4; a C40 concrete takes the class down to S3, 25 mm: 35 with Δc_dev.
    let text = notes(&mut s, &arm(35.0, 16.0, 8.0), json!({"exposure": "XC4", "fck": 35, "fyk": 500}));
    assert!(text.contains("40 mm") && text.contains("S4"), "{text}");
    assert_eq!(notes(&mut s, &arm(35.0, 16.0, 8.0), json!({"exposure": "XC4", "fck": 40, "fyk": 500})), "[]");
    // An aggregate over 32 mm adds 5 mm to c_min,b: 16 + 5 + 10 − 5 = 26 mm to the stirrups.
    let text = notes(&mut s, &arm(25.0, 16.0, 5.0), json!({"exposure": "XC1", "fck": 25, "fyk": 500, "aggregate": 40}));
    assert!(text.contains("26 mm"), "{text}");
}

/// The clear distance between bars side by side is max(20 mm, k1 φ, dg + k2) (EN 1992-1-1 8.2), with the aggregate's term only
/// where `aggregate` is told.
#[test]
fn the_clear_distance_between_bars_is_checked_against_the_bar_and_the_aggregate() {
    let mut s = Session::new();
    let host = beam(&mut s);
    // Four bars of 16 mm across 140 mm inside the stirrups: 41.3 mm apart, 25.3 mm clear.
    let arm = json!({
        "host": host, "cover": 25, "bottom": {"count": 4, "diameter": 16}, "stirrup": {"diameter": 5, "spacing": 150},
        "exposure": "XC1", "fck": 25, "fyk": 500
    });
    let reply = |s: &mut Session, g: Option<f64>| {
        let mut p = en(&arm, json!({}));
        match g {
            Some(g) => p["aggregate"] = json!(g),
            None => _ = p.as_object_mut().unwrap().remove("aggregate"),
        }
        run(s, "reinforce", p)
    };
    let notes = |s: &mut Session, g: Option<f64>| reply(s, g)["notes"].to_string();
    assert_eq!(notes(&mut s, Some(16.0)), "[]");
    let text = notes(&mut s, Some(22.0));
    assert!(text.contains("EN 1992-1-1 8.2") && text.contains("25.3 mm clear") && text.contains("27.0 mm least"), "{text}");
    // Without the aggregate the rest is checked, and the reply names what wasn't, apart from the notes.
    let r = reply(&mut s, None);
    assert_eq!(r["notes"], json!([]), "{r}");
    assert_eq!(r["not_checked"], json!(["spacing's dg term (no aggregate)"]), "{r}");
    assert!(fails(&mut s, "reinforce", en(&arm, json!({"aggregate": 0}))).contains("aggregate"));
}

/// A bar run past a beam's end is anchored there: lbd = α1 lb,rqd, lb,rqd from fbd = 2.25 η1 η2 fctd (EN 1992-1-1 8.4), in
/// tension, at fyd, α2 to α5 taken as 1.
#[test]
fn bars_run_past_a_beams_end_are_checked_for_their_anchorage() {
    let mut s = Session::new();
    let host = beam(&mut s);
    let known = json!({"exposure": "XC1", "fck": 25, "fyk": 500});
    let arm = |bottom: Value, top: Option<Value>, anchor: Value| {
        let mut p = json!({"host": host, "cover": 25, "bottom": bottom, "stirrup": {"diameter": 5, "spacing": 150}, "anchor": anchor});
        if let Some(t) = top {
            p["top"] = t;
        }
        p
    };
    let notes = |s: &mut Session, p: Value| run(s, "reinforce", en(&p, known.clone()))["notes"].to_string();
    // Bars of 16 mm at the bottom of C25, in good bond: lb,rqd = 16 / 4 x 434.8 / 2.69 = 646 mm.
    let text = notes(&mut s, arm(json!({"count": 3, "diameter": 16}), None, json!({"start": 300, "end": 700})));
    assert!(text.contains("EN 1992-1-1 8.4.4") && text.contains("300 mm past the beam's start") && text.contains("646 mm"), "{text}");
    assert!(!text.contains("beam's end"), "700 mm is enough: {text}");
    // At the top of a 500 mm beam bond is poor: 645.8 / 0.7 = 922 mm.
    let text = notes(
        &mut s,
        arm(json!({"count": 3, "diameter": 16}), Some(json!({"count": 2, "diameter": 16})), json!({"start": 700, "end": 700})),
    );
    assert!(text.contains("the top bars") && text.contains("922 mm") && text.contains("poor bond"), "{text}");
    // A hook with cd over 3 φ (30 mm of side cover for 8 mm bars) is α1 = 0.7: 0.7 x 323 = 226 mm.
    let hooked = json!({"count": 2, "diameter": 8, "hook": 100});
    let text = notes(&mut s, arm(hooked.clone(), None, json!({"start": 200, "end": 230})));
    assert!(text.contains("226 mm") && text.contains("α1 0.7") && !text.contains("beam's end"), "{text}");
    // Bars flush with the ends or short of them aren't anchored past them, and nothing is said.
    assert_eq!(notes(&mut s, arm(json!({"count": 3, "diameter": 16}), None, json!({"start": 0}))), "[]");
    // Without the strengths it says so, once.
    let p = {
        let mut p = en(&arm(json!({"count": 3, "diameter": 16}), None, json!({"start": 300})), json!({"exposure": "XC1"}));
        p.as_object_mut().unwrap().remove("fck");
        p
    };
    let r = run(&mut s, "reinforce", p);
    assert!(!r["notes"].to_string().contains("fck"), "{r}");
    assert_eq!(r["not_checked"].to_string().matches("anchorage (no fck, fyk)").count(), 1, "{r}");
}

/// A column's bars run past its top lap there with the bars above, all at one section: l0 = α6 lb,rqd, α6 = 1.5 (EN 1992-1-1
/// 8.7.3); past its base they are anchored.
#[test]
fn a_columns_bars_past_its_top_are_checked_as_a_lap_and_past_its_base_as_an_anchorage() {
    let mut s = Session::new();
    let host = column(&mut s, 0.0);
    let arm = |d: f64, anchor: Value| {
        en(
            &json!({"host": host, "cover": 25, "bars": {"diameter": d, "x": 3, "y": 3}, "stirrup": {"diameter": 8, "spacing": 150}, "anchor": anchor}),
            json!({"exposure": "XC1", "fck": 25, "fyk": 500}),
        )
    };
    let text = run(&mut s, "reinforce", arm(16.0, json!({"below": 700, "above": 600})))["notes"].to_string();
    assert!(text.contains("EN 1992-1-1 8.7.3") && text.contains("600 mm past the column's top") && text.contains("969 mm"), "{text}");
    assert!(!text.contains("8.4.4"), "700 mm below is over the 646 mm lbd: {text}");
    let text = run(&mut s, "reinforce", arm(16.0, json!({"below": 400, "above": 1000})))["notes"].to_string();
    assert!(text.contains("8.4.4") && text.contains("column's base") && !text.contains("8.7.3"), "{text}");
    // Bars over 32 mm aren't lapped but in a section 1 m wide or under 80 % of their strength (8.8).
    let text = run(&mut s, "reinforce", arm(36.0, json!({"above": 2000})))["notes"].to_string();
    assert!(text.contains("EN 1992-1-1 8.8") && text.contains("over the 32 mm"), "{text}");
}

/// The library pins EN 1992-1-1:2004, and Romania's National Annex is an amendment over it that holds only what it changes:
/// a slab's Δc_dev, a column's least bar and steel and its stirrups' spacing, and a slab's bar spacing.
#[test]
fn romania_s_national_annex_is_an_amendment_over_en_1992_1_1_2004() {
    use crate::codes::Discipline;
    let structural = Discipline::Structural;
    let eurocode = crate::codes::find(structural, "eurocode").unwrap();
    assert!(eurocode.edition.contains("EN 1992-1-1:2004"), "{}", eurocode.edition);
    let ro = crate::codes::find(structural, "ro-na").expect("Romania's annex");
    assert_eq!(ro.amends, "eurocode");
    let concrete = ro.section("concrete").expect("its concrete changes");
    let mut held: Vec<&String> = concrete.keys().collect();
    held.sort();
    assert_eq!(held, ["column", "cover", "floor", "footing", "footing_net"], "only what the annex changes");

    let mut s = Session::new();
    let host = column(&mut s, 0.0);
    let col = en(
        &json!({"host": host, "cover": 25, "bars": {"diameter": 10, "x": 3, "y": 3}, "stirrup": {"diameter": 6, "spacing": 180}}),
        json!({"exposure": "XC1", "fck": 25, "fyk": 500}),
    );
    let fl = slab(&mut s, json!({}));
    let floor = en(&json!({"host": fl, "cover": 30, "bottom": {"x": {"diameter": 10, "spacing": 300}}}), json!({"exposure": "XC1"}));
    // A slab in XC1 (S3): max(10, 10, 10) + Δc_dev, 10 mm recommended and 5 in Romania.
    let thin = en(&json!({"host": fl, "cover": 15, "bottom": {"x": {"diameter": 10, "spacing": 200}}}), json!({"exposure": "XC1"}));
    let text = run(&mut s, "reinforce", thin.clone())["notes"].to_string();
    assert!(text.contains("4.4.1.2") && text.contains("20 mm"), "{text}");
    // The recommended values: 10 mm bars are over 8, 0.7 % over 0.2 %, 180 under min(20 x 10, 300, 400), 300 under min(3 h, 400).
    assert_eq!(findings(&run(&mut s, "reinforce", col.clone())), json!([]));
    assert_eq!(findings(&run(&mut s, "reinforce", floor.clone())), json!([]));
    // Held to Romania's: 12 mm least, stirrups min(15 x 10, 300) = 150 apart at most, slab bars min(2 h, 250).
    run(&mut s, "building_code", json!({"discipline": "structural", "set": "eurocode", "amendments": ["ro-na"]}));
    let text = run(&mut s, "reinforce", col)["notes"].to_string();
    assert!(text.contains("EN 1992-1-1 9.5.2") && text.contains("under the 12 mm"), "{text}");
    assert!(text.contains("9.5.3") && text.contains("= 150 mm"), "{text}");
    let text = run(&mut s, "reinforce", floor)["notes"].to_string();
    assert!(text.contains("9.3.1.1") && text.contains("250 mm"), "{text}");
    assert_eq!(findings(&run(&mut s, "reinforce", thin)), json!([]), "15 mm is Romania's 10 + 5 for a slab");
}

/// Table 4.4N's XD3 and XS3 are a step over XD2 and XS2, 5 mm in every structural class: 45 + 10 = 55 mm in S4 for a beam,
/// 40 + 10 = 50 mm in S3 for a slab or a concrete of C45/55.
#[test]
fn the_cover_for_xd3_and_xs3_is_5_mm_over_xd2_and_xs2() {
    let mut s = Session::new();
    let host = beam(&mut s);
    let arm = |cover: f64| json!({"host": host, "cover": cover, "bottom": {"count": 2, "diameter": 16}, "stirrup": {"diameter": 8, "spacing": 150}});
    let notes = |s: &mut Session, cover: f64, class: &str, fck: f64| {
        run(s, "reinforce", en(&arm(cover), json!({"exposure": class, "fck": fck, "fyk": 500})))["notes"].to_string()
    };
    for class in ["XD3", "XS3"] {
        let text = notes(&mut s, 50.0, class, 30.0);
        assert!(text.contains("4.4.1.2") && text.contains("55 mm") && text.contains(class), "{class}: {text}");
        assert!(!notes(&mut s, 55.0, class, 30.0).contains("4.4.1.2"), "{class}");
        // C45/55 takes the class down to S3: 50 mm.
        assert!(!notes(&mut s, 50.0, class, 45.0).contains("4.4.1.2"), "{class}");
    }
    for class in ["XD2", "XS2"] {
        assert!(!notes(&mut s, 50.0, class, 30.0).contains("4.4.1.2"), "{class}");
    }
    // A slab is S3: XD3 asks 50 mm.
    let fl = slab(&mut s, json!({}));
    let floor = |cover: f64| {
        en(&json!({"host": fl, "cover": cover, "bottom": {"x": {"diameter": 12, "spacing": 150}}}), json!({"exposure": "XD3"}))
    };
    let text = run(&mut s, "reinforce", floor(45.0))["notes"].to_string();
    assert!(text.contains("50 mm") && text.contains("XD3"), "{text}");
    assert!(!run(&mut s, "reinforce", floor(50.0))["notes"].to_string().contains("4.4.1.2"));
}

/// NBR 6118:2023's detailing numbers, worked out by hand from the standard, never from the code's data: fbd = η1 η2 η3 fctd,
/// fctd = 0.7 fct,m / 1.4 (8.2.5, 9.3.2.1, Table 12.1), η1 by the steel (Table 8.2: CA-50 2.25, CA-25 and CA-60 1.0), η2 = 0.7
/// in poor bond (9.3.1), lb = φ / 4 · fyd / fbd ≥ 25 φ (9.4.2.4), lb,nec = α lb ≥ max(0.3 lb, 10 φ, 100 mm) (9.4.2.5).
/// C25: fct,m = 0.3 · 25^(2/3) = 2.565 MPa, fctd = 1.282 MPa.
#[test]
fn nbr_6118_2023_anchors_a_bar_by_its_steel_its_bond_and_the_concrete() {
    let mut s = Session::new();
    let host = beam(&mut s);
    let arm = |bottom: Value, top: Option<Value>, anchor: Value, extra: Value| {
        let mut p = json!({
            "host": host, "cover": 25, "bottom": bottom, "stirrup": {"diameter": 5, "spacing": 150}, "anchor": anchor,
            "check": "NBR 6118", "aggressiveness": 1, "fck": 25, "fyk": 500
        });
        if let Some(t) = top {
            p["top"] = t;
        }
        p.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        p
    };
    let notes = |s: &mut Session, p: Value| run(s, "reinforce", p)["notes"].to_string();
    let sixteen = json!({"count": 3, "diameter": 16});
    // CA-50, 16 mm, in good bond at the bottom of a 500 mm beam: fbd = 2.25 x 1.282 = 2.886 MPa, lb = 4 x 434.8 / 2.886 = 603 mm.
    let text = notes(&mut s, arm(sixteen.clone(), None, json!({"start": 602, "end": 604}), json!({})));
    assert!(text.contains("NBR 6118 9.4.2.5") && text.contains("602 mm past the beam's start") && text.contains("603 mm"), "{text}");
    assert!(!text.contains("beam's end"), "604 mm is over 603: {text}");
    // At the top of a beam under 60 cm deep, over 30 cm from its bottom, bond is poor: 602.7 / 0.7 = 861 mm.
    let text = notes(&mut s, arm(sixteen.clone(), Some(json!({"count": 2, "diameter": 16})), json!({"start": 700, "end": 700}), json!({})));
    assert!(text.contains("the top bars") && text.contains("861 mm") && text.contains("poor bond"), "{text}");
    assert!(!text.contains("the bottom bars"), "{text}");
    // A hook with 3 φ of cover and more is α = 0.7: 8 mm bars, lb = 301 mm, 0.7 x 301.3 = 211 mm, over 0.3 lb, 10 φ and 100 mm.
    let hooked = json!({"count": 2, "diameter": 8, "hook": 100});
    let text = notes(&mut s, arm(hooked, None, json!({"start": 200, "end": 212}), json!({})));
    assert!(text.contains("211 mm") && text.contains("α1 0.7") && !text.contains("beam's end"), "{text}");
    // C90: fct,m = 2.12 ln(1 + 0.1 (90 + 8)) = 5.045 MPa, and 4 x 434.8 / 5.675 = 306 mm is under 25 φ: lb = 400 mm.
    let text = notes(&mut s, arm(sixteen.clone(), None, json!({"start": 399, "end": 401}), json!({"fck": 90})));
    assert!(text.contains("399 mm past") && text.contains("400 mm") && !text.contains("beam's end"), "{text}");
    // 5 mm bars hooked in C90: lb = 25 φ = 125 mm, 0.7 x 125 = 87.5 mm, under the 100 mm least.
    let fine = json!({"count": 2, "diameter": 5, "hook": 60});
    let text = notes(&mut s, arm(fine, None, json!({"start": 99, "end": 101}), json!({"fck": 90})));
    assert!(text.contains("99 mm past") && text.contains("lbd of 100 mm") && !text.contains("beam's end"), "{text}");
    // CA-25 bonds as a plain bar, η1 = 1.0: 10 mm at fyk 250, 2.5 x 217.4 / 1.282 = 424 mm.
    let plain = json!({"count": 3, "diameter": 10});
    let text = notes(&mut s, arm(plain.clone(), None, json!({"start": 400}), json!({"fyk": 250, "grade": "CA-25"})));
    assert!(text.contains("424 mm"), "{text}");
    // CA-60's η1 is 1.0 in the 2023 edition: 8 mm at fyk 600, 2 x 521.7 / 1.282 = 814 mm.
    let text = notes(&mut s, arm(json!({"count": 3, "diameter": 8}), None, json!({"start": 400}), json!({"fyk": 600, "grade": "CA-60"})));
    assert!(text.contains("814 mm"), "{text}");
    // The grade as a user may write it is the same steel.
    for grade in ["ca-60", "CA 60", "ca60"] {
        let text = notes(&mut s, arm(json!({"count": 3, "diameter": 8}), None, json!({"start": 400}), json!({"fyk": 600, "grade": grade})));
        assert!(text.contains("814 mm"), "{grade}: {text}");
    }
    // In a beam 330 mm deep the top bars are 292 mm over its bottom, within 30 cm of it: good bond, 603 mm.
    let t = crate::model::RunType { width: 200.0, depth: 330.0, ..Default::default() };
    s.model_mut().types.runs.entry("beam".into()).or_default().insert("Low".into(), t);
    let low = ids(&run(&mut s, "beam", json!({"points": [[0, 9000], [6000, 9000]], "type": "Low"})))[0];
    let mut p = arm(sixteen.clone(), Some(json!({"count": 2, "diameter": 16})), json!({"start": 602, "end": 700}), json!({}));
    p["host"] = json!(low);
    let text = notes(&mut s, p);
    assert!(text.contains("the top bars") && text.contains("603 mm") && text.contains("good bond") && !text.contains("poor"), "{text}");
}

/// NBR 6118:2023's laps: l0t = α0t lb ≥ max(0.3 α0t lb, 15 φ, 200 mm), α0t = 2.0 with all the bars lapped at one section (Table
/// 9.4), and no lap of a bar over 32 mm (9.5.2).
#[test]
fn nbr_6118_2023_laps_a_columns_bars_at_two_lb_and_none_over_32_mm() {
    let mut s = Session::new();
    let host = column(&mut s, 0.0);
    let arm = |d: f64, anchor: Value| {
        json!({
            "host": host, "cover": 25, "bars": {"diameter": d, "x": 3, "y": 3}, "stirrup": {"diameter": 8, "spacing": 150}, "anchor": anchor,
            "check": "NBR 6118", "aggressiveness": 1, "fck": 25, "fyk": 500
        })
    };
    // 16 mm, standing, in good bond: 2.0 x 602.7 = 1205 mm.
    let text = run(&mut s, "reinforce", arm(16.0, json!({"below": 700, "above": 1204})))["notes"].to_string();
    assert!(text.contains("NBR 6118 9.5.2.2") && text.contains("1204 mm past the column's top") && text.contains("1205 mm"), "{text}");
    assert!(text.contains("α6 2"), "{text}");
    assert_eq!(findings(&run(&mut s, "reinforce", arm(16.0, json!({"below": 700, "above": 1206})))), json!([]));
    // 32 mm laps; over it, no: the note cites 9.5.2.
    let text = run(&mut s, "reinforce", arm(32.0, json!({"above": 3000})))["notes"].to_string();
    assert!(!text.contains("over the 32 mm"), "{text}");
    // 36 mm: η3 = (132 − 36) / 100 = 0.96, lb = 9 x 434.8 / (2.886 x 0.96) = 1413 mm, l0 = 2825 mm.
    let text = run(&mut s, "reinforce", arm(36.0, json!({"above": 2800})))["notes"].to_string();
    assert!(text.contains("NBR 6118 9.5.2:") && text.contains("over the 32 mm"), "{text}");
    assert!(text.contains("2825 mm"), "{text}");
}

/// NBR 6118:2023's least clear distance between bars side by side: max(20 mm, φ, 1.2 dmax) (18.3.2.2).
#[test]
fn nbr_6118_2023_spaces_bars_by_the_bar_and_1_2_times_the_aggregate() {
    let mut s = Session::new();
    let host = beam(&mut s);
    // Four bars of 16 mm across 140 mm inside the stirrups: 25.3 mm clear.
    let arm = |g: f64| {
        json!({
            "host": host, "cover": 25, "bottom": {"count": 4, "diameter": 16}, "stirrup": {"diameter": 5, "spacing": 150},
            "check": "NBR 6118", "aggressiveness": 1, "aggregate": g
        })
    };
    // 1.2 x 21 = 25.2 mm, under 25.3; 1.2 x 22 = 26.4 mm, over it.
    assert_eq!(findings(&run(&mut s, "reinforce", arm(21.0))), json!([]));
    let text = run(&mut s, "reinforce", arm(22.0))["notes"].to_string();
    assert!(text.contains("NBR 6118 18.3.2.2") && text.contains("25.3 mm clear") && text.contains("26.4 mm least"), "{text}");
}

/// NBR 6118:2023 limits a skin bar's spacing to 20 cm, with no d/3 (17.3.5.2.3), and a beam stirrup's limits are 18.3.3.2's.
#[test]
fn nbr_6118_2023_skin_bars_are_200_mm_apart_at_most_with_no_d_over_3() {
    let mut s = Session::new();
    let t = crate::model::RunType { width: 200.0, depth: 750.0, ..Default::default() };
    s.model_mut().types.runs.entry("beam".into()).or_default().insert("Skin".into(), t);
    let host = ids(&run(&mut s, "beam", json!({"points": [[0, 8000], [6000, 8000]], "type": "Skin"})))[0];
    let arm = |spacing: f64| {
        json!({
            "host": host, "cover": 25, "bottom": {"count": 3, "diameter": 16}, "top": {"count": 2, "diameter": 12.5},
            "stirrup": {"diameter": 5, "spacing": 150}, "skin": {"diameter": 16, "spacing": spacing}, "check": "NBR 6118"
        })
    };
    // The web between the bars' centres, 750 − 74.25 = 675.75 mm, in three gaps of 225 mm: over 200.
    let text = run(&mut s, "reinforce", arm(300.0))["notes"].to_string();
    assert!(text.contains("NBR 6118 17.3.5.2.3") && text.contains("225 mm apart") && text.contains("over the 200 mm most"), "{text}");
    assert!(!text.contains("d/"), "{text}");
    assert_eq!(findings(&run(&mut s, "reinforce", arm(200.0))), json!([]));
}

/// A project pinned to NBR 6118:2014 keeps its rules: skin bars at most d/3 apart, and no bond, anchorage or lap.
#[test]
fn a_project_pinned_to_nbr_6118_2014_keeps_that_editions_rules() {
    use crate::codes::Discipline;
    let mut s = Session::new();
    let r = run(&mut s, "building_code", json!({"discipline": "structural", "set": "nbr-6118"}));
    assert_eq!(r["editions"], json!({"nbr-6118": "2023"}), "{r}");
    s.model_mut().codes.structural.editions.insert("nbr-6118".into(), "2014".into());
    assert_eq!(s.model.codes.editions_gone(Discipline::Structural), []);
    assert_eq!(s.model.codes.find(Discipline::Structural, "nbr-6118").map(|c| c.edition.as_str()), Some("2014"));
    let t = crate::model::RunType { width: 200.0, depth: 750.0, ..Default::default() };
    s.model_mut().types.runs.entry("beam".into()).or_default().insert("Skin".into(), t);
    let host = ids(&run(&mut s, "beam", json!({"points": [[0, 8000], [6000, 8000]], "type": "Skin"})))[0];
    let r = run(
        &mut s,
        "reinforce",
        json!({
            "host": host, "cover": 25, "bottom": {"count": 3, "diameter": 16}, "top": {"count": 2, "diameter": 12.5},
            "stirrup": {"diameter": 5, "spacing": 150}, "skin": {"diameter": 16, "spacing": 300}, "anchor": {"start": 100},
            "check": "NBR 6118", "aggressiveness": 1, "fck": 25, "fyk": 500
        }),
    );
    let text = r["notes"].to_string();
    assert!(text.contains("225 mm apart, over the d/3 or 200 mm limit"), "{r}");
    assert!(!text.contains("lbd") && r["not_checked"].to_string().contains("anchorage"), "{r}");
    // Its amendments changed, it keeps 2014; chosen again, it takes the edition in force.
    let r = run(&mut s, "building_code", json!({"discipline": "structural", "amendments": []}));
    assert_eq!(r["editions"], json!({"nbr-6118": "2014"}), "{r}");
    let r = run(&mut s, "building_code", json!({"discipline": "structural", "set": "nbr-6118"}));
    assert_eq!(r["editions"], json!({"nbr-6118": "2023"}), "{r}");
}

/// NBR 6118:2023's slab bars (20.1): the main ones at most min(2 h, 20 cm) apart, the secondary ones at most 33 cm and at least
/// 20 % of the main ones. The lighter layer of a face is taken as secondary, and the reply says so where that matters.
#[test]
fn nbr_6118_2023_lets_a_slabs_secondary_bars_go_to_33_cm_and_asks_20_percent_of_the_main_ones() {
    let mut s = Session::new();
    let fl = slab(&mut s, json!({}));
    let arm = |y: Value| json!({"host": fl, "cover": 20, "check": "NBR 6118", "aggressiveness": 1, "bottom": {"x": {"diameter": 10, "spacing": 100}, "y": y}});
    // 10 mm at 100 across 2950 mm is 30 gaps of 98.3 mm, 799 mm2/m. 8 mm at 300 across 3952 mm is 282 mm, 178 mm2/m, 22 %:
    // secondary, and 282 is under 330.
    let r = run(&mut s, "reinforce", arm(json!({"diameter": 8, "spacing": 300})));
    assert_eq!(findings(&r), json!([]), "{r}");
    let skipped = r["not_checked"].to_string();
    assert!(skipped.contains("bottom y bars") && skipped.contains("taken as secondary"), "{r}");
    // 8 mm at 340 is 12 gaps of 329 mm: under 330, but 153 mm2/m is 19 %, under 20 %.
    let text = run(&mut s, "reinforce", arm(json!({"diameter": 8, "spacing": 340})))["notes"].to_string();
    assert!(text.contains("NBR 6118 20.1") && text.contains("under 20 % of the bottom x bars'"), "{text}");
    assert!(!text.contains("most for secondary"), "{text}");
    // 10 mm at 330 is 329 mm, 30 %: nothing to say.
    assert_eq!(findings(&run(&mut s, "reinforce", arm(json!({"diameter": 10, "spacing": 330})))), json!([]));
    // Over 330 mm, a note: 10 mm at 400 is 3950 mm in 10 gaps, 395 mm apart (and 199 mm2/m, 25 %).
    let text = run(&mut s, "reinforce", arm(json!({"diameter": 10, "spacing": 400})))["notes"].to_string();
    assert!(text.contains("NBR 6118 20.1") && text.contains("395 mm apart, over the 330 mm most for secondary bars"), "{text}");
    assert!(!text.contains("under 20 %"), "{text}");
    // The heavier layer is the main one: 16 mm at 282 against 10 mm at 148 (713 and 532 mm2/m) is over the 200 mm most.
    let r = run(
        &mut s,
        "reinforce",
        json!({"host": fl, "cover": 20, "check": "NBR 6118", "aggressiveness": 1, "bottom": {"x": {"diameter": 10, "spacing": 150}, "y": {"diameter": 16, "spacing": 300}}}),
    );
    let text = r["notes"].to_string();
    assert!(text.contains("the bottom y bars are") && text.contains("over the 200 mm most"), "{r}");
    // Two layers alike are both main ones: a square slab with 8 mm at 250 both ways, 246 mm apart each.
    let square = run(&mut s, "floor", json!({"boundary": [[0, 10000], [3000, 10000], [3000, 13000], [0, 13000]]}))["id"].as_u64().unwrap();
    let mesh = json!({"diameter": 8, "spacing": 250});
    let r = run(
        &mut s,
        "reinforce",
        json!({"host": square, "cover": 20, "check": "NBR 6118", "aggressiveness": 1, "bottom": {"x": mesh, "y": mesh}}),
    );
    let text = r["notes"].to_string();
    assert!(text.contains("the bottom x bars are 246 mm apart") && text.contains("the bottom y bars are 246 mm apart"), "{r}");
    assert!(!r["not_checked"].to_string().contains("secondary"), "{r}");
    // A narrow hole between two y bars cuts three x bars in two: the layers are still alike, and both still main ones.
    let holed = slab(
        &mut s,
        json!({"boundary": [[0, 20000], [3000, 20000], [3000, 23000], [0, 23000]], "openings": [[[110, 20200], [140, 20200], [140, 20820], [110, 20820]]]}),
    );
    let r = run(
        &mut s,
        "reinforce",
        json!({"host": holed, "cover": 20, "check": "NBR 6118", "aggressiveness": 1, "bottom": {"x": mesh, "y": mesh}}),
    );
    assert_eq!((on(&s, holed, "bottom x").len(), on(&s, holed, "bottom y").len()), (16, 13), "{r}");
    let text = r["notes"].to_string();
    assert!(text.contains("the bottom x bars are 246 mm apart") && text.contains("the bottom y bars are 246 mm apart"), "{r}");
    assert!(!r["not_checked"].to_string().contains("secondary"), "{r}");
    // One layer alone is a main one.
    let text = run(
        &mut s,
        "reinforce",
        json!({"host": fl, "cover": 20, "check": "NBR 6118", "aggressiveness": 1, "bottom": {"x": {"diameter": 8, "spacing": 300}}}),
    )["notes"]
        .to_string();
    assert!(text.contains("the bottom x bars are") && text.contains("over the 200 mm most"), "{text}");
}

/// A code without the detailing rules skips their checks and says so in `not_checked`, not in the notes, which hold a dialog
/// open: a project's own code with NBR 6118's limits and none of them.
#[test]
fn a_code_without_detailing_rules_skips_them_in_not_checked() {
    use crate::codes::{BuildingCode, Discipline};
    let mut s = Session::new();
    let mut concrete = crate::codes::find(Discipline::Structural, "nbr-6118").unwrap().section("concrete").unwrap().clone();
    for k in ["bond", "anchorage", "lap", "spacing"] {
        concrete.remove(k);
    }
    concrete.insert("standard".into(), json!("Bare 1"));
    let mut own = BuildingCode { code: "bare".into(), name: "Bare".into(), discipline: Discipline::Structural, ..BuildingCode::default() };
    own.sections.insert("concrete".into(), Value::Object(concrete));
    s.model_mut().codes.own.push(own);
    let host = beam(&mut s);
    let arm = json!({
        "host": host, "cover": 30, "check": "Bare 1", "aggressiveness": 1, "fck": 25, "fyk": 500,
        "bottom": {"count": 3, "diameter": 16}, "stirrup": {"diameter": 5, "spacing": 150}, "anchor": {"start": 300, "end": 300}
    });
    let r = run(&mut s, "reinforce", arm);
    assert_eq!(r["notes"], json!([]), "{r}");
    assert_eq!(r["not_checked"], json!(["spacing (no `spacing` rules)", "anchorage (no `bond` and `anchorage` rules)"]), "{r}");
}

/// A grade written as the code writes it is that grade, even where another spelled alike says otherwise: a project's own code
/// with NBR 6118's numbers and `CA60` bonding as ribbed steel next to `CA-60`, indented.
#[test]
fn a_grade_spelled_as_the_code_has_it_wins_over_one_alike() {
    use crate::codes::{BuildingCode, Discipline};
    let mut s = Session::new();
    let mut concrete = crate::codes::find(Discipline::Structural, "nbr-6118").unwrap().section("concrete").unwrap().clone();
    concrete["bond"]["grades"]["CA60"] = json!("ribbed");
    concrete.insert("standard".into(), json!("Twin 1"));
    let mut own = BuildingCode { code: "twin".into(), name: "Twin".into(), discipline: Discipline::Structural, ..BuildingCode::default() };
    own.sections.insert("concrete".into(), Value::Object(concrete));
    s.model_mut().codes.own.push(own);
    let host = beam(&mut s);
    let arm = |grade: &str| {
        json!({
            "host": host, "cover": 25, "check": "Twin 1", "aggressiveness": 1, "fck": 25, "fyk": 600, "grade": grade,
            "bottom": {"count": 3, "diameter": 8}, "stirrup": {"diameter": 5, "spacing": 150}, "anchor": {"start": 300}
        })
    };
    // Indented, η1 1.0: 2 x 521.7 / 1.282 = 814 mm. Ribbed, η1 2.25: 362 mm.
    let text = run(&mut s, "reinforce", arm("CA-60"))["notes"].to_string();
    assert!(text.contains("814 mm"), "{text}");
    let text = run(&mut s, "reinforce", arm("CA60"))["notes"].to_string();
    assert!(text.contains("362 mm"), "{text}");
}

/// A slab's secondary limits go together, the share a fraction; a beam's d / `skin_spacing_d` only with the other skin rules.
#[test]
fn a_concrete_section_with_half_a_rule_is_refused() {
    use crate::codes::Section;
    use crate::reinforce::norm::ConcreteRules;
    let base = crate::codes::find(crate::codes::Discipline::Structural, "nbr-6118").unwrap().section("concrete").unwrap().clone();
    let read = |change: &dyn Fn(&mut Value)| {
        let mut v = Value::Object(base.clone());
        change(&mut v);
        serde_json::from_value::<ConcreteRules>(v).unwrap().check()
    };
    assert!(read(&|_| {}).is_ok());
    assert!(read(&|v| _ = v["floor"].as_object_mut().unwrap().remove("secondary_share")).unwrap_err().contains("go together"));
    assert!(read(&|v| v["floor"]["secondary_share"] = json!(1.5)).unwrap_err().contains("fraction"));
    assert!(read(&|v| v["beam"]["skin_spacing_d"] = json!(3.0)).is_ok(), "the 2014 edition's d/3 still reads");
    let lone = |v: &mut Value| {
        let b = v["beam"].as_object_mut().unwrap();
        for k in ["skin_from_depth", "skin_ratio", "skin_spacing_max"] {
            b.remove(k);
        }
        b.insert("skin_spacing_d".into(), json!(3.0));
    };
    assert!(read(&lone).unwrap_err().contains("skin"));
}
