//! Edit Label, as Revit's: the family's parameters on the left (Category Parameters), the label's parts on the right (Label
//! Parameters), each with its Prefix, Sample Value, Suffix and Break; Add and Remove between them, Move Up and Move Down, and
//! New Parameter, which makes a parameter of the family's to show. It opens when the Label tool places a label and on a
//! double click of one, and Properties' Edit Label opens it too; OK gives the label its parts, and Cancel takes a new one
//! away. The whole visit is one step of the document's Undo. A label shows only the family's parameters here: a sheet's and
//! the project's come with title block families.

use bimcraft_core::family::LabelPart;
use bimcraft_i18n::msg;
use egui::{
    Align, Button, Checkbox, ComboBox, Context, Grid, Id as UiId, Layout, RichText, ScrollArea, TextEdit, Ui, WidgetInfo, WidgetType, vec2,
};

use super::{FamilyEditor, KINDS, ParamText, Part, kind_name};
use crate::lang::{t, tf};
use crate::popup::Modal;
use crate::style::pal;
use bimcraft_core::family::Kind as Holds;

/// Edit Label open on one of the family's labels.
#[derive(Clone, Debug)]
pub(crate) struct EditLabel {
    /// The label's place among the family's symbols.
    pub(crate) symbol: usize,
    /// Its parts as they are being edited.
    pub(crate) parts: Vec<LabelPart>,
    /// The parameter picked among Category Parameters.
    picked: Option<String>,
    /// The part picked among Label Parameters.
    part: Option<usize>,
    /// Placed by the Label tool just now: Cancel takes it away.
    new: bool,
    /// New Parameter's name, kind and whether it is an instance's, while it is being asked for.
    making: Option<(String, Holds, bool)>,
    /// New Parameter's Create pressed, answered once the dialog is drawn, where the family's parameters can change.
    create: bool,
    /// Why OK or Create was refused, said in the dialog.
    error: Option<String>,
}

impl EditLabel {
    fn of(symbol: usize, parts: Vec<LabelPart>, new: bool) -> EditLabel {
        let part = (!parts.is_empty()).then_some(0);
        EditLabel { symbol, parts, picked: None, part, new, making: None, create: false, error: None }
    }

    /// Why the parts can't be the label's, if they can't: none at all, or words a label can't hold.
    fn refusal(&self) -> Option<String> {
        if self.parts.is_empty() {
            return Some(t("A label shows at least one parameter: pick one on the left and add it.").to_string());
        }
        for (k, p) in self.parts.iter().enumerate() {
            for (what, words) in [(msg!("Prefix"), &p.prefix), (msg!("Sample Value"), &p.sample), (msg!("Suffix"), &p.suffix)] {
                if words.contains(['{', '}']) || words.chars().any(char::is_control) {
                    return Some(tf("{} of part {}: words on one line, without braces.", &[t(what), &(k + 1).to_string()]));
                }
            }
        }
        None
    }
}

impl FamilyEditor {
    /// Whether its symbol `i` is a label: a text that shows parameters.
    pub(crate) fn is_label(&self, i: usize) -> bool {
        self.symbols.get(i).is_some_and(|y| y.part == Part::Text && !y.parts.is_empty())
    }

    /// Edit Label opened on its label `i`; `new` when the Label tool has just placed it.
    pub(crate) fn open_edit_label(&mut self, i: usize, new: bool) {
        let Some(parts) = self.symbols.get(i).filter(|y| y.part == Part::Text).map(|y| y.parts.clone()) else { return };
        self.select_symbol(i);
        self.label_dialog = Some(EditLabel::of(i, parts, new));
    }

