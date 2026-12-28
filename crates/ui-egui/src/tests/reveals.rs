//! Wall: Reveal: placing a groove in the 3D view with a click, on one wall or on every wall selected; the groove lit and
//! picked ahead of its wall, its Properties, and Delete taking the groove and not the wall.
use super::*;
use bimcraft_core::model::Model;
use bimcraft_core::walls::sweeps::SweepFace;
use bimcraft_core::walls::sweeps::reveals::WallReveal;
use bimcraft_core::walls::{self, Axis};

/// Two walls 8 m long east, 3 m apart; the default 3D view looks at their south faces, their interiors.
const WALLS: &str = r#"wall {"points": [[0,0],[8000,0]], "height": 3000}
wall {"points": [[0,3000],[8000,3000]], "height": 3000}"#;

/// The app on [`WALLS`] in the 3D view, and the two walls.
fn walls() -> (Harness<'static, BimApp>, Id, Id) {
    let mut h = app(WALLS);
    let walls = ids(&h, "wall");
    press(&mut h, "Default 3D View");
    (h, walls[0], walls[1])
}

/// A point `x` along wall `id`'s south face and `z` up it.
fn on_face(h: &Harness<BimApp>, id: Id, x: f64, z: f64) -> [f64; 3] {
    let m = &h.state().session.model;
    let w = m.wall(id).unwrap();
    [x, Axis::of(w).at(x, walls::faces(m, w).1).1, z]
}

fn hover(h: &mut Harness<BimApp>, q: [f64; 3]) -> egui::Pos2 {
    let at = h.state().screen3(q);
    for _ in 0..3 {
        h.hover_at(at);
        h.run();
    }
    at
}

fn click_on(h: &mut Harness<BimApp>, id: Id, x: f64, z: f64) {
    let q = on_face(h, id, x, z);
    let at = hover(h, q);
    click_at(h, at);
}

/// The tool pointed at `q` by a level view looking north, where a snap's pixels are 50 mm: the walls `under` the pointer, those `shown`.
fn aim_north(h: &mut Harness<BimApp>, m: &Model, q: [f64; 3], under: &dyn Fn(Id) -> bool, shown: &dyn Fn(Id) -> bool) {
    use crate::orbit::by_camera::{Aim, On};
    use bimcraft_core::view3d::{Camera, Clip};
    let scale = crate::canvas::SNAP / 50.0;
    let cam = Camera { azimuth: -90.0, elevation: 0.0, scale, target: q, width: 800, height: 600, lens: None, oblique: None };
    let all = (f64::NEG_INFINITY, f64::INFINITY);
    let clip = Clip { near: f64::INFINITY, far: None, x: all, y: all };
    let on = On::wall_on_ray(m, [q[0], q[1] - 500.0, q[2]], q, under);
    let aim = Aim { model: m, view: None, sight: (cam, clip).into(), at: Some((400.0, 300.0)), on, shown };
    h.state_mut().camera_hover(&aim);
}

fn reveals(h: &Harness<BimApp>, id: Id) -> Vec<WallReveal> {
    h.state().session.model.wall(id).unwrap().reveals.clone()
}

#[test]
fn the_first_click_in_a_project_with_no_profile_cuts_the_starter_groove() {
    let (mut h, front, _) = walls();
    h.state_mut().set_tool(Tool::WallReveal);
    let q = on_face(&h, front, 4000.0, 1200.0);
    hover(&mut h, q);
    assert!(h.state().reveal_strip() > 0, "the strip a click cuts is shown first");
    click_on(&mut h, front, 4000.0, 1200.0);
    let cut = reveals(&h, front);
    assert_eq!(cut.len(), 1, "{}", h.state().status.text);
    assert!((cut[0].height - 1200.0).abs() < 15.0, "{}", cut[0].height);
}

