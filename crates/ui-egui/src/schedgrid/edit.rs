//! Typing in the schedule's grid: a cell edited where it stands, a range filled, copied, pasted, cleared, and a text replaced
//! throughout. What is typed goes to `schedule_edit` as text, which reads it, writes it where the value is kept (the element or
//! its type) and says what it left out; every gesture is one undo step.

use bimcraft_core::model::Id;
use bimcraft_core::schedule::cells;
use bimcraft_core::schedule::{Column, Kind};
use bimcraft_i18n::msg;
use egui::{
    Color32, CursorIcon, Event, FontId, Key, KeyboardShortcut, Modifiers, Rect, Response, Sense, TextEdit, Ui, WidgetInfo, pos2, vec2,
};
use serde_json::{Value, json};

use super::{Asked, Cells, Lay, Reads, Shown, View};
use crate::lang::{t, tf};
use crate::style::pal;
use crate::{BimApp, Status};

/// The most cells a paste, a fill or a replace writes at once, as the command's own cap.
const MOST: usize = cells::MAX_CELLS;
/// The most choices the list under a cell shows.
const LISTED: usize = 60;

/// The cell being written.
#[derive(Clone)]
pub(super) struct Edit {
    pub(super) cell: (usize, usize),
    text: String,
    /// What it said before: left so, nothing is written.
    was: String,
    choices: Vec<String>,
    /// Opened by typing, which goes on from what was typed.
    typed: bool,
    /// Drawn once already, so it has the keyboard.
    begun: bool,
}

/// One cell's new text, with the elements its row lists.
pub(super) struct Set {
    pub(super) ids: Vec<Id>,
    pub(super) field: String,
    pub(super) value: Value,
}

impl Shown<'_> {
    /// Whether the cell can be typed in, and when not, why: said on hover.
    pub(super) fn can(&self, r: usize, c: usize) -> Result<(), &'static str> {
        const NO_ELEMENT: &str = msg!("This row lists no element");
        let id = self.ids(r).first().ok_or(NO_ELEMENT)?;
        let column = self.table.columns.get(c).ok_or(NO_ELEMENT)?;
        cells::editable(self.m, self.sc, *id, &column.field)
    }

    /// What the cell says, as it is typed: with no unit, prefix or suffix.
    fn text(&self, reads: &Reads, r: usize, c: usize) -> String {
        let (Some(column), Some(v)) = (self.table.columns.get(c), self.value(r, c)) else { return String::new() };
        match (column.kind, v) {
            (_, Value::Null) => String::new(),
            (Kind::Text, Value::String(s)) => s.clone(),
            _ => reads.value(column, column.format.as_ref(), v),
        }
    }

    pub(super) fn set(&self, r: usize, c: usize, value: Value) -> Option<Set> {
        self.can(r, c).ok()?;
        Some(Set { ids: self.ids(r).to_vec(), field: self.table.columns.get(c)?.field.clone(), value })
    }

    fn column(&self, c: usize) -> Option<&Column> {
        self.table.columns.get(c)
    }
}

/// Opens the cell the keys are at for writing: with what it says, or with `typed` in its place. A yes or no turns over instead.
pub(super) fn begin(shown: &Shown, reads: &Reads, view: &mut View, typed: Option<String>, asked: &mut Asked) {
    let Some((r, c)) = view.at.map(|_| view.to) else { return };
    if let Err(why) = shown.can(r, c) {
        asked.said = Some(t(why).to_string());
        return;
    }
    if shown.column(c).is_some_and(|x| x.kind == Kind::YesNo) {
        let on = shown.value(r, c).and_then(Value::as_bool).unwrap_or(false);
        asked.set.extend(shown.set(r, c, json!(!on)));
        return;
    }
    // A photo is chosen from files; typing gives the name of one the project has.
    if shown.is_photo(c) && typed.is_none() {
        asked.photos = Some((r, c));
        return;
    }
    let was = shown.text(reads, r, c);
    let choices = match (shown.ids(r).first(), shown.column(c)) {
        (Some(id), Some(x)) => cells::choices(shown.m, *id, &x.field),
        _ => Vec::new(),
    };
    view.at = Some((r, c));
    view.edit = Some(Edit { cell: (r, c), typed: typed.is_some(), text: typed.unwrap_or_else(|| was.clone()), was, choices, begun: false });
}

