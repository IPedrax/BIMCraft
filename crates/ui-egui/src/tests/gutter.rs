//! Roof: Gutter in the 3D view: the edge under the cursor (a fascia's or the roof's) lights along its length, with no
//! halftone; clicks hang the gutter on it and add eaves to it, a click on an eave that has it takes it off, and Restart
//! Gutter starts another. In plan it says where it works; it is offered under Roof in the Build panel, after Fascia.
use super::*;
use bimcraft_core::gutter::GutterOn;

const ROOF: &str = r#"family {"name": "Cornice", "category": "profile", "types": {"Small": {}}, "profile": [{"start": [0, 0], "end": [0, -200]}, {"start": [0, -200], "end": [100, -200]}, {"start": [100, -200], "end": [100, 0]}, {"start": [100, 0], "end": [0, 0]}]}
family {"name": "K Gutter", "category": "profile", "types": {"5 in": {}}, "profile": [{"start": [0, 0], "end": [0, -100]}, {"start": [0, -100], "end": [125, -100]}, {"start": [125, -100], "end": [125, 0]}, {"start": [125, 0], "end": [0, 0]}]}
type {"category": "fascia", "name": "Cornice", "profile": "Cornice", "profile_type": "Small"}
type {"category": "gutter", "name": "K 5 in", "profile": "K Gutter", "profile_type": "5 in"}
roof {"boundary": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]], "slope": 30}"#;

fn the_roof(h: &Harness<BimApp>) -> bimcraft_core::model::Roof {
    let id = ids(h, "roof")[0];
    match h.state().session.model.elements.get(id) {
        Some(bimcraft_core::model::Element::Roof(r)) => r.clone(),
        _ => panic!("no roof"),
    }
}

fn hover(h: &mut Harness<BimApp>, q: [f64; 3]) -> Pos2 {
    let at = h.state().screen3(q);
    for _ in 0..3 {
        h.hover_at(at);
        h.run();
    }
    at
}

#[test]
fn gutter_lights_the_fascia_or_eave_under_the_cursor_and_clicks_add_and_take_off_its_eaves() {
    let mut h = app(ROOF);
    let id = ids(&h, "roof")[0];
    h.state_mut().run("fascia", json!({"roof": id, "edges": [0, 1], "type": "Cornice"}));
    press(&mut h, "Default 3D View");
    h.state_mut().set_tool(Tool::Gutter);
    h.run();
    assert_eq!(h.state().gutter_type(), Some("Half Round 5 in".to_string()), "the project's first gutter type");
    h.state_mut().types.insert("gutter", "K 5 in".into());
    let z = h.state().session.model.roof_eave_height(&the_roof(&h));
    // On the south fascia's outer top edge: that edge lights, its whole length, and nothing of the gutter is drawn.
    let at = hover(&mut h, [4000.0, -100.0, z]);
    let (line, on, corner, removing) = h.state().gutter_lit().expect("the fascia's edge lit");
    assert_eq!((on, removing), (GutterOn::Fascia, false));
    assert!(corner.is_some(), "one corner of the fascia's outline");
    assert!(line.iter().all(|q| (q[1] + 100.0).abs() < 1e-6 && (q[2] - z).abs() < 1e-6), "{line:?}");
    assert!((line[0][0] - line[1][0]).abs() > 7999.0, "along the whole eave");
    let undo = h.state().session.history().len();
    click_at(&mut h, at);
    assert_eq!(h.state().session.history().len(), undo + 1, "one command");
    let g = the_roof(&h).gutters;
    assert_eq!((g.len(), g[0].edges.clone(), g[0].on), (1, vec![0], GutterOn::Fascia));
    // Still under the cursor, it doesn't at once light in the colour of one to take off.
    h.run();
    assert!(!h.state().gutter_lights());
    // The east fascia joins the same gutter.
    let at = hover(&mut h, [8100.0, 3000.0, z]);
    click_at(&mut h, at);
    let g = the_roof(&h).gutters;
    assert_eq!((g.len(), g[0].edges.clone()), (1, vec![0, 1]));
    // Back on the south fascia, which has it: it lights to say a click takes it off.
    let at = hover(&mut h, [4000.0, -100.0, z]);
    assert_eq!(h.state().gutter_lit().map(|g| g.3), Some(true), "it says it would take it off");
    assert!(h.state().gutter_lights());
    click_at(&mut h, at);
    assert_eq!(the_roof(&h).gutters[0].edges, vec![1]);
    // The north eave has no fascia: the roof's edge at its underside lights, and after Restart Gutter the click hangs a new
    // gutter on it.
    press(&mut h, "Restart Gutter");
    let at = hover(&mut h, [4000.0, 6000.0, z]);
    let (line, on, corner, _) = h.state().gutter_lit().expect("the roof's edge lit");
    assert_eq!((on, corner), (GutterOn::Bottom, None));
    assert!(line.iter().all(|q| (q[1] - 6000.0).abs() < 1e-6 && (q[2] - z).abs() < 1e-6), "{line:?}");
    click_at(&mut h, at);
    let g = the_roof(&h).gutters;
    assert_eq!(g.len(), 2);
    assert_eq!((g[1].edges.clone(), g[1].on), (vec![2], GutterOn::Bottom));
}

