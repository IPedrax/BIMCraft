//! Irrigation pipes driven through commands: their category, following the ground, drip lines.

use serde_json::{Value, json};

use crate::engine::Session;
use crate::model::{Element, Id};

fn run(s: &mut Session, id: &str, p: Value) -> Value {
    s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"))
}

fn refused(s: &mut Session, id: &str, p: Value) -> String {
    let before = s.model.clone();
    let e = s.execute(id, &p).expect_err(&format!("{id} {p} should be refused"));
    assert!(s.model == before, "a refused {id} changes nothing");
    e
}

fn ids(r: &Value) -> Vec<Id> {
    r["ids"].as_array().map(|a| a.iter().filter_map(Value::as_u64).collect()).unwrap_or_default()
}

/// A new project whose ground type is one plain solid.
fn plain() -> Session {
    let mut s = Session::new();
    if let Some(t) = s.model_mut().types.toposolid.get_mut("Generic - 300mm") {
        t.layers.clear();
        t.contours.clear();
    }
    s
}

/// A 10 m square of ground folded along x = 5000: rising 0.2 mm a mm to a ridge 1000 high, then falling as much. Its id.
fn ridge(s: &mut Session) -> Id {
    let points = json!([[0, 0, 0], [0, 10000, 0], [5000, 0, 1000], [5000, 10000, 1000], [10000, 0, 0], [10000, 10000, 0]]);
    let boundary = json!([[0, 0], [10000, 0], [10000, 10000], [0, 10000]]);
    run(s, "toposolid", json!({"boundary": boundary, "points": points}))["id"].as_u64().unwrap_or_default()
}

fn guid(s: &Session, id: Id) -> String {
    s.model.guid(id).to_string()
}

/// The ground's height at x along the ridge.
fn ground(x: f64) -> f64 {
    if x <= 5000.0 { 0.2 * x } else { 0.2 * (10000.0 - x) }
}

fn json_of(s: &Session, id: Id) -> Value {
    crate::commands::element_json(&s.model, id)
}

/// The 3D centre line of following run `id` and its outside diameter.
fn line(s: &Session, id: Id) -> (Vec<[f64; 3]>, f64) {
    let e = s.model.elements.get(id).expect("the run");
    let g = s.model.run_geom(e).expect("its geometry");
    let r = e.run().expect("a run");
    (crate::irrigation::follow::line(&s.model, r).expect("it follows the ground"), g.width)
}

fn fittings(s: &Session) -> Vec<Id> {
    s.model.elements.iter().filter(|(_, e)| matches!(e, Element::Component(c) if c.fitting.is_some())).map(|(id, _)| *id).collect()
}

// ---- WP-I1: the categories ----

#[test]
fn an_irrigation_pipe_is_a_pipe_carrier_and_takes_fittings() {
    let mut s = Session::new();
    let made = ids(&run(&mut s, "irrigation_pipe", json!({"points": [[0, 0], [3000, 0], [3000, 2000]], "type": "PE Irrigation"})));
    assert_eq!(made.len(), 2);
    for id in &made {
        let e = s.model.elements.get(*id).expect("made");
        assert_eq!(e.category(), "irrigationpipe");
        assert_eq!(crate::routing::preference::routed(e).map(|(c, _)| c), Some(crate::routing::Carrier::Pipe));
    }
    // The elbow at its corner, one of the irrigation fittings its type's routing preference names.
    let f = fittings(&s);
    assert_eq!(f.len(), 1, "one elbow at the corner");
    let Some(Element::Component(c)) = s.model.elements.get(f[0]) else { panic!("a fitting") };
    assert!(c.family.contains("Insert Elbow"), "the irrigation elbow, not {}", c.family);
    // It joins a pipe, as two pipes join: one network.
    run(&mut s, "pipe", json!({"points": [[3000, 2000], [3000, 4000]]}));
    let n = run(&mut s, "network", json!({}));
    assert_eq!(n["groups"].as_array().map(Vec::len), Some(1), "{n}");
}

#[test]
fn irrigation_categories_have_vg_rows_and_ifc_classes() {
    for key in ["irrigationpipe", "irrigationsprinkler", "irrigationvalve"] {
        assert!(crate::graphics::MODEL.contains(&key), "a Visibility/Graphics row for {key}");
    }
    use crate::family::Category;
    assert_eq!(Category::IrrigationSprinkler.ifc().0, "IFCFLOWTERMINAL");
    assert_eq!(Category::IrrigationValve.ifc().0, "IFCVALVE");
    let mut s = Session::new();
    run(&mut s, "irrigation_pipe", json!({"points": [[0, 0], [3000, 0]]}));
    let ifc = crate::ifc::export(&s.model);
    assert!(ifc.lines().any(|l| l.contains("IFCPIPESEGMENT(") && l.contains("'IRRIGATION'")), "an irrigation pipe segment");
}

