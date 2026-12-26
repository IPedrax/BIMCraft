//! Manage > Key Tables: the project's own tables on the left, the one picked typed in on the right ([`crate::cells`]). Each
//! cell is a `key_table` command and an undo step, a paste one step. And the pick itself: the drop-down Properties and Type
//! Properties give a `key` parameter, with what its row says under it.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use bimcraft_core::key_tables::{self, KeyTable};
use bimcraft_core::model::{Model, PARAMETER_CATEGORIES, ParameterKind, Scope};
use bimcraft_i18n::msg;
use egui::text::{CCursor, CCursorRange};
use egui::{
    Align, Button, Color32, ComboBox, Context, Id as UiId, Key, KeyboardShortcut, Label, Layout, Modifiers, PopupCloseBehavior, RichText,
    Role, ScrollArea, Sense, Stroke, StrokeKind, TextEdit, Ui, WidgetInfo, vec2,
};
use serde_json::{Value, json};

use crate::cells::{Cells, Column, Did, Grid, HeadingMenu, Holds, RowMenu};
use crate::lang::{self, t, tf};
use crate::popup::{self, Modal};
use crate::properties::{parameter_text, parameter_value};
use crate::style::pal;
use crate::{BimApp, Status};

/// The window's size, its left column's width, and the width of a column of the grid by what it holds.
const SIZE: egui::Vec2 = vec2(860.0, 520.0);
const LIST: f32 = 200.0;
/// The most keys a drop-down lists without a box to search them.
const UNSEARCHED: usize = 12;
/// The most keys a drop-down lists at once.
const LISTED: usize = 200;

const KINDS: [(ParameterKind, &str); 8] = [
    (ParameterKind::Text, msg!("Text")),
    (ParameterKind::Number, msg!("Number")),
    (ParameterKind::Integer, msg!("Whole Number")),
    (ParameterKind::Length, msg!("Length")),
    (ParameterKind::Area, msg!("Area")),
    (ParameterKind::Volume, msg!("Volume")),
    (ParameterKind::Angle, msg!("Angle")),
    (ParameterKind::YesNo, msg!("Yes/No")),
];

fn kind_name(k: ParameterKind) -> &'static str {
    KINDS.iter().find(|(q, _)| *q == k).map_or("Text", |(_, n)| n)
}

/// Why what was typed isn't a value of `kind`.
fn refusal(kind: ParameterKind) -> &'static str {
    match kind {
        ParameterKind::Integer => msg!("Whole numbers only here."),
        ParameterKind::Length => msg!("A length goes here."),
        ParameterKind::Area => msg!("An area goes here."),
        ParameterKind::Volume => msg!("A volume goes here."),
        ParameterKind::Angle => msg!("An angle goes here."),
        ParameterKind::YesNo => msg!("Yes or No goes here."),
        ParameterKind::Number => msg!("A number goes here."),
        ParameterKind::Text | ParameterKind::Key | ParameterKind::Image => msg!("That is too long."),
    }
}

/// What a cell of `kind` says, without its unit, which its heading has.
fn said(m: &Model, kind: ParameterKind, v: Option<&Value>) -> String {
    v.map_or_else(String::new, |v| parameter_text(kind, v, m, false))
}

/// What is typed in a cell of `kind`: nothing typed, no value; none where it isn't one.
fn read(m: &Model, kind: ParameterKind, text: &str) -> Option<Value> {
    if text.trim().is_empty() {
        return Some(Value::Null);
    }
    key_tables::read(m, kind, text)
        .or_else(|| if kind == ParameterKind::YesNo { None } else { parameter_value(kind, text, m.units).ok() })
        .filter(|v| kind.holds(v))
}

fn unit(m: &Model, kind: ParameterKind) -> String {
    match kind {
        ParameterKind::Length => m.units.name().to_string(),
        ParameterKind::Area => m.display.area(m.units, 0.0).1.to_string(),
        ParameterKind::Volume => m.display.volume(m.units, 0.0).1.to_string(),
        ParameterKind::Angle => "°".to_string(),
        _ => String::new(),
    }
}

/// `base`, or `base 2` and on, whichever none of `taken` is.
fn free(base: &str, taken: impl Fn(&str) -> bool) -> String {
    std::iter::once(base.to_string()).chain((2..).map(|n| format!("{base} {n}"))).find(|n| !taken(n)).unwrap_or_default()
}

/// What a naming box makes.
#[derive(Clone, Copy, PartialEq)]
enum Naming {
    New,
    Duplicate,
    Rename,
}

/// The small box over the window.
enum Small {
    Name {
        what: Naming,
        name: String,
        error: Option<String>,
    },
    /// A column to add, or `was` to change.
    Column {
        was: Option<String>,
        name: String,
        kind: ParameterKind,
        error: Option<String>,
    },
    /// Rows to delete: who picks them, and the key those take instead.
    Delete {
        keys: Vec<String>,
        used: Option<String>,
        with: Option<String>,
    },
    /// The parameter that picks from the table: its name, what it is on and whose value it is.
    PickOn {
        name: String,
        scope: Scope,
        categories: BTreeSet<String>,
        error: Option<String>,
    },
    /// A file to bring in: where to, and what that would do.
    Import {
        path: PathBuf,
        into: Option<String>,
        replace: bool,
        looked: Option<(Option<String>, bool, Result<Value, String>)>,
        /// How many rows go with the whole table replaced, ticked or not, and whether the rows it can't read are listed.
        gone: usize,
        show: bool,
    },
}

pub(crate) struct KeyTablesDialog {
    picked: String,
    cells: Cells,
    /// What was typed and refused, by row and column (both empty: the row to add), and why.
    refused: BTreeMap<(String, String), (String, String)>,
    message: Option<(String, bool)>,
    /// The rows an import refused, and whether they are shown.
    left: Vec<String>,
    show_left: bool,
    small: Option<Small>,
    /// How many steps this window has made and not undone, and undone: Ctrl+Z goes back no further.
    done: usize,
    undone: usize,
    /// Said once: closing with something refused.
    warned: bool,
    /// Asked to close, for what was selected to be seen.
    leave: bool,
    /// How many pick each row, for the model it was counted of.
    used: Option<(Arc<Model>, String, BTreeMap<String, usize>)>,
}

impl KeyTablesDialog {
    /// The window on `table`, or on the first there is, with the row `key` picked.
    pub(crate) fn new(m: &Model, table: Option<&str>, key: Option<&str>) -> KeyTablesDialog {
        let picked = table.filter(|n| m.key_tables.contains_key(*n)).map(str::to_string);
        let picked = picked.or_else(|| m.key_tables.keys().next().cloned()).unwrap_or_default();
        let mut cells = Cells::default();
        if let Some(t) = m.key_tables.get(&picked) {
            let row = key.and_then(|k| t.in_order().iter().position(|(n, _)| *n == k)).unwrap_or(0);
            cells.pick(row, 0);
        }
        KeyTablesDialog {
            picked,
            cells,
            refused: BTreeMap::new(),
            message: None,
            left: Vec::new(),
            show_left: false,
            small: None,
            done: 0,
            undone: 0,
            warned: false,
            leave: false,
            used: None,
        }
    }

    #[cfg(test)]
    pub(crate) fn picked_cell(&self) -> Option<(usize, usize)> {
        self.cells.picked()
    }

    #[cfg(test)]
    pub(crate) fn steps(&self) -> usize {
        self.done
    }

