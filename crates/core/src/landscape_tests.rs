//! The landscape tools driven through commands: a ground's slopes and elevations read in bands
//! ([the site](../../../docs/areas/site.md#terrain-analysis)).

use serde_json::{Value, json};

use crate::engine::Session;

fn run(s: &mut Session, id: &str, p: Value) -> Value {
    s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"))
}

/// The error `id` gives with `p`, the project left as it was.
fn refused(s: &mut Session, id: &str, p: Value) -> String {
    let before = run(s, "elements", json!({}));
    let e = match s.execute(id, &p) {
        Ok(v) => panic!("{id} {p} was taken: {v}"),
        Err(e) => e,
    };
    assert_eq!(run(s, "elements", json!({})), before, "{id} {p} refused, but the project changed");
    e
}

fn num(v: &Value) -> f64 {
    v.as_f64().unwrap_or(f64::NAN)
}

fn id(v: &Value) -> u64 {
    v["id"].as_u64().unwrap_or_default()
}

/// A 10 m square at the origin.
fn plot() -> Value {
    json!([[0, 0], [10000, 0], [10000, 10000], [0, 10000]])
}

/// A toposolid over the plot rising to the east, 0.2 mm a mm: its top is `0.2 x`, from 0 to 2 m.
fn slope_east(s: &mut Session) -> u64 {
    let points = json!([[0, 0, 0], [0, 10000, 0], [10000, 0, 2000], [10000, 10000, 2000]]);
    id(&run(s, "toposolid", json!({"boundary": plot(), "points": points})))
}

/// A band's `from`, `to` and area, m²; a missing end is NaN.
fn bands(v: &Value) -> Vec<(f64, f64, f64)> {
    v.as_array().map(|a| a.iter().map(|b| (num(&b["from"]), num(&b["to"]), num(&b["area_m2"]))).collect()).unwrap_or_default()
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 0.011
}

#[test]
fn terrain_analysis_reads_a_grounds_slopes_and_elevations() {
    let mut s = Session::new();
    let ground = slope_east(&mut s);
    let r = run(&mut s, "terrain_analysis", json!({"id": ground, "slopes": [10, 25], "elevations": [500, 1500]}));
    // 10 m by 10 m in plan; on the slope, √(1 + 0.2²) more.
    assert_eq!(r["area_m2"], 100.0, "{r}");
    assert!(close(num(&r["surface_m2"]), 101.98), "{r}");
    assert_eq!((num(&r["elevation"]["min"]), num(&r["elevation"]["max"]), num(&r["elevation"]["mean"])), (0.0, 2000.0, 1000.0), "{r}");
    // One plane, 20 %: 11.31°.
    assert_eq!((num(&r["slope"]["mean"]), num(&r["slope"]["max"])), (20.0, 20.0), "{r}");
    assert!(close(num(&r["slope"]["mean_degrees"]), 11.31), "{r}");
    // All of it between 10 % and 25 %.
    let slopes = bands(&r["slope_bands"]);
    assert_eq!(slopes.len(), 3, "{r}");
    assert_eq!((slopes[0].0, slopes[0].1, slopes[0].2), (0.0, 10.0, 0.0));
    assert_eq!((slopes[1].0, slopes[1].1, slopes[1].2), (10.0, 25.0, 100.0));
    assert!(slopes[2].0 == 25.0 && slopes[2].1.is_nan() && slopes[2].2 == 0.0, "{r}");
    assert_eq!(r["slope_bands"][1]["share"], 100.0, "{r}");
    // By height, the planes are cut where they cross a break: a quarter under 0.5 m, half up to 1.5 m, a quarter over.
    let heights = bands(&r["elevation_bands"]);
    assert_eq!(heights.len(), 3, "{r}");
    assert!(heights[0].0.is_nan() && heights[0].1 == 500.0 && close(heights[0].2, 25.0), "{r}");
    assert!(heights[1].0 == 500.0 && heights[1].1 == 1500.0 && close(heights[1].2, 50.0), "{r}");
    assert!(heights[2].0 == 1500.0 && heights[2].1.is_nan() && close(heights[2].2, 25.0), "{r}");
}

