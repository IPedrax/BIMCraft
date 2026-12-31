//! Per-operation reuse of family geometry, bound to an immutable model snapshot.
use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex};

pub(crate) mod index;
pub(crate) mod shape;

use crate::family::{Fineness, Piece};
use crate::geom::P2;
use crate::model::{Component, Id, Model};

/// What a shape is the shape of: its family, its type, whether it is mirrored, and the values its family evaluates.
pub(crate) type Key = (String, String, bool, String);

/// One local family shape and every component that places it. Mirroring and instance parameters
/// are part of the shape key; rotation and translation belong to the placement. The scene finds its copies an element at a
/// time ([`SharedComponents::key`]); the whole set is what the tests hold that to.
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) struct SharedComponents {
    pub(crate) shapes: Vec<Vec<Piece>>,
    /// Local triangle bounds for each shape, used to bound placed instances without expanding triangles.
    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) bounds: Vec<Option<[[f64; 3]; 2]>>,
    pub(crate) instances: Vec<ComponentInstance>,
}

/// A copy of a local shape: `owner`'s, at `at`, its shape's axes taken to `axes` (each square to the others, any length, so a
/// copy may be turned, and stretched along an axis as a run's tube is along its line).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ComponentInstance {
    pub(crate) owner: Id,
    pub(crate) shape: usize,
    pub(crate) at: [f64; 3],
    pub(crate) axes: [[f64; 3]; 3],
}

impl ComponentInstance {
    /// A component's, where [`Model::component_placement`] puts it.
    pub(crate) fn placed(owner: Id, shape: usize, p: &crate::hosting::Placement) -> Self {
        Self { owner, shape, at: p.origin, axes: p.axes }
    }

    /// `p` placed. For a turn this is, to the last bit, `at + (x cos - y sin, x sin + y cos, z)` as a component's pieces are
    /// placed: what the extra terms add is zero.
    pub(crate) fn place(&self, p: [f64; 3]) -> [f64; 3] {
        let [a, b, c] = self.axes;
        std::array::from_fn(|i| self.at[i] + p[0] * a[i] + p[1] * b[i] + p[2] * c[i])
    }

    /// A normal (unit) of the shape, of the copy: square to the copy's surfaces however it is stretched.
    pub(crate) fn normal(&self, n: [f64; 3]) -> [f64; 3] {
        let [a, b, c] = self.axes;
        let w = |v: [f64; 3]| 1.0 / (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]);
        let (wa, wb, wc) = (n[0] * w(a), n[1] * w(b), n[2] * w(c));
        crate::view3d::unit(std::array::from_fn(|i| a[i] * wa + b[i] * wb + c[i] * wc))
    }

    /// The other way: a normal of the copy, of its shape.
    pub(crate) fn local_normal(&self, n: [f64; 3]) -> [f64; 3] {
        let dot = |v: [f64; 3]| v[0] * n[0] + v[1] * n[1] + v[2] * n[2];
        let [a, b, c] = self.axes;
        crate::view3d::unit([dot(a), dot(b), dot(c)])
    }

    /// Whether its axes span space, so a normal can be placed.
    pub(crate) fn solid(&self) -> bool {
        self.axes.iter().all(|v| (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).is_normal()) && self.at.iter().all(|v| v.is_finite())
    }

    pub(crate) fn bounds(&self, local: [[f64; 3]; 2]) -> [[f64; 3]; 2] {
        let mut world = [[f64::INFINITY; 3], [f64::NEG_INFINITY; 3]];
        for k in 0..8 {
            let corner = std::array::from_fn(|axis| local[(k >> axis) & 1][axis]);
            let p = self.place(corner);
            for axis in 0..3 {
                world[0][axis] = world[0][axis].min(p[axis]);
                world[1][axis] = world[1][axis].max(p[axis]);
            }
        }
        world
    }
}

impl SharedComponents {
    pub(crate) fn key(model: &Model, c: &Component) -> Key {
        let mut key = model.shape_key(c);
        if !c.void_cuts.is_empty() {
            // A cutter acts in world coordinates. Identical types can have different holes, even with the same cutter.
            let place = model.component_placement(c);
            key.3.push_str(&serde_json::to_string(&(place.origin, place.axes, &c.void_cuts)).unwrap_or_default());
        }
        key
    }

    /// Build each local shape once. No triangles are placed or copied for the instances here.
    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) fn new(model: &Model, cancelled: &(dyn Fn() -> bool + Sync)) -> Option<Self> {
        let mut shapes = Vec::new();
        let mut bounds = Vec::new();
        let mut indices = BTreeMap::new();
        let mut instances = Vec::new();
        for (i, (owner, element)) in model.elements.iter().enumerate() {
            if i % 256 == 0 && cancelled() {
                return None;
            }
            let crate::model::Element::Component(c) = element else { continue };
            let key = Self::key(model, c);
            let shape = match indices.get(&key) {
                Some(&n) => n,
                None => {
                    let n = shapes.len();
                    let pieces = model.component_local_pieces(c);
                    let local = pieces.iter().flat_map(|piece| piece.tris.iter().flatten());
                    let extent = local.fold(None, |state: Option<[[f64; 3]; 2]>, p| {
                        let [mut lo, mut hi] = state.unwrap_or([*p, *p]);
                        for axis in 0..3 {
                            lo[axis] = lo[axis].min(p[axis]);
                            hi[axis] = hi[axis].max(p[axis]);
                        }
                        Some([lo, hi])
                    });
                    bounds.push(extent);
                    shapes.push(pieces);
                    indices.insert(key, n);
                    n
                }
            };
            instances.push(ComponentInstance::placed(*owner, shape, &model.component_placement(c)));
        }
        (!cancelled()).then_some(Self { shapes, bounds, instances })
    }
}

/// The local form envelope of each family and type that components with no values of their own use, found once for a whole
/// pass over the model: most of a project's, each found without a key made for it, and no chunk of the pass finding it again.
pub(crate) type PlainEnvelopes<'a> = std::collections::HashMap<(&'a str, &'a str), Option<[[f64; 3]; 2]>>;

/// [`PlainEnvelopes`] of `components`. None when `cancelled`.
pub(crate) fn plain_envelopes<'a>(
    m: &Model,
    components: impl Iterator<Item = &'a Component>,
    cancelled: &(dyn Fn() -> bool + Sync),
) -> Option<PlainEnvelopes<'a>> {
    let mut plain = PlainEnvelopes::new();
    for (i, c) in components.filter(|c| c.params.is_empty()).enumerate() {
        if i % 256 == 0 && cancelled() {
            return None;
        }
        plain.entry((c.family.as_str(), c.type_name.as_str())).or_insert_with(|| local_envelope(m, c));
    }
    Some(plain)
}

fn local_envelope(m: &Model, c: &Component) -> Option<[[f64; 3]; 2]> {
    let family = m.families.get(&c.family)?;
    let values = m.component_values(family, c).ok()?;
    family.conservative_bounds(&values)
}

/// One face of a piece that faces up within a degree, grouped by its family key.
pub(crate) struct UpFace {
    pub(crate) piece: usize,
    pub(crate) face: crate::family::FormFace,
    pub(crate) paint: String,
    pub(crate) z: f64,
    tris: Vec<[P2; 3]>,
}

impl UpFace {
    /// What a plan sees of this face. Signed boundary rings keep holes for line patterns. Solid fills and built-in hatches
    /// take positive polygons, so use the face's triangles when its unobscured boundary contains a hole.
    fn seen<'a>(
        &self,
        pieces: &[Piece],
        same_piece: impl Iterator<Item = &'a UpFace>,
        near: &[usize],
        covered: &mut BTreeMap<(usize, u64), Vec<Vec<P2>>>,
        positive: bool,
        base: f64,
    ) -> Vec<Vec<P2>> {
        let z = base + self.z;
        let rings = boundary(&self.tris);
        let bounds: Vec<_> = rings.iter().map(|r| point_bounds(r.iter().copied())).collect();
        let triangles = || self.tris.iter().map(|t| t.to_vec()).collect();
        let mut shown: Option<Vec<Vec<P2>>> = None;
        let mut hide = |ring: &[P2]| {
            let other = point_bounds(ring.iter().copied());
            if !bounds.iter().any(|b| boxes_meet(*b, other)) {
                return false;
            }
            let left = shown.get_or_insert_with(triangles);
            *left = crate::walls::minus(left, ring);
            left.is_empty()
        };
        for &j in near {
            let q = &pieces[j];
            if base + q.top <= z + 1e-6 {
                continue;
            }
            let key = (j, z.to_bits());
            let uncached;
            let obscuring = if covered.len() < 256 {
                covered.entry(key).or_insert_with(|| covers(q, z, base))
            } else if let Some(rings) = covered.get(&key) {
                rings
            } else {
                uncached = covers(q, z, base);
                &uncached
            };
            if obscuring.iter().any(|ring| hide(ring)) {
                return Vec::new();
            }
        }
        if same_piece.filter(|v| base + v.z > z + 1e-6).flat_map(|v| &v.tris).any(|ring| hide(ring)) {
            return Vec::new();
        }
        shown.unwrap_or_else(|| if positive && rings.iter().any(|r| crate::geom::area(r) < 0.0) { triangles() } else { rings })
    }
}

