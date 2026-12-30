//! Section and elevation types: the marker a view draws and the heading that names it. A heading
//! may be a built-in mark or, once annotation families exist, a two-dimensional family; its text
//! may be a template over the view's own values (`{number}`, `{name}`, `{type}`, `{scale}`; a section's
//! too where it is drawn, `{sheet}` and `{detail_number}`).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::elevation_types::ElevationLettering;
use crate::model::MAX_TEXT;

/// The type a section starts in.
pub const DEFAULT_SECTION: &str = "Section Head";
/// The type an elevation starts in.
pub const DEFAULT_ELEVATION: &str = "Elevation Head";
/// The most section types, and elevation types, a project holds.
pub const MAX_TYPES: usize = 1000;
/// The most a heading's offset may move it, mm on paper.
pub const MAX_OFFSET: f64 = 1000.0;
/// What a section's heading may read: its own values, and the sheet it is drawn on with its number there
/// (`Model::section_values`).
pub const SECTION_VALUES: &[&str] = &["number", "name", "type", "scale", "sheet", "detail_number"];

/// What a section draws at an end of its line.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SectionMarker {
    /// A flag pointing the way the section looks; its start by default.
    #[default]
    Flag,
    /// A short tick square to the line; its end by default.
    Tick,
    /// The end's annotation family, in `start_family`/`end_family`.
    AnnotationFamily,
    /// Nothing at this end.
    None,
}

/// What an elevation draws at its mark.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ElevationMarker {
    /// A circle with a flag pointing the way it looks.
    #[default]
    CircleFlag,
    /// An arrow pointing the way it looks.
    Arrow,
    /// The elevation's annotation family, in `heading.family`.
    AnnotationFamily,
    /// Nothing; the name alone.
    None,
}

/// How a view's number is chosen.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NumberingMode {
    /// The number is given by the user and kept.
    #[default]
    Manual,
    /// A new view gets the next free number.
    Auto,
}

/// The alphabet a number uses.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NumberStyle {
    #[default]
    Arabic,
    CyrillicUpper,
}

/// How a section or elevation is numbered.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Numbering {
    #[serde(default)]
    pub mode: NumberingMode,
    #[serde(default)]
    pub style: NumberStyle,
    /// The next number, when one is fixed; none, the next free one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next: Option<String>,
    #[serde(default)]
    pub prefix: String,
    #[serde(default)]
    pub suffix: String,
    /// What stands between a prefix, the number and a suffix, when all are used.
    #[serde(default)]
    pub separator: String,
    /// Letters the standard skips.
    #[serde(default)]
    pub exclude: Vec<char>,
}

impl Default for Numbering {
    fn default() -> Numbering {
        Numbering {
            mode: NumberingMode::Manual,
            style: NumberStyle::Arabic,
            next: None,
            prefix: String::new(),
            suffix: String::new(),
            separator: String::new(),
            exclude: Vec::new(),
        }
    }
}

impl Numbering {
    /// `number` with its prefix and suffix, as the label reads it.
    pub fn format(&self, number: &str) -> String {
        if number.is_empty() {
            return String::new();
        }
        let mut out = String::new();
        if !self.prefix.is_empty() {
            out.push_str(&self.prefix);
            out.push_str(&self.separator);
        }
        out.push_str(number);
        if !self.suffix.is_empty() {
            out.push_str(&self.separator);
            out.push_str(&self.suffix);
        }
        out
    }
}

/// A two-dimensional annotation family used as a heading.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HeadingFamily {
    /// The family's name in the project.
    pub family: String,
    /// The family type; none, its first.
    #[serde(default, rename = "type", skip_serializing_if = "Option::is_none")]
    pub type_name: Option<String>,
    /// How far the family stands from the heading's anchor, mm on paper.
    #[serde(default)]
    pub offset: [f64; 2],
    /// Constant values of the family's instance parameters.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub params: BTreeMap<String, String>,
    /// Owner values a family parameter reads: parameter name -> template such as `{name}`.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub bindings: BTreeMap<String, String>,
}

impl HeadingFamily {
    /// The family type it names, or the family's first when it names none; a named type the family
    /// hasn't stays named, so `check` can refuse it.
    pub fn type_name<'a>(&'a self, family: &'a crate::family::Family) -> &'a str {
        self.type_name
            .as_deref()
            .filter(|n| !n.trim().is_empty())
            .unwrap_or_else(|| family.types.keys().next().map(String::as_str).unwrap_or(""))
    }
}

/// A heading: an optional family, the offset of the built-in text, and its label.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Heading {
    /// The family that draws this heading; none, the built-in mark.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub family: Option<HeadingFamily>,
    /// How far the built-in text stands from its anchor, mm on paper.
    #[serde(default)]
    pub text_offset: [f64; 2],
    /// The built-in label: `{number}`, `{name}`, `{type}`, `{scale}`, a section's `{sheet}` and `{detail_number}`; none, the
    /// view's old text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
}