#[test]
fn irrigation_pipes_schedule_in_their_own_category() {
    let mut s = Session::new();
    run(&mut s, "irrigation_pipe", json!({"points": [[0, 0], [3000, 0]]}));
    run(&mut s, "pipe", json!({"points": [[0, 2000], [3000, 2000]]}));
    let t = run(&mut s, "schedule", json!({"category": "irrigationpipe"}));
    let rows = t["rows"].as_array().map(Vec::len).unwrap_or_default();
    assert_eq!(rows, 1, "only the irrigation pipe: {t}");
}

// ---- WP-I2: following the ground ----

#[test]
fn an_irrigation_pipe_follows_the_ground_at_its_depth_through_a_fold() {
    let mut s = plain();
    let topo = ridge(&mut s);
    let host = guid(&s, topo);
    let r = run(
        &mut s,
        "irrigation_pipe",
        json!({"points": [[1000, 5000], [9000, 5000]], "type": "PE Irrigation", "follow": {"host": host, "depth": 300}}),
    );
    let id = ids(&r)[0];
    let (pts, _) = line(&s, id);
    // Its centre line is 300 under the ground at every point: its start, the ridge, its end.
    for x in [1000.0, 5000.0, 9000.0] {
        let p = pts.iter().find(|p| (p[0] - x).abs() < 1e-6).unwrap_or_else(|| panic!("a point at x = {x}: {pts:?}"));
        assert!((p[2] - (ground(x) - 300.0)).abs() < 1e-6, "at x = {x}: {p:?}");
    }
    assert_eq!(pts.len(), 3, "it breaks at the ridge only: {pts:?}");
    // Its ends are what joints see; its length runs along the ground.
    let j = json_of(&s, id);
    let along = 2.0 * (4000.0f64.powi(2) + 800.0f64.powi(2)).sqrt();
    assert!((j["length"].as_f64().unwrap_or_default() - along).abs() < 0.02, "{j}");
    assert!((j["axis"][0][2].as_f64().unwrap_or_default() - (ground(1000.0) - 300.0)).abs() < 0.01, "{j}");
    assert_eq!(j["follow"]["depth"], json!(300.0), "{j}");
}

#[test]
fn following_is_checked_depth_host_and_ground() {
    let mut s = plain();
    let topo = ridge(&mut s);
    let host = guid(&s, topo);
    let e = refused(&mut s, "irrigation_pipe", json!({"points": [[1000, 5000], [9000, 5000]], "follow": {"host": host, "depth": 6000}}));
    assert!(e.contains("depth"), "{e}");
    let e = refused(&mut s, "irrigation_pipe", json!({"points": [[1000, 5000], [12000, 5000]], "follow": {"host": host, "depth": 300}}));
    assert!(e.contains("leaves its ground"), "{e}");
    let level = s.model.levels().first().map(|(id, _)| s.model.guid(*id).to_string()).unwrap_or_default();
    let e = refused(&mut s, "irrigation_pipe", json!({"points": [[1000, 5000], [9000, 5000]], "follow": {"host": level, "depth": 300}}));
    assert!(e.contains("no toposolid"), "{e}");
    let e = refused(&mut s, "duct", json!({"points": [[1000, 5000], [9000, 5000]], "follow": {"host": host, "depth": 300}}));
    assert!(e.contains("follow"), "{e}");
}

#[test]
fn freezing_keeps_heights_and_drops_follow() {
    let mut s = plain();
    let topo = ridge(&mut s);
    let host = guid(&s, topo);
    let id =
        ids(&run(&mut s, "irrigation_pipe", json!({"points": [[1000, 5000], [4000, 5000]], "follow": {"host": host, "depth": 300}})))[0];
    let before = json_of(&s, id)["axis"].clone();
    run(&mut s, "modify", json!({"id": id, "follow": null}));
    let r = s.model.elements.get(id).and_then(Element::run).cloned().expect("the run");
    assert!(r.follow.is_none());
    assert_eq!(json_of(&s, id)["axis"], before, "frozen where it stood");
    // Following again at another depth.
    run(&mut s, "modify", json!({"id": id, "follow": {"host": host, "depth": 500}}));
    let z0 = json_of(&s, id)["axis"][0][2].as_f64().unwrap_or_default();
    assert!((z0 - (ground(1000.0) - 500.0)).abs() < 0.01);
}

