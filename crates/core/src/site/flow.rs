//! Where rain runs on the ground: the tops of toposolids, their sub-divisions, toposurfaces and the floors marked
//! exterior, as one surface of flat pieces, and the water followed down it piece by piece
//! ([the site](../../../../docs/areas/site.md#stormwater)). All of it is worked out, never stored: which way each piece
//! falls, the edges water gathers along (valleys) and parts at (ridges), where it ends (a drain, a low point with no way
//! out, the edge of the ground), and what ground drains to each end.
//!
//! The pieces need not share corners: a sub-division's edge cuts its host's triangles where it likes, and a path or a
//! terrace may stand a step above the ground beside it. So an edge knows, stretch by stretch, the piece across it, and a
//! step up turns water along its foot as a kerb does.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::{Arc, Mutex};

use crate::family::Category;
use crate::geom::{self, P2};
use crate::model::{Element, Id, Model};
use crate::site::topo::{self, Piece};
use crate::site::toposurface::Index;
use crate::walls::Plane;

/// A fall under this, mm for each mm, is none: the piece is level.
pub const FLAT: f64 = 1.0e-6;
/// Neighbours whose heights differ by more than this at their shared edge stand a step apart, mm.
const STEP: f64 = 1.0;
/// Points nearer than this are one, mm.
const HAIR: f64 = 0.02;
/// A direction's part across an edge under this is along it.
const ALONG: f64 = 1.0e-9;
/// How far above or below the surface a drain may stand and still take its water, mm: a grate set in a sump, or on a
/// finish the surface doesn't model.
const DRAIN_REACH: f64 = 500.0;
/// The most pieces a surface is followed over.
pub const MAX_PIECES: usize = 600_000;
/// The most paths traced from a seed grid, and the most edges and arrows told or drawn.
pub const MAX_PATHS: usize = 5_000;
pub const MAX_LINES: usize = 50_000;
pub const MAX_ARROWS: usize = 40_000;
/// The most moves one path makes.
const MAX_MOVES: usize = 6_000;

/// What of the flow a view draws: an arrow down the slope at each point of a grid `spacing` mm apart (none: 10 mm on the
/// view's paper, 2 m at 1:200), the valleys, and the sinks with the area of the water that stands at each.
#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Shown {
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub arrows: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub valleys: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub sinks: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spacing: Option<f64>,
}

/// The least and the most a grid of seeds may be apart, mm.
pub const SPACING: (f64, f64) = (100.0, 1_000_000.0);
/// How far apart a view's arrows are on its paper, mm, where it says nothing.
pub const PAPER_SPACING: f64 = 10.0;

impl Shown {
    pub fn check(&self) -> Result<(), String> {
        match self.spacing {
            Some(s) if !(s.is_finite() && (SPACING.0..=SPACING.1).contains(&s)) => {
                Err(format!("`flow`: `spacing` is {} to {} mm, not {s}", SPACING.0, SPACING.1))
            }
            _ => Ok(()),
        }
    }

    /// Whether it draws anything.
    pub fn any(&self) -> bool {
        self.arrows || self.valleys || self.sinks
    }

    /// The spacing in force in a view at 1:`scale`.
    pub fn spacing_at(&self, scale: f64) -> f64 {
        self.spacing.unwrap_or(PAPER_SPACING * scale.max(1.0)).clamp(SPACING.0, SPACING.1)
    }
}

/// A stretch of a piece's edge, from `from` to `to` mm along it, and the piece and edge across it there; none at the
/// rim of the ground.
#[derive(Clone, Copy, Debug)]
pub struct Stretch {
    pub from: f64,
    pub to: f64,
    pub other: Option<(u32, u16)>,
}

/// A drain that takes water: where it is, and how near a path must pass.
#[derive(Clone, Debug, PartialEq)]
pub struct Drain {
    pub id: Id,
    pub at: P2,
    pub z: f64,
    pub radius: f64,
}

/// The surface water runs on: its pieces, counter-clockwise and convex, the element each is the top of, its area in
/// plan (mm²), and what lies across each edge.
#[derive(Debug, Default)]
pub struct Net {
    pub pieces: Vec<Piece>,
    pub of: Vec<Id>,
    pub area: Vec<f64>,
    index: Index,
    sides: Vec<Vec<Vec<Stretch>>>,
    /// The catchments last worked out, with the drains they were worked out for.
    kept: Mutex<Option<(Vec<Drain>, Arc<Catch>)>>,
}

/// Where a path ends.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum End {
    /// At a drain: its place among the drains.
    Drain(usize),
    /// At a low point with no way down.
    Sink,
    /// On a level piece.
    Flat(u32),
    /// Over the rim of the ground, across an edge of a piece.
    Edge(u32, u16),
    /// At a corner of the rim.
    Rim,
    /// Nowhere: it made more moves than a path may.
    Lost,
}

/// What following water from a point comes to: the next piece it runs onto, or its end with where that is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Hop {
    Into(u32),
    End(End, [f64; 3]),
}

enum Next {
    Face(u32),
    Slide(u32, u16),
    End(End),
}

enum Mode {
    Face,
    Edge(u16),
    Slide(u16),
    Vertex,
}

/// What an outfall is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum OutfallKind {
    Drain(Id),
    Sink,
    Edge,
}

/// The water standing at a sink before it spills: its area in plan (mm²), its depth at the sink and the height it spills at.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pond {
    pub area: f64,
    pub depth: f64,
    pub spill: f64,
}

