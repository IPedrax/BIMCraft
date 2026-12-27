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
fn ground_at_reads_height_slope_and_aspect_of_a_tilted_plane() {
    let mut s = Session::new();
    let ground = slope_east(&mut s);
    let r = run(&mut s, "ground_at", json!({"at": [5000, 5000]}));
    let q = &r["points"][0];
    assert_eq!((q["id"].as_u64(), num(&q["z"]), num(&q["slope"])), (Some(ground), 1000.0, 20.0), "{r}");
    // atan 0.2, and it falls to the west: bearing 270.
    assert_eq!((num(&q["slope_degrees"]), num(&q["aspect"]), num(&q["aspect_true"])), (11.31, 270.0, 270.0), "{r}");
    // A site turned 30° turns true north with it: the west of the project is its bearing less the turn.
    run(&mut s, "georeference", json!({"rotation": 30}));
    let r = run(&mut s, "ground_at", json!({"at": [5000, 5000]}));
    assert_eq!((num(&r["points"][0]["aspect"]), num(&r["points"][0]["aspect_true"])), (270.0, 240.0), "{r}");
    // A sub-division's top where there is one.
    let sub =
        id(&run(&mut s, "subdivide", json!({"id": ground, "boundary": [[0, 0], [5000, 0], [5000, 5000], [0, 5000]], "offset": 1000})));
    let r = run(&mut s, "ground_at", json!({"points": [[2500, 2500], [7500, 2500]]}));
    assert_eq!((r["points"][0]["id"].as_u64(), num(&r["points"][0]["z"])), (Some(sub), 1500.0), "{r}");
    assert_eq!((r["points"][1]["id"].as_u64(), num(&r["points"][1]["z"])), (Some(ground), 1500.0), "{r}");
    // A slope to the north-east falls to the south-west.
    let points = json!([[20000, 0, 0], [30000, 0, 1000], [20000, 10000, 1000], [30000, 10000, 2000]]);
    let boundary = json!([[20000, 0], [30000, 0], [30000, 10000], [20000, 10000]]);
    let ne = id(&run(&mut s, "toposolid", json!({"boundary": boundary, "points": points})));
    let r = run(&mut s, "ground_at", json!({"at": [22000, 2000], "id": ne}));
    assert_eq!((num(&r["points"][0]["aspect"]), num(&r["points"][0]["z"])), (225.0, 400.0), "{r}");
    assert!(refused(&mut s, "ground_at", json!({})).contains("`at`"));
    assert!(refused(&mut s, "ground_at", json!({"at": [0, 0], "points": [[0, 0]]})).contains("`at`"));
    let wall = run(&mut s, "wall", json!({"points": [[0, 20000], [4000, 20000]]}))["ids"][0].clone();
    assert!(refused(&mut s, "ground_at", json!({"at": [0, 0], "id": wall})).contains("not a toposolid"));
}

#[test]
fn ground_at_off_the_ground_is_null_not_an_error() {
    let mut s = Session::new();
    // With no ground at all, and past a ground's edge.
    let r = run(&mut s, "ground_at", json!({"at": [0, 0]}));
    assert!(r["points"][0]["z"].is_null() && r["points"][0]["at"] == json!([0.0, 0.0]), "{r}");
    slope_east(&mut s);
    let r = run(&mut s, "ground_at", json!({"points": [[5000, 5000], [20000, 0]]}));
    assert_eq!(num(&r["points"][0]["z"]), 1000.0, "{r}");
    for key in ["id", "z", "slope", "slope_degrees", "aspect", "aspect_true"] {
        assert!(r["points"][1][key].is_null(), "{key}: {r}");
    }
    // Flat ground falls no way; of one toposolid only, the slope is not `flat`'s.
    let flat = id(&run(&mut s, "toposolid", json!({"boundary": [[20000, 0], [30000, 0], [30000, 10000], [20000, 10000]]})));
    let r = run(&mut s, "ground_at", json!({"at": [25000, 5000], "id": flat}));
    assert!(r["points"][0]["aspect"].is_null() && num(&r["points"][0]["slope"]) == 0.0, "{r}");
    let r = run(&mut s, "ground_at", json!({"at": [5000, 5000], "id": flat}));
    assert!(r["points"][0]["z"].is_null(), "{r}");
}

