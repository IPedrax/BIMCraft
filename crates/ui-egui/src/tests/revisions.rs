//! The Revisions window, driven as a user drives it: rows added and typed into, issued, moved and merged, their numberings and
//! the clouds' arcs; and a cloud's revision in Properties.

use super::*;

fn opened(script: &str) -> Harness<'static, BimApp> {
    let mut h = app(script);
    open(&mut h);
    h
}

/// Opens the window from the View tab, or from its panel's list where the tab has no room for the button.
fn open(h: &mut Harness<BimApp>) {
    press(h, "View");
    if h.query_all_by_label("Revisions").next().is_none() {
        press(h, "Sheet Composition ▾");
    }
    press(h, "Revisions");
}

/// The numbers and descriptions of the list.
fn rows(h: &Harness<BimApp>) -> Vec<(String, String)> {
    let m = &h.state().session.model;
    m.revision_numbers().into_iter().zip(&m.revisions).map(|(n, r)| (n, r.description.clone())).collect()
}

fn row(n: &str, d: &str) -> (String, String) {
    (n.into(), d.into())
}

/// Typed into the cell named `label`, and Enter; nothing typed clears it.
fn cell(h: &mut Harness<BimApp>, label: &str, text: &str) {
    type_into(h, label, text);
    if text.is_empty() {
        // All of it is selected.
        key(h, Key::Backspace);
    }
    key(h, Key::Enter);
}

const TWO: &str = "revision {\"description\": \"Permit set\"}\nrevision {\"description\": \"Porch\"}";

#[test]
fn a_row_is_added_dated_and_typed_into_each_a_step_of_undo() {
    let mut h = opened(BOX);
    let before = h.state().session.history().len();
    press(&mut h, "New Revision");
    cell(&mut h, "Description 1", "Permit set");
    cell(&mut h, "Issued to 1", "City");
    assert_eq!(rows(&h), [row("1", "Permit set")]);
    let r = h.state().session.model.revisions[0].clone();
    assert!(!r.date.is_empty() && r.issued_to == "City", "{r:?}");
    assert_eq!(h.state().session.history().len(), before + 3);
    cell(&mut h, "No. 1", "A-1");
    assert_eq!(rows(&h)[0].0, "A-1");
    cell(&mut h, "No. 1", "");
    assert_eq!(rows(&h)[0].0, "1", "cleared, it is counted again");
}

#[test]
fn an_issued_row_is_read_only_until_issued_is_cleared() {
    let mut h = opened(&format!("{BOX}\n{TWO}"));
    press(&mut h, "Issued 1");
    assert!(h.state().session.model.revisions[0].issued);
    assert!(h.get_by_role_and_label(Role::TextInput, "Description 1").accesskit_node().is_disabled());
    assert!(!h.get_by_role_and_label(Role::TextInput, "Description 2").accesskit_node().is_disabled());
    press(&mut h, "Issued 1");
    cell(&mut h, "Description 1", "Bid set");
    assert_eq!(rows(&h)[0].1, "Bid set");
}

#[test]
fn the_picked_row_moves_merges_and_is_deleted() {
    let mut h = opened(&format!("{BOX}\n{TWO}\nrevision {{\"description\": \"Stair\"}}"));
    press(&mut h, "Revision 3");
    press(&mut h, "Move Up");
    assert_eq!(rows(&h), [row("1", "Permit set"), row("2", "Stair"), row("3", "Porch")]);
    press(&mut h, "Merge Down");
    assert_eq!(rows(&h), [row("1", "Permit set"), row("2", "Porch")], "the other's words are kept");
    press(&mut h, "Delete");
    assert_eq!(rows(&h), [row("1", "Permit set")]);
}

#[test]
fn a_revision_is_put_on_a_sheet_and_taken_off_it() {
    let mut h = opened(&format!("{BOX}\n{TWO}\nsheet {{\"number\": \"A1\", \"name\": \"Plans\"}}"));
    press(&mut h, "Revision 2");
    assert!(h.query_by_label("On no sheet yet").is_some());
    press(&mut h, "Add to Sheet…");
    press(&mut h, "A1 Plans");
    press(&mut h, "OK");
    let sheet = ids(&h, "sheet")[0];
    assert_eq!(h.state().session.model.revisions_on(sheet), [1]);
    press(&mut h, "Issued 2");
    assert!(h.query_by_label("Take off A1 Plans").is_none(), "issued with it");
    press(&mut h, "Issued 2");
    press(&mut h, "Take off A1 Plans");
    assert!(h.state().session.model.revisions_on(sheet).is_empty());
}

#[test]
fn a_revision_is_put_on_the_sheets_searched_for_in_one_step() {
    let sheets: String =
        (1..=40).map(|n| format!("\nsheet {{\"number\": \"{}{n:02}\", \"name\": \"Plan\"}}", if n > 30 { "E" } else { "A" })).collect();
    let mut h = opened(&format!("{BOX}\n{TWO}{sheets}"));
    press(&mut h, "Revision 2");
    let steps = h.state().session.history().len();
    press(&mut h, "Add to Sheet…");
    type_into(&mut h, "Search sheets", "e3");
    assert!(h.query_by_label("A01 Plan").is_none(), "only what is searched for");
    press(&mut h, "Select All");
    press(&mut h, "E35 Plan");
    // What was picked stays picked under another search.
    type_into(&mut h, "Search sheets", "a07");
    press(&mut h, "A07 Plan");
    press(&mut h, "OK");
    let m = &h.state().session.model;
    let guid = m.revisions[1].guid;
    let mut on: Vec<String> = m.sheets_of_revision(guid).iter().filter_map(|g| m.sheet(*g)).map(|s| s.number.clone()).collect();
    on.sort();
    assert_eq!(on, ["A07", "E31", "E32", "E33", "E34", "E36", "E37", "E38", "E39"]);
    assert_eq!(h.state().session.history().len(), steps + 1, "one step of Undo");
}

