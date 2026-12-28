//! Revit's Draw panel: the shapes a line tool draws, and what the points clicked make of each. Detail lines, sketches
//! and walls draw with the same shapes (walls only those of lines and arcs), so what a click does is here, and a front
//! end only gathers the points.
//!
//! Each [`Shape`] takes so many points ([`Shape::clicks`]); a spline and a polyline take any number, finished by the
//! tool (Enter, in the desktop). [`make`] turns the points into the curves they draw, and the same with the cursor as
//! the last point is what a front end previews. Revit's Line, Rectangle, Inscribed and Circumscribed Polygon, Circle,
//! Start-End-Radius Arc, Center-ends Arc, Tangent End Arc, Spline, Ellipse and Partial Ellipse are all here; so are a
//! spline through points and a polyline, which Revit's detail lines don't have. Fillet Arc rounds two lines already
//! drawn ([`crate::curves::fillet`]), and Pick Lines copies one ([`pick`]).

mod crossing;

use bimcraft_i18n::ui_msg;

use serde::{Deserialize, Serialize};

use crate::curves::MIN_LENGTH;
use crate::curves::{self, Curve};
use crate::geom::P2;
use crate::model::{Element, Id, Model, TOL};

/// What the next clicks draw.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Shape {
    /// A line between two points; chained, the next starts where it ended.
    #[default]
    Line,
    /// Four lines between two opposite corners.
    Rectangle,
    /// A regular polygon about its centre, a corner at the second point.
    Inscribed,
    /// A regular polygon about its centre, a side's middle at the second point.
    Circumscribed,
    /// A circle about its centre, through the second point.
    Circle,
    /// An arc from its start to its end through a third point: Revit's Start-End-Radius Arc.
    Arc,
    /// An arc about its centre from its start round to its end: Revit's Center-ends Arc.
    CentreArc,
    /// An arc from the end of the line before, leaving it the way that line arrived: Revit's Tangent End Arc.
    TangentArc,
    /// An arc rounding the corner of two lines already drawn: Revit's Fillet Arc.
    Fillet,
    /// A spline by its control points.
    Spline,
    /// A spline through the points.
    FitSpline,
    /// An ellipse about its centre, its first axis to the second point, its second as far as the third lies from it.
    Ellipse,
    /// Half an ellipse across its first axis, from the first point to the second, its other radius to the third.
    PartialEllipse,
    /// One line through all the points.
    Polyline,
    /// A copy of a line, an edge or a wall's location line, picked.
    PickLines,
    /// A wall on the face of a mass, picked: Revit's Pick Faces, for walls only.
    PickFaces,
}

/// The Options Bar's settings a shape draws with.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Options {
    /// A polygon's sides.
    pub sides: usize,
    /// Revit's Radius: a circle, a polygon or a fillet this big, from one click less.
    pub radius: Option<f64>,
    /// Revit's Offset: drawn this far to the left of where it's clicked (negative, to the right).
    pub offset: f64,
}

impl Default for Options {
    fn default() -> Options {
        Options { sides: 6, radius: None, offset: 0.0 }
    }
}

/// The most sides a polygon has.
pub const MAX_SIDES: usize = 360;

impl Shape {
    /// Every shape, in the Draw panel's order.
    pub const ALL: [Shape; 16] = [
        Shape::Line,
        Shape::Rectangle,
        Shape::Inscribed,
        Shape::Circumscribed,
        Shape::Circle,
        Shape::Arc,
        Shape::CentreArc,
        Shape::TangentArc,
        Shape::Fillet,
        Shape::Spline,
        Shape::FitSpline,
        Shape::Ellipse,
        Shape::PartialEllipse,
        Shape::Polyline,
        Shape::PickLines,
        Shape::PickFaces,
    ];

    /// What it's called, as the Draw panel names it.
    pub fn label(self) -> &'static str {
        match self {
            Shape::Line => "Line",
            Shape::Rectangle => ui_msg!("Rectangle"),
            Shape::Inscribed => ui_msg!("Inscribed Polygon"),
            Shape::Circumscribed => ui_msg!("Circumscribed Polygon"),
            Shape::Circle => "Circle",
            Shape::Arc => ui_msg!("Start-End-Radius Arc"),
            Shape::CentreArc => ui_msg!("Center-ends Arc"),
            Shape::TangentArc => ui_msg!("Tangent End Arc"),
            Shape::Fillet => "Fillet Arc",
            Shape::Spline => ui_msg!("Spline"),
            Shape::FitSpline => ui_msg!("Spline Through Points"),
            Shape::Ellipse => ui_msg!("Ellipse"),
            Shape::PartialEllipse => ui_msg!("Partial Ellipse"),
            Shape::Polyline => ui_msg!("Polyline"),
            Shape::PickLines => ui_msg!("Pick Lines"),
            Shape::PickFaces => ui_msg!("Pick Faces"),
        }
    }

    /// Whether walls draw it: walls are lines and arcs, and stand on a mass's faces.
    pub fn for_walls(self) -> bool {
        !matches!(self, Shape::Spline | Shape::FitSpline | Shape::Ellipse | Shape::PartialEllipse | Shape::Polyline)
    }

    /// Whether lines draw it: all but Pick Faces.
    pub fn for_lines(self) -> bool {
        self != Shape::PickFaces
    }

    /// Whether it takes any number of points, until the tool finishes it.
    pub fn open_ended(self) -> bool {
        matches!(self, Shape::Spline | Shape::FitSpline | Shape::Polyline)
    }

    /// Whether the Options Bar's Offset puts what it draws beside the points clicked. A closed shape grows by it instead;
    /// a spline and a fillet take none.
    pub fn offsets(self) -> bool {
        matches!(self, Shape::Line | Shape::Arc | Shape::CentreArc | Shape::TangentArc | Shape::Polyline | Shape::PartialEllipse)
    }

    /// Whether the Options Bar has an Offset for it: beside the points clicked, or a closed shape grown or shrunk all
    /// round. A spline and a fillet take none.
    pub fn takes_offset(self) -> bool {
        !matches!(self, Shape::Spline | Shape::FitSpline | Shape::Fillet)
    }

    /// Whether, chained, the next starts where it ended.
    pub fn chains(self) -> bool {
        matches!(self, Shape::Line | Shape::Arc | Shape::TangentArc)
    }

    /// How many points make it; for one that takes any number, the fewest. Fillet Arc and Pick Lines pick lines
    /// instead (none).
    pub fn clicks(self, o: &Options) -> usize {
        let sized = usize::from(!o.radius.is_some_and(|r| r > MIN_LENGTH));
        match self {
            Shape::Line | Shape::Rectangle | Shape::TangentArc | Shape::Spline | Shape::FitSpline | Shape::Polyline => 2,
            Shape::Inscribed | Shape::Circumscribed | Shape::Circle => 1 + sized,
            Shape::Arc | Shape::CentreArc | Shape::Ellipse | Shape::PartialEllipse => 3,
            Shape::Fillet | Shape::PickLines | Shape::PickFaces => 0,
        }
    }
}

