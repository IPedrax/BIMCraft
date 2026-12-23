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

use crate::engine::Session;
use crate::family::annotation::{self, PaperMark};
use crate::family::{Category, Family, LabelPart, MAX_LABEL_PARTS, Val};
use crate::geom::P2;
use crate::headings::{Heading, HeadingFamily};
use crate::ids::Id;
use crate::model::{Element, Guid, MAX_TEXT, Model, Tag, TagOrientation, heading};
use crate::rooms::Rooms;
use crate::sheet::DENSITY;
use crate::spots::Arrowhead;

/// The most tag types a project holds.
pub const MAX_TYPES: usize = 1000;

/// The categories whose elements can be tagged: what has a place in a plan and fields to read.
pub const CATEGORIES: [&str; 26] = [
    "door",
    "window",
    "room",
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
    "stripfooting",
    "pipe",
    "duct",
    "conduit",
    "cabletray",
    "wire",
    "downconductor",
    "groundconductor",
    "curb",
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
            "window" => TagShape::Hexagon,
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
pub(crate) const SIZE: f64 = 10.0;
pub(crate) const PITCH: f64 = 14.0;

/// The farthest a type keeps its tags from what they name, mm on paper.
pub const MAX_GAP: f64 = 100.0;

/// The gap a new type leaves, mm on paper.
const GAP: f64 = 1.5;

/// How far a moved tag may stand from what it names, or from its type's place, and have no leader yet, mm on paper.
const CLEAR: f64 = 2.0;

/// How near where its type puts it a tag dragged by hand goes back there, mm on paper.
const HOME: f64 = 1.5;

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

/// What a tag of a type says, where it stands until moved, and what its family is drawn with (empty without one).
pub(crate) type Said = (String, P2, BTreeMap<String, Val>);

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
}

impl TagType {
    /// A new type for `kind`: what a tag of it without a type draws.
    pub fn new(kind: &str) -> TagType {
        let category = category_of(kind);
        TagType {
            of: kind.to_string(),
            parts: vec![part(Tag::usual(category))],
            family: None,
            text_type: None,
            shape: TagShape::usual(category),
            background: TagBackground::Solid,
            position: TagPosition::Beside,
            gap: GAP,
            orientation: TagOrientation::Horizontal,
            leader: TagLeader::Auto,
            leader_arrowhead: no_head(),
            arrowhead_size: head_size(),
        }
    }

