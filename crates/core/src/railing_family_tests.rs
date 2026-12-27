//! Posts and balusters shaped by families: a made-up turned baluster whose top block takes up the height it is asked for.

use serde_json::{Value, json};

use crate::engine::Session;
use crate::geom::P2;
use crate::model::{Element, Model, RailingPartKind};
use crate::railings::{self, Part, Piece};
use crate::view3d::P3;

fn run(s: &mut Session, id: &str, p: Value) -> Value {
    s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"))
}

fn fails(s: &mut Session, id: &str, p: Value) -> String {
    s.execute(id, &p).err().unwrap_or_else(|| panic!("{id} {p} should be refused")).to_string()
}

/// A square base 150 high, a turning from 150 to 550, and a square block from there up to `Height`.
fn turned(name: &str, half: f64) -> Value {
    let line = |a: [f64; 2], b: [f64; 2]| json!({"start": a, "end": b});
    let square = json!([[-half, -half], [half, -half], [half, half], [-half, half]]);
    let turning = [[0.0, 150.0], [half * 0.9, 150.0], [half * 0.5, 350.0], [half * 0.9, 550.0], [0.0, 550.0]];
    let mut sketch: Vec<Value> = (0..turning.len()).map(|i| line(turning[i], turning[(i + 1) % turning.len()])).collect();
    sketch.push(json!({"start": [0.0, 150.0], "end": [0.0, 550.0], "axis": true}));
    json!({"name": name, "category": "baluster",
        "parameters": [{"name": "Height", "value": 900}],
        "types": {"Std": {}},
        "forms": [
            {"profile": square, "from": 0, "to": 150},
            {"plane": "xz", "sketch": sketch, "from": 0, "to": 360},
            {"profile": square, "from": 550, "to": "Height"}]})
}

fn session() -> Session {
    let mut s = Session::new();
    run(&mut s, "family", turned("Turned", 16.0));
    run(&mut s, "family", turned("Newel", 45.0));
    run(
        &mut s,
        "type",
        json!({"category": "railing", "name": "T", "rails": [{"name": "Top", "width": 100, "depth": 60, "height": 900}],
        "posts": [
            {"name": "Newel", "kind": "post", "spacing": 0, "family": {"family": "Newel", "type": "Std"}, "top_offset": 150},
            {"name": "Baluster", "kind": "baluster", "spacing": 110, "top": "Top", "grows": "top",
                "family": {"family": "Turned", "type": "Std"}}]}),
    );
    s
}

fn railing(s: &mut Session, p: Value) -> (u64, Value) {
    let out = run(s, "railing", p);
    (out["ids"][0].as_u64().unwrap(), out)
}

fn stair(s: &mut Session) -> (u64, Value) {
    let st = run(s, "stair", json!({"start": [0, 0], "end": [4000, 0], "width": 1000}))["id"].clone();
    railing(s, json!({"host": st, "side": "left", "type": "T"}))
}

fn parts(s: &Session, id: u64) -> Vec<Part> {
    let Some(Element::Railing(rl)) = s.model.elements.get(id) else { panic!("no railing {id}") };
    railings::parts(&s.model, rl)
}

/// Each baluster's triangles, all its forms' together.
fn balusters(all: &[Part]) -> Vec<Vec<[P3; 3]>> {
    let mut out: Vec<(usize, Vec<[P3; 3]>)> = Vec::new();
    for p in all.iter().filter(|p| p.at.kind == RailingPartKind::Baluster) {
        let Piece::Upright(u) = &p.piece else { panic!("shaped by its family: {:?}", p.piece) };
        match out.iter_mut().find(|(i, _)| *i == p.at.index) {
            Some((_, t)) => t.extend(u.mesh().0),
            None => out.push((p.at.index, u.mesh().0)),
        }
    }
    out.into_iter().map(|(_, t)| t).collect()
}

fn heights(t: &[[P3; 3]]) -> (f64, f64) {
    t.iter().flatten().fold((f64::MAX, f64::MIN), |(lo, hi), p| (lo.min(p[2]), hi.max(p[2])))
}

#[test]
fn a_turned_baluster_keeps_its_turning_and_its_top_block_takes_up_the_height() {
    let mut s = session();
    let (id, out) = stair(&mut s);
    assert!(out.get("warnings").is_none(), "{out}");
    let all = balusters(&parts(&s, id));
    assert!(all.len() > 10, "{}", all.len());
    let mut tall: Vec<i64> = Vec::new();
    for b in &all {
        let (lo, hi) = heights(b);
        tall.push((hi - lo).round() as i64);
        // The turning's narrowest is 350 over its foot, however tall the baluster is.
        let x = b.iter().flatten().map(|p| p[0]).fold((f64::MAX, f64::MIN), |(a, z), x| (a.min(x), z.max(x)));
        let mid = (x.0 + x.1) / 2.0;
        let waist: Vec<f64> = b.iter().flatten().filter(|p| (p[2] - lo - 350.0).abs() < 0.01).map(|p| (p[0] - mid).abs()).collect();
        assert!(!waist.is_empty(), "a turning at its own height");
        assert!(waist.iter().all(|r| *r <= 8.01), "{waist:?}");
    }
    tall.sort_unstable();
    tall.dedup();
    assert!(tall.len() > 1, "balusters on one tread are of different heights: {tall:?}");
}

#[test]
fn a_baluster_under_a_sloped_rail_leaves_no_gap_at_either_side() {
    let mut s = session();
    let (id, _) = stair(&mut s);
    let all = parts(&s, id);
    let Some(Piece::Sweep { path, .. }) = all.iter().find(|p| p.at.kind == RailingPartKind::Rail).map(|p| &p.piece) else { panic!() };
    // The rail's underside over `x`: its middle less half its depth, the section square to its slope.
    let under = |x: f64| {
        let w = path.windows(2).find(|w| x >= w[0][0] - 1e-6 && x <= w[1][0] + 1e-6 && w[1][0] - w[0][0] > 1.0)?;
        let k = (w[1][2] - w[0][2]) / (w[1][0] - w[0][0]);
        Some(w[0][2] + (x - w[0][0]) * k - 30.0 * (1.0 + k * k).sqrt())
    };
    let mut checked = 0;
    for b in balusters(&all) {
        let (_, top) = heights(&b);
        for x in b.iter().flatten().map(|p| p[0]) {
            if let Some(z) = under(x) {
                assert!(top >= z - 0.01, "at {x}: its top {top} is under the rail's underside {z}");
                assert!(top <= z + 60.0, "at {x}: its top {top} comes out through the rail over {z}");
                checked += 1;
            }
        }
    }
    assert!(checked > 100);
}

