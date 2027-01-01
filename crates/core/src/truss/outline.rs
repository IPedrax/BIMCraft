//! What a truss fits in, seen from its side: the line its top chord keeps under, which is its roof's underside along it, and
//! the height it bears at.

use super::{Truss, TrussType};
use crate::geom::{self, P2};
use crate::model::TOL;
use crate::units::Units;
use crate::walls::Plane;

/// A roof's underside along a truss, or a gable's own top: `top` from one tail to the other, `P2(s, z)`, a corner wherever it
/// bends; 0 and `span` its bearings' outside faces.
#[derive(Clone, Debug, PartialEq)]
pub struct Outline {
    pub span: f64,
    /// The height the truss bears at.
    pub bearing: f64,
    pub top: Vec<P2>,
    /// How deep its top chord is, square to it.
    depth: f64,
    /// The top chord's underside, corner for corner under `top`: where two stretches meet, their mitre's foot.
    under: Vec<P2>,
}

/// The height at `s` of a line of corners in order; its first or last stretch goes on past its end.
pub(super) fn on(line: &[P2], s: f64) -> f64 {
    let k = line.iter().skip(1).position(|q| q.0 >= s).unwrap_or(line.len().saturating_sub(2));
    match line.get(k..k + 2) {
        Some([a, b]) if b.0 - a.0 > 1e-9 => a.1 + (b.1 - a.1) * (s - a.0) / (b.0 - a.0),
        Some([a, _]) => a.1,
        _ => line.first().map_or(0.0, |q| q.1),
    }
}

impl Outline {
    fn new(span: f64, bearing: f64, top: Vec<P2>, depth: f64) -> Outline {
        // On a grid far finer than any cut, so that a roof worked out again gives the outline it gave, whatever its sums' rounding.
        let grid = |x: f64| (x * 1e6).round() / 1e6;
        let top = top.into_iter().map(|q| P2(grid(q.0), grid(q.1))).collect();
        let mut o = Outline { span: grid(span), bearing, top, depth, under: Vec::new() };
        o.under = o.mitred();
        o
    }

    /// Whether a truss under `other` would be cut as one under this: no corner of theirs a hundredth of a millimetre apart, as the two
    /// ends of a hip roof are for a sum's rounding.
    pub(super) fn like(&self, other: &Outline) -> bool {
        let near = |a: f64, b: f64| (a - b).abs() < 0.01;
        self.top.len() == other.top.len()
            && near(self.span, other.span)
            && self.bearing == other.bearing
            && self.depth == other.depth
            && self.top.iter().zip(&other.top).all(|(a, b)| near(a.0, b.0) && near(a.1, b.1))
    }

    /// The top chord's underside: each stretch's its plumb depth down, two of them meeting where they cross. Where a stretch is
    /// too short for that, every joint is plumb, at the deeper of its two sides.
    fn mitred(&self) -> Vec<P2> {
        let drops: Vec<f64> = self.top.windows(2).map(|w| self.depth_on(w[0].0, w[1].0)).collect();
        let plumb = |i: usize, q: &P2| {
            let d = i.checked_sub(1).and_then(|k| drops.get(k)).into_iter().chain(drops.get(i)).fold(0.0, |a: f64, b| a.max(*b));
            P2(q.0, q.1 - d)
        };
        let last = self.top.len().saturating_sub(1);
        let mitred: Vec<P2> = self
            .top
            .iter()
            .enumerate()
            .map(|(i, q)| {
                if i == 0 || i == last {
                    return plumb(i, q);
                }
                let (Some(a), Some(b)) = (self.top.get(i - 1), self.top.get(i + 1)) else { return plumb(i, q) };
                let (Some(da), Some(db)) = (drops.get(i - 1), drops.get(i)) else { return plumb(i, q) };
                let down = |p: P2, d: f64| P2(p.0, p.1 - d);
                geom::line_intersection(down(*a, *da), down(*q, *da), down(*q, *db), down(*b, *db)).unwrap_or(plumb(i, q))
            })
            .collect();
        if mitred.windows(2).all(|w| w[1].0 - w[0].0 > 1.0) {
            mitred
        } else {
            self.top.iter().enumerate().map(|(i, q)| plumb(i, q)).collect()
        }
    }

