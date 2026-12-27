//! Stormwater on the site driven through commands: where water runs (`flow`), what drains where (`catchments`) and what
//! is wrong with it (`drainage_check`) ([the site](../../../docs/areas/site.md#stormwater)).

use serde_json::{Value, json};

use crate::engine::Session;
use crate::geom::P2;
use crate::model::Id;

fn run(s: &mut Session, id: &str, p: Value) -> Value {
    s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"))
}

fn num(v: &Value) -> f64 {
    v.as_f64().unwrap_or(f64::NAN)
}

fn id(v: &Value) -> u64 {
    v["id"].as_u64().unwrap_or_default()
}

fn list(v: &Value) -> &[Value] {
    v.as_array().map_or(&[], Vec::as_slice)
}

fn near(a: f64, b: f64, by: f64) -> bool {
    (a - b).abs() <= by
}

/// A 10 m square at the origin.
fn plot() -> Value {
    json!([[0, 0], [10000, 0], [10000, 10000], [0, 10000]])
}

/// Ground over the plot through `points`.
fn ground(s: &mut Session, points: Value) -> u64 {
    id(&run(s, "toposolid", json!({"boundary": plot(), "points": points})))
}

/// Ground rising to the east, 0.2 mm a mm, and a little to the north: its top is `0.2 x + 0.05 y`.
fn tilted(s: &mut Session) -> u64 {
    ground(s, json!([[0, 0, 0], [0, 10000, 500], [10000, 0, 2000], [10000, 10000, 2500]]))
}

/// A bowl: the plot's corners 1 m up, its middle at 0.
fn bowl(s: &mut Session) -> u64 {
    ground(s, json!([[0, 0, 1000], [10000, 0, 1000], [10000, 10000, 1000], [0, 10000, 1000], [5000, 5000, 0]]))
}

/// A valley down the middle, falling south: both halves fall to x = 5 m, which falls from 500 at the north to 0.
fn valley(s: &mut Session) -> u64 {
    ground(s, json!([[0, 0, 1000], [5000, 0, 0], [10000, 0, 1000], [0, 10000, 1500], [5000, 10000, 500], [10000, 10000, 1500]]))
}

/// A ridge at x = 4 m, the ground falling from it to both sides.
fn ridge(s: &mut Session) -> u64 {
    ground(s, json!([[0, 0, 0], [4000, 0, 1000], [10000, 0, 0], [0, 10000, 0], [4000, 10000, 1000], [10000, 10000, 0]]))
}

#[test]
fn water_on_a_tilted_plane_flows_downhill() {
    let mut s = Session::new();
    tilted(&mut s);
    let before = run(&mut s, "elements", json!({}));
    let r = run(&mut s, "flow", json!({"spacing": 2000}));
    assert_eq!(run(&mut s, "elements", json!({})), before, "it changes nothing");
    let paths = list(&r["paths"]);
    assert_eq!(paths.len(), 25, "a seed in each 2 m square: {r}");
    for (path, end) in paths.iter().zip(list(&r["path_ends"])) {
        let points = list(path);
        assert!(points.len() >= 2, "{path}");
        // Down all the way, to the west and the south, off the rim.
        for w in points.windows(2) {
            assert!(num(&w[1][2]) <= num(&w[0][2]) + 0.01, "it never climbs: {path}");
            assert!(num(&w[1][0]) <= num(&w[0][0]) + 0.01 && num(&w[1][1]) <= num(&w[0][1]) + 0.01, "{path}");
        }
        assert_eq!(end, "edge");
        let last = &points[points.len() - 1];
        assert!(near(num(&last[0]), 0.0, 0.05) || near(num(&last[1]), 0.0, 0.05), "it leaves over the west or the south edge: {last}");
    }
    // Straight down the slope: 4 across for 1 along, as the ground falls.
    let first = list(&paths[12]);
    let (dx, dy) = (num(&first[1][0]) - num(&first[0][0]), num(&first[1][1]) - num(&first[0][1]));
    assert!(near(dx / dy, 4.0, 1e-6), "{dx} {dy}");
    assert!(list(&r["sinks"]).is_empty() && list(&r["valleys"]).is_empty() && list(&r["ridges"]).is_empty(), "{r}");
    // One outfall: the west and south edges are one run of the rim, lowest at the origin.
    let outfalls = list(&r["outfalls"]);
    assert_eq!(outfalls.len(), 1, "{r}");
    assert_eq!((outfalls[0]["kind"].as_str(), &outfalls[0]["at"], num(&outfalls[0]["z"])), (Some("edge"), &json!([0.0, 0.0]), 0.0));
    // A view gives the spacing where none is said: 10 mm on its paper.
    let level = s.model.levels()[0].0;
    let at_100 = run(&mut s, "flow", json!({"view": level}));
    assert_eq!(num(&at_100["spacing"]), 10.0 * crate::graphics::scale_of(&s.model, level));
    // What isn't ground is refused, and so is no ground at all.
    let wall = run(&mut s, "wall", json!({"points": [[20000, 0], [24000, 0]]}))["ids"][0].as_u64().unwrap();
    let e = s.execute("flow", &json!({"ids": [wall]})).unwrap_err();
    assert!(e.contains("is a wall"), "{e}");
    let e = Session::new().execute("flow", &json!({})).unwrap_err();
    assert!(e.contains("no ground"), "{e}");
}

