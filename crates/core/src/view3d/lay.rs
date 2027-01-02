//! How a material lies on a curved surface ([`Lay`]). A flat face needs none of this: it takes its picture across its own plane
//! ([`super::basis`]). A curved surface's facets each have a plane of their own, so laid that way the picture starts anew, and
//! turns, on every one. Here the surface as a whole is told what it is, and its picture is rolled round it at its real size:
//!
//! - a **cylinder** (a curved wall's side, a round column, a vault): round it by its radius, and along its axis;
//! - a **cone** (a curved wall that leans): round it by its middle radius, and up its slope;
//! - a **sphere** (a dome): round it by its radius, and up from its equator;
//! - an **extrusion** of any other smooth outline (a box with rounded corners): along the outline, facet after facet;
//! - anything else (a sweep, an organic mesh): from the side each facet faces the most, so the picture runs on over neighbours.
//!
//! It is worked out where an element's triangles are made, once, and only for its triangles that are both textured and of a curved
//! surface, or of a round side drawn as flat facets ([`turning`]): an element with none is told by one look at its triangles and
//! holds nothing, and no picture asks again.

use std::collections::{BTreeMap, HashMap};
use std::f64::consts::{PI, TAU};
use std::sync::Arc;

use super::{P3, SMOOTH, Tri, add, basis_of, cross, dot, facets, mul, sub, unit};
use crate::geom::P2;
use crate::model::{Element, Id, Model};

/// How far the normals may stray from square to an axis (a cylinder's, an extrusion's) or from one angle to it (a cone's): the
/// square of the sine, on average.
const STRAY: f64 = 1e-5;
/// How far a corner may lie off a circle, a cone or a sphere, of its radius: a cut's corner lies on a facet, inside the curve.
const OFF: f64 = 0.01;
/// Normals that spread less than this (squared, on average) are a flat face's.
const FLAT: f64 = 1e-7;
/// A gap in a round surface wider than this is an opening, whose far side the picture's middle is; less, it goes all the way round.
const OPEN: f64 = PI / 9.0;
/// Corners of an extrusion's outline nearer than this are one, mm.
const WELD: f64 = 0.05;
/// A surface that goes past the fallback's reach: more flat strips than this in one outline.
const STRIPS: usize = 4096;

/// What rolls a point of a surface out flat, before it is turned ([`Lay::turn`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Roll {
    /// Along the first axis and along the second.
    Plane,
    /// Round the third axis from the first, by `radius`; and along the third, stretched `along` times: 1 on a cylinder, and on a
    /// cone what makes it the way up its slope.
    Round { radius: f64, along: f64 },
    /// Round the third axis from the first, and up from the equator, both by `radius`.
    Sphere { radius: f64 },
}

/// How a picture lies on a surface, or on a part of one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Lay {
    pub roll: Roll,
    /// Where it is measured from, in the model.
    pub origin: P3,
    /// Unit, square to each other, right-handed.
    pub axes: [P3; 3],
    /// What was rolled out taken to across (to the right of whoever looks at the surface) and up: two rows.
    pub turn: [[f64; 2]; 2],
    /// Then moved by this, mm.
    pub shift: [f64; 2],
}

impl Lay {
    /// Where point `p` of the surface is in the picture, mm across and up.
    pub(crate) fn at(&self, p: P3) -> (f64, f64) {
        let q = sub(p, self.origin);
        let [x, y, z] = self.axes.map(|a| dot(q, a));
        let (a, b) = match self.roll {
            Roll::Plane => (x, y),
            Roll::Round { radius, along } => (radius * y.atan2(x), z * along),
            Roll::Sphere { radius } => (radius * y.atan2(x), radius * z.atan2(x.hypot(y))),
        };
        let [[ax, bx], [ay, by]] = self.turn;
        (a * ax + b * bx + self.shift[0], a * ay + b * by + self.shift[1])
    }

    /// How many times as big as it is made the picture is laid.
    pub(crate) fn scale(&self) -> f64 {
        let [[a, b], [c, d]] = self.turn;
        1.0 / (a * d - b * c).abs().sqrt().max(1e-9)
    }

    /// The same lay where `place` puts it (its axes unit and square to each other).
    fn placed(&self, place: &Place) -> Lay {
        let turned = |v: P3| add(add(mul(place.axes[0], v[0]), mul(place.axes[1], v[1])), mul(place.axes[2], v[2]));
        Lay { origin: add(place.at, turned(self.origin)), axes: self.axes.map(turned), ..*self }
    }

