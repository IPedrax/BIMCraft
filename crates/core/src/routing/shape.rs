//! What a routed run is in space, by the detail level: at Fine a pipe, a round duct and a conduit are hollow, a rectangular
//! duct four sheets round its bore, a cable tray the tray itself (a floor, or a ladder's rungs, between two sides, open on
//! top); at Medium each is solid, a tray and a duct their box; at Coarse a tray is its line. An insulated run has a shell of
//! its insulation round it, at every level.
//!
//! How thin a wall is drawn is a matter of drawing, not of any code: the segment's own where it lists one, never thinner than
//! shows. The area: `docs/areas/routing.md` ("In 3D and in section").

use super::Carrier;
use crate::family::visibility::{Visibility, packed};
use crate::geom::P2;
use crate::model::{Element, Id, Model};
use crate::runs::{Geom, SIDES};
use crate::view3d::{P3, add, cross, dot, mul, sub, unit};

/// The thinnest and the thickest a round run's wall is drawn, of its outside radius.
const WALL: (f64, f64) = (0.015, 0.6);
/// A round run's wall where neither its size nor its type says one, of its outside radius.
const PLAIN_WALL: f64 = 0.08;
/// A duct's or a tray's sheet as it is drawn, mm.
pub(crate) const SHEET: f64 = 2.0;
/// The height and the breadth of a ladder tray's rung as it is drawn, mm.
const RUNG: (f64, f64) = (15.0, 30.0);
/// The most rungs one run draws: a longer one's stand further apart.
const MAX_RUNGS: usize = 400;

/// Visibility Settings of a form drawn at the detail levels said, packed as a solid's are.
fn at(coarse: bool, medium: bool, fine: bool) -> u32 {
    packed(Some(Visibility { coarse, medium, fine, ..Visibility::default() }), P2(1.0, 0.0))
}

/// The settings of a run's shape at Fine.
pub(crate) fn fine() -> u32 {
    at(false, false, true)
}

/// The settings of its solid shape: at Medium, and at Coarse but for a tray, which is its line there.
pub(crate) fn solid(carrier: Carrier) -> u32 {
    at(carrier != Carrier::CableTray, true, false)
}

/// The settings of what is drawn at Coarse only: a tray's line.
pub(crate) fn coarse() -> u32 {
    at(true, false, false)
}

/// Round run `e`'s bore over its outside diameter `outer`, as it is drawn: what a conduit type's clear section says, else its
/// size's inside diameter in the segment it is of, else a plain wall's.
pub(crate) fn bore(m: &Model, e: &Element, outer: f64) -> f64 {
    let inner = m.run_type(e).zip(e.run()).and_then(|(t, r)| {
        let clear = match t.clear_section {
            Some(crate::carrier_fill::ClearSection::Round { diameter }) if r.size.is_none() => Some(diameter),
            _ => None,
        };
        clear.or(m.run_section(r, t).inner)
    });
    let k = inner.filter(|d| d.is_finite() && *d > 0.0 && outer > 0.0).map_or(1.0 - PLAIN_WALL, |d| d / outer);
    // A thousandth at a time, so runs of one segment's nearly equal walls share a shape.
    (k.clamp(1.0 - WALL.1, 1.0 - WALL.0) * 1000.0).round() / 1000.0
}

/// A hollow round run of length 1 and radius 1, its bore `k` of it, from the origin along x: its two ends' rings first, and
/// how many triangles they are. [`crate::runs::unit_tube`] with a hole.
pub(crate) fn unit_hollow(k: f64) -> (Vec<[P3; 3]>, usize) {
    let ring = |x: f64, r: f64| -> Vec<P3> {
        (0..SIDES)
            .map(|i| {
                let t = std::f64::consts::TAU * i as f64 / SIDES as f64;
                [x, r * t.cos(), r * t.sin()]
            })
            .collect()
    };
    hollow([&ring(0.0, 1.0), &ring(1.0, 1.0), &ring(0.0, k), &ring(1.0, k)])
}

