use super::*;

const MODEL: &str = r#"
@a = wall {"points": [[0,0],[6000,0]]}
@b = wall {"points": [[6000,3000],[0,3000]]}
window {"wall": "@a.ids.0", "offset": 2000, "mark": "KEEP", "flip_facing": true}
"#;

#[test]
fn pick_new_host_is_a_contextual_action_and_one_undo() {
    let mut h = app(MODEL);
    let id = ids(&h, "window")[0];
    let before = field(&h, id, "host");
    h.state_mut().selection = vec![id];
    h.state_mut().tab = Tab::Modify;
    h.run();
    press(&mut h, "Pick New Host");
    click(&mut h, P2(3500.0, 3000.0));
    assert_ne!(field(&h, id, "host"), before, "{:?}", h.state().status);
    assert_eq!(field(&h, id, "mark"), json!("KEEP"));
    assert_eq!(field(&h, id, "flip_facing"), json!(true));
    h.state_mut().exec("undo", &json!({})).unwrap();
    assert_eq!(field(&h, id, "host"), before);
}

fn selected(profile: crate::style::Profile) -> (Harness<'static, BimApp>, Id) {
    let mut h = harness(MODEL, 0.25, profile);
    let id = ids(&h, "window")[0];
    h.state_mut().selection = vec![id];
    h.state_mut().tab = Tab::Modify;
    h.run();
    (h, id)
}

#[test]
fn pick_new_host_hover_cancel_and_invalid_click_leave_the_model_untouched() {
    for profile in [crate::style::Profile::Rev, crate::style::Profile::BimCraft] {
        let (mut h, _) = selected(profile);
        let before = Arc::clone(&h.state().session.model);
        let history = h.state().session.history().len();
        press(&mut h, "Pick New Host");
        hover(&mut h, P2(3500.0, 3000.0));
        assert!(Arc::ptr_eq(&before, &h.state().session.model));
        click(&mut h, P2(20.0, 3000.0));
        assert!(Arc::ptr_eq(&before, &h.state().session.model));
        assert!(h.state().status.error);
        key(&mut h, Key::Escape);
        assert_eq!(h.state().tool, Tool::Modify);
        assert!(Arc::ptr_eq(&before, &h.state().session.model));
        assert_eq!(h.state().session.history().len(), history);
    }
}

#[test]
fn pick_new_host_does_not_commit_a_preview_after_another_edit_or_view_change() {
    for change_view in [false, true] {
        let (mut h, id) = selected(crate::style::Profile::Rev);
        let host = field(&h, id, "host");
        press(&mut h, "Pick New Host");
        hover(&mut h, P2(3500.0, 3000.0));
        if change_view {
            h.state_mut().open_sheet(Sheet::View3D);
            h.run();
            assert_eq!(h.state().tool, Tool::Modify);
        } else {
            h.state_mut().exec("modify", &json!({"id": id, "mark": "NEW"})).unwrap();
            h.run();
            click(&mut h, P2(3500.0, 3000.0));
            assert_eq!(field(&h, id, "mark"), json!("NEW"));
        }
        assert_eq!(field(&h, id, "host"), host);
    }
}

#[test]
fn pick_new_host_is_disabled_outside_plans_or_for_pinned_openings() {
    let (mut h, id) = selected(crate::style::Profile::Rev);
    assert!(h.state().context_items().iter().flatten().any(|i| i.action == Action::PickNewHost && i.enabled));
    h.state_mut().exec("pin", &json!({"ids": [id]})).unwrap();
    assert!(h.state().context_items().iter().flatten().any(|i| i.action == Action::PickNewHost && !i.enabled));
    h.state_mut().exec("unpin", &json!({"ids": [id]})).unwrap();
    h.state_mut().open_sheet(Sheet::View3D);
    assert!(h.state().context_items().iter().flatten().any(|i| i.action == Action::PickNewHost && !i.enabled));
}

#[test]
fn pick_new_host_cancels_when_the_selection_changes() {
    let (mut h, _) = selected(crate::style::Profile::Rev);
    press(&mut h, "Pick New Host");
    let before = Arc::clone(&h.state().session.model);
    h.state_mut().selection = ids(&h, "wall");
    h.run();
    assert_eq!(h.state().tool, Tool::Modify);
    assert!(Arc::ptr_eq(&before, &h.state().session.model));
}

