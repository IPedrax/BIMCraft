//! A toposolid's ground with its sub-divisions (Revit's Sub-Divide): what each shows on top, the slabs it is made of, and
//! how much it holds. A sub-division lies on its host's top raised by its offset; its host is cut under it down to the
//! sub-division's bottom, so every spot of the ground has one top, one surface pattern and one material
//! ([the site](../../../../docs/areas/site.md#sub-divisions)).
//!
//! With thickness `t` of its type and offset `o`, a sub-division's top is its host's plus `o`, and its bottom its host's
//! plus `min(o, 0)` less `t`: raised, it stands on the ground with `t` of it below; lowered, it is dug in. Its host's top
//! under it is that bottom, so the two never overlap and nothing is left between them.
//!
//! A toposolid follows its top, its thickness under it, unless its type has a variable layer: then its bottom is level,
//! its thickness under the lowest point of its top, as Revit's is ([`Model::toposolid_under`]).

use crate::geom::{self, P2};
use crate::ids::Guid;
use crate::model::{Element, Id, Model, Toposolid};
use crate::walls::{self, Plane};

/// A piece of a top: a convex ring in plan, counter-clockwise, and the plane over it.
pub type Piece = (Vec<P2>, Plane);

/// A slab of a toposolid: a ring in plan and the planes it stands between, plumb.
#[derive(Clone, Debug, PartialEq)]
pub struct Slab {
    pub ring: Vec<P2>,
    pub bottom: Plane,
    pub top: Plane,
    /// The ground's own top over it, where its top is lower: under a sub-division, and where something excavates it. Its
    /// type's layers are measured down from there, so what is cut away takes the layers it went through with it.
    pub crust: Option<Plane>,
}

impl Slab {
    /// Its bottom face in space.
    pub fn floor(&self) -> Vec<[f64; 3]> {
        self.bottom.lift(&self.ring)
    }

    /// Its top face in space.
    pub fn roof(&self) -> Vec<[f64; 3]> {
        self.top.lift(&self.ring)
    }

    /// The most it rises from its bottom to its top, at one of its corners.
    pub fn rise(&self) -> f64 {
        self.ring.iter().map(|q| self.top.at(*q) - self.bottom.at(*q)).fold(0.0, f64::max)
    }

    /// How much it holds, mm³: both faces are planes, so its area in plan times how far apart they are at its middle.
    pub fn volume(&self) -> f64 {
        let c = geom::centroid(&self.ring);
        geom::area(&self.ring).abs() * (self.top.at(c) - self.bottom.at(c))
    }
}

/// The sub-divisions of the toposolid whose GUID is `host`, by id, in the order of their ids.
pub fn subdivisions(m: &Model, host: Guid) -> Vec<(Id, &Toposolid)> {
    m.lookup()
        .rare("toposolid")
        .filter_map(|id| match m.elements.get(id) {
            Some(Element::Toposolid(t)) if t.host == Some(host) => Some((id, t)),
            _ => None,
        })
        .collect()
}

/// The toposolid `t` is a sub-division of, when it is one and its host is there.
pub fn host_of<'m>(m: &'m Model, t: &Toposolid) -> Option<&'m Toposolid> {
    match m.elements.get(t.host?) {
        Some(Element::Toposolid(h)) if h.host.is_none() => Some(h),
        _ => None,
    }
}

/// A toposolid's whole top as its points and split lines shape it, its sub-divisions not taken out: convex pieces with
/// their planes. A sub-division's is its host's. Kept by what it is made of ([`crate::derived::Derived::top`]).
pub fn whole_top(m: &Model, t: &Toposolid) -> Vec<Piece> {
    let ground = match t.host {
        Some(_) => match host_of(m, t) {
            Some(h) => h,
            None => return Vec::new(),
        },
        None => t,
    };
    let f = m.toposolid_as_floor(ground);
    let key = {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        let bits = |x: f64| x.to_bits();
        for q in &f.boundary {
            (bits(q.0), bits(q.1)).hash(&mut h);
        }
        for ring in &f.openings {
            ring.len().hash(&mut h);
            for q in ring {
                (bits(q.0), bits(q.1)).hash(&mut h);
            }
        }
        f.shape.points.len().hash(&mut h);
        for x in &f.shape.points {
            (bits(x.at.0), bits(x.at.1), bits(x.z)).hash(&mut h);
        }
        for l in &f.shape.lines {
            (bits(l.a.0), bits(l.a.1), bits(l.b.0), bits(l.b.1)).hash(&mut h);
        }
        bits(m.elevation(f.level) + f.offset).hash(&mut h);
        h.finish()
    };
    // A plane no hole cuts comes as its outline, convex or not: in convex pieces here, as everything that reads a top
    // takes them.
    m.derived
        .top(key, || {
            m.floor_faces(&f)
                .into_iter()
                .flat_map(|(ring, plane)| walls::convex_pieces(&ring).into_iter().map(move |r| (r, plane)))
                .collect()
        })
        .as_ref()
        .clone()
}

