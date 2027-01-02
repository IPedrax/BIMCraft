//! A title block's labels typed over on their sheet: a first click picks the title block, and a click on one of its labels then
//! opens a field over it, for each parameter it reads. What is typed goes through `title_block {sheet, values}`, which writes it
//! where it is kept: the project's information, the sheet, the title block or a type. With the title block picked, the labels
//! that can be typed over are framed, those that say nothing yet too, and the one under the pointer is lit.

use std::sync::Arc;

use bimcraft_core::family::title_block::labels::{self, Lettered, Of};
use bimcraft_core::geom::P2;
use bimcraft_core::ids::Guid;
use bimcraft_core::model::{Id, Model};
use bimcraft_core::render::View;
use bimcraft_i18n::msg;
use egui::{Color32, Event, FontId, Id as UiId, Key, KeyboardShortcut, Modifiers, Order, Painter, Pos2, Rect, Shape, Stroke, Ui, vec2};
use serde_json::{Map, Value, json};

use crate::lang::{t, tf};
use crate::style::pal;
use crate::{BimApp, Status, Tool};

/// The space between a field's lettering and the outside of its card, so it is typed where the label stands.
const MARGIN: egui::Vec2 = vec2(11.0, 9.0);
/// A field is at least this wide, px, and at most this much of the view.
const NARROWEST: f32 = 160.0;
const WIDEST: f32 = 0.6;
/// How far a label's frame stands off its lettering, px, and how far off it a click still is on it.
const CLEAR: f32 = 3.0;

/// The labels of the title block picked, and the one being typed over.
#[derive(Default)]
pub(crate) struct Labels {
    /// The sheet's, worked out once a change.
    read: Option<(Arc<Model>, Id, Arc<Vec<Lettered>>)>,
    edit: Option<Edit>,
}

/// A label being typed over.
struct Edit {
    /// By its GUID: the field may be closed after another project came to the front.
    sheet: Guid,
    corners: [P2; 4],
    /// How tall its lettering is, mm.
    size: f64,
    fields: Vec<Field>,
    /// The field the keyboard is in, once it has been given it.
    at: Option<usize>,
    /// Whether it has had it: egui lays a new card out once unseen, and what is unseen holds no keyboard.
    begun: bool,
    /// Why what was typed wasn't taken.
    refused: Option<String>,
}

/// A parameter the label reads, as it is typed.
struct Field {
    name: String,
    of: Of,
    lines: bool,
    was: String,
    text: String,
}

/// What else says a value.
fn reach(of: Of) -> &'static str {
    match of {
        Of::Project => t(msg!("On every sheet of the project")),
        Of::Sheet => t(msg!("On this sheet only")),
        Of::SheetType => t(msg!("On every sheet of this type")),
        Of::TitleBlock => t(msg!("On this title block only")),
        Of::TitleBlockType => t(msg!("On every sheet with this title block")),
    }
}

impl Labels {
    pub(crate) fn typing(&self) -> bool {
        self.edit.is_some()
    }

    /// The field closed, and what it holds let go.
    pub(crate) fn cancel(&mut self) {
        self.edit = None;
    }
}

impl BimApp {
    /// The title block of sheet `sheet`, when it alone is picked: a click on its labels types over them.
    pub(crate) fn labelled(&self, model: &Model, sheet: Id) -> Option<Id> {
        let [one] = *self.selection.as_slice() else { return None };
        model.title_block_on(sheet).map(|(id, _)| id).filter(|id| *id == one && self.tool == Tool::Modify && !self.passive)
    }

    /// What the labels of the title block on `sheet` read, worked out once a change.
    fn labels_on(&mut self, model: &Arc<Model>, sheet: Id) -> Arc<Vec<Lettered>> {
        if let Some((_, _, all)) = self.paper.labels.read.as_ref().filter(|(m, of, _)| Arc::ptr_eq(m, model) && *of == sheet) {
            return Arc::clone(all);
        }
        let all = Arc::new(labels::on(model, sheet).unwrap_or_default());
        self.paper.labels.read = Some((Arc::clone(model), sheet, Arc::clone(&all)));
        all
    }

