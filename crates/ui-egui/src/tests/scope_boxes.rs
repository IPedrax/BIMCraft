//! View > Scope Box: a box drawn by two corners in a plan, its grips, Edit Boundary, and the grids and views put on it in
//! Properties, which follow it.

use super::*;
use egui::accesskit::Role;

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
    // A corner's grip dragged in makes it a quadrilateral that isn't a rectangle; the grid still runs across it.
    drag(&mut h, P2(1500.0, 1500.0), P2(2500.0, 1000.0));
    assert_eq!(the_box(&h).1.outline[0], P2(2500.0, 1000.0), "{}", h.state().status.text);
}

#[test]
fn edit_boundary_redraws_a_scope_box_in_the_sketch() {
    let mut h = wide(&format!("{BOX}\nscope_box {{\"min\": [0, 0], \"max\": [8000, 6000]}}"));
    let (b, _) = the_box(&h);
    h.state_mut().selection = vec![b];
    h.run();
    press(&mut h, "Modify | Scope Boxes");
    press(&mut h, "Edit Boundary");
    assert!(h.state().sketch.is_some());
    press(&mut h, "Finish Edit Mode");
    assert!(h.state().sketch.is_none(), "{}", h.state().status.text);
    assert_eq!(the_box(&h).1.bounds(), [P2(0.0, 0.0), P2(8000.0, 6000.0)]);
}

/// What a selected scope box looks like, for a person to look at: `BIMCRAFT_SCOPE_BOX_DUMP=<folder>` writes an L-shaped box
/// with its grips, the grids on it and its Properties, in both profiles and the three looks.
#[test]
fn scope_box_screenshots() {
    let Ok(folder) = std::env::var("BIMCRAFT_SCOPE_BOX_DUMP") else { return };
    std::fs::create_dir_all(&folder).unwrap();
    let script = format!(
        "{BOX}\ngrid {{\"start\": [2000, 0], \"end\": [2000, 1000]}}\ngrid {{\"start\": [0, 3000], \"end\": [1000, 3000]}}\n\
         scope_box {{\"name\": \"Wing A\", \"outline\": [[-1000,-1000],[9000,-1000],[9000,2500],[5000,2500],[5000,7000],[-1000,7000]]}}"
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
            if look != "Light" {
                h.ctx.set_theme(egui::ThemePreference::Dark);
                h.state_mut().light_canvas = look != "Dark";
            }
            h.state_mut().selection = vec![b];
            h.run_steps(8);
            let name = format!("scope-box-{profile}-{}.png", look.replace([' ', ','], ""));
            h.render().unwrap().save(std::path::Path::new(&folder).join(name)).unwrap();
        }
    }
}
