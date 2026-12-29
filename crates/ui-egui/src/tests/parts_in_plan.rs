//! The tools of a wall sweep and of a fascia already picked, in a plan: Add/Remove Walls, Modify Returns, Add/Remove Segments.
use super::by_camera::{HOUSE, banded};
use super::*;

/// The ground floor's plan, open.
fn plan(h: &mut Harness<BimApp>) {
    let level = ids(h, "level")[0];
    h.state_mut().open_sheet(Sheet::Plan(level));
    h.run();
}

fn hover(h: &mut Harness<BimApp>, q: P2) -> Pos2 {
    let at = h.state().screen(q);
    for _ in 0..3 {
        h.hover_at(at);
        h.run();
    }
    at
}

fn click(h: &mut Harness<BimApp>, q: P2) {
    let at = hover(h, q);
    click_at(h, at);
}

#[test]
fn a_sweep_picked_in_an_elevation_goes_on_and_off_walls_in_a_plan() {
    let (mut h, _, walls) = banded();
    plan(&mut h);
    assert_eq!(h.state().sweep_selected(), Some((walls[0], 0)), "picked from view to view");
    press(&mut h, "Add/Remove Walls");
    assert_eq!(h.state().tool, Tool::SweepWalls { wall: walls[0], sweep: 0 });
    let heights =
        |h: &Harness<BimApp>, k: usize| h.state().session.model.wall(walls[k]).unwrap().sweeps.iter().map(|s| s.height).collect::<Vec<_>>();
    let east = P2(8000.0, 3000.0);
    click(&mut h, east);
    assert_eq!(heights(&h, 1), [1000.0], "level with the first: {}", h.state().status.text);
    click(&mut h, east);
    assert!(heights(&h, 1).is_empty(), "off again");
    // Off every wall there is nothing to do, whatever wall the pointer was on last.
    let undo = h.state().session.history().len();
    click(&mut h, P2(4000.0, 3000.0));
    assert!(h.state().status.error && h.state().status.text.starts_with("Click a wall"), "{}", h.state().status.text);
    assert_eq!(h.state().session.history().len(), undo);
    // Off its own wall, the tool ends.
    click(&mut h, P2(4000.0, 0.0));
    assert!(heights(&h, 0).is_empty() && h.state().tool == Tool::Modify, "{}", h.state().status.text);
}

#[test]
fn modify_returns_turns_the_end_nearest_the_pointer_in_a_plan() {
    let (mut h, _, walls) = banded();
    plan(&mut h);
    press(&mut h, "Modify Returns");
    hover(&mut h, P2(200.0, -200.0));
    assert!(h.state().sweep_end_hot().is_some_and(|e| e.at[0].abs() < 200.0));
    assert_eq!(h.state().pointer_shown().map(|s| s.cursor), Some(crate::cursor::Cursor::Knife), "the knife stands for the pointer");
    click(&mut h, P2(200.0, -200.0));
    let returns = h.state().session.model.wall(walls[0]).unwrap().sweeps[0].returns;
    assert!(returns.start ^ returns.end, "that end alone: {returns:?}, {}", h.state().status.text);
    // The middle of the house is no end's.
    hover(&mut h, P2(4000.0, 3000.0));
    assert!(h.state().sweep_end_hot().is_none());
    h.key_press(egui::Key::Escape);
    h.run();
    assert_eq!((h.state().tool.clone(), h.state().sweep_selected()), (Tool::Modify, Some((walls[0], 0))));
}

#[test]
fn a_fascia_goes_round_its_roof_in_a_plan() {
    let mut h = wide(HOUSE);
    let roof = ids(&h, "roof")[0];
    h.state_mut().run("fascia", json!({"roof": roof, "edges": [0]})).unwrap();
    plan(&mut h);
    h.state_mut().set_tool(Tool::FasciaSegments { roof, fascia: 0 });
    h.run();
    let edges = |h: &Harness<BimApp>| match h.state().session.model.elements.get(roof) {
        Some(Element::Roof(r)) => r.fascias.first().map(|f| f.edges.clone()).unwrap_or_default(),
        _ => panic!(),
    };
    let east = P2(8500.0, 3000.0);
    hover(&mut h, east);
    assert!(h.state().fascia_lit().is_some_and(|(_, _, removing)| !removing));
    click(&mut h, east);
    assert_eq!(edges(&h), [0, 1], "{}", h.state().status.text);
    click(&mut h, east);
    assert_eq!(edges(&h), [0]);
    click(&mut h, P2(4000.0, 3000.0));
    assert!(h.state().status.error, "{}", h.state().status.text);
}

/// Pictures for a look (not a check): `BIMCRAFT_SHOTS=/dir cargo test -p bimcraft-ui-egui plan_part_shots -- --ignored`.
#[test]
#[ignore]
fn plan_part_shots() {
    use crate::style::Profile;
    let Ok(folder) = std::env::var("BIMCRAFT_SHOTS") else { return };
    for (name, profile, dark) in [("rev-light", Profile::Rev, false), ("bimcraft-dark", Profile::BimCraft, true)] {
        let mut h = super::software::drawn(HOUSE, profile, dark, false);
        let shot = |h: &mut Harness<BimApp>, what: &str| {
            let _ = h.render().unwrap().save(std::path::Path::new(&folder).join(format!("{what}-{name}.png")));
        };
        let (wall, roof) = (ids(&h, "wall")[0], ids(&h, "roof")[0]);
        let band = json!({"walls": [wall], "profile": "Band", "type": "Small", "height": 1000, "face": "interior"});
        h.state_mut().run("wall_sweep", band).unwrap();
        h.state_mut().run("fascia", json!({"roof": roof, "edges": [0]})).unwrap();
        plan(&mut h);
        h.state_mut().select_sweep(wall, 0);
        h.run();
        shot(&mut h, "sweep-picked");
        h.state_mut().set_tool(Tool::SweepWalls { wall, sweep: 0 });
        hover(&mut h, P2(8000.0, 3000.0));
        shot(&mut h, "sweep-walls");
        h.state_mut().set_tool(Tool::SweepReturns { wall, sweep: 0 });
        hover(&mut h, P2(200.0, -200.0));
        shot(&mut h, "sweep-returns");
        h.state_mut().set_tool(Tool::Modify);
        h.state_mut().selection = vec![roof];
        h.run();
        h.state_mut().set_tool(Tool::FasciaSegments { roof, fascia: 0 });
        hover(&mut h, P2(8500.0, 3000.0));
        shot(&mut h, "fascia-segments");
    }
}
