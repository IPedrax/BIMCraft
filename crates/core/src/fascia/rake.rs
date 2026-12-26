//! Fascias up a roof's gable edges: rake boards. A fascia runs up an upright edge of its roof's footprint as it runs along an
//! eave, its profile held square to the slope, its origin on the roof's underside or its top over the edge. The edge's line is
//! read from the roof's faces as they are built, so it has the pitches they have, and none where a roof it joins hides it.
//!
//! At a peak the two boards meet on the plane that halves their angle, plumb where the pitches are equal ([`peak_plane`]). The
//! lower end is cut as the fascia's [`RakeCut`] says ([`lower_end`]): vertical and perpendicular, the board runs on past the
//! roof's corner to the face of the eave's fascia there and covers its end ([`eave_stand`]); horizontal, it stops on a level
//! plane at the height of the roof's corner. A rake never mitres with an eave; on a two cut its level foot does, and the rake goes
//! on from that ([`super::level`]).

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use super::level::{self, AtFoot};
use super::{Fascia, FasciaAt, GableRun, not_an_eave, section};
use crate::geom::{P2, Region};
use crate::ids::Id;
use crate::model::{Element, Model, Roof, Slope, TOL};
use crate::view3d::{P3, cross, dot, unit};
use crate::walls::Plane;
use crate::walls::sweeps::Built;

/// How a rake board's lower end is cut: plumb, level, or square to the slope.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RakeCut {
    #[default]
    Vertical,
    Horizontal,
    Perpendicular,
}

impl RakeCut {
    /// Every cut, with the name a command gives it.
    pub const ALL: [(RakeCut, &str); 3] =
        [(RakeCut::Vertical, "vertical"), (RakeCut::Horizontal, "horizontal"), (RakeCut::Perpendicular, "perpendicular")];
}

/// The least pitch, in degrees, a level cut ends a board at: under it the cut would run on for many times the board's depth, and
/// the end is cut plumb.
pub const MIN_LEVEL_CUT: f64 = 3.0;

/// What a roof's edge is to a fascia: a level eave, a rake (a gable's sloping edge), or upright but level (a shed's high side).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Eave,
    Rake,
    High,
}

/// What edge `k` of roof `r` is to a fascia, or why it can carry none.
pub fn edge_kind(m: &Model, r: &Roof, k: usize) -> Result<Kind, String> {
    let Some(why) = not_an_eave(m, r, k) else { return Ok(Kind::Eave) };
    let upright = r.extrusion.is_none() && r.slope != 0.0 && m.roof_uprights(r).is_ok_and(|up| up.get(k) == Some(&true));
    if !upright {
        return Err(why);
    }
    let lines = Faces::of(m, r).ok_or(why)?.lines(r, k, FasciaAt::Bottom);
    match lines.iter().flat_map(|l| l.windows(2)).map(|w| level(direction(w[0], w[1]))).reduce(|a, b| a && b) {
        None => Err(format!("edge {k} is hidden by the roof this one joins: none of it is left for a fascia")),
        Some(true) => Ok(Kind::High),
        Some(false) => Ok(Kind::Rake),
    }
}

/// The edges of roof `r` that are of a kind `wanted` takes, as `gables` numbers them.
pub fn edges(m: &Model, r: &Roof, wanted: &dyn Fn(Kind) -> bool) -> Vec<usize> {
    (0..r.edges().count()).filter(|k| edge_kind(m, r, *k).is_ok_and(wanted)).collect()
}

/// Whether fascia `f` of roof `r` runs up a rake of it: what its end cut is for.
pub fn climbs(m: &Model, r: &Roof, f: &Fascia) -> bool {
    f.gable == GableRun::Roof && f.edges.iter().any(|k| edge_kind(m, r, *k) == Ok(Kind::Rake))
}

/// Whether fascia `n` of roof `id` asks for a horizontal cut on a gable too flat for one ([`MIN_LEVEL_CUT`]).
fn too_flat(m: &Model, id: Id, n: usize) -> bool {
    let Some(Element::Roof(r)) = m.elements.get(id) else { return false };
    let Some(f) = r.fascias.get(n).filter(|f| f.rake_cut == RakeCut::Horizontal) else { return false };
    runs(m, r, f).iter().any(|run| !level(run.d) && run.d[2].abs() < MIN_LEVEL_CUT.to_radians().sin())
}

