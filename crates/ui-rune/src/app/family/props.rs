//! The family window's Properties palette and browser on `App` (slice 4; the rows and patches are `family/props/`, the widgets
//! `ui/family/panel/`): the panel and the boxes of its text rows kept up to date (`sync_family_props`, which `poll_families` calls every
//! frame), what an edit of a row does (one `family` command on the draft, whose refusal is said in the palette and the status bar), the
//! lists that open in place, Associate Family Parameter, and what the browser's rows do (select, Move Up, Move Down, Delete).

use std::sync::Arc;

use rune::TextEdit;

use crate::app::App;
use crate::family::dialogs::Kind;
use crate::family::props::associate::{self, Associating};
use crate::family::props::{Ctx, Edit, Editor, Field, Press, Props, Tie, browser, patch};
use crate::family::ribbon;
use crate::family::select::Picked;

#[cfg(test)]
mod tests;

impl App {
    /// The palette, its boxes and the ribbon's contextual tab made again when what they are made from changed. True when something on
    /// screen did, so the window comes back.
    pub fn sync_family_props(&mut self) -> bool {
        let project = Arc::clone(&self.session.model);
        let Some(doc) = self.families.active_doc_mut() else { return false };
        let made = Props::sync(doc, &project);
        let before = (doc.ribbon.tab, doc.ribbon.seen);
        let now = ribbon::context(doc);
        doc.ribbon.follow(now);
        made || before != (doc.ribbon.tab, doc.ribbon.seen)
    }

    /// An edit of a row, as one `family` command on the draft; a refusal (the core's words, or why the edit means nothing) is said in the
    /// palette and the status bar and changes nothing. True when the draft took it.
    fn family_prop_apply(&mut self, field: &Field, edit: Edit) -> bool {
        let project = Arc::clone(&self.session.model);
        let Some(doc) = self.families.active_doc_mut() else { return false };
        let result = patch(doc, &project, field, edit).and_then(|made| doc.edit(made));
        match result {
            Ok(_) => {
                doc.props.refusal = None;
                doc.props.open = None;
                self.message = None;
                self.sync_family_props();
                true
            }
            Err(why) => {
                doc.props.refusal = Some(why.clone());
                self.message = Some(why);
                false
            }
        }
    }

    /// The text typed into box `i` goes to the draft, if it is not what the row already shows.
    pub fn family_prop_commit(&mut self, i: usize) -> bool {
        let Some(doc) = self.families.active_doc() else { return false };
        let Some(typed) = doc.props.fields.get(i) else { return false };
        let (key, text, shown) = (typed.key.clone(), typed.edit.text.clone(), typed.shown.clone());
        if text.trim() == shown.trim() {
            return false;
        }
        let field = doc.props.panel.row(&key).and_then(|r| match &r.editor {
            Editor::Text(f) => Some(f.clone()),
            _ => None,
        });
        match field {
            Some(field) => self.family_prop_apply(&field, Edit::Text(&text)),
            None => false,
        }
    }

    /// A tick of `field` set to `on`.
    pub fn family_prop_check(&mut self, field: &Field, on: bool) -> bool {
        self.family_prop_apply(field, Edit::Check(on))
    }

    /// Option `option` of the list of `field` picked: its list closes.
    pub fn family_prop_choose(&mut self, field: &Field, option: usize) -> bool {
        self.family_prop_apply(field, Edit::Choice(option))
    }

    /// Opens the list of row `key`, or closes it when it is the one open.
    pub fn family_prop_open(&mut self, key: &str) {
        if let Some(doc) = self.families.active_doc_mut() {
            doc.props.open = if doc.props.open.as_deref() == Some(key) { None } else { Some(key.to_string()) };
        }
    }

    /// Folds a group, or opens it again.
    pub fn family_prop_fold(&mut self, group: &str) {
        if let Some(doc) = self.families.active_doc_mut()
            && !doc.props.folded.remove(group)
        {
            doc.props.folded.insert(group.to_string());
        }
    }

    /// A button of a row: it opens the dialog of the document it names, for what is selected.
    pub fn family_prop_press(&mut self, press: Press) -> bool {
        match press {
            Press::Visibility => self.open_family_dialog(Kind::Visibility),
        }
    }

    /// The box `i` of the palette (a stale handler's goes to a box nobody reads).
    pub fn family_prop_edit(&mut self, i: usize) -> &mut TextEdit {
        let shown = self.families.active_doc_mut().and_then(|d| d.props.fields.get_mut(i)).map(|f| &mut f.edit);
        match shown {
            Some(edit) => edit,
            None => &mut self.dialogs.scratch,
        }
    }

