//! Site > Landscape > Creeper, driven as a user drives it: drawn on a wall's face in the 3D view, in a plan, begun by a
//! climber of the Plant Database, its outline edited, and its plant and its leaves changed in Type Properties.

use super::*;
use bimcraft_core::site::creeper::{Creeper, CreeperType, LeafStyle};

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
    draw_square(&mut h);
    press(&mut h, "Finish Edit Mode");
    assert!(h.state().sketch.is_none(), "{}", h.state().status.text);
    let id = ids(&h, "creeper")[0];
    assert_eq!(h.state().selection, vec![id]);
    let x = creeper(&h, id);
    // Of common ivy, the type the tool brings to a project with none.
    assert_eq!(x.type_name, "Hedera helix");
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
    let t = x.kind(&h.state().session.model).unwrap();
    assert!(h.state().climber(&t.family, &t.type_name));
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

fn type_of(h: &Harness<BimApp>, name: &str) -> CreeperType {
    h.state().session.model.types.creeper[name].clone()
}

#[test]
fn a_creepers_plant_and_leaves_are_its_types_in_type_properties() {
    let boundary = json!([[0, 0, 0], [2000, 0, 0], [2000, 0, 2000], [0, 0, 2000]]);
    let mut h = app(&format!("creeper {}", json!({"boundary": boundary})));
    let id = ids(&h, "creeper")[0];
    h.state_mut().selection = vec![id];
    h.run();
    assert!(h.query_by_label("Leaf Size").is_none(), "the type's, not the element's");
    press(&mut h, "Edit Type");
    for label in
        ["Plant", "Leaves per m²", "Leaf Size", "Seed", "Leaf Material", "Type Mark", "Type Comments", "Description", "Manufacturer"]
    {
        assert!(h.query_all_by_label(label).next().is_some(), "{label}");
    }
    type_into(&mut h, "Leaves per m²", "80");
    type_into(&mut h, "Leaf Size", "150");
    type_into(&mut h, "Seed", "9");
    h.state_mut().type_dialog.as_mut().unwrap().creeper.as_mut().unwrap().set(LeafStyle::LowPoly, "Foliage");
    h.run();
    press(&mut h, "Apply");
    let t = type_of(&h, "Hedera helix");
    assert_eq!((t.density, t.leaf_size, t.seed, t.leaves, t.material.as_str()), (80.0, 150.0, 9, LeafStyle::LowPoly, "Foliage"));
    // What is no number is said, and nothing changes.
    type_into(&mut h, "Leaves per m²", "many");
    press(&mut h, "Apply");
    assert!(h.state().type_dialog.as_ref().unwrap().error.as_ref().is_some_and(|e| e.contains("many")));
    assert_eq!(type_of(&h, "Hedera helix"), t);
}

#[test]
fn a_creeper_is_drawn_of_the_type_picked_in_the_type_selector() {
    let mut h = app(r#"type {"category": "creeper", "name": "Thin Ivy", "plant": "Hedera helix", "density": 40}"#);
    press(&mut h, "Site");
    press(&mut h, "Creeper");
    assert!(matches!(h.state().subject(), crate::properties::Subject::New("creeper")));
    h.state_mut().run("type", json!({"category": "creeper", "name": "Other", "plant": "Hedera helix"})).unwrap();
    h.state_mut().types.insert("creeper", "Thin Ivy".into());
    press(&mut h, "Line");
    for p in [P2(0.0, 0.0), P2(3000.0, 0.0), P2(3000.0, 2000.0), P2(0.0, 0.0)] {
        click(&mut h, p);
    }
    press(&mut h, "Finish Edit Mode");
    assert_eq!(creeper(&h, ids(&h, "creeper")[0]).type_name, "Thin Ivy", "{}", h.state().status.text);
}

#[test]
fn no_stack_of_the_landscape_panel_is_more_than_four_high_and_creeper_stands_over_scatter() {
    let mut h = app("");
    press(&mut h, "Site");
    let place = |label: &str| h.query_all_by_label(label).map(|n| n.rect()).min_by(|a, b| a.top().total_cmp(&b.top())).unwrap();
    let (creeper, scatter, walls) = (place("Creeper"), place("Scatter"), place("Step Walls"));
    assert!((creeper.left() - scatter.left()).abs() < 2.0 && creeper.bottom() <= scatter.top() + 1.0, "{creeper:?} {scatter:?}");
    assert!(scatter.bottom() <= walls.top() + 1.0);
    let all = ["Terrain Analysis", "Place Plant", "Planting Area", "Hedge", "Season", "Plants", "Creeper", "Scatter", "Step Walls"];
    for of in all.map(place) {
        assert!(all.map(place).iter().filter(|r| (r.left() - of.left()).abs() < 2.0).count() <= 4);
    }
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
        press(&mut h, "Edit Type");
        save(&mut h, &format!("type-{look}"));
    }
}
