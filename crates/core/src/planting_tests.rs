//! Planting driven through commands: the planting category, a planting type's plant and its parameters, the project's
//! plant databases, the search, and the files they are read from and written to
//! ([planting](../../../docs/areas/planting.md)).

use serde_json::{Value, json};

use crate::engine::Session;
use crate::plants::{guid_of, library};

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

fn list(v: &Value) -> &[Value] {
    v.as_array().map_or(&[], Vec::as_slice)
}

/// A project with a planting family `Tree` of one type, `Maple`.
fn with_tree() -> Session {
    let mut s = Session::new();
    run(
        &mut s,
        "family",
        json!({"name": "Tree", "category": "planting", "types": {"Maple": {}},
               "forms": [{"profile": [[-100, -100], [100, -100], [100, 100], [-100, 100]], "to": 3000}]}),
    );
    s
}

fn temp(name: &str) -> String {
    std::env::temp_dir().join(format!("bimcraft-planting-{}-{name}", std::process::id())).to_string_lossy().to_string()
}

#[test]
fn planting_is_a_category_in_vg_and_object_styles() {
    let mut s = with_tree();
    let tree = run(&mut s, "component", json!({"family": "Tree", "at": [1000, 1000]}))["id"].as_u64().unwrap();
    let category = |s: &Session, id: u64| crate::graphics::category_of(&s.model, s.model.elements.get(id).unwrap());
    assert_eq!(category(&s, tree), "planting");
    // A row of Object Styles, with its three subcategories, and of Visibility/Graphics.
    let styles = run(&mut s, "object_styles", json!({}));
    let rows: Vec<&str> = list(&styles["categories"]).iter().filter_map(|c| c["category"].as_str()).collect();
    for row in ["planting", "plantingcanopy", "plantingtrunk", "plantinglabel"] {
        assert!(rows.contains(&row), "{row} in {rows:?}");
    }
    let level = s.model.levels()[0].0;
    let view = crate::render::View { angle: 0.0, scale: 0.1, cx: 1000.0, cy: 1000.0, width: 400, height: 400 };
    let drawn = |s: &Session| crate::render::draw(&s.model, level, view).owners.iter().filter(|o| **o == Some(tree)).count();
    assert!(drawn(&s) > 0);
    run(&mut s, "graphics", json!({"view": level, "hide": ["planting"]}));
    assert_eq!(drawn(&s), 0, "hidden as any category");
    // What stands on a site is of the Site category, with the base points.
    run(
        &mut s,
        "family",
        json!({"name": "Bench", "category": "site", "types": {"A": {}},
        "forms": [{"profile": [[-800, -200], [800, -200], [800, 200], [-800, 200]], "to": 450}]}),
    );
    let bench = run(&mut s, "component", json!({"family": "Bench", "at": [4000, 1000]}))["id"].as_u64().unwrap();
    assert_eq!(category(&s, bench), "site");
}

#[test]
fn every_planting_type_has_the_plant_parameters_by_default() {
    let s = with_tree();
    let f = &s.model.families["Tree"];
    let params = crate::plants::params::parameters(&s.model, f, "Maple").expect("a planting family's");
    assert_eq!(params.len(), 25);
    let names: Vec<&str> = params.iter().map(|p| p.name).collect();
    for name in [
        "Plant",
        "Botanical Name",
        "Common Name",
        "Habit",
        "Mature Height",
        "Water Need",
        "Hardiness Zones",
        "Soil pH",
        "Bloom Months",
        "Toxic to Pets",
        "Database Source",
    ] {
        assert!(names.contains(&name), "{name}");
    }
    // With no plant and nothing typed, each is empty and to be typed.
    assert!(params.iter().all(|p| p.value.is_null() && !p.linked), "{params:?}");
    // A family of another category has none.
    assert!(crate::plants::params::parameters(&s.model, &s.model.families["Floor Drain"], "150 x 150").is_none());
}

