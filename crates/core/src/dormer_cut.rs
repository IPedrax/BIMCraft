//! Dormer cuts: a main roof opened under a dormer that is modeled with ordinary walls and an ordinary roof. A cut remembers what
//! bounds it, never a fixed outline: the two roofs, the walls with the face of each the main roof stops at, and the main
//! roof's edges it runs out through (a wall dormer breaking the eave). The hole is worked out again after a command that
//! touches any of those ([`keep`]) and kept, on the cut ([`DormerCut::outline`]) and on the roof it opens
//! ([`crate::model::Roof::dormer_cuts`]), so what draws, frames, measures or exports the roof reads it with its other
//! openings and nothing works it out while a view turns.
//!
//! The hole is the part of the main roof under the dormer roof (where the dormer roof's underside is over the main roof's top,
//! so it ends along the lines the two roofs meet in) and inside each wall's face, the faces run on until they meet. It goes
//! plumb through the main roof, as its other openings do.

pub mod pick;

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::commands::{bad, element_id, flag, id_opt, only};
use crate::engine::Session;
use crate::geom::{self, P2, micron};
use crate::ids::{Changed, Guid, Id};
use crate::model::{Element, Model, Roof, TOL};
use crate::walls::{self, Axis, Face, Plane};

pub const CATEGORY: &str = "dormercut";
/// How many walls one cut stops at.
pub const MAX_WALLS: usize = 32;
/// How many rings, and corners in them all, one hole is made of.
pub const MAX_RINGS: usize = 32;
pub const MAX_CORNERS: usize = 1024;
/// How far past a wall's face, or short of a roof's edge, a cut may stop, mm.
pub const MAX_OFFSET: f64 = 3000.0;
/// How far past the roof's edge a hole that runs out through it is carried, mm, so no sliver of roof is left along the edge.
const PAST_EDGE: f64 = 1.0;
/// How near a line a side of the hole lies to be along it, mm.
const ALONG: f64 = 0.5;

#[cfg(test)]
thread_local! {
    /// How many holes were worked out on this thread: a test holds that turning a view or an edit elsewhere works out none.
    pub(crate) static SOLVED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// A wall a cut stops at: on its `face` (a side of it, its finish or its core), `offset` mm past that face.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CutWall {
    pub wall: Guid,
    pub face: Face,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub offset: f64,
}

/// An edge of the main roof a cut runs out through, numbered as `Roof::edges` gives them, stopping `offset` mm short of it (none,
/// it notches the edge).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CutEdge {
    pub edge: usize,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub offset: f64,
}

/// A dormer cut: `roof` opened under the roof `dormer`, inside `walls` and out through `edges`. `outline` is the hole as it was
/// last worked out, its rings counter-clockwise in plan.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DormerCut {
    pub roof: Guid,
    pub dormer: Guid,
    #[serde(default)]
    pub walls: Vec<CutWall>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub edges: Vec<CutEdge>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub outline: Vec<Vec<P2>>,
}

/// An element as an error names it: its category and id.
fn named(m: &Model, g: Guid) -> String {
    format!("{} {}", m.elements.get(g).map_or("element", Element::category), m.shown(g))
}

fn is_zero(x: &f64) -> bool {
    *x == 0.0
}

impl DormerCut {
    /// Whether it goes when `gone` does: either of its roofs, or the last of its walls.
    pub(crate) fn goes_with(&self, gone: &BTreeSet<Guid>) -> bool {
        gone.contains(&self.roof) || gone.contains(&self.dormer) || self.walls.iter().all(|w| gone.contains(&w.wall))
    }

    /// Pointed at what `to` gives for each element it names.
    pub(crate) fn point_at(&mut self, to: impl Fn(Guid) -> Guid) {
        self.roof = to(self.roof);
        self.dormer = to(self.dormer);
        self.walls.iter_mut().for_each(|w| w.wall = to(w.wall));
    }
}

impl Roof {
    /// The holes in it, plumb through it: its own openings, then its dormer cuts'.
    pub fn holes(&self) -> impl Iterator<Item = &Vec<P2>> {
        self.openings.iter().chain(&self.dormer_cuts)
    }
}

/// What a side of a hole lies along.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Along {
    /// The picked wall's face.
    Wall(Guid),
    /// The line the two roofs meet in.
    Meeting,
    /// The main roof's edge the cut runs out through.
    Edge(usize),
    /// The main roof's edge, not picked: the hole is open there.
    RoofEdge(usize),
    /// The dormer roof's own edge, no wall picked under it: the hole is open there.
    DormerEdge,
}

impl Along {
    /// Whether nothing picked bounds the hole there.
    pub fn open(self) -> bool {
        matches!(self, Along::RoofEdge(_) | Along::DormerEdge)
    }
}

/// A hole worked out: its rings, and what each of their sides lies along.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Hole {
    pub rings: Vec<Vec<P2>>,
    pub sides: Vec<(P2, P2, Along)>,
}

/// A roof with nothing cut out of it.
fn whole(r: &Roof) -> Roof {
    Roof { openings: Vec::new(), dormer_cuts: Vec::new(), ..r.clone() }
}

type Pieces = Vec<(Vec<P2>, Plane)>;
/// A side of the hole and what it runs along.
type Side = (P2, P2, Along);
/// A side's ends as bits, for looking it up exactly.
type SideKey = ((u64, u64), (u64, u64));

/// Which face of the dormer's roof is met with the main roof's top: its underside, where the hole ends, or its own top, where the
/// valley shows.
#[derive(Clone, Copy, PartialEq)]
enum DormerFace {
    Under,
    Top,
}

/// The main roof's top and the dormer roof's underside (or its top), each in convex pieces, both uncut and the dormer roof not
/// trimmed to the roof it joins.
fn surfaces(m: &Model, host: &Roof, dormer: &Roof, of: DormerFace) -> (Pieces, Pieces) {
    let convex = |ring: &[P2], p: Plane| walls::convex_pieces(ring).into_iter().map(move |c| (c, p)).collect::<Vec<_>>();
    let tops = m.roof_prisms(&whole(host)).iter().flat_map(|(ring, _, top)| convex(ring, *top)).collect();
    let free = Roof { join: None, ..whole(dormer) };
    let unders = m
        .roof_prisms(&free)
        .iter()
        .flat_map(|(ring, bottom, top)| convex(ring, if of == DormerFace::Top { *top } else { *bottom }))
        .collect();
    (tops, unders)
}

fn big(ring: &[P2]) -> bool {
    ring.len() >= 3 && geom::area(ring).abs() > 1.0
}

fn total(parts: &[Vec<P2>]) -> f64 {
    parts.iter().map(|p| geom::area(p).abs()).sum()
}

/// A picked wall's face as straight lines, end to end (one, for a straight wall; a curved one's in short pieces), and which
/// side of it, +1 its left, the inside of the cut lies on.
struct Bound {
    lines: Vec<(P2, P2)>,
    inside: f64,
}

