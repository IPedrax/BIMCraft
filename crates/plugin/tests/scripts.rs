//! The MCP script tools' host logic against the sample plugin's list panels: the catalog, field and action checks,
//! the `next` batch loop, joined reports and the undo steps a run makes.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use bimcraft_core::engine::Session;
use bimcraft_core::sample::SAMPLE;
use bimcraft_plugin::testing::sample_wasm_or_skip;
use bimcraft_plugin::{Plugins, scripts};
use serde_json::{Value, json};

/// A folder whose sample plugin declares two list panels (so a row id can be ambiguous), one panel without a list,
/// one whose catalog function is missing, and the functions the list rows call.
fn plugins() -> Option<(Plugins, tempfile::TempDir)> {
    let module = sample_wasm_or_skip()?;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("sample");
    std::fs::create_dir_all(&path).unwrap();
    let manifest = json!({
        "id": "sample",
        "version": "0.1.0",
        "name": "Sample",
        "abi": 3,
        "module": "sample_plugin.wasm",
        "panels": [
            {"id": "scripts", "title": "Scripts", "on_open": "panel_catalog", "refresh": "panel_catalog",
             "widgets": [{"type": "list", "id": "scripts"}]},
            {"id": "extra", "title": "Extra", "on_open": "panel_catalog",
             "widgets": [{"type": "list", "id": "extra"}]},
            {"id": "plain", "title": "Plain", "widgets": [{"type": "label", "text": "no list"}]},
            {"id": "missing", "title": "Missing", "on_open": "open_file",
             "widgets": [{"type": "list", "id": "missing"}]}
        ],
        "functions": [
            {"id": "summary", "label": "Summary"},
            {"id": "open_file", "label": "Open File"},
            {"id": "panel_catalog", "label": "Panel Catalog"},
            {"id": "run_script", "label": "Run Script"},
            {"id": "check_script", "label": "Check Script"}
        ]
    });
    std::fs::write(path.join("plugin.json"), serde_json::to_string_pretty(&manifest).unwrap()).unwrap();
    let plugins = Plugins::load_from_with_module(Some(dir.path()), module);
    assert!(plugins.plugins[0].status.is_loaded(), "{:?}", plugins.plugins[0].status);
    Some((plugins, dir))
}

fn session(plugins: &Plugins) -> Session {
    let mut s = Session::new();
    s.script(SAMPLE).unwrap();
    plugins.register(&mut s);
    s
}

fn level_names(s: &Session) -> Vec<String> {
    s.model.levels().iter().map(|(_, level)| level.name.clone()).collect()
}

fn run(plugins: &Plugins, s: &mut Session, panel: Option<&str>, row: &str, action: Option<&str>, values: Value) -> Result<Value, String> {
    scripts::run_script(plugins, s, "sample", panel, row, action, Some(&values))
}

#[test]
fn the_catalog_lists_each_list_panels_rows_and_filters_without_changing_the_project() {
    let Some((plugins, _dir)) = plugins() else { return };
    let mut s = session(&plugins);
    let model = std::sync::Arc::clone(&s.model);
    let before = s.history().len();
    let catalog = scripts::list_scripts(&plugins, &mut s, None, None).unwrap();
    assert_eq!(catalog.scripts.len(), 8, "four rows in each of the two list panels");
    assert_eq!(catalog.errors.len(), 1, "the panel whose function fails is an error, not a failed list: {:?}", catalog.errors);
    assert_eq!(catalog.errors[0].plugin, "sample");
    assert_eq!(catalog.errors[0].panel, "missing");
    assert!(catalog.errors[0].error.contains("`path`"), "{:?}", catalog.errors[0]);
    let one = catalog.scripts.iter().find(|e| e.panel == "scripts" && e.row.id == "one").unwrap();
    assert_eq!((one.plugin.as_str(), one.row.title.as_str()), ("sample", "One level"));
    assert_eq!(one.row.subtitle, "makes a level");
    assert_eq!(one.row.icon.as_deref(), Some("script"));
    assert_eq!(one.row.fields.len(), 3);
    assert_eq!(one.row.fields[0]["required"], json!(true));
    assert_eq!(one.row.actions.iter().map(|a| a.function.as_str()).collect::<Vec<_>>(), ["run_script", "check_script"]);
    let json = catalog.json();
    assert_eq!(json["scripts"].as_array().unwrap().len(), 8);
    assert_eq!(json["errors"].as_array().unwrap().len(), 1);
    let listed = json["scripts"].as_array().unwrap().iter().find(|e| e["panel"] == "scripts" && e["row"] == "one").unwrap();
    assert_eq!(listed["plugin"], json!("sample"));
    assert_eq!(listed["icon"], json!("script"));
    assert_eq!(listed["actions"][0]["function"], json!("run_script"));
    assert_eq!(listed["actions"][1]["label"], json!("Check"));
    // Filters: by panel, by plugin; a panel without a list or that isn't there is not found.
    let filtered = scripts::list_scripts(&plugins, &mut s, Some("sample"), Some("extra")).unwrap();
    assert_eq!(filtered.scripts.len(), 4);
    assert!(filtered.scripts.iter().all(|e| e.panel == "extra"));
    let e = scripts::list_scripts(&plugins, &mut s, Some("sample"), Some("plain")).unwrap_err();
    assert!(e.contains("no list panel `plain`") && e.contains("sample:scripts"), "{e}");
    let e = scripts::list_scripts(&plugins, &mut s, Some("nope"), None).unwrap_err();
    assert!(e.contains("no plugin `nope`"), "{e}");
    // Nothing of the catalog changed the project or its history.
    assert!(std::sync::Arc::ptr_eq(&model, &s.model));
    assert_eq!(s.history().len(), before);
}

