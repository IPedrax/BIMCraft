//! Create > Model by Code: a form whose shape its code makes from the family's parameters (`bimcraft_core::family::code`),
//! written in a window beside the view, which it leaves free: the code's lines numbered and coloured, the family's parameters
//! to put in where the cursor is, Save, which builds every type with it (refused, the draft as it was, the error and its line
//! said) and puts it in the view as one step of the history, and Close, which asks before it drops what isn't saved.

use super::*;
use bimcraft_core::family::code;
use bimcraft_core::ids::Guid;
use egui::text::{LayoutJob, TextFormat};
use egui::{FontId, ScrollArea, TextStyle};

/// The code window, open on a form of the draft or on a new one that Save adds.
#[derive(Clone)]
pub(crate) struct CodeWindow {
    /// The form's GUID: the one it is the code of, found again wherever it stands in the list; or a new form's, given now.
    guid: Guid,
    /// A new form is a void.
    void: bool,
    /// What is typed.
    pub(crate) text: String,
    /// What was last saved (or opened): Close asks before it drops what differs.
    saved: String,
    /// What Save said, and whether it was an error.
    said: Option<(String, bool)>,
    /// Where the cursor was, a character's index: where a parameter clicked goes in.
    cursor: Option<usize>,
    /// Close was asked with what is typed not saved.
    confirm: bool,
}

impl CodeWindow {
    /// The cursor put at character `at`, as a click in the code puts it.
    #[cfg(test)]
    pub(crate) fn set_cursor(&mut self, at: usize) {
        self.cursor = Some(at);
    }
}

/// What Save or Close did, for the tests.
#[cfg(test)]
pub(crate) fn said(w: &CodeWindow) -> Option<&(String, bool)> {
    w.said.as_ref()
}

impl FamilyEditor {
    /// The code window on form `i`, a Model by Code form (Edit Code, a double click, the browser's Edit).
    pub(crate) fn open_code(&mut self, i: usize) {
        let Some(f) = self.forms.get(i) else { return };
        let text = f.original.code.clone();
        self.code = Some(Box::new(CodeWindow {
            guid: f.original.guid,
            void: f.void,
            saved: text.clone(),
            text,
            said: None,
            cursor: None,
            confirm: false,
        }));
    }

    /// Create > Model by Code (a void with `void`): the window on a new form, its code to begin with a box from the family's
    /// lengths; nothing is added until Save.
    pub(crate) fn new_code(&mut self, void: bool) {
        self.views.modify = None;
        let parameters: Vec<Parameter> = self.params.iter().filter_map(|p| p.parameter().ok()).collect();
        let text = code::starter(&parameters);
        self.code =
            Some(Box::new(CodeWindow { guid: Guid::new(), void, saved: String::new(), text, said: None, cursor: None, confirm: false }));
    }

    /// The code window's code, if it is open.
    #[cfg(test)]
    pub(crate) fn code_window(&self) -> Option<&CodeWindow> {
        self.code.as_deref()
    }

    /// Save: the form given the code typed (added, for a new one) and every type built with it; refused, the draft stays as
    /// it was. What each type makes, or why not.
    pub(crate) fn save_code(&mut self) -> Result<String, String> {
        let Some(w) = self.code.as_ref() else { return Err(t("The code window is closed.").to_string()) };
        if w.text.trim().is_empty() {
            return Err(t("Write the code that makes the form first.").to_string());
        }
        let at = self.forms.iter().position(|f| f.original.guid == w.guid);
        let mut form = match at {
            Some(i) => self.forms[i].form()?,
            None => Form { guid: w.guid, void: w.void, ..Form::default() },
        };
        form.code = w.text.clone();
        let made = FormText::of(&form);
        let kept = self.forms.clone();
        let i = match at {
            Some(i) => {
                self.forms[i] = FormText { tag: self.forms[i].tag, ..made };
                i
            }
            None => {
                self.forms.push(made);
                self.forms.len() - 1
            }
        };
        match self.code_report(i) {
            Ok(said) => {
                if at.is_none() {
                    self.select_only_form(i);
                }
                Ok(said)
            }
            Err(e) => {
                self.forms = kept;
                Err(e)
            }
        }
    }

    /// What form `i`'s code makes for each of the family's types, a line each, and what it printed for the type previewed;
    /// the first type it fails for refuses it.
    fn code_report(&self, i: usize) -> Result<String, String> {
        let f = self.family()?;
        let mut names: Vec<String> = f.types.keys().cloned().collect();
        if names.is_empty() {
            names.push(String::new());
        }
        let shown = self.types.get(self.picked).map(|(n, _)| n.clone()).unwrap_or_default();
        let (mut lines, mut printed) = (Vec::new(), Vec::new());
        let mine = format!("form {}:", i + 1);
        for name in &names {
            let who = if name.is_empty() { t("The family").to_string() } else { tf("Type {}", &[name]) };
            let values = f.values(name, &BTreeMap::new()).map_err(|e| format!("{who}: {e}"))?;
            let (made, _) = f.run_code(i, &values).map_err(|e| format!("{who}: {e}"))?;
            if let Err(e) = f.pieces(&values)
                && e.contains(&mine)
            {
                return Err(format!("{who}: {e}"));
            }
            let triangles: usize = made.bodies.iter().map(|b| b.tris.len()).sum();
            let n = made.bodies.len().to_string();
            let what = if made.surfaces {
                tf("{} surfaces, {} triangles", &[&n, &triangles.to_string()])
            } else {
                tf("{} solids, {} triangles", &[&n, &triangles.to_string()])
            };
            lines.push(format!("{who}: {what}"));
            if *name == shown || (names.len() == 1) {
                printed = made.printed;
            }
        }
        lines.extend(printed);
        Ok(lines.join("\n"))
    }

