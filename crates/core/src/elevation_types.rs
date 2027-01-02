//! Spot elevations' and levels' types, as Revit's type parameters: the units and places a label reads its height in, the
//! marker drawn with it (a filled triangle for a spot elevation; none, an open triangle or a circle for a level) and the
//! lettering of its text. A project starts with one of each, and a label without a type takes the first.
//!
//! Signs are not a type's: a project writes them once (`Model::signs`, `crate::dims::Signs`), and a label keeps its own
//! convention when the project sets none.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::dims::Signs;
use crate::level_heads::Sides;
use crate::model::Model;
use crate::text::TextType;
use crate::units::Units;

/// The type a spot elevation starts in.
pub const DEFAULT_SPOT: &str = "Spot Elevation";
/// The type a level's label starts in.
pub const DEFAULT_LEVEL: &str = "Level Head";
/// The most spot elevation types, and level types, a project holds.
pub const MAX_TYPES: usize = 1000;

/// The units and places a label reads: its own, or the project's where it has none.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ElevationFormat {
    /// Its own units; none, the project's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub units: Option<Units>,
    /// Places after the point; none, the project's precision.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub decimals: Option<u8>,
}

impl ElevationFormat {
    /// An error saying what to fix, unless the format can letter a height.
    pub fn check(&self, who: &str) -> Result<(), String> {
        let Some(decimals) = self.decimals else { return Ok(()) };
        if decimals > 6 {
            return Err(format!("{who}: its decimals, {decimals}, is more than 6"));
        }
        if let Some(units) = self.units {
            if matches!(units, Units::Inches | Units::FeetInches) {
                return Err(format!(
                    "{who}: its units, {}, are inches or feet and inches, which round to sixteenths; leave `decimals` out",
                    units.name()
                ));
            }
            let Some(range) = units.decimals() else {
                return Err(format!(
                    "{who}: its units, {}, are inches or feet and inches, which round to sixteenths; leave `decimals` out",
                    units.name()
                ));
            };
            if !range.contains(&decimals) {
                return Err(format!(
                    "{who}: its decimals, {decimals}, isn't from {} to {} in {}",
                    range.start(),
                    range.end(),
                    units.name()
                ));
            }
        }
        Ok(())
    }

    /// A height in mm as the label reads it: the type's units and places, else the project's, signed as `signs` says.
    pub fn text(&self, mm: f64, project: Units, project_decimals: Option<u8>, signs: &Signs) -> String {
        let units = self.units.unwrap_or(project);
        // A metric project's places are no fraction of an inch: a label in inches there shows sixteenths.
        let fractions = |u: Units| matches!(u, Units::Inches | Units::FeetInches);
        let projects = project_decimals.filter(|_| !fractions(units) || fractions(project));
        crate::dims::signed(units, self.decimals.or(projects), signs, mm)
    }
}

/// What a spot elevation's mark is: a filled triangle standing on the point, or nothing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SpotElevationSymbol {
    None,
    /// The filled triangle a spot elevation has always drawn, its tip on the point.
    #[default]
    Triangle,
    /// Its value in a rectangular frame on the shelf, as Ukrainian drawings mark a level.
    Rectangle,
    /// The spot's annotation family, in `heading.family`.
    AnnotationFamily,
}

/// What a level's label draws on its line: nothing, an open triangle pointing down, or a circle.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LevelSymbol {
    #[default]
    None,
    /// GB/T 50001's open triangle, its point on the line.
    Triangle,
    /// A circle on the line's end.
    Circle,
    /// The level's annotation family, in `heading.family`.
    AnnotationFamily,
}

fn symbol_size() -> f64 {
    5.0
}
fn font() -> String {
    crate::text::LETTERING.into()
}
fn text_size() -> f64 {
    2.0
}
fn one() -> f64 {
    1.0
}
fn yes() -> bool {
    true
}

