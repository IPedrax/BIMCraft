//! Architecture > Dormer Cut driven by hand: the main roof, the dormer's, then each side of the hole, in a plan and in the 3D
//! view; Enter, Finish and a click on empty space; the open side it names; Properties and Edit Dormer Cut.
use super::*;
use bimcraft_core::dormer_cut::DormerCut;
use bimcraft_core::model::Element;

/// A main roof at 45° with its south eave at y = 0, and on it a dormer of three walls, 200 thick, and a gable roof.
const HOUSE: &str = r#"roof {"level": "Level 2", "boundary": [[0, 0], [12000, 0], [12000, 8000], [0, 8000]], "slope": 45, "gables": [1, 3]}
roof {"level": "Level 2", "boundary": [[4700, 700], [7300, 700], [7300, 5000], [4700, 5000]], "slope": 30, "gables": [0, 2], "offset": 2000}
wall {"points": [[5000, 1000], [7000, 1000]], "level": "Level 2", "height": 3000, "attach_top": DORMER}
wall {"points": [[7000, 1000], [7000, 3000]], "level": "Level 2", "height": 3000, "attach_top": DORMER}
wall {"points": [[5000, 3000], [5000, 1000]], "level": "Level 2", "height": 3000, "attach_top": DORMER}"#;

/// [`HOUSE`] with its walls' tops on the dormer's roof, by the id it comes to have.
fn house() -> String {
    let mut s = Session::new();
    s.script(&HOUSE.lines().take(2).collect::<Vec<_>>().join("\n")).unwrap();
    let roof = s.model.elements.iter().filter(|(_, e)| e.category() == "roof").map(|(id, _)| *id).max().unwrap();
    HOUSE.replace("DORMER", &roof.to_string())
}

/// Where the two roofs meet, `x` mm from the dormer's ridge.
fn meets(x: f64) -> f64 {
    5000.0 + (1300.0 - x.abs()) * 30f64.to_radians().tan() - 3000.0 - 300.0 * 2f64.sqrt()
}

fn cut(h: &Harness<BimApp>) -> Option<DormerCut> {
    let id = ids(h, "dormercut").first().copied()?;
    match h.state().session.model.elements.get(id) {
        Some(Element::DormerCut(c)) => Some(c.clone()),
        _ => None,
    }
}

fn extent(c: &DormerCut) -> [i64; 4] {
    bimcraft_core::geom::ring_box(&c.outline.concat(), 0.0).map(|v| v.round() as i64)
}

fn plan(script: &str) -> Harness<'static, BimApp> {
    let mut h = wide(script);
    browse(&mut h, "Level 2");
    h.state_mut().set_tool(Tool::DormerCut);
    h.run();
    h
}

#[test]
fn a_dormer_is_cut_in_a_plan_by_clicking_its_roofs_its_walls_and_the_sloped_lines() {
    let mut h = plan(&house());
    assert_eq!(h.state().dormer_cut_prompt(), "Click the main roof, the one to cut.");
    click(&mut h, P2(2000.0, 1000.0));
    assert_eq!(h.state().dormer_cut_prompt(), "Click the dormer's roof. Esc twice cancels.");
    click(&mut h, P2(6000.0, 1600.0));
    assert!(h.state().dormer_cut.picks.has_roofs(), "{}", h.state().status.text);
    // The strip shows the face before the click.
    let at = h.state().screen(P2(6000.0, 1060.0));
    h.hover_at(at);
    h.run();
    assert!(matches!(h.state().dormer_cut.aim, Some(bimcraft_core::dormer_cut::pick::Aim::Wall(_))));
    for q in [P2(6000.0, 1060.0), P2(5060.0, 1600.0), P2(6940.0, 1600.0)] {
        click(&mut h, q);
    }
    assert_eq!(h.state().dormer_cut.picks.walls.len(), 3);
    // Asked to finish with the sloped lines not picked, it says so and cuts nothing.
    key(&mut h, Key::Enter);
    assert!(cut(&h).is_none() && h.state().status.error && h.state().status.text.contains("sloped line"), "{}", h.state().status.text);
    click(&mut h, P2(5500.0, meets(500.0)));
    click(&mut h, P2(6500.0, meets(500.0)));
    assert!(h.state().dormer_cut.picks.closed());
    let undo = h.state().session.history().len();
    key(&mut h, Key::Enter);
    let c = cut(&h).unwrap_or_else(|| panic!("{}", h.state().status.text));
    assert_eq!(h.state().session.history().len(), undo + 1, "one command");
    assert_eq!(extent(&c), [5100, 1100, 6900, meets(0.0).round() as i64]);
    // The cut is selected, its Properties list its walls, and Edit Dormer Cut goes back to the picks.
    assert_eq!((h.state().selection.clone(), h.state().tool.clone()), (ids(&h, "dormercut"), Tool::Modify));
    assert!(h.query_by_label("Main Roof").is_some() && h.get_all_by_label("Face").count() == 3);
    assert!(h.query_by_label("Wall 1 of 3").is_some() && h.query_by_label("Dimensions").is_some());
    press(&mut h, "Edit Dormer Cut");
    assert_eq!(h.state().tool, Tool::DormerCut);
    // The front moved across to its outside face; a click on empty space finishes.
    click(&mut h, P2(6000.0, 940.0));
    click(&mut h, P2(-1500.0, 3000.0));
    assert_eq!(ids(&h, "dormercut").len(), 1, "{}", h.state().status.text);
    assert_eq!(extent(&cut(&h).unwrap()), [5100, 900, 6900, meets(0.0).round() as i64]);
}

