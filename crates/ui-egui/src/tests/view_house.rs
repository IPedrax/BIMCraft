//! The view house in the project's 3D view, Revit's ViewCube as a little house (`view_house.rs`): it stands left of the
//! navigation bar with the triad left of it; a click on a side, an edge or a corner looks from there, Home goes home, a drag
//! orbits, and none of them reach the model behind; its right-click menu orients the view to a section (cutting it with a
//! section box), turns perspective on, and opens House Colors, which Settings keeps. Both profiles, as the triad's tests.

use super::*;
use crate::orbit::Orbit;
use crate::view_house::{self, Gizmo, Zone};
use bimcraft_core::model::{Element, Oblique, ViewCamera};
use bimcraft_core::view3d::{AZIMUTH, Camera, ELEVATION};

const SECTION: &str = r#"section {"start": [-1000, 3000], "end": [9000, 3000], "depth": 2000, "name": "Cut Across"}"#;

/// The 3D view open, in the profile (Rev's if `rev`), on `script`.
fn three_d(rev: bool, script: &str) -> Harness<'static, BimApp> {
    let mut h = if rev { app(script) } else { bimcraft(script) };
    h.state_mut().open_sheet(Sheet::View3D);
    h.run();
    h
}

fn camera(h: &Harness<BimApp>) -> Camera {
    h.state().orbit.camera.expect("the 3D view has shown")
}

fn looking(h: &Harness<BimApp>) -> (f64, f64) {
    let c = camera(h);
    (c.azimuth, c.elevation)
}

/// Where the house stands in the 3D view.
fn house(h: &Harness<BimApp>) -> egui::Rect {
    let view = h.state().orbit.rect;
    Orbit::house_rect(view, h.state().nav_corner(view)).expect("the view house shows")
}

/// The house's colours and the gizmos kept by Settings, read back from `file` as the next start does.
fn kept(file: &std::path::Path) -> Harness<'static, BimApp> {
    let mut again = app("");
    again.state_mut().use_settings(file.to_path_buf());
    again
}

/// Where `zone` shows on the house now: on each side that shows it.
fn zone(h: &Harness<BimApp>, zone: Zone) -> Vec<Pos2> {
    view_house::zone_points(&camera(h), house(h), zone)
}

fn near(a: (f64, f64), b: (f64, f64)) -> bool {
    (a.0 - b.0).abs() < 1e-9 && (a.1 - b.1).abs() < 1e-9
}

#[test]
fn the_house_stands_left_of_the_navigation_bar_in_both_profiles_and_the_triad_only_in_its_place() {
    for rev in [true, false] {
        let mut h = three_d(rev, BOX);
        let view = h.state().orbit.rect;
        let (house, nav) = (house(&h), h.state().nav_corner(view));
        assert!(view.contains_rect(house), "rev {rev}: {house:?} in {view:?}");
        assert!(house.right() < nav.x && (house.top() - nav.y).abs() < 1.0, "rev {rev}: beside the navigation bar");
        assert_eq!(h.state().triad_at(bimcraft_core::triad::End::PlusZ), None, "rev {rev}: the house alone, no triad");
        // From Revit's default view the roof, the front with its door and the right side with its window are seen.
        let sides: Vec<&str> = view_house::sides_seen(&camera(&h), house).into_iter().map(|s| s.1).collect();
        assert_eq!(sides, ["TOP", "FRONT", "RIGHT"], "rev {rev}");
        // The menu's Navigation Triad: the triad where the house stood, and the house gone; its own menu brings the house back.
        house_menu(&mut h, &["Navigation Triad"]);
        assert_eq!(h.state().gizmos.project, Gizmo::Triad, "rev {rev}");
        let top = h.state().triad_at(bimcraft_core::triad::End::PlusZ).expect("the triad shows");
        assert!(house.contains(top), "rev {rev}: where the house was");
        let empty = h.state().triad_empty().expect("a place with no end");
        right_click_at(&mut h, empty);
        h.get_all_by_label("View House").last().expect("the triad's menu offers the house").click();
        h.run();
        assert_eq!(h.state().gizmos.project, Gizmo::House, "rev {rev}");
        assert_eq!(h.state().triad_at(bimcraft_core::triad::End::PlusZ), None, "rev {rev}: never both");
    }
}

