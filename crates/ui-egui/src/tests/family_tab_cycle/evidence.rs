use super::*;
use crate::style::Profile;
use crate::tests::highlight3d::{TOP, cabinet_in_profile};
use std::path::Path;

#[test]
fn two_dimensions_within_reach_step_in_marks_order() {
    let left = "11111111-1111-4111-8111-000000000001";
    let right = "11111111-1111-4111-8111-000000000002";
    let plane = |guid, name, x| json!({"guid": guid, "name": name, "start": [x, -1000, 0], "end": [x, 1000, 0], "up": [0, 0, 1]});
    let dimension = |guid, y| json!({"guid": guid, "refs": [{"plane": left}, {"plane": right}], "at": [500, y, 0]});
    let family = json!({
        "name": "Two Dimensions", "category": "generic", "types": {"T": {}},
        "forms": [{"profile": [[200, -300], [800, -300], [800, -100], [200, -100]], "to": 100}],
        "ref_planes": [plane(left, "Left", 100), plane(right, "Right", 900)],
        "dimensions": [dimension("22222222-2222-4222-8222-000000000001", 400), dimension("22222222-2222-4222-8222-000000000002", 410)]
    });
    let (mut h, _) = open(&format!("family {family}"), "Two Dimensions");
    view(&mut h, Some(Which::Plan));
    let ed = editor(&h);
    let [one, two] = ed.dimensions.as_slice() else { panic!("the fixture must show two dimensions") };
    let (first, second) = (Picked::Dimension(one.guid), Picked::Dimension(two.guid));
    assert_ne!(first, second);
    // The pointer is directly on the second line, clear of the witnesses and the selected dimension's padlock.
    let at = ed.views.screen_of([700.0, 410.0, 0.0]).unwrap();
    let separation = ed.views.screen_of([700.0, 400.0, 0.0]).unwrap().distance(at);
    assert!(separation > 0.0 && separation < 7.0, "the first mark is also within click reach: {separation} px");
    h.hover_at(at);
    h.run();
    assert_eq!(editor(&h).views.stack, [first, second], "the first mark wins even though the second is nearer");
    click_at(&mut h, at);
    assert_eq!(selected(&h), [first], "the ordinary click follows marks order");
    key(&mut h, Key::Tab);
    assert_eq!(editor(&h).lit(), Some(second));
    click_at(&mut h, at);
    assert_eq!(selected(&h), [second], "Tab then click reaches the other dimension");
}

fn save_lit(h: &mut Harness<BimApp>, file: &Path, expected: Picked) {
    h.run();
    assert_eq!(editor(h).lit(), Some(expected), "{}", file.display());
    let label = editor(h).lit_name().expect("a name for the lit candidate");
    h.run();
    // The browser can repeat the name. Check that the full-window shot also shows it on the status bar's row.
    let bar = h.get_by_label("Filter Selection").rect().center().y;
    assert!(h.get_all_by_label(&label).any(|n| (n.rect().center().y - bar).abs() < 10.0), "the status bar names {label}");
    h.render().unwrap().save(file).unwrap();
}

#[test]
fn the_lit_element_and_its_status_name_in_plan_front_and_3d_in_the_three_looks() {
    let Some(folder) = std::env::var_os("BIMCRAFT_FAMILY_TAB_DUMP") else { return };
    let folder = Path::new(&folder);
    for (path, profile) in [(folder.to_owned(), Profile::Rev), (folder.join("bimcraft"), Profile::BimCraft)] {
        std::fs::create_dir_all(&path).unwrap();
        save_profile(&path, profile);
    }
}

fn save_profile(folder: &Path, profile: Profile) {
    let nested = tempfile::tempdir().unwrap();
    for (look, theme, light_canvas) in [
        ("light", egui::ThemePreference::Light, false),
        ("dark", egui::ThemePreference::Dark, false),
        ("dark-ui-light-canvas", egui::ThemePreference::Dark, true),
    ] {
        let set_look = |h: &mut Harness<BimApp>| {
            h.ctx.set_theme(theme);
            h.state_mut().light_canvas = light_canvas;
            h.set_size(vec2(1600.0, 1000.0));
            h.run();
        };
        let mut h = harness(OVERLAP, 0.25, profile);
        set_look(&mut h);
        h.state_mut().edit_family("Overlap");
        h.run();
        for (name, which, probe, first, second) in [
            ("plan", Which::Plan, PROBE, Picked::Form(0), Picked::Form(1)),
            ("front", Which::Elevation(Side::Front), [700.0, 0.0, 150.0], Picked::Form(1), Picked::Form(0)),
        ] {
            view(&mut h, Some(which));
            let at = editor(&h).views.screen_of(probe).unwrap();
            h.hover_at(at);
            save_lit(&mut h, &folder.join(format!("{look}-{name}-first.png")), first);
            key(&mut h, Key::Tab);
            save_lit(&mut h, &folder.join(format!("{look}-{name}-next.png")), second);
        }
        let mut h = cabinet_in_profile(nested.path(), profile);
        set_look(&mut h);
        let at = editor(&h).drawn_3d().unwrap().screen(h.state().view_rect, TOP);
        h.hover_at(at);
        save_lit(&mut h, &folder.join(format!("{look}-3d-first.png")), Picked::Form(1));
        key(&mut h, Key::Tab);
        save_lit(&mut h, &folder.join(format!("{look}-3d-next.png")), Picked::Nested(0));
    }
}