    fn pick(&mut self, name: &str) {
        self.picked = name.to_string();
        self.cells = Cells::default();
        self.cells.pick(0, 0);
        self.refused.clear();
        self.say(None);
    }

    fn say(&mut self, message: Option<(String, bool)>) {
        self.message = message;
        self.left.clear();
        self.show_left = false;
        self.warned = false;
    }

    fn wrong(&mut self, text: impl Into<String>) {
        self.say(Some((text.into(), true)));
    }
}

/// "12 rows, used by Use on Rooms", which says whether a table can go.
fn about(m: &Model, name: &str, table: &KeyTable) -> String {
    let rows = if table.rows.len() == 1 { t("1 row").to_string() } else { tf("{} rows", &[&table.rows.len().to_string()]) };
    let picks: Vec<String> = key_tables::picks_of(m, name)
        .into_iter()
        .map(|p| {
            let on: Vec<String> =
                m.parameters.get(&p).map(|q| q.categories.iter().map(|c| lang::category(c, true)).collect()).unwrap_or_default();
            tf("{} on {}", &[&p, &on.join(", ")])
        })
        .collect();
    if picks.is_empty() { tf("{}, not used yet", &[&rows]) } else { tf("{}, used by {}", &[&rows, &picks.join("; ")]) }
}

/// What a table's rename did to the pick of its name: it went along, or stayed and its fields have other headings now.
fn renamed(r: &Value, new: &str) -> Option<String> {
    if let Some(kept) = r["pick_kept"].as_str() {
        return Some(tf(
            "There is a parameter {} already, so the list in Properties is still {}, and schedules now head its columns {} and the column's name.",
            &[new, kept, kept],
        ));
    }
    r["pick"].as_str().map(|was| tf("The list {} in Properties is now {}.", &[was, new]))
}

/// A command's error without the command's name before it.
fn plain(e: &str) -> String {
    let e = e.strip_prefix("key_table_import: ").or_else(|| e.strip_prefix("key_table_export: ")).unwrap_or(e);
    let e = e.strip_prefix("key_table: ").or_else(|| e.strip_prefix("parameter: ")).unwrap_or(e);
    let mut chars = e.chars();
    chars.next().map_or_else(String::new, |c| c.to_uppercase().chain(chars).collect())
}

impl BimApp {
    /// Manage > Key Tables, on `table` and its row `key` where given.
    pub(crate) fn open_key_tables(&mut self, table: Option<&str>, key: Option<&str>) {
        self.key_tables_dialog = Some(KeyTablesDialog::new(&self.session.model, table, key));
    }

    /// A command of the window's, counted for its Ctrl+Z.
    fn key_table_exec(&mut self, d: &mut KeyTablesDialog, id: &str, params: &Value) -> Result<Value, String> {
        let before = Arc::clone(&self.session.model);
        let made = self.exec(id, params).map_err(|e| plain(&e))?;
        if !Arc::ptr_eq(&before, &self.session.model) {
            d.done += 1;
            d.undone = 0;
        }
        Ok(made)
    }

    /// Changes to the table picked: what `key_table` takes beside its name. Whether they were made; if not, the window says why.
    fn key_table_change(&mut self, d: &mut KeyTablesDialog, mut params: Value) -> bool {
        params["name"] = json!(d.picked);
        match self.key_table_exec(d, "key_table", &params) {
            Ok(_) => {
                d.say(None);
                true
            }
            Err(e) => {
                d.wrong(e);
                false
            }
        }
    }

    pub(crate) fn key_tables_window(&mut self, ctx: &Context) {
        let Some(mut d) = self.key_tables_dialog.take() else { return };
        let model = Arc::clone(&self.session.model);
        if !model.key_tables.contains_key(&d.picked) {
            let first = model.key_tables.keys().next().cloned().unwrap_or_default();
            if first != d.picked {
                d.pick(&first);
            }
        }
        let table = model.key_tables.get(&d.picked);
        if d.used.as_ref().is_none_or(|(m, n, _)| !Arc::ptr_eq(m, &model) || *n != d.picked) {
            d.used = Some((Arc::clone(&model), d.picked.clone(), key_tables::used(&model, &d.picked)));
        }
        let (mut did, mut picked, mut small, mut close) = (Vec::new(), None, None, false);
        let (mut import, mut export, mut remove, mut back) = (false, false, false, None);
        let r = Modal::new(UiId::unique("key-tables"), t("Key Tables")).width(SIZE.x).show(ctx, |ui| {
            if d.small.is_none() && !d.cells.editing() {
                let shortcut = |mods, key| KeyboardShortcut::new(mods, key);
                ui.input_mut(|i| {
                    if i.consume_shortcut(&shortcut(Modifiers::COMMAND | Modifiers::SHIFT, Key::Z))
                        || i.consume_shortcut(&shortcut(Modifiers::COMMAND, Key::Y))
                    {
                        back = Some(false);
                    } else if i.consume_shortcut(&shortcut(Modifiers::COMMAND, Key::Z)) {
                        back = Some(true);
                    }
                });
            }
            popup::body(ui, |ui| {
                let height = (popup::body_room(ui) - 2.0).clamp(200.0, SIZE.y);
                let total = ui.available_width();
                ui.allocate_ui_with_layout(vec2(total, height), Layout::left_to_right(Align::Min), |ui| {
                    ui.set_height(height);
                    ui.allocate_ui_with_layout(vec2(LIST, height), Layout::top_down(Align::Min), |ui| {
                        ui.set_width(LIST);
                        ui.set_height(height);
                        tables(ui, &d, &model, &mut picked, &mut small, &mut remove);
                    });
                    ui.separator();
                    let width = ui.available_width();
                    ui.allocate_ui_with_layout(vec2(width, height), Layout::top_down(Align::Min), |ui| {
                        ui.set_width(width);
                        ui.set_height(height);
                        match table {
                            Some(table) => right(ui, &mut d, &model, table, &mut did, &mut small),
                            None => {
                                ui.add_space(height * 0.28);
                                ui.vertical_centered(|ui| {
                                    ui.set_max_width(420.0);
                                    ui.label(t(
                                        "A key table is a list you fill in once and pick from: occupancy uses with their square feet per person, room finishes, hardware sets.",
                                    ));
                                    ui.add_space(12.0);
                                    if ui.button(t("New Table…")).clicked() {
                                        small = Some(naming(&model, Naming::New, ""));
                                    }
                                    if ui.button(t("Import…")).clicked() {
                                        import = true;
                                    }
                                });
                            }
                        }
                    });
                });
            });
            popup::footer(ui, |ui| {
                ui.horizontal(|ui| {
                    if table.is_some() {
                        import |= ui.button(t("Import…")).clicked();
                        export |= ui.button(t("Export…")).clicked();
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| close = ui.button(t("Close")).clicked());
                });
            });
        });
        let leaving = close || (r.should_close() && d.small.is_none());

        for x in did {
            self.key_table_did(&mut d, x);
        }
        if remove && self.key_table_change(&mut d, json!({"delete": true})) {
            // The next frame picks the first left.
            d.refused.clear();
        }
        if let Some(name) = picked {
            d.pick(&name);
        }
        if small.is_some() {
            d.small = small;
        }
        if let Some(undo) = back {
            let left = if undo { d.done } else { d.undone };
            if left == 0 {
                d.wrong(t(if undo { msg!("Nothing more to undo here.") } else { msg!("Nothing more to redo here.") }));
            } else {
                match self.exec(if undo { "undo" } else { "redo" }, &json!({})) {
                    Ok(_) => {
                        (d.done, d.undone) = if undo { (d.done - 1, d.undone + 1) } else { (d.done + 1, d.undone - 1) };
                        // What was said was of a step that is gone.
                        d.say(None);
                    }
                    Err(e) => d.wrong(e),
                }
            }
        }
        if import {
            let dialog = rfd::AsyncFileDialog::new().add_filter(t("Tables"), &["xlsx", "csv"]);
            self.ask_file(ctx, dialog, false, |app, path| app.key_table_file(path));
        }
        if export {
            let dialog = rfd::AsyncFileDialog::new()
                .add_filter(t("Excel workbook"), &["xlsx"])
                .add_filter(t("CSV table"), &["csv"])
                .set_file_name(format!("{}.xlsx", d.picked));
            self.ask_file(ctx, dialog, true, |app, path| app.key_table_export_to(&path));
        }
        self.key_table_small(ctx, &mut d);
        if leaving || std::mem::take(&mut d.leave) {
            if d.refused.is_empty() || d.warned {
                return;
            }
            // Said once: closing again lets what was typed go.
            d.wrong(t("Some cells hold what couldn't be taken (in red). Put them right, or close again to let them go."));
            d.warned = true;
        }
        self.key_tables_dialog = Some(d);
    }