#[test]
fn a_click_on_a_side_looks_from_it_and_home_goes_back_selecting_nothing() {
    for rev in [true, false] {
        let mut h = three_d(rev, BOX);
        let front = zone(&h, [0, -1, 0]);
        assert_eq!(front.len(), 1, "rev {rev}: the front's middle shows once");
        click_at(&mut h, front[0]);
        assert!(near(looking(&h), (-90.0, 0.0)), "rev {rev}: seen from the front: {:?}", looking(&h));
        assert!(h.state().selection.is_empty(), "rev {rev}: the house's click selects nothing behind it");
        let home = view_house::home_rect(house(&h)).center();
        click_at(&mut h, home);
        assert!(near(looking(&h), (AZIMUTH, ELEVATION)), "rev {rev}: home again: {:?}", looking(&h));
    }
}

#[test]
fn an_edge_and_a_corner_look_from_between_their_sides_and_the_view_fits_after() {
    let mut h = three_d(true, BOX);
    for (zone_, look) in [([1, -1, 0], (-45.0, 0.0)), ([0, -1, 1], (-90.0, 45.0)), ([1, -1, 1], (-45.0, 35.264_389_682_754_654))] {
        let home = view_house::home_rect(house(&h)).center();
        click_at(&mut h, home);
        let shown = zone(&h, zone_);
        assert_eq!(shown.len(), zone_.iter().filter(|c| **c != 0).count(), "{zone_:?} on each of its sides");
        click_at(&mut h, shown[0]);
        assert!(near(looking(&h), look), "{zone_:?}: {:?}", looking(&h));
        assert!(h.state().orbit.glide.is_none(), "the turn has arrived");
    }
    // The model fits the view once there: every corner of the box is on screen.
    let (cam, rect) = (camera(&h), h.state().orbit.rect);
    for p in [[0.0, 0.0, 0.0], [8000.0, 0.0, 0.0], [8000.0, 6000.0, 0.0], [0.0, 6000.0, 0.0]] {
        let (x, y, _) = cam.project(p);
        let at = rect.min + vec2(x as f32 / h.state().orbit.ppp, y as f32 / h.state().orbit.ppp);
        assert!(rect.contains(at), "{p:?} at {at:?} in {rect:?}");
    }
}

#[test]
fn a_drag_on_the_house_orbits_the_view_and_selects_nothing() {
    let mut h = three_d(true, BOX);
    let before = camera(&h);
    let from = zone(&h, [1, 0, 0])[0];
    let to = from + vec2(40.0, 15.0);
    h.hover_at(from);
    h.run();
    h.event(Event::PointerButton { pos: from, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE });
    h.run();
    for k in 1..=4 {
        h.hover_at(from + (to - from) * (k as f32 / 4.0));
        h.run();
    }
    assert!(h.state().orbit.house.dragging, "the house holds the drag");
    h.event(Event::PointerButton { pos: to, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE });
    h.run();
    let after = camera(&h);
    assert!((after.azimuth - before.azimuth).abs() > 10.0 && after.elevation != before.elevation, "{after:?} from {before:?}");
    assert!(h.state().selection.is_empty(), "nothing selected");
}

#[test]
fn the_pointer_over_the_house_names_its_sides() {
    let mut h = three_d(true, BOX);
    let off = house(&h).left_bottom() + vec2(-60.0, 60.0);
    h.hover_at(off);
    h.run();
    assert_eq!(h.state().orbit.house_names(&h.ctx), 0.0, "no names with the pointer elsewhere");
    let on = zone(&h, [0, -1, 0])[0];
    h.hover_at(on);
    h.run();
    assert_eq!(h.state().orbit.house_names(&h.ctx), 1.0, "named while the pointer is over it");
}