#[test]
fn gutter_places_the_type_the_type_selector_picks_and_edit_type_sets_its_profile_and_material() {
    // As Revit: the gutter type holds the profile and the material; the Type Selector picks it, and the Options Bar has no
    // profile of its own.
    let script = format!(
        "{ROOF}\n{}",
        r#"family {"name": "Half Round", "category": "profile", "types": {"6 in": {}}, "profile": [{"start": [0, 0], "end": [0, -76]}, {"start": [0, -76], "end": [152, -76]}, {"start": [152, -76], "end": [152, 0]}, {"start": [152, 0], "end": [0, 0]}]}
type {"category": "gutter", "name": "Half Round 6 in", "profile": "Half Round", "profile_type": "6 in"}"#
    );
    let mut h = app(&script);
    press(&mut h, "Default 3D View");
    h.state_mut().set_tool(Tool::Gutter);
    h.run();
    assert!(h.query_by_label("Profile:").is_none(), "no Profile on the Options Bar");
    press(&mut h, "Type Selector");
    press(&mut h, "Half Round 6 in");
    assert_eq!(h.state().gutter_type(), Some("Half Round 6 in".to_string()));
    let z = h.state().session.model.roof_eave_height(&the_roof(&h));
    let at = hover(&mut h, [4000.0, 0.0, z]);
    click_at(&mut h, at);
    assert_eq!(the_roof(&h).gutters[0].type_name, "Half Round 6 in");
    // Edit Type: its Profile and Material, as Revit's Gutter Type Properties.
    press(&mut h, "Edit Type");
    assert!(h.query_by_label("Profile").is_some() && h.query_by_label("Material").is_some(), "the type's Profile and Material");
    let d = h.state_mut().type_dialog.as_mut().expect("Type Properties");
    d.fascia_profile = Some(Some(bimcraft_core::family::profile::Choice::new("K Gutter", "5 in")));
    press(&mut h, "OK");
    let t = &h.state().session.model.types.gutter["Half Round 6 in"];
    assert_eq!((t.profile.as_str(), t.profile_type.as_str()), ("K Gutter", "5 in"), "{}", h.state().status.text);
}

#[test]
fn a_click_on_a_gutter_selects_it_with_its_properties_and_delete_takes_it_alone() {
    let mut h = wide(ROOF);
    let id = ids(&h, "roof")[0];
    h.state_mut().run("gutter", json!({"roof": id, "edges": [0], "type": "K 5 in"}));
    press(&mut h, "Default 3D View");
    // The middle of its outer face, 125 out from the eave.
    let z = h.state().session.model.roof_eave_height(&the_roof(&h));
    let at = hover(&mut h, [4000.0, -125.0, z - 50.0]);
    // What a click would take is what lights and what the status bar names.
    assert_eq!(h.state().gutter_hovered(), Some((id, 0)));
    assert!(h.query_by_label(&format!("Gutter of Roof {id}")).is_some());
    click_at(&mut h, at);
    assert_eq!((h.state().selection.clone(), h.state().gutter_selected()), (vec![id], Some((id, 0))), "the gutter, not only the roof");
    assert!(!h.state().lit_in_3d().contains(&id), "the roof isn't lit");
    assert_eq!(h.state().context().as_deref(), Some("Modify | Gutters"));
    for label in ["Flip About Vertical Axis", "Vertical Profile Offset", "Horizontal Profile Offset", "Angle", "Length", "Mark"] {
        assert!(h.query_by_label(label).is_some(), "{label}");
    }
    for label in ["No Slope", "Defines Slope", "Edit Boundary", "Edit roof pitches"] {
        assert!(h.query_by_label(label).is_none(), "{label}");
    }
    press(&mut h, "Flip About Vertical Axis");
    assert!(the_roof(&h).gutters[0].flip);
    // Its type is picked from the card every element's is, and with no material the type says whose look it has.
    let was = the_roof(&h).gutters[0].type_name.clone();
    press(&mut h, "Type Selector");
    press(&mut h, "Half Round 5 in");
    assert_eq!(the_roof(&h).gutters[0].type_name, "Half Round 5 in");
    h.state_mut().run("gutter_modify", json!({"roof": id, "gutter": 0, "type": was}));
    h.run();
    press(&mut h, "Edit Type");
    let material = |h: &Harness<BimApp>| h.get_by_role_and_label(Role::ComboBox, "Material").value();
    assert_eq!(material(&h).as_deref(), Some("As its roof"));
    press(&mut h, "OK");
    let ty = h.state().session.model.types.gutter[&was].clone();
    assert!(ty.material.is_empty(), "{ty:?}");
    // Its downspout goes with it, and a note says so.
    h.state_mut().run("downspout", json!({"roof": id, "at": [4000, 0]}));
    assert_eq!(ids(&h, "downspout").len(), 1);
    key(&mut h, Key::Delete);
    assert!(the_roof(&h).gutters.is_empty() && ids(&h, "downspout").is_empty());
    assert_eq!(h.state().status.text, "Downspouts deleted with their gutter: 1");
    // A second Delete has nothing to take: not the roof; and Undo brings the gutter back with nothing picked.
    assert!(h.state().selection.is_empty());
    key(&mut h, Key::Delete);
    assert!(h.state().session.model.elements.get(id).is_some(), "the roof kept");
    h.state_mut().run("undo", json!({}));
    h.run();
    assert!(h.state().selection.is_empty() && the_roof(&h).gutters.len() == 1);
    h.state_mut().run("gutter_remove", json!({"roof": id, "gutter": 0}));
    // The roof itself picked is lit, with no gutter picked.
    h.state_mut().run("gutter", json!({"roof": id, "edges": [0], "type": "K 5 in"}));
    h.state_mut().selection = vec![id];
    h.run();
    assert!(h.state().gutter_selected().is_none() && h.state().lit_in_3d().contains(&id));
}