#[test]
fn numbering_sequences_are_made_edited_duplicated_and_given_to_a_row() {
    let mut h = opened(&format!("{BOX}\n{TWO}"));
    press(&mut h, "Numbering\u{2026}");
    press(&mut h, "New\u{2026}");
    type_into(&mut h, "Name", "Bulletins");
    type_into(&mut h, "Prefix", "B-");
    press(&mut h, "OK");
    assert!(h.query_by_label("B-1, B-2, B-3").is_some(), "listed with a sample");
    // The one just made is picked; a copy starts as it is, and its type stays.
    press(&mut h, "Duplicate\u{2026}");
    assert_eq!(field_text(&h, "Name"), "Bulletins 2");
    assert!(h.get_by_role_and_label(Role::RadioButton, "Alphanumeric").accesskit_node().is_disabled());
    type_into(&mut h, "Prefix", "C-");
    press(&mut h, "OK");
    press(&mut h, "Edit\u{2026}");
    type_into(&mut h, "Name", "Changes");
    press(&mut h, "OK");
    press(&mut h, "New\u{2026}");
    type_into(&mut h, "Name", "Changes");
    press(&mut h, "OK");
    assert!(h.query_by_label("There's a numbering `Changes` already").is_some(), "a new one never writes over another");
    press(&mut h, "Cancel");
    press(&mut h, "New\u{2026}");
    type_into(&mut h, "Name", "Sets");
    assert!(h.get_by_role_and_label(Role::MultilineTextInput, "Values, by commas").accesskit_node().is_disabled(), "a list's alone");
    h.get_by_role_and_label(Role::RadioButton, "Alphanumeric").click();
    h.run();
    assert!(h.get_by_role_and_label(Role::TextInput, "Starts at").accesskit_node().is_disabled());
    h.get_by_role_and_label(Role::MultilineTextInput, "Values, by commas").click();
    h.run();
    h.event(Event::Text("Bid, Permit".into()));
    h.run();
    assert!(h.query_by_label("Sample: Bid, Permit").is_some(), "shown as it is typed");
    press(&mut h, "OK");
    press(&mut h, "Done");
    let names: Vec<String> = h.state().session.model.revision_numberings.keys().cloned().collect();
    assert_eq!(names, ["Bulletins", "Changes", "Letters", "Numbers", "Sets"]);
    choose(&mut h, "Numbering 1", "Sets (Bid, Permit)");
    choose(&mut h, "Numbering 2", "Changes (C-1, C-2, C-3)");
    assert_eq!(rows(&h), [row("Bid", "Permit set"), row("C-1", "Porch")]);
    choose(&mut h, "Numbering 2", "None");
    assert_eq!(rows(&h)[1].0, "");
    press(&mut h, "Issued 1");
    assert!(h.get_by_role_and_label(Role::ComboBox, "Numbering 1").accesskit_node().is_disabled());
}

#[test]
fn a_numberings_fields_are_one_width_one_to_a_row_and_say_what_is_wrong() {
    let mut h = opened(BOX);
    press(&mut h, "Numbering\u{2026}");
    press(&mut h, "New\u{2026}");
    let at = |h: &Harness<BimApp>, label: &str| h.get_by_role_and_label(Role::TextInput, label).rect();
    let all = ["Name", "Minimum Digits", "Starts at", "Prefix", "Suffix", "Letters Left Out"].map(|l| at(&h, l));
    for w in all.windows(2) {
        assert!(w[1].top() > w[0].bottom() && (w[1].left() - w[0].left()).abs() < 1.0, "a column, one to a row: {w:?}");
        assert!((w[1].width() - w[0].width()).abs() < 1.0 && w[0].width() >= 330.0, "as wide as each other: {w:?}");
    }
    type_into(&mut h, "Name", "RFI");
    type_into(&mut h, "Prefix", "RFI ");
    type_into(&mut h, "Minimum Digits", "2");
    assert!(h.query_by_label("Sample: RFI 01, RFI 02, RFI 03").is_some());
    type_into(&mut h, "Starts at", "ten");
    press(&mut h, "OK");
    assert!(h.query_by_label("Starts at is a whole number, 0 to 1000000").is_some(), "it stays open and says so");
    type_into(&mut h, "Starts at", "10");
    key(&mut h, Key::Enter);
    let n = &h.state().session.model.revision_numberings["RFI"];
    assert_eq!((n.start, n.digits, n.prefix.as_str()), (10, 2, "RFI "));
    assert!(h.query_by_role_and_label(Role::TextInput, "Prefix").is_none(), "Enter is OK");
}

#[test]
fn the_arcs_are_typed_in_the_projects_units() {
    let mut h = opened(&format!("units {{\"length\": \"ft-in\"}}\n{BOX}\n{TWO}"));
    cell(&mut h, "Cloud arcs on paper", "1/2\"");
    assert_eq!(h.state().session.model.cloud_arc, 12.7);
    cell(&mut h, "Cloud arcs on paper", "wide");
    assert_eq!(h.state().session.model.cloud_arc, 12.7);
    assert!(h.query_by_label("`wide` is not a length").is_some());
}