/// What a fascia's command says of its boards up the gables: a note for each thing they couldn't be, and the roofs they land on.
pub(crate) fn told(m: &Model, id: Id, n: usize) -> (Vec<String>, Vec<Id>) {
    let Some(Element::Roof(r)) = m.elements.get(id) else { return Default::default() };
    let Some(f) = r.fascias.get(n) else { return Default::default() };
    let boards = boards(m, r, f);
    let mut notes = Vec::new();
    if too_flat(m, id, n) {
        notes.push(format!("a gable under {MIN_LEVEL_CUT}° is too flat for a horizontal cut: its boards end in a vertical one"));
    }
    if boards.over > 0 {
        let what = "the horizontal cut is at or over the top of the gable's slope";
        notes.push(format!("{what}: {} of its boards left out; lower `rake_cut_offset`", boards.over));
    }
    let short = section(m, f).map_or(0, |(regions, _)| boards.runs.iter().filter(|run| run.crossed(&regions)).count());
    if short > 0 {
        notes.push(format!("{short} of its boards too short for the cuts at both ends: cut square"));
    }
    (notes, boards.on)
}

/// The way from `a` to `b`, of length 1.
pub(super) fn direction(a: P3, b: P3) -> P3 {
    unit([b[0] - a[0], b[1] - a[1], b[2] - a[2]])
}

pub(super) fn level(d: P3) -> bool {
    d[2].abs() < 1e-4
}

/// `p` moved `t` along `d`.
pub(super) fn along(p: P3, d: P3, t: f64) -> P3 {
    [p[0] + d[0] * t, p[1] + d[1] * t, p[2] + d[2] * t]
}

/// A pitched roof's faces, worked out once for all of its upright edges.
pub(super) struct Faces {
    under: Vec<Slope>,
    /// How far each face's top stands over its underside, plumb.
    rises: Vec<f64>,
    /// The roof's top where its slopes are mitred there on lines of their own (`Model::roof_tops`).
    tops: Option<Vec<(Vec<P2>, Plane)>>,
}

impl Faces {
    /// Those of a pitched roof by footprint; none of another, or where its faces can't be worked out.
    pub(super) fn of(m: &Model, r: &Roof) -> Option<Faces> {
        if r.extrusion.is_some() || r.slope == 0.0 {
            return None;
        }
        let under: Vec<Slope> = m.roof_faces_by_edge(r).ok()?.into_iter().map(|(_, f)| f).collect();
        let rises = under.iter().map(|(_, plane)| m.roof_rise(r, plane)).collect();
        Some(Faces { under, rises, tops: m.roof_tops(r) })
    }

    /// The line of upright edge `k` as the roof is built, at its underside or its top: a point at each end and at each change
    /// of pitch, the way a fascia runs along the edge. More than one where a roof this one joins hides a part between.
    pub(super) fn lines(&self, r: &Roof, k: usize, at: FasciaAt) -> Vec<Vec<P3>> {
        let Some((a, b)) = edge_run(r, k) else { return Vec::new() };
        let (len, u) = (a.dist(b), (b - a).unit());
        if len <= TOL {
            return Vec::new();
        }
        // The stretch of the edge a side of a ring lies on, if it lies on it.
        let stretch = |p: P2, q: P2| {
            let on = |p: P2| (p - a).cross(u).abs() <= 0.5;
            let (s, t) = ((p - a).dot(u).clamp(0.0, len), (q - a).dot(u).clamp(0.0, len));
            (on(p) && on(q) && (t - s).abs() > TOL).then_some((s.min(t), s.max(t)))
        };
        let sides = |ring: &[P2]| crate::geom::ring_edges(ring).filter_map(|(p, q)| stretch(p, q)).collect::<Vec<_>>();
        let raised = |plane: &Plane, up: f64| Plane { z: plane.z + up, ..*plane };
        let under = |up: &dyn Fn(usize) -> f64| -> Vec<(f64, f64, Plane)> {
            let faces = self.under.iter().enumerate();
            faces
                .flat_map(|(i, (rings, plane))| {
                    let plane = raised(plane, up(i));
                    rings.iter().flat_map(|ring| sides(ring)).map(move |(s, t)| (s, t, plane)).collect::<Vec<_>>()
                })
                .collect()
        };
        let mut parts = match (at, &self.tops) {
            (FasciaAt::Bottom, _) => under(&|_| 0.0),
            (FasciaAt::Top, None) => under(&|i| self.rises.get(i).copied().unwrap_or(0.0)),
            // The tops know nothing of a roof this one joins: held to where its underside is.
            (FasciaAt::Top, Some(tops)) => {
                let built = under(&|_| 0.0);
                tops.iter()
                    .flat_map(|(ring, plane)| sides(ring).into_iter().map(move |(s, t)| (s, t, *plane)))
                    .flat_map(|(s, t, plane)| {
                        built.iter().map(move |(p, q, _)| (s.max(*p), t.min(*q), plane)).filter(|(s, t, _)| t - s > TOL).collect::<Vec<_>>()
                    })
                    .collect()
            }
        };
        parts.sort_by(|p, q| p.0.total_cmp(&q.0));
        let mut out: Vec<Vec<P3>> = Vec::new();
        let mut reached = f64::NEG_INFINITY;
        for (s, t, plane) in parts {
            let s = s.max(reached);
            if t - s <= TOL {
                continue;
            }
            let point = |s: f64| {
                let p = a + u * s;
                [p.0, p.1, plane.at(p)]
            };
            let (p, q) = (point(s), point(t));
            let goes_on = s - reached <= TOL && out.last().and_then(|l| l.last()).is_some_and(|e| (e[2] - p[2]).abs() <= TOL);
            reached = t;
            match out.last_mut().filter(|_| goes_on) {
                Some(line) => {
                    // The same slope going on (a face cut in pieces): one stretch, no joint.
                    let straight = match line[..] {
                        [.., o, e] => dot(direction(o, e), direction(p, q)) > 1.0 - 1e-9,
                        _ => false,
                    };
                    if straight {
                        line.pop();
                    }
                    line.push(q);
                }
                None => out.push(vec![p, q]),
            }
        }
        out
    }
}

