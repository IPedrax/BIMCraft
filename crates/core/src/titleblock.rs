//! Title blocks of the project's own, as Revit's title block families with their labels: lines, solid fills and lettering in
//! paper millimetres, drawn in a sheet's bottom right corner inside its border in place of the built-in title box. Lettering
//! may hold fields, `{KEY}`, which a sheet fills in when it's drawn: a field of the project's (`scope: project`, one value for
//! every sheet, `Model::title_values`), a field of each sheet's (`scope: sheet`, `Sheet::fields`), or one of the automatic
//! ones ([`AUTO`]: the project's name, the sheet's name, number and scale, the date, the sheet's place among the sheets, its
//! revision). A title block is made by commands, or read from a DXF drawing of one ([`from_dxf`]). This module knows the
//! title block and how it fills in; `sheet.rs` draws it.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::dxf::{self, Dxf, Horizontal, Shape, Vertical};
use crate::geom::P2;
use crate::language::Language;
use crate::model::{Element, Key, Model};
use crate::pen::{MAX_PEN, Pen};
use crate::render::{Drawing, Rgb};

/// The widest and tallest a title block may be, mm: an A0's long side.
pub const MAX_SIZE: f64 = 1189.0;
/// The most lines, fills and texts one title block may hold, together.
pub const MAX_ITEMS: usize = 20_000;
/// The most points one line or fill of it may have.
pub const MAX_POINTS: usize = 10_000;
/// The most fields one title block may define.
pub const MAX_FIELDS: usize = 200;
/// The longest a field's key may be.
pub const MAX_KEY: usize = 40;
/// The most papers one title block may list.
pub const MAX_SIZES: usize = 32;
/// The most logos one title block may hold, and the longest side of one, mm (at a sheet's density, one is at most 1,250 px).
pub const MAX_LOGOS: usize = 8;
pub const MAX_LOGO_SIDE: f64 = 250.0;
/// The longest a text or a field's value may be.
pub const MAX_TEXT: usize = 1024;
/// The smallest and largest lettering, mm on paper.
pub const MIN_LETTERING: f64 = 0.5;
pub const MAX_LETTERING: f64 = 100.0;

/// What a sheet's `title_block` says to be drawn with no title block at all: no border, title box or folding marks, for one
/// drawn on the sheet itself. No title block of the project's may take the name.
pub const NONE: &str = "none";

/// Whether `name` is [`NONE`], in any case and with spaces round it, as `sheet` and `modify` take it.
pub fn means_none(name: &str) -> bool {
    name.trim().eq_ignore_ascii_case(NONE)
}

/// The fields every title block has without defining them, each with what it gives, as `title_block` lists them.
pub const AUTO: &[(&str, &str)] = &[
    ("PROJECT", "the project's name"),
    ("SHEET_NAME", "the sheet's name"),
    ("SHEET_NUMBER", "the sheet's number"),
    ("SCALE", "the scale of the views on it (1 : 100), or AS INDICATED when they differ"),
    ("PAPER", "the sheet's paper size (A3, ANSI D)"),
    ("DATE", "today's date, as the project's language writes dates"),
    ("SHEET_INDEX", "the sheet's place among the project's sheets, by number, from 1 (two digits)"),
    ("SHEET_COUNT", "how many sheets the project has (two digits)"),
    ("REVISION", "the latest revision of the revision clouds on the sheet and on the views placed on it"),
    // The project's information (`project_info`, `crate::project_info::TITLE_KEYS`).
    ("CLIENT", "the project information's client"),
    ("PROJECT_NUMBER", "the project information's number"),
    ("PROJECT_ADDRESS", "the project information's address"),
    ("PROJECT_STATUS", "the project information's status"),
    ("ISSUE_DATE", "the project information's issue date"),
    ("AUTHOR", "the project information's author"),
    ("ORGANIZATION", "the project information's organization name"),
    ("ORGANIZATION_DESCRIPTION", "the project information's organization description"),
    ("BUILDING", "the project information's building name"),
];

/// Whose a field is: the project's, one value for every sheet, or each sheet's own.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Scope {
    #[default]
    Sheet,
    Project,
}

/// Which way a text runs from its point.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Align {
    #[default]
    Left,
    Center,
    Right,
}

/// A field the user fills in: its key, as the lettering names it (`{CLIENT}`), its label, as the desktop shows it, whose it
/// is, and what it says until it's given a value.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Field {
    pub key: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub label: String,
    #[serde(default)]
    pub scope: Scope,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub default: String,
}

impl Field {
    /// Its label, else its key.
    pub fn shown(&self) -> &str {
        if self.label.trim().is_empty() { &self.key } else { &self.label }
    }
}

/// A line of it: points in mm from the title block's bottom left corner, closed or not, in a pen.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Stroke {
    pub points: Vec<P2>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub closed: bool,
    #[serde(default = "fine")]
    pub pen: Pen,
    /// Its colour, `[r, g, b]`; none, the drawing's ink.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<[u8; 3]>,
}

fn fine() -> Pen {
    Pen::FINE
}

/// A filled area of it: rings in mm from its bottom left corner, filled through (a logo's).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Fill {
    pub rings: Vec<Vec<P2>>,
    /// Its colour, `[r, g, b]`; none, the drawing's ink.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<[u8; 3]>,
}

/// A logo: a picture of the project's (`Model::images`, a PNG or a JPEG kept once however many title blocks use it) placed in
/// a title block, its bottom left corner at `at` and `width` by `height` mm, from the title block's bottom left corner.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Logo {
    pub image: String,
    pub at: P2,
    pub width: f64,
    pub height: f64,
}

/// A line of lettering: where it starts (or is centred, or ends), mm from its bottom left corner, on its baseline; its
/// capitals' height, mm; its angle, degrees counter-clockwise; and its text, which may name fields as `{KEY}`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Text {
    pub at: P2,
    pub text: String,
    #[serde(default = "lettering")]
    pub size: f64,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub angle: f64,
    #[serde(default)]
    pub align: Align,
    /// Its colour, `[r, g, b]`; none, the drawing's ink.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<[u8; 3]>,
    /// How much wider than its font draws it.
    #[serde(default = "one", skip_serializing_if = "is_one")]
    pub width_factor: f64,
    /// A box, width by height in mm, its words wrap inside and its size shrinks until they fit; none, one line as it is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wrap: Option<[f64; 2]>,
}

fn one() -> f64 {
    1.0
}

fn is_one(x: &f64) -> bool {
    *x == 1.0
}

fn arial() -> String {
    crate::text::ARIAL.into()
}

fn lettering() -> f64 {
    2.5
}

fn is_zero(x: &f64) -> bool {
    *x == 0.0
}

