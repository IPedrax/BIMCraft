//! The level pieces of a fascia along a gable's edge, runs like an eave's that mitre round the corner with it:
//!
//! - **The foot** of a board up the gable of a roof with a two cut ([`foot`]). The roof is cut level underneath there, so the
//!   edge runs level from the corner and then turns up the slope ([`Foot::bend`]); so does the board, in one profile from the
//!   eave to the peak.
//! - **The level return** ([`returns`], `Fascia::gable`): no board up the gable, but the eave's own fascia turned round the
//!   corner and run level to the wall behind, or as far as asked. What a half dormer's cornice does.
//!
//! Nothing is stored of either: both are worked out from the roof, and a return from the wall, each time they are drawn.

use super::rake::{self, Kind, RakeCut, along, edge_run, level, peak_plane};
use super::{EaveOrigin, End, Fascia, FasciaAt, GableRun, MAX_FASCIA_OFFSET, Run, eave_origin, edge_runs, not_an_eave, section};
use crate::geom::P2;
use crate::ids::Id;
use crate::model::{Element, Model, RafterCut, Roof, TOL};
use crate::view3d::{P3, dot};
use crate::walls::sweeps::right;

/// How far past a gable's edge a level return looks for the wall behind it, mm: past the finish of a wall whose roof was drawn to
/// its studs, or a roof drawn a little short of it.
pub(crate) const PAST_EDGE: f64 = 600.0;

/// The level piece at the foot of a board up a gable, and where the board turns up from it.
#[derive(Clone, Copy)]
pub(super) struct Foot {
    run: Run,
    /// Where the origin's line bends, on the slope.
    pub bend: P3,
    /// The plane both pieces are cut in there.
    pub cut: P3,
}

/// What stands at the foot of a board up a gable.
#[derive(Clone, Copy)]
pub(super) enum AtFoot {
    /// The board alone.
    Board,
    /// A level piece, then the board.
    Level(Foot),
    /// The roof's edge has a level piece too short for the profile's joints: the board alone, and the reply says so.
    Short,
}

/// What is at the foot of fascia `f`'s board up a gable of roof `r`, whose line comes down to the roof's corner `p` from `q`; the
/// edge round the corner is `j`, and the board `starts` there or ends there, the way a fascia runs.
pub(super) fn foot(m: &Model, r: &Roof, f: &Fascia, j: usize, [p, q]: [P3; 2], starts: bool) -> AtFoot {
    let (d, reach) = (rake::direction(p, q), P2(p[0], p[1]).dist(P2(q[0], q[1])));
    let level_cut = f.rake_cut == RakeCut::Horizontal && d[2] >= rake::MIN_LEVEL_CUT.to_radians().sin();
    if r.rafter_cut == RafterCut::Plumb || f.at == FasciaAt::Top || level_cut || level(d) || not_an_eave(m, r, j).is_some() {
        return AtFoot::Board;
    }
    let (on, plan) = (eave_origin(m, r, j, f.at), P2(d[0], d[1]));
    let long = (on.z - p[2]) * plan.dot(plan).sqrt() / d[2];
    // On a square face the level piece starts at its foot, in from the corner.
    if on.z - p[2] <= TOL || long - on.inward < 1.0 || long >= reach {
        return AtFoot::Board;
    }
    let w = plan.unit();
    let (corner, bend) = (P2(p[0], p[1]), P2(p[0], p[1]) + w * long);
    let way = [w.0, w.1, 0.0];
    let cut = peak_plane(way, d);
    let round = End::Corner { past: past(m, r, f, j, P2(-w.0, -w.1)) };
    let on = EaveOrigin { z: on.z, inward: 0.0, tilt: 0.0 };
    let run = match starts {
        true => Run { a: corner, b: bend, on, ends: [round, End::Cut(cut)] },
        false => Run { a: bend, b: corner, on, ends: [End::Cut(cut), round] },
    };
    match too_short(m, r, f, &run, [starts.then_some(j), (!starts).then_some(j)]) {
        true => AtFoot::Short,
        false => AtFoot::Level(Foot { run, bend: [bend.0, bend.1, on.z], cut }),
    }
}

