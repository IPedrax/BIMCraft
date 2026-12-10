//! A family's text written where it is, as a project's note is (`notes.rs`): the Text tool's click, or a double click on a
//! text, opens it on the canvas with a caret, its whole text selected. Typing writes, Shift+Enter breaks the line, Enter, Esc
//! or a click outside it finishes; the draft follows each key, so the view letters it in its text type as it is typed, and
//! the whole of the writing is one step of the document's Undo. A text finished empty goes: a new one is taken away, one
//! written over gets back what it said. Only a text in one of the family's text types is written so (its caret stands on its
//! letters); a label is a parameter's, and keeps Properties.

use bimcraft_core::geom::P2;
use bimcraft_core::model::Model;
use bimcraft_core::render::{self, NoteFrame, View};
use bimcraft_core::text::Layout;
use egui::{Context, Event, Key, Painter, PointerButton, Pos2, Rect, Response, Shape, Stroke, Ui, vec2};

use super::{FamilyEditor, Part};
use crate::notes::NoteEdit;
use crate::style::canvas_pal;
use bimcraft_i18n::msg;

/// A text of the family's being written on the canvas.
#[derive(Clone, Debug)]
pub(crate) struct Writing {
    /// Its place among the family's symbols.
    pub(crate) symbol: usize,
    pub(crate) edit: NoteEdit,
    /// What it said before, which a text written over and left empty gets back.
    was: String,
    /// Placed by the Text tool's click just now: left empty, it goes.
    new: bool,
}

impl FamilyEditor {
    /// Whether its symbol `i` is written on the canvas: a text in one of its text types, which is no label.
    pub(crate) fn writable(&self, i: usize) -> bool {
        self.typed_text(i) && self.symbols.get(i).is_some_and(|y| y.part == Part::Text && y.parts.is_empty() && !y.value.contains('{'))
    }

    /// Its text `i` opened for writing where it is, its whole text selected; `new` when the Text tool has just placed it.
    pub(crate) fn start_writing(&mut self, i: usize, new: bool) {
        self.finish_writing();
        if !self.writable(i) {
            return;
        }
        let was = self.symbols.get(i).map(|y| y.value.clone()).unwrap_or_default();
        self.select_symbol(i);
        self.writing = Some(Writing { symbol: i, edit: NoteEdit::plain(&was), was, new });
    }

    /// The text being written finished: kept as it says, or, left empty, taken away when it is new, else given back what it
    /// said.
    pub(crate) fn finish_writing(&mut self) {
        let Some(w) = self.writing.take() else { return };
        let text = w.edit.text();
        if !text.trim().is_empty() {
            if let Some(y) = self.symbols.get_mut(w.symbol) {
                y.value = text;
            }
        } else if w.new {
            self.remove_symbol(w.symbol);
        } else if let Some(y) = self.symbols.get_mut(w.symbol) {
            y.value = w.was;
        }
    }

    /// The draft says what is typed so far.
    fn written(&mut self) {
        if let Some(w) = &self.writing
            && let Some(y) = self.symbols.get_mut(w.symbol)
        {
            y.value = w.edit.text();
        }
    }

    /// How the text being written is laid out in its type, and where (`render::annotation_label_layout`), `m` the view's
    /// model; none while what is typed isn't a text the family can draw.
    fn writing_layout(&self, m: &Model) -> Option<(Layout, NoteFrame)> {
        let i = self.writing.as_ref()?.symbol;
        let f = self.family().ok()?;
        let marks = bimcraft_core::family::annotation::marks_indexed(&f, &self.values()).ok()?;
        let (_, mark) = marks.into_iter().find(|(j, _)| *j == i)?;
        render::annotation_label_layout(m, &f, &mark)
    }