#[test]
fn in_a_project_with_no_gutter_type_the_first_click_brings_the_starters_and_hangs_the_first() {
    let mut h = wide(ROOF);
    let mut m = (*h.state().session.model).clone();
    m.types.gutter.clear();
    h.state_mut().session.reset(m, None);
    press(&mut h, "Default 3D View");
    h.state_mut().set_tool(Tool::Gutter);
    h.run();
    let z = h.state().session.model.roof_eave_height(&the_roof(&h));
    let before = h.state().session.history().len();
    let at = hover(&mut h, [4000.0, 0.0, z]);
    assert!(h.state().gutter_lit().is_some());
    click_at(&mut h, at);
    assert_eq!(the_roof(&h).gutters[0].type_name, "Half Round 5 in", "{}", h.state().status.text);
    assert_eq!(h.state().session.model.types.gutter.len(), 4);
    assert_eq!(h.state().session.history().len(), before + 1, "one step to undo");
}

#[test]
fn gutter_is_listed_under_roof_and_says_where_it_works_in_plan() {
    let mut h = bimcraft(ROOF);
    press(&mut h, "Roof: Gutter");
    assert_eq!(h.state().tool, Tool::Gutter);
    click(&mut h, P2(4000.0, 0.0));
    assert!(h.state().status.text.contains("3D"), "{}", h.state().status.text);
    assert!(the_roof(&h).gutters.is_empty());
}

