//! View > Scope Box: a box drawn by two corners in a plan, its grips (it stays a rectangle), its arrows in 3D, the grids and
//! views put on it in Properties, which follow it, a plan turned with it, and a view's Crop Region Visible.

use super::*;
use egui::accesskit::Role;
use egui_kittest::kittest::NodeT;

fn the_box(h: &Harness<BimApp>) -> (Id, bimcraft_core::scope_box::ScopeBox) {
    h.state()
        .session
        .model
        .elements
        .iter()
        .find_map(|(id, e)| match e {
            Element::ScopeBox(b) => Some((*id, b.clone())),
            _ => None,
        })
        .unwrap_or_else(|| panic!("no scope box: {}", h.state().status.text))
}

#[test]
fn a_scope_box_is_drawn_by_two_corners_and_its_grips_resize_it_and_what_follows_it() {
    let mut h = wide(BOX);
    press(&mut h, "View");
    h.get_by_role_and_label(Role::Button, "Scope Box").click();
    h.run();
    assert!(matches!(h.state().tool, Tool::ScopeBox(None)));
    // Inside the house, clear of its walls, so the corners don't snap to them.
    click(&mut h, P2(1500.0, 1500.0));
    assert!(matches!(h.state().tool, Tool::ScopeBox(Some(_))), "{:?}", h.state().tool);
    click(&mut h, P2(6500.0, 4500.0));
    let (b, sb) = the_box(&h);
    let [lo, hi] = sb.bounds();
    assert!(lo.dist(P2(1500.0, 1500.0)) < 1.0 && hi.dist(P2(6500.0, 4500.0)) < 150.0, "where it was clicked, snapped: {lo:?} {hi:?}");
    // Exact from here, for the grips.
    h.state_mut().run("modify", json!({"id": b, "outline": [[1500, 1500], [6500, 1500], [6500, 4500], [1500, 4500]]}));
    assert_eq!(h.state().selection, vec![b], "selected, for Properties");
    // A grid across it, put on it in Properties: it runs from edge to edge.
    h.state_mut().run("grid", json!({"start": [4000, 0], "end": [4000, 1000]}));
    let g = *ids(&h, "grid").last().unwrap();
    h.state_mut().selection = vec![g];
    h.run();
    choose(&mut h, "Scope Box", &sb.name);
    assert_eq!((field(&h, g, "start"), field(&h, g, "end")), (json!([4000.0, 1500.0]), json!([4000.0, 4500.0])));
    // Its north edge's grip, dragged a metre north: the box grows and the grid with it.
    h.state_mut().selection = vec![b];
    h.run();
    drag(&mut h, P2(4000.0, 4500.0), P2(4000.0, 5500.0));
    assert_eq!(the_box(&h).1.bounds(), [P2(1500.0, 1500.0), P2(6500.0, 5500.0)], "{}", h.state().status.text);
    assert_eq!(field(&h, g, "end"), json!([4000.0, 5500.0]));
    // A corner's grip dragged in takes its two edges with it: still a rectangle, and the grid still runs across it.
    drag(&mut h, P2(1500.0, 1500.0), P2(2500.0, 1000.0));
    let now = the_box(&h).1;
    assert!(now.is_rectangle(), "{:?}", now.outline);
    assert_eq!(now.bounds(), [P2(2500.0, 1000.0), P2(6500.0, 5500.0)], "{}", h.state().status.text);
    assert_eq!(field(&h, g, "start"), json!([4000.0, 1000.0]));
}

#[test]
fn a_scope_box_has_no_sketch_to_edit() {
    let mut h = wide(&format!("{BOX}\nscope_box {{\"min\": [0, 0], \"max\": [8000, 6000]}}"));
    let (b, _) = the_box(&h);
    h.state_mut().selection = vec![b];
    h.run();
    press(&mut h, "Modify | Scope Boxes");
    assert!(h.query_by_label("Edit Boundary").is_none(), "a box is a rectangle, moved by its edges, never sketched");
}

