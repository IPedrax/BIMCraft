//! Plugins in the window: their tab on the ribbon, its buttons, and the Plugins window that switches one off.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;

use bimcraft_core::sample::SAMPLE;
use bimcraft_plugin::Plugins;
use serde_json::json;

use crate::plugins::{ReportFormat, report_parts};

use super::*;

/// A folder whose module is the sample plugin's build named beside it: the app's own `refresh` then finds it,
/// as it would a plugin a user built. Without the build it writes nothing and says so: the window's tests then skip.
fn folder(path: &Path) -> Option<()> {
    let module = bimcraft_plugin::testing::sample_wasm_or_skip()?;
    let plugin = path.join("sample");
    std::fs::create_dir_all(&plugin).unwrap();
    std::fs::write(plugin.join("sample_plugin.wasm"), module).unwrap();
    let manifest = json!({
        "id": "sample",
        "version": "0.1.0",
        "name": "Sample",
        "abi": 1,
        "module": "sample_plugin.wasm",
        "functions": [
            {"id": "summary", "label": "Area Summary", "tab": "Areas", "panel": "Rooms", "order": 1},
            {"id": "write_note", "label": "Write Area Note", "tab": "Areas", "panel": "Rooms", "order": 2}
        ]
    });
    std::fs::write(plugin.join("plugin.json"), serde_json::to_string_pretty(&manifest).unwrap()).unwrap();
    Some(())
}

/// The window's plugins for `path`, read as the app reads them.
/// The window with the folder's plugins, or none when the sample plugin wasn't built: a test then skips.
fn window_with_plugins(path: &Path) -> Option<Harness<'static, BimApp>> {
    bimcraft_plugin::testing::sample_wasm_or_skip()?;
    Some(app_with_plugins(path))
}

/// What the Plugins window's row and a ribbon button call, without the drawing: the grant (as `permit_plugin` keeps it)
/// and a function run as its button runs it. The window itself is what the tests above draw.
impl BimApp {
    fn set_permission_for_test(&mut self, id: &str, permission: &str, granted: bool) {
        self.plugins.set_permission(id, permission, granted).unwrap();
        self.plugins.register(&mut self.session);
        self.plugin_tabs = self.plugins.tabs();
    }

    fn run_plugin_for_test(&mut self, id: &str, label: &str, ctx: &egui::Context) {
        self.run_plugin_function(id, label.to_string(), ctx);
    }
}

/// Manage > Plugins: in a window this wide the tab's last panels are folded, each a list under its name.
fn open_plugins(h: &mut Harness<BimApp>) {
    press(h, "Manage");
    if h.query_by_label("Plugins").is_none() {
        press(h, "Macros ▾");
    }
    press(h, "Plugins");
}

fn app_with_plugins(path: &Path) -> Harness<'static, BimApp> {
    let plugins = Plugins::load_from(Some(path));
    assert!(plugins.plugins[0].status.is_loaded(), "{:?}", plugins.plugins[0].status);
    let mut h = app(SAMPLE);
    h.state_mut().use_plugins(plugins);
    h.run();
    h
}

/// Gives the folder's sample plugin the panel of the specification's shape: a label, a level, a button, a table and a
/// read-only text. Its functions are the ones the built module has, so its calls run.
fn add_panel(path: &Path) -> Option<()> {
    let manifest = path.join("sample").join("plugin.json");
    let mut value: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&manifest).ok()?).ok()?;
    value["abi"] = json!(2);
    value["panels"] = json!([{
        "id": "areas",
        "title": "Area Summary",
        "dock": "right",
        "on_open": "summary",
        "refresh": "summary",
        "widgets": [
            {"type": "label", "text": "Totals by level"},
            {"type": "level", "id": "level", "label": "Level"},
            {"type": "button", "id": "run", "label": "Summarise", "function": "summary"},
            {"type": "table", "id": "rows", "columns": [{"key": "what", "label": "What"}]},
            {"type": "text", "id": "note", "label": "Summary", "readonly": true}
        ]
    }]);
    std::fs::write(&manifest, serde_json::to_string_pretty(&value).ok()?).ok()
}

/// The palette of the panel named `name`, when the registry has it.
fn panel_palette(name: &str) -> Option<crate::dock::Palette> {
    crate::dock::Palette::named(name, &crate::dock::Palette::known())
}

#[test]
fn the_plugins_window_asks_for_file_access_and_the_user_grants_it() {
    // The row is built from the manifest alone: it needs no built module.
    let dir = tempfile::tempdir().unwrap();
    let Some(()) = folder(dir.path()) else { return };
    // The manifest asks for the permission; nothing is granted until the user says so.
    let manifest = dir.path().join("sample").join("plugin.json");
    let mut value: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&manifest).unwrap()).unwrap();
    value["permissions"] = json!(["files"]);
    value["description"] = json!("Counts the rooms' areas and writes the total back.");
    std::fs::write(&manifest, serde_json::to_string_pretty(&value).unwrap()).unwrap();
    let mut h = app(SAMPLE);
    h.state_mut().use_plugins(Plugins::load_from(Some(dir.path())));
    h.run();
    open_plugins(&mut h);
    h.run();
    // The window says which plugin asks and why, and that it may not yet.
    assert!(h.query_by_label("File access").is_some(), "the window asks");
    assert!(h.query_by_label_contains("Counts the rooms").is_some(), "with the plugin's own reason");
    assert!(!h.state().plugins.permission_granted("sample", "files"));
    press(&mut h, "Allow file access");
    h.run();
    h.run();
    assert!(dir.path().join("state.json").is_file(), "the grant is kept beside the folder's plugins");
    assert!(h.query_by_label("Revoke file access").is_some(), "and the row says it is allowed");
    h.get_by_label("Revoke file access").click();
    h.run();
    h.run();
    let kept = std::fs::read_to_string(dir.path().join("state.json")).unwrap();
    assert!(!kept.contains("files"), "taken back: {kept}");
}

#[test]
fn a_plugins_panels_are_listed_under_its_tab_in_the_panels_menu() {
    let dir = tempfile::tempdir().unwrap();
    folder(dir.path());
    let Some(mut h) = window_with_plugins(dir.path()) else { return };
    let pos = h.get_by_role_and_label(Role::Button, "Build ▾").rect().center();
    right_click_at(&mut h, pos);
    press(&mut h, "Other Tabs");
    press(&mut h, "Areas");
    h.get_by_role_and_label(Role::CheckBox, "Rooms").click();
    h.run();
    assert!(h.state().panels_hidden.contains("tab:plugin:Areas/Rooms"), "the plugin's panel is hidden by its own key");
}

#[test]
fn the_plugins_window_allows_updating_and_shows_the_channel() {
    let dir = tempfile::tempdir().unwrap();
    let Some(()) = folder(dir.path()) else { return };
    let manifest = dir.path().join("sample").join("plugin.json");
    let mut value: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&manifest).unwrap()).unwrap();
    value["permissions"] = json!(["update"]);
    value["update"] = json!({
        "feed": "https://example.org/sample/latest.json",
        "public_key": "ed25519:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=",
    });
    std::fs::write(&manifest, serde_json::to_string_pretty(&value).unwrap()).unwrap();
    let mut h = app(SAMPLE);
    h.state_mut().use_plugins(Plugins::load_from(Some(dir.path())));
    h.run();
    open_plugins(&mut h);
    h.run();
    // The row names the channel and the key before anything is allowed, and says what allowing means.
    assert!(h.query_by_label("Plugin updates").is_some());
    assert!(h.query_by_label_contains("example.org").is_some());
    assert!(h.query_by_label_contains("ed25519:").is_some());
    assert!(h.query_by_label_contains("replace its own code").is_some());
    assert!(!h.state().plugins.permission_granted("sample", "update"));
    press(&mut h, "Enable automatic updates");
    h.run();
    h.run();
    assert!(h.state().plugins.permission_granted("sample", "update"));
    assert!(h.query_by_label("Check for update").is_some());
    assert!(h.query_by_label("Disable automatic updates").is_some());
    assert!(h.query_by_label_contains("Automatic updates: on").is_some());
    let kept = std::fs::read_to_string(dir.path().join("state.json")).unwrap();
    assert!(kept.contains("update"), "{kept}");
    // Turning it off writes the state at once; a restart then has no grant to act on.
    press(&mut h, "Disable automatic updates");
    h.run();
    h.run();
    assert!(!h.state().plugins.permission_granted("sample", "update"));
    assert!(h.query_by_label_contains("Automatic updates: off").is_some());
    let kept: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(dir.path().join("state.json")).unwrap()).unwrap();
    assert!(kept["permissions"].as_object().unwrap().is_empty(), "{kept}");
}