#[test]
fn an_unlinked_type_takes_typed_values_and_a_linked_one_refuses_them() {
    let mut s = with_tree();
    let r = run(
        &mut s,
        "type",
        json!({"category": "planting", "family": "Tree", "name": "Maple",
        "values": {"botanical": "Acer inventum", "common": "invented maple", "habit": "tree_round", "mature_height": [8000, 12000], "light": ["full_sun"]}}),
    );
    assert_eq!(
        (r["plant"]["linked"].as_bool(), r["plant"]["botanical"].as_str(), r["plant"]["common"].as_str()),
        (Some(false), Some("Acer inventum"), Some("invented maple"))
    );
    assert_eq!(
        (&r["plant"]["mature_height"], &r["plant"]["light"], &r["plant"]["water_need"]),
        (&json!([8000.0, 12000.0]), &json!(["full_sun"]), &Value::Null)
    );
    // A value typed is held to a plant's rules, and one taken back is empty again.
    let e = refused(&mut s, "type", json!({"category": "planting", "family": "Tree", "name": "Maple", "values": {"habit": "bush"}}));
    assert!(e.contains("habit") && e.contains("tree_round"), "{e}");
    let e = refused(&mut s, "type", json!({"category": "planting", "family": "Tree", "name": "Maple", "values": {"colour": "green"}}));
    assert!(e.contains("colour"), "{e}");
    let r = run(&mut s, "type", json!({"category": "planting", "family": "Tree", "name": "Maple", "values": {"light": null}}));
    assert_eq!(r["plant"]["light"], Value::Null);
    // Linked, what its plant's database gives is the database's: none is typed over it.
    run(&mut s, "type", json!({"category": "planting", "family": "Tree", "name": "Maple", "plant": "Acer saccharum"}));
    let e = refused(&mut s, "type", json!({"category": "planting", "family": "Tree", "name": "Maple", "values": {"common": "mine"}}));
    assert!(e.contains("`common`") && e.contains("Plant Database") && e.contains("plant: null"), "{e}");
    // What it leaves empty is typed, shown as the type's own, and taken back.
    let (e, _) = s.model.plant(guid_of("Acer saccharum")).unwrap();
    let empty = ["flower_color", "bloom", "uses", "soil", "ph", "water_mm_week", "min_temp_c", "invasive"]
        .into_iter()
        .find(|k| !crate::plants::params::given(e, k))
        .expect("a value the entry leaves empty");
    let typed = match empty {
        "flower_color" => json!("#cc2222"),
        "bloom" => json!([4, 5]),
        "uses" | "soil" | "invasive" => json!(["shade"]),
        "ph" => json!([6.0, 7.0]),
        _ => json!(5.0),
    };
    let r = run(&mut s, "type", json!({"category": "planting", "family": "Tree", "name": "Maple", "values": {empty: typed.clone()}}));
    assert!(!r["plant"][empty].is_null(), "{r}");
    let params = crate::plants::params::parameters(&s.model, &s.model.families["Tree"], "Maple").unwrap();
    let row = params.iter().find(|p| p.key == empty).unwrap();
    assert!(!row.linked && !row.value.is_null(), "{row:?}");
    assert!(params.iter().find(|p| p.key == "common").is_some_and(|p| p.linked));
    let r = run(&mut s, "type", json!({"category": "planting", "family": "Tree", "name": "Maple", "values": {empty: null}}));
    assert!(r["plant"][empty].is_null(), "{r}");
    // Only a planting family's types have plants.
    let e =
        refused(&mut s, "type", json!({"category": "planting", "family": "Floor Drain", "name": "150 x 150", "plant": "Acer saccharum"}));
    assert!(e.contains("no planting family"), "{e}");
}

#[test]
fn linking_keeps_what_was_typed_where_the_plant_gives_nothing() {
    let mut s = with_tree();
    let (e, _) = s.model.plant(guid_of("Acer saccharum")).unwrap();
    let empty =
        ["flower_color", "foliage_color"].into_iter().find(|k| !crate::plants::params::given(e, k)).expect("a colour it leaves empty");
    run(
        &mut s,
        "type",
        json!({"category": "planting", "family": "Tree", "name": "Maple", "values": {"botanical": "Acer inventum", empty: "#cc2222"}}),
    );
    let r = run(&mut s, "type", json!({"category": "planting", "family": "Tree", "name": "Maple", "plant": "Acer saccharum"}));
    assert_eq!(r["replaced"], json!(["botanical"]), "{r}");
    assert_eq!((r["plant"]["botanical"].as_str(), r["plant"][empty].as_str()), (Some("Acer saccharum"), Some("#cc2222")));
}

#[test]
fn a_plant_value_is_read_from_its_text_as_type_properties_takes_it() {
    use crate::plants::params::typed_value as v;
    assert_eq!(v("mature_height", "8000, 12000"), Ok(json!([8000.0, 12000.0])));
    assert_eq!(v("mature_height", "8000-12000"), Ok(json!([8000.0, 12000.0])));
    assert_eq!(v("ph", "6–7.5"), Ok(json!([6.0, 7.5])));
    assert_eq!(v("mature_spread", "3000"), Ok(json!([3000.0, 3000.0])));
    assert_eq!(v("min_temp_c", "-25"), Ok(json!(-25.0)));
    assert_eq!(v("hardiness_zone", "5"), Ok(json!(5)));
    assert!(v("hardiness_zone", "15").is_err() && v("mature_height", "tall").is_err() && v("bloom", "13").is_err());
    assert_eq!(v("bloom", "4, 5, 6"), Ok(json!([4, 5, 6])));
    assert_eq!(v("light", "full_sun, part_shade"), Ok(json!(["full_sun", "part_shade"])));
    assert_eq!(v("flower_color", " red "), Ok(json!("red")));
    assert_eq!(v("flower_color", "  "), Ok(Value::Null));
}

