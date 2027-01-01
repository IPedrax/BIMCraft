//! Low-poly plants ([planting](../../../../docs/areas/planting.md#low-poly-plants)): a second look for the plant family's
//! fourteen models ([`super::generic::MODELS`]), which a 3D view shows in place of the simple ones when its `plants` says so
//! ([`crate::graphics::Plants`]). Each is a few hundred flat facets made in code from numbers alone, once, a unit high and a
//! unit from its middle to its side, then brought to a plant's shown height and spread. What varies in one (how a clump is
//! dented, where a frond turns) comes from a seed of its own, so a model is the same in every project and on every machine.
//!
//! A facet says what it is of, not its colour ([`Paint`]): leaves in three tones, bark, flowers. Its colours are the type's own
//! materials' ([`local`]), or the model's palette while those are the starter ones.

use std::collections::HashMap;
use std::f64::consts::{PI, TAU};
use std::sync::OnceLock;

use super::generic;
use crate::model::{Component, Model};
use crate::render::Rgb;
use crate::view3d::{P3, add, cross, dot, mul, sub, unit};

/// What a facet is of, which says its colour.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Paint {
    /// Foliage: 0 the light tone, 1 the middle one, 2 the dark one.
    Leaf(usize),
    /// Bark: 0 the light, 1 the dark.
    Bark(usize),
    /// Petals: 0 the plant's flower colour, 1 a deeper one.
    Flower(usize),
    /// A colour of the model's own: a flower's heart, a trellis' wood.
    Own(Rgb),
}

/// The angle leaves grow round a stem at, so no two sit over each other.
const GOLDEN: f64 = 2.399_963_229_728_653;

struct Palette {
    leaf: [Rgb; 3],
    bark: [Rgb; 2],
    flower: [Rgb; 2],
}

const WOOD: [Rgb; 2] = [Rgb(112, 88, 68), Rgb(84, 66, 54)];
const PINK: [Rgb; 2] = [Rgb(222, 132, 158), Rgb(190, 96, 126)];

const fn leafy(light: Rgb, mid: Rgb, dark: Rgb) -> Palette {
    Palette { leaf: [light, mid, dark], bark: WOOD, flower: PINK }
}

/// A model as it is made, a unit high and a unit wide each side: its foliage's facets first, then the rest.
struct Shape {
    facets: Vec<([P3; 3], Paint)>,
    leaves: usize,
    palette: Palette,
}

/// A component's low-poly shape in its own axes, mm: its triangles, the first `leaves` its canopy, and each one's colour.
pub(crate) struct Low {
    pub(crate) tris: Vec<[P3; 3]>,
    pub(crate) colors: Vec<Rgb>,
    pub(crate) leaves: usize,
}

/// Component `c` as a low-poly plant at its shown size, in steps as its simple shape is ([`generic::bucket`]). None for what
/// has no low-poly look: another family than the plant family, one no plant sizes, a plant a void cuts.
pub(crate) fn local(m: &Model, c: &Component) -> Option<Low> {
    let f = m.families.get(&c.family)?;
    if !c.void_cuts.is_empty() {
        return None;
    }
    let (index, _) = generic::model_said(f, &c.type_name)?;
    let shown = generic::shown(m, f, c)?;
    let shape = shape(index)?;
    let (high, wide) = (generic::bucket(shown.height), generic::bucket(shown.spread) / 2.0);
    let side = if c.mirrored { -wide } else { wide };
    let fit = |p: P3| [p[0] * wide, p[1] * side, p[2] * high];
    let color = |name: Option<&str>, starter: [u8; 3]| {
        name.and_then(|n| m.materials.get(n)).map(|x| x.color).filter(|c| *c != starter).map(|[r, g, b]| Rgb(r, g, b))
    };
    let leaf = color(generic::foliage(f, &c.type_name), generic::FOLIAGE_COLOR).map_or(shape.palette.leaf, tones);
    let bark = color(generic::bark(f, &c.type_name), generic::BARK_COLOR).map_or(shape.palette.bark, |b| [b, scaled(b, 0.76)]);
    let flower = crate::site::season::petals(m, f, &c.type_name).map_or(shape.palette.flower, |b| [b, scaled(b, 0.84)]);
    let (tris, colors) = shape
        .facets
        .iter()
        .map(|([a, b, d], paint)| {
            let color = match *paint {
                Paint::Leaf(k) => leaf[k.min(2)],
                Paint::Bark(k) => bark[k.min(1)],
                Paint::Flower(k) => flower[k.min(1)],
                Paint::Own(c) => c,
            };
            // Mirrored, its facets still turn outward.
            (if c.mirrored { [fit(*a), fit(*d), fit(*b)] } else { [fit(*a), fit(*b), fit(*d)] }, color)
        })
        .unzip();
    Some(Low { tris, colors, leaves: shape.leaves })
}

/// The three tones of foliage of colour `c`: warmer in the light, `c` itself, and deeper in the shade.
pub(crate) fn tones(c: Rgb) -> [Rgb; 3] {
    let up = |x: u8, k: f64| (f64::from(x) + (255.0 - f64::from(x)) * k).round() as u8;
    [Rgb(up(c.0, 0.19), up(c.1, 0.17), up(c.2, 0.08)), c, scaled(c, 0.70)]
}

fn scaled(Rgb(r, g, b): Rgb, k: f64) -> Rgb {
    let at = |x: u8| (f64::from(x) * k).round().clamp(0.0, 255.0) as u8;
    Rgb(at(r), at(g), at(b))
}

/// Model `index` of [`generic::MODELS`], made once.
fn shape(index: usize) -> Option<&'static Shape> {
    static MADE: [OnceLock<Shape>; 14] = [const { OnceLock::new() }; 14];
    let make = *MAKERS.get(index)?;
    Some(MADE.get(index)?.get_or_init(make))
}

/// The models, in [`generic::MODELS`]' order.
const MAKERS: [fn() -> Shape; 14] = [
    round_tree,
    oval_tree,
    conical_tree,
    columnar_tree,
    weeping_tree,
    spreading_tree,
    palm,
    shrub,
    climber,
    perennial,
    grass,
    groundcover,
    succulent,
    vegetable,
];