/// What piece `q` covers seen from above over a face at height `z`: its triangles that face up and reach over it (so a hole
/// through it covers nothing), joined into the rings round them; a piece of no triangles (a plan's), its outline less its holes.
fn covers(q: &Piece, z: f64, base: f64) -> Vec<Vec<P2>> {
    if q.tris.is_empty() {
        return q.holes.iter().fold(vec![q.outline.clone()], |rings, h| crate::walls::minus(&rings, h));
    }
    let tris: Vec<[P2; 3]> = q
        .tris
        .iter()
        .filter(|t| {
            use crate::view3d::{cross, sub};
            cross(sub(t[1], t[0]), sub(t[2], t[0]))[2] > 1e-9 && t.iter().any(|p| base + p[2] > z + 1e-6)
        })
        .map(|t| t.map(|p| P2(p[0], p[1])))
        .collect();
    // Joined into the rings round them (few, where they were many), outer ones less the holes in them: each hole taken from
    // the smallest outer ring round it only, so an island standing in a hole (itself an outer ring) still covers.
    let rings = boundary(&tris);
    let (outer, holes): (Vec<Vec<P2>>, Vec<Vec<P2>>) = rings.into_iter().partition(|r| crate::geom::area(r) > 0.0);
    let mut left: Vec<Vec<Vec<P2>>> = outer.iter().map(|r| vec![r.clone()]).collect();
    for h in &holes {
        let mut h = h.clone();
        h.reverse();
        // Round it: holding most of its corners (a corner may touch the ring it is a hole in).
        let round = |r: &[P2]| 2 * h.iter().filter(|p| crate::geom::contains(r, **p)).count() > h.len();
        let around = outer
            .iter()
            .enumerate()
            .filter(|(_, r)| round(r))
            .min_by(|(_, a), (_, b)| crate::geom::area(a).total_cmp(&crate::geom::area(b)))
            .map(|(i, _)| i);
        // None found round it (it shouldn't be), it is taken from them all.
        for (i, parts) in left.iter_mut().enumerate() {
            if around.is_none_or(|k| k == i) {
                *parts = crate::walls::minus(parts, &h);
            }
        }
    }
    left.into_iter().flatten().collect()
}

const EMPTY_BOUNDS: (P2, P2) = (P2(f64::INFINITY, f64::INFINITY), P2(f64::NEG_INFINITY, f64::NEG_INFINITY));

fn point_bounds(mut points: impl Iterator<Item = P2>) -> Option<(P2, P2)> {
    let first = points.next()?;
    Some(points.fold((first, first), |(lo, hi), q| (P2(lo.0.min(q.0), lo.1.min(q.1)), P2(hi.0.max(q.0), hi.1.max(q.1)))))
}

fn boxes_meet(a: Option<(P2, P2)>, b: Option<(P2, P2)>) -> bool {
    match (a, b) {
        (Some((alo, ahi)), Some((blo, bhi))) => alo.0 <= bhi.0 && blo.0 <= ahi.0 && alo.1 <= bhi.1 && blo.1 <= ahi.1,
        _ => false,
    }
}

/// How near straight up a face's normal is to be for a plan to draw its pattern: within a degree.
pub(crate) fn facing(n: [f64; 3], toward: [f64; 3]) -> bool {
    let len = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
    len > 1e-12 && (n[0] * toward[0] + n[1] * toward[1] + n[2] * toward[2]) / len >= 1f64.to_radians().cos()
}

/// For each upward face selected by `draw`, return its drawing style and projected visible polygons. The selection's bool
/// asks for positive polygons without holes. Unselected faces still cover what lies under them.
pub(crate) fn up_faces<T>(pieces: &[Piece], base: f64, mut draw: impl FnMut(&UpFace) -> Option<(T, bool)>) -> Vec<(T, Vec<Vec<P2>>)> {
    use crate::view3d::{cross, sub};
    let mut groups = Vec::with_capacity(pieces.len());
    for (i, p) in pieces.iter().enumerate() {
        let tagged = p.faces.len() == p.tris.len();
        let mut by = BTreeMap::new();
        let mut up: Vec<UpFace> = Vec::new();
        for (j, t) in p.tris.iter().enumerate() {
            let n = cross(sub(t[1], t[0]), sub(t[2], t[0]));
            if !facing(n, [0.0, 0.0, 1.0]) {
                continue;
            }
            let k = if tagged { p.faces[j] } else { u32::MAX };
            // Project cuts share the unkeyed tag. Group their facets by plane so each recess has its own view depth.
            let plane = (tagged && k == u32::MAX).then(|| {
                let a = sub(t[0], p.tris[0][0]);
                let (x, y) = (n[0] / n[2], n[1] / n[2]);
                let z = a[2] + x * a[0] + y * a[1];
                ((x * 1e9).round() as i64, (y * 1e9).round() as i64, (z * 1e5).round() as i64)
            });
            let at = *by.entry((k, plane)).or_insert_with(|| {
                let face = p.keys.get(k as usize).cloned().unwrap_or(crate::family::FormFace::All);
                let paint = p.paint.get(k as usize).cloned().unwrap_or_default();
                up.push(UpFace { piece: i, face, paint, z: f64::NEG_INFINITY, tris: Vec::new() });
                up.len() - 1
            });
            let u = &mut up[at];
            u.z = u.z.max(t[0][2]).max(t[1][2]).max(t[2][2]);
            let mut ring = t.map(|q| P2(q[0], q[1]));
            if crate::geom::area(&ring) < 0.0 {
                ring.reverse();
            }
            u.tris.push(ring);
        }
        groups.push(up);
    }
    let selected: Vec<Vec<_>> = groups
        .iter()
        .map(|faces| faces.iter().enumerate().filter_map(|(i, u)| draw(u).map(|(style, positive)| (i, style, positive))).collect())
        .collect();
    if selected.iter().all(Vec::is_empty) {
        return Vec::new();
    }
    let top_bounds: Vec<_> = pieces
        .iter()
        .map(|p| {
            if p.tris.is_empty() {
                point_bounds(p.outline.iter().copied())
            } else {
                point_bounds(p.tris.iter().flatten().map(|q| P2(q[0], q[1])))
            }
            .unwrap_or(EMPTY_BOUNDS)
        })
        .collect();
    let grid = crate::render::BoxGrid::new(&top_bounds, 0.0);
    let highest = pieces.iter().map(|p| base + p.top).fold(f64::NEG_INFINITY, f64::max);
    // Share each higher piece's cover at a given elevation. Very large forms can have many different elevations.
    let mut covered = BTreeMap::new();
    let mut visible = Vec::new();
    for (piece, (faces, selected)) in groups.iter().zip(selected).enumerate() {
        if selected.is_empty() {
            continue;
        }
        let lowest_selected = selected.iter().map(|(i, _, _)| base + faces[*i].z).fold(f64::INFINITY, f64::min);
        let near = if highest > lowest_selected + 1e-6 { grid.near(piece) } else { Vec::new() };
        let highest_face = faces.iter().map(|u| base + u.z).fold(f64::NEG_INFINITY, f64::max);
        let face_bounds: Vec<_> = if highest_face > lowest_selected + 1e-6 {
            faces.iter().map(|u| point_bounds(u.tris.iter().flatten().copied()).unwrap_or(EMPTY_BOUNDS)).collect()
        } else {
            Vec::new()
        };
        let face_grid = (!face_bounds.is_empty()).then(|| crate::render::BoxGrid::new(&face_bounds, 0.0));
        for (i, style, positive) in selected {
            let neighbors = match &face_grid {
                Some(grid) if highest_face > base + faces[i].z + 1e-6 => grid.near(i),
                _ => Vec::new(),
            };
            let same_piece = neighbors.into_iter().map(|i| &faces[i]);
            let rings = faces[i].seen(pieces, same_piece, &near, &mut covered, positive, base);
            if !rings.is_empty() {
                visible.push((style, rings));
            }
        }
    }
    visible
}

