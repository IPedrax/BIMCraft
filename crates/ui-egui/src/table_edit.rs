//! A TextTable, legend or note block edited in a dialog: its title, width, Markdown table or
//! headings, and its items. Apply runs `table`, `legend` or `note_block` with the id, so the
//! model, not the dialog, is what is kept.

use bimcraft_core::geom::P2;
use bimcraft_core::model::{Element, Id, Model};
use bimcraft_core::table::{Align, Cell, Column as TableColumn, GRAPHIC_SCHEDULE_COLUMNS, MAX_WALL_AROUND, Table, TableKind, TableStyle};
use egui::{Context, DragValue, Key, Modifiers, ScrollArea, TextEdit};
use serde_json::{Value, json};

use crate::BimApp;
use crate::lang::{category, t, tf};
use crate::popup::Modal;

/// A table open for editing: what the fields say, and the cells as they were, so a cell whose text
/// didn't change keeps its source (a parameter, a schedule total or a formula).
pub(crate) struct TableEditor {
    id: Id,
    kind: TableKind,
    title: String,
    width: f64,
    category: String,
    types: String,
    style: TableStyle,
    /// A graphic schedule's first column heading and width, its types and its data columns.
    graphic_heading: String,
    graphic_width: f64,
    /// Whether it shows a piece of wall round each opening, and how much on each side, mm.
    graphic_wall: bool,
    graphic_wall_around: f64,
    graphic_all_types: bool,
    graphic_types: Vec<String>,
    graphic_columns: Vec<TableColumn>,
    /// A legend's headings, separated by `|`.
    headings: String,
    /// A TextTable as Markdown: a header line, an optional `---` line, then one line a row.
    markdown: String,
    /// Each column's width in mm (0: as wide as its cells) and alignment.
    widths: Vec<f64>,
    aligns: Vec<Align>,
    items: String,
    original: Vec<Vec<Cell>>,
    error: Option<String>,
}

/// The table an editor shows: a table annotation, or a Graphic Schedule view's content.
fn table_for_edit(m: &Model, id: Id) -> Option<Table> {
    match m.elements.get(id) {
        Some(Element::Table(t)) => Some(t.clone()),
        Some(Element::Schedule(sc)) => sc.graphic.as_ref().map(|g| g.table(m)),
        _ => None,
    }
}

impl TableEditor {
    pub(crate) fn of(m: &Model, id: Id) -> Option<TableEditor> {
        let t = table_for_edit(m, id)?;
        let graphic = t.kind == TableKind::GraphicSchedule;
        let headings_from = usize::from(graphic);
        Some(TableEditor {
            id,
            kind: t.kind,
            title: t.title.clone(),
            width: t.width,
            category: t.category.clone(),
            types: t.types.join(", "),
            style: t.style.clone(),
            graphic_heading: t.columns.first().map(|c| c.heading.clone()).unwrap_or_default(),
            graphic_width: t.columns.first().map(|c| c.width).unwrap_or(0.0),
            graphic_wall: t.wall_around > 0.0,
            graphic_wall_around: if t.wall_around > 0.0 {
                t.wall_around
            } else if m.units.imperial() {
                304.8
            } else {
                300.0
            },
            graphic_all_types: graphic && t.types.is_empty(),
            graphic_types: if graphic { t.types.clone() } else { Vec::new() },
            graphic_columns: if graphic { t.columns.iter().skip(1).cloned().collect() } else { Vec::new() },
            headings: t.columns.iter().skip(headings_from).map(|c| c.heading.clone()).collect::<Vec<_>>().join(" | "),
            markdown: markdown(&t),
            widths: t.columns.iter().skip(headings_from).map(|c| c.width).collect(),
            aligns: t.columns.iter().skip(headings_from).map(|c| c.align).collect(),
            items: t.items.join("\n"),
            original: t.rows.clone(),
            error: None,
        })
    }