/// Where water leaves the surface or stays on it, and the pieces that drain there.
#[derive(Clone, Debug, PartialEq)]
pub struct Outfall {
    pub kind: OutfallKind,
    pub at: P2,
    pub z: f64,
    /// Its catchment's area in plan, mm².
    pub area: f64,
    pub pieces: Vec<u32>,
    pub pond: Option<Pond>,
}

/// The catchments: each outfall, and for each piece the outfall it drains to.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Catch {
    pub outfalls: Vec<Outfall>,
    pub to: Vec<Option<u32>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
enum Key {
    Drain(usize),
    Sink(i64, i64),
    Flat(u32),
    Edge(usize),
    Corner(i64, i64),
    Lost,
}

/// A path water takes: the points it passes, and where it ends.
pub type Path = (Vec<[f64; 3]>, End);

/// A stretch of the rim: its piece, its edge and its place among the edge's stretches.
type RimKey = (u32, u16, usize);
/// A stretch of the rim that water runs over: which, its two ends and their heights.
type Taking = (RimKey, P2, P2, f64, f64);

/// The rim's runs of stretches water crosses: each stretch's run, each end point's, and each run's lowest point.
struct Rims {
    of: HashMap<RimKey, usize>,
    corners: HashMap<(i64, i64), usize>,
    lowest: Vec<[f64; 3]>,
}

/// An edge of the surface in space, and a piece it is an edge of.
pub type Edge = ([[f64; 3]; 2], u32);

/// Which way `plane` falls, a unit vector in plan, and how steeply; none when it is level.
pub fn fall(plane: &Plane) -> Option<(P2, f64)> {
    let slope = plane.g.length();
    (slope.is_finite() && slope >= FLAT).then_some((P2(-plane.g.0 / slope, -plane.g.1 / slope), slope))
}

fn key(q: P2) -> (i64, i64) {
    ((q.0 * 10.0).round() as i64, (q.1 * 10.0).round() as i64)
}

/// The floors marked exterior, by id.
fn exterior_floors(m: &Model) -> Vec<(Id, &crate::model::Floor)> {
    m.elements
        .iter()
        .filter_map(|(id, e)| match e {
            Element::Floor(f) if f.exterior => Some((*id, f)),
            _ => None,
        })
        .collect()
}

/// The elements a surface is made of: those of `ids` that can be (toposolids with their sub-divisions, toposurfaces,
/// exterior floors), or with none every toposolid and exterior floor, and the toposurfaces where there is no toposolid.
pub fn sources(m: &Model, ids: Option<&[Id]>) -> Vec<Id> {
    let look = m.lookup();
    let solids: Vec<Id> = look.rare("toposolid").collect();
    let mut out: BTreeSet<Id> = BTreeSet::new();
    match ids {
        None => {
            out.extend(solids.iter().copied());
            out.extend(exterior_floors(m).iter().map(|(id, _)| *id));
            if solids.is_empty() {
                out.extend(m.toposurfaces().map(|(id, _)| id));
            }
        }
        Some(ids) => {
            for id in ids {
                match m.elements.get(*id) {
                    Some(Element::Toposolid(t)) => {
                        out.insert(*id);
                        if t.host.is_none() {
                            let me = m.guid(*id);
                            out.extend(
                                solids
                                    .iter()
                                    .copied()
                                    .filter(|s| matches!(m.elements.get(*s), Some(Element::Toposolid(x)) if x.host == Some(me))),
                            );
                        }
                    }
                    Some(Element::Toposurface(_) | Element::Floor(_)) => {
                        out.insert(*id);
                    }
                    _ => {}
                }
            }
        }
    }
    out.into_iter().collect()
}

impl Net {
    /// The surface of `ids` ([`sources`]), kept with the model until its elements change.
    pub fn of(m: &Model, ids: Option<&[Id]>) -> Result<Arc<Net>, String> {
        let from = sources(m, ids);
        let stamp = {
            use std::hash::{Hash, Hasher};
            let mut h = std::collections::hash_map::DefaultHasher::new();
            from.hash(&mut h);
            h.finish()
        };
        m.derived.flow(&m.elements, stamp, || Net::made(m, &from).map(Arc::new))
    }