    /// The other way: the lay as `place`'s own axes have it.
    pub(crate) fn local(&self, place: &Place) -> Lay {
        Lay { origin: place.local(self.origin), axes: self.axes.map(|a| place.axes.map(|b| dot(a, b))), ..*self }
    }

    /// Whether it lies as `other` does, to what no pixel shows.
    pub(crate) fn near(&self, other: &Lay) -> bool {
        let close = |a: f64, b: f64, by: f64| (a - b).abs() <= by;
        let roll = match (self.roll, other.roll) {
            (Roll::Plane, Roll::Plane) => true,
            (Roll::Round { radius: a, along: c }, Roll::Round { radius: b, along: d }) => close(a, b, 1e-3) && close(c, d, 1e-7),
            (Roll::Sphere { radius: a }, Roll::Sphere { radius: b }) => close(a, b, 1e-3),
            _ => false,
        };
        roll && (0..3).all(|k| close(self.origin[k], other.origin[k], 1e-3))
            && (0..3).all(|i| (0..3).all(|k| close(self.axes[i][k], other.axes[i][k], 1e-7)))
            && (0..2).all(|i| (0..2).all(|k| close(self.turn[i][k], other.turn[i][k], 1e-7)) && close(self.shift[i], other.shift[i], 1e-3))
    }
}

/// Where an element's own axes stand: the project's, or a placed component's, whose curved surfaces carry their picture with them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Place {
    pub at: P3,
    pub axes: [P3; 3],
}

impl Place {
    const PROJECT: Place = Place { at: [0.0; 3], axes: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]] };

    /// Of `at` and `axes`, where the axes only turn: a copy stretched along one has no lay of its shape's.
    pub(crate) fn of(at: P3, axes: [P3; 3]) -> Option<Place> {
        let square = (0..3).all(|i| (0..3).all(|j| (dot(axes[i], axes[j]) - f64::from(u8::from(i == j))).abs() < 1e-9));
        (square && dot(cross(axes[0], axes[1]), axes[2]) > 0.0 && at.iter().all(|v| v.is_finite())).then_some(Place { at, axes })
    }

    fn local(&self, p: P3) -> P3 {
        let q = sub(p, self.at);
        self.axes.map(|a| dot(q, a))
    }
}

/// How an element's curved textured surfaces are laid: for each of its triangles, in their order, one more than its lay's place,
/// 0 for one that takes its picture as its plane says.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Laid {
    of: Vec<u16>,
    pub(crate) lays: Vec<Lay>,
    /// Whether a face of it is laid as it was told (`face_align`), so it is like no other copy of its shape.
    pub(crate) told: bool,
}

impl Laid {
    /// The lay of the element's triangle `k`, if it has one.
    pub(crate) fn lay(&self, k: usize) -> Option<&Lay> {
        self.lays.get(self.index(k)?)
    }

    /// Which lay that is.
    pub(crate) fn index(&self, k: usize) -> Option<usize> {
        usize::from(*self.of.get(k)?).checked_sub(1)
    }

    pub(super) fn put(&mut self, tris: impl IntoIterator<Item = usize>, lay: Lay) {
        if !lay.origin.iter().chain(&lay.shift).all(|v| v.is_finite()) {
            return;
        }
        let Ok(n) = u16::try_from(self.lays.len() + 1) else { return };
        self.lays.push(lay);
        for k in tris {
            if let Some(slot) = self.of.get_mut(k) {
                *slot = n;
            }
        }
    }
}

/// How the curved textured surfaces of element `id` are laid, whose triangles `own` are; none where it has none, which one look at
/// them tells.
pub(super) fn laid(m: &Model, id: Id, own: &[Tri]) -> Option<Arc<Laid>> {
    let told = super::face_align::told(m, id);
    let (mut out, curved) = plain(m, id, own, false);
    if !told.is_empty() {
        out.of.resize(own.len(), 0);
        super::face_align::compose(m, id, own, &curved, &told, &mut out);
    }
    (!out.lays.is_empty()).then(|| Arc::new(out))
}