#[test]
fn the_update_confirmation_says_why_it_needs_a_yes() {
    let mut h = app(SAMPLE);
    h.state_mut().plugin_update_prompt = Some(bimcraft_plugin::update::ConsentPrompt {
        plugin: "sample".into(),
        reasons: vec!["the publisher's key changed".into(), "the new version asks for files".into()],
        ..Default::default()
    });
    h.run();
    assert!(h.query_by_label_contains("the publisher's key changed").is_some());
    assert!(h.query_by_label_contains("asks for files").is_some());
    press(&mut h, "Cancel");
    assert!(h.state().plugin_update_prompt.is_none(), "Cancel installs nothing");
}

#[test]
fn find_lists_a_plugin_s_function_and_runs_it_as_its_button_does() {
    let dir = tempfile::tempdir().unwrap();
    folder(dir.path());
    let Some(mut h) = window_with_plugins(dir.path()) else { return };
    // Ctrl+K finds the plugin's function by its label and the plugin's name.
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::K);
    h.run();
    assert!(h.state().find.is_some(), "Ctrl+K opens Find");
    h.event(egui::Event::Text("summ".to_string()));
    h.run();
    h.get_by_label_contains("Summary · Sample").click();
    h.run();
    // Enter runs the first match, which is the plugin's function: it answers from the model, as the ribbon button does.
    key(&mut h, egui::Key::Enter);
    h.run();
    assert!(!h.state().status.error, "{}", h.state().status.text);
    assert!(h.state().find.is_none(), "and Find closes");
}

#[test]
fn a_plugin_function_that_needs_a_file_asks_for_it_in_the_system_dialog() {
    let dir = tempfile::tempdir().unwrap();
    let Some(()) = folder(dir.path()) else { return };
    // The same as the plugin's own `open_file`: a function whose manifest makes `path` required.
    let manifest = dir.path().join("sample").join("plugin.json");
    let mut value: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&manifest).unwrap()).unwrap();
    value["permissions"] = json!(["files"]);
    value["functions"].as_array_mut().unwrap().push(json!({
        "id": "open_file", "label": "Open File", "tab": "Areas", "panel": "Rooms", "order": 3,
        "params": {"type": "object", "properties": {"path": {"type": "string"}}, "required": ["path"]}
    }));
    std::fs::write(&manifest, serde_json::to_string_pretty(&value).unwrap()).unwrap();
    let Some(mut h) = window_with_plugins(dir.path()) else { return };
    let project = dir.path().join("Other.bimcraft");
    std::fs::write(&project, h.state().session.model.to_json().unwrap()).unwrap();

    // Without the permission the click says what to allow and begins no dialog at all: a folder the plugin may not
    // read is not put in front of the user.
    let ctx = h.ctx.clone();
    let status = {
        let app = h.state_mut();
        app.run_plugin_for_test("plugin:sample:open_file", "Open File", &ctx);
        app.status.text.clone()
    };
    assert!(crate::dialog::BEGUN.with(|b| b.borrow_mut().pop()).is_none(), "no file dialog without the permission");
    assert!(status.contains("Allow file access"), "the window says what to do: {status}");
    assert!(status.contains("Sample"), "and names the plugin: {status}");
    assert!(h.state().plugin_pick.is_none(), "nothing waits for a file");

    // Allowed, the click asks for the file and runs the function with it.
    h.state_mut().set_permission_for_test("sample", "files", true);
    let ctx = h.ctx.clone();
    h.state_mut().run_plugin_for_test("plugin:sample:open_file", "Open File", &ctx);
    let tx = crate::dialog::BEGUN.with(|b| b.borrow_mut().pop()).expect("the click begins a file dialog");
    tx.send(Some(vec![project.clone()])).unwrap();
    h.run();
    h.run();
    assert!(!h.state().status.error, "{}", h.state().status.text);
    assert!(h.state().session.path.as_deref() == Some(project.as_path()), "the project is the file the dialog gave");
}

#[test]
fn a_plugin_tab_is_on_the_ribbon_and_its_button_runs_the_plugin() {
    let dir = tempfile::tempdir().unwrap();
    folder(dir.path());
    let Some(mut h) = window_with_plugins(dir.path()) else { return };
    assert!(h.query_by_label("Areas").is_some(), "the plugin's tab is in the ribbon");
    press(&mut h, "Areas");
    let before = h.state().session.history().len();
    press(&mut h, "Area Summary");
    assert!(!h.state().status.error, "{}", h.state().status.text);
    assert_eq!(h.state().session.history().len(), before, "a read makes no undo step");
    // The plugin's command is a command of the session, with its plugin marked for agents.
    let catalog = h.state().session.catalog();
    let entry = catalog.as_array().unwrap().iter().find(|c| c["id"] == json!("plugin:sample:summary")).cloned().unwrap();
    assert_eq!(entry["plugin"], json!("sample"));
}

#[test]
fn a_new_project_keeps_the_plugins_their_tab_and_their_commands() {
    let dir = tempfile::tempdir().unwrap();
    folder(dir.path());
    let Some(mut h) = window_with_plugins(dir.path()) else { return };
    assert!(h.query_by_label("Areas").is_some());
    // File > New > Project: New is a list of Project and Family here.
    new_project(&mut h);
    assert!(h.state().session.model.name == "Project", "a new project");
    assert_eq!(h.state().plugin_tabs.len(), 1, "the plugin's tab stays");
    assert_eq!(h.state().plugins.plugins[0].status, bimcraft_plugin::Status::Loaded);
    assert!(h.state().session.external_command("plugin:sample:summary").is_some(), "its commands stay registered");
    assert!(h.query_by_label("Areas").is_some(), "and the tab is drawn again");
}

fn open_report(h: &mut Harness<'static, BimApp>, title: &str, text: &str, format: ReportFormat) {
    h.state_mut().open_plugin_report(title.to_string(), text, format);
    h.run();
}

fn opened_pages(h: &Harness<BimApp>) -> Vec<String> {
    h.output()
        .platform_output
        .commands
        .iter()
        .filter_map(|c| if let egui::OutputCommand::OpenUrl(u) = c { Some(u.url.clone()) } else { None })
        .collect()
}

fn dialog_has_search(h: &Harness<BimApp>) -> bool {
    use egui_kittest::kittest::By;
    h.query_all(By::new().role(Role::TextInput)).any(|node| {
        let node = node.accesskit_node();
        node.label().as_deref() == Some("Search") || node.placeholder() == Some("Search")
    })
}

fn apply_dialog(h: &mut Harness<'static, BimApp>, dialog: serde_json::Value) {
    h.state_mut().apply_plugin_dialog("sample", &dialog, None);
    h.run();
}

