//! Posts and balusters shaped by families: a made-up turned baluster whose top block takes up the height it is asked for.

use serde_json::{Value, json};

use crate::engine::Session;
use crate::geom::P2;
use crate::ids::Guid;
use crate::model::{Element, Model, RailingPartKind, Side};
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
    // A bigger newel at the foot than at the landing and the head.
    run(&mut s, "delete", json!({"ids": [st]}));
    run(&mut s, "family", spindle("Starting Newel", 82.0, 330.0, 560.0, true));
    let rails = json!([{"name": "Top", "width": 64, "depth": 56, "height": 900, "material": "Oak", "at_posts": "stops"}]);
    let posts = json!([
        {"name": "Newel", "family": of("Newel"), "top": "Top", "past": 160, "material": "Paint"},
        {"name": "Starting Newel", "family": of("Starting Newel"), "top": "Top", "past": 260, "material": "Paint", "stands": ["start"]},
        {"name": "Baluster", "kind": "baluster", "spacing": 125, "per_tread": 2, "top": "Top", "family": of("Spindle"), "material": "Paint"}]);
    run(&mut s, "type", json!({"category": "railing", "name": "Colonial", "rails": rails, "posts": posts}));
    let st =
        run(&mut s, "stair", json!({"start": [0, 0], "angle": 0, "width": 1000, "type": "Cut", "landings": [{"at": 7, "turn": 0}]}))["id"]
            .clone();
    run(&mut s, "railing", json!({"host": st, "side": "right", "type": "Colonial"}));
    for (name, eye, target) in
        [("kinds", [600.0, -9500.0, 3000.0], [2650.0, 0.0, 1750.0]), ("kinds-foot", [-1500.0, -3200.0, 1900.0], [650.0, -450.0, 900.0])]
    {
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
    // Cut short from its start, and back.
    run(&mut s, "modify", json!({"id": id, "path": [[5500, 0], [8500, 0]]}));
    assert!(tall(&s).is_empty(), "it stood before where the railing begins now: {:?}", tall(&s));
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
    let mine = listed["parts"].as_array().unwrap().iter().find(|p| p["added"] == json!(true)).unwrap();
    let mine = json!({"kind": mine["kind"], "name": mine["name"], "index": mine["index"]});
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
        "posts": [{"name": "Bar", "kind": "baluster", "width": 20, "per_tread": n, "spacing": 100, "top": "Top"}]})
    };
    run(&mut s, "type", ty(1));
    let stair = run(&mut s, "stair", json!({"start": [0, 0], "direction": 0, "width": 1000}))["id"].as_u64().unwrap();
    let id = run(&mut s, "railing", json!({"host": stair, "side": "left", "type": "B"}))["ids"][0].as_u64().unwrap();
    run(&mut s, "material", json!({"name": "Oak", "color": [150, 104, 62]}));
    run(&mut s, "railing_part", json!({"id": id, "part": {"kind": "baluster", "name": "Bar", "index": 6}, "material": "Oak"}));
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

/// A U stair of three flights and two landings with a railing up its well, of a type whose rails follow the slope: the stair, the
/// railing.
fn two_landings(s: &mut Session) -> (u64, u64) {
    let turn = |at: u32| json!({"at": at, "turn": -90});
    let stair =
        run(s, "stair", json!({"start": [0, 0], "angle": 90, "width": 1000, "landings": [turn(6), turn(12)]}))["id"].as_u64().unwrap();
    run(
        s,
        "type",
        json!({"category": "railing", "name": "W", "rails": [{"name": "Top", "width": 50, "height": 900}, {"name": "Low", "width": 40, "height": 100}],
        "posts": [{"name": "Bar", "kind": "baluster", "width": 20, "per_tread": 2, "spacing": 100, "bottom": "Low", "top": "Top"}]}),
    );
    let id = run(s, "railing", json!({"host": stair, "side": "right", "type": "W"}))["ids"][0].as_u64().unwrap();
    (stair, id)
}

/// Railing `id`'s line, each point with its height.
fn line_of(s: &Session, id: u64) -> Vec<(P2, f64)> {
    let Some(Element::Railing(rl)) = s.model.elements.get(id) else { panic!() };
    crate::stairs::railing(&s.model, rl)
}

/// How high `line` is where it steps straight up.
fn upright_steps(line: &[(P2, f64)]) -> Vec<f64> {
    line.windows(2).filter(|w| w[0].0.dist(w[1].0) < 1.01 && (w[0].1 - w[1].1).abs() > 1.0).map(|w| w[0].1).collect()
}