/// A title block: its box, `width` by `height` mm, which stands in the sheet's bottom right corner inside its border, and
/// what it draws there; and the fields its lettering fills in.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TitleBlock {
    pub width: f64,
    pub height: f64,
    /// The font its lettering is in, as a text type names one: a font the system has (one it hasn't is stood in for).
    #[serde(default = "arial")]
    pub font: String,
    /// Opposite corners in millimetres from the bottom left of the paper, for automatic placement.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub drawing_area: Option<[P2; 2]>,
    /// The family's linework supplies the outer frame. Standard fold marks remain independent.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub template_border: bool,
    /// The papers it is for (`A3`, `ANSI D`): a sheet that names no title block is drawn with the first of the project's, by
    /// name, that lists its paper ([`Model::title_block_of`]).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sizes: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub lines: Vec<Stroke>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fills: Vec<Fill>,
    /// Pictures placed in it, under its lines and lettering.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub logos: Vec<Logo>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub texts: Vec<Text>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fields: Vec<Field>,
}

impl Default for TitleBlock {
    /// The starter: the built-in title box's size (NBR 16752's 178 mm wide), its outline and a rule, and the sheet's name,
    /// number and scale, and the project's.
    fn default() -> TitleBlock {
        let (w, h) = (178.0, 40.0);
        TitleBlock {
            width: w,
            height: h,
            font: arial(),
            drawing_area: None,
            template_border: false,
            sizes: Vec::new(),
            lines: vec![
                Stroke { points: vec![P2(0.0, 0.0), P2(w, 0.0), P2(w, h), P2(0.0, h)], closed: true, pen: Pen::BORDER, color: None },
                Stroke { points: vec![P2(0.0, 26.0), P2(w, 26.0)], closed: false, pen: Pen::PROJECTION, color: None },
                Stroke { points: vec![P2(w - 50.0, 0.0), P2(w - 50.0, 26.0)], closed: false, pen: Pen::PROJECTION, color: None },
            ],
            fills: Vec::new(),
            logos: Vec::new(),
            texts: vec![
                Text {
                    at: P2(4.0, 30.5),
                    text: "{PROJECT}".into(),
                    size: 5.0,
                    angle: 0.0,
                    align: Align::Left,
                    color: None,
                    width_factor: 1.0,
                    wrap: None,
                },
                Text {
                    at: P2(4.0, 15.25),
                    text: "{SHEET_NAME}".into(),
                    size: 3.5,
                    angle: 0.0,
                    align: Align::Left,
                    color: None,
                    width_factor: 1.0,
                    wrap: None,
                },
                Text {
                    at: P2(4.0, 6.0),
                    text: "{SCALE}".into(),
                    size: 2.0,
                    angle: 0.0,
                    align: Align::Left,
                    color: None,
                    width_factor: 1.0,
                    wrap: None,
                },
                Text {
                    at: P2(w - 25.0, 9.5),
                    text: "{SHEET_NUMBER}".into(),
                    size: 7.0,
                    angle: 0.0,
                    align: Align::Center,
                    color: None,
                    width_factor: 1.0,
                    wrap: None,
                },
            ],
            fields: Vec::new(),
        }
    }
}

