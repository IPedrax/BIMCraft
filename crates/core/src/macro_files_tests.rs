//! Run Script's file commands (`save`, `open`, `new`): a script cut into parts at each of them, Try checking paths and the
//! parts before the first `open`/`new`, and Run doing each part as one undo step and each file command between them.

use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::engine::{FileStep, PlanStep, ScriptMode, ScriptPlan, Session};

fn dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("bimcraft-macro-files-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn wall(x: f64) -> String {
    format!("wall {{\"points\": [[{x}, 0], [{x}, 3000]]}}")
}

fn run(s: &mut Session, text: &str) -> crate::engine::ScriptReport {
    let plan = s.script_plan(text, true).unwrap_or_else(|e| panic!("{text}: {e}"));
    s.script_run_plan(&plan, ScriptMode::Run).unwrap_or_else(|e| panic!("{text}: {e}"))
}

fn try_it(s: &mut Session, text: &str) -> (ScriptPlan, crate::engine::ScriptReport) {
    let plan = s.script_plan(text, true).unwrap_or_else(|e| panic!("{text}: {e}"));
    let report = s.script_run_plan(&plan, ScriptMode::Try).unwrap_or_else(|e| panic!("{text}: {e}"));
    (plan, report)
}

fn counts(path: &Path) -> Value {
    let mut s = Session::new();
    s.execute("open", &json!({"path": path})).unwrap();
    s.execute("inspect", &json!({})).unwrap()["counts"].clone()
}

fn walls(s: &mut Session) -> u64 {
    s.execute("elements", &json!({"category": "wall"})).unwrap()["count"].as_u64().unwrap()
}

fn files(plan: &ScriptPlan) -> Vec<&FileStep> {
    plan.steps
        .iter()
        .filter_map(|step| match step {
            PlanStep::File(check) => Some(&check.step),
            PlanStep::Part(_) => None,
        })
        .collect()
}

