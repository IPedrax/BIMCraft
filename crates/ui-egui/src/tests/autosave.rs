use super::*;
use bimcraft_core::autosave::{backup_path, old_backup_path};
use std::time::{Duration, Instant};

fn enable(h: &mut Harness<BimApp>, root: &std::path::Path) {
    let ctx = h.ctx.clone();
    h.state_mut().enable_autosave(root.to_path_buf(), &ctx);
}

fn until(h: &mut Harness<BimApp>, ready: impl Fn(&Harness<BimApp>) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !ready(h) {
        assert!(Instant::now() < deadline, "autosave did not finish: {}", h.state().status.text);
        h.step();
        std::thread::sleep(Duration::from_millis(1));
    }
    h.run();
}

fn due(h: &mut Harness<BimApp>) {
    h.state_mut().autosave.next_due = Instant::now();
    h.step();
}

fn fixture(dir: &std::path::Path) -> (std::path::PathBuf, std::path::PathBuf, Vec<u8>) {
    let project = dir.join("house.bimcraft");
    let backup = backup_path(&project);
    let mut s = Session::new();
    s.execute("save", &json!({"path": project})).unwrap();
    let original = std::fs::read(&project).unwrap();
    s.execute("wall", &json!({"points": [[0,0],[4000,0]]})).unwrap();
    s.execute("autosave", &json!({"path": backup})).unwrap();
    (project, backup, original)
}

#[test]
fn background_autosave_keeps_the_editing_session_dirty_and_moves_out_of_temp_on_save() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = app("");
    enable(&mut h, &dir.path().join("temp"));
    until(&mut h, |h| h.state().autosave.discovering == 0);
    h.state_mut().session.execute("wall", &json!({"points": [[0,0],[4000,0]]})).unwrap();
    let model = Arc::clone(&h.state().session.model);
    let history: Vec<String> = h.state().session.history().into_iter().map(str::to_string).collect();
    due(&mut h);
    until(&mut h, |h| !h.state().autosave.busy);
    let temp = h.state().autosave.active.clone().unwrap();
    assert!(temp.starts_with(dir.path().join("temp")) && temp.exists());
    assert!(h.state().dirty());
    assert!(Arc::ptr_eq(&model, &h.state().session.model));
    assert_eq!(history, h.state().session.history().into_iter().map(str::to_string).collect::<Vec<_>>());
    let project = dir.path().join("house.bimcraft");
    assert!(h.state_mut().save_to(&project));
    until(&mut h, |_| !temp.exists());
    assert!(!h.state().dirty());
    until(&mut h, |h| h.state().autosave.discovering == 0);
    h.state_mut().session.execute("wall", &json!({"points": [[0,1000],[4000,1000]]})).unwrap();
    due(&mut h);
    until(&mut h, |h| !h.state().autosave.busy);
    assert!(backup_path(&project).exists());
}

#[test]
fn save_as_preserves_and_offers_a_backup_already_beside_the_destination() {
    let dir = tempfile::tempdir().unwrap();
    let (project, backup, _) = fixture(dir.path());
    let bytes = std::fs::read(&backup).unwrap();
    let mut h = app("");
    enable(&mut h, &dir.path().join("temp"));
    until(&mut h, |h| h.state().autosave.discovering == 0);
    assert!(h.state_mut().save_to(&project));
    until(&mut h, |h| h.query_by_label("Recover").is_some());
    assert_eq!(std::fs::read(backup).unwrap(), bytes);
}

#[test]
fn damaged_original_still_offers_its_healthy_backup() {
    let dir = tempfile::tempdir().unwrap();
    let (project, _, _) = fixture(dir.path());
    std::fs::write(&project, b"damaged original").unwrap();
    let mut h = app("");
    enable(&mut h, &dir.path().join("temp"));
    assert!(!h.state_mut().open_path(&project));
    until(&mut h, |h| h.query_by_label("Recover").is_some());
    press(&mut h, "Recover");
    assert_eq!(walls(&h).len(), 1);
    assert!(h.state().dirty());
    assert_eq!(h.state().session.path.as_ref(), Some(&project));
}

