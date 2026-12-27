//! A plugin function's report: the text it wrote, under the label of the button that ran it, in a dialog of its own, with Save to
//! write the source to a file and Copy to take all of it to the clipboard. A report is plain text (every plugin's, before Markdown)
//! or the Markdown subset `markdown.rs` parses, parsed once when the report opens and laid out here as rows: a heading strong, a
//! paragraph, a list item a row, a table's cells side by side, code and quotes as lines. egui's `plugins.rs` is the model (its
//! drawing keeps inline marks; here a mark is dropped and a link that may be opened is written with its address).

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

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

/// How wide `text` is in points at the report's body font, counted generously so a cell or line
/// never wraps inside a width meant to fit it.
fn text_width(text: &str) -> f32 {
    text.chars().map(|c| if c.is_ascii() { 8.0 } else { 15.0 }).sum()
}

/// The width of a wrapped row: the report's width, or wider when one unbreakable word needs it.
fn wrapped_width(text: &str) -> f32 {
    let longest = text.split_whitespace().map(text_width).fold(0.0, f32::max);
    (longest + 16.0).max(WIDTH)
}

/// The width of a source line that must stay on one line, such as a code or text report line.
fn line_width(text: &str) -> f32 {
    (text_width(text) + 16.0).max(WIDTH)
}

/// A Markdown table's rows: columns share the report width when they fit in it and take their
/// natural widths when the table is wider.
fn table_rows(table: &crate::markdown::Table, out: &mut Vec<Vec<Cell>>) {
    let columns = table.header.len().max(1);
    let mut natural = vec![0.0_f32; columns];
    for row in std::iter::once(&table.header).chain(table.rows.iter()) {
        for (i, cell) in row.iter().enumerate() {
            if let Some(width) = natural.get_mut(i) {
                *width = width.max(text_width(&plain(cell)) + 16.0);
            }
        }
    }
    let total: f32 = natural.iter().sum();
    let widths: Vec<f32> = if total <= WIDTH {
        vec![(WIDTH / columns as f32).max(60.0); columns]
    } else {
        natural.into_iter().map(|width| width.max(60.0)).collect()
    };
    let width_at = |i: usize| widths.get(i).copied().or_else(|| widths.last().copied()).unwrap_or(WIDTH);
    out.push(table.header.iter().enumerate().map(|(i, c)| Cell::head(plain(c), width_at(i))).collect());
    out.extend(table.rows.iter().map(|r| r.iter().enumerate().map(|(i, c)| Cell::text(plain(c), width_at(i))).collect()));
}

/// The rows of `blocks`, each prefixed by `lead` (the quotes it is in).
fn rows(blocks: &[Block], lead: &str, out: &mut Vec<Vec<Cell>>) {
    for block in blocks {
        if out.len() >= MOST_ROWS {
            return;
        }
        match block {
            Block::Heading { spans, .. } => {
                let line = format!("{lead}{}", plain(spans));
                let width = wrapped_width(&line);
                out.push(vec![Cell::head(line, width)]);
            }
            Block::Paragraph(spans) => {
                let line = format!("{lead}{}", plain(spans));
                let width = wrapped_width(&line);
                out.push(vec![Cell::text(line, width)]);
            }
            Block::List(list) => {
                for item in &list.items {
                    let marker = if item.ordered { format!("{}.", item.number) } else { "\u{2022}".to_string() };
                    let indent = " ".repeat(item.indent.min(16));
                    let line = format!("{lead}{indent}{marker} {}", plain(&item.spans));
                    let width = wrapped_width(&line);
                    out.push(vec![Cell::text(line, width)]);
                }
            }
            Block::Code(code) => out.extend(code.lines().map(|l| {
                let line = format!("{lead}    {l}");
                let width = line_width(&line);
                vec![Cell::text(line, width)]
            })),
            Block::Quote(inner) => rows(inner, &format!("{lead}> "), out),
            Block::Rule => out.push(vec![Cell::text("-".repeat(48), WIDTH)]),
            Block::Table(table) => table_rows(table, out),
        }
    }
}