/// Row `label` clicked with `keys` held.
fn click_with(h: &mut Harness<BimApp>, label: &str, keys: egui::Modifiers) {
    h.get_by_label(label).click_modifiers(keys);
    h.run();
}

#[test]
fn several_rows_are_picked_and_deleted_with_their_clouds_once_asked() {
    use egui::Modifiers;
    let cloud = "detail_line {\"centre\": [3000, 3000], \"radius\": 1000, \"cloud\": \"paper\", \"revision\": \"2\"}";
    let mut h = opened(&format!("{BOX}\n{TWO}\nrevision {{\"description\": \"Stair\"}}\nrevision {{\"description\": \"Roof\"}}\n{cloud}"));
    let steps = h.state().session.history().len();
    press(&mut h, "Revision 1");
    click_with(&mut h, "Revision 3", Modifiers::SHIFT);
    assert!(h.query_by_label("3 revisions picked").is_some());
    click_with(&mut h, "Revision 1", Modifiers::COMMAND);
    assert!(h.query_by_label("2 revisions picked").is_some());
    press(&mut h, "Delete");
    assert!(h.query_by_label("Revision clouds deleted with them: 1, and their tags.").is_some());
    press(&mut h, "Cancel");
    assert_eq!((rows(&h).len(), ids(&h, "revisioncloud").len()), (4, 1), "nothing went");
    press(&mut h, "Delete");
    press(&mut h, "Delete Revisions and Clouds");
    assert_eq!(rows(&h), [row("1", "Permit set"), row("2", "Roof")]);
    assert!(ids(&h, "revisioncloud").is_empty() && ids(&h, "tag").is_empty());
    assert_eq!(h.state().session.history().len(), steps + 1, "one step of Undo");
}

#[test]
fn a_clouds_revision_and_arcs_are_changed_in_properties() {
    let cloud = "detail_line {\"start\": [0, 0], \"end\": [3000, 0], \"cloud\": \"paper\"}";
    let mut h = app(&format!("{BOX}\n{TWO}\n{cloud}"));
    let id = ids(&h, "revisioncloud")[0];
    h.state_mut().selection = vec![id];
    h.run();
    assert_eq!(combo_value(&h, "Revision"), "2 - Porch");
    choose(&mut h, "Revision", "1 - Permit set");
    assert_eq!(field(&h, id, "revision_number"), json!("1"));
    cell(&mut h, "Arc Length", "300");
    assert_eq!(field(&h, id, "cloud"), json!(300.0));
    cell(&mut h, "Arc Length", "");
    assert_eq!(field(&h, id, "cloud"), json!("paper"));
}

#[test]
fn element_properties_attach_and_edit_several_revisions_independently() {
    use bimcraft_core::revisions::Show;

    let drawing = r#"sheet {"number": "A1", "name": "Plans"}
place {"sheet": "A1", "view": "Level 1"}
section {"name": "East section", "start": [-1000, 3000], "end": [9000, 3000]}"#;
    let mut h = app(&format!("{BOX}\n{TWO}\n{drawing}"));
    let wall = ids(&h, "wall")[0];
    let model = &h.state().session.model;
    let host = model.guid(wall);
    let plan = model.revision_view_key(model.guid(model.view_named("Level 1").unwrap()));
    let section = model.guid(model.view_named("East section").unwrap());
    let all: std::collections::BTreeSet<_> = model.revision_views().into_iter().map(|id| model.revision_view_key(model.guid(id))).collect();
    let first = model.revisions[0].id;
    let mark = |h: &Harness<BimApp>, i: usize| {
        let model = &h.state().session.model;
        model.cloud_for_host(host, model.revisions[i].guid).map(|(_, cloud)| cloud.clone())
    };
    h.state_mut().selection = vec![wall];
    h.run();

    choose(&mut h, "Revision", "1 · Permit set");
    choose(&mut h, "Show as", "Tag only");
    pick(&mut h, Role::RadioButton, "Only these views");
    assert_eq!(mark(&h, 0).unwrap().views, Some(all));
    pick(&mut h, Role::CheckBox, "Floor Plan: Level 1 (A1)");
    assert!(!mark(&h, 0).unwrap().views.unwrap().contains(&plan));
    pick(&mut h, Role::CheckBox, "Floor Plan: Level 1 (A1)");
    pick(&mut h, Role::CheckBox, "Section: East section");
    let saved = mark(&h, 0).unwrap();
    let views = saved.views.as_ref().unwrap();
    assert!(views.contains(&plan) && !views.contains(&section));
    assert_eq!(saved.show, Show::Tag);

    choose(&mut h, "Revision", "2 · Porch");
    assert_eq!((mark(&h, 1).unwrap().show, combo_value(&h, "Revision").as_str()), (Show::CloudAndTag, "2 · Porch"));
    choose(&mut h, "Revision", "1 · Permit set");
    assert_eq!(combo_value(&h, "Show as"), "Tag only");
    h.state_mut().run("revision", json!({"id": first, "issued": true})).unwrap();
    h.run();
    assert!(h.get_by_role_and_label(Role::ComboBox, "Show as").accesskit_node().is_disabled());
    assert!(h.get_by_role_and_label(Role::Button, "Remove").accesskit_node().is_disabled());

    choose(&mut h, "Revision", "2 · Porch");
    press(&mut h, "Remove");
    assert!(mark(&h, 1).is_none());
    assert_eq!(mark(&h, 0), Some(saved));
}

