//! Split Element for a toposolid: a line sketched across it, or a closed loop inside it, cuts it into pieces that are
//! toposolids of their own ([the site](../../../../docs/areas/site.md#split)).
//!
//! The outline is cut as a planar graph ([`cut`]): its edges and the line's, the faces between them the pieces, a loop
//! inside a piece a hole in it. Each piece keeps the points and split lines that lie in it. So that the ground stays as it
//! was, the line gets a corner wherever it crosses a fold of the old top, each such corner a point of both pieces at the
//! old top's height, and the folds of the old top the line crosses become split lines of the pieces.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Value, json};

use crate::commands::{bad, element_id, flag, only, points};
use crate::engine::Session;
use crate::geom::{self, P2};
use crate::model::{Element, Id, MAX_POINTS, MAX_SPLIT_LINES, Model, Shape, ShapePoint, SplitLine, TOL, Toposolid};
use crate::site::ground::in_convex;
use crate::site::topo::{self, Piece};

/// The least a piece is, mm² in plan: a square metre.
pub const MIN_PIECE: f64 = 1e6;
/// What says the line cut nothing.
const MISSES: &str = "the split line does not cut the toposolid: draw it across its boundary, or a closed loop inside it";

/// A piece the line cuts out: its outline, counter-clockwise, and the holes in it, counter-clockwise too.
#[derive(Clone, Debug, PartialEq)]
pub struct Face {
    pub outer: Vec<P2>,
    pub holes: Vec<Vec<P2>>,
}

impl Face {
    /// Its area in plan, mm²: its outline's less its holes'.
    pub fn area(&self) -> f64 {
        geom::area(&self.outer).abs() - self.holes.iter().map(|h| geom::area(h).abs()).sum::<f64>()
    }

    /// Whether `q` is in it or on its edge (within [`TOL`]).
    pub fn holds(&self, q: P2) -> bool {
        self.on_edge(q) || (geom::contains(&self.outer, q) && !self.holes.iter().any(|h| geom::contains(h, q)))
    }

    /// Whether `q` is on its outline or a hole's (within [`TOL`]).
    pub fn on_edge(&self, q: P2) -> bool {
        self.rings().any(|r| geom::ring_edges(r).any(|(a, b)| geom::dist_to_segment(q, a, b) <= TOL))
    }

    /// Whether `q` is well inside it: in it, and off its edges.
    fn within(&self, q: P2) -> bool {
        self.holds(q) && !self.on_edge(q)
    }

    fn rings(&self) -> impl Iterator<Item = &Vec<P2>> {
        std::iter::once(&self.outer).chain(&self.holes)
    }
}

/// Where the segments `a`–`b` and `c`–`d` cross: how far along each, 0 to 1. None when they run alike.
fn hit(a: P2, b: P2, c: P2, d: P2) -> Option<(f64, f64)> {
    let (r, e) = (b - a, d - c);
    let cross = r.0 * e.1 - r.1 * e.0;
    if cross.abs() < 1e-9 {
        return None;
    }
    let w = c - a;
    let (t, u) = ((w.0 * e.1 - w.1 * e.0) / cross, (w.0 * r.1 - w.1 * r.0) / cross);
    // A hair past either end counts: a line drawn to an edge meets it.
    let slack = |len: f64| if len > 0.0 { 1e-3 / len } else { 0.0 };
    let (st, su) = (slack(a.dist(b)), slack(c.dist(d)));
    ((-st..=1.0 + st).contains(&t) && (-su..=1.0 + su).contains(&u)).then_some((t.clamp(0.0, 1.0), u.clamp(0.0, 1.0)))
}

/// A point well inside the simple ring `ring`: the middle of one of its triangles.
fn interior(ring: &[P2]) -> Option<P2> {
    let at = |i: usize| ring.get(i).copied();
    geom::triangulate(ring).into_iter().find_map(|[i, j, k]| {
        let (a, b, c) = (at(i)?, at(j)?, at(k)?);
        let area = ((b.0 - a.0) * (c.1 - a.1) - (b.1 - a.1) * (c.0 - a.0)).abs();
        (area > 1e-3).then_some(P2((a.0 + b.0 + c.0) / 3.0, (a.1 + b.1 + c.1) / 3.0))
    })
}