    /// What the user did in the grid, done.
    fn key_table_did(&mut self, d: &mut KeyTablesDialog, did: Did) {
        let model = Arc::clone(&self.session.model);
        let Some(table) = model.key_tables.get(&d.picked) else { return };
        let rows = table.in_order();
        let key = |r: usize| rows.get(r).map(|(k, _)| (*k).clone()).unwrap_or_default();
        let column = |c: usize| c.checked_sub(1).and_then(|c| table.columns.get(c));
        let columns = table.columns.len() + 1;
        match did {
            Did::Typed { row, column: c, text, go } => {
                let key = key(row);
                let name = column(c).map(|c| c.name.clone()).unwrap_or_default();
                let at = (key.clone(), name.clone());
                let is_new = row >= rows.len();
                let taken = self.key_table_typed(d, &model, table, (!is_new).then_some(key.as_str()), column(c), text.trim());
                match taken {
                    Ok(()) => {
                        d.refused.remove(&at);
                        // Nothing typed in the row to add makes none.
                        let rows = rows.len() + usize::from(is_new && !text.trim().is_empty());
                        d.cells.go(go, rows, columns);
                    }
                    // It stays, in red, and the keys stay on it.
                    Err(why) => {
                        d.wrong(why.clone());
                        if !is_new {
                            d.refused.insert(at, (text, why));
                        }
                    }
                }
            }
            Did::Toggled { row, column: c } => {
                if let Some(c) = column(c) {
                    let key = key(row);
                    let on = rows.get(row).and_then(|(_, r)| r.values.get(&c.name)).and_then(Value::as_bool).unwrap_or(false);
                    d.refused.remove(&(key.clone(), c.name.clone()));
                    self.key_table_change(d, json!({"rows": [{"key": key, "values": {c.name.clone(): !on}}]}));
                }
            }
            Did::GaveUp { row, column: c } => {
                d.refused.remove(&(key(row), column(c).map(|c| c.name.clone()).unwrap_or_default()));
                d.say(None);
            }
            Did::Pasted { row, column: c, cells } => self.key_table_pasted(d, &model, table, (row, c), cells),
            Did::Cleared { rows, columns } => {
                let kept = t("A row keeps its key. To take the row away, pick the whole row and press Delete.");
                if columns == [0] {
                    d.wrong(kept);
                    return;
                }
                let names: Vec<String> = columns.iter().filter_map(|c| column(*c)).map(|c| c.name.clone()).collect();
                let keys: Vec<String> = rows.iter().map(|r| key(*r)).collect();
                d.refused.retain(|(k, n), _| !(keys.contains(k) && names.contains(n)));
                let none: BTreeMap<&String, Value> = names.iter().map(|n| (n, Value::Null)).collect();
                let rows: Vec<Value> = keys.iter().map(|k| json!({"key": k, "values": none})).collect();
                if self.key_table_change(d, json!({"rows": rows})) && columns.contains(&0) {
                    d.say(Some((kept.to_string(), false)));
                }
            }
            Did::AddColumn => {
                let name = free(t("Column"), |n| table.column(n).is_some());
                d.small = Some(Small::Column { was: None, name, kind: ParameterKind::Text, error: None });
            }
            Did::Heading(ask, c) => {
                let Some(x) = column(c) else { return };
                let mut order: Vec<&String> = table.columns.iter().map(|c| &c.name).collect();
                match ask {
                    HeadingMenu::Rename | HeadingMenu::ChangeKind => {
                        d.small = Some(Small::Column { was: Some(x.name.clone()), name: x.name.clone(), kind: x.kind, error: None });
                    }
                    HeadingMenu::Left if c > 1 => {
                        order.swap(c - 1, c - 2);
                        self.key_table_change(d, json!({"column_order": order}));
                    }
                    HeadingMenu::Right if c < order.len() => {
                        order.swap(c - 1, c);
                        self.key_table_change(d, json!({"column_order": order}));
                    }
                    HeadingMenu::Delete => {
                        self.key_table_change(d, json!({"remove_columns": [x.name]}));
                    }
                    _ => {}
                }
            }
            Did::Row(RowMenu::Delete, row) => {
                let keys = vec![key(row)];
                d.small = Some(deleting(&model, &d.picked, keys));
            }
            Did::Followed(row) => {
                self.selection = key_tables::picking(&model, &d.picked, &key(row));
                let text = tf("{} selected", &[&self.selection.len().to_string()]);
                self.status = Status { text, error: false, folders: Vec::new() };
                d.leave = true;
            }
            Did::DeleteRows(rows) => {
                let keys = rows.iter().map(|r| key(*r)).collect();
                d.small = Some(deleting(&model, &d.picked, keys));
            }
            Did::Row(ask, row) => {
                let at = if ask == RowMenu::Above { row } else { row + 1 };
                let mut new = json!({"key": free(t("New"), |n| table.rows.contains_key(n))});
                if at < rows.len() {
                    new["before"] = json!(key(at));
                }
                if self.key_table_change(d, json!({"rows": [new]})) {
                    // Its key picked, for its own to be typed over.
                    d.cells.pick(at, 0);
                }
            }
        }
    }