    /// How deep the top chord is, plumb, on the stretch from `a` to `b`.
    pub fn depth_on(&self, a: f64, b: f64) -> f64 {
        let k = (self.top_at(b) - self.top_at(a)) / (b - a).max(1e-9);
        self.depth * (1.0 + k * k).sqrt()
    }

    /// How deep the top chord is, plumb, at `s`.
    pub fn drop_at(&self, s: f64) -> f64 {
        self.top_at(s) - self.under_at(s)
    }

    /// The height of the top chord's top at `s`.
    pub fn top_at(&self, s: f64) -> f64 {
        on(&self.top, s)
    }

    /// The height of the top chord's underside at `s`.
    pub fn under_at(&self, s: f64) -> f64 {
        on(&self.under, s)
    }

    /// The top chord's underside, corner for corner under `top`.
    pub fn under(&self) -> &[P2] {
        &self.under
    }

    /// Where its tails end, along its line.
    pub fn reach(&self) -> [f64; 2] {
        [self.top.first().map_or(0.0, |q| q.0), self.top.last().map_or(self.span, |q| q.0)]
    }

    /// How far its top chords run past its bearings.
    pub fn overhangs(&self) -> [f64; 2] {
        let [a, b] = self.reach();
        [(-a).max(0.0), (b - self.span).max(0.0)]
    }

    /// How high its top stands over its bearing at the outside face of each: its heels.
    pub fn heels(&self) -> [f64; 2] {
        [self.top_at(0.0) - self.bearing, self.top_at(self.span) - self.bearing]
    }

    /// How high its peak stands over its bearing.
    pub fn height(&self) -> f64 {
        self.top.iter().map(|q| q.1).fold(f64::MIN, f64::max) - self.bearing
    }

    /// The slope of each stretch of its top, degrees: up along its line, more than 0.
    pub fn slopes(&self) -> Vec<f64> {
        self.top.windows(2).map(|w| (w[1].1 - w[0].1).atan2(w[1].0 - w[0].0).to_degrees()).collect()
    }

    /// What of it doesn't fit: a roof so low over the outside face of a bearing that the top chord runs into what it bears on.
    /// It is drawn all the same, the bottom chord cut to it, and the note says how much higher the roof has to be there.
    pub fn notes(&self, units: Units) -> Vec<String> {
        let ends = ["start", "end"].into_iter().zip(self.heels()).zip([0.0, self.span].map(|s| self.drop_at(s)));
        ends.filter(|((_, heel), deep)| *heel < deep - 1.0)
            .map(|((end, heel), deep)| {
                let low = (-heel).round();
                let what = if heel >= 1.0 {
                    let heel = units.length_with_unit(heel.round());
                    format!("its heel at its {end} is {heel}, less than its top chord is deep, so the chord runs into what it bears on")
                } else if low < 1.0 {
                    format!("no heel at its {end}, where the roof's underside is level with its bearing")
                } else {
                    let low = units.length_with_unit(low);
                    format!("no heel at its {end}, where the roof's underside is {low} under its bearing")
                };
                let short = units.length_with_unit((deep - heel).ceil());
                format!("{what}: raise that eave's plate offset by {short}, or lower the truss by it")
            })
            .collect()
    }
}

/// What a roof gives a truss: its slopes from below, each its pieces in plan and its plane.
pub(crate) type Under = Vec<crate::model::Slope>;