// ---------- the pencil the models are drawn with ----------

fn polar(r: f64, a: f64, z: f64) -> P3 {
    [r * a.cos(), r * a.sin(), z]
}

fn lerp(a: P3, b: P3, t: f64) -> P3 {
    add(a, mul(sub(b, a), t))
}

/// The way the line through `pts` runs at point `i`.
fn along(pts: &[P3], i: usize) -> P3 {
    let (Some(a), Some(b)) = (pts.get(i.saturating_sub(1)), pts.get(i + 1).or(pts.last())) else { return [0.0, 0.0, 1.0] };
    unit(sub(*b, *a))
}

/// A clump of leaves: its middle and its reach each way (below its middle, less by how flat it is).
#[derive(Clone, Copy)]
struct Ball {
    at: P3,
    r: P3,
}

impl Ball {
    fn holds(&self, p: P3) -> bool {
        let d = sub(p, self.at);
        (0..3).map(|k| (d[k] / self.r[k].max(1.0)).powi(2)).sum::<f64>() < 0.80
    }
}

struct Pencil {
    seed: u64,
    facets: Vec<([P3; 3], Paint)>,
    balls: Vec<Ball>,
    /// The clumps' facets, each with its clump: those another clump buries are left out at the end.
    clumps: Vec<(usize, [P3; 3], Paint)>,
}

impl Pencil {
    fn new(seed: u64) -> Pencil {
        Pencil { seed, facets: Vec::new(), balls: Vec::new(), clumps: Vec::new() }
    }

    /// A number between `a` and `b`, the next its seed gives (splitmix64).
    fn any(&mut self, a: f64, b: f64) -> f64 {
        self.seed = self.seed.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.seed;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        a + (b - a) * ((z ^ (z >> 31)) >> 11) as f64 / (1u64 << 53) as f64
    }

    fn tri(&mut self, paint: Paint, a: P3, b: P3, c: P3) {
        let n = cross(sub(b, a), sub(c, a));
        if dot(n, n) > 1e-3 {
            self.facets.push(([a, b, c], paint));
        }
    }

    fn quad(&mut self, paint: Paint, a: P3, b: P3, c: P3, d: P3) {
        self.tri(paint, a, b, c);
        self.tri(paint, a, c, d);
    }

    /// A tapered limb of `n` sides through `path`, each point with its radius; open at its ends, which nothing shows.
    fn limb(&mut self, paint: Paint, path: &[(P3, f64)], n: usize) {
        let pts: Vec<P3> = path.iter().map(|(p, _)| *p).collect();
        let first = along(&pts, 0);
        let mut x = if first[0].abs() < 0.8 { [1.0, 0.0, 0.0] } else { [0.0, 1.0, 0.0] };
        let mut last: Option<Vec<P3>> = None;
        for (i, &(p, r)) in path.iter().enumerate() {
            let t = along(&pts, i);
            x = unit(sub(x, mul(t, dot(x, t))));
            let y = cross(t, x);
            let ring: Vec<P3> = (0..n)
                .map(|k| {
                    let (s, c) = (TAU * k as f64 / n as f64).sin_cos();
                    add(p, add(mul(x, r * c), mul(y, r * s)))
                })
                .collect();
            if let Some(low) = &last {
                for k in 0..n {
                    self.quad(paint, low[k], low[(k + 1) % n], ring[(k + 1) % n], ring[k]);
                }
            }
            last = Some(ring);
        }
    }

    /// A trunk with a flared foot, up to `top`.
    fn trunk(&mut self, top: P3, r: f64) {
        let [x, y, h] = top;
        let path =
            [([0.0; 3], r * 1.75), ([x * 0.05, y * 0.05, h * 0.1], r * 1.05), ([x * 0.5, y * 0.4, h * 0.55], r * 0.82), (top, r * 0.66)];
        self.limb(Paint::Bark(0), &path, 6);
    }

    /// A clump of leaves about `at`, a ball of 80 facets dented by up to `rough` and `flat` of its height below: each facet in
    /// the tone of the way it looks, so a clump reads as lit from above in any light.
    fn clump(&mut self, at: P3, r: P3, rough: f64, flat: f64) {
        self.balls.push(Ball { at, r });
        let me = self.balls.len() - 1;
        let (points, faces) = ball();
        let (sin, cos) = self.any(0.0, TAU).sin_cos();
        let points: Vec<P3> = points
            .iter()
            .map(|v| {
                let k = 1.0 + self.any(-rough, rough);
                let z = if v[2] < 0.0 { v[2] * flat } else { v[2] };
                add(at, [r[0] * (v[0] * cos - v[1] * sin) * k, r[1] * (v[0] * sin + v[1] * cos) * k, r[2] * z * k])
            })
            .collect();
        for f in faces {
            let [a, b, c] = f.map(|i| points[i]);
            let up = unit(cross(sub(b, a), sub(c, a)))[2] + self.any(-0.2, 0.2);
            self.clumps.push((
                me,
                [a, b, c],
                Paint::Leaf(if up > 0.5 {
                    0
                } else if up > -0.2 {
                    1
                } else {
                    2
                }),
            ));
        }
    }

    /// A small eight-sided gem: a bud, a fruit, a flower's heart.
    fn gem(&mut self, paint: Paint, at: P3, r: f64) {
        let (top, foot) = (add(at, [0.0, 0.0, r]), add(at, [0.0, 0.0, -r]));
        for k in 0..4 {
            let [a, b] = [k, k + 1].map(|k| add(at, polar(r, TAU * f64::from(k) / 4.0, 0.0)));
            self.tri(paint, a, b, top);
            self.tri(paint, b, a, foot);
        }
    }

    /// A blade along `path`, each point with its half width, folded along its middle by `fold` of it; `across` is its width's way.
    fn blade(&mut self, [left, right]: [Paint; 2], path: &[(P3, f64)], across: P3, fold: f64) {
        let pts: Vec<P3> = path.iter().map(|(p, _)| *p).collect();
        let row: Vec<[P3; 3]> = path
            .iter()
            .enumerate()
            .map(|(i, &(p, w))| {
                let t = along(&pts, i);
                let s = unit(sub(across, mul(t, dot(across, t))));
                let lift = mul(cross(s, t), w * fold);
                [add(add(p, mul(s, w)), lift), p, add(add(p, mul(s, -w)), lift)]
            })
            .collect();
        for pair in row.windows(2) {
            let [[al, am, ar], [bl, bm, br]] = [pair[0], pair[1]];
            self.quad(left, am, al, bl, bm);
            self.quad(right, ar, am, bm, br);
        }
    }