#[test]
fn every_form_is_closed_and_a_height_is_built_once() {
    let mut s = session();
    let (id, _) = railing(&mut s, json!({"path": [[0, 0], [5000, 0]], "level": "Level 1", "type": "T"}));
    let all = parts(&s, id);
    for p in &all {
        let Piece::Upright(u) = &p.piece else { continue };
        let mut edges: std::collections::HashMap<[[i64; 3]; 2], i32> = Default::default();
        for t in u.mesh().0 {
            let q = t.map(|p| p.map(|x| (x * 1000.0).round() as i64));
            for (a, b) in [(0, 1), (1, 2), (2, 0)] {
                let (a, b) = (q[a], q[b]);
                *edges.entry(if a < b { [a, b] } else { [b, a] }).or_default() += if a < b { 1 } else { -1 };
            }
        }
        assert!(edges.values().all(|n| *n == 0), "closed");
    }
    // Drawn again, nothing is built again.
    let before = crate::component_geometry::builds();
    parts(&s, id);
    assert_eq!(crate::component_geometry::builds(), before);
}

#[test]
fn a_height_changed_by_hand_builds_the_baluster_again() {
    let mut s = session();
    let (id, _) = railing(&mut s, json!({"path": [[0, 0], [5000, 0]], "level": "Level 1", "type": "T"}));
    let Some(Element::Railing(rl)) = s.model.elements.get(id).cloned() else { panic!() };
    let mut rl = rl;
    let at = parts(&s, id).iter().find(|p| p.at.kind == RailingPartKind::Baluster).unwrap().at.clone();
    rl.parts.push(crate::model::RailingPartEdit { at: at.clone(), height: Some(700.0), ..Default::default() });
    let one: Vec<Part> = railings::parts(&s.model, &rl).into_iter().filter(|p| p.at == at).collect();
    let b = balusters(&one);
    assert_eq!((one.len(), b.len()), (3, 1));
    let (lo, hi) = heights(&b[0]);
    assert!((hi - lo - 700.0).abs() < 0.11, "{lo} to {hi}");
    assert!(b[0].iter().flatten().any(|p| (p[2] - lo - 350.0).abs() < 0.01), "its turning where it was");
}

#[test]
fn a_height_by_hand_its_family_can_t_be_built_at_is_drawn_plain_and_said() {
    let mut s = session();
    let (id, _) = railing(&mut s, json!({"path": [[0, 0], [5000, 0]], "level": "Level 1", "type": "T"}));
    let part = json!({"kind": "baluster", "name": "Baluster", "index": 5});
    let of =
        |s: &Session| parts(s, id).into_iter().filter(|p| p.at.index == 5 && p.at.kind == RailingPartKind::Baluster).collect::<Vec<_>>();
    // Its base and its turning end at 550.
    for h in [300.0, 549.0] {
        let out = run(&mut s, "railing_part", json!({"id": id, "part": part, "height": h}));
        assert!(out["warnings"][0].as_str().is_some_and(|w| w.contains("1 of") && w.contains("drawn plain")), "{out}");
        let one = of(&s);
        let [Part { piece: Piece::Prism(ring, bottom, top), .. }] = one.as_slice() else { panic!("{one:?}") };
        assert!((top.at(ring[0]) - bottom.at(ring[0]) - h).abs() < 0.01, "{one:?}");
        assert!((ring[0].dist(ring[1]) - 32.0).abs() < 0.01, "as wide as its family: {ring:?}");
    }
    let out = run(&mut s, "railing_part", json!({"id": id, "part": part, "height": 700}));
    assert!(out["warnings"].is_null(), "{out}");
    assert!(of(&s).iter().all(|p| matches!(p.piece, Piece::Upright(_))), "its family again");
}

#[test]
fn what_doesnt_fit_is_said() {
    let mut s = session();
    let ty = |family: &str, height: f64| {
        json!({"category": "railing", "name": "T", "rails": [{"name": "Top", "width": 100, "depth": 60, "height": height}],
        "posts": [{"name": "B", "kind": "baluster", "spacing": 110, "top": "Top", "family": {"family": family, "type": "Std"}}]})
    };
    // Shorter than its base and its turning.
    run(&mut s, "type", ty("Turned", 400.0));
    let path = json!({"path": [[0, 0], [2000, 0]], "level": "Level 1", "type": "T"});
    let (_, out) = railing(&mut s, path.clone());
    assert!(out["warnings"].to_string().contains("shaped by a family"), "{out}");
    // Without a `Height` it stays as it is drawn, and doesn't reach.
    run(
        &mut s,
        "family",
        json!({"name": "Stub", "category": "baluster", "types": {"Std": {}},
            "forms": [{"profile": [[-10, -10], [10, -10], [10, 10], [-10, 10]], "from": 0, "to": 500}]}),
    );
    run(&mut s, "type", ty("Stub", 900.0));
    let (id, out) = railing(&mut s, path);
    assert!(out["warnings"].to_string().contains("`Height`"), "{out}");
    let (lo, hi) = heights(&balusters(&parts(&s, id))[0]);
    assert!((hi - lo - 500.0).abs() < 1e-6);
}