/// A window with one loaded ABI 5 plugin that needs no built fixture: a tiny WAT module that answers `described`
/// to `describe` and the same JSON to every call, under a minimal manifest.
fn window_with_described(dir: &Path, described: &str) -> Harness<'static, BimApp> {
    let plugin = dir.join("sample");
    std::fs::create_dir_all(&plugin).unwrap();
    let manifest = json!({"id": "sample", "version": "0.1.0", "name": "Sample", "abi": 5, "module": "plugin.wasm"});
    std::fs::write(plugin.join("plugin.json"), serde_json::to_string_pretty(&manifest).unwrap()).unwrap();
    let data = described.replace('"', "\\\"");
    let module = wat::parse_str(format!(
        r#"(module
             (memory (export "memory") 1)
             (data (i32.const 16) "{data}")
             (func (export "bimcraft_alloc") (param i32) (result i32) (i32.const 1024))
             (func (export "bimcraft_run") (param i32 i32 i32 i32) (result i64)
               (i64.or (i64.shl (i64.const 16) (i64.const 32)) (i64.const {len}))))"#,
        len = described.len()
    ))
    .unwrap();
    let plugins = Plugins::load_from_with_module(Some(dir), module);
    assert!(plugins.plugins.first().is_some_and(|p| p.status.is_loaded()), "{:?}", plugins.plugins.first().map(|p| &p.status));
    let mut h = app(SAMPLE);
    h.state_mut().use_plugins(plugins);
    h.run();
    h
}

/// A window with one loaded ABI 5 plugin that needs no built fixture: a tiny WAT module that describes a `summary`
/// function and answers the same JSON to every call, under a minimal manifest.
fn window_with_wat_plugin(dir: &Path) -> Harness<'static, BimApp> {
    let described = r#"{"settings":null,"panels":[],"functions":[{"id":"summary","label":"Area Summary"}]}"#;
    window_with_described(dir, described)
}

#[test]
fn a_describe_answer_with_a_dialog_function_loads_and_its_dialog_opens() {
    use bimcraft_plugin::FunctionUi;

    let dir = tempfile::tempdir().unwrap();
    let described = r#"{"settings":null,"panels":[],"functions":[{"id":"open_materials","label":"Materials","ui":"dialog"}]}"#;
    let mut h = window_with_described(dir.path(), described);
    let loaded = h.state().plugins.plugins.first().expect("a loaded plugin");
    assert!(loaded.status.is_loaded(), "{:?}", loaded.status);
    let f = loaded.manifest.functions.first().expect("its function");
    assert_eq!(f.id, "open_materials");
    assert_eq!(f.ui, FunctionUi::Dialog);
    assert!(!f.ui.on_ribbon(), "a dialog function has no ribbon button");
    assert!(h.state().session.external_command("plugin:sample:open_materials").is_some(), "its command is registered");
    let ribbon_ids: Vec<String> =
        h.state().plugins.tabs().iter().flat_map(|t| &t.panels).flat_map(|p| &p.commands).map(|c| c.id.clone()).collect();
    assert!(!ribbon_ids.iter().any(|id| id == "plugin:sample:open_materials"), "{ribbon_ids:?}");
    // The plugin's notice dialog opens with its warning, link and empty list, as the Free limit does.
    apply_dialog(
        &mut h,
        json!({
            "title": "Free monthly runs used up",
            "message": "Upgrade to Pro for unlimited runs.",
            "tone": "warning",
            "search": false,
            "rows": [],
            "link": {"url": "https://bimcraft-scripts.pages.dev/pricing", "label": "Buy Pro"}
        }),
    );
    assert!(h.state().plugin_dialog.is_some(), "the dialog is shown");
    assert!(h.query_by_label("Free monthly runs used up").is_some());
    assert!(h.query_by_label("Warning").is_some());
    assert!(h.query_by_label("Buy Pro").is_some());
}

#[test]
fn a_toned_dialog_link_opens_only_on_the_link_click_and_closes_the_window() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = window_with_wat_plugin(dir.path());
    let url = "https://bimcraft-scripts.pages.dev/pricing";
    let dialog = json!({
        "title": "Free monthly runs used up",
        "message": "Upgrade to Pro for unlimited runs.",
        "tone": "warning",
        "search": false,
        "empty": "Nothing here",
        "rows": [],
        "link": {"url": url, "label": "Buy Pro"}
    });
    apply_dialog(&mut h, dialog);
    assert!(h.query_by_label("Free monthly runs used up").is_some());
    assert!(h.query_by_label("Upgrade to Pro for unlimited runs.").is_some());
    assert!(h.query_by_label("Warning").is_some(), "the tone has a label and symbol, not only colour");
    assert!(h.query_by_label("Buy Pro").is_some());
    assert!(h.query_by_label("Close").is_some());
    assert!(!dialog_has_search(&h), "no search field for an empty list");
    assert!(h.query_by_label("No items").is_none(), "no fallback empty line for an empty list");
    assert!(h.query_by_label("Nothing here").is_none(), "nor the plugin's empty text");
    assert!(opened_pages(&h).is_empty(), "showing the dialog never opens its link");
    h.get_by_label("Buy Pro").click();
    h.step();
    assert_eq!(opened_pages(&h), [url.to_string()]);
    assert!(h.state().plugin_dialog.is_none(), "following the link closes the window");
}

#[test]
fn close_and_escape_close_a_dialog_with_a_link_without_opening_it() {
    let url = "https://bimcraft-scripts.pages.dev/pricing";
    let notice = || {
        json!({
            "title": "Free monthly runs used up",
            "message": "Upgrade to Pro for unlimited runs.",
            "tone": "warning",
            "search": false,
            "rows": [],
            "link": {"url": url, "label": "Buy Pro"}
        })
    };
    let dir = tempfile::tempdir().unwrap();
    let mut h = window_with_wat_plugin(dir.path());
    apply_dialog(&mut h, notice());
    press(&mut h, "Close");
    assert!(h.state().plugin_dialog.is_none());
    assert!(opened_pages(&h).is_empty(), "Close never opens the link");

    // Escape, in a window of its own: no click has moved the focus or the pointer before it.
    let dir = tempfile::tempdir().unwrap();
    let mut h = window_with_wat_plugin(dir.path());
    apply_dialog(&mut h, notice());
    key(&mut h, Key::Escape);
    assert!(h.state().plugin_dialog.is_none());
    assert!(opened_pages(&h).is_empty(), "Escape never opens the link");
}

#[test]
fn dialog_tones_show_their_own_label_and_old_dialogs_keep_their_list() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = window_with_wat_plugin(dir.path());
    for (tone, label) in [("warning", "Warning"), ("error", "Error"), ("success", "Success")] {
        apply_dialog(&mut h, json!({"title": "Notice", "message": "Tone body", "tone": tone, "rows": []}));
        assert!(h.query_by_label("Tone body").is_some());
        assert!(h.query_by_label(label).is_some(), "tone {tone} has its label");
        press(&mut h, "Close");
        assert!(h.state().plugin_dialog.is_none());
    }
    // A dialog without `tone` keeps the old neutral look and its rows and actions work as before.
    apply_dialog(
        &mut h,
        json!({
            "title": "Choose one",
            "message": "Pick a row",
            "rows": [{"id": "one", "title": "One row", "actions": [{"label": "Summarise", "function": "summary"}]}]
        }),
    );
    assert!(h.query_by_label_contains("One row").is_some());
    assert!(h.query_by_label("Summarise").is_some());
    assert!(h.query_by_label("Info").is_none(), "the default tone adds no banner");
    press(&mut h, "Summarise");
    assert!(h.state().plugin_dialog.is_none(), "the action closes the dialog");
    assert!(opened_pages(&h).is_empty());
}

