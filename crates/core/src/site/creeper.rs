//! Creepers ([planting](../../../../docs/areas/planting.md#creepers)): an area sketched on a plane at any angle (a wall's
//! face, a roof's slope, a level, a 3D view's work plane), grown over with the little leaves of a climbing plant. It is one
//! element: no file holds its leaves, where each grows is worked out from its area and its type's density and seed, once
//! until either changes ([`Model::creeper_leaves`]). What it is of, how thick and how large its leaves are, how they are drawn and
//! what they are made of are its type's ([`CreeperType`]).
//!
//! A view holds a leaf's shape once, however many leaves and creepers there are: each leaf is a copy of it, a place and three
//! axes ([`copies`]), as components are copies of their families' shapes, on the graphics card too.
//!
//! A leaf's stalk is on the plane and its tip stands off it, so the leaf's own plane is [`TILT`] degrees to the creeper's,
//! each turned its own way; on a wall the tips hang down rather than up. A 3D view draws a leaf as one triangle, or, where
//! its type's leaves are low-poly, as a leaf of the low-poly climber's ([`crate::plants::lowpoly::leaf`]).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::commands::{absent, bad, element_id, hundredth, level_param, num, only, ring, sketched, string};
use crate::component_geometry::ComponentInstance;
use crate::engine::Session;
use crate::family::Category;
use crate::geom::{self, P2};
use crate::ids::Guid;
use crate::library::{Entry, Kind};
use crate::model::{Element, Id, MAX_COORD, MAX_POINTS, Model, TOL};
use crate::plants::{generic, lowpoly};
use crate::render::Rgb;
use crate::site::scatter::Rng;
use crate::view3d::{P3, add, cross, dot, mul, sub};
use crate::workplane::{Frame, Surface, WorkPlane};

/// The least and the most a leaf's plane is tilted from the creeper's, degrees.
pub const TILT: [f64; 2] = [25.0, 50.0];
/// Leaves a square metre: what a new type has, the fewest and the most.
pub const DENSITY: f64 = 200.0;
pub const MIN_DENSITY: f64 = 1.0;
pub const MAX_DENSITY: f64 = 2_000.0;
/// How long a leaf is, mm: a new type's, the shortest and the longest. Each leaf is up to a fifth more or less.
pub const LEAF: f64 = 100.0;
pub const MIN_LEAF: f64 = 10.0;
pub const MAX_LEAF: f64 = 1_000.0;
/// The most leaves one creeper has.
pub const MAX_LEAVES: usize = 100_000;
/// The most a view draws: a creeper of more is drawn with this many, larger, so that it looks as covered and no view waits for it.
pub const MAX_DRAWN: usize = 20_000;
/// How far off its plane a corner given in space may be, mm.
const OFF_PLANE: f64 = 10.0;
/// The type a project's first creeper brings, and the plant it is of: common ivy.
pub const DEFAULT_TYPE: &str = "Hedera helix";

/// How a type's leaves are drawn in 3D views.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LeafStyle {
    /// A triangle each.
    #[default]
    Simple,
    /// A leaf of the low-poly climber's each, two triangles in its tones.
    LowPoly,
}

/// A creeper type: its plant, how thick and how large its leaves grow, how they are drawn and what they are made of.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CreeperType {
    /// The planting family and the type of it that it is of.
    pub family: String,
    #[serde(rename = "type")]
    pub type_name: String,
    /// Leaves a square metre.
    pub density: f64,
    /// How long a leaf is, mm.
    pub leaf_size: f64,
    /// What its leaves are scattered by.
    #[serde(default)]
    pub seed: u64,
    #[serde(default)]
    pub leaves: LeafStyle,
    /// Its leaves' material; none, its plant's foliage.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub material: String,
}

impl CreeperType {
    /// A new type of a plant.
    fn of((family, type_name): (String, String)) -> CreeperType {
        CreeperType { family, type_name, density: DENSITY, leaf_size: LEAF, seed: 1, leaves: LeafStyle::Simple, material: String::new() }
    }

    /// The names it holds of library entries.
    pub(crate) fn names_mut(&mut self, f: &mut crate::names::Sink) {
        use crate::names::Slot;
        let CreeperType { family, type_name, density: _, leaf_size: _, seed: _, leaves: _, material } = self;
        crate::library::family_and_type(family, type_name, &mut |k, n| f(Slot::on("plant"), k, n));
        crate::names::material(material, Slot::MATERIAL, f);
    }
}