#[test]
fn element_properties_open_revisions_when_the_project_has_none() {
    let mut h = app(BOX);
    let wall = ids(&h, "wall")[0];
    h.state_mut().selection = vec![wall];
    h.run();
    press(&mut h, "Revisions…");
    press(&mut h, "New Revision");
    cell(&mut h, "Description 1", "Owner changes");
    press(&mut h, "Close");
    choose(&mut h, "Revision", "1 · Owner changes");
    let model = &h.state().session.model;
    assert!(model.cloud_for_host(model.guid(wall), model.revisions[0].guid).is_some());
}

#[test]
fn mixed_model_selection_creates_one_cloud_editable_from_a_linked_element() {
    let mut h = app(&format!(
        r#"{BOX}
{TWO}
window {{"at": [4000, 0]}}"#
    ));
    let wall = ids(&h, "wall")[0];
    let window = ids(&h, "window")[0];
    h.state_mut().selection = vec![wall, window];
    h.run();
    let before = h.state().session.history().len();

    choose(&mut h, "Revision", "1 · Permit set");
    let model = &h.state().session.model;
    let (id, cloud) = model.cloud_for_host(model.guid(wall), model.revisions[0].guid).unwrap();
    let hosts = [model.guid(wall), model.guid(window)];
    assert!(hosts.iter().all(|host| cloud.hosts.contains(host)));
    assert_eq!(model.project_clouds().count(), 1);
    assert_eq!(h.state().session.history().len(), before + 1);

    h.state_mut().selection = vec![window];
    h.run();
    pick(&mut h, Role::Button, "Select Cloud");
    assert_eq!(h.state().selection, [id]);
    assert!(h.query_by_role_and_label(Role::Link, &format!("Window {window}")).is_some());
    assert!(h.query_by_label("Line Style").is_none());
    assert!(h.query_by_label("Arc Length").is_none());
    choose(&mut h, "Revision", "2 - Porch");
    cell(&mut h, "Mark", "C7");
    cell(&mut h, "Comments", "Revise window framing");
    choose(&mut h, "Show as", "Tag only");
    pick(&mut h, Role::RadioButton, "Only these views");
    let model = &h.state().session.model;
    let cloud = model.project_cloud(id).unwrap();
    assert_eq!(cloud.revision, model.revisions[1].guid);
    assert_eq!((cloud.mark.as_str(), cloud.comments.as_str()), ("C7", "Revise window framing"));
    assert_eq!(cloud.show, bimcraft_core::revisions::Show::Tag);
    assert!(cloud.views.as_ref().is_some_and(|views| !views.is_empty()));

    cell(&mut h, "Host IDs", &wall.to_string());
    let model = &h.state().session.model;
    assert_eq!(model.project_cloud(id).unwrap().hosts, [model.guid(wall)]);
    let region = model.project_cloud_region(id).unwrap();
    pick(&mut h, Role::Button, "Detach Cloud");
    let model = &h.state().session.model;
    let cloud = model.project_cloud(id).unwrap();
    assert!(cloud.hosts.is_empty());
    assert_eq!(cloud.region, Some(region));
    assert_eq!(h.state().selection, [id]);
}

#[test]
fn link_selected_elements_reuses_a_cloud_and_respects_pinning_and_issue_status() {
    let mut h = app(&format!(
        r#"{BOX}
{TWO}
window {{"at": [4000, 0]}}
revision_cloud {{"revision": "1", "region": [[0, 0, 0], [3000, 2000, 1000]], "mark": "C7"}}"#
    ));
    let action = "Link Selected Elements";
    let cloud = ids(&h, "revisioncloud")[0];
    let wall = ids(&h, "wall")[0];
    let window = ids(&h, "window")[0];
    let level = ids(&h, "level")[0];
    let model = &h.state().session.model;
    let guid = model.guid(cloud);
    let revision = model.revisions[0].id;

    h.state_mut().selection = vec![cloud, level];
    h.run();
    assert!(h.query_by_role_and_label(Role::Button, action).is_none());
    h.state_mut().run("pin", json!({"ids": [cloud]})).unwrap();
    h.state_mut().selection = vec![wall, cloud, window];
    h.run();
    assert!(h.get_by_role_and_label(Role::Button, action).accesskit_node().is_disabled());

    h.state_mut().run("unpin", json!({"ids": [cloud]})).unwrap();
    h.run();
    let before = h.state().session.history().len();
    pick(&mut h, Role::Button, action);
    let model = &h.state().session.model;
    let linked = model.project_cloud(guid).unwrap();
    assert_eq!(h.state().selection, [cloud]);
    assert_eq!(model.project_clouds().count(), 1);
    assert_eq!(linked.region, None);
    assert_eq!(linked.mark, "C7");
    assert_eq!(linked.hosts.len(), 2);
    assert!([wall, window].iter().all(|id| linked.hosts.contains(&model.guid(*id))));
    assert_eq!(h.state().session.history().len(), before + 1);

    h.state_mut().selection = vec![cloud, window];
    h.run();
    pick(&mut h, Role::Button, action);
    let model = &h.state().session.model;
    assert_eq!(model.project_cloud(guid).unwrap().hosts, [model.guid(window)]);
    assert_eq!(h.state().selection, [cloud]);

    h.state_mut().run("revision", json!({"id": revision, "issued": true})).unwrap();
    h.state_mut().selection = vec![cloud, wall];
    h.run();
    assert!(h.get_by_role_and_label(Role::Button, action).accesskit_node().is_disabled());
}

