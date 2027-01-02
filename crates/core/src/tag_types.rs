//! Tag types: what the tags of each say of what they name (its parameters, with words round them), the text type they are
//! lettered in, the shape round them and what is behind them. A type is for one category. A tag that names no type draws as
//! tags did before there were any: one field, a door's in a box, a window's in a hexagon.
//!
//! A type may be drawn by an annotation family instead (`TagType::family`): lines, fills and labels drawn in the Family Editor,
//! each of the family's parameters named as a field of what is tagged reading it ([`TagType::values`]). Its origin stands where
//! the middle of the words would.
//!
//! A tag of a type holds no place of its own until it is moved by hand: [`Model::tag_head`] says where it stands, from what
//! it names and its type, each time it is asked. So a type's change, or a thicker wall, changes no tag.
//!
//! A kind is what a type is for: a category, or of components those of one family category (`component/plumbing`). Each kind
//! may have a default (`Model::tag_defaults`), which a new tag of it takes; a component's falls back to `component`'s.

use std::collections::BTreeMap;
use std::sync::Arc;

use bimcraft_i18n::msg;
use serde::{Deserialize, Serialize};

use crate::classification::keynotes::tags as keynotes;
use crate::engine::Session;
use crate::family::annotation::{self, PaperMark};
use crate::family::{Align, Category, Family, LabelPart, MAX_LABEL_PARTS, Val};
use crate::geom::P2;
use crate::headings::{Heading, HeadingFamily};
use crate::ids::Id;
use crate::model::{Element, Guid, MAX_TEXT, Model, Tag, TagOrientation, heading};
use crate::rooms::Rooms;
use crate::schedule::MULTI;
use crate::sheet::DENSITY;
use crate::spots::Arrowhead;

/// The most tag types a project holds.
pub const MAX_TYPES: usize = 1000;

/// The categories whose elements can be tagged: what has a place in a plan and fields to read.
pub const CATEGORIES: [&str; 33] = [
    "door",
    "window",
    "room",
    "area",
    "wall",
    "column",
    "structuralcolumn",
    "footing",
    "component",
    "floor",
    "ceiling",
    "roof",
    "stair",
    "ramp",
    "toposolid",
    "propertyline",
    "beam",
    "structuralframing",
    "stripfooting",
    "pipe",
    "duct",
    "conduit",
    "cabletray",
    "wire",
    "downconductor",
    "groundconductor",
    "curb",
    "railing",
    "mass",
    "rebar",
    crate::tag_parts::KIND,
    keynotes::KIND,
    crate::revisions::CLOUD,
];

/// The shape round a tag's words.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TagShape {
    #[default]
    None,
    Box,
    Hexagon,
    Circle,
}

impl TagShape {
    pub const ALL: [TagShape; 4] = [TagShape::None, TagShape::Box, TagShape::Hexagon, TagShape::Circle];

    pub fn name(self) -> &'static str {
        match self {
            TagShape::None => msg!("None"),
            TagShape::Box => msg!("Box"),
            TagShape::Hexagon => msg!("Hexagon"),
            TagShape::Circle => msg!("Circle"),
        }
    }

    /// The shape a new type for `category` starts with, as its tags without a type are drawn.
    pub fn usual(category: &str) -> TagShape {
        match category {
            "door" => TagShape::Box,
            "window" | keynotes::KIND => TagShape::Hexagon,
            _ => TagShape::None,
        }
    }

    /// Its outline round a text `w` by `h` from its middle to its sides (y down, any unit); none for no shape. `out` is how far
    /// a hexagon's points reach past its sides.
    pub fn outline(self, w: f32, h: f32, out: f32) -> Option<Vec<(f32, f32)>> {
        match self {
            TagShape::None => None,
            TagShape::Box => Some(vec![(-w, -h), (w, -h), (w, h), (-w, h)]),
            TagShape::Hexagon => Some(vec![(-w - out, 0.0), (-w, -h), (w, -h), (w + out, 0.0), (w, h), (-w, h)]),
            TagShape::Circle => {
                let r = w.hypot(h);
                Some((0..48).map(|i| (i as f32 * std::f32::consts::TAU / 48.0).sin_cos()).map(|(s, c)| (r * c, r * s)).collect())
            }
        }
    }
}

/// What is behind a tag's words.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TagBackground {
    /// Paper, hiding what it lies over.
    #[default]
    Solid,
    Clear,
}

/// Where a tag stands by what it names while nobody has moved it. Up is up in its view, but for a tag whose Orientation is
/// Model: it turns with what it names, and up is up from its words.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TagPosition {
    /// Beside it, as a tag of no type goes ([`Model::tag_offset`]).
    #[default]
    Beside,
    Above,
    Centered,
    Below,
    Left,
    Right,
}

impl TagPosition {
    pub const ALL: [TagPosition; 6] =
        [TagPosition::Beside, TagPosition::Above, TagPosition::Centered, TagPosition::Below, TagPosition::Left, TagPosition::Right];

    pub fn name(self) -> &'static str {
        match self {
            TagPosition::Beside => msg!("Beside"),
            TagPosition::Above => msg!("Above"),
            TagPosition::Centered => msg!("Centered"),
            TagPosition::Below => msg!("Below"),
            TagPosition::Left => msg!("Left"),
            TagPosition::Right => msg!("Right"),
        }
    }

    /// The way from what the tag names to it, its own up and right the axes; none for one that has no way.
    fn way(self) -> Option<P2> {
        match self {
            TagPosition::Beside | TagPosition::Centered => None,
            TagPosition::Above => Some(P2(0.0, 1.0)),
            TagPosition::Below => Some(P2(0.0, -1.0)),
            TagPosition::Left => Some(P2(-1.0, 0.0)),
            TagPosition::Right => Some(P2(1.0, 0.0)),
        }
    }
}

/// When a line runs from a tag of a type to what it names. A tag's own `leader` wins over it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TagLeader {
    /// Once it is moved by hand clear of what it names.
    #[default]
    Auto,
    Always,
    Never,
}

impl TagLeader {
    pub const ALL: [TagLeader; 3] = [TagLeader::Auto, TagLeader::Always, TagLeader::Never];

    pub fn name(self) -> &'static str {
        match self {
            TagLeader::Auto => msg!("When Moved Away"),
            TagLeader::Always => msg!("Always"),
            TagLeader::Never => msg!("Never"),
        }
    }
}

/// The drawing's own lettering in a tag: how tall it is and from line to line, pixels of a sheet's drawing.
pub(crate) const SIZE: f64 = crate::render::LABEL as f64;
pub(crate) const PITCH: f64 = 14.0;

/// The farthest a type keeps its tags from what they name, mm on paper.
pub const MAX_GAP: f64 = 100.0;

/// The narrowest and the widest a type makes its lines, mm on paper.
pub const MIN_WIDTH: f64 = 5.0;
pub const MAX_WIDTH: f64 = 500.0;

/// The gap a new type leaves, mm on paper.
const GAP: f64 = 1.5;

/// How far a moved tag may stand from what it names, or from its type's place, and have no leader yet, mm on paper.
const CLEAR: f64 = 2.0;

/// How near where its type puts it a tag dragged by hand goes back there, mm on paper.
const HOME: f64 = 1.5;

/// The least a material tag stands off its element, so that its leader shows, mm on paper, and how many rows up and down its column goes.
const LEAD: f64 = 6.0;
const MAX_ROWS: i32 = 12;

/// The longest arrowhead, mm on paper.
pub const MAX_HEAD: f64 = 50.0;

fn no_head() -> Arrowhead {
    Arrowhead::None
}

fn head_size() -> f64 {
    2.5
}

fn gap() -> f64 {
    GAP
}

/// What a tag names, seen from its anchor in plan: a box about it, `along` one of its sides, from `lo` to `hi` along that side
/// and across it. A point where it has no shape of its own to keep clear of (a room, a floor).
struct Reach {
    along: P2,
    lo: P2,
    hi: P2,
}

impl Reach {
    /// The box of `points` about `anchor`, its sides along `along`.
    fn of(anchor: P2, along: P2, points: impl IntoIterator<Item = P2>) -> Option<Reach> {
        let mut r = Reach { along, lo: P2(0.0, 0.0), hi: P2(0.0, 0.0) };
        r.take_in(anchor, points);
        [r.lo.0, r.lo.1, r.hi.0, r.hi.1].iter().all(|v| v.is_finite()).then_some(r)
    }

    /// Grow it about `points`, `anchor` the point it is seen from.
    fn take_in(&mut self, anchor: P2, points: impl IntoIterator<Item = P2>) {
        for p in points {
            let q = p - anchor;
            let (a, b) = (q.dot(self.along), q.dot(self.along.perp()));
            self.lo = P2(self.lo.0.min(a), self.lo.1.min(b));
            self.hi = P2(self.hi.0.max(a), self.hi.1.max(b));
        }
    }

    /// How far it goes from the anchor toward `n`.
    fn toward(&self, n: P2) -> f64 {
        let (a, b) = (n.dot(self.along), n.dot(self.along.perp()));
        (a * self.lo.0).max(a * self.hi.0) + (b * self.lo.1).max(b * self.hi.1)
    }

    /// How far toward `way` the middle of a box stands, `half` its half width and height and `right` the way it reads, to be
    /// `gap` clear of this.
    fn clear(&self, way: P2, right: P2, half: P2, gap: f64) -> f64 {
        let text = |n: P2| half.0 * n.dot(right).abs() + half.1 * n.dot(right.perp()).abs();
        // Two boxes are apart once they are across one of their sides.
        [self.along, self.along.perp(), right, right.perp()]
            .into_iter()
            .flat_map(|n| [n, n * -1.0])
            .filter_map(|n| {
                let k = n.dot(way);
                (k > 1e-6).then(|| (self.toward(n) + text(n) + gap) / k)
            })
            .fold(f64::INFINITY, f64::min)
    }
}

/// What a tag says, and what its lines are lettered in.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Words {
    /// Its lines, a line's end between two.
    pub text: String,
    /// The text type of its own each line has; none for the tag type's. Empty when no line has one.
    pub types: Vec<Option<String>>,
    /// Its tag's own words, trimmed, where they stand outside its shape: before, after, over and under it.
    pub own: [String; 4],
    /// What the family that draws the tag is drawn with; empty for a tag no family draws.
    pub values: BTreeMap<String, Val>,
}

