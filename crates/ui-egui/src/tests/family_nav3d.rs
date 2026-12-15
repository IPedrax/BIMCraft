//! The family's {3D} drawn and moved as the project's 3D view is (`orbit.rs`): the wheel zooms toward the point under the
//! cursor, the middle button pans, Shift and the middle button orbit, a primary drag orbits about the point under the pointer,
//! the triad and the view house (the ViewCube) turn it, and the 3D mouse moves it; on the card as on the processor.

use super::preview_visibility::{Pictures, cabinet};
use super::*;
use crate::spacemouse::SpaceMouse;
use bimcraft_core::triad::{self, End};
use bimcraft_core::view3d::Camera;

/// The cabinet's first box's front, and its second's, in the family's axes.
const PLINTH: [f64; 3] = [500.0, 0.0, 250.0];
const TOP: [f64; 3] = [2500.0, 0.0, 300.0];

fn camera(h: &Harness<BimApp>) -> Camera {
    h.state().active_family().and_then(|ed| ed.orbit.camera).expect("{3D} drawn")
}

fn at(h: &Harness<BimApp>, p: [f64; 3]) -> Pos2 {
    h.state().family_screen3(p).expect("{3D} drawn")
}

/// A drag with `button` and `modifiers` between points on screen, in steps.
fn drag_with(h: &mut Harness<BimApp>, a: Pos2, b: Pos2, button: PointerButton, modifiers: Modifiers) {
    h.event(Event::ModifiersChanged(modifiers));
    h.hover_at(a);
    h.run();
    h.event(Event::PointerButton { pos: a, button, pressed: true, modifiers });
    h.run();
    for t in [0.25, 0.5, 0.75, 1.0] {
        h.event(Event::PointerMoved(a + (b - a) * t));
        h.run();
    }
    h.event(Event::PointerButton { pos: b, button, pressed: false, modifiers });
    h.run();
    h.event(Event::ModifiersChanged(Modifiers::NONE));
    h.run();
}

fn opened() -> (Harness<'static, BimApp>, Pictures) {
    let (mut h, pictures) = cabinet();
    // Off the view, so nothing is lit under the pointer.
    h.hover_at(pos2(2.0, 2.0));
    h.run();
    (h, pictures)
}

#[test]
fn the_wheel_zooms_toward_the_point_under_the_cursor() {
    let (mut h, _) = opened();
    let (before, cursor) = (camera(&h), at(&h, PLINTH));
    h.hover_at(cursor);
    h.event(Event::MouseWheel {
        unit: MouseWheelUnit::Point,
        delta: vec2(0.0, 120.0),
        phase: TouchPhase::Move,
        modifiers: Modifiers::NONE,
        source: egui::MouseWheelSource::Unknown,
    });
    h.run();
    let after = camera(&h);
    assert!(after.scale > before.scale * 1.2, "closer: {} from {}", after.scale, before.scale);
    assert!(at(&h, PLINTH).distance(cursor) < 3.0, "the plinth stays under the cursor: {:?} from {cursor:?}", at(&h, PLINTH));
}

#[test]
fn the_middle_button_pans_and_shift_and_the_middle_button_orbit() {
    let (mut h, _) = opened();
    let (before, from) = (camera(&h), at(&h, PLINTH));
    drag_with(&mut h, from, from + vec2(80.0, 40.0), PointerButton::Middle, Modifiers::NONE);
    let panned = camera(&h);
    assert_eq!((panned.azimuth, panned.elevation, panned.scale), (before.azimuth, before.elevation, before.scale), "only moved");
    assert!(at(&h, PLINTH).distance(from + vec2(80.0, 40.0)) < 3.0, "the plinth follows the hand: {:?}", at(&h, PLINTH));
    let from = at(&h, PLINTH);
    drag_with(&mut h, from, from + vec2(100.0, 0.0), PointerButton::Middle, Modifiers::SHIFT);
    let turned = camera(&h);
    assert!((turned.azimuth - panned.azimuth).abs() > 20.0, "turned: {} from {}", turned.azimuth, panned.azimuth);
}

