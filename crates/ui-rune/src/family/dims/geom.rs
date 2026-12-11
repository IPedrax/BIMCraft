//! Where a dimension's parts are on the canvas, and what a click on them is (egui's `editor/dimensions.rs`, its screen geometry): the
//! padlock under each segment of a selected dimension, the EQ toggle over its string, an angular dimension's arcs, where Align's
//! padlock goes clear of every line, and the hit tests. All of it is in the canvas's points, with no toolkit: a point is a [`V`].

use std::ops::{Add, Mul, Neg, Sub};

use bimcraft_core::family::constraints::DimMark;
use bimcraft_core::family::{DimKind, FamilyDimension};
use bimcraft_core::geom::P2;
use bimcraft_core::ids::Guid;

/// How near a click must be to what it picks, in points.
pub const NEAR: f32 = 7.0;

/// A point or a step on the canvas, in points.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct V {
    pub x: f32,
    pub y: f32,
}

pub const fn v(x: f32, y: f32) -> V {
    V { x, y }
}

impl Add for V {
    type Output = V;
    fn add(self, o: V) -> V {
        v(self.x + o.x, self.y + o.y)
    }
}

impl Sub for V {
    type Output = V;
    fn sub(self, o: V) -> V {
        v(self.x - o.x, self.y - o.y)
    }
}

impl Mul<f32> for V {
    type Output = V;
    fn mul(self, k: f32) -> V {
        v(self.x * k, self.y * k)
    }
}

impl Neg for V {
    type Output = V;
    fn neg(self) -> V {
        v(-self.x, -self.y)
    }
}

impl V {
    pub fn length_sq(self) -> f32 {
        self.x * self.x + self.y * self.y
    }

    pub fn length(self) -> f32 {
        self.length_sq().sqrt()
    }

    pub fn dot(self, o: V) -> f32 {
        self.x * o.x + self.y * o.y
    }

    pub fn is_finite(self) -> bool {
        self.x.is_finite() && self.y.is_finite()
    }

    /// Of length one; a step of no length stays as it is.
    pub fn normalized(self) -> V {
        let l = self.length();
        if l <= 0.0 { self } else { v(self.x / l, self.y / l) }
    }

    pub fn tuple(self) -> (f32, f32) {
        (self.x, self.y)
    }
}

/// A box on the canvas.
#[derive(Clone, Copy, Debug)]
pub struct Rect {
    pub min: V,
    pub max: V,
}

impl Rect {
    pub fn contains(&self, p: V) -> bool {
        (self.min.x..=self.max.x).contains(&p.x) && (self.min.y..=self.max.y).contains(&p.y)
    }

    pub fn intersects(&self, o: Rect) -> bool {
        self.min.x <= o.max.x && o.min.x <= self.max.x && self.min.y <= o.max.y && o.min.y <= self.max.y
    }
}

/// An arc's start angle and its sweep, on screen (radians).
pub type Sweep = (f32, f32);

/// What a click on the dimensions asked, done once it is read.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Clicked {
    Select(Guid),
    Lock(Guid, usize),
    Equal(Guid),
    Unlock(Guid),
    AlignLock,
}

/// An angular dimension's arc on screen: where its lines cross, its radius in points, and each segment's start angle and sweep (screen
/// radians, y down), the short way round.
pub fn arcs(m: &DimMark, screen: &dyn Fn(P2) -> V) -> Option<(V, f32, Vec<Sweep>)> {
    let vertex = screen(*m.points.first()?);
    let rays: Vec<V> = m.points.iter().skip(1).map(|p| screen(*p)).collect();
    let r = (*rays.first()? - vertex).length();
    if !(r > 1.0 && r.is_finite()) {
        return None;
    }
    let angle = |p: V| (p.y - vertex.y).atan2(p.x - vertex.x);
    let tau = std::f32::consts::TAU;
    let segs = rays
        .windows(2)
        .map(|w| {
            let (a, b) = (angle(w[0]), angle(w[1]));
            let mut sweep = (b - a).rem_euclid(tau);
            if sweep > std::f32::consts::PI {
                sweep -= tau;
            }
            (a, sweep)
        })
        .collect();
    Some((vertex, r, segs))
}

/// The point at `angle` (screen radians), `r` points from `at`.
pub fn polar(at: V, r: f32, angle: f32) -> V {
    at + v(angle.cos(), angle.sin()) * r
}

