//! The revision table of a title block: a symbol ([`RevisionTable`]) that letters the revisions of the sheet the title block
//! is on, a row each, between ruled lines. It stands on a corner that never moves and grows up or down from it as the sheet
//! gets more, so nothing under it (or over it) has to make room; a description too long for its column takes more lines and
//! its row grows. It may be of a set height, showing the latest that fit, and turned a quarter to read up the sheet. In the
//! Family Editor, where there is no sheet, it draws sample rows.
//!
//! The rows come with the family's values ([`ROWS`]), as every other thing a title block says of its sheet does.

use std::collections::BTreeMap;

use bimcraft_i18n::msg;
use serde::{Deserialize, Serialize};

use super::annotation::PaperMark;
use super::{Align, Expr, Family, VAlign, Val};
use crate::geom::P2;
use crate::model::{MAX_TEXT, Model};

/// The key the sheet's revisions come under among a title block's values, no name a parameter may take.
const ROWS: &str = "\u{1}revisions";
/// The most rows a table is made to show.
pub const MAX_ROWS: u32 = 100;
/// The most columns: each thing a revision says, once.
pub const MAX_COLUMNS: usize = 6;
/// The tallest it is set to be, mm: past any sheet.
const MAX_TALL: f64 = 100_000.0;
/// How far a cell's words stay from its lines, as a share of their height.
const PAD: f64 = 0.4;
/// A line of words' pitch in the built-in lettering, as a share of its height.
const PITCH: f64 = 1.5;

const NO_SIZE: &str = "its revision table needs a row height, a text height and column widths above zero";

/// What a column says of each revision.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Say {
    #[default]
    Number,
    Date,
    Description,
    Sequence,
    IssuedTo,
    IssuedBy,
}

impl Say {
    /// Each, with the English of its heading.
    pub const ALL: [(Say, &'static str); MAX_COLUMNS] = [
        (Say::Number, msg!("No.")),
        (Say::Date, msg!("Date")),
        (Say::Description, msg!("Description")),
        (Say::Sequence, msg!("Sequence")),
        (Say::IssuedTo, bimcraft_i18n::ui_msg!("Issued To")),
        (Say::IssuedBy, bimcraft_i18n::ui_msg!("Issued By")),
    ];

    /// Its heading, in English.
    pub fn heading(self) -> &'static str {
        Say::ALL.iter().find(|(s, _)| *s == self).map_or("", |(_, h)| *h)
    }
}

/// One column.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Column {
    #[serde(default)]
    pub say: Say,
    /// Its width, a number or a formula.
    pub width: Expr,
    /// Its heading; none, what it says, in English.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub heading: Option<String>,
    #[serde(default, skip_serializing_if = "Align::is_left")]
    pub align: Align,
    /// Kept, and not drawn: it takes no room.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hidden: bool,
}

/// A title block's revision table: its lines are drawn in its symbol's line style.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RevisionTable {
    /// The corner it stands on, which never moves: its bottom left when it grows up, else its top left.
    pub at: [Expr; 2],
    pub columns: Vec<Column>,
    /// A row's height; one whose words take more lines is taller.
    pub row: Expr,
    /// How high its words are, without a text type.
    pub height: Expr,
    /// The family's text type its words are in; none, the built-in lettering.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_type: Option<String>,
    /// Whether it grows up, the latest revision on top and the headings at the bottom; else down, the latest at the bottom.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub up: bool,
    /// Whether it has a row of headings.
    #[serde(default = "yes", skip_serializing_if = "is_yes")]
    pub headings: bool,
    /// How many revisions it shows: the latest, on a sheet with more.
    #[serde(default = "ten")]
    pub rows: u32,
    /// Whether it is always ruled for that many, its rows blank until there are revisions for them.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub blank: bool,
    /// Whether the latest revision is by the headings and the first farthest from them; else the other way round.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub descending: bool,
    /// How tall it is made (Revit's User Defined height): it shows the latest revisions that fit, however many `rows` says.
    /// None, it is as tall as its rows (Variable).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tall: Option<Expr>,
    /// How far it is turned about its corner, degrees counter-clockwise: 0, 90, 180 or -90.
    #[serde(default, skip_serializing_if = "is_level")]
    pub rotation: i32,
}