#[test]
fn a_type_names_a_baluster_family_and_its_type() {
    let mut s = session();
    run(&mut s, "family", json!({"name": "Box", "category": "generic", "types": {"Box": {}}}));
    run(&mut s, "family", json!({"name": "Empty", "category": "baluster", "types": {"Std": {}}}));
    let ty = |f: Value| {
        json!({"category": "railing", "name": "U", "height": 900,
        "posts": [{"name": "B", "kind": "baluster", "spacing": 110, "family": f}]})
    };
    for (f, why) in [
        (json!({"family": "Nope", "type": "Std"}), "no family `Nope`"),
        (json!({"family": "Box", "type": "Box"}), "isn't a baluster family"),
        (json!({"family": "Turned", "type": "Big"}), "no type `Big`"),
        (json!({"family": "Empty", "type": "Std"}), "no solid form"),
    ] {
        let e = fails(&mut s, "type", ty(f));
        assert!(e.contains(why), "{e}");
    }
    let e = fails(&mut s, "component", json!({"family": "Turned", "at": [0, 0], "level": "Level 1"}));
    assert!(e.contains("isn't placed on its own"), "{e}");
}

#[test]
fn renamed_edited_and_undone_the_railing_follows_its_family() {
    let mut s = session();
    let (id, _) = railing(&mut s, json!({"path": [[0, 0], [2000, 0]], "level": "Level 1", "type": "T"}));
    let wide = |s: &Session| {
        let b = balusters(&parts(s, id)).remove(0);
        let y = b.iter().flatten().map(|p| p[1]).fold((f64::MAX, f64::MIN), |(a, z), y| (a.min(y), z.max(y)));
        (y.1 - y.0).round()
    };
    assert_eq!(wide(&s), 32.0);
    run(&mut s, "family", json!({"name": "Turned", "rename": "Spindle"}));
    assert_eq!(s.model.types.railing["T"].posts[1].family.as_ref().unwrap().family, "Spindle");
    assert_eq!(wide(&s), 32.0);
    run(&mut s, "family", turned("Spindle", 20.0));
    assert_eq!(wide(&s), 40.0);
    run(&mut s, "undo", json!({}));
    assert_eq!(wide(&s), 32.0);
    // A file holds it and gives it back.
    let (back, left_out) = crate::model::Model::read(&s.model.to_json().unwrap()).unwrap();
    assert!(left_out.is_empty(), "{left_out:?}");
    assert_eq!(back.types.railing["T"], s.model.types.railing["T"]);
}

#[test]
fn a_railing_clears_its_newels_by_what_the_family_builds() {
    let mut s = session();
    let (id, _) = railing(&mut s, json!({"path": [[0, 0], [2000, 0]], "level": "Level 1", "type": "T"}));
    let t = railings::profiled(&s.model, &s.model.types.railing["T"]).0;
    assert_eq!((t.posts[0].width.round(), t.posts[0].depth.round()), (90.0, 90.0));
    // The plan draws each where it stands, along the railing.
    let all = parts(&s, id);
    let Some(Piece::Upright(u)) = all.iter().find(|p| p.at.kind == RailingPartKind::Post).map(|p| &p.piece) else { panic!() };
    assert!(crate::geom::contains(&u.outline(), P2(1.0, 1.0)));
}

#[test]
fn ifc_carries_the_turned_shape() {
    let mut s = session();
    railing(&mut s, json!({"path": [[0, 0], [1000, 0]], "level": "Level 1", "type": "T"}));
    let text = crate::ifc::export(&s.model);
    assert!(text.contains("IFCTRIANGULATEDFACESET"), "its own shape, not a box");
    assert!(text.contains("'BALUSTER'"));
}

#[test]
fn the_newels_at_the_start_and_the_end_may_be_others() {
    let mut s = session();
    run(&mut s, "family", turned("Foot", 60.0));
    let post = |extra: Value| {
        let mut p = json!({"name": "Newel", "kind": "post", "spacing": 1000, "family": {"family": "Newel", "type": "Std"}});
        p.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        json!({"category": "railing", "name": "T", "posts": [p]})
    };
    run(
        &mut s,
        "type",
        post(json!({"start_family": {"family": "Foot", "type": "Std"}, "end_family": {"family": "Turned", "type": "Std"}})),
    );
    let (id, _) = railing(&mut s, json!({"path": [[0, 0], [3000, 0]], "level": "Level 1", "type": "T"}));
    let shaped = |s: &Session| -> Vec<String> {
        let mut out: Vec<(usize, String)> = parts(s, id)
            .iter()
            .filter(|p| p.at.kind == RailingPartKind::Post)
            .filter_map(|p| match &p.piece {
                Piece::Upright(u) => Some((p.at.index, u.family.family.clone())),
                _ => None,
            })
            .collect();
        out.dedup();
        out.into_iter().map(|(_, f)| f).collect()
    };
    assert_eq!(shaped(&s), ["Foot", "Newel", "Newel", "Turned"]);
    run(&mut s, "family", json!({"name": "Foot", "rename": "Base"}));
    assert_eq!(shaped(&s), ["Base", "Newel", "Newel", "Turned"]);
    let mut b = post(json!({"start_family": {"family": "Base", "type": "Std"}, "kind": "baluster"}));
    b["name"] = json!("U");
    b["height"] = json!(900);
    let e = fails(&mut s, "type", b);
    assert!(e.contains("only a post"), "{e}");
}

