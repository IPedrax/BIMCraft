//! Edit Label, as Revit's: parameters on the left (Category Parameters), the label's parts on the right (Label Parameters),
//! each with its Prefix, Sample Value, Suffix and Break; Add and Remove between them, Move Up and Move Down, and New
//! Parameter, which makes a parameter of the family's to show. The left lists the family's own parameters, the open
//! project's shared ones (a dictionary's brought in; one made in Project Parameters alone has no GUID a family can share)
//! and, for a title block, the sheet's or the project information's built-in ones, or a dictionary's (one the project has loaded, or a
//! `.bimparams`, table or shared parameters file): one taken from the project or a dictionary comes into the family as a
//! shared parameter of the same GUID, so the project fills it in. It opens when the Label tool places a label and on a
//! double click of one, and Properties' Edit opens it too; OK gives the label its parts, and Cancel takes a new one away. The
//! whole visit is one step of the document's Undo.

use bimcraft_core::family::{Category, LabelPart};
use bimcraft_core::ids::Guid;
use bimcraft_core::model::{Model, Scope};
use bimcraft_core::parameters::{definition, family_kind};
use bimcraft_i18n::msg;
use egui::{
    Align, Button, Checkbox, ComboBox, Context, Grid, Id as UiId, Layout, RichText, ScrollArea, TextEdit, Ui, WidgetInfo, WidgetType, vec2,
};

use super::types_dialog::read_parameters;
use super::{FamilyEditor, KINDS, ParamText, Part, kind_name};
use crate::lang::{t, tf};
use crate::popup::Modal;
use crate::style::pal;
use bimcraft_core::family::Kind as Holds;

/// Where Category Parameters lists its parameters from.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Source {
    /// The family's own.
    Family,
    /// The open project's, its Project Parameters.
    Project,
    /// A dictionary's file: one the project has loaded, or one picked.
    File(String),
}

/// A parameter Category Parameters lists: its name, kind, and, from the project or a dictionary, its GUID, the category of a
/// family type parameter and whether it is an instance's.
#[derive(Clone, Debug, PartialEq)]
struct Row {
    name: String,
    kind: Holds,
    shared: Option<Guid>,
    of: Option<Category>,
    instance: Option<bool>,
}

/// Edit Label open on one of the family's labels.
#[derive(Clone, Debug)]
pub(crate) struct EditLabel {
    /// The label's place among the family's symbols.
    pub(crate) symbol: usize,
    /// Its parts as they are being edited.
    pub(crate) parts: Vec<LabelPart>,
    /// Where Category Parameters lists from, and the file typed or picked for a dictionary.
    pub(crate) source: Source,
    /// A title block's Project Parameters: the sheet's (true) or the project's information's.
    pub(crate) sheet: bool,
    /// The dictionary file read, and what it held or why not.
    read: Option<(String, Result<Vec<Row>, String>)>,
    /// Browse… pressed: the window asks for a dictionary's file.
    pub(crate) browse: bool,
    /// The parameter picked among Category Parameters.
    picked: Option<Row>,
    /// Add pressed (or a parameter double clicked), answered once the dialog is drawn, where the family's parameters can change.
    adding: Option<Row>,
    /// The part picked among Label Parameters.
    part: Option<usize>,
    /// Placed by the Label tool just now: Cancel takes it away.
    new: bool,
    /// New Parameter's name, kind and whether it is an instance's, while it is being asked for.
    making: Option<(String, Holds, bool)>,
    /// New Parameter's Create pressed, answered once the dialog is drawn.
    create: bool,
    /// Why OK, Add or Create was refused, said in the dialog.
    error: Option<String>,
}