#[test]
fn linking_replaces_typed_values_and_says_which() {
    let mut s = with_tree();
    run(
        &mut s,
        "type",
        json!({"category": "planting", "family": "Tree", "name": "Maple", "values": {"botanical": "Acer inventum", "habit": "shrub"}}),
    );
    let r = run(&mut s, "type", json!({"category": "planting", "family": "Tree", "name": "Maple", "plant": "Acer saccharum"}));
    assert_eq!(r["replaced"], json!(["botanical", "habit"]));
    let plant = &r["plant"];
    assert_eq!(
        (plant["linked"].as_bool(), plant["botanical"].as_str(), plant["common"].as_str()),
        (Some(true), Some("Acer saccharum"), Some("sugar maple"))
    );
    assert_eq!(
        (plant["family"].as_str(), plant["leaf"].as_str(), plant["hardiness_zone"].as_str()),
        (Some("Sapindaceae"), Some("deciduous"), Some("2"))
    );
    assert_eq!((&plant["mature_height"], plant["native"].as_str()), (&json!([30480.0, 30480.0]), Some("Northern America")));
    assert_eq!(plant["plant"], json!(guid_of("Acer saccharum")));
    assert!(plant["source"].as_str().is_some_and(|x| x.contains("usda")), "{}", plant["source"]);
    // In the project's language where the plant has a name in it, in English otherwise.
    run(&mut s, "language", json!({"code": "de"}));
    let tree = run(&mut s, "component", json!({"family": "Tree", "type": "Maple", "at": [0, 0]}))["id"].as_u64().unwrap();
    assert_eq!(crate::commands::element_json(&s.model, tree)["plant"]["common"], "Zucker-Ahorn");
    // A new type is made by linking it; unlinking leaves it with nothing.
    let r = run(&mut s, "type", json!({"category": "planting", "family": "Tree", "name": "Hemlock", "plant": "Tsuga canadensis"}));
    assert_eq!((r["made"].as_bool(), r["plant"]["leaf"].as_str()), (Some(true), Some("evergreen")));
    let r = run(&mut s, "type", json!({"category": "planting", "family": "Tree", "name": "Hemlock", "plant": null}));
    assert_eq!((r["plant"]["linked"].as_bool(), &r["plant"]["botanical"]), (Some(false), &Value::Null));
}

#[test]
fn a_botanical_name_links_and_an_ambiguous_one_is_refused() {
    let mut s = with_tree();
    // By its accepted name whatever the case, by a synonym, or by its GUID.
    for name in ["acer SACCHARUM", "Andropogon gerardii", &guid_of("Acer saccharum").to_string()] {
        run(&mut s, "type", json!({"category": "planting", "family": "Tree", "name": "Maple", "plant": name}));
    }
    let e = refused(&mut s, "type", json!({"category": "planting", "family": "Tree", "name": "Maple", "plant": "Acer nullum"}));
    assert!(e.contains("no plant named") && e.contains("plant_search"), "{e}");
    // Two plants of the project that go by one old name: the name alone says neither.
    for botanical in ["Rosa prima", "Rosa secunda"] {
        run(
            &mut s,
            "plant_database",
            json!({"name": "Ours", "add": {"botanical": botanical, "synonyms": ["Rosa vetus"], "habit": "shrub", "mature_height": [1000, 2000]}}),
        );
    }
    let e = refused(&mut s, "type", json!({"category": "planting", "family": "Tree", "name": "Maple", "plant": "Rosa vetus"}));
    assert!(e.contains("names 2 plants") && e.contains("Rosa prima") && e.contains("Rosa secunda"), "{e}");
    run(&mut s, "type", json!({"category": "planting", "family": "Tree", "name": "Maple", "plant": "Rosa secunda"}));
}

#[test]
fn a_shipped_entrys_guid_is_stable_across_library_builds() {
    // Made of the accepted name alone, whatever its case: the same in every build and every project.
    let maple = guid_of("Acer saccharum");
    assert_eq!(maple, guid_of("  acer SACCHARUM "));
    assert_eq!(maple.to_string(), guid_of("Acer saccharum").to_string());
    assert_ne!(maple, guid_of("Acer rubrum"));
    assert_eq!(library().unwrap().find("Acer saccharum").unwrap().guid, maple);
    // Pinned: a change to how it is made would break every project's links.
    assert_eq!(maple.to_string(), "77f21383-6285-4f8b-9b9d-53227c354963");
    // No two plants of the library share one.
    let all: std::collections::BTreeSet<_> = library().unwrap().entries.iter().map(|e| e.guid).collect();
    assert_eq!(all.len(), library().unwrap().entries.len());
}

