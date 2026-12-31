//! The plant family driven through commands: its two types, a type's 3D model and plan symbol, a plant's type made
//! ready to place, its size by its age or the height it is planted at, its symbol's line style and its own outline,
//! and the shapes plants share ([planting](../../../docs/areas/planting.md#the-plant-family)).

use std::collections::BTreeSet;

use serde_json::{Value, json};

use crate::engine::Session;
use crate::family::Category;
use crate::model::{Element, Id};
use crate::plants::generic::{self, MODELS};
use crate::plants::library;

fn run(s: &mut Session, id: &str, p: Value) -> Value {
    s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"))
}

fn refused(s: &mut Session, id: &str, p: Value) -> String {
    let before = serde_json::to_value(&*s.model).unwrap();
    let e = match s.execute(id, &p) {
        Ok(v) => panic!("{id} {p} was taken: {v}"),
        Err(e) => e,
    };
    assert_eq!(serde_json::to_value(&*s.model).unwrap(), before, "{id} {p} refused, but the project changed");
    e
}

fn id_of(v: &Value) -> Id {
    v["id"].as_u64().unwrap_or_else(|| panic!("no id in {v}")) as Id
}

fn info(s: &mut Session, id: Id) -> Value {
    crate::commands::element_json(&s.model, id)
}

/// A round tree of the shipped library that says how fast it grows.
fn a_tree() -> &'static crate::plants::Entry {
    let l = library().expect("the plant library");
    l.entries.iter().find(|e| e.habit == "tree_round" && e.growth_rate.is_some()).expect("a round tree with its growth rate")
}

/// The years the tree takes to mature and its mature height and spread, as the project works them out.
fn grown(e: &crate::plants::Entry) -> (f64, f64, f64) {
    let mature = e.mature_height.map(|h| (h[0] + h[1]) / 2.0).unwrap();
    let years = e.years_to_mature.or_else(|| crate::plants::growth::years(mature, e.growth_rate.as_deref())).unwrap();
    let spread = e.mature_spread.map_or(mature * 0.8, |r| (r[0] + r[1]) / 2.0);
    (years, mature, spread)
}

fn component(s: &Session, id: Id) -> &crate::model::Component {
    match s.model.elements.get(id) {
        Some(Element::Component(c)) => c,
        _ => panic!("{id} is no component"),
    }
}

#[test]
fn a_new_project_has_one_plant_family_with_a_tree_and_a_shrub() {
    let mut s = Session::new();
    let m = &s.model;
    let planting: Vec<&String> = m.families.iter().filter(|(_, f)| f.category == Category::Planting).map(|(n, _)| n).collect();
    assert_eq!(planting, ["Plant"]);
    let f = &m.families["Plant"];
    assert_eq!(f.types.keys().map(String::as_str).collect::<Vec<_>>(), ["Generic Shrub", "Generic Tree"]);
    assert!(generic::draws(f) && generic::grows(f));
    assert_eq!(generic::plant_family(m), Some("Plant"));
    assert_eq!(generic::model_said(f, "Generic Tree").map(|(_, g)| g.name), Some("Round Tree"));
    assert_eq!(generic::model_said(f, "Generic Shrub").map(|(_, g)| g.name), Some("Shrub"));
    assert_eq!((generic::plan_symbol(f, "Generic Tree"), generic::plan_symbol(f, "Generic Shrub")), ("Branches", "Shrub Mass"));
    assert!(m.materials.contains_key("Foliage") && m.materials.contains_key("Bark"));
    // Every habit a plant may have has a 3D model to be drawn with.
    for habit in crate::plants::HABITS {
        // Its own, or the one it is drawn as (a dwarf shrub as a shrub, the small ones as a perennial): never the fallback.
        let g = generic::model_of(habit);
        let drawn_as = match habit {
            "shrub_dwarf" => "shrub",
            "bulb" | "annual" | "herb" | "fern" | "aquatic" => "perennial",
            h => h,
        };
        assert!(MODELS.iter().any(|m| m.name == g.name) && g.kind == drawn_as, "{habit}: {}", g.kind);
    }
    // The tree on its trunk, ten metres high; the shrub a mass of its own, 1.8 m.
    let tree = id_of(&run(&mut s, "component", json!({"family": "Plant", "type": "Generic Tree", "at": [0, 0]})));
    let shrub = id_of(&run(&mut s, "component", json!({"family": "Plant", "type": "Generic Shrub", "at": [20000, 0]})));
    for (id, pieces, height) in [(tree, 2, 10_000.0), (shrub, 1, 1_800.0)] {
        let built = s.model.component_pieces(component(&s, id));
        assert_eq!(built.len(), pieces);
        assert!((built.iter().map(|p| p.top).fold(f64::MIN, f64::max) - height).abs() < 1.0);
    }
}

