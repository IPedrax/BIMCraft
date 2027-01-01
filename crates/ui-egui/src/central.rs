//! A central folder has one writer per attached project. The ordinary Session is a read-only
//! view of that writer, with no project file of its own. Only Save publishes edits.
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError, channel};

use bimcraft_core::bridge::{self, Access, Request};
use bimcraft_core::central::{BorrowingReplica, Rejected};
use bimcraft_core::engine::{Session, find};
use bimcraft_core::model::{Guid, Model};
use egui::{Context, RichText, TextEdit, Ui};
use serde_json::{Value, json};

use crate::cowork::Dialog;
use crate::lang::{t, tf};
use crate::style::pal;
use crate::{BimApp, Sheet, Status, Tool};

/// Read-only bridge access ordinarily permits exports. A remote request cannot
/// select a file on this share or run a script outside the central writer.
pub(crate) fn inspect(session: &mut Session, request: &Request) -> Result<Value, String> {
    let allowed = match request {
        Request::Catalog | Request::Hello => true,
        Request::Execute { command, params, .. } => {
            find(command).is_some_and(|c| bimcraft_core::engine::touches_files(c, params).is_none())
        }
        _ => false,
    };
    if !allowed {
        return Err("Use the desktop for files, scripts and project actions in a central model".into());
    }
    bridge::run(session, request, Access::Read)
}

pub(crate) struct Project {
    copy: BorrowingReplica,
    folder: PathBuf,
    author: String,
    /// The revision this working copy draws on. Never written to the shared project.
    pub(crate) active_revision: Option<Guid>,
    /// Label and number of pending lines for each desktop undo step.
    steps: Vec<(String, usize)>,
}

impl Project {
    pub(crate) fn title(&self) -> String {
        tf("Central · v{}", &[&self.copy.replica().version().to_string()])
    }

    pub(crate) fn history(&self, redo: bool) -> Vec<String> {
        if redo {
            return Vec::new();
        }
        self.steps.iter().rev().map(|(name, _)| name.clone()).collect()
    }

    pub(crate) fn version(&self) -> u64 {
        self.copy.replica().version()
    }

    pub(crate) fn review_folder(&self) -> PathBuf {
        self.folder.clone()
    }

    pub(crate) fn uncertain(&self) -> bool {
        self.copy.folder().pending_submission().is_some()
    }

    pub(crate) fn pending(&self) -> bool {
        !self.copy.replica().replies().is_empty()
    }

    /// An unset choice can start the first row. A stale choice needs the writer's decision.
    pub(crate) fn stale_revision(&self, m: &Model) -> bool {
        self.active_revision.is_some_and(|g| m.revision(g).is_none_or(|(_, r)| r.issued || !m.is_current(r)))
    }

    fn display(&mut self, session: &mut Session) {
        session.adopt_shared(self.copy.shared_model());
        if self.active_revision.is_none() {
            self.active_revision = session.model.open_revision();
        }
        session.make_in(self.copy.replica().made_in());
        session.clipboard = self.copy.clipboard();
        if self.pending() {
            session.mark_unsaved();
        } else {
            session.mark_saved();
            self.steps.clear();
        }
    }

    fn edit<T>(
        &mut self,
        session: &mut Session,
        label: &str,
        run: impl FnOnce(&mut BorrowingReplica) -> Result<T, String>,
    ) -> Result<T, String> {
        self.copy.set_edit_context(session.made_in())?;
        let before = self.copy.replica().replies().len();
        let reply = run(&mut self.copy)?;
        let lines = self.copy.replica().replies().len() - before;
        if lines > 0 {
            self.steps.push((label.to_string(), lines));
        }
        self.display(session);
        Ok(reply)
    }

