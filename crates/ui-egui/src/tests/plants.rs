//! Manage > Plant Database, driven as a user drives it.

use super::*;

/// A project with a planting family `Tree` of one type.
fn with_tree() -> Harness<'static, BimApp> {
    let family = json!({"name": "Tree", "category": "planting", "types": {"A": {}},
        "forms": [{"profile": [[-100, -100], [100, -100], [100, 100], [-100, 100]], "to": 3000}]});
    app(&format!("family {family}"))
}

fn dialog<'a>(h: &'a Harness<BimApp>) -> &'a crate::plants::PlantsDialog {
    h.state().plants_dialog.as_ref().expect("the Plant Database")
}

/// The row of `botanical` picked, as a click on its name picks it.
fn pick_plant(h: &mut Harness<BimApp>, botanical: &str) {
    press(h, botanical);
    let guid = dialog(h).rows.iter().find(|r| r.botanical == botanical).map(|r| r.guid.clone());
    assert_eq!(dialog(h).picked, guid, "{botanical} is picked");
}

#[test]
fn plant_database_opens_from_manage_and_lists_the_library() {
    let mut h = app("");
    assert!(!bimcraft_core::plants::loaded() || h.state().plants_dialog.is_none());
    press(&mut h, "Manage");
    press(&mut h, "Plant Database");
    let count = bimcraft_core::plants::library().unwrap().entries.len();
    assert_eq!(dialog(&h).rows.len(), count, "every plant of the library, though few are laid out");
    assert!(dialog(&h).error.is_empty());
    // The sources and their licences are a click away.
    press(&mut h, "Sources and licences…");
    assert!(dialog(&h).sources);
    assert!(h.query_by_label_contains("World Checklist of Vascular Plants").is_some());
    h.state_mut().plants_dialog.as_mut().unwrap().sources = false;
    h.run();
    press(&mut h, "Close");
    assert!(h.state().plants_dialog.is_none());
    // And by its shortcut.
    shortcut(&mut h, "PD");
    assert!(h.state().plants_dialog.is_some());
}

#[test]
fn searching_filters_the_table() {
    let mut h = app("");
    h.state_mut().open_plant_database();
    h.run();
    let all = dialog(&h).rows.len();
    // Any name in any language, accents or not.
    for (typed, found) in [
        ("sugar maple", "Acer saccharum"),
        ("zucker-ahorn", "Acer saccharum"),
        ("erable a sucre", "Acer saccharum"),
        ("tsuga canad", "Tsuga canadensis"),
    ] {
        type_into(&mut h, "Search:", typed);
        h.run();
        let rows = &dialog(&h).rows;
        assert!(rows.len() < all / 10 && rows.iter().any(|r| r.botanical == found), "{typed}: {} rows", rows.len());
    }
    type_into(&mut h, "Search:", "no such plant anywhere");
    h.run();
    assert!(dialog(&h).rows.is_empty());
    // A filter narrows it too: the palms.
    h.state_mut().plants_dialog.as_mut().unwrap().search.clear();
    h.state_mut().plants_dialog.as_mut().unwrap().habit = "palm".into();
    h.run();
    let rows = &dialog(&h).rows;
    let palms = bimcraft_core::plants::library().unwrap().entries.iter().filter(|e| e.habit == "palm").count();
    assert!(palms > 0 && rows.len() == palms && rows.iter().all(|r| r.habit == "palm"), "{} of {palms}", rows.len());
}