#[test]
fn a_run_goes_on_at_the_last_height_and_on_a_wall_that_has_that_groove_at_the_cursors() {
    let (mut h, front, view) = in_section();
    let back = ids(&h, "wall")[1];
    h.state_mut().set_tool(Tool::WallReveal);
    h.run();
    let click = |h: &mut Harness<BimApp>, z: f64| {
        let q = in_view(h, view, front, 4000.0, z);
        hover_px(h, q);
        click_at(h, q);
    };
    click(&mut h, 1200.0);
    // Again on the groove: refused in plain words.
    let first = reveals(&h, front)[0].height;
    click(&mut h, first);
    assert_eq!(reveals(&h, front).len(), 1);
    let said = h.state().status.text.clone();
    assert!(said.starts_with(&format!("Wall {front} can't take the groove there")) && !said.contains("wall_reveal"), "{said}");
    // Elsewhere on that wall the next is at the cursor, with no Restart.
    click(&mut h, 2000.0);
    let cut = reveals(&h, front);
    assert_eq!(cut.len(), 2, "{}", h.state().status.text);
    assert!((cut[1].height - 2000.0).abs() < 60.0, "{}", cut[1].height);
    // A wall without it takes the last one's height, wherever the pointer is.
    let q = on_face(&h, back, 4000.0, 2700.0);
    let model = std::sync::Arc::clone(&h.state().session.model);
    aim_north(&mut h, &model, q, &|w| w == back, &|_| true);
    let aim = h.state().reveal.aim.as_ref().unwrap();
    assert!((aim.params["height"].as_f64().unwrap() - cut[1].height).abs() < 1e-6, "{}", aim.params);
}

#[test]
fn a_new_run_snaps_to_another_walls_groove_within_reach() {
    let (mut h, front, back) = walls();
    let r = h.state_mut().session.execute("wall_reveal", &json!({"walls": [back], "height": 1270, "face": "interior"}));
    assert!(r.is_ok(), "{r:?}");
    h.state_mut().set_tool(Tool::WallReveal);
    let model = std::sync::Arc::clone(&h.state().session.model);
    let mut aimed = |model: &Model, z: f64, seen: bool| {
        let q = on_face(&h, front, 4000.0, z);
        aim_north(&mut h, model, q, &|w| w == front, &|w| seen || w != back);
        (h.state().reveal.aim.as_ref().unwrap().params["height"].as_f64().unwrap(), h.state().reveal_level())
    };
    let (z, level) = aimed(&model, 1300.0, true);
    assert!((z - 1270.0).abs() < 1e-6 && level == Some(back), "{z} {level:?}");
    let (z, level) = aimed(&model, 1400.0, true);
    assert!((z - 1270.0).abs() > 50.0 && level.is_none(), "past the reach, the cursor's");
    let (z, level) = aimed(&model, 1300.0, false);
    assert!((z - 1270.0).abs() > 1.0 && level.is_none(), "a wall the view hides doesn't count: {z}");
    // On a groove of its own the height is that groove's, on a fresh run too: no second one a hair beside it.
    let mut own = Model::clone(&model);
    let r = WallReveal { face: SweepFace::Interior, height: 1290.0, ..WallReveal::named("Reveal", "20 x 20") };
    let Some(Element::Wall(w)) = own.elements.get_mut(front) else { panic!() };
    w.reveals.push(r);
    let (z, level) = aimed(&own, 1312.0, true);
    assert!((z - 1290.0).abs() < 1e-6 && level.is_none(), "{z} {level:?}");
}

#[test]
fn started_in_a_plan_the_tool_says_where_it_places_and_goes_on_in_the_3d_view() {
    let mut h = app(WALLS);
    let front = ids(&h, "wall")[0];
    h.state_mut().set_tool(Tool::WallReveal);
    h.run();
    let said = &h.state().status;
    assert!(said.error && said.text.contains("open one and click a wall"), "{}", said.text);
    press(&mut h, "Default 3D View");
    assert_eq!((h.state().tool.clone(), h.state().status.text.as_str()), (Tool::WallReveal, ""));
    click_on(&mut h, front, 4000.0, 1200.0);
    assert_eq!(reveals(&h, front).len(), 1, "{}", h.state().status.text);
    // Back in the plan it says so again.
    let plan = h.state().views.iter().copied().find(|s| matches!(s, Sheet::Plan(_))).unwrap();
    h.state_mut().open_sheet(plan);
    assert!(h.state().status.text.contains("open one and click a wall"), "{}", h.state().status.text);
}

#[test]
fn properties_shows_the_new_reveal_while_it_is_placed_and_the_views_after() {
    let (mut h, front, _) = walls();
    h.state_mut().set_tool(Tool::WallReveal);
    h.run();
    let _ = h.get_by_label("New Wall Reveal");
    click_on(&mut h, front, 4000.0, 1200.0);
    let height = h.state().session.model.with_unit(reveals(&h, front)[0].height);
    assert_eq!(h.get_by_role_and_label(Role::TextInput, "Offset From Level").value(), Some(height));
    h.state_mut().set_tool(Tool::Modify);
    h.run();
    assert!(h.query_by_label("New Wall Reveal").is_none());
}

