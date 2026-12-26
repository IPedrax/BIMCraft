//! The system's file dialogs. One run inside the window's event handler nests a run loop of its own in it, and on macOS
//! a drag that reaches the window meanwhile re-enters the handler and aborts the app (issue 43). So a dialog is only begun on
//! the window's thread (AppKit wants that, and the sheet it opens does not block) and waited for on a thread of its own: the
//! window keeps its event loop, and the path comes back in a later frame.
//!
//! A dialog is made parented to the window (issue 49): the window manager then keeps it above BIMCraft and gives it the
//! focus. The parent window is only known while a frame runs, so an ask made while the window is drawn is queued and begun
//! at the frame's end, where [`BimApp::start_dialogs`] has the frame. A dialog that never answers is let go after
//! [`DIALOG_TIMEOUT`], so the next ask works again instead of being ignored forever.

use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::time::{Duration, Instant};

use egui::Context;

use bimcraft_i18n::msg;

use crate::lang::{t, tf};
use crate::{BimApp, Status};

/// How long a dialog may stay unanswered before the window lets it go and the next ask works again. Tests age a dialog's
/// `started` instead of waiting for this, so the value is the same in a test as in the window.
pub(crate) const DIALOG_TIMEOUT: Duration = Duration::from_secs(60);

/// What is done with the paths a dialog gives.
pub(crate) type Then = Box<dyn FnOnce(&mut BimApp, Vec<PathBuf>)>;

/// A dialog that is open: what it answers, what to do with its paths, what it asks for, and when it began.
pub(crate) struct Dialog {
    pub(crate) answer: Receiver<Option<Vec<PathBuf>>>,
    pub(crate) then: Then,
    /// What the dialog asks for, for the status: "Open", "Save As", "Choose folder".
    pub(crate) what: &'static str,
    /// When it began, for the timeout.
    pub(crate) started: Instant,
}

/// The system dialog a queued ask will begin.
pub(crate) enum Ask {
    /// One file to open, or (`save`) where to save one.
    File { dialog: rfd::AsyncFileDialog, save: bool },
    /// One file or several to open.
    Files(rfd::AsyncFileDialog),
    /// A folder.
    Folder(rfd::AsyncFileDialog),
}

impl Ask {
    /// The dialog with the window as its parent, where the platform can take one.
    fn with_parent(self, frame: &eframe::Frame) -> Self {
        match self {
            Ask::File { dialog, save } => Ask::File { dialog: dialog.set_parent(frame), save },
            Ask::Files(dialog) => Ask::Files(dialog.set_parent(frame)),
            Ask::Folder(dialog) => Ask::Folder(dialog.set_parent(frame)),
        }
    }

    /// The future that opens the dialog and waits for its answer.
    fn future(self) -> Pin<Box<dyn Future<Output = Option<Vec<rfd::FileHandle>>> + Send>> {
        match self {
            Ask::File { dialog, save } => {
                if save {
                    Box::pin(async move { dialog.save_file().await.map(|f| vec![f]) })
                } else {
                    Box::pin(async move { dialog.pick_file().await.map(|f| vec![f]) })
                }
            }
            Ask::Files(dialog) => Box::pin(async move { dialog.pick_files().await }),
            Ask::Folder(dialog) => Box::pin(async move { dialog.pick_folder().await.map(|f| vec![f]) }),
        }
    }
}

/// An ask waiting for the end of the frame, where the parent window is known.
pub(crate) struct Request {
    pub(crate) ask: Ask,
    pub(crate) what: &'static str,
    pub(crate) then: Then,
}

impl BimApp {
    /// Asks for a file to open, or for where to save one (`save`), and calls `then` with the path in a later frame. Nothing
    /// happens if the dialog is cancelled, and a second dialog is not opened while one is: the status says so.
    pub(crate) fn ask_file(
        &mut self,
        ctx: &Context,
        dialog: rfd::AsyncFileDialog,
        save: bool,
        then: impl FnOnce(&mut BimApp, PathBuf) + 'static,
    ) {
        let what = if save { msg!("Save As") } else { msg!("Open") };
        self.begin(
            ctx,
            Ask::File { dialog, save },
            what,
            Box::new(|app, paths| {
                if let Some(path) = paths.into_iter().next() {
                    then(app, path);
                }
            }),
        );
    }

    /// Asks for a folder, and calls `then` with its path in a later frame, as [`BimApp::ask_file`] does.
    pub(crate) fn ask_folder(&mut self, ctx: &Context, dialog: rfd::AsyncFileDialog, then: impl FnOnce(&mut BimApp, PathBuf) + 'static) {
        self.begin(
            ctx,
            Ask::Folder(dialog),
            msg!("Choose folder"),
            Box::new(|app, paths| {
                if let Some(path) = paths.into_iter().next() {
                    then(app, path);
                }
            }),
        );
    }

    /// Asks for one file or several to open, and calls `then` with their paths in a later frame, as [`BimApp::ask_file`] does.
    pub(crate) fn ask_files(
        &mut self,
        ctx: &Context,
        dialog: rfd::AsyncFileDialog,
        then: impl FnOnce(&mut BimApp, Vec<PathBuf>) + 'static,
    ) {
        self.begin(ctx, Ask::Files(dialog), msg!("Open"), Box::new(then));
    }