impl Heading {
    /// An error saying what to fix, unless the heading can be stored: its offsets finite and
    /// within [`MAX_OFFSET`], its label one line with known substitutions.
    pub fn check(&self, who: &str, allowed: &[&str]) -> Result<(), String> {
        if !self.text_offset.iter().all(|x| x.is_finite() && x.abs() <= MAX_OFFSET) {
            return Err(format!("{who}: its text offset is not two finite millimetres within {MAX_OFFSET}"));
        }
        if let Some(family) = &self.family {
            if family.family.trim().is_empty() || family.family.chars().count() > MAX_TEXT {
                return Err(format!("{who}: a heading family is named by up to {MAX_TEXT} characters"));
            }
            if !family.offset.iter().all(|x| x.is_finite() && x.abs() <= MAX_OFFSET) {
                return Err(format!("{who}: its family offset is not two finite millimetres within {MAX_OFFSET}"));
            }
            for key in family.params.keys().chain(family.bindings.keys()) {
                if key.trim().is_empty() || key.chars().count() > MAX_TEXT {
                    return Err(format!("{who}: a family parameter is named by up to {MAX_TEXT} characters"));
                }
            }
            for template in family.bindings.values() {
                for name in fields(template) {
                    if name != "heading_text" && !allowed.contains(&name.as_str()) {
                        return Err(format!(
                            "{who}: `{{{name}}}` isn't a heading value; use {}",
                            allowed.iter().map(|n| format!("{{{n}}}")).collect::<Vec<_>>().join(", ")
                        ));
                    }
                }
            }
        }
        if let Some(label) = &self.label {
            if label.chars().count() > MAX_TEXT || label.chars().any(char::is_control) {
                return Err(format!("{who}: its label is one line of up to {MAX_TEXT} characters"));
            }
            for name in fields(label) {
                if !allowed.contains(&name.as_str()) {
                    return Err(format!(
                        "{who}: `{{{name}}}` isn't a heading value; use {}",
                        allowed.iter().map(|n| format!("{{{n}}}")).collect::<Vec<_>>().join(", ")
                    ));
                }
            }
        }
        Ok(())
    }
}

/// The `{name}` fields a label reads.
fn fields(label: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = label;
    while let Some(start) = rest.find('{') {
        let after = &rest[start + 1..];
        let Some(end) = after.find('}') else { break };
        out.push(after[..end].to_string());
        rest = &after[end + 1..];
    }
    out
}

/// `template` with every `{name}` replaced by `values`; a name it doesn't know is left as it is.
pub fn heading_text(template: Option<&str>, values: &BTreeMap<&str, String>, default: String) -> String {
    let Some(template) = template else { return default };
    let mut out = String::with_capacity(template.len());
    let mut rest = template;
    while let Some(start) = rest.find('{') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        match after.find('}') {
            Some(end) => {
                let name = &after[..end];
                match values.get(name) {
                    Some(value) => out.push_str(value),
                    None => {
                        out.push('{');
                        out.push_str(name);
                        out.push('}');
                    }
                }
                rest = &after[end + 1..];
            }
            None => {
                out.push_str(&rest[start..]);
                return out;
            }
        }
    }
    out.push_str(rest);
    out
}

/// A section type: the marks at its ends, its heading and its numbering.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SectionType {
    #[serde(default)]
    pub start_marker: SectionMarker,
    #[serde(default)]
    pub end_marker: SectionMarker,
    #[serde(default)]
    pub heading: Heading,
    /// The family at the start, when `start_marker` is `annotation_family`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start_family: Option<HeadingFamily>,
    /// The family at the end, when `end_marker` is `annotation_family`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end_family: Option<HeadingFamily>,
    #[serde(default)]
    pub numbering: Numbering,
    #[serde(default = "font")]
    pub font: String,
    #[serde(default = "section_text_size")]
    pub text_size: f64,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub bold: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub italic: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub underline: bool,
    #[serde(default = "one")]
    pub width_factor: f64,
    #[serde(default)]
    pub text_color: [u8; 3],
}

impl Default for SectionType {
    fn default() -> SectionType {
        SectionType {
            start_marker: SectionMarker::Flag,
            end_marker: SectionMarker::Tick,
            heading: Heading::default(),
            start_family: None,
            end_family: None,
            numbering: Numbering::default(),
            font: font(),
            text_size: section_text_size(),
            bold: false,
            italic: false,
            underline: false,
            width_factor: 1.0,
            text_color: [25, 25, 25],
        }
    }
}

impl SectionType {
    pub fn check(&self, name: &str) -> Result<(), String> {
        let who = format!("section type `{name}`");
        self.check_text(&who)?;
        self.heading.check(&who, SECTION_VALUES)?;
        for (what, family) in [("start", &self.start_family), ("end", &self.end_family)] {
            if let Some(family) = family {
                let h = Heading { family: Some(family.clone()), ..Heading::default() };
                h.check(&format!("{who}: its {what} heading"), SECTION_VALUES)?;
            }
        }
        Ok(())
    }
}