#[test]
fn escape_lets_the_picks_go_then_the_tool_and_backspace_the_last_one() {
    let mut h = plan(&house());
    click(&mut h, P2(2000.0, 1000.0));
    click(&mut h, P2(6000.0, 1600.0));
    click(&mut h, P2(6000.0, 1060.0));
    click(&mut h, P2(5060.0, 1600.0));
    key(&mut h, Key::Backspace);
    assert_eq!(h.state().dormer_cut.picks.walls.len(), 1);
    // A pick clicked again is taken out.
    click(&mut h, P2(6000.0, 1060.0));
    assert!(h.state().dormer_cut.picks.walls.is_empty());
    key(&mut h, Key::Escape);
    assert!(h.state().dormer_cut.picks.is_empty() && h.state().tool == Tool::DormerCut);
    key(&mut h, Key::Escape);
    assert_eq!(h.state().tool, Tool::Modify);
}

/// Finish and Cancel stand on the ribbon as a sketch's do, and on the Options Bar while another tab hides them.
#[test]
fn cancel_leaves_the_roof_and_a_cut_as_they_were() {
    let mut h = plan(&house());
    click(&mut h, P2(2000.0, 1000.0));
    assert!(h.query_by_label("Finish Dormer Cut").is_none(), "the ribbon's pair is enough");
    press(&mut h, "Cancel Edit Mode");
    assert_eq!((h.state().tool.clone(), ids(&h, "dormercut").len()), (Tool::Modify, 0));
    assert!(h.state().dormer_cut.picks.is_empty());
    h.state_mut().set_tool(Tool::DormerCut);
    h.run();
    for q in [
        P2(2000.0, 1000.0),
        P2(6000.0, 1600.0),
        P2(6000.0, 1060.0),
        P2(5060.0, 1600.0),
        P2(6940.0, 1600.0),
        P2(5500.0, meets(500.0)),
        P2(6500.0, meets(500.0)),
    ] {
        click(&mut h, q);
    }
    press(&mut h, "Architecture");
    press(&mut h, "Finish Dormer Cut");
    let made = cut(&h).unwrap_or_else(|| panic!("{}", h.state().status.text));
    let id = ids(&h, "dormercut")[0];
    h.state_mut().edit_dormer_cut(id);
    h.run();
    click(&mut h, P2(6000.0, 940.0));
    press(&mut h, "Cancel Edit Mode");
    assert_eq!(cut(&h).unwrap(), made);
    assert_eq!((h.state().selection.clone(), h.state().tool.clone()), (ids(&h, "dormercut"), Tool::Modify));
}

#[test]
fn the_options_bar_sets_core_and_offset_for_the_next_wall() {
    let mut h = plan(&house());
    assert!(!h.state().dormer_cut.core, "it starts on Finish");
    click(&mut h, P2(2000.0, 1000.0));
    click(&mut h, P2(6000.0, 1600.0));
    click(&mut h, P2(5060.0, 1600.0));
    type_into(&mut h, "Offset:", "50");
    click(&mut h, P2(6000.0, 1060.0));
    let walls = h.state().dormer_cut.picks.walls.clone();
    assert_eq!(walls.iter().map(|w| w.offset).collect::<Vec<_>>(), [0.0, 50.0]);
    type_into(&mut h, "Offset:", "wide");
    click(&mut h, P2(6940.0, 1600.0));
    assert!(h.state().status.error && h.state().dormer_cut.picks.walls.len() == 2, "a word is no offset");
}