/// The legs of a chain: each pair of points in a row, and the last back to the first when it is closed.
fn legs(chain: &[P2], closed: bool) -> Vec<(P2, P2)> {
    let mut out: Vec<(P2, P2)> = chain.windows(2).filter_map(|w| Some((*w.first()?, *w.get(1)?))).collect();
    if let (true, Some(first), Some(last)) = (closed && chain.len() > 2, chain.first(), chain.last()) {
        out.push((*last, *first));
    }
    out.retain(|(a, b)| a.dist(*b) > 1e-6);
    out
}

/// The pieces the line `chain` (closed back to its start when `closed`) cuts the area inside `boundary` less `holes`
/// into: one alone when it cuts nothing. An error for a line that crosses itself.
pub fn cut(boundary: &[P2], holes: &[Vec<P2>], chain: &[P2], closed: bool) -> Result<Vec<Face>, String> {
    let whole = Face { outer: boundary.to_vec(), holes: holes.to_vec() };
    let line = legs(chain, closed);
    for (i, (a, b)) in line.iter().enumerate() {
        for (j, (c, d)) in line.iter().enumerate().skip(i + 1) {
            // Legs in a row share an end, as the first and last of a closed one do.
            let apart = |p: P2, q: P2| p.dist(q) > 1e-3;
            if let Some((t, u)) = hit(*a, *b, *c, *d) {
                let at = *a + (*b - *a) * t;
                let shared = !apart(at, *a) || !apart(at, *b);
                let ends = (t < 1e-9 || t > 1.0 - 1e-9) && (u < 1e-9 || u > 1.0 - 1e-9);
                if !(shared && ends) || (j > i + 1 && !(closed && i == 0 && j == line.len() - 1)) {
                    return Err(format!("the split line crosses itself at ({:.0}, {:.0}): draw it without", at.0, at.1));
                }
            }
        }
    }
    // The graph: every edge of the area, and the line's legs inside it, each cut where another meets it.
    let mut nodes: Vec<P2> = Vec::new();
    let mut index: BTreeMap<(i64, i64), usize> = BTreeMap::new();
    let mut node = |q: P2| -> usize {
        let key = ((q.0 * 100.0).round() as i64, (q.1 * 100.0).round() as i64);
        *index.entry(key).or_insert_with(|| {
            nodes.push(q);
            nodes.len() - 1
        })
    };
    let around: Vec<(P2, P2)> = whole.rings().flat_map(|r| geom::ring_edges(r)).collect();
    let mut edges: BTreeSet<(usize, usize)> = BTreeSet::new();
    let mut drawn: BTreeSet<(usize, usize)> = BTreeSet::new();
    // An edge from `a` to `b` in parts, at each `cuts` along it.
    let mut parts = |a: P2, b: P2, mut cuts: Vec<f64>, kept: &mut dyn FnMut(P2) -> bool, into: &mut BTreeSet<(usize, usize)>| {
        cuts.extend([0.0, 1.0]);
        cuts.sort_by(f64::total_cmp);
        for w in cuts.windows(2) {
            let (Some(t0), Some(t1)) = (w.first(), w.get(1)) else { continue };
            let (p, q) = (a + (b - a) * *t0, a + (b - a) * *t1);
            if !kept((p + q) * 0.5) {
                continue;
            }
            let (i, j) = (node(p), node(q));
            if i != j {
                into.insert((i.min(j), i.max(j)));
            }
        }
    };
    for (a, b) in &around {
        let cuts = line.iter().filter_map(|(c, d)| hit(*a, *b, *c, *d).map(|(t, _)| t)).collect();
        parts(*a, *b, cuts, &mut |_| true, &mut edges);
    }
    for (c, d) in &line {
        let cuts = around.iter().filter_map(|(a, b)| hit(*c, *d, *a, *b).map(|(t, _)| t)).collect();
        parts(*c, *d, cuts, &mut |mid| whole.within(mid), &mut drawn);
    }
    if nodes.len() > MAX_POINTS.saturating_mul(4) {
        return Err(format!("the split makes more than {} corners: draw a simpler line", MAX_POINTS.saturating_mul(4)));
    }
    // A leg that ends inside, reaching nothing, cuts nothing: taken off, and what then ends inside after it.
    loop {
        let mut degree: BTreeMap<usize, usize> = BTreeMap::new();
        for (i, j) in edges.iter().chain(&drawn) {
            *degree.entry(*i).or_default() += 1;
            *degree.entry(*j).or_default() += 1;
        }
        let before = drawn.len();
        drawn.retain(|(i, j)| degree.get(i).copied().unwrap_or(0) > 1 && degree.get(j).copied().unwrap_or(0) > 1);
        if drawn.len() == before {
            break;
        }
    }
    if drawn.is_empty() {
        return Ok(vec![whole]);
    }
    edges.extend(drawn);
    // Round each corner, the ways out of it in turn: counter-clockwise from +x.
    let mut out_of: Vec<Vec<usize>> = vec![Vec::new(); nodes.len()];
    for (i, j) in &edges {
        if let Some(list) = out_of.get_mut(*i) {
            list.push(*j);
        }
        if let Some(list) = out_of.get_mut(*j) {
            list.push(*i);
        }
    }
    let at = |i: usize| nodes.get(i).copied().unwrap_or_default();
    for (i, list) in out_of.iter_mut().enumerate() {
        let from = at(i);
        list.sort_by(|a, b| {
            let (p, q) = (at(*a) - from, at(*b) - from);
            p.1.atan2(p.0).total_cmp(&q.1.atan2(q.0))
        });
    }
    // Each face, walked with it on the left: at a corner, the next way out clockwise from the way come.
    let mut walked: BTreeSet<(usize, usize)> = BTreeSet::new();
    let mut loops: Vec<Vec<P2>> = Vec::new();
    for (i, j) in edges.iter().flat_map(|(i, j)| [(*i, *j), (*j, *i)]) {
        if walked.contains(&(i, j)) {
            continue;
        }
        let (mut u, mut v) = (i, j);
        let mut ring = Vec::new();
        while walked.insert((u, v)) {
            ring.push(at(u));
            let Some(list) = out_of.get(v) else { break };
            let Some(back) = list.iter().position(|w| *w == u) else { break };
            let Some(next) = list.get((back + list.len() - 1) % list.len()).copied() else { break };
            (u, v) = (v, next);
        }
        if ring.len() >= 3 {
            loops.push(ring);
        }
    }
    // Counter-clockwise, a loop is a face's outline: a piece where it lies in the area. Clockwise, the hole it is in
    // the piece round it; round the whole area, no piece's.
    let mut faces: Vec<Face> = Vec::new();
    let mut holes_found: Vec<Vec<P2>> = Vec::new();
    for ring in loops {
        let area = geom::area(&ring);
        if area > 1e-3 {
            if interior(&ring).is_some_and(|q| whole.holds(q) && !whole.on_edge(q)) {
                faces.push(Face { outer: ring, holes: Vec::new() });
            }
        } else if area < -1e-3 {
            holes_found.push(ring.into_iter().rev().collect());
        }
    }
    for hole in holes_found {
        let (Some(q), size) = (interior(&hole), geom::area(&hole).abs()) else { continue };
        let round = faces
            .iter_mut()
            .filter(|f| geom::area(&f.outer).abs() > size * (1.0 + 1e-9) + 1e-3 && geom::contains(&f.outer, q))
            .min_by(|a, b| geom::area(&a.outer).abs().total_cmp(&geom::area(&b.outer).abs()));
        if let Some(f) = round {
            f.holes.push(hole);
        }
    }
    Ok(faces)
}

