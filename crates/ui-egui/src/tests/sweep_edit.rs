//! A wall sweep picked in the 3D view, and Modify | Wall Sweeps: Add/Remove Walls, Modify Returns with its Return Options
//! (Straight Cut or Return), the end it would change marked under the cutter; and Place Wall Sweep's Restart Wall Sweep.
use super::*;
use bimcraft_core::walls::sweep_ends::{self, EndKind};
use bimcraft_core::walls::{self, Axis};

/// Two walls 8 m long east, 3 m apart, and a 100 by 200 profile "Band"; [`swept`] runs it 1 m up the first's south face, its
/// interior, which the default 3D view looks at.
const SWEPT: &str = r#"wall {"points": [[0,0],[8000,0]], "height": 3000}
wall {"points": [[0,3000],[8000,3000]], "height": 3000}
family {"name": "Band", "category": "profile", "types": {"Small": {}}, "profile": [{"start": [0, 0], "end": [100, 0]}, {"start": [100, 0], "end": [100, 200]}, {"start": [100, 200], "end": [0, 200]}, {"start": [0, 200], "end": [0, 0]}]}"#;

/// The app on [`SWEPT`] with the band on the first wall, in the 3D view: the app and the two walls.
fn swept() -> (Harness<'static, BimApp>, Id, Id) {
    swept_in(app(SWEPT))
}

/// [`swept`] in harness `h` on [`SWEPT`]: in another profile or window.
fn swept_in(mut h: Harness<'static, BimApp>) -> (Harness<'static, BimApp>, Id, Id) {
    let walls = ids(&h, "wall");
    let (front, back) = (walls[0], walls[1]);
    let r = h
        .state_mut()
        .session
        .execute("wall_sweep", &json!({"walls": [front], "profile": "Band", "type": "Small", "height": 1000, "face": "interior"}));
    assert!(r.is_ok(), "{r:?}");
    press(&mut h, "Default 3D View");
    (h, front, back)
}

/// A point on the band's outer face of wall `id`'s sweep, `x` along the wall.
fn on_band(h: &Harness<BimApp>, id: Id, x: f64) -> [f64; 3] {
    let e = sweep_ends::ends(&h.state().session.model, id);
    let end = e.first().expect("the band's ends");
    let face = end.at[1] + end.across.1 * 100.0;
    [x, face, 1100.0]
}

/// Hover `q`'s point on screen for a few frames, so the picture under it is drawn.
fn hover(h: &mut Harness<BimApp>, q: [f64; 3]) -> egui::Pos2 {
    let at = h.state().screen3(q);
    for _ in 0..3 {
        h.hover_at(at);
        h.run();
    }
    at
}

/// Click the band in Modify: the wall is selected, and the band in it.
fn pick_band(h: &mut Harness<BimApp>, front: Id) {
    let q = on_band(h, front, 4000.0);
    let at = hover(h, q);
    click_at(h, at);
    assert_eq!(h.state().selection, vec![front]);
    assert_eq!(h.state().sweep_selected(), Some((front, 0)), "the band, not only the wall");
}

#[test]
fn a_click_on_a_sweep_selects_it_and_brings_modify_wall_sweeps() {
    let (mut h, front, _) = swept();
    pick_band(&mut h, front);
    assert_eq!(h.state().context().as_deref(), Some("Modify | Wall Sweeps"));
    // Revit's Wall Sweep panel.
    let _ = h.get_by_label("Add/Remove Walls");
    let _ = h.get_by_label("Modify Returns");
    // A click on the wall away from the band selects the wall alone.
    let q = [2000.0, on_band(&h, front, 0.0)[1], 2500.0];
    let at = hover(&mut h, q);
    click_at(&mut h, at);
    assert_eq!(h.state().sweep_selected(), None);
    assert_eq!(h.state().context().as_deref(), Some("Modify | Walls"));
}