#[test]
fn a_free_clouds_bounds_are_edited_in_project_units_and_issued_clouds_are_read_only() {
    let mut h = app(&format!(
        r#"{BOX}
{TWO}
revision_cloud {{"revision": "1", "region": [[0, 0, 0], [3000, 2000, 1000]]}}"#
    ));
    let id = ids(&h, "revisioncloud")[0];
    h.state_mut().selection = vec![id];
    h.run();
    cell(&mut h, "Min X", "500 mm");
    cell(&mut h, "Max Z", "1250 mm");
    let model = &h.state().session.model;
    let revision = model.revisions[0].id;
    let region = [[500.0, 0.0, 0.0], [3000.0, 2000.0, 1250.0]];
    assert_eq!(model.project_cloud(id).unwrap().region, Some(region));
    cell(&mut h, "Max X", "100 mm");
    assert_eq!(h.state().session.model.project_cloud(id).unwrap().region, Some(region));

    h.state_mut().run("revision", json!({"id": revision, "issued": true})).unwrap();
    h.run();
    assert!(h.get_by_role_and_label(Role::ComboBox, "Revision").accesskit_node().is_disabled());
    assert!(h.get_by_role_and_label(Role::TextInput, "Mark").accesskit_node().is_disabled());
    assert!(h.query_by_role_and_label(Role::TextInput, "Max Z").is_none());
}

/// A selected window and its cloud, saved only when `BIMCRAFT_ELEMENT_REVISION_SHOTS` is set.
#[test]
fn element_revision_screenshots() {
    let Ok(folder) = std::env::var("BIMCRAFT_ELEMENT_REVISION_SHOTS") else { return };
    std::fs::create_dir_all(&folder).unwrap();
    let drawing = r#"window {"at": [4000, 0], "mark": "W7"}
window {"at": [8000, 3500]}
revision {"description": "Owner changes"}
section {"name": "East section", "start": [4000, -1000], "end": [4000, 7000]}
camera {"name": "Overview", "eye": [-6000, -6000, 5000], "target": [4000, 3000, 1000]}
sheet {"number": "A1", "name": "Floor plan"}
sheet {"number": "A2", "name": "Sections"}
place {"sheet": "A1", "view": "Level 1"}
place {"sheet": "A2", "view": "East section"}"#;
    let (light, dark) = (egui::ThemePreference::Light, egui::ThemePreference::Dark);
    for (look, theme, light_canvas) in [("light", light, false), ("dark", dark, false), ("dark-ui-light-canvas", dark, true)] {
        let mut h = app(&format!("{BOX}\n{TWO}\n{drawing}"));
        use crate::dock::{Palette, Side, Target};
        h.set_size(vec2(1660.0, 1080.0));
        h.state_mut().docking.put(Palette::Browser, Target::Side(Side::Right));
        h.ctx.set_theme(theme);
        h.state_mut().theme_wanted = Some(theme);
        h.state_mut().light_canvas = light_canvas;
        let window = ids(&h, "window")[0];
        let m = &h.state().session.model;
        let revision = m.revisions[2].id;
        let views = [m.view_named("Level 1").unwrap(), m.view_named("East section").unwrap()];
        h.state_mut().run("element_revision", json!({"revision": revision, "id": window, "views": views})).unwrap();
        h.state_mut().selection = vec![window];
        h.state_mut().tab = Tab::Context;
        h.run();
        h.state_mut().fit();
        h.run();
        h.get_by_role_and_label(Role::Button, "Remove").scroll_to_me();
        h.run();
        h.render().unwrap().save(std::path::Path::new(&folder).join(format!("element-revisions-{look}.png"))).unwrap();
        pick(&mut h, Role::Button, "Select Cloud");
        let cloud = h.state().selection[0];
        let second = ids(&h, "window")[1];
        h.state_mut()
            .run("revision_cloud", json!({"id": cloud, "hosts": [window, second], "mark": "C3", "comments": "Owner changes"}))
            .unwrap();
        h.run();
        h.get_by_role_and_label(Role::ComboBox, "Revision").scroll_to_me();
        h.run();
        h.render().unwrap().save(std::path::Path::new(&folder).join(format!("revision-cloud-properties-{look}.png"))).unwrap();
        h.state_mut().run("revision_cloud", json!({"id": cloud, "region": [[2300,-500,0],[5700,1800,2600]], "views": null})).unwrap();
        h.run();
        h.render().unwrap().save(std::path::Path::new(&folder).join(format!("revision-cloud-free-{look}.png"))).unwrap();
        shortcut(&mut h, "3D");
        h.state_mut().selection = vec![cloud];
        h.state_mut().fit();
        h.run();
        h.render().unwrap().save(std::path::Path::new(&folder).join(format!("revision-cloud-volume-{look}.png"))).unwrap();
    }
}