/// The closed skin between rings `[outer at the start, outer at the end, inner at the start, inner at the end]`, each going
/// round the same way point for point.
fn hollow([a, b, c, d]: [&[P3]; 4]) -> (Vec<[P3; 3]>, usize) {
    let n = a.len();
    let next = |i: usize| (i + 1) % n.max(1);
    let mut tris = Vec::with_capacity(8 * n);
    for i in 0..n {
        let j = next(i);
        tris.push([a[i], c[j], a[j]]);
        tris.push([a[i], c[i], c[j]]);
        tris.push([b[i], b[j], d[j]]);
        tris.push([b[i], d[j], d[i]]);
    }
    let caps = tris.len();
    for i in 0..n {
        let j = next(i);
        tris.push([a[i], a[j], b[i]]);
        tris.push([a[j], b[j], b[i]]);
        tris.push([c[i], d[i], c[j]]);
        tris.push([c[j], d[i], d[j]]);
    }
    (tris, caps)
}

/// Round run `g`, hollow to `k` of its radius: [`unit_hollow`] placed, to the last bit, or, with `planes`, its ends cut by an
/// upright plane each (through two points in plan), as a mitre between two runs of one size cuts them.
pub(crate) fn tube(g: &Geom, k: f64, planes: [Option<(P2, P2)>; 2]) -> (Vec<[P3; 3]>, usize) {
    let place = g.tube_place(Id::default(), 0);
    if planes == [None, None] {
        let (tris, caps) = unit_hollow(k);
        return (tris.iter().map(|t| t.map(|q| place.place(q))).collect(), caps);
    }
    let axis = sub(g.b, g.a);
    let ring = |at: usize, r: f64| -> Vec<P3> {
        (0..SIDES)
            .map(|i| {
                let t = std::f64::consts::TAU * i as f64 / SIDES as f64;
                let q = place.place([at as f64, r * t.cos(), r * t.sin()]);
                let Some((p0, p1)) = planes[at] else { return q };
                let n = (p1 - p0).perp();
                let along = P2(axis[0], axis[1]).dot(n);
                if along.abs() < 1e-9 {
                    return q;
                }
                add(q, mul(axis, (p0 - P2(q[0], q[1])).dot(n) / along))
            })
            .collect()
    };
    hollow([&ring(0, 1.0), &ring(1, 1.0), &ring(0, k), &ring(1, k)])
}

/// A round run of diameter `width` along `path`, straight in plan and folding up and down, hollow to `k` of its radius (0,
/// solid): one closed skin, mitred at each fold, its two ends' triangles first, and how many those are.
pub(crate) fn tube_along(path: &[P3], width: f64, k: f64) -> (Vec<[P3; 3]>, usize) {
    let (Some(first), Some(last)) = (path.first(), path.last()) else { return (Vec::new(), 0) };
    let way = sub(*last, *first);
    let across = unit([-way[1], way[0], 0.0]);
    let along: Vec<P3> = path.windows(2).map(|w| unit(sub(w[1], w[0]))).collect();
    if along.is_empty() || !across.iter().all(|x| x.is_finite()) || across == [0.0; 3] {
        return (Vec::new(), 0);
    }
    // The ring at each point, in the plane that halves its fold: on the tube before it and on the one after.
    let ring = |i: usize, r: f64| -> Vec<P3> {
        let (before, after) = (along[i.saturating_sub(1)], along[i.min(along.len() - 1)]);
        let mean = unit(add(before, after));
        let up = mul(cross(mean, across), 1.0 / dot(mean, before).max(0.1));
        (0..SIDES)
            .map(|j| {
                let t = std::f64::consts::TAU * j as f64 / SIDES as f64;
                add(path[i], add(mul(across, r * t.cos()), mul(up, r * t.sin())))
            })
            .collect()
    };
    let outer: Vec<Vec<P3>> = (0..path.len()).map(|i| ring(i, width / 2.0)).collect();
    // Solid, its ends close on their centres and there is no inside.
    let inner: Vec<Vec<P3>> = (0..path.len()).map(|i| ring(i, width / 2.0 * k.max(0.0))).collect();
    let (mut ends, mut sides) = (Vec::new(), Vec::new());
    for (i, (o, n)) in outer.windows(2).zip(inner.windows(2)).enumerate() {
        let (tris, caps) = hollow([&o[0], &o[1], &n[0], &n[1]]);
        // Each point of the ring has its four end triangles, two at the start and two at the end; and its four of the sides,
        // two outside and two inside.
        for (j, t) in tris.into_iter().enumerate() {
            let (at_end, inside) = (j % 4 >= 2, j % 4 >= 2);
            if j < caps {
                if (!at_end && i == 0) || (at_end && i + 2 == path.len()) {
                    ends.push(t);
                }
            } else if !inside || k > 0.0 {
                sides.push(t);
            }
        }
    }
    let flat = |t: &[P3; 3]| t[0] == t[1] || t[1] == t[2] || t[2] == t[0];
    ends.retain(|t| !flat(t));
    let caps = ends.len();
    ends.extend(sides);
    (ends, caps)
}