#[test]
fn modify_returns_marks_the_end_under_the_cutter_and_a_click_returns_it_or_cuts_it_straight() {
    let (mut h, front, _) = swept();
    pick_band(&mut h, front);
    press(&mut h, "Modify Returns");
    assert!(matches!(h.state().tool, Tool::SweepReturns { wall, sweep: 0 } if wall == front));
    // Return Options, Return on by default at 90°.
    let _ = h.get_by_label("Straight Cut");
    let _ = h.get_by_label("Return");
    assert_eq!(h.state().return_options(), (true, 90.0));
    // Near the wall's start (x 0) the start end is marked.
    let q = on_band(&h, front, 150.0);
    hover(&mut h, q);
    let hot = h.state().sweep_end_hot().expect("an end under the cutter");
    assert_eq!(hot.kind, EndKind::Start);
    assert_eq!(h.state().pointer_shown().map(|s| s.cursor), Some(crate::cursor::Cursor::Knife), "the knife stands for the pointer");
    let undo = h.state().session.history().len();
    let at = h.state().screen3(on_band(&h, front, 150.0));
    click_at(&mut h, at);
    assert_eq!(h.state().session.history().len(), undo + 1, "one command");
    let w = h.state().session.model.wall(front).cloned().expect("the wall");
    assert!(w.sweeps[0].returns.start && !w.sweeps[0].returns.end, "{:?}", w.sweeps[0].returns);
    // Straight Cut takes it back.
    press(&mut h, "Straight Cut");
    assert!(!h.state().return_options().0);
    let at = hover(&mut h, q);
    click_at(&mut h, at);
    let w = h.state().session.model.wall(front).cloned().expect("the wall");
    assert!(!w.sweeps[0].returns.start, "{:?}", w.sweeps[0].returns);
    // Still Modify Returns, on the same sweep; Escape goes back to it selected.
    assert!(matches!(h.state().tool, Tool::SweepReturns { .. }));
    h.key_press(egui::Key::Escape);
    h.run();
    assert_eq!(h.state().tool, Tool::Modify);
    assert_eq!(h.state().sweep_selected(), Some((front, 0)));
}

#[test]
fn add_remove_walls_runs_the_same_sweep_onto_a_wall_and_takes_it_off_again() {
    let (mut h, front, back) = swept();
    pick_band(&mut h, front);
    press(&mut h, "Add/Remove Walls");
    assert!(matches!(h.state().tool, Tool::SweepWalls { wall, sweep: 0 } if wall == front));
    // The back wall's south face, where it faces the front one: any of its faces takes the sweep on the same face as the first.
    let at = hover(&mut h, [4000.0, 3000.0 - 100.0, 2950.0]);
    assert_eq!(h.state().orbit_sweep_under().map(|u| u.0), Some(back), "the back wall is under the cursor");
    click_at(&mut h, at);
    let m = &h.state().session.model;
    let s = m.wall(back).map(|w| w.sweeps.clone()).unwrap_or_default();
    assert_eq!(s.len(), 1, "added");
    let first = m.wall(front).map(|w| w.sweeps[0].clone()).expect("the first");
    assert_eq!((s[0].profile.as_str(), s[0].type_name.as_str(), s[0].face, s[0].height), ("Band", "Small", first.face, 1000.0));
    click_at(&mut h, at);
    assert!(h.state().session.model.wall(back).is_some_and(|w| w.sweeps.is_empty()), "removed");
}

#[test]
fn place_wall_sweep_keeps_its_height_from_wall_to_wall_until_restart() {
    let mut h = app(SWEPT);
    press(&mut h, "Default 3D View");
    let walls = ids(&h, "wall");
    h.state_mut().set_tool(Tool::WallSweep);
    h.run();
    let _ = h.get_by_label("Restart Wall Sweep");
    let at = hover(&mut h, [4000.0, -100.0, 1500.0]);
    click_at(&mut h, at);
    let z0 = h.state().session.model.wall(walls[0]).map(|w| w.sweeps[0].height).expect("placed");
    // On the next wall, or the same one, the sweep stays at the first one's height, wherever the cursor is on it, so their corners can meet.
    hover(&mut h, [6000.0, -100.0, 2200.0]);
    let ghost = h.state().sweep_ghost().expect("the sweep to come").to_vec();
    let lowest = ghost.iter().flatten().map(|q| q[2]).fold(f64::INFINITY, f64::min);
    assert!((lowest - z0).abs() < 1.0, "at {z0}, not the cursor's height: {lowest}");
    press(&mut h, "Restart Wall Sweep");
    hover(&mut h, [6000.0, -100.0, 2200.0]);
    hover(&mut h, [6000.0, -100.0, 2210.0]);
    let ghost = h.state().sweep_ghost().expect("the sweep to come").to_vec();
    let lowest = ghost.iter().flatten().map(|q| q[2]).fold(f64::INFINITY, f64::min);
    assert!((lowest - 2210.0).abs() < 60.0, "a new sweep follows the cursor again: {lowest}");
}

