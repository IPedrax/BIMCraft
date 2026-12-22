//! A stair's nosing and cove as mouldings: a section, a profile family's or the one its type's sizes give, carried along the
//! edge of a tread or a landing with its corners mitred, and returned on itself at an open end. Each is a solid of its own, so
//! each can have its own material.
//!
//! A section is drawn from the face of the riser: across is out from it, up is up. A nosing's origin is at the tread's top, a
//! cove's at the tread's underside.

use std::collections::BTreeMap;

use super::treads::{cove_steps, profile_steps};
use super::{Layout, Run, Shape};
use crate::family::Val;
use crate::geom::{self, P2};
use crate::model::{Model, RailProfile, StairType};
use crate::view3d::P3;
use crate::walls::Plane;

/// The parameter of a nosing's profile family that is set to the tread's thickness, where it has one.
pub const THICKNESS: &str = "Thickness";

/// One closed outline of a section, counter-clockwise, and the triangles its cut end is.
#[derive(Clone, Debug)]
struct Outline {
    ring: Vec<(f64, f64)>,
    ears: Vec<[usize; 3]>,
}

/// A moulding's section.
#[derive(Clone, Debug, Default)]
pub struct Section {
    outlines: Vec<Outline>,
}

impl Section {
    fn new(rings: impl IntoIterator<Item = Vec<(f64, f64)>>) -> Section {
        let outline = |ring: Vec<(f64, f64)>| {
            let flat: Vec<P2> = ring.iter().map(|&(x, y)| P2(x, y)).collect();
            let ears = geom::triangulate(&flat);
            (ring.len() >= 3 && ears.len() + 2 == ring.len()).then_some(Outline { ring, ears })
        };
        Section { outlines: rings.into_iter().filter_map(outline).collect() }
    }

    fn points(&self) -> impl Iterator<Item = (f64, f64)> + '_ {
        self.outlines.iter().flat_map(|o| o.ring.iter().copied())
    }

    pub fn is_empty(&self) -> bool {
        self.outlines.is_empty()
    }

    /// How far out from the riser's face it reaches.
    pub fn reach(&self) -> f64 {
        self.points().map(|p| p.0).fold(0.0, f64::max)
    }
}

/// How thick the piece is that the nosing is the edge of: the tread's cover, or the tread with none.
pub fn thickness(t: &StairType) -> f64 {
    if t.tread_cover > 0.0 { t.tread_cover } else { t.tread() }
}

/// The section profile family type `p` gives a nosing (`thick` the tread's thickness) or a cove, or why it gives none.
fn drawn(m: &Model, p: &RailProfile, thick: Option<f64>) -> Result<Section, String> {
    let seeds: BTreeMap<String, Val> = thick.map(|v| (THICKNESS.to_string(), Val::Number(v))).into_iter().collect();
    let s = crate::railings::profile_section_seeded(m, p, &seeds)?;
    let up = s.top - s.depth / 2.0;
    let made = Section::new(s.rings.into_iter().map(|r| r.into_iter().map(|(x, y)| (x + s.across, y + up)).collect()));
    if made.is_empty() {
        return Err(format!("profile `{}` type `{}` has an outline that crosses itself", p.family, p.type_name));
    }
    if made.reach() < 0.5 {
        return Err(format!(
            "profile `{}` type `{}` doesn't stand out from its origin, which is at the riser's face; draw it to the right of the origin",
            p.family, p.type_name
        ));
    }
    Ok(made)
}

/// Whether the nosing of type `t` is a piece of its own, apart from its tread: one with a profile or a material of its own.
pub fn apart(t: &StairType) -> bool {
    !t.monolithic() && (t.nosing_profile.is_some() || !t.nosing_material.is_empty())
}

