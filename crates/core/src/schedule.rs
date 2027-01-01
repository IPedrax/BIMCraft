//! Schedules: one row per element of a category, as a schedule view lists them. Its fields are its
//! columns: its category's own, the project parameters for it and, for components, doors and windows, their
//! families' parameters; or calculated, worked out from the others by a formula, as a family's are. Its
//! filters keep the elements every one of them holds for, or any (`matching.rs`); its rows sort by its sort fields in turn
//! (a phase by its place in the project's order, not its name) and, grouped, come together into one
//! row for each set of their values. A multi-category schedule (`MULTI`) lists the elements of several
//! categories, with the fields they share.

use bimcraft_i18n::{msg, ui_msg};
use std::borrow::Cow;

use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::Value;

pub use self::register::columns_of;
use self::rows::Key;
use crate::classification::keynotes;
use crate::commands::{EXACT, Parts, category, element_facts_of};
use crate::family::{self, MAX_FORMULA};
use crate::language::Language;
use crate::model::{Element, Id, MAX_COORD, MAX_TEXT, Model, ParameterKind, Schedule};
use crate::phasing;
use crate::rooms::Rooms;
use crate::texture::Picture;
use crate::units::Units;

pub mod belongs;
pub mod cells;
#[cfg(test)]
mod cells_tests;
pub mod check;
#[cfg(test)]
mod check_tests;
mod depends;
pub mod embed;
pub mod exchange;
#[cfg(test)]
mod exchange_tests;
#[cfg(test)]
mod filters_tests;
pub(crate) mod formula;
#[cfg(test)]
mod formula_tests;
mod late;
pub mod layout;
#[cfg(test)]
mod layout_tests;
mod lists;
#[cfg(test)]
mod lists_tests;
pub mod matching;
#[cfg(test)]
mod matching_tests;
pub mod overrides;
#[cfg(test)]
mod overrides_tests;
pub mod register;
#[cfg(test)]
mod revision_cloud_tests;
pub(crate) mod rows;
pub mod scope;
#[cfg(test)]
mod scope_tests;
pub mod snapshot;
#[cfg(test)]
mod snapshot_tests;
pub(crate) mod styles;
pub mod titles;

/// What a field holds, and so how a schedule shows it and a formula reads it: text, a number, a
/// length (mm), an area (m²), a volume (m³), a power (W), an airflow (m³/h), yes or no (1 or 0 to a formula), or a picture, by
/// its name.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Text,
    #[default]
    Number,
    Length,
    Area,
    Volume,
    YesNo,
    Image,
    /// Watts, shown in kW or Btu/h.
    Power,
    /// Cubic metres per hour, shown in m³/h or cfm.
    Airflow,
}

impl Kind {
    /// Whether its values are numbers a schedule totals, compares and formats.
    pub fn numeric(self) -> bool {
        matches!(self, Kind::Number | Kind::Length | Kind::Area | Kind::Volume | Kind::Power | Kind::Airflow)
    }

    /// Whether its values are shown in a unit, which a field's format may hide.
    pub fn has_units(self) -> bool {
        self.numeric() && self != Kind::Number
    }

    /// Whether it is told in words: a text, or a picture by its name.
    pub fn worded(self) -> bool {
        matches!(self, Kind::Text | Kind::Image)
    }
}

/// The plans a schedule lists what they show of, and nothing else ([`crate::render::shown_in_plan`]); of a keynote legend, the views
/// ([`may_list`]) it lists the notes tagged in.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum VisibleIn {
    /// The plans on the sheet it stands on; everything where it stands on none.
    Sheet(OnSheet),
    /// These plans, wherever it stands.
    Views(Vec<crate::ids::Guid>),
}

/// The word for [`VisibleIn::Sheet`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum OnSheet {
    Sheet,
}

impl VisibleIn {
    pub fn is_sheet(&self) -> bool {
        matches!(self, VisibleIn::Sheet(_))
    }
}

/// The most plans a schedule names to list what they show.
const MAX_VISIBLE_IN: usize = 256;

/// What a schedule's formulas and totals are worked out from.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Calculate {
    /// Its values as they are. A total may differ from the sum of the cells over it in their last place.
    #[default]
    Exact,
    /// The numbers its cells show, so a sheet's totals and formulas can be checked by hand.
    Shown,
}

impl Calculate {
    pub fn is_exact(&self) -> bool {
        *self == Calculate::Exact
    }
}

/// Gives `fields`' formulas the units their bare numbers are in, `units`, where they are new or not as in `old`; one as it
/// was keeps its own, or none.
pub fn settle_units(old: &[Field], fields: &mut [Field], units: reckon::FormulaUnits) {
    for f in fields.iter_mut().filter(|f| f.formula.is_some() && f.units.is_none()) {
        f.units = match old.iter().find(|o| o.name == f.name && o.formula == f.formula) {
            Some(o) => o.units,
            None => Some(units),
        };
    }
}

/// How a column's heading and cells line up in their cells.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Alignment {
    #[default]
    Left,
    Center,
    Right,
}

impl Alignment {
    pub fn is_left(&self) -> bool {
        *self == Alignment::Left
    }
}

/// Whether a column's heading is written across its cell or turned on its side.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum HeadingOrientation {
    #[default]
    Horizontal,
    Vertical,
}

impl HeadingOrientation {
    pub fn is_horizontal(&self) -> bool {
        *self == HeadingOrientation::Horizontal
    }
}

/// How a heading's or title's letters are cased, as typed unless it says.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum TextCase {
    #[default]
    AsTyped,
    Upper,
    Lower,
}

/// Where text sits up and down inside a row taller than it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum VerticalAlignment {
    Top,
    #[default]
    Middle,
    Bottom,
}

/// One zone's own lettering and fill: the text type it is lettered in (its font, size, bold/italic/underline, width
/// factor and colour) and the non-font styling it overrides. Direct font fields kept for old files are ignored.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TextStyle {
    /// The text type of the project this zone is lettered in; none follows the schedule's `text_type`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_type: Option<String>,
    /// Legacy direct font family; ignored in favour of `text_type`. Kept to read old files.
    #[serde(default, skip_serializing)]
    pub font: Option<String>,
    /// Legacy direct size, mm; ignored in favour of `text_type`.
    #[serde(default, skip_serializing)]
    pub size: Option<f64>,
    #[serde(default, skip_serializing)]
    pub bold: Option<bool>,
    #[serde(default, skip_serializing)]
    pub italic: Option<bool>,
    #[serde(default, skip_serializing)]
    pub underline: Option<bool>,
    #[serde(default, skip_serializing)]
    pub width_factor: Option<f64>,
    /// Legacy direct text colour; ignored in favour of `text_type`.
    #[serde(default, skip_serializing)]
    pub color: Option<[u8; 3]>,
    /// The fill behind the zone, on paper; none leaves the paper white.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background: Option<[u8; 3]>,
    /// The zone's horizontal alignment; the zone's default when unset (left, or center for the title).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alignment: Option<Alignment>,
    /// The zone's text orientation; horizontal when unset.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub orientation: Option<HeadingOrientation>,
    /// The zone's vertical alignment within a row taller than its text; middle when unset.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vertical_alignment: Option<VerticalAlignment>,
    /// The zone's letter case; as typed when unset.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub case: Option<TextCase>,
}

impl TextStyle {
    pub fn is_empty(&self) -> bool {
        self.text_type.is_none()
            && self.background.is_none()
            && self.alignment.is_none()
            && self.orientation.is_none()
            && self.vertical_alignment.is_none()
            && self.case.is_none()
    }
}

/// One kind of line of a schedule's table: whether it shows, its pen, its exact width on paper and its colour.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rule {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub visible: Option<bool>,
    /// A line style of the project's: its pen, colour and pattern draw the rule; none falls back to `pen`/`color`, then the
    /// schedule's fallback.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line_style: Option<String>,
    /// Legacy pen, used when no line style is named.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pen: Option<crate::pen::Pen>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub weight_mm: Option<f64>,
    /// Legacy colour, used when no line style is named.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<[u8; 3]>,
}

impl Rule {
    pub fn is_empty(&self) -> bool {
        self == &Rule::default()
    }

    /// Whether the rule draws, the default being yes except where `default` says otherwise.
    pub fn shown(&self, default: bool) -> bool {
        self.visible.unwrap_or(default)
    }
}

/// Whether the title's top, left and right contour lines draw. None keeps the line, true shows it and false leaves
/// it out; the title's contour is independent of the frame below it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TitleEdges {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub top: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub left: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub right: Option<bool>,
}

impl TitleEdges {
    pub fn is_empty(&self) -> bool {
        self.top.is_none() && self.left.is_none() && self.right.is_none()
    }

    pub fn top_shown(&self) -> bool {
        self.top.unwrap_or(true)
    }

    pub fn left_shown(&self) -> bool {
        self.left.unwrap_or(true)
    }

    pub fn right_shown(&self) -> bool {
        self.right.unwrap_or(true)
    }
}

/// Whether each of the body frame's sides draws. None follows `rules.frame.visible`; true shows the side and false
/// leaves it out. The frame's top side is the title's bottom line (`rules.title`), so it has no switch of its own; a
/// legacy `top` is read and ignored.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FrameEdges {
    /// Legacy top side switch; ignored: the frame's top side is the title's bottom line.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub top: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub right: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bottom: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub left: Option<bool>,
}

impl FrameEdges {
    pub fn is_empty(&self) -> bool {
        self.top.is_none() && self.right.is_none() && self.bottom.is_none() && self.left.is_none()
    }

    pub fn right_shown(&self, default: bool) -> bool {
        self.right.unwrap_or(default)
    }

    pub fn bottom_shown(&self, default: bool) -> bool {
        self.bottom.unwrap_or(default)
    }

    pub fn left_shown(&self, default: bool) -> bool {
        self.left.unwrap_or(default)
    }
}

/// The six kinds of line of a schedule's table.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rules {
    /// Its outer frame.
    #[serde(default, skip_serializing_if = "Rule::is_empty")]
    pub frame: Rule,
    /// The line under its title.
    #[serde(default, skip_serializing_if = "Rule::is_empty")]
    pub title: Rule,
    /// The line under its headings.
    #[serde(default, skip_serializing_if = "Rule::is_empty")]
    pub header: Rule,
    /// The lines between its body rows.
    #[serde(default, skip_serializing_if = "Rule::is_empty")]
    pub rows: Rule,
    /// The lines between its columns.
    #[serde(default, skip_serializing_if = "Rule::is_empty")]
    pub columns: Rule,
    /// The line above its totals row.
    #[serde(default, skip_serializing_if = "Rule::is_empty")]
    pub totals: Rule,
    /// Top, left and right lines of the title's contour, styled by `rules.title`.
    #[serde(default, skip_serializing_if = "TitleEdges::is_empty")]
    pub title_edges: TitleEdges,
    /// Right, bottom and left sides of the frame contour around the heading, cells and totals below the title, styled by
    /// `rules.frame` (each overrides `frame.visible`); its top side is the title's bottom line (`title`).
    #[serde(default, skip_serializing_if = "FrameEdges::is_empty")]
    pub frame_edges: FrameEdges,
}

impl Rules {
    pub fn is_empty(&self) -> bool {
        self.frame.is_empty()
            && self.title.is_empty()
            && self.header.is_empty()
            && self.rows.is_empty()
            && self.columns.is_empty()
            && self.totals.is_empty()
            && self.title_edges.is_empty()
            && self.frame_edges.is_empty()
    }
}

/// How a schedule's table is dressed: its four zones' lettering and fills, its title, row heights, padding, striping and
/// lines. Every setting left out keeps the default or follows the schedule's text type.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Appearance {
    #[serde(default, skip_serializing_if = "TextStyle::is_empty")]
    pub title: TextStyle,
    #[serde(default, skip_serializing_if = "TextStyle::is_empty")]
    pub heading: TextStyle,
    #[serde(default, skip_serializing_if = "TextStyle::is_empty")]
    pub cell: TextStyle,
    #[serde(default, skip_serializing_if = "TextStyle::is_empty")]
    pub total: TextStyle,
    /// Column headings' letter case.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub heading_case: Option<TextCase>,
    /// The default orientation of column headings; a field's own heading orientation takes precedence. Horizontal without one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub heading_orientation: Option<HeadingOrientation>,
    /// Where a cell's text sits in a row taller than it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vertical_alignment: Option<VerticalAlignment>,
    /// Wrap heading and cell text to the column's width when the column has its own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wrap: Option<bool>,
    /// Fill of every other body row (the second, fourth…), on paper.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stripe: Option<[u8; 3]>,
    /// Fill of the rows between those (the first, third…).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stripe_other: Option<[u8; 3]>,
    /// Whether the schedule's title is drawn above its table.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title_visible: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title_alignment: Option<Alignment>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title_height_mm: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub heading_height_mm: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub row_height_mm: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub total_height_mm: Option<f64>,
    /// Room either side of a cell's text, and above and below it, mm.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cell_padding_mm: Option<f64>,
    #[serde(default, skip_serializing_if = "Rules::is_empty")]
    pub rules: Rules,
}

impl Appearance {
    pub fn is_empty(&self) -> bool {
        self == &Appearance::default()
    }

    /// Its zone style for `zone`: title, heading, cell or total.
    pub fn zone(&self, zone: Zone) -> &TextStyle {
        match zone {
            Zone::Title => &self.title,
            Zone::Heading => &self.heading,
            Zone::Cell => &self.cell,
            Zone::Total => &self.total,
        }
    }

    pub fn zone_mut(&mut self, zone: Zone) -> &mut TextStyle {
        match zone {
            Zone::Title => &mut self.title,
            Zone::Heading => &mut self.heading,
            Zone::Cell => &mut self.cell,
            Zone::Total => &mut self.total,
        }
    }

    /// The letter case `zone` is drawn in: its own, else the legacy `heading_case` for headings, else as typed.
    pub fn zone_case(&self, zone: Zone) -> TextCase {
        match zone {
            Zone::Title => self.title.case.unwrap_or_default(),
            Zone::Heading => self.heading.case.or(self.heading_case).unwrap_or_default(),
            Zone::Cell => self.cell.case.unwrap_or_default(),
            Zone::Total => self.total.case.or(self.cell.case).unwrap_or_default(),
        }
    }

    /// Whether one of its zones names text type `name`.
    pub fn uses_text_type(&self, name: &str) -> bool {
        [&self.title, &self.heading, &self.cell, &self.total].into_iter().any(|zone| zone.text_type.as_deref() == Some(name))
    }

    /// Whether one of its six rules names line style `name`.
    pub fn uses_line_style(&self, name: &str) -> bool {
        [&self.rules.frame, &self.rules.title, &self.rules.header, &self.rules.rows, &self.rules.columns, &self.rules.totals]
            .into_iter()
            .any(|rule| rule.line_style.as_deref() == Some(name))
    }
}

/// One of the four parts of a schedule's table that have lettering of their own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Zone {
    Title,
    Heading,
    Cell,
    Total,
}

/// A conditional format: a field whose cells hold a value `op` compares with `value` takes these looks. Colours are RGB,
/// and `bold` emboldens the cell's text.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConditionalFormat {
    pub field: String,
    pub op: Op,
    #[serde(default, skip_serializing_if = "Value::is_null")]
    pub value: Value,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_color: Option<[u8; 3]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background: Option<[u8; 3]>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub bold: bool,
    /// The field it is compared with, in place of a value.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<String>,
    /// Whether the whole row takes the looks.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub row: bool,
    /// Where it shows: on sheets or on screen; both when unsaid.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on: Option<overrides::On>,
}

impl ConditionalFormat {
    /// Puts its looks over `look`.
    pub(crate) fn over(&self, look: &mut CellLook) {
        look.text_color = self.text_color.or(look.text_color);
        look.background = self.background.or(look.background);
        look.bold |= self.bold;
    }
}

/// A field's visual formatting, as a named schedule style keeps it: copied between schedules by field name.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FieldStyle {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alignment: Option<Alignment>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub heading_alignment: Option<Alignment>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub heading_orientation: Option<HeadingOrientation>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cell_orientation: Option<HeadingOrientation>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vertical_alignment: Option<VerticalAlignment>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub heading_vertical_alignment: Option<VerticalAlignment>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width_mm: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_type: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub heading_text_type: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cell_text_type: Option<String>,
    #[serde(default, skip_serializing)]
    pub heading_font: Option<String>,
    #[serde(default, skip_serializing)]
    pub cell_font: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub heading_case: Option<TextCase>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cell_case: Option<TextCase>,
    /// A line style of the project's drawing this column's heading borders use; falls back to `border_line_style`, then
    /// the table's rules.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub heading_border_line_style: Option<String>,
    /// A line style of the project's drawing this column's cell (and totals) borders use; falls back to
    /// `border_line_style`, then the table's rules.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cell_border_line_style: Option<String>,
    /// Legacy line style for the whole column's borders (both its heading and its cells): used for either whose own style
    /// is unsaid.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub border_line_style: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub border_pen: Option<crate::pen::Pen>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub border_weight_mm: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prefix: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub suffix: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub format: Option<FieldFormat>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub total_format: Option<FieldFormat>,
}

impl FieldStyle {
    pub fn is_empty(&self) -> bool {
        self == &FieldStyle::default()
    }

    /// Whether it names text type `name`.
    pub fn uses_text_type(&self, name: &str) -> bool {
        [self.text_type.as_deref(), self.heading_text_type.as_deref(), self.cell_text_type.as_deref()].contains(&Some(name))
    }

    /// Whether it names line style `name`.
    pub fn uses_line_style(&self, name: &str) -> bool {
        [self.border_line_style.as_deref(), self.heading_border_line_style.as_deref(), self.cell_border_line_style.as_deref()]
            .contains(&Some(name))
    }
}

/// A named schedule style: a table's appearance, its conditional formats and its fields' visual formatting, kept by the
/// project to dress another schedule alike.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScheduleStyle {
    #[serde(default, skip_serializing_if = "Appearance::is_empty")]
    pub appearance: Appearance,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub conditional: Vec<ConditionalFormat>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub fields: BTreeMap<String, FieldStyle>,
}

impl ScheduleStyle {
    pub fn is_empty(&self) -> bool {
        self.appearance.is_empty() && self.conditional.is_empty() && self.fields.is_empty()
    }

    /// Whether its appearance or a field's formatting names text type `name`.
    pub fn uses_text_type(&self, name: &str) -> bool {
        self.appearance.uses_text_type(name) || self.fields.values().any(|f| f.uses_text_type(name))
    }

    /// Whether its appearance or a field's formatting names line style `name`.
    pub fn uses_line_style(&self, name: &str) -> bool {
        self.appearance.uses_line_style(name) || self.fields.values().any(|f| f.uses_line_style(name))
    }
}

/// The most conditional format rules a schedule has.
pub const MAX_CONDITIONAL: usize = 32;

/// A field's own format: its decimals, whether its cells carry their unit, a thousands separator, and a prefix and suffix
/// around each value. Each left out follows the project's settings (or, for units, the schedule's).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FieldFormat {
    /// Decimal places: 0 to 6, for numbers, lengths, areas and volumes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub decimals: Option<u8>,
    /// Whether the cell shows its unit; none follows the project's setting.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub show_units: Option<bool>,
    /// Whether numbers show a comma every three places before the point.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thousands: Option<bool>,
    /// The unit a length, an area or a volume is shown in, by its name in commands (`m`, `m2`, `ft3`); the project's when unsaid.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unit: Option<String>,
    /// Whether a length reads as window and door tags letter one, in feet and small raised inches: 3⁰, 2¹⁰. In a project in
    /// feet or inches; a metric one's lengths read as they do without it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub feet_inches: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prefix: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub suffix: Option<String>,
}

impl FieldFormat {
    pub fn is_empty(&self) -> bool {
        self == &FieldFormat::default()
    }
}

/// What a grouped schedule shows in a cell whose rows hold several values.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Varies {
    /// The word `<varies>`.
    Varies,
    /// Text of its own.
    Custom(String),
}

/// A schedule's column: one of its category's fields, or, with `formula`, a calculated one of its
/// own.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Field {
    pub name: String,
    /// A formula over the row's other fields, as a family's are.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub formula: Option<String>,
    /// The units a formula's bare numbers are in (`reckon`), which it keeps when the project's change. None, one from
    /// before there were any: its fields are numbers of mm, m² and m³, and what they multiply to is no unit's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub units: Option<reckon::FormulaUnits>,
    /// What a calculated field comes to: a number unless it says.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<Kind>,
    /// Its column's heading, when it isn't its name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub heading: Option<String>,
    /// A heading over its own, which the columns beside it that say the same share.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub over: Option<String>,
    /// Summed in a totals row under the rows, and over each group.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub total: bool,
    /// Averaged (arithmetic mean) in a totals row under the rows, and over each group. Exclusive with `total`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub middle: bool,
    /// The least of its values, over each group and under the rows; with `greatest`, both, as a range. Exclusive with the
    /// two above.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub least: bool,
    /// The greatest of its values, likewise.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub greatest: bool,
    /// A calculated field worked out from the row as it stands, a group's sums and counts among it, rather than from each
    /// element; its formula reads the schedule's other columns and what they add up to (`total(Area)`, `subtotal(Area)`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub of_row: bool,
    /// What its cells say in place of zero, `-` or nothing; zero when unsaid.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub zero: Option<String>,
    /// What its cells say where there is no value; nothing when unsaid.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub empty: Option<String>,
    /// Its cells' alignment; follows the appearance's Cells alignment when unset.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alignment: Option<Alignment>,
    /// Its heading's alignment, where it differs from the cells'; follows the appearance's Heading alignment, then the
    /// cells' alignment, without one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub heading_alignment: Option<Alignment>,
    /// Its heading's orientation; the appearance's Heading orientation without one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub heading_orientation: Option<HeadingOrientation>,
    /// Its cells' orientation; the appearance's Cells orientation without one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cell_orientation: Option<HeadingOrientation>,
    /// Its cells' vertical alignment; follows the appearance's Cells vertical alignment, then the schedule's vertical
    /// alignment, without one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vertical_alignment: Option<VerticalAlignment>,
    /// Its heading's vertical alignment; follows the appearance's Heading then Cells vertical alignment without one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub heading_vertical_alignment: Option<VerticalAlignment>,
    /// Its column's width on paper, mm; fitted to its contents when unset.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width_mm: Option<f64>,
    /// The text type the whole column is lettered in (legacy): its heading and its cells use it unless their own
    /// `heading_text_type`/`cell_text_type` says otherwise.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_type: Option<String>,
    /// The text type this column's heading alone is lettered in; follows `text_type`, then the schedule's text type.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub heading_text_type: Option<String>,
    /// The text type this column's cells (and totals) alone are lettered in; follows `text_type`, then the schedule's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cell_text_type: Option<String>,
    /// Legacy direct font family override; ignored, fonts come from text types only.
    #[serde(default, skip_serializing)]
    pub heading_font: Option<String>,
    /// Legacy direct font family override; ignored, fonts come from text types only.
    #[serde(default, skip_serializing)]
    pub cell_font: Option<String>,
    /// Its heading's letter case; follows the appearance's Heading case when unset.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub heading_case: Option<TextCase>,
    /// Its cells' letter case; follows the appearance's Cells case when unset.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cell_case: Option<TextCase>,
    /// A line style of the project's drawing this column's heading borders use; falls back to `border_line_style`, then
    /// the table's rules.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub heading_border_line_style: Option<String>,
    /// A line style of the project's drawing this column's cell (and totals) borders use; falls back to
    /// `border_line_style`, then the table's rules.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cell_border_line_style: Option<String>,
    /// Legacy line style for the whole column's borders (both its heading and its cells): used for either whose own style
    /// is unsaid.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub border_line_style: Option<String>,
    /// Legacy pen for this column's own borders, used when no border line style is named.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub border_pen: Option<crate::pen::Pen>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub border_weight_mm: Option<f64>,
    /// Text put before and after each non-empty cell of this field (text, numbers and all); none adds nothing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prefix: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub suffix: Option<String>,
    /// Left out of the table on sheets and in its view, while it still filters and sorts it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hidden: bool,
    /// Its own decimals, units and prefix and suffix; none keeps the project's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub format: Option<FieldFormat>,
    /// Its totals' own format, where they differ from its cells'; the cells' without one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub total_format: Option<FieldFormat>,
    /// What its grouped cells say when the rows' values differ; none leaves them empty.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub varies: Option<Varies>,
    /// Of a sheet list's [`register::FIELD`], what heads the column of each revision; its description without one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub register: Option<register::Register>,
}

impl Field {
    /// Whether anything is worked out of its column, over each group and under the rows.
    pub fn reckons(&self) -> bool {
        self.total || self.middle || self.least || self.greatest
    }

    /// Whether the column's heading or cells name text type `name`.
    pub fn uses_text_type(&self, name: &str) -> bool {
        [self.text_type.as_deref(), self.heading_text_type.as_deref(), self.cell_text_type.as_deref()].contains(&Some(name))
    }

    /// Whether one of the column's border settings names line style `name`.
    pub fn uses_line_style(&self, name: &str) -> bool {
        [self.border_line_style.as_deref(), self.heading_border_line_style.as_deref(), self.cell_border_line_style.as_deref()]
            .contains(&Some(name))
    }
}

impl crate::model::Schedule {
    /// Whether its lettering, appearance or a field names text type `name`.
    pub fn uses_text_type(&self, name: &str) -> bool {
        self.text_type.as_deref() == Some(name)
            || self.appearance.uses_text_type(name)
            || self.fields.iter().any(|f| f.uses_text_type(name))
            || self.overrides.iter().any(|o| o.text_type.as_deref() == Some(name))
            || self.title_lines.iter().any(|l| l.text_type.as_deref() == Some(name))
    }

    /// Whether its borders, a rule or a field names line style `name`.
    pub fn uses_line_style(&self, name: &str) -> bool {
        self.border_line_style.as_deref() == Some(name)
            || self.appearance.uses_line_style(name)
            || self.fields.iter().any(|f| f.uses_line_style(name))
            || self.overrides.iter().any(|o| o.border.as_deref() == Some(name))
    }
}

/// How a filter holds a field's value up to its own.
#[derive(Default, Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Op {
    #[default]
    Equals,
    NotEquals,
    Greater,
    GreaterOrEqual,
    Less,
    LessOrEqual,
    Contains,
    NotContains,
    BeginsWith,
    NotBeginsWith,
    EndsWith,
    NotEndsWith,
    HasValue,
    HasNoValue,
    /// From one value to another, both of them in it: its value is `[from, to]`.
    Between,
    NotBetween,
    /// One of the values its list has.
    OneOf,
    NotOneOf,
}

impl Op {
    /// Whether it compares with one value, or with another field.
    pub fn compares(self) -> bool {
        !matches!(self, Op::HasValue | Op::HasNoValue | Op::Between | Op::NotBetween | Op::OneOf | Op::NotOneOf)
    }
}

/// The most values a filter's list has.
pub const MAX_LISTED: usize = 256;
/// The most elements a schedule lists alone.
pub const MAX_ONLY: usize = 20_000;

/// A schedule keeps the elements whose `field` holds `op` to `value`, or to the element's own field `to` (text in any case,
/// unless `match_case`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Filter {
    pub field: String,
    pub op: Op,
    #[serde(default, skip_serializing_if = "Value::is_null")]
    pub value: Value,
    /// The field it is compared with, in place of a value; a schedule's filters alone have it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub match_case: bool,
    /// The group of a schedule's filters it joins (1 to [`MAX_FIELDS`]), none being 0: see [`matching::Match`].
    #[serde(default, skip_serializing_if = "alone", deserialize_with = "matching::group")]
    pub group: u8,
}

/// Whether a filter is in no group.
fn alone(group: &u8) -> bool {
    *group == 0
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Sort {
    pub field: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub descending: bool,
    /// Whether each run of rows that share this field's value, and those of the sort fields before it, starts under a heading
    /// that says it ([`groups`]).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub header: bool,
    /// Whether each such run ends in a row of its totals.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub footer: bool,
    /// Whether its heading and its footer say how many elements it is of.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub count: bool,
    /// Whether its footer leaves out what it is of: its count and its totals alone.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub untitled: bool,
    /// Whether an empty line parts each run of rows from the next.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub blank: bool,
    /// The values that come first, in this order, whichever way it runs; the rest after them as they sort.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub order: Vec<String>,
}

/// The most fields, filters or sort fields a schedule has.
pub const MAX_FIELDS: usize = 64;

/// The most decimal places a field's own format may ask for.
pub const MAX_DECIMALS: u8 = 6;

/// A column of a table: its heading, what its cells hold, and how they are shown.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Column {
    /// The field's name (not its heading), for conditional formats and named styles.
    pub field: String,
    pub heading: String,
    /// The heading it shares with the columns beside it, over its own.
    pub over: Option<String>,
    pub kind: Kind,
    /// The word its heading writes its unit as, where that isn't the unit's own.
    pub unit: Option<String>,
    /// What its cells say in place of zero, and where there is no value.
    pub zero: Option<String>,
    pub empty: Option<String>,
    pub alignment: Alignment,
    pub cell_orientation: HeadingOrientation,
    pub vertical_alignment: VerticalAlignment,
    pub heading_alignment: Alignment,
    pub heading_orientation: HeadingOrientation,
    pub heading_vertical_alignment: VerticalAlignment,
    pub total_alignment: Alignment,
    pub total_orientation: HeadingOrientation,
    pub total_vertical_alignment: VerticalAlignment,
    pub middle: bool,
    pub format: Option<FieldFormat>,
    pub total_format: Option<FieldFormat>,
    pub prefix: Option<String>,
    pub suffix: Option<String>,
    pub total_prefix: Option<String>,
    pub total_suffix: Option<String>,
    pub width_mm: Option<f64>,
    pub heading_text_type: Option<String>,
    pub cell_text_type: Option<String>,
    /// The heading's letter case, already resolved against the appearance.
    pub heading_case: TextCase,
    /// The cells' letter case, already resolved against the appearance.
    pub cell_case: TextCase,
    /// The totals row's letter case for this column, already resolved against the appearance.
    pub total_case: TextCase,
    /// The heading's own border line style, already fallen back to the legacy `border_line_style`.
    pub heading_border_line_style: Option<String>,
    /// The cells' (and totals') own border line style, already fallen back to the legacy `border_line_style`.
    pub cell_border_line_style: Option<String>,
    pub border_line_style: Option<String>,
    pub border_pen: Option<crate::pen::Pen>,
    pub border_weight_mm: Option<f64>,
}

#[derive(Clone, Debug, Default)]
pub struct Table {
    pub columns: Vec<Column>,
    pub rows: Vec<Vec<Value>>,
    /// The elements each row lists: one, or a group's.
    pub ids: Vec<Vec<Id>>,
    /// Its total fields' sums, each under its column, `null` under the rest; none without one.
    pub totals: Option<Vec<Value>>,
    /// Its groups' headings and footers, in the order they stand down the page.
    pub bands: Vec<groups::Band>,
    /// Of a grouped schedule, the values of its sort fields that each row is the group of; empty for any other.
    pub groups: Vec<Vec<Value>>,
}

/// What a table is of: a schedule element, or one every project has, by its category.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) enum TableKey {
    /// A schedule element, by its GUID.
    Element(crate::ids::Guid),
    /// A schedule element that lists only what the plans on its sheet show, on this sheet.
    OnSheet(crate::ids::Guid, crate::ids::Guid),
    /// One every project has, by its category ([`VIEWS`]), while it is not the project's own.
    Builtin(String),
    /// Either, with the columns it hides ([`table_with_hidden`]).
    WithHidden(Box<TableKey>),
    /// Either, as what its checks read of each element ([`check`]).
    Checked(Box<TableKey>),
}

/// The schedules every project has, as views: each one's category, and its name. Each is the
/// project's own once it's placed on a sheet or changed.
pub const VIEWS: [(&str, &str); 8] = [
    ("room", msg!("Room Schedule")),
    ("door", msg!("Door Schedule")),
    ("window", msg!("Window Schedule")),
    ("wall", msg!("Wall Schedule")),
    ("floor", msg!("Floor Schedule")),
    ("level", msg!("Level Schedule")),
    ("sheet", msg!("Sheet List")),
    (crate::revisions::LIST, msg!("Revision Schedule")),
];

/// One of the schedules every project has, by its name (in any of the languages, in any case) or,
/// with no name, its category: its category, and its English name.
pub fn builtin(name: Option<&str>, cat: Option<&str>) -> Option<(&'static str, &'static str)> {
    match (name, cat) {
        (Some(n), _) => {
            let n = n.trim().to_lowercase();
            VIEWS.iter().find(|(_, en)| Language::ALL.iter().any(|l| l.word(en).to_lowercase() == n)).copied()
        }
        (None, Some(cat)) => VIEWS.iter().find(|(c, _)| *c == cat).copied(),
        (None, None) => None,
    }
}