#[test]
fn a_primary_drag_orbits_about_the_point_under_the_pointer_where_it_began() {
    let (mut h, _) = opened();
    let (before, from) = (camera(&h), at(&h, TOP));
    drag_with(&mut h, from, from + vec2(-90.0, 30.0), PointerButton::Primary, Modifiers::NONE);
    let after = camera(&h);
    assert!((after.azimuth - before.azimuth).abs() > 20.0 && after.elevation != before.elevation, "{after:?}");
    assert!(at(&h, TOP).distance(from) < 6.0, "the top's front stays where the drag began: {:?} from {from:?}", at(&h, TOP));
    assert_eq!(h.state().active_family().unwrap().selected_form(), None, "a drag selects nothing");
}

/// Where the family's gizmo stood in the last frame.
fn gizmo_at(h: &Harness<BimApp>) -> crate::view_house::Nav {
    h.state().active_family().and_then(|f| f.orbit.nav).expect("the family's {3D} has shown")
}

/// The family's view house, where it stands.
fn house(h: &Harness<BimApp>) -> egui::Rect {
    let nav = gizmo_at(h);
    crate::view_house::rect(nav.canvas, nav.corner).expect("the view house shows")
}

/// The family open with the view house picked as its gizmo (the triad is the family's default).
fn with_house() -> (Harness<'static, BimApp>, Pictures) {
    let (mut h, pictures) = opened();
    h.state_mut().gizmos.family = crate::view_house::Gizmo::House;
    h.run();
    (h, pictures)
}

#[test]
fn the_family_s_3d_shows_the_triad_or_the_house_never_both_in_the_canvas_s_corner_as_the_project_s() {
    let (mut h, _) = opened();
    let nav = gizmo_at(&h);
    // Up to the ribbon, as the project's 3D view, not below the Options Bar's row the view's pane keeps.
    let pane = h.state().view_rect;
    assert!(nav.canvas.top() < pane.top() && (nav.corner.y - nav.canvas.top() - 14.0).abs() < 0.5, "{nav:?} over {pane:?}");
    let top = h.state().active_family().unwrap().orbit.triad_at(End::PlusZ).expect("the triad shows by default");
    click_at(&mut h, top);
    assert!(triad::looks_from(&camera(&h), End::PlusZ), "seen from the top: {:?}", camera(&h));
    // The house picked: the triad goes.
    h.state_mut().gizmos.family = crate::view_house::Gizmo::House;
    h.run();
    assert_eq!(h.state().active_family().unwrap().orbit.triad_at(End::PlusZ), None, "never both");
    assert!(house(&h).top() <= nav.corner.y + 0.5 && house(&h).right() <= nav.corner.x, "in the corner: {:?}", house(&h));
}

#[test]
fn the_view_house_turns_the_family_s_3d() {
    let (mut h, _) = with_house();
    let top = crate::view_house::zone_points(&camera(&h), house(&h), [0, 0, 1])[0];
    click_at(&mut h, top);
    assert!(triad::looks_from(&camera(&h), End::PlusZ), "seen from the top: {:?}", camera(&h));
    // From the top the front is seen edge on: turn back to the default view first, with Home.
    let home = crate::view_house::home_rect(house(&h)).center();
    click_at(&mut h, home);
    let front = crate::view_house::zone_points(&camera(&h), house(&h), [0, -1, 0]);
    assert_eq!(front.len(), 1, "the front's middle shows");
    click_at(&mut h, front[0]);
    let now = camera(&h);
    assert_eq!((now.azimuth, now.elevation), (-90.0, 0.0), "seen from the front");
    assert_eq!(h.state().active_family().unwrap().selected_form(), None, "the house's clicks select nothing");
    click_at(&mut h, home);
    let now = camera(&h);
    assert_eq!((now.azimuth, now.elevation), (bimcraft_core::view3d::AZIMUTH, bimcraft_core::view3d::ELEVATION), "home again");
}