fn is_level(turn: &i32) -> bool {
    *turn == 0
}

/// What a table draws, laid out from its corner: how tall each line of it is, and its cells.
struct Laid {
    widths: Vec<f64>,
    height: f64,
    pitch: f64,
    pad: f64,
    lines: Vec<(f64, Vec<String>)>,
    /// How many revisions it shows.
    shown: usize,
}

fn yes() -> bool {
    true
}
fn is_yes(b: &bool) -> bool {
    *b
}
fn ten() -> u32 {
    10
}

impl RevisionTable {
    /// Its numbers and formulas.
    pub fn exprs(&self) -> impl Iterator<Item = &Expr> {
        self.at.iter().chain([&self.row, &self.height]).chain(&self.tall).chain(self.columns.iter().map(|c| &c.width))
    }

    pub fn exprs_mut(&mut self) -> impl Iterator<Item = &mut Expr> {
        self.at
            .iter_mut()
            .chain([&mut self.row, &mut self.height])
            .chain(&mut self.tall)
            .chain(self.columns.iter_mut().map(|c| &mut c.width))
    }

    /// How big it is: its rows, its words and its columns.
    pub(super) fn sizes_mut(&mut self) -> impl Iterator<Item = &mut Expr> {
        [&mut self.row, &mut self.height].into_iter().chain(&mut self.tall).chain(self.columns.iter_mut().map(|c| &mut c.width))
    }

    /// Why it isn't sound, if it isn't, in `family`.
    pub(super) fn check(&self, family: &Family) -> Result<(), String> {
        if !family.is_title_block() {
            return Err("a revision table is a title block's: no other family is on a sheet of its own".into());
        }
        if self.columns.is_empty() || self.columns.len() > MAX_COLUMNS {
            return Err(format!("its revision table has {} columns; it takes 1 to {MAX_COLUMNS}", self.columns.len()));
        }
        for (i, c) in self.columns.iter().enumerate() {
            if self.columns[..i].iter().any(|o| o.say == c.say) {
                return Err(format!("its revision table says `{}` in two columns", c.say.heading()));
            }
            if c.heading.as_ref().is_some_and(|h| h.chars().count() > MAX_TEXT || h.chars().any(char::is_control)) {
                return Err(format!("its revision table's heading is up to {MAX_TEXT} characters on one line"));
            }
        }
        if self.columns.iter().all(|c| c.hidden) {
            return Err("every column of its revision table is hidden: show one".into());
        }
        if !matches!(self.rotation, 0 | 90 | 180 | -90) {
            return Err(format!("its revision table is turned 0, 90, 180 or -90 degrees, not {}", self.rotation));
        }
        if matches!(&self.tall, Some(Expr::Number(x)) if *x > MAX_TALL) {
            return Err(format!("its revision table is up to {MAX_TALL} mm tall"));
        }
        if self.rows == 0 || self.rows > MAX_ROWS {
            return Err(format!("its revision table shows {} rows; it takes 1 to {MAX_ROWS}", self.rows));
        }
        // A formula's is seen when a title block of it is drawn; one given outright, here.
        let sizes = [&self.row, &self.height].into_iter().chain(&self.tall).chain(self.columns.iter().map(|c| &c.width));
        if sizes.into_iter().any(|e| matches!(e, Expr::Number(x) if *x <= 0.0)) {
            return Err(NO_SIZE.into());
        }
        match &self.text_type {
            Some(t) if !family.text_types.contains_key(t) => {
                let there: Vec<&str> = family.text_types.keys().map(String::as_str).collect();
                Err(format!("its revision table's text type `{t}` isn't one of the family's ({})", there.join(", ")))
            }
            _ => Ok(()),
        }
    }