#[test]
fn a_link_to_the_library_is_snapshotted_on_save_and_reads_the_same_elsewhere() {
    let mut s = with_tree();
    assert!(s.model.plant_databases.is_empty(), "a project holds no plant until one is used");
    run(&mut s, "type", json!({"category": "planting", "family": "Tree", "name": "Maple", "plant": "Acer saccharum"}));
    // The plant is kept with the project, as it was.
    let listed = run(&mut s, "plant_database", json!({}));
    assert_eq!(listed["databases"], json!([{"name": "Used from library", "id": listed["databases"][0]["id"], "plants": 1, "linked": 1}]));
    assert!(listed["databases"][0]["id"].as_u64().is_some_and(|id| id > 900_000), "an id of the library's, counting down");
    assert_eq!(listed["library"]["plants"].as_u64(), Some(library().unwrap().entries.len() as u64));
    let path = temp("snapshot.bimc");
    run(&mut s, "save", json!({"path": path}));
    let mut again = Session::new();
    run(&mut again, "open", json!({"path": path}));
    let _ = std::fs::remove_file(&path);
    let kept = again.model.plant(guid_of("Acer saccharum")).expect("the plant");
    assert_eq!((kept.0.botanical.as_str(), kept.1), ("Acer saccharum", Some("Used from library")));
    let told = crate::plants::params::told(&again.model, &again.model.families["Tree"], "Maple").unwrap();
    assert_eq!((told["common"].as_str(), told["leaf"].as_str()), (Some("sugar maple"), Some("deciduous")));
    // Kept as it was: what the project's copy says wins over the library's, whatever a later library says.
    run(&mut again, "plant_database", json!({"name": "Used from library", "set": {"guid": "Acer saccharum", "leaf": "evergreen"}}));
    let told = crate::plants::params::told(&again.model, &again.model.families["Tree"], "Maple").unwrap();
    assert_eq!(told["leaf"], "evergreen");
    // Linked twice, kept once.
    run(&mut again, "type", json!({"category": "planting", "family": "Tree", "name": "Second", "plant": "Acer saccharum"}));
    assert_eq!(again.model.plant_databases[0].entries.len(), 1);
}

#[test]
fn changing_a_project_entry_updates_every_linked_type() {
    let mut s = with_tree();
    let added = run(
        &mut s,
        "plant_database",
        json!({"name": "Ours", "add": {"botanical": "Rosa nostra", "habit": "shrub", "mature_height": [1000, 1500], "common": {"en": "our rose"}}}),
    );
    assert_eq!(added["matched_library"], false);
    for ty in ["A", "B"] {
        run(&mut s, "type", json!({"category": "planting", "family": "Tree", "name": ty, "plant": "Rosa nostra"}));
    }
    let r = run(
        &mut s,
        "plant_database",
        json!({"name": "Ours", "set": {"guid": "Rosa nostra", "mature_height": [1200, 1800], "water_need": "low"}}),
    );
    assert_eq!(r["linked_by"], json!(["Tree: A", "Tree: B"]));
    for ty in ["A", "B"] {
        let told = crate::plants::params::told(&s.model, &s.model.families["Tree"], ty).unwrap();
        assert_eq!((&told["mature_height"], told["water_need"].as_str()), (&json!([1200.0, 1800.0]), Some("low")), "{ty}");
    }
    // Renamed, it is the same plant: its id, its GUID and its links hold. So is its database.
    let id = run(&mut s, "plant_database", json!({"name": "Ours"}))["plants"][0]["id"].clone();
    assert!(id.as_u64().is_some());
    run(&mut s, "plant_database", json!({"name": "Ours", "set": {"guid": "Rosa nostra", "botanical": "Rosa nostra maior"}}));
    run(&mut s, "plant_database", json!({"name": "Ours", "rename": "Garden"}));
    let now = run(&mut s, "plant_database", json!({"name": "Garden"}));
    assert_eq!(
        (&now["plants"][0]["id"], now["plants"][0]["botanical"].as_str(), &now["plants"][0]["guid"]),
        (&id, Some("Rosa nostra maior"), &added["guid"])
    );
    assert_eq!(crate::plants::params::told(&s.model, &s.model.families["Tree"], "A").unwrap()["botanical"], "Rosa nostra maior");
    // What is no plant is refused, and so is a second database of a name.
    let e =
        refused(&mut s, "plant_database", json!({"name": "Garden", "set": {"guid": "Rosa nostra maior", "mature_height": [3000, 1000]}}));
    assert!(e.contains("mature height"), "{e}");
    let e = refused(&mut s, "plant_database", json!({"name": "Garden", "create": true}));
    assert!(e.contains("already"), "{e}");
    // Undo takes a change back.
    run(&mut s, "undo", json!({}));
    assert!(s.model.plant_database("Ours").is_some() && s.model.plant_database("Garden").is_none());
}