/// One straight run of a fascia up a rake, or along a shed's high side: where its origin starts and ends, the way it runs, and
/// the normals of the planes its ends are cut in.
pub(super) struct RakeRun {
    a: P3,
    b: P3,
    d: P3,
    cut_a: P3,
    cut_b: P3,
}

/// The plane two boards meet in at a peak, or any break of a rake's line, the first running `d1` and the next `d2`: the one
/// that halves their angle, so their sections meet in it whole. Plumb where the pitches are equal.
pub(super) fn peak_plane(d1: P3, d2: P3) -> P3 {
    unit([d1[0] + d2[0], d1[1] + d2[1], d1[2] + d2[2]])
}

/// Where a board of fascia `f` running `d` ends and the plane it is cut in there, its line coming down to the roof's corner `p`
/// the way `away`, `stand` being what is on the eave there. `land` is the height a
/// horizontal cut is made at, its offset over it.
fn lower_end(f: &Fascia, p: P3, d: P3, away: P3, land: f64, stand: Option<Stand>) -> (P3, P3) {
    let flat = P2(away[0], away[1]);
    let plumb = stand.map_or(0.0, |s| s.level) / flat.dot(flat).sqrt().max(1e-6);
    match f.rake_cut {
        RakeCut::Horizontal if cuts_level(d) => (along(p, d, (land - p[2] + f.rake_cut_offset) / d[2]), LEVEL),
        RakeCut::Perpendicular => (along(p, away, stand.and_then(|s| s.square).unwrap_or(plumb)), d),
        _ => (along(p, away, plumb), unit([d[0], d[1], 0.0])),
    }
}

/// The normal of a horizontal cut's plane.
const LEVEL: P3 = [0.0, 0.0, 1.0];

/// Whether a board running `d` is steep enough for a horizontal cut.
fn cuts_level(d: P3) -> bool {
    d[2].abs() >= MIN_LEVEL_CUT.to_radians().sin()
}

/// Whether `e` is a roof with a board whose horizontal cut may land on another roof (`landing`).
pub(crate) fn lands(e: &Element) -> bool {
    matches!(e, Element::Roof(r) if r.fascias.iter().any(|f| f.rake_cut == RakeCut::Horizontal))
}

