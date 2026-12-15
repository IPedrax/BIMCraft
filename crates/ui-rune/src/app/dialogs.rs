//! The dialogs' state and what their handlers do, a slice of `App` (the elements are `ui/dialog.rs` and `ui/find.rs`): Find, and the
//! generic form of a command (`forms.rs`). A form is run through `Session::execute`; a refusal, or the form's own complaint about what
//! was typed, is kept here and said inside the dialog (a status line can sit under a modal's buttons), and what a command replied is
//! shown in the dialog too.

use bimcraft_core::engine;
use rune::TextEdit;
use serde_json::Value;

use super::App;
use super::guard::Pending;
use crate::discipline::report;
use crate::finder::{self, Found, Hit};
use crate::forms::{self, Form, Kind};
use crate::lang::t;

/// The most characters of a command's reply the dialog shows.
const MAX_REPLY: usize = 4_000;
/// The most characters of a refusal the dialog shows.
const MAX_REFUSAL: usize = 2_000;

/// What is typed in one field of a form: text for a field that is typed, and the choice for one that is chosen.
pub struct Entry {
    pub edit: TextEdit,
    pub choice: String,
}

/// A command's form open in a dialog.
pub struct FormState {
    pub form: Form,
    /// One for each of `form.fields`.
    pub entries: Vec<Entry>,
    /// What a field that is picked offers, one list for each of `form.fields` (empty for the others).
    pub options: Vec<Vec<String>>,
    /// The box for more parameters, as JSON (shown when `form.rest`).
    pub rest: TextEdit,
    /// The field whose choices are listed.
    pub open: Option<usize>,
    /// What stopped the last Run: the form's complaint or the core's refusal.
    pub error: Option<String>,
    /// What the last Run replied, as JSON.
    pub reply: Option<String>,
}

/// Find open: what is typed and the row the arrow keys are on.
pub struct FindState {
    pub edit: TextEdit,
    pub at: usize,
}

#[derive(Default)]
pub struct Dialogs {
    pub form: Option<FormState>,
    pub find: Option<FindState>,
    /// The Settings dialog (`app/settings.rs`).
    pub settings: Option<super::settings::SettingsDialog>,
    /// Type Properties (`app/types.rs`).
    pub types: Option<super::types::TypeDialog>,
    /// A library manager: Materials, Line Styles, Phases and the rest (`app/library.rs`).
    pub library: Option<super::library::LibDialog>,
    /// The Start dialog (`app/start.rs`).
    pub start: Option<super::start::StartDialog>,
    /// The levels or views a paste goes onto, being ticked (`app/clip.rs`).
    pub choose: Option<crate::clip::Choose>,
    /// The Work Plane dialog (`app/workplane.rs`).
    pub workplane: Option<super::workplane::WorkPlaneDialog>,
    /// A discipline dialog: Reinforce, Quantities and the rest (`app/discipline.rs`).
    pub discipline: Option<super::discipline::Open>,
    /// The Co-Work dialog is open (its boxes and the session are `App::cowork`).
    pub cowork: bool,
    /// Where an edit goes when its field is gone (a stale handler): never read.
    pub scratch: TextEdit,
}

impl Dialogs {
    /// A dialog is open: the keys and pointer are its, not the plan's.
    pub fn any(&self) -> bool {
        self.form.is_some()
            || self.find.is_some()
            || self.settings.is_some()
            || self.types.is_some()
            || self.library.is_some()
            || self.start.is_some()
            || self.choose.is_some()
            || self.workplane.is_some()
            || self.discipline.is_some()
            || self.cowork
    }

    /// Closes every dialog: they are open one at a time.
    pub fn clear(&mut self) {
        (self.form, self.find, self.settings, self.types, self.library, self.start, self.choose, self.workplane, self.discipline) =
            (None, None, None, None, None, None, None, None, None);
        self.cowork = false;
    }

    /// The box of field `i` of the open Type Properties.
    pub fn type_edit(&mut self, i: usize) -> &mut TextEdit {
        match self.types.as_mut().and_then(|d| d.fields.get_mut(i)) {
            Some(f) => &mut f.edit,
            None => &mut self.scratch,
        }
    }

    /// The box `field` of section row `row` of a framing rule's Sections (0 width, 1 depth, 2 plies, 3 density).
    pub fn type_section_edit(&mut self, row: usize, field: usize) -> &mut TextEdit {
        let section = self.types.as_mut().and_then(|d| d.sections.as_mut()).and_then(|s| s.get_mut(row));
        match (section, field) {
            (Some(s), 0) => &mut s.width,
            (Some(s), 1) => &mut s.depth,
            (Some(s), 2) => &mut s.plies,
            (Some(s), 3) => &mut s.density,
            (Some(s), 4) => &mut s.material,
            _ => &mut self.scratch,
        }
    }