/// What turned balusters and newels look like on a stair: `BIMCRAFT_RAILING_FAMILIES=<folder>` writes pictures of them.
#[test]
fn railing_family_shots() {
    let Ok(folder) = std::env::var("BIMCRAFT_RAILING_FAMILIES") else { return };
    std::fs::create_dir_all(&folder).unwrap();
    // A square foot, rings, a vase and a taper, and a square head: half as wide as `h`, its turning `t` high from `b`.
    let spindle = |name: &str, h: f64, b: f64, t: f64, cap: bool| {
        let shape = [
            (0.0, 0.0),
            (0.95, 0.0),
            (0.6, 0.03),
            (0.6, 0.05),
            (0.9, 0.06),
            (0.95, 0.08),
            (0.9, 0.10),
            (0.55, 0.11),
            (0.5, 0.14),
            (0.75, 0.2),
            (0.92, 0.28),
            (0.95, 0.34),
            (0.85, 0.42),
            (0.62, 0.55),
            (0.48, 0.75),
            (0.44, 0.88),
            (0.75, 0.9),
            (0.8, 0.92),
            (0.75, 0.94),
            (0.5, 0.96),
            (0.95, 1.0),
            (0.0, 1.0),
        ];
        let at = |(x, z): (f64, f64)| json!([x * h, b + z * t]);
        let mut sketch: Vec<Value> =
            (0..shape.len()).map(|i| json!({"start": at(shape[i]), "end": at(shape[(i + 1) % shape.len()])})).collect();
        sketch.push(json!({"start": [0, b], "end": [0, b + t], "axis": true}));
        let square = |k: f64| json!([[-k, -k], [k, -k], [k, k], [-k, k]]);
        let mut forms = vec![
            json!({"profile": square(h), "from": 0, "to": b}),
            json!({"plane": "xz", "sketch": sketch, "from": 0, "to": 360}),
            json!({"profile": square(h), "from": b + t, "to": if cap { json!("Height - 40") } else { json!("Height") }}),
        ];
        if cap {
            forms.push(json!({"profile": square(h * 1.25), "from": "Height - 40", "to": "Height"}));
        }
        json!({"name": name, "category": "baluster", "parameters": [{"name": "Height", "value": 1000}], "types": {"Std": {}},
            "forms": forms})
    };
    let mut s = Session::new();
    run(&mut s, "material", json!({"name": "Paint", "color": [236, 232, 222]}));
    run(&mut s, "material", json!({"name": "Oak", "color": [150, 104, 62]}));
    run(&mut s, "family", spindle("Spindle", 17.0, 130.0, 440.0, false));
    run(&mut s, "family", spindle("Newel", 48.0, 260.0, 520.0, true));
    run(&mut s, "family", spindle("Foot Newel", 60.0, 330.0, 520.0, true));
    let of = |f: &str| json!({"family": f, "type": "Std"});
    run(
        &mut s,
        "type",
        json!({"category": "railing", "name": "Turned", "rails": [{"name": "Top", "width": 64, "depth": 56, "height": 900, "material": "Oak"}],
        "posts": [
            {"name": "Newel", "kind": "post", "spacing": 0, "skip_landings": true, "family": of("Newel"), "start_family": of("Foot Newel"),
             "top_offset": 180, "material": "Paint"},
            {"name": "Baluster", "kind": "baluster", "spacing": 125, "top": "Top", "family": of("Spindle"), "material": "Paint"}]}),
    );
    for (name, stair, eye, target) in [
        ("straight", json!({"start": [0, 0], "end": [4000, 0], "width": 1000}), [-1500.0, -4200.0, 2300.0], [1700.0, 0.0, 1500.0]),
        ("foot", json!({"start": [0, 0], "end": [4000, 0], "width": 1000}), [-700.0, -1700.0, 1300.0], [500.0, -300.0, 750.0]),
    ] {
        let st = run(&mut s, "stair", stair)["id"].clone();
        let made = run(&mut s, "railing", json!({"host": st, "type": "Turned"}));
        assert!(made.get("warnings").is_none(), "{made}");
        run(&mut s, "camera", json!({"view": "{3D}", "eye": eye, "target": target, "lens": 50}));
        let out = std::path::Path::new(&folder).join(format!("{name}.png"));
        run(&mut s, "render", json!({"view": "{3D}", "path": out, "width": 1600, "height": 1200}));
        run(&mut s, "undo", json!({}));
        run(&mut s, "undo", json!({}));
        run(&mut s, "undo", json!({}));
    }
    // Three to a tread over a cut stringer, the oak treads returned over it.
    run(
        &mut s,
        "type",
        json!({"category": "stair", "name": "Cut", "construction": "stringers", "tread_thickness": 12, "riser_thickness": 19,
            "stringer_width": 38, "stringer_depth": 286, "right_stringer": "open", "tread_cover": 27, "cover_nosing": 32,
            "finish_profile": "bullnose", "nosing_return": 32, "nosing_cove": 20, "material": "Paint", "cover_material": "Oak"}),
    );
    let mut posts = s.model.types.railing.get("Turned").map(|t| json!(t.posts)).unwrap();
    for (k, v) in [("per_tread", json!(3)), ("offset", json!(31))] {
        posts[1][k] = v;
    }
    posts[0]["offset"] = json!(31);
    let rails = json!([{"name": "Top", "width": 64, "depth": 56, "height": 900, "offset": 31, "material": "Oak"}]);
    run(&mut s, "type", json!({"category": "railing", "name": "Three", "rails": rails, "posts": posts}));
    let st = run(&mut s, "stair", json!({"start": [0, 0], "end": [4000, 0], "width": 1000, "type": "Cut"}))["id"].clone();
    run(&mut s, "railing", json!({"host": st, "side": "right", "type": "Three", "flip": true}));
    // As a building model too, to check with IfcOpenShell.
    run(&mut s, "export", json!({"format": "ifc4", "path": std::path::Path::new(&folder).join("open.ifc")}));
    for (name, eye, target) in [
        ("open", [500.0, -4200.0, 2000.0], [2000.0, 0.0, 1450.0]),
        ("return", [450.0, -1700.0, 1150.0], [900.0, -480.0, 640.0]),
        ("under", [2100.0, -1500.0, 700.0], [1500.0, -480.0, 900.0]),
    ] {
        run(&mut s, "camera", json!({"view": "{3D}", "eye": eye, "target": target, "lens": 50}));
        let out = std::path::Path::new(&folder).join(format!("{name}.png"));
        run(&mut s, "render", json!({"view": "{3D}", "path": out, "width": 1600, "height": 1200}));
    }
}