/// The roof a horizontal cut of a board of roof `r` lands on, at its corner `p`, the way up the gable in plan being `w`: another
/// roof that lies under the board's foot, its top there at the corner's height or up to `depth` over it, as the low roof across a
/// pediment does. Not one lower: the board would run on past the corner to reach it. Its id, and that top's height at the corner.
fn landing(m: &Model, r: &Roof, p: P3, w: P2, depth: f64) -> Option<(Id, f64)> {
    /// How far a corner drawn on the low roof's own edge may miss it, mm.
    const NEAR: f64 = 1.0;
    let (at, foot) = (P2(p[0], p[1]), P2(p[0], p[1]) + w * (5.0 * NEAR));
    let mut best: Option<(Id, f64)> = None;
    for id in m.rare("roof") {
        let Some(Element::Roof(o)) = m.elements.get(id) else { continue };
        let b = crate::geom::ring_box(&o.boundary, NEAR);
        if std::ptr::eq(o, r) || at.0 < b[0] || at.0 > b[2] || at.1 < b[1] || at.1 > b[3] {
            continue;
        }
        for (ring, _, top) in m.roof_prisms(o) {
            let over = |q: P2| {
                crate::geom::contains(&ring, q)
                    || crate::geom::ring_edges(&ring).any(|(a, b)| crate::geom::dist_to_segment(q, a, b) <= NEAR)
            };
            let z = top.at(at);
            if over(at) && over(foot) && z >= p[2] - TOL && z <= p[2] + depth && best.is_none_or(|(_, b)| z > b) {
                best = Some((id, z));
            }
        }
    }
    best
}

/// How far on from a roof's corner a board along the gable goes to the face of what is on the eave round it.
#[derive(Clone, Copy)]
pub(super) struct Stand {
    /// In plan along the gable, to a plumb end: to the farthest any fascia on the eave stands out, or back to the foot of the eave's
    /// square face where it has none.
    pub level: f64,
    /// Along the slope, to an end square to it, on a Two Cut - Square eave: to the outer face of the fascia turned on it, or to the
    /// square face itself.
    square: Option<f64>,
}

/// How far on past roof `r`'s corner a board hanging at `at` goes `away` along the gable to cover what is on edge `j` round it.
/// None where the edge isn't level, or the two are nearly in line.
pub(super) fn eave_stand(m: &Model, r: &Roof, j: usize, at: FasciaAt, away: P2) -> Option<Stand> {
    let out = edge_run(r, j).map(|(a, b)| crate::walls::sweeps::right((b - a).unit()))?;
    let c = out.dot(away);
    let kind = edge_kind(m, r, j).ok().filter(|k| *k != Kind::Rake && c > 0.05)?;
    let own = match kind {
        Kind::Eave => super::eave_origin(m, r, j, at),
        _ => super::EaveOrigin { z: 0.0, inward: 0.0, tilt: 0.0 },
    };
    let on = r.fascias.iter().filter(|g| g.edges.contains(&j));
    let sections: Vec<_> = on
        .filter_map(|g| {
            let (regions, whole) = section(m, g).ok()?;
            let on = if kind == Kind::Eave { super::eave_origin(m, r, j, g.at) } else { own };
            Some((super::reach(&super::on_eave(&regions, on)).hi, whole.hi, on))
        })
        .collect();
    let level = sections.iter().map(|s| s.0).fold(-own.inward, f64::max);
    // From where the board's line comes to the roof's plumb line at the corner, down the slope to each face square to it.
    let (sin, cos) = own.tilt.to_radians().sin_cos();
    let corner = if at == FasciaAt::Bottom { m.eave_height(r, j) } else { own.z };
    let square = (own.tilt != 0.0).then(|| {
        let face = |on: super::EaveOrigin, hi: f64| hi - on.inward * cos - (on.z - corner) * sin;
        sections.iter().map(|(_, hi, on)| face(*on, *hi)).fold(face(own, 0.0), f64::max)
    });
    Some(Stand { level: level / c, square: square.map(|s| s / c) })
}

/// The edges of roof `r` either side of edge `k`, the one it starts at first, the way a fascia runs along it.
pub(super) fn beside(r: &Roof, k: usize) -> Option<(usize, usize)> {
    let mut first = 0;
    for ring in std::iter::once(&r.boundary).chain(&r.courtyards) {
        let n = ring.len();
        if k < first + n {
            let i = k - first;
            let (before, after) = (first + (i + n - 1) % n, first + (i + 1) % n);
            let turned = edge_run(r, k)?.0.dist(*ring.get(i)?) > TOL;
            return Some(if turned { (after, before) } else { (before, after) });
        }
        first += n;
    }
    None
}