/// The parts of `ring` (convex, counter-clockwise) inside `region` (simple, either way round): convex pieces,
/// counter-clockwise.
pub fn inside(ring: &[P2], region: &[P2]) -> Vec<Vec<P2>> {
    walls::convex_pieces(region).iter().filter_map(|piece| walls::split(ring.to_vec(), piece).0).collect()
}

/// The parts of `ring` (convex, counter-clockwise) outside every one of `regions`: convex pieces, counter-clockwise.
pub fn outside(ring: &[P2], regions: &[&[P2]]) -> Vec<Vec<P2>> {
    regions.iter().fold(vec![ring.to_vec()], |pieces, region| walls::minus(&pieces, region))
}

/// How much of `a` lies over `b`, mm² in plan: both simple rings, either way round.
pub fn overlap(a: &[P2], b: &[P2]) -> f64 {
    walls::convex_pieces(a).iter().flat_map(|piece| inside(piece, b)).map(|r| geom::area(&r).abs()).sum()
}

/// What toposolid `t` shows on top: a host's whole top less its sub-divisions; a sub-division's, its host's top inside
/// its boundary, raised by its offset. None for a sub-division whose host isn't there.
pub fn top(m: &Model, t: &Toposolid) -> Vec<Piece> {
    let whole = whole_top(m, t);
    match t.host {
        // A path: its top tilted across, stretch by stretch of its centreline.
        Some(_) if t.path.is_some() => t
            .path
            .as_ref()
            .map_or_else(Vec::new, |spec| crate::site::path::pieces(t, spec, &whole).into_iter().map(|(r, top, _)| (r, top)).collect()),
        // A terrace: level at its own height.
        Some(_) if t.flat_top.is_some() => {
            let level = Plane::flat(t.flat_top.unwrap_or(0.0));
            whole.iter().flat_map(|(ring, _)| inside(ring, &t.boundary).into_iter().map(move |r| (r, level))).collect()
        }
        Some(_) => whole
            .iter()
            .flat_map(|(ring, plane)| inside(ring, &t.boundary).into_iter().map(move |r| (r, Plane { z: plane.z + t.offset, ..*plane })))
            .collect(),
        None => {
            let subs = subdivisions_of(m, t);
            if subs.is_empty() {
                return whole;
            }
            let regions: Vec<&[P2]> = subs.iter().map(|s| s.boundary.as_slice()).collect();
            whole.iter().flat_map(|(ring, plane)| outside(ring, &regions).into_iter().map(move |r| (r, *plane))).collect()
        }
    }
}

/// The sub-divisions of host `t`, found by its GUID; none for a sub-division, or one the model doesn't hold.
pub fn subdivisions_of<'m>(m: &'m Model, t: &Toposolid) -> Vec<&'m Toposolid> {
    if t.host.is_some() {
        return Vec::new();
    }
    let look = m.lookup();
    let grounds: Vec<(Id, &Toposolid)> = look
        .rare("toposolid")
        .filter_map(|id| match m.elements.get(id) {
            Some(Element::Toposolid(x)) => Some((id, x)),
            _ => None,
        })
        .collect();
    // Most projects have no sub-division: nothing more to look for.
    if !grounds.iter().any(|(_, x)| x.host.is_some()) {
        return Vec::new();
    }
    // `t` is the model's own, or a copy of one (as a drag previews it): the one at its place, else the one equal to it.
    let Some(guid) =
        grounds.iter().find(|(_, x)| std::ptr::eq(*x, t)).or_else(|| grounds.iter().find(|(_, x)| *x == t)).map(|(id, _)| m.guid(*id))
    else {
        return Vec::new();
    };
    grounds.into_iter().filter(|(_, x)| x.host == Some(guid)).map(|(_, x)| x).collect()
}

