//! The project's file lifecycle (`save`, `new`, `open` and `Session::dirty`): a project changed and not saved, saved to its own
//! file, and what `new` and `open` do to it before they replace it.

use std::path::{Path, PathBuf};

use serde_json::json;

use crate::engine::Session;

fn dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("bimcraft-lifecycle-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn wall() -> serde_json::Value {
    json!({"points": [[0, 0], [8000, 0]]})
}

fn counts(path: &Path) -> serde_json::Value {
    let mut s = Session::new();
    s.execute("open", &json!({"path": path})).unwrap();
    s.execute("inspect", &json!({})).unwrap()["counts"].clone()
}

#[test]
fn dirty_is_the_model_since_it_was_last_opened_created_or_saved() {
    let dir = dir("dirty");
    let project = dir.join("house.bimc");
    let mut s = Session::new();
    assert!(!s.dirty(), "a new project is clean");
    s.execute("wall", &wall()).unwrap();
    assert!(s.dirty(), "the wall changed it");
    s.execute("save", &json!({"path": project})).unwrap();
    assert!(!s.dirty() && s.path.as_deref() == Some(project.as_path()));
    s.execute("undo", &json!({})).unwrap();
    assert!(s.dirty(), "undo took the wall away");
    s.execute("redo", &json!({})).unwrap();
    assert!(!s.dirty(), "redo put back the saved model itself");
    // An export is a copy: the project keeps its file and its unsaved changes.
    s.execute("wall", &json!({"points": [[0, 3000], [4000, 3000]]})).unwrap();
    s.execute("save", &json!({"path": dir.join("house.ifc")})).unwrap();
    assert!(s.dirty() && s.path.as_deref() == Some(project.as_path()));
    // A template is a copy too, and `open` makes a project clean in its own file.
    s.execute("save", &json!({"path": dir.join("house.bimt")})).unwrap();
    assert!(s.dirty() && s.path.as_deref() == Some(project.as_path()));
    let mut t = Session::new();
    t.execute("open", &json!({"path": project})).unwrap();
    assert!(!t.dirty() && t.path.as_deref() == Some(project.as_path()));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn open_saves_the_changed_project_to_its_own_file_and_says_where() {
    let dir = dir("open");
    let a = dir.join("a.bimc");
    let b = dir.join("b.bimc");
    {
        let mut made = Session::new();
        made.execute("wall", &wall()).unwrap();
        made.execute("save", &json!({"path": a})).unwrap();
    }
    let mut s = Session::new();
    s.execute("open", &json!({"path": a})).unwrap();
    s.execute("wall", &json!({"points": [[0, 3000], [4000, 3000]]})).unwrap();
    {
        let mut made = Session::new();
        made.execute("wall", &json!({"points": [[0, 0], [3000, 0]]})).unwrap();
        made.execute("save", &json!({"path": b})).unwrap();
    }
    let reply = s.execute("open", &json!({"path": b})).unwrap();
    assert_eq!(reply["saved_current"], json!(a), "{reply}");
    assert!(s.path.as_deref() == Some(b.as_path()) && !s.dirty());
    assert_eq!(counts(&a)["wall"], 2, "the changed project was written to its own file");
    // A clean project is not written again.
    let reply = s.execute("open", &json!({"path": a})).unwrap();
    assert_eq!(reply["saved_current"], json!(null), "{reply}");
    assert_eq!(counts(&a)["wall"], 2);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_project_that_was_never_saved_is_refused_unless_it_may_be_discarded() {
    let dir = dir("never-saved");
    let b = dir.join("b.bimc");
    let mut made = Session::new();
    made.execute("wall", &wall()).unwrap();
    made.execute("save", &json!({"path": b})).unwrap();
    let mut s = Session::new();
    s.execute("wall", &wall()).unwrap();
    let e = s.execute("open", &json!({"path": b})).unwrap_err();
    assert!(e.contains("never been saved") && e.contains("discard_current"), "{e}");
    assert!(s.path.is_none() && s.dirty(), "the project stays as it was");
    let reply = s.execute("open", &json!({"path": b, "discard_current": true})).unwrap();
    assert_eq!(reply["saved_current"], json!(null));
    assert!(s.path.as_deref() == Some(b.as_path()) && !s.dirty());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_failed_open_leaves_the_saved_project_open_and_names_the_file() {
    let dir = dir("failed-open");
    let a = dir.join("a.bimc");
    let missing = dir.join("missing.bimc");
    let mut s = Session::new();
    s.execute("wall", &wall()).unwrap();
    s.execute("save", &json!({"path": a})).unwrap();
    s.execute("wall", &json!({"points": [[0, 3000], [4000, 3000]]})).unwrap();
    let e = s.execute("open", &json!({"path": missing})).unwrap_err();
    assert!(e.contains("missing.bimc"), "{e}");
    assert!(s.path.as_deref() == Some(a.as_path()), "still the project it was");
    assert!(!s.dirty());
    assert_eq!(counts(&a)["wall"], 2, "it was saved first");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn new_writes_an_empty_project_and_refuses_to_overwrite_until_told_to() {
    let dir = dir("new");
    let a = dir.join("a.bimc");
    let b = dir.join("b.bimc");
    let mut s = Session::new();
    s.execute("wall", &wall()).unwrap();
    s.execute("save", &json!({"path": a})).unwrap();
    s.execute("wall", &json!({"points": [[0, 3000], [4000, 3000]]})).unwrap();
    let reply = s.execute("new", &json!({"file": b})).unwrap();
    assert_eq!((reply["path"].as_str(), reply["saved_current"].as_str()), (b.to_str(), a.to_str()), "{reply}");
    assert_eq!(counts(&a)["wall"], 2, "the changed project was saved first");
    assert_eq!(counts(&b)["wall"], json!(null), "the new project is empty");
    assert!(s.path.as_deref() == Some(b.as_path()) && !s.dirty());
    // An existing file is not replaced without `overwrite`.
    s.execute("wall", &wall()).unwrap();
    let e = s.execute("new", &json!({"file": b})).unwrap_err();
    assert!(e.contains("exists") && e.contains("overwrite"), "{e}");
    assert!(s.path.as_deref() == Some(b.as_path()) && s.dirty(), "nothing changed");
    let reply = s.execute("new", &json!({"file": b, "overwrite": true})).unwrap();
    assert_eq!(reply["saved_current"], json!(b), "the changed project was saved to its own file first");
    // A .bimt is a template, made with `save`, never `new`.
    let e = s.execute("new", &json!({"file": dir.join("x.bimt")})).unwrap_err();
    assert!(e.contains("template"), "{e}");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn new_of_a_project_never_saved_is_refused_unless_discarded() {
    let dir = dir("new-never-saved");
    let b = dir.join("b.bimc");
    let mut s = Session::new();
    s.execute("wall", &wall()).unwrap();
    let e = s.execute("new", &json!({"file": b})).unwrap_err();
    assert!(e.contains("never been saved") && e.contains("discard_current"), "{e}");
    assert!(!b.exists(), "nothing was written");
    s.execute("new", &json!({"file": b, "discard_current": true})).unwrap();
    assert!(b.exists() && s.path.as_deref() == Some(b.as_path()));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_write_that_fails_leaves_the_project_and_its_history_as_they_were() {
    let dir = dir("read-only");
    let a = dir.join("a.bimc");
    let mut s = Session::new();
    s.execute("wall", &wall()).unwrap();
    s.execute("save", &json!({"path": a})).unwrap();
    s.execute("wall", &json!({"points": [[0, 3000], [4000, 3000]]})).unwrap();
    // A file in a folder that isn't there cannot be written, and a `new` there must not reset the session.
    let missing = dir.join("nowhere").join("b.bimc");
    let e = s.execute("new", &json!({"file": missing})).unwrap_err();
    assert!(e.contains("nowhere"), "{e}");
    assert!(s.path.as_deref() == Some(a.as_path()));
    assert_eq!(s.history(), ["Wall", "Wall"], "the history is as it was");
    // The folder is not there, so nothing was auto-saved for a file that cannot be made: the change is still unsaved.
    assert!(s.dirty());
    assert_eq!(counts(&a)["wall"], 1);
    let _ = std::fs::remove_dir_all(dir);
}