/// The rings round triangles `tris` (each counter-clockwise), which share their edges' ends exactly: each edge no other
/// triangle has the other way round, joined end to end. The triangles themselves where they don't join up into rings.
pub(crate) fn boundary(tris: &[[P2; 3]]) -> Vec<Vec<P2>> {
    type Corner = (u64, u64);
    let key = |p: P2| -> Corner { ((p.0 + 0.0).to_bits(), (p.1 + 0.0).to_bits()) };
    // Ordered maps, so the rings come out the same every time the same triangles are joined.
    let mut edges: BTreeMap<(Corner, Corner), (P2, P2)> = BTreeMap::new();
    for t in tris {
        for e in 0..t.len() {
            let (a, b) = (t[e], t[(e + 1) % t.len()]);
            if edges.remove(&(key(b), key(a))).is_none() {
                edges.insert((key(a), key(b)), (a, b));
            }
        }
    }
    let mut next: BTreeMap<Corner, Vec<(P2, P2)>> = BTreeMap::new();
    for (a, b) in edges.into_values() {
        next.entry(key(a)).or_default().push((a, b));
    }
    let mut rings = Vec::new();
    while let Some(start) = next.keys().next().copied() {
        let mut ring = Vec::new();
        let mut at = start;
        loop {
            let Some((a, b)) = next.get_mut(&at).and_then(Vec::pop) else { return tris.iter().map(|t| t.to_vec()).collect() };
            if next.get(&at).is_some_and(Vec::is_empty) {
                next.remove(&at);
            }
            ring.push(a);
            at = key(b);
            if at == start {
                break;
            }
            if ring.len() > 4 * tris.len() + 4 {
                return tris.iter().map(|t| t.to_vec()).collect();
            }
        }
        rings.push(ring);
    }
    rings
}

/// A piece's corners, each once, and whether its outline is hollowed.
type Corners = (Vec<[f64; 3]>, bool);

pub(crate) struct Components<'a> {
    model: &'a Model,
    defaults: HashMap<Arc<Key>, Arc<shape::Built>>,
    refined: HashMap<(Arc<Key>, Fineness), Arc<shape::Built>>,
    cuts: HashMap<(Key, Fineness), Arc<shape::Built>>,
    /// Requested tolerance and visible area. Components outside it use the default geometry.
    fine: Option<(Fineness, Shown)>,
    /// The points of each geometry's triangles that may be its farthest any way across or up ([`Components::extremes`]).
    extremes: BTreeMap<Key, Vec<[f64; 3]>>,
    envelopes: BTreeMap<Key, Option<[[f64; 3]; 2]>>,
    /// Each piece's corners, each once, and whether its outline is hollowed, by geometry: what a tilted copy's heights and outline
    /// in plan are found from.
    corners: BTreeMap<Key, Vec<Corners>>,
    /// The plant family's plants as a 3D view shows them, lighter ones at Coarse and Medium with the whole one.
    shown: BTreeMap<Key, Vec<Piece>>,
    /// How the 3D view asked for draws its plants, and their low-poly shapes where it draws them so.
    pub(crate) plants: crate::graphics::Plants,
    low: BTreeMap<Key, Option<Arc<crate::plants::lowpoly::Low>>>,
    /// Each geometry's exact solids ([`Components::exact_cuts`]).
    exact: BTreeMap<Key, Arc<ExactShape>>,
}

/// A shape's pieces as [`crate::family::Family::solids_at`] builds them, in its family's own axes (not mirrored), the same
/// pieces in the same order as its mesh's: each one's Visibility Settings, its subcategory and, where it has them, its exact
/// solids.
pub(crate) struct ExactShape {
    pieces: Vec<ExactPiece>,
}

struct ExactPiece {
    vis: Option<crate::family::visibility::Visibility>,
    /// The subcategory its form is drawn in ([`Piece::sub`]).
    sub: Option<&'static str>,
    solids: Option<Vec<crate::family::exact::Exact>>,
}

impl ExactShape {
    /// Component `c`'s, at the default fineness: none where its family can't be built, or has no solid extrusion or revolve
    /// to cut exactly (then it isn't built again for nothing).
    fn of(model: &Model, c: &Component) -> Self {
        let exact = |f: &&crate::family::Family| {
            f.forms.iter().any(|form| {
                use crate::family::forms::FormKind;
                !form.void && form.code.is_empty() && form.mesh.is_empty() && matches!(form.kind(), FormKind::Extrusion | FormKind::Revolve)
            })
        };
        let solids = model.families.get(&c.family).filter(exact).and_then(|f| {
            #[cfg(test)]
            EXACT_BUILDS.with(|n| n.set(n.get() + 1));
            let values = model.component_values(f, c).ok()?;
            Fineness::DEFAULT.scoped(|| f.solids_at(&values, c.adaptive.as_ref())).ok()
        });
        Self { pieces: solids.unwrap_or_default().into_iter().map(|(p, solids)| ExactPiece { vis: p.vis, sub: p.sub, solids }).collect() }
    }

    /// About how many bytes it holds.
    pub(crate) fn bytes(&self) -> usize {
        let sides = |p: &crate::family::exact::Profile| p.outer.len() + p.holes.iter().map(Vec::len).sum::<usize>();
        let swept = |s: &crate::family::exact::Swept| 120 + 40 * sides(&s.profile);
        160 + self
            .pieces
            .iter()
            .flat_map(|p| p.solids.iter().flatten())
            .map(|e| swept(&e.body) + e.minus.iter().map(swept).sum::<usize>())
            .sum::<usize>()
    }
}

/// What [`Components::exact_cuts`] gives each piece.
pub(crate) struct ExactCut {
    /// Its Visibility Settings, packed as its mesh's are where it is placed ([`crate::family::visibility::packed`]).
    pub(crate) vis: u32,
    /// The subcategory its form is drawn in ([`Piece::sub`]).
    pub(crate) sub: Option<&'static str>,
    /// Its exact cut, where it has one.
    pub(crate) cut: Option<crate::family::exact_cut::Cut>,
}

#[cfg(test)]
thread_local! {
    static MESHED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// The shapes this thread has built exact solids for ([`ExactShape::of`]), not finding them kept.
    static EXACT_BUILDS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// How many shapes this thread has built exact solids for, not finding them kept.
#[cfg(test)]
pub(crate) fn exact_builds() -> usize {
    EXACT_BUILDS.with(std::cell::Cell::get)
}

/// The key a component's exact solids are kept by: its shape's, but for mirroring, since they are in its family's own axes
/// and a mirrored copy takes the plane into them flipped ([`in_family`]).
fn exact_key(model: &Model, c: &Component) -> Key {
    let (family, kind, _, values) = SharedComponents::key(model, c);
    (family, kind, false, values)
}

/// `f`, with every cut drawn from the mesh, as before exact cuts: what the tests and the benchmark compare against.
#[cfg(test)]
pub(crate) fn meshed<T>(f: impl FnOnce() -> T) -> T {
    struct Back(bool);
    impl Drop for Back {
        fn drop(&mut self) {
            MESHED.with(|c| c.set(self.0));
        }
    }
    let _back = Back(MESHED.with(|c| c.replace(true)));
    f()
}

/// The visible region used to decide which components to refine.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Shown {
    /// A plan's: a box in plan.
    Plan([P2; 2]),
    /// A section or elevation in screen coordinates.
    Section(SectionWindow),
}

/// Visible section bounds in millimetres along the screen axes, clipped to the crop and view depth.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct SectionWindow {
    middle: [f64; 3],
    /// The picture's right, its up, and toward the camera.
    axes: [[f64; 3]; 3],
    across: (f64, f64),
    rise: (f64, f64),
    depth: (f64, f64),
}

impl SectionWindow {
    /// Of a picture through `cam` and `clip`, as [`crate::render::section_camera`] makes them: none where the camera isn't
    /// a number, or its screen is no size.
    fn of(cam: &crate::view3d::Camera, clip: &crate::view3d::Clip) -> Option<Self> {
        let k = cam.scale;
        let (back, right, up) = cam.axes();
        let (w, h) = (f64::from(cam.width), f64::from(cam.height));
        // Pixel columns and rows as mm from the middle, the crop's within the screen's (a crop that is no number, the screen).
        let across = ((clip.x.0.max(0.0) - w / 2.0) / k, (clip.x.1.min(w) - w / 2.0) / k);
        let rise = ((h / 2.0 - clip.y.1.min(h)) / k, (h / 2.0 - clip.y.0.max(0.0)) / k);
        let depth = (clip.far.map_or(f64::NEG_INFINITY, |f| clip.near - f), clip.near);
        let numbers = [across.0, across.1, rise.0, rise.1].iter().all(|v| v.is_finite())
            && cam.target.iter().chain(back.iter()).chain(right.iter()).chain(up.iter()).all(|v| v.is_finite())
            && !depth.1.is_nan();
        (k.is_finite() && k > 0.0 && numbers).then_some(SectionWindow { middle: cam.target, axes: [right, up, back], across, rise, depth })
    }

