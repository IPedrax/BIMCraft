//! A title block's revision table in its family's document (`family::revision_table`): placed by a click where its corner
//! stands, then its Properties say what its columns are, how wide, and which way it grows. The Family Editor draws it with
//! sample rows; on a sheet it lists that sheet's revisions.
use super::document::group;
use super::extrusion::typed_field;
use super::*;
use crate::adaptive_editor::{Field, Slot, worth};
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
}

impl TableText {
    fn starter(units: Units) -> (TableText, f64) {
        let (row, height, widths) = if units.imperial() { (6.35, 2.38125, [12.7, 63.5, 22.225]) } else { (6.0, 2.5, [12.0, 65.0, 23.0]) };
        let columns = [Say::Number, Say::Description, Say::Date]
            .into_iter()
            .zip(widths)
            .map(|(say, w)| ColumnText { say, width: format!("{w}"), heading: String::new(), align: Side::Left })
            .collect();
        (TableText { columns, row: format!("{row}"), up: true, headings: true, rows: 10, blank: false }, height)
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
                })
                .collect(),
            row: expr_text(&t.row),
            up: t.up,
            headings: t.headings,
            rows: t.rows,
            blank: t.blank,
        }
    }

    /// The table with its corner at `at`, its words `height` tall, in text type `text_type`.
    pub(super) fn table(&self, at: [Expr; 2], height: Expr, text_type: Option<String>) -> RevisionTable {
        let column = |c: &ColumnText| Column {
            say: c.say,
            width: text_expr(&c.width),
            heading: (!c.heading.trim().is_empty()).then(|| c.heading.trim().to_string()),
            align: c.align,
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
        ui.label(t("Grows"));
        choice(
            ui,
            t("Grows").to_string(),
            &mut table.up,
            &[(true, msg!("Up, latest on top")), (false, msg!("Down, latest at the bottom"))],
            w,
        );
        ui.end_row();
        ui.label(t("Row Height"));
        length_row(ui, units, t("Row Height"), &mut table.row, w, &mut links, (&values, Slot::Row, i));
        ui.end_row();
        let l = ui.label(t("Most Rows"));
        let most = bimcraft_core::family::revision_table::MAX_ROWS;
        ui.add(egui::DragValue::new(&mut table.rows).range(1..=most))
            .labelled_by(l.id)
            .on_hover_text(t("A sheet with more revisions shows the latest"));
        ui.end_row();
        for (label, on) in [(msg!("Headings"), &mut table.headings), (msg!("Blank Rows"), &mut table.blank)] {
            ui.label("");
            ui.checkbox(on, t(label));
            ui.end_row();
        }
    });
    group(ui, msg!("Columns"), |ui| {
        let w = crate::adaptive_editor::field_width(ui);
        let mut up = None;
        let mut gone = None;
        let last = table.columns.len() == 1;
        for (k, c) in table.columns.iter_mut().enumerate() {
            let name = t(c.say.heading()).to_string();
            let mut on = true;
            let shown = ui.add_enabled(!last, egui::Checkbox::new(&mut on, &name));
            if shown.changed() {
                gone = Some(k);
            }
            length_row(ui, units, &tf("{} Width", &[&name]), &mut c.width, w, &mut links, (&values, Slot::Column(k), i));
            ui.end_row();
            if k > 0 {
                if ui.small_button(t("Move Before")).on_hover_text(t("Before the column above it here")).clicked() {
                    up = Some(k);
                }
            } else {
                ui.label("");
            }
            ui.horizontal(|ui| {
                let label = tf("{} Heading", &[&name]);
                let edit = TextEdit::singleline(&mut c.heading).hint_text(&name).id_salt(&label);
                let r = ui.add_sized([w * 0.55, ui.spacing().interact_size.y], edit);
                r.widget_info(|| WidgetInfo::labeled(Role::TextInput, true, label.as_str()));
                let sides = [(Side::Left, msg!("Left")), (Side::Center, msg!("Centre")), (Side::Right, msg!("Right"))];
                choice(ui, tf("{} Align", &[&name]), &mut c.align, &sides, w * 0.4);
            });
            ui.end_row();
        }
        for (say, heading) in Say::ALL {
            if table.columns.iter().any(|c| c.say == say) {
                continue;
            }
            let mut on = false;
            if ui.checkbox(&mut on, t(heading)).changed() {
                table.columns.push(ColumnText { say, width: "25.4".into(), heading: String::new(), align: Side::Left });
            }
            ui.end_row();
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
