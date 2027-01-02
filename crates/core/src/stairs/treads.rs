//! The parts of a stair with a cut (open) stringer that no ring between two planes can be, each a closed mesh: the stringer
//! notched under its treads, the treads with their nosing returned round the open end, and the cove under it.
//!
//! A tread is its outline in plan at each height of its edge's profile ([`moulded`]), so its corners mitre by themselves.

use std::hash::{Hash, Hasher};
use std::sync::Arc;

use super::{PartKind, Role, Run, Shape, Solid, trim};
use crate::geom::{self, P2};
use crate::model::{Construction, FinishProfile, Model, Stair, StairType, StringerSide};
use crate::view3d::P3;
use crate::walls::Plane;

/// How many pieces a round edge, top to bottom, is drawn in.
const ROUND: u32 = 12;

/// One side of a flight, from the flight's middle out: how far its treads and risers go, and where it isn't closed, how far
/// past that the treads stand out.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Edge {
    pub to: f64,
    /// Its stringer's width and depth, where it has one, and whether that is cut under the treads.
    pub stringer: Option<(f64, f64, bool)>,
    pub out: f64,
    /// How far what stands out runs on past the riser over the tread.
    pub past: f64,
}

/// The stringer on the left side of stair `st` of type `t`, looking up it, and on its right: none where nothing carries it
/// there.
pub fn sides(t: &StairType, st: &Stair) -> [StringerSide; 2] {
    match t.built() {
        Construction::Stringers if st.swap_stringers => [t.right_stringer, t.left_stringer],
        Construction::Stringers => [t.left_stringer, t.right_stringer],
        _ => [StringerSide::None; 2],
    }
}

/// Whether the treads of `st`'s flights are made by [`shaped`]: they run out over a side, have a cove under them, or an edge
/// shaped on a tread with no cover.
pub fn made(t: &StairType, st: &Stair) -> bool {
    let run_out = t.built() == Construction::Stringers && sides(t, st).iter().any(|s| !s.is_closed());
    let shaped = t.tread_cover <= 0.0 && !t.finish_profile.is_square();
    let coved = t.nosing_cove > 0.0 || t.cove_profile.is_some();
    !t.monolithic() && (run_out || shaped || coved || t.nosing_return > 0.0 || trim::apart(t))
}

/// Whether what the last riser of each of `st`'s flights climbs onto has its nosing as a moulding ([`trim::fronts`]): one of
/// its own, or one that goes on round a landing's open side.
pub fn trimmed(t: &StairType, st: &Stair) -> bool {
    let returned = t.nosing_return > 0.0 && t.built() == Construction::Stringers && sides(t, st).iter().any(|s| !s.is_closed());
    trim::apart(t) || (returned && !t.monolithic())
}

/// The left side of a flight `width` wide, looking up it, and the right, its stringers as `sides` says.
pub fn edges(t: &StairType, sides: [StringerSide; 2], width: f64) -> [Edge; 2] {
    let half = width / 2.0;
    let out = match t.nosing_return {
        r if r > 0.0 => r,
        _ if t.tread_cover > 0.0 => t.cover_side.max(0.0),
        _ => 0.0,
    };
    let bare = Edge { to: half, stringer: None, out, past: t.nosing_return.max(0.0) };
    sides.map(|side| match (side, t.side_stringers()) {
        (StringerSide::None, _) | (_, None) => bare,
        (StringerSide::Closed, Some((w, d))) => {
            Edge { to: (half - w).max(0.0), stringer: Some((w.min(half), d, false)), out: 0.0, past: 0.0 }
        }
        (StringerSide::Open, Some((w, d))) => Edge { stringer: Some((w.min(half), d, true)), ..bare },
    })
}

/// How deep a cut stringer `depth` wide square to the slope is, straight down from the notches' outside corners, where it climbs
/// `rise` in `going`; never so little that a notch cuts it through.
pub fn upright_depth(depth: f64, rise: f64, going: f64) -> f64 {
    let slope = if going > 1e-6 { rise / going } else { 0.0 };
    (depth * (1.0 + slope * slope).sqrt()).max(rise + 50.0)
}