#[test]
fn terrain_analysis_makes_its_own_bands_and_takes_sub_divisions_with_their_ground() {
    let mut s = Session::new();
    let ground = slope_east(&mut s);
    // No breaks given: bands of its own, which between them hold all of it.
    let r = run(&mut s, "terrain_analysis", json!({"id": ground}));
    for key in ["slope_bands", "elevation_bands"] {
        let b = bands(&r[key]);
        assert!(b.len() >= 2, "{key}: {r}");
        assert!(close(b.iter().map(|x| x.2).sum::<f64>(), 100.0), "{key}: {r}");
    }
    // A sub-division raised 1 m over a quarter of it: its ground's analysis takes it in, at its own height.
    let sub =
        id(&run(&mut s, "subdivide", json!({"id": ground, "boundary": [[0, 0], [5000, 0], [5000, 5000], [0, 5000]], "offset": 1000})));
    let r = run(&mut s, "terrain_analysis", json!({"id": ground}));
    assert_eq!(r["area_m2"], 100.0, "{r}");
    assert_eq!(num(&r["elevation"]["mean"]), 1250.0, "{r}");
    assert_eq!(r["ids"], json!([ground, sub]), "{r}");
    // Without them, what its own top shows; a sub-division alone, its own.
    let r = run(&mut s, "terrain_analysis", json!({"id": ground, "subdivisions": false}));
    assert_eq!(r["area_m2"], 75.0, "{r}");
    let r = run(&mut s, "terrain_analysis", json!({"id": sub}));
    assert_eq!((num(&r["area_m2"]), num(&r["elevation"]["min"]), num(&r["elevation"]["max"])), (25.0, 1000.0, 2000.0), "{r}");
    // Several grounds are read as one.
    let other = json!([[20000, 0], [30000, 0], [30000, 10000], [20000, 10000]]);
    let flat = id(&run(&mut s, "toposolid", json!({"boundary": other})));
    let r = run(&mut s, "terrain_analysis", json!({"ids": [ground, flat], "slopes": [5]}));
    assert_eq!(r["area_m2"], 200.0, "{r}");
    assert_eq!(bands(&r["slope_bands"]).iter().map(|b| b.2).collect::<Vec<_>>(), vec![100.0, 100.0], "{r}");
    assert_eq!(num(&r["slope"]["mean"]), 10.0, "{r}");
}

#[test]
fn terrain_analysis_refuses_what_it_cannot_read() {
    let mut s = Session::new();
    let ground = slope_east(&mut s);
    let wall = run(&mut s, "wall", json!({"points": [[0, 20000], [4000, 20000]]}))["ids"][0].clone();
    assert!(refused(&mut s, "terrain_analysis", json!({})).contains("`id`"));
    assert!(refused(&mut s, "terrain_analysis", json!({"id": wall})).contains("not a toposolid"));
    assert!(refused(&mut s, "terrain_analysis", json!({"id": ground, "slopes": [25, 10]})).contains("ascending"));
    assert!(refused(&mut s, "terrain_analysis", json!({"id": ground, "slopes": [-5, 10]})).contains("0 or more"));
    assert!(refused(&mut s, "terrain_analysis", json!({"id": ground, "elevations": [0, "high"]})).contains("numbers"));
    let many: Vec<u32> = (1..=200).collect();
    assert!(refused(&mut s, "terrain_analysis", json!({"id": ground, "slopes": many})).contains("at most"));
    assert!(refused(&mut s, "terrain_analysis", json!({"id": ground, "slope": [10]})).contains("slope"));
}

/// Every element of `category`, as `elements` tells them.
fn all(s: &mut Session, category: &str) -> Vec<Value> {
    run(s, "elements", json!({"category": category}))["elements"].as_array().cloned().unwrap_or_default()
}

/// The element `elements` tells of with this id.
fn element(s: &mut Session, category: &str, id: &Value) -> Value {
    all(s, category).into_iter().find(|e| &e["id"] == id).unwrap_or(Value::Null)
}