/// The house's right-click menu, on whichever side shows, then `path`'s items in turn (a submenu's with its arrow).
fn house_menu(h: &mut Harness<BimApp>, path: &[&str]) {
    let sides: [Zone; 6] = [[0, 0, 1], [0, -1, 0], [1, 0, 0], [-1, 0, 0], [0, 1, 0], [0, 0, -1]];
    let at = sides.iter().find_map(|z| zone(h, *z).first().copied()).expect("a side shows");
    right_click_at(h, at);
    // The menu's own item, which is laid out last where the window has another of the label (the browser's view, the
    // navigation bar's Zoom to Fit).
    for item in path {
        // egui 0.38 paints a submenu's arrow; its accessible label is the name alone.
        let item = item.strip_suffix(" ⏵").unwrap_or(item);
        h.get_all_by_label(item).last().expect("the menu's item").click();
        h.run();
    }
}

#[test]
fn orient_to_view_looks_along_a_section_and_cuts_the_view_to_it() {
    for rev in [true, false] {
        let mut h = three_d(rev, &format!("{BOX}\n{SECTION}"));
        house_menu(&mut h, &["Orient to View ⏵", "Sections ⏵", "Cut Across"]);
        // Its line runs west to east, so it looks north: the camera stands south.
        assert!(near(looking(&h), (-90.0, 0.0)), "rev {rev}: {:?}", looking(&h));
        let m = &h.state().session.model;
        let (min, max) = m.default_3d().and_then(|v| m.section_box(v)).expect("the section box is on");
        assert_eq!((min[1], max[1]), (3000.0, 5000.0), "rev {rev}: from its line to its far clip");
        assert_eq!((min[0], max[0]), (-1000.0, 9000.0), "rev {rev}: as far as its line runs");
    }
}

#[test]
fn the_menu_goes_home_fits_and_turns_perspective_on_and_off() {
    let mut h = three_d(true, BOX);
    let front = zone(&h, [0, -1, 0])[0];
    click_at(&mut h, front);
    house_menu(&mut h, &["Go Home"]);
    assert!(near(looking(&h), (AZIMUTH, ELEVATION)), "{:?}", looking(&h));
    let perspective = |h: &Harness<BimApp>| {
        let m = &h.state().session.model;
        m.default_3d().and_then(|v| match m.elements.get(v) {
            Some(Element::View3D(v)) => v.perspective.map(|p| p.on),
            _ => None,
        })
    };
    house_menu(&mut h, &["Perspective"]);
    assert_eq!(perspective(&h), Some(true));
    house_menu(&mut h, &["Parallel"]);
    assert_eq!(perspective(&h), Some(false));
    // Zoom to Fit, after the wheel zoomed in.
    let fitted = camera(&h).scale;
    h.state_mut().orbit.camera = Some(Camera { scale: fitted * 3.0, ..camera(&h) });
    house_menu(&mut h, &["Zoom to Fit"]);
    assert!((camera(&h).scale - fitted).abs() < fitted * 0.05, "fitted again: {} against {fitted}", camera(&h).scale);
}

