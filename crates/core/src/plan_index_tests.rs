//! Plan component selection, shape reuse and edit invalidation.
use crate::component_geometry::{
    index,
    shape::{BUILDS, SERIAL},
};
use crate::engine::Session;
use crate::model::{Element, Model};
use crate::render::{self, Drawing, View};
use serde_json::{Value, json};

const LEVEL: u64 = 100000;

fn run(s: &mut Session, id: &str, p: Value) -> Value {
    s.execute(id, &p).unwrap()
}

fn id_of(v: &Value) -> u64 {
    v["id"].as_u64().or_else(|| v["ids"][0].as_u64()).unwrap()
}

/// A box family, its width a type parameter, its height each instance's own; on a wall's face, it follows it.
fn boxes() -> Session {
    let mut s = Session::new();
    run(
        &mut s,
        "family",
        json!({"name": "Box", "category": "generic", "options": {"work_plane_based": true, "always_vertical": false},
               "parameters": [{"name": "W", "value": 800}, {"name": "Height", "instance": true, "value": 600}],
               "types": {"T": {}, "U": {"W": 500}}, "forms": [{"profile": [[0, 0], ["W", 0], ["W", 400], [0, 400]], "to": "Height"}]}),
    );
    s
}

/// `side` by `side` boxes 2 m apart from the origin, each its own height: one placed by the command, the rest put straight in.
fn grid(side: usize) -> Session {
    let mut s = boxes();
    let first = id_of(&run(&mut s, "component", json!({"family": "Box", "at": [0, 0]})));
    let Some(Element::Component(one)) = s.model.elements.get(first).cloned() else { panic!("a box") };
    let model = std::sync::Arc::make_mut(&mut s.model);
    model.elements.remove(first);
    for k in 0..side * side {
        let mut c = one.clone();
        c.params = [("Height".to_string(), json!(600 + k))].into_iter().collect();
        c.at = crate::geom::P2((k % side) as f64 * 2000.0, (k / side) as f64 * 2000.0);
        model.insert(Element::Component(c));
    }
    s
}

/// A screen 10 m by 8 m, its middle at (`cx`, `cy`).
fn at(cx: f64, cy: f64) -> View {
    View { angle: 0.0, scale: 0.1, cx, cy, width: 1000, height: 800 }
}

fn same(a: &Drawing, b: &Drawing) -> bool {
    a.prims.len() == b.prims.len()
        && a.owners == b.owners
        && a.parts == b.parts
        && a.prims.iter().zip(&b.prims).all(|(x, y)| x.points() == y.points())
}

fn check(m: &std::sync::Arc<Model>, level: u64, view: View, what: &str) -> Drawing {
    // The test twin scans all elements. A fresh derived cache also checks that no old shape survived an edit.
    let indexed = render::draw_near(m, level, view);
    let mut fresh = (**m).clone();
    fresh.derived = Default::default();
    let drawn = render::draw_near(&fresh, level, view);
    assert!(same(&indexed, &drawn), "{what}");
    index::check_fresh(m);
    indexed
}

#[test]
fn a_pan_over_the_indexed_model_looks_only_near_the_window() {
    // 900 boxes over 60 m; a screen of 10 m by 8 m, its window three times that: some 15 by 12 of them.
    let s = grid(30);
    let view = at(20_000.0, 20_000.0);
    render::draw_near(&s.model, LEVEL, view);
    let keys = index::stats(&s.model).0;
    let panned = at(25_000.0, 20_000.0);
    let d = render::without_plan_twin(|| render::draw_near(&s.model, LEVEL, panned));
    assert_eq!(index::stats(&s.model).0, keys);
    let (cells, candidates) = index::QUERY.with(std::cell::Cell::get);
    assert!(cells > 0 && cells <= 100, "{cells}");
    assert!(candidates < 400, "{candidates} of 900");
    assert!(d.owners.iter().flatten().count() > 0);
    check(&s.model, LEVEL, panned, "panned");
}

#[test]
fn an_edit_finds_again_only_that_component_in_the_index() {
    let mut s = grid(10);
    let view = at(8_000.0, 8_000.0);
    render::draw_near(&s.model, LEVEL, view);
    let one =
        s.model.elements.iter().find(|(_, e)| matches!(e, Element::Component(_))).map(|(id, _)| *id).unwrap_or_else(|| panic!("a box"));
    run(&mut s, "modify", json!({"id": one, "params": {"Height": 999}}));
    let before = index::stats(&s.model).0;
    render::draw_near(&s.model, LEVEL, view);
    let after = index::stats(&s.model).0;
    assert_eq!(after - before, 1, "the one edited, alone");
    check(&s.model, LEVEL, view, "edited");
}

