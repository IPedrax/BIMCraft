//! A title block's revision table in its family's document (`family::revision_table`): placed by a click where its corner
//! stands, then its Properties say what its columns are, how wide, and which way it grows. The Family Editor draws it with
//! sample rows; on a sheet it lists that sheet's revisions.
use super::document::{group, wide_group};
use super::extrusion::typed_field;
use super::*;
use crate::adaptive_editor::{EQUALS_WIDTH, Field, Slot, worth};
use bimcraft_core::family::Align as Side;
use bimcraft_core::family::revision_table::{Column, RevisionTable, Say};
use bimcraft_core::geom::P2;
use bimcraft_core::units::Units;

/// A column as typed.
#[derive(Clone, PartialEq)]
pub(super) struct ColumnText {
    pub(super) say: Say,
    pub(super) width: String,
    /// Its heading; blank, what it says.
    heading: String,
    align: Side,
    hidden: bool,
}

/// A table as typed, but for its corner (its symbol's centre), its words' height (its radius), text type and line style.
#[derive(Clone, PartialEq)]
pub(super) struct TableText {
    pub(super) columns: Vec<ColumnText>,
    pub(super) row: String,
    up: bool,
    headings: bool,
    rows: u32,
    blank: bool,
    descending: bool,
    /// Its height, User Defined; none, Variable.
    pub(super) tall: Option<String>,
    rotation: i32,
}

impl TableText {
    fn starter(units: Units) -> (TableText, f64) {
        let (row, height, widths) = if units.imperial() { (6.35, 2.38125, [12.7, 63.5, 22.225]) } else { (6.0, 2.5, [12.0, 65.0, 23.0]) };
        let columns = [Say::Number, Say::Description, Say::Date]
            .into_iter()
            .zip(widths)
            .map(|(say, w)| ColumnText { say, width: format!("{w}"), heading: String::new(), align: Side::Left, hidden: false })
            .collect();
        let table = TableText {
            columns,
            row: format!("{row}"),
            up: true,
            headings: true,
            rows: 10,
            blank: false,
            descending: false,
            tall: None,
            rotation: 0,
        };
        (table, height)
    }

    pub(super) fn of(t: &RevisionTable) -> TableText {
        TableText {
            columns: t
                .columns
                .iter()
                .map(|c| ColumnText {
                    say: c.say,
                    width: expr_text(&c.width),
                    heading: c.heading.clone().unwrap_or_default(),
                    align: c.align,
                    hidden: c.hidden,
                })
                .collect(),
            row: expr_text(&t.row),
            up: t.up,
            headings: t.headings,
            rows: t.rows,
            blank: t.blank,
            descending: t.descending,
            tall: t.tall.as_ref().map(expr_text),
            rotation: t.rotation,
        }
    }

    /// The table with its corner at `at`, its words `height` tall, in text type `text_type`.
    pub(super) fn table(&self, at: [Expr; 2], height: Expr, text_type: Option<String>) -> RevisionTable {
        let column = |c: &ColumnText| Column {
            say: c.say,
            width: text_expr(&c.width),
            heading: (!c.heading.trim().is_empty()).then(|| c.heading.trim().to_string()),
            align: c.align,
            hidden: c.hidden,
        };
        RevisionTable {
            at,
            columns: self.columns.iter().map(column).collect(),
            row: text_expr(&self.row),
            height,
            text_type,
            up: self.up,
            headings: self.headings,
            rows: self.rows,
            blank: self.blank,
            descending: self.descending,
            tall: self.tall.as_deref().map(text_expr),
            rotation: self.rotation,
        }
    }
}

impl FamilyEditor {
    /// A revision table whose corner stands at `at`, selected.
    pub(super) fn place_revision_table(&mut self, at: P2, units: Units) {
        let mut y = SymbolText::blank(Part::Revisions);
        let (table, height) = TableText::starter(units);
        y.centre = [format!("{}", at.0), format!("{}", at.1)];
        y.radius = format!("{height}");
        y.table = Some(table);
        self.symbols.push(y);
        let i = self.symbols.len() - 1;
        self.in_current_text_type(i);
        self.select_symbol(i);
    }

