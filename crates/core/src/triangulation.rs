//! Constrained Delaunay triangulation in plan: the region inside an outline and outside its holes cut into triangles,
//! with corners at its own corners and at the points given, and never crossing the lines given. A shaped floor's or flat
//! roof's top (IDEAS MOD-16, [design](../../../docs/shape-editing.md)) is these triangles lifted by its points' heights.
//!
//! The same input gives the same triangles whatever order it comes in: the corners are put in order first, and every
//! choice after that reads them in that order, so where four corners lie on one circle and either diagonal would do, the
//! order picks it. Which side of a line a corner lies on, and whether it lies inside a circle, are worked out exactly: the
//! corners go on a 0.01 mm grid and the sums are in whole numbers, so a nearly flat triangle can't come out the wrong way
//! round and send the flips round in a loop.
//!
//! The steps: corners within `TOL` become one, and an edge is cut at any corner within `TOL` of it; a sweep across them
//! triangulates their convex hull, Lawson's flips making it Delaunay as each comes in; Sloan's flips bring in each edge of the
//! outline, the holes and the lines that is missing; Lawson's flips again, never across those; and a walk in from the hull,
//! crossing an outline's or a hole's edge to change from outside to inside, keeps the triangles of the region.
//!
//! What was triangulated can be kept ([`Net`]) and changed: a point moved, added or taken away, or a line, triangulates
//! only what is round it ([`Net::edited`]), and gives the same triangles as all of it would anew.

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};

use crate::geom::{self, P2};
use crate::model::{MAX_COORD, TOL};

/// How far across a region may be, mm: past about 19 km the in-circle sum no longer fits in 128 bits.
pub const MAX_ACROSS: f64 = 10_000_000.0;
/// The most corners a triangulation takes.
pub const MAX_CORNERS: usize = 260_000;
/// The most flips it makes before it gives up, so no input holds a command for long.
const MAX_FLIPS: usize = 20_000_000;
/// The grid the corners go on for the exact sums: mm.
const GRID: f64 = 0.01;

/// Triangles in plan: their corners, and each triangle as three indices into them, counter-clockwise.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Triangulation {
    pub points: Vec<P2>,
    pub triangles: Vec<[usize; 3]>,
}

/// The constrained Delaunay triangulation of the region inside `outline` and outside each of `holes` (either way round),
/// with a corner at each of `points` and every one of `lines` along triangles' edges. Corners within `TOL` of each other
/// are one, the first in order of x and then y; a point or a line's end within `TOL` of an edge cuts it there. Refused,
/// saying why: more than `MAX_CORNERS` corners once merged (or more than four times that given, line ends included), one not finite or past `MAX_COORD`, a region more than `MAX_ACROSS`
/// across, an outline or a hole with no area, a hole outside the outline or over another, a point or a line outside the
/// region or in a hole, a line shorter than `TOL`, and edges that cross.
pub fn constrained(outline: &[P2], holes: &[Vec<P2>], points: &[P2], lines: &[(P2, P2)]) -> Result<Triangulation, String> {
    Net::new(outline, holes, points, lines).map(|n| n.triangulation())
}

/// [`constrained`] of `points` within `outline`, up to `most` corners in place of [`MAX_CORNERS`]: a scan's or a height
/// model's ground, which is kept as it came and never edited point by point.
pub fn scattered(outline: &[P2], points: &[P2], most: usize) -> Result<Triangulation, String> {
    net(outline, &[], points, &[], most).map(|n| n.triangulation())
}

/// [`constrained`]'s work, with what a change to it needs.
fn net(outline: &[P2], holes: &[Vec<P2>], points: &[P2], lines: &[(P2, P2)], most: usize) -> Result<Net, String> {
    let given: Vec<P2> = std::iter::once(outline)
        .chain(holes.iter().map(Vec::as_slice))
        .flatten()
        .chain(points)
        .chain(lines.iter().flat_map(|(a, b)| [a, b]))
        .copied()
        .collect();
    // Lines that meet give their shared corner once for each: what is given may be several times the corners it makes,
    // within a bound, so sorting it stays quick.
    if given.len() > 4 * most {
        return Err(format!("it gives {} corners and line ends, more than the {} a triangulation reads", given.len(), 4 * most));
    }
    if let Some(p) = given.iter().find(|p| !(p.is_finite() && p.0.abs() <= MAX_COORD && p.1.abs() <= MAX_COORD)) {
        return Err(format!("{} is not a finite point within {MAX_COORD} mm of the origin", at(*p)));
    }
    let mut sorted = given;
    sorted.sort_by(by_place);
    let mut distinct = sorted.clone();
    distinct.dedup();
    let mut corners = Corners::default();
    for p in sorted {
        corners.add(p);
    }
    // Whether every place given is a corner of its own, none made one with another a hair away.
    let apart = distinct.len() == corners.points.len();
    if corners.points.len() > most {
        return Err(format!("it has {} corners, more than the {most} a triangulation takes", corners.points.len()));
    }
    let pts = corners.points.clone();
    let (lo, hi) = pts.iter().fold((P2(f64::INFINITY, f64::INFINITY), P2(f64::NEG_INFINITY, f64::NEG_INFINITY)), |(lo, hi), p| {
        (P2(lo.0.min(p.0), lo.1.min(p.1)), P2(hi.0.max(p.0), hi.1.max(p.1)))
    });
    let across = (hi.0 - lo.0).max(hi.1 - lo.1);
    if across > MAX_ACROSS {
        return Err(format!("it is {:.1} km across, more than the {:.0} km a triangulation takes", across / 1e6, MAX_ACROSS / 1e6));
    }
    let corner = |i: usize| pts.get(i).copied().unwrap_or_default();
    let polygon = |r: &[usize]| r.iter().map(|&i| corner(i)).collect::<Vec<P2>>();

    // The rings as corners, each once.
    let ring_of = |r: &[P2]| {
        let mut v: Vec<usize> = r.iter().filter_map(|p| corners.find(*p)).collect();
        v.dedup();
        while v.len() > 1 && v.first() == v.last() {
            v.pop();
        }
        v
    };
    let outer = ring_of(outline);
    let outer_p = polygon(&outer);
    if outer.len() < 3 || geom::area(&outer_p).abs() < TOL * TOL {
        return Err("the outline has no area".into());
    }
    let hole_rings: Vec<Vec<usize>> = holes.iter().map(|h| ring_of(h)).collect();
    let holes_p: Vec<Vec<P2>> = hole_rings.iter().map(|h| polygon(h)).collect();
    if hole_rings.iter().zip(&holes_p).any(|(h, p)| h.len() < 3 || geom::area(p).abs() < TOL * TOL) {
        return Err("a hole has no area".into());
    }

    // Where a point lies: in the region, on its edges included, or not.
    let near = |r: &[P2], p: P2| geom::ring_edges(r).any(|(a, b)| geom::dist_to_segment(p, a, b) <= TOL);
    let in_outline = |p: P2| geom::contains(&outer_p, p) || near(&outer_p, p);
    let in_hole = |p: P2| holes_p.iter().any(|h| geom::contains(h, p) && !near(h, p));
    let place = |p: P2| {
        if !in_outline(p) {
            Some("outside the outline")
        } else if in_hole(p) {
            Some("in a hole")
        } else {
            None
        }
    };
    for (k, h) in holes_p.iter().enumerate() {
        if h.iter().any(|&p| !in_outline(p)) {
            return Err("a hole reaches outside the outline".into());
        }
        if holes_p.iter().enumerate().any(|(j, other)| j != k && h.iter().any(|&p| geom::contains(other, p) && !near(other, p))) {
            return Err("two holes overlap".into());
        }
    }
    for &p in points {
        if let Some(why) = corners.find(p).map(corner).and_then(place) {
            return Err(format!("the point at {} lies {why}", at(p)));
        }
    }
    let mut ends = Vec::new();
    for &(a, b) in lines {
        let (Some(i), Some(j)) = (corners.find(a), corners.find(b)) else { continue };
        if i == j {
            return Err(format!("the line from {} to {} is shorter than a millimetre", at(a), at(b)));
        }
        if let Some(why) = place(corner(i)).or_else(|| place(corner(j))) {
            return Err(format!("the line from {} to {} ends {why}", at(a), at(b)));
        }
        ends.push((i, j));
    }

    // The edges no triangle may cross, each cut at the corners on it: (ring's, line's) by its corners, low first.
    let rings = std::iter::once(&outer).chain(&hole_rings);
    let ring_edges = rings.flat_map(|r| r.iter().copied().zip(r.iter().copied().cycle().skip(1)));
    let mut pieces: Pieces = BTreeMap::new();
    for e in ring_edges {
        for (a, b) in cut(e, &pts) {
            pieces.entry(key(a, b)).or_default().0 = true;
        }
    }
    for &e in &ends {
        for (a, b) in cut(e, &pts) {
            pieces.entry(key(a, b)).or_default().1 += 1;
        }
    }

    let g: Vec<G> = pts.iter().map(|p| (((p.0 - lo.0) / GRID).round() as i64, ((p.1 - lo.1) / GRID).round() as i64)).collect();
    let grid = |i: usize| g.get(i).copied().unwrap_or_default();
    if let Some(((a, b, line_ab), (c, d, line_cd))) = crossing(&pieces, &grid) {
        let (pa, pb, pc, pd) = (corner(a), corner(b), corner(c), corner(d));
        let x = at(geom::line_intersection(pa, pb, pc, pd).unwrap_or(pa));
        return Err(match (line_ab, line_cd) {
            (true, true) => format!("the line from {} to {} crosses another at {x}", at(pa), at(pb)),
            (true, false) => format!("the line from {} to {} crosses an edge of the outline or of a hole at {x}", at(pa), at(pb)),
            (false, true) => format!("the line from {} to {} crosses an edge of the outline or of a hole at {x}", at(pc), at(pd)),
            (false, false) => format!("the outline or a hole crosses itself or another at {x}"),
        });
    }
    // A line that runs out through a corner crosses no edge: its middle says where it went.
    for (&(a, b), _) in pieces.iter().filter(|(_, (_, lines))| *lines > 0) {
        let (pa, pb) = (corner(a), corner(b));
        if let Some(why) = place((pa + pb) * 0.5) {
            return Err(format!("the line from {} to {} runs {why}", at(pa), at(pb)));
        }
    }

    let mut mesh = Mesh::sweep(g.clone(), pts.clone())?;
    let all = mesh.interior();
    mesh.legalize(all)?;
    for &(u, v) in pieces.keys() {
        mesh.enforce(u, v)?;
    }
    let all = mesh.interior();
    mesh.legalize(all)?;
    let all = mesh.interior();
    mesh.settle(all)?;
    let rims: HashSet<(usize, usize)> = pieces.iter().filter(|(_, (ring, _))| *ring).map(|(k, _)| *k).collect();
    mesh.inside = mesh.inside(&rims);
    Ok(Net {
        outline: outline.to_vec(),
        holes: holes.to_vec(),
        lines: lines.to_vec(),
        order: (0..pts.len()).collect(),
        mesh,
        pieces,
        lo,
        apart,
    })
}

/// The edges no triangle may cross, by [`key`]: whether each is the outline's or a hole's, and how many lines run over it.
type Pieces = BTreeMap<(usize, usize), (bool, usize)>;

/// The most of its corners an edit may change, one in this many, before all of it is triangulated anew.
const SHARE: usize = 20;