#[test]
fn view_house_menu_axonometric_presets_call_commands() {
    let mut h = three_d(true, BOX);
    let view = |h: &Harness<BimApp>| {
        let m = &h.state().session.model;
        m.default_3d().and_then(|id| match m.elements.get(id) {
            Some(Element::View3D(v)) => Some((v.oblique, v.perspective.map(|p| p.on), v.azimuth, v.elevation)),
            _ => None,
        })
    };
    house_menu(&mut h, &["Axonometric ⏵", "Military"]);
    h.run();
    h.run();
    let state = view(&h).expect("the default 3D view exists");
    assert_eq!((state.0, state.1), (Some(Oblique::Military), Some(false)), "{state:?}");
    assert!(!h.state().status.error);
    let cam = camera(&h);
    assert!(cam.lens.is_none() && cam.oblique.map(|o| o.kind) == Some(Oblique::Military), "{cam:?}");
    let sides: Vec<&str> = view_house::sides_seen(&cam, house(&h)).into_iter().map(|s| s.1).collect();
    assert_eq!(sides, ["TOP", "FRONT", "RIGHT"], "the navigation house keeps an orthonormal 3D orientation in Military");

    house_menu(&mut h, &["Axonometric ⏵", "Isometric"]);
    h.run();
    h.run();
    let state = view(&h).unwrap();
    let isometric_elevation = 0.5f64.sqrt().atan().to_degrees();
    assert_eq!((state.0, state.1), (None, Some(false)), "{state:?}");
    assert!((state.2 + 45.0).abs() < 1e-6 && (state.3 - isometric_elevation).abs() < 1e-6, "{state:?}");
    assert!(!h.state().status.error);

    house_menu(&mut h, &["Axonometric ⏵", "Cavalier"]);
    h.run();
    h.run();
    assert_eq!(view(&h).unwrap().0, Some(Oblique::Cavalier));
    assert!(!h.state().status.error);
    let cavalier = camera(&h);
    let sides: Vec<&str> = view_house::sides_seen(&cavalier, house(&h)).into_iter().map(|s| s.1).collect();
    assert_eq!(sides, ["TOP", "FRONT", "RIGHT"], "the navigation house keeps an orthonormal 3D orientation in Cavalier");

    house_menu(&mut h, &["Axonometric ⏵", "Free Axonometric"]);
    h.run();
    h.run();
    assert_eq!((view(&h).unwrap().0, view(&h).unwrap().1), (None, Some(false)));
    assert!(!h.state().status.error);
}

#[test]
fn a_military_view_edits_its_oblique_angle_and_scale_in_properties() {
    let mut h = three_d(true, BOX);
    house_menu(&mut h, &["Axonometric ⏵", "Military"]);
    h.run();
    h.run();
    assert!(h.query_by_label("Oblique Angle").is_some() && h.query_by_label("Oblique Scale").is_some());
    assert!(h.query_by_label("Azimuth").is_none() && h.query_by_label("Elevation").is_none(), "angles do not turn an oblique view");
    type_into(&mut h, "Oblique Angle", "30");
    h.key_press(Key::Enter);
    h.run();
    type_into(&mut h, "Oblique Scale", "0.5");
    h.key_press(Key::Enter);
    h.run();
    h.run();
    let id = h.state().active_3d().expect("the default 3D view");
    match h.state().session.model.elements.get(id) {
        Some(Element::View3D(v)) => assert_eq!((v.oblique_angle(), v.oblique_scale()), (30.0, 0.5)),
        other => panic!("not a 3D view: {other:?}"),
    }
    let cam = camera(&h);
    let oblique = cam.oblique.expect("the camera draws the oblique projection");
    assert_eq!((oblique.kind, oblique.angle, oblique.scale), (Oblique::Military, 30.0, 0.5), "{cam:?}");
    let sides: Vec<&str> = view_house::sides_seen(&cam, house(&h)).into_iter().map(|s| s.1).collect();
    assert_eq!(sides, ["TOP", "FRONT", "RIGHT"]);
}

#[test]
fn a_viewport_shows_oblique_controls_instead_of_azimuth_and_elevation() {
    let mut h =
        app(&format!("{BOX}\nsheet {{\"name\": \"Plans\"}}\nplace {{\"sheet\": \"A101\", \"view\": \"{{3D}}\", \"at\": [100, 100]}}"));
    let id = h.state_mut().run("axonometric", json!({"view": "{3D}", "kind": "cavalier"})).unwrap()["view"].as_u64().unwrap();
    let sheet = ids(&h, "sheet")[0];
    let viewport = ids(&h, "viewport")[0];
    h.state_mut().open_sheet(Sheet::Paper(sheet));
    h.run();
    h.state_mut().selection = vec![viewport];
    h.run();
    assert!(h.query_by_label("Oblique Angle").is_some() && h.query_by_label("Oblique Scale").is_some());
    assert!(h.query_by_label("Azimuth").is_none() && h.query_by_label("Elevation").is_none(), "an oblique view has its own controls");
    type_into(&mut h, "Oblique Angle", "30");
    h.key_press(Key::Enter);
    h.run();
    type_into(&mut h, "Oblique Scale", "0.5");
    h.key_press(Key::Enter);
    h.run();
    match h.state().session.model.elements.get(id) {
        Some(Element::View3D(v)) => assert_eq!((v.oblique_angle(), v.oblique_scale()), (30.0, 0.5)),
        other => panic!("not a 3D view: {other:?}"),
    }
}