/// A solid between `steps`, each a height and how far in from `outline` (counter-clockwise) its `free` edges are there,
/// lowest first: closed, its corners mitred. Empty where an edge would be moved past another.
fn moulded(outline: &[P2], free: &[bool], steps: &[(f64, f64)]) -> Vec<[P3; 3]> {
    let n = outline.len();
    if n < 3 || steps.len() < 2 {
        return Vec::new();
    }
    let at = |i: usize| outline.get(i % n).copied().unwrap_or_default();
    // The line edge `i` is on, moved `d` in: a point of it and its direction.
    let edge = |i: usize, d: f64| {
        let i = i % n;
        let u = (at(i + 1) - at(i)).unit();
        (at(i) + u.perp() * if free.get(i).copied().unwrap_or(false) { d } else { 0.0 }, u)
    };
    let ring = |d: f64| -> Vec<P2> {
        (0..n)
            .map(|i| {
                let ((p, u), (q, v)) = (edge(i + n - 1, d), edge(i, d));
                let turn = u.cross(v);
                if turn.abs() < 1e-9 { q } else { p + u * ((q - p).cross(v) / turn) }
            })
            .collect()
    };
    let rings: Vec<(f64, Vec<P2>)> = steps.iter().map(|&(z, d)| (z, ring(d))).collect();
    // Each edge still runs the way it did, or the outline is folded.
    let kept = rings.iter().all(|(_, r)| geom::ring_edges(r).enumerate().all(|(i, (a, b))| (b - a).dot(at(i + 1) - at(i)) > 0.0));
    let ears = geom::triangulate(outline);
    if !kept || ears.len() != n - 2 {
        return Vec::new();
    }
    let up = |(z, r): &(f64, Vec<P2>), i: usize| r.get(i % n).map_or([0.0; 3], |p| [p.0, p.1, *z]);
    let mut tris = Vec::with_capacity(2 * n * rings.len());
    if let (Some(low), Some(high)) = (rings.first(), rings.last()) {
        tris.extend(ears.iter().map(|&[a, b, c]| [up(low, a), up(low, c), up(low, b)]));
        tris.extend(ears.iter().map(|&[a, b, c]| [up(high, a), up(high, b), up(high, c)]));
    }
    for w in rings.windows(2) {
        let [a, b] = w else { continue };
        for i in 0..n {
            tris.push([up(a, i), up(a, i + 1), up(b, i + 1)]);
            tris.push([up(a, i), up(b, i + 1), up(b, i)]);
        }
    }
    tris
}

/// The heights of an edge `thick` high from `bottom` shaped as `profile`, each with how far in it is there: less than `most`,
/// the profile flatter where it would be more, so an edge isn't cut away past what it stands out from.
pub(super) fn profile_steps(profile: FinishProfile, bottom: f64, thick: f64, most: f64) -> Vec<(f64, f64)> {
    let across = thick.min(most * 1.8);
    if profile.is_square() || across <= 1e-6 {
        return vec![(bottom, 0.0), (bottom + thick, 0.0)];
    }
    // Evenly round, so the facets of a half circle are alike.
    let mut out: Vec<(f64, f64)> = (0..=ROUND)
        .map(|k| (1.0 - (std::f64::consts::PI * f64::from(k) / f64::from(ROUND)).cos()) / 2.0)
        .map(|f| (bottom + thick * f, across * profile.inset(f)))
        .collect();
    // Straight stretches hold no more points than their ends.
    let straight = |a: (f64, f64), b: (f64, f64), c: (f64, f64)| ((b.0 - a.0) * (c.1 - b.1) - (b.1 - a.1) * (c.0 - b.0)).abs() < 1e-9;
    let mut k = 1;
    while k + 1 < out.len() {
        if straight(out[k - 1], out[k], out[k + 1]) {
            out.remove(k);
        } else {
            k += 1;
        }
    }
    out
}