/// A triangulation kept with what a change to it needs: the triangles of the corners' whole hull, and the edges none may
/// cross.
#[derive(Clone, Debug)]
pub struct Net {
    outline: Vec<P2>,
    holes: Vec<Vec<P2>>,
    lines: Vec<(P2, P2)>,
    mesh: Mesh,
    pieces: Pieces,
    /// Its corners by place, west to east and then south to north: the mesh's own numbers stay a corner's as others come
    /// and go.
    order: Vec<usize>,
    /// The south-west the grid counts from.
    lo: P2,
    /// Every place given is a corner of its own.
    apart: bool,
}

impl Net {
    /// The triangulation of a region ([`constrained`]), kept.
    pub fn new(outline: &[P2], holes: &[Vec<P2>], points: &[P2], lines: &[(P2, P2)]) -> Result<Net, String> {
        net(outline, holes, points, lines, MAX_CORNERS)
    }

    /// Its triangles inside the region, as [`constrained`] gives them.
    pub fn triangulation(&self) -> Triangulation {
        let mut rank = vec![0usize; self.mesh.place.len()];
        for (n, &i) in self.order.iter().enumerate() {
            if let Some(r) = rank.get_mut(i) {
                *r = n;
            }
        }
        let points = self.order.iter().map(|&i| self.mesh.at_place(i)).collect();
        let mut triangles: Vec<[usize; 3]> = self
            .mesh
            .tris
            .iter()
            .zip(&self.mesh.inside)
            .filter(|(_, keep)| **keep)
            .map(|(t, _)| {
                let t = t.map(|i| rank.get(i).copied().unwrap_or_default());
                let k = (0..3).min_by_key(|&k| t[k]).unwrap_or(0);
                [t[k], t[(k + 1) % 3], t[(k + 2) % 3]]
            })
            .collect();
        triangles.sort_unstable();
        Triangulation { points, triangles }
    }

    /// How many corners it has.
    pub fn corners(&self) -> usize {
        self.order.len()
    }

    /// This with `points` and `lines` in place of its own, triangulated only round what changed: the same triangles
    /// [`Net::new`] gives for them. None when that takes all of it anew, or when there is something to refuse, which
    /// [`Net::new`] says: another outline or hole, a change on one's edge, corners so near that they become one, or more
    /// than one in [`SHARE`] of its corners changed.
    pub fn edited(&self, outline: &[P2], holes: &[Vec<P2>], points: &[P2], lines: &[(P2, P2)]) -> Option<Net> {
        if !self.apart || outline != self.outline || holes != self.holes {
            return None;
        }
        let rings = || std::iter::once(outline).chain(holes.iter().map(Vec::as_slice));
        let mut now: Vec<P2> = rings().flatten().chain(points).chain(lines.iter().flat_map(|(a, b)| [a, b])).copied().collect();
        if now.len() > 4 * MAX_CORNERS || now.iter().any(|p| !p.is_finite() || p.0.abs() > MAX_COORD || p.1.abs() > MAX_COORD) {
            return None;
        }
        now.sort_by(by_place);
        now.dedup();
        if now.len() > MAX_CORNERS {
            return None;
        }

        // The corners gone and those come, both lists being in order.
        let (mut gone, mut come) = (Vec::new(), Vec::new());
        let (mut old, mut new) = (self.order.iter().copied().peekable(), now.iter().copied().peekable());
        loop {
            let was = match (old.peek(), new.peek()) {
                (None, None) => break,
                (Some(&i), Some(q)) => by_place(&self.mesh.at_place(i), q),
                (Some(_), None) => std::cmp::Ordering::Less,
                (None, Some(_)) => std::cmp::Ordering::Greater,
            };
            match was {
                std::cmp::Ordering::Less => gone.extend(old.next()),
                std::cmp::Ordering::Greater => come.extend(new.next()),
                std::cmp::Ordering::Equal => {
                    old.next();
                    new.next();
                }
            }
            if gone.len() + come.len() > now.len() / SHARE + 2 {
                return None;
            }
        }
        let moved: Vec<P2> = gone.iter().map(|&i| self.mesh.at_place(i)).chain(come.iter().copied()).collect();
        let near = |a: P2, b: P2| moved.iter().any(|&p| geom::dist_to_segment(p, a, b) <= TOL);
        if rings().any(|r| geom::ring_edges(r).any(|(a, b)| near(a, b))) {
            return None;
        }
        // In the region, and more than `TOL` from every other corner.
        let alone = |p: P2| {
            let from = now.partition_point(|q| q.0 < p.0 - TOL);
            now.iter().skip(from).take_while(|q| q.0 <= p.0 + TOL).filter(|q| q.dist(p) <= TOL).count() == 1
        };
        let within = |p: P2| geom::contains(outline, p) && !holes.iter().any(|h| geom::contains(h, p));
        if !come.iter().all(|&p| alone(p) && within(p)) {
            return None;
        }

        // Corners taken out leave their numbers behind: past as many as there are corners, all of it anew, without them.
        if self.mesh.at.len() > 2 * self.order.len() + 1000 {
            return None;
        }
        let mut net = self.clone();
        (net.mesh.flips, net.mesh.watch) = (0, true);
        // The lines gone, those come, and those a corner gone or come lies on: taken off with the corners as they were, and
        // laid again with the corners as they are.
        let mut left: HashMap<LineKey, usize> = HashMap::new();
        for l in lines {
            *left.entry(line_key(l)).or_default() += 1;
        }
        let (mut off, mut on) = (Vec::new(), Vec::new());
        for l in &self.lines {
            match left.get_mut(&line_key(l)).filter(|n| **n > 0) {
                Some(n) => {
                    *n -= 1;
                    if near(l.0, l.1) {
                        off.push(*l);
                        on.push(*l);
                    }
                }
                None => off.push(*l),
            }
        }
        for l in lines {
            if let Some(n) = left.get_mut(&line_key(l)).filter(|n| **n > 0) {
                *n -= 1;
                on.push(*l);
            }
        }
        for l in &off {
            for (a, b) in net.cut(*l)? {
                let k = key(a, b);
                let piece = net.pieces.get_mut(&k)?;
                piece.1 = piece.1.checked_sub(1)?;
                if *piece == (false, 0) {
                    net.pieces.remove(&k);
                    net.mesh.fixed.remove(&k);
                    net.mesh.touched.push(k);
                }
            }
        }
        for &v in &gone {
            net.mesh.take_out(v)?;
        }
        let mut start = 0;
        let mut fresh = Vec::new();
        for &p in &come {
            let g = (((p.0 - net.lo.0) / GRID).round() as i64, ((p.1 - net.lo.1) / GRID).round() as i64);
            fresh.push(net.mesh.put_in(g, p, &mut start)?);
        }
        let away: HashSet<usize> = gone.into_iter().collect();
        net.order.retain(|i| !away.contains(i));
        for v in fresh {
            let p = net.mesh.at_place(v);
            let at = net.order.partition_point(|&i| by_place(&net.mesh.at_place(i), &p).is_lt());
            net.order.insert(at, v);
        }
        let stack = net.mesh.touched.clone();
        net.mesh.legalize(stack).ok()?;

        for l in &on {
            for (a, b) in net.cut(*l)? {
                let k = key(a, b);
                let (pa, pb) = (net.mesh.pt(a), net.mesh.pt(b));
                let middle = (net.mesh.at_place(a) + net.mesh.at_place(b)) * 0.5;
                let on_ring = || rings().any(|r| geom::ring_edges(r).any(|(c, d)| geom::dist_to_segment(middle, c, d) <= TOL));
                if !(within(middle) || on_ring()) || net.pieces.keys().any(|&(c, d)| crosses(pa, pb, net.mesh.pt(c), net.mesh.pt(d))) {
                    return None;
                }
                net.pieces.entry(k).or_default().1 += 1;
                net.mesh.enforce(a, b).ok()?;
                net.mesh.touched.push(k);
            }
        }
        let stack = net.mesh.touched.clone();
        net.mesh.legalize(stack).ok()?;
        let stack = std::mem::take(&mut net.mesh.touched);
        net.mesh.settle(stack).ok()?;
        net.mesh.touched.clear();
        net.mesh.watch = false;
        net.lines = lines.to_vec();
        Some(net)
    }

    /// The edges line `l` is cut into at the corners on it; none when an end is no corner, or it has no length.
    fn cut(&self, l: (P2, P2)) -> Option<Vec<(usize, usize)>> {
        let corner = |p: P2| {
            let at = self.order.partition_point(|&i| by_place(&self.mesh.at_place(i), &p).is_lt());
            self.order.get(at).copied().filter(|&i| self.mesh.at_place(i) == p)
        };
        let (a, b) = (corner(l.0)?, corner(l.1)?);
        if a == b || l.0.dist(l.1) <= TOL {
            return None;
        }
        let (x0, x1) = (l.0.0.min(l.1.0) - TOL, l.0.0.max(l.1.0) + TOL);
        let from = self.order.partition_point(|&i| self.mesh.at_place(i).0 < x0);
        let mut on: Vec<(f64, usize)> = self
            .order
            .iter()
            .skip(from)
            .map(|&i| (i, self.mesh.at_place(i)))
            .take_while(|(_, p)| p.0 <= x1)
            .filter(|&(i, p)| i != a && i != b && geom::dist_to_segment(p, l.0, l.1) <= TOL)
            .map(|(i, p)| (geom::param_on_segment(p, l.0, l.1), i))
            .collect();
        on.sort_by(|x, y| x.0.total_cmp(&y.0));
        let chain: Vec<usize> = std::iter::once(a).chain(on.into_iter().map(|(_, i)| i)).chain(std::iter::once(b)).collect();
        Some(chain.windows(2).map(|w| (w[0], w[1])).collect())
    }
}

/// West to east, then south to north.
fn by_place(a: &P2, b: &P2) -> std::cmp::Ordering {
    // A zero has one place, whatever its sign.
    (a.0 + 0.0).total_cmp(&(b.0 + 0.0)).then((a.1 + 0.0).total_cmp(&(b.1 + 0.0)))
}

/// A line's ends to the bit, for telling whether it is still there.
type LineKey = [u64; 4];

fn line_key((a, b): &(P2, P2)) -> LineKey {
    [a.0, a.1, b.0, b.1].map(f64::to_bits)
}

/// The most a region is scaled up to be triangulated: enough to bring [`TOL`] down to the shortest line a sketch may have
/// (`sketch::JOIN`).
const MAX_SCALE: f64 = TOL / crate::sketch::JOIN;