/// The old top at `q`, mm in the project's z: the plane of the piece it lies in, the nearest's past them all.
fn height(old: &[Piece], q: P2) -> Option<f64> {
    old.iter().find(|(ring, _)| in_convex(ring, q)).map(|(_, plane)| plane.at(q)).or_else(|| {
        let near = |ring: &[P2]| geom::ring_edges(ring).map(|(a, b)| geom::dist_to_segment(q, a, b)).fold(f64::INFINITY, f64::min);
        old.iter().min_by(|a, b| near(&a.0).total_cmp(&near(&b.0))).map(|(_, plane)| plane.at(q))
    })
}

/// The line with a corner wherever it crosses a fold of the old top or one of its split lines, and the folds it crosses:
/// the edges of the pieces of the old top it passes through.
fn folded(chain: &[P2], closed: bool, old: &[Piece], lines: &[SplitLine]) -> (Vec<P2>, Vec<(P2, P2)>) {
    let line = legs(chain, closed);
    let mut crossed: Vec<(P2, P2)> = Vec::new();
    for (ring, _) in old {
        let through =
            line.iter().any(|(a, b)| in_convex(ring, (*a + *b) * 0.5) || geom::ring_edges(ring).any(|(c, d)| hit(*a, *b, c, d).is_some()));
        if through {
            crossed.extend(geom::ring_edges(ring));
        }
    }
    let across: Vec<(P2, P2)> = crossed.iter().copied().chain(lines.iter().map(|l| (l.a, l.b))).collect();
    let mut out: Vec<P2> = Vec::new();
    for (a, b) in &line {
        let len = a.dist(*b);
        let mut cuts: Vec<f64> = across.iter().filter_map(|(c, d)| hit(*a, *b, *c, *d).map(|(t, _)| t)).collect();
        cuts.push(0.0);
        cuts.sort_by(f64::total_cmp);
        // No two corners nearer than two shape points may be, nor one that near the leg's end.
        let mut last = f64::NEG_INFINITY;
        for t in cuts {
            if (t - last) * len > 2.0 * TOL && (1.0 - t) * len > 2.0 * TOL {
                out.push(*a + (*b - *a) * t);
                last = t;
            }
        }
    }
    if let (false, Some(end)) = (closed, chain.last()) {
        out.push(*end);
    }
    (out, crossed)
}