#[test]
fn a_one_batch_run_returns_its_report_and_is_one_undo_step() {
    let Some((plugins, _dir)) = plugins() else { return };
    let mut s = session(&plugins);
    let before = s.history().len();
    let levels = level_names(&s).len();
    let result = run(&plugins, &mut s, Some("scripts"), "one", None, json!({"elevation": 4200, "name": "Added", "style": "bold"})).unwrap();
    assert_eq!(result["plugin"], json!("sample"));
    assert_eq!(result["panel"], json!("scripts"));
    assert_eq!(result["row"], json!("one"));
    assert_eq!(result["action"], json!("run_script"));
    assert_eq!(result["batches"], json!(1));
    assert_eq!(result["report"]["format"], json!("markdown"));
    assert!(result["report"]["text"].as_str().unwrap().contains("**made Added**"), "{result}");
    assert_eq!(level_names(&s).len(), levels + 1);
    assert_eq!(s.history().last(), Some(&"Sample: Run Script (all batches)"));
    assert_eq!(s.history().len(), before + 1);
    s.execute("undo", &json!({})).unwrap();
    assert!(!level_names(&s).contains(&"Added".to_string()));
    // The second action only reads: a report, no new level, no undo step.
    let before = s.history().len();
    let check = run(&plugins, &mut s, Some("scripts"), "one", Some("check_script"), json!({"elevation": 1})).unwrap();
    assert_eq!(check["action"], json!("check_script"));
    assert_eq!(check["report"], json!({"text": format!("{levels} level(s)"), "format": "text"}));
    assert_eq!(s.history().len(), before);
}

#[test]
fn a_multi_batch_run_joins_its_reports_and_merges_the_batches_into_one_undo_step() {
    let Some((plugins, _dir)) = plugins() else { return };
    let mut s = session(&plugins);
    let before = s.history().len();
    let result = run(&plugins, &mut s, Some("scripts"), "multi", None, json!({"batches": 3})).unwrap();
    assert_eq!(result["batches"], json!(3));
    assert_eq!(result["report"], json!({"text": "part 1\n\npart 2\n\nall 3 parts", "format": "markdown"}));
    let names = level_names(&s);
    for name in ["Batch 1", "Batch 2", "Batch 3"] {
        assert!(names.contains(&name.to_string()), "{names:?}");
    }
    assert_eq!(s.history().last(), Some(&"Sample: Run Script (all batches)"));
    assert_eq!(s.history().len(), before + 1, "the three batches are one undo step");
    s.execute("undo", &json!({})).unwrap();
    let names = level_names(&s);
    assert!(!names.iter().any(|name| name.starts_with("Batch ")), "one undo took all three batches back: {names:?}");
}

#[test]
fn a_failing_batch_keeps_the_previous_batches_and_names_the_batch() {
    let Some((plugins, _dir)) = plugins() else { return };
    let mut s = session(&plugins);
    let before = s.history().len();
    let error = run(&plugins, &mut s, Some("scripts"), "broken", None, json!({})).unwrap_err();
    assert!(
        error.contains("plugin `sample`")
            && error.contains("panel `scripts`")
            && error.contains("row `broken`")
            && error.contains("action `run_script`"),
        "{error}"
    );
    assert!(error.contains("batch 2 failed") && error.contains("the second batch failed after a change"), "{error}");
    assert!(error.contains("1 earlier batch stays accepted"), "{error}");
    let names = level_names(&s);
    assert!(names.contains(&"First batch".to_string()), "{names:?}");
    assert!(!names.contains(&"Should roll back".to_string()), "the failing batch was rolled back: {names:?}");
    assert_eq!(s.history().last(), Some(&"Sample: Run Script"));
    assert_eq!(s.history().len(), before + 1, "the accepted first batch is one step");
}

