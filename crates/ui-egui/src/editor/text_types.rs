//! An annotation family's own text types in its document, as the project's are in a project: its texts and labels name one,
//! their Type Selector picks it, and Edit Type opens Text Type Properties on it (`notes::TextTypeDialog::family`). What the
//! type says (font, size, bold, italic, underline, width factor, colour, border) is the type's; where a text stands, what it
//! says, its alignment, wrap, Rotation and Visible are each text's own. A family opened takes in the project's text types
//! its texts name, so it letters the same in any project it goes to.

use bimcraft_core::model::Model;
use bimcraft_core::text::{DEFAULT_SIZE, TextType};
use egui::{Align2, Button, FontId, Popup, Rect, Role, Sense, Shape, Stroke, StrokeKind, Ui, WidgetInfo, vec2};

use super::{FamilyEditor, Part};
use crate::BimApp;
use crate::lang::t;
use crate::style::pal;

/// A family's text type's name where it has none and neither has the project the one it names: its size and its font.
fn starter_name(t: &TextType) -> String {
    format!("{}mm {}", number(t.size), t.font)
}

/// A number as a field types it: no trailing zeros.
fn number(x: f64) -> String {
    let s = format!("{x:.3}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

impl FamilyEditor {
    /// Opened, an annotation family takes in as its own the project's text types its texts name that it hasn't, and one with
    /// none at all the project's `default` (or a starter, where the project hasn't it), which new texts are placed in.
    pub(crate) fn adopt_text_types(&mut self, project: &Model, default: &str) {
        if !self.category.is_paper() {
            return;
        }
        for y in self.symbols.iter().filter(|y| y.part.lettered()) {
            if !y.text_type.is_empty()
                && !self.text_types.contains_key(&y.text_type)
                && let Some(t) = project.text_types.get(&y.text_type)
            {
                self.text_types.insert(y.text_type.clone(), t.clone());
            }
        }
        if self.text_types.is_empty() {
            let (name, typed) = match project.text_types.get_key_value(default) {
                Some((n, t)) => (n.clone(), t.clone()),
                None => {
                    let t = TextType { size: DEFAULT_SIZE, ..TextType::default() };
                    (starter_name(&t), t)
                }
            };
            self.text_types.insert(name, typed);
        }
        if !self.text_types.contains_key(&self.text_type) {
            self.text_type = if self.text_types.contains_key(default) {
                default.to_string()
            } else {
                self.text_types.keys().next().cloned().unwrap_or_default()
            };
        }
        self.sized_by_text_types();
    }

    /// Its text type `was` is called `to` now: the texts and labels in it, and the one new texts are placed in, follow.
    pub(crate) fn rename_text_type(&mut self, was: &str, to: &str) {
        for y in self.symbols.iter_mut().filter(|y| y.text_type == was) {
            y.text_type = to.to_string();
        }
        if self.text_type == was {
            self.text_type = to.to_string();
        }
    }

    /// Its symbols `symbols` that are texts put on its text type `name`, which new texts are placed in from now on.
    pub(crate) fn put_on_text_type(&mut self, symbols: &[usize], name: &str) {
        if !self.text_types.contains_key(name) {
            return;
        }
        for &i in symbols {
            if let Some(y) = self.symbols.get_mut(i).filter(|y| y.part.lettered()) {
                y.text_type = name.to_string();
            }
        }
        self.text_type = name.to_string();
        self.sized_by_text_types();
    }

    /// Each text in one of its text types as tall as the type says: the height a build without the family's types, and the
    /// editor's own picking, read.
    pub(crate) fn sized_by_text_types(&mut self) {
        for y in self.symbols.iter_mut().filter(|y| y.part.lettered()) {
            if let Some(typed) = self.text_types.get(&y.text_type) {
                y.radius = number(typed.size);
            }
        }
    }

    /// Whether its symbol `i` is a text lettered in one of its own text types, whose height is the type's.
    pub(crate) fn typed_text(&self, i: usize) -> bool {
        self.symbols.get(i).is_some_and(|y| y.part.lettered() && self.text_types.contains_key(&y.text_type))
    }

    /// A new text or label, symbol `i`, in the text type new texts are placed in, as tall as it says.
    pub(crate) fn in_current_text_type(&mut self, i: usize) {
        if !self.category.is_paper() || !self.text_types.contains_key(&self.text_type) {
            return;
        }
        let name = self.text_type.clone();
        self.put_on_text_type(&[i], &name);
    }
}

/// A text's or a label's Type Selector, as the project's Properties has one: what it is (Text, Label) over its type, a
/// click listing the family's text types; the one picked, if one was.
pub(super) fn type_selector(ui: &mut Ui, icon: crate::icons::Icon, what: &str, current: &str, names: &[String]) -> Option<String> {
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 50.0), Sense::click());
    r.widget_info(|| WidgetInfo::labeled(Role::ComboBox, true, t("Type Selector")));
    let p = ui.painter();
    p.rect(rect, 3.0, pal().surface, Stroke::new(1.0, if r.hovered() { pal().hover } else { pal().border }), StrokeKind::Inside);
    let swatch = Rect::from_min_size(rect.min + vec2(5.0, 5.0), vec2(40.0, 40.0));
    p.rect_filled(swatch, 2.0, pal().bar);
    crate::icons::paint(p, icon, swatch.shrink(8.0), pal().icon);
    let x = swatch.right() + 10.0;
    p.text(egui::pos2(x, rect.top() + 16.0), Align2::LEFT_CENTER, what, FontId::proportional(13.0), pal().text);
    p.text(egui::pos2(x, rect.top() + 34.0), Align2::LEFT_CENTER, current, FontId::proportional(12.5), pal().muted);
    let c = egui::pos2(rect.right() - 14.0, rect.center().y);
    p.add(Shape::convex_polygon(vec![c + vec2(-4.0, -2.0), c + vec2(4.0, -2.0), c + vec2(0.0, 3.0)], pal().icon, Stroke::NONE));
    if r.has_focus() {
        p.rect_stroke(rect, 3.0, crate::style::focus_ring(), StrokeKind::Inside);
    }
    let inside = rect.width() - ui.style().spacing.menu_margin.sum().x;
    let mut picked = None;
    Popup::menu(&r).width(inside).show(|ui| {
        ui.set_max_width(inside);
        for n in names {
            let row = Button::selectable(n == current, (n.as_str(), egui::Atom::grow())).truncate();
            if ui.add_sized(vec2(inside, 22.0), row).on_hover_text(n.as_str()).clicked() {
                picked = Some(n.clone());
            }
        }
    });
    picked
}