impl Tag {
    /// Its own words: before, after, over and under what it says.
    pub fn own_words(&self) -> [&String; 4] {
        [&self.prefix, &self.suffix, &self.above, &self.below]
    }

    /// `words`, what it says, with its own by them: outside the shape of a tag that is `shaped`, else in its lines.
    pub(crate) fn with_own(&self, mut words: Words, shaped: bool) -> Words {
        words.own = self.own_words().map(|w| w.trim().to_string());
        if shaped { words } else { words.joined() }
    }
}

impl Words {
    /// All of it in its lines: a space between a tag's own words and what it says on a line, and lines over and under in its type's
    /// lettering.
    pub(crate) fn joined(mut self) -> Words {
        let [before, after, over, under] = std::mem::take(&mut self.own);
        if !before.is_empty() {
            self.text = format!("{before} {}", self.text);
        }
        if !after.is_empty() {
            self.text = format!("{} {after}", self.text);
        }
        if !over.is_empty() {
            self.text = format!("{over}\n{}", self.text);
            if !self.types.is_empty() {
                self.types.insert(0, None);
            }
        }
        if !under.is_empty() {
            self.text = format!("{}\n{under}", self.text);
            if !self.types.is_empty() {
                self.types.push(None);
            }
        }
        self
    }

    /// Its tag's own words outside a shape `half` its width and height from its middle to its sides, lettered in `tt` or, with none, in
    /// the drawing's own letters. `base` is how far under the middle the baseline of a label of one line is; before and after a longer
    /// one they stand level with its middle.
    pub(crate) fn outside(&self, tt: Option<&crate::text::TextType>, half: P2, base: Option<f64>) -> Vec<Outside> {
        let [before, after, over, under] = &self.own;
        let put = |text: &String, at: &dyn Fn(f64, f64, f64) -> (f64, f64)| {
            if text.is_empty() {
                return None;
            }
            let laid = tt.map(|tt| crate::text::layout(tt, text, &crate::text::styles(tt, text, false, &[])));
            let drawn = || f64::from(crate::font::width(text, SIZE as f32)) / DENSITY;
            let (size, width) = laid.as_ref().map_or_else(|| (SIZE / DENSITY, drawn()), |l| (l.size, l.width));
            // Where a line stands with its middle at the shape's: its descenders are part of a text type's height.
            let level = if laid.is_some() { 0.35 * size } else { 0.5 * size };
            let (left, baseline) = at(size, width, level);
            Some(Outside { text: text.clone(), left, top: baseline - size, width, size, laid })
        };
        let words = [
            put(before, &|size, width, level| (-half.0 - OFF_SIDE * size - width, base.unwrap_or(level))),
            put(after, &|size, _, level| (half.0 + OFF_SIDE * size, base.unwrap_or(level))),
            put(over, &|size, width, _| (-width / 2.0, -half.1 - OFF_END * size)),
            put(under, &|size, width, _| (-width / 2.0, half.1 + (OFF_END + 1.0) * size)),
        ];
        words.into_iter().flatten().collect()
    }
}

/// How far a tag's own words stand from its shape, in heights of their letters: beside it, about half a letter's width, and over or
/// under it.
const OFF_SIDE: f64 = 0.35;
const OFF_END: f64 = 0.35;

/// Words of a tag's own outside its shape, mm on paper from the shape's middle, right and down as they read.
pub(crate) struct Outside {
    pub text: String,
    pub left: f64,
    pub top: f64,
    pub width: f64,
    /// How tall its capitals are.
    pub size: f64,
    /// How its text type lays it out; none in the drawing's own letters.
    pub laid: Option<crate::text::Layout>,
}

impl Outside {
    /// The box about it, descenders and all: left, top, right, bottom.
    pub fn frame(&self) -> [f64; 4] {
        let by = 0.1 * self.size;
        [self.left - by, self.top - by, self.left + self.width + by, self.top + 1.3 * self.size]
    }
}

impl From<String> for Words {
    fn from(text: String) -> Words {
        Words { text, ..Words::default() }
    }
}

/// A tag's words laid out, mm on paper.
pub(crate) enum Lettering {
    /// In the drawing's own lettering, as a tag of no type.
    Drawing,
    /// In one text type.
    One(crate::text::Layout),
    /// Each line in its own.
    Lines(Stack),
}

/// Lines of several sizes, one under another.
pub(crate) struct Stack {
    pub lines: Vec<StackLine>,
    pub width: f64,
    pub height: f64,
    /// The size of its biggest lettering.
    size: f64,
}

/// A line of a [`Stack`].
pub(crate) struct StackLine {
    pub text: String,
    /// How far its top is under the stack's.
    pub top: f64,
    pub width: f64,
    /// Laid out in its text type, and that type's colour; none in the drawing's own lettering.
    pub typed: Option<(crate::text::Layout, [u8; 3])>,
}

/// A tag type.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TagType {
    /// The kind it is for: one of [`CATEGORIES`], or `component/` and a family category.
    pub of: String,
    /// What it says, in order.
    pub parts: Vec<LabelPart>,
    /// The annotation family that draws its tags, in place of its `parts`, lettering, shape and background; none, those.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub family: Option<HeadingFamily>,
    /// The project's text type it is lettered in; none, the drawing's own lettering, as a tag without a type.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_type: Option<String>,
    #[serde(default)]
    pub shape: TagShape,
    #[serde(default)]
    pub background: TagBackground,
    /// Where its tags stand until moved by hand.
    #[serde(default)]
    pub position: TagPosition,
    /// How far clear of what they name `position` keeps them, mm on paper.
    #[serde(default = "gap")]
    pub gap: f64,
    /// How a new tag of it lies.
    #[serde(default, skip_serializing_if = "TagOrientation::is_horizontal")]
    pub orientation: TagOrientation,
    #[serde(default)]
    pub leader: TagLeader,
    /// What its leaders end with.
    #[serde(default = "no_head")]
    pub leader_arrowhead: Arrowhead,
    /// How long an arrowhead is, or twice how wide a dot, mm on paper.
    #[serde(default = "head_size")]
    pub arrowhead_size: f64,
    /// Of windows: a tag of it names every window joined with the one it is on, at the middle of them all ([`Model::window_unit`]).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub whole_unit: bool,
    /// The widest its lines are, mm on paper: longer ones go on in the next. None, as long as what they say.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<f64>,
    /// How its lines stand on one another.
    #[serde(default = "centred", skip_serializing_if = "is_centred")]
    pub align: Align,
}

fn centred() -> Align {
    Align::Center
}

fn is_centred(a: &Align) -> bool {
    *a == Align::Center
}

impl TagType {
    /// A new type for `kind`: what a tag of it without a type draws.
    pub fn new(kind: &str) -> TagType {
        let category = category_of(kind);
        // A material's or a keynote's is a note with a line to a dot in it.
        let note = kind == crate::tag_parts::KIND || kind == keynotes::KIND;
        TagType {
            of: kind.to_string(),
            // One for any kind says which it is, as much as a kind without a type can say.
            parts: if kind == MULTI {
                vec![LabelPart { line_break: true, ..part("Category") }, part("Type")]
            } else {
                vec![part(Tag::usual(category))]
            },
            family: None,
            text_type: None,
            shape: TagShape::usual(category),
            background: TagBackground::Solid,
            position: TagPosition::Beside,
            gap: GAP,
            orientation: TagOrientation::Horizontal,
            leader: if note { TagLeader::Always } else { TagLeader::Auto },
            leader_arrowhead: if note { Arrowhead::Dot } else { no_head() },
            arrowhead_size: if note { 1.5 } else { head_size() },
            whole_unit: false,
            width: None,
            align: Align::Center,
        }
    }

    /// Whether type `name` is sound in `m`.
    pub fn check(&self, m: &Model, name: &str) -> Result<(), String> {
        let who = format!("tag type `{name}`");
        if name.trim().is_empty() || name.chars().count() > MAX_TEXT || name.chars().any(char::is_control) {
            return Err(format!("a tag type's name is 1 to {MAX_TEXT} characters on one line"));
        }
        if !is_types_kind(&self.of) {
            return Err(format!(
                "{who}: there are no tags of `{}`; `of` is one of {}, component/furniture and the like, or {MULTI} for any of them",
                self.of,
                CATEGORIES.join(", ")
            ));
        }
        if self.parts.is_empty() || self.parts.len() > MAX_LABEL_PARTS {
            return Err(format!("{who}: `parts` is 1 to {MAX_LABEL_PARTS} parameters, not {}", self.parts.len()));
        }
        let fields = fields(m, &self.of);
        for p in &self.parts {
            if !fields.iter().any(|(n, _)| *n == p.parameter) {
                let there: Vec<&str> = fields.iter().map(|(n, _)| n.as_str()).collect();
                return Err(format!("{who}: {} has no field `{}`; its fields are: {}", self.of, p.parameter, there.join(", ")));
            }
            for (what, said) in [("prefix", &p.prefix), ("suffix", &p.suffix), ("sample", &p.sample)] {
                if said.chars().count() > MAX_TEXT || said.chars().any(char::is_control) {
                    return Err(format!("{who}: a part's `{what}` is up to {MAX_TEXT} characters on one line"));
                }
            }
            if !p.sample.is_empty() {
                return Err(format!("{who}: `sample` is a family's label's; a tag type shows what is there"));
            }
        }
        if let Some(p) = self.parts.windows(2).filter(|w| !w[0].line_break).find_map(|w| w[1].text_type.as_ref().map(|_| &w[1])) {
            return Err(format!(
                "{who}: a line has one text type, so `text_type` goes on the part that starts it, not on `{}`; give the part before it \
                 `break` to start a line there",
                p.parameter
            ));
        }
        if self.whole_unit && self.of != "window" {
            return Err(format!("{who}: `whole_unit` is of windows joined into one, not of `{}`", self.of));
        }
        if self.width.is_some_and(|w| !(MIN_WIDTH..=MAX_WIDTH).contains(&w)) {
            return Err(format!("{who}: `width` is {MIN_WIDTH} to {MAX_WIDTH} mm on paper, or null for lines as long as what they say"));
        }
        if let Some(hf) = &self.family {
            if !hf.bindings.is_empty() || hf.offset != [0.0, 0.0] {
                return Err(format!(
                    "{who}: its family reads what it tags by its parameters' names and stands where the tag does; it takes no `bindings` or \
                     `offset`"
                ));
            }
            let heading = Heading { family: self.family.clone(), ..Heading::default() };
            heading.check(&who, &[])?;
            m.check_heading_family(&heading, &who)?;
            if !hf.params.is_empty()
                && let Some(family) = self.drawn_by(m)
                && let Some(p) = family.parameters.iter().find(|p| !p.instance && hf.params.contains_key(&p.name))
            {
                return Err(format!("{who}: `{}` is a type parameter of `{}`; change it in its type, with `family`", p.name, hf.family));
            }
        }
        if !(0.0..=MAX_GAP).contains(&self.gap) {
            return Err(format!("{who}: `gap` is 0 to {MAX_GAP} mm on paper"));
        }
        if !(0.0..=MAX_HEAD).contains(&self.arrowhead_size) {
            return Err(format!("{who}: `arrowhead_size` is 0 to {MAX_HEAD} mm on paper"));
        }
        if let Some(t) = self.text_types().find(|t| !m.text_types.contains_key(*t)) {
            let there: Vec<&str> = m.text_types.keys().map(String::as_str).collect();
            return Err(format!("{who}: there's no text type `{t}` (there are: {})", there.join(", ")));
        }
        Ok(())
    }