    /// Whether what lies within `corners` (a box's, placed) may show in it: their extent across, up and toward the camera
    /// meets its. One of no numbers isn't known to miss it.
    pub(crate) fn meets(&self, corners: impl IntoIterator<Item = [f64; 3]>) -> bool {
        let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
        for p in corners {
            let d = [p[0] - self.middle[0], p[1] - self.middle[1], p[2] - self.middle[2]];
            for (k, a) in self.axes.iter().enumerate() {
                let v = d[0] * a[0] + d[1] * a[1] + d[2] * a[2];
                if v.is_nan() {
                    return true;
                }
                (lo[k], hi[k]) = (lo[k].min(v), hi[k].max(v));
            }
        }
        let ranges = [self.across, self.rise, self.depth];
        (0..3).all(|k| !(lo[k] > ranges[k].1 || hi[k] < ranges[k].0))
    }
}

/// A section or elevation's chord tolerance and visible region.
pub(crate) type SectionFine = (Fineness, SectionWindow);

/// Use the drawing scale for the raster and its overlay, even on a high-density screen.
/// Return `None` at the default tolerance or if the camera is invalid.
pub(crate) fn section_fine(scale: f64, cam: &crate::view3d::Camera, clip: &crate::view3d::Clip) -> Option<SectionFine> {
    let fineness = Fineness::for_view(scale);
    #[cfg(test)]
    if COARSE.with(std::cell::Cell::get) {
        return None;
    }
    (fineness != Fineness::DEFAULT).then(|| SectionWindow::of(cam, clip).map(|w| (fineness, w))).flatten()
}

/// A family's default geometry built for something other than a component's drawing ([`crate::derived::Derived::shape`]), and
/// the box about it.
pub(crate) struct DefaultShape {
    pieces: Arc<Vec<Piece>>,
    bounds: Option<[[f64; 3]; 2]>,
}

impl DefaultShape {
    pub(crate) fn build(make: impl FnOnce() -> Vec<Piece>) -> Self {
        #[cfg(test)]
        DEFAULT_BUILDS.with(|n| n.set(n.get() + 1));
        let pieces = Fineness::DEFAULT.scoped(make);
        let bounds = crate::view3d::bounds(pieces.iter().flat_map(|p| p.tris.iter().flatten().copied()));
        Self { pieces: Arc::new(pieces), bounds }
    }

    pub(crate) fn pieces(&self) -> &[Piece] {
        &self.pieces
    }

    /// The box about its triangles, in its own axes.
    pub(crate) fn bounds(&self) -> Option<[[f64; 3]; 2]> {
        self.bounds
    }

    /// Its pieces, shared with whoever keeps them.
    pub(crate) fn shared(&self) -> Arc<Vec<Piece>> {
        Arc::clone(&self.pieces)
    }
}

impl<'a> Components<'a> {
    pub(crate) fn new(model: &'a Model) -> Self {
        Self {
            model,
            defaults: HashMap::new(),
            refined: HashMap::new(),
            cuts: HashMap::new(),
            fine: None,
            extremes: BTreeMap::new(),
            envelopes: BTreeMap::new(),
            corners: BTreeMap::new(),
            exact: BTreeMap::new(),
            shown: BTreeMap::new(),
            plants: Default::default(),
            low: BTreeMap::new(),
        }
    }

    /// For a 3D view that draws its plants as `plants` says.
    pub(crate) fn with_plants(model: &'a Model, plants: crate::graphics::Plants) -> Self {
        Self { plants, ..Self::new(model) }
    }

    /// For a plan drawn through `view`: what it shows built at the [`Fineness`] its scale asks for.
    pub(crate) fn for_view(model: &'a Model, view: &crate::render::View) -> Self {
        let fineness = Fineness::for_view(view.scale);
        // Every point within half the screen's diagonal of its middle, however the view is turned.
        let half = f64::from(view.width).hypot(f64::from(view.height)) / 2.0 / view.scale;
        let window = [P2(view.cx - half, view.cy - half), P2(view.cx + half, view.cy + half)];
        let shown = fineness != Fineness::DEFAULT && window.iter().all(|p| p.0.is_finite() && p.1.is_finite());
        #[cfg(test)]
        let shown = shown && !COARSE.with(std::cell::Cell::get);
        Self { fine: shown.then_some((fineness, Shown::Plan(window))), ..Self::new(model) }
    }

    pub(crate) fn for_section(model: &'a Model, fine: Option<SectionFine>) -> Self {
        Self { fine: fine.map(|(f, w)| (f, Shown::Section(w))), ..Self::new(model) }
    }

    /// The finer build may reach beyond the default mesh's bounds.
    pub(crate) fn fineness(&mut self, c: &Component) -> Fineness {
        let Some(fine) = self.fine else { return Fineness::DEFAULT };
        let key = Arc::new(self.model.shape_key(c));
        let placement = self.model.component_placement(c);
        self.fineness_of(fine, &key, c, &placement)
    }

    fn fineness_of(
        &mut self,
        (fineness, shown): (Fineness, Shown),
        key: &Arc<Key>,
        c: &Component,
        placement: &crate::hosting::Placement,
    ) -> Fineness {
        let default = self.default_of(key, c);
        if !fineness.changes(default.needs) {
            return Fineness::DEFAULT;
        }
        let crate::bounds::Bounds::Box(local) = default.bounds else { return fineness };
        let local = crate::family::fineness::finer_reach(local);
        let corners = (0..8).map(|k| placement.place(std::array::from_fn(|axis| local[(k >> axis) & 1][axis])));
        let inside = match shown {
            Shown::Plan([lo, hi]) => {
                crate::view3d::bounds(corners).is_none_or(|[a, b]| !(a[0] > hi.0 || b[0] < lo.0 || a[1] > hi.1 || b[1] < lo.1))
            }
            Shown::Section(window) => window.meets(corners),
        };
        if inside { fineness } else { Fineness::DEFAULT }
    }

    fn default_of(&mut self, key: &Arc<Key>, c: &Component) -> &Arc<shape::Built> {
        let model = self.model;
        self.defaults.entry(Arc::clone(key)).or_insert_with_key(|key| model.derived.shapes.one(model, key, c))
    }

    /// Bounds and curve requirements recorded by the default family build.
    pub(crate) fn curve_info(&mut self, c: &Component) -> (crate::bounds::Bounds, crate::family::fineness::Needs) {
        let key = Arc::new(self.model.shape_key(c));
        let built = self.default_of(&key, c);
        (built.bounds, built.needs)
    }

    /// Supported local form envelopes, placed without building any triangles.
    pub(crate) fn envelope(&mut self, c: &Component, plain: &PlainEnvelopes) -> Option<[[f64; 3]; 2]> {
        let model = self.model;
        let local = match plain.get(&(c.family.as_str(), c.type_name.as_str())).filter(|_| c.params.is_empty()) {
            Some(local) => *local,
            None => *self.envelopes.entry(self.key(c)).or_insert_with(|| local_envelope(model, c)),
        };
        match crate::bounds::place_component(model, c, local?) {
            crate::bounds::Bounds::Box(bounds) => Some(bounds),
            _ => None,
        }
    }

    fn key(&self, c: &Component) -> Key {
        SharedComponents::key(self.model, c)
    }

    /// Its pieces in its own axes. Project cuts are evaluated in this operation's model.
    pub(crate) fn local(&mut self, c: &Component) -> &[Piece] {
        let key = Arc::new(self.model.shape_key(c));
        let placement = self.model.component_placement(c);
        &self.built_for(&key, c, &placement).pieces
    }

    fn built_for(&mut self, key: &Arc<Key>, c: &Component, placement: &crate::hosting::Placement) -> &shape::Built {
        let fineness = self.fine.map_or(Fineness::DEFAULT, |fine| self.fineness_of(fine, key, c, placement));
        self.built_at(key, c, fineness)
    }

    pub(crate) fn local_at(&mut self, c: &Component, fineness: Fineness) -> &[Piece] {
        let key = Arc::new(self.model.shape_key(c));
        &self.built_at(&key, c, fineness).pieces
    }

    fn built_at(&mut self, key: &Arc<Key>, c: &Component, fineness: Fineness) -> &Arc<shape::Built> {
        if c.void_cuts.is_empty() {
            return self.family_at(key, c, fineness);
        }
        let cut = (self.key(c), fineness);
        if !self.cuts.contains_key(&cut) {
            let model = self.model;
            let own = Arc::clone(self.family_at(key, c, fineness));
            let built = match shape::Built::cut(model, c, &own) {
                Ok(Some(cut)) => Arc::new(cut),
                Err(_) if fineness != Fineness::DEFAULT => Arc::clone(self.built_at(key, c, Fineness::DEFAULT)),
                _ => own,
            };
            self.cuts.insert(cut.clone(), built);
        }
        &self.cuts[&cut]
    }

