//! The annotation crop in the window: its button, its handles and its rows in Properties.

use super::*;

/// The plan's annotation crop margins, left, bottom, right, top, and whether it is on.
fn crop_of(h: &Harness<BimApp>, view: Id) -> (bool, [f64; 4]) {
    let a = bimcraft_core::annotation_crop::of(&h.state().session.model, view).unwrap();
    (a.on, a.margins())
}

/// A house's plan cropped to its west half, at 1 : 100.
fn cropped() -> Harness<'static, BimApp> {
    let mut h = wide(&format!(
        "{BOX}\nscale {{\"view\": 100000, \"scale\": 100}}\ncrop {{\"view\": 100000, \"region\": [[-500, -500], [4000, 6500]]}}"
    ));
    h.get_by_label("Zoom to Fit").click();
    h.run();
    h
}

#[test]
fn a_handle_drags_its_side_of_the_annotation_crop_and_leaves_the_crop_region() {
    let mut h = cropped();
    assert_eq!(crop_of(&h, 100000), (true, [25.0; 4]));
    let crop = field(&h, 100000, "crop");
    let grips = |h: &Harness<BimApp>| {
        let m = &h.state().session.model;
        bimcraft_core::annotation_crop::grips(&bimcraft_core::annotation_crop::region(m, 100000).unwrap())
    };
    // The bottom, 2.5 m under the crop region, up to 1 m under it: 10 mm of paper.
    let [_, bottom, ..] = grips(&h);
    drag(&mut h, bottom, P2(bottom.0, -1500.0));
    assert_eq!(crop_of(&h, 100000), (true, [25.0, 10.0, 25.0, 25.0]));
    assert_eq!(field(&h, 100000, "crop"), crop);
    assert!(h.state().selection.is_empty(), "the handle took the drag, not a selection box");
    // Up into the crop region, no margin; and its handle, on the crop region's own side, pulls it out again.
    let [_, bottom, ..] = grips(&h);
    drag(&mut h, bottom, P2(bottom.0, 1000.0));
    assert_eq!(crop_of(&h, 100000).1[1], 0.0);
    let [_, bottom, ..] = grips(&h);
    drag(&mut h, bottom, P2(bottom.0, -2000.0));
    assert_eq!(crop_of(&h, 100000).1[1], 15.0);
    assert_eq!(field(&h, 100000, "crop"), crop);
}

#[test]
fn the_view_tabs_button_turns_it_off_and_on_in_a_cropped_view() {
    let mut h = cropped();
    press(&mut h, "View");
    let button = |h: &mut Harness<BimApp>| {
        h.get_by_role_and_label(Role::Button, "Annotation Crop").click();
        h.run();
    };
    button(&mut h);
    assert_eq!(crop_of(&h, 100000), (false, [25.0; 4]), "its margins are kept");
    button(&mut h);
    assert!(crop_of(&h, 100000).0);
    // Uncropped, there is nothing for it to do.
    h.state_mut().run("crop", json!({"view": 100000, "region": null}));
    h.run();
    assert!(h.get_by_role_and_label(Role::Button, "Annotation Crop").accesskit_node().is_disabled());
}

#[test]
fn its_rows_in_properties_show_while_they_do_something() {
    let mut h = cropped();
    h.get_by_role_and_label(Role::CheckBox, "Annotation Crop").scroll_to_me();
    h.run();
    type_into(&mut h, "Annotation Margin Bottom", "40");
    key(&mut h, Key::Enter);
    assert_eq!(crop_of(&h, 100000), (true, [25.0, 40.0, 25.0, 25.0]));
    pick(&mut h, Role::CheckBox, "Annotation Crop");
    assert!(!crop_of(&h, 100000).0);
    // Off, its margins stay to be read and take no typing.
    assert!(h.query_by_label("Annotation Margin Bottom").is_some());
    assert!(h.query_by_role_and_label(Role::TextInput, "Annotation Margin Bottom").is_none());
}

/// The drag a section takes: its top margin, over a crop region of the storey's heights.
#[test]
fn a_sections_handles_wait_until_it_is_on() {
    let mut h = wide(&format!(
        "{BOX}\nsection {{\"start\": [-1000, 3000], \"end\": [9000, 3000], \"name\": \"Cut\"}}\nscale {{\"view\": \"Cut\", \"scale\": 100}}"
    ));
    let id = *h.state().session.model.elements.iter().find(|(_, e)| matches!(e, Element::Section(_))).unwrap().0;
    h.state_mut().run("crop", json!({"view": id, "region": [[500, -500], [6000, 3500]]}));
    h.run();
    topmost(&mut h, "Cut");
    h.run();
    assert!(!crop_of(&h, id).0, "off until it is turned on");
    press(&mut h, "View");
    h.get_by_role_and_label(Role::Button, "Annotation Crop").click();
    h.run();
    h.get_by_label("Zoom to Fit").click();
    h.run();
    assert_eq!(crop_of(&h, id), (true, [25.0; 4]));
    let m = &h.state().session.model;
    let [.., top] = bimcraft_core::annotation_crop::grips(&bimcraft_core::annotation_crop::region(m, id).unwrap());
    drag(&mut h, top, P2(top.0, 7500.0));
    assert_eq!(crop_of(&h, id).1[3], 40.0);
}

/// Pictures of it for a look (not a check): `BIMCRAFT_SHOTS=/dir cargo test -p bimcraft-ui-egui annotation_crop_shots -- --ignored`.
#[test]
#[ignore]
fn annotation_crop_shots() {
    use crate::style::Profile;
    let Ok(folder) = std::env::var("BIMCRAFT_SHOTS") else { return };
    let script = r#"wall {"points": [[0,0],[9000,0],[9000,6500],[0,6500]], "closed": true}
wall {"points": [[5000,0],[5000,6500]]}
window {"wall": 100002, "offset": 2000}
window {"wall": 100002, "offset": 7000}
dimension {"refs": [{"id": 100005}, {"id": 100006}], "at": [2500, -1400]}
text {"view": 100000, "at": [1200, -700], "text": "Stone sill, see detail"}
scale {"view": 100000, "scale": 100}
crop {"view": 100000, "region": [[-600, -500], [6200, 7000]]}"#;
    for (name, profile, dark) in [
        ("rev-light", Profile::Rev, false),
        ("rev-dark", Profile::Rev, true),
        ("bimcraft-light", Profile::BimCraft, false),
        ("bimcraft-dark", Profile::BimCraft, true),
    ] {
        let mut h = super::software::drawn(script, profile, dark, false);
        h.run();
        if profile == Profile::Rev {
            press(&mut h, "View");
        }
        h.state_mut().fit();
        h.run();
        h.render().unwrap().save(format!("{folder}/{name}.png")).unwrap();
    }
}