    /// What a tag of it says of `host`: each part that has a value, its words round it, a space between two on a line; empty
    /// when none has one. A part without a value takes its words with it, and a line of such parts isn't there.
    pub fn text(&self, m: &Model, host: Guid, rooms: &Rooms) -> String {
        self.words(m, host, rooms).text
    }

    /// [`TagType::text`], and what each of its lines is lettered in.
    pub(crate) fn words(&self, m: &Model, host: Guid, rooms: &Rooms) -> Words {
        self.drawn_words(m, self.values(m, host, rooms)).unwrap_or_else(|| self.words_of(|field| self.said(m, host, field, rooms)))
    }

    /// What a tag of it says of `host`'s field `field`.
    fn said(&self, m: &Model, host: Guid, field: &str, rooms: &Rooms) -> Option<String> {
        match m.elements.get(host) {
            // As the lists of kinds name it, in the project's language.
            Some(e) if self.of == MULTI && field == "Category" => Some(m.language.word(category_word(e.category())).to_string()),
            _ => crate::schedule::field_said_with(m, host, field, rooms),
        }
    }

    /// [`TagType::words`] of what says `value` for each of its fields.
    fn words_of(&self, value: impl Fn(&str) -> Option<String>) -> Words {
        let mut lines = vec![String::new()];
        let mut types = Vec::new();
        let mut starts = true;
        for p in &self.parts {
            // A line is in the text type of the part that starts it, whether that has a value or not.
            if starts {
                types.truncate(lines.len() - 1);
                types.push(p.text_type.clone());
            }
            starts = p.line_break;
            let value = value(&p.parameter).filter(|v| !v.trim().is_empty());
            if let (Some(v), Some(line)) = (value, lines.last_mut()) {
                if !line.is_empty() {
                    line.push(' ');
                }
                line.push_str(&format!("{}{v}{}", p.prefix, p.suffix));
            }
            if p.line_break && lines.last().is_some_and(|l| !l.is_empty()) {
                lines.push(String::new());
            }
        }
        if lines.last().is_some_and(String::is_empty) {
            lines.pop();
        }
        types.truncate(lines.len());
        if types.iter().all(Option::is_none) {
            types.clear();
        }
        Words { text: lines.join("\n"), types, ..Words::default() }
    }

    /// The names of the text types it letters in.
    fn text_types(&self) -> impl Iterator<Item = &String> {
        self.text_type.iter().chain(self.parts.iter().filter_map(|p| p.text_type.as_ref()))
    }

    /// Whether text type `name` letters any of it.
    pub(crate) fn letters_in(&self, name: &str) -> bool {
        self.text_types().any(|t| t == name)
    }