/// What the points make as `shape`, once there are enough of them (for a shape of any number, as many as there are):
/// the curves, offset as the options say; None while there aren't, or when they make nothing (on each other, in a
/// line). `tangent` is the way the line before ended, which a tangent arc leaves along.
pub fn make(shape: Shape, points: &[P2], o: &Options, tangent: Option<P2>) -> Option<Vec<Curve>> {
    let n = shape.clicks(o);
    if points.len() < n || (!shape.open_ended() && points.len() > n) || n == 0 {
        return None;
    }
    if points.iter().any(|p| !p.is_finite()) {
        return None;
    }
    let apart = |a: P2, b: P2| a.dist(b) > MIN_LENGTH;
    let radius = o.radius.filter(|r| r.is_finite() && *r > MIN_LENGTH);
    let made: Vec<Curve> = match (shape, points) {
        (Shape::Line, &[a, b]) if apart(a, b) => vec![Curve::line(a, b)],
        (Shape::Rectangle, &[a, b]) if (a.0 - b.0).abs() > MIN_LENGTH && (a.1 - b.1).abs() > MIN_LENGTH => {
            let ring = Curve::Poly { points: vec![a, P2(b.0, a.1), b, P2(a.0, b.1)], arcs: Vec::new(), closed: true };
            curves::explode(&grown(&ring, o.offset)?)
        }
        (Shape::Inscribed | Shape::Circumscribed, pts) => {
            let centre = *pts.first()?;
            let at = match (radius, pts.get(1)) {
                (Some(r), None) => centre + P2(r, 0.0),
                (_, Some(p)) => *p,
                _ => return None,
            };
            let sides = o.sides.clamp(3, MAX_SIDES);
            curves::explode(&grown(&curves::polygon(centre, at, sides, shape == Shape::Inscribed)?, o.offset)?)
        }
        (Shape::Circle, pts) => {
            let centre = *pts.first()?;
            let r = match (radius, pts.get(1)) {
                (Some(r), None) => r,
                (_, Some(p)) => centre.dist(*p),
                _ => return None,
            };
            if r <= MIN_LENGTH {
                return None;
            }
            vec![grown(&Curve::Circle { centre, radius: r }, o.offset)?]
        }
        (Shape::Arc, &[a, b, t]) if apart(a, b) => vec![Curve::arc_through(a, b, t)],
        (Shape::CentreArc, &[c, a, b]) if apart(c, a) && apart(c, b) => {
            // The shorter way round from its start to its end.
            let ccw = (a - c).cross(b - c) >= 0.0;
            vec![Curve::arc_centred(c, a, b, ccw)]
        }
        (Shape::TangentArc, &[a, b]) if apart(a, b) => vec![Curve::arc_tangent(a, tangent?, b)],
        (Shape::Spline, pts) if distinct(pts).len() >= 2 => vec![Curve::Spline { control: distinct(pts), knots: None }],
        (Shape::FitSpline, pts) if distinct(pts).len() >= 2 => vec![Curve::Fit { points: distinct(pts), tangents: [None, None] }],
        (Shape::Polyline, pts) => {
            let mut pts = distinct(pts);
            // Back on its first point, it closes.
            let closed = pts.len() > 3 && pts.first().zip(pts.last()).is_some_and(|(a, b)| !apart(*a, *b));
            if closed {
                pts.pop();
            }
            if pts.len() < 2 {
                return None;
            }
            vec![Curve::Poly { points: pts, arcs: Vec::new(), closed }]
        }
        (Shape::Ellipse, &[c, a, b]) if apart(c, a) => {
            let u = (a - c).unit();
            let second = (b - c).cross(u).abs();
            if second <= MIN_LENGTH {
                return None;
            }
            vec![grown(
                &Curve::Ellipse { centre: c, radii: [c.dist(a), second], angle: u.1.atan2(u.0).to_degrees(), span: None },
                o.offset,
            )?]
        }
        (Shape::PartialEllipse, &[a, b, t]) if apart(a, b) => {
            // Across from `b` to `a` round the side `t` is on: from parameter 0 (at `b`) to 180 (at `a`) when it's to the
            // left of `a` to `b`, else the other half.
            let (c, u) = ((a + b) * 0.5, (b - a).unit());
            let side = u.cross(t - c);
            if side.abs() <= MIN_LENGTH {
                return None;
            }
            let span = if side > 0.0 { [0.0, 180.0] } else { [180.0, 360.0] };
            vec![Curve::Ellipse { centre: c, radii: [a.dist(b) / 2.0, side.abs()], angle: u.1.atan2(u.0).to_degrees(), span: Some(span) }]
        }
        _ => return None,
    };
    // A closed shape grew by the offset as a whole, above; a spline takes none (the Options Bar hides it).
    let beside = o.offset != 0.0 && o.offset.is_finite() && shape.offsets();
    let made: Vec<Curve> = if beside { made.iter().map(|c| offset(c, o.offset)).collect::<Option<Vec<Curve>>>()? } else { made };
    made.iter().all(|c| c.check("").is_ok()).then_some(made)
}

/// A closed shape grown `by` mm all round (shrunk when negative), whichever way round it was drawn: its corners stay
/// joined.
fn grown(c: &Curve, by: f64) -> Option<Curve> {
    if by == 0.0 || !by.is_finite() {
        return Some(c.clone());
    }
    // Offset goes to the left: outside of a ring drawn clockwise, inside of one drawn the other way.
    let ccw = match c {
        Curve::Poly { points, .. } => crate::geom::area(points) > 0.0,
        _ => true,
    };
    offset(c, if ccw { -by } else { by })
}

/// What the numbers typed while `shape` has `n` points set, as the dimensions it shows name them: a rectangle's width
/// and height, a circle's or a polygon's radius, a third point's radius, angle or reach. None when what's typed is a
/// length from the last point toward the cursor, as a line's is.
pub fn numbers(shape: Shape, n: usize) -> &'static [&'static str] {
    match (shape, n) {
        (Shape::Rectangle, 1) => &["Width", "Height"],
        (Shape::Inscribed | Shape::Circumscribed | Shape::Circle, 1) => &["Radius"],
        (Shape::Arc, 2) => &["Radius"],
        (Shape::CentreArc, 2) => &["Angle"],
        (Shape::Ellipse | Shape::PartialEllipse, 2) => &["Radius"],
        _ => &[],
    }
}

/// The numbers [`numbers`] names as they are with the cursor at `cursor`: what the dimensions read.
pub fn reading(shape: Shape, points: &[P2], cursor: P2) -> Vec<f64> {
    match (shape, points) {
        (Shape::Rectangle, &[a]) => vec![(cursor.0 - a.0).abs(), (cursor.1 - a.1).abs()],
        (Shape::Inscribed | Shape::Circumscribed | Shape::Circle, &[c]) => vec![c.dist(cursor)],
        (Shape::Arc, &[a, b]) => {
            let arc = Curve::arc_through(a, b, cursor);
            arc.segments().first().and_then(|s| s.radius()).into_iter().collect()
        }
        (Shape::CentreArc, &[c, a]) => {
            let (u, v) = (a - c, cursor - c);
            vec![v.cross(u).abs().atan2(u.dot(v)).to_degrees()]
        }
        (Shape::Ellipse, &[c, a]) => vec![(cursor - c).cross((a - c).unit()).abs()],
        (Shape::PartialEllipse, &[a, b]) => vec![(cursor - (a + b) * 0.5).cross((b - a).unit()).abs()],
        _ => Vec::new(),
    }
}

/// The next point that makes `shape` what the numbers typed say (one for each of [`numbers`], None where the cursor's
/// is kept), on the cursor's side of what's drawn: None when they can't (an arc's radius shorter than half its chord,
/// an angle past 180°) or there's nothing to type.
pub fn typed(shape: Shape, points: &[P2], cursor: P2, values: &[Option<f64>]) -> Option<P2> {
    let now = reading(shape, points, cursor);
    let value = |i: usize| values.get(i).copied().flatten().or(now.get(i).copied()).filter(|v| v.is_finite() && *v > 0.0);
    let side = |u: P2, from: P2| if u.cross(cursor - from) >= 0.0 { 1.0 } else { -1.0 };
    let toward = |from: P2| if cursor.dist(from) > TOL { (cursor - from).unit() } else { P2(1.0, 0.0) };
    let sign = |d: f64| if d < 0.0 { -1.0 } else { 1.0 };
    let p = match (shape, points) {
        (Shape::Rectangle, &[a]) => a + P2(sign(cursor.0 - a.0) * value(0)?, sign(cursor.1 - a.1) * value(1)?),
        (Shape::Inscribed | Shape::Circumscribed | Shape::Circle, &[c]) => c + toward(c) * value(0)?,
        (Shape::Arc, &[a, b]) => {
            let (r, half) = (value(0)?, a.dist(b) / 2.0);
            if r < half - TOL {
                return None;
            }
            // The shorter way round, unless the cursor has it the longer.
            let rise = (r * r - half * half).max(0.0).sqrt();
            let long = Curve::arc_through(a, b, cursor)
                .segments()
                .first()
                .is_some_and(|s| s.radius().is_some_and(|rad| s.length() / rad > std::f64::consts::PI));
            let u = (b - a).unit();
            (a + b) * 0.5 + u.perp() * (side(u, a) * if long { r + rise } else { r - rise })
        }
        (Shape::CentreArc, &[c, a]) => {
            let angle = value(0)?;
            if angle >= 180.0 {
                return None;
            }
            let t = (a.1 - c.1).atan2(a.0 - c.0) + side(a - c, c) * angle.to_radians();
            c + P2(t.cos(), t.sin()) * c.dist(a)
        }
        (Shape::Ellipse, &[c, a]) => {
            let u = (a - c).unit();
            c + u.perp() * (side(u, c) * value(0)?)
        }
        (Shape::PartialEllipse, &[a, b]) => {
            let u = (b - a).unit();
            (a + b) * 0.5 + u.perp() * (side(u, a) * value(0)?)
        }
        _ => return None,
    };
    p.is_finite().then_some(p)
}

/// What a front end shows while the points are clicked and the cursor is at `cursor`: what they'd make with the cursor
/// as the next point, or the lines between the points so far and the cursor.
pub fn preview(shape: Shape, points: &[P2], cursor: P2, o: &Options, tangent: Option<P2>) -> Vec<Curve> {
    let mut with: Vec<P2> = points.to_vec();
    with.push(cursor);
    if let Some(made) = make(shape, &with, o, tangent) {
        return made;
    }
    with.windows(2).filter(|w| w[0].dist(w[1]) > TOL).map(|w| Curve::line(w[0], w[1])).collect()
}

/// A copy of `c`, `by` mm to its left (to its right when negative): Revit's Offset. Lines and arcs, polylines of them and
/// circles; None for an ellipse or a spline, or when it would turn inside out.
pub fn offset(c: &Curve, by: f64) -> Option<Curve> {
    if by == 0.0 {
        return Some(c.clone());
    }
    match c {
        Curve::Circle { centre, radius } => {
            // A circle runs counter-clockwise: its left is inside.
            let r = radius - by;
            (r > TOL).then_some(Curve::Circle { centre: *centre, radius: r })
        }
        Curve::Poly { arcs, closed, .. } => offset_poly(c, arcs, *closed, by),
        Curve::Ellipse { .. } | Curve::Spline { .. } | Curve::Fit { .. } => curves::offset_fit(c, by),
    }
}

/// How far a mitre may reach past the offset, in offsets: a corner sharper than about 1°, whose two moved sides would
/// meet miles out, is not offset.
const MITRE: f64 = 50.0;

