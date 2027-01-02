//! Line patterns, line styles and detail lines, as Revit's Manage > Additional Settings and Annotate > Detail Line.
//!
//! A [`LinePattern`] is a sequence of graphic segments in millimetres of paper, so it reads the same at any scale; a [`LineStyle`]
//! is a pen, a colour and a pattern (or none, solid); a [`DetailLine`] is a line drawn in one view, in a style. Both are
//! entries of the project's library: a style names its pattern, a line its style, and a file holds their GUIDs.

use bimcraft_i18n::msg;

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::curves::Curve;
use crate::ids::Guid;
use crate::language::Language;
use crate::pen::{MAX_PEN, Pen};
use crate::revisions::{CloudArc, RevisionRef};

/// A piece of a line pattern. Lengths, spacing, amplitude and text size are millimetres on paper.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase", deny_unknown_fields)]
pub enum Segment {
    Dash(f64),
    Space(f64),
    Dot,
    /// A dot centered in a segment of this length; its diameter is the pen width.
    #[serde(rename = "dot_length")]
    DotLength(f64),
    Offset {
        length: f64,
        count: u8,
        distance: f64,
    },
    /// Frequency is the number of cycles over this segment's full length.
    Wave {
        length: f64,
        frequency: f64,
        amplitude: f64,
    },
    Zigzag {
        length: f64,
        frequency: f64,
        amplitude: f64,
    },
    Text {
        length: f64,
        size: f64,
        text: String,
    },
}

/// A repeating, freely ordered sequence of graphic segments along an unchanged centerline.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct LinePattern(pub Vec<Segment>);

/// What a line with no pattern is: not an entry, a name no pattern may take.
pub const SOLID: &str = "Solid";
/// The starter line pattern of what is hidden, or over a plan's cut plane.
pub const HIDDEN_PATTERN: &str = msg!("Hidden");

/// The most segments a pattern has, and the shortest and the longest one, mm on paper.
pub const MAX_SEGMENTS: usize = 32;
pub const MIN_SEGMENT: f64 = 0.05;
pub const MAX_SEGMENT: f64 = 100.0;

/// How long a dot draws, mm on paper: next to nothing, its round ends make it a dot as wide as the line.
const DOT: f64 = 0.01;

/// A pattern's repeat shorter than this, px, draws solid: dashes too small to see, and too many to draw.
const SMALLEST_REPEAT: f32 = 2.0;

impl LinePattern {
    /// Validate lengths and the bounded parameters of each segment in one place.
    pub fn check(&self, name: &str) -> Result<(), String> {
        let who = format!("line pattern `{name}`");
        if !(1..=MAX_SEGMENTS).contains(&self.0.len()) {
            return Err(format!("{who}: a pattern needs 1 to {MAX_SEGMENTS} segments"));
        }
        for (i, s) in self.0.iter().enumerate() {
            let valid = |v: f64| v.is_finite() && (MIN_SEGMENT..=MAX_SEGMENT).contains(&v);
            if !matches!(s, Segment::Dot) && !valid(s.length()) {
                return Err(format!(
                    "{who}: segment {} is {} mm; a segment is {MIN_SEGMENT} to {MAX_SEGMENT} mm on paper",
                    i + 1,
                    s.length()
                ));
            }
            let bad = match s {
                Segment::Offset { count, distance, .. } => !(2..=9).contains(count) || !valid(*distance),
                Segment::Wave { frequency, amplitude, .. } | Segment::Zigzag { frequency, amplitude, .. } => {
                    !(frequency.is_finite() && (0.1..=100.0).contains(frequency) && valid(*amplitude))
                }
                Segment::Text { size, text, .. } => {
                    !valid(*size) || text.trim().is_empty() || text.chars().count() > 256 || text.chars().any(char::is_control)
                }
                _ => false,
            };
            if bad {
                return Err(format!(
                    "{who}: segment {}: offsets need 2–9 lines and positive spacing; waves need 0.1–100 cycles and positive amplitude; text needs 1–256 characters on one line and a size of {MIN_SEGMENT}–{MAX_SEGMENT} mm",
                    i + 1
                ));
            }
        }
        Ok(())
    }

    /// Whether the native dash renderer can draw this unchanged (including legacy dots).
    pub fn is_dash(&self) -> bool {
        !self.0.is_empty()
            && self.0.len().is_multiple_of(2)
            && self.0.iter().enumerate().all(|(i, s)| matches!((i % 2, s), (0, Segment::Dash(_) | Segment::Dot) | (1, Segment::Space(_))))
    }

    /// Its on and off lengths, px, where a mm of paper is `px_per_mm` pixels: none when its repeat is too small to see, so
    /// it draws solid.
    pub fn dash(&self, px_per_mm: f32) -> Option<Vec<f32>> {
        if !self.is_dash() {
            return None;
        }
        let px: Vec<f32> = self
            .0
            .iter()
            .map(|s| match s {
                Segment::Dash(l) | Segment::Space(l) => *l as f32 * px_per_mm,
                _ => DOT as f32 * px_per_mm,
            })
            .collect();
        let repeat: f32 = px.iter().sum();
        (repeat.is_finite() && repeat >= SMALLEST_REPEAT).then_some(px)
    }
}

