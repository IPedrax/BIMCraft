//! Curbs (kerbs): elements of their own category, each a run whose section is a curb's
//! ([the site](../../../../docs/areas/site.md#curbs)). Drawn free as a beam is, or placed along the edges of a host's
//! outline and of the holes in it (a floor's, a hardscape's, a toposolid's): off the host and against its edge, its top the host's top there
//! raised by its type's Vertical Offset. Along edges beside each other it is one curb with one line ([`CurbLine`]), its
//! section swept along it and mitred at each bend ([`Swept`]), and it follows its host's edges ([`follow`]).

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Value, json};

use crate::commands::{absent, bad, element_id, flag, only, type_param};
use crate::engine::Session;
use crate::geom::{self, P2};
use crate::ids::Guid;
use crate::model::{CurbLine, Element, Id, Justify, MAX_COORD, MAX_POINTS, MAX_SLOPE, Model, Run, RunType, TOL};
use crate::site::pieces::Top;
use crate::view3d::P3;

/// The most edges of one outline curbs are placed along at once, and the most pieces one edge's curb is in.
const MAX_EDGES: usize = 2_000;
const MAX_PIECES: usize = 200;
/// The most pairs of holes, those there were with those there are, that are held to each other.
const MAX_PAIRS: usize = 250_000;
/// One and the cosine of the sharpest turn two stretches meet in a mitre at: past it (about 143 degrees) each ends square.
const SHARP: f64 = 0.2;
/// How far past its end the point a neighbour runs to is held, mm: only its direction counts.
const PAST: f64 = 1000.0;
/// The most degrees a curve's facets turn, one to the next.
const FACET: f64 = 30.0;

/// A host's edges, the level it is on and that level's height, and its top in pieces.
struct Host {
    /// Its outline, counter-clockwise, then its holes, clockwise: the host is to the left of each edge, a curb to the right.
    loops: Vec<Vec<P2>>,
    level: Guid,
    base: f64,
    top: Top,
}

fn host(c: &str, m: &Model, id: Id) -> Result<Host, String> {
    let (level, top) = match m.elements.get(id) {
        Some(Element::Floor(f)) => (f.level, Top::new(m.floor_faces(f).into())),
        Some(Element::Toposolid(t)) => (t.level, crate::site::topo::top(m, t)),
        Some(e) => {
            return Err(bad(c, format!("{id} is a {}: curbs stand along a floor's, a hardscape's or a toposolid's outline", e.category())));
        }
        None => return Err(bad(c, format!("no element {id}"))),
    };
    let loops: Vec<Vec<P2>> = m.elements.get(id).map(|e| loops(e).map(counted).collect()).unwrap_or_default();
    if loops.is_empty() {
        return Err(bad(c, format!("{id} has no outline to put curbs along")));
    }
    Ok(Host { loops, level, base: m.elevation(level), top })
}

/// The loops a curb's host has edges in, as they are held, each with whether it is held the other way round from how its edges
/// are counted ([`counted`]): its outline, then the holes in it. None for an element no curb stands along.
fn loops(e: &Element) -> impl Iterator<Item = (&[P2], bool)> {
    let holes = match e {
        Element::Floor(f) => f.openings.as_slice(),
        Element::Toposolid(t) => t.openings.as_slice(),
        _ => &[],
    };
    let holes = holes.iter().map(Vec::as_slice).filter(|r| r.len() >= 3).map(|r| (r, geom::area(r) > 0.0));
    let outline = outline(e);
    let holes = outline.is_some().then_some(holes).into_iter().flatten();
    outline.map(|r| (r, geom::area(r) < 0.0)).into_iter().chain(holes)
}

/// A loop as `curb` counts its edges: an outline counter-clockwise, a hole clockwise.
fn counted((ring, turned): (&[P2], bool)) -> Vec<P2> {
    if turned { ring.iter().rev().copied().collect() } else { ring.to_vec() }
}

/// Each of `loops` with the number of its first edge: edges are counted on from one to the next.
fn numbered(loops: &[Vec<P2>]) -> impl Iterator<Item = (usize, &Vec<P2>)> {
    loops.iter().scan(0, |at, ring| {
        let first = *at;
        *at += ring.len();
        Some((first, ring))
    })
}

/// Edge `i` of `loops`: the number of its loop's first edge, that loop, and its place in it.
fn place_of(loops: &[Vec<P2>], i: usize) -> Option<(usize, &Vec<P2>, usize)> {
    numbered(loops).find(|(first, ring)| i < first + ring.len()).map(|(first, ring)| (first, ring, i - first))
}

/// The ends of edge `i` of `loops`.
fn ends_of(loops: &[Vec<P2>], i: usize) -> Option<(P2, P2)> {
    let (_, ring, k) = place_of(loops, i)?;
    Some((*ring.get(k)?, *ring.get((k + 1) % ring.len())?))
}

impl Host {
    /// How many edges it has.
    fn edges(&self) -> usize {
        self.loops.iter().map(Vec::len).sum()
    }

    /// How high its top is at `q`, a point of its outline: of the piece `q` is in or on, the highest where pieces meet.
    fn height(&self, q: P2) -> Option<f64> {
        let near = |ring: &[P2]| geom::contains(ring, q) || geom::ring_edges(ring).any(|(a, b)| geom::dist_to_segment(q, a, b) <= TOL);
        self.top
            .near(&[q.0 - TOL, q.1 - TOL, q.0 + TOL, q.1 + TOL])
            .filter(|(_, (ring, _))| near(ring))
            .map(|(_, (_, plane))| plane.at(q))
            .fold(None, |best: Option<f64>, z| Some(best.map_or(z, |b| b.max(z))))
    }

    /// Where along edge a–b (0 to 1) its top may change slope: where the edge meets an edge of a piece of the top.
    fn breaks(&self, a: P2, b: P2) -> Vec<f64> {
        let along = b - a;
        let len2 = along.dot(along);
        let mut out = vec![0.0, 1.0];
        if len2 <= 0.0 {
            return out;
        }
        let beside = [a.0.min(b.0) - TOL, a.1.min(b.1) - TOL, a.0.max(b.0) + TOL, a.1.max(b.1) + TOL];
        for (_, (ring, _)) in self.top.near(&beside) {
            for q in ring {
                let t = (*q - a).dot(along) / len2;
                if t > 0.0 && t < 1.0 && q.dist(a + along * t) <= TOL {
                    out.push(t);
                }
            }
        }
        out.sort_by(f64::total_cmp);
        out.dedup_by(|x, y| (*x - *y).abs() * len2.sqrt() <= 1.0);
        out
    }
}

/// The straight curbs of `m` drawn free, each with its type's width: those of a project from before curbs held their host, and
/// those drawn by hand, which may lie along an edge ([`along`]).
fn loose(m: &Model) -> Vec<(Id, &Run, f64)> {
    let types = m.types.runs.get("curb");
    m.elements
        .iter()
        .filter_map(|(id, e)| match e {
            Element::Curb(r) if r.curb.is_none() => Some((*id, r, types.and_then(|t| t.get(&r.type_name)).map_or(0.0, |t| t.width))),
            _ => None,
        })
        .collect()
}

/// Those of `loose` that lie along edge a–b of an outline, on its outer side or on it: both ends within their width of it.
fn along(loose: &[(Id, &Run, f64)], a: P2, b: P2) -> Vec<Id> {
    let way = b - a;
    let len = way.0.hypot(way.1);
    if len <= TOL {
        return Vec::new();
    }
    let lies = |r: &Run, width: f64| {
        let near = |q: P2| geom::dist_to_segment(q, a, b) <= width + 1.0;
        let parallel = ((r.end - r.start).cross(way) / len).abs() <= 1.0 + r.start.dist(r.end) * 1e-3;
        near(r.start) && near(r.end) && parallel
    };
    loose.iter().filter(|(_, r, width)| lies(r, *width)).map(|(id, ..)| *id).collect()
}

/// What stands on one edge of a host: the curb it belongs to (none yet for one being placed), its type, which side of the
/// edge it is on, and what it may be one with: edges side by side with the same type, side and `one` are one curb.
#[derive(Clone, Debug, PartialEq)]
struct Mark {
    owner: Option<Id>,
    type_name: String,
    flip: bool,
    one: Id,
}

impl Mark {
    fn goes_on(&self, next: &Mark) -> bool {
        (self.type_name.as_str(), self.flip, self.one) == (next.type_name.as_str(), next.flip, next.one)
    }
}