/// A polyline of lines and arcs moved `by` to its left: each line along itself, each arc round its own centre (a radius
/// less `by` where it turns left, more where it turns right), and each corner where the two moved sides meet. None where a
/// side vanishes or turns round (the offset is further in than the line is wide), or two sides never meet.
fn offset_poly(c: &Curve, arcs: &[f64], closed: bool, by: f64) -> Option<Curve> {
    let segs = c.segments();
    let n = segs.len();
    if n == 0 || !by.is_finite() {
        return None;
    }
    let turn = |i: usize| arcs.get(i).copied().unwrap_or(0.0).signum();
    // Each side moved: the line it runs along, or the circle.
    let moved: Vec<Along> = segs
        .iter()
        .enumerate()
        .map(|(i, s)| match (s.centre(), s.radius(), arcs.get(i).is_some_and(|a| *a != 0.0)) {
            (Some(o), Some(r), true) => {
                let r = r - turn(i) * by;
                (r > TOL).then_some(Along::Circle(o, r))
            }
            _ => {
                let u = s.tangent(0.0).perp() * by;
                Some(Along::Line(s.start + u, s.end + u))
            }
        })
        .collect::<Option<_>>()?;
    // Where side `i` ends moved and where side `i + 1` begins moved: one point when they join smoothly.
    let (ends, starts): (Vec<P2>, Vec<P2>) = segs.iter().map(|s| (s.at(s.length(), by), s.at(0.0, by))).unzip();
    let join = |i: usize, j: usize| -> Option<P2> {
        let (from, to) = (ends[i], starts[j]);
        let here = (from + to) * 0.5;
        let reach = MITRE * by.abs().max(TOL);
        let x = crossings(moved[i], moved[j])
            .into_iter()
            .filter(|x| x.is_finite() && x.dist(here) <= reach)
            .min_by(|p, q| p.dist(here).total_cmp(&q.dist(here)));
        // Moved sides that don't cross, or only far away, still join when they already meet.
        x.or_else(|| (from.dist(to) <= TOL).then_some(here))
    };
    // The corners: an open line has its first and last where the first side begins and the last ends.
    let mut pts: Vec<P2> = Vec::with_capacity(n + 1);
    if closed {
        for k in 0..n {
            pts.push(join((k + n - 1) % n, k)?);
        }
    } else {
        pts.push(starts[0]);
        for k in 1..n {
            pts.push(join(k - 1, k)?);
        }
        pts.push(ends[n - 1]);
    }
    // Each side between its corners: a line stays straight and keeps its way; an arc turns about the same centre as far as
    // its corners now lie apart, the way it turned, and no further than a turn short of a circle.
    let mut out_arcs: Vec<f64> = Vec::with_capacity(n);
    for (i, s) in segs.iter().enumerate() {
        let (a, b) = (pts[i], pts[(i + 1) % pts.len()]);
        match moved[i] {
            Along::Line(..) => {
                if (b - a).dot(s.end - s.start) <= 0.0 {
                    return None;
                }
                out_arcs.push(0.0);
            }
            Along::Circle(o, _) => {
                let (t, was) = (turn(i), arcs.get(i).copied().unwrap_or(0.0).abs().to_radians());
                let angle = |p: P2| (p.1 - o.1).atan2(p.0 - o.0);
                let round = (t * (angle(b) - angle(a))).rem_euclid(std::f64::consts::TAU);
                // The turn nearest to what it was (it moves by less than a half turn).
                let now = was + (round - was + std::f64::consts::PI).rem_euclid(std::f64::consts::TAU) - std::f64::consts::PI;
                if !(now > 1e-9 && now < std::f64::consts::TAU) {
                    return None;
                }
                out_arcs.push(t * now.to_degrees());
            }
        }
    }
    let out = Curve::Poly { points: pts, arcs: if out_arcs.iter().all(|a| *a == 0.0) { Vec::new() } else { out_arcs }, closed };
    out.check("").is_ok().then_some(out)
}

/// Where two lines or circles (run on past their ends) cross: none, one or two points.
fn crossings(ga: Along, gb: Along) -> Vec<P2> {
    let line_circle = |p: P2, q: P2, o: P2, r: f64| -> Vec<P2> {
        let u = (q - p).unit();
        let f = p - o;
        let (bb, cc) = (f.dot(u), f.dot(f) - r * r);
        let disc = bb * bb - cc;
        if disc < 0.0 {
            return Vec::new();
        }
        let sq = disc.sqrt();
        vec![p + u * (-bb - sq), p + u * (-bb + sq)]
    };
    match (ga, gb) {
        (Along::Line(p, q), Along::Line(r, t)) => crate::geom::line_intersection(p, q, r, t).into_iter().collect(),
        (Along::Line(p, q), Along::Circle(o, r)) | (Along::Circle(o, r), Along::Line(p, q)) => line_circle(p, q, o, r),
        (Along::Circle(o1, r1), Along::Circle(o2, r2)) => {
            let d = o1.dist(o2);
            if d < 1e-9 || d > r1 + r2 || d < (r1 - r2).abs() {
                Vec::new()
            } else {
                let x = (d * d + r1 * r1 - r2 * r2) / (2.0 * d);
                let h = (r1 * r1 - x * x).max(0.0).sqrt();
                let u = (o2 - o1).unit();
                let m = o1 + u * x;
                vec![m + u.perp() * h, m - u.perp() * h]
            }
        }
    }
}

/// A curve picked to copy, `by` mm to the side it was picked on (`at`), as Pick Lines with an Offset does.
pub fn pick(c: &Curve, at: P2, by: f64) -> Option<Curve> {
    if by == 0.0 {
        return Some(c.clone());
    }
    let (t, _) = c.nearest(at);
    let left = c.tangent(t).cross(at - c.at(t)) >= 0.0;
    offset(c, if left { by.abs() } else { -by.abs() })
}

/// The line an element is drawn along, what Pick Lines copies: a detail line's curve, a wall's location line (straight or
/// an arc), a grid's line, a beam's or a pipe's axis.
pub fn element_curve(m: &Model, id: Id) -> Option<Curve> {
    match m.elements.get(id)? {
        Element::DetailLine(l) => Some(l.curve.clone()),
        Element::AreaLine(l) => Some(l.curve.clone()),
        Element::Wall(w) => Some(Curve::arc(w.start, w.end, w.arc)),
        Element::Grid(g) => Some(Curve::line(g.start, g.end)),
        // A curb's line, bends and all.
        Element::Curb(r) if r.curb.is_some() => {
            let points: Vec<P2> = crate::site::curb::points(r).iter().map(|p| P2(p[0], p[1])).collect();
            Some(Curve::Poly { points, arcs: Vec::new(), closed: r.curb.as_ref().is_some_and(|l| l.closed) })
        }
        crate::model::run_arm!(r) => Some(Curve::line(r.start, r.end)),
        _ => None,
    }
}

/// The walls curves make, each a segment of a location line: from, to, and how far it turns (degrees counter-clockwise,
/// as a wall's arc). A circle is two half circles; an ellipse or a spline makes none.
pub fn wall_segments(curves: &[Curve]) -> Vec<(P2, P2, f64)> {
    let mut out = Vec::new();
    for c in curves {
        match c {
            Curve::Poly { arcs, .. } => {
                for (i, s) in c.segments().iter().enumerate() {
                    out.push((s.start, s.end, arcs.get(i).copied().unwrap_or(0.0)));
                }
            }
            Curve::Circle { centre, radius } => {
                let (a, b) = (*centre + P2(*radius, 0.0), *centre - P2(*radius, 0.0));
                out.push((a, b, 180.0));
                out.push((b, a, 180.0));
            }
            _ => {}
        }
    }
    out
}

/// Two straight lines rounded where they meet (or would, extended) by an arc of `radius`: the first line cut back to the
/// arc, the arc, the second cut back to it, each line running the way it ran. None unless both are straight, they meet at
/// an angle and are long enough for it: Fillet Arc.
pub fn fillet_lines(a: &Curve, b: &Curve, radius: f64) -> Option<(Curve, Curve, Curve)> {
    let (Curve::Poly { points: pa, closed: false, .. }, Curve::Poly { points: pb, closed: false, .. }) = (a, b) else { return None };
    if pa.len() != 2 || pb.len() != 2 || a.kind() != "line" || b.kind() != "line" {
        return None;
    }
    let corner = crate::geom::line_intersection(pa[0], pa[1], pb[0], pb[1])?;
    // Each keeps its end away from the corner.
    let far = |p: &[P2]| if p[0].dist(corner) > p[1].dist(corner) { (p[0], true) } else { (p[1], false) };
    let ((fa, a_starts), (fb, b_starts)) = (far(pa), far(pb));
    let (p, q, arc) = curves::fillet(fa, corner, fb, radius)?;
    let la = if a_starts { Curve::line(fa, p) } else { Curve::line(p, fa) };
    let lb = if b_starts { Curve::line(fb, q) } else { Curve::line(q, fb) };
    (la.check("").is_ok() && lb.check("").is_ok()).then_some((la, arc, lb))
}

/// What a line or an arc runs along, out past its ends: a whole line, or a whole circle.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Along {
    Line(P2, P2),
    Circle(P2, f64),
}