/// The heights of a cove `size` high and wide under `top`: a lip at its foot and its head, a quarter round hollow between.
pub(super) fn cove_steps(size: f64, top: f64) -> Vec<(f64, f64)> {
    let lip = size / 6.0;
    let r = size - lip;
    let mut out = vec![(top - size, r)];
    out.extend((0..=ROUND / 2).map(|k| std::f64::consts::FRAC_PI_2 * f64::from(k) / f64::from(ROUND / 2)).map(|a| {
        // From straight up the riser to level under the tread, round a centre out in front.
        (top - size + r * a.sin(), r * a.cos())
    }));
    out.push((top, 0.0));
    out.dedup_by(|a, b| (a.0 - b.0).abs() < 1e-9 && (a.1 - b.1).abs() < 1e-9);
    out
}

/// A flight's own axes: along it and across to its left, to plan.
pub(super) struct Frame<'a>(pub(super) &'a Run);

impl Frame<'_> {
    fn plan(&self, (x, y): (f64, f64)) -> P2 {
        self.0.start + self.0.u * x + self.0.u.perp() * y
    }

    pub(super) fn ring(&self, pts: &[(f64, f64)]) -> Vec<P2> {
        pts.iter().map(|q| self.plan(*q)).collect()
    }
}

/// The outline, counter-clockwise, of a step from `front` to `back` with its open ends standing out and run on past its back
/// there, and which of its edges are free.
fn outline((front, back): (f64, f64), [left, right]: [Edge; 2]) -> (Vec<(f64, f64)>, Vec<bool>) {
    let (mut pts, mut free) = (Vec::new(), Vec::new());
    let mut go = |p: (f64, f64), f: bool| {
        pts.push(p);
        free.push(f);
    };
    // From the front's right corner along the right side to the back, across, and back down the left. Each `free` is of the
    // edge that starts there.
    let (y, out, past) = (-right.to, right.out, right.past);
    if out > 0.0 {
        go((front, y - out), true);
        go((back + past, y - out), past > 0.0);
        if past > 0.0 {
            go((back + past, y), false);
            go((back, y), false);
        }
    } else {
        go((front, y), false);
        go((back, y), false);
    }
    let (y, out, past) = (left.to, left.out, left.past);
    if out > 0.0 {
        if past > 0.0 {
            go((back, y), false);
            go((back + past, y), true);
        }
        go((back + past, y + out), true);
        go((front, y + out), true);
    } else {
        go((back, y), false);
        go((front, y), true);
    }
    // The front, from the left corner to the right.
    if let Some(f) = free.last_mut() {
        *f = true;
    }
    (pts, free)
}

/// The cove's outline under a step whose riser's face is at `face` and whose open ends are at `sides`, standing out `size`
/// from them: a strip along the front and back along each open end to `back`, returned on itself there.
fn cove_outline(face: f64, back: f64, [left, right]: [Edge; 2], size: f64) -> (Vec<(f64, f64)>, Vec<bool>) {
    let (mut pts, mut free) = (Vec::new(), Vec::new());
    let mut go = |p: (f64, f64), f: bool| {
        pts.push(p);
        free.push(f);
    };
    let (yl, yr) = (left.to, -right.to);
    // Round an open end only where the tread over it stands out as far.
    let (round_left, round_right) = (left.past >= size, right.past >= size);
    // Down the front's outside from left to right, round the right end, back along the inside, and round the left end.
    if round_left {
        go((face - size, yl + size), true);
    } else {
        go((face - size, yl), true);
    }
    if round_right {
        go((face - size, yr - size), true);
        go((back + size, yr - size), true);
        go((back + size, yr), false);
    } else {
        go((face - size, yr), false);
    }
    go((face, yr), false);
    go((face, yl), false);
    if round_left {
        go((back + size, yl), true);
        go((back + size, yl + size), true);
    }
    (pts, free)
}

