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

use super::pieces::{self, Pieces, Top, extent, meet};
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
    /// Ground brought in under what it is filled under, over the ground's own top: made of its type's structural layers
    /// (from the first to the last, and what lies between them), never of its finishes ([`fill_layers`]).
    pub fill: bool,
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
pub fn whole_top(m: &Model, t: &Toposolid) -> Top {
    stamped_top(m, t).1
}

/// [`whole_top`], with the stamp of what it is made of.
fn stamped_top(m: &Model, t: &Toposolid) -> (u64, Top) {
    let ground = match t.host {
        Some(_) => match host_of(m, t) {
            Some(h) => h,
            None => return (0, Top::default()),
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
    let top = m.derived.top(key, || {
        m.floor_faces(&f)
            .into_iter()
            .flat_map(|(ring, plane)| {
                let pieces = if ring.len() == 3 { vec![ring] } else { walls::convex_pieces(&ring) };
                pieces.into_iter().map(move |r| (r, plane))
            })
            .collect::<Vec<Piece>>()
    });
    (key, top)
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
pub fn top(m: &Model, t: &Toposolid) -> Top {
    top_less(m, t, &subdivisions_of(m, t))
}

/// [`top`] of `t`, which stands for toposolid `id` as an edit would leave it: less that one's sub-divisions, which the model
/// finds by the ground it holds and not by one it doesn't.
pub(crate) fn top_as(m: &Model, id: Id, t: &Toposolid) -> Top {
    let subs = if t.host.is_some() { Vec::new() } else { divisions_of(m, m.guid(id)) };
    top_less(m, t, &subs)
}

/// [`top`], `subs` being the sub-divisions of `t`.
fn top_less(m: &Model, t: &Toposolid, subs: &[&Toposolid]) -> Top {
    let (stamp, whole) = stamped_top(m, t);
    if t.host.is_none() && subs.is_empty() {
        return whole;
    }
    // Kept as the whole one is, by that and what cuts it.
    let key = {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        let ring = |r: &[P2], h: &mut std::collections::hash_map::DefaultHasher| {
            r.len().hash(h);
            r.iter().for_each(|q| (q.0.to_bits(), q.1.to_bits()).hash(h));
        };
        (0x70u8, stamp, t.host.is_some()).hash(&mut h);
        if t.host.is_some() {
            ring(&t.boundary, &mut h);
            (t.offset.to_bits(), t.flat_top.map(f64::to_bits)).hash(&mut h);
            if let Some(spec) = &t.path {
                format!("{spec:?}").hash(&mut h);
            }
        }
        subs.iter().for_each(|s| ring(&s.boundary, &mut h));
        h.finish()
    };
    m.derived.top(key, || match t.host {
        // A path: its top tilted across, stretch by stretch of its centreline.
        Some(_) if t.path.is_some() => t
            .path
            .as_ref()
            .map_or_else(Vec::new, |spec| crate::site::path::pieces(t, spec, &whole).into_iter().map(|(r, top, _)| (r, top)).collect()),
        // A terrace: level at its own height.
        Some(_) if t.flat_top.is_some() => {
            let level = Plane::flat(t.flat_top.unwrap_or(0.0));
            under(&whole, &t.boundary).into_iter().map(|(_, ring, _)| (ring, level)).collect()
        }
        Some(_) => {
            under(&whole, &t.boundary).into_iter().map(|(_, ring, plane)| (ring, Plane { z: plane.z + t.offset, ..plane })).collect()
        }
        None => {
            // Each sub-division takes out of the pieces it lies over, and the rest stay as they are.
            let mut cut: std::collections::BTreeMap<usize, Vec<&[P2]>> = std::collections::BTreeMap::new();
            for sub in subs {
                for (i, _) in whole.near(&extent(&sub.boundary)) {
                    cut.entry(i).or_default().push(&sub.boundary);
                }
            }
            let mut out = Vec::with_capacity(whole.len());
            for (i, (ring, plane)) in whole.iter().enumerate() {
                match cut.get(&i) {
                    Some(regions) => out.extend(outside(ring, regions).into_iter().map(|r| (r, *plane))),
                    // No sliver is left beside a sub-division, and so none elsewhere.
                    None if ring.len() >= 3 && geom::area(ring).abs() > 1.0 => out.push((ring.clone(), *plane)),
                    None => {}
                }
            }
            out
        }
    })
}

/// The parts of `whole`'s pieces inside `region`, as [`inside`] gives them, each with its piece's place and plane.
fn under(whole: &Pieces, region: &[P2]) -> Vec<(usize, Vec<P2>, Plane)> {
    let parts: Vec<(pieces::Box2, Vec<P2>)> = walls::convex_pieces(region).into_iter().map(|p| (extent(&p), p)).collect();
    let mut out = Vec::new();
    for (i, (ring, plane)) in whole.near(&extent(region)) {
        let around = extent(ring);
        for (_, part) in parts.iter().filter(|(b, _)| meet(b, &around)) {
            out.extend(walls::split(ring.clone(), part).0.map(|r| (i, r, *plane)));
        }
    }
    out
}

/// The sub-divisions on the toposolid of GUID `host`.
fn divisions_of(m: &Model, host: crate::ids::Guid) -> Vec<&Toposolid> {
    let ids = m.lookup().rare("toposolid").collect::<Vec<_>>();
    ids.into_iter()
        .filter_map(|id| match m.elements.get(id) {
            Some(Element::Toposolid(x)) if x.host == Some(host) => Some(x),
            _ => None,
        })
        .collect()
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
    left(m, sub, inside(ring, &sub.boundary), plane)
}

/// [`left_under`] of every piece of `whole` the sub-divisions `subs` lie over, with that piece's plane: piece by piece, and
/// each piece's sub-division by sub-division.
fn all_left(m: &Model, whole: &Pieces, subs: &[&Toposolid]) -> Vec<(Vec<P2>, Plane, Plane)> {
    let mut found: Vec<(usize, usize, Vec<P2>, Plane)> = subs
        .iter()
        .enumerate()
        .flat_map(|(k, sub)| under(whole, &sub.boundary).into_iter().map(move |(i, ring, plane)| (i, k, ring, plane)))
        .collect();
    found.sort_by_key(|(i, k, ..)| (*i, *k));
    found
        .into_iter()
        .filter_map(|(_, k, ring, plane)| Some((subs.get(k)?, ring, plane)))
        .flat_map(|(sub, ring, plane)| left(m, sub, vec![ring], plane).into_iter().map(move |(r, left)| (r, left, plane)))
        .collect()
}

/// What of `pieces`, the parts of a piece in `plane` inside sub-division `sub`, is left under it, with its top there.
fn left(m: &Model, sub: &Toposolid, pieces: Vec<Vec<P2>>, plane: Plane) -> Vec<(Vec<P2>, Plane)> {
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
    let under_level = m.toposolid_under(t).map(|(plane, _)| plane);
    // A slab from `top` down: `rise` deep, or to the level underside.
    let slab = |ring: Vec<P2>, top: Plane, rise: f64| Slab {
        ring,
        bottom: under_level.unwrap_or(Plane { z: top.z - rise, ..top }),
        top,
        crust: None,
        fill: false,
    };
    match t.host {
        // A path: its top tilted, its bottom the ground's own slope under it, so it lies flush in the ground it cuts.
        Some(_) if t.path.is_some() => {
            let rise = thickness + t.offset.max(0.0);
            let whole = whole_top(m, t);
            t.path.as_ref().map_or_else(Vec::new, |spec| {
                crate::site::path::pieces(t, spec, &whole)
                    .into_iter()
                    .map(|(ring, top, base)| Slab { ring, bottom: Plane { z: base.z - rise, ..base }, top, crust: None, fill: false })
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
            for (_, piece, ground) in under(&whole_top(m, t), &t.boundary) {
                let cut = geom::clip(&piece, |q| ground.at(q) - bottom.at(q));
                if cut.len() >= 3 && geom::area(&cut).abs() > 1e-6 {
                    out.push(Slab { ring: cut, bottom, top, crust: None, fill: false });
                }
                let fill = geom::clip(&piece, |q| bottom.at(q) - ground.at(q));
                if fill.len() >= 3 && geom::area(&fill).abs() > 1e-6 {
                    out.push(Slab { ring: fill, bottom: ground, top, crust: None, fill: false });
                }
            }
            out
        }
        Some(_) => {
            let rise = thickness + t.offset.max(0.0);
            top(m, t).iter().map(|(ring, plane)| slab(ring.clone(), *plane, rise)).collect()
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
                    out.push(Slab { ring: deep, bottom: level, top, crust, fill: false });
                }
                let thin = geom::clip(&ring, |q| -over(q));
                if least > 0.01 && thin.len() >= 3 && geom::area(&thin).abs() > 1e-6 {
                    out.push(Slab { ring: thin, bottom: Plane { z: top.z - least, ..top }, top, crust, fill: false });
                }
            };
            for (ring, plane) in top(m, t).iter() {
                lay(ring.clone(), *plane, thickness, None);
            }
            // Under a sub-division, what is left of the ground below the sub-division's bottom.
            let subs = subdivisions_of(m, t);
            for (piece, left, plane) in all_left(m, &whole_top(m, t), &subs) {
                // As thick as the type under what is left, less what the sub-division took of it.
                let taken = plane.at(geom::centroid(&piece)) - left.at(geom::centroid(&piece));
                lay(piece, left, (thickness - taken).max(0.0), Some(plane));
            }
            out
        }
        None => {
            let mut out: Vec<Slab> = top(m, t).iter().map(|(ring, plane)| slab(ring.clone(), *plane, thickness)).collect();
            let subs = subdivisions_of(m, t);
            if subs.is_empty() {
                return out;
            }
            // What is left of the ground under each sub-division: from its bottom down.
            for (piece, left, plane) in all_left(m, &whole_top(m, t), &subs) {
                match under_level {
                    // Down to the ground's own underside, its type's thickness under its top.
                    None => {
                        let bottom = Plane { z: plane.z - thickness, ..plane };
                        let kept = geom::clip(&piece, |q| left.at(q) - bottom.at(q) - 0.01);
                        if kept.len() >= 3 && geom::area(&kept).abs() > 1e-6 {
                            out.push(Slab { ring: kept, bottom, top: left, crust: Some(plane), fill: false });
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
    for (ring, plane) in whole_top(m, t).iter() {
        for (a, b) in geom::ring_edges(ring) {
            let k = if key(a) <= key(b) { (key(a), key(b)) } else { (key(b), key(a)) };
            edges.entry(k).or_insert_with(|| (a, b, Vec::new())).2.push(*plane);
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

/// [`folds`] as a view draws them: less where something digs the ground open ([`crate::site::excavate::Pits`]).
pub fn folds_shown(m: &Model, t: &Toposolid) -> Vec<[[f64; 3]; 2]> {
    let folds = folds(m, t);
    if folds.is_empty() {
        return folds;
    }
    let pits = crate::site::excavate::Pits::of(m, t);
    let clear = |[a, b]: [[f64; 3]; 2]| {
        let at = move |s: f64| std::array::from_fn(|i| a[i] + (b[i] - a[i]) * s);
        pits.clear(P2(a[0], a[1]), P2(b[0], b[1])).into_iter().map(move |(s, e)| [at(s), at(e)])
    };
    folds.into_iter().flat_map(clear).collect()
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

/// The layers of `layers` a fill is made of: from the first structural one to the last, with whatever lies between them,
/// never the finishes over or under them. Where none is structural, all of them.
pub fn fill_layers(layers: &[crate::model::Layer]) -> std::ops::Range<usize> {
    let structural = |l: &crate::model::Layer| l.function == crate::model::Function::Structure;
    match (layers.iter().position(structural), layers.iter().rposition(structural)) {
        (Some(first), Some(last)) => first..last + 1,
        _ => 0..layers.len(),
    }
}

/// A toposolid's slabs layer by layer, as its type's `layers` lie in the ground: from its top down each as thick as it says,
/// the variable one (if `variable`) taking what is left over the layers under it, which lie level on the bottom; without
/// one, the last runs down to the bottom. Each layer's slabs, in the layers' order; a layer nothing is left of has none.
/// A slab cut from above (its `crust` over its top) has only the layers the cut left. A fill is made of [`fill_layers`]
/// alone, from its own top down, the variable one among them (else the lowest) taking up its height. A slab's ring is taken
/// as convex.
pub fn layer_slabs(slabs: &[Slab], layers: &[crate::model::Layer], variable: Option<crate::model::Variable>) -> Vec<Vec<Slab>> {
    let mut out = vec![Vec::new(); layers.len()];
    let band = fill_layers(layers);
    let filling = layers.get(band.clone()).unwrap_or_default();
    // The variable layer among the fill's, counted from its first.
    let fill_variable = variable.filter(|v| band.contains(&v.index)).and_then(|v| {
        let k = v.index - band.start;
        let sum = |ls: Option<&[crate::model::Layer]>| ls.map_or(0.0, |ls| ls.iter().map(|l| l.thickness).sum::<f64>());
        Some(crate::model::Variable {
            index: k,
            above: sum(filling.get(..k)),
            thickness: filling.get(k)?.thickness,
            below: sum(filling.get(k + 1..)),
        })
    });
    for slab in slabs {
        if slab.fill {
            for (k, piece) in layered(slab, filling, fill_variable) {
                if let Some(into) = out.get_mut(band.start + k) {
                    into.push(piece);
                }
            }
        } else {
            for (k, piece) in layered(slab, layers, variable) {
                if let Some(into) = out.get_mut(k) {
                    into.push(piece);
                }
            }
        }
    }
    out
}

/// [`layer_slabs`] of one slab: each layer's pieces of it, by the layer's place in `layers`.
fn layered(slab: &Slab, layers: &[crate::model::Layer], variable: Option<crate::model::Variable>) -> Vec<(usize, Slab)> {
    let total: f64 = layers.iter().map(|l| l.thickness).sum();
    let mut out = Vec::new();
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
    for k in 0..layers.len() {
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
                    out.push((k, Slab { ring: thick, bottom, top, crust: None, fill: slab.fill }));
                }
            }
        }
    }
    out
}

/// What of `slab`'s side from `a` to `b` (its ring counter-clockwise) no slab of `others` stands against: as triangles, each
/// turned out of the slab. A side another slab stands against, as high as this one, is inside the ground and is not drawn, so
/// no edge shows between two pieces of one top, in the 3D view or behind a section's cut; where the other is lower or
/// higher, or stops part of the way along, what is left over it, under it or past it is drawn, so a pit's sides and a step
/// in the ground are whole however the slabs round them were cut.
fn side(slab: &Slab, a: P2, b: P2, others: &[&Slab]) -> Vec<[[f64; 3]; 3]> {
    let len = a.dist(b);
    if len.is_nan() || len <= 1e-6 {
        return Vec::new();
    }
    let along = (b - a) * (1.0 / len);
    // Just past the side, outside this slab: to the right of the way it runs.
    let out = P2(along.1, -along.0) * 0.02;
    let point = |t: f64| a + (b - a) * t;
    // Each height as it runs along the side, from `a` (0) to `b` (1): planes are flat, so heights run straight.
    let line = |p: &Plane| (p.at(a), p.at(b));
    let z = |f: (f64, f64), t: f64| f.0 + (f.1 - f.0) * t;
    // Where along the side the others' corners lie on it: between two of them, the same slabs stand against it.
    let mut cuts = vec![0.0, 1.0];
    for o in others {
        for q in &o.ring {
            let t = (*q - a).dot(along) / len;
            if t > 1e-9 && t < 1.0 - 1e-9 && (*q - point(t)).length() <= 0.05 {
                cuts.push(t);
            }
        }
    }
    cuts.sort_by(f64::total_cmp);
    cuts.dedup_by(|x, y| (*x - *y) * len < 1e-6);
    let own = [line(&slab.bottom), line(&slab.top)];
    let mut tris = Vec::new();
    for w in cuts.windows(2) {
        let (t0, t1) = (w[0], w[1]);
        let mid = point((t0 + t1) / 2.0) + out;
        // The heights that bound what shows here: its own bottom and top, and each other's that stands against it.
        let mut heights: Vec<(f64, f64)> = own.to_vec();
        for o in others.iter().filter(|o| geom::contains(&o.ring, mid)) {
            heights.push(line(&o.bottom));
            heights.push(line(&o.top));
        }
        // Where two of the heights cross, the order of them changes: each part between crossings is worked out once.
        let mut parts = vec![t0, t1];
        for (i, f) in heights.iter().enumerate() {
            for g in heights.iter().skip(i + 1) {
                let (d0, d1) = (z(*f, t0) - z(*g, t0), z(*f, t1) - z(*g, t1));
                if d0 * d1 < 0.0 {
                    parts.push(t0 + (t1 - t0) * d0 / (d0 - d1));
                }
            }
        }
        parts.sort_by(f64::total_cmp);
        for p in parts.windows(2) {
            let (u0, u1) = (p[0], p[1]);
            if (u1 - u0) * len < 1e-6 {
                continue;
            }
            let um = (u0 + u1) / 2.0;
            // What of its own height shows at the middle, as the pairs of heights bounding each stretch of it: the others'
            // reach a hundredth of a mm further, so two flush faces hide each other.
            let mut open: Vec<(usize, usize)> = vec![(0, 1)];
            for k in (2..heights.len()).step_by(2) {
                let (lo, hi) = (z(heights[k], um) - 0.01, z(heights[k + 1], um) + 0.01);
                open = open
                    .into_iter()
                    .flat_map(|(l, h)| {
                        let (zl, zh) = (z(heights[l], um), z(heights[h], um));
                        if hi <= zl || lo >= zh {
                            return vec![(l, h)];
                        }
                        let mut keep = Vec::new();
                        if lo > zl {
                            keep.push((l, k));
                        }
                        if hi < zh {
                            keep.push((k + 1, h));
                        }
                        keep
                    })
                    .collect();
            }
            let (pa, pb) = (point(u0), point(u1));
            for (l, h) in open {
                let (low, high) = (heights[l], heights[h]);
                if z(high, um) - z(low, um) <= 1e-9 {
                    continue;
                }
                let at = |q: P2, f: (f64, f64), u: f64| [q.0, q.1, z(f, u)];
                // In two triangles; none of one where the top comes down to the bottom at an end.
                if z(high, u1) - z(low, u1) > 1e-9 {
                    tris.push([at(pa, low, u0), at(pb, low, u1), at(pb, high, u1)]);
                }
                if z(high, u0) - z(low, u0) > 1e-9 {
                    tris.push([at(pa, low, u0), at(pb, high, u1), at(pa, high, u0)]);
                }
            }
        }
    }
    tris
}

/// Triangles of a mesh, each by its corners.
type Faces = Vec<[[f64; 3]; 3]>;

/// A toposolid's slabs as one mesh: their bottoms and sides first, then their tops, which the 3D view shades as one smooth
/// surface (Smooth Shading) or as one face of flat facets, so no edge runs between them either way. Each slab is a ring in
/// plan, of any shape (a piece round a shaft is not convex), between its two planes. The triangles, each
/// counter-clockwise seen from outside, and how many come before the tops.
pub fn ground_mesh(slabs: &[Slab]) -> (Vec<[[f64; 3]; 3]>, usize) {
    // Every ring counter-clockwise, so two side by side run along the side between them opposite ways.
    let rings: Vec<std::borrow::Cow<'_, [P2]>> = slabs
        .iter()
        .map(|slab| {
            if geom::area(&slab.ring) < 0.0 {
                std::borrow::Cow::Owned(slab.ring.iter().rev().copied().collect())
            } else {
                std::borrow::Cow::Borrowed(slab.ring.as_slice())
            }
        })
        .collect();
    let bits = |q: P2| ((q.0 + 0.0).to_bits() as usize, (q.1 + 0.0).to_bits() as usize);
    // Which slab runs along each side: nearly every side of a ground's slabs is one other's too, corner to corner.
    let mut along = std::collections::HashMap::with_capacity_and_hasher(slabs.len() * 3, crate::triangulation::ByEdge::default());
    for (n, ring) in rings.iter().enumerate() {
        for (a, b) in geom::ring_edges(ring) {
            along.insert((bits(a), bits(b)), n);
        }
    }
    // Whether the slab over the way stands against all of the side from `a` to `b`: as low and as high at both its ends, to
    // the hundredth of a millimetre [`side`] allows, and so between them.
    let shut = |slab: &Slab, a: P2, b: P2| {
        along
            .get(&(bits(b), bits(a)))
            .and_then(|n| slabs.get(*n))
            .is_some_and(|o| [a, b].into_iter().all(|q| o.bottom.at(q) - 0.01 <= slab.bottom.at(q) && o.top.at(q) + 0.01 >= slab.top.at(q)))
    };
    // What of any other side shows is found among the slabs near it.
    let boxes: std::sync::OnceLock<super::pieces::BoxTree> = std::sync::OnceLock::new();
    let near = |a: P2, b: P2| {
        let tree = boxes.get_or_init(|| super::pieces::BoxTree::over(&rings.iter().map(|r| extent(r)).collect::<Vec<_>>()));
        let [x0, y0, x1, y1] = extent(&[a, b]);
        tree.near(&[x0 - 0.05, y0 - 0.05, x1 + 0.05, y1 + 0.05])
    };
    let one = |own: usize| -> (Faces, Faces) {
        let (mut flat, mut tops) = (Vec::new(), Vec::new());
        let (Some(slab), Some(ring)) = (slabs.get(own), rings.get(own).filter(|r| r.len() >= 3)) else { return (flat, tops) };
        let low = |q: P2| [q.0, q.1, slab.bottom.at(q)];
        let high = |q: P2| [q.0, q.1, slab.top.at(q)];
        let at = |i: usize| ring.get(i).copied().unwrap_or_default();
        // A triangle is one already, given as [`geom::triangulate`] gives it.
        let whole = ring.len() == 3 && (at(1) - at(0)).cross(at(2) - at(1)) > 1e-3;
        for [i, j, k] in if whole { vec![[2, 0, 1]] } else { geom::triangulate(ring) } {
            // The bottom faces down: each triangle turned the other way.
            flat.push([low(at(i)), low(at(k)), low(at(j))]);
            tops.push([high(at(i)), high(at(j)), high(at(k))]);
        }
        for (a, b) in geom::ring_edges(ring) {
            if !shut(slab, a, b) {
                let others: Vec<&Slab> = near(a, b).into_iter().filter(|j| *j != own).filter_map(|j| slabs.get(j)).collect();
                flat.extend(side(slab, a, b, &others));
            }
        }
        (flat, tops)
    };
    // A big ground's on every core, a run of slabs at a time, put together in their order.
    const RUN: usize = 2048;
    let run = |k: usize| -> (Faces, Faces) {
        let (mut flat, mut tops) = (Vec::new(), Vec::new());
        for own in k * RUN..((k + 1) * RUN).min(slabs.len()) {
            let (f, t) = one(own);
            flat.extend(f);
            tops.extend(t);
        }
        (flat, tops)
    };
    let runs = slabs.len().div_ceil(RUN);
    let parts: Vec<_> = match crate::view3d::render_pool().filter(|_| runs > 1) {
        Some(pool) => {
            use rayon::prelude::*;
            pool.install(|| (0..runs).into_par_iter().map(run).collect())
        }
        None => (0..runs).map(run).collect(),
    };
    let caps = parts.iter().map(|(flat, _)| flat.len()).sum();
    let mut all = Vec::with_capacity(parts.iter().map(|(flat, tops)| flat.len() + tops.len()).sum());
    let mut top = Vec::new();
    for (flat, tops) in parts {
        all.extend(flat);
        top.push(tops);
    }
    all.extend(top.into_iter().flatten());
    (all, caps)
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

    /// The area of the mesh's upright faces in the plane x = `at` that face +x.
    fn east_faces(tris: &[[[f64; 3]; 3]], at: f64) -> f64 {
        tris.iter()
            .filter(|t| t.iter().all(|p| (p[0] - at).abs() < 1e-9))
            .map(|[a, b, c]| ((b[1] - a[1]) * (c[2] - a[2]) - (b[2] - a[2]) * (c[1] - a[1])) / 2.0)
            .filter(|nx| *nx > 0.0)
            .sum()
    }

    #[test]
    fn a_ground_mesh_draws_every_part_of_a_side_no_slab_stands_against() {
        let slab = |x0: f64, y0: f64, x1: f64, y1: f64, bottom: f64, top: f64| Slab {
            ring: vec![P2(x0, y0), P2(x1, y0), P2(x1, y1), P2(x0, y1)],
            bottom: Plane::flat(bottom),
            top: Plane::flat(top),
            crust: None,
            fill: false,
        };
        // A slab 30 long whose east side two others stand against, with a gap of 2 between them where a pit was cut: the
        // side shows in the gap, 2 by 5, though either side of it is hidden.
        let tris = ground_mesh(&[
            slab(0.0, 0.0, 10.0, 30.0, 0.0, 5.0),
            slab(10.0, 0.0, 20.0, 12.0, 0.0, 5.0),
            slab(10.0, 14.0, 20.0, 30.0, 0.0, 5.0),
        ])
        .0;
        assert!((east_faces(&tris, 10.0) - 10.0).abs() < 1e-9, "{}", east_faces(&tris, 10.0));
        // One lower and one with a gap under it (a buried cut): what shows over the lower and between the two.
        let tris = ground_mesh(&[
            slab(0.0, 0.0, 10.0, 30.0, 0.0, 5.0),
            slab(10.0, 0.0, 20.0, 30.0, 0.0, 2.0),
            slab(10.0, 0.0, 20.0, 30.0, 3.0, 5.0),
        ])
        .0;
        assert!((east_faces(&tris, 10.0) - 30.0).abs() < 1e-9, "{}", east_faces(&tris, 10.0));
        // A sloped neighbour crossing the side's top: what of it lies over the neighbour, a triangle 15 along and 5 up.
        let sloped = Slab { top: Plane { z: 0.0, g: P2(0.0, 1.0 / 3.0) }, ..slab(10.0, 0.0, 20.0, 30.0, 0.0, 0.0) };
        let tris = ground_mesh(&[slab(0.0, 0.0, 10.0, 30.0, 0.0, 5.0), sloped]).0;
        assert!((east_faces(&tris, 10.0) - 37.5).abs() < 1e-9, "{}", east_faces(&tris, 10.0));
    }

    #[test]
    fn a_ground_mesh_puts_its_tops_last_and_cuts_a_ring_that_is_not_convex() {
        let slab = |ring: Vec<P2>, rise: f64| Slab { ring, bottom: Plane::flat(0.0), top: Plane::flat(rise), crust: None, fill: false };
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

    /// A rolling survey over a square 40 m wide, `n` by `n` points, with raised, sunk and level-topped sub-divisions, one of
    /// them not convex and one along the ground's edge.
    fn divided(n: usize) -> (crate::engine::Session, Id) {
        let mut s = crate::engine::Session::new();
        let mut rng = crate::site::scatter::Rng::new(5);
        let step = 40_000.0 / n as f64;
        let mut points = Vec::new();
        for i in 0..n {
            for j in 0..n {
                let (x, y) = ((i as f64 + 0.2 + 0.6 * rng.unit()) * step, (j as f64 + 0.2 + 0.6 * rng.unit()) * step);
                points.push(serde_json::json!([x.round(), y.round(), (900.0 * (x / 7000.0).sin() + 300.0 * rng.unit()).round()]));
            }
        }
        let square = serde_json::json!([[0, 0], [40000, 0], [40000, 40000], [0, 40000]]);
        let made = s.execute("toposolid", &serde_json::json!({"boundary": square, "points": points, "interval": 250})).unwrap();
        let id = made["id"].as_u64().unwrap();
        for p in [
            serde_json::json!({"boundary": [[3000, 3000], [9000, 3500], [8000, 9000]], "offset": 150}),
            serde_json::json!({"boundary": [[15000, 4000], [26000, 4000], [26000, 8000], [19000, 8000], [19000, 15000], [15000, 15000]], "offset": -400}),
            serde_json::json!({"boundary": [[30000, 30000], [40000, 30000], [40000, 36000], [30000, 36000]]}),
            serde_json::json!({"boundary": [[5000, 25000], [12000, 25000], [12000, 31000], [5000, 31000]], "flat_top": 500}),
        ] {
            let mut p = p;
            p["id"] = serde_json::json!(id);
            s.execute("subdivide", &p).unwrap();
        }
        (s, id)
    }

    #[test]
    fn a_top_cut_only_where_its_sub_divisions_lie_is_the_one_every_piece_cut_gives() {
        for n in [6, 24] {
            let (s, id) = divided(n);
            let m = &s.model;
            let Some(Element::Toposolid(host)) = m.elements.get(id) else { panic!("no ground") };
            let whole = whole_top(m, host);
            let subs = subdivisions_of(m, host);
            assert_eq!(subs.len(), 4);
            // Every piece against every sub-division.
            let regions: Vec<&[P2]> = subs.iter().map(|x| x.boundary.as_slice()).collect();
            let every: Vec<Piece> =
                whole.iter().flat_map(|(ring, plane)| outside(ring, &regions).into_iter().map(move |r| (r, *plane))).collect();
            assert_eq!(top(m, host).to_vec(), every);
            for sub in &subs {
                let place = |plane: &Plane| match sub.flat_top {
                    Some(z) => Plane::flat(z),
                    None => Plane { z: plane.z + sub.offset, ..*plane },
                };
                let every: Vec<Piece> = whole
                    .iter()
                    .flat_map(|(ring, plane)| inside(ring, &sub.boundary).into_iter().map(move |r| (r, place(plane))))
                    .collect();
                assert!(!every.is_empty());
                assert_eq!(top(m, sub).to_vec(), every);
            }
            let mut every = Vec::new();
            for (ring, plane) in whole.iter() {
                for sub in &subs {
                    every.extend(left_under(m, sub, ring, *plane).into_iter().map(|(r, left)| (r, left, *plane)));
                }
            }
            assert_eq!(all_left(m, &whole, &subs), every);
            // The ground and what divides it fill its square between them, no spot twice.
            let area = |top: &Top| top.iter().map(|(r, _)| geom::area(r).abs()).sum::<f64>();
            let all = area(&top(m, host)) + subs.iter().map(|x| area(&top(m, x))).sum::<f64>();
            assert!((all - 40_000.0 * 40_000.0).abs() < 100.0, "{all}");
        }
    }

    #[test]
    fn a_big_ground_cuts_only_the_pieces_its_sub_divisions_lie_over() {
        let (s, id) = divided(60);
        let m = &s.model;
        let Some(Element::Toposolid(host)) = m.elements.get(id) else { panic!("no ground") };
        m.derived.forget_tops();
        walls::SPLITS.with(|n| n.set(0));
        let cut = top(m, host);
        let splits = walls::SPLITS.with(std::cell::Cell::get);
        assert!(cut.len() > 6_000 && splits < cut.len() / 2, "{splits} cuts for {} pieces", cut.len());
        // Asked again, nothing is cut.
        assert!(std::sync::Arc::ptr_eq(&cut, &top(m, host)));
        assert_eq!(walls::SPLITS.with(std::cell::Cell::get), splits);
    }

    /// [`ground_mesh`] with every side's neighbours looked for on a grid, as it was first written: it is held to this.
    fn mesh_by_grid(slabs: &[Slab]) -> (Vec<[[f64; 3]; 3]>, usize) {
        let low = |slab: &Slab, q: P2| [q.0, q.1, slab.bottom.at(q)];
        let high = |slab: &Slab, q: P2| [q.0, q.1, slab.top.at(q)];
        // Each side is drawn where no other slab stands against it ([`side`]): the slabs near it are found on a grid.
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
        let step = (((all[2] - all[0]) * (all[3] - all[1])).max(1.0) / slabs.len().max(1) as f64).sqrt().max(1.0) * 2.0;
        let cell = |x: f64, y: f64| (((x - all[0]) / step).floor() as i64, ((y - all[1]) / step).floor() as i64);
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
        // The slabs whose boxes reach near the side from `a` to `b`.
        let near = |a: P2, b: P2| {
            let pad = 0.05;
            let ((x0, y0), (x1, y1)) = (cell(a.0.min(b.0) - pad, a.1.min(b.1) - pad), cell(a.0.max(b.0) + pad, a.1.max(b.1) + pad));
            let mut out: Vec<usize> = Vec::new();
            // A long side over a fine grid: every slab, once, rather than every cell.
            if x1.saturating_sub(x0).saturating_add(1).saturating_mul(y1.saturating_sub(y0).saturating_add(1)) > slabs.len() as i64 {
                out.extend(0..slabs.len());
            } else {
                for x in x0..=x1 {
                    for y in y0..=y1 {
                        out.extend(grid.get(&(x, y)).into_iter().flatten().copied());
                    }
                }
                out.sort_unstable();
                out.dedup();
            }
            out.retain(|&j| {
                boxes.get(j).is_some_and(|q| {
                    q[0] <= a.0.max(b.0) + pad && q[2] >= a.0.min(b.0) - pad && q[1] <= a.1.max(b.1) + pad && q[3] >= a.1.min(b.1) - pad
                })
            });
            out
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
                let others: Vec<&Slab> = near(a, b).into_iter().filter(|j| *j != own).filter_map(|j| slabs.get(j)).collect();
                flat.extend(side(slab, a, b, &others));
            }
        }
        let caps = flat.len();
        flat.extend(tops);
        (flat, caps)
    }

    #[test]
    fn a_ground_mesh_by_its_sides_is_the_one_every_side_looked_round_gives() {
        for n in [8, 40] {
            let (mut s, id) = divided(n);
            s.execute("subdivide", &serde_json::json!({"id": id, "boundary": [[20000, 20000], [24000, 20000], [24000, 24000], [20000, 24000]], "offset": -900})).unwrap();
            let Some(Element::Toposolid(host)) = s.model.elements.get(id) else { panic!("no ground") };
            let slabs = slabs(&s.model, host);
            let ((tris, caps), (every, tops)) = (ground_mesh(&slabs), mesh_by_grid(&slabs));
            assert_eq!(caps, tops);
            assert!(tris == every, "{} triangles, {} the long way", tris.len(), every.len());
            // The sides of the sunk part show, and its edge.
            assert!(caps > slabs.len() + 100);
        }
    }
}