/// Whether `key` may name a field: letters, digits and `_`, starting with a letter, up to [`MAX_KEY`].
pub fn valid_key(key: &str) -> bool {
    !key.is_empty()
        && key.len() <= MAX_KEY
        && key.starts_with(|c: char| c.is_ascii_alphabetic())
        && key.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// Whether `key` is one of the automatic fields.
pub fn is_auto(key: &str) -> bool {
    AUTO.iter().any(|(k, _)| k.eq_ignore_ascii_case(key))
}

/// The keys `text` names, `{KEY}`, in the order it names them, uppercase.
pub fn keys_in(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(open) = rest.find('{') {
        let after = &rest[open + 1..];
        match after.find('}') {
            Some(close) if valid_key(&after[..close]) => {
                out.push(after[..close].to_ascii_uppercase());
                rest = &after[close + 1..];
            }
            _ => rest = after,
        }
    }
    out
}

/// `text` with each `{KEY}` that `values` has (by its uppercase key) put in its place; a key it hasn't stays as written.
pub fn fill(text: &str, values: &BTreeMap<String, String>) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(open) = rest.find('{') {
        out.push_str(&rest[..open]);
        let after = &rest[open + 1..];
        match after.find('}') {
            Some(close) if valid_key(&after[..close]) => {
                let key = &after[..close];
                match values.get(&key.to_ascii_uppercase()) {
                    Some(v) => out.push_str(v),
                    None => {
                        out.push('{');
                        out.push_str(key);
                        out.push('}');
                    }
                }
                rest = &after[close + 1..];
            }
            _ => {
                out.push('{');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

impl Model {
    /// The title block sheet `sh` is drawn with, and its name: the one it names, or, when it names none, the first of the
    /// project's (by name) that lists its paper. None for the built-in title box, and for a sheet with no title block at all.
    pub fn title_block_of(&self, sh: &crate::model::Sheet) -> Option<(&str, &TitleBlock)> {
        if sh.has_no_title_block() {
            return None;
        }
        if !sh.title_block.is_empty() {
            return self.title_blocks.get_key_value(&sh.title_block).map(|(n, t)| (n.as_str(), t));
        }
        let paper = crate::model::paper_name(&sh.size);
        if let Some(found) = self.title_blocks.iter().find(|(_, t)| t.sizes.iter().any(|s| crate::model::paper_name(s) == paper)) {
            return Some((found.0.as_str(), found.1));
        }
        // A standard that owns a title block draws it when the project names no other for the paper.
        self.standard_title_block().filter(|(_, t)| t.sizes.is_empty() || t.sizes.iter().any(|s| crate::model::paper_name(s) == paper))
    }

    /// The title block of the technical standard the project follows, when it owns one: the Ukrainian standard's
    /// ДСТУ form 3 among them.
    pub fn standard_title_block(&self) -> Option<(&str, &TitleBlock)> {
        match &self.standard {
            Some(crate::standards::StandardRef::Builtin(std)) => std.definition().adopted_title_block(),
            Some(crate::standards::StandardRef::Custom(name)) => self.standards.get(name).and_then(|d| d.adopted_title_block()),
            None => None,
        }
    }
}

impl TitleBlock {
    /// The fields its lettering names that it doesn't define and that aren't automatic, uppercase.
    pub fn undefined(&self) -> BTreeSet<String> {
        let defined: BTreeSet<String> = self.fields.iter().map(|f| f.key.to_ascii_uppercase()).collect();
        self.texts.iter().flat_map(|t| keys_in(&t.text)).filter(|k| !is_auto(k) && !defined.contains(k)).collect()
    }

    /// The field of `key`, by its uppercase key.
    pub fn field(&self, key: &str) -> Option<&Field> {
        self.fields.iter().find(|f| f.key.eq_ignore_ascii_case(key))
    }

    /// Why it isn't one `name` may be, if it isn't.
    pub fn check(&self, name: &str) -> Result<(), String> {
        let who = format!("title block `{name}`");
        if means_none(name) {
            return Err(format!("{who}: `{NONE}` is what a sheet names to have no title block; call it something else"));
        }
        let size = |what: &str, x: f64| {
            if x.is_finite() && x > 0.0 && x <= MAX_SIZE {
                Ok(())
            } else {
                Err(format!("{who}: its {what} is {x} mm; it's more than 0, up to {MAX_SIZE}"))
            }
        };
        size("width", self.width)?;
        size("height", self.height)?;
        let n = self.font.trim().chars().count();
        if n == 0 || n > crate::model::MAX_TEXT || self.font.chars().any(char::is_control) {
            return Err(format!("{who}: a font is named by up to {} characters", crate::model::MAX_TEXT));
        }
        let paper = crate::model::MAX_PAPER;
        if let Some([lo, hi]) = self.drawing_area
            && !(lo.0 >= 0.0 && lo.1 >= 0.0 && hi.0 <= paper && hi.1 <= paper && lo.0 < hi.0 && lo.1 < hi.1)
        {
            return Err(format!("{who}: drawing_area needs ordered bottom-left and top-right paper coordinates in mm, from 0 to {paper}"));
        }
        if self.sizes.len() > MAX_SIZES {
            return Err(format!("{who}: it lists {} papers; up to {MAX_SIZES}", self.sizes.len()));
        }
        if let Some(bad) = self.sizes.iter().find(|s| s.len() > crate::model::MAX_TEXT || crate::model::paper(s).is_none()) {
            return Err(format!(
                "{who}: `{bad}` isn't a paper size: ISO A0–A4 or B1–B4, ARCH A–E or E1–E3, ANSI A–E, SUPER B, or width x height in mm"
            ));
        }
        let items = self.lines.len() + self.fills.len() + self.texts.len();
        if items > MAX_ITEMS {
            return Err(format!("{who}: it holds {items} lines, fills and texts; up to {MAX_ITEMS}"));
        }
        // A point may stand a little past its box (a logo's edge), not anywhere at all.
        let near = |p: &P2| p.0.is_finite() && p.1.is_finite() && p.0.abs() <= 2.0 * MAX_SIZE && p.1.abs() <= 2.0 * MAX_SIZE;
        for (i, l) in self.lines.iter().enumerate() {
            if l.points.len() < 2 || l.points.len() > MAX_POINTS {
                return Err(format!("{who}: line {i} has {} points; it has 2 to {MAX_POINTS}", l.points.len()));
            }
            if !l.points.iter().all(near) {
                return Err(format!("{who}: line {i} has a point that isn't a number, or lies far past the title block"));
            }
            if l.pen.0 > MAX_PEN {
                return Err(format!("{who}: line {i} is in pen {}; pens are 0 to {MAX_PEN}", l.pen.0));
            }
        }
        for (i, f) in self.fills.iter().enumerate() {
            if f.rings.is_empty() || f.rings.iter().any(|r| r.len() < 3 || r.len() > MAX_POINTS) {
                return Err(format!("{who}: fill {i} needs rings of 3 to {MAX_POINTS} points"));
            }
            if !f.rings.iter().flatten().all(near) {
                return Err(format!("{who}: fill {i} has a point that isn't a number, or lies far past the title block"));
            }
        }
        if self.logos.len() > MAX_LOGOS {
            return Err(format!("{who}: it holds {} logos; up to {MAX_LOGOS}", self.logos.len()));
        }
        for (i, l) in self.logos.iter().enumerate() {
            if l.image.is_empty() || l.image.len() > crate::model::MAX_TEXT {
                return Err(format!("{who}: logo {i} names no picture"));
            }
            if !near(&l.at) {
                return Err(format!("{who}: logo {i} stands at a point that isn't a number, or lies far past the title block"));
            }
            let side = |x: f64| x.is_finite() && x > 0.0 && x <= MAX_LOGO_SIDE;
            if !(side(l.width) && side(l.height)) {
                return Err(format!(
                    "{who}: logo {i}'s width and height are {} by {} mm; each is more than 0, up to {MAX_LOGO_SIDE}",
                    l.width, l.height
                ));
            }
        }
        for (i, t) in self.texts.iter().enumerate() {
            if !near(&t.at) {
                return Err(format!("{who}: text {i} stands at a point that isn't a number, or lies far past the title block"));
            }
            if !(MIN_LETTERING..=MAX_LETTERING).contains(&t.size) {
                return Err(format!("{who}: text {i} is {} mm tall; lettering is {MIN_LETTERING} to {MAX_LETTERING} mm", t.size));
            }
            if !t.angle.is_finite() {
                return Err(format!("{who}: text {i}'s angle isn't a number"));
            }
            if !(0.1..=10.0).contains(&t.width_factor) {
                return Err(format!("{who}: text {i}'s width factor, {}, isn't from 0.1 to 10", t.width_factor));
            }
            if let Some([w, h]) = t.wrap
                && !(w.is_finite() && h.is_finite() && w > 0.0 && h > 0.0 && w <= 2.0 * MAX_SIZE && h <= 2.0 * MAX_SIZE)
            {
                return Err(format!("{who}: text {i}'s wrap box is {w} by {h} mm; each is more than 0 and up to {}", 2.0 * MAX_SIZE));
            }
            if t.text.chars().count() > MAX_TEXT || t.text.contains(['\n', '\r']) {
                return Err(format!("{who}: text {i} is one line of up to {MAX_TEXT} characters"));
            }
        }
        if self.fields.len() > MAX_FIELDS {
            return Err(format!("{who}: it defines {} fields; up to {MAX_FIELDS}", self.fields.len()));
        }
        let mut seen = BTreeSet::new();
        for f in &self.fields {
            if !valid_key(&f.key) {
                return Err(format!(
                    "{who}: field `{}` isn't a key: letters, digits and `_`, starting with a letter, up to {MAX_KEY}",
                    f.key
                ));
            }
            if is_auto(&f.key) {
                return Err(format!("{who}: `{}` is an automatic field; it needn't be defined", f.key));
            }
            if !seen.insert(f.key.to_ascii_uppercase()) {
                return Err(format!("{who}: field `{}` is defined twice", f.key));
            }
            if f.label.chars().count() > crate::model::MAX_TEXT || f.default.chars().count() > MAX_TEXT {
                return Err(format!("{who}: field `{}`'s label or default is too long", f.key));
            }
        }
        Ok(())
    }

    /// Its lines, fills and texts moved by `by`, mm.
    fn moved(&mut self, by: P2) {
        self.lines.iter_mut().flat_map(|l| l.points.iter_mut()).for_each(|p| *p = *p + by);
        self.fills.iter_mut().flat_map(|f| f.rings.iter_mut().flatten()).for_each(|p| *p = *p + by);
        self.texts.iter_mut().for_each(|t| t.at = t.at + by);
    }
}

impl Text {
    /// `shown` laid out at `size`, one line, mm, y down from its top left.
    fn typeset(&self, font: &str, shown: &str, size: f64) -> crate::text::Layout {
        let t = crate::text::TextType { font: font.to_string(), size, width_factor: self.width_factor, ..crate::text::TextType::default() };
        crate::text::layout(&t, shown, &[])
    }

    /// `shown` with its words broken into lines no wider than `width` at `size`; a word too long to fit is split between
    /// characters, so no line leaves the box.
    fn wrap(&self, font: &str, shown: &str, size: f64, width: f64) -> String {
        let fits = |text: &str| self.typeset(font, text, size).width <= width + 1e-6;
        let mut lines: Vec<String> = Vec::new();
        let mut line = String::new();
        for word in shown.split_whitespace() {
            let candidate = if line.is_empty() { word.to_string() } else { format!("{line} {word}") };
            if fits(&candidate) {
                line = candidate;
                continue;
            }
            if !line.is_empty() {
                lines.push(std::mem::take(&mut line));
            }
            if fits(word) {
                line = word.to_string();
                continue;
            }
            // A word wider than the box: split it between characters.
            let mut chunk = String::new();
            for ch in word.chars() {
                let candidate = format!("{chunk}{ch}");
                if !chunk.is_empty() && !fits(&candidate) {
                    lines.push(std::mem::take(&mut chunk));
                }
                chunk.push(ch);
            }
            line = chunk;
        }
        if !line.is_empty() {
            lines.push(line);
        }
        if lines.is_empty() { shown.to_string() } else { lines.join("\n") }
    }

    /// It laid out in `font` as it letters `shown` (its text with its fields filled in): one line, or, with a `wrap` box,
    /// its words wrapped inside it and its size reduced until they fit, mm, y down from its top left.
    pub fn layout(&self, font: &str, shown: &str) -> crate::text::Layout {
        let Some([width, height]) = self.wrap else { return self.typeset(font, shown, self.size) };
        let width = width.max(0.1);
        let mut size = self.size.max(MIN_LETTERING);
        loop {
            let text = self.wrap(font, shown, size, width);
            let layout = self.typeset(font, &text, size);
            if (layout.width <= width + 1e-6 && layout.height <= height.max(0.1) + 1e-6) || size <= MIN_LETTERING {
                return layout;
            }
            size = (size * 0.9).max(MIN_LETTERING);
        }
    }

    /// The box round it as it letters `shown` in `font`, mm from the title block's corner: its four corners, from the start of
    /// its baseline (a little under it) round counter-clockwise, turned with it. A wrapped text's box is its whole block.
    pub fn outline(&self, font: &str, shown: &str) -> [P2; 4] {
        let layout = self.layout(font, shown);
        let w = layout.width.max(layout.size);
        let start = match self.align {
            Align::Left => 0.0,
            Align::Center => -w / 2.0,
            Align::Right => -w,
        };
        let (s, c) = self.angle.to_radians().sin_cos();
        let along = |d: f64| P2(d * c, d * s);
        let up = |d: f64| P2(-d * s, d * c);
        let (down, tall) = if self.wrap.is_some() { (layout.height / 2.0, layout.height) } else { (-0.25 * self.size, 1.5 * self.size) };
        let a = self.at + along(start) + up(down);
        [a, a + along(w), a + along(w) + up(tall), a + up(tall)]
    }
}

/// A key for a field made of a text that says `text`: its letters and digits in capitals, accents taken off, the rest `_`, up
/// to [`MAX_KEY`]; `FIELD` when that leaves none.
pub fn key_for(text: &str) -> String {
    let plain = |c: char| match c {
        'á' | 'à' | 'â' | 'ã' | 'ä' | 'Á' | 'À' | 'Â' | 'Ã' | 'Ä' => 'A',
        'é' | 'è' | 'ê' | 'ë' | 'É' | 'È' | 'Ê' | 'Ë' => 'E',
        'í' | 'ì' | 'î' | 'ï' | 'Í' | 'Ì' | 'Î' | 'Ï' => 'I',
        'ó' | 'ò' | 'ô' | 'õ' | 'ö' | 'Ó' | 'Ò' | 'Ô' | 'Õ' | 'Ö' => 'O',
        'ú' | 'ù' | 'û' | 'ü' | 'Ú' | 'Ù' | 'Û' | 'Ü' => 'U',
        'ç' | 'Ç' => 'C',
        'ñ' | 'Ñ' => 'N',
        c if c.is_ascii_alphanumeric() => c.to_ascii_uppercase(),
        _ => '_',
    };
    let mut key = String::new();
    for c in text.chars().map(plain) {
        if !(c == '_' && (key.is_empty() || key.ends_with('_'))) {
            key.push(c);
        }
    }
    let key: String = key.trim_matches('_').chars().skip_while(|c| !c.is_ascii_alphabetic()).take(MAX_KEY).collect();
    let key = key.trim_end_matches('_').to_string();
    if valid_key(&key) && !is_auto(&key) { key } else { "FIELD".into() }
}

impl TitleBlock {
    /// Text `i` made a field: it letters `{KEY}`, and field `key` (the project's or each sheet's, as `scope` says) says what the
    /// text said until it's given a value. Why not, when it can't be: no text `i`, a key that isn't one or is automatic, or one
    /// another field has.
    pub fn make_field(&mut self, i: usize, key: &str, scope: Scope) -> Result<(), String> {
        let key = key.trim().to_ascii_uppercase();
        if !valid_key(&key) {
            return Err(format!("`{key}` isn't a key: letters, digits and `_`, starting with a letter, up to {MAX_KEY}"));
        }
        if is_auto(&key) {
            return Err(format!("`{key}` is an automatic field"));
        }
        if self.field(&key).is_some() {
            return Err(format!("there's already a field `{key}`"));
        }
        let t = self.texts.get_mut(i).ok_or_else(|| format!("there's no text {i}"))?;
        let default = std::mem::replace(&mut t.text, format!("{{{key}}}"));
        self.fields.push(Field { key, label: String::new(), scope, default });
        Ok(())
    }
}

/// The key of a text that is one field and nothing else, `{KEY}`, uppercase; none, any other text.
pub fn whole_key(text: &str) -> Option<String> {
    let inner = text.trim().strip_prefix('{')?.strip_suffix('}')?;
    let key = inner.trim().to_ascii_uppercase();
    (!inner.contains(['{', '}']) && valid_key(&key)).then_some(key)
}

impl TitleBlock {
    /// A key for a field made of a text saying `text`: [`key_for`] it, numbered (`_2`, `_3`…) past the fields it has.
    pub fn free_key(&self, text: &str) -> String {
        let base = key_for(text);
        if self.field(&base).is_none() {
            return base;
        }
        (2..=MAX_FIELDS + 1)
            .map(|n| {
                let tail = format!("_{n}");
                let head: String = base.chars().take(MAX_KEY - tail.len()).collect();
                format!("{}{tail}", head.trim_end_matches('_'))
            })
            .find(|k| self.field(k).is_none())
            .unwrap_or(base)
    }

    /// Text `i`, a field alone, made the text it says until it's given a value (its field's default) again; the field goes
    /// when no other text names it. Why not, when it can't be: no text `i`, or one that isn't a field of its own.
    pub fn make_text(&mut self, i: usize) -> Result<(), String> {
        let t = self.texts.get(i).ok_or_else(|| format!("there's no text {i}"))?;
        let key =
            whole_key(&t.text).filter(|k| self.field(k).is_some()).ok_or_else(|| format!("text {i} isn't a field of this title block"))?;
        let default = self.field(&key).map(|f| f.default.clone()).unwrap_or_default();
        if let Some(t) = self.texts.get_mut(i) {
            t.text = default;
        }
        if !self.texts.iter().any(|t| keys_in(&t.text).iter().any(|k| k.eq_ignore_ascii_case(&key))) {
            self.fields.retain(|f| !f.key.eq_ignore_ascii_case(&key));
        }
        Ok(())
    }
}

/// Why `values`, fields' values by key, aren't (`who`'s, as the error names them), if they aren't: each key a key, uppercase,
/// each value one line of up to [`MAX_TEXT`] characters, up to [`MAX_FIELDS`] of them.
pub fn check_values(who: &str, values: &BTreeMap<String, String>) -> Result<(), String> {
    if values.len() > MAX_FIELDS {
        return Err(format!("{who}: {} values; up to {MAX_FIELDS}", values.len()));
    }
    for (k, v) in values {
        if !valid_key(k) || k.to_ascii_uppercase() != *k {
            return Err(format!("{who}: `{k}` isn't a field's key: capitals, digits and `_`, starting with a letter, up to {MAX_KEY}"));
        }
        if v.chars().count() > MAX_TEXT || v.contains(['\n', '\r']) {
            return Err(format!("{who}: `{k}` is one line of up to {MAX_TEXT} characters"));
        }
    }
    Ok(())
}

/// Today's date, as `language` writes dates: day, month and year, ISO's year, month and day in English and Swedish, dots in Ukrainian.
pub fn today(language: Language) -> String {
    let days = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() / 86_400);
    let (y, m, d) = civil(i64::try_from(days).unwrap_or(0));
    date(language, y, m, d)
}

/// Year, month and day as `language` writes them.
pub fn date(language: Language, y: i64, m: u32, d: u32) -> String {
    match language {
        Language::English | Language::Swedish => format!("{y:04}-{m:02}-{d:02}"),
        Language::German | Language::Czech | Language::Ukrainian => format!("{d:02}.{m:02}.{y:04}"),
        Language::Dutch => format!("{d:02}-{m:02}-{y:04}"),
        _ => format!("{d:02}/{m:02}/{y:04}"),
    }
}

/// The year, month and day `days` days after 1 January 1970 (Howard Hinnant's civil-from-days).
fn civil(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = u32::try_from(doy - (153 * mp + 2) / 5 + 1).unwrap_or(1);
    let m = u32::try_from(if mp < 10 { mp + 3 } else { mp - 9 }).unwrap_or(1);
    let y = yoe + era * 400 + i64::from(m <= 2);
    (y, m, d)
}

/// The latest of `revisions`: the longest, then the last in order, so `Rev 10` comes after `Rev 9` and `C` after `B`.
fn latest<'a>(revisions: impl Iterator<Item = &'a str>) -> Option<&'a str> {
    revisions.filter(|r| !r.trim().is_empty()).max_by(|a, b| a.len().cmp(&b.len()).then_with(|| a.cmp(b)))
}

/// What every field of sheet `id`'s title block says, by uppercase key: the automatic ones (`scale` is its views' scale),
/// then each field's default, the project's value of a project field and the sheet's of a
/// sheet field over it. A sheet's or the project's value of an automatic field (`DATE`, say) is given over the automatic one.
pub fn values(m: &Model, id: impl Key, scale: &str) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    let Some(sheet) = m.sheet(id) else { return out };
    let guid = m.guid(id);
    let mut numbers: Vec<&str> =
        m.elements.values().filter_map(|e| if let Element::Sheet(s) = e { Some(s.number.as_str()) } else { None }).collect();
    numbers.sort_by(|a, b| natural(a, b));
    let index = numbers.iter().position(|n| *n == sheet.number).map_or(0, |i| i + 1);
    // Its views', and its own: the clouds on it and on what it shows.
    let views: BTreeSet<crate::ids::Guid> = m
        .on_sheet(id)
        .into_iter()
        .filter_map(|v| match m.elements.get(v) {
            Some(Element::Viewport(vp)) => Some(vp.view),
            _ => None,
        })
        .chain(std::iter::once(guid))
        .collect();
    let revision = latest(m.elements.values().filter_map(|e| match e {
        Element::DetailLine(l) if l.cloud.is_some() && views.contains(&l.view) => l.revision.as_deref(),
        _ => None,
    }));
    for (k, v) in [
        ("PROJECT", m.name.clone()),
        ("SHEET_NAME", sheet.name.clone()),
        ("SHEET_NUMBER", sheet.number.clone()),
        ("SCALE", scale.to_string()),
        ("PAPER", crate::model::paper_name(&sheet.size)),
        ("DATE", today(m.language)),
        ("SHEET_INDEX", format!("{index:02}")),
        ("SHEET_COUNT", format!("{:02}", numbers.len())),
        ("REVISION", revision.unwrap_or_default().to_string()),
    ] {
        out.insert(k.to_string(), v);
    }
    out.extend(m.info_title_values());
    let tb = m.title_block_of(sheet).map(|(_, t)| t);
    for f in tb.iter().flat_map(|t| t.fields.iter()) {
        let key = f.key.to_ascii_uppercase();
        let given = match f.scope {
            Scope::Project => m.title_values.get(&key),
            Scope::Sheet => sheet.fields.get(&key),
        };
        out.insert(key, given.filter(|v| !v.is_empty()).unwrap_or(&f.default).clone());
    }
    // An automatic field given a value, the project's or the sheet's (a date to issue on), says that.
    for (k, _) in AUTO {
        if let Some(v) = sheet.fields.get(*k).or_else(|| m.title_values.get(*k)).filter(|v| !v.is_empty()) {
            out.insert((*k).to_string(), v.clone());
        }
    }
    out
}