    pub(crate) fn exec(&mut self, session: &mut Session, id: &str, params: &Value) -> Result<Value, String> {
        let id = find(id).map_or(id, |cmd| cmd.id);
        match id {
            "undo" => {
                let count = params.get("count").map_or(Some(1), |v| v.as_u64().and_then(|n| usize::try_from(n).ok()));
                let Some(count) = count.filter(|n| (1..=self.steps.len()).contains(n)) else {
                    return Err(t("Only unpublished changes can be undone in a central model.").to_string());
                };
                let keep = self.steps.len() - count;
                let label = self.steps[keep].0.clone();
                let lines = self.steps[keep..].iter().map(|(_, n)| *n).sum();
                self.copy.undo_lines(lines)?;
                self.steps.truncate(keep);
                self.display(session);
                Ok(json!({"undone":label,"count":count}))
            }
            "redo" => Err(t("Redo is unavailable in a central model.").to_string()),
            // Local exports use the read-only view. A project Save goes through save_central.
            "render" | "save" => {
                let path = params["path"].as_str().map(std::path::Path::new).ok_or_else(|| t("Choose an export file.").to_string())?;
                let ext = path.extension().and_then(|e| e.to_str()).unwrap_or_default().to_ascii_lowercase();
                let valid = match id {
                    "render" => matches!(ext.as_str(), "png" | "svg"),
                    _ => matches!(ext.as_str(), "ifc" | "glb" | "pdf"),
                };
                let folder = self.folder.canonicalize().map_err(|e| e.to_string())?;
                let target = match path.canonicalize() {
                    Ok(target) => target,
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound && !path.is_symlink() => {
                        path.parent().unwrap_or(path).canonicalize().map_err(|e| e.to_string())?
                    }
                    Err(e) => return Err(e.to_string()),
                };
                if !valid || target.starts_with(folder) {
                    return Err(t("Choose an export file outside the central folder.").to_string());
                }
                session.execute(id, params)
            }
            _ => self.edit(session, id, |copy| copy.run(id, params)),
        }
    }

    pub(crate) fn batch(&mut self, session: &mut Session, label: &str, commands: &[(&str, Value)]) -> Result<Vec<Value>, String> {
        self.edit(session, label, |copy| copy.batch(commands))
    }

    pub(crate) fn preview(&mut self, session: &Session, text: &str) -> Result<Value, String> {
        self.copy.set_edit_context(session.made_in())?;
        self.copy.script_dry_run(text)
    }

    pub(crate) fn script(&mut self, session: &mut Session, text: &str) -> Result<Vec<Value>, String> {
        self.edit(session, t("Script"), |copy| copy.script(text))
    }

    fn publish(&mut self, reviewed: &mut Option<Guid>) -> Result<(), String> {
        if !self.pending() {
            // The previous submission may have succeeded but its release may need a retry.
            if self.copy.needs_release() {
                self.copy.release(&[])?;
            }
            return self.copy.reload();
        }
        // The authority assigns the final GUID of a revision created in this batch.
        let revision = |v: &Value| {
            v["cloud"]["revision"].as_str().or_else(|| v["revision_guid"].as_str()).or_else(|| v["guid"].as_str()).and_then(Guid::parse)
        };
        let local = [self.active_revision, *reviewed]
            .map(|row| row.and_then(|g| self.copy.replica().replies().iter().position(|v| revision(v) == Some(g))));
        let synced = self.copy.sync()?.map_err(|why| match why {
            Rejected::Held { error } | Rejected::Invalid { error, .. } => error,
            Rejected::Refused { command, why } => tf("{} was refused. {}", &[&command, &why]),
            Rejected::Conflict { with, .. } => {
                let authors = with.into_iter().map(|(_, name)| name).collect::<Vec<_>>().join(", ");
                tf("Your changes overlap edits by {}. Your work is still in this window.", &[&authors])
            }
            Rejected::Base { .. } | Rejected::Stale { .. } => {
                t("The central version has changed. Your work is still in this window.").to_string()
            }
        })?;
        for (row, line) in [&mut self.active_revision, reviewed].into_iter().zip(local) {
            if let Some(reply) = line.and_then(|i| synced.accepted.results.get(i)) {
                *row = revision(reply);
            }
        }
        synced.release.map(|_| ()).map_err(|why| tf("Changes published. Save again to release the borrowed elements. {}", &[&why]))
    }
}