#[test]
fn a_click_on_the_height_label_goes_to_its_box() {
    let (mut h, _, _) = walls();
    h.state_mut().set_tool(Tool::WallReveal);
    h.run();
    let at = h.get_by_role_and_label(Role::Label, "Height:").rect().center();
    click_at(&mut h, at);
    h.run();
    assert!(h.get_by_role_and_label(Role::TextInput, "Height:").is_focused());
}

#[test]
fn a_click_on_one_of_the_walls_selected_cuts_them_all() {
    let (mut h, front, back) = walls();
    h.state_mut().selection = vec![front, back];
    h.state_mut().set_tool(Tool::WallReveal);
    assert_eq!(h.state().selection, vec![front, back], "the walls stay selected for it");
    let undo = h.state().session.history().len();
    click_on(&mut h, front, 4000.0, 1200.0);
    assert_eq!((reveals(&h, front).len(), reveals(&h, back).len()), (1, 1));
    assert_eq!(h.state().session.history().len(), undo + 1, "one undo step");
}

#[test]
fn a_selected_wall_too_low_for_the_groove_is_left_out_and_the_click_says_so() {
    let mut h = app(&format!("{WALLS}\nwall {{\"points\": [[0,6000],[8000,6000]], \"height\": 500}}"));
    let walls = ids(&h, "wall");
    press(&mut h, "Default 3D View");
    h.state_mut().selection = walls.clone();
    h.state_mut().set_tool(Tool::WallReveal);
    click_on(&mut h, walls[0], 4000.0, 1200.0);
    assert_eq!(walls.iter().map(|w| reveals(&h, *w).len()).collect::<Vec<_>>(), [1, 1, 0]);
    let said = &h.state().status;
    assert!(!said.error && said.text.starts_with("Cut in 2 of 3 walls.") && said.text.contains(&walls[2].to_string()), "{}", said.text);
}

#[test]
fn a_groove_lands_on_a_round_height_in_feet_and_inches() {
    let mut h = app(&format!("units {{\"length\": \"ft-in\"}}\n{WALLS}"));
    let front = ids(&h, "wall")[0];
    press(&mut h, "Default 3D View");
    h.state_mut().set_tool(Tool::WallReveal);
    click_on(&mut h, front, 4000.0, 1237.0);
    let inches = reveals(&h, front)[0].height / 25.4;
    assert!((inches * 8.0 - (inches * 8.0).round()).abs() < 1e-6, "{inches}");
}

#[test]
fn a_groove_lights_and_is_picked_ahead_of_its_wall_and_delete_takes_it_alone() {
    let (mut h, front, _) = walls();
    let r = h.state_mut().session.execute("wall_reveal", &json!({"walls": [front], "height": 1000, "face": "interior"}));
    assert!(r.is_ok(), "{r:?}");
    h.run();
    let q = on_face(&h, front, 4000.0, 1000.0);
    hover(&mut h, q);
    assert_eq!(h.state().reveal_lit(), Some((front, 0)));
    click_on(&mut h, front, 4000.0, 1000.0);
    assert_eq!(h.state().reveal.sel, Some((front, 0)));
    assert!(!h.state().lit_in_3d().contains(&front), "the groove lights, not its wall");
    assert_eq!(h.state().context().as_deref(), Some("Modify | Wall Reveals"));
    let _ = h.get_by_label("Offset From Level");
    let said = h.state().reveal_label().unwrap();
    assert!(said.starts_with("Wall Reveal") && said.ends_with(&format!("in Wall {front}")), "{said}");
    // Tab goes on to the groove's own wall, ahead of the wall behind it.
    let off = on_face(&h, front, 4000.0, 2200.0);
    hover(&mut h, off);
    let at = hover(&mut h, q);
    h.key_press(egui::Key::Tab);
    h.run();
    assert_eq!(h.state().reveal_lit(), None);
    click_at(&mut h, at);
    assert_eq!((h.state().selection.clone(), h.state().reveal.sel), (vec![front], None));
    // Off the groove the wall alone is picked.
    click_on(&mut h, front, 4000.0, 2200.0);
    assert_eq!((h.state().selection.clone(), h.state().reveal.sel), (vec![front], None));
    click_on(&mut h, front, 4000.0, 1000.0);
    h.key_press(egui::Key::Delete);
    h.run();
    assert!(reveals(&h, front).is_empty());
    // Nothing is left selected: Delete again doesn't take the wall.
    assert!(h.state().selection.is_empty());
    h.key_press(egui::Key::Delete);
    h.run();
    assert!(h.state().session.model.wall(front).is_some(), "the wall stays");
}

