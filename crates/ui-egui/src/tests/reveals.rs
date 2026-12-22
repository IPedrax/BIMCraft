//! Wall: Reveal: placing a groove in the 3D view with a click, on one wall or on every wall selected; the groove lit and
//! picked ahead of its wall, its Properties, and Delete taking the groove and not the wall.
use super::*;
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

fn reveals(h: &Harness<BimApp>, id: Id) -> Vec<bimcraft_core::walls::sweeps::reveals::WallReveal> {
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
    // The next goes on at that height, till Restart.
    click_on(&mut h, front, 4000.0, 2000.0);
    assert_eq!(reveals(&h, front).len(), 1, "the same groove twice is refused");
    press(&mut h, "Restart Wall Reveal");
    click_on(&mut h, front, 4000.0, 2000.0);
    assert_eq!(reveals(&h, front).len(), 2);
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
    // Off the groove the wall alone is picked.
    click_on(&mut h, front, 4000.0, 2200.0);
    assert_eq!((h.state().selection.clone(), h.state().reveal.sel), (vec![front], None));
    click_on(&mut h, front, 4000.0, 1000.0);
    h.key_press(egui::Key::Delete);
    h.run();
    assert!(reveals(&h, front).is_empty());
    assert!(h.state().session.model.wall(front).is_some(), "the wall stays");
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
}
