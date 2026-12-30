//! A toposurface: a terrain surface brought in from other software and kept for compatibility
//! ([the site](../../../../docs/areas/site.md#toposurfaces)). It has no thickness, and its triangles are kept exactly as
//! the other program made them, so what comes in goes out again unchanged. It is shown in views, read by spot
//! elevations, exported, and turned into a toposolid when the design needs ground to work with. It is not a modelling
//! tool: there is no shape editing and no sketch; the ground is edited as a toposolid.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::commands::{absent, bad, element_id, hundredth, level_param, num, only, points, ring, string, type_param};
use crate::engine::Session;
use crate::geom::{self, P2};
use crate::model::{Element, Id, MAX_COORD, MAX_TEXT, MAX_TOPO_POINTS, Model, Shape, ShapePoint, TOL, Toposolid};
use crate::site::topo::Piece;
use crate::walls::Plane;

/// The most corners a toposurface holds, and the most breaklines.
pub const MAX_TIN_POINTS: usize = 500_000;
pub const MAX_BREAKLINES: usize = 20_000;
/// Past this many points a file holds them packed: little-endian numbers, deflated, in base64.
pub const PACKED_OVER: usize = 10_000;
/// The most corners the outline of a toposolid made from one has: past it, the outline is straightened.
pub const MAX_OUTLINE: usize = 2_000;
/// What a command that edits ground says of a toposurface.
pub const KEPT: &str = "A toposurface is kept as imported: Create Toposolid from it to edit the ground";

/// A terrain surface imported from other software: its corners in the project's coordinates and its triangles as that
/// program made them.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "File", into = "File")]
pub struct Toposurface {
    pub name: String,
    /// Corners in the project's coordinates: x and y in plan, z the height, mm.
    pub points: Vec<[f64; 3]>,
    /// Triangles as places in `points`, in the order and the turn the other program gave them.
    pub triangles: Vec<[u32; 3]>,
    /// Breaklines kept for export, each a run of places in `points`.
    pub breaklines: Vec<Vec<u32>>,
    /// Where it came from: `landxml:<surface name>`, `ifc`, `points`, `las`, `tiles`.
    pub source: String,
    /// The material it is shown in, one of the project's by name; none, the ground's own grey.
    pub material: String,
    /// The mm between the contour lines plans draw, counted from the project's zero; 0 for none.
    pub interval: f64,
    /// Smooth Shading in the 3D view, as a toposolid's.
    pub smooth: bool,
    pub params: BTreeMap<String, Value>,
}

/// Numbers in a file: a list, or past [`PACKED_OVER`] points their bytes deflated in base64.
#[derive(Clone, Serialize, Deserialize)]
#[serde(untagged)]
enum Numbers<T> {
    Plain(Vec<T>),
    Packed(String),
}

/// How a toposurface goes in a file.
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    #[serde(default)]
    name: String,
    points: Numbers<[f64; 3]>,
    triangles: Numbers<[u32; 3]>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    breaklines: Vec<Vec<u32>>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    source: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    material: String,
    #[serde(default = "interval")]
    interval: f64,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    smooth: bool,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    params: BTreeMap<String, Value>,
}

fn interval() -> f64 {
    1000.0
}

impl From<Toposurface> for File {
    fn from(t: Toposurface) -> File {
        let packed = t.points.len() > PACKED_OVER;
        let pack = |bytes: Vec<u8>| crate::commands::base64(&crate::cloud::deflate(&bytes));
        File {
            points: if packed {
                Numbers::Packed(pack(t.points.iter().flatten().flat_map(|v| v.to_le_bytes()).collect()))
            } else {
                Numbers::Plain(t.points)
            },
            triangles: if packed {
                Numbers::Packed(pack(t.triangles.iter().flatten().flat_map(|v| v.to_le_bytes()).collect()))
            } else {
                Numbers::Plain(t.triangles)
            },
            name: t.name,
            breaklines: t.breaklines,
            source: t.source,
            material: t.material,
            interval: t.interval,
            smooth: t.smooth,
            params: t.params,
        }
    }
}

impl TryFrom<File> for Toposurface {
    type Error = String;

