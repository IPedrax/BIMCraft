//! Slanted columns, curved and sloped beams, and how their ends are cut: what an element says of it ([`Slant`], [`Curve`]),
//! and the solid, the plan outline, the cut and the length that follow, over the geometry of `member_axis.rs`.
//!
//! A member that says none of it is *plain*, and nothing here is asked of it: it is the prism it always was. One that does is
//! *shaped* ([`Model::is_shaped`]): what draws, measures or cuts it takes its solids ([`Model::member_solids`]), each piece of
//! its section carried along its line. A stacked one is shaped by parts, as [`Model::member_parts`] gives them: each stands on
//! its own share of the line, so what is right for one is right for each. A shaped beam's ends are its own cuts: it mitres
//! against no other.

use std::borrow::Cow;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::geom::{self, P2};
use crate::lines::{HIDDEN_PATTERN, SOLID};
use crate::member_axis::{Bow, Cut, Hold, Loft, MAX_ARCH, MAX_LEAN, MAX_TURN, P3, Path};
use crate::model::{Column, ColumnType, Element, Justify, Model, Run, TOL, heading};
use crate::profiles::Profile;
use crate::segments::is_zero;

/// Corners a round section has, as its plan outline does.
const ROUND: u32 = 24;

/// What a column type's `above_cut` is where a plan shows nothing of its columns over the cut plane.
pub const NOT_SHOWN: &str = "none";

/// Whether column type `t` (of `who`) names a line pattern there is for what is over the cut plane; only a type that `takes`
/// one may, and no segment of it by itself.
pub(crate) fn check_above_cut(m: &Model, who: &str, t: &ColumnType, takes: bool) -> Result<(), String> {
    if t.segments.iter().any(|s| s.above_cut.is_some()) {
        return Err(format!("{who}: `above_cut` is the whole type's, not a segment's"));
    }
    let Some(p) = &t.above_cut else { return Ok(()) };
    if !takes {
        return Err(format!("{who}: only a column's type has an `above_cut`"));
    }
    if p == NOT_SHOWN || p == SOLID || m.line_patterns.contains_key(p) {
        return Ok(());
    }
    let there: Vec<&str> = m.line_patterns.keys().map(String::as_str).collect();
    Err(format!("{who}: there's no line pattern `{p}` for `above_cut` (there are: {NOT_SHOWN}, {SOLID}, {})", there.join(", ")))
}

/// How a column leans, and how its ends are cut (none: level).
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Slant {
    /// From upright, degrees.
    #[serde(skip_serializing_if = "is_zero")]
    pub angle: f64,
    /// Which way its top goes, degrees counter-clockwise from its own width's direction: it turns with the column.
    #[serde(skip_serializing_if = "is_zero")]
    pub toward: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub base: Option<Cut>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub top: Option<Cut>,
}

/// The arc a beam bows in, and how its ends are cut (none: upright).
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Curve {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bow: Option<Bow>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub start: Option<Cut>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub end: Option<Cut>,
}

/// `cut` leaning the other way about the section's depth (`across`), or else about its width.
fn turned_over(cut: Option<Cut>, across: bool) -> Option<Cut> {
    cut.map(|c| match c {
        Cut::Angle { turn, tilt } if across => Cut::Angle { turn: 0.0 - turn, tilt },
        Cut::Angle { turn, tilt } => Cut::Angle { turn, tilt: 0.0 - tilt },
        c => c,
    })
}

impl Slant {
    pub fn is_plain(&self) -> bool {
        self.angle == 0.0 && self.base.is_none() && self.top.is_none()
    }

    /// As a mirror in plan leaves it: its right still faces along its angle, its front and its back trade places.
    pub fn mirrored(self) -> Slant {
        let toward = (0.0 - self.toward).rem_euclid(360.0);
        Slant { toward, base: turned_over(self.base, false), top: turned_over(self.top, false), ..self }
    }
}

impl Curve {
    pub fn is_plain(&self) -> bool {
        self.bow.is_none() && self.start.is_none() && self.end.is_none()
    }

    /// How far it arches over the line between its ends, `chord` mm long: under 0 it hangs, and in plan it does neither.
    pub fn arch(&self, chord: f64) -> f64 {
        self.bow.filter(|b| b.upright).map_or(0.0, |b| chord / 2.0 * (b.turn.to_radians() / 4.0).tan())
    }

    /// As a mirror in plan leaves it, its start and its end still the ones they were.
    pub fn mirrored(self) -> Curve {
        let bow = self.bow.map(|b| if b.upright { b } else { Bow { turn: -b.turn, ..b } });
        Curve { bow, start: turned_over(self.start, true), end: turned_over(self.end, true) }
    }

