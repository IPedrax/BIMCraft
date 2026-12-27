//! Manage > Run Script: a script of commands, one a line as the command line and agents write them (`id {json params}`, `#`
//! a comment), tried first and then run on the open project. Try is the plan's dry run (`Session::script_plan`,
//! `Session::script_run_plan` with `ScriptMode::Try`): what it would make, change and take away, and the paths it would use,
//! with the project untouched and the lines after an `open`/`new` left untried. Run does it in parts: each part is one undo
//! step, `Script` (`Session::script_atomic`), and a `save`, `open` or `new` between parts is a barrier that is never taken
//! back. `open` and `new` save the changed project to its own file first, as the core's file lifecycle does.

use egui::{Align, Button, Context, Id as UiId, Layout, RichText, ScrollArea, TextEdit};
use serde_json::Value;

use bimcraft_core::engine::{FileStep, PlanStep, ScriptMode, ScriptPlan, ScriptReport};

use crate::lang::{t, tf};
use crate::popup::Modal;
use crate::{BimApp, Status};

/// The Run Script dialog: the script as typed or pasted, and what the last Try or Run said of it.
#[derive(Default)]
pub(crate) struct RunScript {
    pub(crate) text: String,
    /// What the last Try found, or why it or Run was refused; `error` when refused.
    said: Option<(String, bool)>,
    /// The text box takes the keys when the dialog opens.
    focus: bool,
}

/// What a dry run's reply says in a line: how many elements it would make, change and take away, whether it would change
/// anything else, and the warnings the model would have.
pub(crate) fn summary(dry: &Value) -> String {
    let n = |k: &str| dry[k].as_array().map_or(0, Vec::len).to_string();
    let mut s = tf("Would make {}, change {} and remove {} elements.", &[&n("made"), &n("changed"), &n("removed")]);
    if dry["other_changes"].as_bool() == Some(true) {
        s.push(' ');
        s.push_str(t("It changes the project's settings or library too."));
    }
    let warnings = dry["warnings"].as_array().map_or(0, Vec::len);
    if warnings > 0 {
        s.push(' ');
        s.push_str(&tf("The project would then have {} warnings.", &[&warnings.to_string()]));
    }
    s
}

/// What Try says of a plan: the parts it checked, and every file command with where it would save the current project first.
fn try_said(plan: &ScriptPlan, dry: &Value) -> String {
    let mut said = summary(dry);
    for step in &plan.steps {
        let PlanStep::File(check) = step else { continue };
        said.push(' ');
        said.push_str(&match &check.step {
            FileStep::Save { path } => tf("Would save to {}.", &[&path.display().to_string()]),
            FileStep::Open { path, .. } => tf("Would open {}.", &[&path.display().to_string()]),
            FileStep::New { path: Some(path), .. } => tf("Would create {}.", &[&path.display().to_string()]),
            FileStep::New { path: None, .. } => t("Would replace the project with an empty one.").to_string(),
        });
        if let Some(saved) = &check.saved_current {
            said.push(' ');
            said.push_str(&tf("The current project would be saved to {}.", &[&saved.display().to_string()]));
        }
        if check.step.replaces_project() {
            break;
        }
    }
    if plan.untried > 0 {
        said.push(' ');
        said.push_str(t("Lines after it run on the opened project and are not tried here."));
    }
    said
}

/// What a Run says of its report: the files it wrote, opened and created, or the one undo step a script without them made.
fn run_said(report: &ScriptReport) -> String {
    let mut files = Vec::new();
    files.extend(report.saved.iter().map(|path| tf("saved {}", &[&path.display().to_string()])));
    files.extend(report.opened.iter().map(|path| tf("opened {}", &[&path.display().to_string()])));
    files.extend(report.made.iter().map(|path| tf("created {}", &[&path.display().to_string()])));
    if files.is_empty() {
        tf("Ran {} lines as one undo step. {}", &[&report.lines.to_string(), &summary(&report.dry)])
    } else {
        tf("Ran {} lines in {} parts: {}.", &[&report.lines.to_string(), &report.parts.to_string(), &files.join("; ")])
    }
}

impl RunScript {
    /// What the last Try or Run said, and whether it refused.
    #[cfg(test)]
    pub(crate) fn said(&self) -> Option<(&str, bool)> {
        self.said.as_ref().map(|(s, e)| (s.as_str(), *e))
    }
}

impl BimApp {
    /// Manage > Run Script.
    pub(crate) fn open_run_script(&mut self) {
        self.run_script = Some(RunScript { focus: true, ..RunScript::default() });
    }

