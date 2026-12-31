//! Labels in an annotation family's document, as Revit's: the Label tool's click opens Edit Label, whose Category Parameters
//! are the family's and whose Label Parameters are the label's parts, each with its Prefix, Sample Value, Suffix and Break;
//! New Parameter makes one of the family's; a label's double click and Properties' Edit Label open it again; and an older
//! family's `{Parameter}` text opens as a label.
use super::family_views::{click_family, editor, open};
use super::*;
use bimcraft_core::family::{Category, LabelPart};
use egui_kittest::kittest::NodeT;

/// A new Generic Annotation family with the Label tool's click at [20, 10]: Edit Label open on the new label.
fn labelled() -> Harness<'static, BimApp> {
    let mut h = app("");
    h.set_size(vec2(1600., 1000.));
    h.state_mut().new_family(Category::Annotation);
    h.run();
    press(&mut h, "Create");
    h.get_all_by_label("Label").find(|n| n.accesskit_node().role() == Role::Button).unwrap().click();
    h.run();
    click_family(&mut h, [20.0, 10.0, 0.0]);
    h
}

/// The parts of the family's label `i` in the draft, and the `value` it keeps for a build from before parts.
fn label(h: &Harness<BimApp>, i: usize) -> (Vec<LabelPart>, String) {
    let f = editor(h).draft_family().unwrap();
    let l = f.symbols[i].text.clone().unwrap();
    (l.parts, l.value)
}

fn dialog_open(h: &Harness<BimApp>) -> bool {
    h.state().active_family().is_some_and(|ed| ed.label_dialog.is_some())
}

#[test]
fn the_label_tool_opens_edit_label_and_ok_gives_the_label_its_parts() {
    let mut h = labelled();
    assert!(dialog_open(&h), "Edit Label asks what the new label shows");
    h.get_by_label("Width").click();
    h.run();
    press(&mut h, "Add Parameter to Label");
    type_into(&mut h, "Prefix 1", "W=");
    type_into(&mut h, "Suffix 1", " mm");
    press(&mut h, "OK");
    assert!(!dialog_open(&h));
    let (parts, value) = label(&h, 0);
    assert_eq!(parts, vec![LabelPart { parameter: "Width".into(), prefix: "W=".into(), suffix: " mm".into(), ..LabelPart::default() }]);
    assert_eq!(value, "W={Width} mm", "what a build from before parts letters");
    assert_eq!(editor(&h).steps(), 1, "placed and given its parts, one step");
    // Its Properties: Label over its type, and Edit Label, not a Text field.
    assert!(h.query_by_label("Edit Label").is_some());
    assert!(h.query_by_label("Symbol Text 1").is_none());
}

#[test]
fn cancel_takes_a_new_label_away_and_ok_with_nothing_to_show_is_refused() {
    let mut h = labelled();
    press(&mut h, "OK");
    assert!(dialog_open(&h), "a label shows at least one parameter: OK is refused, saying so");
    assert!(h.query_by_label_contains("at least one parameter").is_some());
    press(&mut h, "Cancel");
    assert!(!dialog_open(&h));
    assert!(editor(&h).draft_family().unwrap().symbols.is_empty(), "the new label went with Cancel");
}

#[test]
fn new_parameter_makes_one_of_the_familys_and_the_label_shows_it() {
    let mut h = labelled();
    press(&mut h, "New Parameter…");
    type_into(&mut h, "New Parameter Name", "Drawn By");
    press(&mut h, "Create Parameter");
    press(&mut h, "Add Parameter to Label");
    type_into(&mut h, "Sample Value 1", "AB");
    press(&mut h, "OK");
    let f = editor(&h).draft_family().unwrap();
    let p = f.parameters.iter().find(|p| p.name == "Drawn By").expect("made");
    assert_eq!(p.kind, bimcraft_core::family::Kind::Text);
    let (parts, value) = label(&h, 0);
    assert_eq!(parts[0].sample, "AB");
    assert_eq!(value, "{Drawn By}");
    // A name the family has already is refused, saying so.
    h.state_mut().active_family_mut().unwrap().open_edit_label(0, false);
    h.run();
    press(&mut h, "New Parameter…");
    type_into(&mut h, "New Parameter Name", "Width");
    press(&mut h, "Create Parameter");
    assert!(h.query_by_label_contains("named Width already").is_some());
}

/// Category Parameters listing from `from`, picked in its drop-down.
fn list_from(h: &mut Harness<BimApp>, from: &str) {
    h.get_by_label("Parameters From").click();
    h.run();
    press_near(h, from, "Parameters From");
}

