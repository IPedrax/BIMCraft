//! Create > Model by Code in the family document: the code window opens on a box from the family's lengths, Save puts the
//! form in the draft (one step of the history) and says what each type makes, a mistake is refused with its line and leaves the
//! draft as it was, Close asks before it drops what isn't saved, Edit Code opens a form's code again, and the code form keeps
//! where its code puts it.
use super::preview_visibility::Pictures;
use super::*;
use egui::accesskit::Role;

const FAMILY: &str = r#"family {"name": "Box", "category": "generic", "parameters": [{"name": "Width", "value": 400}, {"name": "Depth", "value": 200}, {"name": "Height", "value": 900}], "types": {"T": {}, "Wide": {"Width": 800}}, "forms": [{"profile": [[2000, 2000], [2400, 2000], [2400, 2300], [2000, 2300]], "from": 0, "to": 300}]}"#;

fn open() -> Harness<'static, BimApp> {
    let mut s = Session::new();
    s.script(FAMILY).unwrap();
    let mut h = Harness::builder()
        .with_accessibility_check(false)
        .allow_missing_glyphs()
        .with_size([1600.0, 1200.0])
        .with_max_steps(32)
        .with_step_dt(0.05)
        .renderer(Pictures::default())
        .build_ui_state(|ui, app: &mut BimApp| app.show(ui), BimApp::new(s));
    h.run();
    h.state_mut().edit_family("Box");
    h.run();
    h
}

fn editor<'a>(h: &'a Harness<'_, BimApp>) -> &'a crate::editor::FamilyEditor {
    h.state().active_family().expect("a family open")
}

fn editor_mut<'a>(h: &'a mut Harness<'_, BimApp>) -> &'a mut crate::editor::FamilyEditor {
    h.state_mut().active_family_mut().expect("a family open")
}

fn button(h: &mut Harness<BimApp>, label: &str) {
    h.get_by_role_and_label(Role::Button, label).click();
    h.run();
}

/// A button of the code window: the last of its label, the window being drawn after the toolbar's Save and the ribbon.
fn window_button(h: &mut Harness<BimApp>, label: &str) {
    h.get_all_by_role_and_label(Role::Button, label).last().expect("the code window's button").click();
    h.run();
}

fn type_code(h: &mut Harness<BimApp>, code: &str) {
    editor_mut(h).code.as_mut().expect("the code window").text = code.to_string();
    h.run();
}

fn said(h: &Harness<BimApp>) -> (String, bool) {
    let w = editor(h).code_window().expect("the code window");
    crate::editor::code_window::said(w).cloned().expect("Save said something")
}

fn codes(h: &Harness<BimApp>) -> Vec<String> {
    editor(h).draft_family().expect("the draft builds").forms.iter().map(|f| f.code.clone()).collect()
}

#[test]
fn model_by_code_from_the_ribbon_writes_a_form_that_save_puts_in_the_family() {
    let mut h = open();
    let steps = editor(&h).steps();
    button(&mut h, "Model by Code");
    // The window opens on a box from the family's first three lengths; nothing is added until Save.
    let starter = editor(&h).code_window().expect("the code window").text.clone();
    assert!(starter.contains("p.Width") && starter.contains("p.Depth") && starter.contains("p.Height"), "{starter}");
    assert_eq!(codes(&h).len(), 1);
    assert!(h.query_by_label("New Model by Code").is_some(), "its title says it is new");
    type_code(&mut h, "// two parts\n[box(p.Width, p.Depth, p.Height), cylinder(50, 100).move(0, 0, p.Height)]");
    window_button(&mut h, "Save");
    let (text, error) = said(&h);
    assert!(!error, "{text}");
    assert!(text.contains("Type T: 2 solids") && text.contains("Type Wide: 2 solids"), "{text}");
    let now = codes(&h);
    assert_eq!(now.len(), 2);
    assert!(now[1].starts_with("// two parts"));
    assert_eq!(editor(&h).steps(), steps + 1, "one step of the history");
    // The family builds it for each type, as wide as the type says.
    let f = editor(&h).draft_family().unwrap();
    for (t, w) in [("T", 400.0), ("Wide", 800.0)] {
        let values = f.values(t, &Default::default()).unwrap();
        let pieces = f.pieces(&values).unwrap();
        let xs = pieces.iter().skip(1).flat_map(|p| p.tris.iter().flatten().map(|q| q[0]));
        let most = xs.fold(f64::MIN, f64::max);
        assert!((most - w).abs() < 1e-6, "{t}: {most}");
    }
    // Saved again with a change: the same form, changed, another step.
    type_code(&mut h, "box(p.Width, p.Depth, 10)");
    window_button(&mut h, "Save");
    assert_eq!(codes(&h), ["".to_string(), "box(p.Width, p.Depth, 10)".to_string()]);
    assert_eq!(editor(&h).steps(), steps + 2);
    assert!(h.query_by_label("New Model by Code").is_none(), "no longer new");
}

