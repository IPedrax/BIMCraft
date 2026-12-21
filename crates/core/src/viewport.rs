//! Viewport types: how a viewport's title, its underline, its automatic scale line and the lettering of both are shown.
//! A viewport's `type` names one of a project's `viewport_types`; changing its type changes those settings for every
//! viewport of it. A project starts with one (`Title and Scale`), and a file from before viewport types gives its
//! viewports types made from the title settings they held.
//!
//! A type's title is either the standard built-in title (with its template, rule and automatic scale) or an annotation
//! family placed on the sheet, whose instance parameters read the view's title values (`{View Name}`, `{View Scale}`…).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::family::Family;
use crate::geom::P2;
use crate::headings::HeadingFamily;
use crate::model::{DEFAULT_TITLE_TEXT, MAX_TEXT, Model, TITLE_MARGIN, TITLE_RULE_EXTRA, TitleAlign};
use crate::text::TextType;

/// The type a viewport starts in.
pub const DEFAULT_VIEWPORT: &str = "Title and Scale";
/// The most viewport types a project holds.
pub const MAX_TYPES: usize = 1000;

/// The view values a title family's parameter bindings can read, as a hint for the dialog and Properties.
pub const TITLE_FIELDS: &str = "{View Name}, {View Scale}, {Detail Level}, {Visual Style}, {Rotation}, {Detail Number}, {Number}, {Type}, {Parent View}, project parameters";

/// Which title a viewport type draws: the standard title (name, rule and scale) or an annotation family.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TitleSource {
    #[default]
    Standard,
    Family,
}

impl TitleSource {
    pub const ALL: [TitleSource; 2] = [TitleSource::Standard, TitleSource::Family];

    /// Its name, as a file and a command write it.
    pub fn word(self) -> &'static str {
        match self {
            TitleSource::Standard => "standard",
            TitleSource::Family => "family",
        }
    }

    /// The one `word` names; `annotation` is accepted for a family too.
    pub fn parse(s: &str) -> Option<TitleSource> {
        match s.trim().to_ascii_lowercase().as_str() {
            "standard" => Some(TitleSource::Standard),
            "family" | "annotation" => Some(TitleSource::Family),
            _ => None,
        }
    }
}

fn yes() -> bool {
    true
}

fn rule_extra() -> f64 {
    TITLE_RULE_EXTRA
}

fn margin() -> f64 {
    TITLE_MARGIN
}

fn default_text() -> String {
    DEFAULT_TITLE_TEXT.into()
}

/// A viewport type: whether its standard title, automatic scale line and rule show, how wide its rule is beyond the
/// name, where the name and scale sit on the rule, the margin of the title from the frame, the title's offset from its
/// base place, the text type of the lettering and the template of the name; or an annotation family as the title,
/// with its type, offset and parameter links to the view's title values.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ViewportType {
    /// Which title it draws: the standard one, else an annotation family.
    #[serde(default)]
    pub title_source: TitleSource,
    /// Whether the standard view's title is drawn on its sheet.
    #[serde(default = "yes")]
    pub title_visible: bool,
    /// Whether the automatic scale line (`1 : n`) under the standard title is drawn.
    #[serde(default = "yes")]
    pub title_scale_visible: bool,
    /// Whether the line under the standard title is drawn.
    #[serde(default = "yes")]
    pub title_rule_visible: bool,
    /// How many mm wider than its name the line under the standard title is.
    #[serde(default = "rule_extra")]
    pub title_rule_extra: f64,
    /// Where the standard title's name and automatic scale sit on the line under the name: at its left end, centred on it
    /// or at its right end (each text aligned to that edge or centre).
    #[serde(default)]
    pub title_alignment: TitleAlign,
    /// Paper mm from the turned frame's left bound to the title's left end.
    #[serde(default = "margin")]
    pub title_margin: f64,
    /// Paper mm added to the title's base place: +x right, +y up.
    #[serde(default)]
    pub title_offset: P2,
    /// Legacy project text type naming the standard title's lettering (read from older files, copied into `title_format` and
    /// kept for references); none, the built-in lettering.
    #[serde(default)]
    pub title_type: Option<String>,
    /// How the standard title is lettered: its own formatting (font, size, bold, italic, underline, width factor, letter
    /// spacing, colour and border); none, the built-in single-stroke lettering. Held by the viewport type itself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title_format: Option<TextType>,
    /// What the standard title says, with `{Parameter}` fields filled from the view (`{View Name}` by default).
    #[serde(default = "default_text")]
    pub title_text: String,
    /// The annotation family that draws the title when `title_source` is `family`: its type, paper offset, constant
    /// instance parameters and bindings of its instance text parameters to the view's title values.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title_family: Option<HeadingFamily>,
}

