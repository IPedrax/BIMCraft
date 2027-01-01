//! A review belongs to one working copy and one exact state. The background reader
//! never replaces the live document. Save is still the only way to publish changes.
use std::collections::BTreeSet;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError, channel};

use bimcraft_core::central::folder::{Folder, IssueRecord};
use bimcraft_core::model::{Guid, Model};
use bimcraft_core::revisions::compare::{self, Change, ChangeKind};
use bimcraft_i18n::msg;
use egui::{Align, ComboBox, Context, Id as UiId, Layout, RichText, ScrollArea, Ui};
use serde_json::{Value, json};

use super::{Dialog, named, preview::Preview};
use crate::BimApp;
use crate::central::Project;
use crate::lang::{category, t, tf};
use crate::popup::{self, Modal};
use crate::style::pal;

pub(super) fn active_picker(ui: &mut Ui, m: &Model, project: &mut Project) {
    let numbers = m.revision_numbers();
    let label = ui.label(t(msg!("Active revision")));
    let active = project.active_revision;
    let valid = active.and_then(|g| m.revision(g)).filter(|(_, r)| !r.issued && m.is_current(r));
    let caption = valid.map(|(i, _)| named(m, &numbers, i)).unwrap_or_else(|| {
        if active.is_some() {
            t(msg!("Choose an open revision")).to_string()
        } else {
            m.open_revision().and_then(|g| m.revision(g)).map_or_else(|| t("New revision").to_string(), |(i, _)| named(m, &numbers, i))
        }
    });
    let combo = ComboBox::from_id_salt("central-active-revision").width(200.).truncate().selected_text(caption).show_ui(ui, |ui| {
        for (i, r) in m.current_revisions().filter(|(_, r)| !r.issued) {
            if ui.selectable_label(Some(r.guid) == active, named(m, &numbers, i)).clicked() {
                project.active_revision = Some(r.guid);
            }
        }
        if m.open_revision().is_none() {
            ui.label(t(msg!("Create an open revision in Revisions.")));
        }
    });
    combo.response.labelled_by(label.id).on_hover_text(t(msg!("New clouds in this working copy use this revision.")));
}

impl BimApp {
    pub(crate) fn revision_region_options(&mut self, ui: &mut Ui) {
        let Some(p) = &mut self.central else { return };
        active_picker(ui, &self.session.model, p);
        if ui.button(t("Revisions…")).clicked() {
            self.open_revisions();
        }
    }
}

#[derive(Clone, Copy, Default)]
struct Range {
    from: Option<u64>,
    to: Option<u64>,
}

struct Comparison {
    history: Vec<IssueRecord>,
    from: u64,
    to: Option<u64>,
    before: Arc<Model>,
    after: Arc<Model>,
    changes: Vec<Change>,
    preview: Preview,
    selected: BTreeSet<usize>,
    marked: BTreeSet<usize>,
    focus: Option<usize>,
    combine: bool,
    counts: [usize; 3],
}

struct Loaded {
    history: Vec<IssueRecord>,
    from: u64,
    to: Option<u64>,
    before: Arc<Model>,
    after: Arc<Model>,
    changes: Vec<Change>,
}

impl Loaded {
    fn read(folder: &Folder, version: u64, work: Arc<Model>, row: Option<Guid>, range: Option<Range>) -> Result<Self, String> {
        if folder.central().head().uid != work.uid {
            return Err("The central folder now contains a different project.".into());
        }
        let history = folder.issue_history(version)?;
        let to = match range {
            Some(r) => r.to,
            None => row
                .filter(|g| work.revision(*g).is_some_and(|(_, r)| r.issued))
                .and_then(|g| history.iter().rev().find(|r| r.revision == g).map(|r| r.version)),
        };
        let latest =
            || history.iter().rev().find(|r| r.system == work.revision_system && to.is_none_or(|v| r.version < v)).map_or(0, |r| r.version);
        let from = range.and_then(|r| r.from).filter(|v| to.is_none_or(|end| *v < end)).unwrap_or_else(latest);
        let before = folder.model_at_version(from)?;
        let after = match to {
            Some(v) => folder.model_at_version(v)?,
            None => work,
        };
        let mut changes = compare::changes(&before, &after);
        changes.sort_by_key(|c| (index(c.kind), c.id));
        Ok(Self { history, from, to, before, after, changes })
    }
}

