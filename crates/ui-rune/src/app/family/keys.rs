//! The family document's own keys, while it is the window's: Ctrl+Z and Ctrl+Y or Ctrl+Shift+Z undo and redo its own history (never the
//! project's), Delete deletes what is selected, Escape drops the letters of a shortcut that wait, then lets the selection go. A plain letter
//! is a shortcut's (HH, HC, HI, IC, HR, ZF: `scene.rs`). With a question open the keys are its: Escape says no. Ctrl+S needs the window's
//! file dialog, so it is `ui/family/window.rs`'s.

use rune::{Key, KeyEvent};

use crate::app::App;

impl App {
    pub fn family_undo(&mut self) -> bool {
        self.families.active_doc_mut().is_some_and(|d| d.undo())
    }

    pub fn family_redo(&mut self) -> bool {
        self.families.active_doc_mut().is_some_and(|d| d.redo())
    }

    /// Delete: the selected forms and symbols of the document shown go, as one step.
    pub fn family_delete(&mut self) -> bool {
        let Some(doc) = self.families.active_doc_mut() else { return false };
        match doc.delete_selection() {
            Ok(done) => done,
            Err(why) => {
                self.message = Some(why);
                false
            }
        }
    }

    /// Escape: a handle held, a dimension tool in hand and Align's padlock (slice 7), then a drag or the tool in hand (slice 6) are given up
    /// first; else what is selected is let go. False when nothing was.
    pub fn family_escape(&mut self) -> bool {
        // A handle held, a dimension tool in hand and Align's padlock go first (slice 7), then a drag or the tool in hand (slice 6).
        if self.family_cancel_drag() || self.family_tools_escape() {
            return true;
        }
        match self.families.active_doc_mut() {
            Some(doc) if !doc.selection.is_empty() => {
                doc.selection.clear();
                true
            }
            _ => false,
        }
    }

    /// A key while a family document is the window's: true when it was taken.
    pub fn family_key(&mut self, key: &KeyEvent) -> bool {
        if self.families.asking.is_some() || self.families.closing.is_some() {
            if matches!(key.key, Key::Escape) {
                self.families.asking = None;
                self.families.closing = None;
            }
            return true;
        }
        // A project dialog opened from Manage is over the window: Escape closes it.
        if self.dialogs.any() {
            if matches!(key.key, Key::Escape) {
                self.close_dialogs();
                return true;
            }
            return false;
        }
        // With a dialog open the keys are its: Escape says no, the rest goes on to the box that has the focus.
        if self.family_dialog_open() {
            if matches!(key.key, Key::Escape) {
                self.family_dialog_close();
                return true;
            }
            return false;
        }
        // Associate Family Parameter (a row's "=") is open: Escape says no, the rest goes on to the box that has the focus.
        if self.family_assoc_active() {
            if matches!(key.key, Key::Escape) {
                self.family_assoc_cancel();
                return true;
            }
            return false;
        }
        // Slice 7's two dialogs (Create Parameter, "Constraints are not satisfied") are over the window as well: Escape closes them, and a
        // letter is the box's, never a shortcut's.
        if self.families.active_doc().is_some_and(|d| d.dims.creating.is_some() || d.dims.unsatisfied.is_some()) {
            if matches!(key.key, Key::Escape) {
                self.family_create_cancel();
                self.family_answer_unsatisfied(false);
                return true;
            }
            return false;
        }
        match (&key.key, key.mods.cmd, key.mods.shift) {
            (Key::Command('z'), true, false) => {
                self.family_undo();
            }
            (Key::Command('z'), true, true) | (Key::Command('y'), true, _) => {
                self.family_redo();
            }
            (Key::Delete, false, _) => {
                self.family_delete();
            }
            (Key::Escape, false, _) => return self.drop_typed() || self.family_escape(),
            // A letter or digit typed plainly, with no key held but Shift, is a shortcut's (HH, HC, HI, IC, HR, ZF).
            (Key::Text(text), false, _) if !key.mods.alt && !key.mods.ctrl && !key.mods.logo => {
                return match (text.chars().next(), text.chars().count()) {
                    (Some(c), 1) => self.family_type(c),
                    _ => false,
                };
            }
            _ => return false,
        }
        true
    }
}