/// Pictures of the sweep tools for a write-up: `BIMCRAFT_SWEEP_UI_DUMP=<folder>`.
#[test]
fn sweep_ui_screenshots() {
    let Ok(folder) = std::env::var("BIMCRAFT_SWEEP_UI_DUMP") else { return };
    std::fs::create_dir_all(&folder).unwrap();
    let save = |h: &mut Harness<BimApp>, name: &str| {
        h.run();
        h.render().unwrap().save(std::path::Path::new(&folder).join(format!("{name}.png"))).unwrap();
    };
    let (mut h, front, _) = swept();
    pick_band(&mut h, front);
    save(&mut h, "1-modify-wall-sweeps");
    press(&mut h, "Modify Returns");
    let q = on_band(&h, front, 150.0);
    hover(&mut h, q);
    save(&mut h, "2-modify-returns-hover");
    let at = h.state().screen3(q);
    click_at(&mut h, at);
    hover(&mut h, q);
    save(&mut h, "3-returned");
    let mut h = app(SWEPT);
    press(&mut h, "Default 3D View");
    h.state_mut().set_tool(Tool::WallSweep);
    h.run();
    hover(&mut h, [4000.0, -100.0, 1500.0]);
    save(&mut h, "4-place-wall-sweep");
    // An end grip held part way through its drag: the end where it would stand, and its offset.
    let (mut h, front, _) = swept();
    pick_band(&mut h, front);
    let start = sweep_ends::ends(&h.state().session.model, front).into_iter().find(|e| e.kind == EndKind::Start).unwrap();
    let from = h.state().screen3(start.at);
    let to = h.state().screen3([start.at[0] + 600.0, start.at[1], start.at[2]]);
    h.hover_at(from);
    h.run();
    h.event(egui::Event::PointerButton { pos: from, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE });
    for k in 1..=6 {
        h.hover_at(from + (to - from) * (k as f32 / 6.0));
        h.run();
    }
    save(&mut h, "5-grip-drag");
    // The Architecture tab's Build panel, its list open: Wall: Sweep under Wall and Curtain Wall.
    let mut h = app(SWEPT);
    press(&mut h, "Architecture");
    press(&mut h, "Build ▾");
    save(&mut h, "6-build-list");
    // Wall's own drop-down on the ribbon, from its name.
    let mut h = app(SWEPT);
    press(&mut h, "Architecture");
    let wall = h.get_all_by_label("Wall").map(|n| n.rect()).min_by(|a, b| a.top().total_cmp(&b.top())).unwrap();
    click_at(&mut h, egui::pos2(wall.center().x, wall.bottom() - 4.0));
    save(&mut h, "7-wall-drop-down");
}

#[test]
fn a_selected_sweeps_end_grip_dragged_along_the_wall_cuts_it_back_from_the_walls_start() {
    let (mut h, front, _) = swept();
    pick_band(&mut h, front);
    let start = sweep_ends::ends(&h.state().session.model, front).into_iter().find(|e| e.kind == EndKind::Start).expect("the start end");
    assert!(start.at[0].abs() < 1.0, "at the wall's start: {start:?}");
    let from = h.state().screen3(start.at);
    let to = h.state().screen3([start.at[0] + 600.0, start.at[1], start.at[2]]);
    let undo = h.state().session.history().len();
    drag_screen(&mut h, from, to, PointerButton::Primary);
    assert_eq!(h.state().session.history().len(), undo + 1, "one command, when the drag ends");
    let s = h.state().session.model.wall(front).map(|w| w.sweeps[0].clone()).expect("the band");
    assert!((s.start_offset - 600.0).abs() < 40.0, "cut back about 600: {}", s.start_offset);
    assert_eq!(s.end_offset, 0.0);
    assert_eq!(h.state().sweep_selected(), Some((front, 0)), "still selected");
}