    /// Run `text` in parts, each one undo step, once its dry run passes; a `save`, `open` or `new` between parts is a file
    /// command done in order and never taken back. What it did, or why not, in the status box; whether it replaced the project,
    /// so the window starts its views and autosave over on the new one.
    pub(crate) fn run_script_text(&mut self, text: &str) -> Result<(String, bool), String> {
        // Both shared modes run a script as one undo step. Preview against the writer's folder when attached.
        if self.central.is_some() || self.guest() {
            let dry = self.preview_shared_script(text)?;
            let lines = self.exec_script(text)?.len();
            let done = tf("Ran {} lines as one undo step. {}", &[&lines.to_string(), &summary(&dry)]);
            self.status = Status { text: done.clone(), error: false, folders: Vec::new() };
            return Ok((done, false));
        }
        self.made_in();
        let plan = self.session.script_plan(text, true)?;
        let report = self.session.script_run_plan(&plan, ScriptMode::Run)?;
        self.active_option = self.session.option.clone();
        for path in &report.recent {
            self.note_recent(path);
        }
        let done = run_said(&report);
        self.status = Status { text: done.clone(), error: false, folders: Vec::new() };
        Ok((done, report.replaced))
    }

    fn preview_shared_script(&mut self, text: &str) -> Result<Value, String> {
        self.made_in();
        match &mut self.central {
            Some(project) => project.preview(&self.session, text),
            None => self.session.script_dry_run(text),
        }
    }

    pub(crate) fn run_script_window(&mut self, ctx: &Context) {
        let Some(d) = self.run_script.as_mut() else { return };
        let (mut try_it, mut run, mut close) = (false, false, false);
        let any = d.text.lines().any(|l| !l.trim().is_empty() && !l.trim().starts_with('#'));
        let r = Modal::new(UiId::unique("run-script"), t("Run Script")).icon(crate::icons::Icon::Code).width(640.0).show(ctx, |ui| {
            crate::popup::body(ui, |ui| {
                ui.add_space(6.0);
                let label = ui.label(t("Commands, one a line (id {json params}; # starts a comment):"));
                let edit = ScrollArea::vertical()
                    .max_height(280.0)
                    .show(ui, |ui| {
                        ui.add(
                            TextEdit::multiline(&mut d.text)
                                .code_editor()
                                .desired_rows(10)
                                .desired_width(f32::INFINITY)
                                .hint_text("wall {\"points\": [[0, 0], [5000, 0]]}"),
                        )
                    })
                    .inner;
                if std::mem::take(&mut d.focus) {
                    edit.request_focus();
                }
                let edit = edit.labelled_by(label.id);
                if edit.changed() {
                    d.said = None;
                }
                ui.add_space(4.0);
                ui.label(
                    RichText::new(t(
                        "Try checks paths and the parts up to open/new and changes nothing. Run does it in parts: one undo step \
                         for each part before a file command. open and new save the current project to its own file first, when \
                         it changed.",
                    ))
                    .weak(),
                );
                if let Some((said, error)) = &d.said {
                    ui.add_space(4.0);
                    let text = RichText::new(said.as_str());
                    ui.label(if *error { text.color(ui.visuals().error_fg_color) } else { text });
                }
            });
            crate::popup::footer(ui, |ui| {
                ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                    close = ui.button(t("Close")).clicked();
                    run = ui.add_enabled(any, Button::new(t("Run"))).clicked();
                    try_it = ui.add_enabled(any, Button::new(t("Try"))).clicked();
                });
            });
        });
        if try_it {
            let text = d.text.clone();
            let shared = self.central.is_some() || matches!(self.cowork, Some(crate::cowork::Live::Guest(_)));
            let said = if shared {
                match self.preview_shared_script(&text) {
                    Ok(dry) => (summary(&dry), false),
                    Err(e) => (e, true),
                }
            } else {
                match self
                    .session
                    .script_plan(&text, true)
                    .and_then(|plan| self.session.script_run_plan(&plan, ScriptMode::Try).map(|report| (plan, report)))
                {
                    Ok((plan, report)) => (try_said(&plan, &report.dry), false),
                    Err(e) => (e, true),
                }
            };
            if let Some(d) = self.run_script.as_mut() {
                d.said = Some(said);
            }
        } else if run {
            let text = d.text.clone();
            match self.run_script_text(&text) {
                // Done: the dialog closes, and the status box says what it did. A project opened or created starts the views
                // and autosave over, as File > Open and File > New do.
                Ok((_, replaced)) => {
                    self.run_script = None;
                    if replaced {
                        self.retire_autosave();
                        self.reopened();
                        self.autosave_document();
                    }
                }
                Err(e) => {
                    if let Some(d) = self.run_script.as_mut() {
                        d.said = Some((e, true));
                    }
                }
            }
        } else if close || r.should_close() {
            self.run_script = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::summary;
    use crate::lang::tf;
    use serde_json::json;

    #[test]
    fn a_single_warning_is_said() {
        // One warning is said as any number of them is; none, not at all.
        let said = |n: usize| tf("The project would then have {} warnings.", &[&n.to_string()]);
        let one = summary(&json!({"made": [], "changed": [], "removed": [], "warnings": ["a wall overlaps another"]}));
        assert!(one.contains(&said(1)), "{one}");
        let none = summary(&json!({"made": [], "changed": [], "removed": [], "warnings": []}));
        assert!(!none.contains(&said(0)), "{none}");
    }
}