    fn try_from(f: File) -> Result<Toposurface, String> {
        let what = "a toposurface";
        let points = match f.points {
            Numbers::Plain(p) => p,
            Numbers::Packed(text) => {
                let bytes = crate::cloud::inflate_of(what, &text, MAX_TIN_POINTS * 24)?;
                if bytes.len() % 24 != 0 {
                    return Err("a toposurface's points are cut short".into());
                }
                let number = |c: &[u8; 24], at: usize| {
                    let mut word = [0u8; 8];
                    word.copy_from_slice(&c[at..at + 8]);
                    f64::from_le_bytes(word)
                };
                bytes.as_chunks::<24>().0.iter().map(|c| [number(c, 0), number(c, 8), number(c, 16)]).collect()
            }
        };
        let triangles = match f.triangles {
            Numbers::Plain(t) => t,
            Numbers::Packed(text) => {
                let bytes = crate::cloud::inflate_of(what, &text, 2 * MAX_TIN_POINTS * 12)?;
                if bytes.len() % 12 != 0 {
                    return Err("a toposurface's triangles are cut short".into());
                }
                let place = |c: &[u8; 12], at: usize| u32::from_le_bytes([c[at], c[at + 1], c[at + 2], c[at + 3]]);
                bytes.as_chunks::<12>().0.iter().map(|c| [place(c, 0), place(c, 4), place(c, 8)]).collect()
            }
        };
        if points.len() > MAX_TIN_POINTS || triangles.len() > 2 * MAX_TIN_POINTS {
            return Err(format!("a toposurface has at most {MAX_TIN_POINTS} points"));
        }
        Ok(Toposurface {
            name: f.name,
            points,
            triangles,
            breaklines: f.breaklines,
            source: f.source,
            material: f.material,
            interval: f.interval,
            smooth: f.smooth,
            params: f.params,
        })
    }
}

impl Toposurface {
    /// The height of its lowest corner, mm; none without corners.
    pub fn lowest(&self) -> Option<f64> {
        self.points.iter().map(|p| p[2]).min_by(f64::total_cmp)
    }

    /// All of it but its points, triangles and breaklines: what a reply tells of it.
    pub(crate) fn clone_light(&self) -> Toposurface {
        Toposurface {
            name: self.name.clone(),
            source: self.source.clone(),
            material: self.material.clone(),
            interval: self.interval,
            smooth: self.smooth,
            params: self.params.clone(),
            ..Default::default()
        }
    }

    /// Corner `i` in plan.
    fn at(&self, i: u32) -> Option<P2> {
        self.points.get(i as usize).map(|p| P2(p[0], p[1]))
    }

    /// Triangle `t`'s corners in space, counter-clockwise from above whichever way it was given.
    fn corners(&self, t: &[u32; 3]) -> Option<[[f64; 3]; 3]> {
        let [a, b, c] = [*self.points.get(t[0] as usize)?, *self.points.get(t[1] as usize)?, *self.points.get(t[2] as usize)?];
        let up = (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
        Some(if up < 0.0 { [a, c, b] } else { [a, b, c] })
    }

    /// Its triangles in space, each counter-clockwise from above.
    pub fn mesh(&self) -> Vec<[[f64; 3]; 3]> {
        self.triangles.iter().filter_map(|t| self.corners(t)).collect()
    }

    /// Its triangles as pieces of a top: each a ring in plan, counter-clockwise, under its plane. One standing on edge
    /// gives none.
    pub fn pieces(&self) -> Vec<Piece> {
        self.mesh().iter().filter_map(|tri| Some((tri.iter().map(|p| P2(p[0], p[1])).collect::<Vec<P2>>(), Plane::of(tri)?))).collect()
    }

    /// The loops of the edges only one triangle has, each as places in `points`: its outline counter-clockwise, and the
    /// edge of any hole in it clockwise.
    fn loops(&self) -> Vec<Vec<u32>> {
        // Each triangle's edges run counter-clockwise: one whose reverse no triangle has is on the edge of the surface.
        let mut edges: BTreeSet<(u32, u32)> = BTreeSet::new();
        for t in &self.triangles {
            let Some(tri) = self.corners(t) else { continue };
            let turned = tri[1] != self.points.get(t[1] as usize).copied().unwrap_or(tri[1]);
            let [a, b, c] = if turned { [t[0], t[2], t[1]] } else { *t };
            edges.extend([(a, b), (b, c), (c, a)]);
        }
        let mut next: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
        for &(a, b) in edges.iter().filter(|(a, b)| !edges.contains(&(*b, *a))) {
            next.entry(a).or_default().push(b);
        }
        let mut loops = Vec::new();
        while let Some((&start, _)) = next.iter().find(|(_, v)| !v.is_empty()) {
            let mut ring = vec![start];
            let mut here = start;
            while let Some(to) = next.get_mut(&here).and_then(Vec::pop) {
                if to == start {
                    loops.push(std::mem::take(&mut ring));
                    break;
                }
                ring.push(to);
                here = to;
            }
        }
        loops
    }

    /// Its outline in plan, counter-clockwise (the widest loop of its edges), and the edges of the holes in it. None where
    /// its edges close no loop.
    pub fn outline(&self) -> Option<(Vec<P2>, Vec<Vec<P2>>)> {
        let mut rings: Vec<Vec<P2>> =
            self.loops().iter().map(|l| l.iter().filter_map(|k| self.at(*k)).collect()).filter(|r: &Vec<P2>| r.len() >= 3).collect();
        let widest = (0..rings.len()).max_by(|a, b| geom::area(&rings[*a]).abs().total_cmp(&geom::area(&rings[*b]).abs()))?;
        let mut outer = rings.swap_remove(widest);
        if geom::area(&outer) < 0.0 {
            outer.reverse();
        }
        // The other loops inside it are holes; one outside is another island, which the outline leaves out.
        let holes = rings.into_iter().filter(|r| r.first().is_some_and(|q| geom::contains(&outer, *q))).collect();
        Some((outer, holes))
    }

    /// Its edges in plan: its outline's and its holes'.
    pub fn edges(&self) -> Vec<Vec<P2>> {
        self.loops().iter().map(|l| l.iter().filter_map(|k| self.at(*k)).collect()).collect()
    }

    /// Its area in plan, mm²: its triangles'.
    pub fn area(&self) -> f64 {
        self.mesh().iter().map(|t| geom::area(&t.map(|p| P2(p[0], p[1]))).abs()).sum()
    }

    /// Its lowest and highest.
    pub fn range(&self) -> (f64, f64) {
        self.points.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), p| (lo.min(p[2]), hi.max(p[2])))
    }

    /// The box round it in plan.
    pub fn extent(&self) -> [P2; 2] {
        let (lo, hi) = self.points.iter().fold(([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]), |(lo, hi), p| {
            ([lo[0].min(p[0]), lo[1].min(p[1])], [hi[0].max(p[0]), hi[1].max(p[1])])
        });
        [P2(lo[0], lo[1]), P2(hi[0], hi[1])]
    }

    /// What its points and triangles are, as one number: what is kept of it goes by it. A word at a time (FNV-1a), since
    /// a survey has hundreds of thousands.
    pub fn stamp(&self) -> u64 {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325 ^ 0x7053;
        let mut word = |w: u64| h = (h ^ w).wrapping_mul(0x0000_0100_0000_01b3).rotate_left(5);
        word(self.points.len() as u64);
        self.points.iter().flatten().for_each(|v| word(v.to_bits()));
        word(self.triangles.len() as u64);
        self.triangles.iter().for_each(|t| word(u64::from(t[0]) << 42 ^ u64::from(t[1]) << 21 ^ u64::from(t[2])));
        h
    }
}