/// A creeper: its plane, its outline there and its type. Outlines are in the plane's own
/// coordinates from `origin`, across it (level) and up it, as [`Frame::point`] takes them.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Creeper {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
    pub level: Guid,
    /// The point of its plane its outline is measured from: x and y in the model, z over its level.
    pub origin: P3,
    /// The way its plane faces, which its leaves grow towards: a unit vector.
    pub normal: P3,
    pub boundary: Vec<P2>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub openings: Vec<Vec<P2>>,
    /// Its [`CreeperType`].
    #[serde(rename = "type")]
    pub type_name: String,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub params: BTreeMap<String, Value>,
}

impl Creeper {
    /// Its plane, in the model.
    pub fn frame(&self, m: &Model) -> Frame {
        self.frame_over(m.elevation(self.level))
    }

    fn frame_over(&self, elevation: f64) -> Frame {
        Frame { origin: [self.origin[0], self.origin[1], self.origin[2] + elevation], normal: self.normal }
    }

    /// How much of its plane it covers, mm².
    pub fn area(&self) -> f64 {
        (geom::area(&self.boundary).abs() - self.openings.iter().map(|o| geom::area(o).abs()).sum::<f64>()).max(0.0)
    }

    /// Its type.
    pub fn kind<'a>(&self, m: &'a Model) -> Option<&'a CreeperType> {
        m.types.creeper.get(&self.type_name)
    }

    /// How many leaves it has.
    pub fn count(&self, m: &Model) -> usize {
        self.kind(m).map_or(0, |t| self.count_at(t.density))
    }

    /// How many it has at `density` a square metre.
    fn count_at(&self, density: f64) -> usize {
        let n = (self.area() / 1e6 * density).round();
        if n.is_finite() { (n as usize).max(1) } else { 0 }
    }

    /// Its outline and its openings, in the model.
    pub fn rings(&self, m: &Model) -> Vec<Vec<P3>> {
        let f = self.frame(m);
        std::iter::once(&self.boundary).chain(&self.openings).map(|r| r.iter().map(|q| f.point(*q)).collect()).collect()
    }

    /// Its outline and its openings as they lie in plan.
    pub fn plan(&self, m: &Model) -> Vec<Vec<P2>> {
        self.rings(m).into_iter().map(|r| r.into_iter().map(|p| P2(p[0], p[1])).collect()).collect()
    }

    /// Taken by `map`, a move, a turn or a mirror image in plan: its corners go to their images, and it faces the way the
    /// image of its face does.
    pub fn moved(&mut self, map: &dyn Fn(P2) -> P2) {
        let taken = |p: P3| {
            let q = map(P2(p[0], p[1]));
            [q.0, q.1, p[2]]
        };
        let was = self.frame_over(0.0);
        let origin = taken(was.origin);
        // A direction, taken a long way out so the micron a point is kept to costs it nothing.
        const FAR: f64 = 1e6;
        let (o, n) = (map(P2(0.0, 0.0)), map(P2(self.normal[0] * FAR, self.normal[1] * FAR)));
        let normal = [(n.0 - o.0) / FAR, (n.1 - o.1) / FAR, self.normal[2]];
        let size = dot(normal, normal).sqrt();
        // One moved alone keeps its plane to the last digit.
        let normal = if sub(normal, self.normal).iter().all(|d| d.abs() < 1e-9) || size.is_nan() || size <= 1e-9 {
            self.normal
        } else {
            mul(normal, 1.0 / size)
        };
        let now = Frame { origin, normal };
        for q in std::iter::once(&mut self.boundary).chain(&mut self.openings).flatten() {
            *q = crate::commands::micron(now.coordinates(taken(was.point(*q))));
        }
        for r in std::iter::once(&mut self.boundary).chain(&mut self.openings) {
            if geom::area(r) < 0.0 {
                r.reverse();
            }
        }
        (self.origin, self.normal) = (origin, normal);
    }
}

/// A leaf of a creeper: its stalk's foot in the plane's coordinates, the way its tip points in the plane, degrees from
/// across it, how its plane is tilted from the creeper's, how long it is and which of the low-poly leaves it is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Leaf {
    pub at: P2,
    pub turn: f64,
    pub tilt: f64,
    pub length: f64,
    pub kind: usize,
}