#[test]
fn a_cloud_gets_its_tag_whose_family_opens_and_whose_type_is_drawn_by_another() {
    let cloud = "detail_line {\"centre\": [3000, 3000], \"radius\": 1000, \"cloud\": \"paper\"}";
    let round = "family {\"name\": \"Round\", \"category\": \"annotation\", \"types\": {\"Standard\": {}}, \"parameters\": \
                 [{\"name\": \"Revision\", \"kind\": \"text\", \"instance\": true, \"value\": \"\"}], \"symbols\": \
                 [{\"arc\": {\"centre\": [0, 0], \"radius\": 4, \"from\": 0, \"to\": 360}}, \
                 {\"text\": {\"at\": [0, 0], \"height\": 2.5, \"value\": \"{Revision}\"}}]}";
    let mut h = app(&format!("units {{\"length\": \"ft-in\"}}\n{BOX}\n{TWO}\n{cloud}\n{round}"));
    let tag = ids(&h, "tag")[0];
    assert_eq!(field(&h, tag, "text"), json!("2"));
    h.state_mut().selection = vec![tag];
    h.run();
    h.state_mut().edit_type();
    h.run();
    assert_eq!(combo_value(&h, "Drawn By"), "Revision Tag");
    choose(&mut h, "Drawn By", "Round");
    press(&mut h, "OK");
    let name = h.state().session.model.tag_types["Revision Tag"].family.as_ref().map(|f| f.family.clone());
    assert_eq!((name.as_deref(), field(&h, tag, "text")), (Some("Round"), json!("2")));
    h.set_size(vec2(1800.0, 900.0));
    h.state_mut().tab = Tab::Context;
    h.run();
    press(&mut h, "Edit Family");
    assert!(h.state().active_family().is_some(), "the family of the tag selected, in its editor");
}

#[test]
fn the_tags_family_opens_at_a_size_to_work_at() {
    let mut h = app("detail_line {\"centre\": [3000, 3000], \"radius\": 1000, \"cloud\": \"paper\"}");
    h.state_mut().edit_family("Revision Tag");
    h.run();
    let f = &h.state().session.model.families["Revision Tag"];
    let values = f.values_in("Standard", &std::collections::BTreeMap::new(), bimcraft_core::family::DEFAULT_WALL).unwrap();
    let (lo, hi) = bimcraft_core::family::views::extents(&h.state().session.model, f, &values);
    assert!(lo[0] < -5.0 && hi[0] > 5.0 && hi[0] - lo[0] < 40.0, "the triangle with room round it, no sheet: {lo:?} {hi:?}");
}

#[test]
fn find_has_the_window_and_the_cloud() {
    let mut h = app(BOX);
    let found = |h: &Harness<BimApp>, q: &str| h.state().find_matches(q).into_iter().map(|(label, ..)| label).collect::<Vec<_>>();
    let all = found(&h, "revision");
    assert!(all.iter().any(|l| l == "Revisions") && all.iter().any(|l| l == "Revision Cloud"), "{all:?}");
    assert!(found(&h, "cloud").iter().any(|l| l == "Revision Cloud"));
    let id = |h: &Harness<BimApp>, name: &str| h.state().find_matches(name).into_iter().find(|(l, ..)| l == name).unwrap().2;
    for name in ["Revision Cloud", "Revisions"] {
        let crate::find::Found::Action(a) = id(&h, name) else { panic!("{name} is an action") };
        let ctx = h.ctx.clone();
        h.state_mut().execute_action(&ctx, &a);
        h.run();
    }
    assert!(h.state().drawing.cloud.is_some(), "the tool draws clouds");
    assert!(h.state().revisions.is_some(), "the window is open");
}

#[test]
fn revisions_are_ticked_for_the_sheets_picked_from_their_properties() {
    let sheets = "sheet {\"number\": \"A1\", \"name\": \"Plans\"}\nsheet {\"number\": \"A2\", \"name\": \"Details\"}\n\
                  place {\"sheet\": \"A1\", \"view\": \"Level 1\"}";
    let cloud = "detail_line {\"centre\": [3000, 3000], \"radius\": 1000, \"cloud\": \"paper\", \"revision\": \"1\"}";
    let mut h = app(&format!("{BOX}\n{TWO}\n{sheets}\n{cloud}"));
    let [one, two] = ids(&h, "sheet")[..] else { panic!("two sheets") };
    let on = |h: &Harness<BimApp>, id| h.state().session.model.revisions_on(id);
    h.state_mut().open_sheet(Sheet::Paper(one));
    h.run();
    let steps = h.state().session.history().len();
    press(&mut h, "Edit Revisions on Sheet");
    assert!(h.query_by_label("Revisions on Sheet A1").is_some());
    let first = h.get_by_role_and_label(Role::CheckBox, "1 - Permit set").accesskit_node();
    assert!(first.is_disabled() && first.toggled() == Some(egui::accesskit::Toggled::True), "a cloud puts it there");
    press(&mut h, "2 - Porch");
    press(&mut h, "OK");
    assert_eq!((on(&h, one), h.state().session.history().len()), (vec![0, 1], steps + 1));
    // Both sheets: on one of them, it is mixed; ticked, it goes on both.
    h.state_mut().open_sheet_revisions(&[one, two]);
    h.run();
    let mixed = h.get_by_role_and_label(Role::CheckBox, "2 - Porch").accesskit_node().toggled();
    assert_eq!(mixed, Some(egui::accesskit::Toggled::Mixed));
    press(&mut h, "2 - Porch");
    press(&mut h, "OK");
    assert_eq!((on(&h, one), on(&h, two)), (vec![0, 1], vec![1]));
    assert_eq!(field(&h, one, "current_revision"), json!("2"));
}

#[test]
fn a_clouds_mark_and_comments_are_typed_in_properties() {
    let cloud = "detail_line {\"start\": [0, 0], \"end\": [3000, 0], \"cloud\": \"paper\"}";
    let mut h = app(&format!("{BOX}\n{TWO}\n{cloud}"));
    let id = ids(&h, "revisioncloud")[0];
    h.state_mut().selection = vec![id];
    h.run();
    cell(&mut h, "Mark", "C1");
    cell(&mut h, "Comments", "Moved the door");
    assert_eq!((field(&h, id, "mark"), field(&h, id, "comments")), (json!("C1"), json!("Moved the door")));
    assert!(h.query_by_label("Revision Date").is_some(), "its revision's own, to read");
}