#[test]
fn editing_the_ground_moves_a_following_pipe_and_its_fittings() {
    let mut s = plain();
    let topo = ridge(&mut s);
    let host = guid(&s, topo);
    run(&mut s, "irrigation_pipe", json!({"points": [[1000, 2000], [4000, 2000], [4000, 6000]], "follow": {"host": host, "depth": 300}}));
    let f = fittings(&s);
    assert_eq!(f.len(), 1, "an elbow at the corner");
    let z = |s: &Session| {
        let Some(Element::Component(c)) = s.model.elements.get(f[0]) else { return f64::NAN };
        crate::routing::fitting::origin(&s.model, c)[2]
    };
    let before = z(&s);
    run(&mut s, "modify", json!({"id": topo, "offset": 500}));
    assert_eq!(fittings(&s), f, "the same elbow, moved: none placed or left behind");
    assert!((z(&s) - before - 500.0).abs() < 0.01, "the elbow rose with the ground: {} then {}", before, z(&s));
}

#[test]
fn a_pe_lateral_follows_a_fold_without_a_fitting_and_a_sharp_one_is_warned_of() {
    // A gentle fold: one pipe across it, no fitting, no warning.
    let mut s = plain();
    let topo = ridge(&mut s);
    let host = guid(&s, topo);
    run(&mut s, "irrigation_pipe", json!({"points": [[1000, 5000], [9000, 5000]], "follow": {"host": host, "depth": 300}}));
    assert!(fittings(&s).is_empty());
    let folds = |s: &Session| s.model.warnings().into_iter().filter(|w| w.contains("folds")).collect::<Vec<_>>();
    assert!(folds(&s).is_empty(), "{:?}", folds(&s));
    // A sharp fold over a short stretch: more than PE bends there.
    let mut s = plain();
    let points = json!([[0, 0, 0], [0, 10000, 0], [5000, 0, 2500], [5000, 10000, 2500], [10000, 0, 0], [10000, 10000, 0]]);
    let boundary = json!([[0, 0], [10000, 0], [10000, 10000], [0, 10000]]);
    let topo = run(&mut s, "toposolid", json!({"boundary": boundary, "points": points}))["id"].as_u64().unwrap_or_default();
    let host = guid(&s, topo);
    run(&mut s, "irrigation_pipe", json!({"points": [[4900, 5000], [5100, 5000]], "follow": {"host": host, "depth": 300}}));
    let w = folds(&s);
    assert_eq!(w.len(), 1, "{w:?}");
    assert!(w[0].contains("bends"), "{w:?}");
}

#[test]
fn network_sees_irrigation_pipes() {
    let mut s = plain();
    let topo = ridge(&mut s);
    let host = guid(&s, topo);
    run(&mut s, "irrigation_pipe", json!({"points": [[1000, 5000], [9000, 5000]], "follow": {"host": host, "depth": 300}}));
    run(&mut s, "irrigation_pipe", json!({"points": [[9000, 5000], [9000, 8000]], "follow": {"host": host, "depth": 300}}));
    let n = run(&mut s, "network", json!({}));
    assert_eq!(n["groups"].as_array().map(Vec::len), Some(1), "{n}");
    assert_eq!(n["open"].as_array().map(Vec::len), Some(2), "{n}");
}

// ---- WP-I3: drip lines ----

#[test]
fn a_drip_lines_flow_is_its_length_times_its_rate() {
    let mut s = Session::new();
    let rate = s.model.types.runs.get("irrigationpipe").and_then(|t| t.get("Drip Line 16 mm")).and_then(|t| t.drip.clone());
    let rate = rate.expect("a starter drip line").flow_l_h_per_m;
    let id = ids(&run(&mut s, "irrigation_pipe", json!({"points": [[0, 0], [10000, 0]], "type": "Drip Line 16 mm"})))[0];
    let j = json_of(&s, id);
    let want = 10.0 * rate / 60.0;
    assert!((j["flow_l_min"].as_f64().unwrap_or_default() - want).abs() < 0.001, "{j}");
    assert_eq!(j["drip_l_h_per_m"].as_f64(), Some(rate), "{j}");
    // A plain irrigation pipe gives none.
    let plain = ids(&run(&mut s, "irrigation_pipe", json!({"points": [[0, 2000], [10000, 2000]], "type": "PE Irrigation"})))[0];
    assert!(json_of(&s, plain).get("flow_l_min").is_none());
}