/// The leaves drawn of `c`, which is of type `t`, at most [`MAX_DRAWN`]: spread evenly over its area (a low-discrepancy sequence in each triangle of it, as many as its share
/// of the area), each turned and tilted by the seed. The same each time.
pub fn leaves(c: &Creeper, t: &CreeperType) -> Vec<Leaf> {
    // Of more than are drawn, fewer and larger ones, which cover as much.
    let all = c.count_at(t.density);
    let count = all.min(MAX_DRAWN);
    let larger = (all as f64 / count.max(1) as f64).sqrt();
    let mut tris: Vec<([P2; 3], f64)> = Vec::new();
    let mut total = 0.0;
    for piece in crate::triangulation::pieces(&c.boundary, &c.openings) {
        for [i, j, k] in geom::triangulate(&piece) {
            let (Some(a), Some(b), Some(d)) = (piece.get(i), piece.get(j), piece.get(k)) else { continue };
            total += ((*b - *a).cross(*d - *a) / 2.0).abs();
            tris.push(([*a, *b, *d], total));
        }
    }
    if tris.is_empty() || !(total.is_finite() && total > 0.0) {
        return Vec::new();
    }
    // On a steep plane leaves hang; on a level one they lie every way.
    let steep = c.normal[2].abs() < 30f64.to_radians().cos();
    let mut rng = Rng::new(t.seed);
    let (mut on, mut nth) = (0, 0u32);
    let shift = [rng.unit(), rng.unit()];
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        let reach = (i as f64 + 0.5) / count as f64 * total;
        while tris.get(on).is_some_and(|(_, end)| *end < reach) && on + 1 < tris.len() {
            (on, nth) = (on + 1, 0);
        }
        let Some(([a, b, d], _)) = tris.get(on) else { break };
        nth += 1;
        // The R2 sequence, folded into the triangle.
        let (mut u, mut v) =
            ((shift[0] + f64::from(nth) * 0.754_877_666_246_693).fract(), (shift[1] + f64::from(nth) * 0.569_840_290_998_053).fract());
        if u + v > 1.0 {
            (u, v) = (1.0 - u, 1.0 - v);
        }
        let turn = if steep { -90.0 + 140.0 * (rng.unit() + rng.unit() - 1.0) } else { 360.0 * rng.unit() };
        out.push(Leaf {
            at: *a + (*b - *a) * u + (*d - *a) * v,
            turn,
            tilt: TILT[0] + (TILT[1] - TILT[0]) * rng.unit(),
            length: t.leaf_size * larger * (0.8 + 0.4 * rng.unit()),
            kind: (rng.draw() % lowpoly::LEAVES.len() as u64) as usize,
        });
    }
    out
}

/// How many shapes the low-poly leaves are: each of [`lowpoly::LEAVES`] in its light tones and in its dark ones.
const LOW_SHAPES: usize = lowpoly::LEAVES.len() * 2;

/// The shape a leaf is a copy of, a millimetre long: its stalk at the origin, its tip along x, its sides along y, facing up z.
/// `shape` is as [`copies`] numbers them. With each triangle's tone (0 light, 1 middle, 2 dark).
pub(crate) fn shape(low_poly: bool, shape: usize) -> Vec<([P3; 3], u8)> {
    if low_poly {
        let light = (shape % 2) as u8;
        let tris = lowpoly::leaf_on([0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], 1.0, shape / 2);
        tris.into_iter().zip([1 - light, 2 - light]).collect()
    } else {
        vec![([[0.0, -0.35, 0.0], [1.0, 0.0, 0.0], [0.0, 0.35, 0.0]], 1)]
    }
}

/// Where each of `leaves` of creeper `id`, `c`, stands in the model: a copy of the [`shape`] its `shape` numbers, turned, tilted
/// and as long as the leaf is. A scene and a graphics card hold each shape once and these places.
pub(crate) fn copies(m: &Model, id: Id, c: &Creeper, leaves: &[Leaf], low_poly: bool) -> Vec<ComponentInstance> {
    let f = c.frame(m);
    let (across, up) = f.axes();
    let place = |(i, leaf): (usize, &Leaf)| {
        let (sin, cos) = leaf.turn.to_radians().sin_cos();
        let (rise, run) = leaf.tilt.to_radians().sin_cos();
        let way = add(mul(across, cos), mul(up, sin));
        let side = add(mul(across, -sin), mul(up, cos));
        // To its tip, off the plane by its tilt; `side` stays in the plane, so the two span the leaf's own.
        let tip = add(mul(way, run), mul(f.normal, rise));
        let axes = [tip, side, cross(tip, side)].map(|v| mul(v, leaf.length));
        let shape = if low_poly { (leaf.kind * 2 + usize::from(i % 3 == 0)) % LOW_SHAPES } else { 0 };
        ComponentInstance { owner: id, shape, at: f.point(leaf.at), axes }
    };
    leaves.iter().enumerate().map(place).collect()
}

