//! A form's sketch (F5): the lines and arcs a form's profile is drawn with, on its host plane, in that plane's own axes, as
//! Revit's Create Extrusion and Create Revolve sketch them. Each line is a part of its family, with an id and a GUID of its
//! own, so a dimension or a lock (F7) can name it. Its numbers are numbers or formulas over the family's parameters, as a
//! form's other numbers are: what a sketch is drawn with on screen is numbers, and a profile from before sketches (its
//! corners) keeps its formulas as lines.
//!
//! A form is built from its sketch's lines as the project's sketches are ([`crate::sketch::solve`]): joined end to end into
//! loops, an outline with its holes, an island in a hole an outline again; every loop is swept (or turned), so several loops
//! make one form of several solids. An arc is cut into chords as it is built, [`SEGMENTS`] to a whole turn. A revolve's axis is
//! a line of its sketch too, marked `axis`: one at most.
//!
//! In a file and a command a line is one flat object: `{id?, guid?, start: [a, b], end: [a, b], turn?}` (an arc turning
//! `turn` degrees counter-clockwise from its start to its end), `{id?, guid?, centre: [a, b], radius}` (a whole circle), or
//! a straight one with `axis: true`; `{centre, radii: [a, b], angle?, span?: [from, to]}`, an ellipse, whole or the part of it
//! from one angle round counter-clockwise to the other; `{control: [[a, b], …], knots?}`, a spline by its control points; or
//! `{fit: [[a, b], …], start_tangent?, end_tangent?}`, one through points: the fields a project's sketch lines have
//! ([`crate::curves`]), their numbers formulas here. An ellipse and a spline are cut into chords as an arc is, each turning no
//! more than an arc's do ([`crate::curves::Curve::chorded`]). Where the constraints, or a side dragged, move an end of one, it follows its
//! ends ([`stretched`]): half an ellipse over an opening widens with it and keeps its rise. A form's `profile`, `circle` and `axis`, the shorthands from before sketches, are read
//! as such lines ([`profile_lines`]).

use serde::{Deserialize, Serialize};

use super::{Circle, Expr, Form};
use crate::geom::{P2, Region};
use crate::ids::{Guid, Id};
use crate::model::{MAX_COORD, TOL};
use crate::sketch::{Problem, SketchLine};
use crate::walls::Axis;

/// Chords a whole turn of an arc is built with: a circle's, as before sketches.
pub const SEGMENTS: usize = super::SEGMENTS;
/// Lines one form's sketch may have.
pub const MAX_SKETCH: usize = 1000;

/// A line of a form's sketch: its id and GUID, what it is, and whether it is a revolve's axis.
#[derive(Clone, Debug, PartialEq)]
pub struct FormLine {
    pub id: Id,
    pub guid: Guid,
    pub curve: FormCurve,
    /// A revolve's axis: the line its profile turns about, not a line of the profile.
    pub axis: bool,
}

impl FormLine {
    /// Whether it says what `other` does, whatever their ids.
    fn says(&self, other: &FormLine) -> bool {
        self.axis == other.axis && self.curve == other.curve
    }
}

/// Each of `new` without an id of its own taking those of the line of `old` it is ([`crate::library::keep_known_parts`]): a
/// side of a solid is named by its line, so a line taken away never leaves its name to the next.
pub(crate) fn keep_form_lines(old: &[FormLine], new: &mut [FormLine]) {
    crate::library::keep_known_parts(old, new, FormLine::says, |_, _| false);
}

/// Each of `new` without an id of its own taking those of the form of `old` it is, and its lines those of that form's.
pub fn keep_forms(old: &[Form], new: &mut [Form]) {
    crate::library::keep_known_parts(old, new, Form::says, Form::drawn_as);
    for n in new.iter_mut().filter(|n| !n.guid.is_nil()) {
        if let Some(o) = old.iter().find(|o| o.guid == n.guid) {
            n.keep_lines(o);
        }
    }
}

/// What a sketch line is: from one end to the other, straight or turning; or a whole circle.
#[derive(Clone, Debug, PartialEq)]
pub enum FormCurve {
    /// From `start` to `end`; with a `turn`, an arc turning so many degrees counter-clockwise (clockwise when negative).
    Line {
        start: [Expr; 2],
        end: [Expr; 2],
        turn: Option<Expr>,
    },
    Circle {
        centre: [Expr; 2],
        radius: Expr,
    },
    /// An ellipse about `centre`, `radii` along its axes, the first `angle` degrees counter-clockwise from the plane's x;
    /// with `span`, the part from one angle round to the other. A radius below zero runs its axis the other way (a mirror's).
    Ellipse {
        centre: [Expr; 2],
        radii: [Expr; 2],
        angle: Option<Expr>,
        span: Option<[Expr; 2]>,
    },
    /// A spline by its control points, its knots uniform unless given.
    Spline {
        control: Vec<[Expr; 2]>,
        knots: Option<Vec<f64>>,
    },
    /// A spline through `points`, each end leaving along its tangent or free.
    Fit {
        points: Vec<[Expr; 2]>,
        tangents: [Option<P2>; 2],
    },
}

/// Points one spline of a form's sketch may have.
pub const MAX_SPLINE: usize = 256;

/// A sketch line as a file and a command give it.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct RawFormLine {
    #[serde(default, skip_serializing_if = "crate::ids::unset")]
    pub(super) id: Id,
    #[serde(default, skip_serializing_if = "Guid::is_nil")]
    pub(super) guid: Guid,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) start: Option<[Expr; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) end: Option<[Expr; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) turn: Option<Expr>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) centre: Option<[Expr; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) radius: Option<Expr>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) radii: Option<[Expr; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) angle: Option<Expr>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) span: Option<[Expr; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) control: Option<Vec<[Expr; 2]>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) knots: Option<Vec<f64>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) fit: Option<Vec<[Expr; 2]>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) start_tangent: Option<P2>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) end_tangent: Option<P2>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(super) axis: bool,
}

impl RawFormLine {
    /// Which of a shape's fields it gives.
    fn given(&self) -> [bool; 13] {
        [
            self.start.is_some(),
            self.end.is_some(),
            self.turn.is_some(),
            self.centre.is_some(),
            self.radius.is_some(),
            self.radii.is_some(),
            self.angle.is_some(),
            self.span.is_some(),
            self.control.is_some(),
            self.knots.is_some(),
            self.fit.is_some(),
            self.start_tangent.is_some(),
            self.end_tangent.is_some(),
        ]
    }

    /// Whether it gives no shape.
    pub(super) fn is_empty(&self) -> bool {
        !self.given().contains(&true)
    }
}

/// What a sketch line may be given as, said when it is none of them.
const FORMS: &str = "a sketch line takes `start` and `end` (and a `turn` for an arc), a circle's `centre` and `radius`, an ellipse's `centre` and `radii` (and `angle`, and a `span` for part of one), a spline's `control` points (and `knots`), or the points it passes through, `fit` (and `start_tangent`, `end_tangent`)";