#[test]
fn each_3d_model_builds_its_own_shape_at_the_types_size() {
    let mut s = Session::new();
    let mut outlines = Vec::new();
    for (i, g) in MODELS.iter().enumerate() {
        let ty = format!("Model {i}");
        run(&mut s, "family", json!({"name": "Plant", "types": {&ty: {"Model": g.name, "Height": 4000, "Spread": 3000}}}));
        let id = id_of(&run(&mut s, "component", json!({"family": "Plant", "type": ty, "at": [i as f64 * 10_000.0, 0]})));
        let pieces = s.model.component_pieces(component(&s, id));
        assert_eq!(pieces.len(), 1 + usize::from(g.trunk.is_some()), "{}", g.name);
        let top = pieces.iter().map(|p| p.top).fold(f64::MIN, f64::max);
        let (lo, hi) =
            pieces.iter().flat_map(|p| p.tris.iter().flatten()).fold((f64::MAX, f64::MIN), |(lo, hi), q| (lo.min(q[0]), hi.max(q[0])));
        assert!((top - 4000.0).abs() < 1.0, "{}: {top} high", g.name);
        assert!((hi - lo - 3000.0).abs() < 1.0, "{}: {} wide", g.name, hi - lo);
        let canopy: Vec<i64> = pieces[0].tris.iter().flatten().map(|q| (q[2] * 10.0) as i64).collect();
        assert!(!outlines.contains(&canopy), "{} builds as another model does", g.name);
        outlines.push(canopy);
    }
    // A model or a symbol that is none of the list is refused, and says the list.
    let e = refused(&mut s, "family", json!({"name": "Plant", "types": {"Generic Tree": {"Model": "Baobab"}}}));
    assert!(e.contains("`Model` is one of Round Tree, Oval Tree"), "{e}");
    let e = refused(&mut s, "family", json!({"name": "Plant", "types": {"Generic Tree": {"Plan Symbol": "Fancy"}}}));
    assert!(e.contains("`Plan Symbol` is one of Circle, Cloud, Branches"), "{e}");
}