/// The field over the cell being written, and the list of what may be chosen under it. Enter writes and goes down, Tab along the
/// row, Shift+Enter starts a line in a text; a click elsewhere writes. Escape, which leaves it as it was, is
/// `BimApp::schedule_escape`'s.
pub(super) fn field(ui: &mut Ui, cells: &Response, lay: &impl Cells, shown: &Shown, view: &mut View, asked: &mut Asked) {
    let Some(mut edit) = view.edit.take() else { return };
    let (r, c) = edit.cell;
    let (Some(_), Some(column)) = (shown.rows.get(r), shown.column(c)) else { return };
    let rect = lay.cell(r, c);
    let (sight, id) = (lay.sight(c), cells.id.with("cell being written"));
    // On a sheet seen from afar the field is as tall as what is typed can be read at, over the cells round it.
    let font = lay.lettering(c).map(|size| FontId::proportional(size.clamp(13.0, 40.0)));
    // There it is also as wide as what is typed, with room to go on.
    let (tall, wide) = font.as_ref().map_or((0.0, 0.0), |f| {
        let text = ui.painter().layout_no_wrap(edit.text.clone(), f.clone(), pal().text).size().x;
        ((f.size * 1.4 + 4.0).max(22.0), (text + 3.0 * f.size).min(sight.width() / 2.0))
    });
    let least = rect.min.max(sight.min);
    let area = Rect::from_min_max(least, pos2(rect.right().max(rect.left() + wide.max(90.0)), rect.bottom().max(least.y + tall)));
    // Before the field sees them: what comes after the key that writes the cell is the next one's. That key may have come in one
    // frame with what opened the cell.
    let due = view.late.chars().next().filter(|c| matches!(c, '\n' | '\t'));
    let (enter, tab, back) = ui.input_mut(|i| {
        let from = if due.is_some() { Some(0) } else { i.events.iter().position(|e| writes(e).is_some()).map(|at| at + 1) };
        if due.is_some() {
            view.late.remove(0);
        }
        if let Some(from) = from {
            hold(&mut i.events, from, &mut view.late);
        }
        let back = i.consume_key(Modifiers::SHIFT, Key::Tab);
        (i.consume_key(Modifiers::NONE, Key::Enter), i.consume_key(Modifiers::NONE, Key::Tab), back)
    });
    let (enter, tab) = (enter || due == Some('\n'), tab || due == Some('\t'));
    ui.painter().rect_filled(area.expand(1.0), 2.0, pal().surface);
    let fresh = !edit.begun;
    if fresh {
        edit.begun = true;
        // The keyboard is its from this frame on, so that no letter typed fast is lost. All of it picked, so typing replaces it;
        // what was typed to open it is gone on from.
        ui.memory_mut(|m| m.request_focus(id));
        let mut state = egui::text_edit::TextEditState::default();
        let end = egui::text::CCursor::new(edit.text.chars().count());
        let from = if edit.typed { end } else { egui::text::CCursor::new(0) };
        state.cursor.set_char_range(Some(egui::text::CCursorRange::two(from, end)));
        // Ctrl+Z here goes back in what is typed in this cell, never to another's.
        state.store(ui.ctx(), id);
    }
    let shift_enter = KeyboardShortcut::new(Modifiers::SHIFT, Key::Enter);
    let writing = if column.kind == Kind::Text {
        TextEdit::multiline(&mut edit.text).desired_rows(1).return_key(shift_enter)
    } else {
        TextEdit::singleline(&mut edit.text)
    };
    let writing = match font {
        Some(font) => writing.font(font),
        None => writing,
    };
    let name = tf("Cell: {}", &[t(&column.field)]);
    let out = ui
        .scope_builder(egui::UiBuilder::new().max_rect(area), |ui| {
            // Tab is this field's: without the lock it takes the keyboard to the next thing on screen.
            writing.id(id).lock_focus(true).desired_width(area.width()).margin(vec2(5.0, 2.0)).show(ui)
        })
        .inner;
    let response = out.response.response;
    response.widget_info(|| WidgetInfo { label: Some(name.clone()), ..WidgetInfo::text_edit(true, "", &edit.text, "") });
    // The click that opened it was elsewhere, for the field.
    if fresh {
        response.request_focus();
    }
    let mut chosen = None;
    let list = listed(&edit);
    let mut over = false;
    if !list.is_empty() {
        let popup = egui::Area::new(id.with("choices")).order(egui::Order::Foreground).fixed_pos(area.left_bottom() + vec2(0.0, 2.0));
        let shown = popup.show(ui.ctx(), |ui| {
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                ui.set_min_width(area.width().max(140.0));
                egui::ScrollArea::vertical().max_height(220.0).show(ui, |ui| {
                    for choice in list {
                        if ui.selectable_label(*choice == edit.text, choice.as_str()).clicked() {
                            chosen = Some(choice.clone());
                        }
                    }
                });
            });
        });
        over = shown.response.contains_pointer();
    }
    let picked = chosen.is_some();
    if let Some(choice) = chosen {
        edit.text = choice;
    }
    // A press on the list takes the keyboard from the field, and is no click elsewhere.
    let left = !fresh && response.lost_focus() && !over;
    if enter || tab || back || picked || left {
        let written = (edit.text != edit.was).then(|| shown.set(r, c, json!(edit.text))).flatten();
        let (last, across) = (lay.rows().saturating_sub(1), lay.columns().saturating_sub(1));
        let to = if enter {
            Some(((r + 1).min(last), c))
        } else if tab {
            Some((r, (c + 1).min(across)))
        } else if back {
            Some((r, c.saturating_sub(1)))
        } else {
            None
        };
        if let Some(to) = to {
            view.go(to, false);
            // What is written may sort the row elsewhere, and others into its place: the keys go to the row that was next.
            if written.is_some() {
                view.follow = shown.ids(to.0).first().map(|id| (*id, to.1));
            }
        }
        asked.set.extend(written);
        if !left {
            cells.request_focus();
        }
        return;
    }
    view.edit = Some(edit);
}

