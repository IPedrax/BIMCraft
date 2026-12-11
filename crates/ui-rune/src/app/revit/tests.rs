//! Revit files in the window's state, with no window: a file read on a thread of its own and coming in as a new unsaved project, what a
//! refusal, a panic or a missing reader leaves (the project, and a message), the report that opens by itself, one file at a time, the file
//! named at the start, and the family that opens the way egui opens one. A fake reader stands in for the real one, which the last tests
//! (with the `rvt` feature) give the synthetic project of `bimcraft-rvt`.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

use bimcraft_core::engine::Session;
use bimcraft_core::family::Category;
use bimcraft_core::model::Model;

use super::*;
use crate::profile::Profile;
use crate::project::{Source, Start};

fn folder(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("rune-revit-app-{}-{name}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("a folder");
    dir
}

/// What a reader that read a Revit project says: a model named `Fake`, from Revit 2099, with these notes.
fn imported(skipped: &[&str]) -> Imported {
    Imported {
        model: Model::new("Fake"),
        schema: "Revit 2099".into(),
        skipped: skipped.iter().map(|s| s.to_string()).collect(),
        moved: None,
    }
}

fn reader(read: impl Fn(&Path) -> Result<Imported, String> + Send + Sync + 'static) -> Option<Importer> {
    Some(Arc::new(read))
}

/// A reader that waits for the sender before it answers, so a test can look at the app while the file is being read.
fn gated() -> (mpsc::Sender<()>, Option<Importer>) {
    let (open, gate) = mpsc::channel::<()>();
    let gate = Mutex::new(gate);
    let read = reader(move |_| {
        if let Ok(g) = gate.lock() {
            let _ = g.recv();
        }
        Ok(imported(&[]))
    });
    (open, read)
}

/// The poll, until the file has been read.
fn wait(app: &mut App) {
    let deadline = Instant::now() + Duration::from_secs(60);
    while app.importing() {
        assert!(Instant::now() < deadline, "the reader never answered");
        app.poll_revit();
        std::thread::sleep(Duration::from_millis(2));
    }
}

fn said(app: &App) -> String {
    app.message.clone().expect("a message in the status bar")
}

#[test]
fn a_window_with_no_reader_says_why_a_revit_file_is_not_opened_and_nothing_changes() {
    let mut app = App::sample();
    let before = Arc::clone(&app.session.model);
    assert!(!app.open_path(PathBuf::from("/a/House.rvt")));
    let why = said(&app);
    assert!(why.contains("House.rvt") && why.contains("without Revit support"), "{why}");
    assert!(!app.importing() && Arc::ptr_eq(&app.session.model, &before));
}

#[test]
fn a_revit_family_or_template_is_refused_in_words_and_never_reaches_the_reader() {
    let calls = Arc::new(AtomicUsize::new(0));
    let seen = Arc::clone(&calls);
    let mut app = App::sample();
    app.use_revit(reader(move |_| {
        seen.fetch_add(1, Ordering::SeqCst);
        Ok(imported(&[]))
    }));
    let before = Arc::clone(&app.session.model);
    for name in ["chair.rfa", "plan.rte", "chair.rft"] {
        assert!(!app.open_path(PathBuf::from(format!("/a/{name}"))), "{name}");
        let why = said(&app);
        assert!(why.contains(name) && why.contains("not read"), "{why}");
        assert!(!app.importing());
    }
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    assert!(Arc::ptr_eq(&app.session.model, &before));
}

#[test]
fn a_reader_that_refuses_a_file_leaves_the_project_and_says_why() {
    let mut app = App::sample();
    app.use_revit(reader(|_| Err("not a Revit file".into())));
    let before = Arc::clone(&app.session.model);
    assert!(app.open_path(PathBuf::from("/a/Bad.rvt")), "the read started");
    assert!(app.importing() && app.importing_file() == Some("Bad.rvt"));
    wait(&mut app);
    assert_eq!(said(&app), "Couldn't open Bad.rvt: not a Revit file");
    assert!(Arc::ptr_eq(&app.session.model, &before) && !app.dialogs.any());
}

#[test]
fn a_reader_that_panics_is_a_message_not_a_crash() {
    let mut app = App::sample();
    app.use_revit(reader(|_: &Path| -> Result<Imported, String> { panic!("record 7 is cut short") }));
    let before = Arc::clone(&app.session.model);
    assert!(app.open_path(PathBuf::from("/a/Cut.rvt")));
    wait(&mut app);
    let why = said(&app);
    assert!(why.starts_with("Couldn't open Cut.rvt: ") && why.contains("record 7 is cut short"), "{why}");
    assert!(Arc::ptr_eq(&app.session.model, &before));
}

#[test]
fn a_reply_a_reader_makes_hostile_long_is_cut_before_the_status_bar_has_it() {
    let mut app = App::sample();
    app.use_revit(reader(|_| Err("x".repeat(50_000))));
    assert!(app.open_path(PathBuf::from("/a/Long.rvt")));
    wait(&mut app);
    assert!(said(&app).chars().count() < 2_100);
}

#[test]
fn a_project_that_comes_in_is_new_and_unsaved_and_its_report_opens_by_itself() {
    let dir = folder("install");
    let mut app = App::sample();
    app.prefs.path = Some(dir.join("settings.json"));
    app.use_revit(reader(|_| Ok(imported(&["2 walls left out, no host (ids 7, 9)", "1 doors: narrowed (ids 4)"]))));
    let before = Arc::clone(&app.session.model);
    assert!(app.open_path(PathBuf::from("/a/House.rvt")));
    wait(&mut app);
    assert!(!Arc::ptr_eq(&app.session.model, &before));
    assert_eq!(app.session.model.name, "Fake");
    assert!(app.session.path.is_none(), "saving asks for a .bimc name");
    assert!(app.dirty(), "an import is work nobody has saved: closing or replacing it asks first");
    let n = app.session.model.elements.len();
    let count = if n == 1 { "1 element".to_string() } else { format!("{n} elements") };
    assert_eq!(said(&app), format!("Opened from Revit 2099: {count}, 2 left out."));
    // What was left out is said in the report, which opens by itself, and is offered again while this project is the one open.
    assert_eq!(app.dialogs.discipline.as_ref().map(|o| o.dialog.title()), Some("Revit import report".to_string()));
    assert!(app.revit_report_ready());
    // A Revit import is in no list of recent files.
    app.open_start();
    assert!(app.dialogs.start.as_ref().is_some_and(|d| d.recent.is_empty()));
    // Nothing of the last project's history is left to undo (the refusal is the status bar's, said after the checks above).
    assert!(!app.undo());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_clean_import_opens_no_report_but_keeps_it_while_its_project_is_open() {
    let mut app = App::sample();
    app.use_revit(reader(|_| Ok(imported(&[]))));
    assert!(app.open_path(PathBuf::from("/a/Clean.rvt")));
    wait(&mut app);
    assert!(app.dialogs.discipline.is_none(), "nothing pops up over a clean import");
    assert!(app.revit_report_ready());
    app.open_revit_report();
    assert_eq!(app.dialogs.discipline.as_ref().map(|o| o.dialog.title()), Some("Revit import report".to_string()));
    // Another project is open: the report is about a project that is gone (a project's uid is the clock's, so let it tick).
    std::thread::sleep(Duration::from_millis(20));
    // The import is work nobody has saved, so another project would ask first: it is saved here, and the sample replaces it unasked.
    app.saved_model = Arc::clone(&app.session.model);
    assert!(app.start_sample());
    assert!(!app.revit_report_ready());
    app.open_revit_report();
    assert!(app.dialogs.discipline.is_none());
}

#[test]
fn one_file_is_read_at_a_time() {
    // The read waits for the test to let it go: the box is up meanwhile.
    let (open, read) = gated();
    let mut app = App::sample();
    app.use_revit(read);
    assert!(app.open_path(PathBuf::from("/a/One.rvt")));
    assert!(!app.open_path(PathBuf::from("/a/Two.rvt")), "another is not started over the first");
    assert_eq!(app.importing_file(), Some("One.rvt"));
    open.send(()).expect("the reader is waiting");
    wait(&mut app);
    assert_eq!(app.session.model.name, "Fake");
    assert!(!app.importing());
}

#[test]
fn nothing_is_opened_over_a_revit_file_being_read() {
    let dir = folder("while-reading");
    let file = dir.join("house.bimc");
    assert!(App::sample().save_as(file.clone()));
    let (open, read) = gated();
    let mut app = App::new(Session::new());
    app.use_revit(read);
    assert!(app.open_path(PathBuf::from("/a/One.rvt")));
    let before = Arc::clone(&app.session.model);
    // An Open or a drop meanwhile would be replaced when the read comes in, so it is not started.
    assert!(!app.open_path(file), "{:?}", app.message);
    assert!(Arc::ptr_eq(&app.session.model, &before) && app.importing_file() == Some("One.rvt"));
    open.send(()).expect("the reader is waiting");
    wait(&mut app);
    assert_eq!(app.session.model.name, "Fake");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_revit_file_named_at_the_start_is_read_once_the_window_is_up() {
    let mut app = App::start(&Start { source: Source::File(PathBuf::from("/a/House.rvt")), profile: Profile::Bimcraft });
    assert!(app.message.is_none(), "the core's open did not refuse it: {:?}", app.message);
    assert!(!app.importing(), "the window comes first");
    let (open, read) = gated();
    app.use_revit(read);
    assert!(app.poll_revit(), "the read starts with the first poll, and the view runs again for its box");
    assert!(app.importing(), "the reader is held, so it cannot have answered yet");
    open.send(()).expect("the reader is waiting");
    wait(&mut app);
    assert_eq!(app.session.model.name, "Fake");
    assert!(!app.poll_revit(), "nothing is left to do");
}

#[test]
fn a_revit_file_named_at_the_start_of_a_build_with_no_reader_says_why() {
    let mut app = App::start(&Start { source: Source::File(PathBuf::from("/a/House.rvt")), profile: Profile::Bimcraft });
    assert!(app.poll_revit());
    assert!(said(&app).contains("without Revit support"));
    assert!(!app.importing());
}

/// A family saved in a folder of the test's own, as a file a person could open.
fn family_file(name: &str) -> PathBuf {
    let dir = folder(name);
    let mut maker = App::sample();
    assert!(maker.new_family(Category::Furniture));
    let id = maker.families.active.expect("a document");
    let path = dir.join("Table.bimf");
    assert!(maker.save_family_to(id, path.clone()), "{:?}", maker.message);
    path
}

#[test]
fn a_family_named_at_the_start_opens_in_a_document_of_its_own_once_the_window_is_up() {
    let path = family_file("start");
    let mut app = App::start(&Start { source: Source::File(path.clone()), profile: Profile::Bimcraft });
    assert!(app.message.is_none(), "the core's open did not refuse it: {:?}", app.message);
    assert!(app.families.docs().is_empty(), "the window comes first");
    let project = Arc::clone(&app.session.model);
    assert!(app.poll_revit());
    assert_eq!(app.families.docs().len(), 1);
    assert!(app.families.active_doc().is_some(), "{:?}", app.message);
    assert!(Arc::ptr_eq(&app.session.model, &project), "the project is left as it is");
    assert!(!app.importing());
    if let Some(dir) = path.parent() {
        let _ = std::fs::remove_dir_all(dir);
    }
}

#[test]
fn a_family_chosen_in_open_opens_in_its_own_document_and_a_file_that_is_not_one_says_why() {
    let path = family_file("open");
    let mut app = App::sample();
    let project = Arc::clone(&app.session.model);
    assert!(app.open_path(path.clone()), "{:?}", app.message);
    assert_eq!(app.families.docs().len(), 1);
    assert!(Arc::ptr_eq(&app.session.model, &project));
    // Opened again, it is brought forward, not made twice.
    assert!(app.open_path(path.clone()) && app.families.docs().len() == 1);
    let junk = path.with_file_name("junk.bimf");
    std::fs::write(&junk, "not a family").expect("a file");
    app.message = None;
    assert!(!app.open_path(junk));
    assert!(app.message.is_some() && app.families.docs().len() == 1);
    if let Some(dir) = path.parent() {
        let _ = std::fs::remove_dir_all(dir);
    }
}

#[test]
fn the_start_dialogs_open_takes_a_revit_file_and_a_family_as_the_window_does() {
    let mut app = App::sample();
    app.use_revit(reader(|_| Ok(imported(&[]))));
    app.open_start();
    assert!(app.start_open(Path::new("/a/House.rvt")));
    assert!(app.dialogs.start.is_none() && app.importing(), "the dialog closes and the box takes over");
    wait(&mut app);
    assert_eq!(app.session.model.name, "Fake");
    // With no reader the dialog stays and says why, as it does for any file that will not open.
    let mut bare = App::sample();
    bare.open_start();
    assert!(!bare.start_open(Path::new("/a/House.rvt")));
    assert!(bare.dialogs.start.as_ref().and_then(|d| d.error.as_deref()).is_some_and(|e| e.contains("without Revit support")));
    assert!(bare.message.is_none(), "said in the dialog, not the status bar");
    // A family opens in its document and the dialog closes.
    let path = family_file("start-dialog");
    let mut app = App::sample();
    app.open_start();
    assert!(app.start_open(&path), "{:?}", app.dialogs.start.as_ref().map(|d| &d.error));
    assert!(app.dialogs.start.is_none() && app.families.docs().len() == 1);
    if let Some(dir) = path.parent() {
        let _ = std::fs::remove_dir_all(dir);
    }
}

#[cfg(feature = "rvt")]
mod real {
    use super::*;
    use bimcraft_rvt::project_fixture::Project;

    #[test]
    fn an_rvt_file_opens_through_the_real_reader_and_a_hostile_one_is_refused_with_the_model_unchanged() {
        let dir = folder("real");
        let file = dir.join("Barn House.rvt");
        std::fs::write(&file, Project::new(2024).file()).expect("a file");
        let mut app = App::sample();
        app.use_revit(crate::revit::reader());
        assert!(app.open_path(file.clone()));
        wait(&mut app);
        assert_eq!(app.session.model.name, "Barn House");
        assert!(said(&app).starts_with("Opened from Revit 2024: "), "{}", said(&app));
        assert!(app.session.path.is_none());
        // A file that is not Revit's: refused with the reader's words, and the project that is open stays.
        let kept = Arc::clone(&app.session.model);
        std::fs::write(&file, b"this is not a Revit file at all").expect("a file");
        assert!(app.open_path(file.clone()));
        wait(&mut app);
        assert!(said(&app).starts_with("Couldn't open Barn House.rvt: "), "{}", said(&app));
        assert!(Arc::ptr_eq(&app.session.model, &kept));
        // A file that is not there.
        assert!(app.open_path(dir.join("Gone.rvt")));
        wait(&mut app);
        assert!(said(&app).starts_with("Couldn't open Gone.rvt: ") && Arc::ptr_eq(&app.session.model, &kept));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