#[test]
fn a_bowl_has_one_sink_at_its_bottom() {
    let mut s = Session::new();
    bowl(&mut s);
    let r = run(&mut s, "flow", json!({"spacing": 1000}));
    let sinks = list(&r["sinks"]);
    assert_eq!(sinks.len(), 1, "{r}");
    assert_eq!((&sinks[0]["at"], num(&sinks[0]["z"])), (&json!([5000.0, 5000.0]), 0.0));
    // It fills to its rim, 1 m up, before it spills: the whole plot under water.
    assert!(near(num(&sinks[0]["area_m2"]), 100.0, 1e-6) && near(num(&sinks[0]["depth"]), 1000.0, 1e-6), "{}", sinks[0]);
    assert!(near(num(&sinks[0]["catchment_m2"]), 100.0, 1e-6));
    assert!(list(&r["path_ends"]).iter().all(|e| e == "sink"), "{}", r["path_ends"]);
    assert!(
        list(&r["paths"]).iter().all(|p| list(p).last().is_some_and(|q| near(num(&q[0]), 5000.0, 0.05) && near(num(&q[1]), 5000.0, 0.05)))
    );
    // Its four folds are valleys: each of its faces falls to them.
    assert_eq!(list(&r["valleys"]).len(), 4, "{}", r["valleys"]);
    assert!(list(&r["outfalls"]).is_empty());
    // A level ground is one sink too: nothing runs anywhere.
    let mut s = Session::new();
    run(&mut s, "toposolid", json!({"boundary": plot()}));
    let r = run(&mut s, "flow", json!({}));
    assert_eq!(list(&r["sinks"]).len(), 1, "{r}");
    assert!(near(num(&r["sinks"][0]["catchment_m2"]), 100.0, 1e-6));
}

#[test]
fn a_v_valley_is_found_as_a_valley_edge() {
    let mut s = Session::new();
    valley(&mut s);
    let r = run(&mut s, "flow", json!({"spacing": 2000}));
    // The valley, whole or in the pieces the triangles cut it in: along x = 5 m, from the south edge to the north.
    let valleys = list(&r["valleys"]);
    assert!(!valleys.is_empty());
    let mut length = 0.0;
    for v in valleys {
        assert!(near(num(&v[0][0]), 5000.0, 0.01) && near(num(&v[1][0]), 5000.0, 0.01), "{v}");
        length += (num(&v[0][1]) - num(&v[1][1])).abs();
    }
    assert!(near(length, 10000.0, 0.1), "{length}");
    assert!(list(&r["ridges"]).is_empty());
    // Every path comes to it, runs down it and leaves at its foot.
    for path in list(&r["paths"]) {
        let points = list(path);
        let last = &points[points.len() - 1];
        assert!(near(num(&last[0]), 5000.0, 0.05) && near(num(&last[1]), 0.0, 0.05) && near(num(&last[2]), 0.0, 0.05), "{path}");
        // (But for a seed on the valley itself, and one whose way down meets it at its very foot.)
        let straight = near(num(&points[0][0]), 5000.0, 0.01) || num(&points[0][1]) < 2000.0;
        assert!(points.len() >= 3 || straight, "down the slope, then down the valley: {path}");
    }
    assert!(list(&r["path_ends"]).iter().all(|e| e == "edge"));
    let outfalls = list(&r["outfalls"]);
    assert_eq!(outfalls.len(), 1, "{r}");
    assert_eq!(&outfalls[0]["at"], &json!([5000.0, 0.0]));
    // A ridge is found the same way: both sides fall from it.
    let mut s = Session::new();
    ridge(&mut s);
    let r = run(&mut s, "flow", json!({}));
    let ridges = list(&r["ridges"]);
    assert!(!ridges.is_empty() && ridges.iter().all(|v| near(num(&v[0][0]), 4000.0, 0.01) && near(num(&v[1][0]), 4000.0, 0.01)), "{r}");
    assert!(list(&r["valleys"]).is_empty());
}

