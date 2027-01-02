//! Dimension types, as Revit's: how a dimension draws (its string, ticks, lines and witness lines) and letters its
//! numbers (a font, a size, bold, italic, underline, a width factor, an offset from its line, an opaque or transparent
//! background, which way it reads, its units and rounding, and the symbols a radius, a diameter and equal segments
//! show). Lengths are mm on paper, so a dimension reads the same at any scale. A project starts with two: diagonal
//! ticks, which aligned, linear, angular and arc length dimensions take, and arrows, which radial and diameter ones do.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::geom::{self, P2};
use crate::ids::Key;
use crate::model::{DimKind, Dimension, Face, Line, Model, Orient, Reference};
use crate::pen::Pen;
use crate::text::TextType;
use crate::units::{DecimalStyle, Units};

impl Model {
    /// The next line of its element that dimension `d`'s reference `at` may measure to instead, as a click on its witness
    /// line steps: a wall's lines in the order they stand, layers too, from the face that looks at the rest of the dimension
    /// and round again, as a temporary dimension's do (`Model::faces_after`); a door's or a window's centre line, then its
    /// jambs, the one the dimension reads first before the other. Passes a line `d` measures to already. None where there is
    /// no other.
    pub fn next_reference(&self, d: &Dimension, at: usize) -> Option<Reference> {
        let old = *d.refs.get(at)?;
        if old.link.is_some() || old.point.is_some() {
            return None;
        }
        let was = self.reference_line(&old).ok()?;
        let (along, _) = self.stations(d);
        let fits = |r: &Reference| {
            let mut trial = d.clone();
            if let Some(slot) = trial.refs.get_mut(at) {
                *slot = *r;
            }
            let (_, stations) = self.stations(&trial);
            stations.len() == trial.refs.len() && stations.windows(2).all(|w| w[1].0 - w[0].0 > 1e-6)
        };
        if let Some(w) = self.elements.id(old.id).and_then(|id| self.wall(id)) {
            // This wall's other lines too: a dimension of its thickness has nothing else.
            let others = d.refs.iter().enumerate().filter(|(i, _)| *i != at);
            let others: Vec<f64> = others.filter_map(|(_, r)| Some(self.reference_line(r).ok()?.0.dot(along))).collect();
            let rest = others.iter().sum::<f64>() / others.len().max(1) as f64;
            let off = |face| self.reference_line(&Reference { face, ..old }).map_or(f64::MAX, |(a, _)| (a.dot(along) - rest).abs());
            let near = if off(Face::Left) <= off(Face::Right) { Face::Left } else { Face::Right };
            let next = self.faces_after(w, near, old.face);
            if !next.is_empty() {
                return next.into_iter().map(|face| Reference { face, ..old }).find(fits);
            }
        }
        let mut lines: Vec<(u8, f64, Reference, bool)> = self
            .reference_lines(old.id)
            .into_iter()
            .filter(|(_, (a, b))| geom::parallel(*a, *b, was.0, was.1))
            .filter_map(|(r, (a, b))| {
                let rank = match r.face {
                    Face::Centre => 0,
                    Face::CoreLeft | Face::CoreRight => 2,
                    Face::CoreCentre | Face::Layer(_) | Face::LayerInside(_) => return None,
                    _ => 1,
                };
                // The one it has, by the line it lies on: a core face is the finish face of a wall with no layer over it.
                let here = r == old || (was.0 - a).cross((b - a).unit()).abs() <= 1e-6;
                Some((rank, a.dot(along), r, here))
            })
            .collect();
        lines.sort_by(|x, y| x.0.cmp(&y.0).then(x.1.total_cmp(&y.1)));
        let from = lines.iter().position(|l| l.3).map_or(0, |i| i + 1);
        let count = lines.len();
        (0..count).filter_map(|i| lines.get((from + i) % count)).filter(|l| !l.3).map(|l| l.2).find(fits)
    }
}

/// How a project writes the sign of a positive value: `+` before it, or nothing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PositiveSign {
    #[default]
    Always,
    Never,
}

impl PositiveSign {
    pub const ALL: [PositiveSign; 2] = [PositiveSign::Always, PositiveSign::Never];

    pub fn name(self) -> &'static str {
        match self {
            PositiveSign::Always => "always",
            PositiveSign::Never => "never",
        }
    }

    pub fn from_name(name: &str) -> Option<PositiveSign> {
        PositiveSign::ALL.into_iter().find(|s| s.name().eq_ignore_ascii_case(name.trim()))
    }
}

/// How a project writes zero: `±0`, or plain `0`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ZeroSign {
    #[default]
    Signed,
    Plain,
}

impl ZeroSign {
    pub const ALL: [ZeroSign; 2] = [ZeroSign::Signed, ZeroSign::Plain];

    pub fn name(self) -> &'static str {
        match self {
            ZeroSign::Signed => "signed",
            ZeroSign::Plain => "plain",
        }
    }

    pub fn from_name(name: &str) -> Option<ZeroSign> {
        ZeroSign::ALL.into_iter().find(|s| s.name().eq_ignore_ascii_case(name.trim()))
    }
}

/// The sign a project writes throughout its drawings and fields; none, each kind of value keeps its own.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Signs {
    pub positive: PositiveSign,
    pub zero: ZeroSign,
    /// Whether the sign goes after the number, as Dutch elevations write it: `3000+P`, `800-P`.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub suffix: bool,
    /// Text written just after the sign, such as `P`; none, nothing.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
}

impl Signs {
    /// `always`/`never` and `signed`/`plain`, as a command names them.
    pub fn from_names(positive: &str, zero: &str) -> Option<Signs> {
        Some(Signs { positive: PositiveSign::from_name(positive)?, zero: ZeroSign::from_name(zero)?, ..Signs::default() })
    }
}