/// How far on past the roof's corner, `away` along the gable, a level piece's square end goes to cover the fascia on the eave `j`
/// there; back from it to the foot of the eave's square face with none.
fn past(m: &Model, r: &Roof, f: &Fascia, j: usize, away: P2) -> f64 {
    rake::eave_stand(m, r, j, f.at, away).map_or(0.0, |s| s.level)
}

/// Whether a level piece of fascia `f` is too short for its profile: a corner of the section would start after it ends, the joints
/// at its two ends crossing. The eaves `round` its corners, if any, count where the same fascia is on them.
fn too_short(m: &Model, r: &Roof, f: &Fascia, run: &Run, round: [Option<usize>; 2]) -> bool {
    let Ok((regions, _)) = section(m, f) else { return false };
    let along = edge_runs(m, r);
    let meets = |j: Option<usize>| {
        let j = j?;
        let on = eave_origin(m, r, j, f.at);
        let same = r.fascias.iter().any(|g| g.same(f) && g.edges.contains(&j)) && on.inward == 0.0 && on.tilt == 0.0;
        along.get(j).copied().flatten().filter(|_| same).map(|(a, b)| (b - a).unit())
    };
    let [start, end] = run.frames(meets(round[0]), meets(round[1]));
    let d = (run.b - run.a).unit();
    let at = |(at, x, y): (P3, P3, P3), q: P2| {
        let d = [d.0, d.1, 0.0];
        dot(at, d) + dot(x, d) * q.0 + dot(y, d) * q.1
    };
    regions.iter().flat_map(|g| &g.outer).any(|q| at(end, *q) - at(start, *q) <= TOL)
}

/// The level pieces fascia `f` has along roof `r`'s gables, and how many are left out as too short for its profile.
pub(super) fn runs(m: &Model, r: &Roof, f: &Fascia) -> (Vec<Run>, usize) {
    let up = match m.roof_uprights(r) {
        Ok(up) if r.slope != 0.0 && r.extrusion.is_none() && f.edges.iter().any(|k| up.get(*k) == Some(&true)) => up,
        _ => return (Vec::new(), 0),
    };
    let gables = f.edges.iter().copied().filter(|k| up.get(*k) == Some(&true));
    let (mut out, mut short) = (Vec::new(), 0);
    match f.gable {
        GableRun::Return => {
            for (run, round) in gables.flat_map(|k| returns(m, r, f, k)) {
                if too_short(m, r, f, &run, round) {
                    short += 1;
                } else {
                    out.push(run);
                }
            }
        }
        GableRun::Roof if r.rafter_cut != RafterCut::Plumb => {
            for foot in rake::feet(m, r, f) {
                match foot {
                    AtFoot::Level(foot) => out.push(foot.run),
                    AtFoot::Short => short += 1,
                    AtFoot::Board => {}
                }
            }
        }
        GableRun::Roof => {}
    }
    (out, short)
}

