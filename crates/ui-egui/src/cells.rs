//! A grid of cells to type in, as a spreadsheet's: a cell or a range picked with the mouse or the arrows, a value typed over or
//! edited in place, Tab and Enter from cell to cell, copy and paste as tab-separated text. It draws and reads the keys; what a
//! cell holds is its caller's, which is told what was done ([`Did`]) and says whether it was taken ([`Cells::go`]).
//! Key Tables types in it, and the Classification Manager's keynotes.

use bimcraft_i18n::msg;
use egui::text::{CCursor, CCursorRange};
use egui::{
    Align, Align2, CursorIcon, Event, EventFilter, FontId, Id as UiId, Key, Layout, Modifiers, Pos2, Rect, Response, Role, ScrollArea,
    Sense, Shape, Stroke, StrokeKind, TextEdit, Ui, UiBuilder, WidgetInfo, pos2, vec2,
};

use crate::lang::{t, tf};
use crate::style::pal;

const ROW: f32 = 24.0;
/// The column of row numbers, and the last one that adds a column.
pub(crate) const NUMBERS: f32 = 40.0;
const PLUS: f32 = 30.0;
const PAD: f32 = 7.0;
/// A tick box's side.
const TICK: f32 = 14.0;
/// How far a step of a tree goes in, and how wide the button of a cell's list is.
const STEP: f32 = 14.0;
const ARROW: f32 = 20.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Holds {
    Text,
    Number,
    Tick,
}

pub(crate) struct Column {
    pub name: String,
    /// What its numbers are in, said weakly after its name.
    pub unit: String,
    pub holds: Holds,
    /// Told, not typed in, and a link; such columns come after those that are.
    pub told: bool,
    pub width: f32,
}

/// What there is to draw. The first column is the row's name and stays in view with the headings.
pub(crate) struct Grid<'a> {
    pub columns: &'a [Column],
    pub rows: usize,
    /// What a cell says; a tick's is "1" or not.
    pub text: &'a dyn Fn(usize, usize) -> String,
    /// What was typed in a cell and refused, which it shows until it is put right.
    pub refused: &'a dyn Fn(usize, usize) -> Option<String>,
    /// What the empty row after the last says.
    pub tail: &'a str,
    /// Whether the keys are its to take: not while a box stands over it.
    pub live: bool,
    /// Whether its columns are its caller's own and its rows in an order of their own: a row can be added or deleted, no more.
    pub fixed: bool,
    /// The column that is stepped in under the row above, and by how many steps in each row.
    pub tree: Option<(usize, &'a dyn Fn(usize) -> usize)>,
    /// The column picked from a list too, and a row's list: what each choice types, and what it says.
    pub picks: Option<(usize, &'a Choices<'a>)>,
}

/// The choices of a row's cell: what each types, and what it says.
pub(crate) type Choices<'a> = dyn Fn(usize) -> Vec<(String, String)> + 'a;

/// Where the pick goes after a value is taken.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Go {
    /// Picked elsewhere already, or nowhere to go.
    Stay,
    Enter,
    EnterUp,
    Tab,
    TabBack,
    /// By an arrow: rows and columns.
    By(i32, i32),
}

