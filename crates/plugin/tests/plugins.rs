//! The sandbox and the folder: a plugin runs core commands, and a hang, a trap, a memory overrun, a wrong reply,
//! too many commands or a command it may not run is an error of the call, never a crash or a changed model.

// A test target of its own: the workspace's lints allow these in `#[cfg(test)]` modules, which an integration
// test's whole crate is.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::Path;
use std::sync::Arc;

use bimcraft_core::engine::{Session, catalog};
use bimcraft_core::geo::{Bbox, GeoSource, Reply};
use bimcraft_plugin::runtime::{Call, HourlyBudget, Limits, NetGrant, ScriptsAccess};
use bimcraft_plugin::{Level, Log, Plugins, Status, runtime::Runtime};
use serde_json::{Value, json};

fn wat(name: &str) -> Vec<u8> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures").join(name);
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    wat::parse_str(&text).unwrap_or_else(|e| panic!("{name}: {e}"))
}

fn runtime(name: &str) -> Runtime {
    Runtime::new(&wat(name)).unwrap_or_else(|e| panic!("{name}: {e}"))
}

fn invoke(rt: &Runtime, s: &mut Session, files: bool, request: Value) -> Result<Value, String> {
    let log = Arc::new(Log::new());
    rt.invoke(s, "test", "run", files, &request, &log)
}

fn level(name: &str) -> Value {
    json!({"command": "level", "params": {"elevation": 1200, "name": name}})
}

fn levels(s: &Session) -> usize {
    s.model.levels().len()
}

#[test]
fn a_plugin_function_reaches_a_command_and_gets_its_json() {
    let rt = runtime("forward.wat");
    let mut s = Session::new();
    let before = levels(&s);
    let reply = invoke(&rt, &mut s, false, level("Roof")).unwrap();
    assert_eq!(reply["ok"], json!(true), "{reply}");
    assert_eq!(reply["result"]["name"], json!("Roof"));
    assert_eq!(levels(&s), before + 1, "the command made a level through Session::execute");
}

#[test]
fn a_command_a_plugin_runs_finds_no_fetcher() {
    struct Nowhere;
    impl GeoSource for Nowhere {
        fn overpass(&self, _: &Bbox, _: &str) -> Result<Reply, String> {
            Err("reached".into())
        }
        fn attribution(&self, _: &str) -> String {
            String::new()
        }
    }
    let rt = runtime("forward.wat");
    let mut s = Session::new();
    s.geo = Some(Arc::new(Nowhere));
    let reply = invoke(&rt, &mut s, false, json!({"command": "fetch_osm", "params": {}})).unwrap();
    assert!(reply["error"].as_str().is_some_and(|e| e.contains("no network access")), "{reply}");
    assert!(s.geo.is_some(), "the window's fetcher is back");
}

#[test]
fn a_hang_is_stopped_by_the_fuel_limit_and_the_session_stays_up() {
    let rt = runtime("loop.wat");
    let mut s = Session::new();
    let log = Arc::new(Log::new());
    let params = level("Roof");
    let started = std::time::Instant::now();
    let e = rt.invoke_call(&mut s, "test", "run", call(&params, &log, small_limits())).unwrap_err();
    assert!(e.contains("failed") || e.contains("fuel"), "{e}");
    assert!(started.elapsed() < std::time::Duration::from_secs(30), "the limit stopped it");
    // The session is untouched and still works.
    assert_eq!(levels(&s), 2);
    s.execute("level", &json!({"elevation": 900})).unwrap();
    assert_eq!(levels(&s), 3);
}

#[test]
fn a_call_stopped_by_the_fuel_says_which_command_it_was_running() {
    let rt = runtime("guzzler.wat");
    let mut s = Session::new();
    let log = Arc::new(Log::new());
    let params = level("Roof");
    let e = rt.invoke_call(&mut s, "test", "run", call(&params, &log, small_limits())).unwrap_err();
    assert!(e.contains("fuel"), "{e}");
    assert!(e.contains("it stopped at `level "), "the last command is named: {e}");
    // The log keeps the steps and the fuel left when each ran, which is what says where the fuel went.
    let entries = log.of("test");
    assert!(entries.iter().any(|l| l.level == Level::Error && l.text.contains("last steps")), "{entries:?}");
    assert!(entries.iter().any(|l| l.text.contains("`level ")), "{entries:?}");
}

