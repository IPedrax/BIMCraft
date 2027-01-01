//! Join Roofs and Unjoin Roofs: a roof run into another from the ribbon, in a plan and the 3D view.

use super::*;

/// A gable roof, a small one over its south slope (a cricket), and one apart.
const TWO: &str = r#"roof {"level": 100001, "boundary": [[0, 0], [10000, 0], [10000, 8000], [0, 8000]], "slope": 30, "gables": [1, 3]}
roof {"level": 100001, "offset": 1700, "boundary": [[4000, 2300], [5200, 2300], [5200, 3900], [4000, 3900]], "slope": 25, "gables": [0, 2]}
roof {"level": 100001, "boundary": [[20000, 0], [23000, 0], [23000, 3000], [20000, 3000]]}"#;

#[test]
fn join_roofs_runs_the_selected_roof_into_the_one_clicked_and_unjoin_makes_it_whole() {
    let mut h = app(TWO);
    let (main, cricket, far) = (ids(&h, "roof")[0], ids(&h, "roof")[1], ids(&h, "roof")[2]);
    h.state_mut().open_sheet(Sheet::Plan(100001));
    h.run();
    click(&mut h, P2(4000.0, 3000.0));
    assert_eq!(h.state().selection, [cricket]);
    press_in_panel(&mut h, "Modify Roof", "Join Roofs");
    assert_eq!(h.state().tool, Tool::JoinRoofs, "{}", h.state().status.text);
    // Itself, or one it isn't over: it says why, and waits for another click.
    click(&mut h, P2(20000.0, 1500.0));
    assert!(h.state().status.error && h.state().status.text.contains("overlap in plan"), "{}", h.state().status.text);
    assert_eq!((h.state().tool.clone(), field(&h, cricket, "join")), (Tool::JoinRoofs, Value::Null));
    // The main roof, anywhere on it, not only at its edge.
    click(&mut h, P2(1500.0, 2000.0));
    assert_eq!(field(&h, cricket, "join"), json!(main), "{}", h.state().status.text);
    assert_eq!(h.state().status.text, format!("Joined to Roof {main}."));
    assert_eq!((h.state().selection.as_slice(), &h.state().tool), (&[cricket][..], &Tool::Modify), "the roof stays selected");
    press_in_panel(&mut h, "Modify Roof", "Unjoin Roofs");
    assert_eq!(field(&h, cricket, "join"), Value::Null);
    // One undo step.
    assert!(h.state_mut().run("undo", json!({})).is_some());
    h.run();
    assert_eq!(field(&h, cricket, "join"), json!(main));
    // The host can run into another roof too, but never back into the one that runs into it.
    h.state_mut().selection = vec![main];
    h.run();
    press_in_panel(&mut h, "Modify Roof", "Join Roofs");
    assert_eq!(h.state().tool, Tool::JoinRoofs);
    h.state_mut().join_roof_to(Some(cricket));
    assert!(h.state().status.error && h.state().status.text.contains("already runs into"));
    assert_eq!(field(&h, main, "join"), Value::Null);
    assert_eq!(h.state().unjoin_refused(), Some(format!("Roof {cricket} runs into this one: select that roof to unjoin it")));
    h.state_mut().set_tool(Tool::Modify);
    // With several selected, neither is on offer.
    h.state_mut().selection = vec![cricket, far];
    h.run();
    press_in_panel(&mut h, "Modify Roof", "Join Roofs");
    assert_eq!(h.state().tool, Tool::Modify);
}

#[test]
fn join_roofs_can_pick_a_wing_that_already_runs_into_the_main_roof() {
    let mut h = app(r#"@main = roof {"boundary":[[0,0],[12000,0],[12000,8000],[0,8000]],"slope":27}
roof {"boundary":[[1000,-3500],[7000,-3500],[7000,3000],[1000,3000]],"slope":30,"gables":[2],"join":"@main"}
roof {"boundary":[[1800,-5000],[4200,-5000],[4200,-1800],[1800,-1800]],"slope":28,"gables":[2]}"#);
    let roofs = ids(&h, "roof");
    let (main, wing, canopy) = (roofs[0], roofs[1], roofs[2]);
    h.state_mut().open_sheet(Sheet::Plan(100001));
    h.state_mut().selection = vec![canopy];
    h.run();
    press(&mut h, "Modify | Roofs");
    press_in_panel(&mut h, "Modify Roof", "Join Roofs");
    assert_eq!(h.state().tool, Tool::JoinRoofs, "{}", h.state().status.text);
    click(&mut h, P2(5000., -2000.));
    assert_eq!(field(&h, canopy, "join"), json!(wing), "{}", h.state().status.text);
    assert_eq!(field(&h, wing, "join"), json!(main));
}

#[test]
fn join_roofs_picks_the_roof_in_the_3d_view_too() {
    let mut h = app(TWO);
    let (main, cricket) = (ids(&h, "roof")[0], ids(&h, "roof")[1]);
    press(&mut h, "Default 3D View");
    h.state_mut().selection = vec![cricket];
    h.run();
    press(&mut h, "Modify | Roofs");
    press_in_panel(&mut h, "Modify Roof", "Join Roofs");
    // On the main roof's south slope: 1 m up it, its top there.
    let up = 3000.0 + 1000.0 * 30f64.to_radians().tan() + 300.0 / 30f64.to_radians().cos();
    let at = h.state().screen3([8000.0, 1000.0, up]);
    h.hover_at(at);
    h.run();
    click_at(&mut h, at);
    assert_eq!(field(&h, cricket, "join"), json!(main), "{}", h.state().status.text);
    assert_eq!(h.state().tool, Tool::Modify);
}

/// Pictures of the tool in both layouts, for looking at: `BIMCRAFT_SHOTS` names the folder.
#[test]
fn join_roofs_shots() {
    use crate::style::Profile;
    let Ok(folder) = std::env::var("BIMCRAFT_SHOTS") else { return };
    for (name, profile) in [("ribbon", Profile::Rev), ("tools-palette", Profile::BimCraft)] {
        let mut h = super::software::drawn(TWO, profile, true, true);
        let (main, cricket) = (ids(&h, "roof")[0], ids(&h, "roof")[1]);
        h.set_size(egui::vec2(1600.0, 900.0));
        h.state_mut().open_sheet(Sheet::Plan(100001));
        h.run();
        h.state_mut().selection = vec![cricket];
        h.run();
        if matches!(profile, Profile::Rev) {
            press(&mut h, "Modify | Roofs");
        }
        h.render().unwrap().save(std::path::Path::new(&folder).join(format!("join-roofs-{name}-1-selected.png"))).unwrap();
        h.state_mut().set_tool(Tool::JoinRoofs);
        h.run();
        let at = h.state().screen(P2(1500.0, 2000.0));
        h.hover_at(at);
        h.run();
        h.render().unwrap().save(std::path::Path::new(&folder).join(format!("join-roofs-{name}-2-hover.png"))).unwrap();
        h.state_mut().join_roof_to(Some(main));
        h.run();
        h.render().unwrap().save(std::path::Path::new(&folder).join(format!("join-roofs-{name}-3-joined.png"))).unwrap();
    }
}