#[test]
fn pick_new_host_screenshots() {
    let Ok(folder) = std::env::var("BIMCRAFT_REHOST_DUMP") else { return };
    std::fs::create_dir_all(&folder).unwrap();
    for (profile, name) in [(crate::style::Profile::Rev, "rev"), (crate::style::Profile::BimCraft, "bimcraft")] {
        for (theme, light_canvas, look) in
            [(egui::Theme::Light, false, "light"), (egui::Theme::Dark, false, "dark"), (egui::Theme::Dark, true, "light-canvas")]
        {
            let (mut h, id) = selected(profile);
            h.set_size(vec2(1600.0, 1000.0));
            h.ctx.set_theme(theme);
            h.state_mut().theme_wanted =
                Some(if theme == egui::Theme::Dark { egui::ThemePreference::Dark } else { egui::ThemePreference::Light });
            h.state_mut().light_canvas = light_canvas;
            h.run();
            let save = |h: &mut Harness<BimApp>, stage: &str| {
                h.run();
                h.render().unwrap().save(std::path::Path::new(&folder).join(format!("{name}-{look}-{stage}.png"))).unwrap();
            };
            save(&mut h, "before");
            press(&mut h, "Pick New Host");
            hover(&mut h, P2(3500.0, 3000.0));
            save(&mut h, "preview");
            click(&mut h, P2(3500.0, 3000.0));
            assert_eq!(field(&h, id, "host"), json!(ids(&h, "wall")[1]));
            save(&mut h, "after");
        }
    }
}

#[test]
fn pick_new_host_preview_and_click_agree_with_a_moved_family_origin() {
    let (mut h, id) = selected(crate::style::Profile::Rev);
    h.state_mut()
        .exec(
            "family",
            &json!({"name": "Origin window", "category": "window", "types": {"A": {}},
        "parameters": [{"name": "Width", "value": 1200}, {"name": "Height", "value": 1500}],
        "forms": [{"profile": [[-600,-30],[600,-30],[600,30],[-600,30]], "from": 0, "to": 1500}]}),
        )
        .unwrap();
    h.state_mut().exec("modify", &json!({"id": id, "family": "Origin window", "type": "A"})).unwrap();
    h.state_mut()
        .exec(
            "family",
            &json!({"name": "Origin window", "ref_planes": [
        {"name": "Origin X", "start": [125,0,0], "end": [125,1000,0], "up": [0,0,1000], "defines_origin": true},
        {"name": "Origin Z", "start": [0,0,-100], "end": [1000,0,-100], "up": [0,1000,0], "defines_origin": true}]}),
        )
        .unwrap();
    h.run();
    press(&mut h, "Pick New Host");
    let before = Arc::clone(&h.state().session.model);
    key(&mut h, Key::Space);
    assert!(Arc::ptr_eq(&before, &h.state().session.model), "Space must not change the live opening during rehosting");
    let target = ids(&h, "wall")[1];
    let params = h.state().rehost_params(Some(target), P2(3500.0, 3000.0), 0.0).unwrap();
    assert_eq!(params["offset"], json!(2500.0));
    let preview = h.state().rehost_preview(&params).unwrap();
    let Element::Window(o) = preview.elements.get(id).unwrap() else { panic!("window") };
    assert_eq!(preview.opening_middle(o), (2375.0, 900.0));
    assert_eq!(o.sill, 800.0);
    assert!(o.flip_facing);
    hover(&mut h, P2(3500.0, 3000.0));
    assert!(Arc::ptr_eq(&before, &h.state().session.model));
    click(&mut h, P2(3500.0, 3000.0));
    let Element::Window(committed) = h.state().session.model.elements.get(id).unwrap() else { panic!("window") };
    // Pointer coordinates round through screen f32 pixels; all other fields must match exactly.
    assert!((committed.offset - o.offset).abs() < 0.001);
    let mut expected = o.clone();
    expected.offset = committed.offset;
    assert_eq!(committed, &expected);
    h.state_mut().exec("undo", &json!({})).unwrap();
    assert_eq!(h.state().session.model.elements.get(id), before.elements.get(id));
}