/// The section of type `t`'s nosing past the face of its riser: its profile's, or its `finish_profile` at its thickness. Empty
/// where nothing stands out.
pub fn nosing(m: &Model, t: &StairType) -> Section {
    if let Some(p) = &t.nosing_profile {
        return drawn(m, p, Some(thickness(t))).unwrap_or_default();
    }
    let out = if t.tread_cover > 0.0 { t.cover_nosing } else { t.nosing };
    let thick = thickness(t);
    if out <= 1e-6 || thick <= 1e-6 {
        return Section::default();
    }
    let most = if t.nosing_return > 0.0 { out.min(t.nosing_return) } else { out };
    let mut ring = vec![(0.0, -thick)];
    ring.extend(profile_steps(t.finish_profile, -thick, thick, most).into_iter().map(|(z, d)| (out - d, z)));
    ring.push((0.0, 0.0));
    Section::new([ring])
}

/// The section of type `t`'s cove, under the tread: its profile's, or a hollow `nosing_cove` high and wide. Empty for none.
pub fn cove(m: &Model, t: &StairType) -> Section {
    if let Some(p) = &t.cove_profile {
        return drawn(m, p, None).unwrap_or_default();
    }
    if t.nosing_cove <= 1e-6 {
        return Section::default();
    }
    let mut ring = vec![(0.0, -t.nosing_cove)];
    ring.extend(cove_steps(t.nosing_cove, 0.0).into_iter().map(|(z, d)| (t.nosing_cove - d, z)));
    ring.push((0.0, 0.0));
    Section::new([ring])
}

/// Why type `t` can't have the nosing or the cove its profiles draw, if it can't.
pub fn check(m: &Model, t: &StairType) -> Result<(), String> {
    for (what, p, thick) in [("nosing_profile", &t.nosing_profile, Some(thickness(t))), ("cove_profile", &t.cove_profile, None)] {
        let Some(p) = p else { continue };
        if t.monolithic() {
            return Err(format!("`{what}` is of a stair with treads; a monolithic stair has none"));
        }
        drawn(m, p, thick).map_err(|e| format!("`{what}`: {e}"))?;
    }
    if t.cove_profile.is_some() && t.riser_thickness <= 0.0 {
        return Err("a `cove_profile` stands under the nosing, against the riser; give it a `riser_thickness`".into());
    }
    Ok(())
}

/// Sets type `t`'s sizes to what its profiles draw: how far its nosing and its cove stand out, which its rules, its plans and
/// its railings measure by. Whether any was otherwise.
pub fn sized(m: &Model, t: &mut StairType) -> bool {
    let was = (t.nosing, t.cover_nosing, t.nosing_return, t.nosing_cove);
    if let Some(s) = t.nosing_profile.as_ref().and_then(|p| drawn(m, p, Some(thickness(t))).ok()) {
        let out = s.reach();
        *(if t.tread_cover > 0.0 { &mut t.cover_nosing } else { &mut t.nosing }) = out;
        if t.nosing_return > 0.0 {
            t.nosing_return = out;
        }
    }
    if let Some(s) = t.cove_profile.as_ref().and_then(|p| drawn(m, p, None).ok()) {
        t.nosing_cove = s.reach();
    }
    was != (t.nosing, t.cover_nosing, t.nosing_return, t.nosing_cove)
}

/// The line in plan a moulding goes along, its outside to the left; at each end, whether it is returned on itself there, else
/// cut square; and whether it goes all the way round.
#[derive(Clone, Debug, Default)]
pub struct Path {
    pub points: Vec<P2>,
    pub returned: [bool; 2],
    pub closed: bool,
}

impl Path {
    fn way(&self, i: usize) -> Option<P2> {
        let n = self.points.len();
        let (a, b) = (self.points.get(i % n.max(1))?, self.points.get((i + 1) % n.max(1))?);
        (a.dist(*b) > 1e-6).then(|| (*b - *a).unit())
    }