/// The project's shared parameters `names`, of `kind`, for `categories`: written to a dictionary in `dir` and imported, as a
/// shared parameter comes into a project. The dictionary's GUID of each.
fn shared_project_parameters(
    h: &mut Harness<BimApp>,
    dir: &std::path::Path,
    names: &[&str],
    kind: &str,
    categories: &[&str],
) -> Vec<bimcraft_core::ids::Guid> {
    let path = dir.join(format!("{}.bimparams", names.join("-"))).to_string_lossy().into_owned();
    let add: Vec<serde_json::Value> = names.iter().map(|n| serde_json::json!({"name": n, "kind": kind})).collect();
    let s = &mut h.state_mut().session;
    s.execute("dictionary", &serde_json::json!({"path": path, "add": add})).unwrap();
    s.execute("parameter_import", &serde_json::json!({"path": path, "categories": categories})).unwrap();
    h.run();
    let read = bimcraft_core::parameters::table::read_dictionary_file(&path).unwrap();
    names.iter().map(|n| read.parameters.iter().find(|q| q.name == *n).and_then(|q| q.guid).unwrap()).collect()
}

/// The family parameter named `name` in the draft.
fn family_parameter(h: &Harness<BimApp>, name: &str) -> bimcraft_core::family::Parameter {
    editor(h).draft_family().unwrap().parameters.iter().find(|p| p.name == name).cloned().unwrap_or_else(|| panic!("no {name}"))
}

#[test]
fn a_shared_project_parameter_comes_into_the_family_with_its_guid_and_the_label_shows_it() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = labelled();
    let guid = shared_project_parameters(&mut h, dir.path(), &["Drawn By"], "text", &["wall"])[0];
    // One of the project's own, which no dictionary shares, has no GUID a family can share: it isn't listed.
    h.state_mut().run("parameter", serde_json::json!({"name": "Fire Rating", "kind": "text", "categories": ["wall"]}));
    h.run();
    assert!(h.query_by_label("New Parameter…").is_some(), "offered while the family's parameters are listed");
    list_from(&mut h, "Project Parameters");
    assert!(h.query_by_label("New Parameter…").is_none(), "it makes a family parameter, so it goes with the project's");
    assert!(h.query_by_label("Fire Rating").is_none(), "not shared, so not offered");
    h.get_by_label("Drawn By").click();
    h.run();
    press(&mut h, "Add Parameter to Label");
    press(&mut h, "OK");
    let p = family_parameter(&h, "Drawn By");
    assert_eq!(p.shared, Some(guid), "shared, as the project's, so the project fills it in");
    assert_eq!(p.kind, bimcraft_core::family::Kind::Text);
    assert_eq!(label(&h, 0).1, "{Drawn By}");
    // Added again, it is the one the family has now, not another.
    h.state_mut().active_family_mut().unwrap().open_edit_label(0, false);
    h.run();
    list_from(&mut h, "Project Parameters");
    h.get_by_label("Drawn By").click();
    h.run();
    press(&mut h, "Add Parameter to Label");
    press(&mut h, "OK");
    assert_eq!(label(&h, 0).1, "{Drawn By}{Drawn By}");
    assert_eq!(editor(&h).draft_family().unwrap().parameters.iter().filter(|p| p.name == "Drawn By").count(), 1);
}

#[test]
fn a_project_parameter_named_as_one_of_the_familys_own_is_refused_saying_so() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = labelled();
    shared_project_parameters(&mut h, dir.path(), &["Width"], "length", &["wall"]);
    list_from(&mut h, "Project Parameters");
    h.get_by_label("Width").click();
    h.run();
    press(&mut h, "Add Parameter to Label");
    assert!(h.query_by_label_contains("isn't this shared one").is_some());
    assert!(family_parameter(&h, "Width").shared.is_none(), "the family's own stays as it was");
}