#[test]
fn the_indexed_plan_is_the_plan_among_every_component_at_random_views_and_through_edits() {
    let mut s = grid(12);
    // A wall through them, a second type, and one turned.
    run(&mut s, "wall", json!({"points": [[0, 1000], [24000, 1000]]}));
    let mut seed = 0x2545_f491_4f6c_dd1du64;
    let mut rand = move || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed >> 11) as f64 / (1u64 << 53) as f64
    };
    for k in 0..10 {
        let view = View { angle: rand() * 360.0, scale: 0.02 + rand() * 0.3, cx: rand() * 24_000.0, cy: rand() * 24_000.0, ..at(0.0, 0.0) };
        check(&s.model, LEVEL, view, &format!("random view {k}"));
    }
    let view = at(6_000.0, 6_000.0);
    check(&s.model, LEVEL, view, "before the edits");
    let ids: Vec<u64> = s.model.elements.iter().filter(|(_, e)| matches!(e, Element::Component(_))).map(|(id, _)| *id).collect();
    run(&mut s, "move", json!({"ids": [ids[3]], "by": [30_000, 0]}));
    check(&s.model, LEVEL, view, "moved out of the window");
    run(&mut s, "move", json!({"ids": [ids[100]], "by": [-14_000, -14_000]}));
    check(&s.model, LEVEL, view, "moved into the window");
    run(&mut s, "delete", json!({"ids": [ids[14]]}));
    check(&s.model, LEVEL, view, "deleted");
    run(&mut s, "component", json!({"family": "Box", "at": [5_000, 7_000], "angle": 30}));
    check(&s.model, LEVEL, view, "added");
    run(&mut s, "modify", json!({"id": ids[15], "type": "U"}));
    assert!(matches!(s.model.elements.get(ids[15]), Some(Element::Component(c)) if c.type_name == "U"));
    check(&s.model, LEVEL, view, "its type changed");
    for k in 0..5 {
        run(&mut s, "undo", json!({}));
        check(&s.model, LEVEL, view, &format!("undone {k}"));
    }
    run(&mut s, "redo", json!({}));
    check(&s.model, LEVEL, view, "redone");
}

/// A column-like box two storeys tall, on Level 1: in Level 2's plan, as drawn without the index.
#[test]
fn a_component_of_level_1_reaching_into_level_2s_range_is_drawn_in_its_plan() {
    let mut s = boxes();
    let upper = id_of(&run(&mut s, "level", json!({"elevation": 3000})));
    let tall = id_of(&run(&mut s, "component", json!({"family": "Box", "at": [0, 0], "params": {"Height": 5000}})));
    let short = id_of(&run(&mut s, "component", json!({"family": "Box", "at": [2000, 0], "params": {"Height": 900}})));
    let view = at(1_000.0, 0.0);
    let d = check(&s.model, upper, view, "Level 2");
    assert!(d.owners.contains(&Some(tall)), "the tall one, in Level 2's plan");
    assert!(!d.owners.contains(&Some(short)), "the short one, not");
}

/// A type's value changed: every one of the type drawn anew, none from what was found of it before.
#[test]
fn a_type_parameter_changed_redraws_every_one_of_its_type() {
    let mut s = boxes();
    for x in [0, 3000, 6000] {
        run(&mut s, "component", json!({"family": "Box", "at": [x, 0]}));
    }
    let view = at(3_000.0, 0.0);
    let before = check(&s.model, LEVEL, view, "before");
    run(&mut s, "family", json!({"name": "Box", "types": {"T": {"W": 1500}}}));
    let after = check(&s.model, LEVEL, view, "its type's width changed");
    assert!(!same(&before, &after), "drawn anew");
}