/// Sheet numbers in the order people read them: `A2` before `A10`.
fn natural(a: &str, b: &str) -> std::cmp::Ordering {
    let split = |s: &str| {
        let digits = s.trim_end_matches(|c: char| !c.is_ascii_digit());
        let start = digits.rfind(|c: char| !c.is_ascii_digit()).map_or(0, |i| i + 1);
        (s[..start].to_string(), digits[start..].parse::<u64>().unwrap_or(0), s.to_string())
    };
    split(a).cmp(&split(b))
}

const INK: Rgb = Rgb(25, 25, 25);

/// Title block `tb` drawn on sheet drawing `d` with its bottom left corner at paper point `at`, mm, its fields filled in
/// from `values`.
pub fn draw(
    d: &mut Drawing,
    tb: &TitleBlock,
    at: P2,
    values: &BTreeMap<String, String>,
    images: &BTreeMap<String, crate::texture::Picture>,
) {
    let ink = |c: Option<[u8; 3]>| c.map_or(INK, |[r, g, b]| Rgb(r, g, b));
    // Its logos, under all else: a picture a pixel to a pixel at the drawing's density, its top left where its top left falls.
    for l in &tb.logos {
        let Some(picture) = images.get(&l.image) else { continue };
        let side = |mm: f64| (mm * d.view.scale).round().clamp(1.0, 8192.0) as u32;
        let (width, height) = (side(l.width), side(l.height));
        let (x, y) = d.view.px(P2(l.at.0 + at.0, l.at.1 + l.height + at.1));
        d.push(crate::render::Prim::Image {
            at: (x.round(), y.round()),
            width,
            height,
            rgba: picture.rgba(width, height),
            ink: false,
            angle: 0.0,
            full: None,
        });
    }
    for f in &tb.fills {
        // A ring inside an odd number of the others is a hole (a hatch's island): wound the other way, so it stays empty.
        let rings: Vec<Vec<(f32, f32)>> = f
            .rings
            .iter()
            .enumerate()
            .map(|(i, r)| {
                let depth =
                    r.first().map_or(0, |p| f.rings.iter().enumerate().filter(|(j, o)| *j != i && crate::geom::contains(o, *p)).count());
                let ccw = crate::geom::area(r) >= 0.0;
                let mut r: Vec<P2> = if ccw == (depth % 2 == 0) { r.clone() } else { r.iter().rev().copied().collect() };
                r.dedup();
                r.iter().map(|p| d.view.px(*p + at)).collect()
            })
            .collect();
        // Filled by the non-zero rule, as lettering is, so the desktop's canvas leaves its holes empty too.
        let part = d.part;
        if rings.len() > 1 {
            d.part = crate::render::Part::Text;
        }
        d.push(crate::render::Prim::Fill { rings, color: ink(f.color) });
        d.part = part;
    }
    for l in &tb.lines {
        let pts: Vec<P2> = l.points.iter().map(|p| *p + at).collect();
        d.line(&pts, l.pen, ink(l.color), l.closed);
    }
    for t in &tb.texts {
        let text = fill(&t.text, values);
        if text.trim().is_empty() {
            continue;
        }
        let layout = t.layout(&tb.font, &text);
        // Its top left: back along the baseline by its justification, up its capitals' height, turned with it.
        let start = match t.align {
            Align::Left => 0.0,
            Align::Center => -layout.width / 2.0,
            Align::Right => -layout.width,
        };
        let (s, c) = t.angle.to_radians().sin_cos();
        // A wrapped block is centred on its point; a single line stands on it as it always has.
        let up = if t.wrap.is_some() { layout.height / 2.0 } else { layout.size };
        let top_left = t.at + at + P2(start * c, start * s) + P2(-up * s, up * c);
        let frame = crate::render::frame_at(d, top_left, t.angle);
        crate::render::lettering(d, &layout, frame, ink(t.color));
    }
}