/// What lies inside `outline` and outside `holes`, as pieces to fill or build on: the outline as it is when nothing cuts it,
/// else the constrained triangulation's triangles. They meet corner to corner, so no crack shows between them where they're
/// filled, and none is left out for being thin. A region with corners nearer than ten times [`TOL`] is triangulated scaled
/// up first (as far as [`MAX_ACROSS`] lets it, at most [`MAX_SCALE`]), so a detail down to `sketch::JOIN` keeps its shape;
/// any other, as it is first and scaled up when that's refused. Where the triangles still miss some of the area (a hole
/// over or along the outline's edge, more than [`MAX_CORNERS`] corners), the outline cut by each hole in turn
/// (`walls::minus`), which leaves slivers round finely curved holes and leaves out those under a square millimetre.
pub fn pieces(outline: &[P2], holes: &[Vec<P2>]) -> Vec<Vec<P2>> {
    if holes.is_empty() {
        return vec![outline.to_vec()];
    }
    let rings = || std::iter::once(outline).chain(holes.iter().map(Vec::as_slice));
    let (lo, hi) = rings().flatten().fold((P2(f64::INFINITY, f64::INFINITY), P2(f64::NEG_INFINITY, f64::NEG_INFINITY)), |(lo, hi), p| {
        (P2(lo.0.min(p.0), lo.1.min(p.1)), P2(hi.0.max(p.0), hi.1.max(p.1)))
    });
    let across = (hi.0 - lo.0).max(hi.1 - lo.1);
    // A power of ten, so the corners scaled stay as round as they were.
    let most = if across > 0.0 { (MAX_ACROSS / 10.0 / across).clamp(1.0, MAX_SCALE) } else { 1.0 };
    let most = 10f64.powi(most.log10().floor() as i32);
    let fine = rings().flat_map(geom::ring_edges).any(|(a, b)| a.dist(b) < 10.0 * TOL);
    let scales = if fine { [most, 1.0] } else { [1.0, most] };
    let whole = geom::area(outline).abs() - holes.iter().map(|h| geom::area(h).abs()).sum::<f64>();
    for (n, &k) in scales.iter().enumerate() {
        if n > 0 && k == scales[0] {
            break;
        }
        let there = |p: &P2| P2((p.0 - lo.0) * k, (p.1 - lo.1) * k);
        let back = |p: P2| P2(lo.0 + p.0 / k, lo.1 + p.1 / k);
        let scaled: Vec<Vec<P2>> = holes.iter().map(|h| h.iter().map(there).collect()).collect();
        let Ok(t) = constrained(&outline.iter().map(there).collect::<Vec<_>>(), &scaled, &[], &[]) else { continue };
        let points: Vec<P2> = t.points.iter().map(|p| back(*p)).collect();
        let corner = |i: usize| points.get(i).copied().unwrap_or_default();
        let tris: Vec<Vec<P2>> = t.triangles.iter().map(|k| k.map(corner).to_vec()).collect();
        let area: f64 = tris.iter().map(|r| geom::area(r).abs()).sum();
        // As near as the original's millimetre squared, in the region's own units.
        if (area - whole).abs() <= (1.0 + whole.abs() * k * k * 1e-9) / (k * k) {
            return tris;
        }
    }
    holes.iter().fold(vec![outline.to_vec()], |parts, hole| crate::walls::minus(&parts, hole))
}

/// The triangles of `t` made into fewer pieces where neighbours lie in one plane: two that share an edge are one when
/// `on(plane, corner)` holds for each one's plane and each corner of the other. Each piece is the loops round it in
/// plan, its outline counter-clockwise first and then its holes clockwise, with its first triangle's plane (`planes`
/// has one for each triangle). A piece whose edges don't make one such outline (it touches itself at a corner) stays its
/// triangles. In order of the triangles they start from.
pub fn merge<P: Copy>(t: &Triangulation, planes: &[P], on: &dyn Fn(&P, usize) -> bool) -> Vec<(Vec<Vec<P2>>, P)> {
    let corner = |i: usize| t.points.get(i).copied().unwrap_or_default();
    let tris: Vec<([usize; 3], P)> = t.triangles.iter().zip(planes).map(|(k, p)| (*k, *p)).collect();
    let edges = Ways::of(t);
    // Each triangle's way to the first of its piece: union-find.
    let mut root: Vec<usize> = (0..tris.len()).collect();
    for (n, (k, p)) in tris.iter().enumerate() {
        for (a, b) in sides(*k) {
            let Some(m) = edges.round(b, a).filter(|&m| m > n) else { continue };
            let Some((other, q)) = tris.get(m) else { continue };
            if other.iter().all(|&v| on(p, v)) && k.iter().all(|&v| on(q, v)) {
                let (x, y) = (find(&mut root, n), find(&mut root, m));
                if let Some(r) = root.get_mut(x.max(y)) {
                    *r = x.min(y);
                }
            }
        }
    }
    // Only the pieces of more than one are gathered: most of a survey's triangles lie in a plane of their own.
    let mut groups: HashMap<usize, Vec<usize>, ByEdge> = HashMap::default();
    for n in 0..tris.len() {
        let r = find(&mut root, n);
        if r != n {
            groups.entry(r).or_insert_with(|| vec![r]).push(n);
        }
    }
    let mut out = Vec::with_capacity(tris.len());
    for (n, &(alone, plane)) in tris.iter().enumerate() {
        if root.get(n) != Some(&n) {
            continue;
        }
        let Some(members) = groups.get(&n) else {
            out.push((vec![alone.map(corner).to_vec()], plane));
            continue;
        };
        let mine: HashSet<(usize, usize)> = members.iter().filter_map(|&n| tris.get(n)).flat_map(|(k, _)| sides(*k)).collect();
        let mut next: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
        for &(a, b) in mine.iter().filter(|(a, b)| !mine.contains(&(*b, *a))) {
            next.entry(a).or_default().push(b);
        }
        let traced = (next.values().all(|v| v.len() == 1)).then(|| {
            let mut loops: Vec<Vec<P2>> = Vec::new();
            let mut used = HashSet::new();
            for &start in next.keys() {
                let mut ring = Vec::new();
                let mut v = start;
                while used.insert(v) {
                    ring.push(corner(v));
                    match next.get(&v).and_then(|n| n.first()) {
                        Some(&w) => v = w,
                        None => break,
                    }
                }
                if ring.len() >= 3 {
                    loops.push(ring);
                }
            }
            loops
        });
        let outlines = traced.as_ref().map_or(0, |ls| ls.iter().filter(|l| geom::area(l) > 0.0).count());
        match traced {
            Some(mut loops) if outlines == 1 => {
                loops.sort_by(|a, b| geom::area(b).total_cmp(&geom::area(a)));
                out.push((loops, plane));
            }
            _ => out.extend(members.iter().filter_map(|&n| tris.get(n)).map(|(k, p)| (vec![k.map(corner).to_vec()], *p))),
        }
    }
    out
}

/// The triangles by the edges they run round, looked up by an edge's first corner: a corner has few.
struct Ways {
    /// Where each corner's ways begin in `ways`, and where the last's end.
    starts: Vec<usize>,
    /// Each way's other corner, and its triangle.
    ways: Vec<(usize, usize)>,
}

impl Ways {
    fn of(t: &Triangulation) -> Ways {
        let mut starts = vec![0usize; t.points.len() + 1];
        let each = || t.triangles.iter().enumerate().flat_map(|(n, k)| sides(*k).map(|(a, b)| (a, b, n)));
        for (a, ..) in each() {
            if let Some(s) = starts.get_mut(a + 1) {
                *s += 1;
            }
        }
        let mut sum = 0;
        for s in &mut starts {
            sum += *s;
            *s = sum;
        }
        let (mut next, mut ways) = (starts.clone(), vec![(usize::MAX, usize::MAX); sum]);
        for (a, b, n) in each() {
            if let Some(at) = next.get_mut(a)
                && let Some(way) = ways.get_mut(*at)
            {
                *way = (b, n);
                *at += 1;
            }
        }
        Ways { starts, ways }
    }

    /// The triangle that runs from corner `a` to corner `b`.
    fn round(&self, a: usize, b: usize) -> Option<usize> {
        let (from, to) = (*self.starts.get(a)?, *self.starts.get(a + 1)?);
        self.ways.get(from..to)?.iter().rev().find(|(end, _)| *end == b).map(|(_, n)| *n)
    }
}

/// The first triangle of `x`'s piece, the way to it shortened for next time.
fn find(root: &mut [usize], x: usize) -> usize {
    let mut first = x;
    while let Some(&up) = root.get(first).filter(|&&up| up != first) {
        first = up;
    }
    let mut y = x;
    while let Some(&up) = root.get(y).filter(|&&up| up != y) {
        if let Some(slot) = root.get_mut(y) {
            *slot = first;
        }
        y = up;
    }
    first
}

/// A point as messages give it, to the millimetre.
fn at(p: P2) -> String {
    format!("({:.0}, {:.0})", p.0, p.1)
}

/// An edge as a key: its corners, the lower first.
fn key(a: usize, b: usize) -> (usize, usize) {
    (a.min(b), a.max(b))
}

/// The corners so far, each more than `TOL` from the rest, found by the millimetre square they're in.
#[derive(Default)]
struct Corners {
    points: Vec<P2>,
    cells: HashMap<(i64, i64), Vec<usize>>,
}

impl Corners {
    fn cell(p: P2) -> (i64, i64) {
        ((p.0 / TOL).floor() as i64, (p.1 / TOL).floor() as i64)
    }

    /// The first corner within `TOL` of `p`.
    fn find(&self, p: P2) -> Option<usize> {
        let (x, y) = Corners::cell(p);
        (x - 1..=x + 1)
            .flat_map(|i| (y - 1..=y + 1).map(move |j| (i, j)))
            .filter_map(|c| self.cells.get(&c))
            .flatten()
            .copied()
            .filter(|&i| self.points.get(i).is_some_and(|q| q.dist(p) <= TOL))
            .min()
    }

    fn add(&mut self, p: P2) {
        if self.find(p).is_none() {
            self.cells.entry(Corners::cell(p)).or_default().push(self.points.len());
            self.points.push(p);
        }
    }
}

/// The edge from corner `a` to corner `b` cut at every other corner within `TOL` of it, in order along it. `pts` are in
/// order of x.
fn cut((a, b): (usize, usize), pts: &[P2]) -> Vec<(usize, usize)> {
    let (Some(&pa), Some(&pb)) = (pts.get(a), pts.get(b)) else { return Vec::new() };
    let (x0, x1) = (pa.0.min(pb.0) - TOL, pa.0.max(pb.0) + TOL);
    let from = pts.partition_point(|p| p.0 < x0);
    let mut on: Vec<(f64, usize)> = (from..pts.len())
        .zip(&pts[from..])
        .take_while(|(_, p)| p.0 <= x1)
        .filter(|&(i, p)| i != a && i != b && geom::dist_to_segment(*p, pa, pb) <= TOL)
        .map(|(i, p)| (geom::param_on_segment(*p, pa, pb), i))
        .collect();
    on.sort_by(|x, y| x.0.total_cmp(&y.0).then(x.1.cmp(&y.1)));
    let chain: Vec<usize> = std::iter::once(a).chain(on.into_iter().map(|(_, i)| i)).chain(std::iter::once(b)).collect();
    chain.windows(2).map(|w| (w[0], w[1])).collect()
}

/// An edge no triangle may cross: its corners, and whether it's a line's.
type Fixed = (usize, usize, bool);

/// Two of the edges that cross; none when no two do. Edges that meet at a corner don't cross, and a corner on an edge has
/// cut it already, so only a proper crossing is left to find. Swept west to east: an edge is checked against those that
/// start before it ends.
fn crossing(pieces: &Pieces, grid: &impl Fn(usize) -> G) -> Option<(Fixed, Fixed)> {
    // Each edge with its box: west, east, south, north.
    let mut boxed: Vec<((i64, i64, i64, i64), Fixed)> = pieces
        .iter()
        .map(|(&(a, b), &(_, lines))| {
            let (p, q) = (grid(a), grid(b));
            ((p.0.min(q.0), p.0.max(q.0), p.1.min(q.1), p.1.max(q.1)), (a, b, lines > 0))
        })
        .collect();
    boxed.sort_unstable_by_key(|&((w, _, s, _), (a, b, _))| (w, s, a, b));
    for (n, &((_, east, south, north), (a, b, line_ab))) in boxed.iter().enumerate() {
        for &((w, _, s, nn), (c, d, line_cd)) in &boxed[n + 1..] {
            if w > east {
                break;
            }
            if s <= north && nn >= south && crosses(grid(a), grid(b), grid(c), grid(d)) {
                return Some(((a, b, line_ab), (c, d, line_cd)));
            }
        }
    }
    None
}

/// A corner on the grid: whole hundredths of a millimetre east and north of the region's south-west.
type G = (i64, i64);