/// The leaves of creeper `id` in the model, a triangle each; or, `low_poly`, each a leaf of the low-poly climber's, two
/// triangles, and each triangle's tone. Every triangle faces the way the creeper does. To the bit the [`copies`] placed.
pub fn mesh(m: &Model, id: Id, low_poly: bool) -> (Vec<[P3; 3]>, Vec<u8>) {
    let Some(crate::model::Element::Creeper(c)) = m.elements.get(id) else { return Default::default() };
    let shapes: Vec<_> = (0..if low_poly { LOW_SHAPES } else { 1 }).map(|k| shape(low_poly, k)).collect();
    let placed = copies(m, id, c, &m.creeper_leaves(id), low_poly);
    let of = |x: &ComponentInstance| shapes.get(x.shape).map(Vec::as_slice).unwrap_or_default();
    placed.iter().flat_map(|x| of(x).iter().map(|(t, tone)| (t.map(|p| x.place(p)), *tone))).unzip()
}

/// Whether a 3D view draws `c`'s leaves as the low-poly climber's.
pub(crate) fn low_poly(m: &Model, c: &Creeper) -> bool {
    c.kind(m).is_some_and(|t| t.leaves == LeafStyle::LowPoly)
}

/// What [`mesh`]'s tones are of `c`, light, middle and dark; and its material's name: its type's, or else its plant's foliage.
pub(crate) fn tones<'a>(m: &'a Model, c: &Creeper) -> ([Rgb; 3], Option<&'a str>) {
    let t = c.kind(m);
    if let Some((t, x)) = t.and_then(|t| Some((t, m.materials.get(&t.material)?))) {
        let [r, g, b] = x.color;
        return (lowpoly::tones(Rgb(r, g, b)), Some(&t.material));
    }
    let foliage = t.and_then(|t| generic::foliage(m.families.get(&t.family)?, &t.type_name));
    (lowpoly::leaf_tones(m, foliage), foliage)
}

/// Why the project's creeper types can't be, if they can't.
pub(crate) fn check_types(m: &Model) -> Result<(), String> {
    for (name, t) in &m.types.creeper {
        let who = format!("creeper type `{name}`");
        if !(t.density.is_finite() && (MIN_DENSITY..=MAX_DENSITY).contains(&t.density)) {
            return Err(format!("{who}: its `density` is {MIN_DENSITY} to {MAX_DENSITY} leaves a square metre, not {}", t.density));
        }
        if !(t.leaf_size.is_finite() && (MIN_LEAF..=MAX_LEAF).contains(&t.leaf_size)) {
            return Err(format!("{who}: its `leaf_size` is {MIN_LEAF} to {MAX_LEAF} mm, not {}", t.leaf_size));
        }
        let f = m.families.get(&t.family).ok_or_else(|| format!("{who}: family `{}` doesn't exist", t.family))?;
        if f.category != Category::Planting {
            return Err(format!("{who}: family `{}` is no planting family", t.family));
        }
        if !f.types.contains_key(&t.type_name) {
            return Err(format!("{who}: family `{}` has no type `{}`", t.family, t.type_name));
        }
        if !t.material.is_empty() && !m.materials.contains_key(&t.material) {
            return Err(format!("{who}: material `{}` isn't in the library; add it with `material`", t.material));
        }
    }
    Ok(())
}

/// Creeper type `name` came into `to` from `from`, where its plant is `plant`, a family and its type. Where `to` has a family
/// of that name without that type, as two projects that loaded different plants have, the type comes into it with the
/// materials it names; `here` turns a name of `from` into this project's.
pub(crate) fn bring_plant(
    to: &mut Model,
    from: &Model,
    name: &str,
    plant: &(String, String),
    here: &dyn Fn(&Kind, &mut String),
) -> Result<(), String> {
    let Some((family, ty)) = to.types.creeper.get(name).map(|t| (t.family.clone(), t.type_name.clone())) else { return Ok(()) };
    let Some(theirs) = from.families.get(&plant.0).filter(|f| f.types.contains_key(&plant.1)) else { return Ok(()) };
    let Some(ours) = to.families.get(&family).filter(|f| f.category == Category::Planting && !f.types.contains_key(&ty)) else {
        return Ok(());
    };
    // That one type alone, with the values this project's family has a parameter for.
    let mut one = theirs.clone();
    one.types.retain(|n, _| *n == plant.1);
    for values in one.types.values_mut() {
        values.retain(|k, _| ours.parameters.iter().any(|q| q.name == *k));
    }
    let mut named = Vec::new();
    one.material_refs_mut(&mut |n| {
        let was = n.clone();
        here(&Kind::Material, n);
        named.push((was, n.clone()));
    });
    let values = one.types.remove(&plant.1).unwrap_or_default();
    for (was, now) in named {
        let used = values.values().any(|v| v.as_str() == Some(now.as_str()));
        if used
            && !to.materials.contains_key(&now)
            && let Some(x) = from.materials.get(&was)
        {
            to.materials.insert(now, x.clone());
        }
    }
    // Its link to a plant database, where this project holds that plant.
    let link = theirs.plants.get(&plant.1).filter(|t| t.plant.is_none_or(|g| to.plant(g).is_some())).cloned();
    if let Some(ours) = to.families.get_mut(&family) {
        ours.types.insert(ty.clone(), values);
        if let Some(link) = link {
            ours.plants.insert(ty.clone(), link);
        }
    }
    // By its GUID there, so that it's the same type in both projects.
    let guid = from.library.guid(&Kind::FamilyType, &format!("{}: {}", plant.0, plant.1));
    if let Some(guid) = guid.filter(|g| to.library.by_guid(*g).is_none()) {
        let id = to.fresh_library_id();
        to.library.insert(id, Entry { kind: Kind::FamilyType, name: format!("{family}: {ty}"), guid })?;
    }
    Ok(())
}

