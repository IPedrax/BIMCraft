//! A big project opened, linked or imported on a thread of its own: the window keeps drawing, a box shows how far the read has
//! got (the core's [`Progress`], stage by stage, the elements counted), and Cancel stops it where the read next checks its memory,
//! the project that was open staying as it was. A file linked or imported is handed, read, to its command
//! ([`Session::ready`]), which runs in the frame as any other. What a small file takes is less than a frame's worth of waiting,
//! so it is still read in the frame (and the tests, which read small files, see it at once).

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::{Duration, Instant};

use bimcraft_core::engine::Session;
use bimcraft_core::model::Model;
use bimcraft_core::progress::{CANCELLED, Progress};
use bimcraft_i18n::msg;
use egui::{Context, Id, ProgressBar, RichText};
use serde_json::{Value, json};

use crate::lang::{t, tf};
use crate::popup::Modal;
use crate::style::pal;
use crate::{BimApp, Status};

/// Files at least this big open on a thread of their own, with the box.
pub(crate) const IN_BACKGROUND: u64 = 16 << 20;
/// IFC files at least this big too: an IFC file takes longer to read for its size than a project (a 5 MB one of a tower's rooms
/// held the window still for 22 seconds).
pub(crate) const IFC_IN_BACKGROUND: u64 = 1 << 20;

/// What the thread hands back: the model read, the path it was read from, and `open`'s reply; or why not.
type Answer = Result<(Arc<Model>, Option<PathBuf>, Value), String>;

/// What a file read on a thread of its own is for.
#[derive(Clone)]
pub(crate) enum Then {
    /// File > Open: it becomes the project, or with `template` a new one from it.
    Open { template: bool },
    /// Link Model: `link`, positioned `by` (`location` for shared coordinates).
    Link { by: &'static str, location: String },
    /// Insert > Import IFC: its elements come into the project (`insert`).
    Import,
}

/// Whether the file at `path` is read on a thread of its own, with the box.
pub(crate) fn big(path: &Path) -> bool {
    let ifc = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("ifc"));
    std::fs::metadata(path).is_ok_and(|m| m.len() >= if ifc { IFC_IN_BACKGROUND } else { IN_BACKGROUND })
}

/// A project being read.
pub(crate) struct Opening {
    then: Then,
    path: PathBuf,
    file: String,
    progress: Arc<Progress>,
    answer: Receiver<Answer>,
    since: Instant,
}

impl BimApp {
    /// Starts reading the project at `path` on a thread of its own. Whether it started: the project is replaced later, by
    /// [`poll_opening`](Self::poll_opening), and only if the file comes through.
    pub(crate) fn open_in_background(&mut self, path: &Path, template: bool) -> bool {
        self.read_in_background(path, Then::Open { template })
    }