    /// The family that draws its tags, where the project has it.
    pub fn drawn_by<'m>(&self, m: &'m Model) -> Option<&'m Family> {
        m.families.get(&self.family.as_ref()?.family)
    }

    /// What its family is drawn with for a tag of `host`: the family type's values; over them, for each parameter named as a
    /// field of what is tagged, what `host` says there; and over those the type's own `params`. A number a label shows that
    /// `host` has none of is `?`, never the family's own. None without a family, or one that can't be drawn.
    pub fn values(&self, m: &Model, host: Guid, rooms: &Rooms) -> Option<BTreeMap<String, Val>> {
        self.values_of(
            m,
            |field| self.said(m, host, field, rooms),
            |field| {
                let v = crate::schedule::field_value_with(m, host, field, rooms)?.1;
                // An area as its plan's label rounds it.
                match (m.elements.get(host), v.as_f64()) {
                    (Some(Element::Area(_)), Some(m2)) if field == "Area" => {
                        Some(serde_json::json!(crate::areas::rounded(m, m2 * 1e6) / 1e6))
                    }
                    _ => Some(v),
                }
            },
        )
    }

    /// [`TagType::values`] of what says `text` and holds `value` for each of its fields.
    fn values_of(
        &self,
        m: &Model,
        text: impl Fn(&str) -> Option<String>,
        value: impl Fn(&str) -> Option<serde_json::Value>,
    ) -> Option<BTreeMap<String, Val>> {
        let hf = self.family.as_ref()?;
        let family = self.drawn_by(m)?;
        let heading = Heading { family: self.family.clone(), ..Heading::default() };
        let mut values = m.heading_values(&heading, &BTreeMap::new(), "").ok()?;
        let fields = fields(m, &self.of);
        let labels: Vec<&str> = family.symbols.iter().filter_map(|y| Some(y.text.as_ref()?.value.as_str())).collect();
        let shown = |name: &str| labels.iter().any(|v| v.contains(&format!("{{{name}}}")));
        for p in family.parameters.iter().filter(|p| !hf.params.contains_key(&p.name) && fields.iter().any(|(n, _)| *n == p.name)) {
            let v = if p.kind.text() {
                Val::Text(text(&p.name).unwrap_or_default())
            } else {
                match value(&p.name) {
                    Some(v) if v.is_boolean() => Val::Number(if v == true { 1.0 } else { 0.0 }),
                    Some(v) if v.is_number() => Val::Number(v.as_f64().unwrap_or_default()),
                    _ if shown(&p.name) => Val::Text("?".into()),
                    _ => continue,
                }
            };
            // A power or an airflow is lettered in the project's units; a formula of the family's reads the number.
            let measured = match p.kind {
                crate::family::Kind::Power => Some(crate::schedule::Kind::Power),
                crate::family::Kind::Airflow => Some(crate::schedule::Kind::Airflow),
                _ => None,
            };
            if let (Some(kind), Val::Number(x)) = (measured, &v) {
                values.insert(crate::family::said_as(&p.name), Val::Text(crate::schedule::said_with_unit(m, kind, &serde_json::json!(x))));
            }
            values.insert(p.name.clone(), v);
        }
        Some(values)
    }

    /// The words of a tag its family draws with `values`; none for no family's.
    fn drawn_words(&self, m: &Model, values: Option<BTreeMap<String, Val>>) -> Option<Words> {
        let values = values?;
        Some(Words { text: self.lettered(m, &values), values, ..Words::default() })
    }

    /// What its family letters for `values`, a label a line.
    fn lettered(&self, m: &Model, values: &BTreeMap<String, Val>) -> String {
        let marks = self.drawn_by(m).and_then(|f| annotation::marks(f, values).ok()).unwrap_or_default();
        let said = marks.into_iter().filter_map(|mark| match mark {
            PaperMark::Label { text, .. } if !text.trim().is_empty() => Some(text),
            _ => None,
        });
        said.collect::<Vec<_>>().join("\n")
    }

    /// Whether its family draws a symbol with no label for `values`: a tag read by its shape, which has nothing to say and lacks
    /// nothing. Not where it draws nothing that shows, nor where it has a label, whatever that says.
    pub(crate) fn wordless(&self, m: &Model, values: &BTreeMap<String, Val>) -> bool {
        let marks = self.drawn_by(m).and_then(|f| annotation::marks(f, values).ok()).unwrap_or_default();
        let labelled = marks.iter().any(|mark| matches!(mark, PaperMark::Label { .. }));
        let shows = marks.iter().any(|mark| match mark {
            PaperMark::Line { pts, .. } => pts.iter().any(|p| Some(p) != pts.first()),
            PaperMark::Fill { shape, .. } => !shape.regions.is_empty(),
            PaperMark::Dot { .. } => true,
            PaperMark::Label { .. } => false,
        });
        shows && !labelled
    }

    /// The outline round what its family draws for `values`, from the family's origin, mm on paper, y up; none without a family,
    /// or one that draws nothing.
    pub(crate) fn family_outline(&self, m: &Model, values: &BTreeMap<String, Val>) -> Option<Vec<P2>> {
        let family = self.drawn_by(m)?;
        let mut points = Vec::new();
        for mark in annotation::marks(family, values).ok()? {
            match &mark {
                PaperMark::Line { pts, .. } => points.extend(pts),
                PaperMark::Fill { shape, .. } => points.extend(shape.regions.iter().flat_map(|r| &r.outer)),
                PaperMark::Dot { centre, radius } => {
                    let way = |k: usize| crate::model::heading(k as f64 * 15.0);
                    points.extend((0..24).map(|k| *centre + way(k) * *radius));
                }
                PaperMark::Label { .. } => points.extend(crate::render::annotation_label_corners(m, family, &mark).into_iter().flatten()),
            }
        }
        points.retain(|p| p.0.is_finite() && p.1.is_finite());
        let ring = crate::geom::hull(points);
        (ring.len() > 2).then_some(ring)
    }

    /// The text types it letters in, as they are in `m`: with the type itself, all its tags' looks come of.
    pub(crate) fn lettering<'a>(&'a self, m: &'a Model) -> impl Iterator<Item = Option<&'a crate::text::TextType>> + 'a {
        self.text_types().map(|n| m.text_types.get(n))
    }

    /// `words` with each line longer than the type's `width` going on in the next. A family's labels break their own.
    pub(crate) fn wrapped(&self, m: &Model, words: Words) -> Words {
        let Some(width) = self.width.filter(|_| self.family.is_none()) else { return words };
        let mut out = Words { own: words.own, ..Words::default() };
        for (k, line) in words.text.split('\n').enumerate() {
            let own = words.types.get(k).cloned().flatten();
            let tt = own.as_ref().or(self.text_type.as_ref()).and_then(|n| m.text_types.get(n));
            let long = |text: &str| match tt {
                Some(tt) => crate::text::layout(tt, text, &[]).width,
                None => f64::from(crate::font::width(text, SIZE as f32)) / DENSITY,
            };
            let lines = crate::render::wrap_by(line, width, long);
            if k > 0 {
                out.text.push('\n');
            }
            out.text.push_str(&lines);
            if !words.types.is_empty() {
                out.types.extend(lines.split('\n').map(|_| own.clone()));
            }
        }
        out
    }

    /// `words` laid out, its lines one under another as `align` says.
    pub(crate) fn layout(&self, m: &Model, words: &Words) -> Lettering {
        let centred = |tt: &crate::text::TextType, text: &str| {
            let mut layout = crate::text::layout(tt, text, &crate::text::styles(tt, text, false, &[]));
            crate::render::align_lines(&mut layout, self.align);
            layout
        };
        let own = self.text_type.as_ref().and_then(|n| m.text_types.get(n));
        if words.types.is_empty() {
            return own.map_or(Lettering::Drawing, |tt| Lettering::One(centred(tt, &words.text)));
        }
        let mut stack = Stack { lines: Vec::new(), width: 0.0, height: 0.0, size: 0.0 };
        // The space over each line is its own text type's, whatever stands above, so small lines under a big one are evenly spaced
        // and lines of one text type stand as they do in a layout of their own.
        let mut top = 0.0;
        let mut above = None;
        for (k, text) in words.text.split('\n').enumerate() {
            let named = words.types.get(k).and_then(Option::as_ref).and_then(|n| m.text_types.get(n)).or(own);
            let typed = named.map(|tt| (centred(tt, text), tt.color));
            let (size, width, height, pitch) = match &typed {
                Some((l, _)) => (l.size, l.width, l.height, crate::text::LINE_PITCH * l.size),
                None => {
                    let size = SIZE / DENSITY;
                    (size, f64::from(crate::font::width(text, SIZE as f32)) / DENSITY, size, PITCH / DENSITY)
                }
            };
            top += above.replace(size).map_or(0.0, |above| above + pitch - size);
            stack.lines.push(StackLine { text: text.to_string(), top, width, typed });
            stack.width = stack.width.max(width);
            stack.height = stack.height.max(top + height);
            stack.size = stack.size.max(size);
        }
        Lettering::Lines(stack)
    }

    /// From the middle of a tag of it that says `words`, laid out so, to the sides of its box, and how far a hexagon's points
    /// reach past them, mm on paper.
    pub(crate) fn half(words: &Words, laid: &Lettering) -> (f64, f64, f64) {
        let about = |w: f64, h: f64, size: f64| ((w / 2.0 + size * 0.5).max(size * 0.8), h / 2.0 + size * 0.3, size * 0.4);
        match laid {
            Lettering::One(l) => about(l.width, l.height, l.size),
            Lettering::Lines(s) => about(s.width, s.height, s.size),
            Lettering::Drawing => {
                let wide = words.text.split('\n').map(|r| f64::from(crate::font::width(r, SIZE as f32))).fold(0.0, f64::max);
                let rows = words.text.split('\n').count() - 1;
                let px = ((wide / 2.0 + 5.0).max(8.0), 8.0 + PITCH * rows as f64 / 2.0, 4.0);
                (px.0 / DENSITY, px.1 / DENSITY, px.2 / DENSITY)
            }
        }
    }

    /// Half the width and height of a tag of it that says `words`, its shape's, or as far as its family's drawing
    /// goes from its origin, mm on paper.
    pub(crate) fn size(&self, m: &Model, words: &Words) -> P2 {
        if let Some(ring) = self.family_outline(m, &words.values) {
            return ring.iter().fold(P2(0.0, 0.0), |s, p| P2(s.0.max(p.0.abs()), s.1.max(p.1.abs())));
        }
        let (w, h, out) = Self::half(words, &self.layout(m, words));
        match self.shape {
            TagShape::None | TagShape::Box => P2(w, h),
            TagShape::Hexagon => P2(w + out, h),
            TagShape::Circle => P2(w.hypot(h), w.hypot(h)),
        }
    }

    /// Its tag's own words outside the shape of a tag of it that says `words`.
    pub(crate) fn outside(&self, m: &Model, words: &Words) -> Vec<Outside> {
        if words.own.iter().all(String::is_empty) {
            return Vec::new();
        }
        let laid = self.layout(m, words);
        let base = match &laid {
            // About the middle of what a family draws, whatever its labels are lettered in.
            _ if self.family.is_some() => None,
            Lettering::One(l) => (l.lines.len() == 1).then_some(0.35 * l.size),
            Lettering::Lines(s) => (s.lines.len() == 1).then(|| s.size * if s.lines[0].typed.is_some() { 0.35 } else { 0.5 }),
            Lettering::Drawing => (!words.text.contains('\n')).then_some(0.5 * SIZE / DENSITY),
        };
        words.outside(self.text_type.as_ref().and_then(|n| m.text_types.get(n)), self.size(m, words), base)
    }

    /// How far a tag of it that says `words` reaches from its shape's middle, its own words outside the shape with it: left, up, right
    /// and down as it reads, mm on paper.
    fn reaches(&self, m: &Model, words: &Words) -> [f64; 4] {
        let half = self.size(m, words);
        self.outside(m, words)
            .iter()
            .map(Outside::frame)
            .fold([half.0, half.1, half.0, half.1], |r, b| [r[0].max(-b[0]), r[1].max(-b[1]), r[2].max(b[2]), r[3].max(b[3])])
    }

    /// Half the width and height of a tag of it that says `words`, mm on paper, as what it stands `way` from (right and up as it reads)
    /// meets it: as far as it reaches back toward that.
    fn facing(&self, m: &Model, words: &Words, way: P2) -> P2 {
        let [left, up, right, down] = self.reaches(m, words);
        let side = |w: f64, back: f64, on: f64| {
            if w > 1e-6 {
                back
            } else if w < -1e-6 {
                on
            } else {
                back.max(on)
            }
        };
        P2(side(way.0, left, right), side(way.1, down, up))
    }

    pub(crate) fn reads(&self, parameter: &str) -> bool {
        self.family.is_none() && self.parts.iter().any(|p| p.parameter == parameter)
    }
}

/// The category of kind `kind`: what is before its slash.
pub fn category_of(kind: &str) -> &str {
    kind.split_once('/').map_or(kind, |(c, _)| c)
}

/// The kind of components of families of `category`; none for families that aren't components.
pub fn component_kind(category: Category) -> Option<String> {
    if !(Category::PLACED.contains(&category) || category == Category::Casework) {
        return None;
    }
    let name = serde_json::to_value(category).ok()?;
    Some(format!("component/{}", name.as_str()?))
}

/// The fields a tag type for `of` may show, with what each holds: its kind's; for any kind, those all share and the project's parameters that some have,
/// which a tag of one that lacks them leaves out.
pub fn fields(m: &Model, of: &str) -> Vec<(String, crate::schedule::Kind)> {
    if of == keynotes::KIND {
        return keynotes::fields();
    }
    let mut out = crate::schedule::fields(m, category_of(of));
    if of == MULTI {
        let tagged = |c: &str| c != crate::tag_parts::KIND && c != keynotes::KIND && CATEGORIES.contains(&c);
        let mut add = |name: &str, kind| {
            if !out.iter().any(|(n, _)| n == name) {
                out.push((name.to_string(), kind));
            }
        };
        for (name, p) in m.parameters.iter().filter(|(_, p)| p.categories.iter().any(|c| tagged(c))) {
            add(name, crate::schedule::held(p.kind));
        }
    }
    out
}

/// One element of category `c` in words, in English: what a tag for any kind calls it.
fn category_word(c: &str) -> &str {
    match c {
        "door" => msg!("Door"),
        "window" => msg!("Window"),
        "room" => msg!("Room"),
        "area" => msg!("Area"),
        "wall" => msg!("Wall"),
        "column" => msg!("Column"),
        "structuralcolumn" => msg!("Structural Column"),
        "footing" => msg!("Footing"),
        "component" => msg!("Component"),
        "floor" => msg!("Floor"),
        "ceiling" => msg!("Ceiling"),
        "roof" => msg!("Roof"),
        "stair" => msg!("Stair"),
        "ramp" => msg!("Ramp"),
        "toposolid" => msg!("Toposolid"),
        "propertyline" => msg!("Property Line"),
        "beam" => msg!("Beam"),
        "structuralframing" => msg!("Framing"),
        "stripfooting" => msg!("Strip Footing"),
        "pipe" => msg!("Pipe"),
        "duct" => msg!("Duct"),
        "conduit" => msg!("Conduit"),
        "cabletray" => msg!("Cable Tray"),
        "wire" => msg!("Wire"),
        "downconductor" => msg!("Down Conductor"),
        "groundconductor" => msg!("Earthing Conductor"),
        "curb" => msg!("Curb"),
        "railing" => msg!("Railing"),
        "mass" => msg!("Mass"),
        "rebar" => msg!("Rebar"),
        crate::revisions::CLOUD => msg!("Revision Cloud"),
        c => c,
    }
}

/// Every kind a tag type may be for.
pub fn kinds() -> Vec<String> {
    let of = |c: &str| {
        let own = [Category::Casework].into_iter().chain(Category::PLACED).filter_map(component_kind);
        std::iter::once(c.to_string()).chain(own.filter(|_| c == "component")).collect::<Vec<_>>()
    };
    CATEGORIES.iter().flat_map(|c| of(c)).collect()
}

pub(crate) fn is_kind(kind: &str) -> bool {
    CATEGORIES.contains(&kind) || (kind.starts_with("component/") && kinds().iter().any(|k| k == kind))
}

/// Whether a tag type may be for `kind`: one that is tagged, or any of them.
fn is_types_kind(kind: &str) -> bool {
    kind == MULTI || is_kind(kind)
}

/// `parameter` alone, no words round it.
pub fn part(parameter: &str) -> LabelPart {
    LabelPart {
        parameter: parameter.to_string(),
        prefix: String::new(),
        suffix: String::new(),
        sample: String::new(),
        line_break: false,
        text_type: None,
    }
}