/// What the model's rules ask of creeper `x` (`who`, as an error names it).
pub fn check(m: &Model, who: &str, x: &Creeper) -> Result<(), String> {
    if !x.origin.iter().all(|v| v.is_finite() && v.abs() <= MAX_COORD) {
        return Err(format!("{who}: its `origin` is not finite or reaches past {MAX_COORD} mm"));
    }
    let long = dot(x.normal, x.normal);
    if long.is_nan() || (long - 1.0).abs() >= 1e-6 {
        return Err(format!("{who}: its `normal`, the way it faces, is a unit vector, not {:?}", x.normal));
    }
    if x.openings.iter().map(Vec::len).sum::<usize>() > MAX_POINTS {
        return Err(format!("{who}: its openings have more than {MAX_POINTS} points between them"));
    }
    if x.kind(m).is_none() {
        let names: Vec<&str> = m.types.creeper.keys().map(String::as_str).collect();
        return Err(format!("{who}: there's no creeper type `{}` (there are: {})", x.type_name, names.join(", ")));
    }
    if x.count(m) > MAX_LEAVES {
        let most = (MAX_LEAVES as f64 / (x.area() / 1e6)).floor();
        return Err(format!(
            "{who} would have {} leaves, and a creeper has {MAX_LEAVES} at most: over its {} m² give its type a `density` of {most} or \
             less, or draw it in parts",
            x.count(m),
            crate::commands::m2(x.area())
        ));
    }
    Ok(())
}

/// What a command tells of creeper `x`: its area, how many leaves it has, how steep it is, and its type's leaves and plant.
pub fn told(m: &Model, x: &Creeper, extra: &mut serde_json::Map<String, Value>) {
    extra.insert("area_m2".into(), json!(crate::commands::m2(x.area())));
    extra.insert("count".into(), json!(x.count(m)));
    extra.insert("slope".into(), json!(hundredth(x.frame(m).slope())));
    let Some(t) = x.kind(m) else { return };
    extra.insert("density".into(), json!(t.density));
    extra.insert("leaf_size".into(), json!(t.leaf_size));
    if let Some(plant) = m.families.get(&t.family).and_then(|f| crate::plants::params::told(m, f, &t.type_name)) {
        extra.insert("plant".into(), plant);
    }
}

/// Whether type `ty` of family `f` is a plant that climbs: one a front end draws as a creeper, not places at a point.
pub fn climbs(f: &crate::family::Family, ty: &str) -> bool {
    generic::draws(f) && generic::model_said(f, ty).is_some_and(|(_, g)| g.name == generic::model_of("climber").name)
}

/// `plant`: a family's name, {family, type?}, or a plant of the databases by its GUID or botanical name, whose type is made
/// if the project has none; left out, common ivy.
fn plant(s: &mut Session, c: &str, given: Option<&Value>) -> Result<(String, String), String> {
    let m = &s.model;
    let name = match given.filter(|v| !v.is_null()) {
        Some(Value::String(n)) if !m.families.contains_key(n) => n.clone(),
        Some(v) => return crate::site::hedge::plant(c, m, v),
        None => DEFAULT_TYPE.to_string(),
    };
    let made = crate::plants::commands::plant(s, &json!({"plant": name}))
        .map_err(|e| bad(c, format!("`plant` is a family's name, {{family, type}} or a plant of the databases: {e}")))?;
    match (made["family"].as_str(), made["type"].as_str()) {
        (Some(f), Some(t)) => Ok((f.to_string(), t.to_string())),
        _ => Err(bad(c, format!("plant `{name}` has no type"))),
    }
}