impl ElevationLettering for SectionType {
    fn font(&self) -> &str {
        &self.font
    }
    fn text_size(&self) -> f64 {
        self.text_size
    }
    fn bold(&self) -> bool {
        self.bold
    }
    fn italic(&self) -> bool {
        self.italic
    }
    fn underline(&self) -> bool {
        self.underline
    }
    fn width_factor(&self) -> f64 {
        self.width_factor
    }
    fn text_color(&self) -> [u8; 3] {
        self.text_color
    }
}

/// An elevation type: the mark at its mark, its heading and its numbering.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ElevationType {
    #[serde(default)]
    pub marker: ElevationMarker,
    #[serde(default)]
    pub heading: Heading,
    #[serde(default)]
    pub numbering: Numbering,
    #[serde(default = "font")]
    pub font: String,
    #[serde(default = "section_text_size")]
    pub text_size: f64,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub bold: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub italic: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub underline: bool,
    #[serde(default = "one")]
    pub width_factor: f64,
    #[serde(default)]
    pub text_color: [u8; 3],
}

impl Default for ElevationType {
    fn default() -> ElevationType {
        ElevationType {
            marker: ElevationMarker::CircleFlag,
            heading: Heading::default(),
            numbering: Numbering::default(),
            font: font(),
            text_size: section_text_size(),
            bold: false,
            italic: false,
            underline: false,
            width_factor: 1.0,
            text_color: [25, 25, 25],
        }
    }
}

impl ElevationType {
    pub fn check(&self, name: &str) -> Result<(), String> {
        let who = format!("elevation type `{name}`");
        self.check_text(&who)?;
        self.heading.check(&who, &["number", "name", "type", "scale"])?;
        Ok(())
    }
}

impl ElevationLettering for ElevationType {
    fn font(&self) -> &str {
        &self.font
    }
    fn text_size(&self) -> f64 {
        self.text_size
    }
    fn bold(&self) -> bool {
        self.bold
    }
    fn italic(&self) -> bool {
        self.italic
    }
    fn underline(&self) -> bool {
        self.underline
    }
    fn width_factor(&self) -> f64 {
        self.width_factor
    }
    fn text_color(&self) -> [u8; 3] {
        self.text_color
    }
}

fn font() -> String {
    crate::text::LETTERING.into()
}

/// The old section marks' text height in the drawing's own units: kept so an old view draws as it did.
fn section_text_size() -> f64 {
    10.0
}

fn one() -> f64 {
    1.0
}

/// The section types a project starts with.
pub fn section_types() -> BTreeMap<String, SectionType> {
    BTreeMap::from([(DEFAULT_SECTION.to_string(), SectionType::default())])
}

/// The elevation types a project starts with.
pub fn elevation_types() -> BTreeMap<String, ElevationType> {
    BTreeMap::from([(DEFAULT_ELEVATION.to_string(), ElevationType::default())])
}

/// The type a new section takes when none is named.
pub fn default_section_type(types: &BTreeMap<String, SectionType>) -> Option<&String> {
    types.get_key_value(DEFAULT_SECTION).map(|(k, _)| k).or_else(|| types.keys().next())
}

/// The type a new elevation takes when none is named.
pub fn default_elevation_type(types: &BTreeMap<String, ElevationType>) -> Option<&String> {
    types.get_key_value(DEFAULT_ELEVATION).map(|(k, _)| k).or_else(|| types.keys().next())
}

/// The Cyrillic letters a numbered elevation may use, before a type's exclusions.
pub const CYRILLIC: &str = "АБВГДЕЖЗИЙКЛМНОПРСТУФХЦЧШЩЭЮЯ";

/// The number a view reads: its own, or the next free one when its type numbers automatically.
pub fn numbered(own: Option<&str>, numbering: &Numbering, next: impl FnOnce(&Numbering) -> String) -> Option<String> {
    match own {
        Some(n) if !n.trim().is_empty() => Some(n.to_string()),
        _ if numbering.mode == NumberingMode::Auto => Some(next(numbering)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_label_reads_the_values_it_names() {
        let values = BTreeMap::from([("number", "1".to_string()), ("name", "A".to_string())]);
        assert_eq!(heading_text(Some("{number} — {name}"), &values, String::new()), "1 — A");
        assert_eq!(heading_text(None, &values, "old".into()), "old");
        assert_eq!(heading_text(Some("{unknown}"), &values, String::new()), "{unknown}");
    }

    #[test]
    fn a_heading_rejects_an_unknown_substitution() {
        let h = Heading { label: Some("{foo}".into()), ..Heading::default() };
        assert!(h.check("test", &["name"]).is_err());
    }
}
