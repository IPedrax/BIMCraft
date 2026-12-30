//! A schedule's contextual tab, Revit's Modify Schedule/Quantities: what is done to a schedule from the ribbon, to the columns
//! and rows picked in its grid.
//!
//! What it holds is a table, [`PANELS`]: a button is one entry, `button(icon, label, tip, act)`, with `.needs` for what has to be
//! picked before it can be pressed and why not, `.lit` for when it shows as on, and `.shows` for the schedules that have it. Its
//! `act` is handed the schedule as the grid reads it ([`Shown`]), how it is looked at ([`View`]) and what is asked of it
//! ([`Asked`]): it asks, and the change is one `schedule` command, one undo step.

use std::collections::HashSet;
use std::sync::Arc;

use bimcraft_core::model::{Id, Model, Schedule};
use bimcraft_core::schedule::overrides::{MAX_OVERRIDES, Override};
use bimcraft_core::schedule::{self, Alignment, Field, Kind, Table};
use bimcraft_i18n::msg;
use egui::{Align, Context, Id as UiId, Layout, RichText, ScrollArea, TextEdit, Ui, vec2};
use serde_json::json;

use super::{Asked, Opens, Shown, View, checks, groups};
use crate::icons::Icon;
use crate::lang::{t, tf};
use crate::popup::{self, Modal};
use crate::style::pal;
use crate::{BimApp, Tool, big_button, drop_caret, ribbon, schedstyle, small_button, stacked, stacked_button};

/// The contextual tab's name, and the one its panels' keys carry (a key's tab has no `/` in it).
pub(crate) const TAB: &str = msg!("Modify Schedule/Quantities");
pub(crate) const KEY: &str = msg!("Modify Schedule");

/// How many of the elements Delete Rows takes away it names.
const NAMED: usize = 12;

const PICK_COLUMN: &str = msg!("Pick a column first: click its heading, or a cell of it");
const ONE_REVISION: &str = msg!("This column is one revision's, from the project's list of revisions");
const PICK_CELL: &str = msg!("Pick a cell first");
const PICK_ROWS: &str = msg!("Pick rows first: click a cell of each");

/// What a button does, or the list it drops down.
#[derive(Clone, Copy)]
enum Act {
    Do(fn(&Shown, &mut View, &mut Asked)),
    List(fn(&mut BimApp, &mut Ui, &Shown, &mut View, &mut Asked)),
}

use Act::{Do, List};

#[derive(Clone, Copy)]
struct Button {
    icon: Icon,
    label: &'static str,
    tip: &'static str,
    act: Act,
    needs: fn(&Shown, &View) -> Result<(), &'static str>,
    lit: fn(&Shown, &View) -> bool,
    shows: fn(&Shown) -> bool,
}

/// A button always there on a schedule whose columns are its own, and never lit.
const fn button(icon: Icon, label: &'static str, tip: &'static str, act: Act) -> Button {
    Button { icon, label, tip, act, needs: |_, _| Ok(()), lit: |_, _| false, shows: own_columns }
}

impl Button {
    const fn needs(self, needs: fn(&Shown, &View) -> Result<(), &'static str>) -> Button {
        Button { needs, ..self }
    }

    const fn lit(self, lit: fn(&Shown, &View) -> bool) -> Button {
        Button { lit, ..self }
    }

    const fn shows(self, shows: fn(&Shown) -> bool) -> Button {
        Button { shows, ..self }
    }
}

/// A panel: its big buttons, then the rest in rows of icons, or, `named`, one under another with their names.
struct Panel {
    title: &'static str,
    big: &'static [Button],
    rows: &'static [&'static [Button]],
    named: bool,
}