#[test]
fn a_mistake_is_refused_with_its_line_and_the_draft_stays() {
    let mut h = open();
    button(&mut h, "Model by Code");
    type_code(&mut h, "box(p.Width, p.Depth, p.Height)");
    window_button(&mut h, "Save");
    let steps = editor(&h).steps();
    for (code, says) in [
        ("let w = p.Width;\nbox(w, p.Dept, 1)", "line 2"),
        ("box(1, 1,", "line 1"),
        ("box(p.Width, 1, if p.Width > 500 { -1 } else { 1 })", "Type Wide"),
    ] {
        type_code(&mut h, code);
        window_button(&mut h, "Save");
        let (text, error) = said(&h);
        assert!(error && text.contains(says), "{code}: {text}");
        assert_eq!(codes(&h)[1], "box(p.Width, p.Depth, p.Height)", "{code}: the form as it was");
        assert_eq!(editor(&h).steps(), steps, "{code}: no step");
    }
}

#[test]
fn a_parameter_clicked_goes_in_where_the_cursor_is_and_the_next_after_it() {
    let mut h = open();
    button(&mut h, "Model by Code");
    type_code(&mut h, "box(, 1, 1)");
    // The cursor after `box(`, as a click in the code would leave it.
    editor_mut(&mut h).code.as_mut().unwrap().set_cursor(4);
    button(&mut h, "Width");
    button(&mut h, "Depth");
    assert_eq!(editor(&h).code_window().unwrap().text, "box(p.Widthp.Depth, 1, 1)");
}

#[test]
fn close_asks_before_it_drops_what_is_not_saved() {
    let mut h = open();
    button(&mut h, "Model by Code");
    type_code(&mut h, "box(1, 1, 1)");
    window_button(&mut h, "Close");
    assert!(editor(&h).code_window().is_some(), "still open: it asks");
    window_button(&mut h, "Keep Editing");
    assert!(editor(&h).code_window().is_some());
    window_button(&mut h, "Close");
    window_button(&mut h, "Close Without Saving");
    assert!(editor(&h).code_window().is_none());
    assert_eq!(codes(&h).len(), 1, "nothing added");
    // Saved, Close closes at once.
    button(&mut h, "Model by Code");
    window_button(&mut h, "Save");
    window_button(&mut h, "Close");
    assert!(editor(&h).code_window().is_none());
    assert_eq!(codes(&h).len(), 2);
}

#[test]
fn edit_code_opens_a_forms_code_again_and_its_place_is_its_codes() {
    let mut h = open();
    button(&mut h, "Model by Code");
    type_code(&mut h, "box(p.Width, p.Depth, p.Height)");
    window_button(&mut h, "Save");
    window_button(&mut h, "Close");
    editor_mut(&mut h).select_only_form(1);
    h.run();
    button(&mut h, "Edit Code");
    let w = editor(&h).code_window().expect("Edit Code opened it");
    assert_eq!(w.text, "box(p.Width, p.Depth, p.Height)");
    // Its contextual tab is its own, and its icon its tool's.
    assert!(h.query_all_by_label("Modify | Model by Code").next().is_some());
    assert_eq!(editor(&h).form_icons()[1], crate::icons::Icon::ModelByCode);
    // It has no plane to move it onto.
    assert!(h.get_by_role_and_label(Role::Button, "Edit Work Plane").accesskit_node().is_disabled());
}

/// The code window over the family's {3D} in the three looks and both profiles, its code saved and then a mistake said:
/// saved where `BIMCRAFT_MODEL_BY_CODE_DUMP` says (only then).
#[test]
fn model_by_code_window_screenshots() {
    let Ok(dir) = std::env::var("BIMCRAFT_MODEL_BY_CODE_DUMP") else { return };
    std::fs::create_dir_all(&dir).unwrap();
    let dir = std::path::Path::new(&dir);
    // Beside the extrusion, which the view is fitted to.
    let code = "// A glazed leaf: its frame, and the glass where the type says.\nlet w = p.Width;\nlet h = p.Height;\nfn here(s) { s.move(2600, 2000, 0) }\nlet frame = box(w, 60, h) - box(w - 120, 60, h - 120).move(60, 0, 60);\n[here(frame), here(box(w - 120, 8, h - 120).move(60, 26, 60).material(\"Glass\")), here(cylinder(12, 120).rotate_x(90).move(w - 60, 0, h / 2))]";
    for (profile, rev) in [("rev", true), ("bimcraft", false)] {
        for (look, dark, light_canvas) in [("light", false, false), ("dark", true, false), ("dark-ui-light-canvas", true, true)] {
            let mut h = if rev { app(FAMILY) } else { bimcraft(FAMILY) };
            h.set_size(vec2(1600.0, 1000.0));
            h.state_mut().edit_family("Box");
            h.ctx.set_theme(if dark { egui::ThemePreference::Dark } else { egui::ThemePreference::Light });
            h.state_mut().light_canvas = light_canvas;
            h.run();
            editor_mut(&mut h).new_code(false);
            h.run();
            type_code(&mut h, code);
            window_button(&mut h, "Save");
            for _ in 0..3 {
                h.run();
            }
            h.render().unwrap().save(dir.join(format!("model-by-code-{profile}-{look}.png"))).unwrap();
            type_code(&mut h, &code.replace("p.Height", "p.Hieght"));
            window_button(&mut h, "Save");
            for _ in 0..3 {
                h.run();
            }
            h.render().unwrap().save(dir.join(format!("model-by-code-{profile}-{look}-error.png"))).unwrap();
        }
    }
}
