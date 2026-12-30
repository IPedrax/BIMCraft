//! Type Properties, one look for every kind of type, after Revit's: the family and the type at the top, Duplicate and Rename
//! beside them; the type's parameters in a table of two columns, Parameter and Value, under bars naming their groups (each
//! folds); and OK, Cancel and Apply at the foot. The dialogs (`properties.rs` for the project's own types and a family's,
//! `notes.rs` for text types, `fillpatterns.rs` for filled region types) keep their own state and commands, and draw with these.

use bimcraft_core::model::Model;
use bimcraft_core::priority;
use bimcraft_i18n::msg;
use egui::text::{CCursor, CCursorRange};
use egui::{
    Align, Button, DragValue, Frame, Id as UiId, Key, Label, Layout, Margin, Rect, RichText, Role, ScrollArea, Sense, Stroke, TextEdit, Ui,
    UiBuilder, WidgetInfo, pos2, vec2,
};

use crate::lang::t;
use crate::properties::combo;
use crate::style::{dialog_room, dialog_row, pal, semibold};

/// Every Type Properties dialog's width, so that each looks the same, and a layered type's layers fit.
pub(crate) const WIDTH: f32 = 580.0;
/// The column of a table of layers that says how strong each one's material is, and so how much wider its dialog is with it.
pub(crate) const PRIORITY: f32 = 64.0;
/// The room a table of layers gives the drawing of them beside it, and so how much wider a layered type's dialog is.
pub(crate) const SECTION: f32 = 126.0;

/// The least height of a row of the table: a value taller than it makes its row taller.
const ROW: f32 = 31.0;

/// A row's height in a short window, where the table gets the room the dialog's own rows would use.
const ROW_SHORT: f32 = 26.0;

/// How tall the table's body is, where the window has room, as Revit's is: every Type Properties dialog is one size, whatever
/// its type's parameters, and the size is known from the first frame (a body that fitted its rows would grow over a few, and a
/// click meant for one row land on another).
const BODY: f32 = 430.0;

/// The least room a row's name has beside a picture.
const NAME: f32 = 96.0;

/// The labels' column, a share of the table's width.
const SPLIT: f32 = 0.41;

/// Width of a translated label in the dialog's current font.
pub(crate) fn text_width(ui: &Ui, text: &str) -> f32 {
    ui.painter().layout_no_wrap(text.to_owned(), egui::TextStyle::Body.resolve(ui.style()), pal().text).size().x.ceil()
}

/// A left-aligned label occupying its whole column, including when its text is short.
pub(crate) fn column_label(ui: &mut Ui, width: f32, text: impl Into<egui::WidgetText>) -> egui::Response {
    ui.allocate_ui(vec2(width, ui.spacing().interact_size.y), |ui| {
        ui.set_width(width);
        ui.add(Label::new(text).truncate())
    })
    .inner
}

/// How strong material `name` is where elements overlap, to read: the Materials window sets it. `none`, what one of no material is.
pub(crate) fn priority_label(ui: &mut Ui, m: &Model, name: &str, none: u16) -> egui::Response {
    let (number, says) = match m.materials.get(name) {
        Some(x) if x.priority.is_some() => (priority::of(m, name), t("Set in the Materials window")),
        Some(_) => (priority::of(m, name), t("Not set: it counts as 500.")),
        None => (none, t("What one of no material counts as")),
    };
    ui.label(RichText::new(number.to_string()).color(pal().muted)).on_hover_text(says)
}

/// A picker and its square edit button. The picker returns whether the selected item can be edited.
pub(crate) fn picker_with_edit(ui: &mut Ui, edit: &str, picker: impl FnOnce(&mut Ui) -> bool) -> bool {
    let side = ui.spacing().interact_size.y;
    let width = (ui.available_width() - side - ui.spacing().item_spacing.x).max(0.0);
    let enabled = ui.allocate_ui(vec2(width, side), picker).inner;
    // The usual horizontal padding would make an ellipsis wider than the square reserved above.
    ui.spacing_mut().button_padding.x = 4.0;
    let r = ui.add_enabled(enabled, Button::new("…").min_size(vec2(side, side)));
    r.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, edit));
    r.on_hover_text(edit).clicked()
}