/// What is left of a host's ground under sub-division `sub`, over one piece of the host's whole top: each part of the
/// piece inside the sub-division, with the plane the ground is cut down to there (the sub-division's bottom). Under a
/// terrace filled over the ground, that is the ground itself.
pub fn left_under(m: &Model, sub: &Toposolid, ring: &[P2], plane: Plane) -> Vec<(Vec<P2>, Plane)> {
    let pieces = inside(ring, &sub.boundary);
    match sub.flat_top {
        Some(level) => {
            let bottom = Plane::flat(level - m.toposolid_thickness(sub));
            let mut out = Vec::new();
            for piece in pieces {
                let cut = geom::clip(&piece, |q| plane.at(q) - bottom.at(q));
                if cut.len() >= 3 && geom::area(&cut).abs() > 1e-6 {
                    out.push((cut, bottom));
                }
                let fill = geom::clip(&piece, |q| bottom.at(q) - plane.at(q));
                if fill.len() >= 3 && geom::area(&fill).abs() > 1e-6 {
                    out.push((fill, plane));
                }
            }
            out
        }
        None => {
            let d = depth(m, sub);
            pieces.into_iter().map(|piece| (piece, Plane { z: plane.z - d, ..plane })).collect()
        }
    }
}

/// How deep a sub-division's bottom lies under its host's top, mm: its type's thickness, and its offset's depth when it is
/// lowered.
pub fn depth(m: &Model, sub: &Toposolid) -> f64 {
    m.toposolid_thickness(sub) - sub.offset.min(0.0)
}

/// Toposolid `t`'s slabs, less what excavates it ([`crate::site::excavate`]). A host's are its top's pieces its thickness deep, and under each sub-division what is left of it
/// below the sub-division's bottom; with a variable layer they run down to its level underside instead. A sub-division's
/// are its top's pieces down to its bottom.
pub fn slabs(m: &Model, t: &Toposolid) -> Vec<Slab> {
    let whole = whole_slabs(m, t);
    crate::site::excavate::dug(m, t, whole)
}