impl TryFrom<RawFormLine> for FormLine {
    type Error = String;
    fn try_from(r: RawFormLine) -> Result<FormLine, String> {
        let r2 = RawFormLine { id: 0, guid: Guid::default(), axis: false, ..r.clone() };
        let curve = match r2 {
            RawFormLine { start: Some(start), end: Some(end), turn, .. } => FormCurve::Line { start, end, turn },
            RawFormLine { centre: Some(centre), radius: Some(radius), .. } => FormCurve::Circle { centre, radius },
            RawFormLine { centre: Some(centre), radii: Some(radii), angle, span, .. } => FormCurve::Ellipse { centre, radii, angle, span },
            RawFormLine { control: Some(control), knots, .. } => FormCurve::Spline { control, knots },
            RawFormLine { fit: Some(points), start_tangent, end_tangent, .. } => {
                FormCurve::Fit { points, tangents: [start_tangent, end_tangent] }
            }
            _ => return Err(FORMS.into()),
        };
        // Nothing given that the shape doesn't take: what it is written back as has as many fields.
        let line = FormLine { id: 0, guid: Guid::default(), curve, axis: false };
        if RawFormLine::from(line.clone()).given() != r.given() {
            return Err(FORMS.into());
        }
        let curve = line.curve;
        if r.axis && !matches!(curve, FormCurve::Line { turn: None, .. }) {
            return Err("a revolve's `axis` is a straight line: `start` and `end`".into());
        }
        Ok(FormLine { id: r.id, guid: r.guid, curve, axis: r.axis })
    }
}

impl From<FormLine> for RawFormLine {
    fn from(l: FormLine) -> RawFormLine {
        let mut r = RawFormLine { id: l.id, guid: l.guid, axis: l.axis, ..RawFormLine::default() };
        match l.curve {
            FormCurve::Line { start, end, turn } => (r.start, r.end, r.turn) = (Some(start), Some(end), turn),
            FormCurve::Circle { centre, radius } => (r.centre, r.radius) = (Some(centre), Some(radius)),
            FormCurve::Ellipse { centre, radii, angle, span } => {
                (r.centre, r.radii, r.angle, r.span) = (Some(centre), Some(radii), angle, span);
            }
            FormCurve::Spline { control, knots } => (r.control, r.knots) = (Some(control), knots),
            FormCurve::Fit { points, tangents: [a, b] } => (r.fit, r.start_tangent, r.end_tangent) = (Some(points), a, b),
        }
        r
    }
}

impl Serialize for FormLine {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        RawFormLine::from(self.clone()).serialize(s)
    }
}

impl<'de> Deserialize<'de> for FormLine {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<FormLine, D::Error> {
        FormLine::try_from(RawFormLine::deserialize(d)?).map_err(serde::de::Error::custom)
    }
}

impl crate::library::HasPart for FormLine {
    fn ident(&mut self) -> (&mut Id, &mut Guid) {
        (&mut self.id, &mut self.guid)
    }
}

impl FormLine {
    /// A straight line, with no id yet.
    pub fn line(start: [Expr; 2], end: [Expr; 2]) -> FormLine {
        FormLine { id: 0, guid: Guid::default(), curve: FormCurve::Line { start, end, turn: None }, axis: false }
    }

    /// Its numbers, each once.
    pub fn exprs(&self) -> Vec<&Expr> {
        self.curve.exprs()
    }

    /// Its numbers, each once, to change.
    pub fn exprs_mut(&mut self) -> Vec<&mut Expr> {
        self.curve.exprs_mut()
    }

    /// Its points (its ends, a circle's or an ellipse's centre, a spline's points), to change: not its turn or its radii.
    pub fn points_mut(&mut self) -> Vec<&mut [Expr; 2]> {
        match &mut self.curve {
            FormCurve::Line { start, end, .. } => vec![start, end],
            FormCurve::Circle { centre, .. } | FormCurve::Ellipse { centre, .. } => vec![centre],
            FormCurve::Spline { control: points, .. } | FormCurve::Fit { points, .. } => points.iter_mut().collect(),
        }
    }

    /// Its points (its ends, a circle's or an ellipse's centre, a spline's points) mapped by `f`, a move or a turn; a
    /// mirroring `f` (`flip`) turns an arc the other way. An ellipse's axes and the ways a spline leaves its ends turn with it.
    pub fn map_points(&mut self, f: impl Fn(&[Expr; 2]) -> [Expr; 2], flip: bool) {
        // The way (x, y) goes.
        let way = |v: P2| -> P2 {
            let at = |p: P2| match f(&[Expr::Number(p.0), Expr::Number(p.1)]) {
                [Expr::Number(x), Expr::Number(y)] => Some(P2(x, y)),
                _ => None,
            };
            at(v).zip(at(P2(0.0, 0.0))).map_or(v, |(a, b)| a - b)
        };
        match &mut self.curve {
            FormCurve::Line { start, end, turn } => {
                (*start, *end) = (f(start), f(end));
                if flip && let Some(t) = turn {
                    *t = t.negated();
                }
            }
            FormCurve::Circle { centre, .. } => *centre = f(centre),
            FormCurve::Ellipse { centre, radii, angle, .. } => {
                *centre = f(centre);
                let x = way(P2(1.0, 0.0));
                turn_axes(radii, angle, x.1.atan2(x.0).to_degrees(), flip);
            }
            FormCurve::Spline { control: points, .. } => points.iter_mut().for_each(|p| *p = f(p)),
            FormCurve::Fit { points, tangents } => {
                points.iter_mut().for_each(|p| *p = f(p));
                tangents.iter_mut().flatten().for_each(|t| *t = way(*t));
            }
        }
    }

    /// It as the project's sketches draw it, its numbers read by `num`: a line, an arc, or a circle. Refused where a number
    /// can't be read, or what it comes to is no line.
    pub fn curve<'a>(&'a self, num: &mut dyn FnMut(&'a Expr) -> Result<f64, String>) -> Result<SketchLine, String> {
        Ok(SketchLine { id: self.id, guid: self.guid, ..SketchLine::from(self.curve.drawn(num)?) })
    }
}

impl FormCurve {
    /// Its numbers, each once.
    pub fn exprs(&self) -> Vec<&Expr> {
        match self {
            FormCurve::Line { start, end, turn } => start.iter().chain(end).chain(turn).collect(),
            FormCurve::Circle { centre, radius } => centre.iter().chain([radius]).collect(),
            FormCurve::Ellipse { centre, radii, angle, span } => {
                centre.iter().chain(radii).chain(angle).chain(span.iter().flatten()).collect()
            }
            FormCurve::Spline { control: points, .. } | FormCurve::Fit { points, .. } => points.iter().flatten().collect(),
        }
    }

    /// Its numbers, each once, to change.
    pub fn exprs_mut(&mut self) -> Vec<&mut Expr> {
        match self {
            FormCurve::Line { start, end, turn } => start.iter_mut().chain(end.iter_mut()).chain(turn.iter_mut()).collect(),
            FormCurve::Circle { centre, radius } => centre.iter_mut().chain([radius]).collect(),
            FormCurve::Ellipse { centre, radii, angle, span } => {
                centre.iter_mut().chain(radii).chain(angle).chain(span.iter_mut().flatten()).collect()
            }
            FormCurve::Spline { control: points, .. } | FormCurve::Fit { points, .. } => points.iter_mut().flatten().collect(),
        }
    }