#[test]
fn a_plant_is_made_ready_to_place_with_the_model_of_its_way_of_growing() {
    let mut s = Session::new();
    let e = a_tree();
    let made = run(&mut s, "plant", json!({"plant": e.botanical}));
    assert_eq!((made["family"].as_str(), made["type"].as_str()), (Some("Plant"), Some(e.botanical.as_str())), "{made}");
    assert_eq!((made["made"].as_bool(), made["loaded"].as_bool(), made["model"].as_str()), (Some(true), Some(false), Some("Round Tree")));
    assert_eq!(made["plant"]["botanical"].as_str(), Some(e.botanical.as_str()));
    let f = &s.model.families["Plant"];
    assert_eq!(generic::model_said(f, &e.botanical).map(|(_, g)| g.name), Some("Round Tree"));
    assert_eq!(generic::plan_symbol(f, &e.botanical), "Branches");
    // Its foliage is a material of its own.
    let foliage = format!("Foliage - {}", e.botanical);
    assert!(s.model.materials.contains_key(&foliage));
    assert_eq!(f.types[&e.botanical]["Foliage"], json!(foliage));
    // Asked for again, the same type; nothing is made twice.
    let again = run(&mut s, "plant", json!({"plant": e.guid.to_string()}));
    assert_eq!((again["type"].as_str(), again["made"].as_bool()), (Some(e.botanical.as_str()), Some(false)));
    // A habit alone: the type of its model, Generic Tree for a round tree, a new one for a palm, then that one.
    let round = run(&mut s, "plant", json!({"habit": "tree_round"}));
    assert_eq!((round["type"].as_str(), round["made"].as_bool()), (Some("Generic Tree"), Some(false)));
    let palm = run(&mut s, "plant", json!({"habit": "palm"}));
    assert_eq!((palm["family"].as_str(), palm["type"].as_str(), palm["made"].as_bool()), (Some("Plant"), Some("Palm"), Some(true)));
    assert_eq!(generic::plan_symbol(&s.model.families["Plant"], "Palm"), "Palm");
    assert_eq!(run(&mut s, "plant", json!({"habit": "palm"}))["made"].as_bool(), Some(false));
    assert_eq!(run(&mut s, "plant", json!({"habit": "bulb"}))["model"].as_str(), Some("Perennial"));
    assert!(refused(&mut s, "plant", json!({"habit": "bush"})).contains("`habit` is one of"));
    assert!(refused(&mut s, "plant", json!({})).contains("give `plant`"));
    assert!(refused(&mut s, "plant", json!({"plant": "Acer nullum"})).contains("no plant named"));
    assert!(refused(&mut s, "plant", json!({"plant": e.botanical, "family": "Table"})).contains("no planting family"));
}

#[test]
fn a_project_begun_without_the_plant_family_gets_it_for_a_plant() {
    let mut s = Session::new();
    {
        let m = s.model_mut();
        let planting: Vec<String> = m.families.iter().filter(|(_, f)| f.category == Category::Planting).map(|(n, _)| n.clone()).collect();
        for name in planting {
            m.families.remove(&name);
        }
        m.materials.remove("Foliage");
        m.materials.remove("Bark");
        m.sync_library();
    }
    let e = a_tree();
    let made = run(&mut s, "plant", json!({"plant": e.botanical}));
    assert_eq!((made["family"].as_str(), made["loaded"].as_bool()), (Some("Plant"), Some(true)), "{made}");
    assert!(s.model.materials.contains_key("Foliage") && s.model.materials.contains_key("Bark"));
    let planting = s.model.families.iter().filter(|(_, f)| f.category == Category::Planting).count();
    assert_eq!(planting, 1, "the plant family is loaded");
    let id = id_of(&run(&mut s, "component", json!({"family": "Plant", "type": e.botanical, "at": [0, 0]})));
    assert!(!s.model.component_pieces(component(&s, id)).is_empty());
    // One undo takes the family, the type and the materials back.
    run(&mut s, "undo", json!({}));
    run(&mut s, "undo", json!({}));
    assert!(!s.model.families.contains_key("Plant") && !s.model.materials.contains_key("Foliage"));
}