impl EditLabel {
    fn of(symbol: usize, parts: Vec<LabelPart>, new: bool) -> EditLabel {
        let part = (!parts.is_empty()).then_some(0);
        EditLabel {
            symbol,
            parts,
            source: Source::Family,
            sheet: true,
            read: None,
            browse: false,
            picked: None,
            adding: None,
            part,
            new,
            making: None,
            create: false,
            error: None,
        }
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

    /// The parameters Category Parameters lists from its source: the family's `own`, the project `base`'s shared ones (a
    /// dictionary's, brought in), or a dictionary's.
    /// A `title_block`'s project parameters are the sheet's or the project information's, as `sheet` says: the built-in ones
    /// every sheet or project has, then the project's parameters of that category.
    fn rows(&mut self, own: &[Row], base: &Model, title_block: bool) -> Result<Vec<Row>, String> {
        let (built_in, category): (Vec<&str>, Option<&str>) = match (title_block, self.sheet) {
            (false, _) => (Vec::new(), None),
            (true, true) => (bimcraft_core::family::title_block::SHEET.to_vec(), Some("sheet")),
            (true, false) => (bimcraft_core::family::title_block::project(), Some("project")),
        };
        match &self.source {
            Source::Family => Ok(own.to_vec()),
            Source::Project => Ok(built_in
                .into_iter()
                .map(|n| Row { name: n.to_string(), kind: Holds::Text, shared: None, of: None, instance: Some(true) })
                // Only a shared one: a family's parameter is the project's by its dictionary's GUID, which one made in
                // Project Parameters alone hasn't.
                .chain(
                    base.parameters
                        .iter()
                        .filter(|(_, p)| p.dictionary.is_some() && category.is_none_or(|c| p.categories.iter().any(|x| x == c)))
                        .filter_map(|(name, p)| {
                            let guid = definition(base, name)?.guid?;
                            let kind = family_kind(p.kind);
                            let instance = Some(p.scope == Scope::Instance);
                            Some(Row { name: name.clone(), kind, shared: Some(guid), of: None, instance })
                        }),
                )
                .filter(|r| r.kind != Holds::FamilyType)
                .collect()),
            Source::File(path) => {
                let path = path.trim().to_string();
                if path.is_empty() {
                    return Ok(Vec::new());
                }
                if self.read.as_ref().is_none_or(|(p, _)| *p != path) {
                    let read = read_parameters(&path).map(|l| {
                        l.into_iter()
                            .map(|(g, name, kind, of, instance)| Row { name, kind, shared: Some(g), of, instance })
                            .filter(|r| r.kind != Holds::FamilyType || r.of.is_some())
                            .collect()
                    });
                    self.read = Some((path, read));
                }
                self.read.as_ref().map_or(Ok(Vec::new()), |(_, r)| r.clone())
            }
        }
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

    /// The parameter `row` names, in the family: its own, or one from the project or a dictionary brought in as a shared
    /// parameter of the same GUID (or the one of that GUID it has already). Its name, or why not.
    fn take_parameter(&mut self, row: &Row) -> Result<String, String> {
        let Some(g) = row.shared else { return Ok(row.name.clone()) };
        if let Some(p) = self.params.iter().find(|p| p.original.shared == Some(g)) {
            return Ok(p.name.trim().to_string());
        }
        if self.params.iter().any(|p| p.name.trim() == row.name) {
            return Err(tf("The family has a parameter named {} already, which isn't this shared one.", &[&row.name]));
        }
        let original = bimcraft_core::family::Parameter { shared: Some(g), of: row.of, ..Default::default() };
        self.params.push(ParamText {
            original,
            name: row.name.clone(),
            kind: row.kind,
            instance: row.instance.unwrap_or(true),
            value: String::new(),
            formula: String::new(),
            derived: false,
        });
        Ok(row.name.clone())
    }

    /// Edit Label, while it is open: its two lists, the buttons between and under them, and OK and Cancel. `base` is the
    /// project the family is edited beside, whose parameters it may show.
    pub(crate) fn edit_label_dialog(&mut self, ctx: &Context, base: &Model) {
        let Some(mut d) = self.label_dialog.take() else { return };
        let own: Vec<Row> = self
            .params
            .iter()
            .filter(|p| !p.derived && !p.name.trim().is_empty())
            .map(|p| Row { name: p.name.trim().to_string(), kind: p.kind, shared: None, of: None, instance: Some(p.instance) })
            .collect();
        // A title block's labels may show what a sheet has and the project's information, as Revit's Title Blocks category
        // does, filled in where it is placed: Project Parameters lists one or the other.
        let title_block = self.category == Category::TitleBlock;
        let rows = d.rows(&own, base, title_block);
        let dictionaries: Vec<(String, String)> = base.dictionaries.iter().map(|(n, r)| (n.clone(), r.path.clone())).collect();
        let (mut ok, mut cancel) = (false, false);
        let r = Modal::new(UiId::new("family-edit-label"), t("Edit Label")).width(980.0).show(ctx, |ui| {
            crate::popup::body(ui, |ui| {
                ui.horizontal_top(|ui| {
                    ui.vertical(|ui| {
                        ui.set_width(LEFT_WIDTH);
                        category_parameters(ui, &mut d, &rows, &dictionaries, title_block);
                    });
                    ui.add_space(8.0);
                    ui.vertical(|ui| {
                        ui.add_space(90.0);
                        let can_add = d.picked.is_some();
                        let add = ui.add_enabled(can_add, Button::new("→").min_size(vec2(36.0, 28.0)));
                        add.widget_info(|| WidgetInfo::labeled(WidgetType::Button, can_add, t("Add Parameter to Label")));
                        if add.on_hover_text(t("Add Parameter to Label")).clicked() {
                            d.adding = d.picked.clone();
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
        // Add: the parameter in the family (brought in when it is the project's or a dictionary's), then a part of it after
        // the one picked.
        if let Some(row) = d.adding.take() {
            match self.take_parameter(&row) {
                Ok(name) => {
                    d.error = None;
                    let at = d.part.map_or(d.parts.len(), |k| (k + 1).min(d.parts.len()));
                    d.parts.insert(at, LabelPart { parameter: name, ..LabelPart::default() });
                    d.part = Some(at);
                }
                Err(why) => d.error = Some(why),
            }
        }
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
                d.source = Source::Family;
                d.picked = Some(Row { name, kind, shared: None, of: None, instance: Some(instance) });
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
/// How wide Category Parameters is.
const LEFT_WIDTH: f32 = 260.0;
/// The widths of Label Parameters' columns: Parameter Name, Prefix, Sample Value, Suffix and Break.
const COLUMNS: [f32; 5] = [150.0, 90.0, 120.0, 90.0, 44.0];

/// Category Parameters: where they come from, the parameters there, one picked; New Parameter under them.
fn category_parameters(
    ui: &mut Ui,
    d: &mut EditLabel,
    rows: &Result<Vec<Row>, String>,
    dictionaries: &[(String, String)],
    title_block: bool,
) {
    ui.label(RichText::new(t("Category Parameters")).strong());
    ui.label(RichText::new(t("Select parameters to add to the label.")).color(pal().muted));
    source_picker(ui, d, dictionaries);
    // A title block's project parameters: the sheet's, or the project information's.
    if title_block && d.source == Source::Project {
        ui.horizontal(|ui| {
            let before = d.sheet;
            ui.radio_value(&mut d.sheet, false, t("Project Information"));
            ui.radio_value(&mut d.sheet, true, t("Sheet"));
            if d.sheet != before {
                d.picked = None;
            }
        });
    }
    egui::Frame::new().stroke(egui::Stroke::new(1.0, pal().border)).inner_margin(4).show(ui, |ui| {
        ui.set_min_height(LIST_HEIGHT);
        ScrollArea::vertical().id_salt("edit-label-category").max_height(LIST_HEIGHT).auto_shrink([false, true]).show(ui, |ui| {
            ui.set_width(ui.available_width());
            let rows = match rows {
                Ok(rows) => rows,
                Err(why) => {
                    ui.label(RichText::new(why.as_str()).color(pal().error));
                    return;
                }
            };
            if rows.is_empty() {
                let none = match d.source {
                    Source::Family => t("The family has no parameters yet: make one with New Parameter."),
                    Source::Project => {
                        t("The project has no shared parameters: bring them in with Manage > Project Parameters > Import/Export.")
                    }
                    Source::File(_) => t("No shared parameters here: pick a dictionary's file."),
                };
                ui.label(RichText::new(none).color(pal().muted));
            }
            for row in rows {
                let picked = d.picked.as_ref() == Some(row);
                let what = RichText::new(t(kind_name(row.kind))).color(pal().muted);
                let r = ui
                    .add_sized(vec2(ui.available_width(), 22.0), Button::selectable(picked, (row.name.as_str(), egui::Atom::grow(), what)));
                r.widget_info(|| WidgetInfo::selected(WidgetType::SelectableLabel, true, picked, row.name.as_str()));
                if r.clicked() {
                    d.picked = Some(row.clone());
                }
                if r.double_clicked() {
                    // A double click adds it, as Revit's does.
                    d.adding = Some(row.clone());
                }
            }
        });
    });
    // New Parameter makes one of the family's own, so it is offered only while the family's are listed.
    if d.source == Source::Family {
        ui.add_space(4.0);
        new_parameter(ui, d);
    } else {
        d.making = None;
    }
}

/// The drop-down that says where Category Parameters lists from: the family, the project, a dictionary the project has
/// loaded, or a file (its path typed or browsed for).
fn source_picker(ui: &mut Ui, d: &mut EditLabel, dictionaries: &[(String, String)]) {
    let wide = ui.available_width();
    let file = match &d.source {
        Source::File(p) => Some(p.clone()),
        _ => None,
    };
    let named = |path: &str| dictionaries.iter().find(|(_, p)| p == path).map(|(n, _)| n.clone());
    let now = match &d.source {
        Source::Family => t("Family Parameters").to_string(),
        Source::Project => t("Project Parameters").to_string(),
        Source::File(p) => named(p).unwrap_or_else(|| t("Dictionary File").to_string()),
    };
    let before = d.source.clone();
    let c = ComboBox::from_id_salt("edit-label-source").selected_text(now).width(wide - 8.0).show_ui(ui, |ui| {
        ui.selectable_value(&mut d.source, Source::Family, t("Family Parameters"));
        ui.selectable_value(&mut d.source, Source::Project, t("Project Parameters"));
        for (name, path) in dictionaries {
            ui.selectable_value(&mut d.source, Source::File(path.clone()), name.as_str());
        }
        let other = file.as_deref().filter(|p| named(p).is_none()).map_or_else(String::new, str::to_string);
        if ui.selectable_label(file.is_some() && named(&other).is_none(), t("Dictionary File")).clicked() {
            d.source = Source::File(other);
        }
    });
    c.response.widget_info(|| WidgetInfo::labeled(WidgetType::ComboBox, true, t("Parameters From")));
    if d.source != before {
        d.picked = None;
    }
    // A file of no loaded dictionary: its path, typed or browsed for.
    if let Source::File(path) = &mut d.source
        && named(path).is_none()
    {
        ui.horizontal(|ui| {
            let r = ui.add_sized(
                vec2(wide - 90.0, 22.0),
                TextEdit::singleline(path).hint_text(t("A .bimparams, table or shared parameters file")),
            );
            r.widget_info(|| WidgetInfo::labeled(WidgetType::TextEdit, true, t("Dictionary Path")));
            d.browse |= ui.add_sized(vec2(80.0, 22.0), Button::new(t("Browse…"))).clicked();
        });
    }
}

/// New Parameter: a button, and while it is asked for, its name, kind, Type or Instance, Create and Cancel.
fn new_parameter(ui: &mut Ui, d: &mut EditLabel) {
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
/// Move Up and Move Down under them. Its columns keep their widths with no part at all.
fn label_parameters(ui: &mut Ui, d: &mut EditLabel) {
    ui.label(RichText::new(t("Label Parameters")).strong());
    ui.label(RichText::new(t("Each part's words go round its value; Break starts the next part on a new line.")).color(pal().muted));
    egui::Frame::new().stroke(egui::Stroke::new(1.0, pal().border)).inner_margin(4).show(ui, |ui| {
        ui.set_min_height(LIST_HEIGHT + ui.spacing().interact_size.y + 4.0);
        ui.set_min_width(ui.available_width());
        let h = ui.spacing().interact_size.y;
        Grid::new("edit-label-parts-head").num_columns(5).spacing(vec2(6.0, 4.0)).show(ui, |ui| {
            for (head, wide) in
                [msg!("Parameter Name"), msg!("Prefix"), msg!("Sample Value"), msg!("Suffix"), msg!("Break")].into_iter().zip(COLUMNS)
            {
                ui.add_sized(vec2(wide, h), egui::Label::new(RichText::new(t(head)).strong()));
            }
            ui.end_row();
        });
        ScrollArea::vertical().id_salt("edit-label-parts").max_height(LIST_HEIGHT).auto_shrink([false, true]).show(ui, |ui| {
            if d.parts.is_empty() {
                ui.add_space(8.0);
                ui.label(RichText::new(t("No parameters yet: pick one on the left and add it with →.")).color(pal().muted));
            }
            Grid::new("edit-label-parts-grid").num_columns(5).striped(true).spacing(vec2(6.0, 4.0)).show(ui, |ui| {
                for (k, p) in d.parts.iter_mut().enumerate() {
                    let n = k + 1;
                    let picked = d.part == Some(k);
                    let r = ui.add_sized(
                        vec2(COLUMNS[0], h),
                        Button::selectable(picked, (format!("{n}. {}", p.parameter), egui::Atom::grow())).truncate(),
                    );
                    r.widget_info(|| WidgetInfo::selected(WidgetType::SelectableLabel, true, picked, format!("{} {n}", t("Part"))));
                    if r.clicked() {
                        d.part = Some(k);
                    }
                    let hint = p.parameter.clone();
                    for (what, words, wide, hint) in [
                        (msg!("Prefix"), &mut p.prefix, COLUMNS[1], String::new()),
                        // Its parameter's name is what the Family Editor shows until it has a sample.
                        (msg!("Sample Value"), &mut p.sample, COLUMNS[2], hint),
                        (msg!("Suffix"), &mut p.suffix, COLUMNS[3], String::new()),
                    ] {
                        let name = format!("{} {n}", t(what));
                        let r = ui.add_sized(vec2(wide, h), TextEdit::singleline(words).hint_text(hint).id_salt(("edit-label", what, k)));
                        r.widget_info(|| WidgetInfo::labeled(WidgetType::TextEdit, true, name.as_str()));
                        if r.gained_focus() {
                            d.part = Some(k);
                        }
                    }
                    let name = format!("{} {n}", t("Break"));
                    ui.allocate_ui_with_layout(vec2(COLUMNS[4], h), Layout::centered_and_justified(egui::Direction::LeftToRight), |ui| {
                        let r = ui.add(Checkbox::without_text(&mut p.line_break));
                        r.widget_info(|| WidgetInfo::selected(WidgetType::Checkbox, true, p.line_break, name.as_str()));
                    });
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