    /// The line, arc, circle, ellipse or spline its numbers, read by `num`, make ([`FormLine::curve`]).
    pub fn drawn<'a>(&'a self, num: &mut dyn FnMut(&'a Expr) -> Result<f64, String>) -> Result<crate::curves::Curve, String> {
        let pt = |p: &'a [Expr; 2], num: &mut dyn FnMut(&'a Expr) -> Result<f64, String>| -> Result<P2, String> {
            Ok(P2(num(&p[0])?, num(&p[1])?))
        };
        let curve = match self {
            FormCurve::Line { start, end, turn } => {
                let (a, b) = (pt(start, num)?, pt(end, num)?);
                let turn = match turn {
                    Some(t) => num(t)?,
                    None => 0.0,
                };
                if !(turn.is_finite() && turn.abs() < 360.0) {
                    return Err(format!("an arc turns less than a whole turn either way, not {turn} degrees"));
                }
                let arcs = if turn == 0.0 { Vec::new() } else { vec![turn] };
                crate::curves::Curve::Poly { points: vec![a, b], arcs, closed: false }
            }
            FormCurve::Circle { centre, radius } => {
                let c = pt(centre, num)?;
                let r = num(radius)?;
                if !(r.is_finite() && r > 0.0) {
                    return Err(format!("a circle's radius is {r}; it needs one above zero"));
                }
                crate::curves::Curve::Circle { centre: c, radius: r }
            }
            FormCurve::Ellipse { centre, radii, angle, span } => {
                let c = pt(centre, num)?;
                let radii = [num(&radii[0])?, num(&radii[1])?];
                if radii.iter().any(|r| !r.is_finite() || *r == 0.0 || r.abs() > MAX_COORD) {
                    return Err(format!("an ellipse's radii are {} and {}; each is a length", radii[0], radii[1]));
                }
                let angle = match angle {
                    Some(a) => num(a)?,
                    None => 0.0,
                };
                let span = match span {
                    Some([a, b]) => Some([num(a)?, num(b)?]),
                    None => None,
                };
                if ![angle].iter().chain(span.iter().flatten()).all(|a| a.is_finite() && a.abs() <= 1e6) {
                    return Err("an ellipse's `angle` and `span` are degrees".into());
                }
                if span.is_some_and(|[a, b]| (b - a).rem_euclid(360.0) < 1e-6) {
                    return Err("an ellipse's `span` is two angles apart; leave it out for a whole ellipse".into());
                }
                crate::curves::Curve::Ellipse { centre: c, radii, angle, span }
            }
            FormCurve::Spline { control, knots } => {
                let control = spline_points(control, &mut |p| pt(p, num))?;
                crate::curves::Curve::Spline { control, knots: knots.clone() }
            }
            FormCurve::Fit { points, tangents } => {
                crate::curves::Curve::Fit { points: spline_points(points, &mut |p| pt(p, num))?, tangents: *tangents }
            }
        };
        if matches!(curve, crate::curves::Curve::Spline { .. } | crate::curves::Curve::Fit { .. }) {
            curve.sound("it").map_err(|e| e.trim_start_matches("it: ").to_string())?;
        }
        Ok(curve)
    }
}

/// A spline's points read by `pt`, no more than it may have.
fn spline_points<'a>(points: &'a [[Expr; 2]], pt: &mut dyn FnMut(&'a [Expr; 2]) -> Result<P2, String>) -> Result<Vec<P2>, String> {
    if points.len() > MAX_SPLINE {
        return Err(format!("a spline in a family has at most {MAX_SPLINE} points, not {}", points.len()));
    }
    points.iter().map(pt).collect()
}

/// An ellipse's axes turned `by` degrees, after a mirror across x when `flip`: its first radius' way turns, its second runs
/// the other way when mirrored, so each point of it keeps its angle ([`crate::curves::Curve::map`]).
fn turn_axes(radii: &mut [Expr; 2], angle: &mut Option<Expr>, by: f64, flip: bool) {
    let was = angle.take().unwrap_or(Expr::Number(0.0));
    let was = if flip { was.negated() } else { was };
    let now = match was {
        Expr::Number(x) => Expr::Number(x + by),
        Expr::Formula(f) if by.abs() <= 1e-9 => Expr::Formula(f),
        Expr::Formula(f) => super::handles::shifted(&f, by),
    };
    *angle = Some(now).filter(|a| !matches!(a, Expr::Number(x) if x.abs() <= 1e-9));
    if flip {
        radii[1] = radii[1].negated();
    }
}

/// `line`, worth curve `was`, made worth `now`, the same kind of curve: each number of its points, its radii and its angle
/// written by `put` (the number, what it was, what it is now), the ways a spline leaves its ends set.
pub(super) fn rewrite<E>(
    line: &mut FormCurve,
    was: &crate::curves::Curve,
    now: &crate::curves::Curve,
    put: &mut dyn FnMut(&mut Expr, f64, f64) -> Result<(), E>,
) -> Result<(), E> {
    use crate::curves::Curve;
    let mut points = |ps: &mut [[Expr; 2]], a: &[P2], b: &[P2]| -> Result<(), E> {
        for (p, (a, b)) in ps.iter_mut().zip(a.iter().zip(b)) {
            put(&mut p[0], a.0, b.0)?;
            put(&mut p[1], a.1, b.1)?;
        }
        Ok(())
    };
    match (line, was, now) {
        (
            FormCurve::Ellipse { centre, radii, angle, .. },
            Curve::Ellipse { centre: c0, radii: r0, angle: a0, .. },
            Curve::Ellipse { centre: c1, radii: r1, angle: a1, .. },
        ) => {
            points(std::slice::from_mut(centre), &[*c0], &[*c1])?;
            put(&mut radii[0], r0[0], r1[0])?;
            put(&mut radii[1], r0[1], r1[1])?;
            if a0 != a1 {
                put(angle.get_or_insert(Expr::Number(0.0)), *a0, *a1)?;
            }
            Ok(())
        }
        (FormCurve::Spline { control, .. }, Curve::Spline { control: a, .. }, Curve::Spline { control: b, .. }) => points(control, a, b),
        (FormCurve::Fit { points: ps, tangents }, Curve::Fit { points: a, .. }, Curve::Fit { points: b, tangents: t }) => {
            *tangents = *t;
            points(ps, a, b)
        }
        _ => Ok(()),
    }
}