/// The curbs on host `guid`, by id.
fn hosted(m: &Model, guid: Guid) -> Vec<(Id, &Run, &CurbLine)> {
    m.elements
        .iter()
        .filter_map(|(id, e)| match e {
            Element::Curb(r) => r.curb.as_deref().filter(|l| l.host == Some(guid)).map(|l| (*id, r, l)),
            _ => None,
        })
        .collect()
}

/// The runs of edges beside each other that are one curb each, in order round the outline, each with whether it goes all the
/// way round; first the one with the outline's first edge.
fn chains(marks: &[Option<Mark>]) -> Vec<(Vec<usize>, bool)> {
    let n = marks.len();
    let at = |i: usize| marks.get(i % n.max(1)).and_then(Option::as_ref);
    let joined = |i: usize| matches!((at(i + n - 1), at(i)), (Some(a), Some(b)) if a.goes_on(b));
    if n == 0 {
        return Vec::new();
    }
    let Some(first) = (0..n).find(|i| !joined(*i)) else { return vec![((0..n).collect(), true)] };
    let mut out: Vec<(Vec<usize>, bool)> = Vec::new();
    for i in (first..first + n).filter(|i| at(*i).is_some()) {
        match out.last_mut() {
            Some((chain, _)) if i > first && joined(i) => chain.push(i % n),
            _ => out.push((vec![i % n], false)),
        }
    }
    out.sort_by_key(|(chain, _)| chain.iter().min().copied());
    out
}

/// An edge of an outline as a curb runs along it: its ends, the way it goes and the side the curb is on.
#[derive(Clone, Copy)]
struct Face {
    a: P2,
    b: P2,
    way: P2,
    out: P2,
}

impl Face {
    fn of(a: P2, b: P2) -> Option<Face> {
        let way = (b - a).unit();
        (a.dist(b) > TOL).then_some(Face { a, b, way, out: way.perp() * -1.0 })
    }
}

/// Where the line `reach` out from face `p` ends and that from face `n`, after it, starts: one point, on the line halving the
/// corner between them, or, where the corner is too sharp to reach one ([`SHARP`]), each square at its own end.
fn joint(p: &Face, n: &Face, reach: f64) -> (P2, P2) {
    let plain = (p.b + p.out * reach, n.a + n.out * reach);
    let k = 1.0 + p.out.dot(n.out);
    if k < SHARP {
        return plain;
    }
    if p.b.dist(n.a) <= TOL {
        let at = p.b + (p.out + n.out) * (reach / k);
        return (at, at);
    }
    // The faces between them were narrower than the curb takes in there, and are gone: where the two lines meet.
    let middle = (plain.0 + plain.1) * 0.5;
    let cross = p.way.cross(n.way);
    let meet = if cross.abs() < 0.05 { middle } else { plain.0 + p.way * ((plain.1 - plain.0).cross(n.way) / cross) };
    let at = if meet.dist(middle) > 4.0 * reach.abs() + p.b.dist(n.a) { middle } else { meet };
    (at, at)
}

/// A curb's line along a host's edges: its points, each with the height of its top over the host's level; whether it closes;
/// and the points its neighbours of another type run from and to ([`CurbLine::before`]).
struct Laid {
    points: Vec<P3>,
    closed: bool,
    ends: [Option<P2>; 2],
}

/// A curb `reach`, half its width, out from the edge and `lift` over the top, along `chain`'s edges of `ring`, one of `h`'s
/// loops; one line, its corners where the edges' own lines meet, its heights the top's wherever that changes slope.
/// `beside`: whether another curb stands on the edge before the first and on that after the last. None without a top there.
fn laid(
    h: &Host,
    ring: &[P2],
    (chain, closed): (&[usize], bool),
    (reach, lift): (f64, f64),
    beside: [bool; 2],
) -> Result<Option<Laid>, String> {
    let n = ring.len().max(1);
    let face = |i: usize| Face::of(*ring.get(i % n)?, *ring.get((i + 1) % n)?);
    let mut faces: Vec<Face> = chain.iter().filter_map(|i| face(*i)).collect();
    let (Some(first), Some(last)) = (chain.first(), chain.last()) else { return Ok(None) };
    let beside = [beside.first() == Some(&true), beside.last() == Some(&true)];
    let before = if beside[0] { face(first + n - 1) } else { None };
    let after = if beside[1] { face(last + 1) } else { None };
    // Where the line along each face starts and ends. A face the corners either side of it leave nothing of (a curve's
    // facets inside a bend tighter than the curb) is left out, and its neighbours meet instead.
    let spans = loop {
        let k = faces.len();
        let mut spans: Vec<(P2, P2)> = Vec::with_capacity(k);
        for (i, f) in faces.iter().enumerate() {
            let prev = if i > 0 {
                faces.get(i - 1)
            } else if closed {
                faces.last()
            } else {
                before.as_ref()
            };
            let next = if i + 1 < k {
                faces.get(i + 1)
            } else if closed {
                faces.first()
            } else {
                after.as_ref()
            };
            let start = prev.map_or(f.a + f.out * reach, |p| joint(p, f, reach).1);
            let end = next.map_or(f.b + f.out * reach, |x| joint(f, x, reach).0);
            spans.push((start, end));
        }
        let least = if closed { 3 } else { 1 };
        let gone = faces
            .iter()
            .zip(&spans)
            .map(|(f, (a, b))| (*b - *a).dot(f.way))
            .enumerate()
            .filter(|(_, along)| *along <= TOL)
            .min_by(|x, y| x.1.total_cmp(&y.1));
        match gone {
            Some((i, _)) if k > least => {
                faces.remove(i);
            }
            // Nothing is left of a hole once the curb stands all round inside it.
            Some(_) if closed => return Err("a hole is too small for a curb of that width round it".into()),
            _ => break spans,
        }
    };
    let mut points: Vec<P3> = Vec::new();
    let mut put = |at: P2, z: Option<f64>| {
        let Some(z) = z else { return };
        let at = geom::micron(at);
        if points.last().is_none_or(|p| P2(p[0], p[1]).dist(at) > TOL) {
            points.push([at.0, at.1, ((z - h.base + lift) * 1e3).round() / 1e3]);
        }
    };
    for (f, (start, end)) in faces.iter().zip(&spans) {
        let breaks = h.breaks(f.a, f.b);
        if breaks.len() > MAX_PIECES {
            return Err(format!("the top has {} slopes along one edge: more than {MAX_PIECES} pieces of curb", breaks.len() - 1));
        }
        put(*start, h.height(f.a));
        for t in breaks.iter().filter(|t| **t > 0.0 && **t < 1.0) {
            let on = f.a + (f.b - f.a) * *t;
            let at = on + f.out * reach;
            if (at - *start).dot(f.way) > TOL && (*end - at).dot(f.way) > TOL {
                put(at, h.height(on));
            }
        }
        put(*end, h.height(f.b));
    }
    if closed && points.len() > 1 && points.first().zip(points.last()).is_some_and(|(a, b)| P2(a[0], a[1]).dist(P2(b[0], b[1])) <= TOL) {
        points.pop();
    }
    let points = straightened(points);
    if points.len() < if closed { 3 } else { 2 } {
        return Ok(None);
    }
    if points.len() > MAX_POINTS {
        return Err(format!("a curb there would have more than {MAX_POINTS} points"));
    }
    // A neighbour the corner is too sharp to meet cuts nothing off it.
    let met = |other: Option<Face>, own: Option<&Face>| other.zip(own).filter(|(o, f)| 1.0 + o.out.dot(f.out) >= SHARP).map(|(o, _)| o.way);
    let ends = [
        met(before, faces.first()).zip(points.first()).map(|(way, p)| geom::micron(P2(p[0], p[1]) - way * PAST)),
        met(after, faces.last()).zip(points.last()).map(|(way, p)| geom::micron(P2(p[0], p[1]) + way * PAST)),
    ];
    Ok(Some(Laid { points, closed, ends }))
}

/// `points` without those the line runs straight through, in plan and in height.
fn straightened(points: Vec<P3>) -> Vec<P3> {
    let mut out: Vec<P3> = Vec::with_capacity(points.len());
    // Left out since the last kept: each must stay on the line that takes their place.
    let mut skipped: Vec<P3> = Vec::new();
    for (i, p) in points.iter().enumerate() {
        let Some(from) = out.last().copied() else {
            out.push(*p);
            continue;
        };
        let Some(next) = points.get(i + 1) else {
            out.push(*p);
            break;
        };
        skipped.push(*p);
        let way = P2(next[0] - from[0], next[1] - from[1]);
        let whole = way.length();
        let on = |q: &P3| {
            let d = P2(q[0] - from[0], q[1] - from[1]);
            let t = d.dot(way) / (whole * whole);
            whole > TOL
                && (d.cross(way) / whole).abs() <= 0.01
                && (0.0..=1.0).contains(&t)
                && (from[2] + (next[2] - from[2]) * t - q[2]).abs() <= 0.5
        };
        if skipped.len() > MAX_PIECES || !skipped.iter().all(on) {
            out.push(*p);
            skipped.clear();
        }
    }
    out
}

