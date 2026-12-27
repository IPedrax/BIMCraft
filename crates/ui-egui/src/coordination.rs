//! Manage > Coordination: category-pair clash checks and browsing BCF topics.

use std::path::PathBuf;
use std::sync::{
    Arc,
    mpsc::{self, Receiver, TryRecvError},
};

use bimcraft_core::{
    engine::Session,
    model::{Id, Model},
};
use egui::{Context, Id as UiId, ScrollArea};
use serde_json::{Value, json};

use crate::lang::{t, tf};
use crate::popup::Modal;
use crate::{BimApp, Status};

struct Job {
    snapshot: Arc<Model>,
    answer: Receiver<Result<Value, String>>,
    output: bool,
}

struct Highlight {
    model: Arc<Model>,
    view: Option<Id>,
    host_selection: Vec<Id>,
    linked: Vec<Id>,
}

pub(crate) struct Coordination {
    pub(crate) visible: bool,
    highlight: Option<Highlight>,
    topics: bool,
    a: String,
    b: String,
    links: bool,
    exclude: String,
    bcf3: bool,
    report: Value,
    checked: Option<Arc<Model>>,
    job: Option<Job>,
    archive: Option<(PathBuf, Value)>,
    message: String,
}

impl Default for Coordination {
    fn default() -> Self {
        Self {
            visible: true,
            highlight: None,
            topics: false,
            a: "beam".to_string(),
            b: "pipe, duct".to_string(),
            links: false,
            exclude: String::new(),
            bcf3: false,
            report: Value::Null,
            checked: None,
            job: None,
            archive: None,
            message: String::new(),
        }
    }
}

fn list(s: &str) -> Vec<&str> {
    s.split(',').map(str::trim).filter(|s| !s.is_empty()).collect()
}

fn rows<'a>(value: &'a Value, name: &str) -> &'a [Value] {
    value[name].as_array().map_or(&[], Vec::as_slice)
}

fn text<'a>(value: &'a Value, name: &str) -> &'a str {
    value[name].as_str().unwrap_or_default()
}

enum Action {
    Run,
    Export,
    Import,
    Open(Value),
    Focus(Value),
}

impl Coordination {
    fn query(&self) -> Value {
        let exclude = if self.links { list(&self.exclude) } else { Vec::new() };
        json!({"a":list(&self.a), "b":list(&self.b), "links": self.links, "exclude":exclude})
    }

    fn start(&mut self, ctx: &Context, model: Arc<Model>, command: &'static str, args: Value, output: bool) {
        let snapshot = Arc::clone(&model);
        let (send, answer) = mpsc::channel();
        let ctx = ctx.clone();
        let thread = std::thread::Builder::new().name("coordination".to_string()).spawn(move || {
            let mut scratch = Session::new();
            scratch.reset_shared(model, None);
            let _ = send.send(scratch.execute(command, &args));
            ctx.request_repaint();
        });
        match thread {
            Ok(_) => {
                self.job = Some(Job { snapshot, answer, output });
                self.message.clear();
            }
            Err(e) => self.message = e.to_string(),
        }
    }

    fn poll(&mut self) {
        let Some(job) = &self.job else { return };
        let value = match job.answer.try_recv() {
            Ok(value) => value,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => Err(t("Coordination check stopped.").to_string()),
        };
        if let Some(job) = self.job.take() {
            match value {
                Ok(value) if job.output => {
                    self.message = tf("Wrote {} BCF topics.", &[&value["topics"].to_string()]);
                    self.report = value["report"].clone();
                    self.checked = Some(job.snapshot);
                }
                Ok(value) => {
                    self.message.clear();
                    self.report = value;
                    self.checked = Some(job.snapshot);
                }
                Err(e) => self.message = e,
            }
        }
    }
}

impl BimApp {
    pub(crate) fn coordination_lights(&self, active: Option<Id>) -> &[Id] {
        self.coordination
            .as_ref()
            .and_then(|d| d.highlight.as_ref())
            .filter(|h| h.view == active && h.host_selection == self.selection && Arc::ptr_eq(&h.model, &self.session.model))
            .map_or(&[], |h| h.linked.as_slice())
    }