/// What of the choices goes with what is typed: all of them until something is.
fn listed(edit: &Edit) -> Vec<&String> {
    let typed = edit.text.trim().to_lowercase();
    let all = (edit.text == edit.was && !edit.typed) || typed.is_empty();
    edit.choices.iter().filter(|c| all || c.to_lowercase().contains(&typed)).take(LISTED).collect()
}

/// The key that writes a cell and goes on, as `View::late` keeps it: Enter or Tab.
fn writes(e: &Event) -> Option<char> {
    match e {
        Event::Key { key: Key::Enter, pressed: true, modifiers, .. } if modifiers.is_none() => Some('\n'),
        Event::Key { key: Key::Tab, pressed: true, modifiers, .. } if modifiers.is_none() => Some('\t'),
        _ => None,
    }
}

/// Takes what is typed from the event at `from` on into `late`, to be typed in the cells it is for in the frames to come.
fn hold(events: &mut Vec<Event>, from: usize, late: &mut String) {
    let mut at = 0;
    events.retain(|e| {
        at += 1;
        if at <= from {
            return true;
        }
        match (e, writes(e)) {
            (Event::Text(s), _) => late.push_str(s),
            (_, Some(c)) => late.push(c),
            _ => return true,
        }
        false
    });
}

/// The keys that write, while the grid has the keyboard: F2, Enter and typing open the cell, Delete clears the range, Ctrl+D
/// fills it from its first row; and the system's copy and paste.
pub(super) fn keys(ui: &mut Ui, shown: &Shown, reads: &Reads, view: &mut View, asked: &mut Asked) {
    // What was written is sorted in first.
    if view.follow.is_some() {
        return;
    }
    let Some([(r0, r1), (c0, c1)]) = view.range() else {
        view.late.clear();
        return;
    };
    // What is typed, up to the key that writes it; the rest waits for the field, and for the cell after it.
    ui.input_mut(|i| {
        let from = if view.late.is_empty() { i.events.iter().position(|e| matches!(e, Event::Text(_))) } else { Some(0) };
        if let Some(from) = from {
            hold(&mut i.events, from, &mut view.late);
        }
    });
    // Enter after Enter opens the next cell, and what is typed then takes its place.
    let entered = view.late.starts_with('\n');
    if entered {
        view.late.remove(0);
    }
    let end = view.late.find(['\n', '\t']).unwrap_or(view.late.len());
    let typed: String = view.late.drain(..end).collect();
    if typed.is_empty() {
        view.late.clear();
    }
    let (open, clear, fill) = ui.input_mut(|i| {
        let open = entered | i.consume_key(Modifiers::NONE, Key::F2) | i.consume_key(Modifiers::NONE, Key::Enter);
        let clear = i.consume_key(Modifiers::NONE, Key::Delete) | i.consume_key(Modifiers::NONE, Key::Backspace);
        (open, clear, i.consume_key(Modifiers::COMMAND, Key::D))
    });
    let (mut copied, mut pasted, mut picture) = (false, None, None);
    ui.input_mut(|i| {
        i.events.retain(|e| match e {
            Event::Copy | Event::Cut => {
                copied = true;
                false
            }
            Event::Paste(s) => {
                pasted = Some(s.clone());
                false
            }
            Event::PasteImage(image) => {
                picture = Some(std::sync::Arc::clone(image));
                false
            }
            _ => true,
        });
    });
    if copied {
        ui.ctx().copy_text(copy(shown, reads, [(r0, r1), (c0, c1)]));
    }
    if let Some(image) = picture {
        super::photos::paste(shown, view, &image, asked);
    } else if let Some(text) = pasted {
        paste(shown, view, &text, asked);
    } else if !typed.trim().is_empty() {
        begin(shown, reads, view, Some(typed), asked);
    } else if open {
        begin(shown, reads, view, None, asked);
    } else if clear {
        for (r, c) in all([(r0, r1), (c0, c1)]) {
            asked.set.extend(shown.set(r, c, Value::Null));
        }
    } else if fill && r1 > r0 {
        for c in c0..=c1 {
            let first = shown.photo(r0, c).unwrap_or_else(|| json!(shown.text(reads, r0, c)));
            asked.set.extend((r0 + 1..=r1).take(MOST).filter_map(|r| shown.set(r, c, first.clone())));
        }
    }
}