/// Pieces found by where they are: a grid over them, each cell naming the pieces whose boxes reach it.
#[derive(Clone, Debug, Default)]
pub struct Index {
    lo: P2,
    side: f64,
    cells: HashMap<(i64, i64), Vec<u32>>,
}

impl Index {
    pub fn of(pieces: &[Piece]) -> Index {
        let wide = (P2(f64::INFINITY, f64::INFINITY), P2(f64::NEG_INFINITY, f64::NEG_INFINITY));
        let grow = |(lo, hi): (P2, P2), q: &P2| (P2(lo.0.min(q.0), lo.1.min(q.1)), P2(hi.0.max(q.0), hi.1.max(q.1)));
        let (lo, hi) = pieces.iter().flat_map(|(r, _)| r.iter()).fold(wide, grow);
        let area = ((hi.0 - lo.0) * (hi.1 - lo.1)).max(1.0);
        let side = (area / pieces.len().max(1) as f64).sqrt().max(1.0) * 1.5;
        let mut index = Index { lo, side, cells: HashMap::new() };
        if !(side.is_finite() && lo.0.is_finite() && lo.1.is_finite()) {
            return Index::default();
        }
        for (i, (ring, _)) in pieces.iter().enumerate() {
            let (a, b) = ring.iter().fold(wide, grow);
            let ((x0, y0), (x1, y1)) = (index.cell(a), index.cell(b));
            // A sliver the length of the site is held in its first cells only: no reason to fill the grid with it.
            for x in x0..=x1.min(x0 + 32) {
                for y in y0..=y1.min(y0 + 32) {
                    index.cells.entry((x, y)).or_default().push(i as u32);
                }
            }
        }
        index
    }

    fn cell(&self, q: P2) -> (i64, i64) {
        if self.side > 0.0 {
            (((q.0 - self.lo.0) / self.side).floor() as i64, ((q.1 - self.lo.1) / self.side).floor() as i64)
        } else {
            (0, 0)
        }
    }

    /// The places of the pieces whose boxes reach the cells the box from `lo` to `hi` covers, each once.
    pub fn near(&self, lo: P2, hi: P2) -> Vec<u32> {
        let ((x0, y0), (x1, y1)) = (self.cell(lo), self.cell(hi));
        let mut found: Vec<u32> = Vec::new();
        for x in x0..=x1.min(x0 + 256) {
            for y in y0..=y1.min(y0 + 256) {
                found.extend(self.cells.get(&(x, y)).into_iter().flatten());
            }
        }
        found.sort_unstable();
        found.dedup();
        found
    }

    /// The one of `pieces` (those it was made of) over `q`, where one is.
    pub fn piece<'a>(&self, pieces: &'a [Piece], q: P2) -> Option<&'a Piece> {
        self.cells
            .get(&self.cell(q))
            .into_iter()
            .flatten()
            .filter_map(|i| pieces.get(*i as usize))
            .find(|(ring, _)| crate::site::ground::in_convex(ring, q))
    }
}