#[test]
fn ground_height_reads_the_highest_top_under_a_point() {
    let mut s = Session::new();
    let ground = slope_east(&mut s);
    let r = run(&mut s, "ground_height", json!({"at": [5000, 5000]}));
    let q = &r["points"][0];
    assert_eq!((q["id"].as_u64(), num(&q["z"]), num(&q["slope"])), (Some(ground), 1000.0, 20.0), "{r}");
    // It falls to the west.
    assert_eq!(q["toward"], json!([-1.0, 0.0]), "{r}");
    // A sub-division's top where there is one; nothing past the ground's edge.
    let sub =
        id(&run(&mut s, "subdivide", json!({"id": ground, "boundary": [[0, 0], [5000, 0], [5000, 5000], [0, 5000]], "offset": 1000})));
    let r = run(&mut s, "ground_height", json!({"points": [[2500, 2500], [7500, 2500], [20000, 0]]}));
    assert_eq!((r["points"][0]["id"].as_u64(), num(&r["points"][0]["z"])), (Some(sub), 1500.0), "{r}");
    assert_eq!((r["points"][1]["id"].as_u64(), num(&r["points"][1]["z"])), (Some(ground), 1500.0), "{r}");
    assert!(r["points"][2]["id"].is_null() && r["points"][2]["z"].is_null(), "{r}");
    // Flat ground falls no way.
    let flat = id(&run(&mut s, "toposolid", json!({"boundary": [[20000, 0], [30000, 0], [30000, 10000], [20000, 10000]]})));
    let r = run(&mut s, "ground_height", json!({"at": [25000, 5000], "id": flat}));
    assert!(r["points"][0]["toward"].is_null() && num(&r["points"][0]["slope"]) == 0.0, "{r}");
    // Of one toposolid only: the slope is not `flat`'s.
    let r = run(&mut s, "ground_height", json!({"at": [5000, 5000], "id": flat}));
    assert!(r["points"][0]["z"].is_null(), "{r}");
    assert!(refused(&mut s, "ground_height", json!({})).contains("`at`"));
    assert!(refused(&mut s, "ground_height", json!({"at": [0, 0], "points": [[0, 0]]})).contains("`at`"));
    let wall = run(&mut s, "wall", json!({"points": [[0, 20000], [4000, 20000]]}))["ids"][0].clone();
    assert!(refused(&mut s, "ground_height", json!({"at": [0, 0], "id": wall})).contains("not a toposolid"));
}

#[test]
fn scatter_places_a_grid_of_components_on_the_ground() {
    let mut s = Session::new();
    let ground = slope_east(&mut s);
    // Every 2 m over 10 m by 10 m: five rows of five, each on the slope under it.
    let r = run(&mut s, "scatter", json!({"family": "Chair", "on": ground, "spacing": 2000, "inset": 500}));
    assert_eq!((r["count"].clone(), r["by"].clone()), (json!(25), json!({"Chair": 25})), "{r}");
    let chairs = all(&mut s, "component");
    assert_eq!(chairs.len(), 25);
    let at = |x: f64, y: f64| chairs.iter().find(|e| e["at"] == json!([x, y])).map(|e| num(&e["offset"]));
    assert_eq!((at(1000.0, 1000.0), at(9000.0, 1000.0), at(5000.0, 9000.0)), (Some(200.0), Some(1800.0), Some(1000.0)));
    // One Undo takes them all back.
    run(&mut s, "undo", json!({}));
    assert!(all(&mut s, "component").is_empty());
    // Every other row shifted half a place: its last falls on the edge, inside the inset.
    let r = run(&mut s, "scatter", json!({"family": "Chair", "on": ground, "spacing": 2000, "inset": 500, "stagger": true}));
    assert_eq!(r["count"], 23, "{r}");
    run(&mut s, "undo", json!({}));
    // Rows 4 m apart (the third on the edge, inside the inset), a place every 2 m along them; lifted, and not on the
    // ground when told so.
    let r = run(
        &mut s,
        "scatter",
        json!({"family": "Chair", "on": ground, "spacing": [2000, 4000], "inset": 500, "ground": false, "offset": 50}),
    );
    assert_eq!(r["count"], 10, "{r}");
    assert!(all(&mut s, "component").iter().all(|e| num(&e["offset"]) == 50.0));
    run(&mut s, "undo", json!({}));
    // An area of its own, off the ground: on the level.
    let bed = json!([[20000, 0], [24000, 0], [24000, 2000], [20000, 2000]]);
    let r = run(&mut s, "scatter", json!({"family": "Chair", "type": "450 x 450", "boundary": bed, "spacing": 1000, "angle": 90}));
    assert_eq!(r["count"], 8, "{r}");
    assert!(all(&mut s, "component").iter().all(|e| num(&e["offset"]) == 0.0 && num(&e["angle"]) == 90.0));
}