impl Model {
    /// Tag `t`'s type; none for one that draws as tags without a type do.
    pub fn tag_type(&self, t: &Tag) -> Option<&TagType> {
        self.tag_types.get(t.type_name.as_ref()?)
    }

    /// How a new tag of type `name` lies: as `asked`, else as the type starts one.
    pub fn new_tag_orientation(&self, name: Option<&String>, asked: Option<TagOrientation>) -> TagOrientation {
        asked.or_else(|| Some(self.tag_types.get(name?)?.orientation)).unwrap_or_default()
    }

    /// The step that takes tag `t`, moved `by` by hand, back to where its type puts it, when that is as near as a hand means
    /// it; none for a tag of no type, which has no such place.
    pub fn tag_home(&self, t: &Tag, by: P2) -> Option<P2> {
        self.tag_type(t)?;
        let home = self.tag_usual_place(t) - self.tag_place(t);
        let (_, scale, _) = self.tag_surroundings(t)?;
        (by.dist(home) <= HOME * scale).then_some(home)
    }

    /// Tag `t` as moving it alone by `by` leaves it: its words there, its leader's bend and end where they were; or, where its
    /// type puts it, as at first ([`Model::tag_home`]).
    pub fn tag_moved(&self, t: &Tag, by: P2) -> Tag {
        let mut moved = t.clone();
        let home = self.tag_home(t, by).is_some_and(|home| home.dist(by) < 1e-6);
        moved.offset = if home { None } else { Some(self.tag_place(t) + by) };
        self.settle_tag(t, &mut moved);
        moved
    }

    /// The `view` a tag of element `host` keeps to be in plan `plan`, a level for its own plan, a plan view or a detail of a plan: none in
    /// the own plan of the element's level, where a tag of no view is; else that plan.
    pub fn tag_view_in(&self, host: impl crate::ids::Key, plan: Guid) -> Option<Guid> {
        let home = self.elements.get(host).and_then(|e| self.level_of(e)).unwrap_or(plan);
        (home != plan || !matches!(self.elements.get(plan), Some(Element::Level(_)))).then_some(plan)
    }

    /// The view tag `t` is in: its own, a cloud's that it names, else the plan of the level of what it names.
    pub fn tag_view(&self, t: &Tag) -> Option<Guid> {
        t.view.or_else(|| match self.elements.get(t.host)? {
            Element::Tag(_) => None,
            Element::DetailLine(l) => Some(l.view),
            e => self.level_of(e),
        })
    }

    /// Where tag `t`'s leader ends, from the point it names, when it runs there from `from`: where it was put by hand; a cloud's
    /// nearest point; else the point itself.
    pub(crate) fn tag_leader_end(&self, t: &Tag, from: P2) -> P2 {
        let near = || {
            let anchor = self.anchor(t.host)?;
            let pts = self.cloud(t.host)?.drawn(self);
            let on = |w: &[P2]| w[0] + (w[1] - w[0]) * crate::geom::param_on_segment(anchor + from, w[0], w[1]);
            let near = pts.windows(2).map(on).min_by(|a, b| a.dist(anchor + from).total_cmp(&b.dist(anchor + from)))?;
            Some(near - anchor)
        };
        t.leader_end.or_else(near).unwrap_or(P2(0.0, 0.0))
    }

    /// How far tag `t` stands from the point it names: where it was put by hand, else where its type puts it, else where a new
    /// tag of its host goes.
    pub fn tag_place(&self, t: &Tag) -> P2 {
        t.offset.unwrap_or_else(|| self.tag_usual_place(t))
    }

    /// Where tag `t` stands from the point it names while nobody has moved it. A function of the tag, what it names, its type
    /// and its plan's scale and turn, never of what else is drawn there.
    pub fn tag_usual_place(&self, t: &Tag) -> P2 {
        let Some(ty) = self.tag_type(t) else { return self.tag_rest(t) };
        match ty.position {
            _ if self.by_part(t, ty) => self.typed_tag(t, ty, None).1,
            TagPosition::Centered => P2(0.0, 0.0),
            _ if ty.position.way().is_none() && self.cloud(t.host).is_none() => self.tag_rest(t),
            _ => self.typed_tag(t, ty, None).1,
        }
    }

    /// Whether tag `t` of type `ty` stands by a part of its element, a layer or a trim or the face it is on, not by the element: every
    /// material's, and a keynote's of a part.
    pub(crate) fn by_part(&self, t: &Tag, ty: &TagType) -> bool {
        ty.of == crate::tag_parts::KIND || t.part.is_some()
    }