/// `line` in the parts that lie well inside `face`, cut where the split line crosses it.
fn inside(face: &Face, line: (P2, P2), split: &[(P2, P2)]) -> Vec<(P2, P2)> {
    let (a, b) = line;
    let mut cuts: Vec<f64> = split.iter().filter_map(|(c, d)| hit(a, b, *c, *d).map(|(t, _)| t)).collect();
    cuts.extend([0.0, 1.0]);
    cuts.sort_by(f64::total_cmp);
    cuts.windows(2)
        .filter_map(|w| Some((a + (b - a) * *w.first()?, a + (b - a) * *w.get(1)?)))
        .filter(|(p, q)| p.dist(*q) > TOL && face.within((*p + *q) * 0.5))
        .collect()
}

/// The piece of toposolid `t` over `face`: the points and split lines of `t` that lie in it, a point at the old top's
/// height on each corner the split made, and the folds the split line crossed as split lines.
fn piece(t: &Toposolid, face: &Face, old: &[Piece], base: f64, split: &[(P2, P2)], crossed: &[(P2, P2)]) -> Toposolid {
    let mut points: Vec<ShapePoint> = t.shape.points.iter().filter(|x| face.holds(x.at)).cloned().collect();
    let was_corner = |q: P2| std::iter::once(&t.boundary).chain(&t.openings).flatten().any(|c| c.dist(q) <= TOL);
    for q in face.rings().flatten().copied() {
        if was_corner(q) || points.iter().any(|x| x.at.dist(q) <= TOL) {
            continue;
        }
        let z = height(old, q).map_or(0.0, |h| h - base);
        points.push(ShapePoint { at: q, z, ..Default::default() });
    }
    // An end of a line is a point of the piece or a corner of it: the point or corner itself, where one is that near.
    let ends: Vec<P2> = points.iter().map(|x| x.at).chain(face.rings().flatten().copied()).collect();
    let end = |q: P2| ends.iter().find(|e| e.dist(q) <= TOL).copied();
    let mut lines: Vec<SplitLine> = Vec::new();
    let mut have: BTreeSet<[(i64, i64); 2]> = BTreeSet::new();
    let mut add = |a: P2, b: P2, lines: &mut Vec<SplitLine>| {
        let (Some(a), Some(b)) = (end(a), end(b)) else { return };
        let key = |q: P2| ((q.0 * 100.0).round() as i64, (q.1 * 100.0).round() as i64);
        let k = if key(a) <= key(b) { [key(a), key(b)] } else { [key(b), key(a)] };
        if a.dist(b) > TOL && lines.len() < MAX_SPLIT_LINES && have.insert(k) {
            lines.push(SplitLine { a, b, ..Default::default() });
        }
    };
    for l in &t.shape.lines {
        for (a, b) in inside(face, (l.a, l.b), split) {
            add(a, b, &mut lines);
        }
    }
    for fold in crossed {
        for (a, b) in inside(face, *fold, split) {
            add(a, b, &mut lines);
        }
    }
    let labels = t.labels.iter().filter(|l| [l.a, l.b, (l.a + l.b) * 0.5].into_iter().any(|q| face.holds(q))).cloned().collect();
    Toposolid { boundary: face.outer.clone(), openings: face.holes.clone(), shape: Shape { points, lines }, labels, ..t.clone() }
}

