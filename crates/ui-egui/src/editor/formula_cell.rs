//! Family Types' formula cell: a line of text with, under it while a word is being typed, what the word may go on with
//! (`bimcraft_core::family::suggest`: the family's other parameters, then the functions). Up and Down step through the list, Tab
//! or Enter takes the line lit, a click the one clicked, and Escape closes the list alone, the dialog staying open. With no
//! list open every key does what it does in any other cell, and so do Tab and Enter while no line is lit: a word that is a name
//! already lights none until an arrow steps to one.
use super::*;
use bimcraft_core::family::suggest::{Known, Suggestions, suggest};
use egui::text::{CCursor, CCursorRange};
use egui::text_edit::TextEditState;
use egui::{Area, EventFilter, Id as UiId, Key, Modifiers, Order, Pos2, ScrollArea};

/// How many lines the list shows before it scrolls.
const LINES: f32 = 8.0;

/// What the list keeps while a cell is typed in; none of it is the draft's.
#[derive(Default)]
pub(super) struct List {
    /// The cell and the text the line stepped to is for: once either is another, none is.
    of: Option<(UiId, String)>,
    /// The line Up or Down stepped to.
    stepped: Option<usize>,
    /// Closed, by Escape or by a line taken, until something else is typed.
    shut: bool,
}

/// The cell itself, named `label`: `text` is parameter `own`'s formula, `known` the parameters it may name.
#[allow(clippy::too_many_arguments)]
pub(super) fn formula_cell(ui: &mut Ui, list: &mut List, id: UiId, label: &str, text: &mut String, own: &str, known: &[Known], width: f32) {
    // What the keys act on is the list as last drawn, so they are taken before the text sees them.
    let open = if ui.memory(|m| m.has_focus(id)) { list.offered(ui, id, text, own, known) } else { None };
    if let Some(found) = &open {
        let last = found.list.len() - 1;
        let pressed = |k: Key| ui.input_mut(|i| i.consume_key(Modifiers::NONE, k));
        if pressed(Key::ArrowDown) {
            list.stepped = Some(list.lit(found).map_or(0, |i| if i >= last { 0 } else { i + 1 }));
        }
        if pressed(Key::ArrowUp) {
            list.stepped = Some(list.lit(found).map_or(last, |i| if i == 0 { last } else { i - 1 }));
        }
        if pressed(Key::Escape) {
            list.shut = true;
        } else if let Some(lit) = list.lit(found)
            && pressed(Key::Tab) | pressed(Key::Enter)
        {
            list.take(ui, id, text, found, lit);
        }
    }
    // While the list is open the arrows and Escape are its own, and Tab while a line is lit: the focus doesn't leave the cell for them.
    let keys = |list: &List, open: Option<&Suggestions>| EventFilter {
        tab: open.is_some_and(|found| list.lit(found).is_some()),
        escape: open.is_some(),
        horizontal_arrows: true,
        vertical_arrows: true,
    };
    let filter = keys(list, open.as_ref());
    let size = [width, ui.spacing().interact_size.y];
    let r = ui.add_sized(size, TextEdit::singleline(text).id(id).align(egui::Align2::LEFT_CENTER).event_filter(filter));
    r.widget_info(|| WidgetInfo::labeled(Role::TextInput, true, label));
    // A click on the list takes the focus from the cell as the button goes up: that click is still the list's.
    if !r.has_focus() && !(r.lost_focus() && ui.input(|i| i.pointer.any_click())) {
        return;
    }
    let open = list.offered(ui, id, text, own, known);
    // The next key finds the list as it is drawn now, not as it was before this one's letter.
    let filter = keys(list, open.as_ref());
    ui.memory_mut(|m| m.set_focus_lock_filter(id, filter));
    if let Some(found) = open
        && let Some(i) = lines(ui, id, r.rect.left_bottom(), width, &found, list.lit(&found))
    {
        list.take(ui, id, text, &found, i);
        ui.memory_mut(|m| m.request_focus(id));
    }
}

impl List {
    /// The line lit: the one stepped to, else the first, but none where the word is a name already.
    fn lit(&self, found: &Suggestions) -> Option<usize> {
        self.stepped.map(|i| i.min(found.list.len().saturating_sub(1))).or((!found.whole).then_some(0))
    }

    /// What `text` may go on with where the caret is; none while the list is closed.
    fn offered(&mut self, ui: &Ui, id: UiId, text: &str, own: &str, known: &[Known]) -> Option<Suggestions> {
        if !self.of.as_ref().is_some_and(|(cell, was)| *cell == id && was == text) {
            // A cell come to is not typed in yet: its list waits for the first letter.
            let typed = self.of.as_ref().is_some_and(|(cell, _)| *cell == id);
            *self = List { of: Some((id, text.to_string())), stepped: None, shut: !typed };
        }
        if self.shut {
            return None;
        }
        let caret = TextEditState::load(ui.ctx(), id)?.cursor.char_range()?;
        // Part of the text selected is about to be replaced, not gone on with.
        caret.is_empty().then(|| suggest(text, caret.primary.index.into(), own, known)).flatten()
    }

    /// Line `i` put in the word's place, the caret after it (between a function's parentheses), and the list closed.
    fn take(&mut self, ui: &Ui, id: UiId, text: &mut String, found: &Suggestions, i: usize) {
        let Some((new, caret)) = found.take(text, i) else { return };
        *text = new;
        *self = List { of: Some((id, text.clone())), stepped: None, shut: true };
        if let Some(mut state) = TextEditState::load(ui.ctx(), id) {
            state.cursor.set_char_range(Some(CCursorRange::one(CCursor::new(caret))));
            state.store(ui.ctx(), id);
        }
    }
}

/// The list under the cell at `at`, over the dialog, line `lit` lit, if one is. The line clicked, if one was.
fn lines(ui: &Ui, id: UiId, at: Pos2, width: f32, found: &Suggestions, lit: Option<usize>) -> Option<usize> {
    let mut taken = None;
    let area = Area::new(id.with("list")).order(Order::Tooltip).fixed_pos(at + vec2(0.0, 2.0)).constrain(true);
    area.show(ui.ctx(), |ui| {
        egui::Frame::popup(ui.style()).show(ui, |ui| {
            ui.set_width(width);
            ui.spacing_mut().item_spacing.y = 1.0;
            let line = ui.spacing().interact_size.y + 1.0;
            ScrollArea::vertical().max_height(line * LINES).show(ui, |ui| {
                for (i, s) in found.list.iter().enumerate() {
                    // A function as it is written, with what goes between its parentheses.
                    let said = s.takes.map_or_else(|| s.name.clone(), |takes| format!("{}({takes})", s.name));
                    let r = ui.add_sized([ui.available_width(), line - 1.0], egui::Button::selectable(lit == Some(i), said).truncate());
                    if lit == Some(i) {
                        r.scroll_to_me(None);
                    }
                    if r.clicked() {
                        taken = Some(i);
                    }
                }
            });
        });
    });
    taken
}