#[test]
fn one_landing_is_joined_by_hand_and_the_others_stay_as_the_type_has_them() {
    let mut s = Session::new();
    let (_, id) = two_landings(&mut s);
    let plain = line_of(&s, id);
    assert!(upright_steps(&plain).is_empty());
    let landings = run(&mut s, "railing_junction", json!({"id": id}))["landings"].as_array().unwrap().clone();
    assert_eq!(landings.len(), 2, "{landings:?}");
    // The second landing as a gooseneck: straight up at its flight, once, there.
    run(&mut s, "railing_junction", json!({"id": id, "landing": landings[1]["landing"], "transition": "gooseneck"}));
    let by_hand = line_of(&s, id);
    let steps = upright_steps(&by_hand);
    assert_eq!(steps.len(), 1, "{by_hand:?}");
    // The line round the first landing is as it was, point for point.
    let same = plain.iter().zip(&by_hand).take_while(|(a, b)| a.0.dist(b.0) < 0.01 && (a.1 - b.1).abs() < 0.01).count();
    assert!(plain[same - 1].1 > landings_top(&s, id, 0), "as it was past the first landing: {plain:?} {by_hand:?}");
    // The whole type as goosenecks: the same there.
    let mut all = s.model.types.railing.get("W").cloned().unwrap();
    all.transition = crate::model::Transition::Gooseneck;
    let Some(Element::Railing(rl)) = s.model.elements.get(id) else { panic!() };
    let whole = crate::stairs::railing_of(&s.model, &crate::model::Railing { junctions: Vec::new(), ..rl.clone() }, &all);
    assert!(upright_steps(&whole).iter().any(|z| (z - steps[0]).abs() < 0.01), "{whole:?}");
    // By a point near it, and raised: its rails level over that landing at the flight's height, the low rail at the landing's own.
    let at = landings[1]["at"].clone();
    run(&mut s, "railing_junction", json!({"id": id, "at": at, "transition": "raised", "fitting": "mitred"}));
    let Some(Element::Railing(rl)) = s.model.elements.get(id) else { panic!() };
    assert_eq!(rl.junctions.len(), 1);
    assert!(rl.junctions[0].id != 0, "it has an id");
    let raised = line_of(&s, id);
    let high = |line: &[(P2, f64)]| {
        let (x, y) = (landings[1]["at"][0].as_f64().unwrap(), landings[1]["at"][1].as_f64().unwrap());
        let on = |w: &&[(P2, f64)]| crate::geom::dist_to_segment(P2(x, y), w[0].0, w[1].0) < 1.0;
        line.windows(2).filter(on).map(|w| w[0].1.max(w[1].1)).fold(f64::MIN, f64::max)
    };
    assert!(high(&raised) > high(&plain) - 0.01 && high(&raised) > landings_top(&s, id, 1) + 100.0, "{raised:?}");
    // Saved, and as the type says again.
    let saved = serde_json::to_string(&s.model).unwrap();
    s.model = std::sync::Arc::new(Model::read(&saved).unwrap().0);
    assert_eq!(line_of(&s, id), raised);
    run(&mut s, "railing_junction", json!({"id": id, "at": at, "transition": null, "fitting": null}));
    assert_eq!(line_of(&s, id), plain);
    assert!(fails(&mut s, "railing_junction", json!({"id": id, "landing": 9, "transition": "raised"})).contains("no landing 9"));
    assert!(fails(&mut s, "railing_junction", json!({"id": id, "transition": "raised"})).contains("which landing"));
    assert!(fails(&mut s, "railing_junction", json!({"id": id, "landing": 0, "transition": "wavy"})).contains("gooseneck"));
}

/// The top of the `k`th landing railing `id` crosses.
fn landings_top(s: &Session, id: u64, k: usize) -> f64 {
    let Some(Element::Railing(rl)) = s.model.elements.get(id) else { panic!() };
    let (_, pad, ..) = crate::railings::landings(&s.model, rl)[k];
    let stair = s.model.elements.get(rl.host.unwrap()).unwrap();
    crate::stairs::layout(&s.model, stair).unwrap().pads[pad].z
}

#[test]
fn a_landing_apart_ends_its_rails_there_and_a_host_taken_off_takes_its_changes_along() {
    let mut s = Session::new();
    let (stair, id) = two_landings(&mut s);
    let rails = |s: &Session| {
        let Some(Element::Railing(rl)) = s.model.elements.get(id) else { panic!() };
        let made = crate::railings::parts(&s.model, rl);
        made.iter().filter(|p| p.at.kind == RailingPartKind::Rail && p.at.name == "Top").count()
    };
    assert_eq!(rails(&s), 1);
    let first = run(&mut s, "railing_junction", json!({"id": id}))["landings"][0]["landing"].clone();
    run(&mut s, "railing_junction", json!({"id": id, "landing": first, "transition": "separate"}));
    assert_eq!(rails(&s), 2, "apart at that landing alone");
    run(&mut s, "railing_part", json!({"id": id, "part": {"kind": "baluster", "name": "Bar", "index": 3}, "height": 300}));
    run(&mut s, "railing_hosts", json!({"id": id, "remove": [stair]}));
    let Some(Element::Railing(rl)) = s.model.elements.get(id) else { panic!() };
    assert!(rl.junctions.is_empty() && rl.parts.is_empty(), "{rl:?}");
}

#[test]
fn a_post_put_by_hand_never_stands_in_another_and_what_waits_is_listed_and_let_go() {
    let mut s = Session::new();
    let ty = |spacing: f64| {
        json!({"category": "railing", "name": "B", "rails": [{"name": "Top", "width": 50, "height": 1000}],
        "posts": [{"name": "Post", "width": 40, "spacing": spacing, "skip_ends": false}, {"name": "Bar", "kind": "baluster", "width": 20, "spacing": 200, "top": "Top"}]})
    };
    run(&mut s, "type", ty(1000.0));
    let id = run(&mut s, "railing", json!({"path": [[0, 0], [4000, 0]], "type": "B"}))["ids"][0].as_u64().unwrap();
    let one = |i: usize| json!({"kind": "post", "name": "Post", "index": i});
    let was = s.model.to_json().unwrap();
    for (p, why) in [
        (json!({"part": one(1), "move": 980}), "would stand in"),
        (json!({"part": one(1), "move": 1e9}), "move it less"),
        (json!({"part": one(1), "move": -1000}), "would stand in"),
        (json!({"add": {"at": [2010, 0]}}), "would stand in"),
        (json!({"add": {"at": [2500, 90000]}}), "from the railing"),
        (json!({"add": {"at": [2500, 0], "nmae": "Post"}}), "nmae"),
    ] {
        let mut p = p;
        p["id"] = json!(id);
        let e = fails(&mut s, "railing_part", p);
        assert!(e.contains(why), "{e}");
    }
    assert!(fails(&mut s, "railing_junction", json!({"id": id, "transiton": "raised"})).contains("transiton"));
    assert_eq!(s.model.to_json().unwrap(), was);
    // A post right beside another, clear of it, is fine.
    run(&mut s, "railing_part", json!({"id": id, "part": one(1), "move": 950}));
    run(&mut s, "railing_part", json!({"id": id, "part": one(1), "reset": true}));
    // Its post gone with the spacing, a change waits, and can be let go.
    let made = run(&mut s, "railing_part", json!({"id": id, "part": one(1), "height": 1300}));
    assert_eq!(made["parts"].as_array().unwrap().iter().find(|p| p["index"] == 1).unwrap()["place"]["along"], json!(1000.0));
    assert!(made.get("waiting").is_none());
    run(&mut s, "type", ty(4000.0));
    let listed = run(&mut s, "railing_part", json!({"id": id}));
    assert_eq!(listed["waiting"][0]["height"], json!(1300.0), "{listed}");
    assert!(run(&mut s, "railing_part", json!({"id": id, "forget_waiting": true})).get("waiting").is_none());
    run(&mut s, "type", ty(1000.0));
    assert!(along_x(&s, id, RailingPartKind::Post).iter().all(|p| (p.1 - 1000.0).abs() < 100.0));
}