    /// As its beam run the other way has it.
    pub fn reversed(self) -> Curve {
        // The other way along, across is turned over and up is not; and the end that faced on faces back.
        let back = |cut| turned_over(cut, false);
        let bow = self.bow.map(|b| if b.upright { b } else { Bow { turn: -b.turn, ..b } });
        Curve { bow, start: back(self.end), end: back(self.start) }
    }
}

/// Why a cut isn't one, if it isn't.
fn check_cut(who: &str, which: &str, cut: Option<Cut>) -> Result<(), String> {
    if let Some(Cut::Angle { turn, tilt }) = cut {
        for (what, x) in [("turn", turn), ("tilt", tilt)] {
            if !(x.is_finite() && x.abs() <= crate::member_axis::MAX_CUT) {
                return Err(format!("{who}: its {which}'s `{what}` is up to {}° either way, got {x}", crate::member_axis::MAX_CUT));
            }
        }
    }
    Ok(())
}

/// Why column `e` can't lean or be cut as it says, if it can't.
pub(crate) fn check_column(m: &Model, who: &str, e: &Element, c: &Column) -> Result<(), String> {
    let s = &c.slant;
    if !(s.angle.is_finite() && (0.0..=MAX_LEAN).contains(&s.angle)) {
        return Err(format!("{who}: it leans 0 to {MAX_LEAN}° from upright, got {}; past that it is a beam", s.angle));
    }
    if !(s.toward.is_finite() && s.toward.abs() <= crate::model::MAX_COORD) {
        return Err(format!("{who}: the way it leans is a number of degrees, got {}", s.toward));
    }
    if s.is_plain() {
        return Ok(());
    }
    if matches!(e, Element::Footing(_)) {
        return Err(format!("{who}: a footing neither leans nor has its ends cut"));
    }
    if c.attach_top.is_some() || c.attach_base.is_some() {
        return Err(format!("{who}: a column that leans or has its ends cut can't be attached to a roof or a floor: detach it first"));
    }
    if m.is_member_family(e) {
        return Err(format!("{who}: a column of a family is as the family was modelled: it neither leans nor has its ends cut"));
    }
    for (which, cut) in [("base", s.base), ("top", s.top)] {
        check_cut(who, which, cut)?;
        if cut == Some(Cut::Plumb) {
            return Err(format!("{who}: a column's {which} is cut square, level or at an angle, not plumb"));
        }
    }
    stands(m, who, e)
}

/// Why run `r`, of `e`, can't bow or be cut as it says, if it can't.
pub(crate) fn check_run(m: &Model, who: &str, e: &Element, r: &Run) -> Result<(), String> {
    let c = &r.curve;
    if c.is_plain() {
        return Ok(());
    }
    if !matches!(e, Element::Beam(_)) {
        return Err(format!("{who}: only a beam bows or has its ends cut, not a {}", e.category()));
    }
    if m.is_member_family(e) {
        return Err(format!("{who}: a beam of a family is as the family was modelled: it neither bows nor has its ends cut"));
    }
    if let Some(b) = c.bow {
        let most = if b.upright { MAX_ARCH } else { MAX_TURN };
        if !(b.turn.is_finite() && b.turn != 0.0 && b.turn.abs() <= most) {
            return Err(format!("{who}: its bow turns up to {most}° either way and not 0, got {}", b.turn));
        }
    }
    for (which, cut) in [("start", c.start), ("end", c.end)] {
        check_cut(who, which, cut)?;
        if cut == Some(Cut::Level) {
            return Err(format!("{who}: a beam's {which} is cut square, plumb or at an angle, not level"));
        }
    }
    stands(m, who, e)
}

/// Each part of `e` has a solid.
fn stands(m: &Model, who: &str, e: &Element) -> Result<(), String> {
    let short = || format!("{who}: its two ends' cuts leave nothing of it between them, or lean too far: make it longer or cut it squarer");
    for part in m.member_parts(e) {
        let path = m.member_path(&part).ok_or_else(|| format!("{who}: it has no line to follow; its ends are too close"))?;
        // Bent tighter than its own section reaches, it would run through itself.
        if let Element::Beam(r) = &*part
            && let Some(b) = r.curve.bow
        {
            let chord = if b.upright { r.start.dist(r.end).hypot(rise(r)) } else { r.start.dist(r.end) };
            let radius = chord / 2.0 / (b.turn.to_radians().abs() / 2.0).sin();
            let (w, d) = m.run_type(&part).map_or((0.0, 0.0), |t| (t.width, t.depth));
            let reach = if b.upright { d } else { w / 2.0 };
            if radius <= reach {
                return Err(format!("{who}: it bows round a radius of {radius:.0} mm, tighter than its section reaches ({reach:.0} mm)"));
            }
        }
        let ring = m.section_frame(&part);
        path.loft(&ring, m.member_cuts(&part)).ok_or_else(short)?;
    }
    Ok(())
}