#[test]
fn what_places_a_component_brings_its_index_up_to_date() {
    let mut s = boxes();
    let wall = id_of(&run(&mut s, "wall", json!({"points": [[0, 0], [6000, 0]]})));
    let hosted = id_of(&run(
        &mut s,
        "component",
        json!({"family": "Box", "at": [2000, 0, 500], "host": {"face": {"element": wall, "face": "exterior"}}}),
    ));
    let view = at(3_000.0, 0.0);
    let was = check(&s.model, LEVEL, view, "hosted");
    assert!(was.owners.contains(&Some(hosted)));
    run(&mut s, "move", json!({"ids": [wall], "by": [0, 30_000]}));
    let moved = check(&s.model, LEVEL, view, "its wall moved off the window");
    assert!(!moved.owners.contains(&Some(hosted)), "it went with its wall");
    check(&s.model, LEVEL, at(3_000.0, 30_000.0), "where its wall went");
    run(&mut s, "type", json!({"category": "wall", "name": "Generic - 200mm", "thickness": 600}));
    check(&s.model, LEVEL, at(3_000.0, 30_000.0), "its wall's type thicker");
    // A level raised: what stands on it rises with it.
    let upper = id_of(&run(&mut s, "level", json!({"elevation": 3000})));
    let on_upper = id_of(&run(&mut s, "component", json!({"family": "Box", "at": [0, 5000], "level": upper})));
    check(&s.model, upper, view, "on Level 2");
    run(&mut s, "modify", json!({"id": upper, "elevation": 9000}));
    check(&s.model, upper, view, "Level 2 raised");
    check(&s.model, LEVEL, view, "Level 1 under it");
    // A group of it, moved.
    let made = run(&mut s, "create_group", json!({"ids": [on_upper]}));
    let group = s
        .model
        .elements
        .iter()
        .find(|(_, e)| matches!(e, Element::ModelGroup(_)))
        .map(|(id, _)| *id)
        .unwrap_or_else(|| panic!("a model group: {made}"));
    run(&mut s, "move", json!({"ids": [group], "by": [4000, 0]}));
    check(&s.model, upper, view, "its group moved");
    // A link of a project with a box in it, reloaded once the box moved.
    let path = std::env::temp_dir().join(format!("plan-index-link-{}.bimcraft", std::process::id()));
    let path = path.to_string_lossy().into_owned();
    let mut other = boxes();
    let linked_box = id_of(&run(&mut other, "component", json!({"family": "Box", "at": [1000, -3000]})));
    run(&mut other, "save", json!({"path": path}));
    let mut s = boxes();
    let link = id_of(&run(&mut s, "link", json!({"path": path})));
    let seen = s.seen();
    check(&seen, LEVEL, view, "linked");
    run(&mut other, "move", json!({"ids": [linked_box], "by": [3000, 0]}));
    run(&mut other, "save", json!({"path": path}));
    run(&mut s, "reload", json!({"id": link}));
    let _ = std::fs::remove_file(&path);
    let again = s.seen();
    let moved = check(&again, LEVEL, view, "the link reloaded");
    assert!(!same(&moved, &check(&seen, LEVEL, view, "as linked before")), "the linked box moved");
}

fn builds(draw: impl FnOnce() -> Drawing) -> (Drawing, usize) {
    BUILDS.with(|n| n.set(0));
    let drawing = render::without_plan_twin(draw);
    (drawing, BUILDS.with(std::cell::Cell::get))
}

#[test]
fn redraw_pan_and_edit_build_only_missing_default_shapes() {
    let mut s = grid(30);
    let first = at(8000.0, 8000.0);
    let (before, cold) = builds(|| render::draw_near(&s.model, LEVEL, first));
    assert!(cold > 0 && cold < 900);
    let (warm, again) = builds(|| render::draw_near(&s.model, LEVEL, first));
    assert_eq!(again, 0);
    assert!(same(&before, &warm));
    let view = at(13_000.0, 8000.0);
    let (panned, pan) = builds(|| render::draw_near(&s.model, LEVEL, view));
    let new = |id: &Option<u64>| id.is_some() && !before.owners.contains(id);
    assert_eq!(pan, panned.owners.iter().filter(|id| new(id)).collect::<std::collections::BTreeSet<_>>().len());
    assert!(pan > 0 && pan < cold);

    let one = panned.owners.iter().flatten().copied().find(|&id| matches!(s.model.elements.get(id), Some(Element::Component(_)))).unwrap();
    let (_, kept) = render::draw_near_kept(&s.model, LEVEL, view, false, None);
    // The edit's answer says how high it is, of the shape the plan then draws: one build for both.
    let (edited, n) = builds(|| {
        run(&mut s, "modify", json!({"id": one, "params": {"Height": 1550}}));
        render::draw_near_kept(&s.model, LEVEL, view, false, Some(kept)).0
    });
    assert_eq!(n, 1);
    assert!(same(&edited, &check(&s.model, LEVEL, view, "retained edit")));
}

