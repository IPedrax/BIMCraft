//! The line a slanted column or a curved or sloped beam runs along, its section carried square to that line, and how its two
//! ends are cut. Geometry alone: `member_shape.rs` reads what an element says of itself into [`Path`] and [`Cut`].

use crate::geom::P2;
use serde::{Deserialize, Serialize};

pub type P3 = [f64; 3];

/// The furthest a cut may lean from square to the line, degrees: past it an end is a blade as long as the member.
pub const MAX_CUT: f64 = 75.0;
/// The furthest a column may lean from upright, degrees: past it, it is a beam.
pub const MAX_LEAN: f64 = 80.0;
/// The most an arc may turn, degrees: in plan, and standing upright.
pub const MAX_TURN: f64 = 350.0;
pub const MAX_ARCH: f64 = 180.0;
/// How much of an arc one straight piece of it takes, degrees.
const STEP: f64 = 5.0;

/// How an end is cut.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Cut {
    /// Square to the line where it ends.
    #[default]
    Square,
    /// Level: a slanted column's foot flat on its floor.
    Level,
    /// Upright: a sloped beam's end against a wall's face.
    Plumb,
    /// Leaning from square, degrees: `turn` about the section's depth (a mitre), `tilt` about its width (a bevel).
    Angle {
        #[serde(default)]
        turn: f64,
        #[serde(default)]
        tilt: f64,
    },
}

/// Which way an arc bows from the straight line between its ends.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Bow {
    /// How far it turns from its start to its end, degrees: over 0 to the left in plan, or, upright, arched over the line.
    pub turn: f64,
    /// In the upright plane through its ends, not in plan.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub upright: bool,
}

/// What keeps the section from turning about the line.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Hold {
    /// A column's: its width stays over this plan direction.
    Width(P2),
    /// A beam's: its depth stays upright.
    Upright,
}

/// A place on the line: where, which way it goes on, and the way the section's width and depth lie, each of length 1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Station {
    pub at: P3,
    pub along: P3,
    pub x: P3,
    pub y: P3,
}

/// A member's line, in straight pieces.
#[derive(Clone, Debug, PartialEq)]
pub struct Path {
    pub stations: Vec<Station>,
}

/// A piece of the section carried along the line: a ring at each station, closed by its first and its last.
#[derive(Clone, Debug, PartialEq)]
pub struct Loft {
    /// The section's own, counter-clockwise.
    pub flat: Vec<P2>,
    pub rings: Vec<Vec<P3>>,
}

/// How long an arc of `turn` degrees over a line `chord` mm long is.
pub fn arc_length(chord: f64, turn: f64) -> f64 {
    let half = turn.abs().to_radians() / 2.0;
    if half > 1e-9 { chord * half / half.sin() } else { chord }
}

fn add(a: P3, b: P3) -> P3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn sub(a: P3, b: P3) -> P3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn mul(a: P3, k: f64) -> P3 {
    [a[0] * k, a[1] * k, a[2] * k]
}

fn dot(a: P3, b: P3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: P3, b: P3) -> P3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn unit(a: P3) -> Option<P3> {
    let l = dot(a, a).sqrt();
    (l.is_finite() && l > 1e-9).then(|| mul(a, 1.0 / l))
}

impl Station {
    fn new(at: P3, along: P3, hold: Hold) -> Option<Station> {
        let along = unit(along)?;
        let square = |v: P3| unit(sub(v, mul(along, dot(v, along))));
        let (x, y) = match hold {
            Hold::Width(P2(x, y)) => {
                let x = square([x, y, 0.0])?;
                (x, cross(along, x))
            }
            Hold::Upright => {
                let y = square([0.0, 0.0, 1.0])?;
                (cross(y, along), y)
            }
        };
        Some(Station { at, along, x, y })
    }

    /// Where the section's point `q` is.
    pub fn place(&self, q: P2) -> P3 {
        add(self.at, add(mul(self.x, q.0), mul(self.y, q.1)))
    }