    /// Edit Label, while it is open: its two lists, the buttons between and under them, and OK and Cancel.
    pub(crate) fn edit_label_dialog(&mut self, ctx: &Context) {
        let Some(mut d) = self.label_dialog.take() else { return };
        let params: Vec<(String, Holds)> =
            self.params.iter().filter(|p| !p.derived && !p.name.trim().is_empty()).map(|p| (p.name.trim().to_string(), p.kind)).collect();
        let (mut ok, mut cancel) = (false, false);
        let r = Modal::new(UiId::new("family-edit-label"), t("Edit Label")).width(900.0).show(ctx, |ui| {
            crate::popup::body(ui, |ui| {
                ui.horizontal_top(|ui| {
                    ui.vertical(|ui| {
                        ui.set_width(230.0);
                        category_parameters(ui, &mut d, &params);
                    });
                    ui.add_space(8.0);
                    ui.vertical(|ui| {
                        ui.add_space(60.0);
                        let add = ui.add_enabled(d.picked.is_some(), Button::new("→").min_size(vec2(36.0, 28.0)));
                        add.widget_info(|| WidgetInfo::labeled(WidgetType::Button, d.picked.is_some(), t("Add Parameter to Label")));
                        if add.on_hover_text(t("Add Parameter to Label")).clicked()
                            && let Some(name) = d.picked.clone()
                        {
                            let at = d.part.map_or(d.parts.len(), |k| (k + 1).min(d.parts.len()));
                            d.parts.insert(at, LabelPart { parameter: name, ..LabelPart::default() });
                            d.part = Some(at);
                        }
                        let remove = ui.add_enabled(d.part.is_some(), Button::new("←").min_size(vec2(36.0, 28.0)));
                        remove.widget_info(|| WidgetInfo::labeled(WidgetType::Button, d.part.is_some(), t("Remove Parameter from Label")));
                        if remove.on_hover_text(t("Remove Parameter from Label")).clicked()
                            && let Some(k) = d.part.filter(|k| *k < d.parts.len())
                        {
                            d.parts.remove(k);
                            d.part = (!d.parts.is_empty()).then(|| k.min(d.parts.len() - 1));
                        }
                    });
                    ui.add_space(8.0);
                    ui.vertical(|ui| label_parameters(ui, &mut d));
                });
                if let Some(e) = &d.error {
                    ui.add_space(6.0);
                    ui.label(RichText::new(e.as_str()).color(pal().error));
                }
            });
            crate::popup::footer(ui, |ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    cancel = ui.button(t("Cancel")).clicked();
                    ok = ui.button(t("OK")).clicked();
                });
            });
        });
        // New Parameter's Create: a parameter of the family's, picked to be added.
        if let Some((name, kind, instance)) = d.making.clone().filter(|_| std::mem::take(&mut d.create)) {
            d.error = None;
            let name = name.trim().to_string();
            if name.is_empty() {
                d.error = Some(t("A parameter needs a name.").to_string());
            } else if name.contains(['{', '}', '[', ']']) || name.chars().any(char::is_control) {
                d.error = Some(t("A parameter's name is words on one line, without braces or brackets.").to_string());
            } else if self.params.iter().any(|p| p.name.trim() == name) {
                d.error = Some(tf("The family has a parameter named {} already.", &[&name]));
            } else {
                self.params.push(ParamText {
                    original: bimcraft_core::family::Parameter::default(),
                    name: name.clone(),
                    kind,
                    instance,
                    value: String::new(),
                    formula: String::new(),
                    derived: false,
                });
                d.making = None;
                d.picked = Some(name);
            }
        }
        if cancel || r.should_close() {
            if d.new {
                self.remove_symbol(d.symbol);
            }
            return;
        }
        if ok {
            d.error = d.refusal();
            if d.error.is_none() {
                if let Some(y) = self.symbols.get_mut(d.symbol) {
                    y.parts = d.parts;
                }
                return;
            }
        }
        self.label_dialog = Some(d);
    }
}

/// How tall each of the two lists is, whatever it holds, so the dialog keeps its shape as parts come and go.
const LIST_HEIGHT: f32 = 220.0;

/// Category Parameters: the family's parameters, one picked; New Parameter under them.
fn category_parameters(ui: &mut Ui, d: &mut EditLabel, params: &[(String, Holds)]) {
    ui.label(RichText::new(t("Category Parameters")).strong());
    ui.label(RichText::new(t("Select parameters to add to the label.")).color(pal().muted));
    egui::Frame::new().stroke(egui::Stroke::new(1.0, pal().border)).inner_margin(4).show(ui, |ui| {
        ui.set_min_height(LIST_HEIGHT);
        ScrollArea::vertical().id_salt("edit-label-category").max_height(LIST_HEIGHT).show(ui, |ui| {
            ui.set_width(ui.available_width());
            if params.is_empty() {
                ui.label(RichText::new(t("The family has no parameters yet: make one with New Parameter.")).color(pal().muted));
            }
            for (name, kind) in params {
                let picked = d.picked.as_deref() == Some(name.as_str());
                let row =
                    Button::selectable(picked, (name.as_str(), egui::Atom::grow(), RichText::new(t(kind_name(*kind))).color(pal().muted)));
                let r = ui.add_sized(vec2(ui.available_width(), 22.0), row);
                r.widget_info(|| WidgetInfo::selected(WidgetType::SelectableLabel, true, picked, name.as_str()));
                if r.clicked() {
                    d.picked = Some(name.clone());
                }
                if r.double_clicked() {
                    // A double click adds it, as Revit's does.
                    d.parts.push(LabelPart { parameter: name.clone(), ..LabelPart::default() });
                    d.part = Some(d.parts.len() - 1);
                }
            }
        });
    });
    ui.add_space(4.0);
    match d.making.as_mut() {
        None => {
            if ui.add_sized(vec2(ui.available_width(), 24.0), Button::new(t("New Parameter…"))).clicked() {
                d.making = Some((String::new(), Holds::Text, true));
                d.error = None;
            }
        }
        Some((name, kind, instance)) => {
            // Stacked in the column, as wide as the list over them.
            let wide = ui.available_width();
            ui.label(t("Name"));
            let r = ui.add_sized(vec2(wide, 22.0), TextEdit::singleline(name));
            r.widget_info(|| WidgetInfo::labeled(WidgetType::TextEdit, true, t("New Parameter Name")));
            ui.label(t("Type of Parameter"));
            let c = ComboBox::from_id_salt("edit-label-new-kind").selected_text(t(kind_name(*kind))).width(wide).show_ui(ui, |ui| {
                for k in KINDS.iter().filter(|k| **k != Holds::FamilyType) {
                    ui.selectable_value(kind, *k, t(kind_name(*k)));
                }
            });
            c.response.widget_info(|| WidgetInfo::labeled(WidgetType::ComboBox, true, t("Type of Parameter")));
            ui.horizontal(|ui| {
                ui.radio_value(instance, false, t("Type"));
                ui.radio_value(instance, true, t("Instance"));
            });
            ui.horizontal(|ui| {
                let r = ui.button(t("Create"));
                r.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, t("Create Parameter")));
                d.create |= r.clicked();
                let r = ui.button(t("Cancel"));
                r.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, t("Cancel New Parameter")));
                if r.clicked() {
                    d.making = None;
                    d.error = None;
                }
            });
        }
    }
}

