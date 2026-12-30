//! Annotate > Spelling: the words typed in the project that no dictionary holds (the core's `check_spelling`), what each may have
//! meant, and Change, Change All, Ignore and Add to Dictionary. It stays open beside the drawing, as Find/Replace does.

use std::collections::BTreeSet;
use std::sync::{Arc, Weak};

use bimcraft_core::model::{Id, Model};
use bimcraft_core::text::find::{self, Hit, Query};
use bimcraft_core::text::spell::{self, English};
use bimcraft_i18n::msg;
use egui::{Align, Context, Grid, Id as UiId, Layout, Pos2, RichText, ScrollArea, TextEdit};
use serde_json::json;

use crate::BimApp;
use crate::find_replace::{FIELD, WIDTH, Where, beside, options, replaced, where_row, words_round};
use crate::lang::{t, tf};
use crate::popup::Modal;
use crate::style::pal;

/// The words found and how often each is there, after what they were looked up in: a project, where and which English.
type Found = (Weak<Model>, Query, English, Vec<(String, usize)>);

/// Spelling, open.
pub(crate) struct Spelling {
    place: Where,
    selection: BTreeSet<Id>,
    english: English,
    /// Taken as right until it closes.
    ignored: BTreeSet<String>,
    /// The words found last, of which project and by what: looked up again only when one of them changes.
    found: Option<Found>,
    /// The word picked, where it is and what it may have meant.
    pub(crate) word: Option<String>,
    texts: Vec<Hit>,
    near: Vec<String>,
    with: String,
    /// What the last change left in groups.
    left: Option<String>,
    at: Option<Pos2>,
}

fn name(english: English) -> &'static str {
    match english {
        English::American => msg!("American"),
        English::British => msg!("British"),
        English::Both => msg!("American or British"),
    }
}

impl Spelling {
    fn query(&self, view: Option<Id>, word: &str) -> Query {
        Query {
            find: word.to_string(),
            case: true,
            whole: true,
            view: view.filter(|_| self.place == Where::View),
            ids: (self.place == Where::Selection).then(|| self.selection.clone()),
            ..Query::default()
        }
    }

    /// The words looked up again where something changed, and one of them picked.
    fn look(&mut self, m: &Arc<Model>, view: Option<Id>) {
        let q = self.query(view, "");
        let same = |(of, was, english, _): &Found| of.ptr_eq(&Arc::downgrade(m)) && *was == q && *english == self.english;
        if self.found.as_ref().is_some_and(same) {
            return;
        }
        let words = spell::misspelled(m, &q, self.english);
        self.found = Some((Arc::downgrade(m), q, self.english, words));
        let was = self.word.take();
        let next = was.filter(|w| self.words().any(|(x, _)| x == w)).or_else(|| self.words().next().map(|(w, _)| w.clone()));
        self.pick(m, view, next);
    }

    fn words(&self) -> impl Iterator<Item = &(String, usize)> {
        self.found.iter().flat_map(|(.., words)| words).filter(|(w, _)| !self.ignored.contains(w))
    }

    fn pick(&mut self, m: &Model, view: Option<Id>, word: Option<String>) {
        self.near = word.as_ref().map_or_else(Vec::new, |w| spell::suggest(w, self.english));
        self.with = self.near.first().or(word.as_ref()).cloned().unwrap_or_default();
        self.texts = word.as_ref().map_or_else(Vec::new, |w| find::hits(m, &self.query(view, w)));
        self.word = word;
    }
}

impl BimApp {
    pub(crate) fn open_spelling(&mut self) {
        // It stands where Find/Replace does.
        self.find_replace = None;
        self.spelling = Some(Spelling {
            place: Where::Project,
            selection: BTreeSet::new(),
            english: English::of(&self.session.model).unwrap_or(English::Both),
            ignored: BTreeSet::new(),
            found: None,
            word: None,
            texts: Vec::new(),
            near: Vec::new(),
            with: String::new(),
            left: None,
            at: None,
        });
    }

