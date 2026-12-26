//! Families loaded into the project from files of the user's own: picked in the system's window (Insert Family's Load from
//! File…) or dropped on the window. One is placed next, as Insert Family places one of the library's; several are loaded
//! one after another, each asking first where the project has it otherwise ([`crate::editor::exists`]).

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::time::Duration;

use bimcraft_core::files;
use egui::{Align2, Context, FontId, Id as UiId, LayerId, Order, Stroke, StrokeKind, vec2};

use crate::lang::{t, tf};
use crate::style::pal;
use crate::{BimApp, Status, Tool};

/// Family files on their way into a project.
pub(crate) struct FamilyFiles {
    /// The project they go into: another brought forward meanwhile takes none of them.
    project: u64,
    waiting: VecDeque<PathBuf>,
    /// The one being loaded, which a question may hold.
    now: Option<PathBuf>,
    /// More than one was given: none is placed.
    several: bool,
    loaded: Vec<String>,
    failed: Vec<String>,
}

impl FamilyFiles {
    /// The family of the file in hand is in the project, as `name`.
    pub(crate) fn loaded(&mut self, name: &str) {
        self.loaded.push(name.to_string());
        self.now = None;
    }
}

impl BimApp {
    /// Whether a family dropped on the window goes into a project: one is on screen, not the start page or a family's document.
    fn takes_families(&self) -> bool {
        !self.home.shown && !self.family_doc()
    }

    /// Loads the families of `paths` into the project on screen, in the frames that follow.
    pub(crate) fn load_family_files(&mut self, paths: Vec<PathBuf>) {
        if paths.is_empty() {
            return;
        }
        if let Some(b) = &mut self.family_browser {
            b.close();
        }
        let project = self.project_seq;
        let on = self.family_files.get_or_insert_with(|| {
            Box::new(FamilyFiles { project, waiting: VecDeque::new(), now: None, several: false, loaded: Vec::new(), failed: Vec::new() })
        });
        on.waiting.extend(paths);
        on.several |= on.waiting.len() + on.loaded.len() + on.failed.len() + usize::from(on.now.is_some()) > 1;
    }

    /// The families among the files dropped, taken out of `dropped` and loaded where a project takes them; elsewhere they
    /// open in documents of their own, as from File > Open.
    pub(crate) fn drop_on_project(&mut self, dropped: &mut Vec<PathBuf>) {
        if self.takes_families() {
            let (families, others) = dropped.drain(..).partition(|p| files::is_family(p));
            *dropped = others;
            self.load_family_files(families);
        }
    }

    /// The next file loaded, once no question or dialog is open; the last one done, what came of them said.
    pub(crate) fn poll_family_files(&mut self, ctx: &Context) {
        while self.family_files.is_some() {
            if self.family_loading.is_some() || self.keys_taken(ctx) {
                ctx.request_repaint_after(Duration::from_millis(100));
                return;
            }
            let Some(mut on) = self.family_files.take() else { return };
            // Still in hand with no question open: it was refused, or the question was cancelled, which says nothing.
            if let Some(path) = on.now.take()
                && self.status.error
            {
                on.failed.push(format!("{}: {}", file_name(&path), self.status.text));
            }
            if on.project != self.project_seq {
                return;
            }
            let Some(path) = on.waiting.pop_front() else {
                self.say_loaded(&on);
                return;
            };
            self.status = Status::default();
            on.now = Some(path.clone());
            // A sketch or a roof's edges being edited would be left by another tool.
            let place = !on.several && self.sketch.is_none() && self.roof_edge_edit.is_none();
            self.family_files = Some(on);
            self.load_family(&path, place.then(String::new));
        }
    }

    fn say_loaded(&mut self, on: &FamilyFiles) {
        let mut said = Vec::new();
        // One being placed says so itself.
        let placed = !on.several && matches!(self.tool, Tool::Component | Tool::Column | Tool::Door | Tool::Window);
        if !placed && !on.loaded.is_empty() {
            said.push(tf("Loaded into the project: {}.", &[&on.loaded.join(", ")]));
        }
        said.extend(on.failed.iter().cloned());
        if !said.is_empty() {
            self.status = Status { text: said.join("\n"), error: !on.failed.is_empty(), folders: Vec::new() };
        }
    }

    /// While families are dragged over a project's window: that a drop loads them.
    pub(crate) fn family_drop_hint(&self, ctx: &Context) {
        let over = ctx.input(|i| i.raw.hovered_files.iter().any(|f| f.path.as_deref().is_some_and(files::is_family)));
        if !over || !self.takes_families() || self.over_assistant(ctx) {
            return;
        }
        let p = ctx.layer_painter(LayerId::new(Order::Tooltip, UiId::unique("family-drop")));
        let window = ctx.content_rect();
        p.rect_stroke(window.shrink(3.0), 6.0, Stroke::new(3.0, pal().accent), StrokeKind::Inside);
        let galley = p.layout_no_wrap(t("Drop to load into the project").to_string(), FontId::proportional(16.0), pal().text);
        let card = Align2::CENTER_CENTER.anchor_size(window.center(), galley.size() + vec2(36.0, 22.0));
        p.rect(card, 6.0, pal().panel, Stroke::new(1.0, pal().accent), StrokeKind::Inside);
        p.galley(card.center() - galley.size() / 2.0, galley, pal().text);
    }
}

fn file_name(path: &Path) -> String {
    path.file_name().unwrap_or(path.as_os_str()).to_string_lossy().into_owned()
}