    /// Where what is `s` out from the line is at each of its corners, mitred, and beyond an end returned on itself.
    fn at(&self, s: f64) -> Option<Vec<P2>> {
        let n = self.points.len();
        if n < 2 || (self.closed && n < 3) {
            return None;
        }
        let mitre = |p: P2, u: P2, v: P2| {
            let c = 1.0 + u.dot(v);
            (c > 0.05).then(|| p + (u.perp() + v.perp()) * (s / c))
        };
        let mut out = Vec::with_capacity(n + 2);
        for (i, &p) in self.points.iter().enumerate() {
            let before = if i > 0 {
                Some(self.way(i - 1)?)
            } else if self.closed {
                Some(self.way(n - 1)?)
            } else {
                None
            };
            let after = if i + 1 < n || self.closed { Some(self.way(i)?) } else { None };
            match (before, after) {
                (Some(u), Some(v)) => out.push(mitre(p, u, v)?),
                (None, Some(v)) if self.returned[0] => {
                    let corner = p + (v.perp() - v) * s;
                    out.extend([if s > 0.0 { p - v * s } else { corner }, corner]);
                }
                (Some(u), None) if self.returned[1] => {
                    let corner = p + (u.perp() + u) * s;
                    out.extend([corner, if s > 0.0 { p + u * s } else { corner }]);
                }
                (Some(u), None) | (None, Some(u)) => out.push(p + u.perp() * s),
                (None, None) => return None,
            }
        }
        if self.closed {
            out.extend(out.first().copied());
        }
        // Each stretch still goes the way its line does, or a corner is folded over the next.
        let skip = usize::from(self.returned[0] && !self.closed);
        let stretches = if self.closed { n } else { n - 1 };
        let kept = (0..stretches).all(|i| match (self.way(i), out.get(i + skip), out.get(i + skip + 1)) {
            (Some(u), Some(a), Some(b)) => (*b - *a).dot(u) > 1e-6,
            _ => false,
        });
        kept.then_some(out)
    }
}

/// `section` carried along `path`, its origin at height `z`: a closed mesh for each of its outlines. Where a corner can't be
/// mitred (a stretch shorter than the moulding is deep), each stretch is cut square.
pub fn along(path: &Path, section: &Section, z: f64) -> Vec<Shape> {
    if section.is_empty() {
        return Vec::new();
    }
    if let Some(shapes) = section.outlines.iter().map(|o| one(path, o, z)).collect::<Option<Vec<_>>>() {
        return shapes;
    }
    let n = path.points.len();
    if n < 3 {
        return Vec::new();
    }
    let last = if path.closed { n } else { n - 1 };
    (0..last)
        .filter_map(|i| {
            let points = vec![*path.points.get(i)?, *path.points.get((i + 1) % n)?];
            let returned = [i == 0 && path.returned[0], i + 1 == last && path.returned[1]];
            Some(Path { points, returned, closed: false })
        })
        .flat_map(|p| section.outlines.iter().filter_map(move |o| one(&p, o, z)).collect::<Vec<_>>())
        .collect()
}

fn one(path: &Path, o: &Outline, z: f64) -> Option<Shape> {
    // Each point of the outline along the whole path.
    let lines = o.ring.iter().map(|&(s, _)| path.at(s)).collect::<Option<Vec<_>>>()?;
    let n = o.ring.len();
    let places = lines.first()?.len();
    let at = |i: usize, k: usize| -> P3 {
        let p = lines.get(k % n).and_then(|l| l.get(i)).copied().unwrap_or_default();
        [p.0, p.1, z + o.ring.get(k % n).map_or(0.0, |q| q.1)]
    };
    let mut tris: Vec<[P3; 3]> = Vec::with_capacity(2 * n * places);
    if !path.closed {
        tris.extend(o.ears.iter().map(|&[a, b, c]| [at(0, a), at(0, c), at(0, b)]));
        tris.extend(o.ears.iter().map(|&[a, b, c]| [at(places - 1, a), at(places - 1, b), at(places - 1, c)]));
    }
    for i in 0..places - 1 {
        for k in 0..n {
            tris.push([at(i, k), at(i, k + 1), at(i + 1, k)]);
            tris.push([at(i, k + 1), at(i + 1, k + 1), at(i + 1, k)]);
        }
    }
    tris.retain(|[a, b, c]| a != b && b != c && c != a);
    // The plain solid it stands in: as wide as it is, along the path.
    let bound = |f: fn(f64, f64) -> f64, of: fn(&(f64, f64)) -> f64, from: f64| o.ring.iter().map(of).fold(from, f);
    let (inner, outer) = (bound(f64::min, |p| p.0, f64::MAX), bound(f64::max, |p| p.0, f64::MIN));
    let (low, high) = (bound(f64::min, |p| p.1, f64::MAX), bound(f64::max, |p| p.1, f64::MIN));
    let mut ring = path.at(outer)?;
    if !path.closed {
        ring.extend(path.at(inner)?.into_iter().rev());
    }
    ring.dedup_by(|a, b| a.dist(*b) < 1e-6);
    Some(Shape::Mesh { tris, plain: (super::ccw(ring), Plane::flat(z + low), Plane::flat(z + high)) })
}

