//! Site > Landscape's planting, driven as a user drives it: a plant type placed with its age, a plant taken from the
//! Plant Database and placed, a planting area drawn with the plant picked and changed afterwards, and a plant type's
//! look (3D model, plan symbol, line style) picked in Type Properties.

use super::*;

fn components(h: &Harness<BimApp>) -> Vec<bimcraft_core::model::Component> {
    h.state().session.model.elements.values().filter_map(|e| if let Element::Component(c) = e { Some(c.clone()) } else { None }).collect()
}

/// The list `label` opened, scrolled into sight first as a user would.
fn open_list(h: &mut Harness<BimApp>, label: &str) {
    h.get_by_role_and_label(Role::ComboBox, label).scroll_to_me();
    h.run();
    pick(h, Role::ComboBox, label);
}

fn type_value(h: &Harness<BimApp>, ty: &str, key: &str) -> Value {
    h.state().session.model.families["Plant"].types[ty].get(key).cloned().unwrap_or(Value::Null)
}

#[test]
fn place_plant_places_a_plant_type_with_its_age_from_the_options_bar() {
    let mut h = app("");
    press(&mut h, "Site");
    press(&mut h, "Place Plant");
    press(&mut h, "Plant: Generic Shrub");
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
    assert!(made.iter().all(|c| c.family == "Plant" && c.type_name == "Generic Shrub"));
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
    // Its type is made in the plant family with the model of how it grows (an oval tree), the dialog is gone, and the next
    // click places it.
    assert!(h.state().plants_dialog.is_none(), "{}", h.state().status.text);
    assert_eq!(h.state().tool, Tool::Component);
    assert_eq!(h.state().component.clone(), Some(("Plant".to_string(), "Acer saccharum".to_string())));
    assert_eq!(type_value(&h, "Acer saccharum", "Model"), json!("Oval Tree"));
    click(&mut h, P2(2000.0, 2000.0));
    let made = components(&h);
    assert_eq!((made.len(), made[0].type_name.as_str()), (1, "Acer saccharum"), "{}", h.state().status.text);
}

#[test]
fn a_planting_area_is_drawn_with_the_plant_picked_and_its_plants_changed_afterwards() {
    let mut h = app("");
    press(&mut h, "Site");
    press(&mut h, "Planting Area");
    assert!(h.query_by_label("Modify | Create Planting Area Boundary").is_some());
    // The plant it is planted with, picked on the Options Bar.
    pick(&mut h, Role::ComboBox, "Plant:");
    press(&mut h, "Plant: Generic Tree");
    type_into(&mut h, "Density (plants/m²):", "2");
    press(&mut h, "Rectangle");
    click(&mut h, P2(0.0, 0.0));
    click(&mut h, P2(5000.0, 4000.0));
    press(&mut h, "Finish Edit Mode");
    let made = ids(&h, "planting");
    assert_eq!(made.len(), 1, "{}", h.state().status.text);
    let area = |h: &Harness<BimApp>| match h.state().session.model.elements.get(made[0]) {
        Some(Element::PlantingArea(a)) => a.clone(),
        _ => panic!("a planting area"),
    };
    let a = area(&h);
    assert_eq!((a.density, a.mix.len(), a.mix[0].type_name.as_str(), a.host), (2.0, 1, "Generic Tree", None));
    assert_eq!(bimcraft_core::site::planting::count(&a), 40);
    // Selected, Properties has its plants: one changed to the shrub, then a second added, half each.
    h.state_mut().selection = made.clone();
    h.run();
    assert!(h.query_by_label("Density").is_some() && h.query_by_label("Count").is_some());
    open_list(&mut h, "Plant 1");
    press(&mut h, "Plant: Generic Shrub");
    press(&mut h, "Apply Plants");
    assert_eq!(area(&h).mix[0].type_name, "Generic Shrub", "{}", h.state().status.text);
    press(&mut h, "Add Plant");
    press(&mut h, "Apply Plants");
    let a = area(&h);
    assert_eq!(a.mix.len(), 2, "{}", h.state().status.text);
    assert_eq!(a.mix.iter().map(|s| s.share).sum::<f64>(), 100.0);
    // Bake makes them single plants.
    press(&mut h, "Bake");
    assert!(h.state().session.model.elements.get(made[0]).is_none(), "{}", h.state().status.text);
    assert_eq!(components(&h).len(), 40);
}