#[test]
fn scatter_places_a_row_along_a_line_each_turned_its_way() {
    let mut s = Session::new();
    slope_east(&mut s);
    // 8 m east then 4 m north, a place every 2 m: seven, the corner's with the leg that reaches it.
    let line = json!([[1000, 1000], [9000, 1000], [9000, 5000]]);
    let r = run(&mut s, "scatter", json!({"family": "Chair", "along": line, "spacing": 2000, "angle": "along"}));
    assert_eq!(r["count"], 7, "{r}");
    let chairs = all(&mut s, "component");
    let at = |x: f64, y: f64| chairs.iter().find(|e| e["at"] == json!([x, y])).map(|e| (num(&e["offset"]), num(&e["angle"])));
    assert_eq!(at(1000.0, 1000.0), Some((200.0, 0.0)));
    assert_eq!(at(9000.0, 1000.0), Some((1800.0, 0.0)));
    assert_eq!(at(9000.0, 3000.0), Some((1800.0, 90.0)));
    assert_eq!(at(9000.0, 5000.0), Some((1800.0, 90.0)));
    run(&mut s, "undo", json!({}));
    // In from its ends, and all turned alike.
    let r = run(&mut s, "scatter", json!({"family": "Chair", "along": [[1000, 1000], [9000, 1000]], "spacing": 3000, "inset": 1000}));
    assert_eq!(r["count"], 3, "{r}");
    let chairs = all(&mut s, "component");
    assert_eq!(chairs.iter().map(|e| num(&e["at"][0])).collect::<Vec<_>>(), vec![2000.0, 5000.0, 8000.0]);
    // A line is not an area: it takes neither one's outline nor its patterns.
    let no = |s: &mut Session, p: Value| refused(s, "scatter", p);
    let along = json!([[1000, 1000], [9000, 1000]]);
    assert!(
        no(&mut s, json!({"family": "Chair", "along": along, "boundary": [[0, 0], [5000, 0], [0, 5000]], "spacing": 1000}))
            .contains("not both")
    );
    assert!(no(&mut s, json!({"family": "Chair", "along": along, "spacing": [1000, 2000]})).contains("one number"));
    assert!(no(&mut s, json!({"family": "Chair", "along": along, "spacing": 1000, "stagger": true})).contains("an area's"));
    assert!(no(&mut s, json!({"family": "Chair", "along": along, "pattern": "grid", "spacing": 1000})).contains("a line's"));
    assert!(no(&mut s, json!({"family": "Chair", "along": along, "spacing": 1000, "inset": 5000})).contains("nothing fits"));
    assert!(no(&mut s, json!({"family": "Chair", "along": [[1000, 1000]], "spacing": 1000})).contains("nothing fits"));
    let bed = json!([[0, 0], [5000, 0], [5000, 5000], [0, 5000]]);
    assert!(no(&mut s, json!({"family": "Chair", "boundary": bed, "spacing": 1000, "angle": "along"})).contains("needs `along`"));
    assert!(no(&mut s, json!({"family": "Chair", "boundary": bed, "pattern": "line", "spacing": 1000})).contains("needs `along`"));
}