enum Action {
    Back,
    Reload(Range),
    Save,
    Generate,
    Issue,
}

pub(super) struct Review {
    row: Option<Guid>,
    version: u64,
    project: u64,
    source: Arc<Model>,
    loading: Option<Receiver<Result<Loaded, String>>>,
    comparison: Option<Comparison>,
    error: Option<String>,
    approve: bool,
}

impl Review {
    pub(super) fn start(app: &BimApp, ctx: &Context, row: Option<Guid>) -> Option<Self> {
        Self::with_range(app, ctx, row, None)
    }

    fn with_range(app: &BimApp, ctx: &Context, row: Option<Guid>, range: Option<Range>) -> Option<Self> {
        let project = app.central.as_ref()?;
        let mut review = Self {
            row,
            version: project.version(),
            project: app.project_seq,
            source: Arc::clone(&app.session.model),
            loading: None,
            comparison: None,
            error: None,
            approve: false,
        };
        review.load(ctx, project, range);
        Some(review)
    }

    fn load(&mut self, ctx: &Context, project: &Project, range: Option<Range>) {
        let (tx, rx) = channel();
        let folder = project.review_folder();
        let (version, row, work) = (self.version, self.row, Arc::clone(&self.source));
        let wake = ctx.clone();
        self.approve = false;
        self.comparison = None;
        self.error = None;
        self.loading = Some(rx);
        let worker = std::thread::Builder::new().name("revision-review".into()).spawn(move || {
            let result = Folder::open_at(&folder).and_then(|f| Loaded::read(&f, version, work, row, range));
            let _ = tx.send(result);
            wake.request_repaint();
        });
        if let Err(e) = worker {
            self.error = Some(e.to_string());
            self.loading = None;
        }
    }

    fn poll(&mut self) {
        let Some(rx) = &self.loading else { return };
        let loaded = match rx.try_recv() {
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => Err(t(msg!("The revision comparison stopped.")).to_string()),
            Ok(r) => r,
        };
        self.loading = None;
        match loaded {
            Err(why) => self.error = Some(why),
            Ok(Loaded { history, from, to, before, after, changes }) => {
                let mut counts = [0; 3];
                for c in &changes {
                    counts[index(c.kind)] += 1;
                }
                let mut marked = BTreeSet::new();
                if let Some(g) = self.row
                    && to.is_none()
                {
                    let mut hosts = BTreeSet::new();
                    let mut boxes = BTreeSet::new();
                    for (_, cloud) in after.project_clouds().filter(|(_, c)| c.revision == g) {
                        hosts.extend(cloud.hosts.iter().copied());
                        if let Some(region) = cloud.region {
                            boxes.insert(region.map(|p| p.map(f64::to_bits)));
                        }
                    }
                    for (i, c) in changes.iter().enumerate() {
                        let found = match c.kind {
                            ChangeKind::Added => hosts.contains(&c.guid),
                            _ => c.region().is_some_and(|b| boxes.contains(&b.map(|p| p.map(f64::to_bits)))),
                        };
                        if found {
                            marked.insert(i);
                        }
                    }
                }
                self.comparison = Some(Comparison {
                    history,
                    from,
                    to,
                    before,
                    after,
                    changes,
                    counts,
                    selected: BTreeSet::new(),
                    marked,
                    focus: None,
                    combine: false,
                    preview: Preview::default(),
                });
            }
        }
    }