fn rise(r: &Run) -> f64 {
    r.end_offset.unwrap_or(r.offset) - r.offset
}

fn circle(r: f64) -> Vec<P2> {
    (0..ROUND).map(|i| heading(f64::from(i) * 360.0 / f64::from(ROUND)) * r).collect()
}

fn rect(w: f64, d: f64) -> Vec<P2> {
    vec![P2(-w / 2.0, -d / 2.0), P2(w / 2.0, -d / 2.0), P2(w / 2.0, d / 2.0), P2(-w / 2.0, d / 2.0)]
}

/// A cut as a command says it: `square`, `level`, `plumb`, or `{turn?, tilt?}` in degrees; null, as it is unless told.
fn cut_param(c: &str, k: &str, v: &Value) -> Result<Option<Cut>, String> {
    let angles = |v: &Value| -> Result<Option<Cut>, String> {
        crate::commands::only(c, v, &["turn", "tilt"])?;
        let of = |k| crate::commands::num(c, v, k).map(|x| x.unwrap_or(0.0));
        Ok(Some(Cut::Angle { turn: of("turn")?, tilt: of("tilt")? }))
    };
    match v {
        Value::Null => Ok(None),
        Value::String(s) if s == "square" => Ok(Some(Cut::Square)),
        Value::String(s) if s == "level" => Ok(Some(Cut::Level)),
        Value::String(s) if s == "plumb" => Ok(Some(Cut::Plumb)),
        Value::Object(o) => angles(o.get("angle").filter(|a| a.is_object()).unwrap_or(v)),
        _ => Err(format!("{c}: `{k}` is \"square\", \"level\", \"plumb\" or {{turn?, tilt?}} in degrees, got {v}")),
    }
}

/// `v`, a column's `slant`, over what column `e` has: what it doesn't name stays, and null stands it upright, its ends level.
pub(crate) fn slant_param(c: &str, m: &Model, v: Option<&Value>, e: &Element) -> Result<Slant, String> {
    let old = e.column().map(|c| c.slant).unwrap_or_default();
    let v = match v {
        None => return Ok(old),
        Some(Value::Null) => return Ok(Slant::default()),
        Some(v) => v,
    };
    crate::commands::only(c, v, &["angle", "toward", "to", "base", "top"])?;
    let mut out = old;
    if let Some(to) = v.get("to").filter(|v| !v.is_null()) {
        if ["angle", "toward"].iter().any(|k| v.get(*k).is_some_and(|x| !x.is_null())) {
            return Err(format!("{c}: a `slant` is `angle` and `toward`, or `to`, the point its top is over, not both"));
        }
        let to: P2 = serde_json::from_value(to.clone()).map_err(|_| format!("{c}: `to` is a point [x, y], got {to}"))?;
        let (lo, hi) = m.column_span(e);
        let (at, turned) = e.column().map(|c| (c.at, c.angle)).unwrap_or_default();
        let way = to - at;
        out.angle = (way.length().atan2(hi - lo).to_degrees() * 1e9).round() / 1e9;
        let toward = if way.length() > TOL { way.1.atan2(way.0).to_degrees() - turned } else { 0.0 };
        out.toward = ((toward * 1e9).round() / 1e9).rem_euclid(360.0);
    }
    if let Some(a) = crate::commands::num(c, v, "angle")? {
        out.angle = a;
    }
    if let Some(a) = crate::commands::num(c, v, "toward")? {
        out.toward = a;
    }
    if out.angle == 0.0 {
        out.toward = 0.0;
    }
    if let Some(cut) = v.get("base") {
        out.base = cut_param(c, "base", cut)?;
    }
    if let Some(cut) = v.get("top") {
        out.top = cut_param(c, "top", cut)?;
    }
    Ok(out)
}

/// `v`, a beam's `curve`, over `old`: what it doesn't name stays, and null makes it straight, its ends upright.
pub(crate) fn curve_param(c: &str, v: Option<&Value>, old: Curve) -> Result<Curve, String> {
    let v = match v {
        None => return Ok(old),
        Some(Value::Null) => return Ok(Curve::default()),
        Some(v) => v,
    };
    crate::commands::only(c, v, &["bow", "start", "end"])?;
    let mut out = old;
    match v.get("bow") {
        None => {}
        Some(Value::Null) => out.bow = None,
        Some(Value::Number(n)) => out.bow = n.as_f64().filter(|t| *t != 0.0).map(|turn| Bow { turn, upright: false }),
        Some(b) => {
            let bow: Bow = serde_json::from_value(b.clone())
                .map_err(|e| format!("{c}: `bow` is the degrees it turns, {{turn, upright?}}, or null: {e}"))?;
            out.bow = Some(bow).filter(|b| b.turn != 0.0);
        }
    }
    if let Some(cut) = v.get("start") {
        out.start = cut_param(c, "start", cut)?;
    }
    if let Some(cut) = v.get("end") {
        out.end = cut_param(c, "end", cut)?;
    }
    Ok(out)
}