    fn family_at(&mut self, key: &Arc<Key>, c: &Component, fineness: Fineness) -> &Arc<shape::Built> {
        if fineness == Fineness::DEFAULT {
            return self.default_of(key, c);
        }
        let model = self.model;
        let refined = (Arc::clone(key), fineness);
        if !self.refined.contains_key(&refined) {
            let pieces = kept(model, &refined).unwrap_or_else(|| {
                #[cfg(test)]
                FINE_BUILDS.with(|n| n.set(n.get() + 1));
                let built = match fineness.scoped(|| model.try_component_family_pieces(c)) {
                    Ok(pieces) => Arc::new(shape::Built::from_pieces(pieces, fineness, None)),
                    Err(_) => Arc::clone(self.default_of(key, c)),
                };
                keep(model, &refined, &built);
                built
            });
            self.refined.insert(refined.clone(), pieces);
        }
        &self.refined[&refined]
    }

    /// What a plan cutting at height `z` draws of column `c`, where it stands: worked out once for every column of its shape
    /// cut as high over its base, and kept with the model's copies, so an edit elsewhere works out none.
    pub(crate) fn column_cut(&mut self, c: &Component, z: f64) -> crate::render::ColumnCut {
        let placed = self.model.component_placement(c);
        let by_project = !c.void_cuts.is_empty();
        if !placed.upright {
            // Tilted, no height of its own plan is a height of the model's.
            return crate::render::column_cut(&self.pieces(c), z, by_project);
        }
        let over = z - placed.origin[2];
        let cut = if by_project {
            std::sync::Arc::new(crate::render::column_cut(self.local(c), over, true))
        } else {
            let (model, fineness) = (self.model, self.fineness(c));
            let key = (model.shape_key(c), fineness, over.to_bits());
            model.derived.column_cut(&model.families, &key, || crate::render::column_cut(self.local_at(c, fineness), over, false))
        };
        let ring = |ring: &[P2]| -> Vec<P2> { ring.iter().map(|q| placed.place([q.0, q.1, 0.0])).map(|p| P2(p[0], p[1])).collect() };
        crate::render::ColumnCut {
            rings: cut.rings.iter().map(|r| crate::render::CutRing { ring: ring(&r.ring), ..*r }).collect(),
            under: cut.under.iter().map(|(i, outline, holes)| (*i, ring(outline), holes.iter().map(|h| ring(h)).collect())).collect(),
        }
    }

    /// The points of its pieces' triangles, where it is placed, that may be the farthest any way: across (along any line
    /// in plan) or up. Those within a micron of the hull of all of them in plan, and the lowest and highest: the same
    /// points [`Components::pieces`] places, by the same sums, so the farthest of them any way is the farthest of every
    /// point of its pieces, to the last bit.
    pub(crate) fn extremes(&mut self, c: &Component) -> Vec<[f64; 3]> {
        let key = self.key(c);
        if !self.extremes.contains_key(&key) {
            let points: Vec<[f64; 3]> =
                self.local_at(c, Fineness::DEFAULT).iter().flat_map(|pc| pc.tris.iter().flatten().copied()).collect();
            let finite = |p: &[f64; 3]| p.iter().all(|v| v.is_finite());
            let hull = crate::geom::hull(points.iter().filter(|p| finite(p)).map(|p| P2(p[0], p[1])).collect());
            let near_hull = |q: P2| match hull.len() {
                0 => true,
                1 => hull.first().is_some_and(|h| h.dist(q) <= 1e-6),
                n => (0..n).any(|i| crate::geom::dist_to_segment(q, hull[i], hull[(i + 1) % n]) <= 1e-6),
            };
            // The lowest and highest, of those that aren't NaN, as `f64::min` and `f64::max` leave NaN out.
            let (low, high) =
                points.iter().filter(|p| !p[2].is_nan()).fold((None, None), |(lo, hi): (Option<[f64; 3]>, Option<[f64; 3]>), p| {
                    (Some(lo.filter(|l| l[2] <= p[2]).unwrap_or(*p)), Some(hi.filter(|h| h[2] >= p[2]).unwrap_or(*p)))
                });
            // And any point not of finite numbers: more points never change the farthest. Each place in plan once.
            let mut kept = crate::view3d::extremes(points.iter().copied().filter(|p| !finite(p) || near_hull(P2(p[0], p[1]))));
            kept.extend(low);
            kept.extend(high);
            self.extremes.insert(key.clone(), kept);
        }
        let placed = self.model.component_placement(c);
        if !placed.upright {
            // Tilted, the farthest points in plan aren't those of its own plan: every point is.
            return self.local_at(c, Fineness::DEFAULT).iter().flat_map(|pc| pc.tris.iter().flatten().map(|p| placed.place(*p))).collect();
        }
        self.extremes.get(&key).map(|v| v.iter().map(|p| placed.place(*p)).collect()).unwrap_or_default()
    }

    /// Its pieces' corners, each once, and whether each is hollowed ([`Components::corners`]).
    fn corners(&mut self, c: &Component) -> &[Corners] {
        let key = self.key(c);
        if !self.corners.contains_key(&key) {
            // Its heights and a tilted copy's outline stay the default build's, as every height does.
            let corners = self
                .local_at(c, Fineness::DEFAULT)
                .iter()
                .map(|pc| {
                    let mut bits: Vec<[u64; 3]> = pc.tris.iter().flatten().map(|p| p.map(f64::to_bits)).collect();
                    bits.sort_unstable();
                    bits.dedup();
                    let mut points: Vec<[f64; 3]> = bits.into_iter().map(|b| b.map(f64::from_bits)).collect();
                    // Collected in place, it would keep room for every triangle's.
                    points.shrink_to_fit();
                    (points, crate::hosting::hollowed(pc))
                })
                .collect();
            self.corners.insert(key.clone(), corners);
        }
        self.corners.get(&key).map_or(&[], Vec::as_slice)
    }