    /// Frames the labels of the title block picked that can be typed over, and lights the one at paper point `under`.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn label_frames(
        &mut self,
        ui: &Ui,
        p: &Painter,
        model: &Arc<Model>,
        sheet: Id,
        view: &View,
        rect: Rect,
        under: Option<P2>,
        accent: Color32,
    ) {
        if self.paper.labels.typing() || self.labelled(model, sheet).is_none() {
            return;
        }
        let all = self.labels_on(model, sheet);
        let lit = under.and_then(|q| labels::at(&all, q, near(view)));
        for l in all.iter().filter(|l| l.reads.iter().any(|r| r.of.is_ok())) {
            let on = lit.is_some_and(|x| std::ptr::eq(x, l));
            let line = if on { Stroke::new(1.5, accent) } else { Stroke::new(1.0, accent.gamma_multiply(0.4)) };
            p.add(Shape::closed_line(clear_of(l.corners.map(|q| on_screen(view, rect, q))), line));
            if on {
                ui.ctx().set_cursor_icon(egui::CursorIcon::Text);
            }
        }
    }

    /// A click at paper point `at` with the title block of `sheet` picked: a field over the label there, or why it can't be typed
    /// over. Whether there was a label.
    pub(crate) fn open_label(&mut self, model: &Arc<Model>, sheet: Id, view: &View, at: P2) -> bool {
        if self.labelled(model, sheet).is_none() {
            return false;
        }
        let all = self.labels_on(model, sheet);
        let (Some(l), Some(guid)) = (labels::at(&all, at, near(view)), model.elements.guid(sheet)) else { return false };
        let fields: Vec<Field> = (l.reads.iter())
            .filter_map(|r| {
                let of = r.of.ok()?;
                Some(Field { name: r.name.clone(), of, lines: r.lines, was: r.text.clone(), text: r.text.clone() })
            })
            .collect();
        if fields.is_empty() {
            let why: Vec<String> = l.reads.iter().filter_map(|r| Some(format!("{}: {}", t(&r.name), t(r.of.err()?)))).collect();
            self.status = Status { text: why.join("\n"), error: false, folders: Vec::new() };
            return true;
        }
        self.paper.labels.edit =
            Some(Edit { sheet: guid, corners: l.corners, size: l.size, fields, at: None, begun: false, refused: None });
        true
    }

    /// The field closed and what was typed in it written, as a click elsewhere does. What is refused is said in the status bar.
    pub(crate) fn finish_label(&mut self) {
        if let Some(edit) = self.paper.labels.edit.take() {
            self.write_label(&edit);
        }
    }

    /// Writes what was typed over a label, one step to undo; whether it was taken. What wasn't changed isn't written.
    fn write_label(&mut self, edit: &Edit) -> bool {
        let values: Map<String, Value> = edit.fields.iter().filter(|f| f.text != f.was).map(|f| (f.name.clone(), json!(f.text))).collect();
        let Some(sheet) = self.session.model.elements.id(edit.sheet).filter(|_| !values.is_empty()) else { return true };
        self.run("title_block", json!({"sheet": sheet, "values": values})).is_some()
    }

    /// The field over the label of `sheet` being typed over. Enter writes, Shift+Enter starts a line where the value may have
    /// several, Tab goes to the label's next parameter, and a click elsewhere writes too. Escape, which leaves the label as it
    /// was, is [`BimApp::keys`]'s.
    pub(crate) fn label_field(&mut self, ui: &Ui, sheet: Id, view: &View, rect: Rect) {
        if self.passive || self.paper.labels.edit.as_ref().is_none_or(|e| self.session.model.elements.id(e.sheet) != Some(sheet)) {
            return;
        }
        let Some(mut edit) = self.paper.labels.edit.take() else { return };
        // Before the fields see them.
        let lines = edit.at.and_then(|at| edit.fields.get(at)).is_some_and(|f| f.lines);
        let (enter, back, next) = ui.input_mut(|i| {
            let held = i.events.len();
            i.events.retain(|e| {
                !matches!(e, Event::Key { key: Key::Enter, pressed: true, modifiers, .. } if !(lines && modifiers.shift) && !modifiers.command)
            });
            let enter = i.events.len() < held;
            (enter, i.consume_key(Modifiers::SHIFT, Key::Tab), i.consume_key(Modifiers::NONE, Key::Tab))
        });
        let id = UiId::unique("title-block-label");
        let many = edit.fields.len();
        if edit.at.is_none() {
            // Ctrl+Z here goes back in what is typed over this label, never to another's.
            for i in 0..many {
                egui::text_edit::TextEditState::default().store(ui.ctx(), id.with(i));
            }
        }
        let go = match (edit.at, back, next) {
            (None, ..) => Some(0),
            (Some(at), true, _) => Some((at + many - 1) % many),
            (Some(at), _, true) => Some((at + 1) % many),
            _ => None,
        };
        if let Some(to) = go {
            // The keyboard is its from this frame on, all of it picked, so typing replaces it.
            take_keys(ui, id.with(to), edit.fields.get(to).map_or(0, |f| f.text.chars().count()));
            edit.at = Some(to);
        }
        let over = Rect::from_points(&edit.corners.map(|q| on_screen(view, rect, q)));
        // As tall as the label on screen, where that can be read.
        let font = FontId::proportional(((edit.size * view.scale) as f32).clamp(13.0, 40.0));
        let widest = (rect.width() * WIDEST).max(NARROWEST);
        let wide = (edit.fields.iter())
            .map(|f| ui.painter().layout_no_wrap(f.text.clone(), font.clone(), Color32::WHITE).size().x + 2.0 * font.size)
            .fold(over.width().max(NARROWEST), f32::max)
            .min(widest);
        let area = egui::Area::new(id).order(Order::Foreground).fixed_pos(over.min - MARGIN).constrain_to(rect);
        let shown = area.show(ui.ctx(), |ui| {
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                ui.set_width(wide);
                for (i, f) in edit.fields.iter_mut().enumerate() {
                    let name = t(&f.name).to_string();
                    let field = if f.lines {
                        egui::TextEdit::multiline(&mut f.text)
                            .desired_rows(1)
                            .return_key(KeyboardShortcut::new(Modifiers::SHIFT, Key::Enter))
                    } else {
                        egui::TextEdit::singleline(&mut f.text)
                    };
                    let r = ui.add(field.id(id.with(i)).font(font.clone()).lock_focus(true).desired_width(f32::INFINITY));
                    r.widget_info(|| egui::WidgetInfo {
                        label: Some(tf(msg!("Label: {}"), &[&name])),
                        ..egui::WidgetInfo::text_edit(true, "", &f.text, "")
                    });
                    if r.has_focus() {
                        edit.at = Some(i);
                    }
                    ui.label(egui::RichText::new(format!("{name} · {}", reach(f.of))).small().color(pal().muted));
                }
                if let Some(why) = &edit.refused {
                    ui.colored_label(pal().error, why);
                }
            });
        });
        let typed = (0..many).any(|i| ui.memory(|m| m.has_focus(id.with(i))));
        edit.begun |= typed;
        if enter {
            if self.write_label(&edit) {
                return;
            }
            // Said under the field, which stays open to put it right.
            edit.refused = Some(std::mem::take(&mut self.status).text);
        } else if edit.begun && !typed && !shown.response.contains_pointer() {
            self.write_label(&edit);
            return;
        }
        if !edit.begun {
            take_keys(ui, id.with(0), edit.fields.first().map_or(0, |f| f.text.chars().count()));
        } else if !typed {
            // A press on the card itself, or the Enter that was refused, leaves the keyboard where it was.
            ui.memory_mut(|m| m.request_focus(id.with(edit.at.unwrap_or(0))));
        }
        self.paper.labels.edit = Some(edit);
    }
}

/// How far from a label's box a click still is on it, paper mm.
fn near(view: &View) -> f64 {
    f64::from(CLEAR) / view.scale.max(f64::EPSILON)
}

fn on_screen(view: &View, rect: Rect, p: P2) -> Pos2 {
    let (x, y) = view.px(p);
    rect.min + vec2(x, y)
}

/// The box of corners `c`, as a label's go round, out by [`CLEAR`] on every side.
fn clear_of([a, b, c, d]: [Pos2; 4]) -> Vec<Pos2> {
    let (x, y) = ((b - a).normalized() * CLEAR, (d - a).normalized() * CLEAR);
    vec![a - x - y, b + x - y, c + x + y, d - x + y]
}

/// Gives field `id` the keyboard, its `count` characters picked.
fn take_keys(ui: &Ui, id: UiId, count: usize) {
    use egui::text::{CCursor, CCursorRange};
    let mut state = egui::text_edit::TextEditState::load(ui.ctx(), id).unwrap_or_default();
    state.cursor.set_char_range(Some(CCursorRange::two(CCursor::new(0), CCursor::new(count))));
    state.store(ui.ctx(), id);
    ui.memory_mut(|m| m.request_focus(id));
}