#[test]
fn opening_offers_recover_discard_and_postpone_and_protects_postponed_data() {
    let dir = tempfile::tempdir().unwrap();
    let (project, backup, original) = fixture(dir.path());
    let recovery_bytes = std::fs::read(&backup).unwrap();
    let mut h = app("");
    enable(&mut h, &dir.path().join("temp"));
    assert!(h.state_mut().open_path(&project));
    until(&mut h, |h| h.query_by_label("Postpone").is_some());
    for label in ["Recover", "Discard", "Postpone"] {
        assert!(h.query_by_label(label).is_some());
    }
    press(&mut h, "Postpone");
    assert!(walls(&h).is_empty() && !h.state().dirty());
    h.state_mut().session.execute("wall", &json!({"points": [[0,1000],[4000,1000]]})).unwrap();
    due(&mut h);
    until(&mut h, |h| !h.state().autosave.busy);
    assert_eq!(std::fs::read(&backup).unwrap(), recovery_bytes, "postponed recovery must not be overwritten");
    assert_eq!(std::fs::read(&project).unwrap(), original);
    assert!(h.state_mut().save_to(&project));
    h.run();
    assert_eq!(std::fs::read(&backup).unwrap(), recovery_bytes, "Save also preserves an unresolved recovery");
    press(&mut h, "File");
    press(&mut h, "Recover Autosave…");
    press(&mut h, "Recover");
    assert_eq!(walls(&h).len(), 1);
    assert_eq!(walls(&h)[0].0, P2(0.0, 0.0));
    assert!(h.state().dirty());
    assert_eq!(h.state().session.path.as_ref(), Some(&project));
    assert!(h.state_mut().save_to(&project));
    until(&mut h, |_| !backup.exists());
}

#[test]
fn discard_removes_only_the_backup_and_a_corrupt_recovery_stays_available() {
    let dir = tempfile::tempdir().unwrap();
    let (project, backup, original) = fixture(dir.path());
    std::fs::write(&backup, b"broken snapshot").unwrap();
    let mut h = app("");
    enable(&mut h, &dir.path().join("temp"));
    h.state_mut().open_path(&project);
    until(&mut h, |h| h.query_by_label("Recover").is_some());
    press(&mut h, "Recover");
    assert!(h.state().status.error);
    assert!(h.query_by_label("Postpone").is_some());
    assert!(walls(&h).is_empty());
    press(&mut h, "Discard");
    until(&mut h, |_| !backup.exists());
    assert_eq!(std::fs::read(project).unwrap(), original);
}

#[test]
fn startup_recovers_an_untitled_project_without_adopting_the_temporary_file_as_its_path() {
    let dir = tempfile::tempdir().unwrap();
    let backup = backup_path(&dir.path().join("untitled"));
    let mut s = Session::new();
    s.execute("wall", &json!({"points": [[0,0],[4000,0]]})).unwrap();
    s.execute("autosave", &json!({"path": backup})).unwrap();
    let mut h = app("");
    enable(&mut h, dir.path());
    until(&mut h, |h| h.query_by_label("Recover").is_some());
    press(&mut h, "Recover");
    assert_eq!(walls(&h).len(), 1);
    assert!(h.state().dirty() && h.state().session.path.is_none());
    let project = dir.path().join("recovered.bimcraft");
    assert!(h.state_mut().save_to(&project));
    until(&mut h, |_| !backup.exists());
}

#[test]
fn autosave_settings_are_editable_and_persisted() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("settings.json");
    let mut h = app("");
    h.state_mut().use_settings(file.clone());
    press(&mut h, "Settings");
    press(&mut h, "Files");
    assert_eq!(h.state().autosave.interval_minutes, 2);
    pick(&mut h, Role::CheckBox, "Autosave in the background");
    assert_eq!(h.state().autosave.interval_minutes, 0);
    press(&mut h, "Close");
    let mut again = app("");
    again.state_mut().use_settings(file.clone());
    assert_eq!(again.state().autosave.interval_minutes, 0);
    // Invalid input preserves the default, rather than wrapping or disabling recovery.
    std::fs::write(&file, br#"{"autosave_minutes":18446744073709551615}"#).unwrap();
    let mut again = app("");
    again.state_mut().use_settings(file.clone());
    assert_eq!(again.state().autosave.interval_minutes, 2);
    std::fs::write(&file, br#"{"autosave_minutes":5}"#).unwrap();
    again.state_mut().use_settings(file);
    assert_eq!(again.state().autosave.interval_minutes, 5);
}

#[test]
fn resolving_a_postponed_backup_retires_the_temporary_fallback_after_the_next_snapshot() {
    let dir = tempfile::tempdir().unwrap();
    let (project, backup, _) = fixture(dir.path());
    let mut h = app("");
    enable(&mut h, &dir.path().join("temp"));
    h.state_mut().open_path(&project);
    until(&mut h, |h| h.query_by_label("Postpone").is_some());
    press(&mut h, "Postpone");
    h.state_mut().session.execute("wall", &json!({"points": [[0,1000],[4000,1000]]})).unwrap();
    due(&mut h);
    until(&mut h, |h| !h.state().autosave.busy);
    let fallback = h.state().autosave.active.clone().unwrap();
    assert!(fallback.exists() && fallback != backup);
    press(&mut h, "File");
    press(&mut h, "Recover Autosave…");
    press(&mut h, "Discard");
    until(&mut h, |h| h.state().autosave.candidates.is_empty());
    assert!(fallback.exists(), "keep the last durable copy until a replacement is saved");
    due(&mut h);
    until(&mut h, |h| !h.state().autosave.busy && !fallback.exists());
    assert!(backup.exists() && h.state().dirty());
}

#[test]
fn failed_background_write_reports_an_error_and_can_retry_without_interrupting_editing() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = app("");
    enable(&mut h, &dir.path().join("temp"));
    until(&mut h, |h| h.state().autosave.discovering == 0);
    h.state_mut().session.execute("wall", &json!({"points": [[0,0],[4000,0]]})).unwrap();
    let backup = h.state().autosave.active.clone().unwrap();
    due(&mut h);
    until(&mut h, |h| !h.state().autosave.busy);
    let original = std::fs::read(&backup).unwrap();
    h.state_mut().session.execute("wall", &json!({"points": [[0,1000],[4000,1000]]})).unwrap();
    h.state_mut().autosave.active = Some(dir.path().join("missing-folder").join("snapshot.bimcraft"));
    due(&mut h);
    until(&mut h, |h| !h.state().autosave.busy);
    assert!(h.state().status.error && h.state().dirty());
    assert_eq!(std::fs::read(&backup).unwrap(), original);
    assert!(h.query_by_label("Recovery copy found").is_none(), "background failure must not open a modal");
    assert_eq!(walls(&h).len(), 2);
    h.state_mut().autosave.active = Some(backup.clone());
    due(&mut h);
    until(&mut h, |h| !h.state().autosave.busy);
    assert_ne!(std::fs::read(backup).unwrap(), original);
}