/// The app on [`WALLS`] in a section that looks at both, the front wall, and the view.
fn in_section() -> (Harness<'static, BimApp>, Id, Id) {
    let mut h = app(&format!("{WALLS}\nsection {{\"start\": [-1000, -2000], \"end\": [9000, -2000]}}"));
    let front = ids(&h, "wall")[0];
    let view = h.state().session.model.elements.iter().find_map(|(id, e)| matches!(e, Element::Section(_)).then_some(*id)).unwrap();
    h.state_mut().open_sheet(Sheet::Section(view));
    h.run();
    (h, front, view)
}

/// Where the point `x` along wall `id`'s near face and `z` up it is on screen in section `view`.
fn in_view(h: &Harness<BimApp>, view: Id, id: Id, x: f64, z: f64) -> egui::Pos2 {
    let q = on_face(h, id, x, z);
    let shown = h.state().canvas.view(view).unwrap();
    let (cam, _) = bimcraft_core::render::section_camera(&h.state().session.model, view, shown).unwrap();
    let (x, y, _) = cam.project(q);
    h.state().canvas.rect.min + egui::vec2(x as f32, y as f32)
}

fn hover_px(h: &mut Harness<BimApp>, at: egui::Pos2) {
    for _ in 0..3 {
        h.hover_at(at);
        h.run();
    }
}

#[test]
fn in_a_section_a_groove_lights_and_is_picked_ahead_of_its_wall_and_delete_never_takes_the_wall() {
    let (mut h, front, view) = in_section();
    h.state_mut().set_tool(Tool::WallReveal);
    h.run();
    let q = in_view(&h, view, front, 4000.0, 1000.0);
    hover_px(&mut h, q);
    click_at(&mut h, q);
    assert_eq!(reveals(&h, front).len(), 1, "{}", h.state().status.text);
    h.state_mut().set_tool(Tool::Modify);
    h.run();
    let q = in_view(&h, view, front, 5000.0, reveals(&h, front)[0].height);
    hover_px(&mut h, q);
    assert_eq!(h.state().reveal_lit(), Some((front, 0)));
    // Tab goes on to the wall, and a click then takes the wall alone.
    h.key_press(egui::Key::Tab);
    h.run();
    assert_eq!(h.state().reveal_lit(), None);
    click_at(&mut h, q);
    assert_eq!((h.state().selection.clone(), h.state().reveal.sel), (vec![front], None));
    let off = in_view(&h, view, front, 5000.0, 2200.0);
    hover_px(&mut h, off);
    assert_eq!(h.state().reveal_lit(), None);
    hover_px(&mut h, q);
    click_at(&mut h, q);
    assert_eq!((h.state().selection.clone(), h.state().reveal.sel), (vec![front], Some((front, 0))));
    for _ in 0..2 {
        h.key_press(egui::Key::Delete);
        h.run();
    }
    assert!(reveals(&h, front).is_empty());
    assert!(h.state().session.model.wall(front).is_some(), "the wall stays");
}

#[test]
fn a_height_held_or_typed_ends_with_the_tool_and_restart_drops_it() {
    let (mut h, front, view) = in_section();
    let place = |h: &mut Harness<BimApp>, z: f64| {
        let q = in_view(h, view, front, 4000.0, z);
        hover_px(h, q);
        click_at(h, q);
        reveals(h, front).last().map_or(0.0, |r| r.height)
    };
    let near = |a: f64, b: f64| (a - b).abs() < 60.0;
    h.state_mut().set_tool(Tool::WallReveal);
    h.run();
    let z = place(&mut h, 700.0);
    assert!(near(z, 700.0), "{z}");
    // Esc, then the tool again: at the cursor, not where the last run stood.
    h.key_press(egui::Key::Escape);
    h.run();
    assert_eq!(h.state().tool, Tool::Modify);
    h.state_mut().set_tool(Tool::WallReveal);
    h.run();
    let z = place(&mut h, 1200.0);
    assert!(near(z, 1200.0), "{z}");
    press(&mut h, "Restart Wall Reveal");
    type_into(&mut h, "Height:", "1600");
    let z = place(&mut h, 2400.0);
    assert!(near(z, 1600.0), "the height typed, wherever the pointer is: {z}");
    press(&mut h, "Restart Wall Reveal");
    let z = place(&mut h, 2000.0);
    assert!(near(z, 2000.0), "{z}");
    type_into(&mut h, "Height:", "300");
    h.state_mut().set_tool(Tool::Modify);
    h.state_mut().set_tool(Tool::WallReveal);
    h.run();
    let z = place(&mut h, 2500.0);
    assert!(near(z, 2500.0), "{z}");
}