/// A curb as it should stand on its host: the curb it is, none for a new one, and its run.
struct Placed {
    id: Option<Id>,
    run: Run,
}

/// The curbs `marks` ask for on host `guid`'s edges: one for each run of edges, the curb of the lowest id among those that
/// stood there, its values kept. Edges with no top to stand a curb at get none.
fn arranged(m: &Model, guid: Guid, h: &Host, marks: &[Option<Mark>]) -> Result<Vec<Placed>, String> {
    let unhosted = loose(m);
    let mut used: BTreeSet<Id> = BTreeSet::new();
    let mut out = Vec::new();
    // Loop by loop, the edges of each counted from its own first.
    let of_loops = numbered(&h.loops).flat_map(|(from, ring)| {
        let marks = marks.get(from..from + ring.len()).unwrap_or_default();
        chains(marks).into_iter().map(move |(chain, closed)| (from, ring, marks, chain, closed))
    });
    for (from, ring, marks, chain, closed) in of_loops {
        let n = ring.len();
        let of_chain = || chain.iter().filter_map(|i| marks.get(*i)?.as_ref());
        let (Some(mark), Some(first), Some(last)) = (of_chain().next(), chain.first(), chain.last()) else { continue };
        let Some(t) = m.types.runs.get("curb").and_then(|x| x.get(&mark.type_name)) else { continue };
        let beside = |i: usize| {
            !closed && {
                let i = i % n;
                marks.get(i).is_some_and(Option::is_some)
                    || ring.get(i).zip(ring.get((i + 1) % n)).is_some_and(|(a, b)| !along(&unhosted, *a, *b).is_empty())
            }
        };
        let Some(line) = laid(h, ring, (&chain, closed), (t.width / 2.0, t.lift), [beside(first + n - 1), beside(last + 1)])? else {
            continue;
        };
        let id = of_chain().filter_map(|x| x.owner).filter(|id| !used.contains(id)).min();
        used.extend(id);
        let kept = of_chain().filter_map(|x| x.owner).min().and_then(|id| m.elements.get(id)?.run());
        let mut run = kept.cloned().unwrap_or_else(|| blank(&mark.type_name, h.level));
        (run.level, run.type_name, run.justify, run.imported) = (h.level, mark.type_name.clone(), Justify::Top, None);
        let [before, after] = line.ends;
        set_points(&mut run, &line.points);
        run.curb = Some(Box::new(CurbLine {
            bends: bends_of(&line.points),
            closed: line.closed,
            flip: mark.flip,
            host: Some(guid),
            edges: chain.iter().map(|i| from + i).collect(),
            before,
            after,
        }));
        out.push(Placed { id, run });
    }
    Ok(out)
}

/// A curb of `type_name` on `level` with nothing said of it yet.
fn blank(type_name: &str, level: Guid) -> Run {
    Run {
        imported: None,
        curb: None,
        type_name: type_name.to_string(),
        level,
        start: P2(0.0, 0.0),
        end: P2(0.0, 0.0),
        offset: 0.0,
        end_offset: None,
        start_extension: 0.0,
        end_extension: 0.0,
        justify: Justify::Top,
        join: true,
        system: String::new(),
        size: None,
        roll: 0.0,
        slope_arrow: true,
        follow: None,
        drip: None,
        params: Default::default(),
        compositions: Vec::new(),
        segment: None,
        curve: Default::default(),
    }
}

/// `run`'s ends and heights those of `points`, each with its height over the run's level.
fn set_points(run: &mut Run, points: &[P3]) {
    if let (Some(a), Some(b)) = (points.first(), points.last()) {
        (run.start, run.end, run.offset) = (P2(a[0], a[1]), P2(b[0], b[1]), a[2]);
        run.end_offset = ((b[2] - a[2]).abs() > 0.01).then_some(b[2]);
    }
}

/// The points between the ends of a line, their heights from its start's ([`CurbLine::bends`]).
fn bends_of(points: &[P3]) -> Vec<P3> {
    let from = points.first().map_or(0.0, |p| p[2]);
    let inner = points.get(1..points.len().saturating_sub(1)).unwrap_or_default();
    inner.iter().map(|p| [p[0], p[1], p[2] - from]).collect()
}

/// The points curb `r`'s line runs through, each with its height over the curb's level: its start, its bends and its end.
pub fn points(r: &Run) -> Vec<P3> {
    let bends = r.curb.as_ref().map_or(&[][..], |l| &l.bends);
    let mut out = Vec::with_capacity(bends.len() + 2);
    out.push([r.start.0, r.start.1, r.offset]);
    out.extend(bends.iter().map(|p| [p[0], p[1], p[2] + r.offset]));
    out.push([r.end.0, r.end.1, r.end_offset.unwrap_or(r.offset)]);
    out
}

/// Whether two curbs stand in the same place, to a hundredth of a millimetre.
fn same_place(a: &Run, b: &Run) -> bool {
    let (p, q) = (points(a), points(b));
    let line = |r: &Run| r.curb.as_ref().map(|l| (l.closed, l.before, l.after)).unwrap_or_default();
    let near = |x: Option<P2>, y: Option<P2>| match (x, y) {
        (Some(x), Some(y)) => x.dist(y) <= 0.01,
        (x, y) => x == y,
    };
    let ((ca, a0, a1), (cb, b0, b1)) = (line(a), line(b));
    (a.level, a.justify, ca) == (b.level, b.justify, cb)
        && near(a0, b0)
        && near(a1, b1)
        && p.len() == q.len()
        && p.iter().zip(&q).all(|(x, y)| x.iter().zip(y).all(|(s, t)| (s - t).abs() <= 0.01))
}

/// Puts `placed` in the model: the curbs that aren't as they should stand changed, the new ones made, and those of `owners`
/// that got no edges deleted. Gives the curbs placed, in order, and the ones deleted.
fn place(s: &mut Session, owners: &BTreeSet<Id>, placed: Vec<Placed>) -> Result<(Vec<Id>, Vec<Id>), String> {
    let kept: BTreeSet<Id> = placed.iter().filter_map(|p| p.id).collect();
    let gone: Vec<Id> = owners.iter().copied().filter(|id| !kept.contains(id)).collect();
    let mut ids = Vec::with_capacity(placed.len());
    for Placed { id, run } in placed {
        match id {
            Some(id) => {
                let old = s.model.elements.get(id).and_then(Element::run);
                let edges = |r: &Run| r.curb.as_ref().map(|l| (l.edges.clone(), l.flip, l.host));
                if old.is_none_or(|o| !same_place(o, &run) || o.type_name != run.type_name || edges(o) != edges(&run))
                    && let Some(r) = s.model_mut().elements.get_mut(id).and_then(Element::run_mut)
                {
                    *r = run;
                }
                ids.push(id);
            }
            None => ids.extend(Element::of_run("curb", run).map(|e| s.model_mut().insert(e))),
        }
    }
    if !gone.is_empty() {
        crate::commands::delete_ids(s, &gone)?;
    }
    Ok((ids, gone))
}

