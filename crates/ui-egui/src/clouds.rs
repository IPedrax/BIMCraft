//! Point clouds: Insert > Point Cloud asks for scan files, then a box for how to bring them in (name, units, spacing,
//! positioning, as Revit's Link Point Cloud asks), and runs `point_cloud`. Big files are read first on a thread of their own
//! (`Session::read_scan_ahead`), the window drawing on with a box of how far the read has got and Cancel; `point_cloud` then
//! places what was read, one undo step on the window's session.

use crate::popup::Modal;

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::{Duration, Instant};

use bimcraft_core::cloud::ScanRead;
use bimcraft_core::engine::{IndexBuilt, Session};
use bimcraft_core::graphics::{ScanBy, ScanColour};
use bimcraft_core::progress::{CANCELLED, Progress};
use bimcraft_core::units::Units;
use bimcraft_i18n::msg;
use egui::{Align, Button, Context, Grid, Id as UiId, Layout, ProgressBar, RichText, TextEdit, Ui};
use serde_json::{Value, json};

use crate::BimApp;
use crate::lang::{t, tf};
use crate::properties::number;
use crate::style::pal;

/// Scan files at least this big together are read on a thread of their own, with the box: a smaller one takes less than the
/// box would be shown for (and the tests, which bring small files in, see them come in at once).
pub(crate) const IN_BACKGROUND: u64 = if cfg!(test) { 256 << 10 } else { 16 << 20 };

/// Scan files being read on a thread of their own, for `point_cloud` with `params` to place; or a scan's index built again, for
/// `point_cloud_index` with `params` to take.
pub(crate) struct CloudReading {
    params: Value,
    /// What the box says it does: "Reading survey.las", "Rebuilding the index of survey".
    title: String,
    /// What it says when it was cancelled.
    cancelled: String,
    pub(crate) progress: Arc<Progress>,
    answer: Receiver<Result<Ahead, String>>,
    since: Instant,
}

/// What was done on the thread of its own.
enum Ahead {
    Scan(ScanRead),
    Index(IndexBuilt),
}

/// The units a scan's coordinates may be in, as `point_cloud` names them.
const UNITS: [&str; 5] = ["m", "mm", "cm", "in", "ft"];

/// Bringing scan files in: what was picked and how, until OK or Cancel.
pub(crate) struct CloudBox {
    paths: Vec<PathBuf>,
    name: String,
    units: &'static str,
    /// One point kept in each cube this wide, mm, as typed; blank keeps them all.
    spacing: String,
    /// Where its file's coordinates put it (Origin to Origin), or its middle on the origin (Center to Center).
    /// Positioning: `centre`, `file` (origin to origin) or `shared` (the files' coordinates are the map's).
    origin: &'static str,
    /// By shared coordinates: the active location taken from the scan instead.
    acquire: bool,
    /// Keep full detail: every point in an index beside the project's file (`point_cloud`'s `index`), the project keeping
    /// only the top of it. On at first for big files; off, and greyed out, while the project has no file to keep it beside.
    pub(crate) index: bool,
    /// Why it couldn't be brought in, shown in the box.
    error: Option<String>,
}

/// Scan files bigger than this together keep full detail at first, as `point_cloud`'s `index: "auto"` decides.
pub(crate) const INDEX_FROM: u64 = 64 << 20;

impl BimApp {
    /// Insert > Point Cloud: the files the user picks, then the box for them.
    pub(crate) fn point_cloud_dialog(&mut self, ctx: &Context) {
        let formats = ["pts", "xyz", "txt", "ply", "las", "laz", "e57", "rcp", "rcs"];
        let dialog = rfd::AsyncFileDialog::new().add_filter(t("Point clouds"), &formats);
        self.ask_files(ctx, dialog, |app, paths| app.point_cloud_paths(paths));
    }

    /// Opens the box for bringing in the scan files `paths`, named for the first.
    pub(crate) fn point_cloud_paths(&mut self, paths: Vec<PathBuf>) {
        let name = paths.first().and_then(|p| p.file_stem()).map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        let index = files_size(&paths) > INDEX_FROM;
        self.cloud_box =
            Some(CloudBox { paths, name, units: "m", spacing: String::new(), origin: "centre", acquire: false, index, error: None });
    }