/// The face of wall `w` as [`Bound::lines`]. None for a wall with no length.
fn face_lines(m: &Model, cw: &CutWall) -> Option<Vec<(P2, P2)>> {
    let w = m.wall(cw.wall)?;
    let finish = cw.face.with_core(false);
    let at = walls::face_offset(m, w, cw.face).or_else(|| walls::face_offset(m, w, finish))? + cw.face.away(cw.offset);
    let axis = Axis::of(w);
    let points = axis.points(0.0, axis.length(), at);
    let lines: Vec<(P2, P2)> =
        points.windows(2).filter_map(|p| Some((*p.first()?, *p.get(1)?))).filter(|(a, b)| a.dist(*b) > 1e-6).collect();
    (!lines.is_empty() && lines.iter().all(|(a, b)| a.is_finite() && b.is_finite())).then_some(lines)
}

/// How far to the left of the line through `a` and `b` point `q` lies.
fn left_of((a, b): (P2, P2), q: P2) -> f64 {
    (b - a).unit().cross(q - a)
}

/// The walls' faces as bounds. The inside of a wall is the side the other picked walls lie on, a dormer's walls standing round
/// what they enclose; on its own (or with the others in line with it), the side most of the hole is on.
fn bounds(m: &Model, cut: &DormerCut, region: &[Vec<P2>]) -> Result<Vec<Bound>, String> {
    let mut faces = Vec::new();
    for w in &cut.walls {
        faces.push(
            face_lines(m, w)
                .ok_or_else(|| format!("{} is left with no length, so the cut has no face there to stop at", named(m, w.wall)))?,
        );
    }
    let middle = |lines: &[(P2, P2)]| lines.get(lines.len() / 2).map(|(a, b)| (*a + *b) * 0.5).unwrap_or_default();
    let mids: Vec<P2> = faces.iter().map(|l| middle(l)).collect();
    let area = total(region);
    let centre = region.iter().fold(P2::default(), |c, p| c + geom::centroid(p) * (geom::area(p).abs() / area.max(1e-9)));
    Ok(faces
        .into_iter()
        .enumerate()
        .map(|(i, lines)| {
            let chord = (lines.first().map_or(P2::default(), |l| l.0), lines.last().map_or(P2::default(), |l| l.1));
            let votes: f64 = mids
                .iter()
                .enumerate()
                .filter(|(k, _)| *k != i)
                .map(|(_, q)| left_of(chord, *q))
                .filter(|d| d.abs() > TOL)
                .map(f64::signum)
                .sum();
            let inside = if votes == 0.0 { left_of(chord, centre) } else { votes };
            Bound { lines, inside: if inside < 0.0 { -1.0 } else { 1.0 } }
        })
        .collect())
}

impl Bound {
    /// What of the convex `parts` lies on its inside, still convex.
    fn keep(&self, parts: Vec<Vec<P2>>) -> Vec<Vec<P2>> {
        let within = |l: (P2, P2)| move |q: P2| left_of(l, q) * self.inside;
        let clipped = |p: &[P2], f: &dyn Fn(P2) -> f64| Some(geom::clip(p, f)).filter(|p| big(p));
        // A bow out from the dormer: inside every piece of it. One bowing in: inside any.
        let bows_out = match (self.lines.first(), self.lines.last(), self.lines.get(self.lines.len() / 2)) {
            (Some(a), Some(b), Some(mid)) => left_of((a.0, b.1), mid.0) * self.inside <= 1e-6,
            _ => true,
        };
        if bows_out {
            return self.lines.iter().fold(parts, |parts, l| parts.iter().filter_map(|p| clipped(p, &within(*l))).collect());
        }
        let (mut kept, mut rest) = (Vec::new(), parts);
        for l in &self.lines {
            kept.extend(rest.iter().filter_map(|p| clipped(p, &within(*l))));
            rest = rest.iter().filter_map(|p| clipped(p, &|q| -within(*l)(q))).collect();
        }
        kept
    }

    /// Whether the wall itself, not its face run on past its ends, stands along the side from `a` to `b`.
    fn stands(&self, a: P2, b: P2) -> bool {
        let on = |q: P2, (c, d): (P2, P2)| geom::dist_to_segment(q, c, d) <= ALONG;
        self.lines.iter().any(|l| on(a, *l) || on(b, *l) || on(l.0, (a, b)) || on(l.1, (a, b)))
    }

    fn has(&self, q: P2) -> bool {
        self.lines.iter().any(|l| left_of(*l, q).abs() <= ALONG)
    }
}

/// The outlines of what the convex `parts` cover together, counter-clockwise, without the seams between them. An island left
/// inside one is covered over. (`overlay::union` puts corners on a 0.01 mm grid, which takes a curved face's short sides off it.)
fn joined(parts: &[Vec<P2>]) -> Vec<Vec<P2>> {
    if parts.is_empty() {
        return Vec::new();
    }
    let segs: Vec<(P2, P2)> = parts.iter().flat_map(|p| geom::ring_edges(p)).filter(|(a, b)| a.dist(*b) > 0.01).collect();
    let key = |p: P2| (p.0.to_bits(), p.1.to_bits());
    let mut sides: BTreeMap<SideKey, (P2, P2)> = BTreeMap::new();
    for face in geom::faces(&segs, 0.01).into_iter().filter(|f| geom::area(f) > 0.01) {
        let inner = geom::triangulate(&face)
            .into_iter()
            .map(|t| t.map(|i| face.get(i).copied().unwrap_or_default()))
            .max_by(|a, b| geom::area(a).abs().total_cmp(&geom::area(b).abs()))
            .map(|[a, b, c]| (a + b + c) * (1.0 / 3.0));
        if !inner.is_some_and(|q| parts.iter().any(|p| geom::contains(p, q))) {
            continue;
        }
        // A side two faces share runs both ways: it is a seam, and goes.
        for (a, b) in geom::ring_edges(&face) {
            if sides.remove(&(key(b), key(a))).is_none() {
                sides.insert((key(a), key(b)), (a, b));
            }
        }
    }
    let mut out = Vec::new();
    while let Some((first, (start, mut at))) = sides.pop_first() {
        let mut ring = vec![start];
        while key(at) != first.0 {
            ring.push(at);
            let Some(next) = sides.range((key(at), (0, 0))..=(key(at), (u64::MAX, u64::MAX))).next().map(|(k, _)| *k) else { break };
            let Some((_, to)) = sides.remove(&next) else { break };
            at = to;
        }
        let ring: Vec<P2> = geom::corners(&ring).into_iter().map(micron).collect();
        if geom::area(&ring) > 100.0 {
            out.push(ring);
        }
    }
    out
}