/// What is kept of a toposurface between draws: its pieces, the grid they are found by, its edges in plan and its
/// lowest and highest.
#[derive(Clone, Debug, Default)]
pub struct Kept {
    pub pieces: Vec<Piece>,
    pub index: Index,
    pub edges: Vec<Vec<P2>>,
    pub range: (f64, f64),
    /// Two of its triangles that lie over each other in plan, if any do: found once.
    pub overlap: Option<(usize, usize)>,
}

impl Kept {
    /// How high the surface stands over `q`, where it does.
    pub fn height(&self, q: P2) -> Option<f64> {
        self.index.piece(&self.pieces, q).map(|(_, plane)| plane.at(q))
    }

    /// Its contour lines every `interval` mm from the project's zero, lowest first: every fifth a Primary Contour, the
    /// others Secondary, as a survey's index contours are drawn. Each piece is held against the heights it reaches only.
    pub fn contours(&self, interval: f64) -> Vec<crate::site::contours::Contour> {
        use crate::model::{ContourRange, ContourSub};
        let (lo, hi) = self.range;
        if !(interval.is_finite() && interval > 0.0 && lo.is_finite() && hi.is_finite()) {
            return Vec::new();
        }
        let row = |interval: f64, sub| ContourRange {
            start: (lo / interval).floor() * interval,
            stop: hi,
            interval,
            single: false,
            sub,
            on: true,
        };
        let rows = [row(interval * 5.0, ContourSub::Primary), row(interval, ContourSub::Secondary)];
        let levels = crate::site::contours::levels(&rows, interval, lo, hi);
        let mut out: Vec<crate::site::contours::Contour> =
            levels.iter().map(|(z, sub)| crate::site::contours::Contour { z: *z, height: *z, sub: *sub, lines: Vec::new() }).collect();
        let mut drawn = 0usize;
        for (ring, plane) in &self.pieces {
            let zs: Vec<f64> = ring.iter().map(|q| plane.at(*q)).collect();
            let (low, high) = zs.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), z| (a.min(*z), b.max(*z)));
            let from = levels.partition_point(|(z, _)| *z <= low);
            for (k, (z, _)) in levels.iter().enumerate().skip(from).take_while(|(_, (z, _))| *z < high) {
                let mut hits: Vec<P2> = Vec::new();
                for i in 0..ring.len() {
                    let j = (i + 1) % ring.len();
                    let (Some(a), Some(b), Some(za), Some(zb)) = (ring.get(i), ring.get(j), zs.get(i), zs.get(j)) else { continue };
                    let (za, zb) = (za - z, zb - z);
                    if (za < 0.0) != (zb < 0.0) && za != zb {
                        let s = za / (za - zb);
                        hits.push(P2(a.0 + (b.0 - a.0) * s, a.1 + (b.1 - a.1) * s));
                    }
                }
                if let ([p, q], Some(c)) = (hits.as_slice(), out.get_mut(k))
                    && p.dist(*q) > TOL
                {
                    c.lines.push((*p, *q));
                    drawn += 1;
                }
            }
            if drawn >= MAX_SURFACE_CONTOUR_SEGMENTS {
                break;
            }
        }
        out.retain(|c| !c.lines.is_empty());
        out
    }
}

/// The most contour segments a toposurface draws.
pub const MAX_SURFACE_CONTOUR_SEGMENTS: usize = 400_000;

impl Model {
    /// What is kept of a toposurface ([`Kept`]), by what it is made of: made once, not at each draw.
    pub fn toposurface_kept(&self, t: &Toposurface) -> std::sync::Arc<Kept> {
        self.derived.surface(t.stamp(), || {
            let pieces = t.pieces();
            let mut kept = Kept { index: Index::of(&pieces), pieces, edges: t.edges(), range: t.range(), overlap: None };
            kept.overlap = overlapping(&kept);
            kept
        })
    }

    /// The toposurfaces of the model, each with its id.
    pub fn toposurfaces(&self) -> impl Iterator<Item = (Id, &Toposurface)> {
        self.elements.iter().filter_map(|(id, e)| match e {
            Element::Toposurface(t) => Some((*id, t)),
            _ => None,
        })
    }

    /// How high the toposurfaces stand over `q`: the highest of them there, and whose it is.
    pub fn toposurface_at(&self, q: P2) -> Option<(Id, f64)> {
        self.toposurfaces().filter_map(|(id, t)| Some((id, self.toposurface_kept(t).height(q)?))).max_by(|a, b| a.1.total_cmp(&b.1))
    }
}