#[test]
fn what_a_hand_changed_stays_where_it_stood_when_the_path_is_redrawn() {
    let mut s = Session::new();
    run(
        &mut s,
        "type",
        json!({"category": "railing", "name": "B", "rails": [{"name": "Top", "width": 50, "height": 1000}],
        "posts": [{"name": "Post", "width": 40, "spacing": 1000}]}),
    );
    let id = run(&mut s, "railing", json!({"path": [[0, 0], [4000, 0]], "type": "B"}))["ids"][0].as_u64().unwrap();
    let one = |i: usize| json!({"kind": "post", "name": "Post", "index": i});
    run(&mut s, "railing_part", json!({"id": id, "part": one(1), "height": 1300}));
    run(&mut s, "railing_part", json!({"id": id, "part": one(0), "height": 1400}));
    let tall = |s: &Session| {
        let mut all: Vec<_> = along_x(s, id, RailingPartKind::Post).into_iter().filter(|p| p.1 > 1200.0).collect();
        all.sort_by(|a, b| a.0.total_cmp(&b.0));
        all
    };
    assert_eq!(tall(&s), [(0.0, 1400.0), (1000.0, 1300.0)]);
    // Drawn the other way: each on its own post still.
    run(&mut s, "modify", json!({"id": id, "path": [[4000, 0], [0, 0]]}));
    assert_eq!(tall(&s), [(0.0, 1400.0), (1000.0, 1300.0)]);
    run(&mut s, "modify", json!({"id": id, "path": [[0, 0], [4000, 0]]}));
    // Begun 2 m earlier: the one on the line stays; the one at the start is the start's.
    run(&mut s, "modify", json!({"id": id, "path": [[-2000, 0], [4000, 0]]}));
    assert_eq!(tall(&s), [(-2000.0, 1400.0), (1000.0, 1300.0)]);
    // Moved whole, they go along.
    run(&mut s, "move", json!({"ids": [id], "by": [500, 0]}));
    assert_eq!(tall(&s), [(-1500.0, 1400.0), (1500.0, 1300.0)]);
}

/// The brackets of railing `id`: each bar's points, and how wide it is.
fn bars(s: &Session, id: u64) -> Vec<(Vec<P3>, f64)> {
    let Some(Element::Railing(rl)) = s.model.elements.get(id) else { panic!() };
    let made = crate::railings::parts(&s.model, rl).into_iter().filter(|p| p.bracket);
    made.map(|p| if let Piece::Sweep { path, width, .. } = p.piece { (path, width) } else { panic!() }).collect()
}

#[test]
fn a_handrail_beside_a_guard_is_carried_on_brackets_off_its_posts() {
    let mut s = Session::new();
    let ty = |hand: Value| {
        json!({"category": "railing", "name": "Guard", "rails": [{"name": "Top", "width": 40, "height": 1067, "role": "guard"}, hand],
        "posts": [{"name": "Post", "width": 40, "spacing": 1000, "top": "Top"}]})
    };
    let hand = |more: Value| {
        let mut h =
            json!({"name": "Hand", "shape": "circle", "width": 38, "height": 900, "offset": -80, "at_posts": "beside", "role": "handrail"});
        h.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        h
    };
    run(&mut s, "type", ty(hand(json!({"bracket": {}}))));
    let id = run(&mut s, "railing", json!({"path": [[0, 0], [3000, 0]], "type": "Guard"}))["ids"][0].as_u64().unwrap();
    let made = bars(&s, id);
    assert_eq!(made.len(), 4, "one at each post: {made:?}");
    for ((path, width), x) in made.iter().zip([0.0, 1000.0, 2000.0, 3000.0]) {
        let (a, b) = (path[0], path[path.len() - 1]);
        assert_eq!(*width, 12.0);
        // Out of the post, 60 under the rail's underside, across and up into the rail.
        assert!((a[0] - x).abs() < 0.01 && a[1].abs() < 0.01 && (a[2] - (900.0 - 38.0 - 60.0)).abs() < 0.01, "{path:?}");
        assert!((b[1] + 80.0).abs() < 0.01 && b[2] > 862.0 && b[2] < 881.0, "{path:?}");
    }
    // A flipped railing has its handrail, and the brackets, on the other side.
    run(&mut s, "modify", json!({"id": id, "flip": true}));
    assert!(bars(&s, id).iter().all(|(p, _)| (p[p.len() - 1][1] - 80.0).abs() < 0.01));
    // Run on by hand, or of a material of its own, the rail alone; left out, its brackets go too.
    run(&mut s, "railing_part", json!({"id": id, "part": {"kind": "rail", "name": "Hand", "index": 0}, "extend_end": 300}));
    assert_eq!(bars(&s, id).len(), 4);
    assert!(bars(&s, id).iter().all(|(p, _)| p.iter().all(|q| q[0] < 3000.1)));
    let file = crate::ifc::export(&s.model);
    assert!(file.contains(".GUARDRAIL.") && file.contains(".HANDRAIL."));
    run(&mut s, "railing_part", json!({"id": id, "part": {"kind": "rail", "name": "Hand", "index": 0}, "exclude": true}));
    assert!(bars(&s, id).is_empty());
    // What can't be is refused, saying what to do.
    for (more, why) in [
        (json!({"bracket": {"to": "wall", "reach": 60}}), "spacing"),
        (json!({"bracket": {"to": "wall", "spacing": 1000}}), "reach"),
        (json!({"bracket": {"width": 0}}), "width"),
        (json!({"bracket": {"drop": 1e9}}), "drop"),
        (json!({"bracket": {"spacing": 5}}), "50 mm"),
        (json!({"bracket": {"material": "Unobtainium"}}), "Unobtainium"),
        (json!({"bracket": {}, "at_posts": "stops"}), "beside"),
    ] {
        let e = fails(&mut s, "type", ty(hand(more)));
        assert!(e.contains(why), "{e}");
    }
}