/// The tab's panels after Select and Properties, in order.
const PANELS: &[Panel] = &[
    Panel {
        title: msg!("Graphic Schedule"),
        big: &[button(
            Icon::SchedEditGraphic,
            msg!("Edit Graphic Schedule"),
            msg!("What it shows of each type, and how"),
            Do(edit_graphic),
        )
        .shows(graphic)],
        rows: &[],
        named: false,
    },
    Panel {
        title: msg!("Fields"),
        big: &[button(
            Icon::SchedFields,
            msg!("Schedule Fields"),
            msg!("Schedule Fields: the fields the schedule shows, and their order"),
            Do(|_, _, a| a.dialog = Some((0, None))),
        )],
        rows: &[
            &[button(
                Icon::SchedCalculated,
                msg!("Calculated Value"),
                msg!("Calculated Value: a column worked out from the others by a formula"),
                Do(|_, _, a| (a.dialog, a.opens) = (Some((0, None)), Opens::Calculated)),
            )],
            &[button(
                Icon::SchedFormatUnits,
                msg!("Format Units"),
                msg!("Format Units: the units, places and signs of the column's numbers"),
                Do(|s, v, a| (a.dialog, a.opens) = (Some((3, picked_field(s, v))), Opens::Format)),
            )
            .needs(numbers)],
            &[button(
                Icon::SchedTotal,
                msg!("Calculate Total"),
                msg!("Calculate Total: add the column up under its groups and at the end"),
                Do(total),
            )
            .needs(numbers)
            .lit(|s, v| all_picked(s, v, |f| f.total))],
        ],
        named: true,
    },
    Panel {
        title: msg!("Columns"),
        big: &[],
        rows: &[
            &[
                button(
                    Icon::SchedInsertColumn,
                    msg!("Insert Column"),
                    msg!("Insert Column: a field after the column picked, or at the end"),
                    List(insert),
                ),
                button(
                    Icon::SchedRemoveColumn,
                    msg!("Remove Column"),
                    msg!("Remove Column: take the columns picked out of the schedule"),
                    Do(remove),
                )
                .needs(one_left),
                button(
                    Icon::SchedRename,
                    msg!("Rename Heading"),
                    msg!("Rename Heading: write the column's heading where it stands"),
                    Do(|s, v, _| {
                        if let Some((c, _)) = columns(s, v) {
                            s.rename(c, v);
                        }
                    }),
                )
                .needs(|s, v| {
                    column(s, v)?;
                    no_register(s, v)
                }),
                button(Icon::SchedMoveLeft, msg!("Move Column Left"), msg!("Move Column Left: before the column on its left"), Do(left))
                    .needs(|s, v| {
                        column(s, v)?;
                        whole(s, v).filter(|(a, _)| *a > 0).map(|_| ()).ok_or(msg!("It is the first column"))
                    }),
                button(
                    Icon::SchedMoveRight,
                    msg!("Move Column Right"),
                    msg!("Move Column Right: after the column on its right"),
                    Do(right),
                )
                .needs(|s, v| {
                    column(s, v)?;
                    whole(s, v).filter(|(_, b)| b + 1 < s.of.len()).map(|_| ()).ok_or(msg!("It is the last column"))
                }),
            ],
            &[
                button(
                    Icon::SchedWidth,
                    msg!("Column Width"),
                    msg!("Column Width: how wide the columns picked are on a sheet, or fitted to their cells"),
                    Do(ask_width),
                )
                .needs(column),
                button(
                    Icon::SchedHide,
                    msg!("Hide Columns"),
                    msg!("Hide Columns: leave them out here and on sheets; they still filter and sort"),
                    Do(hide),
                )
                .needs(|s, v| if hidden_picked(s, v) { Ok(()) } else { one_left(s, v) })
                .lit(hidden_picked),
                button(
                    Icon::SchedUnhideAll,
                    msg!("Unhide All Columns"),
                    msg!("Unhide All Columns: show every column it hides again"),
                    Do(|s, v, a| {
                        let mut fields = s.fields.to_vec();
                        fields.iter_mut().for_each(|f| f.hidden = false);
                        a.change = Some(json!({"fields": fields}));
                        v.at = None;
                    }),
                )
                .needs(hides),
                button(
                    Icon::SchedShowHidden,
                    msg!("Show Hidden Columns"),
                    msg!("Show Hidden Columns: here, dimmed; a sheet never has them"),
                    Do(|_, v, _| {
                        v.hidden = !v.hidden;
                        v.at = None;
                    }),
                )
                .needs(hides)
                .lit(|_, v| v.hidden),
                button(
                    Icon::SchedFreeze,
                    msg!("Freeze Columns"),
                    msg!("Freeze Columns: keep the columns up to the one picked in sight while the rest scrolls; again lets them go"),
                    Do(|s, v, _| {
                        if let Some((_, b)) = columns(s, v) {
                            v.frozen = if v.frozen == b + 1 { 0 } else { b + 1 };
                        }
                    }),
                )
                .needs(column)
                .lit(|s, v| columns(s, v).is_some_and(|(_, b)| v.frozen == b + 1)),
            ],
        ],
        named: false,
    },
    Panel {
        title: msg!("Rows"),
        big: &[],
        rows: &[
            &[
                button(
                    Icon::SchedSortAscending,
                    msg!("Sort Ascending"),
                    msg!("Sort Ascending: the rows by the column picked, smallest first"),
                    Do(|s, v, a| sort(s, v, a, false)),
                )
                .needs(column)
                .lit(|s, v| columns(s, v).is_some_and(|(c, _)| s.sorts(c) == Some(false))),
                button(
                    Icon::SchedSortDescending,
                    msg!("Sort Descending"),
                    msg!("Sort Descending: the rows by the column picked, largest first"),
                    Do(|s, v, a| sort(s, v, a, true)),
                )
                .needs(column)
                .lit(|s, v| columns(s, v).is_some_and(|(c, _)| s.sorts(c) == Some(true))),
                button(
                    Icon::SchedKeepValue,
                    msg!("Filter by This Value"),
                    msg!("Filter by This Value: only the rows that say what the cell picked does"),
                    Do(|s, v, a| filter(s, v, a, true)),
                )
                .needs(one_value),
                button(
                    Icon::SchedLeaveOutValue,
                    msg!("Leave Out This Value"),
                    msg!("Leave Out This Value: no rows that say what the cell picked does"),
                    Do(|s, v, a| filter(s, v, a, false)),
                )
                .needs(one_value),
                button(
                    Icon::SchedClearFilters,
                    msg!("Clear Filters"),
                    msg!("Clear Filters: list every element again"),
                    Do(|_, v, a| {
                        a.change = Some(json!({"filters": []}));
                        v.at = None;
                    }),
                )
                .needs(|s, _| if s.sc.filters.is_empty() { Err(msg!("It has no filters")) } else { Ok(()) }),
                button(
                    Icon::SchedHighlight,
                    msg!("Highlight in Model"),
                    msg!("Highlight in Model: show the selected elements in a view of the model"),
                    Do(|_, _, a| a.then = Some(Box::new(BimApp::highlight_in_model))),
                )
                .needs(|s, _| if s.selected.is_empty() { Err(PICK_ROWS) } else { Ok(()) })
                .shows(rows_of_its_own),
            ],
            &[
                button(
                    Icon::SchedFilter,
                    msg!("Schedule Filter"),
                    msg!("Schedule Filter: which elements the schedule lists"),
                    Do(|_, _, a| a.dialog = Some((1, None))),
                ),
                button(
                    Icon::SchedSorting,
                    msg!("Schedule Sorting"),
                    msg!("Schedule Sorting: how its rows are sorted and grouped, and its totals"),
                    Do(|_, _, a| a.dialog = Some((2, None))),
                ),
                button(
                    Icon::SchedItemize,
                    msg!("Itemize Every Instance"),
                    msg!("Itemize Every Instance: a row for each element, or one for those alike"),
                    Do(|s, v, a| {
                        a.change = Some(json!({"grouped": !s.sc.grouped}));
                        v.at = None;
                    }),
                )
                .lit(|s, _| !s.sc.grouped),
                button(
                    Icon::SchedRowNumbers,
                    msg!("Row Numbers"),
                    msg!("Row Numbers: a first column that numbers the rows as they stand"),
                    Do(number),
                )
                .lit(|s, _| s.fields.iter().any(|f| f.name == schedule::ROW_NUMBER)),
                button(
                    Icon::SchedRooms,
                    msg!("Rooms"),
                    msg!("Rooms: add one to the schedule before it is on a plan, place it, or take it off"),
                    List(|app, ui, _, _, a| app.rooms_items(ui, a)),
                )
                .shows(|s| own_columns(s) && s.sc.category() == "room"),
                button(
                    Icon::SchedDeleteRow,
                    msg!("Delete Rows"),
                    msg!("Delete Rows: the elements they list go from the project; asked first"),
                    Do(delete),
                )
                .needs(deletable),
                button(
                    Icon::SchedSelectedOnly,
                    msg!("Selected Only"),
                    msg!("Selected Only: show only the rows of what is selected in the model"),
                    Do(|_, v, _| {
                        v.selected_only = !v.selected_only;
                        // The rows picked stand elsewhere now: the grid finds them again.
                        v.at = None;
                        v.seen.clear();
                    }),
                )
                .lit(|_, v| v.selected_only)
                .shows(rows_of_its_own),
            ],
        ],
        named: false,
    },
    Panel {
        title: msg!("Headings"),
        big: &[],
        rows: &[
            &[button(
                Icon::SchedGroupHeadings,
                msg!("Group Headings"),
                msg!("Group Headings: write one heading over those of the columns picked"),
                Do(|s, v, _| {
                    if let Some((c, _)) = columns(s, v) {
                        v.above = Some(groups::over(s, v, c));
                    }
                }),
            )
            .needs(column)],
            &[
                button(
                    Icon::SchedUngroupHeadings,
                    msg!("Ungroup Headings"),
                    msg!("Ungroup Headings: take away the heading over the columns picked"),
                    Do(|s, v, a| {
                        if let Some((from, to, _)) = grouped(s, v) {
                            a.change = groups::written(s, from, to, "");
                        }
                    }),
                )
                .needs(|s, v| {
                    column(s, v)?;
                    grouped(s, v).map(|_| ()).ok_or(msg!("No heading stands over this column's"))
                }),
                button(
                    Icon::SchedHeadingsSide,
                    msg!("Headings at"),
                    msg!("Headings at: over the columns, or down the left or right side of it on a sheet"),
                    List(|_, ui, s, _, a| {
                        if let Some(change) = schedstyle::layout(ui, s.sc) {
                            a.change = Some(change);
                        }
                    }),
                )
                .lit(|s, _| s.sc.layout.headings != Default::default()),
            ],
        ],
        named: false,
    },
    Panel {
        title: msg!("Appearance"),
        big: &[],
        rows: &[
            &[
                button(
                    Icon::SchedRowStyle,
                    msg!("Row Style"),
                    msg!("Row Style: the colours, lettering, borders and height of the rows picked, over the schedule's own"),
                    List(|_, ui, s, v, a| styled(ui, s, v, a, Part::Row)),
                )
                .needs(rows)
                .lit(|s, v| has_style(s, v, Part::Row)),
                button(
                    Icon::SchedColumnStyle,
                    msg!("Column Style"),
                    msg!("Column Style: the colours, lettering and borders of the columns picked, over the schedule's own"),
                    List(|_, ui, s, v, a| styled(ui, s, v, a, Part::Column)),
                )
                .needs(column)
                .lit(|s, v| has_style(s, v, Part::Column)),
                button(
                    Icon::SchedOnSheet,
                    msg!("As on Sheet"),
                    msg!("As on Sheet: show the fills, colours and letter case the sheet has"),
                    Do(|_, v, _| v.dressed = !v.dressed),
                )
                .lit(|_, v| v.dressed)
                .shows(rows_of_its_own),
                align(Icon::SchedAlignLeft, msg!("Align Left"), msg!("Align Left: the cells of the columns picked"), |s, v, a| {
                    aligned(s, v, a, Alignment::Left)
                })
                .lit(|s, v| all_picked(s, v, |f| f.alignment == Some(Alignment::Left))),
                align(Icon::SchedAlignCenter, msg!("Align Center"), msg!("Align Center: the cells of the columns picked"), |s, v, a| {
                    aligned(s, v, a, Alignment::Center)
                })
                .lit(|s, v| all_picked(s, v, |f| f.alignment == Some(Alignment::Center))),
                align(Icon::SchedAlignRight, msg!("Align Right"), msg!("Align Right: the cells of the columns picked"), |s, v, a| {
                    aligned(s, v, a, Alignment::Right)
                })
                .lit(|s, v| all_picked(s, v, |f| f.alignment == Some(Alignment::Right))),
                button(
                    Icon::SchedTextType,
                    msg!("Column Text Type"),
                    msg!("Column Text Type: what the cells of the columns picked are lettered in on a sheet"),
                    List(text_types),
                )
                .needs(column),
            ],
            &[
                button(
                    Icon::SchedCellStyle,
                    msg!("Cell Style"),
                    msg!("Cell Style: the colours, lettering and borders of the cells picked, over their row's and their column's"),
                    List(|_, ui, s, v, a| styled(ui, s, v, a, Part::Cell)),
                )
                .needs(rows)
                .lit(|s, v| has_style(s, v, Part::Cell)),
                button(
                    Icon::SchedClearStyles,
                    msg!("Clear Styles"),
                    msg!("Clear Styles: take every row's, column's and cell's own style away"),
                    Do(|_, _, a| a.change = Some(json!({"overrides": null}))),
                )
                .needs(|s, _| if s.sc.overrides.is_empty() { Err(msg!("No row, column or cell has a style of its own")) } else { Ok(()) }),
                button(
                    Icon::SchedBorders,
                    msg!("Column Borders"),
                    msg!("Column Borders: the line style round the cells and headings of the columns picked"),
                    List(borders),
                )
                .needs(column),
                button(
                    Icon::SchedConditional,
                    msg!("Conditional Formatting"),
                    msg!("Conditional Formatting: cells that look otherwise by what they say"),
                    Do(|s, v, a| (a.dialog, a.opens) = (Some((3, picked_field(s, v))), Opens::Conditional)),
                )
                .needs(column),
                button(
                    Icon::SchedFormatting,
                    msg!("Schedule Formatting"),
                    msg!("Schedule Formatting: each column's heading, alignment, units and conditional formats"),
                    Do(|s, v, a| a.dialog = Some((3, picked_field(s, v)))),
                ),
                button(
                    Icon::SchedAppearance,
                    msg!("Schedule Appearance"),
                    msg!("Schedule Appearance: its text, lines, fills and stripes on a sheet"),
                    Do(|_, _, a| a.dialog = Some((4, None))),
                ),
                button(
                    Icon::SchedResetColumn,
                    msg!("Reset Columns"),
                    msg!("Reset Columns: give the columns picked their first heading and look back"),
                    Do(reset),
                )
                .needs(column),
            ],
        ],
        named: false,
    },
    Panel {
        title: msg!("Data"),
        big: &[],
        rows: &[
            &[button(
                Icon::SchedSpreadsheet,
                msg!("Spreadsheet"),
                msg!("Spreadsheet: write the schedule to a workbook or a text file, and bring back what was typed in it"),
                List(|app, ui, _, _, _| {
                    let name = app.view_name(app.sheet);
                    app.spreadsheet_items(ui, &name);
                }),
            )
            .shows(rows_of_its_own)],
            &[button(
                Icon::SchedCheck,
                msg!("Check"),
                msg!("Check: what the schedule's cells are held to"),
                List(|app, ui, s, _, _| app.check_items(ui, s.sc)),
            )],
            &[button(
                Icon::SchedCompare,
                msg!("Compare"),
                msg!("Compare: with a snapshot kept earlier, or with another file of the project"),
                List(|app, ui, s, _, _| app.compare_items(ui, s.sc)),
            )
            .shows(rows_of_its_own)],
        ],
        named: true,
    },
];

