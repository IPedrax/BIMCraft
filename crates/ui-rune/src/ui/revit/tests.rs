//! A Revit file being read, driven headless: the box over the window, the keys standing down under it, the answer taking it away, and the
//! top bar's button for the report; and what Open offers to pick.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

use bimcraft_core::import::Imported;
use bimcraft_core::model::Model;
use rune::{Env, FileDialogOptions, Key, KeyEvent, Mods, Runtime};

use super::for_open;
use crate::app::App;
use crate::revit::Importer;
use crate::ui::{on_key, poll, view};

fn window() -> Runtime<App> {
    let mut rt = Runtime::new(App::sample(), view, (1280.0, 800.0), Env::new(true, 1.0));
    rt.poll = Some(poll);
    rt.on_key = Some(on_key);
    for _ in 0..3 {
        rt.frame(0.0);
    }
    rt
}

fn imported(skipped: &[&str]) -> Imported {
    Imported {
        model: Model::new("Fake"),
        schema: "Revit 2099".into(),
        skipped: skipped.iter().map(|s| s.to_string()).collect(),
        moved: None,
    }
}

/// A reader that waits for `open` before it answers, so the box can be looked at while the file is being read.
fn gated(skipped: &'static [&'static str]) -> (mpsc::Sender<()>, Importer) {
    let (open, gate) = mpsc::channel::<()>();
    let gate = Mutex::new(gate);
    let reader: Importer = Arc::new(move |_: &Path| {
        if let Ok(g) = gate.lock() {
            let _ = g.recv();
        }
        Ok(imported(skipped))
    });
    (open, reader)
}

/// Frames, until the file has been read and its answer taken through the poll.
fn until_read(rt: &mut Runtime<App>) {
    let deadline = Instant::now() + Duration::from_secs(60);
    while rt.state.importing() {
        assert!(Instant::now() < deadline, "the file was not read");
        rt.frame(0.016);
        std::thread::sleep(Duration::from_millis(2));
    }
    for _ in 0..3 {
        rt.frame(0.016);
    }
}

fn ctrl_k() -> KeyEvent {
    KeyEvent { key: Key::Command('k'), mods: Mods { cmd: true, ..Mods::default() } }
}

#[test]
fn a_file_being_read_holds_the_window_under_a_box_and_the_answer_takes_it_away() {
    let (open, reader) = gated(&[]);
    let mut rt = window();
    rt.update(|s, _| s.use_revit(Some(reader)));
    assert!(rt.find("revit-import-text").is_none(), "no box while nothing is read");
    rt.update(|s, _| {
        s.open_path(PathBuf::from("/a/House.rvt"));
    });
    rt.frame(0.0);
    let said = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("revit-import-text")).and_then(|e| e.text);
    assert_eq!(said.as_deref(), Some("Opening a Revit file: House.rvt"));
    // The keys stand down: Ctrl+K would open Find, and Delete would take the selection away.
    rt.key(ctrl_k());
    rt.frame(0.0);
    assert!(rt.state.dialogs.find.is_none(), "Find does not open under the box");
    // The answer comes in through the poll, and the box goes.
    open.send(()).expect("the reader is waiting");
    until_read(&mut rt);
    assert!(rt.find("revit-import-text").is_none(), "the box is gone");
    assert_eq!(rt.state.session.model.name, "Fake");
    rt.key(ctrl_k());
    rt.frame(0.0);
    assert!(rt.state.dialogs.find.is_some(), "the keys are the window's again");
}

#[test]
fn a_family_document_shown_is_put_aside_so_the_box_is_over_the_project_it_replaces() {
    let (open, reader) = gated(&[]);
    let mut rt = window();
    rt.update(|s, _| {
        s.use_revit(Some(reader));
        s.new_family(bimcraft_core::family::Category::Furniture);
        assert!(s.families.active.is_some());
        s.open_path(PathBuf::from("/a/House.rvt"));
    });
    rt.frame(0.0);
    assert!(rt.state.families.active.is_none() && rt.find("revit-import-text").is_some());
    assert_eq!(rt.state.families.docs().len(), 1, "the document stays open");
    open.send(()).expect("the reader is waiting");
    until_read(&mut rt);
}

#[test]
fn a_refused_file_takes_the_box_away_and_says_why_in_the_status_bar() {
    let mut rt = window();
    rt.update(|s, _| {
        let reader: Importer = Arc::new(|_: &Path| Err("not a Revit file".to_string()));
        s.use_revit(Some(reader));
        s.open_path(PathBuf::from("/a/Bad.rvt"));
    });
    until_read(&mut rt);
    assert!(rt.find("revit-import-text").is_none());
    assert_eq!(rt.state.message.as_deref(), Some("Couldn't open Bad.rvt: not a Revit file"));
}

#[test]
fn the_top_bar_offers_the_import_report_while_its_project_is_open() {
    let (open, reader) = gated(&["2 walls left out, no host (ids 7, 9)"]);
    let mut rt = window();
    assert!(rt.find("revit-report").is_none(), "no report before an import");
    rt.update(|s, _| {
        s.use_revit(Some(reader));
        s.open_path(PathBuf::from("/a/House.rvt"));
    });
    open.send(()).expect("the reader is waiting");
    until_read(&mut rt);
    // The report came up by itself; closed, it is offered again.
    assert!(rt.state.dialogs.discipline.is_some());
    rt.update(|s, _| s.dialogs.clear());
    // A dialog that closes cools for a moment, and takes no press until it has.
    for _ in 0..60 {
        rt.frame(1.0 / 60.0);
    }
    let at = rt.find("revit-report").expect("the report's button in the top bar");
    assert!(at.0 > 0.0 && at.0 < 1280.0, "the button is inside the window, not pushed off the bar: {at:?}");
    rt.pointer_down(at.0, at.1);
    rt.pointer_up(at.0, at.1);
    rt.frame(0.0);
    assert_eq!(rt.state.dialogs.discipline.as_ref().map(|o| o.dialog.title()), Some("Revit import report".to_string()));
    // Another project is open: the button goes.
    rt.update(|s, _| {
        s.dialogs.clear();
        std::thread::sleep(Duration::from_millis(20));
        // The import is work nobody has saved, so another project would ask first: it is saved here, and the sample replaces it unasked.
        s.saved_model = std::sync::Arc::clone(&s.session.model);
        s.start_sample();
    });
    rt.frame(0.0);
    assert!(rt.find("revit-report").is_none());
}

#[test]
fn open_offers_revit_projects_only_where_this_build_reads_them_and_families_as_a_kind_of_their_own() {
    let options = for_open(FileDialogOptions::default().filter("BIMCraft", &["bimc", "ifc"]));
    let (project, family) = (&options.filters[0], &options.filters[1]);
    assert_eq!(project.1.contains(&"rvt".to_string()), cfg!(feature = "rvt"));
    assert!(project.1.contains(&"bimc".to_string()) && project.1.contains(&"ifc".to_string()));
    assert_eq!(family.1, ["bimf".to_string()]);
    assert_eq!(options.filters.len(), 2);
}
