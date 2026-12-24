//! The office's keynotes written in the Classification Manager, in the grid Key Tables has ([`crate::cells`]): each one's number, its
//! text stepped in under the one it is grouped under, and that one's number, typed or picked. Each change is a
//! `classification_table` of `rows` and an undo step, which what holds the number follows.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use bimcraft_core::classification::keynotes::{KEYNOTE, tags};
use bimcraft_core::classification::{Item, Table};
use bimcraft_core::model::Model;
use bimcraft_core::schedule::natural_text;
use egui::{Align, Id as UiId, Layout, RichText, TextEdit, Ui, WidgetInfo, vec2};
use serde_json::{Value, json};

use crate::BimApp;
use crate::cells::{self, Cells, Column, Did, Go, Grid, Holds, RowMenu};
use crate::classification::ClassificationManager;
use crate::lang::{t, tf};
use crate::style::pal;

/// How tall the list is: its headings, eight rows and the one to add.
const TALL: f32 = 242.0;
/// The rows it holds with no scroll bar.
const ROWS: usize = 8;
const NUMBER: f32 = 120.0;
const GROUP: f32 = 130.0;
/// The most rows shown with no box to search them.
const UNSEARCHED: usize = 20;
/// The columns.
const TEXT: usize = 1;
const UNDER: usize = 2;

/// A row shown: where it is in the list, and how many steps in.
type Shown = Vec<(usize, usize)>;

/// The list's state between frames.
#[derive(Default)]
pub(crate) struct KeynoteList {
    cells: Cells,
    /// What was typed and refused, by number and column, and why.
    refused: BTreeMap<(String, usize), (String, String)>,
    search: String,
    /// The rows in order, for a model and a search.
    order: Option<(Arc<Model>, String, Arc<Shown>)>,
    /// The number just added, whose text and group are typed next: an Enter then goes to the row to add.
    adding: Option<String>,
    /// Numbers to take out once the user says so, and how many have them.
    ask: Option<(Vec<String>, usize)>,
}

impl KeynoteList {
    fn shown(&mut self, model: &Arc<Model>, table: &Table) -> Arc<Shown> {
        if let Some((m, s, shown)) = &self.order
            && Arc::ptr_eq(m, model)
            && *s == self.search
        {
            return Arc::clone(shown);
        }
        let shown = Arc::new(order(table, &self.search));
        self.order = Some((Arc::clone(model), self.search.clone(), Arc::clone(&shown)));
        shown
    }
}

/// The rows by number, each under the one it is grouped under, and of those what has `find` in its number or its text.
fn order(table: &Table, find: &str) -> Shown {
    let items = &table.items;
    let at: HashMap<&str, usize> = items.iter().enumerate().map(|(n, i)| (i.code.as_str(), n)).collect();
    let mut under: HashMap<Option<usize>, Vec<usize>> = HashMap::new();
    for (n, i) in items.iter().enumerate() {
        under.entry(i.parent.as_deref().and_then(|p| at.get(p).copied())).or_default().push(n);
    }
    let code = |n: &usize| items.get(*n).map_or("", |i| i.code.as_str());
    // The last first, as they are taken off the end.
    under.values_mut().for_each(|v| v.sort_by(|a, b| natural_text(code(b), code(a))));
    let mut out = Shown::new();
    let mut left: Vec<(usize, usize)> = under.remove(&None).unwrap_or_default().into_iter().map(|n| (n, 0)).collect();
    while let Some((n, steps)) = left.pop() {
        out.push((n, steps));
        left.extend(under.remove(&Some(n)).unwrap_or_default().into_iter().map(|n| (n, steps + 1)));
    }
    let find = find.trim().to_lowercase();
    if !find.is_empty() {
        let has = |i: &Item| i.code.to_lowercase().contains(&find) || i.title.to_lowercase().contains(&find);
        out.retain(|(n, _)| items.get(*n).is_some_and(has));
    }
    out
}

/// What `m` lists.
fn listed(m: &Model) -> Option<&Table> {
    tags::list(m).map(|(_, t)| t)
}