/// The lettering of a label's text: its font, size and style.
pub trait ElevationLettering {
    fn font(&self) -> &str;
    fn text_size(&self) -> f64;
    fn bold(&self) -> bool;
    fn italic(&self) -> bool;
    fn underline(&self) -> bool;
    fn width_factor(&self) -> f64;
    fn text_color(&self) -> [u8; 3];

    fn lettering(&self) -> TextType {
        TextType {
            font: self.font().to_string(),
            size: self.text_size(),
            bold: self.bold(),
            italic: self.italic(),
            underline: self.underline(),
            width_factor: self.width_factor(),
            color: self.text_color(),
            ..TextType::default()
        }
    }

    fn check_text(&self, who: &str) -> Result<(), String> {
        let n = self.font().trim().chars().count();
        if n == 0 || n > crate::model::MAX_TEXT || self.font().chars().any(char::is_control) {
            return Err(format!("{who}: a font is named by up to {} characters", crate::model::MAX_TEXT));
        }
        if !(self.text_size() > 0.0 && self.text_size() <= 100.0) {
            return Err(format!("{who}: its text size, {} mm, isn't above 0 and at most 100", self.text_size()));
        }
        if !(0.1..=10.0).contains(&self.width_factor()) {
            return Err(format!("{who}: its width factor, {}, isn't from 0.1 to 10", self.width_factor()));
        }
        Ok(())
    }
}

/// A spot elevation type: its format, its marker and its lettering.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SpotElevationType {
    #[serde(default)]
    pub units: Option<Units>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub decimals: Option<u8>,
    #[serde(default)]
    pub heading: crate::headings::Heading,
    #[serde(default)]
    pub symbol: SpotElevationSymbol,
    #[serde(default = "symbol_size")]
    pub symbol_size: f64,
    #[serde(default = "font")]
    pub font: String,
    #[serde(default = "text_size")]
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

impl Default for SpotElevationType {
    fn default() -> SpotElevationType {
        SpotElevationType {
            units: None,
            decimals: None,
            heading: crate::headings::Heading::default(),
            symbol: SpotElevationSymbol::Triangle,
            symbol_size: symbol_size(),
            font: font(),
            text_size: text_size(),
            bold: false,
            italic: false,
            underline: false,
            width_factor: 1.0,
            text_color: [0, 0, 0],
        }
    }
}

impl ElevationLettering for SpotElevationType {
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

impl SpotElevationType {
    pub fn format(&self) -> ElevationFormat {
        ElevationFormat { units: self.units, decimals: self.decimals }
    }

    pub fn check(&self, name: &str) -> Result<(), String> {
        let who = format!("spot elevation type `{name}`");
        self.format().check(&who)?;
        self.check_text(&who)?;
        self.heading.check(&who, &["value", "elevation", "type", "scale"])?;
        if !(0.0..=50.0).contains(&self.symbol_size) {
            return Err(format!("{who}: its symbol size, {} mm on paper, isn't from 0 to 50", self.symbol_size));
        }
        Ok(())
    }
}

/// A level type: its format, whether its name shows, its marker and its lettering.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LevelType {
    #[serde(default)]
    pub units: Option<Units>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub decimals: Option<u8>,
    #[serde(default)]
    pub heading: crate::headings::Heading,
    #[serde(default = "yes")]
    pub show_name: bool,
    #[serde(default)]
    pub symbol: LevelSymbol,
    #[serde(default = "symbol_size")]
    pub symbol_size: f64,
    /// The ends of its line it has a head at, where a view doesn't turn one on or off.
    #[serde(default, skip_serializing_if = "Sides::is_default")]
    pub heads: Sides,
    #[serde(default = "font")]
    pub font: String,
    #[serde(default = "text_size")]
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

impl Default for LevelType {
    fn default() -> LevelType {
        LevelType {
            units: None,
            decimals: None,
            heading: crate::headings::Heading::default(),
            show_name: true,
            symbol: LevelSymbol::None,
            symbol_size: symbol_size(),
            heads: Sides::default(),
            font: font(),
            text_size: text_size(),
            bold: false,
            italic: false,
            underline: false,
            width_factor: 1.0,
            text_color: [0, 0, 0],
        }
    }
}

impl ElevationLettering for LevelType {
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

impl LevelType {
    pub fn format(&self) -> ElevationFormat {
        ElevationFormat { units: self.units, decimals: self.decimals }
    }