#[test]
fn scatter_at_random_is_the_same_for_the_same_seed() {
    let places = |seed: u64| {
        let mut s = Session::new();
        let ground = slope_east(&mut s);
        let mix = json!([{"family": "Chair", "weight": 3}, {"family": "Table"}]);
        let p = json!({"mix": mix, "on": ground, "pattern": "random", "count": 40, "apart": 600, "inset": 300, "seed": seed, "angle": "random"});
        let r = run(&mut s, "scatter", p);
        let made = all(&mut s, "component");
        (r, made.iter().map(|e| (e["family"].clone(), e["at"].clone(), e["angle"].clone(), num(&e["offset"]))).collect::<Vec<_>>())
    };
    let (r, first) = places(7);
    assert_eq!(r["count"], 40, "{r}");
    // Both kinds, the heavier more often; each on the slope (0.2 x), apart, in from the edge, turned its own way.
    let (chairs, tables) = (r["by"]["Chair"].as_u64().unwrap_or(0), r["by"]["Table"].as_u64().unwrap_or(0));
    assert!(chairs + tables == 40 && chairs > tables && tables > 0, "{r}");
    let xy: Vec<(f64, f64)> = first.iter().map(|(_, at, _, _)| (num(&at[0]), num(&at[1]))).collect();
    for (i, ((x, y), (_, _, _, offset))) in xy.iter().zip(&first).enumerate() {
        assert!((300.0..=9700.0).contains(x) && (300.0..=9700.0).contains(y), "{x}, {y}");
        assert!((offset - 0.2 * x).abs() < 0.02, "{offset} at {x}");
        assert!(xy.iter().skip(i + 1).all(|(u, v)| (u - x).hypot(v - y) >= 600.0));
    }
    let angles: std::collections::BTreeSet<String> = first.iter().map(|(_, _, a, _)| a.to_string()).collect();
    assert!(angles.len() > 10, "{angles:?}");
    assert_eq!(places(7).1, first);
    assert_ne!(places(8).1, first);
}

#[test]
fn scatter_refuses_what_it_cannot_place() {
    let mut s = Session::new();
    let ground = slope_east(&mut s);
    let no = |s: &mut Session, p: Value| refused(s, "scatter", p);
    assert!(no(&mut s, json!({"on": ground, "spacing": 2000})).contains("`family`"));
    assert!(no(&mut s, json!({"family": "Oak", "on": ground, "spacing": 2000})).contains("no family `Oak`"));
    assert!(no(&mut s, json!({"family": "Chair", "type": "Throne", "on": ground, "spacing": 2000})).contains("no type `Throne`"));
    assert!(no(&mut s, json!({"family": "Chair", "spacing": 2000})).contains("`boundary`"));
    assert!(no(&mut s, json!({"family": "Chair", "on": ground})).contains("`spacing`"));
    assert!(no(&mut s, json!({"family": "Chair", "on": ground, "spacing": 1})).contains("`spacing`"));
    assert!(no(&mut s, json!({"family": "Chair", "on": ground, "spacing": 2000, "pattern": "hex"})).contains("grid, random or line"));
    assert!(no(&mut s, json!({"family": "Chair", "on": ground, "pattern": "random"})).contains("`count`"));
    assert!(no(&mut s, json!({"family": "Chair", "on": ground, "pattern": "random", "count": 5000})).contains("`count`"));
    assert!(no(&mut s, json!({"family": "Chair", "on": ground, "spacing": 2000, "count": 5})).contains("random scatter's"));
    // 100 by 100 places is more than one scatter makes; a grid finer still is not even counted.
    assert!(no(&mut s, json!({"family": "Chair", "on": ground, "spacing": 100})).contains("more than the 2000"));
    assert!(no(&mut s, json!({"family": "Chair", "on": ground, "spacing": 10})).contains("too fine"));
    assert!(no(&mut s, json!({"family": "Chair", "on": ground, "spacing": 2000, "inset": 6000})).contains("nothing fits"));
    assert!(no(&mut s, json!({"mix": [], "on": ground, "spacing": 2000})).contains("`mix`"));
    assert!(no(&mut s, json!({"mix": [{"family": "Chair", "weight": -1}], "on": ground, "spacing": 2000})).contains("`weight`"));
    assert!(no(&mut s, json!({"family": "Chair", "boundary": [[0, 0], [1000, 0]], "spacing": 500})).contains("three corners"));
}