#[test]
fn curved_wall_sweep_places_in_3d_and_its_grip_and_return_follow_the_curve() {
    let script = SWEPT.replacen("\"height\": 3000", "\"height\": 3000, \"arc\": 120", 1);
    let mut h = app(&script);
    press(&mut h, "Default 3D View");
    let id = ids(&h, "wall")[0];
    let (axis, face) = {
        let m = &h.state().session.model;
        let w = m.wall(id).unwrap();
        (Axis::of(w), walls::faces(m, w).1)
    };
    let at = |s, depth, z| {
        let p = axis.at(s, face - depth);
        [p.0, p.1, z]
    };
    h.state_mut().set_tool(Tool::WallSweep);
    h.run();
    let q = hover(&mut h, at(axis.length() / 2.0, 0.0, 1200.0));
    let ghost = h.state().sweep_ghost().expect("a curved sweep preview");
    assert!(ghost.len() > 20, "the preview follows the arc");
    click_at(&mut h, q);
    let sweep = &h.state().session.model.wall(id).unwrap().sweeps[0];
    assert_eq!(sweep.face, bimcraft_core::walls::sweeps::SweepFace::Interior);
    let height = sweep.height;
    h.state_mut().set_tool(Tool::Modify);
    h.run();
    let q = hover(&mut h, at(axis.length() / 2.0, 100.0, height + 100.0));
    click_at(&mut h, q);
    assert_eq!(h.state().sweep_selected(), Some((id, 0)));

    let s_to = axis.length() / 3.0;
    let from = h.state().screen3(at(0.0, 0.0, height));
    let to = h.state().screen3(at(s_to, 0.0, height));
    drag_screen(&mut h, from, to, PointerButton::Primary);
    let sweep = &h.state().session.model.wall(id).unwrap().sweeps[0];
    let expected = s_to * (1.0 - face / axis.radius().unwrap());
    assert!((sweep.start_offset - expected).abs() < 60.0, "offset along the finish arc: {}", sweep.start_offset);
    assert_eq!(sweep.end_offset, 0.0);

    press(&mut h, "Modify Returns");
    let q = hover(&mut h, at(s_to + 250.0, 100.0, height + 100.0));
    assert_eq!(h.state().sweep_end_hot().map(|end| end.kind), Some(EndKind::Start));
    click_at(&mut h, q);
    assert!(h.state().session.model.wall(id).unwrap().sweeps[0].returns.start);
}

#[test]
fn curved_wall_vertical_sweep_places_at_the_axis_station_in_section() {
    let curved = SWEPT.replacen("\"height\": 3000", "\"height\": 3000, \"arc\": 120", 1);
    let script = format!("{curved}\nsection {{\"start\": [-1000, -4000], \"end\": [9000, -4000]}}");
    let mut h = app(&script);
    let id = ids(&h, "wall")[0];
    let view = {
        let m = &h.state().session.model;
        m.elements.iter().find_map(|(id, e)| matches!(e, Element::Section(_)).then_some(*id)).unwrap()
    };
    h.state_mut().open_sheet(Sheet::Section(view));
    h.state_mut().set_tool(Tool::WallSweep);
    h.state_mut().sweep_vertical = true;
    h.run();
    let (at, along) = {
        let m = &h.state().session.model;
        let w = m.wall(id).unwrap();
        let axis = Axis::of(w);
        let along = axis.length() * 0.73;
        let p = axis.at(along, walls::faces(m, w).1);
        let shown = h.state().canvas.view(view).unwrap();
        let (cam, _) = bimcraft_core::render::section_camera(m, view, shown).unwrap();
        let (x, y, _) = cam.project([p.0, p.1, 1400.0]);
        (h.state().canvas.rect.min + egui::vec2(x as f32, y as f32), along)
    };
    for _ in 0..3 {
        h.hover_at(at);
        h.run();
    }
    assert!(h.state().sweep_ghost().is_some_and(|ghost| !ghost.is_empty()));
    click_at(&mut h, at);
    let sweep = &h.state().session.model.wall(id).unwrap().sweeps[0];
    assert!(sweep.vertical && (sweep.along - along).abs() < 50.0, "{sweep:?}");
    assert_eq!(sweep.face, bimcraft_core::walls::sweeps::SweepFace::Interior);
}