/// A report open in a dialog.
pub struct Report {
    title: String,
    text: String,
    format: Format,
    /// Which report this is: its scroll position is its own, so a new one opens at the left edge.
    serial: u64,
    /// The blocks of a Markdown report. `None` for a text report, and for a Markdown one whose parse failed: the dialog then shows the source as text.
    parsed: Option<Document>,
    /// What the dialog says above the report: that it was cut, or why its Markdown couldn't be read.
    warnings: Vec<String>,
    /// Copy was pressed: its button says so.
    copied: bool,
    /// Whether any row is wider than the dialog, so the body scrolls sideways too.
    wide: bool,
    /// Why the last Save of this report failed.
    error: Option<String>,
}

impl Report {
    /// Holds a report's source, cut to the limit, and parses it when the plugin said it is Markdown. The title and the text are the plugin's own
    /// data, so they are not translated.
    pub fn new(title: String, text: &str, format: Format) -> Report {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let serial = NEXT.fetch_add(1, Ordering::Relaxed);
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
        let mut report =
            Report { title, text: text.to_string(), format, serial, parsed, warnings, copied: false, wide: false, error: None };
        report.wide = report
            .sections()
            .into_iter()
            .flat_map(|section| section.rows)
            .any(|row| row.iter().map(|cell| if let Cell::Text { width, .. } = cell { *width } else { 0.0 }).sum::<f32>() > WIDTH);
        report
    }

    /// The report's source, as the plugin wrote it (cut to the limit): what Save and Copy take.
    pub fn source(&self) -> &str {
        &self.text
    }

    /// The extension the report's format is saved under.
    fn extension(&self) -> &'static str {
        match self.format {
            Format::Markdown => "md",
            Format::Text => "txt",
        }
    }
}

impl Discipline for Report {
    fn title(&self) -> String {
        self.title.clone()
    }

    fn width(&self) -> f32 {
        WIDTH + 40.0
    }

    fn dialog_key(&self) -> String {
        format!("discipline-report-{}", self.serial)
    }

    fn scrolls_both(&self) -> bool {
        self.wide
    }

    fn sections(&self) -> Vec<Section> {
        let mut out = Vec::new();
        match (self.format, &self.parsed) {
            (Format::Markdown, Some(document)) => rows(&document.blocks, "", &mut out),
            _ => out.extend(self.text.lines().take(MOST_ROWS).map(|line| {
                let width = line_width(line);
                vec![Cell::text(line, width)]
            })),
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
            "save" => self.error = None,
            "copy" => {
                host.copy_text(self.text.clone());
                self.copied = true;
            }
            "close" => return Outcome::Close,
            _ => {}
        }
        Outcome::Keep
    }

    fn saved(&mut self, action: &str, path: PathBuf, host: &mut dyn Host) -> Outcome {
        if action != "save" {
            return Outcome::Keep;
        }
        let path = bimcraft_core::files::named(path, &[self.extension()]);
        match std::fs::write(&path, self.text.as_bytes()) {
            Ok(()) => {
                host.say(tf("Written to {}", &[&path.display().to_string()]));
                self.error = None;
            }
            Err(why) => self.error = Some(tf("Couldn't save the report: {}", &[&why.to_string()])),
        }
        Outcome::Keep
    }

    fn foot(&self) -> Vec<Foot> {
        let filters: &'static [(&'static str, &'static [&'static str])] = match self.format {
            Format::Markdown => &[("Markdown", &["md"])],
            Format::Text => &[("Text", &["txt"])],
        };
        let name = bimcraft_core::files::report_name(&self.title, self.extension());
        vec![
            Foot { file: Some(name), filters, ..Foot::new("save", t("Save"), false) },
            Foot::new("copy", t(if self.copied { "Copied" } else { "Copy" }), false),
            Foot::new("close", t("Close"), true),
        ]
    }

    fn notes(&self) -> Vec<String> {
        self.warnings.clone()
    }

    fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }
}

#[cfg(test)]
mod tests;