#[test]
fn a_drain_ends_the_paths_that_reach_it() {
    let mut s = Session::new();
    bowl(&mut s);
    let drain = id(&run(&mut s, "component", json!({"family": "Floor Drain", "at": [5000, 5000]})));
    let r = run(&mut s, "flow", json!({"spacing": 1000}));
    assert_eq!(r["drains"], json!([drain]));
    assert!(list(&r["sinks"]).is_empty(), "the drain takes it: {r}");
    assert!(list(&r["path_ends"]).iter().all(|e| e == "drain"), "{}", r["path_ends"]);
    let outfalls = list(&r["outfalls"]);
    assert_eq!(outfalls.len(), 1);
    assert_eq!(
        (outfalls[0]["kind"].as_str(), outfalls[0]["id"].as_u64(), &outfalls[0]["at"]),
        (Some("drain"), Some(drain), &json!([5000.0, 5000.0]))
    );
    // A drain on a slope takes what passes over it, and a wider reach takes more; one a storey up takes nothing.
    let mut s = Session::new();
    tilted(&mut s);
    // On the way down from the seeds at (3250, 5250) and, 2 m east and half a metre north, (5250, 5750).
    let drain = id(&run(&mut s, "component", json!({"family": "Floor Drain", "at": [3250, 5250], "offset": 912.5})));
    let narrow = run(&mut s, "flow", json!({"spacing": 500}));
    let taken = |r: &Value| list(&r["path_ends"]).iter().filter(|e| *e == "drain").count();
    assert_eq!(narrow["drains"], json!([drain]));
    assert!(taken(&narrow) >= 2, "{}", narrow["path_ends"]);
    let wide = run(&mut s, "flow", json!({"spacing": 500, "drain_radius": 1000}));
    assert!(taken(&wide) > taken(&narrow), "{} {}", taken(&wide), taken(&narrow));
    run(&mut s, "modify", json!({"id": drain, "offset": 3000}));
    let none = run(&mut s, "flow", json!({"spacing": 500}));
    assert_eq!((taken(&none), &none["drains"]), (0, &json!([])));
}

#[test]
fn a_step_up_turns_water_along_its_foot() {
    let mut s = Session::new();
    let host = tilted(&mut s);
    // A block standing 200 mm proud of the ground, in the water's way.
    let block = json!([[2000, 3000], [4000, 3000], [4000, 7000], [2000, 7000]]);
    run(&mut s, "subdivide", json!({"id": host, "boundary": block, "offset": 200}));
    let r = run(&mut s, "flow", json!({"spacing": 2000}));
    // From (7000, 5000) the water runs west-south-west to the block's east face, south along its foot to its corner,
    // and on down the slope.
    let path = list(&r["paths"])
        .iter()
        .find(|p| near(num(&p[0][0]), 7000.0, 0.01) && near(num(&p[0][1]), 5000.0, 0.01))
        .unwrap_or_else(|| panic!("{r}"));
    let points: Vec<P2> = list(path).iter().map(|q| P2(num(&q[0]), num(&q[1]))).collect();
    assert!(points.iter().any(|q| near(q.0, 4000.0, 0.05) && q.1 > 3000.0 && q.1 < 7000.0), "it comes to the east face: {path}");
    assert!(points.iter().any(|q| q.dist(P2(4000.0, 3000.0)) < 0.05), "and rounds the corner: {path}");
    assert!(points.iter().all(|q| !(q.0 > 2000.5 && q.0 < 3999.5 && q.1 > 3000.5 && q.1 < 6999.5)), "never over the block: {path}");
    // The foot of the step is a valley: water gathers along it.
    assert!(list(&r["valleys"]).iter().any(|v| near(num(&v[0][0]), 4000.0, 0.01) && near(num(&v[1][0]), 4000.0, 0.01)), "{}", r["valleys"]);
    // Rain on the block itself runs off its low edges onto the ground.
    let on = list(&r["paths"])
        .iter()
        .find(|p| near(num(&p[0][0]), 3000.0, 0.01) && near(num(&p[0][1]), 5000.0, 0.01))
        .unwrap_or_else(|| panic!("{r}"));
    assert_eq!(r["path_ends"][list(&r["paths"]).iter().position(|p| p == on).unwrap()], "edge");
}