impl BimApp {
    /// The keynotes, in the manager's System tab.
    pub(crate) fn keynote_list(&mut self, ui: &mut Ui, d: &mut ClassificationManager) {
        let model = Arc::clone(&self.session.model);
        let none = Table::default();
        let table = listed(&model).unwrap_or(&none);
        ui.horizontal(|ui| {
            ui.label(t("Or write them here. A number changed here changes on everything that has it."));
            if table.items.len() > UNSEARCHED {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let r = ui.add(TextEdit::singleline(&mut d.keynotes.search).hint_text(t("Search")).desired_width(180.0));
                    r.widget_info(|| WidgetInfo::labeled(egui::Role::TextInput, true, t("Search keynotes")));
                });
            } else {
                d.keynotes.search.clear();
            }
        });
        let shown = d.keynotes.shown(&model, table);
        let item = |r: usize| shown.get(r).and_then(|(n, _)| table.items.get(*n));
        let width = ui.available_width();
        let column = |name: &str, width: f32| Column { name: name.into(), unit: String::new(), holds: Holds::Text, told: false, width };
        // Beside them the row numbers and the edges, and a scroll bar where it is long.
        let bar = if shown.len() > ROWS { ui.spacing().scroll.allocated_width() } else { 0.0 };
        let words = (width - NUMBER - GROUP - cells::NUMBERS - 8.0 - bar).max(150.0);
        let columns = [column(t("Number"), NUMBER), column(t("Text"), words), column(t("Group"), GROUP)];
        let text = |r: usize, c: usize| match (item(r), c) {
            (Some(i), 0) => i.code.clone(),
            (Some(i), TEXT) => i.title.clone(),
            (Some(i), _) => i.parent.clone().unwrap_or_default(),
            (None, _) => String::new(),
        };
        let wrong = |r: usize, c: usize| Some(d.keynotes.refused.get(&(item(r)?.code.clone(), c))?.clone());
        let refused = |r: usize, c: usize| wrong(r, c).map(|(text, _)| text);
        let steps = |r: usize| shown.get(r).map_or(0, |(_, s)| *s);
        let choices = |r: usize| {
            let own = item(r).map(|i| &i.code);
            let mut all = vec![(String::new(), t("(top)").to_string())];
            for (n, steps) in order(table, "") {
                if let Some(i) = table.items.get(n).filter(|i| Some(&i.code) != own) {
                    all.push((i.code.clone(), format!("{}{}  {}", "    ".repeat(steps.min(8)), i.code, i.title)));
                }
            }
            all
        };
        let grid = Grid {
            columns: &columns,
            rows: shown.len(),
            text: &text,
            refused: &refused,
            tail: t("Click to add a note"),
            live: d.keynotes.ask.is_none(),
            fixed: true,
            tree: Some((TEXT, &steps)),
            picks: Some((UNDER, &choices)),
        };
        let mut cells = std::mem::take(&mut d.keynotes.cells);
        let did = cells.show(ui, UiId::unique("keynote-list"), vec2(width, TALL), &grid);
        let why = cells.picked().and_then(|(r, c)| wrong(r, c));
        d.keynotes.cells = cells;
        if let Some((_, why)) = why {
            ui.label(RichText::new(why).color(pal().error));
        }
        for x in did {
            self.keynote_did(d, x);
        }
        let Some((codes, n)) = d.keynotes.ask.clone() else { return };
        let said = match codes.as_slice() {
            [one] => tf("{} is in use ({}). What has it keeps its number and text.", &[one, &n.to_string()]),
            _ => {
                let many = codes.len().to_string();
                tf("{} notes are in use ({}). What has them keeps their numbers and text.", &[&many, &n.to_string()])
            }
        };
        ui.horizontal(|ui| {
            ui.label(said);
            let delete = ui.button(t("Delete")).clicked();
            if delete {
                if let Err(why) = self.keynote_change(d, json!({"remove_rows": codes})) {
                    d.message = Some((why, true));
                }
            }
            if ui.button(t("Keep")).clicked() || delete {
                d.keynotes.ask = None;
                d.keynotes.cells.focus();
            }
        });
    }

    /// The list changed as `p` says: why not, where it isn't.
    fn keynote_change(&mut self, d: &mut ClassificationManager, mut p: Value) -> Result<(), String> {
        p["system"] = json!(KEYNOTE);
        if let Some((name, _)) = tags::list(&self.session.model) {
            p["name"] = json!(name);
        }
        d.message = None;
        let Some(r) = self.run("classification_table", p) else { return Err(self.status.text.clone()) };
        d.forget_depths();
        if let Some(why) = r["warning"].as_str() {
            d.message = Some((why.to_string(), true));
        }
        Ok(())
    }

    fn keynote_did(&mut self, d: &mut ClassificationManager, did: Did) {
        let model = Arc::clone(&self.session.model);
        let none = Table::default();
        let table = listed(&model).unwrap_or(&none);
        let shown = d.keynotes.shown(&model, table);
        let code = |r: usize| shown.get(r).and_then(|(n, _)| table.items.get(*n)).map(|i| i.code.clone());
        let has = |code: &str| table.items.iter().any(|i| i.code == code);
        match did {
            Did::Typed { row, column, text, go } => {
                let text = text.trim();
                let was = code(row);
                let p = match (&was, column) {
                    (None, _) if text.is_empty() => {
                        d.keynotes.cells.go(go, shown.len(), UNDER + 1);
                        return;
                    }
                    (None, _) if has(text) => Err(tf("There is a keynote {} already.", &[text])),
                    (None, _) => Ok(json!({"code": text})),
                    (Some(was), 0) if text.is_empty() => Err(tf("A note needs a number. To take {} out, right-click its row.", &[was])),
                    (Some(was), 0) if text != was && has(text) => Err(tf("There is a keynote {} already.", &[text])),
                    (Some(was), 0) => Ok(json!({"code": text, "was": was})),
                    (Some(was), TEXT) => Ok(json!({"code": was, "title": text})),
                    (Some(was), _) if text.is_empty() => Ok(json!({"code": was, "parent": null})),
                    (Some(_), _) if !has(text) => Err(tf("There is no keynote {}. Pick one from the list.", &[text])),
                    (Some(was), _) => Ok(json!({"code": was, "parent": text})),
                };
                let at = (was.clone().unwrap_or_default(), column);
                let same = was.is_some()
                    && table.items.iter().find(|i| i.code == at.0).is_some_and(|i| {
                        text == match column {
                            0 => i.code.as_str(),
                            TEXT => i.title.as_str(),
                            _ => i.parent.as_deref().unwrap_or_default(),
                        }
                    });
                let taken = if same { Ok(()) } else { p.and_then(|p| self.keynote_change(d, json!({"rows": [p]}))) };
                if let Err(why) = taken {
                    match was {
                        // It stays, in red, and the keys stay on it.
                        Some(_) => _ = d.keynotes.refused.insert(at, (text.to_string(), why)),
                        None => d.message = Some((why, true)),
                    }
                    return;
                }
                d.keynotes.refused.remove(&at);
                if was.is_none() {
                    d.keynotes.search.clear();
                    d.keynotes.adding = Some(text.to_string());
                }
                let now = if column == 0 { text.to_string() } else { at.0 };
                if go == Go::Stay {
                    return;
                }
                let model = Arc::clone(&self.session.model);
                let table = listed(&model).unwrap_or(&none);
                let shown = d.keynotes.shown(&model, table);
                if go == Go::Enter && d.keynotes.adding.as_ref() == Some(&now) {
                    d.keynotes.adding = None;
                    d.keynotes.cells.pick(shown.len(), 0);
                    return;
                }
                // Typed, it may stand elsewhere: the pick goes on from there.
                if let Some(row) = shown.iter().position(|(n, _)| table.items.get(*n).is_some_and(|i| i.code == now)) {
                    d.keynotes.cells.moved(row);
                }
                d.keynotes.cells.go(go, shown.len(), UNDER + 1);
            }
            Did::GaveUp { row, column } => _ = d.keynotes.refused.remove(&(code(row).unwrap_or_default(), column)),
            Did::Pasted { row, column, cells } => {
                let mut rows = Vec::new();
                for (n, line) in cells.iter().enumerate() {
                    let mut line = line.iter().map(|x| x.trim());
                    let Some(at) = (if column == 0 { line.next().map(String::from) } else { code(row + n) }).filter(|c| !c.is_empty())
                    else {
                        continue;
                    };
                    let mut r = json!({"code": at});
                    for (c, x) in (column.max(TEXT)..=UNDER).zip(line) {
                        r[if c == TEXT { "title" } else { "parent" }] = if c == UNDER && x.is_empty() { Value::Null } else { json!(x) };
                    }
                    rows.push(r);
                }
                let n = rows.len();
                d.keynotes.search.clear();
                d.message = Some(match self.keynote_change(d, json!({"rows": rows})) {
                    Ok(()) => (tf("{} notes pasted.", &[&n.to_string()]), false),
                    Err(why) => (why, true),
                });
            }
            Did::Cleared { rows, columns } => {
                if columns == [0] {
                    d.message = Some((t("A note keeps its number. To take it out, pick the whole row and press Delete.").into(), true));
                    return;
                }
                let codes: Vec<String> = rows.iter().filter_map(|r| code(*r)).collect();
                d.keynotes.refused.retain(|(k, c), _| !(codes.contains(k) && columns.contains(c)));
                let clear = |code: &String| {
                    let mut r = json!({"code": code});
                    if columns.contains(&TEXT) {
                        r["title"] = json!("");
                    }
                    if columns.contains(&UNDER) {
                        r["parent"] = Value::Null;
                    }
                    r
                };
                let rows: Vec<Value> = codes.iter().map(clear).collect();
                if let Err(why) = self.keynote_change(d, json!({"rows": rows})) {
                    d.message = Some((why, true));
                }
            }
            Did::DeleteRows(rows) => self.keynote_delete(d, rows.iter().filter_map(|r| code(*r)).collect()),
            Did::Row(RowMenu::Delete, r) => self.keynote_delete(d, code(r).into_iter().collect()),
            Did::Toggled { .. } | Did::AddColumn | Did::Heading(..) | Did::Row(..) | Did::Followed(_) => {}
        }
    }

    /// `codes` taken out of the list, asked first where something has one.
    fn keynote_delete(&mut self, d: &mut ClassificationManager, codes: Vec<String>) {
        let used = tags::list(&self.session.model).map(|(name, _)| tags::used(&self.session.model, name)).unwrap_or_default();
        let n: usize = codes.iter().filter_map(|c| used.get(c)).sum();
        if n > 0 {
            d.keynotes.ask = Some((codes, n));
        } else if !codes.is_empty()
            && let Err(why) = self.keynote_change(d, json!({"remove_rows": codes}))
        {
            d.message = Some((why, true));
        }
    }
}