    /// Queues an ask: within a frame it is begun at the frame's end, where [`BimApp::start_dialogs`] knows the window to
    /// parent it to; outside one (a caller driving the app, as a test does) it begins at once.
    fn begin(&mut self, ctx: &Context, ask: Ask, what: &'static str, then: Then) {
        self.dialog_requests.push(Request { ask, what, then });
        if !self.in_frame {
            self.start_dialogs(ctx, None);
        }
    }

    /// Begins the asks made while this frame was drawn. Only one dialog is open at a time: an ask made while another is open
    /// within [`DIALOG_TIMEOUT`] says so instead of opening a second one, and an old one past it is let go first.
    pub(crate) fn start_dialogs(&mut self, ctx: &Context, frame: Option<&eframe::Frame>) {
        let requests: Vec<Request> = std::mem::take(&mut self.dialog_requests);
        for request in requests {
            self.start_dialog(ctx, frame, request);
        }
    }

    fn start_dialog(&mut self, ctx: &Context, frame: Option<&eframe::Frame>, request: Request) {
        if let Some(open) = &self.dialog {
            if open.started.elapsed() < DIALOG_TIMEOUT {
                self.status = Status {
                    text: tf("A file dialog is already open ({}). Close it or wait.", &[t(open.what)]),
                    error: false,
                    folders: Vec::new(),
                };
                return;
            }
            log::warn!("file dialog `{}` did not answer in {:?}; starting another", open.what, DIALOG_TIMEOUT);
            self.status = Status { text: t("The file dialog did not answer; try again.").to_string(), error: true, folders: Vec::new() };
            self.dialog = None;
        }
        let ask = match frame {
            Some(frame) => request.ask.with_parent(frame),
            None => request.ask,
        };
        let future = ask.future();
        let (tx, answer) = channel();
        wait(ctx, future, tx);
        self.dialog = Some(Dialog { answer, then: request.then, what: request.what, started: Instant::now() });
        crate::popup::file_dialog_open(ctx, true);
        ctx.request_repaint();
    }

    /// Once a frame: acts on the path an open dialog has given. A thread that died leaves no answer, and the dialog is dropped.
    /// An answer that never comes lets the dialog go after [`DIALOG_TIMEOUT`], with a status that says to try again.
    pub(crate) fn dialog_answered(&mut self, ctx: &Context) {
        self.dialog_answered_or_not(ctx);
        crate::popup::file_dialog_open(ctx, self.dialog.is_some());
    }

    fn dialog_answered_or_not(&mut self, ctx: &Context) {
        let Some(open) = self.dialog.take() else { return };
        match open.answer.try_recv() {
            Ok(paths) => {
                if let Some(paths) = paths.filter(|p| !p.is_empty()) {
                    (open.then)(self, paths);
                }
            }
            Err(TryRecvError::Empty) => {
                if open.started.elapsed() >= DIALOG_TIMEOUT {
                    log::warn!("file dialog `{}` timed out after {:?}", open.what, DIALOG_TIMEOUT);
                    self.status =
                        Status { text: t("The file dialog did not answer; try again.").to_string(), error: true, folders: Vec::new() };
                } else {
                    let left = DIALOG_TIMEOUT - open.started.elapsed();
                    self.dialog = Some(open);
                    ctx.request_repaint_after(left);
                }
            }
            Err(TryRecvError::Disconnected) => {
                log::warn!("file dialog `{}` closed without an answer", open.what);
            }
        }
    }
}

/// Waits for `future`'s answer on a thread of its own and sends it on `tx`. The future is made by the caller, on the window's
/// thread: on macOS that is where the dialog is begun (its sheet opens at once and does not block), and only waiting for it
/// is done on the thread.
#[cfg(not(test))]
fn wait(ctx: &Context, future: Pin<Box<dyn Future<Output = Option<Vec<rfd::FileHandle>>> + Send>>, tx: Sender<Option<Vec<PathBuf>>>) {
    let ctx = ctx.clone();
    std::thread::spawn(move || {
        let files = pollster::block_on(future);
        let _ = tx.send(files.map(|f| f.iter().map(|f| f.path().to_path_buf()).collect()));
        ctx.request_repaint();
    });
}

/// A test opens no system dialog: the dialog it begins is answered through `BEGUN`'s sender.
#[cfg(test)]
fn wait(_: &Context, future: Pin<Box<dyn Future<Output = Option<Vec<rfd::FileHandle>>> + Send>>, tx: Sender<Option<Vec<PathBuf>>>) {
    drop(future);
    BEGUN.with(|b| b.borrow_mut().push(tx));
}

#[cfg(test)]
thread_local! {
    /// The answer to each dialog begun in the test's thread, oldest first.
    pub(crate) static BEGUN: std::cell::RefCell<Vec<Sender<Option<Vec<PathBuf>>>>> = const { std::cell::RefCell::new(Vec::new()) };
}