/// The project's own schedule of category `cat` every project has, once it has been made the project's: flagged
/// `standard`, or in a file from before the flag, named the built-in one.
pub fn standard_id(m: &Model, cat: &str) -> Option<Id> {
    m.lookup().rare("schedule").find(|id| match m.elements.get(*id) {
        Some(Element::Schedule(sc)) => {
            sc.graphic.is_none() && sc.category() == cat && (sc.standard || builtin(Some(&sc.name), None).is_some_and(|(of, _)| of == cat))
        }
        _ => false,
    })
}

/// The project's schedule named `name`: one every project has, whatever language or case names it, or that category's
/// standard schedule once it has a name of its own; else the one of that name.
pub fn named(m: &Model, name: &str) -> Option<Id> {
    let twin = builtin(Some(name), None);
    if let Some((cat, _)) = twin
        && let Some(id) = standard_id(m, cat)
    {
        return Some(id);
    }
    m.lookup().rare("schedule").find(|id| match m.elements.get(*id) {
        Some(Element::Schedule(sc)) if sc.graphic.is_some() => false,
        Some(Element::Schedule(sc)) if twin.is_some() => builtin(Some(&sc.name), None) == twin,
        Some(Element::Schedule(sc)) => sc.name == name,
        _ => false,
    })
}

/// The schedule of category `cat` every project has: the project's own once it's made it so, else
/// as every project has it, named in its language.
pub fn standard(m: &Model, cat: &str) -> (Option<Id>, Schedule) {
    let name = VIEWS.iter().find(|(c, _)| *c == cat).map_or("", |(_, n)| *n);
    match standard_id(m, cat).and_then(|id| Some((id, m.elements.get(id)?))) {
        Some((id, Element::Schedule(sc))) => (Some(id), sc.clone()),
        _ => (None, Schedule { name: m.language.word(name).to_string(), of: cat.to_string(), ..Schedule::default() }),
    }
}

/// Where a category's own field comes from: its element's JSON (`element_json`) under a key (a
/// number missing there is 0), its level's name, metres there in mm, a railing's path's length, or
/// 1, to count it.
#[derive(Clone, Copy)]
enum From {
    Key(&'static str),
    /// The id of the element it points at under a key (by GUID in its JSON).
    Ref(&'static str),
    Level,
    /// The level its top is held to; blank where it is held to none.
    TopLevel,
    Metres(&'static str),
    PathLength,
    Count,
    /// A yes or no in the element's JSON under a key (no where it has none).
    Flag(&'static str),
    /// Whether a room has a place, or is only in the schedule.
    Placed,
    /// A value among the element's parameters, under the field's own name (its phases, its design option).
    Param,
    /// A family's value, under a key of its `values`, mm²: an area shown in m².
    FamilyArea(&'static str),
    /// How a door or a window opens, in the project's language.
    Operation,
    /// Its element's category, as elements name theirs: `wall`.
    Category,
    /// What its element is made of: its type's structure layer's material (or its thickest's), a run's type's, or a
    /// family's first material parameter's.
    Material,
    /// The density (kg/m³) of its element's primary material, when set (> 0).
    MaterialDensity,
    /// The structural grade or strength class of its element's primary material, when set.
    MaterialGrade,
    /// Its element's own category's field of the same name, holding the same; for an area, a wall's length by its
    /// height, a door's or a window's width by its height, a roof's plan area.
    Shared,
    /// What its element's JSON holds under a key, and no value where it holds none: a number that may not be there (the
    /// area of a part in conflict) is none, never 0.
    Held(&'static str),
}

type Own = (&'static str, Kind, From);

const ID: Own = ("Id", Kind::Number, From::Key("id"));
const TYPE: Own = ("Type", Kind::Text, From::Key("type"));
const FAMILY: Own = (msg!("Family"), Kind::Text, From::Key("family"));
const LEVEL: Own = ("Level", Kind::Text, From::Level);
const BASE_OFFSET: Own = (msg!("Base Offset"), Kind::Length, From::Key("base_offset"));
const TOP_LEVEL: Own = (msg!("Top Level"), Kind::Text, From::TopLevel);
const TOP_OFFSET: Own = (msg!("Top Offset"), Kind::Length, From::Key("top_offset"));
const AREA: Own = (msg!("Area"), Kind::Area, From::Key("area_m2"));
const OPENINGS_AREA: Own = (msg!("Openings Area"), Kind::Area, From::Key("openings_area_m2"));
const OPENING_AREA: Own = (msg!("Opening Area"), Kind::Area, From::FamilyArea(crate::family::OPENING_AREA));
const PLAN_AREA: Own = (msg!("Plan Area"), Kind::Area, From::Key("plan_area_m2"));
const WIDTH: Own = ("Width", Kind::Length, From::Key("width"));
const HEIGHT: Own = ("Height", Kind::Length, From::Key("height"));
const LENGTH: Own = ("Length", Kind::Length, From::Key("length"));
/// A pipe's, duct's, tray's or conduit's line from joint to joint, where `Length` is between its fittings' connectors.
const CENTRE_LINE_LENGTH: Own = (msg!("Centre Line Length"), Kind::Length, From::Key("centre_line_length"));
/// A pipe's or duct's type's insulation.
const INSULATION_THICKNESS: Own = (ui_msg!("Insulation Thickness"), Kind::Length, From::Key("insulation_thickness"));
const INSULATION_MATERIAL: Own = (ui_msg!("Insulation Material"), Kind::Text, From::Key("insulation_material"));
/// A fitting's (`routing::fitting::described`): its part, its size, its angle and its carrier.
const FITTING: &[Own] = &[
    ID,
    FAMILY,
    TYPE,
    LEVEL,
    (msg!("Part"), Kind::Text, From::Key("part")),
    (msg!("Size"), Kind::Text, From::Key("size")),
    (msg!("Angle"), Kind::Number, From::Key("angle")),
    SYSTEM,
    (msg!("Carrier"), Kind::Text, From::Key("carrier")),
    COUNT,
    PHASE_CREATED,
    PHASE_DEMOLISHED,
    DESIGN_OPTION,
];
/// A hanger's: what it holds; its rod and whether anything holds it up are its family's parameters
/// ([`crate::hangers`]).
const HANGER: &[Own] = &[
    ID,
    FAMILY,
    TYPE,
    LEVEL,
    COUNT,
    ("Host", Kind::Number, From::Ref("host_element")),
    PHASE_CREATED,
    PHASE_DEMOLISHED,
    DESIGN_OPTION,
    ("Elevation from Level", Kind::Length, From::Key("offset")),
];
/// What an irrigation element is in, by its zone's name.
const ZONE: Own = (msg!("Zone"), Kind::Text, From::Key("zone"));
const SPRINKLERS: Own = (msg!("Sprinklers"), Kind::Number, From::Key("sprinklers"));
const FLOW: Own = (msg!("Flow"), Kind::Number, From::Key("flow_l_min"));
const PRECIPITATION: Own = (msg!("Precipitation Rate"), Kind::Number, From::Key("precip_mm_h"));
const VALVE_BOX: Own = (msg!("Valve Box"), Kind::Number, From::Key("box"));
const MASTER_VALVE: Own = (msg!("Master Valve"), Kind::Number, From::Key("master"));
const THICKNESS: Own = ("Thickness", Kind::Length, From::Key("thickness"));
const DEPTH: Own = ("Depth", Kind::Length, From::Key("depth"));
const SYSTEM: Own = (ui_msg!("System"), Kind::Text, From::Key("system"));
const OFFSET: Own = (msg!("Offset"), Kind::Length, From::Key("offset"));
const MARK: Own = ("Mark", Kind::Text, From::Key("mark"));
const OPERATION: Own = (msg!("Operation"), Kind::Text, From::Operation);
const NAME: Own = ("Name", Kind::Text, From::Key("name"));
const HOST: Own = ("Wall", Kind::Number, From::Ref("host"));
const HOST_WALL: Own = ("Wall", Kind::Number, From::Key("host"));
const COUNT: Own = (msg!("Count"), Kind::Number, From::Count);
const PHASE_CREATED: Own = ("Phase Created", Kind::Text, From::Param);
const PHASE_DEMOLISHED: Own = ("Phase Demolished", Kind::Text, From::Param);
const DESIGN_OPTION: Own = ("Design Option", Kind::Text, From::Param);
// A steel member's take-off: its section's name, its area (cm²), its weight per metre (kg/m) and its weight (kg).
const PROFILE: Own = (msg!("Profile"), Kind::Text, From::Key("profile"));
const SECTION_AREA: Own = (msg!("Section Area"), Kind::Number, From::Key("section_area_cm2"));
const WEIGHT_PER_METRE: Own = (msg!("Weight per Metre"), Kind::Number, From::Key("weight_kg_m"));
const WEIGHT: Own = (msg!("Weight"), Kind::Number, From::Key("weight_kg"));
const MATERIAL_DENSITY: Own = (msg!("Material Density"), Kind::Number, From::MaterialDensity);
const MATERIAL_GRADE: Own = (msg!("Material Grade"), Kind::Text, From::MaterialGrade);

/// The room a component stands in (`room_number`, `room_name` in its JSON), as Revit's Room: Number and Room: Name.
const ROOM_NUMBER: Own = (msg!("Room Number"), Kind::Text, From::Key("room_number"));
const ROOM_NAME: Own = (msg!("Room Name"), Kind::Text, From::Key("room_name"));
const VOLUME: Own = (msg!("Volume"), Kind::Volume, From::Key("volume_m3"));
/// A graded toposolid's earthworks against the ground it was graded from (`site::cutfill`).
const CUT: Own = (msg!("Cut"), Kind::Volume, From::Key("cut_m3"));
const FILL: Own = (msg!("Fill"), Kind::Volume, From::Key("fill_m3"));
/// What a toposolid's cutters (floors, walls, foundations) take out of it, and what is brought in under them (`site::excavate`).
const EXCAVATION: Own = (msg!("Excavation"), Kind::Volume, From::Key("excavation_m3"));
const NET_CUT_FILL: Own = (msg!("Net Cut/Fill"), Kind::Volume, From::Key("net_cut_fill_m3"));
/// The formwork a member needs (`quantities`), in m², the weight of the bars it hosts, kg, and that over its volume, kg/m³.
const FORMWORK: Own = (msg!("Formwork Area"), Kind::Area, From::Key("formwork_m2"));
const REBAR_WEIGHT: Own = (msg!("Rebar Weight"), Kind::Number, From::Key("rebar_kg"));
const REBAR_RATIO: Own = (msg!("Rebar Ratio"), Kind::Number, From::Key("rebar_ratio"));
/// Where it stands in the active location's shared coordinates: its point, at its base.
const SHARED_EAST: Own = (msg!("Shared East"), Kind::Length, From::Key("shared_east"));
const SHARED_NORTH: Own = (msg!("Shared North"), Kind::Length, From::Key("shared_north"));
const SHARED_ELEVATION: Own = (msg!("Shared Elevation"), Kind::Length, From::Key("shared_elevation"));

/// A multi-category schedule's category: a row for each element of the categories it lists (`Schedule::categories`),
/// or of every built one (`built`) where it lists none.
pub const MULTI: &str = "multicategory";

/// The fields a multi-category schedule's categories share, and how many it shows unless it chooses.
const SHARED: (&str, usize, &[Own]) = (
    MULTI,
    11,
    &[
        (msg!("Category"), Kind::Text, From::Category),
        FAMILY,
        TYPE,
        LEVEL,
        COUNT,
        ("Width", Kind::Length, From::Shared),
        ("Height", Kind::Length, From::Shared),
        ("Length", Kind::Length, From::Shared),
        ("Thickness", Kind::Length, From::Shared),
        (msg!("Area"), Kind::Area, From::Shared),
        OPENINGS_AREA,
        (msg!("Material"), Kind::Text, From::Material),
        MATERIAL_DENSITY,
        MATERIAL_GRADE,
        WEIGHT,
        ID,
        (crate::type_mark::MARK, Kind::Text, From::Shared),
        NAME,
        PHASE_CREATED,
        PHASE_DEMOLISHED,
        DESIGN_OPTION,
        VOLUME,
        FORMWORK,
        REBAR_WEIGHT,
        REBAR_RATIO,
        (crate::type_mark::COMMENTS, Kind::Text, From::Shared),
        (FROM_LEVEL, Kind::Length, From::Shared),
        (crate::type_mark::TYPE_MARK, Kind::Text, From::Shared),
        (crate::type_mark::TYPE_COMMENTS, Kind::Text, From::Shared),
        (crate::type_mark::DESCRIPTION, Kind::Text, From::Shared),
        (crate::type_mark::MANUFACTURER, Kind::Text, From::Shared),
        (crate::type_mark::MODEL, Kind::Text, From::Shared),
        (crate::type_mark::URL, Kind::Text, From::Shared),
        ("Fire Rating", Kind::Text, From::Shared),
        ("Acoustic Rating", Kind::Text, From::Shared),
    ],
);

/// Each category's own fields, and how many of them, from the first, its schedule shows unless it
/// chooses.
const OWN: &[(&str, usize, &[Own])] = &[
    (
        "area",
        5,
        &[
            // As its set first spelled it, so a name in other capitals is no other row.
            ("Name", Kind::Text, From::Key("spelled")),
            TYPE,
            LEVEL,
            AREA,
            (msg!("Perimeter"), Kind::Length, From::Metres("perimeter_m")),
            (msg!("Area Set"), Kind::Text, From::Key("set")),
            (msg!("Total Group"), Kind::Text, From::Key("group")),
            (msg!("Comments"), Kind::Text, From::Key("comments")),
            COUNT,
            ID,
        ],
    ),
    ("propertyline", 4, &[NAME, LEVEL, AREA, (msg!("Perimeter"), Kind::Length, From::Metres("perimeter_m")), COUNT]),
    (
        "room",
        5,
        &[
            (msg!("Number"), Kind::Text, From::Key("number")),
            NAME,
            LEVEL,
            AREA,
            (msg!("Perimeter"), Kind::Length, From::Metres("perimeter_m")),
            COUNT,
            (msg!("Unbounded Height"), Kind::Length, From::Key("unbounded_height")),
            VOLUME,
            (msg!("Placed"), Kind::YesNo, From::Placed),
            PHASE_CREATED,
            PHASE_DEMOLISHED,
            DESIGN_OPTION,
        ],
    ),
    (
        "door",
        6,
        &[MARK, TYPE, WIDTH, HEIGHT, LEVEL, HOST, OPENING_AREA, FAMILY, OPERATION, COUNT, PHASE_CREATED, PHASE_DEMOLISHED, DESIGN_OPTION],
    ),
    (
        "window",
        7,
        &[
            MARK,
            TYPE,
            WIDTH,
            HEIGHT,
            (msg!("Sill"), Kind::Length, From::Key("sill")),
            LEVEL,
            HOST,
            OPENING_AREA,
            FAMILY,
            OPERATION,
            COUNT,
            PHASE_CREATED,
            PHASE_DEMOLISHED,
            DESIGN_OPTION,
        ],
    ),
    (
        "wall",
        6,
        &[
            ID,
            TYPE,
            LEVEL,
            LENGTH,
            HEIGHT,
            THICKNESS,
            AREA,
            OPENINGS_AREA,
            VOLUME,
            WEIGHT,
            MATERIAL_DENSITY,
            MATERIAL_GRADE,
            COUNT,
            PHASE_CREATED,
            PHASE_DEMOLISHED,
            DESIGN_OPTION,
        ],
    ),
    // A keynote legend: a row for each element whose type has a keynote, grouped by its key.
    (
        keynotes::KEYNOTE,
        2,
        &[
            (keynotes::KEY, Kind::Text, From::Key("key")),
            (keynotes::TEXT, Kind::Text, From::Key("text")),
            (keynotes::GROUP, Kind::Text, From::Key("group")),
            (keynotes::TAGGED, Kind::YesNo, From::Flag("tagged")),
            ("Category", Kind::Text, From::Category),
            TYPE,
            LEVEL,
            COUNT,
        ],
    ),
    ("wallsweep", 6, &[HOST_WALL, PROFILE, TYPE, LEVEL, LENGTH, VOLUME, ID, COUNT]),
    // The project's revisions, a row each in the list's order; on a sheet, that sheet's.
    (
        crate::revisions::LIST,
        3,
        &[
            (msg!("Number"), Kind::Text, From::Key("number")),
            (msg!("Date"), Kind::Text, From::Key("date")),
            (msg!("Description"), Kind::Text, From::Key("description")),
            (msg!("Sequence"), Kind::Number, From::Key("sequence")),
            (ui_msg!("Issued"), Kind::YesNo, From::Flag("issued")),
            (ui_msg!("Issued To"), Kind::Text, From::Key("issued_to")),
            (ui_msg!("Issued By"), Kind::Text, From::Key("issued_by")),
            COUNT,
        ],
    ),
    // A curtain wall's parts have no ids of their own: `host` is its wall, what picking a row selects.
    ("curtainpanel", 5, &[TYPE, WIDTH, HEIGHT, AREA, HOST_WALL, THICKNESS, COUNT]),
    ("mullion", 3, &[TYPE, LENGTH, HOST_WALL, COUNT]),
    // A roof's fascias (Revit's Roofs > Fascias), a row each.
    ("fascia", 4, &[TYPE, LENGTH, MARK, ("Roof", Kind::Number, From::Key("roof")), LEVEL, COUNT]),
    // A roof's gutters (Revit's Roofs > Gutters), a row each.
    ("gutter", 4, &[TYPE, LENGTH, MARK, ("Roof", Kind::Number, From::Key("roof")), LEVEL, COUNT]),
    (
        "truss",
        6,
        &[
            MARK,
            TYPE,
            (msg!("Span"), Kind::Length, From::Key("length")),
            (msg!("Truss Height"), Kind::Length, From::Key("overall_height")),
            (msg!("Plies"), Kind::Number, From::Key("plies")),
            COUNT,
            (msg!("Overhang at Start"), Kind::Length, From::Key("tail_start")),
            (msg!("Overhang at End"), Kind::Length, From::Key("tail_end")),
            (msg!("Heel at Start"), Kind::Length, From::Key("heel_start")),
            (msg!("Heel at End"), Kind::Length, From::Key("heel_end")),
            (msg!("Bearing Height"), Kind::Length, From::Key("bearing")),
            (msg!("Truss Notes"), Kind::Text, From::Key("note")),
            ID,
            LEVEL,
            OFFSET,
            VOLUME,
            WEIGHT,
        ],
    ),
    // Creepers (Planting > Creepers), which the planting schedule lists too, with their plants' values.
    (
        "creeper",
        5,
        &[
            ID,
            TYPE,
            LEVEL,
            AREA,
            COUNT,
            NAME,
            (ui_msg!("Leaves"), Kind::Number, From::Key("count")),
            (ui_msg!("Leaf Density"), Kind::Number, From::Key("density")),
            (ui_msg!("Leaf Size"), Kind::Length, From::Key("leaf_size")),
            PHASE_CREATED,
            PHASE_DEMOLISHED,
            DESIGN_OPTION,
        ],
    ),
    (
        crate::connection::CATEGORY,
        6,
        &[
            ID,
            TYPE,
            (msg!("Kind"), Kind::Text, From::Key("kind")),
            (msg!("Member"), Kind::Number, From::Ref("member")),
            (msg!("Support"), Kind::Number, From::Ref("support")),
            (msg!("Bolts"), Kind::Number, From::Key("bolts")),
            WEIGHT,
            COUNT,
            PHASE_CREATED,
            PHASE_DEMOLISHED,
            DESIGN_OPTION,
        ],
    ),
    ("downspout", 5, &[ID, TYPE, LEVEL, OFFSET, LENGTH, MARK, COUNT, PHASE_CREATED, PHASE_DEMOLISHED, DESIGN_OPTION]),
    (
        "floor",
        5,
        &[
            ID,
            TYPE,
            LEVEL,
            AREA,
            THICKNESS,
            PLAN_AREA,
            OPENINGS_AREA,
            OFFSET,
            COUNT,
            (ui_msg!("Structural"), Kind::YesNo, From::Flag("structural")),
            PHASE_CREATED,
            PHASE_DEMOLISHED,
            DESIGN_OPTION,
            VOLUME,
            WEIGHT,
            MATERIAL_DENSITY,
            MATERIAL_GRADE,
            FORMWORK,
            REBAR_WEIGHT,
            REBAR_RATIO,
        ],
    ),
    (
        "hardscape",
        5,
        &[
            ID,
            TYPE,
            LEVEL,
            AREA,
            THICKNESS,
            PLAN_AREA,
            OPENINGS_AREA,
            OFFSET,
            COUNT,
            (ui_msg!("Structural"), Kind::YesNo, From::Flag("structural")),
            PHASE_CREATED,
            PHASE_DEMOLISHED,
            DESIGN_OPTION,
            VOLUME,
            WEIGHT,
            MATERIAL_DENSITY,
            MATERIAL_GRADE,
            FORMWORK,
            REBAR_WEIGHT,
            REBAR_RATIO,
        ],
    ),
    (
        "ceiling",
        5,
        &[
            ID,
            TYPE,
            LEVEL,
            OFFSET,
            AREA,
            THICKNESS,
            OPENINGS_AREA,
            VOLUME,
            WEIGHT,
            MATERIAL_DENSITY,
            MATERIAL_GRADE,
            COUNT,
            PHASE_CREATED,
            PHASE_DEMOLISHED,
            DESIGN_OPTION,
        ],
    ),
    (
        "soffit",
        5,
        &[ID, TYPE, LEVEL, OFFSET, AREA, THICKNESS, OPENINGS_AREA, VOLUME, COUNT, PHASE_CREATED, PHASE_DEMOLISHED, DESIGN_OPTION],
    ),
    (
        "toposolid",
        5,
        &[
            NAME,
            LEVEL,
            AREA,
            VOLUME,
            THICKNESS,
            COUNT,
            PHASE_CREATED,
            PHASE_DEMOLISHED,
            DESIGN_OPTION,
            CUT,
            FILL,
            NET_CUT_FILL,
            EXCAVATION,
            (msg!("Path Length"), Kind::Length, From::Metres("path_m")),
            (msg!("Curb Length"), Kind::Length, From::Metres("curb_m")),
        ],
    ),
    (
        "toposurface",
        4,
        &[NAME, AREA, (msg!("Points"), Kind::Number, From::Key("points")), (msg!("Source"), Kind::Text, From::Key("source")), COUNT],
    ),
    (
        "roof",
        4,
        &[
            ID,
            TYPE,
            LEVEL,
            (msg!("Slope"), Kind::Number, From::Key("slope")),
            THICKNESS,
            PLAN_AREA,
            AREA,
            OPENINGS_AREA,
            VOLUME,
            WEIGHT,
            MATERIAL_DENSITY,
            MATERIAL_GRADE,
            OFFSET,
            COUNT,
            PHASE_CREATED,
            PHASE_DEMOLISHED,
            DESIGN_OPTION,
        ],
    ),
    (
        "column",
        6,
        &[
            ID,
            TYPE,
            LEVEL,
            WIDTH,
            ("Depth", Kind::Length, From::Key("depth")),
            HEIGHT,
            COUNT,
            FAMILY,
            PHASE_CREATED,
            PHASE_DEMOLISHED,
            DESIGN_OPTION,
            BASE_OFFSET,
            TOP_LEVEL,
            TOP_OFFSET,
            SHARED_EAST,
            SHARED_NORTH,
            SHARED_ELEVATION,
            VOLUME,
            FORMWORK,
            REBAR_WEIGHT,
            REBAR_RATIO,
        ],
    ),
    (
        "structuralcolumn",
        6,
        &[
            ID,
            TYPE,
            LEVEL,
            WIDTH,
            DEPTH,
            HEIGHT,
            COUNT,
            PHASE_CREATED,
            PHASE_DEMOLISHED,
            DESIGN_OPTION,
            PROFILE,
            SECTION_AREA,
            WEIGHT_PER_METRE,
            WEIGHT,
            BASE_OFFSET,
            TOP_LEVEL,
            TOP_OFFSET,
            SHARED_EAST,
            SHARED_NORTH,
            SHARED_ELEVATION,
            VOLUME,
            FORMWORK,
            REBAR_WEIGHT,
            REBAR_RATIO,
        ],
    ),
    (
        "footing",
        6,
        &[
            ID,
            TYPE,
            LEVEL,
            WIDTH,
            DEPTH,
            ("Thickness", Kind::Length, From::Key("height")),
            COUNT,
            PHASE_CREATED,
            PHASE_DEMOLISHED,
            DESIGN_OPTION,
            SHARED_EAST,
            SHARED_NORTH,
            SHARED_ELEVATION,
            VOLUME,
            FORMWORK,
            REBAR_WEIGHT,
            REBAR_RATIO,
        ],
    ),
    (
        "beam",
        6,
        &[
            ID,
            TYPE,
            LEVEL,
            LENGTH,
            WIDTH,
            DEPTH,
            SYSTEM,
            COUNT,
            PHASE_CREATED,
            PHASE_DEMOLISHED,
            DESIGN_OPTION,
            PROFILE,
            SECTION_AREA,
            WEIGHT_PER_METRE,
            WEIGHT,
            MATERIAL_DENSITY,
            MATERIAL_GRADE,
            VOLUME,
            FORMWORK,
            REBAR_WEIGHT,
            REBAR_RATIO,
        ],
    ),
    (
        "rebar",
        7,
        &[
            ID,
            LEVEL,
            ("Grade", Kind::Text, From::Key("grade")),
            ("Diameter", Kind::Length, From::Key("diameter")),
            LENGTH,
            COUNT,
            (msg!("Weight"), Kind::Number, From::Key("weight_kg")),
            (msg!("Host"), Kind::Number, From::Ref("host")),
            ("Layer", Kind::Text, From::Key("layer")),
            MARK,
            (msg!("Host Mark"), Kind::Text, From::Key("host_mark")),
            (msg!("Shape"), Kind::Text, From::Key("shape_label")),
        ],
    ),
    (
        "stripfooting",
        6,
        &[
            ID,
            TYPE,
            LEVEL,
            LENGTH,
            WIDTH,
            DEPTH,
            SYSTEM,
            COUNT,
            PHASE_CREATED,
            PHASE_DEMOLISHED,
            DESIGN_OPTION,
            VOLUME,
            WEIGHT_PER_METRE,
            WEIGHT,
            MATERIAL_DENSITY,
            MATERIAL_GRADE,
            FORMWORK,
            REBAR_WEIGHT,
            REBAR_RATIO,
        ],
    ),
    (
        "pipe",
        6,
        &[
            ID,
            TYPE,
            LEVEL,
            SYSTEM,
            LENGTH,
            ("Diameter", Kind::Length, From::Key("width")),
            COUNT,
            CENTRE_LINE_LENGTH,
            INSULATION_THICKNESS,
            INSULATION_MATERIAL,
            PHASE_CREATED,
            PHASE_DEMOLISHED,
            DESIGN_OPTION,
        ],
    ),
    // An irrigation pipe's: a pipe's, and what a drip line gives and how deep one that follows the ground lies.
    (
        "irrigationpipe",
        6,
        &[
            ID,
            TYPE,
            LEVEL,
            SYSTEM,
            LENGTH,
            ("Diameter", Kind::Length, From::Key("width")),
            COUNT,
            CENTRE_LINE_LENGTH,
            (msg!("Depth"), Kind::Length, From::Key("follow_depth")),
            (msg!("Drip Rate"), Kind::Number, From::Key("drip_l_h_per_m")),
            FLOW,
            SPRINKLERS,
            ZONE,
            PHASE_CREATED,
            PHASE_DEMOLISHED,
            DESIGN_OPTION,
        ],
    ),
    // Sprinklers and irrigation valves: components of their categories, with what the zones say of them (`crate::irrigation::zones`).
    (
        "irrigationsprinkler",
        9,
        &[
            ID,
            FAMILY,
            TYPE,
            ZONE,
            (msg!("Radius"), Kind::Length, From::Key("radius")),
            (msg!("Arc"), Kind::Number, From::Key("arc")),
            FLOW,
            PRECIPITATION,
            COUNT,
            (msg!("Pressure"), Kind::Number, From::Key("pressure_kpa")),
            LEVEL,
            ("Host", Kind::Number, From::Ref("host_element")),
            PHASE_CREATED,
            PHASE_DEMOLISHED,
            DESIGN_OPTION,
        ],
    ),
    (
        "irrigationvalve",
        9,
        &[
            ID,
            FAMILY,
            TYPE,
            ZONE,
            VALVE_BOX,
            MASTER_VALVE,
            SPRINKLERS,
            FLOW,
            COUNT,
            LEVEL,
            ("Host", Kind::Number, From::Ref("host_element")),
            PHASE_CREATED,
            PHASE_DEMOLISHED,
            DESIGN_OPTION,
        ],
    ),
    // A row for each irrigation zone, its valve's (`crate::irrigation::runtime::rows`): what it feeds, wets, needs and how long it runs.
    (
        "irrigationzone",
        9,
        &[
            ZONE,
            (msg!("Valve"), Kind::Number, From::Key("valve")),
            SPRINKLERS,
            (msg!("Drip Length"), Kind::Length, From::Key("drip_mm")),
            FLOW,
            AREA,
            PRECIPITATION,
            (msg!("Water per Week"), Kind::Number, From::Key("need_mm_week")),
            (msg!("Run Time per Week"), Kind::Number, From::Key("minutes_week")),
            (msg!("Water Need Total"), Kind::Number, From::Key("litres_week")),
            VALVE_BOX,
            MASTER_VALVE,
            (msg!("Source"), Kind::Number, From::Key("source")),
            (msg!("Plants"), Kind::Number, From::Key("plants")),
            LEVEL,
            COUNT,
        ],
    ),
    (
        "conduit",
        6,
        &[
            ID,
            TYPE,
            LEVEL,
            SYSTEM,
            LENGTH,
            ("Diameter", Kind::Length, From::Key("width")),
            COUNT,
            CENTRE_LINE_LENGTH,
            PHASE_CREATED,
            PHASE_DEMOLISHED,
            DESIGN_OPTION,
        ],
    ),
    (
        "cabletray",
        7,
        &[ID, TYPE, LEVEL, SYSTEM, LENGTH, WIDTH, DEPTH, COUNT, CENTRE_LINE_LENGTH, PHASE_CREATED, PHASE_DEMOLISHED, DESIGN_OPTION],
    ),
    (
        "duct",
        7,
        &[
            ID,
            TYPE,
            LEVEL,
            SYSTEM,
            LENGTH,
            WIDTH,
            DEPTH,
            COUNT,
            CENTRE_LINE_LENGTH,
            INSULATION_THICKNESS,
            INSULATION_MATERIAL,
            PHASE_CREATED,
            PHASE_DEMOLISHED,
            DESIGN_OPTION,
        ],
    ),
    // The fittings of each carrier, as Revit schedules Pipe Fittings apart from Duct Fittings: components of the carrier's
    // fitting category, by their family's.
    ("pipefitting", 9, FITTING),
    ("ductfitting", 9, FITTING),
    ("cabletrayfitting", 9, FITTING),
    ("conduitfitting", 9, FITTING),
    ("hanger", 6, HANGER),
    (
        "cable",
        6,
        &[
            ID,
            TYPE,
            LEVEL,
            SYSTEM,
            LENGTH,
            ("Diameter", Kind::Length, From::Key("width")),
            COUNT,
            PHASE_CREATED,
            PHASE_DEMOLISHED,
            DESIGN_OPTION,
        ],
    ),
    ("downconductor", 7, &[ID, TYPE, LEVEL, SYSTEM, LENGTH, WIDTH, DEPTH, COUNT, PHASE_CREATED, PHASE_DEMOLISHED, DESIGN_OPTION]),
    ("groundconductor", 7, &[ID, TYPE, LEVEL, SYSTEM, LENGTH, WIDTH, DEPTH, COUNT, PHASE_CREATED, PHASE_DEMOLISHED, DESIGN_OPTION]),
    ("curb", 7, &[ID, TYPE, LEVEL, LENGTH, WIDTH, DEPTH, COUNT, PHASE_CREATED, PHASE_DEMOLISHED, DESIGN_OPTION]),
    (
        "wire",
        6,
        &[
            ID,
            TYPE,
            LEVEL,
            SYSTEM,
            LENGTH,
            ("Diameter", Kind::Length, From::Key("width")),
            COUNT,
            PHASE_CREATED,
            PHASE_DEMOLISHED,
            DESIGN_OPTION,
        ],
    ),
    (
        "circuit",
        6,
        &[
            ("Number", Kind::Number, From::Key("number")),
            NAME,
            ("Panel", Kind::Number, From::Ref("panel")),
            ("Rating", Kind::Number, From::Key("rating_a")),
            ("Poles", Kind::Number, From::Key("poles")),
            ("Load", Kind::Number, From::Key("installed_va")),
            ("Demand Load", Kind::Number, From::Key("demand_va")),
            ("Current", Kind::Number, From::Key("current_a")),
            ("Voltage", Kind::Number, From::Key("voltage_v")),
            ("Classification", Kind::Text, From::Key("classification")),
            COUNT,
        ],
    ),
    // What is planted (`crate::plants::schedule`): a placed plant, or the plants of one type of a planting area, with
    // the plant's values of the database beside its own.
    (
        "planting",
        6,
        &[
            (msg!("Botanical Name"), Kind::Text, From::Key("plant_botanical")),
            (msg!("Common Name"), Kind::Text, From::Key("plant_common")),
            COUNT,
            (msg!("Shown Height"), Kind::Length, From::Key("shown_height")),
            (msg!("Shown Spread"), Kind::Length, From::Key("shown_spread")),
            (msg!("Age"), Kind::Number, From::Key("age")),
            (msg!("Planted Height"), Kind::Length, From::Key("planted_height")),
            FAMILY,
            TYPE,
            LEVEL,
            (msg!("Plant Family"), Kind::Text, From::Key("plant_family")),
            (msg!("Habit"), Kind::Text, From::Key("plant_habit")),
            (msg!("Leaf Retention"), Kind::Text, From::Key("plant_leaf")),
            (msg!("Mature Height"), Kind::Length, From::Key("mature_height")),
            (msg!("Mature Spread"), Kind::Length, From::Key("mature_spread")),
            (msg!("Years to Maturity"), Kind::Number, From::Key("years_to_mature")),
            (msg!("Growth Rate"), Kind::Text, From::Key("plant_growth_rate")),
            (msg!("Water Need"), Kind::Text, From::Key("plant_water_need")),
            (msg!("Water per Week"), Kind::Number, From::Key("plant_water_mm_week")),
            // Litres a week: its plant's millimetres a week over its canopy, or over its share of a planting area.
            (msg!("Water Need Total"), Kind::Number, From::Key("water_l_week")),
            (msg!("Hardiness Zones"), Kind::Text, From::Key("plant_hardiness_zone")),
            (msg!("Minimum Temperature"), Kind::Number, From::Key("plant_min_temp_c")),
            (msg!("Light"), Kind::Text, From::Key("plant_light")),
            (msg!("Soil"), Kind::Text, From::Key("plant_soil")),
            (msg!("Soil pH"), Kind::Text, From::Key("plant_ph")),
            (msg!("Foliage Colour"), Kind::Text, From::Key("plant_foliage_color")),
            (msg!("Flower Colour"), Kind::Text, From::Key("plant_flower_color")),
            (msg!("Bloom Months"), Kind::Text, From::Key("plant_bloom")),
            (msg!("Uses"), Kind::Text, From::Key("plant_uses")),
            (msg!("Native Regions"), Kind::Text, From::Key("plant_native")),
            (msg!("Toxic to Pets"), Kind::Text, From::Key("plant_toxic_pets")),
            (msg!("Invasive In"), Kind::Text, From::Key("plant_invasive")),
            (msg!("Database Source"), Kind::Text, From::Key("plant_source")),
            // A planting area's: the ground its plants of this type take, their share of its plants, and how thick they stand.
            AREA,
            (msg!("Share"), Kind::Number, From::Key("share")),
            (msg!("Density"), Kind::Number, From::Key("density")),
            PHASE_CREATED,
            PHASE_DEMOLISHED,
            DESIGN_OPTION,
            ("Host", Kind::Number, From::Ref("host_element")),
        ],
    ),
    (
        "component",
        4,
        &[
            FAMILY,
            TYPE,
            LEVEL,
            COUNT,
            PHASE_CREATED,
            PHASE_DEMOLISHED,
            DESIGN_OPTION,
            ROOM_NUMBER,
            ROOM_NAME,
            // Its height over its level (its Schedule Level, for one on a plane), what it is on, and how far off that.
            ("Elevation from Level", Kind::Length, From::Key("offset")),
            ("Work Plane", Kind::Text, From::Key("work_plane")),
            ("Offset from Host", Kind::Length, From::Key("offset_from_host")),
            ("Host", Kind::Number, From::Ref("host_element")),
            // A distribution board's, by the names of Revit's parameters.
            ("Distribution System", Kind::Text, From::Key("distribution_system")),
            ("Mains", Kind::Number, From::Key("mains")),
            ("Max #1 Pole Breakers", Kind::Number, From::Key("slots")),
            ("Supply From", Kind::Number, From::Ref("supply_from")),
            SHARED_EAST,
            SHARED_NORTH,
            SHARED_ELEVATION,
        ],
    ),
    (
        "stair",
        7,
        &[
            ID,
            LEVEL,
            WIDTH,
            HEIGHT,
            (msg!("Risers"), Kind::Number, From::Key("risers")),
            (msg!("Riser Height"), Kind::Length, From::Key("riser_height")),
            (msg!("Tread"), Kind::Length, From::Key("tread")),
            LENGTH,
            COUNT,
            PHASE_CREATED,
            PHASE_DEMOLISHED,
            DESIGN_OPTION,
        ],
    ),
    (
        "ramp",
        6,
        &[
            ID,
            LEVEL,
            WIDTH,
            HEIGHT,
            LENGTH,
            ("Slope", Kind::Number, From::Key("slope")),
            COUNT,
            PHASE_CREATED,
            PHASE_DEMOLISHED,
            DESIGN_OPTION,
        ],
    ),
    (
        "railing",
        5,
        &[ID, TYPE, LEVEL, ("Length", Kind::Length, From::PathLength), HEIGHT, COUNT, PHASE_CREATED, PHASE_DEMOLISHED, DESIGN_OPTION],
    ),
    (
        "mass",
        5,
        &[
            NAME,
            LEVEL,
            HEIGHT,
            AREA,
            VOLUME,
            (msg!("Gross Floor Area"), Kind::Area, From::Key("gross_floor_area_m2")),
            COUNT,
            PHASE_CREATED,
            PHASE_DEMOLISHED,
            DESIGN_OPTION,
        ],
    ),
    // A row for each level a mass crosses (`sources`): its floor area there, and the volume from there up to the next.
    (
        "massfloor",
        5,
        &[("Mass", Kind::Text, From::Key("mass")), LEVEL, AREA, ("Perimeter", Kind::Length, From::Metres("perimeter_m")), VOLUME, COUNT],
    ),
    // A row for each storey each stair climbs (`stairs::numbers::rows`).
    (
        "stairstorey",
        9,
        &[
            (msg!("Stair"), Kind::Text, From::Key("mark")),
            LEVEL,
            TOP_LEVEL,
            WIDTH,
            HEIGHT,
            (msg!("Risers"), Kind::Number, From::Key("risers")),
            (msg!("Riser Height"), Kind::Length, From::Key("riser_height")),
            (msg!("Treads"), Kind::Number, From::Key("treads")),
            (msg!("Tread"), Kind::Length, From::Key("tread")),
            (msg!("Landings"), Kind::Number, From::Key("landings")),
            TYPE,
            ID,
            COUNT,
            PHASE_CREATED,
            PHASE_DEMOLISHED,
            DESIGN_OPTION,
        ],
    ),
    // A row for each member of each framed wall, floor and roof (`sources`): grouped by Role, Section and Length with Count,
    // the cut list.
    (
        "framingmember",
        10,
        &[
            (msg!("Host"), Kind::Number, From::Ref("host")),
            (msg!("Host Type"), Kind::Text, From::Key("host_type")),
            (msg!("Framing Type"), Kind::Text, From::Key("framing_type")),
            (msg!("Role"), Kind::Text, From::Key("role")),
            (msg!("Section"), Kind::Text, From::Key("section")),
            LENGTH,
            (msg!("Stock Length"), Kind::Length, From::Key("stock")),
            LEVEL,
            (msg!("Key"), Kind::Text, From::Key("key")),
            COUNT,
            PHASE_CREATED,
            PHASE_DEMOLISHED,
            DESIGN_OPTION,
            // What a framing plan and a header schedule call it: its size as named (`2x10`), species, grade, plies and mark,
            // and a header's opening and its length (Revit's framing schedules say Length; Length here is every member's cut length).
            (msg!("Size"), Kind::Text, From::Key("size")),
            (msg!("Species"), Kind::Text, From::Key("species")),
            (msg!("Grade"), Kind::Text, From::Key("grade")),
            (msg!("Plies"), Kind::Number, From::Key("plies")),
            (msg!("Mark"), Kind::Text, From::Key("mark")),
            (msg!("Opening"), Kind::Text, From::Key("opening")),
            (msg!("Header Length"), Kind::Length, From::Key("width")),
        ],
    ),
    (
        "structuralframing",
        10,
        &[
            (msg!("Host"), Kind::Number, From::Ref("host")),
            (msg!("Host Type"), Kind::Text, From::Key("host_type")),
            SYSTEM,
            (msg!("Role"), Kind::Text, From::Key("role")),
            (msg!("Section"), Kind::Text, From::Key("section")),
            LENGTH,
            (msg!("Volume"), Kind::Number, From::Key("volume_m3")),
            (msg!("Mass"), Kind::Number, From::Key("mass_kg")),
            (msg!("Key"), Kind::Text, From::Key("key")),
            LEVEL,
            COUNT,
        ],
    ),
    (
        "level",
        2,
        &[
            ("Elevation", Kind::Length, From::Key("elevation_shown")),
            NAME,
            COUNT,
            (msg!("Building Story"), Kind::YesNo, From::Flag("building_story")),
        ],
    ),
    // A sheet's built-in parameters (`model::SHEET_FIELDS`), its Scale its views' or its override, and its sheet type's title
    // block. Its Revision is the last of its revisions, or the text typed for it where it has none (`Model::sheet_revision`).
    (
        "sheet",
        2,
        &[
            ("Number", Kind::Text, From::Key("number")),
            NAME,
            TYPE,
            (msg!("Scale"), Kind::Text, From::Key("scale")),
            (msg!("Created By"), Kind::Text, From::Key("created_by")),
            (msg!("Approved By"), Kind::Text, From::Key("approved_by")),
            (msg!("Revision"), Kind::Text, From::Key("revision")),
            (msg!("Date"), Kind::Text, From::Key("date")),
            (msg!("Scale Override"), Kind::Text, From::Key("scale_override")),
            // The last of its revisions, as a title block's labels name it.
            ("Current Revision", Kind::Text, From::Key("current_revision")),
            ("Current Revision Date", Kind::Text, From::Key("current_revision_date")),
            ("Current Revision Description", Kind::Text, From::Key("current_revision_description")),
            ("Current Revision Issued To", Kind::Text, From::Key("current_revision_issued_to")),
            ("Current Revision Issued By", Kind::Text, From::Key("current_revision_issued_by")),
            // A column for each of the project's revisions.
            (register::FIELD, Kind::Text, From::Key("revision_register")),
            // Its sheet type's, read only: `Family: Type`, or nothing.
            (msg!("Title Block"), Kind::Text, From::Key("title_block")),
            // How many views and schedules stand on it.
            (msg!("Views"), Kind::Number, From::Key("views")),
            COUNT,
        ],
    ),
    // A row for each view, and one for each layer and each framing of a wall, a floor, a roof or a ceiling (`lists`).
    (
        "view",
        5,
        &[
            (msg!("View Name"), Kind::Text, From::Key("name")),
            (msg!("View Type"), Kind::Text, From::Key("kind")),
            (msg!("View Scale"), Kind::Text, From::Key("scale_text")),
            (msg!("Sheet Number"), Kind::Text, From::Key("sheet_number")),
            (msg!("Sheet Name"), Kind::Text, From::Key("sheet_name")),
            (msg!("Detail Number"), Kind::Text, From::Key("detail_number")),
            (msg!("Associated Level"), Kind::Text, From::Key("level_name")),
            (msg!("Detail Level"), Kind::Text, From::Key("detail_text")),
            (msg!("View Template"), Kind::Text, From::Key("template")),
            COUNT,
        ],
    ),
    (
        "materiallayer",
        8,
        &[
            (msg!("Material"), Kind::Text, From::Key("material")),
            (msg!("Category"), Kind::Text, From::Category),
            TYPE,
            (msg!("Function"), Kind::Text, From::Key("function")),
            THICKNESS,
            AREA,
            VOLUME,
            (msg!("Mass"), Kind::Number, From::Key("mass_kg")),
            LEVEL,
            (msg!("Density"), Kind::Number, From::Key("density")),
            COUNT,
            PHASE_CREATED,
            PHASE_DEMOLISHED,
            DESIGN_OPTION,
        ],
    ),
    // The symbols of annotation families placed on views and sheets.
    ("annotation", 2, &[TYPE, COUNT, FAMILY]),
    // The revision clouds of the project's own views and sheets, never a linked model's.
    (
        crate::revisions::CLOUD,
        4,
        &[
            (ui_msg!("Revision"), Kind::Text, From::Key("revision_number")),
            (ui_msg!("Revision Description"), Kind::Text, From::Key("revision_description")),
            (msg!("Sheet Number"), Kind::Text, From::Key("sheet_number")),
            (msg!("Comments"), Kind::Text, From::Key("comments")),
            (ui_msg!("Revision Date"), Kind::Text, From::Key("revision_date")),
            (ui_msg!("Issued To"), Kind::Text, From::Key("issued_to")),
            (ui_msg!("Issued By"), Kind::Text, From::Key("issued_by")),
            (ui_msg!("Show"), Kind::Text, From::Key("show")),
            MARK,
            (msg!("Sheet Name"), Kind::Text, From::Key("sheet_name")),
            (msg!("View Name"), Kind::Text, From::Key("view_name")),
            ("Line Style", Kind::Text, From::Key("style")),
            LENGTH,
            ID,
            COUNT,
        ],
    ),
    // A part of a building element ([`crate::parts`]): what it is of its host now, what it measures, and its conflict.
    (
        "part",
        11,
        &[
            ID,
            (msg!("Host"), Kind::Number, From::Ref("host")),
            (msg!("Host Category"), Kind::Text, From::Key("host_category")),
            (msg!("Host Type"), Kind::Text, From::Key("host_type")),
            LEVEL,
            (msg!("Layer"), Kind::Number, From::Held("layer")),
            (msg!("Function"), Kind::Text, From::Key("function")),
            (msg!("Material"), Kind::Text, From::Key("material")),
            ("Thickness", Kind::Length, From::Held("thickness")),
            (msg!("Net Area"), Kind::Area, From::Held("area_m2")),
            (msg!("Net Volume"), Kind::Volume, From::Held("volume_m3")),
            (msg!("Mass"), Kind::Number, From::Held("mass_kg")),
            (msg!("Excluded"), Kind::YesNo, From::Flag("excluded")),
            (msg!("Conflict"), Kind::Text, From::Key("conflict")),
            COUNT,
            PHASE_CREATED,
            PHASE_DEMOLISHED,
            DESIGN_OPTION,
        ],
    ),
];

/// The fields of what schedules aren't of: annotation and views, what Filter on a selection goes by
/// (`selection::common`) and a tag may show. Each one's count is 0: no schedule shows them.
const MORE: &[(&str, usize, &[Own])] = &[
    ("line", 0, &[("Line Style", Kind::Text, From::Key("style")), LENGTH]),
    ("region", 0, &[TYPE, ("Line Style", Kind::Text, From::Key("line_style"))]),
    ("detailgroup", 0, &[TYPE]),
    ("repeatingdetail", 0, &[TYPE, LENGTH]),
    ("text", 0, &[("Text", Kind::Text, From::Key("text"))]),
    ("tag", 0, &[("Text", Kind::Text, From::Key("text"))]),
    ("dimension", 0, &[("Kind", Kind::Text, From::Key("kind"))]),
    ("grid", 0, &[NAME]),
    ("section", 0, &[NAME]),
    ("elevation", 0, &[NAME]),
    ("viewport", 0, &[(ui_msg!("Title"), Kind::Text, From::Key("title"))]),
];

/// The categories schedules are of, as `OWN` lists them.
pub fn categories() -> Vec<&'static str> {
    OWN.iter().map(|(c, _, _)| *c).collect()
}

/// The categories view filters pick from: those schedules are of, but the lists of views, of materials and of annotation symbols.
pub fn filtered() -> Vec<&'static str> {
    categories().into_iter().filter(|c| *c != "annotation" && !lists::LISTS.contains(c)).collect()
}

/// Every category with fields: schedules' own, then what schedules aren't of (`MORE`).
pub fn all_categories() -> Vec<&'static str> {
    categories().into_iter().chain(MORE.iter().map(|(c, _, _)| *c)).collect()
}

/// The categories a multi-category schedule lists where it names none: what's built, not rooms, levels, masses
/// and sheets, nor parts, which would be counted beside what they are parts of.
pub fn built() -> Vec<&'static str> {
    categories()
        .into_iter()
        .filter(|c| {
            !matches!(
                *c,
                "room"
                    | "area"
                    | "level"
                    | "mass"
                    | "massfloor"
                    | "stairstorey"
                    | "framingmember"
                    | "wallsweep"
                    | "fascia"
                    | "gutter"
                    | "propertyline"
                    | "planting"
                    | "irrigationzone"
                    | "sheet"
                    | "view"
                    | "materiallayer"
                    | "annotation"
                    | "part"
                    | "keynote"
                    | crate::revisions::LIST
                    | crate::revisions::CLOUD
            )
        })
        .collect()
}

/// The categories multi-category schedule `sc` lists, as elements name theirs.
pub fn listed(sc: &Schedule) -> Vec<String> {
    if sc.categories.is_empty() {
        built().into_iter().map(String::from).collect()
    } else {
        sc.categories.iter().map(|c| category(c)).collect()
    }
}

fn own(cat: &str) -> (usize, &'static [Own]) {
    OWN.iter().chain(MORE).chain(std::iter::once(&SHARED)).find(|(c, _, _)| *c == cat).map_or((0, &[][..]), |(_, n, f)| (*n, *f))
}

/// Whether `name` is one of category `cat`'s own fields.
pub fn own_field(cat: &str, name: &str) -> bool {
    own(cat).1.iter().any(|(n, _, _)| *n == name)
}

/// How high a door's or a window's head stands over its level: its wall's base, its sill and its height. Worked out, and not
/// one of the category's own fields (`OWN`), so a project, a family or a schedule that already has a value of the name keeps
/// it, and it is what the field reads.
pub const HEAD_HEIGHT: &str = msg!("Head Height");

/// Whether `name` is a door's or a window's head height, and not a project parameter of the name.
pub(crate) fn head_height(m: &Model, cat: &str, name: &str) -> bool {
    matches!(cat, "door" | "window")
        && name == HEAD_HEIGHT
        && !m.parameters.get(name).is_some_and(|p| p.categories.iter().any(|c| c == cat))
}

/// How much of each finish a room takes, at its walls' faces, less its doors and windows ([`crate::rooms::finishes`]): each
/// field with what it holds and its key in the room's JSON. Worked out, and given way to by what a project already has of the
/// name, as Head Height is.
const FINISHES: [(&str, Kind, &str); 4] = [
    (msg!("Floor Finish Area"), Kind::Area, "floor_finish_area_m2"),
    (msg!("Base Length"), Kind::Length, "base_length_m"),
    (msg!("Wall Finish Area"), Kind::Area, "wall_finish_area_m2"),
    (msg!("Ceiling Finish Area"), Kind::Area, "ceiling_finish_area_m2"),
];

/// Which of a room's finishes' quantities `name` is, where it is one and not a project parameter of the name.
fn finish(m: &Model, cat: &str, name: &str) -> Option<&'static (&'static str, Kind, &'static str)> {
    let found = FINISHES.iter().find(|(n, _, _)| cat == "room" && *n == name)?;
    (!m.parameters.get(name).is_some_and(|p| p.categories.iter().any(|c| c == cat))).then_some(found)
}

/// Whether one of `names` is a finish's quantity ([`FINISHES`]), which costs a look at the walls round every room.
fn of_finishes<'a>(mut names: impl Iterator<Item = &'a str>) -> bool {
    names.any(|name| FINISHES.iter().any(|(n, _, _)| *n == name))
}

/// How high a thing is over the level it is on (`Model::elevation_from_level`). Worked out, and given way to by what a project
/// already has of the name, as Head Height is.
pub const FROM_LEVEL: &str = msg!("Elevation from Level");

/// The categories it is a field of beside components, whose own field it is.
const OVER_LEVEL: [&str; 50] = [
    "propertyline",
    "room",
    "door",
    "window",
    "wall",
    "wallsweep",
    "curtainpanel",
    "mullion",
    "fascia",
    "gutter",
    "downspout",
    "creeper",
    "soffit",
    "floor",
    "hardscape",
    "ceiling",
    "toposolid",
    "toposurface",
    "roof",
    "column",
    "structuralcolumn",
    "footing",
    "beam",
    "connection",
    "stripfooting",
    "pipe",
    "conduit",
    "cabletray",
    "duct",
    "pipefitting",
    "ductfitting",
    "cabletrayfitting",
    "conduitfitting",
    "irrigationpipe",
    "irrigationsprinkler",
    "irrigationvalve",
    "cable",
    "downconductor",
    "groundconductor",
    "curb",
    "wire",
    "circuit",
    "planting",
    "stair",
    "ramp",
    "railing",
    "mass",
    "structuralframing",
    "part",
    "truss",
];

/// The categories that are on a level by their host or their height, and had no field for it.
const LEVEL_WORKED_OUT: [&str; 5] = ["curtainpanel", "mullion", "toposurface", "circuit", "connection"];

/// Whether `name` is how high an element of `cat` is over its level, and not a project parameter of the name.
fn over_level(m: &Model, cat: &str, name: &str) -> bool {
    name == FROM_LEVEL && OVER_LEVEL.contains(&cat) && !m.parameters.get(name).is_some_and(|p| p.categories.iter().any(|c| c == cat))
}

/// Whether `name` is a field every element of `cat` has worked out for it, or a mark or comments nothing has yet.
pub(crate) fn worked_out(m: &Model, cat: &str, name: &str) -> bool {
    over_level(m, cat, name)
        || head_height(m, cat, name)
        || finish(m, cat, name).is_some()
        || crate::type_mark::unset(m, cat, name)
        || name == "Level" && LEVEL_WORKED_OUT.contains(&cat)
}

/// What a schedule's column of a parameter of `kind` holds.
pub(crate) fn held(kind: ParameterKind) -> Kind {
    match kind {
        ParameterKind::Text | ParameterKind::Key => Kind::Text,
        ParameterKind::Number | ParameterKind::Integer | ParameterKind::Angle => Kind::Number,
        ParameterKind::Volume => Kind::Volume,
        ParameterKind::Length => Kind::Length,
        ParameterKind::Area => Kind::Area,
        ParameterKind::YesNo => Kind::YesNo,
        ParameterKind::Image => Kind::Image,
    }
}

/// What a field of a family's parameter of `kind` holds.
pub(crate) fn of_family(kind: family::Kind) -> Kind {
    match kind {
        family::Kind::Length => Kind::Length,
        // A price is a number here, so a schedule sorts and totals it.
        family::Kind::Number | family::Kind::Angle | family::Kind::Integer | family::Kind::Currency => Kind::Number,
        family::Kind::Volume => Kind::Volume,
        family::Kind::Power => Kind::Power,
        family::Kind::Airflow => Kind::Airflow,
        family::Kind::Area => Kind::Area,
        family::Kind::YesNo => Kind::YesNo,
        family::Kind::Material
        | family::Kind::Text
        | family::Kind::MultilineText
        | family::Kind::Image
        | family::Kind::Url
        | family::Kind::FamilyType => Kind::Text,
    }
}

/// The families whose parameters are fields of category `cat`: any for components, those of columns for
/// columns, of hangers for hangers, of doors for doors and of windows for windows.
fn families<'a>(m: &'a Model, cat: &'a str) -> impl Iterator<Item = &'a family::Family> + 'a {
    m.families.values().filter(move |f| match cat {
        "component" => true,
        "column" => f.category == family::Category::Column,
        "hanger" => f.category == family::Category::Hanger,
        "door" => f.category == family::Category::Door,
        "window" => f.category == family::Category::Window,
        _ => false,
    })
}