#[test]
fn a_broken_dialog_link_is_refused_and_logged_without_opening_a_window() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = window_with_wat_plugin(dir.path());
    apply_dialog(&mut h, json!({"title": "Bad link", "message": "not shown", "rows": [], "link": {"url": "javascript:alert(1)"}}));
    assert!(h.state().plugin_dialog.is_none(), "a refused dialog opens no window");
    assert!(h.query_by_label("not shown").is_none());
    assert!(opened_pages(&h).is_empty());
    assert!(
        h.state()
            .plugins
            .log()
            .iter()
            .any(|entry| entry.level == bimcraft_plugin::Level::Warning && entry.text.contains("dialog.link.url")),
        "the refusal is one line in the plugin log: {:?}",
        h.state().plugins.log()
    );
}

#[test]
fn the_first_click_closes_a_plugin_report_on_a_slow_frame() {
    let mut h = app_at(SAMPLE, 1.0);
    open_report(&mut h, "Report", "# Report\n\n- one\n", ReportFormat::Markdown);
    assert!(h.state().plugin_report.is_some(), "the report is open");
    let at = named_node(&h, "Close").rect().center();
    deliver(&mut h, vec![Event::PointerMoved(at), button(at, true), button(at, false)]);
    assert!(h.state().plugin_report.is_none(), "one click on Close closes the report on a 1 s frame");
}

#[test]
fn a_report_click_split_across_two_slow_frames_still_closes_it() {
    let mut h = app_at(SAMPLE, 1.0);
    open_report(&mut h, "Report", "plain", ReportFormat::Text);
    let at = named_node(&h, "Close").rect().center();
    deliver(&mut h, vec![Event::PointerMoved(at), button(at, true)]);
    deliver(&mut h, vec![button(at, false)]);
    assert!(h.state().plugin_report.is_none(), "the release in the next 1 s frame is still a click");
}

#[test]
fn escape_closes_a_markdown_report_on_a_slow_frame() {
    let mut h = app_at(SAMPLE, 1.0);
    open_report(&mut h, "Report", "# Report\n\n- one\n", ReportFormat::Markdown);
    assert!(h.state().plugin_report.is_some(), "the report is open");
    let escape = |pressed| Event::Key { key: Key::Escape, pressed, modifiers: Modifiers::NONE, repeat: false, physical_key: None };
    deliver(&mut h, vec![escape(true), escape(false)]);
    assert!(h.state().plugin_report.is_none(), "Escape closes the Markdown report on the first press, even on a 1 s frame");
}

#[test]
fn escape_with_the_system_file_dialog_open_leaves_the_report_open() {
    let mut h = app(SAMPLE);
    open_report(&mut h, "Report", "# Report\n\n- one\n", ReportFormat::Markdown);
    let ctx = h.ctx.clone();
    h.state_mut().ask_file(&ctx, rfd::AsyncFileDialog::new(), true, |_, _| {});
    let tx = crate::dialog::BEGUN.with(|b| b.borrow_mut().pop()).expect("the system dialog began");
    h.step();
    assert!(h.state().dialog.is_some(), "the system dialog is open");
    let escape = |pressed| Event::Key { key: Key::Escape, pressed, modifiers: Modifiers::NONE, repeat: false, physical_key: None };
    deliver(&mut h, vec![escape(true), escape(false)]);
    assert!(h.state().plugin_report.is_some(), "Escape belongs to the system dialog, not the report");
    tx.send(None).unwrap();
    h.run();
    assert!(h.state().dialog.is_none() && h.state().plugin_report.is_some(), "cancelling the system dialog leaves the report open");
}

#[test]
fn a_slow_frame_click_runs_a_plugin_button_on_the_first_click() {
    let dir = tempfile::tempdir().unwrap();
    let Some(()) = folder(dir.path()) else { return };
    let script = format!("{BOX}\nroom {{\"point\": [4000, 3000], \"name\": \"Hall\"}}");
    let mut h = app_at(&script, 1.0);
    h.state_mut().use_plugins(Plugins::load_from(Some(dir.path())));
    h.run();
    let tab = named_node(&h, "Areas").rect().center();
    deliver(&mut h, vec![Event::PointerMoved(tab), button(tab, true), button(tab, false)]);
    assert!(matches!(h.state().tab, Tab::Plugin(_)), "the plugin tab switches on the first click");
    h.step();
    let before = ids(&h, "text").len();
    let run = named_node(&h, "Write Area Note").rect().center();
    deliver(&mut h, vec![Event::PointerMoved(run), button(run, true), button(run, false)]);
    assert!(!h.state().status.error, "{}", h.state().status.text);
    assert_eq!(ids(&h, "text").len(), before + 1, "one click ran the plugin function and it wrote its note");
}

#[test]
fn a_plain_string_report_is_still_text() {
    let mut h = app(SAMPLE);
    open_report(&mut h, "Report", "Levels: 2\nWalls: 12", ReportFormat::Text);
    assert!(h.query_by_label("Levels: 2").is_some());
    assert!(h.query_by_label("Walls: 12").is_some());
}

#[test]
fn markdown_report_renders_headings_lists_and_tables() {
    let mut h = app(SAMPLE);
    let source = "# Report\n\n## Levels\n\n- Ground\n- First\n\n| Category | Count |\n|---|---:|\n| Walls | 12 |\n";
    open_report(&mut h, "Report", source, ReportFormat::Markdown);
    // The dialog's title and the H1 both read `Report`.
    assert!(h.query_all_by_label("Report").count() >= 2);
    assert!(h.query_by_label("Levels").is_some());
    assert!(h.query_by_label("Ground").is_some());
    assert!(h.query_by_label("Category").is_some(), "the table's header is a cell, not a line of its source");
    assert!(h.query_by_label("Walls").is_some());
    assert!(h.query_by_label("| Category | Count |").is_none(), "the source is not drawn as monospace lines");
}

#[test]
fn an_unknown_report_format_is_refused_and_only_a_string_or_an_object_is_a_report() {
    assert!(report_parts(&json!({"text": "x", "format": "html"})).is_err());
    assert!(report_parts(&json!({})).is_err(), "an empty object has no text");
    assert!(report_parts(&json!({"text": 7})).is_err());
    assert!(report_parts(&json!(7)).is_err());
    let (text, format) = report_parts(&json!("plain")).unwrap();
    assert_eq!((text.as_str(), format), ("plain", ReportFormat::Text));
    let (text, format) = report_parts(&json!({"text": "# Report", "format": "markdown"})).unwrap();
    assert_eq!((text.as_str(), format), ("# Report", ReportFormat::Markdown));
    let (_, format) = report_parts(&json!({"text": "plain"})).unwrap();
    assert_eq!(format, ReportFormat::Text, "a missing format is text");
}

#[test]
fn report_text_longer_than_the_limit_is_cut_once_and_warned() {
    let mut h = app(SAMPLE);
    let source = "a".repeat(300 * 1024);
    open_report(&mut h, "Report", &source, ReportFormat::Text);
    let report = h.state().plugin_report.as_ref().expect("the report is open");
    assert_eq!(report.source().len(), 256 * 1024);
    assert!(h.query_by_label_contains("cut").is_some(), "the window says it was cut");
}

#[test]
fn broken_markdown_falls_back_to_plain_text() {
    let mut h = app(SAMPLE);
    open_report(&mut h, "Report", "```\nnever closed\n", ReportFormat::Markdown);
    assert!(h.query_by_label_contains("couldn't be read").is_some());
    assert!(h.query_by_label("```").is_some(), "the source is shown as text");
}

#[test]
fn copy_takes_the_source_markdown_not_the_rendered_text() {
    let mut h = app(SAMPLE);
    let source = "# Report\n\n| Category | Count |\n|---|---:|\n| Walls | 12 |\n";
    open_report(&mut h, "Report", source, ReportFormat::Markdown);
    // The ribbon has a Copy tool too: the report's button is the one below it.
    let copy = h.get_all_by_label("Copy").max_by(|a, b| a.rect().top().total_cmp(&b.rect().top())).unwrap();
    copy.click();
    h.step();
    let copied = h
        .output()
        .platform_output
        .commands
        .iter()
        .find_map(|c| if let egui::OutputCommand::CopyText(text) = c { Some(text.clone()) } else { None });
    assert_eq!(copied.as_deref(), Some(source));
}

