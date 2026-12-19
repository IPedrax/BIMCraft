//! Site > Planting, driven as a user drives it: a plant type placed with its age, a plant taken from the Plant
//! Database and placed, a planting area sketched, and a planting type's plant in Type Properties.

use super::*;

fn components(h: &Harness<BimApp>) -> Vec<bimcraft_core::model::Component> {
    h.state().session.model.elements.values().filter_map(|e| if let Element::Component(c) = e { Some(c.clone()) } else { None }).collect()
}

#[test]
fn place_plant_places_a_plant_type_with_its_age_from_the_options_bar() {
    let mut h = app("");
    press(&mut h, "Site");
    press(&mut h, "Place Plant");
    press(&mut h, "Generic Shrub: Default");
    assert_eq!(h.state().tool, Tool::Component);
    // Full grown unless it says: one placed as it is, one at two years, one planted at 600 mm.
    click(&mut h, P2(0.0, 0.0));
    type_into(&mut h, "Age (years):", "2");
    click(&mut h, P2(4000.0, 0.0));
    type_into(&mut h, "Age (years):", "");
    type_into(&mut h, "Planted Height:", "600");
    click(&mut h, P2(8000.0, 0.0));
    let made = components(&h);
    assert_eq!(made.len(), 3, "{}", h.state().status.text);
    assert!(made.iter().all(|c| c.family == "Generic Shrub"));
    assert!(made[0].params.is_empty(), "{:?}", made[0].params);
    assert_eq!(made[1].params.get("Age"), Some(&json!(2.0)));
    assert_eq!(made[2].params.get("Planted Height"), Some(&json!(600.0)));
    // What is no number of years is said, and nothing is placed.
    type_into(&mut h, "Age (years):", "old");
    click(&mut h, P2(12000.0, 0.0));
    assert!(h.state().status.error && h.state().status.text.contains("not a number of years"), "{}", h.state().status.text);
    assert_eq!(components(&h).len(), 3);
}

#[test]
fn a_plant_of_the_database_is_placed_from_the_dialog() {
    let mut h = app("");
    press(&mut h, "Site");
    press(&mut h, "Place Plant");
    press(&mut h, "From Database…");
    assert!(h.state().plants_dialog.is_some());
    type_into(&mut h, "Search:", "Acer saccharum");
    press(&mut h, "Acer saccharum");
    press(&mut h, "Place This Plant");
    // Its type is made in the generic family of its habit, the dialog is gone, and the next click places it.
    assert!(h.state().plants_dialog.is_none(), "{}", h.state().status.text);
    assert_eq!(h.state().tool, Tool::Component);
    let (family, ty) = h.state().component.clone().expect("a plant to place");
    assert_eq!(ty, "Acer saccharum");
    assert!(h.state().session.model.families[&family].plants.contains_key("Acer saccharum"));
    click(&mut h, P2(2000.0, 2000.0));
    let made = components(&h);
    assert_eq!((made.len(), made[0].type_name.as_str()), (1, "Acer saccharum"), "{}", h.state().status.text);
}

#[test]
fn a_planting_area_is_sketched_and_planted_with_the_plant_picked() {
    let mut h = app("");
    press(&mut h, "Site");
    press(&mut h, "Place Plant");
    press(&mut h, "Generic Grass: Default");
    key(&mut h, Key::Escape);
    press(&mut h, "Site");
    press(&mut h, "Planting Area");
    assert!(h.query_by_label("Modify | Create Planting Area Boundary").is_some());
    assert!(h.query_by_label_contains("Generic Grass: Default").is_some(), "the Options Bar says what it is planted with");
    type_into(&mut h, "Density (plants/m²):", "4");
    press(&mut h, "Rectangle");
    click(&mut h, P2(0.0, 0.0));
    click(&mut h, P2(5000.0, 4000.0));
    press(&mut h, "Finish Edit Mode");
    let made = ids(&h, "planting");
    assert_eq!(made.len(), 1, "{}", h.state().status.text);
    let Some(Element::PlantingArea(a)) = h.state().session.model.elements.get(made[0]) else { panic!("a planting area") };
    assert_eq!((a.density, a.mix.len(), a.mix[0].family.as_str(), a.host), (4.0, 1, "Generic Grass", None));
    assert_eq!(bimcraft_core::site::planting::count(a), 80);
    // Selected, Properties shows how many plants it holds.
    h.state_mut().selection = made.clone();
    h.run();
    assert!(h.query_by_label("Density").is_some() && h.query_by_label("Count").is_some());
}

#[test]
fn a_planting_types_type_properties_show_its_plant_and_offer_the_family_that_draws_it() {
    // A conifer linked to a type of the round tree family: its values are shown, and the conical family is offered.
    let l = bimcraft_core::plants::library().unwrap();
    let conifer = l.entries.iter().find(|e| e.habit == "tree_conical").expect("a conical tree").botanical.clone();
    let link = json!({"category": "planting", "family": "Generic Tree - Round", "name": "Fir", "plant": conifer});
    let place = json!({"family": "Generic Tree - Round", "type": "Fir", "at": [0, 0]});
    let mut h = app(&format!("type {link}\ncomponent {place}"));
    let tree = ids(&h, "component")[0];
    h.state_mut().selection = vec![tree];
    h.run();
    press(&mut h, "Edit Type");
    assert!(h.state().family_dialog.is_some());
    assert!(h.query_by_label("Botanical Name").is_some() && h.query_all_by_label(&conifer).next().is_some());
    assert!(h.query_by_label_contains("Generic Tree - Conical draws it").is_some());
    // Unlink, at the end of the table, empties its rows; the type stays.
    h.get_by_label("Unlink").scroll_to_me();
    h.run();
    press(&mut h, "Unlink");
    let error = h.state().family_dialog.as_ref().and_then(|d| d.error.clone());
    assert!(h.state().session.model.families["Generic Tree - Round"].plants.get("Fir").is_none(), "{error:?}");
    assert!(h.state().family_dialog.is_some());
}
