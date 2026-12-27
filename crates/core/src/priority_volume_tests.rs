//! Volumes, weights and takeoffs in a project whose elements cut each other by material: a place two elements share is counted
//! once, for the one that keeps it. Each number is worked out here by hand, from the boxes that overlap.

use serde_json::{Value, json};

use crate::element_json;
use crate::engine::Session;
use crate::face_void_tests::{id_of, run};
use crate::ids::Id;

fn layer(f: &str, m: &str, t: f64) -> Value {
    json!({"function": f, "material": m, "thickness": t})
}

/// A project with a wall of 15 + 200 + 15 (plaster, concrete, plaster), a brick one of the same, and a slab of 20 of tile on 60 of
/// screed on 200 of concrete.
fn session() -> Session {
    let mut s = Session::new();
    for (name, core) in [("Core", "Concrete"), ("Masonry", "Brick")] {
        let layers = [layer("finish", "Plaster", 15.0), layer("structure", core, 200.0), layer("finish", "Plaster", 15.0)];
        run(&mut s, "type", json!({"category": "wall", "name": name, "layers": layers}));
    }
    let layers = [layer("finish", "Ceramic tile", 20.0), layer("substrate", "Screed", 60.0), layer("structure", "Concrete", 200.0)];
    run(&mut s, "type", json!({"category": "floor", "name": "Slab", "layers": layers}));
    s
}

fn on(s: &mut Session, on: bool) {
    run(s, "material_priorities", json!({"on": on}));
}

fn wall(s: &mut Session, t: &str, [a, b]: [[f64; 2]; 2]) -> Id {
    run(s, "wall", json!({"points": [a, b], "type": t, "height": 3000}))["ids"][0].as_u64().unwrap()
}

fn volume(s: &Session, id: Id) -> f64 {
    element_json(&s.model, id)["volume_m3"].as_f64().unwrap()
}

/// (area, volume) of `material` in a takeoff by material.
fn taken(s: &mut Session, material: &str) -> (f64, f64) {
    let r = run(s, "takeoff", json!({"name": "T", "by": "material"}));
    let rows = r["rows"].as_array().unwrap().clone();
    let row = rows.iter().find(|r| r["material"] == material).unwrap_or_else(|| panic!("{material}: {r}"));
    (row["area_m2"].as_f64().unwrap(), row["volume_m3"].as_f64().unwrap())
}

#[track_caller]
fn near(got: f64, want: f64) {
    assert!((got - want).abs() < 0.0015, "{got} isn't {want}");
}

/// A 300 square concrete column up through the slab keeps its concrete; each layer of the slab is less it.
#[test]
fn a_slab_is_less_the_column_that_goes_through_it() {
    let mut s = session();
    let slab =
        id_of(&run(&mut s, "floor", json!({"boundary": [[0, 0], [6000, 0], [6000, 4000], [0, 4000]], "type": "Slab", "offset": 1000})));
    run(&mut s, "type", json!({"category": "column", "name": "C300", "width": 300, "depth": 300, "material": "Concrete"}));
    let col = id_of(&run(&mut s, "column", json!({"at": [3000, 2000], "type": "C300", "height": 3000})));
    let (whole, own) = (24.0 * 0.28, 0.09 * 3.0);
    near(volume(&s, slab), whole);
    on(&mut s, true);
    near(volume(&s, slab), whole - 0.09 * 0.28);
    near(volume(&s, col), own);
    for (material, t) in [("Ceramic tile", 0.02), ("Screed", 0.06), ("Concrete", 0.2)] {
        let (area, volume) = taken(&mut s, material);
        near(area, 23.91);
        near(volume, 23.91 * t);
    }
    // Weaker than the screed, the column is less it: a finish of the slab gets nothing for it.
    run(&mut s, "material", json!({"name": "Mortar", "priority": 300}));
    run(&mut s, "type", json!({"category": "column", "name": "C300", "width": 300, "depth": 300, "material": "Mortar"}));
    near(volume(&s, slab), whole - 0.09 * 0.02);
    near(volume(&s, col), own - 0.09 * 0.26);
    on(&mut s, false);
    near(volume(&s, slab), whole);
}