/// The creeper type of `plant`, a planting family's type, and true; where there is none, a name for it nothing has, and false.
pub fn name_for(m: &Model, plant: &(String, String)) -> (String, bool) {
    if let Some((name, _)) = m.types.creeper.iter().find(|(_, t)| (&t.family, &t.type_name) == (&plant.0, &plant.1)) {
        return (name.clone(), true);
    }
    let mut name = plant.1.clone();
    let mut n = 2;
    while m.types.creeper.contains_key(&name) {
        name = format!("{} ({n})", plant.1);
        n += 1;
    }
    (name, false)
}

/// The creeper type of `plant`, made if there is none.
fn type_of(m: &mut Model, plant: (String, String)) -> String {
    let (name, there) = name_for(m, &plant);
    if !there {
        m.types.creeper.insert(name.clone(), CreeperType::of(plant));
    }
    name
}

/// The type `p` says a creeper is of, by `type` or by `plant`; none where it says neither. A plant's is made if there is none.
fn type_said(s: &mut Session, c: &str, p: &Value) -> Result<Option<String>, String> {
    match (string(c, p, "type")?, absent(p.get("plant"))) {
        (Some(_), false) => Err(bad(c, "give `type`, a creeper type, or `plant`, whose type it then is, not both")),
        (Some(name), true) => {
            // A project with no creeper type yet has the one its first brings.
            if s.model.types.creeper.is_empty() && name == DEFAULT_TYPE {
                let of = plant(s, c, None)?;
                return Ok(Some(type_of(s.model_mut(), of)));
            }
            Ok(Some(name))
        }
        (None, false) => {
            let of = plant(s, c, p.get("plant"))?;
            Ok(Some(type_of(s.model_mut(), of)))
        }
        (None, true) => Ok(None),
    }
}

/// `type {category: creeper, name, plant?, density?, leaf_size?, seed?, leaves?, material?}`: a creeper type made, or changed
/// wherever it is used.
pub(crate) fn edit_type(s: &mut Session, p: &Value) -> Result<Value, String> {
    let c = "type";
    only(c, p, &["category", "name", "plant", "density", "leaf_size", "seed", "leaves", "material"])?;
    let name = string(c, p, "name")?.filter(|n| !n.trim().is_empty()).ok_or_else(|| bad(c, "`name` is required"))?;
    let was = s.model.types.creeper.get(&name).cloned();
    let mut t = match (was, absent(p.get("plant"))) {
        (Some(t), true) => t,
        (Some(t), false) => {
            let (family, type_name) = plant(s, c, p.get("plant"))?;
            CreeperType { family, type_name, ..t }
        }
        (None, _) => CreeperType::of(plant(s, c, p.get("plant"))?),
    };
    t.density = num(c, p, "density")?.unwrap_or(t.density);
    t.leaf_size = num(c, p, "leaf_size")?.unwrap_or(t.leaf_size);
    if let Some(v) = p.get("seed").filter(|v| !v.is_null()) {
        t.seed = v.as_u64().filter(|n| *n <= (1u64 << 53)).ok_or_else(|| bad(c, format!("`seed` is a whole number from 0, not {v}")))?;
    }
    t.leaves = match string(c, p, "leaves")?.as_deref() {
        None => t.leaves,
        Some("simple") => LeafStyle::Simple,
        Some("low_poly") => LeafStyle::LowPoly,
        Some(other) => return Err(bad(c, format!("`leaves` is simple or low_poly, not `{other}`"))),
    };
    if let Some(v) = p.get("material") {
        // Null or nothing, its plant's foliage.
        t.material = if v.is_null() { String::new() } else { string(c, p, "material")?.unwrap_or_default() };
    }
    s.model_mut().types.creeper.insert(name.clone(), t.clone());
    Ok(json!({"category": "creeper", "name": name, "type": t}))
}

/// The plane through corners given in space, facing the side they go round counter-clockwise from.
fn plane_of(c: &str, corners: &[P3]) -> Result<Frame, String> {
    let short = || bad(c, "`boundary` in space is 3 or more corners [x, y, z] of one plane, going round it");
    let first = *corners.first().ok_or_else(short)?;
    let n = corners.windows(2).fold([0.0; 3], |n, w| match w {
        [a, b] => add(n, cross(sub(*a, first), sub(*b, first))),
        _ => n,
    });
    let size = dot(n, n).sqrt();
    if !(size.is_finite() && size > TOL) {
        return Err(short());
    }
    Ok(Frame { origin: first, normal: mul(n, 1.0 / size) })
}

/// Rings of corners, [x, y] in the plane or [x, y, z] in the model.
type Corners = Vec<Vec<f64>>;