    /// Turned `by` degrees more, to the nearest quarter: its words read along the sheet or up it.
    pub(super) fn turn(&mut self, by: f64) {
        let quarters = ((f64::from(self.rotation) + by) / 90.0).round().rem_euclid(4.0);
        self.rotation = [0, 90, 180, -90].get(quarters as usize).copied().unwrap_or_default();
    }

    /// The columns it draws.
    fn drawn(&self) -> impl Iterator<Item = &Column> {
        self.columns.iter().filter(|c| !c.hidden)
    }

    /// Its rows laid out, its numbers worked out by `n`.
    fn laid<'a>(
        &'a self,
        family: &Family,
        values: &BTreeMap<String, Val>,
        n: &mut dyn FnMut(&'a Expr) -> Result<f64, String>,
    ) -> Result<Laid, String> {
        let (row, height) = (n(&self.row)?, n(&self.height)?);
        let mut widths = Vec::with_capacity(self.columns.len());
        for c in self.drawn() {
            widths.push(n(&c.width)?);
        }
        let tall = self.tall.as_ref().map(&mut *n).transpose()?;
        if row <= 0.0 || height <= 0.0 || widths.iter().any(|w| *w <= 0.0) || tall.is_some_and(|t| t <= 0.0) {
            return Err(NO_SIZE.into());
        }
        let face = self.text_type.as_ref().and_then(|t| family.text_types.get(t));
        let (height, pitch) = match face {
            Some(t) => (t.size, crate::text::layout(t, "A\nA", &[]).height / 2.0),
            None => (height, height * PITCH),
        };
        let pad = height * PAD;
        let line = |cells: Vec<String>| {
            let cells: Vec<String> = cells.iter().zip(&widths).map(|(t, w)| wrapped(face, height, t, w - 2.0 * pad)).collect();
            let most = cells.iter().map(|t| t.lines().count()).max().unwrap_or(0);
            // One line fits the row it was given; more make room for themselves.
            (if most > 1 { row.max(most as f64 * pitch + 2.0 * pad) } else { row }, cells)
        };
        let mut lines = Vec::new();
        if self.headings {
            lines.push(line(self.drawn().map(|c| c.heading.clone().unwrap_or_else(|| c.say.heading().to_string())).collect()));
        }
        // The latest that fit, one at the least; the first of them is the farthest back.
        let mut room = tall.map(|t| t - lines.iter().map(|(h, _)| h).sum::<f64>() + 1e-6);
        let most = if tall.is_some() { MAX_ROWS } else { self.rows } as usize;
        let mut latest: Vec<(f64, Vec<String>)> = Vec::new();
        for r in rows(values).iter().rev().take(most) {
            let l = line(self.drawn().map(|c| r.said(c.say).to_string()).collect());
            if room.is_some_and(|left| l.0 > left) && !latest.is_empty() {
                break;
            }
            room = room.map(|left| left - l.0);
            latest.push(l);
        }
        let shown = latest.len();
        if !self.descending {
            latest.reverse();
        }
        lines.extend(latest);
        if self.blank {
            let more = room.map_or(most - shown, |left| ((left / row).max(0.0) as usize).min(most - shown));
            lines.extend((0..more).map(|_| line(vec![String::new(); widths.len()])));
        }
        Ok(Laid { widths, height, pitch, pad, lines, shown })
    }