#[test]
fn modify_returns_sends_the_angle_typed() {
    let (mut h, front, _) = swept();
    pick_band(&mut h, front);
    press(&mut h, "Modify Returns");
    type_into(&mut h, "Angle:", "45");
    assert_eq!(h.state().return_options(), (true, 45.0));
    let q = on_band(&h, front, 7850.0);
    let at = hover(&mut h, q);
    assert_eq!(h.state().sweep_end_hot().map(|e| e.kind), Some(EndKind::End));
    click_at(&mut h, at);
    let r = h.state().session.model.wall(front).map(|w| w.sweeps[0].returns).expect("the band");
    assert!(r.end && r.end_angle == Some(45.0), "{r:?}");
}

#[test]
fn delete_with_a_sweep_picked_takes_the_sweep_off_and_leaves_the_wall() {
    let (mut h, front, _) = swept();
    pick_band(&mut h, front);
    key(&mut h, egui::Key::Delete);
    let w = h.state().session.model.wall(front).cloned();
    assert!(w.as_ref().is_some_and(|w| w.sweeps.is_empty()), "the wall stays, without its band");
    // Nothing is left selected, so a second Delete doesn't take the wall.
    key(&mut h, egui::Key::Delete);
    assert!(h.state().session.model.wall(front).is_some(), "the wall still stays");
}

#[test]
fn modify_returns_at_90_turns_an_end_returned_at_another_angle_square_again() {
    let (mut h, front, _) = swept();
    let r = h.state_mut().session.execute("wall_sweep_returns", &json!({"wall": front, "sweep": 0, "end": true, "angle": 45}));
    assert!(r.is_ok(), "{r:?}");
    pick_band(&mut h, front);
    press(&mut h, "Modify Returns");
    assert_eq!(h.state().return_options(), (true, 90.0));
    let q = on_band(&h, front, 7850.0);
    let at = hover(&mut h, q);
    click_at(&mut h, at);
    let r = h.state().session.model.wall(front).map(|w| w.sweeps[0].returns).expect("the band");
    assert!(r.end && r.end_angle.is_none(), "square again: {r:?}");
}

#[test]
fn an_end_grip_dragged_past_the_other_end_goes_past_it_and_the_sweep_runs_between_the_two() {
    let (mut h, front, _) = swept();
    let r = h.state_mut().session.execute("wall_sweep_extent", &json!({"wall": front, "sweep": 0, "end_offset": 2000}));
    assert!(r.is_ok(), "{r:?}");
    pick_band(&mut h, front);
    // The band runs from the wall's start to 6000; its start dragged 7000 east, past its end.
    let start = sweep_ends::ends(&h.state().session.model, front).into_iter().find(|e| e.kind == EndKind::Start).expect("the start end");
    let from = h.state().screen3(start.at);
    let to = h.state().screen3([start.at[0] + 7000.0, start.at[1], start.at[2]]);
    drag_screen(&mut h, from, to, PointerButton::Primary);
    let s = h.state().session.model.wall(front).map(|w| w.sweeps[0].clone()).expect("the band, still there");
    assert!((s.start_offset - 6000.0).abs() < 1.0, "from where its end was: {}", s.start_offset);
    assert!((s.end_offset - 1000.0).abs() < 60.0, "to where the drag left it: {}", s.end_offset);
}

#[test]
fn the_ribbons_vertical_is_the_options_bars() {
    let mut h = app(SWEPT);
    press(&mut h, "Default 3D View");
    h.state_mut().set_tool(Tool::WallSweep);
    h.run();
    // The ribbon's and the Options Bar's both carry the label: the ribbon's button is the big one.
    let n = h.query_all_by_label("Vertical").count();
    assert!(n >= 1);
    h.query_all_by_label("Vertical").next().expect("Vertical").click();
    h.run();
    assert!(h.state().sweep_vertical);
}