#[test]
fn a_wall_handrail_up_a_stair_stands_on_brackets_off_the_wall() {
    let mut s = Session::new();
    run(
        &mut s,
        "type",
        json!({"category": "railing", "name": "Wall rail", "rails": [{"name": "Hand", "shape": "circle", "width": 38, "height": 900, "at_posts": "beside",
            "role": "handrail", "bracket": {"to": "wall", "spacing": 1200, "reach": 60}}]}),
    );
    let stair = run(&mut s, "stair", json!({"start": [0, 0], "angle": 90, "width": 1200}))["id"].as_u64().unwrap();
    let id = run(&mut s, "railing", json!({"host": stair, "side": "left", "type": "Wall rail"}))["ids"][0].as_u64().unwrap();
    let made = bars(&s, id);
    assert!(made.len() >= 6 && made.len().is_multiple_of(2), "an arm and its plate each: {made:?}");
    let Some(Element::Railing(rl)) = s.model.elements.get(id) else { panic!() };
    let line = crate::stairs::railing(&s.model, rl);
    let x = line[0].0.0;
    let mut last = f64::MIN;
    for pair in made.chunks(2) {
        let (arm, plate) = (&pair[0].0, &pair[1]);
        assert!((arm[0][0] - (x - 60.0)).abs() < 0.01, "the wall is to the left, going up: {arm:?}");
        assert!((plate.0[0][0] - (x - 60.0)).abs() < 0.01 && plate.1 > pair[0].1 * 3.0, "{plate:?}");
        assert!(arm[0][1] - last < 1200.1 || last == f64::MIN);
        assert!(arm[arm.len() - 1][2] > arm[0][2] + 50.0, "turned up into the rail");
        last = arm[0][1];
    }
    // As far from the wall whatever the stair is built like: it stands on no stringer.
    run(&mut s, "type", json!({"category": "stair", "name": "Steel", "construction": "stringers", "stringer_width": 38}));
    run(&mut s, "modify", json!({"id": stair, "type": "Steel"}));
    let Some(Element::Railing(rl)) = s.model.elements.get(id) else { panic!() };
    assert!(rl.over_stringer);
    assert_eq!(crate::stairs::railing(&s.model, rl)[0].0.0, x);
}

/// A guard with a handrail on brackets off its posts, and a wall's handrail, both running on as the building code asks; and one
/// that stands by itself: the types `Guard`, `Wall rail` and `Middle rail`.
fn commercial(s: &mut Session) {
    run(s, "building_code", json!({"set": "ibc"}));
    let hand = |more: Value| {
        let mut h = json!({"name": "Hand", "shape": "circle", "width": 38, "height": 914, "at_posts": "beside", "role": "handrail", "run_on": "code"});
        h.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        h
    };
    run(
        s,
        "type",
        json!({"category": "railing", "name": "Guard", "rails": [{"name": "Top", "width": 40, "height": 1067, "role": "guard"},
            hand(json!({"offset": -80, "bracket": {}}))], "posts": [{"name": "Post", "width": 40, "spacing": 1200, "top": "Top"}]}),
    );
    run(
        s,
        "type",
        json!({"category": "railing", "name": "Wall rail", "rails": [hand(json!({"offset": -8, "bracket": {"to": "wall", "spacing": 1200, "reach": 58}}))]}),
    );
    run(
        s,
        "type",
        json!({"category": "railing", "name": "Middle rail", "rails": [hand(json!({"at_posts": "over"}))],
            "posts": [{"name": "Post", "width": 40, "spacing": 1200, "top": "Hand"}]}),
    );
}

/// The centre line of rail `name` of railing `id`, its brackets left out.
fn rail_line(s: &Session, id: u64, name: &str) -> Vec<P3> {
    let Some(Element::Railing(rl)) = s.model.elements.get(id) else { panic!() };
    let of = |p: &crate::railings::Part| !p.bracket && p.at.kind == RailingPartKind::Rail && p.at.name == name;
    let part = crate::railings::parts(&s.model, rl).into_iter().find(of).unwrap();
    if let Piece::Sweep { path, .. } = part.piece { path } else { panic!() }
}