/// Title block `tb` on its own, filled in from `values`, as a sheet draws it: what a preview of it shows, `ROOM` mm clear
/// round it, at [`crate::sheet::DENSITY`] px a paper mm, in model `m`'s annotation pens.
pub fn preview(m: &Model, tb: &TitleBlock, values: &BTreeMap<String, String>) -> Drawing {
    const ROOM: f64 = 2.0;
    // Frame lines may extend past the block's anchor box, for example into a filing margin.
    let (mut low, mut high) = (P2(0.0, 0.0), P2(tb.width, tb.height));
    if tb.template_border {
        for point in tb.lines.iter().flat_map(|line| &line.points) {
            low = P2(low.0.min(point.0), low.1.min(point.1));
            high = P2(high.0.max(point.0), high.1.max(point.1));
        }
    }
    let extent = high - low;
    let density = crate::sheet::DENSITY * (MAX_SIZE / extent.0.max(extent.1)).min(1.0);
    let side = |mm: f64| ((mm + 2.0 * ROOM) * density).ceil() as u32;
    let center = (high + low) * 0.5;
    let view =
        crate::render::View { angle: 0.0, scale: density, cx: center.0, cy: center.1, width: side(extent.0), height: side(extent.1) };
    let mut d = Drawing::new(view);
    d.weights = m.line_weights().at(m.units.default_scale());
    draw(&mut d, tb, P2(0.0, 0.0), values, &m.images);
    d.weigh(|_| true);
    d
}