/// One family, as `families` names it.
fn chairs() -> Value {
    json!([{"family": "Chair"}])
}

#[test]
fn scatter_places_a_grid_of_components_on_the_ground() {
    let mut s = Session::new();
    let ground = slope_east(&mut s);
    // Every 2 m over 10 m by 10 m: five rows of five, each on the slope under it.
    let r = run(&mut s, "scatter", json!({"families": chairs(), "host": ground, "pattern": "grid", "spacing": 2000, "inset": 500}));
    assert_eq!((r["count"].clone(), r["by"].clone()), (json!(25), json!({"Chair": 25})), "{r}");
    let placed = all(&mut s, "component");
    assert_eq!(placed.len(), 25);
    let at = |x: f64, y: f64| placed.iter().find(|e| e["at"] == json!([x, y])).map(|e| num(&e["offset"]));
    assert_eq!((at(1000.0, 1000.0), at(9000.0, 1000.0), at(5000.0, 9000.0)), (Some(200.0), Some(1800.0), Some(1000.0)));
    // In one model group, named.
    assert_eq!(r["group_name"], "Scatter", "{r}");
    let groups = all(&mut s, "modelgroup");
    assert_eq!((groups.len(), groups[0]["id"].clone(), groups[0]["type"].clone()), (1, r["group"].clone(), json!("Scatter")));
    // One Undo takes them all back, and their group.
    run(&mut s, "undo", json!({}));
    assert!(all(&mut s, "component").is_empty() && all(&mut s, "modelgroup").is_empty());
    // Every other row shifted half a place: its last falls on the edge, inside the inset.
    let p = json!({"families": chairs(), "host": ground, "pattern": "grid", "spacing": 2000, "inset": 500, "stagger": true});
    assert_eq!(run(&mut s, "scatter", p)["count"], 23);
    run(&mut s, "undo", json!({}));
    // Rows 4 m apart (the third on the edge, inside the inset), a place every 2 m along them; lifted, and not on the
    // ground when told so.
    let p = json!({"families": chairs(), "host": ground, "pattern": "grid", "spacing": [2000, 4000], "inset": 500, "ground": false, "offset": 50});
    assert_eq!(run(&mut s, "scatter", p)["count"], 10);
    assert!(all(&mut s, "component").iter().all(|e| num(&e["offset"]) == 50.0));
    // An area of its own, off the ground: on the level; a second scatter's group is the next name.
    let bed = json!([[20000, 0], [24000, 0], [24000, 2000], [20000, 2000]]);
    let p = json!({"families": [{"family": "Chair", "type": "450 x 450"}], "boundary": bed, "pattern": "grid", "spacing": 1000});
    let r = run(&mut s, "scatter", p);
    assert_eq!((r["count"].clone(), r["group_name"].clone()), (json!(8), json!("Scatter 2")), "{r}");
}