#[test]
fn a_drag_on_the_view_house_orbits_the_family_and_selects_nothing() {
    let (mut h, _) = with_house();
    let before = camera(&h);
    let from = crate::view_house::zone_points(&before, house(&h), [1, 0, 0])[0];
    drag_with(&mut h, from, from + vec2(40.0, 0.0), PointerButton::Primary, Modifiers::NONE);
    let after = camera(&h);
    assert!((after.azimuth - before.azimuth).abs() > 5.0, "turned round: {after:?} from {before:?}");
    assert_eq!(h.state().active_family().unwrap().selected_form(), None, "a drag on the house selects nothing");
}

#[test]
fn the_3d_mouse_turns_the_family_s_3d() {
    let (mut h, _) = opened();
    let start = camera(&h);
    h.state_mut().space_mouse = Some(SpaceMouse::held([0.0, 0.0, 0.0, 0.0, 0.0, 0.8]));
    for _ in 0..3 {
        h.step();
    }
    let spun = camera(&h);
    assert!((spun.azimuth - start.azimuth).abs() > 5.0, "{spun:?} from {start:?}");
    h.state_mut().space_mouse = None;
    h.run();
}

mod gpu {
    use super::*;

    /// The cabinet's family open in a window with a card, and the project's 3D view drawn on it before.
    fn on_card() -> Option<Harness<'static, BimApp>> {
        let gpu = crate::gpu::headless()?;
        let mut s = Session::new();
        s.script(&format!("{BOX}\n{}", super::super::preview_visibility::CABINET)).unwrap();
        let mut app = BimApp::new(s);
        app.card = crate::gpu::Card::with(gpu);
        let mut h = Harness::builder()
            .with_accessibility_check(false)
            .allow_missing_glyphs()
            .with_size([1600.0, 900.0])
            .with_max_steps(64)
            .build_ui_state(|ui, app: &mut BimApp| app.show(ui), app);
        h.run();
        press(&mut h, "Default 3D View");
        h.run();
        assert!(h.state().orbit.on_card, "the project's 3D view on the card");
        h.state_mut().edit_family("Cabinet");
        h.run();
        h.hover_at(pos2(2.0, 2.0));
        h.run();
        Some(h)
    }

    #[test]
    fn the_family_s_3d_is_drawn_on_the_card_picked_through_its_mesh_and_moved_by_the_hand() {
        let Some(mut h) = on_card() else { return };
        let ed = h.state().active_family().unwrap();
        assert!(ed.orbit.on_card, "{{3D}} on the card");
        // The project's mesh is kept on the card beside the family's.
        let project = h.state().orbit.mesh.as_ref().and_then(|(_, m)| m.as_ref().ok()).cloned().expect("the project's mesh");
        assert!(h.state().card.gpu.as_ref().unwrap().parks(&project), "the project's mesh parked");
        let at = at(&h, PLINTH);
        click_at(&mut h, at);
        assert_eq!(h.state().active_family().unwrap().selected_form(), Some(0), "a click on the card's picture picks the first box");
        let before = camera(&h);
        h.hover_at(at);
        h.event(Event::MouseWheel {
            unit: MouseWheelUnit::Point,
            delta: vec2(0.0, 120.0),
            phase: TouchPhase::Move,
            modifiers: Modifiers::NONE,
            source: egui::MouseWheelSource::Unknown,
        });
        h.run();
        assert!(camera(&h).scale > before.scale * 1.2, "the wheel zooms on the card too");
    }
}

/// The view house drawn alone in `rect` as `cam` turns it, with the pointer at `hover`: the colours at `at`. (The family's
/// {3D} keeps its pictures in a renderer that draws none, so the house is drawn on a harness of its own.)
fn house_ink(cam: Camera, rect: egui::Rect, hover: Option<Pos2>, at: &[Pos2]) -> Vec<[u8; 4]> {
    named_ink(cam, rect, hover, 0.0, at)
}

/// As [`house_ink`], with the sides' names `names` of the way faded in.
fn named_ink(cam: Camera, rect: egui::Rect, hover: Option<Pos2>, names: f32, at: &[Pos2]) -> Vec<[u8; 4]> {
    let colours = crate::view_house::Colours::default();
    let mut h = Harness::builder()
        .with_accessibility_check(false)
        .allow_missing_glyphs()
        .with_size([240.0, 140.0])
        .build_ui(move |ui| crate::view_house::draw(ui.painter(), &cam, rect, hover, names, &colours));
    h.run();
    let image = h.render().unwrap();
    at.iter().map(|p| image.get_pixel(p.x.round() as u32, p.y.round() as u32).0).collect()
}