/// Curve `c` (part of an ellipse, or a spline) with its ends put at `to`, following them. Part of an ellipse stays one on the
/// same axes: its centre and radii go where its ends put them, a radius they say nothing of kept (half an ellipse over an
/// opening widens, its rise the same). A spline stretches along each axis of the plane as its ends move apart there, what ran
/// level or plumb still running so; where its ends are too near in line on an axis they part along for that, it stretches along
/// the line between them and keeps how far it strays from it. None where it can't: ends of half an ellipse no longer level with
/// each other, a curve turned back on itself or of no width.
pub fn stretched(c: &crate::curves::Curve, to: [P2; 2]) -> Option<crate::curves::Curve> {
    use crate::curves::Curve;
    /// How far, mm, ends must move to be moved.
    const STILL: f64 = 1e-9;
    /// How much of a spline's extent along an axis its ends must span to stretch it along that axis.
    const SPAN: f64 = 0.25;
    let from = [c.start(), c.end()];
    let by = [to[0] - from[0], to[1] - from[1]];
    let now = match c {
        Curve::Ellipse { centre, radii, angle, span: Some([a, b]) } => {
            let t = angle.to_radians();
            let (u, w) = (P2(t.cos(), t.sin()), P2(-t.sin(), t.cos()));
            let (a, b) = (a.to_radians(), b.to_radians());
            // Along one axis: the centre's move and the radius' change that put both ends there.
            let axis = |r: f64, (ka, kb): (f64, f64), (da, db): (f64, f64)| -> Option<(f64, f64)> {
                let grow = if (ka - kb).abs() > 1e-6 {
                    (da - db) / (ka - kb)
                } else if (da - db).abs() <= 1e-6 {
                    0.0
                } else {
                    return None;
                };
                ((r + grow) * r > 0.0).then_some((da - grow * ka, r + grow))
            };
            let (x, rx) = axis(radii[0], (a.cos(), b.cos()), (by[0].dot(u), by[1].dot(u)))?;
            let (y, ry) = axis(radii[1], (a.sin(), b.sin()), (by[0].dot(w), by[1].dot(w)))?;
            Curve::Ellipse { centre: *centre + u * x + w * y, radii: [rx, ry], angle: *angle, span: Some([a.to_degrees(), b.to_degrees()]) }
        }
        Curve::Spline { control: points, .. } | Curve::Fit { points, .. } => {
            let map: Box<dyn Fn(P2) -> P2> = {
                let extent = |k: fn(&P2) -> f64| {
                    let (lo, hi) = points.iter().map(k).fold((f64::MAX, f64::MIN), |(l, h), x| (l.min(x), h.max(x)));
                    hi - lo
                };
                let along = |a: f64, b: f64, d: f64, extent: f64| -> Option<f64> {
                    if d.abs() <= STILL {
                        Some(1.0)
                    } else {
                        ((b - a).abs() > TOL && (b - a).abs() >= SPAN * extent).then_some((b - a + d) / (b - a))
                    }
                };
                let apart = by[1] - by[0];
                match (along(from[0].0, from[1].0, apart.0, extent(|p| p.0)), along(from[0].1, from[1].1, apart.1, extent(|p| p.1))) {
                    (Some(sx), Some(sy)) => {
                        if sx <= 0.0 || sy <= 0.0 {
                            return None;
                        }
                        let (a, b) = (from[0], to[0]);
                        Box::new(move |p| P2(b.0 + (p.0 - a.0) * sx, b.1 + (p.1 - a.1) * sy))
                    }
                    _ => {
                        let (old, new) = (from[1] - from[0], to[1] - to[0]);
                        if old.length() <= TOL || new.length() <= TOL {
                            return None;
                        }
                        let k = new.length() / old.length();
                        let (o, n, a, b) = (old.unit(), new.unit(), from[0], to[0]);
                        Box::new(move |p| {
                            let d = p - a;
                            b + n * (d.dot(o) * k) + n.perp() * d.dot(o.perp())
                        })
                    }
                }
            };
            let last = points.len().saturating_sub(1);
            let put = |points: &[P2]| -> Vec<P2> {
                // The ends themselves exactly where they were put.
                points
                    .iter()
                    .enumerate()
                    .map(|(i, p)| {
                        if i == 0 {
                            to[0]
                        } else if i == last {
                            to[1]
                        } else {
                            map(*p)
                        }
                    })
                    .collect()
            };
            let zero = map(P2(0.0, 0.0));
            match c {
                Curve::Spline { control, knots } => Curve::Spline { control: put(control), knots: knots.clone() },
                Curve::Fit { points, tangents } => Curve::Fit { points: put(points), tangents: tangents.map(|t| t.map(|t| map(t) - zero)) },
                _ => return None,
            }
        }
        _ => return None,
    };
    now.vertices().iter().chain(&[now.start(), now.end()]).all(|p| p.is_finite()).then_some(now)
}

/// A line of a sketch as [`FormLine`]s hold it: what [`FormLine::curve`] gives, read back as sketch lines are drawn. None for
/// what a form's sketch doesn't hold (a polyline of more than one piece).
pub fn line_of(l: &SketchLine) -> Option<FormLine> {
    use crate::curves::Curve;
    let n = |x: f64| Expr::Number(x);
    let pt = |p: P2| [n(p.0), n(p.1)];
    let curve = match &l.curve {
        Curve::Poly { points, arcs, closed: false } if points.len() == 2 => {
            let turn = arcs.first().copied().filter(|t| *t != 0.0);
            FormCurve::Line { start: pt(points[0]), end: pt(points[1]), turn: turn.map(n) }
        }
        Curve::Circle { centre, radius } => FormCurve::Circle { centre: pt(*centre), radius: n(*radius) },
        Curve::Ellipse { centre, radii, angle, span } => FormCurve::Ellipse {
            centre: pt(*centre),
            radii: radii.map(n),
            angle: Some(*angle).filter(|a| *a != 0.0).map(n),
            span: span.map(|s| s.map(n)),
        },
        Curve::Spline { control, knots } => FormCurve::Spline { control: control.iter().map(|p| pt(*p)).collect(), knots: knots.clone() },
        Curve::Fit { points, tangents } => FormCurve::Fit { points: points.iter().map(|p| pt(*p)).collect(), tangents: *tangents },
        Curve::Poly { .. } => return None,
    };
    Some(FormLine { id: l.id, guid: l.guid, curve, axis: false })
}

/// Sketch lines as a form's sketch holds them: each polyline cut into its pieces (the first keeping the line's id and GUID).
pub fn lines_of(lines: &[SketchLine]) -> Vec<FormLine> {
    let mut out = Vec::new();
    for l in lines {
        match line_of(l) {
            Some(f) => out.push(f),
            None => {
                for (k, piece) in crate::curves::explode(&l.curve).into_iter().enumerate() {
                    let sl = SketchLine::from(piece);
                    if let Some(mut f) = line_of(&sl) {
                        if k == 0 {
                            (f.id, f.guid) = (l.id, l.guid);
                        }
                        out.push(f);
                    }
                }
            }
        }
    }
    out
}

/// A profile's corners, in turn, as a closed loop of straight lines, the last back to the first.
pub fn profile_lines(corners: &[[Expr; 2]]) -> Vec<FormLine> {
    let n = corners.len();
    (0..n).map(|i| FormLine::line(corners[i].clone(), corners[(i + 1) % n].clone())).collect()
}

/// A circle as a sketch line.
pub fn circle_line(c: &Circle) -> FormLine {
    FormLine { id: 0, guid: Guid::default(), curve: FormCurve::Circle { centre: c.centre.clone(), radius: c.radius.clone() }, axis: false }
}

/// A revolve's axis as a sketch line.
pub fn axis_line(axis: &[[Expr; 2]; 2]) -> FormLine {
    FormLine { axis: true, ..FormLine::line(axis[0].clone(), axis[1].clone()) }
}