#[test]
fn a_dictionarys_parameter_comes_in_from_one_the_project_has_loaded_or_from_its_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Practice.bimparams").to_string_lossy().into_owned();
    let other = dir.path().join("Other.bimparams").to_string_lossy().into_owned();
    let mut h = labelled();
    {
        let s = &mut h.state_mut().session;
        s.execute("dictionary", &serde_json::json!({"path": path, "add": [{"name": "Checked By", "kind": "text"}]})).unwrap();
        s.execute("dictionary_mount", &serde_json::json!({"path": path})).unwrap();
        s.execute("dictionary", &serde_json::json!({"path": other, "add": [{"name": "Sheet Code", "kind": "text", "scope": "type"}]}))
            .unwrap();
    }
    let guid = |file: &str, name: &str| {
        let read = bimcraft_core::parameters::table::read_dictionary_file(file).unwrap();
        read.parameters.iter().find(|q| q.name == name).and_then(|q| q.guid).unwrap()
    };
    h.run();
    // The project's loaded dictionary, by its name.
    list_from(&mut h, "Practice");
    h.get_by_label("Checked By").click();
    h.run();
    press(&mut h, "Add Parameter to Label");
    // A file no project has loaded, by its path.
    list_from(&mut h, "Dictionary File");
    type_into(&mut h, "Dictionary Path", &other);
    h.get_by_label("Sheet Code").click();
    h.run();
    press(&mut h, "Add Parameter to Label");
    press(&mut h, "OK");
    assert_eq!(family_parameter(&h, "Checked By").shared, Some(guid(&path, "Checked By")));
    let code = family_parameter(&h, "Sheet Code");
    assert_eq!(code.shared, Some(guid(&other, "Sheet Code")));
    assert!(!code.instance, "the dictionary's scope");
    assert_eq!(label(&h, 0).1, "{Checked By}{Sheet Code}");
}

#[test]
fn a_label_shows_label_until_it_has_a_parameter_then_the_parameters_name_until_its_sample() {
    let mut h = labelled();
    let says = |h: &Harness<BimApp>| {
        // Drawn as the Family Editor draws it, its samples shown.
        let ed = editor(h);
        let mut f = ed.draft_family().unwrap();
        f.samples = true;
        let marks = bimcraft_core::family::annotation::marks_indexed(&f, &ed.values()).unwrap();
        match marks.into_iter().next().map(|(_, m)| m) {
            Some(bimcraft_core::family::annotation::PaperMark::Label { text, .. }) => text,
            other => panic!("no label: {other:?}"),
        }
    };
    assert_eq!(says(&h), "<Label>", "seen while Edit Label is open on it");
    h.get_by_label("Width").click();
    h.run();
    press(&mut h, "Add Parameter to Label");
    press(&mut h, "OK");
    assert_eq!(says(&h), "Width");
    h.state_mut().active_family_mut().unwrap().open_edit_label(0, false);
    h.run();
    type_into(&mut h, "Sample Value 1", "1200");
    press(&mut h, "OK");
    assert_eq!(says(&h), "1200");
}

const LABELLED: &str = r#"family {"name": "Tag", "category": "annotation", "types": {"Standard": {}},
 "parameters": [{"name": "Width", "value": 100}, {"name": "Height", "value": 50}],
 "text_types": {"Note": {"size": 4}},
 "symbols": [{"text": {"at": [0, 0], "height": 4, "value": "", "text_type": "Note",
                       "parts": [{"parameter": "Width"}, {"parameter": "Height", "prefix": "x"}]}}]}"#;

#[test]
fn a_labels_double_click_opens_edit_label_on_its_parts_which_move_and_go() {
    let mut h = app_at(&LABELLED.replace('\n', " "), 0.02);
    h.set_size(vec2(1600., 1000.));
    h.state_mut().edit_family("Tag");
    h.run();
    let at = editor(&h).views.screen_of([1.0, 0.0, 0.0]).unwrap();
    h.run_steps(15);
    h.hover_at(at);
    h.run();
    for pressed in [true, false, true, false] {
        h.event(Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE });
    }
    h.run();
    assert!(dialog_open(&h), "a label's double click opens Edit Label");
    press(&mut h, "Part 1");
    press(&mut h, "Move Down");
    press(&mut h, "Remove Parameter from Label");
    press(&mut h, "OK");
    let (parts, value) = label(&h, 0);
    assert_eq!(parts, vec![LabelPart { parameter: "Height".into(), prefix: "x".into(), ..LabelPart::default() }]);
    assert_eq!(value, "x{Height}");
    h.state_mut().family_undo();
    h.run();
    assert_eq!(label(&h, 0).0.len(), 2, "one Undo takes the visit back");
}