/// The report dialog's button named `label`: the lowest one on screen (the ribbon may have one of the same name).
fn report_button<'a>(h: &'a Harness<BimApp>, label: &'a str) -> egui_kittest::Node<'a> {
    h.get_all_by_label(label)
        .max_by(|a, b| a.rect().top().total_cmp(&b.rect().top()))
        .unwrap_or_else(|| panic!("no `{label}` button in the report"))
}

fn click_report_save(h: &mut Harness<BimApp>) -> std::sync::mpsc::Sender<Option<Vec<std::path::PathBuf>>> {
    report_button(h, "Save").click();
    h.run();
    crate::dialog::BEGUN.with(|b| b.borrow_mut().pop()).expect("the report's Save begins a system save dialog")
}

#[test]
fn save_writes_the_exact_markdown_source_to_the_file_picked_and_changes_nothing_in_the_project() {
    let mut h = app(SAMPLE);
    let source = "# Report\n\n| Category | Count |\n|---|---:|\n| Walls | 12 |\n";
    open_report(&mut h, "01. Project report", source, ReportFormat::Markdown);
    let (dirty, steps) = (h.state().dirty(), h.state().session.history().len());
    let dir = tempfile::tempdir().unwrap();
    let tx = click_report_save(&mut h);
    // Typed without an extension: the format's extension is added.
    tx.send(Some(vec![dir.path().join("report")])).unwrap();
    h.run();
    let saved = dir.path().join("report.md");
    assert_eq!(std::fs::read(&saved).unwrap(), source.as_bytes(), "the exact markdown source, UTF-8 without BOM or a closing newline");
    let status = &h.state().status;
    assert!(!status.error && status.text.starts_with("Written to ") && status.text.contains("report.md"), "{status:?}");
    assert!(h.state().plugin_report.is_some(), "the report dialog stays open");
    assert!(h.query_all_by_label("Save").next().is_some(), "the button still says Save");
    assert_eq!((h.state().dirty(), h.state().session.history().len()), (dirty, steps), "saving a report changes nothing in the project");

    // A second Save asks again for the same title and can write elsewhere.
    let tx = click_report_save(&mut h);
    tx.send(Some(vec![dir.path().join("again.md")])).unwrap();
    h.run();
    assert!(dir.path().join("again.md").is_file());

    // Cancel writes nothing and says nothing.
    let before = h.state().status.text.clone();
    let tx = click_report_save(&mut h);
    tx.send(None).unwrap();
    h.run();
    assert_eq!(h.state().status.text, before, "cancelling leaves the status as it was");
    assert!(h.state().plugin_report.is_some() && !dir.path().join("cancelled.md").exists());
}

#[test]
fn a_text_report_saves_as_txt_and_an_empty_one_makes_an_empty_file() {
    let mut h = app(SAMPLE);
    let dir = tempfile::tempdir().unwrap();
    open_report(&mut h, "Notes", "one\ntwo", ReportFormat::Text);
    let tx = click_report_save(&mut h);
    tx.send(Some(vec![dir.path().join("notes")])).unwrap();
    h.run();
    assert_eq!(std::fs::read(dir.path().join("notes.txt")).unwrap(), b"one\ntwo");

    open_report(&mut h, "Empty", "", ReportFormat::Markdown);
    let tx = click_report_save(&mut h);
    tx.send(Some(vec![dir.path().join("empty.md")])).unwrap();
    h.run();
    assert_eq!(std::fs::read(dir.path().join("empty.md")).unwrap(), b"");
}

#[test]
fn a_cut_report_saves_the_same_source_copy_takes_and_keeps_its_warning() {
    let mut h = app(SAMPLE);
    open_report(&mut h, "Big", &"a".repeat(300 * 1024), ReportFormat::Text);
    let source = h.state().plugin_report.as_ref().unwrap().source().to_string();
    assert_eq!(source.len(), 256 * 1024);
    let dir = tempfile::tempdir().unwrap();
    let tx = click_report_save(&mut h);
    tx.send(Some(vec![dir.path().join("big.txt")])).unwrap();
    h.run();
    assert_eq!(std::fs::read(dir.path().join("big.txt")).unwrap(), source.as_bytes());
    assert!(h.query_by_label_contains("cut").is_some(), "the warning stays in the dialog");
}

#[test]
fn a_failed_save_shows_the_error_inside_the_open_report_and_a_retry_works() {
    let mut h = app(SAMPLE);
    let dir = tempfile::tempdir().unwrap();
    open_report(&mut h, "Report", "# H\n\nbody", ReportFormat::Markdown);
    let tx = click_report_save(&mut h);
    tx.send(Some(vec![dir.path().join("missing").join("report.md")])).unwrap();
    h.run();
    assert!(h.query_by_label_contains("Couldn't save the report").is_some(), "the dialog says what failed");
    assert!(h.state().plugin_report.is_some(), "the report stays open");
    // The next try clears the error and writes the file.
    let tx = click_report_save(&mut h);
    tx.send(Some(vec![dir.path().join("ok.md")])).unwrap();
    h.run();
    assert!(h.query_by_label_contains("Couldn't save the report").is_none(), "success clears the error");
    assert_eq!(std::fs::read(dir.path().join("ok.md")).unwrap(), b"# H\n\nbody");
}

#[test]
fn a_broken_markdown_report_still_saves_its_source() {
    let mut h = app(SAMPLE);
    let dir = tempfile::tempdir().unwrap();
    open_report(&mut h, "Broken", "```\nnever closed\n", ReportFormat::Markdown);
    assert!(h.query_by_label_contains("couldn't be read").is_some());
    let tx = click_report_save(&mut h);
    tx.send(Some(vec![dir.path().join("broken")])).unwrap();
    h.run();
    assert_eq!(std::fs::read(dir.path().join("broken.md")).unwrap(), b"```\nnever closed\n");
}

#[test]
fn a_wide_report_scrolls_sideways_and_a_narrow_one_has_no_extra_room() {
    let mut h = app(SAMPLE);
    // A wide table and a long code line: the body is wider than the dialog and ScrollArea::both scrolls it.
    let wide = format!("| A | B |\n|---|---|\n| {} | {} |\n\n```\n{}\n```\n", "x".repeat(120), "y".repeat(120), "z".repeat(200));
    open_report(&mut h, "Wide", &wide, ReportFormat::Markdown);
    assert!(h.query_by_label_contains(&"x".repeat(120)).is_some(), "the wide cell is drawn whole, not cut");
    assert!(h.query_by_label_contains(&"z".repeat(200)).is_some(), "the long code line is drawn whole");
    let copy_before = report_button(&h, "Copy").rect();
    // Copying does not move the buttons or close the dialog.
    report_button(&h, "Copy").click();
    h.step();
    assert!(h.state().plugin_report.is_some());
    assert!((report_button(&h, "Copy").rect().top() - copy_before.top()).abs() < 1.0);
}

#[test]
fn report_links_with_javascript_or_file_scheme_are_not_active() {
    let mut h = app(SAMPLE);
    open_report(&mut h, "Report", "[click](javascript:alert(1)) and [file](file:///etc/passwd)", ReportFormat::Markdown);
    h.get_by_label("click").click();
    h.step();
    assert!(opened_pages(&h).is_empty(), "javascript: is never opened");
    h.get_by_label("file").click();
    h.step();
    assert!(opened_pages(&h).is_empty(), "file: is never opened");
}

#[test]
fn report_links_with_https_open_on_a_click() {
    let mut h = app(SAMPLE);
    open_report(&mut h, "Report", "[site](https://example.org/report)", ReportFormat::Markdown);
    h.get_by_label("site").click();
    h.step();
    assert_eq!(opened_pages(&h), ["https://example.org/report"]);
}