/// The `curb` command.
pub fn curb(s: &mut Session, p: &Value) -> Result<Value, String> {
    let c = "curb";
    if absent(p.get("host")) {
        return drawn(s, p);
    }
    only(c, p, &["host", "edges", "remove", "type"])?;
    let m = &s.model;
    let id = element_id(c, m, p.get("host").unwrap_or(&Value::Null))?;
    let h = host(c, m, id)?;
    let (n, guid) = (h.edges(), m.guid(id));
    let remove = flag(c, p, "remove")?;
    let edges: Option<Vec<usize>> = match p.get("edges") {
        v if absent(v) => None,
        Some(Value::Array(a)) if !a.is_empty() && a.len() <= MAX_EDGES => {
            let mut out = Vec::new();
            for v in a {
                match v.as_u64().and_then(|i| usize::try_from(i).ok()).filter(|i| *i < n) {
                    Some(i) if !out.contains(&i) => out.push(i),
                    Some(_) => {}
                    None => {
                        return Err(bad(
                            c,
                            format!(
                                "`edges` are edges of the outline and then of the holes in it, counted from 0: {id} has {n}, and {v} is none"
                            ),
                        ));
                    }
                }
            }
            Some(out)
        }
        Some(_) => {
            return Err(bad(c, format!("`edges` is a list of 1 to {MAX_EDGES} edges of the outline and the holes in it, counted from 0")));
        }
        None => None,
    };
    // What stands on each edge now. A curb put beside one of its type is one with it, so all of them may be one.
    let on_it = hosted(m, guid);
    let mut marks: Vec<Option<Mark>> = vec![None; n];
    for (owner, r, line) in &on_it {
        for i in &line.edges {
            if let Some(mark) = marks.get_mut(*i) {
                *mark = Some(Mark { owner: Some(*owner), type_name: r.type_name.clone(), flip: line.flip, one: 0 });
            }
        }
    }
    let was = marks.clone();
    let unhosted = loose(m);
    let free = |i: usize| ends_of(&h.loops, i).map_or_else(Vec::new, |(a, b)| along(&unhosted, a, b));
    let mut taken_free: Vec<Id> = Vec::new();
    let wanted: Vec<usize>;
    if remove {
        if !absent(p.get("type")) {
            return Err(bad(c, "`remove` takes curbs away: it takes no `type`"));
        }
        wanted = edges.clone().unwrap_or_else(|| (0..n).collect());
        for &i in &wanted {
            if let Some(mark) = marks.get_mut(i) {
                *mark = None;
            }
            taken_free.extend(free(i));
        }
        taken_free.sort_unstable();
        taken_free.dedup();
        if marks == was && taken_free.is_empty() {
            return Err(bad(c, format!("no curb lies along {} of {id}", if edges.is_some() { "those edges" } else { "the outline" })));
        }
    } else {
        let type_name = type_param(c, p, m, "curb")?;
        if m.types.runs.get("curb").is_none_or(|x| !x.contains_key(&type_name)) {
            return Err(bad(c, format!("no curb type `{type_name}`")));
        }
        // The edges to put curbs along: those asked for, less the ones that have one; all that have none when none is asked for.
        let has = |i: usize| was.get(i).is_some_and(Option::is_some) || !free(i).is_empty();
        wanted = match &edges {
            Some(list) => {
                if let Some(i) = list.iter().find(|i| has(**i)) {
                    return Err(bad(c, format!("edge {i} of {id} has a curb already: `remove` it first, or leave the edge out")));
                }
                list.clone()
            }
            None => (0..n).filter(|i| !has(*i)).collect(),
        };
        if wanted.is_empty() {
            return Err(bad(c, format!("every edge of {id} has a curb already")));
        }
        for &i in &wanted {
            if let Some(mark) = marks.get_mut(i) {
                *mark = Some(Mark { owner: None, type_name: type_name.clone(), flip: false, one: 0 });
            }
        }
        turned_as_beside(&h.loops, &mut marks);
    }
    let placed = arranged(m, guid, &h, &marks).map_err(|e| bad(c, format!("{id}: {e}")))?;
    let touches = |r: &Run| r.curb.as_ref().is_some_and(|l| l.edges.iter().any(|i| wanted.contains(i)));
    if !remove && !placed.iter().any(|x| touches(&x.run)) {
        return Err(bad(c, format!("{id} has no top along those edges to stand curbs at")));
    }
    // Those the command is about: the ones it put on the edges, or those whose edges it took.
    let owners: BTreeSet<Id> = on_it.iter().map(|(id, ..)| *id).collect();
    let taken: BTreeSet<Id> = wanted.iter().filter_map(|i| was.get(*i)?.as_ref()?.owner).collect();
    let mut changed: Vec<Id> = taken.iter().copied().chain(taken_free.iter().copied()).collect();
    changed.extend(placed.iter().filter(|x| touches(&x.run)).filter_map(|x| x.id));
    crate::commands::refuse_pinned(c, m, &changed, "change")?;
    let (ids, mut removed) = place(s, &owners, placed)?;
    if !taken_free.is_empty() {
        crate::commands::delete_ids(s, &taken_free)?;
        removed.extend(taken_free);
    }
    let edges_of = |s: &Session, id: &Id| s.model.elements.get(*id).and_then(Element::run).is_some_and(touches);
    let ids: Vec<Id> = if remove {
        ids.into_iter().filter(|id| taken.contains(id) || !owners.contains(id)).collect()
    } else {
        ids.into_iter().filter(|id| edges_of(s, id)).collect()
    };
    Ok(json!({"host": id, "ids": ids, "edges": if remove { edges.unwrap_or_default() } else { wanted }, "removed": removed}))
}

/// `curb {points}`: one curb along the points. One that starts where another of its type ends, drawn free at the same height,
/// goes on from it: the two are one curb, closed when it comes back to where that one started.
fn drawn(s: &mut Session, p: &Value) -> Result<Value, String> {
    let c = "curb";
    let m = &s.model;
    let segments = crate::commands::runs_of(m, p, "curb")?;
    let runs: Vec<&Run> = segments.iter().filter_map(Element::run).collect();
    let (Some(first), Some(last)) = (runs.first(), runs.last()) else { return Err(bad(c, "`points` needs at least 2 points")) };
    let mut run = (*first).clone();
    let mut line: Vec<P3> = runs.iter().map(|r| [r.start.0, r.start.1, r.offset]).collect();
    line.push([last.end.0, last.end.1, last.end_offset.unwrap_or(last.offset)]);
    let meet = |a: &P3, b: &P3| P2(a[0], a[1]).dist(P2(b[0], b[1])) <= TOL && (a[2] - b[2]).abs() <= TOL;
    let from = line.first().and_then(|at| {
        m.elements.iter().find_map(|(id, e)| {
            let Element::Curb(r) = e else { return None };
            let plain = r.curb.as_ref().is_none_or(|l| l.host.is_none() && !l.closed && !l.flip && l.before.is_none() && l.after.is_none());
            let alike = (&r.type_name, r.level, r.justify, &r.system) == (&run.type_name, run.level, run.justify, &run.system);
            let own = plain && alike && !m.is_pinned(*id) && crate::groups::group_of(m, *id).is_none();
            (own && points(r).last().is_some_and(|end| meet(end, at))).then_some((*id, r))
        })
    });
    let on = from.map(|(id, r)| {
        let mut whole = points(r);
        whole.extend(line.iter().skip(1));
        (id, r.clone(), whole)
    });
    let id = on.map(|(id, r, whole)| {
        (run, line) = (r, whole);
        id
    });
    let closed = line.len() > 3 && line.first().zip(line.last()).is_some_and(|(a, b)| meet(a, b));
    if closed {
        line.pop();
    }
    if line.len() > MAX_POINTS {
        return Err(bad(c, format!("a curb has at most {MAX_POINTS} points")));
    }
    set_points(&mut run, &line);
    run.curb = (line.len() > 2).then(|| Box::new(CurbLine { bends: bends_of(&line), closed, ..CurbLine::default() }));
    let m = s.model_mut();
    let id = match id {
        Some(id) => {
            if let Some(r) = m.elements.get_mut(id).and_then(Element::run_mut) {
                *r = run;
            }
            id
        }
        None => m.insert(Element::of_run("curb", run).ok_or_else(|| bad(c, "`curb` has no runs"))?),
    };
    Ok(json!({"ids": [id]}))
}

/// The new ones of `marks` (no curb's yet) turned over where they go on from a curb of their type that is, so that the two are
/// one: whichever they meet first, going round their loop one way and then the other.
fn turned_as_beside(loops: &[Vec<P2>], marks: &mut [Option<Mark>]) {
    for (from, ring) in numbered(loops) {
        let Some(own) = marks.get_mut(from..from + ring.len()) else { continue };
        let n = own.len();
        let mut settled: Vec<bool> = own.iter().map(|x| x.as_ref().is_some_and(|x| x.owner.is_some())).collect();
        let onward = (0..2 * n).map(|k| (k % n, (k + 1) % n));
        let back = (0..2 * n).rev().map(|k| ((k + 1) % n, k % n));
        for (at, next) in onward.chain(back) {
            let known = settled.get(at) == Some(&true) && settled.get(next) == Some(&false);
            let Some((kind, flip)) = own.get(at).and_then(Option::as_ref).filter(|_| known).map(|x| (x.type_name.clone(), x.flip)) else {
                continue;
            };
            if let (Some(Some(x)), Some(done)) = (own.get_mut(next), settled.get_mut(next))
                && x.type_name == kind
            {
                (x.flip, *done) = (flip, true);
            }
        }
    }
}