#[test]
fn scatter_respects_min_spacing_and_the_boundary() {
    let places = |seed: u64| {
        let mut s = Session::new();
        let ground = slope_east(&mut s);
        let families = json!([{"family": "Chair", "weight": 3}, {"family": "Table"}]);
        // 0.4 a square metre over 100 m²: forty.
        let p = json!({"families": families, "host": ground, "density": 0.4, "min_spacing": 600, "inset": 300, "seed": seed, "rotate": "random"});
        let r = run(&mut s, "scatter", p);
        let made = all(&mut s, "component");
        (r, made.iter().map(|e| (e["family"].clone(), e["at"].clone(), e["angle"].clone(), num(&e["offset"]))).collect::<Vec<_>>())
    };
    let (r, first) = places(7);
    assert_eq!(r["count"], 40, "{r}");
    // Both kinds, the heavier more often; each on the slope (0.2 x), apart, in from the edge, turned its own way.
    let (seats, tables) = (r["by"]["Chair"].as_u64().unwrap_or(0), r["by"]["Table"].as_u64().unwrap_or(0));
    assert!(seats + tables == 40 && seats > tables && tables > 0, "{r}");
    let xy: Vec<(f64, f64)> = first.iter().map(|(_, at, _, _)| (num(&at[0]), num(&at[1]))).collect();
    for (i, ((x, y), (_, _, _, offset))) in xy.iter().zip(&first).enumerate() {
        assert!((300.0..=9700.0).contains(x) && (300.0..=9700.0).contains(y), "{x}, {y}");
        assert!((offset - 0.2 * x).abs() < 0.02, "{offset} at {x}");
        assert!(xy.iter().skip(i + 1).all(|(u, v)| (u - x).hypot(v - y) >= 600.0));
    }
    let angles: std::collections::BTreeSet<String> = first.iter().map(|(_, _, a, _)| a.to_string()).collect();
    assert!(angles.len() > 10, "{angles:?}");
    // The same seed places the same; another, others.
    assert_eq!(places(7).1, first);
    assert_ne!(places(8).1, first);
    // Inside a boundary of its own, turned alike unless told.
    let mut s = Session::new();
    slope_east(&mut s);
    let bed = json!([[1000, 1000], [5000, 1000], [5000, 4000], [1000, 4000]]);
    let r = run(&mut s, "scatter", json!({"boundary": bed, "families": chairs(), "density": 1, "min_spacing": 400}));
    assert_eq!(r["count"], 12, "{r}");
    for e in all(&mut s, "component") {
        let (x, y) = (num(&e["at"][0]), num(&e["at"][1]));
        assert!((1000.0..=5000.0).contains(&x) && (1000.0..=4000.0).contains(&y) && num(&e["angle"]) == 0.0, "{e}");
    }
}