/// [`slabs`] before anything excavates them: the toposolid as its top, its type and its sub-divisions make it.
pub fn whole_slabs(m: &Model, t: &Toposolid) -> Vec<Slab> {
    let thickness = m.toposolid_thickness(t);
    let under = m.toposolid_under(t).map(|(plane, _)| plane);
    // A slab from `top` down: `rise` deep, or to the level underside.
    let slab =
        |ring: Vec<P2>, top: Plane, rise: f64| Slab { ring, bottom: under.unwrap_or(Plane { z: top.z - rise, ..top }), top, crust: None };
    match t.host {
        // A path: its top tilted, its bottom the ground's own slope under it, so it lies flush in the ground it cuts.
        Some(_) if t.path.is_some() => {
            let rise = thickness + t.offset.max(0.0);
            let whole = whole_top(m, t);
            t.path.as_ref().map_or_else(Vec::new, |spec| {
                crate::site::path::pieces(t, spec, &whole)
                    .into_iter()
                    .map(|(ring, top, base)| Slab { ring, bottom: Plane { z: base.z - rise, ..base }, top, crust: None })
                    .filter(|s| s.rise() > 0.01)
                    .collect()
            })
        }
        // A terrace: from its level top down its thickness where the ground stands that high, and down to the ground
        // where it is filled over it.
        Some(_) if t.flat_top.is_some() => {
            let level = t.flat_top.unwrap_or(0.0);
            let (top, bottom) = (Plane::flat(level), Plane::flat(level - thickness));
            let mut out = Vec::new();
            for (ring, ground) in whole_top(m, t) {
                for piece in inside(&ring, &t.boundary) {
                    let cut = geom::clip(&piece, |q| ground.at(q) - bottom.at(q));
                    if cut.len() >= 3 && geom::area(&cut).abs() > 1e-6 {
                        out.push(Slab { ring: cut, bottom, top, crust: None });
                    }
                    let fill = geom::clip(&piece, |q| bottom.at(q) - ground.at(q));
                    if fill.len() >= 3 && geom::area(&fill).abs() > 1e-6 {
                        out.push(Slab { ring: fill, bottom: ground, top, crust: None });
                    }
                }
            }
            out
        }
        Some(_) => {
            let rise = thickness + t.offset.max(0.0);
            top(m, t).into_iter().map(|(ring, plane)| slab(ring, plane, rise)).collect()
        }
        // A level bottom at a height of its own: down to it, and where the top comes nearer than the type's thickness,
        // that thickness still, the bottom dropping under it.
        None if t.flat_bottom.is_some() => {
            let level = Plane::flat(t.flat_bottom.unwrap_or(0.0));
            let mut out = Vec::new();
            let mut lay = |ring: Vec<P2>, top: Plane, least: f64, crust: Option<Plane>| {
                let over = |q: P2| top.at(q) - least - level.at(q);
                let deep = geom::clip(&ring, over);
                if deep.len() >= 3 && geom::area(&deep).abs() > 1e-6 {
                    out.push(Slab { ring: deep, bottom: level, top, crust });
                }
                let thin = geom::clip(&ring, |q| -over(q));
                if least > 0.01 && thin.len() >= 3 && geom::area(&thin).abs() > 1e-6 {
                    out.push(Slab { ring: thin, bottom: Plane { z: top.z - least, ..top }, top, crust });
                }
            };
            for (ring, plane) in top(m, t) {
                lay(ring, plane, thickness, None);
            }
            // Under a sub-division, what is left of the ground below the sub-division's bottom.
            let subs = subdivisions_of(m, t);
            for (ring, plane) in if subs.is_empty() { Vec::new() } else { whole_top(m, t) } {
                for sub in &subs {
                    for (piece, left) in left_under(m, sub, &ring, plane) {
                        // As thick as the type under what is left, less what the sub-division took of it.
                        let taken = plane.at(geom::centroid(&piece)) - left.at(geom::centroid(&piece));
                        lay(piece, left, (thickness - taken).max(0.0), Some(plane));
                    }
                }
            }
            out
        }
        None => {
            let mut out: Vec<Slab> = top(m, t).into_iter().map(|(ring, plane)| slab(ring, plane, thickness)).collect();
            let subs = subdivisions_of(m, t);
            if subs.is_empty() {
                return out;
            }
            for (ring, plane) in whole_top(m, t) {
                for sub in &subs {
                    // What is left of the ground under the sub-division: from its bottom down.
                    for (piece, left) in left_under(m, sub, &ring, plane) {
                        match under {
                            // Down to the ground's own underside, its type's thickness under its top.
                            None => {
                                let bottom = Plane { z: plane.z - thickness, ..plane };
                                let kept = geom::clip(&piece, |q| left.at(q) - bottom.at(q) - 0.01);
                                if kept.len() >= 3 && geom::area(&kept).abs() > 1e-6 {
                                    out.push(Slab { ring: kept, bottom, top: left, crust: Some(plane) });
                                }
                            }
                            // Down to the level underside, where the sub-division's bottom is still over it.
                            Some(u) => {
                                let kept = geom::clip(&piece, |q| left.at(q) - u.at(q));
                                if kept.len() >= 3 && geom::area(&kept).abs() > 1e-6 {
                                    let made = Slab { crust: Some(plane), ..slab(kept, left, 0.0) };
                                    if made.rise() > 0.01 {
                                        out.push(made);
                                    }
                                }
                            }
                        }
                    }
                }
            }
            out
        }
    }
}

/// How much toposolid `t` holds, mm³: its slabs'.
pub fn volume(m: &Model, t: &Toposolid) -> f64 {
    slabs(m, t).iter().map(Slab::volume).sum()
}

/// What a lowered sub-division digs out of its host, mm³: its area times how far under its host's top it lies (Revit's
/// Excavation Volume). 0 for one raised or level, and for a toposolid of its own.
pub fn excavation(t: &Toposolid) -> f64 {
    match t.host {
        Some(_) if t.offset < 0.0 => geom::area(&t.boundary).abs() * -t.offset,
        _ => 0.0,
    }
}

