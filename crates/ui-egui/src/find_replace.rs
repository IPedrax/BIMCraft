//! Annotate > Find/Replace: words found in the text typed in the project, listed as they are typed, and others put in their
//! place, in one text or in all (the core's `find_replace`). A click on a text in the list opens the view it is in and selects it.

use std::collections::BTreeSet;
use std::sync::{Arc, Weak};

use bimcraft_core::geom::P2;
use bimcraft_core::model::{Element, Id, Model};
use bimcraft_core::text::find::{self, Hit, Kind, Query};
use bimcraft_i18n::msg;
use egui::{Align, Context, Grid, Id as UiId, Key, Layout, Pos2, RichText, ScrollArea, TextEdit, vec2};
use serde_json::{Value, json};

use crate::browser::Pick;
use crate::lang::{t, tf};
use crate::popup::Modal;
use crate::style::pal;
use crate::{BimApp, Sheet, Status};

const WIDTH: f32 = 540.0;

/// Where the dialog looks, and Spelling.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Where {
    #[default]
    Project,
    View,
    Selection,
}

/// Find/Replace, open: what is typed and ticked, and what it finds.
pub(crate) struct FindReplace {
    pub(crate) find: String,
    pub(crate) with: String,
    case: bool,
    whole: bool,
    kinds: Vec<Kind>,
    place: Where,
    /// The elements selected when Selection was picked: its list selects others.
    selection: BTreeSet<Id>,
    /// The text of the list picked.
    row: Option<usize>,
    /// What was found last, of which project and by what: found again only when one of them changes.
    found: Option<(Weak<Model>, Query, Arc<Vec<Hit>>)>,
    focus: bool,
    /// Where its window stands.
    at: Option<Pos2>,
}

fn name(kind: Kind) -> &'static str {
    match kind {
        Kind::Notes => msg!("Text Notes"),
        Kind::Dimensions => msg!("Dimension Text"),
        Kind::Tables => msg!("Note Blocks and Tables"),
        Kind::Rooms => msg!("Room Names"),
        Kind::Sheets => msg!("Sheet Names"),
    }
}

impl FindReplace {
    fn query(&self, view: Option<Id>) -> Query {
        Query {
            find: self.find.clone(),
            case: self.case,
            whole: self.whole,
            kinds: self.kinds.clone(),
            view: view.filter(|_| self.place == Where::View),
            ids: (self.place == Where::Selection).then(|| self.selection.clone()),
        }
    }

    /// The texts it is found in now.
    fn hits(&mut self, m: &Arc<Model>, view: Option<Id>) -> Arc<Vec<Hit>> {
        let q = self.query(view);
        if let Some((of, was, hits)) = &self.found
            && of.ptr_eq(&Arc::downgrade(m))
            && *was == q
        {
            return Arc::clone(hits);
        }
        let hits = Arc::new(find::hits(m, &q));
        self.found = Some((Arc::downgrade(m), q, Arc::clone(&hits)));
        hits
    }

    /// The command that replaces what `q` finds, in text `only` alone where one is given.
    fn command(&self, q: &Query, only: Option<&Hit>) -> Value {
        let mut p = json!({"find": q.find, "with": self.with, "case": q.case, "whole": q.whole});
        match only {
            Some(h) => {
                p["in"] = json!([h.kind.key()]);
                p["ids"] = json!([h.shown]);
            }
            None => {
                p["in"] = json!(q.kinds.iter().map(|k| k.key()).collect::<Vec<_>>());
                p["view"] = json!(q.view);
                p["ids"] = json!(q.ids);
            }
        }
        p
    }
}

impl BimApp {
    /// Annotate > Find/Replace, in the whole project.
    pub(crate) fn open_find_replace(&mut self) {
        self.find_replace = Some(FindReplace {
            find: String::new(),
            with: String::new(),
            case: false,
            whole: false,
            kinds: Kind::ALL.to_vec(),
            place: Where::Project,
            selection: BTreeSet::new(),
            row: None,
            found: None,
            focus: true,
            at: None,
        });
    }

    /// The view that is open, where text is typed in it.
    pub(crate) fn text_view(&self) -> Option<Id> {
        match self.sheet {
            Sheet::Plan(id) | Sheet::Ceiling(id) | Sheet::Section(id) | Sheet::Drafting(id) | Sheet::Paper(id) => Some(id),
            _ => None,
        }
    }