/// A beam under a slab, between two columns: whoever holds the concrete, it adds up to what stands there once.
#[test]
fn concrete_that_meets_is_counted_once() {
    let mut s = session();
    run(&mut s, "type", json!({"category": "column", "name": "C300", "width": 300, "depth": 300, "material": "Concrete"}));
    run(&mut s, "type", json!({"category": "beam", "name": "B", "width": 300, "depth": 600, "material": "Concrete"}));
    run(&mut s, "type", json!({"category": "floor", "name": "Bare", "layers": [layer("structure", "Concrete", 200.0)]}));
    let slab = id_of(&run(
        &mut s,
        "floor",
        json!({"boundary": [[0, 0], [6000, 0], [6000, 4000], [0, 4000]], "type": "Bare", "offset": 3000, "structural": true}),
    ));
    let cols: Vec<Id> =
        [1000, 5000].iter().map(|x| id_of(&run(&mut s, "column", json!({"at": [x, 2000], "type": "C300", "height": 3000})))).collect();
    let beam =
        run(&mut s, "beam", json!({"points": [[1000, 2000], [5000, 2000]], "type": "B", "offset": 3000}))["ids"][0].as_u64().unwrap();
    let top = s.model.run_geom(s.model.elements.get(beam).unwrap()).unwrap().z_span().1;
    near(top, 3000.0);
    on(&mut s, true);
    near(volume(&s, cols[0]), 0.09 * 3.0);
    // From column to column, which are stronger, up into the slab, which isn't.
    near(volume(&s, beam), 0.18 * 3.7);
    near(volume(&s, slab), 24.0 * 0.2 - 0.09 * 0.2 * 2.0 - 0.3 * 0.2 * 3.7);
    let all: f64 = [slab, beam, cols[0], cols[1]].iter().map(|id| volume(&s, *id)).sum();
    near(all, 24.0 * 0.2 + 2.0 * 0.09 * 2.8 + 0.3 * 0.4 * 3.7);
    // The command and a schedule say what the elements do.
    let q = run(&mut s, "quantities", json!({}));
    near(q["total"]["volume_m3"].as_f64().unwrap(), all);
    let r = run(&mut s, "schedule", json!({"name": "V", "category": "floor", "fields": ["Volume"]}));
    near(r["rows"][0][0].as_f64().unwrap(), volume(&s, slab));
}

/// A masonry wall on a concrete one's side runs on through its plaster, which it takes; concrete keeps all of its own.
#[test]
fn a_layer_that_runs_on_gains_what_the_plaster_it_goes_through_loses() {
    let mut s = session();
    let through = wall(&mut s, "Core", [[0.0, 0.0], [6000.0, 0.0]]);
    let stem = wall(&mut s, "Masonry", [[3000.0, 0.0], [3000.0, 4000.0]]);
    let before = (volume(&s, through), volume(&s, stem));
    let plaster = taken(&mut s, "Plaster").1;
    let brick = taken(&mut s, "Brick").1;
    on(&mut s, true);
    let bite = 0.2 * 0.015 * 3.0;
    near(volume(&s, through), before.0 - bite);
    near(volume(&s, stem), before.1 + bite);
    near(taken(&mut s, "Brick").1, brick + bite);
    near(taken(&mut s, "Plaster").1, plaster - bite);
    // The IFC's net volumes are these, and no gross is less than its net.
    let ifc = crate::ifc::export(&s.model);
    let all = |name: &str| -> Vec<f64> {
        let of = |l: &str| l.rsplit(',').nth(1).and_then(|v| v.trim_end_matches('.').parse::<f64>().ok());
        ifc.lines().filter(|l| l.contains(&format!("IFCQUANTITYVOLUME('{name}'"))).filter_map(of).collect()
    };
    let (gross, net) = (all("GrossVolume"), all("NetVolume"));
    assert_eq!((gross.len(), net.len()), (2, 2), "{gross:?} {net:?}");
    for (g, n, id) in [(gross[0], net[0], through), (gross[1], net[1], stem)] {
        near(n, volume(&s, id));
        assert!(g >= n, "{g} {n}");
    }
}

/// What an element weighs is what stands of its layers.
#[test]
fn a_weight_is_of_what_stands() {
    let mut s = session();
    run(&mut s, "material", json!({"name": "Concrete", "density": 2400}));
    run(&mut s, "material", json!({"name": "Hard", "density": 1000, "priority": 990}));
    run(&mut s, "type", json!({"category": "column", "name": "C500", "width": 500, "depth": 500, "material": "Hard"}));
    run(&mut s, "type", json!({"category": "floor", "name": "Bare", "layers": [layer("structure", "Concrete", 200.0)]}));
    let slab =
        id_of(&run(&mut s, "floor", json!({"boundary": [[0, 0], [5000, 0], [5000, 2000], [0, 2000]], "type": "Bare", "offset": 1000})));
    run(&mut s, "column", json!({"at": [2000, 1000], "type": "C500", "height": 3000}));
    let weight = |s: &Session| element_json(&s.model, slab)["weight_kg"].as_f64().unwrap();
    assert!((weight(&s) - 4800.0).abs() < 0.1, "{}", weight(&s));
    on(&mut s, true);
    assert!((weight(&s) - 4680.0).abs() < 0.1, "{}", weight(&s));
    let r = run(&mut s, "takeoff", json!({"name": "M", "by": "layer"}));
    assert!((r["rows"][0]["mass_kg"].as_f64().unwrap() - 4680.0).abs() < 0.1, "{r}");
}

