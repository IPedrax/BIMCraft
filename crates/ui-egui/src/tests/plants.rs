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
    assert!(!rows.is_empty() && rows.len() < 30 && rows.iter().all(|r| r.habit == "palm"), "{}", rows.len());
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
    type_into(&mut h, "Common name:", "our maple");
    type_into(&mut h, "Height to:", "35000");
    press(&mut h, "Change Plant");
    assert_eq!(dialog(&h).error, "");
    let m = &h.state().session.model;
    let (plant, _) = m.plant(guid).unwrap();
    assert_eq!((plant.common["en"].as_str(), plant.mature_height), ("our maple", [30480.0, 35000.0]));
    assert_eq!(plant.common["de"], "Zucker-Ahorn", "its other names stay");
    // What is no height stays in the dialog, said.
    type_into(&mut h, "Height from:", "tall");
    press(&mut h, "Change Plant");
    assert!(!dialog(&h).error.is_empty());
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
        press(&mut h, "Copy to Project to Edit");
        save(&mut h, "copied");
        press(&mut h, "Sources and licences…");
        save(&mut h, "sources");
    }
}