#[test]
fn report_html_and_images_stay_text() {
    let mut h = app(SAMPLE);
    open_report(&mut h, "Report", "<script>alert(1)</script> ![alt](https://example.org/a.png)", ReportFormat::Markdown);
    assert!(h.query_by_label_contains("<script>alert(1)</script>").is_some());
    assert!(h.query_by_label_contains("![alt](https://example.org/a.png)").is_some());
    assert!(opened_pages(&h).is_empty());
}

#[test]
fn the_plugins_window_lists_a_plugin_and_switches_it_off_so_its_tab_goes() {
    let dir = tempfile::tempdir().unwrap();
    folder(dir.path());
    let Some(mut h) = window_with_plugins(dir.path()) else { return };
    open_plugins(&mut h);
    let body = h.state().plugins.log().iter().map(|e| e.text.clone()).collect::<Vec<_>>().join(" ");
    assert!(body.contains("loaded"), "the window has the log: {body}");
    press(&mut h, "Disable");
    h.run();
    assert_eq!(h.state().plugin_tabs.len(), 0, "the disabled plugin's tab is gone");
    assert!(h.state().session.external_command("plugin:sample:summary").is_none());
    assert!(h.state().plugins.plugins[0].status == bimcraft_plugin::Status::Disabled);
    // Switched back on, the folder is read again — this time with the built module, as an app's own read would
    // have it (`use_plugins` after the state change; the file names a module the folder doesn't keep).
    press(&mut h, "Enable");
    h.run();
    h.run();
    assert_eq!(h.state().plugin_tabs.len(), 1, "and back with it");
    assert!(h.state().session.external_command("plugin:sample:summary").is_some());
}

#[test]
fn a_plugin_panel_opens_with_its_widgets_and_its_button_runs_the_plugin() {
    let dir = tempfile::tempdir().unwrap();
    let Some(()) = folder(dir.path()) else { return };
    let Some(()) = add_panel(dir.path()) else { return };
    let Some(mut h) = window_with_plugins(dir.path()) else { return };
    // The plugin's panel has joined the palettes the window knows, by its stable name.
    let palette = panel_palette("plugin:sample:areas").expect("the plugin's panel is in the registry");
    h.state_mut().show_palette(palette, true);
    h.run();
    assert!(h.query_by_label("Totals by level").is_some(), "the panel's label is drawn");
    assert!(h.query_all_by_label("Level").count() >= 2, "its level caption and its combo box");
    // The button calls the plugin's function with the panel's values: one call, and this one only reads.
    let before = h.state().session.history().len();
    h.get_by_label("Summarise").click();
    h.run();
    assert!(!h.state().status.error, "{}", h.state().status.text);
    assert_eq!(h.state().session.history().len(), before, "a read makes no undo step");
}

#[test]
fn a_panel_of_a_disabled_plugin_is_kept_in_the_layout_and_comes_back_when_it_is_enabled() {
    let dir = tempfile::tempdir().unwrap();
    let Some(()) = folder(dir.path()) else { return };
    let Some(()) = add_panel(dir.path()) else { return };
    let Some(mut h) = window_with_plugins(dir.path()) else { return };
    let palette = panel_palette("plugin:sample:areas").expect("the panel is registered");
    h.state_mut().show_palette(palette, true);
    h.run();
    assert!(h.state().docking.shown(palette));
    open_plugins(&mut h);
    press(&mut h, "Disable");
    h.run();
    h.run();
    assert!(panel_palette("plugin:sample:areas").is_none(), "the disabled plugin's palette leaves the registry");
    assert!(h.state().docking.unknown.iter().any(|name| name == "plugin:sample:areas"), "its name stays in the layout");
    assert!(!h.state().docking.shown(palette), "and it is no longer drawn");
    press(&mut h, "Enable");
    h.run();
    h.run();
    let palette = panel_palette("plugin:sample:areas").expect("the palette is registered again");
    assert!(h.state().docking.shown(palette), "and back where it was");
}

#[test]
fn a_wide_panel_does_not_widen_the_dock() {
    let dir = tempfile::tempdir().unwrap();
    let Some(()) = folder(dir.path()) else { return };
    let Some(()) = add_panel(dir.path()) else { return };
    // A table wider than the dock: its columns may be any width a plugin declares, and they scroll, not shove the view.
    let manifest = dir.path().join("sample").join("plugin.json");
    let mut value: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&manifest).unwrap()).unwrap();
    value["panels"][0]["widgets"][3]["columns"] = json!([
        {"key": "a", "label": "A", "width": 200},
        {"key": "b", "label": "B", "width": 200},
        {"key": "c", "label": "C", "width": 200}
    ]);
    std::fs::write(&manifest, serde_json::to_string_pretty(&value).unwrap()).unwrap();
    let Some(mut h) = window_with_plugins(dir.path()) else { return };
    let palette = panel_palette("plugin:sample:areas").expect("the panel is registered");
    h.state_mut().show_palette(palette, true);
    h.run();
    h.run();
    let dock = 1280.0 - h.state().view_rect.right();
    assert!(dock <= 330.0, "the dock keeps its width, not {dock}");
}

#[test]
fn a_settings_window_follows_the_manifest_order_and_hides_the_folder_in_embedded() {
    use crate::plugin_form::PluginForm;
    let h = app(SAMPLE);
    let model = h.state().session.model.clone();
    let fields = json!([
        {"id": "mode", "type": "string", "title": "Scripts",
         "enum": ["debug", "embedded"], "default": "embedded"},
        {"id": "folder", "type": "string", "title": "Scripts folder", "required": true,
         "x-bimcraft": {"kind": "path", "folder": true},
         "visible_when": {"field": "mode", "equals": "debug"}}
    ]);
    let mut form = PluginForm::from_settings(fields.as_array().unwrap(), &model);
    assert_eq!(form.field_names(), ["mode", "folder"], "the array's order, not the ids' alphabet");
    // embedded: the folder is hidden, and its required, empty path doesn't block the save.
    let embedded = json!({"mode": "embedded"});
    form.apply_values(embedded.as_object().unwrap(), &model);
    assert!(!form.visible("folder"));
    assert!(form.resolve_values(&model).is_ok(), "{:?}", form.resolve_values(&model));
    // A path saved in debug survives a trip through embedded and comes back.
    form.apply_values(json!({"mode": "debug", "folder": "/tmp/scripts"}).as_object().unwrap(), &model);
    assert!(form.visible("folder"));
    form.apply_values(embedded.as_object().unwrap(), &model);
    form.apply_values(json!({"mode": "debug"}).as_object().unwrap(), &model);
    assert_eq!(form.resolve_values(&model).unwrap()["folder"], json!("/tmp/scripts"));
}

#[test]
fn a_hidden_settings_field_keeps_its_value_and_is_not_checked() {
    let dir = tempfile::tempdir().unwrap();
    let Some(()) = folder(dir.path()) else { return };
    let manifest = dir.path().join("sample").join("plugin.json");
    let mut value: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&manifest).unwrap()).unwrap();
    value["abi"] = json!(3);
    value["settings"] = json!({
        "title": "Scripts",
        "fields": [
            {"id": "mode", "type": "string", "title": "Scripts",
             "enum": ["debug", "embedded"], "default": "embedded"},
            {"id": "folder", "type": "string", "title": "Scripts folder",
             "x-bimcraft": {"kind": "path", "folder": true},
             "visible_when": {"field": "mode", "equals": "debug"}}
        ]
    });
    std::fs::write(&manifest, serde_json::to_string_pretty(&value).unwrap()).unwrap();
    let h = app(SAMPLE);
    let model = h.state().session.model.clone();
    let mut plugins = Plugins::load_from(Some(dir.path()));
    assert!(plugins.plugins[0].status.is_loaded(), "{:?}", plugins.plugins[0].status);
    // A path that doesn't exist: it must not block saving the mode that hides it.
    let saved = BTreeMap::from([("mode".to_string(), json!("debug")), ("folder".to_string(), json!("/definitely/not/a/folder"))]);
    plugins.set_plugin_settings("sample", saved).unwrap();
    let mut dialog = crate::plugins::PluginSettingsDialog::open(&plugins, "sample", &model).expect("the plugin has settings");
    dialog.select_for_test("mode", "embedded");
    let values = dialog.resolve_for_test(&model).expect("a hidden folder is not checked");
    assert_eq!(values["mode"], json!("embedded"));
    assert_eq!(values["folder"], json!("/definitely/not/a/folder"), "the hidden field keeps its value");
    // Shown again, the same path is checked and the save says it can't be read.
    dialog.select_for_test("mode", "debug");
    assert!(dialog.resolve_for_test(&model).is_err(), "a visible folder is checked");
}