/// [`laid`] before anybody tells the element's faces otherwise, and which curved surface each triangle is of, if one: nothing of either
/// for an element with none. `all`: of those with no texture too.
pub(super) fn plain(m: &Model, id: Id, own: &[Tri], all: bool) -> (Laid, Vec<Option<usize>>) {
    let counts = |t: &Tri| all || t.texture() != 0;
    let turning = turning(own, all);
    if turning.is_empty() && !own.iter().any(|t| t.curve.is_some() && counts(t)) {
        return Default::default();
    }
    let e = m.elements.get(id);
    // The ground's pattern lies in plan, however it folds.
    if matches!(e, Some(Element::Toposolid(_))) {
        return Default::default();
    }
    let place = match e {
        Some(Element::Component(c)) => {
            let p = m.component_placement(c);
            Place::of(p.origin, p.axes).unwrap_or(Place::PROJECT)
        }
        _ => Place::PROJECT,
    };
    let bend = match e {
        Some(Element::Wall(w)) => {
            crate::walls::Axis::of(w).arc().map(|(centre, _, from, sweep)| Bend { centre, middle: from + sweep / 2.0 })
        }
        _ => None,
    };
    // A curved wall's sides, and its layers', may come as one surface: each is rolled out by its own radius. They are told apart by
    // how far their facets' planes stand from the arc's centre, which is one distance for all of a side's, whatever is cut out of
    // them, and by which way they face, its sign.
    let mut surfaces: BTreeMap<(usize, i64), Vec<usize>> = BTreeMap::new();
    let mut facets: Vec<Option<Facet>> = Vec::with_capacity(own.len());
    for (k, t) in own.iter().enumerate() {
        let surface = t.curve.map(|(_, k)| k).or_else(|| turning.get(&k).copied());
        let facet = surface.filter(|_| counts(t)).and_then(|surface| {
            let f = Facet::of(t.p.map(|p| place.local(p)))?;
            let away = bend.as_ref().map_or(0.0, |b| dot(f.n, sub(f.middle, [b.centre.0, b.centre.1, 0.0])));
            surfaces.entry((surface, away.round() as i64)).or_default().push(k);
            Some(f)
        });
        facets.push(facet);
    }
    let mut out = Laid { of: vec![0; own.len()], lays: Vec::new(), told: false };
    let mut curved = vec![None; own.len()];
    for (n, tris) in surfaces.values().enumerate() {
        for k in tris {
            if let Some(slot) = curved.get_mut(*k) {
                *slot = Some(n);
            }
        }
        let of: Vec<(usize, Facet)> = tris.iter().filter_map(|&k| Some((k, (*facets.get(k)?)?))).collect();
        lay_surface(&of, bend.as_ref(), &mut out);
    }
    if place != Place::PROJECT {
        for lay in &mut out.lays {
            *lay = lay.placed(&place);
        }
    }
    (out, curved)
}

/// The upright facets of `own` that are a round side told as flat ones (a round column's, a slab's edge along an arc), drawn a facet
/// at a time: each with its surface's number, past any a curved surface has. Told by its normals alone where there is none: beside a
/// facet of a round side comes one that turns a little from it, which no straight wall, box or slab has.
fn turning(own: &[Tri], all: bool) -> HashMap<usize, usize> {
    let upright = |t: &Tri| {
        let n = cross(sub(t.p[1], t.p[0]), sub(t.p[2], t.p[0]));
        let level = n[0].hypot(n[1]);
        (t.curve.is_none() && (all || t.texture() != 0) && level > 1e-9 && n[2].abs() < level * 1e-6).then(|| [n[0] / level, n[1] / level])
    };
    let little = SMOOTH.to_radians().cos();
    let mut last: Option<[f64; 2]> = None;
    let bends = own.iter().any(|t| {
        let Some(n) = upright(t) else { return false };
        let turn = last.replace(n).map_or(1.0, |l| l[0] * n[0] + l[1] * n[1]);
        turn > little && turn < 1.0 - 1e-9
    });
    if !bends {
        return HashMap::new();
    }
    let sides: Vec<usize> = own.iter().enumerate().filter(|(_, t)| upright(t).is_some()).map(|(k, _)| k).collect();
    let tris: Vec<[P3; 3]> = sides.iter().filter_map(|k| own.get(*k)).map(|t| t.p).collect();
    let past = own.iter().filter_map(|t| t.curve).map(|(_, k)| k + 1).max().unwrap_or(0);
    let (surfaces, _) = facets(&tris);
    sides.into_iter().zip(surfaces).filter_map(|(k, s)| Some((k, past + s?))).collect()
}