impl Default for ViewportType {
    fn default() -> ViewportType {
        ViewportType {
            title_source: TitleSource::Standard,
            title_visible: true,
            title_scale_visible: true,
            title_rule_visible: true,
            title_rule_extra: TITLE_RULE_EXTRA,
            title_alignment: TitleAlign::Left,
            title_margin: TITLE_MARGIN,
            title_offset: P2(0.0, 0.0),
            title_type: None,
            title_format: None,
            title_text: DEFAULT_TITLE_TEXT.into(),
            title_family: None,
        }
    }
}

impl ViewportType {
    /// An error saying what to fix, unless its title settings can be drawn.
    pub fn check(&self, who: &str, m: &Model) -> Result<(), String> {
        if !(self.title_margin.is_finite() && self.title_margin >= 0.0) {
            return Err(format!("{who}: `title_margin` {} isn't a number 0 mm or more", self.title_margin));
        }
        if !(self.title_rule_extra.is_finite() && self.title_rule_extra >= 0.0) {
            return Err(format!("{who}: `title_rule_extra` {} isn't a number 0 mm or more", self.title_rule_extra));
        }
        if !self.title_offset.is_finite() {
            return Err(format!("{who}: `title_offset` {:?} isn't a point [x, y] in mm", [self.title_offset.0, self.title_offset.1]));
        }
        if let Some(name) = &self.title_type
            && !m.text_types.contains_key(name)
        {
            let there: Vec<&str> = m.text_types.keys().map(String::as_str).collect();
            return Err(format!(
                "{who}: its title's text type `{name}` isn't in the project: there are {}",
                if there.is_empty() { "none".to_string() } else { there.join(", ") }
            ));
        }
        if let Some(format) = &self.title_format {
            format.check_who(&format!("{who}'s title format"))?;
        }
        if self.title_text.chars().count() > MAX_TEXT || self.title_text.chars().any(|c| c.is_control()) {
            return Err(format!("{who}: `title_text` is one line of up to {MAX_TEXT} characters, filled with `{{Parameter}}` fields"));
        }
        if self.title_source == TitleSource::Family {
            let hf = self
                .title_family
                .as_ref()
                .ok_or_else(|| format!("{who}: its title is an annotation family but no title family is chosen"))?;
            let family = m.families.get(&hf.family).ok_or_else(|| {
                let names: Vec<&str> = m.families.keys().map(String::as_str).collect();
                format!("{who}: there's no family `{}` (there are: {})", hf.family, names.join(", "))
            })?;
            if !family.is_annotation() {
                return Err(format!("{who}: family `{}` is a component's, not an annotation family", hf.family));
            }
            let type_name = hf.type_name(family);
            if !family.types.contains_key(type_name) {
                let names: Vec<&str> = family.types.keys().map(String::as_str).collect();
                return Err(format!("{who}: family `{}` has no type `{type_name}` (there are: {})", hf.family, names.join(", ")));
            }
            if !hf.offset.iter().all(|x| x.is_finite()) {
                return Err(format!("{who}: its title family's offset isn't two finite millimetres"));
            }
            for name in hf.params.keys() {
                if !family.parameters.iter().any(|p| p.name == *name) {
                    return Err(format!("{who}: family `{}` has no parameter `{name}`", hf.family));
                }
            }
            for (name, template) in &hf.bindings {
                let p = family
                    .parameters
                    .iter()
                    .find(|p| p.name == *name)
                    .ok_or_else(|| format!("{who}: family `{}` has no parameter `{name}`", hf.family))?;
                if !p.instance {
                    return Err(format!("{who}: `{name}` is a type parameter; a binding needs an instance parameter"));
                }
                if !p.kind.text() {
                    return Err(format!("{who}: `{name}` is {}, not text", p.kind.said()));
                }
                if template.chars().count() > MAX_TEXT || template.chars().any(|c| c.is_control()) {
                    return Err(format!(
                        "{who}: its binding of `{name}` is one line of up to {MAX_TEXT} characters, filled with `{{Parameter}}` fields"
                    ));
                }
            }
        }
        Ok(())
    }
}

