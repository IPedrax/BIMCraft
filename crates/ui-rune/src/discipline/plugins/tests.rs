//! The Plugins dialog, with no window: a folder of plugins (with no module beside the manifest, so each fails to load, and no WASM toolchain is needed), what is listed of each, and
//! switching a plugin, allowing its files and reading the folder again.

use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};

use super::*;
use crate::app::App;

/// A folder of plugins in the temporary directory: each (id, manifest). Removed when it goes out of scope.
struct Folder(PathBuf);

impl Folder {
    fn new(plugins: &[(&str, &str)]) -> Folder {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let dir =
            std::env::temp_dir().join(format!("bimcraft-rune-plugins-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
        for (id, manifest) in plugins {
            let at = dir.join(id);
            assert!(std::fs::create_dir_all(&at).is_ok());
            assert!(std::fs::write(at.join("plugin.json"), manifest).is_ok());
        }
        Folder(dir)
    }

    fn load(&self) -> Plugins {
        Plugins::load_from(Some(self.0.as_path()))
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

const HELLO: &str = r#"{"id": "hello", "version": "1.2", "name": "Hello", "author": "Ana", "description": "Says hello.", "abi": 1, "permissions": ["files"],
    "functions": [{"id": "hi", "label": "Say Hi"}]}"#;

/// Every text of the dialog, one a line.
fn words(d: &PluginsDialog) -> Vec<String> {
    let cell = |c: &Cell| match c {
        Cell::Text { text, .. } => text.clone(),
        Cell::Button { label, .. } => format!("[{label}]"),
        _ => String::new(),
    };
    let sections = d.sections();
    sections
        .iter()
        .flat_map(|s| std::iter::once(s.title.clone()).chain(s.rows.iter().map(|r| r.iter().map(cell).collect::<Vec<_>>().join(" "))))
        .collect()
}

#[test]
fn an_empty_folder_is_said_and_a_broken_manifest_is_listed_with_why() {
    let mut app = App::sample();
    let mut d = PluginsDialog::new();
    d.opened(&mut app);
    assert!(words(&d).iter().any(|l| l == "No plugins in the folder."), "{:?}", words(&d));
    let folder = Folder::new(&[("broken", "{ this is not json")]);
    app.use_plugins(folder.load());
    d.opened(&mut app);
    let all = words(&d);
    assert!(all.iter().any(|l| l.starts_with("Couldn't be read")), "{all:?}");
    assert!(!all.iter().any(|l| l == "No plugins in the folder."));
}

#[test]
fn a_plugin_is_listed_with_its_functions_switched_off_and_on_and_its_files_allowed_and_taken_back() {
    let mut app = App::sample();
    let folder = Folder::new(&[("hello", HELLO)]);
    app.use_plugins(folder.load());
    let mut d = PluginsDialog::new();
    d.opened(&mut app);
    let all = words(&d);
    assert!(all.iter().any(|l| l == "Hello 1.2"), "{all:?}");
    assert!(all.iter().any(|l| l.starts_with("hello \u{b7} Ana \u{b7} 1 function")), "{all:?}");
    assert!(all.iter().any(|l| l.contains("Says hello.")), "the plugin's own words, since it asks for files: {all:?}");
    // Its module is not there, so it failed, and says why.
    assert!(
        !app.plugin_host.plugins[0].status.is_loaded()
            && all.iter().any(|l| l.starts_with("hello") && l.contains("Error") && l.contains("[Enable]")),
        "{all:?}"
    );
    assert!(app.plugin_functions().is_empty(), "a plugin that did not load offers no function");
    // Switched off, it says so; switched on again, it tries again and fails as before.
    assert_eq!(d.press("disable", 0, &mut app), Outcome::Keep);
    assert_eq!(app.plugin_host.plugins[0].status, Status::Disabled);
    assert!(words(&d).iter().any(|l| l.contains("Disabled") && l.contains("[Enable]")), "{:?}", words(&d));
    assert_eq!(d.press("enable", 0, &mut app), Outcome::Keep);
    assert!(matches!(app.plugin_host.plugins[0].status, Status::Failed(_)));
    // Files: asked by the manifest, answered by the user, and taken back.
    assert!(!app.plugin_host.permission_granted("hello", "files"));
    assert_eq!(d.press("permit", 0, &mut app), Outcome::Keep);
    assert!(app.plugin_host.permission_granted("hello", "files") && d.error().is_none(), "{:?}", d.error());
    assert!(words(&d).iter().any(|l| l.contains("Revoke file access") && l.contains("Allowed")), "{:?}", words(&d));
    d.press("permit", 0, &mut app);
    assert!(!app.plugin_host.permission_granted("hello", "files"), "taken back");
    assert_eq!(d.press("refresh", 0, &mut app), Outcome::Keep);
    assert!(app.message.as_deref().is_some_and(|m| m.contains("read again")), "{:?}", app.message);
    assert_eq!(d.press("close", 0, &mut app), Outcome::Close);
}