    fn made(m: &Model, from: &[Id]) -> Result<Net, String> {
        // A floor covers the ground under it: rain falls on the floor.
        let floors: Vec<(Id, &crate::model::Floor)> = from
            .iter()
            .filter_map(|id| match m.elements.get(*id) {
                Some(Element::Floor(f)) => Some((*id, f)),
                _ => None,
            })
            .collect();
        let covers: Vec<&[P2]> = floors.iter().map(|(_, f)| f.boundary.as_slice()).collect();
        let mut net = Net::default();
        let add = |net: &mut Net, of: Id, ring: Vec<P2>, plane: Plane| {
            let mut ring = ring;
            ring.dedup_by(|a, b| a.dist(*b) < HAIR);
            while ring.len() > 1 && ring.first().zip(ring.last()).is_some_and(|(a, b)| a.dist(*b) < HAIR) {
                ring.pop();
            }
            let area = geom::area(&ring);
            if ring.len() < 3 || !area.is_finite() || area.abs() < 1.0 || !plane.z.is_finite() || !plane.g.is_finite() {
                return;
            }
            if area < 0.0 {
                ring.reverse();
            }
            net.pieces.push((ring, plane));
            net.of.push(of);
            net.area.push(area.abs());
        };
        for id in from {
            match m.elements.get(*id) {
                Some(Element::Toposolid(t)) => {
                    for (ring, plane) in topo::top(m, t).iter() {
                        for part in if covers.is_empty() { vec![ring.clone()] } else { topo::outside(ring, &covers) } {
                            add(&mut net, *id, part, *plane);
                        }
                    }
                }
                Some(Element::Toposurface(t)) => {
                    let kept = m.toposurface_kept(t);
                    for (ring, plane) in &kept.pieces {
                        if covers.is_empty() {
                            add(&mut net, *id, ring.clone(), *plane);
                        } else {
                            // Counter-clockwise, as the cutting takes it.
                            let ring = if geom::area(ring) < 0.0 { ring.iter().rev().copied().collect() } else { ring.clone() };
                            for part in topo::outside(&ring, &covers) {
                                add(&mut net, *id, part, *plane);
                            }
                        }
                    }
                }
                Some(Element::Floor(f)) => {
                    for (ring, plane) in m.floor_faces(f) {
                        add(&mut net, *id, ring, plane);
                    }
                }
                _ => {}
            }
            if net.pieces.len() > MAX_PIECES {
                return Err(format!(
                    "the ground has more than {MAX_PIECES} pieces to follow water over: name fewer of it in `ids`, or simplify a surface first"
                ));
            }
        }
        net.index = Index::of(&net.pieces);
        // Each piece's sides are looked for on their own: a big ground's on every core.
        let count = net.pieces.len() as u32;
        net.sides = match (count >= 4096).then(crate::view3d::render_pool).flatten() {
            Some(pool) => {
                use rayon::prelude::*;
                pool.install(|| (0..count).into_par_iter().map(|i| net.across(i)).collect())
            }
            None => (0..count).map(|i| net.across(i)).collect(),
        };
        Ok(net)
    }

    /// What lies across each edge of piece `i`, stretch by stretch, the rim's stretches too.
    fn across(&self, i: u32) -> Vec<Vec<Stretch>> {
        let ring = self.ring(i);
        let n = ring.len();
        let mut out = Vec::with_capacity(n);
        for k in 0..n {
            let (Some(a), Some(b)) = (ring.get(k).copied(), ring.get((k + 1) % n).copied()) else { continue };
            let len = a.dist(b);
            if len < HAIR {
                out.push(vec![Stretch { from: 0.0, to: len, other: None }]);
                continue;
            }
            let e = (b - a) * (1.0 / len);
            let (lo, hi) = (P2(a.0.min(b.0) - 1.0, a.1.min(b.1) - 1.0), P2(a.0.max(b.0) + 1.0, a.1.max(b.1) + 1.0));
            let mut found: Vec<Stretch> = Vec::new();
            for j in self.index.near(lo, hi) {
                if j == i {
                    continue;
                }
                let other = self.ring(j);
                let m = other.len();
                for kj in 0..m {
                    let (Some(c), Some(d)) = (other.get(kj).copied(), other.get((kj + 1) % m).copied()) else { continue };
                    // The same line, run the other way.
                    if e.cross(c - a).abs() > HAIR || e.cross(d - a).abs() > HAIR || (d - c).dot(e) >= 0.0 {
                        continue;
                    }
                    let (from, to) = ((d - a).dot(e).max(0.0), (c - a).dot(e).min(len));
                    if to - from > HAIR {
                        found.push(Stretch { from, to, other: Some((j, kj as u16)) });
                    }
                }
            }
            found.sort_by(|x, y| x.from.total_cmp(&y.from));
            // The rim between them.
            let mut all = Vec::with_capacity(found.len() + 2);
            let mut at = 0.0;
            for s in found {
                if s.from - at > HAIR {
                    all.push(Stretch { from: at, to: s.from, other: None });
                }
                at = at.max(s.to);
                all.push(s);
            }
            if len - at > HAIR || all.is_empty() {
                all.push(Stretch { from: at.min(len), to: len, other: None });
            }
            out.push(all);
        }
        out
    }

    fn ring(&self, i: u32) -> &[P2] {
        self.pieces.get(i as usize).map_or(&[], |(r, _)| r.as_slice())
    }

    pub fn plane(&self, i: u32) -> Plane {
        self.pieces.get(i as usize).map_or(Plane::flat(0.0), |(_, p)| *p)
    }

    fn edge(&self, i: u32, k: u16) -> Option<(P2, P2)> {
        let ring = self.ring(i);
        let n = ring.len();
        (n >= 3).then(|| ring.get(k as usize).copied().zip(ring.get((k as usize + 1) % n).copied())).flatten()
    }

    fn stretches(&self, i: u32, k: u16) -> &[Stretch] {
        self.sides.get(i as usize).and_then(|s| s.get(k as usize)).map_or(&[], Vec::as_slice)
    }

    /// The stretch of edge `k` of piece `i` that `s` mm along it lies in, and its place among the edge's.
    fn stretch(&self, i: u32, k: u16, s: f64) -> (usize, Stretch) {
        let all = self.stretches(i, k);
        all.iter()
            .enumerate()
            .find(|(_, x)| s <= x.to)
            .or_else(|| all.iter().enumerate().next_back())
            .map_or((0, Stretch { from: 0.0, to: 0.0, other: None }), |(n, x)| (n, *x))
    }

    /// Whether `s` mm along edge `k` of piece `i` is at a corner, or where the piece across changes.
    fn at_break(&self, i: u32, k: u16, s: f64, len: f64) -> bool {
        s <= HAIR || s >= len - HAIR || self.stretches(i, k).iter().any(|x| (x.from - s).abs() <= HAIR || (x.to - s).abs() <= HAIR)
    }