/// A curved wall's arc: a picture on its sides starts at its middle, where its surface pattern in an elevation does
/// (`fills::round`), whatever is cut out of it.
struct Bend {
    centre: P2,
    middle: f64,
}

/// A triangle, its unit normal, its area and its middle.
#[derive(Clone, Copy)]
struct Facet {
    p: [P3; 3],
    n: P3,
    area: f64,
    middle: P3,
}

impl Facet {
    fn of(p: [P3; 3]) -> Option<Facet> {
        let n = cross(sub(p[1], p[0]), sub(p[2], p[0]));
        let twice = dot(n, n).sqrt();
        (twice.is_finite() && twice > 1e-9).then(|| Facet {
            p,
            n: mul(n, 1.0 / twice),
            area: twice / 2.0,
            middle: mul(add(add(p[0], p[1]), p[2]), 1.0 / 3.0),
        })
    }
}

fn lay_surface(of: &[(usize, Facet)], bend: Option<&Bend>, out: &mut Laid) {
    let total: f64 = of.iter().map(|(_, f)| f.area).sum();
    if total <= 0.0 {
        return;
    }
    let mean = mul(of.iter().fold([0.0; 3], |s, (_, f)| add(s, mul(f.n, f.area))), 1.0 / total);
    // How the normals spread: round the zero, whose least direction is an axis they are all square to; and round their mean, whose
    // least is one they all make the same angle with.
    let spread = |about: P3| -> [[f64; 3]; 3] {
        let mut s = [[0.0; 3]; 3];
        for (_, f) in of {
            let d = sub(f.n, about);
            for (i, row) in s.iter_mut().enumerate() {
                for (j, v) in row.iter_mut().enumerate() {
                    *v += d[i] * d[j] * f.area / total;
                }
            }
        }
        s
    };
    let ([.., most], _) = eigen(spread(mean));
    let all = || of.iter().map(|(k, _)| *k);
    if most < FLAT {
        let [across, up, _] = basis_of(unit(mean), None);
        return out.put(all(), plane(across, up, [0.0; 3], [0.0; 2]));
    }
    let ([least, ..], [axis, ..]) = eigen(spread([0.0; 3]));
    if least < STRAY {
        let axis = upright(axis);
        match circle(of, axis) {
            Some((centre, radius)) => out.put(all(), round(of, bend, axis, centre, (radius, 1.0))),
            None => outline(of, axis, out),
        }
        return;
    }
    let ([least, middle, _], [axis, ..]) = eigen(spread(mean));
    if least < STRAY
        && least < middle * 0.01
        && let Some((centre, radius, along)) = cone(of, upright(axis), mean)
    {
        return out.put(all(), round(of, bend, upright(axis), centre, (radius, along)));
    }
    if let Some((centre, radius)) = sphere(of) {
        let (first, side) = (around(of, [0.0, 0.0, 1.0], centre, None), facing(of, centre));
        let axes = frame(first, [0.0, 0.0, 1.0]);
        return out
            .put(all(), Lay { roll: Roll::Sphere { radius }, origin: centre, axes, turn: [[side, 0.0], [0.0, 1.0]], shift: [0.0; 2] });
    }
    // From the side each faces the most.
    let mut sides: BTreeMap<(usize, bool), Vec<usize>> = BTreeMap::new();
    for (k, f) in of {
        let widest = (0..3).fold(2, |best, i| if f.n[i].abs() > f.n[best].abs() + 1e-6 { i } else { best });
        sides.entry((widest, f.n[widest] > 0.0)).or_default().push(*k);
    }
    for ((side, positive), tris) in sides {
        let mut n = [0.0; 3];
        n[side] = if positive { 1.0 } else { -1.0 };
        let [across, up, _] = basis_of(n, None);
        out.put(tris, plane(across, up, [0.0; 3], [0.0; 2]));
    }
}

fn plane(across: P3, up: P3, origin: P3, shift: [f64; 2]) -> Lay {
    Lay { roll: Roll::Plane, origin, axes: [across, up, cross(across, up)], turn: [[1.0, 0.0], [0.0, 1.0]], shift }
}

/// An axis turned the way it is told by: up, or else east, or else north.
fn upright(a: P3) -> P3 {
    let a = a.map(|v| if v.abs() < 1e-9 { 0.0 } else { v });
    let lead = [a[2], a[0], a[1]].into_iter().find(|v| v.abs() > 1e-6).unwrap_or(1.0);
    unit(if lead < 0.0 { mul(a, -1.0) } else { a })
}