    /// The code window, while it is open.
    pub(crate) fn code_dialog(&mut self, ctx: &Context) {
        let Some(mut w) = self.code.take() else { return };
        let names: Vec<String> = self.params.iter().map(|p| p.name.trim().to_string()).filter(|n| !n.is_empty()).collect();
        let (mut save, mut close, mut discard) = (false, false, false);
        let title = if self.forms.iter().any(|f| f.original.guid == w.guid) { t("Model by Code") } else { t("New Model by Code") };
        let error_line = w.said.as_ref().filter(|(_, e)| *e).and_then(|(s, _)| line_named(s));
        let edit_id = egui::Id::unique("model-by-code-edit");
        egui::Window::new(title)
            .id(egui::Id::unique("model-by-code"))
            // Below the ribbon and past the palette on the left, over the view's side rather than the tabs and the tools.
            .default_pos(ctx.content_rect().left_top() + vec2(300.0, 190.0))
            .default_size(vec2(640.0, 520.0))
            .min_size(vec2(360.0, 260.0))
            .resizable(true)
            .collapsible(false)
            .show(ctx, |ui| {
                // The family's parameters, each put in where the cursor was.
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(t("Parameters:")).color(pal().muted));
                    for n in &names {
                        let reading = code::reading(n);
                        if ui.small_button(n).on_hover_text(&reading).clicked() {
                            let at = w.cursor.unwrap_or(w.text.chars().count()).min(w.text.chars().count());
                            let byte = w.text.char_indices().nth(at).map_or(w.text.len(), |(b, _)| b);
                            w.text.insert_str(byte, &reading);
                            // The cursor after what went in, and the keys back on the code, for the next to go after it.
                            let to = at + reading.chars().count();
                            w.cursor = Some(to);
                            if let Some(mut state) = egui::text_edit::TextEditState::load(ui.ctx(), edit_id) {
                                state.cursor.set_char_range(Some(egui::text::CCursorRange::one(egui::text::CCursor::new(to))));
                                state.store(ui.ctx(), edit_id);
                            }
                            ui.ctx().memory_mut(|m| m.request_focus(edit_id));
                        }
                    }
                });
                ui.separator();
                let footer = 64.0 + if w.said.is_some() { 60.0 } else { 0.0 };
                let room = (ui.available_height() - footer).max(80.0);
                ScrollArea::both().id_salt("model-by-code-text").max_height(room).auto_shrink([false, false]).show(ui, |ui| {
                    ui.horizontal_top(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        let font = TextStyle::Monospace.resolve(ui.style());
                        let count = w.text.split('\n').count().max(1);
                        ui.vertical(|ui| {
                            ui.add_space(2.0);
                            ui.add(egui::Label::new(gutter(count, error_line, &font)).selectable(false));
                        });
                        let mut layouter = |ui: &Ui, text: &dyn egui::TextBuffer, _wrap: f32| {
                            let job = highlight(text.as_str(), &font);
                            ui.fonts_mut(|f| f.layout_job(job))
                        };
                        let edit = egui::TextEdit::multiline(&mut w.text)
                            .id(edit_id)
                            .code_editor()
                            .margin(egui::Margin::symmetric(4, 2))
                            .desired_width(f32::INFINITY)
                            .desired_rows(16)
                            .lock_focus(true)
                            .layouter(&mut layouter)
                            .show(ui);
                        if let Some(r) = edit.cursor_range {
                            w.cursor = Some(r.primary.index.0);
                        }
                        if edit.response.response.changed() {
                            w.confirm = false;
                        }
                    });
                });
                if let Some((text, error)) = &w.said {
                    ui.add_space(4.0);
                    let rich = RichText::new(text.as_str());
                    ScrollArea::vertical().id_salt("model-by-code-said").max_height(56.0).show(ui, |ui| {
                        ui.add(egui::Label::new(if *error { rich.color(pal().error) } else { rich.color(pal().muted) }).wrap());
                    });
                }
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    if w.confirm {
                        ui.label(RichText::new(t("The code isn't saved.")).color(pal().error));
                        discard = ui.button(t("Close Without Saving")).clicked();
                        if ui.button(t("Keep Editing")).clicked() {
                            w.confirm = false;
                        }
                    } else {
                        save = ui.button(t("Save")).clicked();
                        close = ui.button(t("Close")).clicked();
                        ui.label(
                            RichText::new(t("Lengths in mm, angles in degrees; the last line is the form.")).small().color(pal().muted),
                        );
                    }
                });
            });
        self.code = Some(w);
        if save {
            let said = self.save_code();
            if let Some(w) = self.code.as_mut() {
                match said {
                    Ok(s) => {
                        w.saved = w.text.clone();
                        w.said = Some((s, false));
                    }
                    Err(e) => w.said = Some((e, true)),
                }
            }
        }
        if close {
            match self.code.as_mut() {
                Some(w) if w.text != w.saved => w.confirm = true,
                _ => self.code = None,
            }
        }
        if discard {
            self.code = None;
        }
    }
}