/// A rectangle of a run's section, in its own axes: across it, to the left of the way it runs, and up it.
pub(crate) type Rect = (P2, P2);

/// The sheets of rectangular run `e`'s section `width` by `depth` at Fine: a duct's four sides, or a tray's floor (none, a
/// ladder's) and its two sides. A tray's are laid as it is turned about its axis (`Run::roll`).
pub(crate) fn sheets(m: &Model, e: &Element, carrier: Carrier, width: f64, depth: f64) -> Vec<Rect> {
    let t = SHEET.min(width / 4.0).min(depth / 4.0);
    let (a, b) = (width / 2.0, depth / 2.0);
    if carrier != Carrier::CableTray {
        return vec![
            (P2(-a, -b), P2(a, t - b)),
            (P2(-a, b - t), P2(a, b)),
            (P2(-a, t - b), P2(t - a, b - t)),
            (P2(a - t, t - b), P2(a, b - t)),
        ];
    }
    let mut out = if rungs(m, e).is_some() { Vec::new() } else { vec![turned(e, (width, depth), |a, b| (P2(-a, -b), P2(a, t - b)))] };
    out.push(turned(e, (width, depth), |a, b| (P2(-a, -b), P2(t - a, b))));
    out.push(turned(e, (width, depth), |a, b| (P2(a - t, -b), P2(a, b))));
    out
}

/// What `rect` makes of a tray's half width and half depth before it was turned, turned as `e` is, in the axes of its section
/// `size` as it stands.
fn turned(e: &Element, size: (f64, f64), rect: impl Fn(f64, f64) -> Rect) -> Rect {
    let roll = e.run().map_or(0.0, |r| r.roll);
    let side = super::carriers::on_side(roll);
    let (w, d) = if side { (size.1, size.0) } else { size };
    let (s, c) = roll.to_radians().sin_cos();
    let (s, c) = (s.round(), c.round());
    let turn = |p: P2| P2(p.0 * c - p.1 * s, p.0 * s + p.1 * c);
    let (p, q) = rect(w / 2.0, d / 2.0);
    let (p, q) = (turn(p), turn(q));
    (P2(p.0.min(q.0), p.1.min(q.1)), P2(p.0.max(q.0), p.1.max(q.1)))
}

/// How far apart the rungs of tray `e` are, where its segment is a ladder's.
fn rungs(m: &Model, e: &Element) -> Option<f64> {
    let t = m.run_type(e)?;
    let segments = m.segments(Carrier::CableTray);
    t.routing.as_ref()?.segments.iter().find_map(|r| segments.get(&r.segment)?.rungs)
}

/// The rungs of ladder tray `e`, drawn as `g` (its section `g.width` by `g.depth`), each as the section's rectangle it fills
/// and how far along it starts and ends; none for any other tray.
pub(crate) fn ladder(m: &Model, e: &Element, g: &Geom) -> Vec<(Rect, f64, f64)> {
    let Some(step) = rungs(m, e) else { return Vec::new() };
    let len = g.length();
    if !(len.is_finite() && step > 0.0) || len <= RUNG.1 {
        return Vec::new();
    }
    let count = ((len / step).floor().max(1.0) as usize).min(MAX_RUNGS);
    let step = len / count as f64;
    let t = SHEET.min(g.width / 4.0);
    let high = RUNG.0.min(g.width.min(g.depth) / 3.0);
    let rect = turned(e, (g.width, g.depth), |a, b| (P2(t - a, -b), P2(a - t, high - b)));
    (0..count).map(|i| (i as f64 + 0.5) * step).map(|s| (rect, s - RUNG.1 / 2.0, s + RUNG.1 / 2.0)).collect()
}