    /// Work out what `tags` say and where they stand, one look at the rooms for all of them: what a plan asks next of each
    /// finds it kept.
    pub(crate) fn place_tags<'a>(&self, tags: impl IntoIterator<Item = &'a Tag>) {
        let rooms = Rooms::new(self);
        for t in tags.into_iter().filter(|t| t.type_name.is_some()) {
            if let Some(ty) = self.tag_type(t).filter(|ty| ty.family.is_some() || ty.position.way().is_some()) {
                self.typed_tag(t, ty, Some(&rooms));
            }
        }
    }

    /// What tag `t` of type `ty` says and where it stands while nobody has moved it, kept by the model
    /// ([`crate::derived::Derived::typed_tag`]).
    pub(crate) fn typed_tag(&self, t: &Tag, ty: &TagType, rooms: Option<&Rooms>) -> Arc<crate::derived::TagSpot> {
        let find = || {
            // Words of its own go by what it says, and never hide that it says nothing. A family's drawing is a shape they stand outside.
            let shaped = ty.shape != TagShape::None || ty.family.is_some();
            let said = |words: Words| {
                if words.text.is_empty() { Words { text: "?".to_string(), ..words } } else { ty.wrapped(self, t.with_own(words, shaped)) }
            };
            let keynote = ty.of == keynotes::KIND;
            // Of a keynote or a material, which are no fields of what it names.
            let told = |says: &dyn Fn(&str) -> Option<String>| {
                let drawn = ty.drawn_words(self, ty.values_of(self, says, |f| says(f).map(serde_json::Value::from)));
                said(drawn.unwrap_or_else(|| ty.words_of(says)))
            };
            if self.by_part(t, ty) {
                let material = self.tagged_material(t).map(|(name, _)| name).filter(|_| !keynote);
                let words = told(&|field| match keynote {
                    true => self.keynote_field(t, field),
                    false => self.material_field(material.as_ref()?, field),
                });
                let end = self.find_material_end(t);
                let spot = self.beside_material(t, ty, &words, end, (ty.gap, 0.0, false));
                return (words, spot, end);
            }
            let words = match rooms {
                _ if keynote => told(&|field| self.keynote_field(t, field)),
                Some(rooms) => ty.words(self, t.host, rooms),
                None => ty.words(self, t.host, &Rooms::new(self)),
            };
            let words = if keynote { words } else { said(words) };
            let spot = self.find_tag_spot(t, ty, &words);
            (words, spot, None)
        };
        // What a cloud's says is its revision's, which changes without its elements.
        if self.cloud(t.host).is_some() {
            return Arc::new(find());
        }
        let kept = self.derived.typed_tag(self, t, ty, find);
        #[cfg(test)]
        assert_eq!(*kept, find(), "a tag's kept words and place aren't those found again");
        kept
    }

    /// Where a tag like `t` of type `ty`, saying `words`, stands.
    fn find_tag_spot(&self, t: &Tag, ty: &TagType, words: &Words) -> P2 {
        self.tag_spot(t, ty, words, (ty.position, ty.gap))
    }

    /// The same, were its type to put it at `position` and `gap` mm on paper clear.
    fn tag_spot(&self, t: &Tag, ty: &TagType, words: &Words, (position, gap): (TagPosition, f64)) -> P2 {
        // Beside a cloud is past its top right corner.
        let corner = position == TagPosition::Beside && self.cloud(t.host).is_some();
        let way = position.way().or_else(|| corner.then(|| P2(1.0, 1.0).unit()));
        let (Some(way), Some((view, scale, reach))) = (way, self.tag_surroundings(t)) else {
            return if position == TagPosition::Centered { P2(0.0, 0.0) } else { self.tag_rest(t) };
        };
        // The way it reads and the way it stands, in the model: its view turned back.
        let turn = crate::render::tag_turn(self, t, view) - view;
        let right = heading(turn);
        let frame = if t.orientation == TagOrientation::Model { right } else { heading(-view) };
        let way = frame * way.0 + frame.perp() * way.1;
        let half = ty.facing(self, words, P2(way.dot(right), way.dot(right.perp())));
        if corner {
            let out = P2(reach.toward(frame), reach.toward(frame.perp())) + (half + P2(gap, gap)) * scale;
            return frame * out.0 + frame.perp() * out.1;
        }
        let d = reach.clear(way, right, half * scale, gap * scale);
        if d.is_finite() { P2(way.0 * d + 0.0, way.1 * d + 0.0) } else { self.tag_rest(t) }
    }

    /// The spots tag `t` may stand at, from the point it names, the first the best: where its type puts it; the sides of what it
    /// names and its middle; then the sides again with room for one more tag between, and for two. By something long (a wall, a run) it
    /// slides along its two sides, and stands farther off them, before it goes past the ends, where it reads as another's. None for a tag of no type.
    pub(crate) fn tag_spots(&self, t: &Tag) -> Vec<P2> {
        use TagPosition::{Above, Below, Centered, Left, Right};
        let Some(ty) = self.tag_type(t) else { return Vec::new() };
        let words = self.tag_words(t, &Rooms::new(self));
        let [_, up, _, down] = ty.reaches(self, &words);
        let step = up + down + ty.gap;
        if self.by_part(t, ty) {
            // In a column by what it names, up and down from its place; then the same on the other side.
            let end = self.typed_tag(t, ty, None).2;
            let rows = std::iter::once(0.0).chain((1..=MAX_ROWS).flat_map(|n| [-f64::from(n), f64::from(n)]));
            let at = |other: bool| rows.clone().map(move |n| (ty.gap, n * step, other));
            let place = |how| self.beside_material(t, ty, &words, end, how);
            return at(false).chain(at(true)).map(place).map(|p| P2((p.0 * 1e3).round() / 1e3, (p.1 * 1e3).round() / 1e3)).collect();
        }
        let at = |p: TagPosition, gap: f64| self.tag_spot(t, ty, &words, (p, gap));
        let mut sides = [Above, Below, Right, Left];
        let long = self.tag_length(t);
        let mut slid: Vec<P2> = Vec::new();
        if let Some(run) = long {
            sides.sort_by(|a, b| at(*a, ty.gap).length().total_cmp(&at(*b, ty.gap).length()));
            let two = [at(sides[0], ty.gap), at(sides[1], ty.gap)];
            // Never so far that its words pass the wall's end and read as the next one's.
            let room = 0.5 - self.words_along(t, ty, &words, run.unit()) / run.length();
            let slides = [0.25, -0.25, room.min(0.375), -room.min(0.375), 0.125, -0.125].into_iter().filter(|f: &f64| f.abs() <= room);
            slid = slides.flat_map(|f| two.map(|p| p + run * f)).collect();
        }
        let (across, ends) = sides.split_at(if long.is_some() { 2 } else { sides.len() });
        let row = |s: &[TagPosition], n: f64| s.iter().map(|p| at(*p, ty.gap + n * step)).collect::<Vec<P2>>();
        let mut spots = vec![self.tag_usual_place(t)];
        let mut near = row(across, 0.0);
        near.extend(slid);
        if long.is_some() {
            near.extend([1.0, 2.0].into_iter().flat_map(|n| row(across, n)));
        }
        near.extend(row(ends, 0.0));
        near.push(at(Centered, ty.gap));
        near.extend([1.0, 2.0].into_iter().flat_map(|n| row(&sides, n)));
        for p in near {
            let p = P2((p.0 * 1e3).round() / 1e3, (p.1 * 1e3).round() / 1e3);
            if spots.iter().all(|q| q.dist(p) > 1.0) {
                spots.push(p);
            }
        }
        spots
    }

    /// How far tag `t`'s words `words` reach either way from their middle along `way`, mm in the model.
    fn words_along(&self, t: &Tag, ty: &TagType, words: &Words, way: P2) -> f64 {
        let Some((view, scale, _)) = self.tag_surroundings(t) else { return 0.0 };
        let half = ty.facing(self, words, P2(0.0, 0.0)) * scale;
        let right = heading(crate::render::tag_turn(self, t, view) - view);
        half.0 * way.dot(right).abs() + half.1 * way.dot(right.perp()).abs()
    }

    /// The straight wall or run tag `t` names, from end to end in plan, where it is longer than the tag's words are wide by enough to
    /// slide along; none for anything else.
    fn tag_length(&self, t: &Tag) -> Option<P2> {
        let straight = match self.elements.get(t.host)? {
            // An elevation or a section sees it by its box there.
            _ if t.view.is_some_and(|v| self.vertical_view(v)) => false,
            Element::Wall(w) => w.arc == 0.0,
            e => e.run().is_some(),
        };
        let reach = self.tag_reach(t).filter(|_| straight)?;
        let (long, wide) = (reach.hi.0 - reach.lo.0, reach.hi.1 - reach.lo.1);
        (long.is_finite() && long > 4.0 * wide).then(|| reach.along * long)
    }

    /// Where a material tag of type `ty` that says `words` and ends its leader at `end` stands, from the point it names: off the nearer side
    /// of its element, or the `other`, `gap` mm on paper clear, and `row` mm on paper up from there; on a face, up and to the right.
    fn beside_material(
        &self,
        t: &Tag,
        ty: &TagType,
        words: &Words,
        end: Option<crate::tag_parts::End>,
        (gap, row, other): (f64, f64, bool),
    ) -> P2 {
        let (Some(end), Some(anchor)) = (end, self.tag_anchor(t)) else { return self.tag_offset(t.host) };
        let Some((view, scale)) = self.tag_scale(t) else { return end.at - anchor + P2(400.0, 400.0) };
        let turn = crate::render::tag_turn(self, t, view) - view;
        let (right, up) = (heading(turn), heading(-view).perp());
        let facing = |way: P2| ty.facing(self, words, P2(way.dot(right), way.dot(right.perp()))) * scale;
        let place = match end.off {
            Some(off) => {
                let (way, far) = if other { (off.way * -1.0, off.other) } else { (off.way, off.near) };
                let half = facing(way);
                let text = half.0 * way.dot(right).abs() + half.1 * way.dot(right.perp()).abs();
                // Along the element, up in the view or, where the words go up or down from it, across.
                let along = if way.dot(up).abs() > 0.7 { up.perp() * -1.0 } else { up };
                let step = if way.dot(up).abs() > 0.7 { row * (half.0 / half.1.max(1e-9)).max(1.0) } else { row };
                way * (far + gap.max(LEAD) * scale + text) + along * (step * scale)
            }
            None => {
                let side = if other { -1.0 } else { 1.0 };
                let half = facing(right * side + up);
                right * (side * (half.0 + LEAD * scale)) + up * (half.1 + (LEAD + row) * scale)
            }
        };
        end.at - anchor + place + P2(0.0, 0.0)
    }

    /// Where a material tag of no type stands from the point it names, and [`Model::tag_rest`] is for the rest.
    pub(crate) fn material_rest(&self, t: &Tag) -> P2 {
        let mut ty = TagType::new(crate::tag_parts::KIND);
        ty.gap = LEAD;
        let bare = Tag { offset: Some(P2(0.0, 0.0)), ..t.clone() };
        let words = self.tag_words(&bare, &Rooms::new(self));
        self.beside_material(t, &ty, &words, self.find_material_end(t), (ty.gap, 0.0, false))
    }

    /// Where the leader of tag `t` ends, from `anchor`, the point it names.
    pub(crate) fn tag_end(&self, t: &Tag, anchor: P2) -> P2 {
        // A cloud's nearest point, where nobody has put it.
        let own = || anchor + self.tag_leader_end(t, t.leader_bend.unwrap_or_else(|| self.tag_place(t)));
        if !self.tags_material(t) {
            return own();
        }
        let end = match self.tag_type(t) {
            Some(ty) => self.typed_tag(t, ty, None).2,
            None => self.find_material_end(t),
        };
        end.map_or_else(own, |end| end.at)
    }

    /// The turn and scale of the view tag `t` is in.
    fn tag_scale(&self, t: &Tag) -> Option<(f64, f64)> {
        let plan = self.tag_view(t)?;
        let view = if self.vertical_view(plan) { 0.0 } else { crate::render::view_angle(self, plan) };
        // A sheet's millimetres are the paper's.
        let scale = if matches!(self.elements.get(plan), Some(Element::Sheet(_))) { 1.0 } else { crate::graphics::scale_of(self, plan) };
        (view.is_finite() && scale.is_finite()).then_some((view, scale))
    }

    /// The turn and scale of the view tag `t` is in, and what it names as its anchor sees it there.
    fn tag_surroundings(&self, t: &Tag) -> Option<(f64, f64, Reach)> {
        if let Some(v) = t.view.filter(|v| self.vertical_view(*v)) {
            let scale = crate::graphics::scale_of(self, v);
            return scale.is_finite().then_some((0.0, scale, self.tag_reach_in(v, t)?));
        }
        let (view, scale) = self.tag_scale(t)?;
        Some((view, scale, self.tag_reach(t)?))
    }

    /// Whether a line runs from tag `t`, standing `place` from the point it names and saying `words`, to that point.
    pub(crate) fn tag_leads(&self, t: &Tag, place: P2, words: &Words) -> bool {
        if let Some(told) = t.leader {
            return told;
        }
        let Some(ty) = self.tag_type(t) else { return self.tags_material(t) };
        match ty.leader {
            TagLeader::Always => true,
            TagLeader::Never => false,
            // One bent or ended by hand is wanted.
            TagLeader::Auto if t.leader_bend.is_some() || t.leader_end.is_some() => true,
            TagLeader::Auto => {
                // Where its type puts it, it is plain what it names, and so it is right by it.
                let far = place.length();
                if t.offset.is_none() || far < 1e-6 {
                    return false;
                }
                let Some((view, scale, reach)) = self.tag_surroundings(t) else { return false };
                let right = heading(crate::render::tag_turn(self, t, view) - view);
                let half = ty.facing(self, words, P2(place.dot(right), place.dot(right.perp()))) * scale;
                let near = place.dist(self.tag_usual_place(t)) <= CLEAR * scale;
                !near && far > reach.clear(place * (1.0 / far), right, half, CLEAR * scale)
            }
        }
    }

    /// The box about what tag `t` names as section or elevation `view` sees it, from the point it names there: a door's or a window's
    /// opening, or its whole unit's; anything else's box in the model, a point for what has none.
    fn tag_reach_in(&self, view: Guid, t: &Tag) -> Option<Reach> {
        if t.note.is_some() {
            return Some(Reach { along: P2(1.0, 0.0), lo: P2(0.0, 0.0), hi: P2(0.0, 0.0) });
        }
        let (plane, anchor) = (crate::drawing_plane::DrawingPlane::of(self, view)?, self.tag_anchor(t)?);
        let e = self.elements.get(t.host)?;
        let corners: Vec<[f64; 3]> = match e {
            Element::FramingMember(mb) => mb.corners().to_vec(),
            Element::Door(_) | Element::Window(_) => (self.tag_names(t).into_iter())
                .filter_map(|id| {
                    let e = self.elements.get(id)?;
                    let (Element::Door(o) | Element::Window(o)) = e else { return None };
                    let (at, ty) = (self.opening_placement(o)?, self.opening_type(e)?);
                    let x = at.axes[0];
                    Some([(-0.5, 0.0), (0.5, 0.0), (-0.5, 1.0), (0.5, 1.0)].map(|(w, h)| {
                        let w = w * ty.width;
                        [at.origin[0] + x[0] * w, at.origin[1] + x[1] * w, at.origin[2] + h * ty.height]
                    }))
                })
                .flatten()
                .collect(),
            _ => match crate::bounds::primitive(self, self.elements.id(t.host)?) {
                crate::bounds::Bounds::Box(b) => (0..8usize).map(|k| [b[k & 1][0], b[(k >> 1) & 1][1], b[k >> 2][2]]).collect(),
                _ => Vec::new(),
            },
        };
        let level = P2(1.0, 0.0);
        let point = Reach { along: level, lo: P2(0.0, 0.0), hi: P2(0.0, 0.0) };
        Some(Reach::of(anchor, level, corners.into_iter().map(|p| plane.project(p))).unwrap_or(point))
    }

    /// The box about what tag `t` names in plan, from its anchor; none when it has no anchor.
    fn tag_reach(&self, t: &Tag) -> Option<Reach> {
        if t.note.is_some() {
            return Some(Reach { along: P2(1.0, 0.0), lo: P2(0.0, 0.0), hi: P2(0.0, 0.0) });
        }
        let host = t.host;
        let unit = self.tagged_unit(t);
        let anchor = unit.as_ref().and_then(|u| self.unit_middle(host, u)).or_else(|| self.anchor(host))?;
        let point = Reach { along: P2(1.0, 0.0), lo: P2(0.0, 0.0), hi: P2(0.0, 0.0) };
        let e = self.elements.get(host)?;
        let along = heading(self.tag_direction(host).unwrap_or(0.0));
        let strip = |half: f64, w: &crate::model::Wall| {
            let (ext, int) = crate::walls::faces(self, w);
            Reach { along, lo: P2(-half, int.min(ext)), hi: P2(half, ext.max(int)) }
        };
        let reach = match e {
            Element::Door(o) | Element::Window(o) => {
                let w = self.wall(o.host)?;
                let mut reach = strip(self.opening_type(e).map_or(0.0, |t| t.width / 2.0), w);
                if let Some(unit) = &unit {
                    reach = strip((unit.along[1] - unit.along[0]) / 2.0, w);
                    for other in unit.members.iter().filter_map(|id| self.elements.get(*id)) {
                        reach.take_in(anchor, self.opening_sweep(other, w));
                    }
                }
                reach.take_in(anchor, self.opening_sweep(e, w));
                Some(reach)
            }
            Element::Wall(w) => {
                let axis = crate::walls::Axis::of(w);
                // A curved one goes on straight only so far.
                Some(strip(if w.arc == 0.0 { axis.length() / 2.0 } else { self.thickness(w).min(axis.length() / 2.0) }, w))
            }
            Element::Column(_) | Element::StructuralColumn(_) | Element::Footing(_) => {
                Reach::of(anchor, along, self.column_finished_outline(e, None))
            }
            Element::Component(c) => {
                let family = self.families.get(&c.family)?;
                let quick = || family.conservative_bounds(&self.component_values(family, c).ok()?);
                let local = quick().or_else(|| {
                    // Its shape, made once for all like it. Mirrored already, so turned back: a box is its own mirror's but
                    // for which side is low.
                    let shape = self.derived.shape(&self.families, &self.shape_key(c), || self.component_family_pieces(c));
                    let [lo, hi] = shape.bounds()?;
                    Some(if c.mirrored { [[lo[0], -hi[1], lo[2]], [hi[0], -lo[1], hi[2]]] } else { [lo, hi] })
                });
                local.and_then(|b| {
                    let placed = self.component_placement(c);
                    let corner = |k: usize| {
                        let (y, z) = (b[(k >> 1) & 1][1], b[k >> 2][2]);
                        let q = placed.place([b[k & 1][0], if c.mirrored { -y } else { y }, z]);
                        P2(q[0], q[1])
                    };
                    Reach::of(anchor, along, (0..8).map(corner))
                })
            }
            Element::DetailLine(l) => Reach::of(anchor, along, l.curve.points()),
            Element::FramingMember(mb) => Reach::of(anchor, along, mb.corners().into_iter().map(|q| P2(q[0], q[1]))),
            Element::Beam(_) if self.member_clad(e, None) => Reach::of(anchor, along, self.beam_finished_footprint(e, None)),
            _ => e.run().and_then(|_| Reach::of(anchor, along, self.run_footprint(e))),
        };
        Some(reach.filter(|r| [r.lo.0, r.lo.1, r.hi.0, r.hi.1].iter().all(|v| v.is_finite())).unwrap_or(point))
    }

    /// The points door or window `e` in wall `w` draws in plan off the wall: what a door's leaf sweeps on the side it opens to,
    /// or what its family draws or an industrial door's equipment takes.
    fn opening_sweep(&self, e: &Element, w: &crate::model::Wall) -> Vec<P2> {
        let (Element::Door(o) | Element::Window(o)) = e else { return Vec::new() };
        if o.family.is_some() {
            return self.opening_marks(e).iter().flat_map(|(mark, ..)| mark.points()).collect();
        }
        let Some(ty) = self.opening_type(e).filter(|_| matches!(e, Element::Door(_))) else { return Vec::new() };
        if ty.operation.is_some_and(crate::model::Operation::industrial) {
            return self.opening_pieces(e).into_iter().flat_map(|p| p.outline).collect();
        }
        let (ext, int) = crate::walls::faces(self, w);
        // As the plan draws it: hung on a jamb, as long as the opening is wide, to the wall's exterior unless flipped.
        let off = if o.flip_facing { int - ty.width } else { ext + ty.width };
        vec![crate::walls::Axis::of(w).at(o.offset, off)]
    }

    /// The point tag `t` names and where its words stand; none while what it names has no place.
    pub fn tag_head(&self, t: &Tag) -> Option<(P2, P2)> {
        let anchor = self.tag_anchor(t)?;
        Some((anchor, anchor + self.tag_place(t)))
    }

    /// The point tag `t` names, where its words stand, and its leader's bend and end where it has ones of its own; empty while what
    /// it names has no place.
    pub(crate) fn tag_points(&self, t: &Tag) -> Vec<P2> {
        let Some((anchor, head)) = self.tag_head(t) else { return Vec::new() };
        // A framing callout is its line.
        if let Some([a, b]) = t.span {
            return vec![anchor, a, b];
        }
        let end = (t.leader_end.is_some() || self.tags_material(t)).then(|| self.tag_end(t, anchor));
        [anchor, head].into_iter().chain(t.leader_bend.map(|p| anchor + p)).chain(end).collect()
    }

    /// What kinds `host` is, the narrowest first: a component's family category's, then its category, then the one of them all.
    pub fn tag_kinds(&self, host: impl crate::ids::Key) -> Vec<String> {
        let Some(e) = self.elements.get(host) else { return Vec::new() };
        let own = matches!(e, Element::Component(_)).then(|| self.family_of(e).and_then(|f| component_kind(f.category))).flatten();
        let any = CATEGORIES.contains(&e.category()).then(|| MULTI.to_string());
        own.into_iter().chain([e.category().to_string()]).chain(any).collect()
    }

    /// The type a new tag of `host` takes: its kind's default, else its category's; none, a tag of no type.
    pub fn default_tag_type(&self, host: impl crate::ids::Key) -> Option<&String> {
        if self.tag_defaults.is_empty() {
            return None;
        }
        self.tag_kinds(host).iter().find_map(|k| self.tag_defaults.get(k))
    }

    /// Whether each default is a type of the project's for its kind, or its kind's category.
    pub(crate) fn check_tag_defaults(&self) -> Result<(), String> {
        for (kind, name) in &self.tag_defaults {
            let t = self.tag_types.get(name).ok_or_else(|| format!("the default tag type for {kind}, `{name}`, isn't in the project"))?;
            if !is_types_kind(kind) || (t.of != *kind && t.of != category_of(kind)) {
                return Err(format!("tag type `{name}` is for {}, so it can't be the default for {kind}", t.of));
            }
        }
        Ok(())
    }

    /// The tags of type `name`.
    pub fn tags_of_type<'a>(&'a self, name: &'a str) -> impl Iterator<Item = Id> + 'a {
        self.elements.iter().filter(move |(_, e)| matches!(e, Element::Tag(t) if t.type_name.as_deref() == Some(name))).map(|(id, _)| *id)
    }

    /// The names of the tag types a tag of what is of `kind` may take: the kind's, its category's, and those for any kind.
    pub fn tag_types_for<'a>(&'a self, kind: &'a str) -> impl Iterator<Item = &'a String> + 'a {
        let any = kind != crate::tag_parts::KIND && kind != keynotes::KIND;
        self.tag_types.iter().filter(move |(_, t)| t.of == kind || t.of == category_of(kind) || (any && t.of == MULTI)).map(|(n, _)| n)
    }

    /// Tag `t` put right after a change to its type: a tag of a type says what the type does, so it has no `label`; one
    /// that stands where its type puts it holds no offset; one of no type always holds its own.
    pub(crate) fn settle_tag(&self, before: &Tag, t: &mut Tag) {
        // Given something else to name, its words stay where they are, and its leader is to what it names now.
        if t.host != before.host
            && let (Some((_, head)), Some(now)) = (self.tag_head(before), self.tag_anchor(t))
        {
            if t.offset.is_some() && t.offset == before.offset {
                let to = head - now;
                t.offset = Some(P2((to.0 * 1e3).round() / 1e3, (to.1 * 1e3).round() / 1e3));
            }
            t.leader_bend = t.leader_bend.filter(|_| t.leader_bend != before.leader_bend);
            t.leader_end = t.leader_end.filter(|_| t.leader_end != before.leader_end);
        }
        if t.type_name.is_some() && before.type_name.is_none() {
            if t.label == before.label {
                t.label = None;
            }
            if t.offset == before.offset && t.offset == Some(self.tag_rest(t)) {
                t.offset = None;
            }
        }
        // Put somewhere by hand, it is no spot found for it.
        t.found &= t.offset.is_some() && (t.offset == before.offset || t.host != before.host);
        // Put back where it belongs, its leader is as it was at first, but for what the same change says of it.
        if t.offset.is_none() && before.offset.is_some() {
            t.leader_bend = t.leader_bend.filter(|_| t.leader_bend != before.leader_bend);
            t.leader_end = t.leader_end.filter(|_| t.leader_end != before.leader_end);
            t.leader_side = t.leader_side.filter(|_| t.leader_side != before.leader_side);
        }
        // A label is this tag's alone: given one, it leaves its type.
        if t.label.is_some() && t.label != before.label && t.type_name == before.type_name {
            t.type_name = None;
        }
        if t.type_name.is_none() && t.offset.is_none() {
            t.offset = Some(self.tag_rest(t));
        }
    }
}