#[test]
fn number_writes_a_row_of_numbers_into_a_parameter() {
    let mut s = Session::new();
    // Five chairs in a row, a metre apart, made out of order.
    let mut ids = Vec::new();
    for x in [3000, 1000, 5000, 2000, 4000] {
        ids.push(run(&mut s, "component", json!({"family": "Chair", "at": [x, 1000]}))["id"].clone());
    }
    run(&mut s, "parameter", json!({"name": "Number", "kind": "text", "categories": ["component"]}));
    let value = |s: &mut Session, id: &Value| element(s, "component", id)["params"]["Number"].clone();
    // A line drawn across them numbers them as it meets them.
    let r = run(&mut s, "number", json!({"along": [[0, 1000], [6000, 1000]], "parameter": "Number", "prefix": "T-", "digits": 3}));
    assert_eq!(r["count"], 5, "{r}");
    let told: Vec<Value> = r["numbered"].as_array().cloned().unwrap_or_default();
    assert_eq!(
        told.iter().map(|n| n["id"].clone()).collect::<Vec<_>>(),
        vec![ids[1].clone(), ids[3].clone(), ids[0].clone(), ids[4].clone(), ids[2].clone()]
    );
    assert_eq!((value(&mut s, &ids[1]), value(&mut s, &ids[0]), value(&mut s, &ids[2])), (json!("T-001"), json!("T-003"), json!("T-005")));
    // Drawn the other way, and round a corner; from 10 by tens, with a suffix.
    let r = run(
        &mut s,
        "number",
        json!({"along": [[6000, 3000], [6000, 1000], [0, 1000]], "parameter": "Number", "start": 10, "step": 10, "suffix": "A"}),
    );
    assert_eq!(r["numbered"][0], json!({"id": ids[2], "value": "10A"}), "{r}");
    assert_eq!(value(&mut s, &ids[1]), json!("50A"));
    // By ids, in the order named; one Undo for the lot.
    run(&mut s, "number", json!({"ids": [ids[0], ids[1]], "parameter": "Number", "start": 7, "step": -1}));
    assert_eq!((value(&mut s, &ids[0]), value(&mut s, &ids[1]), value(&mut s, &ids[2])), (json!("7"), json!("6"), json!("10A")));
    run(&mut s, "undo", json!({}));
    assert_eq!((value(&mut s, &ids[0]), value(&mut s, &ids[1])), (json!("30A"), json!("50A")));
    // An integer parameter holds the number itself; of the categories named only.
    run(&mut s, "parameter", json!({"name": "Bay", "kind": "integer", "categories": ["component", "wall"]}));
    run(&mut s, "wall", json!({"points": [[2500, 0], [2500, 2000]]}));
    let r = run(&mut s, "number", json!({"along": [[0, 1000], [6000, 1000]], "parameter": "Bay", "categories": ["components"]}));
    assert_eq!(r["count"], 5, "{r}");
    assert_eq!(element(&mut s, "component", &ids[2])["params"]["Bay"], json!(5));
    let r = run(&mut s, "number", json!({"along": [[0, 1000], [6000, 1000]], "parameter": "Bay"}));
    assert_eq!(r["count"], 6, "{r}");
}