/// A picker and a worded button beside it, which says `edit` with an ellipsis and is called by `edit`: a square of three dots
/// was too easily missed. The picker returns whether the selected item can be edited.
pub(crate) fn picker_with_button(ui: &mut Ui, edit: &str, picker: impl FnOnce(&mut Ui) -> bool) -> bool {
    let side = ui.spacing().interact_size.y;
    let text = format!("{edit}…");
    let button = text_width(ui, &text) + 2.0 * ui.spacing().button_padding.x + 4.0;
    let width = (ui.available_width() - button - ui.spacing().item_spacing.x).max(0.0);
    let enabled = ui.allocate_ui(vec2(width, side), picker).inner;
    let r = ui.add_enabled(enabled, Button::new(text).min_size(vec2(button, side)));
    r.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, edit));
    r.clicked()
}

/// A new name being typed, under the type: for a copy of it, or for it.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) enum Naming {
    #[default]
    None,
    Duplicate(String),
    Rename(String),
}

/// What the head of the dialog asks.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Head {
    /// Show this type instead.
    Switch(String),
    /// Copy the type shown under this name, and show the copy.
    Duplicate(String),
    /// Rename the type shown to this.
    Rename(String),
}

/// Family and Type, with Duplicate and Rename beside the type; `naming`, the name typed for either, in a row under it. `family`
/// is shown, not picked: a type's family is what Edit Type opened it for. `rename` is false where the type can't be renamed.
#[allow(clippy::too_many_arguments)]
pub(crate) fn head(
    ui: &mut Ui,
    salt: &str,
    family: &str,
    names: &[String],
    current: &str,
    naming: &mut Naming,
    rename: bool,
    duplicate: bool,
) -> Option<Head> {
    let mut asked = None;
    let focus = UiId::unique((salt, "naming-focus"));
    // Keep both actions beside the type they affect. Only a name being edited needs a third row.
    let height = ui.spacing().interact_size.y;
    let gap = 8.0;
    let width = ui.available_width();
    let widest = |labels: &[&str]| labels.iter().map(|s| text_width(ui, s)).fold(0.0, f32::max);
    let label_width = widest(&[t("Family:"), t("Type:"), t("Name:")]).max(64.0).min(width * 0.2);
    let action_width = widest(&[t("Duplicate…"), t("Rename…"), t("Create"), t("Rename")]) + 2.0 * ui.spacing().button_padding.x;
    let side = action_width.max(100.0).min(width * 0.25);
    let actions = if duplicate { 2.0 } else { 1.0 };
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing = vec2(gap, 6.0);
        ui.horizontal(|ui| {
            column_label(ui, label_width, t("Family:"));
            let frame = Frame::new()
                .fill(pal().panel)
                .stroke(Stroke::new(1.0, pal().border))
                .corner_radius(ui.visuals().widgets.inactive.corner_radius)
                .inner_margin(Margin::symmetric(10, 0));
            let size = vec2(ui.available_width(), height) - frame.total_margin().sum();
            frame.show(ui, |ui| {
                ui.spacing_mut().interact_size.y = size.y;
                column_label(ui, size.x.max(0.0), family);
            });
        });
        ui.horizontal(|ui| {
            let l = column_label(ui, label_width, t("Type:"));
            let field = (ui.available_width() - actions * (side + gap)).max(48.0);
            ui.allocate_ui(vec2(field, height), |ui| {
                let c = egui::ComboBox::from_id_salt((salt, "type")).selected_text(current).width(field).truncate().height(320.0).show_ui(
                    ui,
                    |ui| {
                        for n in names {
                            if ui.selectable_label(n == current, n).clicked() && n != current {
                                asked = Some(Head::Switch(n.clone()));
                            }
                        }
                    },
                );
                c.response.labelled_by(l.id).on_hover_text(current);
            });
            let button = |text, selected| Button::new(text).selected(selected).min_size(vec2(side, height)).truncate();
            let duplicating = matches!(naming, Naming::Duplicate(_));
            if duplicate && ui.add(button(t("Duplicate…"), duplicating)).clicked() {
                *naming = if duplicating { Naming::None } else { Naming::Duplicate(format!("{current} 2")) };
                ui.data_mut(|d| d.insert_temp(focus, true));
            }
            let renaming = matches!(naming, Naming::Rename(_));
            if ui.add_enabled(rename, button(t("Rename…"), renaming)).clicked() {
                *naming = if renaming { Naming::None } else { Naming::Rename(current.to_string()) };
                ui.data_mut(|d| d.insert_temp(focus, true));
            }
        });
        let (accessible, verb, typed) = match naming {
            Naming::Duplicate(s) => (msg!("New type"), t("Create"), s),
            Naming::Rename(s) => (msg!("New name"), t("Rename"), s),
            Naming::None => return,
        };
        let done = ui
            .horizontal(|ui| {
                column_label(ui, label_width, t("Name:"));
                let id = UiId::unique((salt, "naming"));
                let field = (ui.available_width() - side - gap).max(48.0);
                let r = ui.add_sized(vec2(field, height), TextEdit::singleline(typed).id(id));
                let name = t(accessible).to_string();
                r.widget_info(|| WidgetInfo::labeled(Role::TextInput, true, name.clone()));
                // Open, the field has the keyboard and its name selected, to type over.
                if ui.data_mut(|d| d.remove_temp::<bool>(focus)).is_some() {
                    r.request_focus();
                    if let Some(mut state) = TextEdit::load_state(ui.ctx(), id) {
                        let all = CCursorRange::two(CCursor::new(0), CCursor::new(typed.chars().count()));
                        state.cursor.set_char_range(Some(all));
                        state.store(ui.ctx(), id);
                    }
                }
                let entered = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                let clicked = ui.add(Button::new(verb).min_size(vec2(side, height)).truncate()).clicked();
                (entered || clicked).then(|| typed.trim().to_string())
            })
            .inner;
        if let Some(name) = done.filter(|n| !n.is_empty()) {
            asked = Some(match naming {
                Naming::Rename(_) => Head::Rename(name),
                _ => Head::Duplicate(name),
            });
        }
    });
    ui.add_space(10.0);
    asked
}