/// The stretches of the edge round the landing at height `z` that nothing stands against: no flight, no tread and no other
/// landing level with it. Each counter-clockwise round the landing, so its outside is to the right.
fn edges_round(l: &Layout, z: f64) -> Vec<(P2, P2)> {
    let level = |q: f64| (q - z).abs() < 1.0;
    let near = l.runs.iter().map(|r| (r.z.1 - r.z.0) / f64::from(r.risers.max(1))).fold(200.0, f64::max) * 1.5;
    let landings: Vec<Vec<P2>> = l.pads.iter().filter(|p| !p.tread && level(p.z)).map(|p| super::ccw(p.ring.clone())).collect();
    let mut against: Vec<Vec<P2>> = l.runs.iter().filter(|r| level(r.z.0) || level(r.z.1)).map(foot).collect();
    against.extend(l.pads.iter().filter(|p| p.tread && (p.z - z).abs() < near).map(|p| p.ring.clone()));
    let mut out = Vec::new();
    for (i, ring) in landings.iter().enumerate() {
        let others = || landings.iter().enumerate().filter(|(j, _)| *j != i).map(|(_, r)| r).chain(&against);
        for (a, b) in geom::ring_edges(ring) {
            let len = a.dist(b);
            if len < 1.0 {
                continue;
            }
            let u = (b - a) * (1.0 / len);
            let side = super::facing(a, b) * 0.5;
            // Cut where what stands against it begins and ends.
            let mut cuts: Vec<f64> = others()
                .flatten()
                .filter(|q| (**q - a).cross(u).abs() < 1.0)
                .map(|q| (*q - a).dot(u))
                .filter(|s| *s > 1.0 && *s < len - 1.0)
                .chain([0.0, len])
                .collect();
            cuts.sort_by(f64::total_cmp);
            for w in cuts.windows(2) {
                let (Some(&from), Some(&to)) = (w.first(), w.get(1)) else { continue };
                let mid = a + u * ((from + to) / 2.0) + side;
                if to - from >= 1.0 && !others().any(|r| geom::contains(r, mid)) {
                    out.push((a + u * from, a + u * to));
                }
            }
        }
    }
    out
}

/// The ground a run stands over.
fn foot(r: &Run) -> Vec<P2> {
    let n = r.u.perp() * (r.width / 2.0);
    vec![r.start - n, r.end() - n, r.end() + n, r.start + n]
}