/// The level return of fascia `f` along upright edge `k` of roof `r`: a run from each end that is an eave's corner, or one from
/// corner to corner where the two would meet, and the eaves round its corners.
fn returns(m: &Model, r: &Roof, f: &Fascia, k: usize) -> Vec<(Run, [Option<usize>; 2])> {
    let (Some((a, b)), Some((before, after))) = (edge_run(r, k), rake::beside(r, k)) else { return Vec::new() };
    let (len, d) = (a.dist(b), (b - a).unit());
    if len <= TOL {
        return Vec::new();
    }
    let eave_runs = edge_runs(m, r);
    // An eave whose own fascia reaches the corner, and the origin it has there.
    let eave = |j: usize, corner: P2| -> Option<(usize, EaveOrigin)> {
        let (p, q) = eave_runs.get(j).copied().flatten().filter(|_| not_an_eave(m, r, j).is_none())?;
        (p.dist(corner) <= 2.0 * TOL || q.dist(corner) <= 2.0 * TOL)
            .then(|| (j, EaveOrigin { inward: 0.0, tilt: 0.0, ..eave_origin(m, r, j, f.at) }))
    };
    let reach = section(m, f).map(|(_, s)| (s.bottom, s.top)).unwrap_or((0.0, 0.0));
    // How far from the corner it ends, and the plane it is cut in.
    let stop = |corner: P2, way: P2, z: f64| -> (f64, P3) {
        let square = [way.0, way.1, 0.0];
        match f.return_length {
            Some(l) => (l.min(longest(len)), square),
            None => wall_ahead(m, corner, way, len + PAST_EDGE, (z + reach.0, z + reach.1)).unwrap_or((len, square)),
        }
    };
    let round = |j: usize, away: P2| End::Corner { past: past(m, r, f, j, away) };
    let (from, to) = (eave(before, a), eave(after, b));
    let start = from.map(|(j, on)| (j, on, stop(a, d, on.z)));
    let end = to.map(|(j, on)| (j, on, stop(b, d * -1.0, on.z)));
    let first = |(j, on, (l, cut)): (usize, EaveOrigin, (f64, P3))| {
        (Run { a, b: a + d * l, on, ends: [round(j, d * -1.0), End::Cut(cut)] }, [Some(j), None])
    };
    let last = |(j, on, (l, cut)): (usize, EaveOrigin, (f64, P3))| {
        (Run { a: b + d * -l, b, on, ends: [End::Cut(cut), round(j, d)] }, [None, Some(j)])
    };
    match (start, end) {
        (None, None) => Vec::new(),
        (Some(s), None) => vec![first(s)],
        (None, Some(e)) => vec![last(e)],
        (Some(s), Some(e)) if s.2.0 + e.2.0 < len - TOL => vec![first(s), last(e)],
        (Some((i, on, _)), Some((j, other, _))) if (on.z - other.z).abs() <= TOL => {
            vec![(Run { a, b, on, ends: [round(i, d * -1.0), round(j, d)] }, [Some(i), Some(j)])]
        }
        // Two heights that would run past each other: each stops at the middle.
        (Some((i, on, _)), Some((j, other, _))) => {
            let half = (len / 2.0, [d.0, d.1, 0.0]);
            vec![first((i, on, half)), last((j, other, half))]
        }
    }
}

/// The line of the level return fascia `f` would have along gable `k` of roof `id`, stretch by stretch: what the tool lights.
pub fn return_lines(m: &Model, id: Id, f: &Fascia, k: usize) -> Vec<[P3; 2]> {
    let Some(Element::Roof(r)) = m.elements.get(id) else { return Vec::new() };
    let at = |p: P2, z: f64| [p.0, p.1, z];
    returns(m, r, f, k).into_iter().map(|(run, _)| [at(run.a, run.on.z), at(run.b, run.on.z)]).collect()
}

/// How long a level return may be along a gable's edge `len` long, mm.
fn longest(len: f64) -> f64 {
    len + MAX_FASCIA_OFFSET
}

/// The length a return of fascia `f` is held to where its Return Length asks for more: the shortest, of the edges it is on.
pub(crate) fn held(m: &Model, id: Id, n: usize) -> Option<f64> {
    let Some(Element::Roof(r)) = m.elements.get(id) else { return None };
    let f = r.fascias.get(n).filter(|f| f.gable == GableRun::Return)?;
    let asked = f.return_length?;
    let edges = f.edges.iter().filter(|k| can_return(m, r, **k)).filter_map(|k| edge_run(r, *k));
    edges.map(|(a, b)| longest(a.dist(b))).filter(|l| *l < asked).min_by(f64::total_cmp)
}

/// Whether some edge fascia `f` of roof `r` is on is a gable's, where [`GableRun`] says which way it goes.
pub fn on_gable(m: &Model, r: &Roof, f: &Fascia) -> bool {
    f.edges.iter().any(|k| super::edge_kind(m, r, *k).is_ok_and(|kind| kind != Kind::Eave))
}

