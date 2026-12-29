//! Attach Top/Base, Join Roofs, Paint and Remove Paint in an elevation and in a section (`section.rs`).
use super::by_camera::{click_on, elevation, hover, open, px, tool};
use super::*;

/// A house under a gable roof whose ridge runs east, seen from the south, its walls short of the roof; with a small roof over
/// the south slope and one apart; its walls go round so their interior sides look out; a box standing before the house; a red material.
const HOUSE: &str = r#"wall {"points": [[0,0],[8000,0],[8000,6000],[0,6000]], "closed": true, "height": 2500}
roof {"boundary": [[-500, -500], [8500, -500], [8500, 6500], [-500, 6500]], "slope": 30, "offset": 600, "gables": [1, 3]}
roof {"boundary": [[3000, 1000], [4500, 1000], [4500, 2800], [3000, 2800]], "slope": 25, "offset": 2300, "gables": [0, 2]}
roof {"boundary": [[20000, 0], [23000, 0], [23000, 3000], [20000, 3000]]}
material {"name": "Red", "color": [220, 30, 30]}
family {"name": "Box", "category": "generic", "types": {"T": {}}, "forms": [{"profile": [[0, 0], [1000, 0], [1000, 600], [0, 600]], "to": 600}]}
component {"family": "Box", "type": "T", "at": [5500, -2000]}
elevation {"at": [4000, -6000], "facing": "south"}"#;

/// A point a third of the way up the big roof's south slope, on its top.
fn slope(h: &Harness<BimApp>, x: f64) -> [f64; 3] {
    let m = &h.state().session.model;
    let Some(Element::Roof(r)) = m.elements.get(ids(h, "roof")[0]) else { panic!() };
    let up = 1500.0;
    [x, -500.0 + up, m.roof_eave_height(r) + up * 30f64.to_radians().tan() + 300.0 / 30f64.to_radians().cos()]
}

#[test]
fn attach_takes_the_selected_wall_to_the_roof_an_elevation_shows() {
    let (mut h, view) = elevation(HOUSE);
    let (south, roof) = (ids(&h, "wall")[0], ids(&h, "roof")[0]);
    h.state_mut().selection = vec![south];
    tool(&mut h, Tool::Attach);
    assert_eq!(h.state().tool, Tool::Attach, "{}", h.state().status.text);
    // On the wall itself: nothing to attach to, said so, and the tool goes on.
    click_on(&mut h, view, [1000.0, -100.0, 1000.0]);
    assert!(h.state().status.error && h.state().status.text.starts_with("Pick a roof or a floor"), "{}", h.state().status.text);
    assert_eq!((h.state().tool.clone(), field(&h, south, "attach_top")), (Tool::Attach, Value::Null));
    let on = slope(&h, 1500.0);
    click_on(&mut h, view, on);
    assert_eq!(field(&h, south, "attach_top"), json!(roof), "{}", h.state().status.text);
    assert_eq!((h.state().tool.clone(), h.state().selection.clone()), (Tool::Modify, vec![south]));
}

#[test]
fn join_roofs_runs_the_selected_roof_into_the_one_an_elevation_shows() {
    let (mut h, view) = elevation(HOUSE);
    let [main, small, _] = ids(&h, "roof")[..] else { panic!() };
    h.state_mut().selection = vec![small];
    tool(&mut h, Tool::JoinRoofs);
    assert_eq!(h.state().tool, Tool::JoinRoofs, "{}", h.state().status.text);
    // A wall: it says why, and waits for another click.
    click_on(&mut h, view, [1000.0, -100.0, 1000.0]);
    assert!(h.state().status.error, "{}", h.state().status.text);
    assert_eq!(h.state().tool, Tool::JoinRoofs);
    let on = slope(&h, 1500.0);
    click_on(&mut h, view, on);
    assert_eq!(field(&h, small, "join"), json!(main), "{}", h.state().status.text);
    assert_eq!((h.state().tool.clone(), h.state().sheet), (Tool::Modify, Sheet::Section(view)));
}

fn painted(h: &Harness<BimApp>, id: Id) -> Value {
    field(h, id, "params")["Paint"].clone()
}

