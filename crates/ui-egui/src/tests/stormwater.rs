//! The Site tab's stormwater, in the Analysis list, driven as a user drives it.

use super::*;

/// A bowl over a 10 m square, its corners 1 m up and its middle at 0, in a plan whose range reaches down to it.
fn in_a_bowl() -> (Harness<'static, BimApp>, Id) {
    let points = json!([[0, 0, 1000], [10000, 0, 1000], [10000, 10000, 1000], [0, 10000, 1000], [5000, 5000, 0]]);
    let script = format!("toposolid {}", json!({"boundary": [[0, 0], [10000, 0], [10000, 10000], [0, 10000]], "points": points}));
    let mut h = app(&script);
    let id = ids(&h, "toposolid")[0];
    h.run();
    (h, id)
}

fn flow_of(h: &Harness<BimApp>) -> bimcraft_core::site::flow::Shown {
    h.state().flow_shown()
}

#[test]
fn the_analysis_list_shows_the_flow_in_the_plan_and_sets_its_spacing() {
    let (mut h, _) = in_a_bowl();
    press(&mut h, "Site");
    assert!(!flow_of(&h).any());
    // Each of the three is a toggle of the view's own.
    press(&mut h, "Analysis");
    press(&mut h, "Flow Arrows");
    assert_eq!((flow_of(&h).arrows, flow_of(&h).valleys, flow_of(&h).sinks), (true, false, false), "{}", h.state().status.text);
    press(&mut h, "Analysis");
    press(&mut h, "Sinks");
    press(&mut h, "Analysis");
    press(&mut h, "Valleys");
    assert_eq!((flow_of(&h).arrows, flow_of(&h).valleys, flow_of(&h).sinks), (true, true, true));
    press(&mut h, "Analysis");
    press(&mut h, "Flow Arrows");
    assert_eq!((flow_of(&h).arrows, flow_of(&h).valleys, flow_of(&h).sinks), (false, true, true));
    // Flow Spacing: a length, which brings the arrows with it; what is no length stays in the box.
    press(&mut h, "Analysis");
    press(&mut h, "Flow Spacing…");
    type_into(&mut h, "Arrows every:", "far");
    press(&mut h, "OK");
    assert!(h.state().site.flow_spacing.is_some(), "the box stays open on what it can't read");
    type_into(&mut h, "Arrows every:", "2500");
    press(&mut h, "OK");
    assert!(h.state().site.flow_spacing.is_none(), "{}", h.state().status.text);
    assert_eq!((flow_of(&h).spacing, flow_of(&h).arrows), (Some(2500.0), true));
    // One step each: undo takes the spacing back.
    h.state_mut().run("undo", json!({})).unwrap();
    assert_eq!((flow_of(&h).spacing, flow_of(&h).arrows), (None, false));
}

#[test]
fn catchments_lists_each_outfall_and_drainage_check_shows_its_warnings_in_the_plan() {
    let (mut h, ground) = in_a_bowl();
    press(&mut h, "Site");
    press(&mut h, "Analysis");
    press(&mut h, "Catchments…");
    // The bowl drains to its bottom: one low point, the whole 100 m².
    {
        let b = h.state().site.catchments.as_ref().expect("the box");
        assert_eq!(b.error, None);
        assert_eq!(b.rows.len(), 1);
        assert_eq!((b.rows[0].kind.as_str(), b.rows[0].area), ("sink", 100.0));
        assert!(b.rows[0].flow > 0.0 && b.rows[0].c > 0.0);
    }
    let before = h.state().site.catchments.as_ref().unwrap().rows[0].flow;
    // Twice the rain, twice the water.
    type_into(&mut h, "Rainfall:", "300");
    press(&mut h, "Work Out");
    let after = h.state().site.catchments.as_ref().unwrap().rows[0].flow;
    assert!((after / before - 2.0).abs() < 0.01, "{before} {after}: the code's 150 mm/h, then 300");
    type_into(&mut h, "Rainfall:", "wet");
    press(&mut h, "Work Out");
    assert!(h.state().site.catchments.as_ref().unwrap().error.is_some());
    press(&mut h, "Close");
    assert!(h.state().site.catchments.is_none());
    // Drainage Check: the bowl ponds, and Show selects the ground it ponds on.
    press(&mut h, "Analysis");
    press(&mut h, "Drainage Check…");
    {
        let b = h.state().site.drainage.as_ref().expect("the box");
        assert_eq!((b.error.clone(), b.warnings.len()), (None, 1));
        assert_eq!(b.warnings[0].kind, "ponding");
        assert!(b.warnings[0].message.contains("100.00 m²"), "{}", b.warnings[0].message);
    }
    press(&mut h, "Show");
    assert!(h.state().site.drainage.is_none());
    assert_eq!(h.state().selection, vec![ground]);
    // More standing water let be than there is: nothing to report.
    press(&mut h, "Site");
    press(&mut h, "Analysis");
    press(&mut h, "Drainage Check…");
    type_into(&mut h, "Let be standing water up to:", "500");
    press(&mut h, "Check Again");
    assert!(h.state().site.drainage.as_ref().unwrap().warnings.is_empty());
    assert!(h.query_by_label_contains("Nothing to report").is_some());
    // The reports changed nothing.
    assert!(
        h.state().session.history().is_empty()
            || !h.state().session.history().iter().any(|s| s.contains("catchments") || s.contains("drainage"))
    );
}

