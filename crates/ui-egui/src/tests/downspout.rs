//! Roof: Downspout in the 3D view: the line a downspout will run down lights where the cursor is on a gutter, a click places
//! it there, and Properties shows and changes it. In plan it says where it works; it is offered under Roof, after Gutter.
use super::*;

const HOUSE: &str = r#"wall {"points": [[0,0],[8000,0],[8000,6000],[0,6000]], "closed": true, "height": 3000}
roof {"boundary": [[-500, -500], [8500, -500], [8500, 6500], [-500, 6500]], "slope": 30, "level": "Level 2"}"#;

fn guttered() -> Harness<'static, BimApp> {
    let mut h = app(HOUSE);
    let roof = ids(&h, "roof")[0];
    h.state_mut().run("gutter", json!({"roof": roof, "type": "Half Round 5 in"}));
    press(&mut h, "Default 3D View");
    h
}

/// Where a downspout from the south gutter at `x` starts, on the screen.
fn on_gutter(h: &Harness<BimApp>, x: f64) -> Pos2 {
    let m = &h.state().session.model;
    let line = bimcraft_core::downspout::preview(m, ids(h, "roof")[0], P2(x, -500.0), "Round 3 in").unwrap();
    h.state().screen3(line[0])
}

#[test]
fn downspout_lights_its_line_on_the_gutter_under_the_cursor_and_a_click_places_it() {
    let mut h = guttered();
    h.state_mut().set_tool(Tool::Downspout);
    h.run();
    let at = on_gutter(&h, 3000.0);
    for _ in 0..3 {
        h.hover_at(at);
        h.run();
    }
    let lit = h.state().downspout_lit().expect("its line lit").to_vec();
    assert!((lit[0][0] - 3000.0).abs() < 60.0, "{:?}", lit[0]);
    assert!(lit.last().unwrap()[2] < 100.0, "down to its foot");
    click_at(&mut h, at);
    let made = ids(&h, "downspout");
    assert_eq!(made.len(), 1, "{}", h.state().status.text);
    assert_eq!(h.state().tool, Tool::Downspout, "it goes on placing");
    // Again on the same spot, as a double-click does: not a second pipe in the first.
    click_at(&mut h, at);
    assert_eq!(ids(&h, "downspout").len(), 1);
    assert!(h.state().status.text.contains("already there"), "{}", h.state().status.text);
    // In the corner's overhang, past the wall's end, it goes before the wall's end.
    let corner = on_gutter(&h, 8400.0);
    h.hover_at(corner);
    h.run();
    click_at(&mut h, corner);
    let placed = ids(&h, "downspout").into_iter().max().unwrap();
    let Some(Element::Downspout(d)) = h.state().session.model.elements.get(placed) else { panic!("no downspout") };
    assert!(d.wall.is_some() && d.at.0 < 8100.0, "{:?}", d.at);
    h.state_mut().run("undo", json!({}));
    // With no wall there it runs straight down, and says so.
    let south = ids(&h, "wall")[0];
    h.state_mut().run("delete", json!({"ids": [south]}));
    h.run();
    let corner = on_gutter(&h, 8400.0);
    h.hover_at(corner);
    h.run();
    click_at(&mut h, corner);
    assert_eq!(ids(&h, "downspout").len(), 2, "{}", h.state().status.text);
    assert!(h.state().status.text.contains("straight down"), "{}", h.state().status.text);
    h.state_mut().run("undo", json!({}));
    h.state_mut().run("undo", json!({}));
    // Off every gutter, a click makes nothing and says what to click.
    h.hover_at(at + vec2(0.0, 150.0));
    h.run();
    click_at(&mut h, at + vec2(0.0, 150.0));
    assert_eq!(ids(&h, "downspout").len(), 1);
    assert!(h.state().status.text.contains("gutter"), "{}", h.state().status.text);
    // Selected, Properties shows its type and its wall.
    h.state_mut().set_tool(Tool::Modify);
    h.state_mut().selection = vec![made[0]];
    h.run();
    assert!(h.query_by_label("Host Wall").is_some() && h.query_by_label("Base Offset").is_some());
    // How far back it runs is filled in, and is kept once typed; blank, it is worked out again.
    let back = |h: &Harness<BimApp>| match h.state().session.model.elements.get(made[0]) {
        Some(Element::Downspout(d)) => d.back,
        _ => panic!("no downspout"),
    };
    assert_eq!(back(&h), None);
    for (typed, kept) in [("150", Some(150.0)), ("", None)] {
        let filled = field_text(&h, "Distance Back from Gutter");
        assert!(!filled.is_empty() && filled != "0", "filled in: {filled:?}");
        type_role(&mut h, Role::TextInput, "Distance Back from Gutter", typed);
        assert_eq!(back(&h), kept);
    }
    // More than the wall leaves it: done, and the status bar says so.
    type_role(&mut h, Role::TextInput, "Distance Back from Gutter", "900");
    assert_eq!(back(&h), Some(900.0));
    assert!(h.state().status.text.contains("into its wall") && !h.state().status.error, "{}", h.state().status.text);
    press(&mut h, "Edit Type");
    assert!(h.query_by_label("Diameter").is_some() && h.query_by_label("Material").is_some());
}