/// Truss `t`'s outline over a bearing at height `bearing`: under roof `under`, its top `clearance` mm below it, plumb (what
/// purlins or a seat between the two take; 0 for wood), or a gable of its own with no roof. Why it has none, if it hasn't.
pub(crate) fn of(
    t: &Truss,
    ty: &TrussType,
    bearing: f64,
    under: Option<&Result<Under, String>>,
    clearance: f64,
) -> Result<Outline, String> {
    let span = t.span();
    let depth = ty.top_chord.depth;
    let top = match under {
        Some(Ok(faces)) => {
            let mut top = folded(under_roof(faces, t)?, depth);
            top.iter_mut().for_each(|q| q.1 -= clearance);
            top
        }
        Some(Err(why)) => return Err(format!("its roof's slopes can't be worked out: {why}")),
        None => gable(t, span, bearing, depth)?,
    };
    let o = Outline::new(span, bearing, top, depth);
    if o.top.iter().any(|q| q.0 > TOL && q.0 < span - TOL && o.under_at(q.0) < bearing + ty.bottom_chord.depth) {
        return Err("its roof comes down between its bearings to where it bears: raise the roof or lower the truss".into());
    }
    Ok(o)
}

/// A gable `t.height` high at the middle, its top chord's underside on the bearing at each outside face.
fn gable(t: &Truss, span: f64, bearing: f64, depth: f64) -> Result<Vec<P2>, String> {
    let (l, h) = (span / 2.0, t.height);
    if h <= depth + TOL || l <= depth + TOL {
        return Err("it isn't high enough for its chords: raise its `height`".into());
    }
    // The slope k whose chord, depth·√(1 + k²) deep plumb, stands on the bearing at the face and is h high at the middle.
    let k = (h * l - depth * (l * l + h * h - depth * depth).sqrt()) / (l * l - depth * depth);
    let heel = h - k * l;
    let [a, b] = [t.overhang_start, t.overhang_end].map(|x| x.unwrap_or(0.0));
    Ok(vec![P2(-a, bearing + heel - k * a), P2(l, bearing + h), P2(span + b, bearing + heel - k * b)])
}

/// `top` with each stretch between two bends that is shorter than its chord is `deep` made one bend with them: a line a hair
/// off a hip roof's peak crosses three of its slopes, and a chord isn't cut to so short a piece. It never comes over `top`.
fn folded(mut top: Vec<P2>, deep: f64) -> Vec<P2> {
    let slope = |a: P2, b: P2| (b.1 - a.1) / (b.0 - a.0).max(1e-9);
    let fold = |w: &[P2]| -> Option<P2> {
        let &[a, b, c, d] = w else { return None };
        let long = c.0 - b.0;
        let (before, own, after) = (slope(a, b), slope(b, c), slope(c, d));
        let middle = (b.0 + c.0) / 2.0;
        if long >= deep {
            None
        } else if long < 1.0 {
            Some(P2(middle, b.1.min(c.1)))
        } else if before >= own && own >= after {
            Some(P2(middle, (b.1 + c.1) / 2.0))
        } else if before <= own && own <= after {
            geom::line_intersection(a, b, c, d)
        } else {
            None
        }
    };
    while let Some((i, q)) = top.windows(4).enumerate().find_map(|(i, w)| fold(w).map(|q| (i, q))) {
        top.splice(i + 1..i + 3, [q]);
    }
    // A bend of no more than a cut's own rounding is none.
    let straight = |w: &[P2]| matches!(w, [a, b, c] if (on(&[*a, *c], b.0) - b.1).abs() < 0.05);
    while let Some(i) = top.windows(3).position(straight) {
        top.remove(i + 1);
    }
    top
}