/// Twice the area of triangle `a`, `b`, `c`: positive counter-clockwise, zero in a line. Exact: the corners lie within
/// `MAX_ACROSS` of each other, 1e9 grid steps, so each product is under 1e18.
fn orient(a: G, b: G, c: G) -> i128 {
    let w = |p: G| (i128::from(p.0) - i128::from(a.0), i128::from(p.1) - i128::from(a.1));
    let ((bx, by), (cx, cy)) = (w(b), w(c));
    bx * cy - by * cx
}

/// Positive when `d` lies inside the circle through counter-clockwise `a`, `b`, `c`; zero on it. Exact: each of the three
/// terms is under 4e36, well within an `i128`.
fn incircle(a: G, b: G, c: G, d: G) -> i128 {
    let w = |p: G| {
        let (x, y) = (i128::from(p.0) - i128::from(d.0), i128::from(p.1) - i128::from(d.1));
        (x, y, x * x + y * y)
    };
    let ((ax, ay, al), (bx, by, bl), (cx, cy, cl)) = (w(a), w(b), w(c));
    al * (bx * cy - cx * by) + bl * (cx * ay - ax * cy) + cl * (ax * by - bx * ay)
}

/// Whether `p`–`q` and `r`–`s` cross, each strictly between its ends.
fn crosses(p: G, q: G, r: G, s: G) -> bool {
    orient(p, q, r).signum() * orient(p, q, s).signum() < 0 && orient(r, s, p).signum() * orient(r, s, q).signum() < 0
}

/// A triangle's edges, each the way round it runs.
fn sides(t: [usize; 3]) -> [(usize, usize); 3] {
    [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])]
}

/// What a triangulation says when it can't go on: it never should.
fn broke() -> String {
    "the triangulation broke: please report it, with the outline, the points and the lines".into()
}

/// The hash of an edge of the mesh, or of a crease by its ends: a quick one. The mesh's numbers are its own; a crease's ends
/// are given, and places picked to collide would make a drawing slow, never wrong.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct EdgeHash(u64);

impl std::hash::Hasher for EdgeHash {
    fn finish(&self) -> u64 {
        self.0 ^ (self.0 >> 29)
    }

    fn write(&mut self, bytes: &[u8]) {
        bytes.iter().for_each(|b| self.write_usize(usize::from(*b)));
    }

    fn write_i64(&mut self, n: i64) {
        self.write_usize(n as usize);
    }

    fn write_usize(&mut self, n: usize) {
        self.0 = (self.0.rotate_left(23) ^ n as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    }
}

pub(crate) type ByEdge = std::hash::BuildHasherDefault<EdgeHash>;

/// Triangles over corners on the grid, and for each edge, the way a triangle runs round it, that triangle.
#[derive(Clone, Debug)]
struct Mesh {
    at: Vec<G>,
    /// Each corner's place as given, which puts them in order.
    place: Vec<P2>,
    tris: Vec<[usize; 3]>,
    /// Whether each triangle lies in the region: a flip never crosses a rim, so its two keep it.
    inside: Vec<bool>,
    edges: HashMap<(usize, usize), usize, ByEdge>,
    /// A triangle at each corner, to start from there; one that no longer is one says nothing.
    beside: Vec<usize>,
    /// The edges no flip may take away: the outline's, the holes' and the lines', by `key`.
    fixed: HashSet<(usize, usize), ByEdge>,
    flips: usize,
    /// The edges of each triangle an edit made, for looking at again; `watch`ed only while one goes on.
    touched: Vec<(usize, usize)>,
    watch: bool,
}

impl Mesh {
    fn pt(&self, i: usize) -> G {
        self.at.get(i).copied().unwrap_or_default()
    }

    fn at_place(&self, i: usize) -> P2 {
        self.place.get(i).copied().unwrap_or_default()
    }

    /// Triangle `t` made `new`, its edges led to it.
    fn set(&mut self, t: usize, new: [usize; 3]) {
        if let Some(slot) = self.tris.get_mut(t) {
            *slot = new;
        }
        self.lies_at(new, t);
        for e in sides(new) {
            self.edges.insert(e, t);
            if self.watch {
                self.touched.push(key(e.0, e.1));
            }
        }
    }

    /// Triangle `t`, `of` these corners, told to each of them.
    fn lies_at(&mut self, of: [usize; 3], t: usize) {
        for i in of {
            if self.beside.len() <= i {
                self.beside.resize(self.at.len().max(i + 1), usize::MAX);
            }
            if let Some(slot) = self.beside.get_mut(i) {
                *slot = t;
            }
        }
    }

    /// The first edge the way from `u` to `v` crosses: across from `u` in the triangle at `u` whose corner holds the way.
    /// Its first end lies to the right of the way, its second to the left. The triangles round `u` are gone through, one
    /// way and then the other from the hull; all there are, where none of them is known.
    fn way_out(&self, u: usize, v: usize) -> Option<(usize, usize)> {
        let (pu, pv) = (self.pt(u), self.pt(v));
        let across = |t: usize| {
            let t = self.tris.get(t)?;
            let k = t.iter().position(|&x| x == u)?;
            Some((t[(k + 1) % 3], t[(k + 2) % 3]))
        };
        let holds = |(a, b): (usize, usize)| orient(pu, self.pt(a), pv) > 0 && orient(pu, pv, self.pt(b)) > 0;
        if let Some(&first) = self.beside.get(u)
            && across(first).is_some()
        {
            for left in [true, false] {
                let mut t = first;
                for _ in 0..self.tris.len() {
                    let Some((a, b)) = across(t) else { break };
                    if holds((a, b)) {
                        return Some((a, b));
                    }
                    match self.edges.get(&if left { (u, b) } else { (a, u) }) {
                        Some(&next) if next != first => t = next,
                        _ => break,
                    }
                }
            }
            return None;
        }
        (0..self.tris.len()).filter_map(across).find(|e| holds(*e))
    }

    /// Corner `v` taken out, and the hole it leaves filled with triangles of the corners round it, not yet Delaunay. None
    /// when it lies on the hull or an edge that stays ends at it.
    fn take_out(&mut self, v: usize) -> Option<()> {
        let first = self.tris.iter().position(|t| t.contains(&v))?;
        // Round it counter-clockwise: each triangle at it, and the corner the next starts from.
        let (mut ring, mut slots) = (Vec::new(), Vec::new());
        let mut t = first;
        loop {
            let tri = self.tris.get(t).copied()?;
            let k = tri.iter().position(|&x| x == v)?;
            let (a, b) = (tri[(k + 1) % 3], tri[(k + 2) % 3]);
            if self.fixed.contains(&key(v, a)) || ring.len() > self.tris.len() {
                return None;
            }
            ring.push(a);
            slots.push(t);
            t = *self.edges.get(&(v, b))?;
            if t == first {
                break;
            }
        }
        for &t in &slots {
            for e in sides(self.tris.get(t).copied()?) {
                self.edges.remove(&e);
            }
        }
        // Ears off the ring, each empty of its other corners, until a triangle is left.
        let mut slots = slots.into_iter();
        while ring.len() >= 3 {
            let n = ring.len();
            let ear = (0..n).find(|&i| {
                let (a, b, c) = (ring[(i + n - 1) % n], ring[i], ring[(i + 1) % n]);
                let [pa, pb, pc] = [a, b, c].map(|x| self.pt(x));
                orient(pa, pb, pc) > 0
                    && ring.iter().filter(|x| ![a, b, c].contains(*x)).all(|&x| {
                        let p = self.pt(x);
                        orient(pa, pb, p) < 0 || orient(pb, pc, p) < 0 || orient(pc, pa, p) < 0
                    })
            })?;
            let new = [ring[(ear + n - 1) % n], ring[ear], ring[(ear + 1) % n]];
            self.set(slots.next()?, new);
            ring.remove(ear);
            if n == 3 {
                break;
            }
        }
        // Two triangles fewer than there were: their places taken by the last ones.
        let mut spare: Vec<usize> = slots.collect();
        spare.sort_unstable();
        for t in spare.into_iter().rev() {
            let last = self.tris.len().checked_sub(1)?;
            self.tris.swap_remove(t);
            self.inside.swap_remove(t);
            if t < last {
                let moved = self.tris.get(t).copied()?;
                self.lies_at(moved, t);
                for e in sides(moved) {
                    self.edges.insert(e, t);
                }
            }
        }
        Some(())
    }

    /// A corner at `g` put in: the triangle it lies in made three, or the two whose edge it lies on made four, not yet
    /// Delaunay. `start` is a triangle to look from, and then one at it. None off the hull, or on an edge that stays.
    fn put_in(&mut self, g: G, place: P2, start: &mut usize) -> Option<usize> {
        let t = self.holding(g, *start)?;
        let tri = self.tris.get(t).copied()?;
        let keep = self.inside.get(t).copied()?;
        let v = self.at.len();
        let on = sides(tri).into_iter().find(|&(a, b)| orient(self.pt(a), self.pt(b), g) == 0);
        if tri.iter().any(|&i| self.pt(i) == g) {
            return None;
        }
        let across = match on {
            Some((a, b)) if self.fixed.contains(&key(a, b)) => return None,
            Some((a, b)) => Some((a, b, self.apex(b, a)?)),
            None => None,
        };
        self.at.push(g);
        self.place.push(place);
        match across {
            None => {
                let [(a, b), (c, d), (e, f)] = sides(tri);
                self.set(t, [a, b, v]);
                for new in [[c, d, v], [e, f, v]] {
                    self.push(new, keep);
                }
            }
            Some((a, b, (u, d))) => {
                let c = tri.into_iter().find(|&x| x != a && x != b)?;
                self.edges.remove(&(a, b));
                self.edges.remove(&(b, a));
                self.set(t, [b, c, v]);
                self.push([c, a, v], keep);
                self.set(u, [a, d, v]);
                self.push([d, b, v], keep);
            }
        }
        *start = t;
        Some(v)
    }

    /// One more triangle, in the region or not.
    fn push(&mut self, new: [usize; 3], inside: bool) {
        self.tris.push(new);
        self.inside.push(inside);
        self.set(self.tris.len() - 1, new);
    }

    /// The triangle holding `g`, its edges too: walked to from `start`, each step across an edge that has it on the other
    /// side; looked for among them all when the walk goes round.
    fn holding(&self, g: G, start: usize) -> Option<usize> {
        let beyond = |t: usize| {
            let tri = self.tris.get(t)?;
            sides(*tri).into_iter().find(|&(a, b)| orient(self.pt(a), self.pt(b), g) < 0)
        };
        let mut t = start.min(self.tris.len().checked_sub(1)?);
        for _ in 0..self.tris.len() {
            match beyond(t) {
                None => return Some(t),
                Some((a, b)) => match self.edges.get(&(b, a)) {
                    Some(&next) => t = next,
                    None => return None,
                },
            }
        }
        (0..self.tris.len()).find(|&t| beyond(t).is_none())
    }

    fn add(&mut self, t: [usize; 3]) {
        let k = self.tris.len();
        self.lies_at(t, k);
        for e in sides(t) {
            self.edges.insert(e, k);
        }
        self.tris.push(t);
    }

