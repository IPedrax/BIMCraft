//! A sheet drawn with no title block is a choice of its Title Block, beside the built-in one and the project's, not a
//! separate drawing path.
use super::*;

#[test]
fn a_sheets_size_and_orientation_are_chosen_from_dropdowns_and_custom_takes_numbers() {
    let mut h = harness("sheet {\"size\": \"A4\"}", 0.25, crate::style::Profile::BimCraft);
    let sheet = ids(&h, "sheet")[0];
    h.state_mut().open_sheet(Sheet::Paper(sheet));
    h.run();
    assert_eq!(combo_value(&h, "Size"), "A4");
    assert_eq!(combo_value(&h, "Orientation"), "Landscape");
    assert!(h.query_by_role_and_label(Role::TextInput, "Size").is_none(), "Size is a choice, not a typed string");

    choose(&mut h, "Size", "A3");
    assert_eq!(field(&h, sheet, "size"), json!("A3"));
    choose(&mut h, "Orientation", "Portrait");
    assert_eq!(field(&h, sheet, "orientation"), json!("portrait"));
    assert_eq!(h.state().session.model.sheet(sheet).unwrap().paper(), Some(P2(297.0, 420.0)));
    choose(&mut h, "Orientation", "Landscape");
    assert_eq!(h.state().session.model.sheet(sheet).unwrap().paper(), Some(P2(420.0, 297.0)));

    choose(&mut h, "Size", "Custom…");
    type_into(&mut h, "Width", "500");
    key(&mut h, Key::Enter);
    assert_eq!(field(&h, sheet, "size"), json!("500 x 297"));
    type_into(&mut h, "Height", "400");
    key(&mut h, Key::Enter);
    assert_eq!(field(&h, sheet, "size"), json!("500 x 400"));
    choose(&mut h, "Orientation", "Portrait");
    assert_eq!(h.state().session.model.sheet(sheet).unwrap().paper(), Some(P2(400.0, 500.0)));
}

#[test]
fn a_sheets_title_block_is_shown_and_set_to_none_in_properties_in_both_profiles_and_every_look() {
    for profile in crate::style::Profile::ALL {
        for (theme, light_canvas) in
            [(egui::ThemePreference::Light, false), (egui::ThemePreference::Dark, false), (egui::ThemePreference::Dark, true)]
        {
            let mut h = harness("sheet {}", 0.25, profile);
            let sheet = ids(&h, "sheet")[0];
            h.state_mut().open_sheet(Sheet::Paper(sheet));
            h.ctx.set_theme(theme);
            h.state_mut().light_canvas = light_canvas;
            h.run();
            assert_eq!(field(&h, sheet, "title_block"), json!(""));
            h.get_by_role_and_label(Role::ComboBox, "Title Block").scroll_to_me();
            h.run();
            assert_eq!(h.get_by_role_and_label(Role::ComboBox, "Title Block").value().as_deref(), Some("Built-in"));
            choose(&mut h, "Title Block", "None");
            assert_eq!(field(&h, sheet, "title_block"), json!("none"), "{profile:?}");
            assert_eq!(h.state().session.model.sheet(sheet).unwrap().title_block, "none");
            assert_eq!(h.get_by_role_and_label(Role::ComboBox, "Title Block").value().as_deref(), Some("None"));
            choose(&mut h, "Title Block", "Built-in");
            assert_eq!(field(&h, sheet, "title_block"), json!(""), "{profile:?}");
            assert_eq!(h.state().session.model.sheet(sheet).unwrap().title_block, "");
        }
    }
}