/// A plain railing of 20 mm balusters, `per` on each tread, on a straight stair; its line's parts.
fn per_tread(per: u32, posts: Value, extra: Value) -> (Session, Vec<f64>) {
    let mut s = Session::new();
    let mut all = posts.as_array().unwrap().clone();
    all.push(json!({"name": "B", "kind": "baluster", "width": 20, "spacing": 120, "per_tread": per, "top": "Top"}));
    let rails = json!([{"name": "Top", "width": 60, "depth": 40, "height": 900}]);
    run(&mut s, "type", json!({"category": "railing", "name": "P", "rails": rails, "posts": all}));
    let mut p = json!({"start": [0, 0], "end": [4000, 0], "width": 1000});
    p.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
    let st = run(&mut s, "stair", p)["id"].clone();
    let (id, _) = railing(&mut s, json!({"host": st, "side": "left", "type": "P"}));
    let at = parts(&s, id)
        .into_iter()
        .filter(|p| p.at.kind == RailingPartKind::Baluster)
        .filter_map(|p| if let Piece::Prism(ring, ..) = p.piece { Some(crate::geom::centroid(&ring).0) } else { None })
        .collect();
    (s, at)
}

/// The first run of the only stair: its foot, its going and how many treads it has.
fn flight(s: &Session) -> (f64, f64, usize) {
    let st = s.model.elements.values().find_map(|e| if let Element::Stair(st) = e { Some(st) } else { None }).unwrap();
    let l = crate::stairs::stair(&s.model, st);
    (l.runs[0].start.0, l.runs[0].going(), l.runs[0].risers as usize - 1)
}

#[test]
fn so_many_balusters_stand_on_each_tread_evenly_along_the_flight() {
    for per in [1, 2, 3] {
        let (s, at) = per_tread(per, json!([]), json!({}));
        let (foot, going, treads) = flight(&s);
        let on: Vec<f64> = at.iter().copied().filter(|x| *x > foot && *x < foot + going * treads as f64).collect();
        assert_eq!(on.len(), treads * per as usize, "{per}: {on:?}");
        // The first one's face over the riser's face, and the same gap all the way up.
        assert!((on[0] - 10.0 - foot).abs() < 0.1, "{per}: {}", on[0]);
        for w in on.windows(2) {
            assert!((w[1] - w[0] - going / f64::from(per)).abs() < 0.1, "{per}: {w:?}");
        }
    }
}

#[test]
fn a_post_takes_the_place_of_the_balusters_it_would_touch() {
    let (s, at) = per_tread(3, json!([{"name": "Newel", "kind": "post", "width": 90, "spacing": 0}]), json!({}));
    let (foot, going, treads) = flight(&s);
    let clear = at.iter().all(|x| (x - foot).abs() >= 55.0 - 1e-6);
    assert!(clear, "{at:?}");
    assert!(at.len() < treads * 3 && at.len() >= treads * 3 - 2, "{} on {treads} treads", at.len());
    assert!(at.windows(2).all(|w| w[1] - w[0] < going), "{at:?}");
}

/// A stair of two flights turning back round a 300 mm well, its landing in three pieces.
fn round_a_well() -> Value {
    json!({"start": [0, 0], "height": 3000, "path": [{"to": [2240, 0]}, {"to": [2740, 0], "landing": true},
        {"to": [2740, -1300], "landing": true}, {"to": [2240, -1300], "landing": true}, {"to": [-300, -1300]}]})
}

#[test]
fn no_baluster_is_crowded_against_a_newel_at_a_landing_and_the_newels_stand_under_the_rail_s_corners() {
    let mut s = Session::new();
    let posts = json!([{"name": "Newel", "kind": "post", "width": 90, "spacing": 0, "offset": 31, "top": "Top"},
        {"name": "B", "kind": "baluster", "width": 20, "spacing": 120, "per_tread": 3, "offset": 31, "top": "Top"}]);
    let rails = json!([{"name": "Top", "width": 60, "depth": 40, "height": 900, "offset": 31}]);
    run(&mut s, "type", json!({"category": "railing", "name": "P", "rails": rails, "posts": posts}));
    let st = run(&mut s, "stair", round_a_well())["id"].clone();
    for flip in [false, true] {
        let (id, _) = railing(&mut s, json!({"host": st, "side": "right", "type": "P", "flip": flip}));
        let all = parts(&s, id);
        let mids = |kind: RailingPartKind| -> Vec<P2> {
            let of = all.iter().filter(|p| p.at.kind == kind);
            of.filter_map(|p| if let Piece::Prism(ring, ..) = &p.piece { Some(crate::geom::centroid(ring)) } else { None }).collect()
        };
        let (newels, balusters) = (mids(RailingPartKind::Post), mids(RailingPartKind::Baluster));
        let path = all.iter().find_map(|p| if let Piece::Sweep { path, .. } = &p.piece { Some(path.clone()) } else { None }).unwrap();
        // The rail turns twice, round the well, over a newel each time.
        let turns: Vec<P2> = path
            .windows(3)
            .map(|w| (P2(w[1][0], w[1][1]), P2(w[1][0] - w[0][0], w[1][1] - w[0][1]), P2(w[2][0] - w[1][0], w[2][1] - w[1][1])))
            .filter(|(_, u, v)| u.unit().dot(v.unit()) < 0.5)
            .map(|(p, ..)| p)
            .collect();
        assert_eq!(turns.len(), 2, "{path:?}");
        for t in turns {
            assert!(newels.iter().any(|n| n.dist(t) < 0.1), "flip {flip}: no newel under {t:?}: {newels:?}");
            // Half the newel, half the baluster and a finger's room at least.
            for b in &balusters {
                assert!(b.dist(t) > 45.0 + 10.0 + 25.0, "flip {flip}: {b:?} is against the newel at {t:?}");
            }
        }
    }
}

#[test]
fn a_set_number_on_each_tread_is_refused_where_it_means_nothing() {
    let mut s = Session::new();
    let rails = json!([{"name": "Top", "width": 60, "depth": 40, "height": 900}]);
    for (post, says) in [
        (json!({"name": "N", "kind": "post", "width": 90, "spacing": 0, "per_tread": 2}), "steps"),
        (json!({"name": "B", "kind": "baluster", "width": 20, "spacing": 120, "single": true, "per_tread": 2}), "single"),
        (json!({"name": "B", "kind": "baluster", "width": 20, "spacing": 120, "per_tread": 4_000_000_000_u32}), "at most"),
    ] {
        let e = fails(&mut s, "type", json!({"category": "railing", "name": "P", "rails": rails, "posts": [post]}));
        assert!(e.contains(says), "{e}");
    }
}

