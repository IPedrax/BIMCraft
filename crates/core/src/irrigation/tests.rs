//! Irrigation pipes driven through commands: their category, following the ground, drip lines.

use serde_json::{Value, json};

use crate::engine::Session;
use crate::geom::P2;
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

/// A schedule keeps its rows between edits, and a pipe's row stands on ground it doesn't change with.
#[test]
fn a_schedule_of_pipes_follows_the_ground_they_follow() {
    let mut s = plain();
    let topo = ridge(&mut s);
    let host = guid(&s, topo);
    run(&mut s, "pipe", json!({"points": [[1000, 5000], [4000, 5000]], "follow": {"host": host, "depth": 300}}));
    let high = |s: &Session| n(&scheduled(s, "pipe", &["Length", "Elevation from Level"])[0]["Elevation from Level"]);
    let before = high(&s);
    run(&mut s, "modify", json!({"id": topo, "offset": 500}));
    assert!((high(&s) - before - 500.0).abs() < 0.2, "{before} then {}", high(&s));
}

/// A plan shows the fitting of a pipe that follows the ground with its pipe, however deep both lie, and no longer once the pipe
/// lies free down there.
#[test]
fn a_plan_shows_a_buried_fitting_while_its_pipes_follow_the_ground() {
    let mut s = plain();
    let topo = ridge(&mut s);
    let host = guid(&s, topo);
    run(&mut s, "modify", json!({"id": topo, "offset": -4000}));
    let pipes = run(
        &mut s,
        "irrigation_pipe",
        json!({"points": [[1000, 2000], [4000, 2000], [4000, 6000]], "follow": {"host": host, "depth": 300}}),
    );
    let elbow = fittings(&s)[0];
    let level = s.model.levels().first().unwrap().0;
    run(&mut s, "graphics", json!({"view": level, "detail_level": "fine"}));
    let shows = |s: &Session| {
        let d = crate::render::draw(
            &s.model,
            level,
            crate::render::View { cx: 5000.0, cy: 5000.0, scale: 0.1, width: 1000, height: 1000, angle: 0.0 },
        );
        d.owners.contains(&Some(elbow))
    };
    assert!(shows(&s), "with its pipes");
    for id in pipes["ids"].as_array().unwrap() {
        run(&mut s, "modify", json!({"id": id, "follow": null}));
    }
    assert!(!shows(&s), "4 m under the level, of nothing that follows the ground");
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
fn a_fitting_in_the_ground_shows_in_the_plan_with_its_pipes() {
    let mut s = plain();
    let topo = run(&mut s, "toposolid", json!({"boundary": [[0, 0], [10000, 0], [10000, 10000], [0, 10000]]}))["id"].as_u64().unwrap();
    let follow = json!({"host": guid(&s, topo), "depth": 900});
    run(&mut s, "irrigation_pipe", json!({"points": [[1000, 5000], [9000, 5000]], "follow": follow}));
    run(&mut s, "irrigation_pipe", json!({"points": [[5000, 5000], [5000, 9000]], "follow": follow}));
    let tee = fittings(&s);
    assert_eq!(tee.len(), 1);
    for detail in ["medium", "fine"] {
        assert!(!in_plan(&mut s, tee[0], detail).is_empty(), "{detail}");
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

// Sprinklers.

/// A sprinkler placed with `sprinkler`, and its element.
fn head(s: &mut Session, p: Value) -> (Id, Value) {
    let id = run(s, "sprinkler", p)["id"].as_u64().unwrap();
    (id, json_of(s, id))
}

#[test]
fn a_sprinkler_stands_on_the_ground_and_follows_it() {
    let mut s = Session::new();
    let topo = ridge(&mut s);
    let (id, e) = head(&mut s, json!({"at": [3000, 1500]}));
    let z = |s: &Session| {
        let Some(Element::Component(c)) = s.model.elements.get(id) else { panic!() };
        s.model.elevation(c.level) + c.offset
    };
    assert!((z(&s) - ground(3000.0)).abs() < 1e-6, "{e}");
    run(&mut s, "modify", json!({"id": topo, "offset": 700}));
    assert!((z(&s) - ground(3000.0) - 700.0).abs() < 1e-6);
}

#[test]
fn a_sprinkler_on_a_floor_stands_on_its_top() {
    let mut s = Session::new();
    run(&mut s, "floor", json!({"boundary": [[0, 0], [9000, 0], [9000, 9000], [0, 9000]], "offset": 250}));
    let (id, _) = head(&mut s, json!({"at": [3000, 3000], "kind": "rotor"}));
    let Some(Element::Component(c)) = s.model.elements.get(id) else { panic!() };
    assert!((c.offset - 250.0).abs() < 1e-6 && c.host.is_some(), "{c:?}");
    // On the level alone when that is asked for, and where nothing lies under it.
    let (id, _) = head(&mut s, json!({"at": [3000, 3000], "host": {"level": "Level 1"}}));
    assert!(matches!(s.model.elements.get(id), Some(Element::Component(c)) if c.host.is_none() && c.offset == 0.0));
    let (id, _) = head(&mut s, json!({"at": [30000, 3000]}));
    assert!(matches!(s.model.elements.get(id), Some(Element::Component(c)) if c.host.is_none()));
}

#[test]
fn a_heads_flow_is_interpolated_from_its_type() {
    let mut s = Session::new();
    run(
        &mut s,
        "family",
        json!({"name": "Spray Sprinkler", "types": {"Mine": {
            "Minimum Radius": 1000, "Maximum Radius": 3000, "Flow at Minimum Radius": 2, "Flow at Maximum Radius": 10}}}),
    );
    let flow = |s: &mut Session, p: Value| {
        let mut q = json!({"at": [0, 0], "type": "Mine"});
        q.as_object_mut().unwrap().extend(p.as_object().unwrap().clone());
        head(s, q).1["flow_l_min"].as_f64().unwrap()
    };
    assert!((flow(&mut s, json!({})) - 10.0).abs() < 1e-3);
    assert!((flow(&mut s, json!({"arc": 90})) - 2.5).abs() < 1e-3, "in proportion to its arc");
    // By the square of its throw: (2² - 1²) / (3² - 1²) of the way.
    assert!((flow(&mut s, json!({"radius": 2000})) - 5.0).abs() < 1e-3);
    assert!((flow(&mut s, json!({"radius": 2000, "flow": 7.5})) - 7.5).abs() < 1e-3, "its own nozzle's");
}

#[test]
fn starter_heads_give_water_at_their_codes_rate_whatever_their_arc() {
    let mut s = Session::new();
    for (kind, rate) in [("spray", 33.0), ("rotor", 12.7), ("impact", 10.0)] {
        for arc in [90, 180, 360] {
            let (_, e) = head(&mut s, json!({"at": [0, 0], "kind": kind, "arc": arc}));
            assert!((e["precip_mm_h"].as_f64().unwrap() - rate).abs() < 0.02 * rate, "{kind} {arc}: {e}");
        }
    }
    // Every row of the code is a type, and each stands as it starts.
    for row in &crate::codes::library_rules::<super::Heads>().rows {
        let (_, e) = head(&mut s, json!({"at": [0, 0], "family": row.family, "type": row.name}));
        assert_eq!(e["kind"], json!(row.kind), "{e}");
        assert!((e["flow_l_min"].as_f64().unwrap() - row.full_flow(row.radius_mm[1])).abs() < 1e-2, "{e}");
    }
}

#[test]
fn an_arc_or_a_throw_outside_the_types_range_is_refused_naming_it() {
    let mut s = Session::new();
    for (p, says) in [
        (json!({"at": [0, 0], "arc": 20}), "`Arc` is 45 to 360 degrees"),
        (json!({"at": [0, 0], "radius": 9000}), "`Radius` is 1500 to 4900 mm"),
        (json!({"at": [0, 0], "kind": "bubbler", "arc": 90}), "`Arc` is 360 to 360"),
        (json!({"at": [0, 0], "flow": -1}), "`Nozzle Flow` is 0 to"),
        (json!({"at": [0, 0], "kind": "hose"}), "`kind` is one of"),
        (json!({"at": [0, 0], "type": "Nothing"}), "no such sprinkler"),
        (json!({}), "`at`"),
    ] {
        let e = s.execute("sprinkler", &p).unwrap_err();
        assert!(e.contains(says), "{p}: {e}");
    }
    let (id, _) = head(&mut s, json!({"at": [0, 0]}));
    let e = s.execute("modify", &json!({"id": id, "params": {"Arc": 30}})).unwrap_err();
    assert!(e.contains("`Arc` is 45 to 360 degrees"), "{e}");
}

/// Sprays of throw `r` at each corner of a square `side` wide, each watering the quarter inside it.
fn corners(s: &mut Session, side: f64, r: f64) {
    for (x, y, from) in [(0.0, 0.0, 0), (side, 0.0, 90), (side, side, 180), (0.0, side, 270)] {
        head(s, json!({"at": [x, y], "radius": r, "arc": 90, "start_angle": from}));
    }
}

fn square(side: f64) -> Value {
    json!([[0, 0], [side, 0], [side, side], [0, side]])
}

#[test]
fn coverage_finds_a_gap_between_heads_too_far_apart() {
    let mut s = Session::new();
    corners(&mut s, 4000.0, 2000.0);
    let r = run(&mut s, "coverage", json!({"boundary": square(4000.0)}));
    // Four quarter circles leave the star in the middle dry: 16 - 4π m².
    let dry = 16.0 - 4.0 * std::f64::consts::PI;
    assert!((r["area_m2"].as_f64().unwrap() - 16.0).abs() < 1e-6, "{r}");
    assert!((r["covered_m2"].as_f64().unwrap() - (16.0 - dry)).abs() < 0.15, "{r}");
    let gaps = r["gaps"].as_array().unwrap();
    assert_eq!(gaps.len(), 1, "{r}");
    assert!((gaps[0]["area_m2"].as_f64().unwrap() - dry).abs() < 0.15, "{r}");
    let near = |v: &Value| (v.as_f64().unwrap() - 2000.0).abs() < 100.0;
    assert!(near(&gaps[0]["at"][0]) && near(&gaps[0]["at"][1]), "{r}");
    assert_eq!(r["head_to_head"], json!(false));
    assert_eq!(r["short"].as_array().unwrap().len(), 4);
}

#[test]
fn head_to_head_holds_when_each_throw_reaches_its_neighbours() {
    let mut s = Session::new();
    corners(&mut s, 4000.0, 4000.0);
    let r = run(&mut s, "coverage", json!({"boundary": square(4000.0)}));
    assert_eq!(r["head_to_head"], json!(true), "{r}");
    assert_eq!(r["gaps"], json!([]));
    assert!((r["covered_percent"].as_f64().unwrap() - 100.0).abs() < 1e-6, "{r}");
}

#[test]
fn precipitation_rate_is_flow_over_area() {
    let mut s = Session::new();
    corners(&mut s, 4000.0, 4000.0);
    let r = run(&mut s, "coverage", json!({"boundary": square(4000.0)}));
    let (flow, rate) = (r["flow_l_min"].as_f64().unwrap(), r["precip_mm_h"].as_f64().unwrap());
    assert!((rate - flow * 60.0 / 16.0).abs() < 0.05, "{r}");
    // Head to head on a square, the rate the type says.
    assert!((rate - 33.0).abs() < 0.3, "{r}");
}

#[test]
fn coverage_reads_the_ground_the_heads_stand_on_and_its_holes() {
    let mut s = Session::new();
    let f = run(
        &mut s,
        "floor",
        json!({"boundary": square(6000.0), "openings": [[[2000, 2000], [4000, 2000], [4000, 4000], [2000, 4000]]]}),
    )["id"]
        .clone();
    corners(&mut s, 6000.0, 4900.0);
    let r = run(&mut s, "coverage", json!({}));
    assert!((r["area_m2"].as_f64().unwrap() - 32.0).abs() < 1e-6, "{r}");
    assert_eq!(run(&mut s, "coverage", json!({"on": f})), r);
    for (p, says) in [
        (json!({"on": f, "boundary": square(1.0)}), "not both"),
        (json!({"ids": [f]}), "no sprinkler"),
        (json!({"on": 100000}), "to water"),
    ] {
        let e = s.execute("coverage", &p).unwrap_err();
        assert!(e.contains(says), "{p}: {e}");
    }
    assert!(Session::new().execute("coverage", &json!({})).is_err());
}

/// The ink of a plan 1 : 100 of level 1, 100 px a metre about the origin, at (x, y) m.
fn plan_pixels(s: &mut Session) -> impl Fn(f64, f64) -> bool + use<> {
    let level = s.model.levels()[0].0;
    let view = crate::render::View { cx: 0.0, cy: 0.0, scale: 0.1, width: 1000, height: 1000, angle: 0.0 };
    let data = crate::render::rgba(&crate::render::draw(&s.model, level, view), None).unwrap();
    move |x: f64, y: f64| {
        let (px, py) = ((500.0 + x * 100.0) as i64, (500.0 - y * 100.0) as i64);
        // Any ink within two pixels.
        (-2..=2).any(|dx| {
            (-2..=2).any(|dy| {
                let i = ((py + dy) * 1000 + px + dx) as usize * 4;
                data[i..i + 3].iter().any(|c| *c < 200)
            })
        })
    }
}

#[test]
fn a_part_circle_spray_draws_its_sector() {
    let mut s = Session::new();
    head(&mut s, json!({"at": [0, 0], "radius": 4000, "arc": 90, "start_angle": 90}));
    let ink = plan_pixels(&mut s);
    let r = 4.0 * 0.5f64.sqrt();
    assert!(ink(-r, r), "its arc, north west");
    assert!(ink(0.0, 2.0) && ink(-2.0, 0.0), "its two edges");
    assert!(!ink(r, r) && !ink(-r, -r) && !ink(r, -r) && !ink(2.0, 0.0), "and nothing elsewhere");
    assert!(!ink(-1.6, 1.0), "its coverage is hidden");
    run(&mut s, "graphics", json!({"view": "Level 1", "show": ["irrigationcoverage"]}));
    let ink = plan_pixels(&mut s);
    let hatched = |sx: f64, sy: f64| (20..120).filter(|k| ink(sx * 0.02 * f64::from(*k), sy * 1.0)).count();
    assert!((10..90).contains(&hatched(-1.0, 1.0)), "hatched where it wets: {}", hatched(-1.0, 1.0));
    assert_eq!(hatched(1.0, 1.0), 0, "and only there");
    run(&mut s, "graphics", json!({"view": "Level 1", "hide": ["irrigationthrow", "irrigationcoverage"]}));
    let ink = plan_pixels(&mut s);
    assert!(!ink(-r, r) && ink(0.0, 0.0), "its symbol alone");
}

#[test]
fn each_irrigation_kind_draws_its_own_symbol() {
    use super::symbol::{HEADS, VALVES, marks};
    let mut seen: Vec<(String, String)> = Vec::new();
    for kind in HEADS.iter().chain(&VALVES) {
        let drawn = format!("{:?}", marks(kind, 100.0, 0.0, std::f64::consts::TAU));
        assert!(drawn != "[]", "{kind} has a symbol");
        assert!(seen.iter().all(|(_, d)| *d != drawn), "{kind}'s is its own");
        seen.push((kind.to_string(), drawn));
    }
    // The same size on paper at any scale.
    let mut s = Session::new();
    let (id, _) = head(&mut s, json!({"at": [0, 0], "kind": "rotor"}));
    let Some(Element::Component(c)) = s.model.elements.get(id).cloned() else { panic!() };
    let across = |n: f64| {
        let marks = super::symbol::of_component(&s.model, &c, n).unwrap();
        let points = marks.iter().filter(|(_, sub, _)| sub.is_none()).flat_map(|(m, ..)| match m {
            crate::family::Mark::Line { pts, .. } => pts.clone(),
            _ => Vec::new(),
        });
        points.map(|p| p.0).fold(0.0, f64::max) * 2.0
    };
    assert!((across(100.0) - 250.0).abs() < 1e-6 && (across(500.0) - 1250.0).abs() < 1e-6);
}

#[test]
fn a_mirrored_heads_arc_runs_the_other_way() {
    let mut s = Session::new();
    let ty = "Spray 1.5-4.9 m";
    let p = json!({"family": "Spray Sprinkler", "type": ty, "at": [0, 0], "angle": 90, "mirrored": true, "params": {"Arc": 90, "Start Angle": 0}});
    let id = run(&mut s, "component", p)["id"].as_u64().unwrap();
    let Some(Element::Component(c)) = s.model.elements.get(id) else { panic!() };
    let sector = super::Sector::of(&s.model, c).unwrap();
    // From north (its x) clockwise to east.
    assert!(sector.covers(P2(1000.0, 1000.0)) && !sector.covers(P2(-1000.0, 1000.0)), "{sector:?}");
}

#[test]
fn a_pipe_joins_a_sprinkler_from_below_and_the_network_reaches_it() {
    let mut s = Session::new();
    let (id, _) = head(&mut s, json!({"at": [0, 0]}));
    let Some(Element::Component(c)) = s.model.elements.get(id).cloned() else { panic!() };
    let port = s.model.ports().of(id).first().map(|p| p.at).expect("it has a pipe connector");
    assert!((port[2] - (c.offset - 150.0)).abs() < 1e-6, "at the bottom of its body: {port:?}");
    run(&mut s, "irrigation_pipe", json!({"points": [[0, 0], [0, 0]], "offset": port[2], "end_offset": port[2] - 300.0, "size": 20}));
    let n = run(&mut s, "network", json!({}));
    let text = n.to_string();
    assert!(text.contains(&id.to_string()), "{text}");
}

/// A plan drawn again after each edit is the plan drawn whole (the draw holds itself to that), its view off the heads and on
/// a part of their throws, so a throw that reaches it from outside is never lost or left behind.
#[test]
fn random_edits_of_sprinklers_leave_the_plan_as_made_whole() {
    use crate::oracle_tests::Dice;
    for seed in [5u64, 12, 23, 31] {
        let mut s = plain();
        let topo = ridge(&mut s);
        let level = s.model.levels()[0].0;
        run(&mut s, "graphics", json!({"view": level, "show": ["irrigationcoverage"]}));
        let view = crate::render::View { cx: 6500.0, cy: 5200.0, scale: 0.2, width: 500, height: 500, angle: 0.0 };
        let mut dice = Dice(seed);
        let (mut kept, mut done) = (None, 0);
        for step in 0..40 {
            let is = |e: &Element| matches!(e, Element::Component(_));
            let heads: Vec<Id> = s.model.elements.iter().filter(|(_, e)| is(e)).map(|(id, _)| *id).collect();
            let one = heads.get(dice.below(heads.len())).copied();
            let at = json!([500 + 500 * dice.below(19), 500 + 500 * dice.below(19)]);
            let (radius, arc, start) = (1500 + 500 * dice.below(7), 45 * (1 + dice.below(8)), 45 * dice.below(8));
            let (cmd, p) = match (dice.below(8), one) {
                (0, _) => ("modify", json!({"id": topo, "offset": 100 * dice.below(5)})),
                (1, Some(id)) => ("move", json!({"ids": [id], "by": [500, -500]})),
                (2, Some(id)) => ("delete", json!({"ids": [id]})),
                (3 | 4, Some(id)) => ("modify", json!({"id": id, "params": {"Arc": arc, "Radius": radius, "Start Angle": start}})),
                _ => ("sprinkler", json!({"at": at, "radius": radius, "arc": arc, "start_angle": start})),
            };
            let before = std::sync::Arc::clone(&s.model);
            if s.execute(cmd, &p).is_err() {
                assert!(s.model == before, "seed {seed}, step {step}: a refused {cmd} changes nothing");
                continue;
            }
            done += 1;
            let (_, now) = crate::render::draw_near_kept(&s.model, level, view, false, kept.take());
            kept = Some(now);
        }
        assert!(done > 25, "seed {seed}: only {done} edits went through");
    }
}

#[test]
fn random_edits_of_valve_boxes_leave_the_plan_as_made_whole() {
    use crate::oracle_tests::Dice;
    for seed in [3u64, 17, 29] {
        let mut s = plain();
        let level = s.model.levels()[0].0;
        let view = crate::render::View { cx: 3000.0, cy: 3000.0, scale: 0.1, width: 600, height: 600, angle: 0.0 };
        let mut dice = Dice(seed);
        let (mut kept, mut done) = (None, 0);
        for step in 0..40 {
            let all: Vec<Id> = s.model.elements.iter().filter(|(_, e)| matches!(e, Element::Component(_))).map(|(id, _)| *id).collect();
            let boxed: Vec<Id> = all.iter().copied().filter(|id| super::zones::valve_kind(&s.model, *id) == Some("valve_box")).collect();
            let (one, hub) = (all.get(dice.below(all.len())).copied(), boxed.get(dice.below(boxed.len())).copied());
            let at = json!([500 * dice.below(13), 500 * dice.below(13)]);
            let scale = [20, 50, 100, 200][dice.below(4)];
            let types = ["250 x 250", "430 x 300", "630 x 400", "1200 x 600"];
            let (cmd, p) = match (dice.below(10), one, hub) {
                (0, Some(id), _) => ("move", json!({"ids": [id], "by": [500, -500]})),
                (1, Some(id), _) => ("delete", json!({"ids": [id]})),
                (2, _, Some(id)) => ("modify", json!({"id": id, "type": types[dice.below(4)]})),
                (3, _, Some(id)) => ("modify", json!({"id": id, "angle": 30 * dice.below(12)})),
                (4, _, Some(id)) => ("copy", json!({"ids": [id], "by": [1500, 0]})),
                (5, _, Some(id)) if step % 2 == 0 => {
                    ("modify", json!({"id": id, "params": {"Valves": dice.below(9), "Branching": dice.below(2) == 0}}))
                }
                (5, _, Some(id)) => (
                    "valve",
                    json!({"at": s.model.elements.get(id).and_then(|e| match e {
                        Element::Component(c) => Some([c.at.0, c.at.1]),
                        _ => None,
                    })}),
                ),
                (6, _, _) => ("scale", json!({"view": level, "scale": scale})),
                _ => ("valve", json!({"at": at, "kind": "valve_box", "zones": dice.below(7)})),
            };
            let before = std::sync::Arc::clone(&s.model);
            if s.execute(cmd, &p).is_err() {
                assert!(s.model == before, "seed {seed}, step {step}: a refused {cmd} changes nothing");
                continue;
            }
            done += 1;
            let (_, now) = crate::render::draw_near_kept(&s.model, level, view, false, kept.take());
            kept = Some(now);
        }
        assert!(done > 25, "seed {seed}: only {done} edits went through");
    }
}

#[test]
fn a_throw_shows_in_a_plan_zoomed_in_off_its_head() {
    let mut s = Session::new();
    head(&mut s, json!({"at": [0, 0], "kind": "rotor", "radius": 9000}));
    let level = s.model.levels()[0].0;
    // Two metres about the throw's east end, the head 8 m out of sight.
    let view = crate::render::View { cx: 9000.0, cy: 0.0, scale: 0.1, width: 200, height: 200, angle: 0.0 };
    let data = crate::render::rgba(&crate::render::draw(&s.model, level, view), None).unwrap();
    let dark = data.chunks(4).filter(|p| p[..3].iter().any(|c| *c < 200)).count();
    assert!(dark > 100, "its arc crosses the window: {dark}");
}

// Sources, valves and zones.

/// A flat garden at depth 0: a pump at the west giving `flow` L/min at 400 kPa, and a main from its outlet to (`to`, 0).
fn garden(flow: f64, to: f64) -> (Session, Id) {
    let mut s = Session::new();
    let params = json!({"Available Flow": flow, "Available Pressure": 400});
    let pump =
        run(&mut s, "component", json!({"family": "Irrigation Pump", "type": "DN 50", "at": [-200, 0], "offset": -140, "params": params}));
    run(&mut s, "irrigation_pipe", json!({"points": [[0, 0], [to, 0]], "offset": 0, "type": "PVC Irrigation Main", "size": 50}));
    (s, pump["id"].as_u64().unwrap())
}

/// A lateral north from the main at `x`, `n` sprays of 1.65 L/min or so along it 2 m apart, on risers, and a zone valve at its foot.
fn lateral(s: &mut Session, x: f64, n: usize, zone: &str) -> (Id, Vec<Id>) {
    let end = 2000.0 * n as f64;
    run(s, "irrigation_pipe", json!({"points": [[x, 0], [x, end]], "offset": 0, "size": 32}));
    let heads = (1..=n).map(|k| spray(s, x, 2000.0 * k as f64)).collect();
    let v = run(s, "valve", json!({"at": [x, 700], "zone": zone}))["id"].as_u64().unwrap();
    (v, heads)
}

/// A spray whose connector is right on the pipe at (x, y, 0): its body is 150 deep.
fn spray(s: &mut Session, x: f64, y: f64) -> Id {
    head(s, json!({"at": [x, y], "radius": 2000, "offset": 150, "host": {"level": "Level 1"}})).0
}

fn zone_of<'a>(r: &'a Value, name: &str) -> &'a Value {
    r["zones"].as_array().unwrap().iter().find(|z| z["zone"] == json!(name)).unwrap_or_else(|| panic!("no zone {name}: {r}"))
}

fn faults(v: &Value) -> Vec<String> {
    v["faults"].as_array().unwrap().iter().map(|f| f["kind"].as_str().unwrap().to_string()).collect()
}

/// A full spray's flow at a throw of 2 m: 33 mm an hour over the square of it.
const SPRAY: f64 = 33.0 * 4.0 / 60.0;

#[test]
fn a_zone_is_the_heads_downstream_of_its_valve() {
    let (mut s, pump) = garden(100.0, 9000.0);
    let (v1, h1) = lateral(&mut s, 3000.0, 3, "Lawn");
    let (v2, h2) = lateral(&mut s, 6000.0, 2, "Beds");
    let r = run(&mut s, "irrigation_check", json!({}));
    for (name, valve, heads) in [("Lawn", v1, &h1), ("Beds", v2, &h2)] {
        let z = zone_of(&r, name);
        assert_eq!((&z["valve"], &z["source"]), (&json!(valve), &json!(pump)), "{z}");
        assert_eq!(z["heads"], json!(heads), "{z}");
        assert!((z["flow_l_min"].as_f64().unwrap() - SPRAY * heads.len() as f64).abs() < 0.02, "{z}");
        assert_eq!(z["faults"], json!([]), "{z}");
    }
    assert_eq!(r["ok"], json!(true), "{r}");
    assert_eq!(json_of(&s, h2[0])["zone"], json!("Beds"));
    assert_eq!(json_of(&s, v1)["sprinklers"], json!(3));
}

#[test]
fn each_pipe_counts_the_sprinklers_downstream_of_it() {
    let (mut s, _) = garden(100.0, 9000.0);
    lateral(&mut s, 3000.0, 3, "A");
    lateral(&mut s, 6000.0, 2, "B");
    let pipes: Vec<Value> =
        s.model.elements.iter().filter(|(_, e)| e.category() == "irrigationpipe").map(|(id, _)| json_of(&s, *id)).collect();
    let at = |x: f64, y: f64| {
        let on = |j: &&Value| {
            let (a, b) = (&j["axis"][0], &j["axis"][1]);
            let v = |p: &Value, i: usize| p[i].as_f64().unwrap();
            let between = |i: usize, q: f64| q >= v(a, i).min(v(b, i)) - 1.0 && q <= v(a, i).max(v(b, i)) + 1.0;
            between(0, x) && between(1, y)
        };
        let j = pipes.iter().find(on).unwrap_or_else(|| panic!("no pipe at {x}, {y}"));
        (j["sprinklers"].as_u64().unwrap(), j["flow_l_min"].as_f64().unwrap_or(0.0))
    };
    // The main before both carries five heads' count and the greater zone's water, since one zone waters at a time.
    let (n, q) = at(1500.0, 0.0);
    assert!(n == 5 && (q - 3.0 * SPRAY).abs() < 0.02, "{n} {q}");
    assert_eq!(at(4500.0, 0.0).0, 2);
    assert_eq!(at(8000.0, 0.0), (0, 0.0), "past the last lateral");
    assert_eq!(at(3000.0, 300.0).0, 3, "before the valve");
    assert_eq!(at(3000.0, 1500.0).0, 3, "and after it");
}

#[test]
fn a_zone_over_the_sources_flow_fails_and_says_how_many_heads_fit() {
    let (mut s, _) = garden(5.0, 5000.0);
    lateral(&mut s, 3000.0, 4, "Lawn");
    let r = run(&mut s, "irrigation_check", json!({}));
    let z = zone_of(&r, "Lawn");
    assert_eq!(faults(z), ["over_source_flow"], "{z}");
    assert_eq!(z["max_sprinklers"], json!(2), "two of 2.2 L/min from 5: {z}");
    assert!(z["faults"][0]["message"].as_str().unwrap().contains("2 of its 4"), "{z}");
}

#[test]
fn a_master_valve_controls_the_zone_valves_after_it() {
    let (mut s, _) = garden(100.0, 9000.0);
    let (_, _) = lateral(&mut s, 3000.0, 1, "A");
    lateral(&mut s, 6000.0, 1, "B");
    let master = run(&mut s, "valve", json!({"at": [1500, 0], "kind": "master_valve"}))["id"].clone();
    let r = run(&mut s, "irrigation_check", json!({}));
    assert_eq!(r["masters"], json!([{"id": master, "zones": ["A", "B"]}]), "{r}");
    assert_eq!(zone_of(&r, "B")["master"], master);
    assert_eq!(r["faults"], json!([]));
}

#[test]
fn a_master_valve_feeding_a_sprinkler_is_reported() {
    let (mut s, _) = garden(100.0, 9000.0);
    lateral(&mut s, 3000.0, 1, "A");
    let bare = spray(&mut s, 8000.0, 0.0);
    let r = run(&mut s, "irrigation_check", json!({}));
    assert_eq!(faults(&r), ["no_valve"], "{r}");
    run(&mut s, "valve", json!({"at": [1500, 0], "kind": "master_valve"}));
    let r = run(&mut s, "irrigation_check", json!({}));
    assert_eq!(faults(&r), ["master_feeds_sprinklers"], "{r}");
    assert_eq!(r["faults"][0]["elements"], json!([bare]));
}

#[test]
fn an_unconnected_head_and_a_zone_with_no_source_are_reported() {
    let mut s = Session::new();
    run(&mut s, "irrigation_pipe", json!({"points": [[3000, -1000], [3000, 4000]], "offset": 0, "size": 32}));
    let fed = spray(&mut s, 3000.0, 4000.0);
    let v = run(&mut s, "valve", json!({"at": [3000, 700]}))["id"].as_u64().unwrap();
    let lone = spray(&mut s, 9000.0, 9000.0);
    let r = run(&mut s, "irrigation_check", json!({}));
    assert_eq!(faults(&r), ["unconnected"], "{r}");
    assert_eq!(r["faults"][0]["elements"], json!([lone]));
    // Its zone is still what is after it, by the name it has by its id.
    let z = zone_of(&r, &format!("Zone {v}"));
    assert_eq!((faults(z), &z["heads"]), (vec!["no_source".to_string()], &json!([fed])));
}

#[test]
fn parting_a_main_leaves_the_laterals_joined_past_the_valve_where_they_are() {
    let (mut s, _) = garden(100.0, 9000.0);
    lateral(&mut s, 3000.0, 1, "A");
    let ends = |s: &Session| -> Vec<Value> {
        let vertical = |e: &&Element| e.run().is_some_and(|r| r.start.0 == 3000.0 && r.end.0 == 3000.0);
        s.model.elements.values().filter(vertical).map(|e| json!([e.run().unwrap().start, e.run().unwrap().end])).collect()
    };
    let before = ends(&s);
    assert_eq!(before.len(), 2, "the lateral's two parts");
    let r = run(&mut s, "valve", json!({"at": [1500, 0], "kind": "master_valve"}));
    assert_eq!(ends(&s), before, "{r}");
    let mains = s.model.elements.values().filter(|e| e.run().is_some_and(|r| r.start.1 == 0.0 && r.end.1 == 0.0)).count();
    assert_eq!(mains, 3, "to the valve, from it to the lateral, and on");
}

#[test]
fn a_valve_turned_round_is_reported_and_reversed_turns_it() {
    let (mut s, _) = garden(100.0, 9000.0);
    run(&mut s, "irrigation_pipe", json!({"points": [[3000, 0], [3000, 4000]], "offset": 0, "size": 32}));
    let h = spray(&mut s, 3000.0, 4000.0);
    let v = run(&mut s, "valve", json!({"at": [3000, 700], "zone": "A", "reversed": true}))["id"].clone();
    let r = run(&mut s, "irrigation_check", json!({}));
    assert!(faults(&r).contains(&"backwards".to_string()), "{r}");
    run(&mut s, "delete", json!({"ids": [v]}));
    // A pipe drawn towards the source takes its valve the way the water goes.
    let (mut s2, _) = garden(100.0, 9000.0);
    run(&mut s2, "irrigation_pipe", json!({"points": [[3000, 4000], [3000, 0]], "offset": 0, "size": 32}));
    let h2 = spray(&mut s2, 3000.0, 4000.0);
    run(&mut s2, "valve", json!({"at": [3000, 700], "zone": "A"}));
    let r = run(&mut s2, "irrigation_check", json!({}));
    assert_eq!((zone_of(&r, "A")["heads"].clone(), r["ok"].clone()), (json!([h2]), json!(true)), "{r}");
    let _ = h;
}

#[test]
fn mixed_spray_and_rotor_warns() {
    let (mut s, _) = garden(100.0, 9000.0);
    lateral(&mut s, 3000.0, 2, "A");
    head(&mut s, json!({"at": [3000, 1500], "kind": "rotor", "offset": 150, "host": {"level": "Level 1"}}));
    let r = run(&mut s, "irrigation_check", json!({}));
    let z = zone_of(&r, "A");
    assert_eq!((faults(z), &z["sprinklers"]), (vec!["mixed_heads".to_string()], &json!(3)), "{z}");
}

#[test]
fn drip_lines_give_their_water_in_their_zone_and_count_as_no_sprinklers() {
    let (mut s, _) = garden(100.0, 9000.0);
    run(&mut s, "irrigation_pipe", json!({"points": [[3000, 0], [3000, 1000]], "offset": 0, "size": 20}));
    let drip = run(&mut s, "irrigation_pipe", json!({"points": [[3000, 1000], [3000, 9000]], "offset": 0, "type": "Drip Line 20 mm"}));
    run(&mut s, "valve", json!({"at": [3000, 500], "zone": "Drip"}));
    let r = run(&mut s, "irrigation_check", json!({}));
    let z = zone_of(&r, "Drip");
    // 8 m at 4 L/h a metre.
    assert!((z["drip_m"].as_f64().unwrap() - 8.0).abs() < 0.1 && (z["flow_l_min"].as_f64().unwrap() - 32.0 / 60.0).abs() < 0.02, "{z}");
    assert_eq!((&z["sprinklers"], &z["drip_lines"]), (&json!(0), &json!(ids(&drip))), "{z}");
}

#[test]
fn a_valve_boxs_valves_take_their_water_from_its_inlet() {
    let (mut s, pump) = garden(100.0, 2715.0);
    // The main ends at the box's inlet, 300 under its lid; its valves have no pipe before them.
    let bx = run(
        &mut s,
        "valve",
        json!({"at": [3000, 0], "kind": "valve_box", "type": "630 x 400", "zones": ["Z0", "Z1", "Z2"], "host": {"level": "Level 1"}}),
    );
    let (bx, valves) = (bx["id"].clone(), bx["valves"].clone());
    run(&mut s, "modify", json!({"id": bx, "offset": 300}));
    for (i, v) in valves.as_array().unwrap().iter().enumerate() {
        let (o, y) = (outlet(&s, v.as_u64().unwrap()), 3000.0 + 3000.0 * i as f64);
        run(&mut s, "irrigation_pipe", json!({"points": [[o[0], o[1]], [o[0], y]], "offset": o[2], "size": 25}));
        spray(&mut s, o[0], y);
    }
    let r = run(&mut s, "irrigation_check", json!({}));
    assert_eq!(r["boxes"], json!([{"id": bx, "valves": valves, "fits": true}]), "{r}");
    for i in 0..3 {
        let z = zone_of(&r, &format!("Z{i}"));
        assert_eq!((&z["source"], &z["box"], &z["sprinklers"]), (&json!(pump), &bx, &json!(1)), "{z}");
    }
    assert_eq!(r["ok"], json!(true), "{r}");
    // A box too short for them still has them, each fed, and the check says so.
    run(&mut s, "modify", json!({"id": bx, "type": "250 x 250"}));
    let r = run(&mut s, "irrigation_check", json!({}));
    assert!(faults(&r).contains(&"box_tight".to_string()) || faults(&r).iter().any(|f| *f == "box_tight"), "{r}");
    assert_eq!((&r["boxes"][0]["valves"], &r["boxes"][0]["fits"]), (&valves, &json!(false)), "{r}");
}

#[test]
fn a_source_is_a_connector_with_flow_out() {
    let mut s = Session::new();
    let tap =
        run(&mut s, "component", json!({"family": "Mains Tap", "type": "DN 25", "at": [0, 0], "params": {"Available Flow": 30}}))["id"]
            .clone();
    run(&mut s, "component", json!({"family": "Gate Valve", "type": "25", "at": [5000, 0]}));
    head(&mut s, json!({"at": [9000, 0]}));
    let r = run(&mut s, "irrigation_check", json!({}));
    assert_eq!(r["sources"], json!([{"id": tap, "flow_l_min": 30.0, "pressure_kpa": null}]));
}

#[test]
fn velocity_over_the_codes_limit_is_reported_with_the_pipe_and_sizing_picks_the_smallest_under_it() {
    let (mut s, _) = garden(1000.0, 9000.0);
    let (_, _) = lateral(&mut s, 3000.0, 3, "A");
    // Heads of 40 L/min each: 120 in a 32 mm pipe.
    let of: Vec<Id> = s
        .model
        .elements
        .iter()
        .filter(|(_, e)| matches!(e, Element::Component(c) if c.family == "Spray Sprinkler"))
        .map(|(id, _)| *id)
        .collect();
    for id in &of {
        run(&mut s, "modify", json!({"id": id, "params": {"Nozzle Flow": 40}}));
    }
    let r = run(&mut s, "irrigation_check", json!({}));
    assert!(faults(&r).contains(&"too_fast".to_string()), "{r}");
    let sized = run(&mut s, "irrigation_size", json!({}));
    assert_eq!(sized["applied"], json!(false));
    for row in sized["pipes"].as_array().unwrap() {
        let id = row["id"].as_u64().unwrap();
        let (q, dn, v) = (row["flow_l_min"].as_f64().unwrap(), row["size"].as_f64().unwrap(), row["velocity_m_s"].as_f64().unwrap());
        assert!(v <= 1.5 + 1e-9, "{row}");
        // The size under it would run too fast.
        let t = &s.model.elements.get(id).unwrap().run().unwrap().type_name;
        let sizes = crate::routing::tools::sizes(&s.model, "irrigationpipe", t);
        let under = sizes
            .iter()
            .filter_map(|s| if let crate::routing::Size::Round { dn } = s { Some(*dn) } else { None })
            .filter(|d| *d < dn)
            .fold(0.0, f64::max);
        if under > 0.0 {
            let mut m = (*s.model).clone();
            m.elements.get_mut(id).unwrap().run_mut().unwrap().size = Some(crate::routing::Size::Round { dn: under });
            assert!(super::check::velocity(q, super::check::bore(&m, id).unwrap().0) > 1.5, "{row}: DN {under} would do");
        }
    }
    let applied = run(&mut s, "irrigation_size", json!({"apply": true}));
    assert!(applied["changes"].as_u64().unwrap() > 0);
    let r = run(&mut s, "irrigation_check", json!({}));
    assert!(!faults(&r).contains(&"too_fast".to_string()), "{r}");
    assert_eq!(run(&mut s, "irrigation_size", json!({}))["changes"], json!(0));
}

#[test]
fn pressure_falls_by_friction_and_by_the_height_climbed() {
    let (mut s, _) = garden(100.0, 3000.0);
    lateral(&mut s, 3000.0, 2, "A");
    let r = run(&mut s, "irrigation_check", json!({}));
    let low = zone_of(&r, "A")["worst_head"].clone();
    let w = s.model.irrigation().unwrap();
    // By hand: each pipe's own loss on the way to the last head, all at one height but the pump's 0 to 0.
    let last = low["id"].as_u64().unwrap();
    let mut n = w.at[&last];
    let mut lost = 0.0;
    while let Some(x) = w.steps.iter().find(|x| x.to == n) {
        if let (Some(id), Some(l)) = (x.element, x.length) {
            let (d, c) = super::check::bore(&s.model, id).unwrap();
            let c = c.expect("its segment has a C");
            lost += 605.0 * x.flow_l_min.powf(1.85) * c.powf(-1.85) * d.powf(-4.87) * 1e4 * l / 1000.0 * 9.80665;
        }
        n = x.from;
    }
    assert!(lost > 0.0 && (low["pressure_kpa"].as_f64().unwrap() - (400.0 - lost)).abs() < 0.02, "{low} {lost}");
    // Less than its head needs, it is a fault.
    let pump = w.sources[0].id;
    run(&mut s, "modify", json!({"id": pump, "params": {"Available Pressure": 150}}));
    let r = run(&mut s, "irrigation_check", json!({}));
    assert_eq!(faults(zone_of(&r, "A")), ["low_pressure"], "{r}");
}

#[test]
fn a_valve_on_a_pipe_under_sloping_ground_parts_it_and_moves_with_the_ground() {
    let mut s = plain();
    let topo = ridge(&mut s);
    let host = guid(&s, topo);
    let follow = json!({"host": host, "depth": 300});
    run(&mut s, "irrigation_pipe", json!({"points": [[500, 5000], [4500, 5000]], "size": 25, "follow": follow}));
    let r = run(&mut s, "valve", json!({"at": [2000, 5030], "zone": "Slope"}));
    let v = r["id"].as_u64().unwrap();
    assert_eq!(r["parted"].as_array().unwrap().len(), 2, "{r}");
    let joined = |s: &Session| {
        let Some(Element::Component(c)) = s.model.elements.get(v) else { panic!() };
        assert!((c.at.0 - 2000.0).abs() < 1e-6 && (c.at.1 - 5000.0).abs() < 1e-6, "on the pipe's line: {:?}", c.at);
        let n = crate::routing::graph::graph(&s.model, crate::routing::Carrier::Pipe, None, None, super::zones::REACH).unwrap();
        n.groups.len()
    };
    assert_eq!(joined(&s), 1, "both pipes and the valve are one network");
    run(&mut s, "modify", json!({"id": topo, "offset": 500}));
    assert_eq!(joined(&s), 1, "and stay one when the ground moves");
    let Some(Element::Component(c)) = s.model.elements.get(v) else { panic!() };
    assert!((s.model.elevation(c.level) + c.offset - (ground(2000.0) + 500.0)).abs() < 1e-6, "on the ground");
    // Show Disconnects marks its far ends alone, not the ones at the valve.
    let open = crate::routing::tools::open_ends(&s.model, Some(crate::routing::Carrier::Pipe), None);
    assert_eq!(open.len(), 2, "{open:?}");
}

#[test]
fn a_head_over_a_pipe_and_a_pump_over_its_end_are_joined_to_it_and_stay_so_when_the_ground_moves() {
    let mut s = plain();
    let topo = ridge(&mut s);
    let host = guid(&s, topo);
    let params = json!({"Available Flow": 50});
    // Its outlet is 200 east of where it stands, over the main's start.
    run(
        &mut s,
        "component",
        json!({"family": "Irrigation Pump", "type": "DN 25", "at": [300, 5000], "host": {"face": {"element": topo, "face": "top"}}, "params": params}),
    );
    run(&mut s, "irrigation_pipe", json!({"points": [[500, 5000], [4500, 5000]], "size": 25, "follow": {"host": host, "depth": 300}}));
    run(&mut s, "valve", json!({"at": [1500, 5000], "zone": "A"}));
    // Over the pipe, a little beside it, over its end, and well off it.
    let heads: Vec<Id> = [[2500, 5000], [3500, 5040], [4500, 5000], [3000, 5300]]
        .into_iter()
        .map(|at| head(&mut s, json!({"at": at, "radius": 2000})).0)
        .collect();
    let holds = |s: &mut Session, what: &str| {
        let r = run(s, "irrigation_check", json!({}));
        assert_eq!(zone_of(&r, "A")["heads"], json!(heads[..3]), "{what}: {r}");
        assert_eq!((faults(&r), &r["faults"][0]["elements"]), (vec!["unconnected".to_string()], &json!([heads[3]])), "{what}");
        // Show Disconnects marks the one off it alone.
        let open: Vec<Id> =
            crate::routing::tools::open_ends(&s.model, Some(crate::routing::Carrier::Pipe), None).iter().map(|p| p.owner).collect();
        assert_eq!(open, [heads[3]], "{what}");
    };
    holds(&mut s, "as drawn");
    run(&mut s, "modify", json!({"id": topo, "offset": 500}));
    holds(&mut s, "the ground raised");
    let pipes: Vec<Id> = s.model.elements.iter().filter(|(_, e)| e.run().is_some()).map(|(id, _)| *id).collect();
    assert_eq!(pipes.len(), 2, "no pipe is parted by what stands over it");
    // Moved off the pipe, a head is joined no more.
    run(&mut s, "move", json!({"ids": [heads[0]], "by": [0, 700]}));
    let r = run(&mut s, "irrigation_check", json!({}));
    assert_eq!(zone_of(&r, "A")["heads"], json!(heads[1..3]));
}

#[test]
fn valves_refuse_what_they_cant_do() {
    let mut s = Session::new();
    run(&mut s, "irrigation_pipe", json!({"points": [[0, 0], [120, 0]], "offset": 0, "size": 32}));
    for (p, says) in [
        (json!({}), "`at`"),
        (json!({"at": [0, 0], "kind": "gate"}), "`kind` is one of"),
        (json!({"at": [60, 0]}), "no room"),
        (json!({"at": [9000, 0], "depth": 9000}), "`depth` is 0 to 5000"),
        (json!({"at": [9000, 0], "kind": "master_valve", "zone": "A"}), "only a zone valve"),
        (json!({"at": [9000, 0], "type": "DN 7"}), "no type `DN 7`"),
        (json!({"at": [9000, 0], "family": "Tee"}), "no such irrigation valve"),
    ] {
        let e = refused(&mut s, "valve", p.clone());
        assert!(e.contains(says), "{p}: {e}");
    }
    assert!(refused(&mut s, "irrigation_check", json!({"zone": "Nowhere"})).contains("no zone `Nowhere`"));
    assert!(refused(&mut s, "irrigation_size", json!({"max_velocity": 0})).contains("0.1 to 20"));
}

// Irrigation in colours.

/// The colours of the lines element `id` draws in the plan of Level 1.
fn drawn_in(s: &Session, id: Id) -> std::collections::BTreeSet<(u8, u8, u8)> {
    let d = crate::graphics::testing::plan(s, level(s));
    crate::graphics::testing::lines(&d, id).into_iter().map(|(_, c, _)| (c.0, c.1, c.2)).collect()
}

fn level(s: &Session) -> Id {
    s.model.elements.iter().find(|(_, e)| matches!(e, Element::Level(l) if l.name == "Level 1")).map(|(id, _)| *id).unwrap()
}

fn keyed(r: &Value) -> Vec<(String, (u8, u8, u8))> {
    let rgb = |k: &Value, i: usize| k["color"][i].as_u64().unwrap() as u8;
    r["irrigation_key"]
        .as_array()
        .unwrap()
        .iter()
        .map(|k| (k["name"].as_str().unwrap().into(), (rgb(k, 0), rgb(k, 1), rgb(k, 2))))
        .collect()
}

#[test]
fn colour_by_zone_draws_each_zones_pipes_in_its_colour() {
    let (mut s, _) = garden(100.0, 9000.0);
    let (v1, h1) = lateral(&mut s, 3000.0, 2, "Lawn");
    let (v2, h2) = lateral(&mut s, 6000.0, 1, "Beds");
    let view = level(&s);
    let past = |s: &Session, x: f64| {
        let far = |r: &crate::model::Run| r.start.0 == x && r.end.0 == x && r.start.1.max(r.end.1) > 1000.0;
        s.model.elements.iter().find(|(_, e)| e.run().is_some_and(far)).map(|(id, _)| *id).unwrap()
    };
    let main = s.model.elements.iter().find(|(_, e)| e.run().is_some_and(|r| r.start.0 == 0.0)).map(|(id, _)| *id).unwrap();
    let (lawn, beds) = (past(&s, 3000.0), past(&s, 6000.0));
    let key = keyed(&run(&mut s, "graphics", json!({"view": view, "irrigation_colors": "zone"})));
    assert_eq!(key.iter().map(|k| k.0.as_str()).collect::<Vec<_>>(), ["Beds", "Lawn", "No zone"], "by name");
    for (id, colour) in [(lawn, key[1].1), (v1, key[1].1), (h1[0], key[1].1), (beds, key[0].1), (v2, key[0].1), (h2[0], key[0].1)] {
        assert_eq!(drawn_in(&s, id), [colour].into(), "{id}");
    }
    assert_eq!(drawn_in(&s, main), [key[2].1].into(), "the main, before every valve");
    // In 3D too, and back to the system's with it.
    let look = crate::graphics::Look::of(&s.model, view);
    let base = crate::render::Rgb(1, 2, 3);
    let c = look.surface(lawn, base);
    assert_eq!((c.0, c.1, c.2), key[1].1);
    // The element's own override goes over it.
    run(&mut s, "graphics", json!({"view": view, "elements": {lawn.to_string(): {"projection": {"color": [9, 9, 9]}}}}));
    assert_eq!(drawn_in(&s, lawn), [(9, 9, 9)].into());
    let r = run(&mut s, "graphics", json!({"view": view, "irrigation_colors": "system"}));
    assert_eq!((r["irrigation_colors"].clone(), r.get("irrigation_key")), (json!("system"), None));
    assert!(refused(&mut s, "graphics", json!({"view": view, "irrigation_colors": "rain"})).contains("zone, valve, size, flow or system"));
}

#[test]
fn colours_by_valve_size_and_flow_and_their_legend() {
    let (mut s, _) = garden(100.0, 9000.0);
    lateral(&mut s, 3000.0, 3, "A");
    lateral(&mut s, 6000.0, 1, "B");
    let master = run(&mut s, "valve", json!({"at": [1500, 0], "kind": "master_valve"}))["id"].as_u64().unwrap();
    let view = level(&s);
    let key = keyed(&run(&mut s, "graphics", json!({"view": view, "irrigation_colors": "valve"})));
    assert_eq!(
        key.iter().map(|k| k.0.clone()).collect::<Vec<_>>(),
        [format!("Master Valve {master}"), "A".into(), "B".into(), "No valve".into()]
    );
    let after = s.model.elements.iter().find(|(_, e)| e.run().is_some_and(|r| r.start.0 == 1600.0)).map(|(id, _)| *id).unwrap();
    assert_eq!(drawn_in(&s, after), [key[0].1].into(), "between the master and the zones, the master's");
    let key = keyed(&run(&mut s, "graphics", json!({"view": view, "irrigation_colors": "size"})));
    assert_eq!(key.iter().map(|k| k.0.as_str()).collect::<Vec<_>>(), ["DN 32", "DN 50"]);
    assert_eq!(drawn_in(&s, after), [key[1].1].into());
    let key = keyed(&run(&mut s, "graphics", json!({"view": view, "irrigation_colors": "flow"})));
    assert_eq!((key.len(), key[5].0.as_str()), (6, "No flow"), "the main goes on past the last lateral");
    assert_eq!(drawn_in(&s, after), [key[4].1].into(), "it carries the most");
    // Its legend lists them, and again when the view colours by something else.
    let t = run(&mut s, "legend", json!({"view": view, "at": [0, 9000], "kind": "irrigation_colors"}));
    let rows = |s: &Session| {
        let Some(Element::Table(t)) = s.model.elements.get(t["id"].as_u64().unwrap()) else { panic!() };
        (t.columns[0].heading.clone(), t.rows.len(), t.types.len())
    };
    assert_eq!(rows(&s), ("Flow".into(), 6, 6));
    run(&mut s, "graphics", json!({"view": view, "irrigation_colors": "size"}));
    assert_eq!(rows(&s), ("Size".into(), 2, 2));
    let mut bare = Session::new();
    let view = level(&bare);
    assert!(
        refused(&mut bare, "legend", json!({"view": view, "at": [0, 0], "kind": "irrigation_colors"})).contains("no irrigation colours")
    );
}

// Schedules and run times.

/// The rows of a schedule of `category` with `fields`, as `{field: value}`.
fn scheduled(s: &Session, category: &str, fields: &[&str]) -> Vec<Value> {
    let fields = fields.iter().map(|n| crate::schedule::Field { name: n.to_string(), ..Default::default() }).collect::<Vec<_>>();
    let sc = crate::model::Schedule { of: category.into(), fields: fields.clone(), ..Default::default() };
    let t = crate::schedule::table(&s.model, &sc).expect("a table");
    let row = |r: &Vec<Value>| Value::Object(fields.iter().map(|f| f.name.clone()).zip(r.iter().cloned()).collect());
    t.rows.iter().map(row).collect()
}

fn n(v: &Value) -> f64 {
    v.as_f64().unwrap_or_else(|| panic!("a number, not {v}"))
}

/// The ground a zone of one spray of a 2 m throw wets, m², and the rate it gives there, mm an hour.
const ROUND: f64 = std::f64::consts::PI * 4.0;
const RATE: f64 = SPRAY * 60.0 / ROUND;

#[test]
fn the_zone_schedule_lists_each_valves_heads_and_flow() {
    let (mut s, pump) = garden(100.0, 9000.0);
    let (v1, h1) = lateral(&mut s, 3000.0, 3, "Lawn");
    let (v2, _) = lateral(&mut s, 6000.0, 1, "Beds");
    let rows =
        scheduled(&s, "irrigationzone", &["Zone", "Valve", "Sprinklers", "Drip Length", "Flow", "Area", "Precipitation Rate", "Source"]);
    assert_eq!(rows.len(), 2, "{rows:?}");
    let (beds, lawn) = (&rows[0], &rows[1]);
    assert_eq!((&beds["Zone"], n(&beds["Valve"]), n(&beds["Sprinklers"])), (&json!("Beds"), v2 as f64, 1.0));
    assert_eq!((&lawn["Zone"], n(&lawn["Valve"]), n(&lawn["Sprinklers"])), (&json!("Lawn"), v1 as f64, 3.0));
    assert!((n(&lawn["Flow"]) - 3.0 * SPRAY).abs() < 0.02 && n(&lawn["Source"]) == pump as f64, "{lawn}");
    assert!((n(&beds["Area"]) - ROUND).abs() < 0.15 && (n(&beds["Precipitation Rate"]) - RATE).abs() < 0.2, "{beds}");
    // Three throws of 2 m, 2 m apart, wet less than three rounds: the ground counts once where they overlap.
    assert!(n(&lawn["Area"]) > 1.5 * ROUND && n(&lawn["Area"]) < 2.5 * ROUND, "{lawn}");
    // The sprinklers and the valves have schedules of their own.
    let heads = scheduled(&s, "irrigationsprinkler", &["Id", "Zone", "Radius", "Arc", "Flow", "Count"]);
    assert_eq!(heads.len(), 4);
    let first = heads.iter().find(|r| n(&r["Id"]) == h1[0] as f64).expect("the first head");
    assert_eq!((&first["Zone"], n(&first["Radius"]), n(&first["Arc"]), n(&first["Count"])), (&json!("Lawn"), 2000.0, 360.0, 1.0));
    let valves = scheduled(&s, "irrigationvalve", &["Id", "Zone", "Sprinklers", "Master Valve"]);
    assert_eq!(valves.len(), 2);
    assert!(valves.iter().any(|r| r["Zone"] == json!("Lawn") && n(&r["Sprinklers"]) == 3.0 && r["Master Valve"].is_null()), "{valves:?}");
    // A pipe says its zone and how many sprinklers it feeds.
    let pipes = scheduled(&s, "irrigationpipe", &["Zone", "Sprinklers", "Flow"]);
    assert!(pipes.iter().any(|r| r["Zone"] == json!("Beds") && n(&r["Sprinklers"]) == 1.0), "{pipes:?}");
    // And the command makes one, its columns the fields it shows unless told.
    let r = run(&mut s, "schedule", json!({"category": "irrigationzone", "name": "Zones"}));
    assert_eq!(r["rows"].as_array().map(Vec::len), Some(2), "{r}");
}

#[test]
fn runtime_is_water_need_over_precipitation() {
    let (mut s, _) = garden(100.0, 9000.0);
    lateral(&mut s, 3000.0, 1, "Lawn");
    let r = run(&mut s, "irrigation_schedule", json!({"weekly_mm": 21, "days_per_week": 3}));
    let z = zone_of(&r, "Lawn").clone();
    let minutes = 21.0 / RATE * 60.0;
    assert_eq!((&z["need_by"], &z["need_mm_week"]), (&json!("given"), &json!(21.0)));
    assert!((n(&z["minutes_week"]) - minutes).abs() < minutes * 0.02, "{z}");
    assert!((n(&z["minutes_day"]) - minutes / 3.0).abs() < 1.0, "{z}");
    assert!((n(&z["litres_week"]) - 21.0 * ROUND).abs() < 5.0, "a millimetre on a square metre is a litre: {z}");
    assert!(z["cycles"].is_null(), "no soil, no cycles: {z}");
    // Nothing planted there: a lawn's share of the climate's evapotranspiration, the code's or the one asked for.
    let r = run(&mut s, "irrigation_schedule", json!({"eto_mm_week": 40}));
    let z = zone_of(&r, "Lawn");
    assert_eq!((&z["need_by"], n(&z["need_mm_week"])), (&json!("lawn"), 32.0), "{z}");
}

#[test]
fn a_soil_slower_than_the_sprinklers_breaks_the_watering_into_cycles() {
    let (mut s, _) = garden(100.0, 9000.0);
    lateral(&mut s, 3000.0, 1, "Lawn");
    let cycles = |s: &mut Session, soil: &str| {
        let r = run(s, "irrigation_schedule", json!({"weekly_mm": 20, "days_per_week": 2, "soil": soil}));
        let z = zone_of(&r, "Lawn").clone();
        (n(&z["cycles"]["a_day"]), n(&z["cycles"]["minutes_each"]), n(&z["minutes_day"]), n(&r["intake_mm_h"]))
    };
    let (a_day, each, day, intake) = cycles(&mut s, "clay");
    assert!(a_day > 1.0 && (a_day * each - day).abs() < 0.1 * a_day, "{a_day} x {each} is {day}");
    assert!(RATE * each / 60.0 <= intake + 0.05, "each gives what clay takes in in an hour: {each} min");
    let (a_day, each, day, _) = cycles(&mut s, "coarse_sandy");
    assert!(a_day == 1.0 && (each - day).abs() < 0.11, "sand takes it at once");
    let e = refused(&mut s, "irrigation_schedule", json!({"soil": "moon dust"}));
    assert!(e.contains("clay") && e.contains("moon dust"), "{e}");
    for p in [
        json!({"weekly_mm": -1}),
        json!({"weekly_mm": 1e9}),
        json!({"days_per_week": 0}),
        json!({"days_per_week": 2.5}),
        json!({"zone": "none"}),
    ] {
        refused(&mut s, "irrigation_schedule", p);
    }
}

#[test]
fn plants_in_a_zone_set_its_water_need() {
    let (mut s, _) = garden(100.0, 9000.0);
    lateral(&mut s, 3000.0, 1, "Beds");
    lateral(&mut s, 8000.0, 1, "Lawn");
    run(
        &mut s,
        "plant_database",
        json!({"name": "Ours", "add": {"botanical": "Rosa nostra", "habit": "shrub", "mature_height": [1000, 1500], "water_need": "low"}}),
    );
    run(
        &mut s,
        "plant_database",
        json!({"name": "Ours", "add": {"botanical": "Rosa sitiens", "habit": "shrub", "mature_height": [1000, 1500], "water_mm_week": 40}}),
    );
    let mix: Vec<Value> = [("Rosa nostra", 75), ("Rosa sitiens", 25)]
        .iter()
        .map(|(plant, share)| {
            let r = run(&mut s, "plant", json!({"plant": plant}));
            json!({"family": r["family"], "type": r["type"], "share": share})
        })
        .collect();
    run(&mut s, "planting_area", json!({"boundary": [[2000, 1000], [4000, 1000], [4000, 3000], [2000, 3000]], "density": 4, "mix": mix}));
    let r = run(&mut s, "irrigation_schedule", json!({"eto_mm_week": 30}));
    // Three quarters at a low need's 0.2 of the evapotranspiration, one at its own 40 mm.
    let z = zone_of(&r, "Beds");
    assert_eq!(
        (&z["need_by"], n(&z["need_mm_week"]), &z["plants"]),
        (&json!("plants"), 0.75 * 0.2 * 30.0 + 0.25 * 40.0, &json!(16)),
        "{z}"
    );
    assert_eq!(zone_of(&r, "Lawn")["need_by"], json!("lawn"));
    // The schedule says the same at the code's evapotranspiration, and follows the code.
    let need = |s: &Session| n(&scheduled(s, "irrigationzone", &["Zone", "Water per Week"])[0]["Water per Week"]);
    assert!((need(&s) - (0.75 * 0.2 * 28.0 + 10.0)).abs() < 0.06, "{}", need(&s));
}

#[test]
fn drip_lines_water_the_bed_they_run_through_and_say_when_there_is_none() {
    let (mut s, _) = garden(100.0, 9000.0);
    run(&mut s, "irrigation_pipe", json!({"points": [[3000, 0], [3000, 1000]], "offset": 0, "size": 20}));
    run(&mut s, "irrigation_pipe", json!({"points": [[3000, 1000], [3000, 9000]], "offset": 0, "type": "Drip Line 20 mm"}));
    run(&mut s, "valve", json!({"at": [3000, 500], "zone": "Drip"}));
    let r = run(&mut s, "irrigation_schedule", json!({"weekly_mm": 20}));
    let z = zone_of(&r, "Drip");
    assert!(z["minutes_week"].is_null() && z["why"].as_str().is_some_and(|w| w.contains("planting area")), "{z}");
    assert!(scheduled(&s, "irrigationzone", &["Run Time per Week"])[0]["Run Time per Week"].is_null(), "blank, not none");
    let entry = json!({"botanical": "Rosa nostra", "habit": "shrub", "mature_height": [1000, 1500]});
    run(&mut s, "plant_database", json!({"name": "Ours", "add": entry}));
    let made = run(&mut s, "plant", json!({"plant": "Rosa nostra"}));
    let plant = json!({"family": made["family"], "type": made["type"]});
    run(
        &mut s,
        "planting_area",
        json!({"boundary": [[2000, 1000], [4000, 1000], [4000, 9000], [2000, 9000]], "density": 1, "plant": plant}),
    );
    let r = run(&mut s, "irrigation_schedule", json!({"weekly_mm": 20}));
    let z = zone_of(&r, "Drip");
    // 32 L an hour over 16 m²: 2 mm an hour.
    assert!((n(&z["area_m2"]) - 16.0).abs() < 0.2 && (n(&z["minutes_week"]) - 600.0).abs() < 15.0, "{z}");
}

// ---- Valve boxes with their own valves, and connectors one can find ----

/// A valve box of `zones` at the origin turned `angle`, its id and its valves'.
fn boxed(s: &mut Session, zones: Value, more: Value) -> (Id, Vec<Id>) {
    let mut p = json!({"kind": "valve_box", "at": [0, 0], "zones": zones});
    for (k, v) in more.as_object().into_iter().flatten() {
        p[k] = v.clone();
    }
    let made = run(s, "valve", p);
    (made["id"].as_u64().unwrap(), made["valves"].as_array().unwrap().iter().filter_map(Value::as_u64).collect())
}

fn outlet(s: &Session, id: Id) -> crate::view3d::P3 {
    let Some(Element::Component(c)) = s.model.elements.get(id) else { panic!() };
    s.model.component_connectors(c).into_iter().find(|(k, ..)| k.name == "Outlet").and_then(|(_, at, _)| at).unwrap()
}

#[test]
fn a_valve_box_is_placed_with_its_valves_in_a_row_each_an_outlet_of_its_own() {
    let mut s = Session::new();
    let (id, valves) = boxed(&mut s, json!(3), json!({}));
    assert_eq!(json_of(&s, id)["type"], "430 x 300", "the smallest that holds three");
    assert_eq!(valves.len(), 3);
    let outs: Vec<_> = valves.iter().map(|v| outlet(&s, *v)).collect();
    // All out of the same long side, from the inlet's end on, evenly apart.
    assert!(outs.iter().all(|p| (p[1] - outs[0][1]).abs() < 1e-6 && p[1] > 0.0 && p[1] <= 150.0), "{outs:?}");
    assert!((outs[1][0] - outs[0][0] - 430.0 / 3.0).abs() < 1e-3 && (outs[2][0] - outs[1][0] - 430.0 / 3.0).abs() < 1e-3, "{outs:?}");
    let w = s.model.irrigation().unwrap();
    assert_eq!(w.boxes[&id], valves);
    assert_eq!(w.zones.iter().map(|z| z.name.as_str()).collect::<Vec<_>>(), ["Zone 1", "Zone 2", "Zone 3"]);
    // Water into the box reaches every loop drawn from an outlet.
    let pump = json!({"family": "Irrigation Pump", "type": "DN 50", "at": [-2200, 0], "offset": -440, "params": {"Available Flow": 90, "Available Pressure": 400}});
    run(&mut s, "component", pump);
    run(&mut s, "irrigation_pipe", json!({"points": [[-2000, 0], [-215, 0]], "offset": -300, "size": 32}));
    for (k, p) in outs.iter().enumerate() {
        let end = [p[0], 3000.0 + 1000.0 * k as f64];
        run(&mut s, "irrigation_pipe", json!({"points": [[p[0], p[1]], end], "offset": p[2], "size": 25}));
        run(&mut s, "sprinkler", json!({"at": end}));
    }
    let w = s.model.irrigation().unwrap();
    assert!(w.zones.iter().all(|z| z.heads.len() == 1 && z.source.is_some()), "{:?}", w.zones);
}

#[test]
fn a_valve_box_takes_names_a_size_and_warns_where_its_valves_dont_fit() {
    let mut s = Session::new();
    let (_, valves) = boxed(&mut s, json!(["Lawn", "Roses"]), json!({"type": "630 x 400", "size": 32, "depth": 400}));
    assert_eq!(valves.iter().map(|v| super::zones::zone_name(&s.model, *v)).collect::<Vec<_>>(), ["Lawn", "Roses"]);
    assert_eq!(json_of(&s, valves[0])["type"], "DN 32");
    assert!((outlet(&s, valves[1])[2] + 400.0).abs() < 1e-6);
    // The names go on from what there is.
    let (_, more) = boxed(&mut s, json!(1), json!({"at": [5000, 0]}));
    assert_eq!(super::zones::zone_name(&s.model, more[0]), "Zone 1");
    let (_, more) = boxed(&mut s, json!(1), json!({"at": [9000, 0]}));
    assert_eq!(super::zones::zone_name(&s.model, more[0]), "Zone 2");
    // More than fit are made all the same, and the reply, the project's warnings and the check say so.
    let tight = run(&mut s, "valve", json!({"kind": "valve_box", "type": "430 x 300", "at": [0, 9000], "zones": 6}));
    assert_eq!(tight["valves"].as_array().unwrap().len(), 6);
    let said = tight["warnings"][0].as_str().unwrap();
    assert!(said.contains("6 valves") && said.contains("Branching"), "{said}");
    assert!(s.model.warnings().iter().any(|w| w.contains(&format!("valve box {}", tight["id"]))), "{:?}", s.model.warnings());
    let frame = super::boxes::over(&s.model, P2(0.0, 9000.0)).unwrap().1;
    for v in tight["valves"].as_array().unwrap() {
        let o = outlet(&s, v.as_u64().unwrap());
        assert!(frame.holds(P2(o[0], o[1])), "in the box, close together: {o:?}");
    }
    // Room enough on both sides of the manifold, or in the type taken when none is named.
    run(&mut s, "modify", json!({"id": tight["id"], "params": {"Branching": true}}));
    assert!(super::boxes::tight(&s.model, tight["id"].as_u64().unwrap()).is_empty(), "{:?}", s.model.warnings());
    let (id, _) = boxed(&mut s, json!(6), json!({"at": [0, 12000]}));
    assert_eq!(json_of(&s, id)["type"], "1000 x 500");
    let (id, _) = boxed(&mut s, json!(6), json!({"at": [0, 15000], "branching": true}));
    assert_eq!(json_of(&s, id)["type"], "430 x 300");
    // None long enough: the longest.
    let (id, valves) = boxed(&mut s, json!(30), json!({"at": [0, 18000]}));
    assert_eq!((&json_of(&s, id)["type"], valves.len()), (&json!("1200 x 600"), 30));
    for bad in [json!(-1), json!(1.5), json!("x"), json!([1]), json!(1e300), json!(101)] {
        refused(&mut s, "valve", json!({"kind": "valve_box", "at": [0, 21000], "zones": bad}));
    }
    refused(&mut s, "valve", json!({"at": [0, 21000], "zones": 2}));
    for bad in [json!(-1), json!(2.5), json!(101), json!(1e300)] {
        refused(&mut s, "modify", json!({"id": id, "params": {"Valves": bad}}));
    }
    let (_, none) = boxed(&mut s, json!(0), json!({"at": [0, 24000]}));
    assert!(none.is_empty());
}

#[test]
fn a_zone_valve_placed_in_a_box_is_the_boxs_next() {
    let mut s = Session::new();
    let (id, valves) = boxed(&mut s, json!(1), json!({"type": "430 x 300", "angle": 90}));
    let v = run(&mut s, "valve", json!({"at": [10, 120], "zone": "Beds"}))["id"].as_u64().unwrap();
    let (a, b) = (outlet(&s, valves[0]), outlet(&s, v));
    // The box turned a quarter: its row runs north, its outlets west; the two share its length.
    assert!((a[0] - b[0]).abs() < 1e-3 && (b[1] - a[1] - 215.0).abs() < 1e-3, "{a:?} {b:?}");
    assert_eq!(super::boxes::seat(&s.model, v).map(|x| (x.id, x.number)), Some((id, 2)));
    assert_eq!(json_of(&s, id)["params"]["Valves"], json!(2.0), "the box says how many it has");
    // Named by the box, wherever the click was; as a component placed there too.
    let w = run(&mut s, "valve", json!({"at": [2000, 0], "box": id}))["id"].as_u64().unwrap();
    let c = run(&mut s, "component", json!({"family": "Zone Valve", "type": "DN 25", "at": [0, 50]}))["id"].as_u64().unwrap();
    assert_eq!(super::boxes::valves_in(&s.model, id), [valves[0], v, w, c]);
    assert!((outlet(&s, c)[0] - a[0]).abs() < 1e-3, "in the row with the others");
    // One moved out is out, one deleted is gone: the rest close up.
    run(&mut s, "move", json!({"ids": [w], "by": [5000, 0]}));
    run(&mut s, "delete", json!({"ids": [valves[0]]}));
    assert_eq!(super::boxes::valves_in(&s.model, id), [v, c]);
    assert_eq!(super::boxes::seat(&s.model, v).map(|x| x.number), Some(1));
    assert!(super::boxes::seat(&s.model, w).is_none() && json_of(&s, id)["params"]["Valves"] == json!(2.0));
    refused(&mut s, "valve", json!({"at": [0, 0], "box": v}));
    refused(&mut s, "valve", json!({"at": [0, 0], "box": id, "kind": "backflow"}));
}

#[test]
fn a_branching_box_has_its_valves_in_pairs_out_of_both_sides() {
    let mut s = Session::new();
    let (id, valves) = boxed(&mut s, json!(5), json!({"branching": true, "type": "630 x 400"}));
    let outs: Vec<_> = valves.iter().map(|v| outlet(&s, *v)).collect();
    for (k, o) in outs.iter().enumerate() {
        assert!(if k % 2 == 0 { o[1] > 50.0 } else { o[1] < -50.0 }, "{k}: {outs:?}");
        assert!((o[0] - outs[k - k % 2][0]).abs() < 1e-6, "back to back: {outs:?}");
    }
    assert!((outs[2][0] - outs[0][0] - 210.0).abs() < 1e-6 && (outs[4][0] - outs[2][0] - 210.0).abs() < 1e-6, "{outs:?}");
    // Its symbol has them on both sides too, each number once.
    assert_eq!(numbers_drawn(&s, id, 100.0), (1..=5).map(|k| Some(k.to_string())).collect::<Vec<_>>());
    run(&mut s, "modify", json!({"id": id, "params": {"Branching": false}}));
    assert!(valves.iter().all(|v| outlet(&s, *v)[1] > 0.0), "in a row again");
}

#[test]
fn a_boxs_pipes_stay_joined_as_it_is_recounted_resized_and_branched() {
    let mut s = Session::new();
    let (id, valves) = boxed(&mut s, json!(3), json!({"type": "630 x 400"}));
    for (k, v) in valves.iter().enumerate() {
        let o = outlet(&s, *v);
        run(&mut s, "irrigation_pipe", json!({"points": [[o[0], o[1]], [o[0], 3000.0 + 500.0 * k as f64]], "offset": o[2], "size": 25}));
    }
    let joined = |s: &Session| {
        valves
            .iter()
            .filter(|v| s.model.elements.contains_key(**v))
            .all(|v| crate::routing::offered::offered(&s.model, *v).iter().all(|o| o.joined))
    };
    assert!(joined(&s));
    for change in [json!({"params": {"Valves": 6}}), json!({"type": "1000 x 500"}), json!({"params": {"Valves": 2}})] {
        let mut p = change.clone();
        p["id"] = json!(id);
        run(&mut s, "modify", p);
        assert!(joined(&s), "{change}");
    }
    assert_eq!(super::boxes::valves_in(&s.model, id), valves[..2], "the last ones go");
}

#[test]
fn a_box_says_how_deep_it_is_and_warns_of_pipes_under_it() {
    let mut s = Session::new();
    let (id, _) = boxed(&mut s, json!(2), json!({}));
    let foot = |s: &Session| {
        let Some(Element::Component(c)) = s.model.elements.get(id) else { panic!() };
        s.model.component_pieces(c).iter().map(|p| p.bottom).fold(0.0, f64::min)
    };
    assert!((foot(&s) + 450.0).abs() < 1e-6, "{}", foot(&s));
    run(&mut s, "modify", json!({"id": id, "params": {"Box Depth": 900}}));
    assert!((foot(&s) + 900.0).abs() < 1e-6);
    assert!(super::boxes::tight(&s.model, id).is_empty());
    run(&mut s, "modify", json!({"id": id, "params": {"Box Depth": 250}}));
    assert!(super::boxes::tight(&s.model, id)[0].contains("Box Depth"), "{:?}", super::boxes::tight(&s.model, id));
    // Placed: as deep as asked, else as far under its pipes as ever.
    let depth = |s: &Session, more: Value| json_of(s, more.as_u64().unwrap())["params"]["Box Depth"].as_f64().unwrap();
    let a = run(&mut s, "valve", json!({"at": [5000, 0], "kind": "valve_box", "box_depth": 700}))["id"].clone();
    let b = run(&mut s, "valve", json!({"at": [9000, 0], "kind": "valve_box", "depth": 600}))["id"].clone();
    assert_eq!((depth(&s, a), depth(&s, b)), (700.0, 750.0));
    for bad in [json!(0), json!(-5), json!(1e9)] {
        refused(&mut s, "modify", json!({"id": id, "params": {"Box Depth": bad}}));
    }
}

#[test]
fn a_box_placed_as_a_component_has_the_valves_it_says_and_one_of_an_older_project_keeps_working() {
    let mut s = Session::new();
    let id = run(&mut s, "component", json!({"family": "Valve Box", "type": "430 x 300", "at": [0, 0]}))["id"].as_u64().unwrap();
    assert_eq!(super::boxes::valves_in(&s.model, id).len(), 3);
    // Before a box had a number of its own, its type said how many it holds.
    let of_type = |n: usize| json!({"430 x 300": {"Length": 430, "Width": 300, "Valves": n}});
    let number = |name: &str, x: f64| json!({"name": name, "kind": if name == "Valves" { "number" } else { "length" }, "value": x});
    let old = json!({
        "name": "Old Box", "category": "irrigationvalve", "kind": "valve_box", "types": of_type(3),
        "parameters": [number("Length", 430.0), number("Width", 300.0), number("Valves", 3.0)],
        "forms": [{"profile": [["-Length / 2", "-Width / 2"], ["Length / 2", "-Width / 2"], ["Length / 2", "Width / 2"], ["-Length / 2", "Width / 2"]], "from": -400, "to": 0}]
    });
    run(&mut s, "family", old);
    let made = run(&mut s, "valve", json!({"family": "Old Box", "type": "430 x 300", "at": [5000, 0], "zones": 2}));
    let id = made["id"].as_u64().unwrap();
    assert_eq!(super::boxes::valves_in(&s.model, id).len(), 2);
    run(&mut s, "family", json!({"name": "Old Box", "types": of_type(6)}));
    assert_eq!(super::boxes::valves_in(&s.model, id).len(), 6);
    assert!(refused(&mut s, "valve", json!({"family": "Old Box", "at": [9000, 0], "branching": true})).contains("Branching"));
}

#[test]
fn a_valve_stands_level_with_its_manifold_on_sloping_ground() {
    let mut s = plain();
    ridge(&mut s);
    let made = run(&mut s, "valve", json!({"kind": "valve_box", "at": [4000, 4000], "zones": 6, "angle": 30}));
    let Some(Element::Component(b)) = s.model.elements.get(made["id"].as_u64().unwrap()) else { panic!() };
    let inlet = s.model.component_connectors(b)[0].1.unwrap()[2];
    for v in made["valves"].as_array().unwrap() {
        let z = outlet(&s, v.as_u64().unwrap())[2];
        assert!((z - inlet).abs() < 0.01, "{z} {inlet}");
    }
    // On the ground as on a level: found, recounted, and its connectors under the pointer.
    let id = made["id"].as_u64().unwrap();
    assert_eq!(super::boxes::over(&s.model, P2(4000.0, 4000.0)).map(|x| x.0), Some(id));
    run(&mut s, "modify", json!({"id": id, "params": {"Valves": 7}}));
    let seventh = *super::boxes::valves_in(&s.model, id).last().unwrap();
    assert!((outlet(&s, seventh)[2] - inlet).abs() < 0.01);
    let level = s.model.levels()[0].0;
    let at = super::symbol::shown_at(&s.model, seventh, 1, 100.0).unwrap();
    assert_eq!(super::symbol::connector_under(&s.model, level, 100.0, at, &|_| true).map(|u| u.id), Some(seventh));
}

/// The numbers a plan at 1 : `n` letters on the valves of box `id`, by valve; none for one it draws nothing of.
fn numbers_drawn(s: &Session, id: Id, n: f64) -> Vec<Option<String>> {
    let label = |v: &Id| {
        let Some(Element::Component(c)) = s.model.elements.get(*v) else { panic!() };
        let marks = super::symbol::of_component(&s.model, c, n).unwrap();
        marks.into_iter().find_map(|(k, ..)| if let crate::family::Mark::Label { text, .. } = k { Some(text) } else { None })
    };
    super::boxes::valves_in(&s.model, id).iter().map(label).collect()
}

#[test]
fn a_boxs_number_of_valves_changed_makes_that_many_and_its_length_changed_loses_none() {
    let mut s = Session::new();
    let (id, _) = boxed(&mut s, json!(3), json!({}));
    let one_to = |n: usize| (1..=n).map(|k| Some(k.to_string())).collect::<Vec<_>>();
    // As Properties and Type Properties change them.
    run(&mut s, "modify", json!({"id": id, "params": {"Valves": 6}}));
    assert_eq!(numbers_drawn(&s, id, 100.0), one_to(6));
    run(&mut s, "family", json!({"name": "Valve Box", "types": {"430 x 300": {"Length": 1200, "Width": 300}}}));
    for n in [10.0, 50.0, 100.0, 500.0] {
        assert_eq!(numbers_drawn(&s, id, n), one_to(6), "1 : {n}");
    }
}

#[test]
fn a_box_takes_its_valves_along() {
    let mut s = Session::new();
    let (id, valves) = boxed(&mut s, json!(3), json!({}));
    let place = |s: &Session, id: Id| outlet(s, id);
    let was: Vec<_> = valves.iter().map(|v| place(&s, *v)).collect();
    run(&mut s, "move", json!({"ids": [id], "by": [1000, 500, 100]}));
    for (v, w) in valves.iter().zip(&was) {
        let p = place(&s, *v);
        assert!((p[0] - w[0] - 1000.0).abs() < 1e-6 && (p[1] - w[1] - 500.0).abs() < 1e-6 && (p[2] - w[2] - 100.0).abs() < 1e-6, "{p:?}");
    }
    // Selected with some of them, no valve goes twice.
    run(&mut s, "move", json!({"ids": [id, valves[0]], "by": [-1000, -500, -100]}));
    run(&mut s, "rotate", json!({"ids": [id], "about": [0, 0], "angle": 180}));
    let p = place(&s, valves[0]);
    assert!((p[0] + was[0][0]).abs() < 1e-3 && (p[1] + was[0][1]).abs() < 1e-3, "{p:?}");
    run(&mut s, "mirror", json!({"ids": [id], "axis": [[0, 0], [1000, 0]]}));
    assert!((place(&s, valves[0])[1] - was[0][1]).abs() < 1e-3);
    assert_eq!(super::boxes::seat(&s.model, valves[2]).map(|x| x.number), Some(3));
    let before = s.model.irrigation().unwrap().zones.len();
    let copied = run(&mut s, "copy", json!({"ids": [id], "by": [3000, 0]}));
    assert_eq!(copied["ids"].as_array().unwrap().len(), 4, "{copied}");
    let w = s.model.irrigation().unwrap();
    assert_eq!((before, w.zones.len()), (3, 6));
    let mut names: Vec<_> = w.zones.iter().map(|z| z.name.clone()).collect();
    names.sort();
    names.dedup();
    assert_eq!(names.len(), 6, "a copy's zones are zones of their own: {names:?}");
    run(&mut s, "delete", json!({"ids": [id]}));
    assert!(valves.iter().all(|v| s.model.elements.get(*v).is_none()), "deleted with its box");
    assert_eq!(s.model.irrigation().unwrap().zones.len(), 3);
}

#[test]
fn a_box_made_larger_or_turned_keeps_each_valve_in_its_slot() {
    let mut s = Session::new();
    let (id, valves) = boxed(&mut s, json!(3), json!({}));
    run(&mut s, "modify", json!({"id": id, "type": "630 x 400"}));
    let numbers = |s: &Session| valves.iter().map(|v| super::boxes::seat(&s.model, *v).map(|x| x.number)).collect::<Vec<_>>();
    assert_eq!(numbers(&s), [Some(1), Some(2), Some(3)]);
    run(&mut s, "modify", json!({"id": id, "angle": 90}));
    assert_eq!(numbers(&s), [Some(1), Some(2), Some(3)]);
    assert!(outlet(&s, valves[0])[0] < 0.0, "turned with it");
    // Too small for them, it keeps them all.
    run(&mut s, "modify", json!({"id": id, "type": "250 x 250"}));
    assert_eq!(numbers(&s), [Some(1), Some(2), Some(3)]);
    assert_eq!(s.model.irrigation().unwrap().boxes[&id], valves);
}

#[test]
fn a_valve_boxs_symbol_has_room_for_every_valve_whatever_the_box_and_says_when_it_isnt_to_scale() {
    use crate::family::Mark;
    let mut s = Session::new();
    let (id, _) = boxed(&mut s, json!(10), json!({"type": "430 x 300"}));
    let marks = |s: &Session, id: Id, n: f64| {
        let Some(Element::Component(c)) = s.model.elements.get(id) else { panic!() };
        super::symbol::of_component(&s.model, c, n).unwrap()
    };
    let text = |s: &Session, n: f64| {
        let label = |(k, ..): crate::family::Tagged| if let Mark::Label { text, .. } = k { Some(text) } else { None };
        marks(s, id, n).into_iter().find_map(label)
    };
    let reach = |k: &[crate::family::Tagged]| {
        k.iter().filter(|(m, ..)| matches!(m, Mark::Fill { .. })).flat_map(|(m, ..)| m.points()).map(|p| p.0).fold(0.0, f64::max)
    };
    // 4 mm valves a column of 3.8 mm of paper each at the least.
    for (branching, columns) in [(false, 10.0), (true, 5.0)] {
        run(&mut s, "modify", json!({"id": id, "params": {"Branching": branching}}));
        for n in [50.0, 100.0, 200.0, 500.0] {
            assert_eq!(numbers_drawn(&s, id, n).iter().flatten().count(), 10, "1 : {n}");
            let half = reach(&marks(&s, id, n));
            assert!((half - (columns * 3.8 * n / 2.0).max(215.0)).abs() < 1e-6, "1 : {n}: {half}");
            assert_eq!(text(&s, n).as_deref(), Some("Not to scale"));
        }
    }
    // As large on paper as a symbol or larger, it is drawn as it is, and says nothing.
    run(&mut s, "modify", json!({"id": id, "type": "1200 x 600"}));
    assert_eq!((reach(&marks(&s, id, 20.0)), text(&s, 20.0)), (600.0, None));
    // Each valve's line leaves the symbol over the outlet its pipe is on.
    for n in [20.0, 100.0] {
        for (k, v) in super::boxes::valves_in(&s.model, id).into_iter().enumerate() {
            let o = outlet(&s, v);
            let at = super::symbol::shown_at(&s.model, v, 1, n).unwrap();
            assert!((at.0 - o[0]).abs() < 1e-6 && (at.1 > 0.0) == (k % 2 == 0), "{at:?} {o:?}");
            assert!(marks(&s, v, n).iter().any(|(m, ..)| m.points().iter().any(|p| p.dist(at) < 1e-6)));
        }
    }
}

#[test]
fn a_valve_boxs_symbol_covers_the_pipes_under_it_whichever_was_made_first() {
    let mut s = Session::new();
    // A pipe through where the box will be, and one after it.
    run(&mut s, "irrigation_pipe", json!({"points": [[-3000, 100], [3000, 100]], "offset": -900, "size": 25}));
    let (id, _) = boxed(&mut s, json!(4), json!({"at": [0, 0]}));
    run(&mut s, "irrigation_pipe", json!({"points": [[-3000, 250], [3000, 250]], "offset": -900, "size": 25}));
    let level = s.model.levels()[0].0;
    let view = crate::render::View { cx: 0.0, cy: 0.0, scale: 0.2, width: 400, height: 400, angle: 0.0 };
    let d = crate::render::draw(&s.model, level, view);
    // Between two valves' columns, the top thing drawn is the box, not a pipe.
    for y in [100.0, 250.0] {
        assert_eq!(d.pick(d.view.px(P2(0.0, y)), 1.0).map(|x| x == id || super::boxes::seat(&s.model, x).is_some()), Some(true), "{y}");
    }
}

#[test]
fn a_through_valves_symbol_has_a_stub_each_side_and_says_which_way_it_goes() {
    use crate::family::Mark;
    for kind in ["zone_valve", "master_valve", "backflow"] {
        let marks = super::symbol::marks(kind, 400.0, 0.0, std::f64::consts::TAU);
        let xs = marks.iter().flat_map(|m| m.points()).map(|p| p.0);
        assert!(xs.clone().fold(0.0, f64::min) < -201.0 && xs.fold(0.0, f64::max) > 201.0, "{kind}");
        let arrow = |m: &Mark| matches!(m, Mark::Line { pts, .. } if pts.len() == 4 && pts.iter().all(|p| p.0 > 200.0));
        assert_eq!(marks.iter().filter(|m| arrow(m)).count(), 1, "{kind}: an arrowhead at its outlet alone");
    }
}

#[test]
fn a_point_on_either_side_of_a_valves_symbol_is_that_sides_connector() {
    let mut s = Session::new();
    let v = run(&mut s, "valve", json!({"at": [0, 0], "angle": 90}))["id"].as_u64().unwrap();
    let level = s.model.levels()[0].0;
    let under = |s: &Session, q: P2| super::symbol::connector_under(&s.model, level, 100.0, q, &|_| true).map(|c| (c.id, c.name, c.at));
    let (id, name, at) = under(&s, P2(30.0, 180.0)).expect("on its outlet's side");
    assert_eq!((id, name.as_str()), (v, "Outlet"));
    assert!((at[1] - outlet(&s, v)[1]).abs() < 1e-6);
    assert_eq!(under(&s, P2(0.0, -230.0)).map(|x| x.1).as_deref(), Some("Inlet"));
    assert!(under(&s, P2(900.0, 0.0)).is_none());
    assert!(super::symbol::connector_under(&s.model, level, 100.0, P2(0.0, 100.0), &|id| id != v).is_none(), "not one that is hidden");
    // A sprinkler's one connector, from anywhere on its symbol.
    let h = run(&mut s, "sprinkler", json!({"at": [5000, 0]}))["id"].as_u64().unwrap();
    assert_eq!(under(&s, P2(5080.0, 60.0)).map(|x| x.0), Some(h));
    // A box's slots: each its own valve's outlet; its other end, its inlet.
    let (b, valves) = boxed(&mut s, json!(3), json!({"at": [0, 5000]}));
    for (k, v) in valves.iter().enumerate() {
        let x = (k as f64 - 1.0) * 380.0;
        assert_eq!(under(&s, P2(x + 100.0, 5000.0 + 300.0)).map(|x| (x.0, x.1)), Some((*v, "Outlet".into())));
    }
    assert_eq!(under(&s, P2(-600.0, 4950.0)).map(|x| (x.0, x.1)), Some((b, "Inlet".into())));
}

#[test]
fn the_valve_boxs_lid_comes_off() {
    let mut s = Session::new();
    let (id, _) = boxed(&mut s, json!(3), json!({}));
    let pieces = |s: &Session| {
        let Some(Element::Component(c)) = s.model.elements.get(id) else { panic!() };
        s.model.component_pieces(c).len()
    };
    let closed = pieces(&s);
    run(&mut s, "modify", json!({"id": id, "params": {"Lid": false}}));
    assert_eq!(pieces(&s), closed - 1);
    assert_eq!(s.model.irrigation().unwrap().boxes[&id].len(), 3, "it holds them open or shut");
}

#[test]
fn a_pipes_tool_lands_on_the_connector_of_the_side_of_a_valve_it_is_on() {
    use crate::snap::{Kind, Reach, Snaps, snap_with};
    let mut s = Session::new();
    let v = run(&mut s, "valve", json!({"at": [1000, 1000]}))["id"].as_u64().unwrap();
    let level = s.model.levels()[0].0;
    let at = |s: &Session, q: P2, routes: bool| {
        let o = Snaps { run_centres: routes, ..Snaps::default() };
        snap_with(&s.model, level, q, Reach { point: 20.0, line: 20.0 }, &[], false, &o, &[])
    };
    let out = outlet(&s, v);
    let f = at(&s, P2(1240.0, 1070.0), true);
    assert_eq!((f.kind, f.source), (Kind::Connector, Some(v)));
    assert!(f.at.dist(P2(out[0], out[1])) < 1e-6, "{f:?}");
    // Another tool's snaps are what they were.
    assert_ne!(at(&s, P2(1240.0, 1070.0), false).kind, Kind::Connector);
}

#[test]
fn a_component_offers_its_connectors_and_a_box_each_valves_outlet() {
    use crate::routing::offered::offered;
    let mut s = Session::new();
    let v = run(&mut s, "valve", json!({"at": [0, 3000]}))["id"].as_u64().unwrap();
    let got = offered(&s.model, v);
    assert_eq!(got.iter().map(|o| (o.name.as_str(), o.joined)).collect::<Vec<_>>(), [("Inlet", false), ("Outlet", false)]);
    assert!(got.iter().all(|o| o.category() == "irrigationpipe" && o.size.is_some()));
    let p = got[1].at;
    run(&mut s, "irrigation_pipe", json!({"points": [[p[0], p[1]], [3000, 3000]], "offset": p[2], "size": 20}));
    assert_eq!(offered(&s.model, v).iter().map(|o| o.joined).collect::<Vec<_>>(), [false, true]);
    let (id, valves) = boxed(&mut s, json!(["Lawn", "Beds"]), json!({}));
    let got = offered(&s.model, id);
    assert_eq!(got[0].name, "Inlet");
    assert_eq!(got[1..].iter().map(|o| o.slot.clone().unwrap()).collect::<Vec<_>>(), [(1, "Lawn".to_string()), (2, "Beds".to_string())]);
    assert_eq!(got[1..].iter().map(|o| o.id).collect::<Vec<_>>(), valves);
    assert_eq!(offered(&s.model, valves[0]).len(), 1, "its inlet is the manifold's");
}

#[test]
fn a_box_in_a_group_has_its_own_valves_in_every_instance() {
    let mut s = Session::new();
    let (id, _) = boxed(&mut s, json!(3), json!({}));
    let made = run(&mut s, "create_group", json!({"ids": [id], "name": "Valves"}));
    let placed = run(&mut s, "copy", json!({"ids": [made["id"]], "by": [5000, 0]}));
    assert!(!placed.is_null());
    let all = super::boxes::boxes(&s.model);
    assert_eq!(all.len(), 2);
    for (b, frame) in all {
        let mine = super::boxes::valves_in(&s.model, b);
        assert_eq!(mine.len(), 3, "box {b}");
        assert!(mine.iter().all(|v| frame.holds(P2(outlet(&s, *v)[0], outlet(&s, *v)[1]))), "in its own box");
    }
}