    /// `text` typed as row `key`'s value in `column`, as its key where there is none, or as the key of a row to add where there is no `key`.
    fn key_table_typed(
        &mut self,
        d: &mut KeyTablesDialog,
        m: &Model,
        table: &KeyTable,
        key: Option<&str>,
        column: Option<&key_tables::Column>,
        text: &str,
    ) -> Result<(), String> {
        let is_new = key.is_none();
        let key = key.unwrap_or_default();
        let params = match column {
            _ if is_new && text.is_empty() => return Ok(()),
            None if text == key => return Ok(()),
            None if text.is_empty() => return Err(t("A row needs a key.").to_string()),
            None if table.rows.contains_key(text) => return Err(tf("There is a key {} already.", &[text])),
            None if is_new => json!({"name": d.picked, "rows": [{"key": text}]}),
            None => json!({"name": d.picked, "rename_rows": {key: text}}),
            Some(c) => {
                let was = table.rows.get(key).and_then(|r| r.values.get(&c.name));
                // Left as it was shown, it stays as it is: a length to its last decimal.
                if text == said(m, c.kind, was) && c.kind != ParameterKind::YesNo {
                    return Ok(());
                }
                let v = read(m, c.kind, text).ok_or_else(|| t(refusal(c.kind)).to_string())?;
                json!({"name": d.picked, "rows": [{"key": key, "values": {c.name.clone(): v}}]})
            }
        };
        self.key_table_exec(d, "key_table", &params)?;
        if column.is_none() && !is_new {
            // What was refused in the row goes on under its new key.
            let moved: Vec<(String, String)> = d.refused.keys().filter(|(k, _)| k == key).cloned().collect();
            for at in moved {
                if let Some(x) = d.refused.remove(&at) {
                    d.refused.insert((text.to_string(), at.1), x);
                }
            }
        }
        d.say(None);
        Ok(())
    }

    /// Cells pasted from `row` and `column` on, in one step. Over the keys, each row goes to the one of its key, as an import's
    /// do, so a list in another order changes no pick; elsewhere they go by their place.
    fn key_table_pasted(
        &mut self,
        d: &mut KeyTablesDialog,
        m: &Model,
        table: &KeyTable,
        (row, column): (usize, usize),
        cells: Vec<Vec<String>>,
    ) {
        let order = table.in_order();
        let by_key = column == 0;
        let first = if by_key { 0 } else { column - 1 };
        let skip = usize::from(by_key);
        let wide = cells.iter().map(Vec::len).max().unwrap_or(0).saturating_sub(skip);
        let over = (first + wide).saturating_sub(table.columns.len());
        let (mut rows, mut taken, mut below) = (Vec::new(), 0usize, 0usize);
        let mut refused: Vec<(String, String, String, String)> = Vec::new();
        let mut lines = Vec::new();
        let mut seen = BTreeSet::new();
        for (i, line) in cells.iter().enumerate() {
            let key = if by_key {
                line.first().map(|k| k.trim().to_string()).unwrap_or_default()
            } else {
                order.get(row + i).map(|(k, _)| (*k).clone()).unwrap_or_default()
            };
            if by_key && i == 0 && (key == t("Key") || key == "Key") {
                // The headings, copied with the rest.
                continue;
            }
            if key.is_empty() {
                if !by_key {
                    below += 1;
                } else if line.iter().any(|x| !x.trim().is_empty()) {
                    lines.push(tf("Line {}: it has no key.", &[&(i + 1).to_string()]));
                }
                continue;
            }
            if !seen.insert(key.clone()) {
                lines.push(tf("{}: it is there twice; the first one is taken.", &[&key]));
                continue;
            }
            let mut values = BTreeMap::new();
            for (text, c) in line.iter().skip(skip).zip(table.columns.iter().skip(first)) {
                match read(m, c.kind, text) {
                    Some(v) => {
                        values.insert(c.name.clone(), v);
                        taken += 1;
                    }
                    None => refused.push((key.clone(), c.name.clone(), text.clone(), t(refusal(c.kind)).to_string())),
                }
            }
            taken += usize::from(by_key);
            rows.push(json!({"key": key, "values": values}));
        }
        if !rows.is_empty() && !self.key_table_change(d, json!({"rows": rows})) {
            return;
        }
        for (key, name, _, why) in &refused {
            lines.push(format!("{key}, {name}: {why}"));
        }
        if over > 0 {
            lines.push(tf("{} columns more than the table has were left out.", &[&over.to_string()]));
        }
        if below > 0 {
            lines.push(tf(
                "{} rows past the last were left out: they have no key. Paste with the keys in the first column to add rows.",
                &[&below.to_string()],
            ));
        }
        let text = if lines.is_empty() {
            tf("{} cells pasted.", &[&taken.to_string()])
        } else {
            tf("{} cells pasted, {} left out.", &[&taken.to_string(), &lines.len().to_string()])
        };
        d.say(Some((text, !lines.is_empty())));
        d.left = lines;
        for (key, name, text, why) in refused {
            d.refused.insert((key, name), (text, why));
        }
    }

    /// A file picked to bring in: the box that says what it would do.
    pub(crate) fn key_table_file(&mut self, path: PathBuf) {
        if let Some(d) = &mut self.key_tables_dialog {
            let into = Some(d.picked.clone()).filter(|n| !n.is_empty());
            d.small = Some(Small::Import { path, into, replace: false, looked: None, gone: 0, show: false });
        }
    }

    pub(crate) fn key_table_export_to(&mut self, path: &Path) {
        let Some(mut d) = self.key_tables_dialog.take() else { return };
        match self.exec("key_table_export", &json!({"name": d.picked, "path": path})) {
            Ok(r) => d.say(Some((tf("{} rows written to {}.", &[&r["rows"].to_string(), &path.display().to_string()]), false))),
            Err(e) => d.wrong(plain(&e)),
        }
        self.key_tables_dialog = Some(d);
    }