    /// The table as the fields say, its cells' sources kept where their text stands.
    fn table(&self, m: &Model) -> Table {
        let Some(was) = table_for_edit(m, self.id) else { return Table::default() };
        let mut t = was;
        t.title = self.title.clone();
        t.width = self.width.max(0.0);
        match t.kind {
            TableKind::Table => {
                let (widths, mut headings, rows) = parse_markdown(&self.markdown);
                let columns = headings.len().max(rows.iter().map(Vec::len).max().unwrap_or(0)).max(widths.len()).max(1);
                headings.resize(columns, String::new());
                t.columns = headings
                    .iter()
                    .enumerate()
                    .map(|(i, h)| {
                        let mut c = t.columns.get(i).cloned().unwrap_or_default();
                        c.heading = h.clone();
                        c.width = widths.get(i).copied().unwrap_or(0.0);
                        c.align = self.aligns.get(i).copied().unwrap_or_default();
                        c
                    })
                    .collect();
                t.rows = rows
                    .iter()
                    .enumerate()
                    .map(|(r, row)| {
                        (0..columns)
                            .map(|c| {
                                let text = row.get(c).cloned().unwrap_or_default();
                                match self.original.get(r).and_then(|row| row.get(c)) {
                                    Some(old) if old.value == text => old.clone(),
                                    _ => Cell::literal(text),
                                }
                            })
                            .collect()
                    })
                    .collect();
            }
            TableKind::Legend => {
                let headings = split_headings(&self.headings);
                t.columns = headings
                    .iter()
                    .enumerate()
                    .map(|(i, h)| {
                        let mut c = t.columns.get(i).cloned().unwrap_or_default();
                        c.heading = h.clone();
                        c.width = self.widths.get(i).copied().unwrap_or(0.0);
                        c.align = self.aligns.get(i).copied().unwrap_or_default();
                        c
                    })
                    .collect();
            }
            TableKind::GraphicSchedule => {
                let mut g = t.columns.first().cloned().unwrap_or_default();
                g.heading = self.graphic_heading.clone();
                g.width = self.graphic_width;
                t.columns = vec![g];
                t.columns.extend(self.graphic_columns.iter().cloned());
                t.wall_around = self.wall_around();
                t.category = self.category.clone();
                t.types = if self.graphic_all_types { Vec::new() } else { self.graphic_types.clone() };
            }
            TableKind::Notes => {}
        }
        t
    }

    /// How much wall a graphic schedule shows round each opening, mm; 0, none.
    fn wall_around(&self) -> f64 {
        if self.graphic_wall { self.graphic_wall_around } else { 0.0 }
    }

    fn style_json(&self) -> Value {
        serde_json::to_value(&self.style).unwrap_or_else(|_| json!({}))
    }