#[test]
fn a_dormer_is_cut_in_the_3d_view_and_picked_there_by_its_outline() {
    let mut h = wide(&house());
    press(&mut h, "Default 3D View");
    h.state_mut().set_tool(Tool::DormerCut);
    h.run();
    let at = |h: &Harness<BimApp>, x: f64, y: f64, z: f64| h.state().screen3([x, y, z]);
    // From the south-east: the main roof's slope, the dormer's roof, and its front and east walls from outside.
    let top = |y: f64| 3000.0 + y + 300.0 * 2f64.sqrt();
    let q = at(&h, 10500.0, 1500.0, top(1500.0));
    click_at(&mut h, q);
    let ridge = 5000.0 + 1300.0 * 30f64.to_radians().tan();
    if let Ok(folder) = std::env::var("BIMCRAFT_DORMER_DUMP") {
        h.render().unwrap().save(std::path::Path::new(&folder).join("3d-start.png")).unwrap();
    }
    let q = at(&h, 6400.0, 900.0, ridge - 400.0 * 30f64.to_radians().tan() + 300.0 / 30f64.to_radians().cos());
    click_at(&mut h, q);
    assert!(h.state().dormer_cut.picks.has_roofs(), "{}", h.state().status.text);
    let q = at(&h, 6000.0, 900.0, 4850.0);
    click_at(&mut h, q);
    // The west wall can't be seen: its strip is on the side Space turns to.
    let q = at(&h, 7100.0, 1000.0, 4600.0);
    click_at(&mut h, q);
    let picks = &h.state().dormer_cut.picks;
    assert_eq!(picks.walls.len(), 2, "{:?} {}", picks, h.state().status.text);
    // What is left of the picks, as the plan would take them.
    let m = h.state().session.model.clone();
    let west = m.elements.guid(ids(&h, "wall")[2]).unwrap();
    let face = bimcraft_core::walls::Face::InteriorFinish;
    let aim = bimcraft_core::dormer_cut::pick::Aim::Wall(bimcraft_core::dormer_cut::CutWall { wall: west, face, offset: 0.0 });
    h.state_mut().dormer_cut.picks.click(&m, &aim).unwrap();
    let q = at(&h, 6500.0, meets(500.0), top(meets(500.0)));
    click_at(&mut h, q);
    assert_eq!(h.state().dormer_cut.picks.meeting.len(), 1, "{}", h.state().status.text);
    // The other by the valley that shows, where the dormer roof's own top comes down.
    let valley = meets(500.0) + 300.0 / 30f64.to_radians().cos();
    let q = at(&h, 5500.0, valley, top(valley));
    click_at(&mut h, q);
    assert!(h.state().dormer_cut.picks.closed(), "{}", h.state().status.text);
    // The view's own buttons are no click on empty space.
    for name in ["Zoom to Fit", "Zoom In", "Zoom Out"] {
        let q = h.get_by_label(name).rect().center();
        click_at(&mut h, q);
        assert!(cut(&h).is_none() && h.state().tool == Tool::DormerCut, "{name}");
    }
    key(&mut h, Key::Enter);
    let c = cut(&h).unwrap_or_else(|| panic!("{}", h.state().status.text));
    assert_eq!(extent(&c)[1], 900);
    // Off everything, nothing is selected; on its outline by the front wall, the cut.
    key(&mut h, Key::Escape);
    let q = at(&h, 6000.0, 900.0, top(900.0));
    click_at(&mut h, q);
    assert_eq!(h.state().selection, ids(&h, "dormercut"));
    // Its Delete closes the roof and leaves the walls and both roofs.
    key(&mut h, Key::Delete);
    assert_eq!((ids(&h, "dormercut").len(), ids(&h, "roof").len(), ids(&h, "wall").len()), (0, 2, 3));
}

#[test]
fn a_wall_dormers_eave_is_clicked_and_the_roof_is_notched() {
    let mut h = plan(&house().replace(", 700]", ", 200]").replace("1000]", "500]"));
    for q in [P2(2000.0, 1000.0), P2(6000.0, 1600.0), P2(4940.0, 1000.0), P2(7060.0, 1000.0)] {
        click(&mut h, q);
    }
    for q in [P2(5500.0, meets(500.0)), P2(6500.0, meets(500.0))] {
        click(&mut h, q);
    }
    key(&mut h, Key::Enter);
    assert!(
        h.state().status.text.contains("main roof's edge") || h.state().status.text.contains("dormer wall"),
        "{}",
        h.state().status.text
    );
    click(&mut h, P2(6000.0, 0.0));
    press(&mut h, "Finish Edit Mode");
    assert_eq!(extent(&cut(&h).unwrap_or_else(|| panic!("{}", h.state().status.text)))[1], 0);
}