    #[cfg(test)]
    pub(crate) fn heights(&mut self, c: &Component) -> (f64, f64) {
        let placed = self.model.component_placement(c);
        if !placed.upright {
            // Tilted, its lowest and highest corners where it is placed, as [`Placement::piece`] finds them: no triangles
            // placed, no outline found.
            return self
                .corners(c)
                .iter()
                .flat_map(|(points, _)| points)
                .map(|p| placed.place(*p)[2])
                .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), z| (lo.min(z), hi.max(z)));
        }
        let base = placed.origin[2];
        let local = self.local_at(c, Fineness::DEFAULT);
        local.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), p| (lo.min(base + p.bottom), hi.max(base + p.top)))
    }

    /// The outline in plan of each piece of tilted `c`, where it is `placed`, as [`crate::hosting::Placement::tilted_outline`] finds
    /// it: the hull of the corners kept, where none is hollowed.
    fn tilted_outlines(&mut self, c: &Component, placed: &crate::hosting::Placement) -> Vec<Vec<P2>> {
        let corners = self.corners(c);
        if corners.iter().all(|(_, hollowed)| !hollowed) {
            return corners
                .iter()
                .map(|(points, _)| {
                    let placed = points.iter().map(|p| placed.place(*p)).filter(|p| p.iter().all(|v| v.is_finite()));
                    crate::geom::hull(placed.map(|p| P2(p[0], p[1])).collect())
                })
                .collect();
        }
        self.local_at(c, Fineness::DEFAULT).iter().map(|pc| placed.tilted_outline(pc)).collect()
    }

    /// Its pieces' outlines in plan, as [`Components::pieces`] places them, without their triangles (upright).
    pub(crate) fn outlines(&mut self, c: &Component) -> Vec<P2> {
        let placed = self.model.component_placement(c);
        if !placed.upright {
            // Tilted, each piece's outline as [`Placement::piece`] finds it, no triangles placed for it to keep.
            let outlines: Vec<P2> = self.tilted_outlines(c, &placed).into_iter().flatten().collect();
            #[cfg(test)]
            assert_eq!(outlines, self.model.component_pieces(c).into_iter().flat_map(|p| p.outline).collect::<Vec<_>>());
            return outlines;
        }
        let outlines: Vec<P2> =
            self.local(c).iter().flat_map(|pc| pc.outline.iter().map(|q| placed.place([q.0, q.1, 0.0])).map(|p| P2(p[0], p[1]))).collect();
        #[cfg(test)]
        if self.fine.is_none() {
            assert_eq!(outlines, self.model.component_pieces(c).into_iter().flat_map(|p| p.outline).collect::<Vec<_>>());
        }
        outlines
    }

    /// Its pieces' plan rings where it is placed: each outline and each hole, without triangles. A tilted component gives
    /// each piece's outline in plan; its holes, which no single projection can be trusted for, are left out. What a plan's
    /// snap is built from, so a family's corners and edges are where the plan draws them.
    pub(crate) fn plan_rings(&mut self, c: &Component) -> Vec<Vec<P2>> {
        let placed = self.model.component_placement(c);
        if !placed.upright {
            return self.tilted_outlines(c, &placed).into_iter().filter(|ring| !ring.is_empty()).collect();
        }
        let mut rings = Vec::new();
        for piece in self.local(c) {
            for ring in std::iter::once(&piece.outline).chain(&piece.holes) {
                let placed_ring: Vec<P2> = ring
                    .iter()
                    .map(|q| {
                        let p = placed.place([q.0, q.1, 0.0]);
                        P2(p[0], p[1])
                    })
                    .filter(|q| q.0.is_finite() && q.1.is_finite())
                    .collect();
                if placed_ring.len() >= 2 {
                    rings.push(placed_ring);
                }
            }
        }
        rings
    }

    /// Where `plane` (in the model's axes) cuts each of `c`'s pieces, one for each piece [`Components::local`] gives it, in its
    /// order: exactly, from its family's recipe ([`crate::family::exact_cut`]), where the piece has exact solids and the
    /// plane cuts them in lines and arcs; none for a piece the caller cuts from its mesh. None at all where no piece of it
    /// can be cut exactly: a project's void cuts it (its pieces are no longer its family's), its placement isn't square,
    /// none of its pieces has an exact solid, or it is a plant drawn lighter at some detail levels
    /// ([`Model::component_shown_pieces`]).
    pub(crate) fn exact_cuts(&mut self, c: &Component, plane: &crate::family::exact_cut::Plane) -> Option<Vec<ExactCut>> {
        #[cfg(test)]
        if MESHED.with(std::cell::Cell::get) {
            return None;
        }
        let model = self.model;
        if !c.void_cuts.is_empty() || model.families.get(&c.family).is_some_and(crate::plants::generic::draws) {
            return None;
        }
        let key = exact_key(model, c);
        let shape = Arc::clone(
            self.exact.entry(key).or_insert_with_key(|key| model.derived.exact(&model.families, key, || ExactShape::of(model, c))),
        );
        if shape.pieces.iter().all(|p| p.solids.is_none()) {
            return None;
        }
        let placed = model.component_placement(c);
        let local = in_family(&placed, c.mirrored, plane)?;
        let x = placed.axes[0];
        Some(
            shape
                .pieces
                .iter()
                .map(|p| {
                    let cut = p.solids.as_ref().and_then(|solids| {
                        let mut cut = crate::family::exact_cut::Cut::default();
                        for e in solids {
                            cut.extend(e.cut(&local)?);
                        }
                        Some(cut)
                    });
                    ExactCut { vis: crate::family::visibility::packed(p.vis, P2(x[0], x[1])), sub: p.sub, cut }
                })
                .collect(),
        )
    }

    /// Component `c` as a low-poly plant in its own axes ([`crate::plants::lowpoly::local`]), made once for each shape; none
    /// where it has no such look.
    pub(crate) fn low_poly(&mut self, c: &Component) -> Option<Arc<crate::plants::lowpoly::Low>> {
        let (key, model) = (self.key(c), self.model);
        self.low.entry(key).or_insert_with(|| crate::plants::lowpoly::local(model, c).map(Arc::new)).clone()
    }

    /// Its pieces where it is placed, as a 3D view shows them ([`Model::component_shown_pieces`]), without their outlines in
    /// plan ([`crate::hosting::Placement::solid`]).
    pub(crate) fn solids(&mut self, c: &Component) -> Vec<Piece> {
        let placed = self.model.component_placement(c);
        if self.model.families.get(&c.family).is_some_and(crate::plants::generic::draws) {
            let (key, model) = (self.key(c), self.model);
            let shown = self.shown.entry(key).or_insert_with(|| model.component_shown_pieces(c));
            return shown.iter().map(|pc| placed.solid(pc)).collect();
        }
        self.local(c).iter().map(|pc| placed.solid(pc)).collect()
    }

    /// Its placed solids for an interactive 3D view at the requested chord tolerance.
    pub(crate) fn solids_at(&mut self, c: &Component, at: Fineness) -> Vec<Piece> {
        if at == Fineness::DEFAULT || self.model.families.get(&c.family).is_some_and(crate::plants::generic::draws) {
            return self.solids(c);
        }
        let placed = self.model.component_placement(c);
        self.local_at(c, at).iter().map(|pc| placed.solid(pc)).collect()
    }

    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) fn pieces(&mut self, c: &Component) -> Vec<Piece> {
        let placed = self.model.component_placement(c);
        self.local(c).iter().map(|pc| placed.piece(pc)).collect()
    }
}

/// Geometry pinned for both passes of a family's plan or a project plan and its labels.
pub(crate) struct PlanShapes<'a>(Components<'a>);

impl<'a> PlanShapes<'a> {
    pub(crate) fn new(model: &'a Model, view: &crate::render::View) -> Self {
        Self(Components::for_view(model, view))
    }

