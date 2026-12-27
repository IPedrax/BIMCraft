//! Roof's kinds where each layout keeps them: the ribbon's Roof drop-down, and the Tools palette's rows.
use super::*;

const WALLS: &str = super::BOX;

#[test]
fn roof_by_extrusion_is_in_roofs_drop_down_not_a_button_of_its_own_on_the_ribbon() {
    // As Revit's ribbon: one Roof button, its kinds under its name.
    let mut h = wide(WALLS);
    press(&mut h, "Architecture");
    assert!(h.query_by_label("Roof by Extrusion").is_none(), "no button beside Roof");
    let roof = h.get_all_by_label("Roof").map(|n| n.rect()).min_by(|a, b| a.top().total_cmp(&b.top())).unwrap();
    click_at(&mut h, egui::pos2(roof.center().x, roof.bottom() - 4.0));
    press(&mut h, "Roof by Extrusion");
    assert!(matches!(h.state().tool, Tool::ExtrusionRoof(_)), "{:?}", h.state().tool);
}

#[test]
fn the_tools_palette_lists_roof_by_face_with_the_roofs_other_kinds() {
    // BIMCraft's palette has no drop-down: each kind is a row, Roof by Face after Roof by Extrusion.
    let mut h = bimcraft(WALLS);
    let top = |h: &Harness<BimApp>, l: &str| h.get_by_label(l).rect().top();
    assert!(top(&h, "Roof by Extrusion") < top(&h, "Roof by Face"));
    assert!(top(&h, "Roof by Face") < top(&h, "Roof: Fascia"));
    assert!(top(&h, "Roof: Fascia") < top(&h, "Roof: Gutter"), "Gutter after Fascia");
    assert!(top(&h, "Roof: Gutter") < top(&h, "Roof: Downspout"), "Downspout after Gutter");
    press(&mut h, "Roof by Face");
    assert!(h.state().status.text.contains("mass"), "{}", h.state().status.text);
}

/// Screenshots for a look (not a check) of Roof's drop-down, the palette's rows and a fascia picked, in Rev and BIMCraft, light,
/// dark and Dark UI with a Light Canvas: `BIMCRAFT_SHOTS=/dir cargo test -p bimcraft-ui-egui roof_menu_shots -- --ignored`.
#[test]
#[ignore]
fn roof_menu_shots() {
    use crate::style::Profile;
    let Ok(folder) = std::env::var("BIMCRAFT_SHOTS") else { return };
    std::fs::create_dir_all(&folder).unwrap();
    let script = r#"wall {"points": [[0,0],[8000,0],[8000,6000],[0,6000],[0,0]], "height": 3000}
family {"name": "Cornice", "category": "profile", "types": {"Classical": {}}, "profile": [{"start": [40, 0], "end": [40, -50]}, {"start": [40, -50], "end": [25, -80]}, {"start": [25, -80], "end": [25, -220]}, {"start": [25, -220], "end": [-250, -220]}, {"start": [-250, -220], "end": [-250, -200]}, {"start": [-250, -200], "end": [-20, -200]}, {"start": [-20, -200], "end": [-20, 0]}, {"start": [-20, 0], "end": [40, 0]}]}
type {"category": "fascia", "name": "Cornice", "profile": "Cornice", "profile_type": "Classical"}
roof {"boundary": [[-600, -600], [8600, -600], [8600, 6600], [-600, 6600]], "slope": 35}"#;
    let looks = [
        ("rev-light", Profile::Rev, false, false),
        ("rev-dark", Profile::Rev, true, false),
        ("rev-dark-light-canvas", Profile::Rev, true, true),
        ("bimcraft-light", Profile::BimCraft, false, false),
        ("bimcraft-dark", Profile::BimCraft, true, false),
        ("bimcraft-dark-light-canvas", Profile::BimCraft, true, true),
    ];
    for (name, profile, dark, light_canvas) in looks {
        let save = |h: &mut Harness<BimApp>, what: &str| {
            h.run();
            h.render().unwrap().save(std::path::Path::new(&folder).join(format!("{what}-{name}.png"))).unwrap();
        };
        let mut h = super::software::drawn(script, profile, dark, light_canvas);
        if profile == Profile::Rev {
            press(&mut h, "Architecture");
            let roof = h.get_all_by_label("Roof").map(|n| n.rect()).min_by(|a, b| a.top().total_cmp(&b.top())).unwrap();
            click_at(&mut h, egui::pos2(roof.center().x, roof.bottom() - 4.0));
        }
        save(&mut h, "roof-menu");
        let mut h = super::software::drawn(script, profile, dark, light_canvas);
        let id = h.state().session.model.elements.iter().find(|(_, e)| matches!(e, Element::Roof(_))).map(|(id, _)| *id).unwrap();
        let r = h.state_mut().session.execute("fascia", &json!({"roof": id, "edges": [0, 1], "type": "Cornice"}));
        assert!(r.is_ok(), "{r:?}");
        press(&mut h, "Default 3D View");
        for _ in 0..4 {
            h.run();
        }
        h.state_mut().selection = vec![id];
        h.state_mut().fascia_sel = Some((id, 0));
        h.hover_at(egui::pos2(700.0, 700.0));
        save(&mut h, "fascia-picked");
    }
}