/// The main roof's edge `k` with the roof on its left.
fn edge_line(r: &Roof, k: usize) -> Option<(P2, P2)> {
    if r.extrusion.is_some() {
        return None;
    }
    let mut first = 0;
    for (ring, outer) in std::iter::once((&r.boundary, true)).chain(r.courtyards.iter().map(|c| (c, false))) {
        let n = ring.len();
        if k < first + n {
            let i = k - first;
            let (a, b) = (*ring.get(i)?, *ring.get((i + 1) % n)?);
            // The roof is inside its boundary and outside its courtyards.
            return Some(if (geom::area(ring) < 0.0) == outer { (b, a) } else { (a, b) });
        }
        first += n;
    }
    None
}

/// The stretches of the eave from `a` to `b` of roof `r` that no cut notches: a fascia and a gutter stop at each side of a notch.
pub(crate) fn past_notches(r: &Roof, a: P2, b: P2) -> Vec<(P2, P2)> {
    let mut left = vec![vec![a, b]];
    for piece in r.dormer_cuts.iter().flat_map(|c| walls::convex_pieces(c)) {
        left = left.iter().flat_map(|l| geom::line_outside_convex(l, &piece)).collect();
    }
    left.iter().filter_map(|l| Some((*l.first()?, *l.last()?))).filter(|(a, b)| a.dist(*b) > TOL).collect()
}

/// The hole `cut` makes, worked out from its roofs, walls and edges as they are.
pub fn solve(m: &Model, cut: &DormerCut) -> Result<Hole, String> {
    solve_to(m, cut, DormerFace::Under)
}

/// [`solve`], with the hole ending where the face `of` of the dormer's roof meets the main roof's top.
fn solve_to(m: &Model, cut: &DormerCut, of: DormerFace) -> Result<Hole, String> {
    #[cfg(test)]
    SOLVED.with(|n| n.set(n.get() + 1));
    let (host, dormer) = roofs(m, cut)?;
    let (tops, unders) = surfaces(m, host, dormer, of);
    let (roof_name, dormer_name) = (named(m, cut.roof), named(m, cut.dormer));
    // Under the dormer roof: where its underside is over the main roof's top.
    let (mut region, mut over) = (Vec::new(), 0.0);
    for (ring, under) in &unders {
        for (piece, top) in &tops {
            let Some(both) = walls::split(ring.clone(), piece).0 else { continue };
            over += geom::area(&both).abs();
            region.push(geom::clip(&both, |q| under.at(q) - top.at(q)));
        }
    }
    region.retain(|p| big(p));
    let apart = |what: &str| {
        format!(
            "{dormer_name} doesn't run into {roof_name}, {what}: there is nothing to cut. Extend or lower the dormer roof until the two meet"
        )
    };
    if over == 0.0 {
        return Err(apart("and isn't over it"));
    }
    if region.is_empty() {
        return Err(apart("it lies under its top"));
    }
    if over - total(&region) <= 1.0 {
        return Err(apart("it stands clear over it"));
    }
    let bounds = bounds(m, cut, &region)?;
    for (b, w) in bounds.iter().zip(&cut.walls) {
        region = b.keep(region);
        if region.is_empty() {
            return Err(format!(
                "the face picked on {} closes the hole off: pick its other side, or take it out of the cut",
                named(m, w.wall)
            ));
        }
    }
    // Out to the roof's edges picked: no further than each edge's offset, and on to it from the dormer roof's own edge where that
    // stops short.
    let mut edges = Vec::new();
    for e in &cut.edges {
        let (a, b) = edge_line(host, e.edge).ok_or_else(|| format!("{roof_name} has no edge {} for a cut to run out through", e.edge))?;
        let inward = (b - a).unit().perp();
        edges.push((e.edge, (a + inward * e.offset, b + inward * e.offset)));
    }
    let short = |parts: Vec<Vec<P2>>, l: (P2, P2)| -> Vec<Vec<P2>> {
        parts.iter().map(|p| geom::clip(p, |q| left_of(l, q))).filter(|p| big(p)).collect()
    };
    for (k, line) in &edges {
        let out = (line.1 - line.0).unit().perp() * -1.0;
        let run_on: Vec<Vec<P2>> = joined(&region)
            .iter()
            .flat_map(|r| geom::ring_edges(r).collect::<Vec<_>>())
            .filter(|(a, b)| side((*a, *b), cut, &bounds, &[], host, &tops, &unders) == Along::DormerEdge)
            .filter(|(a, b)| ((*b - *a).unit().perp() * -1.0).dot(out) > 0.3)
            .filter_map(|(a, b)| {
                let (da, db) = (left_of(*line, a), left_of(*line, b));
                (da > 0.0 && db > 0.0 && da.max(db) > ALONG).then(|| vec![a, a + out * da, b + out * db, b])
            })
            .collect();
        let on_roof: Vec<Vec<P2>> = run_on.iter().flat_map(|q| tops.iter().filter_map(|(p, _)| walls::split(q.clone(), p).0)).collect();
        region.extend(bounds.iter().fold(on_roof, |parts, b| b.keep(parts)));
        region = short(region, *line);
        if region.is_empty() {
            return Err(format!("edge {k} of {roof_name} is short of the hole: nothing is left of it"));
        }
    }
    let rings = joined(&region);
    if rings.is_empty() {
        return Err(format!("nothing of {roof_name} is left to cut between the faces picked"));
    }
    if rings.len() > MAX_RINGS || rings.iter().map(Vec::len).sum::<usize>() > MAX_CORNERS {
        return Err(format!("the hole has more than {MAX_RINGS} parts or {MAX_CORNERS} corners: pick fewer or simpler walls"));
    }
    let mut parts: Vec<(Vec<P2>, Vec<Side>)> = rings
        .into_iter()
        .map(|r| {
            let sides = geom::ring_edges(&r).map(|(a, b)| (a, b, side((a, b), cut, &bounds, &edges, host, &tops, &unders))).collect();
            (r, sides)
        })
        .collect();
    // Where the dormer's roof comes out again further on (over the ridge, down the other slope), no wall picked stands by it: the
    // roof stays whole there.
    let by_wall =
        |sides: &[(P2, P2, Along)]| sides.iter().any(|(a, b, on)| matches!(on, Along::Wall(_)) && bounds.iter().any(|w| w.stands(*a, *b)));
    if parts.iter().any(|(_, sides)| by_wall(sides)) {
        parts.retain(|(_, sides)| by_wall(sides));
    }
    let (rings, sides): (Vec<_>, Vec<_>) = parts.into_iter().unzip();
    let sides = sides.into_iter().flatten().collect();
    Ok(Hole { rings, sides })
}