#[test]
fn a_stair_gets_a_guard_on_its_open_side_and_a_handrail_along_its_wall_in_one_step() {
    let mut s = Session::new();
    commercial(&mut s);
    // Up north, 1200 wide, its left edge along a wall's face.
    let stair = run(&mut s, "stair", json!({"start": [0, 0], "angle": 90, "width": 1200, "landings": []}))["id"].as_u64().unwrap();
    let Some(Element::Stair(st)) = s.model.elements.get(stair).cloned() else { panic!() };
    let l = crate::stairs::layout(&s.model, &Element::Stair(st)).unwrap();
    let (foot, top) = (l.walk[0].0, l.walk.last().unwrap().0);
    let wall = run(&mut s, "wall", json!({"points": [[foot.0 - 750.0, foot.1 - 500.0], [top.0 - 750.0, top.1 + 500.0]]}));
    let w = wall["ids"][0].as_u64().unwrap();
    let Some(Element::Wall(w)) = s.model.elements.get(w) else { panic!() };
    let half = s.model.thickness(w) / 2.0;
    assert!(half < 150.0, "its face is {} off the stair", 150.0 - half);
    let made = run(&mut s, "railing", json!({"host": stair, "type": "Guard", "wall_type": "Wall rail", "middle_type": "Middle rail"}));
    let made = made["railings"].as_array().unwrap().clone();
    assert_eq!(made.len(), 2, "1200 is in reach from its two sides: {made:?}");
    assert_eq!((made[0]["type"].as_str(), made[0]["side"].as_str()), (Some("Wall rail"), Some("left")));
    assert_eq!((made[1]["type"].as_str(), made[1]["side"].as_str()), (Some("Guard"), Some("right")));
    // Each handrail into the stair from its own side.
    let x = |id: &Value| rail_line(&s, id["id"].as_u64().unwrap(), "Hand")[4][0] - foot.0;
    assert!(x(&made[0]) > -600.0 && x(&made[1]) < 550.0 - 40.0, "{} {}", x(&made[0]), x(&made[1]));
    // Two metres wide, it is out of reach in the middle: one up each flight, halfway.
    let wide =
        run(&mut s, "stair", json!({"start": [9000, 0], "angle": 90, "width": 2000, "landings": [{"at": 8}]}))["id"].as_u64().unwrap();
    let made = run(&mut s, "railing", json!({"host": wide, "type": "Guard", "wall_type": "Wall rail", "middle_type": "Middle rail"}));
    let made = made["railings"].as_array().unwrap().clone();
    assert_eq!(made.iter().filter(|r| r["type"] == "Guard").count(), 2);
    let middles: Vec<_> = made.iter().filter(|r| r["type"] == "Middle rail").collect();
    assert_eq!(middles.len(), 2, "{made:?}");
    let up = rail_line(&s, middles[1]["id"].as_u64().unwrap(), "Hand");
    let low = rail_line(&s, middles[0]["id"].as_u64().unwrap(), "Hand");
    assert!((up[0][0] - low[0][0]).abs() < 0.01 && up[0][2] > low[0][2] + 500.0, "{low:?} {up:?}");
    // It widens with its stair.
    run(&mut s, "modify", json!({"id": wide, "width": 2400}));
    let id = middles[0]["id"].as_u64().unwrap();
    let Some(Element::Stair(st)) = s.model.elements.get(wide).cloned() else { panic!() };
    let walk = crate::stairs::layout(&s.model, &Element::Stair(st)).unwrap().walk[0].0;
    assert!((rail_line(&s, id, "Hand")[0][0] - walk.0).abs() < 0.01);
}

#[test]
fn a_handrail_runs_on_past_its_stair_as_the_code_asks_and_turns_back() {
    let mut s = Session::new();
    commercial(&mut s);
    let stair = run(&mut s, "stair", json!({"start": [0, 0], "angle": 90, "width": 1200, "landings": []}))["id"].as_u64().unwrap();
    let Some(e) = s.model.elements.get(stair).cloned() else { panic!() };
    let l = crate::stairs::layout(&s.model, &e).unwrap();
    let ((foot, _), (top, floor)) = (l.walk[0], *l.walk.last().unwrap());
    let going = l.runs[0].going();
    let id = run(&mut s, "railing", json!({"host": stair, "side": "right", "type": "Guard"}))["ids"][0].as_u64().unwrap();
    let line = rail_line(&s, id, "Hand");
    let far = |f: fn(f64, f64) -> f64, k: usize, from: f64| line.iter().map(|p| p[k]).fold(from, f);
    // Level 12 in past the top riser, 36 in over the floor there.
    assert!((far(f64::max, 1, f64::MIN) - (top.1 + 304.8)).abs() < 1.0, "{} {line:?}", top.1);
    let at_top = line.iter().filter(|p| p[1] > top.1 + 200.0).map(|p| p[2]);
    assert!(at_top.clone().count() > 0 && at_top.into_iter().all(|z| (z - (floor + 914.0 - 19.0)).abs() < 1.0), "{line:?}");
    // One tread at the slope past the bottom riser.
    assert!((far(f64::min, 1, f64::MAX) - (foot.1 - going)).abs() < 1.0, "{} {going} {line:?}", foot.1);
    // Both ends back in the guard's posts, on the railing's own line.
    let Some(Element::Railing(rl)) = s.model.elements.get(id) else { panic!() };
    let own = crate::stairs::railing(&s.model, rl);
    for (end, on) in [(line[0], own[0].0), (line[line.len() - 1], own.last().unwrap().0)] {
        assert!(P2(end[0], end[1]).dist(on) < 0.5, "{end:?} {on:?}");
    }
    // Run on further by hand, the turn goes along.
    run(&mut s, "railing_part", json!({"id": id, "part": {"kind": "rail", "name": "Hand", "index": 0}, "extend_end": 200}));
    let longer = rail_line(&s, id, "Hand");
    assert!((longer.iter().map(|p| p[1]).fold(f64::MIN, f64::max) - (top.1 + 504.8)).abs() < 1.0);
    let end = longer[longer.len() - 1];
    assert!(P2(end[0], end[1]).dist(own.last().unwrap().0) < 0.5);
    // A wall's ends in the wall, 58 from the rail's middle.
    let id = run(&mut s, "railing", json!({"host": stair, "side": "left", "type": "Wall rail"}))["ids"][0].as_u64().unwrap();
    let line = rail_line(&s, id, "Hand");
    let (mid, end) = (line[line.len() / 2], line[line.len() - 1]);
    assert!((mid[0] - end[0] - 58.0).abs() < 0.5 && (line[0][0] - end[0]).abs() < 0.5, "{line:?}");
    // One that stands by itself goes down to the floor.
    run(&mut s, "modify", json!({"id": id, "type": "Middle rail"}));
    let line = rail_line(&s, id, "Hand");
    assert!((line[line.len() - 1][2] - floor).abs() < 0.5, "{line:?}");
    assert!((line[0][2] - l.walk[0].1).abs() < 0.5, "{line:?}");
    // On a level floor it ends where it was drawn: there is no stair to run on past.
    let id = run(&mut s, "railing", json!({"path": [[9000, 0], [12000, 0]], "type": "Middle rail"}))["ids"][0].as_u64().unwrap();
    let line = rail_line(&s, id, "Hand");
    let reach = line.iter().map(|p| p[0]).fold(f64::MAX, f64::min);
    assert!((reach - 9000.0).abs() < 0.5, "{line:?}");
    for (rail, why) in [
        (json!({"run_on": {"ends": "wall"}}), "bracket"),
        (json!({"run_on": {"ends": "guard"}}), "offset"),
        (json!({"run_on": {"top": 1e9}}), "3000"),
        (json!({"run_on": {"bottom": -1}}), "treads"),
    ] {
        let mut r = json!({"name": "Hand", "width": 38, "height": 900});
        r.as_object_mut().unwrap().extend(rail.as_object().unwrap().clone());
        let e = fails(&mut s, "type", json!({"category": "railing", "name": "Bad", "rails": [r]}));
        assert!(e.contains(why), "{e}");
    }
}