    pub(super) fn show(&mut self, app: &mut BimApp, ctx: &Context, dialog: &mut Dialog) -> bool {
        let Some(project) = app.central.as_ref() else { return false };
        if self.project != app.project_seq || project.version() != self.version || !Arc::ptr_eq(&app.session.model, &self.source) {
            dialog.error = Some(t(msg!("The working copy changed. Open the comparison again.")).to_string());
            return false;
        }
        self.poll();
        let m = &self.source;
        let row = self.row.and_then(|g| m.revision(g)).filter(|(_, r)| m.is_current(r));
        let open = row.filter(|(_, r)| !r.issued).map(|(_, r)| r.guid);
        let pending = project.pending();
        let mut action = None;
        let response = Modal::new(UiId::unique("central-review"), t(msg!("Review model changes")))
            .icon(crate::icons::Icon::RevisionCloud)
            .width(1030.)
            .show(ctx, |ui| {
                popup::body(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        if let Some((i, _)) = row {
                            ui.strong(named(m, &m.revision_numbers(), i));
                            ui.separator();
                        }
                        ui.label(project.title());
                        if pending {
                            ui.label(RichText::new(t(msg!("Unpublished changes"))).color(pal().muted));
                        }
                    });
                    if let Some(why) = &self.error {
                        ui.colored_label(pal().error, why);
                    }
                    if self.loading.is_some() {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label(t(msg!("Comparing model versions…")));
                        });
                    }
                    if let Some(c) = &mut self.comparison {
                        if let Some(range) = c.range(ui, self.version) {
                            action = Some(Action::Reload(range));
                        }
                        ui.separator();
                        c.body(ui, open);
                        if c.to.is_none()
                            && let Some(g) = open
                        {
                            ui.separator();
                            let count = m.revision_targets(g, None).len();
                            let mut sheets = m
                                .sheets_of_revision(g)
                                .into_iter()
                                .filter_map(|s| m.sheet(s).map(|s| s.number.clone()))
                                .collect::<Vec<_>>();
                            sheets.sort();
                            ui.horizontal_wrapped(|ui| {
                                ui.label(tf(msg!("Clouds · {}"), &[&count.to_string()]));
                                ui.separator();
                                if sheets.is_empty() {
                                    ui.label(t("On no sheet yet"));
                                } else {
                                    ui.label(tf(msg!("Sheets · {}"), &[&sheets.join(", ")]));
                                }
                            });
                            if pending {
                                ui.label(t(msg!("Save your changes and review the published version before issuing.")));
                            } else {
                                ui.checkbox(
                                    &mut self.approve,
                                    tf(msg!("I have reviewed Central v{} for issue."), &[&self.version.to_string()]),
                                );
                            }
                        }
                    }
                });
                popup::footer(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        if ui.button(t(msg!("Back to revisions"))).clicked() {
                            action = Some(Action::Back);
                        }
                        if ui.button(t(if pending { msg!("Save and review") } else { msg!("Refresh") })).clicked() {
                            action = Some(Action::Save);
                        }
                        if let Some(c) = &self.comparison
                            && c.to.is_none()
                            && let Some(g) = open
                        {
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if ui.add_enabled(!pending && self.approve, popup::primary(t(msg!("Approve and issue")))).clicked() {
                                    action = Some(Action::Issue);
                                }
                                if ui.add_enabled(c.can_generate(g), egui::Button::new(t(msg!("Create selected clouds")))).clicked() {
                                    action = Some(Action::Generate);
                                }
                            });
                        }
                    });
                });
            });
        if response.should_close() {
            return false;
        }
        let range = self.comparison.as_ref().map(|c| Range { from: Some(c.from), to: c.to });
        match action {
            None => return true,
            Some(Action::Back) => return false,
            Some(Action::Reload(range)) => {
                self.load(ctx, project, Some(range));
                return true;
            }
            Some(Action::Generate) => {
                let (Some(c), Some(g)) = (&self.comparison, open) else { return false };
                let commands = c.proposals(g);
                if commands.is_empty() {
                    return true;
                }
                let run = commands.into_iter().map(|p| ("revision_cloud", p)).collect::<Vec<_>>();
                if let Err(e) = app.exec_batch(t(msg!("Create revision clouds")), &run) {
                    self.error = Some(e);
                    return true;
                }
            }
            Some(Action::Save) => {
                if app.save_central_tracking(&mut self.row) {
                    dialog.current = self.row;
                } else {
                    dialog.error = Some(app.status.text.clone());
                    return false;
                }
            }
            Some(Action::Issue) => {
                let Some(g) = open else { return false };
                if pending || !self.approve || !self.comparison.as_ref().is_some_and(|c| c.to.is_none()) {
                    return true;
                }
                if let Err(why) = app.exec("revision", &json!({"id":g,"issued":true})) {
                    self.error = Some(why);
                    return true;
                }
                if !app.save_central() {
                    let message = app.status.text.clone();
                    // A definite refusal left exactly our issue pending. Drop only that
                    // step, keeping an uncertain submission for the normal Save retry.
                    if app.central.as_ref().is_some_and(|p| p.pending() && !p.uncertain()) {
                        if let Err(e) = app.exec("undo", &json!({})) {
                            dialog.error = Some(format!("{message} {e}"));
                            return false;
                        }
                        dialog.error = Some(t(msg!("Issue cancelled. Refresh and review the latest Central version.")).to_string());
                    } else {
                        dialog.error = Some(message);
                    }
                }
                return false;
            }
        }
        let Some(next) = Self::with_range(app, ctx, self.row, range) else { return false };
        *self = next;
        true
    }
}