/// `new` (lines drawn on screen, by sketch mode) with what `old` held where they are the same: a line that keeps the GUID
/// it had and comes, read by `num`, to where it was shown (`shown`: `old` as the type flexes it, F7b; within a hundredth of a millimetre,
/// so a length typed 1/32" longer isn't lost) keeps what `old` holds, its formulas; a line moved or new holds numbers.
pub fn kept(old: &[FormLine], shown: &[FormLine], new: Vec<FormLine>, num: &mut dyn FnMut(&Expr) -> Result<f64, String>) -> Vec<FormLine> {
    const NEAR: f64 = 0.01;
    let mut same = |a: &FormLine, b: &FormLine| -> bool {
        let (Ok(x), Ok(y)) = (a.curve(num), b.curve(num)) else { return false };
        let (px, py) = (x.curve.handles(), y.curve.handles());
        std::mem::discriminant(&x.curve) == std::mem::discriminant(&y.curve)
            && px.len() == py.len()
            && px.iter().zip(&py).all(|(p, q)| p.dist(*q) <= NEAR)
            && (x.curve.length() - y.curve.length()).abs() <= NEAR
    };
    new.into_iter()
        .map(|l| {
            let was = old.iter().find(|o| !o.guid.is_nil() && o.guid == l.guid && o.axis == l.axis);
            let seen = shown.iter().find(|o| !o.guid.is_nil() && o.guid == l.guid && o.axis == l.axis).or(was);
            match (was, seen) {
                (Some(o), Some(s)) if same(s, &l) => o.clone(),
                _ => l,
            }
        })
        .collect()
}

impl Form {
    /// The lines of its profile: all of its sketch but its axis.
    pub fn boundary(&self) -> impl Iterator<Item = &FormLine> {
        self.sketch.iter().filter(|l| !l.axis)
    }

    /// Its axis' line, when it is a revolve.
    pub fn axis_line(&self) -> Option<&FormLine> {
        self.sketch.iter().find(|l| l.axis)
    }

    /// The ends of its axis, when it is a revolve.
    pub fn axis(&self) -> Option<[[Expr; 2]; 2]> {
        self.axis_ends().map(|[a, b]| [a.clone(), b.clone()])
    }

    /// The ends of its axis, as it holds them.
    pub fn axis_ends(&self) -> Option<[&[Expr; 2]; 2]> {
        match self.axis_line().map(|l| &l.curve) {
            Some(FormCurve::Line { start, end, .. }) => Some([start, end]),
            _ => None,
        }
    }

    /// Whether its shape is its sketch's: neither a file's triangles nor made by its code, which stand where they are made
    /// and have no sketch, ends or plane to move, measure or lock.
    pub fn sketched(&self) -> bool {
        self.mesh.is_empty() && self.code.is_empty()
    }

    /// Whether it is a revolve: its sketch has an axis.
    pub fn revolves(&self) -> bool {
        self.axis_line().is_some()
    }

    /// Its profile's corners in turn, when its profile is one closed loop of straight lines, each starting where the one
    /// before it ended, as a profile from before sketches is (and as the Forms tab's corners type one).
    pub fn corners(&self) -> Option<Vec<[Expr; 2]>> {
        Some(self.corner_refs()?.into_iter().cloned().collect())
    }

    /// Its corners as it holds them, as [`Form::corners`] finds them.
    fn corner_refs(&self) -> Option<Vec<&[Expr; 2]>> {
        let lines: Vec<&FormLine> = self.boundary().collect();
        if lines.is_empty() {
            return None;
        }
        let mut out = Vec::with_capacity(lines.len());
        for (i, l) in lines.iter().enumerate() {
            let FormCurve::Line { start, end, turn: None } = &l.curve else { return None };
            let FormCurve::Line { start: next, .. } = &lines[(i + 1) % lines.len()].curve else { return None };
            if end != next {
                return None;
            }
            out.push(start);
        }
        Some(out)
    }

    /// Its profile's circle, when its profile is one circle.
    pub fn circle(&self) -> Option<Circle> {
        self.circle_ref().map(|(centre, radius)| Circle { centre: centre.clone(), radius: radius.clone() })
    }

    /// Its circle's centre and radius as it holds them.
    pub(crate) fn circle_ref(&self) -> Option<(&[Expr; 2], &Expr)> {
        let mut lines = self.boundary();
        match (lines.next().map(|l| &l.curve), lines.next()) {
            (Some(FormCurve::Circle { centre, radius }), None) => Some((centre, radius)),
            _ => None,
        }
    }

    /// Its profile made these corners, a closed loop of straight lines: the lines it had keep their ids and GUIDs by place.
    pub fn set_corners(&mut self, corners: &[[Expr; 2]]) {
        self.set_boundary(profile_lines(corners));
    }

    /// Its profile made this circle, its line keeping the id and GUID of its profile's first.
    pub fn set_circle(&mut self, c: &Circle) {
        self.set_boundary(vec![circle_line(c)]);
    }

    /// Its profile's lines made `lines`, each without an id taking the one at its place before; its axis stays.
    pub fn set_boundary(&mut self, mut lines: Vec<FormLine>) {
        let old: Vec<FormLine> = self.boundary().cloned().collect();
        keep_form_lines(&old, &mut lines);
        let axis = self.axis_line().cloned();
        self.sketch = lines;
        self.sketch.extend(axis);
    }

    /// Its axis made `axis` (none, no longer a revolve), its line keeping the id and GUID it had.
    pub fn set_axis(&mut self, axis: Option<&[[Expr; 2]; 2]>) {
        let was = self.axis_line().cloned();
        self.sketch.retain(|l| !l.axis);
        if let Some(a) = axis {
            let mut line = axis_line(a);
            if let Some(w) = was {
                (line.id, line.guid) = (w.id, w.guid);
            }
            self.sketch.push(line);
        }
    }

    /// Its sketch's lines without an id of their own taking those of the lines of `old`'s they are ([`keep_form_lines`]), its
    /// profile's from its profile's and its axis' from its axis': a form given again keeps its lines.
    pub fn keep_lines(&mut self, old: &Form) {
        let (axis, was): (Vec<FormLine>, Vec<FormLine>) = old.sketch.iter().cloned().partition(|l| l.axis);
        let mut own: Vec<FormLine> = self.boundary().cloned().collect();
        keep_form_lines(&was, &mut own);
        let mut own = own.into_iter();
        for l in self.sketch.iter_mut() {
            if !l.axis {
                if let Some(kept) = own.next() {
                    *l = kept;
                }
            } else if let Some(o) = axis.first().filter(|_| crate::ids::unset(&l.id) && l.guid.is_nil()) {
                (l.id, l.guid) = (o.id, o.guid);
            }
        }
        // A Blend's top and a sweep's profiles (F6), each from its own.
        keep_form_lines(&old.top, &mut self.top);
        if let (Some(s), Some(o)) = (self.sweep.as_mut(), old.sweep.as_ref()) {
            keep_form_lines(&o.profile, &mut s.profile);
            keep_form_lines(&o.end, &mut s.end);
            for (l, o) in s.path.iter_mut().zip(&o.path) {
                if crate::ids::unset(&l.id) && l.guid.is_nil() {
                    (l.id, l.guid) = (o.id, o.guid);
                }
            }
        }
    }