/// Whether a calculated field of a schedule of `cat` can't be called `name`, a field of the category. What a door's or a
/// window's families say, its head height, how high a thing is over its level and a mark or comments nothing has yet give way to a calculated field of the name: a family is brought into a project
/// after its schedules are made.
fn taken(m: &Model, cat: &str, name: &str) -> bool {
    if crate::key_tables::look(m, cat, name).is_some() {
        return true;
    }
    // Fields a multi-category schedule didn't have at first: a calculated one of the name stays.
    if cat == MULTI && name != crate::type_mark::MARK && (name == FROM_LEVEL || crate::type_mark::named(m, name).is_some()) {
        return false;
    }
    !(matches!(cat, "door" | "window")
        || crate::type_mark::unset(m, cat, name)
        || over_level(m, cat, name)
        || name == "Level" && LEVEL_WORKED_OUT.contains(&cat))
        || own_field(cat, name)
        || m.parameters.get(name).is_some_and(|p| p.categories.iter().any(|c| c == cat))
}

/// Every field schedule `sc` names: its columns', its filters', its sort's and its checks', and those its formulas read.
fn read_by(sc: &Schedule) -> BTreeSet<String> {
    let formulas = sc.fields.iter().filter_map(|f| f.formula.as_deref()).chain(sc.checks.iter().filter_map(|c| c.formula.as_deref()));
    let read = formulas.flat_map(|t| formula::names(t).unwrap_or_default());
    let own = sc
        .fields
        .iter()
        .map(|f| &f.name)
        .chain(sc.sort.iter().map(|x| &x.field))
        .chain(sc.filters.iter().flat_map(|f| std::iter::once(&f.field).chain(&f.to)));
    let more = sc.conditional.iter().map(|c| &c.field).chain(sc.checks.iter().map(|c| &c.field));
    own.chain(more).cloned().chain(read).collect()
}

/// The fields there are for schedule `sc` of category `cat`: its category's, and those it names of what its elements belong to
/// ([`belongs`]).
pub fn fields_for(m: &Model, cat: &str, sc: &Schedule) -> Vec<(String, Kind)> {
    let read = read_by(sc);
    let mut out = fields(m, cat);
    if read.contains(ROW_NUMBER) && !out.iter().any(|(n, _)| n == ROW_NUMBER) {
        out.push((ROW_NUMBER.to_string(), Kind::Number));
    }
    belongs::with(m, cat, out, read)
}

/// The field that numbers a schedule's rows from 1, as they stand; no element's own.
pub const ROW_NUMBER: &str = msg!("Row Number");

/// Whether `f` is the number of a row, in a schedule of `cat`.
fn numbers_rows(m: &Model, cat: &str, f: &Field) -> bool {
    f.formula.is_none() && f.name == ROW_NUMBER && !fields(m, cat).iter().any(|(n, _)| n == ROW_NUMBER)
}

/// Category `cat`'s fields, each once, with what it holds: its own, then the project parameters
/// for it and, for components, doors and windows, the parameters of their families.
pub fn fields(m: &Model, cat: &str) -> Vec<(String, Kind)> {
    // A material's own, which a tag of it says.
    if cat == crate::materials::CATEGORY {
        let built_in = crate::materials::BUILT_IN.iter().map(|(n, k, _)| (n.to_string(), held(*k)));
        let project = m.parameters.iter().filter(|(_, p)| p.categories.iter().any(|c| c == cat)).map(|(n, p)| (n.clone(), held(p.kind)));
        return std::iter::once((crate::tag_parts::NAME.to_string(), Kind::Text)).chain(built_in).chain(project).collect();
    }
    let mut out: Vec<(String, Kind)> = own(cat).1.iter().map(|(n, k, _)| (n.to_string(), *k)).collect();
    let mut seen: BTreeSet<String> = out.iter().map(|(n, _)| n.clone()).collect();
    let mut add = |n: &str, k: Kind| {
        if seen.insert(n.to_string()) {
            out.push((n.to_string(), k));
        }
    };
    for (n, p) in m.parameters.iter().filter(|(_, p)| p.categories.iter().any(|c| c == cat)) {
        add(n, held(p.kind));
    }
    for l in crate::key_tables::looked_up(m, cat) {
        add(&l.name(), held(l.column.kind));
    }
    for p in families(m, cat).flat_map(|f| &f.parameters) {
        add(&p.name, of_family(p.kind));
    }
    if cat == "component" {
        add(family::OPENING_AREA, Kind::Area);
    }
    if head_height(m, cat, HEAD_HEIGHT) {
        add(HEAD_HEIGHT, Kind::Length);
    }
    for (n, k) in crate::window_units::fields(m, cat) {
        add(n, k);
    }
    if crate::window_units::unset(m, cat, crate::window_units::WINDOW_UNIT) {
        add(crate::window_units::WINDOW_UNIT, Kind::Text);
    }
    for g in crate::type_mark::unset_of(m, cat) {
        add(g.name, Kind::Text);
    }
    if LEVEL_WORKED_OUT.contains(&cat) {
        add("Level", Kind::Text);
    }
    if over_level(m, cat, FROM_LEVEL) {
        add(FROM_LEVEL, Kind::Length);
    }
    for (name, kind, _) in FINISHES.iter().filter(|(n, _, _)| finish(m, cat, n).is_some()) {
        add(name, *kind);
    }
    out
}

/// What element `id` is made of, as a schedule's Material has it: its structure layer's, its type's or its family's; none where it says
/// none.
pub(crate) fn material_of(m: &Model, id: impl crate::ids::Key) -> Option<String> {
    let id = m.elements.id(id)?;
    let e = m.elements.get(id)?;
    let by = Reckoning::default();
    let json = element_facts_of(m, id, &Rooms::new(m), Parts { told: false, quantities: false, finishes: false, shape: false });
    let row = Row { m, e, cat: m.filed_category(e), json, by: &by, belongs: &belongs::Nothing, done: BTreeMap::new() };
    row.material().as_str().map(String::from)
}

/// Field `name` of element `id` as its category's schedule shows it (a length or an area in the project's units, a yes or no as
/// `Yes` or `No`): what a tag shows. None where the element has no such field, or no value for it.
pub fn field_text(m: &Model, id: impl crate::ids::Key, name: &str) -> Option<String> {
    field_text_with(m, id, name, &Rooms::new(m))
}

/// Field `name` of element `id`, and what it holds, as its category's schedule works it out: a
/// length in mm, an area in m², a yes or no as a boolean. None where the element has no such
/// field, or no value for it. One its own category lacks is a multi-category schedule's, such as `Category`, where it has it.
pub(crate) fn field_value_with(m: &Model, id: impl crate::ids::Key, name: &str, rooms: &Rooms) -> Option<(Kind, Value)> {
    let id = m.elements.id(id)?;
    let e = m.elements.get(id)?;
    let of = |cat: &str| fields(m, cat).into_iter().find(|(n, _)| n == name).map(|(_, kind)| kind);
    let (cat, kind) = match of(m.filed_category(e)) {
        Some(kind) => (m.filed_category(e), kind),
        None => (MULTI, of(MULTI)?),
    };
    let by = Reckoning::default();
    let parts = Parts { told: false, quantities: measured(name), finishes: of_finishes(std::iter::once(name)), shape: false };
    let belongs = belongs::Belongs::new(m, rooms);
    let mut row = Row { m, e, cat, json: element_facts_of(m, id, rooms, parts), by: &by, belongs: &belongs, done: BTreeMap::new() };
    match row.get(name) {
        Value::Null => None,
        v => Some((kind, v)),
    }
}

/// [`field_value_with`] as its category's schedule shows it (a length or an area in the project's
/// units, a yes or no as `Yes` or `No`): what a tag shows.
pub fn field_text_with(m: &Model, id: impl crate::ids::Key, name: &str, rooms: &Rooms) -> Option<String> {
    let (kind, v) = field_value_with(m, id, name, rooms)?;
    // A ramp's Slope is a percentage: beside the ramp, with no heading over it, a number alone says nothing.
    if name == "Slope"
        && let Some(percent) = v.as_f64()
        && m.elements.get(id).is_some_and(|e| e.category() == "ramp")
    {
        return Some(ramp_slope(m, percent));
    }
    Some(shown_to(m.units, m.decimals, kind, &v))
}

/// `v`, of `kind`, in the project's units and with its unit.
pub(crate) fn said_with_unit(m: &Model, kind: Kind, v: &Value) -> String {
    let show = Show { units: m.units, display: &m.display, decimals: m.decimals, show_units: true, signs: None, rounding: None };
    shown_style(show, kind, v)
}