#[test]
fn windowed_and_full_rasters_and_picks_agree_on_screen() {
    let s = grid(14);
    for angle in [0.0, 35.0, 122.0] {
        let view = View { angle, scale: 0.4, width: 360, height: 240, ..at(6000.0, 6000.0) };
        let near = render::draw_near(&s.model, LEVEL, view);
        let full = render::draw(&s.model, LEVEL, view);
        assert!(near.owners.len() < full.owners.len());
        assert_eq!(render::png(&near).unwrap(), render::png(&full).unwrap());
        for y in (0..240).step_by(9) {
            for x in (0..360).step_by(9) {
                let p = (x as f32, y as f32);
                assert_eq!(near.pick(p, 2.0), full.pick(p, 2.0));
            }
        }
        let exported = render::draw_at(&s.model, LEVEL, view, 1.0);
        assert_eq!(full.owners, exported.owners);
    }
}

#[test]
fn plan_ranges_skip_builds_for_culled_forms_and_keep_over_cut_geometry() {
    let mut s = boxes();
    let upper = id_of(&run(&mut s, "level", json!({"elevation": 4000})));
    run(&mut s, "modify", json!({"id": upper, "view_range": {"depth": -1500, "bottom": 0, "cut": 1200, "top": 2400}}));
    let shown = id_of(&run(&mut s, "component", json!({"family": "Box", "at": [0, 0], "offset": 2800})));
    let above = id_of(&run(
        &mut s,
        "component",
        json!({"family": "Box", "at": [2500, 0], "level": upper, "offset": 1500,
        "params": {"Height": 500}}),
    ));
    let below = id_of(&run(&mut s, "component", json!({"family": "Box", "at": [5000, 0], "params": {"Height": 300}})));
    let far = id_of(&run(&mut s, "component", json!({"family": "Box", "at": [75_000, 0], "level": upper, "params": {"Height": 450}})));
    let view = at(2000.0, 0.0);
    assert_eq!(builds(|| render::draw_ceiling_near(&s.model, upper, view)).1, 0);
    let (d, n) = builds(|| render::draw_near(&s.model, upper, view));
    assert_eq!(n, 2);
    assert!(d.owners.contains(&Some(shown)));
    assert!(d.owners.contains(&Some(above)));
    assert!(!d.owners.contains(&Some(below)));
    assert!(!d.owners.contains(&Some(far)));
}

#[test]
fn a_family_plan_shares_builds_and_skips_offscreen_forms_in_both_passes() {
    let mut s = boxes();
    let one = id_of(&run(&mut s, "component", json!({"family": "Box", "at": [0, 0]})));
    let far = id_of(&run(&mut s, "component", json!({"family": "Box", "at": [100_000, 0], "params": {"Height": 500}})));
    let (d, n) = builds(|| render::family_plan(&s.model, LEVEL, at(0.0, 0.0), None).0);
    assert_eq!(n, 1);
    assert!(d.owners.contains(&Some(one)));
    assert!(!d.owners.contains(&Some(far)));
}

#[test]
fn parallel_and_serial_builds_draw_the_same_plan() {
    let mut s = grid(8);
    // A bad form builds no pieces in either path.
    let id = s.model.elements.iter().find(|(_, e)| matches!(e, Element::Component(_))).map(|(id, _)| *id).unwrap();
    if let Some(Element::Component(c)) = s.model_mut().elements.get_mut(id) {
        c.params.insert("Height".into(), json!(-10));
    }
    let mut serial_model = (*s.model).clone();
    serial_model.derived = Default::default();
    let view = at(5000.0, 5000.0);
    SERIAL.set(true);
    let (serial, one) = builds(|| render::draw_near(&serial_model, LEVEL, view));
    SERIAL.set(false);
    let (parallel, many) = builds(|| render::draw_near(&s.model, LEVEL, view));
    assert_eq!(one, many);
    assert!(many > 1);
    assert!(same(&serial, &parallel));
    assert!(!parallel.owners.contains(&Some(id)));
}

#[test]
fn dragged_instance_parameters_release_keys_when_the_last_copy_changes() {
    let mut s = boxes();
    let a = id_of(&run(&mut s, "component", json!({"family": "Box", "at": [0, 0]})));
    run(&mut s, "component", json!({"family": "Box", "at": [2000, 0]}));
    let view = at(0.0, 0.0);
    check(&s.model, LEVEL, view, "same key");
    assert_eq!(index::stats(&s.model).1, 1);
    for height in 601..641 {
        // One build for the edit's answer and the plan.
        let (_, n) = builds(|| {
            run(&mut s, "modify", json!({"id": a, "params": {"Height": height}}));
            render::draw_near(&s.model, LEVEL, view)
        });
        assert_eq!(n, 1);
        assert_eq!(index::stats(&s.model).1, 2);
    }
    if let Some(Element::Component(c)) = s.model_mut().elements.get_mut(a) {
        c.params.clear();
    }
    check(&s.model, LEVEL, view, "restored key");
    assert_eq!(index::stats(&s.model).1, 1);
}