#[test]
fn a_linked_entry_cannot_be_deleted() {
    let mut s = with_tree();
    run(
        &mut s,
        "plant_database",
        json!({"name": "Ours", "add": {"botanical": "Rosa nostra", "habit": "shrub", "mature_height": [1000, 1500]}}),
    );
    run(
        &mut s,
        "plant_database",
        json!({"name": "Ours", "add": {"botanical": "Rosa altera", "habit": "shrub", "mature_height": [1000, 1500]}}),
    );
    run(&mut s, "type", json!({"category": "planting", "family": "Tree", "name": "Maple", "plant": "Rosa nostra"}));
    let e = refused(&mut s, "plant_database", json!({"name": "Ours", "delete": "Rosa nostra"}));
    assert_eq!(e, "plant_database: Plant Rosa nostra is linked by types Tree: Maple: relink them first");
    let e = refused(&mut s, "plant_database", json!({"name": "Ours", "remove": true}));
    assert!(e.contains("is linked by types Tree: Maple"), "{e}");
    // One no type links goes; relinked, so does the other.
    run(&mut s, "plant_database", json!({"name": "Ours", "delete": "Rosa altera"}));
    run(&mut s, "type", json!({"category": "planting", "family": "Tree", "name": "Maple", "plant": "Acer saccharum"}));
    run(&mut s, "plant_database", json!({"name": "Ours", "delete": "Rosa nostra"}));
    assert!(s.model.plant_database("Ours").is_some_and(|d| d.entries.is_empty()));
    // The project's copy of a plant the library has may go: the link falls back to the library's.
    run(&mut s, "plant_database", json!({"name": "Used from library", "remove": true}));
    let told = crate::plants::params::told(&s.model, &s.model.families["Tree"], "Maple").unwrap();
    assert_eq!(
        (told["botanical"].as_str(), told["source"].as_str().map(|x| x.starts_with("BIMCraft's plant library"))),
        (Some("Acer saccharum"), Some(true))
    );
    // A link to a plant nothing holds is refused by the model's own check, saying what to do.
    let mut broken = (*s.model).clone();
    broken.families.get_mut("Tree").unwrap().plants.get_mut("Maple").unwrap().plant = Some(guid_of("Nothing at all"));
    let e = broken.check().unwrap_err();
    assert!(e.contains("which no database holds: relink it or import its database"), "{e}");
}

#[test]
fn plant_search_matches_common_names_in_any_language_without_accents() {
    let mut s = Session::new();
    let found = |s: &mut Session, p: Value| -> (u64, Vec<String>) {
        let r = run(s, "plant_search", p);
        (r["total"].as_u64().unwrap(), list(&r["rows"]).iter().map(|x| x["botanical"].as_str().unwrap().to_string()).collect())
    };
    // By its botanical name, an English name, a German one, and a French one typed without its accent.
    for query in ["acer sacch", "sugar maple", "Zucker-Ahorn", "erable a sucre"] {
        let (total, rows) = found(&mut s, json!({"query": query}));
        assert!(total >= 1 && rows.contains(&"Acer saccharum".to_string()), "{query}: {rows:?}");
    }
    // Names that start with the text come first.
    let (_, rows) = found(&mut s, json!({"query": "acer"}));
    assert!(rows[0].starts_with("Acer "), "{rows:?}");
    // The filters: evergreen trees that bear -40 °C and shade, native to Northern America, 20 to 40 m.
    let r = run(
        &mut s,
        "plant_search",
        json!({"habit": "tree", "leaf": "evergreen", "light": "shade", "min_temp_c": -40, "region": "Northern America", "height": [20000, 40000], "limit": 1000}),
    );
    let rows = list(&r["rows"]);
    assert!(rows.len() >= 3 && rows.len() as u64 == r["total"].as_u64().unwrap(), "{}", r["total"]);
    for row in rows {
        let e = library().unwrap().find(row["botanical"].as_str().unwrap()).unwrap();
        assert!(e.habit.starts_with("tree_") && e.leaf.as_deref() == Some("evergreen") && e.min_temp_c.unwrap() <= -40.0, "{row}");
        assert!(e.mature_height.is_some_and(|h| h[1] >= 20000.0 && h[0] <= 40000.0) && row["source"] == "library");
    }
    // Pages, and the language names come in.
    let all = run(&mut s, "plant_search", json!({"limit": 5}));
    let next = run(&mut s, "plant_search", json!({"limit": 5, "offset": 5}));
    assert_eq!(all["total"], next["total"]);
    assert_ne!(all["rows"][0]["guid"], next["rows"][0]["guid"]);
    let de = run(&mut s, "plant_search", json!({"query": "Acer saccharum", "language": "de"}));
    assert_eq!(de["rows"][0]["common"], "Zucker-Ahorn");
    // A plant the project holds its own word on is listed once, as the project's.
    run(&mut s, "plant_database", json!({"name": "Ours", "copy_from_library": "Acer saccharum"}));
    let r = run(&mut s, "plant_search", json!({"query": "Acer saccharum"}));
    assert_eq!((r["total"].as_u64(), r["rows"][0]["source"].as_str()), (Some(1), Some("Ours")));
    assert_eq!(run(&mut s, "plant_search", json!({"query": "Acer saccharum", "source": "library"}))["rows"][0]["source"], "library");
    // What is no filter is refused.
    assert!(s.execute("plant_search", &json!({"habit": "bush"})).unwrap_err().contains("`habit`"));
    assert!(s.execute("plant_search", &json!({"source": "Theirs"})).unwrap_err().contains("no plant database"));
}

