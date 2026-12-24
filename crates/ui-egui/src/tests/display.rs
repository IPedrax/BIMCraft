//! Graphic Display Options (GD): the 3D view's edges, silhouettes and ambient shadows, set in the dialog that GD and the view
//! control bar's Visual Style menu open, alike in both looks of the window.

use super::*;
use bimcraft_core::graphics::Look;
use bimcraft_core::view3d::DisplayOptions;

fn options(h: &Harness<BimApp>) -> DisplayOptions {
    Look::of_3d(&h.state().session.model).display()
}

fn open(h: &Harness<BimApp>) -> bool {
    h.state().display_dialog.is_some()
}

/// The dialog's own button `label`: of those so named (Properties has an Apply too), the one under its title nearest across.
fn button_of_dialog(h: &mut Harness<BimApp>, label: &str) {
    let heading = h.get_by_label("Graphic Display Options").rect();
    let title = heading.center();
    let off = |r: egui::Rect| (r.center().x - title.x).abs();
    // Not left of the heading: the Properties palette beside the dialog has an Apply of its own, and the heading stands at the
    // dialog's left, not over its middle.
    let inside = |r: &egui::Rect| r.top() > title.y && r.left() >= heading.left();
    let at = h.get_all_by_label(label).map(|n| n.rect()).filter(inside).min_by(|a, b| off(*a).total_cmp(&off(*b)));
    click_at(h, at.map(|r| r.center()).unwrap_or(title));
}

#[test]
fn graphic_display_options_open_by_gd_and_from_the_visual_style_menu_in_both_looks_and_set_the_3d_views() {
    for rev in [false, true] {
        let mut h = if rev { app(BOX) } else { bimcraft(BOX) };
        // A plan has none to set, and says so.
        shortcut(&mut h, "GD");
        assert!(!open(&h) && h.state().status.error, "rev {rev}");
        shortcut(&mut h, "3D");
        assert_eq!(h.state().sheet, Sheet::View3D);
        assert_eq!(options(&h), DisplayOptions::default());
        // GD: edges off, a 3 px silhouette, ambient shadows; Apply sets them and leaves the dialog open.
        shortcut(&mut h, "GD");
        assert!(open(&h), "rev {rev}");
        pick(&mut h, Role::CheckBox, "Show Edges");
        choose(&mut h, "Silhouettes", "3 px");
        pick(&mut h, Role::CheckBox, "Show Ambient Shadows");
        button_of_dialog(&mut h, "Apply");
        let set = DisplayOptions { edges: false, silhouette: 3, ambient_shadows: true, eye_dome: true, ..Default::default() };
        assert_eq!(options(&h), set, "rev {rev}");
        assert!(open(&h));
        assert_eq!(h.state().session.history().last(), Some(&"Graphic Display Options"));
        // Cancel takes back only what was changed since.
        pick(&mut h, Role::CheckBox, "Show Ambient Shadows");
        button_of_dialog(&mut h, "Cancel");
        assert!(!open(&h));
        assert_eq!(options(&h), set);
        // From the Visual Style menu, it shows what the view has; OK sets and closes.
        pick(&mut h, Role::Button, "Visual Style");
        press(&mut h, "Graphic Display Options...");
        assert!(open(&h), "rev {rev}");
        assert_eq!(h.state().display_dialog.as_ref().map(|d| d.options), Some(set));
        pick(&mut h, Role::CheckBox, "Show Edges");
        choose(&mut h, "Silhouettes", "<None>");
        button_of_dialog(&mut h, "OK");
        assert!(!open(&h));
        assert_eq!(
            options(&h),
            DisplayOptions { edges: true, silhouette: 0, ambient_shadows: true, eye_dome: true, ..Default::default() },
            "rev {rev}"
        );
        // OK with nothing changed is no step to undo.
        let steps = h.state().session.history().len();
        shortcut(&mut h, "GD");
        button_of_dialog(&mut h, "OK");
        assert!(!open(&h));
        assert_eq!(h.state().session.history().len(), steps);
    }
}