/// The Revisions window, the clouds and their tags in a plan, and the tag's Type Properties, in the three looks: `revisions-*.png`
/// where `BIMCRAFT_REVISION_SHOTS` says (only then).
#[test]
fn revision_screenshots() {
    let Ok(folder) = std::env::var("BIMCRAFT_REVISION_SHOTS") else { return };
    let rows = "revision {\"description\": \"Permit set\", \"date\": \"2/3/2026\", \"issued_to\": \"City\", \"issued\": true}\n\
                revision {\"description\": \"Porch columns\", \"date\": \"3/16/2026\", \"issued_to\": \"Builder\"}\n\
                revision {\"description\": \"Stair and hall\", \"date\": \"4/2/2026\"}";
    let clouds = "detail_line {\"points\": [[500, 500], [3500, 500], [3500, 2500], [500, 2500]], \"closed\": true, \"cloud\": \"paper\", \
                  \"revision\": \"2\"}\n\
                  detail_line {\"centre\": [6000, 3500], \"radius\": 1200, \"cloud\": \"paper\"}";
    let (light, dark) = (egui::ThemePreference::Light, egui::ThemePreference::Dark);
    for (look, theme, light_canvas) in [("light", light, false), ("dark", dark, false), ("mixed", dark, true)] {
        let mut h = app(&format!("units {{\"length\": \"ft-in\"}}\n{BOX}\n{rows}\n{clouds}"));
        h.ctx.set_theme(theme);
        h.state_mut().light_canvas = light_canvas;
        let save = |h: &mut Harness<BimApp>, name: &str| {
            h.run();
            h.render().unwrap().save(std::path::Path::new(&folder).join(format!("revisions-{name}-{look}.png"))).unwrap();
        };
        save(&mut h, "plan");
        open(&mut h);
        press(&mut h, "Revision 2");
        save(&mut h, "window");
        press(&mut h, "Close");
        h.state_mut().selection = vec![ids(&h, "tag")[0]];
        h.run();
        h.state_mut().edit_type();
        save(&mut h, "tag-type");
        press(&mut h, "Cancel");
        h.state_mut().edit_family("Revision Tag");
        h.run();
        save(&mut h, "tag-family");
        // A title block of the project's with a revision table, on a sheet with two of the revisions, and the schedule.
        let sheet = "{\"number\": \"A101\", \"name\": \"Floor Plan\", \"title_block\": \"Office: A3\"}";
        let office = "family {\"name\": \"Office\", \"category\": \"title_block\", \"types\": {\"A3\": {}}, \"parameters\": \
                      [{\"name\": \"Sheet Width\", \"kind\": \"length\", \"value\": 420}, \
                      {\"name\": \"Sheet Height\", \"kind\": \"length\", \"value\": 297}], \"symbols\": [\
                      {\"line\": [[8, 8], [412, 8], [412, 289], [8, 289], [8, 8]]}, {\"line\": [[310, 8], [310, 289]]}, \
                      {\"text\": {\"at\": [316, 20], \"height\": 6, \"value\": \"{Sheet Number}\"}}, \
                      {\"revisions\": {\"at\": [310, 40], \"up\": true, \"row\": 6.35, \"height\": 2.38, \"columns\": [\
                      {\"say\": \"number\", \"width\": 12}, {\"say\": \"description\", \"width\": 65}, \
                      {\"say\": \"date\", \"width\": 25}]}}]}";
        let mut h = app(&format!(
            "units {{\"length\": \"ft-in\"}}\n{BOX}\n{rows}\n{clouds}\n{office}\nsheet {sheet}\n\
             place {{\"sheet\": \"A101\", \"view\": \"Level 1\", \"scale\": 48, \"at\": [160, 150]}}\n\
             place {{\"sheet\": \"A101\", \"view\": \"Revision Schedule\", \"at\": [365, 230]}}"
        ));
        h.ctx.set_theme(theme);
        h.state_mut().light_canvas = light_canvas;
        let paper = ids(&h, "sheet")[0];
        h.state_mut().open_sheet(Sheet::Paper(paper));
        save(&mut h, "sheet");
        for n in ["A102", "A103"] {
            h.state_mut().run("sheet", json!({"number": n, "name": "Details"}));
        }
        h.state_mut().run("revision", json!({"id": "2", "add_to": ["A102"]}));
        open(&mut h);
        press(&mut h, "Revision 2");
        save(&mut h, "window-sheets");
        press(&mut h, "Add to Sheet…");
        save(&mut h, "add-to-sheets");
        press(&mut h, "Cancel");
        press(&mut h, "Numbering…");
        save(&mut h, "numbering");
        press(&mut h, "New…");
        save(&mut h, "numbering-new");
        press(&mut h, "Cancel");
        press(&mut h, "Close");
        h.state_mut().revisions = None;
        let sheets = ids(&h, "sheet");
        h.state_mut().open_sheet_revisions(&sheets[..2]);
        save(&mut h, "on-sheet");
        press(&mut h, "Cancel");
        h.set_size(vec2(1600.0, 1000.0));
        h.state_mut().edit_family("Office");
        h.run();
        press(&mut h, "Create");
        press(&mut h, "Revision Table");
        super::family_views::click_family(&mut h, [100.0, 60.0, 0.0]);
        choose(&mut h, "Height", "User Defined");
        choose(&mut h, "Rotation on Sheet", "90° Left");
        save(&mut h, "table-family");
        h.set_size(vec2(1280.0, 1200.0));
        h.run();
        h.get_by_label("Issued By").scroll_to_me();
        save(&mut h, "table-columns");
    }
}

