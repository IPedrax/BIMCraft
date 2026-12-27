//! Site > Site Check, driven as a user drives it.

use super::*;

/// A plot 20 m by 30 m with a house 10 m by 12 m, half a metre into where a 3 m side setback would be.
fn plot() -> (Harness<'static, BimApp>, Id) {
    let ring = json!([[2500, 6000], [2500, 18000], [12500, 18000], [12500, 6000]]);
    let script = format!(
        "wall {}\nfloor {}\nproperty_line {}",
        json!({"points": ring, "closed": true, "location": "exterior-finish", "height": 3000}),
        json!({"boundary": ring}),
        json!({"name": "Plot 7", "points": [[0, 0], [20000, 0], [20000, 30000], [0, 30000]]})
    );
    let mut h = app(&script);
    let id = ids(&h, "propertyline")[0];
    h.run();
    (h, id)
}

fn faces(h: &mut Harness<BimApp>, edge: &str, role: &str) {
    h.get_by_role_and_label(Role::ComboBox, edge).scroll_to_me();
    h.run();
    h.get_by_role_and_label(Role::ComboBox, edge).click();
    h.run();
    h.get_all_by_label(role).last().unwrap().click();
    h.run();
}

#[test]
fn site_check_sets_a_propertys_limits_and_shows_what_stands_outside_them() {
    let (mut h, id) = plot();
    press(&mut h, "Site");
    press(&mut h, "Site Check");
    {
        let b = h.state().site.limits.as_ref().expect("the box, on the only property line");
        assert_eq!((b.property, b.error.as_deref()), (id, None));
        assert_eq!((b.found["coverage_pct"].as_f64(), b.found["issue_count"].as_u64()), (Some(20.0), Some(0)));
    }
    assert!(h.query_by_label("Nothing stands outside the property's limits.").is_some());
    type_into(&mut h, "Front Setback", "5000");
    type_into(&mut h, "Side Setback", "3000");
    type_into(&mut h, "Rear Setback", "6000");
    type_into(&mut h, "Height Limit", "9000");
    faces(&mut h, "1", "Front");
    faces(&mut h, "3", "Rear");
    press(&mut h, "Apply and Check");
    let limits = |h: &Harness<BimApp>| match h.state().session.model.elements.get(id) {
        Some(Element::PropertyLine(pl)) => serde_json::to_value(pl).unwrap(),
        _ => panic!("the property line"),
    };
    let v = limits(&h);
    assert_eq!(v["setbacks"], json!({"front": 5000.0, "side": 3000.0, "rear": 6000.0}));
    assert_eq!((&v["edge_roles"], &v["max_height"]), (&json!(["front", "side", "rear", "side"]), &json!(9000.0)));
    let b = h.state().site.limits.as_ref().unwrap();
    assert_eq!((b.found["buildable_m2"].as_f64(), b.found["buildable_m3"].as_f64()), (Some(266.0), Some(2394.0)));
    assert!(b.found["issue_count"].as_u64().unwrap() >= 1);
    // What is no length stays in the box, said; the property as it was.
    type_into(&mut h, "Height Limit", "tall");
    press(&mut h, "Apply and Check");
    assert!(h.state().site.limits.as_ref().unwrap().error.as_deref().unwrap().contains("tall"));
    assert_eq!(limits(&h)["max_height"], json!(9000.0));
    // The text in its middle, and what may be built drawn in the plan: each at once, a step of its own.
    press(&mut h, "Name and area in plans");
    assert_eq!(limits(&h)["label"], json!(false));
    press(&mut h, "Buildable area in this view");
    let level = h.state().plan_key().unwrap();
    let shown =
        |h: &Harness<BimApp>| !bimcraft_core::graphics::graphics_of(&h.state().session.model, level).unwrap().hides("propertybuildable");
    assert!(shown(&h));
    press(&mut h, "Buildable area in this view");
    assert!(!shown(&h));
    // Show closes the box, on the wall that stands over its setback.
    h.get_all_by_label("Show").next().unwrap().click();
    h.run();
    assert!(h.state().site.limits.is_none());
    let [picked] = h.state().selection[..] else { panic!("one element: {:?}", h.state().selection) };
    assert!(ids(&h, "wall").contains(&picked) || ids(&h, "floor").contains(&picked));
}

#[test]
fn a_property_lines_properties_show_its_limits_and_open_site_check() {
    let (mut h, id) = plot();
    h.state_mut().run("modify", json!({"id": id, "setbacks": {"front": 4500}})).unwrap();
    h.state_mut().selection = vec![id];
    h.run();
    h.get_by_label("Site Check…").scroll_to_me();
    h.run();
    assert!(h.query_by_label("4500 mm").is_some());
    press(&mut h, "Site Check…");
    assert_eq!(h.state().site.limits.as_ref().unwrap().typed.setbacks[0], "4500");
    // With no property line there is nothing to check, said.
    let mut h = app("");
    press(&mut h, "Site");
    press(&mut h, "Site Check");
    assert!(h.state().site.limits.is_none() && h.state().status.error);
}

#[test]
fn site_check_screenshots() {
    let Ok(folder) = std::env::var("BIMCRAFT_SITE_DUMP") else { return };
    for look in ["Light", "Dark", "Dark UI, Light Canvas", "DTG Light", "DTG Dark"] {
        let ring = json!([[2500, 6000], [2500, 18000], [12500, 18000], [12500, 6000]]);
        let script = format!(
            "wall {}\nfloor {}\nroof {}\nproperty_line {}",
            json!({"points": ring, "closed": true, "location": "exterior-finish", "height": 3000}),
            json!({"boundary": ring}),
            json!({"overhang": 500, "slope": 35}),
            json!({"name": "Plot 7", "points": [[0, 0], [15000, -1000], [22000, 4000], [21000, 30000], [9000, 33000], [0, 26000]],
                "setbacks": {"front": 5000, "side": 3000, "rear": 6000}, "max_height": 6000, "max_coverage_pct": 20, "max_far": 0.4,
                "edge_roles": ["front", "front", "side", "rear", "rear", "side"]})
        );
        let mut h = app(&script);
        press(&mut h, "View");
        press(&mut h, "Dark Mode");
        pick(&mut h, Role::RadioButton, look);
        press(&mut h, "Site");
        h.run();
        let tag = look.replace([' ', ','], "");
        let save = |h: &mut Harness<BimApp>, name: &str| {
            h.render().unwrap().save(std::path::Path::new(&folder).join(format!("limits-{tag}-{name}.png"))).unwrap();
        };
        press(&mut h, "Site Check");
        press(&mut h, "Buildable area in this view");
        save(&mut h, "box");
        press(&mut h, "Close");
        let level = h.state().plan_key().unwrap();
        h.state_mut().canvas.show(level, bimcraft_core::geom::P2(-2000.0, -3000.0), bimcraft_core::geom::P2(24000.0, 35000.0));
        h.run();
        save(&mut h, "plan");
        h.state_mut().run("graphics", json!({"view": "{3D}", "buildable": true})).unwrap();
        h.state_mut().open_sheet(Sheet::View3D);
        h.run();
        h.state_mut().selection = ids(&h, "propertyline");
        h.run();
        save(&mut h, "3d");
    }
}