/// What the side of a hole from `a` to `b` lies along.
fn side(
    (a, b): (P2, P2),
    cut: &DormerCut,
    bounds: &[Bound],
    edges: &[(usize, (P2, P2))],
    host: &Roof,
    tops: &Pieces,
    unders: &Pieces,
) -> Along {
    let q = (a + b) * 0.5;
    let near = |p: &[P2]| geom::contains(p, q) || geom::ring_edges(p).any(|(c, d)| geom::dist_to_segment(q, c, d) <= ALONG);
    let along = |l: (P2, P2)| [a, b].iter().all(|p| left_of(l, *p).abs() <= ALONG);
    if let Some((_, w)) = bounds.iter().zip(&cut.walls).find(|(bound, _)| bound.has(a) && bound.has(b) && bound.has(q)) {
        return Along::Wall(w.wall);
    }
    if let Some((k, _)) = edges.iter().find(|(_, l)| along(*l)) {
        return Along::Edge(*k);
    }
    let under = unders.iter().filter(|(p, _)| near(p)).map(|(_, p)| p.at(q));
    let meets = under.flat_map(|u| tops.iter().filter(|(p, _)| near(p)).map(move |(_, p)| (u - p.at(q)).abs())).fold(f64::MAX, f64::min);
    if meets <= TOL {
        return Along::Meeting;
    }
    let on_edge = host.edges().position(|(c, d)| geom::dist_to_segment(q, c, d) <= ALONG);
    match on_edge.filter(|_| host.extrusion.is_none()) {
        Some(k) => Along::RoofEdge(k),
        None => Along::DormerEdge,
    }
}

/// Whether no side of `hole` lies along the face picked on wall `w`.
fn idle(m: &Model, w: &CutWall, hole: &Hole) -> bool {
    let bound = Bound { lines: face_lines(m, w).unwrap_or_default(), inside: 1.0 };
    !hole.sides.iter().any(|(a, b, _)| [*a, *b, (*a + *b) * 0.5].iter().all(|q| bound.has(*q)))
}

/// The roofs a cut names.
fn roofs<'a>(m: &'a Model, cut: &DormerCut) -> Result<(&'a Roof, &'a Roof), String> {
    let roof = |g: Guid, what: &str| match m.elements.get(g) {
        Some(Element::Roof(r)) => Ok(r),
        _ => Err(format!("its `{what}` {} isn't a roof", named(m, g))),
    };
    if cut.roof == cut.dormer {
        return Err("a dormer cut is of two roofs, the one to cut and the dormer's, not one roof twice".into());
    }
    Ok((roof(cut.roof, "roof")?, roof(cut.dormer, "dormer")?))
}

/// Where a hole is open, as a message for who picks its sides: none when every side is bounded.
pub fn still_open(m: &Model, cut: &DormerCut, hole: &Hole) -> Option<String> {
    let mut said: Vec<String> = Vec::new();
    for (a, b, along) in &hole.sides {
        let q = (*a + *b) * 0.5;
        let at = format!("near [{:.0}, {:.0}]", q.0, q.1);
        let s = match along {
            Along::RoofEdge(k) => {
                format!("edge {k} of {} {at} (pick that edge to cut out through it, or a wall short of it)", named(m, cut.roof))
            }
            Along::DormerEdge => format!("the edge of {} {at} (pick the dormer wall on that side)", named(m, cut.dormer)),
            _ => continue,
        };
        if !said.contains(&s) {
            said.push(s);
        }
    }
    said.truncate(4);
    (!said.is_empty()).then(|| format!("the cut is still open along {}", said.join(" and ")))
}

/// How far a line the roofs meet in may turn, by the cosine, and still be one line to pick: a curved dormer's comes in short
/// pieces.
const ONE_LINE: f64 = 0.96;

/// The lines two roofs meet in, where `dormer` runs into `roof`: what the Dormer Cut tool lights and picks. Each a run of points
/// in the model, on the main roof's top. Empty where they don't meet.
pub fn meeting_lines(m: &Model, roof: Guid, dormer: Guid) -> Vec<Vec<[f64; 3]>> {
    met_in(m, roof, dormer, DormerFace::Under)
}

/// The valleys that show, one for each of `lines` ([`meeting_lines`]): where the dormer roof's own top comes down on the main
/// roof, a roof's thickness out from where the hole ends. Empty for a line without one.
pub(crate) fn valleys(m: &Model, roof: Guid, dormer: Guid, lines: &[Vec<[f64; 3]>]) -> Vec<Vec<[f64; 3]>> {
    let ends = |l: &[[f64; 3]]| l.first().zip(l.last()).map(|(a, b)| (P2(a[0], a[1]), P2(b[0], b[1])));
    let all = met_in(m, roof, dormer, DormerFace::Top);
    lines
        .iter()
        .map(|l| {
            let Some((a, b)) = ends(l) else { return Vec::new() };
            let gap = |v: &&Vec<[f64; 3]>| {
                let (c, d) = ends(v)?;
                ((b - a).unit().dot((d - c).unit()).abs() >= ONE_LINE).then(|| ((a + b) * 0.5).dist((c + d) * 0.5))
            };
            all.iter().filter_map(|v| Some((gap(&v)?, v))).min_by(|x, y| x.0.total_cmp(&y.0)).map(|(_, v)| v.clone()).unwrap_or_default()
        })
        .collect()
}

fn met_in(m: &Model, roof: Guid, dormer: Guid, of: DormerFace) -> Vec<Vec<[f64; 3]>> {
    let cut = DormerCut { roof, dormer, ..Default::default() };
    let Ok(hole) = solve_to(m, &cut, of) else { return Vec::new() };
    let on = |a: &[P2], b: &[P2]| -> bool {
        let (Some(q), Some(r)) = (a.last(), b.first()) else { return false };
        let (Some(p), Some(s)) = (a.len().checked_sub(2).and_then(|i| a.get(i)), b.get(1)) else { return false };
        q.dist(*r) <= 0.01 && (*q - *p).unit().dot((*s - *r).unit()) >= ONE_LINE
    };
    let mut runs: Vec<Vec<P2>> = Vec::new();
    for (a, b, _) in hole.sides.iter().filter(|(_, _, along)| *along == Along::Meeting) {
        match runs.last_mut().filter(|r| on(r, &[*a, *b])) {
            Some(r) => r.push(*b),
            None => runs.push(vec![*a, *b]),
        }
    }
    // A ring may begin in the middle of a run.
    if runs.len() > 1
        && let (Some(first), Some(last)) = (runs.first(), runs.last())
        && on(last, first)
    {
        let first = runs.remove(0);
        if let Some(last) = runs.last_mut() {
            last.extend(first.into_iter().skip(1));
        }
    }
    runs.iter().map(|r| lifted(m, roof, r)).collect()
}