    fn command(&self, m: &Model) -> (&'static str, Value) {
        if self.kind == TableKind::GraphicSchedule {
            let types: Vec<String> = if self.graphic_all_types { Vec::new() } else { self.graphic_types.clone() };
            let columns: Vec<Value> = self
                .graphic_columns
                .iter()
                .map(|c| {
                    let mut v = json!({"heading": c.heading});
                    if !c.label.trim().is_empty() {
                        v["label"] = json!(c.label.trim());
                    }
                    if c.width > 0.0 {
                        v["width"] = json!(c.width);
                        v["align"] = json!(c.align);
                    }
                    v
                })
                .collect();
            return (
                "graphic_schedule",
                json!({"id": self.id, "title": self.title, "width": self.width.max(0.0), "style": self.style_json(),
                       "category": self.category, "types": types, "graphic_heading": self.graphic_heading,
                       "graphic_width": self.graphic_width, "wall_around": self.wall_around(), "columns": columns}),
            );
        }
        if self.kind == TableKind::Legend {
            let types: Vec<&str> = self.types.split(',').map(str::trim).filter(|t| !t.is_empty()).collect();
            // A new legend is of walls: of a category with no thickness instead, it doesn't keep an empty column for one.
            let changed = matches!(m.elements.get(self.id), Some(Element::Table(t)) if t.category != self.category);
            let bare = changed && !bimcraft_core::table::has_thickness(&self.category);
            let columns: Vec<Value> = split_headings(&self.headings)
                .iter()
                .enumerate()
                .filter(|(_, heading)| !(bare && heading.to_lowercase().contains("thick")))
                .map(|(i, heading)| {
                    let width = self.widths.get(i).copied().unwrap_or(0.0);
                    if width > 0.0 {
                        json!({"heading": heading, "width": width, "align": self.aligns.get(i).copied().unwrap_or_default()})
                    } else {
                        json!({"heading": heading})
                    }
                })
                .collect();
            return (
                "legend",
                json!({"id": self.id, "title": self.title, "width": self.width.max(0.0), "style": self.style_json(),
                       "category": self.category, "types": types, "columns": columns}),
            );
        }
        if self.kind == TableKind::Notes {
            let items: Vec<&str> = self.items.lines().map(str::trim).filter(|i| !i.is_empty()).collect();
            return (
                "note_block",
                json!({"id": self.id, "title": self.title, "width": self.width.max(0.0), "style": self.style_json(), "items": items}),
            );
        }
        let t = self.table(m);
        let columns: Vec<Value> = t
            .columns
            .iter()
            .map(|c| {
                if c.width > 0.0 {
                    json!({"heading": c.heading, "width": c.width, "align": c.align})
                } else {
                    json!({"heading": c.heading})
                }
            })
            .collect();
        let rows: Vec<Value> = t
            .rows
            .iter()
            .map(|r| Value::Array(r.iter().map(|c| serde_json::to_value(c).unwrap_or_else(|_| Value::String(c.value.clone()))).collect()))
            .collect();
        (
            "table",
            json!({"id": self.id, "title": self.title, "width": self.width.max(0.0), "style": self.style_json(), "columns": columns, "rows": rows}),
        )
    }
}

/// A table as a Markdown table: a heading line, a `---` line and a line for each row.
fn markdown(t: &Table) -> String {
    let columns = t.columns.len().max(t.rows.iter().map(Vec::len).max().unwrap_or(0)).max(1);
    let widths: Vec<String> = (0..columns)
        .map(|i| {
            let w = t.columns.get(i).map_or(0.0, |c| c.width);
            if w > 0.0 { format!("{w}") } else { "0".to_string() }
        })
        .collect();
    let headings: Vec<String> = (0..columns).map(|i| t.columns.get(i).map_or(String::new(), |c| c.heading.clone())).collect();
    let mut out = format!("| {} |\n", widths.join(" | "));
    out.push_str(&format!("| {} |\n", headings.iter().map(|h| md_cell(h)).collect::<Vec<_>>().join(" | ")));
    out.push_str(&format!("|{}|\n", headings.iter().map(|_| " --- ").collect::<Vec<_>>().join("|")));
    for row in &t.rows {
        let cells: Vec<String> = (0..columns).map(|i| md_cell(row.get(i).map_or("", |c| c.value.as_str()))).collect();
        out.push_str(&format!("| {} |\n", cells.join(" | ")));
    }
    out
}

/// A cell as Markdown: a pipe is escaped, and a line break is a space.
fn md_cell(s: &str) -> String {
    s.replace('\\', "\\\\").replace('|', "\\|").replace('\n', " ")
}

/// A Markdown table read as `(headings, rows)`. A line without pipes is read by tabs, so a pasted
/// TSV still works. A `---` line after the heading is skipped.
fn parse_markdown(text: &str) -> (Vec<f64>, Vec<String>, Vec<Vec<String>>) {
    let mut lines = text.lines().map(str::trim).filter(|line| !line.is_empty());
    let Some(first) = lines.next() else { return (Vec::new(), Vec::new(), Vec::new()) };
    let first_cells = split_row(first);
    // The first line is the widths when every cell is a number; otherwise it is the heading, as
    // in the first version of this editor.
    let (widths, headings) = if first_cells.iter().all(|c| c.is_empty() || c.parse::<f64>().is_ok()) {
        let widths = first_cells.iter().map(|c| c.parse::<f64>().unwrap_or(0.0)).collect();
        let headings = lines.next().map(split_row).unwrap_or_default();
        (widths, headings)
    } else {
        (Vec::new(), first_cells)
    };
    let mut rows = Vec::new();
    let mut seen_separator = false;
    for line in lines {
        let cells = split_row(line);
        if !seen_separator && rows.is_empty() && is_separator(&cells) {
            seen_separator = true;
            continue;
        }
        rows.push(cells);
    }
    (widths, headings, rows)
}