#[test]
fn a_trap_is_an_error_not_a_crash() {
    let rt = runtime("trap.wat");
    let mut s = Session::new();
    let e = invoke(&rt, &mut s, false, level("Roof")).unwrap_err();
    assert!(e.contains("failed") || e.contains("unreachable") || e.contains("trap"), "{e}");
    assert_eq!(levels(&s), 2);
}

#[test]
fn a_reply_that_is_not_json_is_an_error() {
    let rt = runtime("badjson.wat");
    let mut s = Session::new();
    let e = invoke(&rt, &mut s, false, json!({})).unwrap_err();
    assert!(e.contains("isn't JSON"), "{e}");
}

#[test]
fn a_table_grown_past_the_limit_is_an_error_not_a_bigger_table() {
    let rt = runtime("table_grow.wat");
    let mut s = Session::new();
    // The call may stop at the growth itself or at the table check after it: either way it is the call's error,
    // and the host is up with its session untouched.
    let e = invoke(&rt, &mut s, false, level("Roof")).unwrap_err();
    assert!(e.contains("table") || e.contains("limit") || e.contains("failed"), "{e}");
    assert_eq!(levels(&s), 2, "nothing changed");
    s.execute("level", &json!({"elevation": 900})).unwrap();
    assert_eq!(levels(&s), 3);
}

#[test]
fn a_declared_table_past_the_limit_is_refused() {
    let rt = runtime("huge_table.wat");
    let mut s = Session::new();
    let e = invoke(&rt, &mut s, false, level("Roof")).unwrap_err();
    assert!(e.contains("table") || e.contains("limit"), "{e}");
    assert_eq!(levels(&s), 2);
}

#[test]
fn more_memory_than_the_limit_is_an_error() {
    let rt = runtime("huge_memory.wat");
    let mut s = Session::new();
    let e = invoke(&rt, &mut s, false, json!({})).unwrap_err();
    assert!(e.contains("64 MB") || e.contains("memory") || e.contains("limit"), "{e}");
}

#[test]
fn the_files_permission_is_checked_before_the_command_runs() {
    let rt = runtime("forward.wat");
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("saved.bimcraft");
    let request = json!({"command": "save", "params": {"path": path}});
    let mut s = Session::new();
    let reply = invoke(&rt, &mut s, false, request.clone()).unwrap();
    assert_eq!(reply["ok"], json!(false), "{reply}");
    assert!(reply["error"].as_str().unwrap_or_default().contains("files"), "{reply}");
    assert!(!path.exists(), "no file is written without the permission");
    // With the permission the same call writes it.
    let reply = invoke(&rt, &mut s, true, request).unwrap();
    assert_eq!(reply["ok"], json!(true), "{reply}");
    assert!(path.exists());
}

#[test]
fn the_commands_that_reach_the_disk_are_refused_without_the_files_permission() {
    let rt = runtime("forward.wat");
    let folder = tempfile::tempdir().unwrap();
    let mut s = Session::new();
    let dir = folder.path().to_string_lossy().into_owned();
    // The recipe commands the old hand-kept list missed, and the material's texture: each refused before it reads
    // or writes anything.
    let calls = [
        json!({"command": "schedule", "params": {"name": "Rooms", "category": "room", "path": format!("{dir}/rooms.csv")}}),
        json!({"command": "export_fill_patterns", "params": {"path": format!("{dir}/patterns.pat")}}),
        json!({"command": "export_crosscheck", "params": {"path": format!("{dir}/check.json")}}),
        json!({"command": "import_fill_patterns", "params": {"path": format!("{dir}/patterns.pat")}}),
        json!({"command": "compare_crosscheck", "params": {"path": format!("{dir}/theirs.txt")}}),
        json!({"command": "material", "params": {"name": "Oak", "texture": {"kind": "image", "path": format!("{dir}/oak.png")}}}),
    ];
    for request in calls {
        let reply = invoke(&rt, &mut s, false, request.clone()).unwrap();
        let command = request["command"].as_str().unwrap();
        assert_eq!(reply["ok"], json!(false), "`{command}` without the permission: {reply}");
        assert!(reply["error"].as_str().unwrap_or_default().contains("files"), "`{command}`: {reply}");
    }
    let written: Vec<_> = std::fs::read_dir(folder.path()).unwrap().map(|e| e.unwrap().file_name()).collect();
    assert!(written.is_empty(), "nothing reached the disk: {written:?}");
}