    /// The way the cut at this end faces, on along the line. None for one leaning too far, or no plane at all: a level cut
    /// of a level beam.
    pub fn cut(&self, cut: Cut) -> Option<P3> {
        let normal = match cut {
            Cut::Square => self.along,
            Cut::Level => [0.0, 0.0, if self.along[2] < 0.0 { -1.0 } else { 1.0 }],
            Cut::Plumb => unit([self.along[0], self.along[1], 0.0])?,
            Cut::Angle { turn, tilt } => {
                let [turn, tilt] = [turn, tilt].map(f64::to_radians);
                if !(turn.is_finite() && tilt.is_finite() && turn.cos() > 0.0 && tilt.cos() > 0.0) {
                    return None;
                }
                unit(add(self.along, add(mul(self.x, turn.tan()), mul(self.y, tilt.tan()))))?
            }
        };
        (dot(normal, self.along) >= MAX_CUT.to_radians().cos() - 1e-12).then_some(normal)
    }
}

impl Path {
    /// The line from `a` to `b`, bowed as `bow` says. None where the two are one point, an arc turns too far, or the section
    /// has nothing to hold it.
    pub fn new(a: P3, b: P3, bow: Option<Bow>, hold: Hold) -> Option<Path> {
        let chord = sub(b, a);
        let Some(Bow { turn, upright }) = bow.filter(|b| b.turn != 0.0) else {
            let stations = vec![Station::new(a, chord, hold)?, Station::new(b, chord, hold)?];
            return Some(Path { stations });
        };
        let arc = Arc::new(chord, turn, upright)?;
        let pieces = ((turn.abs() / STEP).ceil() as usize).max(2);
        let stations = (0..=pieces).map(|i| {
            let t = i as f64 / pieces as f64;
            Station::new(add(a, arc.at(t)), arc.along(t), hold)
        });
        Some(Path { stations: stations.collect::<Option<_>>()? })
    }

    /// How long it is, mm, along its straight pieces.
    pub fn length(&self) -> f64 {
        self.stations.windows(2).filter_map(|w| Some(sub(w.get(1)?.at, w.first()?.at))).map(|d| dot(d, d).sqrt()).sum()
    }

    /// The part of it from `from` to `to`, mm along it: a segment of a stacked member. Where it is cut from the rest it has the
    /// section's own place there.
    pub fn part(&self, from: f64, to: f64) -> Option<Path> {
        let mut out: Vec<Station> = Vec::new();
        let mut at = 0.0;
        for w in self.stations.windows(2) {
            let &[a, b] = w else { continue };
            let d = sub(b.at, a.at);
            let l = dot(d, d).sqrt();
            let (lo, hi) = (from.max(at), to.min(at + l));
            if hi - lo > 1e-6 && l > 0.0 {
                let between = |s: f64| -> Option<Station> {
                    let k = ((s - at) / l).clamp(0.0, 1.0);
                    let mix = |p: P3, q: P3| add(mul(p, 1.0 - k), mul(q, k));
                    let along = unit(mix(a.along, b.along))?;
                    let x = mix(a.x, b.x);
                    let x = unit(sub(x, mul(along, dot(x, along))))?;
                    Some(Station { at: mix(a.at, b.at), along, x, y: cross(along, x) })
                };
                if out.is_empty() {
                    out.push(between(lo)?);
                }
                out.push(between(hi)?);
            }
            at += l;
        }
        (out.len() >= 2).then_some(Path { stations: out })
    }