/// One Markdown row's cells, its outer pipes taken off; `\|` is a pipe in a cell.
fn split_row(line: &str) -> Vec<String> {
    let line = line.trim();
    if !line.contains('|') {
        return line.split('\t').map(|c| c.trim().to_string()).collect();
    }
    let body = line.strip_prefix('|').unwrap_or(line);
    let body = body.strip_suffix('|').unwrap_or(body);
    let mut cells = Vec::new();
    let mut cell = String::new();
    let mut chars = body.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' if chars.peek() == Some(&'|') => {
                chars.next();
                cell.push('|');
            }
            '|' => {
                cells.push(cell.trim().to_string());
                cell.clear();
            }
            _ => cell.push(c),
        }
    }
    cells.push(cell.trim().to_string());
    cells
}

/// Whether every cell is a Markdown alignment rule (`---`, `:---`, `---:`, `:---:`).
fn is_separator(cells: &[String]) -> bool {
    !cells.is_empty() && cells.iter().all(|c| !c.is_empty() && c.chars().all(|ch| matches!(ch, '-' | ':' | ' ')) && c.contains('-'))
}

/// Legend headings: `|`-separated, with a tab-separated pasted line still read.
fn split_headings(s: &str) -> Vec<String> {
    if s.contains('|') {
        s.split('|').map(str::trim).filter(|h| !h.is_empty()).map(String::from).collect()
    } else {
        s.split('\t').map(str::trim).filter(|h| !h.is_empty()).map(String::from).collect()
    }
}

/// The categories a legend can be of, those the project has types of, by the names they are shown under.
fn legend_categories(m: &Model) -> Vec<(&'static str, String)> {
    const OTHERS: [&str; 19] = [
        "wall",
        "floor",
        "hardscape",
        "roof",
        "ceiling",
        "door",
        "window",
        "column",
        "structuralcolumn",
        "footing",
        "stair",
        "ramp",
        "railing",
        "fascia",
        "curtainpanel",
        "mullion",
        "cornermullion",
        "toposolid",
        "region",
    ];
    let every = OTHERS.into_iter().chain(bimcraft_core::model::RUN_CATEGORIES);
    let mut out: Vec<_> = every.filter(|c| !m.type_names(c).is_empty()).map(|c| (c, category(c, true))).collect();
    out.sort_by(|a, b| a.1.cmp(&b.1));
    out
}

impl BimApp {
    /// A new text table, legend or note block of `kind` at `at` on sheet `sheet`, opened in its editor.
    pub(crate) fn place_table(&mut self, sheet: Id, at: P2, kind: TableKind) {
        let (command, params) = match kind {
            TableKind::Table => (
                "table",
                json!({"sheet": sheet, "at": [at.0, at.1],
                       "columns": [{"heading": "Item"}, {"heading": "Quantity"}],
                       "rows": [["", ""]]}),
            ),
            TableKind::Legend => {
                ("legend", json!({"sheet": sheet, "at": [at.0, at.1], "category": "wall", "columns": ["Type", "Thickness"]}))
            }
            TableKind::Notes => ("note_block", json!({"sheet": sheet, "at": [at.0, at.1], "width": 90.0, "items": ["Note"]})),
            TableKind::GraphicSchedule => return,
        };
        if let Some(made) = self.run(command, params)
            && let Some(id) = made["id"].as_u64()
        {
            self.open_table_editor(id);
        }
    }