#[test]
fn an_instance_rate_overrides_the_types() {
    let mut s = Session::new();
    let id = ids(&run(&mut s, "irrigation_pipe", json!({"points": [[0, 0], [6000, 0]], "type": "Drip Line 16 mm", "drip": 4})))[0];
    let j = json_of(&s, id);
    assert!((j["flow_l_min"].as_f64().unwrap_or_default() - 6.0 * 4.0 / 60.0).abs() < 0.001, "{j}");
    run(&mut s, "modify", json!({"id": id, "drip": 2}));
    assert!((json_of(&s, id)["flow_l_min"].as_f64().unwrap_or_default() - 6.0 * 2.0 / 60.0).abs() < 0.001);
    // Only a drip line takes a rate of its own, and one in range.
    let e = refused(&mut s, "irrigation_pipe", json!({"points": [[0, 2000], [6000, 2000]], "type": "PE Irrigation", "drip": 4}));
    assert!(e.contains("drip"), "{e}");
    let e = refused(&mut s, "modify", json!({"id": id, "drip": -1}));
    assert!(e.contains("L/h"), "{e}");
    // A type made a drip line through `type`.
    run(
        &mut s,
        "type",
        json!({"category": "irrigationpipe", "name": "Drip 2.2", "width": 16, "round": true, "drip": {"flow_l_h_per_m": 2.2}}),
    );
    let t = s.model.types.runs.get("irrigationpipe").and_then(|t| t.get("Drip 2.2")).and_then(|t| t.drip.clone());
    assert_eq!(t.map(|d| d.flow_l_h_per_m), Some(2.2));
}

// ---- What is drawn of a following pipe ----

/// The highest and the lowest any triangle of `id` reaches.
fn reach(scene: &crate::view3d::Scene, id: Id) -> [f64; 2] {
    let span = scene.span_box(id).expect("it is drawn");
    let (lo, hi) = (span[0][2], span[1][2]);
    [lo, hi]
}

#[test]
fn a_following_pipes_body_goes_over_the_ridge_at_every_detail_and_in_its_systems_colour() {
    let mut s = plain();
    let topo = ridge(&mut s);
    let host = guid(&s, topo);
    let id =
        ids(&run(&mut s, "irrigation_pipe", json!({"points": [[1000, 5000], [9000, 5000]], "follow": {"host": host, "depth": 300}})))[0];
    let colour = s.model.system_colour_of(id).expect("the Irrigation system's colour");
    let solids = crate::view3d::solids(&s.model);
    for detail in crate::graphics::Detail::ALL {
        let look = crate::graphics::Look::with(&s.model, &crate::graphics::Graphics { detail, ..Default::default() });
        let own: Vec<_> = solids.iter().filter(|x| x.owner() == id && look.forms_show(x.vis(), false)).collect();
        let top = own.iter().flat_map(|x| x.corners()).map(|p| p[2]).fold(f64::MIN, f64::max);
        assert!((top - (ground(5000.0) - 300.0 + 10.0)).abs() < 5.0, "{detail:?}: its top is {top}, its centre 300 under the ridge");
        assert!(own.iter().all(|x| x.color() == crate::render::Rgb(colour[0], colour[1], colour[2])));
    }
}

#[test]
fn an_edit_of_the_ground_moves_a_following_pipe_in_a_kept_scene_and_its_kept_box() {
    let mut s = plain();
    let topo = ridge(&mut s);
    let host = guid(&s, topo);
    let id =
        ids(&run(&mut s, "irrigation_pipe", json!({"points": [[1000, 5000], [9000, 5000]], "follow": {"host": host, "depth": 300}})))[0];
    let mut boxes = crate::bounds::BoundsCache::default();
    let top = |b: crate::bounds::Bounds| if let crate::bounds::Bounds::Box([_, hi]) = b { hi[2] } else { f64::NAN };
    let was = top(boxes.get(&s.model, id));
    assert!((710.0..740.0).contains(&was), "its box holds the ridge: {was}");
    let (before, scene) = (std::sync::Arc::clone(&s.model), crate::view3d::Scene::new(&s.model));
    run(&mut s, "modify", json!({"id": topo, "offset": 500}));
    let kept = scene.update(&before, &s.model);
    assert_eq!(reach(&kept, id), reach(&crate::view3d::Scene::new(&s.model), id));
    assert!((reach(&kept, id)[1] - 1210.0).abs() < 5.0, "{:?}", reach(&kept, id));
    assert!((top(boxes.get(&s.model, id)) - was - 500.0).abs() < 0.01, "its box rose with the ground");
}