#[test]
fn the_inside_handrail_goes_round_a_tight_well_unbroken_at_its_own_height() {
    for well in [0.0, 150.0, 300.0] {
        let mut s = Session::new();
        commercial(&mut s);
        run(&mut s, "type", json!({"category": "railing", "name": "Guard", "transition": "raised"}));
        let path = json!([{"to": [0, 3000]}, {"to": [1200.0 + well, 3000], "landing": true}, {"to": [1200.0 + well, -4000]}]);
        let stair = run(&mut s, "stair", json!({"start": [0, 0], "width": 1200, "path": path}))["id"].as_u64().unwrap();
        let id = run(&mut s, "railing", json!({"host": stair, "side": "right", "type": "Guard"}))["ids"][0].as_u64().unwrap();
        let Some(Element::Railing(rl)) = s.model.elements.get(id) else { panic!() };
        let made = crate::railings::parts(&s.model, rl);
        let hands = made.iter().filter(|p| !p.bracket && p.at.kind == RailingPartKind::Rail && p.at.name == "Hand").count();
        assert_eq!(hands, 1, "one piece round a well of {well}");
        // Never lower than its height over the steps and the landing it passes, nor up in the guard's top rail.
        let line = crate::stairs::railing(&s.model, rl);
        // Where it runs on past the stair's top there is no line under it.
        let top = line.last().unwrap().0.1;
        for p in rail_line(&s, id, "Hand").into_iter().filter(|p| p[1] > top + 1.0) {
            let c = P2(p[0], p[1]);
            let near = line.windows(2).map(|w| {
                let k = crate::geom::param_on_segment(c, w[0].0, w[1].0);
                (c.dist(w[0].0 + (w[1].0 - w[0].0) * k), w[0].1.max(w[1].1))
            });
            let z = near.min_by(|a, b| a.0.total_cmp(&b.0)).unwrap().1;
            assert!(p[2] - z < 914.0 + 120.0, "a well of {well}: {} over {z} at {p:?}", p[2] - z);
        }
    }
}

/// A core of three storeys, its stair round a 150 mm well with walls about it, and its railings: the stair, and each railing with its
/// side and the storey it goes up.
fn core(s: &mut Session) -> (u64, Vec<(u64, Side, Option<Guid>)>) {
    let two = s.model.levels().iter().find(|(_, l)| l.name == "Level 2").unwrap().0;
    run(s, "delete", json!({"ids": [two]}));
    for (i, z) in [3600, 7200, 10800, 14400].into_iter().enumerate() {
        run(s, "level", json!({"name": format!("C{}", i + 2), "elevation": z}));
    }
    run(
        s,
        "type",
        json!({"category": "railing", "name": "Core guard", "transition": "raised",
            "rails": [{"name": "Top", "width": 45, "depth": 45, "height": 1067, "role": "guard"},
                {"name": "Hand", "shape": "circle", "width": 38, "height": 914, "offset": -85, "at_posts": "beside", "role": "handrail",
                    "corner": 70, "bend": 60, "bracket": {}, "run_on": "code"}],
            "posts": [{"name": "Post", "width": 45, "depth": 45, "spacing": 1200, "top": "Top"},
                {"name": "Picket", "kind": "baluster", "width": 14, "depth": 14, "spacing": 110, "top": "Top"}]}),
    );
    let path = json!([{"to": [0, 3120]}, {"to": [1350, 3120], "landing": true}, {"to": [1350, 0]}]);
    let stair = json!({"start": [0, 0], "path": path, "width": 1200, "tread": 280, "multistorey": true, "top_level": "C4"});
    let stair = run(s, "stair", stair)["id"].as_u64().unwrap();
    let made = run(s, "railing", json!({"host": stair, "type": "Core guard"}));
    let of = made["ids"].as_array().unwrap().iter().map(|id| {
        let id = id.as_u64().unwrap();
        let Some(Element::Railing(rl)) = s.model.elements.get(id) else { panic!() };
        (id, rl.side.unwrap(), rl.storey)
    });
    let of = of.collect();
    (stair, of)
}