#[test]
fn validation_names_the_available_rows_actions_and_fields_and_never_calls_the_plugin() {
    let Some((plugins, _dir)) = plugins() else { return };
    let mut s = session(&plugins);
    let model = std::sync::Arc::clone(&s.model);
    let before = s.history().len();
    let e = run(&plugins, &mut s, Some("scripts"), "nope", None, json!({})).unwrap_err();
    assert!(
        e.contains("plugin `sample`") && e.contains("panel `scripts`") && e.contains("row `nope`") && e.contains("has no row `nope`"),
        "{e}"
    );
    assert!(e.contains("scripts:one"), "the rows it has are listed: {e}");
    let e = run(&plugins, &mut s, None, "one", None, json!({"elevation": 1})).unwrap_err();
    assert!(e.contains("more than one panel") && e.contains("`extra`") && e.contains("`scripts`"), "{e}");
    let e = run(&plugins, &mut s, Some("scripts"), "one", Some("nope"), json!({})).unwrap_err();
    assert!(
        e.contains("panel `scripts`") && e.contains("row `one`") && e.contains("action `nope`") && e.contains("no action `nope`"),
        "{e}"
    );
    assert!(e.contains("`run_script`"), "the actions it has are listed: {e}");
    let e = run(&plugins, &mut s, Some("scripts"), "one", None, json!({"nope": 1})).unwrap_err();
    assert!(e.contains("panel `scripts`") && e.contains("row `one`") && e.contains("action `run_script`"), "{e}");
    assert!(e.contains("`values` has `nope`") && e.contains("fields: elevation, name, style"), "{e}");
    let e = run(&plugins, &mut s, Some("scripts"), "one", None, json!({})).unwrap_err();
    assert!(e.contains("action `run_script`") && e.contains("field `elevation` is required"), "{e}");
    let e = run(&plugins, &mut s, Some("scripts"), "one", None, json!({"elevation": "high"})).unwrap_err();
    assert!(e.contains("action `run_script`") && e.contains("`elevation` must be a number"), "{e}");
    let e = run(&plugins, &mut s, Some("scripts"), "one", None, json!({"elevation": -5})).unwrap_err();
    assert!(e.contains("`elevation` must be at least 0"), "{e}");
    let e = run(&plugins, &mut s, Some("scripts"), "one", None, json!({"elevation": 200000})).unwrap_err();
    assert!(e.contains("`elevation` must be at most 100000"), "{e}");
    let e = run(&plugins, &mut s, Some("scripts"), "one", None, json!({"elevation": 1000, "style": "italic"})).unwrap_err();
    assert!(e.contains("`style` must be one of") && e.contains("\"plain\"") && e.contains("\"bold\""), "{e}");
    let e = run(&plugins, &mut s, Some("scripts"), "multi", None, json!({"batches": 2.5})).unwrap_err();
    assert!(e.contains("`batches` must be an integer"), "{e}");
    let e = run(&plugins, &mut s, Some("scripts"), "multi", None, json!({"batches": 9})).unwrap_err();
    assert!(e.contains("`batches` must be at most 4"), "{e}");
    assert!(std::sync::Arc::ptr_eq(&model, &s.model));
    assert_eq!(s.history().len(), before, "nothing was called");
}

#[test]
fn a_read_only_session_lists_and_runs_reading_scripts_but_refuses_changes() {
    let Some((plugins, _dir)) = plugins() else { return };
    let mut s = session(&plugins);
    s.read_only = Some("the test read-only");
    let model = std::sync::Arc::clone(&s.model);
    let before = s.history().len();
    let catalog = scripts::list_scripts(&plugins, &mut s, Some("sample"), Some("scripts")).unwrap();
    assert_eq!(catalog.scripts.len(), 4);
    let levels = level_names(&s).len();
    let read = run(&plugins, &mut s, Some("scripts"), "read", None, json!({})).unwrap();
    assert_eq!(read["action"], json!("check_script"));
    assert_eq!(read["report"], json!({"text": format!("{levels} level(s)"), "format": "text"}));
    assert!(std::sync::Arc::ptr_eq(&model, &s.model));
    assert_eq!(s.history().len(), before);
    let error = run(&plugins, &mut s, Some("scripts"), "one", None, json!({"elevation": 1000})).unwrap_err();
    assert!(error.contains("batch 1 failed") && error.contains("the test read-only"), "{error}");
    assert!(error.contains("no earlier batch was accepted"), "{error}");
    assert!(std::sync::Arc::ptr_eq(&model, &s.model));
    assert_eq!(s.history().len(), before);
}

#[test]
fn reports_join_with_blank_lines_and_a_bad_report_only_warns() {
    let plugins = Plugins::empty();
    let mut reports = scripts::Reports::default();
    assert_eq!(reports.json(), Value::Null);
    reports.push(&json!({"report": {"text": "first", "format": "markdown"}}), "sample", &plugins);
    reports.push(&json!({"report": "second"}), "sample", &plugins);
    reports.push(&json!({"report": {"text": "third", "format": "html"}}), "sample", &plugins);
    reports.push(&json!({"report": null}), "sample", &plugins);
    assert_eq!(reports.json(), json!({"text": "first\n\nsecond", "format": "markdown"}));
    assert_eq!(plugins.log().iter().filter(|e| e.level == bimcraft_plugin::Level::Warning).count(), 2);
}