/// [`field_text_with`] as words of their own say it, with no heading over them: an area, a volume, a power
/// or an airflow with its unit, unless the project's units leave it off.
pub(crate) fn field_said_with(m: &Model, id: impl crate::ids::Key, name: &str, rooms: &Rooms) -> Option<String> {
    let id = m.elements.id(id)?;
    match field_value_with(m, id, name, rooms)? {
        // A room that isn't enclosed has none; the plan says so at the room.
        (Kind::Area | Kind::Volume, v) if v.as_f64() == Some(0.0) && matches!(m.elements.get(id), Some(Element::Room(_))) => None,
        // An area as its plan's label reads.
        (Kind::Area, v) if name == "Area" && v.is_number() && matches!(m.elements.get(id), Some(Element::Area(_))) => {
            Some(crate::areas::shown(m, v.as_f64().unwrap_or(0.0) * 1e6))
        }
        (Kind::Area, v) if v.is_number() => Some(area_said(m, v.as_f64().unwrap_or(0.0) * 1e6)),
        (kind @ (Kind::Area | Kind::Volume | Kind::Power | Kind::Airflow), v) => Some(said_with_unit(m, kind, &v)),
        _ => field_text_with(m, id, name, rooms),
    }
}

/// An area of `mm2` as words of their own say it, a room's label and a tag of it alike: in the project's unit, and as its Area
/// format writes it (Project Units: `129.17 ft²`, `129 SF`).
pub(crate) fn area_said(m: &Model, mm2: f64) -> String {
    let options = m.display.options(crate::units::Quantity::Area);
    let (area, unit) = m.area(mm2);
    let number = format!("{:.*}", usize::from(options.decimals.unwrap_or(2)), options.round_value(area));
    let number = m.display.decimal_style.apply(options.without_trailing_zeros(number), options.digit_grouping);
    if options.show_units == Some(false) { number } else { options.with_unit(number, unit) }
}

/// A ramp's slope with its unit: as the project's units show slopes where they say (degrees or percent), else 1 : 12 in feet
/// and inches and 8.33% in the others.
fn ramp_slope(m: &Model, percent: f64) -> String {
    use crate::units::SlopeUnit;
    let short = |x: f64| {
        let s = format!("{x:.2}");
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    };
    match m.display.slope {
        Some(SlopeUnit::Degrees) => format!("{}°", short((percent / 100.0).atan().to_degrees())),
        None if m.units.imperial() && percent > 0.0 => format!("1 : {}", short(100.0 / percent)),
        _ => format!("{}%", short(percent)),
    }
}

/// The fields a schedule of category `cat` shows unless it chooses.
pub fn defaults(cat: &str) -> Vec<Field> {
    let (n, own) = own(cat);
    own.iter().take(n).map(|(name, _, _)| Field { name: name.to_string(), ..Field::default() }).collect()
}

/// Its fields: those it chose, or its category's.
fn chosen(sc: &Schedule, cat: &str) -> Vec<Field> {
    if sc.fields.is_empty() { defaults(cat) } else { sc.fields.clone() }
}

/// What `what` holds, said: `text`, `a number`…
pub(crate) fn holding(k: Kind) -> &'static str {
    match k {
        Kind::Text => "text",
        Kind::Number => "a number",
        Kind::Length => "a length",
        Kind::Area => "an area",
        Kind::Volume => "a volume",
        Kind::YesNo => "yes or no",
        Kind::Image => "a picture",
        Kind::Power => "a power",
        Kind::Airflow => "an airflow",
    }
}

/// Whether a plan shows any `cat`, so a schedule of them may list only what plans show ([`VisibleIn`]).
pub fn shows_in_plans(cat: &str) -> bool {
    !matches!(cat, "takeoff" | "sheet" | "view" | "level" | "circuit" | crate::revisions::LIST | crate::revisions::CLOUD)
}

/// What is wrong with schedule `sc` listing only what `v`'s plans show.
fn check_visible_in(m: &Model, sc: &Schedule, v: &VisibleIn) -> Result<(), String> {
    let cat = category(&sc.of);
    if !shows_in_plans(&cat) {
        return Err(format!(
            "`visible_in`: a plan shows no {}, so a schedule of them lists them all",
            match cat.as_str() {
                "takeoff" => "quantities of materials",
                "sheet" => "sheets",
                "view" => "views",
                "level" => "levels",
                crate::revisions::LIST => "revisions",
                crate::revisions::CLOUD => "annotation",
                _ => "circuits",
            }
        ));
    }
    let VisibleIn::Views(views) = v else { return Ok(()) };
    if views.len() > MAX_VISIBLE_IN {
        return Err(format!("`visible_in` names more than {MAX_VISIBLE_IN} views"));
    }
    for (i, g) in views.iter().enumerate() {
        if !m.elements.contains_key(*g) {
            return Err(format!("`visible_in`: view {g} doesn't exist"));
        }
        if !may_list(m, &cat, *g) {
            let id = m.elements.id(*g).unwrap_or_default();
            return Err(if cat == keynotes::KEYNOTE {
                format!(
                    "`visible_in`: element {id} isn't a view with tags; a keynote legend lists the notes of plans, sections, elevations \
                     and details of them"
                )
            } else {
                format!(
                    "`visible_in`: element {id} isn't a plan; a schedule lists what floor plans, ceiling plans and details of them show, \
                     as a section or an elevation sees through the building"
                )
            });
        }
        if views[..i].contains(g) {
            return Err(format!("`visible_in` names view {} twice", m.elements.id(*g).unwrap_or_default()));
        }
    }
    Ok(())
}

/// Whether schedule `sc` is sound: of a category there are schedules of; its fields its category's
/// or calculated from them (each once, formulas reading numbers, none coming back to itself), its
/// totals of numbers; filtering and sorting by its fields, filters comparing what the field holds;
/// its formatting a text type the project has and a border pen or width it draws with.
pub fn check(m: &Model, sc: &Schedule) -> Result<(), String> {
    check::sound(m, sc)?;
    if let Some(name) = &sc.text_type
        && !m.text_types.contains_key(name)
    {
        let there: Vec<&str> = m.text_types.keys().map(String::as_str).collect();
        return Err(format!("there's no text type `{name}` (there are: {})", there.join(", ")));
    }
    if sc.border_pen.is_some_and(|p| !p.is_valid()) {
        return Err(format!("`border_pen`: a line weight is a pen, a whole number from 0 (a hairline) to {}", crate::pen::MAX_PEN));
    }
    if let Some(w) = sc.border_weight_mm {
        let (lo, hi) = (crate::pen::WIDTH_RANGE.start(), crate::pen::WIDTH_RANGE.end());
        if !(w.is_finite() && crate::pen::WIDTH_RANGE.contains(&w)) {
            return Err(format!("`border_weight_mm`: {w} isn't a width on paper from {lo} to {hi} mm"));
        }
    }
    if let Some(v) = &sc.visible_in {
        check_visible_in(m, sc, v)?;
    }
    if let Some(g) = &sc.graphic {
        if sc.takeoff.is_some() || !sc.fields.is_empty() || !sc.filters.is_empty() || !sc.sort.is_empty() || sc.grouped {
            return Err("a graphic schedule has no fields, filters, sort or takeoff of its own".to_string());
        }
        if !sc.categories.is_empty() || sc.standard {
            return Err("a graphic schedule has no categories or standard flag".to_string());
        }
        return crate::table::check_graphic_schedule(m, g);
    }
    if let Some(t) = &sc.takeoff {
        if category(&sc.of) != "takeoff" {
            return Err(format!("a takeoff's `of` is `takeoff`, not `{}`", sc.of));
        }
        if !sc.fields.is_empty() || !sc.filters.is_empty() || !sc.sort.is_empty() || sc.grouped || !sc.matching.is_all() {
            return Err("a takeoff has no fields, filters or sort of its own: it groups them by its `by`".to_string());
        }
        return crate::takeoff::check(m, t);
    }
    let cat = category(&sc.of);
    if sc.by_unit && cat != "window" {
        return Err(format!("`by_unit` is of windows joined into one, not of `{}`", sc.of));
    }
    if own(&cat).1.is_empty() {
        return Err(format!("there's no schedule of `{}`; there are schedules of: {}, {MULTI}", sc.of, categories().join(", ")));
    }
    if cat != MULTI && !sc.categories.is_empty() {
        return Err(format!("a schedule of {cat}s lists no categories; only a multi-category one (`{MULTI}`) does"));
    }
    if sc.categories.len() > MAX_FIELDS {
        return Err(format!("it lists {} categories; a schedule lists up to {MAX_FIELDS}", sc.categories.len()));
    }
    if !sc.categories.is_empty() {
        let there: Vec<&str> = categories()
            .into_iter()
            .filter(|c| {
                !matches!(
                    *c,
                    "massfloor"
                        | "stairstorey"
                        | "framingmember"
                        | "wallsweep"
                        | "fascia"
                        | "gutter"
                        | "sheet"
                        | "view"
                        | "materiallayer"
                        | "annotation"
                        | "part"
                        | "keynote"
                        | crate::revisions::LIST
                        | crate::revisions::CLOUD
                )
            })
            .collect();
        if let Some(c) = sc.categories.iter().find(|c| !there.contains(&category(c).as_str())) {
            return Err(format!("`{c}` isn't a category a multi-category schedule lists; there are: {}", there.join(", ")));
        }
    }
    if let Some((of, name)) = builtin(Some(&sc.name), None).filter(|(of, _)| *of != cat) {
        return Err(format!("`{}` is the {of}s' {name} every project has; call a schedule of {cat}s something else", sc.name));
    }
    for (what, n) in [("fields", sc.fields.len()), ("filters", sc.filters.len()), ("sort fields", sc.sort.len())] {
        if n > MAX_FIELDS {
            return Err(format!("it has {n} {what}; a schedule has up to {MAX_FIELDS}"));
        }
    }
    let available = fields_for(m, &cat, sc);
    let mut kinds: BTreeMap<&str, Kind> = available.iter().map(|(n, k)| (n.as_str(), *k)).collect();
    let unknown = |n: &str| {
        let names: Vec<&str> = available.iter().map(|(n, _)| n.as_str()).collect();
        format!("`{n}` isn't a field of {cat}s; there are: {}", names.join(", "))
    };
    let fields = chosen(sc, &cat);
    let mut names = BTreeSet::new();
    for f in &fields {
        if !names.insert(f.name.as_str()) {
            return Err(format!("field `{}` is in it twice", f.name));
        }
        if f.heading.as_ref().is_some_and(|h| h.chars().count() > MAX_TEXT) {
            return Err(format!("field `{}`: a heading is up to {MAX_TEXT} characters", f.name));
        }
        if f.over.as_ref().is_some_and(|h| h.trim().is_empty() || h.chars().count() > MAX_TEXT || h.contains(['\n', '\r'])) {
            return Err(format!("field `{}`: the heading `over` its own is one line, of up to {MAX_TEXT} characters", f.name));
        }
        if f.register.is_some() && !register::is(&cat, f) {
            return Err(format!("field `{}`: `register` says what heads the columns of a sheet list's `{}`", f.name, register::FIELD));
        }
        match &f.formula {
            None if !kinds.contains_key(f.name.as_str()) => return Err(unknown(&f.name)),
            None if f.kind.is_some() => {
                return Err(format!("field `{}`: only a calculated field says what it holds; give it a formula", f.name));
            }
            None => {}
            Some(formula) => {
                if !family::nameable(&f.name) {
                    return Err(format!(
                        "calculated field `{}`: a name starts with a letter and holds letters, digits, `_` and spaces, up to {MAX_TEXT}",
                        f.name
                    ));
                }
                if kinds.contains_key(f.name.as_str()) && taken(m, &cat, &f.name) {
                    return Err(format!("calculated field `{}`: {cat}s have a field of that name; call it something else", f.name));
                }
                if f.kind == Some(Kind::Image) {
                    return Err(format!(
                        "calculated field `{}`: a formula comes to a number, a length, an area, a volume, text or yes or no",
                        f.name
                    ));
                }
                if formula.chars().count() > MAX_FORMULA {
                    return Err(format!("calculated field `{}`: a formula is up to {MAX_FORMULA} characters", f.name));
                }
            }
        }
    }
    let formulas: BTreeMap<&str, &str> = fields.iter().filter_map(|f| Some((f.name.as_str(), f.formula.as_deref()?))).collect();
    for f in fields.iter().filter(|f| f.formula.is_some()) {
        kinds.insert(&f.name, f.kind.unwrap_or_default());
    }
    if !fields.is_empty() && fields.iter().all(|f| f.hidden) {
        return Err("every field is hidden; a schedule shows at least one".to_string());
    }
    for f in &fields {
        let kind = kinds.get(f.name.as_str()).copied().unwrap_or_default();
        let who = format!("field `{}`", f.name);
        if let Some(fmt) = &f.format {
            check_format(&who, fmt, Some(kind))?;
        }
        if let Some(fmt) = &f.total_format {
            if !matches!(kind, Kind::Number | Kind::Length | Kind::Area | Kind::Volume | Kind::Power | Kind::Airflow) {
                return Err(format!("{who} holds {}; only numbers, lengths, areas and volumes have a format", holding(kind)));
            }
            check_format(&who, fmt, Some(kind))?;
        }
        if let Some(w) = f.width_mm
            && !(w.is_finite() && COLUMN_WIDTH_MM.contains(&w))
        {
            return Err(format!("{who}: a column width is {} to {} mm on paper, not {w}", COLUMN_WIDTH_MM.start(), COLUMN_WIDTH_MM.end()));
        }
        for (what, name) in
            [("text_type", &f.text_type), ("heading_text_type", &f.heading_text_type), ("cell_text_type", &f.cell_text_type)]
        {
            if let Some(name) = name
                && !m.text_types.contains_key(name)
            {
                let there: Vec<&str> = m.text_types.keys().map(String::as_str).collect();
                return Err(format!("{who}: {what}: there's no text type `{name}` (there are: {})", there.join(", ")));
            }
        }
        for (what, name) in [
            ("border_line_style", &f.border_line_style),
            ("heading_border_line_style", &f.heading_border_line_style),
            ("cell_border_line_style", &f.cell_border_line_style),
        ] {
            if let Some(name) = name
                && !m.line_styles.contains_key(name)
            {
                let there: Vec<&str> = m.line_styles.keys().map(String::as_str).collect();
                return Err(format!("{who}: {what}: there's no line style `{name}` (there are: {})", there.join(", ")));
            }
        }
        if f.border_pen.is_some_and(|p| !p.is_valid()) {
            return Err(format!("{who}: border_pen is a pen, a whole number from 0 to {}", crate::pen::MAX_PEN));
        }
        if let Some(w) = f.border_weight_mm {
            let (lo, hi) = (crate::pen::WIDTH_RANGE.start(), crate::pen::WIDTH_RANGE.end());
            if !(w.is_finite() && crate::pen::WIDTH_RANGE.contains(&w)) {
                return Err(format!("{who}: border_weight_mm is a width on paper from {lo} to {hi} mm, not {w}"));
            }
        }
        for (what, text) in [("prefix", f.prefix.as_deref()), ("suffix", f.suffix.as_deref())] {
            if let Some(text) = text
                && (text.chars().count() > MAX_TEXT || text.contains(['\n', '\r']))
            {
                return Err(format!("{who}: `{what}` is one line of up to {MAX_TEXT} characters"));
            }
        }
        if let Some(Varies::Custom(text)) = &f.varies
            && (text.chars().count() > MAX_TEXT || text.contains(['\n', '\r']))
        {
            return Err(format!("{who}: a custom varies text is one line of up to {MAX_TEXT} characters"));
        }
    }
    if let Some(label) = &sc.total_label
        && (label.chars().count() > MAX_TEXT || label.contains(['\n', '\r']))
    {
        return Err(format!("`total_label` is one line of up to {MAX_TEXT} characters"));
    }
    if let Some(name) = &sc.border_line_style
        && !m.line_styles.contains_key(name)
    {
        let there: Vec<&str> = m.line_styles.keys().map(String::as_str).collect();
        return Err(format!("`border_line_style`: there's no line style `{name}` (there are: {})", there.join(", ")));
    }
    for (what, style) in [
        ("title", &sc.appearance.title),
        ("heading", &sc.appearance.heading),
        ("cell", &sc.appearance.cell),
        ("total", &sc.appearance.total),
    ] {
        if let Some(name) = &style.text_type
            && !m.text_types.contains_key(name)
        {
            let there: Vec<&str> = m.text_types.keys().map(String::as_str).collect();
            return Err(format!("appearance.{what}: there's no text type `{name}` (there are: {})", there.join(", ")));
        }
    }
    check_appearance(&sc.appearance)?;
    for (what, rule) in [
        ("frame", &sc.appearance.rules.frame),
        ("title", &sc.appearance.rules.title),
        ("header", &sc.appearance.rules.header),
        ("rows", &sc.appearance.rules.rows),
        ("columns", &sc.appearance.rules.columns),
        ("totals", &sc.appearance.rules.totals),
    ] {
        if let Some(name) = &rule.line_style
            && !m.line_styles.contains_key(name)
        {
            let there: Vec<&str> = m.line_styles.keys().map(String::as_str).collect();
            return Err(format!("appearance.rules.{what}: there's no line style `{name}` (there are: {})", there.join(", ")));
        }
    }
    check_conditional(&sc.conditional, &fields, &kinds)?;
    let mut depths = BTreeMap::new();
    for name in formulas.keys() {
        follow(name, &formulas, &kinds, &unknown, &mut Vec::new(), &mut depths)?;
    }
    for f in &fields {
        match (&f.formula, f.units) {
            (Some(formula), _) => {
                let kind = |n: &str| kinds.get(n).copied().unwrap_or_default();
                formula::check(formula, f.units, f.kind.unwrap_or_default(), &kind)
                    .map_err(|e| format!("calculated field `{}`: {e}", f.name))?;
            }
            (None, Some(_)) => return Err(format!("field `{}`: only a calculated field has `units`; give it a formula", f.name)),
            _ => {}
        }
    }
    if let Some(f) = fields.iter().find(|f| {
        f.reckons()
            && !matches!(
                kinds.get(f.name.as_str()),
                Some(Kind::Number | Kind::Length | Kind::Area | Kind::Volume | Kind::Power | Kind::Airflow)
            )
    }) {
        let k = kinds.get(f.name.as_str()).copied().unwrap_or_default();
        return Err(format!("field `{}` holds {}; only numbers, lengths and areas total or average", f.name, holding(k)));
    }
    if let Some(f) = fields.iter().find(|f| usize::from(f.total) + usize::from(f.middle) + usize::from(f.least || f.greatest) > 1) {
        return Err(format!("field `{}`: calculation is either total or middle, or least and greatest, not both", f.name));
    }
    late::sound(m, sc, &cat, &fields)?;
    if sc.only.len() > MAX_ONLY {
        return Err(format!("it lists {} elements alone; a schedule lists up to {MAX_ONLY}", sc.only.len()));
    }
    for (what, text) in fields.iter().flat_map(|f| [("zero", &f.zero), ("empty", &f.empty)]) {
        if text.as_ref().is_some_and(|t| t.chars().count() > MAX_TEXT || t.contains(['\n', '\r'])) {
            return Err(format!("`{what}`, what a cell says in its place, is one line of up to {MAX_TEXT} characters"));
        }
    }
    matching::sound(&sc.filters)?;
    for flt in &sc.filters {
        check_filter(flt, &kinds, &unknown)?;
    }
    if let Some(s) = sc.sort.iter().find(|s| !kinds.contains_key(s.field.as_str())) {
        return Err(format!("sorting: {}", unknown(&s.field)));
    }
    groups::sound(&sc.sort)?;
    scope::check(m, sc)?;
    overrides::check(m, sc, &fields_of(sc))?;
    titles::check(m, &sc.title_lines)?;
    sc.layout.check()?;
    if let Some(s) = sc.style.as_ref().filter(|s| !m.schedule_styles.contains_key(*s)) {
        return Err(format!("it follows schedule style `{s}`, which the project doesn't have"));
    }
    embed::check(m, sc, fields_of(sc).iter().filter(|f| !f.hidden).count())?;
    Ok(())
}

/// The bounds of a column's width on paper, mm.
pub const COLUMN_WIDTH_MM: std::ops::RangeInclusive<f64> = 1.0..=2000.0;
/// The bounds of a title's, heading's, row's or total's height on paper, mm.
pub const ROW_HEIGHT_MM: std::ops::RangeInclusive<f64> = 0.5..=500.0;
/// The bounds of the room either side of a cell's text, and above and below it, mm.
pub const CELL_PADDING_MM: std::ops::RangeInclusive<f64> = 0.0..=50.0;

/// Whether `fmt` is a sound field format for a field holding `kind` (none when unknown, as in a named schedule style).
fn check_format(who: &str, fmt: &FieldFormat, kind: Option<Kind>) -> Result<(), String> {
    if let Some(kind) = kind
        && !matches!(kind, Kind::Number | Kind::Length | Kind::Area | Kind::Volume | Kind::Power | Kind::Airflow)
    {
        return Err(format!("{who} holds {}; only numbers, lengths, areas and volumes have a format", holding(kind)));
    }
    if let Some(d) = fmt.decimals
        && d > MAX_DECIMALS
    {
        return Err(format!("{who}: decimals is 0 to {MAX_DECIMALS}, not {d}"));
    }
    if fmt.feet_inches == Some(true)
        && let Some(kind) = kind
        && kind != Kind::Length
    {
        return Err(format!("{who} holds {}; only a length reads in feet and small inches (`feet_inches`)", holding(kind)));
    }
    if let (Some(unit), Some(kind)) = (fmt.unit.as_deref(), kind)
        && !units_of(kind).contains(&unit)
    {
        return Err(match units_of(kind).as_slice() {
            [] => format!("{who} holds {}, which has no unit", holding(kind)),
            units => format!("{who} holds {}: its `unit` is one of {}, not `{unit}`", holding(kind), units.join(", ")),
        });
    }
    for (what, text) in [("prefix", fmt.prefix.as_deref()), ("suffix", fmt.suffix.as_deref())] {
        if let Some(text) = text
            && (text.chars().count() > MAX_TEXT || text.contains(['\n', '\r']))
        {
            return Err(format!("{who}: `{what}` is one line of up to {MAX_TEXT} characters"));
        }
    }
    Ok(())
}

/// Whether one kind of line's settings are sound: its pen 0 to 16, its exact width 0.01 to 20 mm.
fn check_rule(who: &str, r: &Rule) -> Result<(), String> {
    if r.pen.is_some_and(|p| !p.is_valid()) {
        return Err(format!("{who}: a line weight is a pen, a whole number from 0 (a hairline) to {}", crate::pen::MAX_PEN));
    }
    if let Some(w) = r.weight_mm {
        let (lo, hi) = (crate::pen::WIDTH_RANGE.start(), crate::pen::WIDTH_RANGE.end());
        if !(w.is_finite() && crate::pen::WIDTH_RANGE.contains(&w)) {
            return Err(format!("{who}: weight_mm is a width on paper from {lo} to {hi} mm, not {w}"));
        }
    }
    Ok(())
}

/// Whether a schedule's table appearance is sound: heights and padding in range, each rule's pen and weight, and the
/// legacy direct text-style fields ignored (fonts come from text types).
pub fn check_appearance(app: &Appearance) -> Result<(), String> {
    for (name, height) in [
        ("title_height_mm", app.title_height_mm),
        ("heading_height_mm", app.heading_height_mm),
        ("row_height_mm", app.row_height_mm),
        ("total_height_mm", app.total_height_mm),
    ] {
        if let Some(h) = height
            && !(h.is_finite() && ROW_HEIGHT_MM.contains(&h))
        {
            return Err(format!(
                "appearance.{name}: a height is {} to {} mm on paper, not {h}",
                ROW_HEIGHT_MM.start(),
                ROW_HEIGHT_MM.end()
            ));
        }
    }
    if let Some(p) = app.cell_padding_mm
        && !(p.is_finite() && CELL_PADDING_MM.contains(&p))
    {
        return Err(format!("appearance.cell_padding_mm: padding is {} to {} mm, not {p}", CELL_PADDING_MM.start(), CELL_PADDING_MM.end()));
    }
    for (name, rule) in [
        ("frame", &app.rules.frame),
        ("title", &app.rules.title),
        ("header", &app.rules.header),
        ("rows", &app.rules.rows),
        ("columns", &app.rules.columns),
        ("totals", &app.rules.totals),
    ] {
        check_rule(&format!("appearance.rules.{name}"), rule)?;
    }
    Ok(())
}

/// Whether a field's visual formatting (a named style's or a schedule's) is sound where its kind isn't known.
pub fn check_field_style(who: &str, f: &FieldStyle) -> Result<(), String> {
    if let Some(w) = f.width_mm
        && !(w.is_finite() && COLUMN_WIDTH_MM.contains(&w))
    {
        return Err(format!("{who}: a column width is {} to {} mm on paper, not {w}", COLUMN_WIDTH_MM.start(), COLUMN_WIDTH_MM.end()));
    }
    if f.border_pen.is_some_and(|p| !p.is_valid()) {
        return Err(format!("{who}: border_pen is a pen, a whole number from 0 to {}", crate::pen::MAX_PEN));
    }
    if let Some(w) = f.border_weight_mm {
        let (lo, hi) = (crate::pen::WIDTH_RANGE.start(), crate::pen::WIDTH_RANGE.end());
        if !(w.is_finite() && crate::pen::WIDTH_RANGE.contains(&w)) {
            return Err(format!("{who}: border_weight_mm is a width on paper from {lo} to {hi} mm, not {w}"));
        }
    }
    for (what, text) in [("prefix", f.prefix.as_deref()), ("suffix", f.suffix.as_deref())] {
        if let Some(text) = text
            && (text.chars().count() > MAX_TEXT || text.contains(['\n', '\r']))
        {
            return Err(format!("{who}: `{what}` is one line of up to {MAX_TEXT} characters"));
        }
    }
    if let Some(fmt) = &f.format {
        check_format(who, fmt, None)?;
    }
    if let Some(fmt) = &f.total_format {
        check_format(who, fmt, None)?;
    }
    Ok(())
}

/// Whether a named schedule style is sound, and every text type and line style its appearance and fields name is in `m`.
pub fn check_style(m: &Model, name: &str, style: &ScheduleStyle) -> Result<(), String> {
    let who = format!("schedule style `{name}`");
    if name.trim().is_empty() || name.chars().count() > MAX_TEXT || name.chars().any(char::is_control) {
        return Err(format!("a schedule style's name is 1 to {MAX_TEXT} characters"));
    }
    check_appearance(&style.appearance).map_err(|e| format!("{who}: {e}"))?;
    for (what, zone) in [
        ("title", &style.appearance.title),
        ("heading", &style.appearance.heading),
        ("cell", &style.appearance.cell),
        ("total", &style.appearance.total),
    ] {
        if let Some(t) = &zone.text_type
            && !m.text_types.contains_key(t)
        {
            let there: Vec<&str> = m.text_types.keys().map(String::as_str).collect();
            return Err(format!("{who}: appearance.{what}: there's no text type `{t}` (there are: {})", there.join(", ")));
        }
    }
    for (what, rule) in [
        ("frame", &style.appearance.rules.frame),
        ("title", &style.appearance.rules.title),
        ("header", &style.appearance.rules.header),
        ("rows", &style.appearance.rules.rows),
        ("columns", &style.appearance.rules.columns),
        ("totals", &style.appearance.rules.totals),
    ] {
        if let Some(s) = &rule.line_style
            && !m.line_styles.contains_key(s)
        {
            let there: Vec<&str> = m.line_styles.keys().map(String::as_str).collect();
            return Err(format!("{who}: appearance.rules.{what}: there's no line style `{s}` (there are: {})", there.join(", ")));
        }
    }
    if style.conditional.len() > MAX_CONDITIONAL {
        return Err(format!("{who}: it has {} conditional rules; up to {MAX_CONDITIONAL}", style.conditional.len()));
    }
    for r in &style.conditional {
        if r.field.trim().is_empty() {
            return Err(format!("{who}: a conditional rule needs a field"));
        }
        if r.text_color.is_none() && r.background.is_none() && !r.bold {
            return Err(format!("{who}: a conditional rule on `{}` sets no colour or bold", r.field));
        }
    }
    for (field, f) in &style.fields {
        let field_who = format!("{who}, field `{field}`");
        check_field_style(&field_who, f)?;
        for (what, t) in [("text_type", &f.text_type), ("heading_text_type", &f.heading_text_type), ("cell_text_type", &f.cell_text_type)] {
            if let Some(t) = t
                && !m.text_types.contains_key(t)
            {
                let there: Vec<&str> = m.text_types.keys().map(String::as_str).collect();
                return Err(format!("{field_who}: {what}: there's no text type `{t}` (there are: {})", there.join(", ")));
            }
        }
        for (what, s) in [
            ("border_line_style", &f.border_line_style),
            ("heading_border_line_style", &f.heading_border_line_style),
            ("cell_border_line_style", &f.cell_border_line_style),
        ] {
            if let Some(s) = s
                && !m.line_styles.contains_key(s)
            {
                let there: Vec<&str> = m.line_styles.keys().map(String::as_str).collect();
                return Err(format!("{field_who}: {what}: there's no line style `{s}` (there are: {})", there.join(", ")));
            }
        }
    }
    Ok(())
}

/// Whether `rules` are sound for the schedule's `fields` of these `kinds`: each names a shown field and compares a value
/// of its kind, setting a colour or bold.
fn check_conditional(rules: &[ConditionalFormat], fields: &[Field], kinds: &BTreeMap<&str, Kind>) -> Result<(), String> {
    if rules.len() > MAX_CONDITIONAL {
        return Err(format!("it has {} conditional rules; a schedule has up to {MAX_CONDITIONAL}", rules.len()));
    }
    for (i, r) in rules.iter().enumerate() {
        let who = format!("conditional format {}", i + 1);
        let Some(f) = fields.iter().find(|f| f.name == r.field) else {
            return Err(format!("{who}: `{}` isn't a field it shows", r.field));
        };
        if f.hidden {
            return Err(format!("{who}: `{}` is hidden, so has no cells to colour", r.field));
        }
        if r.text_color.is_none() && r.background.is_none() && !r.bold {
            return Err(format!("{who}: it sets no colour or bold"));
        }
        let k = kinds.get(r.field.as_str()).copied().unwrap_or_default();
        let text_op = matches!(r.op, Op::Contains | Op::NotContains | Op::BeginsWith | Op::NotBeginsWith | Op::EndsWith | Op::NotEndsWith);
        if text_op && !k.worded() {
            return Err(format!("{who}: `{}` holds {}, and only text contains, begins or ends", r.field, holding(k)));
        }
        if k == Kind::YesNo && !matches!(r.op, Op::Equals | Op::NotEquals | Op::HasValue | Op::HasNoValue) {
            return Err(format!("{who}: yes or no only equals or doesn't"));
        }
        if matches!(r.op, Op::Between | Op::NotBetween | Op::OneOf | Op::NotOneOf) || r.to.is_some() {
            if let Some(to) = r.to.as_ref().filter(|n| !fields.iter().any(|f| f.name == **n && !f.hidden)) {
                return Err(format!("{who}: `{to}`, which it compares with, isn't a field it shows"));
            }
            let as_filter = Filter { field: r.field.clone(), op: r.op, value: r.value.clone(), to: r.to.clone(), ..Filter::default() };
            check_filter(&as_filter, kinds, &|n| format!("`{n}` isn't a field it shows")).map_err(|e| format!("{who}: {e}"))?;
            continue;
        }
        let fits = match (&r.op, k, &r.value) {
            (Op::HasValue | Op::HasNoValue, _, v) => match v {
                Value::Null | Value::Bool(_) => true,
                Value::String(s) => s.chars().count() <= MAX_TEXT,
                v => v.as_f64().is_some_and(|x| x.is_finite() && x.abs() <= MAX_COORD),
            },
            (_, Kind::Text | Kind::Image, Value::String(s)) => s.chars().count() <= MAX_TEXT,
            (_, Kind::YesNo, Value::Bool(_)) => true,
            (_, Kind::Number | Kind::Length | Kind::Area | Kind::Volume | Kind::Power | Kind::Airflow, v) => {
                v.as_f64().is_some_and(|x| x.is_finite() && x.abs() <= MAX_COORD)
            }
            _ => false,
        };
        if !fits {
            return Err(format!("{who}: it compares {} to {}", holding(k), r.value));
        }
    }
    Ok(())
}