/// Type `T` with its balusters growing at `grows`, two on a tread.
fn grown(s: &mut Session, grows: &str) {
    run(
        s,
        "type",
        json!({"category": "railing", "name": "T", "posts": [
            {"name": "Newel", "kind": "post", "spacing": 0, "family": {"family": "Newel", "type": "Std"}, "top": "Top"},
            {"name": "Baluster", "kind": "baluster", "per_tread": 2, "spacing": 110, "top": "Top", "grows": grows,
             "family": {"family": "Turned", "type": "Std"}}]}),
    );
}

/// How high each baluster's turning is narrowest over its foot, and under its top.
fn waists(all: &[Vec<[P3; 3]>]) -> Vec<(f64, f64)> {
    all.iter()
        .map(|b| {
            let (lo, hi) = heights(b);
            let x = b.iter().flatten().map(|p| p[0]).fold((f64::MAX, f64::MIN), |(a, z), x| (a.min(x), z.max(x)));
            // The turning's points alone: off the square blocks' corners, off its own middle.
            let waist = b.iter().flatten().filter(|p| {
                let r = (p[0] - (x.0 + x.1) / 2.0).hypot(p[1] - 450.0);
                (7.9..=8.1).contains(&r)
            });
            let z = waist.map(|p| p[2]).next().expect("a waist");
            (z - lo, hi - z)
        })
        .collect()
}

#[test]
fn balusters_grow_at_the_foot_so_their_turnings_step_up_with_the_rail_or_at_the_top_as_their_type_says() {
    let mut s = session();
    let (id, _) = stair(&mut s);
    let spread = |v: &[f64]| v.iter().copied().fold(f64::MIN, f64::max) - v.iter().copied().fold(f64::MAX, f64::min);
    grown(&mut s, "bottom");
    let (foot, top): (Vec<f64>, Vec<f64>) = waists(&balusters(&parts(&s, id))).into_iter().unzip();
    assert!(foot.len() > 10 && spread(&top) < 0.2, "as far under the rail, all of them: {top:?}");
    assert!(spread(&foot) > 20.0, "the foot takes up the tread's slope: {foot:?}");
    grown(&mut s, "top");
    let (foot, top): (Vec<f64>, Vec<f64>) = waists(&balusters(&parts(&s, id))).into_iter().unzip();
    assert!(spread(&foot) < 0.2 && spread(&top) > 20.0, "{foot:?} {top:?}");
    // The bottom is the usual one, and one made taller by hand grows there too.
    run(
        &mut s,
        "type",
        json!({"category": "railing", "name": "T", "posts": [
            {"name": "Baluster", "kind": "baluster", "per_tread": 2, "spacing": 110, "top": "Top",
             "family": {"family": "Turned", "type": "Std"}}]}),
    );
    let usual = waists(&balusters(&parts(&s, id)));
    run(&mut s, "railing_part", json!({"id": id, "part": {"kind": "baluster", "name": "Baluster", "index": 3}, "height": 1000}));
    let one = waists(&balusters(&parts(&s, id)));
    assert!((one[3].1 - usual[3].1).abs() < 0.2 && one[3].0 > usual[3].0 + 50.0, "{:?} {:?}", one[3], usual[3]);
}

/// Each newel's middle along the stair, its bottom and its top.
fn newels(s: &Session, id: u64) -> Vec<(f64, f64, f64)> {
    let all = parts(s, id);
    let mut out: Vec<(usize, Vec<[P3; 3]>)> = Vec::new();
    for p in all.iter().filter(|p| p.at.kind == RailingPartKind::Post) {
        let Piece::Upright(u) = &p.piece else { panic!("{:?}", p.piece) };
        match out.iter_mut().find(|(i, _)| *i == p.at.index) {
            Some((_, t)) => t.extend(u.mesh().0),
            None => out.push((p.at.index, u.mesh().0)),
        }
    }
    out.iter()
        .map(|(_, t)| {
            let x = t.iter().flatten().map(|p| p[0]).fold((f64::MAX, f64::MIN), |(a, z), x| (a.min(x), z.max(x)));
            let (lo, hi) = heights(t);
            ((x.0 + x.1) / 2.0, lo, hi)
        })
        .collect()
}

#[test]
fn the_newel_at_a_stair_s_foot_stands_on_the_floor_or_on_the_first_tread() {
    let mut s = session();
    let (id, _) = stair(&mut s);
    let riser = {
        let Some(Element::Railing(rl)) = s.model.elements.get(id) else { panic!() };
        crate::stairs::railing_along(&s.model, rl)[0].1
    };
    let on_floor = newels(&s, id);
    assert!((on_floor[0].0 + 45.0).abs() < 0.01 && on_floor[0].1.abs() < 0.01, "its back to the first riser, on the floor: {on_floor:?}");
    run(&mut s, "modify", json!({"id": id, "newel_seat": "tread"}));
    let on_tread = newels(&s, id);
    assert!(on_tread[0].0.abs() < 0.01 && (on_tread[0].1 - riser).abs() < 0.01, "{on_tread:?} on {riser}");
    assert_eq!(on_floor[1], on_tread[1], "the one at the head stays");
    let bad = fails(&mut s, "modify", json!({"id": id, "newel_seat": "wall"}));
    assert!(bad.contains("expected `floor` or `tread`"), "{bad}");
    // One along a path has no stair's foot.
    let (id, _) = railing(&mut s, json!({"path": [[0, 3000], [2000, 3000]], "type": "T"}));
    assert!(newels(&s, id)[0].0.abs() < 0.01);
}

