//! Door, Window and Place on Face in an elevation and in a section (`orbit/openings.rs`, `orbit/by_camera.rs`).
use super::by_camera::{click_on, elevation, hover, open, tool};
use super::*;
use bimcraft_core::model::Opening;

/// A house 8 x 6 m of two stories in walls 6 m tall, seen from the south, Level 2 at 3 m.
const TALL: &str = r#"wall {"points": [[0,0],[8000,0],[8000,6000],[0,6000]], "closed": true, "height": 6000}
elevation {"at": [4000, -4000], "facing": "south"}"#;

fn placed(h: &Harness<BimApp>, cat: &str) -> Vec<Opening> {
    let m = &h.state().session.model;
    ids(h, cat)
        .into_iter()
        .map(|id| match m.elements.get(id) {
            Some(Element::Door(o) | Element::Window(o)) => o.clone(),
            _ => panic!(),
        })
        .collect()
}

fn height(h: &Harness<BimApp>, o: &Opening) -> f64 {
    h.state().session.model.opening_type(&Element::Window(o.clone())).unwrap().height
}

/// The height Level 2 is at: what a sill on it is measured from.
fn level_2(h: &Harness<BimApp>) -> f64 {
    h.state().session.model.levels()[1].1.elevation
}

#[test]
fn a_window_goes_where_the_cursor_is_on_a_wall_that_faces_the_elevation() {
    let (mut h, view) = elevation(TALL);
    let south = ids(&h, "wall")[0];
    shortcut(&mut h, "WN");
    assert!(!h.state().status.error, "{}", h.state().status.text);
    hover(&mut h, view, [2000.0, -100.0, 1900.0]);
    assert!(h.state().opening_ghost().is_some(), "its shadow");
    assert!(ids(&h, "window").is_empty(), "and nothing yet");
    let undo = h.state().session.history().len();
    click_on(&mut h, view, [2000.0, -100.0, 1900.0]);
    let [w] = &placed(&h, "window")[..] else { panic!("{}", h.state().status.text) };
    assert_eq!(h.state().session.history().len(), undo + 1);
    let m = &h.state().session.model;
    assert_eq!(m.elements.id(w.host), Some(south), "the near wall, not the far one behind it");
    assert!((w.offset - 2000.0).abs() < 20.0, "{}", w.offset);
    let middle = w.sill + height(&h, w) / 2.0;
    assert!((middle - 1900.0).abs() < 20.0, "about the cursor: {middle}");
    assert_eq!(w.sill % 10.0, 0.0, "a round sill: {}", w.sill);
    assert_eq!((h.state().tool.clone(), h.state().sheet), (Tool::Window, Sheet::Section(view)), "the tool goes on");
}

#[test]
fn a_click_far_off_every_wall_places_nothing_and_one_just_off_it_does() {
    let (mut h, view) = elevation(TALL);
    shortcut(&mut h, "WN");
    let on = hover(&mut h, view, [2000.0, -100.0, 1900.0]);
    // Well below the ground, with the pointer on the wall just before.
    let below = super::by_camera::px(&h, view, [2000.0, -100.0, -1500.0]);
    for at in [on, below] {
        h.hover_at(at);
        h.run();
    }
    assert!(h.state().opening_ghost().is_none(), "its shadow goes");
    click_at(&mut h, below);
    assert!(ids(&h, "window").is_empty());
    assert!(h.state().status.error && h.state().status.text.starts_with("Click a wall"), "{}", h.state().status.text);
    // By the top of the wall, a few pixels over it.
    let top = hover(&mut h, view, [5000.0, -100.0, 5950.0]);
    let over = super::by_camera::px(&h, view, [5000.0, -100.0, 6000.0]) - egui::vec2(0.0, 4.0);
    for at in [top, over] {
        h.hover_at(at);
        h.run();
    }
    click_at(&mut h, over);
    assert_eq!(ids(&h, "window").len(), 1, "{}", h.state().status.text);
}