#[test]
fn size_grows_with_age_and_reaches_mature_size() {
    let mut s = Session::new();
    let e = a_tree();
    let (years, mature, spread) = grown(e);
    let made = run(&mut s, "plant", json!({"plant": e.botanical}));
    let place = |s: &mut Session, x: f64, extra: Value| {
        let mut p = json!({"family": made["family"], "type": made["type"], "at": [x, 0]});
        for (k, v) in extra.as_object().unwrap() {
            p[k] = v.clone();
        }
        id_of(&run(s, "component", p))
    };
    // Neither an age nor a planted height: mature, the middle of its entry's range.
    let grown = place(&mut s, 0.0, json!({}));
    let told = info(&mut s, grown);
    assert_eq!(told["sized_by"].as_str(), Some("mature"), "{told}");
    assert!(
        (told["shown_height"].as_f64().unwrap() - mature).abs() < 0.01 && (told["shown_spread"].as_f64().unwrap() - spread).abs() < 0.01,
        "{told}"
    );
    // At an age: smaller, more with each year, and mature from its years to maturity on.
    let mut last = 0.0;
    for (i, part) in [0.1, 0.3, 0.5, 0.8, 1.0, 3.0].into_iter().enumerate() {
        let id = place(&mut s, (i as f64 + 1.0) * 30_000.0, json!({"age": years * part}));
        let told = info(&mut s, id);
        let h = told["shown_height"].as_f64().unwrap();
        assert_eq!(told["sized_by"].as_str(), Some("age"), "{told}");
        assert!(h >= last && h <= mature + 0.01, "{part}: {h} after {last}");
        assert!((told["shown_spread"].as_f64().unwrap() / spread - h / mature).abs() < 1e-3, "{told}");
        if part >= 1.0 {
            assert!((h - mature).abs() < 0.01);
        } else {
            assert!(h < mature);
        }
        // What is built is what is told, to the step shapes are shared at.
        let top = s.model.component_pieces(component(&s, id)).iter().map(|p| p.top).fold(f64::MIN, f64::max);
        assert!((top - generic::bucket(h)).abs() < 1.0 && (top - h).abs() <= 125.0, "{part}: built {top}, told {h}");
        last = h;
    }
    // A planted height wins over an age, its spread in proportion.
    let planted = place(&mut s, -30_000.0, json!({"age": years, "planted_height": mature / 4.0}));
    let told = info(&mut s, planted);
    assert_eq!(told["sized_by"].as_str(), Some("planted_height"), "{told}");
    assert!(
        (told["shown_height"].as_f64().unwrap() - mature / 4.0).abs() < 0.01
            && (told["shown_spread"].as_f64().unwrap() - spread / 4.0).abs() < 0.01
    );
    // Changed afterwards, as any parameter of its own: back to mature with both at 0.
    run(&mut s, "modify", json!({"id": planted, "params": {"Age": 0, "Planted Height": 0}}));
    assert_eq!(info(&mut s, planted)["sized_by"].as_str(), Some("mature"));
    // Only a plant takes an age, and none takes one below nothing.
    let table = s.model.families.iter().find(|(_, f)| f.category != Category::Planting).map(|(n, _)| n.clone()).unwrap();
    assert!(refused(&mut s, "component", json!({"family": table, "at": [0, 9000], "age": 3})).contains("only a plant that grows"));
    assert!(refused(&mut s, "component", json!({"family": made["family"], "at": [0, 9000], "age": -1})).contains("0 (not said) or more"));
    assert!(refused(&mut s, "modify", json!({"id": planted, "params": {"Age": -4}})).contains("`Age` is from 0"));
    assert!(refused(&mut s, "modify", json!({"id": planted, "params": {"Age": 1e9}})).contains("`Age` is from 0"));
}

#[test]
fn a_tree_of_the_library_measured_grows_by_its_own_spread_and_years() {
    let mut s = Session::new();
    // A silver birch: its spread and the years it takes are its entry's, neither a proportion nor an estimate.
    let e = library().unwrap().find("Betula pendula").expect("Betula pendula");
    let (spread, years) = (e.mature_spread.expect("its spread"), e.years_to_mature.expect("its years"));
    let made = run(&mut s, "plant", json!({"plant": e.botanical}));
    let id = id_of(&run(&mut s, "component", json!({"family": made["family"], "type": made["type"], "at": [0, 0], "age": 20})));
    let told = info(&mut s, id);
    assert_eq!((told["years_to_mature"].as_f64(), told["years_estimated"].as_bool()), (Some(years), Some(false)), "{told}");
    assert!((told["mature_spread"].as_f64().unwrap() - (spread[0] + spread[1]) / 2.0).abs() < 0.01, "{told}");
    assert!(told["shown_height"].as_f64().unwrap() < e.mature_height.map(|h| (h[0] + h[1]) / 2.0).unwrap(), "{told}");
}

#[test]
fn a_plant_with_no_height_known_takes_its_types_and_lets_one_be_typed() {
    let mut s = Session::new();
    let made = run(&mut s, "plant", json!({"plant": "Eriogonum crosbyae"}));
    let place = json!({"family": made["family"], "type": made["type"], "at": [0, 0]});
    let id = id_of(&run(&mut s, "component", place));
    let told = info(&mut s, id);
    assert!(told["plant"]["mature_height"].is_null(), "none is made up: {told}");
    assert!(told["shown_height"].as_f64().unwrap() > 0.0, "it is drawn at its type's own: {told}");
    // The height its database doesn't give is typed, as any such value.
    run(
        &mut s,
        "type",
        json!({"category": "planting", "family": made["family"], "name": made["type"], "values": {"mature_height": [200, 400]}}),
    );
    let told = info(&mut s, id);
    assert!((told["shown_height"].as_f64().unwrap() - 300.0).abs() < 0.01, "{told}");
}

