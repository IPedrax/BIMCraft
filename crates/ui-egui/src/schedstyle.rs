//! How single rows, columns and cells of a schedule look, on the grid's right-click menu; and in Schedule Properties' Appearance tab,
//! the lines under its title, and the project's schedule styles: renamed, deleted, brought from
//! another project, followed, and taken by new schedules. The core's `schedule` and `schedule_style` do the work.

use bimcraft_core::ids::Guid;
use bimcraft_core::model::{Id, Model, Schedule};
use bimcraft_core::schedule::Alignment;
use bimcraft_core::schedule::layout::Side;
use bimcraft_core::schedule::overrides::Override;
use bimcraft_core::schedule::titles::TitleLine;
use bimcraft_i18n::msg;
use eframe::egui::{self, Button, DragValue, RichText, TextEdit, Ui};
use serde_json::{Value, json};

use crate::BimApp;
use crate::lang::t;
use crate::properties::opt_color;

/// The row and column a right click was on.
pub(crate) struct Place<'a> {
    pub(crate) element: Option<Guid>,
    pub(crate) group: Vec<Value>,
    pub(crate) field: &'a str,
}

/// What a right click on a cell offers of its look: its own, its row's and its column's. The change made to `sc`, if any.
pub(crate) fn menu(ui: &mut Ui, m: &Model, sc: &Schedule, place: &Place) -> Option<Value> {
    let mut change = None;
    ui.menu_button(t(msg!("Style")), |ui| {
        let row = Override { element: place.element, group: place.group.clone(), ..Override::default() };
        let column = Override { field: Some(place.field.to_string()), ..Override::default() };
        let cell = Override { field: column.field.clone(), ..row.clone() };
        for (label, at) in [(msg!("Cell"), cell), (msg!("Row"), row), (msg!("Column"), column)] {
            let has = sc.overrides.iter().find(|o| o.same_place(&at));
            ui.menu_button(t(label), |ui| {
                if let Some(new) = looks(ui, m, has.unwrap_or(&at), at.field.is_none()) {
                    change = Some(json!({"override": [new]}));
                }
                ui.separator();
                if ui.add_enabled(has.is_some(), Button::new(t(msg!("Clear Its Style")))).clicked() {
                    change = Some(json!({"override": [at]}));
                    ui.close();
                }
            });
        }
        if ui.add_enabled(!sc.overrides.is_empty(), Button::new(t(msg!("Clear All Styles")))).clicked() {
            change = Some(json!({"overrides": null}));
            ui.close();
        }
    });
    change
}

/// The looks of one row, column or cell, `of_row` with its height; as changed, when any was.
pub(crate) fn looks(ui: &mut Ui, m: &Model, was: &Override, of_row: bool) -> Option<Override> {
    let mut o = was.clone();
    let mut bold = o.bold.unwrap_or(false);
    if ui.checkbox(&mut bold, t(msg!("Bold"))).changed() {
        o.bold = bold.then_some(true);
    }
    for (label, color, default) in [(msg!("Text"), &mut o.text_color, [0, 0, 0]), (msg!("Fill"), &mut o.background, [255, 235, 150])] {
        ui.horizontal(|ui| {
            ui.label(t(label));
            opt_color(ui, color, default);
        });
    }
    ui.horizontal(|ui| {
        for (a, label) in [(Alignment::Left, msg!("Left")), (Alignment::Center, msg!("Center")), (Alignment::Right, msg!("Right"))] {
            if ui.selectable_label(o.alignment == Some(a), t(label)).clicked() {
                o.alignment = (o.alignment != Some(a)).then_some(a);
            }
        }
    });
    named(ui, msg!("Text type"), &mut o.text_type, m.text_types.keys());
    named(ui, msg!("Border"), &mut o.border, m.line_styles.keys());
    if of_row {
        ui.horizontal(|ui| {
            let l = ui.label(t(msg!("Height on paper")));
            let mut h = o.height_mm.unwrap_or(0.0);
            let drag = DragValue::new(&mut h).range(0.0..=100.0).speed(0.5).suffix(" mm");
            if ui.add(drag).on_hover_text(t(msg!("0 leaves it to its contents"))).labelled_by(l.id).changed() {
                o.height_mm = (h >= 0.5).then_some(h);
            }
        });
    }
    (o != *was).then_some(o)
}