    /// The convex hull of the corners triangulated, by a sweep across them: each corner in turn, past all before it,
    /// joined to every edge of the hull it sees, and made Delaunay with what is there, so that the next finds no long thin
    /// triangles to undo. The way it goes lies along no row or column of a grid of heights, whichever of a few ways the
    /// grid is turned: where a whole column comes at once, each corner of it is joined to all of the column before.
    fn sweep(at: Vec<G>, place: Vec<P2>) -> Result<Mesh, String> {
        let mut order: Vec<usize> = (0..at.len()).collect();
        let along = |g: G| i128::from(g.0) * 987 + i128::from(g.1) * 377;
        order.sort_by_cached_key(|&i| at.get(i).map(|g| (along(*g), *g)));
        let mut m = Mesh {
            at,
            place,
            tris: Vec::new(),
            inside: Vec::new(),
            edges: HashMap::default(),
            beside: Vec::new(),
            fixed: HashSet::default(),
            flips: 0,
            touched: Vec::new(),
            watch: false,
        };
        let (Some(&o0), Some(&o1)) = (order.first(), order.get(1)) else { return Err("the outline has no area".into()) };
        let Some(k) = (2..order.len()).find(|&k| orient(m.pt(o0), m.pt(o1), m.pt(order[k])) != 0) else {
            return Err("the outline has no area: its corners lie on one line".into());
        };
        // Corners in a line, then one off it: a fan of triangles from it to the line.
        let (run, apex) = (order[..k].to_vec(), order[k]);
        for w in run.windows(2) {
            let (a, b) = (w[0], w[1]);
            if orient(m.pt(a), m.pt(b), m.pt(apex)) > 0 { m.add([a, b, apex]) } else { m.add([b, a, apex]) }
        }
        let last = run.last().copied().unwrap_or(o0);
        let mut hull: Vec<usize> = if orient(m.pt(o0), m.pt(last), m.pt(apex)) > 0 { run } else { run.into_iter().rev().collect() };
        hull.push(apex);
        for &q in &order[k + 1..] {
            let (n, pq) = (hull.len(), m.pt(q));
            let seen: Vec<bool> = (0..n).map(|i| orient(m.pt(hull[i]), m.pt(hull[(i + 1) % n]), pq) < 0).collect();
            let Some(s) = (0..n).find(|&i| seen[i] && !seen[(i + n - 1) % n]) else { return Err(broke()) };
            let mut r = 0;
            let mut look = Vec::new();
            while r < n && seen[(s + r) % n] {
                let (a, b) = (hull[(s + r + 1) % n], hull[(s + r) % n]);
                m.add([a, b, q]);
                look.push((a, b));
                r += 1;
            }
            if r == n {
                return Err(broke());
            }
            m.legalize(look)?;
            // The hull from the last edge it sees round to the first, then the new corner.
            let mut next: Vec<usize> = (0..=n - r).map(|i| hull[(s + r + i) % n]).collect();
            next.push(q);
            hull = next;
        }
        Ok(m)
    }

    /// The triangle with edge `a`→`b`, and its third corner.
    fn apex(&self, a: usize, b: usize) -> Option<(usize, usize)> {
        let &t = self.edges.get(&(a, b))?;
        let c = self.tris.get(t)?.iter().copied().find(|&x| x != a && x != b)?;
        Some((t, c))
    }

    /// Every edge between two triangles, by `key`, in order.
    fn interior(&self) -> Vec<(usize, usize)> {
        let mut v: Vec<(usize, usize)> = self.edges.keys().filter(|&&(a, b)| a < b && self.edges.contains_key(&(b, a))).copied().collect();
        v.sort_unstable();
        v
    }

    /// The edge between `a` and `b` turned to join the two corners across it, when the four make a convex quadrilateral.
    fn flip(&mut self, a: usize, b: usize) -> Result<bool, String> {
        let (Some((t1, c)), Some((t2, d))) = (self.apex(a, b), self.apex(b, a)) else { return Ok(false) };
        let [pa, pb, pc, pd] = [a, b, c, d].map(|v| self.pt(v));
        if !(orient(pc, pd, pa) < 0 && orient(pc, pd, pb) > 0) {
            return Ok(false);
        }
        self.flips += 1;
        if self.flips > MAX_FLIPS {
            return Err("it takes too many steps to triangulate: fewer points or lines would do it".into());
        }
        for e in [(a, b), (b, c), (c, a), (b, a), (a, d), (d, b)] {
            self.edges.remove(&e);
        }
        self.set(t1, [a, d, c]);
        self.set(t2, [d, b, c]);
        Ok(true)
    }

    /// Lawson's flips: each edge in `stack` whose far corner lies inside the circle of the triangle on this side is
    /// flipped, and the four edges round it looked at again, until none is; `fixed` edges stay.
    fn legalize(&mut self, mut stack: Vec<(usize, usize)>) -> Result<(), String> {
        while let Some((a, b)) = stack.pop() {
            if self.fixed.contains(&key(a, b)) {
                continue;
            }
            let (Some((_, c)), Some((_, d))) = (self.apex(a, b), self.apex(b, a)) else { continue };
            if incircle(self.pt(a), self.pt(b), self.pt(c), self.pt(d)) > 0 && self.flip(a, b)? {
                stack.extend([(a, d), (d, b), (b, c), (c, a)]);
            }
        }
        Ok(())
    }

    /// Where four corners lie on one circle either diagonal is Delaunay, and which one the flips left depends on what
    /// else was triangulated. Here the choice is made the four's own: the diagonal that does not hold the last of them
    /// (corners are in order, so the last is the greatest), which is the one the sweep gives four corners alone. A
    /// triangulation is then the same wherever its corners are the same: a point added far off turns no diagonal here,
    /// so two grounds that differ in one place differ nowhere else. Each flip lowers the last corner of one of the two
    /// triangles and raises none, so it ends.
    fn settle(&mut self, mut stack: Vec<(usize, usize)>) -> Result<(), String> {
        while let Some((a, b)) = stack.pop() {
            if self.fixed.contains(&key(a, b)) {
                continue;
            }
            let (Some((_, c)), Some((_, d))) = (self.apex(a, b), self.apex(b, a)) else { continue };
            if incircle(self.pt(a), self.pt(b), self.pt(c), self.pt(d)) != 0 {
                continue;
            }
            let last = [b, c, d].into_iter().fold(a, |l, i| if by_place(&self.at_place(l), &self.at_place(i)).is_lt() { i } else { l });
            if (last == a || last == b) && self.flip(a, b)? {
                stack.extend([(a, d), (d, b), (b, c), (c, a)]);
            }
        }
        Ok(())
    }

    /// The edge from `u` to `v` made one of the triangulation's, and fixed. Sloan's way: the edges it crosses, found by
    /// walking from `u` to `v`, are flipped one at a time; one that can't be yet (its quadrilateral isn't convex) waits
    /// its turn again, and a flipped one that still crosses goes back in line.
    fn enforce(&mut self, u: usize, v: usize) -> Result<(), String> {
        self.fixed.insert(key(u, v));
        if self.edges.contains_key(&(u, v)) || self.edges.contains_key(&(v, u)) {
            return Ok(());
        }
        let (pu, pv) = (self.pt(u), self.pt(v));
        let Some((mut a, mut b)) = self.way_out(u, v) else { return Err(broke()) };
        let mut line = VecDeque::new();
        loop {
            line.push_back((a, b));
            let Some((_, c)) = self.apex(b, a) else { return Err(broke()) };
            if c == v {
                break;
            }
            match orient(pu, pv, self.pt(c)).signum() {
                -1 => a = c,
                1 => b = c,
                _ => return Err(broke()),
            }
            if line.len() > self.tris.len() {
                return Err(broke());
            }
        }
        let mut turns = 0usize;
        while let Some((a, b)) = line.pop_front() {
            turns += 1;
            if turns > MAX_FLIPS {
                return Err("it takes too many steps to triangulate: fewer points or lines would do it".into());
            }
            let (Some((_, c)), Some((_, d))) = (self.apex(a, b), self.apex(b, a)) else { return Err(broke()) };
            if !self.flip(a, b)? {
                line.push_back((a, b));
            } else if crosses(pu, pv, self.pt(c), self.pt(d)) {
                line.push_back((c, d));
            }
        }
        if self.edges.contains_key(&(u, v)) || self.edges.contains_key(&(v, u)) { Ok(()) } else { Err(broke()) }
    }

    /// Which triangles lie in the region: walking in from the hull, outside, each step across an outline's or a hole's
    /// edge (`rims`) changes outside to inside or back.
    fn inside(&self, rims: &HashSet<(usize, usize)>) -> Vec<bool> {
        let mut side: Vec<Option<bool>> = vec![None; self.tris.len()];
        let mut queue = VecDeque::new();
        for (t, &tri) in self.tris.iter().enumerate() {
            for (a, b) in sides(tri) {
                if !self.edges.contains_key(&(b, a)) && side[t].is_none() {
                    side[t] = Some(rims.contains(&key(a, b)));
                    queue.push_back(t);
                }
            }
        }
        while let Some(t) = queue.pop_front() {
            let (Some(Some(here)), Some(&tri)) = (side.get(t).copied(), self.tris.get(t)) else { continue };
            for (a, b) in sides(tri) {
                if let Some(&u) = self.edges.get(&(b, a))
                    && side.get(u).is_some_and(Option::is_none)
                {
                    side[u] = Some(here != rims.contains(&key(a, b)));
                    queue.push_back(u);
                }
            }
        }
        side.into_iter().map(|s| s == Some(true)).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geom;

    fn rect(x0: f64, y0: f64, x1: f64, y1: f64) -> Vec<P2> {
        vec![P2(x0, y0), P2(x1, y0), P2(x1, y1), P2(x0, y1)]
    }

    fn corners(t: &Triangulation, k: &[usize; 3]) -> [P2; 3] {
        k.map(|i| t.points[i])
    }

    fn area(t: &Triangulation) -> f64 {
        t.triangles.iter().map(|k| geom::area(&corners(t, k))).sum()
    }

    fn edges(t: &Triangulation) -> Vec<(P2, P2)> {
        t.triangles.iter().flat_map(|k| geom::ring_edges(&corners(t, k)).collect::<Vec<_>>()).collect()
    }

    fn has_corner(t: &Triangulation, p: P2) -> bool {
        t.points.iter().any(|q| q.dist(p) < 1e-9)
    }

    /// Whether any triangle's edge properly crosses `a`–`b`.
    fn crossed(t: &Triangulation, a: P2, b: P2) -> bool {
        edges(t).into_iter().any(|(p, q)| geom::crossing(a, b, p, q).is_some_and(|s| s > 1e-9 && s < 1.0 - 1e-9))
    }

    /// The region's area: the outline less its holes.
    fn region(outline: &[P2], holes: &[Vec<P2>]) -> f64 {
        geom::area(outline).abs() - holes.iter().map(|h| geom::area(h).abs()).sum::<f64>()
    }

    /// Every triangle turns counter-clockwise with some area, and together they cover the region exactly once.
    fn covers(t: &Triangulation, outline: &[P2], holes: &[Vec<P2>]) {
        for k in &t.triangles {
            assert!(geom::area(&corners(t, k)) > 0.0, "{k:?} is clockwise or flat: {:?}", corners(t, k));
        }
        let (got, want) = (area(t), region(outline, holes));
        assert!((got - want).abs() <= want * 1e-9, "the triangles cover {got} mm², the region is {want} mm²");
    }

    /// Whether `d` lies inside the circle through counter-clockwise `a`, `b`, `c`, by more than rounding.
    fn in_circle(a: P2, b: P2, c: P2, d: P2) -> bool {
        let w = |p: P2| (p.0 - d.0, p.1 - d.1, (p.0 - d.0).powi(2) + (p.1 - d.1).powi(2));
        let ((ax, ay, al), (bx, by, bl), (cx, cy, cl)) = (w(a), w(b), w(c));
        let det = al * (bx * cy - cx * by) + bl * (cx * ay - ax * cy) + cl * (ax * by - bx * ay);
        let scale = [al, bl, cl].into_iter().fold(0.0, f64::max);
        det > scale * scale * 1e-9
    }

    /// Every edge two triangles share is Delaunay, unless it lies along one of `lines` or the region's edges.
    fn delaunay(t: &Triangulation, fixed: &[(P2, P2)]) {
        let along =
            |p: P2, q: P2| fixed.iter().any(|&(a, b)| geom::dist_to_segment(p, a, b) < 1e-6 && geom::dist_to_segment(q, a, b) < 1e-6);
        for k in &t.triangles {
            for i in 0..3 {
                let (a, b, c) = (k[i], k[(i + 1) % 3], k[(i + 2) % 3]);
                let Some(other) = t.triangles.iter().find(|o| (0..3).any(|j| o[j] == b && o[(j + 1) % 3] == a)) else { continue };
                let Some(&d) = other.iter().find(|&&v| v != a && v != b) else { continue };
                let [pa, pb, pc, pd] = [a, b, c, d].map(|v| t.points[v]);
                assert!(along(pa, pb) || !in_circle(pa, pb, pc, pd), "{pa:?}–{pb:?} isn't Delaunay: {pd:?} is inside the circle of {pc:?}");
            }
        }
    }

    /// A small random number generator, so the sweeps repeat.
    struct Rng(u64);
    impl Rng {
        fn next(&mut self) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0
        }
        fn real(&mut self, lo: f64, hi: f64) -> f64 {
            lo + (hi - lo) * (self.next() % 1_000_000) as f64 / 1_000_000.0
        }
        fn shuffle<T>(&mut self, v: &mut [T]) {
            for i in (1..v.len()).rev() {
                v.swap(i, (self.next() % (i as u64 + 1)) as usize);
            }
        }
    }