    /// Starts reading the file at `path` on a thread of its own, for `then`. Whether it started: what it is for is done later,
    /// by [`poll_opening`](Self::poll_opening), and only if the file comes through.
    pub(crate) fn read_in_background(&mut self, path: &Path, then: Then) -> bool {
        let file = path.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned());
        if let Some(job) = &self.opening {
            self.status = Status { text: tf("{} is still being read.", &[&job.file]), error: true, folders: Vec::new() };
            return false;
        }
        let progress = Arc::new(Progress::new());
        let (send, answer) = channel();
        let (to, watched, dwg) = (path.to_path_buf(), Arc::clone(&progress), self.session.dwg.clone());
        let index_dir = self.session.index_dir.clone();
        let template = match then {
            Then::Open { template } => template,
            // Read as the command reads it (its own links not followed), and handed to it.
            Then::Link { .. } | Then::Import => {
                let spawned = std::thread::Builder::new().name("read".into()).spawn(move || {
                    let read = bimcraft_core::engine::read_project(&to, Some(watched)).map(|m| (m, None, Value::Null));
                    let _ = send.send(read);
                });
                return self.started(spawned, path, file, then, progress, answer);
            }
        };
        let spawned = std::thread::Builder::new().name("open".into()).spawn(move || {
            let mut s = Session::new();
            s.dwg = dwg;
            // `open` looks there for the scans' indexes the project's paths don't find.
            s.index_dir = index_dir;
            s.progress = Some(watched);
            // The engine runs the command under `catch_unwind` and leaves the scratch session as it was on any failure.
            let read = s
                .execute("open", &json!({"path": to.to_string_lossy(), "as_template": template}))
                .map(|reply| (Arc::clone(&s.model), s.path.clone(), reply));
            drop(s);
            let _ = send.send(read);
        });
        self.started(spawned, path, file, then, progress, answer)
    }

    /// The read under way, if its thread started.
    fn started(
        &mut self,
        spawned: std::io::Result<std::thread::JoinHandle<()>>,
        path: &Path,
        file: String,
        then: Then,
        progress: Arc<Progress>,
        answer: Receiver<Answer>,
    ) -> bool {
        if let Err(e) = spawned {
            self.status = Status { text: tf("Couldn't open {}: {}", &[&file, &e.to_string()]), error: true, folders: Vec::new() };
            return false;
        }
        self.opening = Some(Opening { then, path: path.to_path_buf(), file, progress, answer, since: Instant::now() });
        true
    }

    /// Whether a project is being read.
    pub(crate) fn opening_busy(&self) -> bool {
        self.opening.is_some()
    }

    /// Takes the read's answer when it has come: the project replaces this one, or the status says why not.
    pub(crate) fn poll_opening(&mut self, ctx: &Context) {
        let Some(job) = &self.opening else { return };
        let answer = match job.answer.try_recv() {
            Ok(answer) => answer,
            Err(TryRecvError::Empty) => {
                ctx.request_repaint_after(Duration::from_millis(50));
                return;
            }
            Err(TryRecvError::Disconnected) => Err("the read stopped without an answer".to_string()),
        };
        let Some(Opening { then, path, file, .. }) = self.opening.take() else { return };
        match (answer, then) {
            (Ok((model, at, reply)), Then::Open { .. }) => {
                // A new project tab beside the one open, with its own session.
                let mut s = Session::new();
                s.dwg = self.session.dwg.clone();
                s.index_dir = self.session.index_dir.clone();
                s.reset_shared(model, at);
                self.status = Status::default();
                self.install_new_project(s);
                self.opened_new_tab(&path, &reply);
            }
            // The command takes the model read; what it didn't take is let go.
            (Ok((model, _, _)), Then::Link { by, location }) => {
                self.session.ready = Some((path.clone(), model));
                self.link_path_by(&path, by, &location);
                self.session.ready = None;
            }
            (Ok((model, _, _)), Then::Import) => {
                self.session.ready = Some((path.clone(), model));
                self.import_ifc_path(&path);
                self.session.ready = None;
            }
            (Err(e), _) if e.ends_with(CANCELLED) => {
                self.status = Status {
                    text: tf("Reading {} was cancelled; the project stays as it was.", &[&file]),
                    error: false,
                    folders: Vec::new(),
                };
            }
            (Err(e), Then::Open { .. }) => {
                self.status = Status { text: e, error: true, folders: Vec::new() };
                self.open_failed(&path);
            }
            (Err(e), _) => self.status = Status { text: tf("Couldn't read {}: {}", &[&file, &e]), error: true, folders: Vec::new() },
        }
    }

    /// The box over the window while a project is read: its stage, a bar for what is counted, and Cancel.
    pub(crate) fn opening_box(&mut self, ctx: &Context) {
        let Some(job) = &self.opening else { return };
        let (stage, done) = job.progress.now();
        let cancelled = job.progress.cancelled();
        let seconds = job.since.elapsed().as_secs();
        let mut cancel = false;
        let (title, doing) = match job.then {
            Then::Open { .. } => (msg!("Opening"), msg!("Opening {}")),
            Then::Link { .. } => (msg!("Linking"), msg!("Linking {}")),
            Then::Import => (msg!("Importing"), msg!("Importing {}")),
        };
        Modal::new(Id::unique("opening"), t(title)).width(520.0).closable(false).show(ctx, |ui| {
            crate::popup::body(ui, |ui| {
                ui.label(RichText::new(tf(doing, &[&job.file])).strong());
                ui.add_space(6.0);
                let words = if cancelled {
                    t("Cancelling…").to_string()
                } else {
                    t(if stage.is_empty() { msg!("Starting") } else { stage }).to_string()
                };
                ui.label(RichText::new(format!("{words} · {seconds} s")).color(pal().muted));
                ui.add_space(4.0);
                let bar = match done {
                    Some(f) => ProgressBar::new(f).show_percentage(),
                    None => ProgressBar::new(0.0).animate(true),
                };
                ui.add(bar.desired_width(480.0));
            });
            crate::popup::footer(ui, |ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                    if ui.add_enabled(!cancelled, egui::Button::new(t("Cancel"))).clicked() {
                        cancel = true;
                    }
                });
            });
        });
        if cancel {
            job.progress.cancel();
        }
        ctx.request_repaint_after(Duration::from_millis(100));
    }
}