    /// `ring` of the section, its points across and along its depth, carried from one end to the other, the ends cut as `cuts`
    /// say. None where a cut can't be made, or the two leave nothing between them.
    pub fn loft(&self, ring: &[P2], cuts: [Cut; 2]) -> Option<Loft> {
        let (first, last) = (self.stations.first()?, self.stations.last()?);
        let (n0, n1) = (first.cut(cuts[0])?, last.cut(cuts[1])?);
        // On to a plane along the line there.
        let onto = |s: &Station, n: P3| -> Vec<P3> {
            let k = dot(s.along, n);
            ring.iter().map(|q| s.place(*q)).map(|p| add(p, mul(s.along, dot(sub(s.at, p), n) / k))).collect()
        };
        let inside = |r: &[P3]| r.iter().all(|p| dot(sub(*p, first.at), n0) > 1e-6 && dot(sub(*p, last.at), n1) < -1e-6);
        let mut rings = vec![onto(first, n0)];
        // One a slanting cut reaches past is no part of what is left.
        let middle = self.stations.get(1..self.stations.len() - 1)?;
        rings.extend(middle.iter().map(|s| ring.iter().map(|q| s.place(*q)).collect::<Vec<_>>()).filter(|r| inside(r)));
        rings.push(onto(last, n1));
        let runs = rings.first()?.iter().zip(rings.last()?).all(|(a, b)| {
            let chord = sub(last.at, first.at);
            dot(sub(*b, *a), chord) > 0.0
        });
        (ring.len() >= 3 && runs).then(|| Loft { flat: ring.to_vec(), rings })
    }

    /// Where the point `q` of the section is `s` mm along it, the way between its two cuts taken as evenly as between its ends:
    /// 0 is on the first cut and its whole length on the last, wherever on the section `q` is.
    pub fn within(&self, s: f64, q: P2, cuts: [Cut; 2]) -> Option<P3> {
        let (first, last, long) = (self.stations.first()?, self.stations.last()?, self.length());
        let reach = |at: &Station, cut: Cut| {
            let n = at.cut(cut)?;
            Some(-(dot(at.x, n) * q.0 + dot(at.y, n) * q.1) / dot(at.along, n))
        };
        let (from, to) = (reach(first, cuts[0])?, long + reach(last, cuts[1])?);
        let s = from + s * (to - from) / long;
        let mut at = 0.0;
        for w in self.stations.windows(2) {
            let &[a, b] = w else { continue };
            let d = sub(b.at, a.at);
            let l = dot(d, d).sqrt();
            if s <= at + l || b == *last {
                let k = (s - at) / l;
                let on = k.clamp(0.0, 1.0);
                let mix = |p: P3, q: P3| add(mul(p, 1.0 - on), mul(q, on));
                let line = add(a.at, mul(d, k));
                return Some(add(line, add(mul(mix(a.x, b.x), q.0), mul(mix(a.y, b.y), q.1))));
            }
            at += l;
        }
        None
    }

    /// It with its ends run on straight by `start` and `end` mm, or, under 0, cut back.
    pub fn extended(self, start: f64, end: f64) -> Option<Path> {
        if start == 0.0 && end == 0.0 {
            return Some(self);
        }
        let mut path = if start < 0.0 || end < 0.0 { self.part((-start).max(0.0), self.length() + end.min(0.0))? } else { self };
        let straight = path.stations.len() == 2;
        for (by, first) in [(start, true), (end, false)] {
            if by <= 0.0 {
                continue;
            }
            let i = if first { 0 } else { path.stations.len().checked_sub(1)? };
            let s = *path.stations.get(i)?;
            let on = Station { at: add(s.at, mul(s.along, if first { -by } else { by })), ..s };
            if straight {
                *path.stations.get_mut(i)? = on;
            } else {
                path.stations.insert(if first { 0 } else { i + 1 }, on);
            }
        }
        Some(path)
    }
}

/// The place `t` of the way (0 to 1) along the line from `a` to `b`, bowed as `bow` says.
pub fn arc_point(a: P3, b: P3, bow: Option<Bow>, t: f64) -> Option<P3> {
    let chord = sub(b, a);
    let Some(Bow { turn, upright }) = bow.filter(|b| b.turn != 0.0) else { return Some(add(a, mul(chord, t))) };
    let arc = Arc::new(chord, turn, upright)?;
    Some(add(a, arc.at(t)))
}