#[test]
fn a_floors_properties_mark_it_exterior() {
    let mut h = app("floor {\"boundary\": [[0, 0], [4000, 0], [4000, 4000], [0, 4000]]}");
    let floor = ids(&h, "floor")[0];
    h.state_mut().selection = vec![floor];
    h.run();
    let exterior = |h: &Harness<BimApp>| matches!(h.state().session.model.elements.get(floor), Some(Element::Floor(f)) if f.exterior);
    assert!(!exterior(&h));
    h.state_mut().run("modify", json!({"id": floor, "exterior": true})).unwrap();
    h.run();
    assert!(exterior(&h));
    assert!(h.query_by_label("Exterior").is_some(), "the Properties palette has the row");
}

/// Stormwater in the three looks, written to `BIMCRAFT_SITE_DUMP` when it is set (nothing otherwise): the flow drawn
/// over rolling ground, the Analysis list, and the two boxes.
#[test]
fn stormwater_screenshots() {
    let Ok(folder) = std::env::var("BIMCRAFT_SITE_DUMP") else { return };
    std::fs::create_dir_all(&folder).unwrap();
    for look in ["Light", "Dark", "Dark UI, Light Canvas"] {
        let mut points = Vec::new();
        for i in 0..=10 {
            for j in 0..=10 {
                let (x, y) = (f64::from(i) * 2000.0, f64::from(j) * 2000.0);
                let z = 900.0 * (x / 5200.0).sin() * (y / 6100.0).cos() + 0.03 * x;
                points.push(json!([x, y, z.round()]));
            }
        }
        let script = format!(
            "toposolid {}",
            json!({"boundary": [[0, 0], [20000, 0], [20000, 20000], [0, 20000]], "points": points, "interval": 250})
        );
        let mut h = app(&script);
        let level = h.state().session.model.levels()[0].0;
        h.state_mut()
            .run("graphics", json!({"view": level, "flow": {"arrows": true, "valleys": true, "sinks": true, "spacing": 1000}}))
            .unwrap();
        press(&mut h, "View");
        press(&mut h, "Dark Mode");
        pick(&mut h, Role::RadioButton, look);
        press(&mut h, "Site");
        h.run();
        let tag = look.replace([' ', ','], "");
        let save = |h: &mut Harness<BimApp>, name: &str| {
            h.render().unwrap().save(std::path::Path::new(&folder).join(format!("stormwater-{tag}-{name}.png"))).unwrap();
        };
        save(&mut h, "flow");
        press(&mut h, "Analysis");
        save(&mut h, "list");
        press(&mut h, "Catchments…");
        type_into(&mut h, "Rainfall:", "120");
        press(&mut h, "Work Out");
        save(&mut h, "catchments");
        press(&mut h, "Close");
        press(&mut h, "Analysis");
        press(&mut h, "Drainage Check…");
        save(&mut h, "check");
    }
}