#[test]
fn number_refuses_what_it_cannot_number() {
    let mut s = Session::new();
    let chair = run(&mut s, "component", json!({"family": "Chair", "at": [1000, 1000]}))["id"].clone();
    run(&mut s, "parameter", json!({"name": "Number", "kind": "text", "categories": ["component"]}));
    run(&mut s, "parameter", json!({"name": "Bay", "kind": "integer", "categories": ["component"]}));
    run(&mut s, "parameter", json!({"name": "Reach", "kind": "length", "categories": ["component"]}));
    let no = |s: &mut Session, p: Value| refused(s, "number", p);
    assert!(no(&mut s, json!({"ids": [chair]})).contains("`parameter`"));
    assert!(no(&mut s, json!({"ids": [chair], "parameter": "Tree No."})).contains("no project parameter"));
    assert!(no(&mut s, json!({"parameter": "Number"})).contains("`ids`"));
    assert!(no(&mut s, json!({"ids": [chair], "along": [[0, 0], [1, 1]], "parameter": "Number"})).contains("`ids`"));
    assert!(no(&mut s, json!({"ids": [chair], "parameter": "Number", "step": 0})).contains("`step`"));
    assert!(no(&mut s, json!({"ids": [chair], "parameter": "Number", "digits": 40})).contains("`digits`"));
    assert!(no(&mut s, json!({"ids": [chair], "parameter": "Bay", "prefix": "B"})).contains("text parameter"));
    assert!(no(&mut s, json!({"ids": [chair], "parameter": "Reach"})).contains("neither a number nor text"));
    assert!(no(&mut s, json!({"along": [[0, 9000], [6000, 9000]], "parameter": "Number"})).contains("crosses nothing"));
    assert!(no(&mut s, json!({"along": [[0, 1000]], "parameter": "Number"})).contains("two points"));
    // A wall has no `Number`: the parameter is the components'.
    let wall = run(&mut s, "wall", json!({"points": [[0, 5000], [3000, 5000]]}))["ids"][0].clone();
    assert!(no(&mut s, json!({"ids": [wall], "parameter": "Number"})).contains("Number"));
}

#[test]
fn a_stepped_wall_steps_with_the_ground() {
    let mut s = Session::new();
    let ground = slope_east(&mut s);
    // Up the slope (0.2 x) in four lengths of 2.5 m: each base on the ground at its low end, each top 1 m over its high end.
    let r = run(&mut s, "stepped_wall", json!({"points": [[0, 5000], [10000, 5000]], "step": 2500, "height": 1000}));
    let lengths: Vec<(f64, f64)> =
        r["lengths"].as_array().map(|a| a.iter().map(|l| (num(&l["base"]), num(&l["top"]))).collect()).unwrap_or_default();
    assert_eq!(lengths, vec![(0.0, 1500.0), (500.0, 2000.0), (1000.0, 2500.0), (1500.0, 3000.0)], "{r}");
    assert_eq!((r["walls"].as_array().map(Vec::len), r["railings"].as_array().map(Vec::len)), (Some(4), Some(0)), "{r}");
    let walls = all(&mut s, "wall");
    assert_eq!(walls.len(), 4);
    let third = element(&mut s, "wall", &r["walls"][2]);
    assert_eq!((num(&third["base_offset"]), num(&third["height"])), (1000.0, 1500.0), "{third}");
    run(&mut s, "undo", json!({}));
    assert!(all(&mut s, "wall").is_empty());
    // Dug in 300, tops at whole metres, a railing along each top; of this ground only.
    let p = json!({"points": [[0, 5000], [10000, 5000]], "step": 2500, "height": 1000, "embed": 300, "round": 1000, "railing": true, "ground": ground});
    let r = run(&mut s, "stepped_wall", p);
    let lengths: Vec<(f64, f64)> =
        r["lengths"].as_array().map(|a| a.iter().map(|l| (num(&l["base"]), num(&l["top"]))).collect()).unwrap_or_default();
    assert_eq!(lengths, vec![(-300.0, 2000.0), (200.0, 2000.0), (700.0, 3000.0), (1200.0, 3000.0)], "{r}");
    assert_eq!(r["railings"].as_array().map(Vec::len), Some(4), "{r}");
    let rail = element(&mut s, "railing", &r["railings"][3]);
    assert_eq!(num(&rail["base_offset"]), 3000.0, "{rail}");
    // Walls that are there, made again stepped: each of its own type, the old ones gone, in one Undo step.
    run(&mut s, "type", json!({"category": "wall", "name": "Retaining", "thickness": 300}));
    let drawn = run(&mut s, "wall", json!({"points": [[0, 8000], [5000, 8000], [5000, 9000]], "type": "Retaining"}));
    let before = all(&mut s, "wall").len();
    let r = run(&mut s, "stepped_wall", json!({"walls": drawn["ids"], "step": 2500, "height": 800}));
    assert_eq!((r["walls"].as_array().map(Vec::len), r["replaced"].clone()), (Some(3), drawn["ids"].clone()), "{r}");
    assert_eq!(all(&mut s, "wall").len(), before + 1);
    assert!(element(&mut s, "wall", &drawn["ids"][0]).is_null());
    let made = element(&mut s, "wall", &r["walls"][1]);
    assert_eq!((made["type"].clone(), num(&made["base_offset"]), num(&made["height"])), (json!("Retaining"), 500.0, 1300.0), "{made}");
    run(&mut s, "undo", json!({}));
    assert!(!element(&mut s, "wall", &drawn["ids"][0]).is_null());
    assert_eq!(all(&mut s, "wall").len(), before);
    // A leg shorter than the step is one length; a longer one is cut into equal ones; a corner starts a new length.
    let r = run(&mut s, "stepped_wall", json!({"points": [[1000, 1000], [2000, 1000], [2000, 6000]], "height": 500}));
    assert_eq!(r["walls"].as_array().map(Vec::len), Some(4), "{r}");
}