/// Whether filter `flt` is sound for fields of these `kinds`: a field there is, compared as what it
/// holds can be, with a value of that kind.
fn check_filter(flt: &Filter, kinds: &BTreeMap<&str, Kind>, unknown: &dyn Fn(&str) -> String) -> Result<(), String> {
    let kind = |n: &str| kinds.get(n).copied().ok_or_else(|| format!("filter: {}", unknown(n)));
    let k = kind(&flt.field)?;
    let who = format!("filter on `{}`", flt.field);
    let one = |value: &Value| check_one(&Filter { op: Op::Equals, value: value.clone(), to: None, ..flt.clone() }, kinds, unknown);
    if k == Kind::YesNo && matches!(flt.op, Op::Between | Op::NotBetween | Op::OneOf | Op::NotOneOf) {
        return Err(format!("{who}: yes or no only equals or doesn't"));
    }
    match (flt.op, &flt.to) {
        (op, Some(to)) => {
            if !op.compares() {
                return Err(format!("{who}: with a field it takes equals, greater, less, contains, begins or ends, or the opposites"));
            }
            if !flt.value.is_null() {
                return Err(format!("{who}: it is compared with a `value` or with the field `to`, not both"));
            }
            let other = kind(to)?;
            if other != k {
                return Err(format!("{who}: `{to}` holds {}, not {}", holding(other), holding(k)));
            }
            // The rest of what its comparison asks of its field, with a value that fits any.
            let any = match k {
                Kind::Text | Kind::Image => Value::String(String::new()),
                Kind::YesNo => Value::Bool(true),
                _ => serde_json::json!(0),
            };
            check_one(&Filter { value: any, to: None, ..flt.clone() }, kinds, unknown)
        }
        (Op::Between | Op::NotBetween, _) => match flt.value.as_array().map(Vec::as_slice) {
            Some([from, to]) => one(from).and_then(|()| one(to)),
            _ => Err(format!("{who}: between takes both its ends, [from, to], not {}", flt.value)),
        },
        (Op::OneOf | Op::NotOneOf, _) => match flt.value.as_array() {
            Some(list) if (1..=MAX_LISTED).contains(&list.len()) => list.iter().try_for_each(one),
            _ => Err(format!("{who}: one-of takes a list of 1 to {MAX_LISTED} values")),
        },
        _ => check_one(flt, kinds, unknown),
    }
}

/// [`check_filter`], of a filter that compares with one value.
fn check_one(flt: &Filter, kinds: &BTreeMap<&str, Kind>, unknown: &dyn Fn(&str) -> String) -> Result<(), String> {
    let k = *kinds.get(flt.field.as_str()).ok_or_else(|| format!("filter: {}", unknown(&flt.field)))?;
    let who = format!("filter on `{}`", flt.field);
    let text_op = matches!(flt.op, Op::Contains | Op::NotContains | Op::BeginsWith | Op::NotBeginsWith | Op::EndsWith | Op::NotEndsWith);
    if text_op && !k.worded() {
        return Err(format!("{who}: it holds {}, and only text contains, begins or ends", holding(k)));
    }
    if k == Kind::YesNo && !matches!(flt.op, Op::Equals | Op::NotEquals | Op::HasValue | Op::HasNoValue) {
        return Err(format!("{who}: yes or no only equals or doesn't"));
    }
    let fits = match (flt.op, k, &flt.value) {
        // Read by none, it's still small.
        (Op::HasValue | Op::HasNoValue, _, v) => match v {
            Value::Null | Value::Bool(_) => true,
            Value::String(s) => s.chars().count() <= MAX_TEXT,
            v => v.as_f64().is_some_and(|x| x.is_finite() && x.abs() <= MAX_COORD),
        },
        (_, Kind::Text | Kind::Image, Value::String(s)) => s.chars().count() <= MAX_TEXT,
        (_, Kind::YesNo, Value::Bool(_)) => true,
        (_, Kind::Number | Kind::Length | Kind::Area | Kind::Volume | Kind::Power | Kind::Airflow, v) => {
            v.as_f64().is_some_and(|x| x.is_finite() && x.abs() <= MAX_COORD)
        }
        _ => false,
    };
    if !fits {
        let unit = match k {
            Kind::Length => " (mm)",
            Kind::Area => " (m²)",
            Kind::Volume => " (m³)",
            Kind::Power => " (W)",
            Kind::Airflow => " (m³/h)",
            _ => "",
        };
        return Err(format!("{who}: it compares {}{unit}, not {}", holding(k), flt.value));
    }
    Ok(())
}

/// Whether `rules` are sound for the elements of each category in `cats`: filters on fields every
/// one of them has.
pub fn check_rules(m: &Model, cats: &[String], rules: &[Filter]) -> Result<(), String> {
    if rules.len() > MAX_FIELDS {
        return Err(format!("it has {} rules; a filter has up to {MAX_FIELDS}", rules.len()));
    }
    if let Some(f) = rules.iter().find(|f| f.group != 0) {
        return Err(format!("filter on `{}`: only a schedule's filters have a `group`; a view's filter holds every rule", f.field));
    }
    if let Some(f) = rules.iter().find(|f| f.to.is_some()) {
        return Err(format!("filter on `{}`: only a schedule's filters compare with another field; a view's take a `value`", f.field));
    }
    for cat in cats {
        let available = fields(m, cat);
        let kinds: BTreeMap<&str, Kind> = available.iter().map(|(n, k)| (n.as_str(), *k)).collect();
        let unknown = |n: &str| {
            let names: Vec<&str> = available.iter().map(|(n, _)| n.as_str()).collect();
            format!("`{n}` isn't a field of {cat}s; there are: {}", names.join(", "))
        };
        for flt in rules {
            check_filter(flt, &kinds, &unknown)?;
        }
    }
    Ok(())
}

/// The elements of categories `cats` that hold every one of `rules`.
pub fn picks(m: &Model, cats: &[String], rules: &[Filter]) -> BTreeSet<Id> {
    let kinds: BTreeMap<&str, BTreeMap<String, Kind>> = cats.iter().map(|c| (c.as_str(), fields(m, c).into_iter().collect())).collect();
    let by = Reckoning::default();
    let mut out = BTreeSet::new();
    let rooms = Rooms::new(m);
    let parts = Parts {
        told: false,
        quantities: rules.iter().any(|f| measured(&f.field)),
        finishes: of_finishes(rules.iter().map(|f| f.field.as_str())),
        shape: false,
    };
    for (&id, e) in &m.elements {
        let cat = m.filed_category(e);
        let Some(of) = kinds.get(cat) else { continue };
        let json = element_facts_of(m, id, &rooms, parts);
        let mut row = Row { m, e, cat, json, by: &by, belongs: &belongs::Nothing, done: BTreeMap::new() };
        if rules.iter().all(|f| keeps(f, &row.get(&f.field), of.get(&f.field).copied(), m.units)) {
            out.insert(id);
        }
    }
    out
}

/// Calculated field `name`'s formula, and those of the calculated fields it reads, each reading
/// fields there are and holding numbers, none coming back to itself, nor in a row of more than
/// `MAX_CHAIN`; `path`, the formulas being followed; `depths`, each one followed's longest row of
/// formulas from it (itself among them), whichever order they come in.
fn follow<'a>(
    name: &str,
    formulas: &BTreeMap<&'a str, &'a str>,
    kinds: &BTreeMap<&str, Kind>,
    unknown: &dyn Fn(&str) -> String,
    path: &mut Vec<&'a str>,
    depths: &mut BTreeMap<&'a str, usize>,
) -> Result<usize, String> {
    let Some((&name, formula)) = formulas.get_key_value(name) else { return Ok(0) };
    let too_deep = || format!("calculated field `{name}` reads formulas reading more than {} others in a row", family::MAX_CHAIN);
    if let Some(&d) = depths.get(name) {
        return if path.len() + d > family::MAX_CHAIN { Err(too_deep()) } else { Ok(d) };
    }
    if path.contains(&name) {
        return Err(format!("calculated field `{name}`'s formula comes back to itself"));
    }
    if path.len() >= family::MAX_CHAIN {
        return Err(too_deep());
    }
    let who = format!("calculated field `{name}`");
    path.push(name);
    let mut below = 0;
    for n in formula::names(formula).map_err(|e| format!("{who}: {e}"))? {
        match kinds.get(n.as_str()) {
            None => return Err(format!("{who}: {}", unknown(&n))),
            Some(_) => below = below.max(follow(&n, formulas, kinds, unknown, path, depths)?),
        }
    }
    path.pop();
    if path.len() + below + 1 > family::MAX_CHAIN {
        return Err(too_deep());
    }
    depths.insert(name, below + 1);
    Ok(below + 1)
}

/// A calculated field of a table.
struct Formula<'a> {
    text: &'a str,
    kind: Kind,
    units: Option<reckon::FormulaUnits>,
}

/// What a schedule's rows are worked out by, shared by all of them.
#[derive(Default)]
struct Reckoning<'a> {
    formulas: BTreeMap<&'a str, Formula<'a>>,
    /// What every field of the category holds, where a formula there is asks.
    kinds: BTreeMap<&'a str, Kind>,
    /// Each column's format, where the schedule calculates with the numbers it shows; none, with exact ones.
    shown: Option<BTreeMap<&'a str, Option<&'a FieldFormat>>>,
}

impl Reckoning<'_> {
    fn kind(&self, name: &str) -> Kind {
        self.formulas.get(name).map(|f| f.kind).or_else(|| self.kinds.get(name).copied()).unwrap_or_default()
    }

    /// `v`, of field `name`, as formulas and totals take it: the number its cell shows, or itself where the schedule
    /// calculates with exact ones. The table's own cells stay exact either way.
    fn counted(&self, m: &Model, name: &str, v: Value) -> Value {
        match &self.shown {
            Some(formats) => as_shown(m, self.kind(name), formats.get(name).copied().flatten(), v),
            None => v,
        }
    }
}

/// How many decimals a power is shown to where nothing else says: two of a kilowatt, none of a Btu/h.
fn power_places(units: Units) -> u8 {
    if units.imperial() { 0 } else { 2 }
}

impl Reckoning<'_> {
    /// Calculated field `f` worked out, its fields' values from `get`; nothing where it comes to none.
    fn worked(&self, m: &Model, f: &Formula, get: &mut dyn FnMut(&str) -> Value) -> Value {
        let words = [m.language.word("Yes"), m.language.word("No")];
        let kinds = |n: &str| self.kind(n);
        match (formula::eval(f.text, &formula::With { units: f.units, kinds: &kinds, words }, f.kind, get), f.kind) {
            (Ok(formula::Val::Text(s)), _) if s.is_empty() => Value::Null,
            (Ok(formula::Val::Text(s)), _) => Value::String(s),
            (Ok(formula::Val::Number(x)), Kind::YesNo) => Value::Bool(x != 0.0),
            (Ok(formula::Val::Number(x)), Kind::Area | Kind::Volume) if f.units.is_some() => serde_json::json!(finer(x)),
            (Ok(formula::Val::Number(x)), _) => serde_json::json!(fine(x)),
            (Err(_), _) => Value::Null,
        }
    }
}

/// `v`, of a column holding `kind` in `format`, as the number its cell shows: the one a person adds up from the sheet.
fn as_shown(m: &Model, kind: Kind, format: Option<&FieldFormat>, v: Value) -> Value {
    let Some(x) = v.as_f64() else { return v };
    let places = format.and_then(|f| f.decimals);
    let to = |x: f64, places: u8| format!("{x:.*}", usize::from(places)).parse::<f64>().unwrap_or(x);
    let (units, display) = in_unit(m.units, &m.display, kind, format);
    let (units, display) = (units, &*display);
    let r = match kind {
        Kind::Length => {
            let x = m.rounding.map_or(x, |digits| units.round_before(x, digits));
            if format.is_some_and(|f| f.feet_inches == Some(true)) && units.imperial() {
                // Lettered as a size, finer than the project shows its lengths.
                fine(crate::size_text::to_finest(x))
            } else {
                units.parse(&units.length_to(x, places.or(m.decimals))).map_or(x, fine)
            }
        }
        Kind::Area => {
            let per = 1.0 / display.area(units, 1e6).0;
            finer(to(display.area(units, x * 1e6).0, places.unwrap_or(2)) * per)
        }
        Kind::Volume => {
            let per = 1.0 / display.volume(units, 1e9).0;
            finer(to(display.volume(units, x * 1e9).0, places.unwrap_or(3)) * per)
        }
        Kind::Number => {
            let scale = 10f64.powi(i32::from(places.unwrap_or(2)));
            (x * scale).round() / scale + 0.0
        }
        Kind::Power => {
            let per = m.units.power(1.0).0;
            finer(to(x * per, places.unwrap_or(power_places(m.units))) / per)
        }
        Kind::Airflow => {
            let per = m.units.airflow(1.0).0;
            finer(to(x * per, places.unwrap_or(0)) / per)
        }
        Kind::Text | Kind::YesNo | Kind::Image => return v,
    };
    if r.is_finite() { serde_json::json!(r) } else { v }
}

struct Row<'a> {
    m: &'a Model,
    e: &'a Element,
    /// The category of the schedule it is a row of: `e`'s, but for a mass floor, which is a row of a mass.
    cat: &'a str,
    json: Value,
    by: &'a Reckoning<'a>,
    /// What its element belongs to.
    belongs: &'a dyn belongs::Above,
    done: BTreeMap<String, Value>,
}

impl Row<'_> {
    /// Field `name`'s value; `null` where it has none.
    fn get(&mut self, name: &str) -> Value {
        self.value(name, &mut Vec::new())
    }

    fn value(&mut self, name: &str, path: &mut Vec<String>) -> Value {
        if let Some(v) = self.done.get(name) {
            return v.clone();
        }
        let by = self.by;
        let v = match by.formulas.get(name) {
            // Read at check; here, a field with no value leaves it with none.
            Some(_) if path.iter().any(|p| p == name) || path.len() >= family::MAX_CHAIN => Value::Null,
            Some(f) => {
                path.push(name.to_string());
                let v = match f.units {
                    Some(units) => {
                        // A column shown in other units than the formula's has no number there to check it by: its exact one.
                        let here = reckon::FormulaUnits::of(self.m);
                        let other = |n: &str| match by.kind(n) {
                            Kind::Length => units.length != here.length,
                            Kind::Area => units.area != here.area,
                            Kind::Volume => units.volume != here.volume,
                            _ => false,
                        };
                        by.worked(self.m, f, &mut |n: &str| {
                            let exact = other(n) && !by.formulas.contains_key(n);
                            if exact { self.own(n, true) } else { self.read(n, path) }
                        })
                    }
                    None => by.worked(self.m, f, &mut |n: &str| self.input(n, path)),
                };
                path.pop();
                v
            }
            None => self.own(name, true),
        };
        self.done.insert(name.to_string(), v.clone());
        v
    }

    /// Field `name` as a formula reads it: the number its cell shows, where the schedule calculates with those.
    fn read(&mut self, name: &str, path: &mut Vec<String>) -> Value {
        let v = self.value(name, path);
        // An area's cell shows it rounded before its column's format does.
        let own = self.cat == "area" && name == "Area" && self.by.shown.is_some() && !self.by.formulas.contains_key(name);
        let v = match v.as_f64().filter(|_| own) {
            Some(m2) => rounded_area(self.m, m2),
            None => v,
        };
        self.by.counted(self.m, name, v)
    }

    /// Field `name` as a formula reads it: a calculated one's own value, any other's as `elements` tells it (an area to
    /// 0.01 m²), which formulas were written on and keep their results by.
    fn input(&mut self, name: &str, path: &mut Vec<String>) -> Value {
        if self.by.formulas.contains_key(name) { self.read(name, path) } else { self.own(name, false) }
    }

    /// Field `name` that isn't calculated: its element's, or that of what its element belongs to ([`belongs`]).
    fn own(&self, name: &str, exact: bool) -> Value {
        match belongs::split(name).filter(|_| !own_field(self.cat, name) && !self.m.parameters.contains_key(name)) {
            Some((source, field)) => self.belongs.value(self.e, &self.json, source, field),
            None => self.field_of(self.cat, name, exact),
        }
    }

    /// Category `cat`'s field `name` of its element: its own, a project parameter's, or its family's. Its measures are
    /// unrounded where `exact`, else as `elements` tells them.
    fn field_of(&self, cat: &str, name: &str, exact: bool) -> Value {
        let (m, j) = (self.m, &self.json);
        if cat == "sheet"
            && let Some(v) = register::value(j, name)
        {
            return v;
        }
        if let Some((_, kind, from)) = own(cat).1.iter().find(|(n, _, _)| *n == name) {
            let number = |v: Option<&Value>| v.and_then(Value::as_f64).unwrap_or(0.0);
            let measured = |k: &str| match j.get(EXACT).and_then(|x| x.get(k)).and_then(Value::as_f64) {
                Some(x) if exact => finer(x),
                _ => number(j.get(k)),
            };
            // A room without a place has no size, rather than one of zero.
            let unplaced = matches!(self.e, Element::UnplacedRoom(_));
            if unplaced && *kind != Kind::Text && matches!(from, From::Key(_) | From::Metres(_)) {
                return Value::Null;
            }
            return match *from {
                From::Placed => Value::Bool(!unplaced),
                From::Key(k) if matches!(kind, Kind::Text) => match j.get(k) {
                    Some(Value::String(s)) if s.is_empty() => Value::Null,
                    Some(v) => v.clone(),
                    None => Value::Null,
                },
                // An area no loop closes round has no number, which is no zero.
                From::Key(k) if matches!(self.e, Element::Area(_)) && j.get(k).is_none_or(Value::is_null) => Value::Null,
                // What the irrigation can't work out is blank, not none of it.
                From::Key(k) if cat.starts_with("irrigation") && j.get(k).is_none_or(Value::is_null) => Value::Null,
                From::Key("length") if matches!(self.e, Element::RevisionCloud(_)) => Value::Null,
                From::Key(k) => serde_json::json!(measured(k)),
                From::Held(k) => j.get(k).cloned().unwrap_or(Value::Null),
                // A base plate is on nothing the model has.
                From::Ref(k) if matches!(self.e, Element::Connection(_)) && j.get(k).is_none_or(Value::is_null) => Value::Null,
                From::Ref(k) => {
                    let to = j.get(k).and_then(|g| serde_json::from_value::<crate::model::Guid>(g.clone()).ok());
                    serde_json::json!(to.and_then(|g| m.elements.id(g)).map_or(0.0, |id| id as f64))
                }
                From::Level | From::TopLevel => j
                    .get(if matches!(from, From::Level) { "level" } else { "top_level" })
                    .and_then(|l| serde_json::from_value::<crate::model::Guid>(l.clone()).ok())
                    .and_then(|l| m.level(l))
                    .map_or(Value::Null, |l| Value::String(l.name.clone())),
                From::Metres(k) => serde_json::json!(fine(measured(k) * 1000.0)),
                From::PathLength => {
                    let path: Vec<crate::geom::P2> = j.get("path").and_then(|p| serde_json::from_value(p.clone()).ok()).unwrap_or_default();
                    serde_json::json!(fine(path.windows(2).map(|w| w[0].dist(w[1])).sum::<f64>()))
                }
                // One, but for a row that stands for more: a planting area's plants of one type.
                From::Count => serde_json::json!(j.get(crate::plants::schedule::ROW_COUNT).and_then(Value::as_f64).unwrap_or(1.0)),
                From::Flag(k) => Value::Bool(j.get(k).and_then(Value::as_bool).unwrap_or(false)),
                From::Operation => j
                    .get("operation")
                    .and_then(Value::as_str)
                    .and_then(crate::model::Operation::parse)
                    .map_or(Value::Null, |op| Value::String(m.language.word(op.label()).to_string())),
                // Its parameter of that name, or its wall's for a door or window with none; a phase it holds none of
                // is the project's first.
                From::Param => match phasing::value(m, self.e, name) {
                    Some(v) if !v.is_empty() => Value::String(v.to_string()),
                    _ if name == phasing::CREATED => m.phases.first().map_or(Value::Null, |p| Value::String(p.clone())),
                    _ => Value::Null,
                },
                From::Category => Value::String(crate::graphics::named_category(m, self.e).to_string()),
                From::Material => self.material(),
                From::MaterialDensity => self
                    .material_name()
                    .and_then(|n| m.materials.get(&n))
                    .map(|mat| mat.density)
                    .filter(|&d| d > 0.0)
                    .map_or(Value::Null, |d| serde_json::json!(fine(d))),
                From::MaterialGrade => self
                    .material_name()
                    .and_then(|n| m.materials.get(&n))
                    .and_then(|mat| mat.grade.as_deref())
                    .filter(|g| !g.is_empty())
                    .map_or(Value::Null, |g| Value::String(g.to_string())),
                From::FamilyArea(k) => {
                    j.get("values").and_then(|v| v.get(k)).and_then(Value::as_f64).map_or(Value::Null, |x| serde_json::json!(fine(x / 1e6)))
                }
                From::Shared => self.shared(name, *kind, exact),
            };
        }
        // A family's own first: where a project parameter has the name too, the family's is tied to it, and is its value here.
        if let Some(p) = m.family_of(self.e).and_then(|f| f.parameters.iter().find(|p| p.name == name)) {
            let v = j.get("values").and_then(|v| v.get(name)).cloned().unwrap_or(Value::Null);
            return match (p.kind, v.as_f64()) {
                (family::Kind::YesNo, Some(x)) => Value::Bool(x != 0.0),
                // A family's areas and volumes are in mm² and mm³; schedules show m² and m³.
                (family::Kind::Area, Some(x)) => serde_json::json!(fine(x / 1e6)),
                (family::Kind::Volume, Some(x)) => serde_json::json!(fine(x / 1e9)),
                // A price, its exact decimal as a number; a picture, by the name it came in with.
                (family::Kind::Currency, _) => {
                    v.as_str().and_then(|a| family::Currency::parse(a).ok()).map_or(Value::Null, |a| serde_json::json!(a.number()))
                }
                (family::Kind::Image, _) => {
                    v.as_str().and_then(|k| m.images.get(k)).map_or(Value::Null, |p| Value::String(p.name().to_string()))
                }
                // A family type (T24) as `Family : Type`.
                (family::Kind::FamilyType, _) => match (v.get("family").and_then(Value::as_str), v.get("type").and_then(Value::as_str)) {
                    (Some(f), Some(t)) => Value::String(format!("{f} : {t}")),
                    _ => Value::Null,
                },
                (k, _) if k.text() && v.as_str() == Some("") => Value::Null,
                _ => v,
            };
        }
        // A host-cutting family's opening area is worked out with its values, not a parameter of its own.
        if matches!(cat, "component" | "door" | "window")
            && name == crate::family::OPENING_AREA
            && let Some(x) = j.get("values").and_then(|v| v.get(name)).and_then(Value::as_f64)
        {
            return serde_json::json!(fine(x / 1e6));
        }
        if let Some(p) = m.parameters.get(name).filter(|p| p.categories.iter().any(|c| c == cat)) {
            return match crate::parameters::value_of(m, self.e, name, p) {
                // A picture goes by its name.
                Some(v) if p.kind == ParameterKind::Image => crate::photos::name(m, v).map_or(Value::Null, |n| Value::String(n.into())),
                Some(v) => v.clone(),
                // Unset, a yes or no is no, as the palette shows it.
                None if p.kind == ParameterKind::YesNo => Value::Bool(false),
                None => Value::Null,
            };
        }
        // What the row it picks says.
        if let Some(l) = crate::key_tables::look(m, cat, name) {
            return crate::key_tables::value(m, self.e, &l);
        }
        if over_level(m, cat, name) {
            return m.elevation_from_level(self.e).map_or(Value::Null, |x| serde_json::json!(x));
        }
        if name == "Level" && LEVEL_WORKED_OUT.contains(&cat) {
            let level = match self.e {
                Element::Toposurface(t) => t.lowest().and_then(|z| m.stands_on(z)),
                e => m.level_of(e),
            };
            return level.and_then(|l| m.level(l)).map_or(Value::Null, |l| Value::String(l.name.clone()));
        }
        if head_height(m, cat, name) {
            return j.get("head_height").cloned().unwrap_or(Value::Null);
        }
        // A room that isn't enclosed, or has no place, has none, rather than one of zero.
        if let Some((_, kind, key)) = finish(m, cat, name) {
            let of = if exact { j.get(EXACT).and_then(|x| x.get(key)) } else { j.get(key) };
            return of.and_then(Value::as_f64).map_or(Value::Null, |x| {
                if *kind == Kind::Length { serde_json::json!(fine(x * 1000.0)) } else { serde_json::json!(finer(x)) }
            });
        }
        if crate::window_units::fields(m, cat).any(|(n, _)| n == name) {
            return j.get("id").and_then(Value::as_u64).map_or(Value::Null, |id| m.window_unit_field(id, name));
        }
        Value::Null
    }

    /// Field `name`, holding `kind`, as its element's own category has it; else an area worked out from its sizes.
    fn shared(&self, name: &str, kind: Kind, exact: bool) -> Value {
        let cat = self.m.filed_category(self.e);
        if own(cat).1.iter().any(|(n, k, _)| *n == name && *k == kind) {
            return self.field_of(cat, name, exact);
        }
        // Its mark and comments by what the project calls them, and how high it is over its level.
        if let Some(name) = crate::type_mark::named(self.m, name) {
            return self.field_of(cat, name, exact);
        }
        if name == FROM_LEVEL {
            return self.field_of(cat, name, exact);
        }
        let by = |a: &str, b: &str| match (self.field_of(cat, a, exact).as_f64(), self.field_of(cat, b, exact).as_f64()) {
            (Some(x), Some(y)) => serde_json::json!(fine(x * y / 1e6)),
            _ => Value::Null,
        };
        match (cat, name) {
            ("wall", "Area") => by("Length", "Height"),
            ("door" | "window", "Area") => by("Width", "Height"),
            _ => Value::Null,
        }
    }

    /// What its element is made of: its structure layer's material, or its thickest's (a floor's of its own composition, the
    /// others' of their type); a run's type's; or its family's first material parameter's value.
    fn material_name(&self) -> Option<String> {
        let (m, e) = (self.m, self.e);
        let ty = self.json.get("type").and_then(Value::as_str).unwrap_or_default();
        let layers = match e.category() {
            "wall" => match e {
                Element::Wall(w) => Some(m.wall_layers_at(w, None)),
                _ => m.types.wall.get(ty).map(|t| Cow::Borrowed(t.layers.as_slice())),
            },
            // A floor's in the last phase, which may be its own composition and not its type's.
            "floor" | "hardscape" => match e {
                Element::Floor(f) => Some(m.floor_layers_at(f, None)),
                _ => None,
            },
            "roof" => m.types.roof.get(ty).map(|t| Cow::Borrowed(t.layers.as_slice())),
            "ceiling" => match e {
                Element::Ceiling(c) => Some(m.ceiling_layers_at(c, None)),
                _ => m.types.ceiling.get(ty).map(|t| Cow::Borrowed(t.layers.as_slice())),
            },
            "soffit" => m.types.soffit.get(ty).map(|t| Cow::Borrowed(t.layers.as_slice())),
            "toposolid" => m.types.toposolid.get(ty).map(|t| Cow::Borrowed(t.layers.as_slice())),
            _ => None,
        };
        // Not one that comes down in that phase.
        let named = |l: &&crate::model::Layer| !l.material.trim().is_empty() && !l.demolished;
        let name = match layers {
            Some(ls) => ls
                .iter()
                .filter(named)
                .find(|l| matches!(l.function, crate::model::Function::Structure))
                .or_else(|| ls.iter().filter(named).max_by(|a, b| a.thickness.total_cmp(&b.thickness)))
                .map(|l| l.material.clone()),
            None => match (m.run_type(e).map(|t| &t.material).or_else(|| m.column_type(e).map(|t| &t.material)), e.family()) {
                (Some(material), _) => Some(material.clone()),
                (None, Some(_)) => m.family_of(e).and_then(|f| {
                    f.parameters
                        .iter()
                        .filter(|p| p.kind == family::Kind::Material)
                        .find_map(|p| self.json.get("values")?.get(&p.name)?.as_str().map(String::from))
                }),
                _ => None,
            },
        };
        name.filter(|n| !n.trim().is_empty())
    }

    fn material(&self) -> Value {
        self.material_name().map_or(Value::Null, Value::String)
    }
}

/// `x` to the millionth, so sums and formulas come out as written.
fn fine(x: f64) -> f64 {
    let r = (x * 1e6).round() / 1e6 + 0.0;
    if r.is_finite() { r } else { x }
}

/// `x` to the billionth: an area in m² to 0.001 mm², so 450 sq ft comes back as 450 and not a hair over.
fn finer(x: f64) -> f64 {
    let r = (x * 1e9).round() / 1e9 + 0.0;
    if r.is_finite() { r } else { x }
}

/// What a row's value of a field holding `kind` sorts, groups and compares with its group's by: a length to 0.1 mm, an area to 0.01 m²
/// and a volume to 0.001 m³, so what two alike elements differ by past that doesn't part them.
fn alike(kind: Option<Kind>, v: &Value) -> Value {
    let places = match kind {
        Some(Kind::Length) => 1e1,
        Some(Kind::Area) => 1e2,
        Some(Kind::Volume) => 1e3,
        _ => return v.clone(),
    };
    v.as_f64().map_or_else(|| v.clone(), |x| serde_json::json!((x * places).round() / places))
}

/// Revision fields that are independent of where the cloud is drawn. These may also be read while laying out a view.
pub(crate) fn project_cloud_facts(m: &Model, _id: Id, cloud: &crate::revisions::ElementCloud) -> impl Iterator<Item = (String, Value)> {
    let revision = m.revision(cloud.revision);
    let number = revision.and_then(|(i, _)| m.revision_numbers().into_iter().nth(i));
    let text = |read: fn(&crate::revisions::Revision) -> &str| revision.map(|(_, r)| read(r));
    [
        ("revision_number", serde_json::json!(number)),
        ("revision_date", serde_json::json!(text(|r| &r.date))),
        ("issued_to", serde_json::json!(text(|r| &r.issued_to))),
        ("issued_by", serde_json::json!(text(|r| &r.issued_by))),
        ("show", serde_json::json!(cloud.show)),
    ]
    .into_iter()
    .map(|(key, value)| (key.to_string(), value))
}

/// The viewports that show each project cloud, computed once for a schedule that needs them.
fn project_cloud_placements(m: &Model) -> BTreeMap<Id, Vec<(crate::ids::Guid, crate::ids::Guid)>> {
    let mut placements: BTreeMap<Id, Vec<_>> = BTreeMap::new();
    for at in m.rare("viewport") {
        let Some(Element::Viewport(vp)) = m.elements.get(at) else { continue };
        for id in m.marks_in_viewport(at).into_values().flatten() {
            placements.entry(id).or_default().push((vp.sheet, vp.view));
        }
    }
    placements
}

/// Facts derived from placements are only needed while making schedule rows.
fn project_cloud_placement_facts(
    m: &Model,
    cloud: &crate::revisions::ElementCloud,
    placements: &[(crate::ids::Guid, crate::ids::Guid)],
    json: &mut Value,
) {
    let Some(o) = json.as_object_mut() else { return };
    let mut sheets = BTreeMap::new();
    let mut views = BTreeSet::new();
    for &(on, view) in placements {
        if let Some(sheet) = m.sheet(on) {
            sheets.insert(&sheet.number, (on, sheet.name.as_str()));
        }
        if let Some(name) = m.view_name(view) {
            views.insert(name);
        }
    }
    if let Some(scope) = &cloud.views {
        views.extend(scope.iter().filter_map(|view| m.view_name(*view)));
    }
    let number = sheets.keys().map(|s| s.as_str()).collect::<Vec<_>>().join(", ");
    let name = sheets.values().map(|(_, name)| *name).collect::<Vec<_>>().join(", ");
    o.insert("sheet_number".into(), serde_json::json!(number));
    o.insert("sheet_name".into(), serde_json::json!(name));
    o.insert("view_name".into(), serde_json::json!(views.into_iter().collect::<Vec<_>>().join(", ")));
    if m.revisions_by_sheet && m.revision(cloud.revision).is_some_and(|(_, r)| r.number.is_none()) {
        let mut numbers = Vec::new();
        for (sheet, _) in sheets.into_values() {
            if let Some(n) = m.revision_number(cloud.revision, sheet)
                && !n.is_empty()
                && !numbers.contains(&n)
            {
                numbers.push(n);
            }
        }
        o.insert("revision_number".into(), serde_json::json!(numbers.join(", ")));
    }
}

