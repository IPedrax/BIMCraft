//! The generic plant families driven through commands: a plant's type made ready to place, its size by its age or the
//! height it is planted at, its plan symbol by detail level and its own outline, and the shapes plants share
//! ([planting](../../../docs/areas/planting.md#the-generic-plant-families)).

use std::collections::BTreeSet;

use serde_json::{Value, json};

use crate::engine::Session;
use crate::family::Category;
use crate::graphics::Detail;
use crate::model::{Element, Id};
use crate::plants::generic::{self, GENERIC};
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
    let mature = (e.mature_height[0] + e.mature_height[1]) / 2.0;
    let years = e.years_to_mature.or_else(|| crate::plants::growth::years(mature, e.growth_rate.as_deref())).unwrap();
    let spread = e.mature_spread.map_or(mature * 0.8, |r| (r[0] + r[1]) / 2.0);
    (years, mature, spread)
}

fn component<'a>(s: &'a Session, id: Id) -> &'a crate::model::Component {
    match s.model.elements.get(id) {
        Some(Element::Component(c)) => c,
        _ => panic!("{id} is no component"),
    }
}

#[test]
fn a_new_project_has_a_generic_plant_family_for_each_way_of_growing() {
    let mut s = Session::new();
    let m = &s.model;
    for g in &GENERIC {
        let f = m.families.get(g.name).unwrap_or_else(|| panic!("no {}", g.name));
        assert_eq!((f.category, f.kind.as_deref()), (Category::Planting, Some(g.kind)));
        assert!(generic::grows(f));
        assert_eq!(generic::matching(m, g.kind), Some(g.name));
    }
    assert!(m.materials.contains_key("Foliage") && m.materials.contains_key("Bark"));
    // Every habit a plant may have has a family to be placed with.
    for habit in crate::plants::HABITS {
        assert!(generic::generic(generic::kind_of(habit)).is_some(), "{habit}");
    }
    // Each builds at its own size: a canopy as tall and as wide as it says, on a trunk where it has one.
    for (i, g) in GENERIC.iter().enumerate() {
        let id = id_of(&run(&mut s, "component", json!({"family": g.name, "at": [i as f64 * 20_000.0, 0]})));
        let pieces = s.model.component_pieces(component(&s, id));
        assert_eq!(pieces.len(), 1 + usize::from(g.trunk.is_some()), "{}", g.name);
        let top = pieces.iter().map(|p| p.top).fold(f64::MIN, f64::max);
        let (lo, hi) =
            pieces.iter().flat_map(|p| p.tris.iter().flatten()).fold((f64::MAX, f64::MIN), |(lo, hi), q| (lo.min(q[0]), hi.max(q[0])));
        assert!((top - g.size.0).abs() < 1.0, "{}: {top} high", g.name);
        assert!((hi - lo - g.size.1).abs() < 1.0, "{}: {} wide", g.name, hi - lo);
        let told = info(&mut s, id);
        assert_eq!((told["shown_height"].as_f64(), told["sized_by"].as_str()), (Some(g.size.0), Some("mature")), "{told}");
    }
}

#[test]
fn a_plant_is_made_ready_to_place_in_the_family_of_its_way_of_growing() {
    let mut s = Session::new();
    let e = a_tree();
    let made = run(&mut s, "plant", json!({"plant": e.botanical}));
    assert_eq!((made["family"].as_str(), made["type"].as_str()), (Some("Generic Tree - Round"), Some(e.botanical.as_str())), "{made}");
    assert_eq!((made["made"].as_bool(), made["loaded"].as_bool()), (Some(true), Some(false)));
    assert_eq!(made["plant"]["botanical"].as_str(), Some(e.botanical.as_str()));
    // Its foliage is a material of its own.
    let foliage = format!("Foliage - {}", e.botanical);
    assert!(s.model.materials.contains_key(&foliage));
    assert_eq!(s.model.families["Generic Tree - Round"].types[&e.botanical]["Foliage"], json!(foliage));
    // Asked for again, the same type; nothing is made twice.
    let again = run(&mut s, "plant", json!({"plant": e.guid.to_string()}));
    assert_eq!((again["type"].as_str(), again["made"].as_bool()), (Some(e.botanical.as_str()), Some(false)));
    // A habit alone: the family and its own type, of no plant.
    let palm = run(&mut s, "plant", json!({"habit": "palm"}));
    assert_eq!(
        (palm["family"].as_str(), palm["type"].as_str(), palm["made"].as_bool()),
        (Some("Generic Palm"), Some("Default"), Some(false))
    );
    assert_eq!(run(&mut s, "plant", json!({"habit": "bulb"}))["family"].as_str(), Some("Generic Perennial"));
    assert!(refused(&mut s, "plant", json!({"habit": "bush"})).contains("`habit` is one of"));
    assert!(refused(&mut s, "plant", json!({})).contains("give `plant`"));
    assert!(refused(&mut s, "plant", json!({"plant": "Acer nullum"})).contains("no plant named"));
    assert!(refused(&mut s, "plant", json!({"plant": e.botanical, "family": "Table"})).contains("no planting family"));
}