#[test]
fn a_following_pipe_is_a_disk_swept_along_the_ground_in_ifc() {
    let mut s = plain();
    let topo = ridge(&mut s);
    let host = guid(&s, topo);
    run(&mut s, "irrigation_pipe", json!({"points": [[1000, 5000], [9000, 5000]], "follow": {"host": host, "depth": 300}}));
    let ifc = crate::ifc::export(&s.model);
    let swept: Vec<&str> = ifc.lines().filter(|l| l.contains("IFCSWEPTDISKSOLID(")).collect();
    assert_eq!(swept.len(), 2, "one up to the ridge, one down: {swept:?}");
}

// ---- In plan ----

/// The lines of `id` in the first level's plan at `detail`: each one's subcategory and whether it is dashed.
fn in_plan(s: &mut Session, id: Id, detail: &str) -> Vec<(Option<&'static str>, bool)> {
    let level = s.model.levels()[0].0;
    run(s, "detail", json!({"view": level, "detail": detail}));
    let view = crate::render::View { cx: 5000.0, cy: 5000.0, scale: 0.1, width: 1000, height: 1000, angle: 0.0 };
    let d = crate::render::draw(&s.model, level, view);
    let own = d.prims.iter().enumerate().filter(|(i, _)| d.owners.get(*i) == Some(&Some(id)));
    own.filter_map(|(i, p)| match p {
        crate::render::Prim::Line { dash, .. } => Some((d.subs.get(i).copied().flatten(), dash.is_some())),
        _ => None,
    })
    .collect()
}

#[test]
fn a_pipe_under_flat_ground_shows_in_the_plan_though_it_lies_under_its_view_depth() {
    let mut s = plain();
    let topo = run(&mut s, "toposolid", json!({"boundary": [[0, 0], [10000, 0], [10000, 10000], [0, 10000]]}))["id"].as_u64().unwrap();
    let host = guid(&s, topo);
    let id =
        ids(&run(&mut s, "irrigation_pipe", json!({"points": [[1000, 5000], [9000, 5000]], "follow": {"host": host, "depth": 900}})))[0];
    for detail in ["coarse", "medium", "fine"] {
        assert!(!in_plan(&mut s, id, detail).is_empty(), "{detail}");
    }
}

#[test]
fn a_drip_line_is_one_dotted_line_of_its_own_subcategory_in_plan() {
    let mut s = plain();
    let drip =
        ids(&run(&mut s, "irrigation_pipe", json!({"points": [[1000, 5000], [9000, 5000]], "type": "Drip Line 16 mm", "offset": 100})))[0];
    let plain =
        ids(&run(&mut s, "irrigation_pipe", json!({"points": [[1000, 7000], [9000, 7000]], "type": "PE Irrigation", "offset": 100})))[0];
    for detail in ["coarse", "medium", "fine"] {
        assert_eq!(in_plan(&mut s, drip, detail), [(Some("dripline"), true)], "{detail}");
        assert!(in_plan(&mut s, plain, detail).iter().all(|l| *l == (None, false)), "{detail}");
    }
}

#[test]
fn an_edit_of_the_ground_redraws_a_kept_plan_and_a_hole_under_the_pipe_is_refused() {
    let mut s = plain();
    let topo = run(&mut s, "toposolid", json!({"boundary": [[0, 0], [10000, 0], [10000, 10000], [0, 10000]]}))["id"].as_u64().unwrap();
    let host = guid(&s, topo);
    let id =
        ids(&run(&mut s, "irrigation_pipe", json!({"points": [[1000, 5000], [9000, 5000]], "follow": {"host": host, "depth": 900}})))[0];
    // Kept and drawn again (each held to the whole plan drawn again): its ground raised over the storey takes it out of the plan
    // with it, though nothing of the pipe's own changed; lowered, it is back.
    let level = s.model.levels()[0].0;
    let view = crate::render::View { cx: 5000.0, cy: 5000.0, scale: 0.1, width: 1000, height: 1000, angle: 0.0 };
    let (mut kept, mut again) = (None, false);
    for (offset, seen) in [(0, true), (600, true), (20_000, false), (0, true)] {
        run(&mut s, "modify", json!({"id": topo, "offset": offset}));
        let (d, now) = crate::render::draw_near_kept(&s.model, level, view, false, kept.take());
        assert_eq!(d.owners.contains(&Some(id)), seen, "ground at {offset}");
        again |= now.again;
        kept = Some(now);
    }
    assert!(again, "never drawn again from what was kept");
    // Its ground made smaller than it: refused, and the model is as it was.
    let was = s.model.elements.len();
    let refused = s.execute("modify", &json!({"id": topo, "boundary": [[0, 0], [4000, 0], [4000, 10000], [0, 10000]]}));
    assert!(refused.is_err_and(|e| e.contains("leaves its ground")), "the ground can't leave the pipe hanging");
    assert_eq!(s.model.elements.len(), was);
}