/// The house with the pointer on a side, an edge and a corner, names shown, from the default view, from the front and from
/// below, four times its size: saved where `BIMCRAFT_VIEWCUBE_DUMP` says (only then).
#[test]
fn view_house_zones_screenshots() {
    let Ok(dir) = std::env::var("BIMCRAFT_VIEWCUBE_DUMP") else { return };
    std::fs::create_dir_all(&dir).unwrap();
    let (h, _) = opened();
    let home = Camera { azimuth: bimcraft_core::view3d::AZIMUTH, elevation: bimcraft_core::view3d::ELEVATION, ..camera(&h) };
    let front = Camera { azimuth: -90.0, elevation: 0.0, ..home };
    let below = Camera { azimuth: 30.0, elevation: -35.0, ..home };
    let back = Camera { azimuth: 135.0, elevation: 50.0, ..home };
    let rect = egui::Rect::from_min_size(egui::pos2(14.0, 14.0), vec2(crate::view_house::SIZE, crate::view_house::SIZE));
    for dark in [false, true] {
        for (view, cam) in [("home", home), ("front", front), ("below", below), ("back", back)] {
            for (name, zone) in [("none", None), ("face", Some([0, -1, 0])), ("edge", Some([1, -1, 0])), ("corner", Some([1, -1, 1]))] {
                let hover = zone.and_then(|z| crate::view_house::zone_points(&cam, rect, z).first().copied());
                let colours = crate::view_house::Colours::default();
                let names = if zone.is_some() { 1.0 } else { 0.0 };
                let mut h = Harness::builder()
                    .with_accessibility_check(false)
                    .allow_missing_glyphs()
                    .with_size([120.0, 120.0])
                    .with_pixels_per_point(4.0)
                    .build_ui(move |ui| {
                        let ground = if dark { egui::Color32::from_rgb(40, 42, 46) } else { egui::Color32::WHITE };
                        ui.painter().rect_filled(ui.max_rect().expand(8.0), 0.0, ground);
                        crate::view_house::draw(ui.painter(), &cam, rect, hover, names, &colours);
                    });
                h.run();
                let look = if dark { "dark" } else { "light" };
                h.render().unwrap().save(std::path::Path::new(&dir).join(format!("house-{look}-{view}-{name}.png"))).unwrap();
            }
        }
    }
}

#[test]
fn the_view_house_s_names_are_lettered_on_its_sides_seen() {
    let (h, _) = opened();
    let rect = egui::Rect::from_min_size(egui::pos2(60.0, 20.0), vec2(crate::view_house::SIZE, crate::view_house::SIZE));
    let near_front = Camera { azimuth: -80.0, elevation: 5.0, ..camera(&h) };
    // Seen from near the front, its name is across the middle of the gable's wall while the pointer is over the house: pixels
    // round there change.
    let middle = crate::view_house::zone_points(&near_front, rect, [0, -1, 0])[0];
    let band: Vec<Pos2> = (-12..=12).flat_map(|dx| (-12..=12).map(move |dy| middle + vec2(dx as f32, dy as f32))).collect();
    let (plain, named) = (named_ink(near_front, rect, None, 0.0, &band), named_ink(near_front, rect, None, 1.0, &band));
    assert!(plain.iter().zip(&named).filter(|(a, b)| a != b).count() > 4, "FRONT is lettered there");
    // Looking straight at the front, as a click on it leaves the camera, the name stays without the pointer.
    let front = Camera { azimuth: -90.0, elevation: 0.0, ..camera(&h) };
    let middle = crate::view_house::zone_points(&front, rect, [0, -1, 0])[0];
    let band: Vec<Pos2> = (-12..=12).flat_map(|dx| (-12..=12).map(move |dy| middle + vec2(dx as f32, dy as f32))).collect();
    assert_eq!(named_ink(front, rect, None, 0.0, &band), named_ink(front, rect, None, 1.0, &band), "FRONT stays");
    let top = Camera { azimuth: 30.0, elevation: 89.0, ..camera(&h) };
    let middle = crate::view_house::zone_points(&top, rect, [0, 0, 1])[0];
    let band: Vec<Pos2> = (-12..=12).flat_map(|dx| (-12..=12).map(move |dy| middle + vec2(dx as f32, dy as f32))).collect();
    assert_eq!(named_ink(top, rect, None, 0.0, &band), named_ink(top, rect, None, 1.0, &band), "TOP stays, from any azimuth");
}