#[test]
fn two_halves_of_a_ridge_split_into_two_catchments_of_exact_area() {
    let mut s = Session::new();
    ridge(&mut s);
    let r = run(&mut s, "catchments", json!({"rainfall": 120}));
    let outfalls = list(&r["outfalls"]);
    assert_eq!(outfalls.len(), 2, "{r}");
    let west = outfalls.iter().find(|o| num(&o["at"][0]) < 1.0).unwrap();
    let east = outfalls.iter().find(|o| num(&o["at"][0]) > 9999.0).unwrap();
    assert_eq!((num(&west["area_m2"]), num(&east["area_m2"])), (40.0, 60.0));
    assert!(outfalls.iter().all(|o| o["kind"] == "edge"));
    assert_eq!((num(&r["area_m2"]), r["pieces_unassigned"].as_u64()), (100.0, Some(0)));
}

/// Types whose tops are grass and paving, and the ground of [`tilted`] in grass with a quarter of it paved.
fn lawn_and_paving(s: &mut Session) -> u64 {
    run(
        s,
        "type",
        json!({"category": "toposolid", "name": "Lawn", "layers": [{"function": "structure", "material": "Grass", "thickness": 300}]}),
    );
    run(
        s,
        "type",
        json!({"category": "toposolid", "name": "Paved", "layers": [{"function": "structure", "material": "Paving", "thickness": 300}]}),
    );
    let points = json!([[0, 0, 0], [0, 10000, 500], [10000, 0, 2000], [10000, 10000, 2500]]);
    let host = id(&run(s, "toposolid", json!({"type": "Lawn", "boundary": plot(), "points": points})));
    run(s, "subdivide", json!({"id": host, "boundary": [[2000, 2000], [7000, 2000], [7000, 7000], [2000, 7000]], "type": "Paved"}));
    host
}

#[test]
fn weighted_c_mixes_grass_and_paving_by_area() {
    let mut s = Session::new();
    lawn_and_paving(&mut s);
    // The lawn falls more than 7 %: steep, heavy soil, 0.25 to 0.35. Paving is the code's drives and walks: 0.75 to 0.85.
    let rules = s.model.rules::<crate::site::runoff::RunoffRules>();
    let of = |key: &str| rules.surfaces.iter().find(|x| x.key == key).cloned().unwrap();
    let (lawn, walk) = (of("lawn_heavy_steep"), of("walk"));
    assert_eq!((lawn.low, lawn.high, walk.low, walk.high), (0.25, 0.35, 0.75, 0.85));
    for (pick, grass, paved) in [("high", lawn.high, walk.high), ("low", lawn.low, walk.low), ("mid", 0.30, 0.80)] {
        let r = run(&mut s, "catchments", json!({"rainfall": 120, "coefficient": pick}));
        let outfalls = list(&r["outfalls"]);
        assert_eq!(outfalls.len(), 1, "{r}");
        let c = (75.0 * grass + 25.0 * paved) / 100.0;
        assert!(near(num(&outfalls[0]["c_weighted"]), c, 0.0006), "{pick}: {} is not {c}", outfalls[0]["c_weighted"]);
        // Q = C i A: 120 mm/h on 100 m² is 200 L/min before any soaks in.
        assert!(near(num(&outfalls[0]["flow_l_min"]), c * 200.0, 0.2), "{}", outfalls[0]);
        assert_eq!(num(&outfalls[0]["area_m2"]), 100.0);
    }
    // A material's name in the project's language is read too, and one no word matches is the code's ground.
    assert_eq!(rules.class(crate::language::Language::Portuguese, "Grama alta", &rules.ground), "lawn_heavy");
    assert_eq!(rules.class(crate::language::Language::English, "Polished Concrete", &rules.ground), "concrete");
    assert_eq!(rules.class(crate::language::Language::English, "Zinc", &rules.paving), "walk");
    // The rules are the project's to change, and what can't be rules is refused.
    run(&mut s, "building_code", json!({"discipline": "plumbing", "rules": {"runoff": {"paving_min_slope": 0.02}}}));
    assert_eq!(s.model.rules::<crate::site::runoff::RunoffRules>().paving_min_slope, 0.02);
    let e = s.execute("building_code", &json!({"discipline": "plumbing", "rules": {"runoff": {"ground": "moss"}}})).unwrap_err();
    assert!(e.contains("class some surface has"), "{e}");
}

