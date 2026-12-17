//! A plugin function's report: the text it wrote, under the label of the button that ran it, in a dialog of its own, with Copy to take all of it to
//! the clipboard. A report is plain text (every plugin's, before Markdown) or the Markdown subset `markdown.rs` parses, parsed once when the report
//! opens and laid out here as rows: a heading strong, a paragraph, a list item a row, a table's cells side by side, code and quotes as lines. egui's
//! `plugins.rs` is the model (its drawing keeps inline marks; here a mark is dropped and a link that may be opened is written with its address).

use serde_json::Value;

use super::{Cell, Discipline, Foot, Host, Outcome, Section};
use crate::lang::{t, tf};
use crate::markdown::{self, Block, Document, MAX_REPORT_TEXT, Span};

/// The width of a row, points.
const WIDTH: f32 = 680.0;
/// The most rows a report shows: the rest is in what Copy takes.
const MOST_ROWS: usize = 1500;

/// How a plugin wrote its report: plain text, as every plugin did before Markdown, or Markdown for the dialog to lay out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Text,
    Markdown,
}

impl Format {
    /// The format a report object names; `None` when it names one this version doesn't know.
    pub fn named(name: &str) -> Option<Format> {
        match name {
            "text" => Some(Format::Text),
            "markdown" => Some(Format::Markdown),
            _ => None,
        }
    }
}

/// What a plugin's answer's `report` holds: a string is a text report, and an object carries the text and, optionally, its format. Anything
/// else is refused with one line that says why.
pub fn parts(report: &Value) -> Result<(String, Format), String> {
    match report {
        Value::String(text) => Ok((text.clone(), Format::Text)),
        Value::Object(fields) => {
            let Some(text) = fields.get("text").and_then(Value::as_str) else {
                return Err("report.text must be a string".to_string());
            };
            let format = match fields.get("format") {
                None => Format::Text,
                Some(Value::String(name)) => {
                    Format::named(name).ok_or_else(|| format!("report.format `{name}` isn't known: only `text` and `markdown` are"))?
                }
                Some(other) => return Err(format!("report.format must be a string, not {other}")),
            };
            Ok((text.to_string(), format))
        }
        other => Err(format!("report must be a string or an object with `text`, not {other}")),
    }
}

/// Cuts a report to [`MAX_REPORT_TEXT`] at a character boundary. It answers the text and whether it was cut.
fn cut(text: &str) -> (&str, bool) {
    if text.len() <= MAX_REPORT_TEXT {
        return (text, false);
    }
    let mut end = MAX_REPORT_TEXT;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    (&text[..end], true)
}

/// A line of spans as plain words: a link that may be opened is written with its address.
fn plain(spans: &[Span]) -> String {
    let mut out = String::new();
    for s in spans {
        out.push_str(&s.text);
        if let Some(url) = s.link.as_deref().filter(|u| markdown::active_link(u)) {
            out.push_str(&format!(" ({url})"));
        }
    }
    out
}

/// The rows of `blocks`, each prefixed by `lead` (the quotes it is in).
fn rows(blocks: &[Block], lead: &str, out: &mut Vec<Vec<Cell>>) {
    for block in blocks {
        if out.len() >= MOST_ROWS {
            return;
        }
        match block {
            Block::Heading { spans, .. } => out.push(vec![Cell::head(format!("{lead}{}", plain(spans)), WIDTH)]),
            Block::Paragraph(spans) => out.push(vec![Cell::text(format!("{lead}{}", plain(spans)), WIDTH)]),
            Block::List(list) => {
                for item in &list.items {
                    let marker = if item.ordered { format!("{}.", item.number) } else { "\u{2022}".to_string() };
                    let indent = " ".repeat(item.indent.min(16));
                    out.push(vec![Cell::text(format!("{lead}{indent}{marker} {}", plain(&item.spans)), WIDTH)]);
                }
            }
            Block::Code(code) => out.extend(code.lines().map(|l| vec![Cell::text(format!("{lead}    {l}"), WIDTH)])),
            Block::Quote(inner) => rows(inner, &format!("{lead}> "), out),
            Block::Rule => out.push(vec![Cell::text("-".repeat(48), WIDTH)]),
            Block::Table(table) => {
                let columns = table.header.len().max(1);
                let width = (WIDTH / columns as f32).max(60.0);
                out.push(table.header.iter().map(|c| Cell::head(plain(c), width)).collect());
                out.extend(table.rows.iter().map(|r| r.iter().map(|c| Cell::text(plain(c), width)).collect()));
            }
        }
    }
}

/// A report open in a dialog.
pub struct Report {
    title: String,
    text: String,
    format: Format,
    /// The blocks of a Markdown report. `None` for a text report, and for a Markdown one whose parse failed: the dialog then shows the source as text.
    parsed: Option<Document>,
    /// What the dialog says above the report: that it was cut, or why its Markdown couldn't be read.
    warnings: Vec<String>,
    /// Copy was pressed: its button says so.
    copied: bool,
}

impl Report {
    /// Holds a report's source, cut to the limit, and parses it when the plugin said it is Markdown. The title and the text are the plugin's own
    /// data, so they are not translated.
    pub fn new(title: String, text: &str, format: Format) -> Report {
        let (text, was_cut) = cut(text);
        let mut warnings = Vec::new();
        if was_cut {
            warnings.push(t("The report was cut: it is over the 256 KiB limit.").to_string());
        }
        let parsed = match format {
            Format::Text => None,
            Format::Markdown => match markdown::parse(text) {
                Ok(document) => Some(document),
                Err(why) => {
                    warnings.push(tf("The report's Markdown couldn't be read: {}", &[why.as_str()]));
                    None
                }
            },
        };
        Report { title, text: text.to_string(), format, parsed, warnings, copied: false }
    }

    /// The report's source, as the plugin wrote it (cut to the limit): what Copy takes.
    pub fn source(&self) -> &str {
        &self.text
    }
}

impl Discipline for Report {
    fn title(&self) -> String {
        self.title.clone()
    }

    fn width(&self) -> f32 {
        WIDTH + 40.0
    }

    fn sections(&self) -> Vec<Section> {
        let mut out = Vec::new();
        match (self.format, &self.parsed) {
            (Format::Markdown, Some(document)) => rows(&document.blocks, "", &mut out),
            _ => out.extend(self.text.lines().take(MOST_ROWS).map(|line| vec![Cell::text(line, WIDTH)])),
        }
        let more = self.text.lines().count().saturating_sub(MOST_ROWS);
        if out.len() >= MOST_ROWS && more > 0 {
            out.push(vec![Cell::text(tf("{} more lines: Copy takes all of it.", &[&more.to_string()]), WIDTH)]);
        }
        vec![Section::new("", out)]
    }

    fn edit(&self, _i: usize) -> Option<&rune::TextEdit> {
        None
    }

    fn edit_mut(&mut self, _i: usize) -> Option<&mut rune::TextEdit> {
        None
    }

    fn press(&mut self, action: &str, _arg: usize, host: &mut dyn Host) -> Outcome {
        match action {
            "copy" => {
                host.copy_text(self.text.clone());
                self.copied = true;
            }
            "close" => return Outcome::Close,
            _ => {}
        }
        Outcome::Keep
    }

    fn foot(&self) -> Vec<Foot> {
        vec![Foot::new("copy", t(if self.copied { "Copied" } else { "Copy" }), false), Foot::new("close", t("Close"), true)]
    }

    fn notes(&self) -> Vec<String> {
        self.warnings.clone()
    }
}

#[cfg(test)]
mod tests;