    pub(crate) fn prepare<'b>(&mut self, entries: impl Iterator<Item = (&'b index::Candidate, &'b Component)>) {
        self.0.model.derived.shapes.prepare(
            self.0.model,
            &mut self.0.defaults,
            entries.filter(|(candidate, _)| candidate.forms).map(|(p, c)| (&p.key, c)),
        );
    }

    /// What the plan cuts of column `c` at height `z` ([`Components::column_cut`]), of the shapes it is drawn with.
    pub(crate) fn column_cut(&mut self, c: &Component, z: f64) -> crate::render::ColumnCut {
        self.0.column_cut(c, z)
    }

    /// Where `plane` cuts each of `c`'s pieces exactly ([`Components::exact_cuts`]).
    pub(crate) fn exact_cuts(&mut self, c: &Component, plane: &crate::family::exact_cut::Plane) -> Option<Vec<ExactCut>> {
        self.0.exact_cuts(c, plane)
    }

    fn built(&mut self, candidate: &index::Candidate, c: &Component) -> &shape::Built {
        self.0.built_for(&candidate.key, c, &candidate.placement)
    }

    pub(crate) fn local(&mut self, candidate: &index::Candidate, c: &Component) -> (Fineness, &[Piece]) {
        let built = self.built(candidate, c);
        (built.fineness, &built.pieces)
    }

    /// The plan lightens all of an underlay component's drawing, even when its forms are outside the window.
    pub(crate) fn in_underlay(&mut self, candidate: &index::Candidate, c: &Component, range: &crate::model::PlanRange) -> bool {
        let bottom = range.bottom - crate::model::TOL;
        let query = index::Query { window: None, heights: Some([range.depth, bottom]), level: None, cut: None };
        if range.depth >= bottom || !query.reaches(candidate.bounds, true) {
            return false;
        }
        let built = self.built(candidate, c);
        let top = if candidate.placement.upright {
            candidate.placement.origin[2] + built.heights.1
        } else {
            built
                .pieces
                .iter()
                .flat_map(|p| p.tris.iter().flatten())
                .map(|&p| candidate.placement.place(p)[2])
                .fold(f64::NEG_INFINITY, f64::max)
        };
        range.depth < top && range.under(top)
    }

    pub(crate) fn pieces(
        &mut self,
        candidate: &index::Candidate,
        c: &Component,
        window: Option<[f64; 4]>,
        triangles: bool,
    ) -> ((f64, f64), Vec<Piece>) {
        let none = ((f64::INFINITY, f64::NEG_INFINITY), Vec::new());
        if !candidate.forms {
            return none;
        }
        let built = self.built(candidate, c);
        let placement = &candidate.placement;
        if window.is_some()
            && let crate::bounds::Bounds::Box(b) = built.bounds
        {
            let placed = crate::bounds::place_box(placement, b, false);
            let area = index::Query { window, heights: Some([f64::NEG_INFINITY, f64::INFINITY]), level: None, cut: None };
            if !area.reaches(placed, true) {
                return none;
            }
        }
        let pieces: Vec<_> = built
            .pieces
            .iter()
            .map(|p| if triangles || !placement.upright { placement.piece(p) } else { placement.plan_piece(p) })
            .collect();
        let heights = if placement.upright {
            (placement.origin[2] + built.heights.0, placement.origin[2] + built.heights.1)
        } else {
            pieces.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), p| (lo.min(p.bottom), hi.max(p.top)))
        };
        (heights, pieces)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::Session;
    use serde_json::json;

    #[test]
    fn repeated_components_keep_their_placement_mirroring_and_instance_parameters() {
        let mut s = Session::new();
        s.execute(
            "family",
            &json!({"name": "Probe", "parameters": [{"name": "Height", "instance": true, "value": 750}],
            "types": {"A": {}}, "forms": [{"profile": [[0,0],[800,0],[800,400],[0,400]], "to": "Height"}]}),
        )
        .unwrap();
        for (angle, mirrored, params) in
            [(0, false, json!({})), (45, false, json!({})), (90, true, json!({})), (180, false, json!({"Height": 1200}))]
        {
            s.execute(
                "component",
                &json!({"family":"Probe", "at":[angle*10,1000], "angle": angle,
                "offset": 100, "mirrored":mirrored, "params": params}),
            )
            .unwrap();
        }
        let first = s.model.elements.iter().find(|(_, e)| matches!(e, crate::model::Element::Component(_))).map(|(id, _)| *id).unwrap();
        s.execute("material", &json!({"name": "Test paint", "color": [90, 120, 150]})).unwrap();
        s.execute("paint", &json!({"id": first, "face": "all", "material": "Test paint"})).unwrap();
        let mut cache = Components::new(&s.model);
        for _ in 0..2 {
            for e in s.model.elements.values() {
                if let crate::model::Element::Component(c) = e {
                    let a = s.model.component_pieces(c);
                    let b = cache.pieces(c);
                    assert_eq!(a, b);
                    let heights = a.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), p| (lo.min(p.bottom), hi.max(p.top)));
                    assert_eq!(cache.heights(c), heights);
                }
            }
        }
        let shared = SharedComponents::new(&s.model, &|| false).unwrap();
        assert_eq!(shared.shapes.len(), 3);
        assert_eq!(shared.instances.len(), 4);
        for instance in &shared.instances {
            let Some(crate::model::Element::Component(c)) = s.model.elements.get(instance.owner) else { panic!("component") };
            let placed = s.model.component_pieces(c);
            let local = &shared.shapes[instance.shape];
            let bounds = instance.bounds(shared.bounds[instance.shape].unwrap());
            assert_eq!(placed.len(), local.len());
            for (p, shape) in placed.iter().zip(local) {
                assert_eq!(p.tris, shape.tris.iter().map(|t| t.map(|q| instance.place(q))).collect::<Vec<_>>());
                for (world, local) in p.tris.iter().zip(&shape.tris) {
                    for point in world {
                        for axis in 0..3 {
                            assert!(point[axis] >= bounds[0][axis] - 1e-9 && point[axis] <= bounds[1][axis] + 1e-9);
                        }
                    }
                    let normal = |[a, b, c]: &[[f64; 3]; 3]| {
                        let u = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
                        let v = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
                        [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]]
                    };
                    let expected = instance.normal(normal(local));
                    let actual = crate::view3d::unit(normal(world));
                    for axis in 0..3 {
                        assert!((actual[axis] - expected[axis]).abs() <= expected[axis].abs().max(1.0) * 1e-9);
                    }
                }
            }
        }
    }

    #[test]
    #[ignore = "measures the large tower fixture"]
    fn shared_component_shape_count_in_the_ten_storey_tower() {
        let model = crate::sample::tower::annotated(crate::sample::tower::Plate::REFERENCE, 10).unwrap();
        let shared = SharedComponents::new(&model, &|| false).unwrap();
        let tris = |shape: &Vec<Piece>| shape.iter().map(|p| p.tris.len()).sum::<usize>();
        let unique = shared.shapes.iter().map(&tris).sum::<usize>();
        let placed = shared.instances.iter().map(|i| tris(&shared.shapes[i.shape])).sum::<usize>();
        eprintln!(
            "{} instances, {} shapes, {} placed triangles, {} unique triangles",
            shared.instances.len(),
            shared.shapes.len(),
            placed,
            unique
        );
        assert!(placed > unique * 10);
    }

    #[test]
    fn copies_differing_only_in_values_their_family_doesnt_read_share_one_shape_in_the_plan_and_the_check() {
        let mut s = Session::new();
        s.execute(
            "family",
            &json!({"name": "Probe", "parameters": [{"name": "Height", "instance": true, "value": 750}],
            "types": {"A": {}}, "forms": [{"profile": [[0,0],[800,0],[800,400],[0,400]], "to": "Height"}]}),
        )
        .unwrap();
        for k in 0..6 {
            s.execute("component", &json!({"family": "Probe", "at": [k * 1000, 0]})).unwrap();
        }
        s.execute("component", &json!({"family": "Probe", "at": [0, 5000], "params": {"Height": 1200}})).unwrap();
        let ids: Vec<_> = s
            .model
            .elements
            .iter()
            .filter(|(_, e)| matches!(e, crate::model::Element::Component(c) if c.params.is_empty()))
            .map(|(id, _)| *id)
            .collect();
        s.execute("material", &json!({"name": "Test paint", "color": [90, 120, 150]})).unwrap();
        s.execute("paint", &json!({"id": ids[0], "face": "all", "material": "Test paint"})).unwrap();
        // And each of the six its own value of a project's parameter: a bolt's name, as an IFC's copies bring.
        s.execute("parameter", &json!({"name": "Bolt Name", "kind": "text", "categories": ["component"]})).unwrap();
        for (k, id) in ids.iter().enumerate() {
            s.execute("modify", &json!({"id": id, "params": {"Bolt Name": format!("BOLTM{k}")}})).unwrap();
        }
        let model = &*s.model;
        let distinct: std::collections::BTreeSet<String> = ids
            .iter()
            .filter_map(|id| match model.elements.get(*id) {
                Some(crate::model::Element::Component(c)) => Some(serde_json::to_string(&c.params).unwrap()),
                _ => None,
            })
            .collect();
        assert_eq!(distinct.len(), 6);
        let mut cache = Components::new(model);
        for e in model.elements.values() {
            if let crate::model::Element::Component(c) = e {
                assert_eq!(cache.pieces(c), model.component_pieces(c));
            }
        }
        // Two shapes, as the 3D view has: the six alike, and the taller one.
        assert_eq!(cache.defaults.len(), 2);
        assert_eq!(SharedComponents::new(model, &|| false).unwrap().shapes.len(), 2);
        // The check builds each shape once by the same key: two of them.
        let keys: std::collections::BTreeSet<Key> = model
            .elements
            .values()
            .filter_map(|e| match e {
                crate::model::Element::Component(c) => Some(model.shape_key(c)),
                _ => None,
            })
            .collect();
        assert_eq!(keys.len(), 2);
        model.check().unwrap();
    }

    #[test]
    fn a_tilted_components_heights_and_outline_in_the_plan_are_those_of_its_placed_pieces() {
        let mut s = Session::new();
        s.execute(
            "family",
            &json!({"name": "Probe", "types": {"A": {}},
            "forms": [{"profile": [[0,0],[800,0],[800,400],[0,400]], "to": 300}, {"circle": {"centre": [400, 200], "radius": 90}, "from": 300, "to": 900}]}),
        )
        .unwrap();
        for k in 0..4 {
            s.execute("component", &json!({"family": "Probe", "at": [k * 2000, 500], "angle": 30 * k, "mirrored": k == 3})).unwrap();
        }
        let mut model = (*s.model).clone();
        let h = std::f64::consts::FRAC_1_SQRT_2;
        let tilts = [
            [[1.0, 0.0, 0.0], [0.0, -1.0, 0.0]],
            [[0.0, 0.0, 1.0], [1.0, 0.0, 0.0]],
            [[h, 0.0, h], [-h, 0.0, h]],
            [[0.6, 0.8, 0.0], [0.0, 0.0, -1.0]],
        ];
        let ids: Vec<_> =
            model.elements.iter().filter(|(_, e)| matches!(e, crate::model::Element::Component(_))).map(|(id, _)| *id).collect();
        for (id, tilt) in ids.iter().zip(tilts) {
            if let Some(crate::model::Element::Component(c)) = model.elements.get_mut(*id) {
                c.tilt = Some(tilt);
            }
        }
        model.check().unwrap();
        let mut cache = Components::new(&model);
        for _ in 0..2 {
            for id in &ids {
                let Some(crate::model::Element::Component(c)) = model.elements.get(*id) else { panic!("component") };
                assert!(!model.component_placement(c).upright);
                let placed = model.component_pieces(c);
                let heights = placed.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), p| (lo.min(p.bottom), hi.max(p.top)));
                assert_eq!(cache.heights(c), heights);
                assert_eq!(cache.outlines(c), placed.iter().flat_map(|p| p.outline.clone()).collect::<Vec<_>>());
            }
        }
    }

    #[test]
    fn a_components_solids_for_the_3d_view_are_its_placed_pieces_without_their_outline() {
        let mut s = Session::new();
        s.execute(
            "family",
            &json!({"name": "Probe", "types": {"A": {}},
            "forms": [{"profile": [[0,0],[800,0],[800,400],[0,400]], "to": 300}, {"circle": {"centre": [400, 200], "radius": 90}, "from": 300, "to": 900}]}),
        )
        .unwrap();
        for k in 0..4 {
            s.execute("component", &json!({"family": "Probe", "at": [k * 2000, 500], "angle": 30 * k, "mirrored": k == 3})).unwrap();
        }
        let mut model = (*s.model).clone();
        let ids: Vec<_> =
            model.elements.iter().filter(|(_, e)| matches!(e, crate::model::Element::Component(_))).map(|(id, _)| *id).collect();
        // Two lying, two upright.
        for (id, tilt) in ids.iter().zip([[[1.0, 0.0, 0.0], [0.0, -1.0, 0.0]], [[0.0, 0.0, 1.0], [1.0, 0.0, 0.0]]]) {
            if let Some(crate::model::Element::Component(c)) = model.elements.get_mut(*id) {
                c.tilt = Some(tilt);
            }
        }
        model.check().unwrap();
        let mut cache = Components::new(&model);
        for id in &ids {
            let Some(crate::model::Element::Component(c)) = model.elements.get(*id) else { panic!("component") };
            let placed = model.component_pieces(c);
            let solids = cache.solids(c);
            assert_eq!(solids.len(), placed.len());
            for (a, b) in solids.iter().zip(&placed) {
                assert_eq!((&a.tris, &a.caps, a.round, &a.vis, &a.material), (&b.tris, &b.caps, b.round, &b.vis, &b.material));
            }
        }
    }
}