/// What [`Model::check`] holds a toposurface to: finite corners within the model's reach, triangles that name corners it
/// has, each with some area, and none over another in plan.
pub fn check(m: &Model, who: &str, t: &Toposurface) -> Result<(), String> {
    if t.points.len() > MAX_TIN_POINTS || t.triangles.len() > 2 * MAX_TIN_POINTS {
        return Err(format!("{who}: a toposurface has at most {MAX_TIN_POINTS} points"));
    }
    if t.points.len() < 3 || t.triangles.is_empty() {
        return Err(format!("{who}: a toposurface has three points and one triangle at least"));
    }
    if t.name.chars().count() > MAX_TEXT || t.source.chars().count() > MAX_TEXT {
        return Err(format!("{who}: its name and its source are at most {MAX_TEXT} characters each"));
    }
    if !t.material.is_empty() && !m.materials.contains_key(&t.material) {
        return Err(format!("{who}: the project has no material `{}`", t.material.chars().take(80).collect::<String>()));
    }
    let least = crate::model::MIN_CONTOUR_INTERVAL;
    if !(t.interval.is_finite() && (t.interval == 0.0 || t.interval >= least) && t.interval <= MAX_COORD) {
        return Err(format!("{who}: its contour interval is {} mm: it must be 0, or at least {least} mm", t.interval));
    }
    if let Some((i, p)) = t.points.iter().enumerate().find(|(_, p)| !p.iter().all(|v| v.is_finite() && v.abs() <= MAX_COORD)) {
        return Err(format!("{who}: its point {i} is at {p:?}, which is no place in the model"));
    }
    let n = u32::try_from(t.points.len()).unwrap_or(u32::MAX);
    for (i, tri) in t.triangles.iter().enumerate() {
        if let Some(k) = tri.iter().find(|k| **k >= n) {
            return Err(format!("{who}: its triangle {i} names point {k}, and it has {n}"));
        }
        if geom::area(&tri.map(|k| t.at(k).unwrap_or_default())).abs() < 1e-3 {
            return Err(format!("{who}: its triangle {i} has no area in plan (it stands on edge, or names a point twice)"));
        }
    }
    if t.breaklines.len() > MAX_BREAKLINES || t.breaklines.iter().map(Vec::len).sum::<usize>() > 2 * MAX_TIN_POINTS {
        return Err(format!("{who}: it has at most {MAX_BREAKLINES} breaklines"));
    }
    if let Some(k) = t.breaklines.iter().flatten().find(|k| **k >= n) {
        return Err(format!("{who}: a breakline names point {k}, and it has {n}"));
    }
    if let Some((a, b)) = m.toposurface_kept(t).overlap {
        return Err(format!("{who} has triangles {a} and {b} overlapping in plan"));
    }
    Ok(())
}

/// Two of a toposurface's triangles that lie over each other in plan, if any do: each is held against the ones near it
/// only. Two that share an edge or a corner do not overlap: one has a corner or its middle inside the other by more
/// than a hair, or their sides cross.
pub fn overlapping(kept: &Kept) -> Option<(usize, usize)> {
    /// How far inside counts, mm.
    const HAIR: f64 = 0.05;
    let pieces = &kept.pieces;
    // How far `r` is to the left of the line from `p` to `q`, mm.
    let left = |p: P2, q: P2, r: P2| ((q.0 - p.0) * (r.1 - p.1) - (q.1 - p.1) * (r.0 - p.0)) / p.dist(q).max(1e-9);
    // Rings run counter-clockwise: inside is left of every side.
    let within = |ring: &[P2], q: P2| geom::ring_edges(ring).all(|(a, b)| left(a, b, q) > HAIR);
    let crosses = |a: P2, b: P2, c: P2, d: P2| {
        let (c1, d1, a2, b2) = (left(a, b, c), left(a, b, d), left(c, d, a), left(c, d, b));
        c1.min(d1) < -HAIR && c1.max(d1) > HAIR && a2.min(b2) < -HAIR && a2.max(b2) > HAIR
    };
    let mut seen: std::collections::HashSet<(u32, u32)> = std::collections::HashSet::new();
    for cell in kept.index.cells.values() {
        for (k, &i) in cell.iter().enumerate() {
            for &j in cell.iter().skip(k + 1) {
                if cell.len() > 8 && !seen.insert((i.min(j), i.max(j))) {
                    continue;
                }
                let (Some((a, _)), Some((b, _))) = (pieces.get(i as usize), pieces.get(j as usize)) else { continue };
                let inside = a.iter().chain([&geom::centroid(a)]).any(|q| within(b, *q))
                    || b.iter().chain([&geom::centroid(b)]).any(|q| within(a, *q));
                if inside || geom::ring_edges(a).any(|(p, q)| geom::ring_edges(b).any(|(r, s)| crosses(p, q, r, s))) {
                    return Some(((i.min(j)) as usize, (i.max(j)) as usize));
                }
            }
        }
    }
    None
}