#[test]
fn a_following_pipe_points_at_its_ground_which_cannot_go_from_under_it() {
    let mut s = plain();
    let topo = run(&mut s, "toposolid", json!({"boundary": [[0, 0], [10000, 0], [10000, 10000], [0, 10000]]}))["id"].as_u64().unwrap();
    let host = guid(&s, topo);
    let id =
        ids(&run(&mut s, "irrigation_pipe", json!({"points": [[1000, 5000], [9000, 5000]], "follow": {"host": host, "depth": 900}})))[0];
    let ground = s.model.guid(topo);
    assert!(s.model.elements.get(id).unwrap().refs().contains(&ground));
    assert!(s.model.lookup().referrers(&ground).any(|x| x == id));
    assert!(s.execute("delete", &json!({"ids": [topo]})).is_err(), "it would hang in the air");
    // Both together, or the ground alone once the pipe is frozen where it stands.
    run(&mut s, "modify", json!({"id": id, "follow": null}));
    run(&mut s, "delete", json!({"ids": [topo]}));
    assert!(s.model.elements.get(id).is_some());
    run(&mut s, "undo", json!({}));
    run(&mut s, "undo", json!({}));
    run(&mut s, "delete", json!({"ids": [topo, id]}));
    assert!(s.model.elements.get(id).is_none());
}

#[test]
fn the_depth_alone_lays_a_pipe_deeper_freezes_it_and_lays_it_again() {
    let mut s = plain();
    let topo = run(&mut s, "toposolid", json!({"boundary": [[0, 0], [10000, 0], [10000, 10000], [0, 10000]]}))["id"].as_u64().unwrap();
    let id = ids(&run(&mut s, "irrigation_pipe", json!({"points": [[1000, 5000], [9000, 5000]], "offset": 100})))[0];
    let said = |s: &mut Session| json_of(s, id);
    // It lies at its offsets: told a depth, it goes under the ground beneath its start.
    run(&mut s, "modify", json!({"id": id, "follow_depth": 300}));
    let v = said(&mut s);
    assert_eq!((v["follow"]["host"].as_str(), v["follow_depth"].as_f64()), (Some(guid(&s, topo).as_str()), Some(300.0)), "{v}");
    run(&mut s, "modify", json!({"id": id, "follow_depth": 450}));
    assert_eq!(said(&mut s)["follow_depth"], 450.0);
    let at = said(&mut s)["axis"].clone();
    run(&mut s, "modify", json!({"id": id, "follow_depth": null}));
    let v = said(&mut s);
    assert!(v["follow"].is_null() && v["axis"] == at, "frozen where it stood: {v}");
    let off = ids(&run(&mut s, "irrigation_pipe", json!({"points": [[21000, 5000], [29000, 5000]], "offset": 100})))[0];
    assert!(s.execute("modify", &json!({"id": off, "follow_depth": 300})).is_err_and(|e| e.contains("no toposolid")));
}

// ---- Laterals off a main ----

#[test]
fn laterals_of_any_size_join_a_main_along_the_ground_with_tees_that_lie_on_its_slope() {
    let mut s = plain();
    let topo = ridge(&mut s);
    let follow = json!({"host": guid(&s, topo), "depth": 300});
    run(
        &mut s,
        "irrigation_pipe",
        json!({"points": [[500, 1500], [9500, 1500]], "type": "PVC Irrigation Main", "size": 50, "follow": follow}),
    );
    // One up each side of the ridge, of another size than the main.
    for x in [3000, 7000] {
        let r = run(&mut s, "irrigation_pipe", json!({"points": [[x, 1500], [x, 8000]], "size": 32, "follow": follow}));
        assert_eq!(r["fittings"]["placed"].as_array().map(Vec::len), Some(1), "a tee at {x}: {r}");
        assert_eq!(r["fittings"]["warnings"], json!([]), "{r}");
    }
    let n = run(&mut s, "network", json!({}));
    assert_eq!(n["groups"].as_array().map(Vec::len), Some(1), "one network: {n}");
    // The main's three parts run along the ground: together as long as it goes up and down.
    let along: f64 = n["edges"].as_array().unwrap().iter().map(|e| e["length"].as_f64().unwrap_or_default()).sum();
    let want = 9000.0 * 1.04_f64.sqrt() + 2.0 * 6500.0;
    assert!((along - want).abs() < 1.0, "{along} and not {want}");
    // Each tee's run lies on the slope, and its connectors on the pipes' line.
    for f in fittings(&s) {
        let Some(Element::Component(c)) = s.model.elements.get(f) else { panic!("a tee") };
        for (_, at, dir) in s.model.component_connectors(c) {
            let (at, dir) = (at.unwrap(), dir.unwrap());
            if (at[1] - 1500.0).abs() < 1.0 {
                assert!((at[2] - (ground(at[0]) - 300.0)).abs() < 0.5, "{at:?} off the line");
                assert!((dir[2].abs() - 0.2 / 1.04_f64.sqrt()).abs() < 0.01, "{dir:?} off the slope");
            }
        }
    }
}