    /// The next corner or change of neighbour along edge `k` of piece `i` from `s`, forward (`dir` 1) or back (-1).
    fn next_break(&self, i: u32, k: u16, s: f64, len: f64, dir: f64) -> Option<f64> {
        let all = self.stretches(i, k);
        let breaks = all.iter().flat_map(|x| [x.from, x.to]).chain([0.0, len]);
        if dir > 0.0 {
            breaks.filter(|b| *b > s + HAIR).min_by(f64::total_cmp)
        } else {
            breaks.filter(|b| *b < s - HAIR).max_by(f64::total_cmp)
        }
    }

    /// The piece over `q`, the highest where they lie over each other.
    pub fn piece_at(&self, q: P2) -> Option<u32> {
        self.index
            .near(q, q)
            .into_iter()
            .filter(|i| crate::site::ground::in_convex(self.ring(*i), q))
            .max_by(|a, b| self.plane(*a).at(q).total_cmp(&self.plane(*b).at(q)))
    }

    /// Where the line from `q` along `d` leaves convex `ring`: the edge and the point.
    fn exit(ring: &[P2], q: P2, d: P2) -> Option<(u16, P2)> {
        let n = ring.len();
        let mut best: Option<(f64, u16)> = None;
        for k in 0..n {
            let (Some(a), Some(b)) = (ring.get(k).copied(), ring.get((k + 1) % n).copied()) else { continue };
            let len = a.dist(b);
            if len < HAIR {
                continue;
            }
            let out = P2((b.1 - a.1) / len, -(b.0 - a.0) / len);
            let across = d.dot(out);
            if across <= ALONG {
                continue;
            }
            let t = ((a - q).dot(out) / across).max(0.0);
            if best.is_none_or(|(least, _)| t < least) {
                best = Some((t, k as u16));
            }
        }
        best.map(|(t, k)| (k, q + d * t))
    }

    /// What water at `s` mm along edge `k` of piece `c` does, pressed against that edge or come to it.
    fn decide(&self, c: u32, k: u16, s: f64) -> Next {
        let Some((a, b)) = self.edge(c, k) else { return Next::End(End::Lost) };
        let len = a.dist(b);
        if len < HAIR {
            return Next::End(End::Sink);
        }
        let e = (b - a) * (1.0 / len);
        let (out, x) = (P2(e.1, -e.0), a + e * s);
        let mine = self.plane(c);
        let Some((d, _)) = fall(&mine) else { return Next::End(End::Flat(c)) };
        let over = d.dot(out);
        if over < -ALONG {
            return Next::Face(c);
        }
        match self.stretch(c, k, s).1.other {
            None if over > ALONG => Next::End(End::Edge(c, k)),
            None => Next::Slide(c, k),
            Some((j, kj)) => {
                let theirs = self.plane(j);
                let (zc, zj) = (mine.at(x), theirs.at(x));
                if zj > zc + STEP || over <= ALONG {
                    // A step up turns it along its foot; so does a fall along the edge.
                    return Next::Slide(c, k);
                }
                match fall(&theirs) {
                    None => Next::End(End::Flat(j)),
                    Some((dj, _)) if dj.dot(out) > ALONG => Next::Face(j),
                    // Over a step down it lands on the piece below, which sends it back at the step.
                    Some(_) if zj < zc - STEP => Next::Slide(j, kj),
                    // Both fall to the edge: a valley.
                    Some(_) => Next::Slide(c, k),
                }
            }
        }
    }

    /// What water at corner `q`, standing on piece `cur`, does: the steepest way down among the pieces that meet there
    /// (across one whose fall leads into it, or along an edge), none standing a step above it.
    fn vertex(&self, cur: u32, q: P2) -> Next {
        let h = self.plane(cur).at(q);
        // (how steep, into a face, the piece, the edge, where along it to ask what the edge does)
        let mut best: Option<(f64, bool, u32, u16, f64)> = None;
        let (mut level, mut rim) = (None, false);
        for p in self.index.near(P2(q.0 - 1.0, q.1 - 1.0), P2(q.0 + 1.0, q.1 + 1.0)) {
            let ring = self.ring(p);
            let n = ring.len();
            let plane = self.plane(p);
            // The edges of `p` that `q` lies on, and whether it is on `p` at all.
            let mut on: Vec<(u16, f64, f64, P2, P2)> = Vec::new();
            let mut inside = n >= 3;
            for k in 0..n {
                let (Some(a), Some(b)) = (ring.get(k).copied(), ring.get((k + 1) % n).copied()) else { continue };
                let len = a.dist(b);
                if len < HAIR {
                    continue;
                }
                let e = (b - a) * (1.0 / len);
                let out = P2(e.1, -e.0);
                let (s, off) = ((q - a).dot(e), (q - a).dot(out));
                if off > HAIR {
                    inside = false;
                    break;
                }
                if off.abs() <= HAIR && s >= -HAIR && s <= len + HAIR {
                    on.push((k as u16, s, len, e, out));
                }
            }
            if !inside || plane.at(q) > h + STEP {
                continue;
            }
            rim |= on.iter().any(|(k, s, _, _, _)| self.stretch(p, *k, *s).1.other.is_none());
            let Some((d, slope)) = fall(&plane) else {
                level = level.or(Some(p));
                continue;
            };
            let mut better = |c: (f64, bool, u32, u16, f64)| {
                if best.is_none_or(|b| c.0 > b.0 + 1.0e-12 || ((c.0 - b.0).abs() <= 1.0e-12 && c.1 && !b.1)) {
                    best = Some(c);
                }
            };
            if on.iter().all(|(_, _, _, _, out)| d.dot(*out) < -ALONG) {
                better((slope, true, p, 0, 0.0));
            }
            for (k, s, len, e, out) in &on {
                // Along an edge only where the piece presses its water to it.
                if d.dot(*out) < -ALONG {
                    continue;
                }
                for dir in [1.0, -1.0] {
                    let down = -plane.g.dot(*e) * dir;
                    let Some(to) = self.next_break(p, *k, *s, *len, dir) else { continue };
                    if down > FLAT {
                        better((down, false, p, *k, (s.clamp(0.0, *len) + to) / 2.0));
                    }
                }
            }
        }
        match best {
            Some((_, true, p, _, _)) => Next::Face(p),
            Some((_, false, p, k, ahead)) => self.decide(p, k, ahead),
            None => match level {
                Some(p) => Next::End(End::Flat(p)),
                None if rim => Next::End(End::Rim),
                None => Next::End(End::Sink),
            },
        }
    }