/// What schedule `sc` of category `cat` has a row for, each with its JSON: an element of the category, or of the categories
/// a multi-category one lists. Of mass floors, a mass at each level it crosses, with its floor area there, its perimeter
/// and the volume up to the next such level or its top.
fn sources<'a>(m: &'a Model, cat: &str, on: Option<Id>) -> Vec<(Id, &'a Element, Value)> {
    if cat == crate::revisions::LIST {
        return revisions(m, on);
    }
    if matches!(cat, "curtainpanel" | "mullion") {
        return curtain_parts(m, cat);
    }
    if cat == "fascia" {
        return fascias(m);
    }
    if cat == keynotes::KEYNOTE {
        return keynotes::rows(m);
    }
    if cat == "view" {
        return lists::views(m);
    }
    if cat == "materiallayer" {
        return lists::materials(m);
    }
    if cat == "gutter" {
        return gutters(m);
    }
    if cat == "wallsweep" {
        return wall_sweeps(m);
    }
    if cat == "framingmember" {
        return framing_members(m);
    }
    if cat == "stairstorey" {
        return crate::stairs::numbers::rows(m);
    }
    if cat == "planting" {
        return crate::plants::schedule::rows(m);
    }
    if cat == "irrigationzone" {
        return crate::irrigation::runtime::rows(m);
    }
    let mut out = Vec::new();
    for (&id, e) in &m.elements {
        let Element::Mass(ms) = e else { continue };
        for (level, z, up) in m.mass_slices(ms) {
            let outline = m.mass_outline(ms, z);
            let (area, perimeter) = (crate::geom::area(&outline).abs(), crate::geom::perimeter(&outline));
            let volume = m.mass_volume(ms, z, z + up);
            out.push((
                id,
                e,
                serde_json::json!({
                    "id": id, "mass": ms.name, "level": level, "area_m2": crate::commands::m2(area),
                    "perimeter_m": (perimeter / 10.0).round() / 100.0, "volume_m3": (volume / 1e7).round() / 100.0,
                    EXACT: {"area_m2": area / 1e6, "perimeter_m": perimeter / 1e3, "volume_m3": volume / 1e9},
                }),
            ));
        }
    }
    out
}

/// A row for each revision of the project's current system, in the list's order, or of those sheet `on` has; each by its own id. A revision
/// is no element, and nothing of a row of them reads the one it comes with.
fn revisions(m: &Model, on: Option<Id>) -> Vec<(Id, &Element, Value)> {
    let Some((_, any)) = m.elements.iter().next() else { return Vec::new() };
    let numbers = on.map_or_else(|| m.revision_numbers(), |s| m.revision_numbers_on(s));
    let on: Option<BTreeSet<usize>> = on.map(|s| m.revisions_on(s).into_iter().collect());
    let listed = m.current_revisions().filter(|(i, _)| on.as_ref().is_none_or(|on| on.contains(i)));
    listed
        .map(|(i, r)| {
            let json = serde_json::json!({
                "sequence": m.revision_sequence(i), "number": numbers.get(i), "date": r.date, "description": r.description, "issued": r.issued,
                "issued_to": r.issued_to, "issued_by": r.issued_by,
            });
            (r.id, any, json)
        })
        .collect()
}

/// The rows of truss `id`, whose JSON is `facts`: one, or of a run whose trusses differ one for each kind there is, with how many of it.
fn trusses(m: &Model, id: Id, facts: Value) -> Vec<Value> {
    let Some(Element::Truss(t)) = m.elements.get(id) else { return vec![facts] };
    let worked = crate::truss::worked(m, id);
    let (Some(ty), Some(Ok(laid))) = (m.types.truss.get(&t.type_name), worked.as_deref()) else { return vec![facts] };
    let kinds = laid.alike();
    let one = kinds.len() == 1;
    let row = |x: &crate::truss::Alike| {
        let mut row = facts.clone();
        if let Some(o) = row.as_object_mut() {
            o.insert(crate::plants::schedule::ROW_COUNT.into(), serde_json::json!(x.numbers.len()));
            if !one {
                crate::commands::truss_kind(o, m, ty, t, x);
            }
        }
        row
    };
    kinds.iter().map(row).collect()
}

/// A row for each fascia of the project's roofs: its type, length along its origin, mark and roof.
fn fascias(m: &Model) -> Vec<(Id, &Element, Value)> {
    let mut out = Vec::new();
    for id in m.rare("roof") {
        let Some(e @ Element::Roof(r)) = m.elements.get(id) else { continue };
        for (n, f) in r.fascias.iter().enumerate() {
            let json = serde_json::json!({
                "id": f.id, "type": f.type_name, "length": crate::fascia::length(m, id, n), "mark": f.mark, "roof": id,
                "level": r.level,
            });
            out.push((id, e, json));
        }
    }
    out
}

/// A row for each gutter of the project's roofs: its type, length along its eaves, mark and roof.
fn gutters(m: &Model) -> Vec<(Id, &Element, Value)> {
    let mut out = Vec::new();
    for id in m.rare("roof") {
        let Some(e @ Element::Roof(r)) = m.elements.get(id) else { continue };
        for (n, g) in r.gutters.iter().enumerate() {
            let json = serde_json::json!({
                "id": g.id, "type": g.type_name, "length": crate::gutter::length(m, id, n), "mark": g.mark, "roof": id,
                "level": r.level,
            });
            out.push((id, e, json));
        }
    }
    out
}

/// A row for each panel or each mullion of the project's curtain walls.
fn curtain_parts<'a>(m: &'a Model, cat: &str) -> Vec<(Id, &'a Element, Value)> {
    use crate::curtain::{self, Address, PartKind};
    let kind = if cat == "mullion" { PartKind::Mullion } else { PartKind::Panel };
    let mut out = Vec::new();
    for (&id, e) in &m.elements {
        let Element::Wall(w) = e else { continue };
        if curtain::pattern(m, w).is_none() {
            continue;
        }
        let laid = curtain::layout(m, w);
        for p in &laid.parts {
            let Some(s) = laid.shapes.get(p.shape as usize).filter(|s| s.kind == kind) else { continue };
            let [along, up, across] = s.size;
            let json = match kind {
                PartKind::Panel => serde_json::json!({
                    "id": id, "host": id, "type": s.type_name, "width": along, "height": up, "thickness": across,
                    "area_m2": crate::commands::m2(along * up), EXACT: {"area_m2": along * up / 1e6},
                }),
                PartKind::Mullion => {
                    let length = if matches!(p.address, Address::Vertical { .. } | Address::Corner { .. }) { up } else { along };
                    serde_json::json!({"id": id, "host": id, "type": s.type_name, "length": length})
                }
            };
            out.push((id, e, json));
        }
    }
    out
}

/// A row for each measured sweep, picked through its host wall.
fn wall_sweeps(m: &Model) -> Vec<(Id, &Element, Value)> {
    use crate::walls::sweeps::quantity;

    let index = m.wall_index();
    let mut out = Vec::new();
    for (&id, e) in &m.elements {
        let Element::Wall(w) = e else { continue };
        for sweep in &w.sweeps {
            let Some(q) = quantity::measure(m, id, w, sweep, Some(&index)) else { continue };
            out.push((
                id,
                e,
                serde_json::json!({
                    "id": sweep.id, "host": id, "profile": sweep.profile, "type": sweep.type_name, "level": w.level,
                    "length": fine(q.length), "volume_m3": fine(q.volume / 1e9),
                }),
            ));
        }
    }
    out
}

/// [`table`], kept with the model for the state its elements are in: what a view asks of it on every repaint. `view` names
/// the schedule `sc` is: the element's id, or `None` for a schedule every project has. A command's copy of the model makes
/// the table again.
pub fn table_kept(m: &Model, view: Option<Id>, sc: &Schedule) -> Result<Arc<Table>, String> {
    table_kept_on(m, view, sc, None)
}

/// [`table_kept`] as sheet `on` has it: another table there only for one that lists what its sheet's plans show,
/// or its sheet's revisions.
pub fn table_kept_on(m: &Model, view: Option<Id>, sc: &Schedule, on: Option<Id>) -> Result<Arc<Table>, String> {
    let on = on.filter(|_| sc.by_sheet() || sc.visible_in.as_ref().is_some_and(VisibleIn::is_sheet));
    // Its rows are the schedule's, whatever sheet asks: what the sheet's plans don't show is left out of them after.
    let own = key_of(m, view, sc);
    let key = match (view, on) {
        (Some(id), Some(sheet)) => TableKey::OnSheet(m.guid(id), m.guid(sheet)),
        // One that isn't in the model yet is nobody's to keep by sheet.
        (None, Some(_)) => return table_on(m, sc, on).map(Arc::new),
        (_, None) => own.clone(),
    };
    if reads_types(sc) {
        return rows::settled(m, &key, sc, on);
    }
    m.derived.kept_table(&m.elements, key, || rows::table(m, &own, sc, on))
}

/// Whether an edit of a type or a material reaches schedule `sc` other than through the elements' state its table is kept by: a
/// takeoff reads the materials' densities and the types' layers, a sweep, a fascia and a gutter their profile's family and their type,
/// a keynote legend its table and the tags, areas their types' sets and total groups.
/// The project's revisions are no elements either, and what a cloud or a sheet says of them follows the list.
/// [`rows::settled`] is told of it.
fn reads_types(sc: &Schedule) -> bool {
    sc.takeoff.is_some()
        || sc.linked
        || sc.embed.is_some()
        || scope::phased(sc)
        || matches!(
            category(&sc.of).as_str(),
            "wallsweep"
                | "fascia"
                | "gutter"
                | "area"
                | "sheet"
                | "view"
                | "materiallayer"
                | keynotes::KEYNOTE
                | crate::revisions::LIST
                | crate::revisions::CLOUD
        )
}

fn key_of(m: &Model, view: Option<Id>, sc: &Schedule) -> TableKey {
    match view {
        Some(id) => TableKey::Element(m.guid(id)),
        None => TableKey::Builtin(sc.of.clone()),
    }
}

/// [`table_kept`] with the columns its hidden fields would have, a column for each of [`fields_of`] in turn: what a window shows
/// while the schedule is worked on, the hidden ones dimmed. No sheet or file has them.
pub fn table_with_hidden(m: &Model, view: Option<Id>, sc: &Schedule) -> Result<Arc<Table>, String> {
    if sc.takeoff.is_some() || !sc.fields.iter().any(|f| f.hidden) {
        return table_kept(m, view, sc);
    }
    let mut all = sc.clone();
    all.fields.iter_mut().for_each(|f| f.hidden = false);
    let key = TableKey::WithHidden(Box::new(key_of(m, view, sc)));
    if reads_types(sc) {
        return rows::settled(m, &key, &all, None);
    }
    m.derived.kept_table(&m.elements, key.clone(), || rows::table(m, &key, &all, None))
}

/// The fields of schedule `sc`, hidden ones too: those it chose, or its category's.
pub fn fields_of(sc: &Schedule) -> Vec<Field> {
    chosen(sc, &category(&sc.of))
}

/// Whether field `name` is measured from solids or from the bars and members round its element ([`crate::commands::Parts`]).
fn measured(name: &str) -> bool {
    let from = |own: &[Own]| own.iter().any(|(n, _, from)| *n == name && matches!(from, From::Key(k) if MEASURED.contains(k)));
    from(SHARED.2) || OWN.iter().any(|(_, _, own)| from(own))
}

/// The values of an element's JSON [`measured`] says.
const MEASURED: &[&str] =
    &["area_m2", "openings_area_m2", "plan_area_m2", "volume_m3", "weight_kg", "formwork_m2", "rebar_kg", "rebar_ratio"];

/// A row for each member of each framed wall, floor and roof, each its host's: what the member is, its section as sawn (`38 x 89`,
/// a header of two plies `2 x 38 x 184`, in mm whatever the project's units), its cut length to the millimetre and the stock
/// length it is cut from (0 where it is longer than all of them).
fn framing_members(m: &Model) -> Vec<(Id, &Element, Value)> {
    // To the millimetre, as the cut list has them: a header cut to fit is 153.4567 deep.
    let number = |x: f64| format!("{:.0}", x.round());
    let mut out = Vec::new();
    for (&id, e) in &m.elements {
        let (type_name, level) = match e {
            Element::Wall(w) if m.wall_framing(w).is_some() => (&w.type_name, w.level),
            Element::Floor(f) if m.floor_framing(f).is_some() => (&f.type_name, f.level),
            Element::Roof(r) if m.roof_framing(r).is_some() => (&r.type_name, r.level),
            _ => continue,
        };
        let Ok(Some(f)) = crate::framing::of(m, id) else { continue };
        let ft = m.types.framing.get(&f.type_name);
        let text = |x: &Option<String>| x.as_deref().map_or(Value::Null, |x| Value::String(x.trim().to_string()));
        for member in &f.members {
            // A wall's header is keyed by its opening's GUID (`<guid>/header`): that opening, and the header's length as its width.
            let opening = (member.role == crate::framing::Role::Header)
                .then(|| member.key.strip_suffix("/header"))
                .flatten()
                .and_then(|g| serde_json::from_value::<crate::model::Guid>(Value::String(g.to_string())).ok())
                .and_then(|g| match m.elements.get(g) {
                    // As people know it: its mark, else its type's name.
                    Some(Element::Door(o) | Element::Window(o)) => {
                        Some(if o.mark.trim().is_empty() { o.type_name.clone() } else { o.mark.trim().to_string() })
                    }
                    _ => None,
                });
            let mark = crate::framing::edit::of(m, id, &member.key).and_then(|e| e.mark.clone());
            let [t, d] = member.section;
            let section = match member.plies {
                1 => format!("{} x {}", number(t), number(d)),
                n => format!("{n} x {} x {}", number(t), number(d)),
            };
            let length = member.length.round();
            out.push((
                id,
                e,
                serde_json::json!({
                    "id": id, "host": f.host, "host_type": type_name, "framing_type": f.type_name, "role": member.role.name(),
                    "section": section, "length": length, "stock": crate::framing::stock(member.length, &f.stock), "level": level,
                    "key": member.key,
                    "size": crate::framing::tags::size_text_plain(m, &f, member), "species": ft.map_or(Value::Null, |t| text(&t.species)),
                    "grade": ft.map_or(Value::Null, |t| text(&t.grade)), "plies": member.plies, "mark": mark,
                    "opening": opening, "width": opening.map(|_| length),
                }),
            ));
        }
    }
    out
}

/// What to say of `sc`'s older formulas, which read lengths in mm, areas in m² and volumes in m³, where the project counts
/// what they read in something else: `Area / 150` is then wrong with nothing on the sheet to show it.
pub fn older_formulas(m: &Model, sc: &Schedule) -> Vec<String> {
    let now = reckon::FormulaUnits::of(m);
    let available = fields_for(m, &category(&sc.of), sc);
    let mut out = Vec::new();
    for f in sc.fields.iter().filter(|f| f.units.is_none()) {
        let Some(names) = f.formula.as_deref().and_then(|t| formula::names(t).ok()) else { continue };
        let misread = names.iter().any(|n| {
            let calculated = sc.fields.iter().find(|o| o.name == *n && o.formula.is_some()).map(|o| o.kind.unwrap_or_default());
            match calculated.or_else(|| available.iter().find(|(a, _)| a == n).map(|(_, k)| *k)) {
                Some(Kind::Length) => now.length != Units::Millimetres,
                Some(Kind::Area) => now.area != crate::units::AreaUnit::SquareMetres,
                Some(Kind::Volume) => now.volume != crate::units::VolumeUnit::CubicMetres,
                _ => false,
            }
        });
        if misread {
            out.push(format!(
                "`{}` was written in millimetres, square metres and cubic metres, and the project is in {}, {} and {}: give the \
                 field `units` once its numbers are right",
                f.name,
                now.length.name(),
                now.area.symbol(),
                now.volume.symbol()
            ));
        }
    }
    out
}

/// Schedule `sc`'s table: a column for each of its fields, a row for each element its filters keep,
/// sorted by its sort fields (by its first column unless it says; a phase field in the project's
/// order of phases) or, grouped, a row for each set of their values; its totals under them.
pub fn table(m: &Model, sc: &Schedule) -> Result<Table, String> {
    table_on(m, sc, None)
}

/// The views on sheet `sheet` that a schedule of `cat` may list what they show of ([`may_list`]), in their order.
fn views_on(m: &Model, sheet: Id, cat: &str) -> Vec<crate::ids::Guid> {
    m.on_sheet(sheet)
        .into_iter()
        .filter_map(|id| match m.elements.get(id) {
            Some(Element::Viewport(v)) if m.same(v.sheet, sheet) && may_list(m, cat, v.view) => Some(v.view),
            _ => None,
        })
        .collect()
}

/// Whether `view` is a plan: a level's, a plan view, or a detail of one.
pub fn is_plan(m: &Model, view: impl crate::ids::Key) -> bool {
    matches!(m.elements.get(m.guid(view)), Some(Element::Level(_) | Element::PlanView(_) | Element::DetailView(_)))
        && m.plan_level(view).is_some()
}

/// Whether a schedule of `cat` may list only what `view` shows: a plan; or, of a keynote legend, any view tags are put in, as a tag is
/// put in one view by hand, where a section sees elements through the building.
pub fn may_list(m: &Model, cat: &str, view: impl crate::ids::Key) -> bool {
    let view = m.guid(view);
    is_plan(m, view) || cat == keynotes::KEYNOTE && m.vertical_view(view)
}

/// What `sc` lists no more than, on sheet `on`: what its plans show, each element once, or of a keynote legend what the tags its views
/// letter say; none where it lists everything.
fn listed_only(m: &Model, sc: &Schedule, on: Option<Id>) -> Option<BTreeSet<Id>> {
    let cat = category(&sc.of);
    let views: Vec<(crate::ids::Guid, bool)> = match sc.visible_in.as_ref()? {
        // A sheet draws every plan on it as a floor plan.
        VisibleIn::Sheet(_) => views_on(m, on?, &cat).into_iter().map(|v| (v, false)).collect(),
        VisibleIn::Views(views) => views
            .iter()
            .filter(|v| may_list(m, &cat, **v))
            .map(|v| (*v, matches!(m.elements.get(*v), Some(Element::PlanView(p)) if p.ceiling)))
            .collect(),
    };
    if cat == keynotes::KEYNOTE {
        return Some(keynotes::notes(m).lettered_in(m, views));
    }
    Some(views.into_iter().flat_map(|(v, up)| (*crate::render::shown_in_plan(m, v, up)).clone()).collect())
}

/// What to say, on screen and never on paper, of schedule `sc` on sheet `on` where the plans it lists what they show of show
/// it nothing.
pub fn nothing_shown(m: &Model, sc: &Schedule, on: Option<Id>) -> Option<String> {
    let only = listed_only(m, sc, on)?;
    let cat = category(&sc.of);
    if rows::stand_for(m, sc, &cat).iter().any(|id| only.contains(id)) {
        return None;
    }
    let said = &sc.name;
    let legend = cat == keynotes::KEYNOTE;
    Some(match sc.visible_in.as_ref()? {
        VisibleIn::Sheet(_) if legend => {
            format!("`{said}` lists only the notes tagged on its sheet, and no keynote is tagged in the views on this sheet")
        }
        VisibleIn::Views(_) if legend => format!("`{said}` lists only the notes tagged in the views it names, and none is tagged there"),
        VisibleIn::Sheet(_) => format!("`{said}` lists only what the plans on its sheet show, and no plan on this sheet shows any of it"),
        VisibleIn::Views(_) => format!("`{said}` lists only what the views it names show, and they show none of it"),
    })
}

/// [`table`] as sheet `on` has it, where it lists only what the sheet's plans show; of revisions, that sheet's alone.
pub fn table_on(m: &Model, sc: &Schedule, on: Option<Id>) -> Result<Table, String> {
    let mut t = match sc.linked && !m.loaded.is_empty() {
        true => scope::linked_table(m, sc, on)?,
        false => table_of(m, sc, on, None, &mut |maker| maker.all())?,
    };
    embed::lay(m, sc, &mut t)?;
    Ok(t)
}

/// [`table_on`], of the rows `made` gives, sorted: every one made now, or those kept from before an edit ([`rows`]).
fn table_of(
    m: &Model,
    sc: &Schedule,
    on: Option<Id>,
    links: Option<&BTreeMap<Id, String>>,
    made: &mut dyn FnMut(&rows::Maker) -> Vec<Arc<rows::Made>>,
) -> Result<Table, String> {
    if let Some(g) = &sc.graphic {
        return Ok(crate::table::graphic_schedule_text(m, g));
    }
    if let Some(t) = &sc.takeoff {
        return crate::takeoff::table(m, t);
    }
    let cat = category(&sc.of);
    if own(&cat).1.is_empty() {
        return Err(format!("no schedule of `{}`; there are schedules of: {}, {MULTI}", sc.of, categories().join(", ")));
    }
    let available = fields_for(m, &cat, sc);
    let fields: Vec<Field> = register::columns(m, &cat, chosen(sc, &cat)).into_iter().map(|(_, f)| f).collect();
    // What is worked out of the rows as they stand waits for them, and its kind is known.
    let late = fields.iter().filter(|f| f.of_row).map(|f| (f.name.as_str(), f.kind.unwrap_or_default()));
    let by = Reckoning {
        formulas: fields
            .iter()
            .filter(|f| !f.of_row)
            .filter_map(|f| {
                Some((f.name.as_str(), Formula { text: f.formula.as_deref()?, kind: f.kind.unwrap_or_default(), units: f.units }))
            })
            .collect(),
        kinds: available.iter().map(|(n, k)| (n.as_str(), *k)).chain(late).collect(),
        shown: (sc.calculate == Calculate::Shown).then(|| fields.iter().map(|f| (f.name.as_str(), f.format.as_ref())).collect()),
    };
    let app = &sc.appearance;
    let default_heading_orientation = app.heading.orientation.or(app.heading_orientation).unwrap_or_default();
    let default_total_orientation = app.total.orientation.or(app.cell.orientation).unwrap_or_default();
    let legacy_vertical = app.vertical_alignment;
    let default_cell_vertical = app.cell.vertical_alignment.or(legacy_vertical).unwrap_or_default();
    let default_total_vertical = app.total.vertical_alignment.or(app.cell.vertical_alignment).or(legacy_vertical).unwrap_or_default();
    let columns: Vec<Column> = fields
        .iter()
        .map(|f| {
            let cell_alignment = f.alignment.or(app.cell.alignment).unwrap_or_default();
            let cell_orientation = f.cell_orientation.or(app.cell.orientation).unwrap_or_default();
            let heading_vertical = f
                .heading_vertical_alignment
                .or(app.heading.vertical_alignment)
                .or(app.cell.vertical_alignment)
                .or(legacy_vertical)
                .unwrap_or_default();
            let mut format = f.format.clone();
            let mut total_format = f.total_format.clone();
            let (old_fp, old_fs) = format.as_mut().map_or((None, None), |fmt| (fmt.prefix.take(), fmt.suffix.take()));
            let (old_tp, old_ts) = total_format.as_mut().map_or((None, None), |fmt| (fmt.prefix.take(), fmt.suffix.take()));
            // A total is in its column's unit unless it has its own.
            if let (Some(t), Some(of)) = (&mut total_format, &format) {
                t.unit = t.unit.take().or_else(|| of.unit.clone());
            }
            let format = format.filter(|fmt| !fmt.is_empty());
            let total_format = total_format.filter(|fmt| !fmt.is_empty());
            Column {
                field: f.name.clone(),
                heading: f.heading.clone().unwrap_or_else(|| f.name.clone()),
                over: f.over.clone(),
                kind: match f.formula {
                    Some(_) => f.kind.unwrap_or_default(),
                    None => available.iter().find(|(n, _)| *n == f.name).map_or(Kind::Text, |(_, k)| *k),
                },
                // An area's labels and its schedule say one unit.
                unit: (cat == "area" && f.formula.is_none() && f.name == "Area").then(|| crate::areas::unit(m)),
                zero: f.zero.clone(),
                empty: f.empty.clone(),
                alignment: cell_alignment,
                cell_orientation,
                vertical_alignment: f.vertical_alignment.unwrap_or(default_cell_vertical),
                heading_alignment: f.heading_alignment.or(app.heading.alignment).unwrap_or(cell_alignment),
                heading_orientation: f.heading_orientation.unwrap_or(default_heading_orientation),
                heading_vertical_alignment: heading_vertical,
                total_alignment: app.total.alignment.unwrap_or(cell_alignment),
                total_orientation: default_total_orientation,
                total_vertical_alignment: default_total_vertical,
                middle: f.middle,
                format,
                total_format,
                prefix: f.prefix.clone().or(old_fp.clone()),
                suffix: f.suffix.clone().or(old_fs.clone()),
                total_prefix: f.prefix.clone().or(old_tp).or(old_fp),
                total_suffix: f.suffix.clone().or(old_ts).or(old_fs),
                width_mm: f.width_mm,
                heading_text_type: f.heading_text_type.clone().or_else(|| f.text_type.clone()),
                cell_text_type: f.cell_text_type.clone().or_else(|| f.text_type.clone()),
                heading_case: f.heading_case.unwrap_or_else(|| app.zone_case(Zone::Heading)),
                cell_case: f.cell_case.unwrap_or_else(|| app.zone_case(Zone::Cell)),
                total_case: app.total.case.unwrap_or_else(|| f.cell_case.unwrap_or_else(|| app.zone_case(Zone::Cell))),
                heading_border_line_style: f.heading_border_line_style.clone().or_else(|| f.border_line_style.clone()),
                cell_border_line_style: f.cell_border_line_style.clone().or_else(|| f.border_line_style.clone()),
                border_line_style: f.border_line_style.clone(),
                border_pen: f.border_pen,
                border_weight_mm: f.border_weight_mm,
            }
        })
        .collect();
    let kind_of = |n: &str| by.formulas.get(n).map(|f| f.kind).or_else(|| by.kinds.get(n).copied());
    // An area is shown rounded, by the one rule its plan's label and every total go by ([`crate::areas`]).
    let areas: Vec<usize> = (0..fields.len()).filter(|i| fields.get(*i).is_some_and(|f| of_area(&cat, f))).collect();
    let sort: Vec<(&str, bool)> = match (sc.sort.is_empty(), sc.grouped, fields.first()) {
        // A framing schedule grouped with no sort fields is the cut list: one row per role, section and length.
        (true, true, Some(_)) if cat == "structuralframing" => {
            vec![("Role", false), ("Section", false), ("Length", false)]
        }
        // Revisions stay in the list's order.
        (true, _, _) if cat == crate::revisions::LIST => Vec::new(),
        (true, false, Some(first)) => vec![(first.name.as_str(), false)],
        _ => sc.sort.iter().map(|s| (s.field.as_str(), s.descending)).collect(),
    };
    // Each element its filters keep: its cells, its sort fields' values, and itself.
    let maker = rows::Maker { m, sc, on, cat: &cat, fields: &fields, by: &by, sort: &sort, links };
    let mut rows = made(&maker);
    // A row that is a part of an element (a curtain wall's panel, a roof's fascia) is listed with it.
    if !sc.only.is_empty() {
        let only: BTreeSet<Id> = sc.only.iter().filter_map(|g| m.elements.id(*g)).collect();
        rows.retain(|r| only.contains(&r.id));
    }
    if scope::phased(sc) {
        let of = scope::of_phase(m, sc);
        rows.retain(|r| of.contains(&r.id));
    }
    if let Some(only) = listed_only(m, sc, on) {
        rows.retain(|r| only.contains(&r.id));
    }
    if sc.by_unit {
        rows = by_unit(&maker, rows);
    }
    let counted = |f: &Field, v: &Value| by.counted(m, &f.name, v.clone());
    let summed = |f: &Field| (f.total && !f.of_row) || (f.formula.is_none() && f.name == "Count");
    let extremes =
        |f: &Field, column: &mut dyn Iterator<Item = &Value>| late::extremes(m, by.kind(&f.name), f, column.map(|v| counted(f, v)));
    // Areas in m², added as areas are: each rounded, as its label reads.
    let area_total = |f: &Field, column: &mut dyn Iterator<Item = &Value>| -> Value {
        let column: Vec<&Value> = column.collect();
        open_area(m, column.iter().copied()).unwrap_or_else(|| {
            let parts: Vec<Value> = column.into_iter().filter_map(|v| Some(counted(f, &rounded_area(m, v.as_f64()?)))).collect();
            if parts.is_empty() { Value::Null } else { sum(parts.into_iter()) }
        })
    };
    let totals = (!sc.no_grand_total && (sc.grand_count || fields.iter().any(Field::reckons))).then(|| {
        let column = |i: usize, f: &Field| rows.iter().filter_map(|r| r.cells.get(i)).map(|v| counted(f, v)).collect::<Vec<_>>();
        let of = |(i, f): (usize, &Field)| match (f.total, f.middle) {
            (true, _) => sum(column(i, f).into_iter()),
            (false, true) => average(column(i, f).into_iter()),
            _ if f.least || f.greatest => extremes(f, &mut rows.iter().filter_map(|r| r.cells.get(i))),
            _ => Value::Null,
        };
        fields.iter().enumerate().map(of).collect()
    });
    let mut bands = Vec::new();
    if groups::any(&sc.sort) || sc.sort.iter().any(|s| s.blank) {
        // Which row each element's comes to: its own, or its group's.
        let mut at = Vec::with_capacity(rows.len());
        for (i, r) in rows.iter().enumerate() {
            let before = i.checked_sub(1).and_then(|b| Some((*at.get(b)?, rows.get(b)?)));
            at.push(before.map_or(0, |(n, b)| if sc.grouped && b.groups_with(r) { n } else { n + 1 }));
        }
        let about = |n: &str| {
            let f = fields.iter().find(|f| f.name == n);
            let heading = f.and_then(|f| f.heading.clone()).unwrap_or_else(|| n.to_string());
            (heading, kind_of(n).unwrap_or_default(), f.and_then(|f| f.format.clone()))
        };
        // A group's totals, as its rows would show them were they one: areas as they are rounded, and one that is open said.
        let totalled = |rows: &[Arc<rows::Made>], i: usize, f: &Field| {
            let mut column = rows.iter().filter_map(|r| r.cells.get(i));
            if f.middle && !f.total {
                average(column.map(|v| counted(f, v)))
            } else if f.least || f.greatest {
                extremes(f, &mut column)
            } else if areas.contains(&i) && f.total {
                area_total(f, &mut column)
            } else if summed(f) && cat == "area" {
                sum_known(m, column.map(|v| counted(f, v)))
            } else if summed(f) {
                sum(column.map(|v| counted(f, v)))
            } else {
                Value::Null
            }
        };
        let footed =
            |rows: &[Arc<rows::Made>]| fields.iter().enumerate().filter(|(_, f)| !f.hidden).map(|(i, f)| totalled(rows, i, f)).collect();
        bands = groups::bands(&sc.sort, &rows, &at, &about, &footed);
        // A footer with the count under its column needn't say it beside its name.
        if fields.iter().any(|f| !f.hidden && f.formula.is_none() && f.name == "Count") {
            bands.iter_mut().filter(|b| b.footer).for_each(|b| b.counted = false);
        }
    }
    // Which of the elements' rows each row of the table is of, where a field is worked out from the row.
    let late = fields.iter().any(|f| f.of_row);
    let mut spans: Vec<std::ops::Range<usize>> = Vec::new();
    for (k, row) in rows.iter().enumerate().filter(|_| late) {
        match spans.last_mut() {
            Some(s) if sc.grouped && rows.get(s.start).is_some_and(|first| first.groups_with(row)) => s.end = k + 1,
            _ => spans.push(k..k + 1),
        }
    }
    let each = if late { rows.clone() } else { Vec::new() };
    let mut heads: Vec<Vec<Value>> = Vec::new();
    let (rows, ids) = if sc.grouped {
        let mut groups: Vec<Vec<&rows::Made>> = Vec::new();
        for made in &rows {
            match groups.last_mut() {
                Some(g) if g.last().is_some_and(|last| last.groups_with(made)) => g.push(made),
                _ => groups.push(vec![made]),
            }
        }
        let ids: Vec<Vec<Id>> = groups.iter().map(|g| g.iter().flat_map(|r| r.ids()).collect()).collect();
        heads.extend(groups.iter().map(|g| g.first().map(|r| r.heads.clone()).unwrap_or_default()));
        let kinds: Vec<Option<Kind>> = fields.iter().map(|f| kind_of(&f.name)).collect();
        let rows: Vec<Vec<Value>> = groups
            .into_iter()
            .map(|g| {
                fields
                    .iter()
                    .enumerate()
                    .map(|(i, f)| {
                        let column = g.iter().filter_map(|r| r.cells.get(i));
                        if f.middle {
                            average(column.map(|v| counted(f, v)))
                        } else if f.least || f.greatest {
                            extremes(f, &mut { column })
                        } else if areas.contains(&i) && f.total {
                            area_total(f, &mut { column })
                        } else if summed(f) && cat == "area" {
                            // What is worked out from an open area isn't known, and isn't nothing.
                            sum_known(m, column.map(|v| counted(f, v)))
                        } else if summed(f) {
                            sum(column.map(|v| counted(f, v)))
                        } else {
                            let mut column = column;
                            let first = column.next().cloned().unwrap_or(Value::Null);
                            if column.all(|v| natural(&alike(kinds[i], v), &alike(kinds[i], &first)) == Ordering::Equal) {
                                first
                            } else {
                                f.varies.as_ref().map_or(Value::Null, |v| {
                                    Value::String(match v {
                                        Varies::Varies => "<varies>".to_string(),
                                        Varies::Custom(text) => text.clone(),
                                    })
                                })
                            }
                        }
                    })
                    .collect()
            })
            .collect();
        (rows, ids)
    } else {
        let cells = |r: &rows::Made| -> Vec<Value> {
            let shown = |(i, v): (usize, &Value)| match v.as_f64().filter(|_| areas.contains(&i)) {
                Some(m2) => rounded_area(m, m2),
                None => v.clone(),
            };
            r.cells.iter().enumerate().map(shown).collect()
        };
        rows.iter().map(|r| (cells(r), r.ids().collect())).unzip()
    };
    let mut rows: Vec<Vec<Value>> = rows;
    let mut totals: Option<Vec<Value>> = totals;
    for (i, _) in fields.iter().enumerate().filter(|(_, f)| numbers_rows(m, &cat, f)) {
        for (k, v) in rows.iter_mut().enumerate().filter_map(|(k, r)| Some((k, r.get_mut(i)?))) {
            *v = serde_json::json!(k + 1);
        }
    }
    if late {
        let late = late::Late { m, fields: &fields, by: &by, made: &each, spans: &spans, areas: &areas };
        late.work(&mut rows);
        late.close(&rows, &mut totals, &mut bands);
    }
    // A revision's row picks its clouds.
    let ids: Vec<Vec<Id>> = if cat == crate::revisions::LIST {
        let clouds =
            |id: &Id| m.revisions.iter().find(|r| r.id == *id).map_or_else(Vec::new, |r| m.revision_targets(r.guid, on.map(|s| m.guid(s))));
        ids.iter().map(|row: &Vec<Id>| row.iter().flat_map(clouds).collect()).collect()
    } else {
        ids
    };
    let shown: Vec<usize> = fields.iter().enumerate().filter(|(_, f)| !f.hidden).map(|(i, _)| i).collect();
    let mut columns = columns;
    // The grand total of areas adds the rows as they are shown.
    if let Some(totals) = &mut totals {
        for &i in areas.iter().filter(|i| fields.get(**i).is_some_and(|f| f.total)) {
            if let Some(v) = totals.get_mut(i) {
                let column = || rows.iter().filter_map(|r: &Vec<Value>| r.get(i));
                *v = open_area(m, column()).unwrap_or_else(|| sum(column().map(|v| fields.get(i).map_or(Value::Null, |f| counted(f, v)))));
            }
        }
    }
    if shown.len() < fields.len() {
        columns = shown.iter().map(|&i| columns[i].clone()).collect();
        rows = rows.iter().map(|row| shown.iter().map(|&i| row.get(i).cloned().unwrap_or(Value::Null)).collect()).collect();
        totals = totals.map(|totals| shown.iter().map(|&i| totals.get(i).cloned().unwrap_or(Value::Null)).collect());
    }
    Ok(Table { columns, rows, ids, totals, bands, groups: heads })
}