/// A ring standing upright along the flight, as (along, height) points counter-clockwise, from `y0` to `y1` across it.
pub(super) fn upright(f: &Frame, side: &[(f64, f64)], y0: f64, y1: f64) -> Vec<[P3; 3]> {
    let n = side.len();
    let ring: Vec<P2> = side.iter().map(|&(x, z)| P2(x, z)).collect();
    let ears = geom::triangulate(&ring);
    if n < 3 || ears.len() != n - 2 || y1 - y0 < 1e-6 {
        return Vec::new();
    }
    let at = |i: usize, y: f64| {
        let (x, z) = side.get(i % n).copied().unwrap_or_default();
        let p = f.plan((x, y));
        [p.0, p.1, z]
    };
    // Seen from the right, along runs to the right and up is up: the near side is the right one.
    let mut tris: Vec<[P3; 3]> = ears.iter().map(|&[a, b, c]| [at(a, y0), at(b, y0), at(c, y0)]).collect();
    tris.extend(ears.iter().map(|&[a, b, c]| [at(a, y1), at(c, y1), at(b, y1)]));
    for i in 0..n {
        tris.push([at(i, y0), at(i, y1), at(i + 1, y1)]);
        tris.push([at(i, y0), at(i + 1, y1), at(i + 1, y0)]);
    }
    tris
}

/// What stands where along one flight.
struct Flight {
    each: f64,
    going: f64,
    /// Whether it stands on a floor, not on a landing.
    standing: bool,
    /// How low its stringers go at its foot.
    floor: f64,
    /// Whether it goes on below its foot, down to that floor by its first step at least.
    extended: bool,
}

/// A cut stringer's side: flat under each tread, upright behind each riser, its underside `deep` from the notches' outside
/// corners, square to the slope, cut level at the floor it stands on.
fn notched(run: &Run, t: &StairType, at: &Flight, deep: f64) -> Vec<(f64, f64)> {
    let rt = t.riser_thickness.max(0.0).min(at.going * 0.5);
    let under = |k: u32| run.z.0 + f64::from(k) * at.each - t.tread_cover.max(0.0) - t.tread();
    let slope = at.each / at.going;
    let deep = upright_depth(deep, at.each, at.going);
    let line = |x: f64| under(1) - deep + slope * (x - rt);
    let low = |x: f64| line(x).max(at.floor);
    // Off a landing it starts at the riser's face, under the riser, against what carries the landing.
    let (foot, head) = (if at.standing { rt } else { 0.0 }, run.length);
    let bend = rt + (at.floor - under(1) + deep) / slope;
    let step = at.going.min(head);
    let mut side = if at.extended && bend < step {
        // Its underside is over that floor by its first step: that step goes down to it alone.
        let mut foot = vec![(foot, at.floor), (step, at.floor)];
        if step < head - 1e-6 {
            foot.extend([(step, line(step)), (head, line(head))]);
        }
        foot
    } else {
        let mut side = vec![(foot, low(foot))];
        if bend > foot + 1e-6 && bend < head - 1e-6 {
            side.push((bend, at.floor));
        }
        side.push((head, low(head)));
        side
    };
    for k in (1..run.risers).rev() {
        let (a, b) = (f64::from(k - 1) * at.going + rt, (f64::from(k) * at.going + rt).min(head));
        side.push((b, under(k)));
        side.push((a, under(k)));
    }
    if !at.standing {
        side.extend([(rt, run.z.0), (0.0, run.z.0)]);
    }
    side.dedup_by(|a, b| (a.0 - b.0).abs() < 1e-9 && (a.1 - b.1).abs() < 1e-9);
    side
}

/// The line a tread's nosing or its cove goes along, from the riser's `face`: across the front, and back to `back` along each
/// end that is returned. Where an end only stands out over its side, the nosing (`over`) goes as far as the tread does.
fn line(f: &Frame, face: f64, back: f64, [left, right]: [Edge; 2], over: bool) -> trim::Path {
    let to = |e: &Edge| e.to + if over && e.past <= 0.0 { e.out } else { 0.0 };
    let mut points = Vec::new();
    if right.past > 0.0 {
        points.push(f.plan((back, -right.to)));
    }
    points.extend([f.plan((face, -to(&right))), f.plan((face, to(&left)))]);
    if left.past > 0.0 {
        points.push(f.plan((back, left.to)));
    }
    trim::Path { points, returned: [right.past > 0.0, left.past > 0.0], closed: false }
}