/// `value` picked from `names`, or none of them.
fn named<'a>(ui: &mut Ui, label: &'static str, value: &mut Option<String>, names: impl Iterator<Item = &'a String>) {
    ui.menu_button(format!("{}: {}", t(label), value.as_deref().unwrap_or(t(msg!("As its schedule")))), |ui| {
        egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
            if ui.selectable_label(value.is_none(), t(msg!("As its schedule"))).clicked() {
                *value = None;
                ui.close();
            }
            for n in names {
                if ui.selectable_label(value.as_ref() == Some(n), n).clicked() {
                    *value = Some(n.clone());
                    ui.close();
                }
            }
        });
    });
}

/// The Appearance tab's rows for the lines under the title: the change made, if any.
pub(crate) fn lines(ui: &mut Ui, sc: &Schedule) -> Option<Value> {
    let mut change = None;
    ui.add_space(8.0);
    ui.label(RichText::new(t(msg!("Lines under the title"))).strong());
    let id = ui.scope_id().with("schedule-title-lines");
    let was = sc.title_lines.iter().map(|l| l.text.as_str()).collect::<Vec<_>>().join("\n");
    let mut text = ui.data(|d| d.get_temp::<String>(id)).unwrap_or_else(|| was.clone());
    let hint = t(msg!("One to a line. [Project: Client Name] is the project's value"));
    let field = ui.add(TextEdit::multiline(&mut text).desired_rows(2).desired_width(380.0).hint_text(hint));
    field.widget_info(|| egui::WidgetInfo::text_edit(true, "", "", t(msg!("Lines under the title"))));
    if field.has_focus() {
        ui.data_mut(|d| d.insert_temp(id, text));
    } else {
        ui.data_mut(|d| d.remove::<String>(id));
        if field.lost_focus() && text != was {
            // A line that stays keeps its look.
            let line = |(i, s): (usize, &str)| {
                let old = sc.title_lines.get(i).cloned().unwrap_or_default();
                TitleLine { text: s.to_string(), ..old }
            };
            let lines: Vec<TitleLine> = if text.trim().is_empty() { Vec::new() } else { text.lines().enumerate().map(line).collect() };
            change = Some(json!({"title_lines": lines}));
        }
    }
    change
}

/// The Appearance tab's row for where its headings stand, and at a side how wide each element's column is: the change made, if any.
pub(crate) fn layout(ui: &mut Ui, sc: &Schedule) -> Option<Value> {
    let mut change = None;
    ui.horizontal(|ui| {
        ui.label(t(msg!("Headings at")));
        for (side, label) in [(Side::Top, msg!("Top")), (Side::Left, msg!("Left")), (Side::Right, msg!("Right"))] {
            if ui.selectable_label(sc.layout.headings == side, t(label)).clicked() && sc.layout.headings != side {
                change = Some(json!({"layout": {"headings": side}}));
            }
        }
        if sc.layout.headings == Side::Top {
            return;
        }
        let own = sc.layout.column_mm;
        let mut fitted = own.is_none();
        if ui.checkbox(&mut fitted, t(msg!("Fit each column"))).changed() {
            change = Some(json!({"layout": {"column_mm": if fitted { None } else { Some(30.0) }}}));
        }
        if let Some(mut mm) = own {
            let r =
                ui.add(DragValue::new(&mut mm).range(1.0..=2000.0).suffix(" mm")).on_hover_text(t(msg!("Each element's column on paper")));
            if (r.drag_stopped() || r.lost_focus() || (r.changed() && !r.dragged() && !r.has_focus())) && Some(mm) != own {
                change = Some(json!({"layout": {"column_mm": mm}}));
            }
        }
    });
    change
}