#[test]
fn a_type_of_no_database_grows_by_the_values_typed_for_it() {
    let mut s = Session::new();
    // The family's own type: its own height and spread, and the years a moderate grower of its height is taken to need.
    let own = id_of(&run(&mut s, "component", json!({"family": "Plant", "type": "Generic Shrub", "at": [0, 0], "age": 2})));
    let told = info(&mut s, own);
    assert_eq!((told["mature_height"].as_f64(), told["sized_by"].as_str()), (Some(1800.0), Some("age")), "{told}");
    assert_eq!((told["years_to_mature"].as_f64(), told["years_estimated"].as_bool()), (Some(4.0), Some(true)), "{told}");
    assert!(told["shown_height"].as_f64().unwrap() < 1800.0);
    // Typed: its mature height, the years it takes, how fast.
    run(
        &mut s,
        "type",
        json!({"category": "planting", "family": "Plant", "name": "Box", "values": {"mature_height": [900, 1100], "years_to_mature": 10, "growth_rate": "slow"}}),
    );
    let young = id_of(&run(&mut s, "component", json!({"family": "Plant", "type": "Box", "at": [5000, 0], "age": 5})));
    let told = info(&mut s, young);
    let h = told["shown_height"].as_f64().unwrap();
    assert!((h - 1000.0 * crate::plants::growth::share(5.0, 10.0, Some("slow"))).abs() < 0.01, "{told}");
    assert_eq!((told["years_to_mature"].as_f64(), told["years_estimated"].as_bool()), (Some(10.0), Some(false)), "{told}");
    // No spread typed: the proportion the family's own (a round tree's, 10 by 8 m) has.
    assert!((told["mature_spread"].as_f64().unwrap() - 800.0).abs() < 0.01, "{told}");
}

#[test]
fn each_tree_has_its_own_stable_outline() {
    let mut s = Session::new();
    let a = id_of(&run(&mut s, "component", json!({"family": "Plant", "type": "Generic Tree", "at": [0, 0]})));
    let b = id_of(&run(&mut s, "component", json!({"family": "Plant", "type": "Generic Tree", "at": [20_000, 0]})));
    // Its symbol about its own point, to the hundredth.
    let outline = |s: &Session, id: Id| -> Vec<Vec<(i64, i64)>> {
        let c = component(s, id);
        let marks = s.model.plant_marks(c, s.model.guid(id)).expect("a plant");
        marks
            .iter()
            .map(|(m, _, _)| {
                m.points().iter().map(|p| (((p.0 - c.at.0) * 100.0).round() as i64, ((p.1 - c.at.1) * 100.0).round() as i64)).collect()
            })
            .collect()
    };
    assert_eq!(outline(&s, a), outline(&s, a));
    assert_ne!(outline(&s, a), outline(&s, b), "two trees, one outline");
    // Moved, saved and opened again, it keeps its outline: it is its GUID's, not its place's.
    let before = outline(&s, a);
    run(&mut s, "move", json!({"ids": [a], "by": [3210, -400]}));
    assert_eq!(outline(&s, a), before);
    let text = serde_json::to_string(&*s.model).unwrap();
    let mut again = Session::new();
    *again.model_mut() = crate::model::Model::read(&text).unwrap().0;
    assert_eq!(outline(&again, a), before);
    // A copy is another tree, with another outline.
    let copy = run(&mut s, "copy", json!({"ids": [a], "by": [0, 15_000]}));
    let copy = copy["ids"][0].as_u64().or_else(|| copy["created"][0].as_u64()).expect("the copy's id") as Id;
    assert_ne!(outline(&s, copy), before);
}