#[test]
fn a_window_places_in_an_elevation_with_a_3d_view_beside_it() {
    for first_3d in [false, true] {
        let (mut h, view) = elevation(TALL);
        let elevation = Sheet::Section(view);
        h.state_mut().open_sheet(Sheet::View3D);
        h.run();
        open(&mut h, view);
        h.state_mut().views = if first_3d { vec![Sheet::View3D, elevation] } else { vec![elevation, Sheet::View3D] };
        h.state_mut().tile_views();
        for _ in 0..4 {
            h.run();
        }
        shortcut(&mut h, "WN");
        let at = [2000.0, -100.0, 1900.0];
        hover(&mut h, view, at);
        assert!(h.state().opening_ghost().is_some(), "its shadow, the 3D view first: {first_3d}");
        click_on(&mut h, view, at);
        assert_eq!(ids(&h, "window").len(), 1, "{}", h.state().status.text);
    }
}

#[test]
fn a_window_lines_up_with_its_neighbours_head_and_with_its_types_sill() {
    let (mut h, view) = elevation(TALL);
    let south = ids(&h, "wall")[0];
    h.state_mut().run("window", json!({"wall": south, "offset": 1500, "sill": 1237})).unwrap();
    let first = placed(&h, "window")[0].clone();
    let tall = height(&h, &first);
    shortcut(&mut h, "WN");
    // A little off it: level with it, to the millimetre.
    hover(&mut h, view, [5000.0, -100.0, 1237.0 + tall / 2.0 + 30.0]);
    assert!(h.state().opening_stand().unwrap().with.is_some(), "a line to its neighbour");
    click_on(&mut h, view, [5000.0, -100.0, 1237.0 + tall / 2.0 + 30.0]);
    assert_eq!(placed(&h, "window")[1].sill, 1237.0);
    // Near its type's sill above Level 2, that.
    let (up, usual) = (level_2(&h), {
        let p = json!({"wall": south, "offset": 7000});
        let Ok(Element::Window(o)) = bimcraft_core::opening_of(&h.state().session.model, &p, false) else { panic!() };
        o.sill
    });
    click_on(&mut h, view, [6700.0, -100.0, up + usual + tall / 2.0 + 30.0]);
    let last = placed(&h, "window")[2].clone();
    assert!((last.sill - up - usual).abs() < 1e-6, "{} is {usual} above {up}", last.sill);
    let e = Element::Window(last);
    let m = &h.state().session.model;
    assert_eq!(m.opening_level(&e), Some(m.guid(m.levels()[1].0)), "on Level 2");
}

#[test]
fn a_window_on_the_far_side_of_the_house_lines_nothing_up() {
    let (mut h, view) = elevation(TALL);
    let north = ids(&h, "wall")[2];
    h.state_mut().run("window", json!({"wall": north, "offset": 1500, "sill": 1237})).unwrap();
    let tall = height(&h, &placed(&h, "window")[0]);
    shortcut(&mut h, "WN");
    hover(&mut h, view, [3000.0, -100.0, 1237.0 + tall / 2.0]);
    assert!(h.state().opening_stand().unwrap().with.is_none());
}

#[test]
fn a_door_stands_on_the_story_under_the_cursor() {
    let (mut h, view) = elevation(TALL);
    shortcut(&mut h, "DR");
    click_on(&mut h, view, [2000.0, -100.0, 1700.0]);
    let up = level_2(&h);
    click_on(&mut h, view, [6000.0, -100.0, up + 1000.0]);
    let doors = placed(&h, "door");
    assert_eq!(doors.iter().map(|d| d.sill).collect::<Vec<_>>(), [0.0, up], "{}", h.state().status.text);
}

#[test]
fn a_wall_cut_across_takes_no_opening_and_says_why() {
    let (mut h, _) = elevation(TALL);
    let cut = h.state_mut().run("section", json!({"start": [-2000, 3000], "end": [10000, 3000]})).unwrap()["id"].as_u64().unwrap();
    open(&mut h, cut);
    shortcut(&mut h, "WN");
    // The west wall, cut across.
    click_on(&mut h, cut, [0.0, 3000.0, 1500.0]);
    assert!(ids(&h, "window").is_empty());
    assert!(h.state().status.error && h.state().status.text.contains("doesn't face this view"), "{}", h.state().status.text);
    assert_eq!(h.state().tool, Tool::Window);
    // The north wall, seen from inside.
    click_on(&mut h, cut, [4000.0, 5900.0, 1500.0]);
    let m = &h.state().session.model;
    assert_eq!(placed(&h, "window").iter().map(|w| m.elements.id(w.host)).collect::<Vec<_>>(), [Some(ids(&h, "wall")[2])]);
}