/// Keep the source identity until the share has answered. Never install a delayed
/// result over another document, even if it happens to have the same model UID.
pub(crate) struct Opening {
    result: Receiver<Result<BorrowingReplica, String>>,
    project_seq: u64,
    source: Arc<Model>,
    path: Option<PathBuf>,
    folder: PathBuf,
    author: String,
    create: bool,
}

impl BimApp {
    pub(crate) fn any_central(&self) -> bool {
        self.central.is_some() || self.projects.iter().any(|p| p.central.is_some())
    }

    /// Called only after all save prompts. Visit each writer, including clean copies holding grants.
    pub(crate) fn leave_all_central(&mut self) -> bool {
        loop {
            if !self.leave_central() {
                return false;
            }
            let Some(uid) = self.projects.iter().find(|p| p.central.is_some()).map(|p| p.uid) else {
                return true;
            };
            self.switch_project_uid(uid);
        }
    }

    fn check_central(&self, create: bool) -> Result<(), String> {
        if self.central.is_some() || self.cowork.is_some() || self.session.read_only.is_some() {
            return Err(t("Start from an editable project outside a shared session.").to_string());
        }
        if self.importing() || self.opening_busy() || self.installing() || self.pending.is_some() {
            return Err(t("Finish the current operation before opening a central model.").to_string());
        }
        if !self.families.is_empty() || self.editing_group().is_some() || self.sketch.is_some() || self.roof_edge_edit.is_some() {
            return Err(t("Close family documents and finish editing before opening a central model.").to_string());
        }
        if !create && self.dirty() {
            return Err(t("Save this project before opening a central model.").to_string());
        }
        Ok(())
    }

    pub(crate) fn start_central(&self, d: &mut Dialog, ctx: &Context, create: bool) -> Result<(), String> {
        self.check_central(create)?;
        let author = self.cowork_prefs.name.trim().to_string();
        let folder = PathBuf::from(d.folder.trim());
        if author.is_empty() || !folder.is_absolute() {
            return Err(t("Enter your name and the full path to a shared folder.").to_string());
        }
        let source = Arc::clone(&self.session.model);
        let (tx, result) = channel();
        let job = Opening {
            result,
            project_seq: self.project_seq,
            source: Arc::clone(&source),
            path: self.session.path.clone(),
            folder: folder.clone(),
            author: author.clone(),
            create,
        };
        let wake = ctx.clone();
        let occupied = t("Choose a new or empty folder to create a central model.").to_string();
        std::thread::Builder::new()
            .name("central-open".into())
            .spawn(move || {
                let open = || {
                    if !create {
                        return BorrowingReplica::open_at(&folder, &author);
                    }
                    if folder.try_exists().map_err(|e| e.to_string())?
                        && std::fs::read_dir(&folder).map_err(|e| e.to_string())?.next().is_some()
                    {
                        return Err(occupied);
                    }
                    BorrowingReplica::create_at(&folder, &author, (*source).clone())
                };
                let _ = tx.send(open());
                wake.request_repaint();
            })
            .map_err(|e| e.to_string())?;
        d.opening = Some(job);
        Ok(())
    }