/// The type aligned, linear, angular and arc length dimensions start in.
pub const DIAGONAL: &str = "Diagonal - 2.5mm Arial";
/// The type radial and diameter dimensions start in.
pub const ARROW: &str = "Arrow - 2.5mm Arial";
/// Characters a prefix, suffix, symbol or any of a dimension's own texts may have.
pub const MAX_DIM_TEXT: usize = 200;

/// How a dimension of several segments is drawn: Revit's Dimension String Type.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DimString {
    /// Segment after segment, on one line.
    #[default]
    Continuous,
    /// Each from the first reference, on lines stacked out from `at`.
    Baseline,
    /// On one line, each witness line with its distance from the first.
    Ordinate,
}

/// What marks where a witness line meets the dimension line.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Tick {
    #[default]
    Diagonal,
    /// A filled arrowhead.
    Arrow,
    /// An arrowhead of two strokes.
    OpenArrow,
    /// A filled dot.
    Dot,
    None,
}

/// Where a witness line starts: Revit's Witness Line Control.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Witness {
    /// `witness_gap` off what it measures.
    #[default]
    GapToElement,
    /// `witness_length` long, whatever it measures, from past the dimension line back toward it.
    Fixed,
}

/// Whether the paper shows behind a dimension's numbers, hiding what they cross.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Background {
    #[default]
    Opaque,
    Transparent,
}

/// Which way the numbers of a dimension running up the page read: Revit's Read Convention. Up, then left: from the
/// bottom up, read from the right of the page; up, then right: from the top down, read from the left.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Read {
    #[default]
    UpThenLeft,
    UpThenRight,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DimensionType {
    #[serde(default)]
    pub string: DimString,
    #[serde(default)]
    pub tick: Tick,
    #[serde(default = "tick_size")]
    pub tick_size: f64,
    #[serde(default = "line_pen")]
    pub line_pen: Pen,
    #[serde(default = "tick_pen")]
    pub tick_pen: Pen,
    #[serde(default)]
    pub color: [u8; 3],
    /// How far the dimension line runs past its outermost witness lines.
    #[serde(default = "extension")]
    pub line_extension: f64,
    #[serde(default)]
    pub witness: Witness,
    #[serde(default = "witness_length")]
    pub witness_length: f64,
    #[serde(default = "witness_gap")]
    pub witness_gap: f64,
    /// How far a witness line runs past the dimension line.
    #[serde(default = "extension")]
    pub witness_extension: f64,
    /// How far apart a baseline string's lines are.
    #[serde(default = "baseline_spacing")]
    pub baseline_spacing: f64,
    /// A cross at a radial or diameter dimension's centre.
    #[serde(default = "yes")]
    pub centre_mark: bool,
    #[serde(default = "font")]
    pub font: String,
    #[serde(default = "text_size")]
    pub text_size: f64,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub bold: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub italic: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub underline: bool,
    #[serde(default = "one")]
    pub width_factor: f64,
    /// How far its numbers stand off the dimension line.
    #[serde(default = "text_offset")]
    pub text_offset: f64,
    /// Whether a number too wide for its segment moves past the outer witness line, unless a dimension says otherwise.
    #[serde(default = "yes")]
    pub auto_text_outside: bool,
    #[serde(default)]
    pub background: Background,
    #[serde(default)]
    pub read: Read,
    /// Its own units, else the project's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub units: Option<Units>,
    /// Places after the point, in mm, cm, m or decimal feet; else as the units show them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub decimals: Option<u8>,
    #[serde(default = "radius_symbol")]
    pub radius_symbol: String,
    #[serde(default = "diameter_symbol")]
    pub diameter_symbol: String,
    #[serde(default = "equality_text")]
    pub equality_text: String,
}

fn tick_size() -> f64 {
    2.0
}
fn line_pen() -> Pen {
    Pen::PROJECTION
}
fn tick_pen() -> Pen {
    Pen::HEAVY
}
fn extension() -> f64 {
    0.8
}
fn witness_length() -> f64 {
    5.0
}
fn witness_gap() -> f64 {
    0.6
}
fn baseline_spacing() -> f64 {
    7.0
}
fn yes() -> bool {
    true
}
fn font() -> String {
    crate::text::ARIAL.into()
}
fn text_size() -> f64 {
    2.5
}
fn one() -> f64 {
    1.0
}
fn text_offset() -> f64 {
    1.0
}
fn radius_symbol() -> String {
    "R".into()
}
fn diameter_symbol() -> String {
    "Ø".into()
}
fn equality_text() -> String {
    "EQ".into()
}

impl Default for DimensionType {
    fn default() -> DimensionType {
        DimensionType {
            string: DimString::Continuous,
            tick: Tick::Diagonal,
            tick_size: tick_size(),
            line_pen: line_pen(),
            tick_pen: tick_pen(),
            color: [0, 0, 0],
            line_extension: extension(),
            witness: Witness::GapToElement,
            witness_length: witness_length(),
            witness_gap: witness_gap(),
            witness_extension: extension(),
            baseline_spacing: baseline_spacing(),
            centre_mark: true,
            font: font(),
            text_size: text_size(),
            bold: false,
            italic: false,
            underline: false,
            width_factor: 1.0,
            text_offset: text_offset(),
            auto_text_outside: true,
            background: Background::Opaque,
            read: Read::UpThenLeft,
            units: None,
            decimals: None,
            radius_symbol: radius_symbol(),
            diameter_symbol: diameter_symbol(),
            equality_text: equality_text(),
        }
    }
}

