//! Roof: Fascia in the 3D view: the eave's line under the cursor lights along the whole eave, no halftone; clicks add eaves to
//! the roof's fascia of that profile, which mitres at the corner, and a click on an eave that has it takes it off. In plan it
//! says where it works; it is offered under Roof in the Build panel.
use super::*;
use bimcraft_core::fascia::FasciaAt;

const ROOF: &str = r#"family {"name": "Cornice", "category": "profile", "types": {"Small": {}}, "profile": [{"start": [0, 0], "end": [0, -200]}, {"start": [0, -200], "end": [100, -200]}, {"start": [100, -200], "end": [100, 0]}, {"start": [100, 0], "end": [0, 0]}]}
type {"category": "fascia", "name": "Cornice", "profile": "Cornice", "profile_type": "Small"}
roof {"boundary": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]], "slope": 30}"#;

fn the_roof(h: &Harness<BimApp>) -> (Id, bimcraft_core::model::Roof) {
    let id = ids(h, "roof")[0];
    match h.state().session.model.elements.get(id) {
        Some(bimcraft_core::model::Element::Roof(r)) => (id, r.clone()),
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
fn fascia_lights_the_eave_under_the_cursor_and_clicks_add_and_take_off_its_eaves() {
    let mut h = app(ROOF);
    press(&mut h, "Default 3D View");
    h.state_mut().set_tool(Tool::Fascia);
    h.run();
    assert_eq!(h.state().fascia_type(), Some("Cornice".to_string()));
    let (id, r) = the_roof(&h);
    let z = h.state().session.model.roof_eave_height(&r);
    // The south eave: its underside lights along the whole eave, from corner to corner.
    let at = hover(&mut h, [4000.0, 0.0, z]);
    let (line, on, removing) = h.state().fascia_lit().expect("the eave lit");
    assert!(!removing && on == FasciaAt::Bottom);
    let mut xs = [line[0][0], line[1][0]];
    xs.sort_by(f64::total_cmp);
    assert_eq!((xs, line[0][1], line[0][2]), ([0.0, 8000.0], 0.0, z), "the whole eave, at the deck's underside");
    let undo = h.state().session.history().len();
    click_at(&mut h, at);
    assert_eq!(h.state().session.history().len(), undo + 1, "one command");
    assert_eq!(the_roof(&h).1.fascias.len(), 1);
    assert_eq!(the_roof(&h).1.fascias[0].edges, vec![0]);
    // The east eave joins the same fascia, mitred at the corner.
    let at = hover(&mut h, [8000.0, 3000.0, z]);
    click_at(&mut h, at);
    let f = the_roof(&h).1.fascias;
    assert_eq!((f.len(), f[0].edges.clone()), (1, vec![0, 1]));
    // Back on the south eave, which has it: a click takes it off.
    let at = hover(&mut h, [4000.0, 0.0, z]);
    assert_eq!(h.state().fascia_lit().map(|g| g.2), Some(true), "it says it would take it off");
    click_at(&mut h, at);
    assert_eq!(the_roof(&h).1.fascias[0].edges, vec![1]);
    let _ = id;
}

#[test]
fn restart_fascia_starts_a_new_fascia_and_later_clicks_go_on_with_it() {
    let mut h = app(ROOF);
    press(&mut h, "Default 3D View");
    h.state_mut().set_tool(Tool::Fascia);
    h.run();
    let (_, r) = the_roof(&h);
    let z = h.state().session.model.roof_eave_height(&r);
    let at = hover(&mut h, [4000.0, 0.0, z]);
    click_at(&mut h, at);
    // As Revit's Restart Fascia, on the Placement panel: the click after it starts a fascia of its own.
    press(&mut h, "Restart Fascia");
    let at = hover(&mut h, [8000.0, 3000.0, z]);
    assert_eq!(h.state().fascia_lit().map(|g| g.2), Some(false), "it adds");
    click_at(&mut h, at);
    let f = the_roof(&h).1.fascias;
    assert_eq!(f.iter().map(|f| f.edges.clone()).collect::<Vec<_>>(), vec![vec![0], vec![1]], "two fascias");
    // The click after that goes on with the new one, not the roof's first.
    let at = hover(&mut h, [4000.0, 6000.0, z]);
    click_at(&mut h, at);
    let f = the_roof(&h).1.fascias;
    assert_eq!(f.iter().map(|f| f.edges.clone()).collect::<Vec<_>>(), vec![vec![0], vec![1, 2]]);
    // An eave of the first, clicked, is taken off the fascia that has it.
    let at = hover(&mut h, [4000.0, 0.0, z]);
    assert_eq!(h.state().fascia_lit().map(|g| g.2), Some(true));
    click_at(&mut h, at);
    let f = the_roof(&h).1.fascias;
    assert_eq!(f.iter().map(|f| f.edges.clone()).collect::<Vec<_>>(), vec![vec![1, 2]]);
}

#[test]
fn fascia_lights_the_roofs_top_or_bottom_edge_nearest_the_cursor_and_hangs_from_it() {
    // As Revit: a roof's eave has two edges to pick, its underside and its top; the one nearest the cursor lights.
    let mut h = app(ROOF);
    press(&mut h, "Default 3D View");
    h.state_mut().set_tool(Tool::Fascia);
    h.run();
    let (_, r) = the_roof(&h);
    let m = h.state().session.model.clone();
    let z = m.roof_eave_height(&r);
    let up = m.types.roof.get(&r.type_name).map_or(0.0, |t| t.thickness) / 30f64.to_radians().cos();
    for (k, on) in [(0.0, FasciaAt::Bottom), (1.0, FasciaAt::Top)] {
        let at = hover(&mut h, [4000.0, 0.0, z + k * up]);
        let (line, lit, _) = h.state().fascia_lit().expect("an edge lit");
        assert_eq!(lit, on, "{k}");
        assert!((line[0][2] - z - k * up).abs() < 1e-6, "{k}: {line:?}");
        if on == FasciaAt::Top {
            click_at(&mut h, at);
            let f = the_roof(&h).1.fascias;
            assert_eq!(f.iter().map(|f| f.at).collect::<Vec<_>>(), vec![FasciaAt::Top], "hung from the top edge");
        }
    }
}

#[test]
fn fascia_places_the_type_the_type_selector_picks_and_edit_type_sets_its_profile_and_material() {
    // As Revit: the fascia type holds the profile and the material; the Type Selector picks it, and the Options Bar has no
    // profile of its own.
    let script = format!(
        "{ROOF}\n{}",
        r#"family {"name": "Board", "category": "profile", "types": {"1x8": {}}, "profile": [{"start": [0, 0], "end": [0, -184]}, {"start": [0, -184], "end": [19, -184]}, {"start": [19, -184], "end": [19, 0]}, {"start": [19, 0], "end": [0, 0]}]}
type {"category": "fascia", "name": "Board 1x8", "profile": "Board", "profile_type": "1x8"}"#
    );
    let mut h = app(&script);
    press(&mut h, "Default 3D View");
    h.state_mut().set_tool(Tool::Fascia);
    h.run();
    assert!(h.query_by_label("Profile:").is_none(), "no Profile on the Options Bar");
    press(&mut h, "Type Selector");
    press(&mut h, "Board 1x8");
    assert_eq!(h.state().fascia_type(), Some("Board 1x8".to_string()));
    let (_, r) = the_roof(&h);
    let z = h.state().session.model.roof_eave_height(&r);
    let at = hover(&mut h, [4000.0, 0.0, z]);
    click_at(&mut h, at);
    assert_eq!(the_roof(&h).1.fascias[0].type_name, "Board 1x8");
    // Edit Type: its Profile and Material, as Revit's Fascia Type Properties.
    press(&mut h, "Edit Type");
    assert!(h.query_by_label("Profile").is_some() && h.query_by_label("Material").is_some(), "the type's Profile and Material");
    let d = h.state_mut().type_dialog.as_mut().expect("Type Properties");
    d.fascia_profile = Some("Cornice : Small".into());
    press(&mut h, "OK");
    let t = &h.state().session.model.types.fascia["Board 1x8"];
    assert_eq!((t.profile.as_str(), t.profile_type.as_str()), ("Cornice", "Small"), "{}", h.state().status.text);
}

#[test]
fn fascia_is_listed_under_roof_and_says_where_it_works_in_plan() {
    let mut h = bimcraft(ROOF);
    press(&mut h, "Roof: Fascia");
    assert_eq!(h.state().tool, Tool::Fascia);
    click(&mut h, P2(4000.0, 0.0));
    assert!(h.state().status.text.contains("3D"), "{}", h.state().status.text);
    assert!(the_roof(&h).1.fascias.is_empty());
}

/// Screenshots of Roof: Fascia for a look (not a check), in Rev and BIMCraft, light and dark and Dark UI with a Light Canvas:
/// `BIMCRAFT_SHOTS=/dir cargo test -p bimcraft-ui-egui fascia_shots -- --ignored`.
#[test]
#[ignore]
fn fascia_shots() {
    use crate::style::Profile;
    let Ok(folder) = std::env::var("BIMCRAFT_SHOTS") else { return };
    let script = r#"wall {"points": [[0,0],[8000,0],[8000,6000],[0,6000],[0,0]], "height": 3000}
family {"name": "Cornice", "category": "profile", "types": {"Classical": {}}, "profile": [{"start": [40, 0], "end": [40, -50]}, {"start": [40, -50], "end": [25, -80]}, {"start": [25, -80], "end": [25, -220]}, {"start": [25, -220], "end": [-250, -220]}, {"start": [-250, -220], "end": [-250, -200]}, {"start": [-250, -200], "end": [-20, -200]}, {"start": [-20, -200], "end": [-20, 0]}, {"start": [-20, 0], "end": [40, 0]}]}
type {"category": "fascia", "name": "Cornice", "profile": "Cornice", "profile_type": "Classical"}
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
        press(&mut h, "Default 3D View");
        for _ in 0..4 {
            h.run();
        }
        h.state_mut().set_tool(Tool::Fascia);
        h.run();
        let (_, r) = the_roof(&h);
        let z = h.state().session.model.roof_eave_height(&r);
        for q in [[4000.0, -600.0, z], [8600.0, 3000.0, z]] {
            let at = hover(&mut h, q);
            click_at(&mut h, at);
        }
        hover(&mut h, [-600.0, 3000.0, z]);
        let shot = h.render().unwrap();
        let _ = shot.save(std::path::Path::new(&folder).join(format!("fascia-{name}.png")));
        // Close up at the south-east corner, a little from below: the two eaves' fascias mitred under the deck.
        if let Some(cam) = h.state().orbit.camera {
            h.state_mut().orbit.camera =
                Some(bimcraft_core::view3d::Camera { target: [8600.0, -600.0, z - 150.0], scale: cam.scale * 5.0, elevation: 12.0, ..cam });
        }
        hover(&mut h, [8600.0, 3000.0, z]);
        let shot = h.render().unwrap();
        let _ = shot.save(std::path::Path::new(&folder).join(format!("fascia-corner-{name}.png")));
    }
}