#[test]
fn newels_at_a_landing_run_down_below_it_as_far_as_their_railing_says() {
    let mut s = session();
    let path = json!([{"to": [2240, 0]}, {"to": [3240, 0], "landing": true}, {"to": [5480, 0]}]);
    let st = run(&mut s, "stair", json!({"start": [0, 0], "width": 1000, "height": 3000, "path": path}))["id"].clone();
    let (id, _) = railing(&mut s, json!({"host": st, "side": "left", "type": "T"}));
    let landing = crate::stairs::layout(&s.model, s.model.elements.get(st.as_u64().unwrap()).unwrap()).unwrap().runs[0].z.1;
    let stood = newels(&s, id);
    run(&mut s, "modify", json!({"id": id, "landing_drop": 250}));
    let dropped = newels(&s, id);
    assert_eq!(stood.len(), dropped.len());
    let mut at_landing = 0;
    for (a, b) in stood.iter().zip(&dropped) {
        if a.0 > 2100.0 && a.0 < 3400.0 {
            at_landing += 1;
            assert!((b.1 - (landing - 250.0)).abs() < 0.01 && (a.2 - b.2).abs() < 0.2, "{a:?} {b:?} under {landing}");
        } else {
            assert_eq!(a, b);
        }
    }
    assert_eq!(at_landing, 2);
    assert!(fails(&mut s, "modify", json!({"id": id, "landing_drop": -1})).contains("landing_drop"));
    assert!(fails(&mut s, "modify", json!({"id": id, "landing_drop": 3001})).contains("landing_drop"));
}

#[test]
fn a_file_from_before_keeps_its_newels_on_the_tread_and_its_balusters_growing_at_the_top() {
    let mut s = session();
    let (id, _) = stair(&mut s);
    grown(&mut s, "bottom");
    let mut old = serde_json::to_value(&*s.model).unwrap();
    old["format"] = json!(44);
    let (m, _) = crate::model::Model::read(&old.to_string()).unwrap();
    let Some(Element::Railing(rl)) = m.elements.get(id) else { panic!() };
    assert_eq!(rl.newel_seat, crate::model::NewelSeat::Tread);
    let posts = &m.types.railing.get("T").unwrap().posts;
    assert!(posts.iter().filter(|p| p.name == "Baluster").all(|p| p.grows == crate::model::Grows::Top));
    // One of today keeps what it says.
    let (m, _) = crate::model::Model::read(&serde_json::to_string(&*s.model).unwrap()).unwrap();
    let Some(Element::Railing(rl)) = m.elements.get(id) else { panic!() };
    assert_eq!(rl.newel_seat, crate::model::NewelSeat::Floor);
}

/// The posts and the balusters of railing `id`, where along x each stands, and its height.
fn along_x(s: &Session, id: u64, kind: RailingPartKind) -> Vec<(f64, f64)> {
    let Some(Element::Railing(rl)) = s.model.elements.get(id) else { panic!() };
    let made = crate::railings::parts(&s.model, rl);
    let prisms = made.iter().filter(|p| p.at.kind == kind).map(|p| p.piece.prisms()[0].clone());
    let mut at: Vec<(f64, f64)> = prisms
        .map(|(ring, low, high)| ((ring.iter().map(|q| q.0).sum::<f64>() / ring.len() as f64).round(), (high.z - low.z).round()))
        .collect();
    at.sort_by(|a, b| a.0.total_cmp(&b.0));
    at
}

#[test]
fn a_change_by_hand_stays_where_it_was_made_when_the_spacing_changes() {
    let mut s = Session::new();
    let ty = |spacing: f64| {
        json!({"category": "railing", "name": "B", "rails": [{"name": "Top", "width": 50, "height": 1000}],
        "posts": [{"name": "Post", "width": 40}, {"name": "Bar", "kind": "baluster", "width": 20, "spacing": spacing, "top": "Top"}]})
    };
    run(&mut s, "type", ty(400.0));
    let id = run(&mut s, "railing", json!({"path": [[0, 0], [4000, 0]], "type": "B"}))["ids"][0].as_u64().unwrap();
    run(&mut s, "railing_part", json!({"id": id, "part": {"kind": "baluster", "name": "Bar", "index": 4}, "height": 500}));
    let short =
        |s: &Session| along_x(s, id, RailingPartKind::Baluster).into_iter().filter(|b| b.1 == 500.0).map(|b| b.0).collect::<Vec<_>>();
    let was = short(&s);
    assert_eq!(was.len(), 1);
    // Twice as many balusters: the short one is the one there, or the nearest.
    run(&mut s, "type", ty(200.0));
    let now = short(&s);
    assert_eq!(now.len(), 1, "{now:?}");
    assert!((now[0] - was[0]).abs() <= 101.0, "{was:?} {now:?}");
    // And back again, on the very one.
    run(&mut s, "type", ty(400.0));
    assert_eq!(short(&s), was);
    // A file from before has the change by its number: it is given the place of the part that has that number.
    let mut old = serde_json::to_value(&s.model).unwrap();
    old["format"] = json!(49);
    let part = old["elements"].as_object_mut().unwrap().values_mut().find_map(|e| e.get_mut("parts")).unwrap();
    assert!(part[0].as_object_mut().unwrap().remove("place").is_some());
    s.model = std::sync::Arc::new(Model::read(&old.to_string()).unwrap().0);
    assert_eq!(short(&s), was);
    run(&mut s, "type", ty(200.0));
    assert_eq!(short(&s), now, "found by its place from then on");
}

#[test]
fn a_change_waits_while_the_part_it_was_made_to_is_not_there() {
    let mut s = Session::new();
    run(
        &mut s,
        "type",
        json!({"category": "railing", "name": "B", "rails": [{"name": "Top", "width": 50, "height": 1000}], "posts": [{"name": "Post", "width": 40, "spacing": 1000}]}),
    );
    let id = run(&mut s, "railing", json!({"path": [[0, 0], [6000, 0]], "type": "B"}))["ids"][0].as_u64().unwrap();
    run(&mut s, "railing_part", json!({"id": id, "part": {"kind": "post", "name": "Post", "index": 5}, "height": 1500}));
    let tall = |s: &Session| along_x(s, id, RailingPartKind::Post).into_iter().filter(|b| b.1 == 1500.0).map(|b| b.0).collect::<Vec<_>>();
    assert_eq!(tall(&s), [5000.0]);
    run(&mut s, "modify", json!({"id": id, "path": [[0, 0], [3000, 0]]}));
    assert!(tall(&s).is_empty(), "none of the posts left is near it");
    run(&mut s, "modify", json!({"id": id, "path": [[0, 0], [6000, 0]]}));
    assert_eq!(tall(&s), [5000.0], "back where it was");
}