    /// Everything drawn, buried facets left out, nothing below the ground, a unit high and a unit from its middle to its side,
    /// foliage first.
    fn done(mut self, palette: Palette) -> Shape {
        for (me, t, paint) in std::mem::take(&mut self.clumps) {
            if !self.balls.iter().enumerate().any(|(k, b)| k != me && t.iter().all(|p| b.holds(*p))) {
                self.tri(paint, t[0], t[1], t[2]);
            }
        }
        let points = || self.facets.iter().flat_map(|(t, _)| t);
        let high = points().fold(1.0, |h: f64, p| h.max(p[2]));
        let wide = points().fold(1.0, |w: f64, p| w.max(p[0].hypot(p[1])));
        let fit = |p: P3| [p[0] / wide, p[1] / wide, (p[2] / high).max(0.0)];
        let (mut facets, rest): (Vec<_>, Vec<_>) =
            self.facets.iter().map(|(t, paint)| (t.map(fit), *paint)).partition(|(_, paint)| matches!(paint, Paint::Leaf(_)));
        let leaves = facets.len();
        facets.extend(rest);
        Shape { facets, leaves, palette }
    }
}

/// A ball of 42 points and 80 facets: an icosahedron, each side split in two.
fn ball() -> (Vec<P3>, Vec<[usize; 3]>) {
    let p = (1.0 + 5f64.sqrt()) / 2.0;
    let mut points: Vec<P3> = [
        [-1.0, p, 0.0],
        [1.0, p, 0.0],
        [-1.0, -p, 0.0],
        [1.0, -p, 0.0],
        [0.0, -1.0, p],
        [0.0, 1.0, p],
        [0.0, -1.0, -p],
        [0.0, 1.0, -p],
        [p, 0.0, -1.0],
        [p, 0.0, 1.0],
        [-p, 0.0, -1.0],
        [-p, 0.0, 1.0],
    ]
    .map(unit)
    .to_vec();
    const FACES: [[usize; 3]; 20] = [
        [0, 11, 5],
        [0, 5, 1],
        [0, 1, 7],
        [0, 7, 10],
        [0, 10, 11],
        [1, 5, 9],
        [5, 11, 4],
        [11, 10, 2],
        [10, 7, 6],
        [7, 1, 8],
        [3, 9, 4],
        [3, 4, 2],
        [3, 2, 6],
        [3, 6, 8],
        [3, 8, 9],
        [4, 9, 5],
        [2, 4, 11],
        [6, 2, 10],
        [8, 6, 7],
        [9, 8, 1],
    ];
    let mut middles: HashMap<(usize, usize), usize> = HashMap::new();
    let mut middle = |a: usize, b: usize| {
        *middles.entry((a.min(b), a.max(b))).or_insert_with(|| {
            points.push(unit(add(points[a], points[b])));
            points.len() - 1
        })
    };
    let faces = FACES
        .iter()
        .flat_map(|&[a, b, c]| {
            let (x, y, z) = (middle(a, b), middle(b, c), middle(c, a));
            [[a, x, z], [b, y, x], [c, z, y], [x, y, z]]
        })
        .collect();
    (points, faces)
}

// ---------- the plants, each drawn in mm at the size of its model in `generic::MODELS` ----------

fn round_tree() -> Shape {
    let mut p = Pencil::new(3);
    let top = [180.0, -90.0, 4_000.0];
    p.trunk(top, 300.0);
    p.clump([0.0, 0.0, 6_900.0], [2_550.0, 2_550.0, 2_300.0], 0.10, 0.7);
    p.clump([250.0, -200.0, 8_500.0], [1_900.0, 1_850.0, 1_500.0], 0.11, 0.7);
    for i in 0..6 {
        let a = TAU * f64::from(i) / 6.0 + p.any(-0.2, 0.2);
        let r = p.any(1_600.0, 2_000.0);
        let at = polar(3_800.0 - r * 0.9, a, 5_600.0 + 1_150.0 * f64::from(i % 2) + p.any(-150.0, 150.0));
        if i % 2 == 0 {
            p.limb(Paint::Bark(1), &[(lerp([0.0, 0.0, 2_800.0], top, 0.6), 130.0), (at, 60.0)], 4);
        }
        p.clump(at, [r, r, r * 0.95], 0.11, 0.65);
    }
    p.done(leafy(Rgb(134, 170, 78), Rgb(103, 144, 66), Rgb(72, 108, 56)))
}

fn oval_tree() -> Shape {
    let mut p = Pencil::new(11);
    let top = [-120.0, 100.0, 4_300.0];
    p.trunk(top, 280.0);
    p.clump([0.0, 0.0, 6_700.0], [2_500.0, 2_500.0, 3_500.0], 0.10, 0.85);
    // Clumps wound up an egg, so no two sit in a row.
    let n = 8;
    for i in 0..n {
        let t = (f64::from(i) + 0.4) / f64::from(n);
        let r = (2_000.0 - 420.0 * t) * p.any(0.9, 1.1);
        let egg = (PI * (0.17 + 0.66 * t)).sin().powf(0.8);
        p.clump(
            polar((3_350.0 * egg - r * 0.86).max(0.0), f64::from(i) * GOLDEN, 12_000.0 * (0.275 + 0.55 * t)),
            [r, r, r * 1.15],
            0.13,
            0.7,
        );
    }
    p.clump([60.0, -40.0, 10_500.0], [1_650.0, 1_600.0, 1_400.0], 0.12, 0.6);
    p.done(leafy(Rgb(118, 158, 84), Rgb(86, 130, 70), Rgb(58, 98, 58)))
}