/// The type's parameters, as the Studio dialogs set a form: groups under their titles, each a name and its field a row, and no
/// frame round them. Its rows are drawn by `add`. It scrolls in what the window has left over the dialog's foot, `below` tall
/// (its buttons, and what it says under it).
pub(crate) fn table(ui: &mut Ui, salt: &str, below: f32, add: impl FnOnce(&mut Table)) {
    crate::style::section(ui, t("Type Parameters"));
    let body = dialog_room(ui, below + dialog_row(ui) + 26.0).min(BODY);
    ScrollArea::vertical().id_salt((salt, "rows")).max_height(body).min_scrolled_height(body).auto_shrink([false, false]).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        // The labels' share, and the 8 of gap the Studio dialog sets between a label and its field.
        let split = (ui.available_width() * SPLIT).round() + 8.0;
        let mut table = Table {
            ui,
            salt: UiId::unique((salt, "table")),
            split,
            open: true,
            group_no: 0,
            row_no: 0,
            enabled: true,
            lit: Vec::new(),
            seek: false,
            inset: 0.0,
        };
        add(&mut table);
    });
}

/// A group's title, which folds it: its name, a hairline running on from it and a chevron at the right.
fn group_bar(ui: &mut Ui, group: &str, open: bool) -> bool {
    let short = crate::popup::short(ui.ctx());
    ui.add_space(if short { 0.0 } else { 8.0 });
    let (r, response) = ui.allocate_exact_size(vec2(ui.available_width(), if short { 22.0 } else { 26.0 }), Sense::click());
    response.widget_info(|| WidgetInfo::selected(Role::DisclosureTriangle, true, open, group));
    let p = ui.painter();
    let ink = if response.hovered() { pal().accent_ink } else { pal().text };
    let galley = p.layout_no_wrap(group.to_string(), semibold(13.0), ink);
    let y = r.center().y;
    let end = r.left() + galley.size().x;
    p.galley(pos2(r.left(), y - galley.size().y / 2.0), galley, ink);
    p.hline((end + 10.0)..=(r.right() - 20.0), y, Stroke::new(1.0, crate::popup::soft_line()));
    let c = pos2(r.right() - 5.0, y);
    let chevron =
        if open { [vec2(-4.0, -2.0), vec2(0.0, 2.0), vec2(4.0, -2.0)] } else { [vec2(-2.0, -4.0), vec2(2.0, 0.0), vec2(-2.0, 4.0)] };
    p.add(egui::Shape::line(chevron.iter().map(|d| c + *d).collect(), Stroke::new(1.5, pal().icon)));
    if response.has_focus() {
        p.rect_stroke(r, 0.0, crate::style::focus_ring(), egui::StrokeKind::Inside);
    }
    response.clicked()
}