/// A title block read from DXF drawing `dxf`, whose unit is `mm` millimetres (a drawing of the title block at full size on
/// paper: 1 for one drawn in mm, 10 in cm): its lines, arcs and circles as lines, its solid hatches as fills, its texts as
/// texts, moved so its extents' bottom left corner is the title block's; its box, those extents; and its fields, each key its
/// texts name that isn't automatic, as each sheet's. And what was left out, counted by kind.
pub fn from_dxf(dxf: &Dxf, mm: f64) -> (TitleBlock, BTreeMap<String, usize>) {
    let mut tb = TitleBlock {
        font: arial(),
        width: 0.0,
        height: 0.0,
        drawing_area: None,
        template_border: false,
        sizes: Vec::new(),
        lines: Vec::new(),
        fills: Vec::new(),
        logos: Vec::new(),
        texts: Vec::new(),
        fields: Vec::new(),
    };
    let mut left_out: BTreeMap<String, usize> = BTreeMap::new();
    let mut attributes: BTreeMap<String, String> = BTreeMap::new();
    let k = |p: &P2| P2(p.0 * mm, p.1 * mm);
    let mut lo = P2(f64::INFINITY, f64::INFINITY);
    let mut hi = P2(f64::NEG_INFINITY, f64::NEG_INFINITY);
    let mut grow = |p: P2| {
        lo = P2(lo.0.min(p.0), lo.1.min(p.1));
        hi = P2(hi.0.max(p.0), hi.1.max(p.1));
    };
    for e in &dxf.entities {
        let hidden = dxf.layer(&e.layer).is_some_and(|l| l.off || l.frozen);
        if hidden {
            *left_out.entry("on a layer turned off or frozen".into()).or_default() += 1;
            continue;
        }
        let weight = e.weight.or_else(|| dxf.layer(&e.layer).and_then(|l| l.weight));
        let pen = weight.map_or(Pen::FINE, Pen::nearest);
        // Its colour, or its layer's; the drawing's ink (index 7) and a block's are none, the ink.
        let own = match e.color {
            dxf::Color::ByLayer => dxf.layer(&e.layer).map_or(dxf::Color::Index(7), |l| l.color),
            c => c,
        };
        let color = own.rgb().map(|Rgb(r, g, b)| [r, g, b]);
        match &e.shape {
            Shape::Text { at, height, angle, text, align, tag } => {
                let size = (height * mm).clamp(MIN_LETTERING, MAX_LETTERING);
                // To its baseline: a text that hangs from its point (top), or is centred on it, stands lower.
                let drop = match align.v {
                    Vertical::Top => size,
                    Vertical::Middle => size / 2.0,
                    Vertical::Bottom | Vertical::Baseline => 0.0,
                };
                let (s, c) = angle.to_radians().sin_cos();
                let at = k(at) + P2(drop * s, -drop * c);
                grow(at);
                let align = match align.h {
                    Horizontal::Left => Align::Left,
                    Horizontal::Center => Align::Center,
                    Horizontal::Right => Align::Right,
                };
                let text: String = text.chars().filter(|c| *c != '\n' && *c != '\r').take(MAX_TEXT).collect();
                // A block's attribute is a field of its tag, what it says the field's default.
                match tag.as_deref().map(str::to_ascii_uppercase).filter(|t| valid_key(t) && !is_auto(t)) {
                    Some(key) => {
                        attributes.entry(key.clone()).or_insert(text);
                        tb.texts.push(Text {
                            at,
                            text: format!("{{{key}}}"),
                            size,
                            angle: *angle,
                            align,
                            color,
                            width_factor: 1.0,
                            wrap: None,
                        });
                    }
                    None => tb.texts.push(Text { at, text, size, angle: *angle, align, color, width_factor: 1.0, wrap: None }),
                }
            }
            Shape::Fill { rings, solid: true } => {
                let rings: Vec<Vec<P2>> = rings.iter().filter(|r| r.len() >= 3).map(|r| r.iter().map(k).collect()).collect();
                rings.iter().flatten().for_each(|p| grow(*p));
                if !rings.is_empty() {
                    tb.fills.push(Fill { rings, color });
                }
            }
            Shape::Fill { solid: false, .. } => *left_out.entry("patterned hatch".into()).or_default() += 1,
            Shape::Point(_) => *left_out.entry("point".into()).or_default() += 1,
            shape => {
                for (pts, closed) in crate::cad::paths(shape) {
                    let points: Vec<P2> = pts.iter().map(k).collect();
                    points.iter().for_each(|p| grow(*p));
                    if points.len() >= 2 {
                        tb.lines.push(Stroke { points, closed, pen, color });
                    }
                }
            }
        }
    }
    for (what, n) in &dxf.left_out {
        *left_out.entry(what.clone()).or_default() += n;
    }
    if lo.0.is_finite() && hi.0.is_finite() {
        tb.width = hi.0 - lo.0;
        tb.height = hi.1 - lo.1;
        tb.moved(P2(-lo.0, -lo.1));
    }
    let keys: BTreeSet<String> = tb.texts.iter().flat_map(|t| keys_in(&t.text)).filter(|k| !is_auto(k)).collect();
    tb.fields = keys
        .into_iter()
        .map(|key| {
            let default = attributes.get(&key).cloned().unwrap_or_default();
            Field { key, label: String::new(), scope: Scope::Sheet, default }
        })
        .collect();
    (tb, left_out)
}