/// Screenshots of Wall: Reveal for a look (not a check), in the ribbon and the palette, light, dark and dark with a light
/// canvas: `BIMCRAFT_SHOTS=/dir cargo test -p bimcraft-ui-egui reveal_shots -- --ignored`. The front of a plain house, 24 ft
/// by 10 ft: grooves cut round it, the next one shown under the cursor, then a groove picked.
#[test]
#[ignore]
fn reveal_shots() {
    use crate::style::Profile;
    let Ok(folder) = std::env::var("BIMCRAFT_SHOTS") else { return };
    let script = r#"units {"length": "ft-in"}
wall {"points": [[0,0],[0,6096],[7315.2,6096],[7315.2,0],[0,0]], "height": 3048}
family {"name": "Channel", "category": "profile", "types": {"2 in": {}}, "profile": [{"start": [0, -25.4], "end": [38.1, -25.4]}, {"start": [38.1, -25.4], "end": [38.1, 25.4]}, {"start": [38.1, 25.4], "end": [0, 25.4]}, {"start": [0, 25.4], "end": [0, -25.4]}]}"#;
    let looks = [
        ("ribbon-light", Profile::Rev, false, false),
        ("ribbon-dark", Profile::Rev, true, false),
        ("ribbon-dark-light-canvas", Profile::Rev, true, true),
        ("palette-light", Profile::BimCraft, false, false),
        ("palette-dark", Profile::BimCraft, true, false),
    ];
    for (name, profile, dark, light_canvas) in looks {
        let mut h = software::drawn(script, profile, dark, light_canvas);
        let walls = ids(&h, "wall");
        let mut run = |command: &str, p: serde_json::Value| {
            let done = h.state_mut().session.execute(command, &p);
            assert!(done.is_ok(), "{done:?}");
        };
        run("door", json!({"wall": walls[3], "offset": 3657.6}));
        run("window", json!({"wall": walls[3], "offset": 1524, "sill": 914.4}));
        run("window", json!({"wall": walls[3], "offset": 5791.2, "sill": 914.4}));
        for k in 1..6 {
            run("wall_reveal", json!({"walls": walls, "profile": "Channel", "type": "2 in", "height": 406.4 * f64::from(k)}));
        }
        press(&mut h, "Default 3D View");
        for _ in 0..6 {
            h.run();
        }
        let save = |h: &mut Harness<BimApp>, what: &str| {
            let shot = h.render().unwrap();
            let _ = shot.save(std::path::Path::new(&folder).join(format!("reveal-{what}-{name}.png")));
        };
        // The front wall's face the camera sees.
        let q = |h: &Harness<BimApp>, z: f64| {
            let m = &h.state().session.model;
            let w = m.wall(walls[3]).unwrap();
            let p = Axis::of(w).at(4700.0, bimcraft_core::walls::faces(m, w).0);
            [p.0, p.1, z]
        };
        // In the palette with the walls selected, whose tint the strip must stand out from.
        if matches!(profile, Profile::BimCraft) {
            h.state_mut().selection = walls.clone();
        }
        h.state_mut().set_tool(Tool::WallReveal);
        let at = q(&h, 2600.0);
        hover(&mut h, at);
        save(&mut h, "placing");
        h.state_mut().set_tool(Tool::Modify);
        let at = q(&h, 2032.0);
        let at = hover(&mut h, at);
        click_at(&mut h, at);
        h.run();
        save(&mut h, "picked");
    }
    // Half-circle walls, plain and layered: grooved, they stay as smooth as uncut.
    let script = r#"type {"category": "wall", "name": "Layered", "layers": [{"function": "finish", "material": "Brick", "thickness": 100}, {"function": "structure", "material": "Concrete block", "thickness": 100}]}
wall {"points": [[0,0],[5000,0]], "arc": 180, "height": 3000}
wall {"points": [[6000,0],[11000,0]], "arc": 180, "height": 3000, "type": "Layered"}"#;
    let mut h = software::drawn(script, Profile::Rev, false, false);
    let walls = ids(&h, "wall");
    for w in &walls {
        for p in [json!({"walls": [w], "height": 1000}), json!({"walls": [w], "height": 2000, "face": "interior"})] {
            let done = h.state_mut().session.execute("wall_reveal", &p);
            assert!(done.is_ok(), "{done:?}");
        }
    }
    press(&mut h, "Default 3D View");
    for _ in 0..6 {
        h.run();
    }
    let _ = h.render().unwrap().save(std::path::Path::new(&folder).join("reveal-curved.png"));
}