    /// What it draws, its numbers worked out by `n`: its lines in line style `style`, and its words, turned about its corner.
    pub(super) fn marks<'a>(
        &'a self,
        family: &Family,
        values: &BTreeMap<String, Val>,
        style: Option<&String>,
        n: &mut dyn FnMut(&'a Expr) -> Result<f64, String>,
    ) -> Result<Vec<PaperMark>, String> {
        let at = P2(n(&self.at[0])?, n(&self.at[1])?);
        let Laid { widths, height, pitch, pad, lines, .. } = self.laid(family, values, n)?;
        if lines.is_empty() {
            return Ok(Vec::new());
        }
        let way = if self.up { 1.0 } else { -1.0 };
        let right = at.0 + widths.iter().sum::<f64>();
        let rule = |a: P2, b: P2| PaperMark::Line { pts: vec![a, b], style: style.cloned() };
        let mut out = vec![rule(at, P2(right, at.1))];
        let mut y = at.1;
        // The rows from the corner it stands on, away from it.
        for (tall, cells) in &lines {
            let middle = y + way * tall / 2.0;
            let mut x = at.0;
            for ((text, width), c) in cells.iter().zip(&widths).zip(self.drawn()) {
                let px = match c.align {
                    Align::Left => x + pad,
                    Align::Center => x + width / 2.0,
                    Align::Right => x + width - pad,
                };
                let count = text.lines().count();
                if self.text_type.as_ref().is_some_and(|t| family.text_types.contains_key(t)) {
                    if count > 0 {
                        out.push(self.words(P2(px, middle), height, text, c.align));
                    }
                } else {
                    // The built-in lettering has one line to a label.
                    for (k, line) in text.lines().enumerate().filter(|(_, l)| !l.is_empty()) {
                        let down = (k as f64 - (count as f64 - 1.0) / 2.0) * pitch;
                        out.push(self.words(P2(px, middle - down), height, line, c.align));
                    }
                }
                x += width;
            }
            y += way * tall;
            out.push(rule(P2(at.0, y), P2(right, y)));
        }
        let mut x = at.0;
        for width in std::iter::once(&0.0).chain(&widths) {
            x += width;
            out.push(rule(P2(x, at.1), P2(x, y)));
        }
        if self.rotation != 0 {
            let turn = crate::array::Rigid { about: at, turn: f64::from(self.rotation), ..crate::array::Rigid::NONE };
            out = out.iter().map(|m| m.moved(&turn)).collect();
        }
        Ok(out)
    }

    /// Where the grip that drags its set height stands, the middle of its far edge, and the way it grows; none where it is as
    /// tall as its rows.
    pub fn grip(&self, values: &BTreeMap<String, Val>) -> Option<(P2, P2)> {
        let n = |e: &Expr| super::worth(e, values).ok();
        let (at, tall) = (P2(n(&self.at[0])?, n(&self.at[1])?), n(self.tall.as_ref()?)?);
        let wide = self.drawn().map(|c| n(&c.width)).sum::<Option<f64>>()?;
        let way = if self.up { 1.0 } else { -1.0 };
        let turned = |q: P2| crate::array::turned(q, P2(0.0, 0.0), f64::from(self.rotation));
        Some((at + turned(P2(wide / 2.0, way * tall)), turned(P2(0.0, way))))
    }

    fn words(&self, at: P2, height: f64, text: &str, align: Align) -> PaperMark {
        PaperMark::Label {
            at,
            height,
            text: text.to_string(),
            align,
            text_type: self.text_type.clone(),
            valign: VAlign::Middle,
            wrap: None,
            box_height: None,
            angle: 0.0,
        }
    }
}

/// `text` broken between words into lines no wider than `width`, a word wider than that broken where it must be.
fn wrapped(face: Option<&crate::text::TextType>, height: f64, text: &str, width: f64) -> String {
    let wide = |t: &str| match face {
        Some(f) => crate::text::layout(f, t, &[]).width,
        None => f64::from(crate::font::width(t, height as f32)),
    };
    let mut out: Vec<String> = Vec::new();
    for word in text.split_whitespace() {
        match out.last_mut() {
            Some(line) if wide(&format!("{line} {word}")) <= width => {
                line.push(' ');
                line.push_str(word);
            }
            _ => {
                let mut rest = word;
                while let Some(at) = cut(rest, |t| wide(t) <= width) {
                    let (line, more) = rest.split_at(at);
                    out.push(line.to_string());
                    rest = more;
                }
                out.push(rest.to_string());
            }
        }
    }
    out.join("\n")
}