/// Corners `given` under `key` in `plane`'s coordinates; those in space are to lie on it.
fn on_plane(c: &str, key: &str, plane: &Frame, given: &Corners) -> Result<Vec<P2>, String> {
    let mut out = Vec::with_capacity(given.len());
    for q in given {
        if !q.iter().all(|v| v.is_finite() && v.abs() <= MAX_COORD) {
            return Err(bad(c, format!("`{key}`: a corner is not finite or reaches past {MAX_COORD} mm")));
        }
        out.push(match q[..] {
            [x, y] => P2(x, y),
            [x, y, z] => {
                let off = dot(sub([x, y, z], plane.origin), plane.normal);
                if off.abs() > OFF_PLANE {
                    return Err(bad(c, format!("`{key}`: corner [{x}, {y}, {z}] is {} mm off the creeper's plane", hundredth(off.abs()))));
                }
                crate::commands::micron(plane.coordinates([x, y, z]))
            }
            _ => return Err(bad(c, format!("`{key}`: a corner is [x, y] in the plane or [x, y, z] in the model"))),
        });
    }
    // Counter-clockwise, as every outline is kept.
    let mut out = ring(out);
    if geom::area(&out) < 0.0 {
        out.reverse();
    }
    Ok(out)
}

fn corners<T: serde::de::DeserializeOwned>(c: &str, p: &Value, key: &str) -> Result<Option<T>, String> {
    match p.get(key).filter(|v| !v.is_null()) {
        None => Ok(None),
        Some(v) => serde_json::from_value(v.clone())
            .map(Some)
            .map_err(|_| bad(c, format!("`{key}`: corners are [x, y] in the plane or [x, y, z] in the model, mm"))),
    }
}

/// `plane`: {level | points | surface | ref_plane | name, offset?}, as `work_plane` takes one.
fn plane(c: &str, m: &Model, v: &Value) -> Result<Frame, String> {
    let of = |v: &Value| bad(c, format!("`plane` is {{level | points | surface | ref_plane | name, offset?}}, not {v}"));
    only(c, v, &["level", "points", "surface", "ref_plane", "name", "offset"])?;
    let given = ["level", "points", "surface", "ref_plane", "name"].iter().filter(|k| !absent(v.get(**k))).count();
    if given != 1 {
        return Err(of(v));
    }
    let offset = num(c, v, "offset")?.unwrap_or(0.0);
    let wp = if let Some(n) = string(c, v, "name")? {
        crate::workplane::by_name(m, &n).map_err(|e| bad(c, e))?
    } else if !absent(v.get("level")) {
        WorkPlane::on(level_param(c, m, v, "level")?, 0.0)
    } else if let Some(r) = v.get("ref_plane").filter(|r| !r.is_null()) {
        WorkPlane { ref_plane: Some(m.guid(element_id(c, m, r)?)), ..WorkPlane::default() }
    } else if let Some(points) = v.get("points").filter(|r| !r.is_null()) {
        WorkPlane { points: Some(Box::new(serde_json::from_value(points.clone()).map_err(|_| of(v))?)), ..WorkPlane::default() }
    } else {
        let surface: Surface = serde_json::from_value(v["surface"].clone()).map_err(|_| of(v))?;
        WorkPlane { surface: Some(surface), ..WorkPlane::default() }
    };
    WorkPlane { offset, ..wp }.resolve(m).map_err(|e| bad(c, e))
}

/// The level a creeper whose lowest corner is at `z` is on: the highest at or under it, else the lowest.
fn level_under(m: &Model, z: f64) -> Option<Id> {
    let levels = m.levels();
    levels.iter().rev().find(|(_, l)| l.elevation <= z + TOL).or(levels.first()).map(|(id, _)| *id)
}