#[test]
fn saving_a_plugins_settings_keeps_its_palette_and_its_commands() {
    let dir = tempfile::tempdir().unwrap();
    let Some(()) = folder(dir.path()) else { return };
    let Some(()) = add_panel(dir.path()) else { return };
    // The sample plugin gets the settings of the specification: a mode, and the folder it shows only in debug.
    let manifest = dir.path().join("sample").join("plugin.json");
    let mut value: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&manifest).unwrap()).unwrap();
    value["abi"] = json!(3);
    value["settings"] = json!({
        "title": "Scripts",
        "fields": [
            {"id": "mode", "type": "string", "title": "Scripts",
             "enum": ["debug", "embedded"], "default": "embedded"},
            {"id": "folder", "type": "string", "title": "Scripts folder",
             "x-bimcraft": {"kind": "path", "folder": true},
             "visible_when": {"field": "mode", "equals": "debug"}}
        ]
    });
    std::fs::write(&manifest, serde_json::to_string_pretty(&value).unwrap()).unwrap();
    let Some(mut h) = window_with_plugins(dir.path()) else { return };
    let palette = panel_palette("plugin:sample:areas").expect("the panel is registered");
    h.state_mut().show_palette(palette, true);
    h.run();
    let model = h.state().session.model.clone();
    let dialog = crate::plugins::PluginSettingsDialog::open(&h.state().plugins, "sample", &model).expect("the plugin has settings");
    h.state_mut().plugin_settings_open = Some(dialog);
    h.run();
    assert!(h.query_by_label("Scripts folder").is_none(), "embedded hides the folder");
    // The dialog's Save is the lower of the two the ribbon and the footer carry.
    let save = h.get_all_by_label("Save").max_by(|a, b| a.rect().top().total_cmp(&b.rect().top())).expect("the dialog has Save");
    save.click();
    h.run();
    h.run();
    assert!(h.state().plugin_settings_open.is_none(), "Save closes the window");
    assert!(h.state().docking.shown(palette), "the palette stays open: it is not rebuilt");
    assert!(h.state().session.external_command("plugin:sample:summary").is_some(), "its commands stay registered");
    let state: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(dir.path().join("state.json")).unwrap()).unwrap();
    assert_eq!(state["plugin_settings"]["sample"]["mode"], json!("embedded"));
}

/// The progress row of a running panel: the bar's text and the Cancel button beside it.
fn assert_panel_bar(h: &Harness<'static, BimApp>, text: &str) {
    assert!(h.query_by_label(text).is_some(), "the bar shows {text}");
    assert!(h.query_by_label("Cancel").is_some(), "the bar has its Cancel");
}

#[test]
fn a_running_panel_keeps_its_progress_bar_across_batches_and_never_goes_back() {
    let dir = tempfile::tempdir().unwrap();
    let Some(()) = folder(dir.path()) else { return };
    let Some(()) = add_panel(dir.path()) else { return };
    let Some(mut h) = window_with_plugins(dir.path()) else { return };
    let palette = panel_palette("plugin:sample:areas").expect("the panel is registered");
    h.state_mut().show_palette(palette, true);
    h.run();
    // A running job asks for a frame every 100 ms, which `run` waits on until its steps are used up: the test steps a
    // frame at a time, as the window does between those repaints.
    let progress = Arc::new(bimcraft_core::progress::Progress::new());
    let first = h.state_mut().start_job_for_test("plugin:sample:areas", Arc::clone(&progress));
    h.step();
    first.progress.reported(1, 3, "one");
    h.step();
    assert_panel_bar(&h, "1 / 3");
    assert!(h.state().plugin_panel_states.get("plugin:sample:areas").is_some_and(|state| state.running()));
    // The first batch ends and the next starts: the job stays, and the bar stays with its value.
    first.send(json!({"next": {"cursor": 2}}));
    h.step();
    assert!(h.state().plugin_job.is_some(), "no frame without a job at the boundary");
    assert!(h.state().plugin_panel_states.get("plugin:sample:areas").is_some_and(|state| state.running()));
    assert_panel_bar(&h, "1 / 3");
    let second = h.state_mut().take_next_job_for_test().expect("the next batch is there");
    second.progress.reported(2, 3, "two");
    h.step();
    assert_panel_bar(&h, "2 / 3");
    second.send(json!({"next": {"cursor": 3}}));
    h.step();
    let third = h.state_mut().take_next_job_for_test().expect("the third batch is there");
    // A lower report at a new batch does not take the bar back.
    third.progress.reported(1, 3, "reset");
    h.step();
    assert_panel_bar(&h, "2 / 3");
    third.progress.reported(3, 3, "three");
    h.step();
    assert_panel_bar(&h, "3 / 3");
    // The run ends: the bar goes with it.
    third.send(json!({}));
    h.step();
    assert!(h.state().plugin_job.is_none());
    assert!(!h.state().plugin_panel_states.get("plugin:sample:areas").is_some_and(|state| state.running()));
    assert!(h.query_by_label("3 / 3").is_none(), "the bar left with the run");
}

#[test]
fn a_view3d_field_offers_the_models_3d_views() {
    use crate::plugin_form::PluginForm;
    let mut h = app(SAMPLE);
    h.state_mut().run("camera", json!({"view": "{3D}", "eye": [-6000.0, -9000.0, 6000.0], "target": [4000.0, 3000.0, 1500.0]}));
    h.state_mut().run("camera", json!({"name": "Walk", "eye": [4000.0, -8000.0, 1500.0], "target": [4000.0, 3000.0, 1500.0]}));
    let model = h.state().session.model.clone();
    let fields = json!([{"id": "view", "type": "string", "title": "3D view", "default": "",
                         "x-bimcraft": {"kind": "view3d"}}]);
    let mut form = PluginForm::from_field_list(fields.as_array().unwrap(), &model);
    assert_eq!(form.resolve_values(&model).unwrap()["view"], json!("{3D}"), "the default 3D view is picked");
    form.set_text("view", "Walk");
    assert_eq!(form.resolve_values(&model).unwrap()["view"], json!("Walk"), "a named 3D view is sent");
}