    /// The small box over the window: named, deleted, brought in.
    fn key_table_small(&mut self, ctx: &Context, d: &mut KeyTablesDialog) {
        let Some(mut small) = d.small.take() else { return };
        let model = Arc::clone(&self.session.model);
        if let Small::Import { path, into, replace, looked, gone, .. } = &mut small
            && looked.as_ref().is_none_or(|(i, r, _)| i != into || r != replace)
        {
            let mut p = json!({"path": path, "replace": replace, "check": true});
            if let Some(name) = into {
                p["name"] = json!(name);
            }
            let found = self.exec("key_table_import", &p).map_err(|e| plain(&e));
            p["replace"] = json!(true);
            let whole = if into.is_some() { self.exec("key_table_import", &p).ok() } else { None };
            *gone = whole.and_then(|r| r["removed"].as_array().map(Vec::len)).unwrap_or(0);
            *looked = Some((into.clone(), *replace, found));
        }
        let title = match &small {
            Small::Name { what: Naming::New, .. } => t("New Table"),
            Small::Name { what: Naming::Duplicate, .. } => t("Duplicate Table"),
            Small::Name { what: Naming::Rename, .. } => t("Rename Table"),
            Small::Column { was: None, .. } => t("New Column"),
            Small::Column { .. } => t("Column"),
            Small::Delete { keys, .. } => t(if keys.len() == 1 { msg!("Delete Row") } else { msg!("Delete Rows") }),
            Small::PickOn { .. } => t("Pick from This Table"),
            Small::Import { .. } => t("Import Key Table"),
        };
        let (mut ok, mut cancel, mut chosen) = (false, false, false);
        let r = Modal::new(UiId::unique("key-tables-small"), title).width(400.0).show(ctx, |ui| {
            popup::body_salted(ui, "key-tables-small-body", |ui| {
                ui.add_space(6.0);
                match &mut small {
                    Small::Name { name, error, .. } => {
                        ok |= named(ui, name);
                        wrong(ui, error);
                    }
                    Small::Column { name, kind, error, .. } => {
                        ok |= named(ui, name);
                        ui.add_space(6.0);
                        ui.label(t("Kind:"));
                        let r =
                            ComboBox::from_id_salt("key-column-kind").selected_text(t(kind_name(*kind))).width(200.0).show_ui(ui, |ui| {
                                for (k, n) in KINDS {
                                    // OK has the keys then, for Enter.
                                    chosen |= ui.selectable_value(kind, k, t(n)).clicked();
                                }
                            });
                        r.response.widget_info(|| WidgetInfo::labeled(Role::ComboBox, true, t("Kind:")));
                        wrong(ui, error);
                    }
                    Small::Delete { keys, used, with } => {
                        let one = keys.first().filter(|_| keys.len() == 1);
                        let count = keys.len().to_string();
                        if let Some(by) = used {
                            ui.label(match one {
                                Some(key) => tf("In use: {} with {}.", &[by, key]),
                                None => tf("Delete {} rows? In use: {}.", &[&count, by]),
                            });
                            ui.add_space(6.0);
                            ui.horizontal(|ui| {
                                ui.label(t("Replace with"));
                                let shown = with.clone().unwrap_or_else(|| t("(none)").to_string());
                                let r = ComboBox::from_id_salt("key-replace").selected_text(shown).width(220.0).show_ui(ui, |ui| {
                                    ui.selectable_value(with, None, t("(none)"));
                                    let rows = model.key_tables.get(&d.picked).map(KeyTable::in_order).unwrap_or_default();
                                    for (k, _) in rows.into_iter().filter(|(k, _)| !keys.contains(k)) {
                                        ui.selectable_value(with, Some(k.clone()), k);
                                    }
                                });
                                r.response.widget_info(|| WidgetInfo::labeled(Role::ComboBox, true, t("Replace with")));
                            });
                        } else {
                            ui.label(match one {
                                Some(key) => tf("Delete {}?", &[key]),
                                None => tf("Delete {} rows?", &[&count]),
                            });
                        }
                    }
                    Small::PickOn { name, scope, categories, error } => {
                        ui.label(t("Elements of these categories get a list to pick a row of the table from, in Properties."));
                        ui.add_space(6.0);
                        named(ui, name);
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            ui.radio_value(scope, Scope::Instance, t("Each element picks"));
                            ui.radio_value(scope, Scope::Type, t("Each type picks"));
                        });
                        ui.add_space(6.0);
                        ScrollArea::vertical().id_salt("key-pick-categories").max_height(220.0).show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            let mut all = PARAMETER_CATEGORIES.to_vec();
                            all.retain(|c| !key_tables::NOT_PICKED.contains(c));
                            all.sort_by_key(|c| lang::category(c, true));
                            for c in all {
                                let mut on = categories.contains(c);
                                if ui.checkbox(&mut on, lang::category(c, true)).changed() {
                                    if on {
                                        categories.insert(c.to_string());
                                    } else {
                                        categories.remove(c);
                                    }
                                }
                            }
                        });
                        wrong(ui, error);
                    }
                    Small::Import { path, into, replace, looked, gone, show } => {
                        let file = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                        let stem = path.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                        ui.label(RichText::new(file).strong());
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            ui.label(t("Into"));
                            let new = tf("A new table, {}", &[&stem]);
                            let shown = into.clone().unwrap_or_else(|| new.clone());
                            let r = ComboBox::from_id_salt("key-import-into").selected_text(shown).width(240.0).show_ui(ui, |ui| {
                                if !model.key_tables.contains_key(&stem) {
                                    ui.selectable_value(into, None, new);
                                }
                                for n in model.key_tables.keys() {
                                    ui.selectable_value(into, Some(n.clone()), n);
                                }
                            });
                            r.response.widget_info(|| WidgetInfo::labeled(Role::ComboBox, true, t("Into")));
                        });
                        if into.is_some() {
                            ui.horizontal(|ui| {
                                ui.checkbox(replace, t("Replace the whole table"));
                                if *gone > 0 {
                                    let said = match *gone {
                                        1 => t("(1 row not in the file will go)").to_string(),
                                        n => tf("({} rows not in the file will go)", &[&n.to_string()]),
                                    };
                                    ui.label(RichText::new(said).color(pal().muted));
                                }
                            });
                        }
                        ui.add_space(6.0);
                        match looked {
                            Some((.., Ok(r))) => {
                                let left = refused(r);
                                ui.horizontal_wrapped(|ui| {
                                    ui.label(expected(r));
                                    if !left.is_empty() && ui.link(t(if *show { msg!("Hide") } else { msg!("Show…") })).clicked() {
                                        *show = !*show;
                                    }
                                });
                                if *show {
                                    ScrollArea::vertical().id_salt("key-import-left").max_height(110.0).show(ui, |ui| {
                                        ui.set_width(ui.available_width());
                                        left.iter().for_each(|l| {
                                            ui.add(Label::new(l).wrap());
                                        });
                                    });
                                }
                            }
                            Some((.., Err(e))) => {
                                ui.add(Label::new(RichText::new(e.as_str()).color(pal().error)).wrap());
                            }
                            None => {}
                        }
                    }
                }
            });
            popup::footer(ui, |ui| {
                ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                    cancel = ui.button(t("Cancel")).clicked();
                    let ready = match &small {
                        Small::Import { looked, .. } => matches!(looked, Some((.., Ok(_)))),
                        Small::PickOn { categories, .. } => !categories.is_empty(),
                        _ => true,
                    };
                    let label = match &small {
                        Small::Import { .. } => t("Import"),
                        Small::Delete { .. } => t("Delete"),
                        _ => t("OK"),
                    };
                    let r = ui.add_enabled(ready, Button::new(label));
                    // Enter does it, where nothing is typed.
                    if chosen || (matches!(small, Small::Delete { .. } | Small::Import { .. }) && ready && opened(ui, r.id)) {
                        r.request_focus();
                    }
                    ok |= r.clicked();
                });
            });
        });
        if cancel || r.should_close() {
            d.cells.focus();
            return;
        }
        if ok {
            match self.key_table_ok(d, &model, &small) {
                Ok(()) => {
                    d.cells.focus();
                    return;
                }
                Err(e) => match &mut small {
                    Small::Name { error, .. } | Small::Column { error, .. } | Small::PickOn { error, .. } => *error = Some(e),
                    Small::Delete { .. } | Small::Import { .. } => {
                        d.wrong(e);
                        return;
                    }
                },
            }
        }
        d.small = Some(small);
    }

    /// What the small box asks for, done.
    fn key_table_ok(&mut self, d: &mut KeyTablesDialog, m: &Model, small: &Small) -> Result<(), String> {
        match small {
            Small::Name { what, name, .. } => {
                let name = name.trim();
                if name.is_empty() {
                    return Err(t("A table needs a name.").to_string());
                }
                if *what == Naming::Rename && name == d.picked {
                    return Ok(());
                }
                if m.key_tables.contains_key(name) {
                    return Err(tf("There is a table {} already.", &[name]));
                }
                let params = match (what, m.key_tables.get(&d.picked)) {
                    (Naming::Rename, _) => json!({"name": d.picked, "rename": name}),
                    (Naming::Duplicate, Some(t)) => {
                        let rows: Vec<Value> = t.in_order().into_iter().map(|(k, r)| json!({"key": k, "values": r.values})).collect();
                        json!({"name": name, "columns": t.columns, "rows": rows})
                    }
                    _ => json!({"name": name}),
                };
                let r = self.key_table_exec(d, "key_table", &params)?;
                if *what == Naming::Rename {
                    d.picked = name.to_string();
                    d.say(renamed(&r["renamed"], name).map(|said| (said, false)));
                } else {
                    d.pick(name);
                }
            }
            Small::Column { was, name, kind, .. } => {
                let name = name.trim();
                if name.is_empty() {
                    return Err(t("A column needs a name.").to_string());
                }
                let table = m.key_tables.get(&d.picked);
                if was.as_deref() != Some(name) && table.is_some_and(|t| t.column(name).is_some()) {
                    return Err(tf("There is a column {} already.", &[name]));
                }
                let mut params = json!({"name": d.picked, "columns": [{"name": name, "kind": kind}]});
                if let Some(was) = was.as_deref().filter(|was| *was != name) {
                    params["rename_columns"] = json!({was: name});
                }
                self.key_table_exec(d, "key_table", &params)?;
                if let Some(was) = was {
                    d.refused.retain(|(_, c), _| c != was);
                } else {
                    let (row, last) = (d.cells.picked().map_or(0, |(r, _)| r), table.map_or(0, |t| t.columns.len()) + 1);
                    if table.is_some_and(|t| row < t.rows.len()) {
                        d.cells.pick(row, last);
                    }
                }
            }
            Small::Delete { keys, used, with } => {
                let mut params = json!({"name": d.picked, "remove_rows": keys});
                if used.is_some() {
                    params["replace"] = json!(with);
                }
                self.key_table_exec(d, "key_table", &params)?;
                d.refused.retain(|(k, _), _| !keys.contains(k));
                d.say(None);
            }
            Small::PickOn { name, scope, categories, .. } => {
                let params = json!({"name": name.trim(), "kind": "key", "table": d.picked, "scope": scope, "categories": categories});
                self.key_table_exec(d, "parameter", &params)?;
                d.say(Some((tf("{} is in Properties now.", &[name.trim()]), false)));
            }
            Small::Import { path, into, replace, .. } => {
                let mut params = json!({"path": path, "replace": replace});
                if let Some(name) = into {
                    params["name"] = json!(name);
                }
                let r = self.key_table_exec(d, "key_table_import", &params)?;
                if let Some(name) = r["name"].as_str().filter(|n| *n != d.picked) {
                    d.pick(name);
                }
                d.refused.clear();
                let left = refused(&r);
                d.say(Some((counted(&r, r["removed"].as_array().map_or(0, Vec::len)), !left.is_empty())));
                d.left = left;
            }
        }
        Ok(())
    }
}