    /// The view a text found is in opened, and the text selected.
    pub(crate) fn show_found(&mut self, h: &Hit) {
        let m = Arc::clone(&self.session.model);
        let Some(e) = m.elements.get(h.shown) else { return };
        if h.kind == Kind::Rooms {
            self.go_to(vec![h.shown]);
            return;
        }
        if let Some(view) = h.view {
            let sheet = match Pick::of_view(&m, view) {
                _ if m.sheet(view).is_some() => Sheet::Paper(view),
                Some(Pick::View(Sheet::Plan(p))) if Model::annotation_ceiling(e) => Sheet::Ceiling(p),
                Some(Pick::View(s)) => s,
                _ => return,
            };
            self.open_sheet(sheet);
            if let (Element::Text(n), false) = (e, matches!(sheet, Sheet::Paper(_))) {
                let P2(x, y) = n.at;
                // Right of the window, which stands over the left of the drawing.
                self.canvas.show(view, P2(x - 9000.0, y - 3000.0), P2(x + 6000.0, y + 3000.0));
            }
        }
        self.selection = vec![h.shown];
    }

    pub(crate) fn find_replace_window(&mut self, ctx: &Context) {
        let Some(mut d) = self.find_replace.take() else { return };
        let m = Arc::clone(&self.session.model);
        let view = self.text_view();
        let hits = d.hits(&m, view);
        let total: usize = hits.iter().map(|h| h.count).sum();
        d.row = d.row.filter(|i| *i < hits.len());
        let (mut close, mut one, mut all, mut next, mut show) = (false, false, false, false, None);
        // Not over the whole window as other dialogs are: what it finds is seen behind it.
        let at = d.at.unwrap_or(self.canvas.rect.min + vec2(24.0, 60.0));
        let head = Modal::new(UiId::unique("find-replace"), t("Find/Replace")).icon(crate::icons::Icon::Search);
        let window = egui::Window::new(t("Find/Replace"))
            .title_bar(false)
            .frame(crate::popup::studio_frame(ctx))
            .current_pos(at)
            .default_width(WIDTH)
            .max_width(WIDTH);
        let selected = &self.selection;
        let shown = window.show(ctx, |ui| {
            let (shut, drag) = head.title_bar(ui);
            {
                Grid::new("find-replace-grid").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                    let l = ui.label(t("Find:"));
                    let r = ui.add(TextEdit::singleline(&mut d.find).desired_width(400.0).char_limit(find::MAX_FIND)).labelled_by(l.id);
                    if std::mem::take(&mut d.focus) {
                        r.request_focus();
                    }
                    // Enter goes from one to the next.
                    if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                        next = !hits.is_empty();
                        d.focus = true;
                    }
                    ui.end_row();
                    let l = ui.label(t("Replace with:"));
                    ui.add(TextEdit::singleline(&mut d.with).desired_width(400.0).char_limit(find::MAX_FIND)).labelled_by(l.id);
                    ui.end_row();
                });
                ui.horizontal(|ui| {
                    ui.checkbox(&mut d.case, t("Match case"));
                    ui.checkbox(&mut d.whole, t("Match whole word only"));
                });
                ui.add_space(4.0);
                where_row(ui, &mut d.place, &mut d.selection, view, selected);
                ui.horizontal_wrapped(|ui| {
                    ui.label(t("In:"));
                    for kind in Kind::ALL {
                        let mut on = d.kinds.contains(&kind);
                        if ui.checkbox(&mut on, t(name(kind))).changed() {
                            d.kinds.retain(|k| *k != kind);
                            if on {
                                d.kinds.push(kind);
                                d.kinds.sort_unstable();
                            }
                        }
                    }
                });
                ui.add_space(4.0);
                let said = match (d.find.is_empty(), total) {
                    (true, _) => t("Type the words to find.").to_string(),
                    (_, 0) => t("Not found.").to_string(),
                    _ => tf("Found {} in {} texts. Click one to see it.", &[&total.to_string(), &hits.len().to_string()]),
                };
                ui.label(RichText::new(said).color(pal().muted));
                let row = ui.text_style_height(&egui::TextStyle::Body) + 6.0;
                ScrollArea::vertical().auto_shrink([false, false]).min_scrolled_height(150.0).max_height(150.0).show_rows(
                    ui,
                    row,
                    hits.len(),
                    |ui, rows| {
                        for i in rows {
                            let Some(h) = hits.get(i) else { continue };
                            let place = h.view.map_or_else(String::new, |v| match m.elements.get(v) {
                                Some(Element::Sheet(s)) => format!("{} - {}", s.number, s.name),
                                _ => m.view_name(v).unwrap_or_default().to_string(),
                            });
                            let row = egui::Button::selectable(d.row == Some(i), found_row(h, &place)).truncate();
                            let r = ui.add(row).on_hover_text(t(name(h.kind)));
                            if r.clicked() {
                                d.row = Some(i);
                                show = Some(h.clone());
                            }
                        }
                    },
                );
            }
            ui.add_space(6.0);
            crate::popup::footer(ui, |ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    close = ui.button(t("Close")).clicked();
                    let tip = t("Replace it in every text of the list");
                    all = ui.add_enabled(total > 0, egui::Button::new(t("Replace All"))).on_hover_text(tip).clicked();
                    let tip = t("Replace it in the text picked in the list, and go to the next");
                    one = ui.add_enabled(d.row.is_some(), egui::Button::new(t("Replace"))).on_hover_text(tip).clicked();
                });
            });
            close |= shut;
            drag.drag_delta()
        });
        // Where egui put it, as it keeps a window on screen, and what its title was dragged by.
        if let Some(r) = shown {
            d.at = Some(r.response.rect.min + r.inner.unwrap_or_default());
        }
        if next {
            let i = d.row.map_or(0, |i| (i + 1) % hits.len().max(1));
            d.row = Some(i);
            show = hits.get(i).cloned();
        }
        let q = d.query(view);
        if one || all {
            let only = d.row.and_then(|i| hits.get(i)).filter(|_| one);
            let command = d.command(&q, only);
            if let Some(done) = self.run("find_replace", command) {
                let n = done["replaced"].as_u64().unwrap_or_default().to_string();
                self.status = Status { text: tf("Find/Replace: {} replaced", &[&n]), error: false, folders: Vec::new() };
            }
            if one {
                // What was replaced leaves the list, unless what came in holds it again: then the next is after it.
                let now = d.hits(&Arc::clone(&self.session.model), view);
                d.row = d.row.map(|i| if now.len() == hits.len() { i + 1 } else { i }).filter(|i| *i < now.len());
                show = d.row.and_then(|i| now.get(i).cloned());
            } else {
                d.row = None;
            }
        }
        if let Some(h) = show {
            self.show_found(&h);
        }
        if !close {
            self.find_replace = Some(d);
        }
    }
}