#[test]
fn numbered_by_sheet_the_list_says_so_and_the_schedule_opens_on_the_project() {
    let mut h = opened("");
    press(&mut h, "New Revision");
    press(&mut h, "Count revisions");
    press(&mut h, "By sheet");
    assert!(h.state().session.model.revisions_by_sheet);
    press(&mut h, "Count revisions");
    press(&mut h, "By project");
    assert!(!h.state().session.model.revisions_by_sheet);
    h.state_mut().revisions = None;
    h.state_mut().open_sheet(Sheet::Schedule("revision"));
    h.run();
    assert!(h.query_all_by_label("Revision Schedule").next().is_some(), "opened as a view");
}

/// The name of the current revision system.
fn system(h: &Harness<BimApp>) -> String {
    h.state().session.model.revision_system.clone()
}

#[test]
fn a_system_is_made_switched_to_and_back_and_its_list_is_the_one_shown() {
    let mut h = opened(&format!("{BOX}\n{TWO}"));
    press(&mut h, "New System…");
    type_into(&mut h, "System Name", "Construction");
    press(&mut h, "OK");
    assert_eq!(system(&h), "Construction");
    assert!(h.query_by_role_and_label(Role::TextInput, "Description 1").is_none(), "it starts with no revisions");
    press(&mut h, "New Revision");
    cell(&mut h, "Description 1", "For construction");
    let m = std::sync::Arc::clone(&h.state().session.model);
    let shown: Vec<&str> = m.current_revisions().map(|(_, r)| r.description.as_str()).collect();
    assert_eq!(shown, ["For construction"]);
    let steps = h.state().session.history().len();
    h.get_by_role_and_label(Role::ComboBox, "Revision System").click();
    h.run();
    press(&mut h, "Main (2)");
    assert_eq!((system(&h).as_str(), h.state().session.history().len()), ("Main", steps + 1));
    assert!(h.query_by_role_and_label(Role::TextInput, "Description 2").is_some(), "its two are back");
}

#[test]
fn a_system_is_duplicated_renamed_and_deleted_after_asking() {
    let mut h = opened(&format!("{BOX}\n{TWO}"));
    assert!(h.get_by_label("Delete System").accesskit_node().is_disabled(), "the only one");
    press(&mut h, "Duplicate System…");
    press(&mut h, "OK");
    assert_eq!(system(&h), "Main 2");
    press(&mut h, "Rename System…");
    type_into(&mut h, "System Name", "Tender");
    press(&mut h, "OK");
    assert_eq!(system(&h), "Tender");
    // A name another has stays asked for.
    press(&mut h, "New System…");
    type_into(&mut h, "System Name", "Main");
    press(&mut h, "OK");
    assert!(h.query_by_label("There's a revision system `Main` already").is_some());
    press(&mut h, "Cancel");
    press(&mut h, "Delete System");
    assert!(h.query_by_label("Revisions deleted with it: 2").is_some());
    press(&mut h, "Delete System and Revisions");
    assert_eq!((system(&h).as_str(), h.state().session.model.revisions.len()), ("Main", 2));
}

#[test]
fn a_moved_row_moves_among_its_own_systems() {
    let mut h = app(&format!(
        "{BOX}\n{TWO}\nrevision_system {{\"name\": \"B\", \"current\": true}}\nrevision {{\"description\": \"x\"}}\nrevision {{\"description\": \"y\"}}"
    ));
    open(&mut h);
    press(&mut h, "Revision 1");
    assert!(h.get_by_label("Move Up").accesskit_node().is_disabled(), "the first of its system");
    assert!(h.get_by_label("Merge Up").accesskit_node().is_disabled());
    press(&mut h, "Move Down");
    assert_eq!(rows(&h), [row("1", "Permit set"), row("2", "Porch"), row("1", "y"), row("2", "x")]);
}

#[test]
fn draw_a_free_revision_region_in_plan_and_delete_it_without_touching_the_walls() {
    let mut h = wide(BOX);
    press(&mut h, "Annotate");
    press(&mut h, "3D Revision Cloud");
    assert!(matches!(h.state().tool, Tool::RevisionRegion(None)));
    // Keep the intended opposite corner off the 30-degree guide.
    h.state_mut().snaps.angle = 0.0;
    click(&mut h, P2(1500.0, 1500.0));
    assert!(matches!(h.state().tool, Tool::RevisionRegion(Some(_))));
    click(&mut h, P2(6500.0, 4500.0));
    let cloud = h.state().selection[0];
    let model = &h.state().session.model;
    let c = model.project_cloud(cloud).unwrap();
    let [lo, hi] = c.region.unwrap();
    assert!(P2(lo[0], lo[1]).dist(P2(1500., 1500.)) < 1.);
    assert!(P2(hi[0], hi[1]).dist(P2(6500., 4500.)) < 1.);
    assert_eq!([lo[2], hi[2]], [0., 3000.]);
    assert_eq!(model.revisions.len(), 1);
    assert!(c.hosts.is_empty());
    key(&mut h, Key::Delete);
    assert!(h.state().session.model.project_cloud(cloud).is_none());
    assert_eq!(ids(&h, "wall").len(), 4);
}