const fn align(icon: Icon, label: &'static str, tip: &'static str, act: fn(&Shown, &mut View, &mut Asked)) -> Button {
    button(icon, label, tip, Do(act)).needs(column)
}

/// The panels' names, for the preset editor: Select and Properties come first, as on every Modify tab.
pub(crate) fn panel_titles() -> impl Iterator<Item = &'static str> {
    ["Select", "Properties"].into_iter().chain(PANELS.iter().map(|p| p.title))
}

// ---------- which schedules ----------

fn graphic(s: &Shown) -> bool {
    s.sc.is_graphic()
}

/// Any with rows: a graphic schedule has drawings.
fn rows_of_its_own(s: &Shown) -> bool {
    !graphic(s)
}

/// One whose columns are its own to change: a material takeoff's are not.
fn own_columns(s: &Shown) -> bool {
    s.open && !graphic(s)
}

// ---------- what is picked ----------

/// The range picked in the grid, where the table still has it: its first and last row, and its first and last column.
fn range(s: &Shown, v: &View) -> Option<[(usize, usize); 2]> {
    v.range().filter(|[(_, r), (_, c)]| *r < s.rows.len() && *c < s.of.len())
}

/// The first and the last column picked.
fn columns(s: &Shown, v: &View) -> Option<(usize, usize)> {
    range(s, v).map(|[_, c]| c)
}