#[test]
fn the_flow_feeds_storm_size() {
    let mut s = Session::new();
    lawn_and_paving(&mut s);
    // Without a rainfall, the storm code's default holds for a small area like this one.
    let r = run(&mut s, "catchments", json!({}));
    assert_eq!(r["rainfall_from"], "default");
    assert_eq!(num(&r["rainfall"]), s.model.rules::<crate::storm::StormRules>().default_rain);
    let mut hint = r["outfalls"][0]["storm_size_hint"].clone();
    assert_eq!(hint["kind"], "horizontal");
    hint["slope"] = json!(0.01);
    let sized = run(&mut s, "storm_size", hint.clone());
    assert!(num(&sized["inside_mm"]) > 0.0, "the drain that takes it: {sized}");
    assert!(near(num(&sized["flow_lpm"]), num(&hint["flow"]), 0.01), "{sized}");
    // The project's Site and Climate gives the rain where it has one.
    run(&mut s, "site_climate", json!({"rain_intensity": 90, "sources": {"rain_intensity": "a table"}}));
    let r = run(&mut s, "catchments", json!({}));
    assert_eq!((r["rainfall_from"].as_str(), num(&r["rainfall"])), (Some("site"), 90.0));
    // A big ground needs one: the default is for small roofs.
    let mut s = Session::new();
    let side = 40000;
    run(
        &mut s,
        "toposolid",
        json!({"boundary": [[0, 0], [side, 0], [side, side], [0, side]], "points": [[0, 0, 0], [side, 0, 1000], [side, side, 1000], [0, side, 0]]}),
    );
    let e = s.execute("catchments", &json!({})).unwrap_err();
    assert!(e.contains("`rainfall`") && e.contains("is required"), "{e}");
}

#[test]
fn a_bowl_without_a_drain_ponds() {
    let mut s = Session::new();
    let ground = bowl(&mut s);
    let r = run(&mut s, "drainage_check", json!({}));
    let ponding: Vec<&Value> = list(&r["warnings"]).iter().filter(|w| w["kind"] == "ponding").collect();
    assert_eq!(ponding.len(), 1, "{r}");
    assert_eq!((&ponding[0]["at"], &ponding[0]["ids"], num(&ponding[0]["area_m2"])), (&json!([5000.0, 5000.0]), &json!([ground]), 100.0));
    assert!(ponding[0]["message"].as_str().is_some_and(|m| m.contains("100.00 m²") && m.contains("drain")), "{}", ponding[0]);
    // Under the tolerance it is let be; with a drain at its bottom it doesn't pond at all.
    let r = run(&mut s, "drainage_check", json!({"tolerance_m2": 150}));
    assert!(list(&r["warnings"]).iter().all(|w| w["kind"] != "ponding"), "{r}");
    run(&mut s, "component", json!({"family": "Floor Drain", "at": [5000, 5000]}));
    let r = run(&mut s, "drainage_check", json!({}));
    assert_eq!((list(&r["warnings"]).len(), r["sinks"].as_u64()), (0, Some(0)), "{r}");
}

