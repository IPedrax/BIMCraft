//! Properties' rows for how a column leans, a beam slopes and bows, and how their ends are cut.

use super::*;

const MEMBERS: &str = r#"type {"category": "structural_column", "name": "C", "width": 300, "depth": 400}
type {"category": "beam", "name": "B", "width": 300, "depth": 500}
structural_column {"at": [2000, 2000], "type": "C", "height": 3000}
beam {"points": [[0, 5000], [4000, 5000]], "type": "B", "offset": 3000}"#;

fn selected(category: &str) -> (Harness<'static, BimApp>, Id) {
    let mut h = app_wide_tall(&format!("{BOX}\n{MEMBERS}"));
    let id = ids(&h, category)[0];
    h.state_mut().selection = vec![id];
    h.run();
    (h, id)
}

fn typed(h: &mut Harness<BimApp>, row: &str, to: &str) {
    h.get_by_role_and_label(Role::TextInput, row).scroll_to_me();
    h.run();
    type_into(h, row, to);
    key(h, Key::Enter);
    h.run();
}

fn pick(h: &mut Harness<BimApp>, row: &str, to: &str) {
    h.get_by_role_and_label(Role::ComboBox, row).scroll_to_me();
    h.run();
    h.get_by_role_and_label(Role::ComboBox, row).click();
    h.run();
    press(h, to);
    h.run();
}

#[test]
fn a_column_is_slanted_and_its_ends_cut_from_properties() {
    let (mut h, id) = selected("structuralcolumn");
    assert!(h.query_by_role_and_label(Role::TextInput, "Slant Direction").is_none(), "an upright one leans no way");
    typed(&mut h, "Angle from Vertical", "20");
    typed(&mut h, "Slant Direction", "90°");
    assert_eq!(field(&h, id, "slant"), json!({"angle": 20.0, "toward": 90.0}), "{}", h.state().status.text);
    pick(&mut h, "Base Cut", "Perpendicular to Centerline");
    pick(&mut h, "Top Cut", "At an Angle");
    typed(&mut h, "Top Cut Angle, Depth", "15");
    assert_eq!(
        field(&h, id, "slant"),
        json!({"angle": 20.0, "toward": 90.0, "base": "square", "top": {"angle": {"turn": 0.0, "tilt": 15.0}}})
    );
    typed(&mut h, "Angle from Vertical", "steep");
    assert!(h.state().status.error);
    // Upright and level again, it says nothing.
    typed(&mut h, "Angle from Vertical", "0");
    pick(&mut h, "Base Cut", "Level");
    pick(&mut h, "Top Cut", "Level");
    assert!(field(&h, id, "slant").is_null());
}

#[test]
fn a_beam_is_sloped_curved_and_its_ends_cut_from_properties() {
    let (mut h, id) = selected("beam");
    typed(&mut h, "Slope Angle", "45");
    assert_eq!(field(&h, id, "end_offset"), json!(7000.0));
    pick(&mut h, "Start Cut", "Perpendicular to Centerline");
    assert_eq!(field(&h, id, "curve"), json!({"start": "square"}));
    typed(&mut h, "Slope Angle", "0");
    assert!(field(&h, id, "end_offset").is_null());
    pick(&mut h, "Beam Line", "Curved in Plan");
    typed(&mut h, "Arc Angle", "-90");
    assert_eq!(field(&h, id, "curve")["bow"], json!({"turn": -90.0}));
    pick(&mut h, "Beam Line", "Arched");
    assert_eq!(field(&h, id, "curve")["bow"], json!({"turn": -90.0, "upright": true}));
    pick(&mut h, "Beam Line", "Straight");
    assert_eq!(field(&h, id, "curve"), json!({"start": "square"}));
}

/// Leaning columns and curved beams in Properties in the three looks, and in 3D, in plan and in an elevation, to look at:
/// `BIMCRAFT_SHOTS=/dir cargo test -p bimcraft-ui-egui member_shape_shots -- --ignored`.
#[test]
#[ignore]
fn member_shape_shots() {
    use crate::style::Profile;
    let Ok(folder) = std::env::var("BIMCRAFT_SHOTS") else { return };
    std::fs::create_dir_all(&folder).unwrap();
    let script = r#"type {"category": "structural_column", "name": "Stack", "segments": [{"width": 500, "depth": 400, "material": "Concrete", "finish": {"thickness": 25}, "length": 2000}, {"profile": "HEB 300"}]}
type {"category": "structural_column", "name": "C", "width": 400, "depth": 400, "material": "Concrete"}
type {"category": "beam", "name": "B", "width": 300, "depth": 500, "material": "Concrete", "finish": {"thickness": 20}}
type {"category": "beam", "name": "Two", "segments": [{"width": 300, "depth": 600, "length": 2500, "material": "Concrete"}, {"profile": "IPE 400"}]}
structural_column {"at": [0, 0], "type": "Stack", "height": 5000, "slant": {"angle": 20, "toward": 0}}
structural_column {"at": [3000, 0], "type": "C", "height": 5000, "slant": {"angle": 30, "toward": 90, "base": "square", "top": "square"}}
structural_column {"at": [6000, 0], "type": "C", "height": 5000, "slant": {"top": {"tilt": 30}}}
beam {"points": [[0, 5000], [7000, 5000]], "type": "B", "offset": 3000, "curve": {"bow": 90}}
beam {"points": [[0, 8000], [7000, 8000]], "type": "Two", "offset": 3000, "curve": {"bow": {"turn": 120, "upright": true}}}
beam {"points": [[0, 10000], [7000, 10000]], "type": "B", "offset": 1000, "end_offset": 4000, "curve": {"start": "square", "end": "square"}}"#;
    for (name, profile, dark, light_canvas) in
        [("light", Profile::Rev, false, false), ("dark", Profile::Rev, true, false), ("dark-light-canvas", Profile::BimCraft, true, true)]
    {
        for category in ["structuralcolumn", "beam"] {
            let mut h = super::software::drawn(script, profile, dark, light_canvas);
            let of = ids(&h, category)[0];
            h.state_mut().selection = vec![of];
            h.run();
            h.render().unwrap().save(std::path::Path::new(&folder).join(format!("shape-{category}-{name}.png"))).unwrap();
            let last = if category == "beam" { "End Cut" } else { "Top Cut" };
            h.get_by_role_and_label(Role::ComboBox, last).scroll_to_me();
            h.run();
            h.render().unwrap().save(std::path::Path::new(&folder).join(format!("rows-{category}-{name}.png"))).unwrap();
        }
    }
    let mut s = bimcraft_core::engine::Session::new();
    s.script(script).unwrap();
    s.execute("section", &json!({"start": [-1000, -3000], "end": [9000, -3000], "name": "S1", "depth": 15000})).unwrap();
    for (view, azimuth) in [("{3D}", Some(-60.0)), ("Level 1", None), ("S1", None)] {
        let path = std::path::Path::new(&folder).join(format!("shape-{}.png", view.trim_matches(['{', '}'])));
        let mut p = json!({"view": view, "path": path});
        if let Some(a) = azimuth {
            p["azimuth"] = json!(a);
        }
        if let Err(e) = s.execute("render", &p) {
            println!("{view}: {e}");
        }
    }
}