#[test]
fn a_hedge_places_plants_at_its_spacing_in_one_group() {
    let mut s = Session::new();
    slope_east(&mut s);
    // 8 m east then 4 m north, one every 2 m: seven, the corner's with the leg that reaches it.
    let line = json!([[1000, 1000], [9000, 1000], [9000, 5000]]);
    let r = run(&mut s, "hedge", json!({"line": line, "plant": "Chair", "spacing": 2000, "rotate": "along"}));
    assert_eq!((r["count"].clone(), r["group_name"].clone()), (json!(7), json!("Hedge – Chair")), "{r}");
    let placed = all(&mut s, "component");
    let at = |x: f64, y: f64| placed.iter().find(|e| e["at"] == json!([x, y])).map(|e| (num(&e["offset"]), num(&e["angle"])));
    assert_eq!(at(1000.0, 1000.0), Some((200.0, 0.0)));
    assert_eq!(at(9000.0, 1000.0), Some((1800.0, 0.0)));
    assert_eq!(at(9000.0, 3000.0), Some((1800.0, 90.0)));
    assert_eq!(at(9000.0, 5000.0), Some((1800.0, 90.0)));
    let groups = all(&mut s, "modelgroup");
    assert_eq!((groups.len(), groups[0]["id"].clone()), (1, r["group"].clone()));
    run(&mut s, "undo", json!({}));
    assert!(all(&mut s, "component").is_empty() && all(&mut s, "modelgroup").is_empty());
    // Two a metre is one every 500; two rows a spacing apart, the line between them, the second half a place on.
    let p = json!({"line": [[1000, 5000], [3000, 5000]], "plant": {"family": "Chair", "type": "450 x 450"}, "density": 2, "rows": 2, "stagger": true});
    let r = run(&mut s, "hedge", p);
    assert_eq!((r["count"].clone(), r["group_name"].clone()), (json!(9), json!("Hedge – Chair 450 x 450")), "{r}");
    let placed = all(&mut s, "component");
    let row = |y: f64| {
        let mut xs: Vec<f64> = placed.iter().filter(|e| num(&e["at"][1]) == y).map(|e| num(&e["at"][0])).collect();
        xs.sort_by(f64::total_cmp);
        xs
    };
    assert_eq!(row(4750.0), vec![1000.0, 1500.0, 2000.0, 2500.0, 3000.0]);
    assert_eq!(row(5250.0), vec![1250.0, 1750.0, 2250.0, 2750.0]);
    let no = |s: &mut Session, p: Value| refused(s, "hedge", p);
    let line = json!([[1000, 1000], [9000, 1000]]);
    assert!(no(&mut s, json!({"line": line, "spacing": 1000})).contains("`plant`"));
    assert!(no(&mut s, json!({"line": line, "plant": "Oak", "spacing": 1000})).contains("no family `Oak`"));
    assert!(no(&mut s, json!({"line": line, "plant": "Chair"})).contains("one of them"));
    assert!(no(&mut s, json!({"line": line, "plant": "Chair", "spacing": 1000, "density": 1})).contains("one of them"));
    assert!(no(&mut s, json!({"line": line, "plant": "Chair", "spacing": 1})).contains("`spacing`"));
    assert!(no(&mut s, json!({"line": line, "plant": "Chair", "spacing": 1000, "rows": 4})).contains("`rows`"));
    assert!(no(&mut s, json!({"line": line, "plant": "Chair", "spacing": 1000, "rotate": "wild"})).contains("along"));
    assert!(no(&mut s, json!({"line": [[1000, 1000]], "plant": "Chair", "spacing": 1000})).contains("nothing fits"));
    assert!(no(&mut s, json!({"line": [[0, 0], [30000, 0]], "plant": "Chair", "spacing": 10})).contains("more than the 2000"));
}