/// Skirts of drooping boughs, each hanging free of the one below: lit above, and dark in the gap under it, so its tiers read.
fn conical_tree() -> Shape {
    let mut p = Pencil::new(5);
    let high = 15_000.0;
    p.limb(Paint::Bark(1), &[([0.0; 3], 400.0), ([0.0, 0.0, 450.0], 230.0), ([0.0, 0.0, high * 0.9], 60.0)], 6);
    let tiers = 7;
    for i in 0..tiers {
        let t = f64::from(i) / f64::from(tiers - 1);
        let r = 3_000.0 * (1.0 - t).powf(0.92) + 520.0;
        let hem = high * (0.10 + 0.74 * t.powf(0.94));
        let tip = [0.0, 0.0, (hem + high * (0.215 - 0.05 * t)).min(high)];
        let points = if i < 4 { 8 } else { 6 };
        let yaw = p.any(0.0, 1.0);
        let ring: Vec<P3> = (0..2 * points)
            .map(|k| {
                let out = k % 2 == 0;
                let reach = if out { r * p.any(0.93, 1.07) } else { r * 0.66 * p.any(0.95, 1.05) };
                polar(reach, yaw + PI * f64::from(k) / f64::from(points), hem - if out { r * 0.20 } else { 0.0 })
            })
            .collect();
        let under = [0.0, 0.0, hem + (tip[2] - hem) * 0.42];
        for k in 0..ring.len() {
            let (a, b) = (ring[k], ring[(k + 1) % ring.len()]);
            // The two sides of a bough: one to the light, one away from it.
            p.tri(Paint::Leaf(k % 2), tip, a, b);
            p.tri(Paint::Leaf(2), under, b, a);
        }
    }
    p.done(Palette { leaf: [Rgb(104, 150, 104), Rgb(66, 114, 82), Rgb(30, 62, 50)], bark: WOOD, flower: PINK })
}

/// A tuft of a cypress: a spindle from `foot` to `tip`, widest a third of the way up.
fn tuft(p: &mut Pencil, foot: P3, tip: P3, w: f64, n: i32) {
    let mid = lerp(foot, tip, 0.32);
    let yaw = p.any(0.0, TAU);
    let out = unit([mid[0], mid[1], 0.0]);
    let ring: Vec<P3> =
        (0..n).map(|k| add(mid, polar(w * p.any(0.9, 1.1), yaw + TAU * f64::from(k) / f64::from(n), p.any(-0.25, 0.25) * w))).collect();
    for k in 0..ring.len() {
        let (a, b) = (ring[k], ring[(k + 1) % ring.len()]);
        let faces_out = dot(unit([a[0] + b[0] - 2.0 * mid[0], a[1] + b[1] - 2.0 * mid[1], 0.0]), out) > 0.5;
        p.tri(Paint::Leaf(usize::from(!faces_out)), a, b, tip);
        p.tri(Paint::Leaf(if faces_out { 1 } else { 2 }), b, a, foot);
    }
}

fn columnar_tree() -> Shape {
    let mut p = Pencil::new(8);
    let high = 12_000.0;
    p.limb(Paint::Bark(1), &[([0.0; 3], 290.0), ([0.0, 0.0, 360.0], 200.0), ([0.0, 0.0, 1_700.0], 170.0)], 6);
    tuft(&mut p, [0.0, 0.0, 480.0], [0.0, 0.0, high], 780.0, 7);
    let n = 46;
    for i in 0..n {
        let t = f64::from(i) / f64::from(n - 1);
        let a = f64::from(i) * GOLDEN;
        let r = 1_000.0 * (PI * (0.34 + 0.60 * t)).sin().powf(0.8);
        let z = high * (0.035 + 0.73 * t.powf(1.05)) + p.any(-150.0, 150.0);
        let long = high * (0.27 - 0.07 * t) * p.any(0.85, 1.15);
        let lean = p.any(-0.08, 0.08);
        tuft(&mut p, polar(r * 0.62, a, z), polar(r * 0.90, a + lean, (z + long).min(high * 0.985)), 520.0 - 230.0 * t, 4);
    }
    p.done(leafy(Rgb(82, 120, 76), Rgb(58, 96, 64), Rgb(40, 72, 52)))
}

/// No crown but its hanging branches: each limb arches to a height of its own, and strands fall from it.
fn weeping_tree() -> Shape {
    let mut p = Pencil::new(21);
    let high = 9_000.0;
    let top = [260.0, 120.0, high * 0.40];
    p.trunk(top, 350.0);
    let mut limbs = vec![(0.4, 500.0, 0.965)];
    for i in 0..5 {
        limbs.push((TAU * f64::from(i) / 5.0 + p.any(0.0, 0.4), p.any(1_300.0, 1_750.0), p.any(0.86, 0.93)));
    }
    for i in 0..7 {
        limbs.push((TAU * (f64::from(i) + 0.5) / 7.0 + p.any(-0.16, 0.16), p.any(2_350.0, 3_050.0), p.any(0.66, 0.80)));
    }
    let mut n = 0;
    for (j, &(a, r, z)) in limbs.iter().enumerate() {
        let (bend, end) = (polar(r * 0.6, a, high * z), polar(r, a, high * (z - 0.035)));
        p.limb(Paint::Bark(1), &[(top, 150.0), (bend, 70.0), (end, 28.0)], 3);
        let strands: &[(f64, f64)] = if j == 0 {
            &[(0.0, 0.0), (0.25, 2.4), (0.5, 4.8), (0.75, 0.9), (1.0, 3.3)]
        } else {
            &[(0.15, 1.1), (0.6, -0.7), (0.85, 0.75), (1.0, 0.0)]
        };
        for (k, &(on, turn)) in strands.iter().enumerate() {
            let q = lerp(bend, end, on);
            let b = a + turn + p.any(-0.12, 0.12);
            let o = polar(p.any(0.85, 1.15), b, 0.0);
            // The outer limbs' nearly reach the ground, the inner ones' stop higher.
            let low = high
                * match (j > 5, k % 2 == 0) {
                    (true, true) => p.any(0.05, 0.18),
                    (true, false) => p.any(0.18, 0.34),
                    _ => p.any(0.30, 0.48),
                };
            let w = p.any(330.0, 430.0);
            let crest = add(add(q, mul(o, 330.0)), [0.0, 0.0, p.any(90.0, 210.0)]);
            let fall = add(add(q, mul(o, 800.0)), [0.0, 0.0, -650.0]);
            let foot = add(q, mul(o, 960.0));
            let foot = [foot[0], foot[1], low.min(fall[2] - 1_200.0)];
            let path = [(add(q, mul(o, -130.0)), w * 0.5), (crest, w), (lerp(fall, foot, 0.15), w), (foot, 0.0)];
            n += 1;
            p.blade([Paint::Leaf(n % 2), Paint::Leaf(1 + n % 2)], &path, polar(1.0, b + PI / 2.0, 0.0), -0.55);
        }
    }
    p.done(Palette {
        leaf: [Rgb(166, 184, 92), Rgb(136, 160, 78), Rgb(100, 128, 64)],
        bark: [Rgb(104, 92, 74), Rgb(86, 76, 62)],
        flower: PINK,
    })
}

