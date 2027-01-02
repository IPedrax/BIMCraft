//! The desktop's LuxCore windows and settings bridge: the progress dialog with Cancel and the
//! result viewer for the PNG written by a finished job.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::time::Duration;

use bimcraft_i18n::msg;
use egui::{Context, Id as UiId, RichText, TextureHandle, TextureOptions, vec2};

use crate::BimApp;
use crate::lang::t;
use crate::popup::Modal;
use crate::style::pal;

#[derive(Default)]
pub(crate) struct LuxcoreUi {
    /// Job ids already noticed, so a finished job opens its result once.
    known: BTreeSet<String>,
    viewer_shown: BTreeSet<String>,
    states: BTreeMap<String, String>,
    progress: Option<ProgressWindow>,
    viewer: Option<ViewerWindow>,
}

struct ProgressWindow {
    job: String,
    status: serde_json::Value,
}

struct ViewerWindow {
    job: String,
    path: PathBuf,
    size: [usize; 2],
    texture: Option<TextureHandle>,
    error: Option<String>,
    warnings: Vec<String>,
}

fn status_error(status: &serde_json::Value) -> String {
    let code = status["error"]["code"].as_str().unwrap_or("luxcore_failed");
    let message = status["error"]["message"].as_str().unwrap_or("LuxCore render failed");
    if matches!(code, "luxcore_missing" | "luxcore_version" | "luxcore_start_failed" | "luxcore_failed") {
        format!("{code}: {message}. Check Settings > Rendering > LuxCore for the luxcoreconsole path.")
    } else {
        format!("{code}: {message}")
    }
}

fn decode_png(bytes: &[u8]) -> Option<(egui::ColorImage, [usize; 2])> {
    if bytes.is_empty() || bytes.len() > 128 * 1024 * 1024 {
        return None;
    }
    let mut decoder = png::Decoder::new(bytes);
    decoder.set_limits(png::Limits { bytes: 128 << 20 });
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder.read_info().ok()?;
    let info = reader.info();
    let (width, height) = (info.width as usize, info.height as usize);
    if width == 0 || height == 0 || width > 16_384 || height > 16_384 {
        return None;
    }
    let mut buf = vec![0u8; reader.output_buffer_size()];
    let frame = reader.next_frame(&mut buf).ok()?;
    let data = &buf[..frame.buffer_size()];
    let pixels = width * height;
    let rgba: Vec<u8> = match (frame.color_type, frame.bit_depth) {
        (png::ColorType::Rgba, png::BitDepth::Eight) if data.len() == pixels * 4 => data.to_vec(),
        (png::ColorType::Rgb, png::BitDepth::Eight) if data.len() == pixels * 3 => {
            data.as_chunks::<3>().0.iter().flat_map(|p| [p[0], p[1], p[2], 255]).collect()
        }
        (png::ColorType::GrayscaleAlpha, png::BitDepth::Eight) if data.len() == pixels * 2 => {
            data.as_chunks::<2>().0.iter().flat_map(|p| [p[0], p[0], p[0], p[1]]).collect()
        }
        (png::ColorType::Grayscale, png::BitDepth::Eight) if data.len() == pixels => data.iter().flat_map(|g| [*g, *g, *g, 255]).collect(),
        _ => return None,
    };
    Some((egui::ColorImage::from_rgba_unmultiplied([width, height], &rgba), [width, height]))
}

impl BimApp {
    /// Apply the window's LuxCore settings to the session; changing the console path forgets the cached probe.
    pub(crate) fn sync_luxcore_settings(&mut self) {
        let path = self.luxcore_path.trim();
        let console = if path.is_empty() { None } else { Some(PathBuf::from(path)) };
        let changed = self.session.luxcore_console != console;
        self.session.luxcore_console = console;
        self.session.luxcore_keep_temp = self.luxcore_keep_temp;
        self.session.luxcore_threads = self.luxcore_threads.min(1024);
        self.session.luxcore_max_triangles = self.luxcore_max_triangles.max(1);
        self.session.luxcore_sun_latitude = self.luxcore_sun_latitude.clamp(-90.0, 90.0);
        self.session.luxcore_sun_longitude = self.luxcore_sun_longitude.clamp(-180.0, 180.0);
        if changed {
            bimcraft_core::luxcore::invalidate_probe(&self.session);
        }
    }