impl Column {
    /// How far its line goes in plan for each mm it rises.
    pub fn lean(&self) -> P2 {
        if self.slant.angle == 0.0 {
            return P2(0.0, 0.0);
        }
        heading(self.angle + self.slant.toward) * self.slant.angle.to_radians().tan()
    }
}

impl Model {
    /// Whether column or beam `e` leans, bows or has an end cut its own way: not the plain prism.
    pub fn is_shaped(&self, e: &Element) -> bool {
        match e {
            Element::Column(c) | Element::StructuralColumn(c) => !c.slant.is_plain(),
            Element::Beam(r) => !r.curve.is_plain(),
            _ => false,
        }
    }

    /// The line pattern a plan draws what of column `e` is over its cut plane in, by name ([`SOLID`] for a solid line): its
    /// type's, or the project's `Hidden`. None, it isn't drawn, or `e` is no column.
    pub fn above_cut(&self, e: &Element) -> Option<String> {
        let t = self.column_type(e)?;
        let named = t.above_cut.clone().unwrap_or_else(|| self.language.word(HIDDEN_PATTERN).to_string());
        Some(named).filter(|n| n != NOT_SHOWN)
    }

    /// Whether a plan may see `e` past the outline its cut plane cuts of it: one that is shaped, and a column of several segments,
    /// whose sections differ.
    pub fn reaches_past_its_cut(&self, e: &Element) -> bool {
        !self.is_member_family(e) && (self.is_shaped(e) || (e.column().is_some() && self.segment_count(e) > 1))
    }

    /// Where column `e`'s line is in plan at height `z`: where it stands, unless it leans.
    pub fn column_at(&self, e: &Element, z: f64) -> P2 {
        let Some(c) = e.column() else { return P2(0.0, 0.0) };
        if c.slant.angle == 0.0 { c.at } else { c.at + c.lean() * (z - self.column_span(e).0) }
    }

    /// The line member `e` (one of a single section, or a part) follows: a column's middle, or a beam's line of its section its
    /// heights are of (`justify`), with its extensions.
    pub fn member_path(&self, e: &Element) -> Option<Path> {
        match e {
            Element::Column(c) | Element::StructuralColumn(c) => {
                let (z0, z1) = self.column_span(e);
                let to = c.at + c.lean() * (z1 - z0);
                Path::new([c.at.0, c.at.1, z0], [to.0, to.1, z1], None, Hold::Width(heading(c.angle)))
            }
            Element::Beam(r) => {
                let z = self.elevation(r.level) + r.offset;
                let (a, b) = ([r.start.0, r.start.1, z], [r.end.0, r.end.1, z + rise(r)]);
                Path::new(a, b, r.curve.bow, Hold::Upright)?.extended(r.start_extension, r.end_extension)
            }
            _ => None,
        }
    }

    /// How part `e`'s two ends are cut, its base or its start first.
    pub fn member_cuts(&self, e: &Element) -> [Cut; 2] {
        match e {
            Element::Column(c) | Element::StructuralColumn(c) => [c.slant.base, c.slant.top].map(|x| x.unwrap_or(Cut::Level)),
            Element::Beam(r) => {
                // An arch may leave its end steeply, where an upright cut would run along it.
                let own = if r.curve.bow.is_some_and(|b| b.upright) { Cut::Square } else { Cut::Plumb };
                [r.curve.start, r.curve.end].map(|x| x.unwrap_or(own))
            }
            _ => [Cut::Square; 2],
        }
    }

    /// What of the section is on the line: its middle, or a beam's top or bottom, where its heights are of that.
    fn section_shift(&self, e: &Element) -> P2 {
        let Element::Beam(r) = e else { return P2(0.0, 0.0) };
        let half = self.run_type(e).map_or(0.0, |t| if t.round { t.width } else { t.depth }) / 2.0;
        P2(
            0.0,
            match r.justify {
                Justify::Top => -half,
                Justify::Centre => 0.0,
                Justify::Bottom => half,
            },
        )
    }