#[test]
fn a_plan_on_a_turned_box_turns_with_it_and_its_crop_region_can_be_hidden() {
    let mut h = wide(&format!("{BOX}\nscope_box {{\"min\": [-1000, -1000], \"max\": [9000, 7000], \"name\": \"Wing A\"}}"));
    let (b, _) = the_box(&h);
    let key = h.state().session.model.levels()[0].0;
    h.state_mut().run("modify", json!({"id": key, "view_scope_box": b}));
    h.state_mut().run("rotate", json!({"ids": [b], "angle": 20, "about": [4000, 3000]}));
    h.run();
    assert!((h.state().canvas.current_view(key).unwrap().angle + 20.0).abs() < 1e-3, "the canvas turns back as far as the box");
    // Crop Region Visible, in the plan's Properties: on, then off.
    h.state_mut().selection.clear();
    h.run();
    h.get_by_label("Crop Region Visible").scroll_to_me();
    h.run();
    assert_eq!(
        h.get_by_role_and_label(Role::CheckBox, "Crop Region Visible").accesskit_node().toggled(),
        Some(egui::accesskit::Toggled::True)
    );
    pick(&mut h, Role::CheckBox, "Crop Region Visible");
    assert!(matches!(h.state().session.model.elements.get(key), Some(Element::Level(l)) if !l.crop_visible));
}

#[test]
fn a_selected_box_shows_an_arrow_on_each_face_in_3d() {
    let mut h = wide(&format!("{BOX}\nscope_box {{\"min\": [-1000, -1000], \"max\": [9000, 7000]}}"));
    let (b, _) = the_box(&h);
    h.state_mut().open_3d(None);
    h.state_mut().selection = vec![b];
    h.run_steps(4);
    assert_eq!(bimcraft_core::handles::of(&h.state().session.model, b).len(), 6);
}

#[test]
fn a_click_near_a_boxs_edge_in_3d_selects_it() {
    let mut h = wide(&format!("{BOX}\nscope_box {{\"min\": [-1000, -1000], \"max\": [9000, 7000]}}"));
    let (b, _) = the_box(&h);
    press(&mut h, "Default 3D View");
    h.run_steps(4);
    // A few pixels off its top's south edge, wherever the dashes fall: the box.
    let at = h.state().screen3([4000.0, -1000.0, 7000.0]) + vec2(1.0, 3.0);
    click_at(&mut h, at);
    assert_eq!(h.state().selection, vec![b], "{}", h.state().status.text);
    // A wall's face, far from its edges: the wall.
    let at = h.state().screen3([4000.0, 0.0, 1500.0]);
    click_at(&mut h, at);
    assert!(
        matches!(h.state().selection.as_slice(), [id] if matches!(h.state().session.model.elements.get(*id), Some(Element::Wall(_)))),
        "{:?}",
        h.state().selection
    );
}

/// What a selected scope box looks like, for a person to look at: `BIMCRAFT_SCOPE_BOX_DUMP=<folder>` writes a turned box with
/// its grips, the grids on it and its Properties in a plan turned with it, and the box in 3D with its arrows, in both profiles
/// and the three looks.
#[test]
fn scope_box_screenshots() {
    let Ok(folder) = std::env::var("BIMCRAFT_SCOPE_BOX_DUMP") else { return };
    std::fs::create_dir_all(&folder).unwrap();
    let script = format!(
        "{BOX}\ngrid {{\"start\": [2000, 0], \"end\": [2000, 1000]}}\ngrid {{\"start\": [0, 3000], \"end\": [1000, 3000]}}\n\
         scope_box {{\"name\": \"Wing A\", \"min\": [-1000, -1000], \"max\": [9000, 7000], \"rotation\": 15}}"
    );
    type Build = fn(&str) -> Harness<'static, BimApp>;
    let profiles: [(&str, Build); 2] = [("Rev", wide), ("BIMCraft", bimcraft)];
    for (profile, build) in profiles {
        for look in ["Light", "Dark", "Dark UI, Light Canvas"] {
            let mut h = build(&script);
            h.set_size(vec2(1600.0, 900.0));
            let (b, _) = the_box(&h);
            let grids = ids(&h, "grid");
            h.state_mut().run("modify", json!({"ids": grids, "scope_box": b}));
            let key = h.state().session.model.levels()[0].0;
            h.state_mut().run("modify", json!({"id": key, "view_scope_box": b}));
            if look != "Light" {
                h.ctx.set_theme(egui::ThemePreference::Dark);
                h.state_mut().light_canvas = look != "Dark";
            }
            h.state_mut().selection = vec![b];
            h.run_steps(8);
            let name = format!("scope-box-{profile}-{}.png", look.replace([' ', ','], ""));
            h.render().unwrap().save(std::path::Path::new(&folder).join(name)).unwrap();
            h.state_mut().open_3d(None);
            h.state_mut().selection = vec![b];
            h.run_steps(8);
            let name = format!("scope-box-3d-{profile}-{}.png", look.replace([' ', ','], ""));
            h.render().unwrap().save(std::path::Path::new(&folder).join(name)).unwrap();
        }
    }
}
