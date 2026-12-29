//! The discipline dialogs' slice of `App` (`discipline.rs` has the dialogs as data, `ui/discipline.rs` draws them): opening one on the
//! project, the boxes typed in, the list that is open, and a press, which a dialog answers through `App` as its `Host`. The dialog is taken
//! out of `Dialogs` while it works, so it may run commands (which need all of `App`) and is put back unless it asked to close.

use std::path::PathBuf;
use std::time::Duration;

use bimcraft_core::bridge;
use bimcraft_core::engine::Mark;
use bimcraft_core::ids::Id;
use bimcraft_core::model::{Element, Model};
use serde_json::Value;

use super::App;
use crate::discipline::{Discipline, Host, Kind, Outcome, report};

/// A discipline dialog open, and the list of it that is open.
pub struct Open {
    pub dialog: Box<dyn Discipline>,
    pub open: Option<usize>,
}

impl Host for App {
    fn model(&self) -> &Model {
        &self.session.model
    }

    fn selection(&self) -> &[Id] {
        &self.selection
    }

    fn say(&mut self, text: String) {
        self.message = Some(text);
    }

    fn execute(&mut self, name: &str, params: &Value) -> Result<Value, String> {
        App::execute(self, name, params)
    }

    fn batch(&mut self, label: &str, commands: &[(&'static str, Value)]) -> Result<Vec<Value>, String> {
        let made = self.exec_batch(label, commands);
        if made.is_ok() {
            self.message = None;
            self.settle();
        }
        made
    }

    fn snaps_in_force(&self) -> bimcraft_core::snap::Snaps {
        self.snapper.snaps
    }

    fn put_snaps(&mut self, snaps: bimcraft_core::snap::Snaps) {
        self.snapper.snaps = snaps;
        self.reland();
    }

    fn grid_snapping_in_force(&self) -> bool {
        self.snapper.grid_snapping
    }

    fn put_grid_snapping(&mut self, on: bool) {
        self.snapper.grid_snapping = on;
        self.reland();
    }

    fn keep_selected(&mut self, ids: Vec<Id>) {
        self.select(ids);
    }

    fn show_plan_extent(&mut self, level: Id, extent: [[f64; 2]; 2]) {
        App::show_plan_extent(self, level, extent);
    }

    fn plan_shown(&self) -> Option<Id> {
        self.underlay_target()
    }

    fn open_form(&mut self, command: &'static str) {
        // The dialog is out of `Dialogs` while it presses, so the form is the only one left, and the dialog closes after it.
        self.open_command(command);
    }

    fn poll_run(&mut self, run: &mut bimcraft_pyaddins::Run) -> Vec<bimcraft_pyaddins::Event> {
        // How many of a script's requests a frame answers.
        const PER_FRAME: usize = 64;
        let session = &mut self.session;
        let events = run.poll(&mut |q| bridge::run(session, q, bridge::Access::Edit), PER_FRAME, Duration::ZERO);
        if !events.is_empty() {
            self.settle();
        }
        events
    }

    fn undo_mark(&mut self) -> Mark {
        self.session.mark()
    }

    fn squash(&mut self, mark: &Mark, label: &'static str) {
        self.session.squash(mark, label);
        self.settle();
    }

    fn select_ids(&mut self, ids: Vec<Id>) {
        let ids: Vec<Id> = ids.into_iter().filter(|id| self.session.model.elements.contains_key(*id)).collect();
        self.select(ids);
    }

    fn plugins(&self) -> &bimcraft_plugin::Plugins {
        &self.plugin_host
    }

    fn plugins_set_enabled(&mut self, id: &str, enabled: bool) -> Result<(), String> {
        self.plugin_host.set_enabled(id, enabled)?;
        self.plugins_changed();
        Ok(())
    }

    fn plugins_permit(&mut self, id: &str, permission: &str, granted: bool) -> Result<(), String> {
        self.plugin_host.set_permission(id, permission, granted)?;
        self.plugins_changed();
        Ok(())
    }

    fn plugins_refresh(&mut self) {
        self.plugin_host.refresh();
        self.plugins_changed();
    }

    fn show_made(&mut self, id: Id) {
        use crate::views::ViewKind;
        let m = &self.session.model;
        let kind = match m.elements.get(id) {
            Some(Element::Sheet(_)) => ViewKind::Sheet(id),
            Some(Element::Section(_) | Element::Elevation(_) | Element::DetailView(_)) => ViewKind::Section(id),
            Some(Element::View3D(_)) => ViewKind::View3D(Some(id)),
            Some(Element::Schedule(_) | Element::PanelSchedule(_) | Element::RebarDetail(_)) => ViewKind::Table(id),
            _ => return,
        };
        self.open_view(kind);
    }

    fn kept_texts(&self, key: &str) -> Option<Vec<String>> {
        self.dialog_memory.get(key).cloned()
    }

    fn keep_texts(&mut self, key: &str, texts: Vec<String>) {
        // The most keys, boxes and characters kept: what a dialog keeps is bounded, though what is typed is hostile.
        const MOST_KEYS: usize = 32;
        const MOST_BOXES: usize = 400;
        const MOST_CHARS: usize = 400;
        if (self.dialog_memory.len() >= MOST_KEYS && !self.dialog_memory.contains_key(key)) || texts.len() > MOST_BOXES {
            return;
        }
        let texts = texts.into_iter().map(|t| t.chars().take(MOST_CHARS).collect()).collect();
        self.dialog_memory.insert(key.to_string(), texts);
    }

    fn pyaddin_buttons_changed(&mut self) {
        self.reload_pyaddin_buttons();
    }

    fn framing_boundary(&mut self, id: Id) {
        self.begin_outline(id, false);
    }

    fn framing_place(&mut self, system: Option<Id>, host: Option<Id>) {
        self.begin_place(system, host);
    }

    fn framing_members(&mut self, _system: Option<Id>, _host: Option<Id>) {
        self.open_discipline(Kind::FramingMembers);
    }

    fn framing_chose_rule(&mut self, rule: &str) {
        self.framing.frame_rule = Some(rule.to_string());
    }

    fn copy_text(&mut self, text: String) {
        self.clip_out = Some(text);
    }

    fn script_try(&mut self, text: &str) -> Result<Value, String> {
        self.session.script_dry_run(text)
    }

    fn script_run(&mut self, text: &str) -> Result<Vec<Value>, String> {
        let made = self.exec_script(text);
        if made.is_ok() {
            self.message = None;
            self.settle();
        }
        made
    }
}

impl App {
    /// Opens a discipline dialog on the project, the selection saying which host. Says why in the status bar when it cannot be opened.
    pub fn open_discipline(&mut self, kind: Kind) -> bool {
        let mut dialog = match kind.open(&self.session.model, &self.selection) {
            Ok(dialog) => dialog,
            Err(why) => {
                self.message = Some(why);
                return false;
            }
        };
        self.close_menu();
        self.dialogs.clear();
        // What the dialog shows at once is asked of the project.
        dialog.opened(self);
        self.dialogs.discipline = Some(Open { dialog, open: None });
        true
    }

    /// Opens View Range on the plan the palette is about (the palette's View Range row). False, and why in the status bar, when it is not one plan.
    pub fn open_view_range(&mut self) -> bool {
        match crate::discipline::viewrange::ViewRangeDialog::open(&self.session.model, &self.palette.panel.ids) {
            Ok(dialog) => {
                self.close_menu();
                self.dialogs.clear();
                self.dialogs.discipline = Some(Open { dialog: Box::new(dialog), open: None });
                true
            }
            Err(why) => {
                self.message = Some(why);
                false
            }
        }
    }

    /// Opens a plugin function's report: its text under the label of the button that ran it, in a dialog of its own.
    pub fn open_report(&mut self, title: String, text: &str, format: report::Format) {
        self.close_menu();
        self.dialogs.clear();
        self.dialogs.discipline = Some(Open { dialog: Box::new(report::Report::new(title, text, format)), open: None });
    }

    /// Every frame: what a running script said is taken in. True when the dialog changed, so the view runs again.
    pub fn discipline_tick(&mut self) -> bool {
        let Some(mut o) = self.discipline_take() else { return false };
        let changed = o.dialog.tick(self);
        self.discipline_put_back(o);
        changed
    }

    /// The dialog open, taken out of `Dialogs` to work: the project it works on is the one there is now, so a command of its own that replaces
    /// it (`forget_old_project`) is noticed when it goes back.
    fn discipline_take(&mut self) -> Option<Open> {
        self.discipline_stale = false;
        self.dialogs.discipline.take()
    }

    /// A dialog that worked while it was out of `Dialogs` goes back, unless it opened another meanwhile (a report, a form): the newer one
    /// stays; or unless the project was replaced meanwhile, for the ids it holds are the old project's and another project's begin at the
    /// same number. True when it went back.
    fn discipline_put_back(&mut self, o: Open) -> bool {
        if std::mem::take(&mut self.discipline_stale) || self.dialogs.any() {
            return false;
        }
        self.dialogs.discipline = Some(o);
        true
    }

    /// Whether the dialog open has something running, so frames keep coming.
    pub fn discipline_busy(&self) -> bool {
        self.dialogs.discipline.as_ref().is_some_and(|o| o.dialog.busy())
    }

    /// Opens or closes list `pick` of the open dialog.
    pub fn discipline_toggle(&mut self, pick: usize) {
        if let Some(o) = self.dialogs.discipline.as_mut() {
            o.open = if o.open == Some(pick) { None } else { Some(pick) };
        }
    }

    pub fn discipline_close_list(&mut self) {
        if let Some(o) = self.dialogs.discipline.as_mut() {
            o.open = None;
        }
    }

    /// Choice `option` of list `pick` taken.
    pub fn discipline_choose(&mut self, pick: usize, option: usize) {
        let Some(mut o) = self.discipline_take() else { return };
        o.open = None;
        o.dialog.choose(pick, option, self);
        self.discipline_put_back(o);
    }

    /// A button pressed: what the dialog does with it. True while the dialog is still open.
    pub fn discipline_press(&mut self, action: &str, arg: usize) -> bool {
        let Some(mut o) = self.discipline_take() else { return false };
        o.open = None;
        let outcome = o.dialog.press(action, arg, self);
        outcome == Outcome::Keep && self.discipline_put_back(o)
    }

    /// Enter (or the platform's submit chord) in a text area of the open dialog. True while the dialog is still open.
    pub fn discipline_submit(&mut self) -> bool {
        let Some(mut o) = self.discipline_take() else { return false };
        o.open = None;
        let outcome = o.dialog.submit(self);
        outcome == Outcome::Keep && self.discipline_put_back(o)
    }

    /// A pointer's gesture on a drawn cell of the open dialog.
    pub fn discipline_gesture(&mut self, id: usize, gesture: crate::discipline::Gesture) {
        let Some(mut o) = self.dialogs.discipline.take() else { return };
        o.dialog.gesture(id, gesture, self);
        self.discipline_put_back(o);
    }

    /// The system's Open dialog answered a cell that asked for a file to read.
    pub fn discipline_picked(&mut self, action: &str, arg: usize, path: PathBuf) -> bool {
        let Some(mut o) = self.discipline_take() else { return false };
        let outcome = o.dialog.picked(action, arg, path, self);
        outcome == Outcome::Keep && self.discipline_put_back(o)
    }

    /// The system's dialog answered a button that asked for a file.
    pub fn discipline_saved(&mut self, action: &str, path: PathBuf) -> bool {
        let Some(mut o) = self.discipline_take() else { return false };
        let outcome = o.dialog.saved(action, path, self);
        outcome == Outcome::Keep && self.discipline_put_back(o)
    }
}

#[cfg(test)]
#[path = "discipline_tests.rs"]
mod tests;