#[test]
fn walls_name_on_the_ribbon_drops_down_wall_curtain_wall_and_wall_sweep() {
    let mut h = app(SWEPT);
    press(&mut h, "Architecture");
    let wall = h.get_all_by_label("Wall").map(|n| n.rect()).min_by(|a, b| a.top().total_cmp(&b.top())).expect("Wall");
    // The icon starts the tool; the name, with its caret, drops the kinds down.
    click_at(&mut h, egui::pos2(wall.center().x, wall.bottom() - 4.0));
    assert_eq!(h.state().tool, Tool::Modify, "the drop-down, not the tool");
    let _ = h.get_by_label("Curtain Wall");
    press(&mut h, "Wall: Sweep");
    assert_eq!(h.state().tool, Tool::WallSweep);
    h.state_mut().set_tool(Tool::Modify);
    h.run();
    click_at(&mut h, egui::pos2(wall.center().x, wall.top() + 10.0));
    assert!(matches!(h.state().tool, Tool::Wall(_)), "the icon starts Wall: {:?}", h.state().tool);
}

/// The sweep tools in both profiles and the three looks, drawn on the processor: `BIMCRAFT_SWEEP_LOOKS=<folder>`.
#[test]
#[ignore]
fn sweep_looks() {
    let Ok(folder) = std::env::var("BIMCRAFT_SWEEP_LOOKS") else { return };
    std::fs::create_dir_all(&folder).unwrap();
    let script = format!("{SWEPT}\nsection {{\"start\": [-1000, -3000], \"end\": [9000, -3000], \"name\": \"South\"}}");
    for profile in crate::style::Profile::ALL {
        for (look, dark, light_canvas) in [("light", false, false), ("dark", true, false), ("dark-ui-light-canvas", true, true)] {
            let name = |scene: &str| format!("{}-{look}-{scene}.png", profile.code());
            let save = |h: &mut Harness<BimApp>, scene: &str| {
                h.run();
                h.render().unwrap().save(std::path::Path::new(&folder).join(name(scene))).unwrap();
            };
            let fresh = || {
                let mut h = super::software::drawn(&script, profile, dark, light_canvas);
                let walls = ids(&h, "wall");
                let r = h.state_mut().session.execute(
                    "wall_sweep",
                    &json!({"walls": [walls[0]], "profile": "Band", "type": "Small", "height": 1000, "face": "interior"}),
                );
                assert!(r.is_ok(), "{r:?}");
                h.state_mut().open_sheet(Sheet::View3D);
                h.run();
                (h, walls[0])
            };
            // Place Wall Sweep in the 3D view, its shadow at the cursor.
            let (mut h, _) = fresh();
            h.state_mut().set_tool(Tool::WallSweep);
            h.run();
            hover(&mut h, [4000.0, -100.0, 2300.0]);
            save(&mut h, "1-place-3d");
            // Modify | Wall Sweeps, Modify Returns over the band's end.
            let (mut h, front) = fresh();
            pick_band(&mut h, front);
            save(&mut h, "2-modify-wall-sweeps");
            if h.query_by_label("Modify Returns").is_some() {
                press(&mut h, "Modify Returns");
                let q = on_band(&h, front, 150.0);
                hover(&mut h, q);
                save(&mut h, "3-modify-returns");
            }
            // Place Wall Sweep in a section.
            let (mut h, _) = fresh();
            let view = {
                let m = &h.state().session.model;
                m.elements.iter().find_map(|(k, e)| matches!(e, Element::Section(_)).then_some(*k)).unwrap()
            };
            h.state_mut().open_sheet(Sheet::Section(view));
            h.state_mut().set_tool(Tool::WallSweep);
            h.run();
            let at = {
                let m = &h.state().session.model;
                let shown = h.state().canvas.view(view).unwrap();
                let (cam, _) = bimcraft_core::render::section_camera(m, view, shown).unwrap();
                let (x, y, _) = cam.project([5000.0, -100.0, 2200.0]);
                h.state().canvas.rect.min + egui::vec2(x as f32, y as f32)
            };
            for _ in 0..3 {
                h.hover_at(at);
                h.run();
            }
            save(&mut h, "4-place-section");
            // Where the tool is found: the ribbon's Wall drop-down (Rev), or the Build list (BIMCraft's palette).
            let (mut h, _) = fresh();
            if profile == crate::style::Profile::Rev {
                press(&mut h, "Architecture");
                let wall = h.get_all_by_label("Wall").map(|n| n.rect()).min_by(|a, b| a.top().total_cmp(&b.top())).unwrap();
                click_at(&mut h, egui::pos2(wall.center().x, wall.bottom() - 4.0));
            }
            save(&mut h, "5-finding-it");
        }
    }
}