fn along(c: &Curve) -> Option<Along> {
    match c {
        Curve::Poly { points, closed: false, .. } if points.len() == 2 => {
            let segs = c.segments();
            let s = segs.first()?;
            match (s.centre(), s.radius()) {
                (Some(o), Some(r)) => Some(Along::Circle(o, r)),
                _ => Some(Along::Line(s.start, s.end)),
            }
        }
        _ => None,
    }
}

/// Where two curves meet, run on past their ends, or none (parallel, apart). Two lines or arcs: the crossing nearest `near`.
/// With another shape (`crossing.rs`), one on the curves as they are drawn comes before one where they have to be run on.
pub fn meet(a: &Curve, b: &Curve, near: P2) -> Option<P2> {
    let (Some(ga), Some(gb)) = (along(a), along(b)) else { return crossing::meet(a, b, near) };
    crossings(ga, gb).into_iter().filter(|p| p.is_finite()).min_by(|x, y| x.dist(near).total_cmp(&y.dist(near)))
}

/// A curve trimmed or extended to `x` (on it, or on what it runs on along past its ends: a line, a circle, an ellipse, a
/// spline's straight way on): the end on the far side of `keep` from `x` stays, the other goes to `x`. None when that
/// leaves nothing, and for a closed curve, which has no end.
pub fn trim_to(c: &Curve, keep: P2, x: P2) -> Option<Curve> {
    if along(c).is_none() {
        return crossing::trim(c, keep, x);
    }
    let s = c.segments().into_iter().next()?;
    let made = match along(c)? {
        Along::Line(p, q) => {
            let u = (q - p).unit();
            let t = |r: P2| (r - p).dot(u);
            if t(keep) < t(x) { Curve::line(p, x) } else { Curve::line(x, q) }
        }
        Along::Circle(o, _) => {
            // Angles round the centre the way it turns, from its start.
            let sweep = s.length() / s.radius()?;
            let turn = match c {
                Curve::Poly { arcs, .. } => arcs.first().map_or(1.0, |a| a.signum()),
                _ => 1.0,
            };
            let angle = |r: P2| (r.1 - o.1).atan2(r.0 - o.0);
            let from = |r: P2| (turn * (angle(r) - angle(s.start))).rem_euclid(std::f64::consts::TAU);
            let (tk, tx) = (from(keep).min(sweep), from(x));
            // Ahead of the part kept, its end goes there; behind it, its start.
            let ahead = (tx - tk + std::f64::consts::PI).rem_euclid(std::f64::consts::TAU) - std::f64::consts::PI;
            if ahead > 0.0 {
                Curve::arc(s.start, x, turn * (tk + ahead).to_degrees())
            } else {
                Curve::arc(x, s.end, turn * (sweep - (tk + ahead)).to_degrees())
            }
        }
    };
    made.check("").is_ok().then_some(made)
}

/// Two curves trimmed or extended to where they meet, each keeping the part `keep` lies on: Trim/Extend to Corner.
pub fn corner(a: &Curve, keep_a: P2, b: &Curve, keep_b: P2) -> Option<(Curve, Curve)> {
    let x = meet(a, b, (keep_a + keep_b) * 0.5)?;
    Some((trim_to(a, keep_a, x)?, trim_to(b, keep_b, x)?))
}

/// The lines of a sketch with the handle at `from` (`Curve::handles`, within [`TOL`]) dragged to `to`: every line with one
/// there takes it, so lines joined there stay joined, and a line that ends where an ellipse or a spline ended goes with it
/// when the drag moves that end (an arch's jambs go with its centre). The end of part of an ellipse that is the end of an
/// axis too, an arch's springing point, goes where it is dragged as far as the other end, which stays, lets it: half an
/// ellipse stays level, and widens. Any other end of one slides round its ellipse. A drag that leaves no ellipse does
/// nothing.
pub fn drag(lines: &[Curve], from: P2, to: P2) -> Vec<Curve> {
    let is = |p: P2, q: P2| p.dist(q) <= TOL;
    let part = |c: &Curve| matches!(c, Curve::Ellipse { span: Some(_), .. });
    // Where the end of part of an ellipse there really goes: the lines joined there go to that.
    let slid = lines.iter().position(|c| part(c) && (is(c.start(), from) || is(c.end(), from)));
    let led = slid.map(|i| end_dragged(&lines[i], from, to));
    let to = match (slid, &led) {
        (Some(i), Some(now)) => {
            if is(lines[i].start(), from) {
                now.start()
            } else {
                now.end()
            }
        }
        _ => to,
    };
    let mut now: Vec<Curve> = lines
        .iter()
        .enumerate()
        .map(|(i, c)| match &led {
            Some(led) if slid == Some(i) => led.clone(),
            // Another part of an ellipse ending there: stretched to it, or it stays joined to nothing.
            Some(_) if part(c) && (is(c.start(), from) || is(c.end(), from)) => {
                let ends = [c.start(), c.end()].map(|e| if is(e, from) { to } else { e });
                crate::family::sketch::stretched(c, ends).unwrap_or_else(|| c.clone())
            }
            _ => {
                let moved = c.moved(from, to);
                if matches!(c, Curve::Ellipse { .. }) && moved.check("").is_err() { c.clone() } else { moved }
            }
        })
        .collect();
    // The ends an ellipse's other handles took along, and what is joined there.
    for i in 0..lines.len() {
        if !part(&lines[i]) || now[i] == lines[i] {
            continue;
        }
        for (was, goes) in [(lines[i].start(), now[i].start()), (lines[i].end(), now[i].end())] {
            if is(was, from) || was.dist(goes) <= 1e-9 {
                continue;
            }
            for (j, c) in lines.iter().enumerate().filter(|(j, c)| *j != i && !c.is_closed() && !part(c)) {
                if is(c.start(), was) || is(c.end(), was) {
                    now[j] = now[j].moved(was, goes);
                }
            }
        }
    }
    now
}

/// Part of an ellipse with the end it has at `from` dragged towards `to`: see [`drag`].
fn end_dragged(c: &Curve, from: P2, to: P2) -> Curve {
    let Curve::Ellipse { centre, radii, angle, .. } = c else { return c.clone() };
    let first = c.start().dist(from) <= TOL;
    let (end, other) = if first { (c.start(), c.end()) } else { (c.end(), c.start()) };
    let a = angle.to_radians();
    let axes = [P2(a.cos(), a.sin()), P2(-a.sin(), a.cos())];
    let at_axis = (0..2).any(|i| ((end - *centre).dot(axes[i]).abs() - radii[i].abs()).abs() <= 1e-6 * radii[i].abs().max(1.0));
    let sound = |c: Curve| c.check("").is_ok().then_some(c);
    if at_axis {
        // As far as the other end lets it: all the way, or along one of the axes.
        let by = to - end;
        let ways = [to, end + axes[0] * by.dot(axes[0]), end + axes[1] * by.dot(axes[1])];
        let stretch = |p: P2| crate::family::sketch::stretched(c, if first { [p, other] } else { [other, p] }).and_then(sound);
        return ways.into_iter().find_map(stretch).unwrap_or_else(|| c.clone());
    }
    sound(c.moved(end, to)).unwrap_or_else(|| c.clone())
}