impl DimensionType {
    /// An error saying what to fix, unless it is one a dimension can be drawn in.
    pub fn check(&self, name: &str) -> Result<(), String> {
        let who = format!("dimension type `{name}`");
        let n = self.font.trim().chars().count();
        if n == 0 || n > crate::model::MAX_TEXT || self.font.chars().any(char::is_control) {
            return Err(format!("{who}: a font is named by up to {} characters", crate::model::MAX_TEXT));
        }
        if !(self.text_size > 0.0 && self.text_size <= 100.0) {
            return Err(format!("{who}: its text size, {} mm, isn't above 0 and at most 100", self.text_size));
        }
        if !(0.1..=10.0).contains(&self.width_factor) {
            return Err(format!("{who}: its width factor, {}, isn't from 0.1 to 10", self.width_factor));
        }
        for (what, x) in [
            ("tick size", self.tick_size),
            ("dimension line extension", self.line_extension),
            ("witness line length", self.witness_length),
            ("witness line gap", self.witness_gap),
            ("witness line extension", self.witness_extension),
            ("baseline spacing", self.baseline_spacing),
            ("text offset", self.text_offset),
        ] {
            if !(0.0..=50.0).contains(&x) {
                return Err(format!("{who}: its {what}, {x} mm on paper, isn't from 0 to 50"));
            }
        }
        if self.decimals.is_some_and(|d| d > 6) {
            return Err(format!("{who}: it rounds to at most 6 places, not {}", self.decimals.unwrap_or_default()));
        }
        for (what, t) in
            [("radius symbol", &self.radius_symbol), ("diameter symbol", &self.diameter_symbol), ("equality text", &self.equality_text)]
        {
            dim_text(&who, what, t)?;
        }
        Ok(())
    }

    /// The text type its numbers are lettered in.
    pub fn lettering(&self) -> TextType {
        TextType {
            font: self.font.clone(),
            size: self.text_size,
            bold: self.bold,
            italic: self.italic,
            underline: self.underline,
            width_factor: self.width_factor,
            color: self.color,
            ..TextType::default()
        }
    }

    /// A length as it shows one, in `project` units unless it has its own, to its own decimals, else (in the project's
    /// units) the project's `project_decimals`.
    pub fn length(&self, project: Units, project_decimals: Option<u8>, mm: f64) -> String {
        match self.units {
            Some(own) => rounded(own, self.decimals, mm),
            None if self.decimals.is_some() => rounded(project, self.decimals, mm),
            None => project.length_to(mm, project_decimals),
        }
    }

    /// The size of each of `count` steps `each` long, with one more decimal place than a length shows, where the size as
    /// shown times the count isn't what they are together: 9 risers of 176.47 in 1588 read 176.5. None where it is, and in
    /// inches, which show sixteenths.
    pub fn step_length(&self, project: Units, project_decimals: Option<u8>, count: u32, each: f64) -> Option<String> {
        let units = self.units.unwrap_or(project);
        let own = if self.units.is_some() { self.decimals } else { self.decimals.or(project_decimals) };
        if units.imperial() {
            return None;
        }
        let places = own.or(units.fewest())?;
        let unit = match units {
            Units::Centimetres => 10.0,
            Units::Metres => 1000.0,
            _ => 1.0,
        } / 10f64.powi(i32::from(places));
        let total = f64::from(count) * each;
        let off = (each / unit).round() * unit * f64::from(count) - total;
        (off.abs() > unit / 2.0).then(|| rounded(units, Some(places + 1), each))
    }
}

/// A length in `units`, to `decimals` places after the point in mm, cm, m or decimal feet; else as the units show it.
pub fn rounded(units: Units, decimals: Option<u8>, mm: f64) -> String {
    let Some(places) = decimals else { return units.length(mm) };
    let (per, mark) = match units {
        Units::Millimetres => (1.0, ""),
        Units::Centimetres => (10.0, ""),
        Units::Metres => (1000.0, ""),
        Units::Feet => (304.8, "'"),
        // Inches and feet and inches round to sixteenths.
        Units::Inches | Units::FeetInches => return units.length(mm),
    };
    let x = mm / per;
    let k = 10f64.powi(i32::from(places));
    let scaled = x * k;
    // Half a place rounds away from zero, whatever the platform's floating point makes of it.
    let rounded = if scaled == 0.0 { 0.0 } else { (scaled + scaled.signum() * 1e-9).round() };
    format!("{:.*}{mark}", usize::from(places), rounded / k + 0.0)
}

/// A length in `units` to `decimals`, signed as `signs` says. Rounding comes first: -0.0004 m at three places is
/// `±0.000`, not `-0.000`.
pub fn signed(units: Units, decimals: Option<u8>, signs: &Signs, mm: f64) -> String {
    signed_in(units, decimals, DecimalStyle::default(), signs, mm)
}

/// [`signed`], its decimal point as `style` writes it; the signs' own text is left as it was typed.
pub fn signed_in(units: Units, decimals: Option<u8>, style: DecimalStyle, signs: &Signs, mm: f64) -> String {
    let shown = |x: f64| style.apply(rounded(units, decimals, x), false);
    signed_text(shown(mm), &shown(0.0), signs)
}