/// Curb `r` mirrored where it stands: its line stays, and its section is turned over about it, so that its splay, its batter or
/// its rounded corner is on the other side. An error where the section is the same either way round.
pub fn flipped(m: &Model, id: Id, r: &Run) -> Result<Run, String> {
    let mut line = r.curb.as_deref().cloned().unwrap_or_default();
    let even = |t: &RunType| {
        t.profile.as_ref().is_none_or(|p| {
            let ring = p.rings(t.width, t.depth).into_iter().next().unwrap_or_default();
            // Mirrored, its corners are its own: a rounded one's points may lie otherwise along the same arc.
            ring.iter().all(|q| geom::ring_edges(&ring).any(|(a, b)| geom::dist_to_segment(P2(-q.0, q.1), a, b) <= 0.01))
        })
    };
    if m.types.runs.get("curb").and_then(|x| x.get(&r.type_name)).is_none_or(even) {
        return Err(format!("the section of curb {id} is the same either way round: there is nothing to flip"));
    }
    line.flip = !line.flip;
    Ok(Run { curb: Some(Box::new(line)).filter(|l| **l != CurbLine::default()), imported: None, ..r.clone() })
}

/// Curb `r` moved, turned or mirrored: each point of its line through `f`. A mirror image runs the other way, so that what was
/// on its left (the paving, and the side its section is cut on) still is.
pub fn moved(r: &mut Run, f: impl Fn(P2) -> P2, mirror: bool) {
    let mut line: Vec<P3> = points(r)
        .into_iter()
        .map(|p| {
            let at = f(P2(p[0], p[1]));
            [at.0, at.1, p[2]]
        })
        .collect();
    let mut ends = r.curb.as_ref().map(|l| (l.before.map(&f), l.after.map(&f))).unwrap_or_default();
    if mirror {
        line.reverse();
        ends = (ends.1, ends.0);
    }
    set_points(r, &line);
    if let Some(l) = r.curb.as_deref_mut() {
        l.bends = bends_of(&line);
        (l.before, l.after) = ends;
    }
}

/// Curb `r` off its host, standing as it does.
fn freed(r: &mut Run) {
    if let Some(l) = r.curb.as_deref_mut() {
        (l.host, l.edges) = (None, Vec::new());
    }
    if r.curb.as_deref() == Some(&CurbLine::default()) {
        r.curb = None;
    }
}

/// What a command did to outlines: drew one again, mirrored them, or anything else, which keeps their edges in their order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    Redrawn,
    Mirrored,
    Other,
}

/// After a command: the curbs of each host the command changed laid along its edges again, each on the edges it was on, found
/// again in an outline drawn anew ([`Change`]); those on edges split keep both pieces, and one whose edges are gone goes. A
/// curb moved off its edges by itself, and one whose host is deleted, stands as it lies, a curb drawn free from then on.
pub fn follow(s: &mut Session, before: &Model, change: Change) -> Result<(), String> {
    let m = &s.model;
    let mut hosts: BTreeMap<Guid, Vec<Id>> = BTreeMap::new();
    for (id, e) in m.elements.iter() {
        if let Element::Curb(r) = e
            && let Some(host) = r.curb.as_ref().and_then(|l| l.host)
        {
            hosts.entry(host).or_default().push(*id);
        }
    }
    if hosts.is_empty() {
        return Ok(());
    }
    let mut had: BTreeMap<Guid, Vec<Id>> = BTreeMap::new();
    for (id, e) in before.elements.iter() {
        if let Element::Curb(r) = e
            && let Some(host) = r.curb.as_ref().and_then(|l| l.host)
        {
            had.entry(host).or_default().push(*id);
        }
    }
    let mut free: Vec<Id> = Vec::new();
    let mut work: Vec<(BTreeSet<Id>, Vec<Placed>)> = Vec::new();
    for (guid, ids) in hosts {
        let host_id = m.elements.id(guid);
        let (Some(host_id), Some(now)) = (host_id, m.elements.get(guid).filter(|e| outline(e).is_some())) else {
            // One that never was is an error, which the check of the model gives.
            if before.elements.get(guid).is_some() {
                free.extend(ids);
            }
            continue;
        };
        let then = before.elements.get(guid);
        let as_before = |id: Id| before.elements.get(id) == m.elements.get(id);
        let subs = |m: &Model| crate::site::topo::subdivisions(m, guid).into_iter().map(|(i, _)| i).collect::<Vec<Id>>();
        let ground = !matches!(now, Element::Toposolid(_)) || {
            let own = if let Element::Toposolid(t) = now { t.host } else { None };
            let on = own.is_none_or(|g| before.elements.get(g) == m.elements.get(g));
            let there = subs(m);
            on && there == subs(before) && there.iter().all(|i| as_before(*i))
        };
        let host_kept = then == Some(now) && ground;
        let types_kept = before.types.runs.get("curb") == m.types.runs.get("curb");
        let set_kept = had.get(&guid) == Some(&ids);
        if host_kept && types_kept && set_kept && ids.iter().all(|id| as_before(*id)) {
            continue;
        }
        let Ok(h) = host("curb", m, host_id) else {
            free.extend(ids);
            continue;
        };
        let n = h.edges();
        let edges_now = then.filter(|e| outline(e).is_some()).map(|then| all_carried(then, now, change));
        let mut marks: Vec<Option<Mark>> = vec![None; n];
        let mut left: BTreeSet<Id> = BTreeSet::new();
        // Those that were there first, then the new ones: an edge has one curb.
        let (old, new): (Vec<Id>, Vec<Id>) = ids.iter().partition(|id| matches!(before.elements.get(**id), Some(Element::Curb(_))));
        for id in old.into_iter().chain(new) {
            let Some(Element::Curb(r)) = m.elements.get(id) else { continue };
            let Some(l) = r.curb.as_deref() else { continue };
            let was = before.elements.get(id).and_then(Element::run);
            let mark = Mark { owner: Some(id), type_name: r.type_name.clone(), flip: l.flip, one: id };
            let edges: Vec<usize> = match was {
                // It was moved, and what it stands on wasn't: off its edges, unless the command laid it along others.
                Some(was) if host_kept && !same_place(r, was) && !lies_along(m, &h, r, l, &l.edges) => {
                    free.push(id);
                    continue;
                }
                Some(_) => match &edges_now {
                    Some(to) if then != Some(now) => {
                        (0..n).filter(|i| to.get(*i).is_some_and(|x| x.is_some_and(|x| l.edges.contains(&x)))).collect()
                    }
                    _ => l.edges.clone(),
                },
                // A copy: on its host if it lies along those edges, counted either way round (a mirrored outline's are).
                None => {
                    let turned = |i: &usize| {
                        let (from, ring, k) = place_of(&h.loops, *i)?;
                        Some(from + (2 * ring.len() - 2 - k) % ring.len())
                    };
                    let other: Vec<usize> = l.edges.iter().rev().filter_map(turned).collect();
                    let lies = |edges: &[usize]| lies_along(m, &h, r, l, edges);
                    match [l.edges.clone(), other].into_iter().find(|x| lies(x)) {
                        Some(x) => x,
                        None => {
                            free.push(id);
                            continue;
                        }
                    }
                }
            };
            if edges.iter().any(|i| marks.get(*i).is_none_or(Option::is_some)) {
                free.push(id);
                continue;
            }
            left.insert(id);
            for i in edges {
                if let Some(x) = marks.get_mut(i) {
                    *x = Some(mark.clone());
                }
            }
        }
        match arranged(m, guid, &h, &marks) {
            Ok(placed) if placed.iter().all(|p| check("curb", m, &p.run).is_ok()) => work.push((left, placed)),
            // It has no edge curbs could stand along as it is now: they stand as they lie.
            _ => free.extend(left),
        }
    }
    for id in free {
        if let Some(r) = s.model_mut().elements.get_mut(id).and_then(Element::run_mut) {
            freed(r);
        }
    }
    for (owners, placed) in work {
        place(s, &owners, placed)?;
    }
    Ok(())
}

/// The outline a curb's host has, as it is held.
fn outline(e: &Element) -> Option<&[P2]> {
    match e {
        Element::Floor(f) => Some(f.boundary.as_slice()),
        Element::Toposolid(t) => Some(t.boundary.as_slice()),
        _ => None,
    }
    .filter(|ring| ring.len() >= 3)
}