#[test]
fn save_is_a_barrier_with_one_undo_step_on_each_side_and_the_file_holds_the_first() {
    let dir = dir("save-barrier");
    let a = dir.join("a.bimc");
    let mut s = Session::new();
    let text = format!("{}\nsave {{\"path\": {}}}\n{}", wall(0.0), json!(a), wall(4000.0));
    let report = run(&mut s, &text);
    assert_eq!((report.lines, report.parts), (3, 2), "{report:?}");
    assert_eq!(report.saved.as_slice(), std::slice::from_ref(&a));
    assert_eq!(s.path.as_deref(), Some(a.as_path()));
    assert!(s.dirty(), "the part after the save is not saved yet");
    assert_eq!(s.history(), ["Script", "Script"]);
    assert_eq!(walls(&mut s), 2);
    assert_eq!(counts(&a)["wall"], 1, "the file holds the part before the save");
    // Undo takes back only the part after the save; the file on disk stays as the saved part left it.
    s.execute("undo", &json!({})).unwrap();
    assert_eq!(walls(&mut s), 1);
    assert!(!s.dirty(), "the part before the save is the saved model again");
    assert_eq!(counts(&a)["wall"], 1);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn try_writes_nothing_and_stops_after_an_open() {
    let dir = dir("try");
    let a = dir.join("a.bimc");
    let b = dir.join("b.bimc");
    let c = dir.join("c.bimc");
    let mut s = Session::new();
    s.execute("wall", &json!({"points": [[0, 0], [8000, 0]]})).unwrap();
    s.execute("save", &json!({"path": a})).unwrap();
    s.execute("wall", &json!({"points": [[0, 3000], [8000, 3000]]})).unwrap();
    {
        let mut made = Session::new();
        made.execute("wall", &json!({"points": [[0, 0], [3000, 0]]})).unwrap();
        made.execute("save", &json!({"path": b})).unwrap();
    }
    let (plan, report) = try_it(&mut s, &format!("{}\nopen {{\"path\": {}}}\n{}", wall(4000.0), json!(b), wall(8000.0)));
    assert_eq!(walls(&mut s), 2, "Try made no wall");
    assert!(s.path.as_deref() == Some(a.as_path()) && s.dirty(), "the project is as it was");
    assert!(!c.exists(), "Try wrote nothing and opened nothing");
    assert_eq!(report.parts, 1);
    assert_eq!(plan.untried, 1, "the line after open was not tried");
    assert!(matches!(files(&plan)[0], FileStep::Open { .. }));
    // A save in Try is checked and not written.
    let (_, report) = try_it(&mut s, &format!("save {{\"path\": {}}}", json!(c)));
    assert!(!c.exists(), "Try wrote no file");
    assert_eq!(report.lines, 1);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn open_saves_the_changed_project_to_its_own_file_and_opens_the_other() {
    let dir = dir("open");
    let a = dir.join("a.bimc");
    let b = dir.join("b.bimc");
    {
        let mut made = Session::new();
        made.execute("wall", &json!({"points": [[0, 0], [8000, 0]]})).unwrap();
        made.execute("save", &json!({"path": a})).unwrap();
        let mut other = Session::new();
        other.execute("wall", &json!({"points": [[0, 0], [3000, 0]]})).unwrap();
        other.execute("save", &json!({"path": b})).unwrap();
    }
    let mut s = Session::new();
    s.execute("open", &json!({"path": a})).unwrap();
    s.execute("wall", &json!({"points": [[0, 3000], [8000, 3000]]})).unwrap();
    let report = run(&mut s, &format!("open {{\"path\": {}}}", json!(b)));
    assert_eq!(report.saved.as_slice(), std::slice::from_ref(&a), "the changed project went to its own file");
    assert_eq!(report.opened.as_slice(), std::slice::from_ref(&b));
    assert_eq!(s.path.as_deref(), Some(b.as_path()));
    assert!(!s.dirty());
    assert_eq!(counts(&a)["wall"], 2, "A holds the change made before the open");
    // A clean project is not written again.
    let report = run(&mut s, &format!("open {{\"path\": {}}}", json!(a)));
    assert!(report.saved.is_empty());
    assert!(s.history().is_empty(), "open left a fresh history");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn an_open_template_saves_the_changed_project_and_starts_a_new_one_without_a_file() {
    let dir = dir("open-template");
    let a = dir.join("a.bimc");
    let template = dir.join("house.bimt");
    {
        let mut made = Session::new();
        made.execute("wall", &json!({"points": [[0, 0], [8000, 0]]})).unwrap();
        made.execute("save", &json!({"path": a})).unwrap();
        made.execute("save", &json!({"path": template})).unwrap();
    }
    let mut s = Session::new();
    s.execute("open", &json!({"path": a})).unwrap();
    s.execute("wall", &json!({"points": [[0, 3000], [8000, 3000]]})).unwrap();
    let report = run(&mut s, &format!("open {{\"path\": {}}}", json!(template)));
    assert_eq!(report.saved.as_slice(), std::slice::from_ref(&a), "the changed project went to its own file");
    assert!(s.path.is_none() && !s.dirty(), "a template starts a project with no file");
    assert_eq!(walls(&mut s), 1, "the template's content is the new project");
    assert_eq!(counts(&a)["wall"], 2, "A holds the change made before the open");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_changed_project_without_a_file_is_refused_until_discarded() {
    let dir = dir("never-saved");
    let b = dir.join("b.bimc");
    {
        let mut made = Session::new();
        made.execute("wall", &json!({"points": [[0, 0], [3000, 0]]})).unwrap();
        made.execute("save", &json!({"path": b})).unwrap();
    }
    let mut s = Session::new();
    s.execute("wall", &json!({"points": [[0, 0], [8000, 0]]})).unwrap();
    let e = s.script_plan(&format!("open {{\"path\": {}}}", json!(b)), true).unwrap_err();
    assert!(e.contains("never been saved") && e.contains("discard_current"), "{e}");
    assert!(s.path.is_none() && s.dirty());
    // The same with `discard_current`.
    let report = run(&mut s, &format!("open {{\"path\": {}, \"discard_current\": true}}", json!(b)));
    assert_eq!(report.opened.as_slice(), std::slice::from_ref(&b));
    assert!(s.path.as_deref() == Some(b.as_path()) && !s.dirty());
    // `new` refuses it the same way before it writes anything.
    let mut s = Session::new();
    s.execute("wall", &json!({"points": [[0, 0], [8000, 0]]})).unwrap();
    let c = dir.join("c.bimc");
    let e = s.script_plan(&format!("new {{\"file\": {}}}", json!(c)), true).unwrap_err();
    assert!(e.contains("never been saved"), "{e}");
    assert!(!c.exists());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn new_writes_an_empty_project_after_saving_the_changed_one_and_refuses_overwriting() {
    let dir = dir("new");
    let a = dir.join("a.bimc");
    let b = dir.join("b.bimc");
    let mut s = Session::new();
    s.execute("wall", &json!({"points": [[0, 0], [8000, 0]]})).unwrap();
    s.execute("save", &json!({"path": a})).unwrap();
    s.execute("wall", &json!({"points": [[0, 3000], [8000, 3000]]})).unwrap();
    let report = run(&mut s, &format!("new {{\"file\": {}}}", json!(b)));
    assert_eq!(report.saved.as_slice(), std::slice::from_ref(&a));
    assert_eq!(report.made.as_slice(), std::slice::from_ref(&b));
    assert_eq!(counts(&a)["wall"], 2, "the changed project was saved first");
    assert_eq!(counts(&b)["wall"], Value::Null, "the new project is empty");
    assert!(s.path.as_deref() == Some(b.as_path()) && !s.dirty());
    // An existing file is not replaced without `overwrite`.
    s.execute("wall", &json!({"points": [[0, 0], [8000, 0]]})).unwrap();
    let e = s.script_plan(&format!("new {{\"file\": {}}}", json!(b)), true).unwrap_err();
    assert!(e.contains("exists") && e.contains("overwrite"), "{e}");
    assert!(s.dirty(), "nothing was saved or replaced");
    let report = run(&mut s, &format!("new {{\"file\": {}, \"overwrite\": true}}", json!(b)));
    assert_eq!(report.saved.as_slice(), std::slice::from_ref(&b), "the changed project was saved to its own file first");
    // A template is made with `save`, never `new`.
    let e = s.script_plan(&format!("new {{\"file\": {}}}", json!(dir.join("x.bimt"))), true).unwrap_err();
    assert!(e.contains("template"), "{e}");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn new_without_a_file_starts_an_empty_project_and_save_writes_it() {
    let dir = dir("new-no-file");
    let c = dir.join("c.bimc");
    let mut s = Session::new();
    s.execute("wall", &json!({"points": [[0, 0], [8000, 0]]})).unwrap();
    // The session has no file: `new` without a path may not discard it.
    let e = s.script_plan("new {}", true).unwrap_err();
    assert!(e.contains("never been saved"), "{e}");
    let mut clean = Session::new();
    let report = run(&mut clean, &format!("new {{}}\nsave {{\"path\": {}}}", json!(c)));
    assert_eq!(report.parts, 0, "a script of file commands has no modelling part");
    assert_eq!(walls(&mut clean), 0);
    assert!(!c.exists() || counts(&c)["wall"] == Value::Null);
    assert!(clean.path.as_deref() == Some(c.as_path()) && !clean.dirty());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_save_before_new_makes_the_project_clean_so_new_without_a_file_may_follow() {
    let dir = dir("save-then-new");
    let a = dir.join("a.bimc");
    let mut s = Session::new();
    s.execute("wall", &json!({"points": [[0, 0], [8000, 0]]})).unwrap();
    // The session had no file and unsaved changes, but the save before `new` gives it both a file and a clean model.
    let report = run(&mut s, &format!("save {{\"path\": {}}}\nnew {{}}", json!(a)));
    assert_eq!(report.saved.as_slice(), std::slice::from_ref(&a));
    assert!(s.path.is_none() && !s.dirty(), "the new project has no file");
    assert_eq!(walls(&mut s), 0);
    assert_eq!(counts(&a)["wall"], 1, "the project before the new was saved");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn references_do_not_cross_a_file_barrier() {
    let dir = dir("references");
    let a = dir.join("a.bimc");
    let s = Session::new();
    let text = format!("@w = {}\nsave {{\"path\": {}}}\ndelete {{\"ids\": [\"@w\"]}}", wall(0.0), json!(a));
    let e = s.script_plan(&text, true).unwrap_err();
    assert!(e.contains("references don't cross a file barrier") && e.contains("line 3"), "{e}");
    let text = format!("{}\nsave {{\"path\": {}}}\ndelete {{\"ids\": [\"$last\"]}}", wall(0.0), json!(a));
    let e = s.script_plan(&text, true).unwrap_err();
    assert!(e.contains("references don't cross a file barrier"), "{e}");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn an_error_before_a_file_command_leaves_it_undone_and_one_after_open_keeps_the_new_project() {
    let dir = dir("errors");
    let a = dir.join("a.bimc");
    let b = dir.join("b.bimc");
    for path in [&a, &b] {
        let mut made = Session::new();
        made.execute("wall", &json!({"points": [[0, 0], [8000, 0]]})).unwrap();
        made.execute("save", &json!({"path": path})).unwrap();
    }
    let mut s = Session::new();
    s.execute("open", &json!({"path": a})).unwrap();
    let e = run_err(&mut s, &format!("{}\nnope\nopen {{\"path\": {}}}", wall(4000.0), json!(b)));
    assert!(e.contains("line 2"), "{e}");
    assert!(s.path.as_deref() == Some(a.as_path()), "the open was not done");
    assert!(!s.dirty(), "the part before the failing line was taken back");
    assert_eq!(counts(&a)["wall"], 1);
    // After open, the new project stays.
    let e = run_err(&mut s, &format!("open {{\"path\": {}}}\nnope", json!(b)));
    assert!(e.contains("line 2"), "{e}");
    assert!(s.path.as_deref() == Some(b.as_path()), "the opened project stays");
    let _ = std::fs::remove_dir_all(dir);
}

fn run_err(s: &mut Session, text: &str) -> String {
    let plan = s.script_plan(text, true).unwrap_or_else(|e| panic!("{text}: {e}"));
    s.script_run_plan(&plan, ScriptMode::Run).unwrap_err()
}

#[test]
fn an_error_after_open_in_a_later_file_command_leaves_the_opened_project() {
    let dir = dir("open-then-bad-save");
    let a = dir.join("a.bimc");
    let b = dir.join("b.bimc");
    {
        let mut made = Session::new();
        made.execute("wall", &json!({"points": [[0, 0], [8000, 0]]})).unwrap();
        made.execute("save", &json!({"path": a})).unwrap();
        let mut other = Session::new();
        other.execute("wall", &json!({"points": [[0, 0], [3000, 0]]})).unwrap();
        other.execute("save", &json!({"path": b})).unwrap();
    }
    let mut s = Session::new();
    s.execute("open", &json!({"path": a})).unwrap();
    let missing = dir.join("nowhere").join("c.bimc");
    let text = format!("open {{\"path\": {}}}\nsave {{\"path\": {}}}", json!(b), json!(missing));
    // The plan checks only up to the open: the save after it is the new project's, found when it runs.
    let plan = s.script_plan(&text, true).unwrap();
    let e = s.script_run_plan(&plan, ScriptMode::Run).unwrap_err();
    assert!(e.contains("line 2") && e.contains("nowhere"), "{e}");
    assert!(s.path.as_deref() == Some(b.as_path()), "B stays open after the failed save");
    assert_eq!(walls(&mut s), 1, "B's content is the project");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn try_with_an_error_before_open_touches_nothing() {
    let dir = dir("try-error");
    let b = dir.join("b.bimc");
    let mut s = Session::new();
    s.execute("wall", &json!({"points": [[0, 0], [8000, 0]]})).unwrap();
    {
        let mut made = Session::new();
        made.execute("save", &json!({"path": b})).unwrap();
    }
    let plan = s.script_plan(&format!("nope\nopen {{\"path\": {}, \"discard_current\": true}}", json!(b)), true).unwrap();
    let e = s.script_run_plan(&plan, ScriptMode::Try).unwrap_err();
    assert!(e.contains("line 1"), "{e}");
    assert!(b.exists(), "the file was not touched");
    assert_eq!(walls(&mut s), 1);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_script_from_outside_a_window_refuses_every_file_command() {
    let dir = dir("outside");
    let a = dir.join("a.bimc");
    let s = Session::new();
    let e = s.script_plan(&format!("save {{\"path\": {}}}", json!(a)), false).unwrap_err();
    assert!(e.contains("touches no file") && e.contains("save"), "{e}");
    let e = s.script_plan(&format!("open {{\"path\": {}}}", json!(a)), false).unwrap_err();
    assert!(e.contains("replace the project"), "{e}");
    let e = s.script_plan(&format!("new {{\"file\": {}}}", json!(a)), false).unwrap_err();
    assert!(e.contains("replace the project"), "{e}");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn read_only_and_a_cowork_guest_refuse_file_commands() {
    let dir = dir("refused");
    let a = dir.join("a.bimc");
    let mut s = Session::new();
    s.read_only = Some("test");
    let plan = s.script_plan(&format!("save {{\"path\": {}}}", json!(a)), true).unwrap();
    let e = s.script_run_plan(&plan, ScriptMode::Run).unwrap_err();
    assert!(e.contains("read-only") && e.contains("test"), "{e}");
    assert!(!a.exists());
    let mut s = Session::new();
    s.no_files = true;
    let plan = s.script_plan(&format!("save {{\"path\": {}}}", json!(a)), true).unwrap();
    let e = s.script_run_plan(&plan, ScriptMode::Run).unwrap_err();
    assert!(e.contains("Co-Work guest"), "{e}");
    assert!(!a.exists());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_save_without_a_path_or_a_file_is_an_error_and_an_export_is_a_copy() {
    let direct = dir("save-no-path");
    let mut s = Session::new();
    let e = s.script_plan("save {}", true).unwrap_err();
    assert!(e.contains("path") && e.contains("required"), "{e}");
    // An export leaves the project dirty and without a file.
    s.execute("wall", &json!({"points": [[0, 0], [8000, 0]]})).unwrap();
    let ifc = direct.join("house.ifc");
    let report = run(&mut s, &format!("save {{\"path\": {}}}", json!(ifc)));
    assert_eq!(report.saved.as_slice(), std::slice::from_ref(&ifc));
    assert!(ifc.exists());
    assert!(s.path.is_none() && s.dirty(), "an export is not the project's own file");
    let _ = std::fs::remove_dir_all(direct);
}

#[test]
fn a_new_in_a_folder_that_is_not_there_is_refused_before_the_current_project_is_saved() {
    let dir = dir("no-folder");
    let a = dir.join("a.bimc");
    let mut s = Session::new();
    s.execute("wall", &json!({"points": [[0, 0], [8000, 0]]})).unwrap();
    s.execute("save", &json!({"path": a})).unwrap();
    s.execute("wall", &json!({"points": [[0, 3000], [8000, 3000]]})).unwrap();
    let missing = dir.join("nowhere").join("b.bimc");
    let e = s.script_plan(&format!("new {{\"file\": {}}}", json!(missing)), true).unwrap_err();
    assert!(e.contains("nowhere") && e.contains("No such file or directory"), "{e}");
    assert_eq!(counts(&a)["wall"], 1, "the current project was not auto-saved for nothing");
    assert!(s.dirty());
    let _ = std::fs::remove_dir_all(dir);
}