fn column(s: &Shown, v: &View) -> Result<(), &'static str> {
    columns(s, v).map(|_| ()).ok_or(PICK_COLUMN)
}

/// A cell picked, or cells of one row: which value is meant is plain.
fn cell(s: &Shown, v: &View) -> Result<(), &'static str> {
    range(s, v).filter(|[(a, b), _]| a == b).map(|_| ()).ok_or(PICK_CELL)
}

/// [`columns`], with all the columns of a field that has several: a register's go together.
fn whole(s: &Shown, v: &View) -> Option<(usize, usize)> {
    let (mut a, mut b) = columns(s, v)?;
    while a > 0 && s.of.get(a - 1) == s.of.get(a) {
        a -= 1;
    }
    while b + 1 < s.of.len() && s.of.get(b + 1) == s.of.get(b) {
        b += 1;
    }
    Some((a, b))
}

/// How many columns the field of column `c` has: one, or a register's.
fn wide(s: &Shown, c: usize) -> usize {
    s.of.iter().filter(|i| Some(*i) == s.of.get(c)).count()
}

/// A cell picked whose value its field has: what a filter goes by.
fn one_value(s: &Shown, v: &View) -> Result<(), &'static str> {
    cell(s, v)?;
    no_register(s, v)
}

/// The fields of the columns picked, each once.
fn fields_picked<'a>(s: &'a Shown, v: &View) -> impl Iterator<Item = &'a Field> {
    let picked = columns(s, v).and_then(|(a, b)| s.of.get(a..=b)).unwrap_or_default();
    let again = |at: usize, i: &usize| picked.iter().take(at).any(|x| x == i);
    picked.iter().enumerate().filter(move |(at, i)| !again(*at, i)).filter_map(|(_, i)| s.fields.get(*i))
}

/// The column picked isn't a register's, each of whose columns is one revision's.
fn no_register(s: &Shown, v: &View) -> Result<(), &'static str> {
    if columns(s, v).is_some_and(|(c, _)| s.registers(c)) { Err(ONE_REVISION) } else { Ok(()) }
}

fn all_picked(s: &Shown, v: &View, is: impl Fn(&Field) -> bool) -> bool {
    columns(s, v).is_some() && fields_picked(s, v).all(is)
}

fn picked_field(s: &Shown, v: &View) -> Option<usize> {
    Some(s.field(columns(s, v)?.0)?.0)
}

fn hidden_picked(s: &Shown, v: &View) -> bool {
    all_picked(s, v, |f| f.hidden)
}

fn hides(s: &Shown, _: &View) -> Result<(), &'static str> {
    if s.fields.iter().any(|f| f.hidden) { Ok(()) } else { Err(msg!("It hides no column")) }
}

/// Columns picked, with one in sight left when they go.
fn one_left(s: &Shown, v: &View) -> Result<(), &'static str> {
    column(s, v)?;
    let seen = |f: &&Field| !f.hidden;
    let left = s.fields.iter().filter(seen).count() > fields_picked(s, v).filter(seen).count();
    if left { Ok(()) } else { Err(msg!("A schedule keeps one column at least")) }
}