#[test]
fn scatter_refuses_what_it_cannot_place() {
    let mut s = Session::new();
    let ground = slope_east(&mut s);
    let no = |s: &mut Session, p: Value| refused(s, "scatter", p);
    assert!(no(&mut s, json!({"host": ground, "density": 1})).contains("`families`"));
    assert!(no(&mut s, json!({"families": [{"family": "Oak"}], "host": ground, "density": 1})).contains("no family `Oak`"));
    let throne = json!([{"family": "Chair", "type": "Throne"}]);
    assert!(no(&mut s, json!({"families": throne, "host": ground, "density": 1})).contains("no type `Throne`"));
    assert!(no(&mut s, json!({"families": chairs(), "density": 1})).contains("`boundary`"));
    assert!(no(&mut s, json!({"families": chairs(), "host": ground})).contains("`density`"));
    assert!(no(&mut s, json!({"families": chairs(), "host": ground, "density": 0})).contains("`density`"));
    assert!(no(&mut s, json!({"families": chairs(), "host": ground, "density": 500})).contains("`density`"));
    // 100 m² at 50 a square metre is more than one scatter makes.
    assert!(no(&mut s, json!({"families": chairs(), "host": ground, "density": 50})).contains("more than the 2000"));
    assert!(no(&mut s, json!({"families": chairs(), "host": ground, "density": 1, "spacing": 500})).contains("a grid's"));
    assert!(no(&mut s, json!({"families": chairs(), "host": ground, "density": 1, "rotate": "along"})).contains("none or random"));
    assert!(no(&mut s, json!({"families": chairs(), "host": ground, "density": 1, "pattern": "hex"})).contains("random or grid"));
    let grid = |extra: Value| {
        let mut p = json!({"families": chairs(), "host": ground, "pattern": "grid"});
        if let (Some(o), Some(e)) = (p.as_object_mut(), extra.as_object()) {
            o.extend(e.clone());
        }
        p
    };
    assert!(no(&mut s, grid(json!({}))).contains("`spacing`"));
    assert!(no(&mut s, grid(json!({"spacing": 1}))).contains("`spacing`"));
    assert!(no(&mut s, grid(json!({"spacing": 2000, "density": 1}))).contains("random scatter's"));
    // 100 by 100 places is more than one scatter makes; a grid finer still is not even counted.
    assert!(no(&mut s, grid(json!({"spacing": 100}))).contains("more than the 2000"));
    assert!(no(&mut s, grid(json!({"spacing": 10}))).contains("too fine"));
    assert!(no(&mut s, grid(json!({"spacing": 2000, "inset": 6000}))).contains("nothing fits"));
    assert!(no(&mut s, json!({"families": [], "host": ground, "density": 1})).contains("`families`"));
    let heavy = json!([{"family": "Chair", "weight": -1}]);
    assert!(no(&mut s, json!({"families": heavy, "host": ground, "density": 1})).contains("`weight`"));
    assert!(no(&mut s, json!({"families": chairs(), "boundary": [[0, 0], [1000, 0]], "density": 1})).contains("three corners"));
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

/// A wall's profile as `[along, up]` corners, and its base offset.
fn shape_of(s: &mut Session, wall: &Value) -> (Vec<(f64, f64)>, f64) {
    let e = element(s, "wall", wall);
    let ring = e["profile"][0].as_array().map(|a| a.iter().map(|q| (num(&q[0]), num(&q[1]))).collect()).unwrap_or_default();
    (ring, num(&e["base_offset"]))
}

#[test]
fn a_retaining_wall_top_follows_the_ground_and_steps() {
    let mut s = Session::new();
    let ground = slope_east(&mut s);
    // Up the slope (0.2 x): its top 1 m over the ground all along, its bottom on it. One wall, a parallelogram.
    let r = run(&mut s, "retaining_wall", json!({"host": ground, "line": [[0, 5000], [10000, 5000]], "top_offset": 1000}));
    assert_eq!((r["walls"].as_array().map(Vec::len), r["railings"].as_array().map(Vec::len)), (Some(1), Some(0)), "{r}");
    assert_eq!(r["runs"], json!([{"wall": r["walls"][0], "from": [0.0, 5000.0], "to": [10000.0, 5000.0], "base": 0.0, "top": 3000.0}]));
    let (ring, base) = shape_of(&mut s, &r["walls"][0]);
    assert_eq!((ring, base), (vec![(0.0, 0.0), (10000.0, 2000.0), (10000.0, 3000.0), (0.0, 1000.0)], 0.0));
    run(&mut s, "undo", json!({}));
    assert!(all(&mut s, "wall").is_empty());
    // Stepped in four runs of 2.5 m: each top 1 m over the highest ground beside it; the bottom still on the ground.
    let r = run(&mut s, "retaining_wall", json!({"line": [[0, 5000], [10000, 5000]], "step": 2500, "top_offset": 1000}));
    assert_eq!(all(&mut s, "wall").len(), 1);
    let tops: Vec<(f64, f64)> =
        r["runs"].as_array().map(|a| a.iter().map(|l| (num(&l["base"]), num(&l["top"]))).collect()).unwrap_or_default();
    assert_eq!(tops, vec![(0.0, 1500.0), (500.0, 2000.0), (1000.0, 2500.0), (1500.0, 3000.0)], "{r}");
    let (ring, base) = shape_of(&mut s, &r["walls"][0]);
    let steps = vec![
        (0.0, 0.0),
        (10000.0, 2000.0),
        (10000.0, 3000.0),
        (7500.0, 3000.0),
        (7500.0, 2500.0),
        (5000.0, 2500.0),
        (5000.0, 2000.0),
        (2500.0, 2000.0),
        (2500.0, 1500.0),
        (0.0, 1500.0),
    ];
    assert_eq!((ring, base), (steps, 0.0));
    run(&mut s, "undo", json!({}));
    // The bottom stepped with the top, dug in 300, tops at whole metres, a railing along each run.
    let p = json!({"line": [[0, 5000], [10000, 5000]], "step": 2500, "top_offset": 1000, "bottom": "stepped", "embed": 300, "round": 1000, "railing": true});
    let r = run(&mut s, "retaining_wall", p);
    let runs: Vec<(f64, f64)> =
        r["runs"].as_array().map(|a| a.iter().map(|l| (num(&l["base"]), num(&l["top"]))).collect()).unwrap_or_default();
    assert_eq!(runs, vec![(-300.0, 2000.0), (200.0, 2000.0), (700.0, 3000.0), (1200.0, 3000.0)], "{r}");
    let (ring, base) = shape_of(&mut s, &r["walls"][0]);
    assert_eq!(base, -300.0);
    assert_eq!(
        &ring[..8],
        &[
            (0.0, 0.0),
            (2500.0, 0.0),
            (2500.0, 500.0),
            (5000.0, 500.0),
            (5000.0, 1000.0),
            (7500.0, 1000.0),
            (7500.0, 1500.0),
            (10000.0, 1500.0)
        ]
    );
    assert_eq!(&ring[8..], &[(10000.0, 3300.0), (5000.0, 3300.0), (5000.0, 2300.0), (0.0, 2300.0)]);
    assert_eq!(r["railings"].as_array().map(Vec::len), Some(4), "{r}");
    assert_eq!(num(&element(&mut s, "railing", &r["railings"][3])["base_offset"]), 3000.0);
    run(&mut s, "undo", json!({}));
    // The bottom straight, 500 under the lowest ground of the whole wall.
    let p = json!({"line": [[2000, 5000], [8000, 5000]], "step": 3000, "top_offset": 200, "bottom": "straight", "embed": 500});
    let r = run(&mut s, "retaining_wall", p);
    let (ring, base) = shape_of(&mut s, &r["walls"][0]);
    assert_eq!(
        (ring, base),
        (vec![(0.0, 0.0), (6000.0, 0.0), (6000.0, 1900.0), (3000.0, 1900.0), (3000.0, 1300.0), (0.0, 1300.0)], -100.0)
    );
    assert_eq!(r["runs"][0]["base"], -100.0, "{r}");
    assert_eq!(r["footings"], json!([]), "{r}");
}

#[test]
fn a_retaining_wall_with_a_stepped_bottom_takes_a_footing_under_each_run() {
    let mut s = Session::new();
    slope_east(&mut s);
    let kind = "Strip 600 x 300";
    // One wall of two level runs of 3 m: a footing under each run, its top on that run's base.
    let p =
        json!({"line": [[2000, 5000], [8000, 5000]], "step": 3000, "top_offset": 200, "bottom": "stepped", "embed": 500, "footing": kind});
    let r = run(&mut s, "retaining_wall", p);
    let runs = r["runs"].as_array().cloned().unwrap_or_default();
    assert_eq!((r["walls"].as_array().map(Vec::len), runs.len(), r["footings"].as_array().map(Vec::len)), (Some(1), 2, Some(2)), "{r}");
    for (told, footing) in runs.iter().zip(r["footings"].as_array().into_iter().flatten()) {
        let f = element(&mut s, "stripfooting", footing);
        assert_eq!(
            (f["start"].clone(), f["end"].clone(), num(&f["offset"])),
            (told["from"].clone(), told["to"].clone(), num(&told["base"])),
            "{f}"
        );
    }
    assert!(num(&runs[0]["base"]) < num(&runs[1]["base"]), "the bases step up the slope: {runs:?}");
    run(&mut s, "undo", json!({}));
    assert!(all(&mut s, "wall").is_empty() && all(&mut s, "stripfooting").is_empty());
}

#[test]
fn a_retaining_wall_with_a_straight_bottom_takes_a_footing_under_it() {
    let mut s = Session::new();
    slope_east(&mut s);
    let kind = "Strip 600 x 300";
    // Two legs: a footing under each, its top on the wall's base, 500 under the lowest ground of its own wall.
    let p = json!({"line": [[2000, 5000], [8000, 5000], [8000, 9000]], "step": 3000, "top_offset": 200, "bottom": "straight", "embed": 500, "footing": kind});
    let r = run(&mut s, "retaining_wall", p);
    assert_eq!((r["walls"].as_array().map(Vec::len), r["footings"].as_array().map(Vec::len)), (Some(2), Some(2)), "{r}");
    let footings = all(&mut s, "stripfooting");
    assert_eq!(footings.len(), 2);
    let first = element(&mut s, "stripfooting", &r["footings"][0]);
    assert_eq!(
        (first["type"].clone(), num(&first["offset"]), first["start"].clone(), first["end"].clone()),
        (json!(kind), -100.0, json!([2000.0, 5000.0]), json!([8000.0, 5000.0])),
        "{first}"
    );
    // The second leg runs along the contour at x 8 m: the ground beside its lower face, 100 down the slope, is 1580.
    assert_eq!(num(&element(&mut s, "stripfooting", &r["footings"][1])["offset"]), 1080.0);
    // One Undo takes walls and footings back.
    run(&mut s, "undo", json!({}));
    assert!(all(&mut s, "wall").is_empty() && all(&mut s, "stripfooting").is_empty());
    let no = |s: &mut Session, p: Value| refused(s, "retaining_wall", p);
    let line = json!([[2000, 5000], [8000, 5000]]);
    assert!(no(&mut s, json!({"line": line, "top_offset": 200, "footing": kind})).contains("straight or a stepped bottom"));
    assert!(
        no(&mut s, json!({"line": line, "top_offset": 200, "bottom": "straight", "footing": "Raft"}))
            .contains("no strip footing type `Raft`")
    );
    assert!(no(&mut s, json!({"line": line, "top_offset": 200, "bottom": "straight", "footing": 3})).contains("`footing`"));
}

#[test]
fn a_retaining_wall_shapes_walls_that_are_there_and_reads_a_break_in_the_ground() {
    let mut s = Session::new();
    let ground = slope_east(&mut s);
    // Walls that are there keep their ids, their types and their levels; one Undo takes their shapes back.
    run(&mut s, "type", json!({"category": "wall", "name": "Retaining", "thickness": 300}));
    let drawn = run(&mut s, "wall", json!({"points": [[0, 8000], [5000, 8000], [5000, 9000]], "type": "Retaining"}));
    let r = run(&mut s, "retaining_wall", json!({"walls": drawn["ids"], "step": 2500, "top_offset": 800, "bottom": "stepped"}));
    assert_eq!(r["walls"], drawn["ids"], "{r}");
    assert_eq!(all(&mut s, "wall").len(), 2);
    assert_eq!(r["runs"].as_array().map(Vec::len), Some(3), "{r}");
    let made = element(&mut s, "wall", &drawn["ids"][0]);
    assert_eq!((made["type"].clone(), num(&made["base_offset"])), (json!("Retaining"), 0.0), "{made}");
    // The second run, from 2.5 m to 5 m: on the ground at 500, its top 800 over the ground at 5 m (and 150 more, the
    // wall's own half thickness up the slope... which runs across this wall, so not at all).
    assert_eq!((num(&r["runs"][1]["base"]), num(&r["runs"][1]["top"])), (500.0, 1800.0), "{r}");
    run(&mut s, "undo", json!({}));
    assert!(element(&mut s, "wall", &drawn["ids"][0])["profile"].is_null());
    // A sub-division raised 400 is a jump in the ground: the wall's top and bottom jump with it.
    run(&mut s, "subdivide", json!({"id": ground, "boundary": [[4000, 0], [6000, 0], [6000, 4000], [4000, 4000]], "offset": 400}));
    let r = run(&mut s, "retaining_wall", json!({"line": [[2000, 2000], [8000, 2000]], "top_offset": 500, "embed": 100}));
    let (ring, base) = shape_of(&mut s, &r["walls"][0]);
    assert_eq!(base, 300.0);
    let bottom = [(0.0, 0.0), (2000.0, 400.0), (2000.0, 800.0), (4000.0, 1200.0), (4000.0, 800.0), (6000.0, 1200.0)];
    assert_eq!(&ring[..6], &bottom[..]);
    let top: Vec<(f64, f64)> = bottom.iter().rev().map(|q| (q.0, q.1 + 600.0)).collect();
    assert_eq!(&ring[6..], &top[..]);
}

#[test]
fn a_retaining_wall_refuses_what_it_cannot_follow() {
    let mut s = Session::new();
    let no = |s: &mut Session, p: Value| refused(s, "retaining_wall", p);
    let line = json!([[0, 5000], [10000, 5000]]);
    assert!(no(&mut s, json!({"line": line, "top_offset": 1000})).contains("no ground"));
    slope_east(&mut s);
    // On the ground and no higher, it has no height.
    assert!(no(&mut s, json!({"line": line})).contains("no height"));
    assert!(no(&mut s, json!({"line": [[0, 5000]], "top_offset": 1000})).contains("2 points"));
    assert!(no(&mut s, json!({"line": line, "top_offset": 1000, "step": 5})).contains("`step`"));
    assert!(no(&mut s, json!({"line": line, "top_offset": 1000, "embed": -5})).contains("`embed`"));
    assert!(no(&mut s, json!({"line": line, "top_offset": 1000, "bottom": "stepped"})).contains("give `step`"));
    assert!(no(&mut s, json!({"line": line, "top_offset": 1000, "bottom": "deep"})).contains("ground, stepped or straight"));
    assert!(no(&mut s, json!({"line": line, "top_offset": 1000, "round": 500})).contains("give `step`"));
    assert!(no(&mut s, json!({"line": line, "top_offset": 1000, "railing": true})).contains("give `step`"));
    assert!(no(&mut s, json!({"line": [[5000, 5000], [15000, 5000]], "top_offset": 1000})).contains("leaves the ground"));
    assert!(no(&mut s, json!({"line": line, "top_offset": 1000, "step": 2000, "railing": 3})).contains("`railing`"));
    assert!(no(&mut s, json!({"line": line, "top_offset": 1000, "type": "Hedge"})).contains("Hedge"));
    // Walls to shape: straight, with nothing in them, and not a line as well.
    let wall = run(&mut s, "wall", json!({"points": [[1000, 2000], [6000, 2000]]}))["ids"][0].clone();
    assert!(no(&mut s, json!({"walls": [wall], "line": [[0, 0], [1000, 0]], "top_offset": 1000})).contains("`line`"));
    assert!(no(&mut s, json!({"walls": [], "top_offset": 1000})).contains("`walls`"));
    assert!(no(&mut s, json!({"walls": [wall], "top_offset": 1000, "type": "Generic - 200mm"})).contains("keep their own"));
    run(&mut s, "door", json!({"wall": wall, "offset": 2000}));
    assert!(no(&mut s, json!({"walls": [wall], "top_offset": 1000})).contains("door or a window"));
    let curved = run(&mut s, "wall", json!({"points": [[1000, 4000], [6000, 4000]], "arc": 90}))["ids"][0].clone();
    assert!(no(&mut s, json!({"walls": [curved], "top_offset": 1000})).contains("curved"));
    let ground = all(&mut s, "toposolid")[0]["id"].clone();
    assert!(no(&mut s, json!({"walls": [ground], "top_offset": 1000})).contains("not a wall"));
}