#[test]
fn plant_database_import_reads_xml_csv_and_json_and_reports_bad_rows_by_line() {
    let mut s = Session::new();
    // XML: two plants, one with no habit, and an attribute this version doesn't know.
    let xml = temp("garden.xml");
    std::fs::write(
        &xml,
        r#"<?xml version="1.0"?>
<plant-database name="Garden">
  <plant botanical="Rosa hortensis" habit="shrub" height_min="1000" height_max="1800" leaf="deciduous" light="full_sun;part_shade" bloom="6;7" scent="strong">
    <common lang="en">garden rose</common>
    <common lang="fr">rosier du jardin</common>
    <synonym>Rosa domestica</synonym>
    <source field="mature_height">our nursery</source>
  </plant>
  <plant botanical="Rosa sine" height_min="1000"/>
</plant-database>"#,
    )
    .unwrap();
    let r = run(&mut s, "plant_database_import", json!({"path": xml}));
    let _ = std::fs::remove_file(&xml);
    assert_eq!((r["name"].as_str(), r["read"].as_u64(), r["plants"].as_u64()), (Some("Garden"), Some(1), Some(1)), "{r}");
    assert_eq!(r["refused"].as_array().unwrap().len(), 1);
    assert_eq!(r["refused"][0]["line"], 9);
    assert!(r["refused"][0]["why"].as_str().unwrap().contains("no `habit`"), "{r}");
    assert_eq!(r["left_out"], json!(["attribute `scent` at line 3"]));
    let rose = &s.model.plant_database("Garden").unwrap().entries[0];
    assert_eq!(
        (rose.mature_height, rose.light.clone(), rose.bloom.clone()),
        (Some([1000.0, 1800.0]), Some(vec!["full_sun".into(), "part_shade".into()]), Some(vec![6, 7]))
    );
    assert_eq!(
        (rose.common["fr"].as_str(), rose.synonyms.clone(), rose.sources["mature_height"].as_str()),
        ("rosier du jardin", vec!["Rosa domestica".to_string()], "our nursery")
    );
    // CSV: a quoted name with a comma, a decimal comma, a bad row, and a column it doesn't know.
    let csv = temp("beds.csv");
    std::fs::write(
        &csv,
        "botanical,habit,height_min,height_max,common_en,common_de,price\n\
         Salvia prima,perennial,400,600,\"sage, first\",Salbei,12\n\
         Salvia mala,perennial,tall,600,bad sage,,3\n\
         \n\
         Salvia tertia,perennial,\"300,5\",500,third sage,,4\n",
    )
    .unwrap();
    let r = run(&mut s, "plant_database_import", json!({"path": csv}));
    let _ = std::fs::remove_file(&csv);
    assert_eq!((r["read"].as_u64(), r["left_out"].clone()), (Some(2), json!(["column `price`"])), "{r}");
    assert!(r["name"].as_str().unwrap().ends_with("beds"), "named after its file: {}", r["name"]);
    assert_eq!((r["refused"][0]["line"].as_u64(), r["refused"].as_array().unwrap().len()), (Some(3), 1));
    assert!(r["refused"][0]["why"].as_str().unwrap().contains("`height_min` is `tall`"), "{r}");
    let beds = s.model.plant_database(r["name"].as_str().unwrap()).unwrap();
    assert_eq!((beds.entries[0].common["en"].as_str(), beds.entries[1].mature_height), ("sage, first", Some([300.5, 500.0])));
    // JSON: the library's own form, with a key it doesn't know and a row that is no plant.
    let json_path = temp("more.json");
    std::fs::write(
        &json_path,
        json!({"name": "More", "entries": [
            {"botanical": "Thymus noster", "habit": "groundcover", "mature_height": [50, 100], "scent": "thyme"},
            {"botanical": "Thymus malus", "habit": "groundcover", "mature_height": [100, 50]},
            7
        ]})
        .to_string(),
    )
    .unwrap();
    let r = run(&mut s, "plant_database_import", json!({"path": json_path, "name": "Herbs"}));
    let _ = std::fs::remove_file(&json_path);
    assert_eq!(
        (r["name"].as_str(), r["read"].as_u64(), r["left_out"].clone()),
        (Some("Herbs"), Some(1), json!(["plant 1: `scent`"])),
        "{r}"
    );
    assert_eq!(list(&r["refused"]).iter().map(|x| x["line"].as_u64().unwrap()).collect::<Vec<_>>(), [2, 3]);
    // A plant in one database of the project is not read into another; a file with nothing to read is an error.
    let again = temp("again.csv");
    std::fs::write(&again, "botanical,habit,height_min,height_max\nThymus noster,groundcover,50,100\n").unwrap();
    let e = refused(&mut s, "plant_database_import", json!({"path": again, "name": "Twice"}));
    assert!(e.contains("is in database `Herbs` already"), "{e}");
    let r = run(&mut s, "plant_database_import", json!({"path": again, "name": "Herbs"}));
    assert_eq!((r["read"].as_u64(), r["plants"].as_u64()), (Some(1), Some(1)), "into its own database, it is the file's now");
    let _ = std::fs::remove_file(&again);
    assert!(s.execute("plant_database_import", &json!({"path": temp("none.xml")})).is_err());
    assert!(s.execute("plant_database_import", &json!({"path": temp("none.txt")})).unwrap_err().contains("`format`"));
}