    pub(crate) fn spelling_window(&mut self, ctx: &Context) {
        let Some(mut d) = self.spelling.take() else { return };
        let m = Arc::clone(&self.session.model);
        let view = self.text_view();
        d.look(&m, view);
        let (mut close, mut pick, mut ignore, mut add, mut one, mut all) = (false, None, false, false, false, false);
        let at = d.at.unwrap_or(beside(self.canvas.rect));
        let head = Modal::new(UiId::unique("spelling"), t("Spelling")).icon(crate::icons::Icon::Spelling);
        let window = egui::Window::new(t("Spelling"))
            .title_bar(false)
            .frame(crate::popup::studio_frame(ctx))
            .current_pos(at)
            .default_width(WIDTH)
            .max_width(WIDTH);
        let selected = &self.selection;
        let shown = window.show(ctx, |ui| {
            let (shut, drag) = head.title_bar(ui);
            Grid::new("spelling-grid").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                where_row(ui, &mut d.place, &mut d.selection, view, selected);
                options(ui, t("English:"), |ui| {
                    for english in English::ALL {
                        ui.radio_value(&mut d.english, english, t(name(english)));
                    }
                });
            });
            ui.add_space(4.0);
            let words: Vec<(String, usize)> = d.words().cloned().collect();
            let said = match words.len() {
                0 => t("No misspelled words.").to_string(),
                1 => t("One word is not in the dictionary. Click it to see it.").to_string(),
                n => tf("{} words are not in the dictionary. Click one to see it.", &[&n.to_string()]),
            };
            ui.label(RichText::new(d.left.clone().unwrap_or(said)).color(pal().muted));
            let row = ui.spacing().interact_size.y;
            // As tall however many are left, and the suggestions as tall as two rows of them: the buttons stay under the pointer.
            ScrollArea::vertical().auto_shrink([false, false]).min_scrolled_height(150.0).max_height(150.0).show_rows(
                ui,
                row,
                words.len(),
                |ui, rows| {
                    for (word, count) in words.get(rows).unwrap_or_default() {
                        let text = if *count > 1 { format!("{word}   {}", tf("{} times", &[&count.to_string()])) } else { word.clone() };
                        if ui.add(egui::Button::selectable(d.word.as_ref() == Some(word), text).truncate()).clicked() {
                            pick = Some(word.clone());
                        }
                    }
                },
            );
            let picked = d.word.is_some();
            if let Some(h) = d.texts.first() {
                ui.add_space(4.0);
                ui.label(words_round(h, pal().text, pal().muted, ui.available_width()));
            }
            ui.add_enabled_ui(picked, |ui| {
                ui.horizontal(|ui| {
                    let l = ui.label(t("Change to:"));
                    ui.add(TextEdit::singleline(&mut d.with).desired_width(FIELD).char_limit(find::MAX_FIND)).labelled_by(l.id);
                });
                let (top, two) = (ui.cursor().top(), 2.0 * ui.spacing().interact_size.y + ui.spacing().item_spacing.y);
                ui.horizontal_wrapped(|ui| {
                    for word in &d.near {
                        if ui.add(egui::Button::selectable(d.with == *word, word)).clicked() {
                            d.with.clone_from(word);
                        }
                    }
                    if picked && d.near.is_empty() {
                        ui.label(RichText::new(t("No suggestions.")).color(pal().muted));
                    }
                });
                ui.add_space((top + two - ui.cursor().top()).max(0.0));
            });
            let changed = picked && d.word.as_ref() != Some(&d.with);
            let button = |ui: &mut egui::Ui, on: bool, name: &str, tip: &str| {
                ui.add_enabled(on, egui::Button::new(t(name))).on_hover_text(t(tip)).clicked()
            };
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ignore = button(ui, picked, msg!("Ignore"), msg!("Leave the word as it is until this closes"));
                add = button(ui, picked, msg!("Add to Dictionary"), msg!("Take the word as right in this project from now on"));
            });
            crate::popup::footer(ui, |ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    close = ui.button(t("Close")).clicked();
                    all = button(ui, changed, msg!("Change All"), msg!("Change it in every text"));
                    one = button(ui, changed, msg!("Change"), msg!("Change it in the first text that has it, and go to the next"));
                });
            });
            close |= shut;
            drag.drag_delta()
        });
        // Where its title was dragged to, from where egui put it, as it keeps a window on screen.
        if let Some(r) = shown
            && let Some(by) = r.inner.filter(|by| *by != egui::Vec2::ZERO)
        {
            d.at = Some(r.response.rect.min + by);
        }
        let mut show = pick.is_some();
        if let Some(word) = pick {
            d.left = None;
            d.pick(&m, view, Some(word));
        } else if let Some(word) = d.word.clone().filter(|_| ignore || add || one || all) {
            if ignore {
                d.ignored.insert(word);
                let next = d.words().next().map(|(w, _)| w.clone());
                d.pick(&m, view, next);
            } else if add {
                self.run("spelling_words", json!({"add": [word.strip_suffix("'s").unwrap_or(&word)]}));
            } else {
                let mut p = json!({"find": word, "with": d.with, "case": true, "whole": true});
                if let (true, Some(h)) = (one, d.texts.first()) {
                    p["in"] = json!([h.kind.key()]);
                    p["ids"] = json!([h.shown]);
                } else {
                    let q = d.query(view, "");
                    p["view"] = json!(q.view);
                    p["ids"] = json!(q.ids);
                }
                let done = self.run("find_replace", p);
                d.left = done.filter(|d| !d["in_groups"].is_null()).map(|d| replaced(&d));
            }
            d.look(&Arc::clone(&self.session.model), view);
            show = true;
        }
        if let (true, Some(h)) = (show, d.texts.first().cloned()) {
            self.show_found(&h);
        }
        if !close {
            self.spelling = Some(d);
        }
    }
}