fn index(kind: ChangeKind) -> usize {
    match kind {
        ChangeKind::Added => 0,
        ChangeKind::Modified => 1,
        ChangeKind::Removed => 2,
    }
}

impl Comparison {
    fn range(&self, ui: &mut Ui, version: u64) -> Option<Range> {
        let mut from = Some(self.from);
        let mut to = self.to;
        let title = |v: Option<u64>| {
            let Some(v) = v else { return tf(msg!("Working copy · v{}"), &[&version.to_string()]) };
            if v == 0 {
                return t(msg!("Initial model · v0")).to_string();
            }
            let Some(r) = self.history.iter().find(|r| r.version == v) else { return format!("v{v}") };
            let text = if r.number.is_empty() { r.description.clone() } else { format!("{} {}", r.number, r.description) };
            format!("{} · {} · v{v} · {}", r.system, text.trim(), r.author)
        };
        ui.horizontal_wrapped(|ui| {
            for (name, value, is_from) in [(msg!("Compare from"), &mut from, true), (msg!("Compare to"), &mut to, false)] {
                if !is_from {
                    ui.add_space(12.);
                }
                let label = ui.label(t(name));
                let picker = ComboBox::from_id_salt(name).width(296.).selected_text(title(*value)).truncate().show_ui(ui, |ui| {
                    if is_from {
                        ui.selectable_value(value, Some(0), title(Some(0)));
                    } else {
                        ui.selectable_value(value, None, title(None));
                    }
                    let mut previous = None;
                    for r in self.history.iter().rev() {
                        if previous == Some(r.version) || is_from && self.to.is_some_and(|v| v <= r.version) {
                            continue;
                        }
                        previous = Some(r.version);
                        ui.selectable_value(value, Some(r.version), title(Some(r.version)));
                    }
                });
                picker.response.labelled_by(label.id).on_hover_text(title(*value));
            }
        });
        (from != Some(self.from) || to != self.to).then_some(Range { from, to })
    }