fn spreading_tree() -> Shape {
    let mut p = Pencil::new(14);
    let fork = [150.0, -100.0, 2_700.0];
    p.limb(Paint::Bark(0), &[([0.0; 3], 520.0), ([20.0, 0.0, 450.0], 340.0), ([-60.0, 40.0, 1_550.0], 280.0), (fork, 260.0)], 6);
    let pads = [
        ([-3_000.0, -1_100.0, 6_000.0], 2_650.0),
        ([2_750.0, 1_500.0, 6_500.0], 2_850.0),
        ([900.0, -3_000.0, 6_900.0], 2_450.0),
        ([-1_400.0, 2_900.0, 7_050.0], 2_450.0),
        ([250.0, 100.0, 7_900.0], 2_750.0),
    ];
    for (c, r) in pads {
        let mid = lerp(fork, c, 0.5);
        p.limb(Paint::Bark(1), &[(fork, 190.0), ([mid[0] * 0.8, mid[1] * 0.8, mid[2] + 180.0], 130.0), (c, 70.0)], 4);
        p.clump(c, [r, r * 0.92, 900.0], 0.13, 0.42);
        // A smaller cushion riding on it, so it is no lens.
        let (a, k) = (p.any(0.0, TAU), p.any(0.46, 0.58));
        p.clump(add(c, polar(r * 0.36, a, 420.0)), [r * k, r * k, r * k * 0.6], 0.13, 0.5);
    }
    p.done(Palette {
        leaf: [Rgb(110, 146, 70), Rgb(80, 118, 62), Rgb(54, 88, 52)],
        bark: [Rgb(146, 98, 70), Rgb(112, 76, 56)],
        flower: PINK,
    })
}

fn palm() -> Shape {
    let mut p = Pencil::new(9);
    let rings = 9;
    let on = |i: i32| {
        let t = f64::from(i) / f64::from(rings);
        let bow = (PI * t).sin();
        ([420.0 * t * t - 300.0 * bow, 160.0 * bow, 8_800.0 * t], 170.0 * (1.0 - 0.35 * t))
    };
    // Each ring of old leaf bases, a cup wider at its top.
    for i in 0..rings {
        let ((a, ra), (b, rb)) = (on(i), on(i + 1));
        p.limb(Paint::Bark(usize::from(i % 2 == 0)), &[(a, if i == 0 { 280.0 } else { ra * 0.86 }), (b, rb * 1.16)], 6);
    }
    let crown = add(on(rings).0, [0.0, 0.0, 60.0]);
    for i in 0..4 {
        p.gem(Paint::Own(Rgb(128, 92, 58)), add(crown, polar(230.0, TAU * f64::from(i) / 4.0 + 0.4, -200.0)), 150.0);
    }
    for (row, (n, up, long)) in [(7, 0.10, 3_000.0), (6, 0.75, 3_000.0), (4, 1.5, 2_300.0)].into_iter().enumerate() {
        for i in 0..n {
            let a = TAU * (f64::from(i) + 0.5 * (row % 2) as f64) / f64::from(n) + p.any(-0.12, 0.12);
            let l = long * p.any(0.92, 1.06);
            // A leaf of a few leaflets a side: in and out along it.
            let widths = [60.0, 430.0, 280.0, 520.0, 300.0, 440.0, 0.0];
            let path: Vec<(P3, f64)> = widths
                .iter()
                .enumerate()
                .map(|(k, w)| {
                    let s = k as f64 / (widths.len() - 1) as f64;
                    let at = polar(
                        l * (s * (1.0 - 0.12 * up) - 0.10 * s * s),
                        a,
                        60.0 * row as f64 + l * (up * 0.62 * s - (0.55 + 0.30 * up) * s * s),
                    );
                    (add(crown, at), *w)
                })
                .collect();
            let light = (i as usize + row) % 2;
            p.blade([Paint::Leaf(light), Paint::Leaf(light + 1)], &path, polar(1.0, a + PI / 2.0, 0.0), -0.45);
        }
    }
    p.done(Palette {
        leaf: [Rgb(122, 162, 74), Rgb(92, 138, 66), Rgb(64, 104, 54)],
        bark: [Rgb(150, 126, 98), Rgb(122, 100, 78)],
        flower: PINK,
    })
}

fn shrub() -> Shape {
    let mut p = Pencil::new(4);
    for i in 0..4 {
        let a = TAU * f64::from(i) / 4.0 + 0.3;
        p.limb(Paint::Bark(0), &[(polar(90.0, a, 0.0), 36.0), (polar(330.0, a, 480.0), 20.0)], 4);
    }
    let mut clumps = vec![([20.0, -20.0, 1_000.0], 600.0), ([-240.0, 200.0, 1_230.0], 430.0), ([270.0, -140.0, 1_170.0], 440.0)];
    for i in 0..5 {
        let r = p.any(390.0, 470.0);
        clumps.push((polar(p.any(450.0, 510.0), TAU * f64::from(i) / 5.0 + p.any(-0.2, 0.2), p.any(470.0, 660.0)), r));
    }
    for &(at, r) in &clumps {
        p.clump(at, [r, r, r * 1.03], 0.13, 0.88);
    }
    // Its flowers in sprays of three, half sunk in the leaves.
    for &(at, r) in clumps.iter().skip(1) {
        let a = at[1].atan2(at[0]) + p.any(-0.5, 0.5);
        let up = p.any(0.5, 1.1);
        for (k, (side, lift)) in [(-0.29, 0.0), (0.31, 0.02), (0.03, 0.36)].into_iter().enumerate() {
            let (s, c) = (up + lift).sin_cos();
            let size = p.any(70.0, 90.0);
            p.gem(Paint::Flower(usize::from(k == 2)), add(at, polar(r * 0.95 * c, a + side, r * 0.98 * s)), size);
        }
    }
    p.done(leafy(Rgb(120, 160, 88), Rgb(90, 134, 74), Rgb(62, 100, 60)))
}