/// The rows of a file an import can't read, each with why.
fn refused(r: &Value) -> Vec<String> {
    let line = |x: &Value| plainly(&x["row"].to_string(), x["why"].as_str().unwrap_or_default());
    r["refused"].as_array().map(|rows| rows.iter().map(line).collect()).unwrap_or_default()
}

/// The engine's reason for row `row` in the window's words: "Row 4, Storage: SF per Person needs a number, not \"lots\"".
fn plainly(row: &str, why: &str) -> String {
    // `Storage`: `SF per Person` holds number, not `lots`
    let parts: Vec<&str> = why.splitn(6, '`').collect();
    if let ["", key, ": ", column, holds, typed] = parts[..]
        && let Some(needs) = needs(holds)
    {
        return tf(needs, &[row, key, column, typed.strip_suffix('`').unwrap_or(typed)]);
    }
    tf("Row {}: {}", &[row, &why.replace('`', "")])
}

/// What a column that ` holds number, not ` something else says of it.
fn needs(holds: &str) -> Option<&'static str> {
    Some(match holds.strip_prefix(" holds ")?.strip_suffix(", not ")? {
        "number" => msg!("Row {}, {}: {} needs a number, not \"{}\""),
        "integer" => msg!("Row {}, {}: {} needs a whole number, not \"{}\""),
        "length" => msg!("Row {}, {}: {} needs a length, not \"{}\""),
        "area" => msg!("Row {}, {}: {} needs an area, not \"{}\""),
        "volume" => msg!("Row {}, {}: {} needs a volume, not \"{}\""),
        "angle" => msg!("Row {}, {}: {} needs an angle, not \"{}\""),
        "yes/no" => msg!("Row {}, {}: {} needs Yes or No, not \"{}\""),
        _ => return None,
    })
}

fn count_refused(r: &Value) -> u64 {
    r["refused"].as_array().map_or(0, Vec::len) as u64 + r["more_refused"].as_u64().unwrap_or(0)
}

/// What an import would do: "Will add 1, change 1, leave 0 as they are; 1 can't be read".
fn expected(r: &Value) -> String {
    let n = |k: &str| r[k].as_u64().unwrap_or(0).to_string();
    let mut out = tf("Will add {}, change {}, leave {} as they are", &[&n("added"), &n("changed"), &n("unchanged")]);
    if count_refused(r) > 0 {
        out.push_str(&tf("; {} can't be read", &[&count_refused(r).to_string()]));
    }
    out
}

/// What an import did: "3 added, 5 changed, 40 unchanged, 2 refused".
fn counted(r: &Value, gone: usize) -> String {
    let n = |k: &str| r[k].as_u64().unwrap_or(0).to_string();
    let refused = count_refused(r);
    let mut out =
        tf("{} added, {} changed, {} unchanged, {} refused", &[&n("added"), &n("changed"), &n("unchanged"), &refused.to_string()]);
    if gone > 0 {
        out.push_str(&tf(", {} deleted", &[&gone.to_string()]));
    }
    out
}

/// A name's field, given the keys as its box opens. Whether Enter was pressed in it.
fn named(ui: &mut Ui, name: &mut String) -> bool {
    let l = ui.label(t("Name:"));
    let r = ui.add(TextEdit::singleline(name).desired_width(f32::INFINITY)).labelled_by(l.id);
    if opened(ui, r.id) {
        r.request_focus();
        // All of it, for the name suggested to be typed over.
        let mut state = TextEdit::load_state(ui.ctx(), r.id).unwrap_or_default();
        state.cursor.set_char_range(Some(CCursorRange::two(CCursor::new(0), CCursor::new(name.chars().count()))));
        state.store(ui.ctx(), r.id);
    }
    r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter))
}

/// Whether widget `id` is drawn anew: not in the frame before.
fn opened(ui: &Ui, id: UiId) -> bool {
    let frame = ui.ctx().cumulative_frame_nr();
    let last = ui.data_mut(|d| {
        let last = d.get_temp::<u64>(id.with("opened"));
        d.insert_temp(id.with("opened"), frame);
        last
    });
    last.is_none_or(|n| n + 1 < frame)
}

fn wrong(ui: &mut Ui, error: &Option<String>) {
    if let Some(e) = error {
        ui.add_space(4.0);
        ui.add(Label::new(RichText::new(e).color(pal().error)).wrap());
    }
}

fn naming(m: &Model, what: Naming, picked: &str) -> Small {
    let taken = |n: &str| m.key_tables.contains_key(n);
    let name = match what {
        Naming::New => free(t("Table"), taken),
        Naming::Duplicate => free(picked, taken),
        Naming::Rename => picked.to_string(),
    };
    Small::Name { what, name, error: None }
}