#[test]
fn a_plans_zoom_buttons_a_miss_and_space_are_told_from_picks() {
    let mut h = plan(&house());
    click(&mut h, P2(2000.0, 1000.0));
    click(&mut h, P2(6000.0, 1600.0));
    // A click that takes nothing says what to click, as a hint.
    click(&mut h, P2(9000.0, 6000.0));
    assert!(!h.state().status.error && h.state().status.text.starts_with("Click each dormer wall"), "{}", h.state().status.text);
    // Space takes the front's far side, and is over with that wall.
    key(&mut h, Key::Space);
    click(&mut h, P2(6000.0, 1060.0));
    assert!(!h.state().dormer_cut.flip);
    for q in [P2(5060.0, 1600.0), P2(6940.0, 1600.0), P2(5500.0, meets(500.0))] {
        click(&mut h, q);
    }
    for name in ["Zoom In", "Zoom Out", "Zoom to Fit"] {
        let q = h.get_by_label(name).rect().center();
        click_at(&mut h, q);
        assert!(!h.state().status.error, "{name}: {}", h.state().status.text);
    }
    click(&mut h, P2(6500.0, meets(500.0)));
    key(&mut h, Key::Enter);
    let c = cut(&h).unwrap_or_else(|| panic!("{}", h.state().status.text));
    assert_eq!(extent(&c), [5100, 900, 6900, meets(0.0).round() as i64]);
    // Properties names the sides as they were picked, whichever way each wall was drawn.
    assert_eq!((h.get_all_by_value("Outside, Finish").count(), h.get_all_by_value("Inside, Finish").count()), (1, 2));
}

/// The ribbon has no width to spare for a button of its own: Dormer Cut is a row of Dormer's drop-down, which its name opens.
#[test]
fn dormer_cut_is_under_dormer() {
    let mut h = wide("");
    press(&mut h, "Architecture");
    assert!(h.query_by_label("Dormer Cut").is_none());
    let dormer = h.get_by_label("Dormer").rect();
    let name = egui::pos2(dormer.center().x, dormer.bottom() - 6.0);
    click_at(&mut h, name);
    if let Ok(folder) = std::env::var("BIMCRAFT_DORMER_DUMP") {
        h.render().unwrap().save(std::path::Path::new(&folder).join("drop-down.png")).unwrap();
    }
    press(&mut h, "Dormer Cut");
    assert_eq!(h.state().tool, Tool::DormerCut);
    // The button itself still places the one-click dormer.
    key(&mut h, Key::Escape);
    press(&mut h, "Dormer");
    assert_eq!(h.state().tool, Tool::Dormer);
}

/// A gable dormer drawn by hand in a feet-and-inches project, for a person to look at: `BIMCRAFT_DORMER_DUMP=<folder>` writes the
/// plan and the 3D view as the sides are picked, the hole once it is closed, and the cut selected, in the light and dark looks.
#[test]
fn a_dormer_cut_gallery() {
    let Ok(folder) = std::env::var("BIMCRAFT_DORMER_DUMP") else { return };
    let folder = std::path::PathBuf::from(folder);
    std::fs::create_dir_all(&folder).unwrap();
    for (look, dark) in [("light", false), ("dark", true)] {
        let script = format!("units {{\"length\": \"ft-in\"}}\n{}", house());
        let mut h = plan(&script);
        h.set_size(vec2(1500.0, 850.0));
        h.ctx.set_theme(if dark { egui::ThemePreference::Dark } else { egui::ThemePreference::Light });
        h.run_steps(4);
        let save = |h: &mut Harness<BimApp>, name: &str| h.render().unwrap().save(folder.join(format!("{name}-{look}.png"))).unwrap();
        for q in [P2(2000.0, 1000.0), P2(6000.0, 1600.0), P2(6000.0, 1060.0), P2(5060.0, 1600.0), P2(5500.0, meets(500.0))] {
            click(&mut h, q);
        }
        let at = h.state().screen(P2(6940.0, 1600.0));
        h.hover_at(at);
        h.run();
        save(&mut h, "plan-picking");
        click(&mut h, P2(6940.0, 1600.0));
        key(&mut h, Key::Enter);
        save(&mut h, "plan-open-side");
        click(&mut h, P2(6500.0, meets(500.0)));
        save(&mut h, "plan-closed");
        press(&mut h, "Default 3D View");
        h.run_steps(10);
        save(&mut h, "3d-closed");
        key(&mut h, Key::Enter);
        h.run_steps(10);
        save(&mut h, "3d-selected");
    }
}