#[test]
fn a_main_passing_over_a_laterals_open_end_across_the_ridge_is_joined_there_too() {
    let mut s = plain();
    let topo = ridge(&mut s);
    let follow = json!({"host": guid(&s, topo), "depth": 300});
    run(&mut s, "irrigation_pipe", json!({"points": [[3000, 1500], [3000, 8000]], "size": 50, "follow": follow}));
    let r = run(
        &mut s,
        "irrigation_pipe",
        json!({"points": [[500, 1500], [9500, 1500]], "type": "PVC Irrigation Main", "size": 50, "follow": follow}),
    );
    assert_eq!(r["fittings"]["placed"].as_array().map(Vec::len), Some(1), "{r}");
    assert_eq!(run(&mut s, "network", json!({}))["groups"].as_array().map(Vec::len), Some(1));
}

#[test]
fn a_pointer_finds_a_following_pipe_where_it_lies_not_on_the_line_between_its_ends() {
    let mut s = plain();
    let topo = ridge(&mut s);
    let host = guid(&s, topo);
    let id =
        ids(&run(&mut s, "irrigation_pipe", json!({"points": [[500, 1500], [9500, 1500]], "follow": {"host": host, "depth": 300}})))[0];
    let level = s.model.levels()[0].0;
    let z = crate::routing::draw::height_at(&s.model, level, crate::geom::P2(3000.0, 1500.0), crate::routing::Carrier::Pipe, 0.0);
    assert!((z.unwrap() - (ground(3000.0) - 300.0)).abs() < 0.01, "{z:?}");
    let at = |p: [f64; 3]| Some((p[0], p[2]));
    let reach = crate::routing::draw::Near { point: 1.0, line: 5.0 };
    let c = crate::routing::draw::centre_near(&s.model, &|_| true, &at, (3000.0, ground(3000.0) - 300.0), reach).expect("caught");
    assert_eq!(c.id, id);
    assert!(
        crate::routing::draw::centre_near(&s.model, &|_| true, &at, (3000.0, ground(500.0) - 300.0), reach).is_none(),
        "nothing lies there"
    );
}

#[test]
fn re_grading_a_pipe_that_follows_the_ground_is_refused() {
    let mut s = plain();
    let topo = ridge(&mut s);
    let host = guid(&s, topo);
    let id =
        ids(&run(&mut s, "irrigation_pipe", json!({"points": [[500, 1500], [4500, 1500]], "follow": {"host": host, "depth": 300}})))[0];
    let e = s.execute("slope", &json!({"ids": [id], "percent": 1})).expect_err("its slope is the ground's");
    assert!(e.contains("follows the ground"), "{e}");
}

#[test]
fn a_line_passing_over_another_along_the_ground_breaks_the_lower_one_in_plan() {
    let mut s = plain();
    let topo = ridge(&mut s);
    let host = guid(&s, topo);
    let (deep, shallow) = (json!({"host": host, "depth": 300}), json!({"host": host, "depth": 100}));
    // Between its ends, at the foot of the ridge, the drip line's straight line would pass under the lateral.
    let lateral = ids(&run(&mut s, "irrigation_pipe", json!({"points": [[4000, 1500], [4000, 8000]], "size": 50, "follow": deep})))[0];
    let drip =
        ids(&run(&mut s, "irrigation_pipe", json!({"points": [[500, 5000], [9500, 5000]], "type": "Drip Line 16 mm", "follow": shallow})))
            [0];
    assert_eq!(in_plan(&mut s, drip, "coarse").len(), 1, "the drip line runs on over it");
    assert_eq!(in_plan(&mut s, lateral, "coarse").len(), 2, "the lateral is broken under it");
}