/// What the user did, for the caller to do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Did {
    /// A value typed in a cell; `row` is the row count where it is the row to add.
    Typed {
        row: usize,
        column: usize,
        text: String,
        go: Go,
    },
    Toggled {
        row: usize,
        column: usize,
    },
    /// Rows of cells, to go from `row` and `column` on.
    Pasted {
        row: usize,
        column: usize,
        cells: Vec<Vec<String>>,
    },
    Cleared {
        rows: Vec<usize>,
        columns: Vec<usize>,
    },
    /// The value refused in a cell let go.
    GaveUp {
        row: usize,
        column: usize,
    },
    AddColumn,
    Heading(HeadingMenu, usize),
    Row(RowMenu, usize),
    DeleteRows(Vec<usize>),
    /// A cell told, not typed in, clicked as the link it is.
    Followed(usize),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum HeadingMenu {
    Rename,
    ChangeKind,
    Left,
    Right,
    Delete,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RowMenu {
    Above,
    Below,
    Delete,
}

struct Edit {
    text: String,
    /// Whether the arrows move the caret (F2, a double click) and not the pick (typed over).
    caret: bool,
    /// Its field just made, to be given the keys and the caret at its end.
    fresh: bool,
}

/// The grid's state between frames.
#[derive(Default)]
pub(crate) struct Cells {
    /// The cell picked, row and column, and the one its range runs from.
    at: Option<(usize, usize)>,
    from: (usize, usize),
    edit: Option<Edit>,
    /// The column a run of Tabs began in, which Enter goes back to.
    tabbed: Option<usize>,
    /// To be scrolled to the cell picked, and to be given the keys.
    seek: bool,
    take_keys: bool,
}

impl Cells {
    /// Cell `row`, `column` picked, the keys the grid's.
    pub(crate) fn pick(&mut self, row: usize, column: usize) {
        self.at = Some((row, column));
        self.from = (row, column);
        self.edit = None;
        self.tabbed = None;
        self.seek = true;
        self.take_keys = true;
    }

    /// The keys the grid's again, after a box over it closes.
    pub(crate) fn focus(&mut self) {
        self.take_keys = true;
    }

    pub(crate) fn editing(&self) -> bool {
        self.edit.is_some()
    }

    /// The row picked is at `row` now, the column kept: rows sort themselves as they are typed.
    pub(crate) fn moved(&mut self, row: usize) {
        if let Some((_, column)) = self.at {
            (self.at, self.from, self.seek) = (Some((row, column)), (row, column), true);
        }
    }

    pub(crate) fn picked(&self) -> Option<(usize, usize)> {
        self.at
    }

    /// The pick moved as `go` says in a grid of `rows` and `columns` typed in, once the value is taken. Past the last row is
    /// the row to add, whose name alone is typed.
    pub(crate) fn go(&mut self, go: Go, rows: usize, columns: usize) {
        let Some((row, column)) = self.at else { return };
        let last = columns.saturating_sub(1);
        let tabbed = self.tabbed.take();
        let to = match go {
            Go::Stay => return,
            Go::Enter => (row + 1, tabbed.unwrap_or(column)),
            Go::EnterUp => (row.saturating_sub(1), tabbed.unwrap_or(column)),
            Go::Tab => {
                self.tabbed = Some(tabbed.unwrap_or(column));
                if column >= last { (row + 1, 0) } else { (row, column + 1) }
            }
            Go::TabBack => {
                self.tabbed = tabbed;
                match (row, column) {
                    (0, 0) => (0, 0),
                    (_, 0) => (row - 1, last),
                    _ => (row, column - 1),
                }
            }
            Go::By(down, right) => (row.saturating_add_signed(down as isize), column.saturating_add_signed(right as isize)),
        };
        self.at = Some(held(to, rows, columns));
        self.from = self.at.unwrap_or_default();
        self.seek = true;
    }

    /// The rows and the columns of the range picked, first and last.
    fn range(&self) -> Option<((usize, usize), (usize, usize))> {
        let (row, column) = self.at?;
        let (r, c) = self.from;
        Some(((row.min(r), row.max(r)), (column.min(c), column.max(c))))
    }

    fn begin(&mut self, text: String, caret: bool) {
        self.edit = Some(Edit { text, caret, fresh: true });
    }

    /// The edit under way, if there is one, as something typed.
    fn commit(&mut self, go: Go) -> Option<Did> {
        let edit = self.edit.take()?;
        let (row, column) = self.at?;
        self.take_keys = true;
        Some(Did::Typed { row, column, text: edit.text, go })
    }

    /// The grid drawn `size` big, its keys and clicks read: what was done this frame, in order.
    pub(crate) fn show(&mut self, ui: &mut Ui, id: UiId, size: egui::Vec2, grid: &Grid) -> Vec<Did> {
        let mut did = Vec::new();
        let typed_in = grid.columns.iter().filter(|c| !c.told).count();
        // A row or a column gone since takes the pick with it.
        if let Some(at) = self.at {
            let to = held(at, grid.rows, typed_in);
            if to != at {
                (self.at, self.from) = (Some(to), to);
            }
            self.from = held(self.from, grid.rows, typed_in);
        }
        let field = id.with("field");
        if self.take_keys && self.edit.is_none() && grid.live {
            // Asked for until they are the grid's: a click, or a box closing over it, takes them away in its own frame.
            if ui.memory(|m| m.has_focus(id)) && !ui.input(|i| i.pointer.any_pressed() || i.pointer.any_released()) {
                self.take_keys = false;
            } else {
                ui.memory_mut(|m| m.request_focus(id));
                ui.ctx().request_repaint();
            }
        }
        let ours = ui.memory(|m| m.has_focus(id) || m.has_focus(field)) || self.edit.as_ref().is_some_and(|e| e.fresh);
        if ours && grid.live {
            self.keys(ui, grid, typed_in, &mut did);
        }

        let (outer, _) = ui.allocate_exact_size(size, Sense::hover());
        // What holds the keys: under the cells, so it takes no click of theirs.
        ui.interact(outer, id, Sense::focusable_noninteractive());
        // A click on a cell is one elsewhere to egui, which takes the keys away as the button comes up.
        let clicked = ui.input(|i| i.pointer.any_click() && i.pointer.interact_pos().is_some_and(|p| outer.contains(p)));
        self.take_keys |= clicked && self.at.is_some();
        ui.painter().rect_filled(outer, 0.0, pal().surface);
        // A few pixels short of the frame, so a column cut there reads as one to scroll to.
        let within = Rect::from_min_max(outer.min + vec2(1.0, 1.0), outer.max - vec2(5.0, 1.0));
        let mut inside = ui.new_child(UiBuilder::new().id_salt(id).max_rect(within));
        ScrollArea::both().id_salt((id, "scroll")).auto_shrink([false, false]).show_viewport(&mut inside, |ui, view| {
            self.draw(ui, id, view, grid, typed_in, &mut did);
        });
        ui.painter().rect_stroke(outer, 0.0, Stroke::new(1.0, pal().border), StrokeKind::Inside);
        let all = EventFilter { tab: true, horizontal_arrows: true, vertical_arrows: true, escape: true };
        ui.memory_mut(|m| m.set_focus_lock_filter(id, all));
        did
    }

    /// The keys, while the grid has them.
    fn keys(&mut self, ui: &mut Ui, grid: &Grid, columns: usize, did: &mut Vec<Did>) {
        let pressed = |ui: &mut Ui, mods: Modifiers, key: Key| ui.input_mut(|i| i.consume_key(mods, key));
        // Text first: what is typed starts an edit, and an Enter of the same frame ends it.
        if self.edit.is_none()
            && let Some((row, column)) = self.at
        {
            let tick = grid.columns.get(column).is_some_and(|c| c.holds == Holds::Tick) && row < grid.rows;
            let typed: String = ui.input_mut(|i| {
                let mut typed = String::new();
                if !i.modifiers.command {
                    i.events.retain(|e| match e {
                        Event::Text(s) => {
                            typed.push_str(s);
                            false
                        }
                        _ => true,
                    });
                }
                typed
            });
            if tick && typed == " " {
                ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Space));
                did.push(Did::Toggled { row, column });
            } else if !typed.is_empty() {
                self.from = (row, column);
                self.begin(typed, false);
            } else if pressed(ui, Modifiers::NONE, Key::F2) {
                self.edit_in_place(grid, row, column);
            }
        }
        // Rows pasted into a cell with nothing typed in it yet go into cells, not into its text.
        if self.edit.as_ref().is_some_and(|e| e.text.is_empty())
            && let Some((row, column)) = self.at
        {
            let mut pasted = None;
            ui.input_mut(|i| {
                i.events.retain(|e| match e {
                    Event::Paste(s) if pasted.is_none() => {
                        let cells = untabbed(s);
                        let several = cells.len() > 1 || cells.first().is_some_and(|c| c.len() > 1);
                        if several {
                            pasted = Some(cells);
                        }
                        !several
                    }
                    _ => true,
                });
            });
            if let Some(cells) = pasted {
                self.edit = None;
                self.take_keys = true;
                did.push(Did::Pasted { row, column, cells });
                return;
            }
        }
        let caret = self.edit.as_ref().is_some_and(|e| e.caret);
        let mut moves = vec![
            (Modifiers::SHIFT, Key::Enter, Go::EnterUp),
            (Modifiers::NONE, Key::Enter, Go::Enter),
            (Modifiers::SHIFT, Key::Tab, Go::TabBack),
            (Modifiers::NONE, Key::Tab, Go::Tab),
        ];
        let arrows = [(Key::ArrowUp, (-1, 0)), (Key::ArrowDown, (1, 0)), (Key::ArrowLeft, (0, -1)), (Key::ArrowRight, (0, 1))];
        if self.edit.is_none() {
            for (key, (down, right)) in arrows {
                while let Some((row, column)) = self.at
                    && pressed(ui, Modifiers::SHIFT, key)
                {
                    let to = (row.saturating_add_signed(down), column.saturating_add_signed(right));
                    self.at = Some((to.0.min(grid.rows.saturating_sub(1)), to.1.min(columns.saturating_sub(1))));
                    self.seek = true;
                }
            }
        }
        if !caret {
            moves.extend(arrows.map(|(key, (down, right))| (Modifiers::NONE, key, Go::By(down as i32, right as i32))));
        }
        for (mods, key, go) in moves {
            while self.at.is_some() && pressed(ui, mods, key) {
                match self.commit(go) {
                    // Where it goes is the caller's to say: a value refused stays.
                    Some(typed) => did.push(typed),
                    None => match self.at.filter(|&(r, c)| matches!(go, Go::Enter | Go::EnterUp) && (grid.refused)(r, c).is_some()) {
                        Some((row, column)) => self.edit_in_place(grid, row, column),
                        None => self.go(go, grid.rows, columns),
                    },
                }
            }
        }
        if let Some((row, column)) = self.at
            && pressed(ui, Modifiers::NONE, Key::Escape)
        {
            if self.edit.take().is_some() {
                self.take_keys = true;
            } else if (grid.refused)(row, column).is_some() {
                did.push(Did::GaveUp { row, column });
            } else {
                self.at = None;
                self.tabbed = None;
            }
        }
        if self.edit.is_some() {
            return;
        }
        let Some((rows, across)) = self.range() else { return };
        let all_across = across == (0, columns.saturating_sub(1));
        let picked: Vec<usize> = (rows.0..=rows.1).filter(|r| *r < grid.rows).collect();
        let mut clear = pressed(ui, Modifiers::NONE, Key::Delete) || pressed(ui, Modifiers::NONE, Key::Backspace);
        let (mut copy, mut cut, mut paste) = (false, false, None);
        ui.input_mut(|i| {
            i.events.retain(|e| match e {
                Event::Copy => {
                    copy = true;
                    false
                }
                Event::Cut => {
                    cut = true;
                    false
                }
                Event::Paste(s) => {
                    paste = Some(s.clone());
                    false
                }
                _ => true,
            });
        });
        if (copy || cut) && !picked.is_empty() {
            let cells: Vec<Vec<String>> = picked
                .iter()
                .map(|r| {
                    (across.0..=across.1)
                        .map(|c| {
                            let text = (grid.text)(*r, c);
                            match grid.columns.get(c).map(|c| c.holds) {
                                Some(Holds::Tick) if !text.is_empty() => t(if text == "1" { "Yes" } else { "No" }).to_string(),
                                _ => text,
                            }
                        })
                        .collect()
                })
                .collect();
            ui.ctx().copy_text(tabbed(&cells));
            clear |= cut;
        }
        if let Some(text) = paste {
            let mut cells = untabbed(&text);
            if let [only] = &cells[..]
                && let [one] = &only[..]
            {
                // One value fills the range.
                let one = one.clone();
                cells = vec![vec![one; across.1 - across.0 + 1]; rows.1 - rows.0 + 1];
            }
            if !cells.is_empty() {
                did.push(Did::Pasted { row: rows.0, column: across.0, cells });
            }
        }
        if clear && !picked.is_empty() {
            did.push(if all_across && columns > 1 && !cut {
                Did::DeleteRows(picked)
            } else {
                Did::Cleared { rows: picked, columns: (across.0..=across.1).collect() }
            });
        }
    }

    /// Cell `row`, `column` edited where it stands, from what was refused there or what it says.
    fn edit_in_place(&mut self, grid: &Grid, row: usize, column: usize) {
        if row >= grid.rows {
            if column == 0 {
                self.begin(String::new(), true);
            }
        } else if grid.columns.get(column).is_some_and(|c| !c.told) {
            let said = (grid.refused)(row, column).unwrap_or_else(|| match grid.columns.get(column).map(|c| c.holds) {
                Some(Holds::Tick) => t(if (grid.text)(row, column) == "1" { "Yes" } else { "No" }).to_string(),
                _ => (grid.text)(row, column),
            });
            self.begin(said, true);
        }
    }

    fn draw(&mut self, ui: &mut Ui, id: UiId, view: Rect, grid: &Grid, typed_in: usize, did: &mut Vec<Did>) {
        // Each column's left edge from the content's, the row numbers' first.
        let mut lefts = vec![NUMBERS];
        for c in grid.columns {
            lefts.push(lefts.last().copied().unwrap_or(0.0) + c.width);
        }
        let width = lefts.last().copied().unwrap_or(0.0) + if grid.fixed { 1.0 } else { PLUS };
        let height = ROW * (grid.rows + 2) as f32;
        let origin = ui.max_rect().min;
        ui.set_min_size(vec2(width, height));
        let shown = Rect::from_min_size(origin + view.min.to_vec2(), view.size());
        // The headings and the first column stand still.
        let still = lefts.get(1).copied().unwrap_or(NUMBERS);
        let left = |c: usize| if c == 0 { shown.left() + NUMBERS } else { origin.x + lefts.get(c).copied().unwrap_or(0.0) };
        let cell = |r: usize, c: usize| {
            let w = grid.columns.get(c).map_or(0.0, |c| c.width);
            Rect::from_min_size(pos2(left(c), origin.y + ROW * (r + 1) as f32), vec2(w, ROW))
        };
        if std::mem::take(&mut self.seek)
            && let Some((r, c)) = self.at
        {
            let mut to = cell(r, c);
            to.min.y -= ROW;
            to.min.x -= if c == 0 { 0.0 } else { still };
            ui.scroll_to_rect(to, None);
        }
        let first = ((view.top() / ROW).floor().max(0.0) as usize).min(grid.rows);
        let last = ((view.bottom() / ROW).ceil().max(0.0) as usize).min(grid.rows);
        let body = Rect::from_min_max(shown.min + vec2(still, ROW), shown.max);
        let side = Rect::from_min_max(shown.min + vec2(0.0, ROW), pos2(shown.left() + still, shown.bottom()));
        let heads = Rect::from_min_max(shown.min + vec2(still, 0.0), pos2(shown.right(), shown.top() + ROW));
        let corner = Rect::from_min_size(shown.min, vec2(still, ROW));
        let font = egui::TextStyle::Body.resolve(ui.style());
        let line = Stroke::new(1.0, pal().border);
        let range = self.range();
        let editing = self.edit.is_some();

        // The cells under the headings, then the first column over them.
        for (area, columns) in [(body, 1..grid.columns.len()), (side, 0..grid.columns.len().min(1))] {
            if columns.start == 0 {
                ui.painter().rect_filled(side, 0.0, pal().surface);
            }
            let painter = ui.painter().with_clip_rect(area.intersect(ui.clip_rect()));
            for r in first..last {
                for c in columns.clone() {
                    let at = cell(r, c);
                    let seen = at.intersect(area);
                    if seen.width() < 1.0 || seen.height() < 1.0 {
                        continue;
                    }
                    let Some(column) = grid.columns.get(c) else { continue };
                    let refused = (grid.refused)(r, c);
                    let text = refused.clone().unwrap_or_else(|| (grid.text)(r, c));
                    if range.is_some_and(|(rows, across)| {
                        self.at != Some(self.from) && (rows.0..=rows.1).contains(&r) && (across.0..=across.1).contains(&c)
                    }) {
                        painter.rect_filled(at, 0.0, pal().select_fill);
                    }
                    painter.hline(at.x_range(), at.bottom(), line);
                    painter.vline(at.right(), at.y_range(), line);
                    let ink = if column.told { pal().accent_ink } else { pal().text };
                    if column.holds == Holds::Tick && refused.is_none() {
                        tick(&painter, at.center(), text == "1");
                    } else {
                        let steps = grid.tree.filter(|(tree, _)| *tree == c).map_or(0, |(_, steps)| steps(r));
                        let at = at.with_min_x((at.left() + STEP * steps as f32).min(at.right() - 4.0 * PAD).max(at.left()));
                        written(&painter, at, &text, column.holds == Holds::Number, &font, ink);
                    }
                    if refused.is_some() {
                        painter.rect_stroke(at.shrink(1.0), 0.0, Stroke::new(1.5, pal().error), StrokeKind::Inside);
                    }
                    if column.told {
                        if !text.is_empty() {
                            let link = ui.interact(seen, id.with(("told", r)), Sense::CLICK);
                            link.widget_info(|| WidgetInfo::labeled(Role::Link, true, format!("{}, {}", (grid.text)(r, 0), column.name)));
                            if link
                                .on_hover_text(t("Close this window and select them"))
                                .on_hover_cursor(CursorIcon::PointingHand)
                                .clicked()
                            {
                                did.push(Did::Followed(r));
                            }
                        }
                        continue;
                    }
                    let r_ = ui.interact(seen, id.with(("cell", r, c)), Sense::CLICK | Sense::DRAG);
                    r_.widget_info(|| {
                        let mut info = WidgetInfo::labeled(Role::GridCell, true, format!("{}, {}", (grid.text)(r, 0), column.name));
                        info.current_text_value = Some(text.clone());
                        if column.holds == Holds::Tick {
                            info.selected = Some(text == "1");
                        }
                        info
                    });
                    if editing && self.at == Some((r, c)) {
                        continue;
                    }
                    self.pointed(ui, id, &r_, (r, c), did);
                    let on_tick = column.holds == Holds::Tick
                        && r_.clicked()
                        && r_
                            .interact_pointer_pos()
                            .is_some_and(|p| Rect::from_center_size(at.center(), vec2(TICK, TICK) * 1.4).contains(p));
                    if on_tick {
                        did.push(Did::Toggled { row: r, column: c });
                    } else if r_.double_clicked() && column.holds != Holds::Tick {
                        self.edit_in_place(grid, r, c);
                    }
                    r_.context_menu(|ui| row_menu(ui, r, grid.fixed, did));
                }
            }
        }

        // A drag over the cells takes the range to the cell under the pointer.
        if let Some(p) = ui.input(|i| i.pointer.primary_down().then(|| i.pointer.interact_pos()).flatten())
            && ui.data(|d| d.get_temp::<bool>(id.with("dragging"))).unwrap_or(false)
            && self.at.is_some()
            && !editing
        {
            let row = (((p.y - origin.y) / ROW).floor() as i64 - 1).clamp(0, grid.rows.saturating_sub(1) as i64) as usize;
            let column = (0..typed_in).rev().find(|c| p.x >= left(*c)).unwrap_or(0);
            if grid.rows > 0 && self.at != Some((row, column)) {
                self.at = Some((row, column));
                self.seek = true;
            }
        } else {
            ui.data_mut(|d| d.remove::<bool>(id.with("dragging")));
        }

        // The row to add.
        let add = Rect::from_min_size(pos2(shown.left() + NUMBERS, origin.y + ROW * (grid.rows + 1) as f32), vec2(still - NUMBERS, ROW));
        if add.intersects(side) {
            let painter = ui.painter().with_clip_rect(Rect::from_min_max(side.min, shown.max).intersect(ui.clip_rect()));
            painter.text(add.left_center() + vec2(PAD, 0.0), Align2::LEFT_CENTER, grid.tail, font.clone(), pal().muted.gamma_multiply(0.8));
            let r = ui.interact(add.intersect(side), id.with("add-row"), Sense::CLICK);
            r.widget_info(|| WidgetInfo::labeled(Role::GridCell, true, grid.tail));
            if r.clicked() {
                self.leave(did);
                self.pick(grid.rows, 0);
                self.begin(String::new(), true);
            }
        }

        // The row numbers.
        {
            let painter = ui.painter().with_clip_rect(side.intersect(ui.clip_rect()));
            painter.rect_filled(Rect::from_min_size(side.min, vec2(NUMBERS, side.height())), 0.0, pal().bar);
            for r in first..last {
                let at = Rect::from_min_size(pos2(shown.left(), origin.y + ROW * (r + 1) as f32), vec2(NUMBERS, ROW));
                if range.is_some_and(|(rows, _)| (rows.0..=rows.1).contains(&r)) {
                    painter.rect_filled(at, 0.0, pal().select_fill);
                }
                painter.hline(at.x_range(), at.bottom(), line);
                painter.vline(at.right(), at.y_range(), line);
                let name = (r + 1).to_string();
                painter.text(at.center(), Align2::CENTER_CENTER, &name, font.clone(), pal().muted);
                let seen = at.intersect(side);
                if seen.height() < 1.0 {
                    continue;
                }
                let n = ui.interact(seen, id.with(("row", r)), Sense::CLICK);
                n.widget_info(|| WidgetInfo::labeled(Role::RowHeader, true, tf("Row {}", &[&name])));
                let within =
                    range.is_some_and(|(rows, across)| (rows.0..=rows.1).contains(&r) && across.0 == 0 && across.1 + 1 == typed_in);
                if n.clicked() || (n.secondary_clicked() && !within) {
                    self.leave(did);
                    let from = if n.clicked() && ui.input(|i| i.modifiers.shift) { self.from.0 } else { r };
                    self.at = Some((r, typed_in.saturating_sub(1)));
                    self.from = (from, 0);
                    self.tabbed = None;
                    self.take_keys = true;
                }
                n.context_menu(|ui| row_menu(ui, r, grid.fixed, did));
            }
        }

        // The headings.
        for (area, columns) in [(heads, 1..grid.columns.len()), (corner, 0..grid.columns.len().min(1))] {
            let painter = ui.painter().with_clip_rect(area.intersect(ui.clip_rect()));
            painter.rect_filled(area, 0.0, pal().bar);
            for c in columns {
                let Some(column) = grid.columns.get(c) else { continue };
                let at = Rect::from_min_size(pos2(left(c), shown.top()), vec2(column.width, ROW));
                painter.vline(at.right(), at.y_range(), line);
                let ink = if column.told { pal().muted } else { pal().text };
                let name = painter.layout_no_wrap(column.name.clone(), font.clone(), ink);
                let unit = painter.layout_no_wrap(column.unit.clone(), font.clone(), pal().muted);
                let y = at.center().y - name.size().y / 2.0;
                let wide = name.size().x + if column.unit.is_empty() { 0.0 } else { 5.0 + unit.size().x };
                let x = if column.holds == Holds::Number { (at.right() - PAD - wide).max(at.left() + PAD) } else { at.left() + PAD };
                let after = x + name.size().x + 5.0;
                let within = painter.with_clip_rect(at.intersect(painter.clip_rect()));
                within.galley(pos2(x, y), name, ink);
                within.galley(pos2(after, y), unit, pal().muted);
                let seen = at.intersect(area);
                if column.told || c == 0 || seen.width() < 1.0 {
                    continue;
                }
                let h = ui.interact(seen, id.with(("heading", c)), Sense::CLICK);
                h.widget_info(|| WidgetInfo::labeled(Role::ColumnHeader, true, &column.name));
                if h.clicked() || h.secondary_clicked() {
                    self.leave(did);
                    if grid.rows > 0 {
                        (self.at, self.from) = (Some((grid.rows - 1, c)), (0, c));
                        self.take_keys = true;
                    }
                }
                if grid.fixed {
                    continue;
                }
                h.context_menu(|ui| {
                    for (label, ask, on) in [
                        (msg!("Rename…"), HeadingMenu::Rename, true),
                        (msg!("Change Kind…"), HeadingMenu::ChangeKind, true),
                        (msg!("Move Left"), HeadingMenu::Left, c > 1),
                        (msg!("Move Right"), HeadingMenu::Right, c + 1 < typed_in),
                        (msg!("Delete Column"), HeadingMenu::Delete, true),
                    ] {
                        if ui.add_enabled(on, egui::Button::new(t(label))).clicked() {
                            did.push(Did::Heading(ask, c));
                            ui.close();
                        }
                    }
                });
            }
            painter.hline(area.x_range(), area.bottom(), line);
        }
        // A column to add, after the last.
        let plus = Rect::from_min_size(pos2(origin.x + width - PLUS, shown.top()), vec2(PLUS, ROW));
        if !grid.fixed && plus.intersect(heads).width() > 1.0 {
            let r = ui.interact(plus.intersect(heads), id.with("add-column"), Sense::CLICK).on_hover_text(t("Add a column"));
            r.widget_info(|| WidgetInfo::labeled(Role::Button, true, t("Add a column")));
            let painter = ui.painter().with_clip_rect(heads.intersect(ui.clip_rect()));
            if r.hovered() {
                painter.rect_filled(plus, 0.0, pal().hover_fill);
            }
            painter.text(plus.center(), Align2::CENTER_CENTER, "+", FontId::proportional(17.0), pal().text);
            if r.clicked() {
                self.leave(did);
                did.push(Did::AddColumn);
            }
        }

        // The cell picked, and the field of the one typed in.
        if let Some((r, c)) = self.at.filter(|(r, _)| *r <= grid.rows) {
            let area = if c == 0 { Rect::from_min_max(side.min, pos2(side.right(), shown.bottom())) } else { body };
            let at = cell(r, c);
            if let Some(edit) = &mut self.edit {
                let mut child = ui.new_child(UiBuilder::new().id_salt("edit").max_rect(at).layout(Layout::left_to_right(Align::Center)));
                child.set_clip_rect(area.intersect(ui.clip_rect()).expand(1.0));
                child.painter().rect_filled(at, 0.0, pal().surface);
                let number = grid.columns.get(c).is_some_and(|c| c.holds == Holds::Number);
                let field = id.with("field");
                let all = EventFilter { tab: true, horizontal_arrows: true, vertical_arrows: true, escape: true };
                let out = TextEdit::singleline(&mut edit.text)
                    .id(field)
                    .frame(egui::Frame::NONE)
                    .margin(vec2(PAD - 1.0, 2.0))
                    .align(if number { Align2::RIGHT_CENTER } else { Align2::LEFT_CENTER })
                    .event_filter(all)
                    .desired_width(at.width() - 2.0 * PAD)
                    .show(&mut child);
                if std::mem::take(&mut edit.fresh) {
                    child.memory_mut(|m| m.request_focus(field));
                    let mut state = out.state;
                    state.cursor.set_char_range(Some(CCursorRange::one(CCursor::new(edit.text.chars().count()))));
                    state.store(child.ctx(), field);
                    child.ctx().request_repaint();
                }
            }
            let painter = ui.painter().with_clip_rect(area.expand(1.0).intersect(ui.clip_rect()));
            let wrong = self.edit.is_none() && (grid.refused)(r, c).is_some();
            painter.rect_stroke(at, 0.0, Stroke::new(2.0, if wrong { pal().error } else { pal().accent }), StrokeKind::Inside);
            if let Some((_, choices)) = grid.picks.filter(|(column, _)| *column == c && r < grid.rows && self.edit.is_none()) {
                let button = at.shrink(2.0).with_min_x(at.right() - ARROW);
                if let Some(text) = self.choose(ui, id, button.intersect(area), at, &|| choices(r)) {
                    did.push(Did::Typed { row: r, column: c, text, go: Go::Stay });
                }
            }
        }
    }

    /// The list of the cell picked at `at`, opened by the arrow at `button`: the text of the one chosen.
    fn choose(&mut self, ui: &mut Ui, id: UiId, button: Rect, at: Rect, choices: &dyn Fn() -> Vec<(String, String)>) -> Option<String> {
        if button.width() < 1.0 || button.height() < 1.0 {
            return None;
        }
        let r = ui.interact(button, id.with("choose"), Sense::CLICK);
        r.widget_info(|| WidgetInfo::labeled(Role::ComboBox, true, t("Choose from the list")));
        let painter = ui.painter().with_clip_rect(button);
        painter.rect_filled(button, 0.0, if r.hovered() { pal().hover_fill } else { pal().surface });
        let c = button.center();
        let caret = vec![c + vec2(-4.0, -2.0), c + vec2(4.0, -2.0), c + vec2(0.0, 3.0)];
        painter.add(Shape::convex_polygon(caret, pal().icon, Stroke::NONE));
        let mut chosen = None;
        egui::Popup::menu(&r).id(id.with("choices")).anchor(at).width(at.width().max(260.0)).show(|ui| {
            let choices = choices();
            let height = ui.spacing().interact_size.y;
            ScrollArea::vertical().max_height(height * 10.0).show_rows(ui, height, choices.len(), |ui, range| {
                ui.set_min_width(240.0);
                for (text, said) in choices.get(range).unwrap_or_default() {
                    if ui.add(egui::Button::selectable(false, said).truncate()).clicked() {
                        chosen = Some(text.clone());
                        ui.close();
                    }
                }
            });
        });
        chosen
    }

    /// The edit left by a click elsewhere, its value given to be taken.
    fn leave(&mut self, did: &mut Vec<Did>) {
        if let Some(typed) = self.commit(Go::Stay) {
            did.push(typed);
        }
    }

    /// The mouse on cell `at`: a press picks it, with Shift runs the range to it, and starts a range dragged.
    fn pointed(&mut self, ui: &mut Ui, id: UiId, r: &Response, at: (usize, usize), did: &mut Vec<Did>) {
        let within = self.range().is_some_and(|(rows, across)| (rows.0..=rows.1).contains(&at.0) && (across.0..=across.1).contains(&at.1));
        let pressed = r.contains_pointer() && r.is_pointer_button_down_on() && ui.input(|i| i.pointer.primary_pressed());
        if !(pressed || (r.clicked() && self.at != Some(at)) || (r.secondary_clicked() && !within)) {
            return;
        }
        self.leave(did);
        if !(ui.input(|i| i.modifiers.shift) && self.at.is_some()) || r.secondary_clicked() {
            self.from = at;
        }
        self.at = Some(at);
        self.tabbed = None;
        self.take_keys = true;
        if pressed {
            ui.data_mut(|d| d.insert_temp(id.with("dragging"), true));
        }
    }
}

