//! IFC import: an IFC2x3 or IFC4 file, as Revit, other BIM tools and BIMCraft itself write them,
//! read into a model. Storeys become levels. Walls, straight or curved, and the doors and windows
//! in them, floors (level or sloped), ceilings, rooms, columns, grids, stairs and ramps of straight
//! flights with landings between them, railings that have an axis, and roofs (flat, or pitched
//! over a rectangle) come in as BIMCraft elements, each measured from its
//! geometry: an extruded profile, a Brep or a triangle mesh alike, so how a file describes an
//! element doesn't matter. A wall cut to a roof over it comes in attached to it; the openings
//! through floors, ceilings and roofs, as shafts.
//! What BIMCraft has no element for, or what breaks one of its rules, is left out and listed.
//! Phases and design options come back from the property sets BIMCraft writes them in, `ifc::PHASING`.

use bimcraft_i18n::{msg, ui_msg};
use rayon::prelude::*;

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::f64::consts::PI;
use std::sync::Arc;

use crate::commands::{Numbering, micron, next_number, tidy};
use crate::family::{
    Category, Connector, ConnectorKind, ConnectorSystem, Expr, Family, Flow, Form, IfcClass, Load, MAX_TRIANGLES, Parameter,
};
use crate::geom::{self, P2};
use crate::library::Kind;
use crate::memory::Budget;
use crate::model::{
    Ceiling, CeilingType, Classification, Column, ColumnType, Component, Element, Extrusion, FIRST_ID, Floor, FloorType, Function, Grid,
    Guid, Id, Justify, Landing, Layer, Level, Location, MAX_COORD, MAX_LAYERS, MAX_POINTS, MAX_PROJECT_PARAMETERS, MAX_TEXT, Mass, Model,
    Opening, OpeningType, PARAMETER_CATEGORIES, ParameterKind, ProjectParameter, Railing, RailingType, Ramp, Rebar, Roof, RoofType, Room,
    RoomSeparator, Run, RunType, Shaft, Side, Stair, TOL, Wall, WallType, culprit, heading,
};
use crate::phasing;
use crate::stairs;
use crate::step::{self, Entity, File, V};
use crate::view3d::{P3, add, cross, dot, mul, sub, unit};
use crate::walls::{self, Axis, Plane};
use serde_json::json;

mod shapes;

/// What a product whose body builds nothing is left out with; where the reader knows why, the note says that too.
const NO_BODY: &str = "it has no body BIMCraft can read";

/// The most project parameter values an import reads: a set related to many elements hands each
/// all its values.
const MAX_VALUES: usize = 1_000_000;

/// The most generic families of one name an import makes, each of another IFC class.
const MAX_NAMESAKES: usize = 100;

/// Faces of a body item, with the look they are drawn in.
type LookedFaces = (Option<Look>, Vec<Vec<P3>>);

/// How deep an import follows what an element is part of.
const MAX_DEPTH: usize = 16;

/// What never comes in as a generic component: openings and the other features, virtual elements, annotations, spatial
/// elements, grids and ports (the structural analysis model's items besides).
const NOT_GENERIC: &[&str] = &[
    "IFCOPENINGELEMENT",
    "IFCOPENINGSTANDARDCASE",
    "IFCVOIDINGFEATURE",
    "IFCPROJECTIONELEMENT",
    "IFCSURFACEFEATURE",
    "IFCEARTHWORKSCUT",
    "IFCVIRTUALELEMENT",
    "IFCANNOTATION",
    "IFCGRID",
    "IFCDISTRIBUTIONPORT",
    "IFCPORT",
    "IFCALIGNMENT",
    "IFCREFERENT",
    "IFCSITE",
    "IFCBUILDING",
    "IFCBUILDINGSTOREY",
    "IFCSPACE",
    "IFCSPATIALZONE",
    "IFCEXTERNALSPATIALELEMENT",
    "IFCFACILITY",
    "IFCFACILITYPART",
    "IFCFACILITYPARTCOMMON",
    "IFCBRIDGE",
    "IFCBRIDGEPART",
    "IFCROAD",
    "IFCROADPART",
    "IFCRAILWAY",
    "IFCRAILWAYPART",
    "IFCMARINEFACILITY",
    "IFCMARINEPART",
];

/// The predefined types of an `IfcMember` that frames, as a beam does: what comes in as a beam where it runs along a line. A
/// mullion, a plate, a post, a stud, a stringer and a user's own type stay what they are.
const FRAMING: &[&str] = &["BRACE", "STRUT", "CHORD", "COLLAR", "PURLIN", "RAFTER", "MEMBER", "STIFFENING_MEMBER"];

/// The spatial elements an element may be part of, which make it no part of another element.
const SPATIAL: &[&str] = &["IFCSITE", "IFCBUILDING", "IFCBUILDINGSTOREY", "IFCSPACE", "IFCFACILITY", "IFCFACILITYPART"];

/// A model read from an IFC file: its schema, what was left out and why, and how far it was moved
/// to bring it near the origin.
pub struct Imported {
    pub model: Model,
    pub schema: String,
    pub skipped: Vec<String>,
    pub moved: Option<P2>,
}

fn real(v: Option<&V>) -> Option<f64> {
    let x = match v? {
        V::Real(x) => *x,
        V::Int(i) => *i as f64,
        V::Typed(_, inner) => return real(Some(inner)),
        _ => return None,
    };
    x.is_finite().then_some(x)
}

fn text(v: Option<&V>) -> Option<&str> {
    match v? {
        V::Str(s) => Some(s.trim()).filter(|s| !s.is_empty()),
        V::Typed(_, inner) => text(Some(inner)),
        _ => None,
    }
}

fn reference(v: Option<&V>) -> Option<u64> {
    match v? {
        V::Ref(r) => Some(*r),
        _ => None,
    }
}

fn list(v: Option<&V>) -> &[V] {
    match v {
        Some(V::List(l)) => l,
        _ => &[],
    }
}

fn refs(v: Option<&V>) -> Vec<u64> {
    list(v).iter().filter_map(|x| reference(Some(x))).collect()
}

/// The property sets of some names on a file's products, each set read once: its properties by name (the first of each
/// name), and for each product of the file the sets on it, in the order the file relates them, each once. A set on many
/// products, or related by many relations, is held once, and a product the file doesn't have is passed over, so what this
/// holds grows with the file and never with its products times a set's properties, which a small hostile file could make
/// as many as memory holds.
struct PropertySets<'a> {
    sets: Vec<HashMap<&'a str, &'a Entity>>,
    on: HashMap<u64, Vec<usize>>,
}

impl<'a> PropertySets<'a> {
    /// The sets called one of `called` that the relations `rels` (`IfcRelDefinesByProperties`) put on products.
    fn read(r: &Reader<'a>, rels: &[u64], called: &[&str]) -> Self {
        let (mut sets, mut index, mut on, mut paired) =
            (Vec::new(), HashMap::<u64, usize>::new(), HashMap::<u64, Vec<usize>>::new(), HashSet::<(u64, usize)>::new());
        for rel in rels.iter().filter_map(|id| r.get(*id)) {
            let Some(at) = reference(rel.args.get(5)) else { continue };
            let Some(set) = r.get(at).filter(|x| x.name == "IFCPROPERTYSET" && text(x.args.get(2)).is_some_and(|n| called.contains(&n)))
            else {
                continue;
            };
            let k = *index.entry(at).or_insert_with(|| {
                let mut props = HashMap::new();
                for p in refs(set.args.get(4)).into_iter().filter_map(|id| r.get(id)) {
                    if let Some(name) = text(p.args.first()) {
                        props.entry(name).or_insert(p);
                    }
                }
                sets.push(props);
                sets.len() - 1
            });
            for product in refs(rel.args.get(4)) {
                if r.get(product).is_some() && paired.insert((product, k)) {
                    on.entry(product).or_default().push(k);
                }
            }
        }
        PropertySets { sets, on }
    }

    /// Whether `product` has any of the sets.
    fn has(&self, product: u64) -> bool {
        self.on.contains_key(&product)
    }

    /// The products of the file that have one of the sets.
    fn products(&self) -> impl Iterator<Item = u64> + '_ {
        self.on.keys().copied()
    }

    /// What the sets on `product` say of `name`: the property of that name of the first of them that has one.
    fn said(&self, product: u64, name: &str) -> Option<&'a Entity> {
        self.on.get(&product)?.iter().find_map(|k| self.sets.get(*k)?.get(name).copied())
    }
}

fn enumeration(v: Option<&V>) -> Option<&str> {
    match v? {
        V::Enum(e) => Some(e),
        _ => None,
    }
}

/// A list of whole numbers: indices, 1 first.
fn indices(v: Option<&V>) -> Vec<usize> {
    match v {
        Some(V::Typed(_, inner)) => indices(Some(inner)),
        Some(V::List(l)) => l
            .iter()
            .filter_map(|x| match x {
                V::Int(i) => usize::try_from(*i).ok(),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    }
}

/// `text` cut to what a name may hold.
fn clip(text: &str) -> String {
    text.trim().chars().take(MAX_TEXT).collect()
}

/// The categories whose products a structural program names with marks (V1, P1, L1). Not a stair: BIMCraft names its own
/// "Stair", with no type behind the name to tell it by.
const MARKED: [&str; 6] = ["beam", "column", "structuralcolumn", "footing", "stripfooting", "floor"];

/// A property's name as a project parameter's: what a formula can say, each character it can't made a space.
/// How a value read from a file comes in as a project parameter's: the property set it came in (none: the project's own), the
/// classification system it is a code of, and whether it is a type's, which its occurrences' own values of the name win over.
#[derive(Clone, Copy, Default)]
struct How<'a> {
    set: Option<&'a str>,
    classification: Option<&'a Classification>,
    weak: bool,
}

pub(crate) fn parameter_name(raw: &str) -> Option<String> {
    let spaced: String = raw.chars().map(|c| if c.is_alphanumeric() || c == '_' { c } else { ' ' }).collect();
    Some(spaced.split_whitespace().collect::<Vec<_>>().join(" ")).filter(|n| crate::family::nameable(n))
}

/// A number as a name shows it: to the hundredth, without trailing zeros.
fn num(x: f64) -> String {
    format!("{}", (x * 100.0).round() / 100.0 + 0.0)
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Frame {
    o: P3,
    x: P3,
    y: P3,
    z: P3,
}

const WORLD: Frame = Frame { o: [0.0; 3], x: [1.0, 0.0, 0.0], y: [0.0, 1.0, 0.0], z: [0.0, 0.0, 1.0] };

impl Frame {
    fn at(&self, p: P3) -> P3 {
        add(self.o, self.dir(p))
    }

    fn dir(&self, d: P3) -> P3 {
        add(add(mul(self.x, d[0]), mul(self.y, d[1])), mul(self.z, d[2]))
    }

    /// `local`, given in this frame's terms, in its parent's.
    fn then(&self, local: Frame) -> Frame {
        Frame { o: self.at(local.o), x: self.dir(local.x), y: self.dir(local.y), z: self.dir(local.z) }
    }

    /// The frame that takes this one's parent's points into its own terms: this one undone, its axes being square and of unit
    /// length (as `orthonormal` makes them).
    fn undone(&self) -> Frame {
        let (x, y, z) = (self.x, self.y, self.z);
        Frame {
            o: [-dot(self.o, x), -dot(self.o, y), -dot(self.o, z)],
            x: [x[0], y[0], z[0]],
            y: [x[1], y[1], z[1]],
            z: [x[2], y[2], z[2]],
        }
    }
}

/// Axes at `o`: along `z`, and `x` turned square to it.
fn orthonormal(o: P3, x: P3, z: P3) -> Frame {
    let z = if dot(z, z) > 1e-18 { unit(z) } else { [0.0, 0.0, 1.0] };
    let square = |v: P3| sub(v, mul(z, dot(v, z)));
    let x = if dot(square(x), square(x)) > 1e-12 {
        unit(square(x))
    } else {
        unit(square(if z[0].abs() < 0.9 { [1.0, 0.0, 0.0] } else { [0.0, 1.0, 0.0] }))
    };
    Frame { o, x, y: cross(z, x), z }
}

/// A polygon's normal, by Newell's method: as long as the polygon's area, twice over.
fn newell(f: &[P3]) -> P3 {
    f.iter().zip(f.iter().cycle().skip(1)).fold([0.0; 3], |n, (a, b)| add(n, cross(*a, *b)))
}

fn normal(f: &[P3]) -> P3 {
    let n = newell(f);
    if dot(n, n) > 1e-12 { unit(n) } else { [0.0; 3] }
}

fn area3(f: &[P3]) -> f64 {
    dot(newell(f), newell(f)).sqrt() / 2.0
}

/// How thick a closed body is, plumb, on average over its outline in plan less its holes: what it holds over that area.
/// Zero when it holds nothing or has no area.
fn mean_depth(faces: &[Vec<P3>], outer: &[P2], holes: &[Vec<P2>]) -> f64 {
    // The divergence theorem: each face fanned into triangles, each with the origin a tetrahedron, signed by how it turns.
    let six: f64 = faces
        .iter()
        .filter_map(|f| {
            let first = *f.first()?;
            Some(f.windows(2).skip(1).map(|w| dot(first, cross(w[0], w[1]))).sum::<f64>())
        })
        .sum();
    let area = geom::area(outer).abs() - holes.iter().map(|h| geom::area(h).abs()).sum::<f64>();
    let depth = (six / 6.0).abs() / area;
    if depth.is_finite() && area > 0.0 { depth } else { 0.0 }
}

/// A ring and its copy `up` from it, as faces turned out.
fn prism(out: &mut Vec<Vec<P3>>, mut bottom: Vec<P3>, up: P3) {
    // Counter-clockwise round `up`, so its faces turn out whichever way its profile ran.
    if dot(newell(&bottom), up) < 0.0 {
        bottom.reverse();
    }
    let top: Vec<P3> = bottom.iter().map(|p| add(*p, up)).collect();
    for ((a, b), (c, d)) in bottom.iter().zip(&top).zip(bottom.iter().zip(&top).cycle().skip(1)) {
        out.push(vec![*a, *c, *d, *b]);
    }
    out.push(bottom.into_iter().rev().collect());
    out.push(top);
}

/// Points less repeats in a row and the closing repeat of the first.
fn open(mut pts: Vec<P2>) -> Vec<P2> {
    pts.dedup_by(|a, b| a.dist(*b) < 1e-6);
    if pts.len() > 1 && pts.first().zip(pts.last()).is_some_and(|(a, b)| a.dist(*b) < 1e-6) {
        pts.pop();
    }
    pts
}

/// The same corner to a tenth of a millimetre, ordered south-west first.
fn loop_key(p: P2) -> (i64, i64) {
    ((p.1 * 10.0).round() as i64, (p.0 * 10.0).round() as i64)
}

/// The loops the edges of `faces` no two share make, each face turned counter-clockwise in plan: a
/// region's outline counter-clockwise, its holes clockwise. An edge with another face's corner on it
/// is two edges, there. Each loop starts at its south-west corner, and they come in that order: as
/// the same file reads the same.
fn loops<'a>(faces: impl Iterator<Item = &'a Vec<P3>>) -> Vec<Vec<P2>> {
    // Points by y, then x: in order, south-west first.
    type K = (i64, i64);
    let key = loop_key;
    let rings: Vec<Vec<P2>> = faces
        .map(|f| {
            let ring: Vec<P2> = f.iter().map(|p| P2(p[0], p[1])).collect();
            if geom::area(&ring) < 0.0 { ring.into_iter().rev().collect() } else { ring }
        })
        .collect();
    // ponytail: every corner against every edge, fine for a roof's or a slab's faces.
    let corners: Vec<P2> = rings.iter().flatten().copied().collect();
    let mut edges: BTreeMap<(K, K), P2> = BTreeMap::new();
    for ring in &rings {
        for (a, b) in geom::ring_edges(ring) {
            let mut on: Vec<(f64, P2)> = corners
                .iter()
                .filter(|p| geom::dist_to_segment(**p, a, b) < 0.05 && p.dist(a) > 0.05 && p.dist(b) > 0.05)
                .map(|p| (geom::param_on_segment(*p, a, b), *p))
                .collect();
            on.sort_by(|x, y| x.0.total_cmp(&y.0));
            let pts: Vec<P2> = std::iter::once(a).chain(on.into_iter().map(|(_, p)| p)).chain(std::iter::once(b)).collect();
            for w in pts.windows(2) {
                let &[a, b] = w else { continue };
                let (ka, kb) = (key(a), key(b));
                // An edge two faces share runs both ways, and lies inside the outline.
                if ka != kb && edges.remove(&(kb, ka)).is_none() {
                    edges.insert((ka, kb), a);
                }
            }
        }
    }
    let mut next: BTreeMap<K, (K, P2)> = edges.into_iter().map(|((ka, kb), a)| (ka, (kb, a))).collect();
    let mut out = Vec::new();
    while let Some(&start) = next.keys().next() {
        let (mut ring, mut k) = (Vec::new(), start);
        while let Some((kb, a)) = next.remove(&k) {
            ring.push(a);
            k = kb;
        }
        if ring.len() >= 3 {
            out.push(ring);
        }
    }
    out
}

/// The outline of the faces facing up, or down, whose points all lie within half a millimetre of
/// `on`, a level or sloped plane: the largest of their loops, its corners counter-clockwise; and
/// the holes in it, clockwise.
fn outline(faces: &[Vec<P3>], on: Plane, up: bool) -> Option<geom::Region> {
    let picked = faces.iter().filter(|f| {
        let n = normal(f);
        f.len() >= 3 && f.iter().all(|p| (p[2] - on.at(P2(p[0], p[1]))).abs() <= 0.5) && n[2].abs() >= 0.2 && (n[2] > 0.0) == up
    });
    let mut rings: Vec<Vec<P2>> = loops(picked).into_iter().map(|l| geom::corners(&l)).filter(|l| l.len() >= 3).collect();
    rings.sort_by(|a, b| geom::area(b).abs().total_cmp(&geom::area(a).abs()));
    let mut rings = rings.into_iter();
    let mut ring = rings.next()?;
    if geom::area(&ring) < 0.0 {
        ring.reverse();
    }
    let holes = rings.filter(|h| geom::area(h) < 0.0 && h.iter().all(|p| geom::contains(&ring, *p))).collect();
    Some(geom::Region { outer: ring, holes })
}

/// A slab's top, sloped or level: the plane of its largest face turned up, and its outline in
/// plan and the holes in it; and how far its underside, the plane of its largest face turned down,
/// lies below it, plumb.
fn top_of(faces: &[Vec<P3>]) -> Option<(Plane, geom::Region, f64)> {
    let largest = |up: bool| {
        faces
            .iter()
            .filter(|f| f.len() >= 3 && normal(f)[2].abs() > 0.2 && (normal(f)[2] > 0.0) == up)
            .max_by(|a, b| area3(a).total_cmp(&area3(b)))
    };
    let (top, under) = (Plane::of(largest(true)?)?, Plane::of(largest(false)?)?);
    let shape = outline(faces, top, true)?;
    let q = *shape.outer.first()?;
    Some((top, shape, top.at(q) - under.at(q)))
}

/// A slab's top that isn't one plane, as a shape reads it (MOD-16).
struct ShapedTop {
    /// Its highest point's height.
    high: f64,
    /// The outline in plan of its faces turned up, and the holes in it.
    region: geom::Region,
    /// Each corner of those faces under `high`, or inside the outline: a point, with how far under it lies.
    points: Vec<(P2, f64)>,
    /// Each edge two of them share at an angle.
    creases: Vec<(P2, P2)>,
    /// How thick it is under its highest corner, plumb.
    depth: f64,
    /// The corners of its faces turned up, which the shape must meet.
    corners: Vec<P3>,
    /// Whether its underside is level: a layer of it tapers.
    level_under: bool,
}

/// What a terrain's body is: its top as a surface, each corner once, and how it is closed under it.
struct Terrain {
    points: Vec<P3>,
    triangles: Vec<[u32; 3]>,
    /// How thick it is on average, where its body is a closed solid; none, an open surface.
    depth: Option<f64>,
}

/// The faces of a terrain's body read as ground: of a closed solid, the faces turned up, which must lie side by side in
/// plan; of an open surface, every face that is not upright. An error says why it is no ground a toposolid or a
/// toposurface can hold.
fn terrain(faces: &[Vec<P3>]) -> Result<Terrain, &'static str> {
    let tris: Vec<[P3; 3]> = faces.iter().flat_map(|f| triangles(f)).collect();
    if tris.is_empty() {
        return Err("it has no faces");
    }
    if tris.len() > 2 * crate::site::toposurface::MAX_TIN_POINTS {
        return Err("it has more triangles than a toposurface holds");
    }
    // Every corner once, to the hundredth of a millimetre; an edge two triangles share closes the body there.
    let mut place: HashMap<[i64; 3], u32> = HashMap::new();
    let mut points: Vec<P3> = Vec::new();
    let mut indexed: Vec<[u32; 3]> = Vec::with_capacity(tris.len());
    for tri in &tris {
        indexed.push(tri.map(|p| {
            let next = points.len() as u32;
            *place.entry(p.map(|v| (v * 100.0).round() as i64)).or_insert_with(|| {
                points.push(p);
                next
            })
        }));
    }
    let mut edges: HashMap<(u32, u32), u32> = HashMap::new();
    for t in indexed.iter().filter(|t| t[0] != t[1] && t[1] != t[2] && t[0] != t[2]) {
        for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
            *edges.entry((a.min(b), a.max(b))).or_default() += 1;
        }
    }
    let closed = !edges.is_empty() && edges.values().all(|n| *n == 2);
    let up = |tri: &[P3; 3]| normal(tri)[2];
    let top: Vec<usize> = (0..tris.len())
        .filter(|i| tris.get(*i).is_some_and(|t| if closed { up(t) > 0.1 } else { up(t).abs() > 0.1 }))
        .filter(|i| indexed.get(*i).is_some_and(|t| t[0] != t[1] && t[1] != t[2] && t[0] != t[2]))
        .collect();
    if top.is_empty() {
        return Err("it has no face turned up");
    }
    // The top's own corners, named anew.
    let mut renamed: HashMap<u32, u32> = HashMap::new();
    let mut kept: Vec<P3> = Vec::new();
    let triangles: Vec<[u32; 3]> = top
        .iter()
        .filter_map(|i| indexed.get(*i))
        .map(|t| {
            t.map(|k| {
                let next = kept.len() as u32;
                *renamed.entry(k).or_insert_with(|| {
                    kept.push(points.get(k as usize).copied().unwrap_or_default());
                    next
                })
            })
        })
        .collect();
    let flat = |t: &[u32; 3]| geom::area(&t.map(|k| kept.get(k as usize).map_or(P2(0.0, 0.0), |p| P2(p[0], p[1])))).abs() < 1e-3;
    let triangles: Vec<[u32; 3]> = triangles.into_iter().filter(|t| !flat(t)).collect();
    if triangles.is_empty() {
        return Err("its top has no area in plan");
    }
    let area: f64 =
        triangles.iter().map(|t| geom::area(&t.map(|k| kept.get(k as usize).map_or(P2(0.0, 0.0), |p| P2(p[0], p[1])))).abs()).sum();
    // A closed body's volume, by the tetrahedra its triangles make with the origin.
    let volume: f64 = tris.iter().map(|[a, b, c]| dot(*a, cross(*b, *c)) / 6.0).sum::<f64>().abs();
    let depth = closed.then(|| volume / area.max(1.0)).filter(|d| d.is_finite() && *d > 0.0);
    if closed && depth.is_none() {
        return Err("its body encloses no volume");
    }
    Ok(Terrain { points: kept, triangles, depth })
}

/// A slab's top that isn't one plane, as a shape reads it. None when its faces turned up lie in one plane, or it has none.
fn shaped_top(faces: &[Vec<P3>]) -> Option<ShapedTop> {
    let up: Vec<&Vec<P3>> = faces.iter().filter(|f| f.len() >= 3 && normal(f)[2] >= 0.2).collect();
    let plane = Plane::of(up.iter().max_by(|a, b| area3(a).total_cmp(&area3(b)))?)?;
    if up.iter().flat_map(|f| f.iter()).all(|p| (p[2] - plane.at(P2(p[0], p[1]))).abs() <= 0.5) {
        return None;
    }
    let mut rings: Vec<Vec<P2>> = loops(up.iter().copied()).into_iter().map(|l| geom::corners(&l)).filter(|l| l.len() >= 3).collect();
    rings.sort_by(|a, b| geom::area(b).abs().total_cmp(&geom::area(a).abs()));
    let mut rings = rings.into_iter();
    let mut outer = rings.next()?;
    if geom::area(&outer) < 0.0 {
        outer.reverse();
    }
    let holes: Vec<Vec<P2>> = rings.filter(|h| geom::area(h) < 0.0 && h.iter().all(|p| geom::contains(&outer, *p))).collect();
    let high = up.iter().flat_map(|f| f.iter()).map(|p| p[2]).fold(f64::NEG_INFINITY, f64::max);
    let corner = |q: P2| outer.iter().chain(holes.iter().flatten()).any(|c| c.dist(q) <= 0.5);
    let mut points: Vec<(P2, f64)> = Vec::new();
    for p in up.iter().flat_map(|f| f.iter()) {
        let (q, z) = (P2(p[0], p[1]), p[2] - high);
        if (z.abs() > 0.05 || !corner(q)) && !points.iter().any(|(r, _)| r.dist(q) <= 0.5) {
            points.push((q, z));
        }
    }
    // A crease: an edge two faces turned up share, their planes apart.
    let key = |p: &P3| ((p[0] * 10.0).round() as i64, (p[1] * 10.0).round() as i64);
    type Ends = ((i64, i64), (i64, i64));
    let mut edges: BTreeMap<Ends, (P2, P2, Vec<P3>)> = BTreeMap::new();
    for f in &up {
        let n = normal(f);
        for (a, b) in f.iter().zip(f.iter().cycle().skip(1)) {
            let k = if key(a) <= key(b) { (key(a), key(b)) } else { (key(b), key(a)) };
            edges.entry(k).or_insert_with(|| (P2(a[0], a[1]), P2(b[0], b[1]), Vec::new())).2.push(n);
        }
    }
    let creases = edges
        .into_values()
        .filter(|(a, b, ns)| a.dist(*b) > 1.0 && ns.len() == 2 && dot(ns[0], ns[1]) < 1.0 - 1e-9)
        .map(|(a, b, _)| (a, b))
        .collect();
    // Under its highest corner, the face turned down there.
    let top_at = up.iter().flat_map(|f| f.iter()).find(|p| (p[2] - high).abs() <= 0.05)?;
    let under = faces
        .iter()
        .filter(|f| f.len() >= 3 && normal(f)[2] <= -0.2)
        .flat_map(|f| f.iter())
        .filter(|p| (p[0] - top_at[0]).abs() <= 0.5 && (p[1] - top_at[1]).abs() <= 0.5)
        .map(|p| p[2])
        .fold(f64::INFINITY, f64::min);
    let corners = up.iter().flat_map(|f| f.iter()).copied().collect();
    let down: Vec<f64> = faces.iter().filter(|f| f.len() >= 3 && normal(f)[2] <= -0.2).flatten().map(|p| p[2]).collect();
    let level_under = down.iter().all(|z| (z - under).abs() <= 0.5);
    under.is_finite().then_some(ShapedTop {
        high,
        region: geom::Region { outer, holes },
        points,
        creases,
        depth: high - under,
        corners,
        level_under,
    })
}

/// `layers` (from the top down) with one marked variable where a shaped slab's underside is level and none says it is: the
/// insulation nearest the top, else the substrate (a screed), else none.
fn guess_variable(layers: &mut [Layer], level_under: bool) {
    if !level_under || layers.iter().any(|l| l.variable) {
        return;
    }
    let pick = layers
        .iter()
        .position(|l| l.function == Function::Thermal)
        .or_else(|| layers.iter().position(|l| l.function == Function::Substrate));
    if let Some(k) = pick
        && let Some(l) = layers.get_mut(k)
    {
        l.variable = true;
    }
}

/// A point well inside a ring: the middle of the largest of the triangles that make it up.
fn inside(ring: &[P2]) -> Option<P2> {
    let pt = |i: usize| ring.get(i).copied();
    let tris = geom::triangulate(ring).into_iter().filter_map(|[a, b, c]| Some((pt(a)?, pt(b)?, pt(c)?)));
    let size = |(a, b, c): &(P2, P2, P2)| (*b - *a).cross(*c - *a).abs();
    tris.max_by(|x, y| size(x).total_cmp(&size(y))).map(|(a, b, c)| (a + b + c) * (1.0 / 3.0))
}

/// The least and the most of `xs`.
fn span(xs: impl Iterator<Item = f64>) -> Option<(f64, f64)> {
    xs.fold(None, |s: Option<(f64, f64)>, x| Some(s.map_or((x, x), |(lo, hi)| (lo.min(x), hi.max(x)))))
}

/// Whether two rings have the same corners, to the millimetre.
fn same(a: &[P2], b: &[P2]) -> bool {
    a.len() == b.len() && a.iter().all(|p| b.iter().any(|q| q.dist(*p) < 1.0))
}

/// Whether a blend's cap matches its authored ring, which can have different points along the same straight runs.
fn same_blend_cap(authored: &[P2], body: &[P2]) -> bool {
    if !(3..=MAX_POINTS).contains(&authored.len()) {
        return false;
    }
    let corners = |ring: &[P2]| -> Vec<P2> {
        geom::ring_edges(ring)
            .zip(ring.iter().copied().cycle().skip(2))
            .filter_map(|((a, b), c)| {
                let ab = b - a;
                let bc = c - b;
                // Use the same angle and point-on-edge tolerances as the cap outline and its loop grid.
                let straight = ab.unit().cross(bc.unit()).abs() <= 1e-6 || geom::dist_to_segment(b, a, c) <= 0.05;
                (ab.dot(bc) <= 0.0 || !straight).then_some(b)
            })
            .collect()
    };
    // The body joins corners in the same grid cell. Coalesce them for comparison only.
    let distinct: Vec<_> = geom::ring_edges(authored).filter_map(|(a, b)| (loop_key(a) != loop_key(b)).then_some(a)).collect();
    let mut authored = corners(&distinct);
    let body = corners(body);
    if authored.len() < 3 || authored.len() != body.len() {
        return false;
    }
    if geom::area(&authored) < 0.0 {
        authored.reverse();
    }
    body.iter()
        .enumerate()
        .any(|(i, p)| p.dist(authored[0]) < 1.0 && authored.iter().zip(body.iter().cycle().skip(i)).all(|(p, q)| p.dist(*q) < 1.0))
}

/// A run found in a body's points.
struct Found {
    start: P3,
    end: P3,
    width: f64,
    depth: f64,
    round: bool,
}

/// The run `pts` make: its centre line along `axis`, if the body says which way it runs, else the direction they spread
/// furthest in (the covariance's dominant axis, by power iteration), its section the box round them across it, square to it,
/// with `width` level and `depth` square to that; round where the section's corners are many and all as far out. An axis that
/// stands has its width along east. None for too few points.
fn run_in(pts: &[P3], axis: Option<P3>) -> Option<Found> {
    use crate::view3d::{add, cross, dot, mul, sub, unit};
    if pts.len() < 4 {
        return None;
    }
    let c = mul(pts.iter().fold([0.0; 3], |a, p| add(a, *p)), 1.0 / pts.len() as f64);
    let mut d = match axis {
        Some(a) => a,
        None => {
            let mut cov = [[0.0; 3]; 3];
            for p in pts {
                let q = sub(*p, c);
                for (i, row) in cov.iter_mut().enumerate() {
                    for (j, x) in row.iter_mut().enumerate() {
                        *x += q[i] * q[j];
                    }
                }
            }
            let mut d = unit([1.0, 0.7, 0.3]);
            for _ in 0..64 {
                let next = [0, 1, 2].map(|i| (0..3).map(|j| cov[i][j] * d[j]).sum::<f64>());
                if dot(next, next) < 1e-18 {
                    return None;
                }
                d = unit(next);
            }
            d
        }
    };
    // Toward the east, else the north, so a run reads the same whichever end the file starts at; an upright one points up, as the
    // iteration's first direction (z positive) leaves it.
    let upright = d[0].hypot(d[1]) < 1e-6;
    if d[0] < -1e-9 || (d[0].abs() <= 1e-9 && d[1] < -1e-9) {
        d = mul(d, -1.0);
    }
    // Upright, its width is along east, as a run stood up draws it.
    let across = if upright { [1.0, 0.0, 0.0] } else { unit([-d[1], d[0], 0.0]) };
    let up = cross(d, across);
    let ext = |axis: P3| span(pts.iter().map(|p| dot(sub(*p, c), axis)));
    let ((t0, t1), (u0, u1), (v0, v1)) = (ext(d)?, ext(across)?, ext(up)?);
    let mid = add(c, add(mul(d, (t0 + t1) / 2.0), add(mul(across, (u0 + u1) / 2.0), mul(up, (v0 + v1) / 2.0))));
    let half = (t1 - t0) / 2.0;
    let q = |p: &P3| sub(*p, mid);
    let radii = span(pts.iter().map(|p| {
        let r = q(p);
        let x = sub(r, mul(d, dot(r, d)));
        dot(x, x).sqrt()
    }));
    let corners: HashSet<(i64, i64)> =
        pts.iter().map(|p| ((dot(q(p), across) * 2.0).round() as i64, (dot(q(p), up) * 2.0).round() as i64)).collect();
    let round = corners.len() >= 12 && radii.is_some_and(|(lo, hi)| hi > 0.0 && (hi - lo) / hi < 0.03);
    let size = |x: f64| (x * 100.0).round() / 100.0;
    let (width, depth) = match radii {
        Some((_, hi)) if round => (size(2.0 * hi), size(2.0 * hi)),
        _ => (size(u1 - u0), size(v1 - v0)),
    };
    (half > 0.0 && width > 0.0 && depth > 0.0).then(|| Found {
        start: sub(mid, mul(d, half)),
        end: add(mid, mul(d, half)),
        width,
        depth,
        round,
    })
}

/// The straights of a round run bent along `path`, its section `radius` across: one for each length of it that keeps its
/// direction, end to end, in the path's order. None where it is one straight, or no line at all.
fn straights(path: &[P3], radius: f64) -> Option<Vec<Found>> {
    if radius <= 0.0 || !radius.is_finite() || !path.iter().flatten().all(|c| c.is_finite()) {
        return None;
    }
    let mut ends: Vec<P3> = Vec::new();
    // The way the straight being followed set out.
    let mut way = [0.0; 3];
    for p in path {
        let Some(last) = ends.last() else {
            ends.push(*p);
            continue;
        };
        let along = sub(*p, *last);
        // A point on the last one says no direction.
        if dot(along, along).sqrt() <= TOL {
            continue;
        }
        let d = unit(along);
        let turn = sub(d, way);
        if ends.len() > 1 && dot(turn, turn) < 1e-8 {
            ends.pop();
        } else {
            way = d;
        }
        ends.push(*p);
    }
    let across = (radius * 200.0).round() / 100.0;
    let found: Vec<Found> = ends
        .windows(2)
        .filter_map(|w| Some(Found { start: *w.first()?, end: *w.get(1)?, width: across, depth: across, round: true }))
        .collect();
    (found.len() > 1 && across > 0.0).then_some(found)
}

struct Reader<'a> {
    f: &'a File,
    /// The file's length unit, in mm; its plane angle unit, in radians.
    mm: f64,
    rad: f64,
    /// Taken off every plan point: brings a model placed far out (a site at its map
    /// coordinates) near the origin.
    shift: P2,
    /// The site's placement in the world where it is taken out of the geometry ([`site_placement`]), and the frame that takes
    /// it out: every chain of placements starts from `base`, so the model comes in in the site's own terms. Both the world
    /// itself for a file whose site stands at its origin.
    site: Frame,
    base: Frame,
    /// Why the representation item being read builds nothing, or less than it holds (`give_up`); and, by item, why each
    /// that did so, once read.
    why: Cell<Option<&'static str>>,
    /// How many booleans the item being read has had so far, and what its cuts have left to spend ([`Reader::start_item`]).
    booleans: Cell<usize>,
    cutting: RefCell<crate::csg::Meter>,
    unread: RefCell<HashMap<u64, &'static str>>,
    /// Whether a half space is cut from what it clips: for a body that comes in as it is drawn, not one read for a size.
    clips: Cell<bool>,
    /// The products a loop is about to read the bodies of, in its order, and each one's place in it ([`Reader::ahead`]); and
    /// the bodies read of the next [`AHEAD`] of them at once, on every core, by product (its entity's address in the file).
    ahead: RefCell<(Vec<u64>, HashMap<usize, usize>)>,
    bodies: RefCell<HashMap<usize, Ahead>>,
}

/// What is read of a product ahead of the loop that wants it: its body items, its frame and its axis, as the reader reads them.
struct Ahead {
    items: Vec<(u64, Vec<Vec<P3>>)>,
    frame: Frame,
    axis: Option<Vec<P3>>,
}

/// What one thread reads of a batch: each product's [`Ahead`] by its address, and what it couldn't read of each item.
type Batch = (Vec<(usize, Ahead)>, HashMap<u64, &'static str>);

/// How many products' bodies are read at once on every core: enough to keep the cores busy, few enough that their faces don't
/// hold much memory at a time.
const AHEAD: usize = 2048;

#[cfg(test)]
thread_local! {
    /// The tests' switch: every body read one by one, as before anything was read ahead.
    static ONE_BY_ONE: Cell<bool> = const { Cell::new(false) };
}

/// A product by its entity's address: the file is never changed while it is read, so each entity stays where it is.
fn address(e: &Entity) -> usize {
    std::ptr::from_ref(e) as usize
}

impl<'a> Reader<'a> {
    fn new(f: &'a File, mm: f64, rad: f64, shift: P2) -> Reader<'a> {
        Reader {
            f,
            mm,
            rad,
            shift,
            site: WORLD,
            base: WORLD,
            why: Cell::new(None),
            clips: Cell::new(false),
            booleans: Cell::new(0),
            cutting: RefCell::default(),
            unread: RefCell::new(HashMap::new()),
            ahead: RefCell::default(),
            bodies: RefCell::default(),
        }
    }

    /// Says the bodies of `products` are read next, in that order: the first that isn't read yet has it and the products
    /// after it read on every core ([`AHEAD`] at a time), each on a reader of its own, what each found it couldn't read noted
    /// here as reading them here would have. Whatever is read, and in whatever order, it is what reading them one by one
    /// gives, so a loop goes on as it was written.
    fn ahead(&self, products: &[u64]) {
        #[cfg(test)]
        if ONE_BY_ONE.with(Cell::get) {
            return;
        }
        let at = products.iter().enumerate().filter_map(|(i, id)| self.get(*id).map(|x| (address(x), i))).collect();
        *self.ahead.borrow_mut() = (products.to_vec(), at);
        self.bodies.borrow_mut().clear();
    }

    /// What `take` takes of a product read ahead, reading the next batch where it is one of them not read yet; none for a
    /// product no loop said was next.
    fn read_ahead<T>(&self, product: &Entity, take: impl Fn(&Ahead) -> T) -> Option<T> {
        let key = address(product);
        if let Some(read) = self.bodies.borrow().get(&key) {
            return Some(take(read));
        }
        let batch: Vec<u64> = {
            let ahead = self.ahead.borrow();
            let from = *ahead.1.get(&key)?;
            ahead.0.iter().skip(from).take(AHEAD).copied().collect()
        };
        // Each thread a reader of the same file, placed the same, with nothing read yet.
        let (f, mm, rad, shift, site) = (self.f, self.mm, self.rad, self.shift, self.site);
        let read: Vec<Batch> = batch
            .par_chunks(64)
            .map(|chunk| {
                let r = Reader::new(f, mm, rad, shift).within(site);
                let items = chunk
                    .iter()
                    .filter_map(|id| r.get(*id))
                    .map(|x| (address(x), Ahead { items: r.body_items(x), frame: r.frame(x), axis: r.axis(x) }))
                    .collect();
                (items, r.unread.into_inner())
            })
            .collect();
        let mut bodies = self.bodies.borrow_mut();
        bodies.clear();
        let mut unread = self.unread.borrow_mut();
        for (items, notes) in read {
            bodies.extend(items);
            unread.extend(notes);
        }
        bodies.get(&key).map(take)
    }

    /// This reader placing everything within `site`, the site's placement in the world.
    fn within(self, site: Frame) -> Reader<'a> {
        Reader { site, base: site.undone(), ..self }
    }

    fn get(&self, id: u64) -> Option<&'a Entity> {
        self.f.entities.get(&id)
    }

    fn at(&self, v: Option<&V>) -> Option<&'a Entity> {
        self.get(reference(v)?)
    }

    fn len(&self, v: Option<&V>) -> Option<f64> {
        real(v).map(|x| x * self.mm)
    }

    /// A model point in the plan.
    fn flat(&self, p: P3) -> P2 {
        P2(p[0] - self.shift.0, p[1] - self.shift.1)
    }

    fn coords(&self, v: Option<&V>) -> Vec<f64> {
        list(v).iter().filter_map(|x| real(Some(x))).collect()
    }

    fn point(&self, id: Option<u64>) -> Option<P3> {
        match self.coords(self.get(id?)?.args.first()).as_slice() {
            [x, y] => Some([x * self.mm, y * self.mm, 0.0]),
            [x, y, z, ..] => Some([x * self.mm, y * self.mm, z * self.mm]),
            _ => None,
        }
    }

    fn direction(&self, id: Option<u64>) -> Option<P3> {
        let d = match self.coords(self.get(id?)?.args.first()).as_slice() {
            [x, y] => [*x, *y, 0.0],
            [x, y, z, ..] => [*x, *y, *z],
            _ => return None,
        };
        (dot(d, d) > 1e-18).then(|| unit(d))
    }

    /// An axis placement, 3D or 2D.
    fn axes(&self, id: Option<u64>) -> Frame {
        let Some(e) = id.and_then(|i| self.get(i)) else { return WORLD };
        let a = |i: usize| reference(e.args.get(i));
        let o = self.point(a(0)).unwrap_or_default();
        match e.name.as_str() {
            "IFCAXIS2PLACEMENT3D" => {
                orthonormal(o, self.direction(a(2)).unwrap_or([1.0, 0.0, 0.0]), self.direction(a(1)).unwrap_or([0.0, 0.0, 1.0]))
            }
            "IFCAXIS2PLACEMENT2D" => orthonormal(o, self.direction(a(1)).unwrap_or([1.0, 0.0, 0.0]), [0.0, 0.0, 1.0]),
            _ => WORLD,
        }
    }

    /// Where a placement puts what it places: its chain of local placements.
    fn placement(&self, id: Option<u64>, depth: usize) -> Frame {
        match id.and_then(|i| self.get(i)) {
            // ponytail: a chain is walked anew for each element; memoize if files run to millions of elements.
            Some(e) if e.name == "IFCLOCALPLACEMENT" && depth < 64 => {
                self.placement(reference(e.args.first()), depth + 1).then(self.axes(reference(e.args.get(1))))
            }
            _ => self.base,
        }
    }

    /// A Cartesian transformation operator: axes, scaled.
    fn operator(&self, id: Option<u64>) -> Frame {
        let Some(e) = id.and_then(|i| self.get(i)) else { return WORLD };
        let a = |i: usize| e.args.get(i);
        let s = real(a(3)).unwrap_or(1.0);
        let (z, k) = match e.name.as_str() {
            "IFCCARTESIANTRANSFORMATIONOPERATOR3D" => (self.direction(reference(a(4))), [s, s, s]),
            "IFCCARTESIANTRANSFORMATIONOPERATOR3DNONUNIFORM" => {
                (self.direction(reference(a(4))), [s, real(a(5)).unwrap_or(s), real(a(6)).unwrap_or(s)])
            }
            "IFCCARTESIANTRANSFORMATIONOPERATOR2D" => (None, [s, s, s]),
            "IFCCARTESIANTRANSFORMATIONOPERATOR2DNONUNIFORM" => (None, [s, real(a(4)).unwrap_or(s), s]),
            _ => return WORLD,
        };
        let o = self.point(reference(a(2))).unwrap_or_default();
        let f = orthonormal(o, self.direction(reference(a(0))).unwrap_or([1.0, 0.0, 0.0]), z.unwrap_or([0.0, 0.0, 1.0]));
        Frame { o: f.o, x: mul(f.x, k[0]), y: mul(f.y, k[1]), z: mul(f.z, k[2]) }
    }

    /// Where a mapped item puts what it maps: its target, then the map's origin.
    fn map_frame(&self, map: &Entity, item: &Entity) -> Frame {
        self.operator(reference(item.args.get(1))).then(self.axes(reference(map.args.first())))
    }

    fn point_list(&self, id: Option<u64>) -> Vec<P3> {
        let Some(e) = id.and_then(|i| self.get(i)) else { return Vec::new() };
        list(e.args.first())
            .iter()
            .map(|p| {
                let c = self.coords(Some(p));
                let at = |i: usize| c.get(i).copied().unwrap_or(0.0) * self.mm;
                [at(0), at(1), at(2)]
            })
            .collect()
    }

    /// A curve's points in order, in its own coordinates; an arc as short chords.
    fn curve(&self, id: Option<u64>, depth: usize) -> Option<Vec<P3>> {
        let e = self.get(id?)?;
        if depth > 16 {
            return None;
        }
        let a = |i: usize| e.args.get(i);
        match e.name.as_str() {
            "IFCPOLYLINE" => Some(refs(a(0)).into_iter().filter_map(|p| self.point(Some(p))).collect()),
            "IFCINDEXEDPOLYCURVE" => {
                let pts = self.point_list(reference(a(0)));
                let segments = list(a(1));
                if segments.is_empty() {
                    return Some(pts);
                }
                let mut out: Vec<P3> = Vec::new();
                for i in segments.iter().flat_map(|s| indices(Some(s))) {
                    if let Some(p) = i.checked_sub(1).and_then(|k| pts.get(k))
                        && out.last() != Some(p)
                    {
                        out.push(*p);
                    }
                }
                Some(out)
            }
            "IFCCOMPOSITECURVE" | "IFCCOMPOSITECURVEONSURFACE" => {
                let mut out: Vec<P3> = Vec::new();
                for seg in refs(a(0)).into_iter().filter_map(|s| self.get(s)) {
                    let Some(mut pts) = self.curve(reference(seg.args.get(2)), depth + 1) else { continue };
                    if enumeration(seg.args.get(1)) == Some("F") {
                        pts.reverse();
                    }
                    for p in pts {
                        if out.last().is_none_or(|q| dot(sub(*q, p), sub(*q, p)) > 1e-12) {
                            out.push(p);
                        }
                    }
                }
                Some(out)
            }
            "IFCTRIMMEDCURVE" => self.trimmed(e),
            "IFCCIRCLE" | "IFCELLIPSE" => {
                let (f, ra, rb) = self.conic(e)?;
                Some((0..24).map(|i| f64::from(i) * PI / 12.0).map(|t| f.at([ra * t.cos(), rb * t.sin(), 0.0])).collect())
            }
            "IFCBSPLINECURVEWITHKNOTS" | "IFCRATIONALBSPLINECURVEWITHKNOTS" => self.bspline(e),
            _ => None,
        }
    }

    /// Item `it`, mapped by `mf` into the product's axes, as a form in the family's (`to_local`), where it is an extrusion
    /// straight along its own axes of a circle or of a profile of lines (an arc's chords among them); its plane stored in
    /// `planes`, one GUID for one plane whichever family draws on it.
    #[allow(clippy::too_many_arguments)]
    fn exact_form(
        &self,
        it: u64,
        mf: &Frame,
        to_local: &dyn Fn(P3) -> P3,
        dir_local: &dyn Fn(P3) -> P3,
        seed: u64,
        planes: &RefCell<HashMap<Guid, crate::family::RefPlane>>,
    ) -> Option<Form> {
        use crate::family::sketch::{FormCurve, FormLine};
        let e = self.get(it).filter(|e| e.name == "IFCEXTRUDEDAREASOLID")?;
        let depth = self.len(e.args.get(3))?;
        let pos = self.axes(reference(e.args.get(1)));
        let along = self.direction(reference(e.args.get(2))).unwrap_or([0.0, 0.0, 1.0]);
        if along[0].abs() > 1e-9 || along[1].abs() > 1e-9 || depth <= 0.0 {
            return None;
        }
        let sign = along[2].signum();
        let profile = self.get(reference(e.args.first())?)?;
        // The plane: one for each direction a form is square to, through the family's origin, its axes the same for every form
        // on it (x the family's x, or y, made square to the direction), so a bolt's shank, washer and nut share one; how far
        // up the direction a form stands is its from and to, as a family drawn by hand has it.
        let at = |q: P3| to_local(mf.at(pos.at(q)));
        let r1 = |v: f64| (v * 1e3).round() / 1e3 + 0.0;
        let r6 = |v: f64| (v * 1e6).round() / 1e6 + 0.0;
        let z = unit(cross(unit(dir_local(mf.dir(pos.x))), unit(dir_local(mf.dir(pos.y))))).map(r6);
        let across = if z[0].abs() < 0.9 { [1.0, 0.0, 0.0] } else { [0.0, 1.0, 0.0] };
        let x = unit(sub(across, mul(z, dot(across, z)))).map(r6);
        let y = cross(z, x).map(r6);
        let o = at([0.0, 0.0, 0.0]);
        let in_plane = |q: P3| {
            let d = at(q);
            [Expr::Number(r1(dot(d, x))), Expr::Number(r1(dot(d, y)))]
        };
        let start = r1(dot(o, z));
        let (from, to) = if sign > 0.0 { (start, r1(start + depth)) } else { (r1(start - depth), start) };
        let line = |curve| FormLine { id: 0, guid: Guid::default(), curve, axis: false };
        let sketch: Vec<FormLine> = match profile.name.as_str() {
            "IFCCIRCLEPROFILEDEF" => {
                let r = self.len(profile.args.get(3))?;
                let c = self.axes(reference(profile.args.get(2))).o;
                vec![line(FormCurve::Circle { centre: in_plane([c[0], c[1], 0.0]), radius: Expr::Number(r1(r)) })]
            }
            // Its outline as the file has it, an arc an arc (two lines and two half circles, a slotted hole's); one this
            // can't follow (an ellipse's arc, an indexed curve) as the chords the import draws it with.
            "IFCARBITRARYCLOSEDPROFILEDEF" if let Some(sides) = self.outline(reference(profile.args.get(2)), 0) => {
                let turned = |t: f64| Expr::Number((t * 1e6).round() / 1e6 + 0.0);
                // A side under a millimetre (a fillet's sliver, two points Tekla writes a hair apart) joins its neighbours,
                // as a family's sketch takes no line that short: the next side starts where the last kept one ends.
                // An arc too small for a family's chords (it draws an arc in SEGMENTS chords a turn, and takes no two points
                // a millimetre apart: a 5 mm fillet's are 0.98 mm) comes in as chords of its own, each over a millimetre.
                let sides: Vec<(P2, P2, Option<f64>)> = sides
                    .into_iter()
                    .flat_map(|(a, b, turn)| {
                        let Some(t) = turn.filter(|t| t.abs() > 1e-9) else { return vec![(a, b, turn)] };
                        let half = t.to_radians() / 2.0;
                        let r = a.dist(b) / (2.0 * half.sin().abs());
                        let chord = 2.0 * r * (std::f64::consts::PI / crate::family::sketch::SEGMENTS as f64).sin();
                        if chord > 1.1 {
                            return vec![(a, b, turn)];
                        }
                        // Its centre, to the left of a to b for a counter-clockwise turn.
                        let m = P2((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0);
                        let (dx, dy) = ((b.0 - a.0) / a.dist(b), (b.1 - a.1) / a.dist(b));
                        let c = if t > 0.0 {
                            P2(m.0 - dy * r * half.cos().abs(), m.1 + dx * r * half.cos().abs())
                        } else {
                            P2(m.0 + dy * r * half.cos().abs(), m.1 - dx * r * half.cos().abs())
                        };
                        let start = (a.1 - c.1).atan2(a.0 - c.0);
                        let length = r * t.to_radians().abs();
                        let n = ((length / 1.2).floor() as usize).clamp(1, 12);
                        let at = |k: usize| {
                            let u = start + t.to_radians() * k as f64 / n as f64;
                            P2(c.0 + r * u.cos(), c.1 + r * u.sin())
                        };
                        (0..n).map(|k| (if k == 0 { a } else { at(k) }, if k + 1 == n { b } else { at(k + 1) }, None)).collect()
                    })
                    .collect();
                // Until none is left that short: a side whose start moves may come under it in turn. A little over the
                // millimetre, as the plane's coordinates are rounded to a tenth of one.
                let mut sides = sides;
                for _ in 0..8 {
                    sides.retain(|(a, b, _)| a.dist(*b) >= 1.1);
                    if sides.len() < 2 {
                        return None;
                    }
                    for i in 0..sides.len() {
                        let before = sides[(i + sides.len() - 1) % sides.len()].1;
                        sides[i].0 = before;
                    }
                    if sides.iter().all(|(a, b, _)| a.dist(*b) >= 1.1) {
                        break;
                    }
                }
                sides
                    .into_iter()
                    .map(|(a, b, turn)| {
                        line(FormCurve::Line { start: in_plane([a.0, a.1, 0.0]), end: in_plane([b.0, b.1, 0.0]), turn: turn.map(turned) })
                    })
                    .collect()
            }
            "IFCARBITRARYCLOSEDPROFILEDEF" => {
                let pts = self.profile(Some(it).and(reference(e.args.first())), 0)?;
                if pts.len() < 3 {
                    return None;
                }
                let ps: Vec<[Expr; 2]> = pts.iter().map(|p| in_plane([p.0, p.1, 0.0])).collect();
                (0..ps.len())
                    .map(|i| line(FormCurve::Line { start: ps[i].clone(), end: ps[(i + 1) % ps.len()].clone(), turn: None }))
                    .collect()
            }
            _ => return None,
        };
        let key = z.iter().fold(0x5eed_u64, |h, v| crate::model::mix(h ^ v.to_bits()));
        let guid = Guid::seeded(seed ^ 0x009e_a1e5, key);
        planes.borrow_mut().entry(guid).or_insert_with(|| crate::family::RefPlane {
            id: 0,
            pinned: false,
            guid,
            name: String::new(),
            start: [0.0; 3],
            end: mul(x, 100.0),
            up: y,
            reference: Default::default(),
            defines_origin: false,
            subcategory: None,
            level: false,
            pivot: None,
            turned: None,
        });
        Some(Form { host: crate::family::PlaneRef::Plane(guid), sketch, from: Expr::Number(from), to: Expr::Number(to), ..Form::default() })
    }

    /// A closed profile's outline, side by side, in the profile's own axes: each side from one point to the next, and an arc's
    /// turn, degrees counter-clockwise (clockwise below zero). A polyline, or a composite curve of polylines, lines and
    /// arcs of circles; none for anything else (an ellipse's arc, an indexed curve), which is drawn in chords instead.
    fn outline(&self, id: Option<u64>, depth: usize) -> Option<Vec<(P2, P2, Option<f64>)>> {
        let e = self.get(id?)?;
        if depth > 16 {
            return None;
        }
        let flat = |p: P3| P2(p[0], p[1]);
        match e.name.as_str() {
            "IFCPOLYLINE" => {
                let pts: Vec<P2> = refs(e.args.first()).into_iter().filter_map(|p| self.point(Some(p))).map(flat).collect();
                Some(pts.windows(2).filter(|w| w[0] != w[1]).map(|w| (w[0], w[1], None)).collect())
            }
            "IFCCOMPOSITECURVE" => {
                let mut sides = Vec::new();
                for seg in refs(e.args.first()).into_iter().filter_map(|s| self.get(s)) {
                    let mut part = self.outline(reference(seg.args.get(2)), depth + 1)?;
                    if enumeration(seg.args.get(1)) == Some("F") {
                        part.reverse();
                        part.iter_mut().for_each(|(a, b, t)| (*a, *b, *t) = (*b, *a, t.map(|t| -t)));
                    }
                    sides.extend(part);
                }
                Some(sides)
            }
            "IFCTRIMMEDCURVE" => {
                let basis = self.at(e.args.first())?;
                if basis.name != "IFCCIRCLE" {
                    let pts = self.trimmed(e)?;
                    return Some(pts.windows(2).map(|w| (flat(w[0]), flat(w[1]), None)).collect());
                }
                let (f, r, _) = self.conic(basis)?;
                let trim = |v: Option<&V>| {
                    list(v).iter().find_map(|t| match t {
                        V::Ref(p) => self.point(Some(*p)).map(|p| dot(sub(p, f.o), f.y).atan2(dot(sub(p, f.o), f.x))),
                        V::Typed(_, x) => real(Some(x)).map(|x| x * self.rad),
                        _ => None,
                    })
                };
                let (a1, a2) = (trim(e.args.get(1))?, trim(e.args.get(2))?);
                let ccw = (a2 - a1).rem_euclid(2.0 * PI);
                let sweep = if enumeration(e.args.get(3)) == Some("F") { ccw - 2.0 * PI } else { ccw };
                if sweep.abs() < 1e-9 {
                    return Some(Vec::new());
                }
                let at = |t: f64| flat(f.at([r * t.cos(), r * t.sin(), 0.0]));
                Some(vec![(at(a1), at(a1 + sweep), Some(sweep.to_degrees()))])
            }
            _ => None,
        }
    }

    /// A trimmed line, or a trimmed circle as an arc.
    fn trimmed(&self, e: &Entity) -> Option<Vec<P3>> {
        let basis = self.at(e.args.first())?;
        // A trim: a point, or a parameter along the curve.
        let trim = |v: Option<&V>| {
            let mut out: (Option<P3>, Option<f64>) = (None, None);
            for t in list(v) {
                match t {
                    V::Ref(r) => out.0 = out.0.or(self.point(Some(*r))),
                    V::Typed(_, p) => out.1 = out.1.or(real(Some(p))),
                    _ => {}
                }
            }
            out
        };
        let (t1, t2) = (trim(e.args.get(1)), trim(e.args.get(2)));
        match basis.name.as_str() {
            "IFCLINE" => {
                let p0 = self.point(reference(basis.args.first()))?;
                let v = self.at(basis.args.get(1));
                let d = v.and_then(|v| self.direction(reference(v.args.first()))).unwrap_or([1.0, 0.0, 0.0]);
                let k = v.and_then(|v| self.len(v.args.get(1))).unwrap_or(1.0);
                let at = |(p, t): (Option<P3>, Option<f64>)| p.or_else(|| t.map(|t| add(p0, mul(d, k * t))));
                Some(vec![at(t1)?, at(t2)?])
            }
            "IFCCIRCLE" | "IFCELLIPSE" => {
                let (f, ra, rb) = self.conic(basis)?;
                let angle = |(p, t): (Option<P3>, Option<f64>)| {
                    p.map(|p| (dot(sub(p, f.o), f.y) / rb).atan2(dot(sub(p, f.o), f.x) / ra)).or_else(|| t.map(|t| t * self.rad))
                };
                let (a1, a2) = (angle(t1)?, angle(t2)?);
                let ccw = (a2 - a1).rem_euclid(2.0 * PI);
                let sweep = if enumeration(e.args.get(3)) == Some("F") { ccw - 2.0 * PI } else { ccw };
                Some((0..=12).map(|i| a1 + sweep * f64::from(i) / 12.0).map(|t| f.at([ra * t.cos(), rb * t.sin(), 0.0])).collect())
            }
            _ => Some(vec![t1.0?, t2.0?]),
        }
    }

    /// A profile's outer edge, in its own plane.
    fn profile(&self, id: Option<u64>, depth: usize) -> Option<Vec<P2>> {
        let e = self.get(id?)?;
        if depth > 16 {
            return None;
        }
        let a = |i: usize| e.args.get(i);
        let placed = |pts: Vec<P2>| {
            let pos = self.axes(reference(a(2)));
            pts.into_iter().map(|p| pos.at([p.0, p.1, 0.0])).map(|q| P2(q[0], q[1])).collect::<Vec<_>>()
        };
        let rect = |w: f64, h: f64| vec![P2(-w / 2.0, -h / 2.0), P2(w / 2.0, -h / 2.0), P2(w / 2.0, h / 2.0), P2(-w / 2.0, h / 2.0)];
        let ellipse =
            |rx: f64, ry: f64| (0..24).map(|i| f64::from(i) * PI / 12.0).map(|t| P2(rx * t.cos(), ry * t.sin())).collect::<Vec<P2>>();
        match e.name.as_str() {
            "IFCRECTANGLEPROFILEDEF"
            | "IFCROUNDEDRECTANGLEPROFILEDEF"
            | "IFCRECTANGLEHOLLOWPROFILEDEF"
            | "IFCISHAPEPROFILEDEF"
            | "IFCASYMMETRICISHAPEPROFILEDEF" => Some(placed(rect(self.len(a(3))?, self.len(a(4))?))),
            // Steel sections: their bounding rectangle, depth along y.
            "IFCLSHAPEPROFILEDEF" | "IFCUSHAPEPROFILEDEF" | "IFCCSHAPEPROFILEDEF" | "IFCTSHAPEPROFILEDEF" | "IFCZSHAPEPROFILEDEF" => {
                Some(placed(rect(self.len(a(4))?, self.len(a(3))?)))
            }
            "IFCCIRCLEPROFILEDEF" | "IFCCIRCLEHOLLOWPROFILEDEF" => {
                let r = self.len(a(3))?;
                Some(placed(ellipse(r, r)))
            }
            "IFCELLIPSEPROFILEDEF" => Some(placed(ellipse(self.len(a(3))?, self.len(a(4))?))),
            "IFCARBITRARYCLOSEDPROFILEDEF" | "IFCARBITRARYPROFILEDEFWITHVOIDS" => {
                Some(open(self.curve(reference(a(2)), depth + 1)?.into_iter().map(|p| P2(p[0], p[1])).collect()))
            }
            "IFCDERIVEDPROFILEDEF" => {
                let op = self.operator(reference(a(3)));
                Some(
                    self.profile(reference(a(2)), depth + 1)?.into_iter().map(|p| op.at([p.0, p.1, 0.0])).map(|q| P2(q[0], q[1])).collect(),
                )
            }
            _ => None,
        }
    }

    /// The holes in a profile with voids, in its own plane: as many as have at most [`MAX_POINTS`]
    /// points between them.
    fn voids(&self, id: Option<u64>, depth: usize) -> Vec<Vec<P2>> {
        let Some(e) = id.and_then(|i| self.get(i)).filter(|e| e.name == "IFCARBITRARYPROFILEDEFWITHVOIDS") else { return Vec::new() };
        let mut total = 0;
        refs(e.args.get(3))
            .into_iter()
            .filter_map(|c| self.curve(Some(c), depth + 1))
            .map(|pts| open(pts.into_iter().map(|p| P2(p[0], p[1])).collect()))
            .filter(|h| h.len() >= 3)
            .take_while(|h| {
                total += h.len();
                total <= MAX_POINTS
            })
            .collect()
    }

    /// Representation item `id` as a body to cut or to cut with: what a boolean leaves is known to be closed or not
    /// ([`shapes::Body`]), straight or as a CSG solid's.
    fn cut_body(&self, id: u64, depth: usize) -> shapes::Body {
        let mut faces = Vec::new();
        match self.get(id) {
            Some(e) if depth <= 16 && e.name.starts_with("IFCBOOLEAN") => return self.boolean(e, depth),
            Some(e) if depth <= 16 && e.name == "IFCCSGSOLID" => {
                if let Some(inner) = reference(e.args.first()) {
                    return self.cut_body(inner, depth + 1);
                }
            }
            _ => self.faces(id, depth, &mut faces),
        }
        faces.into()
    }

    /// What boolean `e` makes. A union is both; a difference its first less its second, where both are closed solids the cut
    /// can take (`shapes::cut`); else, and for an intersection, its first: what a clipping cuts away doesn't change what the
    /// element is, though a body that comes in as it is drawn is cut by a plain half space too (`clips`). A body cut many
    /// times is one in another's first, down to the body itself: they are read in a loop, from the body out.
    fn boolean(&self, e: &Entity, depth: usize) -> shapes::Body {
        let mut chain = vec![e];
        let mut base = reference(e.args.get(1));
        while let Some(next) = base.and_then(|id| self.get(id)).filter(|n| n.name.starts_with("IFCBOOLEAN")) {
            if chain.len() == shapes::MAX_CHAIN {
                self.give_up(shapes::TOO_MANY_CUTS);
                return shapes::Body::default();
            }
            chain.push(next);
            base = reference(next.args.get(1));
        }
        let booleans = self.booleans.get() + chain.len();
        if booleans > shapes::MAX_BOOLEANS {
            self.give_up(shapes::TOO_MANY_CUTS);
            return shapes::Body::default();
        }
        self.booleans.set(booleans);
        let mut body = base.map_or_else(shapes::Body::default, |id| self.cut_body(id, depth + 1));
        for e in chain.into_iter().rev() {
            let op = enumeration(e.args.first());
            let mut second = shapes::Body::default();
            if matches!(op, Some("UNION" | "DIFFERENCE"))
                && let Some(id) = reference(e.args.get(2))
            {
                second = self.cut_body(id, depth + 1);
            }
            match op {
                Some("UNION") => body.join(second),
                Some("DIFFERENCE") if !second.faces.is_empty() => {
                    if shapes::cut(&mut body, &mut second, &mut self.cutting.borrow_mut()).is_err() {
                        self.give_up(shapes::UNCUT);
                    }
                }
                Some("DIFFERENCE") if self.clips.get() => {
                    let Some((at, past)) = self.half_space(e.args.get(2)) else { continue };
                    if shapes::clipped(&mut body, at, past, &mut self.cutting.borrow_mut()).is_err() {
                        self.give_up(shapes::UNCUT);
                    }
                }
                _ => {}
            }
        }
        body
    }

    /// The faces of representation item `id`, as polygons in its own coordinates.
    fn faces(&self, id: u64, depth: usize, out: &mut Vec<Vec<P3>>) {
        let Some(e) = self.get(id) else { return };
        if depth > 16 {
            return self.give_up(shapes::TOO_DEEP);
        }
        let a = |i: usize| e.args.get(i);
        let polygon = |out: &mut Vec<Vec<P3>>, pts: Vec<P3>| {
            if pts.len() >= 3 {
                out.push(pts);
            }
        };
        match e.name.as_str() {
            "IFCEXTRUDEDAREASOLID" | "IFCEXTRUDEDAREASOLIDTAPERED" => {
                let (Some(ring), Some(length)) = (self.profile(reference(a(0)), depth + 1), self.len(a(3))) else { return };
                let pos = self.axes(reference(a(1)));
                let up = mul(pos.dir(self.direction(reference(a(2))).unwrap_or([0.0, 0.0, 1.0])), length);
                if ring.len() >= 3 {
                    // Round holes in its profile, in convex pieces.
                    let voids = self.voids(reference(a(0)), depth + 1);
                    for piece in voids.iter().fold(vec![ring], |parts, v| walls::minus(&parts, v)) {
                        prism(out, piece.iter().map(|p| pos.at([p.0, p.1, 0.0])).collect(), up);
                    }
                }
            }
            "IFCREVOLVEDAREASOLID" | "IFCREVOLVEDAREASOLIDTAPERED" => self.revolved(e, depth, out),
            "IFCFIXEDREFERENCESWEPTAREASOLID" | "IFCSURFACECURVESWEPTAREASOLID" => self.along(e, depth, out),
            "IFCADVANCEDBREP" | "IFCADVANCEDBREPWITHVOIDS" => self.advanced(e, out),
            "IFCADVANCEDFACE" => match self.advanced_face(e) {
                Ok(faces) => out.extend(faces),
                Err(why) => self.give_up(why),
            },
            // A disk swept along a curve, a cable's or a pipe's: a tube of 24 sides along each of its segments; a hollow one
            // as if solid.
            "IFCSWEPTDISKSOLID" | "IFCSWEPTDISKSOLIDPOLYGONAL" => {
                let (Some(line), Some(r)) = (self.curve(reference(a(0)), depth + 1), self.len(a(1))) else { return };
                // A tube is 26 faces a segment, so a curve of millions of points would fill the memory: past MAX_POINTS segments'
                // worth of faces in the item, the disk is left out.
                if out.len() + 26 * line.len().saturating_sub(1) > 26 * MAX_POINTS {
                    return self.give_up(shapes::TOO_MANY);
                }
                for w in line.windows(2) {
                    let &[p, q] = w else { continue };
                    let along = sub(q, p);
                    if dot(along, along) < 1e-12 || r <= 0.0 {
                        continue;
                    }
                    let d = unit(along);
                    // Square to the segment: across it level, unless it stands.
                    let across = if d[0].hypot(d[1]) < 1e-6 { [1.0, 0.0, 0.0] } else { unit([-d[1], d[0], 0.0]) };
                    let up = cross(d, across);
                    let ring =
                        (0..24).map(|i| f64::from(i) * PI / 12.0).map(|t| add(p, add(mul(across, r * t.cos()), mul(up, r * t.sin()))));
                    prism(out, ring.collect(), along);
                }
            }
            "IFCBOOLEANCLIPPINGRESULT" | "IFCBOOLEANRESULT" => out.extend(self.boolean(e, depth).faces),
            "IFCFACETEDBREP" | "IFCFACETEDBREPWITHVOIDS" | "IFCCSGSOLID" => {
                if let Some(inner) = reference(a(0)) {
                    self.faces(inner, depth + 1, out);
                }
            }
            "IFCCLOSEDSHELL" | "IFCOPENSHELL" | "IFCCONNECTEDFACESET" | "IFCSHELLBASEDSURFACEMODEL" | "IFCFACEBASEDSURFACEMODEL" => {
                for f in refs(a(0)) {
                    self.faces(f, depth + 1, out);
                }
            }
            "IFCFACE" | "IFCFACESURFACE" => {
                let bounds: Vec<&Entity> = refs(a(0)).into_iter().filter_map(|b| self.get(b)).collect();
                let outer = bounds.iter().find(|b| b.name == "IFCFACEOUTERBOUND").or(bounds.first());
                if let Some(bound) = outer {
                    let lp = self.at(bound.args.first());
                    let mut pts: Vec<P3> =
                        lp.map_or_else(Vec::new, |l| refs(l.args.first()).into_iter().filter_map(|p| self.point(Some(p))).collect());
                    if enumeration(bound.args.get(1)) == Some("F") {
                        pts.reverse();
                    }
                    polygon(out, pts);
                }
            }
            "IFCTRIANGULATEDFACESET" | "IFCTRIANGULATEDIRREGULARNETWORK" | "IFCPOLYGONALFACESET" => {
                for face in self.face_set(e) {
                    polygon(out, face);
                }
            }
            "IFCMAPPEDITEM" => {
                let Some(map) = self.at(a(0)) else { return };
                let mut inner = Vec::new();
                if let Some(rep) = self.at(map.args.get(1)) {
                    for item in refs(rep.args.get(3)) {
                        self.faces(item, depth + 1, &mut inner);
                    }
                }
                let f = self.map_frame(map, e);
                out.extend(inner.into_iter().map(|face| face.into_iter().map(|p| f.at(p)).collect()));
            }
            // A box: its corner or its placement, and its three sizes.
            "IFCBOUNDINGBOX" | "IFCBLOCK" => {
                let pos = if e.name == "IFCBLOCK" {
                    self.axes(reference(a(0)))
                } else {
                    Frame { o: self.point(reference(a(0))).unwrap_or_default(), ..WORLD }
                };
                if let (Some(x), Some(y), Some(z)) = (self.len(a(1)), self.len(a(2)), self.len(a(3))) {
                    prism(
                        out,
                        [[0.0, 0.0, 0.0], [x, 0.0, 0.0], [x, y, 0.0], [0.0, y, 0.0]].map(|p| pos.at(p)).to_vec(),
                        pos.dir([0.0, 0.0, z]),
                    );
                }
            }
            _ => {}
        }
    }

    /// A plain `IfcHalfSpaceSolid` of a plane: a point of the plane and the way its material lies from there, a unit long. None for
    /// a bounded one.
    fn half_space(&self, v: Option<&V>) -> Option<(P3, P3)> {
        let e = self.at(v).filter(|e| e.name == "IFCHALFSPACESOLID")?;
        let plane = self.at(e.args.first()).filter(|p| p.name == "IFCPLANE")?;
        let f = self.axes(reference(plane.args.first()));
        // Its plane's normal points away from its material where the two agree.
        Some((f.o, mul(f.z, if enumeration(e.args.get(1)) == Some("F") { 1.0 } else { -1.0 })))
    }

    /// A tessellated face set's faces in order, each its corners: one for each face it lists, so a colour map's index reads
    /// them.
    fn face_set(&self, e: &Entity) -> Vec<Vec<P3>> {
        let a = |i: usize| e.args.get(i);
        let pts = self.point_list(reference(a(0)));
        let triangles = e.name != "IFCPOLYGONALFACESET";
        let pn = indices(a(if triangles { 4 } else { 3 }));
        let at = |i: usize| {
            let i = if pn.is_empty() { i } else { i.checked_sub(1).and_then(|k| pn.get(k)).copied()? };
            i.checked_sub(1).and_then(|k| pts.get(k)).copied()
        };
        let polys: Vec<Vec<usize>> = if triangles {
            list(a(3)).iter().map(|t| indices(Some(t))).collect()
        } else {
            refs(a(2)).into_iter().filter_map(|f| self.get(f)).map(|f| indices(f.args.first())).collect()
        };
        polys.into_iter().map(|poly| poly.into_iter().filter_map(at).collect()).collect()
    }

    /// A product's body as `body_items` reads it, by look: each item's faces with the look its styled item gives it, or
    /// the styled item of what it is inside does (a mapped representation's item is styled in it, as Revit writes a type's
    /// geometry), and a face set's faces each with its colour map's colour; none for what nothing styles.
    fn looked_items(&self, product: &Entity, looks: &Looks) -> Vec<(Option<Look>, Vec<Vec<P3>>)> {
        let mut out = Vec::new();
        for item in self.chosen(product) {
            self.start_item();
            self.looked(item, 0, None, looks, &mut out);
            if let Some(why) = self.why.take() {
                self.unread.borrow_mut().insert(item, why);
            }
        }
        out
    }

    fn looked(&self, id: u64, depth: usize, inherited: Option<&Look>, looks: &Looks, out: &mut Vec<(Option<Look>, Vec<Vec<P3>>)>) {
        let Some(e) = self.get(id) else { return };
        if depth > 16 {
            return self.give_up(shapes::TOO_DEEP);
        }
        let look = looks.items.get(&id).or(inherited);
        match e.name.as_str() {
            "IFCMAPPEDITEM" => {
                let Some(map) = self.at(e.args.first()) else { return };
                let mut inner = Vec::new();
                if let Some(rep) = self.at(map.args.get(1)) {
                    for item in refs(rep.args.get(3)) {
                        self.looked(item, depth + 1, look, looks, &mut inner);
                    }
                }
                let f = self.map_frame(map, e);
                out.extend(
                    inner
                        .into_iter()
                        .map(|(l, faces)| (l, faces.into_iter().map(|face| face.into_iter().map(|p| f.at(p)).collect()).collect())),
                );
            }
            "IFCTRIANGULATEDFACESET" | "IFCTRIANGULATEDIRREGULARNETWORK" | "IFCPOLYGONALFACESET" if looks.maps.contains_key(&id) => {
                let Some((colours, index)) = looks.maps.get(&id) else { return };
                let mut by: Vec<(Option<Look>, Vec<Vec<P3>>)> = Vec::new();
                for (k, face) in self.face_set(e).into_iter().enumerate().filter(|(_, f)| f.len() >= 3) {
                    let l = index.get(k).and_then(|i| i.checked_sub(1)).and_then(|i| colours.get(i)).or(look).cloned();
                    match by.iter_mut().find(|(o, _)| *o == l) {
                        Some((_, faces)) => faces.push(face),
                        None => by.push((l, vec![face])),
                    }
                }
                out.extend(by);
            }
            _ => {
                let mut faces = Vec::new();
                self.clips.set(true);
                self.faces(id, depth, &mut faces);
                self.clips.set(false);
                out.push((look.cloned(), faces));
            }
        }
    }

    /// A product's shape representations: their identifiers and items.
    fn reps(&self, product: &Entity) -> Vec<(&'a str, Vec<u64>)> {
        let Some(shape) = self.at(product.args.get(6)) else { return Vec::new() };
        refs(shape.args.get(2))
            .into_iter()
            .filter_map(|r| self.get(r))
            .map(|rep| (text(rep.args.get(1)).unwrap_or(""), refs(rep.args.get(3))))
            .collect()
    }

    fn frame(&self, product: &Entity) -> Frame {
        if let Some(f) = self.read_ahead(product, |a| a.frame) {
            return f;
        }
        self.placement(reference(product.args.get(5)), 0)
    }

    /// Where a product's body lies: its frame, then the map of its first body item where that is an `IfcMappedItem` (as
    /// Tekla places a bolt, its map turning it); its frame where it isn't.
    fn body_frame(&self, product: &Entity) -> Frame {
        self.frame(product).then(self.body_map(product).unwrap_or(WORLD))
    }

    /// The map of a product's first body item, in its own coordinates, where that is an `IfcMappedItem`.
    fn body_map(&self, product: &Entity) -> Option<Frame> {
        let item = self.chosen(product).first().and_then(|i| self.get(*i)).filter(|e| e.name == "IFCMAPPEDITEM")?;
        let map = self.at(item.args.first())?;
        Some(self.map_frame(map, item))
    }

    /// A product's body as faces, in model coordinates: its Body representation, else any but a
    /// line or a footprint.
    fn body(&self, product: &Entity) -> Vec<Vec<P3>> {
        let f = self.frame(product);
        self.body_items(product).into_iter().flat_map(|(_, faces)| faces).map(|face| face.into_iter().map(|p| f.at(p)).collect()).collect()
    }

    /// A product's body item by item, each its faces in the product's own coordinates: its Body
    /// representation's, else any but a line or a footprint's.
    fn body_items(&self, product: &Entity) -> Vec<(u64, Vec<Vec<P3>>)> {
        if let Some(items) = self.read_ahead(product, |a| a.items.clone()) {
            return items;
        }
        self.chosen(product)
            .into_iter()
            .map(|item| {
                let mut out = Vec::new();
                self.start_item();
                self.faces(item, 0, &mut out);
                if let Some(why) = self.why.take() {
                    self.unread.borrow_mut().insert(item, why);
                }
                (item, out)
            })
            .collect()
    }

    /// The items of a product's body: its Body representation's, else any but a line or a footprint's.
    fn chosen(&self, product: &Entity) -> Vec<u64> {
        let reps = self.reps(product);
        let items = |keep: &dyn Fn(&str) -> bool| {
            reps.iter().filter(|(i, _)| keep(&i.to_ascii_lowercase())).flat_map(|(_, it)| it.clone()).collect::<Vec<_>>()
        };
        let chosen = items(&|i| i == "body" || i == "facetation");
        if chosen.is_empty() {
            items(&|i| !matches!(i, "axis" | "footprint" | "annotation" | "plan" | "profile" | "reference" | "surface"))
        } else {
            chosen
        }
    }

    /// Why an item of a product's body, read, built nothing or less than it holds: the first's.
    fn unread(&self, product: &Entity) -> Option<&'static str> {
        let unread = self.unread.borrow();
        self.chosen(product).into_iter().find_map(|item| unread.get(&item).copied())
    }

    /// The steel section a product's body sweeps, if it is one IFC names by its plates (an I, a channel, an angle, a T, a tube,
    /// a pipe): the section, its width and depth, and the direction its x runs in, in model coordinates. One whose y points
    /// down (an inverted T, as a foundation beam is drawn) is `turned`.
    fn section(&self, product: &Entity) -> Option<(crate::model::Profile, f64, f64, P3)> {
        use crate::profiles::Shape;
        let f = self.frame(product);
        let (_, items) = self.reps(product).into_iter().find(|(i, _)| i.eq_ignore_ascii_case("Body"))?;
        let solid = items.iter().filter_map(|i| self.get(*i)).find(|e| e.name == "IFCEXTRUDEDAREASOLID")?;
        let p = self.at(solid.args.first())?;
        let a = |i: usize| p.args.get(i);
        let len = |i: usize| self.len(a(i)).filter(|x| x.is_finite() && *x >= 0.0);
        let size = |x: f64| (x * 1000.0).round() / 1000.0;
        let plate = |i: usize| len(i).map_or(0.0, size);
        let name = text(a(1)).map(clip).unwrap_or_default();
        let bare =
            |shape| crate::model::Profile { shape, name: name.clone(), web: 0.0, flange: 0.0, thickness: 0.0, radius: 0.0, turned: false };
        let (profile, width, depth) = match p.name.as_str() {
            "IFCISHAPEPROFILEDEF" => {
                (crate::model::Profile { web: plate(5), flange: plate(6), radius: plate(7), ..bare(Shape::I) }, len(3)?, len(4)?)
            }
            "IFCUSHAPEPROFILEDEF" => {
                (crate::model::Profile { web: plate(5), flange: plate(6), radius: plate(7), ..bare(Shape::U) }, len(4)?, len(3)?)
            }
            "IFCLSHAPEPROFILEDEF" => {
                (crate::model::Profile { thickness: plate(5), radius: plate(6), ..bare(Shape::L) }, len(4).unwrap_or(len(3)?), len(3)?)
            }
            // Depth, flange width, web and flange thickness, root radius: its flange on top.
            "IFCTSHAPEPROFILEDEF" => {
                (crate::model::Profile { web: plate(5), flange: plate(6), radius: plate(7), ..bare(Shape::T) }, len(4)?, len(3)?)
            }
            "IFCRECTANGLEHOLLOWPROFILEDEF" => (crate::model::Profile { thickness: plate(5), ..bare(Shape::Rhs) }, len(3)?, len(4)?),
            "IFCCIRCLEHOLLOWPROFILEDEF" => {
                (crate::model::Profile { thickness: plate(4), ..bare(Shape::Chs) }, 2.0 * len(3)?, 2.0 * len(3)?)
            }
            _ => return None,
        };
        let (width, depth) = (size(width), size(depth));
        // Named only as a section of the catalogue, while it is that section (a file names its others for their types).
        let mut profile = profile;
        let catalogued = crate::profiles::catalogue(&profile.name).is_some_and(|(w, d, c)| {
            (w, d, c.shape, c.web, c.flange, c.radius) == (width, depth, profile.shape, profile.web, profile.flange, profile.radius)
        });
        if catalogued {
            profile.name = crate::profiles::catalogue(&profile.name).map(|(.., c)| c.name).unwrap_or_default();
        } else {
            profile.name.clear();
        }
        profile.check("", width, depth, profile.shape == Shape::Chs).ok()?;
        let axes = f.then(self.axes(reference(solid.args.get(1)))).then(self.axes(reference(a(2))));
        profile.turned = axes.y[2] < -0.5;
        Some((profile, width, depth, axes.x))
    }

    /// The line a product's body sweeps along: its points in the world and the radius of the section, mm. A disk swept along
    /// a line, also through the map of an `IfcMappedItem`, or a circle extruded straight. A body of several such of one
    /// radius, each starting where the last ended, is one line bent between them, as BIMCraft writes a bar; any other is no
    /// one line.
    fn sweep(&self, product: &Entity) -> Option<(Vec<P3>, f64)> {
        let (_, body) = self.reps(product).into_iter().find(|(i, _)| i.eq_ignore_ascii_case("Body"))?;
        let f = self.frame(product);
        let mut items = Vec::new();
        self.through_maps(&body, WORLD, 0, &mut items);
        // The line each item sweeps along, in the product's own coordinates, and its radius.
        let mut segments: Vec<(Vec<P3>, f64)> = Vec::new();
        let mut points = 0;
        for (item, at) in items {
            let Some(e) = self.get(item) else { continue };
            let (line, r): (Vec<P3>, f64) = match e.name.as_str() {
                "IFCSWEPTDISKSOLID" | "IFCSWEPTDISKSOLIDPOLYGONAL" => {
                    let r = self.len(e.args.get(1))?;
                    let line = self.curve(reference(e.args.first()), 0)?;
                    (line.into_iter().map(|p| f.at(at.at(p))).collect(), r)
                }
                // A straight bar: a circle extruded along a line.
                "IFCEXTRUDEDAREASOLID" => {
                    let Some(profile) = self.at(e.args.first()) else { continue };
                    // Its profile type, not its name: a `.CURVE.` circle is a swept surface, not a bar.
                    if profile.name != "IFCCIRCLEPROFILEDEF" || enumeration(profile.args.first()) != Some("AREA") {
                        continue;
                    }
                    let r = self.len(profile.args.get(3))?;
                    let pos = self.axes(reference(e.args.get(1)));
                    // As `faces` reads the circle: the profile's own position, then the solid's.
                    let at_profile = self.axes(reference(profile.args.get(2)));
                    let along = self.direction(reference(e.args.get(2))).unwrap_or([0.0, 0.0, 1.0]);
                    let length = self.len(e.args.get(3))?;
                    let start = pos.at(at_profile.at([0.0, 0.0, 0.0]));
                    let end = add(start, mul(pos.dir(along), length));
                    (vec![start, end].into_iter().map(|p| f.at(at.at(p))).collect(), r)
                }
                _ => continue,
            };
            points += line.len();
            if points > MAX_POINTS {
                return None;
            }
            segments.push((line, r));
        }
        let (mut path, mut radius): (Vec<P3>, Option<f64>) = (Vec::new(), None);
        for (line, r) in segments {
            if radius.is_some_and(|q| (q - r).abs() > 1e-6) {
                return None;
            }
            radius = Some(r);
            let mut line = line.into_iter();
            match (path.last(), line.next()) {
                (None, Some(p)) => path.push(p),
                (Some(last), Some(p)) if dot(sub(*last, p), sub(*last, p)) < 1e-6 => {}
                _ => return None,
            }
            path.extend(line);
            if path.len() > MAX_POINTS {
                return None;
            }
        }
        Some((path, radius?))
    }

    /// A body's own items, through the map of any `IfcMappedItem`: in `frame`, each item's map being applied.
    fn through_maps(&self, items: &[u64], frame: Frame, depth: usize, out: &mut Vec<(u64, Frame)>) {
        for item in items {
            if out.len() >= MAX_POINTS {
                return;
            }
            let Some(e) = self.get(*item) else { continue };
            // `faces`' limit.
            if e.name == "IFCMAPPEDITEM" && depth < 16 {
                let Some(map) = self.at(e.args.first()) else { continue };
                // As `faces` composes it: the operator outside, the map's origin inside.
                let f = frame.then(self.map_frame(map, e));
                if let Some(rep) = self.at(map.args.get(1)) {
                    self.through_maps(&refs(rep.args.get(3)), f, depth + 1, out);
                }
            } else {
                out.push((*item, frame));
            }
        }
    }

    /// The direction a product's body is extruded along, in the world, when the body is one extruded area solid.
    fn extrusion(&self, product: &Entity) -> Option<P3> {
        let items: Vec<u64> =
            self.reps(product).into_iter().filter(|(i, _)| i.eq_ignore_ascii_case("Body")).flat_map(|(_, it)| it).collect();
        let [item] = items.as_slice() else { return None };
        let solid = self.get(*item).filter(|s| matches!(s.name.as_str(), "IFCEXTRUDEDAREASOLID" | "IFCEXTRUDEDAREASOLIDTAPERED"))?;
        let along = self.direction(reference(solid.args.get(2))).unwrap_or([0.0, 0.0, 1.0]);
        Some(self.frame(product).dir(self.axes(reference(solid.args.get(1))).dir(along)))
    }

    /// A product's footprint in plan, model coordinates, where its body is one area solid extruded straight up or down: its
    /// profile's outline and voids where they are drawn, which the outline found from its faces only comes to while no void
    /// touches another or the outline. Counterclockwise, its holes clockwise; none for another body.
    fn footprint(&self, product: &Entity) -> Option<geom::Region> {
        let items: Vec<u64> =
            self.reps(product).into_iter().filter(|(i, _)| i.eq_ignore_ascii_case("Body")).flat_map(|(_, it)| it).collect();
        let [item] = items.as_slice() else { return None };
        let solid = self.get(*item).filter(|s| s.name == "IFCEXTRUDEDAREASOLID")?;
        let f = self.frame(product).then(self.axes(reference(solid.args.get(1))));
        let along = f.dir(self.direction(reference(solid.args.get(2))).unwrap_or([0.0, 0.0, 1.0]));
        if along[2].abs() < 1.0 - 1e-9 || f.z[2].abs() < 1.0 - 1e-9 {
            return None;
        }
        let profile = reference(solid.args.first());
        let at = |ring: Vec<P2>, ccw: bool| {
            let mut ring: Vec<P2> = ring.into_iter().map(|p| f.at([p.0, p.1, 0.0])).map(|q| P2(q[0], q[1])).collect();
            if (geom::area(&ring) > 0.0) != ccw {
                ring.reverse();
            }
            ring
        };
        let outer = at(self.profile(profile, 0)?, true);
        // A void drawn flat (under a square millimetre) is nothing to keep.
        let holes = self.voids(profile, 0).into_iter().map(|h| at(h, false)).filter(|h| geom::area(h).abs() > 1.0).collect();
        (outer.len() >= 3 && geom::area(&outer) > 1.0).then_some(geom::Region { outer, holes })
    }

    /// A product's Axis representation, in model coordinates.
    fn axis(&self, product: &Entity) -> Option<Vec<P3>> {
        if let Some(axis) = self.read_ahead(product, |a| a.axis.clone()) {
            return axis;
        }
        let (_, items) = self.reps(product).into_iter().find(|(i, _)| i.eq_ignore_ascii_case("Axis"))?;
        let f = self.frame(product);
        Some(self.curve(items.first().copied(), 0)?.into_iter().map(|p| f.at(p)).collect())
    }
}

fn si(prefix: Option<&str>) -> f64 {
    match prefix {
        Some("EXA") => 1e18,
        Some("PETA") => 1e15,
        Some("TERA") => 1e12,
        Some("GIGA") => 1e9,
        Some("MEGA") => 1e6,
        Some("KILO") => 1e3,
        Some("HECTO") => 1e2,
        Some("DECA") => 1e1,
        Some("DECI") => 1e-1,
        Some("CENTI") => 1e-2,
        Some("MILLI") => 1e-3,
        Some("MICRO") => 1e-6,
        Some("NANO") => 1e-9,
        _ => 1.0,
    }
}

/// A unit's kind, and its size in SI base units (metres, radians).
fn unit_of(f: &File, id: Option<u64>, depth: usize) -> Option<(String, f64)> {
    let e = f.entities.get(&id?)?;
    let kind = enumeration(e.args.get(1)).unwrap_or("").to_string();
    match e.name.as_str() {
        "IFCSIUNIT" => Some((kind, si(enumeration(e.args.get(2))))),
        "IFCCONVERSIONBASEDUNIT" | "IFCCONVERSIONBASEDUNITWITHOFFSET" if depth < 8 => {
            let measure = f.entities.get(&reference(e.args.get(3))?)?;
            let (_, base) = unit_of(f, reference(measure.args.get(1)), depth + 1)?;
            Some((kind, real(measure.args.first())? * base))
        }
        _ => None,
    }
}

/// Where the file puts the project on a map: its first map conversion (IFC4's `IfcMapConversion`, IFC4X3's scaled one by its x
/// factor) to a projected coordinate reference system that has a name. Its eastings, northings and height in mm of the map, which
/// is the CRS's map unit, else the project's length unit; its scale a distance on the map over the same in the project (the file's
/// scale takes the project's length unit to the map's, as IFC4 and IfcOpenShell read it). The model is moved near the origin by
/// `r.shift`, so the map point of its origin is the one the file's origin put that far along. A file with none still has a
/// site where its context's true north is turned from its y, or where the model was moved near the origin: the turn, and the
/// shift as the map point of its origin, so what came in at map coordinates keeps them.
fn georeference(r: &Reader, ids: &[u64]) -> Option<crate::model::Georeference> {
    let named = |e: &&Entity| r.at(e.args.get(1)).is_some_and(|c| c.name == "IFCPROJECTEDCRS" && text(c.args.first()).is_some());
    let conversion = ids
        .iter()
        .filter_map(|id| r.get(*id))
        .filter(|e| matches!(e.name.as_str(), "IFCMAPCONVERSION" | "IFCMAPCONVERSIONSCALED"))
        .find(named);
    let Some(conversion) = conversion else {
        // True north alone: turned from the file's y, the model's project north.
        let context = ids.iter().filter_map(|id| r.get(*id)).find(|e| e.name == "IFCGEOMETRICREPRESENTATIONCONTEXT");
        let ratios: Vec<f64> = context
            .and_then(|c| r.at(c.args.get(5)))
            .map(|d| list(d.args.first()).iter().filter_map(|v| real(Some(v))).collect())
            .unwrap_or_default();
        let rotation = match ratios.as_slice() {
            [x, y, ..] if x.hypot(*y) > 1e-12 => x.atan2(*y).to_degrees(),
            _ => 0.0,
        };
        if rotation.abs() < 1e-9 && r.shift == P2(0.0, 0.0) && r.site == WORLD {
            return None;
        }
        let (sin, cos) = rotation.to_radians().sin_cos();
        let (w, turn) = origin_in_world(r);
        return Some(crate::model::Georeference {
            eastings: cos * w[0] - sin * w[1],
            northings: sin * w[0] + cos * w[1],
            height: w[2],
            rotation: degrees(rotation + turn),
            ..Default::default()
        });
    };
    let crs = r.at(conversion.args.get(1))?;
    let a = |i: usize| conversion.args.get(i);
    let map = reference(crs.args.get(6))
        .and_then(|u| unit_of(r.f, Some(u), 0))
        .filter(|(kind, size)| kind == "LENGTHUNIT" && size.is_finite() && *size > 0.0)
        .map_or(r.mm, |(_, metres)| metres * 1000.0);
    let (abscissa, ordinate) = (real(a(5)).unwrap_or(1.0), real(a(6)).unwrap_or(0.0));
    let rotation = if abscissa.hypot(ordinate) > 1e-12 { ordinate.atan2(abscissa).to_degrees() } else { 0.0 };
    let factor = if conversion.name == "IFCMAPCONVERSIONSCALED" { real(a(8)).unwrap_or(1.0) } else { 1.0 };
    let scale = real(a(7)).unwrap_or(1.0) * factor * map / r.mm;
    let label = |i: usize| text(crs.args.get(i)).map(clip);
    let (sin, cos) = rotation.to_radians().sin_cos();
    let (w, turn) = origin_in_world(r);
    let (dx, dy) = (w[0], w[1]);
    Some(crate::model::Georeference {
        crs: clip(text(crs.args.first())?),
        description: label(1),
        geodetic_datum: label(2),
        vertical_datum: label(3),
        map_projection: label(4),
        map_zone: label(5),
        eastings: real(a(2))? * map + scale * (cos * dx - sin * dy),
        northings: real(a(3))? * map + scale * (sin * dx + cos * dy),
        height: real(a(4)).unwrap_or(0.0) * map + w[2],
        rotation: degrees(rotation + turn),
        scale,
    })
}

/// Where the model's origin is in the file's world, mm (the site's placement, and the shift a far model was brought near by
/// within it), and how far its x axis is turned from the world's x, degrees counterclockwise.
fn origin_in_world(r: &Reader) -> (P3, f64) {
    (r.site.at([r.shift.0, r.shift.1, 0.0]), r.site.x[1].atan2(r.site.x[0]).to_degrees())
}

/// An angle in degrees, from -180 to 180.
fn degrees(a: f64) -> f64 {
    let a = a.rem_euclid(360.0);
    if a > 180.0 { a - 360.0 } else { a }
}

/// The placement of the file's first site, where it is placed in the world (no placement it is relative to) and moves or turns
/// the model there, upright: where the project stands, not part of its geometry. IFC places a site in the world (IfcSite's
/// `ObjectPlacement` is absolute) and everything else within it; Revit's export with its coordinate base its shared
/// coordinates writes the internal origin's eastings, northings and height there, turned by the angle from project north to
/// true north, and no `IfcMapConversion` (buildingSMART's georeferencing levels call it LoGeoRef 30). Taken out, the model
/// comes in square to project north at its own elevations, as it was drawn, and the import's georeference keeps the
/// placement, so nothing moves on the map. The world itself where there is none to take out.
fn site_placement(r: &Reader, sites: &[u64]) -> Frame {
    let Some(site) = sites.first().and_then(|id| r.get(*id)) else { return WORLD };
    let placed = reference(site.args.get(5));
    let absolute = placed.and_then(|p| r.get(p)).is_some_and(|p| p.name == "IFCLOCALPLACEMENT" && reference(p.args.first()).is_none());
    let f = r.placement(placed, 0);
    let upright = (f.z[2] - 1.0).abs() < 1e-9;
    let finite = [f.o, f.x].iter().flatten().all(|c| c.is_finite());
    let moves = f.o.iter().any(|c| c.abs() > 1e-6) || (f.x[0] - 1.0).abs() > 1e-12;
    if absolute && upright && finite && moves { orthonormal(f.o, f.x, [0.0, 0.0, 1.0]) } else { WORLD }
}

/// The project's length unit in mm, and its plane angle unit in radians.
fn units(f: &File) -> Result<(f64, f64), String> {
    // The first project, the one the name comes from.
    let projects = f.entities.iter().filter(|(_, e)| e.name == "IFCPROJECT");
    let (_, project) = projects.min_by_key(|(id, _)| **id).ok_or("it has no IfcProject")?;
    let assignment = reference(project.args.get(8)).and_then(|a| f.entities.get(&a));
    let (mut mm, mut rad) = (1.0, 1.0);
    for u in refs(assignment.and_then(|a| a.args.first())) {
        match unit_of(f, Some(u), 0) {
            Some((kind, size)) if kind == "LENGTHUNIT" => mm = size * 1000.0,
            Some((kind, size)) if kind == "PLANEANGLEUNIT" => rad = size,
            _ => {}
        }
    }
    if !(1e-6..=1e9).contains(&mm) || !(rad.is_finite() && rad > 0.0) {
        return Err("its length or angle unit isn't one BIMCraft can use".into());
    }
    Ok((mm, rad))
}

/// How elements relate: where each is, what it's part of, what voids and fills what, and its
/// type's name.
#[derive(Default)]
struct Links {
    within: HashMap<u64, u64>,
    whole: HashMap<u64, u64>,
    parts: HashMap<u64, Vec<u64>>,
    /// An opening's host; the opening a door or window fills.
    host: HashMap<u64, u64>,
    fills: HashMap<u64, u64>,
    type_name: HashMap<u64, String>,
    /// An element's type, and what an element or a type is made of.
    typed: HashMap<u64, u64>,
    material: HashMap<u64, u64>,
    /// The group (a system) a product is assigned to.
    group: HashMap<u64, u64>,
}

impl Links {
    fn read(f: &File, ids: &[u64]) -> Links {
        let mut l = Links::default();
        for e in ids.iter().filter_map(|id| f.entities.get(id)) {
            let a = |i: usize| e.args.get(i);
            match e.name.as_str() {
                "IFCRELCONTAINEDINSPATIALSTRUCTURE" => {
                    if let Some(s) = reference(a(5)) {
                        l.within.extend(refs(a(4)).into_iter().map(|x| (x, s)));
                    }
                }
                "IFCRELAGGREGATES" => {
                    if let Some(w) = reference(a(4)) {
                        for x in refs(a(5)) {
                            l.whole.insert(x, w);
                            l.parts.entry(w).or_default().push(x);
                        }
                    }
                }
                "IFCRELVOIDSELEMENT" => {
                    if let (Some(h), Some(o)) = (reference(a(4)), reference(a(5))) {
                        l.host.insert(o, h);
                    }
                }
                "IFCRELFILLSELEMENT" => {
                    if let (Some(o), Some(d)) = (reference(a(4)), reference(a(5))) {
                        l.fills.insert(d, o);
                    }
                }
                "IFCRELDEFINESBYTYPE" => {
                    if let Some(name) = reference(a(5)).and_then(|t| f.entities.get(&t)).and_then(|t| text(t.args.get(2))) {
                        l.type_name.extend(refs(a(4)).into_iter().map(|x| (x, name.to_string())));
                    }
                    if let Some(t) = reference(a(5)) {
                        l.typed.extend(refs(a(4)).into_iter().map(|x| (x, t)));
                    }
                }
                "IFCRELASSOCIATESMATERIAL" => {
                    if let Some(mat) = reference(a(5)) {
                        l.material.extend(refs(a(4)).into_iter().map(|x| (x, mat)));
                    }
                }
                "IFCRELASSIGNSTOGROUP" => {
                    if let Some(g) = reference(a(6)) {
                        l.group.extend(refs(a(4)).into_iter().map(|x| (x, g)));
                    }
                }
                _ => {}
            }
        }
        l
    }
}

/// A curved wall's faces from how far its body's points are from its centre: the middle one of the
/// points inside its middle, and of those outside it, so a corner where it joins another (cut a
/// little past the arc) doesn't count.
fn arc_faces(radii: impl Iterator<Item = f64>) -> Option<(f64, f64)> {
    let mut all: Vec<f64> = radii.filter(|r| r.is_finite()).collect();
    all.sort_by(f64::total_cmp);
    let (lo, hi) = (*all.first()?, *all.last()?);
    let (inner, outer): (Vec<f64>, Vec<f64>) = all.iter().partition(|r| **r < (lo + hi) / 2.0);
    Some((*inner.get(inner.len() / 2)?, *outer.get(outer.len() / 2)?))
}

/// A body's highest point.
fn highest(pts: &[P3]) -> P3 {
    pts.iter().copied().max_by(|a, b| a[2].total_cmp(&b[2])).unwrap_or_default()
}

/// The authored wall fields, fixed-size even when a property set has many unknown values or targets.
#[derive(Clone, Copy, Default)]
struct WallProps<'a> {
    location: Option<Location>,
    attach_top: Option<&'a str>,
    attach_base: Option<&'a str>,
    /// Its base and its top over its placement, mm, where its joins left it no body that low or that high.
    base: Option<f64>,
    top: Option<f64>,
}

/// A wall as the file has it, before walls that nearly meet are made to meet.
struct RawWall {
    ifc: u64,
    start: P2,
    end: P2,
    arc: f64,
    t: f64,
    z: (f64, f64),
    /// Where its body is highest, in plan.
    peak: P2,
    level: Guid,
    type_name: String,
    /// With an authored location line, the axis endpoints stay where they were drawn.
    location: Option<Location>,
}

/// Walls that nearly meet, made to meet: an end within a wall's thickness of another wall's centre
/// line moves onto it, so corners and T-junctions join as BIMCraft joins walls. Authored axes keep their drawn endpoints.
///
/// Each end looks only at the walls a grid holds near it (`Near`), in the order of the walls, so what it finds is what looking
/// at every wall finds (`meet_every`, the tests' twin): a tower's 81,695 walls met in a fraction of a second, not a minute and a
/// half.
fn meet(walls: &mut [RawWall]) {
    let Some(mut near) = Near::new(walls) else { return meet_every(walls) };
    for i in 0..walls.len() {
        for at_end in [false, true] {
            // Curved walls stay as the file has them.
            let Some(w) = walls.get(i).filter(|w| w.arc == 0.0 && w.location.is_none()) else { continue };
            let p = if at_end { w.end } else { w.start };
            let (touching, around) = (near.touching(p), near.around(p, w.z));
            if let Some(x) = meet_at(walls, i, at_end, touching.iter().copied(), around.iter().copied())
                && let Some(w) = walls.get_mut(i)
            {
                let (s, e) = if at_end { (w.start, x) } else { (x, w.end) };
                (w.start, w.end) = (micron(s), micron(e));
                near.add(i, w.start, w.end, w.z);
            }
        }
    }
}

/// [`meet`], each end looking at every other wall: the way it always was, which the tests hold the grid to.
fn meet_every(walls: &mut [RawWall]) {
    for i in 0..walls.len() {
        for at_end in [false, true] {
            if let Some(x) = meet_at(walls, i, at_end, 0..walls.len(), 0..walls.len())
                && let Some(w) = walls.get_mut(i)
            {
                let (s, e) = if at_end { (w.start, x) } else { (x, w.end) };
                (w.start, w.end) = (micron(s), micron(e));
            }
        }
    }
}

/// Where wall `i`'s start (its end, `at_end`) moves to meet another wall, or none when it stays: a curved or authored wall,
/// an end another wall's end is already at (of `touching`, at any height), no line of `others` near enough at its height, or
/// one so far that the wall would turn round or vanish. Each list holds, in increasing order, every wall it must.
fn meet_at(
    walls: &[RawWall],
    i: usize,
    at_end: bool,
    touching: impl Iterator<Item = usize>,
    others: impl Iterator<Item = usize>,
) -> Option<P2> {
    // Curved walls stay as the file has them.
    let w = walls.get(i).filter(|w| w.arc == 0.0 && w.location.is_none())?;
    let (a, b, p, t, z) = (w.start, w.end, if at_end { w.end } else { w.start }, w.t, w.z);
    if touching.filter(|j| *j != i).filter_map(|j| walls.get(j)).any(|o| o.start.dist(p) <= TOL || o.end.dist(p) <= TOL) {
        return None;
    }
    let mut best: Option<(f64, P2)> = None;
    for o in others.filter(|j| *j != i).filter_map(|j| walls.get(j)).filter(|o| o.arc == 0.0 && o.z.0 < z.1 && z.0 < o.z.1) {
        if geom::parallel(a, b, o.start, o.end) {
            continue;
        }
        let Some(x) = geom::line_intersection(a, b, o.start, o.end) else { continue };
        let reach = t.max(o.t);
        let along = (x - o.start).dot((o.end - o.start).unit());
        let d = x.dist(p);
        if d <= reach && (-reach..=o.start.dist(o.end) + reach).contains(&along) && best.is_none_or(|(bd, _)| d < bd) {
            best = Some((d, x));
        }
    }
    // Never so far that the wall turns round or vanishes.
    let (_, x) = best?;
    let (s, e) = if at_end { (w.start, x) } else { (x, w.end) };
    ((e - s).dot(b - a) > TOL * (b - a).length()).then_some(x)
}

/// The walls by cell of plan and height, for [`meet`]: each in every cell its box (its ends' box, its heights) overlaps, and
/// in those of each box it has had since, so a wall moved is still found where it was; and its ends by small cells of plan, at
/// any height. An end may meet only a wall whose line passes within twice the thickest wall of it (it moves at most a
/// thickness, onto a line at most a thickness past the wall's end) at a height they share, so the cells round it hold every
/// wall it may meet, and some it can't, which [`meet_at`] passes over as it always has. A tower's storeys stand over each other
/// in plan, so the cells are of height too.
struct Near {
    /// How far round an end to look, mm: twice the thickest wall, and a millimetre for the sums' rounding.
    reach: f64,
    /// A cell's side in plan, and its height, mm.
    cell: f64,
    band: f64,
    cells: HashMap<(i64, i64, i64), Vec<usize>>,
    /// Walls found everywhere: one whose box isn't finite or covers more cells than are worth listing.
    everywhere: Vec<usize>,
    /// The walls by where their ends are, in cells of `END` mm; an end that isn't finite touches nothing.
    ends: HashMap<(i64, i64), Vec<usize>>,
}

impl Near {
    /// The most cells one wall is listed in; a longer or taller one is looked at from every end.
    const MOST_CELLS: i64 = 4096;
    /// An end cell's side, mm: past twice [`TOL`], so the cells round an end's hold every end within it.
    const END: f64 = 16.0;

    /// None where the walls are too thick for cells to help (a reach past a kilometre): every end then looks at every wall.
    fn new(walls: &[RawWall]) -> Option<Near> {
        let thickest = walls.iter().map(|w| w.t).filter(|t| t.is_finite()).fold(0.0_f64, f64::max);
        let reach = 2.0 * thickest + TOL + 1.0;
        if reach > 1e6 {
            return None;
        }
        let mut near = Near {
            reach,
            cell: (2.0 * reach).max(2000.0),
            band: 4000.0,
            cells: HashMap::new(),
            everywhere: Vec::new(),
            ends: HashMap::new(),
        };
        for (i, w) in walls.iter().enumerate() {
            near.add(i, w.start, w.end, w.z);
        }
        Some(near)
    }

    /// `v` in cells of `side`, none when it isn't finite or is too far for one.
    fn at(v: f64, side: f64) -> Option<i64> {
        let c = (v / side).floor();
        // Within 1e15, a whole number is an i64 exactly.
        (c.is_finite() && c.abs() < 1e15).then_some(c as i64)
    }

    /// The cells from `lo` to `hi` in plan and from `z.0` to `z.1` up, none when they aren't finite or are too many.
    fn span(&self, lo: P2, hi: P2, z: (f64, f64)) -> Option<[std::ops::RangeInclusive<i64>; 3]> {
        let (x0, x1) = (Self::at(lo.0, self.cell)?, Self::at(hi.0, self.cell)?);
        let (y0, y1) = (Self::at(lo.1, self.cell)?, Self::at(hi.1, self.cell)?);
        let (z0, z1) = (Self::at(z.0.min(z.1), self.band)?, Self::at(z.0.max(z.1), self.band)?);
        let count = (x1 - x0 + 1).saturating_mul(y1 - y0 + 1).saturating_mul(z1 - z0 + 1);
        (count <= Self::MOST_CELLS).then_some([x0..=x1, y0..=y1, z0..=z1])
    }

    /// Lists wall `i`, from `a` to `b` and from `z.0` to `z.1` up, in the cells its box overlaps, and its ends.
    fn add(&mut self, i: usize, a: P2, b: P2, z: (f64, f64)) {
        let lo = P2(a.0.min(b.0), a.1.min(b.1));
        let hi = P2(a.0.max(b.0), a.1.max(b.1));
        match self.span(lo, hi, z) {
            Some([xs, ys, zs]) => {
                for x in xs {
                    for y in ys.clone() {
                        for k in zs.clone() {
                            let list = self.cells.entry((x, y, k)).or_default();
                            if list.last() != Some(&i) {
                                list.push(i);
                            }
                        }
                    }
                }
            }
            None => self.everywhere.push(i),
        }
        for p in [a, b] {
            if let (Some(x), Some(y)) = (Self::at(p.0, Self::END), Self::at(p.1, Self::END)) {
                let list = self.ends.entry((x, y)).or_default();
                if list.last() != Some(&i) {
                    list.push(i);
                }
            }
        }
    }

    /// The walls whose ends may be within [`TOL`] of `p`, at any height, and others, each once, in increasing order.
    fn touching(&self, p: P2) -> Vec<usize> {
        let (Some(x), Some(y)) = (Self::at(p.0, Self::END), Self::at(p.1, Self::END)) else { return Vec::new() };
        let mut found: Vec<usize> = (x - 1..=x + 1)
            .flat_map(|x| (y - 1..=y + 1).map(move |y| (x, y)))
            .filter_map(|k| self.ends.get(&k))
            .flatten()
            .copied()
            .collect();
        found.sort_unstable();
        found.dedup();
        found
    }

    /// The walls an end at `p` of a wall from `z.0` to `z.1` up may meet, and others, each once, in increasing order.
    fn around(&self, p: P2, z: (f64, f64)) -> Vec<usize> {
        let r = self.reach;
        let mut found = self.everywhere.clone();
        match self.span(P2(p.0 - r, p.1 - r), P2(p.0 + r, p.1 + r), z) {
            Some([xs, ys, zs]) => {
                for x in xs {
                    for y in ys.clone() {
                        for k in zs.clone() {
                            found.extend(self.cells.get(&(x, y, k)).into_iter().flatten());
                        }
                    }
                }
            }
            // An end or a height that isn't finite, or a wall too tall: every wall, as before.
            None => found.extend(self.cells.values().flatten()),
        }
        found.sort_unstable();
        found.dedup();
        found
    }
}

/// Whether element `id`'s layer set usage stacks its layers up its own axis (`.POSITIVE.`), so its
/// first is at its back: a wall's right, a slab's bottom; none without a usage.
fn stacked_up(r: &Reader, l: &Links, id: u64) -> Option<bool> {
    let usage = l.material.get(&id).and_then(|x| r.get(*x)).filter(|u| u.name == "IFCMATERIALLAYERSETUSAGE")?;
    Some(enumeration(usage.args.get(2)) == Some("POSITIVE"))
}

/// The layers the file gives element `id`, or its type: its layer set's, each its material's name,
/// its thickness, and what it does by its category; none unless they add up to `t` within a
/// millimetre, nor where they wouldn't make a type.
fn layers_of(r: &Reader, l: &Links, id: u64, t: f64) -> Vec<Layer> {
    let Some(mut set) = l.material.get(&id).or_else(|| l.typed.get(&id).and_then(|ty| l.material.get(ty))).and_then(|x| r.get(*x)) else {
        return Vec::new();
    };
    if set.name == "IFCMATERIALLAYERSETUSAGE" {
        match r.at(set.args.first()) {
            Some(x) => set = x,
            None => return Vec::new(),
        }
    }
    if set.name != "IFCMATERIALLAYERSET" || list(set.args.first()).len() > MAX_LAYERS {
        return Vec::new();
    }
    let mut layers: Vec<Layer> = refs(set.args.first())
        .into_iter()
        .filter_map(|id| r.get(id))
        .filter(|x| x.name == "IFCMATERIALLAYER")
        .map(|x| {
            let thickness = r.len(x.args.get(1)).map_or(f64::NAN, |t| (t * 100.0).round() / 100.0);
            let function = match text(x.args.get(5)) {
                _ if thickness == 0.0 => Function::Membrane,
                Some("LoadBearing") => Function::Structure,
                Some(msg!("Insulation")) => Function::Thermal,
                Some(ui_msg!("Finish")) => Function::Finish,
                Some(ui_msg!("Substrate")) => Function::Substrate,
                Some(msg!("Membrane")) => Function::Membrane,
                _ => Function::Substrate,
            };
            // A layer named or described as variable is the one a shaped slab's fall tapers (MOD-16).
            let variable = [3, 4].iter().any(|&k| text(x.args.get(k)).is_some_and(|t| t.trim().eq_ignore_ascii_case("variable")));
            Layer {
                function,
                material: r.at(x.args.first()).and_then(|m| text(m.args.first())).map(clip).unwrap_or_default(),
                thickness,
                variable,
                ..Layer::default()
            }
        })
        .collect();
    // One at most.
    if let Some(first) = layers.iter().position(|l| l.variable) {
        layers.iter_mut().skip(first + 1).for_each(|l| l.variable = false);
    }
    let sum: f64 = layers.iter().map(|l| l.thickness).sum();
    if layers.is_empty()
        || layers.len() > MAX_LAYERS
        || layers.iter().any(|l| !(0.0..=MAX_COORD).contains(&l.thickness))
        || (sum - t).abs() > 1.0
    {
        return Vec::new();
    }
    // A file that says nothing of what its layers do: the thickest carries the rest.
    let told = refs(set.args.first()).into_iter().filter_map(|id| r.get(id)).any(|x| text(x.args.get(5)).is_some());
    if !told
        && let Some(k) = (0..layers.len()).max_by(|a, b| layers[*a].thickness.total_cmp(&layers[*b].thickness))
        && let Some(l) = layers.get_mut(k)
    {
        l.function = Function::Structure;
    }
    layers
}

/// The colours a file shades its materials in, by their names, and how see-through (percent): each material's surface style's.
fn material_colours(r: &Reader, ids: &[u64]) -> HashMap<String, ([u8; 3], u8)> {
    let mut out = HashMap::new();
    // Surface styles by their own names, which name materials as BIMCraft and Revit write them;
    // then the materials' styles, over them.
    for id in ids {
        if let Some(x) = r.get(*id).filter(|x| x.name == "IFCSURFACESTYLE")
            && let (Some(name), Some(c)) = (text(x.args.first()), colour(r, vec![*id]))
        {
            out.insert(clip(name), c);
        }
    }
    for e in ids.iter().filter_map(|id| r.get(*id)).filter(|e| e.name == "IFCMATERIALDEFINITIONREPRESENTATION") {
        let Some(name) = r.at(e.args.get(3)).and_then(|m| text(m.args.first())) else { continue };
        let items = refs(e.args.get(2)).into_iter().filter_map(|rep| r.get(rep)).flat_map(|rep| refs(rep.args.get(3)));
        if let Some(c) = colour(r, items.filter_map(|i| r.get(i)).flat_map(|i| refs(i.args.get(1))).collect()) {
            out.insert(clip(name), c);
        }
    }
    out
}

#[derive(Default)]
struct MaterialProps {
    density: Option<f64>,
    mass_per_m2: Option<f64>,
    grade: Option<String>,
}

/// Physical properties carried on materials via IFCMATERIALPROPERTIES: density (kg/m³),
/// mass per area (kg/m²), and structural grade or strength class.
fn material_properties(r: &Reader, ids: &[u64]) -> HashMap<String, MaterialProps> {
    let mut out: HashMap<String, MaterialProps> = HashMap::new();
    for e in ids.iter().filter_map(|id| r.get(*id)).filter(|e| e.name == "IFCMATERIALPROPERTIES") {
        let Some(name) = r.at(e.args.get(3)).and_then(|m| text(m.args.first())).map(clip) else { continue };
        let entry = out.entry(name).or_default();
        for pid in refs(e.args.get(2)) {
            let Some(p) = r.get(pid).filter(|p| p.name == "IFCPROPERTYSINGLEVALUE") else { continue };
            let Some(prop_name) = text(p.args.first()) else { continue };
            let number = |v: Option<&V>| match v {
                Some(V::Typed(_, inner)) => real(Some(inner)),
                other => real(other),
            };
            match prop_name {
                "MassDensity" => {
                    if let Some(v) = number(p.args.get(2)).filter(|v| v.is_finite() && (0.0..=crate::takeoff::MAX_DENSITY).contains(v)) {
                        entry.density = Some(v);
                    }
                }
                "MassPerArea" => {
                    if let Some(v) = number(p.args.get(2)).filter(|v| v.is_finite() && (0.0..=crate::takeoff::MAX_MASS_PER_M2).contains(v))
                    {
                        entry.mass_per_m2 = Some(v);
                    }
                }
                "Grade" | "StrengthClass" => {
                    if let Some(v) = text(p.args.get(2)).map(str::trim).filter(|s| !s.is_empty()) {
                        entry.grade = Some(clip(v));
                    }
                }
                _ => {}
            }
        }
    }
    out
}

/// The colour `styles` shade with, and how see-through they make it, percent (a shading's or rendering's second argument, 1 for
/// clear): in IFC2x3 through style assignments; a surface style's, its
/// shading's or its rendering's.
fn colour(r: &Reader, mut styles: Vec<u64>) -> Option<([u8; 3], u8)> {
    let mut seen = HashSet::new();
    while let Some(id) = styles.pop() {
        let Some(x) = r.get(id).filter(|_| seen.insert(id)) else { continue };
        match x.name.as_str() {
            "IFCPRESENTATIONSTYLEASSIGNMENT" => styles.extend(refs(x.args.first())),
            "IFCSURFACESTYLE" => styles.extend(refs(x.args.get(2))),
            "IFCSURFACESTYLESHADING" | "IFCSURFACESTYLERENDERING" => {
                if let Some(c) = r.at(x.args.first()).filter(|c| c.name == "IFCCOLOURRGB") {
                    let byte = |i: usize| real(c.args.get(i)).map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8);
                    if let (Some(red), Some(green), Some(blue)) = (byte(1), byte(2), byte(3)) {
                        let clear = real(x.args.get(1)).filter(|v| v.is_finite()).map_or(0, |v| (v.clamp(0.0, 1.0) * 100.0).round() as u8);
                        return Some(([red, green, blue], clear));
                    }
                }
            }
            _ => {}
        }
    }
    None
}

/// The colour each representation item is styled in: a space's, a room's colour on plans.
fn item_colours(r: &Reader, ids: &[u64]) -> HashMap<u64, [u8; 3]> {
    let styled = ids.iter().filter_map(|id| r.get(*id)).filter(|e| e.name == "IFCSTYLEDITEM");
    styled.filter_map(|e| Some((reference(e.args.first())?, colour(r, refs(e.args.get(1)))?.0))).collect()
}

/// How a representation item is shaded: by a surface style of a name, which a material of that name takes the colour of;
/// or by a colour and how see-through, percent (a style of no name, a colour map's colour).
#[derive(Clone, Debug, PartialEq)]
enum Look {
    Named(String),
    Colour([u8; 3], u8),
}

impl Look {
    /// The material a form of this look is made of: the style's name, or one named for the colour (`Colour FF8000`, and
    /// `25%` after it where it is see-through).
    fn material(&self) -> String {
        match self {
            Look::Named(n) => n.clone(),
            Look::Colour([r, g, b], 0) => format!("Colour {r:02X}{g:02X}{b:02X}"),
            Look::Colour([r, g, b], t) => format!("Colour {r:02X}{g:02X}{b:02X} {t}%"),
        }
    }
}

/// The looks a file gives: each representation item's, from the styled item that names it, and each tessellated face set's
/// colour map, its colours and each face's index into them (from 1).
#[derive(Default)]
struct Looks {
    items: HashMap<u64, Look>,
    maps: HashMap<u64, (Vec<Look>, Vec<usize>)>,
}

/// The looks of the file's styled items (a surface style straight, as IFC4 lets one say, or through IFC2x3's style
/// assignments; a named one by its name, one of no name by its colour) and of its indexed colour maps (each colour, as
/// see-through as the map's opacity leaves it: 1 opaque, none opaque).
fn looks(r: &Reader, ids: &[u64]) -> Looks {
    let mut out = Looks::default();
    for e in ids.iter().filter_map(|id| r.get(*id)) {
        match e.name.as_str() {
            "IFCSTYLEDITEM" => {
                let Some(item) = reference(e.args.first()) else { continue };
                let mut styles = refs(e.args.get(1));
                let mut seen = HashSet::new();
                while let Some(id) = styles.pop() {
                    let Some(x) = r.get(id).filter(|_| seen.insert(id)) else { continue };
                    match x.name.as_str() {
                        "IFCPRESENTATIONSTYLEASSIGNMENT" => styles.extend(refs(x.args.first())),
                        "IFCSURFACESTYLE" => {
                            let look = match text(x.args.first()) {
                                Some(n) => Some(Look::Named(clip(n))),
                                None => colour(r, vec![id]).map(|(c, t)| Look::Colour(c, t)),
                            };
                            if let Some(look) = look {
                                out.items.entry(item).or_insert(look);
                            }
                        }
                        _ => {}
                    }
                }
            }
            "IFCINDEXEDCOLOURMAP" => {
                let Some(set) = reference(e.args.first()) else { continue };
                let clear = real(e.args.get(1)).map_or(0, |o| ((1.0 - o.clamp(0.0, 1.0)) * 100.0).round() as u8);
                let rgb = r.at(e.args.get(2)).map(|l| list(l.args.first())).unwrap_or_default();
                let colours: Vec<Look> = rgb
                    .iter()
                    .take(MAX_POINTS)
                    .filter_map(|c| match r.coords(Some(c)).as_slice() {
                        [red, green, blue] => {
                            Some(Look::Colour([*red, *green, *blue].map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8), clear))
                        }
                        _ => None,
                    })
                    .collect();
                // A colour that isn't three numbers leaves the index past it pointing at another: none of them is read.
                if colours.len() == rgb.len().min(MAX_POINTS) {
                    out.maps.insert(set, (colours, indices(e.args.get(3))));
                }
            }
            _ => {}
        }
    }
    out
}

/// The material the file associates element `id`, or its type, with, by name: a material's, or
/// the first of a set's, a list's, a layer set's or a profile set's.
fn element_material(r: &Reader, l: &Links, id: u64) -> Option<String> {
    let mut at = l.material.get(&id).or_else(|| l.typed.get(&id).and_then(|t| l.material.get(t))).and_then(|x| r.get(*x))?;
    for _ in 0..8 {
        at = match at.name.as_str() {
            "IFCMATERIAL" => return text(at.args.first()).map(clip),
            "IFCMATERIALCONSTITUENTSET" => r.get(*refs(at.args.get(2)).first()?)?,
            "IFCMATERIALCONSTITUENT" => r.at(at.args.get(2))?,
            "IFCMATERIALLIST" | "IFCMATERIALLAYERSET" => r.get(*refs(at.args.first()).first()?)?,
            "IFCMATERIALLAYERSETUSAGE" | "IFCMATERIALLAYER" | "IFCMATERIALPROFILESETUSAGE" => r.at(at.args.first())?,
            "IFCMATERIALPROFILESET" => r.get(*refs(at.args.get(2)).first()?)?,
            "IFCMATERIALPROFILE" => r.at(at.args.get(2))?,
            _ => return None,
        };
    }
    None
}

/// Triangle `t` read from its least corner on, turned as it is: so the same triangle reads the same.
fn settled(t: [P3; 3]) -> [P3; 3] {
    let least = |p: &P3, q: &P3| p[0].total_cmp(&q[0]).then(p[1].total_cmp(&q[1])).then(p[2].total_cmp(&q[2])).is_le();
    let [a, b, c] = t;
    if least(&a, &b) && least(&a, &c) {
        [a, b, c]
    } else if least(&b, &c) {
        [b, c, a]
    } else {
        [c, a, b]
    }
}

/// `forms` as copies of one shape are told apart by: every length to a tenth of a millimetre (a point of a mesh, a
/// sketch's, a from or a to), an arc's turn to a thousandth of a degree.
fn identity(forms: &[Form]) -> Vec<Form> {
    use crate::family::sketch::FormCurve;
    let tenth = |v: f64| (v * 1e1).round() / 1e1 + 0.0;
    let length = |e: &Expr| match e {
        Expr::Number(v) => Expr::Number(tenth(*v)),
        other => other.clone(),
    };
    forms
        .iter()
        .map(|f| {
            let mut f = f.clone();
            if !f.mesh.is_empty() {
                f.mesh = Arc::new(f.mesh.iter().map(|t| t.map(|p| p.map(tenth))).collect());
            }
            for l in &mut f.sketch {
                l.curve = match &l.curve {
                    FormCurve::Line { start, end, turn } => FormCurve::Line {
                        start: start.clone().map(|e| length(&e)),
                        end: end.clone().map(|e| length(&e)),
                        turn: turn.as_ref().map(|t| match t {
                            Expr::Number(v) => Expr::Number((v * 1e3).round() / 1e3 + 0.0),
                            other => other.clone(),
                        }),
                    },
                    FormCurve::Circle { centre, radius } => {
                        FormCurve::Circle { centre: centre.clone().map(|e| length(&e)), radius: length(radius) }
                    }
                    other => {
                        let mut line = crate::family::sketch::FormLine { curve: other.clone(), ..l.clone() };
                        line.exprs_mut().into_iter().for_each(|e| *e = length(e));
                        line.curve
                    }
                };
                (l.id, l.guid) = (0, Guid::default());
            }
            (f.from, f.to) = (length(&f.from), length(&f.to));
            f
        })
        .collect()
}

/// A key for forms' shapes and what they're made of: the same forms, the same key.
fn shape_key(forms: &[Form]) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    for f in forms {
        f.material.hash(&mut h);
        f.mesh.iter().flatten().flatten().for_each(|x| x.to_bits().hash(&mut h));
    }
    h.finish()
}

/// Forms' mirror images across their x axis, as a mirrored component shows them.
fn mirrored(forms: &[Form]) -> Vec<Form> {
    let flip = |p: P3| [p[0], -p[1] + 0.0, p[2]];
    forms
        .iter()
        .map(|f| Form { mesh: Arc::new(f.mesh.iter().map(|[a, b, c]| settled([flip(*a), flip(*c), flip(*b)])).collect()), ..f.clone() })
        .collect()
}

/// How far apart, mm, two copies' lengths may be and the copies still be one shape where their triangles differ ([`close`]).
const LIKE: f64 = 0.01;

/// What a form of triangles is told apart by when its triangles are not the same to the bit, as where a reader cut a curved
/// solid's faces into triangles itself, or a mirrored copy's in another order: what it is made of and, of the solid its
/// triangles close, its volume, its surface's area, its centre, its second moments about that centre (for each unit of its
/// volume, so in mm²) and its box. None of these hangs on how its faces were cut into triangles, or in what order.
#[derive(Clone, Debug, PartialEq)]
struct Moments {
    material: String,
    volume: f64,
    area: f64,
    centre: P3,
    second: [f64; 6],
    lo: P3,
    hi: P3,
}

/// Each of `forms`' [`Moments`]: none where one isn't a form of triangles (a sketched form is told apart by its sketch).
fn moments(forms: &[Form]) -> Option<Vec<Moments>> {
    forms
        .iter()
        .map(|f| {
            if !f.sketch.is_empty() || f.mesh.is_empty() {
                return None;
            }
            let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
            for p in f.mesh.iter().flatten() {
                for k in 0..3 {
                    (lo[k], hi[k]) = (lo[k].min(p[k]), hi[k].max(p[k]));
                }
            }
            // About the box's corner, so far copies' sums don't lose their last bits to where they stand.
            let (mut volume, mut area, mut first, mut second) = (0.0, 0.0, [0.0; 3], [0.0; 6]);
            const PAIRS: [(usize, usize); 6] = [(0, 0), (1, 1), (2, 2), (0, 1), (0, 2), (1, 2)];
            for t in f.mesh.iter() {
                let [a, b, c] = t.map(|p| sub(p, lo));
                let n = cross(sub(b, a), sub(c, a));
                area += dot(n, n).sqrt() / 2.0;
                // The tetrahedron from the corner to the triangle, signed: its volume, and its first and second moments.
                let det = dot(a, cross(b, c));
                volume += det / 6.0;
                let s: P3 = std::array::from_fn(|k| a[k] + b[k] + c[k]);
                for k in 0..3 {
                    first[k] += det / 24.0 * s[k];
                }
                for (m, (i, j)) in second.iter_mut().zip(PAIRS) {
                    *m += det / 120.0 * (a[i] * a[j] + b[i] * b[j] + c[i] * c[j] + s[i] * s[j]);
                }
            }
            if volume.abs() < 1e-12 {
                return None;
            }
            let centre: P3 = std::array::from_fn(|k| first[k] / volume);
            let second = std::array::from_fn(|n| {
                let (i, j) = PAIRS[n];
                second[n] / volume - centre[i] * centre[j]
            });
            Some(Moments { material: f.material.clone(), volume, area, centre: std::array::from_fn(|k| centre[k] + lo[k]), second, lo, hi })
        })
        .collect()
}

/// Whether forms of moments `a` and `b` are one shape: the same materials in the same order, and every length within
/// [`LIKE`] (an area or a volume within what moving its surface so far changes, and a millionth of itself for rounding).
fn close(a: &[Moments], b: &[Moments]) -> bool {
    a.len() == b.len()
        && a.iter().zip(b).all(|(a, b)| {
            let size: f64 = (0..3).map(|k| a.hi[k] - a.lo[k]).sum();
            let near = |x: f64, y: f64, tol: f64| (x - y).abs() <= tol + 1e-6 * x.abs().max(y.abs());
            a.material == b.material
                && (0..3).all(|k| near(a.lo[k], b.lo[k], LIKE) && near(a.hi[k], b.hi[k], LIKE) && near(a.centre[k], b.centre[k], LIKE))
                && near(a.volume, b.volume, LIKE * a.area.max(b.area))
                && near(a.area, b.area, 8.0 * LIKE * size)
                && (0..6).all(|n| near(a.second[n], b.second[n], 2.0 * LIKE * size))
        })
}

/// What telling whose type one copy is by its surface may cost, over every type it is held against: past either, the copy is
/// a type of its own. A file may bring bodies made to fill every cell.
struct Work {
    /// Triangles put in the cells of grids ([`Cells`]), each once for every cell it is in: four bytes each.
    entries: usize,
    /// Triangles that points are held against.
    checks: usize,
}

impl Default for Work {
    fn default() -> Work {
        Work { entries: 8_000_000, checks: 100_000_000 }
    }
}

/// `n` off `left`: none where it hasn't that many.
fn spend(left: &mut usize, n: usize) -> Option<()> {
    *left = left.checked_sub(n)?;
    Some(())
}

/// Triangles in the cells of a grid over their box, each in every cell its own box, grown by [`LIKE`], meets: a point's
/// cell holds every triangle within [`LIKE`] of it.
struct Cells<'a> {
    tris: &'a [[P3; 3]],
    lo: P3,
    size: P3,
    n: [usize; 3],
    cells: Vec<Vec<u32>>,
}

impl<'a> Cells<'a> {
    /// The grid of `tris`: none where it takes more entries than `work` has left, before it takes any.
    fn new(tris: &'a [[P3; 3]], work: &mut Work) -> Option<Self> {
        let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
        for p in tris.iter().flatten() {
            for k in 0..3 {
                (lo[k], hi[k]) = (lo[k].min(p[k] - LIKE), hi[k].max(p[k] + LIKE));
            }
        }
        // About as many cells along the box's longest side as the cube root of the triangles, at most 24.
        let longest = (0..3).map(|k| hi[k] - lo[k]).fold(0.0, f64::max);
        let per = (tris.len() as f64).cbrt().ceil().clamp(1.0, 24.0);
        let n: [usize; 3] = std::array::from_fn(|k| ((hi[k] - lo[k]) / longest * per).ceil().clamp(1.0, 24.0) as usize);
        let size: P3 = std::array::from_fn(|k| (hi[k] - lo[k]) / n[k] as f64);
        let mut grid = Cells { tris, lo, size, n, cells: Vec::new() };
        for t in tris {
            spend(&mut work.entries, grid.span(t).iter().map(|(a, b)| b - a + 1).product())?;
        }
        grid.cells = vec![Vec::new(); n[0] * n[1] * n[2]];
        for (i, t) in tris.iter().enumerate() {
            let span = grid.span(t);
            for x in span[0].0..=span[0].1 {
                for y in span[1].0..=span[1].1 {
                    for z in span[2].0..=span[2].1 {
                        grid.cells[(x * n[1] + y) * n[2] + z].push(i as u32);
                    }
                }
            }
        }
        Some(grid)
    }

    /// The cells `t`'s box, grown by [`LIKE`], meets: the first and the last along each axis.
    fn span(&self, t: &[P3; 3]) -> [(usize, usize); 3] {
        std::array::from_fn(|k| {
            let (a, b) = t.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), p| (a.min(p[k]), b.max(p[k])));
            (self.at(k, a - LIKE), self.at(k, b + LIKE))
        })
    }

    /// The cell along axis `k` that `v` falls in, the nearest one where it falls outside.
    fn at(&self, k: usize, v: f64) -> usize {
        (((v - self.lo[k]) / self.size[k]).floor().max(0.0) as usize).min(self.n[k] - 1)
    }

    /// Whether `near` holds for a triangle that may lie within [`LIKE`] of `p`: for none where `p` is outside the grid. `None`
    /// where its cell has more triangles than `work` has checks left.
    fn any(&self, p: P3, work: &mut Work, near: impl Fn(&[P3; 3]) -> bool) -> Option<bool> {
        let inside = (0..3).all(|k| p[k] >= self.lo[k] && p[k] <= self.lo[k] + self.size[k] * self.n[k] as f64);
        if !inside {
            return Some(false);
        }
        let cell = &self.cells[(self.at(0, p[0]) * self.n[1] + self.at(1, p[1])) * self.n[2] + self.at(2, p[2])];
        spend(&mut work.checks, cell.len())?;
        Some(cell.iter().any(|&i| near(&self.tris[i as usize])))
    }
}

/// The square of how far `p` is from triangle `t`: from the nearest point of it, inside, on an edge or a corner.
fn far2(p: P3, t: &[P3; 3]) -> f64 {
    let [a, b, c] = *t;
    let d2 = |q: P3| dot(sub(p, q), sub(p, q));
    let (ab, ac) = (sub(b, a), sub(c, a));
    let (n, area) = (cross(ab, ac), dot(cross(ab, ac), cross(ab, ac)));
    let edge = |q: P3, r: P3| {
        let e = sub(r, q);
        let s = if dot(e, e) > 0.0 { (dot(sub(p, q), e) / dot(e, e)).clamp(0.0, 1.0) } else { 0.0 };
        d2(add(q, mul(e, s)))
    };
    let edges = || edge(a, b).min(edge(b, c)).min(edge(c, a));
    if area <= 1e-24 {
        return edges();
    }
    // Inside when `p` stands on the inner side of each edge, seen along the normal: then its height over the plane.
    let inner = |q: P3, r: P3| dot(cross(sub(r, q), sub(p, q)), n) >= 0.0;
    if inner(a, b) && inner(b, c) && inner(c, a) {
        let h = dot(sub(p, a), n);
        return h * h / area;
    }
    edges()
}

/// Whether every point `a` is sampled at (each triangle's corners, the middles of its edges and its centre) lies within
/// [`LIKE`] of `b`'s triangles. Both ways round, it tells apart two solids whose moments agree, such as a solid and its
/// mirror image where its hand doesn't show in them, or holes in other places. `None` past what `work` has left.
fn lies_on(a: &[[P3; 3]], b: &Cells, work: &mut Work) -> Option<bool> {
    let tol = LIKE * LIKE;
    let mid = |p: P3, q: P3| mul(add(p, q), 0.5);
    for t in a {
        let centre = mul(add(t[0], add(t[1], t[2])), 1.0 / 3.0);
        for p in [t[0], t[1], t[2], mid(t[0], t[1]), mid(t[1], t[2]), mid(t[2], t[0]), centre] {
            if !b.any(p, work, |u| far2(p, u) <= tol)? {
                return Some(false);
            }
        }
    }
    Some(true)
}

/// Whether each triangle of `a` has one of `b`'s on the same corners, each within [`LIKE`]: copies cut into triangles the
/// same way (as a symmetric solid and its mirror image, often, are not, their triangles crossing its faces the other way).
/// `None` past what `work` has left.
fn same_triangles(a: &[[P3; 3]], b: &Cells, work: &mut Work) -> Option<bool> {
    let tol = LIKE * LIKE;
    let near = |p: P3, q: P3| dot(sub(p, q), sub(p, q)) <= tol;
    if a.len() != b.tris.len() {
        return Some(false);
    }
    for t in a {
        let centre = mul(add(t[0], add(t[1], t[2])), 1.0 / 3.0);
        if !b.any(centre, work, |u| (0..3).any(|r| (0..3).all(|i| near(t[i], u[(i + r) % 3]))))? {
            return Some(false);
        }
    }
    Some(true)
}

/// Which way a copy of forms `copy` (of moments `sig`; `flipped`, its mirror image, of moments `flipped_sig`) is the type of
/// forms `theirs` (of moments `their_sig`) where their triangles are not the same to the bit: `Some(false)` as it is,
/// `Some(true)` mirrored, `None` neither. Their moments must agree ([`close`]) and every form's surface lie on the type's,
/// and the type's on it ([`lies_on`]). Where both ways do (a solid that is its own mirror image), the way whose triangles
/// are the type's ([`same_triangles`]) is kept, so a mirrored copy written as the type's mirror image comes back mirrored;
/// failing that, as it is. Neither, too, once telling would cost more than `work` has left.
fn like_type(
    copy: &[Form],
    sig: Option<&[Moments]>,
    flipped: &[Form],
    flipped_sig: Option<&[Moments]>,
    theirs: &[Form],
    their_sig: &[Moments],
    work: &mut Work,
) -> Option<bool> {
    let agree = |s: Option<&[Moments]>| s.is_some_and(|s| close(s, their_sig));
    let (plain, mirror) = (agree(sig), agree(flipped_sig));
    if !plain && !mirror {
        return None;
    }
    let grids: Vec<Cells> = theirs.iter().map(|f| Cells::new(&f.mesh, work)).collect::<Option<_>>()?;
    let fits = |forms: &[Form], work: &mut Work| {
        if forms.len() != theirs.len() {
            return Some(false);
        }
        for ((f, t), g) in forms.iter().zip(theirs).zip(&grids) {
            if !lies_on(&f.mesh, g, work)? || !lies_on(&t.mesh, &Cells::new(&f.mesh, work)?, work)? {
                return Some(false);
            }
        }
        Some(true)
    };
    match (plain && fits(copy, work)?, mirror && fits(flipped, work)?) {
        (true, true) => {
            let cut = |forms: &[Form], work: &mut Work| {
                for (f, g) in forms.iter().zip(&grids) {
                    if !same_triangles(&f.mesh, g, work)? {
                        return Some(false);
                    }
                }
                Some(true)
            };
            Some(!cut(copy, work)? && cut(flipped, work)?)
        }
        (true, false) => Some(false),
        (false, true) => Some(true),
        (false, false) => None,
    }
}

/// A flat face's triangles, turned as it is: ears cut in its plane; past `MAX_PROFILE` corners,
/// a fan.
fn triangles(face: &[P3]) -> Vec<[P3; 3]> {
    let n = normal(face);
    if face.len() < 3 || dot(n, n) < 0.5 {
        return Vec::new();
    }
    let pt = |i: usize| face.get(i).copied().unwrap_or_default();
    if face.len() > crate::family::MAX_PROFILE {
        // ponytail: a fan, wrong for a large face that isn't convex; ear-cut faster if files bring them.
        return (1..face.len() - 1).map(|i| [pt(0), pt(i), pt(i + 1)]).collect();
    }
    let u = unit(cross(n, if n[0].abs() < 0.9 { [1.0, 0.0, 0.0] } else { [0.0, 1.0, 0.0] }));
    let v = cross(n, u);
    let ring: Vec<P2> = face.iter().map(|p| P2(dot(*p, u), dot(*p, v))).collect();
    geom::triangulate(&ring).into_iter().map(|[a, b, c]| [pt(a), pt(b), pt(c)]).collect()
}

/// A type of `map` like `same` says, by `base` or `base (2)`, `base (3)`… made as `new` when
/// there's none.
fn kind<T>(map: &mut BTreeMap<String, T>, base: &str, same: impl Fn(&T) -> bool, new: T) -> String {
    let base = clip(base);
    let mut new = Some(new);
    let mut n = 1;
    loop {
        let name = if n == 1 { base.clone() } else { format!("{base} ({n})") };
        match map.get(&name) {
            Some(t) if same(t) => return name,
            Some(_) => n += 1,
            None => {
                if let Some(t) = new.take() {
                    map.insert(name.clone(), t);
                }
                return name;
            }
        }
    }
}

/// `base`, or `base (2)`… whichever `taken` doesn't hold yet; then it does.
fn fresh(taken: &mut BTreeSet<String>, base: &str) -> String {
    let base = clip(base);
    let name = (1..).map(|n| if n == 1 { base.clone() } else { format!("{base} ({n})") }).find(|n| !taken.contains(n)).unwrap_or(base);
    taken.insert(name.clone());
    name
}

/// What a property of text holds, read as JSON of type `T`.
fn read_json<T: serde::de::DeserializeOwned>(p: &Entity) -> Result<T, String> {
    serde_json::from_str(text(p.args.get(2)).ok_or("it holds no text")?).map_err(|e| e.to_string())
}

/// Sets the part of the project's phasing that `field` is to `new`, if the project can have it; else it keeps what it had,
/// and the rule `new` breaks is the error.
fn adopt<T>(m: &mut Model, field: fn(&mut Model) -> &mut T, new: T) -> Result<(), String> {
    let old = std::mem::replace(field(m), new);
    let checked = phasing::check_project(m);
    if checked.is_err() {
        *field(m) = old;
    }
    checked
}

const WALLS: &[&str] = &["IFCWALL", "IFCWALLSTANDARDCASE", "IFCWALLELEMENTEDCASE"];
const OPENINGS: &[&str] = &["IFCDOOR", "IFCDOORSTANDARDCASE", "IFCWINDOW", "IFCWINDOWSTANDARDCASE"];
const SLABS: &[&str] = &["IFCSLAB", "IFCSLABSTANDARDCASE", "IFCSLABELEMENTEDCASE"];
const COLUMNS: &[&str] = &["IFCCOLUMN", "IFCCOLUMNSTANDARDCASE"];

/// The seed a file's own GUIDs are made from: the same text reads the same every time.
pub(crate) fn seed(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xCBF2_9CE4_8422_2325_u64, |h, b| (h ^ u64::from(*b)).wrapping_mul(0x0100_0000_01B3))
}

/// Reads IFC text into a model, named after the project (or `name`).
pub fn ifc(bytes: &[u8], name: &str) -> Result<Imported, String> {
    let file = step::parse(bytes)?;
    from_step(file, name, seed(bytes), &Budget::none())
}

/// What `ifc` does, from a file already parsed: `seed` is the hash of the text it was parsed from,
/// which names the elements the file leaves unnamed.
/// It stops with an error when the process has allocated past `budget` (`memory.rs`), checked at each element of the kinds a
/// file holds many of.
pub(crate) fn from_step(file: File, name: &str, seed: u64, budget: &Budget) -> Result<Imported, String> {
    let read = from_file(&file, name, seed, budget);
    // A big file is millions of entities, and letting them go takes a second: on a thread of its own, the model meanwhile
    // on its way to the window. Here where no thread can be had.
    if let Err(e) = std::thread::Builder::new().name("ifc-let-go".into()).spawn(move || drop(file)) {
        drop(e);
    }
    read
}

/// [`from_step`], the file borrowed.
fn from_file(file: &File, name: &str, seed: u64, budget: &Budget) -> Result<Imported, String> {
    if !file.schema.starts_with("IFC") {
        let schema = if file.schema.is_empty() { "no schema" } else { &file.schema };
        return Err(format!("this STEP file is in {schema}, not IFC"));
    }
    let (mm, rad) = units(file)?;
    let mut ids: Vec<u64> = file.entities.keys().copied().collect();
    ids.sort_unstable();
    // The file's entities by class, each class's in the order of their ids: a class is found in its list, not by going through
    // the whole file again, which took a tower's six million entities half a second each of the forty times.
    let mut by_class: HashMap<&str, Vec<u64>> = HashMap::new();
    for &id in &ids {
        if let Some(x) = file.entities.get(&id) {
            by_class.entry(x.name.as_str()).or_default().push(id);
        }
    }
    let named = |names: &[&str]| -> Vec<u64> {
        let mut found: Vec<u64> = names.iter().filter_map(|n| by_class.get(n)).flatten().copied().collect();
        found.sort_unstable();
        found.dedup();
        found
    };
    let l = Links::read(
        file,
        &named(&[
            "IFCRELCONTAINEDINSPATIALSTRUCTURE",
            "IFCRELAGGREGATES",
            "IFCRELVOIDSELEMENT",
            "IFCRELFILLSELEMENT",
            "IFCRELDEFINESBYTYPE",
            "IFCRELASSOCIATESMATERIAL",
            "IFCRELASSIGNSTOGROUP",
        ]),
    );
    // Far from the origin (a site at its map coordinates), the model comes nearer: by where its products stand, those contained in
    // the spatial structure and those aggregated into it or into each other, spaces among them (a room model has nothing else).
    let site = site_placement(&Reader::new(file, mm, rad, P2(0.0, 0.0)), &named(&["IFCSITE"]));
    let probe = Reader::new(file, mm, rad, P2(0.0, 0.0)).within(site);
    let product = |x: &&Entity| x.name == "IFCSPACE" || !SPATIAL.contains(&x.name.as_str());
    let origins: Vec<P3> =
        l.within.keys().chain(l.whole.keys()).filter_map(|id| probe.get(*id)).filter(product).map(|x| probe.frame(x).o).collect();
    let shift = match (span(origins.iter().map(|p| p[0])), span(origins.iter().map(|p| p[1]))) {
        (Some((x0, x1)), Some((y0, y1))) if x0.abs().max(x1.abs()).max(y0.abs()).max(y1.abs()) > 1e8 => {
            P2((x0 / 1000.0).floor() * 1000.0, (y0 / 1000.0).floor() * 1000.0)
        }
        _ => P2(0.0, 0.0),
    };
    let r = Reader::new(file, mm, rad, shift).within(site);
    // What an element is made of: its layers, when they add up to how thick it is, and so how thick. None when that comes to
    // no thickness at all (a body measured flat, or layers of nothing): no type can be made of it, so the element comes in as
    // a generic component of its class with the body it has (left unseen for them), never the file left unread.
    let made_of = |id: u64, t: f64| {
        let layers = layers_of(&r, &l, id, t);
        let t = if layers.is_empty() { t } else { layers.iter().map(|l| l.thickness).sum() };
        (t.is_finite() && t > 0.0).then_some((t, layers))
    };
    // A slab's from the top down: the other way round where its usage stacks them up from its bottom.
    let top_down = |id: u64, t: f64| {
        let (t, mut layers) = made_of(id, t)?;
        let up = r.get(id).is_some_and(|x| r.frame(x).z[2] >= 0.0);
        if stacked_up(&r, &l, id) == Some(up) {
            layers.reverse();
        }
        Some((t, layers))
    };
    let e = |id: u64| r.get(id);
    // What the window's box says while the file is read: the kind being read, and how many of it are done (`step`).
    let stage = |name: &'static str, total: usize| {
        if let Some(p) = budget.progress() {
            p.stage(name, total as u64);
        }
    };
    let step = || {
        if let Some(p) = budget.progress() {
            p.step(1);
        }
    };
    // A railing's parts (its rails, posts, balusters and panels) come in with it, as its type makes them: none on its own.
    let railing_part = |id: u64| l.whole.get(&id).and_then(|w| e(*w)).is_some_and(|w| w.name == "IFCRAILING");
    let named = |names: &[&str]| -> Vec<u64> {
        let mut found: Vec<u64> = names.iter().filter_map(|n| by_class.get(n)).flatten().copied().filter(|id| !railing_part(*id)).collect();
        found.sort_unstable();
        found.dedup();
        found
    };
    let who = |id: u64| {
        e(id).map_or_else(
            || format!("#{id}"),
            |x| format!("{} #{id}{}", x.name, text(x.args.get(2)).map_or_else(String::new, |n| format!(" '{n}'"))),
        )
    };
    let label = |id: u64| l.type_name.get(&id).cloned().or_else(|| e(id).and_then(|x| text(x.args.get(4))).map(String::from));
    let storey_of = |id: u64| {
        let mut at = id;
        for _ in 0..8 {
            at = *l.within.get(&at).or_else(|| l.whole.get(&at))?;
            if e(at).is_some_and(|x| x.name == "IFCBUILDINGSTOREY") {
                return Some(at);
            }
        }
        None
    };

    // What carries load: the elements whose `Pset_*Common` says `LoadBearing` is true.
    let bearing: HashSet<u64> = named(&["IFCRELDEFINESBYPROPERTIES"])
        .into_iter()
        .filter_map(e)
        .filter_map(|rel| {
            let set = reference(rel.args.get(5)).and_then(e).filter(|x| {
                x.name == "IFCPROPERTYSET" && text(x.args.get(2)).is_some_and(|n| n.starts_with("Pset_") && n.ends_with("Common"))
            })?;
            let loaded = refs(set.args.get(4)).into_iter().filter_map(e).any(|p| {
                p.name == "IFCPROPERTYSINGLEVALUE"
                    && text(p.args.first()) == Some("LoadBearing")
                    && matches!(p.args.get(2), Some(V::Typed(_, v)) if matches!(&**v, V::Enum(b) if b == "T"))
            });
            loaded.then(|| refs(rel.args.get(4)))
        })
        .flatten()
        .collect();

    // A wall's authored location line and attachment GlobalIds. Unknown or non-text values do not replace geometry.
    let mut wall_props: HashMap<u64, WallProps<'_>> = HashMap::new();
    for rel in named(&["IFCRELDEFINESBYPROPERTIES"]).into_iter().filter_map(e) {
        let Some(set) =
            reference(rel.args.get(5)).and_then(e).filter(|x| x.name == "IFCPROPERTYSET" && text(x.args.get(2)) == Some(crate::ifc::WALL))
        else {
            continue;
        };
        // Fixed-size borrowed fields prevent unknown-property count from multiplying the target fan-out.
        let mut said = WallProps::default();
        for p in refs(set.args.get(4)).into_iter().filter_map(e).filter(|p| p.name == "IFCPROPERTYSINGLEVALUE") {
            let name = text(p.args.first());
            match name {
                Some("Base") => said.base = r.len(p.args.get(2)),
                Some("Top") => said.top = r.len(p.args.get(2)),
                _ => {}
            }
            let Some(value) = text(p.args.get(2)) else { continue };
            match name {
                Some("Location") => said.location = Location::from_name(value),
                Some("AttachTop") => said.attach_top = Some(value),
                Some("AttachBase") => said.attach_base = Some(value),
                _ => {}
            }
        }
        for product in refs(rel.args.get(4)).into_iter().filter(|id| e(*id).is_some_and(|x| WALLS.contains(&x.name.as_str()))) {
            wall_props.insert(product, said);
        }
    }
    let located = |id: u64| wall_props.get(&id)?.location;
    // A wall's height: its body's, and as far past it as the file says its joins cut it short, over its placement at `foot`.
    let whole = |id: u64, foot: f64, (z0, z1): (f64, f64)| {
        let said = wall_props.get(&id).copied().unwrap_or_default();
        (said.base.map_or(z0, |z| z0.min(foot + z)), said.top.map_or(z1, |z| z1.max(foot + z)))
    };

    // What BIMCraft's property set on a run says: its justification and its category, by product.
    let mut run_props: HashMap<u64, (Option<Justify>, Option<String>)> = HashMap::new();
    for rel in named(&["IFCRELDEFINESBYPROPERTIES"]).into_iter().filter_map(e) {
        let Some(set) =
            reference(rel.args.get(5)).and_then(e).filter(|x| x.name == "IFCPROPERTYSET" && text(x.args.get(2)) == Some(crate::ifc::RUN))
        else {
            continue;
        };
        let said = |name: &str| {
            refs(set.args.get(4))
                .into_iter()
                .filter_map(e)
                .find(|p| p.name == "IFCPROPERTYSINGLEVALUE" && text(p.args.first()) == Some(name))
                .and_then(|p| match p.args.get(2) {
                    Some(V::Typed(_, v)) => match &**v {
                        V::Str(s) => Some(s.clone()),
                        _ => None,
                    },
                    _ => None,
                })
        };
        let (justify, category) = (said("Justification").and_then(|j| Justify::parse(&j)), said("Category"));
        for product in refs(rel.args.get(4)) {
            run_props.insert(product, (justify, category.clone()));
        }
    }

    let project = named(&["IFCPROJECT"]).first().and_then(|id| e(*id));
    let title = project.and_then(|p| text(p.args.get(2)).or_else(|| text(p.args.get(5)))).unwrap_or(name);
    let mut m = Model::new(&clip(title));
    m.elements.clear();
    m.next_id = FIRST_ID;
    let (mut skipped, mut seen): (Vec<String>, HashSet<u64>) = (Vec::new(), HashSet::new());
    // Each element made, and what it was in the file.
    let mut from: HashMap<Id, String> = HashMap::new();
    // The first element made of each in the file, which takes its GlobalId for its GUID.
    let mut origin: HashMap<u64, Id> = HashMap::new();
    let mut plot_guids: HashMap<Id, u128> = HashMap::new();
    // The elements made of each in the file.
    let mut elements_from: HashMap<u64, Vec<Id>> = HashMap::new();

    // Storeys, as levels, lowest first.
    let mut storeys: Vec<(u64, String, f64)> = named(&["IFCBUILDINGSTOREY"])
        .into_iter()
        .filter_map(|id| {
            let s = e(id)?;
            let z = match reference(s.args.get(5)) {
                Some(_) => r.frame(s).o[2],
                None => r.len(s.args.get(9)).unwrap_or(0.0),
            };
            Some((id, text(s.args.get(2)).or_else(|| text(s.args.get(7))).unwrap_or("Level").to_string(), (z * 1000.0).round() / 1000.0))
        })
        .collect();
    storeys.sort_by(|a, b| a.2.total_cmp(&b.2));
    if storeys.is_empty() {
        storeys.push((0, "Level 1".into(), 0.0));
    }
    let mut taken = BTreeSet::new();
    let mut level_of: HashMap<u64, Id> = HashMap::new();
    for (sid, n, z) in &storeys {
        let level = m.insert(Element::Level(Level::new(fresh(&mut taken, n), *z)));
        level_of.insert(*sid, level);
        origin.insert(*sid, level);
        seen.insert(*sid);
    }
    let levels: Vec<(Id, f64)> = m.levels().into_iter().map(|(id, lv)| (id, lv.elevation)).collect();
    // What's made points at a level, a wall, a stair by its id until the model is made: then at its GUID (`resolve`).
    let elevation = |level: Guid| levels.iter().find(|(id, _)| Guid::of_id(*id) == level).map_or(0.0, |(_, z)| *z);
    // An element's level: its storey's, else the highest at or below `z`.
    let level_for = |id: u64, z: f64| -> Guid {
        Guid::of_id(
            storey_of(id)
                .and_then(|s| level_of.get(&s).copied())
                .unwrap_or_else(|| levels.iter().rev().find(|(_, lz)| *lz <= z + 1.0).or(levels.first()).map_or(0, |(id, _)| *id)),
        )
    };
    let level_near = |z: f64| levels.iter().find(|(_, lz)| (lz - z).abs() <= 1.0).map(|(id, _)| Guid::of_id(*id));
    // Up to a level at `top` above `base`, else `top - bottom` tall.
    let topped = |base: Guid, bottom: f64, top: f64| -> (Option<Guid>, f64) {
        match levels.iter().find(|(id, lz)| Guid::of_id(*id) != base && *lz > elevation(base) + TOL && (lz - top).abs() <= 1.0) {
            Some((id, _)) => (Some(Guid::of_id(*id)), top - bottom),
            None => (None, top - bottom),
        }
    };
    let leave = |skipped: &mut Vec<String>, seen: &mut HashSet<u64>, id: u64, why: &str| {
        match e(id).and_then(|x| r.unread(x)).filter(|_| why == NO_BODY) {
            Some(because) => skipped.push(format!("{}: {why}: {because}", who(id))),
            None => skipped.push(format!("{}: {why}", who(id))),
        }
        seen.insert(id);
    };

    // Walls: the line the faces run along, and how thick they are across it.
    let mut raw: Vec<RawWall> = Vec::new();
    let products = named(WALLS);
    stage(ui_msg!("Reading walls"), products.len());
    r.ahead(&products);
    for id in products {
        budget.check()?;
        step();
        let Some(w) = e(id) else { continue };
        let faces = r.body(w);
        let pts: Vec<P3> = faces.iter().flatten().copied().collect();
        let axis = r.axis(w);
        let f = r.frame(w);
        // BIMCraft lists a wall's layers from its left, its exterior: the wall runs so the file's
        // first is there, which its usage stacks from across its own y, or up it from the other side.
        let faced = |a: P2, b: P2| {
            let side = P2(f.y[0], f.y[1]).dot((b - a).perp());
            match stacked_up(&r, &l, id) {
                Some(up) if (if up { -side } else { side }) < 0.0 => (b, a),
                _ => (a, b),
            }
        };
        // A curved axis: the arc through its ends and its middle; the wall's line, the middle of its
        // body round the arc's centre, as thick as the body spreads.
        let bent: Vec<P2> = axis.iter().flatten().map(|x| r.flat(*x)).collect();
        if let [p, .., q] = bent.as_slice()
            && bent.iter().any(|x| geom::dist_to_segment(*x, *p, *q) > 1.0)
        {
            let mid = bent.get(bent.len() / 2).copied().unwrap_or(*p);
            let turned = faced(*p, *q) != (*p, *q);
            let (p, q) = faced(*p, *q);
            let arc = walls::sweep_through(p, mid, q);
            let radii = Axis::new(p, q, arc).centre().and_then(|c| Some((c, arc_faces(pts.iter().map(|x| r.flat(*x).dist(c)))?)));
            let (Some((c, (r0, r1))), Some((z0, z1))) = (radii, span(pts.iter().map(|x| x[2]))) else {
                leave(&mut skipped, &mut seen, id, NO_BODY);
                continue;
            };
            let t = ((r1 - r0) * 100.0).round() / 100.0;
            let base = label(id).unwrap_or_else(|| format!("Imported - {}mm", num(t)));
            let Some((t, layers)) = made_of(id, t) else {
                seen.remove(&id);
                continue;
            };
            let type_name = kind(
                &mut m.types.wall,
                &base,
                |k| (k.thickness - t).abs() < 0.05 && k.layers == layers,
                WallType { thickness: t, layers: layers.clone(), curtain: None, framing: None },
            );
            let location = located(id).filter(|_| !turned);
            let on = |x: P2| micron(if location.is_some() { x } else { c + (x - c).unit() * ((r0 + r1) / 2.0) });
            let arc = (arc * 1e6).round() / 1e6;
            raw.push(RawWall {
                ifc: id,
                location,
                start: on(p),
                end: on(q),
                arc,
                t,
                z: whole(id, f.o[2], (z0, z1)),
                peak: r.flat(highest(&pts)),
                level: level_for(id, z0),
                type_name,
            });
            continue;
        }
        let (a, b) = match axis.as_deref() {
            Some([p, .., q]) if r.flat(*p).dist(r.flat(*q)) > TOL => (r.flat(*p), r.flat(*q)),
            // No axis: along the wall's own x, or its own y where the body runs longer that way, as far as it goes.
            _ => {
                let o = r.flat(f.o);
                let reach = |d: P3| {
                    let d = P2(d[0], d[1]).unit();
                    span(pts.iter().map(|p| (r.flat(*p) - o).dot(d))).filter(|_| d.length() > 0.5).map(|(s0, s1)| (d, s0, s1))
                };
                match (reach(f.x), reach(f.y)) {
                    (Some((_, x0, x1)), Some((y, y0, y1))) if y1 - y0 > x1 - x0 => (o + y * y0, o + y * y1),
                    (Some((x, s0, s1)), _) => (o + x * s0, o + x * s1),
                    _ => (o, o),
                }
            }
        };
        let (a, b) = faced(a, b);
        let (u, n) = ((b - a).unit(), (b - a).unit().perp());
        let (Some((c0, c1)), Some((z0, z1))) = (span(pts.iter().map(|p| (r.flat(*p) - a).dot(n))), span(pts.iter().map(|p| p[2]))) else {
            leave(&mut skipped, &mut seen, id, NO_BODY);
            continue;
        };
        if a.dist(b) <= TOL || c1 - c0 <= 0.0 || u.length() < 0.5 {
            leave(&mut skipped, &mut seen, id, "it has no length or thickness BIMCraft can read");
            continue;
        }
        // A location choice only describes the authored axis in its original direction. A reversed layer usage, or
        // an absent axis, keeps the generic centre-line reconstruction.
        let location = located(id).filter(|_| {
            axis.as_deref().is_some_and(|x| matches!(x, [p, .., q] if faced(r.flat(*p), r.flat(*q)) == (r.flat(*p), r.flat(*q))))
        });
        let mid = if location.is_some() { P2(0.0, 0.0) } else { n * ((c0 + c1) / 2.0) };
        let t = (c1 - c0) * 100.0;
        let t = t.round() / 100.0;
        let base = label(id).unwrap_or_else(|| format!("Imported - {}mm", num(t)));
        let Some((t, layers)) = made_of(id, t) else {
            seen.remove(&id);
            continue;
        };
        let type_name = kind(
            &mut m.types.wall,
            &base,
            |k| (k.thickness - t).abs() < 0.05 && k.layers == layers,
            WallType { thickness: t, layers: layers.clone(), curtain: None, framing: None },
        );
        raw.push(RawWall {
            ifc: id,
            location,
            start: micron(a + mid),
            end: micron(b + mid),
            arc: 0.0,
            t,
            z: whole(id, f.o[2], (z0, z1)),
            peak: r.flat(highest(&pts)),
            level: level_for(id, z0),
            type_name,
        });
    }
    stage(ui_msg!("Joining walls"), 0);
    meet(&mut raw);
    // Each wall made: its id, its line, and the height of its base; and where it's highest.
    let mut walls: HashMap<u64, (Id, P2, P2, f64)> = HashMap::new();
    let mut peaks: Vec<(Id, P2, f64)> = Vec::new();
    stage(ui_msg!("Placing walls"), raw.len());
    for w in raw {
        step();
        let (top_level, height) = topped(w.level, w.z.0, w.z.1);
        let wall = Wall {
            params: Default::default(),
            void_cuts: Vec::new(),
            type_name: w.type_name,
            level: w.level,
            start: w.start,
            end: w.end,
            top_level,
            height: (height * 1000.0).round() / 1000.0,
            base_offset: ((w.z.0 - elevation(w.level)) * 1000.0).round() / 1000.0,
            top_offset: 0.0,
            arc: w.arc,
            location: w.location.unwrap_or_default(),
            attach_top: None,
            attach_base: None,
            room_bounding: true,
            room_area: None,
            join: true,
            joined_by: Vec::new(),
            curtain: None,
            panel_of: None,
            slant: 0.0,
            profile: Vec::new(),
            framing_edits: Vec::new(),
            surface_patterns: Default::default(),
            imported: None,
            sweeps: Vec::new(),
            compositions: Vec::new(),
            reveals: Vec::new(),
        };
        let id = m.insert(Element::Wall(wall));
        from.insert(id, who(w.ifc));
        origin.entry(w.ifc).or_insert(id);
        elements_from.entry(w.ifc).or_default().push(id);
        walls.insert(w.ifc, (id, w.start, w.end, w.z.0));
        peaks.push((id, w.peak, w.z.1));
        seen.insert(w.ifc);
    }

    stage(ui_msg!("Reading openings"), 0);
    // The openings through floors, ceilings and roofs: what each voids, its outline in plan at its
    // top, and how high it reaches. Each comes in as a shaft, which takes the hole it cuts in what
    // it voids: a mesh carries the holes cut in it.
    // An opening in a roof voids that roof only, but its body often runs past it, and a shaft as long would cut the roof over it
    // too (a dormer's): so its shaft reaches only as high and as low as the roof and its parts do.
    let mut roof_reach: HashMap<u64, Option<(f64, f64)>> = HashMap::new();
    let cuts: Vec<(u64, u64, Vec<P2>, f64, f64)> = named(&["IFCOPENINGELEMENT", "IFCOPENINGSTANDARDCASE"])
        .into_iter()
        .filter_map(|id| {
            let h = *l.host.get(&id)?;
            let hx = e(h)?;
            let host = hx.name.as_str();
            let o = e(id).filter(|_| SLABS.contains(&host) || matches!(host, "IFCCOVERING" | "IFCROOF"))?;
            if text(o.args.get(4)) == Some(crate::ifc::PROJECT_VOID) {
                return None;
            }
            let faces = r.body(o);
            let (z0, z1) = span(faces.iter().flatten().map(|p| p[2]))?;
            let ring = outline(&faces, Plane::flat(z1), true)?.outer;
            let in_roof = host == "IFCROOF"
                || enumeration(hx.args.get(8)) == Some("ROOF")
                || l.whole.get(&h).and_then(|w| e(*w)).is_some_and(|w| w.name == "IFCROOF");
            let reach = if in_roof {
                *roof_reach.entry(h).or_insert_with(|| {
                    let parts = l.parts.get(&h).into_iter().flatten().copied();
                    span(std::iter::once(h).chain(parts).filter_map(e).flat_map(|x| r.body(x)).flatten().map(|p| p[2]))
                })
            } else {
                None
            };
            let (z0, z1) = match reach {
                Some((lo, hi)) if z0.max(lo) < z1.min(hi) => (z0.max(lo), z1.min(hi)),
                _ => (z0, z1),
            };
            Some((id, h, ring.into_iter().map(|p| micron(r.flat([p.0, p.1, 0.0]))).collect(), z0, z1))
        })
        .collect();
    // The holes the openings through `id`, or through one of its parts, cut.
    let voided = |id: u64| -> Vec<Vec<P2>> {
        cuts.iter().filter(|(_, h, ..)| *h == id || l.whole.get(h) == Some(&id)).map(|(_, _, ring, ..)| ring.clone()).collect()
    };
    // The holes in the top of slab or ceiling `id` that are its own openings, in plan: less those
    // the openings through it cut, each from its south-west corner, in order: as the same file reads
    // the same.
    let openings_of = |id: u64, holes: Vec<Vec<P2>>| {
        let cut = voided(id);
        let mut openings: Vec<Vec<P2>> = holes
            .into_iter()
            .map(|h| tidy(&h.into_iter().map(|p| micron(r.flat([p.0, p.1, 0.0]))).collect::<Vec<P2>>()))
            .filter(|h| !cut.iter().any(|c| same(h, c)))
            .collect();
        openings
            .sort_by(|a, b| a.first().map(|p| (p.1, p.0)).partial_cmp(&b.first().map(|p| (p.1, p.0))).unwrap_or(std::cmp::Ordering::Equal));
        openings
    };

    // Floors: their top outline and the holes in it, and how thick they are below it.
    let in_whole = |id: u64, names: &[&str]| l.whole.get(&id).and_then(|w| e(*w)).is_some_and(|w| names.contains(&w.name.as_str()));
    // Terrain: a geographic element said to be terrain, IFC2x3's proxy of that object type, and a base slab, as other
    // tools write the ground. A closed solid with a top that lies side by side in plan is a toposolid; an open surface, a
    // toposurface; anything else comes in as it did, and why is said.
    let said_terrain = |x: &Entity| text(x.args.get(4)).is_some_and(|t| t.eq_ignore_ascii_case(crate::ifc::TERRAIN));
    let mut grounds: HashSet<u64> = HashSet::new();
    let products: Vec<u64> = named(&["IFCGEOGRAPHICELEMENT"])
        .into_iter()
        .filter(|id| e(*id).is_some_and(|x| enumeration(x.args.get(8)) == Some("TERRAIN") || said_terrain(x)))
        .chain(named(&["IFCBUILDINGELEMENTPROXY"]).into_iter().filter(|id| e(*id).is_some_and(said_terrain)))
        .chain(named(SLABS).into_iter().filter(|id| {
            e(*id).is_some_and(|x| enumeration(x.args.get(8)) == Some("BASESLAB")) && !in_whole(*id, &["IFCROOF", "IFCSTAIR", "IFCRAMP"])
        }))
        .collect();
    stage(ui_msg!("Reading terrain"), products.len());
    r.ahead(&products);
    for id in products {
        budget.check()?;
        step();
        let Some(x) = e(id) else { continue };
        let slab = SLABS.contains(&x.name.as_str());
        let faces = r.body(x);
        let read = terrain(&faces).and_then(|t| {
            let points: Vec<[f64; 3]> = t
                .points
                .iter()
                .map(|p| {
                    let q = micron(r.flat(*p));
                    [q.0, q.1, (p[2] * 1000.0).round() / 1000.0]
                })
                .collect();
            let surface =
                crate::site::toposurface::make(points, Some(t.triangles), Vec::new(), "ifc").map_err(|_| "it has too many points")?;
            match crate::site::toposurface::overlap(&surface) {
                Some(_) => Err("its top folds over itself in plan"),
                None => Ok((surface, t.depth)),
            }
        });
        let (mut surface, depth) = match read {
            Ok(found) => found,
            // A base slab is read as any slab is, below, and nothing need be said of it.
            Err(_) if slab => continue,
            Err(why) => {
                skipped.push(format!("{}: read as a generic element, not as terrain: {why}", who(id)));
                continue;
            }
        };
        let name = text(x.args.get(2)).map(clip);
        let made = match depth {
            // An open surface: a toposurface, kept as it came. A slab is never one.
            None if slab => continue,
            None => {
                surface.name = crate::site::toposurface::free_name(&m, name.as_deref());
                m.insert(Element::Toposurface(surface))
            }
            Some(depth) => {
                let t = (depth * 100.0).round() / 100.0;
                let Some((t, layers)) = top_down(id, t) else { continue };
                let base = label(id)
                    .filter(|n| !n.eq_ignore_ascii_case(crate::ifc::TERRAIN))
                    .unwrap_or_else(|| format!("Imported - {}mm", num(t)));
                let type_name = kind(
                    &mut m.types.toposolid,
                    &base,
                    |k| (k.thickness - t).abs() < 0.05 && (layers.is_empty() || k.layers == layers),
                    FloorType {
                        hardscape: false,
                        thickness: t,
                        layers: layers.clone(),
                        framing: None,
                        contours: Vec::new(),
                        contour_datum: Default::default(),
                    },
                );
                let low = surface.range().0;
                let level = level_for(id, low);
                let taken: BTreeSet<&str> = m
                    .elements
                    .values()
                    .filter_map(|e| match e {
                        Element::Toposolid(t) => Some(t.name.as_str()),
                        _ => None,
                    })
                    .collect();
                let name = name
                    .filter(|n| !taken.contains(n.as_str()))
                    .unwrap_or_else(|| (1..).map(|k| format!("Toposolid {k}")).find(|n| !taken.contains(n.as_str())).unwrap_or_default());
                match crate::site::toposurface::solid_from(&m, &surface, (type_name, level), 100.0, None, name) {
                    Ok((solid, ..)) => m.insert(Element::Toposolid(solid)),
                    Err(why) if slab => {
                        let _ = why;
                        continue;
                    }
                    Err(why) => {
                        skipped.push(format!("{}: read as a generic element, not as terrain: {why}", who(id)));
                        continue;
                    }
                }
            }
        };
        from.insert(made, who(id));
        origin.entry(id).or_insert(made);
        elements_from.entry(id).or_default().push(made);
        seen.insert(id);
        grounds.insert(id);
    }
    let mut roofs: Vec<u64> = named(&["IFCROOF"]).into_iter().filter(|id| !l.whole.contains_key(id)).collect();
    let products: Vec<u64> = named(SLABS).into_iter().filter(|id| !grounds.contains(id)).collect();
    stage(ui_msg!("Reading floors"), products.len());
    r.ahead(&products);
    for id in products {
        budget.check()?;
        step();
        let Some(s) = e(id) else { continue };
        if in_whole(id, &["IFCROOF", "IFCSTAIR", "IFCRAMP"]) {
            continue;
        }
        // A landing of a stair is the stair's, above; one on its own is a slab like any, read as a floor.
        if enumeration(s.args.get(8)) == Some("ROOF") {
            roofs.push(id);
            continue;
        }
        let faces = r.body(s);
        let Some((z0, z1)) = span(faces.iter().flatten().map(|p| p[2])) else {
            leave(&mut skipped, &mut seen, id, NO_BODY);
            continue;
        };
        // A top of several planes: a level floor at its highest point, its shape's points under it and its creases.
        // One that measures no thickness so is read as a level or sloped one, below.
        if let Some(ShapedTop { high, region: geom::Region { outer, holes }, points, creases, depth, corners, level_under }) =
            shaped_top(&faces).filter(|sh| top_down(id, (sh.depth * 100.0).round() / 100.0).is_some())
        {
            let flat = |p: P2| micron(r.flat([p.0, p.1, 0.0]));
            let t = (depth * 100.0).round() / 100.0;
            let base = label(id).unwrap_or_else(|| format!("Imported - {}mm", num(t)));
            let Some((t, mut layers)) = top_down(id, t) else {
                seen.remove(&id);
                continue;
            };
            guess_variable(&mut layers, level_under);
            let type_name = kind(
                &mut m.types.floor,
                &base,
                |k| (k.thickness - t).abs() < 0.05 && k.layers == layers,
                FloorType {
                    hardscape: false,
                    thickness: t,
                    layers: layers.clone(),
                    framing: None,
                    contours: Vec::new(),
                    contour_datum: Default::default(),
                },
            );
            let level = level_near(high).unwrap_or_else(|| level_for(id, high));
            let shape = crate::model::Shape {
                points: points
                    .into_iter()
                    .map(|(q, z)| crate::model::ShapePoint { at: flat(q), z: (z * 1000.0).round() / 1000.0, ..Default::default() })
                    .collect(),
                lines: creases.into_iter().map(|(a, b)| crate::model::SplitLine { a: flat(a), b: flat(b), ..Default::default() }).collect(),
            };
            let floor = Floor {
                hardscape: None,
                imported: None,
                params: Default::default(),
                sketch: Vec::new(),
                shape,
                framing: None,
                framing_angle: None,
                framing_edits: Vec::new(),
                type_name,
                level,
                boundary: outer.into_iter().map(flat).collect(),
                openings: openings_of(id, holes),
                offset: ((high - elevation(level)) * 1000.0).round() / 1000.0 + 0.0,
                slope: 0.0,
                arrow: None,
                structural: bearing.contains(&id),
                exterior: false,
                pattern_origin: P2(0.0, 0.0),
                pattern_angle: 0.0,
                pattern_lock: None,
                joined_by: Vec::new(),
                void_cuts: Vec::new(),
                shaft_exclusions: Vec::new(),
                compositions: Vec::new(),
            };
            // What doesn't fold into planes, or folds into others (a step, which a shape can't make), comes in as before: by
            // its largest face turned up.
            let meets = |p: &P3| {
                let q = flat(P2(p[0], p[1]));
                (m.floor_top(&floor).at(q) + m.shape_height(&floor, q) - p[2]).abs() <= 1.0
            };
            if m.shape_planes(&floor).is_ok() && corners.iter().all(meets) {
                let fid = m.insert(Element::Floor(floor));
                from.insert(fid, who(id));
                origin.entry(id).or_insert(fid);
                elements_from.entry(id).or_default().push(fid);
                seen.insert(id);
                continue;
            }
        }
        // Level at its highest, or sloped: then its slope arrow runs up it from its lowest corner,
        // all the way across.
        let shape = outline(&faces, Plane::flat(z1), true).map(|shape| (Plane::flat(z1), shape, z1 - z0)).or_else(|| top_of(&faces));
        let Some((top, geom::Region { outer: ring, holes }, rise)) = shape else {
            leave(&mut skipped, &mut seen, id, "its top isn't flat");
            continue;
        };
        let (tan, flat) = (top.g.length(), |p: P2| micron(r.flat([p.0, p.1, 0.0])));
        let tail = ring.iter().copied().min_by(|a, b| top.at(*a).total_cmp(&top.at(*b))).unwrap_or_default();
        let arrow = (tan > 1e-9).then(|| {
            let u = top.g * (1.0 / tan);
            let reach = ring.iter().map(|q| (*q - tail).dot(u)).fold(0.0, f64::max);
            [flat(tail), flat(tail + u * reach)]
        });
        // Its underside's largest face above its top's (a slab stepped or recessed under): as thick, plumb, as it holds over
        // its outline, on average.
        let rise = if rise > 0.0 { rise } else { mean_depth(&faces, &ring, &holes) };
        let t = ((rise * tan.atan().cos()) * 100.0).round() / 100.0;
        let base = label(id).unwrap_or_else(|| format!("Imported - {}mm", num(t)));
        let Some((t, layers)) = top_down(id, t) else {
            seen.remove(&id);
            continue;
        };
        let type_name = kind(
            &mut m.types.floor,
            &base,
            |k| (k.thickness - t).abs() < 0.05 && k.layers == layers,
            FloorType {
                hardscape: false,
                thickness: t,
                layers: layers.clone(),
                framing: None,
                contours: Vec::new(),
                contour_datum: Default::default(),
            },
        );
        let z = top.at(tail);
        let level = level_near(z).unwrap_or_else(|| level_for(id, z));
        let floor = Floor {
            hardscape: None,
            imported: None,
            params: Default::default(),
            sketch: Vec::new(),
            shape: Default::default(),
            framing: None,
            framing_angle: None,
            framing_edits: Vec::new(),
            type_name,
            level,
            boundary: ring.into_iter().map(flat).collect(),
            openings: openings_of(id, holes),
            offset: ((z - elevation(level)) * 1000.0).round() / 1000.0 + 0.0,
            slope: if arrow.is_some() { (tan.atan().to_degrees() * 1e6).round() / 1e6 } else { 0.0 },
            arrow,
            structural: bearing.contains(&id),
            exterior: false,
            pattern_origin: P2(0.0, 0.0),
            pattern_angle: 0.0,
            pattern_lock: None,
            joined_by: Vec::new(),
            void_cuts: Vec::new(),
            shaft_exclusions: Vec::new(),
            compositions: Vec::new(),
        };
        let fid = m.insert(Element::Floor(floor));
        from.insert(fid, who(id));
        origin.entry(id).or_insert(fid);
        elements_from.entry(id).or_default().push(fid);
        seen.insert(id);
    }

    // Ceilings: coverings that are, their outline and the holes in it, their underside's height and
    // their thickness.
    let products = named(&["IFCCOVERING"]);
    stage(ui_msg!("Reading ceilings"), products.len());
    r.ahead(&products);
    for id in products {
        budget.check()?;
        step();
        let Some(c) = e(id).filter(|c| enumeration(c.args.get(8)) == Some("CEILING")) else { continue };
        let faces = r.body(c);
        let Some((z0, z1)) = span(faces.iter().flatten().map(|p| p[2])) else {
            leave(&mut skipped, &mut seen, id, NO_BODY);
            continue;
        };
        // One that slopes comes in as its edges' slopes; a wedge under a level top, as a level one as before.
        let sloped = ceiling_from(&m, &faces);
        let level_top = || outline(&faces, Plane::flat(z1), true).filter(|o| sloped.is_none() || covers(&faces, &o.outer));
        let (read, geom::Region { outer: ring, holes }) = match &sloped {
            Some(Ok(read)) => (Some(read), read.region.clone()),
            _ => match level_top() {
                Some(region) => (None, region),
                None => {
                    leave(&mut skipped, &mut seen, id, sloped.and_then(Result::err).unwrap_or("its top isn't level"));
                    continue;
                }
            },
        };
        let t = ((read.map_or(z1 - z0, |c| c.t)) * 100.0).round() / 100.0;
        let base = label(id).unwrap_or_else(|| format!("Imported - {}mm", num(t)));
        let Some((t, layers)) = top_down(id, t) else {
            seen.remove(&id);
            continue;
        };
        let type_name = kind(
            &mut m.types.ceiling,
            &base,
            |k| (k.thickness - t).abs() < 0.05 && k.layers == layers,
            CeilingType { thickness: t, grid: 0.0, layers: layers.clone() },
        );
        let level = level_for(id, z0);
        let boundary = ring.into_iter().map(|p| micron(r.flat([p.0, p.1, 0.0]))).collect();
        let offset = ((z0 - elevation(level)) * 1000.0).round() / 1000.0 + 0.0;
        let cid = m.insert(Element::Ceiling(Ceiling {
            imported: None,
            params: Default::default(),
            sketch: Vec::new(),
            type_name,
            level,
            boundary,
            openings: openings_of(id, holes),
            offset,
            slopes: read.map(|c| c.slopes.clone()).unwrap_or_default(),
            flat_at: read.and_then(|c| c.flat).map(|rise| ((offset + rise) * 1000.0).round() / 1000.0),
            pattern_origin: None,
            pattern_angle: 0.0,
            pattern_lock: None,
            joined_by: Vec::new(),
            void_cuts: Vec::new(),
            compositions: Vec::new(),
        }));
        from.insert(cid, who(id));
        origin.entry(id).or_insert(cid);
        elements_from.entry(id).or_default().push(cid);
        seen.insert(id);
    }

    // Roofs: flat, else pitched over a rectangle, measured from the faces they turn up.
    stage(ui_msg!("Reading roofs"), roofs.len());
    for id in roofs {
        step();
        let Some(roof) = e(id) else { continue };
        let mut faces = r.body_out(roof);
        for part in l.parts.get(&id).into_iter().flatten() {
            if let Some(p) = e(*part) {
                // A member that is a part of it (a framed roof's rafter, as BIMCraft writes one) is its framing, not its shape:
                // left out, as a framed wall's members are.
                if !matches!(p.name.as_str(), "IFCMEMBER" | "IFCMEMBERSTANDARDCASE") {
                    faces.extend(r.body_out(p));
                }
                seen.insert(*part);
            }
        }
        seen.insert(id);
        let read = roof_from(&r, &faces, &voided(id));
        // A flat roof whose top isn't one plane (MOD-16): shaped, unless its footprint and pitch make that top already.
        // One that measures no thickness by its shape is read as the others are.
        if let Some(sh) = shaped_top(&faces).filter(|sh| top_down(id, (sh.depth * 100.0).round() / 100.0).is_some()) {
            // An extruded one is read by its profile, as before.
            let pitched_fits = read.as_ref().is_ok_and(|rd| rd.extrusion.is_some())
                || read.as_ref().is_ok_and(|rd| {
                    let roof = Roof {
                        boundary: rd.boundary.clone(),
                        courtyards: rd.courtyards.clone(),
                        slope: rd.slope,
                        gables: rd.gables.clone(),
                        extrusion: rd.extrusion.clone(),
                        ..Roof::default()
                    };
                    let pieces = m.roof_faces(&roof).unwrap_or_default();
                    let top_at = |q: P2| {
                        let near =
                            |l: &Vec<P2>| geom::contains(l, q) || geom::ring_edges(l).any(|(a, b)| geom::dist_to_segment(q, a, b) <= 1.0);
                        pieces
                            .iter()
                            .find(|(loops, _)| loops.first().is_some_and(near))
                            .map(|(_, plane)| plane.at(q) + rd.t * plane.g.dot(plane.g).sqrt().hypot(1.0))
                    };
                    // Its base where its lowest eave is: the shapes compare up to where each sits.
                    let lift = sh.corners.iter().filter_map(|p| top_at(P2(p[0], p[1])).map(|z| p[2] - z)).fold(f64::NAN, f64::min);
                    sh.corners.iter().all(|p| top_at(P2(p[0], p[1])).is_some_and(|z| (z + lift - p[2]).abs() <= 1.0))
                });
            if !pitched_fits {
                let ShapedTop { high, region: geom::Region { outer, holes }, points, creases, depth, corners, level_under } = sh;
                let flat = |p: P2| micron(r.flat([p.0, p.1, 0.0]));
                let t = (depth * 100.0).round() / 100.0;
                let base = label(id).unwrap_or_else(|| format!("Imported - {}mm", num(t)));
                let Some((t, mut layers)) = top_down(id, t) else {
                    seen.remove(&id);
                    continue;
                };
                guess_variable(&mut layers, level_under);
                let type_name = kind(
                    &mut m.types.roof,
                    &base,
                    |k| (k.thickness - t).abs() < 0.05 && k.layers == layers,
                    RoofType { thickness: t, layers: layers.clone(), framing: None },
                );
                let level = level_near(high - t).unwrap_or_else(|| level_for(id, high - t));
                let tidy_ring = |h: Vec<P2>| tidy(&h.into_iter().map(flat).collect::<Vec<P2>>());
                let cut = voided(id);
                let (openings, courtyards): (Vec<Vec<P2>>, Vec<Vec<P2>>) =
                    holes.into_iter().map(tidy_ring).partition(|h| cut.iter().any(|c| same(h, c)));
                let roof = Roof {
                    fascias: Vec::new(),
                    dormer_cuts: Vec::new(),
                    gutters: Vec::new(),
                    surface_patterns: Vec::new(),
                    imported: None,
                    params: Default::default(),
                    sketch: Vec::new(),
                    type_name,
                    level,
                    boundary: outer.into_iter().map(flat).collect(),
                    courtyards,
                    slope: 0.0,
                    overhang: 0.0,
                    gable: false,
                    gables: Vec::new(),
                    slopes: Vec::new(),
                    offset: ((high - t - elevation(level)) * 1000.0).round() / 1000.0 + 0.0,
                    openings,
                    join: None,
                    extrusion: None,
                    shape: crate::model::Shape {
                        points: points
                            .into_iter()
                            .map(|(q, z)| crate::model::ShapePoint { at: flat(q), z: (z * 1000.0).round() / 1000.0, ..Default::default() })
                            .collect(),
                        lines: creases
                            .into_iter()
                            .map(|(a, b)| crate::model::SplitLine { a: flat(a), b: flat(b), ..Default::default() })
                            .collect(),
                    },
                    joined_by: Vec::new(),
                    void_cuts: Vec::new(),
                    framing: None,
                    framing_edits: Vec::new(),
                    rafter_cut: Default::default(),
                    fascia_depth: 0.0,
                    plate_offsets: Vec::new(),
                    rafter_or_truss: None,
                };
                let proxy = m.roof_as_floor(&roof);
                let meets = |p: &P3| {
                    let q = flat(P2(p[0], p[1]));
                    (m.floor_top(&proxy).at(q) + m.shape_height(&proxy, q) - p[2]).abs() <= 1.0
                };
                if m.shape_planes(&proxy).is_ok() && corners.iter().all(meets) {
                    let rid = m.insert(Element::Roof(roof));
                    from.insert(rid, who(id));
                    origin.entry(id).or_insert(rid);
                    elements_from.entry(id).or_default().push(rid);
                    continue;
                }
            }
        }
        match read {
            Ok(rd) => {
                let base = label(id).unwrap_or_else(|| format!("Imported - {}mm", num(rd.t)));
                let Some((t, layers)) = top_down(id, rd.t) else {
                    seen.remove(&id);
                    continue;
                };
                let type_name = kind(
                    &mut m.types.roof,
                    &base,
                    |k| (k.thickness - t).abs() < 0.05 && k.layers == layers,
                    RoofType { thickness: t, layers: layers.clone(), framing: None },
                );
                let pitched = rd.slope > 0.0;
                let level = if pitched { level_for(id, rd.z) } else { level_near(rd.z).unwrap_or_else(|| level_for(id, rd.z)) };
                // A pitched one reaches its level `overhang` in from its eaves, or its eaves stand
                // `offset` over it; any other sits on it.
                let below = elevation(level) - rd.z;
                let overhang = if pitched && below > 0.0 { below / rd.slope.to_radians().tan() } else { 0.0 };
                let offset = if pitched && below > 0.0 { 0.0 } else { -below };
                let roof = Roof {
                    fascias: Vec::new(),
                    dormer_cuts: Vec::new(),
                    gutters: Vec::new(),
                    surface_patterns: Vec::new(),
                    imported: None,
                    params: Default::default(),
                    sketch: Vec::new(),
                    type_name,
                    level,
                    boundary: rd.boundary,
                    courtyards: rd.courtyards,
                    slope: rd.slope,
                    overhang: (overhang * 1000.0).round() / 1000.0,
                    gable: false,
                    gables: rd.gables,
                    slopes: Vec::new(),
                    offset: (offset * 100.0).round() / 100.0 + 0.0,
                    openings: rd.openings,
                    join: None,
                    extrusion: rd.extrusion,
                    shape: Default::default(),
                    joined_by: Vec::new(),
                    void_cuts: Vec::new(),
                    framing: None,
                    framing_edits: Vec::new(),
                    rafter_cut: Default::default(),
                    fascia_depth: 0.0,
                    plate_offsets: Vec::new(),
                    rafter_or_truss: None,
                };
                match m.roof_faces(&roof) {
                    Ok(_) => {
                        let rid = m.insert(Element::Roof(roof));
                        from.insert(rid, who(id));
                        origin.entry(id).or_insert(rid);
                        elements_from.entry(id).or_default().push(rid);
                    }
                    Err(why) => leave(&mut skipped, &mut seen, id, &why),
                }
            }
            Err(why) => leave(&mut skipped, &mut seen, id, &why),
        }
    }

    // A wall whose top follows a roof, as Revit writes attached walls (cut to the roof): its highest
    // point under the roof, and the roof lower than that somewhere over the wall. One rising
    // through a roof is higher than it; one only touching it, along an edge, doesn't reach above it.
    let roofs: Vec<Id> = m.elements.iter().filter(|(_, e)| matches!(e, Element::Roof(_))).map(|(id, _)| *id).collect();
    let authored: HashSet<Id> = walls.iter().filter(|(ifc, _)| located(**ifc).is_some()).map(|(_, (id, ..))| *id).collect();
    for (wid, q, top) in peaks {
        // A recognized authored location also makes absent attachment properties explicitly unattached.
        if authored.contains(&wid) {
            continue;
        }
        let Some(w) = m.wall(wid).cloned() else { continue };
        let axis = Axis::of(&w);
        let along: Vec<P2> = (0..=8).map(|i| axis.at(axis.length() * f64::from(i) / 8.0, 0.0)).collect();
        let under = |rid: Id| {
            walls::underside(&m, rid, q).is_some_and(|z| (z - top).abs() <= 5.0)
                && along.iter().any(|p| walls::underside(&m, rid, *p).is_some_and(|z| z < top - 5.0))
        };
        if let Some(rid) = roofs.iter().copied().find(|rid| under(*rid))
            && let Some(Element::Wall(w)) = m.elements.get_mut(wid)
        {
            w.attach_top = Some(Guid::of_id(rid));
        }
    }

    // Resolve attachments only after roofs and floors exist, through their IFC GlobalIds rather than transient ids.
    let by_global: HashMap<&str, Id> = origin.iter().filter_map(|(step, id)| Some((text(e(*step)?.args.first())?, *id))).collect();
    for (ifc, (wid, ..)) in &walls {
        let Some(said) = wall_props.get(ifc).filter(|_| located(*ifc).is_some()) else { continue };
        let to = |name: Option<&str>| {
            let id = *by_global.get(name?)?;
            matches!(m.elements.get(id), Some(Element::Roof(_) | Element::Floor(_))).then(|| Guid::of_id(id))
        };
        let (top, base) = (to(said.attach_top), to(said.attach_base));
        if let Some(Element::Wall(w)) = m.elements.get_mut(*wid) {
            w.attach_top = top;
            w.attach_base = base;
        }
    }

    // Shafts: the openings through floors, ceilings and roofs; openings alike (a shaft voids each
    // it passes through), one shaft.
    let mut shafts: Vec<(u64, Vec<P2>, f64, f64)> = Vec::new();
    for (id, _, ring, z0, z1) in cuts {
        let alike = |(_, b, lo, hi): &(u64, Vec<P2>, f64, f64)| (lo - z0).abs() < 1.0 && (hi - z1).abs() < 1.0 && same(b, &ring);
        if !shafts.iter().any(alike) {
            shafts.push((id, ring, z0, z1));
        }
    }
    for (id, boundary, z0, z1) in shafts {
        let level = Guid::of_id(levels.iter().rev().find(|(_, lz)| *lz <= z0 + 1.0).or(levels.first()).map_or(0, |(id, _)| *id));
        let (top_level, height) = topped(level, z0, z1);
        let base_offset = ((z0 - elevation(level)) * 1000.0).round() / 1000.0 + 0.0;
        let sid = m.insert(Element::Shaft(Shaft {
            level,
            boundary,
            openings: Vec::new(),
            top_level,
            height: (height * 1000.0).round() / 1000.0,
            base_offset,
            sketch: Vec::new(),
            params: Default::default(),
        }));
        from.insert(sid, who(id));
        origin.entry(id).or_insert(sid);
        elements_from.entry(id).or_default().push(sid);
    }

    // Masses: proxies whose object type says so, each its outline and how high it stands. One outline: a courtyard
    // in it is more than a mass holds.
    // A lofted one is written as a face set and says in a property set of its own how its two outlines pair up.
    #[derive(serde::Deserialize)]
    struct Loft {
        bottom: Vec<P2>,
        top: Vec<P2>,
    }
    impl Loft {
        fn matches_caps(&self, bottom: &[P2], top: &[P2]) -> bool {
            let matches = if self.bottom.len() == self.top.len() { same } else { same_blend_cap };
            matches(&self.bottom, bottom) && matches(&self.top, top)
        }
    }
    let lofts: Vec<(Vec<u64>, Loft)> = named(&["IFCRELDEFINESBYPROPERTIES"])
        .into_iter()
        .filter_map(e)
        .filter_map(|rel| {
            let set = reference(rel.args.get(5))
                .and_then(e)
                .filter(|x| x.name == "IFCPROPERTYSET" && text(x.args.get(2)) == Some(crate::ifc::LOFT))?;
            let loft = refs(set.args.get(4)).into_iter().filter_map(e).find(|p| text(p.args.first()) == Some("Loft"))?;
            Some((refs(rel.args.get(4)), read_json(loft).ok()?))
        })
        .collect();
    let products = named(&["IFCBUILDINGELEMENTPROXY"]);
    stage(ui_msg!("Reading masses"), products.len());
    r.ahead(&products);
    for id in products {
        budget.check()?;
        step();
        let Some(x) = e(id).filter(|x| text(x.args.get(4)) == Some("Mass")) else { continue };
        let faces = r.body(x);
        let Some((z0, z1)) = span(faces.iter().flatten().map(|p| p[2])) else {
            leave(&mut skipped, &mut seen, id, NO_BODY);
            continue;
        };
        let flat = |g: geom::Region| -> Vec<P2> { g.outer.into_iter().map(|p| micron(r.flat([p.0, p.1, 0.0]))).collect() };
        let region = outline(&faces, Plane::flat(z1), true).filter(|g| g.holes.is_empty());
        let Some(crown) = region.map(flat) else {
            leave(&mut skipped, &mut seen, id, "its top isn't one level outline");
            continue;
        };
        let base = outline(&faces, Plane::flat(z0), false).filter(|g| g.holes.is_empty()).map(flat);
        let noted = lofts.iter().find(|(on, _)| on.contains(&id)).map(|(_, l)| l);
        let (boundary, top) = match (noted, base) {
            (Some(l), Some(b)) if l.matches_caps(&b, &crown) && crate::massing::loft_problem(&l.bottom, &l.top).is_none() => {
                (l.bottom.clone(), Some(l.top.clone()))
            }
            (_, Some(b)) if !same(&b, &crown) => {
                leave(
                    &mut skipped,
                    &mut seen,
                    id,
                    "its outline changes from its base to its top, and no BIMCraft_Mass property set says how its corners pair up",
                );
                continue;
            }
            _ => (crown, None),
        };
        let level = level_for(id, z0);
        let (top_level, height) = topped(level, z0, z1);
        let base_offset = ((z0 - elevation(level)) * 1000.0).round() / 1000.0 + 0.0;
        let name = text(x.args.get(2)).map(clip).unwrap_or_default();
        let mass = Mass {
            name,
            level,
            boundary,
            top,
            top_level,
            height: (height * 1000.0).round() / 1000.0,
            base_offset,
            params: Default::default(),
        };
        let mid = m.insert(Element::Mass(mass));
        from.insert(mid, who(id));
        origin.entry(id).or_insert(mid);
        elements_from.entry(id).or_default().push(mid);
        seen.insert(id);
    }

    // Columns: a section across them, and how high they stand; one that carries load is a structural column, and a
    // footing that isn't a strip is an isolated one, a column laid down.
    let strip = |id: u64| e(id).is_some_and(|x| matches!(enumeration(x.args.get(8)), Some("STRIP_FOOTING" | "FOOTING_BEAM")));
    let pads: Vec<u64> = named(&["IFCFOOTING"]).into_iter().filter(|id| !strip(*id)).collect();
    let products: Vec<u64> = named(COLUMNS).into_iter().chain(pads).collect();
    stage(ui_msg!("Reading columns"), products.len());
    r.ahead(&products);
    for id in products {
        budget.check()?;
        step();
        let Some(c) = e(id) else { continue };
        let faces = r.body(c);
        let Some((z0, z1)) = span(faces.iter().flatten().map(|p| p[2])) else {
            leave(&mut skipped, &mut seen, id, NO_BODY);
            continue;
        };
        // Square to its longest outline edge: a level edge of one of its upright faces (a top
        // made of triangles has diagonals too).
        let f = r.frame(c);
        let mut along = (0.0, P2(f.x[0], f.x[1]).unit());
        for face in faces.iter().filter(|face| normal(face)[2].abs() < 0.1) {
            for (p, q) in face.iter().zip(face.iter().cycle().skip(1)) {
                let d = r.flat(*q) - r.flat(*p);
                if (p[2] - q[2]).abs() < 0.5 && d.length() > along.0 + 1e-6 {
                    along = (d.length(), d.unit());
                }
            }
        }
        // A steel section says which way its width runs.
        let steel = r.section(c);
        let (u, v) = match &steel {
            Some((_, _, _, x)) if P2(x[0], x[1]).length() > 0.5 => (P2(x[0], x[1]).unit(), P2(x[0], x[1]).unit().perp()),
            _ => (along.1, along.1.perp()),
        };
        let plan: Vec<P2> = faces.iter().flatten().map(|p| r.flat(*p)).collect();
        let (Some((a0, a1)), Some((b0, b1))) = (span(plan.iter().map(|p| p.dot(u))), span(plan.iter().map(|p| p.dot(v)))) else { continue };
        let at = u * ((a0 + a1) / 2.0) + v * ((b0 + b1) / 2.0);
        let radii = span(plan.iter().map(|p| p.dist(at)));
        // Round: many corners, all as far out (a square's four are too).
        let corners: HashSet<(i64, i64)> = plan.iter().map(|p| ((p.0 * 2.0).round() as i64, (p.1 * 2.0).round() as i64)).collect();
        let round = corners.len() >= 12 && radii.is_some_and(|(lo, hi)| hi > 0.0 && (hi - lo) / hi < 0.03);
        let size = |x: f64| (x * 100.0).round() / 100.0;
        let (w, d) = match &steel {
            Some((_, w, d, _)) => (*w, *d),
            None if round => (size(2.0 * radii.map_or(0.0, |r| r.1)), size(2.0 * radii.map_or(0.0, |r| r.1))),
            None => (size(a1 - a0), size(b1 - b0)),
        };
        let structural = bearing.contains(&id);
        let footing = c.name == "IFCFOOTING";
        // A section is a structural column's.
        let profile = steel.map(|(p, ..)| p).filter(|_| structural && !footing);
        let round = profile.as_ref().map_or(round, |p| p.shape == crate::profiles::Shape::Chs);
        if w <= 0.0 || d <= 0.0 {
            leave(&mut skipped, &mut seen, id, "it has no section BIMCraft can read");
            continue;
        }
        let base = label(id)
            .unwrap_or_else(|| if round { format!("Imported Round {}", num(w)) } else { format!("Imported {} x {}", num(w), num(d)) });
        // Of a material the library has, by name, as a run's is.
        let material = element_material(&r, &l, id).filter(|n| m.materials.contains_key(n.as_str())).unwrap_or_default();
        let same = |k: &ColumnType| {
            k.round == round && (k.width - w).abs() < 0.05 && (k.depth - d).abs() < 0.05 && k.material == material && k.profile == profile
        };
        let make: fn(Column) -> Element = if footing {
            Element::Footing
        } else if structural {
            Element::StructuralColumn
        } else {
            Element::Column
        };
        let types = if footing {
            &mut m.types.footing
        } else if structural {
            &mut m.types.structural_column
        } else {
            &mut m.types.column
        };
        let type_name =
            kind(types, &base, same, ColumnType { width: w, depth: d, round, profile: profile.clone(), material: material.clone() });
        let level = level_for(id, z0);
        let (top_level, height) = if footing { (None, z1 - z0) } else { topped(level, z0, z1) };
        let angle = if round && profile.is_none() { 0.0 } else { (u.1.atan2(u.0).to_degrees() * 1e6).round() / 1e6 };
        let column = Column {
            imported: None,
            room_bounding: true,
            params: Default::default(),
            type_name,
            level,
            at: micron(at),
            angle,
            top_level,
            height: (height * 1000.0).round() / 1000.0,
            base_offset: ((z0 - elevation(level)) * 1000.0).round() / 1000.0,
            top_offset: 0.0,
            attach_top: None,
            attach_base: None,
            compositions: Vec::new(),
        };
        let cid = m.insert(make(column));
        from.insert(cid, who(id));
        origin.entry(id).or_insert(cid);
        elements_from.entry(id).or_default().push(cid);
        seen.insert(id);
    }

    // Runs (beams, strip footings, pipes): found in their bodies as the longest direction they run along and the section
    // square to it. A run rolled about its axis reads as the box round it. A product's class and type say which, or, where
    // it is one of BIMCraft's, its property set.
    // A member that frames (its predefined type, else its type object's, one of `FRAMING`, or none), part of nothing but the
    // building's spaces or an element assembly (a truss), is a beam where it runs along a line as a beam may; any other stays
    // for the generic components, which remember it was a member.
    let framing = |id: u64, x: &Entity| {
        let own = enumeration(x.args.get(8)).filter(|p| *p != "NOTDEFINED");
        let of_type = l.typed.get(&id).and_then(|t| e(*t)).and_then(|t| enumeration(t.args.get(9))).filter(|p| *p != "NOTDEFINED");
        let mut at = id;
        let alone = (0..MAX_DEPTH).all(|_| match l.whole.get(&at) {
            Some(&whole) => {
                at = whole;
                e(whole).is_some_and(|w| SPATIAL.contains(&w.name.as_str()) || w.name == "IFCELEMENTASSEMBLY")
            }
            None => true,
        });
        own.or(of_type).is_none_or(|k| FRAMING.contains(&k)) && alone
    };
    let classes: Vec<&str> =
        crate::runs::IFC.iter().map(|(_, class, _)| *class).chain(["IFCBEAMSTANDARDCASE", "IFCMEMBER", "IFCMEMBERSTANDARDCASE"]).collect();
    let products: Vec<u64> =
        named(&classes).into_iter().filter(|id| e(*id).is_some_and(|x| x.name != "IFCFOOTING") || strip(*id)).collect();
    stage(ui_msg!("Reading beams, pipes and ducts"), products.len());
    r.ahead(&products);
    // A pipe, a duct or a cable swept round a bent line is a run for each of its straights: a run is one straight.
    let bent = |id: u64| {
        let x = e(id).filter(|x| crate::runs::from_ifc(&x.name, None, None).is_some_and(crate::runs::may_stand))?;
        r.sweep(x).and_then(|(path, radius)| straights(&path, radius))
    };
    let products = products.into_iter().flat_map(|id| match bent(id) {
        Some(found) => found.into_iter().enumerate().map(|(k, f)| (id, k == 0, Some(f))).collect(),
        None => vec![(id, true, None)],
    });
    for (id, first, straight) in products {
        budget.check()?;
        if first {
            step();
        }
        let Some(b) = e(id) else { continue };
        let member = matches!(b.name.as_str(), "IFCMEMBER" | "IFCMEMBERSTANDARDCASE");
        if member && !framing(id, b) {
            continue;
        }
        // A beam that is a part of a slab or a wall (a framed floor's joist, as BIMCraft writes one) is that element's
        // framing: left out, as a framed wall's members are.
        if l.whole.get(&id).and_then(|w| e(*w)).is_some_and(|w| matches!(w.name.as_str(), "IFCSLAB" | "IFCWALL" | "IFCWALLSTANDARDCASE")) {
            continue;
        }
        let declared = run_props.get(&id).and_then(|(_, c)| c.as_deref());
        let category = if member { Some("beam") } else { crate::runs::from_ifc(&b.name, enumeration(b.args.get(8)), declared) };
        let Some(category) = category else { continue };
        // A body extruded along anything but up runs along it, however short that is for its section (a beam between two columns
        // may be shallower than it is deep); one extruded up is read by its shape, as a strip footing's outline stood up is.
        let along = r.extrusion(b).filter(|d| d[0].hypot(d[1]) > 1e-6);
        let found = straight.or_else(|| run_in(&r.body(b).into_iter().flatten().collect::<Vec<P3>>(), along));
        let geom = found.as_ref().map(|f| crate::runs::Geom { a: f.start, b: f.end, width: f.width, depth: f.depth, round: f.round });
        let ruled = geom.map(|g| crate::runs::check(&who(id), category, &g));
        // A member that is no beam's line is left for the generic components.
        if member && !matches!(ruled, Some(Ok(()))) {
            continue;
        }
        let Some(found) = found else {
            leave(&mut skipped, &mut seen, id, "it has no body BIMCraft can read, or it stands (a column) or lies flat");
            continue;
        };
        if let Some(Err(why)) = ruled {
            leave(&mut skipped, &mut seen, id, why.split_once(": ").map_or(why.as_str(), |(_, w)| w));
            continue;
        }
        let level = level_for(id, found.start[2].min(found.end[2]));
        let (w, d) = (found.width, found.depth);
        let base = label(id).unwrap_or_else(|| {
            if found.round { format!("Imported Round {}", num(w)) } else { format!("Imported {} x {}", num(w), num(d)) }
        });
        // Made of a material the library has, by name: the file gives it directly, or by a material profile set (as BIMCraft
        // writes a beam's, on its type and its usage).
        let material = element_material(&r, &l, id).filter(|n| m.materials.contains_key(n.as_str())).unwrap_or_default();
        let profile = r.section(b).filter(|(_, sw, sd, _)| category == "beam" && (sw - w).abs() < 0.05 && (sd - d).abs() < 0.05);
        let (w, d) = profile.as_ref().map_or((w, d), |(_, sw, sd, _)| (*sw, *sd));
        let profile = profile.map(|(p, ..)| p);
        let round = profile.as_ref().map_or(found.round, |p| p.shape == crate::profiles::Shape::Chs);
        let same = |k: &RunType| {
            k.round == round && (k.width - w).abs() < 0.05 && (k.depth - d).abs() < 0.05 && k.material == material && k.profile == profile
        };
        let types = m.types.runs.entry(category.to_string()).or_default();
        let type_name = kind(
            types,
            &base,
            same,
            RunType {
                routing: None,
                width: w,
                depth: d,
                round,
                material: material.clone(),
                profile: profile.clone(),
                clear_section: None,
                system: String::new(),
                insulation: None,
                lift: 0.0,
                drip: None,
            },
        );
        let height = |z: f64| ((z - elevation(level)) * 1000.0).round() / 1000.0 + 0.0;
        // The body is the centre line; the justification BIMCraft wrote puts the heights back on the line they were typed at.
        let justify = run_props.get(&id).and_then(|(j, _)| *j).unwrap_or(Justify::Centre);
        let g = crate::runs::Geom { a: found.start, b: found.end, width: w, depth: d, round: found.round };
        let shift = match justify {
            Justify::Top => g.half(),
            Justify::Centre => 0.0,
            Justify::Bottom => -g.half(),
        };
        let (z0, z1) = (height(found.start[2] + shift), height(found.end[2] + shift));
        let system = l
            .group
            .get(&id)
            .and_then(|g| e(*g))
            .filter(|g| matches!(g.name.as_str(), "IFCSYSTEM" | "IFCDISTRIBUTIONSYSTEM"))
            .and_then(|g| text(g.args.get(2)))
            .map(clip)
            .unwrap_or_default();
        let run = Run {
            curb: None,
            size: None,
            roll: 0.0,
            slope_arrow: true,
            follow: None,
            drip: None,
            imported: None,
            type_name,
            level,
            start: micron(r.flat(found.start)),
            end: micron(r.flat(found.end)),
            offset: z0,
            end_offset: ((z1 - z0).abs() > 1e-6).then_some(z1),
            start_extension: 0.0,
            end_extension: 0.0,
            justify,
            join: true,
            system,
            params: Default::default(),
            compositions: Vec::new(),
        };
        let Some(made) = Element::of_run(category, run) else { continue };
        let rid = m.insert(made);
        from.insert(rid, who(id));
        origin.entry(id).or_insert(rid);
        elements_from.entry(id).or_default().push(rid);
        seen.insert(id);
    }

    // Furniture, sanitary terminals, light fixtures and proxies: components of families made of
    // their bodies, each a mesh in its own axes stood upright, its faces grouped by what they're made
    // of. A family for each name the file gives them ("Family:Type", as Revit and BIMCraft name
    // them), a type for each type; the file's family over the library's of its name.
    let looks = looks(&r, &named(&["IFCSTYLEDITEM", "IFCINDEXEDCOLOURMAP"]));
    // Each family: its category, the IFC class a generic one remembers, its types in the order they came (each its forms and its
    // shapes' key), the types by the name the file gives them, and how many forms it has.
    type MadeType = (String, Vec<Form>, u64, Vec<Form>, Option<Vec<Moments>>);
    #[derive(Default)]
    struct Made {
        category: Category,
        ifc: Option<IfcClass>,
        // Which fixture or fitting it is, from the first of its products' predefined types that names one.
        kind: Option<&'static str>,
        /// Each type: its name, its forms, the key and the forms it is told apart by ([`identity`]), and their moments, which
        /// tell a copy cut into other triangles apart ([`close`]).
        types: Vec<MadeType>,
        /// What the product of each type drew, where BIMCraft wrote its connector: the same order as `types`.
        draws: Vec<Option<Draw>>,
        named: HashMap<String, Vec<usize>>,
        names: HashSet<String>,
        forms: usize,
        planes: HashSet<Guid>,
    }
    // What a device's connector says, as BIMCraft writes it (`Pset_ElectricalDeviceCommon` and `BIMCraft_Connector`): a family
    // gets a connector of it, its type's load a parameter of the type. A device another tool wrote has no such set, and no connector.
    #[derive(Clone)]
    struct Draw {
        system: &'static str,
        poles: u8,
        voltage: f64,
        power_factor: f64,
        classification: String,
        by_phase: Vec<f64>,
    }
    let mut draws: HashMap<u64, Draw> = HashMap::new();
    {
        // Each set read once, whatever the products it is on: the first of a name among a product's sets is what it says.
        let sets =
            PropertySets::read(&r, &named(&["IFCRELDEFINESBYPROPERTIES"]), &["Pset_ElectricalDeviceCommon", crate::ifc::CONNECTOR_SET]);
        for product in sets.products() {
            let find = |name: &str| sets.said(product, name);
            let value = |name: &str| find(name).and_then(|p| p.args.get(2));
            // A property with a bounded value says its own in the set point.
            // IFC2x3 names it `NominalVoltage`.
            let voltage = find("RatedVoltage")
                .or_else(|| find("NominalVoltage"))
                .and_then(|p| if p.name == "IFCPROPERTYBOUNDEDVALUE" { real(p.args.get(5)) } else { real(p.args.get(2)) });
            // The systems BIMCraft writes: any other is no connector of its.
            let system = text(value("System")).and_then(|s| ["power-balanced", "power-unbalanced", "switch"].into_iter().find(|k| *k == s));
            let (Some(system), Some(poles), Some(voltage)) = (system, real(value("NumberOfPoles")), voltage) else {
                continue;
            };
            let by_phase: Vec<f64> = (1..=3).map_while(|k| real(value(&format!("LoadVAPhase{k}")))).collect();
            if !(1.0..=3.0).contains(&poles) || !(system == "switch" || by_phase.len() == poles as usize) {
                continue;
            }
            draws.insert(
                product,
                Draw {
                    system,
                    poles: poles as u8,
                    voltage,
                    power_factor: real(value("PowerFactor")).unwrap_or(1.0),
                    classification: text(value("Classification")).map(clip).unwrap_or_default(),
                    by_phase,
                },
            );
        }
    }
    // The planes exact forms are drawn on, by GUID: one GUID for one plane, whichever family draws on it.
    let proto_planes: RefCell<HashMap<Guid, crate::family::RefPlane>> = RefCell::new(HashMap::new());
    // A bolt's size, as Tekla names it ("BOLTM20*60" in its `Tekla Bolt` set), names its family after the product's name:
    // a steel model's bolts in a family for each size, rather than thousands of types in "Bolt assembly", "(2)" and on.
    let sizes = PropertySets::read(&r, &named(&["IFCRELDEFINESBYPROPERTIES"]), &["Tekla Bolt"]);
    // A product to place: it, its family and type, whether mirrored, where, its angle and its height.
    type Placed = (u64, String, String, bool, P2, f64, f64, Option<[P3; 2]>);
    // Reads product `x` as a component of a family of `category` in `made`, its type found or made, and puts it in `placed`; a
    // generic family remembers `class`, its name apart from a family of another class; any, apart from those `taken`. Leaves
    // it out where it breaks a rule; false where it has no body BIMCraft can read.
    let component = |id: u64,
                     x: &Entity,
                     category: Category,
                     class: Option<IfcClass>,
                     taken: &HashSet<String>,
                     made: &mut BTreeMap<String, Made>,
                     placed: &mut Vec<Placed>,
                     skipped: &mut Vec<String>,
                     seen: &mut HashSet<u64>|
     -> bool {
        let f = r.frame(x);
        // A body that lies tilted (its axes square, its z not up) comes in in its own axes, which its component keeps: each
        // copy of a bolt is then one type, however it lies.
        let b = r.body_frame(x);
        let mapped = r.body_map(x);
        let map = mapped.unwrap_or(WORLD);
        let square = |v: P3| (dot(v, v) - 1.0).abs() < 1e-6;
        let sound = [b.x, b.y, b.z].into_iter().all(square) && dot(b.x, b.y).abs() < 1e-6;
        let tilted = sound && b.z[2] < 1.0 - 1e-9;
        // An upright generic body a map places, as Tekla places a bolt standing, also comes in its map's axes, turned by its angle.
        let in_map = tilted || (sound && class.is_some() && mapped.is_some());
        let flat = |v: P3| unit([v[0], v[1], 0.0]);
        let along = [flat(f.x), flat(f.y), [1.0, 0.0, 0.0]].into_iter().find(|v| dot(*v, *v) > 0.5).unwrap_or([1.0, 0.0, 0.0]);
        let side = cross([0.0, 0.0, 1.0], along);
        let local = |p: P3| {
            // In the map's axes, taken from the product's own: what the file writes, not a far point's last bits.
            if in_map {
                let d = sub(p, map.o);
                // To the micron, as the import keeps any point; copies a few hundredths apart are found one type by
                // `identity`, which compares them to a tenth.
                return [dot(d, map.x), dot(d, map.y), dot(d, map.z)].map(|v| (v * 1e3).round() / 1e3 + 0.0);
            }
            let d = sub(f.at(p), f.o);
            [dot(d, along), dot(d, side), d[2]].map(|v| (v * 1e3).round() / 1e3 + 0.0)
        };
        let fallback = element_material(&r, &l, id).unwrap_or_default();
        let mut groups: BTreeMap<String, Vec<[P3; 3]>> = BTreeMap::new();
        // A straight extrusion inside the body's maps comes in as the form it is (a profile on a plane, from and to), in
        // the map's axes, as a family drawn by hand holds one, and is meshed only where it is drawn: a bolt's shaft, nut and
        // washer, by the ten thousand in a steel model. What isn't one comes in as triangles, as before.
        let (looked, mut exact): (Vec<LookedFaces>, Vec<Form>) =
            if in_map && class.is_some() {
                let mut rest = Vec::new();
                let mut exact = Vec::new();
                let to_local = |w: P3| [dot(sub(w, map.o), map.x), dot(sub(w, map.o), map.y), dot(sub(w, map.o), map.z)];
                let dir_local = |v: P3| [dot(v, map.x), dot(v, map.y), dot(v, map.z)];
                for item in r.chosen(x) {
                    let Some(e) = r.get(item) else { continue };
                    let inherited = looks.items.get(&item);
                    let (inner, mf): (Vec<u64>, Frame) = if e.name == "IFCMAPPEDITEM" {
                        let Some(mp) = r.at(e.args.first()) else { continue };
                        let Some(rep) = r.at(mp.args.get(1)) else { continue };
                        (refs(rep.args.get(3)), r.map_frame(mp, e))
                    } else {
                        (vec![item], WORLD)
                    };
                    for it in inner {
                        let look = looks.items.get(&it).or(inherited);
                        match r.exact_form(it, &mf, &to_local, &dir_local, seed, &proto_planes) {
                            Some(mut form) => {
                                form.material = look.map_or_else(|| fallback.clone(), |l| l.material());
                                exact.push(form);
                            }
                            None => {
                                let mut out = Vec::new();
                                r.looked(it, 1, look, &looks, &mut out);
                                rest.extend(out.into_iter().map(|(l, faces)| {
                                    (l, faces.into_iter().map(|fc| fc.into_iter().map(|p| mf.at(p)).collect()).collect())
                                }));
                            }
                        }
                    }
                }
                (rest, exact)
            } else {
                (r.looked_items(x, &looks), Vec::new())
            };
        for (look, faces) in looked {
            let tris = groups.entry(look.map_or_else(|| fallback.clone(), |l| l.material())).or_default();
            for face in faces {
                tris.extend(triangles(&face.into_iter().map(local).collect::<Vec<_>>()).into_iter().map(settled));
            }
        }
        groups.retain(|_, t| !t.is_empty());
        if groups.is_empty() && exact.is_empty() {
            return false;
        }
        if groups.values().map(Vec::len).sum::<usize>() > MAX_TRIANGLES {
            leave(skipped, seen, id, &format!("its body has more than {MAX_TRIANGLES} triangles"));
            return true;
        }
        let mut forms: Vec<Form> =
            groups.into_iter().map(|(material, mesh)| Form { mesh: Arc::new(mesh), material, ..Form::default() }).collect();
        forms.append(&mut exact);
        let hosts: HashSet<Guid> = forms
            .iter()
            .filter_map(|f| match f.host {
                crate::family::PlaneRef::Plane(g) if proto_planes.borrow().contains_key(&g) => Some(g),
                _ => None,
            })
            .collect();
        // A product whose object type marks what it is (a lightning terminal) has its family and type in its name.
        let marked = category.ifc().2.is_some();
        let name =
            if marked { None } else { label(id) }.or_else(|| text(x.args.get(2)).map(String::from)).unwrap_or_else(|| x.name.clone());
        let mut parts = name.splitn(3, ':').map(str::trim);
        let family = clip(parts.next().unwrap_or_default());
        let base = clip(parts.next().unwrap_or(&family));
        let family = match sizes.said(id, "Bolt Name").and_then(|p| text(p.args.get(2))) {
            Some(size) if class.is_some() && !size.trim().is_empty() => clip(&format!("{family} {}", size.trim())),
            _ => family,
        };
        // A generic family of the name but another class is another family, numbered on; so is one of the class with no room
        // left for another type's forms, its types going on in the next (a steel model's bolts, thousands of sizes).
        let names: Vec<String> = match &class {
            None if !taken.contains(&family) => vec![family.clone()],
            _ => (1..=MAX_NAMESAKES).map(|n| if n == 1 { family.clone() } else { clip(&format!("{family} ({n})")) }).collect(),
        };
        let full = format!("family `{family}` has more shapes than one family holds ({} forms)", crate::family::MAX_FORMS);
        if forms.len() > crate::family::MAX_FORMS {
            leave(skipped, seen, id, &full);
            return true;
        }
        // A type of that name and shape, or its mirror image, found by its shapes' key; a type the
        // file gives another shape is another type, while the family has room for its forms.
        let flipped = if forms.iter().any(|f| !f.sketch.is_empty()) { forms.clone() } else { mirrored(&forms) };
        // In its map's axes, copies of one shape a few hundredths apart (as Tekla writes them) are one type, the first's
        // values kept as they are: they are told apart to a tenth of a millimetre. Any other body is told apart exactly.
        let (ident, flipped_ident) = if in_map { (identity(&forms), identity(&flipped)) } else { (forms.clone(), flipped.clone()) };
        let (key, flipped_key) = (shape_key(&ident), shape_key(&flipped_ident));
        // Failing that, a copy whose triangles differ (cut otherwise from the same faces, or in another order, as a reader
        // cuts a curved solid's, or a mirrored copy's) is the type whose shape it is to a hundredth of a millimetre: its
        // moments agree and each surface lies on the other's ([`like_type`]).
        let sig = moments(&forms);
        let flipped_sig = if forms.iter().any(|f| !f.sketch.is_empty()) { None } else { sig.as_ref().and(moments(&flipped)) };
        let (mut chosen, mut work) = (None, Work::default());
        for name in names {
            if taken.contains(&name) || class.is_some() && made.get(&name).is_some_and(|f| f.ifc.as_ref() != class.as_ref()) {
                continue;
            }
            let fam = made.entry(name.clone()).or_insert_with(|| Made { category, ifc: class.clone(), ..Made::default() });
            if fam.kind.is_none() {
                fam.kind = category.kind_of(enumeration(x.args.get(8)));
            }
            let candidates = fam.named.get(&base).into_iter().flatten();
            let same = candidates
                .clone()
                .find_map(|&i| {
                    let (t, _, k, id, _) = fam.types.get(i)?;
                    (*k == key && *id == ident)
                        .then(|| (t.clone(), false))
                        .or_else(|| (*k == flipped_key && *id == flipped_ident).then(|| (t.clone(), true)))
                })
                .or_else(|| {
                    candidates.clone().find_map(|&i| {
                        let (t, their_forms, .., theirs) = fam.types.get(i)?;
                        let theirs = theirs.as_deref()?;
                        like_type(&forms, sig.as_deref(), &flipped, flipped_sig.as_deref(), their_forms, theirs, &mut work)
                            .map(|m| (t.clone(), m))
                    })
                });
            if let Some(pick) = same {
                chosen = Some((name, pick));
                break;
            }
            let new_planes = hosts.iter().filter(|g| !fam.planes.contains(*g)).count();
            if fam.forms + forms.len() > crate::family::MAX_FORMS || fam.planes.len() + new_planes > crate::family::MAX_PLANES - 3 {
                continue;
            }
            fam.planes.extend(hosts.iter().copied());
            let taken = fam.named.get(&base).map_or(0, Vec::len);
            let t = (taken + 1..)
                .map(|n| if n == 1 { base.clone() } else { format!("{base} ({n})") })
                .find(|t| !fam.names.contains(t))
                .unwrap_or_else(|| base.clone());
            fam.forms += forms.len();
            fam.names.insert(t.clone());
            fam.named.entry(base.clone()).or_default().push(fam.types.len());
            fam.types.push((t.clone(), forms, key, ident, sig));
            fam.draws.push(draws.get(&id).cloned());
            chosen = Some((name, (t, false)));
            break;
        }
        let Some((family, pick)) = chosen else {
            let why = match &class {
                None => full,
                Some(_) => format!("more than {MAX_NAMESAKES} families are named `{family}`, each full or of another IFC class"),
            };
            leave(skipped, seen, id, &why);
            return true;
        };
        if tilted {
            let tilt = [b.x, b.z].map(|v| v.map(|c| (c * 1e9).round() / 1e9 + 0.0));
            placed.push((id, family, pick.0, pick.1, r.flat(b.o), 0.0, b.o[2], Some(tilt)));
            return true;
        }
        if in_map {
            let angle = (b.x[1].atan2(b.x[0]).to_degrees() * 1e6).round() / 1e6 + 0.0;
            placed.push((id, family, pick.0, pick.1, r.flat(b.o), angle, b.o[2], None));
            return true;
        }
        let (sin, cos) = (along[1], along[0]);
        placed.push((id, family, pick.0, pick.1, r.flat(f.o), (sin.atan2(cos).to_degrees() * 1e6).round() / 1e6 + 0.0, f.o[2], None));
        true
    };
    // The families `made`, each a type for each of its types, and the components `placed` of them, in the model; a family that
    // isn't sound leaves its components out, with why.
    let settle = |made: BTreeMap<String, Made>,
                  placed: Vec<Placed>,
                  m: &mut Model,
                  skipped: &mut Vec<String>,
                  seen: &mut HashSet<u64>,
                  from: &mut HashMap<Id, String>,
                  origin: &mut HashMap<u64, Id>,
                  elements_from: &mut HashMap<u64, Vec<Id>>| {
        let mut families: BTreeMap<String, Family> = BTreeMap::new();
        for (name, Made { category, ifc, kind, types, draws, .. }) in made {
            // Several types: each its own forms, shown by a parameter only its type sets.
            let several = types.len() > 1;
            let mut family = Family { category, ifc, kind: kind.map(String::from), ..Family::default() };
            if several {
                family.parameters.push(Parameter { name: "Variant".into(), kind: crate::family::Kind::Number, ..Parameter::default() });
            }
            // Its connector: the first type's, with the load of each type a parameter of it, as the starter families do.
            let connector = draws.iter().flatten().next().cloned();
            let load_names: Vec<String> = match &connector {
                Some(c) if c.system == "power-unbalanced" => (1..=c.by_phase.len()).map(|k| format!("Load L{k}")).collect(),
                Some(c) if c.system == "power-balanced" => vec!["Load".to_string()],
                _ => Vec::new(),
            };
            for n in &load_names {
                family.parameters.push(Parameter {
                    name: n.clone(),
                    kind: crate::family::Kind::Number,
                    value: serde_json::json!(0),
                    ..Parameter::default()
                });
            }
            if let Some(c) = &connector {
                let (kind, system) = match c.system {
                    "power-balanced" => (ConnectorKind::Power, ConnectorSystem::PowerBalanced),
                    "power-unbalanced" => (ConnectorKind::Power, ConnectorSystem::PowerUnbalanced),
                    _ => (ConnectorKind::Switch, ConnectorSystem::Switch),
                };
                let load_va = match (system, load_names.as_slice()) {
                    (ConnectorSystem::PowerUnbalanced, names) => Load::PerPhase(names.iter().map(|n| Expr::Formula(n.clone())).collect()),
                    (ConnectorSystem::PowerBalanced, [n]) => Load::One(Expr::Formula(n.clone())),
                    _ => Load::One(Expr::default()),
                };
                family.connectors.push(Connector {
                    id: 0,
                    guid: Guid::default(),
                    pinned: false,
                    name: String::new(),
                    kind,
                    system: Some(system),
                    domain: None,
                    flow: Flow::Both,
                    at: None,
                    direction: None,
                    size: None,
                    shape: None,
                    width: None,
                    depth: None,
                    poles: c.poles,
                    voltage: Expr::Number(c.voltage),
                    load_va,
                    power_factor: Expr::Number(c.power_factor),
                    classification: c.classification.clone(),
                });
            }
            for (k, (t, forms, ..)) in (1..).zip(types) {
                let mut set: BTreeMap<String, serde_json::Value> = BTreeMap::new();
                if several {
                    set.insert("Variant".to_string(), serde_json::json!(k));
                }
                if let Some(Some(d)) = draws.get(k - 1) {
                    match load_names.as_slice() {
                        [one] => {
                            set.insert(one.clone(), serde_json::json!(d.by_phase.iter().sum::<f64>()));
                        }
                        many => {
                            for (n, va) in many.iter().zip(&d.by_phase) {
                                set.insert(n.clone(), serde_json::json!(va));
                            }
                        }
                    }
                }
                family.types.insert(t, set);
                for f in &forms {
                    if let crate::family::PlaneRef::Plane(g) = f.host
                        && let Some(p) = proto_planes.borrow().get(&g)
                        && !family.planes.iter().any(|q| q.guid == g)
                    {
                        family.planes.push(p.clone());
                    }
                }
                family
                    .forms
                    .extend(forms.into_iter().map(|f| Form { visible: several.then(|| Expr::Formula(format!("Variant = {k}"))), ..f }));
            }
            families.insert(name, family);
        }
        // Each checked once.
        let unsound: HashMap<String, String> =
            families.iter().filter_map(|(n, f)| f.check(&|_| true).err().map(|e| (n.clone(), e))).collect();
        for (id, family, type_name, mirrored, at, angle, z, tilt) in placed {
            if let Some(why) = unsound.get(&family) {
                leave(skipped, seen, id, why);
                continue;
            }
            let level = level_for(id, z);
            let offset = ((z - elevation(level)) * 1000.0).round() / 1000.0 + 0.0;
            let c = Component {
                adaptive: None,
                family,
                type_name,
                level,
                at: micron(at),
                angle,
                offset,
                mirrored,
                tilt,
                params: BTreeMap::new(),
                host: None,
                panel: None,
                void_cuts: Vec::new(),
                top_level: None,
                top_offset: 0.0,
                face_paint: Vec::new(),
                fitting: None,
                in_box: None,
            };
            let cid = m.insert(Element::Component(c));
            from.insert(cid, who(id));
            origin.entry(id).or_insert(cid);
            elements_from.entry(id).or_default().push(cid);
            seen.insert(id);
        }
        for (name, f) in families.into_iter().filter(|(n, _)| !unsound.contains_key(n)) {
            m.families.insert(name, f);
        }
    };
    // A new project's profiles, which its fascia types name: a wall sweep comes back as a family of solids named after its
    // profile, and takes no profile's name.
    let profiles: HashSet<String> = m.families.iter().filter(|(_, f)| f.is_profile()).map(|(n, _)| n.clone()).collect();
    let (mut made, mut placed) = (BTreeMap::new(), Vec::new());
    let read = Category::read_classes();
    let readable = named(&read);
    stage(ui_msg!("Reading components"), readable.len() * Category::PLACED.len());
    for category in Category::PLACED {
        for &id in &readable {
            step();
            // A mass is read above.
            let Some(x) = e(id).filter(|_| !seen.contains(&id)) else { continue };
            // Its class and its type say which kind of family it is of; one of another kind is read in its turn.
            if Category::from_ifc(&x.name, enumeration(x.args.get(8)), text(x.args.get(4))) != Some(category) {
                continue;
            }
            if !component(id, x, category, None, &profiles, &mut made, &mut placed, &mut skipped, &mut seen) {
                leave(&mut skipped, &mut seen, id, NO_BODY);
            }
        }
    }
    // The families of the file's and the project's profiles, which a generic one takes no name of.
    let of_file: HashSet<String> = made.keys().cloned().chain(profiles).collect();
    settle(made, placed, &mut m, &mut skipped, &mut seen, &mut from, &mut origin, &mut elements_from);

    // A distribution board's data: what BIMCraft's property set says of it, else the IfcDistributionSystem it is assigned to for
    // its system; the board that supplies it by the GlobalId it names, which is that board's GUID. What the project cannot hold is
    // left out, with why, and the board stays.
    {
        use crate::electrical::{MAX_MAINS, MAX_SLOTS, Panel};
        let sets = PropertySets::read(&r, &named(&["IFCRELDEFINESBYPROPERTIES"]), &[crate::ifc::PANEL]);
        // Every entity by its GlobalId, made only when a board or a circuit asks: a pass over the whole file.
        let by_global_once: std::cell::OnceCell<HashMap<&str, u64>> = std::cell::OnceCell::new();
        let by_global = || {
            by_global_once.get_or_init(|| {
                ids.iter().filter_map(|id| Some((text(e(*id)?.args.first())?, *id))).filter(|(g, _)| g.len() == 22).collect()
            })
        };
        let boards: Vec<(u64, Id)> = elements_from
            .iter()
            .flat_map(|(product, made)| made.iter().map(move |cid| (*product, *cid)))
            .filter(|(_, cid)| crate::electrical::board(&m, *cid).is_some())
            .collect();
        let mut boards = boards;
        boards.sort_by_key(|(_, cid)| *cid);
        for (product, cid) in &boards {
            let said = |name: &str| sets.said(*product, name).filter(|p| p.name == "IFCPROPERTYSINGLEVALUE").and_then(|p| p.args.get(2));
            let at = from.get(cid).cloned().unwrap_or_default();
            let mut data = Panel {
                mains: real(said("Mains")).filter(|a| *a > 0.0 && *a <= MAX_MAINS),
                slots: real(said("Slots")).filter(|n| n.fract() == 0.0 && *n >= 1.0 && *n <= f64::from(MAX_SLOTS)).map(|n| n as u32),
                ..Panel::default()
            };
            let assigned =
                l.group.get(product).and_then(|g| e(*g)).filter(|g| g.name == "IFCDISTRIBUTIONSYSTEM").and_then(|g| text(g.args.get(2)));
            if let Some(name) = text(said("DistributionSystem")).or(assigned).map(clip) {
                if m.distribution_systems.contains_key(&name) {
                    data.distribution = Some(name);
                } else {
                    skipped.push(format!("{at}: distribution system `{name}`: the project has no such system"));
                }
            }
            if let Some(gid) = text(said("SupplyFrom")) {
                match by_global().get(gid).and_then(|step| origin.get(step)).filter(|up| crate::electrical::board(&m, **up).is_some()) {
                    Some(up) => data.supply_from = Some(Guid::of_id(*up)),
                    None => skipped.push(format!("{at}: supply from {gid}: the file has no such board")),
                }
            }
            if let Some(Element::Component(c)) = m.elements.get_mut(*cid) {
                c.panel = Some(data).filter(|d| !d.is_empty());
            }
        }
        // A supply that comes back to the board it feeds is broken at the first board of it, so that the rest of the tree stays.
        for (_, cid) in &boards {
            if crate::electrical::supply_loop(&m, *cid).is_some() {
                if let Some(Element::Component(c)) = m.elements.get_mut(*cid)
                    && let Some(p) = &mut c.panel
                {
                    p.supply_from = None;
                    c.panel = Some(std::mem::take(p)).filter(|d| !d.is_empty());
                }
                skipped.push(format!(
                    "{}: its supply comes back to it: a board is never supplied from one it feeds",
                    from.get(cid).cloned().unwrap_or_default()
                ));
            }
        }
    }

    // Circuits: an IfcDistributionCircuit with BIMCraft's property set, its devices the members of its group and its board the
    // one whose GlobalId the set names (a board's GUID). One that names no board the file has is left out, with why; what the
    // project cannot hold of the rest (a wire type it lacks, a voltage, a device its board does not take) is left out with the rule.
    {
        use crate::electrical::{Circuit, Wires};
        let sets = PropertySets::read(&r, &named(&["IFCRELDEFINESBYPROPERTIES"]), &[crate::ifc::CIRCUIT_SET]);
        // Every entity by its GlobalId, made only when a board or a circuit asks: a pass over the whole file.
        let by_global_once: std::cell::OnceCell<HashMap<&str, u64>> = std::cell::OnceCell::new();
        let by_global = || {
            by_global_once.get_or_init(|| {
                ids.iter().filter_map(|id| Some((text(e(*id)?.args.first())?, *id))).filter(|(g, _)| g.len() == 22).collect()
            })
        };
        // The members of each group, found once: asking every product's group for each circuit would take the circuits
        // times the products.
        let mut members: HashMap<u64, Vec<u64>> = HashMap::new();
        for (member, group) in &l.group {
            members.entry(*group).or_default().push(*member);
        }
        for step in named(&["IFCDISTRIBUTIONCIRCUIT"]) {
            seen.insert(step);
            let at = who(step);
            if !sets.has(step) {
                skipped.push(format!("{at}: it has no {} set, so BIMCraft cannot tell which board it is on", crate::ifc::CIRCUIT_SET));
                continue;
            }
            let said = |name: &str| sets.said(step, name).filter(|p| p.name == "IFCPROPERTYSINGLEVALUE").and_then(|p| p.args.get(2));
            let Some(board) = text(said("Panel"))
                .and_then(|gid| by_global().get(gid))
                .and_then(|st| origin.get(st))
                .copied()
                .filter(|b| crate::electrical::board(&m, *b).is_some())
            else {
                skipped.push(format!("{at}: the file has no distribution board for it"));
                continue;
            };
            let (Some(number), Some(rating), Some(poles)) = (real(said("Number")), real(said("Rating")), real(said("Poles"))) else {
                skipped.push(format!("{at}: its set lacks the number, the rating or the poles"));
                continue;
            };
            let voltage = text(said("Voltage")).map(clip).filter(|v| m.voltages.contains_key(v));
            if let Some(v) = text(said("Voltage")).map(clip).filter(|v| !m.voltages.contains_key(v)) {
                skipped.push(format!("{at}: voltage `{v}`: the project has no such voltage"));
            }
            let mut wires: Option<Wires> = text(said("Wires")).and_then(|j| serde_json::from_str(j).ok());
            let unknown: Option<String> = wires.as_ref().and_then(|w| {
                [Some(&w.hot), w.neutral.as_ref(), w.ground.as_ref()]
                    .into_iter()
                    .flatten()
                    .map(|x| &x.wire_type)
                    .find(|t| !m.wire_types.contains_key(*t))
                    .cloned()
            });
            if let Some(t) = unknown {
                skipped.push(format!("{at}: wire type `{t}`: the project has no such wire type, so the circuit has no wires"));
                wires = None;
            }
            let mut devices: Vec<Id> = members
                .get(&step)
                .into_iter()
                .flatten()
                .filter_map(|member| origin.get(member).copied())
                .filter(|d| matches!(m.elements.get(*d), Some(Element::Component(_))))
                .collect();
            devices.sort_unstable();
            let circuit = Circuit {
                // By id until the elements are given the GUIDs the file names: `resolve` swaps them then.
                panel: Guid::of_id(board),
                number: number as u32,
                name: text(e(step).and_then(|x| x.args.get(2))).map(clip).unwrap_or_default(),
                rating_a: rating,
                poles: poles as u8,
                voltage,
                classification: text(said("Classification")).map(clip).unwrap_or_default(),
                demand_factor: real(said("DemandFactor")).unwrap_or(1.0),
                devices: devices.iter().map(|d| Guid::of_id(*d)).collect(),
                wires,
            };
            let cid = m.insert(Element::Circuit(circuit));
            from.insert(cid, at);
            origin.entry(step).or_insert(cid);
        }
    }

    // Stairs: each flight measured from its treads, a landing between each two and the way the next
    // one turns there. The railings among a stair's parts come in along it.
    let mut railings_on: HashMap<u64, Id> = HashMap::new();
    // What BIMCraft's own set on a stair says: the stair as it held it, the heights of its levels, and its type.
    let mut stair_own: HashMap<u64, (String, f64, Option<f64>, Option<String>)> = HashMap::new();
    for rel in named(&["IFCRELDEFINESBYPROPERTIES"]).into_iter().filter_map(e) {
        let Some(set) =
            reference(rel.args.get(5)).and_then(e).filter(|x| x.name == "IFCPROPERTYSET" && text(x.args.get(2)) == Some(crate::ifc::STAIR))
        else {
            continue;
        };
        let prop = |name: &str| {
            refs(set.args.get(4))
                .into_iter()
                .filter_map(e)
                .find(|p| p.name == "IFCPROPERTYSINGLEVALUE" && text(p.args.first()) == Some(name))
        };
        let said = |name: &str| {
            prop(name).and_then(|p| match p.args.get(2) {
                Some(V::Typed(_, v)) => match &**v {
                    V::Str(s) => Some(s.clone()),
                    _ => None,
                },
                _ => None,
            })
        };
        let length = |name: &str| {
            prop(name).and_then(|p| match p.args.get(2) {
                Some(V::Typed(_, v)) => real(Some(v)).map(|x| x * mm),
                _ => None,
            })
        };
        let (Some(definition), Some(elevation)) = (said("Definition"), length("Level Elevation")) else { continue };
        for product in refs(rel.args.get(4)) {
            stair_own.insert(product, (definition.clone(), elevation, length("Top Level Elevation"), said("Type")));
        }
    }
    let flights_alone = named(&["IFCSTAIRFLIGHT"]).into_iter().filter(|id| !in_whole(*id, &["IFCSTAIR"]));
    let products: Vec<u64> = named(&["IFCSTAIR"]).into_iter().filter(|id| !l.whole.contains_key(id)).chain(flights_alone).collect();
    stage(ui_msg!("Reading stairs"), products.len());
    for id in products {
        step();
        let parts: Vec<u64> = l.parts.get(&id).cloned().unwrap_or_default();
        seen.insert(id);
        seen.extend(&parts);
        let of = |name: &str| parts.iter().copied().filter(|p| e(*p).is_some_and(|x| x.name == name)).collect::<Vec<u64>>();
        // One BIMCraft wrote: the stair it held, on the levels at its heights, of its type.
        if let Some((definition, elevation, top, kind)) = stair_own.get(&id) {
            let level = level_for(id, *elevation);
            let top_level = top.and_then(|t| topped(level, *elevation, t).0);
            let made = serde_json::from_str::<serde_json::Value>(definition).ok().and_then(|mut v| {
                let o = v.as_object_mut()?;
                o.insert("level".into(), serde_json::to_value(level).ok()?);
                if let Some(t) = top_level {
                    o.insert("top_level".into(), serde_json::to_value(t).ok()?);
                }
                serde_json::from_value::<Stair>(v).ok()
            });
            if let Some(mut stair) = made {
                if stair.top_level.is_none() && top.is_some() {
                    stair.multistorey = false;
                }
                if let Some(t) = kind.as_deref().and_then(|k| serde_json::from_str::<crate::model::StairType>(k).ok())
                    && !stair.type_name.is_empty()
                    && !m.types.stair.contains_key(&stair.type_name)
                {
                    // Of materials the project has; else of none.
                    let mut t = t;
                    for name in t.materials_mut() {
                        if !m.materials.contains_key(name.as_str()) {
                            name.clear();
                        }
                    }
                    // Its nosing and cove drawn by profiles the project has; else by the sizes they gave.
                    for p in [&mut t.nosing_profile, &mut t.cove_profile] {
                        if p.as_ref().is_some_and(|p| m.families.get(&p.family).is_none_or(|f| !f.types.contains_key(&p.type_name))) {
                            *p = None;
                        }
                    }
                    // A type that breaks a rule stays out, and its stair comes in of none: the check would refuse the whole
                    // file over it, with no element to leave out.
                    match m.check_stair_type(&stair.type_name, &t) {
                        Ok(()) => {
                            m.types.stair.insert(stair.type_name.clone(), t);
                        }
                        Err(why) => skipped.push(format!("{}: {why}; the stair came in of no type", who(id))),
                    }
                }
                if !stair.type_name.is_empty() && !m.types.stair.contains_key(&stair.type_name) {
                    stair.type_name.clear();
                }
                let sid = m.insert(Element::Stair(stair));
                from.insert(sid, who(id));
                origin.entry(id).or_insert(sid);
                elements_from.entry(id).or_default().push(sid);
                railings_on.extend(of("IFCRAILING").into_iter().map(|p| (p, sid)));
                continue;
            }
        }
        let flights = of("IFCSTAIRFLIGHT");
        let sources = if flights.is_empty() { vec![id] } else { flights };
        let measured: Result<Vec<Flight>, String> = sources.iter().filter_map(|f| e(*f)).map(|s| stair_from(&r, s, &r.body(s))).collect();
        let mut fl = match measured {
            Ok(fl) if !fl.is_empty() => fl,
            Ok(_) => {
                leave(&mut skipped, &mut seen, id, NO_BODY);
                continue;
            }
            Err(why) => {
                leave(&mut skipped, &mut seen, id, &why);
                continue;
            }
        };
        fl.sort_by(|a, b| a.6.total_cmp(&b.6));
        let tread = |f: &Flight| if f.3 > 1 { f.5 / f64::from(f.3 - 1) } else { f.5 };
        let Some(&first) = fl.first() else { continue };
        let (start, angle, width, _, _, _, z0) = first;
        if fl.iter().any(|f| (f.2 - width).abs() > 1.0 || (tread(f) - tread(&first)).abs() > 1.0) {
            leave(&mut skipped, &mut seen, id, "its flights aren't all as wide, or their treads as deep");
            continue;
        }
        let risers: u32 = fl.iter().map(|f| f.3).sum();
        let rise: f64 = fl.iter().map(|f| f.4).sum();
        let mut below = 0;
        let landings = fl
            .windows(2)
            .filter_map(|w| match w {
                [a, b] => {
                    below += a.3;
                    Some(Landing { at: f64::from(below), turn: turn_between((a.0, a.1, a.5), (b.0, b.1)), ..Landing::default() })
                }
                _ => None,
            })
            .collect();
        let level = level_for(id, z0);
        let (top_level, height) = topped(level, z0, z0 + rise);
        let height = (height * 1000.0).round() / 1000.0;
        // Its riser, from the rise the model will measure, so it counts the same risers.
        let climb = top_level.map_or(height, |t| elevation(t) - elevation(level));
        let stair = Stair {
            type_name: String::new(),
            params: Default::default(),
            level,
            top_level,
            height,
            start: micron(start),
            angle,
            width: (width * 100.0).round() / 100.0,
            riser: climb / f64::from(risers),
            tread: (tread(&first) * 1000.0).round() / 1000.0,
            landings,
            line: Default::default(),
            offset: 0.0,
            swap_stringers: false,
            spiral: None,
            sketch: Vec::new(),
            path: Vec::new(),
            multistorey: false,
            edges: Vec::new(),
            base_offset: 0.0,
            top_offset: 0.0,
            lock_going: true,
            unsketched: None,
        };
        let sid = m.insert(Element::Stair(stair));
        from.insert(sid, who(id));
        origin.entry(id).or_insert(sid);
        elements_from.entry(id).or_default().push(sid);
        railings_on.extend(of("IFCRAILING").into_iter().map(|p| (p, sid)));
    }

    // Ramps: each flight's slope from its top, landings between them as a stair's.
    for id in named(&["IFCRAMP"]).into_iter().filter(|id| !l.whole.contains_key(id)) {
        let parts: Vec<u64> = l.parts.get(&id).cloned().unwrap_or_default();
        seen.insert(id);
        seen.extend(&parts);
        let of = |name: &str| parts.iter().copied().filter(|p| e(*p).is_some_and(|x| x.name == name)).collect::<Vec<u64>>();
        let flights = of("IFCRAMPFLIGHT");
        let sources = if flights.is_empty() { vec![id] } else { flights };
        let measured: Result<Vec<RampRun>, String> = sources.iter().filter_map(|f| e(*f)).map(|f| ramp_from(&r, &r.body(f))).collect();
        let mut fl = match measured {
            Ok(fl) if !fl.is_empty() => fl,
            Ok(_) => {
                leave(&mut skipped, &mut seen, id, NO_BODY);
                continue;
            }
            Err(why) => {
                leave(&mut skipped, &mut seen, id, &why);
                continue;
            }
        };
        fl.sort_by(|a, b| a.5.total_cmp(&b.5));
        let Some(&(start, angle, width, _, slope, z0)) = fl.first() else { continue };
        if fl.iter().any(|f| (f.2 - width).abs() > 1.0 || (f.4 - slope).abs() > 0.01) {
            leave(&mut skipped, &mut seen, id, "its flights aren't all as wide, or as steep");
            continue;
        }
        let up = |f: &RampRun| f.5 + f.3 * f.4 / 100.0 - z0;
        let landings = fl
            .windows(2)
            .filter_map(|w| match w {
                [a, b] => Some(Landing {
                    at: (up(a) * 1000.0).round() / 1000.0,
                    turn: turn_between((a.0, a.1, a.3), (b.0, b.1)),
                    ..Landing::default()
                }),
                _ => None,
            })
            .collect();
        let rise = fl.last().map_or(0.0, up);
        let level = level_for(id, z0);
        let (top_level, height) = topped(level, z0, z0 + rise);
        let ramp = Ramp {
            params: Default::default(),
            level,
            top_level,
            height: (height * 1000.0).round() / 1000.0,
            start: micron(start),
            angle,
            width: (width * 100.0).round() / 100.0,
            slope: (slope * 1e6).round() / 1e6,
            landings,
            path: Vec::new(),
            sketch: Vec::new(),
            flipped: false,
            type_name: String::new(),
            line: Default::default(),
        };
        let rid = m.insert(Element::Ramp(ramp));
        from.insert(rid, who(id));
        origin.entry(id).or_insert(rid);
        elements_from.entry(id).or_default().push(rid);
        railings_on.extend(of("IFCRAILING").into_iter().map(|p| (p, rid)));
    }

    // Railings: along their axis, the top of their rail; without one, a straight one along the middle
    // of its body. One among a stair's or a ramp's parts runs along the side its axis starts nearer.
    let products = named(&["IFCRAILING"]);
    stage(ui_msg!("Reading railings"), products.len());
    r.ahead(&products);
    for id in products {
        step();
        let Some(x) = e(id) else { continue };
        seen.insert(id);
        seen.extend(l.parts.get(&id).into_iter().flatten().copied());
        let Some(axis) = r.axis(x).filter(|a| a.len() >= 2).or_else(|| straight(&r, x)) else {
            leave(&mut skipped, &mut seen, id, "it has no axis for BIMCraft to follow, and it isn't straight");
            continue;
        };
        let first = axis.first().copied().unwrap_or_default();
        let named = label(id);
        let railing = match railings_on.get(&id) {
            Some(&host) => {
                let level = m.elements.get(host).and_then(|h| m.level_of(h)).unwrap_or_default();
                let on = |side| Railing {
                    params: Default::default(),
                    type_name: String::new(),
                    level,
                    path: Vec::new(),
                    base_offset: 0.0,
                    host: Some(Guid::of_id(host)),
                    side: Some(side),
                    hosts: Vec::new(),
                    flip: false,
                    over_stringer: false,
                    newel_seat: crate::model::NewelSeat::Tread,
                    landing_drop: 0.0,
                    junctions: Vec::new(),
                    middle: None,
                    storey: None,
                    close_top: false,
                    parts: Vec::new(),
                };
                let start = |side| stairs::railing(&m, &on(side)).first().copied();
                let side = [Side::Left, Side::Right]
                    .into_iter()
                    .filter_map(|side| Some((side, start(side)?)))
                    .min_by(|a, b| a.1.0.dist(r.flat(first)).total_cmp(&b.1.0.dist(r.flat(first))));
                let Some((side, (_, z))) = side else { continue };
                let h = first[2] - z;
                if !h.is_finite() || h <= 0.0 || h > MAX_COORD {
                    leave(&mut skipped, &mut seen, id, "its railing height cannot be measured above its host");
                    continue;
                }
                let base = named.clone().unwrap_or_else(|| format!("Imported - {}mm", num(h)));
                Railing {
                    type_name: kind(
                        &mut m.types.railing,
                        &base,
                        |t| (t.height - h).abs() < 0.5,
                        RailingType { height: h, spacing: 0.0, ..RailingType::default() },
                    ),
                    ..on(side)
                }
            }
            None => {
                let pts: Vec<P3> = r.body(x).into_iter().flatten().collect();
                let span = span(pts.iter().map(|p| p[2])).map_or(0.0, |(lo, hi)| hi - lo);
                let h = named.as_ref().and_then(|n| m.types.railing.get(n)).map_or(span, |t| t.height);
                if !h.is_finite() || h <= 0.0 || h > MAX_COORD {
                    leave(&mut skipped, &mut seen, id, "its railing height cannot be measured from its body");
                    continue;
                }
                let base = named.clone().unwrap_or_else(|| format!("Imported - {}mm", num(h)));
                let type_name = kind(
                    &mut m.types.railing,
                    &base,
                    |t| (t.height - h).abs() < 0.5,
                    RailingType { height: h, spacing: 0.0, ..RailingType::default() },
                );
                let level = level_for(id, first[2] - h);
                let path = axis.iter().map(|p| micron(r.flat(*p))).collect();
                let base_offset = ((first[2] - h - elevation(level)) * 1000.0).round() / 1000.0 + 0.0;
                Railing {
                    params: Default::default(),
                    type_name,
                    level,
                    path,
                    base_offset,
                    host: None,
                    side: None,
                    hosts: Vec::new(),
                    flip: false,
                    over_stringer: false,
                    newel_seat: crate::model::NewelSeat::Tread,
                    landing_drop: 0.0,
                    junctions: Vec::new(),
                    middle: None,
                    storey: None,
                    close_top: false,
                    parts: Vec::new(),
                }
            }
        };
        let rid = m.insert(Element::Railing(railing));
        from.insert(rid, who(id));
        origin.entry(id).or_insert(rid);
        elements_from.entry(id).or_default().push(rid);
    }

    // Room separation lines: virtual elements BIMCraft wrote, a line per segment of their axis, MAX_POINTS of them at most
    // between all, since an axis of millions of points would be millions of elements.
    let mut separations = 0;
    for id in named(&["IFCVIRTUALELEMENT"]) {
        let Some(x) = e(id).filter(|x| text(x.args.get(4)) == Some(crate::ifc::SEPARATION)) else { continue };
        seen.insert(id);
        let Some(axis) = r.axis(x).filter(|a| a.len() >= 2) else {
            leave(&mut skipped, &mut seen, id, "its room separation line has no axis");
            continue;
        };
        if separations + axis.len() - 1 > MAX_POINTS {
            leave(
                &mut skipped,
                &mut seen,
                id,
                &format!("its room separation line would pass the {MAX_POINTS} segments the lines of a project may have"),
            );
            continue;
        }
        separations += axis.len() - 1;
        let level = level_for(id, axis.first().map_or(0.0, |p| p[2]));
        for w in axis.windows(2) {
            let (start, end) = (micron(r.flat(w[0])), micron(r.flat(w[1])));
            if start.dist(end) <= TOL {
                continue;
            }
            let sid = m.insert(Element::RoomSeparator(RoomSeparator { level, start, end }));
            from.insert(sid, who(id));
            origin.entry(id).or_insert(sid);
            elements_from.entry(id).or_default().push(sid);
        }
    }

    // Reinforcing bars: a swept disk or a circle extruded along a line, each a part of the beam, column, footing or floor it
    // reinforces, in its level.
    for id in named(&["IFCREINFORCINGBAR"]) {
        let Some(x) = e(id) else { continue };
        seen.insert(id);
        let (thin, thick) = crate::rebar::DIAMETERS;
        let milli = |v: f64| (v * 1e3).round() / 1e3 + 0.0;
        let Some((world, radius)) = r.sweep(x) else {
            leave(&mut skipped, &mut seen, id, "its body is no swept disk or extruded circle along one line");
            continue;
        };
        let diameter = milli(radius * 2.0);
        let sound = (2..=MAX_POINTS).contains(&world.len())
            && (thin..=thick).contains(&diameter)
            && world.iter().flatten().all(|c| c.is_finite() && c.abs() <= MAX_COORD)
            && crate::rebar::length(&world) > TOL;
        if !sound {
            leave(&mut skipped, &mut seen, id, &format!("its bar is not 2 to {MAX_POINTS} points of {thin} to {thick} mm"));
            continue;
        }
        let level = level_for(id, world[0][2]);
        let base = elevation(level);
        let path: Vec<P3> = world.iter().map(|p| [milli(p[0]), milli(p[1]), milli(p[2] - base)]).collect();
        let host = l.whole.get(&id).and_then(|h| origin.get(h)).filter(|h| {
            matches!(
                m.elements.get(**h),
                Some(
                    Element::Beam(_)
                        | Element::StripFooting(_)
                        | Element::Column(_)
                        | Element::StructuralColumn(_)
                        | Element::Footing(_)
                        | Element::Floor(_)
                )
            )
        });
        let grade = text(x.args.get(8)).map(str::trim).filter(|g| !g.is_empty()).map_or_else(|| crate::rebar::GRADE.to_string(), clip);
        let rid =
            m.insert(Element::Rebar(Rebar { level, host: host.map(|h| Guid::of_id(*h)), path, diameter, grade, layer: String::new() }));
        from.insert(rid, who(id));
        origin.entry(id).or_insert(rid);
        elements_from.entry(id).or_default().push(rid);
    }

    // Doors' and windows' marks: their tags, unless a tag is only the element's id (Revit names a
    // door `Family:Type:123456` and tags it `123456`) or another door or window took it first.
    // The rest are numbered on in the series the tags are numbered in.
    let mut marks: [BTreeSet<String>; 2] = Default::default();
    let mut tags: HashMap<u64, String> = HashMap::new();
    for id in named(OPENINGS) {
        budget.check()?;
        let Some(o) = e(id) else { continue };
        let Some(tag) = text(o.args.get(7)) else { continue };
        let id_only = text(o.args.get(2)).and_then(|n| n.rsplit_once(':')).is_some_and(|(_, last)| last.trim() == tag);
        if !id_only && marks[usize::from(o.name.starts_with("IFCDOOR"))].insert(tag.to_string()) {
            tags.insert(id, tag.to_string());
        }
    }

    let mut marks = marks.map(|taken| Numbering::new(taken.iter().map(String::as_str)));
    // Doors and windows: where their openings cut their walls.
    let products = named(OPENINGS);
    stage(ui_msg!("Reading doors and windows"), products.len());
    for id in products {
        step();
        let Some(o) = e(id) else { continue };
        let is_door = o.name.starts_with("IFCDOOR");
        let opening = l.fills.get(&id).copied();
        let Some(&(host, a, b, base)) = opening.and_then(|op| l.host.get(&op)).and_then(|h| walls.get(h)) else {
            // A roof is no wall either: BIMCraft sets its openings' doors and windows in walls only.
            let roof = opening
                .and_then(|op| l.host.get(&op))
                .and_then(|h| e(*h))
                .is_some_and(|h| h.name == "IFCROOF" || (SLABS.contains(&h.name.as_str()) && enumeration(h.args.get(8)) == Some("ROOF")));
            let why = match (roof, opening.is_some()) {
                (true, _) => "it is in a roof; BIMCraft sets doors and windows only in walls",
                (false, true) => "its wall was left out",
                (false, false) => "it isn't in a wall",
            };
            leave(&mut skipped, &mut seen, id, why);
            continue;
        };
        let mut faces = opening.and_then(e).map(|op| r.body(op)).unwrap_or_default();
        if faces.is_empty() {
            faces = r.body(o);
        }
        let u = (b - a).unit();
        let (Some((s0, s1)), Some((z0, z1))) =
            (span(faces.iter().flatten().map(|p| (r.flat(*p) - a).dot(u))), span(faces.iter().flatten().map(|p| p[2])))
        else {
            leave(&mut skipped, &mut seen, id, NO_BODY);
            continue;
        };
        let size = |x: f64| (x * 100.0).round() / 100.0;
        let width = size(r.len(o.args.get(9)).filter(|w| *w > 0.0).unwrap_or(s1 - s0));
        let height = size(r.len(o.args.get(8)).filter(|h| *h > 0.0).unwrap_or(z1 - z0));
        let sill = size((z0 - base).max(0.0));
        let fallback = format!("Imported {} x {}", num(width), num(height));
        let base_name = label(id).unwrap_or(fallback);
        // How a door opens: its own operation type (IFC4), else its type's (IfcDoorType, IFC4) or its style's
        // (IfcDoorStyle, IFC2x3); which side its leaf is on comes along.
        let typed = l.typed.get(&id).and_then(|t| e(*t));
        let operated = enumeration(o.args.get(11))
            .filter(|_| is_door)
            .map(|op| (op, text(o.args.get(12))))
            .or_else(|| {
                typed.filter(|_| is_door).and_then(|t| match t.name.as_str() {
                    "IFCDOORTYPE" => enumeration(t.args.get(10)).map(|op| (op, text(t.args.get(12)))),
                    "IFCDOORSTYLE" => enumeration(t.args.get(8)).map(|op| (op, None)),
                    _ => None,
                })
            })
            .and_then(|(op, user)| crate::model::Operation::from_ifc_door_with_user(op, user));
        let operation = operated.map(|(op, _)| op);
        // Industrial equipment stands off one face. Recover its facing from the actual body rather than relocating it
        // to the other side when the opening itself (which is symmetric) is read back.
        let flip_facing = operation.is_some_and(crate::model::Operation::industrial)
            && m.wall(host).is_some_and(|w| {
                let axis = crate::walls::Axis::of(w);
                let at = axis.at((s0 + s1) / 2.0, crate::walls::centre(&m, w));
                let normal = axis.tangent((s0 + s1) / 2.0).perp();
                span(r.body(o).iter().flatten().map(|p| (r.flat(*p) - at).dot(normal))).is_some_and(|(lo, hi)| lo + hi < 0.0)
            });
        let same = |k: &OpeningType| (k.width - width).abs() < 0.05 && (k.height - height).abs() < 0.05 && k.operation == operation;
        let new = OpeningType { width, height, sill: if is_door { 0.0 } else { sill }, operation };
        let types = if is_door { &mut m.types.door } else { &mut m.types.window };
        let type_name = kind(types, &base_name, same, new);
        let mark = tags.remove(&id).unwrap_or_else(|| marks[usize::from(is_door)].next());
        let flip_hand = operated.map_or_else(|| enumeration(o.args.get(11)).is_some_and(|op| op.contains("RIGHT")), |(_, right)| right);
        let op = Opening {
            params: Default::default(),
            family: None,
            type_name,
            host: Guid::of_id(host),
            offset: micron(P2((s0 + s1) / 2.0, 0.0)).0,
            level: None,
            sill,
            mark,
            flip_facing,
            flip_hand,
            slanted: false,
            swap_rooms: false,
            cell: None,
        };
        let oid = m.insert(if is_door { Element::Door(op) } else { Element::Window(op) });
        from.insert(oid, who(id));
        origin.entry(id).or_insert(oid);
        elements_from.entry(id).or_default().push(oid);
        seen.insert(id);
    }

    // Rooms: a point inside their footprint.
    let numbers: Vec<String> = named(&["IFCSPACE"])
        .into_iter()
        .filter_map(&e)
        .filter(|s| text(s.args.get(7)).is_some())
        .filter_map(|s| text(s.args.get(2)).map(String::from))
        .collect();
    let numbers: BTreeSet<String> = numbers.into_iter().collect();
    let mut numbers = Numbering::new(numbers.iter().map(String::as_str));
    let colours = item_colours(&r, &named(&["IFCSTYLEDITEM"]));
    let products = named(&["IFCSPACE"]);
    let mut frozen_rooms: Vec<Id> = Vec::new();
    stage(ui_msg!("Reading rooms"), products.len());
    r.ahead(&products);
    for id in products {
        budget.check()?;
        step();
        let Some(s) = e(id) else { continue };
        let faces = r.body(s);
        let floor = span(faces.iter().flatten().map(|p| p[2])).map(|(z0, _)| z0);
        let outlined = r.footprint(s).or_else(|| floor.and_then(|z0| outline(&faces, Plane::flat(z0), false)));
        let footprint = outlined.as_ref().and_then(|g| inside(&g.outer)).map(|p| r.flat([p.0, p.1, 0.0]));
        let Some(point) = footprint.or_else(|| faces.is_empty().then(|| r.flat(r.frame(s).o))) else {
            leave(&mut skipped, &mut seen, id, "its footprint isn't one BIMCraft can read");
            continue;
        };
        let (long, short) = (text(s.args.get(7)), text(s.args.get(2)));
        let (room_name, number) = match (long, short) {
            (Some(n), Some(num)) => (n.to_string(), num.to_string()),
            (Some(n), None) | (None, Some(n)) => {
                let num = numbers.next();
                (n.to_string(), num)
            }
            (None, None) => {
                let num = numbers.next();
                ("Room".to_string(), num)
            }
        };
        let level = level_for(id, floor.unwrap_or(0.0));
        let mut room = Room::new(level, micron(point), clip(&room_name), clip(&number));
        // It keeps the space's own outline, frozen, measured either way: the file's word for where the room is, which walls
        // round it (or none, in a room model) needn't agree with. One of more corners than a boundary holds is found as ever.
        if let Some(g) = outlined.filter(|g| g.holes.iter().map(Vec::len).sum::<usize>().saturating_add(g.outer.len()) <= MAX_POINTS) {
            let at = |ring: &[P2]| ring.iter().map(|p| micron(r.flat([p.0, p.1, 0.0]))).collect::<Vec<P2>>();
            let kept = geom::Region { outer: at(&g.outer), holes: g.holes.iter().map(|h| at(h)).collect() };
            room.frozen = true;
            room.kept = Some(crate::model::Kept { centre: Some(kept.clone()), finish: Some(kept.clone()), each_wall: Some(kept) });
            // One the model can't keep (a ring of no area, a corner out of range) is found from the walls as ever, never left out.
            if crate::model::kept("", &room).is_err() {
                (room.frozen, room.kept) = (false, None);
            }
        }
        // Its colour on plans: the colour its body is styled in.
        // (A room type's, so a type of that colour.)
        if let Some(colour) = r.reps(s).into_iter().flat_map(|(_, items)| items).find_map(|item| colours.get(&item).copied()) {
            room.type_name = m.coloured_room_type(&room.type_name, colour);
        }
        let frozen = room.frozen;
        let rid = m.insert(Element::Room(room));
        if frozen {
            frozen_rooms.push(rid);
        }
        from.insert(rid, who(id));
        origin.entry(id).or_insert(rid);
        elements_from.entry(id).or_default().push(rid);
        seen.insert(id);
    }

    // A space the walls round it agree with (they make its outline, measured one way or the other) keeps what the walls make,
    // both ways: the file gives one measure (BIMCraft writes the project's), the walls give both. One they don't agree with,
    // or with none round it (a room model), keeps its own.
    let agreed: Vec<(Id, crate::model::Kept)> = {
        let rooms = crate::rooms::Rooms::new(&m);
        let net = |g: &geom::Region| geom::area(&g.outer) + g.holes.iter().map(|h| geom::area(h)).sum::<f64>();
        frozen_rooms
            .iter()
            .filter_map(|&rid| {
                let Some(Element::Room(room)) = m.elements.get(rid) else { return None };
                let own = net(room.kept.as_ref()?.centre.as_ref()?);
                let walls = |at: crate::model::RoomArea| {
                    let g = rooms.loop_at(room.level, at, room.point)?;
                    (rooms.holding(room, at).is_none() && rooms.before(room, &g).is_none()).then_some(g)
                };
                let (centre, finish) = (walls(crate::model::RoomArea::Centre)?, walls(crate::model::RoomArea::Finish)?);
                // The per-wall boundary is kept where it closes; a room the walls don't close that way still keeps the other two.
                let each = walls(crate::model::RoomArea::Wall);
                let near = |g: &geom::Region| (net(g) - own).abs() <= (own.abs() * 0.005).max(1e4);
                (near(&centre) || near(&finish))
                    .then_some((rid, crate::model::Kept { centre: Some(centre), finish: Some(finish), each_wall: each }))
            })
            .collect()
    };
    for (rid, kept) in agreed {
        if let Some(Element::Room(r)) = m.elements.get_mut(rid) {
            r.kept = Some(kept);
        }
    }

    // Site footprint curves: only explicitly closed, horizontal curves are property boundaries.
    // Apply the site's placement and the reader's units/origin translation, as for other products.
    for site in named(&["IFCSITE"]) {
        let Some(x) = e(site) else { continue };
        let reps = r.reps(x);
        let curve_count: usize = reps.iter().filter(|(kind, _)| kind.eq_ignore_ascii_case("FootPrint")).map(|(_, items)| items.len()).sum();
        // Borrow only the three recognized arrays (Names, Guids, Levels). A shared set may target many sites;
        // never clone arbitrary property bags or their reference/value lists for each target.
        let mut metadata: [Option<&[V]>; 3] = [None; 3];
        for set in named(&["IFCRELDEFINESBYPROPERTIES"])
            .into_iter()
            .filter_map(e)
            .filter(|rel| list(rel.args.get(4)).iter().any(|v| reference(Some(v)) == Some(site)))
            .filter_map(|rel| {
                reference(rel.args.get(5))
                    .and_then(e)
                    .filter(|set| set.name == "IFCPROPERTYSET" && text(set.args.get(2)) == Some(crate::ifc::PROPERTY_LINES))
            })
        {
            for p in list(set.args.get(4)).iter().filter_map(|v| reference(Some(v))).filter_map(e) {
                if p.name != "IFCPROPERTYLISTVALUE" {
                    continue;
                }
                let key = match text(p.args.first()) {
                    Some("Names") => 0,
                    Some("Guids") => 1,
                    Some("Levels") => 2,
                    _ => continue,
                };
                if let Some(V::List(values)) = p.args.get(2)
                    && values.len() == curve_count
                {
                    metadata[key] = Some(values);
                }
            }
        }
        let value = |key: usize, k: usize| metadata[key].and_then(|values| values.get(k)).and_then(|v| text(Some(v)));
        let f = r.frame(x);
        let curves = reps.into_iter().filter(|(kind, _)| kind.eq_ignore_ascii_case("FootPrint")).flat_map(|(_, items)| items);
        for (k, item) in curves.enumerate() {
            let Some(pts) = r.curve(Some(item), 0) else {
                skipped.push(format!("{}: footprint curve {}: unsupported curve", who(site), k + 1));
                continue;
            };
            let world: Vec<P3> = pts.into_iter().map(|p| f.at(p)).collect();
            let closed = world.first().zip(world.last()).is_some_and(|(a, b)| dot(sub(*a, *b), sub(*a, *b)).sqrt() <= TOL);
            let horizontal = world.first().is_some_and(|a| world.iter().all(|p| (p[2] - a[2]).abs() <= TOL));
            let mut points: Vec<P2> = world.into_iter().map(|p| micron(r.flat(p))).collect();
            if closed {
                points.pop();
            }
            let reason = if !closed || !horizontal {
                Some("not a closed horizontal boundary".to_string())
            } else if !(3..=MAX_POINTS).contains(&points.len()) {
                Some("boundary point count out of range".to_string())
            } else {
                crate::site::check("site footprint", &points).err()
            };
            if let Some(reason) = reason {
                skipped.push(format!("{}: footprint curve {}: {reason}", who(site), k + 1));
                continue;
            }
            let name = value(0, k).filter(|v| !v.trim().is_empty()).map(clip).unwrap_or_else(|| format!("Property Line {}", k + 1));
            let level = value(2, k)
                .and_then(Guid::parse)
                .and_then(|guid| {
                    storeys.iter().find_map(|(sid, _, _)| {
                        (e(*sid).and_then(|x| text(x.args.first())).and_then(crate::ifc::expand) == Some(guid.as_u128()))
                            .then(|| level_of.get(sid).copied())
                            .flatten()
                    })
                })
                .or_else(|| levels.first().map(|(id, _)| *id))
                .map(Guid::of_id)
                .unwrap_or_default();
            let pid = m.insert(Element::PropertyLine(crate::model::PropertyLine::new(name, level, points)));
            if let Some(guid) = value(1, k).and_then(Guid::parse).filter(|g| g.pending().is_none()) {
                plot_guids.insert(pid, guid.as_u128());
            }
            from.insert(pid, who(site));
            elements_from.entry(site).or_default().push(pid);
        }
    }

    // Grids: each axis a grid line.
    let mut grid_names = BTreeSet::new();
    let grid_type = m.default_type("grid").map(String::from).unwrap_or_default();
    for id in named(&["IFCGRID"]) {
        let Some(g) = e(id) else { continue };
        let f = r.frame(g);
        seen.insert(id);
        // Read shared references kindly, once per grid: another grid may place that same axis somewhere else.
        let mut axes_seen = BTreeSet::new();
        for axis in [7, 8, 9].into_iter().flat_map(|i| refs(g.args.get(i))).filter(|a| axes_seen.insert(*a)).filter_map(&e) {
            let Some(pts) = r.curve(reference(axis.args.get(1)), 0) else { continue };
            let (Some(p), Some(q)) = (pts.first(), pts.last()) else { continue };
            let (mut start, mut end) = (micron(r.flat(f.at(*p))), micron(r.flat(f.at(*q))));
            if enumeration(axis.args.get(2)) == Some("F") {
                (start, end) = (end, start);
            }
            let tag = text(axis.args.first()).map_or_else(|| next_number(grid_names.iter().map(String::as_str)), String::from);
            let gid = m.insert(Element::Grid(Grid {
                name: fresh(&mut grid_names, &tag),
                type_name: grid_type.clone(),
                start,
                end,
                scope_box: None,
                start_offset: 0.0,
                end_offset: 0.0,
            }));
            from.insert(gid, who(id));
            origin.entry(id).or_insert(gid);
            elements_from.entry(id).or_default().push(gid);
        }
    }
    // A single real axis cannot satisfy IfcGrid's U/V cardinalities. BIMCraft writes it as a truthful curve annotation.
    for id in named(&["IFCANNOTATION"]) {
        let Some(g) = e(id).filter(|g| text(g.args.get(4)) == Some(crate::ifc::GRID_AXIS)) else { continue };
        seen.insert(id);
        let Some(pts) = r.axis(g) else {
            leave(&mut skipped, &mut seen, id, "its grid annotation has no axis");
            continue;
        };
        let (Some(p), Some(q)) = (pts.first(), pts.last()) else { continue };
        let (start, end) = (micron(r.flat(*p)), micron(r.flat(*q)));
        let tag = text(g.args.get(2)).map_or_else(|| next_number(grid_names.iter().map(String::as_str)), String::from);
        let gid = m.insert(Element::Grid(Grid {
            name: fresh(&mut grid_names, &tag),
            type_name: grid_type.clone(),
            start,
            end,
            scope_box: None,
            start_offset: 0.0,
            end_offset: 0.0,
        }));
        from.insert(gid, who(id));
        origin.insert(id, gid);
        elements_from.entry(id).or_default().push(gid);
    }

    // What else in the building has a body: a component of a generic family that remembers the IFC class it came in as, with its
    // predefined type (its type object's, where it has none of its own) and the object type that says what it is, so it goes back
    // out as it. Not an opening or another feature, a virtual element, an annotation, a spatial element, a grid or a port; not a
    // part of what came in above or was left out, which is that element's; an assembly (a curtain wall, an element assembly) by
    // its parts, and itself only where none of them has a body.
    let candidate = |x: &Entity| {
        !NOT_GENERIC.contains(&x.name.as_str())
            && !x.name.starts_with("IFCSTRUCTURAL")
            && r.at(x.args.get(6)).is_some_and(|shape| shape.name == "IFCPRODUCTDEFINITIONSHAPE")
    };
    let owned = |id: u64, seen: &HashSet<u64>| {
        let mut at = id;
        (0..MAX_DEPTH).any(|_| match l.whole.get(&at) {
            Some(&whole) => {
                at = whole;
                seen.contains(&whole) && e(whole).is_some_and(|w| !SPATIAL.contains(&w.name.as_str()))
            }
            None => false,
        })
    };
    // What the products `came` are part of, and what that is part of, each found once.
    let wholes_of = |came: &mut dyn Iterator<Item = u64>| {
        let mut out = HashSet::new();
        for id in came {
            let mut at = id;
            for _ in 0..MAX_DEPTH {
                match l.whole.get(&at) {
                    Some(&whole) if out.insert(whole) => at = whole,
                    _ => break,
                }
            }
        }
        out
    };
    let remember = |id: u64, x: &Entity| {
        let known = crate::ifc::classes::class(&x.name);
        let at = known.and_then(|c| crate::ifc::classes::predefined_at(c.1, 8)).unwrap_or(8);
        let type_at = known.and_then(|c| c.2).and_then(|a| crate::ifc::classes::predefined_at(a, 9)).unwrap_or(9);
        let own = enumeration(x.args.get(at));
        let of_type = l.typed.get(&id).and_then(|t| e(*t)).and_then(|t| enumeration(t.args.get(type_at)));
        let predefined = own.filter(|p| *p != "NOTDEFINED").or(of_type).filter(|p| *p != "NOTDEFINED").map(String::from);
        let userdefined = predefined.as_deref() == Some("USERDEFINED");
        let object_type = text(x.args.get(4)).map(clip).filter(|o| userdefined || label(id).as_deref() != Some(o.as_str()));
        let class = IfcClass { class: x.name.clone(), predefined, object_type };
        // What IFC can't write back isn't remembered: an odd name, a predefined type or object type that breaks its rules.
        let parts = [
            class.clone(),
            IfcClass { object_type: None, ..class.clone() },
            IfcClass { predefined: None, ..class.clone() },
            IfcClass { predefined: None, object_type: None, ..class },
        ];
        parts.into_iter().find(|c| c.check().is_ok())
    };
    // The candidates, found once and on every core, in the order of their ids: the file's products with a shape.
    let candidates: Vec<u64> = {
        use rayon::prelude::*;
        let shaped = |x: &Entity| {
            !NOT_GENERIC.contains(&x.name.as_str())
                && !x.name.starts_with("IFCSTRUCTURAL")
                && reference(x.args.get(6)).and_then(|s| file.entities.get(&s)).is_some_and(|s| s.name == "IFCPRODUCTDEFINITIONSHAPE")
        };
        ids.par_iter().copied().filter(|id| file.entities.get(id).is_some_and(shaped)).collect()
    };
    let (mut made, mut placed, mut bodied) = (BTreeMap::new(), Vec::new(), HashSet::new());
    for whole in [false, true] {
        // Once the parts are read: the assemblies with a part, or a part of a part, that has a body or came in above.
        let held = if whole { wholes_of(&mut bodied.iter().chain(elements_from.keys()).copied()) } else { HashSet::new() };
        for &id in &candidates {
            let Some(x) = e(id).filter(|x| !seen.contains(&id) && candidate(x) && l.parts.contains_key(&id) == whole) else { continue };
            // A covering is never its host's body, though IFC4.3 makes it its host's part (a wall's sweep): it comes in too.
            if (owned(id, &seen) && x.name != "IFCCOVERING") || held.contains(&id) {
                continue;
            }
            let class = remember(id, x);
            if class.is_some() && component(id, x, Category::Generic, class, &of_file, &mut made, &mut placed, &mut skipped, &mut seen) {
                bodied.insert(id);
            }
        }
    }
    settle(made, placed, &mut m, &mut skipped, &mut seen, &mut from, &mut origin, &mut elements_from);

    // The project's parameters: a mark for what a structural program has named (its name, where that is no one's type), and
    // a parameter for each single value in the property sets, the project's own as BIMCraft writes them and any other
    // program's, named for the property (less what a formula can't say, as the brackets of "Cargas (G2)"). Each one's kind from
    // its first value's, for the categories of the elements holding one; up to as many as a project holds, and as many values
    // as `MAX_VALUES`.
    // The project's information: its phase is its status, its building's name and address are its own; what BIMCraft wrote
    // in its set, all of it as it was typed. Its element stands for the project, so the project's parameters come in on it.
    if let Some(pid) = named(&["IFCPROJECT"]).first().copied() {
        let has_sets = |pid: u64| {
            named(&["IFCRELDEFINESBYPROPERTIES"]).into_iter().filter_map(e).any(|rel| {
                refs(rel.args.get(4)).contains(&pid)
                    && reference(rel.args.get(5)).and_then(e).is_some_and(|x| text(x.args.get(2)) == Some(crate::ifc::PARAMETERS))
            })
        };
        let mut info = crate::project_info::ProjectInfo::default();
        let one_line = |t: &str| clip(&t.split_whitespace().collect::<Vec<_>>().join(" "));
        if let Some(phase) = e(pid).and_then(|p| text(p.args.get(6))) {
            info.status = one_line(phase);
        }
        let title = m.name.clone();
        if let Some(b) = named(&["IFCBUILDING"]).into_iter().filter_map(e).next() {
            if let Some(n) = text(b.args.get(2)).filter(|n| clip(n) != title) {
                info.building = one_line(n);
            }
            if let Some(a) = reference(b.args.get(11)).and_then(e).filter(|a| a.name == "IFCPOSTALADDRESS") {
                let mut lines: Vec<String> = list(a.args.get(4)).iter().filter_map(|l| text(Some(l))).map(str::to_string).collect();
                let town = [text(a.args.get(8)), text(a.args.get(6))].into_iter().flatten().collect::<Vec<_>>().join(" ");
                lines.extend(Some(town).filter(|t| !t.is_empty()));
                lines.extend([text(a.args.get(7)), text(a.args.get(9))].into_iter().flatten().map(str::to_string));
                info.address = lines.join("\n").chars().take(crate::project_info::MAX_ADDRESS).collect();
            }
        }
        for rel in named(&["IFCRELDEFINESBYPROPERTIES"]).into_iter().filter_map(e).filter(|rel| refs(rel.args.get(4)).contains(&pid)) {
            let Some(set) = reference(rel.args.get(5))
                .and_then(e)
                .filter(|x| x.name == "IFCPROPERTYSET" && text(x.args.get(2)) == Some(crate::ifc::PROJECT_INFO))
            else {
                continue;
            };
            for prop in refs(set.args.get(4)).into_iter().filter_map(e).filter(|x| x.name == "IFCPROPERTYSINGLEVALUE") {
                let (Some(name), Some(v)) = (text(prop.args.first()), text(prop.args.get(2))) else { continue };
                let Some((key, _)) = crate::project_info::FIELDS.iter().find(|(_, label)| *label == name) else { continue };
                let v = if *key == "address" { v.chars().take(crate::project_info::MAX_ADDRESS).collect() } else { one_line(v) };
                if let Some(slot) = info.get_mut(key) {
                    *slot = v;
                }
            }
        }
        if info != crate::project_info::ProjectInfo::default() || has_sets(pid) {
            let id = m.insert(Element::ProjectInfo(info));
            elements_from.entry(pid).or_default().push(id);
        }
    }
    let (mut over, mut clash, mut values) = (BTreeSet::new(), BTreeSet::new(), 0);
    // The set each parameter's values came in, by category (none: the project's own): a category's values of a name come in
    // one set, the first; the others' are left out, said in `elsewhere`.
    let (mut came_in, mut elsewhere) = (HashMap::<(String, String), Option<String>>::new(), BTreeSet::new());
    // Puts `value` as `name` on the elements the products `on` made, as `how` says; false once a project can hold no more values.
    let mut put =
        |m: &mut Model, skipped: &mut Vec<String>, on: &[u64], name: &str, kind: ParameterKind, value: &serde_json::Value, how: &How| {
            for id in on.iter().filter_map(|x| elements_from.get(x)).flatten() {
                let Some(el) = m.elements.get(id) else { continue };
                let cat = el.category();
                // A component's parameter may not be one a family of the project has, whichever family it is: `Model::check` refuses it.
                if cat == "component" && m.families.values().any(|f| f.parameters.iter().any(|p| p.name == name)) {
                    clash.insert(name.to_string());
                    continue;
                }
                // What a type says, its occurrences say unless they say otherwise.
                if how.weak && el.params().is_some_and(|p| p.contains_key(name)) {
                    continue;
                }
                let fits = PARAMETER_CATEGORIES.contains(&cat)
                    && !crate::schedule::own_field(cat, name)
                    && m.parameters.get(name).is_none_or(|p| p.kind == kind && p.classification.as_ref() == how.classification);
                let p = ProjectParameter {
                    kind,
                    categories: vec![cat.to_string()],
                    classification: how.classification.cloned(),
                    ..ProjectParameter::default()
                };
                if !fits || !p.holds(value) {
                    continue;
                }
                let set = how.set.filter(|s| crate::ifc::foreign_set(s) && !crate::ifc::own_property(s, name));
                let first = came_in.entry((name.to_string(), cat.to_string())).or_insert_with(|| set.map(String::from));
                if first.as_deref() != set {
                    elsewhere.insert(format!("{name} of {cat}s in {}", set.unwrap_or(crate::ifc::PARAMETERS)));
                    continue;
                }
                if !m.parameters.contains_key(name) && m.parameters.len() >= MAX_PROJECT_PARAMETERS {
                    over.insert(name.to_string());
                    continue;
                }
                if values >= MAX_VALUES {
                    skipped.push(format!("project parameter values past the {MAX_VALUES} BIMCraft reads"));
                    return false;
                }
                values += 1;
                let p = m.parameters.entry(name.to_string()).or_insert(p);
                if !p.categories.iter().any(|c| c == cat) {
                    p.categories.push(cat.to_string());
                    p.categories.sort();
                }
                if let Some(set) = set {
                    p.sets.insert(cat.to_string(), set.to_string());
                }
                if let Some(params) = m.elements.get_mut(id).and_then(Element::params_mut) {
                    params.insert(name.to_string(), value.clone());
                }
            }
            true
        };
    // Eberick names a beam V1 and a column P1, and BIMCraft names a product by its type (and says so as its object type too).
    // Only what made an element can be marked: those, in the order of their ids, not the whole file.
    let mut makers: Vec<u64> = elements_from.keys().copied().collect();
    makers.sort_unstable();
    for pid in makers {
        budget.check()?;
        let Some(x) = e(pid) else { continue };
        let mark = text(x.args.get(2)).map(clip).filter(|n| {
            !n.is_empty() && text(x.args.get(4)).map(str::trim) != Some(n.as_str()) && l.type_name.get(&pid).is_none_or(|t| t != n)
        });
        let marked =
            elements_from.get(&pid).into_iter().flatten().any(|id| m.elements.get(id).is_some_and(|el| MARKED.contains(&el.category())));
        if let (Some(mark), true) = (mark, marked)
            && !put(&mut m, &mut skipped, &[pid], "Mark", ParameterKind::Text, &json!(mark), &How::default())
        {
            break;
        }
    }
    stage(ui_msg!("Reading properties"), 0);
    // The property sets: each product's own, then those its type object holds (`HasPropertySets`), for its occurrences.
    let mut occurrences: BTreeMap<u64, Vec<u64>> = BTreeMap::new();
    for (&occurrence, &ty) in &l.typed {
        occurrences.entry(ty).or_default().push(occurrence);
    }
    occurrences.values_mut().for_each(|o| o.sort_unstable());
    let own = named(&["IFCRELDEFINESBYPROPERTIES"])
        .into_iter()
        .filter_map(e)
        .filter_map(|rel| Some((reference(rel.args.get(5))?, refs(rel.args.get(4)), false)));
    let held =
        occurrences.iter().filter_map(|(&ty, on)| Some(refs(e(ty)?.args.get(5)).into_iter().map(move |set| (set, on.clone(), true))));
    'sets: for (set, on, weak) in own.chain(held.flatten()) {
        let Some(set) = e(set).filter(|x| x.name == "IFCPROPERTYSET") else { continue };
        // What BIMCraft writes in sets of its own, other than the parameters, it reads into fields.
        let called = text(set.args.get(2)).unwrap_or("");
        let ours = matches!(called, crate::ifc::PARAMETERS | crate::ifc::FAMILY_PARAMETERS);
        if !ours && !crate::ifc::foreign_set(called) {
            continue;
        }
        let how = How {
            set: Some(called).filter(|c| !ours && c.chars().count() <= MAX_TEXT && c.trim() == *c && !c.is_empty()),
            weak,
            ..How::default()
        };
        for prop in refs(set.args.get(4)).into_iter().filter_map(e).filter(|x| x.name == "IFCPROPERTYSINGLEVALUE") {
            let Some(raw) = text(prop.args.first()) else { continue };
            // What a stair is (its risers, its going), which it is made from, and the type of one BIMCraft wrote, which its own
            // set brings: no parameters of it. The rest of a stair's common sets (a fire rating, another program's type) is.
            if crate::ifc::stair_property(called, raw)
                || (called == "Pset_StairCommon" && raw == "Reference" && on.iter().any(|p| stair_own.contains_key(p)))
            {
                continue;
            }
            // A wall's `LoadBearing` is a project parameter. Other IFC common sets use their built-in structural fields.
            let wall_load = called == "Pset_WallCommon" && raw == "LoadBearing";
            let name = if ours { Some(raw.to_string()).filter(|n| crate::family::nameable(n)) } else { parameter_name(raw) };
            let Some(name) = name.filter(|n| ours || n != "LoadBearing" || wall_load) else { continue };
            let (kind, value) = match prop.args.get(2) {
                Some(V::Typed(t, v)) => match (t.as_str(), &**v) {
                    ("IFCTEXT", V::Str(s)) if called == crate::ifc::FAMILY_PARAMETERS => {
                        (ParameterKind::Text, json!(s.chars().take(MAX_TEXT).collect::<String>()))
                    }
                    ("IFCTEXT" | "IFCLABEL" | "IFCIDENTIFIER", V::Str(s)) => (ParameterKind::Text, json!(clip(s))),
                    ("IFCBOOLEAN" | "IFCLOGICAL", V::Enum(b)) if b == "T" || b == "F" => (ParameterKind::YesNo, json!(b == "T")),
                    ("IFCLENGTHMEASURE" | "IFCPOSITIVELENGTHMEASURE", v) => match real(Some(v)) {
                        Some(x) => (ParameterKind::Length, json!((x * mm * 1e6).round() / 1e6)),
                        None => continue,
                    },
                    // What BIMCraft writes has its units fixed: m², m³ and radians.
                    ("IFCINTEGER", v) if ours => match real(Some(v)) {
                        Some(x) => (ParameterKind::Integer, json!(x)),
                        None => continue,
                    },
                    ("IFCAREAMEASURE", v) if ours => match real(Some(v)) {
                        Some(x) => (ParameterKind::Area, json!(x)),
                        None => continue,
                    },
                    ("IFCVOLUMEMEASURE", v) if ours => match real(Some(v)) {
                        Some(x) => (ParameterKind::Volume, json!(x)),
                        None => continue,
                    },
                    ("IFCPLANEANGLEMEASURE", v) if ours => match real(Some(v)) {
                        Some(x) => (ParameterKind::Angle, json!((x.to_degrees() * 1e6).round() / 1e6)),
                        None => continue,
                    },
                    ("IFCREAL" | "IFCINTEGER" | "IFCNUMERICMEASURE" | "IFCCOUNTMEASURE", v) => match real(Some(v)) {
                        Some(x) => (ParameterKind::Number, json!(x)),
                        None => continue,
                    },
                    _ => continue,
                },
                _ => continue,
            };
            if wall_load && kind != ParameterKind::YesNo {
                continue;
            }
            // A property renamed to be a parameter's name goes back out by that name: it keeps a set only by its own.
            let how = How { set: how.set.filter(|_| name == raw), ..how };
            if !put(&mut m, &mut skipped, &on, &name, kind, &value, &how) {
                break 'sets;
            }
        }
    }
    // Classification references: each system's codes, a text parameter of it, named for the system. A reference within a
    // reference is of the system at the top; a type's, its occurrences' unless they have their own.
    let mut systems: BTreeMap<u64, Option<Classification>> = BTreeMap::new();
    // The parameters of systems the classification tables know, by their number's name: their title's, and whose value the
    // table makes it (Uniclass's Systems are a type's), which they are made once the types have their GUIDs.
    let mut known: BTreeMap<String, (Option<String>, crate::model::Scope)> = BTreeMap::new();
    'classified: for rel in named(&["IFCRELASSOCIATESCLASSIFICATION"]).into_iter().filter_map(e) {
        let Some(item) = reference(rel.args.get(5)).and_then(e).filter(|x| x.name == "IFCCLASSIFICATIONREFERENCE") else { continue };
        // IFC4's `Identification`, IFC2x3's `ItemReference`; else its name.
        let Some(code) = text(item.args.get(1)).or_else(|| text(item.args.get(2))).map(clip).filter(|c| !c.trim().is_empty()) else {
            continue;
        };
        // Its `ReferencedSource`, up to the system.
        let (mut at, mut system) = (item, None);
        for _ in 0..MAX_DEPTH {
            let Some(up) = reference(at.args.get(3)) else { break };
            match e(up) {
                Some(x) if x.name == "IFCCLASSIFICATION" => {
                    system = Some((up, x));
                    break;
                }
                Some(x) if x.name == "IFCCLASSIFICATIONREFERENCE" => at = x,
                _ => break,
            }
        }
        let Some((sid, system)) = system else { continue };
        let c = systems.entry(sid).or_insert_with(|| {
            let said = |i: usize| text(system.args.get(i)).map(str::trim).filter(|n| !n.is_empty() && n.chars().count() <= MAX_TEXT);
            Some(Classification { system: said(3)?.to_string(), edition: said(1).map(String::from) })
        });
        let Some(c) = c.clone() else { continue };
        // A system the classification tables know comes in as the parameters its tables fill (`Uniclass Ss Number`, and its
        // title beside it when the reference has one); another's as the parameter named for it. Either is of its system, so it
        // goes out again as the references it came in as.
        let (name, title) = if crate::classification::known_system(&c.system).is_some() {
            let (number, title) = crate::classification::imported_parameters(&c.system, &code);
            let said = text(item.args.get(1)).and(text(item.args.get(2))).map(clip).filter(|t| !t.trim().is_empty());
            let (number, title) = (parameter_name(&number), parameter_name(&title));
            if let Some(n) = &number {
                let scope = crate::classification::imported_scope(&c.system, &code);
                known.entry(n.clone()).or_insert((title.clone(), scope));
            }
            (number, title.zip(said))
        } else {
            (parameter_name(&c.system), None)
        };
        let Some(name) = name else { continue };
        // A type's code is its occurrences', unless they have their own: the associations with the occurrences first.
        let related = refs(rel.args.get(4));
        let (types, products): (Vec<u64>, Vec<u64>) = related.into_iter().partition(|x| occurrences.contains_key(x));
        let on_types: Vec<u64> = types.iter().filter_map(|t| occurrences.get(t)).flatten().copied().collect();
        for (on, weak) in [(products, false), (on_types, true)] {
            let how = How { classification: Some(&c), weak, ..How::default() };
            if !on.is_empty() && !put(&mut m, &mut skipped, &on, &name, ParameterKind::Text, &json!(code), &how) {
                break 'classified;
            }
            let how = How { weak, ..How::default() };
            if let (false, Some((title, said))) = (on.is_empty(), &title)
                && !put(&mut m, &mut skipped, &on, title, ParameterKind::Text, &json!(said), &how)
            {
                break 'classified;
            }
        }
    }

    if !over.is_empty() {
        skipped.push(format!("{} project parameters: past the {MAX_PROJECT_PARAMETERS} a project holds", over.len()));
    }
    if !elsewhere.is_empty() {
        let names: Vec<&str> = elsewhere.iter().map(String::as_str).collect();
        skipped.push(format!("{}: their values of that name came in another set first", names.join(", ")));
    }
    if !clash.is_empty() {
        let names: Vec<&str> = clash.iter().map(String::as_str).collect();
        skipped.push(format!(
            "{} on components: a family of the project has a parameter of that name, so it is not a project parameter too",
            names.join(", ")
        ));
    }

    // The project's phases, and what it changed of its phase filters, overrides and design option sets, from the
    // property set on the project; then each element's phase and design option, from its own. What the project
    // can't have is left out with the rule, and the element stays.
    let phased: Vec<(Vec<u64>, BTreeMap<&str, &Entity>)> = named(&["IFCRELDEFINESBYPROPERTIES"])
        .into_iter()
        .filter_map(e)
        .filter_map(|rel| {
            let set = reference(rel.args.get(5))
                .and_then(e)
                .filter(|x| x.name == "IFCPROPERTYSET" && text(x.args.get(2)) == Some(crate::ifc::PHASING))?;
            let props = refs(set.args.get(4)).into_iter().filter_map(e).filter_map(|p| Some((text(p.args.first())?, p))).collect();
            Some((refs(rel.args.get(4)), props))
        })
        .collect();
    let project_id = named(&["IFCPROJECT"]).first().copied();
    for (_, props) in phased.iter().filter(|(on, _)| project_id.is_some_and(|p| on.contains(&p))) {
        let mut note = |what: &str, taken: Result<(), String>| {
            if let Err(why) = taken {
                skipped.push(format!("the project's {what}: {why}"));
            }
        };
        if let Some(p) = props.get("Phases") {
            let names = list(p.args.get(2)).iter().map(|v| text(Some(v)).map(String::from)).collect::<Option<Vec<_>>>();
            note("phases", names.ok_or_else(|| "it isn't a list of names".to_string()).and_then(|n| adopt(&mut m, |m| &mut m.phases, n)));
        }
        if let Some(p) = props.get("Phase Filters") {
            note("phase filters", read_json(p).and_then(|f| adopt(&mut m, |m| &mut m.phase_filters, f)));
        }
        if let Some(p) = props.get("Phase Overrides") {
            note("phase overrides", read_json(p).and_then(|o| adopt(&mut m, |m| &mut m.phase_overrides, o)));
        }
        if let Some(p) = props.get("Design Option Sets") {
            note("design option sets", read_json(p).and_then(|s| adopt(&mut m, |m| &mut m.option_sets, s)));
        }
    }
    let (mut unknown, mut touched) = (0, Vec::new());
    for (on, props) in &phased {
        // An implied `Phase Created` is the first phase's name, said for another tool: the element holds none.
        let value = |name: &str| {
            let p = props.get(name).filter(|p| p.name == "IFCPROPERTYSINGLEVALUE")?;
            let implied = name == phasing::CREATED && text(p.args.get(1)) == Some(crate::ifc::IMPLIED);
            text(p.args.get(2)).filter(|_| !implied)
        };
        let values = [phasing::CREATED, phasing::DEMOLISHED, phasing::OPTION].map(|k| (k, value(k)));
        for id in on.iter().filter_map(|x| elements_from.get(x)).flatten() {
            for (key, v) in values.iter().filter_map(|(k, v)| Some((*k, (*v)?))) {
                if m.elements.get(id).and_then(Element::params).is_none() {
                    continue;
                }
                let known = if key == phasing::OPTION { phasing::option_exists(&m, v) } else { phasing::index(&m, v).is_some() };
                match m.elements.get_mut(id).and_then(Element::params_mut) {
                    Some(params) if known => {
                        params.insert(key.into(), json!(v));
                        touched.push(*id);
                    }
                    _ => unknown += 1,
                }
            }
        }
    }
    // Once all are in, since a door's phase is its wall's unless it says: nothing is taken down before it was made.
    touched.sort_unstable();
    touched.dedup();
    let mut early = 0;
    for id in touched {
        if m.elements.get(id).is_some_and(|x| phasing::check_order(&m, "", x).is_err()) {
            if let Some(params) = m.elements.get_mut(id).and_then(Element::params_mut) {
                params.remove(phasing::DEMOLISHED);
            }
            early += 1;
        }
    }
    if unknown > 0 {
        skipped.push(format!("{unknown} phase or design option values: not ones the project has"));
    }
    if early > 0 {
        skipped.push(format!("{early} Phase Demolished values: before the phase the element is made in"));
    }

    // An explicit occurrence cut belongs only to its IfcRelVoidsElement host. The IFC opening
    // carries the tool shapes, even when its original void-only family has no visible IFC product.
    // Keep those static shapes as one placed cutting tool; an ordinary shaft still spans storeys.
    let mut reported_aggregates = BTreeSet::new();
    let mut family_names: BTreeSet<String> = m.families.keys().cloned().collect();
    for id in named(&["IFCOPENINGELEMENT", "IFCOPENINGSTANDARDCASE"]) {
        let Some(opening) = e(id).filter(|o| text(o.args.get(4)) == Some(crate::ifc::PROJECT_VOID)) else { continue };
        let Some(&target) = l.host.get(&id) else {
            leave(&mut skipped, &mut seen, id, "the explicit opening has no related product to cut");
            continue;
        };
        let Some(&host) = origin.get(&target).filter(|host| m.elements.get(**host).and_then(Element::void_cuts).is_some()) else {
            leave(&mut skipped, &mut seen, id, &format!("the explicit opening's target {} has no supported native solid", who(target)));
            continue;
        };
        let frame = r.frame(opening);
        let at = r.flat(frame.o);
        let level = level_for(id, frame.o[2]);
        let forms: Vec<Form> = r
            .body_items(opening)
            .into_iter()
            .map(|(_, faces)| {
                let mesh = faces.iter().flat_map(|face| triangles(face)).map(|t| t.map(|p| sub(frame.at(p), frame.o))).collect();
                Form { mesh: Arc::new(mesh), void: true, ..Form::default() }
            })
            .collect();
        let family = Family {
            forms,
            cut_with_voids_when_loaded: true,
            types: BTreeMap::from([("Opening".into(), BTreeMap::new())]),
            ..Family::default()
        };
        if family.forms.is_empty() || family.forms.iter().any(|f| crate::project_geometry::occupied(&f.mesh).is_none()) {
            leave(&mut skipped, &mut seen, id, "the explicit opening has no complete closed cutting shape");
            continue;
        }
        if let Err(why) = family.check(&|_| true) {
            leave(&mut skipped, &mut seen, id, &why);
            continue;
        }
        let name = fresh(&mut family_names, &format!("Opening {id}"));
        m.families.insert(name.clone(), family);
        let by = m.insert(Element::Component(Component {
            adaptive: None,
            family: name,
            type_name: "Opening".into(),
            level,
            at,
            offset: frame.o[2] - elevation(level),
            angle: 0.0,
            mirrored: false,
            tilt: None,
            params: BTreeMap::new(),
            host: None,
            panel: None,
            void_cuts: Vec::new(),
            top_level: None,
            top_offset: 0.0,
            face_paint: Vec::new(),
            fitting: None,
            in_box: None,
        }));
        if let Some(cuts) = m.elements.get_mut(host).and_then(Element::void_cuts_mut) {
            cuts.push(Guid::of_id(by));
        }
        if let Some(&whole) = l.whole.get(&target)
            && e(whole).is_some_and(|p| !SPATIAL.contains(&p.name.as_str()))
            && reported_aggregates.insert(whole)
        {
            skipped.push(format!("{}: aggregate-level Cut Geometry cannot be restored as one editable relationship; the imported material-owning products retain their explicit openings", who(whole)));
        }
        origin.insert(id, by);
        from.insert(by, who(id));
        seen.insert(id);
    }

    // The materials the layers are made of, in the library, shaded as the file shades them.
    m.adopt_materials();
    for (name, (colour, clear)) in material_colours(&r, &named(&["IFCSURFACESTYLE", "IFCMATERIALDEFINITIONREPRESENTATION"])) {
        if let Some(x) = m.materials.get_mut(&name) {
            x.color = colour;
            x.transparency = clear;
        }
    }
    for (name, props) in material_properties(&r, &named(&["IFCMATERIALPROPERTIES"])) {
        if let Some(x) = m.materials.get_mut(&name) {
            if let Some(d) = props.density {
                x.density = d;
            }
            if let Some(ma) = props.mass_per_m2 {
                x.mass_per_m2 = ma;
            }
            if let Some(g) = props.grade {
                x.grade = Some(g);
            }
        }
    }
    // Where it lies on a map, where the file says and the project can keep it.
    if let Some(g) = georeference(&r, &named(&["IFCMAPCONVERSION", "IFCMAPCONVERSIONSCALED", "IFCGEOMETRICREPRESENTATIONCONTEXT"])) {
        match g.check() {
            Ok(()) => m.set_site(g),
            Err(why) => skipped.push(format!("its map conversion: {why}; the project has no georeference")),
        }
    }
    // And those named for a colour, in it.
    for look in looks.items.values().chain(looks.maps.values().flat_map(|(c, _)| c)) {
        if let Look::Colour(colour, clear) = look
            && let Some(x) = m.materials.get_mut(&look.material())
        {
            x.color = *colour;
            x.transparency = *clear;
        }
    }
    // Each element's GUID is the GlobalId of what it was made of, where that's one; what points at an element points at it.
    let mut globals: HashMap<Id, u128> =
        origin.iter().filter_map(|(step, id)| Some((*id, crate::ifc::expand(text(e(*step)?.args.first())?)?))).collect();
    globals.extend(plot_guids);
    // The rest, GUIDs the file makes: the same file reads the same every time.
    for id in m.elements.keys() {
        globals.entry(*id).or_insert_with(|| Guid::seeded(seed, *id).as_u128());
    }
    m.elements = m.elements.regiven(&globals);
    m.resolve();
    // Ports (`routing::exchange`, WP14): what each product nests, in order, and the pairs the file joins. A fitting's are its
    // `fitting.joins`, each the run its port's partner is of; its family, where it has no connectors, takes one at each port of
    // its first fitting, so the routing graph sees it. Every fitting read is one placed by hand (`auto` false): the solver
    // leaves it and its joints alone.
    {
        use crate::routing::exchange::{MAX_PORTS, flow_of_ifc};
        let mut ports_of: HashMap<u64, Vec<u64>> = HashMap::new();
        let mut owner_of: HashMap<u64, u64> = HashMap::new();
        let mut add_port = |product: u64, port: u64, owner_of: &mut HashMap<u64, u64>| {
            if owner_of.len() < MAX_PORTS && e(port).is_some_and(|q| q.name == "IFCDISTRIBUTIONPORT") && !owner_of.contains_key(&port) {
                owner_of.insert(port, product);
                ports_of.entry(product).or_default().push(port);
            }
        };
        for rel in named(&["IFCRELNESTS"]) {
            let Some(x) = e(rel) else { continue };
            let Some(product) = reference(x.args.get(4)) else { continue };
            for port in refs(x.args.get(5)) {
                add_port(product, port, &mut owner_of);
            }
        }
        // IFC2x3's way, and IFC4's for a port added later (a hole drilled in a tank): the port, then its element.
        for rel in named(&["IFCRELCONNECTSPORTTOELEMENT"]) {
            let Some(x) = e(rel) else { continue };
            if let (Some(port), Some(product)) = (reference(x.args.get(4)), reference(x.args.get(5))) {
                add_port(product, port, &mut owner_of);
            }
        }
        let mut partner: HashMap<u64, u64> = HashMap::new();
        for rel in named(&["IFCRELCONNECTSPORTS"]) {
            let Some(x) = e(rel) else { continue };
            if let (Some(a), Some(b)) = (reference(x.args.get(4)), reference(x.args.get(5))) {
                partner.entry(a).or_insert(b);
                partner.entry(b).or_insert(a);
            }
        }
        let run_of = |port: u64| -> Option<Id> {
            let owner = owner_of.get(partner.get(&port)?)?;
            let run = |id: &Id| crate::routing::preference::routed(m.elements.get(*id)?).map(|_| *id);
            // Of a bent run's straights, the one with an end nearest the port.
            let at = r.frame(e(port)?).o;
            let far = |id: &Id| {
                m.elements.get(*id).and_then(|x| m.run_geom(x)).map_or(f64::INFINITY, |g| {
                    let [a, b] = [g.a, g.b].map(|q| sub(q, at)).map(|d| dot(d, d));
                    a.min(b)
                })
            };
            match elements_from.get(owner).map(Vec::as_slice) {
                Some(made @ [_, _, ..]) => made.iter().filter_map(run).min_by(|a, b| far(a).total_cmp(&far(b))),
                _ => run(origin.get(owner)?),
            }
        };
        // Each fitting read: its runs, and its ports where they stand (place, way out, flow, and the section of the run
        // it meets: round, width, depth).
        type At = (P3, P3, crate::family::Flow, Option<(bool, f64, f64)>);
        let mut fitted: Vec<(Id, Vec<Option<Guid>>, Vec<At>)> = Vec::new();
        let mut products: Vec<(&u64, &Id)> = origin.iter().collect();
        products.sort();
        for (product, id) in products {
            let Some(Element::Component(c)) = m.elements.get(*id) else { continue };
            if m.families.get(&c.family).and_then(|f| f.category.fitting_of()).is_none() {
                continue;
            }
            let ports = ports_of.get(product).cloned().unwrap_or_default();
            let runs: Vec<Option<Id>> = ports.iter().map(|p| run_of(*p)).collect();
            let joins = runs.iter().map(|r| r.map(|id| m.guid(id))).collect();
            let at = ports
                .iter()
                .zip(&runs)
                .filter_map(|(p, run)| Some((e(*p)?, run)))
                .map(|(q, run)| {
                    let f = r.frame(q);
                    let section = run.and_then(|id| m.run_geom(m.elements.get(id)?)).map(|g| (g.round, g.width, g.depth));
                    (f.o, unit(f.z), flow_of_ifc(enumeration(q.args.get(7)).unwrap_or("")), section)
                })
                .collect();
            fitted.push((*id, joins, at));
        }
        for (id, joins, at) in fitted {
            let Some(Element::Component(c)) = m.elements.get(id) else { continue };
            let (family, placed) = (c.family.clone(), m.component_placement(c));
            let mirrored = c.mirrored;
            let carrier = m.families.get(&family).and_then(|f| f.category.fitting_of());
            let Some(f) = m.families.get(&family) else { continue };
            // Its family's connectors, where it has none yet: at this fitting's ports, in the family's axes.
            if f.connectors.is_empty()
                && !at.is_empty()
                && at.iter().all(|(p, d, _, section)| section.is_some() && p.iter().chain(d).all(|x| x.is_finite()))
                && let Some(carrier) = carrier
            {
                let kind = match carrier {
                    crate::routing::Carrier::Pipe => "pipe",
                    crate::routing::Carrier::Duct => "duct",
                    crate::routing::Carrier::CableTray => "tray",
                    crate::routing::Carrier::Conduit => "conduit",
                };
                let flip = |p: P3| [p[0], if mirrored { -p[1] } else { p[1] }, p[2]];
                let local = |d: P3| placed.axes.map(|a| dot(d, a));
                let connectors: Vec<crate::family::Connector> = at
                    .iter()
                    .filter_map(|(p, d, flow, section)| {
                        let (p, d) = (flip(placed.local(*p)), flip(local(*d)));
                        let (round, width, depth) = (*section)?;
                        let mut c = json!({
                            "kind": kind,
                            "at": p.map(|x| (x * 1000.0).round() / 1000.0),
                            "direction": d.map(|x| (x * 1e9).round() / 1e9),
                            "flow": flow,
                        });
                        // Sized as the run it meets: a round one's diameter, a rectangular duct's or tray's width and depth.
                        match (round, carrier) {
                            (true, _) => c["size"] = json!(width),
                            (false, crate::routing::Carrier::Duct | crate::routing::Carrier::CableTray) => {
                                c["shape"] = json!("rect");
                                c["width"] = json!(width);
                                c["depth"] = json!(depth);
                            }
                            (false, _) => c["size"] = json!(width),
                        }
                        serde_json::from_value(c).ok()
                    })
                    .collect();
                if connectors.len() == at.len() {
                    let mut f = f.clone();
                    f.connectors = connectors;
                    m.families.insert(family.clone(), f);
                }
            }
            let n = m.families.get(&family).map_or(0, |f| f.connectors.len());
            let joins = if joins.len() == n { joins } else { vec![None; n] };
            if let Some(Element::Component(c)) = m.elements.get_mut(id) {
                c.fitting = Some(crate::routing::FittingOf { joins, auto: false, kept_type: false });
            }
        }
    }
    // The project's, its site's and its building's GlobalIds, where they are ones, so the export writes them back: the first
    // of each in the file, as the project's name and units are its first project's (a project writes one site and one
    // building). One an element already took, as a file that gives two things one GlobalId may, the export makes its own.
    let taken: HashSet<Guid> = m.elements.with_guids().map(|(_, g, _)| g).collect();
    let global_of = |class: &str| {
        let first = named(&[class]).first().copied()?;
        let g = crate::ifc::expand(text(e(first)?.args.first())?).map(Guid::from_u128)?;
        Some(g).filter(|g| g.pending().is_none() && !taken.contains(g))
    };
    m.spatial_guids =
        crate::ifc::SpatialGuids { project: global_of("IFCPROJECT"), site: global_of("IFCSITE"), building: global_of("IFCBUILDING") };
    // The library's GUIDs too, the file makes: the same file reads the same every time.
    m.library = crate::library::Library::default();
    m.forget_parts();
    m.sync_library_with(&mut |_, kind, name| {
        // A known system's parameters are its own, with the GUIDs its tables give them in every project.
        let of_system = |n: &str| known.iter().any(|(number, (title, _))| number == n || title.as_deref() == Some(n));
        if kind == Some(&Kind::Parameter) && of_system(name) {
            return crate::classification::parameter_guid(name);
        }
        let n = format!("{}/{name}", kind.map_or_else(|| "part".to_string(), Kind::to_string))
            .bytes()
            .fold(0xCBF2_9CE4_8422_2325_u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01B3));
        Guid::seeded(seed, n)
    });
    // A table that classifies types: its codes, read on the elements, are their types' now that the types have GUIDs.
    for (number, (title, _)) in known.iter().filter(|(_, (_, scope))| *scope == crate::model::Scope::Type) {
        skipped.extend(crate::classification::onto_types(&mut m, number, title.as_deref()));
    }
    stage(ui_msg!("Checking the model"), 0);
    // What breaks a rule is left out, with the rule; a wall takes its doors and windows along. What an element breaks of its own
    // rules is found for every element at once (`Model::element_errors`) and all of it left out together; then what is wrong
    // between them, one thing at a time, as `Model::check` says it. Checking the whole model again for each element left out
    // took the 324 doors a tower's walls don't fit (of 97,000 elements) nearly three minutes.
    let mut openings_of: HashMap<Guid, Vec<Id>> = HashMap::new();
    for (k, x) in m.elements.iter() {
        if let Element::Door(o) | Element::Window(o) = x {
            openings_of.entry(o.host).or_default().push(*k);
        }
    }
    let leave_out = |m: &mut Model, skipped: &mut Vec<String>, id: Id, error: &str| {
        let why = error.split_once(": ").map_or(error, |(_, why)| why);
        // A door or a window whose sill is at or over its wall's top (one only rising past the top comes in, as Revit lets
        // it): said with the file's wall, not BIMCraft's id for it, and its height there.
        let why = match m.elements.get(id) {
            Some(e @ (Element::Door(o) | Element::Window(o))) if why.starts_with("sill ") && why.contains(" top ") => {
                match (m.wall(o.host), m.opening_dims(e)) {
                    (Some(w), Ok(t)) => {
                        let along = [o.offset - t.width / 2.0, o.offset, o.offset + t.width / 2.0];
                        let top = along.map(|s| crate::walls::top_at(m, w, s)).into_iter().fold(f64::INFINITY, f64::min);
                        let wall = m.elements.id(o.host).and_then(|k| from.get(&k)).cloned().unwrap_or_default();
                        format!(
                            "sill {} is at or over the top of its wall {wall}, {} mm high there, so nothing of it is in the wall",
                            num(o.sill),
                            num(top - m.own_base(w))
                        )
                    }
                    _ => why.to_string(),
                }
            }
            _ => why.to_string(),
        };
        skipped.push(format!("{}: {why}", from.get(&id).cloned().unwrap_or_default()));
        let gone = m.guid(id);
        m.elements.remove(id);
        for h in openings_of.get(&gone).into_iter().flatten().copied() {
            if m.elements.remove(h).is_some() {
                skipped.push(format!("{}: its wall was left out", from.get(&h).cloned().unwrap_or_default()));
            }
        }
    };
    for (id, error) in m.element_errors() {
        if m.elements.get(id).is_some() && culprit(&error) == Some(id) && from.contains_key(&id) {
            leave_out(&mut m, &mut skipped, id, &error);
        }
    }
    for _ in 0..=m.elements.len() {
        let Err(error) = m.check() else { break };
        let id = culprit(&error).filter(|id| from.contains_key(id)).ok_or_else(|| error.clone())?;
        leave_out(&mut m, &mut skipped, id, &error);
    }
    m.check()?;

    // The rest of what's in the building, by kind: an assembly whose parts came in, what has no body BIMCraft can read, and
    // what it has no element for.
    let mut left: BTreeMap<(&str, u8, Option<&str>), usize> = BTreeMap::new();
    let held = wholes_of(&mut elements_from.keys().copied());
    for id in l.within.keys().filter(|id| !seen.contains(id)) {
        if let Some(x) = e(*id) {
            let why = if held.contains(id) {
                0
            } else if !NOT_GENERIC.contains(&x.name.as_str()) && !x.name.starts_with("IFCSTRUCTURAL") && r.body_items(x).is_empty() {
                1
            } else {
                2
            };
            let because = if why == 1 { r.unread(x) } else { None };
            *left.entry((x.name.as_str(), why, because)).or_default() += 1;
        }
    }
    skipped.extend(left.into_iter().map(|((name, why, because), n)| {
        let why = match (why, n == 1) {
            (0, true) => "its parts came in; BIMCraft has no element for the whole",
            (0, false) => "their parts came in; BIMCraft has no element for the wholes",
            (1, true) => NO_BODY,
            (1, false) => "they have no body BIMCraft can read",
            (_, true) => "BIMCraft has no element for it",
            (_, false) => "BIMCraft has no element for them",
        };
        match because {
            Some(because) => format!("{n} {name}: {why}: {because}"),
            None => format!("{n} {name}: {why}"),
        }
    }));
    // What came in without part of its body, and why.
    let mut came: Vec<u64> = elements_from.keys().copied().collect();
    came.sort_unstable();
    for id in came {
        if let Some(because) = e(id).and_then(|x| r.unread(x)) {
            skipped.push(match because {
                shapes::UNCUT => format!("{}: {because}", who(id)),
                _ => format!("{}: part of its body was left out, {because}", who(id)),
            });
        }
    }
    let moved = (r.shift != P2(0.0, 0.0)).then_some(r.shift * -1.0);
    Ok(Imported { model: m, schema: file.schema.clone(), skipped, moved })
}

/// A sloped ceiling as `ceiling_from` reads it: its underside's outline in the file's coordinates and the holes in it, the
/// slope of each edge, how far over its sloped edges it goes level, if it does, and its thickness.
struct CeilingRead {
    region: geom::Region,
    slopes: Vec<f64>,
    flat: Option<f64>,
    t: f64,
}

/// The faces of `faces` turned down, but for a mesh's slivers, each with its plane.
fn undersides(faces: &[Vec<P3>]) -> Vec<(&Vec<P3>, Plane)> {
    faces.iter().filter(|f| f.len() >= 3 && normal(f)[2] < -0.01 && area3(f) > 1.0).filter_map(|f| Some((f, Plane::of(f)?))).collect()
}

/// Whether `ring` is all of what `faces` cover in plan, to one part in a hundred, the holes in them aside.
fn covers(faces: &[Vec<P3>], ring: &[P2]) -> bool {
    let plan = |f: &[P3]| geom::area(&f.iter().map(|p| P2(p[0], p[1])).collect::<Vec<P2>>()).abs();
    geom::area(ring).abs() >= 0.99 * undersides(faces).iter().map(|(f, _)| plan(f)).sum::<f64>()
}

/// The ceiling whose underside `faces` have, when any of it slopes: each edge of its outline that lies along its lowest, and
/// from which the underside rises square to it, slopes; the rest stand upright. Worked out again as `Model::ceiling_shape`
/// does, its underside must be the file's, or it isn't one BIMCraft draws.
fn ceiling_from(m: &Model, faces: &[Vec<P3>]) -> Option<Result<CeilingRead, &'static str>> {
    const OTHER: &str = "its slopes don't make a ceiling BIMCraft draws: each rising square to an edge at its lowest";
    let under = undersides(faces);
    let &(main, along) = under.iter().filter(|(_, p)| p.g.length() > 0.02).max_by(|a, b| area3(a.0).total_cmp(&area3(b.0)))?;
    let read = || {
        let low = under.iter().flat_map(|(f, _)| f.iter().map(|p| p[2])).fold(f64::INFINITY, f64::min);
        // Its thickness: square to its largest slope, up to the top parallel to it.
        let n = normal(main);
        let bottom = dot(n, main.first().copied()?);
        let t = faces
            .iter()
            .filter(|f| f.len() >= 3 && dot(normal(f), n) < -0.999)
            .filter_map(|f| Some((bottom - dot(n, f.first().copied()?)).abs()))
            .filter(|t| *t > 0.1)
            .fold(f64::INFINITY, f64::min);
        let mut rings: Vec<Vec<P2>> =
            loops(under.iter().map(|(f, _)| *f)).into_iter().map(|l| geom::corners(&l)).filter(|l| l.len() >= 3).collect();
        rings.sort_by(|a, b| geom::area(b).abs().total_cmp(&geom::area(a).abs()));
        let mut rings = rings.into_iter();
        let mut outer = rings.next()?;
        if geom::area(&outer) < 0.0 {
            outer.reverse();
        }
        let holes: Vec<Vec<P2>> = rings.filter(|h| h.iter().all(|p| geom::contains(&outer, *p))).collect();
        let touches = |f: &[P3], q: P2| {
            let ring: Vec<P2> = f.iter().map(|p| P2(p[0], p[1])).collect();
            geom::contains(&ring, q) || geom::ring_edges(&ring).any(|(a, b)| geom::dist_to_segment(q, a, b) < 1.0)
        };
        let slopes: Vec<f64> = geom::ring_edges(&outer)
            .map(|(a, b)| {
                let (middle, inward) = ((a + b) * 0.5, (b - a).unit().perp());
                under
                    .iter()
                    .filter(|(f, p)| touches(f, middle) && p.at(a) <= low + 1.0 && p.at(b) <= low + 1.0)
                    .map(|(_, p)| p.g.dot(inward))
                    .filter(|tan| *tan > 0.001)
                    .fold(0.0, f64::max)
            })
            .map(|tan| (tan.atan().to_degrees() * 1e4).round() / 1e4)
            .collect();
        let flat = under
            .iter()
            .filter(|(_, p)| p.g.length() < 1e-4)
            .map(|(f, p)| p.at(f.first().map_or(P2(0.0, 0.0), |q| P2(q[0], q[1]))) - low)
            .filter(|rise| *rise > 1.0)
            .reduce(f64::max);
        let made = Ceiling {
            imported: None,
            params: Default::default(),
            sketch: Vec::new(),
            type_name: String::new(),
            level: Default::default(),
            boundary: outer.clone(),
            openings: Vec::new(),
            offset: 0.0,
            slopes: slopes.clone(),
            flat_at: flat,
            pattern_origin: None,
            pattern_angle: 0.0,
            pattern_lock: None,
            joined_by: Vec::new(),
            void_cuts: Vec::new(),
            compositions: Vec::new(),
        };
        let shape = m.ceiling_shape(&made).ok()??;
        // Every corner of every underside lies on the one worked out, and on nothing past it.
        let fits = |p: &P3| {
            let q = P2(p[0], p[1]);
            let near = |ring: &[P2]| geom::contains(ring, q) || geom::ring_edges(ring).any(|(a, b)| geom::dist_to_segment(q, a, b) < 1.0);
            shape.under.iter().any(|(ring, plane)| near(ring) && (plane.at(q) - (p[2] - low)).abs() < 1.0 + plane.g.length())
        };
        let rise = under.iter().flat_map(|(f, _)| f.iter().map(|p| p[2] - low)).fold(0.0, f64::max);
        let whole = under.iter().all(|(f, _)| f.iter().all(fits)) && (shape.rise - rise).abs() < 2.0 && along.g.length() <= 10.0;
        (whole && t.is_finite()).then_some(CeilingRead { region: geom::Region { outer, holes }, slopes, flat, t })
    };
    Some(read().ok_or(OTHER))
}

/// A roof as `roof_from` reads it: over its footprint, round its courtyards, less its openings,
/// flat or each edge but its gables sloping at `slope`; or a profile swept across, its heights up
/// from `z`. Its thickness, and `z`: how high its underside is at its eaves, or its profile's 0.
struct RoofRead {
    boundary: Vec<P2>,
    courtyards: Vec<Vec<P2>>,
    openings: Vec<Vec<P2>>,
    slope: f64,
    gables: Vec<usize>,
    extrusion: Option<Extrusion>,
    t: f64,
    z: f64,
}

fn roof_from(r: &Reader, faces: &[Vec<P3>], cut: &[Vec<P2>]) -> Result<RoofRead, String> {
    let round = |x: f64| (x * 100.0).round() / 100.0;
    let faces: Vec<Vec<P3>> = faces
        .iter()
        .map(|f| {
            f.iter()
                .map(|p| {
                    let q = r.flat(*p);
                    [q.0, q.1, p[2]]
                })
                .collect()
        })
        .collect();
    let Some((z0, z1)) = span(faces.iter().flatten().map(|p| p[2])) else {
        return Err(NO_BODY.into());
    };
    // Its faces turned up, each with its plane (none for a sliver of a mesh's): their loops its
    // outline and its openings.
    let up: Vec<(&Vec<P3>, Plane)> =
        faces.iter().filter(|f| f.len() >= 3 && normal(f)[2] > 0.01 && area3(f) > 1.0).filter_map(|f| Some((f, Plane::of(f)?))).collect();
    let mut rings: Vec<Vec<P2>> =
        loops(up.iter().map(|(f, _)| *f)).into_iter().map(|l| geom::corners(&l)).filter(|l| l.len() >= 3).collect();
    rings.sort_by(|a, b| geom::area(b).abs().total_cmp(&geom::area(a).abs()));
    // Each from its south-west corner, the outline counter-clockwise, the openings in order: as
    // the same file reads the same.
    let mut rings = rings.into_iter().map(|l| {
        let mut l: Vec<P2> = l.into_iter().map(micron).collect();
        let first = l.iter().enumerate().min_by(|(_, a), (_, b)| (a.1, a.0).partial_cmp(&(b.1, b.0)).unwrap_or(std::cmp::Ordering::Equal));
        let first = first.map_or(0, |(i, _)| i);
        l.rotate_left(first);
        l
    });
    let mut boundary = rings.next().ok_or("its top has no outline")?;
    if geom::area(&boundary) < 0.0 {
        boundary.reverse();
        boundary.rotate_right(1);
    }
    // Its holes, less those the openings through it `cut`, courtyards or not.
    let mut openings: Vec<Vec<P2>> = rings.filter(|h| !cut.iter().any(|c| same(h, c))).collect();
    openings.sort_by(|a, b| a.first().map(|p| (p.1, p.0)).partial_cmp(&b.first().map(|p| (p.1, p.0))).unwrap_or(std::cmp::Ordering::Equal));
    let sloped: Vec<&(&Vec<P3>, Plane)> = up.iter().filter(|(_, p)| p.g.length() > 0.02).collect();
    let Some(&&(main, along)) = sloped.iter().max_by(|a, b| area3(a.0).total_cmp(&area3(b.0))) else {
        return Ok(RoofRead {
            boundary,
            courtyards: Vec::new(),
            openings,
            slope: 0.0,
            gables: Vec::new(),
            extrusion: None,
            t: round(z1 - z0),
            z: z0,
        });
    };
    // Its thickness: from its largest slope's top to the underside parallel to it.
    let n = normal(main);
    let top = dot(n, main.first().copied().unwrap_or_default());
    let t = faces
        .iter()
        .filter(|f| dot(normal(f), n) < -0.999)
        .map(|f| (top - dot(n, f.first().copied().unwrap_or_default())).abs())
        .filter(|t| *t > 1.0)
        .fold(f64::INFINITY, f64::min);
    if !t.is_finite() {
        return Err("its underside isn't parallel to its top".into());
    }
    let t = round(t);
    let rise = |p: &Plane| t * p.g.length().hypot(1.0);
    // One slope all round: each slope rising from an edge of its footprint at its eaves, where the
    // top is lowest; an edge whose middle is higher stands upright.
    let tan = along.g.length();
    let slope = round(tan.atan().to_degrees());
    let lowest = up.iter().flat_map(|(f, _)| f.iter().map(|p| p[2])).fold(f64::INFINITY, f64::min);
    let touches = |f: &Vec<P3>, q: P2| {
        let ring: Vec<P2> = f.iter().map(|p| P2(p[0], p[1])).collect();
        geom::contains(&ring, q) || geom::ring_edges(&ring).any(|(a, b)| geom::dist_to_segment(q, a, b) < 1.0)
    };
    let top_at = |q: P2| up.iter().filter(|(f, _)| touches(f, q)).map(|(_, p)| p.at(q)).fold(f64::INFINITY, f64::min);
    // A hole with eaves along it is a courtyard, clockwise as the slopes round it rise from it; one
    // cut through the slopes, an opening.
    let (courtyards, openings): (Vec<Vec<P2>>, Vec<Vec<P2>>) =
        openings.into_iter().partition(|h| geom::ring_edges(h).any(|(a, b)| top_at((a + b) * 0.5) <= lowest + 1.0));
    let courtyards: Vec<Vec<P2>> = courtyards
        .into_iter()
        .map(|mut c| {
            if geom::area(&c) > 0.0 {
                c.reverse();
                c.rotate_right(1);
            }
            c
        })
        .collect();
    let rings: Vec<&Vec<P2>> = std::iter::once(&boundary).chain(&courtyards).collect();
    let edges: Vec<(P2, P2)> = rings.iter().flat_map(|r| geom::ring_edges(r)).collect();
    let gables: Vec<usize> =
        (0..edges.len()).filter(|i| edges.get(*i).is_some_and(|(a, b)| top_at((*a + *b) * 0.5) > lowest + 1.0)).collect();
    let eave = |(a, b): &(P2, P2)| {
        let inward = (*b - *a).unit().perp();
        Plane { z: lowest - tan * a.dot(inward), g: inward * tan }
    };
    let eaves: Vec<Plane> = edges.iter().enumerate().filter(|(i, _)| !gables.contains(i)).map(|(_, e)| eave(e)).collect();
    let fits = |(f, p): &&(&Vec<P3>, Plane)| {
        let q = f.first().map_or(P2(0.0, 0.0), |q| P2(q[0], q[1]));
        eaves.iter().any(|e| e.g.dist(p.g) < 1e-4 && (e.at(q) - p.at(q)).abs() < 1.0)
    };
    let speeds: Vec<f64> = (0..edges.len()).map(|i| if gables.contains(&i) { 0.0 } else { 1.0 }).collect();
    let ridge = crate::skeleton::faces(&rings, &speeds)
        .map(|f| f.into_iter().flatten().flatten().map(|(_, k)| lowest + k * tan).fold(lowest, f64::max))
        .unwrap_or(f64::NAN);
    if sloped.iter().all(|(_, p)| (p.g.length() - tan).abs() < 1e-4) && sloped.iter().all(fits) && (ridge - z1).abs() < 1.0 {
        return Ok(RoofRead { boundary, courtyards, openings, slope, gables, extrusion: None, t, z: lowest - rise(&along) });
    }
    // Else one profile swept across: its slopes all one way, its underside's heights along it.
    let u = along.g.unit();
    let u = if u.0 > 1e-9 || (u.0.abs() <= 1e-9 && u.1 > 0.0) { u } else { u * -1.0 };
    if up.iter().any(|(_, p)| p.g.cross(u).abs() > 1e-4) {
        return Err("its slopes don't make a roof BIMCraft draws: one slope all round, or one profile swept across".into());
    }
    let unders: Vec<(f64, f64, Plane)> = up
        .iter()
        .filter_map(|(f, p)| {
            let (s0, s1) = span(f.iter().map(|q| P2(q[0], q[1]).dot(u)))?;
            Some((s0, s1, Plane { z: p.z - rise(p), ..*p }))
        })
        .collect();
    let mut cuts: Vec<f64> = unders.iter().flat_map(|(s0, s1, _)| [*s0, *s1]).collect();
    cuts.sort_by(f64::total_cmp);
    cuts.dedup_by(|a, b| (*a - *b).abs() < 1.0);
    let at = |s: f64, p: &Plane| p.z + p.g.dot(u) * s;
    let mut profile: Vec<P2> = Vec::new();
    for w in cuts.windows(2) {
        let &[a, b] = w else { continue };
        let p = unders
            .iter()
            .find(|(s0, s1, _)| *s0 <= (a + b) / 2.0 && (a + b) / 2.0 <= *s1)
            .map(|(.., p)| *p)
            .ok_or("its slopes leave a gap")?;
        match profile.last() {
            Some(last) if (last.1 - at(a, &p)).abs() > 1.0 => return Err("its underside steps up or down".into()),
            Some(_) => {}
            None => profile.push(P2(a, at(a, &p))),
        }
        // Straight on from the stretch before, one stretch.
        if let [.., x, y] = profile.as_slice()
            && ((y.1 - x.1) / (y.0 - x.0) - p.g.dot(u)).abs() < 1e-6
        {
            profile.pop();
        }
        profile.push(P2(b, at(b, &p)));
    }
    let across: Vec<f64> = up.iter().flat_map(|(f, _)| f.iter().map(|q| P2(q[0], q[1]).dot(u.perp()))).collect();
    let (Some((c0, c1)), Some(first), Some(last)) = (span(across.into_iter()), profile.first().copied(), profile.last().copied()) else {
        return Err(NO_BODY.into());
    };
    if ((last.0 - first.0) * (c1 - c0) - geom::area(&boundary)).abs() > 0.01 * geom::area(&boundary)
        || !openings.is_empty()
        || !courtyards.is_empty()
    {
        return Err("its outline isn't the rectangle its profile sweeps".into());
    }
    let z = profile.iter().map(|p| p.1).fold(f64::INFINITY, f64::min);
    let o = u * first.0 + u.perp() * c0;
    let line = [micron(o), micron(o + u * (last.0 - first.0))];
    let profile = profile.into_iter().map(|p| P2(round(p.0 - first.0), round(p.1 - z))).collect();
    Ok(RoofRead {
        boundary: Vec::new(),
        courtyards: Vec::new(),
        openings,
        slope: 0.0,
        gables: Vec::new(),
        extrusion: Some(Extrusion { line, profile, from: 0.0, to: round(c1 - c0) }),
        t,
        z,
    })
}

/// A straight flight: where its first riser's middle is, the way it climbs (degrees), its width,
/// how many risers, how high they climb, its run, and the height its first riser starts from.
type Flight = (P2, f64, f64, u32, f64, f64, f64);

/// A ramp's straight flight: the middle of its foot, the way it climbs (degrees), its width, its
/// run, its slope (percent), and the height of its foot.
type RampRun = (P2, f64, f64, f64, f64, f64);

/// How the run from one flight (its start, the way it climbs in degrees, its length) to the next
/// (its start and way) turns at the landing between: straight on, left or right, or back to
/// whichever side it lies on; not a turn BIMCraft makes, not a number.
fn turn_between((a, along, _): (P2, f64, f64), (b, toward): (P2, f64)) -> f64 {
    let d = (toward - along).rem_euclid(360.0);
    let d = if d > 180.0 { d - 360.0 } else { d };
    match d {
        d if d.abs() < 1.0 => 0.0,
        d if (d - 90.0).abs() < 1.0 => 90.0,
        d if (d + 90.0).abs() < 1.0 => -90.0,
        d if d.abs() > 179.0 => {
            if heading(along).cross(b - a) > 0.0 {
                180.0
            } else {
                -180.0
            }
        }
        _ => f64::NAN,
    }
}

/// A railing with no axis, straight and thin: the line along the middle of its body, along its
/// own x or y, at its top.
fn straight(r: &Reader, x: &Entity) -> Option<Vec<P3>> {
    let pts: Vec<P3> = r.body(x).into_iter().flatten().collect();
    let f = r.frame(x);
    let (_, top) = span(pts.iter().map(|p| p[2]))?;
    let spread = |u: P2| span(pts.iter().map(|p| P2(p[0], p[1]).dot(u)));
    let along = [P2(f.x[0], f.x[1]), P2(f.y[0], f.y[1])]
        .into_iter()
        .filter(|u| u.length() > 0.5)
        .map(|u| u.unit())
        .max_by(|a, b| spread(*a).map_or(0.0, |(lo, hi)| hi - lo).total_cmp(&spread(*b).map_or(0.0, |(lo, hi)| hi - lo)))?;
    let ((s0, s1), (c0, c1)) = (spread(along)?, spread(along.perp())?);
    // Thin: no wider than a rail and its balusters could be, to within the tolerance (300 mm turned by a site rounds either way).
    (c1 - c0 <= 300.0 + TOL && s1 - s0 > TOL).then(|| {
        let at = |s: f64| {
            let p = along * s + along.perp() * ((c0 + c1) / 2.0);
            [p.0, p.1, top]
        };
        vec![at(s0), at(s1)]
    })
}

/// A ramp's flight, from its sloping top: up its slope, across it, and how steep.
fn ramp_from(r: &Reader, faces: &[Vec<P3>]) -> Result<RampRun, String> {
    let (top, geom::Region { outer: ring, .. }, _) = top_of(faces).ok_or("its top isn't one flat face BIMCraft can read")?;
    let tan = top.g.length();
    if tan < 1e-6 {
        return Err("its top is level".into());
    }
    let (u, n) = (top.g * (1.0 / tan), (top.g * (1.0 / tan)).perp());
    let (Some((s0, s1)), Some((c0, c1))) = (span(ring.iter().map(|p| p.dot(u))), span(ring.iter().map(|p| p.dot(n)))) else {
        return Err(NO_BODY.into());
    };
    let foot = u * s0 + n * ((c0 + c1) / 2.0);
    let angle = (u.1.atan2(u.0).to_degrees() * 1e6).round() / 1e6 + 0.0;
    Ok((r.flat([foot.0, foot.1, 0.0]), angle, c1 - c0, s1 - s0, tan * 100.0, top.at(foot)))
}

fn stair_from(r: &Reader, s: &Entity, faces: &[Vec<P3>]) -> Result<Flight, String> {
    let Some((z0, z1)) = span(faces.iter().flatten().map(|p| p[2])) else {
        return Err(NO_BODY.into());
    };
    // The treads: faces turned up, above the floor, one height each.
    let mut treads: Vec<(f64, P2)> = Vec::new();
    for f in faces.iter().filter(|f| normal(f)[2] > 0.99) {
        let z = f.iter().map(|p| p[2]).sum::<f64>() / f.len() as f64;
        let c = f.iter().fold(P2(0.0, 0.0), |c, p| c + r.flat(*p)) * (1.0 / f.len() as f64);
        if z > z0 + 1.0 && !treads.iter().any(|(tz, _)| (tz - z).abs() < 1.0) {
            treads.push((z, c));
        }
    }
    treads.sort_by(|a, b| a.0.total_cmp(&b.0));
    // A flight's own count, else one riser up to each tread and the last up to the floor above.
    let counted = real(s.args.get(8)).filter(|_| s.name == "IFCSTAIRFLIGHT").filter(|n| (2.0..=200.0).contains(n)).map(|n| n as u32);
    let risers = counted.unwrap_or(u32::try_from(treads.len()).unwrap_or(0) + 1);
    if risers < 2 {
        return Err("BIMCraft can't find its treads".into());
    }
    let each = r.len(s.args.get(10)).filter(|_| counted.is_some()).filter(|h| *h > 0.0).unwrap_or((z1 - z0) / f64::from(risers - 1));
    // It climbs along whichever of its own axes its treads spread out along.
    let f = r.frame(s);
    let axes = [P2(f.x[0], f.x[1]).unit(), P2(f.y[0], f.y[1]).unit()];
    let spread = |u: &P2| span(treads.iter().map(|(_, c)| c.dot(*u))).map_or(0.0, |(lo, hi)| hi - lo);
    let mut u =
        axes.into_iter().filter(|u| u.length() > 0.5).max_by(|a, b| spread(a).total_cmp(&spread(b))).ok_or("it doesn't stand upright")?;
    if let (Some((_, low)), Some((_, high))) = (treads.first(), treads.last())
        && (*high - *low).dot(u) < 0.0
    {
        u = u * -1.0;
    }
    let plan: Vec<P2> = faces.iter().flatten().map(|p| r.flat(*p)).collect();
    let n = u.perp();
    let (Some((s0, s1)), Some((c0, c1))) = (span(plan.iter().map(|p| p.dot(u))), span(plan.iter().map(|p| p.dot(n)))) else {
        return Err(NO_BODY.into());
    };
    let start = u * s0 + n * ((c0 + c1) / 2.0);
    let angle = (u.1.atan2(u.0).to_degrees() * 1e6).round() / 1e6 + 0.0;
    let from = treads.first().map_or(z0, |(z, _)| z - each);
    Ok((start, angle, c1 - c0, risers, each * f64::from(risers), s1 - s0, from))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A slot 400 long with round ends of radius 100 (each sixteen chords), swept 300 up, its caps fanned from corner `fan`
    /// and its sides cut along one diagonal or the other: the same solid cut into other triangles. Each corner is moved `nudge`.
    fn slot(fan: usize, other_diagonal: bool, nudge: f64, length: f64) -> Vec<[P3; 3]> {
        let mut ring: Vec<P2> = Vec::new();
        for k in 0..=16 {
            let a = -std::f64::consts::FRAC_PI_2 + std::f64::consts::PI * k as f64 / 16.0;
            ring.push(P2(length + 100.0 * a.cos(), 100.0 * a.sin()));
        }
        for k in 0..=16 {
            let a = std::f64::consts::FRAC_PI_2 + std::f64::consts::PI * k as f64 / 16.0;
            ring.push(P2(100.0 * a.cos(), 100.0 * a.sin()));
        }
        let n = ring.len();
        let at = |i: usize, z: f64| {
            let q = ring[i % n];
            [q.0 + nudge * (i % 3) as f64, q.1 - nudge, z]
        };
        let mut tris = Vec::new();
        for k in 1..n - 1 {
            let (a, b, c) = ((fan) % n, (fan + k) % n, (fan + k + 1) % n);
            tris.push([at(a, 300.0), at(b, 300.0), at(c, 300.0)]);
            tris.push([at(a, 0.0), at(c, 0.0), at(b, 0.0)]);
        }
        for i in 0..n {
            let (a, b) = (i, (i + 1) % n);
            if other_diagonal {
                tris.push([at(a, 0.0), at(b, 0.0), at(b, 300.0)]);
                tris.push([at(a, 0.0), at(b, 300.0), at(a, 300.0)]);
            } else {
                tris.push([at(a, 0.0), at(b, 0.0), at(a, 300.0)]);
                tris.push([at(b, 0.0), at(b, 300.0), at(a, 300.0)]);
            }
        }
        tris.into_iter().map(settled).collect()
    }

    fn form(tris: Vec<[P3; 3]>) -> Vec<Form> {
        vec![Form { mesh: Arc::new(tris), material: "Timber".into(), ..Form::default() }]
    }

    #[test]
    fn copies_cut_into_other_triangles_in_another_order_are_one_shape() {
        let a = moments(&form(slot(0, false, 0.0, 400.0))).unwrap();
        let mut other = slot(7, true, 1e-7, 400.0);
        other.reverse();
        let b = moments(&form(other)).unwrap();
        assert!(close(&a, &b), "{a:?} {b:?}");
        // Its mirror image, cut otherwise, mirrored back: the same.
        let mirror: Vec<[P3; 3]> =
            slot(3, true, 0.0, 400.0).iter().map(|t| t.map(|p| [p[0], -p[1] + 0.0, p[2]])).map(|[a, b, c]| [a, c, b]).collect();
        let back = moments(&mirrored(&form(mirror))).unwrap();
        assert!(close(&a, &back));
        // An asymmetric one (moved off its axis) mirrored is not itself, only mirrored back.
        let off: Vec<[P3; 3]> = slot(0, false, 0.0, 400.0).iter().map(|t| t.map(|p| [p[0], p[1] + 50.0, p[2]])).collect();
        let off_mirror: Vec<[P3; 3]> = off.iter().map(|t| t.map(|p| [p[0], -p[1] + 0.0, p[2]])).map(|[a, b, c]| [a, c, b]).collect();
        let (o, m) = (moments(&form(off)).unwrap(), moments(&form(off_mirror.clone())).unwrap());
        assert!(!close(&o, &m));
        assert!(close(&o, &moments(&mirrored(&form(off_mirror))).unwrap()));
    }

    /// A cube `side` across centred on `c`, its faces turned out.
    fn cube(c: P3, side: f64) -> Vec<[P3; 3]> {
        let h = side / 2.0;
        let p = |x: f64, y: f64, z: f64| [c[0] + x * h, c[1] + y * h, c[2] + z * h];
        let quad = |a: P3, b: P3, cc: P3, d: P3| [[a, b, cc], [a, cc, d]];
        [
            quad(p(-1., -1., -1.), p(-1., 1., -1.), p(1., 1., -1.), p(1., -1., -1.)),
            quad(p(-1., -1., 1.), p(1., -1., 1.), p(1., 1., 1.), p(-1., 1., 1.)),
            quad(p(-1., -1., -1.), p(1., -1., -1.), p(1., -1., 1.), p(-1., -1., 1.)),
            quad(p(-1., 1., -1.), p(-1., 1., 1.), p(1., 1., 1.), p(1., 1., -1.)),
            quad(p(-1., -1., -1.), p(-1., -1., 1.), p(-1., 1., 1.), p(-1., 1., -1.)),
            quad(p(1., -1., -1.), p(1., 1., -1.), p(1., 1., 1.), p(1., -1., 1.)),
        ]
        .into_iter()
        .flatten()
        .collect()
    }

    /// Cubes `side` across at `at` (z 0), as one form.
    fn cubes(at: &[[f64; 2]], side: f64) -> Vec<Form> {
        form(at.iter().flat_map(|c| cube([c[0], c[1], 0.0], side)).collect())
    }

    /// Which way, if any, `copy` is the type of forms `theirs`, as the import asks where their triangles differ.
    fn like(copy: &[Form], theirs: &[Form]) -> Option<bool> {
        let flipped = mirrored(copy);
        let (sig, flipped_sig, their_sig) = (moments(copy), moments(&flipped), moments(theirs).unwrap());
        like_type(copy, sig.as_deref(), &flipped, flipped_sig.as_deref(), theirs, &their_sig, &mut Work::default())
    }

    /// `n` thin blades side by side, each from one corner of a box 1000 across to the one opposite: every triangle's box is the
    /// whole box, or near it.
    fn blades(n: usize) -> Vec<[P3; 3]> {
        (0..n)
            .flat_map(|i| {
                // A tetrahedron as long as the box, a little aside of the one before.
                let d = i as f64 * 0.05;
                let p = [[d, 0.0, 0.0], [d + 0.02, 0.5, 0.0], [d, 0.5, 0.5], [1000.0 + d, 1000.0, 1000.0]];
                [[p[0], p[2], p[1]], [p[0], p[1], p[3]], [p[1], p[2], p[3]], [p[2], p[0], p[3]]]
            })
            .collect()
    }

    #[test]
    fn long_diagonal_triangles_cant_fill_the_memory_and_make_a_type_of_their_own() {
        // Three of four triangles in all 24 x 24 x 24 cells: half a billion entries, which the grid is refused before it is made.
        let many = blades(12_500);
        let mut work = Work::default();
        assert!(Cells::new(&many, &mut work).is_none());
        let few = blades(40);
        let cells = Cells::new(&few, &mut Work::default()).unwrap();
        assert!(cells.cells.iter().map(Vec::len).sum::<usize>() > 100 * cells.cells.len(), "each of them in most cells");
        // The same body in another order: its type while it is small, one of its own past the limit.
        let turned = |t: &[[P3; 3]]| t.iter().rev().map(|[a, b, c]| [*b, *c, *a]).collect::<Vec<_>>();
        assert_eq!(like(&form(turned(&few)), &form(few.clone())), Some(false));
        assert_eq!(like(&form(turned(&many)), &form(many)), None);
        // So is one that takes more checks than there are.
        let (copy, theirs) = (form(turned(&few)), form(few));
        let (sig, their_sig) = (moments(&copy).unwrap(), moments(&theirs).unwrap());
        let mut poor = Work { checks: 1000, ..Work::default() };
        assert_eq!(like_type(&copy, Some(&sig), &[], None, &theirs, &their_sig, &mut poor), None);
    }

    #[test]
    fn a_copy_cut_otherwise_is_its_type_and_a_mirrored_copy_its_type_mirrored() {
        let a = form(slot(0, false, 0.0, 400.0));
        let mut other = slot(7, true, 1e-7, 400.0);
        other.reverse();
        assert_eq!(like(&form(other), &a), Some(false));
        // The slot is its own mirror image across its x axis, so both ways fit; its mirror image cut as the mirror image of
        // its triangles is the type mirrored, and the type cut as it is, as it is.
        let mirror: Vec<[P3; 3]> =
            slot(0, false, 0.0, 400.0).iter().map(|t| t.map(|p| [p[0], -p[1] + 0.0, p[2]])).map(|[a, b, c]| [a, c, b]).collect();
        assert_eq!(like(&form(mirror), &a), Some(true));
        assert_eq!(like(&a, &a), Some(false));
        // Half a millimetre longer: neither.
        assert_eq!(like(&form(slot(0, false, 0.0, 400.5)), &a), None);
    }

    #[test]
    fn a_hand_or_holes_their_moments_dont_show_tell_copies_apart() {
        // A pinwheel of four arms, each hooked anticlockwise (a cube at 300 out and one 150 to its left), and its mirror
        // image, hooked clockwise: the same volume, area, centre, second moments and box, so the moments take either for
        // the other; but the mirror image is the type mirrored, never the type as it is.
        let turn = |c: [f64; 2], k: usize| (0..k).fold(c, |c, _| [-c[1], c[0]]);
        let arms: Vec<[f64; 2]> = (0..4).flat_map(|k| [turn([300.0, 0.0], k), turn([300.0, 150.0], k)]).collect();
        let hooked = cubes(&arms, 100.0);
        let other_hand = cubes(&arms.iter().map(|c| [c[0], -c[1] + 0.0]).collect::<Vec<_>>(), 100.0);
        assert!(close(&moments(&other_hand).unwrap(), &moments(&hooked).unwrap()));
        assert_eq!(like(&other_hand, &hooked), Some(true));
        assert_eq!(like(&hooked, &hooked), Some(false));
        // Four holes on a square's corners and four on its axes, as far from the centre (each among the same eight corner
        // blocks): every moment the same, two shapes.
        let a = 200.0;
        let r = a * std::f64::consts::SQRT_2;
        let corners =
            [[-600.0, -600.0], [-600.0, 600.0], [600.0, -600.0], [600.0, 600.0], [0.0, 600.0], [0.0, -600.0], [600.0, 0.0], [-600.0, 0.0]];
        let square: Vec<[f64; 2]> = corners.iter().copied().chain([[a, a], [-a, a], [-a, -a], [a, -a]]).collect();
        let axes: Vec<[f64; 2]> = corners.iter().copied().chain([[r, 0.0], [-r, 0.0], [0.0, r], [0.0, -r]]).collect();
        let (square, axes) = (cubes(&square, 100.0), cubes(&axes, 100.0));
        assert!(close(&moments(&axes).unwrap(), &moments(&square).unwrap()));
        assert_eq!(like(&axes, &square), None);
        // A bar 100 by 10 along x or along y among four large blocks: their second moments within the tolerance.
        let blocks = [[-300.0, -300.0], [-300.0, 300.0], [300.0, -300.0], [300.0, 300.0]];
        let with_bar = |x: f64, y: f64| {
            let mut tris: Vec<[P3; 3]> = blocks.iter().flat_map(|c| cube([c[0], c[1], 0.0], 100.0)).collect();
            tris.extend(cube([0.0, 0.0, 0.0], 10.0).into_iter().map(|t| t.map(|p| [p[0] * x, p[1] * y, p[2] * 2.0])));
            form(tris)
        };
        let (along_x, along_y) = (with_bar(10.0, 1.0), with_bar(1.0, 10.0));
        assert!(close(&moments(&along_y).unwrap(), &moments(&along_x).unwrap()));
        assert_eq!(like(&along_y, &along_x), None);
    }

    #[test]
    fn copies_half_a_millimetre_apart_or_of_other_materials_are_two_shapes() {
        let a = moments(&form(slot(0, false, 0.0, 400.0))).unwrap();
        let b = moments(&form(slot(0, false, 0.0, 400.5))).unwrap();
        assert!(!close(&a, &b));
        let mut c = form(slot(0, false, 0.0, 400.0));
        c[0].material = "Metal".into();
        assert!(!close(&a, &moments(&c).unwrap()));
    }

    /// Walls at random, from `seed`: `n` of them over a square `side` mm across, as long as `longest` at most, some
    /// curved, some authored, some thick, some at other heights, one whose end isn't finite, one longer and one taller than
    /// the grid lists and one whose height isn't a number.
    fn random_walls(seed: u64, n: usize, side: f64, longest: f64) -> Vec<RawWall> {
        let mut state = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
        let mut next = move || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state >> 11) as f64 / (1u64 << 53) as f64
        };
        let mut walls: Vec<RawWall> = (0..n)
            .map(|i| {
                let start = P2((next() * side).round(), (next() * side).round());
                // Mostly square to the axes, as buildings are, so ends meet lines often.
                let angle = if next() < 0.7 { (next() * 4.0).floor() * PI / 2.0 } else { next() * 2.0 * PI };
                let length = 1.0 + next() * longest;
                let end = start + P2(angle.cos(), angle.sin()) * length;
                let z0 = if next() < 0.8 { 0.0 } else { 3000.0 };
                RawWall {
                    ifc: i as u64,
                    start,
                    end,
                    arc: if next() < 0.05 { 0.5 } else { 0.0 },
                    t: [100.0, 150.0, 200.0, 300.0, 600.0][(next() * 5.0) as usize % 5],
                    z: (z0, z0 + 3000.0),
                    peak: start,
                    level: Guid::default(),
                    type_name: String::new(),
                    location: (next() < 0.05).then_some(Location::default()),
                }
            })
            .collect();
        if let Some(w) = walls.get_mut(3) {
            w.end = P2(f64::NAN, 0.0);
        }
        if let Some(w) = walls.get_mut(5) {
            w.end = w.start + P2(side * 3.0, side * 2.0);
        }
        // One as tall as a cell list can't hold, and one whose height isn't a number.
        if let Some(w) = walls.get_mut(7) {
            w.z = (0.0, 1e9);
        }
        if let Some(w) = walls.get_mut(9) {
            w.z = (f64::NAN, 3000.0);
        }
        walls
    }

    #[test]
    fn walls_meet_by_the_grid_as_by_looking_at_every_wall() {
        for (seed, n, side, longest) in [(1, 300, 20_000.0, 6000.0), (2, 3000, 150_000.0, 8000.0), (3, 2000, 10_000.0, 3000.0)] {
            let mut grid = random_walls(seed, n, side, longest);
            let mut every = random_walls(seed, n, side, longest);
            meet(&mut grid);
            meet_every(&mut every);
            let ends = |w: &[RawWall]| w.iter().map(|w| format!("{:?} {:?}", w.start, w.end)).collect::<Vec<_>>();
            let moved =
                random_walls(seed, n, side, longest).iter().zip(&every).filter(|(a, b)| a.start != b.start || a.end != b.end).count();
            assert!(moved > n / 20, "seed {seed}: only {moved} of {n} walls met another, too few to test the grid by");
            assert_eq!(ends(&grid), ends(&every), "seed {seed}");
            // And the grid looks at fewer walls than every one, or it would test nothing.
            let walls = random_walls(seed, n, side, longest);
            let near = Near::new(&walls).unwrap();
            let few = walls.iter().filter(|w| near.around(w.start, w.z).len() < n / 2).count();
            assert!(few > n * 9 / 10, "seed {seed}: only {few} of {n} ends looked at fewer than half the walls");
        }
    }

    /// An IFC4 file in mm whose wall is a triangle mesh with no axis, running north, and whose
    /// column takes its shape from its type through a mapped item; `site` places it all.
    fn meshes(site: &str) -> String {
        let pts = "(0.,-100.,0.),(5000.,-100.,0.),(5000.,100.,0.),(0.,100.,0.),(0.,-100.,2700.),(5000.,-100.,2700.),(5000.,100.,2700.),(0.,100.,2700.)";
        let tris = "(1,3,2),(1,4,3),(5,6,7),(5,7,8),(1,2,6),(1,6,5),(2,3,7),(2,7,6),(3,4,8),(3,8,7),(4,1,5),(4,5,8)";
        format!(
            "ISO-10303-21;HEADER;FILE_SCHEMA(('IFC4'));ENDSEC;DATA;
#1=IFCSIUNIT(*,.LENGTHUNIT.,.MILLI.,.METRE.);
#2=IFCUNITASSIGNMENT((#1));
#3=IFCPROJECT('p',$,'Meshes',$,$,$,$,$,#2);
#4=IFCCARTESIANPOINT((0.,0.,0.));
#5=IFCAXIS2PLACEMENT3D(#4,$,$);
#6=IFCLOCALPLACEMENT(#62,#5);
#7=IFCBUILDINGSTOREY('s',$,'Level 0',$,$,#6,$,$,.ELEMENT.,0.);
#10=IFCCARTESIANPOINTLIST3D(({pts}));
#11=IFCTRIANGULATEDFACESET(#10,$,.T.,({tris}),$);
#12=IFCSHAPEREPRESENTATION($,'Body','Tessellation',(#11));
#13=IFCPRODUCTDEFINITIONSHAPE($,$,(#12));
#14=IFCCARTESIANPOINT((1000.,2000.,0.));
#15=IFCDIRECTION((0.,1.,0.));
#16=IFCDIRECTION((0.,0.,1.));
#17=IFCAXIS2PLACEMENT3D(#14,#16,#15);
#18=IFCLOCALPLACEMENT(#6,#17);
#19=IFCWALL('w',$,'Wall',$,$,#18,#13,$,$);
#30=IFCRECTANGLEPROFILEDEF(.AREA.,$,$,300.,500.);
#31=IFCEXTRUDEDAREASOLID(#30,$,#16,3000.);
#32=IFCSHAPEREPRESENTATION($,'Body','SweptSolid',(#31));
#33=IFCREPRESENTATIONMAP(#5,#32);
#34=IFCCARTESIANTRANSFORMATIONOPERATOR3D($,$,#4,$,$);
#35=IFCMAPPEDITEM(#33,#34);
#36=IFCSHAPEREPRESENTATION($,'Body','MappedRepresentation',(#35));
#37=IFCPRODUCTDEFINITIONSHAPE($,$,(#36));
#38=IFCCARTESIANPOINT((3000.,4000.,0.));
#39=IFCAXIS2PLACEMENT3D(#38,#16,$);
#40=IFCLOCALPLACEMENT(#6,#39);
#41=IFCCOLUMN('c',$,'Column',$,$,#40,#37,$,$);
#50=IFCRELCONTAINEDINSPATIALSTRUCTURE('r',$,$,$,(#19,#41),#7);
#60=IFCCARTESIANPOINT(({site}));
#61=IFCAXIS2PLACEMENT3D(#60,$,$);
#62=IFCLOCALPLACEMENT($,#61);
ENDSEC;END-ISO-10303-21;"
        )
    }

    fn only<'a>(m: &'a Model, cat: &str) -> Vec<&'a Element> {
        m.elements.values().filter(|e| e.category() == cat).collect()
    }

    #[test]
    fn an_unmeasurable_railing_does_not_poison_the_whole_import() {
        let original = meshes("0.,0.,0.");
        let extra = "#70=IFCCARTESIANPOINT((0.,0.,0.));\n#71=IFCCARTESIANPOINT((5000.,0.,0.));\n#72=IFCPOLYLINE((#70,#71));\n#73=IFCSHAPEREPRESENTATION($,'Axis','Curve3D',(#72));\n#74=IFCPRODUCTDEFINITIONSHAPE($,$,(#73));\n#75=IFCRAILING('rail',$,'Unmeasurable rail',$,$,#6,#74,$,$);\n";
        let text =
            original.replace("(#19,#41)", "(#19,#41,#75)").replace("ENDSEC;END-ISO-10303-21;", &format!("{extra}ENDSEC;END-ISO-10303-21;"));
        let imported = ifc(text.as_bytes(), "Synthetic").unwrap();
        imported.model.check().unwrap();
        assert_eq!(only(&imported.model, "wall").len(), 1);
        assert_eq!(only(&imported.model, "railing").len(), 0);
        assert!(imported.skipped.iter().any(|s| s.contains("railing height")), "{:?}", imported.skipped);
    }

    #[test]
    fn meshes_and_mapped_shapes_come_in_as_extrusions_do() {
        let i = ifc(meshes("0.,0.,0.").as_bytes(), "x").unwrap();
        assert_eq!((i.skipped.len(), i.moved), (0, None), "{:?}", i.skipped);
        let Some(Element::Wall(w)) = only(&i.model, "wall").first().copied() else { panic!("no wall") };
        assert_eq!((w.start, w.end, i.model.thickness(w), w.height), (P2(1000.0, 2000.0), P2(1000.0, 7000.0), 200.0, 2700.0));
        let Some(Element::Column(c)) = only(&i.model, "column").first().copied() else { panic!("no column") };
        let t = &i.model.types.column[&c.type_name];
        assert_eq!((c.at, c.angle, t.width, t.depth, t.round, c.height), (P2(3000.0, 4000.0), 90.0, 500.0, 300.0, false, 3000.0));
    }

    /// An IFC4 file in mm with one wall at an identity placement and no Axis, whose body is a triangle mesh of a box `x` wide,
    /// `y` deep and 3 m high.
    fn box_wall(x: f64, y: f64) -> String {
        let pts = format!(
            "(0.,0.,0.),({x:?},0.,0.),({x:?},{y:?},0.),(0.,{y:?},0.),(0.,0.,3000.),({x:?},0.,3000.),({x:?},{y:?},3000.),(0.,{y:?},3000.)"
        );
        let tris = "(1,3,2),(1,4,3),(5,6,7),(5,7,8),(1,2,6),(1,6,5),(2,3,7),(2,7,6),(3,4,8),(3,8,7),(4,1,5),(4,5,8)";
        format!(
            "ISO-10303-21;HEADER;FILE_SCHEMA(('IFC4'));ENDSEC;DATA;
#1=IFCSIUNIT(*,.LENGTHUNIT.,.MILLI.,.METRE.);
#2=IFCUNITASSIGNMENT((#1));
#3=IFCPROJECT('p',$,'Box wall',$,$,$,$,$,#2);
#4=IFCCARTESIANPOINT((0.,0.,0.));
#5=IFCAXIS2PLACEMENT3D(#4,$,$);
#6=IFCLOCALPLACEMENT($,#5);
#7=IFCBUILDINGSTOREY('s',$,'Level 0',$,$,#6,$,$,.ELEMENT.,0.);
#10=IFCCARTESIANPOINTLIST3D(({pts}));
#11=IFCTRIANGULATEDFACESET(#10,$,.T.,({tris}),$);
#12=IFCSHAPEREPRESENTATION($,'Body','Tessellation',(#11));
#13=IFCPRODUCTDEFINITIONSHAPE($,$,(#12));
#18=IFCLOCALPLACEMENT(#6,#5);
#19=IFCWALL('w',$,'Wall',$,$,#18,#13,$,$);
#50=IFCRELCONTAINEDINSPATIALSTRUCTURE('r',$,$,$,(#19),#7);
ENDSEC;END-ISO-10303-21;"
        )
    }

    #[test]
    fn a_wall_with_no_axis_runs_along_the_longer_side_of_its_body() {
        let wall = |x: f64, y: f64| {
            let i = ifc(box_wall(x, y).as_bytes(), "x").unwrap();
            assert_eq!(i.skipped.len(), 0, "{:?}", i.skipped);
            let Some(Element::Wall(w)) = only(&i.model, "wall").first().copied() else { panic!("no wall") };
            (w.start, w.end, i.model.thickness(w))
        };
        // Along x, as it always came in; along y, which came in 300 mm long and 5 m thick (#410).
        assert_eq!(wall(5000.0, 300.0), (P2(0.0, 150.0), P2(5000.0, 150.0), 300.0));
        assert_eq!(wall(300.0, 5000.0), (P2(150.0, 0.0), P2(150.0, 5000.0), 300.0));
    }

    #[test]
    fn a_cable_swept_round_its_centre_line_comes_in_as_a_wire() {
        // As Renga writes one: a disk 3.7 mm across swept along an indexed polycurve, through a mapped item.
        let text = "ISO-10303-21;HEADER;FILE_SCHEMA(('IFC4'));ENDSEC;DATA;
#1=IFCSIUNIT(*,.LENGTHUNIT.,.MILLI.,.METRE.);
#2=IFCUNITASSIGNMENT((#1));
#3=IFCPROJECT('p',$,'Cables',$,$,$,$,$,#2);
#4=IFCCARTESIANPOINT((0.,0.,0.));
#5=IFCAXIS2PLACEMENT3D(#4,$,$);
#6=IFCLOCALPLACEMENT($,#5);
#7=IFCBUILDINGSTOREY('s',$,'Level 0',$,$,#6,$,$,.ELEMENT.,0.);
#10=IFCCARTESIANPOINTLIST3D(((0.,0.,0.),(3000.,0.,0.)));
#11=IFCINDEXEDPOLYCURVE(#10,(IFCLINEINDEX((1,2))),$);
#12=IFCSWEPTDISKSOLID(#11,3.7,$,$,$);
#13=IFCSHAPEREPRESENTATION($,'Body','AdvancedSweptSolid',(#12));
#14=IFCREPRESENTATIONMAP(#5,#13);
#15=IFCCARTESIANTRANSFORMATIONOPERATOR3D($,$,#4,$,$);
#16=IFCMAPPEDITEM(#14,#15);
#17=IFCSHAPEREPRESENTATION($,'Body','MappedRepresentation',(#16));
#18=IFCPRODUCTDEFINITIONSHAPE($,$,(#17));
#19=IFCCARTESIANPOINT((1000.,2000.,2900.));
#20=IFCAXIS2PLACEMENT3D(#19,$,$);
#21=IFCLOCALPLACEMENT(#6,#20);
#22=IFCCABLESEGMENT('k',$,'Cable',$,$,#21,#18,$,.CABLESEGMENT.);
#30=IFCRELCONTAINEDINSPATIALSTRUCTURE('r',$,$,$,(#22),#7);
ENDSEC;END-ISO-10303-21;";
        let i = ifc(text.as_bytes(), "x").unwrap();
        i.model.check().unwrap();
        assert_eq!(i.skipped.len(), 0, "{:?}", i.skipped);
        let Some(Element::Wire(w)) = only(&i.model, "wire").first().copied() else { panic!("no wire") };
        let t = &i.model.types.runs["wire"][&w.type_name];
        assert_eq!((w.start, w.end, w.offset, w.end_offset), (P2(1000.0, 2000.0), P2(4000.0, 2000.0), 2900.0, None));
        assert!(t.round && (t.width - 7.4).abs() < 0.05, "{} x {}", t.width, t.depth);
    }

    /// A pipe 16 mm across swept along `points`, a tee on its far end (the ports of the two joined in the file), in one storey.
    fn bent_pipe(points: &str) -> String {
        let n = points.matches('(').count();
        let refs: Vec<String> = (0..n).map(|i| format!("#{}", 100 + i)).collect();
        let lines: String = points
            .split_inclusive(')')
            .enumerate()
            .map(|(i, p)| format!("#{}=IFCCARTESIANPOINT({});\n", 100 + i, p.trim_start_matches(',')))
            .collect();
        let last = points.rsplit('(').next().unwrap_or_default();
        format!(
            "ISO-10303-21;HEADER;FILE_SCHEMA(('IFC4'));ENDSEC;DATA;
#1=IFCSIUNIT(*,.LENGTHUNIT.,.MILLI.,.METRE.);
#2=IFCUNITASSIGNMENT((#1));
#3=IFCPROJECT('p',$,'Pipes',$,$,$,$,$,#2);
#4=IFCCARTESIANPOINT((0.,0.,0.));
#5=IFCAXIS2PLACEMENT3D(#4,$,$);
#6=IFCLOCALPLACEMENT($,#5);
#7=IFCBUILDINGSTOREY('s',$,'Level 0',$,$,#6,$,$,.ELEMENT.,0.);
{lines}#11=IFCPOLYLINE(({}));
#12=IFCSWEPTDISKSOLID(#11,8.,$,$,$);
#13=IFCSHAPEREPRESENTATION($,'Body','AdvancedSweptSolid',(#12));
#14=IFCPRODUCTDEFINITIONSHAPE($,$,(#13));
#15=IFCPIPESEGMENT('3wCz3JYQDKNOyX7$5GelO4',$,'Loop',$,$,#6,#14,$,.FLEXIBLESEGMENT.);
#20=IFCCARTESIANPOINT(({last});
#21=IFCAXIS2PLACEMENT3D(#20,$,$);
#22=IFCLOCALPLACEMENT(#6,#21);
#23=IFCDIRECTION((0.,0.,1.));
#24=IFCRECTANGLEPROFILEDEF(.AREA.,$,$,40.,40.);
#25=IFCEXTRUDEDAREASOLID(#24,#5,#23,40.);
#26=IFCSHAPEREPRESENTATION($,'Body','SweptSolid',(#25));
#27=IFCPRODUCTDEFINITIONSHAPE($,$,(#26));
#28=IFCPIPEFITTING('0h7gNpWlLKLPrQ25ZMRJd0',$,'Tee',$,$,#22,#27,$,.JUNCTION.);
#30=IFCDISTRIBUTIONPORT('1QuIbnEc5U6RaBGSm_Cjg9',$,'Port',$,$,#22,$,.NOTDEFINED.,.PIPE.,.HEATING.);
#31=IFCDISTRIBUTIONPORT('0nHDgRyjTOo8S9srsF6lv6',$,'Port',$,$,#22,$,.NOTDEFINED.,.PIPE.,.HEATING.);
#32=IFCRELNESTS('n1',$,$,$,#15,(#30));
#33=IFCRELNESTS('n2',$,$,$,#28,(#31));
#34=IFCRELCONNECTSPORTS('j',$,$,$,#30,#31,$);
#40=IFCRELCONTAINEDINSPATIALSTRUCTURE('r',$,$,$,(#15,#28),#7);
ENDSEC;END-ISO-10303-21;",
            refs.join(",")
        )
    }

    #[test]
    fn a_pipe_swept_round_a_bent_line_comes_in_as_a_run_for_each_straight_of_it() {
        // A floor heating pipe: along the floor, a point on its way, round a corner, up to its manifold.
        let i = ifc(bent_pipe("(0.,0.,50.),(1000.,0.,50.),(3000.,0.,50.),(3000.,2000.,50.),(3000.,2000.,900.)").as_bytes(), "x").unwrap();
        i.model.check().unwrap();
        assert_eq!(i.skipped.len(), 0, "{:?}", i.skipped);
        let mut runs: Vec<(P3, P3)> = Vec::new();
        for (id, x) in i.model.elements.iter().filter(|(_, x)| x.category() == "pipe") {
            let g = i.model.run_geom(x).unwrap();
            assert!(g.round && (g.width - 16.0).abs() < 0.05, "{id}: {} x {}", g.width, g.depth);
            runs.push((g.a, g.b));
        }
        runs.sort_by(|p, q| (p.0[2], p.0[0], p.0[1]).partial_cmp(&(q.0[2], q.0[0], q.0[1])).unwrap());
        let corner = [3000.0, 0.0, 50.0];
        let riser = [3000.0, 2000.0, 50.0];
        assert_eq!(runs.len(), 3, "{runs:?}");
        assert!(runs.contains(&([0.0, 0.0, 50.0], corner)), "{runs:?}");
        assert!(runs.contains(&(corner, riser)), "{runs:?}");
        assert!(runs.contains(&(riser, [3000.0, 2000.0, 900.0])), "{runs:?}");
        // The product's GlobalId is the first straight's.
        let guid = Guid::from_u128(crate::ifc::expand("3wCz3JYQDKNOyX7$5GelO4").unwrap());
        let first = i.model.elements.id(guid).and_then(|id| i.model.elements.get(id)).unwrap();
        assert_eq!(i.model.run_geom(first).unwrap().a, [0.0, 0.0, 50.0]);
    }

    #[test]
    fn a_fitting_on_a_bent_pipe_joins_the_straight_its_port_is_at() {
        let i = ifc(bent_pipe("(0.,0.,50.),(3000.,0.,50.),(3000.,2000.,50.)").as_bytes(), "x").unwrap();
        let tee = i.model.elements.values().find_map(|x| if let Element::Component(c) = x { Some(c) } else { None }).unwrap();
        let joined = tee.fitting.as_ref().unwrap().joins.first().copied().flatten().unwrap();
        let run = i.model.elements.id(joined).and_then(|id| i.model.elements.get(id)).unwrap();
        assert_eq!(i.model.run_geom(run).unwrap().b, [3000.0, 2000.0, 50.0]);
    }

    #[test]
    fn a_swept_disk_along_a_curve_of_too_many_segments_is_left_out_not_built() {
        // The cable above with a centre line of `n` points, a millimetre apart: each segment is 26 faces.
        let cable = |n: usize| {
            let points: Vec<String> = (0..n).map(|i| format!("({i}.,0.,0.)")).collect();
            let index: Vec<String> = (1..=n).map(|i| i.to_string()).collect();
            format!(
                "ISO-10303-21;HEADER;FILE_SCHEMA(('IFC4'));ENDSEC;DATA;
#1=IFCSIUNIT(*,.LENGTHUNIT.,.MILLI.,.METRE.);
#2=IFCUNITASSIGNMENT((#1));
#3=IFCPROJECT('p',$,'Cables',$,$,$,$,$,#2);
#4=IFCCARTESIANPOINT((0.,0.,0.));
#5=IFCAXIS2PLACEMENT3D(#4,$,$);
#6=IFCLOCALPLACEMENT($,#5);
#7=IFCBUILDINGSTOREY('s',$,'Level 0',$,$,#6,$,$,.ELEMENT.,0.);
#10=IFCCARTESIANPOINTLIST3D(({}));
#11=IFCINDEXEDPOLYCURVE(#10,(IFCLINEINDEX(({}))),$);
#12=IFCSWEPTDISKSOLID(#11,3.7,$,$,$);
#13=IFCSHAPEREPRESENTATION($,'Body','AdvancedSweptSolid',(#12));
#18=IFCPRODUCTDEFINITIONSHAPE($,$,(#13));
#22=IFCCABLESEGMENT('k',$,'Cable',$,$,#6,#18,$,.CABLESEGMENT.);
#30=IFCRELCONTAINEDINSPATIALSTRUCTURE('r',$,$,$,(#22),#7);
ENDSEC;END-ISO-10303-21;",
                points.join(","),
                index.join(",")
            )
        };
        // MAX_POINTS segments are read; one more is a body BIMCraft will not build, and the cable is left out.
        let within = ifc(cable(MAX_POINTS + 1).as_bytes(), "x").unwrap();
        assert_eq!((only(&within.model, "wire").len(), within.skipped.len()), (1, 0), "{:?}", within.skipped);
        let past = ifc(cable(MAX_POINTS + 2).as_bytes(), "x").unwrap();
        assert!(only(&past.model, "wire").is_empty());
        assert_eq!(past.skipped.len(), 1);
        assert!(past.skipped[0].contains("no body BIMCraft can read"), "{:?}", past.skipped);
    }

    #[test]
    fn room_separation_lines_past_what_a_project_may_hold_are_left_out_not_made() {
        // A storey with a room separation line for each count of `points`, along the x axis 100 mm a point.
        let lines = |points: &[usize]| {
            let mut file = String::from(
                "ISO-10303-21;HEADER;FILE_SCHEMA(('IFC4'));ENDSEC;DATA;
#1=IFCSIUNIT(*,.LENGTHUNIT.,.MILLI.,.METRE.);
#2=IFCUNITASSIGNMENT((#1));
#3=IFCPROJECT('p',$,'Lines',$,$,$,$,$,#2);
#4=IFCCARTESIANPOINT((0.,0.,0.));
#5=IFCAXIS2PLACEMENT3D(#4,$,$);
#6=IFCLOCALPLACEMENT($,#5);
#7=IFCBUILDINGSTOREY('s',$,'Level 0',$,$,#6,$,$,.ELEMENT.,0.);
",
            );
            let mut held = Vec::new();
            for (k, &n) in points.iter().enumerate() {
                let b = 100 + 10 * k;
                let xyz: Vec<String> = (0..n).map(|i| format!("({}.,0.,0.)", i * 100)).collect();
                let index: Vec<String> = (1..=n).map(|i| i.to_string()).collect();
                file += &format!(
                    "#{b}=IFCCARTESIANPOINTLIST3D(({}));
#{}=IFCINDEXEDPOLYCURVE(#{b},(IFCLINEINDEX(({}))),$);
#{}=IFCSHAPEREPRESENTATION($,'Axis','Curve2D',(#{}));
#{}=IFCPRODUCTDEFINITIONSHAPE($,$,(#{}));
#{}=IFCVIRTUALELEMENT('v{k}',$,'Room Separation Line',$,'RoomSeparation',#6,#{},$);
",
                    xyz.join(","),
                    b + 1,
                    index.join(","),
                    b + 2,
                    b + 1,
                    b + 3,
                    b + 2,
                    b + 4,
                    b + 3
                );
                held.push(format!("#{}", b + 4));
            }
            file + &*format!("#30=IFCRELCONTAINEDINSPATIALSTRUCTURE('r',$,$,$,({}),#7);\nENDSEC;END-ISO-10303-21;", held.join(","))
        };
        let read = |points: &[usize]| {
            let i = ifc(lines(points).as_bytes(), "x").unwrap();
            (only(&i.model, "roomseparator").len(), i.skipped)
        };
        // MAX_POINTS segments of one line are made, one more is left out with its reason.
        assert_eq!(read(&[MAX_POINTS + 1]), (MAX_POINTS, Vec::<String>::new()));
        let (made, skipped) = read(&[MAX_POINTS + 2]);
        assert_eq!(made, 0);
        assert!(skipped.len() == 1 && skipped[0].contains("room separation"), "{skipped:?}");
        // Nor do all the lines together pass MAX_POINTS: the second of two long ones is left out.
        let (made, skipped) = read(&[6000, 6000]);
        assert_eq!(made, 5999);
        assert!(skipped.len() == 1 && skipped[0].contains("room separation"), "{skipped:?}");
    }

    /// An IFC4 file in mm with a 6 x 4 m slab 200 mm thick, its profile round two holes, an
    /// opening element voiding it through the east one, as a mesh would carry it: `slab` makes the
    /// slab #35, and what it's part of; the storey holds `within`.
    fn holed(slab: &str, within: u32) -> String {
        let rect = |id: u32, (x0, y0): (f64, f64), (x1, y1): (f64, f64)| {
            let pts: Vec<String> = [(x0, y0), (x1, y0), (x1, y1), (x0, y1)]
                .iter()
                .enumerate()
                .map(|(i, (x, y))| format!("#{}=IFCCARTESIANPOINT(({x:.1},{y:.1}));", id + 1 + i as u32))
                .collect();
            format!("{}\n#{id}=IFCPOLYLINE((#{},#{},#{},#{},#{}));", pts.join("\n"), id + 1, id + 2, id + 3, id + 4, id + 1)
        };
        format!(
            "ISO-10303-21;HEADER;FILE_SCHEMA(('IFC4'));ENDSEC;DATA;
#1=IFCSIUNIT(*,.LENGTHUNIT.,.MILLI.,.METRE.);
#2=IFCUNITASSIGNMENT((#1));
#3=IFCPROJECT('p',$,'Holes',$,$,$,$,$,#2);
#4=IFCCARTESIANPOINT((0.,0.,-200.));
#5=IFCAXIS2PLACEMENT3D(#4,$,$);
#6=IFCLOCALPLACEMENT($,#5);
#7=IFCBUILDINGSTOREY('s',$,'Level 0',$,$,$,$,$,.ELEMENT.,0.);
{}
{}
{}
#30=IFCARBITRARYPROFILEDEFWITHVOIDS(.AREA.,$,#10,(#20,#25));
#31=IFCDIRECTION((0.,0.,1.));
#32=IFCEXTRUDEDAREASOLID(#30,$,#31,200.);
#33=IFCSHAPEREPRESENTATION($,'Body','SweptSolid',(#32));
#34=IFCPRODUCTDEFINITIONSHAPE($,$,(#33));
{slab}
#40=IFCCARTESIANPOINT((4500.,1500.));
#41=IFCAXIS2PLACEMENT2D(#40,$);
#42=IFCRECTANGLEPROFILEDEF(.AREA.,$,#41,1000.,1000.);
#43=IFCEXTRUDEDAREASOLID(#42,$,#31,200.);
#44=IFCSHAPEREPRESENTATION($,'Body','SweptSolid',(#43));
#45=IFCPRODUCTDEFINITIONSHAPE($,$,(#44));
#46=IFCOPENINGELEMENT('o',$,'Hole',$,$,#6,#45,$,.OPENING.);
#47=IFCRELVOIDSELEMENT('v',$,$,$,#35,#46);
#50=IFCRELCONTAINEDINSPATIALSTRUCTURE('r',$,$,$,(#{within}),#7);
ENDSEC;END-ISO-10303-21;",
            rect(10, (0.0, 0.0), (6000.0, 4000.0)),
            rect(20, (1000.0, 1000.0), (2500.0, 2000.0)),
            rect(25, (4000.0, 1000.0), (5000.0, 2000.0)),
        )
    }

    /// `file` with 150 mm of brick then 50 of plaster on element `#id`, its usage stacking them
    /// along its own `axis` from where its offset starts them.
    fn layered(file: &str, id: u32, axis: &str, offset: f64) -> String {
        let set = "#80=IFCMATERIAL('Brick',$,$);
#81=IFCMATERIAL('Plaster',$,$);
#82=IFCMATERIALLAYER(#80,150.,$,$,$,'Finish',$);
#83=IFCMATERIALLAYER(#81,50.,$,$,$,'LoadBearing',$);
#84=IFCMATERIALLAYERSET((#82,#83),'Brick and plaster',$);";
        let usage = format!(
            "#85=IFCMATERIALLAYERSETUSAGE(#84,.{axis}.,.POSITIVE.,{offset:.1},$);\n#86=IFCRELASSOCIATESMATERIAL('m',$,$,$,(#{id}),#85);"
        );
        file.replace("ENDSEC;END", &format!("{set}\n{usage}\nENDSEC;END"))
    }

    #[test]
    fn a_window_in_a_roof_is_left_out_with_the_roof_as_its_reason() {
        // A roof slab (PredefinedType ROOF) voided by an opening that a skylight fills: no wall hosts it.
        let file = holed("#35=IFCSLAB('f',$,'Roof',$,$,#6,#34,$,.ROOF.);", 35).replace(
            "ENDSEC;END",
            "#60=IFCWINDOW('w',$,'Skylight',$,$,#6,$,$,1000.,1000.,.SKYLIGHT.);\n\
             #61=IFCRELFILLSELEMENT('f',$,$,$,#46,#60);\n\
             #62=IFCRELCONTAINEDINSPATIALSTRUCTURE('r2',$,$,$,(#60),#7);\nENDSEC;END",
        );
        let i = ifc(file.as_bytes(), "x").unwrap();
        assert!(only(&i.model, "window").is_empty(), "the skylight is not set");
        let reasons: Vec<&String> = i.skipped.iter().filter(|s| s.contains("roof")).collect();
        assert_eq!(reasons.len(), 1, "{:?}", i.skipped);
        assert!(reasons[0].contains("it is in a roof; BIMCraft sets doors and windows only in walls"), "{reasons:?}");
    }

    #[test]
    fn layers_stacked_up_an_elements_own_axis_start_from_its_back() {
        // The wall runs north, its own y to the west: its first layer is east, so it runs south.
        let i = ifc(layered(&meshes("0.,0.,0."), 19, "AXIS2", -100.0).as_bytes(), "x").unwrap();
        let Some(Element::Wall(w)) = only(&i.model, "wall").first().copied() else { panic!("no wall") };
        let names = |layers: &[Layer]| layers.iter().map(|l| l.material.clone()).collect::<Vec<_>>();
        assert_eq!(
            (w.start, w.end, names(&i.model.types.wall[&w.type_name].layers)),
            (P2(1000.0, 7000.0), P2(1000.0, 2000.0), vec!["Brick".into(), "Plaster".into()])
        );
        // The slab's first layer is at its bottom.
        let i = ifc(layered(&holed("#35=IFCSLAB('f',$,'Slab',$,$,#6,#34,$,.FLOOR.);", 35), 35, "AXIS3", 0.0).as_bytes(), "x").unwrap();
        let Some(Element::Floor(f)) = only(&i.model, "floor").first().copied() else { panic!("no floor") };
        assert_eq!(names(&i.model.types.floor[&f.type_name].layers), ["Plaster", "Brick"]);
    }

    /// Each component's extent in the model: its outlines' corners and its heights, to the mm.
    fn extent(m: &Model, c: &crate::model::Component) -> (i64, i64, i64, i64, i64, i64) {
        let pieces = m.component_pieces(c);
        let pts: Vec<P2> = pieces.iter().flat_map(|p| p.outline.clone()).collect();
        let r = |x: f64| x.round() as i64;
        let (x, y) = (span(pts.iter().map(|p| p.0)).unwrap_or_default(), span(pts.iter().map(|p| p.1)).unwrap_or_default());
        let z = span(pieces.iter().flat_map(|p| [p.bottom, p.top])).unwrap_or_default();
        (r(x.0), r(x.1), r(y.0), r(y.1), r(z.0), r(z.1))
    }

    #[test]
    fn project_parameters_go_out_in_a_property_set_and_come_back_with_their_kinds() {
        let mut s = crate::engine::Session::new();
        s.script(
            r#"wall {"points": [[0,0],[8000,0],[8000,6000],[0,6000]], "closed": true}
               door {"at": [4000, 0]}
               room {"point": [4000, 3000]}
               component {"family": "Chair", "at": [2000, 2000]}
               parameter {"name": "Fire Rating", "categories": ["wall", "door"]}
               parameter {"name": "Cost", "kind": "number", "categories": ["door", "component"]}
               parameter {"name": "Finish Height", "kind": "length", "categories": ["room"]}
               parameter {"name": "Accessible", "kind": "yesno", "categories": ["door", "room"]}"#,
        )
        .unwrap();
        let ids = |m: &Model, cat: &str| -> Vec<Id> { m.elements.iter().filter(|(_, e)| e.category() == cat).map(|(id, _)| *id).collect() };
        let (wall, door, room, chair) =
            (ids(&s.model, "wall")[0], ids(&s.model, "door")[0], ids(&s.model, "room")[0], ids(&s.model, "component")[0]);
        for (id, values) in [
            (wall, json!({"Fire Rating": "60 min"})),
            (door, json!({"Fire Rating": "30 min", "Cost": 450.5, "Accessible": true})),
            (room, json!({"Finish Height": 2400, "Accessible": false})),
            (chair, json!({"Cost": 80})),
        ] {
            s.execute("modify", &json!({"id": id, "params": values})).unwrap();
        }
        let file = crate::ifc::export(&s.model);
        // One parameter set for each element with values, plus each wall's authored intent; quantities also use relations.
        let (sets, quantities) = (file.matches("IFCPROPERTYSET(").count(), file.matches("IFCELEMENTQUANTITY(").count());
        assert_eq!((sets, file.matches("IFCRELDEFINESBYPROPERTIES(").count()), (4 + 4, sets + quantities));
        assert_eq!(file.matches("'Project Parameters'").count(), 4);
        assert!(file.contains("IFCPROPERTYSINGLEVALUE('Finish Height',$,IFCLENGTHMEASURE(2400.),$)"), "{file}");
        assert!(file.contains("IFCPROPERTYSINGLEVALUE('Accessible',$,IFCBOOLEAN(.T.),$)"));
        let i = ifc(file.as_bytes(), "x").unwrap();
        assert_eq!(i.skipped, Vec::<String>::new());
        assert_eq!(i.model.parameters, s.model.parameters, "each kind, for the categories holding one");
        // Numbers as numbers: 2400 and 2400.0 alike.
        let values = |m: &Model, cat: &str| -> Option<BTreeMap<String, serde_json::Value>> {
            let params = m.elements.values().find(|e| e.category() == cat).and_then(Element::params)?;
            Some(params.iter().map(|(k, v)| (k.clone(), v.as_f64().map_or_else(|| v.clone(), |x| json!(x)))).collect())
        };
        for cat in ["wall", "door", "room", "component"] {
            assert_eq!(values(&i.model, cat), values(&s.model, cat), "{cat}");
        }
        // In metres, a length comes in in millimetres.
        let metres = file.replace(".MILLI.,.METRE.", "$,.METRE.").replace("IFCLENGTHMEASURE(2400.)", "IFCLENGTHMEASURE(2.4)");
        let i = ifc(metres.as_bytes(), "x").unwrap();
        assert_eq!(values(&i.model, "room").and_then(|p| p.get("Finish Height").cloned()), Some(json!(2400.0)));
    }

    #[test]
    fn a_window_taller_than_its_wall_comes_in_rising_past_the_top_as_revit_lets_it() {
        let mut s = crate::engine::Session::new();
        s.script(
            r#"wall {"points": [[0,0],[6000,0]], "height": 3000}
               window {"at": [3000, 0]}"#,
        )
        .unwrap();
        // Another program's window rises past its wall's top, as Revit lets one: its OverallHeight, the ninth attribute, is 5000.
        let file: String = crate::ifc::export(&s.model)
            .lines()
            .map(|line| match line.split_once("=IFCWINDOW(") {
                Some((at, args)) => {
                    let mut parts: Vec<&str> = args.split(',').collect();
                    parts[8] = "5000.";
                    format!("{at}=IFCWINDOW({}", parts.join(","))
                }
                None => line.to_string(),
            })
            .collect::<Vec<_>>()
            .join("\n");
        let i = ifc(file.as_bytes(), "x").unwrap();
        assert_eq!(i.skipped, Vec::<String>::new(), "nothing is left out");
        let window = only(&i.model, "window");
        assert_eq!(window.len(), 1, "it comes in, its head past the wall's top");
        let t = i.model.opening_type(window[0]).unwrap();
        assert_eq!(t.height, 5000.0, "at its own height");
    }

    #[test]
    fn a_property_named_as_a_parameter_of_a_family_does_not_stop_the_file_from_opening() {
        let mut s = crate::engine::Session::new();
        s.script(
            r#"wall {"points": [[0,0],[8000,0],[8000,6000],[0,6000]], "closed": true}
               component {"family": "Chair", "at": [2000, 2000]}
               parameter {"name": "Depth Of", "kind": "length", "categories": ["component"]}
               parameter {"name": "Supplier", "categories": ["component"]}"#,
        )
        .unwrap();
        let chair = s.model.elements.iter().find(|(_, e)| e.category() == "component").map(|(id, _)| *id).unwrap();
        s.execute("modify", &json!({"id": chair, "params": {"Depth Of": 450, "Supplier": "Acme"}})).unwrap();
        // Another program calls the property by the name of a parameter the starter "Base Cabinet" family has.
        assert!(s.model.families.values().any(|f| f.parameters.iter().any(|p| p.name == "Depth")));
        let file = crate::ifc::export(&s.model).replace("'Depth Of'", "'Depth'");
        let i = ifc(file.as_bytes(), "x").unwrap();
        assert!(!i.model.parameters.contains_key("Depth"), "a family's parameter is not a project parameter too");
        let kept = i.model.elements.values().find(|e| e.category() == "component").and_then(Element::params).unwrap();
        assert_eq!(kept.get("Supplier"), Some(&json!("Acme")), "the other values stay");
        assert!(i.skipped.iter().any(|n| n.contains("Depth") && n.contains("family")), "{:?}", i.skipped);
    }

    #[test]
    fn a_property_set_of_more_parameters_than_a_project_holds_comes_in_up_to_them() {
        let mut s = crate::engine::Session::new();
        s.script(r#"wall {"points": [[0,0],[8000,0],[8000,6000],[0,6000]], "closed": true}"#).unwrap();
        let file = crate::ifc::export(&s.model);
        // Every wall, related to one set of more parameters than a project holds.
        let walls: Vec<String> =
            file.lines().filter(|l| l.contains("=IFCWALL(")).filter_map(|l| l.split('=').next().map(String::from)).collect();
        let n = crate::model::MAX_PROJECT_PARAMETERS + 50;
        let mut extra = String::new();
        let props: Vec<String> = (0..n)
            .map(|i| {
                extra.push_str(&format!("#{}=IFCPROPERTYSINGLEVALUE('P{i}',$,IFCREAL(1.),$);\n", 900_000 + i));
                format!("#{}", 900_000 + i)
            })
            .collect();
        extra.push_str(&format!("#899998=IFCPROPERTYSET('0aaaaaaaaaaaaaaaaaaaaa',$,'Project Parameters',$,({}));\n", props.join(",")));
        extra.push_str(&format!("#899999=IFCRELDEFINESBYPROPERTIES('0bbbbbbbbbbbbbbbbbbbbb',$,$,$,({}),#899998);\n", walls.join(",")));
        let file = file.replacen("ENDSEC;\nEND-ISO", &format!("{extra}ENDSEC;\nEND-ISO"), 1);
        let i = ifc(file.as_bytes(), "x").unwrap();
        assert_eq!(i.model.parameters.len(), crate::model::MAX_PROJECT_PARAMETERS);
        assert!(i.skipped.iter().any(|s| s.contains("parameter")), "{:?}", i.skipped);
    }

    #[test]
    fn a_rooms_colour_comes_back_from_ifc_and_one_without_stays_without() {
        let mut s = crate::engine::Session::new();
        s.script(
            r#"wall {"points": [[0,0],[8000,0],[8000,6000],[0,6000]], "closed": true}
               wall {"points": [[4000,0],[4000,6000]]}
               room {"point": [2000, 3000], "name": "Kitchen"}
               room {"point": [6000, 3000], "name": "Hall"}"#,
        )
        .unwrap();
        let kitchen = s.model.elements.iter().find(|(_, e)| matches!(e, Element::Room(r) if r.name == "Kitchen")).map(|(id, _)| *id);
        s.execute("type", &json!({"category": "room", "name": "Sage", "colour": [214, 229, 210]})).unwrap();
        s.execute("modify", &json!({"id": kitchen, "type": "Sage"})).unwrap();
        let i = ifc(crate::ifc::export(&s.model).as_bytes(), "x").unwrap();
        let colours: BTreeMap<String, Option<[u8; 3]>> = i
            .model
            .elements
            .values()
            .filter_map(|e| if let Element::Room(r) = e { Some((r.name.clone(), i.model.room_colour(r))) } else { None })
            .collect();
        assert_eq!(colours, BTreeMap::from([("Kitchen".to_string(), Some([214, 229, 210])), ("Hall".to_string(), None)]));
    }

    #[test]
    fn components_come_back_from_ifc_where_they_stood() {
        let mut s = crate::engine::Session::new();
        s.script(
            r#"component {"family": "Table", "type": "1600 x 900", "at": [2000, 3000], "angle": 30}
               component {"family": "WC", "at": [-500, 0]}
               component {"family": "WC", "at": [500, 0], "mirrored": true, "offset": 50}
               component {"family": "Bed", "at": [6000, 4000], "angle": -90}
               level {"elevation": 3000, "name": "Level 3"}"#,
        )
        .unwrap();
        let file = crate::ifc::export(&s.model);
        let i = ifc(file.as_bytes(), "x").unwrap();
        assert_eq!(i.skipped, Vec::<String>::new());
        let comps = |m: &Model| -> Vec<crate::model::Component> {
            m.elements.values().filter_map(|e| if let Element::Component(c) = e { Some(c.clone()) } else { None }).collect()
        };
        let (mut before, mut after) = (comps(&s.model), comps(&i.model));
        before.sort_by(|a, b| a.family.cmp(&b.family));
        after.sort_by(|a, b| a.family.cmp(&b.family));
        assert_eq!(after.len(), 4);
        for (a, b) in before.iter().zip(&after) {
            assert_eq!((&a.family, &a.type_name, a.level), (&b.family, &b.type_name, b.level));
            assert_eq!(extent(&s.model, a), extent(&i.model, b), "{} {}", a.family, a.type_name);
        }
        let of = |family: &str| after.iter().rfind(|c| c.family == family).unwrap();
        assert_eq!((of("Table").angle, of("WC").offset), (30.0, 50.0));
        // A mirror image of a type is that type, mirrored.
        let mirrored: Vec<(&str, bool)> = after.iter().filter(|c| c.family == "WC").map(|c| (c.type_name.as_str(), c.mirrored)).collect();
        assert_eq!(mirrored, [("400 x 650", false), ("400 x 650", true)]);
        // Its forms, as the file had them: in their materials, which come in with their colours.
        let bed = &i.model.families["Bed"];
        let mut made_of: Vec<&str> = bed.forms.iter().map(|f| f.material.as_str()).collect();
        made_of.sort_unstable();
        made_of.dedup();
        assert_eq!(made_of, ["Fabric", "Timber"]);
        assert_eq!(i.model.materials["Fabric"].color, s.model.materials["Fabric"].color);
    }

    /// An IFC4 file in mm whose proxies are named `name` and are each a profile through `ring`'s
    /// corners, scaled by its number, extruded `depth` along `dir`.
    fn proxies(name: &str, n: usize, ring: &[(f64, f64)], dir: &str, depth: f64) -> String {
        let mut out = String::from(
            "ISO-10303-21;HEADER;FILE_SCHEMA(('IFC4'));ENDSEC;DATA;
#1=IFCSIUNIT(*,.LENGTHUNIT.,.MILLI.,.METRE.);
#2=IFCUNITASSIGNMENT((#1));
#3=IFCPROJECT('p',$,'Proxies',$,$,$,$,$,#2);
#4=IFCCARTESIANPOINT((0.,0.,0.));
#5=IFCAXIS2PLACEMENT3D(#4,$,$);
#6=IFCLOCALPLACEMENT($,#5);
#7=IFCBUILDINGSTOREY('s',$,'Level 0',$,$,#6,$,$,.ELEMENT.,0.);
",
        );
        let mut ids = Vec::new();
        for k in 0..n {
            let base = 100 + k * 20;
            let scale = 1.0 + k as f64 / 10.0;
            let pts: Vec<String> = ring
                .iter()
                .enumerate()
                .map(|(i, (x, y))| format!("#{}=IFCCARTESIANPOINT(({:.1},{:.1}));", base + i, x * scale, y * scale))
                .collect();
            let refs: Vec<String> = (0..ring.len()).chain([0]).map(|i| format!("#{}", base + i)).collect();
            out.push_str(&format!(
                "{}\n#{l}=IFCPOLYLINE(({}));\n#{pr}=IFCARBITRARYCLOSEDPROFILEDEF(.AREA.,$,#{l});\n#{d}=IFCDIRECTION(({dir}));\n#{x}=IFCEXTRUDEDAREASOLID(#{pr},$,#{d},{depth:.1});\n#{rep}=IFCSHAPEREPRESENTATION($,'Body','SweptSolid',(#{x}));\n#{sh}=IFCPRODUCTDEFINITIONSHAPE($,$,(#{rep}));\n#{at}=IFCCARTESIANPOINT(({}.,0.,0.));\n#{ax}=IFCAXIS2PLACEMENT3D(#{at},$,$);\n#{pl}=IFCLOCALPLACEMENT(#6,#{ax});\n#{e}=IFCBUILDINGELEMENTPROXY('g{k}',$,'{name}',$,$,#{pl},#{sh},$,.ELEMENT.);\n",
                pts.join("\n"),
                refs.join(","),
                k * 3000,
                l = base + 10,
                pr = base + 11,
                d = base + 12,
                x = base + 13,
                rep = base + 14,
                sh = base + 15,
                at = base + 16,
                ax = base + 17,
                pl = base + 18,
                e = base + 19,
            ));
            ids.push(format!("#{}", base + 19));
        }
        out.push_str(&format!("#99=IFCRELCONTAINEDINSPATIALSTRUCTURE('r',$,$,$,({}),#7);\nENDSEC;END-ISO-10303-21;", ids.join(",")));
        out
    }

    /// A closed surface's volume: its triangles' signed tetrahedra, positive while they face out.
    fn volume(pieces: &[crate::family::Piece]) -> f64 {
        pieces.iter().flat_map(|p| p.tris.iter()).map(|[a, b, c]| dot(*a, cross(*b, *c)) / 6.0).sum()
    }

    #[test]
    fn a_clockwise_profile_or_a_downward_sweep_comes_in_turned_out() {
        let clockwise = [(0.0, 0.0), (0.0, 300.0), (500.0, 300.0), (500.0, 0.0)];
        for (dir, ring) in [("0.,0.,1.", &clockwise[..]), ("0.,0.,-1.", &[(0.0, 0.0), (500.0, 0.0), (500.0, 300.0), (0.0, 300.0)][..])] {
            let i = ifc(proxies("Box", 1, ring, dir, 450.0).as_bytes(), "x").unwrap();
            let Some(Element::Component(c)) = only(&i.model, "component").first().copied() else { panic!("no component") };
            let v = volume(&i.model.component_local_pieces(c));
            assert!((v - 500.0 * 300.0 * 450.0).abs() < 1.0, "{dir}: {v}");
        }
    }

    #[test]
    fn more_shapes_of_one_family_than_it_holds_leave_only_the_rest_out() {
        let square = [(0.0, 0.0), (300.0, 0.0), (300.0, 300.0), (0.0, 300.0)];
        let n = crate::family::MAX_FORMS + 3;
        let i = ifc(proxies("Thing:A", n, &square, "0.,0.,1.", 400.0).as_bytes(), "x").unwrap();
        assert_eq!(i.model.families["Thing"].types.len(), crate::family::MAX_FORMS);
        assert_eq!(only(&i.model, "component").len(), crate::family::MAX_FORMS);
        assert_eq!(i.skipped.len(), 3, "{:?}", i.skipped);
        assert!(i.skipped.iter().all(|s| s.contains("Thing")), "{:?}", i.skipped);
    }

    #[test]
    fn a_style_that_holds_itself_shades_its_material_once() {
        let style = "#90=IFCMATERIALDEFINITIONREPRESENTATION($,$,(#91),#80);
#91=IFCSTYLEDREPRESENTATION($,'Style','Material',(#92));
#92=IFCSTYLEDITEM($,(#93),$);
#93=IFCSURFACESTYLE('Brick',.BOTH.,(#93,#94));
#94=IFCSURFACESTYLESHADING(#95,$);
#95=IFCCOLOURRGB($,1.,0.,0.);";
        let file = layered(&meshes("0.,0.,0."), 19, "AXIS2", -100.0).replace("ENDSEC;END", &format!("{style}\nENDSEC;END"));
        let i = ifc(file.as_bytes(), "x").unwrap();
        assert_eq!(i.model.materials["Brick"].color, [255, 0, 0]);
    }

    #[test]
    fn a_layer_of_no_thickness_is_a_membrane() {
        let file = layered(&meshes("0.,0.,0."), 19, "AXIS2", -100.0)
            .replace("IFCMATERIALLAYERSET((#82,#83)", "IFCMATERIALLAYERSET((#82,#87,#83)")
            .replace("ENDSEC;END", "#87=IFCMATERIALLAYER(#81,0.,$,$,$,'Finish',$);\nENDSEC;END");
        let i = ifc(file.as_bytes(), "x").unwrap();
        let Some(Element::Wall(w)) = only(&i.model, "wall").first().copied() else { panic!("no wall") };
        let layers = &i.model.types.wall[&w.type_name].layers;
        assert_eq!(
            layers.iter().map(|l| (l.function, l.thickness)).collect::<Vec<_>>(),
            [(Function::Finish, 150.0), (Function::Membrane, 0.0), (Function::Structure, 50.0)]
        );
    }

    #[test]
    fn a_slab_that_measures_no_thickness_comes_in_as_a_generic_slab_and_the_file_opens() {
        // Half a millimetre thick, of layers that add up to nothing: no floor type can be made of it, so it comes in as a
        // component that remembers it's a slab, with its body.
        let file = layered(&holed("#35=IFCSLAB('f',$,'Slab',$,$,#6,#34,$,.FLOOR.);", 35), 35, "AXIS3", 0.0)
            .replace("#32=IFCEXTRUDEDAREASOLID(#30,$,#31,200.)", "#32=IFCEXTRUDEDAREASOLID(#30,$,#31,0.5)")
            .replace("IFCMATERIALLAYER(#80,150.", "IFCMATERIALLAYER(#80,0.")
            .replace("IFCMATERIALLAYER(#81,50.", "IFCMATERIALLAYER(#81,0.");
        let i = ifc(file.as_bytes(), "x").unwrap();
        i.model.check().unwrap();
        assert!(only(&i.model, "floor").is_empty());
        assert_eq!(only(&i.model, "component").len(), 1);
        assert!(i.model.families.values().any(|f| f.ifc.as_ref().is_some_and(|c| c.class == "IFCSLAB")));
    }

    #[test]
    fn a_slab_stepped_under_is_as_thick_as_it_holds_over_its_outline() {
        let rect = |x0: f64, x1: f64, z: f64| vec![[x0, 0.0, z], [x1, 0.0, z], [x1, 4000.0, z], [x0, 4000.0, z]];
        let outline = |x1: f64| vec![P2(0.0, 0.0), P2(x1, 0.0), P2(x1, 4000.0), P2(0.0, 4000.0)];
        let mut faces = Vec::new();
        prism(&mut faces, rect(0.0, 6000.0, 0.0), [0.0, 0.0, 200.0]);
        assert!((mean_depth(&faces, &outline(6000.0), &[]) - 200.0).abs() < 1e-6);
        // 60 thick over two thirds of it, 300 over the rest: 140 on average.
        let mut faces = Vec::new();
        prism(&mut faces, rect(0.0, 4000.0, 0.0), [0.0, 0.0, 60.0]);
        prism(&mut faces, rect(4000.0, 6000.0, -240.0), [0.0, 0.0, 300.0]);
        assert!((mean_depth(&faces, &outline(6000.0), &[]) - 140.0).abs() < 1e-6);
        // Nothing to hold it over: no depth.
        assert_eq!(mean_depth(&faces, &[], &[]), 0.0);
    }

    #[test]
    fn holes_in_a_slab_come_in_as_its_openings_or_as_the_shafts_through_it() {
        let i = ifc(holed("#35=IFCSLAB('f',$,'Slab',$,$,#6,#34,$,.FLOOR.);", 35).as_bytes(), "x").unwrap();
        assert_eq!(i.skipped, Vec::<String>::new());
        let Some(Element::Floor(f)) = only(&i.model, "floor").first().copied() else { panic!("no floor") };
        assert_eq!(f.openings, [[P2(1000.0, 1000.0), P2(1000.0, 2000.0), P2(2500.0, 2000.0), P2(2500.0, 1000.0)]]);
        let Some(Element::Shaft(sh)) = only(&i.model, "shaft").first().copied() else { panic!("no shaft") };
        assert_eq!(geom::area(&sh.boundary).abs(), 1_000_000.0);
        let floor = i.model.elements.iter().find(|(_, e)| e.category() == "floor").map(|(id, _)| *id);
        assert_eq!(crate::element_json(&i.model, floor.unwrap_or_default())["area_m2"], 21.5, "6 x 4 less 1.5 and 1");
    }

    #[test]
    fn holes_in_a_ceiling_come_in_as_its_openings_or_as_the_shafts_through_it() {
        let i = ifc(holed("#35=IFCCOVERING('f',$,'Ceiling',$,$,#6,#34,$,.CEILING.);", 35).as_bytes(), "x").unwrap();
        assert_eq!(i.skipped, Vec::<String>::new());
        let Some(Element::Ceiling(c)) = only(&i.model, "ceiling").first().copied() else { panic!("no ceiling") };
        assert_eq!(c.openings, [[P2(1000.0, 1000.0), P2(1000.0, 2000.0), P2(2500.0, 2000.0), P2(2500.0, 1000.0)]]);
        assert_eq!(only(&i.model, "shaft").len(), 1);
        let ceiling = i.model.elements.iter().find(|(_, e)| e.category() == "ceiling").map(|(id, _)| *id);
        assert_eq!(crate::element_json(&i.model, ceiling.unwrap_or_default())["area_m2"], 21.5, "6 x 4 less 1.5 and 1");
    }

    #[test]
    fn holes_in_a_roof_come_in_as_its_openings_or_as_the_shafts_through_it() {
        // The slab as a roof, then as the part of one: the opening voids it either way.
        let part = "#35=IFCSLAB('f',$,'Slab',$,$,#6,#34,$,.ROOF.);
#36=IFCROOF('r',$,'Roof',$,$,#6,$,$,.FLAT_ROOF.);
#37=IFCRELAGGREGATES('a',$,$,$,#36,(#35));";
        for (slab, within) in [("#35=IFCROOF('f',$,'Roof',$,$,#6,#34,$,.FLAT_ROOF.);", 35), (part, 36)] {
            let i = ifc(holed(slab, within).as_bytes(), "x").unwrap();
            assert_eq!(i.skipped, Vec::<String>::new());
            let Some(Element::Roof(roof)) = only(&i.model, "roof").first().copied() else { panic!("no roof") };
            assert_eq!(roof.openings, [[P2(1000.0, 1000.0), P2(1000.0, 2000.0), P2(2500.0, 2000.0), P2(2500.0, 1000.0)]]);
            assert_eq!(only(&i.model, "shaft").len(), 1);
        }
    }

    /// An IFC4 file in mm whose roof is a mono-pitch slab, 6 x 4 m and 200 mm thick plumb, as a closed triangle mesh: its
    /// underside 3000 high at its eaves and rising 2000 over the 6 m; `tris` winds its twelve faces.
    fn mono_pitch(tris: &str) -> String {
        let pts = "(0.,0.,3000.),(6000.,0.,5000.),(6000.,4000.,5000.),(0.,4000.,3000.),(0.,0.,3200.),(6000.,0.,5200.),(6000.,4000.,5200.),(0.,4000.,3200.)";
        format!(
            "ISO-10303-21;HEADER;FILE_SCHEMA(('IFC4'));ENDSEC;DATA;
#1=IFCSIUNIT(*,.LENGTHUNIT.,.MILLI.,.METRE.);
#2=IFCUNITASSIGNMENT((#1));
#3=IFCPROJECT('p',$,'Roof',$,$,$,$,$,#2);
#4=IFCCARTESIANPOINT((0.,0.,0.));
#5=IFCAXIS2PLACEMENT3D(#4,$,$);
#6=IFCLOCALPLACEMENT($,#5);
#7=IFCBUILDINGSTOREY('s',$,'Level 0',$,$,$,$,$,.ELEMENT.,0.);
#10=IFCCARTESIANPOINTLIST3D(({pts}));
#11=IFCTRIANGULATEDFACESET(#10,$,.T.,({tris}),$);
#12=IFCSHAPEREPRESENTATION($,'Body','Tessellation',(#11));
#13=IFCPRODUCTDEFINITIONSHAPE($,$,(#12));
#14=IFCROOF('r',$,'Roof',$,$,#6,#13,$,.SHED_ROOF.);
#50=IFCRELCONTAINEDINSPATIALSTRUCTURE('c',$,$,$,(#14),#7);
ENDSEC;END-ISO-10303-21;"
        )
    }

    #[test]
    fn a_roof_mesh_wound_inside_out_comes_in_as_one_wound_outward() {
        // The same slab, its faces wound outward and then each the other way round.
        let outward = "(1,3,2),(1,4,3),(5,6,7),(5,7,8),(1,2,6),(1,6,5),(2,3,7),(2,7,6),(3,4,8),(3,8,7),(4,1,5),(4,5,8)";
        let inward = "(1,2,3),(1,3,4),(5,7,6),(5,8,7),(1,6,2),(1,5,6),(2,7,3),(2,6,7),(3,8,4),(3,7,8),(4,5,1),(4,8,5)";
        let read = |tris: &str| {
            let i = ifc(mono_pitch(tris).as_bytes(), "x").unwrap();
            assert_eq!(i.skipped, Vec::<String>::new());
            let Some(Element::Roof(r)) = only(&i.model, "roof").first().copied() else { panic!("no roof") };
            (r.slope, r.offset, r.overhang, r.gables.clone(), r.boundary.clone())
        };
        let right = read(outward);
        assert_eq!((right.0, right.1), (18.43, 3000.0), "its underside 3000 high at its eaves, rising 2 m over 6");
        assert_eq!(read(inward), right);
    }

    #[test]
    fn an_opening_through_one_roof_leaves_the_roof_over_it_whole() {
        // A roof from -200 to 0 with an opening whose body runs on to 900, and a small roof from 800 to 1000 over it that the
        // opening doesn't void: the hole is the lower roof's alone, and its shaft is as high as that roof.
        let canopy = "#60=IFCCARTESIANPOINT((0.,0.,800.));
#61=IFCAXIS2PLACEMENT3D(#60,$,$);
#62=IFCLOCALPLACEMENT($,#61);
#63=IFCCARTESIANPOINT((4500.,1500.));
#64=IFCAXIS2PLACEMENT2D(#63,$);
#65=IFCRECTANGLEPROFILEDEF(.AREA.,$,#64,2000.,2000.);
#66=IFCEXTRUDEDAREASOLID(#65,$,#31,200.);
#67=IFCSHAPEREPRESENTATION($,'Body','SweptSolid',(#66));
#68=IFCPRODUCTDEFINITIONSHAPE($,$,(#67));
#69=IFCROOF('c',$,'Canopy',$,$,#62,#68,$,.FLAT_ROOF.);";
        let file = holed("#35=IFCROOF('f',$,'Roof',$,$,#6,#34,$,.FLAT_ROOF.);", 35)
            .replace("(#35),#7)", "(#35,#69),#7)")
            .replace("#43=IFCEXTRUDEDAREASOLID(#42,$,#31,200.);", "#43=IFCEXTRUDEDAREASOLID(#42,$,#31,1100.);")
            .replace("ENDSEC;END", &format!("{canopy}\nENDSEC;END"));
        let i = ifc(file.as_bytes(), "x").unwrap();
        assert_eq!(i.skipped, Vec::<String>::new());
        let Some(Element::Shaft(sh)) = only(&i.model, "shaft").first().copied() else { panic!("no shaft") };
        assert_eq!(sh.height, 200.0, "no higher than the roof it voids");
        // Each roof's plan, less its openings and the shafts through it.
        let left = |roof: &crate::model::Roof| -> f64 {
            let m = &i.model;
            m.roof_slabs(roof)
                .iter()
                .map(|(face, rise)| m.less_shafts(face, *rise).0.iter().map(|p| geom::area(p).abs()).sum::<f64>())
                .sum()
        };
        let mut areas: Vec<(f64, f64)> = only(&i.model, "roof")
            .into_iter()
            .filter_map(|e| match e {
                Element::Roof(r) => Some((geom::area(&r.boundary).abs(), left(r))),
                _ => None,
            })
            .collect();
        areas.sort_by(|a, b| a.0.total_cmp(&b.0));
        assert_eq!(areas.len(), 2, "{areas:?}");
        let ((small, small_left), (big, big_left)) = (areas[0], areas[1]);
        assert!((small - 4e6).abs() < 100.0 && (big - 24e6).abs() < 100.0, "{areas:?}");
        assert!((big_left - 21.5e6).abs() < 100.0, "6 x 4 less 1.5 and 1: {areas:?}");
        assert!((small_left - 4e6).abs() < 100.0, "the roof over the opening is whole: {areas:?}");
    }

    #[test]
    fn bodies_read_ahead_on_every_core_make_the_model_reading_them_one_by_one_makes() {
        // Twenty storeys, several batches of walls and of rooms; and three, less than a batch of anything.
        for m in [crate::sample::highrise(20).unwrap(), crate::sample::highrise(3).unwrap()] {
            let text = crate::ifc::export(&m);
            let ahead = ifc(text.as_bytes(), "t").unwrap();
            ONE_BY_ONE.with(|c| c.set(true));
            let mut one = ifc(text.as_bytes(), "t").unwrap();
            ONE_BY_ONE.with(|c| c.set(false));
            // A project's own number is drawn at random as it is made.
            one.model.uid = ahead.model.uid;
            assert!(ahead.model.elements.len() > AHEAD || m.elements.len() < AHEAD, "{}", ahead.model.elements.len());
            assert_eq!(ahead.skipped, one.skipped);
            assert!(ahead.model == one.model, "the same model either way");
        }
    }

    #[test]
    fn from_step_names_elements_as_ifc_does() {
        // A file's text, and the file already parsed with the seed of that text, make one model:
        // the text may be freed once it is parsed.
        let file = holed("#35=IFCSLAB('f',$,'Slab',$,$,#6,#34,$,.FLOOR.);", 35);
        let text = file.as_bytes();
        let hash = seed(text);
        let parsed = step::parse(text).unwrap();
        let from_text = Model { uid: 0, ..ifc(text, "x").unwrap().model };
        let from_file = Model { uid: 0, ..from_step(parsed, "x", hash, &Budget::none()).unwrap().model };
        assert_eq!(from_file, from_text);
        // The seed names the elements the file leaves unnamed: another seed is another model.
        let other = Model { uid: 0, ..from_step(step::parse(text).unwrap(), "x", hash ^ 1, &Budget::none()).unwrap().model };
        assert_ne!(other, from_text);
    }

    #[test]
    fn open_seeds_elements_as_ifc_does() {
        // The command path hashes, parses, drops the text and imports: the model is `ifc`'s, GUIDs and all.
        let text = holed("#35=IFCSLAB('f',$,'Slab',$,$,#6,#34,$,.FLOOR.);", 35);
        let dir = std::env::temp_dir().join(format!("bimcraft-test-{}-open-seeds-elements", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("holes.ifc");
        std::fs::write(&path, &text).unwrap();
        let mut s = crate::engine::Session::new();
        s.execute("open", &json!({"path": path})).unwrap();
        let guids = |m: &Model| {
            let mut out: Vec<Guid> = m.elements.with_guids().map(|(_, g, _)| g).collect();
            out.sort_unstable();
            out
        };
        assert_eq!(guids(&s.model), guids(&ifc(text.as_bytes(), "holes").unwrap().model));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_file_written_back_keeps_its_project_site_and_building_globalids() {
        let ring = [(0.0, 0.0), (500.0, 0.0), (500.0, 300.0), (0.0, 300.0)];
        let (project, site, building) = ("2O2Fr$t4X7Zf8NOew3FLOH", "1hqIFTRjfV6AWq_bMtnZwI", "0yJ5ayD3P8tx3eUBfrjlEx");
        let spatial = format!(
            "#8=IFCSITE('{site}',$,'Site',$,$,#6,$,$,.ELEMENT.,$,$,$,$,$);\n#9=IFCBUILDING('{building}',$,'B',$,$,#6,$,$,.ELEMENT.,$,$,$);\n#7=IFCBUILDINGSTOREY"
        );
        let (storey, element) = ("3Gx9R2kLp0YtWq8ZbNc1Vd", "0Kt7mQ2sXy4Hb9LcRw3PzA");
        let file = proxies("Box", 1, &ring, "0.,0.,1.", 450.0)
            .replace("IFCPROJECT('p'", &format!("IFCPROJECT('{project}'"))
            .replace("IFCBUILDINGSTOREY('s'", &format!("IFCBUILDINGSTOREY('{storey}'"))
            .replace("IFCBUILDINGELEMENTPROXY('g0'", &format!("IFCBUILDINGELEMENTPROXY('{element}'"))
            .replace("#7=IFCBUILDINGSTOREY", &spatial);
        // Every GlobalId an export writes, each once.
        let unique = |text: &str| {
            let ids: Vec<&str> = text.lines().filter_map(|l| l.split_once("('")).filter_map(|(_, rest)| rest.get(..22)).collect();
            let set: HashSet<&str> = ids.iter().copied().collect();
            assert_eq!(set.len(), ids.len(), "a GlobalId written twice: {text}");
        };
        // Each read is a project of its own, but what the file named keeps its name: read twice, written twice, the same, and
        // beside the storey's and the element's own.
        let read = || ifc(file.as_bytes(), "x").unwrap().model;
        let (first, second) = (crate::ifc::export(&read()), crate::ifc::export(&read()));
        for (class, id) in [("IFCPROJECT", project), ("IFCSITE", site), ("IFCBUILDING", building), ("IFCBUILDINGSTOREY", storey)] {
            let written = format!("={class}('{id}'");
            assert!(first.contains(&written) && second.contains(&written), "{class} is written as {id}: {first}");
        }
        assert!(first.contains(&format!("('{element}'")), "the element keeps its own: {first}");
        unique(&first);
        // They go with the project's file, and come back from it.
        let m = read();
        let (back, left_out) = Model::read(&serde_json::to_string(&m).unwrap()).unwrap();
        assert!(left_out.is_empty(), "{left_out:?}");
        assert_eq!(back.spatial_guids, m.spatial_guids);
        // A file that gives its site the GlobalId of an element keeps it for the element; the site's is the export's own.
        let reused = file.replace(&format!("IFCSITE('{site}'"), &format!("IFCSITE('{element}'"));
        let m = ifc(reused.as_bytes(), "x").unwrap().model;
        assert_eq!(m.spatial_guids.site, None);
        unique(&crate::ifc::export(&m));
        // A file whose GlobalIds aren't GlobalIds keeps none, and its export makes its own, as a project of BIMCraft's does.
        let unnamed = ifc(proxies("Box", 1, &ring, "0.,0.,1.", 450.0).as_bytes(), "x").unwrap().model;
        assert_eq!(unnamed.spatial_guids, crate::ifc::SpatialGuids::default());
        // A project of BIMCraft's own has none, writes none in its file, and exports the same GlobalIds every time.
        let native = crate::engine::Session::new().model;
        assert!(serde_json::to_value(&native).unwrap().get("spatial_guids").is_none());
        let project_line = |text: &str| text.lines().find(|l| l.contains("=IFCPROJECT(")).map(str::to_string);
        assert_eq!(project_line(&crate::ifc::export(&native)), project_line(&crate::ifc::export(&native)));
    }

    #[test]
    fn a_file_reads_the_same_every_time() {
        // Its slab's and its shaft's rings, and a second project, in metres, after its own: each
        // read hashes afresh, so whatever came in a hash's order would change from read to read.
        let more = "#60=IFCSIUNIT(*,.LENGTHUNIT.,$,.METRE.);\n#61=IFCUNITASSIGNMENT((#60));\n#62=IFCPROJECT('q',$,'Other',$,$,$,$,$,#61);";
        let file = holed("#35=IFCSLAB('f',$,'Slab',$,$,#6,#34,$,.FLOOR.);", 35).replace("ENDSEC;END", &format!("{more}\nENDSEC;END"));
        // Each read is a project of its own, its uid seeding the GlobalIds the file doesn't give; the rest the same.
        let read = || Model { uid: 0, ..ifc(file.as_bytes(), "x").unwrap().model };
        let first = read();
        for _ in 0..8 {
            assert_eq!(read(), first);
        }
    }

    #[test]
    fn a_model_at_map_coordinates_comes_near_the_origin() {
        let i = ifc(meshes("500000000.,5000000000.,0.").as_bytes(), "x").unwrap();
        let Some(Element::Wall(w)) = only(&i.model, "wall").first().copied() else { panic!("no wall") };
        assert_eq!((w.start, w.end), (P2(0.0, 0.0), P2(0.0, 5000.0)));
        assert_eq!(i.moved, Some(P2(-500_001_000.0, -5_000_002_000.0)));
    }

    /// Where element `e` of `m` stands, to tell it from the others of its category: a wall's middle, a door's and a window's the
    /// middle of their wall, a component's point, a railing's the length of its host's category (none: 0); there is one of each
    /// of the others in these projects.
    fn spot(m: &Model, e: &Element) -> Option<(i64, i64)> {
        let at = |p: P2| (p.0.round() as i64, p.1.round() as i64);
        Some(match e {
            Element::Wall(w) => at((w.start + w.end) * 0.5),
            Element::Door(o) | Element::Window(o) => at(m.wall(o.host).map(|w| (w.start + w.end) * 0.5)?),
            Element::Component(c) => at(c.at),
            Element::Railing(r) => (r.host.and_then(|h| m.elements.get(h)).map_or(0, |h| h.category().len() as i64), 0),
            _ => (0, 0),
        })
    }

    /// What each element of `m` holds of its phase and its option, by category and where it stands: a mark, or a property
    /// another program wrote, is no part of what these tests are about.
    fn held(m: &Model) -> BTreeMap<(&'static str, (i64, i64)), serde_json::Value> {
        use crate::phasing::{CREATED, DEMOLISHED, OPTION};
        let phased = |e: &Element| -> BTreeMap<String, serde_json::Value> {
            e.params()
                .into_iter()
                .flatten()
                .filter(|(k, _)| [CREATED, DEMOLISHED, OPTION].contains(&k.as_str()))
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect()
        };
        m.elements.values().filter(|e| e.params().is_some()).filter_map(|e| Some(((e.category(), spot(m, e)?), json!(phased(e))))).collect()
    }

    /// What each element of `m` that can be phased is in phase `phase`, keyed as `held` keys them.
    fn standing(m: &Model, phase: &str) -> BTreeMap<(&'static str, (i64, i64)), Option<crate::phasing::Status>> {
        let at = crate::phasing::index(m, phase).unwrap_or(0);
        m.elements
            .values()
            .filter(|e| e.params().is_some())
            .filter_map(|e| Some(((e.category(), spot(m, e)?), crate::phasing::status(m, e, at))))
            .collect()
    }

    /// A project's phasing, as a project file holds it.
    fn phasing_of(m: &Model) -> serde_json::Value {
        json!({"phases": m.phases, "filters": m.phase_filters, "overrides": m.phase_overrides, "sets": m.option_sets})
    }

    #[test]
    fn phases_and_design_options_survive_save_as_ifc_and_open() {
        use crate::graphics::testing::{house, run};
        let mut s = crate::engine::Session::new();
        let walls = house(&mut s);
        let door = run(&mut s, "door", json!({"at": [2000, 0]}))["id"].as_u64().unwrap();
        run(&mut s, "window", json!({"at": [8000, 3000]}));
        let late = run(&mut s, "door", json!({"at": [8000, 1500]}))["id"].as_u64().unwrap();
        let room = run(&mut s, "room", json!({"point": [4000, 3000]}))["id"].as_u64().unwrap();
        let chair = run(&mut s, "component", json!({"family": "Chair", "at": [2000, 2000]}))["id"].as_u64().unwrap();
        run(&mut s, "phase", json!({"name": "Landscape"}));
        let filter = json!({"name": "Renovation", "new": "overridden", "existing": "by-category", "demolished": "not-displayed", "temporary": "not-displayed"});
        run(&mut s, "phase_filter", filter);
        run(&mut s, "phase", json!({"overrides": {"new": {"cut": {"color": [0, 0, 200]}}}}));
        run(&mut s, "option", json!({"set": "Facade", "options": ["Brick", "Glass"], "primary": "Glass"}));
        run(&mut s, "option", json!({"set": "Roof", "options": ["Hip", "Gable", "Flat"]}));
        for (id, values) in [
            (walls[1], json!({"Phase Created": "New Construction"})),
            (walls[2], json!({"Phase Demolished": "Demolition", "Design Option": "Facade: Brick"})),
            (walls[3], json!({"Phase Created": "Demolition", "Phase Demolished": "New Construction"})),
            // The first phase, said and not: a door that says it doesn't follow its wall, even one made later, and neither
            // does a chair.
            (door, json!({"Phase Created": "Existing"})),
            (late, json!({"Phase Created": "Existing"})),
            (room, json!({"Design Option": "Roof: Gable"})),
            (chair, json!({"Phase Created": "Existing", "Design Option": "Facade: Glass"})),
        ] {
            run(&mut s, "modify", json!({"id": id, "params": values}));
        }
        let path = std::env::temp_dir().join(format!("bimcraft-phasing-{}.ifc", std::process::id()));
        run(&mut s, "save", json!({"path": path.to_str().unwrap()}));
        let mut t = crate::engine::Session::new();
        let r = run(&mut t, "open", json!({"path": path.to_str().unwrap()}));
        let _ = std::fs::remove_file(&path);
        assert_eq!(r["skipped"], json!([]));
        assert_eq!(phasing_of(&t.model), phasing_of(&s.model), "the phases in order, the filters, the overrides and the sets");
        assert_eq!(t.model.phases, ["Existing", "Demolition", "New Construction", "Landscape"]);
        let (before, after) = (held(&s.model), held(&t.model));
        assert_eq!(after.len(), 9, "four walls, two doors, a window, a room and a chair");
        assert_eq!(after, before, "every element holds what it held, and the others hold none");
        // What it comes to, in every phase: the window follows its wall into the new phase, and the door made in the first
        // is there before the wall it is in.
        for phase in &s.model.phases {
            assert_eq!(standing(&t.model, phase), standing(&s.model, phase), "in {phase}");
        }
        assert_eq!(standing(&s.model, "Existing")[&("door", (8000, 3000))], Some(crate::phasing::Status::New));
        assert_eq!(standing(&s.model, "Existing")[&("wall", (8000, 3000))], None);
    }

    #[test]
    fn every_kind_of_element_that_holds_parameters_keeps_its_phase_and_option() {
        use crate::graphics::testing::run;
        let mut s = crate::engine::Session::new();
        s.script(
            r#"wall {"points": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]], "closed": true}
               door {"at": [4000, 0]}
               window {"at": [8000, 3000]}
               room {"point": [4000, 3000]}
               floor {}
               ceiling {"point": [4000, 3000]}
               roof {}
               column {"at": [3000, 5500]}
               component {"family": "Chair", "at": [2000, 2000]}
               phase {"name": "Landscape"}
               option {"set": "Facade", "options": ["Brick", "Glass"]}"#,
        )
        .unwrap();
        let stair =
            run(&mut s, "stair", json!({"start": [20000, 0], "angle": 90, "width": 1100, "landings": [{"at": 9, "turn": 180}]}))["id"]
                .clone();
        run(&mut s, "railing", json!({"host": stair}));
        let ramp =
            run(&mut s, "ramp", json!({"start": [30000, 0], "angle": 0, "height": 450, "landings": [{"at": 300, "turn": -90}]}))["id"]
                .clone();
        run(&mut s, "railing", json!({"host": ramp, "side": "left"}));
        run(&mut s, "railing", json!({"path": [[0, -500], [3000, -500]]}));
        // Each of them holds something of its own: the kinds that have more than one differ within the kind.
        let values = [
            json!({"Phase Created": "New Construction"}),
            json!({"Phase Demolished": "New Construction"}),
            json!({"Design Option": "Facade: Glass"}),
            json!({"Phase Created": "Existing", "Design Option": "Facade: Brick"}),
            json!({"Phase Created": "New Construction", "Phase Demolished": "Landscape", "Design Option": "Facade: Glass"}),
        ];
        let ids: Vec<Id> = s.model.elements.iter().filter(|(_, e)| e.params().is_some()).map(|(id, _)| *id).collect();
        for (i, id) in ids.iter().enumerate() {
            run(&mut s, "modify", json!({"id": id, "params": values[i % values.len()]}));
        }
        let path = std::env::temp_dir().join(format!("bimcraft-phasing-kinds-{}.ifc", std::process::id()));
        run(&mut s, "save", json!({"path": path.to_str().unwrap()}));
        let mut t = crate::engine::Session::new();
        let r = run(&mut t, "open", json!({"path": path.to_str().unwrap()}));
        let _ = std::fs::remove_file(&path);
        assert_eq!(r["skipped"], json!([]));
        let (before, after) = (held(&s.model), held(&t.model));
        let kinds: BTreeSet<&str> = before.keys().map(|(cat, _)| *cat).collect();
        assert_eq!(kinds.len(), 12, "all twelve kinds that hold parameters: {kinds:?}");
        assert_eq!(after, before);
        for phase in &s.model.phases {
            assert_eq!(standing(&t.model, phase), standing(&s.model, phase), "in {phase}");
        }
    }

    #[test]
    fn names_in_other_scripts_and_with_quotes_come_back_whole() {
        use crate::graphics::testing::{house, run};
        let mut s = crate::engine::Session::new();
        run(&mut s, "new", json!({"language": "pt"}));
        let walls = house(&mut s);
        // What a STEP string and the JSON inside one both have to escape, and what neither writes in ASCII.
        let (phase, set, option) = (r#"O'Neil "Anexo" \ fase ç 😀"#, "Fachada", r#"Vidro "temperado""#);
        run(&mut s, "phase", json!({"name": phase}));
        run(&mut s, "option", json!({"set": set, "options": [option, "Tijolo"]}));
        run(&mut s, "phase_filter", json!({"name": r#"Só o "novo""#, "new": "by-category", "existing": "not-displayed"}));
        run(&mut s, "modify", json!({"id": walls[1], "params": {"Phase Created": phase, "Design Option": format!("{set}: {option}")}}));
        run(&mut s, "modify", json!({"id": walls[2], "params": {"Phase Created": "Nova construção"}}));
        let path = std::env::temp_dir().join(format!("bimcraft-phasing-names-{}.ifc", std::process::id()));
        run(&mut s, "save", json!({"path": path.to_str().unwrap()}));
        let mut t = crate::engine::Session::new();
        let r = run(&mut t, "open", json!({"path": path.to_str().unwrap()}));
        let _ = std::fs::remove_file(&path);
        assert_eq!(r["skipped"], json!([]));
        assert_eq!(phasing_of(&t.model), phasing_of(&s.model));
        assert_eq!(t.model.phases, ["Existente", "Demolição", "Nova construção", phase]);
        assert_eq!(held(&t.model), held(&s.model));
    }

    /// The file BIMCraft writes of a house with a wall made in a later phase, one made then and taken down in another, one in
    /// an option, and the project's own filter and overrides.
    fn phased_file() -> String {
        use crate::graphics::testing::{house, run};
        let mut s = crate::engine::Session::new();
        let walls = house(&mut s);
        run(&mut s, "option", json!({"set": "Facade", "options": ["Brick", "Glass"]}));
        run(&mut s, "phase_filter", json!({"name": "Renovation", "new": "overridden", "temporary": "not-displayed"}));
        run(&mut s, "phase", json!({"overrides": {"new": {"cut": {"color": [0, 0, 200]}}}}));
        for (id, values) in [
            (walls[1], json!({"Phase Created": "New Construction"})),
            (walls[2], json!({"Phase Created": "Demolition", "Phase Demolished": "New Construction"})),
            (walls[3], json!({"Design Option": "Facade: Glass"})),
        ] {
            run(&mut s, "modify", json!({"id": id, "params": values}));
        }
        crate::ifc::export(&s.model)
    }

    #[test]
    fn an_ifc_without_the_phasing_set_opens_as_a_new_project_does() {
        let new = Model::new("x");
        let usual = phasing_of(&new);
        let mut s = crate::engine::Session::new();
        s.script(crate::sample::SAMPLE).unwrap();
        // A file from another tool, and one of BIMCraft's own that uses no phases.
        for file in [meshes("0.,0.,0."), crate::ifc::export(&s.model)] {
            let i = ifc(file.as_bytes(), "x").unwrap();
            assert_eq!(phasing_of(&i.model), usual);
            assert!(held(&i.model).values().all(|v| v == &json!({})), "no element holds a phase or an option");
            // A set another tool calls its own, with a `Phase Created` in it, isn't BIMCraft's to read.
            let walls: Vec<String> =
                file.lines().filter(|l| l.contains("=IFCWALL(")).filter_map(|l| l.split('=').next().map(String::from)).collect();
            let foreign = format!(
                "#899990=IFCPROPERTYSINGLEVALUE('Phase Created',$,IFCLABEL('New Construction'),$);\n\
                 #899991=IFCPROPERTYSET('0aaaaaaaaaaaaaaaaaaaaa',$,'Phasing',$,(#899990));\n\
                 #899992=IFCRELDEFINESBYPROPERTIES('0bbbbbbbbbbbbbbbbbbbbb',$,$,$,({}),#899991);\n",
                walls.join(",")
            );
            let end = file.rfind("ENDSEC;").unwrap();
            let theirs = format!("{}{foreign}{}", &file[..end], &file[end..]);
            assert!(theirs.contains("'Phasing'"));
            let i = ifc(theirs.as_bytes(), "x").unwrap();
            assert_eq!(phasing_of(&i.model), usual);
            assert!(held(&i.model).values().all(|v| v == &json!({})), "{:?}", held(&i.model));
        }
    }

    #[test]
    fn a_phasing_set_that_breaks_a_rule_is_left_out_and_the_elements_stay() {
        let file = phased_file();
        let base = ifc(file.as_bytes(), "x").unwrap();
        assert_eq!(base.skipped, Vec::<String>::new());
        let good = held(&base.model);
        let wall = |x, y| ("wall", (x, y));
        // The walls: the south one holds nothing, the east a phase, the north a phase and a demolition, the west an option.
        assert_eq!(good[&wall(8000, 3000)], json!({"Phase Created": "New Construction"}));
        assert_eq!(good[&wall(4000, 6000)], json!({"Phase Created": "Demolition", "Phase Demolished": "New Construction"}));
        assert_eq!(good[&wall(0, 3000)], json!({"Design Option": "Facade: Glass"}));
        let text = |name: &str, value: &str| format!("IFCPROPERTYSINGLEVALUE('{name}',$,IFCTEXT('{value}'),$)");
        // (what to change in the file, what is then left out of the model, and what the import says).
        let cases = [
            (
                text("Phase Created", "New Construction"),
                text("Phase Created", "Nowhere"),
                vec![(wall(8000, 3000), json!({}))],
                "phase or design option",
            ),
            (
                text("Phase Demolished", "New Construction"),
                text("Phase Demolished", "Existing"),
                vec![(wall(4000, 6000), json!({"Phase Created": "Demolition"}))],
                "before",
            ),
            (
                text("Design Option", "Facade: Glass"),
                text("Design Option", "Roof: Gable"),
                vec![(wall(0, 3000), json!({}))],
                "phase or design option",
            ),
            // A project that can't have these phases falls back to a new project's, which
            // name Demolition and New Construction too: the values that name them stand.
            (
                "IFCTEXT('Existing'),IFCTEXT('Demolition')".into(),
                "IFCTEXT('Existing'),IFCTEXT('Existing')".into(),
                vec![],
                "the project's phases",
            ),
            // A list with something in it that isn't a name.
            (
                "IFCTEXT('Existing'),IFCTEXT('Demolition')".into(),
                "IFCTEXT('Existing'),IFCINTEGER(7)".into(),
                vec![],
                "the project's phases: it isn't a list of names",
            ),
            (r#"{"Facade":"#.into(), r#"{"Facade"#.into(), vec![(wall(0, 3000), json!({}))], "the project's design option sets"),
            (r#""primary":"Brick""#.into(), r#""primary":"Nope""#.into(), vec![(wall(0, 3000), json!({}))], "its primary"),
            (r#""temporary":"not-displayed""#.into(), r#""temporary":"gone""#.into(), vec![], "the project's phase filters"),
            ("[0,0,200]".into(), "[0,0,999]".into(), vec![], "the project's phase overrides"),
        ];
        for (from, to, left_out, says) in cases {
            assert!(file.contains(&from), "{from}");
            let i = ifc(file.replacen(&from, &to, 1).as_bytes(), "x").unwrap_or_else(|e| panic!("{to}: {e}"));
            assert!(i.skipped.iter().any(|s| s.contains(says)), "{to}: {says}: {:?}", i.skipped);
            let mut want = good.clone();
            want.extend(left_out);
            let (got, usual) = (held(&i.model), phasing_of(&Model::new("x")));
            assert_eq!(got, want, "{to}");
            // What can't be had is the project's own, not a mix: it has the usual one.
            let kept = phasing_of(&i.model);
            match says {
                s if s.starts_with("the project's phases") => assert_eq!(kept["phases"], usual["phases"]),
                "the project's phase filters" => assert_eq!(kept["filters"], usual["filters"]),
                "the project's phase overrides" => assert_eq!(kept["overrides"], usual["overrides"]),
                "the project's design option sets" | "its primary" => assert_eq!(kept["sets"], usual["sets"]),
                _ => assert_eq!(kept, phasing_of(&base.model), "{to}"),
            }
        }
    }

    /// `file` with every property called `name` holding `value`, in STEP.
    fn with_value(file: &str, name: &str, value: &str) -> String {
        file.lines()
            .map(|l| match l.split_once('=') {
                Some((head, body)) if body.starts_with(&format!("IFCPROPERTYSINGLEVALUE('{name}',")) => {
                    format!("{head}=IFCPROPERTYSINGLEVALUE('{name}',$,{value},$);")
                }
                Some((head, body)) if body.starts_with(&format!("IFCPROPERTYLISTVALUE('{name}',")) => {
                    format!("{head}=IFCPROPERTYLISTVALUE('{name}',$,{value},$);")
                }
                _ => l.to_string(),
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    #[test]
    fn nothing_a_phasing_set_holds_stops_a_file_from_opening_or_takes_an_element_with_it() {
        let file = phased_file();
        let base = ifc(file.as_bytes(), "x").unwrap();
        let deep = format!("{}{}", "[".repeat(5000), "]".repeat(5000));
        let nasty = [
            "$".to_string(),
            "IFCTEXT('')".into(),
            "IFCTEXT('x')".into(),
            "IFCTEXT('{')".into(),
            "IFCTEXT('null')".into(),
            "IFCTEXT('[]')".into(),
            "IFCTEXT('{}')".into(),
            r#"IFCTEXT('{"a":1}')"#.into(),
            r#"IFCTEXT('"x"')"#.into(),
            r#"IFCTEXT('{"": {"options": [], "primary": ""}}')"#.into(),
            r#"IFCTEXT('{"S": {"options": ["a"], "primary": "a"}, "T: U": {"options": ["a"], "primary": "a"}}')"#.into(),
            format!("IFCTEXT('{deep}')"),
            format!("IFCTEXT('{}')", "x".repeat(300)),
            "IFCTEXT('\\X2\\D83D\\X0\\')".into(),
            "IFCINTEGER(7)".into(),
            "IFCREAL(1.5)".into(),
            "IFCBOOLEAN(.T.)".into(),
            "(IFCTEXT('a'),IFCTEXT('a'))".into(),
            format!("({})", vec!["IFCTEXT('p')"; 200].join(",")),
            "()".into(),
            "#999".into(),
        ];
        for name in
            ["Phases", "Phase Filters", "Phase Overrides", "Design Option Sets", "Phase Created", "Phase Demolished", "Design Option"]
        {
            for value in &nasty {
                let i = ifc(with_value(&file, name, value).as_bytes(), "x").unwrap_or_else(|e| panic!("{name} = {value:.60}: {e}"));
                assert_eq!(i.model.elements.len(), base.model.elements.len(), "{name} = {value:.60}");
                assert!(i.model.check().is_ok(), "{name} = {value:.60}");
            }
        }
    }
}