/// Whether a level return along edge `k` of roof `r` has an eave's corner to start from.
pub(crate) fn can_return(m: &Model, r: &Roof, k: usize) -> bool {
    let ends = rake::beside(r, k).map(|(i, j)| [i, j]).unwrap_or_default();
    matches!(super::edge_kind(m, r, k), Ok(Kind::Rake | Kind::High)) && ends.iter().any(|j| not_an_eave(m, r, *j).is_none())
}

/// The first wall face a line from `p` the way `way` goes in through within `within` mm, of the walls that stand between the
/// heights `lo` and `hi` there: how far it is, and the normal of its plane. The finished face as it is drawn, of whichever side.
fn wall_ahead(m: &Model, p: P2, way: P2, within: f64, (lo, hi): (f64, f64)) -> Option<(f64, P3)> {
    let q = p + way * within;
    let along = [p.0.min(q.0), p.1.min(q.1), p.0.max(q.0), p.1.max(q.1)];
    let thickest = m.types.wall.values().map(|t| t.thickness).filter(|t| t.is_finite()).fold(0.0, f64::max);
    let mut best: Option<(f64, P2)> = None;
    for id in m.lookup().walls_near(along, thickest + TOL) {
        let Some(w) = m.wall(id) else { continue };
        let (base, top) = crate::walls::heights(m, w);
        if top <= lo + TOL || base >= hi - TOL {
            continue;
        }
        let ring = crate::walls::outline_at(m, id, lo.max(base).midpoint(hi.min(top)));
        let turned = crate::geom::area(&ring) < 0.0;
        for (s, e) in crate::geom::ring_edges(&ring) {
            let side = (e - s).unit();
            let out = if turned { right(side) * -1.0 } else { right(side) };
            let into = way.dot(out);
            if s.dist(e) <= TOL || into > -0.05 {
                continue;
            }
            let t = (s - p).dot(out) / into;
            let hit = p + way * t;
            let on = (hit - s).dot(side);
            if t > TOL && t <= within && on >= -TOL && on <= s.dist(e) + TOL && best.is_none_or(|(b, _)| t < b) {
                best = Some((t, out));
            }
        }
    }
    best.map(|(t, n)| (t, [n.0, n.1, 0.0]))
}

/// Whether some fascia of `e`, a roof, runs level to whatever wall is behind it: its shape is then a wall's to change.
pub(crate) fn seeks_a_wall(e: &Element) -> bool {
    matches!(e, Element::Roof(r) if r.fascias.iter().any(|f| f.gable == GableRun::Return && f.return_length.is_none()))
}

impl Run {
    /// Its two ends as frames of its profile: where the origin is, and the profile's x and y sheared into the plane of the end's
    /// cut. `before` and `after`: the ways the same fascia's runs go that meet its ends.
    pub(super) fn frames(&self, before: Option<P2>, after: Option<P2>) -> [(P3, P3, P3); 2] {
        let d = (self.b - self.a).unit();
        let (way, up, flat) = ([d.0, d.1, 0.0], [0.0, 0.0, 1.0], |v: P2| [v.0, v.1, 0.0]);
        let across = crate::walls::sweeps::across;
        let frame = |end: End, p: P2, on: f64, met: Option<P2>, x: P2| {
            let at = |p: P2| [p.0, p.1, self.on.z];
            match end {
                End::Corner { past } => (at(if met.is_some() { p } else { p + d * (on * past) }), flat(x), up),
                End::Cut(n) => {
                    let n = if dot(way, n).abs() < 0.05 { way } else { n };
                    let into = |v: P3| along(v, way, -dot(v, n) / dot(way, n));
                    (at(p), into(flat(right(d))), into(up))
                }
            }
        };
        [
            frame(self.ends[0], self.a, -1.0, before, across(before.unwrap_or(d), d)),
            frame(self.ends[1], self.b, 1.0, after, across(d, after.unwrap_or(d))),
        ]
    }
}