#[test]
fn a_plant_types_model_symbol_and_line_style_are_picked_in_type_properties() {
    // A conifer linked to a type of the plant family drawn as a round tree.
    let l = bimcraft_core::plants::library().unwrap();
    let conifer = l.entries.iter().find(|e| e.habit == "tree_conical").expect("a conical tree").botanical.clone();
    let link = json!({"category": "planting", "family": "Plant", "name": "Fir", "plant": conifer});
    let place = json!({"family": "Plant", "type": "Fir", "at": [0, 0]});
    let mut h = app(&format!("type {link}\ncomponent {place}"));
    let tree = ids(&h, "component")[0];
    h.state_mut().selection = vec![tree];
    h.run();
    // Linked, it took the model and symbol of how it grows, a conical tree, at once: nothing to offer.
    assert_eq!((type_value(&h, "Fir", "Model"), type_value(&h, "Fir", "Plan Symbol")), (json!("Conical Tree"), json!("Conifer")));
    press(&mut h, "Edit Type");
    assert!(h.state().family_dialog.is_some());
    assert!(h.query_by_label("Botanical Name").is_some() && h.query_all_by_label(&conifer).next().is_some());
    assert!(h.query_by_label("Use Conical Tree").is_none(), "its shape is its plant's already");
    // Picked from the lists: a palm's model, the Starburst symbol, the Medium Lines style.
    open_list(&mut h, "3D Model");
    press(&mut h, "Palm");
    open_list(&mut h, "Plan Symbol");
    h.get_by_label("Starburst").scroll_to_me();
    h.run();
    press(&mut h, "Starburst");
    open_list(&mut h, "Plan Line Style");
    press(&mut h, "Medium Lines");
    press(&mut h, "OK");
    assert_eq!(type_value(&h, "Fir", "Model"), json!("Palm"), "{}", h.state().status.text);
    assert_eq!(type_value(&h, "Fir", "Plan Symbol"), json!("Starburst"));
    assert_eq!(type_value(&h, "Fir", "Plan Line Style"), json!("Medium Lines"));
    // Its shape differs from its plant's now: one click gives it back, OK keeps it.
    press(&mut h, "Edit Type");
    h.get_by_label("Use Conical Tree").scroll_to_me();
    h.run();
    press(&mut h, "Use Conical Tree");
    press(&mut h, "OK");
    assert_eq!((type_value(&h, "Fir", "Model"), type_value(&h, "Fir", "Plan Symbol")), (json!("Conical Tree"), json!("Conifer")));
    // Unlink, at the end of the table, empties its rows; the type stays.
    press(&mut h, "Edit Type");
    h.get_by_label("Unlink").scroll_to_me();
    h.run();
    press(&mut h, "Unlink");
    let error = h.state().family_dialog.as_ref().and_then(|d| d.error.clone());
    assert!(!h.state().session.model.families["Plant"].plants.contains_key("Fir"), "{error:?}");
    assert!(h.state().family_dialog.is_some());
}