/// A climber on its trellis, flat as one trained on a wall is: it stands along its own x axis, so turning it stands it to a
/// wall, a fence or the open.
/// The climber's leaves' colours, light, middle and dark.
const CLIMBER: [Rgb; 3] = [Rgb(112, 156, 80), Rgb(82, 128, 66), Rgb(56, 96, 54)];

/// A leaf of the climber: a kite folded along its middle from its stalk `at` to its `tip`, its two sides `side` out from the
/// middle and lifted by `lift`.
fn leaf(at: P3, tip: P3, side: P3, lift: P3) -> [[P3; 3]; 2] {
    let mid = add(lerp(at, tip, 0.35), lift);
    [[at, sub(mid, side), tip], [at, tip, add(mid, side)]]
}

/// The climber's leaves a creeper grows ([`crate::site::creeper`]): how broad each is to the climber's own, and how far aside
/// its tip points.
pub(crate) const LEAVES: [(f64, f64); 4] = [(1.0, 0.0), (0.8, 0.4), (1.2, -0.25), (0.95, -0.45)];

/// Leaf `kind` of [`LEAVES`], `long` mm from its stalk `at` to its tip, which is `way` from it, its sides along `side`: unit
/// vectors, square to each other, that say the leaf's plane.
pub(crate) fn leaf_on(at: P3, way: P3, side: P3, long: f64, kind: usize) -> [[P3; 3]; 2] {
    let (broad, aside) = LEAVES[kind % LEAVES.len()];
    // As the climber's, whose size is what its length is 1.55 of.
    let size = long / 1.55;
    let tip = add(at, add(mul(way, long), mul(side, aside * size)));
    let lift = add(mul(cross(way, side), size * 40.0 / 150.0), mul(way, size * 0.25));
    leaf(at, tip, mul(side, size * 0.55 * broad), lift)
}

/// The climber's three tones of leaf in material `foliage`'s colour, or its own while that is the starter one.
pub(crate) fn leaf_tones(m: &Model, foliage: Option<&str>) -> [Rgb; 3] {
    let own = foliage.and_then(|n| m.materials.get(n)).map(|x| x.color).filter(|c| *c != generic::FOLIAGE_COLOR);
    own.map_or(CLIMBER, |[r, g, b]| tones(Rgb(r, g, b)))
}

fn climber() -> Shape {
    let mut p = Pencil::new(6);
    let wood = Paint::Own(Rgb(158, 128, 94));
    for x in [-480.0, 0.0, 480.0] {
        p.limb(wood, &[([x * 0.8, 0.0, 0.0], 20.0), ([x, 0.0, 2_900.0], 20.0)], 4);
    }
    for z in [450.0, 1_150.0, 1_850.0, 2_550.0] {
        p.limb(wood, &[([-560.0, 0.0, z], 14.0), ([560.0, 0.0, z], 14.0)], 4);
    }
    // Two stems winding up it.
    for s in [-1.0, 1.0] {
        let path: Vec<(P3, f64)> = (0..6)
            .map(|i| {
                let t = f64::from(i) / 5.0;
                ([s * (60.0 + 230.0 * (t * 5.2).sin().abs()), 34.0 * s, 1_500.0 * t], 26.0 - 12.0 * t)
            })
            .collect();
        p.limb(Paint::Bark(0), &path, 3);
    }
    // Leaves over a thin dark mass, in ragged columns: the wood shows under them, at the edges and between.
    for (x, z, wide, high) in [(-215.0, 1_500.0, 250.0, 900.0), (235.0, 1_750.0, 230.0, 820.0), (0.0, 2_350.0, 340.0, 480.0)] {
        p.clump([x, 0.0, z], [wide, 60.0, high], 0.10, 1.0);
    }
    for i in 0..86 {
        let front = if i % 2 == 0 { 1.0 } else { -1.0 };
        let t = (f64::from(i) + 0.5) / 86.0;
        // Narrower at its foot and at its top.
        let reach = 500.0 * (PI * (0.16 + 0.74 * t)).sin().powf(0.6);
        let at = [reach * evenly(i), front * p.any(70.0, 120.0), 760.0 + 2_140.0 * t];
        let size = p.any(125.0, 175.0);
        let tip = add(at, [p.any(-70.0, 70.0), front * 60.0, -size * 1.55]);
        let light = usize::from(i % 3 == 0);
        for (k, [a, b, d]) in leaf(at, tip, [size * 0.55, 0.0, 0.0], [0.0, front * 40.0, -size * 0.25]).into_iter().enumerate() {
            p.tri(Paint::Leaf(1 + k - light), a, b, d);
        }
    }
    for i in 0..9 {
        let front = if i % 2 == 0 { 1.0 } else { -1.0 };
        let at = [400.0 * evenly(i + 3), front * 185.0, 900.0 + 1_850.0 * (f64::from(i) + 0.5) / 9.0];
        star(&mut p, Paint::Flower(0), at, [[1.0, 0.0, 0.0], [0.0, 0.25 * front, 1.0]], 92.0);
        p.gem(Paint::Own(Rgb(236, 186, 76)), add(at, [0.0, front * 12.0, 0.0]), 22.0);
    }
    p.done(Palette { leaf: CLIMBER, bark: WOOD, flower: [Rgb(244, 240, 226), Rgb(222, 214, 196)] })
}

/// The `i`th of places spread evenly from -1 to 1, however many there are, no two near each other.
fn evenly(i: i32) -> f64 {
    2.0 * (f64::from(i) * 0.618_033_988_749_895).fract() - 1.0
}