#[test]
fn a_stepped_wall_refuses_what_it_cannot_follow() {
    let mut s = Session::new();
    let no = |s: &mut Session, p: Value| refused(s, "stepped_wall", p);
    assert!(no(&mut s, json!({"points": [[0, 5000], [10000, 5000]], "height": 1000})).contains("no ground"));
    slope_east(&mut s);
    assert!(no(&mut s, json!({"points": [[0, 5000], [10000, 5000]]})).contains("`height`"));
    assert!(no(&mut s, json!({"points": [[0, 5000]], "height": 1000})).contains("2 points"));
    assert!(no(&mut s, json!({"points": [[0, 5000], [10000, 5000]], "height": 1000, "step": 5})).contains("`step`"));
    assert!(no(&mut s, json!({"points": [[0, 5000], [10000, 5000]], "height": 1000, "step": 100, "embed": -5})).contains("`embed`"));
    assert!(no(&mut s, json!({"points": [[5000, 5000], [15000, 5000]], "height": 1000})).contains("leaves the ground"));
    assert!(no(&mut s, json!({"points": [[0, 5000], [10000, 5000]], "height": 1000, "railing": 3})).contains("`railing`"));
    assert!(no(&mut s, json!({"points": [[0, 5000], [10000, 5000]], "height": 1000, "type": "Hedge"})).contains("Hedge"));
    // Walls to step: straight, with nothing in them, and not a path as well.
    let wall = run(&mut s, "wall", json!({"points": [[1000, 2000], [6000, 2000]]}))["ids"][0].clone();
    assert!(no(&mut s, json!({"walls": [wall], "points": [[0, 0], [1000, 0]], "height": 1000})).contains("`points`"));
    assert!(no(&mut s, json!({"walls": [], "height": 1000})).contains("`walls`"));
    assert!(no(&mut s, json!({"walls": [wall], "height": 1000, "type": "Generic - 200mm"})).contains("keep their own"));
    run(&mut s, "door", json!({"wall": wall, "offset": 2000}));
    assert!(no(&mut s, json!({"walls": [wall], "height": 1000})).contains("door or a window"));
    let curved = run(&mut s, "wall", json!({"points": [[1000, 4000], [6000, 4000]], "arc": 90}))["ids"][0].clone();
    assert!(no(&mut s, json!({"walls": [curved], "height": 1000})).contains("curved"));
    let ground = all(&mut s, "toposolid")[0]["id"].clone();
    assert!(no(&mut s, json!({"walls": [ground], "height": 1000})).contains("not a wall"));
}