fn deleting(m: &Model, table: &str, keys: Vec<String>) -> Small {
    let mut by: BTreeMap<String, usize> = BTreeMap::new();
    for (what, n) in keys.iter().flat_map(|k| key_tables::pickers(m, table, k)) {
        *by.entry(what).or_insert(0) += n;
    }
    // "12 Rooms, 2 Types".
    let said = |(what, n): (&String, &usize)| {
        let many = *n != 1;
        let what = match what.as_str() {
            "type" => t(if many { msg!("Types") } else { msg!("Type") }).to_string(),
            what => lang::category(what, many),
        };
        format!("{n} {what}")
    };
    let used = Some(by.iter().map(said).collect::<Vec<_>>().join(", ")).filter(|s| !s.is_empty());
    Small::Delete { keys, used, with: None }
}

/// The left column: the tables, each with what uses it, and what is done to the one picked.
fn tables(ui: &mut Ui, d: &KeyTablesDialog, m: &Model, picked: &mut Option<String>, small: &mut Option<Small>, remove: &mut bool) {
    let row = ui.spacing().interact_size.y;
    let foot = 2.0 * row + 3.0 * ui.spacing().item_spacing.y + 4.0;
    ScrollArea::vertical()
        .id_salt("key-tables-list")
        .auto_shrink([false, false])
        .max_height((ui.available_height() - foot).max(60.0))
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            for (name, table) in m.key_tables.iter() {
                let width = ui.available_width();
                let on = *name == d.picked;
                let frame = egui::Frame::new().inner_margin(egui::Margin::symmetric(8, 5)).corner_radius(3).fill(if on {
                    pal().select_fill
                } else {
                    egui::Color32::TRANSPARENT
                });
                let r = frame
                    .show(ui, |ui| {
                        ui.set_width(width - 16.0);
                        ui.spacing_mut().item_spacing.y = 1.0;
                        ui.add(Label::new(name).truncate().selectable(false));
                        ui.add(Label::new(RichText::new(about(m, name, table)).small().color(pal().muted)).wrap().selectable(false));
                    })
                    .response
                    .interact(Sense::click());
                r.widget_info(|| WidgetInfo::selected(Role::Button, true, on, tf("Table {}", &[name])));
                if r.clicked() && !on {
                    *picked = Some(name.clone());
                }
            }
        });
    ui.add_space(4.0);
    let some = m.key_tables.contains_key(&d.picked);
    let picks = key_tables::picks_of(m, &d.picked);
    let width = (LIST - ui.spacing().item_spacing.x) / 2.0;
    let button = |ui: &mut Ui, on: bool, label: &str| ui.add_enabled(on, Button::new(t(label)).min_size(vec2(width, 0.0)));
    ui.horizontal(|ui| {
        if button(ui, true, msg!("New…")).clicked() {
            *small = Some(naming(m, Naming::New, ""));
        }
        if button(ui, some, msg!("Duplicate…")).clicked() {
            *small = Some(naming(m, Naming::Duplicate, &d.picked));
        }
    });
    ui.horizontal(|ui| {
        if button(ui, some, msg!("Rename…")).clicked() {
            *small = Some(naming(m, Naming::Rename, &d.picked));
        }
        let r = button(ui, some && picks.is_empty(), msg!("Delete Table"));
        let r = r.on_disabled_hover_text(if some { tf("{} picks from it.", &[&picks.join(", ")]) } else { String::new() });
        *remove |= r.clicked();
    });
}

/// The right side: the grid, and the line under it.
fn right(ui: &mut Ui, d: &mut KeyTablesDialog, m: &Model, table: &KeyTable, did: &mut Vec<Did>, small: &mut Option<Small>) {
    let picks = key_tables::picks_of(m, &d.picked);
    ui.horizontal(|ui| {
        ui.label(RichText::new(&d.picked).strong());
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            // The next step for a table nothing picks from.
            let button = if picks.is_empty() {
                Button::new(RichText::new(t("Use On…")).color(Color32::WHITE).strong()).fill(pal().accent)
            } else {
                Button::new(t("Use On…"))
            };
            if ui.add(button).on_hover_text(t("Choose what picks from this table: rooms, doors and so on")).clicked() {
                let name = free(&d.picked, |n| m.parameters.contains_key(n));
                *small = Some(Small::PickOn { name, scope: Scope::Instance, categories: BTreeSet::new(), error: None });
            }
            if picks.is_empty() {
                ui.label(RichText::new(t("Nothing picks from it yet")).color(pal().muted));
            }
        });
    });
    let rows = table.in_order();
    let used = d.used.as_ref().map(|(_, _, used)| used);
    let told = used.is_some_and(|u| !u.is_empty());
    let font = egui::TextStyle::Body.resolve(ui.style());
    let wide = |ui: &Ui, text: &str| ui.painter().layout_no_wrap(text.to_string(), font.clone(), pal().text).size().x;
    let mut columns = vec![Column { name: t("Key").to_string(), unit: String::new(), holds: Holds::Text, told: false, width: 170.0 }];
    for c in &table.columns {
        let holds = match c.kind {
            ParameterKind::Text | ParameterKind::Key | ParameterKind::Image => Holds::Text,
            ParameterKind::YesNo => Holds::Tick,
            _ => Holds::Number,
        };
        let unit = unit(m, c.kind);
        let least = if holds == Holds::Text { 150.0 } else { 90.0 };
        let width = (wide(ui, &c.name) + wide(ui, &unit) + 24.0).clamp(least, 320.0);
        columns.push(Column { name: c.name.clone(), unit, holds, told: false, width });
    }
    if told {
        let name = t("Used by").to_string();
        let width = wide(ui, &name) + 24.0;
        columns.push(Column { name, unit: String::new(), holds: Holds::Number, told: true, width });
    }
    let at = |r: usize, c: usize| (rows.get(r).map_or("", |(k, _)| k.as_str()), c.checked_sub(1).and_then(|c| table.columns.get(c)));
    let text = |r: usize, c: usize| match at(r, c) {
        (key, _) if c == 0 => key.to_string(),
        (_, Some(x)) => match rows.get(r).and_then(|(_, r)| r.values.get(&x.name)) {
            None => String::new(),
            v => said(m, x.kind, v),
        },
        (key, None) => used.and_then(|u| u.get(key)).map_or_else(String::new, ToString::to_string),
    };
    let refused = |r: usize, c: usize| {
        let (key, column) = at(r, c);
        let name = column.map(|c| c.name.as_str()).unwrap_or_default();
        if c > table.columns.len() || key.is_empty() {
            return None;
        }
        d.refused.get(&(key.to_string(), name.to_string())).map(|(text, _)| text.clone())
    };
    let grid = Grid {
        columns: &columns,
        rows: rows.len(),
        text: &text,
        refused: &refused,
        tail: t("Click to add a row"),
        live: d.small.is_none(),
        fixed: false,
        tree: None,
        picks: None,
    };
    let foot = if d.show_left { 110.0 } else { 26.0 };
    let size = vec2(ui.available_width(), (ui.available_height() - foot).max(80.0));
    let done = d.cells.show(ui, UiId::unique(("key-table-grid", d.picked.as_str())), size, &grid);
    did.extend(done);
    // What is wrong with the cell picked, before what was last said.
    let why = d.cells.picked().and_then(|(r, c)| {
        let (key, column) = at(r, c);
        d.refused.get(&(key.to_string(), column.map(|c| c.name.clone()).unwrap_or_default())).map(|(_, why)| (why.clone(), true))
    });
    ui.horizontal(|ui| {
        if let Some((text, error)) = why.or_else(|| d.message.clone()) {
            ui.label(RichText::new(text).color(if error { pal().error } else { pal().text }));
        }
        if !d.left.is_empty() && ui.link(t(if d.show_left { msg!("Hide refused") } else { msg!("Show refused") })).clicked() {
            d.show_left = !d.show_left;
        }
    });
    if d.show_left {
        ScrollArea::vertical().id_salt("key-table-left").auto_shrink([false, false]).max_height(80.0).show(ui, |ui| {
            d.left.iter().for_each(|l| {
                ui.label(l);
            });
        });
    }
}