/// Whether curb `r` lies along `edges` of `h`: its line is theirs, but at its ends, which a neighbour's mitre may move.
fn lies_along(m: &Model, h: &Host, r: &Run, l: &CurbLine, edges: &[usize]) -> bool {
    let Some((from, ring, _)) = edges.first().and_then(|i| place_of(&h.loops, *i)) else { return false };
    if edges.iter().any(|i| !(from..from + ring.len()).contains(i)) {
        return false;
    }
    let edges: Vec<usize> = edges.iter().map(|i| i - from).collect();
    let Some(t) = m.types.runs.get("curb").and_then(|x| x.get(&r.type_name)) else { return false };
    let Ok(Some(line)) = laid(h, ring, (&edges, l.closed), (t.width / 2.0, t.lift), [l.before.is_some(), l.after.is_some()]) else {
        return false;
    };
    let own = points(r);
    let near = |a: &P3, b: &P3| a.iter().zip(b).all(|(x, y)| (x - y).abs() <= 1.0);
    own.len() == line.points.len() && own.iter().zip(&line.points).all(|(a, b)| near(a, b))
}

/// For each edge of host `now`, as `curb` counts them, the edge of it as it was, `then`, that it was ([`carried`]), loop by
/// loop: its outline is its outline, and a hole is the hole it was ([`same_holes`]); a new hole's edges are new.
fn all_carried(then: &Element, now: &Element, change: Change) -> Vec<Option<usize>> {
    // A hole goes round the other way from an outline: seen in a mirror it is one, counted from the same corner.
    let seen = |e: &Element| -> Vec<Vec<P2>> {
        let mirrored = |(i, (r, _)): (usize, (&[P2], bool))| r.iter().map(|q| if i > 0 { P2(q.0, -q.1) } else { *q }).collect();
        loops(e).enumerate().map(mirrored).collect()
    };
    let (old, new) = (seen(then), seen(now));
    let holes = same_holes(old.get(1..).unwrap_or_default(), new.get(1..).unwrap_or_default(), change);
    let firsts: Vec<usize> = numbered(&old).map(|(first, _)| first).collect();
    let mut out = Vec::new();
    for (j, ring) in new.iter().enumerate() {
        let was = if j == 0 { Some(0) } else { holes.get(j - 1).copied().flatten().map(|i| i + 1) };
        match was.and_then(|i| old.get(i).zip(firsts.get(i))) {
            Some((before, first)) => {
                out.extend(carried(before, ring, Some(then), now, change).into_iter().map(|i| i.map(|i| first + i)));
            }
            None => out.extend(std::iter::repeat_n(None, ring.len())),
        }
    }
    out
}

/// For each hole of `new`, the one of `old` it was. As many as there were, and not drawn again, are the same in their order;
/// otherwise each is the one nearest it that it lies over, and of as many holes the ones left over are each other.
fn same_holes(old: &[Vec<P2>], new: &[Vec<P2>], change: Change) -> Vec<Option<usize>> {
    let (n, k) = (old.len(), new.len());
    if n == k && change != Change::Redrawn || n.saturating_mul(k) > MAX_PAIRS {
        return (0..k).map(|j| (j < n).then_some(j)).collect();
    }
    let about = |ring: &Vec<P2>| {
        let c = geom::centroid(ring);
        (c, ring.iter().map(|q| q.dist(c)).fold(0.0, f64::max))
    };
    let (from, to): (Vec<_>, Vec<_>) = (old.iter().map(about).collect(), new.iter().map(about).collect());
    let mut pairs: Vec<(f64, usize, usize)> = Vec::new();
    for (i, (a, ra)) in from.iter().enumerate() {
        pairs.extend(to.iter().enumerate().filter(|(_, (b, rb))| a.dist(*b) <= ra.max(*rb)).map(|(j, (b, _))| (a.dist(*b), i, j)));
    }
    pairs.sort_by(|x, y| x.0.total_cmp(&y.0).then((x.1, x.2).cmp(&(y.1, y.2))));
    let (mut out, mut taken) = (vec![None; k], vec![false; n]);
    for (_, i, j) in pairs {
        if let (Some(slot @ None), Some(used @ false)) = (out.get_mut(j), taken.get_mut(i)) {
            (*slot, *used) = (Some(i), true);
        }
    }
    if n == k {
        let mut left = (0..n).filter(|i| taken.get(*i) == Some(&false));
        for slot in out.iter_mut().filter(|x| x.is_none()) {
            *slot = left.next();
        }
    }
    out
}

/// For each edge of the outline `new`, the edge of `old` it was (each counted counter-clockwise, as `curb` counts them), or
/// none for one that is new. An outline moved, turned, mirrored or reshaped with as many corners has the same edges. One drawn
/// again, or with other corners, has those that still lie on an old one's line; what is between two of these was
/// what was between them, by its place along; and where a corner was put in an edge, both pieces are that edge.
fn carried(old: &[P2], new: &[P2], then: Option<&Element>, now: &Element, change: Change) -> Vec<Option<usize>> {
    let (n, k) = (old.len(), new.len());
    let turned = |ring: &[P2]| geom::area(ring) < 0.0;
    // An edge as it is held and as it is counted: the one from the other end, in an outline held clockwise.
    let other = |i: usize, n: usize, turned: bool| if turned { (2 * n - 2 - i) % n } else { i };
    if n == k && change != Change::Redrawn {
        // A mirror image is held from its other end, so that it goes round as the first did.
        let back = change == Change::Mirrored && turned(old) == turned(new);
        return (0..k).map(|i| Some(other(other(i, k, turned(new) != back), n, turned(old)))).collect();
    }
    let (old, new) = (counted((old, turned(old))), counted((new, turned(new))));
    let edge = |ring: &[P2], i: usize| {
        let at = |i: usize| ring.get(i % ring.len().max(1)).copied().unwrap_or(P2(0.0, 0.0));
        (at(i), at(i + 1))
    };
    let length = |ring: &[P2], i: usize| edge(ring, i).0.dist(edge(ring, i).1);
    // The edges known to be the same, by the new one: which old one, and how much of it is left over before and after.
    let path = |e: Option<&Element>| matches!(e, Some(Element::Floor(f)) if f.hardscape.as_ref().is_some_and(|h| h.centreline.len() >= 2));
    let mut known: Vec<Option<(usize, f64, f64)>> = vec![None; k];
    if path(then) && path(Some(now)) && n % 2 == 0 && k % 2 == 0 {
        // Paving along a line: its ends are its ends, and each side is a side, however the line bends.
        for (at, from) in [(k / 2 - 1, n / 2 - 1), (k - 1, n - 1)] {
            if let Some(x) = known.get_mut(at) {
                *x = Some((from, 0.0, 0.0));
            }
        }
    } else {
        for (j, slot) in known.iter_mut().enumerate() {
            let (c, d) = edge(&new, j);
            let mut best = 1.0;
            for i in 0..n {
                let (a, b) = edge(&old, i);
                let (len, way) = (a.dist(b), (b - a).unit());
                let (from, to) = ((c - a).dot(way), (d - a).dot(way));
                let shared = to.min(len) - from.max(0.0);
                if shared > best && [c, d].iter().all(|q| way.cross(*q - a).abs() <= 1.0) {
                    best = shared;
                    *slot = Some((i, from.max(0.0), (len - to).max(0.0)));
                }
            }
        }
    }
    let Some(first) = known.iter().position(Option::is_some) else {
        // Nothing of it is where it was: each edge is the old one nearest to it.
        return (0..k)
            .map(|j| {
                let (c, d) = edge(&new, j);
                let far = |i: usize| geom::dist_to_segment((c + d) * 0.5, edge(&old, i).0, edge(&old, i).1);
                (0..n).min_by(|x, y| far(*x).total_cmp(&far(*y)))
            })
            .collect();
    };
    let mut out: Vec<Option<usize>> = known.iter().map(|x| x.map(|x| x.0)).collect();
    let mut at = first;
    while at < first + k {
        let Some(next) = (at + 1..=first + k).find(|j| known.get(j % k).is_some_and(Option::is_some)) else { break };
        let (Some(Some((a, _, after))), Some(Some((b, before, _)))) = (known.get(at % k).copied(), known.get(next % k).copied()) else {
            break;
        };
        let gap: Vec<usize> = (at + 1..next).map(|j| j % k).collect();
        // The old edges between the two, or, side by side, what is left over of each.
        let between = if a == b && next % k != at % k { 0 } else { (b + n - a - 1) % n };
        let mut from: Vec<(usize, f64)> = (1..=between).map(|x| (a + x) % n).map(|i| (i, length(&old, i))).collect();
        if from.is_empty() {
            from = [(a, after), (b, before)].into_iter().filter(|(_, l)| *l > 1.0).collect();
        }
        let (whole, all) = (from.iter().map(|x| x.1).sum::<f64>(), gap.iter().map(|j| length(&new, *j)).sum::<f64>());
        let mut along = 0.0;
        for (place, j) in gap.iter().enumerate() {
            let len = length(&new, *j);
            let t = if all > 0.0 { (along + len / 2.0) / all * whole } else { 0.0 };
            along += len;
            let was = if from.len() == gap.len() {
                from.get(place).map(|x| x.0)
            } else {
                let mut to = 0.0;
                from.iter()
                    .find(|x| {
                        to += x.1;
                        t <= to
                    })
                    .or(from.last())
                    .map(|x| x.0)
            };
            if let Some(x) = out.get_mut(*j) {
                *x = was;
            }
        }
        at = next;
    }
    out
}

