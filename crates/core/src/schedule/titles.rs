//! The lines of text under a schedule's title ([`TitleLine`]), each with the project's values where it asks for them:
//! `Issued for [Project: Client Name]`.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::belongs::{Source, project_value};
use super::{Alignment, MAX_TEXT, ROW_HEIGHT_MM};
use crate::model::Model;

/// The most title lines.
pub const MAX_LINES: usize = 16;

/// A line of text under a schedule's title.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TitleLine {
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_type: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alignment: Option<Alignment>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background: Option<[u8; 3]>,
    /// Its height on paper, mm; its lettering's without one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height_mm: Option<f64>,
}

/// What is wrong with title lines `lines`.
pub(super) fn check(m: &Model, lines: &[TitleLine]) -> Result<(), String> {
    if lines.len() > MAX_LINES {
        return Err(format!("it has {} title lines; up to {MAX_LINES}", lines.len()));
    }
    for (i, l) in lines.iter().enumerate() {
        let who = format!("title line {}", i + 1);
        if l.text.chars().count() > MAX_TEXT || l.text.contains(['\n', '\r']) {
            return Err(format!("{who} is one line of up to {MAX_TEXT} characters"));
        }
        if let Some(t) = l.text_type.as_ref().filter(|t| !m.text_types.contains_key(*t)) {
            return Err(format!("{who}: there's no text type `{t}`"));
        }
        if let Some(h) = l.height_mm
            && !(h.is_finite() && ROW_HEIGHT_MM.contains(&h))
        {
            return Err(format!("{who}: a height is {} to {} mm on paper, not {h}", ROW_HEIGHT_MM.start(), ROW_HEIGHT_MM.end()));
        }
    }
    Ok(())
}

/// Title line `text` with the project's values put in for what it names in brackets; a name the project hasn't stays as it is.
pub fn said(m: &Model, text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(at) = rest.find('[') {
        let (before, from) = rest.split_at(at);
        out.push_str(before);
        let value = from.find(']').and_then(|end| {
            let (source, field) = super::belongs::split(from.get(1..end)?)?;
            (source == Source::Project && source.fields(m, "").iter().any(|(n, _)| n == field)).then(|| (end, project_value(m, field)))
        });
        match value {
            Some((end, v)) => {
                match v {
                    Value::Null => {}
                    Value::String(s) => out.push_str(&s),
                    v => out.push_str(&v.to_string()),
                }
                rest = from.get(end + 1..).unwrap_or_default();
            }
            None => {
                out.push('[');
                rest = from.get(1..).unwrap_or_default();
            }
        }
    }
    out.push_str(rest);
    out
}