/// The interpreter's session goes back to the caller's slot when a call ends any way it can, a trap included: what
/// the store held for the call must not take the session's path, its commands or its history with it.
#[test]
fn an_abi_two_module_cannot_import_abi_three_functions() {
    let e = match Runtime::new_for(2, &wat("settings.wat")) {
        Ok(_) => panic!("an ABI 2 module imported an ABI 3 function"),
        Err(e) => e,
    };
    assert!(e.contains("`settings`") && e.contains("host ABI 2"), "{e}");
    // The same module is the ABI 3 one's, and 3 may import it.
    assert!(Runtime::new_for(3, &wat("settings.wat")).is_ok());
}

#[test]
fn a_session_keeps_its_path_and_commands_through_a_call_that_traps() {
    let rt = runtime("after_call_trap.wat");
    let root = tempfile::tempdir().unwrap();
    write_plugin(root.path(), "other", "forward.wat", functions(), json!([]));
    let folder = Plugins::load_from(Some(root.path()));
    let mut s = Session::new();
    folder.register(&mut s);
    let path = root.path().join("project.bimcraft");
    s.path = Some(path.clone());
    let before = s.history().len();
    let e = invoke(&rt, &mut s, false, level("Roof")).unwrap_err();
    assert!(e.contains("failed"), "{e}");
    assert_eq!(s.path, Some(path), "the session's path is where it was");
    assert!(s.external_command("plugin:other:run").is_some(), "and its plugins' commands are still registered");
    assert_eq!(s.history().len(), before + 1, "the command the plugin ran is an undo step, as one call");
    assert_eq!(levels(&s), 3, "the step it made stands: the call ran a command, then trapped");
}

#[test]
fn a_plugin_cannot_import_the_file_system() {
    let e = match Runtime::new(&wat("imports_wasi.wat")) {
        Ok(_) => panic!("a WASI import must be refused"),
        Err(e) => e,
    };
    assert!(e.contains("wasi_snapshot_preview1") && e.contains("bimcraft"), "{e}");
}

#[test]
fn a_command_storm_stops_at_the_call_s_budget() {
    let rt = runtime("storm.wat");
    let mut s = Session::new();
    let request = json!({"command": "level", "params": {}});
    let reply = invoke(&rt, &mut s, false, request).unwrap();
    assert_eq!(reply["ok"], json!(false), "{reply}");
    assert!(reply["error"].as_str().unwrap_or_default().contains("5000 commands"), "{reply}");
}

// --- the folder, the manifests and the command registry ---

fn write_plugin(root: &Path, id: &str, module: &str, functions: Value, permissions: Value) {
    let folder = root.join(id);
    std::fs::create_dir_all(&folder).unwrap();
    let manifest = json!({
        "id": id,
        "version": "1.0.0",
        "name": id,
        "abi": 1,
        "permissions": permissions,
        "functions": functions
    });
    std::fs::write(folder.join("plugin.json"), serde_json::to_string_pretty(&manifest).unwrap()).unwrap();
    std::fs::write(folder.join("plugin.wasm"), wat(module)).unwrap();
}

fn functions() -> Value {
    json!([{"id": "run", "label": "Run"}])
}

#[test]
fn an_abi_four_plugin_describes_itself_before_its_commands_are_registered() {
    let root = tempfile::tempdir().unwrap();
    let folder = root.path().join("described");
    std::fs::create_dir_all(&folder).unwrap();
    let manifest = json!({
        "id": "described",
        "version": "1.0.0",
        "name": "Described",
        "abi": 4,
        "module": "describe.wat"
    });
    std::fs::write(folder.join("plugin.json"), serde_json::to_string_pretty(&manifest).unwrap()).unwrap();
    std::fs::write(folder.join("describe.wat"), wat("describe.wat")).unwrap();
    let plugins = Plugins::load_from(Some(root.path()));
    assert_eq!(plugins.plugins.len(), 1, "{:?}", plugins.broken);
    let p = &plugins.plugins[0];
    assert!(p.status.is_loaded(), "{:?}", p.status);
    assert_eq!(p.manifest.description, "From describe");
    assert_eq!(p.manifest.author, "BIMCraft");
    assert_eq!(p.manifest.icon.as_deref(), Some("script"));
    assert_eq!(p.manifest.functions.len(), 1);
    assert_eq!(p.manifest.functions[0].id, "hello");
    assert!(p.manifest.settings.is_none());
    assert!(p.manifest.panels.is_empty());
}

fn folder() -> tempfile::TempDir {
    let root = tempfile::tempdir().unwrap();
    write_plugin(root.path(), "good", "forward.wat", functions(), json!([]));
    root
}