/// What a pick's drop-down asks for.
pub(crate) enum Picked {
    Nothing,
    Key(String),
    EditTable,
}

/// The drop-down a pick is given in: "(none)" first, each key with what the table's first column says of it, a box to search a
/// long table, and with `edit` "Edit Table…" last. `now` is the key picked, none where nothing is, `varies` where they differ.
#[expect(clippy::too_many_arguments)]
pub(crate) fn pick_list(
    ui: &mut Ui,
    salt: impl std::hash::Hash + std::fmt::Debug,
    m: &Model,
    table: &str,
    now: Option<&str>,
    varies: bool,
    edit: bool,
    label: &str,
) -> Option<Picked> {
    let none = KeyTable::default();
    let found = m.key_tables.get(table).unwrap_or(&none);
    let first = found.columns.first();
    let beside = |r: &key_tables::Row| {
        first.map_or_else(String::new, |c| match r.values.get(&c.name) {
            Some(v) if c.kind == ParameterKind::YesNo => t(if v == &json!(true) { "Yes" } else { "No" }).to_string(),
            v => said(m, c.kind, v),
        })
    };
    let rows = || found.in_order().into_iter().map(|(k, r)| (k.as_str(), beside(r))).collect();
    let words = Words { label, nothing: t("(none)"), edit: edit.then(|| t("Edit Table…")) };
    pick_row(ui, salt, (found.rows.len(), &rows), now, varies, &words)
}

/// What a list to pick from is called, what it says for nothing picked, and its last line, which goes to the list itself.
pub(crate) struct Words<'a> {
    pub(crate) label: &'a str,
    pub(crate) nothing: &'a str,
    pub(crate) edit: Option<&'a str>,
}

/// [`pick_list`] of any rows: how many there are, and each one's key and what is said beside it, asked while the list is open.
pub(crate) fn pick_row<'a>(
    ui: &mut Ui,
    salt: impl std::hash::Hash + std::fmt::Debug,
    (count, rows): (usize, &dyn Fn() -> Vec<(&'a str, String)>),
    now: Option<&str>,
    varies: bool,
    words: &Words<'_>,
) -> Option<Picked> {
    let nothing = words.nothing;
    let shown = match now {
        _ if varies => RichText::new(t("<varies>")).color(pal().muted),
        Some(k) => RichText::new(k),
        None => RichText::new(nothing).color(pal().muted),
    };
    let salt = UiId::unique(("key-pick", salt));
    let mut out = None;
    let width = (ui.available_width() - 4.0).max(60.0);
    let r = ComboBox::from_id_salt(salt)
        .selected_text(shown)
        .width(width)
        .truncate()
        .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
        .show_ui(ui, |ui| {
            ui.set_min_width(width.max(200.0));
            let search_id = salt.with("search");
            let mut search = ui.data(|d| d.get_temp::<String>(search_id)).unwrap_or_default();
            // The row the arrows are on, which Enter takes: the first one found, once something is typed.
            let mut at = ui.data(|d| d.get_temp::<Option<usize>>(search_id)).flatten();
            let (mut moved, mut enter) = (0i32, false);
            if count > UNSEARCHED {
                ui.input_mut(|i| {
                    moved = i.count_and_consume_key(Modifiers::NONE, Key::ArrowDown) as i32
                        - i.count_and_consume_key(Modifiers::NONE, Key::ArrowUp) as i32;
                });
                let r = ui.add(TextEdit::singleline(&mut search).hint_text(t("Search")).desired_width(f32::INFINITY));
                if opened(ui, r.id) {
                    r.request_focus();
                    (search, at) = (String::new(), None);
                    ui.data_mut(|d| d.remove::<String>(search_id));
                }
                if r.changed() {
                    ui.data_mut(|d| d.insert_temp(search_id, search.clone()));
                    at = (!search.trim().is_empty()).then_some(0);
                }
                enter = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            } else {
                search.clear();
            }
            let find = search.trim().to_lowercase();
            if find.is_empty() && ui.selectable_label(now.is_none() && !varies, RichText::new(nothing).color(pal().muted)).clicked() {
                out = Some(Picked::Nothing);
            }
            let found: Vec<(&str, String)> = rows()
                .into_iter()
                .filter(|(k, b)| find.is_empty() || k.to_lowercase().contains(&find) || b.to_lowercase().contains(&find))
                .collect();
            let last = found.len().min(LISTED);
            if moved != 0 && last > 0 {
                at = Some(at.map_or(0, |a| a.saturating_add_signed(moved as isize)).min(last - 1));
            }
            at = at.filter(|a| *a < last);
            ui.data_mut(|d| d.insert_temp(search_id, at));
            if enter && let Some((k, _)) = at.and_then(|a| found.get(a)) {
                out = Some(Picked::Key(k.to_string()));
            }
            for (i, (k, beside)) in found.iter().take(LISTED).enumerate() {
                let on = now == Some(*k);
                let weak = RichText::new(beside).color(pal().muted);
                let row = Button::selectable(on, (*k, egui::Atom::grow(), weak)).min_size(vec2(ui.available_width(), 0.0));
                let r = ui.add(row);
                if at == Some(i) {
                    ui.painter().rect_stroke(r.rect, 3.0, Stroke::new(1.0, pal().accent_ink), StrokeKind::Inside);
                    if moved != 0 {
                        r.scroll_to_me(None);
                    }
                }
                r.widget_info(|| WidgetInfo::selected(Role::Button, true, on, *k));
                if r.clicked() {
                    out = Some(Picked::Key(k.to_string()));
                }
            }
            if found.len() > LISTED {
                ui.label(RichText::new(tf("{} more: type to find one", &[&(found.len() - LISTED).to_string()])).color(pal().muted));
            }
            if let Some(edit) = words.edit {
                ui.separator();
                if ui.selectable_label(false, edit).clicked() {
                    out = Some(Picked::EditTable);
                }
            }
            if out.is_some() {
                ui.data_mut(|d| d.remove::<String>(search_id));
                ui.close();
            }
        });
    r.response.widget_info(|| {
        let mut info = WidgetInfo::labeled(Role::ComboBox, true, words.label);
        info.current_text_value = Some(now.unwrap_or_default().to_string());
        info
    });
    out
}

/// What row `key` of `table` says, column by column: a dash where it says nothing, or no row is picked.
pub(crate) fn row_said(m: &Model, table: &str, key: Option<&str>) -> Vec<(String, String)> {
    let Some(found) = m.key_tables.get(table) else { return Vec::new() };
    let row = key.and_then(|k| found.rows.get(k));
    found
        .columns
        .iter()
        .map(|c| {
            let text = match row.and_then(|r| r.values.get(&c.name)) {
                None => "–".to_string(),
                Some(v) if c.kind == ParameterKind::YesNo => t(if v == &json!(true) { "Yes" } else { "No" }).to_string(),
                Some(v) => parameter_text(c.kind, v, m, true),
            };
            (c.name.clone(), text)
        })
        .collect()
}