#[test]
fn a_click_off_every_wall_places_no_sweep_and_finishes_place_wall_sweep() {
    let mut h = app(SWEPT);
    press(&mut h, "Default 3D View");
    let walls = ids(&h, "wall");
    h.state_mut().set_tool(Tool::WallSweep);
    h.run();
    hover(&mut h, [4000.0, -100.0, 1500.0]);
    assert!(h.state().sweep_ghost().is_some(), "on the wall, the sweep to come");
    // Off the walls the ghost goes, and a click there adds nothing: it ends the tool, as Revit's does.
    let empty = h.state().view_rect.left_center() + egui::vec2(12.0, 0.0);
    for _ in 0..3 {
        h.hover_at(empty);
        h.run();
    }
    assert!(h.state().sweep_ghost().is_none(), "no sweep shown off the walls");
    let undo = h.state().session.history().len();
    click_at(&mut h, empty);
    assert_eq!(h.state().session.history().len(), undo, "no sweep added");
    assert!(walls.iter().all(|w| h.state().session.model.wall(*w).is_some_and(|w| w.sweeps.is_empty())));
    assert_eq!(h.state().tool, Tool::Modify);
    assert!(h.state().status.text.is_empty(), "{:?}", h.state().status.text);
}

/// Repeat and Recent Commands keep only tools that place: Modify Returns works on one sweep, which may no longer be
/// selected when the tool would be repeated.
#[test]
fn repeat_leaves_out_tools_on_one_sweep() {
    let (mut h, front, _) = swept();
    pick_band(&mut h, front);
    press(&mut h, "Modify Returns");
    key(&mut h, Key::Escape);
    key(&mut h, Key::Escape);
    h.state_mut().selection.clear();
    h.state_mut().set_tool(Tool::Modify);
    h.run();
    assert!(
        !h.state().recent_tools.iter().any(|t| matches!(t, Tool::SweepReturns { .. })),
        "Modify Returns went into Recent Commands: {:?}",
        h.state().recent_tools
    );
    h.state_mut().repeat_tool(0);
    h.run();
    assert!(!matches!(h.state().tool, Tool::SweepReturns { .. }), "Repeat started Modify Returns: {:?}", h.state().tool);
}

#[test]
fn a_selected_sweeps_properties_are_its_own_and_change_it() {
    let (mut h, front, _) = swept();
    pick_band(&mut h, front);
    // Revit's Wall Sweeps palette, not the wall's.
    let _ = h.get_by_label("Wall Sweeps (1)");
    assert!(h.query_by_label("Base Constraint").is_none(), "not the wall's rows");
    let _ = text_field(&h, "Offset From Wall");
    // Laid out as Revit's: Wall Sweep over its type, its wall's Level, its Length, Identity Data and its wall's phases.
    let _ = h.get_by_role_and_label(Role::ComboBox, "Type Selector");
    for row in ["Level", "Length", "Comments", "Mark", "Phase Created", "Phase Demolished", "Edit Type"] {
        assert!(h.query_by_label(row).is_some(), "{row}");
    }
    type_role(&mut h, Role::TextInput, "Mark", "WS-1");
    assert_eq!(h.state().session.model.wall(front).map(|w| w.sweeps[0].mark.clone()).as_deref(), Some("WS-1"));
    let undo = h.state().session.history().len();
    type_role(&mut h, Role::TextInput, "Offset From Level", "1500");
    let w = h.state().session.model.wall(front).cloned().expect("the wall");
    assert_eq!(w.sweeps[0].height, 1500.0);
    assert_eq!(h.state().session.history().len(), undo + 1, "one wall_sweep_set");
    assert_eq!(h.state().sweep_selected(), Some((front, 0)), "still selected");
    // Flip and the other face, each a click.
    // Further down the palette, which scrolls.
    h.get_by_role_and_label(Role::CheckBox, "Flip").scroll_to_me();
    h.run();
    h.get_by_role_and_label(Role::CheckBox, "Flip").click();
    h.run();
    assert!(h.state().session.model.wall(front).is_some_and(|w| w.sweeps[0].flip));
    // One the wall can't hold is refused, said in the corner, and the sweep stays.
    h.get_by_role_and_label(Role::TextInput, "Offset From Level").scroll_to_me();
    h.run();
    type_role(&mut h, Role::TextInput, "Offset From Level", "9000");
    assert!(h.state().status.error, "{}", h.state().status.text);
    assert_eq!(h.state().session.model.wall(front).map(|w| w.sweeps[0].height), Some(1500.0));
}

