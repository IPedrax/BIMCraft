//! Site > Landscape > Creeper, driven as a user drives it: drawn on a wall's face in the 3D view, in a plan, begun by a
//! climber of the Plant Database, its outline edited and its leaves changed in Properties.

use super::*;
use bimcraft_core::site::creeper::Creeper;

const WALL: &str = r#"wall {"points": [[0, 0], [6000, 0]]}"#;

fn creeper(h: &Harness<BimApp>, id: Id) -> Creeper {
    match h.state().session.model.elements.get(id) {
        Some(Element::Creeper(x)) => x.clone(),
        other => panic!("no creeper: {other:?}"),
    }
}

/// The 3D view with its work plane on the south face of the wall, looked at from the south.
fn on_wall() -> Harness<'static, BimApp> {
    let mut h = app(WALL);
    let plane = json!({"surface": {"point": [0, -100, 0], "normal": [0, -1, 0]}});
    h.state_mut().run("work_plane", plane).unwrap();
    press(&mut h, "Default 3D View");
    h.run_steps(4);
    h
}

/// Clicks at the corners of a square of 2 m, 500 mm in and up on the wall's face, with Line.
fn draw_square(h: &mut Harness<BimApp>) {
    press(h, "Line");
    for (x, z) in [(500.0, 500.0), (2500.0, 500.0), (2500.0, 2500.0), (500.0, 2500.0), (500.0, 500.0)] {
        let at = h.state().screen3([x, -100.0, z]);
        click_at(h, at);
    }
}

#[test]
fn a_creeper_is_drawn_on_a_walls_face_in_3d_and_its_outline_edited_there() {
    let mut h = on_wall();
    press(&mut h, "Site");
    press(&mut h, "Creeper");
    assert!(h.query_by_label("Modify | Create Creeper Boundary").is_some(), "{}", h.state().status.text);
    type_into(&mut h, "Density (leaves/m²):", "300");
    draw_square(&mut h);
    press(&mut h, "Finish Edit Mode");
    assert!(h.state().sketch.is_none(), "{}", h.state().status.text);
    let id = ids(&h, "creeper")[0];
    assert_eq!(h.state().selection, vec![id]);
    let x = creeper(&h, id);
    assert_eq!(x.density, 300.0);
    assert!(x.normal[1] < -0.999, "{:?}", x.normal);
    // Four square metres of the wall's own face, as drawn to a pixel.
    assert!((x.area() / 1e6 - 4.0).abs() < 0.2, "{}", x.area());
    let ring = x.rings(&h.state().session.model)[0].clone();
    assert!(ring.iter().all(|p| (p[1] + 100.0).abs() < 1.0), "{ring:?}");
    // Edit Boundary: the same lines, on the same face, and Finish keeps it one element.
    h.run();
    press(&mut h, "Edit Boundary");
    assert_eq!(h.state().sheet, Sheet::View3D);
    let lines = h.state().sketch.as_ref().unwrap().lines.clone();
    assert_eq!(lines.len(), 4);
    let (from, by) = (lines[0].start(), P2(-300.0, 0.0));
    h.state_mut().sketch.as_mut().unwrap().move_end(from, P2(from.0 + by.0, from.1 + by.1));
    h.run();
    press(&mut h, "Finish Edit Mode");
    assert!(h.state().sketch.is_none(), "{}", h.state().status.text);
    assert_eq!(ids(&h, "creeper"), vec![id]);
    assert_ne!(creeper(&h, id).boundary, x.boundary);
}