fn is_number(s: &Shown, c: usize) -> bool {
    s.table.columns.get(c).is_some_and(|c| !(c.kind.worded() || c.kind == Kind::YesNo))
}

fn numbers(s: &Shown, v: &View) -> Result<(), &'static str> {
    column(s, v)?;
    let any = columns(s, v).is_some_and(|(a, b)| (a..=b).any(|c| is_number(s, c)));
    if any { Ok(()) } else { Err(msg!("This column holds no numbers")) }
}

/// The heading over the first of the columns picked: the columns it stands over, and what it says.
fn grouped(s: &Shown, v: &View) -> Option<(usize, usize, String)> {
    let (c, _) = columns(s, v)?;
    groups::shared(s).into_iter().find(|(from, to, _)| (*from..*to).contains(&c))
}

/// Rows picked that a style may be given to: an element's or a group's.
fn rows(s: &Shown, v: &View) -> Result<(), &'static str> {
    if places(s, v, Part::Row).is_empty() { Err(PICK_ROWS) } else { Ok(()) }
}

/// What a style is given to.
#[derive(Clone, Copy, PartialEq)]
enum Part {
    Row,
    Column,
    Cell,
}

/// The rows, the columns or the cells picked, as `Schedule::overrides` names each; no more than it holds.
fn places(s: &Shown, v: &View, part: Part) -> Vec<Override> {
    let Some([(r0, r1), (c0, c1)]) = range(s, v) else { return Vec::new() };
    let rows = if part == Part::Column { r0..=r0 } else { r0..=r1 };
    let columns = if part == Part::Row { c0..=c0 } else { c0..=c1 };
    let mut out: Vec<Override> = Vec::new();
    for r in rows {
        for c in columns.clone() {
            let Some((_, f)) = s.field(c) else { continue };
            let schedstyle::Place { element, group, field } = s.place(r, &f.name);
            let place = match part {
                Part::Column => Override { field: Some(field.to_string()), ..Override::default() },
                _ if element.is_none() && group.is_empty() => continue,
                Part::Row => Override { element, group, ..Override::default() },
                Part::Cell => Override { element, group, field: Some(field.to_string()), ..Override::default() },
            };
            if out.len() >= MAX_OVERRIDES {
                return out;
            }
            out.push(place);
        }
    }
    out
}

fn has_style(s: &Shown, v: &View, part: Part) -> bool {
    !s.sc.overrides.is_empty() && places(s, v, part).iter().any(|p| s.sc.overrides.iter().any(|o| o.same_place(p)))
}

/// The looks of what is picked, those of the first of them: what is changed is given to every one of them.
fn styled(ui: &mut Ui, s: &Shown, v: &View, asked: &mut Asked, part: Part) {
    let places = places(s, v, part);
    let Some(first) = places.first() else { return };
    let was = s.sc.overrides.iter().find(|o| o.same_place(first)).unwrap_or(first);
    if let Some(new) = schedstyle::looks(ui, s.m, was, part == Part::Row) {
        let all: Vec<Override> = (places.iter())
            .map(|p| Override { element: p.element, group: p.group.clone(), field: p.field.clone(), ..new.clone() })
            .collect();
        asked.change = Some(json!({"override": all}));
    }
    ui.separator();
    if ui.add_enabled(has_style(s, v, part), egui::Button::new(t(msg!("Clear Its Style")))).clicked() {
        asked.change = Some(json!({"override": places}));
        ui.close();
    }
}

/// The elements the rows picked list, each once.
fn elements(s: &Shown, v: &View) -> Vec<Id> {
    let Some([(a, b), _]) = range(s, v) else { return Vec::new() };
    let mut seen = HashSet::new();
    (a..=b).flat_map(|r| s.ids(r)).copied().filter(|id| seen.insert(*id)).collect()
}

/// Rows whose elements are what the schedule lists. A row of a part (a curtain panel, a gutter, a storey of a stair) names the
/// element it is of, which Delete Rows must not take away with it.
fn deletable(s: &Shown, v: &View) -> Result<(), &'static str> {
    let ids = elements(s, v);
    if ids.is_empty() {
        return Err(PICK_ROWS);
    }
    let of = s.sc.category();
    let of = if of == schedule::MULTI { schedule::listed(s.sc) } else { vec![of.to_string()] };
    let own = |id: &Id| s.m.elements.get(*id).is_some_and(|e| of.iter().any(|c| s.m.filed_under(e, c)));
    if ids.iter().all(own) { Ok(()) } else { Err(msg!("These rows are of parts of other elements: change those instead")) }
}

// ---------- what is done ----------

/// Asks for the fields of the columns picked, each changed.
fn change(s: &Shown, v: &View, asked: &mut Asked, change: impl Fn(&mut Field)) {
    let Some((a, b)) = columns(s, v) else { return };
    let mut fields = s.fields.to_vec();
    for i in s.of.get(a..=b).unwrap_or_default() {
        if let Some(f) = fields.get_mut(*i) {
            change(f);
        }
    }
    if fields != s.fields {
        asked.change = Some(json!({"fields": fields}));
    }
}

fn total(s: &Shown, v: &mut View, asked: &mut Asked) {
    let on = !all_picked(s, v, |f| f.total);
    let numbers: HashSet<&str> = (0..s.of.len()).filter(|c| is_number(s, *c)).filter_map(|c| Some(s.field(c)?.1.name.as_str())).collect();
    change(s, v, asked, |f| {
        if numbers.contains(f.name.as_str()) {
            f.total = on;
            f.middle = f.middle && !on;
        }
    });
}

fn insert(_: &mut BimApp, ui: &mut Ui, s: &Shown, v: &mut View, asked: &mut Asked) {
    let after = columns(s, v).and_then(|(_, b)| s.field(b)).map_or(s.fields.len(), |(i, _)| i + 1);
    s.insert_list(ui, after, asked);
}

