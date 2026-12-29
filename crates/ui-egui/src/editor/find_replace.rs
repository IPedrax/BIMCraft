//! Find/Replace on a family's text, Annotate > Find/Replace: what to find, what to put in its
//! place, Match case and Match whole word only. Find All selects the texts it is found in; Replace All replaces it in every
//! text of the family, the dialog's whole visit one step of the history (`FamilyEditor::history`). What a text names in
//! braces (`{Width}`, a parameter) is never found nor changed. It has no key in a family yet: the project's FR is Filled Region.

use bimcraft_core::family::Label;
use bimcraft_core::text::find::replaced;
use egui::{Align, Context, Id as UiId, Layout, TextEdit};

use super::select_box::Picked;
use super::{FamilyEditor, Part};
use crate::lang::{t, tf};
use crate::popup::Modal;

/// Find/Replace, open: what is typed and ticked.
#[derive(Clone, Debug, Default)]
pub(crate) struct FindReplace {
    find: String,
    with: String,
    case: bool,
    whole: bool,
}

/// What a press of the dialog's buttons said, for the status bar.
pub(crate) struct Said {
    pub(crate) text: String,
    pub(crate) error: bool,
}

impl FamilyEditor {
    /// Find/Replace opened, empty.
    pub(crate) fn open_find_replace(&mut self) {
        self.find_replace = Some(FindReplace::default());
    }

    /// Whether Find/Replace is open.
    pub(crate) fn finding(&self) -> bool {
        self.find_replace.is_some()
    }

    /// Find/Replace, while it is open: what its buttons did, for the status bar.
    pub(crate) fn find_replace_dialog(&mut self, ctx: &Context) -> Option<Said> {
        let mut d = self.find_replace.take()?;
        let (mut find_all, mut replace_all, mut close) = (false, false, false);
        let r = Modal::new(UiId::unique("family-find-replace"), t("Find/Replace")).icon(crate::icons::Icon::Search).width(380.0).show(
            ctx,
            |ui| {
                crate::popup::body(ui, |ui| {
                    egui::Grid::new("family-find-replace-grid").num_columns(2).show(ui, |ui| {
                        for (label, field) in [(t("Find:"), &mut d.find), (t("Replace with:"), &mut d.with)] {
                            let name = ui.label(label);
                            ui.add(TextEdit::singleline(field).desired_width(240.0)).labelled_by(name.id);
                            ui.end_row();
                        }
                    });
                    ui.checkbox(&mut d.case, t("Match case"));
                    ui.checkbox(&mut d.whole, t("Match whole word only"));
                    ui.label(egui::RichText::new(t("In the family's text; what is in braces, a parameter, is left as it is.")).small());
                });
                crate::popup::footer(ui, |ui| {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        close = ui.button(t("Close")).clicked();
                        replace_all = ui.button(t("Replace All")).clicked();
                        find_all = ui.button(t("Find All")).clicked();
                    });
                });
            },
        );
        let mut said = None;
        // A brace in what goes in would name a parameter, or leave one open that hides the rest of the text from later finds.
        if replace_all && (d.with.contains('{') || d.with.contains('}')) {
            said = Some(Said {
                text: t("Find/Replace: what replaces it can't hold { or }, which name a parameter.").to_string(),
                error: true,
            });
            replace_all = false;
        }
        if find_all || replace_all {
            let found: Vec<usize> = self
                .symbols
                .iter()
                .enumerate()
                .filter(|(_, s)| {
                    let said = if s.parts.is_empty() { s.value.clone() } else { Label::parts_value(&s.parts) };
                    s.part == Part::Text && replaced(&said, &d.find, "", d.case, d.whole).1 > 0
                })
                .map(|(i, _)| i)
                .collect();
            let n = if replace_all {
                let mut n = 0;
                for i in &found {
                    if let Some(s) = self.symbols.get_mut(*i) {
                        // A label's words are its parts' prefixes and suffixes, which its `value` says: replaced there and
                        // read back as parts (braces are never touched, so its parameters stay).
                        let said = if s.parts.is_empty() { s.value.clone() } else { Label::parts_value(&s.parts) };
                        let (text, k) = replaced(&said, &d.find, &d.with, d.case, d.whole);
                        if !s.parts.is_empty() {
                            s.parts = Label::parts_of(&text).unwrap_or_default();
                        }
                        s.value = text;
                        n += k;
                    }
                }
                n
            } else {
                let picked: Vec<Picked> = found.iter().map(|i| Picked::Symbol(*i)).collect();
                self.selection.apply(&picked, super::select_box::How::Replace);
                found.len()
            };
            said = Some(if found.is_empty() {
                Said { text: tf("Find/Replace: \"{}\" is in none of the family's text", &[&d.find]), error: true }
            } else if replace_all {
                Said { text: tf("Find/Replace: {} replaced", &[&n.to_string()]), error: false }
            } else {
                Said { text: tf("Find/Replace: found in {} texts, selected", &[&n.to_string()]), error: false }
            });
        }
        if !(close || r.should_close()) {
            self.find_replace = Some(d);
        }
        said
    }
}