#[test]
fn a_project_put_in_the_sessions_place_gets_a_copy_of_its_own_and_the_old_one_stays_until_that_is_written() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = app("");
    enable(&mut h, &dir.path().join("temp"));
    until(&mut h, |h| h.state().autosave.discovering == 0);
    h.state_mut().session.execute("wall", &json!({"points": [[0,0],[4000,0]]})).unwrap();
    due(&mut h);
    until(&mut h, |h| !h.state().autosave.busy);
    let old = h.state().autosave.active.clone().unwrap();
    assert!(old.exists());
    // New, through the session as a script or an embedder does it (the control port turns an agent's away).
    h.state_mut().session.execute("new", &json!({})).unwrap();
    h.run();
    let fresh = h.state().autosave.active.clone().unwrap();
    assert_ne!(fresh, old, "the new project does not write over the old one's copy");
    assert!(old.exists(), "unsaved work nobody was asked about stays until the new project has a copy of its own");
    h.state_mut().session.execute("wall", &json!({"points": [[0,1000],[4000,1000]]})).unwrap();
    due(&mut h);
    until(&mut h, |h| !h.state().autosave.busy && !old.exists());
    assert!(fresh.exists());
}

#[test]
fn a_backup_an_earlier_version_left_is_offered_recovered_and_gone_once_saved() {
    // Before the short names a backup was `house.bimcraft.autosave.bimcraft`; one left by a crash still counts.
    let dir = tempfile::tempdir().unwrap();
    let project = dir.path().join("house.bimcraft");
    let backup = old_backup_path(&project);
    let mut s = Session::new();
    s.execute("save", &json!({"path": project})).unwrap();
    s.execute("wall", &json!({"points": [[0,0],[4000,0]]})).unwrap();
    s.execute("autosave", &json!({"path": backup})).unwrap();
    let original = std::fs::read(&project).unwrap();
    let mut h = app("");
    enable(&mut h, &dir.path().join("temp"));
    assert!(h.state_mut().open_path(&project));
    until(&mut h, |h| h.query_by_label("Recover").is_some());
    press(&mut h, "Recover");
    assert_eq!(walls(&h).len(), 1);
    assert!(h.state().dirty());
    assert_eq!(h.state().session.path.as_ref(), Some(&project));
    assert_eq!(std::fs::read(&project).unwrap(), original, "recovering opens it as unsaved work, the original untouched");
    assert!(h.state_mut().save_to(&project));
    until(&mut h, |_| !backup.exists());
    // The project now has the new name's backup, not the old.
    h.state_mut().session.execute("wall", &json!({"points": [[0,1000],[4000,1000]]})).unwrap();
    due(&mut h);
    until(&mut h, |h| !h.state().autosave.busy);
    assert!(backup_path(&project).exists() && !backup.exists());
}