/// The starter types that are their kinds' defaults, each drawing what a tag of no type draws: their names, in English, and kinds.
const STARTERS: [(&str, &str); 11] = [
    (msg!("Door Tag"), "door"),
    (msg!("Window Tag"), "window"),
    (msg!("Room Tag"), "room"),
    (msg!("Wall Tag"), "wall"),
    (msg!("Floor Tag"), "floor"),
    (msg!("Ceiling Tag"), "ceiling"),
    (msg!("Roof Tag"), "roof"),
    (msg!("Component Tag"), "component"),
    (msg!("Structural Column Tag"), "structuralcolumn"),
    (msg!("Beam Tag"), "beam"),
    (msg!("Material Tag"), crate::tag_parts::KIND),
];

/// The starter type for elements of any kind, which says what type each is: its name, in English. No kind's default.
const ANY_STARTER: &str = msg!("Multi-Category Tag");

/// The starter keynote type that says the number alone: its name, in English.
const KEYNOTE_ALONE: &str = msg!("Keynote");

/// The starter keynote type that says the note after its number: its name, in English.
const KEYNOTE_WITH_TEXT: &str = msg!("Keynote with Text");

/// The starter room types that say more than a name: their names, in English, and the fields under the name.
const ROOM_STARTERS: [(&str, &[&str]); 2] =
    [(msg!("Room Name and Area"), &["Area"]), (msg!("Room Name, Number and Area"), &["Number", "Area"])];