    /// Notice new LuxCore jobs and move a job's status into its native progress or result window.
    pub(crate) fn poll_luxcore_render(&mut self, ctx: &Context) {
        let jobs = bimcraft_core::luxcore::ui_jobs(&self.session);
        let mut active = false;
        let mut open_viewer: Option<(String, PathBuf, Vec<String>)> = None;
        let mut open_progress: Option<ProgressWindow> = None;
        let mut close_progress = false;
        let mut status_text: Option<(String, bool)> = None;
        for job in jobs {
            let state = job.state.as_str();
            let is_active = state == "queued" || state == "running";
            active |= is_active;
            let is_new = self.luxcore_ui.known.insert(job.job.clone());
            let changed = self.luxcore_ui.states.insert(job.job.clone(), job.state.clone()).as_deref() != Some(state);
            let output = job.status["output"]["path"].as_str().unwrap_or_default().to_string();
            if is_new && is_active {
                open_progress = Some(ProgressWindow { job: job.job.clone(), status: job.status.clone() });
            }
            if changed {
                match state {
                    "done" => status_text = Some((format!("{}: {output}", t("LuxCore render finished")), false)),
                    "cancelled" => status_text = Some((t("LuxCore render cancelled").to_string(), false)),
                    "failed" => status_text = Some((status_error(&job.status), true)),
                    _ => {}
                }
            }
            if let Some(progress) = self.luxcore_ui.progress.as_mut()
                && progress.job == job.job
            {
                progress.status = job.status.clone();
                if state == "done" || state == "cancelled" {
                    close_progress = true;
                }
            }
            if state == "done" && job.open && self.luxcore_ui.viewer_shown.insert(job.job.clone()) {
                let warnings: Vec<String> = job.status["warnings"]
                    .as_array()
                    .map(|a| a.iter().filter_map(|v| v.as_str().map(str::to_string)).collect())
                    .unwrap_or_default();
                open_viewer = Some((job.job.clone(), PathBuf::from(output), warnings));
            }
        }
        if close_progress {
            self.luxcore_ui.progress = None;
        }
        if let Some(progress) = open_progress {
            self.luxcore_ui.progress = Some(progress);
        }
        if let Some((text, error)) = status_text {
            self.status = crate::Status { text, error, folders: Vec::new() };
        }
        if let Some((job, path, warnings)) = open_viewer {
            self.open_luxcore_viewer(ctx, &job, path, warnings);
        }
        if active || self.luxcore_ui.progress.is_some() {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
    }

    fn open_luxcore_viewer(&mut self, ctx: &Context, job: &str, path: PathBuf, warnings: Vec<String>) {
        let mut texture = None;
        let mut size = [0usize, 0];
        let mut error = None;
        match std::fs::read(&path) {
            Ok(bytes) => match decode_png(&bytes) {
                Some((image, pixels)) => {
                    size = pixels;
                    texture = Some(ctx.load_texture(format!("luxcore-result-{job}"), image, TextureOptions::LINEAR));
                }
                None => error = Some(format!("The render result couldn't be decoded: {}", path.display())),
            },
            Err(e) => error = Some(format!("The render result couldn't be read: {}: {e}", path.display())),
        }
        self.luxcore_ui.viewer = Some(ViewerWindow { job: job.to_string(), path, size, texture, error, warnings });
    }
}

impl BimApp {
    /// Draw the LuxCore progress and result dialogs, if open.
    pub(crate) fn luxcore_windows(&mut self, ctx: &Context) {
        self.luxcore_progress_window(ctx);
        self.luxcore_result_window(ctx);
    }