    /// The drain that takes water going from `a` to `b`, and where: the first along the way.
    fn caught(drains: &[Drain], a: P2, b: P2) -> Option<(usize, P2)> {
        let (ab, len) = (b - a, a.dist(b));
        drains
            .iter()
            .enumerate()
            .filter_map(|(n, d)| {
                let t = if len < HAIR { 0.0 } else { ((d.at - a).dot(ab) / (len * len)).clamp(0.0, 1.0) };
                let near = a + ab * t;
                (near.dist(d.at) <= d.radius).then_some((t, n, near))
            })
            .min_by(|x, y| x.0.total_cmp(&y.0))
            .map(|(_, n, near)| (n, near))
    }

    /// Water followed from `from` on piece `start` down to its end; with `into`, only until it runs onto another piece.
    /// `line`, when given, takes the points it passes.
    pub fn trace(&self, drains: &[Drain], start: u32, from: P2, into: bool, mut line: Option<&mut Vec<[f64; 3]>>) -> Hop {
        let (mut cur, mut q, mut mode) = (start, from, Mode::Face);
        let mut mark = |q: P2, z: f64| {
            if let Some(l) = line.as_mut()
                && l.last().is_none_or(|last| (last[0] - q.0).hypot(last[1] - q.1) > HAIR || (last[2] - z).abs() > HAIR)
            {
                l.push([q.0, q.1, z]);
            }
        };
        mark(q, self.plane(cur).at(q));
        if let Some((n, at)) = Net::caught(drains, q, q) {
            return Hop::End(End::Drain(n), [at.0, at.1, self.plane(cur).at(at)]);
        }
        let mut still = 0;
        for _ in 0..MAX_MOVES {
            let was = q;
            let next = match mode {
                Mode::Face => {
                    let plane = self.plane(cur);
                    let Some((d, _)) = fall(&plane) else { return Hop::End(End::Flat(cur), [q.0, q.1, plane.at(q)]) };
                    let Some((k, x)) = Net::exit(self.ring(cur), q, d) else { return Hop::End(End::Lost, [q.0, q.1, plane.at(q)]) };
                    if let Some((n, at)) = Net::caught(drains, q, x) {
                        mark(at, plane.at(at));
                        return Hop::End(End::Drain(n), [at.0, at.1, plane.at(at)]);
                    }
                    q = x;
                    mark(q, plane.at(q));
                    mode = Mode::Edge(k);
                    None
                }
                Mode::Edge(k) => match self.edge(cur, k) {
                    Some((a, b)) => {
                        let len = a.dist(b);
                        let s = if len < HAIR { 0.0 } else { (q - a).dot(b - a) / len };
                        if self.at_break(cur, k, s, len) { Some(self.vertex(cur, q)) } else { Some(self.decide(cur, k, s)) }
                    }
                    None => Some(Next::End(End::Lost)),
                },
                Mode::Slide(k) => {
                    let plane = self.plane(cur);
                    let Some((a, b)) = self.edge(cur, k) else { return Hop::End(End::Lost, [q.0, q.1, plane.at(q)]) };
                    let len = a.dist(b);
                    if len < HAIR {
                        return Hop::End(End::Sink, [q.0, q.1, plane.at(q)]);
                    }
                    let e = (b - a) * (1.0 / len);
                    let down = plane.g.dot(e);
                    if down.abs() < FLAT {
                        return Hop::End(End::Sink, [q.0, q.1, plane.at(q)]);
                    }
                    let s = (q - a).dot(e);
                    if let Some(to) = self.next_break(cur, k, s, len, if down < 0.0 { 1.0 } else { -1.0 }) {
                        let x = a + e * to;
                        if let Some((n, at)) = Net::caught(drains, q, x) {
                            mark(at, plane.at(at));
                            return Hop::End(End::Drain(n), [at.0, at.1, plane.at(at)]);
                        }
                        q = x;
                        mark(q, plane.at(q));
                    }
                    mode = Mode::Vertex;
                    None
                }
                Mode::Vertex => Some(self.vertex(cur, q)),
            };
            match next {
                None => {}
                Some(Next::Face(j)) => {
                    if into && j != start {
                        return Hop::Into(j);
                    }
                    cur = j;
                    mark(q, self.plane(cur).at(q));
                    mode = Mode::Face;
                }
                Some(Next::Slide(j, k)) => {
                    cur = j;
                    mark(q, self.plane(cur).at(q));
                    mode = Mode::Slide(k);
                }
                Some(Next::End(end)) => return Hop::End(end, [q.0, q.1, self.plane(cur).at(q)]),
            }
            // Water that turns at one point without getting anywhere has nowhere to go.
            still = if q.dist(was) > HAIR { 0 } else { still + 1 };
            if still > 12 {
                return Hop::End(End::Sink, [q.0, q.1, self.plane(cur).at(q)]);
            }
        }
        Hop::End(End::Lost, [q.0, q.1, self.plane(cur).at(q)])
    }