#[test]
fn parallel_perspective_toggle_keeps_camera_direction() {
    let mut h = three_d(true, BOX);
    let eye = [-6000.0, -9000.0, 6000.0];
    let target = [4000.0, 3000.0, 1500.0];
    h.state_mut().run("camera", json!({"view": "{3D}", "eye": eye, "target": target}));
    h.run();
    h.run();
    let (back_before, ..) = camera(&h).axes();
    let stored = |h: &Harness<BimApp>| {
        let m = &h.state().session.model;
        match m.default_3d().and_then(|id| m.elements.get(id)) {
            Some(Element::View3D(v)) => (v.perspective.map(|p| p.on), v.camera),
            _ => panic!("the default 3D view"),
        }
    };
    assert_eq!(stored(&h).0, Some(true));

    house_menu(&mut h, &["Parallel"]);
    h.run();
    h.run();
    assert_eq!(stored(&h).0, Some(false));
    assert_eq!(stored(&h).1, Some(ViewCamera { eye, target }));
    let parallel = camera(&h);
    assert!(parallel.lens.is_none(), "{parallel:?}");
    let (back_parallel, ..) = parallel.axes();
    assert!((0..3).all(|i| (back_parallel[i] - back_before[i]).abs() < 1e-3), "{back_parallel:?} against {back_before:?}");
    assert!((0..3).all(|i| (parallel.target[i] - target[i]).abs() < 0.1), "{:?} against {target:?}", parallel.target);

    house_menu(&mut h, &["Perspective"]);
    h.run();
    h.run();
    assert_eq!(stored(&h).0, Some(true));
    assert_eq!(stored(&h).1, Some(ViewCamera { eye, target }));
    let perspective = camera(&h);
    assert_eq!(perspective.lens, Some(bimcraft_core::view3d::LENS));
    let (back_perspective, ..) = perspective.axes();
    assert!((0..3).all(|i| (back_perspective[i] - back_before[i]).abs() < 1e-6), "{back_perspective:?} against {back_before:?}");
}

#[test]
fn a_camera_view_keeps_its_place_through_axonometric_and_back_to_perspective() {
    let mut h = three_d(true, BOX);
    let eye = [-1000.0, 3000.0, 1600.0];
    let target = [4000.0, 3000.0, 1200.0];
    let id = h.state_mut().run("camera", json!({"view": "{3D}", "eye": eye, "target": target})).unwrap()["id"].as_u64().unwrap();
    h.run();
    h.run();
    let stored = |h: &Harness<BimApp>| match h.state().session.model.elements.get(id) {
        Some(Element::View3D(v)) => v.camera,
        _ => None,
    };
    assert_eq!(stored(&h), Some(ViewCamera { eye, target }));

    house_menu(&mut h, &["Axonometric ⏵", "Military"]);
    h.run();
    h.run();
    assert_eq!(stored(&h), Some(ViewCamera { eye, target }), "the camera survives the axonometric preset");
    let cam = camera(&h);
    assert!(cam.lens.is_none() && cam.oblique.map(|o| o.kind) == Some(Oblique::Military), "{cam:?}");
    // Its mark is still on the plan, at the same eye, and picks the view.
    topmost(&mut h, "Level 1");
    h.run();
    click(&mut h, P2(eye[0], eye[1]));
    assert_eq!(h.state().selection, vec![id], "the camera mark stays on the plan through axonometric");
    // Back in perspective, the camera is where it was.
    h.state_mut().open_sheet(Sheet::View3D);
    h.run();
    h.run();
    house_menu(&mut h, &["Perspective"]);
    h.run();
    h.run();
    assert_eq!(stored(&h), Some(ViewCamera { eye, target }));
    let perspective = camera(&h);
    assert_eq!(perspective.lens, Some(bimcraft_core::view3d::LENS));
    assert!(perspective.eye().unwrap().iter().zip(eye).all(|(a, b)| (a - b).abs() < 1e-2), "{:?}", perspective.eye());
    assert!(perspective.target.iter().zip(target).all(|(a, b)| (a - b).abs() < 1e-2), "{:?}", perspective.target);
}