impl Segment {
    /// The centerline distance reserved for this segment, mm on paper.
    pub fn length(&self) -> f64 {
        match self {
            Self::Dash(l) | Self::Space(l) | Self::DotLength(l) => *l,
            Self::Dot => DOT,
            Self::Offset { length, .. } | Self::Wave { length, .. } | Self::Zigzag { length, .. } | Self::Text { length, .. } => *length,
        }
    }
}

pub mod make;
mod pattern;

/// How the open ends of a line are finished on plans, sections, SVG and PDF.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LineCap {
    #[default]
    Round,
    Square,
    Butt,
    Diamond,
}

impl LineCap {
    pub const ALL: [LineCap; 4] = [LineCap::Round, LineCap::Square, LineCap::Butt, LineCap::Diamond];

    pub fn is_default(&self) -> bool {
        *self == LineCap::Round
    }

    pub fn label(self) -> &'static str {
        match self {
            LineCap::Round => msg!("Round"),
            LineCap::Square => msg!("Square"),
            LineCap::Butt => msg!("Butt"),
            LineCap::Diamond => msg!("Diamond"),
        }
    }

    pub fn parse(s: &str) -> Option<LineCap> {
        match s.trim().to_ascii_lowercase().as_str() {
            "round" => Some(LineCap::Round),
            "square" => Some(LineCap::Square),
            "butt" => Some(LineCap::Butt),
            "diamond" => Some(LineCap::Diamond),
            _ => None,
        }
    }
}

/// A line style: the pen it draws in, its colour, its pattern by name (none, solid), and how its open ends cap.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LineStyle {
    pub pen: Pen,
    #[serde(default)]
    pub color: [u8; 3],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pattern: Option<String>,
    #[serde(default, skip_serializing_if = "LineCap::is_default")]
    pub cap: LineCap,
}

impl LineStyle {
    /// An error saying what to fix, unless its pen is one and its pattern is one of `patterns`.
    pub fn check(&self, name: &str, patterns: &BTreeMap<String, LinePattern>) -> Result<(), String> {
        let who = format!("line style `{name}`");
        if !self.pen.is_valid() {
            return Err(format!("{who}: a line weight is a pen, 0 (a hairline) to {MAX_PEN}, not {}", self.pen.0));
        }
        if let Some(p) = &self.pattern
            && !patterns.contains_key(p)
        {
            let there: Vec<&str> = patterns.keys().map(String::as_str).collect();
            return Err(format!("{who}: there's no line pattern `{p}` (there are: {SOLID}, {})", there.join(", ")));
        }
        Ok(())
    }
}

/// The line patterns a project starts with, named in `language`: our own lengths, mm on paper.
pub fn patterns(language: Language) -> BTreeMap<String, LinePattern> {
    use Segment::{Dash as D, Dot, Space as S};
    let mut patterns: BTreeMap<String, LinePattern> = [
        (msg!("Dash"), vec![D(3.0), S(1.5)]),
        (msg!("Long Dash"), vec![D(8.0), S(2.0)]),
        (msg!("Dot"), vec![Dot, S(1.0)]),
        (msg!("Dash Dot"), vec![D(5.0), S(1.5), Dot, S(1.5)]),
        (HIDDEN_PATTERN, vec![D(1.5), S(1.0)]),
        (msg!("Centre"), vec![D(10.0), S(1.5), D(2.0), S(1.5)]),
    ]
    .into_iter()
    .map(|(n, s)| (language.word(n).to_string(), LinePattern(s)))
    .collect();
    patterns.extend(grid_patterns(language));
    patterns
}

/// The line patterns a family's template starts it with, named in `language`: a project's starter patterns less those its
/// grid types are drawn in. Its subcategories' Object Styles pick among them.
pub fn family_patterns(language: Language) -> BTreeMap<String, LinePattern> {
    let grid = grid_patterns(language);
    patterns(language).into_iter().filter(|(n, _)| !grid.contains_key(n)).collect()
}

/// The line patterns the starter grid types are drawn in, named in `language`: the standards they follow describe one
/// reading each, mm on paper.
pub fn grid_patterns(language: Language) -> BTreeMap<String, LinePattern> {
    use Segment::{Dash as D, Dot, Space as S};
    [
        (msg!("Grid - ISO Dash Dot"), vec![D(12.7), S(3.2), Dot, S(3.2)]),
        (msg!("Grid - DIN Dash Dot"), vec![D(20.0), S(4.0), Dot, S(4.0)]),
        (msg!("Grid - ASME Chain"), vec![D(20.0), S(3.0), D(5.0), S(3.0)]),
        (msg!("Grid - Architectural Chain"), vec![D(15.0), S(2.0), D(2.0), S(2.0), D(2.0), S(2.0)]),
        (msg!("Grid - Compact Dash Dot"), vec![D(6.0), S(1.5), Dot, S(1.5)]),
    ]
    .into_iter()
    .map(|(n, s)| (language.word(n).to_string(), LinePattern(s)))
    .collect()
}

pub fn default_patterns() -> BTreeMap<String, LinePattern> {
    patterns(Language::English)
}

/// The style a detail line is drawn in unless told another, the first of a project's styles: in English.
pub const THIN: &str = msg!("Thin Lines");
/// The styles a stair's plan draws what shows of it and what is hidden in, unless its type names others: in English.
pub const MEDIUM: &str = msg!("Medium Lines");
pub const HIDDEN: &str = msg!("Hidden Lines");

