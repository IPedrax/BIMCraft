//! The plugins in the app, with no window: the folder put in place, its functions found by Find and run, and what the thread that reads it does.

use std::path::PathBuf;

use bimcraft_plugin::Plugins;

use crate::app::App;
use crate::finder::{self, Found, PluginFn};

fn folder() -> PathBuf {
    let dir = std::env::temp_dir().join(format!("bimcraft-rune-plugins-app-{}", std::process::id()));
    let at = dir.join("hello");
    assert!(std::fs::create_dir_all(&at).is_ok());
    let manifest = r#"{"id": "hello", "version": "1", "name": "Hello", "abi": 1, "functions": [{"id": "hi", "label": "Say Hi"}]}"#;
    assert!(std::fs::write(at.join("plugin.json"), manifest).is_ok());
    dir
}

#[test]
fn find_lists_a_plugins_function_by_its_label_and_its_plugin_and_one_not_loaded_is_not_listed() {
    let plugin = PluginFn { id: "plugin:hello:hi".into(), label: "Say Hi".into(), plugin: "Hello".into() };
    let hits = finder::find_with("say hi", &[], std::slice::from_ref(&plugin));
    assert_eq!(
        hits.iter().find(|h| h.label == "Say Hi").map(|h| (&h.found, h.note.as_str())),
        Some((&Found::Plugin("plugin:hello:hi".into()), "Hello"))
    );
    assert!(
        finder::find_with("hello", &[], std::slice::from_ref(&plugin)).iter().any(|h| h.found == Found::Plugin("plugin:hello:hi".into())),
        "by the plugin's name"
    );
    assert!(finder::find("say hi", &[]).iter().all(|h| !matches!(h.found, Found::Plugin(_))), "no plugin, no function");
}

#[test]
fn a_plugin_that_is_read_on_a_thread_is_taken_in_when_it_is_done_and_a_function_that_is_not_there_is_refused() {
    let dir = folder();
    let mut app = App::sample();
    assert!(!app.plugins_loading() && !app.poll_plugins());
    app.load_plugins_soon(None);
    assert!(!app.plugins_loading(), "no folder, no thread");
    app.load_plugins_soon(Some(dir.clone()));
    assert!(app.plugins_loading());
    let until = std::time::Instant::now() + std::time::Duration::from_secs(30);
    while !app.poll_plugins() && std::time::Instant::now() < until {
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert!(!app.plugins_loading() && app.plugin_host.plugins.len() == 1, "the folder was read");
    assert!(app.plugin_host.plugins[0].manifest.id == "hello");
    // Find lists it when it is loaded; running a function the module does not have is the core's refusal, said in the status bar.
    if app.plugin_host.plugins[0].status.is_loaded() {
        let functions = app.plugin_functions();
        assert_eq!(functions.len(), 1);
        assert!(app.run_plugin_function(&functions[0].id, "Say Hi") || app.message.is_some());
    }
    assert!(!app.run_plugin_function("plugin:nobody:nothing", "Nothing"));
    assert!(app.message.is_some(), "{:?}", app.message);
    app.use_plugins(Plugins::empty());
    assert!(app.plugin_functions().is_empty());
    let _ = std::fs::remove_dir_all(dir);
}