#[test]
fn a_post_is_moved_taken_out_and_added_and_the_balusters_are_spaced_again() {
    let mut s = Session::new();
    run(
        &mut s,
        "type",
        json!({"category": "railing", "name": "B", "rails": [{"name": "Top", "width": 50, "height": 1000}],
        "posts": [{"name": "Post", "width": 40, "spacing": 1000}, {"name": "Bar", "kind": "baluster", "width": 20, "spacing": 200, "top": "Top"}]}),
    );
    let id = run(&mut s, "railing", json!({"path": [[0, 0], [4000, 0]], "type": "B"}))["ids"][0].as_u64().unwrap();
    let posts = |s: &Session| along_x(s, id, RailingPartKind::Post).into_iter().map(|p| p.0).collect::<Vec<_>>();
    let bars = |s: &Session| along_x(s, id, RailingPartKind::Baluster).into_iter().map(|p| p.0).collect::<Vec<_>>();
    // Every gap between uprights that stand side by side.
    let gaps = |s: &Session| {
        let mut all: Vec<f64> = posts(s).into_iter().chain(bars(s)).collect();
        all.sort_by(f64::total_cmp);
        all.windows(2).map(|w| w[1] - w[0]).collect::<Vec<_>>()
    };
    assert_eq!(posts(&s), [0.0, 1000.0, 2000.0, 3000.0, 4000.0]);
    let one = |i: usize| json!({"kind": "post", "name": "Post", "index": i});
    // Moved on by 300, clear of a column, say: the bays on both sides are laid out again.
    run(&mut s, "railing_part", json!({"id": id, "part": one(1), "move": 300}));
    assert_eq!(posts(&s), [0.0, 1300.0, 2000.0, 3000.0, 4000.0]);
    assert!(gaps(&s).iter().all(|g| (50.0..=201.0).contains(g)), "{:?}", gaps(&s));
    // Taken out: one bay where there were two, balusters where it stood, the others' numbers as they were.
    run(&mut s, "railing_part", json!({"id": id, "part": one(2), "exclude": true}));
    assert_eq!(posts(&s), [0.0, 1300.0, 3000.0, 4000.0]);
    assert!(gaps(&s).iter().all(|g| (50.0..=201.0).contains(g)), "{:?}", gaps(&s));
    run(&mut s, "railing_part", json!({"id": id, "part": one(3), "height": 1200}));
    assert!(along_x(&s, id, RailingPartKind::Post).contains(&(3000.0, 1200.0)));
    // One more, at the point of the railing nearest to where it is asked for, and moved on itself.
    run(&mut s, "railing_part", json!({"id": id, "add": {"at": [3500, 80]}}));
    assert_eq!(posts(&s), [0.0, 1300.0, 3000.0, 3500.0, 4000.0]);
    let listed = run(&mut s, "railing_part", json!({"id": id}));
    let mine = listed["parts"].as_array().unwrap().iter().find(|p| p["added"] == json!(true)).unwrap()["part"].clone();
    run(&mut s, "railing_part", json!({"id": id, "part": mine, "move": -200, "height": 700}));
    assert!(along_x(&s, id, RailingPartKind::Post).contains(&(3300.0, 700.0)));
    // Kept in the file, and put back as the type has them.
    let saved = serde_json::to_string(&s.model).unwrap();
    let was = (posts(&s), bars(&s));
    s.model = std::sync::Arc::new(Model::read(&saved).unwrap().0);
    assert_eq!((posts(&s), bars(&s)), was);
    run(&mut s, "railing_part", json!({"id": id, "part": mine, "exclude": true}));
    run(&mut s, "railing_part", json!({"id": id, "part": one(2), "exclude": false}));
    run(&mut s, "railing_part", json!({"id": id, "parts": [one(1), one(3)], "reset": true}));
    assert_eq!(posts(&s), [0.0, 1000.0, 2000.0, 3000.0, 4000.0]);
    let Some(Element::Railing(rl)) = s.model.elements.get(id) else { panic!() };
    assert!(rl.parts.is_empty(), "{:?}", rl.parts);
    // A baluster is laid out between posts, never moved or added, and nonsense is refused.
    assert!(
        fails(&mut s, "railing_part", json!({"id": id, "part": {"kind": "baluster", "name": "Bar", "index": 0}, "move": 5}))
            .contains("only a post")
    );
    assert!(fails(&mut s, "railing_part", json!({"id": id, "add": {"at": [1, 1], "name": "Newel"}})).contains("no post `Newel`"));
}

#[test]
fn a_change_on_a_stair_stays_on_its_tread() {
    let mut s = Session::new();
    let ty = |n: usize| {
        json!({"category": "railing", "name": "B", "rails": [{"name": "Top", "width": 50, "height": 900}],
        "posts": [{"name": "Bar", "kind": "baluster", "width": 20, "per_tread": n, "top": "Top"}]})
    };
    run(&mut s, "type", ty(1));
    let stair = run(&mut s, "stair", json!({"start": [0, 0], "direction": 0, "width": 1000}))["id"].as_u64().unwrap();
    let id = run(&mut s, "railing", json!({"host": stair, "side": "left", "type": "B"}))["ids"][0].as_u64().unwrap();
    run(&mut s, "railing_part", json!({"id": id, "part": {"kind": "baluster", "name": "Bar", "index": 6}, "material": "Default"}));
    let changed = |s: &Session| {
        let Some(Element::Railing(rl)) = s.model.elements.get(id) else { panic!() };
        let made = crate::railings::made(&s.model, rl);
        let of = crate::railings::hand::edits_of(&rl.parts, &made);
        made.iter().filter(|p| of.contains_key(&p.at)).map(|p| (p.place.on, p.place.flight, p.place.step)).collect::<Vec<_>>()
    };
    let was = changed(&s);
    assert_eq!(was.len(), 1);
    assert_eq!(was[0].0, crate::model::PlaceOn::Step);
    run(&mut s, "type", ty(3));
    assert_eq!(changed(&s), was, "three to a tread: one on the same tread");
}