#[test]
fn a_climber_of_the_plant_database_begins_a_creeper_and_no_component() {
    let mut h = app("");
    press(&mut h, "Site");
    press(&mut h, "Place Plant");
    press(&mut h, "From Database…");
    type_into(&mut h, "Search:", "Hedera helix");
    press(&mut h, "Hedera helix");
    press(&mut h, "Place This Plant");
    assert!(h.state().sketching_creeper(), "{}", h.state().status.text);
    // In a plan it lies on the level.
    press(&mut h, "Line");
    for p in [P2(0.0, 0.0), P2(3000.0, 0.0), P2(3000.0, 2000.0), P2(0.0, 2000.0), P2(0.0, 0.0)] {
        click(&mut h, p);
    }
    press(&mut h, "Finish Edit Mode");
    let x = creeper(&h, ids(&h, "creeper")[0]);
    assert_eq!((x.area(), x.normal), (6e6, [0.0, 0.0, 1.0]), "{}", h.state().status.text);
    assert!(h.state().climber(&x.family, &x.type_name));
    assert!(ids(&h, "planting").is_empty());
}

#[test]
fn pick_surface_puts_a_creeper_not_drawn_yet_on_the_face_clicked() {
    let mut h = app(WALL);
    press(&mut h, "Default 3D View");
    h.run_steps(4);
    press(&mut h, "Site");
    press(&mut h, "Creeper");
    assert!(h.state().sketch.as_ref().unwrap().frame.unwrap().normal[2] > 0.99);
    press(&mut h, "Pick Surface");
    let at = h.state().screen3([3000.0, -100.0, 1500.0]);
    click_at(&mut h, at);
    let sk = h.state().sketch.as_ref().unwrap();
    assert!(sk.lines.is_empty() && matches!(&h.state().tool, Tool::SketchLine(p) if p.is_empty()), "the pick draws nothing");
    let n = sk.frame.unwrap().normal;
    assert!(n[2].abs() < 1e-6, "an upright face: {n:?}");
}

#[test]
fn a_creepers_leaves_are_changed_in_properties_and_what_is_no_number_is_said() {
    let boundary = json!([[0, 0, 0], [2000, 0, 0], [2000, 0, 2000], [0, 0, 2000]]);
    let mut h = app(&format!("creeper {}", json!({"boundary": boundary})));
    let id = ids(&h, "creeper")[0];
    h.state_mut().selection = vec![id];
    h.run();
    type_into(&mut h, "Leaves per m²", "80");
    key(&mut h, Key::Enter);
    assert_eq!(creeper(&h, id).density, 80.0, "{}", h.state().status.text);
    type_into(&mut h, "Leaf Size", "150");
    key(&mut h, Key::Enter);
    assert_eq!(creeper(&h, id).leaf_size, 150.0, "{}", h.state().status.text);
    // An outline with a density that is no number stops at Finish, its lines kept.
    let mut h = app("");
    press(&mut h, "Site");
    press(&mut h, "Creeper");
    type_into(&mut h, "Density (leaves/m²):", "many");
    press(&mut h, "Line");
    for p in [P2(0.0, 0.0), P2(3000.0, 0.0), P2(3000.0, 2000.0), P2(0.0, 0.0)] {
        click(&mut h, p);
    }
    press(&mut h, "Finish Edit Mode");
    assert!(h.state().sketch.is_some() && h.state().status.text.contains("many"), "{}", h.state().status.text);
}

/// The tool, its Options Bar and the creeper made in the three looks, for looking at: with `CREEPER_PICTURES` a folder.
#[test]
#[ignore = "for looking at"]
fn creeper_in_the_window() {
    let Ok(folder) = std::env::var("CREEPER_PICTURES") else { return };
    let save = |h: &mut Harness<BimApp>, name: &str| {
        h.run_steps(4);
        h.render().unwrap().save(std::path::Path::new(&folder).join(format!("ui-{name}.png"))).unwrap();
    };
    for (look, dark, light) in [("light", false, false), ("dark", true, false), ("dark-light-canvas", true, true)] {
        let mut h = on_wall();
        h.ctx.set_theme(if dark { egui::ThemePreference::Dark } else { egui::ThemePreference::Light });
        h.state_mut().light_canvas = light;
        press(&mut h, "Site");
        press(&mut h, "Creeper");
        draw_square(&mut h);
        save(&mut h, &format!("sketch-{look}"));
        press(&mut h, "Finish Edit Mode");
        save(&mut h, &format!("made-{look}"));
    }
}