    fn section_of(&self, e: &Element) -> Option<(f64, f64, bool, Option<Cow<'_, Profile>>)> {
        match e {
            Element::Column(_) | Element::StructuralColumn(_) => {
                self.column_type(e).map(|t| (t.width, t.depth, t.round, t.profile.as_ref().map(Cow::Borrowed)))
            }
            Element::Beam(_) => {
                self.run_type(e).map(|t| (t.width, if t.round { t.width } else { t.depth }, t.round, t.profile.as_ref().map(Cow::Borrowed)))
            }
            _ => None,
        }
    }

    /// The box round part `e`'s section, on its line.
    fn section_frame(&self, e: &Element) -> Vec<P2> {
        let Some((w, d, ..)) = self.section_of(e) else { return Vec::new() };
        let by = self.section_shift(e);
        rect(w, d).into_iter().map(|q| q + by).collect()
    }

    /// Part `e`'s section as the convex pieces it is made of, on its line.
    fn section_pieces(&self, e: &Element) -> Vec<Vec<P2>> {
        let Some((w, d, round, profile)) = self.section_of(e) else { return Vec::new() };
        let by = self.section_shift(e);
        let pieces = match profile {
            Some(p) => p.pieces(w, d).iter().map(|q| q.ring()).collect(),
            None if round => vec![circle(w / 2.0)],
            None => vec![rect(w, d)],
        };
        pieces.into_iter().map(|r| r.into_iter().map(|q| q + by).collect()).collect()
    }

    /// `ring` of part `e`'s section, about the section's middle, carried along its line.
    pub(crate) fn member_loft(&self, e: &Element, ring: &[P2]) -> Option<Loft> {
        let by = self.section_shift(e);
        let ring: Vec<P2> = ring.iter().map(|q| *q + by).collect();
        self.member_path(e)?.loft(&ring, self.member_cuts(e))
    }

    /// Shaped part `e`'s core, a solid for each convex piece of its section.
    pub fn member_solids(&self, e: &Element) -> Vec<Loft> {
        let (Some(path), cuts) = (self.member_path(e), self.member_cuts(e)) else { return Vec::new() };
        self.section_pieces(e).iter().filter_map(|ring| path.loft(ring, cuts)).collect()
    }

    /// Shaped part `e` stood up or laid out straight, as long as its line, at the origin of its level: what bars are worked out
    /// for, to be put back by [`Model::member_bent`].
    pub(crate) fn member_straight(&self, e: &Element) -> Option<Element> {
        let long = self.member_path(e)?.length();
        match e {
            Element::Column(c) | Element::StructuralColumn(c) => {
                let c = Column {
                    at: P2(0.0, 0.0),
                    angle: 0.0,
                    base_offset: 0.0,
                    top_level: None,
                    top_offset: 0.0,
                    height: long,
                    slant: Slant::default(),
                    ..c.clone()
                };
                Some(if matches!(e, Element::Column(_)) { Element::Column(c) } else { Element::StructuralColumn(c) })
            }
            Element::Beam(r) => Some(Element::Beam(Run {
                start: P2(0.0, 0.0),
                end: P2(long, 0.0),
                offset: 0.0,
                end_offset: None,
                start_extension: 0.0,
                end_extension: 0.0,
                curve: Curve::default(),
                ..r.clone()
            })),
            _ => None,
        }
    }

    /// `points` of a bar in [`Model::member_straight`]'s `e`, over its level, where they are in `e` itself: along its line, and
    /// between its two cuts, so what was inside the straight one is inside it. A long piece of a bar follows an arc.
    pub(crate) fn member_bent(&self, e: &Element, points: &[P3]) -> Option<Vec<P3>> {
        let path = self.member_path(e)?;
        let cuts = self.member_cuts(e);
        let upright = e.column().is_some();
        let level = self.level_of(e).map_or(0.0, |l| self.elevation(l));
        let (long, bowed) = (path.length(), path.stations.len() > 2);
        // The straight beam runs east on its own line; a column goes up from its foot.
        let local = |p: P3| if upright { (p[2], P2(p[0], p[1])) } else { (p[0], P2(p[1], p[2])) };
        let mut out: Vec<P3> = Vec::new();
        let mut before: Option<P3> = None;
        for &p in points {
            let pieces = match before {
                Some(q) if bowed => {
                    ((local(p).0 - local(q).0).abs() / (long / (path.stations.len() - 1) as f64)).ceil().clamp(1.0, 100.0) as usize
                }
                _ => 1,
            };
            for i in 1..=pieces {
                let t = i as f64 / pieces as f64;
                let from = before.unwrap_or(p);
                let (s, q) = local(std::array::from_fn(|k| from[k] + (p[k] - from[k]) * t));
                let at = path.within(s, q, cuts)?;
                out.push([at[0], at[1], at[2] - level]);
            }
            before = Some(p);
        }
        Some(out)
    }