/// What is at the foot of each of fascia `f`'s boards up a gable of roof `r` that comes down to a corner of it.
pub(super) fn feet(m: &Model, r: &Roof, f: &Fascia) -> Vec<AtFoot> {
    let Some(faces) = Faces::of(m, r) else { return Vec::new() };
    let mut out = Vec::new();
    for &k in f.edges.iter().filter(|k| not_an_eave(m, r, **k).is_some()) {
        let (Some((a, b)), Some((before, after))) = (edge_run(r, k), beside(r, k)) else { continue };
        for line in faces.lines(r, k, f.at) {
            let mut at = |p: Option<&P3>, next: Option<&P3>, corner: P2, j: usize, starts: bool| {
                let (Some(&p), Some(&next)) = (p, next) else { return };
                if corner.dist(P2(p[0], p[1])) <= 2.0 * TOL && next[2] > p[2] {
                    out.push(level::foot(m, r, f, j, [p, next], starts));
                }
            };
            at(line.first(), line.get(1), a, before, true);
            at(line.last(), line.len().checked_sub(2).and_then(|i| line.get(i)), b, after, false);
        }
    }
    out
}

/// Fascia `f`'s boards up a roof's gables, and what its command says of them.
#[derive(Default)]
pub(super) struct Boards {
    pub runs: Vec<RakeRun>,
    /// How many stretches a horizontal cut at or over their top leaves nothing of.
    pub over: usize,
    /// The roofs its horizontal cuts land on.
    pub on: Vec<Id>,
}

/// Fascia `f`'s runs up the upright edges of roof `r` it names: a board for each pitch of each edge.
pub(super) fn runs(m: &Model, r: &Roof, f: &Fascia) -> Vec<RakeRun> {
    boards(m, r, f).runs
}

/// [`runs`], with what was left out and what they land on.
pub(super) fn boards(m: &Model, r: &Roof, f: &Fascia) -> Boards {
    let up = match m.roof_uprights(r) {
        Ok(up) if f.gable == GableRun::Roof && r.slope != 0.0 && f.edges.iter().any(|k| up.get(*k) == Some(&true)) => up,
        _ => return Boards::default(),
    };
    let Some(faces) = Faces::of(m, r) else { return Boards::default() };
    let (mut out, mut over, mut on_roofs) = (Vec::new(), 0, BTreeSet::new());
    let level_cut = f.rake_cut == RakeCut::Horizontal;
    let depth = if level_cut { section(m, f).map_or(0.0, |(_, s)| s.top - s.bottom) } else { 0.0 };
    for &k in f.edges.iter().filter(|k| up.get(**k) == Some(&true)) {
        let (Some((a, b)), Some((before, after))) = (edge_run(r, k), beside(r, k)) else { continue };
        // The end at `p` of a run going `d`, `away` out of it: where it is, and the plane it is cut in.
        let mut end = |p: P3, d: P3, away: P3, from: P3| -> (P3, P3) {
            let near = |c: P2| c.dist(P2(p[0], p[1])) <= 2.0 * TOL;
            let corner = if near(a) && dot(away, d) < 0.0 {
                Some(before)
            } else if near(b) && dot(away, d) > 0.0 {
                Some(after)
            } else {
                None
            };
            // The same fascia going on up the next edge, in line with this one: one board to the next.
            if let Some(j) = corner.filter(|j| up.get(*j) == Some(&true))
                && r.fascias.iter().any(|g| g.same(f) && g.edges.contains(&j))
            {
                for line in faces.lines(r, j, f.at) {
                    let ends = [(line.first(), line.get(1)), (line.last(), line.len().checked_sub(2).and_then(|i| line.get(i)))];
                    for (e, next) in ends {
                        let (Some(&e), Some(&next)) = (e, next) else { continue };
                        let on = direction(e, next);
                        let in_line = P2(on[0], on[1]).unit().dot(P2(away[0], away[1]).unit()) > 0.9999;
                        if in_line && dist(e, p) <= 2.0 * TOL {
                            return (p, peak_plane(away, on));
                        }
                    }
                }
            }
            if level(d) {
                return (p, d);
            }
            let Some(j) = corner else { return (p, unit([d[0], d[1], 0.0])) };
            let stand = eave_stand(m, r, j, f.at, P2(away[0], away[1]).unit());
            if away[2] >= 0.0 {
                let flat = P2(away[0], away[1]);
                let on = stand.map_or(0.0, |s| s.level) / flat.dot(flat).sqrt().max(1e-6);
                return (along(p, away, on), unit([d[0], d[1], 0.0]));
            }
            let up = [-away[0], -away[1], -away[2]];
            if let AtFoot::Level(foot) = level::foot(m, r, f, j, [p, from], dot(away, d) < 0.0) {
                return (foot.bend, foot.cut);
            }
            // A two cut's own corner stands over the slope's line there.
            let over = match f.at {
                FasciaAt::Bottom if not_an_eave(m, r, j).is_none() => (super::eave_origin(m, r, j, f.at).z - p[2]).max(0.0),
                _ => 0.0,
            };
            let low =
                if level_cut && cuts_level(d) { landing(m, r, [p[0], p[1], p[2] + over], P2(up[0], up[1]).unit(), depth) } else { None };
            on_roofs.extend(low.map(|(id, _)| id));
            lower_end(f, p, d, away, low.map_or(p[2] + over, |(_, z)| z), stand)
        };
        for line in faces.lines(r, k, f.at) {
            let ways: Vec<P3> = line.windows(2).map(|w| direction(w[0], w[1])).collect();
            let first = out.len();
            for (i, (w, &d)) in line.windows(2).zip(&ways).enumerate() {
                let (a, cut_a) = match i.checked_sub(1).and_then(|i| ways.get(i)) {
                    Some(&before) => (w[0], peak_plane(before, d)),
                    None => end(w[0], d, [-d[0], -d[1], -d[2]], w[1]),
                };
                let (b, cut_b) = match ways.get(i + 1) {
                    Some(&after) => (w[1], peak_plane(d, after)),
                    None => end(w[1], d, d, w[0]),
                };
                out.push(RakeRun { a, b, d, cut_a, cut_b });
            }
            if level_cut {
                over += held_under(&mut out, first);
            }
        }
    }
    Boards { runs: out, over, on: on_roofs.into_iter().collect() }
}

