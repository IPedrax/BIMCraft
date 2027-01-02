//! The Revisions window's revision systems: the row at its top, which switches between them, makes, renames, duplicates and
//! deletes them (`revision_system`), and the small dialogs which ask for a name or before a delete. Switching shows the picked
//! system's revisions, clouds and tags in every view and on every sheet, and hides the others'.

use bimcraft_core::model::Model;
use bimcraft_i18n::msg;
use egui::{Align, ComboBox, Context, Id as UiId, Layout, RichText, TextEdit, Ui};
use serde_json::{Value, json};

use super::Dialog;
use crate::BimApp;
use crate::lang::{t, tf};
use crate::popup::Modal;
use crate::style::pal;

/// What is asked for over the window.
pub(super) enum Asked {
    /// A name: for a new system, or for `of`, renamed or copied.
    Name { how: How, of: String, name: String, error: Option<String> },
    /// Whether system `.0` goes with its revisions and clouds.
    Delete(String),
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum How {
    New,
    Rename,
    Duplicate,
}

impl How {
    fn title(self) -> &'static str {
        match self {
            How::New => msg!("New Revision System"),
            How::Rename => msg!("Rename Revision System"),
            How::Duplicate => msg!("Duplicate Revision System"),
        }
    }

    /// The command for `name`, of system `of`. A new one and a copy are switched to.
    fn params(self, of: &str, name: &str) -> Value {
        match self {
            How::New => json!({"name": name, "current": true}),
            How::Rename => json!({"name": of, "rename": name}),
            How::Duplicate => json!({"name": of, "duplicate": name, "current": true}),
        }
    }
}

impl Dialog {
    /// The row of systems: the current one, which another is picked in place of, and what can be done to it.
    pub(super) fn systems(&mut self, ui: &mut Ui, m: &Model, run: &mut Vec<(&'static str, Value)>) {
        let now = &m.revision_system;
        ui.horizontal(|ui| {
            let l = ui.label(RichText::new(t(msg!("Revision System"))).strong());
            let c = ComboBox::from_id_salt("revision-system").selected_text(now).width(220.0).truncate().show_ui(ui, |ui| {
                for name in m.revision_systems.keys() {
                    let label = format!("{name} ({})", m.revisions_of(name).count());
                    if ui.selectable_label(name == now, label).clicked() && name != now {
                        run.push(("revision_system", json!({"name": name, "current": true})));
                    }
                }
            });
            c.response.labelled_by(l.id).on_hover_text(t(msg!(
                "Views and sheets show the revisions, clouds and tags of this system. The others are hidden, not changed."
            )));
            let mut ask = |how: How, name: String| self.system = Some(Asked::Name { how, of: now.clone(), name, error: None });
            if ui.button(t(msg!("New System…"))).clicked() {
                ask(How::New, String::new());
            }
            if ui.button(t(msg!("Rename System…"))).clicked() {
                ask(How::Rename, now.clone());
            }
            let copy = ui.button(t(msg!("Duplicate System…")));
            if copy.clicked() {
                let free = (2..).map(|k| format!("{now} {k}")).find(|n| !m.revision_systems.contains_key(n));
                ask(How::Duplicate, free.unwrap_or_default());
            }
            copy.on_hover_text(t(msg!("Its revisions, none issued. Clouds stay with the system copied.")));
            let only = m.revision_systems.len() < 2;
            let issued = m.revisions_of(now).any(|(_, r)| r.issued);
            // Apart from the rest, as the revisions' own Delete is.
            ui.add_space(24.0);
            let b = ui.add_enabled(!only && !issued, egui::Button::new(t(msg!("Delete System"))));
            if b.clicked() {
                if m.revisions_of(now).next().is_none() {
                    run.push(("revision_system", json!({"name": now, "delete": true})));
                } else {
                    self.system = Some(Asked::Delete(now.clone()));
                }
            }
            b.on_disabled_hover_text(if only {
                t(msg!("A project has one revision system at the least"))
            } else {
                t(msg!("It has issued revisions: clear Issued first"))
            });
        });
    }

    /// Another system is current: what was picked and typed was the last one's.
    pub(super) fn switched(&mut self, m: &Model) {
        self.current = m.open_revision();
        self.more.clear();
        self.typed = None;
    }
}

impl BimApp {
    /// The dialog over the window, while a system is being named or deleted.
    pub(super) fn ask_revision_system(&mut self, ctx: &Context, d: &mut Dialog) {
        match d.system.take() {
            Some(Asked::Name { how, of, name, error }) => self.name_revision_system(ctx, d, (how, of, name, error)),
            Some(Asked::Delete(name)) => self.delete_revision_system(ctx, d, name),
            None => {}
        }
    }