#[test]
fn an_older_familys_parameter_text_opens_as_a_label() {
    let older = r#"family {"name": "Tag", "category": "annotation", "types": {"Standard": {}},
 "parameters": [{"name": "Width", "value": 100}],
 "symbols": [{"text": {"at": [0, 0], "height": 4, "value": "W={Width} mm"}}]}"#
        .replace('\n', " ");
    let (mut h, _) = open(&older, "Tag");
    h.state_mut().active_family_mut().unwrap().select_symbol(0);
    h.run();
    assert!(h.query_by_label("Edit Label").is_some(), "a label, edited in Edit Label");
    let (parts, value) = label(&h, 0);
    assert_eq!(parts, vec![LabelPart { parameter: "Width".into(), prefix: "W=".into(), suffix: " mm".into(), ..LabelPart::default() }]);
    assert_eq!(value, "W={Width} mm");
}

/// Edit Label on a label of two parts, one picked, and New Parameter asked for, in the three looks, to look at: run with
/// `BIMCRAFT_LABELS_DUMP` a folder.
#[test]
fn edit_label_in_three_looks() {
    let Ok(folder) = std::env::var("BIMCRAFT_LABELS_DUMP") else { return };
    std::fs::create_dir_all(&folder).unwrap_or_else(|e| panic!("{e}"));
    let script = LABELLED.replace('\n', " ").replace(
        r#"{"parameter": "Height", "prefix": "x"}"#,
        r#"{"parameter": "Height", "prefix": "x", "suffix": " mm", "sample": "50", "break": true}"#,
    );
    for (name, dark, light_canvas) in [("light", false, false), ("dark", true, false), ("dark-ui-light-canvas", true, true)] {
        let save = |h: &mut Harness<BimApp>, what: &str| {
            let picture = h.render().unwrap_or_else(|e| panic!("{e}"));
            picture.save(std::path::Path::new(&folder).join(format!("{what}-{name}.png"))).unwrap_or_else(|e| panic!("{e}"));
        };
        let mut h = app(&script);
        h.ctx.set_theme(if dark { egui::ThemePreference::Dark } else { egui::ThemePreference::Light });
        h.state_mut().light_canvas = light_canvas;
        h.set_size(vec2(1600., 1000.));
        h.state_mut().edit_family("Tag");
        h.run();
        h.state_mut().active_family_mut().unwrap().open_edit_label(0, false);
        h.run();
        h.get_by_label("Width").click();
        h.run();
        save(&mut h, "edit-label");
        press(&mut h, "New Parameter…");
        save(&mut h, "edit-label-new-parameter");
        press(&mut h, "Cancel New Parameter");
        let dir = tempfile::tempdir().unwrap();
        shared_project_parameters(&mut h, dir.path(), &["Drawn By", "Checked By"], "text", &["wall"]);
        list_from(&mut h, "Project Parameters");
        save(&mut h, "edit-label-project");
        press(&mut h, "Cancel");
        h.state_mut().active_family_mut().unwrap().select_symbol(0);
        h.run();
        save(&mut h, "label-properties");
        // A new label: Edit Label of no part, and the label saying so behind it.
        press(&mut h, "Create");
        h.get_all_by_label("Label").find(|n| n.accesskit_node().role() == Role::Button).unwrap().click();
        h.run();
        click_family(&mut h, [20.0, 10.0, 0.0]);
        save(&mut h, "edit-label-empty");
    }
}

/// The rows (screen y) of the window's picture near the label at [20, 10] whose pixels `hit` says yes to: the label's
/// lettering's top and bottom on screen.
fn rows_of(h: &mut Harness<BimApp>, hit: impl Fn(image::Rgba<u8>) -> bool) -> Option<(u32, u32)> {
    let at = editor(h).views.screen_of([20.0, 10.0, 0.0]).unwrap();
    let picture = h.render().unwrap();
    let ppp = h.ctx.pixels_per_point();
    let (cx, cy) = ((at.x * ppp) as i64, (at.y * ppp) as i64);
    let reach = (160.0 * ppp) as i64;
    let mut rows: Option<(u32, u32)> = None;
    for (x, y, p) in picture.enumerate_pixels() {
        if (i64::from(x) - cx).abs() < reach && (i64::from(y) - cy).abs() < reach && hit(*p) {
            rows = Some(rows.map_or((y, y), |(a, b)| (a.min(y), b.max(y))));
        }
    }
    rows
}