/// The cells of a range, as many as one command takes.
fn all([(r0, r1), (c0, c1)]: [(usize, usize); 2]) -> impl Iterator<Item = (usize, usize)> {
    (r0..=r1).flat_map(move |r| (c0..=c1).map(move |c| (r, c))).take(MOST)
}

/// A range as spreadsheets take it: tabs between cells, a line for each row, quotes round a cell with either in it.
fn copy(shown: &Shown, reads: &Reads, [rows, (c0, c1)]: [(usize, usize); 2]) -> String {
    let quoted = |s: String| if s.contains(['\t', '\n', '"']) { format!("\"{}\"", s.replace('"', "\"\"")) } else { s };
    let line = |r: usize| (c0..=c1).map(|c| quoted(shown.text(reads, r, c))).collect::<Vec<_>>().join("\t");
    (rows.0..=rows.1).map(line).collect::<Vec<_>>().join("\n")
}

/// The cells of a text copied from a spreadsheet.
fn cells_of(text: &str) -> Vec<Vec<String>> {
    let (mut rows, mut row, mut cell) = (Vec::new(), Vec::new(), String::new());
    let mut quoted = false;
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '"' if quoted && chars.peek() == Some(&'"') => {
                chars.next();
                cell.push('"');
            }
            '"' if quoted || cell.is_empty() => quoted = !quoted,
            '\t' if !quoted => row.push(std::mem::take(&mut cell)),
            '\n' if !quoted => {
                row.push(std::mem::take(&mut cell));
                rows.push(std::mem::take(&mut row));
            }
            '\r' if !quoted => {}
            _ => cell.push(ch),
        }
    }
    if !cell.is_empty() || !row.is_empty() {
        row.push(cell);
        rows.push(row);
    }
    rows
}