/// The line styles a project starts with, named in `language`, black: a hairline, thin, medium and wide lines in the pens
/// of fine lines, of what's seen and of what's cut, and hidden, centre and overhead lines.
pub fn styles(language: Language) -> BTreeMap<String, LineStyle> {
    let pattern = |n: &str| Some(language.word(n).to_string());
    let style = |pen, pattern| LineStyle { pen, color: [0, 0, 0], pattern, cap: LineCap::Round };
    [
        (msg!("Hairline"), style(Pen::HAIRLINE, None)),
        (THIN, style(Pen::FINE, None)),
        (MEDIUM, style(Pen::PROJECTION, None)),
        (msg!("Wide Lines"), style(Pen::CUT, None)),
        (HIDDEN, style(Pen(2), pattern("Hidden"))),
        (msg!("Centre Lines"), style(Pen(2), pattern("Centre"))),
        (msg!("Overhead Lines"), style(Pen(2), pattern("Dash"))),
    ]
    .into_iter()
    .map(|(n, s)| (language.word(n).to_string(), s))
    .collect()
}

pub fn default_styles() -> BTreeMap<String, LineStyle> {
    styles(Language::English)
}

/// The style a detail line is drawn in unless told another, of `styles` in `language`: Thin Lines by the name the language
/// gives it, else by its English name (the styles of a file from before they were named in a language), else whichever is a
/// thin black solid line, else the first.
pub fn default_style(styles: &BTreeMap<String, LineStyle>, language: Language) -> Option<&String> {
    let thin = LineStyle { pen: Pen::FINE, color: [0, 0, 0], pattern: None, cap: LineCap::Round };
    [language.word(THIN), THIN]
        .into_iter()
        .find_map(|n| styles.get_key_value(n).map(|(k, _)| k))
        .or_else(|| styles.iter().find(|(_, s)| **s == thin).map(|(k, _)| k))
        .or_else(|| styles.keys().next())
}

/// A detail line: a line drawn in one view (a level's plan, a section, an elevation or a sheet), in the view's own terms
/// (plan mm, along and up, or paper mm), in line style `style`. It is any [`Curve`]: a line, an arc, a polyline through
/// points (round to the first again where closed), a circle, an ellipse or a spline. In a file it's one flat object: its
/// view, its style and its curve's fields.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "RawDetailLine", into = "RawDetailLine")]
pub struct DetailLine {
    pub view: Guid,
    /// In its plan's reflected ceiling plan rather than its floor plan.
    pub ceiling: bool,
    pub curve: Curve,
    pub style: String,
    /// Revit's Insulation: drawn as batt insulation this wide (mm in the view's terms) along its curve, instead of a line.
    pub insulation: Option<f64>,
    /// Revit's Center Mark Visible: a small cross drawn at the centre of each of its arcs, its circle or its ellipse.
    pub centre_mark: bool,
    /// Revit's Revision Cloud: drawn as scallops this long along its curve, outward round a loop.
    pub cloud: Option<CloudArc>,
    /// A revision cloud's revision, one of the project's list ([`crate::revisions`]).
    pub revision: Option<RevisionRef>,
    /// A revision cloud's Mark and Comments.
    pub mark: String,
    pub comments: String,
    /// Its place in its view's draw order among detail elements (`arrange`): higher draws over lower; 0, as placed.
    pub order: i32,
}

crate::curve_struct! {
    /// A detail line as a file holds it.
    RawDetailLine {
        view: Guid,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        ceiling: bool,
        style: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        insulation: Option<f64>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        centre_mark: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        cloud: Option<CloudArc>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        revision: Option<RevisionRef>,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        mark: String,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        comments: String,
        #[serde(default, skip_serializing_if = "crate::model::is_zero_order")]
        order: i32,
    }
}

impl TryFrom<RawDetailLine> for DetailLine {
    type Error = String;
    fn try_from(r: RawDetailLine) -> Result<DetailLine, String> {
        Ok(DetailLine {
            curve: r.fields().curve()?,
            view: r.view,
            ceiling: r.ceiling,
            style: r.style,
            insulation: r.insulation,
            centre_mark: r.centre_mark,
            cloud: r.cloud,
            // Only a cloud has these: a line that is a cloud no more leaves its revision and its words.
            revision: r.revision.filter(|_| r.cloud.is_some()),
            mark: if r.cloud.is_some() { r.mark } else { String::new() },
            comments: if r.cloud.is_some() { r.comments } else { String::new() },
            order: r.order,
        })
    }
}

impl From<DetailLine> for RawDetailLine {
    fn from(l: DetailLine) -> RawDetailLine {
        let mut r = RawDetailLine {
            view: l.view,
            ceiling: l.ceiling,
            style: l.style,
            insulation: l.insulation,
            centre_mark: l.centre_mark,
            cloud: l.cloud,
            revision: l.revision,
            order: l.order,
            mark: l.mark,
            comments: l.comments,
            ..RawDetailLine::default()
        };
        r.set(&l.curve);
        r
    }
}

/// The widest insulation, mm.
pub const MAX_INSULATION: f64 = 10_000.0;

/// How far apart a batt's loops are, for each mm of its width: Revit's Insulation Bulge to Width Ratio of 2.
pub const BULGE: f64 = 0.5;