/// The open run `points` in plan, lifted onto roof `roof`'s top, bending where it crosses from one slope to the next. A point
/// past the roof's edge is at the height of the last one over it.
pub(crate) fn lifted(m: &Model, roof: Guid, points: &[P2]) -> Vec<[f64; 3]> {
    let Some(Element::Roof(r)) = m.elements.get(roof) else { return Vec::new() };
    let tops = m.roof_prisms(&whole(r));
    let mut out: Vec<(P2, Option<f64>)> = Vec::new();
    for (i, (a, b)) in points.iter().zip(points.iter().skip(1)).enumerate() {
        let at = bends(&tops, *a, *b);
        out.extend(at.into_iter().skip(usize::from(i > 0)).map(|t| *a + (*b - *a) * t).map(|q| (q, top_over(&tops, q))));
    }
    let mut z = out.iter().find_map(|(_, z)| *z).unwrap_or(0.0);
    out.into_iter()
        .map(|(q, over)| {
            z = over.unwrap_or(z);
            [q.0, q.1, z]
        })
        .collect()
}

/// How far along the line from `a` to `b`, 0 to 1, it goes from one of a roof's pieces to the next, with its two ends: where it
/// bends once lifted onto the roof.
fn bends(tops: &[(Vec<P2>, Plane, Plane)], a: P2, b: P2) -> Vec<f64> {
    let long = (b - a).dot(b - a);
    let mut at = vec![0.0, 1.0];
    if long > 0.0 {
        for (p, ..) in tops {
            at.extend(geom::ring_edges(p).filter_map(|(c, d)| geom::crossing(a, b, c, d)));
            // A ridge that ends on the line, at a gable.
            at.extend(p.iter().filter(|q| geom::dist_to_segment(**q, a, b) <= TOL).map(|q| (*q - a).dot(b - a) / long));
        }
    }
    at.retain(|t| (0.0..=1.0).contains(t));
    at.sort_by(f64::total_cmp);
    at.dedup_by(|x, y| (*x - *y).abs() < 1e-6);
    at
}

fn top_over(tops: &[(Vec<P2>, Plane, Plane)], q: P2) -> Option<f64> {
    let near = |p: &[P2]| geom::contains(p, q) || geom::ring_edges(p).any(|(a, b)| geom::dist_to_segment(q, a, b) <= TOL);
    tops.iter().filter(|(p, ..)| near(p)).map(|(_, _, top)| top.at(q)).min_by(f64::total_cmp)
}

/// Rings `rings` of a hole in `roof`, lifted onto its top: what a view lights when the cut is selected or being picked.
pub fn on_top(m: &Model, roof: Guid, rings: &[Vec<P2>]) -> Vec<Vec<[f64; 3]>> {
    let Some(Element::Roof(r)) = m.elements.get(roof) else { return Vec::new() };
    let tops = m.roof_prisms(&whole(r));
    // A side crossing a ridge or a hip bends there: cut where the pieces change.
    rings
        .iter()
        .map(|ring| {
            let mut out = Vec::new();
            for (a, b) in geom::ring_edges(ring) {
                let mut at = bends(&tops, a, b);
                at.pop();
                out.extend(at.into_iter().map(|t| a + (b - a) * t).filter_map(|q| Some([q.0, q.1, top_over(&tops, q)?])));
            }
            out
        })
        .collect()
}

/// The face of a picked wall as it runs in plan: the strip a view lights along it.
pub fn face_strip(m: &Model, w: &CutWall) -> Vec<P2> {
    let lines = face_lines(m, w).unwrap_or_default();
    lines.first().map(|l| l.0).into_iter().chain(lines.iter().map(|l| l.1)).collect()
}

/// The cuts that open roof `g`, by id.
pub fn cuts_of(m: &Model, g: Guid) -> Vec<Id> {
    m.rare(CATEGORY).into_iter().filter(|id| matches!(m.elements.get(*id), Some(Element::DormerCut(c)) if c.roof == g)).collect()
}

/// The line from `a` to `b` in the runs `keep` holds of: it is asked in the middle of each part `rings` divide it into.
fn runs_where<'a>(a: P2, b: P2, rings: impl Iterator<Item = &'a Vec<P2>>, keep: impl Fn(P2) -> bool) -> Vec<(P2, P2)> {
    let mut at: Vec<f64> = rings.flat_map(|r| geom::ring_edges(r)).filter_map(|(c, d)| geom::crossing(a, b, c, d)).collect();
    at.extend([0.0, 1.0]);
    at.retain(|t| (0.0..=1.0).contains(t));
    at.sort_by(f64::total_cmp);
    let point = |t: f64| a + (b - a) * t;
    at.iter()
        .zip(at.iter().skip(1))
        .filter(|(t, u)| *u - *t > 1e-9 && keep(point((*t + *u) * 0.5)))
        .map(|(t, u)| (point(*t), point(*u)))
        .collect()
}

/// `ring`, a face or the outline of roof `r`, as a plan draws it: in open runs that leave out the roof's edge where a cut runs
/// out through it. None where nothing breaks it.
pub(crate) fn broken_edge(r: &Roof, ring: &[P2]) -> Option<Vec<Vec<P2>>> {
    if r.dormer_cuts.is_empty() || r.extrusion.is_some() {
        return None;
    }
    let edges: Vec<(P2, P2)> = r.edges().collect();
    let on_edge = |q: P2| edges.iter().any(|(c, d)| geom::dist_to_segment(q, *c, *d) <= ALONG);
    let cut = |q: P2| r.dormer_cuts.iter().any(|h| geom::contains(h, q)) && on_edge(q);
    let (mut runs, mut broken): (Vec<Vec<P2>>, bool) = (Vec::new(), false);
    for (a, b) in geom::ring_edges(ring).filter(|(a, b)| a.dist(*b) > 1e-6) {
        let kept = runs_where(a, b, r.dormer_cuts.iter(), |q| !cut(q));
        broken |= kept.iter().map(|(a, b)| a.dist(*b)).sum::<f64>() < a.dist(b) - TOL;
        for (a, b) in kept {
            match runs.last_mut().filter(|run| run.last().is_some_and(|q| q.dist(a) <= 1e-6)) {
                Some(run) => run.push(b),
                None => runs.push(vec![a, b]),
            }
        }
    }
    broken.then_some(runs)
}

/// The sides of the notches in roof `g`'s edges that show in a plan: from the edge up to where the dormer's own roof is over them.
pub(crate) fn notch_sides(m: &Model, g: Guid) -> Vec<(P2, P2)> {
    let Some(Element::Roof(r)) = m.elements.get(g) else { return Vec::new() };
    if r.dormer_cuts.is_empty() || r.extrusion.is_some() {
        return Vec::new();
    }
    let edges: Vec<(P2, P2)> = r.edges().collect();
    let along = |a: P2, b: P2| edges.iter().any(|(c, d)| [a, b].iter().all(|q| geom::dist_to_segment(*q, *c, *d) <= PAST_EDGE + ALONG));
    let over: Vec<Vec<P2>> = cuts_of(m, g)
        .into_iter()
        .filter_map(|id| match m.elements.get(id) {
            Some(Element::DormerCut(c)) => m.elements.get(c.dormer),
            _ => None,
        })
        .filter_map(|e| match e {
            Element::Roof(d) => Some(m.roof_outline(d)),
            _ => None,
        })
        .collect();
    r.dormer_cuts
        .iter()
        .filter(|h| geom::ring_edges(h).any(|(a, b)| along(a, b)))
        .flat_map(|h| geom::ring_edges(h).filter(|(a, b)| !along(*a, *b)).collect::<Vec<_>>())
        .flat_map(|(a, b)| runs_where(a, b, over.iter(), |q| !over.iter().any(|o| geom::contains(o, q))))
        .filter(|(a, b)| a.dist(*b) > PAST_EDGE + ALONG)
        .collect()
}

