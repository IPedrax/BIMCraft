//! The plant library is read when first asked for, never when a project is made, saved or opened. A test of its own, so
//! no other test of the process has asked for it first.

use bimcraft_core::engine::Session;
use serde_json::json;

#[test]
fn the_library_loads_on_demand() {
    assert!(!bimcraft_core::plants::loaded());
    let mut s = Session::new();
    s.execute("wall", &json!({"points": [[0, 0], [4000, 0]]})).unwrap();
    let path = std::env::temp_dir().join(format!("bimcraft-plants-on-demand-{}.bimc", std::process::id()));
    s.execute("save", &json!({"path": path})).unwrap();
    let mut again = Session::new();
    again.execute("open", &json!({"path": path})).unwrap();
    let _ = std::fs::remove_file(&path);
    assert!(!bimcraft_core::plants::loaded(), "opening a project unpacked the plant library");
    // Asked for, it is there, and stays.
    let library = bimcraft_core::plants::library().expect("the shipped plant library");
    assert!(!library.entries.is_empty());
    assert!(bimcraft_core::plants::loaded());
}