/// An arc over a line: `e` along it and `n` the way it bows, the line `long` in that plane, climbing `climb` more on its way.
struct Arc {
    e: P3,
    n: P3,
    long: f64,
    half: f64,
    radius: f64,
    climb: f64,
}

impl Arc {
    fn new(chord: P3, turn: f64, upright: bool) -> Option<Arc> {
        let most = if upright { MAX_ARCH } else { MAX_TURN };
        if !(turn.is_finite() && turn.abs() <= most) {
            return None;
        }
        // In plan it climbs evenly; upright it is in the plane of the line itself.
        let flat = if upright { chord } else { [chord[0], chord[1], 0.0] };
        let (long, e) = (dot(flat, flat).sqrt(), unit(flat)?);
        let left = unit([-chord[1], chord[0], 0.0])?;
        // Turning left it bows to the right, as an arc's sagitta has it; upright, over 0 bows up.
        let n = if upright { cross(e, left) } else { mul(left, -1.0) };
        let half = turn.to_radians() / 2.0;
        Some(Arc { e, n, long, half, radius: long / 2.0 / half.sin(), climb: if upright { 0.0 } else { chord[2] } })
    }

    /// Where it is at `t`, from its start.
    fn at(&self, t: f64) -> P3 {
        let w = self.half * (2.0 * t - 1.0);
        let (s, bow) = (self.long / 2.0 + self.radius * w.sin(), self.radius * (w.cos() - self.half.cos()));
        add(add(mul(self.e, s), mul(self.n, bow)), [0.0, 0.0, self.climb * t])
    }

    /// The way it goes on there, as fast as it goes.
    fn along(&self, t: f64) -> P3 {
        let w = self.half * (2.0 * t - 1.0);
        let speed = 2.0 * self.half * self.radius;
        add(add(mul(self.e, speed * w.cos()), mul(self.n, -speed * w.sin())), [0.0, 0.0, self.climb])
    }
}

impl Loft {
    /// Its faces as triangles, facing out of a ring going counter-clockwise: its two ends', then its sides'; and how many the
    /// ends' are.
    pub fn triangles(&self) -> (Vec<[P3; 3]>, usize) {
        let mut out = Vec::new();
        let (Some(first), Some(last)) = (self.rings.first(), self.rings.last()) else { return (out, 0) };
        // Triangulated, not fanned: a finish round a circle is a piece of a ring.
        for [i, j, k] in crate::geom::triangulate(&self.flat) {
            if let (Some(a), Some(b), Some(c)) = (first.get(i), first.get(j), first.get(k)) {
                out.push([*a, *c, *b]);
            }
            if let (Some(a), Some(b), Some(c)) = (last.get(i), last.get(j), last.get(k)) {
                out.push([*a, *b, *c]);
            }
        }
        let ends = out.len();
        for w in self.rings.windows(2) {
            let [a, b] = w else { continue };
            let n = a.len().min(b.len());
            for i in 0..n {
                let j = (i + 1) % n;
                out.push([a[i], a[j], b[j]]);
                out.push([a[i], b[j], b[i]]);
            }
        }
        (out, ends)
    }