impl BimApp {
    /// The head of a selected text's or label's Properties in an annotation family's document: its Type Selector, and Edit
    /// Type, which opens Text Type Properties on the family's own type it is in.
    pub(super) fn text_type_head(&mut self, ui: &mut Ui, ed: &mut FamilyEditor, i: usize) {
        let Some(y) = ed.symbols.get(i) else { return };
        let what = if y.part == Part::Revisions {
            t("Revision Table")
        } else if ed.is_label(i) || y.value.contains('{') {
            t("Label")
        } else {
            t("Text")
        };
        let names: Vec<String> = ed.text_types.keys().cloned().collect();
        let current = if y.text_type.is_empty() { t("Family lettering") } else { &y.text_type };
        if let Some(name) = type_selector(ui, crate::icons::Icon::Text, what, current, &names) {
            ed.put_on_text_type(&[i], &name);
        }
        let mut edit = false;
        ui.horizontal(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                edit = ui.add_enabled(!names.is_empty(), Button::new(t("Edit Type"))).clicked();
            });
        });
        if edit && let Some(doc) = self.active_doc() {
            let shown = ed.symbols.get(i).map(|y| y.text_type.clone()).filter(|n| ed.text_types.contains_key(n));
            let name = shown.or_else(|| names.first().cloned()).unwrap_or_default();
            self.text_type_dialog = Some(crate::notes::TextTypeDialog::family(doc, &ed.text_types, name, vec![i]));
            ed.text_type_open = true;
        }
    }
}

/// The text types a family's texts name, for a test: each symbol's, blank where it has none.
#[cfg(test)]
pub(crate) fn named(ed: &FamilyEditor) -> Vec<String> {
    ed.symbols.iter().filter(|y| y.part == Part::Text).map(|y| y.text_type.clone()).collect()
}

/// Its own text types, for a test.
#[cfg(test)]
pub(crate) fn own(ed: &FamilyEditor) -> &std::collections::BTreeMap<String, TextType> {
    &ed.text_types
}