/// A toposurface of `points`: with `triangles`, exactly those; without, the points triangulated with `breaklines` along
/// triangles' edges. The one way every importer makes one.
pub fn make(
    points: Vec<[f64; 3]>,
    triangles: Option<Vec<[u32; 3]>>,
    breaklines: Vec<Vec<u32>>,
    source: &str,
) -> Result<Toposurface, String> {
    if points.len() < 3 {
        return Err("a toposurface needs three points at least".into());
    }
    if points.len() > MAX_TIN_POINTS {
        return Err(format!("{} points, more than the {MAX_TIN_POINTS} a toposurface holds", points.len()));
    }
    let source: String = source.chars().take(MAX_TEXT).collect();
    if let Some(triangles) = triangles {
        if triangles.len() > 2 * MAX_TIN_POINTS {
            return Err(format!("{} triangles, more than a toposurface of {MAX_TIN_POINTS} points has", triangles.len()));
        }
        return Ok(Toposurface { points, triangles, breaklines, source, interval: interval(), ..Default::default() });
    }
    let lines: Vec<crate::site::surface::Line> = breaklines
        .iter()
        .map(|run| {
            let on: Vec<[f64; 3]> = run.iter().filter_map(|k| points.get(*k as usize).copied()).collect();
            crate::site::surface::Line {
                points: on.iter().map(|p| P2(p[0], p[1])).collect(),
                z: on.iter().map(|p| p[2]).collect(),
                closed: false,
            }
        })
        .collect();
    let options = crate::site::surface::Options { simplify: 0.0, ignore_loops_under: 0.0, boundary: None };
    let surface = crate::site::surface::build(&points, &lines, &options)?;
    // The surface's own corners: two points on one place are one there, so the breaklines are named anew by place.
    let corners: Vec<[f64; 3]> = surface.points.iter().zip(&surface.z).map(|(q, z)| [q.0, q.1, *z]).collect();
    let key = |x: f64, y: f64| ((x * 100.0).round() as i64, (y * 100.0).round() as i64);
    let place: HashMap<(i64, i64), u32> = corners.iter().enumerate().map(|(i, p)| (key(p[0], p[1]), i as u32)).collect();
    let breaklines = breaklines
        .iter()
        .map(|run| {
            run.iter().filter_map(|k| points.get(*k as usize)).filter_map(|p| place.get(&key(p[0], p[1])).copied()).collect::<Vec<u32>>()
        })
        .filter(|run| run.len() >= 2)
        .collect();
    let triangles = surface.triangles.iter().map(|t| t.map(|k| k as u32)).collect();
    Ok(Toposurface { points: corners, triangles, breaklines, source, interval: interval(), ..Default::default() })
}

/// A name no toposurface has, after `base` when it is free.
pub fn free_name(m: &Model, base: Option<&str>) -> String {
    let taken: BTreeSet<&str> = m.toposurfaces().map(|(_, t)| t.name.as_str()).collect();
    let base: String = base.unwrap_or_default().trim().chars().take(MAX_TEXT - 8).collect();
    if !base.is_empty() && !taken.contains(base.as_str()) {
        return base;
    }
    // Unnamed, "Toposurface 1" and on; named as another is, "<name> 2" and on.
    let (word, first) = if base.is_empty() { (m.language.word(bimcraft_i18n::msg!("Toposurface")).to_string(), 1) } else { (base, 2) };
    (first..).map(|k| format!("{word} {k}")).find(|n| !taken.contains(n.as_str())).unwrap_or_default()
}

/// A toposurface put in the model under `name`, or one after it that is free: its id.
pub fn insert(s: &mut Session, mut t: Toposurface, name: Option<&str>) -> Id {
    t.name = free_name(&s.model, name);
    s.model_mut().insert(Element::Toposurface(t))
}

/// What a command tells of toposurface `id`.
pub fn told(m: &Model, id: Id, t: &Toposurface) -> Value {
    let (lo, hi) = t.range();
    json!({
        "id": id,
        "name": t.name,
        "points": t.points.len(),
        "triangles": t.triangles.len(),
        "breaklines": t.breaklines.len(),
        "area_m2": (t.area() / 1e4).round() / 1e2,
        "top": [hundredth(lo), hundredth(hi)],
        "source": t.source,
        "guid": m.elements.guid(id),
    })
}

/// The `toposurface` command.
pub fn toposurface(s: &mut Session, p: &Value) -> Result<Value, String> {
    let c = "toposurface";
    only(c, p, &["points", "triangles", "breaklines", "name", "source", "interval"])?;
    let given: Vec<[f64; 3]> = match p.get("points") {
        v if absent(v) => return Err(bad(c, "`points` [[x, y, z], …] is required")),
        Some(Value::Array(a)) if a.len() > MAX_TIN_POINTS => return Err(bad(c, format!("`points` has more than {MAX_TIN_POINTS} points"))),
        Some(v) => serde_json::from_value(v.clone()).map_err(|_| bad(c, "`points` is [[x, y, z], …], mm in the project's coordinates"))?,
        None => Vec::new(),
    };
    let triangles: Option<Vec<[u32; 3]>> = match p.get("triangles") {
        v if absent(v) => None,
        Some(v) => Some(serde_json::from_value(v.clone()).map_err(|_| bad(c, "`triangles` is [[i, j, k], …], places in `points` from 0"))?),
        None => None,
    };
    let breaklines: Vec<Vec<u32>> = match p.get("breaklines") {
        v if absent(v) => Vec::new(),
        Some(v) => serde_json::from_value(v.clone()).map_err(|_| bad(c, "`breaklines` is [[i, j, …], …], runs of places in `points`"))?,
        None => Vec::new(),
    };
    let source = string(c, p, "source")?.unwrap_or_else(|| "points".into());
    let mut t = make(given, triangles, breaklines, &source).map_err(|e| bad(c, e))?;
    if let Some(i) = num(c, p, "interval")? {
        t.interval = i;
    }
    let name = string(c, p, "name")?;
    let id = insert(s, t, name.as_deref());
    match s.model.elements.get(id) {
        Some(Element::Toposurface(t)) => Ok(told(&s.model, id, t)),
        _ => Err(bad(c, "the toposurface went missing as it was made")),
    }
}