/// Writes a save into the plugin's own folder: the one call that tells whether the permission reaches the plugin.
/// The host's refusal comes back as the plugin's own error: `{"ok": false, "error": …}`.
fn saves(s: &mut Session, plugins: &Plugins) -> Value {
    plugins.register(s);
    s.execute("plugin:good:run", &json!({"command": "save", "params": {"path": "saved.bimcraft"}})).unwrap()
}

fn refusal(reply: &Value) -> String {
    assert_eq!(reply["ok"], json!(false), "{reply}");
    reply["error"].as_str().unwrap_or_default().to_string()
}

#[test]
fn a_files_requesting_plugin_gets_no_files_until_the_user_grants_it() {
    let root = tempfile::tempdir().unwrap();
    write_plugin(root.path(), "good", "forward.wat", functions(), json!(["files"]));
    let mut plugins = Plugins::load_from(Some(root.path()));
    let mut s = Session::new();
    s.path = Some(root.path().join("project.bimcraft"));
    // The manifest asks; nobody granted it yet, so the call is refused before it writes anything.
    assert!(!plugins.permission_granted("good", "files"), "no grant until the user gives one");
    let e = refusal(&saves(&mut s, &plugins));
    assert!(e.contains("files permission"), "{e}");
    assert!(!root.path().join("saved.bimcraft").exists(), "nothing was written");

    // The user's grant, kept in the folder's state file, is what lets it through.
    plugins.set_permission("good", "files", true).unwrap();
    assert!(root.path().join("state.json").is_file(), "the grant is kept beside the folder's plugins");
    let reply = saves(&mut s, &plugins);
    assert_eq!(reply["ok"], json!(true), "{reply}");
    assert_eq!(reply["result"]["format"], json!("bimcraft"), "{reply}");
    // `save` without a path writes the session's own file, named as the session's path names it.
    let own = Path::new(env!("CARGO_MANIFEST_DIR")).join("saved.bimcraft");
    let wrote = own.is_file();
    let _ = std::fs::remove_file(&own);
    assert!(wrote, "the granted call wrote the project, at the session's own path");

    // It stays granted when the folder is read again; and the user can take it back.
    let again = Plugins::load_from(Some(root.path()));
    assert!(again.permission_granted("good", "files"));
    plugins.set_permission("good", "files", false).unwrap();
    let e = refusal(&saves(&mut s, &plugins));
    assert!(e.contains("files permission"), "{e}");
}

#[test]
fn a_plugin_that_does_not_ask_cannot_be_granted_the_files_permission() {
    let root = folder();
    let mut plugins = Plugins::load_from(Some(root.path()));
    let e = plugins.set_permission("good", "files", true).unwrap_err();
    assert!(e.contains("doesn't ask"), "{e}");
    assert!(!plugins.permission_granted("good", "files"));
}