/// Saved, closed and opened, the numbers are the same; undone, they are as before.
#[test]
fn the_volumes_come_back_with_the_file_and_go_with_undo() {
    let mut s = session();
    let slab =
        id_of(&run(&mut s, "floor", json!({"boundary": [[0, 0], [6000, 0], [6000, 4000], [0, 4000]], "type": "Slab", "offset": 1000})));
    run(&mut s, "column", json!({"at": [3000, 2000], "height": 3000}));
    let off = volume(&s, slab);
    on(&mut s, true);
    let cut = volume(&s, slab);
    assert!(cut < off - 0.01, "{cut} {off}");
    let path = std::env::temp_dir().join(format!("bimcraft-priority-volumes-{}.bimc", std::process::id()));
    run(&mut s, "save", json!({"path": path.to_string_lossy()}));
    let mut again = Session::new();
    run(&mut again, "open", json!({"path": path.to_string_lossy()}));
    std::fs::remove_file(&path).unwrap();
    near(volume(&again, slab), cut);
    run(&mut s, "undo", json!({}));
    near(volume(&s, slab), off);
}

/// What overlaps nothing is the same number to the last digit, whatever its shape.
#[test]
fn what_nothing_overlaps_keeps_its_own_number() {
    let mut s = session();
    let round = json!({"category": "column", "name": "Round", "width": 400, "round": true, "material": "Concrete"});
    run(&mut s, "type", round);
    wall(&mut s, "Core", [[0.0, 0.0], [3000.0, 0.0]]);
    run(&mut s, "wall", json!({"points": [[0, 3000], [3000, 3000]], "arc": 60, "type": "Masonry", "height": 2500}));
    run(&mut s, "door", json!({"at": [1500, 0]}));
    run(&mut s, "column", json!({"at": [9000, 0], "type": "Round", "height": 3000}));
    run(&mut s, "beam", json!({"points": [[9000, 5000], [12000, 7000]]}));
    run(
        &mut s,
        "floor",
        json!({"boundary": [[20000, 0], [26000, 0], [26000, 4000], [20000, 4000]], "type": "Slab", "slope": 5, "arrow": [[20000, 2000], [26000, 2000]]}),
    );
    let told = |s: &mut Session| {
        let all: Vec<Value> =
            s.model.elements.iter().map(|(id, _)| *id).collect::<Vec<_>>().iter().map(|id| element_json(&s.model, *id)).collect();
        (all, run(s, "takeoff", json!({"name": "T", "by": "layer"}))["rows"].clone())
    };
    let off = told(&mut s);
    on(&mut s, true);
    let now = told(&mut s);
    for (a, b) in off.0.iter().zip(&now.0) {
        for key in ["volume_m3", "area_m2", "formwork_m2"] {
            assert_eq!(a.get(key), b.get(key), "{key} of {a}");
        }
    }
    assert_eq!(off.1, now.1);
}

/// Whatever overlaps whatever, the two together lose what they share and no more, and no layer is less than nothing.
#[test]
fn two_of_any_kind_lose_what_they_share_once() {
    use crate::view3d::weave_tests::{KINDS, put, session};
    let shared = |s: &Session, a: Id, b: Id| -> f64 {
        let skins = |id: Id| crate::view3d::weave::skins(&s.model, id, s.model.elements.get(id).unwrap(), (None, None, None));
        let mut meter = crate::csg::Meter::default();
        let mut sum = 0.0;
        for x in skins(a).iter() {
            for y in skins(b).iter() {
                let left = crate::csg::subtract(&x.tris, &y.tris, &mut meter).unwrap();
                sum += crate::clash::volume(&x.tris, [0.0; 3]) - crate::clash::volume(&left, [0.0; 3]);
            }
        }
        sum
    };
    let mut wrong = Vec::new();
    for (i, a) in KINDS.iter().enumerate() {
        for b in &KINDS[i + 1..] {
            let mut s = session();
            on(&mut s, true);
            let (x, y) = (put(&mut s, a), put(&mut s, b));
            let lost: f64 =
                [x, y].iter().flat_map(|id| crate::view3d::weave::changes(&s.model, *id).values().copied().collect::<Vec<_>>()).sum();
            let both = shared(&s, x, y);
            if (lost + both).abs() > both.max(1e6) * 0.002 + 5e3 {
                wrong.push(format!("{a} and {b} share {both:.0} and change by {lost:.0}"));
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