/// Screenshots of Roof: Gutter for a look (not a check), in Rev and BIMCraft, light and dark and Dark UI with a Light Canvas:
/// `BIMCRAFT_SHOTS=/dir cargo test -p bimcraft-ui-egui gutter_shots -- --ignored`.
#[test]
#[ignore]
fn gutter_shots() {
    use crate::style::Profile;
    let Ok(folder) = std::env::var("BIMCRAFT_SHOTS") else { return };
    let script = r#"wall {"points": [[0,0],[8000,0],[8000,6000],[0,6000],[0,0]], "height": 3000}
family {"name": "Cornice", "category": "profile", "types": {"Classical": {}}, "profile": [{"start": [40, 0], "end": [40, -50]}, {"start": [40, -50], "end": [25, -80]}, {"start": [25, -80], "end": [25, -220]}, {"start": [25, -220], "end": [-250, -220]}, {"start": [-250, -220], "end": [-250, -200]}, {"start": [-250, -200], "end": [-20, -200]}, {"start": [-20, -200], "end": [-20, 0]}, {"start": [-20, 0], "end": [40, 0]}]}
family {"name": "K Gutter", "category": "profile", "types": {"5 in": {}}, "profile": [{"start": [0, -10], "end": [0, -110]}, {"start": [0, -110], "end": [80, -110]}, {"start": [80, -110], "end": [110, -80]}, {"start": [110, -80], "end": [100, -60]}, {"start": [100, -60], "end": [125, -30]}, {"start": [125, -30], "end": [127, 0]}, {"start": [127, 0], "end": [120, 0]}, {"start": [120, 0], "end": [118, -30]}, {"start": [118, -30], "end": [92, -60]}, {"start": [92, -60], "end": [102, -80]}, {"start": [102, -80], "end": [77, -102]}, {"start": [77, -102], "end": [8, -102]}, {"start": [8, -102], "end": [8, -10]}, {"start": [8, -10], "end": [0, -10]}]}
material {"name": "Trim White", "color": [240, 240, 236]}
type {"category": "fascia", "name": "Cornice", "profile": "Cornice", "profile_type": "Classical", "material": "Trim White"}
type {"category": "gutter", "name": "K 5 in Copper", "profile": "K Gutter", "profile_type": "5 in", "material": "Copper"}
roof {"boundary": [[-600, -600], [8600, -600], [8600, 6600], [-600, 6600]], "slope": 35}"#;
    let looks = [
        ("rev-light", Profile::Rev, false, false),
        ("rev-dark", Profile::Rev, true, false),
        ("bimcraft-dark", Profile::BimCraft, true, false),
        ("bimcraft-dark-light-canvas", Profile::BimCraft, true, true),
        ("bimcraft-light", Profile::BimCraft, false, false),
    ];
    for (name, profile, dark, light_canvas) in looks {
        let mut h = super::software::drawn(script, profile, dark, light_canvas);
        let id = ids(&h, "roof")[0];
        h.state_mut().run("fascia", json!({"roof": id, "type": "Cornice"}));
        press(&mut h, "Default 3D View");
        for _ in 0..4 {
            h.run();
        }
        h.state_mut().set_tool(Tool::Gutter);
        h.run();
        let z = h.state().session.model.roof_eave_height(&the_roof(&h));
        // On the cornice's outer top edge, 40 out from the roof's.
        for q in [[4000.0, -640.0, z], [8640.0, 3000.0, z]] {
            let at = hover(&mut h, q);
            click_at(&mut h, at);
        }
        // The types paint them so the close-up tells them apart: the cornice white, the gutter copper.
        hover(&mut h, [-640.0, 3000.0, z]);
        let shot = h.render().unwrap();
        let _ = shot.save(std::path::Path::new(&folder).join(format!("gutter-{name}.png")));
        if let Some(cam) = h.state().orbit.camera {
            h.state_mut().orbit.camera =
                Some(bimcraft_core::view3d::Camera { target: [8600.0, -600.0, z - 100.0], scale: cam.scale * 7.0, elevation: 12.0, ..cam });
        }
        hover(&mut h, [8640.0, 3000.0, z]);
        let shot = h.render().unwrap();
        let _ = shot.save(std::path::Path::new(&folder).join(format!("gutter-corner-{name}.png")));
        // One picked: its Properties, and its type's with no material of its own.
        h.state_mut().set_tool(Tool::Modify);
        h.state_mut().run("type", json!({"category": "gutter", "name": "Half Round 5 in", "material": ""}));
        h.state_mut().selection = vec![id];
        h.state_mut().gutter_sel = Some((id, 0));
        h.run();
        let shot = h.render().unwrap();
        let _ = shot.save(std::path::Path::new(&folder).join(format!("gutter-picked-{name}.png")));
        press(&mut h, "Edit Type");
        let shot = h.render().unwrap();
        let _ = shot.save(std::path::Path::new(&folder).join(format!("gutter-type-{name}.png")));
    }
}

#[test]
fn a_click_on_white_space_finishes_place_gutter_and_the_first_esc_ends_the_gutter() {
    let mut h = app(ROOF);
    press(&mut h, "Default 3D View");
    h.state_mut().set_tool(Tool::Gutter);
    h.run();
    let z = h.state().session.model.roof_eave_height(&the_roof(&h));
    let at = hover(&mut h, [4000.0, 0.0, z]);
    click_at(&mut h, at);
    // The first Esc ends the gutter and keeps the tool: the next eave starts another.
    key(&mut h, Key::Escape);
    assert_eq!(h.state().tool, Tool::Gutter);
    let at = hover(&mut h, [8000.0, 3000.0, z]);
    click_at(&mut h, at);
    assert_eq!(the_roof(&h).gutters.len(), 2, "two gutters");
    // White space: the tool is finished, with no error and nothing changed.
    let undo = h.state().session.history().len();
    let empty = h.state().view_rect.left_center() + egui::vec2(12.0, 0.0);
    for _ in 0..3 {
        h.hover_at(empty);
        h.run();
    }
    assert!(h.state().gutter_lit().is_none());
    click_at(&mut h, empty);
    assert_eq!(h.state().tool, Tool::Modify);
    assert!(h.state().status.text.is_empty(), "{:?}", h.state().status.text);
    assert_eq!(h.state().session.history().len(), undo);
}