    /// The grip of table `i`'s set height, and the way it grows.
    pub(super) fn table_grip(&self, i: usize) -> Option<(P2, P2)> {
        self.symbols.get(i)?.table.as_ref()?.tall.as_ref()?;
        self.shown_family().ok()?.symbols.get(i)?.revisions.as_ref()?.grip(&self.values())
    }

    /// That grip dragged by `d`: only what of it goes the way the table grows, and never shorter than a row.
    pub(super) fn drag_table(&mut self, i: usize, d: P2) {
        let Some((_, way)) = self.table_grip(i) else { return };
        let values = self.values();
        let Some(table) = self.symbols.get_mut(i).and_then(|y| y.table.as_mut()) else { return };
        let least = worth(&text_expr(&table.row), &values).unwrap_or(1.0);
        let Some(tall) = table.tall.as_mut() else { return };
        // A formula's height is its parameters': the grip leaves it.
        if let Ok(now) = tall.trim().parse::<f64>() {
            *tall = format!("{}", (now + d.0 * way.0 + d.1 * way.1).max(least));
        }
    }
}

/// The width of a column's Width field, and of the small buttons at its row's end.
const WIDTH_FIELD: f32 = 56.0;
const SMALL: f32 = 26.0;
/// What the buttons' frames take past their sizes.
const SLACK: f32 = 4.0;

/// A button showing how a column's words line up, as lines of text do; its menu has the three ways.
fn side_button(ui: &mut Ui, label: &str, side: &mut Side) {
    let sides = [(Side::Left, msg!("Left")), (Side::Center, msg!("Centre")), (Side::Right, msg!("Right"))];
    let shown = sides.iter().find(|(s, _)| s == side).map_or("", |(_, n)| t(n));
    let r = ui.add_sized([SMALL, ui.spacing().interact_size.y], egui::Button::new(""));
    r.widget_info(|| WidgetInfo { current_text_value: Some(shown.to_string()), ..WidgetInfo::labeled(Role::Button, true, label) });
    let area = r.rect.shrink2(egui::vec2(6.0, 0.0));
    for (k, share) in [1.0, 0.55, 0.8].into_iter().enumerate() {
        let (y, long) = (area.center().y + (k as f32 - 1.0) * 4.0, area.width() * share);
        let from = match side {
            Side::Left => area.left(),
            Side::Center => area.center().x - long / 2.0,
            Side::Right => area.right() - long,
        };
        ui.painter().hline(from..=from + long, y, egui::Stroke::new(1.5, crate::style::pal().icon));
    }
    egui::Popup::menu(&r).show(|ui| {
        for (s, name) in sides {
            ui.selectable_value(side, s, t(name));
        }
    });
    r.on_hover_text(shown);
}

/// A button showing an eye, struck through where the column is hidden.
fn hidden_button(ui: &mut Ui, label: &str, hidden: &mut bool) {
    let r = ui.add_sized([SMALL, ui.spacing().interact_size.y], egui::Button::new(""));
    r.widget_info(|| WidgetInfo::selected(Role::CheckBox, true, *hidden, label));
    let (c, stroke) = (r.rect.center(), egui::Stroke::new(1.2, crate::style::pal().icon));
    for side in [-1.0, 1.0] {
        let lid = (0..=8).map(|k| k as f32 / 4.0 - 1.0).map(|x| c + egui::vec2(x * 7.0, side * 4.0 * (1.0 - x * x))).collect();
        ui.painter().add(egui::Shape::line(lid, stroke));
    }
    ui.painter().circle_filled(c, 2.0, stroke.color);
    if *hidden {
        ui.painter().line_segment([c + egui::vec2(-6.0, 5.0), c + egui::vec2(6.0, -5.0)], stroke);
    }
    if r.clicked() {
        *hidden = !*hidden;
    }
    r.on_hover_text(t("Hidden: the table keeps the column and doesn't draw it"));
}