    fn body(&mut self, ui: &mut Ui, open: Option<Guid>) {
        let can_edit = self.to.is_none() && open.is_some();
        let wide = ui.available_width() > 760.;
        let space = ui.available_width();
        let mut columns = |ui: &mut Ui| {
            ui.vertical(|ui| {
                ui.set_width(if wide { (space * 0.39).min(405.) } else { space });
                ui.horizontal_wrapped(|ui| {
                    for (n, name) in [msg!("Added"), msg!("Modified"), msg!("Removed")].into_iter().enumerate() {
                        ui.strong(format!("{} {}", self.counts[n], t(name)));
                        if n < 2 {
                            ui.separator();
                        }
                    }
                });
                if self.changes.is_empty() {
                    ui.label(t(msg!("No model elements changed.")));
                }
                if can_edit && !self.changes.is_empty() {
                    ui.horizontal_wrapped(|ui| {
                        if ui.small_button(t("Select All")).clicked() {
                            self.selected = self
                                .changes
                                .iter()
                                .enumerate()
                                .filter(|(i, c)| !self.marked.contains(i) && (c.kind == ChangeKind::Added || c.region().is_some()))
                                .map(|(i, _)| i)
                                .collect();
                        }
                        if ui.small_button(t(msg!("Clear selection"))).clicked() {
                            self.selected.clear();
                        }
                        ui.label(tf(msg!("{} selected"), &[&self.selected.len().to_string()]));
                    });
                }
                let row_height = ui.spacing().interact_size.y + ui.spacing().item_spacing.y;
                ScrollArea::vertical()
                    .id_salt("changed-elements")
                    .max_height(if wide { 264. } else { 130. })
                    .auto_shrink([false, true])
                    .show_rows(ui, row_height, self.changes.len(), |ui, range| {
                        for i in range {
                            let c = &self.changes[i];
                            ui.horizontal(|ui| {
                                if can_edit {
                                    let mut checked = self.selected.contains(&i);
                                    let marked = self.marked.contains(&i);
                                    let available = !marked && (c.kind == ChangeKind::Added || c.region().is_some());
                                    if ui
                                        .add_enabled(available, egui::Checkbox::without_text(&mut checked))
                                        .on_disabled_hover_text(t(if marked {
                                            msg!("Already clouded on this revision.")
                                        } else {
                                            msg!("No 3D bounds for this element.")
                                        }))
                                        .changed()
                                    {
                                        if checked {
                                            self.selected.insert(i);
                                        } else {
                                            self.selected.remove(&i);
                                        }
                                    }
                                }
                                let change = [msg!("Added"), msg!("Modified"), msg!("Removed")][index(c.kind)];
                                let mut caption = format!("{} · {} {}", t(change), category(&c.category, false), c.id);
                                if self.marked.contains(&i) {
                                    caption.push_str("  ✓");
                                }
                                if ui.selectable_label(self.focus == Some(i), caption).on_hover_text(c.guid.to_string()).clicked() {
                                    self.focus = if self.focus == Some(i) { None } else { Some(i) };
                                }
                            });
                        }
                    });
                if can_edit && !self.changes.is_empty() {
                    ui.add_space(5.);
                    ui.checkbox(&mut self.combine, t(msg!("Combine into one region")));
                    ui.label(
                        RichText::new(t(if self.combine {
                            msg!("One fixed region will cover all selected changes.")
                        } else {
                            msg!("New elements stay linked. Other changes keep the previous and current extents.")
                        }))
                        .color(pal().muted),
                    );
                }
            });
            // Size the divider to the two columns. Filling the scroll area's remaining
            // height here would push the approval controls below the fold.
            let divider = ui.cursor().left() + 6.;
            if wide {
                ui.add_space(12.);
            } else {
                ui.separator();
            }
            ui.vertical(|ui| {
                ui.set_width(if wide { ui.available_width().max(280.) } else { space });
                self.preview.show(ui, &self.before, &self.after, &self.changes, &self.selected, &mut self.focus);
            });
            if wide {
                ui.painter().vline(divider, ui.min_rect().y_range(), egui::Stroke::new(1., pal().border));
            }
        };
        if wide {
            ui.horizontal_top(&mut columns);
        } else {
            ui.vertical(&mut columns);
        }
    }

    fn can_generate(&self, g: Guid) -> bool {
        if self.selected.is_empty() {
            return false;
        }
        // Only changes with a usable proposal can be selected. A combined cloud
        // also needs bounds for additions, and may already exist from a prior review.
        if !self.combine {
            return true;
        }
        let chosen = self.selected.iter().map(|i| &self.changes[*i]).collect::<Vec<_>>();
        let Some(region) = compare::combined_region(&chosen) else { return false };
        !self.after.project_clouds().any(|(_, c)| c.revision == g && c.region == Some(region))
    }

    fn proposals(&self, g: Guid) -> Vec<Value> {
        if !self.can_generate(g) {
            return Vec::new();
        }
        let chosen = self.selected.iter().map(|i| &self.changes[*i]).collect::<Vec<_>>();
        if self.combine {
            compare::combined_cloud(&chosen, g).into_iter().collect()
        } else {
            chosen.into_iter().filter_map(|c| c.cloud(g)).collect()
        }
    }
}