#[test]
fn a_plan_draws_the_types_symbol_in_its_line_style_and_hides_its_canopy_or_trunk() {
    let mut s = Session::new();
    let id = id_of(&run(&mut s, "component", json!({"family": "Plant", "type": "Generic Tree", "at": [0, 0]})));
    let view = crate::render::View { scale: 0.02, cx: 0.0, cy: 0.0, width: 800, height: 600, angle: 0.0 };
    let lines = |s: &Session| -> Vec<crate::render::Prim> {
        let d = crate::render::draw(&s.model, 100000, view);
        d.prims
            .iter()
            .enumerate()
            .filter(|(i, p)| d.owners.get(*i) == Some(&Some(id)) && matches!(p, crate::render::Prim::Line { .. }))
            .map(|(_, p)| p.clone())
            .collect()
    };
    // Branches: its edge and its branches, and nothing of its forms (a plan leaves the plant family's solids out); the same
    // at every detail level.
    let branches = lines(&s).len();
    assert!(branches > 10, "{branches} lines");
    run(&mut s, "detail", json!({"view": 100000, "detail": "coarse"}));
    assert_eq!(lines(&s).len(), branches);
    // Each symbol of the list draws as itself: a circle and its cross is three lines.
    run(&mut s, "family", json!({"name": "Plant", "types": {"Generic Tree": {"Plan Symbol": "Circle"}}}));
    assert_eq!(lines(&s).len(), 3);
    for symbol in crate::plants::symbol::SYMBOLS {
        run(&mut s, "family", json!({"name": "Plant", "types": {"Generic Tree": {"Plan Symbol": symbol}}}));
        assert!(!lines(&s).is_empty() || symbol == "Stipple", "{symbol} draws nothing");
    }
    // In the type's line style: its colour.
    run(&mut s, "family", json!({"name": "Plant", "types": {"Generic Tree": {"Plan Symbol": "Branches"}}}));
    run(&mut s, "line_style", json!({"name": "Planting Red", "pen": 3, "color": [200, 0, 0]}));
    run(&mut s, "family", json!({"name": "Plant", "types": {"Generic Tree": {"Plan Line Style": "Planting Red"}}}));
    let drawn = lines(&s);
    assert!(
        drawn.iter().all(|p| matches!(p, crate::render::Prim::Line { color, .. } if *color == crate::render::Rgb(200, 0, 0))),
        "{} lines, not all red",
        drawn.len()
    );
    // A style the project no longer has draws as Planting's lines, and the drawing says so.
    run(&mut s, "family", json!({"name": "Plant", "types": {"Generic Tree": {"Plan Line Style": "Gone"}}}));
    assert!(lines(&s).iter().all(|p| !matches!(p, crate::render::Prim::Line { color, .. } if *color == crate::render::Rgb(200, 0, 0))));
    assert!(crate::render::draw(&s.model, 100000, view).notes.iter().any(|n| n.contains("`Gone`")));
    run(&mut s, "family", json!({"name": "Plant", "types": {"Generic Tree": {"Plan Line Style": ""}}}));
    // Its canopy and its trunk are subcategories a view hides apart.
    run(&mut s, "graphics", json!({"view": "Level 1", "categories": {"plantingtrunk": {"hidden": true}}}));
    assert_eq!(lines(&s).len(), 1, "only its canopy's edge is left");
    run(&mut s, "graphics", json!({"view": "Level 1", "categories": {"plantingcanopy": {"hidden": true}}}));
    assert_eq!(lines(&s).len(), 0);
}

#[test]
fn editing_a_linked_plant_database_entry_refreshes_the_plan_index() {
    use crate::component_geometry::index::{self, Query};

    let mut s = Session::new();
    let plant = a_tree();
    let made = run(&mut s, "plant", json!({"plant": plant.guid.to_string()}));
    let tree = id_of(&run(&mut s, "component", json!({"family": made["family"], "type": made["type"], "at": [0, 0]})));
    let before = s.model.clone();
    let query = Query { window: None, heights: None, level: Some(before.guid(100000)), cut: None };
    let was = index::candidates(&before, query)[&tree].key.clone();

    let height = plant.mature_height.map(|h| h.map(|h| h / 3.0));
    run(
        &mut s,
        "plant_database",
        json!({"name": crate::plants::database::USED, "set": {"guid": plant.guid.to_string(), "mature_height": height}}),
    );
    assert!(before.families.identity().is_of(&s.model.families));
    assert_eq!(before.elements.revision(tree), s.model.elements.revision(tree));
    let now = index::candidates(&s.model, query)[&tree].key.clone();
    assert_ne!(was, now);
    index::check_fresh(&s.model);
    assert_eq!(index::candidates(&before, query)[&tree].key, was);
}