/// The `creeper` command.
pub fn creeper(s: &mut Session, p: &Value) -> Result<Value, String> {
    let c = "creeper";
    if let Some(key) = ["density", "leaf_size", "seed", "leaves", "material"].iter().find(|k| !absent(p.get(**k))) {
        return Err(bad(c, format!("`{key}` is its type's: `type {{category: creeper, name, {key}}}` changes it, `type` picks one")));
    }
    only(c, p, &["id", "name", "boundary", "sketch", "openings", "plane", "level", "type", "plant", "params"])?;
    let existing = match p.get("id").filter(|v| !v.is_null()) {
        Some(v) => {
            let id = element_id(c, &s.model, v)?;
            crate::commands::refuse_pinned(c, &s.model, &[id], "change")?;
            match s.model.elements.get(id) {
                Some(Element::Creeper(x)) => Some((id, x.clone())),
                _ => return Err(bad(c, format!("element {id} is no creeper"))),
            }
        }
        None => None,
    };
    let m = &s.model;
    let boundary: Option<Corners> = corners(c, p, "boundary")?;
    let openings: Option<Vec<Corners>> = corners(c, p, "openings")?;
    let level = if absent(p.get("level")) { None } else { Some(level_param(c, m, p, "level")?) };
    // Its plane: the one said; the one it has; the one its corners in space make; else the 3D view's work plane.
    let spatial = boundary.as_ref().is_some_and(|b| b.iter().any(|q| q.len() == 3));
    let frame = match (p.get("plane").filter(|v| !v.is_null()), &existing, &boundary) {
        (Some(v), ..) => plane(c, m, v)?,
        (None, Some((_, x)), _) => x.frame(m),
        (None, None, Some(b)) if spatial => {
            let b: Option<Vec<P3>> = b.iter().map(|q| <P3>::try_from(q.as_slice()).ok()).collect();
            plane_of(c, &b.ok_or_else(|| bad(c, "`boundary`: give every corner as [x, y] or every one as [x, y, z]"))?)?
        }
        (None, None, _) => match level {
            Some(l) => Frame::flat(m.elevation(l)),
            None => m.work_plane(m.default_3d()).resolve(m).map_err(|e| bad(c, e))?,
        },
    };
    let drawn = match sketched(c, p, "openings", &[])? {
        Some((r, _)) => Some((r.outer, r.holes)),
        None => match (&boundary, &openings) {
            (None, None) => None,
            (b, o) => {
                let outer = match (b, &existing) {
                    (Some(b), _) => on_plane(c, "boundary", &frame, b)?,
                    (None, Some((_, x))) => x.boundary.clone(),
                    (None, None) => Vec::new(),
                };
                let holes = o.iter().flatten().map(|r| on_plane(c, "openings", &frame, r)).collect::<Result<Vec<_>, _>>()?;
                // A new outline with no openings said keeps those it has.
                let kept = existing.as_ref().filter(|_| o.is_none()).map(|(_, x)| x.openings.clone());
                Some((outer, kept.unwrap_or(holes)))
            }
        },
    };
    let (id, mut x) = match existing {
        Some((id, mut x)) => {
            if let Some(name) = type_said(s, c, p)? {
                x.type_name = name;
            }
            (Some(id), x)
        }
        None => {
            if drawn.as_ref().is_none_or(|(outer, _)| outer.is_empty()) {
                return Err(bad(
                    c,
                    "give `boundary`, corners [x, y] in the plane or [x, y, z] in the model, or `sketch`, lines in the plane",
                ));
            }
            let type_name = match type_said(s, c, p)? {
                Some(name) => name,
                None => match s.model.default_type("creeper") {
                    Some(name) => name.to_string(),
                    None => {
                        let of = plant(s, c, None)?;
                        type_of(s.model_mut(), of)
                    }
                },
            };
            let x = Creeper {
                name: String::new(),
                level: Guid::default(),
                origin: [0.0; 3],
                normal: frame.normal,
                boundary: Vec::new(),
                openings: Vec::new(),
                type_name,
                params: BTreeMap::new(),
            };
            (None, x)
        }
    };
    if let Some((outer, holes)) = drawn {
        (x.boundary, x.openings) = (outer, holes);
    }
    // On its level, wherever that puts the plane's own point over it.
    let m = &s.model;
    let on = match level {
        Some(l) => l,
        None if id.is_some() => x.level,
        None => {
            let low = x.boundary.iter().map(|q| frame.point(*q)[2]).fold(f64::INFINITY, f64::min);
            level_under(m, low).map(|l| m.guid(l)).ok_or_else(|| bad(c, "the project has no levels"))?
        }
    };
    (x.level, x.normal) = (on, frame.normal);
    x.origin = [frame.origin[0], frame.origin[1], frame.origin[2] - m.elevation(on)];
    if let Some(name) = string(c, p, "name")? {
        x.name = name;
    }
    if let Some(v) = p.get("params").filter(|v| !v.is_null()) {
        let given = v.as_object().ok_or_else(|| bad(c, "`params` is {name: value, …}"))?;
        for (k, v) in given {
            if v.is_null() {
                x.params.remove(k);
            } else {
                x.params.insert(k.clone(), v.clone());
            }
        }
    }
    check(m, "the creeper", &x).map_err(|e| bad(c, e))?;
    let id = match id {
        Some(id) => {
            if let Some(Element::Creeper(now)) = s.model_mut().elements.get_mut(id) {
                *now = x;
            }
            id
        }
        None => s.model_mut().insert(Element::Creeper(x)),
    };
    Ok(crate::commands::element_json(&s.model, id))
}