#[test]
fn a_folder_of_an_older_version_keeps_its_switched_off_plugins() {
    let root = folder();
    // What the older version wrote: the switched-off list alone, in disabled.json.
    std::fs::write(root.path().join("disabled.json"), r#"{"disabled": ["good"]}"#).unwrap();
    let plugins = Plugins::load_from(Some(root.path()));
    assert_eq!(plugins.plugins[0].status, Status::Disabled, "the old file's list still switches a plugin off");
    assert!(!root.path().join("state.json").exists(), "reading it changes nothing");
    // The first change is written to the new file; the old one is left as it was.
    let mut plugins = plugins;
    plugins.set_enabled("good", true).unwrap();
    assert!(root.path().join("state.json").is_file());
    assert!(root.path().join("disabled.json").is_file(), "the older file is left in place");
    assert_eq!(Plugins::load_from(Some(root.path())).plugins[0].status, Status::Loaded);
}

#[test]
fn the_updaters_backup_and_temp_folders_are_not_plugins() {
    let root = folder();
    let source = root.path().join("good");
    for name in ["good.backup-2026-11-17-05-50-50", ".update-good-1-2"] {
        let copy = root.path().join(name);
        std::fs::create_dir_all(&copy).unwrap();
        std::fs::copy(source.join("plugin.json"), copy.join("plugin.json")).unwrap();
        std::fs::copy(source.join("plugin.wasm"), copy.join("plugin.wasm")).unwrap();
    }
    let plugins = Plugins::load_from(Some(root.path()));
    assert_eq!(plugins.plugins.len(), 1, "the working folder alone is a plugin");
    assert!(plugins.broken.is_empty(), "a backup isn't a duplicate: {:?}", plugins.broken);
    assert_eq!(plugins.plugins[0].manifest.id, "good");
}

#[test]
fn a_plugin_in_the_folder_registers_its_command_and_the_catalog_marks_it() {
    let root = folder();
    let plugins = Plugins::load_from(Some(root.path()));
    assert_eq!(plugins.plugins.len(), 1);
    assert_eq!(plugins.plugins[0].status, Status::Loaded);
    let mut s = Session::new();
    plugins.register(&mut s);
    assert!(s.external_command("plugin:good:run").is_some());
    let entry = s.catalog().as_array().unwrap().iter().find(|c| c["id"] == json!("plugin:good:run")).cloned().unwrap();
    assert_eq!(entry["plugin"], json!("good"));
    // The static catalog is unchanged: no `plugin` field, and nothing else differs.
    assert!(catalog().as_array().unwrap().iter().all(|c| c.get("plugin").is_none()));
    let reply = s.execute("plugin:good:run", &level("Roof")).unwrap();
    assert_eq!(reply["ok"], json!(true));
}

#[test]
fn one_call_is_one_undo_step_with_the_plugin_s_label() {
    let root = folder();
    let plugins = Plugins::load_from(Some(root.path()));
    let mut s = Session::new();
    plugins.register(&mut s);
    let before = s.history().len();
    s.execute("plugin:good:run", &level("Roof")).unwrap();
    assert_eq!(s.history().len(), before + 1, "one step");
    assert_eq!(s.history().last().copied(), Some("good: Run"));
    assert_eq!(levels(&s), 3);
    s.execute("undo", &json!({})).unwrap();
    assert_eq!(levels(&s), 2, "the step takes back the whole call");
}

#[test]
fn a_failed_call_leaves_no_step_and_no_change() {
    let root = tempfile::tempdir().unwrap();
    write_plugin(root.path(), "partial", "partial_trap.wat", functions(), json!([]));
    let plugins = Plugins::load_from(Some(root.path()));
    let mut s = Session::new();
    plugins.register(&mut s);
    let (before_model, before_history) = ((*s.model).clone(), s.history().len());
    let e = s.execute("plugin:partial:run", &level("Roof")).unwrap_err();
    assert!(!e.is_empty());
    assert_eq!(s.history().len(), before_history, "no undo step");
    assert_eq!(*s.model, before_model, "the model is as it was");
}

#[test]
fn without_plugins_the_catalog_and_the_history_are_exactly_as_before() {
    let mut s = Session::new();
    let expected = serde_json::to_value(catalog()).unwrap();
    assert_eq!(serde_json::to_value(s.catalog()).unwrap(), expected);
    assert!(s.history().is_empty());
    let e = s.execute("plugin:good:run", &json!({})).unwrap_err();
    assert!(e.contains("unknown command"), "{e}");
}

#[test]
fn a_broken_plugin_does_not_stop_the_others() {
    let root = folder();
    let broken = root.path().join("broken");
    std::fs::create_dir_all(&broken).unwrap();
    std::fs::write(broken.join("plugin.json"), "{ not json").unwrap();
    let plugins = Plugins::load_from(Some(root.path()));
    assert_eq!(plugins.plugins.len(), 1, "the good one is loaded");
    assert_eq!(plugins.plugins[0].manifest.id, "good");
    assert_eq!(plugins.broken.len(), 1);
    assert!(!plugins.log().is_empty(), "the refusal is in the log");
}

#[test]
fn a_plugin_that_will_not_load_says_why_and_does_not_stop_the_others() {
    let root = folder();
    write_plugin(root.path(), "wasi", "imports_wasi.wat", functions(), json!([]));
    let plugins = Plugins::load_from(Some(root.path()));
    let wasi = plugins.plugins.iter().find(|p| p.manifest.id == "wasi").unwrap();
    assert!(matches!(wasi.status, Status::Failed(_)), "{:?}", wasi.status);
    let good = plugins.plugins.iter().find(|p| p.manifest.id == "good").unwrap();
    assert_eq!(good.status, Status::Loaded);
}

#[test]
fn switching_a_plugin_off_removes_its_commands_and_tabs_until_it_is_on_again() {
    let root = tempfile::tempdir().unwrap();
    write_plugin(
        root.path(),
        "good",
        "forward.wat",
        json!([{"id": "run", "label": "Run", "tab": "Good Tab", "panel": "Good Panel", "order": 1}]),
        json!([]),
    );
    let mut plugins = Plugins::load_from(Some(root.path()));
    assert_eq!(plugins.tabs().len(), 1);
    assert_eq!(plugins.tabs()[0].name.as_deref(), Some("Good Tab"));
    plugins.set_enabled("good", false).unwrap();
    let mut s = Session::new();
    plugins.register(&mut s);
    assert!(s.external_command("plugin:good:run").is_none());
    assert!(plugins.tabs().is_empty());
    assert!(!s.catalog().as_array().unwrap().iter().any(|c| c["plugin"] == json!("good")));
    // The state is kept in the folder, so the next read agrees.
    let again = Plugins::load_from(Some(root.path()));
    assert_eq!(again.plugins[0].status, Status::Disabled);
    // And on again.
    let mut plugins = again;
    plugins.set_enabled("good", true).unwrap();
    let mut s = Session::new();
    plugins.register(&mut s);
    assert!(s.external_command("plugin:good:run").is_some());
}

#[test]
fn without_a_declared_tab_functions_go_in_the_common_section() {
    let root = folder();
    let plugins = Plugins::load_from(Some(root.path()));
    let tabs = plugins.tabs();
    assert_eq!(tabs.len(), 1);
    assert_eq!(tabs[0].name, None, "the common Plugins section");
    assert_eq!(tabs[0].panels[0].name, "good");
    assert_eq!(tabs[0].panels[0].commands[0].id, "plugin:good:run");
}

#[test]
fn a_settings_only_plugin_gets_a_tab_for_its_settings_button() {
    let root = tempfile::tempdir().unwrap();
    let write = |id: &str, name: &str, functions: Value| {
        let folder = root.path().join(id);
        std::fs::create_dir_all(&folder).unwrap();
        let manifest = json!({
            "id": id,
            "version": "1.0.0",
            "name": name,
            "abi": 3,
            "icon": "script",
            "settings": {"title": "Settings", "fields": []},
            "functions": functions
        });
        std::fs::write(folder.join("plugin.json"), serde_json::to_string(&manifest).unwrap()).unwrap();
        std::fs::write(folder.join("plugin.wasm"), wat("forward.wat")).unwrap();
    };
    write("settings", "Settings Only", json!([{"id": "run", "label": "Run", "ui": "panel"}]));
    let plugins = Plugins::load_from(Some(root.path()));
    assert!(plugins.plugins[0].status.is_loaded(), "{:?}", plugins.plugins[0].status);
    let tabs = plugins.tabs();
    let with: Vec<&bimcraft_plugin::RibbonTab> = tabs.iter().filter(|tab| tab.plugins.iter().any(|p| p == "settings")).collect();
    assert_eq!(with.len(), 1, "one tab, and no second one");
    let tab = with[0];
    assert_eq!(tab.name.as_deref(), Some("Settings Only"));
    assert_eq!(tab.icon.as_deref(), Some("script"));
    assert!(tab.panels.is_empty(), "the Settings panel is added by the window");
}

#[test]
fn a_settings_plugin_with_a_ribbon_function_keeps_its_one_tab() {
    let root = tempfile::tempdir().unwrap();
    let folder = root.path().join("settings");
    std::fs::create_dir_all(&folder).unwrap();
    let manifest = json!({
        "id": "settings",
        "version": "1.0.0",
        "name": "Settings Only",
        "abi": 3,
        "settings": {"title": "Settings", "fields": []},
        "functions": [{"id": "run", "label": "Run"}]
    });
    std::fs::write(folder.join("plugin.json"), serde_json::to_string(&manifest).unwrap()).unwrap();
    std::fs::write(folder.join("plugin.wasm"), wat("forward.wat")).unwrap();
    let plugins = Plugins::load_from(Some(root.path()));
    let tabs = plugins.tabs();
    assert_eq!(tabs.iter().filter(|tab| tab.plugins.iter().any(|p| p == "settings")).count(), 1, "{tabs:?}");
    assert_eq!(tabs[0].name, None, "the common Plugins section already holds it");
    assert_eq!(tabs[0].panels[0].commands[0].id, "plugin:settings:run");
}

#[test]
fn a_plugin_log_is_kept_for_the_window() {
    let root = folder();
    let plugins = Plugins::load_from(Some(root.path()));
    let log = Arc::new(Log::new());
    log.note("good", Level::Info, "hello");
    let runtime = runtime("forward.wat");
    let mut s = Session::new();
    let request = json!({"command": "save", "params": {"path": "/nonexistent/x.bimcraft"}});
    let _ = runtime.invoke(&mut s, "good", "run", false, &request, &log);
    assert!(log.of("good").iter().any(|e| e.level == Level::Warning), "{:?}", log.of("good"));
    assert!(!plugins.log().is_empty());
}

fn call<'a>(params: &'a Value, log: &'a Arc<Log>, limits: Limits) -> Call<'a> {
    Call {
        files: false,
        update: None,
        params,
        log,
        limits,
        settings: json!({}),
        scripts: None,
        progress: None,
        net: None,
        data: None,
        instance: std::sync::Arc::new(std::sync::Mutex::new(None)),
        selection: Vec::new(),
    }
}

/// A budget small enough that a hang is stopped in a moment: the tests that exercise the fuel must not pay for the
/// real 500 M every time.
fn small_limits() -> Limits {
    Limits { fuel: 50_000, commands: 10, profile: "test" }
}

#[test]
fn info_names_the_default_budget_and_its_limits() {
    let rt = runtime("info.wat");
    let mut s = Session::new();
    let log = Arc::new(Log::new());
    let params = json!({});
    let reply = rt.invoke_call(&mut s, "test", "run", call(&params, &log, Limits::DEFAULT)).unwrap();
    assert_eq!(reply["abi"], json!(5));
    assert_eq!(reply["plugin_dialogs"], json!(true));
    assert_eq!(reply["progress_batches"], json!(true));
    assert_eq!(reply["elements_options"], json!({"count_only": true, "only": true, "categories": true}));
    assert_eq!(reply["box_hits"], json!(true));
    assert_eq!(reply["room_dimension_plan"], json!(true));
    assert_eq!(reply["door_dimension_plan"], json!(true));
    assert_eq!(reply["building_dimension_plan"], json!(true));
    assert_eq!(reply["building_dimension_axes"], json!(true));
    assert_eq!(reply["limits"]["profile"], json!("default"));
    assert_eq!(reply["limits"]["fuel"], json!(500_000_000u64));
    assert_eq!(reply["limits"]["commands"], json!(5000));
    assert!(reply["limits"].get("seconds").is_none(), "no wall clock is part of the budget: {reply}");
    assert_eq!(reply["selection"], json!([]));
    assert_eq!(reply["selection_guids"], json!([]));
}

#[test]
fn info_reports_the_selection_snapshot_in_order_without_duplicates_or_removed_elements() {
    let rt = runtime("info.wat");
    let mut s = Session::new();
    let levels: Vec<u64> = s.model.levels().iter().map(|(id, _)| *id).collect();
    assert!(levels.len() >= 2, "a new project has two levels");
    let (first, second) = (levels[0], levels[1]);
    let params = json!({});
    let log = Arc::new(Log::new());
    let mut request = call(&params, &log, Limits::DEFAULT);
    request.selection = vec![first, first, 9_999_999_999, second];
    let reply = rt.invoke_call(&mut s, "test", "run", request).unwrap();
    assert_eq!(reply["selection"], json!([first, second]));
    assert_eq!(
        reply["selection_guids"],
        json!([s.model.elements.guid(first).unwrap().to_string(), s.model.elements.guid(second).unwrap().to_string()])
    );
}

#[test]
fn settings_answers_what_the_user_saved() {
    let rt = runtime("settings.wat");
    let mut s = Session::new();
    let log = Arc::new(Log::new());
    let params = json!({});
    let settings = json!({"folder": "/tmp/scripts", "mode": "debug"});
    let mut request = call(&params, &log, Limits::DEFAULT);
    request.settings = settings.clone();
    let reply = rt.invoke_call(&mut s, "test", "run", request).unwrap();
    assert_eq!(reply, settings);
}

#[test]
fn the_scripts_folder_lists_only_its_allowed_files() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("a.py"), "print(1)").unwrap();
    std::fs::write(dir.path().join("b.txt"), "no").unwrap();
    std::fs::write(dir.path().join("scripts.json"), "{}").unwrap();
    std::fs::create_dir(dir.path().join("sub")).unwrap();
    std::fs::write(dir.path().join("sub/c.py"), "print(2)").unwrap();
    let rt = runtime("scripts_list.wat");
    let mut s = Session::new();
    let log = Arc::new(Log::new());
    let params = json!({});
    let mut request = call(&params, &log, Limits::DEFAULT);
    request.files = true;
    request.scripts = Some(Arc::new(ScriptsAccess {
        folder: dir.path().to_path_buf(),
        extensions: vec!["py".to_string()],
        catalog: "scripts.json".to_string(),
        max_files: 200,
        max_bytes: 262_144,
    }));
    let reply = rt.invoke_call(&mut s, "test", "run", request).unwrap();
    assert_eq!(reply["ok"], json!(true), "{reply}");
    let names: Vec<&str> = reply["result"]["files"].as_array().unwrap().iter().filter_map(|f| f["name"].as_str()).collect();
    assert_eq!(names, vec!["a.py", "scripts.json"], "one level, allowed names only: {names:?}");
}