/// The line an error names (`line 4, column 9: ...`, `form 1: its code, line 4`), if one.
fn line_named(said: &str) -> Option<usize> {
    let at = said.find("line ")? + "line ".len();
    let digits: String = said[at..].chars().take_while(char::is_ascii_digit).collect();
    digits.parse().ok()
}

/// The numbers of `count` lines, right-aligned, the one an error names in the error's colour.
fn gutter(count: usize, error: Option<usize>, font: &FontId) -> LayoutJob {
    let width = count.to_string().len();
    let mut job = LayoutJob::default();
    for n in 1..=count {
        let colour = if Some(n) == error { pal().error } else { pal().muted };
        let end = if n < count { "\n" } else { "" };
        job.append(&format!("{n:>width$}{end}"), 0.0, TextFormat::simple(font.clone(), colour));
    }
    job
}

/// The words Rhai keeps for itself.
const KEYWORDS: [&str; 16] =
    ["let", "const", "fn", "if", "else", "for", "in", "while", "loop", "do", "until", "return", "break", "continue", "true", "false"];

/// `code` coloured as code reads: comments, text, numbers, keywords and the parameters it reads; one line a row, never
/// wrapped, so the numbers beside it stay with their lines.
fn highlight(code: &str, font: &FontId) -> LayoutJob {
    let p = pal();
    let (plain, comment, text, number, keyword, param) = (
        p.text,
        p.muted,
        Color32::from_rgb(0xc0, 0x6a, 0x2b),
        Color32::from_rgb(0x2b, 0x8a, 0x7e),
        p.accent,
        Color32::from_rgb(0x8a, 0x5c, 0xc8),
    );
    let mut job = LayoutJob::default();
    job.wrap.max_width = f32::INFINITY;
    let mut add = |s: &str, c: Color32| job.append(s, 0.0, TextFormat::simple(font.clone(), c));
    let b = code.as_bytes();
    let mut i = 0;
    while i < b.len() {
        let rest = &code[i..];
        let (len, colour) = if rest.starts_with("//") {
            (rest.find('\n').unwrap_or(rest.len()), comment)
        } else if rest.starts_with("/*") {
            (rest.find("*/").map_or(rest.len(), |e| e + 2), comment)
        } else if b[i] == b'"' || b[i] == b'`' || b[i] == b'\'' {
            let q = b[i];
            let mut j = i + 1;
            while j < b.len() && b[j] != q && b[j] != b'\n' {
                j += if b[j] == b'\\' { 2 } else { 1 };
            }
            ((j + 1).min(b.len()) - i, text)
        } else if b[i].is_ascii_digit() {
            let n = rest.find(|c: char| !(c.is_ascii_alphanumeric() || c == '.' || c == '_')).unwrap_or(rest.len());
            (n, number)
        } else if b[i].is_ascii_alphabetic() || b[i] == b'_' {
            let n = rest.find(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).unwrap_or(rest.len());
            let word = &rest[..n];
            let before = code[..i].chars().next_back();
            // `p` itself before `.` or `[`, and the name after `p.`: a parameter read.
            let reads = word == "p" && before != Some('.') && rest[n..].starts_with(['.', '[']);
            let read =
                before == Some('.') && code[..i].ends_with("p.") && !code[..i - 2].ends_with(|c: char| c.is_alphanumeric() || c == '_');
            let colour = if KEYWORDS.contains(&word) {
                keyword
            } else if reads || read {
                param
            } else {
                plain
            };
            (n, colour)
        } else {
            (rest.chars().next().map_or(1, char::len_utf8), plain)
        };
        let len = len.max(1);
        // Never mid-character: a run ends on a character's boundary.
        let mut end = (i + len).min(code.len());
        while !code.is_char_boundary(end) {
            end += 1;
        }
        add(&code[i..end], colour);
        i = end;
    }
    job
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_line_an_error_names_is_read() {
        assert_eq!(line_named("Type A: line 12, column 3: no"), Some(12));
        assert_eq!(line_named("form 1: its code, line 4: `X`"), Some(4));
        assert_eq!(line_named("nothing"), None);
    }

    #[test]
    fn highlighting_keeps_every_character_once() {
        let font = FontId::monospace(12.0);
        for code in ["let w = p.Width; // é\n\"a\\\"b\" 1.5e3 p[\"x y\"]", "/* open", "\"open", "é", "", "p.", "x.p.y"] {
            assert_eq!(highlight(code, &font).text, code);
        }
    }
}