    /// Whether type `name` is sound in `m`.
    pub fn check(&self, m: &Model, name: &str) -> Result<(), String> {
        let who = format!("tag type `{name}`");
        if name.trim().is_empty() || name.chars().count() > MAX_TEXT || name.chars().any(char::is_control) {
            return Err(format!("a tag type's name is 1 to {MAX_TEXT} characters on one line"));
        }
        if !is_kind(&self.of) {
            return Err(format!(
                "{who}: there are no tags of `{}`; `of` is one of {}, or component/furniture and the like",
                self.of,
                CATEGORIES.join(", ")
            ));
        }
        if self.parts.is_empty() || self.parts.len() > MAX_LABEL_PARTS {
            return Err(format!("{who}: `parts` is 1 to {MAX_LABEL_PARTS} parameters, not {}", self.parts.len()));
        }
        let fields = crate::schedule::fields(m, category_of(&self.of));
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
        }
        if !(0.0..=MAX_GAP).contains(&self.gap) {
            return Err(format!("{who}: `gap` is 0 to {MAX_GAP} mm on paper"));
        }
        if !(0.0..=MAX_HEAD).contains(&self.arrowhead_size) {
            return Err(format!("{who}: `arrowhead_size` is 0 to {MAX_HEAD} mm on paper"));
        }
        if let Some(t) = &self.text_type
            && !m.text_types.contains_key(t)
        {
            let there: Vec<&str> = m.text_types.keys().map(String::as_str).collect();
            return Err(format!("{who}: there's no text type `{t}` (there are: {})", there.join(", ")));
        }
        Ok(())
    }

    /// What a tag of it says of `host`: each part that has a value, its words round it, a space between two on a line; empty
    /// when none has one. A part without a value takes its words with it, and a line of such parts isn't there.
    pub fn text(&self, m: &Model, host: Guid, rooms: &Rooms) -> String {
        let mut lines = vec![String::new()];
        for p in &self.parts {
            let value = crate::schedule::field_said_with(m, host, &p.parameter, rooms).filter(|v| !v.trim().is_empty());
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
        lines.join("\n")
    }

    /// The family that draws its tags, where the project has it.
    pub fn drawn_by<'m>(&self, m: &'m Model) -> Option<&'m Family> {
        m.families.get(&self.family.as_ref()?.family)
    }

    /// What its family is drawn with for a tag of `host`: the family type's values; over them, for each parameter named as a
    /// field of what is tagged, what `host` says there; and over those the type's own `params`. A number a label shows that
    /// `host` has none of is `?`, never the family's own. None without a family, or one that can't be drawn.
    pub fn values(&self, m: &Model, host: Guid, rooms: &Rooms) -> Option<BTreeMap<String, Val>> {
        let hf = self.family.as_ref()?;
        let family = self.drawn_by(m)?;
        let heading = Heading { family: self.family.clone(), ..Heading::default() };
        let mut values = m.heading_values(&heading, &BTreeMap::new(), "").ok()?;
        let fields = crate::schedule::fields(m, category_of(&self.of));
        let labels: Vec<&str> = family.symbols.iter().filter_map(|y| Some(y.text.as_ref()?.value.as_str())).collect();
        let shown = |name: &str| labels.iter().any(|v| v.contains(&format!("{{{name}}}")));
        for p in family.parameters.iter().filter(|p| !hf.params.contains_key(&p.name) && fields.iter().any(|(n, _)| *n == p.name)) {
            let v = if p.kind.text() {
                Val::Text(crate::schedule::field_text_with(m, host, &p.name, rooms).unwrap_or_default())
            } else {
                match crate::schedule::field_value_with(m, host, &p.name, rooms) {
                    Some((_, v)) if v.is_boolean() => Val::Number(if v == true { 1.0 } else { 0.0 }),
                    Some((_, v)) if v.is_number() => Val::Number(v.as_f64().unwrap_or_default()),
                    _ if shown(&p.name) => Val::Text("?".into()),
                    _ => continue,
                }
            };
            values.insert(p.name.clone(), v);
        }
        Some(values)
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

    /// The outline round what its family draws for `values`, from the family's origin, mm on paper, y up; none without a family,
    /// or one that draws nothing.
    pub(crate) fn family_outline(&self, m: &Model, values: &BTreeMap<String, Val>) -> Option<Vec<P2>> {
        let family = self.drawn_by(m)?;
        let mut points = Vec::new();
        for mark in annotation::marks(family, values).ok()? {
            match &mark {
                PaperMark::Line { pts, .. } => points.extend(pts),
                PaperMark::Fill { rings, .. } => points.extend(rings.iter().flatten()),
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

    /// `text` laid out in its text type, a line's words centred; none when it is lettered as a tag of no type is.
    pub(crate) fn layout(&self, m: &Model, text: &str) -> Option<crate::text::Layout> {
        let tt = m.text_types.get(self.text_type.as_ref()?)?;
        let mut layout = crate::text::layout(tt, text, &crate::text::styles(tt, text, false, &[]));
        crate::render::align_lines(&mut layout, crate::family::Align::Center);
        Some(layout)
    }

    /// From the middle of a tag of it that says `text`, laid out so, to the sides of its box, and how far a hexagon's points
    /// reach past them, mm on paper.
    pub(crate) fn half(&self, m: &Model, text: &str, layout: Option<&crate::text::Layout>) -> (f64, f64, f64) {
        match (layout, self.text_type.as_ref().and_then(|n| m.text_types.get(n))) {
            (Some(l), Some(tt)) => ((l.width / 2.0 + tt.size * 0.5).max(tt.size * 0.8), l.height / 2.0 + tt.size * 0.3, tt.size * 0.4),
            _ => {
                let wide = text.split('\n').map(|r| f64::from(crate::font::width(r, SIZE as f32))).fold(0.0, f64::max);
                let rows = text.split('\n').count() - 1;
                let px = ((wide / 2.0 + 5.0).max(8.0), 8.0 + PITCH * rows as f64 / 2.0, 4.0);
                (px.0 / DENSITY, px.1 / DENSITY, px.2 / DENSITY)
            }
        }
    }

    /// Half the width and height of a tag of it that says `text`, its shape's, or as far as its family's drawing for `values`
    /// goes from its origin, mm on paper.
    fn size(&self, m: &Model, (text, values): (&str, &BTreeMap<String, Val>)) -> P2 {
        if let Some(ring) = self.family_outline(m, values) {
            return ring.iter().fold(P2(0.0, 0.0), |s, p| P2(s.0.max(p.0.abs()), s.1.max(p.1.abs())));
        }
        let (w, h, out) = self.half(m, text, self.layout(m, text).as_ref());
        match self.shape {
            TagShape::None | TagShape::Box => P2(w, h),
            TagShape::Hexagon => P2(w + out, h),
            TagShape::Circle => P2(w.hypot(h), w.hypot(h)),
        }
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
fn component_kind(category: Category) -> Option<String> {
    if !(Category::PLACED.contains(&category) || category == Category::Casework) {
        return None;
    }
    let name = serde_json::to_value(category).ok()?;
    Some(format!("component/{}", name.as_str()?))
}

/// Every kind a tag type may be for.
pub fn kinds() -> Vec<String> {
    let of = |c: &str| {
        let own = [Category::Casework].into_iter().chain(Category::PLACED).filter_map(component_kind);
        std::iter::once(c.to_string()).chain(own.filter(|_| c == "component")).collect::<Vec<_>>()
    };
    CATEGORIES.iter().flat_map(|c| of(c)).collect()
}

fn is_kind(kind: &str) -> bool {
    CATEGORIES.contains(&kind) || (kind.starts_with("component/") && kinds().iter().any(|k| k == kind))
}

/// `parameter` alone, no words round it.
pub fn part(parameter: &str) -> LabelPart {
    LabelPart { parameter: parameter.to_string(), prefix: String::new(), suffix: String::new(), sample: String::new(), line_break: false }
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
        let Some(ty) = self.tag_type(t) else { return self.tag_offset(t.host) };
        match ty.position {
            TagPosition::Centered => P2(0.0, 0.0),
            _ if ty.position.way().is_none() && self.cloud(t.host).is_none() => self.tag_offset(t.host),
            _ => self.typed_tag(t, ty, None).1,
        }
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
    pub(crate) fn typed_tag(&self, t: &Tag, ty: &TagType, rooms: Option<&Rooms>) -> Arc<Said> {
        let find = || match rooms {
            Some(rooms) => self.find_tag_said(t, ty, rooms),
            None => self.find_tag_said(t, ty, &Rooms::new(self)),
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

    /// [`Model::typed_tag`] found.
    fn find_tag_said(&self, t: &Tag, ty: &TagType, rooms: &Rooms) -> Said {
        let values = ty.values(self, t.host, rooms);
        let text = values.as_ref().map_or_else(|| ty.text(self, t.host, rooms), |v| ty.lettered(self, v));
        let text = if text.is_empty() { "?".to_string() } else { text };
        let values = values.unwrap_or_default();
        let spot = self.find_tag_spot(t, ty, (&text, &values));
        (text, spot, values)
    }

    /// Where a tag like `t` of type `ty`, saying `text`, stands.
    fn find_tag_spot(&self, t: &Tag, ty: &TagType, said: (&str, &BTreeMap<String, Val>)) -> P2 {
        // Beside a cloud is past its top right corner.
        let corner = self.cloud(t.host).is_some();
        let way = ty.position.way().or_else(|| (corner && ty.position == TagPosition::Beside).then(|| P2(1.0, 1.0).unit()));
        let (Some(way), Some((view, scale, reach))) = (way, self.tag_surroundings(t)) else {
            return if ty.position == TagPosition::Centered { P2(0.0, 0.0) } else { self.tag_offset(t.host) };
        };
        let words = ty.size(self, said);
        // The way it reads and the way it stands, in the model: its view turned back.
        let turn = crate::render::tag_turn(self, t, view) - view;
        let right = heading(turn);
        let frame = if t.orientation == TagOrientation::Model { right } else { heading(-view) };
        let way = frame * way.0 + frame.perp() * way.1;
        if corner && ty.position == TagPosition::Beside {
            let out = P2(reach.toward(frame), reach.toward(frame.perp())) + (words + P2(ty.gap, ty.gap)) * scale;
            return frame * out.0 + frame.perp() * out.1;
        }
        let d = reach.clear(way, right, words * scale, ty.gap * scale);
        if d.is_finite() { P2(way.0 * d + 0.0, way.1 * d + 0.0) } else { self.tag_offset(t.host) }
    }

    /// The turn and scale of the plan tag `t` is in, and what it names as its anchor sees it.
    fn tag_surroundings(&self, t: &Tag) -> Option<(f64, f64, Reach)> {
        let plan = self.tag_view(t)?;
        let view = crate::render::view_angle(self, plan);
        // A sheet's millimetres are the paper's.
        let scale = if matches!(self.elements.get(plan), Some(Element::Sheet(_))) { 1.0 } else { crate::graphics::scale_of(self, plan) };
        (view.is_finite() && scale.is_finite()).then_some(())?;
        Some((view, scale, self.tag_reach(t.host)?))
    }

    /// Whether a line runs from tag `t`, standing `place` from the point it names and saying `text`, to that point.
    pub(crate) fn tag_leads(&self, t: &Tag, place: P2, text: &str) -> bool {
        if let Some(told) = t.leader {
            return told;
        }
        let Some(ty) = self.tag_type(t) else { return false };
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
                let said = self.typed_tag(t, ty, None);
                let half = ty.size(self, (text, &said.2)) * scale;
                let near = place.dist(self.tag_usual_place(t)) <= CLEAR * scale;
                !near && far > reach.clear(place * (1.0 / far), right, half, CLEAR * scale)
            }
        }
    }

    /// The box about what `host` is in plan, from its anchor; none when it has no anchor.
    fn tag_reach(&self, host: Guid) -> Option<Reach> {
        let anchor = self.anchor(host)?;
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
                reach.take_in(anchor, self.opening_sweep(e, w));
                Some(reach)
            }
            Element::Wall(w) => {
                let axis = crate::walls::Axis::of(w);
                // A curved one goes on straight only so far.
                Some(strip(if w.arc == 0.0 { axis.length() / 2.0 } else { self.thickness(w).min(axis.length() / 2.0) }, w))
            }
            Element::Column(_) | Element::StructuralColumn(_) | Element::Footing(_) => Reach::of(anchor, along, self.column_outline(e)),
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
            _ => self.run_geom(e).and_then(|g| Reach::of(anchor, along, g.footprint())),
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
        let anchor = self.anchor(t.host)?;
        Some((anchor, anchor + self.tag_place(t)))
    }

    /// The point tag `t` names, where its words stand, and its leader's bend and end where it has ones of its own; empty while what
    /// it names has no place.
    pub(crate) fn tag_points(&self, t: &Tag) -> Vec<P2> {
        let Some((anchor, head)) = self.tag_head(t) else { return Vec::new() };
        [anchor, head].into_iter().chain([t.leader_bend, t.leader_end].into_iter().flatten().map(|p| anchor + p)).collect()
    }

    /// What kinds `host` is, the narrowest first: a component's family category's, then its category.
    pub fn tag_kinds(&self, host: impl crate::ids::Key) -> Vec<String> {
        let Some(e) = self.elements.get(host) else { return Vec::new() };
        let own = matches!(e, Element::Component(_)).then(|| self.family_of(e).and_then(|f| component_kind(f.category))).flatten();
        own.into_iter().chain([e.category().to_string()]).collect()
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
            if !is_kind(kind) || (t.of != *kind && t.of != category_of(kind)) {
                return Err(format!("tag type `{name}` is for {}, so it can't be the default for {kind}", t.of));
            }
        }
        Ok(())
    }

    /// The tags of type `name`.
    pub fn tags_of_type<'a>(&'a self, name: &'a str) -> impl Iterator<Item = Id> + 'a {
        self.elements.iter().filter(move |(_, e)| matches!(e, Element::Tag(t) if t.type_name.as_deref() == Some(name))).map(|(id, _)| *id)
    }

    /// The names of the tag types a tag of what is of `kind` may take: the kind's, and its category's.
    pub fn tag_types_for<'a>(&'a self, kind: &'a str) -> impl Iterator<Item = &'a String> + 'a {
        self.tag_types.iter().filter(move |(_, t)| t.of == kind || t.of == category_of(kind)).map(|(n, _)| n)
    }

    /// Tag `t` put right after a change to its type: a tag of a type says what the type does, so it has no `label`; one
    /// that stands where its type puts it holds no offset; one of no type always holds its own.
    pub(crate) fn settle_tag(&self, before: &Tag, t: &mut Tag) {
        if t.type_name.is_some() && before.type_name.is_none() {
            if t.label == before.label {
                t.label = None;
            }
            if t.offset == before.offset && t.offset == Some(self.tag_offset(t.host)) {
                t.offset = None;
            }
        }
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
            t.offset = Some(self.tag_offset(t.host));
        }
    }
}

/// The starter types, each drawing what a tag of no type draws: their names, in English, and kinds.
const STARTERS: [(&str, &str); 10] = [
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
];

/// Give `m` the starter types it has none of the names of, each the default of a kind that has none; their names.
pub(crate) fn load_starters(m: &mut Model) -> Vec<String> {
    let mut made = Vec::new();
    for (name, kind) in STARTERS {
        let name = m.language.word(name).to_string();
        if !m.tag_types.contains_key(&name) && m.tag_types.len() < MAX_TYPES {
            m.tag_types.insert(name.clone(), TagType::new(kind));
            made.push(name.clone());
        }
        if m.tag_types.get(&name).is_some_and(|t| t.of == kind) {
            m.tag_defaults.entry(kind.to_string()).or_insert(name);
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
            Element::Tag(t) if m.annotation_in(e, plan, ceiling) => Some(t.host),
            _ => None,
        })
        .collect();
    let look = crate::graphics::Look::of(m, level);
    m.elements
        .iter()
        .filter(|(id, e)| {
            let here = match e {
                Element::DetailLine(l) => l.cloud.is_some() && m.annotation_in(e, plan, ceiling),
                _ => m.level_of(e) == Some(level),
            };
            here && of(**id, e) && !tagged.contains(&m.guid(**id)) && look.shows(**id)
        })
        .map(|(id, _)| *id)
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