/// Axes about `axis`, the first as near `first` as is square to it.
fn frame(first: P3, axis: P3) -> [P3; 3] {
    let x = unit(sub(first, mul(axis, dot(first, axis))));
    [x, cross(axis, x), axis]
}

/// 1 where the surface faces away from the line through `centre` it bends round, or the point; -1 where it faces in.
fn facing(of: &[(usize, Facet)], centre: P3) -> f64 {
    let out: f64 = of.iter().map(|(_, f)| dot(f.n, unit(sub(f.middle, centre))) * f.area).sum();
    if out < 0.0 { -1.0 } else { 1.0 }
}

/// A cylinder or a cone about `axis` through `centre`.
fn round(of: &[(usize, Facet)], bend: Option<&Bend>, axis: P3, centre: P3, (radius, along): (f64, f64)) -> Lay {
    let bend = bend.filter(|b| axis[2] > 0.999_999 && P2(centre[0], centre[1]).dist(b.centre) < 1.0);
    let first = around(of, axis, centre, bend);
    let axes = frame(first, axis);
    // The axis's own place along it is the project's zero, as a flat wall's courses are counted.
    let origin = sub(centre, mul(axis, dot(centre, axis)));
    let on_axis = |f: &Facet| add(origin, mul(axis, dot(sub(f.middle, origin), axis)));
    let out: f64 = of.iter().map(|(_, f)| dot(f.n, sub(f.middle, on_axis(f))) * f.area).sum();
    let side = if out < 0.0 { -1.0 } else { 1.0 };
    let turn = if axis[2].abs() > std::f64::consts::FRAC_1_SQRT_2 {
        // Upright: across goes round it, to the right of whoever looks, and up is up.
        [[side, 0.0], [0.0, 1.0]]
    } else {
        // Lying: across is along it, level, and up goes round it; seen from the side its middle faces, up is up.
        let up = -side * axes[1][2];
        let way = if up < -0.1 { -1.0 } else { 1.0 };
        [[0.0, way], [-side * way, 0.0]]
    };
    Lay { roll: Roll::Round { radius, along }, origin, axes, turn, shift: [0.0; 2] }
}

/// The way out from `centre`, square to `axis`, that the middle of a round surface lies, where the picture starts and is right to
/// either side: of one that goes all the way round, its front (or its top, where it lies), so its seam is behind (or under) it.
fn around(of: &[(usize, Facet)], axis: P3, centre: P3, bend: Option<&Bend>) -> P3 {
    if let Some(b) = bend {
        return [b.middle.cos(), b.middle.sin(), 0.0];
    }
    let front = if axis[2].abs() > 0.9 { [0.0, -1.0, 0.0] } else { [0.0, 0.0, 1.0] };
    let [x, y, _] = frame(front, axis);
    let angle = |p: P3| dot(sub(p, centre), y).atan2(dot(sub(p, centre), x));
    // The stretch of the circle each facet covers, less than half of it; then the widest gap between them.
    let mut covered: Vec<(f64, f64)> = of
        .iter()
        .flat_map(|(_, f)| {
            let a = f.p.map(angle);
            let from = |k: usize| (a[k] - a[0] + PI).rem_euclid(TAU) - PI;
            let (lo, hi) = (from(1).min(from(2)).min(0.0) + a[0], from(1).max(from(2)).max(0.0) + a[0]);
            // Over the seam, both ends of it.
            [(lo, hi), (lo + TAU, hi + TAU), (lo - TAU, hi - TAU)]
        })
        .filter(|(lo, hi)| *hi >= -PI && *lo <= PI)
        .map(|(lo, hi)| (lo.max(-PI), hi.min(PI)))
        .collect();
    covered.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut end = -PI;
    let mut gaps: Vec<(f64, f64)> = Vec::new();
    for (lo, hi) in covered {
        if lo > end {
            gaps.push((end, lo));
        }
        end = end.max(hi);
    }
    if end < PI {
        gaps.push((end, PI));
    }
    // A gap over the back is one, in two pieces.
    if gaps.len() > 1
        && let (Some(&(a, b)), Some(&(c, d))) = (gaps.first(), gaps.last())
        && a <= -PI
        && d >= PI
    {
        gaps.pop();
        gaps.remove(0);
        gaps.push((c, b + TAU));
    }
    let widest = gaps.into_iter().fold((0.0, 0.0), |w: (f64, f64), g| if g.1 - g.0 > w.1 - w.0 + 1e-6 { g } else { w });
    let middle = if widest.1 - widest.0 > OPEN { (widest.0 + widest.1) / 2.0 + PI } else { 0.0 };
    add(mul(x, middle.cos()), mul(y, middle.sin()))
}