    fn name_revision_system(&mut self, ctx: &Context, d: &mut Dialog, asked: (How, String, String, Option<String>)) {
        let (how, of, mut name, mut error) = asked;
        let (mut ok, mut cancel) = (false, false);
        let icon = crate::icons::Icon::RevisionCloud;
        let r = Modal::new(UiId::unique("revision-system-name"), t(how.title())).icon(icon).width(420.0).show(ctx, |ui| {
            crate::popup::body(ui, |ui| {
                ui.horizontal(|ui| {
                    let l = ui.label(t(msg!("System Name")));
                    let edit = ui.add(TextEdit::singleline(&mut name).desired_width(260.0)).labelled_by(l.id);
                    ok = edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) && !name.trim().is_empty();
                });
                if let Some(e) = &error {
                    ui.label(RichText::new(e.as_str()).color(pal().error));
                }
            });
            crate::popup::footer(ui, |ui| {
                ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                    cancel = ui.button(t("Cancel")).clicked();
                    ok |= ui.add_enabled(!name.trim().is_empty(), crate::popup::primary(t("OK"))).clicked();
                });
            });
        });
        if ok {
            let named = name.trim();
            // The command would take the name of one there is for that one.
            let taken = how == How::New && self.session.model.revision_systems.contains_key(named);
            error = if taken {
                Some(tf("There's a revision system `{}` already", &[named]))
            } else {
                self.exec("revision_system", &how.params(&of, named)).err()
            };
            if error.is_none() {
                d.error = None;
                d.switched(&self.session.model);
                return;
            }
        }
        if !(cancel || r.should_close()) {
            d.system = Some(Asked::Name { how, of, name, error });
        }
    }

    fn delete_revision_system(&mut self, ctx: &Context, d: &mut Dialog, name: String) {
        let m = std::sync::Arc::clone(&self.session.model);
        let revisions = m.revisions_of(&name).count().to_string();
        let clouds = m.revisions_of(&name).map(|(_, r)| m.revision_targets(r.guid, None).len()).sum::<usize>().to_string();
        let (mut yes, mut no) = (false, false);
        let icon = crate::icons::Icon::Delete;
        let r =
            Modal::new(UiId::unique("revision-system-delete"), t(msg!("Delete Revision System"))).icon(icon).width(460.0).show(ctx, |ui| {
                crate::popup::body(ui, |ui| {
                    ui.label(RichText::new(&name).strong());
                    ui.label(tf("Revisions deleted with it: {}", &[&revisions]));
                    ui.label(tf("Revision clouds deleted with them: {}, and their tags.", &[&clouds]));
                    ui.label(RichText::new(t("Undo brings it back.")).color(pal().muted));
                });
                crate::popup::footer(ui, |ui| {
                    ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                        no = ui.button(t("Cancel")).clicked();
                        yes = ui.button(t(msg!("Delete System and Revisions"))).clicked();
                    });
                });
            });
        if yes {
            d.error = self.exec("revision_system", &json!({"name": name, "delete": true, "clouds": true})).err();
            d.switched(&self.session.model);
        } else if !(no || r.should_close()) {
            d.system = Some(Asked::Delete(name));
        }
    }
}