/// The elements `ids` to copy, with the cut of each dormer whose roof and walls are all among them. A cut without its dormer
/// isn't copied: it would open the roof twice in one place.
pub(crate) fn copied_with(m: &Model, mut ids: Vec<Id>) -> Result<Vec<Id>, String> {
    let taken: BTreeSet<Guid> = ids.iter().filter_map(|id| m.elements.guid(*id)).collect();
    for id in m.rare(CATEGORY) {
        let Some(Element::DormerCut(c)) = m.elements.get(id) else { continue };
        let with_all = taken.contains(&c.dormer) && c.walls.iter().all(|w| taken.contains(&w.wall));
        match (with_all, ids.contains(&id)) {
            (true, false) => ids.push(id),
            (false, true) if ids.len() == 1 => {
                return Err(format!("dormer cut {id} is copied with its dormer: select the dormer's roof and walls too"));
            }
            (false, true) => ids.retain(|x| *x != id),
            _ => {}
        }
    }
    Ok(ids)
}

/// The holes of roof `r` for its cuts' `outlines`: joined where they touch, and carried a little past its edge where they run
/// out through it.
fn holes(r: &Roof, outlines: &[&Vec<Vec<P2>>]) -> Vec<Vec<P2>> {
    let rings: Vec<Vec<P2>> = match outlines {
        [one] => (*one).clone(),
        _ => joined(&outlines.iter().flat_map(|o| o.iter()).flat_map(|ring| walls::convex_pieces(ring)).collect::<Vec<_>>()),
    };
    if r.extrusion.is_some() {
        return rings;
    }
    let edges: Vec<(P2, P2)> = (0..r.edges().count()).filter_map(|k| edge_line(r, k)).collect();
    rings
        .into_iter()
        .map(|ring| {
            // Only a side along an edge is carried past it; a corner just touching one stays.
            let n = ring.len();
            let mut by = vec![P2::default(); n];
            for (i, (a, b)) in geom::ring_edges(&ring).enumerate() {
                let q = (a + b) * 0.5;
                let runs = |(c, d): &&(P2, P2)| [a, b, q].iter().all(|p| geom::dist_to_segment(*p, *c, *d) <= ALONG);
                if let Some((c, d)) = edges.iter().find(runs) {
                    let out = (*d - *c).unit().perp() * -PAST_EDGE;
                    for k in [i, (i + 1) % n] {
                        if let Some(v) = by.get_mut(k) {
                            *v = *v + out;
                        }
                    }
                }
            }
            ring.iter().zip(by).map(|(p, v)| micron(*p + v)).collect()
        })
        .collect()
}

/// After a command: each cut whose roofs, walls or heights it touched worked out again, and the roofs it opens told; a cut left
/// with nothing to cut refuses the command, naming what stops it. A copy whose hole can't be worked out where it stands (a dormer
/// copied off the roof) is left without its cut, and those left out are given back. `redrawn` where the command gave a roof's outline again.
pub(crate) fn keep(s: &mut Session, before: &Model, redrawn: bool) -> Result<Vec<Id>, String> {
    let m = &s.model;
    let cuts: Vec<Id> = m.rare(CATEGORY);
    let opened: Vec<Id> = m
        .rare("roof")
        .into_iter()
        .filter(|id| matches!(m.elements.get(*id), Some(Element::Roof(r)) if !r.dormer_cuts.is_empty()))
        .collect();
    if cuts.is_empty() && opened.is_empty() {
        return Ok(Vec::new());
    }
    let changed = m.changed_since(before);
    let touched: Box<dyn Fn(Guid) -> bool> = match &changed {
        Changed::All => Box::new(|_| true),
        Changed::Ids(ids) => {
            let level = ids
                .iter()
                .any(|id| [m.elements.get(*id), before.elements.get(*id)].into_iter().flatten().any(|e| matches!(e, Element::Level(_))));
            let ids: BTreeSet<Guid> = ids.iter().filter_map(|id| m.elements.guid(*id).or_else(|| before.elements.guid(*id))).collect();
            Box::new(move |g| level || ids.contains(&g))
        }
    };
    // The roofs whose holes may differ: those touched, those of a cut touched, and those of a cut gone.
    let mut hosts: BTreeSet<Guid> = opened.iter().filter_map(|id| m.elements.guid(*id)).filter(|g| touched(*g)).collect();
    for id in before.rare(CATEGORY) {
        if let Some(Element::DormerCut(c)) = before.elements.get(id)
            && !matches!(m.elements.get(id), Some(Element::DormerCut(now)) if now.roof == c.roof)
        {
            hosts.insert(c.roof);
        }
    }
    let (mut solved, mut dropped): (BTreeMap<Id, DormerCut>, Vec<Id>) = (BTreeMap::new(), Vec::new());
    for id in &cuts {
        let Some(Element::DormerCut(cut)) = m.elements.get(*id) else { continue };
        if !(touched(m.guid(*id)) || touched(cut.roof) || touched(cut.dormer) || cut.walls.iter().any(|w| touched(w.wall))) {
            continue;
        }
        hosts.insert(cut.roof);
        let mut next = cut.clone();
        // Its edges numbered again where the footprint changed, as a fascia's are.
        if let (Some(Element::Roof(old)), Some(Element::Roof(now))) = (before.elements.get(cut.roof), m.elements.get(cut.roof))
            && (old.boundary != now.boundary || old.courtyards != now.courtyards)
        {
            next.edges = cut
                .edges
                .iter()
                .flat_map(|e| {
                    crate::fascia::remap_edges(old, now, &[e.edge], redrawn).into_iter().map(|edge| CutEdge { edge, ..e.clone() })
                })
                .fold(Vec::new(), |mut all, e| {
                    if !all.iter().any(|x: &CutEdge| x.edge == e.edge) {
                        all.push(e);
                    }
                    all
                });
        }
        // Its walls' faces stay on the side of the dormer they were picked on, whichever way a wall was turned over.
        if let Some(Element::DormerCut(old)) = before.elements.get(*id)
            && old.walls.iter().any(|w| touched(w.wall))
        {
            let was: BTreeMap<Guid, (Face, Face)> =
                old.walls.iter().zip(inner_faces(before, old)).map(|(w, inner)| (w.wall, (w.face, inner))).collect();
            for (w, inner) in next.walls.iter_mut().zip(inner_faces(m, cut)) {
                if was.get(&w.wall).is_some_and(|(face, before)| *face == w.face && *before != inner) {
                    w.face = w.face.flipped();
                }
            }
        }
        match solve(m, &next) {
            Ok(hole) => {
                // An edit may not open a side that was closed. A wall deleted takes its side with it, and one a file holds open
                // already stops nothing.
                if let (Some(Element::DormerCut(old)), Some(open)) = (before.elements.get(*id), still_open(m, &next, &hole))
                    && old.walls.len() == next.walls.len()
                    && solve(before, old).is_ok_and(|was| still_open(before, old, &was).is_none())
                {
                    return Err(format!(
                        "this would leave dormer cut {} open on a side no wall or roof line closes: {open}. Change the dormer's walls and \
                         both roofs so they still meet, or edit or delete the cut first",
                        m.shown(m.guid(*id))
                    ));
                }
                next.outline = hole.rings;
            }
            Err(why) => match before.elements.get(*id) {
                None => {
                    dropped.push(*id);
                    continue;
                }
                // One a file holds that couldn't be worked out before either stops nothing else.
                Some(Element::DormerCut(old)) if solve(before, old).is_err() => continue,
                _ => {
                    return Err(format!(
                        "this would break dormer cut {}: {why}. Edit or delete the cut first, then make the change",
                        m.shown(m.guid(*id))
                    ));
                }
            },
        }
        if next != *cut {
            solved.insert(*id, next);
        }
    }
    if !(solved.is_empty() && dropped.is_empty()) {
        let m = s.model_mut();
        for id in &dropped {
            m.elements.remove(*id);
        }
        for (id, cut) in solved {
            m.elements.insert(id, Element::DormerCut(cut));
        }
    }
    for g in hosts {
        let m = &s.model;
        let Some(Element::Roof(r)) = m.elements.get(g) else { continue };
        let outlines: Vec<&Vec<Vec<P2>>> = cuts_of(m, g)
            .into_iter()
            .filter_map(|id| match m.elements.get(id) {
                Some(Element::DormerCut(c)) => Some(&c.outline),
                _ => None,
            })
            .collect();
        let now = holes(r, &outlines);
        if now != r.dormer_cuts
            && let Some(Element::Roof(r)) = s.model_mut().elements.get_mut(g)
        {
            r.dormer_cuts = now;
        }
    }
    Ok(dropped)
}