#[test]
fn copy_to_project_makes_an_editable_entry() {
    let mut h = app("");
    h.state_mut().open_plant_database();
    h.run();
    type_into(&mut h, "Search:", "Acer saccharum");
    h.run();
    pick_plant(&mut h, "Acer saccharum");
    // The library's is read-only: it is copied to a database of the project.
    type_into(&mut h, "Into:", "Garden");
    press(&mut h, "Copy to Project to Edit");
    assert_eq!(dialog(&h).error, "");
    let guid = bimcraft_core::plants::guid_of("Acer saccharum");
    {
        let m = &h.state().session.model;
        let (plant, database) = m.plant(guid).expect("the plant");
        assert_eq!((plant.botanical.as_str(), database), ("Acer saccharum", Some("Garden")));
    }
    assert_eq!(dialog(&h).rows.iter().find(|r| r.botanical == "Acer saccharum").map(|r| r.source.as_str()), Some("Garden"));
    // There it is changed: its name here, and how tall it grows.
    assert_eq!(dialog(&h).edit.common, "sugar maple");
    fill(&mut h, "Common name:", "our maple");
    fill(&mut h, "Height to:", "35000");
    press(&mut h, "Change Plant");
    assert_eq!(dialog(&h).error, "");
    let m = &h.state().session.model;
    let (plant, _) = m.plant(guid).unwrap();
    assert_eq!((plant.common["en"].as_str(), plant.mature_height), ("our maple", Some([30480.0, 35000.0])));
    assert_eq!(plant.common["de"], "Zucker-Ahorn", "its other names stay");
    // Both ends cleared: a plant with no height known, as the library has a few; and typed again.
    type_into(&mut h, "Height from:", " ");
    type_into(&mut h, "Height to:", " ");
    press(&mut h, "Change Plant");
    assert_eq!(dialog(&h).error, "");
    assert_eq!(h.state().session.model.plant(guid).unwrap().0.mature_height, None);
    type_into(&mut h, "Height to:", "35000");
    // What is no height stays in the dialog, said.
    fill(&mut h, "Height from:", "tall");
    press(&mut h, "Change Plant");
    assert!(!dialog(&h).error.is_empty());
}

/// The text field `label` scrolled into sight and typed into.
fn fill(h: &mut Harness<BimApp>, label: &str, text: &str) {
    h.get_by_role_and_label(Role::TextInput, label).scroll_to_me();
    h.run();
    type_into(h, label, text);
}

#[test]
fn a_plant_of_ones_own_is_made_changed_and_deleted_in_the_dialog() {
    let mut h = app("");
    h.state_mut().open_plant_database();
    h.run();
    press(&mut h, "New Plant…");
    // Nothing is a plant without a name, nor with half a height, said in the dialog, the form kept.
    fill(&mut h, "Height from:", "1000");
    press(&mut h, "Add Plant");
    assert!(dialog(&h).error.contains("mature height"), "{}", dialog(&h).error);
    fill(&mut h, "Height to:", "1800");
    press(&mut h, "Add Plant");
    assert!(!dialog(&h).error.is_empty() && !dialog(&h).error.contains("mature height"), "{}", dialog(&h).error);
    fill(&mut h, "Botanical name:", "Rosa hortensis");
    fill(&mut h, "Common name:", "garden rose");
    fill(&mut h, "Spread from:", "900");
    fill(&mut h, "Spread to:", "1500");
    fill(&mut h, "Years to maturity:", "6");
    fill(&mut h, "Coldest (°C):", "-20");
    fill(&mut h, "Flower colour:", "#e04060");
    for month in ["June", "July"] {
        h.get_by_label(month).scroll_to_me();
        h.run();
        press(&mut h, month);
    }
    type_into(&mut h, "Into:", "Garden");
    press(&mut h, "Add Plant");
    assert_eq!(dialog(&h).error, "");
    let guid = bimcraft_core::plants::guid_of("Rosa hortensis");
    let held = |h: &Harness<BimApp>| h.state().session.model.plant(guid).map(|(e, d)| (e.clone(), d.map(String::from)));
    let (e, database) = held(&h).expect("the plant");
    assert_eq!((database.as_deref(), e.habit.as_str(), e.common["en"].as_str()), (Some("Garden"), "shrub", "garden rose"));
    assert_eq!((e.mature_height, e.mature_spread, e.years_to_mature), (Some([1000.0, 1800.0]), Some([900.0, 1500.0]), Some(6.0)));
    assert_eq!((e.bloom, e.flower_color.as_deref(), e.min_temp_c), (Some(vec![6, 7]), Some("#e04060"), Some(-20.0)));
    assert_eq!(e.hardiness_zone, Some(6), "its zone by the coldest it bears: -4 °F");
    // It is picked where it is, and changed there: any field, a blank one emptied.
    assert_eq!((dialog(&h).picked.clone(), dialog(&h).source.as_deref()), (Some(guid.to_string()), Some("Garden")));
    h.state_mut().plants_dialog.as_mut().unwrap().edit.years.clear();
    fill(&mut h, "Soil:", "loam, sand");
    h.get_by_label("Change Plant").scroll_to_me();
    h.run();
    press(&mut h, "Change Plant");
    assert_eq!(dialog(&h).error, "");
    let (e, _) = held(&h).unwrap();
    assert_eq!((e.years_to_mature, e.soil), (None, Some(vec!["loam".to_string(), "sand".into()])));
    h.get_by_label("Delete Plant").scroll_to_me();
    h.run();
    press(&mut h, "Delete Plant");
    assert_eq!(dialog(&h).error, "");
    assert!(held(&h).is_none());
}