#[test]
fn water_running_at_a_wall_is_reported() {
    let mut s = Session::new();
    tilted(&mut s);
    // Ground falling west with nothing in its way: no warning.
    assert!(list(&run(&mut s, "drainage_check", json!({}))["warnings"]).is_empty());
    // A wall across the fall, standing in the ground.
    let wall = run(&mut s, "wall", json!({"points": [[3000, 2000], [3000, 8000]]}))["ids"][0].as_u64().unwrap();
    let r = run(&mut s, "drainage_check", json!({}));
    let at_wall: Vec<&Value> = list(&r["warnings"]).iter().filter(|w| w["kind"] == "toward_wall").collect();
    assert_eq!(at_wall.len(), 1, "{r}");
    assert_eq!(at_wall[0]["ids"], json!([wall]));
    assert!(at_wall[0]["paths"].as_u64().is_some_and(|n| n >= 2), "{}", at_wall[0]);
    assert!(num(&at_wall[0]["at"][0]) > 3000.0 && num(&at_wall[0]["at"][0]) < 3200.0, "on its uphill face: {}", at_wall[0]);
    // A wall whose foot is over the ground is in no water's way.
    run(&mut s, "modify", json!({"id": wall, "base_offset": 4000, "top_offset": 5000}));
    let r = run(&mut s, "drainage_check", json!({}));
    assert!(list(&r["warnings"]).iter().all(|w| w["kind"] != "toward_wall"), "{r}");
}

#[test]
fn flat_paving_is_reported_below_the_codes_minimum() {
    let mut s = Session::new();
    tilted(&mut s);
    let level = s.model.levels()[0].0;
    // A terrace, open to the sky and dead level, over the ground.
    let terrace = json!([[2000, 2000], [6000, 2000], [6000, 6000], [2000, 6000]]);
    let floor = id(&run(&mut s, "floor", json!({"boundary": terrace, "level": level, "offset": 3000, "exterior": true})));
    let r = run(&mut s, "drainage_check", json!({}));
    let flat: Vec<&Value> = list(&r["warnings"]).iter().filter(|w| w["kind"] == "flat_paving").collect();
    assert_eq!(flat.len(), 1, "{r}");
    assert_eq!(
        (&flat[0]["ids"], num(&flat[0]["area_m2"]), num(&flat[0]["slope"]), num(&flat[0]["min_slope"])),
        (&json!([floor]), 16.0, 0.0, 0.015)
    );
    assert!(flat[0]["message"].as_str().is_some_and(|m| m.contains("1.50 %")), "{}", flat[0]);
    // It covers the ground under it: the rain falls on the terrace, so the ground that drains is the rest.
    let c = run(&mut s, "catchments", json!({"rainfall": 100}));
    assert_eq!(num(&c["area_m2"]), 100.0, "84 m² of ground and 16 m² of terrace: {c}");
    assert!(list(&c["outfalls"]).iter().any(|o| o["kind"] == "sink" && num(&o["area_m2"]) == 16.0), "{c}");
    // Given the fall the code asks, it passes; a floor not marked exterior is no part of the ground at all.
    run(&mut s, "modify", json!({"id": floor, "slope": 1.0, "arrow": [[2000, 4000], [6000, 4000]]}));
    let r = run(&mut s, "drainage_check", json!({}));
    assert!(list(&r["warnings"]).iter().all(|w| w["kind"] != "flat_paving"), "1° is 1.75 %: {r}");
    run(&mut s, "modify", json!({"id": floor, "exterior": false}));
    let c = run(&mut s, "catchments", json!({"rainfall": 100}));
    assert_eq!((num(&c["area_m2"]), list(&c["outfalls"]).len()), (100.0, 1), "{c}");
}

/// The lines a drawing has of element `id` in subcategory `sub`: those of its lettering (`text`), or the others.
fn lines_of(d: &crate::render::Drawing, id: u64, sub: &str, text: bool) -> usize {
    d.prims
        .iter()
        .enumerate()
        .filter(|(i, _)| d.owners.get(*i) == Some(&Some(id as Id)) && d.subs.get(*i).copied().flatten() == Some(sub))
        .filter(|(i, _)| (d.parts.get(*i) == Some(&crate::render::Part::Text)) == text)
        .filter(|(_, p)| matches!(p, crate::render::Prim::Line { .. }))
        .count()
}

fn lines(d: &crate::render::Drawing, id: u64, sub: &str) -> usize {
    lines_of(d, id, sub, false)
}