#[test]
fn two_threads_build_a_generation_index_once() {
    let s = grid(40);
    let barrier = std::sync::Barrier::new(2);
    std::thread::scope(|threads| {
        for x in [6000.0, 8000.0] {
            let model = &s.model;
            let barrier = &barrier;
            threads.spawn(move || {
                barrier.wait();
                let (d, _) = builds(|| render::draw_near(model, LEVEL, at(x, 5000.0)));
                assert!(!d.prims.is_empty());
            });
        }
    });
    assert_eq!(index::stats(&s.model), (1600, 1600));
    index::check_fresh(&s.model);
}

#[test]
fn a_small_shape_budget_changes_build_counts_without_changing_the_plan() {
    let s = grid(6);
    let view = at(5000.0, 5000.0);
    let (fresh, n) = builds(|| render::draw_near(&s.model, LEVEL, view));
    assert!(n > 0);
    assert_eq!(builds(|| render::draw_near(&s.model, LEVEL, view)).1, 0);
    let mut m = (*s.model).clone();
    m.derived = Default::default();
    crate::component_geometry::shape::with_budget(1, || {
        for _ in 0..2 {
            let (d, built) = builds(|| render::draw_near(&m, LEVEL, view));
            assert_eq!(built, n);
            assert!(same(&fresh, &d));
        }
    });
}

#[test]
fn symbols_remain_eligible_when_their_forms_cannot_meet_the_window() {
    let mut s = boxes();
    run(
        &mut s,
        "family",
        json!({
            "name": "Marked", "types": {"A": {}},
            "forms": [{"profile": [[60000,0],[60600,0],[60600,400],[60000,400]], "to": 500}],
            "symbols": [{"line": [[0,0],[400,400]]}]
        }),
    );
    let id = id_of(&run(&mut s, "component", json!({"family": "Marked", "at": [0,0], "offset": 9000})));
    let view = at(0.0, 0.0);
    let (d, n) = builds(|| render::draw_near(&s.model, LEVEL, view));
    assert_eq!(n, 0);
    assert!(d.owners.contains(&Some(id)));

    // Below the bottom, the form also lightens its symbols even if it stands far beyond the window.
    run(&mut s, "modify", json!({"id": LEVEL, "view_range": {"depth": -1500}}));
    run(&mut s, "modify", json!({"id": id, "offset": -1000}));
    let near = render::draw_near(&s.model, LEVEL, view);
    let whole = render::draw(&s.model, LEVEL, view);
    assert_eq!(render::png(&near).unwrap(), render::png(&whole).unwrap());
}

fn at_hosted_component(m: &Model, id: u64, offset: crate::geom::P2) -> bool {
    let Some(Element::Component(c)) = m.elements.get(id) else { panic!("component") };
    let p = c.at + offset;
    let query = index::Query {
        window: Some([p.0 - 5.0, p.1 - 5.0, p.0 + 5.0, p.1 + 5.0]),
        heights: Some([-2000.0, 2000.0]),
        level: Some(c.level),
        cut: None,
    };
    let found = index::candidates(m, query);
    assert_eq!(found, index::scan(m, query));
    index::check_fresh(m);
    found.contains_key(&id)
}

#[test]
fn a_host_removed_and_restored_under_a_different_id_refreshes_all_its_dependents() {
    use crate::geom::P2;
    let mut s = boxes();
    let wall = id_of(&run(&mut s, "wall", json!({"points":[[0,0],[8000,0]]})));
    let place = |s: &mut Session, x| {
        id_of(&run(
            s,
            "component",
            json!({"family":"Box","at":[x,0,500],
        "host":{"face":{"element":wall,"face":"exterior"}}}),
        ))
    };
    let a = place(&mut s, 2000);
    let b = place(&mut s, 5000);
    let original = P2(-300.0, 200.0);
    let upright = P2(300.0, 200.0);
    let turned = P2(-300.0, -200.0);
    assert!(at_hosted_component(&s.model, a, original));
    assert!(at_hosted_component(&s.model, b, original));
    let m = s.model_mut();
    let guid = m.guid(wall);
    let Some(Element::Wall(mut moved)) = m.elements.remove(wall) else { panic!("wall") };
    assert!(at_hosted_component(m, a, upright));
    assert!(!at_hosted_component(m, b, original));
    moved.end = moved.start + P2(0.0, 8000.0);
    m.elements.insert_as(wall + 10000, guid, Element::Wall(moved)).unwrap();
    assert!(at_hosted_component(m, a, turned));
    assert!(!at_hosted_component(m, b, upright));
}