    pub fn check(&self, name: &str) -> Result<(), String> {
        let who = format!("level type `{name}`");
        self.format().check(&who)?;
        self.check_text(&who)?;
        self.heading.check(&who, &["name", "level", "value", "elevation", "type", "scale"])?;
        if !(0.0..=50.0).contains(&self.symbol_size) {
            return Err(format!("{who}: its symbol size, {} mm on paper, isn't from 0 to 50", self.symbol_size));
        }
        Ok(())
    }
}

/// The spot elevation types a project starts with.
pub fn spot_types() -> BTreeMap<String, SpotElevationType> {
    BTreeMap::from([(DEFAULT_SPOT.to_string(), SpotElevationType::default())])
}

/// The level types a project starts with.
pub fn level_types() -> BTreeMap<String, LevelType> {
    BTreeMap::from([(DEFAULT_LEVEL.to_string(), LevelType::default())])
}

/// The type a new spot elevation takes when none is named.
pub fn default_spot_type(types: &BTreeMap<String, SpotElevationType>) -> Option<&String> {
    types.get_key_value(DEFAULT_SPOT).map(|(k, _)| k).or_else(|| types.keys().next())
}

/// The type a level's label takes when it names none.
pub fn default_level_type(types: &BTreeMap<String, LevelType>) -> Option<&String> {
    types.get_key_value(DEFAULT_LEVEL).map(|(k, _)| k).or_else(|| types.keys().next())
}

/// The signs a spot elevation keeps when neither the project nor Length sets any: `+3000`, `±0`.
pub fn spot_signs(m: &Model) -> Signs {
    m.drawing_signs(Signs { positive: crate::dims::PositiveSign::Always, zero: crate::dims::ZeroSign::Signed, ..Signs::default() })
}

/// The signs a level label keeps when neither the project nor Length sets any: unsigned.
pub fn level_signs(m: &Model) -> Signs {
    m.drawing_signs(Signs { positive: crate::dims::PositiveSign::Never, zero: crate::dims::ZeroSign::Plain, ..Signs::default() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_format_takes_its_own_units_and_places_over_the_projects() {
        let f = ElevationFormat { units: Some(Units::Metres), decimals: Some(3) };
        assert_eq!(f.text(3600.0, Units::Millimetres, Some(0), &Signs::default()), "+3.600");
        let f = ElevationFormat { units: None, decimals: None };
        assert_eq!(f.text(3600.0, Units::Metres, Some(3), &Signs::default()), "+3.600");
    }

    #[test]
    fn a_height_in_inches_is_to_the_fraction_the_project_shows() {
        let text = |units, project, decimals| ElevationFormat { units, decimals: None }.text(50.0, project, decimals, &Signs::default());
        assert_eq!(text(None, Units::FeetInches, Some(3)), "+0'-2\"");
        assert_eq!(text(None, Units::FeetInches, None), "+0'-1 15/16\"");
        // Its own feet and inches in a project in metres, whose three places are not eighths of an inch.
        assert_eq!(text(Some(Units::FeetInches), Units::Metres, Some(3)), "+0'-1 15/16\"");
        assert_eq!(text(Some(Units::Inches), Units::FeetInches, Some(3)), "+2\"");
    }

    #[test]
    fn a_type_rejects_places_inches_cannot_show() {
        let t = SpotElevationType { units: Some(Units::FeetInches), decimals: Some(2), ..SpotElevationType::default() };
        assert!(t.check("Feet").is_err());
        let t = SpotElevationType { units: Some(Units::Millimetres), decimals: Some(7), ..SpotElevationType::default() };
        assert!(t.check("Seven").is_err());
    }
}