    /// An L 20 m by 16 m with a 4 m square hole, and points scattered inside it.
    fn ell(rng: &mut Rng, n: usize) -> (Vec<P2>, Vec<Vec<P2>>, Vec<P2>) {
        let outline = vec![P2(0.0, 0.0), P2(20000.0, 0.0), P2(20000.0, 8000.0), P2(9000.0, 8000.0), P2(9000.0, 16000.0), P2(0.0, 16000.0)];
        let holes = vec![rect(2000.0, 2000.0, 6000.0, 6000.0)];
        let mut points = Vec::new();
        while points.len() < n {
            let p = P2(rng.real(100.0, 19900.0), rng.real(100.0, 15900.0));
            let clear = geom::contains(&outline, p)
                && !holes.iter().any(|h| geom::contains(&geom::grow(h, 100.0), p))
                && geom::ring_edges(&outline).all(|(a, b)| geom::dist_to_segment(p, a, b) > 100.0);
            if clear {
                points.push(p);
            }
        }
        (outline, holes, points)
    }

    #[test]
    fn shared_line_ends_count_once() {
        // A polyline of 15 001 corners is 15 000 lines whose ends meet: 30 000 ends as given, but 15 001 corners, which a
        // triangulation takes.
        let n = 15_000;
        let pts: Vec<P2> = (0..=n).map(|i| P2(1_000.0 + 10.0 * i as f64, 500.0 + if i % 2 == 0 { 0.0 } else { 3.0 })).collect();
        let lines: Vec<(P2, P2)> = pts.windows(2).map(|w| (w[0], w[1])).collect();
        let outline = [P2(0.0, 0.0), P2(152_000.0, 0.0), P2(152_000.0, 1_000.0), P2(0.0, 1_000.0)];
        let t = constrained(&outline, &[], &[], &lines).unwrap();
        assert_eq!(t.points.len(), n + 1 + 4);
        // Past the limit in corners, it is still refused, saying how many.
        let many: Vec<P2> = (0..=MAX_CORNERS).map(|i| P2(1_000.0 + 7.0 * i as f64, 200.0)).collect();
        let e = constrained(&[P2(0.0, 0.0), P2(200_000.0, 0.0), P2(200_000.0, 1_000.0), P2(0.0, 1_000.0)], &[], &many, &[]).unwrap_err();
        assert!(e.contains("corners"), "{e}");
    }

    /// The flips a triangulation of `points` takes, and how many it has.
    fn flips_of(points: &[P2]) -> (usize, usize) {
        let mut place = points.to_vec();
        place.sort_by(by_place);
        let at = place.iter().map(|q| ((q.0 * 100.0).round() as i64, (q.1 * 100.0).round() as i64)).collect();
        let mut m = Mesh::sweep(at, place).unwrap();
        m.legalize(m.interior()).unwrap();
        (m.flips, points.len())
    }

    #[test]
    fn a_grid_of_heights_takes_a_few_flips_a_point_whichever_way_it_lies() {
        // Heights come on a grid, whole rows and columns of them in line: 160 by 160, straight and turned.
        for degrees in [0.0f64, 30.0, 45.0, 58.28, 90.0, 121.72] {
            let (sin, cos) = degrees.to_radians().sin_cos();
            let grid: Vec<P2> = (0..160 * 160)
                .map(|i| P2((i % 160) as f64 * 1000.0, (i / 160) as f64 * 1000.0))
                .map(|q| P2(q.0 * cos - q.1 * sin, q.0 * sin + q.1 * cos))
                .collect();
            let (flips, n) = flips_of(&grid);
            assert!(flips <= 12 * n, "turned {degrees} degrees: {flips} flips for {n} points");
        }
        let mut rng = Rng(0x5eed);
        let strewn: Vec<P2> = (0..20_000).map(|_| P2(rng.real(0.0, 300_000.0), rng.real(0.0, 300_000.0))).collect();
        let (flips, n) = flips_of(&strewn);
        assert!(flips <= 12 * n, "strewn: {flips} flips for {n} points");
    }

    #[test]
    fn a_square_with_a_centre_point_makes_four_triangles() {
        let outline = rect(0.0, 0.0, 10000.0, 10000.0);
        let t = constrained(&outline, &[], &[P2(5000.0, 5000.0)], &[]).unwrap();
        assert_eq!((t.points.len(), t.triangles.len()), (5, 4));
        assert!(t.triangles.iter().all(|k| corners(&t, k).contains(&P2(5000.0, 5000.0))), "a drain in the middle: {t:?}");
        covers(&t, &outline, &[]);
        // Without it, the two triangles of either diagonal.
        let bare = constrained(&outline, &[], &[], &[]).unwrap();
        assert_eq!((bare.points.len(), bare.triangles.len()), (4, 2));
        covers(&bare, &outline, &[]);
    }

    #[test]
    fn a_line_is_always_an_edge() {
        let outline = rect(0.0, 0.0, 10000.0, 10000.0);
        for (a, b) in [(P2(0.0, 0.0), P2(10000.0, 10000.0)), (P2(0.0, 10000.0), P2(10000.0, 0.0))] {
            let t = constrained(&outline, &[], &[], &[(a, b)]).unwrap();
            assert_eq!(t.triangles.len(), 2);
            assert!(!crossed(&t, a, b), "{a:?}–{b:?} is crossed: {t:?}");
            covers(&t, &outline, &[]);
        }
        // A valley from a corner to a drain off the middle, and a ridge across: no edge crosses either.
        let (drain, ridge) = (P2(6000.0, 4000.0), (P2(0.0, 7000.0), P2(10000.0, 7000.0)));
        let lines = [(P2(0.0, 0.0), drain), ridge];
        let t = constrained(&outline, &[], &[drain], &lines).unwrap();
        for (a, b) in lines {
            assert!(!crossed(&t, a, b), "{a:?}–{b:?} is crossed");
        }
        // The ridge's ends cut the sides they land on.
        assert!(has_corner(&t, ridge.0) && has_corner(&t, ridge.1));
        covers(&t, &outline, &[]);
        delaunay(&t, &lines);
    }

    #[test]
    fn a_hole_stays_empty() {
        let outline = rect(0.0, 0.0, 10000.0, 10000.0);
        let holes = vec![rect(4000.0, 4000.0, 6000.0, 6000.0)];
        let t = constrained(&outline, &holes, &[], &[]).unwrap();
        for k in &t.triangles {
            let c = corners(&t, k);
            let middle = P2((c[0].0 + c[1].0 + c[2].0) / 3.0, (c[0].1 + c[1].1 + c[2].1) / 3.0);
            assert!(!geom::contains(&holes[0], middle), "a triangle in the hole: {c:?}");
        }
        covers(&t, &outline, &holes);
        // Either way round, outline and hole alike.
        let mut back = outline.clone();
        back.reverse();
        let mut hole_back = holes[0].clone();
        hole_back.reverse();
        assert_eq!(constrained(&back, &[hole_back], &[], &[]).unwrap(), t);
    }

    #[test]
    fn a_point_on_an_edge_or_near_a_corner_joins_it() {
        let outline = rect(0.0, 0.0, 10000.0, 10000.0);
        // On the south side, half a millimetre in: it becomes a corner of the side, which bends through it.
        let on = P2(5000.0, 0.5);
        let t = constrained(&outline, &[], &[on], &[]).unwrap();
        assert!(has_corner(&t, on));
        assert_eq!((t.points.len(), t.triangles.len()), (5, 3));
        assert!((area(&t) - (1e8 - 0.5 * 10000.0 * 0.5)).abs() < 1e-3);
        // Within a millimetre of a corner: that corner.
        let t = constrained(&outline, &[], &[P2(10000.4, 9999.7)], &[]).unwrap();
        assert_eq!((t.points.len(), t.triangles.len()), (4, 2));
        // A line from a corner to a point on the far side ends there, at a new corner of that side.
        let t = constrained(&outline, &[], &[], &[(P2(0.0, 0.0), P2(10000.0, 4000.0))]).unwrap();
        assert!(has_corner(&t, P2(10000.0, 4000.0)));
        covers(&t, &outline, &[]);
    }

    #[test]
    fn any_order_gives_the_same_triangles() {
        let mut rng = Rng(0x5eed_1234_abcd_0001);
        let (outline, holes, points) = ell(&mut rng, 60);
        let lines = vec![
            (P2(0.0, 16000.0), P2(9000.0, 8000.0)),
            (P2(20000.0, 0.0), P2(14000.0, 4000.0)),
            (P2(14000.0, 4000.0), P2(14000.0, 8000.0)),
        ];
        let t = constrained(&outline, &holes, &points, &lines).unwrap();
        covers(&t, &outline, &holes);
        delaunay(&t, &[lines.clone(), geom::ring_edges(&outline).collect(), geom::ring_edges(&holes[0]).collect()].concat());
        for (a, b) in &lines {
            assert!(!crossed(&t, *a, *b));
        }
        for _ in 0..5 {
            let (mut o, mut h, mut p, mut l) = (outline.clone(), holes[0].clone(), points.clone(), lines.clone());
            o.rotate_left((rng.next() % 6) as usize);
            if rng.next().is_multiple_of(2) {
                o.reverse();
                h.reverse();
            }
            rng.shuffle(&mut p);
            rng.shuffle(&mut l);
            for x in l.iter_mut().filter(|_| rng.next().is_multiple_of(2)) {
                *x = (x.1, x.0);
            }
            assert_eq!(constrained(&o, &[h], &p, &l).unwrap(), t);
        }
    }

    #[test]
    fn points_on_one_circle_still_give_one_answer() {
        // A 1 m grid over a 4 m square, its sides' points too: every four neighbours lie on one circle.
        let outline = rect(0.0, 0.0, 4000.0, 4000.0);
        let mut grid: Vec<P2> = (0..5).flat_map(|i| (0..5).map(move |j| P2(1000.0 * f64::from(i), 1000.0 * f64::from(j)))).collect();
        let t = constrained(&outline, &[], &grid, &[]).unwrap();
        assert_eq!((t.points.len(), t.triangles.len()), (25, 32));
        covers(&t, &outline, &[]);
        let mut rng = Rng(77);
        for _ in 0..5 {
            rng.shuffle(&mut grid);
            assert_eq!(constrained(&outline, &[], &grid, &[]).unwrap(), t);
        }
    }