    /// The box `field` of layer row `row` of a wall, floor or roof type (0 function, 1 material, 2 thickness).
    pub fn type_layer_edit(&mut self, row: usize, field: usize) -> &mut TextEdit {
        let layer = self.types.as_mut().and_then(|d| d.framing.as_mut()).and_then(|f| f.layers.get_mut(row));
        match (layer, field) {
            (Some(l), 0) => &mut l.function,
            (Some(l), 1) => &mut l.material,
            (Some(l), 2) => &mut l.thickness,
            _ => &mut self.scratch,
        }
    }

    /// The box of field `i` of the open library manager.
    pub fn library_edit(&mut self, i: usize) -> &mut TextEdit {
        match self.library.as_mut().and_then(|d| d.fields.get_mut(i)) {
            Some(f) => &mut f.edit,
            None => &mut self.scratch,
        }
    }

    /// The box of the new name of the entry the open library manager shows.
    pub fn library_rename(&mut self) -> &mut TextEdit {
        match self.library.as_mut() {
            Some(d) => &mut d.rename,
            None => &mut self.scratch,
        }
    }

    /// The box the Work Plane dialog's offset is typed into.
    pub fn work_plane_edit(&mut self) -> &mut TextEdit {
        match self.workplane.as_mut() {
            Some(d) => &mut d.offset,
            None => &mut self.scratch,
        }
    }

    /// The box of field `i` of the open discipline dialog.
    pub fn discipline_edit(&mut self, i: usize) -> &mut TextEdit {
        match self.discipline.as_mut().and_then(|o| o.dialog.edit_mut(i)) {
            Some(e) => e,
            None => &mut self.scratch,
        }
    }

    /// The box Find types into.
    pub fn find_edit(&mut self) -> &mut TextEdit {
        match self.find.as_mut() {
            Some(f) => &mut f.edit,
            None => &mut self.scratch,
        }
    }

    /// The box of field `i` of the open form (`None` for the rest box).
    pub fn field_edit(&mut self, i: Option<usize>) -> &mut TextEdit {
        match (self.form.as_mut(), i) {
            (Some(f), None) => &mut f.rest,
            (Some(f), Some(i)) => f.entries.get_mut(i).map_or(&mut self.scratch, |e| &mut e.edit),
            (None, _) => &mut self.scratch,
        }
    }
}

impl App {
    /// The system's dialog chose `path` for field `i` of the open form: it is typed there.
    pub fn set_field_path(&mut self, i: usize, path: &std::path::Path) {
        self.dialogs.field_edit(Some(i)).replace_text(path.to_string_lossy().into_owned());
    }

    /// Ctrl+K: opens Find, or closes it when it is open.
    pub fn toggle_find(&mut self) {
        if self.dialogs.find.take().is_some() {
            return;
        }
        // The field starts focused, so what is typed goes to it.
        let mut edit = TextEdit::new("");
        edit.focused = true;
        self.close_menu();
        self.dialogs.clear();
        self.dialogs.find = Some(FindState { edit, at: 0 });
    }

    /// Manage: Find opened on the word, which lists the managers first (and the commands under Manage in the menu).
    pub fn open_manage(&mut self) {
        self.dialogs.clear();
        let mut edit = TextEdit::new("manage");
        edit.set_caret(edit.text.len());
        edit.focused = true;
        self.dialogs.find = Some(FindState { edit, at: 0 });
    }

    /// What Find lists now.
    pub fn found(&self) -> Vec<Hit> {
        let Some(f) = self.dialogs.find.as_ref() else { return Vec::new() };
        let mut hits = finder::find_with(&f.edit.text, &self.levels, &self.plugin_functions());
        hits.extend(finder::family_hits(&f.edit.text, &self.families.names()));
        hits
    }

    /// The arrow keys: the row Find is on moves by `by`, kept inside the list.
    pub fn find_step(&mut self, by: isize) {
        let n = self.found().len();
        if let Some(f) = self.dialogs.find.as_mut() {
            f.at = if n == 0 { 0 } else { f.at.saturating_add_signed(by).min(n - 1) };
        }
    }

    /// Does what row `i` of Find says: puts a tool in hand, opens a command's form or shows a level. Find closes.
    pub fn pick_found(&mut self, i: usize) {
        let Some(hit) = self.found().into_iter().nth(i) else { return };
        self.dialogs.find = None;
        match hit.found {
            Found::Tool(id) => {
                if self.tool != Some(id) {
                    self.set_tool(id);
                }
            }
            Found::Command(id) => {
                self.open_command(id);
            }
            Found::Level(id) => self.set_level(id),
            Found::Settings => self.toggle_settings(),
            Found::Assistant => {
                self.dialogs.clear();
                self.assistant.shown = true;
            }
            Found::Manage(source) => self.open_library(source),
            Found::Start => self.open_start(),
            Found::CoWork => self.cowork_open(),
            Found::TypeProperties => {
                self.open_type_of_selection();
            }
            Found::Discipline(kind) => {
                self.open_discipline(kind);
            }
            Found::Plugin(id) => {
                self.press_plugin_button(&id, &hit.label);
            }
            Found::NewFamily => self.open_start_families(),
            Found::Family(id) => {
                self.show_family(id);
            }
        }
    }