#[test]
fn a_reference_plane_tilt_repositions_its_unchanged_component() {
    use crate::geom::P2;
    let mut s = boxes();
    let plane = id_of(&run(&mut s, "reference_plane", json!({"name":"Shelf","start":[0,0,0],"end":[10000,0,0],"up":[0,1,0]})));
    let owner = id_of(&run(&mut s, "component", json!({"family":"Box","at":[2000,1000],"host":{"plane":"Shelf"}})));
    let (level, tilted) = (P2(300.0, 380.0), P2(300.0, -200.0));
    assert!(at_hosted_component(&s.model, owner, level));
    assert!(!at_hosted_component(&s.model, owner, tilted));
    let Some(Element::RefPlane(p)) = s.model_mut().elements.get_mut(plane) else { panic!("reference plane") };
    p.up = [0.0, 0.8, 0.6];
    assert!(at_hosted_component(&s.model, owner, tilted));
    assert!(!at_hosted_component(&s.model, owner, level));
}

#[test]
fn a_joined_roofs_level_edit_refreshes_its_hosted_component_in_the_plan_index() {
    let mut s = boxes();
    let lower = id_of(&run(&mut s, "level", json!({"name": "Roof base", "elevation": -1000})));
    let flat = id_of(&run(
        &mut s,
        "roof",
        json!({"level": lower, "slope": 0,
        "boundary": [[-1000, -1000], [6000, -1000], [6000, 5000], [-1000, 5000]]}),
    ));
    let pitched = id_of(&run(
        &mut s,
        "roof",
        json!({"level": LEVEL, "slope": 30,
        "boundary": [[0, 0], [5000, 0], [5000, 4000], [0, 4000]]}),
    ));
    run(&mut s, "modify", json!({"id": pitched, "join": flat}));
    let component = id_of(&run(
        &mut s,
        "component",
        json!({"family": "Box", "level": LEVEL, "at": [2500, 800],
        "host": {"face": {"element": pitched, "face": "top"}}}),
    ));
    let query = index::Query { window: None, heights: Some([f64::NEG_INFINITY, f64::INFINITY]), level: None, cut: None };
    let before = index::candidates(&s.model, query);
    assert!(!before[&component].placement.upright);

    // The flat roof now trims away every slope of the pitched roof. With no remaining face,
    // the component uses its upright placement.
    let old = s.model.clone();
    run(&mut s, "modify", json!({"id": lower, "elevation": 5000}));
    for id in [flat, pitched, component] {
        assert_eq!(s.model.elements.revision(id), old.elements.revision(id));
    }
    let fresh = index::scan(&s.model, query);
    assert!(fresh[&component].placement.upright);
    assert_eq!(index::candidates(&s.model, query), fresh);
    index::check_fresh(&s.model);
}

#[test]
fn updating_a_crowded_cell_removes_one_membership_per_component() {
    let mut s = grid(32);
    let at = crate::geom::P2(1000.0, 1000.0);
    for (_, e) in s.model_mut().elements.iter_mut() {
        if let Element::Component(c) = e {
            c.at = at;
        }
    }
    let query = index::Query { window: Some([0.0, 0.0, 3000.0, 3000.0]), heights: Some([-1000.0, 2000.0]), level: None, cut: None };
    assert_eq!(index::candidates(&s.model, query).len(), 1024);
    index::REMOVALS.set(0);
    for (_, e) in s.model_mut().elements.iter_mut() {
        if let Element::Component(c) = e {
            c.at = c.at + crate::geom::P2(50.0, 100.0);
        }
    }
    assert_eq!(index::candidates(&s.model, query).len(), 1024);
    assert_eq!(index::REMOVALS.get(), 1024);
    index::check_fresh(&s.model);
}