/// A title block read from a DXF: it, what was left out by kind, and a note on how it was read, if one is wanted.
pub struct Read {
    pub title_block: TitleBlock,
    pub left_out: BTreeMap<String, usize>,
    pub note: Option<String>,
}

/// [`from_dxf`] of DXF text, a title block drawn in `units` (`auto`: the file's own, else mm); and, when the drawing names
/// no unit and none was given, a note that says it was read in mm, and how big that made it.
pub fn read_dxf(bytes: &[u8], units: Option<f64>) -> Result<Read, String> {
    let dxf = dxf::read(bytes)?;
    let mm = units.or(dxf.scale).unwrap_or(1.0);
    let (tb, left_out) = from_dxf(&dxf, mm);
    let note = (units.is_none() && dxf.scale.is_none()).then(|| {
        format!(
            "the drawing names no unit (its $INSUNITS), so it was read in mm: {:.1} by {:.1} mm on paper; if it was drawn in cm or \
             m, read it again with `units`",
            tb.width, tb.height
        )
    });
    Ok(Read { title_block: tb, left_out, note })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_found_and_filled_in() {
        assert_eq!(keys_in("Client: {client} — {SHEET_NUMBER}/{SHEET_COUNT} {not a key} {}"), ["CLIENT", "SHEET_NUMBER", "SHEET_COUNT"]);
        let values = BTreeMap::from([("CLIENT".to_string(), "ACME".to_string())]);
        assert_eq!(fill("Client: {client} {NOPE} {x y} {", &values), "Client: ACME {NOPE} {x y} {");
    }

    #[test]
    fn a_text_becomes_a_field_that_says_what_it_said() {
        let mut tb = TitleBlock::default();
        let i = tb.texts.len();
        tb.texts.push(Text {
            at: P2(4.0, 20.0),
            text: "Rua XV de Novembro, nº 01".into(),
            size: 2.5,
            angle: 0.0,
            align: Align::Left,
            color: None,
            width_factor: 1.0,
            wrap: None,
        });
        let key = key_for("Endereço da obra:");
        assert_eq!(key, "ENDERECO_DA_OBRA");
        tb.make_field(i, &key, Scope::Project).unwrap();
        assert_eq!(tb.texts[i].text, "{ENDERECO_DA_OBRA}");
        let f = tb.field("ENDERECO_DA_OBRA").unwrap();
        assert_eq!((f.scope, f.default.as_str()), (Scope::Project, "Rua XV de Novembro, nº 01"));
        assert!(tb.make_field(i, "endereco_da_obra", Scope::Sheet).unwrap_err().contains("already"));
        assert!(tb.make_field(0, "DATE", Scope::Sheet).unwrap_err().contains("automatic"));
        assert!(tb.make_field(99, "X", Scope::Sheet).unwrap_err().contains("no text"));
        assert_eq!(key_for("— 01 —"), "FIELD");
        assert_eq!(key_for("Data"), "DATA");
        assert!(tb.check("T").is_ok());
    }

    #[test]
    fn a_text_is_made_a_field_under_a_free_key_and_back_into_the_text_it_was() {
        let mut tb = TitleBlock::default();
        let n = tb.texts.len();
        for s in ["Planta Baixa Térreo", "Planta baixa térreo", "{CLIENTE} e {DATE}"] {
            tb.texts.push(Text {
                at: P2(4.0, 4.0),
                text: s.into(),
                size: 2.5,
                angle: 0.0,
                align: Align::Left,
                color: None,
                width_factor: 1.0,
                wrap: None,
            });
        }
        assert_eq!(whole_key(" {planta} "), Some("PLANTA".into()));
        assert_eq!(whole_key("{CLIENTE} e {DATE}"), None);
        assert_eq!(whole_key("Planta"), None);
        let key = tb.free_key(&tb.texts[n].text.clone());
        tb.make_field(n, &key, Scope::Sheet).unwrap();
        // The same words again get a key of their own.
        let again = tb.free_key(&tb.texts[n + 1].text.clone());
        assert_eq!((key.as_str(), again.as_str()), ("PLANTA_BAIXA_TERREO", "PLANTA_BAIXA_TERREO_2"));
        tb.make_field(n + 1, &again, Scope::Sheet).unwrap();
        // Back to the text it was; its field goes when no other text names it.
        tb.texts.push(Text { at: P2(4.0, 8.0), text: "{PLANTA_BAIXA_TERREO}".into(), ..tb.texts[n].clone() });
        tb.make_text(n).unwrap();
        assert_eq!(tb.texts[n].text, "Planta Baixa Térreo");
        assert!(tb.field("PLANTA_BAIXA_TERREO").is_some(), "another text still names it");
        tb.make_text(n + 3).unwrap();
        assert!(tb.field("PLANTA_BAIXA_TERREO").is_none());
        assert!(tb.make_text(n + 2).unwrap_err().contains("isn't a field"));
        assert!(tb.make_text(99).unwrap_err().contains("no text"));
    }

    #[test]
    fn a_wrapped_text_fits_its_box_and_splits_a_word_too_long_for_it() {
        let mut t = Text {
            at: P2(50.0, 10.0),
            text: "A very long sheet name that must not leave its cell".into(),
            size: 5.0,
            angle: 0.0,
            align: Align::Center,
            color: None,
            width_factor: 1.0,
            wrap: Some([40.0, 12.0]),
        };
        let layout = t.layout("Arial", &t.text);
        assert!(layout.width <= 40.0 + 1e-6, "{} mm wide", layout.width);
        assert!(layout.height <= 12.0 + 1e-6, "{} mm tall", layout.height);
        assert!(layout.lines.len() > 1);
        t.text = "Supercalifragilisticexpialidocious".into();
        let layout = t.layout("Arial", &t.text);
        assert!(layout.width <= 40.0 + 1e-6, "a long word is split: {} mm wide", layout.width);
        assert!(layout.lines.len() > 1);
    }

    #[test]
    fn a_texts_outline_is_where_it_letters_turned_with_it() {
        let t = Text {
            at: P2(10.0, 5.0),
            text: "ABC".into(),
            size: 2.0,
            angle: 0.0,
            align: Align::Right,
            color: None,
            width_factor: 1.0,
            wrap: None,
        };
        let [a, b, _, d] = t.outline("Arial", "ABC");
        assert!((b.0 - 10.0).abs() < 1e-9 && a.0 < 10.0 && a.1 < 5.0 && d.1 > 5.0 + 2.0, "{a:?} {b:?} {d:?}");
        let t = Text { angle: 90.0, align: Align::Left, ..t };
        let [a, b, ..] = t.outline("Arial", "ABC");
        assert!((b.1 - a.1) > 0.0 && (b.0 - a.0).abs() < 1e-9, "it runs up the page");
    }

    #[test]
    fn dates_are_written_as_the_language_writes_them() {
        assert_eq!(civil(0), (1970, 1, 1));
        assert_eq!(civil(20_399), (2025, 11, 7));
        assert_eq!(civil(11_016), (2000, 2, 29));
        assert_eq!(date(Language::Portuguese, 2026, 11, 7), "07/11/2026");
        assert_eq!(date(Language::English, 2026, 11, 7), "2026-11-07");
        assert_eq!(date(Language::German, 2026, 11, 7), "07.11.2026");
        assert_eq!(date(Language::Ukrainian, 2026, 11, 7), "07.11.2026");
    }

    #[test]
    fn the_latest_revision_is_the_longest_then_the_last() {
        assert_eq!(latest(["Rev 2", "Rev 10", "Rev 9"].into_iter()), Some("Rev 10"));
        assert_eq!(latest(["A", "C", "B", " "].into_iter()), Some("C"));
        assert_eq!(latest(std::iter::empty()), None);
    }

    #[test]
    fn sheet_numbers_sort_as_read() {
        let mut n = vec!["A10", "A2", "A1", "B1"];
        n.sort_by(|a, b| natural(a, b));
        assert_eq!(n, ["A1", "A2", "A10", "B1"]);
    }

    #[test]
    fn a_title_block_is_checked() {
        assert!(TitleBlock::default().check("T").is_ok());
        let mut tb = TitleBlock::default();
        tb.fields.push(Field { key: "architect".into(), label: String::new(), scope: Scope::Project, default: String::new() });
        tb.fields.push(Field { key: "ARCHITECT".into(), label: String::new(), scope: Scope::Sheet, default: String::new() });
        assert!(tb.check("T").unwrap_err().contains("defined twice"));
        // The project's information fills CLIENT, so a title block needn't define it.
        let mut tb = TitleBlock::default();
        tb.fields.push(Field { key: "CLIENT".into(), label: String::new(), scope: Scope::Project, default: String::new() });
        assert!(tb.check("T").unwrap_err().contains("automatic"));
        let mut tb = TitleBlock::default();
        tb.fields.push(Field { key: "DATE".into(), label: String::new(), scope: Scope::Sheet, default: String::new() });
        assert!(tb.check("T").unwrap_err().contains("automatic"));
        let tb = TitleBlock { width: 0.0, ..TitleBlock::default() };
        assert!(tb.check("T").unwrap_err().contains("width"));
    }

    #[test]
    fn a_dxf_title_block_comes_in_at_its_corner_with_its_fields() {
        let dxf = "0\nSECTION\n2\nHEADER\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n\
                   0\nLINE\n8\nCT_SELO\n10\n100\n20\n50\n11\n280\n21\n50\n\
                   0\nLINE\n8\nCT_SELO\n10\n100\n20\n100\n11\n280\n21\n100\n\
                   0\nTEXT\n8\nCT_TEXTO\n10\n105\n20\n90\n40\n3\n1\nCliente: {CLIENTE}\n\
                   0\nTEXT\n8\nCT_TEXTO\n10\n105\n20\n60\n40\n2.5\n1\nFolha {SHEET_INDEX}/{SHEET_COUNT}\n\
                   0\nENDSEC\n0\nEOF\n";
        let Read { title_block: tb, note, .. } = read_dxf(dxf.as_bytes(), None).unwrap();
        assert!(note.is_none(), "the drawing says it's in mm");
        assert_eq!((tb.width, tb.height), (180.0, 50.0));
        assert_eq!(tb.lines.len(), 2);
        assert_eq!(tb.lines[0].points, [P2(0.0, 0.0), P2(180.0, 0.0)]);
        assert_eq!(tb.texts[0].at, P2(5.0, 40.0));
        assert_eq!(tb.fields.iter().map(|f| f.key.as_str()).collect::<Vec<_>>(), ["CLIENTE"]);
        assert_eq!(tb.texts[0].text, "Cliente: {CLIENTE}", "a single line's braces are its own");
        assert_eq!(tb.texts[0].color, None, "the drawing's ink is the ink");
        assert!(tb.check("ESCRITORIO").is_ok());
        // In cm, it's ten times the size.
        let tb = read_dxf(dxf.as_bytes(), Some(10.0)).unwrap().title_block;
        assert_eq!((tb.width, tb.height), (1800.0, 500.0));
    }
}