    /// Its volume, mm³.
    pub fn volume(&self) -> f64 {
        let Some(o) = self.rings.first().and_then(|r| r.first()).copied() else { return 0.0 };
        self.triangles().0.iter().map(|[a, b, c]| dot(sub(*a, o), cross(sub(*b, o), sub(*c, o))) / 6.0).sum::<f64>().abs()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RECT: [P2; 4] = [P2(-150.0, -200.0), P2(150.0, -200.0), P2(150.0, 200.0), P2(-150.0, 200.0)];

    fn near(a: f64, b: f64, by: f64) {
        assert!((a - b).abs() <= by, "{a} is not {b}");
    }

    fn column(lean: P2) -> Path {
        Path::new([0.0; 3], [lean.0, lean.1, 3000.0], None, Hold::Width(P2(1.0, 0.0))).expect("a line")
    }

    #[test]
    fn an_upright_column_is_the_prism_it_always_was() {
        let l = column(P2(0.0, 0.0)).loft(&RECT, [Cut::Level, Cut::Square]).expect("a solid");
        assert_eq!(l.rings[0], [[-150.0, -200.0, 0.0], [150.0, -200.0, 0.0], [150.0, 200.0, 0.0], [-150.0, 200.0, 0.0]]);
        near(l.volume(), 300.0 * 400.0 * 3000.0, 1.0);
    }

    #[test]
    fn a_slanted_column_cut_level_has_flat_ends_and_its_section_times_its_line() {
        let path = column(P2(1000.0, 500.0));
        let l = path.loft(&RECT, [Cut::Level; 2]).expect("a solid");
        assert!(l.rings[0].iter().all(|p| p[2].abs() < 1e-9) && l.rings[1].iter().all(|p| (p[2] - 3000.0).abs() < 1e-9));
        near(l.volume(), 300.0 * 400.0 * path.length(), 10.0);
        // Cut square, its foot dips under one side and stands clear at the other, and it is as big.
        let square = path.loft(&RECT, [Cut::Square; 2]).expect("a solid");
        assert!(square.rings[0].iter().any(|p| p[2] < -1.0) && square.rings[0].iter().any(|p| p[2] > 1.0));
        near(square.volume(), l.volume(), 10.0);
    }

    #[test]
    fn a_sloped_beam_is_cut_square_or_plumb() {
        let path = Path::new([0.0; 3], [4000.0, 0.0, 1000.0], None, Hold::Upright).expect("a line");
        let plumb = path.loft(&RECT, [Cut::Plumb; 2]).expect("a solid");
        assert!(plumb.rings[1].iter().all(|p| (p[0] - 4000.0).abs() < 1e-9));
        let square = path.loft(&RECT, [Cut::Square; 2]).expect("a solid");
        assert!(square.rings[1].iter().any(|p| (p[0] - 4000.0).abs() > 10.0));
        // Its width is level and to the left.
        assert_eq!(path.stations[0].x, [0.0, 1.0, 0.0]);
        assert!(path.stations[0].cut(Cut::Level).is_none(), "a level cut along it is no end");
    }

    #[test]
    fn a_curved_beam_runs_through_its_ends_and_is_as_long_as_its_arc() {
        let path = Path::new([0.0; 3], [6000.0, 0.0, 0.0], Some(Bow { turn: 90.0, upright: false }), Hold::Upright).expect("an arc");
        let last = path.stations.last().expect("an end").at;
        near(last[0], 6000.0, 1e-6);
        near(last[1], 0.0, 1e-6);
        let radius = 3000.0 / 45_f64.to_radians().sin();
        near(path.length(), radius * 90_f64.to_radians(), 3.0);
        // Turning left, it leaves to the right of the line between its ends.
        let middle = path.stations[path.stations.len() / 2].at;
        near(middle[1], -(radius - radius * 45_f64.to_radians().cos()), 1e-6);
        let l = path.loft(&RECT, [Cut::Square; 2]).expect("a solid");
        near(l.volume() / (300.0 * 400.0 * path.length()), 1.0, 0.002);
        // Climbing too, its depth stays upright all along.
        let up = Path::new([0.0; 3], [6000.0, 0.0, 1500.0], Some(Bow { turn: -90.0, upright: false }), Hold::Upright).expect("an arc");
        assert!(up.stations.iter().all(|s| s.x[2].abs() < 1e-12));
        near(up.stations[up.stations.len() / 2].at[2], 750.0, 1e-6);
    }

    #[test]
    fn an_arched_beam_rises_over_its_line() {
        let path = Path::new([0.0; 3], [6000.0, 0.0, 0.0], Some(Bow { turn: 60.0, upright: true }), Hold::Upright).expect("an arch");
        let top = path.stations[path.stations.len() / 2].at;
        assert!(top[2] > 700.0 && top[1].abs() < 1e-9, "{top:?}");
        assert!(path.stations[0].along[2] > 0.0, "it starts climbing");
    }

    #[test]
    fn a_part_of_a_line_is_a_segment_and_the_parts_are_the_whole() {
        let path = Path::new([0.0; 3], [6000.0, 0.0, 0.0], Some(Bow { turn: 90.0, upright: false }), Hold::Upright).expect("an arc");
        let whole = path.length();
        let parts = [path.part(0.0, 2000.0), path.part(2000.0, whole)].map(|p| p.expect("a part"));
        near(parts[0].length() + parts[1].length(), whole, 1e-6);
        assert_eq!(parts[0].stations.last().map(|s| s.at), parts[1].stations.first().map(|s| s.at));
        assert!(path.part(whole + 1.0, whole + 5.0).is_none());
    }

    #[test]
    fn a_point_in_the_section_stays_between_the_cuts() {
        let path = column(P2(1500.0, 0.0));
        let cuts = [Cut::Level; 2];
        for q in RECT {
            near(path.within(0.0, q, cuts).expect("a foot")[2], 0.0, 1e-6);
            near(path.within(path.length(), q, cuts).expect("a head")[2], 3000.0, 1e-6);
        }
        let middle = path.within(path.length() / 2.0, P2(0.0, 0.0), cuts).expect("a middle");
        near(middle[0], 750.0, 1e-6);
    }

    #[test]
    fn a_line_runs_on_past_its_ends_or_is_cut_back() {
        let bow = Some(Bow { turn: 90.0, upright: false });
        let path = || Path::new([0.0; 3], [6000.0, 0.0, 0.0], bow, Hold::Upright).expect("an arc");
        let whole = path().length();
        near(path().extended(200.0, 300.0).expect("longer").length(), whole + 500.0, 1e-6);
        near(path().extended(-200.0, 300.0).expect("shifted").length(), whole + 100.0, 1e-6);
        assert!(path().extended(-whole, 0.0).is_none());
        let middle = arc_point([0.0; 3], [6000.0, 0.0, 0.0], bow, 0.5).expect("a point");
        near(middle[1], path().stations[9].at[1], 1e-6);
        near(arc_length(6000.0, 90.0), whole, 3.0);
    }

    #[test]
    fn a_cut_leans_as_told_and_no_further_than_it_may() {
        let path = Path::new([0.0; 3], [4000.0, 0.0, 0.0], None, Hold::Upright).expect("a line");
        let l = path.loft(&RECT, [Cut::Square, Cut::Angle { turn: 45.0, tilt: 0.0 }]).expect("a mitre");
        let x: Vec<f64> = l.rings[1].iter().map(|p| p[0]).collect();
        near(x.iter().copied().fold(f64::MIN, f64::max) - x.iter().copied().fold(f64::MAX, f64::min), 300.0, 1e-6);
        for cut in [Cut::Angle { turn: 80.0, tilt: 0.0 }, Cut::Angle { turn: 120.0, tilt: 0.0 }, Cut::Angle { turn: f64::NAN, tilt: 0.0 }] {
            assert!(path.loft(&RECT, [Cut::Square, cut]).is_none(), "{cut:?}");
        }
        // Two cuts that cross leave nothing.
        let short = Path::new([0.0; 3], [100.0, 0.0, 0.0], None, Hold::Upright).expect("a line");
        let lean = |turn| Cut::Angle { turn, tilt: 0.0 };
        assert!(short.loft(&RECT, [lean(60.0), lean(-60.0)]).is_none());
        assert!(Path::new([0.0; 3], [0.0; 3], None, Hold::Upright).is_none());
    }
}