/// Why cut `c` can't be, if it can't.
pub(crate) fn check(m: &Model, who: &str, c: &DormerCut) -> Result<(), String> {
    let (host, _) = roofs(m, c).map_err(|e| format!("{who}: {e}"))?;
    if c.walls.is_empty() {
        return Err(format!("{who}: a dormer cut stops at one wall or more; without one it would run out under the dormer's overhangs"));
    }
    if c.walls.len() > MAX_WALLS {
        return Err(format!("{who}: {} walls, more than {MAX_WALLS}", c.walls.len()));
    }
    let mut seen = BTreeSet::new();
    for w in &c.walls {
        if m.wall(w.wall).is_none() {
            return Err(format!("{who}: {} isn't a wall", named(m, w.wall)));
        }
        if !seen.insert(w.wall) {
            return Err(format!("{who}: {} is picked twice; a cut stops at one face of a wall", named(m, w.wall)));
        }
        if w.face == Face::Centre {
            return Err(format!("{who}: a cut stops at a side of a wall, its finish or its core, not its centre line"));
        }
        if !(w.offset.is_finite() && w.offset.abs() <= MAX_OFFSET) {
            return Err(format!("{who}: the offset past a wall's face is within {MAX_OFFSET} mm either way, not {}", w.offset));
        }
    }
    let n = if host.extrusion.is_some() { 0 } else { host.edges().count() };
    let mut seen = BTreeSet::new();
    for e in &c.edges {
        if e.edge >= n {
            return Err(format!("{who}: edge {} isn't one of the {n} edges of {}", e.edge, named(m, c.roof)));
        }
        if !seen.insert(e.edge) {
            return Err(format!("{who}: edge {} is picked twice", e.edge));
        }
        if !(e.offset.is_finite() && (0.0..=MAX_OFFSET).contains(&e.offset)) {
            return Err(format!("{who}: a cut stops 0 to {MAX_OFFSET} mm short of a roof's edge, not {}", e.offset));
        }
    }
    check_rings(who, &c.outline)
}

/// Why a hole's rings can't be, if they can't: a file's may hold anything.
pub(crate) fn check_rings(who: &str, rings: &[Vec<P2>]) -> Result<(), String> {
    // A roof's hold every one of its cuts'.
    if rings.len() > crate::model::MAX_ROOF_POINTS || rings.iter().map(Vec::len).sum::<usize>() > crate::model::MAX_POINTS {
        return Err(format!("{who}: its dormer cuts have too many parts or corners"));
    }
    for r in rings {
        crate::model::boundary(&format!("{who} dormer cut"), r)?;
    }
    Ok(())
}

/// What `elements` says of a cut beside its fields.
pub(crate) fn said(c: &DormerCut) -> Vec<(&'static str, Value)> {
    vec![("area_m2", json!(crate::commands::m2(c.outline.iter().map(|r| geom::area(r).abs()).sum())))]
}

/// The side of each wall of `cut` that faces into it, as the finish face there.
pub fn inner_faces(m: &Model, cut: &DormerCut) -> Vec<Face> {
    let Ok((host, dormer)) = roofs(m, cut) else { return vec![Face::InteriorFinish; cut.walls.len()] };
    let (tops, unders) = surfaces(m, host, dormer, DormerFace::Under);
    let mut region = Vec::new();
    for (ring, under) in &unders {
        for (piece, top) in &tops {
            region.extend(walls::split(ring.clone(), piece).0.map(|b| geom::clip(&b, |q| under.at(q) - top.at(q))).filter(|p| big(p)));
        }
    }
    match bounds(m, cut, &region) {
        // The exterior side is the wall's left.
        Ok(b) => b.iter().map(|b| if b.inside > 0.0 { Face::ExteriorFinish } else { Face::InteriorFinish }).collect(),
        Err(_) => vec![Face::InteriorFinish; cut.walls.len()],
    }
}