#[test]
fn a_pipe_cut_in_the_ground_shows_over_its_layers_in_a_section() {
    let mut s = Session::new();
    let topo = ridge(&mut s);
    let host = guid(&s, topo);
    let id = ids(&run(
        &mut s,
        "irrigation_pipe",
        json!({"points": [[500, 1500], [9500, 1500]], "size": 110, "follow": {"host": host, "depth": 300}}),
    ))[0];
    let v = run(&mut s, "section", json!({"name": "S", "start": [3000, 0], "end": [3000, 9000], "depth": 3000}))["id"].as_u64().unwrap();
    let view = crate::render::section_fit(&s.model, v, 1200, 800);
    let d = crate::render::section(&s.model, v, view);
    // Its outline is there, and no fill of the ground's comes after it.
    let last = |x: Id| d.owners.iter().rposition(|o| *o == Some(x));
    let first = d.owners.iter().position(|o| *o == Some(id)).expect("the pipe is drawn");
    assert!(last(id) > last(topo), "{first}");
    let lines = d.prims.iter().zip(&d.owners).filter(|(p, o)| **o == Some(id) && matches!(p, crate::render::Prim::Line { .. })).count();
    assert!(lines > 0, "its edge is inked");
}

/// Random edits of a garden: the ground raised and shaped, mains, laterals and drip lines laid, moved, frozen and deleted. Every
/// cache the engine keeps is held to its twin made whole at each step (the ports, the tile index, the fittings solved, the check
/// of what changed), and here the plan drawn again, the kept 3D scene and the kept boxes.
#[test]
fn random_edits_of_a_garden_leave_every_cache_as_made_whole() {
    use crate::oracle_tests::Dice;
    for seed in [3u64, 11, 14, 29] {
        let mut s = plain();
        let topo = ridge(&mut s);
        let host = guid(&s, topo);
        let level = s.model.levels()[0].0;
        let view = crate::render::View { cx: 5000.0, cy: 5000.0, scale: 0.05, width: 600, height: 600, angle: 0.0 };
        let mut dice = Dice(seed);
        let mut kept = None;
        let mut boxes = crate::bounds::BoundsCache::default();
        let mut done = 0;
        for step in 0..40 {
            let pipes: Vec<Id> = s.model.elements.iter().filter(|(_, e)| e.category() == "irrigationpipe").map(|(id, _)| *id).collect();
            let one = pipes.get(dice.below(pipes.len())).copied();
            // On a grid of half metres, so ends and sides meet.
            let mut at = || json!([500 + 500 * dice.below(19), 500 + 500 * dice.below(19)]);
            let (a, b) = (at(), at());
            let depth = 100 + 100 * dice.below(3);
            let (cmd, p) = match (dice.below(8), one) {
                (0, _) => ("modify", json!({"id": topo, "offset": 100 * dice.below(5)})),
                (1, _) => ("add_point", json!({"id": topo, "at": a, "offset": dice.mm(300)})),
                (2, Some(id)) => ("move", json!({"ids": [id], "by": [500 * (dice.below(3) as i64 - 1), 500]})),
                (3, Some(id)) => ("modify", json!({"id": id, "follow_depth": if dice.below(2) == 0 { json!(null) } else { json!(depth) }})),
                (4, Some(id)) => ("delete", json!({"ids": [id]})),
                (5, _) => ("irrigation_pipe", json!({"points": [a, b], "type": "Drip Line 16 mm", "follow": {"host": host, "depth": 100}})),
                _ => (
                    "irrigation_pipe",
                    json!({"points": [a, b], "type": "PVC Irrigation Main", "size": 32, "follow": {"host": host, "depth": depth}}),
                ),
            };
            let (before, scene) = (std::sync::Arc::clone(&s.model), crate::view3d::Scene::new(&s.model));
            if s.execute(cmd, &p).is_err() {
                assert!(s.model == before, "seed {seed}, step {step}: a refused {cmd} changes nothing");
                continue;
            }
            done += 1;
            let (_, stale) =
                crate::routing::solve::reconcile_scope(&mut (*s.model).clone(), &crate::routing::solve::Scope::default(), false, false);
            assert!(stale.is_empty(), "seed {seed}, step {step}: {cmd} {p} leaves the fittings {stale:?} at no joint");
            // The draw holds what it draws again to the whole plan.
            let (_, now) = crate::render::draw_near_kept(&s.model, level, view, false, kept.take());
            kept = Some(now);
            let (kept_scene, whole) = (scene.update(&before, &s.model), crate::view3d::Scene::new(&s.model));
            for (id, _) in s.model.elements.iter().filter(|(_, e)| e.run().is_some()) {
                assert_eq!(kept_scene.span_box(*id), whole.span_box(*id), "seed {seed}, step {step}, {cmd} {p}: {id}");
                let fresh = crate::bounds::BoundsCache::default().get(&s.model, *id);
                assert_eq!(format!("{:?}", boxes.get(&s.model, *id)), format!("{fresh:?}"), "seed {seed}, step {step}: {id}'s box");
            }
        }
        assert!(done > 15, "seed {seed}: only {done} edits went through");
    }
}