/// Checks curb `r`'s line (`Model::check`): its points finite and in range, each stretch long enough and no steeper than a run
/// may be, its host one that has edges.
pub fn check(who: &str, m: &Model, r: &Run) -> Result<(), String> {
    let Some(l) = r.curb.as_deref() else { return Ok(()) };
    if l.bends.len() > MAX_POINTS || l.edges.len() > MAX_POINTS || l.edges.iter().any(|i| *i > MAX_POINTS) {
        return Err(format!("{who}: a curb has at most {MAX_POINTS} points"));
    }
    let line = points(r);
    let ends = [l.before, l.after].into_iter().flatten().flat_map(|p| [p.0, p.1]);
    if !line.iter().flatten().copied().chain(ends).all(|x| x.is_finite() && x.abs() <= MAX_COORD) {
        return Err(format!("{who}: its line's points must be finite and within {MAX_COORD} mm"));
    }
    if l.closed && line.len() < 3 {
        return Err(format!("{who}: a closed curb needs at least 3 points"));
    }
    let back = if l.closed { line.last().zip(line.first()) } else { None };
    for (a, b) in line.iter().zip(line.iter().skip(1)).chain(back) {
        let along = P2(a[0], a[1]).dist(P2(b[0], b[1]));
        if along <= TOL {
            return Err(format!("{who}: two points of its line are in one place in plan"));
        }
        let tilt = (b[2] - a[2]).abs().atan2(along).to_degrees();
        if tilt > MAX_SLOPE {
            return Err(format!("{who}: it slopes {tilt:.1}°, more than the {MAX_SLOPE}° a curb may"));
        }
    }
    match l.host {
        Some(g) if m.elements.get(g).and_then(outline).is_none() => {
            Err(format!("{who}: its host is no floor, hardscape or toposolid of the project"))
        }
        None if !l.edges.is_empty() => Err(format!("{who}: `edges` are its host's, and it has none")),
        _ => Ok(()),
    }
}

/// A curb type's section about its middle: its width along x, the paving's side at +x, and its depth up y; counter-clockwise.
/// What a curb is swept with, and what a picture of its type shows.
pub fn section(t: &RunType) -> Vec<P2> {
    let (hw, hd) = (t.width / 2.0, t.depth / 2.0);
    let own = t.profile.as_ref().and_then(|p| p.rings(t.width, t.depth).into_iter().next()).filter(|r| r.len() >= 3);
    own.unwrap_or_else(|| vec![P2(-hw, -hd), P2(hw, -hd), P2(hw, hd), P2(-hw, hd)])
}

/// A curb with a line of its own ([`CurbLine`]) worked out: one section carried upright along its line, as a railing's rail is,
/// mitred on the plane halving each bend, so that each stretch ends in the very corners the next starts in.
pub struct Swept {
    /// Its line's points in the model, and whether the last goes on to the first.
    pub points: Vec<P3>,
    pub closed: bool,
    /// For each stretch, the way across it (to the left) at its start and at its end, as long as the mitre there is.
    across: Vec<[P2; 2]>,
    /// Its section: x to the left of the way it goes, y up from its line; counter-clockwise.
    section: Vec<P2>,
    /// Whether that is its type's, not turned over.
    plain: bool,
    pub width: f64,
    pub depth: f64,
}

impl Swept {
    /// Curb `e`'s. None for another element, a straight curb with no line of its own (`Model::run_geom`), or an unknown type.
    pub fn of(m: &Model, e: &Element) -> Option<Swept> {
        let Element::Curb(r) = e else { return None };
        let l = r.curb.as_deref()?;
        let t = m.run_type(e)?;
        let base = m.elevation(r.level);
        let points: Vec<P3> = points(r).into_iter().map(|p| [p[0], p[1], p[2] + base]).collect();
        let n = points.len();
        let flat = |i: usize| points.get(i % n).map_or(P2(0.0, 0.0), |p| P2(p[0], p[1]));
        let count = if l.closed { n } else { n - 1 };
        let way = |i: usize| (flat(i + 1) - flat(i)).unit();
        // Across a stretch going `v` where it meets one going `u`; square to it where the bend is too sharp to mitre.
        let mitre = |u: Option<P2>, v: P2| {
            let u = u.filter(|u| u.length() > 0.5).unwrap_or(v);
            let k = 1.0 + u.dot(v);
            if k < SHARP { v.perp() } else { (u.perp() + v.perp()) * (1.0 / k) }
        };
        let across = (0..count)
            .map(|i| {
                let prev = if i > 0 {
                    Some(way(i - 1))
                } else if l.closed {
                    Some(way(n - 1))
                } else {
                    l.before.map(|q| (flat(0) - q).unit())
                };
                let next = if i + 1 < count {
                    Some(way(i + 1))
                } else if l.closed {
                    Some(way(0))
                } else {
                    l.after.map(|q| (q - flat(n - 1)).unit())
                };
                [mitre(prev, way(i)), mitre(next, way(i))]
            })
            .collect();
        let hd = t.depth / 2.0;
        let section = section(t);
        let up = match r.justify {
            Justify::Top => -hd,
            Justify::Centre => 0.0,
            Justify::Bottom => hd,
        };
        let mut section: Vec<P2> = section.iter().map(|q| P2(if l.flip { -q.0 } else { q.0 }, q.1 + up)).collect();
        if geom::area(&section) < 0.0 {
            section.reverse();
        }
        Some(Swept { points, closed: l.closed, across, section, plain: !l.flip, width: t.width, depth: t.depth })
    }

    /// Whether it is one straight stretch, square at both ends, its section as its type has it: a run like any other.
    pub fn straight(&self) -> bool {
        self.plain
            && self.stretches().all(|(a, b, [s, e])| {
                let across = P2(b[0] - a[0], b[1] - a[1]).unit().perp();
                self.points.len() == 2 && s.dist(across) <= 1e-9 && e.dist(across) <= 1e-9
            })
    }