/// A name no toposolid has: `word` and the first number free.
fn free_name(m: &Model, taken: &mut BTreeSet<String>) -> String {
    let word = m.language.word(bimcraft_i18n::msg!("Toposolid"));
    let name = (1..).map(|k| format!("{word} {k}")).find(|n| !taken.contains(n)).unwrap_or_default();
    taken.insert(name.clone());
    name
}

/// The `split_toposolid` command.
pub fn split_toposolid(s: &mut Session, p: &Value) -> Result<Value, String> {
    let c = "split_toposolid";
    only(c, p, &["id", "sketch", "closed"])?;
    let m = &s.model;
    let id = element_id(c, m, p.get("id").ok_or_else(|| bad(c, "`id`, the toposolid to split, is required"))?)?;
    if matches!(m.elements.get(id), Some(Element::Toposurface(_))) {
        return Err(bad(c, format!("{id}: {}", crate::site::toposurface::KEPT)));
    }
    let Some(Element::Toposolid(t)) = m.elements.get(id).cloned() else {
        return Err(bad(c, format!("{id} is not a toposolid")));
    };
    if t.host.is_some() {
        return Err(bad(c, format!("{id} is a sub-division. Split its toposolid instead")));
    }
    let closed = flag(c, p, "closed")?;
    let sketch = points(c, p, "sketch")?;
    if sketch.len() < if closed { 3 } else { 2 } {
        return Err(bad(c, "`sketch` is the split line, [[x, y], …]: two points at least, three for a closed loop"));
    }
    let old = topo::whole_top(m, &t);
    let (chain, crossed) = folded(&sketch, closed, &old, &t.shape.lines);
    let faces = cut(&t.boundary, &t.openings, &chain, closed).map_err(|e| bad(c, e))?;
    if faces.len() < 2 {
        return Err(bad(c, MISSES));
    }
    if let Some(small) = faces.iter().map(Face::area).find(|a| *a < MIN_PIECE) {
        return Err(bad(c, format!("A piece would be {:.2} m², too small: move the line", small / 1e6)));
    }
    let base = m.elevation(t.level) + t.offset;
    let split = legs(&chain, closed);
    let mut pieces: Vec<Toposolid> = faces.iter().map(|f| piece(&t, f, &old, base, &split, &crossed)).collect();
    // The piece with the toposolid's first corner is the toposolid still; the others are new, with names of their own.
    let first = t.boundary.first().copied().unwrap_or_default();
    let keeps = faces.iter().position(|f| f.outer.iter().any(|q| q.dist(first) <= TOL)).unwrap_or(0);
    pieces.swap(0, keeps);
    let mut faces = faces;
    faces.swap(0, keeps);
    let mut taken: BTreeSet<String> = m
        .elements
        .values()
        .filter_map(|e| match e {
            Element::Toposolid(x) => Some(x.name.clone()),
            _ => None,
        })
        .collect();
    for new in pieces.iter_mut().skip(1) {
        new.name = free_name(m, &mut taken);
    }
    // Its sub-divisions: each cut by the same line, each part on the piece it lies in.
    let host = m.guid(id);
    let mut parts: Vec<(Option<Id>, Toposolid, usize)> = Vec::new();
    for (sub_id, sub) in topo::subdivisions(m, host) {
        let cut_up = cut(&sub.boundary, &[], &chain, closed).map_err(|e| bad(c, e))?;
        if cut_up.iter().any(|f| !f.holes.is_empty()) {
            return Err(bad(
                c,
                format!("the loop lies inside sub-division {sub_id}, which would be left with a hole: draw the line across it"),
            ));
        }
        for (k, part) in cut_up.iter().filter(|f| f.area() > 1.0).enumerate() {
            let on = interior(&part.outer).and_then(|q| faces.iter().position(|f| f.holds(q))).unwrap_or(0);
            let mut new = Toposolid { boundary: part.outer.clone(), ..sub.clone() };
            if k > 0 {
                new.name = free_name(m, &mut taken);
            }
            parts.push(((k == 0).then_some(sub_id), new, on));
        }
    }
    let m = s.model_mut();
    let mut ids: Vec<Id> = Vec::with_capacity(pieces.len());
    for (k, new) in pieces.into_iter().enumerate() {
        if k == 0 {
            m.elements.insert(id, Element::Toposolid(new));
            ids.push(id);
        } else {
            ids.push(m.insert(Element::Toposolid(new)));
        }
    }
    let mut subdivisions: Vec<Id> = Vec::new();
    for (kept, mut new, on) in parts {
        new.host = ids.get(on).map(|i| m.guid(*i));
        match kept {
            Some(sub_id) => {
                m.elements.insert(sub_id, Element::Toposolid(new));
                subdivisions.push(sub_id);
            }
            None => subdivisions.push(m.insert(Element::Toposolid(new))),
        }
    }
    // What stands on the toposolid goes with the piece it stands on: a component by its point, a railing and a wall
    // whose base is attached by where its line begins.
    let pieces: Vec<(Id, crate::ids::Guid)> = ids.iter().map(|i| (*i, m.guid(*i))).collect();
    let piece_at = |q: P2| faces.iter().position(|f| f.holds(q)).and_then(|k| pieces.get(k)).map(|(_, g)| *g);
    let standing: Vec<Id> = m.lookup().referrers(&host).collect();
    let mut moved: Vec<Id> = Vec::new();
    for other in standing {
        let to = match m.elements.get(other) {
            Some(Element::Component(c)) => match c.host {
                Some(crate::hosting::Hosted { host: crate::hosting::HostRef::Face { element, .. }, .. }) if element == host => {
                    piece_at(c.at)
                }
                _ => None,
            },
            Some(Element::Wall(w)) if w.attach_base == Some(host) => piece_at(w.start),
            Some(Element::Railing(r)) if r.hosts.contains(&host) => r.path.first().and_then(|q| piece_at(*q)),
            _ => None,
        };
        let Some(to) = to.filter(|g| *g != host) else { continue };
        match m.elements.get_mut(other) {
            Some(Element::Component(c)) => {
                if let Some(crate::hosting::Hosted { host: crate::hosting::HostRef::Face { element, .. }, .. }) = c.host.as_mut() {
                    *element = to;
                }
            }
            Some(Element::Wall(w)) => w.attach_base = Some(to),
            Some(Element::Railing(r)) => r.hosts.iter_mut().filter(|g| **g == host).for_each(|g| *g = to),
            _ => {}
        }
        moved.push(other);
    }
    Ok(json!({"ids": ids, "pieces": ids.len(), "subdivisions": subdivisions, "moved": moved}))
}