    /// [`place_table`] in a view of its own (a drafting view), in the view's millimetres.
    pub(crate) fn place_table_in_view(&mut self, view: Id, at: P2, kind: TableKind) {
        let (command, params) = match kind {
            TableKind::Table => (
                "table",
                json!({"view": view, "at": [at.0, at.1],
                       "columns": [{"heading": "Item"}, {"heading": "Quantity"}],
                       "rows": [["", ""]]}),
            ),
            TableKind::Legend => {
                ("legend", json!({"view": view, "at": [at.0, at.1], "category": "wall", "columns": ["Type", "Thickness"]}))
            }
            TableKind::Notes => ("note_block", json!({"view": view, "at": [at.0, at.1], "width": 90.0, "items": ["Note"]})),
            TableKind::GraphicSchedule => return,
        };
        if let Some(made) = self.run(command, params)
            && let Some(id) = made["id"].as_u64()
        {
            self.open_table_editor(id);
        }
    }

    pub(crate) fn open_table_editor(&mut self, id: Id) {
        self.table_edit = TableEditor::of(&self.session.model, id);
        self.selection = vec![id];
    }

    pub(crate) fn table_editor_window(&mut self, ctx: &Context) {
        if self.table_edit.is_some() && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            self.table_edit = None;
            self.set_tool(crate::Tool::Modify);
            return;
        }
        let Some(edit) = &mut self.table_edit else { return };
        let kind = edit.kind;
        let name = match kind {
            TableKind::Table => t("TextTable"),
            TableKind::Legend => t("Legend"),
            TableKind::Notes => t("Note Block"),
            TableKind::GraphicSchedule => t("Graphic Schedule"),
        };
        let cat_names = [crate::lang::category("door", false), crate::lang::category("window", false)];
        let units = self.session.model.units;
        let options: Vec<String> = GRAPHIC_SCHEDULE_COLUMNS.iter().map(|c| (*c).to_string()).collect();
        let door_types: Vec<String> =
            bimcraft_core::table::opening_types(&self.session.model, "door").into_iter().map(|e| e.label).collect();
        let window_types: Vec<String> =
            bimcraft_core::table::opening_types(&self.session.model, "window").into_iter().map(|e| e.label).collect();
        let (mut apply, mut close) = (false, false);
        let modal = Modal::new(egui::Id::unique("table-editor"), name.to_string()).icon(crate::icons::Icon::Schedule).width(640.0);
        let response = modal.show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label(t("Title:"));
                ui.add(TextEdit::singleline(&mut edit.title).desired_width(360.0));
            });
            ui.horizontal(|ui| {
                ui.label(t("Width:"));
                ui.add(DragValue::new(&mut edit.width).speed(1.0).range(0.0..=1000.0).suffix(" mm"));
                ui.label(t("0: as wide as the cells need"));
            });
            ui.horizontal(|ui| {
                ui.label(t("Row heights (0: automatic):"));
                ui.label(t("Title:"));
                ui.add(DragValue::new(&mut edit.style.title_row_height).speed(1.0).range(0.0..=500.0).suffix(" mm"));
                ui.label(t("Header:"));
                ui.add(DragValue::new(&mut edit.style.heading_height).speed(1.0).range(0.0..=500.0).suffix(" mm"));
                ui.label(t("Rows:"));
                ui.add(DragValue::new(&mut edit.style.row_height).speed(1.0).range(0.0..=500.0).suffix(" mm"));
            });
            if kind == TableKind::Legend {
                ui.horizontal(|ui| {
                    let label = ui.label(t("Category:"));
                    let before = edit.category.clone();
                    egui::ComboBox::from_id_salt("legend-category")
                        .selected_text(category(&before, true))
                        .width(160.0)
                        .show_ui(ui, |ui| {
                            for (key, name) in legend_categories(&self.session.model) {
                                ui.selectable_value(&mut edit.category, key.to_string(), name);
                            }
                        })
                        .response
                        .labelled_by(label.id);
                    if edit.category != before {
                        // The types named were the other category's.
                        edit.types.clear();
                    }
                    ui.label(t("Types, separated by commas (blank: all):"));
                    ui.add(TextEdit::singleline(&mut edit.types).desired_width(260.0));
                });
            }
            if kind == TableKind::GraphicSchedule {
                ui.horizontal(|ui| {
                    let l = ui.label(t("Category:"));
                    let now = if edit.category == "window" { cat_names[1].clone() } else { cat_names[0].clone() };
                    if let Some(picked) = crate::properties::combo(ui, (0, "gs-category"), l.id, &now, &cat_names) {
                        let key = if picked == cat_names[1] { "window" } else { "door" };
                        if edit.category != key {
                            edit.category = key.to_string();
                            edit.graphic_all_types = true;
                            edit.graphic_types.clear();
                        }
                    }
                    ui.label(t("Graphic column width:"));
                    ui.add(DragValue::new(&mut edit.graphic_width).speed(1.0).range(0.0..=500.0).suffix(" mm"));
                    ui.label(t("0: 32 mm"));
                });
                ui.horizontal(|ui| {
                    let l = ui.label(t("Graphic heading:"));
                    ui.add(TextEdit::singleline(&mut edit.graphic_heading).desired_width(360.0)).labelled_by(l.id);
                });
                ui.horizontal(|ui| {
                    ui.checkbox(&mut edit.graphic_wall, t("Show a piece of wall"));
                    // Greyed out, not hidden, so the row keeps its length as the box is ticked.
                    ui.add_enabled_ui(edit.graphic_wall, |ui| {
                        let l = ui.label(t("Wall on each side:"));
                        ui.add(
                            DragValue::new(&mut edit.graphic_wall_around)
                                .speed(5.0)
                                .range(1.0..=MAX_WALL_AROUND)
                                .custom_formatter(move |v, _| units.field(v))
                                .custom_parser(move |s| units.parse(s)),
                        )
                        .labelled_by(l.id);
                    });
                });
                let available: &[String] = if edit.category == "window" { &window_types } else { &door_types };
                ui.horizontal(|ui| {
                    let mut all = edit.graphic_all_types;
                    if ui.checkbox(&mut all, t("All types")).changed() {
                        edit.graphic_all_types = all;
                        if all {
                            edit.graphic_types.clear();
                        } else {
                            edit.graphic_types = available.to_vec();
                        }
                    }
                    if !edit.graphic_all_types {
                        ui.label(tf("{} of {} types selected", &[&edit.graphic_types.len().to_string(), &available.len().to_string()]));
                    }
                });
                if !edit.graphic_all_types {
                    ScrollArea::vertical().max_height(110.0).show(ui, |ui| {
                        for label in available {
                            let mut on = edit.graphic_types.contains(label);
                            if ui.checkbox(&mut on, label).changed() {
                                if on {
                                    if !edit.graphic_types.contains(label) {
                                        edit.graphic_types.push(label.clone());
                                    }
                                } else {
                                    edit.graphic_types.retain(|n| n != label);
                                }
                            }
                        }
                        if available.is_empty() {
                            ui.label(t("No door or window types in the project."));
                        }
                    });
                }
                ui.add_space(4.0);
                ui.label(t("Columns after the elevation:"));
                let mut remove = None;
                let all_choices: Vec<Vec<String>> = (0..edit.graphic_columns.len())
                    .map(|i| {
                        options
                            .iter()
                            .filter(|o| {
                                let used_elsewhere = edit.graphic_columns.iter().enumerate().any(|(j, c)| j != i && c.heading == **o);
                                !used_elsewhere
                            })
                            .cloned()
                            .collect()
                    })
                    .collect();
                for (i, choices) in all_choices.iter().enumerate() {
                    let mut picked_heading = None;
                    let current = {
                        let heading = &edit.graphic_columns[i].heading;
                        if choices.contains(heading) { heading.clone() } else { choices.first().cloned().unwrap_or_default() }
                    };
                    ui.horizontal(|ui| {
                        let l = ui.label(format!("#{}", i + 1));
                        if let Some(picked) = crate::properties::combo_narrow(ui, (i as u64, "gs-column"), l.id, &current, choices) {
                            picked_heading = Some(picked);
                        }
                        let hl = ui.label(t("Heading:"));
                        ui.add(TextEdit::singleline(&mut edit.graphic_columns[i].label).desired_width(130.0).hint_text(&current))
                            .labelled_by(hl.id);
                        let wl = ui.label(t("Width:"));
                        ui.add(DragValue::new(&mut edit.graphic_columns[i].width).speed(1.0).range(0.0..=1000.0).suffix(" mm"))
                            .labelled_by(wl.id)
                            .on_hover_text(t("0: as wide as its cells need"));
                        if ui.button(t("Remove")).clicked() {
                            remove = Some(i);
                        }
                    });
                    if let Some(picked) = picked_heading
                        && edit.graphic_columns[i].heading != picked
                    {
                        edit.graphic_columns[i].heading = picked;
                        edit.graphic_columns[i].label.clear();
                    }
                }
                if let Some(i) = remove {
                    edit.graphic_columns.remove(i);
                }
                let used: Vec<String> = edit.graphic_columns.iter().map(|c| c.heading.clone()).collect();
                let unused: Vec<String> = options.iter().filter(|o| !used.contains(o)).cloned().collect();
                ui.horizontal(|ui| {
                    if unused.is_empty() {
                        ui.label(t("All columns are shown."));
                    } else {
                        let l = ui.label(t("Add column:"));
                        if let Some(picked) = crate::properties::combo(ui, (0, "gs-add-column"), l.id, t("Add column…"), &unused) {
                            edit.graphic_columns.push(TableColumn { heading: picked, ..Default::default() });
                        }
                    }
                });
                ui.add_space(4.0);
            }
            if kind == TableKind::Notes {
                ui.label(t("Items, one in a line:"));
                ui.add(TextEdit::multiline(&mut edit.items).desired_rows(10).desired_width(f32::INFINITY));
            } else if kind == TableKind::Table {
                ui.label(t(
                    "Markdown table: the first line is each column's width in mm (0: auto), then the headings, then a line for each row.",
                ));
                ui.add(
                    TextEdit::multiline(&mut edit.markdown)
                        .code_editor()
                        .desired_rows(14)
                        .desired_width(f32::INFINITY)
                        .hint_text("| 10 | 80 | 30 |\n| No | Item | Quantity |\n| --- | --- | --- |\n| 1 | Screw 8×220 | 900 |"),
                );
            } else if kind == TableKind::GraphicSchedule {
                // Its columns, category and types are edited above as drop-downs and checkboxes.
            } else {
                ui.label(t("Column headings, separated by |:"));
                ui.add(TextEdit::singleline(&mut edit.headings).desired_width(f32::INFINITY));
            }
            if let Some(e) = &edit.error {
                ui.colored_label(ui.visuals().error_fg_color, e);
            }
            ui.horizontal(|ui| {
                apply = ui.button(t("Apply")).clicked();
                close = ui.button(t("Close")).clicked();
            });
        });
        if response.should_close() || close {
            self.table_edit = None;
            self.set_tool(crate::Tool::Modify);
            return;
        }
        if apply {
            let Some(edit) = &self.table_edit else { return };
            let (id, params) = edit.command(&self.session.model);
            match self.exec(id, &params) {
                Ok(_) => {
                    self.table_edit = None;
                    self.set_tool(crate::Tool::Modify);
                }
                Err(e) => {
                    if let Some(edit) = &mut self.table_edit {
                        edit.error = Some(e);
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_markdown_table_reads_headings_and_rows_and_skips_the_rule() {
        let (widths, headings, rows) = parse_markdown("| 10 | 20 |\n| No | Item |\n| --- | --- |\n| 1 | Screw |\n| 2 | Nail |");
        assert_eq!(widths, [10.0, 20.0]);
        assert_eq!(headings, ["No", "Item"]);
        assert_eq!(rows, [vec!["1", "Screw"], vec!["2", "Nail"]]);
    }

    #[test]
    fn a_pipe_in_a_cell_is_escaped_and_read_back() {
        let t = Table {
            columns: vec![Default::default(), Default::default()],
            rows: vec![vec![Cell::literal("a|b"), Cell::literal("c")]],
            ..Table::default()
        };
        let (widths, headings, rows) = parse_markdown(&markdown(&t));
        assert_eq!(widths, [0.0, 0.0]);
        assert_eq!(headings.len(), 2);
        assert_eq!(rows, [vec!["a|b", "c"]]);
    }

    #[test]
    fn a_tab_separated_paste_is_still_read() {
        let (widths, headings, rows) = parse_markdown("No\tItem\n1\tScrew");
        assert!(widths.is_empty());
        assert_eq!(headings, ["No", "Item"]);
        assert_eq!(rows, [vec!["1", "Screw"]]);
    }

    #[test]
    fn a_legend_turned_to_types_with_no_thickness_leaves_that_column_out() {
        let mut s = bimcraft_core::engine::Session::new();
        s.execute("sheet", &json!({"name": "Notes"})).unwrap();
        let made = s.execute("legend", &json!({"sheet": "A101", "at": [20, 200], "category": "wall"})).unwrap();
        let mut edit = TableEditor::of(&s.model, made["id"].as_u64().unwrap()).unwrap();
        assert_eq!(edit.command(&s.model).1["columns"].as_array().unwrap().len(), 2);
        edit.category = "region".into();
        assert_eq!(edit.command(&s.model).1["columns"], json!([{"heading": "Type"}]));
        edit.category = "floor".into();
        assert_eq!(edit.command(&s.model).1["columns"].as_array().unwrap().len(), 2);
    }

    #[test]
    fn a_graphic_schedule_editor_reads_and_writes_its_columns() {
        let mut session = bimcraft_core::engine::Session::new();
        let made = session.execute("graphic_schedule", &json!({"category": "door"})).unwrap();
        let id = made["id"].as_u64().unwrap();
        let mut editor = TableEditor::of(&session.model, id).unwrap();
        assert_eq!(editor.kind, TableKind::GraphicSchedule);
        assert!(editor.graphic_all_types);
        assert_eq!(editor.graphic_columns.iter().map(|c| c.heading.as_str()).collect::<Vec<_>>(), ["Type", "Width", "Height"]);
        editor.graphic_columns.truncate(2);
        editor.graphic_columns[0].width = 42.0;
        editor.graphic_columns[0].label = "Door Type".into();
        editor.graphic_heading = "Facade".into();
        editor.graphic_all_types = false;
        editor.graphic_types = vec!["900 x 2100".into()];
        let (command, params) = editor.command(&session.model);
        assert_eq!(command, "graphic_schedule");
        assert_eq!(params["graphic_heading"], "Facade");
        assert_eq!(params["types"], json!(["900 x 2100"]));
        assert_eq!(params["columns"].as_array().unwrap().len(), 2);
        assert_eq!(params["columns"][0]["heading"], "Type");
        assert_eq!(params["columns"][0]["label"], "Door Type");
        assert_eq!(params["columns"][0]["width"], 42.0);
        assert_eq!(params["columns"][1]["heading"], "Width");
        // A piece of wall is off until it is asked for, then the project's round foot or 300 mm on each side.
        assert_eq!(params["wall_around"], 0.0);
        editor.graphic_wall = true;
        assert_eq!(editor.command(&session.model).1["wall_around"], 300.0);
        assert_eq!(editor.table(&session.model).wall_around, 300.0);
        session.execute("graphic_schedule", &json!({"id": id, "wall_around": 450})).unwrap();
        let again = TableEditor::of(&session.model, id).unwrap();
        assert!(again.graphic_wall && again.graphic_wall_around == 450.0);
        // The table form keeps the graphic column in front of the data columns.
        let table = editor.table(&session.model);
        assert_eq!(table.kind, TableKind::GraphicSchedule);
        assert_eq!(table.columns.first().map(|c| c.heading.as_str()), Some("Facade"));
        assert_eq!(table.columns.get(1).map(|c| c.heading.as_str()), Some("Type"));
        assert_eq!(table.columns.len(), 3);
        assert_eq!(table.types, ["900 x 2100"]);
    }
}