#[test]
fn return_options_stand_in_the_options_bar_whole_in_a_short_window_and_the_house_goes_under_it() {
    for (profile, size) in [("BIMCraft", egui::vec2(1280.0, 560.0)), ("Rev", egui::vec2(1280.0, 560.0))] {
        let h = if profile == "Rev" { app(SWEPT) } else { bimcraft(SWEPT) };
        let (mut h, front, _) = swept_in(h);
        h.set_size(size);
        h.run();
        pick_band(&mut h, front);
        // Down the Tools palette, which scrolls in a short window.
        h.get_by_label("Modify Returns").scroll_to_me();
        h.run();
        press(&mut h, "Modify Returns");
        assert!(matches!(h.state().tool, Tool::SweepReturns { .. }), "{profile}: {:?}", h.state().tool);
        let bar = h.state().options_rect;
        assert!(bar.is_positive(), "{profile}: an Options Bar");
        let angle = text_field(&h, "Angle:").rect();
        assert!(bar.contains_rect(angle), "{profile}: the Angle in the Options Bar, {angle:?} in {bar:?}");
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, size);
        assert!(screen.contains_rect(angle), "{profile}: on screen");
        let straight = h.get_by_role_and_label(Role::RadioButton, "Straight Cut").rect();
        assert!(bar.contains_rect(straight), "{profile}: Straight Cut beside it");
        // Wall: Sweep's long bar never runs over the house.
        h.key_press(egui::Key::Escape);
        h.run();
        h.state_mut().set_tool(Tool::WallSweep);
        h.run();
        let view = h.state().orbit.rect;
        let house = crate::orbit::Orbit::house_rect(view, h.state().nav_corner(view));
        let bar = h.state().options_rect;
        assert!(house.is_none_or(|r| !r.intersects(bar)), "{profile}: {house:?} clear of {bar:?}");
    }
}

#[test]
fn hovering_a_sweep_lights_the_sweep_alone_and_tab_goes_on_to_its_wall() {
    let (mut h, front, _) = swept();
    let q = on_band(&h, front, 4000.0);
    hover(&mut h, q);
    assert_eq!(h.state().sweep_hot(), Some((front, 0)), "the band under the pointer");
    let hover_tint = crate::orbit::rgb(crate::style::canvas_pal().hover);
    assert!(!h.state().orbit.tints_shown().contains(&(front, hover_tint)), "not the whole wall");
    // Tab: the wall, whole, as Revit's; a click then takes the wall, not the band.
    key(&mut h, egui::Key::Tab);
    hover(&mut h, q);
    assert_eq!(h.state().sweep_hot(), None);
    assert!(h.state().orbit.tints_shown().contains(&(front, hover_tint)), "the wall lit");
    let at = h.state().screen3(q);
    click_at(&mut h, at);
    assert_eq!(h.state().selection, vec![front]);
    assert_eq!(h.state().sweep_selected(), None, "the wall, not its band");
    // Off the band, on the wall, the wall lights as before.
    let wall = [2000.0, on_band(&h, front, 0.0)[1], 2500.0];
    hover(&mut h, wall);
    assert_eq!(h.state().sweep_hot(), None);
}