    /// The keys while a text is being written: typing, the caret, the selection, the clipboard, and finishing. They are
    /// the writing's alone, so no shortcut starts a tool.
    pub(crate) fn write_keys(&mut self, ctx: &Context, m: &Model) {
        if self.writing.is_none() {
            return;
        }
        let layout = self.writing_layout(m).map(|(l, _)| l);
        let events = ctx.input_mut(|i| {
            let (mine, rest): (Vec<Event>, Vec<Event>) = std::mem::take(&mut i.events)
                .into_iter()
                .partition(|ev| matches!(ev, Event::Text(_) | Event::Key { .. } | Event::Copy | Event::Cut | Event::Paste(_)));
            i.events = rest;
            mine
        });
        let mut finish = false;
        let Some(e) = self.writing.as_mut().map(|w| &mut w.edit) else { return };
        for ev in events {
            match ev {
                Event::Text(s) | Event::Paste(s) => e.insert(&s),
                Event::Copy => ctx.copy_text(e.selected()),
                Event::Cut => {
                    ctx.copy_text(e.selected());
                    e.erase(false);
                }
                Event::Key { key, pressed: true, modifiers, .. } => {
                    let (shift, command) = (modifiers.shift, modifiers.command);
                    match (key, layout.as_ref()) {
                        (Key::Enter, _) if shift => e.insert("\n"),
                        (Key::Enter | Key::Escape, _) => finish = true,
                        (Key::Backspace, _) => e.erase(false),
                        (Key::Delete, _) => e.erase(true),
                        (Key::ArrowLeft, _) => e.step(false, shift),
                        (Key::ArrowRight, _) => e.step(true, shift),
                        (Key::ArrowUp, Some(l)) => e.line_step(l, false, shift),
                        (Key::ArrowDown, Some(l)) => e.line_step(l, true, shift),
                        (Key::Home, Some(l)) => e.line_end(l, false, shift),
                        (Key::End, Some(l)) => e.line_end(l, true, shift),
                        (Key::A, _) if command => e.select_all(),
                        _ => {}
                    }
                }
                _ => {}
            }
        }
        self.written();
        if finish {
            self.finish_writing();
        }
    }

    /// The text being written over the view `view` shown in `pane`, `m` its model: a dashed frame round it, its selection and
    /// its caret, and what the pointer does to them. A press in it puts the caret (Shift: takes the selection to it), a drag
    /// selects, a double click takes a word; a press outside it finishes it.
    pub(crate) fn write_on_canvas(&mut self, ui: &Ui, response: &Response, painter: &Painter, view: View, pane: Rect, m: &Model) {
        let Some((layout, frame)) = self.writing_layout(m) else {
            // What is typed isn't drawn (a `{` begun): the keys still write, and a press outside finishes it.
            if response.clicked() {
                self.finish_writing();
            }
            return;
        };
        let screen = |q: (f64, f64)| -> Pos2 {
            let (x, y) = frame.px(q);
            let (sx, sy) = view.px(P2(f64::from(x), -f64::from(y)));
            pane.min + vec2(sx, sy)
        };
        let accent = canvas_pal().accent;
        let [l, top, r, b] = layout.frame(0.5 * layout.size);
        let corners: Vec<Pos2> = [(l, top), (r, top), (r, b), (l, b), (l, top)].into_iter().map(screen).collect();
        painter.extend(Shape::dashed_line(&corners, Stroke::new(1.0, accent), 4.0, 3.0));
        let Some(e) = self.writing.as_mut().map(|w| &mut w.edit) else { return };
        let (a, z) = e.range();
        for [x0, y0, x1, y1] in layout.boxes(a, z) {
            let quad = vec![screen((x0, y0)), screen((x1, y0)), screen((x1, y1)), screen((x0, y1))];
            painter.add(Shape::convex_polygon(quad, accent.gamma_multiply(0.3), Stroke::NONE));
        }
        let (x, y0, y1) = layout.caret(e.caret);
        painter.line_segment([screen((x, y0)), screen((x, y1))], Stroke::new(1.5, accent));
        let inside = |q: (f64, f64)| q.0 >= l && q.0 <= r && q.1 >= top && q.1 <= b;
        let (pressed, down, double, shift, pos) = ui.input(|i| {
            (
                i.pointer.primary_pressed(),
                i.pointer.primary_down(),
                i.pointer.button_double_clicked(PointerButton::Primary),
                i.modifiers.shift,
                i.pointer.interact_pos(),
            )
        });
        // The pointer in the layout's millimetres: the view's point, its y turned over into the frame's.
        let local = pos.map(|p| {
            let q = view.mm((p.x - pane.min.x, p.y - pane.min.y));
            frame.mm((q.0 as f32, -q.1 as f32))
        });
        match local {
            Some(q) if pressed && response.hovered() && inside(q) => {
                e.put(layout.index_at(q), shift);
                e.drag = true;
            }
            Some(_) if pressed && response.hovered() => {
                self.finish_writing();
                return;
            }
            Some(q) if e.drag && down => e.put(layout.index_at(q), true),
            _ => e.drag = false,
        }
        if double && local.is_some_and(inside) {
            e.select_word(e.caret);
        }
    }

    /// What the status bar says while a text is being written.
    pub(crate) fn writing_prompt() -> &'static str {
        msg!("Type the text: Shift+Enter breaks the line, Enter or a click outside it finishes.")
    }
}