/// Two walls, a floor whose top is 300 up, a ceiling, an upright reference plane and a work plane-based light on the floor.
const LIT: &str = r#"
family {"name": "Light", "types": {"A": {}}, "options": {"work_plane_based": true, "always_vertical": false}, "forms": [{"profile": [[-300, -200], [300, -200], [300, 200], [-300, 200]], "to": 150}]}
@a = wall {"points": [[0,6000],[8000,6000]], "height": 3000}
@b = wall {"points": [[0,8000],[8000,8000]], "height": 3000}
@f = floor {"boundary": [[0, 0], [8000, 0], [8000, 5000], [0, 5000]], "offset": 300}
ceiling {"boundary": [[0, 0], [4000, 0], [4000, 5000], [0, 5000]]}
reference_plane {"name": "Side", "start": [-2000, -1000, 0], "end": [9000, -1000, 0]}
component {"family": "Light", "at": [2000, 2000], "host": {"face": {"element": "@f.id", "face": "top"}}}
"#;

/// The light selected in `LIT`, in the plan.
fn lit() -> (Harness<'static, BimApp>, Id) {
    let mut h = app(LIT);
    h.set_size(vec2(1600.0, 800.0));
    let id = ids(&h, "component")[0];
    h.state_mut().selection = vec![id];
    h.state_mut().tab = Tab::Modify;
    h.run();
    (h, id)
}

fn offered(h: &Harness<BimApp>) -> Option<bool> {
    h.state().context_items().iter().flatten().find(|i| i.action == Action::PickNewHost).map(|i| i.enabled)
}

/// Its insertion point in the model.
fn insertion(h: &Harness<BimApp>, id: Id) -> [f64; 3] {
    let m = &h.state().session.model;
    let Some(Element::Component(c)) = m.elements.get(id) else { panic!("{id} is no component") };
    m.component_placement(c).insertion
}

fn by(a: [f64; 3], b: [f64; 3], reach: f64) -> bool {
    a.iter().zip(b).all(|(x, y)| (x - y).abs() <= reach)
}