#[test]
fn untitled_backups_of_either_name_are_offered_at_startup() {
    let dir = tempfile::tempdir().unwrap();
    let old = old_backup_path(&dir.path().join("untitled-before"));
    let mut s = Session::new();
    s.execute("wall", &json!({"points": [[0,0],[4000,0]]})).unwrap();
    s.execute("autosave", &json!({"path": old})).unwrap();
    let mut h = app("");
    enable(&mut h, dir.path());
    until(&mut h, |h| h.query_by_label("Recover").is_some());
    press(&mut h, "Recover");
    assert_eq!(walls(&h).len(), 1);
    assert!(h.state().dirty() && h.state().session.path.is_none());
    assert!(h.state_mut().save_to(&dir.path().join("recovered.bimc")));
    until(&mut h, |_| !old.exists());
}

fn project_file(dir: &std::path::Path, name: &str) -> std::path::PathBuf {
    let path = dir.join(name);
    let mut s = Session::new();
    s.script(r#"wall {"points": [[0,0],[3000,0]]}"#).unwrap();
    s.execute("save", &json!({"path": path})).unwrap();
    path
}

#[test]
fn each_open_project_writes_its_own_recovery_copy_and_goes_on_autosaving_across_switches() {
    let dir = tempfile::tempdir().unwrap();
    let alpha = project_file(dir.path(), "Alpha.bimc");
    let beta = project_file(dir.path(), "Beta.bimc");
    let mut h = app("");
    enable(&mut h, &dir.path().join("temp"));
    until(&mut h, |h| h.state().autosave.discovering == 0);
    assert!(h.state_mut().open_path(&alpha));
    let alpha_uid = h.state().project_seq;
    until(&mut h, |h| h.state().autosave.discovering == 0);
    h.state_mut().run("wall", json!({"points": [[0, 1000], [2000, 1000]]}));
    due(&mut h);
    assert!(h.state().autosave.busy, "Alpha's copy is being written");
    // Beta comes forward while it is: its own changes go to its own copy, never into Alpha's.
    assert!(h.state_mut().open_path(&beta));
    h.run();
    until(&mut h, |h| h.state().autosave.discovering == 0);
    h.state_mut().run("wall", json!({"points": [[0, 1000], [2000, 1000]]}));
    due(&mut h);
    until(&mut h, |h| !h.state().autosave.busy);
    assert!(backup_path(&beta).exists(), "Beta's copy");
    assert!(backup_path(&alpha).exists(), "Alpha's copy, written before");
    // Back to Alpha: its next change is written too, whatever became of the notice of the copy written while Beta was in front.
    assert!(h.state_mut().switch_project_uid(alpha_uid));
    let before = std::fs::read(backup_path(&alpha)).unwrap();
    h.state_mut().run("wall", json!({"points": [[0, 2000], [2000, 2000]]}));
    due(&mut h);
    until(&mut h, |h| !h.state().autosave.busy);
    assert_ne!(std::fs::read(backup_path(&alpha)).unwrap(), before, "Alpha's copy was written again");
    // Closing Beta takes Beta's copy away and leaves Alpha's.
    let ctx = h.ctx.clone();
    let beta_uid = h.state().open_project_list().into_iter().find(|(_, _, n, _)| n == "Beta").unwrap().0;
    h.state_mut().quit_discarded.insert(beta_uid);
    h.state_mut().close_project_uid(beta_uid, &ctx);
    until(&mut h, |_| !backup_path(&beta).exists());
    assert!(backup_path(&alpha).exists());
    // Quitting, with Alpha's changes let go, takes Alpha's too.
    h.state_mut().quit_discarded.insert(alpha_uid);
    let ctx = h.ctx.clone();
    h.state_mut().guard(crate::Pending::Close, &ctx);
    until(&mut h, |_| !backup_path(&alpha).exists());
    assert!(h.state().closing);
}

#[test]
fn quitting_takes_the_recovery_copy_of_a_clean_project_behind_the_one_in_front() {
    let dir = tempfile::tempdir().unwrap();
    let alpha = project_file(dir.path(), "Alpha.bimc");
    let beta = project_file(dir.path(), "Beta.bimc");
    let mut h = app("");
    enable(&mut h, &dir.path().join("temp"));
    until(&mut h, |h| h.state().autosave.discovering == 0);
    assert!(h.state_mut().open_path(&alpha));
    until(&mut h, |h| h.state().autosave.discovering == 0);
    h.state_mut().run("wall", json!({"points": [[0, 1000], [2000, 1000]]}));
    due(&mut h);
    until(&mut h, |h| !h.state().autosave.busy);
    assert!(backup_path(&alpha).exists());
    // Alpha is saved, so clean, and goes behind Beta: its copy is still on disk.
    assert!(h.state_mut().save_to(&alpha));
    assert!(h.state_mut().open_path(&beta));
    h.run();
    until(&mut h, |h| h.state().autosave.discovering == 0);
    let ctx = h.ctx.clone();
    h.state_mut().guard(crate::Pending::Close, &ctx);
    assert!(h.state().closing, "nothing to ask");
    until(&mut h, |_| !backup_path(&alpha).exists());
}