#[test]
fn a_duplicate_begins_with_the_plants_values_and_is_a_plant_of_its_own() {
    let mut h = app("");
    h.state_mut().open_plant_database();
    h.run();
    type_into(&mut h, "Search:", "Acer saccharum");
    pick_plant(&mut h, "Acer saccharum");
    h.get_by_label("Duplicate…").scroll_to_me();
    h.run();
    press(&mut h, "Duplicate…");
    assert_eq!(dialog(&h).edit.botanical, "Acer saccharum (copy)");
    fill(&mut h, "Botanical name:", "Acer saccharum 'Column'");
    fill(&mut h, "Height from:", "9000");
    fill(&mut h, "Height to:", "12000");
    type_into(&mut h, "Into:", "Garden");
    press(&mut h, "Add Plant");
    assert_eq!(dialog(&h).error, "");
    let m = &h.state().session.model;
    let first = bimcraft_core::plants::library().unwrap().entries.iter().find(|e| e.botanical == "Acer saccharum").unwrap();
    let guid = bimcraft_core::plants::guid_of("Acer saccharum 'Column'");
    let (e, _) = m.plant(guid).expect("the cultivar");
    assert!(guid != first.guid && e.ids.is_empty() && e.synonyms.is_empty());
    assert_eq!(
        (&e.family, &e.leaf, &e.flower_color, e.mature_height),
        (&first.family, &first.leaf, &first.flower_color, Some([9000.0, 12000.0]))
    );
    // What was typed is from no source; the rest keeps its own.
    assert!(!e.sources.contains_key("mature_height") && e.sources.get("leaf") == first.sources.get("leaf"));
    // Cancel gives the picked plant back.
    h.get_by_label("Duplicate…").scroll_to_me();
    h.run();
    press(&mut h, "Duplicate…");
    press(&mut h, "Cancel");
    assert!(dialog(&h).form == crate::plants::Form::Picked && dialog(&h).edit.botanical == "Acer saccharum 'Column'");
}

#[test]
fn use_for_type_links_the_selected_plant() {
    let mut h = with_tree();
    h.state_mut().open_plant_database();
    h.run();
    assert_eq!(dialog(&h).family, "Tree", "the project's planting family");
    type_into(&mut h, "Search:", "tsuga canadensis");
    h.run();
    pick_plant(&mut h, "Tsuga canadensis");
    assert_eq!(dialog(&h).type_name, "eastern hemlock", "a type named after the plant");
    press(&mut h, "Use for Type");
    assert_eq!(dialog(&h).error, "");
    let m = &h.state().session.model;
    let told = bimcraft_core::plants::params::told(m, &m.families["Tree"], "eastern hemlock").expect("its plant");
    assert_eq!(
        (told["linked"].as_bool(), told["botanical"].as_str(), told["leaf"].as_str()),
        (Some(true), Some("Tsuga canadensis"), Some("evergreen"))
    );
    // The plant is kept with the project, and the dialog lists that database.
    assert!(m.plant_database("Used from library").is_some());
    assert!(h.query_by_label_contains("Used from library (1)").is_some());
    // Without a type's name there is nothing to give it to.
    h.state_mut().plants_dialog.as_mut().unwrap().type_name.clear();
    h.run();
    press(&mut h, "Use for Type");
    assert!(!dialog(&h).error.is_empty());
}