/// The circle the corners of a surface lie on, seen along `axis`: its centre (on the axis, at no height) and its radius.
fn circle(of: &[(usize, Facet)], axis: P3) -> Option<(P3, f64)> {
    let [x, y, _] = frame(if axis[2].abs() > 0.9 { [1.0, 0.0, 0.0] } else { [0.0, 0.0, 1.0] }, axis);
    let flat = |p: P3| P2(dot(p, x), dot(p, y));
    let from = flat(of.first()?.1.middle);
    let points = || of.iter().flat_map(|(_, f)| f.p.iter()).map(|p| flat(*p) - from);
    let n = (of.len() * 3) as f64;
    let mean = points().fold(P2(0.0, 0.0), |s, p| s + p) * (1.0 / n);
    // The least squares of |p|² = 2 c·p + k about the mean (Kåsa's).
    let (mut a, mut b, mut c, mut d, mut e) = (0.0, 0.0, 0.0, 0.0, 0.0);
    for p in points().map(|p| p - mean) {
        let w = p.dot(p);
        a += p.0 * p.0;
        b += p.0 * p.1;
        c += p.1 * p.1;
        d += w * p.0;
        e += w * p.1;
    }
    let det = a * c - b * b;
    if det.abs() < 1e-12 * (a + c) * (a + c) {
        return None;
    }
    let off = P2((d * c - e * b) / det, (e * a - d * b) / det) * 0.5;
    let centre = mean + off;
    let radius = points().map(|p| p.dist(centre)).fold(0.0, f64::max);
    let round = radius.is_finite() && radius > 1e-6 && points().all(|p| (p.dist(centre) - radius).abs() <= OFF * radius);
    // Two flats that meet at a corner lie on a circle too: a round surface's facets each touch it both ends, and turn little.
    let q = from + centre;
    let touches = of.iter().all(|(_, f)| {
        let m = flat(f.middle) - q;
        (m.unit().dot(P2(dot(f.n, x), dot(f.n, y))).abs()) > 0.94
    });
    (round && touches).then(|| (add(mul(x, q.0), mul(y, q.1)), radius))
}

/// The cone the facets, whose normals are `mean` on average, touch: a point on its axis, its radius halfway up its surface, and how
/// much longer its slope is than its axis.
fn cone(of: &[(usize, Facet)], axis: P3, mean: P3) -> Option<(P3, f64, f64)> {
    // Each facet's plane goes through the tip: n·tip = n·p, in the least squares, from a point of it.
    let from = of.first()?.1.middle;
    let (mut a, mut b) = ([[0.0; 3]; 3], [0.0; 3]);
    for (_, f) in of {
        let w = dot(f.n, sub(f.middle, from));
        for i in 0..3 {
            for (j, v) in a[i].iter_mut().enumerate() {
                *v += f.n[i] * f.n[j];
            }
            b[i] += f.n[i] * w;
        }
    }
    let tip = add(from, solved(a, b)?);
    let along = 1.0 / (1.0 - dot(mean, axis).powi(2)).sqrt();
    let radius_at = |p: P3| {
        let q = sub(p, tip);
        let up = dot(q, axis);
        (dot(q, q) - up * up).max(0.0).sqrt()
    };
    let area: f64 = of.iter().map(|(_, f)| f.area).sum();
    let radius = of.iter().map(|(_, f)| radius_at(f.middle) * f.area).sum::<f64>() / area;
    // Every corner on it: as far out as it is from the tip along the axis, times one slope.
    let slope = of
        .iter()
        .flat_map(|(_, f)| f.p)
        .map(|p| (dot(sub(p, tip), axis).abs(), radius_at(p)))
        .fold((0.0, 0.0), |s, q| (s.0 + q.0, s.1 + q.1));
    let slope = slope.1 / slope.0;
    let on = of.iter().flat_map(|(_, f)| f.p).all(|p| (radius_at(p) - slope * dot(sub(p, tip), axis).abs()).abs() <= OFF * radius.max(1.0));
    (on && slope.is_finite() && along.is_finite() && along < 20.0 && radius > 1e-6).then_some((tip, radius, along))
}