/// A flower of five petals about `at`, in the plane of `axes`.
fn star(p: &mut Pencil, paint: Paint, at: P3, axes: [P3; 2], r: f64) {
    let on = |k: i32| {
        let (s, c) = (PI * f64::from(k) / 5.0).sin_cos();
        let r = if k % 2 == 0 { r } else { r * 0.45 };
        add(at, add(mul(axes[0], r * c), mul(axes[1], r * s)))
    };
    for k in 0..10 {
        p.tri(paint, at, on(k), on(k + 1));
    }
}

fn perennial() -> Shape {
    let mut p = Pencil::new(12);
    for i in 0..13 {
        let a = f64::from(i) * GOLDEN;
        let (l, h) = (p.any(230.0, 310.0), p.any(120.0, 250.0));
        let path = [
            (polar(20.0, a, 0.0), 10.0),
            (polar(l * 0.45, a, h * 0.95), 48.0),
            (polar(l * 0.8, a, h), 40.0),
            (polar(l * 1.05, a, h * 0.62), 0.0),
        ];
        let light = i as usize % 2;
        p.blade([Paint::Leaf(light), Paint::Leaf(light + 1)], &path, polar(1.0, a + PI / 2.0, 0.0), 0.35);
    }
    for i in 0..7 {
        let a = f64::from(i) * GOLDEN + 0.4;
        let r = 40.0 + 150.0 * (f64::from(i) / 7.0).sqrt();
        let top = polar(r * 1.35, a, 640.0 - 35.0 * f64::from(i) + p.any(-20.0, 10.0));
        p.limb(Paint::Leaf(2), &[(polar(r * 0.25, a, 0.0), 9.0), (polar(r * 0.62, a, 315.0), 8.0), (top, 7.0)], 3);
        p.gem(Paint::Own(Rgb(132, 84, 52)), top, 33.0);
        for k in 0..8 {
            let b = TAU * f64::from(k) / 8.0;
            let (q, e) = (add(top, polar(24.0, b, 0.0)), add(top, polar(98.0, b, -16.0)));
            let side = polar(27.0, b + PI / 2.0, 0.0);
            let m = lerp(q, e, 0.6);
            p.tri(Paint::Flower(usize::from(i % 3 == 0)), q, sub(m, side), e);
            p.tri(Paint::Flower(usize::from(i % 3 == 0)), q, e, add(m, side));
        }
    }
    p.done(Palette {
        leaf: [Rgb(134, 170, 94), Rgb(104, 146, 80), Rgb(76, 114, 64)],
        bark: WOOD,
        flower: [Rgb(142, 110, 186), Rgb(222, 132, 158)],
    })
}

/// A fountain of blades, each an arc that starts near upright and bends over, the outer ones further.
fn grass() -> Shape {
    let mut p = Pencil::new(17);
    let high = 900.0;
    let blades = 34;
    for i in 0..blades {
        let t = ((f64::from(i) + 0.5) / f64::from(blades)).powf(0.75);
        let a = f64::from(i) * GOLDEN + p.any(-0.1, 0.1);
        let long = high * (0.84 - 0.02 * t) * p.any(0.90, 1.08);
        let w = 18.0 + 8.0 * t;
        let mut q = polar(10.0 + 52.0 * t, a, 0.0);
        let mut path = vec![(q, 9.0)];
        for (k, share) in [1.0, 1.1, 0.8, 0.0].into_iter().enumerate() {
            let bend = 0.05 + 0.30 * t + (0.12 + 2.05 * t) * ((k as f64 + 0.5) / 4.0).powf(1.7);
            q = add(q, polar(long / 4.0 * bend.sin(), a, long / 4.0 * bend.cos()));
            path.push((q, w * share));
        }
        let light = usize::from(i % 3 != 0);
        p.blade([Paint::Leaf(light), Paint::Leaf(light + 1)], &path, polar(1.0, a + PI / 2.0, 0.0), 0.4);
    }
    for i in 0..6 {
        let a = f64::from(i) * GOLDEN + 1.0;
        let r = 60.0 + 120.0 * (f64::from(i) / 6.0).sqrt();
        let (b, e) = (polar(r, a, high * 0.74), polar(r * 1.75, a, high * (1.0 - 0.035 * f64::from(i))));
        p.limb(Paint::Leaf(1), &[(polar(20.0, a, 0.0), 7.0), (polar(r * 0.5, a, high * 0.4), 6.0), (b, 6.0)], 3);
        let plume = if i % 2 == 0 { Rgb(200, 174, 130) } else { Rgb(226, 206, 164) };
        p.limb(Paint::Own(plume), &[(b, 6.0), (lerp(b, e, 0.4), 30.0), (e, 0.0)], 5);
    }
    p.done(leafy(Rgb(178, 184, 104), Rgb(144, 160, 84), Rgb(110, 130, 68)))
}

/// Rosettes of leaves out of the soil, each leaf up and over, flowers among them.
fn groundcover() -> Shape {
    let mut p = Pencil::new(19);
    let n = 22;
    for i in 0..n {
        let t = (f64::from(i) + 0.3) / f64::from(n);
        let a = f64::from(i) * GOLDEN;
        let c = polar(345.0 * t.sqrt(), a, 0.0);
        let (long, up) = (p.any(112.0, 146.0), p.any(74.0, 104.0) * (1.0 - 0.38 * t));
        for k in 0..5 {
            let b = a + TAU * f64::from(k) / 5.0 + p.any(-0.18, 0.18);
            let side = polar(long * p.any(0.30, 0.37), b + PI / 2.0, 0.0);
            let (m, e) = (add(c, polar(long * 0.5, b, up)), add(c, polar(long * 1.05, b, up * 0.45)));
            let (left, right) = (add(sub(m, side), [0.0, 0.0, -10.0]), add(add(m, side), [0.0, 0.0, -10.0]));
            let light = (i + k) as usize % 2;
            p.tri(Paint::Leaf(light), c, left, m);
            p.tri(Paint::Leaf(light), m, left, e);
            p.tri(Paint::Leaf(light + 1), c, m, right);
            p.tri(Paint::Leaf(light + 1), m, e, right);
        }
    }
    for i in 0..8 {
        let t = (f64::from(i) + 0.4) / 8.0;
        let (r, a) = (320.0 * t.sqrt(), f64::from(i) * GOLDEN + 1.9);
        let c = polar(r, a, p.any(140.0, 172.0) * (1.0 - 0.22 * t));
        p.limb(Paint::Leaf(2), &[(polar(r * 0.96, a, 0.0), 5.0), (c, 4.0)], 3);
        star(&mut p, Paint::Flower(usize::from(i % 4 == 0)), c, [[1.0, 0.0, 0.1], [0.0, 1.0, 0.1]], 50.0);
        p.gem(Paint::Own(Rgb(236, 186, 76)), add(c, [0.0, 0.0, 6.0]), 13.0);
    }
    p.done(Palette {
        leaf: [Rgb(128, 164, 92), Rgb(98, 138, 76), Rgb(70, 106, 62)],
        bark: WOOD,
        flower: [Rgb(244, 240, 226), Rgb(222, 132, 158)],
    })
}