/// A plant type's values: typed in Type Properties where it has no plant; linked, its database's greyed and only what the
/// database leaves empty typed.
#[test]
fn a_plant_types_values_are_typed_unless_its_database_gives_them() {
    let mut h = app(r#"component {"family": "Plant", "type": "Generic Tree", "at": [0, 0]}"#);
    h.set_size(vec2(1280.0, 900.0));
    let tree = ids(&h, "component")[0];
    h.state_mut().selection = vec![tree];
    h.run();
    let typed = |h: &Harness<BimApp>, label: &str| h.query_by_role_and_label(Role::TextInput, label).is_some();
    // No plant: every value is typed.
    press(&mut h, "Edit Type");
    for label in ["Botanical Name", "Common Name", "Flower Colour"] {
        assert!(typed(&h, label), "{label} is not typed with no plant");
    }
    h.get_by_role_and_label(Role::TextInput, "Common Name").scroll_to_me();
    h.run();
    type_into(&mut h, "Common Name", "village oak");
    h.get_by_role_and_label(Role::TextInput, "Mature Height").scroll_to_me();
    h.run();
    type_into(&mut h, "Mature Height", "9000, 11000");
    press(&mut h, "OK");
    let plant = |h: &Harness<BimApp>| {
        let m = &h.state().session.model;
        bimcraft_core::plants::params::told(m, &m.families["Plant"], "Generic Tree").unwrap()
    };
    assert_eq!((plant(&h)["common"].clone(), plant(&h)["mature_height"].clone()), (json!("village oak"), json!([9000.0, 11000.0])));
    // A value that isn't one is refused and says why; the dialog stays.
    press(&mut h, "Edit Type");
    h.get_by_role_and_label(Role::TextInput, "Mature Height").scroll_to_me();
    h.run();
    type_into(&mut h, "Mature Height", "tall");
    press(&mut h, "OK");
    let error = h.state().family_dialog.as_ref().and_then(|d| d.error.clone()).unwrap_or_default();
    assert!(error.contains("Mature Height") && error.contains("tall"), "{error}");
    press(&mut h, "Cancel");
    // Linked: what its database gives is shown, not typed; what it leaves empty is typed.
    let l = bimcraft_core::plants::library().unwrap();
    let e = l.entries.iter().find(|e| e.habit == "tree_round" && !bimcraft_core::plants::params::given(e, "flower_color")).unwrap();
    h.state_mut().run("type", json!({"category": "planting", "family": "Plant", "name": "Generic Tree", "plant": e.guid})).unwrap();
    h.run();
    press(&mut h, "Edit Type");
    assert!(!typed(&h, "Botanical Name") && !typed(&h, "Common Name") && !typed(&h, "Mature Height"));
    assert!(typed(&h, "Flower Colour"), "a value the database leaves empty is typed");
    h.get_by_role_and_label(Role::TextInput, "Flower Colour").scroll_to_me();
    h.run();
    type_into(&mut h, "Flower Colour", "#d04040");
    press(&mut h, "OK");
    assert_eq!(plant(&h)["flower_color"], json!("#d04040"));
}

/// A plant type's model and symbol lists open under their field, every entry showing with no scrolling, and leave the
/// dialog as it was: none grows it or covers its top.
#[test]
fn a_plant_types_lists_open_under_their_field_whole_and_leave_the_dialog_as_it_was() {
    let mut h = app(r#"component {"family": "Plant", "type": "Generic Tree", "at": [0, 0]}"#);
    h.set_size(vec2(1280.0, 900.0));
    let tree = ids(&h, "component")[0];
    h.state_mut().selection = vec![tree];
    h.run();
    press(&mut h, "Edit Type");
    h.run();
    let ok = h.get_by_label("OK").rect();
    for (list, entries) in
        [("Plan Symbol", &bimcraft_core::plants::symbol::SYMBOLS[..]), ("3D Model", &["Round Tree", "Palm", "Perennial"][..])]
    {
        open_list(&mut h, list);
        h.run();
        let field = h.get_by_role_and_label(Role::ComboBox, list).rect();
        for name in entries {
            let tile = h.get_by_label(name).rect();
            assert!(tile.top() >= field.bottom() - 0.5, "{list}: {name} at {tile:?} is not under the field at {field:?}");
            assert!(tile.bottom() <= 900.0, "{list}: {name} at {tile:?} is off the window");
        }
        assert_eq!(h.get_by_label("OK").rect(), ok, "{list}: the dialog moved or grew");
        key(&mut h, Key::Escape);
        h.run();
    }
}

#[test]
fn a_hedge_is_drawn_as_a_line_and_planted_as_the_options_bar_says() {
    let mut h = app("");
    press(&mut h, "Site");
    press(&mut h, "Hedge");
    assert!(h.query_by_label("Modify | Create Hedge Line").is_some());
    pick(&mut h, Role::ComboBox, "Plant:");
    press(&mut h, "Plant: Generic Shrub");
    type_into(&mut h, "Spacing:", "1000");
    pick(&mut h, Role::ComboBox, "Rows:");
    press(&mut h, "2");
    press(&mut h, "Stagger");
    type_into(&mut h, "Age (years):", "3");
    press(&mut h, "Line");
    click(&mut h, P2(0.0, 0.0));
    click(&mut h, P2(6000.0, 0.0));
    press(&mut h, "Finish Edit Mode");
    assert!(h.state().sketch.is_none(), "{}", h.state().status.text);
    // One element, selected: seven along one row and six half a place on along the other, each three years old.
    let id = ids(&h, "planting")[0];
    let of = hedge(&h, id);
    assert_eq!((of.type_name.as_str(), of.spacing, of.rows, of.stagger, of.age), ("Generic Shrub", 1000.0, 2, true, Some(3.0)));
    assert_eq!(bimcraft_core::site::hedge::bed(&of).places.len(), 13);
    assert!(components(&h).is_empty() && h.state().selection == vec![id]);
    // A spacing that is no length stops Finish, said, with the line kept.
    press(&mut h, "Site");
    press(&mut h, "Hedge");
    type_into(&mut h, "Spacing:", "near");
    press(&mut h, "Line");
    // Clear of the Options Bar, which stands over the view's top in two rows here.
    click(&mut h, P2(0.0, 3000.0));
    click(&mut h, P2(6000.0, 3000.0));
    press(&mut h, "Finish Edit Mode");
    assert!(h.state().sketch.is_some() && h.state().status.error && h.state().status.text.contains("near"), "{}", h.state().status.text);
    assert_eq!(ids(&h, "planting").len(), 1);
}

fn hedge(h: &Harness<BimApp>, id: Id) -> bimcraft_core::model::Hedge {
    match h.state().session.model.elements.get(id) {
        Some(Element::Hedge(x)) => x.clone(),
        other => panic!("no hedge: {other:?}"),
    }
}

#[test]
fn a_hedge_selected_changes_its_plant_and_spacing_in_properties_and_its_line_as_a_railings() {
    let line = json!({"line": [[0, 0], [6000, 0]], "plant": {"family": "Plant", "type": "Generic Shrub"}, "spacing": 1000});
    let mut h = app(&format!("hedge {line}"));
    let id = ids(&h, "planting")[0];
    // A click on one of its plants picks the whole of it.
    click(&mut h, P2(3000.0, 0.0));
    assert_eq!(h.state().selection, vec![id]);
    pick(&mut h, Role::ComboBox, "Plant");
    press(&mut h, "Plant: Generic Tree");
    assert_eq!(hedge(&h, id).type_name, "Generic Tree", "{}", h.state().status.text);
    type_into(&mut h, "Spacing", "500");
    key(&mut h, Key::Enter);
    assert_eq!(hedge(&h, id).spacing, 500.0, "{}", h.state().status.text);
    let list = |h: &mut Harness<BimApp>, name: &str| {
        h.get_by_role_and_label(Role::ComboBox, name).scroll_to_me();
        h.run();
        pick(h, Role::ComboBox, name);
    };
    list(&mut h, "Rows");
    press(&mut h, "3");
    assert_eq!(hedge(&h, id).rows, 3, "{}", h.state().status.text);
    list(&mut h, "Rotation");
    press(&mut h, "Along the Line");
    assert_eq!(hedge(&h, id).rotate, bimcraft_core::model::HedgeTurn::Along, "{}", h.state().status.text);
    h.get_by_role_and_label(Role::TextInput, "Age (years)").scroll_to_me();
    h.run();
    type_into(&mut h, "Age (years)", "6");
    key(&mut h, Key::Enter);
    assert_eq!(hedge(&h, id).age, Some(6.0), "{}", h.state().status.text);
    // Edit Line: the line as it is, one more drawn on from its end, and Finish keeps the hedge, longer.
    h.state_mut().raise_context();
    h.run();
    press(&mut h, "Edit Line");
    assert!(h.query_by_label("Modify | Edit Hedge Line").is_some());
    assert_eq!(h.state().sketch.as_ref().map(|sk| sk.lines.len()), Some(1));
    press(&mut h, "Line");
    click(&mut h, P2(6000.0, 0.0));
    click(&mut h, P2(6000.0, 1000.0));
    assert_eq!(h.state().sketch.as_ref().map(|sk| sk.lines.len()), Some(2), "{}", h.state().status.text);
    press(&mut h, "Finish Edit Mode");
    assert!(h.state().sketch.is_none(), "{}", h.state().status.text);
    let now = hedge(&h, id);
    assert_eq!((now.line, now.spacing, now.rows), (vec![P2(0.0, 0.0), P2(6000.0, 0.0), P2(6000.0, 1000.0)], 500.0, 3));
    assert_eq!((h.state().selection.clone(), ids(&h, "planting").len()), (vec![id], 1));
    // Two hedges selected, both change.
    let second = h.state_mut().run("hedge", json!({"line": [[0, 5000], [6000, 5000]], "plant": "Plant", "spacing": 800})).unwrap();
    let second = second["id"].as_u64().unwrap() as Id;
    h.state_mut().selection = vec![id, second];
    h.run();
    type_into(&mut h, "Spacing", "750");
    key(&mut h, Key::Enter);
    assert_eq!((hedge(&h, id).spacing, hedge(&h, second).spacing), (750.0, 750.0), "{}", h.state().status.text);
}

#[test]
fn a_hedges_line_is_edited_in_3d_and_bake_makes_single_plants() {
    let line = json!({"line": [[0, 0], [6000, 0]], "plant": {"family": "Plant", "type": "Generic Shrub"}, "spacing": 1000});
    let mut h = app(&format!("hedge {line}"));
    let id = ids(&h, "planting")[0];
    press(&mut h, "Default 3D View");
    h.state_mut().selection = vec![id];
    h.state_mut().raise_context();
    h.run();
    press(&mut h, "Edit Line");
    assert_eq!(h.state().sketch.as_ref().map(|sk| sk.lines.len()), Some(1));
    press(&mut h, "Cancel Edit Mode");
    assert_eq!(h.state().selection, vec![id]);
    h.state_mut().raise_context();
    h.run();
    press(&mut h, "Bake");
    assert_eq!((components(&h).len(), ids(&h, "planting").len()), (7, 0), "{}", h.state().status.text);
}

#[test]
fn season_sets_the_month_of_the_view_on_screen() {
    let mut h = app("");
    let level = h.state().session.model.levels()[0].0;
    let season = |h: &Harness<BimApp>, id: Id| bimcraft_core::graphics::graphics_of(&h.state().session.model, id).and_then(|g| g.season);
    press(&mut h, "Site");
    press(&mut h, "Season");
    press(&mut h, "May");
    assert_eq!(season(&h, level), Some(5), "{}", h.state().status.text);
    press(&mut h, "Season");
    press(&mut h, "None: in leaf");
    assert_eq!(season(&h, level), None);
}

#[test]
fn plants_in_3d_sets_how_the_3d_view_draws_its_plants_and_is_off_in_a_plan() {
    let mut h = app(r#"component {"family": "Plant", "type": "Generic Tree", "at": [0, 0]}"#);
    let plants = |h: &Harness<BimApp>| {
        let m = &h.state().session.model;
        m.default_3d().and_then(|id| bimcraft_core::graphics::graphics_of(m, id)).map(|g| g.plants).unwrap_or_default()
    };
    press(&mut h, "Site");
    press(&mut h, "Plants");
    assert!(h.query_by_label("Low Poly").is_none(), "a plan has no such setting");
    press(&mut h, "Default 3D View");
    press(&mut h, "Site");
    for (label, want) in [("Low Poly", "low_poly"), ("None", "none"), ("Simple", "simple")] {
        press(&mut h, "Plants");
        press(&mut h, label);
        assert_eq!(plants(&h).key(), want, "{}", h.state().status.text);
        h.run();
        let drawn = h.state().orbit.scene.as_ref().map(|(_, s)| s.plants().key());
        assert_eq!(drawn, Some(want), "the scene on screen is made again");
    }
}

#[test]
fn a_planting_areas_plants_take_an_age_in_properties() {
    let bed = json!({"boundary": [[0, 0], [5000, 0], [5000, 4000], [0, 4000]], "density": 1,
                     "mix": [{"family": "Plant", "type": "Generic Tree"}]});
    let mut h = app(&format!("planting_area {bed}"));
    let id = ids(&h, "planting")[0];
    h.state_mut().selection = vec![id];
    h.run();
    let share = |h: &Harness<BimApp>| match h.state().session.model.elements.get(id) {
        Some(Element::PlantingArea(a)) => (a.mix[0].age, a.mix[0].planted_height),
        _ => panic!("a planting area"),
    };
    h.get_by_role_and_label(Role::TextInput, "Age (years):").scroll_to_me();
    h.run();
    type_into(&mut h, "Age (years):", "4");
    press(&mut h, "Apply Plants");
    assert_eq!(share(&h), (Some(4.0), None), "{}", h.state().status.text);
    type_into(&mut h, "Height:", "1500");
    press(&mut h, "Apply Plants");
    assert_eq!(share(&h), (Some(4.0), Some(1500.0)), "{}", h.state().status.text);
}

/// Hedge, Season and a bed in bloom in the three looks, for looking at: with `BIMCRAFT_SITE_DUMP` set to a folder.
#[test]
fn planting_tools_screenshots() {
    let Ok(folder) = std::env::var("BIMCRAFT_SITE_DUMP") else { return };
    std::fs::create_dir_all(&folder).unwrap();
    let l = bimcraft_core::plants::library().unwrap();
    let blooms = |habit: &str| {
        let e = l.entries.iter().find(|e| e.habit == habit && e.flower_color.is_some() && e.bloom.as_ref().is_some_and(|b| b.contains(&5)));
        e.unwrap_or_else(|| panic!("no {habit} blooms in May")).botanical.clone()
    };
    let (tree, shrub) = (blooms("tree_round"), blooms("shrub"));
    let bed = json!({"boundary": [[0, 0], [30000, 0], [30000, 16000], [0, 16000]], "density": 0.05,
                     "mix": [{"family": "Plant", "type": tree, "age": 12}, {"family": "Plant", "type": tree, "age": 40},
                             {"family": "Plant", "type": shrub}, {"family": "Plant", "type": "Generic Tree"}]});
    let hedge = json!({"line": [[0, -3000], [30000, -3000]], "plant": {"family": "Plant", "type": shrub}, "spacing": 1500, "rows": 2, "stagger": true});
    let script = format!("plant {}\nplant {}\nplanting_area {bed}\nhedge {hedge}", json!({"plant": tree}), json!({"plant": shrub}));
    for look in ["Light", "Dark", "Dark UI, Light Canvas"] {
        let mut h = app(&script);
        h.set_size(vec2(1280.0, 900.0));
        press(&mut h, "View");
        press(&mut h, "Dark Mode");
        pick(&mut h, Role::RadioButton, look);
        press(&mut h, "Site");
        let tag = look.replace([' ', ','], "");
        let save = |h: &mut Harness<BimApp>, name: &str| {
            h.run();
            h.render().unwrap().save(std::path::Path::new(&folder).join(format!("planting-{tag}-{name}.png"))).unwrap();
        };
        press(&mut h, "Season");
        save(&mut h, "season");
        press(&mut h, "May");
        h.state_mut().fit();
        save(&mut h, "plan");
        press(&mut h, "Hedge");
        save(&mut h, "hedge");
        key(&mut h, Key::Escape);
        press(&mut h, "Cancel Edit Mode");
        h.state_mut().run("graphics", json!({"view": "{3D}", "season": 5, "style": "shaded"})).unwrap();
        h.state_mut().open_sheet(crate::Sheet::View3D);
        save(&mut h, "3d");
        press(&mut h, "Site");
        press(&mut h, "Plants");
        save(&mut h, "plants-in-3d");
        press(&mut h, "Low Poly");
        save(&mut h, "low-poly");
        h.state_mut().selection = ids(&h, "planting");
        save(&mut h, "properties");
    }
}

/// The pickers' lists, each entry with its picture, for looking at: with `BIMCRAFT_SITE_DUMP` set to a folder.
#[test]
fn plant_type_screenshots() {
    let Ok(folder) = std::env::var("BIMCRAFT_SITE_DUMP") else { return };
    let mut h = app(r#"component {"family": "Plant", "type": "Generic Tree", "at": [0, 0]}"#);
    h.set_size(vec2(1280.0, 900.0));
    let tree = ids(&h, "component")[0];
    h.state_mut().selection = vec![tree];
    h.run();
    press(&mut h, "Edit Type");
    h.run();
    h.render().unwrap().save(std::path::Path::new(&folder).join("plant-type.png")).unwrap();
    open_list(&mut h, "Plan Symbol");
    h.run();
    h.render().unwrap().save(std::path::Path::new(&folder).join("plant-symbols.png")).unwrap();
    key(&mut h, Key::Escape);
    open_list(&mut h, "3D Model");
    h.run();
    h.render().unwrap().save(std::path::Path::new(&folder).join("plant-models.png")).unwrap();
}