#[test]
fn downspout_is_listed_under_roof_and_says_where_it_works_in_plan() {
    let mut h = bimcraft(HOUSE);
    press(&mut h, "Roof: Downspout");
    assert_eq!(h.state().tool, Tool::Downspout);
    click(&mut h, P2(4000.0, 0.0));
    assert!(h.state().status.text.contains("3D"), "{}", h.state().status.text);
    assert!(ids(&h, "downspout").is_empty());
}

/// Screenshots of Roof: Downspout for a look (not a check), in Rev and BIMCraft, light and dark:
/// `BIMCRAFT_SHOTS=/dir cargo test -p bimcraft-ui-egui downspout_shots -- --ignored`.
#[test]
#[ignore]
fn downspout_shots() {
    use crate::style::Profile;
    let Ok(folder) = std::env::var("BIMCRAFT_SHOTS") else { return };
    let looks = [
        ("rev-light", Profile::Rev, false),
        ("rev-dark", Profile::Rev, true),
        ("bimcraft-dark", Profile::BimCraft, true),
        ("bimcraft-light", Profile::BimCraft, false),
    ];
    for (name, profile, dark) in looks {
        let mut h = super::software::drawn(HOUSE, profile, dark, false);
        let roof = ids(&h, "roof")[0];
        h.state_mut().run("gutter", json!({"roof": roof, "type": "Half Round 5 in"}));
        for x in [200.0, 7800.0] {
            h.state_mut().run("downspout", json!({"roof": roof, "at": [x, -500]}));
        }
        press(&mut h, "Default 3D View");
        for _ in 0..4 {
            h.run();
        }
        h.state_mut().set_tool(Tool::Downspout);
        h.run();
        let at = on_gutter(&h, 4000.0);
        for _ in 0..3 {
            h.hover_at(at);
            h.run();
        }
        let _ = h.render().unwrap().save(std::path::Path::new(&folder).join(format!("downspout-{name}.png")));
        // One selected, its Properties beside it.
        h.state_mut().set_tool(Tool::Modify);
        h.state_mut().selection = vec![ids(&h, "downspout")[1]];
        h.hover_at(pos2(2.0, 2.0));
        h.run();
        let _ = h.render().unwrap().save(std::path::Path::new(&folder).join(format!("downspout-picked-{name}.png")));
        // The gutter selected, with its Properties.
        let roof = ids(&h, "roof")[0];
        h.state_mut().selection = vec![roof];
        h.state_mut().gutter_sel = Some((roof, 0));
        h.run();
        let _ = h.render().unwrap().save(std::path::Path::new(&folder).join(format!("gutter-picked-{name}.png")));
        h.state_mut().selection.clear();
        h.state_mut().gutter_sel = None;
        // Close by the corner, the gutter's shape, its mitre and the elbows.
        if let Some(cam) = h.state().orbit.camera {
            h.state_mut().orbit.camera =
                Some(bimcraft_core::view3d::Camera { target: [7900.0, -400.0, 2600.0], scale: cam.scale * 6.0, elevation: 8.0, ..cam });
        }
        h.state_mut().set_tool(Tool::Modify);
        h.hover_at(pos2(2.0, 2.0));
        h.run();
        let _ = h.render().unwrap().save(std::path::Path::new(&folder).join(format!("downspout-corner-{name}.png")));
    }
}