/// `(row, column)` kept in the grid: the row to add has its name alone.
fn held((row, column): (usize, usize), rows: usize, columns: usize) -> (usize, usize) {
    if row >= rows { (rows, 0) } else { (row, column.min(columns.saturating_sub(1))) }
}

fn row_menu(ui: &mut Ui, row: usize, fixed: bool, did: &mut Vec<Did>) {
    for (label, ask) in
        [(msg!("Insert Row Above"), RowMenu::Above), (msg!("Insert Row Below"), RowMenu::Below), (msg!("Delete Row"), RowMenu::Delete)]
    {
        if fixed && ask != RowMenu::Delete {
            continue;
        }
        if ui.button(t(label)).clicked() {
            did.push(Did::Row(ask, row));
            ui.close();
        }
    }
}

fn written(painter: &egui::Painter, at: Rect, text: &str, number: bool, font: &FontId, ink: egui::Color32) {
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_string(), font.clone(), ink);
    job.wrap = egui::text::TextWrapping::truncate_at_width((at.width() - 2.0 * PAD).max(1.0));
    let galley = painter.layout_job(job);
    let x = if number { at.right() - PAD - galley.size().x } else { at.left() + PAD };
    painter.galley(pos2(x, at.center().y - galley.size().y / 2.0), galley, ink);
}