/// A length, in the project's units on paper, and its "=": tied to a parameter, it shows what that comes to. Its field is
/// `label` to a screen reader.
fn length_row(
    ui: &mut Ui,
    units: Units,
    label: &str,
    text: &mut String,
    w: f32,
    links: &mut association::Controls,
    (values, slot, i): (&BTreeMap<String, bimcraft_core::family::Val>, Slot, usize),
) {
    let now = worth(&text_expr(text), values);
    let free = text.trim().parse::<f64>().is_ok_and(f64::is_finite);
    ui.horizontal(|ui| {
        let mut shown = now.map_or_else(|| "?".into(), |x| units.paper(x));
        if free {
            let id = ui.make_persistent_id(("fe-revision-length", label));
            if let Some(x) = typed_field(
                ui,
                id,
                shown,
                w,
                |s: &str| units.parse_paper(s),
                |r| {
                    r.widget_info(|| WidgetInfo::labeled(Role::TextInput, true, label));
                    r
                },
            ) {
                *text = format!("{x}");
            }
        } else {
            ui.add_enabled(false, TextEdit::singleline(&mut shown).desired_width(w));
        }
        links.button(ui, label.to_string(), text, Holds::Length, (Field::Symbol(slot), i));
    });
}

/// Revision table `i`'s Properties.
pub(super) fn properties(ed: &mut FamilyEditor, ui: &mut Ui, i: usize, choices: &StyleChoices, units: Units) {
    let mut links = association::Controls::new(ed);
    let values = ed.values();
    let typed_text = ed.typed_text(i);
    let Some(y) = ed.symbols.get_mut(i) else { return };
    let Some(table) = y.table.as_mut() else { return };
    group(ui, msg!("Constraints"), |ui| {
        let w = crate::adaptive_editor::field_width(ui);
        for (k, label) in [msg!("Corner X"), msg!("Corner Y")].into_iter().enumerate() {
            ui.label(t(label));
            length_row(ui, units, t(label), &mut y.centre[k], w, &mut links, (&values, Slot::Centre(k), i));
            ui.end_row();
        }
        ui.label(t("Grows")).on_hover_text(t("Which way it goes from its corner, which stays, as a sheet gets more revisions"));
        choice(ui, t("Grows").to_string(), &mut table.up, &[(true, msg!("Upward")), (false, msg!("Downward"))], w);
        ui.end_row();
        ui.label(t("Sort by Sequence")).on_hover_text(t("Ascending, the latest is farthest from the headings; descending, next to them"));
        let ways = [(false, msg!("Ascending")), (true, msg!("Descending"))];
        choice(ui, t("Sort by Sequence").to_string(), &mut table.descending, &ways, w);
        ui.end_row();
        ui.label(t("Rotation on Sheet"));
        let turns = [(0, msg!("None")), (90, msg!("90° Counterclockwise")), (-90, msg!("90° Clockwise")), (180, msg!("180°"))];
        choice(ui, t("Rotation on Sheet").to_string(), &mut table.rotation, &turns, w);
        ui.end_row();
        ui.label(t("Row Height"));
        length_row(ui, units, t("Row Height"), &mut table.row, w, &mut links, (&values, Slot::Row, i));
        ui.end_row();
        ui.label(t("Height")).on_hover_text(t("Variable, as tall as its rows; user defined, it shows the latest that fit"));
        let mut set = table.tall.is_some();
        choice(ui, t("Height").to_string(), &mut set, &[(false, msg!("Variable")), (true, msg!("User Defined"))], w);
        ui.end_row();
        if set != table.tall.is_some() {
            // As tall as it can be with the most rows it had.
            let rows = f64::from(table.rows + u32::from(table.headings));
            table.tall = set.then(|| format!("{}", rows * worth(&text_expr(&table.row), &values).unwrap_or(6.0)));
        }
        if let Some(tall) = table.tall.as_mut() {
            ui.label(t("Table Height"));
            length_row(ui, units, t("Table Height"), tall, w, &mut links, (&values, Slot::Tall, i));
        } else {
            let l = ui.label(t("Most Rows"));
            let most = bimcraft_core::family::revision_table::MAX_ROWS;
            ui.add(egui::DragValue::new(&mut table.rows).range(1..=most))
                .labelled_by(l.id)
                .on_hover_text(t("A sheet with more revisions shows the latest"));
        }
        ui.end_row();
        for (label, on) in [(msg!("Headings"), &mut table.headings), (msg!("Blank Rows"), &mut table.blank)] {
            ui.label("");
            ui.checkbox(on, t(label));
            ui.end_row();
        }
    });
    wide_group(ui, msg!("Columns"), |ui| {
        ui.spacing_mut().item_spacing.x = 3.0;
        // Before the first row, so that none makes the next one wider.
        let full = ui.available_width();
        let (mut up, mut gone) = (None, None);
        // The last one drawn stays, and stays drawn.
        let drawn = table.columns.iter().filter(|c| !c.hidden).count();
        for (k, c) in table.columns.iter_mut().enumerate() {
            let name = t(c.say.heading()).to_string();
            let last = drawn == 1 && !c.hidden;
            ui.horizontal(|ui| {
                let mut on = true;
                let tick = ui.add_enabled(!last, egui::Checkbox::without_text(&mut on)).on_hover_text(&name);
                tick.widget_info(|| WidgetInfo::selected(Role::CheckBox, !last, true, &name));
                if tick.changed() {
                    gone = Some(k);
                }
                // The heading takes what the row's other fields leave.
                let rest = tick.rect.width() + WIDTH_FIELD + EQUALS_WIDTH + 3.0 * SMALL + 6.0 * ui.spacing().item_spacing.x + SLACK;
                let label = tf("{} Heading", &[&name]);
                // Its own, or what the column says, as it prints; cleared, it goes back to that once the field is left.
                let key = ui.make_persistent_id(&label);
                let shown = if c.heading.trim().is_empty() { name.clone() } else { c.heading.clone() };
                let mut text = ui.data(|d| d.get_temp::<String>(key)).unwrap_or(shown);
                let edit = TextEdit::singleline(&mut text).hint_text(&name).id_salt(&label);
                let r = ui.add_sized([(full - rest).max(40.0), ui.spacing().interact_size.y], edit);
                r.widget_info(|| WidgetInfo::labeled(Role::TextInput, true, label.as_str()));
                if r.changed() {
                    c.heading = if text.trim() == name { String::new() } else { text.clone() };
                }
                if r.has_focus() {
                    ui.data_mut(|d| d.insert_temp(key, text));
                } else {
                    ui.data_mut(|d| d.remove::<String>(key));
                }
                r.on_hover_text(tf("Heading of the column that says: {}", &[&name]));
                let width = tf("{} Width", &[&name]);
                length_row(ui, units, &width, &mut c.width, WIDTH_FIELD, &mut links, (&values, Slot::Column(k), i));
                side_button(ui, &tf("{} Align", &[&name]), &mut c.align);
                ui.add_enabled_ui(!last, |ui| hidden_button(ui, &tf("Hide {}", &[&name]), &mut c.hidden));
                let before = ui.add_enabled(k > 0, egui::Button::new("↑").min_size(egui::vec2(SMALL, 0.0)));
                let label = tf("Move {} Before", &[&name]);
                before.widget_info(|| WidgetInfo::labeled(Role::Button, k > 0, label.as_str()));
                if before.on_hover_text(t("Before the column above it here")).clicked() {
                    up = Some(k);
                }
            });
        }
        for (say, heading) in Say::ALL {
            if table.columns.iter().any(|c| c.say == say) {
                continue;
            }
            let mut on = false;
            if ui.checkbox(&mut on, t(heading)).changed() {
                table.columns.push(ColumnText { say, width: "25.4".into(), heading: String::new(), align: Side::Left, hidden: false });
            }
        }
        if let Some(k) = up {
            table.columns.swap(k - 1, k);
        }
        if let Some(k) = gone {
            table.columns.remove(k);
        }
    });
    group(ui, msg!("Graphics"), |ui| {
        let w = crate::adaptive_editor::field_width(ui);
        // In one of the family's text types its words are as tall as that says (Edit Type).
        if !typed_text {
            ui.label(t("Text Height"));
            length_row(ui, units, t("Text Height"), &mut y.radius, w, &mut links, (&values, Slot::Radius, i));
            ui.end_row();
        }
        ui.label(t("Line Style"));
        pick_name(ui, ("fe-revision-style", i), t("Line Style").to_string(), &mut y.style, &choices.line_styles, w);
        ui.end_row();
    });
    if links.request.is_some() {
        ed.associating = links.request;
    }
}