fn remove(s: &Shown, v: &mut View, asked: &mut Asked) {
    let Some((a, b)) = columns(s, v) else { return };
    let gone: HashSet<usize> = s.of.get(a..=b).unwrap_or_default().iter().copied().collect();
    let left: Vec<&Field> = s.fields.iter().enumerate().filter(|(i, _)| !gone.contains(i)).map(|(_, f)| f).collect();
    asked.change = Some(json!({"fields": left}));
    // Another column stands there now, which nobody picked.
    v.at = None;
}

fn number(s: &Shown, v: &mut View, asked: &mut Asked) {
    let mut fields = s.fields.to_vec();
    fields.retain(|f| f.name != schedule::ROW_NUMBER);
    if fields.len() == s.fields.len() {
        fields.insert(0, Field { name: schedule::ROW_NUMBER.into(), ..Field::default() });
    }
    asked.change = Some(json!({"fields": fields}));
    // The columns move along: another stands where one was picked.
    v.at = None;
}

fn hide(s: &Shown, v: &mut View, asked: &mut Asked) {
    let on = !hidden_picked(s, v);
    change(s, v, asked, |f| f.hidden = on);
    if !v.hidden {
        v.at = None;
    }
}

/// The columns picked one place on, by the column beside them going to their other side; the pick goes with them.
fn left(s: &Shown, v: &mut View, asked: &mut Asked) {
    let Some((a, b)) = whole(s, v).filter(|(a, _)| *a > 0) else { return };
    let by = wide(s, a - 1);
    asked.change = s.moved(a - 1, b + 1);
    v.at = v.at.map(|(r, c)| (r, c.saturating_sub(by)));
    v.to.1 = v.to.1.saturating_sub(by);
}

fn right(s: &Shown, v: &mut View, asked: &mut Asked) {
    let Some((a, b)) = whole(s, v).filter(|(_, b)| b + 1 < s.of.len()) else { return };
    let by = wide(s, b + 1);
    asked.change = s.moved(b + 1, a);
    v.at = v.at.map(|(r, c)| (r, c + by));
    v.to.1 += by;
}

fn sort(s: &Shown, v: &mut View, asked: &mut Asked, descending: bool) {
    asked.change = columns(s, v).and_then(|(c, _)| s.sorted(c, descending));
}

fn filter(s: &Shown, v: &mut View, asked: &mut Asked, keep: bool) {
    asked.change = v.at.and_then(|(r, c)| s.filtered(r, c, keep));
    // The rows close up: what stands there next is another value.
    v.at = None;
}

fn aligned(s: &Shown, v: &mut View, asked: &mut Asked, to: Alignment) {
    let to = if all_picked(s, v, |f| f.alignment == Some(to)) { None } else { Some(to) };
    change(s, v, asked, |f| f.alignment = to);
}

fn reset(s: &Shown, v: &mut View, asked: &mut Asked) {
    let names: HashSet<&str> = fields_picked(s, v).map(|f| f.name.as_str()).collect();
    let rules: Vec<_> = s.sc.conditional.iter().filter(|r| !names.contains(r.field.as_str())).collect();
    change(s, v, asked, |f| {
        *f = Field { name: f.name.clone(), formula: f.formula.clone(), units: f.units, kind: f.kind, ..Field::default() };
    });
    if rules.len() < s.sc.conditional.len() {
        asked.change.get_or_insert_with(|| json!({}))["conditional"] = json!(rules);
    }
}

/// A list of names to pick one of, or, first, none.
fn names<'a>(ui: &mut Ui, none: &str, names: impl Iterator<Item = &'a String>, now: Option<Option<&str>>) -> Option<Option<String>> {
    let mut out = None;
    ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
        if ui.selectable_label(now == Some(None), t(none)).clicked() {
            out = Some(None);
        }
        for name in names {
            if ui.selectable_label(now == Some(Some(name.as_str())), t(name)).clicked() {
                out = Some(Some(name.clone()));
            }
        }
    });
    if out.is_some() {
        ui.close();
    }
    out
}

/// What the columns picked all say of `of`, when they say the same.
fn common<'a>(s: &'a Shown, v: &View, of: impl Fn(&'a Field) -> Option<&'a str>) -> Option<Option<&'a str>> {
    let mut all = fields_picked(s, v).map(of);
    let first = all.next()?;
    all.all(|x| x == first).then_some(first)
}

fn text_types(_: &mut BimApp, ui: &mut Ui, s: &Shown, v: &mut View, asked: &mut Asked) {
    let now = common(s, v, |f| f.cell_text_type.as_deref().or(f.text_type.as_deref()));
    if let Some(to) = names(ui, msg!("As the schedule's"), s.m.text_types.keys(), now) {
        change(s, v, asked, |f| {
            // The one of the whole column, as older files have it, stays its heading's.
            let whole = f.text_type.take();
            f.heading_text_type = f.heading_text_type.take().or(whole);
            f.cell_text_type = to.clone();
        });
    }
}

fn borders(_: &mut BimApp, ui: &mut Ui, s: &Shown, v: &mut View, asked: &mut Asked) {
    let now = common(s, v, |f| f.cell_border_line_style.as_deref().or(f.border_line_style.as_deref()));
    if let Some(to) = names(ui, "Use table lines", s.m.line_styles.keys(), now) {
        change(s, v, asked, |f| {
            f.border_line_style = None;
            f.heading_border_line_style = to.clone();
            f.cell_border_line_style = to.clone();
        });
    }
}

fn edit_graphic(_: &Shown, _: &mut View, asked: &mut Asked) {
    asked.then = Some(Box::new(|app| {
        if let Some(id) = app.showing_graphic_schedule() {
            app.open_table_editor(id);
        }
    }));
}

// ---------- the windows ----------

/// Column Width: what is typed for the columns picked, by their fields' places.
pub(super) struct Width {
    fields: Vec<usize>,
    text: String,
}