/// An agave: thick leaves wound up it, each a wedge with a spine at its end.
fn succulent() -> Shape {
    let mut p = Pencil::new(2);
    let n = 26;
    for i in 0..n {
        let t = f64::from(i) / f64::from(n - 1);
        let a = f64::from(i) * GOLDEN;
        let rise = 0.18 + 1.22 * t.powf(1.1);
        let long = 325.0 + 21.0 * t;
        let w = 62.0 * (1.0 - 0.35 * t);
        let base = polar(35.0 * (1.0 - t), a, 25.0 + 70.0 * t);
        let at = |s: f64, bend: f64| {
            let (sin, cos) = (rise + bend * s).sin_cos();
            add(base, polar(long * s * cos, a, long * s * sin))
        };
        let across = polar(1.0, a + PI / 2.0, 0.0);
        let (end, tip) = (at(0.88, 0.17), at(1.0, 0.22));
        let light = i as usize % 2;
        p.blade(
            [Paint::Leaf(light), Paint::Leaf(light)],
            &[(base, w * 0.6), (at(0.4, 0.05), w), (at(0.75, 0.12), w * 0.72), (end, w * 0.36)],
            across,
            0.35,
        );
        // Its keel, below: the leaf's back, seen from the side and from under it.
        let keel = add(at(0.4, 0.05), [0.0, 0.0, -30.0]);
        for side in [w, -w] {
            let rim = add(at(0.4, 0.05), add(mul(across, side), [0.0, 0.0, w * 0.35]));
            p.tri(Paint::Leaf(2), base, rim, keel);
            p.tri(Paint::Leaf(2), keel, rim, end);
        }
        let spine = Paint::Own(Rgb(170, 110, 96));
        p.blade([spine, spine], &[(end, w * 0.36), (tip, 0.0)], across, 0.35);
    }
    p.done(leafy(Rgb(150, 182, 160), Rgb(118, 156, 138), Rgb(86, 124, 112)))
}

/// Swiss chard: broad crimped leaves on bright stems.
fn vegetable() -> Shape {
    let mut p = Pencil::new(10);
    let n = 13;
    for i in 0..n {
        let t = (f64::from(i) + 0.5) / f64::from(n);
        let a = f64::from(i) * GOLDEN;
        let long = 500.0 * (1.02 - 0.16 * t) * p.any(0.95, 1.05);
        let mut path = vec![polar(8.0 + 26.0 * t, a, 0.0)];
        let mut q = path[0];
        for k in 0..6 {
            let bend = 0.04 + 0.42 * t + (0.10 + 1.25 * t) * ((f64::from(k) + 0.5) / 6.0).powi(2);
            q = add(q, polar(long / 6.0 * bend.sin(), a, long / 6.0 * bend.cos()));
            path.push(q);
        }
        let stem = Paint::Own([Rgb(190, 60, 72), Rgb(232, 178, 70), Rgb(190, 60, 72), Rgb(226, 120, 140)][i as usize % 4]);
        p.limb(stem, &[(path[0], 13.0), (path[2], 10.0), (path[4], 6.0)], 3);
        let w = p.any(66.0, 82.0) * (1.0 - 0.10 * t);
        let leaf: Vec<(P3, f64)> = path.iter().skip(2).zip([0.0, 0.92, 1.05, 0.86, 0.0]).map(|(q, k)| (*q, w * k)).collect();
        let outer = usize::from(t >= 0.45);
        p.blade([Paint::Leaf(outer), Paint::Leaf(outer + 1)], &leaf, polar(1.0, a + PI / 2.0, 0.0), 0.28);
    }
    p.done(leafy(Rgb(142, 182, 92), Rgb(104, 150, 76), Rgb(74, 118, 64)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_model_is_a_few_hundred_facets_a_unit_high_and_wide_on_the_ground() {
        for (i, model) in generic::MODELS.iter().enumerate() {
            let s = shape(i).unwrap();
            println!("{:16} {}", model.name, s.facets.len());
            assert!((100..=800).contains(&s.facets.len()), "{}: {} facets", model.name, s.facets.len());
            assert!(s.leaves > 0 && s.leaves <= s.facets.len(), "{}", model.name);
            let points: Vec<P3> = s.facets.iter().flat_map(|(t, _)| *t).collect();
            assert!(points.iter().flatten().all(|x| x.is_finite()), "{}", model.name);
            let high = points.iter().fold(0.0, |h: f64, p| h.max(p[2]));
            let wide = points.iter().fold(0.0, |w: f64, p| w.max(p[0].hypot(p[1])));
            let low = points.iter().fold(1.0, |l: f64, p| l.min(p[2]));
            assert!(
                (high - 1.0).abs() < 1e-9 && (wide - 1.0).abs() < 1e-9 && (0.0..0.05).contains(&low),
                "{}: {high} {wide} {low}",
                model.name
            );
        }
        assert!(shape(14).is_none());
    }

    #[test]
    fn a_material_s_colour_gives_its_three_tones_light_to_dark() {
        let [light, mid, dark] = tones(Rgb(90, 120, 70));
        let sum = |c: Rgb| u32::from(c.0) + u32::from(c.1) + u32::from(c.2);
        assert_eq!(mid, Rgb(90, 120, 70));
        assert!(sum(light) > sum(mid) + 30 && sum(mid) > sum(dark) + 30);
    }
}