/// The rows of the table, as [`table`] gives them to fill.
pub(crate) struct Table<'u> {
    ui: &'u mut Ui,
    salt: UiId,
    /// Where the value column starts, from the table's left.
    split: f32,
    /// Whether the group the rows are in is open.
    open: bool,
    /// The group the rows are in, and how many rows it has drawn: each row's id is unique across
    /// groups, so the same label can stand in two of them.
    group_no: usize,
    row_no: usize,
    /// Whether the rows after this take the pointer.
    enabled: bool,
    /// The labels of the rows lit, as a picture beside the table picks what they set; with `seek`, scrolled to the first.
    lit: Vec<String>,
    seek: bool,
    /// How far the group's rows stand in from the table's left, for a picture beside them: a group's own, gone at the next.
    inset: f32,
}

impl Table<'_> {
    /// Light the rows of these labels (as shown, translated), and with `seek` scroll the first lit into view.
    pub(crate) fn light(&mut self, labels: Vec<String>, seek: bool) {
        self.lit = labels;
        self.seek = seek;
    }

    /// Stand the rest of this group's rows in from the left by `inset`, for a picture beside them, and say where they start: the
    /// picture's top. The fields stay in the value column while the names have room.
    pub(crate) fn beside(&mut self, inset: f32) -> f32 {
        self.inset = inset.max(0.0);
        self.ui.cursor().top()
    }

    /// Whether the rows after this take the pointer: false draws them greyed and untouchable.
    pub(crate) fn enabled(&mut self, on: bool) {
        self.enabled = on;
    }

    /// A group's bar, which folds it; the rows after are in it.
    pub(crate) fn group(&mut self, name: &str) {
        self.group_no += 1;
        self.row_no = 0;
        self.inset = 0.0;
        let id = self.salt.with(("folded", name));
        let folded = self.ui.data(|d| d.get_temp::<bool>(id)).unwrap_or(false);
        if group_bar(self.ui, t(name), !folded) {
            self.ui.data_mut(|d| d.insert_temp(id, !folded));
        }
        self.open = !folded;
    }

    /// A row: its parameter's name, and what `value` draws in the value column, given the name's id to be labelled by.
    pub(crate) fn row<R>(&mut self, label: &str, value: impl FnOnce(&mut Ui, UiId) -> R) -> Option<R> {
        if !self.open {
            return None;
        }
        let mut r = Rect::from_min_size(
            self.ui.cursor().min,
            vec2(self.ui.available_width(), if crate::popup::short(self.ui.ctx()) { ROW_SHORT } else { ROW }),
        );
        // Beside a picture the names start after it, and the fields move right only where a name would have no room.
        let left = (r.left() + self.inset).min(r.right());
        let x = (r.left() + self.split).max(left + NAME).min(r.right());
        // Where a found row is lit, under what the row draws.
        let lit = self.ui.painter().add(egui::Shape::Noop);
        let name = Rect::from_x_y_ranges(left..=x - 6.0, r.y_range());
        let row_no = self.row_no;
        self.row_no += 1;
        let mut cell = self.ui.new_child(
            UiBuilder::new().id_salt(("name", self.group_no, label, row_no)).max_rect(name).layout(Layout::left_to_right(Align::Center)),
        );
        let l = cell.add(Label::new(label).truncate());
        if !self.enabled {
            cell.disable();
        }
        let value_rect = Rect::from_x_y_ranges(x..=r.right(), r.y_range().shrink(2.0));
        let mut child = self.ui.new_child(
            UiBuilder::new()
                .id_salt(("row", self.group_no, label, row_no))
                .max_rect(value_rect)
                .layout(Layout::left_to_right(Align::Center)),
        );
        child.spacing_mut().item_spacing = vec2(4.0, 0.0);
        // A field as tall as its cell, so the fields of two rows never touch.
        child.spacing_mut().interact_size.y = value_rect.height();
        child.spacing_mut().button_padding.y = 4.0;
        if !self.enabled {
            child.disable();
        }
        let result = value(&mut child, l.id);
        // A value taller than a row, such as a multiline note, makes its row taller.
        r.max.y = r.bottom().max(child.min_rect().bottom() + 2.0);
        self.ui.advance_cursor_after_rect(r);
        if self.lit.iter().any(|l| l == label) {
            self.ui.painter().set(lit, egui::epaint::RectShape::filled(r, 2.0, pal().accent.gamma_multiply(0.22)));
            if std::mem::take(&mut self.seek) {
                self.ui.scroll_to_rect(r, Some(Align::Center));
            }
        }
        Some(result)
    }

    /// A row across both columns, for what a pair of them can't hold: a type's layers, a sample.
    pub(crate) fn full(&mut self, add: impl FnOnce(&mut Ui)) {
        if !self.open {
            return;
        }
        Frame::new().inner_margin(Margin::symmetric(0, 6)).show(self.ui, |ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            ui.set_width(ui.available_width());
            add(ui);
        });
    }

    /// A section's title over the groups in it (Model, Graphics), and what they are about under it: always open.
    pub(crate) fn section(&mut self, name: &str, about: &str) {
        self.open = true;
        Frame::new().inner_margin(Margin { left: 0, right: 0, top: 12, bottom: 2 }).show(self.ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.label(RichText::new(t(name)).font(semibold(14.0)).color(pal().accent_ink));
            if !about.is_empty() {
                ui.add(Label::new(RichText::new(t(about)).color(pal().muted).small()).wrap());
            }
        });
    }

    /// A line of help across both columns, in small muted text.
    pub(crate) fn note(&mut self, text: &str) {
        self.full(|ui| {
            ui.add(Label::new(RichText::new(text).color(pal().muted).small()).wrap());
        });
    }

    /// Whether the user edited this field, even by retyping the same rounded text.
    pub(crate) fn text_changed(&mut self, label: &str, typed: &mut String, hint: &str, about: &str) -> bool {
        self.row(label, |ui, l| {
            let response = ui.add(TextEdit::singleline(typed).hint_text(hint).desired_width(ui.available_width())).labelled_by(l);
            if about.is_empty() { response } else { response.on_hover_text(about) }
        })
        .is_some_and(|r| r.changed())
    }

    /// A row of yes or no, with what it does when hovered.
    pub(crate) fn check_about(&mut self, label: &str, on: &mut bool, about: &str) {
        self.row(label, |ui, l| {
            let r = ui.checkbox(on, "");
            let now = *on;
            r.widget_info(|| WidgetInfo::selected(Role::CheckBox, true, now, label));
            r.labelled_by(l).on_hover_text(about)
        });
    }

    /// A row of text typed: a length, a number, a name.
    pub(crate) fn text(&mut self, label: &str, typed: &mut String, hint: &str) {
        self.text_changed(label, typed, hint, "");
    }

    /// A row of yes or no.
    pub(crate) fn check(&mut self, label: &str, on: &mut bool) {
        self.row(label, |ui, l| {
            let r = ui.checkbox(on, "");
            let now = *on;
            // A checkbox without text names itself "" for screen readers: give it its row's name.
            r.widget_info(|| WidgetInfo::selected(Role::CheckBox, true, now, label));
            r.labelled_by(l)
        });
    }

    /// A row picking a family type parameter's value (T24) among `choices`: `typed` its `{"family", "type"}` written out, blank
    /// for none.
    pub(crate) fn choice(&mut self, label: &str, typed: &mut String, choices: &[(String, String)]) {
        let salt = self.salt;
        self.row(label, |ui, l| {
            let now = crate::editor::text_choice(typed);
            let (response, picked) = crate::properties::choice_combo(ui, (salt.value(), label), None, &now, choices);
            response.labelled_by(l);
            if let Some(v) = picked {
                *typed = crate::editor::choice_text(&v);
            }
        });
    }

    /// A row picking one of `options`.
    pub(crate) fn pick(&mut self, label: &str, current: &mut String, options: &[String]) {
        let salt = format!("{}-{}-{}", self.group_no, label, self.row_no);
        let id = self.salt.value();
        self.row(label, |ui, l| {
            if let Some(picked) = combo(ui, (id, &salt), l, current, options) {
                *current = picked;
            }
        });
    }

    /// A row of a number dragged or typed.
    pub(crate) fn drag(&mut self, label: &str, value: DragValue) {
        self.row(label, |ui, l| ui.add_sized([ui.available_width(), ui.spacing().interact_size.y], value).labelled_by(l));
    }

    /// A row of a colour.
    pub(crate) fn color(&mut self, label: &str, rgb: &mut [u8; 3]) {
        self.row(label, |ui, l| crate::colour::srgb(ui, rgb).labelled_by(l));
    }

    /// A row of what is worked out, not typed: a formula's value.
    pub(crate) fn shown(&mut self, label: &str, value: &str) {
        self.row(label, |ui, _| ui.label(RichText::new(value).color(pal().muted)));
    }
}