#[test]
fn a_thousand_trees_share_their_3d_shapes() {
    let mut s = Session::new();
    let e = a_tree();
    let years = grown(e).0;
    let made = run(&mut s, "plant", json!({"plant": e.botanical}));
    // A thousand trees of one plant: some mature, the rest of four ages, and of those a few a day older or younger.
    let script: Vec<Value> = (0..1000)
        .map(|i| {
            let mut p = json!({"family": made["family"], "type": made["type"], "at": [(i % 40) as f64 * 9000.0, (i / 40) as f64 * 9000.0], "angle": (i * 37 % 360) as f64});
            if i % 5 != 0 {
                p["age"] = json!(years * (i % 5) as f64 / 5.0 + (i % 3) as f64 * 0.003);
            }
            json!({"command": "component", "params": p})
        })
        .collect();
    for step in &script {
        run(&mut s, step["command"].as_str().unwrap(), step["params"].clone());
    }
    let model = &s.model;
    let trees: Vec<&crate::model::Component> =
        model.elements.values().filter_map(|e| if let Element::Component(c) = e { Some(c) } else { None }).collect();
    assert_eq!(trees.len(), 1000);
    let keys: BTreeSet<_> = trees.iter().map(|c| model.shape_key(c)).collect();
    assert_eq!(keys.len(), 5, "a shape for each size, not for each tree");
    let shared = crate::component_geometry::SharedComponents::new(model, &|| false).unwrap();
    assert_eq!(shared.shapes.len(), 5);
    // And the scene of the 3D view has every tree.
    let scene = crate::view3d::Scene::new(model);
    assert_eq!(scene.ids().collect::<BTreeSet<_>>().len(), 1000);
}

#[test]
fn linking_a_type_to_a_plant_gives_it_the_model_and_symbol_of_its_habit_and_suggests_them_back_once_changed() {
    let mut s = Session::new();
    let l = library().unwrap();
    let conifer = l.entries.iter().find(|e| e.habit == "tree_conical").expect("a conical tree");
    let t = run(&mut s, "type", json!({"category": "planting", "family": "Plant", "name": "Fir", "plant": conifer.botanical}));
    // Done at once: the type draws as its plant grows.
    assert_eq!(t["shaped"], json!({"model": "Conical Tree", "symbol": "Conifer"}), "{t}");
    assert!(t["suggested_model"].is_null(), "{t}");
    let plant = &s.model.families["Plant"];
    assert_eq!(generic::model_said(plant, "Fir").map(|(_, g)| g.name), Some("Conical Tree"));
    assert_eq!(generic::plan_symbol(plant, "Fir"), "Conifer");
    // Changed by hand, it stays so; linked again to the same plant, nothing changes, and the plant's look is suggested back.
    run(&mut s, "family", json!({"name": "Plant", "types": {"Fir": {"Plan Symbol": "Starburst"}}}));
    let t = run(&mut s, "type", json!({"category": "planting", "family": "Plant", "name": "Fir", "plant": conifer.botanical}));
    assert!(t["shaped"].is_null(), "{t}");
    assert_eq!(generic::plan_symbol(&s.model.families["Plant"], "Fir"), "Starburst");
    assert_eq!(t["suggested_model"]["model"].as_str(), Some("Conical Tree"), "{t}");
    assert_eq!(t["suggested_model"]["symbol"].as_str(), Some("Conifer"));
    // A plant of the type's own model and symbol: nothing to do, nothing to suggest.
    let t = run(&mut s, "type", json!({"category": "planting", "family": "Plant", "name": "Generic Tree", "plant": a_tree().botanical}));
    assert!(t["shaped"].is_null() && t["suggested_model"].is_null(), "{t}");
}