    /// The stretches of the rim that water runs over, in runs that touch: each stretch's run, and each run's lowest point.
    fn rims(&self) -> Rims {
        let mut taking: Vec<Taking> = Vec::new();
        for i in 0..self.pieces.len() as u32 {
            let plane = self.plane(i);
            let Some((d, _)) = fall(&plane) else { continue };
            for k in 0..self.ring(i).len() as u16 {
                let Some((a, b)) = self.edge(i, k) else { continue };
                let len = a.dist(b);
                if len < HAIR {
                    continue;
                }
                let e = (b - a) * (1.0 / len);
                if d.dot(P2(e.1, -e.0)) <= ALONG {
                    continue;
                }
                for (n, s) in self.stretches(i, k).iter().enumerate().filter(|(_, s)| s.other.is_none()) {
                    let (p, r) = (a + e * s.from, a + e * s.to);
                    taking.push(((i, k, n), p, r, plane.at(p), plane.at(r)));
                }
            }
        }
        let mut root: Vec<usize> = (0..taking.len()).collect();
        fn find(root: &mut [usize], mut i: usize) -> usize {
            while let Some(&up) = root.get(i).filter(|up| **up != i) {
                i = up;
            }
            i
        }
        let mut at: HashMap<(i64, i64), usize> = HashMap::new();
        for (n, (_, p, r, _, _)) in taking.iter().enumerate() {
            for end in [key(*p), key(*r)] {
                match at.get(&end).copied() {
                    Some(other) => {
                        let (x, y) = (find(&mut root, n), find(&mut root, other));
                        if let Some(slot) = root.get_mut(x.max(y)) {
                            *slot = x.min(y);
                        }
                    }
                    None => {
                        at.insert(end, n);
                    }
                }
            }
        }
        let mut runs: HashMap<usize, usize> = HashMap::new();
        let mut lowest: Vec<[f64; 3]> = Vec::new();
        let mut of = HashMap::new();
        for (n, (which, p, r, zp, zr)) in taking.iter().enumerate() {
            let top = find(&mut root, n);
            let run = *runs.entry(top).or_insert_with(|| {
                lowest.push([p.0, p.1, f64::INFINITY]);
                lowest.len() - 1
            });
            of.insert(*which, run);
            for (q, z) in [(p, zp), (r, zr)] {
                if let Some(low) = lowest.get_mut(run).filter(|low| *z < low[2]) {
                    *low = [q.0, q.1, *z];
                }
            }
        }
        let corners =
            at.into_iter().filter_map(|(end, n)| taking.get(n).and_then(|(which, ..)| of.get(which)).map(|run| (end, *run))).collect();
        Rims { of, corners, lowest }
    }

    /// The catchments for `drains`: each piece given whole to the outfall the water from its middle comes to, and water
    /// that runs onto a piece taken where that piece's goes. Kept until the drains change.
    pub fn catchments(&self, drains: &[Drain]) -> Arc<Catch> {
        if let Ok(kept) = self.kept.lock()
            && let Some((for_drains, catch)) = kept.as_ref()
            && for_drains.as_slice() == drains
        {
            return Arc::clone(catch);
        }
        let made = Arc::new(self.catch(drains));
        if let Ok(mut kept) = self.kept.lock() {
            *kept = Some((drains.to_vec(), Arc::clone(&made)));
        }
        made
    }

