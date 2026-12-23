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
    type_into(&mut h, "Bottom Margin", "40");
    key(&mut h, Key::Enter);
    assert_eq!(crop_of(&h, 100000), (true, [25.0, 40.0, 25.0, 25.0]));
    pick(&mut h, Role::CheckBox, "Annotation Crop");
    assert!(!crop_of(&h, 100000).0);
    // Off, its margins stay to be read and take no typing.
    assert!(h.query_by_label("Bottom Margin").is_some());
    assert!(h.query_by_role_and_label(Role::TextInput, "Bottom Margin").is_none());
}

#[test]
fn a_project_in_feet_reads_and_types_its_margins_in_inches() {
    let mut h =
        wide(&format!("units {{\"length\": \"ft-in\"}}\n{BOX}\ncrop {{\"view\": 100000, \"region\": [[-500, -500], [4000, 6500]]}}"));
    h.get_by_role_and_label(Role::CheckBox, "Annotation Crop").scroll_to_me();
    h.run();
    assert_eq!(text_field(&h, "Bottom Margin").accesskit_node().value().as_deref(), Some("1\""));
    for (typed, mm) in [("1 1/2", 38.1), ("0.5\"", 12.7), ("20mm", 20.0)] {
        type_into(&mut h, "Bottom Margin", typed);
        key(&mut h, Key::Enter);
        assert!((crop_of(&h, 100000).1[1] - mm).abs() < 1e-6, "{typed}: {:?}", crop_of(&h, 100000));
    }
}

#[test]
fn a_margin_in_inches_reads_in_fractions() {
    use bimcraft_core::units::Units;
    for (mm, text) in [(25.4, "1\""), (38.1, "1 1/2\""), (25.4 * 13.0 / 16.0, "13/16\""), (0.0, "0\""), (20.0, "0.7874\"")] {
        assert_eq!(crate::properties::paper_text(Units::FeetInches, mm), text);
    }
    assert_eq!(crate::properties::paper_text(Units::Millimetres, 12.5), "12.5 mm");
}

#[test]
fn a_handle_says_what_it_is() {
    let mut h = cropped();
    let m = &h.state().session.model;
    let [_, bottom, ..] = bimcraft_core::annotation_crop::grips(&bimcraft_core::annotation_crop::region(m, 100000).unwrap());
    let at = h.state().screen(bottom);
    h.hover_at(at);
    h.run();
    assert!(h.query_by_label_contains("notes, tags and dimensions out to here show").is_some());
}

#[test]
fn a_note_placed_where_it_hides_is_said_to_be_hidden() {
    let mut h = cropped();
    let mut write = |at: [f64; 2]| {
        h.state_mut().run("text", json!({"view": 100000, "at": at, "text": "Note"}));
        h.state().status.text.clone()
    };
    assert_eq!(write([1000.0, -1000.0]), "");
    assert!(write([1000.0, -9000.0]).contains("annotation crop hides"));
}

/// A press and a release a frame apart, as a hand makes them: the press finishes the note being written, the release starts the next.
fn hand_click(h: &mut Harness<BimApp>, p: P2) {
    let pos = h.state().screen(p);
    h.hover_at(pos);
    h.run();
    for pressed in [true, false] {
        h.event(Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE });
        h.run();
    }
}

#[test]
fn a_hidden_note_is_still_said_to_be_when_a_click_finishes_it() {
    let mut h = cropped();
    h.state_mut().tool = Tool::Text;
    h.run();
    let write = |h: &mut Harness<BimApp>, at: P2, next: P2| {
        hand_click(h, at);
        assert!(h.state().note_edit.is_some());
        h.event(Event::Text("Far".into()));
        h.run();
        hand_click(h, next);
        assert!(h.state().note_edit.is_some(), "the click starts the next note");
        h.state().status.text.clone()
    };
    // Under the outline, whose bottom is at -3 m, finished by a click in the house.
    let said = write(&mut h, P2(1000.0, -3300.0), P2(1000.0, 3000.0));
    assert!(said.contains("annotation crop hides"), "{said}");
    // The next is typed in the house, and finishing that says nothing of it.
    h.event(Event::Text("Near".into()));
    h.run();
    hand_click(&mut h, P2(2000.0, 5000.0));
    assert!(h.state().status.text.contains("Type the note"), "{}", h.state().status.text);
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