    #[test]
    fn a_point_added_far_off_turns_no_diagonal_elsewhere() {
        // A 1 m grid over a 10 m square: every cell's four corners lie on one circle, so either diagonal would do. A
        // point dropped into one cell changes that cell's triangles and no other's.
        let outline = rect(0.0, 0.0, 10000.0, 10000.0);
        let grid: Vec<P2> = (0..=10).flat_map(|i| (0..=10).map(move |j| P2(1000.0 * f64::from(i), 1000.0 * f64::from(j)))).collect();
        let before = constrained(&outline, &[], &grid, &[]).unwrap();
        let cell = |q: P2| (2000.0..=3000.0).contains(&q.0) && (7000.0..=8000.0).contains(&q.1);
        let elsewhere = |t: &Triangulation| -> std::collections::BTreeSet<[(i64, i64); 3]> {
            t.triangles
                .iter()
                .map(|k| corners(t, k))
                .filter(|c| !c.iter().all(|q| cell(*q)))
                .map(|c| {
                    let mut c = c.map(|q| (q.0 as i64, q.1 as i64));
                    c.sort_unstable();
                    c
                })
                .collect()
        };
        for extra in [P2(2300.0, 7600.0), P2(2500.0, 7500.0), P2(2990.0, 7010.0)] {
            let mut with = grid.clone();
            with.push(extra);
            let after = constrained(&outline, &[], &with, &[]).unwrap();
            assert_eq!(elsewhere(&after), elsewhere(&before), "a point at {extra:?} turned a diagonal outside its cell");
        }
        // Every cell takes the diagonal that does not hold its last corner (the greatest x, then y): from its top left
        // to its bottom right.
        assert!(before.triangles.iter().all(|k| {
            let c = corners(&before, k);
            let (lo, hi) = (
                P2(c.iter().map(|q| q.0).fold(f64::INFINITY, f64::min), c.iter().map(|q| q.1).fold(f64::INFINITY, f64::min)),
                P2(c.iter().map(|q| q.0).fold(f64::NEG_INFINITY, f64::max), c.iter().map(|q| q.1).fold(f64::NEG_INFINITY, f64::max)),
            );
            c.contains(&P2(lo.0, hi.1)) && c.contains(&P2(hi.0, lo.1))
        }));
        // A line across a cell is kept, whichever diagonal it is.
        let line = [(P2(4000.0, 4000.0), P2(5000.0, 5000.0))];
        let t = constrained(&outline, &[], &grid, &line).unwrap();
        assert!(!crossed(&t, line[0].0, line[0].1));
        delaunay(&t, &line);
    }

    #[test]
    fn what_it_refuses_it_says() {
        let outline = rect(0.0, 0.0, 10000.0, 10000.0);
        let holes = vec![rect(4000.0, 4000.0, 6000.0, 6000.0)];
        let refused = |o: &[P2], h: &[Vec<P2>], p: &[P2], l: &[(P2, P2)], says: &str| {
            let why = constrained(o, h, p, l).unwrap_err();
            assert!(why.contains(says), "`{why}` doesn't say `{says}`");
        };
        refused(&outline, &[], &[P2(12000.0, 5000.0)], &[], "outside the outline");
        refused(&outline, &holes, &[P2(5000.0, 5000.0)], &[], "in a hole");
        refused(&outline, &[], &[], &[(P2(1000.0, 1000.0), P2(9000.0, 9000.0)), (P2(1000.0, 9000.0), P2(9000.0, 1000.0))], "crosses");
        refused(&outline, &[], &[], &[(P2(5000.0, 5000.0), P2(15000.0, 5000.0))], "outside the outline");
        refused(&outline, &holes, &[], &[(P2(1000.0, 5000.0), P2(9000.0, 5000.0))], "crosses");
        refused(&outline, &[], &[], &[(P2(1000.0, 1000.0), P2(1000.5, 1000.0))], "shorter than a millimetre");
        refused(&outline, &[], &[P2(f64::NAN, 0.0)], &[], "not a finite point");
        refused(&[P2(0.0, 0.0), P2(1e10, 0.0), P2(0.0, 1.0)], &[], &[], &[], "not a finite point");
        refused(&[P2(0.0, 0.0), P2(5000.0, 0.0), P2(10000.0, 0.0)], &[], &[], &[], "no area");
        refused(&rect(0.0, 0.0, 20_000_000.0, 1000.0), &[], &[], &[], "across");
        let many: Vec<P2> = (0..MAX_CORNERS).map(|i| P2(1.0 + (i % 100) as f64 * 90.0, 1.0 + (i / 100) as f64 * 40.0)).collect();
        refused(&outline, &[], &many, &[], "corners");
    }

    #[test]
    fn hostile_input_never_panics() {
        let mut rng = Rng(0xdead_beef_0000_0042);
        let mut made = 0;
        for case in 0..400 {
            // A rectangle, a star round the origin (simple either way), or now and then any corners at all.
            let outline: Vec<P2> = if case % 9 == 0 {
                (0..3 + rng.next() % 9).map(|_| P2(rng.real(-5000.0, 5000.0), rng.real(-5000.0, 5000.0))).collect()
            } else if case % 2 == 0 {
                rect(-4000.0, -3000.0, 4000.0, 3000.0)
            } else {
                let n = 3 + rng.next() % 12;
                (0..n)
                    .map(|k| {
                        let turn = std::f64::consts::TAU * (k as f64 + rng.real(0.0, 0.8)) / n as f64;
                        let r = rng.real(1500.0, 5000.0);
                        P2(r * turn.cos(), r * turn.sin())
                    })
                    .collect()
            };
            let holes = if case % 4 == 0 && case % 9 != 0 { vec![rect(-500.0, -500.0, 500.0, 500.0)] } else { Vec::new() };
            let mut points = Vec::new();
            let want = (rng.next() % 40) as usize;
            for _ in 0..200 {
                let p = P2(rng.real(-5000.0, 5000.0), rng.real(-5000.0, 5000.0));
                if points.len() < want && geom::contains(&outline, p) && !holes.iter().any(|h| geom::contains(&geom::grow(h, 2.0), p)) {
                    points.push(p);
                }
            }
            // Repeats of the corners, clusters closer than a millimetre, a run along a line, points on the edges and
            // just off them, and a number that isn't.
            if case % 5 == 0 {
                points.extend(outline.iter().copied());
            }
            if case % 3 == 0 {
                let near: Vec<P2> = points.iter().take(5).flat_map(|&p| [p + P2(0.3, -0.2), p + P2(0.9, 0.0), p + P2(1.6, 0.1)]).collect();
                points.extend(near);
            }
            if case % 7 == 0 {
                points.extend((0..8).map(|i| P2(-2000.0 + 400.0 * f64::from(i), 1500.0)));
            }
            if case % 6 == 0 {
                let rim: Vec<P2> =
                    geom::ring_edges(&outline).map(|(a, b)| (a + b) * 0.5 + (b - a).unit().perp() * rng.real(-0.4, 0.4)).collect();
                points.extend(rim);
            }
            if case % 11 == 0 {
                points.push(P2(f64::INFINITY, 0.0));
            }
            let ends: Vec<P2> = outline.iter().chain(&points).copied().collect();
            let lines: Vec<(P2, P2)> = (0..rng.next() % 4)
                .filter_map(|_| {
                    let pick = |k: u64| ends.get((k % ends.len().max(1) as u64) as usize).copied();
                    Some((pick(rng.next())?, pick(rng.next())?))
                })
                .collect();
            if let Ok(t) = constrained(&outline, &holes, &points, &lines) {
                made += 1;
                assert!(t.triangles.iter().all(|k| k.iter().all(|&i| i < t.points.len())), "case {case}");
                assert!(t.triangles.iter().all(|k| geom::area(&corners(&t, k)) > 0.0), "case {case}: a clockwise or flat triangle");
                // Corners merged or edges bent within a millimetre move the region's edge by no more than that.
                let slack = (geom::perimeter(&outline) + holes.iter().map(|h| geom::perimeter(h)).sum::<f64>()) * TOL_TEST + 1.0;
                let (got, region) = (area(&t), region(&outline, &holes));
                assert!((got - region).abs() <= slack, "case {case}: the triangles cover {got} mm², the region is {region} mm²");
                for &(a, b) in &lines {
                    let run = path(&t, a, b);
                    assert!(run.windows(2).all(|w| !crossed(&t, w[0], w[1])), "case {case}: {a:?}–{b:?} is crossed, along {run:?}");
                }
            }
        }
        assert!(made >= 100, "only {made} of 400 came out: the sweep tests little but refusals");
    }

    /// How far a corner may move as corners within `TOL` become one: mm.
    const TOL_TEST: f64 = crate::model::TOL;

    /// The corners a line runs through once triangulated, in order: the corner each end became, and every corner within
    /// `TOL` of the line between them, which bends it.
    fn path(t: &Triangulation, a: P2, b: P2) -> Vec<P2> {
        let corner = |p: P2| t.points.iter().copied().find(|q| q.dist(p) <= TOL_TEST).unwrap_or(p);
        let (a, b) = (corner(a), corner(b));
        let mut on: Vec<(f64, P2)> = t
            .points
            .iter()
            .copied()
            .filter(|&p| p != a && p != b && geom::dist_to_segment(p, a, b) <= TOL_TEST)
            .map(|p| (geom::param_on_segment(p, a, b), p))
            .collect();
        on.sort_by(|x, y| x.0.total_cmp(&y.0));
        std::iter::once(a).chain(on.into_iter().map(|(_, p)| p)).chain(std::iter::once(b)).collect()
    }

    #[test]
    fn two_thousand_points_and_lines_triangulate() {
        let mut rng = Rng(0x0dd5_eed5_0000_2000);
        let (outline, holes, points) = ell(&mut rng, 2000);
        let lines = [(P2(0.0, 16000.0), P2(9000.0, 8000.0)), (P2(20000.0, 0.0), P2(9000.0, 8000.0))];
        let t = constrained(&outline, &holes, &points, &lines).unwrap();
        covers(&t, &outline, &holes);
        delaunay(&t, &[lines.to_vec(), geom::ring_edges(&outline).collect(), geom::ring_edges(&holes[0]).collect()].concat());
        for (a, b) in lines {
            assert!(!crossed(&t, a, b));
        }
    }

    /// A region's pieces as [`pieces`] gives them, from the sketch solver: their area the region's, and every edge inside
    /// it a whole edge of two of them, corner to corner, so no crack or sliver shows between them where a fill is drawn.
    fn seamless(lines: &[crate::sketch::SketchLine]) {
        let profile = crate::sketch::solve(lines).expect("it closes");
        for r in &profile.regions {
            let ps = pieces(&r.outer, &r.holes);
            let got: f64 = ps.iter().map(|p| geom::area(p).abs()).sum();
            let want = region(&r.outer, &r.holes);
            assert!((got - want).abs() <= want * 1e-9, "pieces cover {got} mm², the region {want} mm²");
            // An edge along the outline or a hole: both its ends on one of theirs (the triangulation's corners are on a grid).
            let near = want.sqrt() * 1e-6;
            let rim = |a: P2, b: P2| {
                std::iter::once(&r.outer)
                    .chain(&r.holes)
                    .flat_map(|ring| geom::ring_edges(ring))
                    .any(|(p, q)| geom::dist_to_segment(a, p, q) <= near && geom::dist_to_segment(b, p, q) <= near)
            };
            let all: Vec<(P2, P2)> = ps.iter().flat_map(|p| geom::ring_edges(p).collect::<Vec<_>>()).collect();
            let set: HashSet<_> = all.iter().map(|&(a, b)| key(a, b)).collect();
            for &(a, b) in &all {
                assert!(rim(a, b) || set.contains(&key(b, a)), "an edge inside the region has no twin: a T-junction");
            }
        }
    }