/// The box that fills rectangle `r` of run `g`'s section from `s0` to `s1` along it, square to its axis: its triangles, turned
/// out.
pub(crate) fn boxed(g: &Geom, r: &Rect, s0: f64, s1: f64) -> Vec<[P3; 3]> {
    // Upright, plumb: its ends may be a hair apart in plan.
    let d = if g.vertical() { [0.0, 0.0, (g.b[2] - g.a[2]).signum()] } else { unit(sub(g.b, g.a)) };
    let e1 = if g.vertical() { [1.0, 0.0, 0.0] } else { unit([-d[1], d[0], 0.0]) };
    // Upright, its depth lies along north whichever way it runs, as its footprint's does.
    let e2 = if g.vertical() { [0.0, 1.0, 0.0] } else { cross(d, e1) };
    let at = |s: f64, x: f64, y: f64| add(add(g.a, mul(d, s)), add(mul(e1, x), mul(e2, y)));
    let ring = |s: f64| [at(s, r.0.0, r.0.1), at(s, r.1.0, r.0.1), at(s, r.1.0, r.1.1), at(s, r.0.0, r.1.1)];
    let far = if g.vertical() { (g.b[2] - g.a[2]).abs() } else { f64::INFINITY };
    let (a, b) = (ring(s0), ring(s1.min(far)));
    let mut tris = vec![[a[0], a[2], a[1]], [a[0], a[3], a[2]], [b[0], b[1], b[2]], [b[0], b[2], b[3]]];
    for i in 0..4 {
        let j = (i + 1) % 4;
        tris.push([a[i], a[j], b[j]]);
        tris.push([a[i], b[j], b[i]]);
    }
    // Turned in where its axes are left-handed (one standing down).
    if dot(cross(e1, e2), d) < 0.0 {
        tris.iter_mut().for_each(|t| t.swap(1, 2));
    }
    tris
}

/// Where a tray or a tray's fitting draws its lines at Coarse: a run's along its centre, between its fittings; a fitting's
/// from each of its connectors to its joint. None for anything else.
pub(crate) fn lines(m: &Model, id: Id, e: &Element) -> Vec<[P3; 2]> {
    match e {
        Element::CableTray(_) => m.run_geom(e).map(|g| super::fitting::drawn(m, id, &g).0).map(|g| vec![[g.a, g.b]]).unwrap_or_default(),
        Element::Component(c) if tray_fitting(m, c) => {
            let o = super::fitting::origin(m, c);
            m.component_connectors(c)
                .into_iter()
                .filter_map(|(_, at, _)| Some([at?, o]))
                .filter(|[a, b]| super::fitting::dist(*a, *b) > 1e-6)
                .collect()
        }
        _ => Vec::new(),
    }
}

/// Whether component `c` is a cable tray's fitting.
fn tray_fitting(m: &Model, c: &crate::model::Component) -> bool {
    m.families.get(&c.family).and_then(|f| f.routing.as_ref()).is_some_and(|r| r.carrier == Carrier::CableTray)
}

/// Whether `m` has a tray, whose lines a view at Coarse draws.
pub(crate) fn any_lines(m: &Model) -> bool {
    m.elements.values().any(|e| matches!(e, Element::CableTray(_)))
}

/// Closed mesh `tris` grown `d` mm on every side: each corner moved out so that every face it is on stands `d` off where it
/// was. An insulated fitting's shell.
pub(crate) fn grown(tris: &[[P3; 3]], d: f64) -> Vec<[P3; 3]> {
    let key = |p: P3| p.map(|x| (x * 1e2).round() as i64);
    let mut faces: std::collections::HashMap<[i64; 3], Vec<P3>> = std::collections::HashMap::new();
    for t in tris {
        let n = unit(cross(sub(t[1], t[0]), sub(t[2], t[0])));
        if dot(n, n) < 0.5 {
            continue;
        }
        for p in t {
            let own = faces.entry(key(*p)).or_default();
            if !own.iter().any(|m| dot(*m, n) > 0.995) {
                own.push(n);
            }
        }
    }
    let moved = |p: P3| -> P3 {
        let Some(own) = faces.get(&key(p)) else { return p };
        let u = unit(own.iter().fold([0.0; 3], |s, n| add(s, *n)));
        let least = own.iter().map(|n| dot(*n, u)).fold(1.0, f64::min);
        // A corner so sharp its point would run far out stays within twice the thickness.
        add(p, mul(u, d / least.max(0.5)))
    };
    tris.iter().map(|t| t.map(moved)).collect()
}