    pub(crate) fn poll_central(&mut self, d: &mut Dialog) -> bool {
        let Some(job) = &d.opening else { return false };
        let result = match job.result.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Empty) => return false,
            Err(TryRecvError::Disconnected) => Err(t("The central folder could not be opened.").to_string()),
        };
        let result = result.and_then(|copy| {
            if job.project_seq != self.project_seq || !Arc::ptr_eq(&job.source, &self.session.model) || job.path != self.session.path {
                return Err(t("The project changed while the folder was opening. Your current project is still open.").to_string());
            }
            self.check_central(job.create)?;
            Ok(copy)
        });
        match result {
            Ok(copy) => {
                self.install_central(job.folder.clone(), job.author.clone(), copy);
                true
            }
            Err(error) => {
                d.opening = None;
                d.error = Some(error);
                false
            }
        }
    }

    pub(crate) fn install_central(&mut self, folder: PathBuf, author: String, copy: BorrowingReplica) {
        self.retire_autosave();
        self.session.reset_shared(copy.shared_model(), None);
        self.session.clipboard = copy.clipboard();
        self.session.read_only = Some("Use the desktop to edit this central model");
        self.reopened();
        self.reconcile_tabs();
        self.central =
            Some(Box::new(Project { active_revision: copy.replica().model().open_revision(), copy, folder, author, steps: Vec::new() }));
        // Crash recovery stays local, as for an untitled standalone project.
        self.autosave_document();
        self.status =
            Status { text: t("Central model opened. Save publishes your changes.").to_string(), error: false, folders: Vec::new() };
    }

    pub(crate) fn central_file_warning(&mut self) {
        self.status = Status {
            text: t("Use Leave Central in Co-Work before replacing this project or saving a separate file.").to_string(),
            error: true,
            folders: Vec::new(),
        };
    }

    pub(crate) fn save_central(&mut self) -> bool {
        self.save_central_tracking(&mut None)
    }

    /// Keep a revision selected across the authority's replay, even when it is
    /// neither the active drawing revision nor the last row in the register.
    pub(crate) fn save_central_tracking(&mut self, reviewed: &mut Option<Guid>) -> bool {
        if self.sketch.is_some() || self.roof_edge_edit.is_some() {
            self.status = Status {
                text: t("Finish or cancel the current edit before saving the central model.").to_string(),
                error: true,
                folders: Vec::new(),
            };
            return false;
        }
        let Some(project) = &mut self.central else { return false };
        let before = Arc::clone(&self.session.model);
        let result = project.publish(reviewed);
        project.display(&mut self.session);
        let saved = !project.pending();
        self.active_option = self.session.option.clone();
        if saved && !Arc::ptr_eq(&before, &self.session.model) {
            self.central_head_changed(&before);
            self.autosave_saved();
        }
        match result {
            Ok(()) => {
                self.status = Status { text: t("Central model saved.").to_string(), error: false, folders: Vec::new() };
                true
            }
            Err(text) => {
                self.status = Status { text, error: true, folders: Vec::new() };
                self.status_stays();
                false
            }
        }
    }

    /// A replay can assign a provisional ID to a different element. Forget
    /// transient picks and drop affected views rather than following the wrong one.
    fn central_head_changed(&mut self, before: &Model) {
        self.selection.clear();
        self.canvas.guides_reset();
        self.tool = Tool::Modify;
        self.leave_view();
        let after = &self.session.model;
        let same = |sheet: &Sheet| match *sheet {
            Sheet::Plan(id) | Sheet::Ceiling(id) | Sheet::Table(id) | Sheet::Section(id) | Sheet::Drafting(id) | Sheet::Paper(id) => {
                before.elements.guid(id) == after.elements.guid(id)
            }
            Sheet::View3D | Sheet::Schedule(_) | Sheet::Family(..) => true,
        };
        self.views.retain(same);
        self.floating.retain(|view| same(&view.sheet));
        if !same(&self.sheet) {
            self.sheet = self.views.last().copied().unwrap_or_else(|| Sheet::Plan(after.levels().first().map_or(0, |(id, _)| *id)));
        }
        self.tidy();
    }

    /// The caller has either saved, explicitly chosen Don't Save, or has no edits.
    /// Keep the writer if a submission or release still needs to be resolved.
    pub(crate) fn leave_central(&mut self) -> bool {
        let Some(project) = &mut self.central else { return true };
        let before = Arc::clone(&self.session.model);
        let discarded = project.pending();
        let result = if discarded {
            project.copy.discard().map(|_| ())
        } else if project.copy.needs_release() {
            project.copy.release(&[]).map(|_| ())
        } else {
            Ok(())
        };
        project.display(&mut self.session);
        let clean = !project.pending();
        self.active_option = self.session.option.clone();
        if discarded && clean {
            self.central_head_changed(&before);
            self.autosave_saved();
        }
        if let Err(text) = result {
            self.status = Status { text, error: true, folders: Vec::new() };
            return false;
        }
        self.central = None;
        self.session.read_only = None;
        self.status =
            Status { text: t("You left the central model. Save to keep a separate file.").to_string(), error: false, folders: Vec::new() };
        true
    }

    pub(crate) fn central_body(&mut self, ui: &mut Ui, d: &mut Dialog) {
        if let Some(project) = &self.central {
            ui.heading(t("Central model"));
            ui.add_space(6.0);
            let label_width = ui.available_width() * 0.32;
            for (key, value) in [
                (t("Project"), self.session.model.name.clone()),
                (t("Folder"), project.folder.display().to_string()),
                (t("Your name"), project.author.clone()),
                (t("Base version"), project.copy.replica().version().to_string()),
                (t("Unpublished steps"), project.steps.len().to_string()),
            ] {
                ui.horizontal(|ui| {
                    ui.add_sized(
                        [label_width, 21.0],
                        egui::Label::new(RichText::new(key).color(pal().muted)).halign(egui::Align::Min).truncate(),
                    )
                    .on_hover_text(key);
                    ui.add(egui::Label::new(&value).truncate()).on_hover_text(value);
                });
            }
            ui.add_space(10.0);
            ui.label(t("Save publishes your changes and releases borrowed elements. Leave Central keeps a separate copy in this window."));
            return;
        }
        if d.opening.is_some() {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(t("Opening central folder…"));
            });
            return;
        }
        ui.label(t("Open a shared folder or create one from this project. Save publishes your edits to everyone using the folder."));
        ui.add_space(8.0);
        ui.label(t("Your name"));
        ui.add(TextEdit::singleline(&mut self.cowork_prefs.name).char_limit(bimcraft_cowork::MAX_NAME).desired_width(f32::INFINITY));
        ui.add_space(4.0);
        ui.label(t("Central folder"));
        ui.horizontal(|ui| {
            let browse = t("Browse…");
            let font = egui::TextStyle::Button.resolve(ui.style());
            let text = ui.painter().layout_no_wrap(browse.to_string(), font, pal().text);
            let width =
                (ui.available_width() - text.size().x - 2.0 * ui.spacing().button_padding.x - ui.spacing().item_spacing.x).max(80.0);
            ui.add_sized([width, 23.0], TextEdit::singleline(&mut d.folder));
            if ui.button(browse).clicked() {
                self.ask_folder(ui.ctx(), rfd::AsyncFileDialog::new().set_title(t("Central folder")), |app, path| {
                    if let Some(d) = app.cowork_dialog.as_mut().filter(|d| d.central) {
                        if let Some(path) = path.to_str() {
                            d.folder = path.to_string();
                            d.error = None;
                        } else {
                            d.error = Some(t("This folder name cannot be displayed. Choose a different folder.").to_string());
                        }
                    }
                });
            }
        });
        ui.add_space(8.0);
        ui.label(RichText::new(t("Create Central copies this project into a new or empty folder.")).color(pal().muted));
    }

    pub(crate) fn central_actions(&mut self, ui: &mut Ui, d: &mut Dialog) -> bool {
        let primary = |ui: &mut Ui, label: &str| {
            let ink = crate::style::ink_on(pal().accent_ink);
            ui.add(egui::Button::new(RichText::new(label).color(ink)).fill(pal().accent_ink)).clicked()
        };
        if d.opening.is_some() {
            return false;
        }
        if self.central.is_some() {
            if primary(ui, t("Save")) {
                d.error = (!self.save_central()).then(|| self.status.text.clone());
            }
            return ui.button(t("Leave Central")).clicked();
        }
        if primary(ui, t("Open Central")) {
            d.error = self.start_central(d, ui.ctx(), false).err();
        }
        if ui.button(t("Create Central")).clicked() {
            d.error = self.start_central(d, ui.ctx(), true).err();
        }
        false
    }
}
