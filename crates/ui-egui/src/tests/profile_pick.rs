//! The one profile picker (`profile_pick.rs`): every tool that takes a profile lists the project's profiles the same way, any
//! profile for any tool, and a pick names its family and type whatever they are called.

use super::*;

const TWO: &str = r#"wall {"points": [[0,0],[8000,0]], "height": 3000}
wall {"points": [[0,3000],[8000,3000]], "height": 3000}"#;

/// A drawn profile family `name` with the types `Large` and `Small`.
fn profile(name: &str) -> String {
    format!(
        r#"family {{"name": "{name}", "category": "profile", "types": {{"Large": {{}}, "Small": {{}}}}, "profile": [{{"start": [0, 0], "end": [100, 0]}}, {{"start": [100, 0], "end": [100, 200]}}, {{"start": [100, 200], "end": [0, 200]}}, {{"start": [0, 200], "end": [0, 0]}}]}}"#
    )
}

/// Two walls and a roof, with three profiles: a band, a gutter's shape (a fascia type and nothing else says so) and a crown
/// with the label's separator in its name.
fn project() -> String {
    format!(
        "{TWO}\n{}\n{}\n{}\n{}",
        profile("Band"),
        profile("Crown : Big"),
        profile("Gutter K"),
        r#"type {"category": "fascia", "name": "Board", "profile": "Band", "profile_type": "Small"}"#
    )
}

const ALL: [&str; 6] =
    ["Band : Large", "Band : Small", "Crown : Big : Large", "Crown : Big : Small", "Gutter K : Large", "Gutter K : Small"];

/// The rows of the open drop-down that are profiles, top to bottom.
fn listed(h: &Harness<BimApp>) -> Vec<String> {
    let row =
        |l: &&str| h.query_all_by_label(l).find(|n| n.accesskit_node().role() != Role::ComboBox).map(|n| (n.rect().top(), l.to_string()));
    let mut rows: Vec<(f32, String)> = ALL.iter().filter_map(row).collect();
    rows.sort_by(|a, b| a.0.total_cmp(&b.0));
    rows.into_iter().map(|(_, l)| l).collect()
}

/// Opens the drop-down named `label`, gives what it lists, and shuts it.
fn opened(h: &mut Harness<BimApp>, label: &str) -> Vec<String> {
    h.get_by_role_and_label(Role::ComboBox, label).click_accesskit();
    h.run();
    let rows = listed(h);
    h.get_by_role_and_label(Role::ComboBox, label).click_accesskit();
    h.run();
    rows
}

#[test]
fn every_tool_lists_every_profile_the_same_way() {
    let mut h = app(&project());
    press(&mut h, "Default 3D View");
    // Wall: Sweep's Options Bar.
    h.state_mut().set_tool(Tool::WallSweep);
    h.run();
    assert_eq!(opened(&mut h, "Profile:"), ALL, "Wall: Sweep");
    h.state_mut().set_tool(Tool::Modify);
    h.run();
    // A fascia type's Profile row.
    let m = Arc::clone(&h.state().session.model);
    h.state_mut().type_dialog = Some(crate::properties::TypeDialog::new(&m, "fascia", "Board".into(), Vec::new(), true));
    h.run();
    assert_eq!(combo_value(&h, "Profile"), "Band : Small");
    assert_eq!(opened(&mut h, "Profile"), ALL, "a fascia type");
    // A mullion type's, under its rectangle.
    h.state_mut().type_dialog = Some(crate::properties::TypeDialog::new(&m, "mullion", "50 x 150".into(), Vec::new(), true));
    h.run();
    assert_eq!(combo_value(&h, "Profile"), "Default (Rectangular)");
    assert_eq!(opened(&mut h, "Profile"), ALL, "a mullion type");
}

#[test]
fn a_profile_whose_name_holds_the_separator_is_picked_whole_by_every_tool() {
    let mut h = app(&project());
    press(&mut h, "Default 3D View");
    // Wall: Sweep places it.
    h.state_mut().set_tool(Tool::WallSweep);
    h.run();
    choose(&mut h, "Profile:", "Crown : Big : Small");
    assert_eq!(h.state().sweep_profile(), Some(("Crown : Big".to_string(), "Small".to_string())));
    assert_eq!(combo_value(&h, "Profile:"), "Crown : Big : Small");
    h.state_mut().set_tool(Tool::Modify);
    h.run();
    // A fascia type takes it.
    let m = Arc::clone(&h.state().session.model);
    h.state_mut().type_dialog = Some(crate::properties::TypeDialog::new(&m, "fascia", "Board".into(), Vec::new(), true));
    h.run();
    choose(&mut h, "Profile", "Crown : Big : Large");
    press(&mut h, "OK");
    let t = &h.state().session.model.types.fascia["Board"];
    assert_eq!((t.profile.as_str(), t.profile_type.as_str()), ("Crown : Big", "Large"), "{}", h.state().status.text);
    // A mullion type takes it, and shows it when opened again.
    let m = Arc::clone(&h.state().session.model);
    h.state_mut().type_dialog = Some(crate::properties::TypeDialog::new(&m, "mullion", "50 x 150".into(), Vec::new(), true));
    h.run();
    choose(&mut h, "Profile", "Crown : Big : Small");
    press(&mut h, "OK");
    let m = Arc::clone(&h.state().session.model);
    assert_eq!(
        m.types.mullion["50 x 150"].profile,
        bimcraft_core::curtain::MullionProfile::Family { family: "Crown : Big".into(), type_name: "Small".into() },
        "{}",
        h.state().status.text
    );
    h.state_mut().type_dialog = Some(crate::properties::TypeDialog::new(&m, "mullion", "50 x 150".into(), Vec::new(), true));
    h.run();
    assert_eq!(combo_value(&h, "Profile"), "Crown : Big : Small");
}