#[test]
fn a_row_whose_fields_change_gets_a_new_form_and_keeps_the_values_of_the_fields_that_remain() {
    let dir = tempfile::tempdir().unwrap();
    let Some(()) = folder(dir.path()) else { return };
    let Some(()) = add_panel(dir.path()) else { return };
    let Some(mut h) = window_with_plugins(dir.path()) else { return };
    let palette = panel_palette("plugin:sample:areas").expect("the panel is registered");
    h.state_mut().show_palette(palette, true);
    h.run();
    let name = "plugin:sample:areas";
    let row = |fields: serde_json::Value| json!([{"id": "01", "title": "01. Project report", "fields": fields}]);
    // The panel's first answer: one row with one field.
    h.state_mut().apply_panel_list_for_test(name, row(json!([{"id": "level", "type": "string", "title": "Level"}]))).unwrap();
    h.run();
    let model = h.state().session.model.clone();
    {
        let state = h.state_mut().plugin_panel_states.get_mut(name).expect("the panel has a state");
        assert!(state.open_row("01"), "the row opens");
        assert_eq!(state.row_form("01").expect("the row has a form").field_names(), ["level"]);
        state.row_form_mut("01").expect("the row has a form").set_text("level", "Level 2");
    }
    // The plugin adds a field: the form is rebuilt, the level typed into it is carried over, and the new field starts at
    // its default.
    h.state_mut()
        .apply_panel_list_for_test(
            name,
            row(json!([
                {"id": "level", "type": "string", "title": "Level"},
                {"id": "start", "type": "string", "title": "Start", "default": "start"}
            ])),
        )
        .unwrap();
    h.run();
    {
        let state = h.state().plugin_panel_states.get(name).expect("the panel has a state");
        let form = state.row_form("01").expect("the row has its form");
        assert_eq!(form.field_names(), ["level", "start"], "the new field is there");
        let values = form.resolve_values(&model).expect("the form resolves");
        assert_eq!(values["level"], json!("Level 2"), "the value typed is carried over");
        assert_eq!(values["start"], json!("start"), "the new field starts at its default");
        assert!(state.row_open("01"), "the row stays open");
    }
    // The field goes: it leaves the form, and the level is still there.
    h.state_mut().apply_panel_list_for_test(name, row(json!([{"id": "level", "type": "string", "title": "Level"}]))).unwrap();
    h.run();
    {
        let state = h.state().plugin_panel_states.get(name).expect("the panel has a state");
        let form = state.row_form("01").expect("the row has its form");
        assert_eq!(form.field_names(), ["level"], "the field that went left the form");
        assert_eq!(form.resolve_values(&model).expect("the form resolves")["level"], json!("Level 2"));
        assert!(state.row_open("01"), "the row is still open");
    }
}

#[test]
fn a_plugin_that_asks_for_the_network_gets_it_only_from_the_user_and_its_data_can_be_cleared() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("billing");
    std::fs::create_dir_all(&folder).unwrap();
    // An ABI 5 plugin described by the sandbox's fixture: it needs no build of its own.
    let describe = wat::parse_str(include_str!("../../../plugin/tests/fixtures/describe.wat")).unwrap();
    std::fs::write(folder.join("plugin.wasm"), describe).unwrap();
    let manifest = json!({
        "id": "billing", "version": "1.0.0", "name": "Billing", "abi": 5, "module": "plugin.wasm",
        "permissions": ["net"], "net": {"hosts": ["api.billing.example.org"], "methods": ["POST"]}
    });
    std::fs::write(folder.join("plugin.json"), serde_json::to_string_pretty(&manifest).unwrap()).unwrap();
    let mut h = app(SAMPLE);
    h.state_mut().use_plugins(Plugins::load_from(Some(dir.path())));
    // The window is opened here rather than through Manage > Plugins: the plugin has no tab of its own, so a "Plugins"
    // tab is on the ribbon as well as the menu item, and the label alone names two nodes.
    h.state_mut().plugins_dialog = true;
    h.run();
    // The row says what the plugin may reach and that it may not yet.
    assert!(h.query_by_label("Network access").is_some(), "the window asks about the network");
    assert!(h.query_by_label_contains("api.billing.example.org").is_some(), "with the host it declares");
    assert!(!h.state().plugins.permission_granted("billing", "net"));
    press(&mut h, "Allow network access");
    h.run();
    h.run();
    assert!(h.state().plugins.permission_granted("billing", "net"), "the grant is kept");
    let kept = std::fs::read_to_string(dir.path().join("state.json")).unwrap();
    assert!(kept.contains("net"), "in state.json: {kept}");
    assert!(h.query_by_label("Revoke network access").is_some(), "and the row says it is allowed");
    // The plugin's own data: its size is shown, and clearing it takes the storage and the id, not the plugin.
    let data = dir.path().join(".data").join("billing");
    std::fs::create_dir_all(&data).unwrap();
    let storage = format!("{{\"runs\":\"{}\"}}", "x".repeat(2048));
    std::fs::write(data.join("storage.json"), &storage).unwrap();
    std::fs::write(data.join("instance"), "0123456789abcdef0123456789abcdef").unwrap();
    h.run();
    assert!(h.query_by_label_contains("Plugin data: 2 KiB").is_some(), "the row shows the size");
    press(&mut h, "Clear plugin data");
    h.run();
    press(&mut h, "Clear");
    h.run();
    h.run();
    assert!(!data.join("storage.json").is_file() && !data.join("instance").is_file(), "the data is gone");
    assert!(folder.join("plugin.json").is_file(), "and the plugin stays installed");
}

#[test]
fn a_settings_button_runs_its_function_and_is_not_a_saved_value() {
    let dir = tempfile::tempdir().unwrap();
    let Some(()) = folder(dir.path()) else { return };
    // The sample plugin's Settings gain a button beside an ordinary field: the button runs `summary` and saves nothing.
    let manifest = dir.path().join("sample").join("plugin.json");
    let mut value: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&manifest).unwrap()).unwrap();
    value["abi"] = json!(3);
    value["settings"] = json!({
        "title": "Scripts",
        "fields": [
            {"id": "note", "type": "string", "title": "Note"},
            {"type": "button", "id": "license", "label": "Licence…", "function": "summary"}
        ]
    });
    std::fs::write(&manifest, serde_json::to_string_pretty(&value).unwrap()).unwrap();
    let Some(mut h) = window_with_plugins(dir.path()) else { return };
    let model = h.state().session.model.clone();
    let dialog = crate::plugins::PluginSettingsDialog::open(&h.state().plugins, "sample", &model).expect("the plugin has settings");
    h.state_mut().plugin_settings_open = Some(dialog);
    h.run();
    // The button is drawn, and the ordinary field with it: the button never reaches the form.
    assert!(h.query_by_label("Licence…").is_some(), "the window draws the settings' button");
    assert!(h.query_by_label("Note").is_some(), "and its ordinary fields");
    h.get_by_label("Licence…").click();
    h.run();
    h.run();
    assert!(h.state().plugin_settings_open.is_none(), "the button closes Settings and runs the function");
    // A button is not a value: `state.json` keeps the fields, never the button's id.
    let kept = std::fs::read_to_string(dir.path().join("state.json")).unwrap_or_default();
    assert!(!kept.contains("\"license\""), "a button is not saved: {kept}");
}

#[test]
fn two_expanded_rows_with_the_same_field_name_do_not_clash() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = window_with_wat_plugin(dir.path());
    let dialog = json!({
        "title": "Scripts",
        "rows": [
            {"id": "10", "title": "10. Stairs", "fields": [{"id": "level", "type": "level", "title": "Level"}]},
            {"id": "11", "title": "11. Railings", "fields": [{"id": "level", "type": "level", "title": "Level"}]}
        ]
    });
    apply_dialog(&mut h, dialog);
    // Expand both rows at once, as clicking two script titles in the Scripts panel does.
    let d = h.state_mut().plugin_dialog.as_mut().expect("the dialog is open");
    d.open_rows.insert("10".into());
    d.open_rows.insert("11".into());
    h.run();
    h.run();
    let id_errors: Vec<String> = h
        .output()
        .shapes
        .iter()
        .filter_map(|s| match &s.shape {
            egui::Shape::Text(t) => Some(t.galley.text().to_string()),
            _ => None,
        })
        .filter(|text| text.contains("First use of widget ID") || text.contains("Double use of widget ID"))
        .collect();
    assert!(id_errors.is_empty(), "two rows with the same field must not clash: {id_errors:?}");
    assert!(h.query_all_by_label("Level").count() >= 4, "both rows draw their own level caption and combo");
}