/// What stopped OK or Apply, shown above the fixed footer.
pub(crate) fn error(ui: &mut Ui, error: Option<&str>) {
    if let Some(e) = error {
        ui.add_space(6.0);
        crate::style::boxed_text(ui, "type-properties-error", pal().error, e, crate::style::ERROR_HEIGHT);
    }
}

/// OK, Cancel and Apply in the fixed footer. Which were clicked.
pub(crate) fn foot(ui: &mut Ui) -> (bool, bool, bool) {
    let (mut ok, mut cancel, mut apply) = (false, false, false);
    ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
        let size = vec2(76.0, 0.0);
        apply = ui.add(Button::new(t("Apply")).min_size(size)).clicked();
        cancel = ui.add(Button::new(t("Cancel")).min_size(size)).clicked();
        ok = ui.add(crate::popup::primary(t("OK")).min_size(size)).clicked();
    });
    (ok, cancel, apply)
}

/// How tall [`foot`] is: what the table leaves under it.
pub(crate) fn foot_height(ui: &Ui, error: bool) -> f32 {
    10.0 + dialog_row(ui) + if error { 6.0 + crate::style::ERROR_HEIGHT } else { 0.0 }
}

impl crate::BimApp {
    /// Run a command from a Type Properties dialog: whether it was done, and, when it wasn't, why in `error`, which the dialog
    /// says in itself (a status in the view's corner can lie under it).
    pub(crate) fn run_for_type(&mut self, id: &str, params: serde_json::Value, error: &mut Option<String>) -> bool {
        let done = self.run(id, params).is_some();
        *error = (!done).then(|| self.status.text.clone());
        done
    }
}