/// Frames run until nothing is being made for the view.
fn view_settled(h: &mut Harness<BimApp>) {
    for _ in 0..200 {
        h.run();
        if h.state().settled() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    h.run();
}

/// The 3D view, its scene and picture made.
fn view_3d(h: &mut Harness<BimApp>) {
    h.state_mut().open_sheet(Sheet::View3D);
    view_settled(h);
}

#[test]
fn pick_new_host_is_offered_for_one_component_in_plans_and_in_3d() {
    let (mut h, id) = lit();
    assert_eq!(offered(&h), Some(true));
    assert!(h.query_by_label("Pick New Host").is_some());
    view_3d(&mut h);
    assert_eq!(offered(&h), Some(true));
    h.state_mut().exec("pin", &json!({"ids": [id]})).unwrap();
    assert_eq!(offered(&h), Some(false), "pinned");
    h.state_mut().exec("unpin", &json!({"ids": [id]})).unwrap();
    let section = h.state_mut().exec("section", &json!({"start": [0, 1000], "end": [8000, 1000]})).unwrap()["id"].as_u64().unwrap();
    h.state_mut().open_sheet(Sheet::Section(section));
    h.state_mut().selection = vec![id];
    assert_eq!(offered(&h), Some(false), "a section");
    // Two of them: Edit Work Plane is for those. A family that stands on its level alone: not offered.
    let two = h.state_mut().exec("component", &json!({"family": "Light", "at": [5000, 2000]})).unwrap()["id"].as_u64().unwrap();
    h.state_mut().selection = vec![id, two];
    assert_eq!(offered(&h), None);
    h.state_mut()
        .exec(
            "family",
            &json!({"name": "Box", "types": {"A": {}}, "forms": [{"profile": [[0, 0], [600, 0], [600, 600], [0, 600]], "to": 50}]}),
        )
        .unwrap();
    let c = h.state_mut().exec("component", &json!({"family": "Box", "at": [6000, 2000]})).unwrap()["id"].as_u64().unwrap();
    h.state_mut().selection = vec![c];
    assert_eq!(offered(&h), None);
}

#[test]
fn pick_new_host_in_plan_takes_the_walls_nearer_side_a_plane_or_the_floor() {
    let (mut h, id) = lit();
    let walls = ids(&h, "wall");
    let guid = h.state().session.model.guid(id);
    let before = Arc::clone(&h.state().session.model);
    press(&mut h, "Pick New Host");
    assert_eq!(h.state().tool, Tool::PickNewHost);
    // An empty place: said, and nothing changed.
    click(&mut h, P2(-1500.0, 9500.0));
    assert!(h.state().status.error && h.state().status.text.contains("no floor or roof"), "{:?}", h.state().status);
    assert_eq!(h.state().tool, Tool::PickNewHost);
    hover(&mut h, P2(3000.0, 5940.0));
    assert!(Arc::ptr_eq(&before, &h.state().session.model), "the preview changes nothing");
    let shown = {
        let app = h.state();
        app.rehost_ghost(&app.rehost_in_plan(Some(walls[0]), P2(3000.0, 5940.0)).unwrap()).unwrap()
    };
    // The south side, which is the interior, at the 300 it was at.
    click(&mut h, P2(3000.0, 5940.0));
    assert_eq!(h.state().tool, Tool::Modify, "{:?}", h.state().status);
    assert_eq!(h.state().selection, vec![id]);
    assert_eq!(h.state().session.model.guid(id), guid);
    assert_eq!(field(&h, id, "work_plane"), json!("Wall : Generic - 200mm : Interior"));
    assert!(by(insertion(&h, id), [3000.0, 5900.0, 300.0], 1.0), "{:?}", insertion(&h, id));
    assert!(by(insertion(&h, id), shown.at, 0.01), "shown {:?}, made {:?}", shown.at, insertion(&h, id));
    h.state_mut().exec("undo", &json!({})).unwrap();
    assert_eq!(h.state().session.model.elements.get(id), before.elements.get(id), "one step");
    h.run();
    press(&mut h, "Pick New Host");
    click(&mut h, P2(5000.0, -1000.0));
    assert_eq!(field(&h, id, "work_plane"), json!("Reference Plane : Side"), "{:?}", h.state().status);
    assert!(by(insertion(&h, id), [5000.0, -1000.0, 300.0], 1.0), "{:?}", insertion(&h, id));
    h.run();
    press(&mut h, "Pick New Host");
    click(&mut h, P2(6000.0, 3000.0));
    assert_eq!(field(&h, id, "work_plane"), json!("Floor : Generic - 200mm : Top"), "{:?}", h.state().status);
    // In the ceiling plan, the ceiling's underside.
    let level = h.state().session.model.levels()[0].0;
    h.state_mut().open_sheet(Sheet::Ceiling(level));
    h.state_mut().selection = vec![id];
    h.state_mut().tab = Tab::Modify;
    h.run();
    press(&mut h, "Pick New Host");
    click(&mut h, P2(6000.0, 3000.0));
    assert!(h.state().status.text.contains("no ceiling"), "{:?}", h.state().status);
    click(&mut h, P2(1500.0, 3000.0));
    assert_eq!(field(&h, id, "work_plane"), json!("Ceiling : Generic - 20mm : Bottom"), "{:?}", h.state().status);
}

#[test]
fn pick_new_host_in_3d_puts_a_component_on_the_face_clicked_and_looks_past_itself() {
    let (mut h, id) = lit();
    view_3d(&mut h);
    let before = Arc::clone(&h.state().session.model);
    let steps = h.state().session.history().len();
    h.state_mut().act(Action::PickNewHost);
    h.run();
    assert_eq!(h.state().tool, Tool::PickNewHost);
    assert!(h.state().tool_works_in(Sheet::View3D));
    assert_eq!(h.state().prompt(), crate::rehost::PICK_A_FACE);
    // The south side of the near wall, seen from the south.
    let at = h.state().screen3([6000.0, 5900.0, 2000.0]);
    h.hover_at(at);
    h.run();
    assert!(Arc::ptr_eq(&before, &h.state().session.model), "the preview changes nothing");
    click_at(&mut h, at);
    assert_eq!(field(&h, id, "work_plane"), json!("Wall : Generic - 200mm : Interior"), "{:?}", h.state().status);
    assert!(by(insertion(&h, id), [6000.0, 5900.0, 2000.0], 20.0), "{:?}", insertion(&h, id));
    assert_eq!((&h.state().tool, h.state().selection.clone()), (&Tool::Modify, vec![id]));
    assert_eq!(h.state().session.history().len(), steps + 1);
    // On the light itself, 150 out of the wall: the wall behind it, where the line of sight meets it.
    view_3d(&mut h);
    let was = insertion(&h, id);
    h.state_mut().act(Action::PickNewHost);
    h.run();
    let at = h.state().screen3([was[0], 5750.0, was[2]]);
    click_at(&mut h, at);
    assert_eq!(field(&h, id, "work_plane"), json!("Wall : Generic - 200mm : Interior"), "{:?}", h.state().status);
    let now = insertion(&h, id);
    assert!((now[1] - 5900.0).abs() < 1.0 && !by(now, was, 20.0), "{was:?} {now:?}");
    assert_eq!(h.state().session.history().len(), steps + 2);
    // Nothing under the pointer: said, and nothing changed.
    view_3d(&mut h);
    h.state_mut().act(Action::PickNewHost);
    h.run();
    let before = Arc::clone(&h.state().session.model);
    let corner = h.state().orbit.rect.center_top() + vec2(0.0, 60.0);
    click_at(&mut h, corner);
    assert!(Arc::ptr_eq(&before, &h.state().session.model));
    assert!(h.state().status.text.starts_with("Pick a face"), "{:?}", h.state().status);
}

#[test]
fn pick_new_host_for_a_component_cancels_with_escape_another_view_or_another_edit() {
    for how in ["escape", "view", "edit"] {
        let (mut h, id) = lit();
        view_3d(&mut h);
        h.state_mut().act(Action::PickNewHost);
        h.run();
        assert_eq!(h.state().tool, Tool::PickNewHost, "{how}");
        let place = h.state().session.model.elements.get(id).cloned();
        match how {
            "escape" => key(&mut h, Key::Escape),
            "view" => {
                let level = h.state().session.model.levels()[0].0;
                h.state_mut().open_sheet(Sheet::Plan(level));
            }
            _ => {
                h.state_mut().exec("wall", &json!({"points": [[0, 20000], [1000, 20000]]})).unwrap();
            }
        }
        h.run();
        assert_eq!(h.state().tool, Tool::Modify, "{how}");
        assert_eq!(h.state().session.model.elements.get(id).cloned(), place, "{how}");
    }
}

/// A camera view writes its camera to the model when the hand has turned it: that is no edit to give the pick up for.
#[test]
fn pick_new_host_goes_on_when_a_camera_view_is_turned() {
    let (mut h, id) = lit();
    let camera = h.state_mut().exec("camera", &json!({"eye": [4000, -9000, 4000], "target": [4000, 5000, 1000]})).unwrap();
    let view = camera["id"].as_u64().unwrap();
    h.state_mut().active_3d = Some(view);
    view_3d(&mut h);
    h.state_mut().selection = vec![id];
    h.state_mut().act(Action::PickNewHost);
    h.run();
    let before = Arc::clone(&h.state().session.model);
    let done = h.state_mut().write_camera(json!({"view": view, "eye": [3000, -9000, 4000], "target": [4000, 5000, 1000], "lens": 50}));
    assert!(done && !Arc::ptr_eq(&before, &h.state().session.model));
    view_3d(&mut h);
    assert_eq!(h.state().tool, Tool::PickNewHost, "{:?}", h.state().status);
}

/// The component before, previewed and after, in 3D and in a plan (`BIMCRAFT_REHOST_COMPONENT_DUMP`: a folder).
#[test]
fn pick_new_host_component_pictures() {
    let Ok(folder) = std::env::var("BIMCRAFT_REHOST_COMPONENT_DUMP") else { return };
    std::fs::create_dir_all(&folder).unwrap();
    let save = |h: &mut Harness<BimApp>, stage: &str| {
        view_settled(h);
        h.render().unwrap().save(std::path::Path::new(&folder).join(format!("{stage}.png"))).unwrap();
    };
    for space in [true, false] {
        let (mut h, id) = lit();
        h.set_size(vec2(1600.0, 1000.0));
        let name = if space { "3d" } else { "plan" };
        if space {
            view_3d(&mut h);
        }
        save(&mut h, &format!("{name}-1-before"));
        h.state_mut().act(Action::PickNewHost);
        h.run();
        let at = if space { h.state().screen3([6000.0, 5900.0, 2000.0]) } else { h.state().screen(P2(5000.0, 5940.0)) };
        h.hover_at(at);
        save(&mut h, &format!("{name}-2-preview"));
        click_at(&mut h, at);
        assert_eq!(field(&h, id, "work_plane"), json!("Wall : Generic - 200mm : Interior"), "{:?}", h.state().status);
        save(&mut h, &format!("{name}-3-after"));
    }
}