/// Label Parameters: the label's parts in order, each its Parameter Name, Prefix, Sample Value, Suffix and Break; one picked,
/// Move Up and Move Down under them.
fn label_parameters(ui: &mut Ui, d: &mut EditLabel) {
    ui.label(RichText::new(t("Label Parameters")).strong());
    ui.label(RichText::new(t("Each part's words go round its value; Break starts the next part on a new line.")).color(pal().muted));
    egui::Frame::new().stroke(egui::Stroke::new(1.0, pal().border)).inner_margin(4).show(ui, |ui| {
        ui.set_min_height(LIST_HEIGHT);
        ui.set_min_width(ui.available_width());
        ScrollArea::vertical().id_salt("edit-label-parts").max_height(LIST_HEIGHT).show(ui, |ui| {
            Grid::new("edit-label-parts-grid").num_columns(6).striped(true).spacing(vec2(6.0, 4.0)).show(ui, |ui| {
                for head in [msg!("Parameter Name"), msg!("Prefix"), msg!("Sample Value"), msg!("Suffix"), msg!("Break")] {
                    ui.label(RichText::new(t(head)).strong());
                }
                ui.end_row();
                for (k, p) in d.parts.iter_mut().enumerate() {
                    let n = k + 1;
                    let picked = d.part == Some(k);
                    let r = ui.add_sized(
                        vec2(140.0, 22.0),
                        Button::selectable(picked, (format!("{n}. {}", p.parameter), egui::Atom::grow())).truncate(),
                    );
                    r.widget_info(|| WidgetInfo::selected(WidgetType::SelectableLabel, true, picked, format!("{} {n}", t("Part"))));
                    if r.clicked() {
                        d.part = Some(k);
                    }
                    for (what, words, wide) in [
                        (msg!("Prefix"), &mut p.prefix, 90.0),
                        (msg!("Sample Value"), &mut p.sample, 110.0),
                        (msg!("Suffix"), &mut p.suffix, 90.0),
                    ] {
                        let name = format!("{} {n}", t(what));
                        let r = ui.add_sized(vec2(wide, 22.0), TextEdit::singleline(words).id_salt(("edit-label", what, k)));
                        r.widget_info(|| WidgetInfo::labeled(WidgetType::TextEdit, true, name.as_str()));
                        if r.gained_focus() {
                            d.part = Some(k);
                        }
                    }
                    let name = format!("{} {n}", t("Break"));
                    let r = ui.add(Checkbox::without_text(&mut p.line_break));
                    r.widget_info(|| WidgetInfo::selected(WidgetType::Checkbox, true, p.line_break, name.as_str()));
                    ui.end_row();
                }
            });
        });
    });
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        let up = d.part.is_some_and(|k| k > 0);
        if ui.add_enabled(up, Button::new(t("Move Up"))).clicked()
            && let Some(k) = d.part
        {
            d.parts.swap(k, k - 1);
            d.part = Some(k - 1);
        }
        let down = d.part.is_some_and(|k| k + 1 < d.parts.len());
        if ui.add_enabled(down, Button::new(t("Move Down"))).clicked()
            && let Some(k) = d.part
        {
            d.parts.swap(k, k + 1);
            d.part = Some(k + 1);
        }
    });
}