fn ask_width(s: &Shown, v: &mut View, asked: &mut Asked) {
    let Some((a, b)) = columns(s, v) else { return };
    let fields = s.of.get(a..=b).unwrap_or_default().to_vec();
    let mut all = fields_picked(s, v).map(|f| f.width_mm);
    let first = all.next().flatten();
    let text = first.filter(|w| all.all(|x| x == Some(*w))).map_or_else(String::new, |w| w.to_string());
    asked.then = Some(Box::new(move |app| app.schedule_dialogs.width = Some(Width { fields, text })));
}

fn delete(s: &Shown, v: &mut View, asked: &mut Asked) {
    let ids = elements(s, v);
    asked.then = Some(Box::new(move |app| app.schedule_dialogs.deleting = Some(ids)));
}

/// An element as Delete Rows names it: what it is, its mark, number or name where it has one, and its id.
fn called(m: &Model, id: Id) -> String {
    let own = ["Mark", "Number", "Name"].into_iter().find_map(|f| schedule::field_text(m, id, f).filter(|x| !x.trim().is_empty()));
    let named = crate::canvas::named(m, id);
    own.map_or(named.clone(), |own| format!("{own}  ({named})"))
}

/// The schedule on screen, kept while the ribbon or the grid draws it.
pub(super) struct Held {
    model: Arc<Model>,
    sc: Schedule,
    table: Arc<Table>,
    fields: Vec<Field>,
    of: Vec<usize>,
    rows: Vec<usize>,
    selected: HashSet<Id>,
    marks: Arc<checks::Marks>,
}

impl Held {
    pub(super) fn new(
        model: Arc<Model>,
        sc: Schedule,
        table: Arc<Table>,
        marks: Arc<checks::Marks>,
        view: &View,
        selection: &[Id],
    ) -> Held {
        let selected: HashSet<Id> = selection.iter().copied().collect();
        let picked = |r: &usize| table.ids.get(*r).is_some_and(|ids| ids.iter().any(|id| selected.contains(id)));
        let rows = (0..table.rows.len()).filter(|r| !view.selected_only || picked(r)).collect();
        let fields = if sc.takeoff.is_none() { schedule::fields_of(&sc) } else { Vec::new() };
        let of = if sc.takeoff.is_none() { schedule::columns_of(&model, &sc, view.hidden) } else { Vec::new() };
        Held { model, sc, table, fields, of, rows, selected, marks }
    }

    pub(super) fn shown(&self) -> Shown<'_> {
        Shown {
            m: &self.model,
            sc: &self.sc,
            table: &self.table,
            fields: &self.fields,
            of: &self.of,
            rows: &self.rows,
            selected: &self.selected,
            open: self.sc.takeoff.is_none(),
            marks: &self.marks,
        }
    }
}

/// Which schedule's tab came up last, and what the ribbon was on over it.
#[derive(Default)]
pub(crate) struct TabState {
    /// The schedule on screen the last frame.
    seen: Option<crate::Sheet>,
    /// Whether its tab was there: no tool or sketch had the ribbon.
    held: bool,
    /// Whether the user was on another tab over it.
    elsewhere: bool,
}

impl BimApp {
    /// Whether the view on screen is a table of any kind: nothing in it is drawn, moved or trimmed.
    pub(crate) fn table_on_screen(&self) -> bool {
        matches!(self.sheet, crate::Sheet::Schedule(_) | crate::Sheet::Table(_))
    }

    /// Whether the contextual tab is the schedule's: one is on screen, and no tool or sketch has the ribbon.
    pub(crate) fn schedule_context(&self) -> bool {
        self.tool == Tool::Modify && self.sketch.is_none() && self.schedule_shown()
    }

    fn schedule_shown(&self) -> bool {
        use bimcraft_core::model::Element;
        match self.sheet {
            crate::Sheet::Schedule(_) => true,
            crate::Sheet::Table(id) => matches!(self.session.model.elements.get(id), Some(Element::Schedule(_))),
            _ => false,
        }
    }

    /// Brings the schedule's tab up when one is opened or made active, once: another tab picked over it stays. Left, the ribbon
    /// goes back to the tab it was on before.
    pub(crate) fn follow_schedule_tab(&mut self) {
        let on = self.schedule_shown().then_some(self.sheet);
        let holds = self.schedule_context();
        let was = std::mem::replace(&mut self.schedule_tab.seen, on);
        if on.is_some() && on != was {
            if holds {
                self.raise_context();
            }
        } else if on.is_none() && was.is_some() {
            if self.tab == crate::Tab::Context && self.tool == Tool::Modify && self.sketch.is_none() {
                self.tab = self.back;
            }
        } else if holds && !self.schedule_tab.held && self.schedule_tab.elsewhere && self.tab == crate::Tab::Context {
            // A tool taken from another tab over it and let go.
            self.tab = self.back;
        }
        if holds {
            self.schedule_tab.elsewhere = self.tab != crate::Tab::Context;
        }
        self.schedule_tab.held = holds;
    }

    /// The schedule on screen is another view now (its first change made it the project's): no new one was opened.
    pub(crate) fn schedule_tab_follows(&mut self, was: crate::Sheet) {
        if self.schedule_tab.seen == Some(was) {
            self.schedule_tab.seen = Some(self.sheet);
        }
    }

    /// The tab's panels over a table, after Select: Properties, and with a schedule what [`PANELS`] has for it.
    pub(crate) fn schedule_tab_panels(&mut self, ui: &mut Ui) {
        self.properties_panel(ui);
        let Some((id, sc)) = self.shown_schedule() else { return };
        // What a button does may open another view.
        let sheet = self.sheet;
        let mut view = self.schedule_views.remove(&sheet).unwrap_or_default();
        let model = Arc::clone(&self.session.model);
        let made = super::look(&model, id, &sc, view.hidden).ok();
        let marks = checks::Marks::of(&model, id, &sc, made.as_ref(), &mut view);
        let none = || Arc::new(Table::default());
        let held = Held::new(model, sc, made.unwrap_or_else(none), marks, &view, &self.selection);
        let shown = held.shown();
        let mut asked = Asked::default();
        for panel in PANELS {
            let has = |b: &Button| (b.shows)(&shown);
            if !(panel.big.iter().any(has) || panel.rows.iter().copied().flatten().any(has)) {
                continue;
            }
            ribbon::panel(ui, panel.title, |ui| self.schedule_panel(ui, panel, &shown, &mut view, &mut asked));
        }
        self.schedule_views.insert(sheet, view);
        self.schedule_asked(ui.ctx(), asked);
    }