    /// Its stretches: the points each runs between, and the way across it at each.
    fn stretches(&self) -> impl Iterator<Item = (P3, P3, [P2; 2])> + '_ {
        let next = self.points.iter().cycle().skip(1);
        self.points.iter().zip(next).zip(&self.across).map(|((a, b), across)| (*a, *b, *across))
    }

    /// Its surface: its ends' triangles first (how many is given with them), then its sides'. One closed mesh, but where a bend
    /// was too sharp to mitre, where it is one on each side.
    pub fn mesh(&self) -> (Vec<[P3; 3]>, usize) {
        let ring = |p: P3, across: P2| -> Vec<P3> {
            self.section.iter().map(|q| [p[0] + across.0 * q.0, p[1] + across.1 * q.0, p[2] + q.1]).collect()
        };
        let parts: Vec<(Vec<P3>, Vec<P3>)> = self.stretches().map(|(a, b, [s, e])| (ring(a, s), ring(b, e))).collect();
        let n = self.section.len();
        let ears = geom::triangulate(&self.section);
        let mut tris: Vec<[P3; 3]> = Vec::with_capacity(2 * n * (parts.len() + 1));
        let mut end = |r: &[P3], on: bool| {
            for [a, b, c] in &ears {
                if let (Some(a), Some(b), Some(c)) = (r.get(*a), r.get(*b), r.get(*c)) {
                    tris.push(if on { [*a, *b, *c] } else { [*a, *c, *b] });
                }
            }
        };
        let meet = |a: &[P3], b: &[P3]| a.iter().zip(b).all(|(p, q)| p.iter().zip(q).all(|(x, y)| (x - y).abs() <= 1e-6));
        let count = parts.len();
        for (i, (start, stop)) in parts.iter().enumerate() {
            let prev = if i > 0 {
                parts.get(i - 1)
            } else if self.closed {
                parts.last()
            } else {
                None
            };
            let next = if i + 1 < count {
                parts.get(i + 1)
            } else if self.closed {
                parts.first()
            } else {
                None
            };
            if prev.is_none_or(|p| !meet(&p.1, start)) {
                end(start, false);
            }
            if next.is_none_or(|x| !meet(stop, &x.0)) {
                end(stop, true);
            }
        }
        let caps = tris.len();
        for (ra, rb) in &parts {
            for k in 0..n {
                let l = (k + 1) % n;
                let (Some(&a0), Some(&a1), Some(&b0), Some(&b1)) = (ra.get(k), ra.get(l), rb.get(k), rb.get(l)) else { continue };
                tris.push([a0, a1, b0]);
                tris.push([a1, b1, b0]);
            }
        }
        (tris, caps)
    }

    /// Its outline in plan, counter-clockwise; a closed one's is two rings, the outer first.
    pub fn rings(&self) -> Vec<Vec<P2>> {
        let half = self.width / 2.0;
        let side = |k: f64| -> Vec<P2> {
            let mut out: Vec<P2> = Vec::with_capacity(self.points.len() + 1);
            for (a, b, [s, e]) in self.stretches() {
                for q in [P2(a[0], a[1]) + s * k, P2(b[0], b[1]) + e * k] {
                    if out.last().is_none_or(|p| p.dist(q) > 1e-6) {
                        out.push(q);
                    }
                }
            }
            if self.closed && out.len() > 1 && out.first().zip(out.last()).is_some_and(|(a, b)| a.dist(*b) <= 1e-6) {
                out.pop();
            }
            out
        };
        let (left, mut right) = (side(half), side(-half));
        if self.closed {
            let mut rings = vec![left, right];
            rings.sort_by(|a, b| geom::area(b).abs().total_cmp(&geom::area(a).abs()));
            for ring in rings.iter_mut().filter(|r| geom::area(r) < 0.0) {
                ring.reverse();
            }
            return rings;
        }
        right.extend(left.into_iter().rev());
        vec![right]
    }

    /// Its stretches in plan, four corners each, counter-clockwise.
    pub fn pieces(&self) -> Vec<Vec<P2>> {
        let half = self.width / 2.0;
        self.stretches()
            .map(|(a, b, [s, e])| {
                let (a, b) = (P2(a[0], a[1]), P2(b[0], b[1]));
                vec![a - s * half, b - e * half, b + e * half, a + s * half]
            })
            .collect()
    }

    /// How low and how high it reaches.
    pub fn z_span(&self) -> (f64, f64) {
        let span = |v: &mut dyn Iterator<Item = f64>| v.fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), x| (lo.min(x), hi.max(x)));
        let (line, own) = (span(&mut self.points.iter().map(|p| p[2])), span(&mut self.section.iter().map(|q| q.1)));
        (line.0 + own.0, line.1 + own.1)
    }

    /// How long it is, along its line.
    pub fn length(&self) -> f64 {
        self.stretches().map(|(a, b, _)| P2(a[0], a[1]).dist(P2(b[0], b[1])).hypot(b[2] - a[2])).sum()
    }

    /// The stretches of its line in plan.
    pub fn lines(&self) -> Vec<(P2, P2)> {
        self.stretches().map(|(a, b, _)| (P2(a[0], a[1]), P2(b[0], b[1]))).collect()
    }

    /// The point half way along it in plan, and the way it goes there.
    pub fn middle(&self) -> Option<(P2, P2)> {
        let lines = self.lines();
        let mut left = lines.iter().map(|(a, b)| a.dist(*b)).sum::<f64>() / 2.0;
        for (a, b) in &lines {
            let len = a.dist(*b);
            if left <= len {
                return Some((*a + (*b - *a).unit() * left, (*b - *a).unit()));
            }
            left -= len;
        }
        lines.last().map(|(a, b)| (*b, (*b - *a).unit()))
    }
}

/// The edges a click on edge `edge` of the loop `ring` means: that one or, on a curve, which an outline holds as short
/// straight edges, the whole curve: those going on from it either way that turn a little each and are about as long.
fn curve_at(ring: &[P2], edge: usize) -> Vec<usize> {
    let n = ring.len().max(1);
    let face = |i: usize| Face::of(*ring.get(i % n)?, *ring.get((i + 1) % n)?);
    let goes_on = |i: usize, j: usize| {
        let (Some(a), Some(b)) = (face(i), face(j)) else { return false };
        let turn = a.way.cross(b.way).atan2(a.way.dot(b.way)).to_degrees().abs();
        let (la, lb) = (a.a.dist(a.b), b.a.dist(b.b));
        (0.01..FACET).contains(&turn) && la.max(lb) <= 2.0 * la.min(lb)
    };
    let edge = edge % n;
    let mut out = vec![edge];
    let mut at = edge;
    while out.len() < n && goes_on(at, (at + 1) % n) {
        at = (at + 1) % n;
        out.push(at);
    }
    at = edge;
    while out.len() < n && goes_on((at + n - 1) % n, at) {
        at = (at + n - 1) % n;
        out.push(at);
    }
    out.sort_unstable();
    out
}

/// The edge of a host, of its outline or of a hole in it, nearest `q`, within `reach` of it: the host, the edge as `curb` counts it, and its ends.
/// What a front end picks an edge to curb with. Of hosts as near, a floor or a hardscape comes before a sub-division,
/// and a sub-division before its toposolid: paving's edge lies on the ground's.
pub fn edge_at(m: &Model, q: P2, reach: f64) -> Option<(Id, usize, P2, P2)> {
    if !(q.is_finite() && reach.is_finite()) {
        return None;
    }
    let mut best: Option<(f64, u8, Id, usize, P2, P2)> = None;
    for (id, e) in m.elements.iter() {
        let rank = match e {
            Element::Floor(_) => 0,
            Element::Toposolid(t) if t.host.is_some() => 1,
            Element::Toposolid(_) => 2,
            _ => continue,
        };
        let mut first = 0;
        for (ring, turned) in loops(e) {
            let n = ring.len();
            let at = |i: usize| ring.get(if turned { n - 1 - i % n } else { i % n }).copied();
            for i in 0..n {
                let (Some(a), Some(b)) = (at(i), at(i + 1)) else { continue };
                let d = geom::dist_to_segment(q, a, b);
                if d <= reach && best.is_none_or(|(bd, br, ..)| d < bd - 1.0 || ((d - bd).abs() <= 1.0 && rank < br)) {
                    best = Some((d, rank, *id, first + i, a, b));
                }
            }
            first += n;
        }
    }
    best.map(|(_, _, id, i, a, b)| (id, i, a, b))
}

/// Which edges of host `id`, those of its `loops`, have a curb, counted as `curb` counts them.
fn curbed(m: &Model, id: Id, loops: &[Vec<P2>]) -> Vec<bool> {
    let unhosted = loose(m);
    let mut out: Vec<bool> = loops.iter().flat_map(|r| geom::ring_edges(r)).map(|(a, b)| !along(&unhosted, a, b).is_empty()).collect();
    for i in hosted(m, m.guid(id)).iter().flat_map(|(_, _, l)| &l.edges) {
        if let Some(x) = out.get_mut(*i) {
            *x = true;
        }
    }
    out
}

/// The edges a click with Curb's Add to Edges or Remove from Edges takes ([`edges_at`]).
pub struct Picked {
    pub host: Id,
    /// As `curb` counts them.
    pub edges: Vec<usize>,
    /// Their ends.
    pub lines: Vec<(P2, P2)>,
}

/// What a click at `q` with Add to Edges, or with Remove from Edges (`remove`), takes. The edge nearest, and on a curve all of it ([`curve_at`]), less the edges that have a curb already or
/// have none to take off; the edge clicked alone when that leaves it out, for the command to say why.
pub fn edges_at(m: &Model, q: P2, reach: f64, remove: bool) -> Option<Picked> {
    let (id, edge, a, b) = edge_at(m, q, reach)?;
    let loops: Vec<Vec<P2>> = m.elements.get(id).map(|e| loops(e).map(counted).collect())?;
    let has = curbed(m, id, &loops);
    let (first, ring, at) = place_of(&loops, edge)?;
    let mut edges: Vec<usize> = curve_at(ring, at).into_iter().map(|i| first + i).collect();
    edges.retain(|i| has.get(*i) == Some(&remove));
    if !edges.contains(&edge) {
        return Some(Picked { host: id, edges: vec![edge], lines: vec![(a, b)] });
    }
    let lines = edges.iter().filter_map(|i| ends_of(&loops, *i)).collect();
    Some(Picked { host: id, edges, lines })
}