#[test]
fn without_a_granted_folder_the_scripts_are_refused() {
    let rt = runtime("scripts_list.wat");
    let mut s = Session::new();
    let log = Arc::new(Log::new());
    let params = json!({});
    let reply = rt.invoke_call(&mut s, "test", "run", call(&params, &log, Limits::DEFAULT)).unwrap();
    assert_eq!(reply["ok"], json!(false));
    assert!(reply["error"].as_str().is_some_and(|e| e.contains("PermissionError")), "{reply}");
}

#[test]
fn only_a_plugin_of_abi_five_may_import_the_network() {
    let module = wat("abi5_import.wat");
    assert!(Runtime::new_for(5, &module).is_ok(), "ABI 5 imports `bimcraft.http`");
    for abi in [1, 2, 3, 4] {
        let Err(why) = Runtime::new_for(abi, &module) else { panic!("ABI {abi} imported `bimcraft.http`") };
        assert!(why.contains("`http`"), "ABI {abi}: {why}");
    }
}

#[test]
fn a_granted_plugin_reaches_its_host_and_an_ungranted_one_is_refused_before_the_network() {
    use bimcraft_update::testing::Fake;
    let rt = Runtime::new_for(5, &wat("http_call.wat")).unwrap();
    let url = "https://api.billing.example.org/v1/license";
    let fake = Arc::new(Fake::default().respond("POST", url, 200, "{\"ok\":true}"));
    let grant = Arc::new(NetGrant {
        net: fake.clone(),
        hosts: vec!["api.billing.example.org".to_string()],
        methods: vec!["POST".to_string()],
        hour: Arc::new(HourlyBudget::default()),
    });
    let log = Arc::new(Log::new());
    let params = json!({});
    let mut s = Session::new();
    let mut run = |net: Option<Arc<NetGrant>>| {
        let call = Call {
            files: false,
            update: None,
            params: &params,
            log: &log,
            limits: Limits::DEFAULT,
            settings: json!({}),
            scripts: None,
            progress: None,
            net,
            data: None,
            instance: Arc::new(std::sync::Mutex::new(None)),
            selection: Vec::new(),
        };
        rt.invoke_call(&mut s, "test", "run", call)
    };
    let reply = run(Some(grant)).unwrap();
    assert_eq!(reply["status"], json!(200), "{reply}");
    assert_eq!(reply["body"], json!("{\"ok\":true}"), "{reply}");
    assert_eq!(fake.requests(), vec![("POST".to_string(), url.to_string())], "one request went out");
    // Without the user's grant the same module is refused, and no request reaches the network.
    let reply = run(None).unwrap();
    assert_eq!(reply["error"]["code"], json!("net_denied"), "{reply}");
    assert_eq!(fake.requests().len(), 1, "nothing else went out");
}