/// `points` thinned to `most` at most: one a cell of a grid over them, the grid coarser until they fit.
fn thinned(points: Vec<ShapePoint>, most: usize) -> Vec<ShapePoint> {
    if points.len() <= most {
        return points;
    }
    let (lo, hi) = points.iter().fold((P2(f64::INFINITY, f64::INFINITY), P2(f64::NEG_INFINITY, f64::NEG_INFINITY)), |(lo, hi), p| {
        (P2(lo.0.min(p.at.0), lo.1.min(p.at.1)), P2(hi.0.max(p.at.0), hi.1.max(p.at.1)))
    });
    let mut side = (((hi.0 - lo.0) * (hi.1 - lo.1)).max(1.0) / most.max(1) as f64).sqrt().max(1.0);
    for _ in 0..40 {
        // The one nearest its cell's middle, so those kept stand evenly.
        let mut kept: HashMap<(i64, i64), (f64, usize)> = HashMap::new();
        for (i, p) in points.iter().enumerate() {
            let (x, y) = ((p.at.0 - lo.0) / side, (p.at.1 - lo.1) / side);
            let off = (x - x.floor() - 0.5).hypot(y - y.floor() - 0.5);
            let slot = kept.entry((x.floor() as i64, y.floor() as i64)).or_insert((off, i));
            if off < slot.0 {
                *slot = (off, i);
            }
        }
        if kept.len() <= most {
            let mut places: Vec<usize> = kept.values().map(|k| k.1).collect();
            places.sort_unstable();
            return places.into_iter().filter_map(|i| points.get(i).cloned()).collect();
        }
        side *= 1.15;
    }
    points.into_iter().take(most).collect()
}

/// Two of `t`'s triangles that lie over each other in plan, if any do: asked of one not in a model yet.
pub fn overlap(t: &Toposurface) -> Option<(usize, usize)> {
    let pieces = t.pieces();
    overlapping(&Kept { index: Index::of(&pieces), pieces, ..Default::default() })
}