/// The nosing and the cove, as mouldings, of what the last riser of each of `st`'s flights climbs onto: along its front, and
/// on round a landing's edge at an open side; and, of pieces of their own, along each riser no flight has (round an arc, a
/// spiral's, winders'), cut square at its ends.
fn landings(m: &Model, st: &Stair, t: &StairType, l: &super::Layout) -> Vec<Solid> {
    let mut out = Vec::new();
    let fin = t.tread_cover.max(0.0);
    let risers = t.riser_thickness > 0.0;
    let rc = if risers { t.riser_cover.max(0.0) } else { 0.0 };
    let deep = if fin > 0.0 { fin } else { t.tread() };
    let cove = if risers { trim::cove(m, t) } else { trim::Section::default() };
    let finished = |kind: PartKind| if fin > 0.0 { PartKind::Finishes } else { kind };
    let mut put = |kind: PartKind, role: Role, shapes: Vec<Shape>| {
        out.extend(shapes.into_iter().map(|shape| Solid { kind, role, shape }));
    };
    if trimmed(t, st) {
        let nosing = trim::nosing(m, t);
        let face = if fin > 0.0 { rc.max(t.nosing) } else { 0.0 };
        for run in l.runs.iter().filter(|r| r.risers > 0 && r.length >= 0.0) {
            let ends = edges(t, sides(t, st), run.width);
            let (to, open) = (ends.map(|e| e.to), ends.map(|e| e.past > 0.0));
            let lines = trim::fronts(l, run, to, open, face);
            for line in &lines {
                put(finished(PartKind::Landings), Role::Nosing, trim::along(line, &nosing, run.z.1));
            }
            // The finish from the riser's line out to its face, which the nosing starts at.
            if face > 0.0 {
                let f = Frame(run);
                let ring = f.ring(&[(run.length - face, -to[1]), (run.length, -to[1]), (run.length, to[0]), (run.length - face, to[0])]);
                put(PartKind::Finishes, Role::Body, vec![Shape::Prism(ring, Plane::flat(run.z.1 - fin), Plane::flat(run.z.1))]);
            }
            // The cove goes on round where there is a stringer under the landing's edge for it to stand against.
            let coved = if t.landing_stringers { lines } else { trim::fronts(l, run, to, [false; 2], face) };
            for line in &coved {
                put(PartKind::Risers, Role::Cove, trim::along(line, &cove, run.z.1 - deep));
            }
        }
    }
    let (own_nosing, own_cove) = (trim::apart(t), t.cove_profile.is_some());
    if own_nosing || own_cove {
        let nosing = if own_nosing { trim::nosing(m, t) } else { trim::Section::default() };
        for s in super::all_nosings(m, st, l) {
            // Its outside to the left.
            let (a, b) = if (s.b - s.a).perp().dot(s.out) > 0.0 { (s.a, s.b) } else { (s.b, s.a) };
            let line = trim::Path { points: vec![a + s.out * rc, b + s.out * rc], ..Default::default() };
            put(finished(PartKind::Runs), Role::Nosing, trim::along(&line, &nosing, s.z));
            if own_nosing && fin > 0.0 && rc > 0.0 {
                let ring = super::ccw(vec![a, b, b + s.out * rc, a + s.out * rc]);
                put(PartKind::Finishes, Role::Body, vec![Shape::Prism(ring, Plane::flat(s.z - fin), Plane::flat(s.z))]);
            }
            if own_cove {
                put(PartKind::Risers, Role::Cove, trim::along(&line, &cove, s.z - deep));
            }
        }
    }
    out
}