    /// Whether it says what `other` does, whatever their ids and what cuts and joins them.
    pub(crate) fn says(&self, other: &Form) -> bool {
        let bare = |f: &Form| {
            let mut f = f.clone();
            (f.id, f.guid, f.pinned) = Default::default();
            let sweep = f.sweep.iter_mut().flat_map(|s| s.profile.iter_mut().chain(&mut s.end));
            for l in f.sketch.iter_mut().chain(&mut f.top).chain(sweep) {
                (l.id, l.guid) = Default::default();
            }
            for l in f.sweep.iter_mut().flat_map(|s| &mut s.path) {
                (l.id, l.guid) = Default::default();
            }
            f.cut_by.clear();
            f.uncut_by.clear();
            f.joined_by.clear();
            f
        };
        bare(self) == bare(other)
    }

    /// Whether it is drawn as `other` is, one that says something: its solid side, the plane and the lines it is drawn with.
    pub(crate) fn drawn_as(&self, other: &Form) -> bool {
        let same = |a: &[FormLine], b: &[FormLine]| a.len() == b.len() && a.iter().zip(b).all(|(a, b)| a.says(b));
        !self.sketch.is_empty()
            && (self.void, &self.host) == (other.void, &other.host)
            && same(&self.sketch, &other.sketch)
            && same(&self.top, &other.top)
    }

    /// Its sketch's numbers, each once, and its top's and profiles' (F6).
    pub fn sketch_exprs(&self) -> impl Iterator<Item = &Expr> {
        self.all_lines().flat_map(FormLine::exprs)
    }

    /// [`Form::loops`], with the face each ring edge sweeps (in the order the regions' rings are walked, each outline then its
    /// holes): the side of the profile line it lies along, by its GUID ([`super::faces::line_key`]: by its place in the
    /// profile, where it has none). A circle's every chord is its line's.
    pub fn loops_tagged<'a>(
        &'a self,
        num: &mut dyn FnMut(&'a Expr) -> Result<f64, String>,
    ) -> Result<(Vec<Region>, Vec<Vec<super::faces::FormFace>>), String> {
        use super::faces::{Traced, line_key};
        let regions = self.loops(num)?;
        let lines: Vec<&'a FormLine> = self.boundary().collect();
        if let (Some(_), Some(l)) = (self.circle_ref(), lines.first()) {
            let key = line_key(0, l.guid);
            let edges = regions.iter().map(|r| vec![key.clone(); r.outer.len()]).collect();
            return Ok((regions, edges));
        }
        let mut drawn = Vec::with_capacity(lines.len());
        for (i, l) in lines.iter().enumerate() {
            drawn.push((line_key(i, l.guid), outline(&l.curve(num)?).points()));
        }
        // One curve closed on itself is the whole of its loop, however small.
        if let [(key, _)] = drawn.as_slice() {
            let edges = regions.iter().map(|r| vec![key.clone(); r.outer.len()]).collect();
            return Ok((regions, edges));
        }
        let edges = Traced::new(drawn).rings(&regions);
        Ok((regions, edges))
    }

    /// The loops its profile makes, read by `num` for a type: each outline counter-clockwise with its holes clockwise, the
    /// first drawn first; an arc cut into chords. Refused, saying why: a number it can't read, more lines than it may have,
    /// and the problems [`crate::sketch::solve`] names (lines that don't close, cross or overlap), each line by its id.
    pub fn loops<'a>(&'a self, num: &mut dyn FnMut(&'a Expr) -> Result<f64, String>) -> Result<Vec<Region>, String> {
        let lines: Vec<&'a FormLine> = self.boundary().collect();
        if self.sketch.len() > MAX_SKETCH {
            return Err(format!("its sketch has {} lines, more than {MAX_SKETCH}", self.sketch.len()));
        }
        if self.sketch.iter().filter(|l| l.axis).count() > 1 {
            return Err("its sketch has more than one axis: a revolve turns about one".into());
        }
        // A profile from before sketches (one loop of straight lines, or a circle) is built as it was then.
        if let Some((centre, radius)) = self.circle_ref() {
            let (x, y, r) = (num(&centre[0])?, num(&centre[1])?, num(radius)?);
            if r <= 0.0 {
                return Err(format!("its circle's radius is {r}; it needs one above zero"));
            }
            let n = super::fineness::ring(r);
            let ring =
                (0..n).map(|k| (k as f64 * std::f64::consts::TAU / n as f64).sin_cos()).map(|(s, c)| P2(x + r * c, y + r * s)).collect();
            return Ok(vec![Region { outer: ring, holes: Vec::new() }]);
        }
        if let Some(corners) = self.corner_refs() {
            let ring: Vec<P2> = corners.iter().map(|[a, b]| Ok(P2(num(a)?, num(b)?))).collect::<Result<_, String>>()?;
            let flat = ring.len() < 3 || crate::geom::area(&ring).abs() < 1.0;
            let ring: Vec<P2> = if crate::geom::area(&ring) < 0.0 { ring.into_iter().rev().collect() } else { ring };
            if !flat && super::cap(&ring).is_ok() {
                return Ok(vec![Region { outer: ring, holes: Vec::new() }]);
            }
            // A loop that crosses itself is named where, as any sketch's lines are; one that only folds flat has no area.
            let crossing = match crate::sketch::solve(&lines.iter().map(|l| l.curve(num)).collect::<Result<Vec<_>, _>>()?) {
                Ok(_) => false,
                Err(problems) => problems.iter().any(|p| matches!(p, Problem::Cross { .. })),
            };
            if flat && !crossing {
                return Err("its profile has no area: it needs three corners or more, or a circle".into());
            }
            if !crossing {
                return Err("its profile crosses itself".into());
            }
        }
        if lines.is_empty() {
            return Err("its sketch has no lines: draw its profile".into());
        }
        let mut drawn = Vec::with_capacity(lines.len());
        for l in &lines {
            drawn.push(l.curve(num)?);
        }
        // An ellipse alone is built of all its chords, as a circle alone is, so a small one stays round.
        if let [one] = drawn.as_slice()
            && matches!(one.curve, crate::curves::Curve::Ellipse { span: None, .. })
            && let crate::curves::Curve::Poly { points: mut ring, .. } = chorded(one).curve
            && super::cap(&ring).is_ok()
        {
            if crate::geom::area(&ring) < 0.0 {
                ring.reverse();
            }
            return Ok(vec![Region { outer: ring, holes: Vec::new() }]);
        }
        let drawn: Vec<SketchLine> = drawn.iter().map(outline).collect();
        let solved = crate::sketch::solve(&drawn).map_err(|problems| {
            let named: Vec<SketchLine> =
                lines.iter().map(|l| SketchLine { id: l.id, ..SketchLine::new(P2(0.0, 0.0), P2(1.0, 0.0)) }).collect();
            crate::sketch::say(&problems, &crate::sketch::namer(&named))
        })?;
        Ok(solved
            .regions
            .into_iter()
            .map(|r| {
                let ccw = |ring: Vec<P2>, want: bool| {
                    if (crate::geom::area(&ring) > 0.0) == want { ring } else { ring.into_iter().rev().collect() }
                };
                Region { outer: ccw(r.outer, true), holes: r.holes.into_iter().map(|h| ccw(h, false)).collect() }
            })
            .collect())
    }
}