    fn schedule_panel(&mut self, ui: &mut Ui, panel: &Panel, shown: &Shown, view: &mut View, asked: &mut Asked) {
        for b in panel.big {
            self.schedule_button(ui, b, big_button, shown, view, asked);
        }
        if panel.rows.is_empty() {
            return;
        }
        stacked(ui, |ui| {
            if panel.named && !ribbon::listing() {
                // A row no taller than its button: three stand where a big one does, and the ribbon keeps its height.
                ui.spacing_mut().interact_size.y = 16.0;
            }
            for row in panel.rows {
                if panel.named {
                    for b in *row {
                        ui.horizontal(|ui| {
                            self.schedule_button(ui, b, stacked_button, shown, view, asked);
                            if matches!(b.act, List(_)) && !ribbon::listing() {
                                ui.add_space(6.0);
                            }
                        });
                    }
                } else if ribbon::listing() {
                    row.iter().for_each(|b| self.schedule_button(ui, b, small_button, shown, view, asked));
                } else {
                    ui.horizontal(|ui| row.iter().for_each(|b| self.schedule_button(ui, b, small_button, shown, view, asked)));
                }
            }
        });
    }

    fn schedule_button(
        &mut self,
        ui: &mut Ui,
        b: &Button,
        draw: impl FnOnce(&mut Ui, Icon, &str, bool, &str) -> egui::Response,
        shown: &Shown,
        view: &mut View,
        asked: &mut Asked,
    ) {
        if !(b.shows)(shown) {
            return;
        }
        let can = (b.needs)(shown, view);
        let lit = (b.lit)(shown, view);
        let r = ui.add_enabled_ui(can.is_ok(), |ui| draw(ui, b.icon, b.label, lit, b.tip)).inner;
        if let Err(why) = can {
            r.on_disabled_hover_text(format!("{}: {}", t(b.label), t(why)));
            return;
        }
        match b.act {
            Do(act) if r.clicked() => act(shown, view, asked),
            Do(_) => {}
            List(list) => {
                if r.rect.is_positive() && !ribbon::listing() && !ribbon::editing_tools() {
                    // Beside a name in a column, where there is room kept for it; in a button's corner else.
                    let beside = r.rect.height() < 20.0;
                    drop_caret(ui, &if beside { r.clone().with_new_rect(r.rect.translate(vec2(10.0, 1.0))) } else { r.clone() });
                }
                ribbon::choices(ui, &r, false, |ui| list(self, ui, shown, view, asked));
            }
        }
    }

    /// The tab's windows: Column Width, and what Delete Rows asks.
    pub(super) fn schedule_tab_windows(&mut self, ctx: &Context) {
        self.width_window(ctx);
        self.delete_rows_window(ctx);
    }

    fn width_window(&mut self, ctx: &Context) {
        let Some(mut d) = self.schedule_dialogs.width.take() else { return };
        let (mut ok, mut close) = (false, false);
        // Nothing typed fits them to their cells.
        let typed = |text: &str| match text.trim().replace(',', ".") {
            none if none.is_empty() => Some(None),
            mm => mm.parse::<f64>().ok().filter(|mm| (1.0..=2000.0).contains(mm)).map(Some),
        };
        let r = Modal::new(UiId::unique("schedule-column-width"), t(msg!("Column Width"))).icon(Icon::SchedWidth).width(360.0).show(
            ctx,
            |ui| {
                popup::body(ui, |ui| {
                    ui.horizontal(|ui| {
                        let l = ui.label(t(msg!("Width on paper, mm:")));
                        ui.add(TextEdit::singleline(&mut d.text).desired_width(90.0).hint_text(t("auto"))).labelled_by(l.id);
                    });
                    ui.label(RichText::new(t(msg!("Left empty, the columns are as wide as their cells need."))).color(pal().muted));
                });
                popup::footer(ui, |ui| {
                    ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                        close = ui.button(t("Cancel")).clicked();
                        ok = ui.add_enabled(typed(&d.text).is_some(), popup::primary(t("OK"))).clicked();
                        ok |= typed(&d.text).is_some() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    });
                });
            },
        );
        if ok && let (Some(width), Some((_, sc))) = (typed(&d.text), self.shown_schedule()) {
            let mut fields = schedule::fields_of(&sc);
            for i in &d.fields {
                if let Some(f) = fields.get_mut(*i) {
                    f.width_mm = width;
                }
            }
            self.change_schedule(json!({"fields": fields}));
            return;
        }
        if !close && !r.should_close() {
            self.schedule_dialogs.width = Some(d);
        }
    }

    fn delete_rows_window(&mut self, ctx: &Context) {
        let Some(ids) = self.schedule_dialogs.deleting.take() else { return };
        let (mut ok, mut close) = (false, false);
        let model = Arc::clone(&self.session.model);
        let r = Modal::new(UiId::unique("schedule-delete-rows"), t(msg!("Delete Rows"))).icon(Icon::Delete).width(440.0).show(ctx, |ui| {
            popup::body(ui, |ui| {
                ui.label(t(msg!("A row goes with its element. These are deleted from the project, in every view:")));
                ui.add_space(4.0);
                for id in ids.iter().take(NAMED) {
                    ui.label(called(&model, *id));
                }
                if ids.len() > NAMED {
                    let more = tf(msg!("and {} more"), &[&(ids.len() - NAMED).to_string()]);
                    ui.label(RichText::new(more).color(pal().muted));
                }
            });
            popup::footer(ui, |ui| {
                ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                    close = ui.button(t("Cancel")).clicked();
                    ok = ui.add(popup::primary(t(msg!("Delete Elements")))).clicked();
                });
            });
        });
        if ok {
            self.schedule_view().at = None;
            self.delete_elements(ids);
        } else if !close && !r.should_close() {
            self.schedule_dialogs.deleting = Some(ids);
        }
    }
}