    /// Associate Family Parameter opened on the row of `tie`, which `label` names.
    pub fn family_assoc_open(&mut self, tie: &Tie, label: &str) {
        let project = Arc::clone(&self.session.model);
        let Some(doc) = self.families.active_doc_mut() else { return };
        let Some(family) = doc.family() else { return };
        let Some(one) = doc.selection.only() else { return };
        let opened = Associating::open(&Ctx::new(doc, family, &project), one, tie, label);
        doc.props.associating = Some(opened);
    }

    /// Whether Associate Family Parameter is open on the document shown: its keys are its.
    pub fn family_assoc_active(&self) -> bool {
        self.families.active_doc().is_some_and(|d| d.props.associating.is_some())
    }

    /// The parameter picked in the list, or `<None>`.
    pub fn family_assoc_choose(&mut self, which: Option<String>) {
        if let Some(a) = self.families.active_doc_mut().and_then(|d| d.props.associating.as_mut()) {
            a.chosen = which;
            a.error = None;
        }
    }

    /// New Parameter: the page that asks the new parameter's name.
    pub fn family_assoc_new(&mut self) {
        if let Some(a) = self.families.active_doc_mut().and_then(|d| d.props.associating.as_mut()) {
            a.new = Some(false);
            a.name = TextEdit::new("");
            a.error = None;
        }
    }

    /// On New Parameter's page: whether each instance has its own parameter (else the type).
    pub fn family_assoc_instance(&mut self, instance: bool) {
        if let Some(a) = self.families.active_doc_mut().and_then(|d| d.props.associating.as_mut()).filter(|a| a.new.is_some()) {
            a.new = Some(instance);
        }
    }

    /// The new parameter's name box.
    pub fn family_assoc_name(&mut self) -> &mut TextEdit {
        let shown = self.families.active_doc_mut().and_then(|d| d.props.associating.as_mut()).map(|a| &mut a.name);
        match shown {
            Some(edit) => edit,
            None => &mut self.dialogs.scratch,
        }
    }

    /// OK: the row is tied (or untied), a new parameter added with it. A refusal is said in the dialog, which stays open.
    pub fn family_assoc_ok(&mut self) -> bool {
        let project = Arc::clone(&self.session.model);
        let Some(doc) = self.families.active_doc_mut() else { return false };
        let Some(asked) = doc.props.associating.take() else { return false };
        match associate::ok(doc, &project, &asked).and_then(|made| doc.edit(made)) {
            Ok(_) => {
                self.message = None;
                self.sync_family_props();
                true
            }
            Err(why) => {
                doc.props.associating = Some(Associating { error: Some(why), ..asked });
                false
            }
        }
    }

    /// Cancel, or Escape: New Parameter's page goes back to the list, the list closes.
    pub fn family_assoc_cancel(&mut self) -> bool {
        let Some(doc) = self.families.active_doc_mut() else { return false };
        let Some(a) = doc.props.associating.as_mut() else { return false };
        if a.new.is_some() {
            a.new = None;
            a.error = None;
        } else {
            doc.props.associating = None;
        }
        true
    }

    /// A row of the browser clicked: it alone is selected, so Properties show it.
    pub fn family_browse(&mut self, p: Picked) {
        if let Some(doc) = self.families.active_doc_mut() {
            browser::select(doc, p);
        }
        self.sync_family_props();
    }

    /// Move Up (`by` -1) or Move Down (1) on the form selected alone.
    pub fn family_browse_move(&mut self, by: isize) -> bool {
        let Some(doc) = self.families.active_doc_mut() else { return false };
        let Some(Picked::Form(i)) = doc.selection.only() else { return false };
        let result = browser::move_form(doc, i, by);
        self.family_browse_done(result)
    }

    /// Delete on the form, symbol, connector or nested instance selected alone.
    pub fn family_browse_delete(&mut self) -> bool {
        let Some(doc) = self.families.active_doc_mut() else { return false };
        let Some(one) = doc.selection.only() else { return false };
        let result = browser::delete(doc, one);
        self.family_browse_done(result)
    }

    /// What the browser's menu did: said in the status bar when the draft refused it.
    fn family_browse_done(&mut self, result: Result<bool, String>) -> bool {
        let done = match result {
            Ok(done) => done,
            Err(why) => {
                self.message = Some(why);
                false
            }
        };
        self.sync_family_props();
        done
    }
}