#[test]
fn paint_takes_the_face_an_elevation_shows_and_remove_paint_takes_it_off() {
    let (mut h, view) = elevation(HOUSE);
    let south = ids(&h, "wall")[0];
    h.state_mut().paint_material = "Red".into();
    tool(&mut h, Tool::Paint);
    assert_eq!((h.state().tool.clone(), h.state().sheet), (Tool::Paint, Sheet::Section(view)), "not sent to the 3D view");
    let at = [1000.0, -100.0, 1000.0];
    click_on(&mut h, view, at);
    assert_eq!(painted(&h, south), json!({"interior": "Red"}), "{}", h.state().status.text);
    // Red has no surface pattern, and an elevation draws nothing else of a material.
    assert!(!h.state().status.error && h.state().status.text.contains("a 3D view shows its color"), "{}", h.state().status.text);
    // Of a component, the face clicked alone.
    click_on(&mut h, view, [6000.0, -2300.0, 300.0]);
    let c = ids(&h, "component")[0];
    let faces = |h: &Harness<BimApp>| match h.state().session.model.elements.get(c) {
        Some(Element::Component(c)) => c.face_paint.len(),
        _ => panic!(),
    };
    assert_eq!(faces(&h), 1, "{}", h.state().status.text);
    tool(&mut h, Tool::Unpaint);
    click_on(&mut h, view, at);
    click_on(&mut h, view, [6000.0, -2300.0, 300.0]);
    assert_eq!((painted(&h, south).get("interior").cloned(), faces(&h)), (None, 0), "{}", h.state().status.text);
    // The sky has no face.
    let undo = h.state().session.history().len();
    let sky = px(&h, view, [-1500.0, 0.0, 4500.0]);
    click_at(&mut h, sky);
    assert_eq!(h.state().session.history().len(), undo);
    assert!(h.state().status.error);
}

#[test]
fn paint_from_inside_a_section_takes_the_wall_s_inner_face() {
    let (mut h, _) = elevation(HOUSE);
    let north = ids(&h, "wall")[2];
    let cut = h.state_mut().run("section", json!({"start": [-2000, 3500], "end": [10000, 3500]})).unwrap()["id"].as_u64().unwrap();
    open(&mut h, cut);
    h.state_mut().paint_material = "Red".into();
    tool(&mut h, Tool::Paint);
    let q = [4000.0, 5900.0, 1000.0];
    hover(&mut h, cut, q);
    click_on(&mut h, cut, q);
    assert_eq!(painted(&h, north), json!({"exterior": "Red"}), "{}", h.state().status.text);
}

/// Pictures for a look (not a check): `BIMCRAFT_SHOTS=/dir cargo test -p bimcraft-ui-egui pick_shots -- --ignored`.
#[test]
#[ignore]
fn pick_shots() {
    use crate::style::Profile;
    let Ok(folder) = std::env::var("BIMCRAFT_SHOTS") else { return };
    for (name, profile, dark) in [("rev-light", Profile::Rev, false), ("bimcraft-dark", Profile::BimCraft, true)] {
        let mut h = super::software::drawn(HOUSE, profile, dark, false);
        let shot = |h: &mut Harness<BimApp>, what: &str| {
            let _ = h.render().unwrap().save(std::path::Path::new(&folder).join(format!("{what}-{name}.png")));
        };
        let (view, south) = (ids(&h, "elevation")[0], ids(&h, "wall")[0]);
        open(&mut h, view);
        h.state_mut().selection = vec![south];
        tool(&mut h, Tool::Attach);
        let on = slope(&h, 1500.0);
        hover(&mut h, view, on);
        shot(&mut h, "attach-lights-the-roof");
        click_on(&mut h, view, on);
        shot(&mut h, "attached");
        // One whose pattern an elevation draws.
        let courses = json!({"name": "Courses", "target": "model", "lines": [{"angle": 0, "spacing": 200}, {"angle": 90, "spacing": 400}]});
        h.state_mut().run("fill_pattern", courses).unwrap();
        h.state_mut().run("material", json!({"name": "Brick", "surface": "Courses"})).unwrap();
        h.state_mut().paint_material = "Brick".into();
        tool(&mut h, Tool::Paint);
        click_on(&mut h, view, [1000.0, -100.0, 1000.0]);
        hover(&mut h, view, [6000.0, -2300.0, 300.0]);
        shot(&mut h, "painted");
    }
}