#[test]
fn an_imported_entry_matching_the_library_takes_its_guid() {
    let mut s = with_tree();
    let csv = temp("matched.csv");
    // One the library has under its accepted name, one under a synonym, one it hasn't.
    std::fs::write(
        &csv,
        "botanical,habit,height_min,height_max,leaf\n\
         Acer saccharum,tree_round,20000,25000,deciduous\n\
         Andropogon gerardii,grass,1500,2000,\n\
         Acer nostrum,tree_round,5000,6000,\n",
    )
    .unwrap();
    let r = run(&mut s, "plant_database_import", json!({"path": csv, "name": "Ours"}));
    let _ = std::fs::remove_file(&csv);
    assert_eq!(r["matched_library"], json!(["Acer saccharum", "Andropogon gerardii"]));
    let ours = s.model.plant_database("Ours").unwrap();
    let by = |name: &str| ours.entries.iter().find(|e| e.botanical == name).unwrap().guid;
    assert_eq!(by("Acer saccharum"), library().unwrap().find("Acer saccharum").unwrap().guid);
    assert_eq!(by("Andropogon gerardii"), library().unwrap().find("Andropogon gerardi").unwrap().guid);
    assert_eq!(by("Acer nostrum"), guid_of("Acer nostrum"));
    // So a type linked to the library's maple reads the project's word on it.
    run(&mut s, "type", json!({"category": "planting", "family": "Tree", "name": "Maple", "plant": "Acer saccharum"}));
    let told = crate::plants::params::told(&s.model, &s.model.families["Tree"], "Maple").unwrap();
    assert_eq!((&told["mature_height"], told["source"].as_str()), (&json!([20000.0, 25000.0]), Some("Ours")));
    assert_eq!(s.model.plant_databases.len(), 1, "no second copy is kept");
}