/// `shown` with the sign `signs` asks for; `zero` is how zero reads in the same units and precision, so a value that
/// rounds to nothing is the zero sign. A negative value keeps its `-`. A suffix sign follows the number, as Dutch
/// elevations write it, and `text` stands outside the sign: `P+3000` before the number, `3000+P` after it. A number
/// with no sign is left plain, so a plain zero reads `0` whatever its text.
pub fn signed_text(shown: String, zero: &str, signs: &Signs) -> String {
    let magnitude = shown.strip_prefix('-').unwrap_or(&shown);
    let sign = if magnitude == zero {
        match signs.zero {
            ZeroSign::Signed => "±",
            ZeroSign::Plain => "",
        }
    } else if shown.starts_with('-') {
        "-"
    } else {
        match signs.positive {
            PositiveSign::Always => "+",
            PositiveSign::Never => "",
        }
    };
    if sign.is_empty() {
        return magnitude.to_string();
    }
    let text = signs.text.as_deref().filter(|t| !t.trim().is_empty()).unwrap_or("");
    if signs.suffix { format!("{magnitude}{sign}{text}") } else { format!("{text}{sign}{magnitude}") }
}

/// An error unless `t`, a dimension's or a type's `what`, is up to [`MAX_DIM_TEXT`] characters on one line.
pub fn dim_text(who: &str, what: &str, t: &str) -> Result<(), String> {
    if t.chars().count() > MAX_DIM_TEXT || t.chars().any(char::is_control) {
        return Err(format!("{who}: its {what} is up to {MAX_DIM_TEXT} characters on one line"));
    }
    Ok(())
}

/// The dimension types a project starts with.
pub fn types() -> BTreeMap<String, DimensionType> {
    BTreeMap::from([
        (DIAGONAL.to_string(), DimensionType::default()),
        (ARROW.to_string(), DimensionType { tick: Tick::Arrow, tick_size: 2.5, ..DimensionType::default() }),
    ])
}

/// The type a new dimension of `kind` gets when none is named: [`ARROW`] for a radius or a diameter, else [`DIAGONAL`];
/// else the first there is.
pub fn default_type(types: &BTreeMap<String, DimensionType>, kind: DimKind) -> Option<&String> {
    let wanted = if matches!(kind, DimKind::Radial | DimKind::Diameter) { ARROW } else { DIAGONAL };
    types.get_key_value(wanted).map(|(k, _)| k).or_else(|| types.keys().next())
}

/// How the desktop's Dimension tool lays a dimension between what was picked: as the cursor says (between points only:
/// aligned among them, else horizontal or vertical, [`Orient::follow`]), aligned, horizontal or vertical.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Placing {
    #[default]
    Auto,
    Aligned,
    Horizontal,
    Vertical,
}

impl Placing {
    pub const ALL: [Placing; 4] = [Placing::Auto, Placing::Aligned, Placing::Horizontal, Placing::Vertical];

    /// The next, as Space steps through them.
    pub fn next(self) -> Placing {
        match self {
            Placing::Auto => Placing::Aligned,
            Placing::Aligned => Placing::Horizontal,
            Placing::Horizontal => Placing::Vertical,
            Placing::Vertical => Placing::Auto,
        }
    }

    /// The kind and orientation of a dimension placed this way through `at` between `refs`. A line picked fixes the way
    /// an automatic one runs: square to it.
    pub fn kind(self, m: &Model, refs: &[Reference], at: P2) -> (DimKind, Option<Orient>) {
        self.kind_in(m, None, refs, at)
    }

    pub fn kind_in(self, m: &Model, view: Option<crate::ids::Guid>, refs: &[Reference], at: P2) -> (DimKind, Option<Orient>) {
        match self {
            Placing::Aligned => (DimKind::Aligned, None),
            Placing::Horizontal => (DimKind::Linear, Some(Orient::Horizontal)),
            Placing::Vertical => (DimKind::Linear, Some(Orient::Vertical)),
            Placing::Auto if refs.iter().any(|r| r.point.is_none()) => (DimKind::Aligned, None),
            Placing::Auto => {
                let points: Vec<P2> =
                    refs.iter().filter_map(|r| crate::drawing_plane::reference(m, view, r).ok().map(|(a, _)| a)).collect();
                match Orient::follow(&points, at) {
                    Some(o) => (DimKind::Linear, Some(o)),
                    None => (DimKind::Aligned, None),
                }
            }
        }
    }
}

/// Which of a wall's lines a dimension takes when it is picked anywhere over the wall, as Revit's Dimension tools' Prefer
/// says: its centre line, the nearer of its finish faces, its core's centre line, or the nearer of its core's faces (the
/// framing's, which a wall with no core has at its finish faces). Tab reaches the others.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Prefer {
    WallCentrelines,
    WallFaces,
    CoreCentre,
    #[default]
    CoreFaces,
}

impl Prefer {
    /// Every choice, in the Options Bar's order.
    pub const ALL: [Prefer; 4] = [Prefer::WallCentrelines, Prefer::WallFaces, Prefer::CoreCentre, Prefer::CoreFaces];

    /// Its name in the settings file.
    pub fn key(self) -> &'static str {
        match self {
            Prefer::WallCentrelines => "wall-centerlines",
            Prefer::WallFaces => "wall-faces",
            Prefer::CoreCentre => "core-center",
            Prefer::CoreFaces => "core-faces",
        }
    }

    pub fn from_key(key: &str) -> Option<Prefer> {
        Prefer::ALL.into_iter().find(|p| p.key() == key)
    }

    /// Its name in the Options Bar.
    pub fn label(self) -> &'static str {
        match self {
            Prefer::WallCentrelines => bimcraft_i18n::ui_msg!("Wall centerlines"),
            Prefer::WallFaces => bimcraft_i18n::ui_msg!("Wall faces"),
            Prefer::CoreCentre => bimcraft_i18n::ui_msg!("Center of core"),
            Prefer::CoreFaces => bimcraft_i18n::ui_msg!("Faces of core"),
        }
    }

    /// The lines of a wall it chooses among.
    pub fn faces(self) -> &'static [Face] {
        match self {
            Prefer::WallCentrelines => &[Face::Centre],
            Prefer::WallFaces => &[Face::Left, Face::Right],
            Prefer::CoreCentre => &[Face::CoreCentre],
            Prefer::CoreFaces => &[Face::CoreLeft, Face::CoreRight],
        }
    }
}