impl BimApp {
    /// Beside the styles' list: which style schedule `id` follows (one not in the project yet, none), what style `picked` is to it, whether new ones take it, and what is done to it.
    pub(crate) fn schedule_styles(&mut self, ui: &mut Ui, m: &Model, id: Option<Id>, sc: &Schedule, picked: &mut String) {
        let mut ask: Option<Value> = None;
        // Beside the style picked, in its row: whether this schedule follows it, and what is done to the style itself.
        {
            let there = m.schedule_styles.contains_key(picked.as_str());
            // A style the project has lost can still be let go of.
            let mut follows = !picked.is_empty() && sc.style.as_ref() == Some(picked);
            let follow = ui.add_enabled((there || follows) && id.is_some(), egui::Checkbox::new(&mut follows, t(msg!("Follow it"))));
            if follow.on_hover_text(t(msg!("Dressed again whenever the style is saved"))).changed()
                && let Some(id) = id
            {
                ask = Some(if follows { json!({"name": picked, "follow": [id]}) } else { json!({"name": picked, "unfollow": [id]}) });
            }
            // With another style picked in the list, the one it follows is still said.
            if let Some(followed) = sc.style.as_ref().filter(|f| *f != picked) {
                ui.label(RichText::new(crate::lang::tf(msg!("Follows {}"), &[followed])).weak());
            }
            let key = ui.scope_id().with("schedule-style-rename");
            ui.menu_button(t(msg!("Manage…")), |ui| {
                let mut on = there && m.schedule_style.as_ref() == Some(picked);
                if ui.add_enabled(there, egui::Checkbox::new(&mut on, t(msg!("New schedules take it")))).changed() {
                    ask = Some(json!({"name": picked, "default": on}));
                    ui.close();
                }
                if ui.add_enabled(there, Button::new(t(msg!("Rename")))).clicked() {
                    ui.data_mut(|d| d.insert_temp(key, picked.clone()));
                    ui.close();
                }
                if ui.add_enabled(there, Button::new(t(msg!("Delete")))).clicked() {
                    ask = Some(json!({"name": picked, "delete": true}));
                    ui.close();
                }
                if ui.button(t(msg!("From a Project…"))).on_hover_text(t(msg!("Bring the schedule styles of another project"))).clicked()
                {
                    let dialog = rfd::AsyncFileDialog::new().add_filter(t(msg!("BIMCraft projects")), &bimcraft_core::files::PROJECTS);
                    let ctx = ui.ctx().clone();
                    self.ask_file(&ctx, dialog, false, |app, path| {
                        app.run("schedule_style", json!({"path": path}));
                    });
                    ui.close();
                }
            });
            if let Some(mut typed) = ui.data(|d| d.get_temp::<String>(key)) {
                let r = ui.add(TextEdit::singleline(&mut typed).desired_width(130.0));
                r.widget_info(|| egui::WidgetInfo::text_edit(true, "", "", t(msg!("New name"))));
                if r.lost_focus() {
                    let to = typed.trim().to_string();
                    if !to.is_empty() && to != *picked && !ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                        ask = Some(json!({"name": picked, "rename": to}));
                    }
                    ui.data_mut(|d| d.remove::<String>(key));
                } else {
                    r.request_focus();
                    ui.data_mut(|d| d.insert_temp(key, typed));
                }
            }
        }
        if let Some(ask) = ask {
            let to = ask.get("rename").and_then(Value::as_str).map(String::from);
            let gone = ask.get("delete").is_some();
            if self.run("schedule_style", ask).is_some() {
                if let Some(to) = to {
                    *picked = to;
                } else if gone {
                    picked.clear();
                }
            }
        }
    }
}