/// Whether `f` is the area of an area, in a schedule of `cat`: a column shown and added rounded ([`crate::areas::rounded`]).
fn of_area(cat: &str, f: &Field) -> bool {
    cat == "area" && f.formula.is_none() && f.name == "Area"
}

/// An area of `m2` as an area plan's label rounds it.
fn rounded_area(m: &Model, m2: f64) -> Value {
    serde_json::json!(fine(crate::areas::rounded(m, m2 * 1e6) / 1e6))
}

/// Schedule `sc`'s table for a file in the project's units: its cells the numbers they show, where it calculates with
/// those, so that a spreadsheet adds them up to the same totals.
pub fn as_printed(m: &Model, sc: &Schedule, mut t: Table) -> Table {
    if sc.calculate == Calculate::Shown {
        for row in t.rows.iter_mut().chain(&mut t.totals) {
            for (v, c) in row.iter_mut().zip(&t.columns) {
                *v = as_shown(m, c.kind, c.format.as_ref(), std::mem::take(v));
            }
        }
    }
    t
}

/// What field `name` of category `cat` sorts and groups by, where a row's value for it is `v`: a phase, its place
/// in the project's order (a phase never taken down comes after every phase), not its name; the rest, itself.
fn sorts_as(m: &Model, cat: &str, name: &str, v: Value) -> Value {
    if !matches!(name, phasing::CREATED | phasing::DEMOLISHED) || !own_field(cat, name) {
        return v;
    }
    serde_json::json!(v.as_str().and_then(|p| phasing::index(m, p)).unwrap_or(m.phases.len()))
}

/// The numbers among `values`, summed.
fn sum(values: impl Iterator<Item = Value>) -> Value {
    serde_json::json!(fine(values.filter_map(|v| v.as_f64()).sum::<f64>()))
}

/// [`crate::areas::open_word`] where one of an areas column's `values` is it: the column's total is that, not the rest.
fn open_area<'a>(m: &Model, values: impl Iterator<Item = &'a Value>) -> Option<Value> {
    let mut words = values.filter_map(Value::as_str).peekable();
    words.peek()?;
    let open = crate::areas::open_word(m);
    words.any(|w| w == open).then_some(Value::String(open))
}

/// [`sum`], but nothing where none of `values` is a number: what isn't known is no zero. An open area among them is the total ([`open_area`]).
fn sum_known(m: &Model, values: impl Iterator<Item = Value>) -> Value {
    let values: Vec<Value> = values.collect();
    if let Some(word) = open_area(m, values.iter()) {
        return word;
    }
    if values.iter().any(Value::is_number) { sum(values.into_iter()) } else { Value::Null }
}

/// The arithmetic mean of the numbers among `values`; null when there are none.
fn average(values: impl Iterator<Item = Value>) -> Value {
    let numbers: Vec<f64> = values.filter_map(|v| v.as_f64()).collect();
    if numbers.is_empty() { Value::Null } else { serde_json::json!(fine(numbers.iter().sum::<f64>() / numbers.len() as f64)) }
}

/// Whether filter `f` keeps a value `v` of a field holding `kind`: text in any case; numbers as the
/// schedule shows them in `units` (two that show the same are equal); no value only for
/// `has-no-value` and the filters saying "not".
fn keeps(f: &Filter, v: &Value, kind: Option<Kind>, units: Units) -> bool {
    holds_as(f.op, &f.value, v, kind, units, f.match_case)
}

/// Whether `v` of a field holding `kind` holds `op` to `value`, as the schedule shows them in `units`.
fn holds(op: Op, value: &Value, v: &Value, kind: Option<Kind>, units: Units) -> bool {
    holds_as(op, value, v, kind, units, false)
}

/// [`holds`], capitals counting where `case`.
fn holds_as(op: Op, value: &Value, v: &Value, kind: Option<Kind>, units: Units, case: bool) -> bool {
    let empty = v.is_null() || v.as_str() == Some("");
    let to = |op: Op, value: &Value| holds_as(op, value, v, kind, units, case);
    match (op, value.as_array().map(Vec::as_slice)) {
        (Op::Between, Some([lo, hi])) => return to(Op::GreaterOrEqual, lo) && to(Op::LessOrEqual, hi),
        (Op::NotBetween, Some([lo, hi])) => return empty || to(Op::Less, lo) || to(Op::Greater, hi),
        (Op::OneOf, Some(list)) => return list.iter().any(|x| to(Op::Equals, x)),
        (Op::NotOneOf, Some(list)) => return !list.iter().any(|x| to(Op::Equals, x)),
        // Its value is a list, or it says nothing.
        (Op::Between | Op::OneOf, _) => return false,
        (Op::NotBetween | Op::NotOneOf, _) => return true,
        _ => {}
    }
    let text = |v: &Value| if case { cell(v) } else { cell(v).to_lowercase() };
    let (a, b) = (text(v), text(value));
    let numbers = (v.as_f64(), value.as_f64(), kind.filter(|k| !k.worded()));
    let order = || match numbers {
        (Some(x), Some(y), Some(k)) if shown(units, k, &serde_json::json!(x)) == shown(units, k, &serde_json::json!(y)) => Ordering::Equal,
        (Some(x), Some(y), Some(_)) => x.total_cmp(&y),
        _ => natural(&Value::String(a.clone()), &Value::String(b.clone())),
    };
    let same = || match numbers {
        (Some(_), Some(_), Some(_)) => order() == Ordering::Equal,
        _ => a == b,
    };
    match op {
        Op::HasValue => !empty,
        Op::HasNoValue => empty,
        Op::NotEquals => empty || !same(),
        Op::NotContains => empty || !a.contains(&b),
        Op::NotBeginsWith => empty || !a.starts_with(&b),
        Op::NotEndsWith => empty || !a.ends_with(&b),
        _ if empty => false,
        Op::Equals => same(),
        Op::Contains => a.contains(&b),
        Op::BeginsWith => a.starts_with(&b),
        Op::EndsWith => a.ends_with(&b),
        Op::Greater => order() == Ordering::Greater,
        Op::GreaterOrEqual => order() != Ordering::Less,
        Op::Less => order() == Ordering::Less,
        Op::LessOrEqual => order() != Ordering::Greater,
        Op::Between | Op::NotBetween | Op::OneOf | Op::NotOneOf => false,
    }
}

impl Column {
    /// Its heading after the one over it, as a file with one row of headings has it.
    pub fn full_heading(&self) -> String {
        match &self.over {
            Some(over) => format!("{over} {}", self.heading),
            None => self.heading.clone(),
        }
    }
}

/// A column's heading as a schedule shows it in `units`: an area's says m² or ft².
pub fn heading(units: Units, column: &Column) -> String {
    match column.kind {
        Kind::Area => format!(ui_msg!("{} ({})"), column.heading, units.area(0.0).1),
        Kind::Volume => format!(ui_msg!("{} ({})"), column.heading, units.volume(0.0).1),
        Kind::Power => format!(ui_msg!("{} ({})"), column.heading, units.power(0.0).1),
        Kind::Airflow => format!(ui_msg!("{} ({})"), column.heading, units.airflow(0.0).1),
        _ => column.heading.clone(),
    }
}

/// A column's heading over its values as they are stored, which commands tell: an area's says m², a power's W.
pub fn heading_stored(column: &Column) -> String {
    match column.kind {
        Kind::Power => format!(ui_msg!("{} ({})"), column.heading, "W"),
        _ => heading(Units::Millimetres, column),
    }
}

/// Where a column shows its unit: in its cells, in its heading (an explicit Hide units in its field format), or nowhere
/// (the project's Show units in values is off for its quantity and the field follows the project).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnitShow {
    Cells,
    Heading,
    Hidden,
}

/// Where a column holding `kind` shows its unit, in `format`'s own choice or, when it leaves it to the project, the
/// project's Show units in values for that quantity (`fallback` when the project leaves that unset too).
pub fn unit_show(display: &crate::units::DisplayUnits, fallback: bool, kind: Kind, format: Option<&FieldFormat>) -> UnitShow {
    match format.and_then(|f| f.show_units) {
        Some(true) => UnitShow::Cells,
        Some(false) => UnitShow::Heading,
        None if units_shown(display, fallback, kind) => UnitShow::Cells,
        None => UnitShow::Hidden,
    }
}

/// A column's heading as a schedule shows it in `case`: its heading cased, and its unit in parentheses only where
/// `UnitShow::Heading` puts it there (the unit symbol keeps the project's own lettering, never the heading's case).
pub fn heading_shown(units: Units, display: &crate::units::DisplayUnits, show: UnitShow, case: TextCase, column: &Column) -> String {
    let heading = in_case(&column.heading, case);
    let own = column.format.as_ref().filter(|f| f.unit.is_some());
    let (units, display) = in_unit(units, display, column.kind, own);
    let unit = match show {
        UnitShow::Heading => match column.kind {
            Kind::Length if !units.imperial() => Some(units.name()),
            Kind::Area => Some(display.area(units, 0.0).1),
            Kind::Volume => Some(display.volume(units, 0.0).1),
            Kind::Power => Some(units.power(0.0).1),
            Kind::Airflow => Some(units.airflow(0.0).1),
            _ => None,
        },
        _ => None,
    };
    match unit.map(|u| column.unit.as_deref().filter(|_| own.is_none()).unwrap_or(u)) {
        Some(unit) => format!(ui_msg!("{} ({})"), heading, unit),
        None => heading,
    }
}

/// A cell as a schedule shows it in `units`: lengths as drawings show them; areas to two places,
/// so the column lines up; volumes to three; other numbers to the hundredth; yes or no as `Yes`
/// or `No` (English, for the caller to say in its language); text as it is.
pub fn shown(units: Units, kind: Kind, v: &Value) -> String {
    shown_to(units, None, kind, v)
}

/// [`shown`] with lengths to a project's `decimals` (`Model::decimals`).
pub fn shown_to(units: Units, decimals: Option<u8>, kind: Kind, v: &Value) -> String {
    let display = crate::units::DisplayUnits::default();
    shown_style(Show { units, display: &display, decimals, show_units: false, signs: None, rounding: None }, kind, v)
}

/// The look a schedule's cells are shown in: the project's units and the user's settings.
#[derive(Clone)]
pub struct Show<'a> {
    pub units: Units,
    pub display: &'a crate::units::DisplayUnits,
    pub decimals: Option<u8>,
    pub show_units: bool,
    pub signs: Option<crate::dims::Signs>,
    pub rounding: Option<u8>,
}

/// Whether `kind`'s unit is shown by the project's own format options (Project Units → Format → Show units in values),
/// else by `fallback` (the user's or the view's setting).
pub fn units_shown(display: &crate::units::DisplayUnits, fallback: bool, kind: Kind) -> bool {
    let quantity = match kind {
        Kind::Length => Some(crate::units::Quantity::Length),
        Kind::Area => Some(crate::units::Quantity::Area),
        Kind::Volume => Some(crate::units::Quantity::Volume),
        _ => None,
    };
    quantity.and_then(|q| display.options(q).show_units).unwrap_or(fallback)
}

/// `show` with `show_units` taking the project's setting for `kind` where it has one, else the given default.
fn resolved(show: Show<'_>, kind: Kind) -> Show<'_> {
    let show_units = units_shown(show.display, show.show_units, kind);
    Show { show_units, ..show }
}

/// [`shown_to`] as the user's setting and the project's signs have it: with the unit beside the number, and lengths signed.
pub fn shown_style(show: Show<'_>, kind: Kind, v: &Value) -> String {
    shown_places(resolved(show, kind), kind, None, false, v)
}

/// [`shown_style`] in a field's own format: its decimals, whether its cells carry their unit, a thousands separator, and a
/// prefix and suffix around each value. What the format leaves out follows `show`.
pub fn shown_formatted(show: Show<'_>, kind: Kind, format: Option<&FieldFormat>, v: &Value) -> String {
    let mut show = resolved(show, kind);
    let Some(format) = format else { return shown_places(show, kind, None, false, v) };
    let (units, display) = in_unit(show.units, show.display, kind, Some(format));
    show = Show { units, display: &display, ..show };
    if let Some(decimals) = format.decimals {
        show.decimals = Some(decimals);
    }
    if let Some(show_units) = format.show_units {
        show.show_units = show_units;
    }
    let text = match v.as_f64() {
        Some(x) if format.feet_inches == Some(true) && kind == Kind::Length && show.units.imperial() => {
            crate::size_text::signed_feet_inches(show.rounding.map_or(x, |digits| show.units.round_before(x, digits)))
        }
        _ => shown_places(show, kind, format.decimals, format.thousands.unwrap_or(false), v),
    };
    if text.is_empty() || !v.is_number() {
        return text;
    }
    format!("{}{}{}", format.prefix.as_deref().unwrap_or(""), text, format.suffix.as_deref().unwrap_or(""))
}

/// What a cell of column `c` says in place of `v`, a zero or no value, where the column says something else for it.
pub fn stand_in<'a>(c: &'a Column, v: &Value) -> Option<&'a str> {
    match v {
        Value::Null => c.empty.as_deref(),
        Value::String(s) if s.is_empty() => c.empty.as_deref(),
        v if v.as_f64() == Some(0.0) => c.zero.as_deref(),
        _ => None,
    }
}

/// The units a value of `kind` is shown in where `format` names one of its own: a length's, and how areas and volumes are.
pub fn in_unit<'a>(
    units: Units,
    display: &'a crate::units::DisplayUnits,
    kind: Kind,
    format: Option<&FieldFormat>,
) -> (Units, Cow<'a, crate::units::DisplayUnits>) {
    use std::borrow::Cow;
    let Some(name) = format.and_then(|f| f.unit.as_deref()) else { return (units, Cow::Borrowed(display)) };
    match kind {
        Kind::Length => (Units::from_name(name).unwrap_or(units), Cow::Borrowed(display)),
        Kind::Area => {
            let area = crate::units::AreaUnit::from_name(name).or(display.area);
            (units, Cow::Owned(crate::units::DisplayUnits { area, ..display.clone() }))
        }
        Kind::Volume => {
            let volume = crate::units::VolumeUnit::from_name(name).or(display.volume);
            (units, Cow::Owned(crate::units::DisplayUnits { volume, ..display.clone() }))
        }
        _ => (units, Cow::Borrowed(display)),
    }
}

/// The names of the units a value of `kind` may be shown in.
pub fn units_of(kind: Kind) -> Vec<&'static str> {
    match kind {
        Kind::Length => Units::ALL.iter().map(|u| u.name()).collect(),
        Kind::Area => crate::units::AreaUnit::ALL.iter().map(|u| u.name()).collect(),
        Kind::Volume => crate::units::VolumeUnit::ALL.iter().map(|u| u.name()).collect(),
        _ => Vec::new(),
    }
}

/// [`shown_style`], with `places` decimal places on numbers, areas and volumes when a field's format asks for them, and a
/// comma every three places before the point when `thousands`.
fn shown_places(show: Show<'_>, kind: Kind, places: Option<u8>, thousands: bool, v: &Value) -> String {
    let Show { units, display, decimals, show_units, signs, rounding } = show;
    let signed = |x: f64| {
        let x = rounding.map_or(x, |digits| units.round_before(x, digits));
        let s = match &signs {
            Some(signs) if show_units => crate::dims::signed(units, decimals, signs, x),
            _ => units.length_to(x, decimals),
        };
        let s = if thousands { group_thousands(&s) } else { s };
        // Show units puts the length's unit beside the number in metric units; inches and feet read their marks already.
        if show_units && !units.imperial() { format!("{s} {}", units.name()) } else { s }
    };
    match (v, kind) {
        (Value::Bool(b), _) => (if *b { msg!("Yes") } else { msg!("No") }).into(),
        (v, Kind::Length) if v.is_number() => signed(v.as_f64().unwrap_or(0.0)),
        (v, Kind::Area) if v.is_number() => {
            let (area, unit) = display.area(units, v.as_f64().unwrap_or(0.0) * 1e6);
            let number = group(format!("{:.*}", usize::from(places.unwrap_or(2)), area), thousands);
            with_unit(number, unit, show_units)
        }
        (v, Kind::Volume) if v.is_number() => {
            let (volume, unit) = display.volume(units, v.as_f64().unwrap_or(0.0) * 1e9);
            let number = group(format!("{:.*}", usize::from(places.unwrap_or(3)), volume), thousands);
            with_unit(number, unit, show_units)
        }
        (v, Kind::Power | Kind::Airflow) if v.is_number() => {
            let x = v.as_f64().unwrap_or(0.0);
            let ((n, unit), own) = if kind == Kind::Power { (units.power(x), power_places(units)) } else { (units.airflow(x), 0) };
            with_unit(group(format!("{:.*}", usize::from(places.unwrap_or(own)), n), thousands), unit, show_units)
        }
        (Value::Number(x), _) => match places {
            Some(d) => {
                let scale = 10f64.powi(i32::from(d));
                let rounded = (x.as_f64().unwrap_or(0.0) * scale).round() / scale + 0.0;
                group(format!("{:.*}", usize::from(d), rounded), thousands)
            }
            None => group(format!("{}", (x.as_f64().unwrap_or(0.0) * 100.0).round() / 100.0 + 0.0), thousands),
        },
        (v, _) => cell(v),
    }
}

fn group(number: String, thousands: bool) -> String {
    if thousands { group_thousands(&number) } else { number }
}

/// `text` with a comma every three digits of its integer part, when it is a plain decimal number: `1234.5` → `1,234.5`.
/// Anything else (a fraction, feet and inches, a unit beside it) is left as it is.
fn group_thousands(text: &str) -> String {
    let (sign, digits) = match text.strip_prefix('-') {
        Some(rest) => ("-", rest),
        None => ("", text),
    };
    let (whole, fraction) = match digits.split_once('.') {
        Some((w, f)) => (w, Some(f)),
        None => (digits, None),
    };
    if whole.is_empty() || !whole.bytes().all(|b| b.is_ascii_digit()) || fraction.is_some_and(|f| !f.bytes().all(|b| b.is_ascii_digit())) {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len() + whole.len() / 3);
    out.push_str(sign);
    for (i, ch) in whole.chars().enumerate() {
        if i > 0 && (whole.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    if let Some(fraction) = fraction {
        out.push('.');
        out.push_str(fraction);
    }
    out
}

/// `text` in heading/title letter case.
pub fn in_case(text: &str, case: TextCase) -> String {
    match case {
        TextCase::AsTyped => text.to_string(),
        TextCase::Upper => text.to_uppercase(),
        TextCase::Lower => text.to_lowercase(),
    }
}

/// What a matching conditional format does to a cell: its text's colour and bold, and the fill behind it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CellLook {
    pub text_color: Option<[u8; 3]>,
    pub background: Option<[u8; 3]>,
    pub bold: bool,
    /// An override's own ([`overrides`]): its alignment, its text type, and the line style round the cell.
    pub alignment: Option<Alignment>,
    pub text_type: Option<String>,
    pub border: Option<String>,
}

/// The look conditional formats `rules` give a cell of `field` holding `v` of `kind`: each matching rule in turn, later ones
/// over earlier ones.
pub fn cell_look(rules: &[ConditionalFormat], field: &str, kind: Kind, v: &Value, units: Units) -> CellLook {
    let mut look = CellLook::default();
    let field = register::field_of(field);
    for r in rules.iter().filter(|r| r.field == field) {
        if holds(r.op, &r.value, v, Some(kind), units) {
            r.over(&mut look);
        }
    }
    look
}

/// `number` with its unit, when the setting shows units in values.
fn with_unit(number: String, unit: &str, show_units: bool) -> String {
    if show_units { format!("{number} {unit}") } else { number }
}

/// Dresses `sc` like `style`: its table's appearance and conditional formats, and the visual formatting of each field the
/// style names. Fields the style doesn't name keep theirs.
pub fn apply_style(sc: &mut Schedule, style: &ScheduleStyle) {
    sc.appearance = style.appearance.clone();
    sc.conditional = style.conditional.clone();
    if !style.fields.is_empty() {
        let cat = crate::commands::category(&sc.of);
        if own(&cat).1.is_empty() {
            return;
        }
        if sc.fields.is_empty() {
            sc.fields = chosen(sc, &cat);
        }
        for f in &mut sc.fields {
            if let Some(fs) = style.fields.get(&f.name) {
                f.alignment = fs.alignment;
                f.heading_alignment = fs.heading_alignment;
                f.heading_orientation = fs.heading_orientation;
                f.cell_orientation = fs.cell_orientation;
                f.vertical_alignment = fs.vertical_alignment;
                f.heading_vertical_alignment = fs.heading_vertical_alignment;
                f.width_mm = fs.width_mm;
                f.text_type = fs.text_type.clone();
                f.heading_text_type = fs.heading_text_type.clone();
                f.cell_text_type = fs.cell_text_type.clone();
                f.heading_case = fs.heading_case;
                f.cell_case = fs.cell_case;
                f.heading_border_line_style = fs.heading_border_line_style.clone();
                f.cell_border_line_style = fs.cell_border_line_style.clone();
                f.border_line_style = fs.border_line_style.clone();
                f.border_pen = fs.border_pen;
                f.border_weight_mm = fs.border_weight_mm;
                f.prefix = fs.prefix.clone();
                f.suffix = fs.suffix.clone();
                f.format = fs.format.clone();
                f.total_format = fs.total_format.clone();
            }
        }
    }
}

/// The visual formatting of `sc`'s fields, by name, as a named schedule style keeps it.
pub fn field_styles(sc: &Schedule) -> BTreeMap<String, FieldStyle> {
    let cat = crate::commands::category(&sc.of);
    let fields = if sc.fields.is_empty() && !own(&cat).1.is_empty() { chosen(sc, &cat) } else { sc.fields.clone() };
    fields
        .into_iter()
        .map(|f| {
            (
                f.name.clone(),
                FieldStyle {
                    alignment: f.alignment,
                    heading_alignment: f.heading_alignment,
                    heading_orientation: f.heading_orientation,
                    cell_orientation: f.cell_orientation,
                    vertical_alignment: f.vertical_alignment,
                    heading_vertical_alignment: f.heading_vertical_alignment,
                    width_mm: f.width_mm,
                    text_type: f.text_type.clone(),
                    heading_text_type: f.heading_text_type.clone(),
                    cell_text_type: f.cell_text_type.clone(),
                    heading_font: None,
                    cell_font: None,
                    heading_case: f.heading_case,
                    cell_case: f.cell_case,
                    heading_border_line_style: f.heading_border_line_style.clone(),
                    cell_border_line_style: f.cell_border_line_style.clone(),
                    border_line_style: f.border_line_style.clone(),
                    border_pen: f.border_pen,
                    border_weight_mm: f.border_weight_mm,
                    prefix: f.prefix.clone(),
                    suffix: f.suffix.clone(),
                    format: f.format,
                    total_format: f.total_format,
                },
            )
        })
        .collect()
}

/// The default word in a summary row's first empty cell: `Total` when a field sums, else `Middle` when a field averages.
fn summary_word(sc: &Schedule) -> &'static str {
    if sc.fields.iter().any(|f| f.middle) && !sc.fields.iter().any(|f| f.total) { "Middle" } else { "Total" }
}

/// What the totals row of schedule `sc`, over `count` elements, is called, `word` saying a word in the reader's language; and how many
/// elements it is of, where it says so.
pub fn total_label(sc: &Schedule, count: usize, word: &dyn Fn(&str) -> String) -> String {
    let label = sc.total_label.clone().unwrap_or_else(|| word(summary_word(sc)));
    if !sc.grand_count {
        return label;
    }
    if label.is_empty() { count.to_string() } else { format!("{label} ({count})") }
}

/// `text` with a field's prefix and suffix around it, when it isn't empty.
pub fn affixed(prefix: Option<&str>, suffix: Option<&str>, text: String) -> String {
    if text.is_empty() { text } else { format!("{}{}{}", prefix.unwrap_or(""), text, suffix.unwrap_or("")) }
}

/// Two texts in the order `natural` puts them.
pub fn natural_text(a: &str, b: &str) -> Ordering {
    natural(&Value::String(a.into()), &Value::String(b.into()))
}

/// Numbers (and numeric text such as marks "2" and "10") by value first, then other text, in any
/// case first.
fn natural(a: &Value, b: &Value) -> Ordering {
    Key::of(a).order(&Key::of(b))
}

fn cell(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Null => String::new(),
        v => v.to_string(),
    }
}

/// `rows` of windows, with those of one unit made one: what is the unit's, or alike in its windows, is said once; a totalled field adds
/// them up, but Count, which counts the unit; and what differs says so. It sorts as the first of them.
fn by_unit(maker: &rows::Maker, rows: Vec<Arc<rows::Made>>) -> Vec<Arc<rows::Made>> {
    let (m, by) = (maker.m, maker.by);
    let mut units: BTreeMap<Id, Vec<Arc<rows::Made>>> = BTreeMap::new();
    for row in rows {
        let first = m.window_unit(row.id).and_then(|u| u.members.first().copied()).unwrap_or(row.id);
        units.entry(first).or_default().push(row);
    }
    let kinds: Vec<Option<Kind>> = maker.fields.iter().map(|f| maker.kind(&f.name)).collect();
    let one = |(first, mut rows): (Id, Vec<Arc<rows::Made>>)| {
        // The unit's first window where the filters keep it, else the first they do.
        rows.sort_by_key(|r| r.id != first);
        let cells = (maker.fields.iter().enumerate())
            .map(|(i, f)| {
                let mut column = rows.iter().filter_map(|r| r.cells.get(i));
                let own = f.formula.is_none() && (f.name == "Count" || crate::window_units::is_field(m, &f.name));
                if !own && f.total {
                    return sum(column.map(|v| by.counted(m, &f.name, v.clone())));
                }
                if !own && f.middle {
                    return average(column.map(|v| by.counted(m, &f.name, v.clone())));
                }
                let first = column.next().cloned().unwrap_or(Value::Null);
                if own || column.all(|v| natural(&alike(kinds[i], v), &alike(kinds[i], &first)) == Ordering::Equal) {
                    return first;
                }
                Value::String(match &f.varies {
                    Some(Varies::Custom(text)) => text.clone(),
                    _ => "<varies>".into(),
                })
            })
            .collect();
        let (id, keys, heads) =
            rows.first().map(|r| (r.id, r.keys.clone(), r.heads.clone())).unwrap_or_else(|| (first, Vec::new(), Vec::new()));
        let with = rows.iter().skip(1).map(|r| r.id).collect();
        Arc::new(rows::Made { id, with, cells, keys, heads })
    };
    let mut rows: Vec<Arc<rows::Made>> = units.into_iter().map(one).collect();
    rows.sort_by(|a, b| maker.order(a, b));
    rows
}

/// The units a schedule's file is written in.
pub struct FileUnits {
    /// The project's lengths, and its own areas and volumes; none, millimetres, m², m³, W and m³/h as commands tell them.
    project: Option<(Units, crate::units::DisplayUnits)>,
}

impl FileUnits {
    /// Millimetres, m², m³, W and m³/h whatever the project's units: as commands tell a schedule's rows.
    pub fn metric() -> FileUnits {
        FileUnits { project: None }
    }

    /// Those project `m` shows, feet and inches in feet, so that a spreadsheet can reckon with them.
    pub fn of(m: &Model) -> FileUnits {
        FileUnits { project: Some((m.units, m.display.clone())) }
    }

    /// A column's heading: its unit in parentheses after a length's, an area's and a volume's.
    fn heading(&self, c: &Column) -> String {
        let Some((units, display)) = &self.project else {
            return heading_stored(&Column { heading: c.full_heading(), ..c.clone() });
        };
        let (own, display) = in_unit(*units, display, c.kind, c.format.as_ref());
        let unit = match c.kind {
            Kind::Length => own.counted().1,
            Kind::Area => display.area(own, 0.0).1,
            Kind::Volume => display.volume(own, 0.0).1,
            Kind::Power => own.power(0.0).1,
            Kind::Airflow => own.airflow(0.0).1,
            _ => return c.full_heading(),
        };
        format!(ui_msg!("{} ({})"), c.full_heading(), unit)
    }

    /// A cell's value, in the unit its heading names.
    fn value(&self, c: &Column, v: &Value) -> Value {
        let (Some((units, display)), Some(x)) = (&self.project, v.as_f64()) else { return v.clone() };
        let (own, display) = in_unit(*units, display, c.kind, c.format.as_ref());
        match c.kind {
            Kind::Length => serde_json::json!(fine(x / own.counted().0)),
            Kind::Area => serde_json::json!(fine(display.area(own, x * 1e6).0)),
            Kind::Volume => serde_json::json!(fine(display.volume(own, x * 1e9).0)),
            Kind::Power => serde_json::json!(fine(own.power(x).0)),
            Kind::Airflow => serde_json::json!(fine(own.airflow(x).0)),
            _ => v.clone(),
        }
    }
}

/// The table as CSV in `units`: its headings, its rows, then its totals. Text a spreadsheet would
/// take for a formula (`=`, `+`, `-`, `@` first) starts with a `'`.
pub fn to_csv(t: &Table, units: &FileUnits) -> String {
    let quote = |s: String| if s.contains([',', '"', '\n', '\r']) { format!("\"{}\"", s.replace('"', "\"\"")) } else { s };
    let text = |s: String| if s.starts_with(['=', '+', '-', '@', '\t', '\r']) { format!("'{s}") } else { s };
    let mut out = t.columns.iter().map(|c| quote(text(units.heading(c)))).collect::<Vec<_>>().join(",");
    out.push('\n');
    for row in t.rows.iter().chain(&t.totals) {
        let cells: Vec<String> =
            row.iter().zip(&t.columns).map(|(v, c)| quote(if v.is_string() { text(cell(v)) } else { cell(&units.value(c, v)) })).collect();
        out.push_str(&cells.join(","));
        out.push('\n');
    }
    out
}

