//! Structure > Connection driven by hand: a beam and then what carries it in a plan, a column alone in the 3D view, what it lights
//! and refuses, and Properties.
use super::*;

/// An HEA 200 column at the origin, an IPE 400 girder 5 m east, and an IPE 300 between them.
const FRAME: &str = r#"structural_column {"at": [0, 0], "type": "HEA 200", "height": 3000}
beam {"points": [[5000, -3000], [5000, 3000]], "type": "IPE 400", "offset": 3000}
beam {"points": [[0, 0], [5000, 0]], "type": "IPE 300", "offset": 3000}"#;

fn made(h: &Harness<BimApp>) -> Vec<bimcraft_core::connection::Connection> {
    let m = &h.state().session.model;
    ids(h, "connection")
        .into_iter()
        .filter_map(|id| if let Some(Element::Connection(c)) = m.elements.get(id) { Some(c.clone()) } else { None })
        .collect()
}

#[test]
fn a_beam_and_then_its_girder_make_a_shear_tab_in_a_plan() {
    let mut h = wide(FRAME);
    press(&mut h, "Structure");
    press(&mut h, "Connection");
    assert_eq!(h.state().tool, Tool::Connection(None));
    // Nothing there: what to click.
    click(&mut h, P2(2500.0, 2000.0));
    assert!(made(&h).is_empty() && h.state().status.text.contains("Click the beam"), "{}", h.state().status.text);
    let beam = ids(&h, "beam")[1];
    click(&mut h, P2(2500.0, 0.0));
    assert_eq!(h.state().tool, Tool::Connection(Some(beam)));
    // Esc takes another beam.
    key(&mut h, Key::Escape);
    assert_eq!(h.state().tool, Tool::Connection(None));
    click(&mut h, P2(2500.0, 0.0));
    h.state_mut().connection_side = bimcraft_core::connection::Side::Right;
    click(&mut h, P2(5000.0, 2000.0));
    let c = made(&h);
    assert_eq!(c.len(), 1, "{}", h.state().status.text);
    assert_eq!((c[0].type_name.as_str(), c[0].side), ("Shear Tab", bimcraft_core::connection::Side::Right));
    assert!(h.state().status.text.contains("3 bolts"), "{}", h.state().status.text);
    assert_eq!(h.state().tool, Tool::Connection(None), "it goes on placing");
    // A second at that end is refused, with why, and the beam stays picked.
    click(&mut h, P2(2500.0, 0.0));
    click(&mut h, P2(5000.0, 2000.0));
    assert!(h.state().status.error && h.state().status.text.contains("already"), "{}", h.state().status.text);
    assert_eq!((made(&h).len(), h.state().tool.clone()), (1, Tool::Connection(Some(beam))));
}

#[test]
fn a_column_alone_takes_its_plate_in_the_3d_view() {
    let mut h = wide(FRAME);
    press(&mut h, "Default 3D View");
    h.state_mut().types.insert("connection", "Base Plate".into());
    h.state_mut().set_tool(Tool::Connection(None));
    h.run();
    let at = h.state().screen3([0.0, 0.0, 1500.0]);
    click_at(&mut h, at);
    assert_eq!(made(&h).len(), 1, "{}", h.state().status.text);
    assert_eq!(made(&h)[0].type_name, "Base Plate");
}

#[test]
fn the_tool_places_the_type_properties_shows() {
    let mut h = wide(FRAME);
    h.state_mut().run("type", json!({"category": "connection", "name": "Base Plate", "kind": "base_plate"})).unwrap();
    h.state_mut().set_tool(Tool::Connection(None));
    h.run();
    assert_eq!(h.state().session.model.default_type("connection"), Some("Base Plate"), "what Properties shows");
    click(&mut h, P2(0.0, 0.0));
    assert_eq!(made(&h).iter().map(|c| c.type_name.as_str()).collect::<Vec<_>>(), ["Base Plate"], "{}", h.state().status.text);
}

#[test]
fn properties_show_and_change_a_connection_and_its_type() {
    let mut h = wide(FRAME);
    let (beam, girder) = (ids(&h, "beam")[1], ids(&h, "beam")[0]);
    let id =
        h.state_mut().run("connection", json!({"kind": "shear_tab", "member": beam, "support": girder})).unwrap()["id"].as_u64().unwrap();
    h.state_mut().selection = vec![id];
    h.run();
    for label in ["Side of Web", "Bolts", "Member"] {
        assert!(h.query_all_by_label_contains(label).next().is_some(), "{label}");
    }
    // Its bolt rows are a number, not a length.
    let m = std::sync::Arc::clone(&h.state().session.model);
    let d = crate::properties::TypeDialog::new(&m, "connection", "Shear Tab".into(), vec![id], true);
    assert_eq!((d.field_text("rows"), d.field_text("bolt")), (Some("0"), Some("20 mm")));
}

/// Pictures of the tool and of a connection's Properties, in light and dark: `BIMCRAFT_SHOTS=dir`, `--ignored`.
#[test]
#[ignore = "writes pictures"]
fn connection_shots() {
    let Ok(folder) = std::env::var("BIMCRAFT_SHOTS") else { return };
    for (look, theme) in [("light", egui::Theme::Light), ("dark", egui::Theme::Dark)] {
        let mut h = wide(FRAME);
        h.ctx.set_theme(theme);
        press(&mut h, "Structure");
        press(&mut h, "Connection");
        click(&mut h, P2(2500.0, 0.0));
        h.render().unwrap().save(std::path::Path::new(&folder).join(format!("connection-tool-{look}.png"))).unwrap();
        click(&mut h, P2(5000.0, 2000.0));
        key(&mut h, Key::Escape);
        press(&mut h, "Default 3D View");
        h.state_mut().selection = ids(&h, "connection");
        h.run();
        h.render().unwrap().save(std::path::Path::new(&folder).join(format!("connection-3d-{look}.png"))).unwrap();
    }
}