/// Toposolid `t`'s Folding Lines: where two planes of its top meet inside its outline, each end at the top's height there
/// (the project's z). None for a sub-division, whose top is its toposolid's, nor for one with Smooth Shading, whose top
/// shades as one surface.
pub fn folds(m: &Model, t: &Toposolid) -> Vec<[[f64; 3]; 2]> {
    if t.smooth || t.host.is_some() {
        return Vec::new();
    }
    let key = |p: P2| ((p.0 * 100.0).round() as i64, (p.1 * 100.0).round() as i64);
    // Each edge of the top's convex pieces once, with the planes either side: a fold where two differ.
    type Edge = ((i64, i64), (i64, i64));
    let mut edges: std::collections::BTreeMap<Edge, (P2, P2, Vec<Plane>)> = std::collections::BTreeMap::new();
    for (ring, plane) in whole_top(m, t) {
        for (a, b) in geom::ring_edges(&ring) {
            let k = if key(a) <= key(b) { (key(a), key(b)) } else { (key(b), key(a)) };
            edges.entry(k).or_insert_with(|| (a, b, Vec::new())).2.push(plane);
        }
    }
    let same = |p: &Plane, q: &Plane| (p.z - q.z).abs() < 1e-6 && p.g.dist(q.g) < 1e-9;
    edges
        .into_values()
        .filter_map(|(a, b, planes)| match planes.as_slice() {
            [p, q] if !same(p, q) => Some([[a.0, a.1, p.at(a)], [b.0, b.1, p.at(b)]]),
            _ => None,
        })
        .collect()
}

/// `ring` (convex) in two: where `f` is 0 or more, and where it is less. Either is empty where nothing of the ring is there.
fn split(ring: &[P2], f: impl Fn(P2) -> f64) -> (Vec<P2>, Vec<P2>) {
    // Most planes of a ground's layers never cross inside a slab: all of it is on one side.
    if ring.iter().all(|q| f(*q) >= -1e-9) {
        return (ring.to_vec(), Vec::new());
    }
    if ring.iter().all(|q| f(*q) <= 1e-9) {
        return (Vec::new(), ring.to_vec());
    }
    let whole = |r: Vec<P2>| if r.len() >= 3 && geom::area(&r).abs() > 1e-6 { r } else { Vec::new() };
    (whole(geom::clip(ring, &f)), whole(geom::clip(ring, |q| -f(q))))
}

/// A toposolid's slabs layer by layer, as its type's `layers` lie in the ground: from its top down each as thick as it says,
/// the variable one (if `variable`) taking what is left over the layers under it, which lie level on the bottom; without
/// one, the last runs down to the bottom. Each layer's slabs, in the layers' order; a layer nothing is left of has none.
/// A slab cut from above (its `crust` over its top) has only the layers the cut left. A slab's ring is taken as convex.
pub fn layer_slabs(slabs: &[Slab], layers: &[crate::model::Layer], variable: Option<crate::model::Variable>) -> Vec<Vec<Slab>> {
    let total: f64 = layers.iter().map(|l| l.thickness).sum();
    let mut out = vec![Vec::new(); layers.len()];
    for slab in slabs {
        let crust = slab.crust.unwrap_or(slab.top);
        // Where layer `k` starts: under the crust by what lies over it; under a variable layer, over the bottom by what
        // lies from there down. Past the last layer, the bottom.
        let starts = |k: usize| {
            let above: f64 = layers.iter().take(k).map(|l| l.thickness).sum();
            match variable {
                _ if k >= layers.len() => slab.bottom,
                Some(v) if k > v.index => Plane { z: slab.bottom.z + (total - above), ..slab.bottom },
                _ => Plane { z: crust.z - above, ..crust },
            }
        };
        for (k, into) in out.iter_mut().enumerate() {
            let (upper, lower) = (starts(k), starts(k + 1));
            // The layer between its two planes, no higher than the slab's top and no lower than its bottom.
            let (under_top, over_top) = split(&slab.ring, |q| slab.top.at(q) - upper.at(q));
            for (ring, top) in [(under_top, upper), (over_top, slab.top)] {
                if ring.is_empty() {
                    continue;
                }
                let (over_bottom, under_bottom) = split(&ring, |q| lower.at(q) - slab.bottom.at(q));
                for (ring, bottom) in [(over_bottom, lower), (under_bottom, slab.bottom)] {
                    let (thick, _) = if ring.is_empty() { (ring, Vec::new()) } else { split(&ring, |q| top.at(q) - bottom.at(q) - 0.001) };
                    if !thick.is_empty() {
                        into.push(Slab { ring: thick, bottom, top, crust: None });
                    }
                }
            }
        }
    }
    out
}