/// Where `word` is cut for as much of it as `fits` a line, a letter at the least; none where all of it does.
fn cut(word: &str, fits: impl Fn(&str) -> bool) -> Option<usize> {
    if fits(word) {
        return None;
    }
    let ends: Vec<usize> = word.char_indices().map(|(i, _)| i).skip(1).collect();
    let upto = |n: usize| ends.get(n).is_some_and(|e| word.get(..*e).is_some_and(&fits));
    // Doubled, then halved: a long word measures no more than a few times what its line takes.
    let mut far = 1;
    while upto(far) {
        far *= 2;
    }
    let (mut low, mut high) = (far / 2, far);
    while low + 1 < high {
        let mid = low.midpoint(high);
        if upto(mid) { low = mid } else { high = mid }
    }
    let n = if upto(low) { low } else { 0 };
    ends.get(n).copied()
}

/// What a row says of its revision.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Row {
    sequence: String,
    number: String,
    date: String,
    description: String,
    issued_to: String,
    issued_by: String,
}

impl Row {
    fn said(&self, say: Say) -> &str {
        match say {
            Say::Number => &self.number,
            Say::Date => &self.date,
            Say::Description => &self.description,
            Say::Sequence => &self.sequence,
            Say::IssuedTo => &self.issued_to,
            Say::IssuedBy => &self.issued_by,
        }
    }
}

/// The rows `values` bring, or the samples where they bring none: in the Family Editor.
fn rows(values: &BTreeMap<String, Val>) -> Vec<Row> {
    match values.get(ROWS) {
        Some(Val::Text(t)) => serde_json::from_str(t).unwrap_or_default(),
        _ => (1..=2)
            .map(|n| Row {
                sequence: n.to_string(),
                number: n.to_string(),
                date: Say::Date.heading().to_string(),
                description: Say::Description.heading().to_string(),
                issued_to: Say::IssuedTo.heading().to_string(),
                issued_by: Say::IssuedBy.heading().to_string(),
            })
            .collect(),
    }
}

/// Puts the revisions of sheet `sheet` among the `values` its title block `f` is drawn with, where it has a table of them.
pub(super) fn tell(m: &Model, sheet: crate::ids::Guid, f: &Family, values: &mut BTreeMap<String, Val>) {
    if !f.symbols.iter().any(|s| s.revisions.is_some()) {
        return;
    }
    let numbers = m.revision_numbers_on(sheet);
    let row = |i: usize| {
        let r = m.revisions.get(i)?;
        Some(Row {
            sequence: (i + 1).to_string(),
            number: numbers.get(i).cloned().unwrap_or_default(),
            date: r.date.clone(),
            description: r.description.clone(),
            issued_to: r.issued_to.clone(),
            issued_by: r.issued_by.clone(),
        })
    };
    let rows: Vec<Row> = m.revisions_on(sheet).into_iter().filter_map(row).collect();
    values.insert(ROWS.to_string(), Val::Text(serde_json::to_string(&rows).unwrap_or_default()));
}

/// What to say of sheet `sheet` whose title block's table has fewer rows than the sheet has revisions, and so leaves out the
/// first of them.
pub(crate) fn left_out(m: &Model, sheet: crate::ids::Guid) -> Option<String> {
    let (_, a) = m.title_block_on(sheet)?;
    let f = m.families.get(&a.family)?;
    let on = m.revisions_on(sheet).len();
    // Most sheets have few: only where there are more than a table's rows, or its height is set, is it laid out.
    let tables = || f.symbols.iter().filter_map(|s| s.revisions.as_ref());
    if !tables().any(|t| t.tall.is_some() || on > t.rows as usize) {
        return None;
    }
    let values = super::title_block::values_on(m, a, f).ok()?;
    let shown = |t: &RevisionTable| t.laid(f, &values, &mut |e| super::worth(e, &values)).ok().map(|l| (l.shown, t.tall.is_some()));
    let (rows, set) = tables().filter_map(shown).min()?;
    let number = &m.sheet(sheet)?.number;
    let how = if set { "make the table taller" } else { "give the table more rows" };
    (on > rows)
        .then(|| format!("sheet {number}'s title block shows the latest {rows} of its {on} revisions: {how} in family `{}`", a.family))
}