/// The stretches of a gable's line from `first` on, held to its horizontal cuts' planes: one the plane is at or over the top of
/// is taken out, and the next up the same side starts at the plane instead. How many were taken out.
fn held_under(runs: &mut Vec<RakeRun>, first: usize) -> usize {
    let had = runs.len();
    // Nothing left of a run: its cut, from one end, is at or past its other end.
    let gone = |run: &RakeRun| dot([run.b[0] - run.a[0], run.b[1] - run.a[1], run.b[2] - run.a[2]], run.d) <= TOL;
    while let Some(low) = runs.get(first).filter(|run| run.cut_a == LEVEL && gone(run)) {
        let z = low.a[2];
        runs.remove(first);
        match runs.get_mut(first).filter(|next| next.d[2] > 0.0 && cuts_level(next.d)) {
            Some(next) => (next.a, next.cut_a) = (along(next.a, next.d, (z - next.a[2]) / next.d[2]), LEVEL),
            None => break,
        }
    }
    while runs.len() > first && runs.last().is_some_and(|run| run.cut_b == LEVEL && gone(run)) {
        let Some(low) = runs.pop() else { break };
        let left = runs.len() > first;
        match runs.last_mut().filter(|_| left).filter(|next| next.d[2] < 0.0 && cuts_level(next.d)) {
            Some(next) => (next.b, next.cut_b) = (along(next.b, next.d, (low.b[2] - next.b[2]) / next.d[2]), LEVEL),
            None => break,
        }
    }
    had - runs.len()
}

/// Edge `k` of roof `r`'s footprint the way a fascia runs along it: the roof on its left, so the profile's +x (out from the
/// roof) is to its right.
pub(super) fn edge_run(r: &Roof, k: usize) -> Option<(P2, P2)> {
    let mut first = 0;
    for (ring, outer) in std::iter::once((&r.boundary, true)).chain(r.courtyards.iter().map(|c| (c, false))) {
        let n = ring.len();
        if k < first + n {
            let i = k - first;
            let (a, b) = (*ring.get(i)?, *ring.get((i + 1) % n)?);
            // The roof is inside its boundary and outside its courtyards: on the left of a boundary turning
            // counter-clockwise and of a courtyard turning clockwise.
            let turned = (crate::geom::area(ring) < 0.0) == outer;
            return Some(if turned { (b, a) } else { (a, b) });
        }
        first += n;
    }
    None
}

fn dist(a: P3, b: P3) -> f64 {
    (0..3).map(|k| (a[k] - b[k]).powi(2)).sum::<f64>().sqrt()
}

impl RakeRun {
    /// Along its origin, cut to cut.
    pub(super) fn length(&self) -> f64 {
        dist(self.a, self.b)
    }

