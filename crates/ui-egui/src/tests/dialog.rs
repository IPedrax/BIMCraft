//! The system's file dialogs run on a thread of their own, so the window keeps its event loop while one is open (issue 43,
//! where a drag reaching a window that sat inside a dialog's run loop aborted the app on macOS). No test opens a real
//! dialog: the answer arrives on a channel, as the thread sends it.

use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::mpsc::{Sender, channel};
use std::time::{Duration, Instant};

use super::*;
use crate::Status;
use crate::dialog::{DIALOG_TIMEOUT, Dialog};

/// A dialog that, once answered, says the paths in the status box.
fn open_dialog(h: &mut Harness<BimApp>) -> Sender<Option<Vec<PathBuf>>> {
    let (tx, answer) = channel();
    let then = Box::new(|app: &mut BimApp, paths: Vec<PathBuf>| {
        let said: Vec<String> = paths.iter().map(|p| p.display().to_string()).collect();
        app.status = Status { text: said.join("; "), error: false, folders: Vec::new() };
    });
    h.state_mut().dialog = Some(Dialog { answer, then, what: "Open", started: Instant::now() });
    tx
}

/// How many dialogs the test has begun and not answered yet.
fn begun() -> usize {
    crate::dialog::BEGUN.with(|b| b.borrow().len())
}

#[test]
fn a_dialogs_path_is_acted_on_in_a_later_frame_and_the_window_goes_on_meanwhile() {
    let mut h = app(BOX);
    let tx = open_dialog(&mut h);
    h.step();
    h.step();
    assert!(h.state().dialog.is_some() && h.state().status.text.is_empty(), "no answer yet: nothing done, and the frames run");
    tx.send(Some(vec!["/projects/house.bimcraft".into()])).unwrap();
    h.step();
    assert!(h.state().dialog.is_none());
    assert_eq!(h.state().status.text, "/projects/house.bimcraft");
    // A dialog that picks several gives them all, in order.
    let tx = open_dialog(&mut h);
    tx.send(Some(vec!["/scans/a.ply".into(), "/scans/b.ply".into()])).unwrap();
    h.step();
    assert_eq!(h.state().status.text, "/scans/a.ply; /scans/b.ply");
}

#[test]
fn a_cancelled_dialog_does_nothing_and_a_dialog_whose_thread_died_is_dropped() {
    let mut h = app(BOX);
    let tx = open_dialog(&mut h);
    tx.send(None).unwrap();
    h.step();
    assert!(h.state().dialog.is_none() && h.state().status.text.is_empty(), "Cancel is not an answer");
    let tx = open_dialog(&mut h);
    drop(tx);
    h.step();
    assert!(h.state().dialog.is_none(), "so the next dialog can open");
    assert!(h.state().status.text.is_empty());
}

#[test]
fn a_second_ask_while_one_is_open_says_so_and_opens_no_second_dialog() {
    let mut h = app(BOX);
    let ctx = h.ctx.clone();
    h.state_mut().ask_file(&ctx, rfd::AsyncFileDialog::new(), false, |_, _| {});
    h.step();
    assert!(h.state().dialog.is_some());
    assert_eq!(begun(), 1);
    // Recent, so the status is about a dialog still within its timeout however long the test machine takes.
    h.state_mut().dialog.as_mut().unwrap().started = Instant::now();
    h.state_mut().ask_file(&ctx, rfd::AsyncFileDialog::new(), false, |_, _| {});
    h.step();
    assert_eq!(begun(), 1, "the first dialog is still open: no second one");
    assert_eq!(h.state().status.text, "A file dialog is already open (Open). Close it or wait.");
    // Cancel clears it, and the next ask begins another.
    let tx = crate::dialog::BEGUN.with(|b| b.borrow_mut().pop()).unwrap();
    tx.send(None).unwrap();
    h.step();
    assert!(h.state().dialog.is_none());
    h.state_mut().ask_file(&ctx, rfd::AsyncFileDialog::new(), false, |_, _| {});
    h.step();
    assert_eq!(begun(), 1);
    assert!(h.state().dialog.is_some());
}

#[test]
fn the_status_says_which_dialog_is_open() {
    let mut h = app(BOX);
    let ctx = h.ctx.clone();
    h.state_mut().ask_folder(&ctx, rfd::AsyncFileDialog::new(), |_, _| {});
    h.step();
    h.state_mut().dialog.as_mut().unwrap().started = Instant::now();
    h.state_mut().ask_file(&ctx, rfd::AsyncFileDialog::new(), true, |_, _| {});
    h.step();
    assert_eq!(h.state().status.text, "A file dialog is already open (Choose folder). Close it or wait.");
}

#[test]
fn file_open_begins_one_dialog_and_a_second_open_says_one_is_open() {
    let mut h = app(BOX);
    // Ctrl+O is Open, as the File menu's Project… is: the same action, without the menu's submenu state in the way.
    h.key_press_modifiers(Modifiers::COMMAND, Key::O);
    h.run();
    assert_eq!(begun(), 1, "Open begins one dialog");
    assert!(h.state().dialog.is_some());
    // Recent, so the status is about a dialog still within its timeout however long the test machine takes.
    h.state_mut().dialog.as_mut().unwrap().started = Instant::now();
    h.key_press_modifiers(Modifiers::COMMAND, Key::O);
    h.run();
    assert_eq!(begun(), 1, "still one: the first has not answered");
    assert_eq!(h.state().status.text, "A file dialog is already open (Open). Close it or wait.");
}

#[test]
fn a_dialog_that_never_answers_is_let_go_and_the_next_ask_works() {
    let mut h = app(BOX);
    let ctx = h.ctx.clone();
    let answered = Rc::new(Cell::new(false));
    let seen = Rc::clone(&answered);
    h.state_mut().ask_file(&ctx, rfd::AsyncFileDialog::new(), false, move |_, _| seen.set(true));
    h.step();
    assert!(h.state().dialog.is_some());
    // Past the timeout, as though the user had walked away.
    h.state_mut().dialog.as_mut().unwrap().started -= DIALOG_TIMEOUT + Duration::from_millis(1);
    h.step();
    assert!(h.state().dialog.is_none(), "the dialog is let go");
    assert!(h.state().status.error);
    assert_eq!(h.state().status.text, "The file dialog did not answer; try again.");
    assert!(!answered.get(), "a timeout does not run what waited on an answer");
    // And the next ask begins another.
    let before = begun();
    h.state_mut().ask_file(&ctx, rfd::AsyncFileDialog::new(), false, |_, _| {});
    h.step();
    assert_eq!(begun(), before + 1);
    assert!(h.state().dialog.is_some());
}