#[test]
fn hidden_line_draws_its_edges_whatever_the_view_says_so_show_edges_is_greyed_out() {
    for rev in [false, true] {
        let mut h = if rev { app(BOX) } else { bimcraft(BOX) };
        shortcut(&mut h, "3D");
        shortcut(&mut h, "HL");
        shortcut(&mut h, "GD");
        let edges = h.get_by_role_and_label(Role::CheckBox, "Show Edges");
        assert!(egui_kittest::kittest::NodeT::accesskit_node(&edges).is_disabled(), "rev {rev}");
        button_of_dialog(&mut h, "Cancel");
        assert!(!open(&h));
    }
}

/// The light the 3D view has in the model.
fn light(h: &Harness<BimApp>) -> bimcraft_core::view3d::light::Light {
    options(h).light
}

#[test]
fn a_fixed_light_begins_where_the_viewers_stands_and_is_set_by_apply() {
    use bimcraft_core::view3d::light::Light;
    for rev in [false, true] {
        let mut h = if rev { app(BOX) } else { bimcraft(BOX) };
        shortcut(&mut h, "3D");
        shortcut(&mut h, "GD");
        assert_eq!(light(&h), Light::Viewer);
        pick(&mut h, Role::RadioButton, "Fixed direction");
        button_of_dialog(&mut h, "Apply");
        // Where the viewer's light stood as the view looked: the picture stays, and stops turning.
        let cam = h.state().orbit.camera.unwrap();
        assert_eq!(light(&h), Light::fixed_from(&cam), "rev {rev}");
        assert!(open(&h));
        // Back to the viewer's by OK; opened again it shows what the view has.
        pick(&mut h, Role::RadioButton, "From the viewer");
        button_of_dialog(&mut h, "OK");
        assert_eq!(light(&h), Light::Viewer, "rev {rev}");
        h.state_mut().run("graphic_display_options", json!({"light": {"azimuth": 200, "altitude": 35}}));
        shortcut(&mut h, "GD");
        let from = h.get_by_role_and_label(Role::SpinButton, "From");
        assert_eq!(egui_kittest::kittest::NodeT::accesskit_node(&from).numeric_value(), Some(200.0), "rev {rev}");
        button_of_dialog(&mut h, "Cancel");
    }
}

#[test]
fn the_sun_is_greyed_with_the_way_to_location_until_the_project_has_a_place() {
    let mut h = app(BOX);
    shortcut(&mut h, "3D");
    shortcut(&mut h, "GD");
    let sun = h.get_by_role_and_label(Role::RadioButton, "Sun: date and time");
    assert!(egui_kittest::kittest::NodeT::accesskit_node(&sun).is_disabled());
    press(&mut h, "Location...");
    assert!(!open(&h) && h.state().coordinates_dialog.is_some(), "the Location window takes over");
}

#[test]
fn the_sun_lights_the_view_for_a_date_and_a_time_by_the_places_own_clock() {
    use bimcraft_core::view3d::light::{Light, Lit};
    let mut h = app(BOX);
    let name = h.state().session.model.coordinates.active.clone();
    // São Paulo: three hours behind UTC by its longitude.
    h.state_mut().run("location", json!({"name": name, "crs": "EPSG:32723", "latitude": -23.5505, "longitude": -46.6333}));
    shortcut(&mut h, "3D");
    shortcut(&mut h, "GD");
    pick(&mut h, Role::RadioButton, "Sun: date and time");
    press(&mut h, "21 December");
    press(&mut h, "15:00");
    h.run();
    // The clock is shown beside the time, begun from the place and never UTC.
    let clock = h.get_by_role_and_label(Role::SpinButton, "Clock");
    assert_eq!(egui_kittest::kittest::NodeT::accesskit_node(&clock).numeric_value(), Some(-3.0));
    assert!(h.query_by_label_contains("The sun stands").is_some(), "the row says where the sun is");
    button_of_dialog(&mut h, "Apply");
    let Light::Sun(at) = light(&h) else { panic!("lit by the sun: {:?}", light(&h)) };
    assert_eq!((at.seconds, at.utc_offset_minutes), (15 * 3600, Some(-180)));
    assert_eq!(json!(light(&h))["date"].as_str().map(|d| d[4..].to_string()), Some("-12-21".into()));
    assert!(matches!(Look::of_3d(&h.state().session.model).lit(), Lit::From(_)));
    // A date that isn't one is refused in the dialog, which stays; the view keeps its light.
    let was = light(&h);
    type_into(&mut h, "Date", "2026-02-30");
    assert!(h.query_by_label_contains("A date is typed as").is_some());
    button_of_dialog(&mut h, "OK");
    assert!(open(&h), "refused, the dialog stays");
    assert_eq!(light(&h), was);
}