/// The sphere the corners of a surface lie on.
fn sphere(of: &[(usize, Facet)]) -> Option<(P3, f64)> {
    let from = of.first()?.1.middle;
    let points = || of.iter().flat_map(|(_, f)| f.p).map(|p| sub(p, from));
    let n = (of.len() * 3) as f64;
    let mean = mul(points().fold([0.0; 3], add), 1.0 / n);
    let (mut a, mut b) = ([[0.0; 3]; 3], [0.0; 3]);
    for p in points().map(|p| sub(p, mean)) {
        let w = dot(p, p);
        for i in 0..3 {
            for (j, v) in a[i].iter_mut().enumerate() {
                *v += 2.0 * p[i] * p[j];
            }
            b[i] += w * p[i];
        }
    }
    let centre = add(mean, solved(a, b)?);
    let away = |p: P3| {
        let d = sub(p, centre);
        dot(d, d).sqrt()
    };
    let radius = points().map(away).fold(0.0, f64::max);
    let round = radius.is_finite() && radius > 1e-6 && points().all(|p| (away(p) - radius).abs() <= OFF * radius);
    let centre = add(from, centre);
    let touches = of.iter().all(|(_, f)| dot(f.n, unit(sub(f.middle, centre))).abs() > 0.94);
    (round && touches).then_some((centre, radius))
}

/// An extrusion along `axis` of an outline that is no circle: its flat strips laid one after another along the outline, from its
/// widest, which lies as a flat face does.
fn outline(of: &[(usize, Facet)], axis: P3, out: &mut Laid) {
    struct Strip {
        tris: Vec<usize>,
        n: P3,
        /// Its ends across, from the project's zero.
        from: f64,
        to: f64,
        across: P3,
        off: f64,
    }
    // Across, as a flat face has it where the axis stands; along the axis where it lies, and then the outline goes up.
    let standing = axis[2].abs() > std::f64::consts::FRAC_1_SQRT_2;
    let mut strips: BTreeMap<[i64; 4], Strip> = BTreeMap::new();
    for (k, f) in of {
        let across = unit(cross(axis, f.n));
        let off = dot(f.middle, f.n);
        let key =
            [(f.n[0] * 1e4).round() as i64, (f.n[1] * 1e4).round() as i64, (f.n[2] * 1e4).round() as i64, (off * 10.0).round() as i64];
        let ends = f.p.map(|p| dot(p, across));
        let (lo, hi) = (ends[0].min(ends[1]).min(ends[2]), ends[0].max(ends[1]).max(ends[2]));
        let s = strips.entry(key).or_insert(Strip { tris: Vec::new(), n: f.n, from: lo, to: hi, across, off });
        (s.from, s.to) = (s.from.min(lo), s.to.max(hi));
        s.tris.push(*k);
    }
    let strips: Vec<Strip> = strips.into_values().collect();
    if strips.len() > STRIPS {
        return;
    }
    let end = |s: &Strip, at: f64| add(mul(s.across, at), mul(s.n, s.off));
    let cell = |p: P3| p.map(|v| (v / WELD).round() as i64);
    let mut starts: BTreeMap<[i64; 3], usize> = BTreeMap::new();
    let mut ends: BTreeMap<[i64; 3], usize> = BTreeMap::new();
    for (i, s) in strips.iter().enumerate() {
        starts.insert(cell(end(s, s.from)), i);
        ends.insert(cell(end(s, s.to)), i);
    }
    // The strip that starts, or ends, at `p`: a corner may round to the cell beside.
    let near = |of: &BTreeMap<[i64; 3], usize>, p: P3| {
        let c = cell(p);
        (-1..=1)
            .flat_map(|x| (-1..=1).flat_map(move |y| (-1..=1).map(move |z| [x, y, z])))
            .find_map(|d| of.get(&[c[0].saturating_add(d[0]), c[1].saturating_add(d[1]), c[2].saturating_add(d[2])]).copied())
    };
    let mut widest: Vec<usize> = (0..strips.len()).collect();
    let width = |i: usize| strips.get(i).map_or(0.0, |s| s.to - s.from);
    widest.sort_by(|a, b| ((width(*b) * 10.0).round() as i64).cmp(&((width(*a) * 10.0).round() as i64)).then(a.cmp(b)));
    // How far each strip's own across is moved, so that it goes on where the one before ended.
    let mut moved: Vec<Option<f64>> = vec![None; strips.len()];
    for first in widest {
        if moved.get(first).is_none_or(Option::is_some) {
            continue;
        }
        if let Some(slot) = moved.get_mut(first) {
            *slot = Some(0.0);
        }
        for forward in [true, false] {
            let mut at = first;
            while let Some(s) = strips.get(at) {
                let by = moved.get(at).copied().flatten().unwrap_or(0.0);
                let next = if forward { near(&starts, end(s, s.to)) } else { near(&ends, end(s, s.from)) };
                let Some((j, n)) = next.and_then(|j| Some((j, strips.get(j)?))) else { break };
                let Some(slot @ None) = moved.get_mut(j) else { break };
                *slot = Some(if forward { s.to + by - n.from } else { s.from + by - n.to });
                at = j;
            }
        }
    }
    // Lying, the outline goes up at its widest strip, or on east and north where that is level.
    let flip = strips
        .iter()
        .max_by(|a, b| (a.to - a.from).total_cmp(&(b.to - b.from)))
        .map_or(1.0, |s| if s.across[2] < -0.1 || (s.across[2].abs() <= 0.1 && s.across[1] < -1e-6) { -1.0 } else { 1.0 });
    for (s, by) in strips.into_iter().zip(moved) {
        let mut lay = plane(s.across, axis, [0.0; 3], [by.unwrap_or(0.0), 0.0]);
        if !standing {
            // Across is along the axis and up along the outline, right-handed as seen from outside.
            lay.turn = [[0.0, -flip], [flip, 0.0]];
            lay.shift = [0.0, flip * by.unwrap_or(0.0)];
        }
        out.put(s.tris, lay);
    }
}