/// The default template a family parameter reads, by its common name: `Title` or `Name` reads `{View Name}`, `Scale`
/// reads `{View Scale}`, and so on.
pub fn title_binding_default(parameter: &str) -> Option<&'static str> {
    let name = parameter.trim().to_ascii_lowercase().replace(['_', '-'], " ");
    match name.as_str() {
        "title" | "name" | "view" | "view name" | "viewname" => Some("{View Name}"),
        "scale" | "view scale" | "viewscale" => Some("{View Scale}"),
        "detail" | "detail number" | "detailnumber" | "detail no" => Some("{Detail Number}"),
        "number" | "no" | "mark" => Some("{Number}"),
        "type" | "view type" => Some("{Type}"),
        "detail level" | "detaillevel" | "level of detail" => Some("{Detail Level}"),
        "visual style" | "visualstyle" | "style" => Some("{Visual Style}"),
        "rotation" | "angle" => Some("{Rotation}"),
        "parent" | "parent view" | "parentview" => Some("{Parent View}"),
        "associated level" | "associatedlevel" => Some("{Associated Level}"),
        "elevation" => Some("{Elevation}"),
        _ => None,
    }
}

/// The default parameter links of an annotation family used as a viewport title: each of its instance text parameters
/// whose name is a common title field reads that view value.
pub fn default_title_bindings(family: &Family) -> BTreeMap<String, String> {
    family
        .parameters
        .iter()
        .filter(|p| p.instance && p.kind.text())
        .filter_map(|p| title_binding_default(&p.name).map(|value| (p.name.clone(), value.to_string())))
        .collect()
}

/// The title family block a type gets for annotation family `name`: its first type, no offset or constants, and its
/// default parameter links.
pub fn title_family_entry(name: &str, family: &Family) -> HeadingFamily {
    HeadingFamily {
        family: name.to_string(),
        type_name: family.types.keys().next().cloned(),
        offset: [0.0, 0.0],
        params: BTreeMap::new(),
        bindings: default_title_bindings(family),
    }
}

/// The first annotation family in the project as a title family, if it has one.
pub fn default_title_family(m: &Model) -> Option<HeadingFamily> {
    m.families.iter().find(|(_, f)| f.is_annotation()).map(|(name, f)| title_family_entry(name, f))
}

/// The types a project starts with: one title with its scale and rule.
pub fn default_types() -> BTreeMap<String, ViewportType> {
    BTreeMap::from([(DEFAULT_VIEWPORT.to_string(), ViewportType::default())])
}

/// The type a viewport gets when none is named: `Title and Scale`, else the first by name.
pub fn default_type(types: &BTreeMap<String, ViewportType>) -> Option<&str> {
    if types.contains_key(DEFAULT_VIEWPORT) { Some(DEFAULT_VIEWPORT) } else { types.keys().next().map(String::as_str) }
}

/// A free viewport type name of `base`, numbering it `base 2`, `base 3`… when `base` is taken.
pub fn fresh_name(types: &BTreeMap<String, ViewportType>, base: &str) -> String {
    if !types.contains_key(base) {
        return base.to_string();
    }
    let mut n = 2;
    loop {
        let name = format!("{base} {n}");
        if !types.contains_key(&name) {
            return name;
        }
        n += 1;
    }
}