    fn show_coordination_elements(&mut self, d: &mut Coordination, view: Option<Id>, ids: Vec<Id>) {
        let (linked, host): (Vec<_>, Vec<_>) = ids.into_iter().partition(|id| bimcraft_core::link::is_linked(*id));
        self.open_3d(view);
        self.selection = host;
        d.visible = false;
        d.highlight = Some(Highlight {
            model: Arc::clone(&self.session.model),
            view: self.active_3d(),
            host_selection: self.selection.clone(),
            linked,
        });
    }

    pub(crate) fn coordination_window(&mut self, ctx: &Context) {
        let Some(mut d) = self.coordination.take() else { return };
        d.poll();
        if !d.visible {
            self.coordination = Some(d);
            return;
        }
        let current = d.checked.as_ref().is_some_and(|m| Arc::ptr_eq(m, &self.session.model));
        let mut action = None;
        let mut close = false;
        let r = Modal::new(UiId::unique("coordination"), t("Coordination")).icon(crate::icons::Icon::Reload).width(680.0).show(ctx, |ui| {
            crate::popup::body(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.selectable_value(&mut d.topics, false, t("Clash Detection"));
                    ui.selectable_value(&mut d.topics, true, t("BCF Issues"));
                });
                ui.separator();
                if d.topics {
                    if ui.button(t("Open BCF file")).clicked() {
                        action = Some(Action::Import);
                    }
                    if let Some((_, archive)) = &d.archive {
                        ui.label(format!("BCF {}", text(archive, "version")));
                        ScrollArea::vertical().max_height(310.0).show(ui, |ui| {
                            for issue in rows(archive, "topics") {
                                egui::CollapsingHeader::new(text(issue, "title")).id_salt(text(issue, "guid")).show(ui, |ui| {
                                    ui.label(text(issue, "description"));
                                    ui.label(text(issue, "status"));
                                    for v in rows(issue, "viewpoints") {
                                        if ui
                                            .add_enabled(!v["camera"].is_null(), egui::Button::new(t("Open Viewpoint")))
                                            .on_hover_text(text(v, "guid"))
                                            .clicked()
                                        {
                                            action = Some(Action::Open(json!({"topic":issue["guid"], "viewpoint":v["guid"]})));
                                        }
                                    }
                                });
                            }
                        });
                    }
                } else {
                    for (label, field) in [(t("Categories A"), &mut d.a), (t("Categories B"), &mut d.b)] {
                        ui.horizontal(|ui| {
                            let label = ui.label(label);
                            ui.text_edit_singleline(field).labelled_by(label.id);
                        });
                    }
                    ui.checkbox(&mut d.links, t("Include linked models"));
                    if d.links {
                        ui.horizontal(|ui| {
                            let label = ui.label(t("Exclude links"));
                            ui.add(egui::TextEdit::singleline(&mut d.exclude).hint_text(t("Names or paths, separated by commas")))
                                .labelled_by(label.id);
                        });
                    }
                    let ready = d.job.is_none() && !list(&d.a).is_empty() && !list(&d.b).is_empty();
                    ui.horizontal(|ui| {
                        if ui.add_enabled(ready, egui::Button::new(t("Run Clash Check"))).clicked() {
                            action = Some(Action::Run);
                        }
                        if ui.add_enabled(ready, egui::Button::new(t("Export BCF"))).clicked() {
                            action = Some(Action::Export);
                        }
                        ui.checkbox(&mut d.bcf3, "BCF 3.0");
                        if d.job.is_some() {
                            ui.spinner();
                        }
                    });
                    if !d.report.is_null() {
                        let hits = rows(&d.report, "clashes");
                        ui.label(if hits.len() == 1 { t("1 clash").to_string() } else { tf("{} clashes", &[&hits.len().to_string()]) });
                        if !current {
                            ui.label(t("The project changed. Run the check again to locate results."));
                        }
                        ScrollArea::vertical().max_height(290.0).show_rows(ui, 24.0, hits.len(), |ui, range| {
                            for h in &hits[range] {
                                let label = |v: &Value| format!("{} {}", crate::lang::category(text(v, "category"), false), v["id"]);
                                if ui.add_enabled(current, egui::Button::new(format!("{} / {}", label(&h["a"]), label(&h["b"])))).clicked()
                                {
                                    action = Some(Action::Focus(h.clone()));
                                }
                            }
                        });
                        for link in rows(&d.report, "links") {
                            let status = match text(link, "status") {
                                "included" => t("Included"),
                                "excluded" => t("Excluded"),
                                "unloaded" => t("Unloaded"),
                                "failed" => t("Failed"),
                                _ => t("Missing"),
                            };
                            ui.label(format!("{} ({status})", text(link, "name"))).on_hover_text(text(link, "reason"));
                        }
                        let skipped = rows(&d.report, "skipped_geometry").len();
                        if skipped > 0 {
                            ui.label(tf("{} elements had geometry that could not be checked.", &[&skipped.to_string()]));
                        }
                    }
                }
                if !d.message.is_empty() {
                    ui.label(&d.message);
                }
            });
            crate::popup::footer(ui, |ui| {
                close = ui.button(t("Close")).clicked();
            });
        });
        if close || r.should_close() {
            d.visible = false;
            self.coordination = Some(d);
            return;
        }
        match action {
            Some(Action::Run) => {
                let query = d.query();
                d.start(ctx, Arc::clone(&self.session.model), "clash", query, false);
            }
            Some(Action::Export) => {
                let mut args = d.query();
                args["version"] = json!(if d.bcf3 { "3.0" } else { "2.1" });
                let ctx2 = ctx.clone();
                let dialog = rfd::AsyncFileDialog::new().add_filter("BCF", &["bcfzip"]).set_file_name("clashes.bcfzip");
                self.ask_file(ctx, dialog, true, move |app, path| {
                    let Some(d) = &mut app.coordination else { return };
                    let path = if path.extension().is_none() { path.with_extension("bcfzip") } else { path };
                    args["path"] = json!(path);
                    d.start(&ctx2, Arc::clone(&app.session.model), "clash_export", args, true);
                });
            }
            Some(Action::Import) => {
                let dialog = rfd::AsyncFileDialog::new().add_filter("BCF", &["bcfzip", "bcf"]);
                self.ask_file(ctx, dialog, false, |app, path| {
                    let result = app.exec("bcf_read", &json!({"path":path}));
                    let Some(d) = &mut app.coordination else { return };
                    match result {
                        Ok(list) => {
                            d.archive = Some((path, list));
                            d.message.clear();
                        }
                        Err(e) => d.message = e,
                    }
                });
            }
            Some(Action::Open(mut args)) => {
                if let Some((path, _)) = &d.archive {
                    args["path"] = json!(path);
                    match self.exec("bcf_view", &args) {
                        Ok(reply) => {
                            let ids = rows(&reply, "selected").iter().filter_map(Value::as_u64).collect();
                            self.show_coordination_elements(&mut d, reply["view"].as_u64(), ids);
                            let mut messages: Vec<_> =
                                rows(&reply, "warnings").iter().filter_map(Value::as_str).map(str::to_string).collect();
                            let n = rows(&reply, "unresolved").len();
                            if n > 0 {
                                messages.push(tf("{} BCF components could not be located.", &[&n.to_string()]));
                            }
                            self.status = Status { text: messages.join("\n"), error: false, folders: Vec::new() };
                        }
                        Err(e) => d.message = e,
                    }
                }
            }
            Some(Action::Focus(hit)) => {
                if let Ok(centre) = serde_json::from_value::<[f64; 3]>(hit["at"].clone()) {
                    let sources: Vec<_> = ["a", "b"]
                        .iter()
                        .filter_map(|&key| {
                            let item = &hit[key];
                            let source = bimcraft_core::ids::Guid::parse(text(item, "guid"))?;
                            let link = item["link"].as_str().and_then(bimcraft_core::ids::Guid::parse);
                            Some((link, source))
                        })
                        .collect();
                    let ids = bimcraft_core::link::coordination_elements(&self.session.model, &sources);
                    self.show_coordination_elements(&mut d, None, ids);
                    let (width, height) = (800, 600);
                    self.orbit.camera = Some(bimcraft_core::view3d::Camera {
                        azimuth: -45.0,
                        elevation: 30.0,
                        scale: f64::from(height) / 2200.0,
                        target: centre,
                        width,
                        height,
                        lens: None,
                        oblique: None,
                    });
                }
            }
            None => (),
        }
        self.coordination = Some(d);
    }
}