/// The toposolid Create Toposolid makes of toposurface `t`: of type `type_name` on `level`, its outline the surface's (or
/// `boundary`), its shape points the surface's inside it, `keep` percent of them. With it, how many points the surface
/// has inside the outline, and what was thinned or straightened.
pub fn solid_from(
    m: &Model,
    t: &Toposurface,
    (type_name, level): (String, crate::ids::Guid),
    keep: f64,
    given: Option<Vec<P2>>,
    name: String,
) -> Result<(Toposolid, usize, Vec<String>), String> {
    let mut notes: Vec<String> = Vec::new();
    let own = given.is_none();
    let (mut boundary, mut openings) = match given {
        None => t.outline().ok_or("the toposurface's edges close no outline: give `boundary` [[x, y], …]")?,
        Some(ring) => (ring, Vec::new()),
    };
    // Where the surface's edge runs straight through a corner, the outline has none.
    if own {
        boundary = crate::site::import::drop_straight(boundary);
        openings = openings.into_iter().map(crate::site::import::drop_straight).collect();
    }
    // An outline of thousands of corners is straightened, a little more at a time, until a toposolid may have it.
    let corners = boundary.len();
    let mut tol = 1.0;
    while boundary.len() > MAX_OUTLINE && tol < 1e6 {
        boundary = crate::site::surface::simplified(&boundary, true, tol);
        tol *= 2.0;
    }
    if boundary.len() < corners {
        notes.push(format!("the outline straightened from {corners} to {} corners (within {} mm)", boundary.len(), tol / 2.0));
        // A hole's edge may now cross it: holes are kept only where the outline is the surface's own.
        openings.clear();
    }
    openings.retain(|h| h.len() >= 3 && h.len() <= MAX_OUTLINE && geom::area(h).abs() >= crate::site::split::MIN_PIECE);
    let base = m.elevation(level);
    let on_edge = |ring: &[P2], q: P2| geom::ring_edges(ring).any(|(a, b)| geom::dist_to_segment(q, a, b) <= TOL);
    let inside =
        |q: P2| (geom::contains(&boundary, q) || on_edge(&boundary, q)) && !openings.iter().any(|h| geom::contains(h, q) && !on_edge(h, q));
    // Its corners as shape points, one where two stand within a millimetre.
    let mut seen: BTreeSet<(i64, i64)> = BTreeSet::new();
    let mut shape: Vec<ShapePoint> = t
        .points
        .iter()
        .filter(|q| inside(P2(q[0], q[1])) && seen.insert((q[0].round() as i64, q[1].round() as i64)))
        .map(|q| ShapePoint { at: P2(q[0], q[1]), z: q[2] - base, ..Default::default() })
        .collect();
    let all = shape.len();
    // Past what a toposolid holds they are thinned evenly; then the share asked for is kept, those that shape it least let go.
    let room = MAX_TOPO_POINTS.saturating_sub(boundary.len() + openings.iter().map(Vec::len).sum::<usize>()).max(3);
    shape = thinned(shape, room);
    // A corner of the outline with no point on it takes the surface's height there, so no edge drops to the level.
    let kept = m.toposurface_kept(t);
    let mut corners_added: Vec<ShapePoint> = Vec::new();
    for corner in boundary.iter().chain(openings.iter().flatten()) {
        if seen.contains(&(corner.0.round() as i64, corner.1.round() as i64)) && shape.iter().any(|x| x.at.dist(*corner) <= TOL) {
            continue;
        }
        // Off the surface (a boundary given wider than it), the nearest point's height.
        let z = kept
            .height(*corner)
            .or_else(|| t.points.iter().min_by(|a, b| P2(a[0], a[1]).dist(*corner).total_cmp(&P2(b[0], b[1]).dist(*corner))).map(|q| q[2]));
        if let Some(z) = z {
            corners_added.push(ShapePoint { at: *corner, z: z - base, ..Default::default() });
        }
    }
    // Corners first, so a thinned point within a millimetre of one gives way to it.
    shape.retain(|x| !corners_added.iter().any(|k| k.at.dist(x.at) <= TOL));
    shape.extend(corners_added);
    let mut solid = Toposolid {
        type_name,
        level,
        boundary,
        openings,
        offset: 0.0,
        shape: Shape { points: shape, lines: Vec::new() },
        interval: t.interval,
        pattern_origin: P2(0.0, 0.0),
        pattern_angle: 0.0,
        pattern_scale: Default::default(),
        pattern_lock: None,
        name,
        params: BTreeMap::new(),
        host: None,
        labels: Vec::new(),
        smooth: t.smooth,
        excavated_by: Vec::new(),
        dug_open: Vec::new(),
        filled_under: Vec::new(),
        graded_from: None,
        flat_bottom: None,
        path: None,
        curbs: Vec::new(),
        flat_top: None,
    };
    if keep < 100.0 {
        solid.shape = crate::site::simplify::simplified(m, &solid, keep / 100.0)?;
    }
    let count = solid.shape.points.len();
    if count < all {
        notes.push(format!("simplified from {all} to {count} points"));
    }
    Ok((solid, all, notes))
}

/// The `toposolid_from_toposurface` command.
pub fn toposolid_from_toposurface(s: &mut Session, p: &Value) -> Result<Value, String> {
    let c = "toposolid_from_toposurface";
    only(c, p, &["id", "type", "level", "simplify", "boundary", "name"])?;
    let m = &s.model;
    let id = element_id(c, m, p.get("id").ok_or_else(|| bad(c, "`id`, the toposurface, is required"))?)?;
    let Some(Element::Toposurface(t)) = m.elements.get(id) else {
        return Err(bad(c, format!("{id} is not a toposurface")));
    };
    let level = level_param(c, m, p, "level")?;
    let type_name = type_param(c, p, m, "toposolid")?;
    let given = match p.get("boundary") {
        v if absent(v) => None,
        _ => Some(ring(points(c, p, "boundary")?)),
    };
    let keep = match num(c, p, "simplify")? {
        None => 100.0,
        Some(k) if k > 0.0 && k <= 100.0 => k,
        Some(k) => return Err(bad(c, format!("`simplify` is the share of its points to keep, over 0 up to 100 (%), not {k}"))),
    };
    let name = match string(c, p, "name")? {
        Some(n) => n,
        None => {
            let word = m.language.word(bimcraft_i18n::msg!("Toposolid"));
            let taken: BTreeSet<&str> = m
                .elements
                .values()
                .filter_map(|e| match e {
                    Element::Toposolid(t) => Some(t.name.as_str()),
                    _ => None,
                })
                .collect();
            (1..).map(|k| format!("{word} {k}")).find(|n| !taken.contains(n.as_str())).unwrap_or_default()
        }
    };
    let (solid, all, notes) = solid_from(m, t, (type_name, level), keep, given, name.clone()).map_err(|e| bad(c, e))?;
    let count = solid.shape.points.len();
    let new = s.model_mut().insert(Element::Toposolid(solid));
    let m = &s.model;
    let Some(Element::Toposolid(solid)) = m.elements.get(new) else { return Err(bad(c, "the toposolid went missing as it was made")) };
    let (lo, hi) = m.toposolid_range(solid);
    Ok(json!({
        "id": new,
        "name": name,
        "from": id,
        "points": count,
        "of": all,
        "area_m2": (m.toposolid_area(solid) / 1e4).round() / 1e2,
        "top": [hundredth(lo), hundredth(hi)],
        "notes": notes,
    }))
}