#[test]
fn a_line_only_component_uses_its_placed_bounds_and_the_plan_visibility() {
    use crate::geom::P2;

    let mut s = Session::new();
    let upper = id_of(&run(&mut s, "level", json!({"name": "Upper", "elevation": 4500})));
    run(
        &mut s,
        "family",
        json!({"name": "Rail", "category": "generic", "types": {"A": {}},
        "model_lines": [
            {"start": [-700, 0, -4200], "end": [-300, 0, -4200],
             "host": {"plane": crate::family::CENTER_FRONT_BACK.to_string()}, "visibility": {"fine": false}},
            {"start": [-700, 0, -4100], "end": [-300, 0, -4100],
             "host": {"plane": crate::family::CENTER_FRONT_BACK.to_string()}, "visibility": {"plan": false}}
        ]}),
    );
    let id = id_of(&run(&mut s, "component", json!({"family": "Rail", "level": upper, "at": [50000, 0], "angle": 90})));
    let point = P2(50000.0, -500.0);
    let view = View { scale: 0.8, cx: point.0, cy: point.1, ..at(0.0, 0.0) };
    let pick = |d: Drawing| d.pick(view.px(point), 1.0);

    run(&mut s, "detail", json!({"view": LEVEL, "detail": "medium"}));
    assert_eq!(pick(check(&s.model, LEVEL, view, "line-only family")), Some(id));
    assert_eq!(pick(render::draw(&s.model, LEVEL, view)), Some(id));
    assert!(render::plan_shows(&s.model, LEVEL).contains(&P2(50000.0, -700.0)));
    assert_ne!(pick(render::draw_near(&s.model, upper, view)), Some(id));
    assert_ne!(pick(render::draw_ceiling(&s.model, LEVEL, view)), Some(id));

    let query =
        index::Query { window: Some([49990.0, -550.0, 50010.0, -450.0]), heights: Some([0.0, 2000.0]), level: None, cut: Some(1200.0) };
    let found = index::candidates(&s.model, query);
    assert!(found.get(&id).is_some_and(|p| p.model_lines && !p.forms));
    let remote = index::Query { window: Some([-10.0, -550.0, 10.0, -450.0]), ..query };
    assert!(!index::candidates(&s.model, remote).contains_key(&id));

    run(&mut s, "detail", json!({"view": LEVEL, "detail": "fine"}));
    assert_ne!(pick(render::draw_near(&s.model, LEVEL, view)), Some(id));
}

#[test]
fn a_visible_model_line_keeps_its_underlay_style_when_the_forms_are_outside_the_window() {
    use crate::geom::P2;

    let mut s = Session::new();
    run(
        &mut s,
        "family",
        json!({"name": "Rail", "category": "generic", "types": {"A": {}},
        "forms": [{"profile": [[0, 0], [300, 0], [300, 100], [0, 100]], "to": 500}],
        "model_lines": [{"start": [50000, 0, 1200], "end": [50500, 0, 1200],
                         "host": {"plane": crate::family::CENTER_FRONT_BACK.to_string()}}]}),
    );
    let id = id_of(&run(&mut s, "component", json!({"family": "Rail", "at": [0, 0], "offset": -1000})));
    run(&mut s, "modify", json!({"id": LEVEL, "view_range": {"depth": -1500}}));
    let point = P2(50250.0, 0.0);
    let view = at(point.0, point.1);
    let near = render::draw_near(&s.model, LEVEL, view);
    let full = render::draw(&s.model, LEVEL, view);
    assert_eq!(near.pick(view.px(point), 1.0), Some(id));
    assert_eq!(render::png(&near).unwrap(), render::png(&full).unwrap());
}

#[test]
fn two_targets_of_one_cutter_keep_their_own_cut_as_the_tool_moves() {
    use crate::geom::P2;

    let mut s = Session::new();
    run(
        &mut s,
        "family",
        json!({"name": "Panel", "category": "generic", "types": {"A": {}},
        "forms": [{"profile": [[0, -700], [3000, -700], [3000, 700], [0, 700]], "from": 100, "to": 500}]}),
    );
    run(
        &mut s,
        "family",
        json!({"name": "Tool", "category": "generic", "types": {"A": {}},
        "options": {"cut_with_voids_when_loaded": true},
        "forms": [{"void": true, "profile": [[-200, -200], [200, -200], [200, 200], [-200, 200]], "from": 0, "to": 600}]}),
    );
    let first = id_of(&run(&mut s, "component", json!({"family": "Panel", "at": [0, 0]})));
    let second = id_of(&run(&mut s, "component", json!({"family": "Panel", "at": [600, 0]})));
    let cutter = id_of(&run(&mut s, "component", json!({"family": "Tool", "at": [1300, 0]})));
    for target in [first, second] {
        run(&mut s, "cut_geometry", json!({"target": target, "cutter": cutter}));
    }
    let view = View { scale: 0.2, ..at(1800.0, 0.0) };
    let owners = |d: &Drawing, x: f64| {
        let hits = d.pick_all(view.px(P2(x, 0.0)), 1.0);
        [first, second].map(|id| hits.contains(&id))
    };
    let (before, kept) = render::draw_near_kept(&s.model, LEVEL, view, false, None);
    assert_eq!(owners(&before, 1100.0), [true, true]);
    assert_eq!(owners(&before, 1700.0), [false, false]);
    let previous = s.model.clone();
    run(&mut s, "move", json!({"ids": [cutter], "by": [800, 0]}));
    let (after, _) = render::draw_near_kept(&s.model, LEVEL, view, false, Some(kept));
    assert_eq!(owners(&after, 1100.0), [false, false]);
    assert_eq!(owners(&after, 1900.0), [true, true]);
    assert_eq!(owners(&render::draw_near(&previous, LEVEL, view), 1100.0), [true, true]);
}