#[test]
fn the_view_house_s_edges_and_corners_look_from_between_its_sides() {
    let (mut h, _) = with_house();
    let home = crate::view_house::home_rect(house(&h)).center();
    // From the default view the roof, the front and the right show: the edges between them, and the corner of the three.
    for (zone, azimuth, elevation) in
        [([1, -1, 0], -45.0, 0.0), ([0, -1, 1], -90.0, 45.0), ([1, 0, 1], 0.0, 45.0), ([1, -1, 1], -45.0, 35.264_389_682_754_654)]
    {
        click_at(&mut h, home);
        let shown = crate::view_house::zone_points(&camera(&h), house(&h), zone);
        // An edge shows on the two sides it joins, a corner on three: a click on any of its parts is the same zone's.
        assert_eq!(shown.len(), zone.iter().filter(|c| **c != 0).count(), "{zone:?}");
        for at in shown {
            click_at(&mut h, home);
            assert_eq!(crate::view_house::zone_at(&camera(&h), house(&h), at), Some(zone));
            click_at(&mut h, at);
            let now = camera(&h);
            assert!((now.azimuth - azimuth).abs() < 1e-9 && (now.elevation - elevation).abs() < 1e-9, "{zone:?}: {now:?}");
            assert_eq!(h.state().active_family().unwrap().selected_form(), None, "the house's clicks select nothing");
        }
    }
    // Seen from the front, its rim is the edges and the corners round it: its right strip the edge it shares with the right,
    // its gable the top edge, its foot the bottom edge.
    for (zone, azimuth, elevation) in [([1, -1, 0], -45.0, 0.0), ([0, -1, 1], -90.0, 45.0), ([0, -1, -1], -90.0, -45.0)] {
        click_at(&mut h, home);
        let front = crate::view_house::zone_points(&camera(&h), house(&h), [0, -1, 0]);
        click_at(&mut h, front[0]);
        let shown = crate::view_house::zone_points(&camera(&h), house(&h), zone);
        assert!(!shown.is_empty(), "{zone:?} shows from the front");
        click_at(&mut h, shown[0]);
        let now = camera(&h);
        assert!((now.azimuth - azimuth).abs() < 1e-9 && (now.elevation - elevation).abs() < 1e-9, "{zone:?}: {now:?}");
    }
}

#[test]
fn the_view_house_lights_the_zone_under_the_pointer_on_every_side_that_shows_it() {
    let (h, _) = opened();
    let cam = Camera { azimuth: bimcraft_core::view3d::AZIMUTH, elevation: bimcraft_core::view3d::ELEVATION, ..camera(&h) };
    let rect = egui::Rect::from_min_size(egui::pos2(60.0, 20.0), vec2(crate::view_house::SIZE, crate::view_house::SIZE));
    let edge = crate::view_house::zone_points(&cam, rect, [1, -1, 0]);
    let corner = crate::view_house::zone_points(&cam, rect, [1, -1, 1]);
    let face = crate::view_house::zone_points(&cam, rect, [0, 0, 1]);
    assert_eq!((edge.len(), corner.len(), face.len()), (2, 3, 1));
    let probes: Vec<Pos2> = edge.iter().chain(&corner).chain(&face).copied().collect();
    // The pointer off the house: nothing lit.
    let plain = house_ink(cam, rect, None, &probes);
    // Over the edge's strip on one side, its strip on the side beside lights too; the corner and the roof's middle don't.
    let lit = house_ink(cam, rect, Some(edge[0]), &probes);
    assert_ne!(lit[0], plain[0], "the strip under the pointer");
    assert_ne!(lit[1], plain[1], "and the same edge's strip on the side beside");
    assert_eq!(lit[2..], plain[2..], "the corner and the roof stay as they were");
    // Over the corner, its three squares; over the roof's middle, that alone.
    let lit = house_ink(cam, rect, Some(corner[1]), &probes);
    assert!(lit[2..5].iter().zip(&plain[2..5]).all(|(a, b)| a != b), "the corner's three squares");
    assert_eq!((&lit[..2], lit[5]), (&plain[..2], plain[5]));
    let lit = house_ink(cam, rect, Some(face[0]), &probes);
    assert_ne!(lit[5], plain[5], "the roof's middle");
    assert_eq!(lit[..5], plain[..5]);
}