/// Of wall `id`'s lines that `prefer` chooses among and `keep` takes, the one nearest `p`: what a click over the wall
/// measures to. None for what isn't a wall, or a wall none of whose lines `keep` takes.
pub fn preferred(m: &Model, id: impl Key, p: P2, prefer: Prefer, keep: impl Fn((P2, P2)) -> bool) -> Option<Reference> {
    let id = m.guid(id);
    m.wall(id)?;
    prefer
        .faces()
        .iter()
        .map(|&face| Reference::line(id, face))
        .filter_map(|r| {
            let l = m.reference_line(&r).ok().filter(|l| keep(*l))?;
            Some((r, crate::geom::dist_to_segment(p, l.0, l.1)))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(r, _)| r)
}

/// How near two stations are for their lines to be one another's, mm: lines on one another come in any order.
const SAME_PLACE: f64 = 0.01;

/// Whether `d`'s segments are numbered along one line, with locks or texts of their own.
fn numbered(d: &Dimension) -> bool {
    matches!(d.kind, DimKind::Aligned | DimKind::Linear) && !(d.locked.is_empty() && d.texts.is_empty())
}

/// The references of `stations`, in their order.
pub(crate) fn order(stations: &[(f64, Line, Reference)]) -> Vec<Reference> {
    stations.iter().map(|(_, _, r)| *r).collect()
}

/// Which segment of `stations` lies between references `a` and `b`: none where something else measured to does, or where one of
/// them isn't there (`Err`).
fn between(stations: &[(f64, Line, Reference)], a: &Reference, b: &Reference) -> Result<Option<usize>, ()> {
    let place = |r: &Reference| stations.iter().position(|(_, _, x)| x == r).ok_or(());
    let (i, j) = (place(a)?, place(b)?);
    let (i, j) = (i.min(j), i.max(j));
    if j == i + 1 {
        return Ok(Some(i));
    }
    let near = |x: &(f64, Line, Reference), y: usize| stations.get(y).is_some_and(|y| (x.0 - y.0).abs() <= SAME_PLACE);
    Ok(stations.windows(2).position(|w| near(&w[0], i) && near(&w[1], j)))
}

/// Dimension `d`, whose locks and segment texts are numbered along the references `was`, with them numbered along `stations`, as
/// it lies now: a segment is the one between its two references, not the second or the third of the string. One whose reference
/// is gone goes; so does a text whose two have another between them now. `None` where nothing changes; an error, the lock's
/// length, where a locked segment's two still are measured to and have another between them, unless `loose` lets the lock go.
pub(crate) fn renumbered(
    m: &Model,
    d: &Dimension,
    was: &[Reference],
    stations: &[(f64, Line, Reference)],
    loose: bool,
) -> Result<Option<Dimension>, f64> {
    let now = order(stations);
    let ends = |i: usize| Some((was.get(i)?, was.get(i + 1)?));
    if !numbered(d) || now == was {
        return Ok(None);
    }
    let mut out = d.clone();
    let (mut locks, mut taken) = (Vec::new(), std::collections::BTreeSet::new());
    for l in &d.locked {
        let Some((a, b)) = ends(l.segment) else { continue };
        let segment = match between(stations, a, b) {
            Ok(Some(i)) => i,
            // Kept equal, every segment is as long as the locked one: the lock holds whichever it is on.
            Ok(None) if d.equal => l.segment,
            Ok(None) if !loose => return Err(l.length),
            _ => continue,
        };
        if segment + 1 < now.len() && taken.insert(segment) {
            locks.push(crate::model::Lock { segment, length: l.length });
        }
    }
    locks.sort_by_key(|l| l.segment);
    out.locked = locks;
    // An ordinate's numbers are each a witness line's; a baseline's, each a witness line's from the first.
    let string = m.dimension_type(d).string;
    let place = |r: Option<&Reference>| r.and_then(|r| now.iter().position(|x| x == r));
    taken.clear();
    out.texts.retain_mut(|t| {
        let segment = match string {
            DimString::Ordinate => place(was.get(t.segment)),
            DimString::Baseline => place(was.get(t.segment + 1)).and_then(|i| i.checked_sub(1)),
            DimString::Continuous => ends(t.segment).and_then(|(a, b)| between(stations, a, b).ok().flatten()),
        };
        segment.filter(|i| taken.insert(*i)).map(|i| t.segment = i).is_some()
    });
    out.texts.sort_by_key(|t| t.segment);
    Ok((out != *d).then_some(out))
}

/// What the reply warns of the dimensions still there whose locks or typed texts went with an element the command deleted, which
/// they measured to: on another view, nothing else would say it. One line, however many there are, and what `dimensions_lost` holds of
/// each, as [`drop_lost_lines`] gives it.
pub(crate) fn unlocked(m: &Model, before: &Model) -> (Option<String>, Vec<serde_json::Value>) {
    use crate::model::Element;
    let (mut locks, mut texts, mut lost) = (Vec::new(), Vec::new(), Vec::new());
    for id in m.lookup().dimensions() {
        let (Some(Element::Dimension(d)), Some(Element::Dimension(was))) = (m.elements.get(id), before.elements.get(id)) else { continue };
        let (lock, text) = (d.locked.len() < was.locked.len(), d.texts.len() < was.texts.len());
        if !(lock || text) || !was.refs.iter().any(|r| r.link.is_none() && !m.elements.contains_key(r.target())) {
            continue;
        }
        let place = d.view.and_then(|v| m.view_name(v)).map(|v| format!(" in {v}")).unwrap_or_default();
        for (_, list) in [(lock, &mut locks), (text, &mut texts)].into_iter().filter(|(went, _)| *went) {
            list.push(format!("{id}{place}"));
        }
        let on: Vec<crate::model::Id> = d.refs.iter().filter_map(|r| m.elements.id(r.target())).collect();
        lost.push(serde_json::json!({"id": id, "view": m.elements.id(d.view.unwrap_or(d.level)), "on": on, "deleted": false}));
    }
    let said = |list: &[String], what: &str| {
        let more = list.len().saturating_sub(5);
        let named = list.iter().take(5).cloned().collect::<Vec<_>>().join(", ");
        let rest = if more > 0 { format!(" and {more} more") } else { String::new() };
        let s = if list.len() == 1 { "" } else { "s" };
        (!list.is_empty()).then(|| format!("dimension{s} {named}{rest} lost {what} with what it was on"))
    };
    let all: Vec<String> = [said(&locks, "a lock"), said(&texts, "a typed text")].into_iter().flatten().collect();
    ((!all.is_empty()).then(|| all.join("; ")), lost)
}

/// Why dimension `id` can't keep its lock of `length`: something it measures to has come between the locked two.
pub(crate) fn parted(id: crate::model::Id, length: f64) -> String {
    format!(
        "dimension {id}'s constraints can't be kept: something else it measures to would stand between the ends of its locked segment \
         of {} mm; unlock that segment, or take the reference between out of the dimension",
        crate::commands::hundredth(length)
    )
}

/// The dimensions whose locks and segment texts what the command changed may have numbered otherwise: those with any, that it
/// changed or that measure, themselves or through what holds it (a door's wall), to an element it changed.
fn renumbering(m: &Model, before: &Model) -> Vec<(crate::model::Id, Dimension)> {
    use crate::model::Element;
    let lookup = m.lookup();
    let mut dims: Vec<(crate::model::Id, Dimension)> = lookup
        .dimensions()
        .filter_map(|id| match (m.elements.get(id), before.elements.get(id)) {
            // Locks and texts the command itself numbered anew are as it numbered them.
            (Some(Element::Dimension(d)), Some(Element::Dimension(was))) if numbered(d) && numbered(was) => {
                let locks = d.locked.iter().map(|l| l.segment).eq(was.locked.iter().map(|l| l.segment));
                let texts = d.texts.iter().map(|t| t.segment).eq(was.texts.iter().map(|t| t.segment));
                (locks && texts).then(|| (id, d.clone()))
            }
            _ => None,
        })
        .collect();
    if dims.is_empty() {
        return dims;
    }
    if let crate::ids::Changed::Ids(ids) = m.changed_since(before) {
        let mut touched = ids.clone();
        let mut frontier: Vec<_> = ids.iter().filter_map(|id| m.elements.guid(*id).or_else(|| before.elements.guid(*id))).collect();
        while let Some(g) = frontier.pop() {
            for id in lookup.referrers(&g) {
                if touched.insert(id) {
                    frontier.extend(m.elements.guid(id));
                }
            }
        }
        dims.retain(|(id, _)| touched.contains(id));
    }
    dims
}

/// After a command changed `before` into the session's model, each dimension's locks and segment texts stay on the two
/// references they were put between, wherever along the string those stand now: one before them deleted, moved past them or
/// added, or the string mirrored or turned about.
pub(crate) fn renumber(s: &mut crate::engine::Session, before: &Model) -> Result<(), String> {
    use crate::model::Element;
    let dims = renumbering(&s.model, before);
    // This model's stations first, then the one's before: each keeps its families' shapes, one model's at a time.
    let now: Vec<_> = dims.iter().map(|(_, d)| s.model.stations(d).1).collect();
    let mut changed = Vec::new();
    for ((id, d), stations) in dims.into_iter().zip(now) {
        let Some(Element::Dimension(old)) = before.elements.get(id) else { continue };
        let mut was = order(&before.stations(old).1);
        let same = old.refs.len() == d.refs.len() && old.refs.iter().zip(&d.refs).all(|(a, b)| a.target() == b.target());
        if same {
            // A reference may be spelled otherwise now: a mirrored wall's start is its end.
            for r in &mut was {
                *r = old.refs.iter().position(|x| x == r).and_then(|i| d.refs.get(i)).copied().unwrap_or(*r);
            }
        }
        // References given anew say what the string is; a lock whose two they part goes, as it does when they are edited.
        match renumbered(&s.model, &d, &was, &stations, !same && d.refs.iter().any(|r| !old.refs.contains(r))) {
            Ok(Some(d)) => changed.push((id, d)),
            Ok(None) => {}
            Err(length) => return Err(parted(id, length)),
        }
    }
    if !changed.is_empty() {
        let m = s.model_mut();
        for (id, d) in changed {
            m.elements.insert(id, Element::Dimension(d));
        }
    }
    Ok(())
}

/// A dimension that measured to what the command took away from under it (a wall given another type, or its type's layers
/// changed; a component, a door or a window given another family, or its family edited) loses that reference with a warning
/// rather than have the edit refused; left with fewer than two, it is deleted. In the command's step. Says what went, for the
/// reply's `warning`. Only a reference that was measured before the command goes: a command that names a line an element hasn't
/// is still refused, and what is only out of a view's sight stays. With the words, what the reply's `dimensions_lost` holds:
/// `{id, view, on, deleted}` for each, `on` the elements it measured to.
pub(crate) fn drop_lost_lines(s: &mut crate::engine::Session, before: &Model) -> (Vec<String>, Vec<serde_json::Value>) {
    let lost = |m: &Model, r: &Reference| match r.face {
        _ if r.link.is_some() => false,
        Face::Layer(_) | Face::LayerInside(_) => {
            m.wall(r.id).is_some_and(|w| matches!(crate::walls::reference_offset(m, w, r.face), Some(Err(_))))
        }
        f if f.of_family() => m.elements.get(r.id).is_some() && !m.has_family_part(r.id, f),
        _ => false,
    };
    let respelled = s.model.respellings(Some(before));
    if !respelled.is_empty() {
        let m = s.model_mut();
        for (id, d) in respelled {
            m.elements.insert(id, crate::model::Element::Dimension(d));
        }
    }
    // What this model lost first, then which of it the one before had: each keeps its families' shapes, one model's at a time.
    let mut hit: Vec<(crate::model::Id, Vec<Reference>)> = Vec::new();
    for id in s.model.lookup().dimensions() {
        let (Some(crate::model::Element::Dimension(d)), Some(crate::model::Element::Dimension(was))) =
            (s.model.elements.get(id), before.elements.get(id))
        else {
            continue;
        };
        let gone: Vec<Reference> = d.refs.iter().filter(|r| was.refs.contains(r) && lost(&s.model, r)).copied().collect();
        if !gone.is_empty() {
            hit.push((id, gone));
        }
    }
    for (_, gone) in &mut hit {
        gone.retain(|r| !lost(before, r));
    }
    hit.retain(|(_, gone)| !gone.is_empty());
    let (mut said, mut list) = (Vec::new(), Vec::new());
    for (id, gone) in hit {
        let Some(crate::model::Element::Dimension(d)) = s.model.elements.get(id) else { continue };
        let mut d = d.clone();
        let what = lost_words(&s.model, id, &d, &gone);
        let on: Vec<crate::model::Id> = d.refs.iter().filter_map(|r| s.model.elements.id(r.target())).collect();
        let view = s.model.elements.id(d.view.unwrap_or(d.level));
        let told = |deleted: bool| serde_json::json!({"id": id, "view": view, "on": on, "deleted": deleted});
        let left = d.refs.iter().filter(|r| !gone.contains(r)).copied().collect();
        d.measure(left);
        if d.refs.len() < 2 {
            if crate::commands::delete(s, &serde_json::json!({"ids": [id]})).is_ok() {
                said.push(format!("{what}, and is deleted"));
                list.push(told(true));
            }
        } else {
            // Its locks and segment texts follow the pairs of references they were on; those of a pair that lost one go.
            let Some(crate::model::Element::Dimension(old)) = before.elements.get(id) else { continue };
            let (old_st, new_st) = (before.stations(old).1, s.model.stations(&d).1);
            let pair = |i: usize| Some((old_st.get(i)?.2, old_st.get(i + 1)?.2));
            d.locked.retain_mut(|l| {
                let found = pair(l.segment).and_then(|(a, b)| crate::commands::segment_of(&new_st, &a, &b));
                found.map(|at| l.segment = at).is_some()
            });
            d.texts.retain_mut(|t| {
                let found = pair(t.segment).and_then(|(a, b)| crate::commands::segment_of(&new_st, &a, &b));
                found.map(|at| t.segment = at).is_some()
            });
            d.equal = d.equal && new_st.len() > 2;
            s.model_mut().elements.insert(id, crate::model::Element::Dimension(d));
            said.push(format!("{what}: it lost that reference"));
            list.push(told(false));
        }
    }
    // Many at once are one line: how many, and which.
    if said.len() > 2 {
        let ids = |deleted: bool| -> Vec<String> {
            list.iter().filter(|l| l["deleted"] == deleted).filter_map(|l| l["id"].as_u64()).map(|id| id.to_string()).collect()
        };
        let (kept, gone) = (ids(false), ids(true));
        let mut one = format!("{} dimensions lost a line they measured to", said.len());
        if !kept.is_empty() {
            one += &format!("; still there: {}", kept.join(", "));
        }
        if !gone.is_empty() {
            one += &format!("; deleted, with fewer than two lines left: {}", gone.join(", "));
        }
        said = vec![one];
    }
    (said, list)
}

/// What dimension `d` measured to that is gone, `gone`, in words: which dimension, in which view, and on what.
fn lost_words(m: &Model, id: crate::model::Id, d: &Dimension, gone: &[Reference]) -> String {
    let Some(part) = gone.iter().find(|r| r.face.of_family()) else {
        return format!("dimension {id} measured to a wall layer its new type doesn't have");
    };
    let place = d.view.and_then(|v| m.view_name(v)).map(|v| format!(" in {v}")).unwrap_or_default();
    let of = m.elements.get(part.id).map_or("element", crate::model::Element::category);
    format!("dimension {id}{place} measured to a {} {of} {} doesn't have any more", part.face.name(), m.shown(part.id))
}

/// Of element `id`'s round lines a dimension of `kind` measures (radial and diameter: a round column's edge, a curved
/// wall's centre line or faces, a circle or an arc; arc length: a curved wall's or an arc), the one passing nearest `p`.
pub fn round_at(m: &Model, id: impl Key, p: P2, kind: DimKind) -> Option<Reference> {
    let id = m.guid(id);
    [Face::Centre, Face::Left, Face::Right]
        .into_iter()
        .map(|face| Reference::line(id, face))
        .filter_map(|r| {
            let (c, radius) = match kind {
                DimKind::ArcLength => m.reference_sweep(&r).ok().map(|(c, radius, _, _)| (c, radius))?,
                _ => m.reference_arc(&r).ok()?,
            };
            Some((r, (p.dist(c) - radius).abs()))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(r, _)| r)
}

/// Of element `id`'s ends, the one within `near` mm of `p` that lies on the arc `arc` measures along: where an arc length
/// dimension between two points starts or ends.
pub fn arc_point(m: &Model, arc: &Reference, id: impl Key, p: P2, near: f64) -> Option<Reference> {
    let (c, radius, _, _) = m.reference_sweep(arc).ok()?;
    let (r, d) = m.endpoint_at(id, p)?;
    let q = m.reference_point(&r).ok()?;
    (d <= near && (q.dist(c) - radius).abs() <= crate::model::TOL).then_some(r)
}

#[cfg(test)]
mod prefer_tests {
    use super::*;
    use crate::engine::Session;
    use serde_json::json;

    #[test]
    fn a_click_over_a_wall_takes_the_line_prefer_names_nearest_it() {
        let mut s = Session::new();
        let layers = json!([
            {"function": "finish", "thickness": 100},
            {"function": "substrate", "thickness": 20},
            {"function": "structure", "thickness": 140},
            {"function": "finish", "thickness": 20}
        ]);
        s.execute("type", &json!({"category": "wall", "name": "Studs", "layers": layers})).unwrap();
        // Running east, so its exterior (left) is north: the exterior face at y 140, the studs from y 20 down to y -120.
        let r = s.execute("wall", &json!({"points": [[0, 0], [5000, 0]], "type": "Studs"})).unwrap();
        let wall = r["ids"][0].as_u64().unwrap();
        let any = |_: (P2, P2)| true;
        let pick = |prefer, y| preferred(&s.model, wall, P2(2500.0, y), prefer, any).map(|r| r.face);
        assert_eq!(pick(Prefer::WallCentrelines, 130.0), Some(Face::Centre));
        assert_eq!(pick(Prefer::WallFaces, 30.0), Some(Face::Left), "the nearer finish face");
        assert_eq!(pick(Prefer::WallFaces, -30.0), Some(Face::Right));
        assert_eq!(pick(Prefer::CoreCentre, 130.0), Some(Face::CoreCentre));
        assert_eq!(pick(Prefer::CoreFaces, 100.0), Some(Face::CoreLeft), "the studs' exterior face");
        assert_eq!(pick(Prefer::CoreFaces, -100.0), Some(Face::CoreRight));
        // Not a wall: nothing.
        let grid = s.execute("grid", &json!({"start": [0, 1000], "end": [5000, 1000]})).unwrap()["id"].as_u64().unwrap();
        assert_eq!(preferred(&s.model, grid, P2(0.0, 1000.0), Prefer::WallFaces, any), None);
        // `keep` takes none: nothing.
        assert_eq!(preferred(&s.model, wall, P2(0.0, 0.0), Prefer::WallFaces, |_| false), None);
    }
}

#[cfg(test)]
mod signs_tests {
    use super::*;
    use crate::units::Units;

    #[test]
    fn a_project_sign_writes_positives_and_zero_as_its_two_lists_say() {
        let m = Units::Metres;
        let signs = |positive, zero| Signs { positive, zero, ..Signs::default() };
        assert_eq!(signed(m, Some(3), &signs(PositiveSign::Always, ZeroSign::Signed), 3600.0), "+3.600");
        assert_eq!(signed(m, Some(3), &signs(PositiveSign::Never, ZeroSign::Signed), 3600.0), "3.600");
        assert_eq!(signed(m, Some(3), &signs(PositiveSign::Always, ZeroSign::Plain), 0.0), "0.000");
        assert_eq!(signed(m, Some(3), &signs(PositiveSign::Never, ZeroSign::Signed), 0.0), "±0.000");
        assert_eq!(signed(m, Some(3), &signs(PositiveSign::Never, ZeroSign::Plain), -450.0), "-0.450");
    }

    #[test]
    fn rounding_comes_before_the_sign_so_almost_nothing_is_zero() {
        let signs = Signs::default();
        assert_eq!(signed(Units::Metres, Some(3), &signs, -0.4), "±0.000");
        assert_eq!(signed(Units::Metres, Some(3), &signs, -0.5), "-0.001");
    }

    #[test]
    fn a_suffix_sign_and_its_text_write_dutch_elevations() {
        let signs =
            |positive, zero, suffix, text: &str| Signs { positive, zero, suffix, text: (!text.is_empty()).then(|| text.to_string()) };
        // Above PEIL, below it, and the datum itself, as Dutch drawings write them: 3000+P, 800-P, 0.
        assert_eq!(signed(Units::Millimetres, None, &signs(PositiveSign::Always, ZeroSign::Plain, true, "P"), 3000.0), "3000+P");
        assert_eq!(signed(Units::Millimetres, None, &signs(PositiveSign::Always, ZeroSign::Plain, true, "P"), -800.0), "800-P");
        assert_eq!(signed(Units::Millimetres, None, &signs(PositiveSign::Always, ZeroSign::Plain, true, "P"), 0.0), "0");
        // Before the number, the text leads and the sign follows it: P+3000.
        assert_eq!(signed(Units::Millimetres, None, &signs(PositiveSign::Always, ZeroSign::Plain, false, "P"), 3000.0), "P+3000");
        // No text, no mark.
        assert_eq!(signed(Units::Millimetres, None, &signs(PositiveSign::Always, ZeroSign::Plain, true, ""), 3000.0), "3000+");
    }
}