/// A toposolid's slabs as one mesh: their bottoms and sides first, then their tops, which the 3D view shades as one smooth
/// surface (Smooth Shading) or as one face of flat facets, so no edge runs between them either way. Each slab is a ring in
/// plan, of any shape (a piece round a shaft is not convex), between its two planes. The triangles, each
/// counter-clockwise seen from outside, and how many come before the tops.
pub fn ground_mesh(slabs: &[Slab]) -> (Vec<[[f64; 3]; 3]>, usize) {
    let low = |slab: &Slab, q: P2| [q.0, q.1, slab.bottom.at(q)];
    let high = |slab: &Slab, q: P2| [q.0, q.1, slab.top.at(q)];
    // A side that another slab stands against, as high as this one all along it, is inside the ground: it is not
    // drawn, so no edge shows between two pieces of one top, in the 3D view or behind a section's cut. Asked just past
    // the side at three places along it, so a side two smaller slabs stand against is found too.
    let boxes: Vec<[f64; 4]> = slabs
        .iter()
        .map(|s| {
            s.ring.iter().fold([f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY], |b, q| {
                [b[0].min(q.0), b[1].min(q.1), b[2].max(q.0), b[3].max(q.1)]
            })
        })
        .collect();
    let all = boxes.iter().fold([f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY], |a, b| {
        [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])]
    });
    let side = (((all[2] - all[0]) * (all[3] - all[1])).max(1.0) / slabs.len().max(1) as f64).sqrt().max(1.0) * 2.0;
    let cell = |x: f64, y: f64| (((x - all[0]) / side).floor() as i64, ((y - all[1]) / side).floor() as i64);
    let mut grid: std::collections::BTreeMap<(i64, i64), Vec<usize>> = std::collections::BTreeMap::new();
    if all.iter().all(|v| v.is_finite()) {
        for (i, b) in boxes.iter().enumerate() {
            let ((x0, y0), (x1, y1)) = (cell(b[0], b[1]), cell(b[2], b[3]));
            for x in x0..=x1 {
                for y in y0..=y1 {
                    grid.entry((x, y)).or_default().push(i);
                }
            }
        }
    }
    let inside = |own: usize, slab: &Slab, a: P2, b: P2| {
        let len = a.dist(b);
        if len < 1e-6 {
            return true;
        }
        // Just past the side, outside this slab: its ring runs counter-clockwise, so to the right of the way it runs.
        let out = P2((b.1 - a.1) / len, -(b.0 - a.0) / len) * 0.02;
        [1.0 / 6.0, 0.5, 5.0 / 6.0].into_iter().all(|f| {
            let on = a + (b - a) * f;
            let q = on + out;
            grid.get(&cell(q.0, q.1)).into_iter().flatten().any(|&j| {
                let Some(other) = slabs.get(j).filter(|_| j != own) else { return false };
                geom::contains(&other.ring, q)
                    && other.bottom.at(on) <= slab.bottom.at(on) + 0.01
                    && other.top.at(on) >= slab.top.at(on) - 0.01
            })
        })
    };
    let mut flat = Vec::new();
    let mut tops = Vec::new();
    for (own, slab) in slabs.iter().enumerate() {
        if slab.ring.len() < 3 {
            continue;
        }
        let mut ring = slab.ring.clone();
        if geom::area(&ring) < 0.0 {
            ring.reverse();
        }
        let at = |i: usize| ring.get(i).copied().unwrap_or_default();
        for [i, j, k] in geom::triangulate(&ring) {
            // The bottom faces down: each triangle turned the other way.
            flat.push([low(slab, at(i)), low(slab, at(k)), low(slab, at(j))]);
            tops.push([high(slab, at(i)), high(slab, at(j)), high(slab, at(k))]);
        }
        let n = ring.len();
        for k in 0..n {
            let (a, b) = (at(k), at((k + 1) % n));
            if inside(own, slab, a, b) {
                continue;
            }
            // A side, in two triangles; none of one where the top comes down to the bottom at a corner.
            if high(slab, b)[2] - low(slab, b)[2] > 1e-9 {
                flat.push([low(slab, a), low(slab, b), high(slab, b)]);
            }
            if high(slab, a)[2] - low(slab, a)[2] > 1e-9 {
                flat.push([low(slab, a), high(slab, b), high(slab, a)]);
            }
        }
    }
    let caps = flat.len();
    flat.extend(tops);
    (flat, caps)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overlap_of_two_squares_is_their_shared_square() {
        let sq = |x: f64, y: f64, s: f64| vec![P2(x, y), P2(x + s, y), P2(x + s, y + s), P2(x, y + s)];
        assert!((overlap(&sq(0.0, 0.0, 10.0), &sq(5.0, 5.0, 10.0)) - 25.0).abs() < 1e-6);
        assert_eq!(overlap(&sq(0.0, 0.0, 10.0), &sq(20.0, 0.0, 10.0)), 0.0);
        // An L inside a square: all of it.
        let l = vec![P2(1.0, 1.0), P2(9.0, 1.0), P2(9.0, 4.0), P2(4.0, 4.0), P2(4.0, 9.0), P2(1.0, 9.0)];
        assert!((overlap(&l, &sq(0.0, 0.0, 10.0)) - geom::area(&l).abs()).abs() < 1e-6);
    }

    #[test]
    fn a_ground_mesh_puts_its_tops_last_and_cuts_a_ring_that_is_not_convex() {
        let slab = |ring: Vec<P2>, rise: f64| Slab { ring, bottom: Plane::flat(0.0), top: Plane::flat(rise), crust: None };
        let face = vec![P2(0.0, 0.0), P2(10.0, 0.0), P2(10.0, 10.0), P2(0.0, 10.0)];
        let (tris, caps) = ground_mesh(&[slab(face, 5.0)]);
        assert_eq!(tris.len(), 2 + 8 + 2);
        assert_eq!(caps, 10);
        assert!(tris[caps..].iter().all(|t| t.iter().all(|p| p[2] == 5.0)));
        // Two slabs side by side, as high as each other where they meet: the side between them is drawn by neither.
        let square = |x: f64| vec![P2(x, 0.0), P2(x + 10.0, 0.0), P2(x + 10.0, 10.0), P2(x, 10.0)];
        let (tris, caps) = ground_mesh(&[slab(square(0.0), 5.0), slab(square(10.0), 5.0)]);
        assert_eq!((tris.len(), caps), (2 * (2 + 6 + 2), 2 * (2 + 6)));
        assert!(!tris[..caps].iter().any(|t| t.iter().all(|p| p[0] == 10.0)), "no face stands between the two");
        // One of them lower: the higher one keeps its side over the step; the lower one's is against the higher.
        let (tris, _) = ground_mesh(&[slab(square(0.0), 5.0), slab(square(10.0), 3.0)]);
        assert_eq!(tris.len(), (2 + 8 + 2) + (2 + 6 + 2));
        // A side two smaller slabs stand against is inside too.
        let half = |y: f64| vec![P2(10.0, y), P2(20.0, y), P2(20.0, y + 5.0), P2(10.0, y + 5.0)];
        let (tris, caps) = ground_mesh(&[slab(square(0.0), 5.0), slab(half(0.0), 5.0), slab(half(5.0), 5.0)]);
        assert!(!tris[..caps].iter().any(|t| t.iter().all(|p| p[0] == 10.0)), "no face stands at the seam");
        // An L, clockwise: its top covers its own area, never the notch a fan from its first corner would span.
        let l = [[0.0, 0.0], [0.0, 10.0], [4.0, 10.0], [4.0, 4.0], [10.0, 4.0], [10.0, 0.0]].map(|[x, y]| P2(x, y));
        let (tris, caps) = ground_mesh(&[slab(l.to_vec(), 1.0)]);
        let area: f64 = tris[caps..].iter().map(|[a, b, c]| ((b[0] - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (b[1] - a[1])) / 2.0).sum();
        assert!((area - 64.0).abs() < 1e-9, "{area}");
    }
}