/// The underside of the slopes of a roof along `t`, from the edge of the roof (or as far out as `t` asks) past its start to the same past
/// its end.
pub(super) fn under_roof(faces: &Under, t: &Truss) -> Result<Vec<P2>, String> {
    let span = t.span();
    let far = faces.iter().flat_map(|(loops, _)| loops.iter().flatten()).map(|q| q.dist(t.start)).fold(span, f64::max) + 1000.0;
    let (p, q) = (t.at(-far, 0.0), t.at(far, 0.0));
    let along = |x: f64| -far + 2.0 * far * x;
    // Every place the line crosses an edge of a slope, or goes through a corner of one, where edges only end: between two the
    // roof is one plane, or none.
    let u = t.along();
    let corners = faces.iter().flat_map(|(loops, _)| loops.iter().flatten()).filter_map(|v| {
        let d = *v - t.start;
        (d.cross(u).abs() <= 0.01).then(|| d.dot(u))
    });
    let mut cuts: Vec<f64> = faces
        .iter()
        .flat_map(|(loops, _)| loops.iter().flat_map(|l| geom::ring_edges(l)))
        .filter_map(|(a, b)| geom::crossing(p, q, a, b).map(along))
        .chain(corners)
        .chain([0.0, span])
        .collect();
    cuts.sort_by(f64::total_cmp);
    cuts.dedup_by(|a, b| (*a - *b).abs() < 0.02);
    // The lowest underside there, where two slopes lie over one place. Along an edge, of the slopes beside it.
    let covers = |loops: &[Vec<P2>], at: P2| {
        loops.first().is_some_and(|o| geom::contains(o, at)) && !loops.iter().skip(1).any(|h| geom::contains(h, at))
    };
    let lowest = |at: P2| {
        let there = faces.iter().filter(|(loops, _)| covers(loops, at)).map(|(_, pl)| *pl);
        there.min_by(|a, b| a.at(at).total_cmp(&b.at(at)))
    };
    let over = |s: f64| -> Option<Plane> { [0.0, 0.01, -0.01].into_iter().find_map(|across| lowest(t.at(s, across))) };
    let mut pieces: Vec<[P2; 2]> = Vec::new();
    let mut run: Vec<[P2; 2]> = Vec::new();
    for w in cuts.windows(2) {
        let &[a, b] = w else { continue };
        let piece = over((a + b) / 2.0).map(|pl| [P2(a, pl.at(t.at(a, 0.0))), P2(b, pl.at(t.at(b, 0.0)))]);
        let joins = |run: &[[P2; 2]], x: &[P2; 2]| run.last().is_none_or(|l| (l[1].1 - x[0].1).abs() < 1.0);
        match piece {
            Some(x) if joins(&run, &x) => run.push(x),
            other => {
                if holds(&run, span) {
                    pieces = std::mem::take(&mut run);
                }
                run = other.into_iter().collect();
            }
        }
    }
    if holds(&run, span) {
        pieces = run;
    }
    if pieces.is_empty() {
        return Err("its roof doesn't cover it from bearing to bearing in one piece: move its ends under the roof, or detach it".into());
    }
    // One corner wherever it bends.
    let mut top: Vec<P2> = Vec::new();
    for [a, b] in pieces {
        match top.as_slice() {
            [.., x, y] if ((y.1 - x.1) / (y.0 - x.0).max(1e-9) - (b.1 - a.1) / (b.0 - a.0).max(1e-9)).abs() < 1e-6 => {
                if let Some(l) = top.last_mut() {
                    *l = b;
                }
            }
            [] => top.extend([a, b]),
            _ => top.push(b),
        }
    }
    // Its tails, cut short where it asks for less than the roof has.
    if t.overhang_start.is_some() || t.overhang_end.is_some() {
        let whole = top.clone();
        let (lo, hi) = (whole.first().map_or(0.0, |q| q.0), whole.last().map_or(span, |q| q.0));
        let (lo, hi) = (t.overhang_start.map_or(lo, |a| lo.max(-a)), t.overhang_end.map_or(hi, |b| hi.min(span + b)));
        top.retain(|q| q.0 > lo + 1.0 && q.0 < hi - 1.0);
        top.insert(0, P2(lo, on(&whole, lo)));
        top.push(P2(hi, on(&whole, hi)));
    }
    Ok(top)
}

/// Whether `run` goes from one bearing to the other.
fn holds(run: &[[P2; 2]], span: f64) -> bool {
    run.first().is_some_and(|a| a[0].0 <= TOL) && run.last().is_some_and(|b| b[1].0 >= span - TOL)
}