    pub(crate) fn point_cloud_window(&mut self, ctx: &Context) {
        if self.cloud_reading.is_some() {
            return;
        }
        let saved = self.session.path.is_some();
        let Some(b) = self.cloud_box.as_mut() else { return };
        let (mut ok, mut close) = (false, false);
        let r = Modal::new(UiId::unique("point-cloud"), t("Point Cloud")).icon(crate::icons::Icon::PointCloud).width(440.0).show(ctx, |ui| {
            crate::popup::body(ui, |ui| {
                ui.add_space(6.0);
                let what = match b.paths.as_slice() {
                    [one] => one.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
                    all => tf("{} files, brought in as one scan's stations", &[&all.len().to_string()]),
                };
                ui.label(what);
                ui.add_space(6.0);
                Grid::new("point-cloud-grid").num_columns(2).spacing([12.0, 6.0]).show(ui, |ui| {
                    let l = ui.label(t("Name"));
                    ui.add_sized([220.0, 20.0], TextEdit::singleline(&mut b.name)).labelled_by(l.id);
                    ui.end_row();
                    let l = ui.label(t("Units"));
                    let c = egui::ComboBox::from_id_salt("point-cloud-units").selected_text(b.units).show_ui(ui, |ui| {
                        for u in UNITS {
                            ui.selectable_value(&mut b.units, u, u);
                        }
                    });
                    c.response.labelled_by(l.id);
                    ui.end_row();
                    let l = ui.label(t("Spacing (mm)"));
                    ui.add_sized([220.0, 20.0], TextEdit::singleline(&mut b.spacing).hint_text(t("all the points"))).labelled_by(l.id);
                    ui.end_row();
                });
                ui.add_space(6.0);
                ui.label(t("Positioning"));
                ui.radio_value(&mut b.origin, "centre", t("Auto - Center to Center"))
                    .on_hover_text(t("Its middle on the project's origin and its foot on the level"));
                ui.radio_value(&mut b.origin, "file", t("Auto - Origin to Origin"))
                    .on_hover_text(t("Where its file's coordinates put it, as the survey placed it"));
                ui.radio_value(&mut b.origin, "shared", t("Auto - By Shared Coordinates")).on_hover_text(t(
                    "Its coordinates are the site's (a survey's): it goes where the active location puts them, turned to match",
                ));
                ui.add_enabled(b.origin == "shared", egui::Checkbox::new(&mut b.acquire, t("Acquire coordinates from it")))
                    .on_hover_text(t("The active location is set from the scan's instead, so it lands on the project's origin"));
                ui.add_space(6.0);
                ui.checkbox(&mut b.index, t("Keep full detail (index beside the project)")).on_hover_text(t(
                    "Every point goes in a file beside the project's, which views read as they come near; the project keeps a share of them",
                ));
                if !saved && b.index {
                    ui.label(RichText::new(t("The project has no file yet: the index is kept beside the scan's file.")).color(pal().muted));
                }
                if let Some(e) = &b.error {
                    ui.add_space(6.0);
                    ui.label(RichText::new(e).color(pal().error));
                }
            });
            crate::popup::footer(ui, |ui| {
                ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                    close = ui.button(t("Cancel")).clicked();
                    ok = ui.add_enabled(!b.name.trim().is_empty(), crate::popup::primary(t("OK"))).clicked();
                });
            });
        });
        if ok {
            self.bring_in_cloud();
        } else if close || r.should_close() {
            self.cloud_box = None;
        }
    }

    /// Find Index… on a scan in the Project Browser: its index's file picked in the system's dialog, then
    /// `point_cloud_index` reads it there.
    pub(crate) fn find_cloud_index(&mut self, ctx: &Context, cloud: String) {
        let dialog = rfd::AsyncFileDialog::new().add_filter(t("Point cloud index"), &["bimpc"]);
        let dialog = match self.session.path.as_ref().and_then(|p| p.parent()) {
            Some(dir) => dialog.set_directory(dir),
            None => dialog,
        };
        self.ask_file(ctx, dialog, false, move |app, path| {
            app.run("point_cloud_index", json!({"cloud": cloud, "path": path.to_string_lossy()}));
        });
    }

    /// Delete Index… on a scan in the Project Browser: asked first, since its file goes for good.
    pub(crate) fn index_delete_box(&mut self, ctx: &Context) {
        let Some(cloud) = self.index_delete.clone() else { return };
        let (mut yes, mut no) = (false, false);
        let r = Modal::new(UiId::unique("point-cloud-index-delete"), t("Delete Index")).icon(crate::icons::Icon::PointCloud).width(420.0).show(ctx, |ui| {
            crate::popup::body(ui, |ui| {
                ui.add_space(6.0);
                ui.label(tf(
                    "Delete the index of {}? Its file is deleted for good; the scan keeps the points the project holds, and Rebuild Index can't bring it back.",
                    &[&cloud],
                ));
            });
            crate::popup::footer(ui, |ui| {
                ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                    no = ui.button(t("Cancel")).clicked();
                    yes = ui.button(t("Delete")).clicked();
                });
            });
        });
        if yes {
            self.index_delete = None;
            self.run("point_cloud_index", json!({"cloud": cloud, "action": "delete"}));
        } else if no || r.should_close() {
            self.index_delete = None;
        }
    }

    /// Runs `point_cloud` for the box's files: placed on the plan on screen's level, and selected. A refusal keeps the box
    /// open with the reason in it.
    fn bring_in_cloud(&mut self) {
        let Some(b) = self.cloud_box.as_ref() else { return };
        let mut p = json!({
            "path": b.paths.iter().map(|p| p.to_string_lossy().into_owned()).collect::<Vec<_>>(),
            "name": b.name.trim(),
            "units": b.units,
            "origin": b.origin,
            "index": b.index,
        });
        // The user's folder of indexes: the read ahead runs on a session of its own, which doesn't have it.
        if let Some(dir) = &self.session.index_dir {
            p["index_dir"] = json!(dir.to_string_lossy());
        }
        if b.origin == "shared" && b.acquire {
            p["acquire"] = json!(true);
        }
        if !b.spacing.trim().is_empty() {
            match number(&b.spacing) {
                Some(s) => p["spacing"] = json!(s),
                None => {
                    let e = tf("`{}` is not a number", &[b.spacing.trim()]);
                    if let Some(b) = self.cloud_box.as_mut() {
                        b.error = Some(e);
                    }
                    return;
                }
            }
        }
        if let crate::Sheet::Plan(key) | crate::Sheet::Ceiling(key) = self.sheet
            && let Some(level) = self.session.model.plan_level(key)
        {
            p["level"] = json!(level);
        }
        // An index is built on a thread of its own whatever the size: it writes every point to its file.
        if files_size(&b.paths) >= IN_BACKGROUND || p["index"] == json!(true) {
            self.read_cloud_in_background(p);
            return;
        }
        self.place_cloud(p);
    }

    /// Runs `point_cloud` with `p`: what it placed selected and the box closed, or the box keeping the reason it couldn't.
    fn place_cloud(&mut self, p: Value) {
        match self.run("point_cloud", p) {
            Some(v) => {
                self.cloud_box = None;
                self.selection = v["id"].as_u64().into_iter().collect();
            }
            // Said in the box, not on the status bar under it.
            None => {
                let e = std::mem::take(&mut self.status).text;
                if let Some(b) = self.cloud_box.as_mut() {
                    b.error = Some(e);
                }
            }
        }
    }

    /// Starts reading the box's files on a thread of their own, for `point_cloud` with `params`.
    fn read_cloud_in_background(&mut self, params: Value) {
        let file = self.cloud_box.as_ref().and_then(|b| b.paths.first()).and_then(|p| p.file_name());
        let file = file.map_or_else(String::new, |n| n.to_string_lossy().into_owned());
        let progress = Arc::new(Progress::new());
        let (send, answer) = channel();
        let (model, path, watched, asked) =
            (Arc::clone(&self.session.model), self.session.path.clone(), Arc::clone(&progress), params.clone());
        let spawned = std::thread::Builder::new().name("point cloud".into()).spawn(move || {
            // The engine runs the command under `catch_unwind`, on a session of its own that's dropped after.
            let _ = send.send(Session::read_scan_ahead(model, path, &asked, Some(watched)).map(Ahead::Scan));
        });
        match spawned {
            Ok(_) => {
                let (title, cancelled) = (tf("Reading {}", &[&file]), tf("Reading {} was cancelled.", &[&file]));
                self.cloud_reading = Some(CloudReading { params, title, cancelled, progress, answer, since: Instant::now() });
            }
            Err(e) => {
                if let Some(b) = self.cloud_box.as_mut() {
                    b.error = Some(e.to_string());
                }
            }
        }
    }

    /// Takes the read's answer when it has come: `point_cloud` places what was read, or the box says why it couldn't be.
    pub(crate) fn poll_cloud_reading(&mut self, ctx: &Context) {
        let Some(job) = &self.cloud_reading else { return };
        let answer = match job.answer.try_recv() {
            Ok(answer) => answer,
            Err(TryRecvError::Empty) => {
                ctx.request_repaint_after(Duration::from_millis(50));
                return;
            }
            Err(TryRecvError::Disconnected) => Err("the read stopped without an answer".to_string()),
        };
        let Some(CloudReading { params, cancelled, .. }) = self.cloud_reading.take() else { return };
        match answer {
            Ok(Ahead::Scan(read)) => {
                self.session.give_scan(read);
                self.place_cloud(params);
            }
            Ok(Ahead::Index(built)) => {
                self.session.give_index(built);
                if self.run("point_cloud_index", params).is_none() {
                    self.index_queue.clear();
                }
                self.next_index_job();
            }
            Err(e) => {
                self.index_queue.clear();
                let e = if e.ends_with(CANCELLED) { cancelled } else { e };
                // Said in the box it came from, or on the status bar.
                match self.cloud_box.as_mut() {
                    Some(b) => b.error = Some(e),
                    None => self.status = crate::Status { text: e, error: true, folders: Vec::new() },
                }
            }
        }
    }

    /// Rebuild Index: scan `cloud`'s index built again from its files on a thread of its own, in the box with its progress and
    /// Cancel; the project takes it as one undo step once it is built.
    pub(crate) fn rebuild_cloud_index(&mut self, cloud: String) {
        let (title, cancelled) = (tf("Rebuilding the index of {}", &[&cloud]), tf("Rebuilding the index of {} was cancelled.", &[&cloud]));
        self.index_in_background(json!({"cloud": cloud, "action": "rebuild"}), title, cancelled);
    }

    /// `point_cloud_index` with `params` (`rebuild`, `move` or `copy`) done on a thread of its own, in the box titled `title`
    /// with its progress and Cancel (`cancelled` what it says then); the project takes what it made as one undo step.
    fn index_in_background(&mut self, params: Value, title: String, cancelled: String) {
        if self.cloud_reading.is_some() {
            return;
        }
        let progress = Arc::new(Progress::new());
        let (send, answer) = channel();
        let (model, path, dir, watched, asked) = (
            Arc::clone(&self.session.model),
            self.session.path.clone(),
            self.session.index_dir.clone(),
            Arc::clone(&progress),
            params.clone(),
        );
        let spawned = std::thread::Builder::new().name("point cloud index".into()).spawn(move || {
            let _ = send.send(Session::rebuild_index_ahead(model, path, dir, &asked, Some(watched)).map(Ahead::Index));
        });
        match spawned {
            Ok(_) => self.cloud_reading = Some(CloudReading { params, title, cancelled, progress, answer, since: Instant::now() }),
            Err(e) => {
                self.index_queue.clear();
                self.status = crate::Status { text: e.to_string(), error: true, folders: Vec::new() };
            }
        }
    }

    /// After Save As (`before` the file the project had): when a scan's index is still the first project's, which both now use,
    /// the box asks whether to move it beside this project, copy it, or leave it.
    pub(crate) fn saved_as(&mut self, before: Option<PathBuf>) {
        if self.session.path.is_none() || self.session.path == before {
            return;
        }
        let elsewhere = self.session.indexes_elsewhere();
        let Some(first) = elsewhere.first() else { return };
        let folder_of = |p: &std::path::Path| p.parent().map_or_else(String::new, |d| d.to_string_lossy().into_owned());
        let (folder, to) = (folder_of(&first.path), folder_of(&first.to));
        // The project whose folder of indexes it is: `banovce_clouds` is `banovce`'s.
        let owner = first.path.parent().and_then(|d| d.file_name()).map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let owner = owner.strip_suffix("_clouds").unwrap_or(&owner).to_string();
        let bytes = elsewhere.iter().map(|e| e.bytes).sum();
        self.index_offer = Some(IndexOffer { clouds: elsewhere.into_iter().map(|e| e.cloud).collect(), bytes, folder, to, owner });
    }

    /// The box Save As opens when a scan's index stayed with the first project: Move, Copy or Leave.
    pub(crate) fn index_offer_box(&mut self, ctx: &Context) {
        let Some(offer) = &self.index_offer else { return };
        let (mut chose, mut leave) = (None, false);
        let r = Modal::new(UiId::unique("point-cloud-index-offer"), t("Point Cloud Index")).icon(crate::icons::Icon::PointCloud).width(560.0).show(ctx, |ui| {
            crate::popup::body(ui, |ui| {
                let (names, size, owner) = (offer.clouds.join(", "), size_text(offer.bytes), &offer.owner);
                ui.add_space(6.0);
                ui.label(if offer.clouds.len() == 1 {
                    tf("The point cloud index of {} ({}) is still in the folder of the project {}:", &[&names, &size, owner])
                } else {
                    tf("The point cloud indexes of {} ({}) are still in the folder of the project {}:", &[&names, &size, owner])
                });
                ui.add_space(2.0);
                ui.label(RichText::new(&offer.folder).monospace());
                ui.add_space(8.0);
                ui.label(t(
                    "This project and that one now use the same file: rebuilding or deleting the index in either project changes it for both.",
                ));
                ui.add_space(10.0);
                // Each choice, then what it does under it.
                let choice = |ui: &mut Ui, name: &str, body: &dyn Fn(&mut Ui)| {
                    ui.label(RichText::new(name).strong());
                    ui.indent(name, |ui| body(ui));
                    ui.add_space(6.0);
                };
                choice(ui, t("Move"), &|ui| {
                    ui.label(t("Moves the file into this project's folder:"));
                    ui.label(RichText::new(&offer.to).monospace());
                    ui.label(tf("The project {} won't find its index any more.", &[owner]));
                });
                choice(ui, t("Copy"), &|ui| {
                    ui.label(tf("Copies the file into the same folder, so each project has its own. It takes {} more on the disk.", &[
                        &size,
                    ]));
                });
                choice(ui, t("Keep shared"), &|ui| {
                    ui.label(t("Changes nothing: both projects go on using the same file."));
                });
            });
            crate::popup::footer(ui, |ui| {
                ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                    leave = ui.button(t("Keep shared")).clicked();
                    if ui.button(t("Copy")).clicked() {
                        chose = Some("copy");
                    }
                    if ui.button(t("Move")).clicked() {
                        chose = Some("move");
                    }
                });
            });
        });
        if let Some(action) = chose
            && let Some(offer) = self.index_offer.take()
        {
            self.index_queue = offer.clouds.into_iter().map(|cloud| json!({"cloud": cloud, "action": action})).collect();
            self.next_index_job();
        } else if leave || r.should_close() {
            self.index_offer = None;
        }
    }

    /// Starts the next index Save As's box asked to move or copy, once nothing else is read or built.
    fn next_index_job(&mut self) {
        if self.cloud_reading.is_some() || self.index_queue.is_empty() {
            return;
        }
        let params = self.index_queue.remove(0);
        let cloud = params["cloud"].as_str().unwrap_or_default().to_string();
        let (title, cancelled) = if params["action"] == "copy" {
            (tf("Copying the index of {}", &[&cloud]), tf("Copying the index of {} was cancelled.", &[&cloud]))
        } else {
            (tf("Moving the index of {}", &[&cloud]), tf("Moving the index of {} was cancelled.", &[&cloud]))
        };
        self.index_in_background(params, title, cancelled);
    }

    /// The box over the window while scan files are read: the stage, a bar for what is counted, and Cancel.
    pub(crate) fn cloud_reading_box(&mut self, ctx: &Context) {
        let Some(job) = &self.cloud_reading else { return };
        let (stage, done) = job.progress.now();
        let cancelled = job.progress.cancelled();
        let seconds = job.since.elapsed().as_secs();
        let mut cancel = false;
        Modal::new(UiId::unique("point-cloud-reading"), t("Point Cloud"))
            .icon(crate::icons::Icon::PointCloud)
            .width(520.0)
            .closable(false)
            .show(ctx, |ui| {
                crate::popup::body(ui, |ui| {
                    ui.label(RichText::new(&job.title).strong());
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
                    ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                        if ui.add_enabled(!cancelled, Button::new(t("Cancel"))).clicked() {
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

/// After Save As, the scans whose index the project it was saved from keeps, while the box asks what to do with them.
pub(crate) struct IndexOffer {
    clouds: Vec<String>,
    /// Their indexes' bytes together.
    bytes: u64,
    /// The folder the first one's is in.
    folder: String,
    /// The folder Move and Copy put it in: this project's.
    to: String,
    /// The project whose folder that is.
    owner: String,
}

/// `bytes` as people read a file's size: "20.0 GB", "350 MB".
fn size_text(bytes: u64) -> String {
    const GB: f64 = (1u64 << 30) as f64;
    const MB: f64 = (1u64 << 20) as f64;
    let b = bytes as f64;
    if b >= GB { format!("{:.1} GB", b / GB) } else { format!("{:.0} MB", (b / MB).max(1.0)) }
}

/// How big files `paths` are together, bytes.
fn files_size(paths: &[PathBuf]) -> u64 {
    paths.iter().filter_map(|f| std::fs::metadata(f).ok()).map(|m| m.len()).sum()
}

/// The colour modes a view may draw point clouds in, as Revit's Color Mode names them.
pub(crate) const SCAN_MODES: [(ScanBy, &str); 3] =
    [(ScanBy::Normal, msg!("Normal")), (ScanBy::Elevation, msg!("Elevation")), (ScanBy::Intensity, msg!("Intensity"))];

/// The name of what `c` colours point clouds by.
pub(crate) fn scan_mode_name(c: Option<ScanColour>) -> &'static str {
    let by = c.map(|c| c.by).unwrap_or_default();
    SCAN_MODES.iter().find(|(b, _)| *b == by).map_or("", |(_, n)| n)
}

/// Point clouds' Color Mode as rows of a grid: what `scan` colours them by and, by elevation, the heights the ramp runs between
/// (blank: each scan's own foot and head), typed in `units`. What it's changed to, if it changed: none for their own colours.
pub(crate) fn scan_colour_rows(
    ui: &mut Ui,
    salt: &str,
    scan: Option<ScanColour>,
    units: Units,
    enabled: bool,
) -> Option<Option<ScanColour>> {
    let mut now = scan.unwrap_or_default();
    let before = now;
    ui.add_enabled_ui(enabled, |ui| {
        let l = ui.label(t("Color Mode"));
        let c = egui::ComboBox::from_id_salt((salt, "scan-mode")).selected_text(t(scan_mode_name(Some(now)))).show_ui(ui, |ui| {
            for (by, name) in SCAN_MODES {
                ui.selectable_value(&mut now.by, by, t(name));
            }
        });
        c.response.labelled_by(l.id);
    });
    ui.end_row();
    if now.by == ScanBy::Elevation {
        for (label, value) in [(msg!("Low"), &mut now.low), (msg!("High"), &mut now.high)] {
            let l = ui.label(t(label));
            let id = ui.scope_id().with((salt, label));
            let mut text = ui.data_mut(|d| d.get_temp::<String>(id)).unwrap_or_else(|| value.map_or_else(String::new, |v| units.length(v)));
            let r = ui
                .add_enabled(enabled, TextEdit::singleline(&mut text).hint_text(t("the scan's own")).desired_width(140.0))
                .labelled_by(l.id);
            if r.changed() {
                // Blank is each scan's own; what isn't a length yet is kept as typed.
                if text.trim().is_empty() {
                    *value = None;
                } else if let Some(v) = units.parse(&text) {
                    *value = Some(v);
                }
            }
            if r.has_focus() {
                ui.data_mut(|d| d.insert_temp(id, text));
            } else {
                ui.data_mut(|d| d.remove::<String>(id));
            }
            ui.end_row();
        }
    }
    if now.by != ScanBy::Elevation {
        (now.low, now.high) = (None, None);
    }
    let after = (now != ScanColour::default()).then_some(now);
    (now != before || (scan.is_some() && after.is_none())).then_some(after).filter(|a| *a != scan)
}