    /// Enter in Find: the row the arrow keys are on.
    pub fn pick_current(&mut self) {
        let at = self.dialogs.find.as_ref().map_or(0, |f| f.at);
        self.pick_found(at.min(self.found().len().saturating_sub(1)));
    }

    /// What is typed in Find changed: the arrow keys start at the first row again.
    pub fn find_reset(&mut self) {
        if let Some(f) = self.dialogs.find.as_mut() {
            f.at = 0;
        }
    }

    /// Opens the form of the command with this id or shortcut; false for one the core does not have.
    pub fn open_command(&mut self, name: &str) -> bool {
        let Some(mut form) = Form::named(name) else { return false };
        // A field picked from the project's own names offers them; with none to offer it is typed, as it was before it was picked.
        let options: Vec<Vec<String>> = form
            .fields
            .iter_mut()
            .map(|f| match f.kind {
                Kind::Pick(class) => {
                    let names = forms::options(&self.session.model, class, form.id);
                    if names.is_empty() {
                        f.kind = Kind::Any;
                    }
                    names
                }
                _ => Vec::new(),
            })
            .collect();
        let mut entries: Vec<Entry> =
            form.fields.iter().map(|f| Entry { edit: TextEdit::new(f.default.clone()), choice: String::new() }).collect();
        // The first field that is typed takes the keys.
        if let Some(i) = form.fields.iter().position(|f| !f.kind.chosen()) {
            entries[i].edit.focused = true;
        }
        self.close_menu();
        self.dialogs.clear();
        self.dialogs.form = Some(FormState { form, entries, options, rest: TextEdit::new(""), open: None, error: None, reply: None });
        true
    }

    /// Closes whatever dialog is open.
    pub fn close_dialogs(&mut self) {
        self.dialogs.clear();
    }

    /// Opens the choices of field `i`, or closes them when they are open.
    pub fn toggle_choices(&mut self, i: usize) {
        if let Some(f) = self.dialogs.form.as_mut() {
            f.open = if f.open == Some(i) { None } else { Some(i) };
        }
    }

    /// Field `i` takes this choice (empty: none), and its choices close.
    pub fn choose(&mut self, i: usize, choice: String) {
        if let Some(f) = self.dialogs.form.as_mut() {
            if let Some(e) = f.entries.get_mut(i) {
                e.choice = choice;
            }
            f.open = None;
        }
    }

    pub fn close_choices(&mut self) {
        if let Some(f) = self.dialogs.form.as_mut() {
            f.open = None;
        }
    }

    /// Run: what is typed read as the command's parameters, and the command run through the engine. The dialog stays open with what
    /// the command replied, or with the reason it did not run. True when it ran.
    pub fn run_form(&mut self) -> bool {
        let Some(f) = self.dialogs.form.as_mut() else { return false };
        let texts: Vec<String> = f
            .form
            .fields
            .iter()
            .zip(&f.entries)
            .map(|(field, e)| if field.kind.chosen() { e.choice.clone() } else { e.edit.text.clone() })
            .collect();
        let id = f.form.id;
        let params = match f.form.params(&texts, &f.rest.text) {
            Ok(params) => params,
            Err(why) => {
                (f.error, f.reply) = (Some(why), None);
                return false;
            }
        };
        // What replaces the project asks first when it has changes (`guard.rs`): the form goes, and the command runs once it is answered.
        if engine::REPLACES.contains(&id) && self.asked_first(Pending::Replace(id.to_string(), params.clone())) {
            return false;
        }
        let outcome = self.execute(id, &params);
        let Some(f) = self.dialogs.form.as_mut() else { return false };
        match outcome {
            Ok(reply) => {
                // A plugin function that answers with a report has it shown in a dialog of its own, under its label.
                let mut said = None;
                if let Some(report) = reply.get("report") {
                    match report::parts(report) {
                        Ok((text, format)) => {
                            let title = engine::find(id).map_or(id, |c| t(c.label)).to_string();
                            self.open_report(title, &text, format);
                            return true;
                        }
                        // A report the dialog cannot read is said in the form, and the command's own reply is shown as ever.
                        Err(why) => said = Some(why),
                    }
                }
                let shown = serde_json::to_string_pretty(&reply).unwrap_or_default();
                (f.error, f.reply) = (said, Some(forms::cut(&shown, MAX_REPLY)));
                true
            }
            Err(refusal) => {
                (f.error, f.reply) = (Some(forms::cut(&refusal, MAX_REFUSAL)), None);
                false
            }
        }
    }

    /// Runs a command for a dialog: like `run`, but a refusal is the dialog's to say, not the status bar's, and the command's reply
    /// comes back. A command that replaces the project starts the view again, as Open does.
    pub(super) fn execute(&mut self, id: &str, params: &Value) -> Result<Value, String> {
        let reply = self.exec(id, params)?;
        self.message = None;
        if engine::REPLACES.contains(&id) {
            self.forget_old_project();
        }
        self.settle();
        Ok(reply)
    }
}

#[cfg(test)]
mod tests;