#[test]
fn export_then_import_round_trips() {
    let mut s = Session::new();
    run(&mut s, "plant_database", json!({"name": "Ours", "copy_from_library": ["Acer saccharum", "Tsuga canadensis", "Sabal palmetto"]}));
    run(
        &mut s,
        "plant_database",
        json!({"name": "Ours", "add": {
        "botanical": "Rosa \"nostra\" <& co>", "synonyms": ["Rosa a; b"], "habit": "shrub", "mature_height": [1000.5, 1500],
        "common": {"en": "our rose, the \"best\"", "pt": "rosa nossa"}, "ph": [5.5, 7], "bloom": [5, 6], "light": ["full_sun"],
        "foliage_color": "#3a7f2b", "sources": {"mature_height": "measured, 2024"}}}),
    );
    let before = s.model.plant_database("Ours").unwrap().entries.clone();
    for format in ["xml", "csv", "json"] {
        let path = temp(&format!("round.{format}"));
        let r = run(&mut s, "plant_database_export", json!({"path": path, "name": "Ours"}));
        assert_eq!((r["plants"].as_u64(), r["format"].as_str()), (Some(4), Some(format)));
        let mut other = Session::new();
        let read = run(&mut other, "plant_database_import", json!({"path": path, "name": "Back"}));
        let _ = std::fs::remove_file(&path);
        assert_eq!(
            (read["read"].as_u64(), read["refused"].clone(), read["left_out"].clone()),
            (Some(4), json!([]), json!([])),
            "{format}: {read}"
        );
        let back = &other.model.plant_database("Back").unwrap().entries;
        for (a, b) in before.iter().zip(back) {
            // A synonym with a `;` in it is two in a file of columns; ids and sources are XML's and JSON's alone.
            let mut a = a.clone();
            if format != "json" {
                a.ids.clear();
                a.synonyms = a.synonyms.iter().flat_map(|x| x.split(';')).map(|x| x.trim().to_string()).collect();
            }
            if format == "csv" {
                a.sources.clear();
            }
            assert_eq!(&a, b, "{format}: {}", a.botanical);
        }
    }
    // The whole library goes out with its sources' licences at its head, and comes back the same plants.
    let path = temp("library.xml");
    let r = run(&mut s, "plant_database_export", json!({"path": path, "name": "library"}));
    let text = std::fs::read_to_string(&path).unwrap();
    assert_eq!(r["plants"].as_u64(), Some(library().unwrap().entries.len() as u64));
    assert!(text.contains("CC BY 3.0") && text.contains("USDA, NRCS") && text.contains("GBIF Secretariat"), "the licences go with it");
    let mut other = Session::new();
    let read = run(&mut other, "plant_database_import", json!({"path": path}));
    let _ = std::fs::remove_file(&path);
    assert_eq!((read["read"].as_u64(), read["refused"].clone()), (r["plants"].as_u64(), json!([])), "{}", read["refused"]);
    // Some plants by name, and what can't be asked.
    let path = temp("two.json");
    let r = run(&mut s, "plant_database_export", json!({"path": path, "guids": ["Acer saccharum", "Pinus banksiana"]}));
    let _ = std::fs::remove_file(&path);
    assert_eq!(r["plants"], 2);
    assert!(s.execute("plant_database_export", &json!({"path": temp("x.xml")})).unwrap_err().contains("`name`"));
    assert!(
        s.execute("plant_database_export", &json!({"path": temp("x.xml"), "name": "Theirs"})).unwrap_err().contains("no plant database")
    );
}

#[test]
fn a_planting_component_exports_as_a_geographic_element_with_its_plant_pset() {
    let mut s = with_tree();
    run(&mut s, "type", json!({"category": "planting", "family": "Tree", "name": "Maple", "plant": "Acer saccharum"}));
    run(&mut s, "component", json!({"family": "Tree", "type": "Maple", "at": [2000, 2000]}));
    run(
        &mut s,
        "family",
        json!({"name": "Bench", "category": "site", "types": {"A": {}},
        "forms": [{"profile": [[-800, -200], [800, -200], [800, 200], [-800, 200]], "to": 450}]}),
    );
    run(&mut s, "component", json!({"family": "Bench", "at": [5000, 2000]}));
    let path = temp("planting.ifc");
    run(&mut s, "export", json!({"format": "ifc", "path": path}));
    let text = std::fs::read_to_string(&path).unwrap();
    let _ = std::fs::remove_file(&path);
    let tree = text.lines().find(|l| l.contains("IFCGEOGRAPHICELEMENT(")).unwrap_or_else(|| panic!("no geographic element"));
    assert!(tree.contains("'Planting'") && tree.contains(".USERDEFINED."), "{tree}");
    let set = text.lines().find(|l| l.contains("IFCPROPERTYSET(") && l.contains("'BIMCraft_Planting'")).expect("its property set");
    let id = tree.split('=').next().unwrap().trim();
    let defined = text.lines().any(|l| {
        l.contains("IFCRELDEFINESBYPROPERTIES(")
            && l.contains(&format!("({id})"))
            && l.ends_with(&format!("{});", set.split('=').next().unwrap().trim()))
    });
    assert!(defined, "the set is the tree's");
    for (name, value) in [
        ("BotanicalName", "'Acer saccharum'"),
        ("CommonName", "'sugar maple'"),
        ("Family", "'Sapindaceae'"),
        ("LeafRetention", "'deciduous'"),
        ("MatureHeight", "'30480.0 30480.0'"),
    ] {
        assert!(
            text.lines().any(|l| l.contains("IFCPROPERTYSINGLEVALUE(") && l.contains(&format!("'{name}'")) && l.contains(value)),
            "{name} {value}"
        );
    }
    // What stands on the site is furniture.
    assert!(text.lines().any(|l| l.contains("IFCFURNITURE(") && l.contains("Bench")), "the bench");
}