#[test]
fn cast_shadows_ticked_under_the_viewers_light_stands_the_light_still_where_it_was_and_says_so() {
    use bimcraft_core::view3d::light::Light;
    for rev in [false, true] {
        let mut h = if rev { app(BOX) } else { bimcraft(BOX) };
        shortcut(&mut h, "3D");
        shortcut(&mut h, "GD");
        assert!(!options(&h).cast_shadows && light(&h) == Light::Viewer);
        pick(&mut h, Role::CheckBox, "Cast Shadows");
        // One click: the light is a fixed one where the viewer's stood, and the dialog says what it did.
        assert!(h.query_by_label("The light now stands still where the view's light was").is_some(), "rev {rev}");
        button_of_dialog(&mut h, "Apply");
        let cam = h.state().orbit.camera.unwrap();
        assert!(options(&h).cast_shadows, "rev {rev}");
        assert_eq!(light(&h), Light::fixed_from(&cam), "rev {rev}");
        assert!(Look::of_3d(&h.state().session.model).casts_shadows());
        // Back under the viewer's light with the tick left on, it says why nothing is cast.
        pick(&mut h, Role::RadioButton, "From the viewer");
        assert!(h.query_by_label("The viewer's light casts no shadows: choose a fixed direction or the sun").is_some());
        button_of_dialog(&mut h, "OK");
        assert!(options(&h).cast_shadows && !Look::of_3d(&h.state().session.model).casts_shadows());
        // Unticked, and gone by one undo.
        shortcut(&mut h, "GD");
        pick(&mut h, Role::CheckBox, "Cast Shadows");
        button_of_dialog(&mut h, "OK");
        assert!(!options(&h).cast_shadows, "rev {rev}");
        h.state_mut().run("undo", json!({}));
        assert!(options(&h).cast_shadows);
    }
}

#[test]
fn a_view_that_casts_shadows_stays_on_the_card_which_is_handed_the_map_the_worker_made() {
    // Needs a graphics card, as the card's own tests do.
    let Some(gpu) = crate::gpu::headless() else { return };
    let mut s = Session::new();
    s.script(BOX).unwrap();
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
    assert!(h.state().orbit.on_card);
    let settle = |h: &mut Harness<'_, BimApp>| h.run_steps(4);
    let mesh_now = |h: &Harness<'_, BimApp>| match &h.state().orbit.mesh {
        Some((_, Ok(mesh))) => Arc::clone(mesh),
        _ => panic!("no mesh on the card"),
    };
    h.state_mut().run("graphic_display_options", json!({"light": {"azimuth": 200, "altitude": 25}}));
    settle(&mut h);
    assert!(h.state().orbit.on_card && h.state().orbit.shadow.is_none());
    let mesh = mesh_now(&h);
    // Shadows ticked: still the card's picture, of the mesh it holds, with the scene's map.
    h.state_mut().run("graphic_display_options", json!({"cast_shadows": true}));
    settle(&mut h);
    assert!(h.state().orbit.on_card, "the card draws the shadows");
    let map = h.state().orbit.shadow.clone().expect("the worker's map");
    assert!(Arc::ptr_eq(&mesh, &mesh_now(&h)), "ticking Cast Shadows keeps the mesh");
    // Turning the view asks for no other map.
    let mut cam = h.state().orbit.camera.unwrap();
    cam.azimuth += 40.0;
    h.state_mut().orbit.camera = Some(cam);
    settle(&mut h);
    assert!(Arc::ptr_eq(&map, h.state().orbit.shadow.as_ref().unwrap()), "a turn of the camera keeps the map");
    // Another light: the mesh stays and the map is another.
    h.state_mut().run("graphic_display_options", json!({"light": {"azimuth": 20, "altitude": 40}}));
    settle(&mut h);
    assert!(!Arc::ptr_eq(&map, h.state().orbit.shadow.as_ref().unwrap()), "another light casts another map");
    // Unticked, the card is handed none.
    h.state_mut().run("graphic_display_options", json!({"cast_shadows": false}));
    settle(&mut h);
    assert!(h.state().orbit.on_card && h.state().orbit.shadow.is_none());
}