/// Refined shapes shared by views of one family-map generation. A component edit changes its key, while
/// editing a family starts a new generation. Evict the least recently used shapes first to stay within
/// [`GENERATIONS`] generations and [`FINE_SHAPES_BYTES`] bytes.
struct Kept {
    families: crate::shared::Identity<BTreeMap<String, crate::family::Family>>,
    shapes: HashMap<(Arc<Key>, Fineness), Shape>,
    used: u64,
}

/// A shape kept: its pieces, about how many bytes they take, and when it was last used.
type Shape = (Arc<shape::Built>, usize, u64);

const GENERATIONS: usize = 4;
pub(crate) const FINE_SHAPES_BYTES: usize = 256 << 20;

/// The generations kept, a clock that marks each use, and the bytes they hold, counted as shapes come and go.
struct Store {
    generations: Vec<Kept>,
    clock: u64,
    bytes: usize,
}

static KEPT: Mutex<Store> = Mutex::new(Store { generations: Vec::new(), clock: 0, bytes: 0 });

/// What the cross-check measures the recipe's cuts by ([`crate::oracle_tests`]).
#[cfg(test)]
impl Components<'_> {
    /// Each of `c`'s pieces' exact solids, in its family's axes, as [`Components::exact_cuts`] cuts them; and `plane` there.
    pub(crate) fn exact_solids(
        &mut self,
        c: &Component,
        plane: &crate::family::exact_cut::Plane,
    ) -> (Vec<Option<Vec<crate::family::exact::Exact>>>, Option<crate::family::exact_cut::Plane>) {
        let (model, key) = (self.model, exact_key(self.model, c));
        let shape = Arc::clone(
            self.exact.entry(key).or_insert_with_key(|key| model.derived.exact(&model.families, key, || ExactShape::of(model, c))),
        );
        (shape.pieces.iter().map(|p| p.solids.clone()).collect(), in_family(&model.component_placement(c), c.mirrored, plane))
    }
}

/// `plane` (in the model's axes) in the axes of the family a copy placed by `placed` is of, mirrored if it is: the same
/// plane, its `(u, v)` the same points. None where the placement's axes aren't each a unit long and square to the others.
fn in_family(
    placed: &crate::hosting::Placement,
    mirrored: bool,
    plane: &crate::family::exact_cut::Plane,
) -> Option<crate::family::exact_cut::Plane> {
    let a = placed.axes;
    let dot = |p: [f64; 3], q: [f64; 3]| p[0] * q[0] + p[1] * q[1] + p[2] * q[2];
    let square = (0..3).all(|i| (0..3).all(|j| (dot(a[i], a[j]) - if i == j { 1.0 } else { 0.0 }).abs() < 1e-9));
    if !square {
        return None;
    }
    // Mirrored, its pieces' y turns about its x ([`Model::try_component_family_pieces`]).
    let flip = |p: [f64; 3]| if mirrored { [p[0], -p[1], p[2]] } else { p };
    let way = |d: [f64; 3]| flip([dot(d, a[0]), dot(d, a[1]), dot(d, a[2])]);
    let o = plane.origin;
    let point = way([o[0] - placed.origin[0], o[1] - placed.origin[1], o[2] - placed.origin[2]]);
    Some(crate::family::exact_cut::Plane { origin: point, x: way(plane.x), y: way(plane.y) })
}

#[cfg(test)]
thread_local! {
    static DEFAULT_BUILDS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    static FINE_BUILDS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[cfg(test)]
thread_local! {
    static COARSE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Render the reference drawing at default tolerance on this thread.
#[cfg(test)]
pub(crate) fn without_fineness<T>(f: impl FnOnce() -> T) -> T {
    struct Back(bool);
    impl Drop for Back {
        fn drop(&mut self) {
            COARSE.with(|c| c.set(self.0));
        }
    }
    let _back = Back(COARSE.with(|c| c.replace(true)));
    f()
}

/// How many components this thread has built finer than the default, not finding them kept.
#[cfg(test)]
pub(crate) fn fine_builds() -> usize {
    FINE_BUILDS.with(std::cell::Cell::get)
}

/// Component builds on the current thread, at both default and finer tolerances.
#[cfg(test)]
pub(crate) fn builds() -> usize {
    DEFAULT_BUILDS.with(std::cell::Cell::get) + fine_builds()
}

/// Whether a generation of `families` is kept.
#[cfg(test)]
pub(crate) fn keeps(families: &crate::shared::Identity<BTreeMap<String, crate::family::Family>>) -> bool {
    KEPT.lock().is_ok_and(|k| k.generations.iter().any(|g| g.families.is(families)))
}

/// The bytes kept, as counted and as summed afresh.
#[cfg(test)]
pub(crate) fn kept_bytes() -> (usize, usize) {
    KEPT.lock().map_or((0, 0), |k| (k.bytes, k.generations.iter().flat_map(|g| g.shapes.values()).map(|(_, b, _)| *b).sum()))
}

fn kept(model: &Model, key: &(Arc<Key>, Fineness)) -> Option<Arc<shape::Built>> {
    let mut guard = KEPT.lock().ok()?;
    let Store { generations, clock, .. } = &mut *guard;
    *clock += 1;
    let now = *clock;
    let g = generations.iter_mut().find(|g| g.families.is_of(&model.families))?;
    g.used = now;
    let (pieces, _, used) = g.shapes.get_mut(key)?;
    *used = now;
    Some(Arc::clone(pieces))
}

fn keep(model: &Model, key: &(Arc<Key>, Fineness), pieces: &Arc<shape::Built>) {
    let Ok(mut guard) = KEPT.lock() else { return };
    let Store { generations, clock, bytes: total } = &mut *guard;
    *clock += 1;
    let now = *clock;
    let held = |g: &Kept| g.shapes.values().map(|(_, b, _)| *b).sum::<usize>();
    // The generations of models gone (closed, or a family editor's drag a step behind): nothing can ask for them again.
    generations.retain(|g| {
        let alive = g.families.alive();
        if !alive {
            *total -= held(g);
        }
        alive
    });
    let bytes = shape::charge(&key.0, pieces);
    if !generations.iter().any(|g| g.families.is_of(&model.families)) {
        if generations.len() >= GENERATIONS
            && let Some(oldest) = (0..generations.len()).min_by_key(|i| generations[*i].used)
        {
            *total -= held(&generations.swap_remove(oldest));
        }
        generations.push(Kept { families: model.families.identity(), shapes: HashMap::new(), used: now });
    }
    if let Some(g) = generations.iter_mut().find(|g| g.families.is_of(&model.families)) {
        g.used = now;
        if let Some((_, was, _)) = g.shapes.insert(key.clone(), (Arc::clone(pieces), bytes, now)) {
            *total -= was;
        }
        *total += bytes;
    }
    // Over the budget: the least lately used shapes go, of every generation, until a quarter of it is free.
    if *total > FINE_SHAPES_BYTES {
        let mut by_use: Vec<(u64, usize, (Arc<Key>, Fineness))> =
            generations.iter().enumerate().flat_map(|(i, g)| g.shapes.iter().map(move |(k, (_, _, u))| (*u, i, k.clone()))).collect();
        by_use.sort_by_key(|(u, ..)| *u);
        for (_, i, k) in by_use {
            if *total <= FINE_SHAPES_BYTES / 4 * 3 {
                break;
            }
            if let Some((_, b, _)) = generations.get_mut(i).and_then(|g| g.shapes.remove(&k)) {
                *total -= b;
            }
        }
    }
}