    /// How long shaped or plain member `e` is along its line, mm.
    pub fn member_length(&self, e: &Element) -> f64 {
        match e {
            Element::Column(c) | Element::StructuralColumn(c) => {
                let (lo, hi) = self.column_span(e);
                (hi - lo) * c.lean().length().hypot(1.0)
            }
            Element::Beam(r) if r.curve.bow.is_some() => {
                let (plan, up) = (r.start.dist(r.end), rise(r));
                match r.curve.bow {
                    Some(b) if b.upright => crate::member_axis::arc_length(plan.hypot(up), b.turn),
                    Some(b) => crate::member_axis::arc_length(plan, b.turn).hypot(up),
                    None => plan.hypot(up),
                }
            }
            _ => self.run_geom(e).map_or(0.0, |g| g.length()),
        }
    }

    /// The lowest and the highest member `e` reaches: a shaped one's by its solids, a run's or a column's own else.
    pub fn member_heights(&self, e: &Element) -> Option<(f64, f64)> {
        if !self.is_shaped(e) {
            return if e.column().is_some() { Some(self.column_span(e)) } else { self.run_geom(e).map(|g| g.z_span()) };
        }
        let parts = self.member_parts(e);
        let points = parts.iter().filter_map(|p| self.member_path(p)?.loft(&self.section_frame(p), self.member_cuts(p)));
        let (lo, hi) = points
            .flat_map(|l| l.rings.into_iter().flatten())
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), p| (lo.min(p[2]), hi.max(p[2])));
        (lo <= hi).then_some((lo, hi))
    }

    /// Every corner shaped member `e` has, `by` mm of finish round it: what a box round it must hold.
    pub(crate) fn member_corners(&self, e: &Element, by: f64) -> Vec<P3> {
        let parts = self.member_parts(e);
        let grown = parts.iter().filter_map(|p| {
            let (w, d, ..) = self.section_of(p)?;
            self.member_loft(p, &rect(w + 2.0 * by, d + 2.0 * by))
        });
        grown.flat_map(|l| l.rings.into_iter().flatten()).collect()
    }

    /// How low `e`'s solids reach straight over or under `at`, mm over the project's zero: the underside of a beam that bows,
    /// arches or climbs. None where they don't stand.
    pub fn member_underside(&self, e: &Element, at: P2) -> Option<f64> {
        let mut low: Option<f64> = None;
        for [a, b, c] in self.member_solids(e).iter().flat_map(|l| l.triangles().0) {
            let (p, u, v) = (P2(a[0], a[1]), P2(b[0] - a[0], b[1] - a[1]), P2(c[0] - a[0], c[1] - a[1]));
            let whole = u.cross(v);
            // One that stands upright is met at its edges, which its neighbours have too.
            if whole.abs() <= 1e-9 {
                continue;
            }
            let (s, t) = ((at - p).cross(v) / whole, u.cross(at - p) / whole);
            if s >= -1e-9 && t >= -1e-9 && s + t <= 1.0 + 1e-9 {
                let z = a[2] + s * (b[2] - a[2]) + t * (c[2] - a[2]);
                low = Some(low.map_or(z, |l| l.min(z)));
            }
        }
        low
    }

    /// The middle of run `r`'s line, in plan: on its arc.
    pub fn run_middle(&self, r: &Run) -> P2 {
        let flat = |q: P2| [q.0, q.1, 0.0];
        let bow = r.curve.bow.filter(|b| !b.upright);
        crate::member_axis::arc_point(flat(r.start), flat(r.end), bow, 0.5).map_or(r.start, |q| P2(q[0], q[1]))
    }

    /// What run `e` covers in plan, bare: a shaped beam's by its shape.
    pub fn run_footprint(&self, e: &Element) -> Vec<P2> {
        if self.is_shaped(e) { self.member_footprint(e, 0.0) } else { self.run_geom(e).map_or_else(Vec::new, |g| g.footprint()) }
    }

    /// The line member `e` follows, in plan: straight, or its arc.
    pub fn member_line(&self, e: &Element) -> Vec<P2> {
        let parts = self.member_parts(e);
        let mut out: Vec<P2> =
            parts.iter().filter_map(|p| self.member_path(p)).flat_map(|p| p.stations).map(|s| P2(s.at[0], s.at[1])).collect();
        out.dedup_by(|a, b| a.dist(*b) <= TOL);
        out
    }

    /// What shaped member `e` covers in plan, `by` mm of finish round each side: a curved beam's strip follows its arc.
    pub fn member_footprint(&self, e: &Element, by: f64) -> Vec<P2> {
        let parts = self.member_parts(e);
        let mut sides: [Vec<P2>; 2] = Default::default();
        let mut all = Vec::new();
        for part in &parts {
            let Some((w, d, round, _)) = self.section_of(part) else { continue };
            let ring = if round && part.column().is_some() { circle(w / 2.0 + by) } else { rect(w + 2.0 * by, d + 2.0 * by) };
            let Some(loft) = self.member_loft(part, &ring) else { continue };
            let bowed = matches!(&**part, Element::Beam(r) if r.curve.bow.is_some_and(|b| !b.upright));
            if let (false, Some(r)) = (bowed, part.run()) {
                // Over a straight line it is a strip of its segment's own width: how far each side of it runs.
                let along = (r.end - r.start).unit();
                let out = P2(along.1, -along.0);
                let points: Vec<P2> = loft.rings.iter().flatten().map(|p| P2(p[0], p[1])).collect();
                for (side, way) in [(0, out), (1, out * -1.0)] {
                    let far = points.iter().map(|p| p.dot(way)).fold(f64::NEG_INFINITY, f64::max);
                    let on = points.iter().filter(|p| far - p.dot(way) <= TOL);
                    let first = on.clone().min_by(|a, b| a.dot(along).total_cmp(&b.dot(along))).copied();
                    let last = on.max_by(|a, b| a.dot(along).total_cmp(&b.dot(along))).copied();
                    let (Some(mut first), Some(last)) = (first, last) else { continue };
                    // Where an arch's segments meet, their joint tilts and one reaches over the other: the wider is seen whole.
                    if let Some(before) = sides[side].last_mut() {
                        let over = (*before - first).dot(along);
                        if over > 0.0 && before.dot(way) >= far {
                            first = first + along * over;
                        } else if over > 0.0 {
                            *before = *before - along * over;
                        }
                    }
                    sides[side].extend([first, last]);
                }
                continue;
            }
            if !bowed {
                all.extend(loft.rings.iter().flatten().map(|p| P2(p[0], p[1])));
                continue;
            }
            let middle = |r: &[P3]| r.iter().fold(P2(0.0, 0.0), |a, p| a + P2(p[0], p[1])) * (1.0 / r.len().max(1) as f64);
            let mids: Vec<P2> = loft.rings.iter().map(|r| middle(r)).collect();
            for (i, r) in loft.rings.iter().enumerate() {
                let (Some(before), Some(after)) = (mids.get(i.saturating_sub(1)), mids.get((i + 1).min(mids.len() - 1))) else { continue };
                let way = (*after - *before).unit();
                // A rectangle's left corners are its second and third, its right ones the others.
                for (side, corners) in [(0, [0, 3]), (1, [1, 2])] {
                    let mut pts: Vec<P2> = corners.iter().filter_map(|k| r.get(*k)).map(|p| P2(p[0], p[1])).collect();
                    pts.sort_by(|a, b| a.dot(way).total_cmp(&b.dot(way)));
                    pts.dedup_by(|a, b| a.dist(*b) <= TOL);
                    sides[side].extend(pts);
                }
            }
        }
        let [right, left] = sides;
        if right.is_empty() {
            return geom::hull(all);
        }
        let mut out = right;
        out.extend(left.into_iter().rev());
        out.dedup_by(|a, b| a.dist(*b) <= TOL);
        out
    }

    /// What the level plane at height `z` cuts of shaped member `e`, `by` mm of finish round each side: a ring for each piece
    /// it meets, a section's own outline (and its holes, with [`Model::member_holes_at`]) where it passes clear of the ends.
    pub fn member_cut_at(&self, e: &Element, z: f64, by: f64) -> Vec<Vec<P2>> {
        let mut out = Vec::new();
        for part in self.member_parts(e) {
            let Some((w, d, round, profile)) = self.section_of(&part) else { continue };
            let outline = match &profile {
                Some(p) => p.rings(w, d).into_iter().next().unwrap_or_default(),
                None if round => circle(w / 2.0 + by),
                None => rect(w + 2.0 * by, d + 2.0 * by),
            };
            if part.column().is_some()
                && let Some(ring) = self.member_loft(&part, &outline).and_then(|l| across(&l, z))
            {
                out.push(ring);
                continue;
            }
            let pieces =
                if profile.is_some() { self.member_solids(&part) } else { self.member_loft(&part, &outline).into_iter().collect() };
            out.extend(pieces.iter().flat_map(|l| slices(l, z)));
        }
        out
    }

    /// What of member `e` (shaped, or a stacked column) between heights `lo` and `hi` covers in plan, each part with `by` mm of
    /// finish round it: the outline of all of it together, or more than one where its parts stand apart. A plan draws by it what of one that
    /// its cut plane passes through is seen under the plane, and what is over it.
    pub fn member_between(&self, e: &Element, by: impl Fn(&Element) -> f64, lo: f64, hi: f64) -> Vec<Vec<P2>> {
        let mut out: Vec<Vec<P2>> = Vec::new();
        for part in self.member_parts(e) {
            let by = by(&part);
            let Some((w, d, round, profile)) = self.section_of(&part) else { continue };
            let solids = if profile.is_some() {
                self.member_solids(&part)
            } else {
                let outline = if round { circle(w / 2.0 + by) } else { rect(w + 2.0 * by, d + 2.0 * by) };
                self.member_loft(&part, &outline).into_iter().collect()
            };
            for stretch in solids.iter().flat_map(|l| l.rings.windows(2)) {
                let [a, b] = stretch else { continue };
                let mut pts: Vec<P2> = Vec::new();
                let mut edge = |p: P3, q: P3| {
                    if (lo..=hi).contains(&p[2]) {
                        pts.push(P2(p[0], p[1]));
                    }
                    for z in [lo, hi] {
                        if (p[2] < z) != (q[2] < z) {
                            let k = (z - p[2]) / (q[2] - p[2]);
                            pts.push(P2(p[0] + (q[0] - p[0]) * k, p[1] + (q[1] - p[1]) * k));
                        }
                    }
                };
                let n = a.len().min(b.len());
                for i in 0..n {
                    let j = (i + 1) % n;
                    edge(a[i], b[i]);
                    edge(b[i], a[i]);
                    edge(a[i], a[j]);
                    edge(b[i], b[j]);
                }
                if pts.len() < 3 {
                    continue;
                }
                let ring = geom::hull(pts);
                if ring.len() >= 3 && geom::area(&ring).abs() > TOL {
                    out.push(ring);
                }
            }
        }
        if out.len() < 2 {
            return out;
        }
        match crate::overlay::union(&out) {
            Ok(whole) => whole.into_iter().map(|r| r.outer).collect(),
            Err(_) => vec![geom::hull(out.into_iter().flatten().collect())],
        }
    }

    /// The holes in what [`Model::member_cut_at`] gives of a shaped column: a tube's.
    pub fn member_holes_at(&self, e: &Element, z: f64) -> Vec<Vec<P2>> {
        let mut out = Vec::new();
        for part in self.member_parts(e).iter().filter(|p| p.column().is_some()) {
            let Some((w, d, _, Some(p))) = self.section_of(part) else { continue };
            let holes = p.rings(w, d).into_iter().skip(1);
            out.extend(holes.filter_map(|r| self.member_loft(part, &r).and_then(|l| across(&l, z))));
        }
        out
    }
}