    /// Its two ends as frames of its profile: where its origin is, and the profile's axes there, sheared into the cut's plane.
    fn frames(&self) -> [(P3, P3, P3); 2] {
        let d = self.d;
        let right = crate::walls::sweeps::right(P2(d[0], d[1]).unit());
        let x = [right.0, right.1, 0.0];
        let y = cross(x, d);
        // The profile's axis `v` sheared along the run into the plane of normal `n`.
        let into = |v: P3, n: P3| along(v, d, -dot(v, n) / dot(d, n));
        let frame = |at: P3, n: P3| {
            let n = if dot(d, n).abs() < 0.05 { d } else { n };
            (at, into(x, n), into(y, n))
        };
        [frame(self.a, self.cut_a), frame(self.b, self.cut_b)]
    }

    /// Whether its two cuts cross within a profile of `regions`, leaving no board between them there: it is cut square instead,
    /// as an eave's run is.
    pub(super) fn crossed(&self, regions: &[Region]) -> bool {
        let reach = |(at, x, y): (P3, P3, P3), q: P2| dot(at, self.d) + dot(x, self.d) * q.0 + dot(y, self.d) * q.1;
        let [start, end] = self.frames();
        regions.iter().flat_map(|g| &g.outer).any(|q| reach(end, *q) - reach(start, *q) <= TOL)
    }

    /// The piece it is, of a profile of `regions` whose x goes from `lo` to `hi`.
    pub(super) fn built(&self, regions: &[Region], (lo, hi): (f64, f64), material: &str) -> Result<Built, String> {
        let d = self.d;
        let right = crate::walls::sweeps::right(P2(d[0], d[1]).unit());
        let [mut start, mut end] = self.frames();
        if self.crossed(regions) {
            let square = RakeRun { cut_a: d, cut_b: d, ..*self };
            [start, end] = square.frames();
        }
        let tris = crate::family::forms::sweep_cut(regions, &[start, end])?;
        let u = P2(d[0], d[1]).unit();
        let span = |of: &dyn Fn(P3) -> f64| {
            tris.iter().flatten().fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), p| (lo.min(of(*p)), hi.max(of(*p))))
        };
        let (bottom, top) = span(&|p| p[2]);
        let (s, t) = span(&|p| P2(p[0], p[1]).dot(u));
        let o = P2(self.a[0], self.a[1]);
        let at = |s: f64, x: f64| o + u * (s - o.dot(u)) + right * x;
        let mut footprint = vec![at(s, lo), at(t, lo), at(t, hi), at(s, hi)];
        if crate::geom::area(&footprint) < 0.0 {
            footprint.reverse();
        }
        Ok(Built { tris, material: material.into(), footprint, arc: None, bottom, top })
    }
}

/// The fascias a command left running up an edge that was an eave before it and is a rake now, each `{roof, fascia, edges}`:
/// what its reply says, so that a gable made under a fascia isn't a surprise.
pub(crate) fn turned(m: &Model, before: &Model) -> Vec<serde_json::Value> {
    let mut out = Vec::new();
    for id in m.rare("roof") {
        let (Some(Element::Roof(now)), Some(Element::Roof(old))) = (m.elements.get(id), before.elements.get(id)) else {
            continue;
        };
        if now.fascias.is_empty()
            || (now.gables == old.gables && now.gable == old.gable && now.slope == old.slope && now.boundary == old.boundary)
        {
            continue;
        }
        // An edge's number is its own only while there are as many: else the edge along it says which it was.
        let same = now.edges().count() == old.edges().count();
        let was_eave = |k: usize, e: usize| {
            (if same { k == e } else { super::remap_edges(old, now, &[e], true).contains(&k) })
                && edge_kind(before, old, e) == Ok(Kind::Eave)
        };
        for (n, f) in now.fascias.iter().enumerate() {
            let had = old.fascias.iter().find(|o| o.guid == f.guid);
            let is_new = |k: &usize| {
                had.is_some_and(|o| o.edges.iter().any(|e| was_eave(*k, *e)))
                    && matches!(edge_kind(m, now, *k), Ok(Kind::Rake | Kind::High))
            };
            let edges: Vec<usize> = f.edges.iter().copied().filter(|k| is_new(k)).collect();
            if !edges.is_empty() {
                out.push(serde_json::json!({"roof": id, "fascia": n, "edges": edges}));
            }
        }
    }
    out
}