#[test]
fn space_flips_what_is_placed_in_an_elevation() {
    let (mut h, view) = elevation(TALL);
    shortcut(&mut h, "WN");
    let at = [2000.0, -100.0, 1900.0];
    hover(&mut h, view, at);
    h.key_press(Key::Space);
    h.run();
    click_on(&mut h, view, at);
    click_on(&mut h, view, [6000.0, -100.0, 1900.0]);
    let w = placed(&h, "window");
    assert_ne!(w[0].flip_facing, w[1].flip_facing, "the first turned over, the next as placed");
}

#[test]
fn place_on_face_puts_a_family_on_the_wall_an_elevation_shows() {
    let sign = r#"family {"name": "Sign", "types": {"A": {}}, "options": {"work_plane_based": true, "always_vertical": false}, "forms": [{"profile": [[0, 0], [600, 0], [600, 600], [0, 600]], "to": 50}]}"#;
    let (mut h, view) = elevation(&format!("{TALL}\n{sign}"));
    h.state_mut().component = Some(("Sign".into(), "A".into()));
    tool(&mut h, Tool::Component);
    let at = [3000.0, -100.0, 2000.0];
    click_on(&mut h, view, at);
    assert!(ids(&h, "component").is_empty());
    assert!(h.state().status.text.contains("Place on Face"), "says how: {}", h.state().status.text);
    press(&mut h, "Place on Face");
    click_on(&mut h, view, at);
    let c = *ids(&h, "component").last().unwrap_or_else(|| panic!("nothing placed: {}", h.state().status.text));
    assert!(field(&h, c, "work_plane").as_str().is_some_and(|p| p.starts_with("Wall : Generic - 200mm : ")));
    assert!((field(&h, c, "at")[1].as_f64().unwrap() + 100.0).abs() < 1.0, "on its outer face");
    assert!((field(&h, c, "offset").as_f64().unwrap() - 2000.0).abs() < 20.0, "where it was clicked");
    // Off everything: nothing placed, said so.
    click_on(&mut h, view, [9500.0, -100.0, 2000.0]);
    assert_eq!(ids(&h, "component").len(), 1);
    assert!(h.state().status.error);
}

/// Pictures for a look (not a check): `BIMCRAFT_SHOTS=/dir cargo test -p bimcraft-ui-egui opening_shots -- --ignored`.
#[test]
#[ignore]
fn opening_shots() {
    use crate::style::Profile;
    let Ok(folder) = std::env::var("BIMCRAFT_SHOTS") else { return };
    let looks = [
        ("rev-light", Profile::Rev, false, false),
        ("rev-dark", Profile::Rev, true, false),
        ("bimcraft-dark", Profile::BimCraft, true, false),
        ("bimcraft-light", Profile::BimCraft, false, false),
    ];
    for (name, profile, dark, light_canvas) in looks {
        let mut h = super::software::drawn(TALL, profile, dark, light_canvas);
        let shot = |h: &mut Harness<BimApp>, what: &str| {
            let _ = h.render().unwrap().save(std::path::Path::new(&folder).join(format!("{what}-{name}.png")));
        };
        let (view, south) = (ids(&h, "elevation")[0], ids(&h, "wall")[0]);
        h.state_mut().run("window", json!({"wall": south, "offset": 1500, "sill": 900})).unwrap();
        h.state_mut().run("door", json!({"wall": south, "offset": 4000})).unwrap();
        open(&mut h, view);
        shortcut(&mut h, "WN");
        let tall = height(&h, &placed(&h, "window")[0]);
        hover(&mut h, view, [6300.0, -100.0, 900.0 + tall / 2.0 + 20.0]);
        shot(&mut h, "window-level-with-its-neighbour");
        shortcut(&mut h, "DR");
        let up = level_2(&h);
        hover(&mut h, view, [4000.0, -100.0, up + 1000.0]);
        shot(&mut h, "door-on-level-2");
    }
}