/// Where to look: the whole project, the view open or what is selected as it is picked.
pub(crate) fn where_row(ui: &mut egui::Ui, place: &mut Where, selection: &mut BTreeSet<Id>, view: Option<Id>, selected: &[Id]) {
    ui.horizontal_wrapped(|ui| {
        ui.label(t("Where:"));
        ui.radio_value(place, Where::Project, t("Whole Project"));
        ui.add_enabled_ui(view.is_some(), |ui| ui.radio_value(place, Where::View, t("This View")));
        let can = !selected.is_empty() || *place == Where::Selection;
        let picked = ui.add_enabled_ui(can, |ui| ui.radio_value(place, Where::Selection, t("Selection")).clicked()).inner;
        if picked && !selected.is_empty() {
            *selection = selected.iter().copied().collect();
        }
    });
}

/// A row of the list: the words round what was found, that itself bold, how many more there are, and where.
fn found_row(h: &Hit, place: &str) -> egui::text::LayoutJob {
    let body = egui::FontId::proportional(13.0);
    let plain = egui::TextFormat { font_id: body.clone(), color: pal().text, ..Default::default() };
    let hit = egui::TextFormat { color: pal().accent, underline: egui::Stroke::new(1.0, pal().accent), ..plain.clone() };
    let weak = egui::TextFormat { color: pal().muted, ..plain.clone() };
    let chars: Vec<char> = h.snippet.chars().collect();
    let part = |a: usize, b: usize| chars.get(a..b.min(chars.len())).unwrap_or_default().iter().collect::<String>();
    let mut job = egui::text::LayoutJob::default();
    job.append(&part(0, h.at.0), 0.0, plain.clone());
    job.append(&part(h.at.0, h.at.1), 0.0, hit);
    job.append(&part(h.at.1, chars.len()), 0.0, plain);
    let more = if h.count > 1 { format!("   ×{}", h.count) } else { String::new() };
    job.append(&format!("{more}   {place}"), 0.0, weak);
    job
}