#[test]
fn a_railing_goes_up_a_stair_core_as_one_round_its_well_and_closes_it_at_the_top() {
    let mut s = Session::new();
    let (stair, made) = core(&mut s);
    // The well is to the right going up; people cross on the left at each floor.
    let well: Vec<_> = made.iter().filter(|x| x.1 == Side::Right).collect();
    assert_eq!((well.len(), well[0].2), (1, None), "{made:?}");
    assert_eq!(made.iter().filter(|x| x.1 == Side::Left && x.2.is_some()).count(), 3, "{made:?}");
    let Some(Element::Railing(rl)) = s.model.elements.get(well[0].0) else { panic!() };
    assert!(rl.close_top);
    let line = crate::stairs::railing(&s.model, rl);
    let fell = line.windows(2).map(|w| w[0].1 - w[1].1).fold(0.0, f64::max);
    assert!(fell < 1.0, "it only climbs: {fell}");
    assert!(line[0].1 < 400.0 && (line.last().unwrap().1 - 10800.0).abs() < 1.0, "{line:?}");
    // Round the well at each floor, clear of the steps; and at the top on over the flight below.
    // The flight up stops short of the one that goes on: straight on along the floor's edge, and square across.
    assert!(line.windows(2).all(|w| (w[0].0.0 - w[1].0.0).abs() < 0.1 || (w[0].0.1 - w[1].0.1).abs() < 0.1), "{line:?}");
    for z in [3600.0, 7200.0] {
        let over = line.iter().filter(|q| q.1 >= z - 1.0 && q.1 < z + 400.0 && q.0.1 < 0.0).count();
        assert!(over >= 2, "it crosses in front of the first risers at {z}: {line:?}");
    }
    assert!((line.last().unwrap().0.0 - -550.0).abs() < 1.0 && line.last().unwrap().0.1 < 0.0, "{line:?}");
    let parts = railings::parts(&s.model, rl);
    let tall = parts.iter().filter(|p| p.at.kind == RailingPartKind::Baluster).flat_map(|p| p.piece.prisms());
    let tall = tall.map(|(ring, low, high)| high.at(ring[0]) - low.at(ring[0])).fold((f64::MAX, 0.0), |(a, b), h| (h.min(a), h.max(b)));
    assert!(tall.0 > 500.0 && tall.1 < 1500.0, "{tall:?}");
    // The handrail ends with the stair, run on and back to the guard; the guard goes on.
    let far = |name: &str| {
        let rails = parts.iter().filter(|p| p.at.name == name && !p.bracket);
        rails.filter_map(|p| if let Piece::Sweep { path, .. } = &p.piece { path.last().copied() } else { None }).next_back().unwrap()
    };
    assert!((far("Top")[0] - -550.0).abs() < 60.0 && far("Hand")[0] > 700.0, "{:?} {:?}", far("Top"), far("Hand"));
    let arms = parts.iter().filter(|p| p.bracket).count();
    assert!(arms > 12, "brackets all the way up: {arms}");
    // On every floor's plan.
    let view = crate::render::View { angle: 0.0, scale: 0.1, cx: 700.0, cy: 1700.0, width: 800, height: 800 };
    for level in s.model.levels().into_iter().filter(|(_, l)| l.elevation < 10801.0).map(|(id, _)| id).collect::<Vec<_>>() {
        let drawing = crate::render::draw(&s.model, level, view);
        let drawn = drawing.owners.iter().filter(|o| **o == Some(well[0].0)).count();
        if s.model.elevation(s.model.guid(level)) % 3600.0 == 0.0 {
            assert!(drawn > 10, "on the plan at {}: {drawn}", s.model.elevation(s.model.guid(level)));
        }
    }
    // A storey more: the well's railing goes on, and the other side has one there.
    let count = |s: &Session| s.model.elements.values().filter(|e| matches!(e, Element::Railing(_))).count();
    assert_eq!(count(&s), 4);
    run(&mut s, "modify", json!({"id": stair, "top_level": "C5"}));
    assert_eq!(count(&s), 5);
    let Some(Element::Railing(rl)) = s.model.elements.get(well[0].0) else { panic!() };
    assert!((crate::stairs::railing(&s.model, rl).last().unwrap().1 - 14400.0).abs() < 1.0);
    // Apart, each storey's stair has its own.
    run(&mut s, "stair_storeys", json!({"id": stair}));
    let on = |s: &Session| {
        let own = s.model.elements.values().filter_map(|e| if let Element::Railing(rl) = e { Some(rl.clone()) } else { None });
        own.collect::<Vec<_>>()
    };
    let apart = on(&s);
    assert_eq!((apart.len(), apart.iter().filter(|r| r.close_top).count()), (8, 1));
    assert!(apart.iter().all(|r| r.storey.is_none() && !railings::parts(&s.model, r).is_empty()));
    run(&mut s, "undo", json!({}));
    // Two fewer: theirs go with them, and come back with an undo.
    run(&mut s, "modify", json!({"id": stair, "top_level": "C3"}));
    assert_eq!(count(&s), 3);
    run(&mut s, "undo", json!({}));
    assert_eq!(count(&s), 5);
    // Its landings, one over another, each at its own height.
    let r = run(&mut s, "railing_junction", json!({"id": well[0].0}));
    let heights: Vec<f64> = r["landings"].as_array().unwrap().iter().map(|l| l["z"].as_f64().unwrap().round()).collect();
    assert!(heights.len() > 3 && heights.windows(2).all(|w| w[0] < w[1]), "{heights:?}");
}