/// Pastes `text` from the range's first cell on; over a range it goes into a whole number of times, again and again, so one
/// cell copied fills all of it.
fn paste(shown: &Shown, view: &mut View, text: &str, asked: &mut Asked) {
    let Some([(r0, r1), (c0, c1)]) = view.range() else { return };
    let rows = cells_of(text);
    let (tall, wide) = (rows.len(), rows.iter().map(Vec::len).max().unwrap_or(0));
    if tall == 0 || wide == 0 {
        return;
    }
    let (picked_tall, picked_wide) = (r1 - r0 + 1, c1 - c0 + 1);
    let tall_to = if picked_tall.is_multiple_of(tall) { picked_tall } else { tall };
    let wide_to = if picked_wide.is_multiple_of(wide) { picked_wide } else { wide };
    let last = (shown.rows.len().saturating_sub(1), shown.table.columns.len().saturating_sub(1));
    let to = ((r0 + tall_to - 1).min(last.0), (c0 + wide_to - 1).min(last.1));
    let mut left_out = 0;
    for (r, c) in all([(r0, to.0), (c0, to.1)]) {
        let Some(value) = rows.get((r - r0) % tall).and_then(|row| row.get((c - c0) % wide)) else { continue };
        match shown.set(r, c, json!(value)) {
            Some(set) => asked.set.push(set),
            None => left_out += 1,
        }
    }
    if left_out > 0 {
        asked.said = Some(tf("Cells that can't be typed in, left as they were: {}", &[&left_out.to_string()]));
    }
    (view.at, view.to) = (Some((r0, c0)), to);
}

/// The range's small square at its last corner: dragged down, it fills the rows it is dragged over, on in the series the
/// range's own cells are in (`D-01`, `D-02`; 10, 20), else with what they say.
pub(super) fn handle(ui: &mut Ui, cells: &Response, lay: &Lay, shown: &Shown, reads: &Reads, view: &mut View, asked: &mut Asked) {
    if view.edit.is_some() || lay.rows == 0 {
        return;
    }
    let Some([(r0, r1), (c0, c1)]) = view.range() else { return };
    let corner = lay.cell(r1, c1).right_bottom();
    let mark = Rect::from_center_size(corner - vec2(2.0, 2.0), vec2(7.0, 7.0));
    if !lay.seen(c1, true).contains(corner - vec2(3.0, 3.0)) || (c0..=c1).all(|c| shown.can(r1, c).is_err()) {
        return;
    }
    ui.painter().rect_filled(mark, 1.0, pal().accent);
    let grip = ui.interact(mark.expand(2.0), cells.id.with("fill"), Sense::drag());
    grip.widget_info(|| WidgetInfo::labeled(egui::Role::Button, true, t(msg!("Fill Down"))));
    if grip.hovered() || grip.dragged() {
        ui.ctx().set_cursor_icon(CursorIcon::Crosshair);
    }
    let to = ui.input(|i| i.pointer.interact_pos()).map(|p| lay.row_at(p.y).max(r1));
    if grip.dragged()
        && let Some(to) = to
    {
        let over = Rect::from_min_max(lay.cell(r0, c0).min, lay.cell(to, c1).max).intersect(lay.seen(c1.min(c0), true));
        ui.painter().rect_stroke(over, 0.0, egui::Stroke::new(1.5, pal().accent), egui::StrokeKind::Inside);
    }
    if grip.drag_stopped()
        && let Some(to) = to.filter(|to| *to > r1)
    {
        for c in c0..=c1 {
            // A photo goes on as it is, whatever number its name ends in.
            if shown.is_photo(c) {
                let from: Vec<Value> = (r0..=r1).take(MOST).map(|r| shown.photo(r, c).unwrap_or(Value::Null)).collect();
                asked.set.extend((r1 + 1..=to).take(MOST).zip(from.iter().cycle()).filter_map(|(r, v)| shown.set(r, c, v.clone())));
                continue;
            }
            let from: Vec<String> = (r0..=r1).take(MOST).map(|r| shown.text(reads, r, c)).collect();
            let on = cells::series(&from, (to - r1).min(MOST));
            asked.set.extend((r1 + 1..=to).zip(on).filter_map(|(r, v)| shown.set(r, c, json!(v))));
        }
        view.to = (to, c1);
        view.at = Some((r0, c0));
    }
}