/// What an angle reads: degrees, to two places at most.
pub fn degrees(a: f64) -> String {
    let s = format!("{a:.2}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    format!("{s}°")
}

/// Square to the line from `a` to `b` on screen, toward the bottom of the page (to the right for an upright one).
pub fn down(a: V, b: V) -> V {
    let d = (b - a).normalized();
    let n = v(-d.y, d.x);
    if n.y < -1e-6 || (n.y.abs() <= 1e-6 && n.x < 0.0) { -n } else { n }
}

/// How far `p` is from the segment `a`-`b`.
pub fn off(p: V, a: V, b: V) -> f32 {
    let ab = b - a;
    let t = if ab.length_sq() > 0.0 { ((p - a).dot(ab) / ab.length_sq()).clamp(0.0, 1.0) } else { 0.0 };
    (a + ab * t - p).length()
}

/// Where a selected dimension's segment's padlock is, on screen.
pub fn lock_at(m: &DimMark, i: usize, screen: &dyn Fn(P2) -> V) -> Option<V> {
    // An angle's: inside its arc, on its middle, clear of the lines either side.
    if m.kind == DimKind::Angular {
        let (vertex, r, segs) = arcs(m, screen)?;
        let (a, sweep) = *segs.get(i)?;
        return Some(polar(vertex, (r - 20.0).max(r * 0.55), a + sweep / 2.0));
    }
    let (a, b) = (screen(*m.points.get(i)?), screen(*m.points.get(i + 1)?));
    // A radius's or a diameter's: beside its leader past the circle, clear of it.
    if m.kind != DimKind::Aligned {
        let along = (b - a).normalized();
        return along.is_finite().then(|| b + along * 9.0 + down(a, b) * 12.0);
    }
    Some(a + (b - a) * 0.5 + down(a, b) * 16.0)
}

/// Where the EQ toggle of a string is.
pub fn equal_at(m: &DimMark, screen: &dyn Fn(P2) -> V) -> Option<V> {
    // An angular string's: past its first end, on round its arc.
    if m.kind == DimKind::Angular {
        let (vertex, r, segs) = arcs(m, screen)?;
        let (a, sweep) = *segs.first()?;
        let back = (22.0 + 16.0) / r;
        return Some(polar(vertex, r, a - back * sweep.signum()));
    }
    let (a, b) = (screen(*m.points.first()?), screen(*m.points.last()?));
    Some(a + (b - a) * 0.5 - down(a, b) * 30.0)
}

/// The room a padlock centred at `c` takes on screen, shut or open (its shackle lifted), with a hair round it.
pub fn lock_rect(c: V) -> Rect {
    Rect { min: v(c.x - 7.0, c.y - 12.0), max: v(c.x + 7.0, c.y + 8.0) }
}

/// Whether the segment from `a` to `b` passes through `r` (Liang-Barsky).
pub fn crosses(a: V, b: V, r: Rect) -> bool {
    let d = b - a;
    let (mut t0, mut t1) = (0.0f32, 1.0f32);
    for (p, q) in [(-d.x, a.x - r.min.x), (d.x, r.max.x - a.x), (-d.y, a.y - r.min.y), (d.y, r.max.y - a.y)] {
        if p == 0.0 {
            if q < 0.0 {
                return false;
            }
        } else {
            let t = q / p;
            if p < 0.0 {
                t0 = t0.max(t);
            } else {
                t1 = t1.min(t);
            }
            if t0 > t1 {
                return false;
            }
        }
    }
    true
}

/// Where an Align padlock goes on screen: beside the aligned line through `base` (running along `dir`), a few points off it to its
/// outer side (away from what `inside` says is a form's inside, where one is), slid along the line as little as takes it clear of every
/// line of `lines`, of the padlocks `taken` and of the inside; on the other side only where the outer one has no room. So a padlock never
/// covers a line, the one it locks among them, or another padlock, and a plane's through a form is slid out past the form's outline,
/// where it can be clicked.
pub fn padlock_spot(base: V, dir: V, inside: &dyn Fn(V) -> bool, lines: &[[V; 2]], taken: &[V]) -> V {
    let dir = if dir.is_finite() && dir.length_sq() > 0.0 { dir.normalized() } else { v(1.0, 0.0) };
    let n = v(-dir.y, dir.x);
    let out = if inside(base + n * 6.0) && !inside(base + n * -6.0) { -n } else { n };
    let free = |c: V| {
        let r = lock_rect(c);
        !lines.iter().any(|[a, b]| crosses(*a, *b, r)) && taken.iter().all(|t| !lock_rect(*t).intersects(r))
    };
    let spot = |side: V, k: usize| {
        // Off the line by half the padlock's width along `side` and a gap, whatever way the line runs.
        let off = 4.0 + 7.0 * side.x.abs() + 12.0 * side.y.abs();
        let slide = if k.is_multiple_of(2) { (k / 2) as f32 } else { -((k / 2 + 1) as f32) } * 14.0;
        base + side * off + dir * slide
    };
    // Outside every form first, near, then slid further (a plane through a box: past its outline); then anywhere clear.
    for (reach, outside) in [(13, true), (61, true), (13, false)] {
        for side in [out, -out] {
            for k in 0..reach {
                let c = spot(side, k);
                if free(c) && (!outside || !inside(c)) {
                    return c;
                }
            }
        }
    }
    spot(out, 0)
}

/// Whether `p` is inside the closed ring `ring` (even-odd).
pub fn within(ring: &[V], p: V) -> bool {
    let mut inside = false;
    for k in 0..ring.len() {
        let (a, b) = (ring[k], ring[(k + 1) % ring.len()]);
        if (a.y > p.y) != (b.y > p.y) && p.x < a.x + (p.y - a.y) / (b.y - a.y) * (b.x - a.x) {
            inside = !inside;
        }
    }
    inside
}

/// Whether `p` is on angular mark `m`: on one of its arcs, or by an angle's text just outside one.
fn on_arc(m: &DimMark, p: V, screen: &dyn Fn(P2) -> V) -> bool {
    let Some((vertex, r, segs)) = arcs(m, screen) else { return false };
    let d = p - vertex;
    let at = d.y.atan2(d.x);
    let tau = std::f32::consts::TAU;
    segs.iter().any(|(a, sweep)| {
        let into = if *sweep >= 0.0 { (at - a).rem_euclid(tau) } else { (a - at).rem_euclid(tau) };
        let near = (d.length() - r).abs() < NEAR || (d.length() > r && d.length() < r + 30.0);
        into <= sweep.abs() + 0.02 && near
    })
}

/// What a click at `p` on the dimensions does, before anything else in the view takes it: a padlock or the EQ toggle of the selected one,
/// an Align lock's padlock, Align's padlock waiting (`align_lock`), or a dimension (its line or its text). `locks` are the places Align's
/// padlocks stand, by the dimension they lock.
pub fn clicked(
    marks: &[DimMark],
    dims: &[FamilyDimension],
    selected: Option<Guid>,
    align_lock: Option<V>,
    locks: &[(usize, V)],
    p: V,
    screen: &dyn Fn(P2) -> V,
) -> Option<Clicked> {
    if align_lock.is_some_and(|at| (at - p).length() < NEAR + 3.0) {
        return Some(Clicked::AlignLock);
    }
    let guid = |m: &DimMark| dims.get(m.index).map(|d| d.guid);
    if let Some(m) = marks.iter().find(|m| guid(m).is_some() && guid(m) == selected) {
        for i in 0..m.lengths.len() {
            if lock_at(m, i, screen).is_some_and(|at| (at - p).length() < NEAR + 1.0) {
                return guid(m).map(|g| Clicked::Lock(g, i));
            }
        }
        let string = if m.kind == DimKind::Angular { m.points.len() > 3 } else { m.points.len() > 2 };
        if string && equal_at(m, screen).is_some_and(|at| (at - p).length() < NEAR + 4.0) {
            return guid(m).map(Clicked::Equal);
        }
    }
    for m in marks.iter().filter(|m| m.alignment) {
        if locks.iter().any(|(i, at)| *i == m.index && lock_rect(*at).contains(p)) {
            return guid(m).map(Clicked::Unlock);
        }
    }
    for m in marks.iter().filter(|m| !m.alignment) {
        if m.kind == DimKind::Angular {
            if on_arc(m, p, screen) {
                return guid(m).map(Clicked::Select);
            }
            continue;
        }
        let pts: Vec<V> = m.points.iter().map(|q| screen(*q)).collect();
        let (Some(&a), Some(&b)) = (pts.first(), pts.last()) else { continue };
        let up = -down(a, b);
        if off(p, a, b) < NEAR || off(p, a + up * 9.0, b + up * 9.0) < NEAR {
            return guid(m).map(Clicked::Select);
        }
    }
    None
}