impl DetailLine {
    /// An error saying what to fix, unless its curve is one (see [`Curve::check`]) and its insulation, if any, a width.
    pub fn check(&self, who: &str) -> Result<(), String> {
        self.curve.check(who)?;
        match self.insulation {
            Some(w) if !(w.is_finite() && w > crate::model::TOL && w <= MAX_INSULATION) => {
                Err(format!("{who}: its insulation is {w} mm wide; it's more than 1 mm and at most {MAX_INSULATION}"))
            }
            _ => Ok(()),
        }?;
        match self.cloud {
            Some(CloudArc::View(a)) if !(a.is_finite() && a > crate::model::TOL && a <= MAX_INSULATION) => {
                Err(format!("{who}: its cloud's arcs are {a} mm long; they're more than 1 mm and at most {MAX_INSULATION}"))
            }
            // Two ways to draw one line: the insulation would win and the cloud go unseen.
            Some(_) if self.insulation.is_some() => Err(format!("{who}: it is insulation or a revision cloud, not both")),
            _ => Ok(()),
        }
    }

    /// The points it's drawn through: its curve's, batt insulation's loops along it, `width` across, or a revision
    /// cloud's scallops, as long as `m` says where it doesn't.
    pub fn drawn(&self, m: &crate::model::Model) -> Vec<crate::geom::P2> {
        match (self.insulation, m.cloud_arc_of(self)) {
            (Some(w), _) => batt(&self.curve, w),
            (None, Some(a)) => cloud(&self.curve, a),
            (None, None) => self.curve.points(),
        }
    }
}

/// How far each scallop of a cloud turns, degrees.
const SCALLOP: f64 = 150.0;

/// A revision cloud along `c`: arcs about `arc` long end to end, each bulging out (round a loop, away from inside it; along
/// an open line, to its left), as Revit draws one.
pub fn cloud(c: &Curve, arc: f64) -> Vec<crate::geom::P2> {
    let Some(walk) = Walk::of(c) else { return c.points() };
    if arc.is_nan() || arc <= 0.0 {
        return walk.pts;
    }
    let closed = c.is_closed();
    // Round a loop drawn counter-clockwise, outside is to the right: an arc turning left from one point to the next bulges
    // that way.
    let sweep = match closed {
        true if crate::geom::area(&walk.pts) < 0.0 => -SCALLOP,
        true => SCALLOP,
        false => -SCALLOP,
    };
    // Where its way turns sharply (a rectangle's corners) a scallop ends, so none cuts across a corner; a curve with more
    // corners than the cap below allows is scalloped evenly instead.
    let (min, most) = (if closed { 3 } else { 1 }, crate::curves::MAX_DRAWN / SCALLOP_POINTS);
    let mut stops = vec![0.0];
    for (i, w) in walk.pts.windows(3).enumerate() {
        if (w[1] - w[0]).unit().dot((w[2] - w[1]).unit()) < 0.9 {
            stops.push(walk.along[i + 1]);
        }
    }
    stops.push(walk.total);
    let mut cuts = Vec::new();
    for span in stops.windows(2).filter(|s| s[1] - s[0] > 1e-9) {
        let n = scallops(span[1] - span[0], arc, most);
        cuts.extend((0..n).map(|k| span[0] + (span[1] - span[0]) * k as f64 / n as f64));
        // Past the most there is no use listing more: the even scalloping below takes over.
        if cuts.len() > most {
            break;
        }
    }
    cuts.push(walk.total);
    if cuts.len() - 1 < min || cuts.len() - 1 > most {
        let n = ((walk.total / arc).round() as usize).clamp(min, most);
        cuts = (0..=n).map(|k| walk.total * k as f64 / n as f64).collect();
    }
    // Each scallop draws within its share of the points a curve may draw.
    let share = (crate::curves::MAX_DRAWN / (cuts.len() - 1)).max(2);
    let mut out = Vec::new();
    for (k, w) in cuts.windows(2).enumerate() {
        let (a, b) = (walk.at(w[0]).0, walk.at(w[1]).0);
        let mut pts = Curve::arc(a, b, sweep).points();
        if pts.len() > share {
            let last = pts.len() - 1;
            pts = (0..share).map(|i| pts[i * last / (share - 1)]).collect();
        }
        out.extend(pts.into_iter().skip(usize::from(k > 0)));
    }
    out
}

/// How many scallops of about `arc` fit a span of `len`: at least one, and at most `most + 1`, so a hostile length or arc never
/// sizes the list of cuts (a circle 5e8 mm across asked 16.8 GB of them).
pub(crate) fn scallops(len: f64, arc: f64, most: usize) -> usize {
    ((len / arc).round().max(1.0) as usize).min(most + 1)
}

/// The points a scallop gets at least, so a cloud of more scallops than the points allow is made of fewer, larger ones.
const SCALLOP_POINTS: usize = 8;

/// A curve's drawn points with how far along it each lies, to find a point and its way at any distance.
struct Walk {
    pts: Vec<crate::geom::P2>,
    along: Vec<f64>,
    total: f64,
}

impl Walk {
    fn of(c: &Curve) -> Option<Walk> {
        let pts = c.points();
        let mut along = vec![0.0];
        for w in pts.windows(2) {
            let last = along.last().copied().unwrap_or(0.0);
            along.push(last + w[0].dist(w[1]));
        }
        let total = along.last().copied().unwrap_or(0.0);
        (total > 0.0 && pts.len() >= 2).then_some(Walk { pts, along, total })
    }