fn tick(painter: &egui::Painter, c: Pos2, on: bool) {
    let square = Rect::from_center_size(c, vec2(TICK, TICK));
    painter.rect_stroke(square, 2.0, Stroke::new(1.0, pal().muted), StrokeKind::Inside);
    if on {
        painter.rect_filled(square, 2.0, pal().accent);
        let mark = vec![c + vec2(-3.5, 0.0), c + vec2(-1.0, 3.0), c + vec2(4.0, -3.5)];
        painter.add(Shape::line(mark, Stroke::new(1.8, if pal().accent.intensity() > 0.6 { pal().surface } else { egui::Color32::WHITE })));
    }
}

/// Cells as spreadsheets take them pasted: a tab between two, a line for each row.
fn tabbed(cells: &[Vec<String>]) -> String {
    let quoted = |s: &String| if s.contains(['\t', '\n', '"']) { format!("\"{}\"", s.replace('"', "\"\"")) } else { s.clone() };
    let mut out: String = cells.iter().map(|r| r.iter().map(quoted).collect::<Vec<_>>().join("\t")).collect::<Vec<_>>().join("\n");
    if cells.len() > 1 {
        out.push('\n');
    }
    out
}

/// What a spreadsheet copied, as rows of cells: a cell in quotes may hold tabs and lines, and a quote doubled.
fn untabbed(text: &str) -> Vec<Vec<String>> {
    let mut rows = vec![vec![String::new()]];
    let mut quoted = false;
    let mut chars = text.chars().filter(|c| *c != '\r').peekable();
    while let Some(ch) = chars.next() {
        let Some(row) = rows.last_mut() else { break };
        let Some(cell) = row.last_mut() else { break };
        match ch {
            '"' if quoted && chars.peek() == Some(&'"') => {
                chars.next();
                cell.push('"');
            }
            '"' if quoted => quoted = false,
            '"' if cell.is_empty() => quoted = true,
            '\t' if !quoted => row.push(String::new()),
            '\n' if !quoted => rows.push(vec![String::new()]),
            _ => cell.push(ch),
        }
    }
    // The line a spreadsheet ends its last row with.
    if rows.len() > 1 && rows.last().is_some_and(|r| r.len() == 1 && r[0].is_empty()) {
        rows.pop();
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cells_go_out_and_come_back_as_a_spreadsheet_has_them() {
        let cells = vec![vec!["Business".to_string(), "2' 6\"".into()], vec!["a\tb".into(), "two\nlines".into()]];
        assert_eq!(untabbed(&tabbed(&cells)), cells);
        assert_eq!(untabbed("A\t1\r\nB\t2\r\n"), [["A", "1"], ["B", "2"]]);
        assert_eq!(untabbed("one"), [["one"]]);
        // An inch mark inside a cell is no quote.
        assert_eq!(untabbed("6\"\t8\""), [["6\"", "8\""]]);
    }

    #[test]
    fn enter_after_a_run_of_tabs_goes_back_to_where_it_began() {
        let mut c = Cells::default();
        c.pick(0, 1);
        c.go(Go::Tab, 3, 4);
        c.go(Go::Tab, 3, 4);
        assert_eq!(c.picked(), Some((0, 3)));
        c.go(Go::Enter, 3, 4);
        assert_eq!(c.picked(), Some((1, 1)));
        c.go(Go::By(0, 2), 3, 4);
        c.go(Go::Tab, 3, 4);
        assert_eq!(c.picked(), Some((2, 0)), "past the last column is the next row");
        c.go(Go::EnterUp, 3, 4);
        c.go(Go::Enter, 3, 4);
        c.go(Go::Enter, 3, 4);
        assert_eq!(c.picked(), Some((3, 0)), "past the last row is the row to add");
    }
}