/// Sketch lines read off screen checked as Finish Edit Mode checks them, before any form is made of them: what
/// [`crate::sketch::solve`] finds wrong (lines that don't close into loops, cross or overlap, no lines at all), with each
/// line's place in `lines`; then, for a revolve, its `axis` (none, more than one) and loops that cross it.
pub fn finish_check(lines: &[SketchLine], axis: Option<[P2; 2]>, revolve: bool) -> Result<(), Finish> {
    let drawn: Vec<SketchLine> = lines.iter().map(outline).collect();
    let solved = crate::sketch::solve(&drawn).map_err(Finish::Problems)?;
    if revolve {
        let [a, b] = axis.ok_or(Finish::NoAxis)?;
        if a.dist(b) <= TOL {
            return Err(Finish::NoAxis);
        }
        let left = (b - a).unit().perp();
        let sides: Vec<f64> = solved
            .regions
            .iter()
            .flat_map(|r| r.outer.iter().chain(r.holes.iter().flatten()))
            .map(|p| (*p - a).dot(left))
            .map(|d| if d.abs() <= TOL { 0.0 } else { d })
            .collect();
        if sides.iter().any(|d| *d < 0.0) && sides.iter().any(|d| *d > 0.0) {
            return Err(Finish::CrossesAxis);
        }
    }
    Ok(())
}

/// Why Finish Edit Mode can't make a form of a sketch.
#[derive(Clone, Debug, PartialEq)]
pub enum Finish {
    /// The lines don't make loops, as [`crate::sketch::solve`] says.
    Problems(Vec<Problem>),
    /// A revolve with no axis line.
    NoAxis,
    /// A revolve's profile on both sides of its axis.
    CrossesAxis,
}

/// A line, an arc, an ellipse or a spline as straight pieces, an arc's and a circle's none shorter than [`MIN_CHORD`] where
/// the curve allows: an arc's [`SEGMENTS`] to a whole turn (at least one), or as many as the build's [`super::Fineness`]
/// needs, a circle's all round: what a form is built of, and what its loops are found from. It keeps its id and GUID.
pub(crate) fn chorded(l: &SketchLine) -> SketchLine {
    use crate::curves::Curve;
    let curve = match &l.curve {
        Curve::Poly { points, arcs, closed: false } if points.len() == 2 && arcs.first().is_some_and(|t| *t != 0.0) => {
            let ax = Axis::new(points[0], points[1], arcs[0]);
            let len = ax.length();
            let n = super::fineness::steps(arcs[0], ax.radius().unwrap_or(0.0)).min(most_chords(len, 1));
            let mut pts: Vec<P2> = (0..n).map(|k| ax.at(len * k as f64 / n as f64, 0.0)).collect();
            pts[0] = points[0];
            pts.push(points[1]);
            Curve::Poly { points: pts, arcs: Vec::new(), closed: false }
        }
        Curve::Circle { centre, radius } => {
            let n = super::fineness::ring(*radius).min(most_chords(std::f64::consts::TAU * radius, 3));
            let ring = (0..n)
                .map(|k| (k as f64 * std::f64::consts::TAU / n as f64).sin_cos())
                .map(|(s, c)| P2(centre.0 + radius * c, centre.1 + radius * s))
                .collect();
            Curve::Poly { points: ring, arcs: Vec::new(), closed: true }
        }
        round @ (Curve::Ellipse { .. } | Curve::Spline { .. } | Curve::Fit { .. }) => {
            let mut points = super::fineness::chorded(round);
            // One that ends where it starts is a ring.
            let closed = points.len() > 3 && points[0].dist(points[points.len() - 1]) <= TOL;
            if closed {
                points.pop();
            }
            Curve::Poly { points, arcs: Vec::new(), closed }
        }
        other => other.clone(),
    };
    SketchLine { curve, ..l.clone() }
}

/// [`chorded`], for a line that joins others into loops: no chord of a curve is [`crate::sketch::JOIN`] long or less, since points that near are
/// one point to [`crate::sketch::solve`], which refuses a line with two of them. A tight bend, a bead's or a low arch's springing,
/// takes fewer chords there; the line's ends stay where they are.
pub(crate) fn outline(l: &SketchLine) -> SketchLine {
    use crate::curves::Curve;
    let mut out = chorded(l);
    // A line's own corners are the user's: too near, they're said.
    let round = match &l.curve {
        Curve::Poly { arcs, .. } => arcs.iter().any(|t| *t != 0.0),
        _ => true,
    };
    if round && let Curve::Poly { points, closed, .. } = &mut out.curve {
        *points = apart(points, *closed);
    }
    out
}

/// The points of a curve's chords, none within [`crate::sketch::JOIN`] of the next (round to the first, where `closed`): a stretch of shorter
/// chords spaced evenly along itself, [`MIN_CHORD`] apart, its ends and every longer chord kept.
fn apart(points: &[P2], closed: bool) -> Vec<P2> {
    let mut run = points.to_vec();
    if closed {
        run.extend(points.first().copied());
    }
    let near = |a: P2, b: P2| a.dist(b) <= crate::sketch::JOIN;
    if !run.windows(2).any(|w| near(w[0], w[1])) {
        return points.to_vec();
    }
    let mut spaced: Vec<P2> = run.first().copied().into_iter().collect();
    let mut i = 0;
    while i + 1 < run.len() {
        let mut j = i + 1;
        while j < run.len() && near(run[j - 1], run[j]) {
            j += 1;
        }
        // The chords from `i` to `j - 1` are the short ones; where there are none, the one to `i + 1` is long.
        let stretch = &run[i..j];
        let length: f64 = stretch.windows(2).map(|w| w[0].dist(w[1])).sum();
        let n = (length / MIN_CHORD).floor().max(1.0);
        let (mut gone, mut next) = (0.0, 1.0);
        for w in stretch.windows(2) {
            let d = w[0].dist(w[1]);
            while next < n && next * length / n <= gone + d {
                let along = if d > 0.0 { (next * length / n - gone) / d } else { 0.0 };
                spaced.push(w[0] + (w[1] - w[0]) * along);
                next += 1.0;
            }
            gone += d;
        }
        if stretch.len() > 1 {
            spaced.extend(stretch.last().copied());
        }
        if let Some(p) = run.get(j) {
            spaced.push(*p);
        }
        i = j;
    }
    // What a bend still brings within [`crate::sketch::JOIN`] is left out, never an end of the curve.
    let Some(end) = spaced.pop() else { return points.to_vec() };
    let mut kept: Vec<P2> = Vec::with_capacity(spaced.len() + 1);
    for p in spaced {
        if kept.last().is_none_or(|q| !near(*q, p)) {
            kept.push(p);
        }
    }
    while kept.len() > 1 && kept.last().is_some_and(|q| near(*q, end)) {
        kept.pop();
    }
    if !closed {
        kept.push(end);
    }
    kept
}

/// The shortest chord a curve is cut into, mm: past what a sketch joins ([`crate::sketch::JOIN`]), so the smallest arc or
/// circle a sketch takes isn't refused as a polyline with points too close to tell apart.
const MIN_CHORD: f64 = 2.0 * crate::sketch::JOIN;

/// The most chords a curve `length` mm long is cut into, none shorter than [`MIN_CHORD`], and never fewer than `least`.
fn most_chords(length: f64, least: usize) -> usize {
    if length.is_finite() && length > 0.0 { ((length / MIN_CHORD).floor() as usize).max(least) } else { least }
}