/// `x` where `a x = b`, by Cramer's rule; none where `a` is flat.
fn solved(a: [[f64; 3]; 3], b: P3) -> Option<P3> {
    let det = dot(a[0], cross(a[1], a[2]));
    let size = a.iter().flatten().fold(0.0f64, |m, v| m.max(v.abs()));
    if !det.is_finite() || det.abs() <= 1e-12 * size.powi(3) {
        return None;
    }
    let with = |k: usize| {
        let mut c = a;
        for i in 0..3 {
            c[i][k] = b[i];
        }
        dot(c[0], cross(c[1], c[2])) / det
    };
    Some([with(0), with(1), with(2)])
}

/// The eigenvalues of symmetric `a`, the least first, and their unit vectors, by Jacobi's rotations.
fn eigen(mut a: [[f64; 3]; 3]) -> ([f64; 3], [P3; 3]) {
    let mut v = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    for _ in 0..24 {
        for (p, q) in [(0, 1), (0, 2), (1, 2)] {
            if a[p][q].abs() < 1e-300 {
                continue;
            }
            let theta = (a[q][q] - a[p][p]) / (2.0 * a[p][q]);
            let t = if theta < 0.0 { -1.0 } else { 1.0 } / (theta.abs() + (theta * theta + 1.0).sqrt());
            let c = 1.0 / (t * t + 1.0).sqrt();
            let s = t * c;
            for row in &mut a {
                (row[p], row[q]) = (c * row[p] - s * row[q], s * row[p] + c * row[q]);
            }
            for k in 0..3 {
                (a[p][k], a[q][k]) = (c * a[p][k] - s * a[q][k], s * a[p][k] + c * a[q][k]);
                (v[p][k], v[q][k]) = (c * v[p][k] - s * v[q][k], s * v[p][k] + c * v[q][k]);
            }
        }
    }
    let mut order = [0, 1, 2];
    order.sort_by(|i, j| a[*i][*i].total_cmp(&a[*j][*j]));
    (order.map(|i| a[i][i]), order.map(|i| v[i]))
}

impl super::Scene {
    /// How triangle `t` is laid, where it isn't as its plane says.
    pub(super) fn lay_of(&self, t: usize) -> Option<&Lay> {
        let (laid, k) = self.laid_at(t)?;
        laid.lay(k)
    }

    /// What lays the element triangle `t` is of, and the triangle's place among the element's.
    pub(super) fn laid_at(&self, t: usize) -> Option<(&Laid, usize)> {
        let n = self.spans.partition_point(|s| s.at.end <= t);
        let span = self.spans.get(n)?;
        Some((span.laid.as_deref()?, t.checked_sub(span.at.start)?))
    }
}