    fn catch(&self, drains: &[Drain]) -> Catch {
        let n = self.pieces.len();
        let Rims { of: rim_of, corners: corner_of, lowest } = self.rims();
        let name = |end: End, at: [f64; 3]| -> Key {
            let q = P2(at[0], at[1]);
            match end {
                End::Drain(d) => Key::Drain(d),
                End::Sink => Key::Sink(key(q).0, key(q).1),
                End::Flat(p) => Key::Flat(p),
                End::Edge(c, k) => {
                    let s = self.edge(c, k).map_or(0.0, |(a, b)| (q - a).dot(b - a) / a.dist(b).max(HAIR));
                    rim_of.get(&(c, k, self.stretch(c, k, s).0)).map_or(Key::Corner(key(q).0, key(q).1), |run| Key::Edge(*run))
                }
                End::Rim => corner_of.get(&key(q)).map_or(Key::Corner(key(q).0, key(q).1), |run| Key::Edge(*run)),
                End::Lost => Key::Lost,
            }
        };
        let middle = |i: u32| geom::centroid(self.ring(i));
        let mut fate: Vec<Option<Key>> = vec![None; n];
        let mut ends: HashMap<Key, [f64; 3]> = HashMap::new();
        let mut state = vec![0u8; n];
        for i in 0..n {
            if state.get(i).copied() != Some(0) {
                continue;
            }
            let mut chain = vec![i as u32];
            if let Some(s) = state.get_mut(i) {
                *s = 1;
            }
            let found = loop {
                let Some(&top) = chain.last() else { break Key::Lost };
                match self.trace(drains, top, middle(top), true, None) {
                    Hop::End(end, at) => {
                        let k = name(end, at);
                        ends.entry(k).or_insert(at);
                        break k;
                    }
                    Hop::Into(j) => match state.get(j as usize).copied() {
                        Some(2) => break fate.get(j as usize).copied().flatten().unwrap_or(Key::Lost),
                        Some(0) => {
                            if let Some(s) = state.get_mut(j as usize) {
                                *s = 1;
                            }
                            chain.push(j);
                        }
                        // Pieces that each run onto the next, round: the water itself is followed to its end.
                        _ => match self.trace(drains, top, middle(top), false, None) {
                            Hop::End(end, at) => {
                                let k = name(end, at);
                                ends.entry(k).or_insert(at);
                                break k;
                            }
                            Hop::Into(_) => break Key::Lost,
                        },
                    },
                }
            };
            for c in chain {
                if let (Some(f), Some(s)) = (fate.get_mut(c as usize), state.get_mut(c as usize)) {
                    (*f, *s) = (Some(found), 2);
                }
            }
        }
        // The outfalls, in an order that doesn't change from run to run: drains, sinks, then the rim.
        let mut by: BTreeMap<Key, Vec<u32>> = BTreeMap::new();
        for (i, k) in fate.iter().enumerate() {
            if let Some(k) = k.filter(|k| *k != Key::Lost) {
                by.entry(k).or_default().push(i as u32);
            }
        }
        let mut catch = Catch { outfalls: Vec::new(), to: vec![None; n] };
        for (k, pieces) in by {
            let end = ends.get(&k).copied().unwrap_or_default();
            let (kind, at, z) = match k {
                Key::Drain(d) => match drains.get(d) {
                    Some(d) => (OutfallKind::Drain(d.id), d.at, d.z),
                    None => continue,
                },
                Key::Flat(p) => {
                    let c = middle(p);
                    (OutfallKind::Sink, c, self.plane(p).at(c))
                }
                Key::Sink(..) => (OutfallKind::Sink, P2(end[0], end[1]), end[2]),
                Key::Edge(run) => {
                    let low = lowest.get(run).copied().unwrap_or(end);
                    (OutfallKind::Edge, P2(low[0], low[1]), low[2])
                }
                Key::Corner(..) => (OutfallKind::Edge, P2(end[0], end[1]), end[2]),
                Key::Lost => continue,
            };
            let place = catch.outfalls.len() as u32;
            for p in &pieces {
                if let Some(slot) = catch.to.get_mut(*p as usize) {
                    *slot = Some(place);
                }
            }
            let area = pieces.iter().filter_map(|p| self.area.get(*p as usize)).sum();
            catch.outfalls.push(Outfall { kind, at, z, area, pieces, pond: None });
        }
        let ponds: Vec<Option<Pond>> = catch
            .outfalls
            .iter()
            .enumerate()
            .map(|(n, o)| (o.kind == OutfallKind::Sink).then(|| self.pond(&catch.to, n as u32, o)))
            .collect();
        for (o, pond) in catch.outfalls.iter_mut().zip(ponds) {
            o.pond = pond;
        }
        catch
    }

    /// The water that stands at sink `o` before it spills: up to the lowest point of the edge of its catchment.
    fn pond(&self, to: &[Option<u32>], n: u32, o: &Outfall) -> Pond {
        let mut spill = f64::INFINITY;
        for &p in &o.pieces {
            let plane = self.plane(p);
            for k in 0..self.ring(p).len() as u16 {
                let Some((a, b)) = self.edge(p, k) else { continue };
                let len = a.dist(b).max(HAIR);
                let e = (b - a) * (1.0 / len);
                for s in self.stretches(p, k) {
                    if s.other.is_some_and(|(j, _)| to.get(j as usize).copied().flatten() == Some(n)) {
                        continue;
                    }
                    for at in [s.from, s.to] {
                        let x = a + e * at;
                        // Over a step up the water must rise to the step's top.
                        let z = s.other.map_or(plane.at(x), |(j, _)| plane.at(x).max(self.plane(j).at(x)));
                        spill = spill.min(z);
                    }
                }
            }
        }
        if !spill.is_finite() {
            return Pond { area: o.area, depth: 0.0, spill: o.z };
        }
        let area = o.pieces.iter().map(|p| below(self.ring(*p), &self.plane(*p), spill)).sum();
        Pond { area, depth: (spill - o.z).max(0.0), spill }
    }

    /// The valleys and the ridges: the stretches two pieces both fall to (or one falls to, at the foot of a step), and
    /// the stretches both fall from. Each as its two ends in space; `MAX_LINES` of each at most, and whether there were more.
    pub fn lines(&self) -> (Vec<Edge>, Vec<Edge>, bool) {
        let (mut valleys, mut ridges, mut more) = (Vec::new(), Vec::new(), false);
        for i in 0..self.pieces.len() as u32 {
            let mine = self.plane(i);
            let di = fall(&mine);
            for k in 0..self.ring(i).len() as u16 {
                let Some((a, b)) = self.edge(i, k) else { continue };
                let len = a.dist(b);
                if len < HAIR {
                    continue;
                }
                let e = (b - a) * (1.0 / len);
                let out = P2(e.1, -e.0);
                for s in self.stretches(i, k) {
                    let Some((j, _)) = s.other.filter(|(j, _)| *j > i) else { continue };
                    let theirs = self.plane(j);
                    let (p, r) = (a + e * s.from, a + e * s.to);
                    let mid = a + e * ((s.from + s.to) / 2.0);
                    // How each presses on the edge: toward it (positive), from it (negative), or not at all.
                    let (to_i, to_j) = (di.map_or(0.0, |(d, _)| d.dot(out)), fall(&theirs).map_or(0.0, |(d, _)| -d.dot(out)));
                    let (zi, zj) = (mine.at(mid), theirs.at(mid));
                    let on = |plane: &Plane| [[p.0, p.1, plane.at(p)], [r.0, r.1, plane.at(r)]];
                    let (list, line) = if zj > zi + STEP {
                        if to_i <= ALONG {
                            continue;
                        }
                        (&mut valleys, on(&mine))
                    } else if zi > zj + STEP {
                        if to_j <= ALONG {
                            continue;
                        }
                        (&mut valleys, on(&theirs))
                    } else if to_i > ALONG && to_j > ALONG {
                        (&mut valleys, on(&mine))
                    } else if to_i < -ALONG && to_j < -ALONG {
                        (&mut ridges, on(&mine))
                    } else {
                        continue;
                    };
                    if list.len() < MAX_LINES {
                        list.push((line, i));
                    } else {
                        more = true;
                    }
                }
            }
        }
        (valleys, ridges, more)
    }