#[test]
fn flow_subcategories_are_off_until_shown() {
    let mut s = Session::new();
    let ground = bowl(&mut s);
    let level = s.model.levels()[0].0;
    run(&mut s, "modify", json!({"id": level, "view_range": {"cut": 5000, "top": 6000}}));
    let view = crate::render::View { angle: 0.0, scale: 0.05, cx: 5000.0, cy: 5000.0, width: 800, height: 800 };
    let count = |s: &Session| {
        let d = crate::render::draw(&s.model, level, view);
        (lines(&d, ground, "toposolidflow"), lines(&d, ground, "toposolidvalley"), lines(&d, ground, "toposolidsink"))
    };
    assert_eq!(count(&s), (0, 0, 0), "nothing of the flow until the view asks");
    // Arrows: at 1:100 a seed every metre, each a shaft and a head.
    let r = run(&mut s, "graphics", json!({"view": level, "flow": {"arrows": true}}));
    assert_eq!(r["flow"], json!({"arrows": true}));
    assert_eq!(count(&s), (200, 0, 0));
    run(&mut s, "graphics", json!({"view": level, "flow": {"arrows": true, "spacing": 2500}}));
    assert_eq!(count(&s), (32, 0, 0), "16 seeds 2.5 m apart");
    // Valleys and sinks: the bowl's four folds, and at its bottom a circle and a cross.
    run(&mut s, "graphics", json!({"view": level, "flow": {"valleys": true, "sinks": true}}));
    assert_eq!(count(&s), (0, 4, 3));
    let d = crate::render::draw(&s.model, level, view);
    assert!(lines_of(&d, ground, "toposolidsink", true) > 0, "the sink says how much water stands there");
    assert!(d.notes.is_empty(), "{:?}", d.notes);
    // A view hides a subcategory as any other, and undoing takes the setting back.
    run(&mut s, "graphics", json!({"view": level, "hide": ["toposolidvalley"]}));
    assert_eq!(count(&s), (0, 0, 3));
    run(&mut s, "graphics", json!({"view": level, "show": ["toposolidvalley"], "flow": null}));
    assert_eq!(count(&s), (0, 0, 0));
    run(&mut s, "undo", json!({}));
    assert_eq!(count(&s), (0, 0, 3));
    // What isn't a flow setting is refused.
    let e = s.execute("graphics", &json!({"view": level, "flow": {"arrows": true, "spacing": 5}})).unwrap_err();
    assert!(e.contains("`spacing`"), "{e}");
    let e = s.execute("graphics", &json!({"view": level, "flow": {"rivers": true}})).unwrap_err();
    assert!(e.contains("`flow` is"), "{e}");
}

#[test]
fn a_big_survey_is_followed_in_reasonable_time() {
    // 40 by 40 points of rolling ground: some 3,000 triangles, with pits and saddles.
    let mut s = Session::new();
    let n = 40;
    let mut points = Vec::new();
    for i in 0..n {
        for j in 0..n {
            let (x, y) = (f64::from(i) * 1000.0, f64::from(j) * 1000.0);
            let z = 800.0 * (x / 7000.0).sin() * (y / 9000.0).cos() + 0.02 * x;
            points.push(json!([x, y, z.round()]));
        }
    }
    let side = f64::from(n - 1) * 1000.0;
    run(&mut s, "toposolid", json!({"boundary": [[0, 0], [side, 0], [side, side], [0, side]], "points": points}));
    let started = std::time::Instant::now();
    let r = run(&mut s, "catchments", json!({"rainfall": 100}));
    let took = started.elapsed();
    // Every piece drains somewhere, and the catchments make up the ground.
    assert_eq!(r["pieces_unassigned"].as_u64(), Some(0), "{}", r["pieces_unassigned"]);
    let total: f64 = list(&r["outfalls"]).iter().map(|o| num(&o["area_m2"])).sum();
    assert!(near(total, side * side / 1.0e6, 0.5), "{total}");
    let f = run(&mut s, "flow", json!({"spacing": 3000}));
    assert!(list(&f["path_ends"]).iter().all(|e| e != "lost"), "{}", f["path_ends"]);
    assert!(took.as_secs() < 30, "{took:?}");
}