    fn key(a: P2, b: P2) -> (u64, u64, u64, u64) {
        (a.0.to_bits(), a.1.to_bits(), b.0.to_bits(), b.1.to_bits())
    }

    fn square_with_round_hole(side: f64, radius: f64) -> Vec<crate::sketch::SketchLine> {
        let mut lines: Vec<crate::sketch::SketchLine> =
            geom::ring_edges(&rect(0.0, 0.0, side, side)).map(|(a, b)| crate::sketch::SketchLine::new(a, b)).collect();
        let centre = P2(side / 2.0, side / 2.0);
        lines.push(crate::curves::Curve::Circle { centre, radius }.into());
        lines
    }

    #[test]
    fn a_region_with_a_round_hole_is_filled_without_cracks_or_dropped_slivers() {
        seamless(&square_with_round_hole(300.0, 100.0));
        seamless(&square_with_round_hole(300.0, 149.0));
        // A detail far under the triangulation's millimetre: a 0.6 mm square round a 0.3 mm circle.
        seamless(&square_with_round_hole(0.6, 0.15));
    }

    #[test]
    fn local_retriangulation_equals_a_full_rebuild() {
        let mut rng = Rng(7);
        // An L with a hole in it, 2,000 points on a coarse grid (so many lie four to a circle), and split lines between some.
        let outline = vec![
            P2(0.0, 0.0),
            P2(90_000.0, 0.0),
            P2(90_000.0, 40_000.0),
            P2(40_000.0, 40_000.0),
            P2(40_000.0, 90_000.0),
            P2(0.0, 90_000.0),
        ];
        let holes = vec![rect(10_000.0, 10_000.0, 20_000.0, 20_000.0)];
        let place = |rng: &mut Rng| loop {
            let snap = if rng.next().is_multiple_of(2) { 500.0 } else { 0.01 };
            let p = P2(rng.real(100.0, 89_900.0), rng.real(100.0, 89_900.0));
            let p = P2((p.0 / snap).round() * snap, (p.1 / snap).round() * snap);
            if geom::contains(&outline, p) && !geom::contains(&holes[0], p) {
                return p;
            }
        };
        let mut points: Vec<P2> = (0..2_000).map(|_| place(&mut rng)).collect();
        let mut lines: Vec<(P2, P2)> = Vec::new();
        let mut net = Net::new(&outline, &holes, &points, &lines).unwrap();
        let (mut local, mut refused) = (0, 0);
        for n in 0..300 {
            let (was, had) = (points.clone(), lines.clone());
            let k = (rng.next() % points.len() as u64) as usize;
            match n % 6 {
                0 => points.push(place(&mut rng)),
                1 => {
                    points.swap_remove(k);
                }
                // A short move, as a drag makes, and a long one.
                2 => points[k] = points[k] + P2(rng.real(-900.0, 900.0), rng.real(-900.0, 900.0)),
                3 => points[k] = place(&mut rng),
                4 => {
                    let a = points[k];
                    if let Some(b) = points.iter().copied().find(|b| (2_000.0..9_000.0).contains(&a.dist(*b))) {
                        lines.push((a, b));
                    }
                }
                // A line's end moved with its point, or a line taken away.
                _ => {
                    if let Some((a, _)) = lines.first().copied() {
                        if rng.next().is_multiple_of(2) {
                            lines.remove(0);
                        } else {
                            let to = a + P2(130.0, -70.0);
                            points.iter_mut().filter(|p| **p == a).for_each(|p| *p = to);
                            lines.iter_mut().for_each(|l| {
                                l.0 = if l.0 == a { to } else { l.0 };
                                l.1 = if l.1 == a { to } else { l.1 };
                            });
                        }
                    }
                }
            }
            let full = Net::new(&outline, &holes, &points, &lines);
            let edited = net.edited(&outline, &holes, &points, &lines);
            match full {
                Ok(full) => {
                    if let Some(edited) = &edited {
                        local += 1;
                        assert_eq!(edited.triangulation(), full.triangulation(), "edit {n}");
                    }
                    // On from the edited one, so what an edit leaves behind is what the next starts from.
                    net = edited.unwrap_or(full);
                }
                Err(why) => {
                    assert!(edited.is_none(), "edit {n} was let through: {why}");
                    refused += 1;
                    (points, lines) = (was, had);
                }
            }
        }
        assert!(local >= 200, "only {local} edits were local ({refused} refused)");
    }

    #[test]
    fn an_edit_of_much_or_of_the_outline_starts_anew() {
        let square = rect(0.0, 0.0, 10_000.0, 10_000.0);
        let grid =
            |step: f64| -> Vec<P2> { (1..20).flat_map(|i| (1..20).map(move |j| P2(f64::from(i) * step, f64::from(j) * step))).collect() };
        let net = Net::new(&square, &[], &grid(400.0), &[]).unwrap();
        assert!(net.edited(&square, &[], &grid(410.0), &[]).is_none(), "every point moved");
        assert!(net.edited(&rect(0.0, 0.0, 10_000.0, 11_000.0), &[], &grid(400.0), &[]).is_none(), "another outline");
        let with = |p: P2| grid(400.0).into_iter().chain([p]).collect::<Vec<P2>>();
        assert!(net.edited(&square, &[], &with(P2(5_000.0, 0.0)), &[]).is_none(), "on the outline");
        assert!(net.edited(&square, &[], &with(P2(400.5, 400.0)), &[]).is_none(), "a hair from another");
        assert!(net.edited(&square, &[], &with(P2(5_000.0, -50.0)), &[]).is_none(), "outside");
        assert!(net.edited(&square, &[], &with(P2(5_050.0, 5_030.0)), &[]).is_some());
    }

    /// [`merge`] with its edges and pieces in maps, as it was first written: the one by corners is held to it.
    fn merge_by_maps<P: Copy>(t: &Triangulation, planes: &[P], on: &dyn Fn(&P, usize) -> bool) -> Vec<(Vec<Vec<P2>>, P)> {
        let corner = |i: usize| t.points.get(i).copied().unwrap_or_default();
        let tris: Vec<([usize; 3], P)> = t.triangles.iter().zip(planes).map(|(k, p)| (*k, *p)).collect();
        let edges: HashMap<(usize, usize), usize, ByEdge> =
            tris.iter().enumerate().flat_map(|(n, (k, _))| sides(*k).map(|e| (e, n))).collect();
        // Each triangle's way to the first of its piece: union-find.
        let mut root: Vec<usize> = (0..tris.len()).collect();
        for (n, (k, p)) in tris.iter().enumerate() {
            for (a, b) in sides(*k) {
                let Some(&m) = edges.get(&(b, a)).filter(|&&m| m > n) else { continue };
                let Some((other, q)) = tris.get(m) else { continue };
                if other.iter().all(|&v| on(p, v)) && k.iter().all(|&v| on(q, v)) {
                    let (x, y) = (find(&mut root, n), find(&mut root, m));
                    if let Some(r) = root.get_mut(x.max(y)) {
                        *r = x.min(y);
                    }
                }
            }
        }
        let mut groups: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
        for n in 0..tris.len() {
            let r = find(&mut root, n);
            groups.entry(r).or_default().push(n);
        }
        let mut out = Vec::new();
        for members in groups.values() {
            let Some(&(alone, plane)) = members.first().and_then(|&n| tris.get(n)) else { continue };
            // Most of a survey's triangles lie in a plane of their own.
            if members.len() == 1 {
                out.push((vec![alone.map(corner).to_vec()], plane));
                continue;
            }
            let mine: HashSet<(usize, usize)> = members.iter().filter_map(|&n| tris.get(n)).flat_map(|(k, _)| sides(*k)).collect();
            let mut next: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
            for &(a, b) in mine.iter().filter(|(a, b)| !mine.contains(&(*b, *a))) {
                next.entry(a).or_default().push(b);
            }
            let traced = (next.values().all(|v| v.len() == 1)).then(|| {
                let mut loops: Vec<Vec<P2>> = Vec::new();
                let mut used = HashSet::new();
                for &start in next.keys() {
                    let mut ring = Vec::new();
                    let mut v = start;
                    while used.insert(v) {
                        ring.push(corner(v));
                        match next.get(&v).and_then(|n| n.first()) {
                            Some(&w) => v = w,
                            None => break,
                        }
                    }
                    if ring.len() >= 3 {
                        loops.push(ring);
                    }
                }
                loops
            });
            let outlines = traced.as_ref().map_or(0, |ls| ls.iter().filter(|l| geom::area(l) > 0.0).count());
            match traced {
                Some(mut loops) if outlines == 1 => {
                    loops.sort_by(|a, b| geom::area(b).total_cmp(&geom::area(a)));
                    out.push((loops, plane));
                }
                _ => out.extend(members.iter().filter_map(|&n| tris.get(n)).map(|(k, p)| (vec![k.map(corner).to_vec()], *p))),
            }
        }
        out
    }

    #[test]
    fn pieces_merged_by_corners_are_those_merged_by_maps() {
        let mut rng = crate::site::scatter::Rng::new(21);
        for (n, level) in [(30, 0.0), (400, 0.3), (900, 0.8), (900, 1.0)] {
            // Points of which some lie on level ground, whole patches of it.
            let far = 40_000.0;
            let points: Vec<P2> = (0..n).map(|_| P2((rng.unit() * far).round(), (rng.unit() * far).round())).collect();
            let outline = [P2(0.0, 0.0), P2(far, 0.0), P2(far, far), P2(0.0, far)];
            let hole = vec![P2(18_000.3, 18_000.3), P2(22_000.3, 18_000.3), P2(22_000.3, 22_000.3), P2(18_000.3, 22_000.3)];
            let inside: Vec<P2> = points.into_iter().filter(|p| !geom::contains(&hole, *p)).collect();
            let t = constrained(&outline, &[hole], &inside, &[]).unwrap();
            let z = |p: P2| {
                if ((p.0 / 9000.0).floor() * 7.0 + (p.1 / 7000.0).floor() * 3.0) % 10.0 < level * 10.0 {
                    0.0
                } else {
                    (p.0 / 3000.0).sin() * 800.0
                }
            };
            let planes: Vec<(P2, f64)> = t
                .triangles
                .iter()
                .map(|k| {
                    let [a, b, c] = k.map(|i| t.points[i]);
                    let (u, v) = (b - a, c - a);
                    let (zu, zv, d) = (z(b) - z(a), z(c) - z(a), u.0 * v.1 - u.1 * v.0);
                    let g = P2((zu * v.1 - zv * u.1) / d, (zv * u.0 - zu * v.0) / d);
                    (g, z(a) - g.0 * a.0 - g.1 * a.1)
                })
                .collect();
            let on = |(g, h): &(P2, f64), i: usize| {
                let p = t.points[i];
                (g.0 * p.0 + g.1 * p.1 + h - z(p)).abs() <= 0.01
            };
            let (now, before) = (merge(&t, &planes, &on), merge_by_maps(&t, &planes, &on));
            assert_eq!(now, before);
            assert!(level == 0.0 || now.len() < t.triangles.len(), "some lie in one plane");
        }
    }
}