/// Every cell in sight of the schedule's rows that says `what`, in any case, with `with` in its place.
pub(super) fn replace(shown: &Shown, reads: &Reads, what: &str, with: &str) -> Vec<Set> {
    let what = what.trim();
    if what.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::new();
    for r in 0..shown.rows.len() {
        for c in 0..shown.table.columns.len() {
            if shown.is_photo(c) {
                continue;
            }
            let was = shown.text(reads, r, c);
            if let Some(now) = replaced(&was, what, with)
                && let Some(set) = shown.set(r, c, json!(now))
            {
                out.push(set);
                if out.len() >= MOST {
                    return out;
                }
            }
        }
    }
    out
}

/// `text` with every `what` in it, in any case, turned into `with`; none where there is none.
fn replaced(text: &str, what: &str, with: &str) -> Option<String> {
    let what: Vec<char> = what.chars().flat_map(char::to_lowercase).collect();
    let chars: Vec<char> = text.chars().collect();
    let same =
        |at: usize| chars.get(at..at + what.len()).is_some_and(|s| s.iter().zip(&what).all(|(a, b)| a.to_lowercase().next() == Some(*b)));
    let (mut out, mut i, mut found) = (String::new(), 0, false);
    while i < chars.len() {
        if !what.is_empty() && same(i) {
            out.push_str(with);
            i += what.len();
            found = true;
        } else {
            out.extend(chars.get(i));
            i += 1;
        }
    }
    found.then_some(out)
}

/// How a cell that can't be typed in reads beside one that can.
pub(super) fn muted(color: Color32) -> Color32 {
    color.gamma_multiply(0.62)
}

impl BimApp {
    /// Writes cells through `schedule_edit`, and says what else changed with them and what was left out.
    pub(super) fn write_cells(&mut self, set: &[Set]) {
        let Some((_, sc)) = self.shown_schedule() else { return };
        self.write_cells_of(&sc.name, set);
    }

    /// [`BimApp::write_cells`] in the schedule `name`.
    pub(super) fn write_cells_of(&mut self, name: &str, set: &[Set]) {
        let list: Vec<Value> = set.iter().map(|s| json!({"ids": s.ids, "field": s.field, "value": s.value})).collect();
        let Some(out) = self.run("schedule_edit", json!({"schedule": name, "set": list})) else { return };
        let mut said = Vec::new();
        for x in out["types"].as_array().into_iter().flatten().filter(|x| x["elements"].as_u64().is_some_and(|n| n > 1)) {
            let (n, name) = (x["elements"].as_u64().unwrap_or(0).to_string(), x["type"].as_str().unwrap_or_default());
            said.push(tf("Changed the type {}: {} elements are of it.", &[name, &n]));
        }
        let refused = out["refused"].as_array().map_or(&[][..], Vec::as_slice);
        if let Some(first) = refused.first() {
            let why = first["reason"].as_str().unwrap_or_default();
            said.push(tf("Cells left as they were: {}. The first: {}", &[&refused.len().to_string(), t(why)]));
        }
        self.status = Status { text: said.join("\n"), error: !refused.is_empty(), folders: Vec::new() };
    }
}

#[cfg(test)]
mod tests {
    use super::{cells_of, replaced};

    #[test]
    fn a_spreadsheets_text_is_read_cell_by_cell() {
        assert_eq!(cells_of("a\tb\r\nc\t\n"), [vec!["a", "b"], vec!["c", ""]]);
        assert_eq!(cells_of("\"one\ntwo\"\t\"say \"\"x\"\"\""), [vec!["one\ntwo", "say \"x\""]]);
        assert_eq!(cells_of("5\""), [vec!["5\""]], "an inch mark is no quote");
        assert!(cells_of("").is_empty());
    }

    #[test]
    fn a_text_is_replaced_in_any_case() {
        assert_eq!(replaced("Door door", "DOOR", "Gate").as_deref(), Some("Gate Gate"));
        assert_eq!(replaced("Wall", "door", "Gate"), None);
        assert_eq!(replaced("aaa", "aa", "b").as_deref(), Some("ba"));
    }
}