/// Where the edges of a straight solid cross height `z`, one for each of its corners: none where one of them ends short of it.
fn across(l: &Loft, z: f64) -> Option<Vec<P2>> {
    let (a, b) = (l.rings.first()?, l.rings.last()?);
    a.iter()
        .zip(b)
        .map(|(p, q)| {
            let k = (z - p[2]) / (q[2] - p[2]);
            (k.is_finite() && (0.0..=1.0).contains(&k)).then(|| P2(p[0] + (q[0] - p[0]) * k, p[1] + (q[1] - p[1]) * k))
        })
        .collect()
}

/// What height `z` cuts of a solid: the outline of a straight one it crosses clear of the ends, else its pieces.
pub(crate) fn cut_of(l: &Loft, z: f64) -> Vec<Vec<P2>> {
    match across(l, z) {
        Some(ring) if l.rings.len() == 2 => vec![ring],
        _ => slices(l, z),
    }
}

/// What height `z` cuts of a convex section's solid: one ring for each straight stretch of it, joined where they meet.
fn slices(l: &Loft, z: f64) -> Vec<Vec<P2>> {
    let mut out: Vec<Vec<P2>> = Vec::new();
    for w in l.rings.windows(2) {
        let [a, b] = w else { continue };
        let n = a.len().min(b.len());
        let mut pts = Vec::new();
        let mut edge = |p: P3, q: P3| {
            if (p[2] <= z) != (q[2] <= z) {
                let k = (z - p[2]) / (q[2] - p[2]);
                pts.push(P2(p[0] + (q[0] - p[0]) * k, p[1] + (q[1] - p[1]) * k));
            }
        };
        for i in 0..n {
            let j = (i + 1) % n;
            edge(a[i], a[j]);
            edge(b[i], b[j]);
            edge(a[i], b[i]);
        }
        if pts.len() < 3 {
            continue;
        }
        let ring = geom::hull(pts);
        if ring.len() >= 3 && geom::area(&ring).abs() > TOL {
            out.push(ring);
        }
    }
    if out.len() < 2 {
        return out;
    }
    match crate::overlay::union(&out) {
        Ok(whole) => whole.into_iter().map(|r| r.outer).collect(),
        Err(_) => out,
    }
}