/// A fetcher that has a picture for every plant but the ones it is told it has none for, and remembers what it was asked.
#[derive(Default)]
struct Painter {
    asked: std::sync::Mutex<Vec<String>>,
    none: bool,
}

impl bimcraft_core::geo::GeoSource for Painter {
    fn overpass(&self, _: &bimcraft_core::geo::Bbox, _: &str) -> Result<bimcraft_core::geo::Reply, String> {
        Err("no buildings here".into())
    }

    fn attribution(&self, _: &str) -> String {
        String::new()
    }

    fn plant_picture(&self, botanical: &str) -> Result<Option<bimcraft_core::geo::Picture>, String> {
        self.asked.lock().unwrap().push(botanical.to_string());
        if self.none {
            return Ok(None);
        }
        let from = format!("https://en.wikipedia.org/wiki/{}", botanical.replace(' ', "_"));
        Ok(Some(bimcraft_core::geo::Picture { rgba: [30, 140, 60, 255].repeat(64 * 48), width: 64, height: 48, from, cached: false }))
    }
}

/// Frames until the picture asked for has come, or not.
fn picture_settled(h: &mut Harness<BimApp>) {
    for _ in 0..300 {
        h.run();
        if !dialog(h).picture_waiting() {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    panic!("the picture never came");
}

#[test]
fn a_picture_is_fetched_only_once_ticked_and_shown_with_its_caution() {
    let mut h = app("");
    let painter = std::sync::Arc::new(Painter::default());
    h.state_mut().session.geo = Some(painter.clone());
    h.state_mut().open_plant_database();
    h.run();
    type_into(&mut h, "Search:", "acer saccharum");
    h.run();
    pick_plant(&mut h, "Acer saccharum");
    // Off unless ticked: nothing is asked of the network.
    assert!(!dialog(&h).pictures && dialog(&h).picture_of().is_none());
    assert!(painter.asked.lock().unwrap().is_empty());
    press(&mut h, "Show a picture from the internet");
    picture_settled(&mut h);
    assert_eq!(*painter.asked.lock().unwrap(), ["Acer saccharum"]);
    assert_eq!(dialog(&h).picture_of(), Some(("Acer saccharum", Some("https://en.wikipedia.org/wiki/Acer_saccharum"))));
    assert!(h.query_by_label_contains("It may show another plant").is_some(), "the caution");
    assert!(h.query_by_label_contains("https://en.wikipedia.org/wiki/Acer_saccharum").is_some(), "where it is from");
    // The same plant is not asked for again; another is.
    h.run();
    assert_eq!(painter.asked.lock().unwrap().len(), 1);
    type_into(&mut h, "Search:", "tsuga canadensis");
    h.run();
    pick_plant(&mut h, "Tsuga canadensis");
    picture_settled(&mut h);
    assert_eq!(painter.asked.lock().unwrap().last().map(String::as_str), Some("Tsuga canadensis"));
    // The tick is kept while the app runs, for the next time the dialog opens; unticked, nothing more is asked.
    press(&mut h, "Show a picture from the internet");
    assert!(!dialog(&h).pictures && dialog(&h).picture_of().is_none());
    assert!(!h.state().plant_pictures);
    let asked = painter.asked.lock().unwrap().len();
    type_into(&mut h, "Search:", "acer saccharum");
    h.run();
    pick_plant(&mut h, "Acer saccharum");
    assert_eq!(painter.asked.lock().unwrap().len(), asked);
}

#[test]
fn a_plant_without_a_picture_says_so_and_no_network_greys_the_tick() {
    let mut h = app("");
    h.state_mut().session.geo = Some(std::sync::Arc::new(Painter { none: true, ..Painter::default() }));
    h.state_mut().open_plant_database();
    h.run();
    type_into(&mut h, "Search:", "acer saccharum");
    h.run();
    pick_plant(&mut h, "Acer saccharum");
    press(&mut h, "Show a picture from the internet");
    picture_settled(&mut h);
    assert_eq!(dialog(&h).picture_of(), Some(("Acer saccharum", None)));
    assert!(h.query_by_label_contains("No picture was found").is_some());
    // A BIMCraft with no fetcher cannot be ticked.
    let mut h = app("");
    h.state_mut().open_plant_database();
    h.run();
    type_into(&mut h, "Search:", "acer saccharum");
    h.run();
    pick_plant(&mut h, "Acer saccharum");
    press(&mut h, "Show a picture from the internet");
    assert!(!dialog(&h).pictures);
}

#[test]
fn the_table_fills_the_dialog_the_filters_are_one_row_and_a_row_is_picked_anywhere_along_it() {
    let mut h = app("");
    h.set_size(vec2(1400.0, 900.0));
    h.state_mut().open_plant_database();
    h.run();
    h.run();
    assert!(dialog(&h).table_height > 0.55 * 900.0, "the table is {} tall in a window of 900", dialog(&h).table_height);
    // The search and the five filters stand in one row.
    let search = h.get_by_label("Search:").rect().center().y;
    for filter in ["Habit", "Light", "Leaf", "Water", "Native to"] {
        let y = h.get_all_by_value(filter).map(|n| n.rect().center().y).min_by(f32::total_cmp).unwrap();
        assert!((y - search).abs() < 6.0, "{filter} is at {y}, the search at {search}");
    }
    // A row is as wide as the table, and a click at its far end picks it.
    let first = dialog(&h).rows[0].clone();
    let row = h.get_by_label(&first.botanical).rect();
    assert!(row.width() > 500.0, "a row is {} wide", row.width());
    click_at(&mut h, egui::pos2(row.right() - 12.0, row.center().y));
    assert_eq!(dialog(&h).picked.as_deref(), Some(first.guid.as_str()));
}

/// The Plant Database in the three looks, written to `BIMCRAFT_SITE_DUMP` when it is set (nothing otherwise).
#[test]
fn plant_database_screenshots() {
    let Ok(folder) = std::env::var("BIMCRAFT_SITE_DUMP") else { return };
    std::fs::create_dir_all(&folder).unwrap();
    for look in ["Light", "Dark", "Dark UI, Light Canvas"] {
        let mut h = with_tree();
        press(&mut h, "View");
        press(&mut h, "Dark Mode");
        pick(&mut h, Role::RadioButton, look);
        press(&mut h, "Manage");
        let tag = look.replace([' ', ','], "");
        let save = |h: &mut Harness<BimApp>, name: &str| {
            h.render().unwrap().save(std::path::Path::new(&folder).join(format!("plants-{tag}-{name}.png"))).unwrap();
        };
        save(&mut h, "manage");
        press(&mut h, "Plant Database");
        save(&mut h, "library");
        type_into(&mut h, "Search:", "acer sacch");
        h.run();
        pick_plant(&mut h, "Acer saccharum");
        save(&mut h, "picked");
        h.state_mut().session.geo = Some(std::sync::Arc::new(Painter::default()));
        press(&mut h, "Show a picture from the internet");
        picture_settled(&mut h);
        save(&mut h, "picture");
        press(&mut h, "Copy to Project to Edit");
        save(&mut h, "copied");
        press(&mut h, "New Plant…");
        save(&mut h, "new");
        press(&mut h, "Cancel");
        press(&mut h, "Sources and licences…");
        save(&mut h, "sources");
    }
}