    fn luxcore_progress_window(&mut self, ctx: &Context) {
        let Some(progress) = self.luxcore_ui.progress.take() else { return };
        let status = &progress.status;
        let state = status["state"].as_str().unwrap_or("running");
        let phase = status["phase"].as_str().unwrap_or("rendering");
        let fraction = status["progress"].as_f64().unwrap_or(0.0).clamp(0.0, 1.0) as f32;
        let done = status["samples_done"].as_u64();
        let total = status["samples_total"].as_u64();
        let elapsed_ms = status["elapsed_ms"].as_u64().unwrap_or(0);
        let warnings: Vec<String> =
            status["warnings"].as_array().map(|a| a.iter().filter_map(|v| v.as_str().map(str::to_string)).collect()).unwrap_or_default();
        let error = status["error"].as_object().map(|_| status_error(status));
        let output = status["output"]["path"].as_str().unwrap_or_default().to_string();
        let active = state == "queued" || state == "running";
        let mut cancel = false;
        let mut close = false;
        let mut open_settings = false;
        let title = format!("{} — {}", t("LuxCore Render"), progress.job);
        let r = Modal::new(UiId::unique("luxcore-progress"), title).width(560.0).show(ctx, |ui| {
            crate::popup::body(ui, |ui| {
                ui.add_space(6.0);
                ui.label(RichText::new(format!("{}: {} · {}", t("State"), t(state_label(state)), t(phase_label(phase)))).strong());
                ui.add_space(4.0);
                let bar = egui::ProgressBar::new(fraction).desired_width(ui.available_width()).fill(pal().accent).show_percentage();
                let _ = bar;
                if let (Some(done), Some(total)) = (done, total)
                    && total > 0
                {
                    ui.label(format!("{}: {done} / {total}", t("Samples")));
                }
                ui.label(format!("{}: {:.1} s", t("Elapsed"), elapsed_ms as f64 / 1000.0));
                if !output.is_empty() {
                    ui.add(egui::Label::new(format!("{}: {output}", t("Output"))).selectable(true));
                }
                for warning in &warnings {
                    ui.add_space(3.0);
                    ui.add(egui::Label::new(RichText::new(warning).small().color(pal().muted)).selectable(true));
                }
                if let Some(error) = &error {
                    ui.add_space(6.0);
                    ui.add(egui::Label::new(RichText::new(error).color(pal().error)).selectable(true));
                }
                if active {
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new(t("The render runs in the background; closing this window leaves it running."))
                            .small()
                            .color(pal().muted),
                    );
                }
            });
            crate::popup::footer(ui, |ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                    close = ui.button(t("Close")).clicked();
                    if active {
                        cancel = ui.button(t("Cancel")).clicked();
                    }
                    if error.is_some() {
                        open_settings = ui.button(t("Open LuxCore Settings")).clicked();
                    }
                });
            });
        });
        let dismissed = close || r.should_close();
        if cancel {
            match bimcraft_core::luxcore::ui_cancel(&self.session, &progress.job) {
                Ok(_) => {
                    self.status =
                        crate::Status { text: t("Cancelling the LuxCore render…").to_string(), error: false, folders: Vec::new() };
                }
                Err(e) => {
                    self.status = crate::Status { text: e, error: true, folders: Vec::new() };
                }
            }
            self.luxcore_ui.progress = Some(progress);
            return;
        }
        if open_settings {
            self.settings_page = Some(crate::settings::Page::Rendering);
            return;
        }
        if !dismissed {
            self.luxcore_ui.progress = Some(progress);
        }
    }

    fn luxcore_result_window(&mut self, ctx: &Context) {
        let Some(viewer) = self.luxcore_ui.viewer.take() else { return };
        let mut close = false;
        let mut open_folder = false;
        let title = format!("{} — {}", t("LuxCore Render"), viewer.job);
        let r = Modal::new(UiId::unique("luxcore-result"), title).width(940.0).show(ctx, |ui| {
            crate::popup::body(ui, |ui| {
                ui.add_space(6.0);
                ui.add(egui::Label::new(viewer.path.display().to_string()).selectable(true));
                if let Some(error) = &viewer.error {
                    ui.add_space(6.0);
                    ui.label(RichText::new(error).color(pal().error));
                }
                if let Some(texture) = &viewer.texture {
                    let [w, h] = viewer.size;
                    let max_w = ui.available_width().max(64.0);
                    let max_h = (ui.available_height() - 16.0).max(160.0);
                    let scale = (max_w / w.max(1) as f32).min(max_h / h.max(1) as f32);
                    let size = vec2(w as f32 * scale, h as f32 * scale);
                    ui.add_space(6.0);
                    ui.add(egui::Image::new((texture.id(), size)));
                }
                for warning in &viewer.warnings {
                    ui.add_space(3.0);
                    ui.add(egui::Label::new(RichText::new(warning).small().color(pal().muted)).selectable(true));
                }
            });
            crate::popup::footer(ui, |ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                    close = ui.button(t("Close")).clicked();
                    open_folder = ui.button(t("Open Folder")).clicked();
                });
            });
        });
        if open_folder
            && let Some(dir) = viewer.path.parent()
            && let Err(e) = crate::platform::open_folder(dir)
        {
            self.status = crate::Status { text: e, error: true, folders: Vec::new() };
        }
        if !(close || r.should_close()) {
            self.luxcore_ui.viewer = Some(viewer);
        } else if open_folder {
            ctx.request_repaint();
        }
    }
}

fn state_label(state: &str) -> &'static str {
    match state {
        "queued" => msg!("Queued"),
        "running" => msg!("Rendering"),
        "done" => msg!("Done"),
        "failed" => msg!("Failed"),
        "cancelled" => msg!("Cancelled"),
        _ => msg!("Running"),
    }
}

fn phase_label(phase: &str) -> &'static str {
    match phase {
        "preparing" => msg!("Preparing"),
        "rendering" => msg!("Rendering"),
        "denoising" => msg!("Denoising"),
        "writing" => msg!("Writing"),
        "done" => msg!("Done"),
        "failed" => msg!("Failed"),
        "cancelled" => msg!("Cancelled"),
        _ => msg!("Rendering"),
    }
}