/// The points, none on the one before.
fn distinct(points: &[P2]) -> Vec<P2> {
    let mut out: Vec<P2> = Vec::with_capacity(points.len());
    for p in points {
        if out.last().is_none_or(|q| q.dist(*p) > TOL) {
            out.push(*p);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_curve_doesnt_meet_itself_or_a_copy_lying_on_it() {
        let half = |turned: f64| Curve::Ellipse { centre: P2(0.0, 0.0), radii: [1000.0, 400.0], angle: turned, span: Some([0.0, 180.0]) };
        let spline = Curve::Fit { points: vec![P2(0.0, 0.0), P2(500.0, 200.0), P2(900.0, 0.0), P2(1300.0, 250.0)], tangents: [None, None] };
        for c in [half(0.0), spline] {
            let near = c.at((c.domain().0 + c.domain().1) * 0.5);
            assert_eq!(meet(&c, &c, near), None);
            // The same curve again a hair of rounding off, and going the other way.
            let copy = |c: &Curve| match c.clone() {
                Curve::Ellipse { centre, radii, angle, .. } => Curve::Ellipse { centre, radii, angle, span: Some([1e-9, 180.0]) },
                c => c.reversed(),
            };
            let x = meet(&c, &copy(&c), near);
            assert!(x.is_none_or(|x| x.dist(c.start()) < 1e-3 || x.dist(c.end()) < 1e-3), "{c:?}: {x:?}");
        }
        // Two that do cross still do.
        let x = meet(&half(0.0), &half(90.0), P2(-300.0, 300.0)).unwrap();
        assert!(half(0.0).nearest(x).1 < 1e-3 && half(90.0).nearest(x).1 < 1e-3, "{x:?}");
    }

    #[test]
    fn a_spline_run_on_keeps_few_enough_points_for_its_handles() {
        let c = Curve::Fit { points: vec![P2(0.0, 0.0), P2(500.0, 200.0), P2(900.0, 0.0), P2(1300.0, 250.0)], tangents: [None, None] };
        let end = c.end() + c.tangent(c.domain().1) * 500.0;
        let Some(Curve::Fit { points, .. }) = trim_to(&c, P2(100.0, 0.0), end) else { panic!() };
        assert!(points.len() <= 28, "{}", points.len());
    }

    fn one(shape: Shape, pts: &[(f64, f64)]) -> Vec<Curve> {
        let pts: Vec<P2> = pts.iter().map(|&(x, y)| P2(x, y)).collect();
        make(shape, &pts, &Options::default(), Some(P2(1.0, 0.0))).unwrap_or_else(|| panic!("{shape:?} makes nothing"))
    }

    #[test]
    fn each_shape_takes_its_clicks_and_makes_what_revit_draws() {
        let o = Options::default();
        assert_eq!(one(Shape::Line, &[(0.0, 0.0), (1000.0, 0.0)]), vec![Curve::line(P2(0.0, 0.0), P2(1000.0, 0.0))]);
        assert_eq!(one(Shape::Rectangle, &[(0.0, 0.0), (2000.0, 1000.0)]).len(), 4);
        let hex = one(Shape::Inscribed, &[(0.0, 0.0), (1000.0, 0.0)]);
        assert_eq!(hex.len(), 6, "six sides unless told");
        assert!(hex.iter().all(|c| (c.length() - 1000.0).abs() < 1e-6));
        let sq = make(Shape::Circumscribed, &[P2(0.0, 0.0), P2(1000.0, 0.0)], &Options { sides: 4, ..o }, None).unwrap_or_default();
        assert!(sq.iter().all(|c| (c.length() - 2000.0).abs() < 1e-6), "touching the circle: {sq:?}");
        assert_eq!(one(Shape::Circle, &[(0.0, 0.0), (0.0, 500.0)]), vec![Curve::Circle { centre: P2(0.0, 0.0), radius: 500.0 }]);
        let arc = &one(Shape::Arc, &[(0.0, 0.0), (2000.0, 0.0), (1000.0, 1000.0)])[0];
        assert!(arc.middle().dist(P2(1000.0, 1000.0)) < 1.0);
        let quarter = &one(Shape::CentreArc, &[(0.0, 0.0), (1000.0, 0.0), (0.0, 300.0)])[0];
        assert!(quarter.end().dist(P2(0.0, 1000.0)) < 1e-6 && (quarter.length() - std::f64::consts::FRAC_PI_2 * 1000.0).abs() < 1e-6);
        let t = &one(Shape::TangentArc, &[(0.0, 0.0), (1000.0, 1000.0)])[0];
        assert!(t.tangent(0.0).dist(P2(1.0, 0.0)) < 1e-9, "leaving as the line before arrived");
        assert!(make(Shape::TangentArc, &[P2(0.0, 0.0), P2(1000.0, 0.0)], &o, None).is_none(), "nothing to be tangent to");
        assert_eq!(one(Shape::Spline, &[(0.0, 0.0), (1000.0, 1000.0), (2000.0, 0.0)])[0].kind(), "spline");
        assert_eq!(one(Shape::FitSpline, &[(0.0, 0.0), (1000.0, 1000.0), (2000.0, 0.0)])[0].kind(), "fitted spline");
        let e = &one(Shape::Ellipse, &[(0.0, 0.0), (0.0, 2000.0), (700.0, 500.0)])[0];
        assert_eq!(e, &Curve::Ellipse { centre: P2(0.0, 0.0), radii: [2000.0, 700.0], angle: 90.0, span: None });
        let half = &one(Shape::PartialEllipse, &[(0.0, 0.0), (4000.0, 0.0), (2000.0, 1000.0)])[0];
        assert!(half.middle().dist(P2(2000.0, 1000.0)) < 1.0 && half.start().dist(P2(4000.0, 0.0)) < 1e-6, "{half:?}");
        let below = &one(Shape::PartialEllipse, &[(0.0, 0.0), (4000.0, 0.0), (2000.0, -1000.0)])[0];
        assert!(below.middle().dist(P2(2000.0, -1000.0)) < 1.0);
        let ring = &one(Shape::Polyline, &[(0.0, 0.0), (1000.0, 0.0), (1000.0, 1000.0), (0.0, 0.0)])[0];
        assert!(ring.is_closed(), "back on its first point it closes");
        // Too few or too many points, or points on each other, make nothing.
        assert!(make(Shape::Arc, &[P2(0.0, 0.0), P2(1000.0, 0.0)], &o, None).is_none());
        assert!(make(Shape::Line, &[P2(0.0, 0.0), P2(0.0005, 0.0)], &o, None).is_none());
        assert!(make(Shape::Line, &[P2(0.0, 0.0), P2(0.5, 0.0)], &o, None).is_some(), "a line under a millimetre is drawn");
        assert!(make(Shape::Ellipse, &[P2(0.0, 0.0), P2(1000.0, 0.0), P2(2000.0, 0.0)], &o, None).is_none(), "flat");
        assert!(make(Shape::Line, &[P2(f64::NAN, 0.0), P2(1.0, 0.0)], &o, None).is_none());
    }

    #[test]
    fn radius_takes_a_click_off_and_offset_draws_beside_the_clicks() {
        let o = Options { radius: Some(800.0), ..Options::default() };
        assert_eq!(Shape::Circle.clicks(&o), 1);
        assert_eq!(make(Shape::Circle, &[P2(10.0, 10.0)], &o, None), Some(vec![Curve::Circle { centre: P2(10.0, 10.0), radius: 800.0 }]));
        let off = Options { offset: 500.0, ..Options::default() };
        let l = make(Shape::Line, &[P2(0.0, 0.0), P2(1000.0, 0.0)], &off, None).unwrap_or_default();
        assert_eq!(l, vec![Curve::line(P2(0.0, 500.0), P2(1000.0, 500.0))], "to its left");
        let r = make(Shape::Rectangle, &[P2(0.0, 0.0), P2(2000.0, 1000.0)], &Options { offset: -100.0, ..Options::default() }, None)
            .unwrap_or_default();
        assert_eq!(r.len(), 4);
        let control = vec![P2(0.0, 0.0), P2(1.0e3, 1.0e3), P2(2.0e3, 0.0)];
        let spline = make(Shape::Spline, &control, &off, None);
        assert_eq!(spline, Some(vec![Curve::Spline { control, knots: None }]), "a spline takes no offset: the Options Bar hides it");
    }

    #[test]
    fn offset_keeps_a_polylines_corners_mitred_and_its_arcs_concentric() {
        let p = Curve::Poly { points: vec![P2(0.0, 0.0), P2(1000.0, 0.0), P2(1000.0, 1000.0)], arcs: vec![], closed: false };
        let o = offset(&p, 100.0).unwrap_or_else(|| panic!("offset"));
        assert_eq!(o, Curve::Poly { points: vec![P2(0.0, 100.0), P2(900.0, 100.0), P2(900.0, 1000.0)], arcs: vec![], closed: false });
        let arc = Curve::arc(P2(0.0, 0.0), P2(2000.0, 0.0), -180.0);
        let inside = offset(&arc, -200.0).unwrap_or_else(|| panic!("arc"));
        assert!(inside.points().iter().all(|q| (q.dist(P2(1000.0, 0.0)) - 800.0).abs() < 1e-6), "{inside:?}");
        assert!(offset(&Curve::Circle { centre: P2(0.0, 0.0), radius: 100.0 }, 200.0).is_none(), "inside out");
        let picked = pick(&Curve::line(P2(0.0, 0.0), P2(1000.0, 0.0)), P2(500.0, -50.0), 300.0).unwrap_or_else(|| panic!("pick"));
        assert_eq!(picked, Curve::line(P2(0.0, -300.0), P2(1000.0, -300.0)), "to the side it was picked on");
    }

    #[test]
    fn an_offset_polyline_keeps_each_arc_about_its_own_centre_at_a_corner_that_is_not_tangent_too() {
        // A line, then an arc leaving it 45° to the left: radius 1000, from (1000, 0) up to (1000, 1414.2).
        let top = 1000.0 * 2f64.sqrt();
        let p = Curve::Poly { points: vec![P2(0.0, 0.0), P2(1000.0, 0.0), P2(1000.0, top)], arcs: vec![0.0, 90.0], closed: false };
        for (by, radius) in [(100.0, 900.0), (-100.0, 1100.0)] {
            let o = offset(&p, by).unwrap_or_else(|| panic!("offset {by}"));
            let (segs, was) = (o.segments(), p.segments());
            assert!(segs[1].centre().zip(was[1].centre()).is_some_and(|(c, w)| c.dist(w) < 1e-6), "{by}: about the same centre");
            assert!(segs[1].radius().is_some_and(|r| (r - radius).abs() < 1e-6), "{by}: radius {:?}", segs[1].radius());
            // No point of it lies nearer the line than the offset (the chords of an arc may sag by FLAT): it was down to 90.4 mm.
            let nearest = o.points().iter().map(|q| p.nearest(*q).1).fold(f64::INFINITY, f64::min);
            assert!(nearest >= by.abs() - curves::FLAT - 1e-6, "{by}: {nearest} mm from the original");
        }
        // The same of a D: a half disc, its flat side and its arc, grown and shrunk by a hundred.
        let d = Curve::Poly { points: vec![P2(0.0, 0.0), P2(4000.0, 0.0)], arcs: vec![0.0, 180.0], closed: true };
        let radii: Vec<f64> = [100.0, -100.0]
            .iter()
            .map(|by| offset(&d, *by).and_then(|o| o.segments().iter().find_map(|s| s.radius())).unwrap_or_default())
            .collect();
        assert!(radii.iter().any(|r| (r - 2100.0).abs() < 1e-6) && radii.iter().any(|r| (r - 1900.0).abs() < 1e-6), "{radii:?}");
    }

    #[test]
    fn an_offset_further_in_than_a_shape_is_wide_is_none_not_a_smaller_one_turned_inside_out() {
        let ring = |s: f64| Curve::Poly { points: vec![P2(0.0, 0.0), P2(s, 0.0), P2(s, s), P2(0.0, s)], arcs: vec![], closed: true };
        // Counter-clockwise, so its left is in: 600 into a square a metre across is past its middle.
        assert!(offset(&ring(1000.0), 600.0).is_none(), "was a flipped square 200 across");
        let inner = offset(&ring(1000.0), 400.0).unwrap_or_else(|| panic!("400 in"));
        assert!((inner.length() - 800.0).abs() < 1e-6, "{}", inner.length());
        assert!(offset(&ring(1000.0), -600.0).is_some(), "out, it only grows");
        // Through the Options Bar's Offset: a rectangle shrunk by more than half of it makes nothing.
        let o = Options { offset: -600.0, ..Options::default() };
        assert!(make(Shape::Rectangle, &[P2(0.0, 0.0), P2(1000.0, 1000.0)], &o, None).is_none());
        // An arc whose radius the offset would use up, and a side that turns round.
        assert!(offset(&Curve::arc(P2(0.0, 0.0), P2(2000.0, 0.0), 180.0), 1100.0).is_none());
        assert!(offset(&Curve::arc(P2(0.0, 0.0), P2(2000.0, 0.0), 180.0), -1100.0).is_some());
    }

    #[test]
    fn a_rectangle_and_a_polygon_grow_and_shrink_by_the_offset_with_their_corners_made_whichever_way_they_are_drawn() {
        use crate::sketch::{SketchLine, solve};
        let area = |curves: Vec<Curve>| {
            let lines: Vec<SketchLine> = curves.into_iter().map(SketchLine::from).collect();
            solve(&lines).map(|p| p.area()).unwrap_or(f64::NAN)
        };
        for (a, b) in [
            (P2(0.0, 0.0), P2(2000.0, 1000.0)),
            (P2(2000.0, 1000.0), P2(0.0, 0.0)),
            (P2(0.0, 1000.0), P2(2000.0, 0.0)),
            (P2(2000.0, 0.0), P2(0.0, 1000.0)),
        ] {
            for (by, sides) in [(100.0, 2200.0 * 1200.0), (-100.0, 1800.0 * 800.0), (0.0, 2000.0 * 1000.0)] {
                let o = Options { offset: by, ..Options::default() };
                let made = make(Shape::Rectangle, &[a, b], &o, None).unwrap_or_default();
                assert_eq!(made.len(), 4);
                assert!((area(made) - sides).abs() < 1e-3, "{a:?} to {b:?}, offset {by}");
            }
        }
        // A hexagon of apothem 866.025 (corner at 1000): +100 makes it one of 966.025, whose area is 2·√3·a².
        let hex = |by: f64, shape: Shape| {
            let o = Options { offset: by, ..Options::default() };
            area(make(shape, &[P2(0.0, 0.0), P2(1000.0, 0.0)], &o, None).unwrap_or_default())
        };
        let a = 1000.0 * 3f64.sqrt() / 2.0;
        for (by, apothem) in [(100.0, a + 100.0), (-100.0, a - 100.0)] {
            let want = 2.0 * 3f64.sqrt() * apothem * apothem;
            assert!((hex(by, Shape::Inscribed) - want).abs() < 1e-3, "inscribed {by}: {}", hex(by, Shape::Inscribed));
        }
        // Circumscribed: the side's middle is the clicked point, 1000 out, so +100 makes the apothem 1100.
        assert!((hex(100.0, Shape::Circumscribed) - 2.0 * 3f64.sqrt() * 1100.0 * 1100.0).abs() < 1e-3);
    }

    #[test]
    fn the_preview_is_the_shape_the_cursor_would_finish_or_the_lines_so_far() {
        let o = Options::default();
        let arc = preview(Shape::Arc, &[P2(0.0, 0.0), P2(2000.0, 0.0)], P2(1000.0, 1000.0), &o, None);
        assert_eq!(arc.len(), 1);
        assert_eq!(arc[0].kind(), "arc");
        let rubber = preview(Shape::Arc, &[P2(0.0, 0.0)], P2(1000.0, 0.0), &o, None);
        assert_eq!(rubber, vec![Curve::line(P2(0.0, 0.0), P2(1000.0, 0.0))]);
        let spline = preview(Shape::Spline, &[P2(0.0, 0.0), P2(1000.0, 1000.0)], P2(2000.0, 0.0), &o, None);
        assert_eq!(spline[0].kind(), "spline");
        assert!(Shape::ALL.iter().all(|s| !s.label().is_empty()));
        assert_eq!(Shape::ALL.iter().filter(|s| s.for_walls()).count(), 11);
        assert_eq!(Shape::ALL.iter().filter(|s| !s.for_lines()).collect::<Vec<_>>(), [&Shape::PickFaces]);
    }

    #[test]
    fn trim_and_extend_bring_lines_and_arcs_to_where_they_meet() {
        // Two lines short of their corner: both extended to it.
        let (a, b) = (Curve::line(P2(0.0, 0.0), P2(800.0, 0.0)), Curve::line(P2(1000.0, 200.0), P2(1000.0, 1000.0)));
        let (ta, tb) = corner(&a, P2(100.0, 0.0), &b, P2(1000.0, 900.0)).unwrap_or_else(|| panic!("corner"));
        assert_eq!((ta, tb), (Curve::line(P2(0.0, 0.0), P2(1000.0, 0.0)), Curve::line(P2(1000.0, 0.0), P2(1000.0, 1000.0))));
        // Two lines crossing: each trimmed back to the crossing, keeping the part picked.
        let (a, b) = (Curve::line(P2(0.0, 0.0), P2(2000.0, 0.0)), Curve::line(P2(1000.0, -500.0), P2(1000.0, 1000.0)));
        let (ta, tb) = corner(&a, P2(1500.0, 0.0), &b, P2(1000.0, 500.0)).unwrap_or_else(|| panic!("corner"));
        assert_eq!((ta, tb), (Curve::line(P2(1000.0, 0.0), P2(2000.0, 0.0)), Curve::line(P2(1000.0, 0.0), P2(1000.0, 1000.0))));
        // An arc extended along its circle to a line.
        let arc = Curve::arc(P2(1000.0, 0.0), P2(0.0, 1000.0), 90.0);
        let line = Curve::line(P2(-2000.0, 0.0), P2(-500.0, 0.0));
        let x = meet(&arc, &line, P2(-1000.0, 0.0)).unwrap_or_else(|| panic!("meet"));
        assert!(x.dist(P2(-1000.0, 0.0)) < 1e-6, "{x:?}");
        let longer = trim_to(&arc, P2(700.0, 700.0), x).unwrap_or_else(|| panic!("trim"));
        assert!(longer.end().dist(P2(-1000.0, 0.0)) < 1e-6 && longer.start().dist(P2(1000.0, 0.0)) < 1e-6);
        assert!((longer.length() - std::f64::consts::PI * 1000.0).abs() < 1e-6, "a half circle now");
        assert!(
            meet(&Curve::line(P2(0.0, 0.0), P2(1.0e3, 0.0)), &Curve::line(P2(0.0, 5.0), P2(1.0e3, 5.0)), P2(0.0, 0.0)).is_none(),
            "parallel"
        );
    }

    fn half_ellipse() -> Curve {
        Curve::Ellipse { centre: P2(0.0, 0.0), radii: [1000.0, 400.0], angle: 0.0, span: Some([0.0, 180.0]) }
    }

    fn turn(p: P2) -> P2 {
        P2(p.0 * 0.3f64.cos() - p.1 * 0.3f64.sin(), p.0 * 0.3f64.sin() + p.1 * 0.3f64.cos())
    }

    fn near(p: P2, q: P2) -> bool {
        p.dist(q) < 1e-6
    }

    /// A door's outline: a sill, two jambs and half an ellipse over them, 2000 wide and 400 high.
    fn arched() -> Vec<Curve> {
        let (a, b, c, d) = (P2(-1000.0, -2000.0), P2(1000.0, -2000.0), P2(1000.0, 0.0), P2(-1000.0, 0.0));
        vec![Curve::line(a, b), Curve::line(b, c), half_ellipse(), Curve::line(d, a)]
    }

    fn joined(lines: &[Curve]) -> bool {
        (0..lines.len()).all(|i| near(lines[i].end(), lines[(i + 1) % lines.len()].start()))
    }

    #[test]
    fn dragging_an_arch_by_its_handles_keeps_its_jambs_joined() {
        // Its crown: the rise alone.
        let up = drag(&arched(), P2(0.0, 400.0), P2(130.0, 600.0));
        assert_eq!(up[2], Curve::Ellipse { centre: P2(0.0, 0.0), radii: [1000.0, 600.0], angle: 0.0, span: Some([0.0, 180.0]) });
        assert_eq!((&up[0], &up[1], &up[3]), (&arched()[0], &arched()[1], &arched()[3]));
        // Its centre: both jambs' tops with it.
        let moved = drag(&arched(), P2(0.0, 0.0), P2(0.0, 250.0));
        assert!(joined(&moved) && near(moved[1].end(), P2(1000.0, 250.0)) && near(moved[3].end(), P2(-1000.0, -2000.0)), "{moved:?}");
        // A springing point: the other stays, and it stays level with it however the cursor strays.
        let wide = drag(&arched(), P2(1000.0, 0.0), P2(1400.0, 90.0));
        assert!(joined(&wide) && near(wide[1].end(), P2(1400.0, 0.0)) && near(wide[2].end(), P2(-1000.0, 0.0)), "{wide:?}");
        assert!(
            matches!(&wide[2], Curve::Ellipse { centre, radii, .. } if near(*centre, P2(200.0, 0.0)) && near(P2(radii[0], radii[1]), P2(1200.0, 400.0)))
        );
        // Dragged past the other, nothing.
        assert_eq!(drag(&arched(), P2(1000.0, 0.0), P2(-1500.0, 0.0)), arched());
        // A line's own corner, and a spline's point, as before.
        assert!(joined(&drag(&arched(), P2(1000.0, -2000.0), P2(1200.0, -2100.0))));
        let s = Curve::Fit { points: vec![P2(0.0, 0.0), P2(50.0, 80.0), P2(100.0, 0.0)], tangents: [None, None] };
        assert_eq!(drag(std::slice::from_ref(&s), P2(50.0, 80.0), P2(50.0, 90.0))[0].vertices()[1], P2(50.0, 90.0));
    }

    #[test]
    fn an_end_of_part_of_an_ellipse_slides_round_it_and_the_line_there_goes_with_it() {
        let arc = Curve::Ellipse { centre: P2(0.0, 0.0), radii: [1000.0, 400.0], angle: 0.0, span: Some([30.0, 150.0]) };
        let post = Curve::line(P2(arc.start().0, -500.0), arc.start());
        let now = drag(&[post, arc.clone()], arc.start(), P2(990.0, 20.0));
        assert!(near(now[0].end(), now[1].start()) && now[1].start().0 > 980.0 && near(now[1].end(), arc.end()), "{now:?}");
        // Two quarters meeting at the crown, taken up together.
        let quarter = |a: f64, b: f64| Curve::Ellipse { centre: P2(0.0, 0.0), radii: [1000.0, 400.0], angle: 0.0, span: Some([a, b]) };
        let now = drag(&[quarter(0.0, 90.0), quarter(90.0, 180.0)], P2(0.0, 400.0), P2(0.0, 500.0));
        assert!(near(now[0].end(), P2(0.0, 500.0)) && near(now[1].start(), P2(0.0, 500.0)), "{now:?}");
        assert!(near(now[0].start(), P2(1000.0, 0.0)) && near(now[1].end(), P2(-1000.0, 0.0)));
    }

    #[test]
    fn a_line_and_part_of_an_ellipse_trim_and_extend_to_each_other() {
        let arch = half_ellipse();
        // A line reaches up to the arch's crown, and one through it is cut there.
        let up = Curve::line(P2(0.0, -500.0), P2(0.0, 100.0));
        let x = meet(&up, &arch, P2(0.0, 0.0)).unwrap();
        assert!(near(x, P2(0.0, 400.0)), "{x:?}");
        assert!(near(trim_to(&up, P2(0.0, 0.0), x).unwrap().end(), x));
        // The arch is cut where a line crosses it, on the side kept, its other end as it was.
        let post = Curve::line(P2(600.0, 0.0), P2(600.0, 900.0));
        let x = meet(&arch, &post, P2(-900.0, 100.0)).unwrap();
        assert!(near(x, P2(600.0, 320.0)), "{x:?}");
        let left = trim_to(&arch, P2(-600.0, 320.0), x).unwrap();
        assert!(near(left.start(), x) && near(left.end(), arch.end()), "{left:?}");
        let right = trim_to(&arch, P2(960.0, 112.0), x).unwrap();
        assert!(near(right.start(), arch.start()) && near(right.end(), x), "{right:?}");
        assert!(matches!((&left, &right), (Curve::Ellipse { radii: [1000.0, 400.0], .. }, Curve::Ellipse { .. })), "still an ellipse");
        // Run on round its ellipse, it reaches a line below it.
        let below = Curve::line(P2(-2000.0, -240.0), P2(0.0, -240.0));
        let x = meet(&arch, &below, P2(-900.0, 50.0)).unwrap();
        assert!(near(x, P2(-800.0, -240.0)), "{x:?}");
        let longer = trim_to(&arch, P2(-900.0, 174.0), x).unwrap();
        assert!(near(longer.start(), arch.start()) && near(longer.end(), x) && longer.length() > arch.length(), "{longer:?}");
    }

    #[test]
    fn an_arch_and_its_jamb_meet_at_the_springing_point() {
        // The jamb's line only touches the ellipse, just where the arch ends.
        let arch = half_ellipse();
        for (short, end) in [(P2(1000.0, -200.0), P2(1000.0, 0.0)), (P2(1000.0, 700.0), P2(1000.0, 0.0))] {
            let jamb = Curve::line(P2(1000.0, -2000.0), short);
            let (a, b) = corner(&arch, P2(0.0, 400.0), &jamb, P2(1000.0, -1500.0)).unwrap();
            assert!(near(a.start(), end) && near(a.end(), P2(-1000.0, 0.0)), "{a:?}");
            assert!(near(b.end(), end) && near(b.start(), P2(1000.0, -2000.0)), "{b:?}");
        }
        // Turned, its springing points aren't round numbers.
        let turned = arch.map(|p| turn(p) + P2(123.4, -56.7));
        let jamb = Curve::line(P2(1000.0, -2000.0), P2(1000.0, -300.0)).map(|p| turn(p) + P2(123.4, -56.7));
        let (a, b) = corner(&turned, turned.middle(), &jamb, jamb.start()).unwrap();
        assert!(near(a.start(), turned.start()) && near(b.end(), turned.start()), "{a:?} {b:?}");
        assert!(jamb.start().dist(b.end()) > 1999.0);
    }

    #[test]
    fn splines_are_cut_where_they_cross_and_run_on_straight_to_what_they_miss() {
        let pts = vec![P2(0.0, 0.0), P2(500.0, 300.0), P2(1000.0, -200.0), P2(1500.0, 100.0)];
        for c in [Curve::Spline { control: pts.clone(), knots: None }, Curve::Fit { points: pts, tangents: [None, None] }] {
            // Cut: the part kept is the curve it was.
            let post = Curve::line(P2(700.0, -900.0), P2(700.0, 900.0));
            let x = meet(&c, &post, P2(0.0, 0.0)).unwrap();
            assert!((x.0 - 700.0).abs() < 1e-6 && c.dist(x) < 0.1);
            let part = trim_to(&c, P2(100.0, 50.0), x).unwrap();
            assert!(near(part.start(), c.start()) && near(part.end(), x));
            // Drawn in chords up to a quarter of a millimetre from the curve, both.
            assert!(part.points().iter().all(|p| c.nearest(*p).1 < 0.06), "{part:?}");
            assert!(part.handles().len() < 20, "and it has a few points, not a crowd of them: {}", part.handles().len());
            // Run on: straight, the way it ended, and the curve as it was up to there.
            for (wall, keep) in [(2000.0, c.end()), (-300.0, c.start())] {
                let wall = Curve::line(P2(wall, -5000.0), P2(wall, 5000.0));
                let x = meet(&c, &wall, keep).unwrap();
                let longer = trim_to(&c, keep, x).unwrap();
                longer.check("").unwrap();
                let (moved, stays, was, other) = if keep == c.end() {
                    (longer.end(), longer.start(), c.end(), c.start())
                } else {
                    (longer.start(), longer.end(), c.start(), c.end())
                };
                assert!(near(moved, x) && near(stays, other), "{longer:?}");
                assert_eq!(longer.kind(), c.kind());
                assert!(c.points().iter().all(|p| longer.nearest(*p).1 < 0.06), "it runs where it ran");
                assert!((longer.length() - c.length() - was.dist(x)).abs() < 0.2, "and straight on from there");
                // And back again.
                let back = trim_to(&longer, c.middle(), was).unwrap();
                assert!((back.length() - c.length()).abs() < 0.2);
            }
        }
    }

    #[test]
    fn a_line_reaches_a_whole_ellipse_a_circle_and_a_spline_and_what_is_closed_has_no_end_to_trim() {
        let whole = Curve::Ellipse { centre: P2(0.0, 0.0), radii: [1000.0, 400.0], angle: 90.0, span: None };
        let circle = Curve::Circle { centre: P2(0.0, 0.0), radius: 500.0 };
        let line = Curve::line(P2(3000.0, 0.0), P2(2000.0, 0.0));
        for (edge, at) in [(&whole, P2(400.0, 0.0)), (&circle, P2(500.0, 0.0))] {
            let x = meet(&line, edge, P2(2500.0, 0.0)).unwrap();
            assert!(near(x, at), "{x:?}");
            assert!(near(trim_to(&line, P2(2500.0, 0.0), x).unwrap().end(), at));
            assert!(trim_to(edge, P2(0.0, 400.0), x).is_none(), "nothing to trim");
        }
        // Two curves that cross four times: the nearest the pick, exactly on both.
        let other = Curve::Ellipse { centre: P2(0.0, 0.0), radii: [1000.0, 400.0], angle: 0.0, span: None };
        let x = meet(&whole, &other, P2(1.0, 1.0)).unwrap();
        let k = (1.0f64 / (1.0 / 1.0e6 + 1.0 / 1.6e5)).sqrt();
        assert!(near(x, P2(k, k)), "{x:?}");
        // One drawn crossing is taken before a nearer one where the edge has to be run on.
        let short = Curve::Spline { control: vec![P2(1000.0, 500.0), P2(1200.0, 0.0), P2(1000.0, -500.0)], knots: None };
        let x = meet(&line, &short, P2(2500.0, 0.0)).unwrap();
        assert!((x.0 - 1100.0).abs() < 1e-6 && x.1.abs() < 1e-6, "{x:?}");
        assert!(meet(&Curve::line(P2(0.0, 600.0), P2(100.0, 600.0)), &other, P2(0.0, 0.0)).is_none(), "it passes over it");
    }

    #[test]
    fn a_polyline_is_trimmed_and_its_last_segment_runs_on() {
        let c = Curve::Poly { points: vec![P2(0.0, 0.0), P2(1000.0, 0.0), P2(1000.0, 500.0)], arcs: vec![], closed: false };
        let top = Curve::line(P2(0.0, 900.0), P2(100.0, 900.0));
        let x = meet(&c, &top, c.end()).unwrap();
        let longer = trim_to(&c, c.end(), x).unwrap();
        assert!(matches!(&longer, Curve::Poly { points, .. } if points.len() == 3) && near(longer.end(), P2(1000.0, 900.0)), "{longer:?}");
        let post = Curve::line(P2(400.0, -100.0), P2(400.0, -50.0));
        let x = meet(&c, &post, P2(1000.0, 100.0)).unwrap();
        let cut = trim_to(&c, P2(1000.0, 100.0), x).unwrap();
        assert!(near(cut.start(), P2(400.0, 0.0)) && near(cut.end(), c.end()), "{cut:?}");
    }

    #[test]
    fn fillet_rounds_two_lines_where_they_would_meet_and_walls_come_from_lines_arcs_and_circles() {
        let a = Curve::line(P2(-3000.0, 0.0), P2(-100.0, 0.0));
        let b = Curve::line(P2(0.0, 3000.0), P2(0.0, 200.0));
        let (la, arc, lb) = fillet_lines(&a, &b, 1000.0).unwrap_or_else(|| panic!("fillet"));
        assert!(la.start().dist(P2(-3000.0, 0.0)) < 1e-6 && la.end().dist(P2(-1000.0, 0.0)) < 1e-6, "cut back, running as it ran");
        assert!(lb.start().dist(P2(0.0, 3000.0)) < 1e-6 && lb.end().dist(P2(0.0, 1000.0)) < 1e-6);
        assert!(arc.start().dist(P2(-1000.0, 0.0)) < 1e-6 && arc.end().dist(P2(0.0, 1000.0)) < 1e-6);
        assert!(fillet_lines(&a, &Curve::line(P2(0.0, 10.0), P2(500.0, 10.0)), 100.0).is_none(), "parallel");
        let walls = wall_segments(&[Curve::Circle { centre: P2(0.0, 0.0), radius: 1000.0 }, a.clone()]);
        assert_eq!(
            walls,
            vec![
                (P2(1000.0, 0.0), P2(-1000.0, 0.0), 180.0),
                (P2(-1000.0, 0.0), P2(1000.0, 0.0), 180.0),
                (P2(-3000.0, 0.0), P2(-100.0, 0.0), 0.0)
            ]
        );
        assert!(wall_segments(&[Curve::Spline { control: vec![P2(0.0, 0.0), P2(1.0e3, 0.0)], knots: None }]).is_empty());
    }

    #[test]
    fn a_closed_shape_grows_by_the_offset_with_its_corners_joined_and_a_spline_takes_none() {
        use crate::sketch::{SketchLine, solve};
        let o = Options { offset: 200.0, ..Options::default() };
        // Drawn either way round, a rectangle grows outwards; its sides still meet.
        for (a, b) in [(P2(0.0, 0.0), P2(2000.0, 1000.0)), (P2(2000.0, 0.0), P2(0.0, 1000.0))] {
            let made = make(Shape::Rectangle, &[a, b], &o, None).unwrap_or_default();
            let lines: Vec<SketchLine> = made.into_iter().map(SketchLine::from).collect();
            let solved = solve(&lines).unwrap_or_else(|e| panic!("{e:?}"));
            assert!((solved.regions[0].area() - 2400.0 * 1400.0).abs() < 1e-3, "{}", solved.regions[0].area());
        }
        let hex = make(Shape::Inscribed, &[P2(0.0, 0.0), P2(1000.0, 0.0)], &Options { offset: -100.0, ..o }, None).unwrap_or_default();
        assert!(solve(&hex.into_iter().map(SketchLine::from).collect::<Vec<_>>()).is_ok(), "shrunk, it doesn't cross itself");
        let circle = make(Shape::Circle, &[P2(0.0, 0.0), P2(500.0, 0.0)], &o, None);
        assert_eq!(circle, Some(vec![Curve::Circle { centre: P2(0.0, 0.0), radius: 700.0 }]));
        let pts = [P2(0.0, 0.0), P2(1000.0, 800.0), P2(2000.0, 0.0)];
        let spline = make(Shape::FitSpline, &pts, &o, None).unwrap_or_default();
        assert_eq!(spline, vec![Curve::Fit { points: pts.to_vec(), tangents: [None, None] }], "through the points clicked");
    }

    #[test]
    fn numbers_typed_set_a_rectangles_sides_a_radius_or_an_angle_on_the_cursors_side() {
        let a = P2(1000.0, 1000.0);
        assert_eq!(numbers(Shape::Rectangle, 1), ["Width", "Height"]);
        assert_eq!(reading(Shape::Rectangle, &[a], P2(0.0, 1500.0)), [1000.0, 500.0]);
        // Down and to the left, as the cursor is: the width typed, the height the cursor's.
        assert_eq!(typed(Shape::Rectangle, &[a], P2(0.0, 1500.0), &[Some(2400.0), None]), Some(P2(-1400.0, 1500.0)));
        assert_eq!(typed(Shape::Circle, &[a], P2(1000.0, 3000.0), &[Some(500.0)]), Some(P2(1000.0, 1500.0)));
        // An arc of radius 1000 across a 1600 chord rises 400, toward the cursor; the longer way round when it's there.
        let (s, e) = (P2(0.0, 0.0), P2(1600.0, 0.0));
        let near = |p: Option<P2>, q: P2| p.is_some_and(|p| p.dist(q) < 1e-6);
        assert!(near(typed(Shape::Arc, &[s, e], P2(800.0, -100.0), &[Some(1000.0)]), P2(800.0, -400.0)));
        assert!(near(typed(Shape::Arc, &[s, e], P2(800.0, 2000.0), &[Some(1000.0)]), P2(800.0, 1600.0)));
        assert!(typed(Shape::Arc, &[s, e], P2(800.0, 100.0), &[Some(700.0)]).is_none(), "shorter than half the chord");
        let r = reading(Shape::Arc, &[s, e], P2(800.0, 400.0));
        assert!((r[0] - 1000.0).abs() < 1e-6, "{r:?}");
        // A centre-ends arc 90° round, the way the cursor is.
        assert!(near(typed(Shape::CentreArc, &[s, e], P2(-100.0, -1000.0), &[Some(90.0)]), P2(0.0, -1600.0)));
        assert!(typed(Shape::CentreArc, &[s, e], P2(0.0, 1000.0), &[Some(200.0)]).is_none());
        assert!(near(typed(Shape::Ellipse, &[s, e], P2(300.0, 50.0), &[Some(700.0)]), P2(0.0, 700.0)));
        assert!(numbers(Shape::Line, 1).is_empty() && typed(Shape::Line, &[s], e, &[Some(1.0)]).is_none());
    }

    #[test]
    fn a_spline_and_an_ellipse_offset_as_splines_lying_on_the_true_offset() {
        let spline =
            Curve::Fit { points: vec![P2(0.0, 0.0), P2(1000.0, 800.0), P2(2000.0, 0.0), P2(3000.0, 500.0)], tangents: [None, None] };
        let ellipse = Curve::Ellipse { centre: P2(0.0, 0.0), radii: [2000.0, 1000.0], angle: 30.0, span: Some([0.0, 180.0]) };
        for c in [spline, ellipse] {
            let o = offset(&c, -150.0).unwrap_or_else(|| panic!("{c:?}"));
            let (t0, t1) = c.domain();
            for i in 0..=100 {
                let t = t0 + (t1 - t0) * f64::from(i) / 100.0;
                let want = c.at(t) - c.tangent(t).perp() * 150.0;
                assert!(o.nearest(want).1 < 2.0 * curves::FIT_TOL, "{} off at {t}", o.nearest(want).1);
            }
        }
        // Further in than it bends, it would fold: none.
        let tight = Curve::Ellipse { centre: P2(0.0, 0.0), radii: [2000.0, 200.0], angle: 0.0, span: None };
        assert!(offset(&tight, 500.0).is_none());
    }
}