/// What of stair `st`'s type its treads don't have, in words: the winders and the curved flights of one open at a side end flush
/// there. None where every tread is as the type says.
pub fn left_out(m: &Model, st: &Stair) -> Option<String> {
    m.types.stair.get(&st.type_name).filter(|t| t.nosing_return > 0.0 && made(t, st))?;
    let n = super::stair(m, st).pads.iter().filter(|p| p.tread).count();
    (n > 0).then(|| {
        format!("{n} of its treads wind or curve and end flush at the open side: a nosing is returned (`nosing_return`) on straight flights only")
    })
}

#[cfg(test)]
thread_local! {
    static BUILDS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// How many times a stair's meshes have been made on this thread: what a test reads to see they are kept.
#[cfg(test)]
pub(crate) fn builds() -> usize {
    BUILDS.with(|n| n.get())
}

/// The solids of stair `st`'s flights that are meshes, where its type makes any ([`made`]; a steel pan stair's treads, risers
/// and landings, [`super::pan`]): each tread (or its cover), the
/// cove under it and each cut stringer. Kept until what they are made of changes: the stair, its type, the heights of its
/// storeys or the outline of a profile it names.
pub fn shaped(m: &Model, st: &Stair) -> Arc<Vec<Solid>> {
    let Some(t) = m.types.stair.get(&st.type_name).filter(|t| t.pans() || made(t, st)) else { return Arc::default() };
    let mut h = std::collections::hash_map::DefaultHasher::new();
    // All of the stair and its type, numbers to the last digit.
    format!("{st:?} {t:?} {:?} {:?}", m.stair_span(st), m.storeys(st)).hash(&mut h);
    if t.nosing_profile.is_some() || t.cove_profile.is_some() {
        format!("{:?} {:?}", trim::nosing(m, t), trim::cove(m, t)).hash(&mut h);
    }
    m.derived.treads(h.finish(), || build(m, st, t))
}

/// What [`shaped`] keeps, made.
fn build(m: &Model, st: &Stair, t: &StairType) -> Vec<Solid> {
    #[cfg(test)]
    BUILDS.with(|n| n.set(n.get() + 1));
    let l = super::stair(m, st);
    let floors: Vec<f64> = m.storeys(st).into_iter().map(|s| s.1).collect();
    if t.pans() {
        return super::pan::build(m, st, t, &l, &floors);
    }
    let fin = t.tread_cover.max(0.0);
    let risers = t.riser_thickness > 0.0;
    let rc = if risers { t.riser_cover.max(0.0) } else { 0.0 };
    let mut out = Vec::new();
    // A nosing or a cove drawn as a piece of its own.
    let nosing = if trim::apart(t) { trim::nosing(m, t) } else { trim::Section::default() };
    let own_cove = t.cove_profile.as_ref().map(|_| trim::cove(m, t)).unwrap_or_default();
    // How far out from the line of the risers the finished face of one is.
    let face = if fin > 0.0 { rc.max(t.nosing) } else { 0.0 };
    for run in l.runs.iter().filter(|r| r.risers > 1 && r.length > 0.0) {
        let f = Frame(run);
        let going = run.going();
        let each = (run.z.1 - run.z.0) / f64::from(run.risers);
        if going <= 1e-6 || each <= 1e-6 {
            continue;
        }
        let standing = floors.iter().any(|z| (run.z.0 - z).abs() < 1e-6);
        let floor = run.z.0 - if standing { st.extend_below } else { t.tread() + fin };
        let at = Flight { each, going, standing, floor, extended: standing && st.extend_below > 0.0 };
        let ends = edges(t, sides(t, st), run.width);
        if ends[0].to + ends[1].to <= 1e-6 {
            continue;
        }
        let flush = ends.map(|e| Edge { out: 0.0, past: 0.0, ..e });
        let mut add = |kind: PartKind, role: Role, (pts, free): (Vec<(f64, f64)>, Vec<bool>), steps: &[(f64, f64)]| {
            let ring = f.ring(&pts);
            let tris = moulded(&ring, &free, steps);
            if let (false, Some(low), Some(high)) = (tris.is_empty(), steps.first(), steps.last()) {
                let plain = (ring, Plane::flat(low.0), Plane::flat(high.0));
                out.push(Solid { kind, role, shape: Shape::Mesh { tris, plain } });
            }
        };
        // How far in the shaped edge may go: no farther than it stands out, at its front and round its ends.
        let front = if fin > 0.0 { super::reach(t) } else { t.nosing };
        let mut mouldings: Vec<(PartKind, Role, Shape)> = Vec::new();
        let most = ends.iter().filter(|e| e.out > 0.0).fold(front, |a, e| a.min(e.out));
        for k in 1..=run.risers {
            let (a, b) = (f64::from(k - 1) * going, f64::from(k) * going);
            let top = run.z.0 + f64::from(k) * each;
            // What the last riser climbs onto has the front of a step only, up to its riser; a cover's is with the covers, and
            // one that is a moulding is with the landings.
            let last = k == run.risers;
            if last && (front <= 0.0 || trimmed(t, st)) {
                break;
            }
            // The tread's body stops at the riser's face where its nosing is a piece of its own, and that goes round its ends.
            let own = trim::apart(t);
            let (nose, body) =
                if own { (face, ends.map(|e| if e.past > 0.0 { Edge { out: 0.0, past: 0.0, ..e } } else { e })) } else { (front, ends) };
            let (over, body) = if last { ((a - front, a), flush) } else { ((a - nose, b), body) };
            let shape = if own { FinishProfile::Square } else { t.finish_profile };
            if fin <= 0.0 {
                let kind = if last { PartKind::Landings } else { PartKind::Runs };
                add(kind, Role::Body, outline(over, body), &profile_steps(shape, top - t.tread(), t.tread(), most));
            } else if !last {
                // The structure's tread flush under the cover, which has the shaped edge.
                let square = [(top - fin - t.tread(), 0.0), (top - fin, 0.0)];
                add(PartKind::Runs, Role::Body, outline((a - t.nosing, b), flush), &square);
                add(PartKind::Finishes, Role::Body, outline(over, body), &profile_steps(shape, top - fin, fin, most));
            }
            // The cove, under what stands out, against what is under that: the riser's, as a trim is.
            let under = if fin > 0.0 { top - fin } else { top - t.tread() };
            if t.nosing_cove > 0.0 && t.cove_profile.is_none() && risers {
                let ends = if last { flush } else { ends };
                let steps = cove_steps(t.nosing_cove, under);
                add(PartKind::Risers, Role::Cove, cove_outline(a - face, b, ends, t.nosing_cove), &steps);
            }
            if last {
                continue;
            }
            // The mouldings, along the front and back along each open end, returned there past the riser over the tread.
            let kind = if fin > 0.0 { PartKind::Finishes } else { PartKind::Runs };
            mouldings.extend(trim::along(&line(&f, a - face, b, ends, true), &nosing, top).into_iter().map(|s| (kind, Role::Nosing, s)));
            if risers {
                let coves = trim::along(&line(&f, a - face, b, ends, false), &own_cove, under);
                mouldings.extend(coves.into_iter().map(|s| (PartKind::Risers, Role::Cove, s)));
            }
        }
        out.extend(mouldings.into_iter().map(|(kind, role, shape)| Solid { kind, role, shape }));
        for (e, left) in ends.iter().zip([true, false]) {
            if let Some((w, d, true)) = e.stringer {
                let (y0, y1) = if left { (e.to - w, e.to) } else { (-e.to, w - e.to) };
                let side = notched(run, t, &at, d);
                let tris = upright(&f, &side, y0, y1);
                if tris.is_empty() {
                    continue;
                }
                let ring = f.ring(&[(0.0, y0), (run.length, y0), (run.length, y1), (0.0, y1)]);
                let (low, high) = side.iter().fold((f64::MAX, f64::MIN), |(lo, hi), p| (lo.min(p.1), hi.max(p.1)));
                let plain = (ring, Plane::flat(low), Plane::flat(high));
                out.push(Solid { kind: PartKind::Supports, role: Role::Body, shape: Shape::Mesh { tris, plain } });
            }
        }
    }
    out.extend(landings(m, st, t, &l));
    out
}