/// The starter window types that say a size, one tag for all the windows joined: their names, in English, and the field each says.
const UNIT_STARTERS: [(&str, &str); 2] = [(msg!("Window Size"), "Unit Size"), (msg!("Window Size, Overall"), "Unit Overall Size")];

/// The text type the starters letter a room's name in: our own lettering, as large as in the label a room without a tag has.
const ROOM_NAME_TEXT: &str = "BIMCraft Lettering 2.6mm";

/// A room's name, large, over `under`, each on a line of its own, on the middle of the room. All in our own lettering, as tags are.
fn room_label(under: &[&str]) -> TagType {
    let mut parts = vec![LabelPart { text_type: Some(ROOM_NAME_TEXT.into()), ..part("Name") }];
    for field in under {
        if let Some(over) = parts.last_mut() {
            over.line_break = true;
        }
        parts.push(part(field));
    }
    TagType { parts, position: TagPosition::Centered, ..TagType::new("room") }
}

/// Give `m` the starter types it has none of the names of, each the default of a kind that has none; their names.
pub(crate) fn load_starters(m: &mut Model) -> Vec<String> {
    let mut made = Vec::new();
    for (name, kind) in STARTERS {
        let name = m.language.word(name).to_string();
        if !m.tag_types.contains_key(&name) && m.tag_types.len() < MAX_TYPES {
            m.tag_types.insert(name.clone(), TagType::new(kind));
            made.push(name.clone());
        }
        if kind != "room" && m.tag_types.get(&name).is_some_and(|t| t.of == kind) {
            m.tag_defaults.entry(kind.to_string()).or_insert(name);
        }
    }
    for (name, under) in ROOM_STARTERS {
        let name = m.language.word(name).to_string();
        if !m.tag_types.contains_key(&name) && m.tag_types.len() < MAX_TYPES {
            m.text_types.entry(ROOM_NAME_TEXT.into()).or_insert_with(|| crate::text::TextType {
                font: crate::text::LETTERING.into(),
                size: 2.6,
                ..crate::text::TextType::default()
            });
            m.tag_types.insert(name.clone(), room_label(under));
            made.push(name);
        }
    }
    let name = m.language.word(ANY_STARTER).to_string();
    if !m.tag_types.contains_key(&name) && m.tag_types.len() < MAX_TYPES {
        m.tag_types.insert(name.clone(), TagType::new(MULTI));
        made.push(name);
    }
    for (name, field) in UNIT_STARTERS {
        let name = m.language.word(name).to_string();
        if !m.tag_types.contains_key(&name) && m.tag_types.len() < MAX_TYPES {
            m.tag_types.insert(name.clone(), TagType { parts: vec![part(field)], whole_unit: true, ..TagType::new("window") });
            made.push(name);
        }
    }
    made.extend(keynote_starters(m));
    // A room's tag takes the place of its label, so what it gets unasked says what that did.
    let name = m.language.word(ROOM_STARTERS[1].0).to_string();
    if m.tag_types.get(&name).is_some_and(|t| t.of == "room") {
        m.tag_defaults.entry("room".into()).or_insert(name);
    }
    made
}

/// The starters for keynotes `m` has none of the names of, the number alone their default where there is none; their names.
pub(crate) fn keynote_starters(m: &mut Model) -> Vec<String> {
    let mut made = Vec::new();
    let of = keynotes::KIND;
    for (name, t) in [(KEYNOTE_ALONE, TagType::new(of)), (KEYNOTE_WITH_TEXT, keynotes::with_text())] {
        let name = m.language.word(name).to_string();
        if !m.tag_types.contains_key(&name) && m.tag_types.len() < MAX_TYPES {
            m.tag_types.insert(name.clone(), t);
            made.push(name.clone());
        }
        if m.tag_types.get(&name).is_some_and(|t| t.of == of) {
            m.tag_defaults.entry(of.to_string()).or_insert(name);
        }
    }
    made
}

/// How many elements of each category have no tag in plan `plan` (its reflected ceiling plan, `ceiling`) of what it shows.
pub fn untagged(m: &Model, plan: Id, ceiling: bool) -> Vec<(&'static str, usize)> {
    let Some(level) = m.plan_level(plan).map(|l| m.guid(l)) else { return Vec::new() };
    let mut open = Vec::new();
    for c in CATEGORIES {
        let n = untagged_in(m, plan, level, ceiling, &|_, e| e.category() == c).len();
        if n > 0 {
            open.push((c, n));
        }
    }
    open
}

/// The elements `of` takes on `level` that have no tag in `plan`, which shows them: what it hides isn't tagged, as its tag would
/// hang there on nothing.
pub(crate) fn untagged_in(m: &Model, plan: impl crate::ids::Key, level: Guid, ceiling: bool, of: &dyn Fn(Id, &Element) -> bool) -> Vec<Id> {
    let tagged: std::collections::BTreeSet<Guid> = m
        .elements
        .values()
        .filter_map(|e| match e {
            Element::Tag(t) if m.annotation_in(e, plan, ceiling) && !m.tags_note(t) => Some(t),
            _ => None,
        })
        .flat_map(|t| m.tag_names(t))
        .collect();
    let open = (m.elements.iter())
        .filter(|(id, e)| {
            let here = match e {
                Element::DetailLine(l) => l.cloud.is_some() && m.annotation_in(e, plan, ceiling),
                _ => m.level_of(e) == Some(level),
            };
            here && of(**id, e) && !tagged.contains(&m.guid(**id))
        })
        .map(|(id, _)| *id);
    if ceiling {
        let look = crate::graphics::Look::of(m, plan);
        return open.filter(|id| look.shows(*id)).collect();
    }
    // A cloud is the view's own: drawn there, and not among what a plan's range finds.
    let look = crate::graphics::Look::of(m, plan);
    let (clouds, built): (Vec<Id>, Vec<Id>) = open.partition(|id| m.cloud(*id).is_some());
    let mut out: Vec<Id> = crate::render::shown_among(m, plan, built).into_iter().collect();
    out.extend(clouds.into_iter().filter(|id| look.shows(*id)));
    out.sort_unstable();
    out
}

/// `ids`, about to be tagged each with a tag of the type `named` says, with one window left of each unit that a tag names whole.
pub(crate) fn one_a_unit(m: &Model, ids: Vec<Id>, named: impl Fn(Id) -> Option<String>) -> Vec<Id> {
    let whole = |id: Id| named(id).and_then(|n| m.tag_types.get(&n)).is_some_and(|t| t.whole_unit);
    let all: std::collections::BTreeSet<Id> = ids.iter().copied().collect();
    ids.into_iter()
        .filter(|id| {
            let unit = whole(*id).then(|| m.window_unit(*id)).flatten();
            unit.is_none_or(|u| u.members.iter().find(|o| all.contains(o)) == Some(id))
        })
        .collect()
}

/// Put each tag whose type isn't for what its host has become (a component swapped for one of another family category, a
/// family given another category) on that kind's default, or on no type. What it did, said; none when nothing of the sort.
pub(crate) fn keep(s: &mut Session, before: &Model) -> Option<String> {
    let m = &s.model;
    if m.tag_types.is_empty() {
        return None;
    }
    let lost = |t: &Tag| {
        let of = &m.tag_types.get(t.type_name.as_ref()?)?.of;
        (category_of(of) != of && !m.tag_kinds(t.host).contains(of)).then(|| m.default_tag_type(t.host).cloned())
    };
    let tag = |id: Id| match m.elements.get(id) {
        // One the command itself put on a type is as it asked, and refused if that is wrong.
        Some(Element::Tag(t)) if matches!(before.elements.get(id), Some(Element::Tag(b)) if b.type_name == t.type_name) => {
            lost(t).map(|to| (id, to))
        }
        _ => None,
    };
    // What the command changed, and the tags of it; every tag when a family changed its category.
    let recast = !m.families.same_allocation(&before.families)
        && m.families.iter().any(|(n, f)| before.families.get(n).is_some_and(|b| b.category != f.category));
    let moved: std::collections::BTreeMap<Id, Option<String>> = match m.changed_since(before) {
        crate::ids::Changed::Ids(ids) if !recast => ids
            .iter()
            .filter(|id| matches!(m.elements.get(**id), Some(Element::Component(_) | Element::Tag(_))))
            .flat_map(|id| {
                let on = m.elements.guid(*id).into_iter().flat_map(|g| m.lookup().referrers(&g).collect::<Vec<_>>());
                std::iter::once(*id).chain(on).filter_map(tag).collect::<Vec<_>>()
            })
            .collect(),
        _ => m.elements.keys().filter_map(|id| tag(*id)).collect(),
    };
    if moved.is_empty() {
        return None;
    }
    let ids: Vec<String> = moved.keys().map(ToString::to_string).collect();
    let m = s.model_mut();
    for (id, to) in moved {
        let Some(Element::Tag(t)) = m.elements.get(id) else { continue };
        let place = m.tag_place(t);
        if let Some(Element::Tag(t)) = m.elements.get_mut(id) {
            if to.is_none() {
                t.offset = Some(place);
            }
            t.type_name = to;
        }
    }
    Some(format!("what tags {} name is of another kind now, so each has that kind's default type", ids.join(", ")))
}