#[test]
fn a_call_makes_three_requests_and_the_fourth_is_refused_before_the_network() {
    use bimcraft_update::testing::Fake;
    let rt = Runtime::new_for(5, &wat("http_storm.wat")).unwrap();
    let url = "https://api.billing.example.org/v1/license";
    let fake = Arc::new(Fake::default().respond("POST", url, 200, "{}"));
    let grant = Arc::new(NetGrant {
        net: fake.clone(),
        hosts: vec!["api.billing.example.org".to_string()],
        methods: vec!["POST".to_string()],
        hour: Arc::new(HourlyBudget::default()),
    });
    let log = Arc::new(Log::new());
    let params = json!({});
    let mut s = Session::new();
    let call = Call {
        files: false,
        update: None,
        params: &params,
        log: &log,
        limits: Limits::DEFAULT,
        settings: json!({}),
        scripts: None,
        progress: None,
        net: Some(grant),
        data: None,
        instance: Arc::new(std::sync::Mutex::new(None)),
        selection: Vec::new(),
    };
    let reply = rt.invoke_call(&mut s, "test", "run", call).unwrap();
    assert_eq!(reply["error"]["code"], json!("net_budget"), "{reply}");
    assert_eq!(fake.requests().len(), 3, "three went out, the fourth was refused here");
}