/// The lines the nosing goes along where run `run` climbs onto a landing or a floor: across the front, `face` out from its
/// last riser, between how far its treads go to its left and right (`to`), and on round the landing from each side that is
/// `open`, as far as the next flight there. The first is the one along the front.
pub fn fronts(l: &Layout, run: &Run, to: [f64; 2], open: [bool; 2], face: f64) -> Vec<Path> {
    let (u, n, end) = (run.u, run.u.perp(), run.end());
    let (left, right) = (end + n * to[0], end - n * to[1]);
    let out = u * -face;
    let square = |points: Vec<P2>| Path { points, ..Path::default() };
    if left.dist(right) < 1.0 {
        return Vec::new();
    }
    let free = if open.contains(&true) { edges_round(l, run.z.1) } else { Vec::new() };
    // Round from `from`, clockwise (the outside to the left) or the other way.
    let chain = |from: P2, clockwise: bool| -> Vec<P2> {
        let mut line = vec![from];
        let mut rest = free.clone();
        while let Some(&p) = line.last() {
            let ahead = |(a, b): &(P2, P2)| if clockwise { (*b, *a) } else { (*a, *b) };
            let Some(i) = rest.iter().position(|e| ahead(e).0.dist(p) < 1.0) else { break };
            let next = ahead(&rest.swap_remove(i)).1;
            // Straight on: one stretch.
            if let [.., a, b] = line[..]
                && (b - a).unit().cross((next - b).unit()).abs() < 1e-6
                && (b - a).dot(next - b) > 0.0
            {
                line.pop();
            }
            line.push(next);
        }
        line
    };
    // All the way round to the other side of the same flight: no other goes on from there.
    let mut left_line = if open[0] { chain(left, true) } else { vec![left] };
    let round = left_line.len() > 1 && left_line.last().is_some_and(|q| q.dist(right) < 1.0);
    if round && open[1] {
        left_line.pop();
        let points = [right + out, left + out].into_iter().chain(left_line.into_iter().skip(1)).collect();
        return vec![Path { points, returned: [false; 2], closed: true }];
    }
    let mut right_line = if open[1] { chain(right, false) } else { vec![right] };
    // The edges that go on the way the flight does, and not round the back, where the side across from it isn't open.
    let ahead_only = |line: &mut Vec<P2>| {
        let keep = line.windows(2).take_while(|w| matches!(w, [a, b] if (*b - *a).unit().dot(u) > 0.7)).count();
        line.truncate(keep + 1);
    };
    if round {
        ahead_only(&mut left_line);
    }
    if right_line.len() > 1 && right_line.last().is_some_and(|q| q.dist(left) < 1.0) {
        ahead_only(&mut right_line);
    }
    // Where a line ends at the side of a flight that goes on the same way, it is returned past that one's riser.
    let returned = |line: &[P2]| match line {
        [.., a, b] => {
            let way = (*b - *a).unit();
            l.runs.iter().any(|r| {
                let n = r.u.perp() * (r.width / 2.0);
                (r.z.0 - run.z.1).abs() < 1.0 && way.dot(r.u) > 0.7 && [r.start - n, r.start + n].iter().any(|q| q.dist(*b) < 1.0)
            })
        }
        _ => false,
    };
    let joins = |line: &[P2]| match line {
        [a, b, ..] => face <= 1e-6 || (*b - *a).unit().dot(u) > 0.7,
        _ => false,
    };
    let mut front = Path { points: vec![right + out, left + out], ..Path::default() };
    let mut apart = Vec::new();
    if joins(&left_line) {
        front.returned[1] = returned(&left_line);
        // Straight on along the front, it is one stretch with it.
        if let [a, b, ..] = left_line[..]
            && (b - a).unit().dot(n) > 1.0 - 1e-9
        {
            front.points.pop();
        }
        front.points.extend(left_line.into_iter().skip(1));
    } else if left_line.len() > 1 {
        let end = returned(&left_line);
        apart.push(Path { returned: [false, end], ..square(left_line) });
    }
    if joins(&right_line) {
        front.returned[0] = returned(&right_line);
        if let [a, b, ..] = right_line[..]
            && (b - a).unit().dot(n) < -1.0 + 1e-9
        {
            front.points.remove(0);
        }
        let mut points: Vec<P2> = right_line.into_iter().skip(1).rev().collect();
        points.append(&mut front.points);
        front.points = points;
    } else if right_line.len() > 1 {
        let end = returned(&right_line);
        apart.push(Path { returned: [end, false], ..square(right_line.into_iter().rev().collect()) });
    }
    let mut out = vec![front];
    out.append(&mut apart);
    out
}