#[test]
fn a_selected_multi_line_label_is_lit_whole_as_it_is_drawn() {
    let mut h = labelled();
    press(&mut h, "New Parameter…");
    type_into(&mut h, "New Parameter Name", "Drawn By");
    press(&mut h, "Create Parameter");
    press(&mut h, "Add Parameter to Label");
    h.get_by_label("Width").click();
    h.run();
    press(&mut h, "Add Parameter to Label");
    h.get_by_label("Height").click();
    h.run();
    press(&mut h, "Add Parameter to Label");
    pick(&mut h, Role::CheckBox, "Break 1");
    pick(&mut h, Role::CheckBox, "Break 2");
    press(&mut h, "OK");
    // The new label stays selected: let go, it is drawn in black.
    h.state_mut().active_family_mut().unwrap().let_everything_go();
    h.run_steps(3);
    let dark = |p: image::Rgba<u8>| p[0] < 90 && p[1] < 90 && p[2] < 90;
    let (top, bottom) = rows_of(&mut h, dark).expect("the label drawn: its three lines, each its parameter's name");
    h.state_mut().active_family_mut().unwrap().select_symbol(0);
    h.run_steps(3);
    let blue = |p: image::Rgba<u8>| p[2] > 180 && p[0] < 110 && p[1] < 170 && p[2] > p[0] + 80;
    let (lit_top, lit_bottom) = rows_of(&mut h, blue).expect("the label lit");
    let tall = f64::from(bottom - top);
    assert!(f64::from(lit_top.abs_diff(top)) < tall * 0.15, "lit from its first line: {lit_top} against {top}");
    assert!(f64::from(lit_bottom.abs_diff(bottom)) < tall * 0.15, "to its last: {lit_bottom} against {bottom}");
}

#[test]
fn a_title_blocks_project_parameters_are_the_sheets_or_the_project_informations() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = app("");
    h.set_size(vec2(1600., 1000.));
    shared_project_parameters(&mut h, dir.path(), &["Drawn By"], "text", &["sheet"]);
    shared_project_parameters(&mut h, dir.path(), &["Contract"], "text", &["project"]);
    shared_project_parameters(&mut h, dir.path(), &["Fire Rating"], "text", &["wall"]);
    // The sheet's own project parameter, which no dictionary shares, has no GUID a family can share: not listed.
    h.state_mut().run("parameter", serde_json::json!({"name": "Checked Date", "kind": "text", "categories": ["sheet"]}));
    h.state_mut().new_family(Category::TitleBlock);
    h.run();
    press(&mut h, "Create");
    h.get_all_by_label("Label").find(|n| n.accesskit_node().role() == Role::Button).unwrap().click();
    h.run();
    click_family(&mut h, [200.0, 100.0, 0.0]);
    // The family's own: no sheet's or project's there, and no choice between them.
    assert!(h.query_by_label("Sheet Number").is_none() && h.query_by_label("Sheet").is_none());
    list_from(&mut h, "Project Parameters");
    // The sheet's: its built-in parameters and the project's for sheets, not the walls'.
    for name in ["Sheet Number", "Sheet Name", "Scale", "Created By", "Approved By", "Revision", "Date", "Drawn By"] {
        assert!(h.query_all_by_label(name).next().is_some(), "{name}");
    }
    // What the last of the sheet's revisions says, too.
    for name in ["", " Date", " Description", " Issued To", " Issued By"].map(|n| format!("Current Revision{n}")) {
        assert!(h.query_all_by_label(&name).next().is_some(), "{name}");
    }
    assert!(h.query_by_label("Contract").is_none() && h.query_by_label("Fire Rating").is_none());
    assert!(h.query_by_label("Checked Date").is_none(), "the project's own, not shared");
    h.get_by_label("Sheet Name").click();
    h.run();
    press(&mut h, "Add Parameter to Label");
    // The project information's: its built-in ones and the project's for it.
    pick(&mut h, Role::RadioButton, "Project Information");
    for name in ["Project Name", "Client Name", "Contract"] {
        assert!(h.query_all_by_label(name).next().is_some(), "{name}");
    }
    assert!(h.query_by_label("Drawn By").is_none() && h.query_by_label("Sheet Number").is_none());
    // Below the built-in ones: scrolled to, as a user would.
    h.get_by_label("Contract").scroll_to_me();
    h.run();
    h.get_by_label("Contract").click();
    h.run();
    press(&mut h, "Add Parameter to Label");
    press(&mut h, "OK");
    assert_eq!(label(&h, 0).1, "{Sheet Name}{Contract}");
    // A built-in one is the sheet's, not the family's; the project's comes in shared, as the project fills it in.
    let f = editor(&h).draft_family().unwrap();
    assert!(!f.parameters.iter().any(|p| p.name == "Sheet Name"));
    assert!(family_parameter(&h, "Contract").shared.is_some());
}