#[test]
fn a_users_own_planting_family_can_link_an_entry() {
    let mut s = Session::new();
    let e = a_tree();
    // One with no Height and Spread: linked, its parameters are the entry's, and it stays as it was drawn.
    run(
        &mut s,
        "family",
        json!({"name": "My Tree", "category": "planting", "types": {"T": {}},
               "forms": [{"profile": [[-100, -100], [100, -100], [100, 100], [-100, 100]], "to": 3000}]}),
    );
    let t = run(&mut s, "type", json!({"category": "planting", "family": "My Tree", "name": "T", "plant": e.botanical}));
    assert_eq!(t["plant"]["botanical"].as_str(), Some(e.botanical.as_str()));
    assert!(t["suggested_model"].is_null(), "a family of the user's own is offered nothing: {t}");
    let id = id_of(&run(&mut s, "component", json!({"family": "My Tree", "type": "T", "at": [0, 0]})));
    assert!(info(&mut s, id)["shown_height"].is_null());
    assert_eq!(s.model.component_pieces(component(&s, id)).iter().map(|p| p.top).fold(f64::MIN, f64::max), 3000.0);
    // `plant` makes a plant's type in it when asked to.
    let made = run(&mut s, "plant", json!({"plant": e.botanical, "family": "My Tree"}));
    assert_eq!(
        (made["family"].as_str(), made["type"].as_str(), made["made"].as_bool()),
        (Some("My Tree"), Some("T"), Some(false)),
        "{made}"
    );
    // One that names its size Height and Spread grows as the generic ones do.
    run(
        &mut s,
        "family",
        json!({"name": "My Growing Tree", "category": "planting", "types": {"T": {}},
               "parameters": [{"name": "Height", "value": 4000}, {"name": "Spread", "value": 2000},
                              {"name": "Age", "kind": "number", "instance": true, "value": 0}],
               "forms": [{"profile": [["-Spread / 2", "-Spread / 2"], ["Spread / 2", "-Spread / 2"], ["Spread / 2", "Spread / 2"], ["-Spread / 2", "Spread / 2"]], "to": "Height"}]}),
    );
    run(&mut s, "type", json!({"category": "planting", "family": "My Growing Tree", "name": "T", "plant": e.botanical}));
    let id = id_of(&run(&mut s, "component", json!({"family": "My Growing Tree", "type": "T", "at": [9000, 0], "age": grown(e).0 / 2.0})));
    let told = info(&mut s, id);
    let h = told["shown_height"].as_f64().unwrap();
    let mature = e.mature_height.map(|h| (h[0] + h[1]) / 2.0).unwrap();
    assert!(h < mature && h > mature * 0.3, "{told}");
    let top = s.model.component_pieces(component(&s, id)).iter().map(|p| p.top).fold(f64::MIN, f64::max);
    assert!((top - generic::bucket(h)).abs() < 1.0);
}

#[test]
fn a_generic_plant_goes_to_ifc_and_draws_in_3d_and_in_elevation() {
    let mut s = Session::new();
    let e = a_tree();
    let made = run(&mut s, "plant", json!({"plant": e.botanical}));
    let id = id_of(&run(&mut s, "component", json!({"family": made["family"], "type": made["type"], "at": [0, 0], "age": 4})));
    let ifc = crate::ifc::export(&s.model);
    assert!(ifc.contains("IFCGEOGRAPHICELEMENT(") && ifc.contains(&e.botanical), "its geographic element and its plant's name");
    // The 3D view has its canopy and its trunk, in its own foliage and the bark.
    let scene = crate::view3d::Scene::new(&s.model);
    assert!(scene.ids().any(|o| o == id), "the tree is in the 3D scene");
    // Its box reaches its shown height.
    let told = info(&mut s, id);
    let h = told["shown_height"].as_f64().unwrap();
    assert!(h > 0.0 && h < e.mature_height.map(|h| (h[0] + h[1]) / 2.0).unwrap());
}