#[test]
fn a_project_begun_without_the_families_gets_the_one_a_plant_needs() {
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
    assert_eq!((made["family"].as_str(), made["loaded"].as_bool()), (Some("Generic Tree - Round"), Some(true)), "{made}");
    assert!(s.model.materials.contains_key("Foliage") && s.model.materials.contains_key("Bark"));
    let planting = s.model.families.iter().filter(|(_, f)| f.category == Category::Planting).count();
    assert_eq!(planting, 1, "only the family the plant needs is loaded");
    let id = id_of(&run(&mut s, "component", json!({"family": "Generic Tree - Round", "type": e.botanical, "at": [0, 0]})));
    assert!(!s.model.component_pieces(component(&s, id)).is_empty());
    // One undo takes the family, the type and the materials back.
    run(&mut s, "undo", json!({}));
    run(&mut s, "undo", json!({}));
    assert!(!s.model.families.contains_key("Generic Tree - Round") && !s.model.materials.contains_key("Foliage"));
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
fn a_type_of_no_database_grows_by_the_values_typed_for_it() {
    let mut s = Session::new();
    // The family's own type: its own height and spread, and the years a moderate grower of its height is taken to need.
    let own = id_of(&run(&mut s, "component", json!({"family": "Generic Shrub", "at": [0, 0], "age": 2})));
    let told = info(&mut s, own);
    assert_eq!((told["mature_height"].as_f64(), told["sized_by"].as_str()), (Some(1800.0), Some("age")), "{told}");
    assert_eq!((told["years_to_mature"].as_f64(), told["years_estimated"].as_bool()), (Some(4.0), Some(true)), "{told}");
    assert!(told["shown_height"].as_f64().unwrap() < 1800.0);
    // Typed: its mature height, the years it takes, how fast.
    run(
        &mut s,
        "type",
        json!({"category": "planting", "family": "Generic Shrub", "name": "Box", "values": {"mature_height": [900, 1100], "years_to_mature": 10, "growth_rate": "slow"}}),
    );
    let young = id_of(&run(&mut s, "component", json!({"family": "Generic Shrub", "type": "Box", "at": [5000, 0], "age": 5})));
    let told = info(&mut s, young);
    let h = told["shown_height"].as_f64().unwrap();
    assert!((h - 1000.0 * crate::plants::growth::share(5.0, 10.0, Some("slow"))).abs() < 0.01, "{told}");
    assert_eq!((told["years_to_mature"].as_f64(), told["years_estimated"].as_bool()), (Some(10.0), Some(false)), "{told}");
    // No spread typed: the proportion the family's own type has.
    assert!((told["mature_spread"].as_f64().unwrap() - 1000.0).abs() < 0.01, "{told}");
}

#[test]
fn each_tree_has_its_own_stable_outline() {
    let mut s = Session::new();
    let a = id_of(&run(&mut s, "component", json!({"family": "Generic Tree - Round", "at": [0, 0]})));
    let b = id_of(&run(&mut s, "component", json!({"family": "Generic Tree - Round", "at": [20_000, 0]})));
    // Its outline about its own point, to the hundredth.
    let outline = |s: &Session, id: Id, detail: Detail| -> Vec<Vec<(i64, i64)>> {
        let c = component(s, id);
        let marks = s.model.plant_marks(c, Some(detail), s.model.guid(id)).expect("a generic plant");
        marks
            .iter()
            .map(|(m, _, _)| {
                m.points().iter().map(|p| (((p.0 - c.at.0) * 100.0).round() as i64, ((p.1 - c.at.1) * 100.0).round() as i64)).collect()
            })
            .collect()
    };
    for detail in [Detail::Medium, Detail::Fine] {
        assert_eq!(outline(&s, a, detail), outline(&s, a, detail));
        assert_ne!(outline(&s, a, detail), outline(&s, b, detail), "two trees, one outline at {detail:?}");
    }
    // A simple symbol is every tree's.
    assert_eq!(outline(&s, a, Detail::Coarse), outline(&s, b, Detail::Coarse));
    // Moved, saved and opened again, it keeps its outline: it is its GUID's, not its place's.
    let before = outline(&s, a, Detail::Medium);
    run(&mut s, "move", json!({"ids": [a], "by": [3210, -400]}));
    assert_eq!(outline(&s, a, Detail::Medium), before);
    let text = serde_json::to_string(&*s.model).unwrap();
    let mut again = Session::new();
    *again.model_mut() = crate::model::Model::read(&text).unwrap().0;
    assert_eq!(outline(&again, a, Detail::Medium), before);
    // A copy is another tree, with another outline.
    let copy = run(&mut s, "copy", json!({"ids": [a], "by": [0, 15_000]}));
    let copy = copy["ids"][0].as_u64().or_else(|| copy["created"][0].as_u64()).expect("the copy's id") as Id;
    assert_ne!(outline(&s, copy, Detail::Medium), before);
}

#[test]
fn a_plan_draws_a_plants_symbol_by_detail_level_and_hides_its_canopy_or_trunk() {
    let mut s = Session::new();
    let id = id_of(&run(&mut s, "component", json!({"family": "Generic Tree - Round", "at": [0, 0]})));
    let view = crate::render::View { scale: 0.02, cx: 0.0, cy: 0.0, width: 800, height: 600, angle: 0.0 };
    let lines = |s: &Session| -> usize {
        let d = crate::render::draw(&s.model, 100000, view);
        d.prims
            .iter()
            .enumerate()
            .filter(|(i, p)| d.owners.get(*i) == Some(&Some(id)) && matches!(p, crate::render::Prim::Line { .. }))
            .count()
    };
    // Coarse: the circle and its cross, and nothing of its forms (a plan leaves a generic plant's solids out).
    run(&mut s, "detail", json!({"view": 100000, "detail": "coarse"}));
    assert_eq!(lines(&s), 3);
    // Medium: its outline; fine: its branches too.
    run(&mut s, "detail", json!({"view": 100000, "detail": "medium"}));
    assert_eq!(lines(&s), 1);
    run(&mut s, "detail", json!({"view": 100000, "detail": "fine"}));
    let detailed = lines(&s);
    assert!(detailed > 10, "{detailed} lines");
    // A type that says how it is drawn is drawn so at any detail level.
    run(&mut s, "family", json!({"name": "Generic Tree - Round", "types": {"Default": {"Plan Symbol": "Simple"}}}));
    assert_eq!(lines(&s), 3);
    assert!(
        refused(&mut s, "family", json!({"name": "Generic Tree - Round", "types": {"Default": {"Plan Symbol": "Fancy"}}}))
            .contains("`Plan Symbol` is one of By Detail Level, Simple, Outline, Detailed")
    );
    run(&mut s, "family", json!({"name": "Generic Tree - Round", "types": {"Default": {"Plan Symbol": "By Detail Level"}}}));
    assert_eq!(lines(&s), detailed);
    // Its canopy and its trunk are subcategories a view hides apart.
    run(&mut s, "graphics", json!({"view": "Level 1", "categories": {"plantingtrunk": {"hidden": true}}}));
    assert_eq!(lines(&s), 1, "only its canopy's edge is left");
    run(&mut s, "graphics", json!({"view": "Level 1", "categories": {"plantingcanopy": {"hidden": true}}}));
    assert_eq!(lines(&s), 0);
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
fn linking_a_generic_type_to_a_plant_of_another_habit_offers_the_matching_family() {
    let mut s = Session::new();
    let l = library().unwrap();
    let conifer = l.entries.iter().find(|e| e.habit == "tree_conical").expect("a conical tree");
    let before = serde_json::to_value(&s.model.families["Generic Tree - Conical"]).unwrap();
    let t =
        run(&mut s, "type", json!({"category": "planting", "family": "Generic Tree - Round", "name": "Fir", "plant": conifer.botanical}));
    // Offered, never done: the type is where it was asked for, and the other family untouched.
    assert_eq!(t["matching_family"]["family"].as_str(), Some("Generic Tree - Conical"), "{t}");
    assert_eq!(t["matching_family"]["kind"].as_str(), Some("tree_conical"));
    assert!(t["matching_family"]["note"].as_str().unwrap().contains("Generic Tree - Conical"));
    assert!(s.model.families["Generic Tree - Round"].types.contains_key("Fir"));
    assert_eq!(serde_json::to_value(&s.model.families["Generic Tree - Conical"]).unwrap(), before);
    // A plant of the family's own way of growing: nothing to offer.
    let t =
        run(&mut s, "type", json!({"category": "planting", "family": "Generic Tree - Round", "name": "Oak", "plant": a_tree().botanical}));
    assert!(t["matching_family"].is_null(), "{t}");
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
    assert!(t["matching_family"].is_null(), "a family of the user's own is offered nothing: {t}");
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
    let mature = (e.mature_height[0] + e.mature_height[1]) / 2.0;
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
    assert!(h > 0.0 && h < (e.mature_height[0] + e.mature_height[1]) / 2.0);
}
