//! Viewport types: how a viewport's title, its underline, its automatic scale line and the lettering of both are shown.
//! A viewport's `type` names one of a project's `viewport_types`; changing its type changes those settings for every
//! viewport of it. A project starts with one (`Title and Scale`), and a file from before viewport types gives its
//! viewports types made from the title settings they held.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::model::{DEFAULT_TITLE_TEXT, MAX_TEXT, TITLE_MARGIN, TITLE_RULE_EXTRA, TitleAlign};
use crate::text::TextType;

/// The type a viewport starts in.
pub const DEFAULT_VIEWPORT: &str = "Title and Scale";
/// The most viewport types a project holds.
pub const MAX_TYPES: usize = 1000;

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

/// A viewport type: whether its title, automatic scale line and rule show, how wide its rule is beyond the name, where
/// the name and scale sit on the rule, the margin of the title from the frame, the text type of the lettering and the
/// template of the name.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ViewportType {
    /// Whether the view's title is drawn on its sheet.
    #[serde(default = "yes")]
    pub title_visible: bool,
    /// Whether the automatic scale line (`1 : n`) under the title is drawn.
    #[serde(default = "yes")]
    pub title_scale_visible: bool,
    /// Whether the line under the title is drawn.
    #[serde(default = "yes")]
    pub title_rule_visible: bool,
    /// How many mm wider than its name the line under the title is.
    #[serde(default = "rule_extra")]
    pub title_rule_extra: f64,
    /// Where the title's name and automatic scale sit on the line under the name: at its left end, centred on it or at
    /// its right end (each text aligned to that edge or centre).
    #[serde(default)]
    pub title_alignment: TitleAlign,
    /// Paper mm from the turned frame's left bound to the title's left end.
    #[serde(default = "margin")]
    pub title_margin: f64,
    /// Project text type naming the title's lettering; none, the built-in single-stroke lettering.
    #[serde(default)]
    pub title_type: Option<String>,
    /// What the title says, with `{Parameter}` fields filled from the view (`{View Name}` by default).
    #[serde(default = "default_text")]
    pub title_text: String,
}

impl Default for ViewportType {
    fn default() -> ViewportType {
        ViewportType {
            title_visible: true,
            title_scale_visible: true,
            title_rule_visible: true,
            title_rule_extra: TITLE_RULE_EXTRA,
            title_alignment: TitleAlign::Left,
            title_margin: TITLE_MARGIN,
            title_type: None,
            title_text: DEFAULT_TITLE_TEXT.into(),
        }
    }
}

impl ViewportType {
    /// An error saying what to fix, unless its title settings can be drawn.
    pub fn check(&self, who: &str, text_types: &BTreeMap<String, TextType>) -> Result<(), String> {
        if !(self.title_margin.is_finite() && self.title_margin >= 0.0) {
            return Err(format!("{who}: `title_margin` {} isn't a number 0 mm or more", self.title_margin));
        }
        if !(self.title_rule_extra.is_finite() && self.title_rule_extra >= 0.0) {
            return Err(format!("{who}: `title_rule_extra` {} isn't a number 0 mm or more", self.title_rule_extra));
        }
        if let Some(name) = &self.title_type
            && !text_types.contains_key(name)
        {
            let there: Vec<&str> = text_types.keys().map(String::as_str).collect();
            return Err(format!(
                "{who}: its title's text type `{name}` isn't in the project: there are {}",
                if there.is_empty() { "none".to_string() } else { there.join(", ") }
            ));
        }
        if self.title_text.chars().count() > MAX_TEXT || self.title_text.chars().any(|c| c.is_control()) {
            return Err(format!("{who}: `title_text` is one line of up to {MAX_TEXT} characters, filled with `{{Parameter}}` fields"));
        }
        Ok(())
    }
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