/// `dormer_cut`: a main roof opened under a dormer's roof, inside its walls; with `id`, an existing cut picked again.
pub(crate) fn command(s: &mut Session, p: &Value) -> Result<Value, String> {
    let c = "dormer_cut";
    only(c, p, &["id", "roof", "dormer", "walls", "edges", "join"])?;
    let m = &s.model;
    let id = id_opt(c, p, "id")?.map(|g| element_id(c, m, &json!(g))).transpose()?;
    let old = match id.map(|id| (id, m.elements.get(id))) {
        None => None,
        Some((_, Some(Element::DormerCut(d)))) => Some(d.clone()),
        Some((id, _)) => return Err(bad(c, format!("{id} isn't a dormer cut"))),
    };
    let roof = |key: &str, was: Option<Guid>| -> Result<Guid, String> {
        match (p.get(key).filter(|v| !v.is_null()), was) {
            (None, Some(g)) => Ok(g),
            (None, None) => Err(bad(c, format!("`{key}` is required: the main roof is `roof`, the dormer's own `dormer`"))),
            (Some(v), _) => {
                let id = element_id(c, m, v)?;
                match m.elements.get(id) {
                    Some(Element::Roof(_)) => Ok(m.guid(id)),
                    e => Err(bad(c, format!("`{key}`: {} {id} isn't a roof", e.map_or("nothing", Element::category)))),
                }
            }
        }
    };
    let mut cut = DormerCut {
        roof: roof("roof", old.as_ref().map(|o| o.roof))?,
        dormer: roof("dormer", old.as_ref().map(|o| o.dormer))?,
        ..old.clone().unwrap_or_default()
    };
    let (host, over) = roofs(m, &cut).map_err(|e| bad(c, e))?;
    let around = m.roof_outline(&whole(over));
    if m.roof_outline(&whole(host)).iter().all(|q| geom::contains(&around, *q)) {
        return Err(bad(
            c,
            format!(
                "{} lies wholly under {}, so the two look the wrong way round: `roof` is the main roof, the one cut, and `dormer` the \
                 dormer's own",
                named(m, cut.roof),
                named(m, cut.dormer)
            ),
        ));
    }
    if let Some(list) = p.get("walls").filter(|v| !v.is_null()) {
        let shape = "`walls` is a list of {wall: id, face?: inside | outside | exterior-finish | interior-finish | exterior-core | \
                     interior-core, core?: true, offset?: mm} or wall ids";
        let list = list.as_array().filter(|l| l.len() <= MAX_WALLS).ok_or_else(|| bad(c, shape))?;
        // Which side faces in is found once every wall is known.
        let mut sides = Vec::new();
        cut.walls = Vec::new();
        for v in list {
            let (wall, face, core, offset) = match v {
                Value::Object(o) => {
                    only(c, v, &["wall", "face", "core", "offset"])?;
                    let face = match o.get("face") {
                        None | Some(Value::Null) => "inside",
                        Some(f) => f.as_str().ok_or_else(|| bad(c, shape))?,
                    };
                    let offset = match o.get("offset") {
                        None | Some(Value::Null) => 0.0,
                        Some(x) => x.as_f64().ok_or_else(|| bad(c, "a wall's `offset` is a number in mm"))?,
                    };
                    (o.get("wall").unwrap_or(&Value::Null), face, flag(c, v, "core")?, offset)
                }
                v => (v, "inside", false, 0.0),
            };
            let id = element_id(c, m, wall)?;
            if m.wall(id).is_none() {
                return Err(bad(c, format!("`walls`: {} {id} isn't a wall", m.elements.get(id).map_or("nothing", Element::category))));
            }
            let named = Face::parse(face).filter(|f| *f != Face::Centre);
            if named.is_none() && !matches!(face, "inside" | "outside") {
                return Err(bad(c, shape));
            }
            sides.push((named, face == "outside", core));
            cut.walls.push(CutWall { wall: m.guid(id), face: named.unwrap_or(Face::InteriorFinish), offset });
        }
        let inner = inner_faces(m, &cut);
        for ((w, (named, outside, core)), inner) in cut.walls.iter_mut().zip(sides).zip(inner) {
            let face = named.unwrap_or(if outside { inner.flipped() } else { inner });
            w.face = if core { face.with_core(true) } else { face };
        }
    }
    if let Some(list) = p.get("edges").filter(|v| !v.is_null()) {
        let shape = "`edges` is a list of the main roof's edges, by number or {edge, offset?: mm short of it}";
        cut.edges = list
            .as_array()
            .filter(|l| l.len() <= crate::model::MAX_ROOF_POINTS)
            .ok_or_else(|| bad(c, shape))?
            .iter()
            .map(|v| match v {
                Value::Number(n) => n.as_u64().and_then(|n| usize::try_from(n).ok()).map(|edge| CutEdge { edge, offset: 0.0 }),
                v => serde_json::from_value(v.clone()).ok(),
            })
            .collect::<Option<Vec<_>>>()
            .ok_or_else(|| bad(c, shape))?;
    }
    check(m, "the cut", &DormerCut { outline: Vec::new(), ..cut.clone() }).map_err(|e| bad(c, e))?;
    let hole = solve(m, &cut).map_err(|e| bad(c, e))?;
    if let Some(open) = still_open(m, &cut, &hole) {
        return Err(bad(c, open));
    }
    if let Some(e) = cut.edges.iter().find(|e| !hole.sides.iter().any(|(_, _, a)| *a == Along::Edge(e.edge))) {
        return Err(bad(
            c,
            format!("the hole doesn't reach edge {} of {}: leave it out, or take out the wall short of it", e.edge, named(m, cut.roof)),
        ));
    }
    if let Some(w) = cut.walls.iter().find(|w| idle(m, w, &hole)) {
        return Err(bad(c, format!("the hole doesn't reach {}: leave it out of the cut", named(m, w.wall))));
    }
    let walls = |x: &DormerCut| x.walls.iter().map(|w| w.wall).collect::<BTreeSet<Guid>>();
    let same = |x: &DormerCut| x.dormer == cut.dormer && walls(x) == walls(&cut);
    let twin = cuts_of(m, cut.roof)
        .into_iter()
        .find(|other| Some(*other) != id && matches!(m.elements.get(*other), Some(Element::DormerCut(x)) if same(x)));
    if let Some(other) = twin {
        return Err(bad(c, format!("dormer cut {other} already cuts these roofs at these walls: change it by its `id`, or delete it")));
    }
    cut.outline = hole.rings;
    // The dormer's roof runs into the main roof, so it ends where the two meet.
    let join = match p.get("join") {
        None | Some(Value::Null) => true,
        _ => flag(c, p, "join")?,
    };
    let joins = join
        && matches!(m.elements.get(cut.dormer), Some(Element::Roof(d)) if d.join.is_none())
        && matches!(m.elements.get(cut.roof), Some(Element::Roof(h)) if h.join.is_none())
        && !m.lookup().referrers(&cut.dormer).any(|r| matches!(m.elements.get(r), Some(Element::Roof(o)) if o.join == Some(cut.dormer)));
    let area = said(&cut);
    let (dormer, roof) = (cut.dormer, cut.roof);
    let m = s.model_mut();
    if joins && let Some(Element::Roof(d)) = m.elements.get_mut(dormer) {
        d.join = Some(roof);
    }
    let id = match id {
        Some(id) => {
            m.elements.insert(id, Element::DormerCut(cut));
            id
        }
        None => m.insert(Element::DormerCut(cut)),
    };
    let mut out = json!({"id": id, "joined": joins});
    for (k, v) in area {
        out[k] = v;
    }
    Ok(out)
}