    /// The box the surface lies in, in plan.
    pub fn extent(&self) -> Option<(P2, P2)> {
        let wide = (P2(f64::INFINITY, f64::INFINITY), P2(f64::NEG_INFINITY, f64::NEG_INFINITY));
        let (lo, hi) = self
            .pieces
            .iter()
            .flat_map(|(r, _)| r.iter())
            .fold(wide, |(lo, hi), q| (P2(lo.0.min(q.0), lo.1.min(q.1)), P2(hi.0.max(q.0), hi.1.max(q.1))));
        (lo.0 <= hi.0 && lo.1 <= hi.1).then_some((lo, hi))
    }

    /// The points of a grid `spacing` mm apart that lie on the surface, each with its piece: `most` at the most, the grid
    /// widened until it holds no more. With the spacing used.
    pub fn seeds(&self, spacing: f64, most: usize) -> (Vec<(P2, u32)>, f64) {
        let Some((lo, hi)) = self.extent() else { return (Vec::new(), spacing) };
        let mut step = spacing.max(1.0);
        let count = |step: f64| (((hi.0 - lo.0) / step).ceil().max(1.0)) * (((hi.1 - lo.1) / step).ceil().max(1.0));
        while count(step) > most as f64 {
            step *= 1.5;
        }
        // On a grid from the origin, so the seeds stay where they are as the ground grows.
        let (x0, y0) = ((lo.0 / step).floor() as i64, (lo.1 / step).floor() as i64);
        let (x1, y1) = ((hi.0 / step).ceil() as i64, (hi.1 / step).ceil() as i64);
        let mut out = Vec::new();
        for y in y0..y1 {
            for x in x0..x1 {
                let q = P2((x as f64 + 0.5) * step, (y as f64 + 0.5) * step);
                if out.len() < most
                    && let Some(i) = self.piece_at(q)
                {
                    out.push((q, i));
                }
            }
        }
        (out, step)
    }

    /// The paths water takes from a grid of seeds `spacing` mm apart: each as the points it passes and where it ends.
    pub fn paths(&self, drains: &[Drain], spacing: f64) -> (Vec<Path>, f64) {
        let (seeds, step) = self.seeds(spacing, MAX_PATHS);
        let paths = seeds
            .into_iter()
            .filter_map(|(q, i)| {
                let mut line = Vec::new();
                match self.trace(drains, i, q, false, Some(&mut line)) {
                    Hop::End(end, _) => Some((line, end)),
                    Hop::Into(_) => None,
                }
            })
            .collect();
        (paths, step)
    }

    /// An arrow for each seed on ground that falls: where it is in space, which way the ground falls there, and its piece.
    pub fn arrows(&self, spacing: f64) -> Vec<([f64; 3], P2, u32)> {
        self.seeds(spacing, MAX_ARROWS)
            .0
            .into_iter()
            .filter_map(|(q, i)| {
                let plane = self.plane(i);
                fall(&plane).map(|(d, _)| ([q.0, q.1, plane.at(q)], d, i))
            })
            .collect()
    }
}

/// The area of convex `ring` whose height on `plane` is under `level`, mm².
fn below(ring: &[P2], plane: &Plane, level: f64) -> f64 {
    let n = ring.len();
    let mut kept: Vec<P2> = Vec::with_capacity(n + 2);
    for k in 0..n {
        let (Some(a), Some(b)) = (ring.get(k).copied(), ring.get((k + 1) % n).copied()) else { continue };
        let (fa, fb) = (plane.at(a) - level, plane.at(b) - level);
        if fa <= 0.0 {
            kept.push(a);
        }
        if (fa < 0.0 && fb > 0.0) || (fa > 0.0 && fb < 0.0) {
            kept.push(a + (b - a) * (fa / (fa - fb)));
        }
    }
    geom::area(&kept).abs()
}

/// The drains that take the surface's water: the components of the drain category that stand on it, within
/// `DRAIN_REACH` of its height. Each takes what passes within `radius`, or with none within its own size.
pub fn drains(m: &Model, net: &Net, radius: Option<f64>) -> Vec<Drain> {
    let mut out = Vec::new();
    for (id, e) in m.elements.iter() {
        let Element::Component(c) = e else { continue };
        if m.families.get(&c.family).is_none_or(|f| f.category != Category::Drain) {
            continue;
        }
        let Some(on) = net.piece_at(c.at) else { continue };
        let (z, ground) = (m.elevation(c.level) + c.offset, net.plane(on).at(c.at));
        if !z.is_finite() || (z - ground).abs() > DRAIN_REACH {
            continue;
        }
        let own = match crate::bounds::primitive(m, *id) {
            crate::bounds::Bounds::Box([lo, hi]) => ((hi[0] - lo[0]).max(hi[1] - lo[1]) / 2.0).max(STEP),
            _ => STEP,
        };
        out.push(Drain { id: *id, at: c.at, z: ground, radius: radius.unwrap_or(own) });
    }
    out
}