    /// The point `s` along, and the way it runs there.
    fn at(&self, s: f64) -> (crate::geom::P2, crate::geom::P2) {
        let s = s.clamp(0.0, self.total);
        // `along` only grows: the first stretch that reaches `s`.
        let i = self.along.partition_point(|a| *a < s).min(self.along.len() - 1).max(1);
        let (a, b) = (self.pts[i - 1], self.pts[i]);
        let span = (self.along[i] - self.along[i - 1]).max(f64::MIN_POSITIVE);
        let k = ((s - self.along[i - 1]) / span).clamp(0.0, 1.0);
        (a + (b - a) * k, (b - a).unit())
    }
}

/// Batt insulation along `c`, `width` across: a line looping across it again and again, each loop the whole width tall and
/// `BULGE` times it on from the last, as a section through a roll of it is drawn.
pub fn batt(c: &Curve, width: f64) -> Vec<crate::geom::P2> {
    use crate::geom::P2;
    let Some(walk) = Walk::of(c) else { return c.points() };
    let (total, pitch) = (walk.total, width * BULGE);
    if pitch.is_nan() || pitch <= 0.0 {
        return walk.pts;
    }
    let at = |s: f64| -> (P2, P2) { walk.at(s) };
    // A prolate cycloid: across by the cosine, along by the steady run less a sine, running back over the top: a loop.
    let loops = (total / pitch).round().max(1.0);
    let pitch = total / loops;
    let steps = ((loops * 32.0) as usize).min(crate::curves::MAX_DRAWN);
    let back = pitch * 0.6;
    (0..=steps)
        .map(|k| {
            let theta = std::f64::consts::TAU * loops * k as f64 / steps as f64;
            let s = pitch * theta / std::f64::consts::TAU - back * theta.sin();
            let (p, u) = at(s);
            p + u.perp() * (width / 2.0 * theta.cos())
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::Session;
    use crate::geom::P2;
    use crate::library::Kind;
    use crate::model::{Element, Id, Model};
    use crate::render::{Drawing, Prim, View};
    use serde_json::json;

    /// The lines `id` draws in `d`: their width, colour and dash.
    fn lines_of(d: &Drawing, id: Id) -> Vec<(f32, [u8; 3], Option<Vec<f32>>)> {
        (d.prims.iter().zip(&d.owners))
            .filter_map(|(p, o)| match p {
                Prim::Line { width, color, dash, .. } if *o == Some(id) => Some((*width, [color.0, color.1, color.2], dash.clone())),
                _ => None,
            })
            .collect()
    }

    fn plan(m: &Model, level: Id, scale: f64) -> Drawing {
        crate::render::draw(m, level, View { angle: 0.0, scale, cx: 500.0, cy: 0.0, width: 800, height: 600 })
    }

    #[test]
    fn line_patterns_and_styles_are_the_projects_named_in_its_language_saved_renamed_and_kept_while_used() {
        let mut s = Session::new();
        // A project starts with its own, and asking changes nothing.
        let r = s.execute("line_style", &json!({})).unwrap();
        assert_eq!(r["styles"]["Thin Lines"], json!({"pen": 1, "color": [0, 0, 0]}));
        assert_eq!(r["styles"]["Hidden Lines"]["pattern"], "Hidden");
        let r = s.execute("line_pattern", &json!({})).unwrap();
        assert_eq!(r["patterns"]["Dash"], json!([{"dash": 3.0}, {"space": 1.5}]));
        assert!(s.history().is_empty());
        assert_eq!(Model::new_in("p", Language::Portuguese).line_styles.keys().filter(|n| n.starts_with("Linhas")).count(), 6);
        // Made, each an entry of the library with an id and a GUID.
        s.execute("line_pattern", &json!({"name": "Fence", "segments": [{"dash": 4}, {"space": 1}, "dot", {"space": 1}]})).unwrap();
        s.execute("line_style", &json!({"name": "Fence Line", "pen": 3, "color": "#c80000", "pattern": "Fence"})).unwrap();
        assert_eq!(s.history(), ["Line Patterns", "Line Styles"]);
        assert!(s.model.library.id(&Kind::LinePattern, "Fence").is_some());
        assert!(s.model.library.id(&Kind::LineStyle, "Fence Line").is_some());
        let line =
            s.execute("detail_line", &json!({"points": [[0, 0], [1000, 0]], "style": "Fence Line"})).unwrap()["id"].as_u64().unwrap();
        // A style changed keeps what it isn't given.
        s.execute("line_style", &json!({"name": "Fence Line", "pen": 5})).unwrap();
        assert_eq!(
            s.model.line_styles["Fence Line"],
            LineStyle { pen: Pen(5), color: [200, 0, 0], pattern: Some("Fence".into()), cap: LineCap::Round }
        );
        // Renamed, what names them follows, and the file holds GUIDs, so it reads back the same.
        s.execute("line_pattern", &json!({"name": "Fence", "rename": "Boundary"})).unwrap();
        s.execute("line_style", &json!({"name": "Fence Line", "rename": "Boundary Line"})).unwrap();
        assert_eq!(s.model.line_styles["Boundary Line"].pattern.as_deref(), Some("Boundary"));
        let Some(Element::DetailLine(l)) = s.model.elements.get(line) else { panic!("no line") };
        assert_eq!(l.style, "Boundary Line");
        let file = s.model.to_json().unwrap();
        assert!(!file.contains("\"Boundary Line\"\n") && !file.contains("\"style\":\"Boundary Line\""), "a file names a style by GUID");
        let (m, _) = Model::read(&file).unwrap();
        assert_eq!((&m.line_styles, &m.line_patterns, &m.elements), (&s.model.line_styles, &s.model.line_patterns, &s.model.elements));
        // In use, kept; once not, deleted.
        let e = s.execute("line_pattern", &json!({"name": "Boundary", "delete": true})).unwrap_err();
        assert!(e.contains("line style `Boundary Line`"), "{e}");
        let e = s.execute("line_style", &json!({"name": "Boundary Line", "delete": true})).unwrap_err();
        assert!(e.contains(&format!("detail line {line}")), "{e}");
        s.execute("delete", &json!({"ids": [line]})).unwrap();
        s.execute("line_style", &json!({"name": "Boundary Line", "delete": true})).unwrap();
        s.execute("line_pattern", &json!({"name": "Boundary", "delete": true})).unwrap();
        assert!(s.model.library.id(&Kind::LinePattern, "Boundary").is_none());
        // What isn't one is refused, saying why, and changes nothing.
        let before = s.model.clone();
        for (cmd, p, says) in [
            ("line_pattern", json!({"name": "Solid", "segments": [{"dash": 1}, {"space": 1}]}), "Solid"),
            ("line_pattern", json!({"name": "X", "segments": [{"dash": 0}, {"space": 1}]}), "0.05 to 100"),
            ("line_pattern", json!({"name": "X", "segments": [{"dash": 1e300}, {"space": 1}]}), "0.05 to 100"),
            ("line_pattern", json!({"name": "X", "segments": [{"dash": 1}, {"gap": 1}]}), "segments"),
            ("line_pattern", json!({"name": "X"}), "no line pattern `X`"),
            ("line_pattern", json!({"name": "Dash", "rename": "Dot"}), "already"),
            ("line_style", json!({"name": "X", "pen": 2, "pattern": "Nope"}), "no line pattern `Nope`"),
            ("line_style", json!({"name": "X", "pen": 17}), "0 (a hairline) to 16"),
            ("line_style", json!({"name": "Thin Lines", "color": "red"}), "color"),
            ("line_style", json!({"name": "X"}), "`pen`"),
            ("line_style", json!({"name": "Thin Lines", "colour": [1, 2, 3]}), "colour"),
            ("detail_line", json!({"points": [[0, 0], [1000, 0]], "style": "Nope"}), "no line style `Nope`"),
            ("detail_line", json!({"points": [[0, 0]]}), "two points"),
            ("detail_line", json!({"points": [[0, 0], [0, 0]]}), "apart"),
            ("detail_line", json!({"points": [[0, 0], [5, 0]], "closed": true}), "three points"),
            ("detail_line", json!({"points": [[0, 0], [5, 0]], "view": "Nowhere"}), "Nowhere"),
        ] {
            let e = s.execute(cmd, &p).unwrap_err();
            assert!(e.contains(says), "{cmd} {p}: {e}");
        }
        assert_eq!(*s.model, *before);
    }

    #[test]
    fn a_detail_line_draws_in_its_styles_pen_colour_and_pattern_in_its_own_view_only_at_any_zoom() {
        let mut s = Session::new();
        s.execute("line_pattern", &json!({"name": "Fence", "segments": [{"dash": 4}, {"space": 1}, "dot", {"space": 1}]})).unwrap();
        s.execute("line_style", &json!({"name": "Fence Line", "pen": 7, "color": [200, 0, 0], "pattern": "Fence"})).unwrap();
        let line = s.execute("detail_line", &json!({"points": [[0, 0], [1000, 0], [1000, 500]], "style": "Fence Line"})).unwrap()["id"]
            .as_u64()
            .unwrap();
        let (ground, upper) = (100000, 100001);
        for zoom in [0.2, 0.8] {
            let d = plan(&s.model, ground, zoom);
            let drawn = lines_of(&d, line);
            assert_eq!(drawn.len(), 1, "{drawn:?}");
            let (width, color, dash) = &drawn[0];
            assert!((width - d.width(Pen(7))).abs() < 1e-4);
            assert_eq!(*color, [200, 0, 0]);
            // Dashes as long on paper as the pattern says, as the pen's width is: 4 mm of dash, 1 mm of space, a dot.
            let dash = dash.as_ref().expect("dashed");
            // Pixels to a mm of the paper: the pen's width over its width on paper at the plan's 1 : 100.
            let mm = width / s.model.line_weights().at(100.0).mm(Pen(7), false) as f32;
            assert!((dash[0] / mm - 4.0).abs() < 1e-3 && (dash[1] / mm - 1.0).abs() < 1e-3 && dash[2] < dash[1] / 10.0, "{dash:?}");
        }
        // Not in another level's plan.
        assert!(lines_of(&plan(&s.model, upper, 0.2), line).is_empty());
        // So small it can't be seen, a pattern draws solid.
        assert_eq!(lines_of(&plan(&s.model, ground, 0.0005), line)[0].2, None);
        // In a section, along and up; on a sheet, in paper mm.
        let section =
            s.execute("section", &json!({"start": [-1000, 2000], "end": [3000, 2000], "name": "S"})).unwrap()["id"].as_u64().unwrap();
        s.execute("sheet", &json!({"number": "A1", "name": "Details"})).unwrap();
        let cut = s.execute("detail_line", &json!({"view": "S", "points": [[0, 0], [500, 500]]})).unwrap()["id"].as_u64().unwrap();
        let paper = s.execute("detail_line", &json!({"view": "A1", "points": [[20, 20], [80, 20]], "style": "Wide Lines"})).unwrap()["id"]
            .as_u64()
            .unwrap();
        let d = crate::render::section(&s.model, section, crate::render::section_fit(&s.model, section, 800, 600));
        assert_eq!(lines_of(&d, cut).len(), 1);
        assert!(lines_of(&d, line).is_empty());
        let sheet =
            crate::sheet::draw(&s.model, s.model.elements.iter().find(|(_, e)| matches!(e, Element::Sheet(_))).map(|(i, _)| *i).unwrap())
                .unwrap();
        assert_eq!(lines_of(&sheet, paper).len(), 1);
        assert_eq!(lines_of(&sheet, paper)[0].1, [0, 0, 0]);
        // It goes with its view.
        s.execute("delete", &json!({"ids": [section]})).unwrap();
        assert!(s.model.elements.get(cut).is_none());
    }

    #[test]
    fn a_detail_line_moves_turns_and_copies_in_its_view() {
        let mut s = Session::new();
        let line = s.execute("detail_line", &json!({"points": [[0, 0], [1000, 0]]})).unwrap()["id"].as_u64().unwrap();
        let Some(Element::DetailLine(l)) = s.model.elements.get(line) else { panic!("no line") };
        assert_eq!(l.style, THIN);
        s.execute("move", &json!({"ids": [line], "by": [100, 200]})).unwrap();
        s.execute("rotate", &json!({"ids": [line], "about": [100, 200], "angle": 90})).unwrap();
        let Some(Element::DetailLine(l)) = s.model.elements.get(line) else { panic!("no line") };
        assert!(l.curve.start().dist(P2(100.0, 200.0)) < 1e-6 && l.curve.end().dist(P2(100.0, 1200.0)) < 1e-6, "{:?}", l.curve);
        let r = s.execute("copy", &json!({"ids": [line], "by": [0, 3000]})).unwrap();
        assert_eq!(r["ids"].as_array().map(Vec::len), Some(1));
    }

    #[test]
    fn a_detail_line_with_no_style_is_drawn_in_thin_lines_whatever_the_language_of_the_project_or_its_file() {
        let thin = |s: &Session, id: Id| match s.model.elements.get(id) {
            Some(Element::DetailLine(l)) => l.style.clone(),
            e => panic!("{e:?}"),
        };
        for (code, name) in [("en", "Thin Lines"), ("pt", "Linhas finas"), ("es", "Líneas finas")] {
            let mut s = Session::new();
            s.execute("new", &json!({"language": code})).unwrap();
            let id = s.execute("detail_line", &json!({"points": [[0, 0], [1000, 0]]})).unwrap()["id"].as_u64().unwrap();
            assert_eq!(thin(&s, id), name, "{code}");
            let region = s
                .execute("filled_region", &json!({"sketch": [[[0, 0], [1000, 0]], [[1000, 0], [1000, 1000]], [[1000, 1000], [0, 0]]]}))
                .unwrap();
            let Some(Element::FilledRegion(r)) = s.model.elements.get(region["id"].as_u64().unwrap()) else { panic!("a region") };
            assert_eq!(r.line_style.as_deref(), Some(name), "{code}");
        }
        // A Portuguese file from before line styles holds none: it reads with the English ones, which are named in Portuguese.
        let file = Model::new_in("p", Language::Portuguese).to_json().unwrap();
        let mut v: serde_json::Value = serde_json::from_str(&file).unwrap();
        for key in ["line_styles", "line_patterns"] {
            assert!(v.as_object_mut().and_then(|o| o.remove(key)).is_some(), "{key}");
        }
        let (m, left_out) = Model::read(&v.to_string()).unwrap();
        assert!(left_out.is_empty(), "{left_out:?}");
        assert_eq!(m.line_styles, styles(Language::Portuguese));
        assert_eq!(m.check(), Ok(()));
        let mut s = Session::new();
        s.reset(m, None);
        let id = s.execute("detail_line", &json!({"points": [[0, 0], [1000, 0]]})).unwrap()["id"].as_u64().unwrap();
        assert_eq!(thin(&s, id), "Linhas finas");
        // Whatever the names, the style that is a thin black solid line is the default; else the first.
        let mut renamed = default_styles();
        let first = renamed.remove(THIN).unwrap();
        renamed.insert("Zeta".into(), first);
        assert_eq!(default_style(&renamed, Language::Portuguese).map(String::as_str), Some("Zeta"));
        renamed.remove("Zeta");
        assert_eq!(default_style(&renamed, Language::English).map(String::as_str), renamed.keys().next().map(String::as_str));
    }

    #[test]
    fn a_models_own_serialization_holds_its_line_and_fill_styles_even_when_they_are_the_starting_ones() {
        // A file is written by `Model::to_json`, which has named them by GUID by then, so they were never equal to the starting
        // ones there and a rule skipping them when they are was dead; none is left.
        let v = serde_json::to_value(Model::new("x")).unwrap();
        for key in ["line_patterns", "line_styles", "fill_patterns", "region_types"] {
            assert!(v.get(key).is_some_and(|k| k.as_object().is_some_and(|o| !o.is_empty())), "{key}");
        }
        let file: serde_json::Value = serde_json::from_str(&Model::new("x").to_json().unwrap()).unwrap();
        for key in ["line_patterns", "line_styles", "fill_patterns", "region_types"] {
            assert!(file.get(key).is_some(), "{key}");
        }
    }

    #[test]
    fn a_pattern_too_small_to_see_draws_solid() {
        let p = LinePattern(vec![Segment::Dash(1.0), Segment::Space(0.5)]);
        assert_eq!(p.dash(2.0), Some(vec![2.0, 1.0]));
        assert_eq!(p.dash(1.0), None);
        assert_eq!(p.dash(f32::INFINITY), None);
    }

    #[test]
    fn line_style_end_caps_round_trip_and_render_in_svg_png_and_pdf() {
        let mut s = Session::new();
        for (name, cap, expected_cap, svg_attr) in [
            ("Cap Round", "round", LineCap::Round, r#"stroke-linecap="round""#),
            ("Cap Square", "square", LineCap::Square, r#"stroke-linecap="square""#),
            ("Cap Butt", "butt", LineCap::Butt, r#"stroke-linecap="butt""#),
            ("Cap Diamond", "diamond", LineCap::Diamond, r#"stroke-linecap="butt""#),
        ] {
            let r = s.execute("line_style", &json!({"name": name, "pen": 6, "color": "#112233", "cap": cap})).unwrap();
            assert_eq!(s.model.line_styles[name].cap, expected_cap);
            if expected_cap == LineCap::Round {
                assert!(r["style"].get("cap").is_none(), "default round cap is omitted on serialization");
            } else {
                assert_eq!(r["style"]["cap"], cap);
            }
            let id = s.execute("detail_line", &json!({"points": [[0, 0], [2000, 0]], "style": name})).unwrap()["id"].as_u64().unwrap();
            let d = plan(&s.model, 100000, 0.5);
            let idx = d
                .prims
                .iter()
                .zip(&d.owners)
                .position(|(p, o)| *o == Some(id) && matches!(p, crate::render::Prim::Line { .. }))
                .expect("detail line primitive");
            assert_eq!(d.cap(idx), expected_cap);
            let svg = crate::render::svg(&d);
            assert!(svg.contains(svg_attr), "{name}: expected {svg_attr} in svg");
            if expected_cap == LineCap::Diamond {
                assert!(
                    svg.matches(r##"fill="#112233""##).count() >= 2,
                    "diamond cap emits filled diamond polygons at both open endpoints"
                );
            }
            assert!(!crate::render::png(&d).unwrap().is_empty());
            let pdf_bytes = crate::pdf::pdf(&[(&d, crate::geom::P2(297.0, 210.0))]);
            assert!(pdf_bytes.starts_with(b"%PDF-"), "{name}: expected valid PDF output");
        }
        // Closed loops emit no diamond endpoint polygons.
        let closed_id = s
            .execute("detail_line", &json!({"points": [[0, 0], [1000, 0], [1000, 1000]], "closed": true, "style": "Cap Diamond"}))
            .unwrap()["id"]
            .as_u64()
            .unwrap();
        let d_closed = plan(&s.model, 100000, 0.5);
        let closed_idx = d_closed
            .prims
            .iter()
            .zip(&d_closed.owners)
            .position(|(p, o)| *o == Some(closed_id) && matches!(p, crate::render::Prim::Line { closed: true, .. }))
            .expect("closed detail line");
        assert_eq!(d_closed.cap(closed_idx), LineCap::Diamond);
        assert!(crate::render::diamond_caps(&[(0.0, 0.0), (100.0, 0.0), (100.0, 100.0)], 10.0, true).is_empty());
        // Diamond cap geometry check: horizontal open line of width 10 has tips at x = -5 and x = 105.
        let diamonds = crate::render::diamond_caps(&[(0.0, 0.0), (100.0, 0.0)], 10.0, false);
        assert_eq!(diamonds.len(), 2);
        assert!((diamonds[0][1].0 - (-5.0)).abs() < 1e-4 && diamonds[0][1].1.abs() < 1e-4);
        assert!((diamonds[1][1].0 - 105.0).abs() < 1e-4 && diamonds[1][1].1.abs() < 1e-4);
        // Round-trip through JSON preserves non-default caps.
        let json_str = s.model.to_json().unwrap();
        let (reloaded, _) = Model::read(&json_str).unwrap();
        assert_eq!(reloaded.line_styles["Cap Square"].cap, LineCap::Square);
        assert_eq!(reloaded.line_styles["Cap Butt"].cap, LineCap::Butt);
        assert_eq!(reloaded.line_styles["Cap Diamond"].cap, LineCap::Diamond);
        // Invalid cap is refused cleanly without mutating the model.
        let before = s.model.clone();
        let e = s.execute("line_style", &json!({"name": "Cap Square", "cap": "bevel"})).unwrap_err();
        assert!(e.contains("diamond"), "{e}");
        assert_eq!(*s.model, *before);
    }
}

#[cfg(test)]
mod pattern_tests;