#[test]
fn a_placed_wall_sweeps_type_selector_lists_every_profile_and_swaps_to_the_one_picked() {
    let mut h = app(&project());
    let wall = ids(&h, "wall")[0];
    let r = h.state_mut().session.execute("wall_sweep", &json!({"walls": [wall], "profile": "Band", "type": "Small", "height": 1000}));
    assert!(r.is_ok(), "{r:?}");
    press(&mut h, "Default 3D View");
    (h.state_mut().selection, h.state_mut().sweep_sel) = (vec![wall], Some((wall, 0)));
    h.run();
    h.get_by_role_and_label(Role::ComboBox, "Type Selector").click_accesskit();
    h.run();
    assert_eq!(listed(&h), ALL);
    h.get_by_label("Crown : Big : Large").click_accesskit();
    h.run();
    let w = h.state().session.model.wall(wall).expect("the wall").clone();
    assert_eq!((w.sweeps[0].profile.as_str(), w.sweeps[0].type_name.as_str()), ("Crown : Big", "Large"), "{}", h.state().status.text);
}

/// The picker in both profiles and the three looks, drawn on the processor: `BIMCRAFT_PROFILE_PICK_LOOKS=<folder>`.
#[test]
#[ignore]
fn profile_pick_looks() {
    let Ok(folder) = std::env::var("BIMCRAFT_PROFILE_PICK_LOOKS") else { return };
    std::fs::create_dir_all(&folder).unwrap();
    let script = format!("{}\n{}", project(), profile("Crown Moulding 4-5/8 with Bed Mould, Painted"));
    for style in crate::style::Profile::ALL {
        for (look, dark, light_canvas) in [("light", false, false), ("dark", true, false), ("dark-ui-light-canvas", true, true)] {
            let save = |h: &mut Harness<BimApp>, scene: &str| {
                h.run();
                h.render().unwrap().save(std::path::Path::new(&folder).join(format!("{}-{look}-{scene}.png", style.code()))).unwrap();
            };
            let fresh = || {
                let mut h = super::software::drawn(&script, style, dark, light_canvas);
                h.state_mut().open_sheet(Sheet::View3D);
                h.run();
                h
            };
            // Wall: Sweep's Options Bar, its list open on a long name picked.
            let mut h = fresh();
            h.state_mut().set_tool(Tool::WallSweep);
            h.run();
            choose(&mut h, "Profile:", "Crown Moulding 4-5/8 with Bed Mould, Painted : Small");
            h.get_by_role_and_label(Role::ComboBox, "Profile:").click_accesskit();
            save(&mut h, "1-options-bar");
            // A fascia type's Profile row, its list open.
            let mut h = fresh();
            let m = Arc::clone(&h.state().session.model);
            h.state_mut().type_dialog = Some(crate::properties::TypeDialog::new(&m, "fascia", "Board".into(), Vec::new(), true));
            h.run();
            h.get_by_role_and_label(Role::ComboBox, "Profile").click_accesskit();
            save(&mut h, "2-fascia-type");
            // A mullion type's, under its rectangle.
            let mut h = fresh();
            h.state_mut().type_dialog = Some(crate::properties::TypeDialog::new(&m, "mullion", "50 x 150".into(), Vec::new(), true));
            h.run();
            h.get_by_role_and_label(Role::ComboBox, "Profile").click_accesskit();
            save(&mut h, "3-mullion-type");
            // A placed wall sweep's type selector.
            let mut h = fresh();
            let wall = ids(&h, "wall")[0];
            let r =
                h.state_mut().session.execute("wall_sweep", &json!({"walls": [wall], "profile": "Band", "type": "Small", "height": 1000}));
            assert!(r.is_ok(), "{r:?}");
            (h.state_mut().selection, h.state_mut().sweep_sel) = (vec![wall], Some((wall, 0)));
            h.run();
            h.get_by_role_and_label(Role::ComboBox, "Type Selector").click_accesskit();
            save(&mut h, "4-wall-sweep-properties");
        }
    }
}