#[test]
fn close_top_is_for_the_side_of_a_well() {
    let mut s = Session::new();
    let straight = run(&mut s, "stair", json!({"start": [0, 0], "end": [4000, 0], "width": 1000}))["id"].as_u64().unwrap();
    let e = s.execute("railing", &json!({"host": straight, "close_top": true})).unwrap_err().to_string();
    assert!(e.contains("well"), "{e}");
    // One storey round a well: open at the top unless it says.
    let path = json!([{"to": [0, 2800]}, {"to": [1300, 2800], "landing": true}, {"to": [1300, 0]}]);
    let u = run(&mut s, "stair", json!({"start": [0, 9000], "angle": 90, "width": 1000, "height": 3000}));
    assert!(u["id"].is_u64());
    let u = run(&mut s, "stair", json!({"start": [0, 0], "path": path, "width": 1000, "height": 3000}))["id"].as_u64().unwrap();
    let closed = |s: &Session, made: &serde_json::Value| {
        let on = made["ids"].as_array().unwrap().iter().filter_map(|id| s.model.elements.get(id.as_u64().unwrap()));
        on.filter(|e| matches!(e, Element::Railing(rl) if rl.close_top)).count()
    };
    let made = run(&mut s, "railing", json!({"host": u}));
    assert_eq!(closed(&s, &made), 0);
    let made = run(&mut s, "railing", json!({"host": u, "close_top": true}));
    assert_eq!(closed(&s, &made), 1);
}

#[test]
fn a_stair_with_railings_made_a_core_has_them_as_one_drawn_on_the_core() {
    let mut s = Session::new();
    let (stair, _) = core(&mut s);
    let lines = |s: &Session| {
        let mut all: Vec<_> = (s.model.elements.values())
            .filter_map(|e| if let Element::Railing(rl) = e { Some(rl) } else { None })
            .map(|rl| (rl.side == Some(Side::Left), rl.close_top, rl.flip, format!("{:.0?}", crate::stairs::railing(&s.model, rl))))
            .collect();
        all.sort();
        all
    };
    let drawn = lines(&s);
    let ids: Vec<_> = s.model.elements.iter().filter(|(_, e)| e.category() == "railing").map(|(id, _)| *id).collect();
    run(&mut s, "delete", json!({"ids": ids}));
    run(&mut s, "modify", json!({"id": stair, "multistorey": false, "top_level": "C2"}));
    run(&mut s, "railing", json!({"host": stair, "type": "Core guard"}));
    assert_eq!(lines(&s).len(), 2);
    // Multistorey first, then its top, as a hand does in Properties.
    run(&mut s, "modify", json!({"id": stair, "multistorey": true}));
    run(&mut s, "modify", json!({"id": stair, "top_level": "C4"}));
    assert_eq!(lines(&s), drawn);
}

#[test]
fn a_core_with_a_storey_too_low_for_its_flights_has_a_railing_on_each() {
    let mut s = Session::new();
    // The project's own second level stands 600 mm under the first of the core's.
    let two = s.model.levels().iter().find(|(_, l)| l.name == "Level 2").unwrap().0;
    run(&mut s, "modify", json!({"id": two, "elevation": 3000}));
    for (i, z) in [3600, 7200].into_iter().enumerate() {
        run(&mut s, "level", json!({"name": format!("C{}", i + 2), "elevation": z}));
    }
    let path = json!([{"to": [0, 3120]}, {"to": [1350, 3120], "landing": true}, {"to": [1350, 0]}]);
    let stair = json!({"start": [0, 0], "path": path, "width": 1200, "tread": 280, "multistorey": true, "top_level": "C3"});
    let stair = run(&mut s, "stair", stair)["id"].as_u64().unwrap();
    run(&mut s, "railing", json!({"host": stair}));
    let mut n = 0;
    for e in s.model.elements.values() {
        let Element::Railing(rl) = e else { continue };
        let line = crate::stairs::railing(&s.model, rl);
        assert!(rl.storey.is_some(), "one for each storey");
        assert!(line.windows(2).all(|w| (w[0].0.0 - w[1].0.0).abs() < 0.1 || (w[0].0.1 - w[1].0.1).abs() < 0.1), "{line:?}");
        n += 1;
    }
    assert_eq!(n, 6);
}

#[test]
fn a_handrail_along_a_line_of_its_own_ends_where_it_was_drawn() {
    let mut s = Session::new();
    for ends in ["open", "guard", "wall", "floor"] {
        let bracket = if ends == "wall" { json!({"to": "wall", "reach": 60, "spacing": 1200}) } else { Value::Null };
        run(
            &mut s,
            "type",
            json!({"category": "railing", "name": "Hand", "rails": [{"name": "Hand", "shape": "circle", "width": 38, "height": 914,
                "role": "handrail", "offset": -80, "bracket": bracket,
                "run_on": {"top": 304.8, "bottom": 1, "ends": ends}}]}),
        );
        let id = run(&mut s, "railing", json!({"path": [[0, 0], [4000, 0]], "type": "Hand"}))["ids"][0].as_u64().unwrap();
        let path = rail_line(&s, id, "Hand");
        let (lo, hi) = path.iter().fold((f64::MAX, f64::MIN), |(lo, hi), p| (lo.min(p[0]), hi.max(p[0])));
        assert!(lo > -100.0 && hi < 4100.0, "{ends}: {lo} to {hi}");
        run(&mut s, "delete", json!({"ids": [id]}));
    }
}