/// The table as a workbook of one sheet named `name`: its headings in bold, its rows, then its totals. Numbers
/// go in as numbers, so the spreadsheet sums them; text as text, never a formula.
///
/// With `photos` ([`crate::photos::in_table`]), each is over its cell, its name under it.
pub fn to_xlsx(t: &Table, name: &str, units: &FileUnits, photos: &[((usize, usize), Picture)]) -> Vec<u8> {
    use crate::xlsx::{Cell, book};
    let (headings, rows) = cells(t, units);
    if !photos.is_empty() {
        let mut out = book::Book::default();
        let plain = out.style(book::Style::default());
        let head = out.style(book::Style { bold: true, ..book::Style::default() });
        let low = out.style(book::Style { low: true, ..book::Style::default() });
        let pictures: Vec<book::Placed> = photos.iter().map(|((r, c), p)| out.place(p, r + 1, *c)).collect();
        let under: BTreeSet<(usize, usize)> = pictures.iter().map(|p| (p.row, p.col)).collect();
        // As wide as what its cells say, as [`exchange`]'s are.
        let said = |c: usize| {
            let long = |v: &Cell| match v {
                Cell::Text(t) => t.lines().map(|l| l.chars().count()).max().unwrap_or(0),
                Cell::Number(x) => x.to_string().len(),
                Cell::Empty => 0,
            };
            rows.iter().filter_map(|r| r.get(c)).map(long).chain(headings.get(c).map(|h| h.chars().count())).max().unwrap_or(0)
        };
        let least = |c: &Column| if c.kind == Kind::Image { book::PICTURE_COLUMN } else { 8.0 };
        let widths = t.columns.iter().enumerate().map(|(i, c)| Some((said(i) as f64 + 2.0).clamp(least(c), 60.0))).collect();
        let put = |cell: Cell, style: usize| book::Put { cell, formula: None, style };
        let mut all = vec![headings.into_iter().map(|h| put(Cell::Text(h), head)).collect::<Vec<_>>()];
        let style = |r: usize, c: usize| if under.contains(&(r + 1, c)) { low } else { plain };
        all.extend(rows.into_iter().enumerate().map(|(r, row)| row.into_iter().enumerate().map(|(c, v)| put(v, style(r, c))).collect()));
        let name = out.free_name(name);
        out.sheets.push(book::Sheet {
            name,
            widths,
            rows: all,
            heights: pictures.iter().map(|p| (p.row, book::PICTURE_ROW)).collect(),
            pictures,
            ..book::Sheet::default()
        });
        return out.write();
    }
    crate::xlsx::workbook(name, &headings, &rows)
}

/// The table as an OpenDocument spreadsheet (`.ods`) of one sheet named `name`, as [`to_xlsx`] writes it.
pub fn to_ods(t: &Table, name: &str, units: &FileUnits) -> Vec<u8> {
    let (headings, rows) = cells(t, units);
    crate::ods::spreadsheet(name, &headings, &rows)
}

/// The table's headings, and its rows and totals as a spreadsheet's cells: numbers as numbers, in `units`.
fn cells(t: &Table, units: &FileUnits) -> (Vec<String>, Vec<Vec<crate::xlsx::Cell>>) {
    use crate::xlsx::Cell;
    let headings: Vec<String> = t.columns.iter().map(|c| units.heading(c)).collect();
    let rows: Vec<Vec<Cell>> = t
        .rows
        .iter()
        .chain(&t.totals)
        .map(|row| {
            row.iter()
                .zip(&t.columns)
                .map(|(v, c)| match units.value(c, v) {
                    Value::Number(x) => x.as_f64().map_or(Cell::Empty, Cell::Number),
                    Value::Null => Cell::Empty,
                    v => Cell::Text(cell(&v)),
                })
                .collect()
        })
        .collect();
    (headings, rows)
}

pub mod groups;
pub mod reckon;

#[cfg(test)]
mod area_tests;
#[cfg(test)]
mod head_tests;
#[cfg(test)]
mod opening_tests;
#[cfg(test)]
mod sweep_tests;

#[cfg(test)]
mod rows_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::Session;
    use serde_json::json;

    fn house() -> Session {
        let mut s = Session::new();
        s.script(
            r#"wall {"points": [[0,0],[8000,0],[8000,6000],[0,6000]], "closed": true}
               wall {"points": [[5000,0],[5000,6000]], "type": "Interior - 100mm"}
               room {"point": [6500, 3000], "name": "Kitchen"}
               room {"point": [2000, 3000], "name": "Living", "number": "10"}
               door {"at": [6000, 0], "mark": "D2"}
               door {"at": [2000, 0]}"#,
        )
        .unwrap();
        s
    }

    fn of(cat: &str) -> Schedule {
        Schedule { name: String::new(), of: cat.into(), ..Schedule::default() }
    }

    fn headings(t: &Table) -> Vec<String> {
        t.columns.iter().map(|c| heading(Units::Millimetres, c)).collect()
    }

    #[test]
    fn room_schedules_list_number_name_level_area_and_perimeter_in_number_order() {
        let t = table(&house().model, &of("rooms")).unwrap();
        assert_eq!(headings(&t), ["Number", "Name", "Level", "Area (m²)", "Perimeter"]);
        assert_eq!(
            t.rows,
            [
                vec![json!("1"), json!("Kitchen"), json!("Level 1"), json!(18.0), json!(18000.0)],
                vec![json!("10"), json!("Living"), json!("Level 1"), json!(30.0), json!(22000.0)],
            ]
        );
        assert!(t.totals.is_none());
    }

    #[test]
    fn a_schedules_table_is_kept_for_the_model_and_made_again_after_an_edit() {
        let mut s = house();
        let sc = of("rooms");
        let a = table_kept(&s.model, None, &sc).unwrap();
        let b = table_kept(&s.model, None, &sc).unwrap();
        assert!(Arc::ptr_eq(&a, &b), "a second look at one model finds the table it found");
        let t = table(&s.model, &sc).unwrap();
        assert_eq!(
            (&a.columns, &a.rows, &a.ids, &a.totals),
            (&t.columns, &t.rows, &t.ids, &t.totals),
            "the kept table is the one made again"
        );
        let wall = s.model.elements.iter().find_map(|(id, e)| matches!(e, Element::Wall(_)).then_some(*id)).unwrap();
        s.execute("move", &json!({"ids": [wall], "by": [10.0, 0.0]})).unwrap();
        let c = table_kept(&s.model, None, &sc).unwrap();
        assert!(!Arc::ptr_eq(&a, &c), "an edit's model finds the table again");
        let oracle = table(&s.model, &sc).unwrap();
        assert_eq!(
            (&c.columns, &c.rows, &c.ids, &c.totals),
            (&oracle.columns, &oracle.rows, &oracle.ids, &oracle.totals),
            "the table made again is the oracle's"
        );
    }

    #[test]
    fn a_kept_table_is_made_again_when_the_same_models_elements_change() {
        let s = house();
        let sc = of("rooms");
        let mut m = (*s.model).clone();
        let a = table_kept(&m, None, &sc).unwrap();
        let wall = m.elements.iter().find_map(|(id, e)| matches!(e, Element::Wall(_)).then_some(*id)).unwrap();
        if let Some(Element::Wall(w)) = m.elements.get_mut(wall) {
            w.height += 10.0;
        }
        let b = table_kept(&m, None, &sc).unwrap();
        assert!(!Arc::ptr_eq(&a, &b), "the same model's changed elements find the table again");
        let oracle = table(&m, &sc).unwrap();
        assert_eq!(
            (&b.columns, &b.rows, &b.ids, &b.totals),
            (&oracle.columns, &oracle.rows, &oracle.ids, &oracle.totals),
            "the table made again is the oracle's"
        );
    }

    #[test]
    fn an_edit_lets_go_of_the_table_its_undo_step_kept() {
        let mut s = house();
        let sc = of("rooms");
        let a = table_kept(&s.model, None, &sc).unwrap();
        let weak = Arc::downgrade(&a);
        drop(a);
        let wall = s.model.elements.iter().find_map(|(id, e)| matches!(e, Element::Wall(_)).then_some(*id)).unwrap();
        s.execute("move", &json!({"ids": [wall], "by": [10.0, 0.0]})).unwrap();
        assert!(weak.upgrade().is_none(), "the model in the undo history lets go of its table");
        let b = table_kept(&s.model, None, &sc).unwrap();
        let weak = Arc::downgrade(&b);
        drop(b);
        s.execute("undo", &json!({})).unwrap();
        assert!(weak.upgrade().is_none(), "the model a step back leaves lets go of its table");
    }

    #[test]
    fn a_built_in_schedule_and_the_projects_own_are_kept_apart() {
        let mut s = house();
        s.execute("schedule", &json!({"name": "Rooms", "category": "rooms"})).unwrap();
        let (id, sc) =
            s.model.elements.iter().find_map(|(id, e)| if let Element::Schedule(sc) = e { Some((*id, sc.clone())) } else { None }).unwrap();
        let a = table_kept(&s.model, None, &of("rooms")).unwrap();
        let b = table_kept(&s.model, Some(id), &sc).unwrap();
        assert!(!Arc::ptr_eq(&a, &b), "the built-in and the project's own are kept apart");
        let again = table_kept(&s.model, Some(id), &sc).unwrap();
        assert!(Arc::ptr_eq(&b, &again), "and each answer is kept");
    }

    #[test]
    fn door_schedules_read_sizes_from_the_type() {
        let t = table(&house().model, &of("Door")).unwrap();
        assert_eq!(headings(&t), ["Mark", "Type", "Width", "Height", "Level", "Wall"]);
        assert_eq!(t.rows.len(), 2);
        assert_eq!(t.rows[0][0], "1", "numbers before other marks");
        assert_eq!((&t.rows[1][0], &t.rows[1][2], &t.rows[1][3]), (&json!("D2"), &json!(900.0), &json!(2100.0)));
    }

    #[test]
    fn unknown_categories_name_the_schedules_there_are() {
        let e = table(&house().model, &of("clouds")).err().unwrap();
        assert!(e.contains("room") && e.contains("stair"), "{e}");
    }

    #[test]
    fn schedules_show_lengths_and_areas_in_the_project_units() {
        let (ft, m) = (Units::FeetInches, Units::Metres);
        let area = Column { heading: "Area".into(), kind: Kind::Area, ..Column::default() };
        assert_eq!((heading(ft, &area), shown(ft, Kind::Area, &json!(18.0))), ("Area (ft²)".into(), "193.75".into()));
        assert_eq!((heading(m, &area), shown(m, Kind::Area, &json!(18.0))), ("Area (m²)".into(), "18.00".into()));
        assert_eq!([shown(m, Kind::Length, &json!(900.0)), shown(ft, Kind::Length, &json!(900.0))], ["0.90", "2'-11 7/16\""]);
        assert_eq!([shown(ft, Kind::Text, &json!("D2")), shown(ft, Kind::Number, &json!(4))], ["D2", "4"]);
        assert_eq!([shown(m, Kind::YesNo, &json!(true)), shown(m, Kind::Number, &json!(2.0 / 3.0))], ["Yes", "0.67"]);
    }

    #[test]
    fn filters_compare_values_as_the_schedule_shows_them() {
        let (ft, feet) = (Units::FeetInches, Units::Feet);
        let filter = |op, value| Filter { field: String::new(), op, value, ..Default::default() };
        // 2'-11 7/16" typed is 900.1125 mm: a 900 mm door shows the same.
        assert!(keeps(&filter(Op::Equals, json!(900.1125)), &json!(900.0), Some(Kind::Length), ft));
        assert!(!keeps(&filter(Op::Equals, json!(910.0)), &json!(900.0), Some(Kind::Length), ft));
        // 18 m² shows 193.75 ft²; 193.75 typed is a hair under it.
        assert!(keeps(&filter(Op::LessOrEqual, json!(193.75 * 0.09290304)), &json!(18.0), Some(Kind::Area), feet));
        assert!(!keeps(&filter(Op::Less, json!(193.75 * 0.09290304)), &json!(18.0), Some(Kind::Area), feet));
    }

    #[test]
    fn csv_leaves_no_text_a_spreadsheet_would_take_for_a_formula() {
        let t = Table {
            bands: Vec::new(),
            groups: Vec::new(),
            columns: vec![
                Column { heading: "Name".into(), kind: Kind::Text, ..Column::default() },
                Column { heading: "Offset".into(), kind: Kind::Length, ..Column::default() },
            ],
            rows: vec![vec![json!("=1+1"), json!(-5.0)], vec![json!("@SUM(A1)"), json!(5.0)]],
            ids: Vec::new(),
            totals: None,
        };
        assert_eq!(to_csv(&t, &FileUnits::metric()), "Name,Offset\n'=1+1,-5.0\n'@SUM(A1),5.0\n");
    }

    #[test]
    fn a_schedule_goes_to_a_workbook_with_its_numbers_as_numbers() {
        let t = table(&house().model, &of("rooms")).unwrap();
        let parts = crate::xlsx::unzip(&to_xlsx(&t, "Room Schedule", &FileUnits::metric(), &[]));
        assert!(parts["xl/workbook.xml"].contains(r#"name="Room Schedule""#));
        let sheet = &parts["xl/worksheets/sheet1.xml"];
        assert!(sheet.contains(r#"<t xml:space="preserve">Area (m²)</t>"#), "{sheet}");
        assert!(sheet.contains(r#"<t xml:space="preserve">Kitchen</t></is></c><c r="C2" t="inlineStr"><is><t xml:space="preserve">Level 1</t></is></c><c r="D2"><v>18</v></c><c r="E2"><v>18000</v></c>"#), "{sheet}");
    }

    fn multi(cats: &[&str], fields: &[&str]) -> Schedule {
        Schedule {
            of: MULTI.into(),
            categories: cats.iter().map(|c| c.to_string()).collect(),
            fields: fields.iter().map(|f| Field { name: f.to_string(), ..Field::default() }).collect(),
            ..Schedule::default()
        }
    }

    #[test]
    fn a_multi_category_schedule_lists_its_categories_elements_with_the_fields_they_share() {
        let m = house().model;
        let sc = multi(&["walls", "door"], &["Category", "Type", "Width", "Height", "Length", "Area", "Count"]);
        check(&m, &sc).unwrap();
        let t = table(&m, &sc).unwrap();
        assert_eq!(headings(&t), ["Category", "Type", "Width", "Height", "Length", "Area (m²)", "Count"]);
        assert_eq!(t.rows.len(), 7, "five walls and two doors, no rooms");
        let doors: Vec<&Vec<Value>> = t.rows.iter().filter(|r| r[0] == "door").collect();
        assert_eq!(doors.len(), 2, "sorted by its first column, the doors first");
        assert_eq!((&doors[0][2], &doors[0][3], &doors[0][4]), (&json!(900.0), &json!(2100.0), &Value::Null), "a door has no length");
        assert_eq!(doors[0][5], json!(1.89), "a door's area is its width by its height");
        for wall in t.rows.iter().filter(|r| r[0] == "wall") {
            assert_eq!(wall[2], Value::Null, "a wall has a thickness, not a width");
            let (l, h) = (wall[4].as_f64().unwrap(), wall[3].as_f64().unwrap());
            assert!(l > 0.0 && h > 0.0, "{wall:?}");
            let area = wall[5].as_f64().unwrap();
            assert!(area > 0.0 && area <= fine(l * h / 1e6), "a wall's area is its length by its height, less its openings");
        }
    }

    #[test]
    fn a_multi_category_schedule_filters_groups_and_totals_as_any_other() {
        let m = house().model;
        let mut sc = multi(&[], &["Category", "Type", "Count"]);
        sc.sort = vec![Sort { field: "Category".into(), ..Sort::default() }];
        sc.grouped = true;
        let t = table(&m, &sc).unwrap();
        assert_eq!(
            t.rows,
            [vec![json!("door"), json!("Single 900 x 2100"), json!(2.0)], vec![json!("wall"), Value::Null, json!(5.0)]],
            "rooms aren't built"
        );
        assert_eq!(t.ids.iter().map(Vec::len).collect::<Vec<_>>(), [2, 5]);
        sc.grouped = false;
        sc.filters = vec![Filter { field: "Category".into(), op: Op::Equals, value: json!("Door"), ..Default::default() }];
        assert_eq!(table(&m, &sc).unwrap().rows.len(), 2);
    }

    #[test]
    fn a_multi_category_schedule_reads_its_materials_from_its_types() {
        let mut s = house();
        s.script(
            r#"type {"category": "wall", "name": "Cavity", "layers": [{"function": "finish", "material": "Brick", "thickness": 100}, {"function": "structure", "material": "Concrete block", "thickness": 140}]}
               type {"category": "wall", "name": "Lined", "layers": [{"function": "finish", "material": "Plaster", "thickness": 10}, {"function": "finish", "material": "Brick", "thickness": 100}]}
               wall {"points": [[0,-2000],[4000,-2000]], "type": "Cavity"}
               wall {"points": [[0,-4000],[4000,-4000]], "type": "Lined"}"#,
        )
        .unwrap();
        let mut sc = multi(&["wall"], &["Type", "Material"]);
        sc.grouped = true;
        sc.sort = vec![Sort { field: "Type".into(), ..Sort::default() }];
        let t = table(&s.model, &sc).unwrap();
        let material = |ty: &str| t.rows.iter().find(|r| r[0] == ty).map(|r| r[1].clone());
        assert_eq!(material("Cavity"), Some(json!("Concrete block")), "its structure layer's");
        assert_eq!(material("Lined"), Some(json!("Brick")), "with none, its thickest layer's");
        assert_eq!(material("Interior - 100mm"), Some(Value::Null), "a type of no layers says none");
    }

    #[test]
    fn only_a_multi_category_schedule_lists_categories_and_only_their_shared_fields() {
        let m = house().model;
        let e = check(&m, &Schedule { categories: vec!["door".into()], ..of("wall") }).unwrap_err();
        assert!(e.contains("multi-category"), "{e}");
        let e = check(&m, &multi(&["door", "clouds"], &[])).unwrap_err();
        assert!(e.contains("cloud") && e.contains("stair"), "{e}");
        let e = check(&m, &multi(&["door"], &["Sill"])).unwrap_err();
        assert!(e.contains("Sill") && e.contains("Category"), "{e}");
        assert_eq!(defaults(MULTI).len(), 11);
    }

    #[test]
    fn csv_quotes_the_cells_that_need_it_and_ends_with_the_totals() {
        let column = |h: &str, kind| Column { heading: h.into(), kind, ..Column::default() };
        let t = Table {
            bands: Vec::new(),
            groups: Vec::new(),
            columns: vec![column("Name", Kind::Text), column("Area", Kind::Area)],
            rows: vec![vec![json!("A, B"), json!(1.5)], vec![json!("say \"hi\""), Value::Null]],
            ids: Vec::new(),
            totals: Some(vec![Value::Null, json!(1.5)]),
        };
        assert_eq!(to_csv(&t, &FileUnits::metric()), "Name,Area (m²)\n\"A, B\",1.5\n\"say \"\"hi\"\"\",\n,1.5\n");
    }

    #[test]
    fn schedule_formatting_is_set_by_the_command_and_show_zero_is_the_opposite_of_suppress_zero() {
        let mut s = house();
        s.execute(
            "schedule",
            &json!({"name": "Rooms", "category": "rooms", "text_type": "2.5mm", "border_pen": 6, "border_weight_mm": 0.5, "suppress_zero": true}),
        )
        .unwrap();
        let sc = |s: &Session| -> Schedule {
            s.model
                .elements
                .iter()
                .find_map(|(_, e)| match e {
                    Element::Schedule(sc) => Some(sc.clone()),
                    _ => None,
                })
                .unwrap()
        };
        let got = sc(&s);
        assert_eq!(got.text_type.as_deref(), Some("2.5mm"));
        assert_eq!(got.border_pen, Some(crate::pen::Pen(6)));
        assert_eq!(got.border_weight_mm, Some(0.5));
        assert!(got.suppress_zero);
        s.execute("schedule", &json!({"name": "Rooms", "show_zero": true})).unwrap();
        assert!(!sc(&s).suppress_zero, "show_zero shows zeros again");
        s.execute("schedule", &json!({"name": "Rooms", "show_zero": false})).unwrap();
        assert!(sc(&s).suppress_zero, "show_zero: false suppresses them");
        s.execute("schedule", &json!({"name": "Rooms", "suppress_zero": false, "show_zero": true})).unwrap();
        assert!(!sc(&s).suppress_zero, "show_zero wins where both are given");
        s.execute("schedule", &json!({"name": "Rooms", "text_type": null, "border_pen": null, "border_weight_mm": null})).unwrap();
        let got = sc(&s);
        assert_eq!((got.text_type, got.border_pen, got.border_weight_mm), (None, None, None));
    }

    #[test]
    fn schedule_formatting_is_checked_by_the_command_and_the_model() {
        let mut s = house();
        let e = s.execute("schedule", &json!({"name": "X", "category": "rooms", "text_type": "Nonexistent"})).unwrap_err();
        assert!(e.contains("Nonexistent") && e.contains("2.5mm"), "{e}");
        let e = s.execute("schedule", &json!({"name": "X", "category": "rooms", "border_pen": 17})).unwrap_err();
        assert!(e.contains("border_pen"), "{e}");
        let e = s.execute("schedule", &json!({"name": "X", "category": "rooms", "border_pen": -1})).unwrap_err();
        assert!(e.contains("border_pen"), "{e}");
        for w in [0.0, 0.001, 20.5] {
            let e = s.execute("schedule", &json!({"name": "X", "category": "rooms", "border_weight_mm": w})).unwrap_err();
            assert!(e.contains("border_weight_mm"), "{w}: {e}");
        }
        assert!(s.model.elements.values().all(|e| !matches!(e, Element::Schedule(_))), "a refused schedule isn't kept");
        let m = house().model;
        let e = check(&m, &Schedule { text_type: Some("Nonexistent".into()), ..of("rooms") }).unwrap_err();
        assert!(e.contains("Nonexistent"), "{e}");
        let e = check(&m, &Schedule { border_pen: Some(crate::pen::Pen(17)), ..of("rooms") }).unwrap_err();
        assert!(e.contains("border_pen"), "{e}");
        let e = check(&m, &Schedule { border_weight_mm: Some(0.001), ..of("rooms") }).unwrap_err();
        assert!(e.contains("border_weight_mm"), "{e}");
        let good = Schedule {
            text_type: Some("2.5mm".into()),
            border_pen: Some(crate::pen::Pen(16)),
            border_weight_mm: Some(20.0),
            suppress_zero: true,
            ..of("rooms")
        };
        check(&m, &good).unwrap();
        // The takeoff branch doesn't skip the formatting checks.
        let e = check(&m, &Schedule { of: "takeoff".into(), text_type: Some("Nonexistent".into()), ..Schedule::default() }).unwrap_err();
        assert!(e.contains("Nonexistent"), "{e}");
    }

    #[test]
    fn schedule_formatting_is_kept_in_the_file_and_left_out_when_default() {
        let old: Schedule = serde_json::from_value(json!({"name": "S", "of": "rooms"})).unwrap();
        assert_eq!((old.text_type.as_deref(), old.border_pen, old.border_weight_mm, old.suppress_zero), (None, None, None, false));
        let v = serde_json::to_value(&old).unwrap();
        for key in ["text_type", "border_pen", "border_weight_mm", "suppress_zero"] {
            assert!(v.get(key).is_none(), "`{key}` is left out when default: {v}");
        }
        let fmt = Schedule {
            text_type: Some("2.5mm".into()),
            border_pen: Some(crate::pen::Pen(6)),
            border_weight_mm: Some(0.5),
            suppress_zero: true,
            ..of("rooms")
        };
        let back: Schedule = serde_json::from_value(serde_json::to_value(&fmt).unwrap()).unwrap();
        assert_eq!(back, fmt);
        let e = serde_json::from_value::<Schedule>(json!({"name": "S", "of": "rooms", "bogus": 1})).unwrap_err();
        assert!(e.to_string().contains("bogus"), "{e}");
    }

    #[test]
    fn fields_carry_their_own_alignment_hidden_format_and_varies() {
        let mut s = house();
        s.execute(
            "schedule",
            &json!({
                "name": "Rooms",
                "category": "rooms",
                "grouped": true,
                "sort": [{"field": "Level"}],
                "fields": [
                    {"name": "Level", "hidden": true},
                    {"name": "Name", "heading": "Room", "alignment": "right", "heading_orientation": "vertical", "varies": {"custom": "several"}},
                    {"name": "Area", "total": true, "format": {"decimals": 1, "show_units": false, "prefix": "~", "suffix": "!"}},
                ],
            }),
        )
        .unwrap();
        let sc = s
            .model
            .elements
            .iter()
            .find_map(|(_, e)| match e {
                Element::Schedule(sc) => Some(sc.clone()),
                _ => None,
            })
            .unwrap();
        assert_eq!(sc.fields[1].heading_orientation, Some(HeadingOrientation::Vertical));
        assert_eq!(sc.fields[1].alignment, Some(Alignment::Right));
        assert_eq!(sc.fields[1].varies, Some(Varies::Custom("several".into())));
        assert_eq!(sc.fields[2].format.as_ref().and_then(|f| f.decimals), Some(1));
        // A hidden field is out of the table (columns, rows and totals), while it still sorts and groups.
        let t = table(&s.model, &sc).unwrap();
        assert_eq!(t.columns.iter().map(|c| c.heading.as_str()).collect::<Vec<_>>(), ["Room", "Area"]);
        assert_eq!((t.columns[0].alignment, t.columns[0].heading_orientation), (Alignment::Right, HeadingOrientation::Vertical));
        assert_eq!(t.rows.len(), 1, "the two rooms share Level 1");
        assert_eq!(t.rows[0][0], json!("several"), "Name differs in the group: its custom varies text");
        assert_eq!(t.rows[0][1], json!(48.0), "the group's Area is summed");
        assert_eq!(t.totals, Some(vec![Value::Null, json!(48.0)]));
        let c = &t.columns[1];
        let shown = affixed(
            c.prefix.as_deref(),
            c.suffix.as_deref(),
            shown_formatted(
                Show { units: s.model.units, display: &s.model.display, decimals: None, show_units: true, signs: None, rounding: None },
                c.kind,
                c.format.as_ref(),
                &t.rows[0][1],
            ),
        );
        assert_eq!(shown, "~48.0!", "one decimal, no unit, prefix and suffix");
        // The same format on a value that varies is left off: the text is not a number.
        assert_eq!(
            shown_formatted(
                Show { units: s.model.units, display: &s.model.display, decimals: None, show_units: true, signs: None, rounding: None },
                Kind::Text,
                Some(&FieldFormat { prefix: Some("~".into()), ..FieldFormat::default() }),
                &json!("several"),
            ),
            "several"
        );

        // What is refused: a format on a text field, too many decimals, every field hidden, and a long custom text.
        let mut with =
            |fields: Value| s.execute("schedule", &json!({"name": "Bad Rooms", "category": "rooms", "fields": fields})).unwrap_err();
        let e = with(json!([{"name": "Name", "format": {"decimals": 2}}]));
        assert!(e.contains("format") && e.contains("Name"), "{e}");
        let e = with(json!([{"name": "Area", "format": {"decimals": 7}}]));
        assert!(e.contains("decimals"), "{e}");
        let e = with(json!([{"name": "Name", "hidden": true}, {"name": "Area", "hidden": true}]));
        assert!(e.contains("hidden"), "{e}");
        let e = with(json!([{"name": "Name", "varies": {"custom": "x".repeat(MAX_TEXT + 1)}}]));
        assert!(e.contains("varies"), "{e}");
    }

    #[test]
    fn appearance_conditional_formats_and_named_styles_are_checked_and_copied() {
        let mut s = house();
        s.execute(
            "schedule",
            &json!({
                "name": "Styled",
                "category": "rooms",
                "fields": [
                    {"name": "Name", "alignment": "right", "width_mm": 35.0},
                    {"name": "Area", "total": true, "format": {"decimals": 1, "thousands": true}},
                ],
                "appearance": {
                    "heading": {"bold": true, "color": [10, 20, 30], "background": [240, 240, 250]},
                    "heading_case": "upper",
                    "row_height_mm": 8.0,
                    "cell_padding_mm": 1.5,
                    "rules": {"frame": {"pen": 8}, "rows": {"visible": false}, "totals": {"weight_mm": 0.5, "color": [1, 2, 3]}}
                },
                "conditional": [{"field": "Area", "op": "greater", "value": 0, "background": [255, 255, 0], "bold": true}],
                "total_label": "Sum",
                "save_style": "Std",
            }),
        )
        .unwrap();
        assert!(s.model.schedule_styles.contains_key("Std"));
        // A second schedule takes the style: appearance, conditional rules, and matching fields' visual formatting.
        s.execute("schedule", &json!({"name": "Copied", "category": "rooms", "fields": ["Name", "Area"], "style": "Std"})).unwrap();
        let copied = s
            .model
            .elements
            .iter()
            .find_map(|(_, e)| match e {
                Element::Schedule(sc) if sc.name == "Copied" => Some(sc.clone()),
                _ => None,
            })
            .unwrap();
        assert_eq!(copied.fields[0].alignment, Some(Alignment::Right));
        assert_eq!(copied.fields[0].width_mm, Some(35.0));
        assert_eq!(copied.fields[1].format.as_ref().and_then(|f| f.decimals), Some(1));
        assert_eq!(copied.appearance.heading_case, Some(TextCase::Upper));
        assert_eq!(copied.appearance.rules.frame.pen, Some(crate::pen::Pen(8)));
        assert_eq!(copied.conditional.len(), 1);
        assert_eq!(
            copied.total_label, None,
            "a named style keeps appearance, conditional formats and fields' formatting, not the totals label"
        );
        // The model checks the named styles too.
        assert!(crate::model::Model::new("T").check().is_ok());

        // Thousands, conditional looks, and what validation refuses.
        let show = Show { units: s.model.units, display: &s.model.display, decimals: None, show_units: true, signs: None, rounding: None };
        let fmt = FieldFormat { thousands: Some(true), decimals: Some(0), ..FieldFormat::default() };
        assert_eq!(shown_formatted(show, Kind::Number, Some(&fmt), &json!(1234567.0)), "1,234,567");
        let rules = vec![ConditionalFormat {
            field: "Area".into(),
            op: Op::Greater,
            value: json!(10.0),
            text_color: Some([1, 2, 3]),
            background: None,
            bold: true,
            ..Default::default()
        }];
        let look = cell_look(&rules, "Area", Kind::Area, &json!(18.0), s.model.units);
        assert_eq!((look.text_color, look.bold), (Some([1, 2, 3]), true));
        assert_eq!(cell_look(&rules, "Area", Kind::Area, &json!(2.0), s.model.units), CellLook::default());
        let mut err = |config: Value| -> String {
            let mut q = config.as_object().cloned().unwrap_or_default();
            q.insert("name".into(), json!("Bad Styled"));
            q.insert("category".into(), json!("rooms"));
            q.entry("fields").or_insert_with(|| json!(["Name", "Area"]));
            s.execute("schedule", &Value::Object(q)).unwrap_err()
        };
        let e = err(json!({"appearance": {"row_height_mm": 1000.0}}));
        assert!(e.contains("height"), "{e}");
        let e = err(json!({"appearance": {"rules": {"frame": {"pen": 99}}}}));
        assert!(e.contains("a line weight is a pen"), "{e}");
        let e = err(json!({"appearance": {"rules": {"frame": {"weight_mm": 99.0}}}}));
        assert!(e.contains("frame"), "{e}");
        let e = err(json!({"fields": [{"name": "Name", "width_mm": 5000.0}, "Area"]}));
        assert!(e.contains("width"), "{e}");
        let e = err(json!({"fields": ["Name", "Area"], "conditional": [{"field": "Area", "op": "greater", "value": 0}]}));
        assert!(e.contains("colour") && e.contains("bold"), "{e}");
        let e = err(
            json!({"fields": [{"name": "Area", "hidden": true}, "Name"], "conditional": [{"field": "Area", "op": "greater", "value": 0, "bold": true}]}),
        );
        assert!(e.contains("hidden"), "{e}");
        let e = err(json!({"style": "NoSuchStyle"}));
        assert!(e.contains("NoSuchStyle"), "{e}");
    }
}