/// The family editor's window with its {3D}, the pointer over the view house: saved where `BIMCRAFT_VIEW_HOUSE_DUMP` says (only
/// then), in the light look and the dark.
#[test]
fn family_view_house_window_screenshots() {
    let Ok(folder) = std::env::var("BIMCRAFT_VIEW_HOUSE_DUMP") else { return };
    let folder = std::path::Path::new(&folder);
    std::fs::create_dir_all(folder).unwrap();
    for dark in [false, true] {
        let mut s = Session::new();
        s.script(&format!("{BOX}\n{}", super::preview_visibility::CABINET)).unwrap();
        let mut h = Harness::builder()
            .with_accessibility_check(false)
            .allow_missing_glyphs()
            .with_size([1600.0, 900.0])
            .with_max_steps(32)
            .build_ui_state(|ui, app: &mut BimApp| app.show(ui), BimApp::new(s));
        h.run();
        h.state_mut().edit_family("Cabinet");
        h.state_mut().gizmos.family = crate::view_house::Gizmo::House;
        h.run();
        h.ctx.set_theme(if dark { egui::ThemePreference::Dark } else { egui::ThemePreference::Light });
        h.run();
        h.run();
        let middle = crate::view_house::zone_points(&camera(&h), house(&h), [0, -1, 0])[0];
        h.hover_at(middle);
        h.run();
        h.run();
        let look = if dark { "dark" } else { "light" };
        h.render().unwrap().save(folder.join(format!("family-{look}.png"))).unwrap();
    }
}

/// The view house turned all the way round at seven heights, every 15 degrees, on one sheet with the names shown: saved
/// where `BIMCRAFT_VIEW_HOUSE_DUMP` says (only then), to see it whole as it spins.
#[test]
fn view_house_turntable_screenshot() {
    let Ok(dir) = std::env::var("BIMCRAFT_VIEW_HOUSE_DUMP") else { return };
    std::fs::create_dir_all(&dir).unwrap();
    let (h, _) = opened();
    let base = camera(&h);
    let elevations = [-60.0, -30.0, -8.0, 0.0, 8.0, 30.0, 60.0];
    let (cell, ppp) = (120u32, 2.0f32);
    let px = (cell as f32 * ppp) as u32;
    let mut sheet = image::RgbaImage::from_pixel(px * 24, px * elevations.len() as u32, image::Rgba([255, 255, 255, 255]));
    for (row, elevation) in elevations.iter().enumerate() {
        for col in 0..24 {
            let cam = Camera { azimuth: -180.0 + 15.0 * col as f64, elevation: *elevation, ..base };
            let rect = egui::Rect::from_min_size(egui::pos2(10.0, 10.0), vec2(crate::view_house::SIZE, crate::view_house::SIZE));
            let colours = crate::view_house::Colours::default();
            let mut one = Harness::builder()
                .with_accessibility_check(false)
                .allow_missing_glyphs()
                .with_size([cell as f32, cell as f32])
                .with_pixels_per_point(ppp)
                .build_ui(move |ui| {
                    ui.painter().rect_filled(ui.max_rect().expand(8.0), 0.0, egui::Color32::WHITE);
                    crate::view_house::draw(ui.painter(), &cam, rect, None, 1.0, &colours);
                });
            one.run();
            let img = one.render().unwrap();
            image::imageops::overlay(&mut sheet, &img, i64::from(px * col), i64::from(px * row as u32));
        }
    }
    sheet.save(std::path::Path::new(&dir).join("turntable.png")).unwrap();
}