/// The most edges of other forms a sketch snaps to and picks.
pub const MAX_EDGES: usize = 20_000;
/// How far a reference plane's trace runs either way across a sketch's plane, mm: past anything a family holds.
const TRACE: f64 = 100_000.0;
/// How far apart, degrees, two faces of a solid turn at an edge for it to be one of its edges as drawn: less, and it is a
/// facet of a curved surface or a cap's diagonal.
const CREASE: f64 = 20.0;

/// What a sketch on a plane snaps to and picks (F5), in that plane's own axes: the traces of the family's reference planes
/// across it (lines with no ends), and the edges of its other forms and its reference lines, as seen square on to it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Targets {
    pub traces: Vec<(P2, P2)>,
    pub segments: Vec<(P2, P2)>,
    /// The plan's symbols, on a sketch whose plane is level (a region's on Ref. Level): each as its curve (an arc by its
    /// centre and quadrants as well as its ends) and a text's or a label's point (`anchors`).
    pub curves: Vec<crate::curves::Curve>,
    pub anchors: Vec<P2>,
}

/// The edges of solid `tris` as drawn: where two faces meet at more than [`CREASE`], or where a face has no neighbour.
pub fn creases(tris: &[[crate::view3d::P3; 3]]) -> Vec<(crate::view3d::P3, crate::view3d::P3)> {
    use crate::view3d::{P3, cross, dot};
    use std::collections::HashMap;
    let key = |p: &P3| p.map(|x| (x * 1e3).round() as i64);
    // Each edge by its ends to the micron: its ends, and the normals of the faces that share it.
    type Shared = (P3, P3, Vec<P3>);
    let mut edges: HashMap<([i64; 3], [i64; 3]), Shared> = HashMap::new();
    for t in tris {
        let n = cross(std::array::from_fn(|i| t[1][i] - t[0][i]), std::array::from_fn(|i| t[2][i] - t[0][i]));
        let len = dot(n, n).sqrt();
        if len <= 1e-12 {
            continue;
        }
        let n = n.map(|x| x / len);
        for k in 0..3 {
            let (a, b) = (t[k], t[(k + 1) % 3]);
            let (ka, kb) = (key(&a), key(&b));
            if ka == kb {
                continue;
            }
            let id = if ka < kb { (ka, kb) } else { (kb, ka) };
            edges.entry(id).or_insert_with(|| (a, b, Vec::new())).2.push(n);
        }
    }
    let crease = CREASE.to_radians().cos();
    let mut out: Vec<(P3, P3)> = edges
        .into_values()
        .filter(|(_, _, ns)| match ns.as_slice() {
            [a, b] => dot(*a, *b) < crease,
            _ => true,
        })
        .map(|(a, b, _)| (a, b))
        .collect();
    out.sort_by(|x, y| {
        x.0.partial_cmp(&y.0).unwrap_or(std::cmp::Ordering::Equal).then(x.1.partial_cmp(&y.1).unwrap_or(std::cmp::Ordering::Equal))
    });
    out.truncate(MAX_EDGES);
    out
}

impl super::Family {
    /// The edges of its forms but `skip` (the one being sketched again), sized by `values`, in its own axes, and its
    /// reference lines and the lines its reference planes were drawn as: what Pick Lines picks in {3D}.
    pub fn edges_3d(
        &self,
        values: &std::collections::BTreeMap<String, super::Val>,
        skip: Option<usize>,
    ) -> Vec<(crate::view3d::P3, crate::view3d::P3)> {
        let mut read = std::collections::HashMap::new();
        let mut out: Vec<(crate::view3d::P3, crate::view3d::P3)> = Vec::new();
        for i in (0..self.forms.len()).filter(|i| Some(*i) != skip) {
            if let Ok(Some(piece)) = self.solid(i, values, &mut read) {
                out.extend(creases(&piece.tris));
            }
            if out.len() >= MAX_EDGES {
                break;
            }
        }
        out.extend(self.lines.iter().map(|l| (l.start, l.end)));
        out.extend(self.planes.iter().filter(|p| !p.datum()).map(|p| (p.start, p.end)));
        out.truncate(MAX_EDGES);
        out
    }

    /// What a sketch on `host` snaps to, in its axes ([`Targets`]): each reference plane's trace across it (none for one
    /// parallel to it), and the other forms' edges and the reference lines seen square on to it (none for one square to it).
    pub fn sketch_targets(
        &self,
        values: &std::collections::BTreeMap<String, super::Val>,
        host: &super::PlaneRef,
        skip: Option<usize>,
    ) -> Targets {
        let Ok(f) = self.frame(host) else { return Targets::default() };
        let mut t = Targets::default();
        t.traces.extend(self.planes.iter().filter_map(|plane| trace_across(&f, &plane.frame())));
        for (a, b) in self.edges_3d(values, skip) {
            let ((p, _), (q, _)) = (f.local(a), f.local(b));
            if p.dist(q) > TOL {
                t.segments.push((p, q));
            }
        }
        // The symbols, drawn in the plan, on a level plane facing up (a region's sketch, a form's on a level): where they
        // stand on it, turned and moved but never over.
        if f.z[2] > 1.0 - 1e-9
            && let Ok(shapes) = self.snap_shapes(values)
        {
            let on = |p: P2| f.local([p.0, p.1, f.origin[2]]).0;
            for (_, shape) in shapes {
                match shape.moved(on) {
                    super::SnapShape::Curve(c) => t.curves.push(c),
                    super::SnapShape::Anchor(p) => t.anchors.push(p),
                }
            }
        }
        t
    }
}

/// Where plane `g` crosses plane `f`: its trace, in `f`'s axes, running [`TRACE`] either way; none where they are parallel.
pub fn trace_across(f: &super::Frame, g: &super::Frame) -> Option<(P2, P2)> {
    use crate::view3d::{cross, dot};
    let d = cross(f.z, g.z);
    let dd = dot(d, d);
    if dd < 1e-12 {
        return None;
    }
    // The point of both planes nearest the family's origin, and the way their crossing runs.
    let (h1, h2) = (dot(f.z, f.origin), dot(g.z, g.origin));
    let (a, b) = (cross(g.z, d), cross(d, f.z));
    let p0: crate::view3d::P3 = std::array::from_fn(|i| (h1 * a[i] + h2 * b[i]) / dd);
    let (q, _) = f.local(p0);
    let u = P2(dot(d, f.x), dot(d, f.y)).unit();
    Some((q - u * TRACE, q + u * TRACE))
}

/// Edge `(a, b)` of the family seen square on to plane `f`: its ends in the plane's axes, or why it has no line there.
pub fn on_plane(f: &super::Frame, (a, b): (crate::view3d::P3, crate::view3d::P3)) -> Result<(P2, P2), String> {
    let ((p, _), (q, _)) = (f.local(a), f.local(b));
    // Square to the plane as a way, however long: a line along what it faces, or of no length.
    let d: crate::view3d::P3 = std::array::from_fn(|i| b[i] - a[i]);
    let len = crate::view3d::dot(d, d).sqrt();
    if len <= 1e-9 || p.dist(q) <= len * 1e-6 {
        return Err("it runs square to the work plane: it has no line on it".into());
    }
    Ok((p, q))
}