fn facade(side: usize) -> Session {
    let line = |a: Value, b: Value| json!({"start": a, "end": b});
    let knob = vec![
        line(json!(["W / 2 - R", 0]), json!(["W / 2 - R / 2", 0])),
        line(json!(["W / 2 - R / 2", 0]), json!(["W / 2 - R / 2", 80])),
        line(json!(["W / 2 - R / 2", 80]), json!(["W / 2 - R", 80])),
        line(json!(["W / 2 - R", 80]), json!(["W / 2 - R", 0])),
        json!({"start": ["W / 2", 0], "end": ["W / 2", 100], "axis": true}),
    ];
    let mut s = Session::new();
    run(
        &mut s,
        "family",
        json!({"name": "Panel", "category": "generic",
        "parameters": [{"name": "W", "value": 1200, "instance": true}, {"name": "R", "value": 120, "instance": true}],
        "types": {"T": {}}, "forms": [
            {"profile": [[0, 0], ["W", 0], ["W", 150], [200, 150], [200, 350], [0, 350]], "to": 300},
            {"sketch": knob, "host": crate::family::Plane::Xz.host(), "from": 0, "to": 360},
            {"circle": {"centre": [75,75], "radius": "R / 3"}, "from": -10, "to": 310, "void": true}
        ]}),
    );
    let first = id_of(&run(&mut s, "component", json!({"family": "Panel", "at": [0, 0]})));
    let m = s.model_mut();
    let Some(Element::Component(one)) = m.elements.remove(first) else { panic!("panel") };
    for k in 0..side * side {
        let mut c = one.clone();
        c.params.insert("W".into(), json!(1000.0 + k as f64 / 80.0));
        c.params.insert("R".into(), json!(100 + (k % 11) * 4));
        c.at = crate::geom::P2((k % side) as f64 * 1500.0, (k / side) as f64 * 1500.0);
        m.insert(Element::Component(c));
    }
    s
}

#[test]
fn a_void_cut_panel_and_its_revolve_fit_the_conservative_envelope() {
    let s = facade(2);
    for (_, e) in s.model.elements.iter() {
        let Element::Component(c) = e else { continue };
        let f = &s.model.families[&c.family];
        let values = f.values(&c.type_name, &c.params).unwrap();
        let [lo, hi] = f.conservative_bounds(&values).unwrap();
        let pieces = s.model.component_local_pieces(c);
        assert!(!pieces.is_empty());
        for v in pieces.iter().flat_map(|p| p.tris.iter().flatten()) {
            assert!((0..3).all(|i| (lo[i]..=hi[i]).contains(&v[i])), "{v:?} outside {lo:?}..{hi:?}");
        }
    }
}

#[test]
#[ignore = "manual timing on a release build"]
fn zoomed_plan_bench() {
    let side = std::env::var("PLAN_BENCH_SIDE").ok().and_then(|n| n.parse::<usize>().ok()).filter(|n| *n > 0).unwrap_or(100);
    let mut s = facade(side);
    let view = at(20_000.0, 20_000.0);
    let measure = |label, s: &Session, view| {
        let start = std::time::Instant::now();
        let (drawing, built) = builds(|| render::draw_near(&s.model, LEVEL, view));
        eprintln!("{label}: {:?}, {built} builds, {} primitives", start.elapsed(), drawing.prims.len());
        drawing
    };
    let cold = measure("first zoomed draw", &s, view);
    measure("redraw", &s, view);
    measure("pan", &s, at(view.cx + 5000.0, view.cy));
    if let Some(id) = cold.owners.into_iter().flatten().find(|id| matches!(s.model.elements.get(*id), Some(Element::Component(_)))) {
        run(&mut s, "modify", json!({"id": id, "params": {"W": 1340}}));
        measure("edit", &s, view);
    }
    let fit = View { scale: 0.4 / side as f64, ..at(side as f64 * 1000.0, side as f64 * 1000.0) };
    measure("fit", &s, fit);
    measure("fit again", &s, fit);
}