#[test]
fn house_colors_are_the_users_and_settings_keep_them() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("settings.json");
    let mut h = three_d(true, BOX);
    h.state_mut().use_settings(file.clone());
    house_menu(&mut h, &["House Colors…"]);
    assert!(h.state().house_colours_open, "House Colors opens");
    h.state_mut().house_colours.roof = [180, 40, 30];
    press(&mut h, "Close");
    assert!(!h.state().house_colours_open);
    let again = kept(&file);
    assert_eq!(again.state().house_colours.roof, [180, 40, 30], "kept for the next start");
    assert_eq!(again.state().house_colours.walls, view_house::Colours::default().walls);
}

#[test]
fn the_gizmo_picked_is_kept_for_the_next_start_and_each_default_is_its_environment_s() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("settings.json");
    let fresh = kept(&file);
    assert_eq!(fresh.state().gizmos, view_house::Gizmos { project: Gizmo::House, family: Gizmo::Triad }, "the defaults");
    let mut h = three_d(true, BOX);
    h.state_mut().use_settings(file.clone());
    house_menu(&mut h, &["Navigation Triad"]);
    assert_eq!(kept(&file).state().gizmos.project, Gizmo::Triad, "kept");
    // A stray value reads as the default, the other kept.
    std::fs::write(&file, r#"{"view_gizmo": {"project": "cube", "family": "house"}}"#).unwrap();
    assert_eq!(kept(&file).state().gizmos, view_house::Gizmos { project: Gizmo::House, family: Gizmo::House });
}

/// The window with the sample house's 3D view, the pointer over the view house (its names, an edge lit) and its menu open,
/// in the three looks and both profiles: saved where `BIMCRAFT_VIEW_HOUSE_DUMP` says (only then).
#[test]
fn view_house_window_screenshots() {
    let Ok(folder) = std::env::var("BIMCRAFT_VIEW_HOUSE_DUMP") else { return };
    let folder = std::path::Path::new(&folder);
    std::fs::create_dir_all(folder).unwrap();
    for rev in [true, false] {
        for (look, dark, light_canvas) in [("light", false, false), ("dark", true, false), ("dark-light-canvas", true, true)] {
            let mut h = if rev { app("") } else { bimcraft("") };
            h.set_size(vec2(1500., 950.));
            h.state_mut().show_start_page();
            h.run();
            press(&mut h, "Sample Project");
            h.ctx.set_theme(if dark { egui::ThemePreference::Dark } else { egui::ThemePreference::Light });
            h.state_mut().light_canvas = light_canvas;
            h.state_mut().open_sheet(Sheet::View3D);
            h.run();
            h.run();
            let profile = if rev { "rev" } else { "bimcraft" };
            let edge = zone(&h, [1, -1, 0])[0];
            h.hover_at(edge);
            h.run();
            h.render().unwrap().save(folder.join(format!("{profile}-{look}-hover.png"))).unwrap();
            let roof = zone(&h, [0, 0, 1])[0];
            right_click_at(&mut h, roof);
            h.get_all_by_label("Orient to View ⏵").last().unwrap().click();
            h.run();
            h.render().unwrap().save(folder.join(format!("{profile}-{look}-menu.png"))).unwrap();
        }
    }
}
